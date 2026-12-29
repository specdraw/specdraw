//! Deterministic 8-gate geometric and semantic quality linter (`specdraw-core::lint`).
//!
//! Every diagram layout engine populates a [`LintScene`] describing its computed
//! text boxes, node rectangles, routed edge polylines, pill labels, and subgraph
//! containers. [`lint_scene`] checks all 8 geometric gates defined by `ir-spec-v1.0`
//! section 4 and returns a machine-readable [`ValidationReport`] with actionable
//! repair suggestions for AI agents and humans.

use std::collections::{HashMap, HashSet};

use crate::diagnostics::{Diagnostic, DiagnosticCode, ValidationMetrics, ValidationReport};
use crate::geometry::{Point, Rect, segment_intersects_rect_interior, segments_properly_cross};
use crate::ir::validate::collect_rendered_texts;
use crate::ir::{Document, validate_document_with_icons};
use crate::render::icons::CustomIconRegistry;
use crate::text::TextEngine;

/// Text measurement check for Gate 1 (`TEXT_OVERFLOW`).
#[derive(Debug, Clone)]
pub struct TextBoxCheck {
  pub target_id: String,
  pub role: &'static str,
  pub measured_w: f32,
  pub measured_h: f32,
  pub avail_w: f32,
  pub avail_h: f32,
}

/// Positioned node box for Gate 2 (`NODE_OVERLAP`) & Gate 3 (`EDGE_THROUGH_NODE`).
#[derive(Debug, Clone)]
pub struct LintNode {
  pub id: String,
  pub rect: Rect,
  /// Container boxes (like `arch` enclose containers) are excluded from overlap/penetration errors.
  pub is_container: bool,
  /// Optional IDs enclosed by this node (excluded from pairwise overlap with this node).
  pub encloses: Vec<String>,
}

/// Routed edge polyline for Gate 3 (`EDGE_THROUGH_NODE`), Gate 8 (`ROUTING_FALLBACK`),
/// and crossing counts.
#[derive(Debug, Clone)]
pub struct LintEdge {
  pub key: String,
  pub from_id: String,
  pub to_id: String,
  pub points: Vec<Point>,
  pub used_fallback: bool,
  /// Additional node IDs this edge is explicitly permitted to traverse (e.g., `via` nodes).
  pub allow_pass_through: Vec<String>,
}

/// Placed pill label or step badge bounding box for Gate 4 (`LABEL_COLLISION`).
#[derive(Debug, Clone)]
pub struct LintLabel {
  pub target_id: String,
  pub rect: Rect,
}

/// Subgraph / group container bounding box for Gate 5 (`SUBGRAPH_BOUNDARY_VIOLATION`)
/// and Gate 4 (`LABEL_COLLISION` against group header bars/tabs).
#[derive(Debug, Clone)]
pub struct LintGroup {
  pub id: String,
  pub rect: Rect,
  /// Optional rendered title header strip/tab that edge pill labels must never overlap.
  pub header_rect: Option<Rect>,
  pub parent: Option<String>,
  /// Direct and descendant member node IDs that must stay inside `rect`.
  pub member_ids: Vec<String>,
}

/// Layout snapshot audited by all 8 deterministic geometric quality gates.
#[derive(Debug, Clone, Default)]
pub struct LintScene {
  pub canvas_width: u32,
  pub canvas_height: u32,
  /// Left/top SVG origin expansion (in SVG pixels) applied when dragged overrides
  /// extend beyond the initial semantic canvas origin; used by Studio to keep
  /// untouched nodes stationary on screen.
  pub origin_shift_x: f64,
  pub origin_shift_y: f64,
  pub text_checks: Vec<TextBoxCheck>,
  pub nodes: Vec<LintNode>,
  pub edges: Vec<LintEdge>,
  pub labels: Vec<LintLabel>,
  pub groups: Vec<LintGroup>,
}

/// Runs IR structural validation + all 8 deterministic geometric quality gates.
#[must_use]
pub fn lint_scene(doc: &Document, scene: &LintScene) -> ValidationReport {
  lint_scene_with_extra_and_icons(doc, scene, Vec::new(), &CustomIconRegistry::default())
}

