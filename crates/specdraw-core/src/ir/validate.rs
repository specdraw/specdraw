//! Structural validation and override resolution for IR v1.0 (and legacy v0.1) documents.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::diagnostics::{
  Diagnostic, DiagnosticCode, SummaryGroup, ValidationMetrics, ValidationReport, ValidationSummary,
};
use crate::ir::gantt_time::{CivilDate, parse_duration_days};
use crate::ir::{
  ArchDiagram, C4Diagram, ClassDiagram, Diagram, Document, EdgeKind, EdgeOverride, ErDiagram,
  FlowShape, FlowchartDiagram, GanttDiagram, MindmapDiagram, MindmapNode, NodeOverride, SeqEvent,
  SequenceDiagram, StateDiagram, StateKind, ViewportState, deterministic_edge_key,
  normalize_hex_color,
};
use crate::render::icons::{self, CustomIconRegistry};
use crate::{IR_VERSION, is_supported_ir_version};

/// Minimum allowed explicit `canvas.width` / `canvas.height` in SVG px.
pub const MIN_CANVAS_DIM: u32 = 120;
/// Maximum allowed explicit `canvas.width` / `canvas.height` in SVG px.
pub const MAX_CANVAS_DIM: u32 = 32_000;
/// Maximum allowed outer `canvas.padding` in SVG px.
pub const MAX_CANVAS_PADDING: u32 = 512;
/// Maximum absolute coordinate or offset magnitude in `overrides` (SVG px).
pub const MAX_OVERRIDE_COORD: f64 = 32_000.0;
/// Maximum allowed explicit `overrides.nodes.*.width` in SVG px.
pub const MAX_OVERRIDE_NODE_WIDTH: f64 = 8_000.0;
/// Maximum allowed `overrides.viewport.zoom` multiplier.
pub const MAX_VIEWPORT_ZOOM: f64 = 64.0;
/// Maximum absolute `overrides.viewport.pan_x` / `pan_y` offset.
pub const MAX_VIEWPORT_PAN: f64 = 100_000.0;
/// Maximum allowed architecture layer `height_weight`.
pub const MAX_HEIGHT_WEIGHT: f32 = 100.0;

/// Active overrides matched against the current `diagram` plus orphan warnings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResolvedOverrides {
  pub nodes: BTreeMap<String, NodeOverride>,
  pub edges: BTreeMap<String, EdgeOverride>,
  pub viewport: Option<ViewportState>,
  pub warnings: Vec<Diagnostic>,
}

/// Known entity identifiers collected from a diagram for validation & override resolution.
struct EntityIndex {
  node_ids: HashSet<String>,
  edge_keys: HashSet<String>,
}

/// Validates structural invariants, cross-references, acyclic groups, forbidden
/// tokens, numeric bounds, and `overrides` orphan entries.
#[must_use]
pub fn validate_document(doc: &Document) -> ValidationReport {
  validate_document_with_icons(doc, &CustomIconRegistry::default())
}

/// Validates a [`Document`] with an optional [`CustomIconRegistry`] so custom
/// team SVG icon IDs loaded via `--icon-dir` / `specdraw.toml` pass icon validation.
#[must_use]
pub fn validate_document_with_icons(
  doc: &Document,
  custom_icons: &CustomIconRegistry,
) -> ValidationReport {
  let mut diagnostics = Vec::new();

  if !is_supported_ir_version(&doc.version) {
    diagnostics.push(Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      None,
      format!(
        "Unsupported IR version '{}'; expected '{IR_VERSION}' (or legacy '0.1')",
        doc.version
      ),
      format!("Set `version: \"{IR_VERSION}\"` at the top of the document."),
    ));
  }

  if doc.meta.title.trim().is_empty() {
    diagnostics.push(Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      None,
      "Document `meta.title` must not be empty",
      "Provide a concise non-empty `meta.title`.",
    ));
  }

  validate_canvas_numerics(doc, &mut diagnostics);
  validate_overrides_numerics(doc, &mut diagnostics);

  let (node_count, edge_count) = match &doc.diagram {
    Diagram::Arch(arch) => validate_arch(arch, custom_icons, &mut diagnostics),
    Diagram::Mindmap(mindmap) => validate_mindmap(mindmap, &mut diagnostics),
    Diagram::Sequence(seq) => validate_sequence(seq, &mut diagnostics),
    Diagram::Flowchart(flow) => validate_flowchart(flow, custom_icons, &mut diagnostics),
    Diagram::Class(class) => validate_class(class, &mut diagnostics),
    Diagram::Er(er) => validate_er(er, &mut diagnostics),
    Diagram::State(state) => validate_state(state, &mut diagnostics),
    Diagram::C4(c4) => validate_c4(c4, custom_icons, &mut diagnostics),
    Diagram::Gantt(gantt) => validate_gantt(gantt, &mut diagnostics),
  };

  let texts = collect_document_texts(doc);
  check_forbidden_tokens(doc, &texts, &mut diagnostics);
  check_placeholder_texts(&texts, &mut diagnostics);

  let disconnected_ids = check_semantic_graph_quality(doc, &mut diagnostics);
  let summary = build_validation_summary(doc, &disconnected_ids);

  let resolved = resolve_overrides(doc);
  diagnostics.extend(resolved.warnings);

  let metrics = ValidationMetrics {
    node_count,
    edge_count,
    canvas_width: doc.canvas.width,
    canvas_height: doc.canvas.height,
    aspect_ratio: match (doc.canvas.width, doc.canvas.height) {
      (Some(w), Some(h)) if h > 0 => Some((f64::from(w) / f64::from(h) * 100.0).round() / 100.0),
      _ => None,
    },
    crossings: None,
  };

  ValidationReport::from_parts(diagnostics, metrics).with_summary(summary)
}

/// Resolves `doc.overrides` against the IDs present in `doc.diagram`, retaining
/// matching overrides and emitting `ORPHAN_OVERRIDE` warnings for stale keys.
#[must_use]
pub fn resolve_overrides(doc: &Document) -> ResolvedOverrides {
  let index = collect_entity_index(&doc.diagram);
  let mut resolved = ResolvedOverrides {
    viewport: doc.overrides.viewport.clone(),
    ..ResolvedOverrides::default()
  };

  for (node_id, ov) in &doc.overrides.nodes {
    if index.node_ids.contains(node_id) {
      resolved.nodes.insert(node_id.clone(), ov.clone());
    } else {
      resolved.warnings.push(Diagnostic::warning(
        DiagnosticCode::OrphanOverride,
        Some(node_id.clone()),
        format!("overrides.nodes references unknown node id '{node_id}'"),
        "Remove stale entry from `overrides.nodes` or run override cleanup.",
      ));
    }
  }

  for (edge_key, ov) in &doc.overrides.edges {
    if index.edge_keys.contains(edge_key) {
      resolved.edges.insert(edge_key.clone(), ov.clone());
    } else {
      resolved.warnings.push(Diagnostic::warning(
        DiagnosticCode::OrphanOverride,
        Some(edge_key.clone()),
        format!("overrides.edges references unknown edge key '{edge_key}'"),
        "Remove stale entry from `overrides.edges` or match an existing edge id / `from->to` key.",
      ));
    }
  }

  resolved
}

fn validate_canvas_numerics(doc: &Document, out: &mut Vec<Diagnostic>) {
  if let Some(w) = doc.canvas.width
    && !(MIN_CANVAS_DIM..=MAX_CANVAS_DIM).contains(&w)
  {
    out.push(Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      None,
      format!(
        "canvas.width must be within {MIN_CANVAS_DIM}..={MAX_CANVAS_DIM} (got {w})"
      ),
      format!("Set `canvas.width` between {MIN_CANVAS_DIM} and {MAX_CANVAS_DIM}, or omit it for auto-sizing."),
    ));
  }
  if let Some(h) = doc.canvas.height
    && !(MIN_CANVAS_DIM..=MAX_CANVAS_DIM).contains(&h)
  {
    out.push(Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      None,
      format!(
        "canvas.height must be within {MIN_CANVAS_DIM}..={MAX_CANVAS_DIM} (got {h})"
      ),
      format!("Set `canvas.height` between {MIN_CANVAS_DIM} and {MAX_CANVAS_DIM}, or omit it for auto-sizing."),
    ));
  }
  if doc.canvas.padding > MAX_CANVAS_PADDING {
    out.push(Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      None,
      format!(
        "canvas.padding must be <= {MAX_CANVAS_PADDING} (got {})",
        doc.canvas.padding
      ),
      format!("Set `canvas.padding` between 0 and {MAX_CANVAS_PADDING} (default 36)."),
    ));
  }
}

fn validate_overrides_numerics(doc: &Document, out: &mut Vec<Diagnostic>) {
  for (id, ov) in &doc.overrides.nodes {
    if ov.x.is_some_and(|v| !v.is_finite()) || ov.y.is_some_and(|v| !v.is_finite()) {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(id.clone()),
        format!("overrides.nodes.{id} has non-finite x/y position"),
        "Use finite numeric coordinates for pinned node positions.",
      ));
    } else if ov.x.is_some_and(|v| v.abs() > MAX_OVERRIDE_COORD)
      || ov.y.is_some_and(|v| v.abs() > MAX_OVERRIDE_COORD)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(id.clone()),
        format!("overrides.nodes.{id} x/y position must be within ±{MAX_OVERRIDE_COORD:.0}"),
        format!(
          "Keep pinned node coordinates within -{MAX_OVERRIDE_COORD:.0}..={MAX_OVERRIDE_COORD:.0}."
        ),
      ));
    }
    if !ov.dx.is_finite() || !ov.dy.is_finite() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(id.clone()),
        format!("overrides.nodes.{id} has non-finite dx/dy offset"),
        "Use finite numeric offsets (e.g. multiples of 8.0).",
      ));
    } else if ov.dx.abs() > MAX_OVERRIDE_COORD || ov.dy.abs() > MAX_OVERRIDE_COORD {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(id.clone()),
        format!(
          "overrides.nodes.{id} dx/dy offset must be within ±{MAX_OVERRIDE_COORD:.0}"
        ),
        format!(
          "Keep node dx/dy offsets within -{MAX_OVERRIDE_COORD:.0}..={MAX_OVERRIDE_COORD:.0} (multiples of 8.0)."
        ),
      ));
    }
    if let Some(w) = ov.width
      && (!w.is_finite() || w <= 0.0 || w > MAX_OVERRIDE_NODE_WIDTH)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(id.clone()),
        format!(
          "overrides.nodes.{id}.width must be finite and within (0..={MAX_OVERRIDE_NODE_WIDTH:.0}] (got {w})"
        ),
        format!(
          "Remove width override or set a width in pixels between 1 and {MAX_OVERRIDE_NODE_WIDTH:.0}."
        ),
      ));
    }
  }

  for (key, ov) in &doc.overrides.edges {
    if !ov.label_dx.is_finite() || !ov.label_dy.is_finite() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(key.clone()),
        format!("overrides.edges.{key} has non-finite label_dx/label_dy"),
        "Use finite numeric label offsets.",
      ));
    } else if ov.label_dx.abs() > MAX_OVERRIDE_COORD || ov.label_dy.abs() > MAX_OVERRIDE_COORD {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(key.clone()),
        format!("overrides.edges.{key} label_dx/label_dy must be within ±{MAX_OVERRIDE_COORD:.0}"),
        format!(
          "Keep edge label offsets within -{MAX_OVERRIDE_COORD:.0}..={MAX_OVERRIDE_COORD:.0}."
        ),
      ));
    }
    validate_optional_hex_color(
      Some(key.clone()),
      &format!("overrides.edges.{key}.color"),
      ov.color.as_deref(),
      out,
    );
    for (idx, wp) in ov.waypoints.iter().enumerate() {
      if !wp.x.is_finite() || !wp.y.is_finite() {
        out.push(Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          Some(key.clone()),
          format!("overrides.edges.{key}.waypoints[{idx}] has non-finite x/y coordinates"),
          "Use finite numeric coordinates for every edge waypoint.",
        ));
      } else if wp.x.abs() > MAX_OVERRIDE_COORD || wp.y.abs() > MAX_OVERRIDE_COORD {
        out.push(Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          Some(key.clone()),
          format!(
            "overrides.edges.{key}.waypoints[{idx}] x/y must be within ±{MAX_OVERRIDE_COORD:.0}"
          ),
          format!(
            "Keep every edge waypoint within -{MAX_OVERRIDE_COORD:.0}..={MAX_OVERRIDE_COORD:.0}."
          ),
        ));
      }
    }
  }

  if let Some(vp) = &doc.overrides.viewport
    && (!vp.zoom.is_finite()
      || vp.zoom <= 0.0
      || vp.zoom > MAX_VIEWPORT_ZOOM
      || !vp.pan_x.is_finite()
      || vp.pan_x.abs() > MAX_VIEWPORT_PAN
      || !vp.pan_y.is_finite()
      || vp.pan_y.abs() > MAX_VIEWPORT_PAN)
  {
    out.push(Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      None,
      format!(
        "overrides.viewport must have zoom in (0..={MAX_VIEWPORT_ZOOM:.0}] and pan_x/pan_y within ±{MAX_VIEWPORT_PAN:.0}"
      ),
      "Reset viewport zoom to 1.0 and pan_x/pan_y to 0.0.",
    ));
  }
}

fn validate_optional_hex_color(
  target_id: Option<String>,
  field_path: &str,
  color: Option<&str>,
  out: &mut Vec<Diagnostic>,
) {
  if let Some(raw) = color
    && normalize_hex_color(raw).is_none()
  {
    out.push(Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      target_id,
      format!("{field_path} has invalid hex color '{raw}'"),
      "Use a valid 3- or 6-digit CSS hex color such as '#2563EB', or set a semantic `tone`.",
    ));
  }
}

fn validate_optional_icon(
  target_id: Option<String>,
  field_path: &str,
  icon: Option<&str>,
  custom_icons: &CustomIconRegistry,
  out: &mut Vec<Diagnostic>,
) {
  let Some(raw) = icon else {
    return;
  };
  if icons::resolve_icon(raw, custom_icons).is_some() {
    return;
  }
  let suggestion = match icons::suggest_icon_with_custom(raw, custom_icons) {
    Some(cand) => format!(
      "Did you mean \"{cand}\"? Built-in icons include: rust, python, typescript, go, postgres, redis, kafka, kubernetes, docker, aws, gcp, nginx, envoy, api, auth, browser, mobile, llm, agent, vector, gpu, observability (or load custom SVG icons via `--icon-dir` / `specdraw.toml`)."
    ),
    None => "Use a built-in lowercase icon name such as \"rust\", \"postgres\", \"redis\", \"kafka\", \"kubernetes\", \"docker\", \"aws\", \"nginx\", \"api\", \"auth\", \"llm\", or \"gpu\", load a custom SVG via `--icon-dir` / `specdraw.toml`, or omit `icon`.".to_owned(),
  };
  let message = if raw.trim().is_empty() {
    format!("{field_path} must not be empty when specified")
  } else {
    format!("{field_path} references unknown icon '{raw}'")
  };
  out.push(
    Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      target_id,
      message,
      suggestion,
    )
    .with_field_path(field_path),
  );
}

