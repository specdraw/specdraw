//! Structural validation and override resolution for IR v1.0 (and legacy v0.1) documents.

mod diagrams;
mod semantic;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::diagnostics::{Diagnostic, DiagnosticCode, ValidationMetrics, ValidationReport};
use crate::ir::{
  Diagram, Document, EdgeOverride, MindmapNode, NodeOverride, SeqEvent, ViewportState,
  deterministic_edge_key, normalize_hex_color,
};
use crate::render::icons::{self, CustomIconRegistry};
use crate::{IR_VERSION, is_supported_ir_version};

use self::diagrams::{
  validate_arch, validate_c4, validate_class, validate_er, validate_flowchart, validate_gantt,
  validate_mindmap, validate_sequence, validate_state,
};
pub(crate) use self::semantic::collect_rendered_texts;
use self::semantic::{
  build_validation_summary, check_forbidden_tokens, check_placeholder_texts,
  check_semantic_graph_quality, collect_document_texts,
};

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

pub(super) fn validate_optional_hex_color(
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

pub(super) fn validate_optional_icon(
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

pub(super) fn next_pair_index(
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