/// Runs IR validation, all geometric lint gates, and appends engine-level diagnostics
/// such as [`DiagnosticCode::MissingGlyph`], recognizing custom SVG icons loaded in `custom_icons`.
#[must_use]
pub(crate) fn lint_scene_with_extra_and_icons(
  doc: &Document,
  scene: &LintScene,
  extra: Vec<Diagnostic>,
  custom_icons: &CustomIconRegistry,
) -> ValidationReport {
  // Start with IR structural checks (includes Gate 6 FORBIDDEN_TOKEN & ORPHAN_OVERRIDE).
  let mut report = validate_document_with_icons(doc, custom_icons);
  let summary = report.summary.take();
  let mut diagnostics = report.diagnostics;
  diagnostics.extend(extra);

  check_gate_1_text_overflow(scene, &mut diagnostics);
  check_gate_2_node_overlap(scene, &mut diagnostics);
  let crossings = check_gate_3_and_8_edges(scene, &mut diagnostics);
  check_gate_4_label_collision(scene, &mut diagnostics);
  check_gate_5_subgraph_boundaries(scene, &mut diagnostics);
  check_gate_7_aspect_ratio(scene, &mut diagnostics);
  check_high_edge_crossings(scene, crossings, &mut diagnostics);

  let aspect_ratio = if scene.canvas_height > 0 {
    Some((f64::from(scene.canvas_width) / f64::from(scene.canvas_height) * 100.0).round() / 100.0)
  } else {
    None
  };

  report.metrics.canvas_width = Some(scene.canvas_width);
  report.metrics.canvas_height = Some(scene.canvas_height);
  report.metrics.aspect_ratio = aspect_ratio;
  report.metrics.crossings = Some(crossings);

  let mut final_report = ValidationReport::from_parts(
    diagnostics,
    ValidationMetrics {
      node_count: if scene.nodes.is_empty() {
        report.metrics.node_count
      } else {
        scene.nodes.len()
      },
      edge_count: if scene.edges.is_empty() {
        report.metrics.edge_count
      } else {
        scene.edges.len()
      },
      canvas_width: Some(scene.canvas_width),
      canvas_height: Some(scene.canvas_height),
      aspect_ratio,
      crossings: Some(crossings),
    },
  );
  if let Some(s) = summary {
    final_report = final_report.with_summary(s);
  }
  final_report
}

/// Scans every visible text field in `doc` against `text`'s loaded fonts and emits
/// `MISSING_GLYPH` errors for any character that resolves to `.notdef` (tofu box).
#[must_use]
pub(crate) fn check_missing_glyphs(doc: &Document, text: &mut TextEngine) -> Vec<Diagnostic> {
  let rendered_texts = collect_rendered_texts(doc);
  let mut per_target: HashMap<Option<String>, Vec<char>> = HashMap::new();
  let mut target_order: Vec<Option<String>> = Vec::new();

  for (target_id, content) in rendered_texts {
    let missing = text.find_missing_glyphs(&content);
    if missing.is_empty() {
      continue;
    }
    if !per_target.contains_key(&target_id) {
      target_order.push(target_id.clone());
    }
    let entry = per_target.entry(target_id).or_default();
    for ch in missing {
      if !entry.contains(&ch) {
        entry.push(ch);
      }
    }
  }

  let mut out = Vec::with_capacity(target_order.len());
  for target_id in target_order {
    let Some(chars) = per_target.get(&target_id) else {
      continue;
    };
    let formatted: Vec<String> = chars
      .iter()
      .map(|&ch| format!("'{ch}' (U+{:04X})", ch as u32))
      .collect();
    let hints: Vec<String> = chars
      .iter()
      .filter_map(|&ch| suggested_ascii_fallback(ch).map(|rep| format!("'{ch}' -> '{rep}'")))
      .collect();
    let suggestion = if hints.is_empty() {
      "Replace unsupported Unicode glyph(s) with ASCII or bundled-font-supported math/Greek symbols so SVG/PNG/PDF renders cleanly without tofu boxes.".to_owned()
    } else {
      format!(
        "Replace unsupported glyph(s) with bundled-font-safe equivalents ({}) so SVG/PNG/PDF renders without tofu boxes.",
        hints.join(", ")
      )
    };
    out.push(Diagnostic::error(
      DiagnosticCode::MissingGlyph,
      target_id,
      format!(
        "Bundled fonts do not cover glyph(s): {} (renders as tofu box)",
        formatted.join(", ")
      ),
      suggestion,
    ));
  }
  out
}