fn validate_arch(
  arch: &ArchDiagram,
  custom_icons: &CustomIconRegistry,
  out: &mut Vec<Diagnostic>,
) -> (usize, usize) {
  if arch.layers.is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::EmptyDiagram,
      None,
      "Architecture diagram must contain at least one layer",
      "Add one or more entries to `diagram.layers`.",
    ));
    return (0, arch.edges.len());
  }

  let mut layer_ids = HashSet::new();
  let mut node_ids = HashSet::new();
  let mut edge_ids = HashSet::new();
  let mut node_count = 0usize;

  for layer in &arch.layers {
    if layer.id.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        "Architecture layer `id` must not be empty",
        "Assign a unique non-empty snake_case `id` to every layer.",
      ));
    } else if !layer_ids.insert(layer.id.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(layer.id.clone()),
        format!("Duplicate layer id '{}'", layer.id),
        "Rename one of the duplicate layers so every layer id is unique.",
      ));
    }

    if !layer.height_weight.is_finite()
      || layer.height_weight <= 0.0
      || layer.height_weight > MAX_HEIGHT_WEIGHT
    {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(layer.id.clone()),
        format!(
          "Layer '{}' has invalid height_weight {} (expected (0..={MAX_HEIGHT_WEIGHT:.0}])",
          layer.id, layer.height_weight
        ),
        format!(
          "Use a finite positive `height_weight` up to {MAX_HEIGHT_WEIGHT:.0} (default 1.0)."
        ),
      ));
    }

    if layer.nodes.is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::EmptyDiagram,
        Some(layer.id.clone()),
        format!("Layer '{}' contains no nodes", layer.id),
        "Add at least one node to the layer or remove the empty layer.",
      ));
    }

    for node in &layer.nodes {
      node_count += 1;
      if node.id.trim().is_empty() {
        out.push(Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          Some(layer.id.clone()),
          "Architecture node `id` must not be empty",
          "Assign a unique non-empty `id` to every node.",
        ));
      } else if !node_ids.insert(node.id.as_str()) {
        out.push(Diagnostic::error(
          DiagnosticCode::DuplicateId,
          Some(node.id.clone()),
          format!("Duplicate node id '{}'", node.id),
          "Ensure every node id across all layers is globally unique.",
        ));
      }

      if let Some(col) = node.col
        && (!col.is_finite() || !(0.0..=12.0).contains(&col))
      {
        out.push(Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          Some(node.id.clone()),
          format!("Node '{}' has col {} outside 0.0..=12.0", node.id, col),
          "Keep `col` within the 12-column grid (0.0..=12.0).",
        ));
      }
      if let Some(span) = node.span
        && (!span.is_finite() || span <= 0.0 || span > 12.0)
      {
        out.push(Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          Some(node.id.clone()),
          format!("Node '{}' has span {} outside (0.0..=12.0]", node.id, span),
          "Keep `span` positive and at most 12.0 (recommended 1.2..=12.0).",
        ));
      }
      if let (Some(col), Some(span)) = (node.col, node.span)
        && col.is_finite()
        && span.is_finite()
        && col + span > 12.01
      {
        out.push(Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          Some(node.id.clone()),
          format!(
            "Node '{}' exceeds 12-column grid (col {} + span {} = {:.2})",
            node.id,
            col,
            span,
            col + span
          ),
          "Reduce `col` or `span` so `col + span <= 12.0`.",
        ));
      }
      validate_optional_icon(
        Some(node.id.clone()),
        &format!("diagram.layers.{}.nodes.{}.icon", layer.id, node.id),
        node.icon.as_deref(),
        custom_icons,
        out,
      );
    }
  }

  // Validate `enclose` references and detect cycles in containment.
  let mut enclose_edges: HashMap<&str, Vec<&str>> = HashMap::new();
  for layer in &arch.layers {
    for node in &layer.nodes {
      for child_id in &node.enclose {
        if child_id == &node.id {
          out.push(Diagnostic::error(
            DiagnosticCode::GroupCycle,
            Some(node.id.clone()),
            format!("Node '{}' cannot enclose itself", node.id),
            "Remove self-reference from `enclose`.",
          ));
        } else if !node_ids.contains(child_id.as_str()) {
          out.push(Diagnostic::error(
            DiagnosticCode::UnknownRef,
            Some(node.id.clone()),
            format!("Node '{}' encloses unknown node '{}'", node.id, child_id),
            "Reference an existing node id in `enclose`.",
          ));
        } else {
          enclose_edges
            .entry(node.id.as_str())
            .or_default()
            .push(child_id.as_str());
        }
      }
    }
  }
  detect_directed_cycles(&enclose_edges, "Arch `enclose` container", out);

  // Validate arch edges.
  let is_valid_endpoint = |endpoint: &str| -> bool {
    if let Some(layer_ref) = endpoint.strip_prefix("layer:") {
      layer_ids.contains(layer_ref)
    } else {
      node_ids.contains(endpoint)
    }
  };

  for edge in &arch.edges {
    if let Some(id) = edge.id.as_deref() {
      if id.trim().is_empty() {
        out.push(Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          None,
          "Edge `id` must not be empty when specified",
          "Omit `id` or provide a unique non-empty identifier.",
        ));
      } else if !edge_ids.insert(id) {
        out.push(Diagnostic::error(
          DiagnosticCode::DuplicateId,
          Some(id.to_owned()),
          format!("Duplicate edge id '{id}'"),
          "Ensure every explicit edge `id` is unique.",
        ));
      }
    }

    let edge_target = edge
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", edge.from, edge.to)));

    if !is_valid_endpoint(&edge.from) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        edge_target.clone(),
        format!("Edge `from` references unknown target '{}'", edge.from),
        "Use an existing node id or `layer:<layer_id>`.",
      ));
    }
    if !is_valid_endpoint(&edge.to) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        edge_target.clone(),
        format!("Edge `to` references unknown target '{}'", edge.to),
        "Use an existing node id or `layer:<layer_id>`.",
      ));
    }
    if let Some(via) = edge.via.as_deref()
      && !node_ids.contains(via)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        edge_target.clone(),
        format!("Edge `via` references unknown node '{via}'"),
        "Reference an existing node id in `via` or omit it.",
      ));
    }
    if let Some(step) = edge.step
      && !(1..=20).contains(&step)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        edge_target.clone(),
        format!("Edge `step` value {step} is outside supported range 1..=20"),
        "Set `step` between 1 and 20 or omit it.",
      ));
    }
    validate_optional_hex_color(edge_target, "edge.color", edge.color.as_deref(), out);
  }

  (node_count, arch.edges.len())
}

fn validate_mindmap(mindmap: &MindmapDiagram, out: &mut Vec<Diagnostic>) -> (usize, usize) {
  let mut node_ids = HashSet::new();
  let mut node_count = 0usize;

  if mindmap.root.title.trim().is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::EmptyDiagram,
      Some(mindmap.root.id.clone()),
      "Mindmap root node `title` must not be empty",
      "Provide a non-empty `title` for `diagram.root`.",
    ));
  }

  walk_mindmap_validate(&mindmap.root, &mut node_ids, &mut node_count, out);

  let mut relation_ids = HashSet::new();
  for rel in &mindmap.relations {
    if let Some(id) = rel.id.as_deref()
      && !relation_ids.insert(id)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(id.to_owned()),
        format!("Duplicate mindmap relation id '{id}'"),
        "Give each relation a unique `id` or omit `id`.",
      ));
    }
    let rel_target = rel
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", rel.from, rel.to)));
    if !node_ids.contains(rel.from.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        rel_target.clone(),
        format!("Relation `from` references unknown node '{}'", rel.from),
        "Reference an existing mindmap node id.",
      ));
    }
    if !node_ids.contains(rel.to.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        rel_target.clone(),
        format!("Relation `to` references unknown node '{}'", rel.to),
        "Reference an existing mindmap node id.",
      ));
    }
    validate_optional_hex_color(rel_target, "relation.color", rel.color.as_deref(), out);
  }

  let tree_edges = node_count.saturating_sub(1);
  (node_count, tree_edges + mindmap.relations.len())
}

fn walk_mindmap_validate<'a>(
  node: &'a MindmapNode,
  seen: &mut HashSet<&'a str>,
  count: &mut usize,
  out: &mut Vec<Diagnostic>,
) {
  *count += 1;
  if node.id.trim().is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      None,
      "Mindmap node `id` must not be empty",
      "Assign a unique non-empty `id` to every mindmap node.",
    ));
  } else if !seen.insert(node.id.as_str()) {
    out.push(Diagnostic::error(
      DiagnosticCode::DuplicateId,
      Some(node.id.clone()),
      format!("Duplicate mindmap node id '{}'", node.id),
      "Rename duplicate nodes so every mindmap node id is unique.",
    ));
  }
  for child in &node.children {
    walk_mindmap_validate(child, seen, count, out);
  }
}

fn validate_sequence(seq: &SequenceDiagram, out: &mut Vec<Diagnostic>) -> (usize, usize) {
  if seq.participants.is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::EmptyDiagram,
      None,
      "Sequence diagram must define at least one participant",
      "Add participants to `diagram.participants`.",
    ));
  }
  if seq.events.is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::EmptyDiagram,
      None,
      "Sequence diagram must define at least one event",
      "Add at least one message, group, note, or divider to `diagram.events`.",
    ));
  }

  let mut participant_ids = HashSet::new();
  for p in &seq.participants {
    if p.id.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        "Sequence participant `id` must not be empty",
        "Assign a unique non-empty `id` to every participant.",
      ));
    } else if !participant_ids.insert(p.id.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(p.id.clone()),
        format!("Duplicate participant id '{}'", p.id),
        "Ensure every participant id is unique.",
      ));
    }
  }

  let mut event_ids = HashSet::new();
  let mut msg_count = 0usize;
  validate_seq_events(
    &seq.events,
    &participant_ids,
    &mut event_ids,
    &mut msg_count,
    out,
  );

  (seq.participants.len(), msg_count)
}

fn validate_seq_events<'a>(
  events: &'a [SeqEvent],
  participant_ids: &HashSet<&str>,
  event_ids: &mut HashSet<&'a str>,
  msg_count: &mut usize,
  out: &mut Vec<Diagnostic>,
) {
  for event in events {
    match event {
      SeqEvent::Message(msg) => {
        *msg_count += 1;
        if let Some(id) = msg.id.as_deref()
          && !event_ids.insert(id)
        {
          out.push(Diagnostic::error(
            DiagnosticCode::DuplicateId,
            Some(id.to_owned()),
            format!("Duplicate sequence event id '{id}'"),
            "Ensure every explicit event `id` is unique.",
          ));
        }
        let target = msg
          .id
          .clone()
          .or_else(|| Some(format!("{}->{}", msg.from, msg.to)));
        if !participant_ids.contains(msg.from.as_str()) {
          out.push(Diagnostic::error(
            DiagnosticCode::UnknownRef,
            target.clone(),
            format!(
              "Message `from` references unknown participant '{}'",
              msg.from
            ),
            "Add the participant to `diagram.participants` or fix the id.",
          ));
        }
        if !participant_ids.contains(msg.to.as_str()) {
          out.push(Diagnostic::error(
            DiagnosticCode::UnknownRef,
            target.clone(),
            format!("Message `to` references unknown participant '{}'", msg.to),
            "Add the participant to `diagram.participants` or fix the id.",
          ));
        }
        validate_optional_hex_color(target, "message.color", msg.color.as_deref(), out);
      }
      SeqEvent::Group(group) => {
        if let Some(id) = group.id.as_deref()
          && !event_ids.insert(id)
        {
          out.push(Diagnostic::error(
            DiagnosticCode::DuplicateId,
            Some(id.to_owned()),
            format!("Duplicate sequence group id '{id}'"),
            "Ensure every explicit event `id` is unique.",
          ));
        }
        if group.events.is_empty() && group.else_branches.is_empty() {
          out.push(Diagnostic::error(
            DiagnosticCode::EmptyDiagram,
            group.id.clone(),
            format!("Sequence group '{}' contains no events", group.label),
            "Add at least one event inside the group or remove the empty group.",
          ));
        }
        validate_seq_events(&group.events, participant_ids, event_ids, msg_count, out);
        for branch in &group.else_branches {
          validate_seq_events(&branch.events, participant_ids, event_ids, msg_count, out);
        }
      }
      SeqEvent::Note(note) => {
        if note.over.is_empty() {
          out.push(Diagnostic::error(
            DiagnosticCode::IrSyntaxError,
            None,
            "Sequence note `over` must reference at least one participant",
            "Specify one or more participant ids in `over: [...]`.",
          ));
        }
        for target_p in &note.over {
          if !participant_ids.contains(target_p.as_str()) {
            out.push(Diagnostic::error(
              DiagnosticCode::UnknownRef,
              Some(target_p.clone()),
              format!("Note `over` references unknown participant '{target_p}'"),
              "Use participant ids defined in `diagram.participants`.",
            ));
          }
        }
      }
      SeqEvent::Divider(_) => {}
    }
  }
}

fn validate_flowchart(
  flow: &FlowchartDiagram,
  custom_icons: &CustomIconRegistry,
  out: &mut Vec<Diagnostic>,
) -> (usize, usize) {
  if flow.nodes.is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::EmptyDiagram,
      None,
      "Flowchart diagram must contain at least one node",
      "Add nodes to `diagram.nodes`.",
    ));
  }

  let mut group_ids = HashSet::new();
  let mut node_ids = HashSet::new();
  let mut all_entity_ids = HashSet::new();

  for group in &flow.groups {
    if group.id.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        "Flowchart group `id` must not be empty",
        "Assign a unique non-empty `id` to every group.",
      ));
    } else if !group_ids.insert(group.id.as_str()) || !all_entity_ids.insert(group.id.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(group.id.clone()),
        format!("Duplicate flowchart group id '{}'", group.id),
        "Ensure every group id is unique across all groups and nodes.",
      ));
    }
  }

  for node in &flow.nodes {
    if node.id.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        "Flowchart node `id` must not be empty",
        "Assign a unique non-empty `id` to every node.",
      ));
    } else if !all_entity_ids.insert(node.id.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(node.id.clone()),
        format!(
          "Flowchart node id '{}' conflicts with another node or group id",
          node.id
        ),
        "Use distinct ids for every flowchart node and group.",
      ));
    } else {
      node_ids.insert(node.id.as_str());
    }
    validate_optional_icon(
      Some(node.id.clone()),
      &format!("diagram.nodes.{}.icon", node.id),
      node.icon.as_deref(),
      custom_icons,
      out,
    );
  }

  // Validate group parents and detect any parent cycle (guards dagre `set_parent` panic).
  let mut parent_map: HashMap<&str, &str> = HashMap::new();
  for group in &flow.groups {
    if let Some(parent_id) = group.parent.as_deref() {
      if parent_id == group.id {
        out.push(Diagnostic::error(
          DiagnosticCode::GroupCycle,
          Some(group.id.clone()),
          format!("Flowchart group '{}' cannot be its own parent", group.id),
          "Remove `parent` or point it to an ancestor group.",
        ));
      } else if !group_ids.contains(parent_id) {
        out.push(Diagnostic::error(
          DiagnosticCode::UnknownRef,
          Some(group.id.clone()),
          format!(
            "Flowchart group '{}' references unknown parent group '{parent_id}'",
            group.id
          ),
          "Define the parent group in `diagram.groups` or fix `parent`.",
        ));
      } else {
        parent_map.insert(group.id.as_str(), parent_id);
      }
    }
  }

  let mut cycle_reported = HashSet::new();
  for group in &flow.groups {
    let mut visited = HashSet::new();
    let mut curr = group.id.as_str();
    while let Some(&next) = parent_map.get(curr) {
      if !visited.insert(curr) {
        if cycle_reported.insert(curr) {
          out.push(Diagnostic::error(
            DiagnosticCode::GroupCycle,
            Some(curr.to_owned()),
            format!("Flowchart group hierarchy forms a cycle involving '{curr}'"),
            "Break the `parent` cycle so `diagram.groups` forms an acyclic forest.",
          ));
        }
        break;
      }
      curr = next;
    }
  }

  for node in &flow.nodes {
    if let Some(group_id) = node.group.as_deref()
      && !group_ids.contains(group_id)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        Some(node.id.clone()),
        format!(
          "Flowchart node '{}' references unknown group '{group_id}'",
          node.id
        ),
        "Define the group in `diagram.groups` or remove `group`.",
      ));
    }
  }

  let mut edge_ids = HashSet::new();
  for edge in &flow.edges {
    if let Some(id) = edge.id.as_deref()
      && !edge_ids.insert(id)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(id.to_owned()),
        format!("Duplicate flowchart edge id '{id}'"),
        "Ensure every explicit edge `id` is unique.",
      ));
    }
    let target = edge
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", edge.from, edge.to)));
    if !node_ids.contains(edge.from.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        target.clone(),
        format!(
          "Flowchart edge `from` references unknown node '{}'",
          edge.from
        ),
        "Reference an existing node id in `diagram.nodes`.",
      ));
    }
    if !node_ids.contains(edge.to.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        target.clone(),
        format!("Flowchart edge `to` references unknown node '{}'", edge.to),
        "Reference an existing node id in `diagram.nodes`.",
      ));
    }
    validate_optional_hex_color(target, "edge.color", edge.color.as_deref(), out);
  }

  (flow.nodes.len(), flow.edges.len())
}