fn suggested_ascii_fallback(ch: char) -> Option<&'static str> {
  match ch {
    '\u{1D40}' => Some("^{T}"),
    '\u{2071}' => Some("^{i}"),
    '\u{207F}' => Some("^{n}"),
    '\u{2070}' => Some("^{0}"),
    '\u{2074}' => Some("^{4}"),
    '\u{2075}' => Some("^{5}"),
    '\u{2076}' => Some("^{6}"),
    '\u{2077}' => Some("^{7}"),
    '\u{2078}' => Some("^{8}"),
    '\u{2079}' => Some("^{9}"),
    '\u{207A}' => Some("^{+}"),
    '\u{207B}' => Some("^{-}"),
    '\u{2080}' => Some("_{0}"),
    '\u{2081}' => Some("_{1}"),
    '\u{2082}' => Some("_{2}"),
    '\u{2083}' => Some("_{3}"),
    '\u{2084}' => Some("_{4}"),
    '\u{2085}' => Some("_{5}"),
    '\u{2086}' => Some("_{6}"),
    '\u{2087}' => Some("_{7}"),
    '\u{2088}' => Some("_{8}"),
    '\u{2089}' => Some("_{9}"),
    '\u{2113}' | '\u{2112}' => Some("L"),
    '\u{211D}' => Some("R"),
    '\u{1D53C}' => Some("E"),
    '\u{2207}' => Some("grad"),
    '\u{2297}' => Some("x"),
    '\u{2295}' => Some("+"),
    '\u{2299}' => Some("*"),
    _ => None,
  }
}

/// Gate 1: `TEXT_OVERFLOW` — exact `cosmic-text` width/height must fit inside available box.
fn check_gate_1_text_overflow(scene: &LintScene, out: &mut Vec<Diagnostic>) {
  const TOL: f32 = 0.5;
  for tc in &scene.text_checks {
    let over_w = tc.measured_w - tc.avail_w;
    let over_h = tc.measured_h - tc.avail_h;
    if over_w > TOL {
      out.push(Diagnostic::error(
        DiagnosticCode::TextOverflow,
        Some(tc.target_id.clone()),
        format!(
          "{} text width {:.1}px exceeds available width {:.1}px by {:.1}px",
          tc.role, tc.measured_w, tc.avail_w, over_w
        ),
        "Widen node (`span` / `width`), shorten the text, or insert an explicit newline `\\n`.",
      ));
    }
    if over_h > TOL {
      out.push(Diagnostic::error(
        DiagnosticCode::TextOverflow,
        Some(tc.target_id.clone()),
        format!(
          "{} text height {:.1}px exceeds available height {:.1}px by {:.1}px",
          tc.role, tc.measured_h, tc.avail_h, over_h
        ),
        "Increase layer `height_weight`, shorten text, or split dense rows.",
      ));
    }
  }
}

/// Gate 2: `NODE_OVERLAP` — non-container nodes must keep at least 4px separation.
fn check_gate_2_node_overlap(scene: &LintScene, out: &mut Vec<Diagnostic>) {
  const MIN_GAP_PX: f64 = 4.0;
  let solid: Vec<&LintNode> = scene.nodes.iter().filter(|n| !n.is_container).collect();
  for i in 0..solid.len() {
    for j in (i + 1)..solid.len() {
      let a = solid[i];
      let b = solid[j];
      if a.encloses.contains(&b.id) || b.encloses.contains(&a.id) {
        continue;
      }
      if a.rect.intersects_with_gap(&b.rect, MIN_GAP_PX) {
        out.push(Diagnostic::error(
          DiagnosticCode::NodeOverlap,
          Some(a.id.clone()),
          format!(
            "Node '{}' overlaps or is closer than 4px to node '{}'",
            a.id, b.id
          ),
          "Adjust `col`/`span`, move one node to another `row`, or clear conflicting `overrides.nodes` deltas.",
        ));
      }
    }
  }
}

/// Gate 3 (`EDGE_THROUGH_NODE`), Gate 8 (`ROUTING_FALLBACK`), and crossing count.
fn check_gate_3_and_8_edges(scene: &LintScene, out: &mut Vec<Diagnostic>) -> usize {
  let solid: Vec<&LintNode> = scene.nodes.iter().filter(|n| !n.is_container).collect();

  for edge in &scene.edges {
    if edge.used_fallback {
      out.push(Diagnostic::error(
        DiagnosticCode::RoutingFallback,
        Some(edge.key.clone()),
        format!(
          "Edge '{}' could not find a collision-free A* grid route and fell back to a direct path",
          edge.key
        ),
        "Specify an explicit outer `corridor` (`left`/`right`) or increase spacing / `height_weight`.",
      ));
    }

    let mut hit_nodes: HashSet<&str> = HashSet::new();
    for seg in edge.points.windows(2) {
      for node in &solid {
        if node.id == edge.from_id
          || node.id == edge.to_id
          || edge.allow_pass_through.contains(&node.id)
        {
          continue;
        }
        if segment_intersects_rect_interior(seg[0], seg[1], node.rect, 2.0)
          && hit_nodes.insert(node.id.as_str())
        {
          out.push(Diagnostic::error(
            DiagnosticCode::EdgeThroughNode,
            Some(edge.key.clone()),
            format!("Edge '{}' cuts through node '{}'", edge.key, node.id),
            "Set `from_side`/`to_side`, assign an outer `corridor`, or increase channel spacing.",
          ));
        }
      }
    }
  }

  // Count strict edge-edge crossings (excluding edges sharing an endpoint).
  let mut crossings = 0usize;
  for i in 0..scene.edges.len() {
    for j in (i + 1)..scene.edges.len() {
      let ea = &scene.edges[i];
      let eb = &scene.edges[j];
      for seg_a in ea.points.windows(2) {
        for seg_b in eb.points.windows(2) {
          if segments_properly_cross(seg_a[0], seg_a[1], seg_b[0], seg_b[1]) {
            crossings += 1;
          }
        }
      }
    }
  }
  crossings
}

/// Gate 4: `LABEL_COLLISION` — pill labels must not collide with solid nodes or other labels.
fn check_gate_4_label_collision(scene: &LintScene, out: &mut Vec<Diagnostic>) {
  const MIN_GAP_PX: f64 = 1.0;
  let solid: Vec<&LintNode> = scene.nodes.iter().filter(|n| !n.is_container).collect();

  for (i, label) in scene.labels.iter().enumerate() {
    for node in &solid {
      if label.rect.intersects_with_gap(&node.rect, MIN_GAP_PX) {
        out.push(Diagnostic::error(
          DiagnosticCode::LabelCollision,
          Some(label.target_id.clone()),
          format!(
            "Label '{}' collides with node '{}'",
            label.target_id, node.id
          ),
          "Shorten edge label (<= 22 chars), adjust `overrides.edges` `label_dx`/`label_dy`, or increase lane height.",
        ));
      }
    }

    for group in &scene.groups {
      if let Some(header_rect) = group.header_rect
        && label.rect.intersects_with_gap(&header_rect, MIN_GAP_PX)
      {
        out.push(Diagnostic::error(
          DiagnosticCode::LabelCollision,
          Some(label.target_id.clone()),
          format!(
            "Label '{}' collides with header of group '{}'",
            label.target_id, group.id
          ),
          "Shorten edge label, adjust `overrides.edges` `label_dx`/`label_dy`, or increase vertical rank spacing.",
        ));
      }
    }

    for other in &scene.labels[(i + 1)..] {
      if label.rect.intersects_with_gap(&other.rect, MIN_GAP_PX) {
        out.push(Diagnostic::error(
          DiagnosticCode::LabelCollision,
          Some(label.target_id.clone()),
          format!(
            "Label '{}' collides with label '{}'",
            label.target_id, other.target_id
          ),
          "Shorten one of the labels or offset via `overrides.edges` `label_dx`/`label_dy`.",
        ));
      }
    }
  }
}