/// Shared validator for compound-graph diagrams (`class`, `er`, `state`) guaranteeing
/// unique non-empty IDs, acyclic parent hierarchies, and valid edge endpoints.
#[allow(clippy::too_many_arguments)]
fn validate_compound_graph<'a>(
  kind_label: &str,
  group_label: &str,
  node_label: &str,
  edge_label: &str,
  groups: &[(&'a str, Option<&'a str>)],
  nodes: &[(&'a str, Option<&'a str>)],
  edges: &[(Option<&'a str>, &'a str, &'a str)],
  out: &mut Vec<Diagnostic>,
) -> (usize, usize) {
  if nodes.is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::EmptyDiagram,
      None,
      format!("{kind_label} diagram must contain at least one {node_label}"),
      format!("Add at least one entry to `diagram.{node_label}s`."),
    ));
  }

  let mut group_ids: HashSet<&str> = HashSet::new();
  let mut node_ids: HashSet<&str> = HashSet::new();
  let mut all_ids: HashSet<&str> = HashSet::new();

  for &(gid, _) in groups {
    if gid.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        format!("{kind_label} {group_label} `id` must not be empty"),
        format!("Assign a unique non-empty `id` to every {group_label}."),
      ));
    } else if !group_ids.insert(gid) || !all_ids.insert(gid) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(gid.to_owned()),
        format!("Duplicate {kind_label} {group_label} id '{gid}'"),
        format!("Ensure every {group_label} and {node_label} id is unique."),
      ));
    }
  }

  for &(nid, _) in nodes {
    if nid.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        format!("{kind_label} {node_label} `id` must not be empty"),
        format!("Assign a unique non-empty `id` to every {node_label}."),
      ));
    } else if !all_ids.insert(nid) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(nid.to_owned()),
        format!("{kind_label} {node_label} id '{nid}' conflicts with another id"),
        format!("Use distinct ids for every {node_label} and {group_label}."),
      ));
    } else {
      node_ids.insert(nid);
    }
  }

  let mut parent_map: HashMap<&str, &str> = HashMap::new();
  for &(gid, parent) in groups {
    if let Some(pid) = parent {
      if pid == gid {
        out.push(Diagnostic::error(
          DiagnosticCode::GroupCycle,
          Some(gid.to_owned()),
          format!("{kind_label} {group_label} '{gid}' cannot be its own parent"),
          "Remove `parent` or point it to an ancestor.",
        ));
      } else if !group_ids.contains(pid) {
        out.push(Diagnostic::error(
          DiagnosticCode::UnknownRef,
          Some(gid.to_owned()),
          format!("{kind_label} {group_label} '{gid}' references unknown parent '{pid}'"),
          "Define the parent container or fix `parent`.",
        ));
      } else {
        parent_map.insert(gid, pid);
      }
    }
  }

  let mut cycle_reported = HashSet::new();
  for &(gid, _) in groups {
    let mut visited = HashSet::new();
    let mut curr = gid;
    while let Some(&next) = parent_map.get(curr) {
      if !visited.insert(curr) {
        if cycle_reported.insert(curr) {
          out.push(Diagnostic::error(
            DiagnosticCode::GroupCycle,
            Some(curr.to_owned()),
            format!("{kind_label} {group_label} hierarchy forms a cycle involving '{curr}'"),
            "Break the `parent` cycle so containers form an acyclic forest.",
          ));
        }
        break;
      }
      curr = next;
    }
  }

  for &(nid, group_ref) in nodes {
    if let Some(gid) = group_ref
      && !group_ids.contains(gid)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        Some(nid.to_owned()),
        format!("{kind_label} {node_label} '{nid}' references unknown {group_label} '{gid}'"),
        format!("Define '{gid}' or remove its container reference."),
      ));
    }
  }

  let mut edge_ids: HashSet<&str> = HashSet::new();
  for &(eid, from, to) in edges {
    if let Some(id) = eid
      && !edge_ids.insert(id)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(id.to_owned()),
        format!("Duplicate {kind_label} {edge_label} id '{id}'"),
        "Ensure every explicit relationship id is unique.",
      ));
    }
    let target = eid
      .map(ToOwned::to_owned)
      .or_else(|| Some(format!("{from}->{to}")));
    if !node_ids.contains(from) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        target.clone(),
        format!("{kind_label} {edge_label} `from` references unknown {node_label} '{from}'"),
        format!("Reference an existing {node_label} id."),
      ));
    }
    if !node_ids.contains(to) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        target,
        format!("{kind_label} {edge_label} `to` references unknown {node_label} '{to}'"),
        format!("Reference an existing {node_label} id."),
      ));
    }
  }

  (nodes.len(), edges.len())
}

fn validate_class(class: &ClassDiagram, out: &mut Vec<Diagnostic>) -> (usize, usize) {
  let groups: Vec<(&str, Option<&str>)> = class
    .packages
    .iter()
    .map(|p| (p.id.as_str(), p.parent.as_deref()))
    .collect();
  let nodes: Vec<(&str, Option<&str>)> = class
    .classes
    .iter()
    .map(|c| (c.id.as_str(), c.package.as_deref()))
    .collect();
  let edges: Vec<(Option<&str>, &str, &str)> = class
    .relations
    .iter()
    .map(|r| (r.id.as_deref(), r.from.as_str(), r.to.as_str()))
    .collect();
  for rel in &class.relations {
    let target = rel
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", rel.from, rel.to)));
    validate_optional_hex_color(target, "relation.color", rel.color.as_deref(), out);
  }
  validate_compound_graph(
    "Class", "package", "class", "relation", &groups, &nodes, &edges, out,
  )
}

fn validate_er(er: &ErDiagram, out: &mut Vec<Diagnostic>) -> (usize, usize) {
  let groups: Vec<(&str, Option<&str>)> = er
    .groups
    .iter()
    .map(|g| (g.id.as_str(), g.parent.as_deref()))
    .collect();
  let nodes: Vec<(&str, Option<&str>)> = er
    .entities
    .iter()
    .map(|e| (e.id.as_str(), e.group.as_deref()))
    .collect();
  let edges: Vec<(Option<&str>, &str, &str)> = er
    .relations
    .iter()
    .map(|r| (r.id.as_deref(), r.from.as_str(), r.to.as_str()))
    .collect();
  for rel in &er.relations {
    let target = rel
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", rel.from, rel.to)));
    validate_optional_hex_color(target, "relation.color", rel.color.as_deref(), out);
  }
  validate_compound_graph(
    "ER", "group", "entity", "relation", &groups, &nodes, &edges, out,
  )
}

fn validate_state(state: &StateDiagram, out: &mut Vec<Diagnostic>) -> (usize, usize) {
  let groups: Vec<(&str, Option<&str>)> = state
    .regions
    .iter()
    .map(|r| (r.id.as_str(), r.parent.as_deref()))
    .collect();
  let nodes: Vec<(&str, Option<&str>)> = state
    .states
    .iter()
    .map(|s| (s.id.as_str(), s.region.as_deref()))
    .collect();
  let edges: Vec<(Option<&str>, &str, &str)> = state
    .transitions
    .iter()
    .map(|t| (t.id.as_deref(), t.from.as_str(), t.to.as_str()))
    .collect();
  for tr in &state.transitions {
    let target = tr
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", tr.from, tr.to)));
    validate_optional_hex_color(target, "transition.color", tr.color.as_deref(), out);
  }
  validate_compound_graph(
    "State",
    "region",
    "state",
    "transition",
    &groups,
    &nodes,
    &edges,
    out,
  )
}

fn validate_c4(
  c4: &C4Diagram,
  custom_icons: &CustomIconRegistry,
  out: &mut Vec<Diagnostic>,
) -> (usize, usize) {
  let groups: Vec<(&str, Option<&str>)> = c4
    .boundaries
    .iter()
    .map(|b| (b.id.as_str(), b.parent.as_deref()))
    .collect();
  let nodes: Vec<(&str, Option<&str>)> = c4
    .elements
    .iter()
    .map(|e| (e.id.as_str(), e.boundary.as_deref()))
    .collect();
  let edges: Vec<(Option<&str>, &str, &str)> = c4
    .relations
    .iter()
    .map(|r| (r.id.as_deref(), r.from.as_str(), r.to.as_str()))
    .collect();
  for el in &c4.elements {
    validate_optional_icon(
      Some(el.id.clone()),
      &format!("diagram.elements.{}.icon", el.id),
      el.icon.as_deref(),
      custom_icons,
      out,
    );
  }
  for rel in &c4.relations {
    let target = rel
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", rel.from, rel.to)));
    validate_optional_hex_color(target, "relation.color", rel.color.as_deref(), out);
  }
  validate_compound_graph(
    "C4", "boundary", "element", "relation", &groups, &nodes, &edges, out,
  )
}

fn validate_gantt(gantt: &GanttDiagram, out: &mut Vec<Diagnostic>) -> (usize, usize) {
  if gantt.tasks.is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::EmptyDiagram,
      None,
      "Gantt diagram must contain at least one task or milestone",
      "Add at least one entry to `diagram.tasks`.",
    ));
  }

  if let Some(today_raw) = gantt.today.as_deref()
    && CivilDate::parse_iso(today_raw).is_none()
  {
    out.push(Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      None,
      format!("Gantt `today` date '{today_raw}' is not a valid YYYY-MM-DD civil date"),
      "Use ISO `YYYY-MM-DD` format for `diagram.today` (e.g. \"2026-03-15\").",
    ));
  }

  let mut section_ids: HashSet<&str> = HashSet::new();
  let mut task_ids: HashSet<&str> = HashSet::new();
  let mut all_ids: HashSet<&str> = HashSet::new();

  for sec in &gantt.sections {
    if sec.id.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        "Gantt section `id` must not be empty",
        "Assign a unique non-empty `id` to every section.",
      ));
    } else if !section_ids.insert(sec.id.as_str()) || !all_ids.insert(sec.id.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(sec.id.clone()),
        format!("Duplicate Gantt section id '{}'", sec.id),
        "Ensure every Gantt section and task id is unique.",
      ));
    }
  }

  for task in &gantt.tasks {
    if task.id.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        "Gantt task `id` must not be empty",
        "Assign a unique non-empty `id` to every task.",
      ));
    } else if !all_ids.insert(task.id.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(task.id.clone()),
        format!(
          "Gantt task id '{}' conflicts with another task or section id",
          task.id
        ),
        "Use distinct ids for every Gantt section and task.",
      ));
    } else {
      task_ids.insert(task.id.as_str());
    }
  }

  let mut after_adj: HashMap<&str, Vec<&str>> = HashMap::new();
  for task in &gantt.tasks {
    if task.label.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(task.id.clone()),
        format!("Gantt task '{}' `label` must not be empty", task.id),
        "Provide a concise non-empty `label` for every Gantt task.",
      ));
    }
    if let Some(sec_id) = task.section.as_deref()
      && !section_ids.contains(sec_id)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        Some(task.id.clone()),
        format!(
          "Gantt task '{}' references unknown section '{sec_id}'",
          task.id
        ),
        "Define the section in `diagram.sections` or remove `section`.",
      ));
    }

    let parsed_start = match task.start.as_deref() {
      Some(s) => match CivilDate::parse_iso(s) {
        Some(d) => Some(d),
        None => {
          out.push(Diagnostic::error(
            DiagnosticCode::IrSyntaxError,
            Some(task.id.clone()),
            format!(
              "Gantt task '{}' has invalid start date '{s}' (expected YYYY-MM-DD)",
              task.id
            ),
            "Use ISO `YYYY-MM-DD` format for `start`.",
          ));
          None
        }
      },
      None => None,
    };

    let parsed_end = match task.end.as_deref() {
      Some(e) => match CivilDate::parse_iso(e) {
        Some(d) => Some(d),
        None => {
          out.push(Diagnostic::error(
            DiagnosticCode::IrSyntaxError,
            Some(task.id.clone()),
            format!(
              "Gantt task '{}' has invalid end date '{e}' (expected YYYY-MM-DD)",
              task.id
            ),
            "Use ISO `YYYY-MM-DD` format for `end`.",
          ));
          None
        }
      },
      None => None,
    };

    if let (Some(sd), Some(ed)) = (parsed_start, parsed_end)
      && ed < sd
    {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(task.id.clone()),
        format!(
          "Gantt task '{}' end date '{}' precedes start date '{}'",
          task.id,
          ed.format_iso(),
          sd.format_iso()
        ),
        "Ensure `end` is on or after `start`, or replace `end` with a positive `duration`.",
      ));
    }

    if let Some(dur) = task.duration.as_deref()
      && parse_duration_days(dur).is_none()
    {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(task.id.clone()),
        format!(
          "Gantt task '{}' has invalid duration '{dur}' (expected e.g. '5d', '2w', '1m', '12h')",
          task.id
        ),
        "Use a non-negative duration with unit `d`, `w`, `m`, or `h` (<= 3650d).",
      ));
    }

    if let Some(pct) = task.progress
      && pct > 100
    {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(task.id.clone()),
        format!("Gantt task '{}' progress {pct} exceeds 100%", task.id),
        "Set `progress` between 0 and 100.",
      ));
    }

    for pred in &task.after {
      if pred == &task.id {
        out.push(Diagnostic::error(
          DiagnosticCode::GroupCycle,
          Some(task.id.clone()),
          format!(
            "Gantt task '{}' cannot depend on itself in `after`",
            task.id
          ),
          "Remove self-reference from `after`.",
        ));
      } else if !task_ids.contains(pred.as_str()) {
        out.push(Diagnostic::error(
          DiagnosticCode::UnknownRef,
          Some(task.id.clone()),
          format!(
            "Gantt task '{}' `after` references unknown task '{pred}'",
            task.id
          ),
          "Reference an existing task id in `diagram.tasks`.",
        ));
      } else {
        after_adj
          .entry(pred.as_str())
          .or_default()
          .push(task.id.as_str());
      }
    }
  }
  detect_directed_cycles(&after_adj, "Gantt `after` dependency", out);

  let mut dep_ids: HashSet<&str> = HashSet::new();
  for dep in &gantt.dependencies {
    if let Some(id) = dep.id.as_deref() {
      if id.trim().is_empty() {
        out.push(Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          None,
          "Gantt dependency `id` must not be empty when specified",
          "Omit `id` or provide a unique non-empty identifier.",
        ));
      } else if !dep_ids.insert(id) {
        out.push(Diagnostic::error(
          DiagnosticCode::DuplicateId,
          Some(id.to_owned()),
          format!("Duplicate Gantt dependency id '{id}'"),
          "Ensure every explicit dependency `id` is unique.",
        ));
      }
    }
    let target = dep
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", dep.from, dep.to)));
    if !task_ids.contains(dep.from.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        target.clone(),
        format!(
          "Gantt dependency `from` references unknown task '{}'",
          dep.from
        ),
        "Reference an existing task id in `diagram.tasks`.",
      ));
    }
    if !task_ids.contains(dep.to.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        target.clone(),
        format!("Gantt dependency `to` references unknown task '{}'", dep.to),
        "Reference an existing task id in `diagram.tasks`.",
      ));
    }
    validate_optional_hex_color(target, "dependency.color", dep.color.as_deref(), out);
  }

  let edge_count = gantt.effective_dependencies().len();
  (gantt.tasks.len(), edge_count)
}