/// Gate 5: `SUBGRAPH_BOUNDARY_VIOLATION` — containment, no foreign intrusion, no sibling overlap.
fn check_gate_5_subgraph_boundaries(scene: &LintScene, out: &mut Vec<Diagnostic>) {
  if scene.groups.is_empty() {
    return;
  }

  let node_map: HashMap<&str, &LintNode> = scene
    .nodes
    .iter()
    .filter(|n| !n.is_container)
    .map(|n| (n.id.as_str(), n))
    .collect();
  let parent_map: HashMap<&str, Option<&str>> = scene
    .groups
    .iter()
    .map(|g| (g.id.as_str(), g.parent.as_deref()))
    .collect();

  // Check containment & foreign intrusion for each group.
  for group in &scene.groups {
    let members: HashSet<&str> = group.member_ids.iter().map(String::as_str).collect();
    for &member_id in &members {
      if let Some(node) = node_map.get(member_id)
        && !group.rect.contains_rect(&node.rect)
      {
        out.push(Diagnostic::error(
          DiagnosticCode::SubgraphBoundaryViolation,
          Some(group.id.clone()),
          format!(
            "Subgraph '{}' does not fully enclose member node '{}'",
            group.id, member_id
          ),
          "Ensure member node offsets stay inside the group bounds or clear conflicting `overrides.nodes`.",
        ));
      }
    }

    for (nid, node) in &node_map {
      if !members.contains(nid) && group.rect.intersects(&node.rect) {
        out.push(Diagnostic::error(
          DiagnosticCode::SubgraphBoundaryViolation,
          Some(group.id.clone()),
          format!(
            "Foreign node '{}' intrudes into subgraph '{}'",
            nid, group.id
          ),
          "Increase node/subgraph separation or remove conflicting `overrides.nodes` offset.",
        ));
      }
    }
  }

  // Check sibling / unrelated group overlap.
  for i in 0..scene.groups.len() {
    for j in (i + 1)..scene.groups.len() {
      let a = &scene.groups[i];
      let b = &scene.groups[j];
      if is_ancestor(&parent_map, &a.id, &b.id) || is_ancestor(&parent_map, &b.id, &a.id) {
        continue;
      }
      if a.rect.intersects(&b.rect) {
        out.push(Diagnostic::error(
          DiagnosticCode::SubgraphBoundaryViolation,
          Some(a.id.clone()),
          format!("Sibling subgraphs '{}' and '{}' overlap", a.id, b.id),
          "Increase layout spacing or switch flowchart `direction` (`tb` <-> `lr`).",
        ));
      }
    }
  }
}

fn is_ancestor<'a>(
  parent_map: &HashMap<&str, Option<&'a str>>,
  anc: &str,
  mut cur: &'a str,
) -> bool {
  let mut steps = 0usize;
  while let Some(Some(p)) = parent_map.get(cur) {
    if *p == anc {
      return true;
    }
    cur = p;
    steps += 1;
    if steps > parent_map.len() {
      break;
    }
  }
  false
}

/// Gate 7: `ASPECT_RATIO_OUT_OF_RANGE` — warns when canvas aspect ratio < 0.45 or > 2.6.
fn check_gate_7_aspect_ratio(scene: &LintScene, out: &mut Vec<Diagnostic>) {
  if scene.canvas_width == 0 || scene.canvas_height == 0 {
    return;
  }
  let ratio = f64::from(scene.canvas_width) / f64::from(scene.canvas_height);
  if !(0.45..=2.6).contains(&ratio) {
    out.push(Diagnostic::warning(
      DiagnosticCode::AspectRatioOutOfRange,
      None,
      format!(
        "Canvas aspect ratio {:.2} ({}x{}) is outside recommended range 0.45..=2.60",
        ratio, scene.canvas_width, scene.canvas_height
      ),
      "Switch flow `direction` (`tb` <-> `lr`), balance mindmap branches, or adjust canvas dimensions.",
    ));
  }
}

/// Semantic geometric warning: `HIGH_EDGE_CROSSINGS` — alerts when edge crossings exceed
/// `max(4, edge_count / 3)` so tangled diagrams can be simplified or reordered.
fn check_high_edge_crossings(scene: &LintScene, crossings: usize, out: &mut Vec<Diagnostic>) {
  if scene.edges.is_empty() {
    return;
  }
  let threshold = (scene.edges.len() / 3).max(4);
  if crossings > threshold {
    out.push(Diagnostic::warning(
      DiagnosticCode::HighEdgeCrossings,
      None,
      format!(
        "Diagram has {crossings} edge crossings (recommended <= {threshold} for {} edges)",
        scene.edges.len()
      ),
      "Reorder nodes or groups, switch layout `direction` (`tb` <-> `lr`), route long cross-layer jump edges via a destination-side outer `corridor` (`left`/`right`), or anchor shared fan-out links to `layer:<id>`.",
    ));
  }
}

#[cfg(test)]
mod tests {
  //! Reverse-verification test suite: every single one of the 8 geometric quality
  //! gates is verified by crafting a deliberately violating input (proving it turns RED),
  //! then fixing that exact violation and verifying it turns GREEN (`report.ok == true`).

  use super::*;
  use crate::diagnostics::Severity;
  use crate::ir::Document;

  fn base_flowchart_doc() -> Document {
    Document::from_yaml(
      r#"
version: "0.1"
meta:
  title: "Lint Gate Reverse Verification"
  forbidden: ["FORBIDDEN_WORD"]
diagram:
  kind: "flowchart"
  groups:
    - { id: "g1", title: "Group 1" }
    - { id: "g2", title: "Group 2" }
  nodes:
    - { id: "n1", label: "Node 1", group: "g1" }
    - { id: "n2", label: "Node 2", group: "g2" }
  edges:
    - { id: "e1", from: "n1", to: "n2", label: "ok" }
"#,
    )
    .expect("valid base doc")
  }

  fn clean_scene() -> LintScene {
    LintScene {
      canvas_width: 800,
      canvas_height: 500,
      origin_shift_x: 0.0,
      origin_shift_y: 0.0,
      text_checks: vec![TextBoxCheck {
        target_id: "n1".into(),
        role: "node title",
        measured_w: 110.0,
        measured_h: 20.0,
        avail_w: 140.0,
        avail_h: 36.0,
      }],
      nodes: vec![
        LintNode {
          id: "n1".into(),
          rect: Rect::new(60.0, 80.0, 160.0, 56.0),
          is_container: false,
          encloses: vec![],
        },
        LintNode {
          id: "n2".into(),
          rect: Rect::new(420.0, 80.0, 160.0, 56.0),
          is_container: false,
          encloses: vec![],
        },
      ],
      edges: vec![LintEdge {
        key: "e1".into(),
        from_id: "n1".into(),
        to_id: "n2".into(),
        points: vec![Point::new(220.0, 108.0), Point::new(420.0, 108.0)],
        used_fallback: false,
        allow_pass_through: vec![],
      }],
      labels: vec![LintLabel {
        target_id: "e1".into(),
        rect: Rect::new(290.0, 96.0, 60.0, 22.0),
      }],
      groups: vec![
        LintGroup {
          id: "g1".into(),
          rect: Rect::new(40.0, 48.0, 200.0, 110.0),
          header_rect: Some(Rect::new(40.0, 48.0, 120.0, 24.0)),
          parent: None,
          member_ids: vec!["n1".into()],
        },
        LintGroup {
          id: "g2".into(),
          rect: Rect::new(400.0, 48.0, 200.0, 110.0),
          header_rect: Some(Rect::new(400.0, 48.0, 120.0, 24.0)),
          parent: None,
          member_ids: vec!["n2".into()],
        },
      ],
    }
  }

  fn has_code(report: &ValidationReport, code: DiagnosticCode) -> bool {
    report.diagnostics.iter().any(|d| d.code == code)
  }

  #[test]
  fn gate_1_text_overflow_reverse_verification() {
    let doc = base_flowchart_doc();
    let mut scene = clean_scene();
    scene.text_checks[0].measured_w = 185.0; // exceeds avail_w 140.0

    let red = lint_scene(&doc, &scene);
    assert!(!red.ok);
    assert!(has_code(&red, DiagnosticCode::TextOverflow));

    // Fix: widen available box.
    scene.text_checks[0].avail_w = 190.0;
    let green = lint_scene(&doc, &scene);
    assert!(green.ok);
    assert!(!has_code(&green, DiagnosticCode::TextOverflow));
  }

  #[test]
  fn gate_2_node_overlap_reverse_verification() {
    let doc = base_flowchart_doc();
    let mut scene = clean_scene();
    // Move n2 to collide with n1 (and adjust groups so only Gate 2 is tested cleanly).
    scene.groups.clear();
    scene.nodes[1].rect = Rect::new(200.0, 80.0, 160.0, 56.0);

    let red = lint_scene(&doc, &scene);
    assert!(!red.ok);
    assert!(has_code(&red, DiagnosticCode::NodeOverlap));

    // Fix: separate by > 4px.
    scene.nodes[1].rect = Rect::new(420.0, 80.0, 160.0, 56.0);
    let green = lint_scene(&doc, &scene);
    assert!(green.ok);
    assert!(!has_code(&green, DiagnosticCode::NodeOverlap));
  }

  #[test]
  fn gate_3_edge_through_node_reverse_verification() {
    let doc = base_flowchart_doc();
    let mut scene = clean_scene();
    scene.groups.clear();
    // Drop a third node directly onto edge e1's segment.
    scene.nodes.push(LintNode {
      id: "blocker".into(),
      rect: Rect::new(280.0, 80.0, 80.0, 56.0),
      is_container: false,
      encloses: vec![],
    });
    scene.labels.clear();

    let red = lint_scene(&doc, &scene);
    assert!(!red.ok);
    assert!(has_code(&red, DiagnosticCode::EdgeThroughNode));

    // Fix: route edge around blocker.
    scene.edges[0].points = vec![
      Point::new(220.0, 108.0),
      Point::new(240.0, 108.0),
      Point::new(240.0, 160.0),
      Point::new(380.0, 160.0),
      Point::new(380.0, 108.0),
      Point::new(420.0, 108.0),
    ];
    let green = lint_scene(&doc, &scene);
    assert!(green.ok);
    assert!(!has_code(&green, DiagnosticCode::EdgeThroughNode));
  }