fn detect_directed_cycles<'a>(
  adj: &HashMap<&'a str, Vec<&'a str>>,
  label: &str,
  out: &mut Vec<Diagnostic>,
) {
  let mut state: HashMap<&'a str, u8> = HashMap::new(); // 0=unvisited, 1=visiting, 2=done
  for &start in adj.keys() {
    if state.get(start).copied().unwrap_or(0) != 0 {
      continue;
    }
    dfs_cycle(start, adj, &mut state, label, out);
  }
}

fn dfs_cycle<'a>(
  node: &'a str,
  adj: &HashMap<&'a str, Vec<&'a str>>,
  state: &mut HashMap<&'a str, u8>,
  label: &str,
  out: &mut Vec<Diagnostic>,
) {
  state.insert(node, 1);
  if let Some(neighbors) = adj.get(node) {
    for &next in neighbors {
      match state.get(next).copied().unwrap_or(0) {
        1 => {
          out.push(Diagnostic::error(
            DiagnosticCode::GroupCycle,
            Some(node.to_owned()),
            format!("{label} cycle detected between '{node}' and '{next}'"),
            "Ensure containment relationships form an acyclic hierarchy.",
          ));
        }
        0 => dfs_cycle(next, adj, state, label, out),
        _ => {}
      }
    }
  }
  state.insert(node, 2);
}

fn collect_document_texts(doc: &Document) -> Vec<(Option<String>, String)> {
  let mut texts: Vec<(Option<String>, String)> = vec![
    (None, doc.meta.title.clone()),
    (None, doc.effective_caption()),
    (None, doc.effective_alt()),
  ];
  if let Some(sub) = &doc.meta.subtitle {
    texts.push((None, sub.clone()));
  }
  collect_diagram_texts(&doc.diagram, &mut texts);
  texts
}

/// Collects every visible text string rendered on the canvas across `meta` and all
/// 9 diagram kinds (excluding non-rendered `<title>`/`<desc>` accessibility metadata).
pub(crate) fn collect_rendered_texts(doc: &Document) -> Vec<(Option<String>, String)> {
  let mut texts: Vec<(Option<String>, String)> = vec![(None, doc.meta.title.clone())];
  if let Some(sub) = &doc.meta.subtitle {
    texts.push((None, sub.clone()));
  }
  collect_diagram_texts(&doc.diagram, &mut texts);
  texts
}

fn collect_diagram_texts(diagram: &Diagram, texts: &mut Vec<(Option<String>, String)>) {
  match diagram {
    Diagram::Arch(arch) => {
      for layer in &arch.layers {
        texts.push((Some(layer.id.clone()), layer.name.clone()));
        for node in &layer.nodes {
          texts.push((Some(node.id.clone()), node.title.clone()));
          if let Some(sub) = &node.subtitle {
            texts.push((Some(node.id.clone()), sub.clone()));
          }
        }
      }
      for edge in &arch.edges {
        if let Some(label) = &edge.label {
          let tid = edge
            .id
            .clone()
            .or_else(|| Some(format!("{}->{}", edge.from, edge.to)));
          texts.push((tid, label.clone()));
        }
      }
      for item in &arch.legend {
        texts.push((None, item.label.clone()));
      }
    }
    Diagram::Mindmap(mindmap) => {
      collect_mindmap_texts(&mindmap.root, texts);
      for rel in &mindmap.relations {
        if let Some(label) = &rel.label {
          let tid = rel
            .id
            .clone()
            .or_else(|| Some(format!("{}->{}", rel.from, rel.to)));
          texts.push((tid, label.clone()));
        }
      }
    }
    Diagram::Sequence(seq) => {
      for p in &seq.participants {
        texts.push((Some(p.id.clone()), p.label.clone()));
        if let Some(sub) = &p.subtitle {
          texts.push((Some(p.id.clone()), sub.clone()));
        }
      }
      collect_seq_texts(&seq.events, texts);
    }
    Diagram::Flowchart(flow) => {
      for g in &flow.groups {
        texts.push((Some(g.id.clone()), g.title.clone()));
      }
      for n in &flow.nodes {
        texts.push((Some(n.id.clone()), n.label.clone()));
        if let Some(sub) = &n.subtitle {
          texts.push((Some(n.id.clone()), sub.clone()));
        }
      }
      for e in &flow.edges {
        if let Some(label) = &e.label {
          let tid = e
            .id
            .clone()
            .or_else(|| Some(format!("{}->{}", e.from, e.to)));
          texts.push((tid, label.clone()));
        }
      }
      for item in &flow.legend {
        texts.push((None, item.label.clone()));
      }
    }
    Diagram::Class(class) => {
      for pkg in &class.packages {
        texts.push((Some(pkg.id.clone()), pkg.title.clone()));
      }
      for c in &class.classes {
        texts.push((Some(c.id.clone()), c.name.clone()));
        for m in c.attributes.iter().chain(c.methods.iter()) {
          texts.push((Some(c.id.clone()), m.name.clone()));
        }
      }
      for r in &class.relations {
        let tid = r
          .id
          .clone()
          .or_else(|| Some(format!("{}->{}", r.from, r.to)));
        if let Some(label) = &r.label {
          texts.push((tid.clone(), label.clone()));
        }
        if let Some(card) = &r.from_cardinality {
          texts.push((tid.clone(), card.clone()));
        }
        if let Some(card) = &r.to_cardinality {
          texts.push((tid, card.clone()));
        }
      }
    }
    Diagram::Er(er) => {
      for g in &er.groups {
        texts.push((Some(g.id.clone()), g.title.clone()));
      }
      for ent in &er.entities {
        texts.push((Some(ent.id.clone()), ent.name.clone()));
        if let Some(sub) = &ent.subtitle {
          texts.push((Some(ent.id.clone()), sub.clone()));
        }
        for col in &ent.columns {
          texts.push((Some(ent.id.clone()), col.name.clone()));
          texts.push((Some(ent.id.clone()), col.data_type.clone()));
          if let Some(note) = &col.note {
            texts.push((Some(ent.id.clone()), note.clone()));
          }
        }
      }
      for r in &er.relations {
        if let Some(label) = &r.label {
          let tid = r
            .id
            .clone()
            .or_else(|| Some(format!("{}->{}", r.from, r.to)));
          texts.push((tid, label.clone()));
        }
      }
    }
    Diagram::State(state) => {
      for reg in &state.regions {
        texts.push((Some(reg.id.clone()), reg.title.clone()));
      }
      for s in &state.states {
        texts.push((Some(s.id.clone()), s.label.clone()));
        if let Some(a) = &s.entry_action {
          texts.push((Some(s.id.clone()), a.clone()));
        }
        if let Some(a) = &s.exit_action {
          texts.push((Some(s.id.clone()), a.clone()));
        }
      }
      for tr in &state.transitions {
        if let Some(lbl) = tr.formatted_label() {
          let tid = tr
            .id
            .clone()
            .or_else(|| Some(format!("{}->{}", tr.from, tr.to)));
          texts.push((tid, lbl));
        }
      }
    }
    Diagram::C4(c4) => {
      for b in &c4.boundaries {
        texts.push((Some(b.id.clone()), b.title.clone()));
      }
      for el in &c4.elements {
        texts.push((Some(el.id.clone()), el.name.clone()));
        if let Some(tech) = &el.technology {
          texts.push((Some(el.id.clone()), tech.clone()));
        }
        if let Some(desc) = &el.description {
          texts.push((Some(el.id.clone()), desc.clone()));
        }
      }
      for rel in &c4.relations {
        if let Some(lbl) = rel.formatted_label() {
          let tid = rel
            .id
            .clone()
            .or_else(|| Some(format!("{}->{}", rel.from, rel.to)));
          texts.push((tid, lbl));
        }
      }
    }
    Diagram::Gantt(gantt) => {
      for sec in &gantt.sections {
        texts.push((Some(sec.id.clone()), sec.title.clone()));
      }
      for task in &gantt.tasks {
        texts.push((Some(task.id.clone()), task.label.clone()));
        if let Some(owner) = &task.owner {
          texts.push((Some(task.id.clone()), owner.clone()));
        }
      }
      for dep in &gantt.dependencies {
        if let Some(label) = &dep.label {
          let tid = dep
            .id
            .clone()
            .or_else(|| Some(format!("{}->{}", dep.from, dep.to)));
          texts.push((tid, label.clone()));
        }
      }
    }
  }
}

fn check_forbidden_tokens(
  doc: &Document,
  texts: &[(Option<String>, String)],
  out: &mut Vec<Diagnostic>,
) {
  let forbidden: Vec<&str> = doc
    .meta
    .forbidden
    .iter()
    .map(String::as_str)
    .filter(|t| !t.trim().is_empty())
    .collect();
  if forbidden.is_empty() {
    return;
  }

  let mut reported: HashSet<(Option<String>, &str)> = HashSet::new();
  for (target_id, text) in texts {
    for &token in &forbidden {
      if text.contains(token) && reported.insert((target_id.clone(), token)) {
        out.push(Diagnostic::error(
          DiagnosticCode::ForbiddenToken,
          target_id.clone(),
          format!("Forbidden token '{token}' found in text '{text}'"),
          format!("Remove or rephrase '{token}' to satisfy `meta.forbidden`."),
        ));
      }
    }
  }
}

/// Checks for AI placeholder labels (`TODO`, `TBD`, `FIXME`, `XXX`, `...`, `待补充`, etc.)
/// using strict word-boundary matching to avoid false positives.
fn check_placeholder_texts(texts: &[(Option<String>, String)], out: &mut Vec<Diagnostic>) {
  let mut reported: HashSet<(Option<String>, &'static str)> = HashSet::new();
  // Skip synthesized caption/alt entries (indices 1 & 2) so a placeholder in `meta.title`
  // is reported once on `meta.title` rather than repeated across derived metadata.
  for (idx, (target_id, text)) in texts.iter().enumerate() {
    if matches!(idx, 1 | 2) {
      continue;
    }
    if let Some(token) = find_placeholder_token(text)
      && reported.insert((target_id.clone(), token))
    {
      out.push(Diagnostic::warning(
        DiagnosticCode::PlaceholderText,
        target_id.clone(),
        format!("Placeholder token '{token}' found in label '{text}'"),
        format!(
          "Replace placeholder '{token}' with concrete domain terminology before publishing."
        ),
      ));
    }
  }
}

fn find_placeholder_token(text: &str) -> Option<&'static str> {
  let trimmed = text.trim();
  if trimmed.is_empty() {
    return None;
  }
  if matches!(trimmed, "..." | "…" | "???") {
    return Some("...");
  }
  if trimmed.ends_with(": ...")
    || trimmed.ends_with("：...")
    || trimmed.ends_with(" - ...")
    || trimmed.ends_with(" ...")
  {
    return Some("...");
  }

  for zh in ["待补充", "待完善", "待定", "占位符"] {
    if trimmed.contains(zh) {
      return Some(zh);
    }
  }

  let lower = trimmed.to_ascii_lowercase();
  if lower.contains("lorem ipsum") {
    return Some("lorem ipsum");
  }
  if matches!(
    lower.as_str(),
    "placeholder" | "<placeholder>" | "[placeholder]" | "{placeholder}"
  ) {
    return Some("placeholder");
  }

  ["todo", "tbd", "fixme", "xxx"]
    .into_iter()
    .find(|&word| contains_ascii_word(&lower, word))
}

fn contains_ascii_word(haystack_lower: &str, word_lower: &str) -> bool {
  let h = haystack_lower.as_bytes();
  let w = word_lower.as_bytes();
  if w.is_empty() || h.len() < w.len() {
    return false;
  }
  let mut start = 0;
  while let Some(rel) = haystack_lower[start..].find(word_lower) {
    let abs = start + rel;
    let left_ok = abs == 0 || !is_ascii_word_byte(h[abs - 1]);
    let right_idx = abs + w.len();
    let right_ok = right_idx == h.len() || !is_ascii_word_byte(h[right_idx]);
    if left_ok && right_ok {
      return true;
    }
    start = abs + 1;
  }
  false
}

fn is_ascii_word_byte(b: u8) -> bool {
  b.is_ascii_alphanumeric() || b == b'_'
}

fn normalize_edge_label(label: Option<&str>) -> String {
  label
    .map(|s| {
      s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
    })
    .unwrap_or_default()
}

/// Runs AI semantic quality warnings (`DISCONNECTED_NODE`, `DUPLICATE_EDGE`,
/// `INCOMPLETE_DECISION`, `UNUSED_PARTICIPANT`) and returns any disconnected /
/// unused node IDs in deterministic document order for [`ValidationSummary`].
fn check_semantic_graph_quality(doc: &Document, out: &mut Vec<Diagnostic>) -> Vec<String> {
  match &doc.diagram {
    Diagram::Arch(arch) => check_semantic_arch(arch, out),
    Diagram::Flowchart(flow) => check_semantic_flowchart(flow, out),
    Diagram::Class(class) => check_semantic_class(class, out),
    Diagram::Er(er) => check_semantic_er(er, out),
    Diagram::State(state) => check_semantic_state(state, out),
    Diagram::C4(c4) => check_semantic_c4(c4, out),
    Diagram::Sequence(seq) => check_semantic_sequence(seq, out),
    Diagram::Mindmap(mm) => {
      check_duplicate_edges_generic(
        mm.relations.iter().map(|r| {
          (
            r.id.as_deref(),
            r.from.as_str(),
            r.to.as_str(),
            normalize_edge_label(r.label.as_deref()),
          )
        }),
        out,
      );
      Vec::new()
    }
    Diagram::Gantt(gantt) => {
      check_duplicate_edges_generic(
        gantt.dependencies.iter().map(|d| {
          (
            d.id.as_deref(),
            d.from.as_str(),
            d.to.as_str(),
            normalize_edge_label(d.label.as_deref()),
          )
        }),
        out,
      );
      Vec::new()
    }
  }
}