  #[test]
  fn gate_4_label_collision_reverse_verification() {
    let doc = base_flowchart_doc();
    let mut scene = clean_scene();
    // Place label overlapping node n1.
    scene.labels[0].rect = Rect::new(180.0, 96.0, 60.0, 22.0);

    let red = lint_scene(&doc, &scene);
    assert!(!red.ok);
    assert!(has_code(&red, DiagnosticCode::LabelCollision));

    // Also verify reverse-detection when a label collides with a group title header bar.
    scene.labels[0].rect = Rect::new(60.0, 52.0, 72.0, 20.0);
    let red_hdr = lint_scene(&doc, &scene);
    assert!(!red_hdr.ok);
    assert!(has_code(&red_hdr, DiagnosticCode::LabelCollision));

    // Fix: move label into open channel.
    scene.labels[0].rect = Rect::new(290.0, 96.0, 60.0, 22.0);
    let green = lint_scene(&doc, &scene);
    assert!(green.ok);
    assert!(!has_code(&green, DiagnosticCode::LabelCollision));
  }

  #[test]
  fn gate_5_subgraph_boundary_violation_reverse_verification() {
    let doc = base_flowchart_doc();
    let mut scene = clean_scene();
    // Expand g1 so it overlaps sibling g2 AND intrudes onto foreign node n2.
    scene.groups[0].rect = Rect::new(40.0, 48.0, 420.0, 110.0);

    let red = lint_scene(&doc, &scene);
    assert!(!red.ok);
    assert!(has_code(&red, DiagnosticCode::SubgraphBoundaryViolation));

    // Fix: restore non-overlapping g1 bounds.
    scene.groups[0].rect = Rect::new(40.0, 48.0, 200.0, 110.0);
    let green = lint_scene(&doc, &scene);
    assert!(green.ok);
    assert!(!has_code(&green, DiagnosticCode::SubgraphBoundaryViolation));
  }

  #[test]
  fn gate_6_forbidden_token_reverse_verification() {
    let mut doc = base_flowchart_doc();
    doc.meta.title = "Contains FORBIDDEN_WORD here".into();
    let scene = clean_scene();

    let red = lint_scene(&doc, &scene);
    assert!(!red.ok);
    assert!(has_code(&red, DiagnosticCode::ForbiddenToken));

    // Fix: remove forbidden token.
    doc.meta.title = "Clean Neutral Title".into();
    let green = lint_scene(&doc, &scene);
    assert!(green.ok);
    assert!(!has_code(&green, DiagnosticCode::ForbiddenToken));
  }

  #[test]
  fn gate_7_aspect_ratio_reverse_verification() {
    let doc = base_flowchart_doc();
    let mut scene = clean_scene();
    // Ultra-wide 4000x600 (aspect ratio 6.67 > 2.6).
    scene.canvas_width = 4000;
    scene.canvas_height = 600;

    let warned = lint_scene(&doc, &scene);
    assert!(has_code(&warned, DiagnosticCode::AspectRatioOutOfRange));
    assert!(
      warned
        .diagnostics
        .iter()
        .any(|d| d.code == DiagnosticCode::AspectRatioOutOfRange && d.severity == Severity::Warning)
    );

    // Fix: balanced aspect ratio.
    scene.canvas_width = 800;
    scene.canvas_height = 500;
    let green = lint_scene(&doc, &scene);
    assert!(green.ok);
    assert_eq!(green.warning_count, 0);
    assert!(!has_code(&green, DiagnosticCode::AspectRatioOutOfRange));
  }

  #[test]
  fn gate_8_routing_fallback_reverse_verification() {
    let doc = base_flowchart_doc();
    let mut scene = clean_scene();
    scene.edges[0].used_fallback = true;

    let red = lint_scene(&doc, &scene);
    assert!(!red.ok);
    assert!(has_code(&red, DiagnosticCode::RoutingFallback));

    // Fix: A* route succeeded without fallback.
    scene.edges[0].used_fallback = false;
    let green = lint_scene(&doc, &scene);
    assert!(green.ok);
    assert!(!has_code(&green, DiagnosticCode::RoutingFallback));
  }

  #[test]
  fn semantic_high_edge_crossings_reverse_verification() {
    let doc = base_flowchart_doc();
    let mut scene = clean_scene();
    scene.groups.clear();
    scene.labels.clear();
    scene.nodes.clear();
    // Create 6 crossing edges forming a 3x3 grid (9 crossings > threshold 4).
    scene.edges = vec![
      LintEdge {
        key: "h1".into(),
        from_id: "a1".into(),
        to_id: "b1".into(),
        points: vec![Point::new(100.0, 100.0), Point::new(500.0, 100.0)],
        used_fallback: false,
        allow_pass_through: vec![],
      },
      LintEdge {
        key: "h2".into(),
        from_id: "a2".into(),
        to_id: "b2".into(),
        points: vec![Point::new(100.0, 200.0), Point::new(500.0, 200.0)],
        used_fallback: false,
        allow_pass_through: vec![],
      },
      LintEdge {
        key: "h3".into(),
        from_id: "a3".into(),
        to_id: "b3".into(),
        points: vec![Point::new(100.0, 300.0), Point::new(500.0, 300.0)],
        used_fallback: false,
        allow_pass_through: vec![],
      },
      LintEdge {
        key: "v1".into(),
        from_id: "c1".into(),
        to_id: "d1".into(),
        points: vec![Point::new(200.0, 50.0), Point::new(200.0, 350.0)],
        used_fallback: false,
        allow_pass_through: vec![],
      },
      LintEdge {
        key: "v2".into(),
        from_id: "c2".into(),
        to_id: "d2".into(),
        points: vec![Point::new(300.0, 50.0), Point::new(300.0, 350.0)],
        used_fallback: false,
        allow_pass_through: vec![],
      },
      LintEdge {
        key: "v3".into(),
        from_id: "c3".into(),
        to_id: "d3".into(),
        points: vec![Point::new(400.0, 50.0), Point::new(400.0, 350.0)],
        used_fallback: false,
        allow_pass_through: vec![],
      },
    ];

    let warned = lint_scene(&doc, &scene);
    assert!(warned.ok, "HIGH_EDGE_CROSSINGS is a Warning");
    assert_eq!(warned.metrics.crossings, Some(9));
    assert!(
      warned.diagnostics.iter().any(|d| {
        d.code == DiagnosticCode::HighEdgeCrossings && d.severity == Severity::Warning
      })
    );

    // Fix: uncross vertical edges so 0 crossings occur.
    for (idx, edge) in scene.edges[3..].iter_mut().enumerate() {
      let y = 360.0 + (idx as f64) * 20.0;
      edge.points = vec![Point::new(100.0, y), Point::new(500.0, y)];
    }
    let green = lint_scene(&doc, &scene);
    assert!(green.ok);
    assert_eq!(green.metrics.crossings, Some(0));
    assert!(!has_code(&green, DiagnosticCode::HighEdgeCrossings));
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn gate_missing_glyph_reverse_verification() {
    use crate::render::Engine;

    let mut engine = Engine::bundled();
    let mut doc = base_flowchart_doc();
    if let crate::ir::Diagram::Flowchart(ref mut flow) = doc.diagram {
      flow.nodes[0].label = "cos(z₁, z₂ᵀ)".into();
    }

    let red = engine.validate(&doc);
    assert!(!red.ok, "U+1D40 must fail validation with MISSING_GLYPH");
    let diag = red
      .diagnostics
      .iter()
      .find(|d| d.code == DiagnosticCode::MissingGlyph)
      .expect("expected MISSING_GLYPH diagnostic");
    assert_eq!(diag.severity, Severity::Error);
    assert_eq!(diag.target_id.as_deref(), Some("n1"));
    assert!(
      diag.message.contains("U+1D40"),
      "expected U+1D40 codepoint in message, got: {}",
      diag.message
    );
    assert!(
      diag.suggestion.contains("^{T}"),
      "expected ^{{T}} replacement hint in suggestion, got: {}",
      diag.suggestion
    );

    // Fix: replace unsupported superscript/subscript glyphs with inline ^{sup} / _{sub} syntax.
    if let crate::ir::Diagram::Flowchart(ref mut flow) = doc.diagram {
      flow.nodes[0].label = "cos(z_{1}, z_{2}^{T})".into();
    }
    let green = engine.validate(&doc);
    assert!(
      green.ok,
      "inline sup/sub must pass: {:?}",
      green.diagnostics
    );
    assert!(!has_code(&green, DiagnosticCode::MissingGlyph));
  }
}