fn check_duplicate_edges_generic<'a, I>(edges: I, out: &mut Vec<Diagnostic>)
where
  I: Iterator<Item = (Option<&'a str>, &'a str, &'a str, String)>,
{
  let mut seen: HashSet<(&'a str, &'a str, String)> = HashSet::new();
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  for (explicit_id, from, to, sig) in edges {
    let occ = next_pair_index(&mut pair_counts, from, to, explicit_id.is_some());
    let key = deterministic_edge_key(explicit_id, from, to, occ);
    if !seen.insert((from, to, sig.clone())) {
      let label_note = if sig.is_empty() {
        String::new()
      } else {
        format!(" with identical label/signature '{sig}'")
      };
      out.push(Diagnostic::warning(
        DiagnosticCode::DuplicateEdge,
        Some(key),
        format!("Duplicate parallel edge from '{from}' to '{to}'{label_note}"),
        "Merge redundant parallel edges or differentiate their labels/semantics.",
      ));
    }
  }
}

fn emit_disconnected_warnings(
  all_nodes: &[&str],
  connected: &HashSet<&str>,
  out: &mut Vec<Diagnostic>,
) -> Vec<String> {
  if all_nodes.len() < 2 {
    return Vec::new();
  }
  let mut disconnected = Vec::new();
  for &nid in all_nodes {
    if !nid.trim().is_empty() && !connected.contains(nid) {
      disconnected.push(nid.to_owned());
      out.push(Diagnostic::warning(
        DiagnosticCode::DisconnectedNode,
        Some(nid.to_owned()),
        format!("Node '{nid}' is disconnected (has no incoming or outgoing edges)"),
        format!("Connect '{nid}' to the main flow with an edge, or remove it if unused."),
      ));
    }
  }
  disconnected
}

fn check_semantic_arch(arch: &ArchDiagram, out: &mut Vec<Diagnostic>) -> Vec<String> {
  check_duplicate_edges_generic(
    arch.edges.iter().map(|e| {
      (
        e.id.as_deref(),
        e.from.as_str(),
        e.to.as_str(),
        normalize_edge_label(e.label.as_deref()),
      )
    }),
    out,
  );

  let mut all_nodes: Vec<&str> = Vec::new();
  let mut layer_members: HashMap<&str, Vec<&str>> = HashMap::new();
  let mut enclosed_by: HashMap<&str, Vec<&str>> = HashMap::new();
  let mut containers: HashSet<&str> = HashSet::new();

  for layer in &arch.layers {
    let members = layer_members.entry(layer.id.as_str()).or_default();
    for node in &layer.nodes {
      all_nodes.push(node.id.as_str());
      members.push(node.id.as_str());
      if !node.enclose.is_empty() {
        containers.insert(node.id.as_str());
        for child in &node.enclose {
          enclosed_by
            .entry(node.id.as_str())
            .or_default()
            .push(child.as_str());
        }
      }
    }
  }

  let mut connected: HashSet<&str> = HashSet::new();
  // Container nodes participate via containment.
  for &cid in &containers {
    connected.insert(cid);
  }
  for edge in &arch.edges {
    for ep in [edge.from.as_str(), edge.to.as_str()] {
      if let Some(lid) = ep.strip_prefix("layer:") {
        if let Some(members) = layer_members.get(lid) {
          for &m in members {
            connected.insert(m);
          }
        }
      } else {
        connected.insert(ep);
        if let Some(children) = enclosed_by.get(ep) {
          for &child in children {
            connected.insert(child);
          }
        }
      }
    }
    if let Some(via) = edge.via.as_deref() {
      connected.insert(via);
    }
  }

  emit_disconnected_warnings(&all_nodes, &connected, out)
}

fn check_semantic_flowchart(flow: &FlowchartDiagram, out: &mut Vec<Diagnostic>) -> Vec<String> {
  check_duplicate_edges_generic(
    flow.edges.iter().map(|e| {
      (
        e.id.as_deref(),
        e.from.as_str(),
        e.to.as_str(),
        normalize_edge_label(e.label.as_deref()),
      )
    }),
    out,
  );

  let mut connected: HashSet<&str> = HashSet::new();
  let mut out_degree: HashMap<&str, usize> = HashMap::new();
  for edge in &flow.edges {
    connected.insert(edge.from.as_str());
    connected.insert(edge.to.as_str());
    *out_degree.entry(edge.from.as_str()).or_insert(0) += 1;
  }

  for node in &flow.nodes {
    if node.shape == FlowShape::Decision {
      let deg = out_degree.get(node.id.as_str()).copied().unwrap_or(0);
      if deg < 2 {
        out.push(Diagnostic::warning(
          DiagnosticCode::IncompleteDecision,
          Some(node.id.clone()),
          format!(
            "Decision node '{}' has only {deg} outgoing branch(es) (expected >= 2)",
            node.id
          ),
          "Add at least 2 labeled outgoing branches (e.g. Yes / No) or change `shape` to `process`.",
        ));
      }
    }
  }

  let all_nodes: Vec<&str> = flow.nodes.iter().map(|n| n.id.as_str()).collect();
  emit_disconnected_warnings(&all_nodes, &connected, out)
}

fn check_semantic_class(class: &ClassDiagram, out: &mut Vec<Diagnostic>) -> Vec<String> {
  check_duplicate_edges_generic(
    class.relations.iter().map(|r| {
      (
        r.id.as_deref(),
        r.from.as_str(),
        r.to.as_str(),
        format!("{:?}:{}", r.kind, normalize_edge_label(r.label.as_deref())),
      )
    }),
    out,
  );
  let mut connected: HashSet<&str> = HashSet::new();
  for rel in &class.relations {
    connected.insert(rel.from.as_str());
    connected.insert(rel.to.as_str());
  }
  let all_nodes: Vec<&str> = class.classes.iter().map(|c| c.id.as_str()).collect();
  emit_disconnected_warnings(&all_nodes, &connected, out)
}

fn check_semantic_er(er: &ErDiagram, out: &mut Vec<Diagnostic>) -> Vec<String> {
  check_duplicate_edges_generic(
    er.relations.iter().map(|r| {
      (
        r.id.as_deref(),
        r.from.as_str(),
        r.to.as_str(),
        format!(
          "{:?}:{:?}:{}",
          r.from_card,
          r.to_card,
          normalize_edge_label(r.label.as_deref())
        ),
      )
    }),
    out,
  );
  let mut connected: HashSet<&str> = HashSet::new();
  for rel in &er.relations {
    connected.insert(rel.from.as_str());
    connected.insert(rel.to.as_str());
  }
  let all_nodes: Vec<&str> = er.entities.iter().map(|e| e.id.as_str()).collect();
  emit_disconnected_warnings(&all_nodes, &connected, out)
}

fn check_semantic_state(state: &StateDiagram, out: &mut Vec<Diagnostic>) -> Vec<String> {
  check_duplicate_edges_generic(
    state.transitions.iter().map(|t| {
      (
        t.id.as_deref(),
        t.from.as_str(),
        t.to.as_str(),
        normalize_edge_label(t.formatted_label().as_deref()),
      )
    }),
    out,
  );
  let mut connected: HashSet<&str> = HashSet::new();
  let mut out_degree: HashMap<&str, usize> = HashMap::new();
  for tr in &state.transitions {
    connected.insert(tr.from.as_str());
    connected.insert(tr.to.as_str());
    *out_degree.entry(tr.from.as_str()).or_insert(0) += 1;
  }
  for s in &state.states {
    if s.kind == StateKind::Choice {
      let deg = out_degree.get(s.id.as_str()).copied().unwrap_or(0);
      if deg < 2 {
        out.push(Diagnostic::warning(
          DiagnosticCode::IncompleteDecision,
          Some(s.id.clone()),
          format!(
            "Choice state '{}' has only {deg} outgoing transition(s) (expected >= 2)",
            s.id
          ),
          "Add at least 2 guarded outgoing transitions from this choice state, or change `kind` to `normal`.",
        ));
      }
    }
  }
  let all_nodes: Vec<&str> = state.states.iter().map(|s| s.id.as_str()).collect();
  emit_disconnected_warnings(&all_nodes, &connected, out)
}

fn check_semantic_c4(c4: &C4Diagram, out: &mut Vec<Diagnostic>) -> Vec<String> {
  check_duplicate_edges_generic(
    c4.relations.iter().map(|r| {
      (
        r.id.as_deref(),
        r.from.as_str(),
        r.to.as_str(),
        normalize_edge_label(r.formatted_label().as_deref()),
      )
    }),
    out,
  );
  let mut connected: HashSet<&str> = HashSet::new();
  for rel in &c4.relations {
    connected.insert(rel.from.as_str());
    connected.insert(rel.to.as_str());
  }
  let all_nodes: Vec<&str> = c4.elements.iter().map(|e| e.id.as_str()).collect();
  emit_disconnected_warnings(&all_nodes, &connected, out)
}

fn check_semantic_sequence(seq: &SequenceDiagram, out: &mut Vec<Diagnostic>) -> Vec<String> {
  let mut active: HashSet<&str> = HashSet::new();
  collect_seq_message_participants(&seq.events, &mut active);

  let mut unused = Vec::new();
  for p in &seq.participants {
    if !p.id.trim().is_empty() && !active.contains(p.id.as_str()) {
      unused.push(p.id.clone());
      out.push(Diagnostic::warning(
        DiagnosticCode::UnusedParticipant,
        Some(p.id.clone()),
        format!(
          "Sequence participant '{}' does not send or receive any messages",
          p.id
        ),
        format!(
          "Add message(s) involving '{}' in `diagram.events` or remove the unused participant.",
          p.id
        ),
      ));
    }
  }
  unused
}

fn collect_seq_message_participants<'a>(events: &'a [SeqEvent], active: &mut HashSet<&'a str>) {
  for event in events {
    match event {
      SeqEvent::Message(msg) => {
        active.insert(msg.from.as_str());
        active.insert(msg.to.as_str());
      }
      SeqEvent::Group(group) => {
        collect_seq_message_participants(&group.events, active);
        for branch in &group.else_branches {
          collect_seq_message_participants(&branch.events, active);
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
}

/// Builds a compact deterministic topology summary for AI self-verification.
fn build_validation_summary(doc: &Document, disconnected_ids: &[String]) -> ValidationSummary {
  let mut groups: Vec<SummaryGroup> = Vec::new();
  let mut node_ids: Vec<String> = Vec::new();

  let main_path: Vec<String> = match &doc.diagram {
    Diagram::Arch(arch) => {
      for layer in &arch.layers {
        let ids: Vec<String> = layer.nodes.iter().map(|n| n.id.clone()).collect();
        node_ids.extend(ids.iter().cloned());
        groups.push(SummaryGroup {
          id: layer.id.clone(),
          label: layer.name.replace('\n', " "),
          node_ids: ids,
        });
      }
      let mut main_edges: Vec<(Option<u8>, usize, &str, &str)> = arch
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| e.kind == EdgeKind::Main || e.step.is_some())
        .map(|(i, e)| (e.step, i, e.from.as_str(), e.to.as_str()))
        .collect();
      main_edges.sort_by_key(|&(step, idx, _, _)| (step.unwrap_or(u8::MAX), idx));
      let all_edges: Vec<(&str, &str)> = arch
        .edges
        .iter()
        .map(|e| (e.from.as_str(), e.to.as_str()))
        .collect();
      let preferred: Vec<(&str, &str)> =
        main_edges.into_iter().map(|(_, _, f, t)| (f, t)).collect();
      derive_graph_main_path(&node_ids, &preferred, &all_edges)
    }
    Diagram::Flowchart(flow) => {
      for n in &flow.nodes {
        node_ids.push(n.id.clone());
      }
      for g in &flow.groups {
        let ids: Vec<String> = flow
          .nodes
          .iter()
          .filter(|n| n.group.as_deref() == Some(g.id.as_str()))
          .map(|n| n.id.clone())
          .collect();
        groups.push(SummaryGroup {
          id: g.id.clone(),
          label: g.title.clone(),
          node_ids: ids,
        });
      }
      let preferred: Vec<(&str, &str)> = flow
        .edges
        .iter()
        .filter(|e| e.kind == EdgeKind::Main)
        .map(|e| (e.from.as_str(), e.to.as_str()))
        .collect();
      let all_edges: Vec<(&str, &str)> = flow
        .edges
        .iter()
        .map(|e| (e.from.as_str(), e.to.as_str()))
        .collect();
      derive_graph_main_path(&node_ids, &preferred, &all_edges)
    }
    Diagram::Class(class) => {
      for c in &class.classes {
        node_ids.push(c.id.clone());
      }
      for p in &class.packages {
        let ids: Vec<String> = class
          .classes
          .iter()
          .filter(|c| c.package.as_deref() == Some(p.id.as_str()))
          .map(|c| c.id.clone())
          .collect();
        groups.push(SummaryGroup {
          id: p.id.clone(),
          label: p.title.clone(),
          node_ids: ids,
        });
      }
      let all_edges: Vec<(&str, &str)> = class
        .relations
        .iter()
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
      derive_graph_main_path(&node_ids, &[], &all_edges)
    }
    Diagram::Er(er) => {
      for e in &er.entities {
        node_ids.push(e.id.clone());
      }
      for g in &er.groups {
        let ids: Vec<String> = er
          .entities
          .iter()
          .filter(|e| e.group.as_deref() == Some(g.id.as_str()))
          .map(|e| e.id.clone())
          .collect();
        groups.push(SummaryGroup {
          id: g.id.clone(),
          label: g.title.clone(),
          node_ids: ids,
        });
      }
      let all_edges: Vec<(&str, &str)> = er
        .relations
        .iter()
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
      derive_graph_main_path(&node_ids, &[], &all_edges)
    }
    Diagram::State(state) => {
      for s in &state.states {
        node_ids.push(s.id.clone());
      }
      for r in &state.regions {
        let ids: Vec<String> = state
          .states
          .iter()
          .filter(|s| s.region.as_deref() == Some(r.id.as_str()))
          .map(|s| s.id.clone())
          .collect();
        groups.push(SummaryGroup {
          id: r.id.clone(),
          label: r.title.clone(),
          node_ids: ids,
        });
      }
      let preferred: Vec<(&str, &str)> = state
        .transitions
        .iter()
        .filter(|t| t.kind == EdgeKind::Main)
        .map(|t| (t.from.as_str(), t.to.as_str()))
        .collect();
      let all_edges: Vec<(&str, &str)> = state
        .transitions
        .iter()
        .map(|t| (t.from.as_str(), t.to.as_str()))
        .collect();
      derive_graph_main_path(&node_ids, &preferred, &all_edges)
    }
    Diagram::C4(c4) => {
      for el in &c4.elements {
        node_ids.push(el.id.clone());
      }
      for b in &c4.boundaries {
        let ids: Vec<String> = c4
          .elements
          .iter()
          .filter(|el| el.boundary.as_deref() == Some(b.id.as_str()))
          .map(|el| el.id.clone())
          .collect();
        groups.push(SummaryGroup {
          id: b.id.clone(),
          label: b.title.clone(),
          node_ids: ids,
        });
      }
      let preferred: Vec<(&str, &str)> = c4
        .relations
        .iter()
        .filter(|r| r.kind == EdgeKind::Main)
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
      let all_edges: Vec<(&str, &str)> = c4
        .relations
        .iter()
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
      derive_graph_main_path(&node_ids, &preferred, &all_edges)
    }
    Diagram::Sequence(seq) => {
      for p in &seq.participants {
        node_ids.push(p.id.clone());
      }
      let mut seq_chain = Vec::new();
      collect_seq_flow_chain(&seq.events, &mut seq_chain, 32);
      seq_chain
    }
    Diagram::Mindmap(mm) => {
      collect_mindmap_ordered_ids(&mm.root, &mut node_ids);
      let mut path = vec![mm.root.id.clone()];
      for branch in &mm.root.children {
        let mut branch_ids = Vec::new();
        collect_mindmap_ordered_ids(branch, &mut branch_ids);
        groups.push(SummaryGroup {
          id: branch.id.clone(),
          label: branch.title.clone(),
          node_ids: branch_ids,
        });
        path.push(branch.id.clone());
      }
      path
    }
    Diagram::Gantt(gantt) => {
      for t in &gantt.tasks {
        node_ids.push(t.id.clone());
      }
      for sec in &gantt.sections {
        let ids: Vec<String> = gantt
          .tasks
          .iter()
          .filter(|t| t.section.as_deref() == Some(sec.id.as_str()))
          .map(|t| t.id.clone())
          .collect();
        groups.push(SummaryGroup {
          id: sec.id.clone(),
          label: sec.title.clone(),
          node_ids: ids,
        });
      }
      let deps = gantt.effective_dependencies();
      let all_edges: Vec<(&str, &str)> = deps
        .iter()
        .map(|d| (d.from.as_str(), d.to.as_str()))
        .collect();
      derive_graph_main_path(&node_ids, &[], &all_edges)
    }
  };

  ValidationSummary {
    kind: doc.kind().as_str().to_owned(),
    title: doc.meta.title.clone(),
    groups,
    node_ids,
    disconnected_node_ids: disconnected_ids.to_vec(),
    main_path,
  }
}

fn collect_mindmap_ordered_ids(node: &MindmapNode, out: &mut Vec<String>) {
  out.push(node.id.clone());
  for child in &node.children {
    collect_mindmap_ordered_ids(child, out);
  }
}

fn collect_seq_flow_chain(events: &[SeqEvent], out: &mut Vec<String>, limit: usize) {
  for event in events {
    if out.len() >= limit {
      return;
    }
    match event {
      SeqEvent::Message(msg) => {
        if out.last().map(String::as_str) != Some(msg.from.as_str()) {
          out.push(msg.from.clone());
        }
        if out.len() < limit && out.last().map(String::as_str) != Some(msg.to.as_str()) {
          out.push(msg.to.clone());
        }
      }
      SeqEvent::Group(group) => {
        collect_seq_flow_chain(&group.events, out, limit);
        for branch in &group.else_branches {
          collect_seq_flow_chain(&branch.events, out, limit);
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
}

/// Computes a bounded deterministic primary path (preferring `main`-marked edges when present,
/// falling back to the longest simple path from source nodes).
fn derive_graph_main_path(
  node_ids: &[String],
  preferred_edges: &[(&str, &str)],
  all_edges: &[(&str, &str)],
) -> Vec<String> {
  let edges = if !preferred_edges.is_empty() {
    preferred_edges
  } else {
    all_edges
  };
  if edges.is_empty() {
    return Vec::new();
  }

  let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
  let mut in_deg: HashMap<&str, usize> = HashMap::new();
  let mut endpoints_order: Vec<&str> = Vec::new();
  let mut seen_ep: HashSet<&str> = HashSet::new();

  for &(from, to) in edges {
    if from == to {
      continue;
    }
    if seen_ep.insert(from) {
      endpoints_order.push(from);
    }
    if seen_ep.insert(to) {
      endpoints_order.push(to);
    }
    let list = adj.entry(from).or_default();
    if !list.contains(&to) {
      list.push(to);
      *in_deg.entry(to).or_insert(0) += 1;
    }
  }

  if endpoints_order.is_empty() {
    return Vec::new();
  }

  let mut roots: Vec<&str> = node_ids
    .iter()
    .map(String::as_str)
    .filter(|id| adj.contains_key(id) && in_deg.get(id).copied().unwrap_or(0) == 0)
    .collect();
  if roots.is_empty() {
    roots.extend(
      endpoints_order
        .iter()
        .copied()
        .filter(|id| in_deg.get(id).copied().unwrap_or(0) == 0),
    );
  }
  if roots.is_empty() {
    roots.push(endpoints_order[0]);
  }

  const MAX_DEPTH: usize = 32;
  const MAX_VISITS: usize = 2048;

  let mut best: Vec<&str> = Vec::new();
  let mut cur: Vec<&str> = Vec::new();
  let mut in_path: HashSet<&str> = HashSet::new();
  let mut visits = 0usize;

  for &root in roots.iter().take(16) {
    if visits >= MAX_VISITS {
      break;
    }
    cur.clear();
    in_path.clear();
    dfs_longest_path(
      root,
      &adj,
      &mut cur,
      &mut in_path,
      &mut best,
      &mut visits,
      MAX_DEPTH,
      MAX_VISITS,
    );
  }

  best.into_iter().map(ToOwned::to_owned).collect()
}

#[allow(clippy::too_many_arguments)]
fn dfs_longest_path<'a>(
  node: &'a str,
  adj: &HashMap<&'a str, Vec<&'a str>>,
  cur: &mut Vec<&'a str>,
  in_path: &mut HashSet<&'a str>,
  best: &mut Vec<&'a str>,
  visits: &mut usize,
  max_depth: usize,
  max_visits: usize,
) {
  if *visits >= max_visits || cur.len() >= max_depth {
    return;
  }
  *visits += 1;
  cur.push(node);
  in_path.insert(node);
  if cur.len() > best.len() {
    best.clone_from(cur);
  }
  if let Some(neighbors) = adj.get(node) {
    for &next in neighbors {
      if *visits >= max_visits {
        break;
      }
      if !in_path.contains(next) {
        dfs_longest_path(next, adj, cur, in_path, best, visits, max_depth, max_visits);
      }
    }
  }
  in_path.remove(node);
  cur.pop();
}

fn collect_mindmap_texts(node: &MindmapNode, out: &mut Vec<(Option<String>, String)>) {
  out.push((Some(node.id.clone()), node.title.clone()));
  if let Some(note) = &node.note {
    out.push((Some(node.id.clone()), note.clone()));
  }
  if let Some(badge) = &node.badge {
    out.push((Some(node.id.clone()), badge.clone()));
  }
  for child in &node.children {
    collect_mindmap_texts(child, out);
  }
}

fn collect_seq_texts(events: &[SeqEvent], out: &mut Vec<(Option<String>, String)>) {
  for event in events {
    match event {
      SeqEvent::Message(msg) => {
        let tid = msg
          .id
          .clone()
          .or_else(|| Some(format!("{}->{}", msg.from, msg.to)));
        out.push((tid, msg.label.clone()));
      }
      SeqEvent::Group(g) => {
        out.push((g.id.clone(), g.label.clone()));
        collect_seq_texts(&g.events, out);
        for b in &g.else_branches {
          out.push((g.id.clone(), b.label.clone()));
          collect_seq_texts(&b.events, out);
        }
      }
      SeqEvent::Note(n) => {
        out.push((n.over.first().cloned(), n.text.clone()));
      }
      SeqEvent::Divider(d) => {
        out.push((None, d.label.clone()));
      }
    }
  }
}

fn collect_entity_index(diagram: &Diagram) -> EntityIndex {
  let mut node_ids = HashSet::new();
  let mut edge_keys = HashSet::new();
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();

  match diagram {
    Diagram::Arch(arch) => {
      for layer in &arch.layers {
        for node in &layer.nodes {
          node_ids.insert(node.id.clone());
        }
      }
      for edge in &arch.edges {
        let idx = next_pair_index(&mut pair_counts, &edge.from, &edge.to, edge.id.is_some());
        edge_keys.insert(deterministic_edge_key(
          edge.id.as_deref(),
          &edge.from,
          &edge.to,
          idx,
        ));
      }
    }
    Diagram::Mindmap(mindmap) => {
      collect_mindmap_ids(&mindmap.root, &mut node_ids);
      for rel in &mindmap.relations {
        let idx = next_pair_index(&mut pair_counts, &rel.from, &rel.to, rel.id.is_some());
        edge_keys.insert(deterministic_edge_key(
          rel.id.as_deref(),
          &rel.from,
          &rel.to,
          idx,
        ));
      }
    }
    Diagram::Sequence(seq) => {
      for p in &seq.participants {
        node_ids.insert(p.id.clone());
      }
      collect_seq_edge_keys(&seq.events, &mut pair_counts, &mut edge_keys);
    }
    Diagram::Flowchart(flow) => {
      for g in &flow.groups {
        node_ids.insert(g.id.clone());
      }
      for n in &flow.nodes {
        node_ids.insert(n.id.clone());
      }
      for edge in &flow.edges {
        let idx = next_pair_index(&mut pair_counts, &edge.from, &edge.to, edge.id.is_some());
        edge_keys.insert(deterministic_edge_key(
          edge.id.as_deref(),
          &edge.from,
          &edge.to,
          idx,
        ));
      }
    }
    Diagram::Class(class) => {
      for p in &class.packages {
        node_ids.insert(p.id.clone());
      }
      for c in &class.classes {
        node_ids.insert(c.id.clone());
      }
      for r in &class.relations {
        let idx = next_pair_index(&mut pair_counts, &r.from, &r.to, r.id.is_some());
        edge_keys.insert(deterministic_edge_key(r.id.as_deref(), &r.from, &r.to, idx));
      }
    }
    Diagram::Er(er) => {
      for g in &er.groups {
        node_ids.insert(g.id.clone());
      }
      for e in &er.entities {
        node_ids.insert(e.id.clone());
      }
      for r in &er.relations {
        let idx = next_pair_index(&mut pair_counts, &r.from, &r.to, r.id.is_some());
        edge_keys.insert(deterministic_edge_key(r.id.as_deref(), &r.from, &r.to, idx));
      }
    }
    Diagram::State(state) => {
      for r in &state.regions {
        node_ids.insert(r.id.clone());
      }
      for s in &state.states {
        node_ids.insert(s.id.clone());
      }
      for t in &state.transitions {
        let idx = next_pair_index(&mut pair_counts, &t.from, &t.to, t.id.is_some());
        edge_keys.insert(deterministic_edge_key(t.id.as_deref(), &t.from, &t.to, idx));
      }
    }
    Diagram::C4(c4) => {
      for b in &c4.boundaries {
        node_ids.insert(b.id.clone());
      }
      for el in &c4.elements {
        node_ids.insert(el.id.clone());
      }
      for r in &c4.relations {
        let idx = next_pair_index(&mut pair_counts, &r.from, &r.to, r.id.is_some());
        edge_keys.insert(deterministic_edge_key(r.id.as_deref(), &r.from, &r.to, idx));
      }
    }
    Diagram::Gantt(gantt) => {
      for sec in &gantt.sections {
        node_ids.insert(sec.id.clone());
      }
      for task in &gantt.tasks {
        node_ids.insert(task.id.clone());
      }
      for dep in gantt.effective_dependencies() {
        edge_keys.insert(dep.key);
      }
    }
  }

  EntityIndex {
    node_ids,
    edge_keys,
  }
}

fn next_pair_index(
  pair_counts: &mut HashMap<(String, String), usize>,
  from: &str,
  to: &str,
  has_explicit_id: bool,
) -> usize {
  if has_explicit_id {
    return 0;
  }
  let entry = pair_counts
    .entry((from.to_owned(), to.to_owned()))
    .or_insert(0);
  let idx = *entry;
  *entry += 1;
  idx
}

fn collect_mindmap_ids(node: &MindmapNode, out: &mut HashSet<String>) {
  out.insert(node.id.clone());
  for child in &node.children {
    collect_mindmap_ids(child, out);
  }
}

fn collect_seq_edge_keys(
  events: &[SeqEvent],
  pair_counts: &mut HashMap<(String, String), usize>,
  edge_keys: &mut HashSet<String>,
) {
  for event in events {
    match event {
      SeqEvent::Message(msg) => {
        let idx = next_pair_index(pair_counts, &msg.from, &msg.to, msg.id.is_some());
        edge_keys.insert(deterministic_edge_key(
          msg.id.as_deref(),
          &msg.from,
          &msg.to,
          idx,
        ));
      }
      SeqEvent::Group(group) => {
        collect_seq_edge_keys(&group.events, pair_counts, edge_keys);
        for branch in &group.else_branches {
          collect_seq_edge_keys(&branch.events, pair_counts, edge_keys);
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::diagnostics::Severity;
  use crate::ir::{
    Corridor, DiagramKind, EdgeOverride, NodeOverride, Overrides, Side, ViewportState,
  };
  #[cfg(feature = "schema")]
  use crate::ir::{diagram_kind_schema, document_json_schema_pretty};

  const FIXTURE_ARCH: &str = include_str!("../../../../fixtures/arch-engine.specdraw.yaml");
  const FIXTURE_MINDMAP: &str = include_str!("../../../../fixtures/mindmap-roadmap.specdraw.yaml");
  const FIXTURE_SEQUENCE: &str =
    include_str!("../../../../fixtures/sequence-self-heal.specdraw.yaml");
  const FIXTURE_FLOWCHART: &str =
    include_str!("../../../../fixtures/flowchart-ecommerce.specdraw.yaml");
  const FIXTURE_CLASS: &str = include_str!("../../../../fixtures/class-order-domain.specdraw.yaml");
  const FIXTURE_ER: &str = include_str!("../../../../fixtures/er-saas-billing.specdraw.yaml");
  const FIXTURE_STATE: &str =
    include_str!("../../../../fixtures/state-order-lifecycle.specdraw.yaml");
  const FIXTURE_C4: &str =
    include_str!("../../../../fixtures/c4-ecommerce-containers.specdraw.yaml");
  const FIXTURE_GANTT: &str =
    include_str!("../../../../fixtures/gantt-release-roadmap.specdraw.yaml");

  fn assert_lossless_round_trip(yaml_src: &str, expected_kind: DiagramKind) {
    let from_yaml = Document::from_yaml(yaml_src).expect("golden YAML should parse");
    assert_eq!(from_yaml.kind(), expected_kind);

    let report = from_yaml.validate();
    assert!(
      report.ok,
      "golden fixture should pass validation, got: {:?}",
      report.diagnostics
    );
    assert_eq!(report.error_count, 0);
    assert_eq!(report.warning_count, 0);

    // YAML -> Document -> JSON -> Document -> YAML -> Document lossless equality.
    let json = from_yaml.to_json_pretty().expect("serialize JSON");
    let from_json = Document::from_json(&json).expect("parse JSON");
    assert_eq!(from_yaml, from_json);

    let auto_parsed = Document::parse(&json).expect("auto parse JSON");
    assert_eq!(from_yaml, auto_parsed);

    let yaml_again = from_json.to_yaml().expect("serialize YAML");
    let reparsed_yaml = Document::from_yaml(&yaml_again).expect("reparse YAML");
    assert_eq!(from_yaml, reparsed_yaml);
  }

  #[test]
  fn golden_fixtures_round_trip_and_validate() {
    assert_lossless_round_trip(FIXTURE_ARCH, DiagramKind::Arch);
    assert_lossless_round_trip(FIXTURE_MINDMAP, DiagramKind::Mindmap);
    assert_lossless_round_trip(FIXTURE_SEQUENCE, DiagramKind::Sequence);
    assert_lossless_round_trip(FIXTURE_FLOWCHART, DiagramKind::Flowchart);
    assert_lossless_round_trip(FIXTURE_CLASS, DiagramKind::Class);
    assert_lossless_round_trip(FIXTURE_ER, DiagramKind::Er);
    assert_lossless_round_trip(FIXTURE_STATE, DiagramKind::State);
    assert_lossless_round_trip(FIXTURE_C4, DiagramKind::C4);
    assert_lossless_round_trip(FIXTURE_GANTT, DiagramKind::Gantt);
  }

  #[test]
  fn validates_class_er_state_error_cases_and_overrides() {
    // 1. Class diagram: package parent cycle, duplicate id, unknown relation endpoint, orphan override.
    let bad_class = r#"
version: "0.1"
meta:
  title: "Bad Class"
  forbidden: ["SECRET"]
diagram:
  kind: "class"
  packages:
    - { id: "p1", title: "P1", parent: "p2" }
    - { id: "p2", title: "P2", parent: "p1" }
  classes:
    - { id: "c1", name: "SECRET_Class", package: "missing_pkg" }
  relations:
    - { from: "c1", to: "ghost", kind: "inheritance" }
overrides:
  nodes:
    stale_cls: { dx: 8 }
"#;
    let doc = Document::from_yaml(bad_class).expect("parse bad class");
    let rep = doc.validate();
    assert!(!rep.ok);
    let codes: HashSet<DiagnosticCode> = rep.diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.contains(&DiagnosticCode::GroupCycle));
    assert!(codes.contains(&DiagnosticCode::UnknownRef));
    assert!(codes.contains(&DiagnosticCode::ForbiddenToken));
    assert!(codes.contains(&DiagnosticCode::OrphanOverride));

    // 2. Empty ER and State diagrams must emit EMPTY_DIAGRAM.
    let empty_er = r#"
version: "0.1"
meta: { title: "Empty ER" }
diagram:
  kind: "er"
  entities: []
"#;
    let er_rep = Document::from_yaml(empty_er).expect("parse").validate();
    assert!(!er_rep.ok);
    assert!(
      er_rep
        .diagnostics
        .iter()
        .any(|d| d.code == DiagnosticCode::EmptyDiagram)
    );

    let empty_state = r#"
version: "0.1"
meta: { title: "Empty State" }
diagram:
  kind: "state"
  states: []
"#;
    let st_rep = Document::from_yaml(empty_state).expect("parse").validate();
    assert!(!st_rep.ok);
    assert!(
      st_rep
        .diagnostics
        .iter()
        .any(|d| d.code == DiagnosticCode::EmptyDiagram)
    );

    // 3. Schemas export cleanly for Class, Er, State, C4, and Gantt.
    #[cfg(feature = "schema")]
    for kind in [
      DiagramKind::Class,
      DiagramKind::Er,
      DiagramKind::State,
      DiagramKind::C4,
      DiagramKind::Gantt,
    ] {
      let s = serde_json::to_string(&diagram_kind_schema(kind)).expect("schema json");
      assert!(s.contains("properties"));
    }

    // 5. Gantt reverse validation: bad dates, end < start, progress > 100, `after` cycle,
    //    dangling section/dep ref, forbidden token, and orphan override must all be caught,
    //    then turn green once fixed.
    let bad_gantt = r#"
version: "0.1"
meta:
  title: "Bad Gantt"
  forbidden: ["DRAFT_SECRET"]
diagram:
  kind: "gantt"
  today: "2026-02-30"
  sections:
    - { id: "s1", title: "Phase 1" }
  tasks:
    - { id: "t1", label: "DRAFT_SECRET Spec", section: "missing_sec", start: "2026-03-20", end: "2026-03-10", duration: "bad", progress: 120, after: ["t2"] }
    - { id: "t2", label: "Build", section: "s1", after: ["t1"], duration: "5d" }
  dependencies:
    - { from: "t1", to: "ghost", color: "not-hex" }
overrides:
  nodes:
    stale_task: { dx: 8 }
"#;
    let bad_gantt_rep = Document::from_yaml(bad_gantt)
      .expect("parse bad gantt")
      .validate();
    assert!(!bad_gantt_rep.ok);
    let g_codes: HashSet<DiagnosticCode> =
      bad_gantt_rep.diagnostics.iter().map(|d| d.code).collect();
    assert!(g_codes.contains(&DiagnosticCode::IrSyntaxError));
    assert!(g_codes.contains(&DiagnosticCode::GroupCycle));
    assert!(g_codes.contains(&DiagnosticCode::UnknownRef));
    assert!(g_codes.contains(&DiagnosticCode::ForbiddenToken));
    assert!(g_codes.contains(&DiagnosticCode::OrphanOverride));

    let good_gantt = r#"
version: "0.1"
meta:
  title: "Good Gantt"
  forbidden: ["DRAFT_SECRET"]
diagram:
  kind: "gantt"
  today: "2026-03-18"
  sections:
    - { id: "s1", title: "Phase 1", tone: "blue" }
  tasks:
    - { id: "t1", label: "Architecture Spec", section: "s1", start: "2026-03-10", duration: "10d", status: "done", progress: 100 }
    - { id: "t2", label: "Core Build", section: "s1", after: ["t1"], duration: "5d", status: "active", progress: 60 }
  dependencies:
    - { from: "t1", to: "t2", kind: "main" }
"#;
    let good_gantt_doc = Document::from_yaml(good_gantt).expect("parse good gantt");
    let good_gantt_rep = good_gantt_doc.validate();
    assert!(
      good_gantt_rep.ok && good_gantt_rep.warning_count == 0,
      "expected clean gantt validation, got: {:?}",
      good_gantt_rep.diagnostics
    );
    // Explicit dependency deduplicates implicit `after` link so edge count is 1.
    assert_eq!(good_gantt_rep.metrics.edge_count, 1);

    // 4. Empty C4 and invalid C4 boundary cycle/dangling ref must be caught.
    let bad_c4 = r#"
version: "0.1"
meta:
  title: "Bad C4"
  forbidden: ["INTERNAL_SECRET"]
diagram:
  kind: "c4"
  boundaries:
    - { id: "b1", title: "B1", parent: "b2" }
    - { id: "b2", title: "B2", parent: "b1" }
  elements:
    - { id: "e1", name: "API", technology: "INTERNAL_SECRET", boundary: "missing_b" }
  relations:
    - { from: "e1", to: "ghost", label: "calls" }
overrides:
  nodes:
    stale_c4: { dx: 8 }
"#;
    let c4_rep = Document::from_yaml(bad_c4)
      .expect("parse bad c4")
      .validate();
    assert!(!c4_rep.ok);
    let c4_codes: HashSet<DiagnosticCode> = c4_rep.diagnostics.iter().map(|d| d.code).collect();
    assert!(c4_codes.contains(&DiagnosticCode::GroupCycle));
    assert!(c4_codes.contains(&DiagnosticCode::UnknownRef));
    assert!(c4_codes.contains(&DiagnosticCode::ForbiddenToken));
    assert!(c4_codes.contains(&DiagnosticCode::OrphanOverride));
  }

  #[test]
  fn spec_section_6_minimal_json_parses_and_validates() {
    let json = r#"{
      "version": "0.1",
      "meta": { "slug": "minimal-mindmap", "title": "极简思维导图" },
      "theme": { "preset": "editorial-dark" },
      "diagram": {
        "kind": "mindmap",
        "layout": "balanced",
        "root": {
          "id": "root",
          "title": "核心主题",
          "children": [
            { "id": "c1", "title": "分支 A", "tone": "blue" },
            { "id": "c2", "title": "分支 B", "tone": "green" }
          ]
        }
      }
    }"#;
    let doc = Document::parse(json).expect("minimal JSON should parse");
    assert!(doc.validate().ok);
    let yaml = doc.to_yaml().expect("convert to YAML");
    assert_eq!(doc, Document::from_yaml(&yaml).expect("reparse YAML"));
  }

  #[test]
  fn deny_unknown_fields_rejects_hallucinated_keys_in_yaml_and_json() {
    let bad_yaml = r#"
version: "0.1"
meta:
  title: "Bad"
  hallucinated_key: true
diagram:
  kind: "mindmap"
  root: { id: "r", title: "Root" }
"#;
    assert!(Document::from_yaml(bad_yaml).is_err());

    let bad_diagram_yaml = r#"
version: "0.1"
meta:
  title: "Bad"
diagram:
  kind: "flowchart"
  bogus_field: 123
  nodes:
    - { id: "a", label: "A" }
"#;
    assert!(Document::from_yaml(bad_diagram_yaml).is_err());

    let bad_json = r#"{
      "version": "0.1",
      "meta": { "title": "Bad" },
      "diagram": {
        "kind": "flowchart",
        "nodes": [{ "id": "a", "label": "A", "unknown_prop": 1 }]
      }
    }"#;
    assert!(Document::from_json(bad_json).is_err());
  }

  #[cfg(feature = "schema")]
  #[test]
  fn schemars_exports_valid_document_and_kind_schemas() {
    let schema_json = document_json_schema_pretty().expect("schema json");
    let parsed: serde_json::Value = serde_json::from_str(&schema_json).expect("valid JSON");
    assert!(parsed.get("$schema").is_some());
    assert!(parsed.get("properties").is_some());

    for kind in [
      DiagramKind::Arch,
      DiagramKind::C4,
      DiagramKind::Gantt,
      DiagramKind::Mindmap,
      DiagramKind::Sequence,
      DiagramKind::Flowchart,
      DiagramKind::Class,
      DiagramKind::Er,
      DiagramKind::State,
    ] {
      let s = diagram_kind_schema(kind);
      let txt = serde_json::to_string(&s).expect("serialize kind schema");
      assert!(txt.contains("properties"));
    }
  }

  #[test]
  fn detects_duplicate_ids_unknown_refs_and_group_cycles() {
    let broken = r#"
version: "0.1"
meta:
  title: "Broken Flowchart"
diagram:
  kind: "flowchart"
  groups:
    - { id: "g1", title: "G1", parent: "g2" }
    - { id: "g2", title: "G2", parent: "g1" }
    - { id: "g3", title: "G3", parent: "missing_parent" }
  nodes:
    - { id: "n1", label: "N1", group: "missing_group" }
    - { id: "g1", label: "Collides With Group" }
  edges:
    - { from: "n1", to: "ghost" }
"#;
    let doc = Document::from_yaml(broken).expect("syntactically valid YAML");
    let report = doc.validate();
    assert!(!report.ok);

    let codes: HashSet<DiagnosticCode> = report.diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.contains(&DiagnosticCode::DuplicateId));
    assert!(codes.contains(&DiagnosticCode::UnknownRef));
    assert!(codes.contains(&DiagnosticCode::GroupCycle));
  }

  #[test]
  fn detects_empty_diagram_version_mismatch_and_forbidden_token() {
    let broken = r#"
version: "9.9"
meta:
  title: "包含示意图的架构"
  forbidden: ["示意图"]
diagram:
  kind: "arch"
  layers: []
"#;
    let doc = Document::from_yaml(broken).expect("parse");
    let report = doc.validate();
    assert!(!report.ok);

    let codes: HashSet<DiagnosticCode> = report.diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.contains(&DiagnosticCode::IrSyntaxError));
    assert!(codes.contains(&DiagnosticCode::EmptyDiagram));
    assert!(codes.contains(&DiagnosticCode::ForbiddenToken));
  }

  #[test]
  fn overrides_merge_resolve_and_warn_on_orphans_without_failing() {
    let mut doc = Document::from_yaml(FIXTURE_FLOWCHART).expect("parse flowchart");

    let mut incoming = Overrides {
      viewport: Some(ViewportState {
        zoom: 1.25,
        pan_x: 40.0,
        pan_y: -16.0,
      }),
      ..Overrides::default()
    };
    incoming.nodes.insert(
      "pay_req".to_owned(),
      NodeOverride {
        dx: 16.0,
        dy: -8.0,
        width: Some(240.0),
        ..NodeOverride::default()
      },
    );
    incoming.nodes.insert(
      "deleted_node".to_owned(),
      NodeOverride {
        dx: 8.0,
        ..NodeOverride::default()
      },
    );
    // Explicit edge id override
    incoming.edges.insert(
      "e_pay_retry".to_owned(),
      EdgeOverride {
        from_side: Some(Side::Right),
        to_side: Some(Side::Right),
        corridor: Some(Corridor::Right),
        label_dx: 8.0,
        label_dy: -12.0,
        tone: Some(crate::ir::Tone::Purple),
        color: Some("#7C3AED".to_owned()),
        animated: Some(true),
        waypoints: vec![crate::ir::Waypoint { x: 320.0, y: 180.0 }],
        ..EdgeOverride::default()
      },
    );
    // Implicit deterministic edge key override (`from->to`)
    incoming.edges.insert(
      "start->auth".to_owned(),
      EdgeOverride {
        label_dx: 4.0,
        ..EdgeOverride::default()
      },
    );
    // Stale edge override
    incoming.edges.insert(
      "old_a->old_b".to_owned(),
      EdgeOverride {
        label_dy: 8.0,
        ..EdgeOverride::default()
      },
    );

    let warnings = doc.merge_overrides(incoming);
    assert_eq!(warnings.len(), 2);
    assert!(
      warnings
        .iter()
        .all(|w| { w.code == DiagnosticCode::OrphanOverride && w.severity == Severity::Warning })
    );

    // Document remains valid (`ok: true`) with 2 warnings.
    let report = doc.validate();
    assert!(report.ok);
    assert_eq!(report.error_count, 0);
    assert_eq!(report.warning_count, 2);

    // Second incremental drag accumulates deltas on the same node.
    let mut second = Overrides::default();
    second.nodes.insert(
      "pay_req".to_owned(),
      NodeOverride {
        dx: 8.0,
        dy: 16.0,
        ..NodeOverride::default()
      },
    );
    let _ = doc.merge_overrides(second);

    let resolved = doc.resolve_overrides();
    let pay_ov = resolved.nodes.get("pay_req").expect("active node override");
    assert_eq!(pay_ov.dx, 24.0);
    assert_eq!(pay_ov.dy, 8.0);
    assert_eq!(pay_ov.width, Some(240.0));
    assert!(resolved.edges.contains_key("e_pay_retry"));
    assert!(resolved.edges.contains_key("start->auth"));
    assert!(!resolved.nodes.contains_key("deleted_node"));

    // Prune removes stale overrides cleanly.
    let pruned = doc.prune_orphan_overrides();
    assert_eq!(pruned.len(), 2);
    let clean_report = doc.validate();
    assert!(clean_report.ok);
    assert_eq!(clean_report.warning_count, 0);
  }

  #[test]
  fn deterministic_edge_keys_disambiguate_parallel_edges() {
    assert_eq!(deterministic_edge_key(Some("e1"), "a", "b", 0), "e1");
    assert_eq!(deterministic_edge_key(None, "a", "b", 0), "a->b");
    assert_eq!(deterministic_edge_key(None, "a", "b", 1), "a->b#1");
    assert_eq!(deterministic_edge_key(None, "a", "b", 2), "a->b#2");
  }

  #[test]
  fn arch_validates_layer_refs_grid_bounds_step_and_enclose_cycles() {
    let yaml = r#"
version: "0.1"
meta:
  title: "Arch Edge Cases"
diagram:
  kind: "arch"
  layers:
    - id: "l1"
      name: "Layer 1"
      tone: "blue"
      nodes:
        - { id: "a", title: "A", col: 10.0, span: 3.5, enclose: ["b"] }
        - { id: "b", title: "B", enclose: ["a"] }
  edges:
    - { from: "a", to: "layer:l1", step: 1 }
    - { from: "a", to: "layer:missing", step: 0 }
"#;
    let doc = Document::from_yaml(yaml).expect("parse arch");
    let report = doc.validate();
    assert!(!report.ok);
    let codes: HashSet<DiagnosticCode> = report.diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.contains(&DiagnosticCode::IrSyntaxError));
    assert!(codes.contains(&DiagnosticCode::GroupCycle));
    assert!(codes.contains(&DiagnosticCode::UnknownRef));
    // Valid `layer:l1` endpoint should NOT be flagged as UNKNOWN_REF.
    assert!(
      !report
        .diagnostics
        .iter()
        .any(|d| d.message.contains("layer:l1"))
    );
  }

  #[test]
  fn sequence_and_mindmap_validate_nested_refs_and_duplicates() {
    let seq_yaml = r#"
version: "0.1"
meta:
  title: "Broken Sequence"
diagram:
  kind: "sequence"
  participants:
    - { id: "a", label: "A" }
    - { id: "b", label: "B" }
  events:
    - type: "group"
      id: "g1"
      kind: "alt"
      label: "Branch"
      events:
        - { type: "message", id: "g1", from: "a", to: "b", label: "Dup ID" }
      else_branches:
        - label: "Else"
          events:
            - { type: "message", from: "a", to: "ghost", label: "Unknown" }
    - { type: "note", over: [], text: "Empty target" }
"#;
    let seq_doc = Document::from_yaml(seq_yaml).expect("parse seq");
    let seq_rep = seq_doc.validate();
    assert!(!seq_rep.ok);
    let seq_codes: HashSet<DiagnosticCode> = seq_rep.diagnostics.iter().map(|d| d.code).collect();
    assert!(seq_codes.contains(&DiagnosticCode::DuplicateId));
    assert!(seq_codes.contains(&DiagnosticCode::UnknownRef));
    assert!(seq_codes.contains(&DiagnosticCode::IrSyntaxError));

    let mm_yaml = r#"
version: "0.1"
meta:
  title: "Broken Mindmap"
diagram:
  kind: "mindmap"
  root:
    id: "r"
    title: "Root"
    children:
      - id: "c1"
        title: "C1"
        children:
          - { id: "r", title: "Dup root id" }
  relations:
    - { from: "c1", to: "nope" }
"#;
    let mm_doc = Document::from_yaml(mm_yaml).expect("parse mindmap");
    let mm_rep = mm_doc.validate();
    assert!(!mm_rep.ok);
    let mm_codes: HashSet<DiagnosticCode> = mm_rep.diagnostics.iter().map(|d| d.code).collect();
    assert!(mm_codes.contains(&DiagnosticCode::DuplicateId));
    assert!(mm_codes.contains(&DiagnosticCode::UnknownRef));
  }

  #[test]
  fn rejects_out_of_range_canvas_and_override_numerics_and_accepts_fixed_doc() {
    let extreme_yaml = r#"
version: "0.1"
meta:
  title: "Extreme Bounds Reverse Validation"
canvas:
  width: 999999
  height: 40
  padding: 2048
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "A" }
    - { id: "b", label: "B" }
  edges:
    - { from: "a", to: "b", label: "go" }
overrides:
  viewport: { zoom: 128.0, pan_x: 250000.0, pan_y: 0.0 }
  nodes:
    a: { x: 1000000.0, y: 120.0, dx: 40000.0, dy: 0.0, width: 20000.0 }
  edges:
    "a->b":
      label_dx: -50000.0
      waypoints:
        - { x: 100.0, y: 9999999.0 }
"#;
    let bad_doc = Document::from_yaml(extreme_yaml).expect("parse extreme yaml");
    let bad_rep = bad_doc.validate();
    assert!(!bad_rep.ok, "extreme numeric bounds must fail validation");
    let ir_errors: Vec<&str> = bad_rep
      .diagnostics
      .iter()
      .filter(|d| d.code == DiagnosticCode::IrSyntaxError)
      .map(|d| d.message.as_str())
      .collect();
    assert!(ir_errors.iter().any(|m| m.contains("canvas.width")));
    assert!(ir_errors.iter().any(|m| m.contains("canvas.height")));
    assert!(ir_errors.iter().any(|m| m.contains("canvas.padding")));
    assert!(
      ir_errors
        .iter()
        .any(|m| m.contains("overrides.nodes.a x/y"))
    );
    assert!(
      ir_errors
        .iter()
        .any(|m| m.contains("overrides.nodes.a dx/dy"))
    );
    assert!(
      ir_errors
        .iter()
        .any(|m| m.contains("overrides.nodes.a.width"))
    );
    assert!(ir_errors.iter().any(|m| m.contains("label_dx/label_dy")));
    assert!(ir_errors.iter().any(|m| m.contains("waypoints[0]")));
    assert!(ir_errors.iter().any(|m| m.contains("overrides.viewport")));

    // Reverse check: bringing every field inside bounds turns validation green.
    let fixed_yaml = r#"
version: "0.1"
meta:
  title: "Extreme Bounds Reverse Validation"
canvas:
  width: 1440
  height: 880
  padding: 36
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "A" }
    - { id: "b", label: "B" }
  edges:
    - { from: "a", to: "b", label: "go" }
overrides:
  viewport: { zoom: 1.5, pan_x: 120.0, pan_y: -40.0 }
  nodes:
    a: { x: 8000.0, y: 120.0, dx: 16.0, dy: 0.0, width: 240.0 }
  edges:
    "a->b":
      label_dx: -12.0
      waypoints:
        - { x: 400.0, y: 240.0 }
"#;
    let good_doc = Document::from_yaml(fixed_yaml).expect("parse fixed yaml");
    let good_rep = good_doc.validate();
    assert!(
      good_rep.ok && good_rep.error_count == 0,
      "valid bounded document should pass, got: {:?}",
      good_rep.diagnostics
    );
  }

  #[test]
  fn semantic_lint_reverse_verification_all_five_ir_rules_and_topology_summary() {
    // 1. DISCONNECTED_NODE: RED -> GREEN
    let disconnected_yaml = r#"
version: "0.1"
meta: { title: "Disconnected Node Check" }
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "Start", shape: "start" }
    - { id: "b", label: "Process" }
    - { id: "orphan", label: "Forgotten Service" }
  edges:
    - { from: "a", to: "b", kind: "main" }
"#;
    let red = Document::from_yaml(disconnected_yaml)
      .expect("parse")
      .validate();
    assert!(red.ok, "semantic rules emit warnings, not hard errors");
    assert!(red.diagnostics.iter().any(|d| {
      d.code == DiagnosticCode::DisconnectedNode
        && d.severity == Severity::Warning
        && d.target_id.as_deref() == Some("orphan")
    }));
    let sum = red.summary.as_ref().expect("summary populated");
    assert_eq!(sum.kind, "flowchart");
    assert_eq!(sum.node_ids, vec!["a", "b", "orphan"]);
    assert_eq!(sum.disconnected_node_ids, vec!["orphan"]);
    assert_eq!(sum.main_path, vec!["a", "b"]);

    let connected_yaml =
      format!("{disconnected_yaml}    - {{ from: \"b\", to: \"orphan\", kind: \"main\" }}\n");
    let green = Document::from_yaml(&connected_yaml)
      .expect("parse")
      .validate();
    assert_eq!(green.warning_count, 0);
    assert!(
      green
        .summary
        .as_ref()
        .expect("summary")
        .disconnected_node_ids
        .is_empty()
    );
    assert_eq!(
      green.summary.as_ref().expect("summary").main_path,
      vec!["a", "b", "orphan"]
    );

    // 2. DUPLICATE_EDGE: RED -> GREEN (distinct labels allowed, identical parallel edge warned)
    let dup_yaml = r#"
version: "0.1"
meta: { title: "Duplicate Edge Check" }
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "API" }
    - { id: "b", label: "DB" }
  edges:
    - { from: "a", to: "b", label: "Query" }
    - { from: "a", to: "b", label: "  query  " }
"#;
    let dup_red = Document::from_yaml(dup_yaml).expect("parse").validate();
    assert!(
      dup_red
        .diagnostics
        .iter()
        .any(|d| d.code == DiagnosticCode::DuplicateEdge && d.severity == Severity::Warning)
    );
    let dup_green = Document::from_yaml(&dup_yaml.replace("  query  ", "Mutate"))
      .expect("parse")
      .validate();
    assert_eq!(dup_green.warning_count, 0);

    // 3. INCOMPLETE_DECISION: RED -> GREEN
    let dec_red_yaml = r#"
version: "0.1"
meta: { title: "Incomplete Decision Check" }
diagram:
  kind: "flowchart"
  nodes:
    - { id: "start", label: "Start", shape: "start" }
    - { id: "gate", label: "Valid?", shape: "decision" }
    - { id: "ok", label: "Proceed" }
  edges:
    - { from: "start", to: "gate" }
    - { from: "gate", to: "ok", label: "Yes" }
"#;
    let dec_red = Document::from_yaml(dec_red_yaml).expect("parse").validate();
    assert!(dec_red.diagnostics.iter().any(|d| {
      d.code == DiagnosticCode::IncompleteDecision && d.target_id.as_deref() == Some("gate")
    }));
    let dec_green_yaml = r#"
version: "0.1"
meta: { title: "Complete Decision Check" }
diagram:
  kind: "flowchart"
  nodes:
    - { id: "start", label: "Start", shape: "start" }
    - { id: "gate", label: "Valid?", shape: "decision" }
    - { id: "ok", label: "Proceed" }
    - { id: "fail", label: "Reject" }
  edges:
    - { from: "start", to: "gate" }
    - { from: "gate", to: "ok", label: "Yes" }
    - { from: "gate", to: "fail", label: "No" }
"#;
    let dec_green = Document::from_yaml(dec_green_yaml)
      .expect("parse")
      .validate();
    assert_eq!(dec_green.warning_count, 0);

    // 4. UNUSED_PARTICIPANT: RED -> GREEN
    let seq_red_yaml = r#"
version: "0.1"
meta: { title: "Unused Participant Check" }
diagram:
  kind: "sequence"
  participants:
    - { id: "client", label: "Client" }
    - { id: "api", label: "API" }
    - { id: "ghost", label: "Unused Cache" }
  events:
    - { type: "message", from: "client", to: "api", label: "GET /items" }
"#;
    let seq_red = Document::from_yaml(seq_red_yaml).expect("parse").validate();
    assert!(seq_red.diagnostics.iter().any(|d| {
      d.code == DiagnosticCode::UnusedParticipant && d.target_id.as_deref() == Some("ghost")
    }));
    assert_eq!(
      seq_red
        .summary
        .as_ref()
        .expect("seq summary")
        .disconnected_node_ids,
      vec!["ghost"]
    );
    let seq_green_yaml = format!(
      "{seq_red_yaml}    - {{ type: \"message\", from: \"api\", to: \"ghost\", label: \"GET cache\" }}\n"
    );
    let seq_green = Document::from_yaml(&seq_green_yaml)
      .expect("parse")
      .validate();
    assert_eq!(seq_green.warning_count, 0);
    assert_eq!(
      seq_green.summary.as_ref().expect("seq summary").main_path,
      vec!["client", "api", "ghost"]
    );

    // 5. PLACEHOLDER_TEXT: RED -> GREEN (and no false positive on words like "Methodology")
    let ph_red_yaml = r#"
version: "0.1"
meta: { title: "Auth Flow Check" }
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "TODO: add auth step" }
    - { id: "b", label: "Methodology Engine" }
  edges:
    - { from: "a", to: "b", label: "..." }
"#;
    let ph_red = Document::from_yaml(ph_red_yaml).expect("parse").validate();
    assert!(ph_red.diagnostics.iter().any(|d| {
      d.code == DiagnosticCode::PlaceholderText && d.target_id.as_deref() == Some("a")
    }));
    assert!(ph_red.diagnostics.iter().any(|d| {
      d.code == DiagnosticCode::PlaceholderText && d.target_id.as_deref() == Some("a->b")
    }));
    assert!(
      !ph_red
        .diagnostics
        .iter()
        .any(|d| d.code == DiagnosticCode::PlaceholderText && d.target_id.as_deref() == Some("b")),
      "'Methodology' must not falsely trigger 'todo' placeholder warning"
    );
    let ph_green_yaml = ph_red_yaml
      .replace("TODO: add auth step", "JWT Auth Verification")
      .replace("label: \"...\"", "label: \"verified\"");
    let ph_green = Document::from_yaml(&ph_green_yaml)
      .expect("parse")
      .validate();
    assert_eq!(ph_green.warning_count, 0);
  }

  #[test]
  fn tech_icon_validation_red_to_green_with_did_you_mean_across_arch_flow_c4() {
    // 1. RED: unknown aliases & typos across Arch, Flowchart, and C4.
    let arch_bad = r#"
version: "0.1"
meta: { title: "Icon Check Arch" }
diagram:
  kind: "arch"
  layers:
    - id: "core"
      name: "Core"
      tone: "blue"
      nodes:
        - { id: "api", title: "API", icon: "rost" }
        - { id: "db", title: "DB", icon: "postgresql" }
  edges:
    - { from: "api", to: "db" }
"#;
    let rep_arch = Document::from_yaml(arch_bad).expect("parse").validate();
    assert!(!rep_arch.ok);
    assert_eq!(rep_arch.error_count, 2);
    assert!(rep_arch.diagnostics.iter().any(|d| {
      d.code == DiagnosticCode::IrSyntaxError
        && d.target_id.as_deref() == Some("api")
        && d.suggestion.contains("Did you mean \"rust\"")
    }));
    assert!(rep_arch.diagnostics.iter().any(|d| {
      d.code == DiagnosticCode::IrSyntaxError
        && d.target_id.as_deref() == Some("db")
        && d.suggestion.contains("Did you mean \"postgres\"")
    }));

    // GREEN after fixing to canonical names.
    let arch_good = arch_bad
      .replace("\"rost\"", "\"rust\"")
      .replace("\"postgresql\"", "\"postgres\"");
    let rep_arch_ok = Document::from_yaml(&arch_good).expect("parse").validate();
    assert!(
      rep_arch_ok.ok,
      "unexpected errors: {:?}",
      rep_arch_ok.diagnostics
    );

    // 2. RED -> GREEN on Flowchart (`k8s` -> `kubernetes` and empty string rejected).
    let flow_bad = r#"
version: "0.1"
meta: { title: "Icon Check Flow" }
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "Deploy", icon: "k8s" }
    - { id: "b", label: "Observe", icon: "   " }
  edges:
    - { from: "a", to: "b" }
"#;
    let rep_flow = Document::from_yaml(flow_bad).expect("parse").validate();
    assert!(!rep_flow.ok);
    assert_eq!(rep_flow.error_count, 2);
    assert!(rep_flow.diagnostics.iter().any(|d| {
      d.target_id.as_deref() == Some("a") && d.suggestion.contains("Did you mean \"kubernetes\"")
    }));
    assert!(
      rep_flow.diagnostics.iter().any(|d| {
        d.target_id.as_deref() == Some("b") && d.message.contains("must not be empty")
      })
    );
    let flow_good = flow_bad
      .replace("\"k8s\"", "\"kubernetes\"")
      .replace("\"   \"", "\"observability\"");
    assert!(
      Document::from_yaml(&flow_good)
        .expect("parse")
        .validate()
        .ok
    );

    // 3. RED -> GREEN on C4 (`openai` -> `llm`).
    let c4_bad = r#"
version: "0.1"
meta: { title: "Icon Check C4" }
diagram:
  kind: "c4"
  elements:
    - { id: "u", name: "User", kind: "person", icon: "browser" }
    - { id: "ai", name: "Model", kind: "container", icon: "openai" }
  relations:
    - { from: "u", to: "ai", label: "Prompt" }
"#;
    let rep_c4 = Document::from_yaml(c4_bad).expect("parse").validate();
    assert!(!rep_c4.ok);
    assert!(rep_c4.diagnostics.iter().any(|d| {
      d.target_id.as_deref() == Some("ai") && d.suggestion.contains("Did you mean \"llm\"")
    }));
    let c4_good = c4_bad.replace("\"openai\"", "\"llm\"");
    assert!(Document::from_yaml(&c4_good).expect("parse").validate().ok);
  }
}
