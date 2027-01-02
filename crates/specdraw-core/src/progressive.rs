//! Progressive presentation planner and pure-SVG / multi-slide PPTX renderer.
//!
//! Splits any SpecDraw IR v1.0 diagram (all 9 kinds) into a deterministic sequence
//! of stationary-geometry presentation frames — Slide 1 showing the full diagram
//! overview and Slides 2..N spotlighting active flows, numbered `step` transitions,
//! `kind: main` hot-paths, layers/groups, sequence phases, mindmap branches, or
//! explicit author-supplied `stages` while softly dimming inactive context.
//!
//! All emitted SVGs remain 100% pure standard SVG (zero `<foreignObject>`) and
//! compile directly into multi-slide editable DrawingML `.pptx` decks where every
//! slide preserves identical layout coordinates for jitter-free Keynote/PowerPoint
//! stepping.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::diagnostics::ValidationReport;
use crate::ir::{
  Diagram, DiagramKind, Document, EdgeKind, GanttTaskStatus, MindmapNode, SeqEvent,
  deterministic_edge_key,
};
use crate::lint::LintScene;
use crate::render::svg::auto_contrast_ink;
use crate::render::{Engine, RenderError, RenderTarget};
use crate::text::{FontWeight, TextAlign, TextEngine, TextRenderMode, TextStyle, xml_escape};
use crate::theme::ResolvedTheme;

/// Height in SVG pixels reserved at the bottom of every progressive frame for the
/// stationary stage indicator bar (uniform across all slides to prevent layout shift).
pub const PROGRESSIVE_FOOTER_HEIGHT: u32 = 46;

/// Default opacity applied to inactive background context elements.
pub const DEFAULT_DIM_OPACITY: f32 = 0.20;

/// Highlighting progression strategy across slides/steps.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressiveMode {
  /// Automatically uses `Cumulative` for numbered `step` edges and chronological
  /// `sequence` diagrams, and `Spotlight` for layered, grouped, or branching views.
  #[default]
  Auto,
  /// Spotlights only the current stage's entities while dimming everything else.
  Spotlight,
  /// Accumulates active entities from prior stages up to the current stage while
  /// ringing newly focused nodes.
  Cumulative,
}

impl ProgressiveMode {
  /// Canonical snake_case identifier.
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Auto => "auto",
      Self::Spotlight => "spotlight",
      Self::Cumulative => "cumulative",
    }
  }

  /// Parses `auto`, `spotlight`, or `cumulative` (case-insensitive).
  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "auto" => Some(Self::Auto),
      "spotlight" | "focus" => Some(Self::Spotlight),
      "cumulative" | "build" | "reveal" => Some(Self::Cumulative),
      _ => None,
    }
  }
}

/// Optional explicit stage definition supplied via CLI `--stages`, MCP, or Rust API.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgressiveStageSpec {
  /// Human-readable title displayed in the slide footer bar.
  pub title: String,
  /// Optional concise subtitle or talking-point cue.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub subtitle: Option<String>,
  /// Node IDs explicitly highlighted in this stage.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub nodes: Vec<String>,
  /// Edge keys (`id` or `from->to`) explicitly highlighted in this stage.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub edges: Vec<String>,
  /// Layer / group / boundary / section IDs whose members are highlighted in this stage.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub groups: Vec<String>,
  /// Optional per-stage override controlling whether prior stage entities remain active.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub cumulative: Option<bool>,
}

impl ProgressiveStageSpec {
  /// Creates an explicit stage specification with the given title.
  #[must_use]
  pub fn new(title: impl Into<String>) -> Self {
    Self {
      title: title.into(),
      subtitle: None,
      nodes: Vec::new(),
      edges: Vec::new(),
      groups: Vec::new(),
      cumulative: None,
    }
  }

  /// Sets an optional subtitle shown beside the stage title.
  #[must_use]
  pub fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
    self.subtitle = Some(subtitle.into());
    self
  }

  /// Sets explicit node IDs activated by this stage.
  #[must_use]
  pub fn with_nodes<I, S>(mut self, nodes: I) -> Self
  where
    I: IntoIterator<Item = S>,
    S: Into<String>,
  {
    self.nodes = nodes.into_iter().map(Into::into).collect();
    self
  }

  /// Sets explicit edge keys activated by this stage.
  #[must_use]
  pub fn with_edges<I, S>(mut self, edges: I) -> Self
  where
    I: IntoIterator<Item = S>,
    S: Into<String>,
  {
    self.edges = edges.into_iter().map(Into::into).collect();
    self
  }

  /// Sets explicit group/layer/boundary/section IDs activated by this stage.
  #[must_use]
  pub fn with_groups<I, S>(mut self, groups: I) -> Self
  where
    I: IntoIterator<Item = S>,
    S: Into<String>,
  {
    self.groups = groups.into_iter().map(Into::into).collect();
    self
  }

  /// Overrides whether this stage accumulates entities from earlier stages.
  #[must_use]
  pub fn with_cumulative(mut self, cumulative: bool) -> Self {
    self.cumulative = Some(cumulative);
    self
  }
}

/// Configuration for progressive stage derivation and frame rendering.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressiveOptions {
  pub mode: ProgressiveMode,
  /// Emit Slide 1 as an un-dimmed full-diagram overview before focused walkthrough slides.
  pub include_overview: bool,
  /// Opacity applied to dimmed background context elements (clamped to `0.06..=0.85`).
  pub dim_opacity: f32,
  /// Optional explicit declarative stage list. When empty, stages are auto-derived from
  /// `step` numbers, `kind: main` hot-paths, layers/groups/sections/branches, or topology.
  pub stages: Vec<ProgressiveStageSpec>,
}

impl Default for ProgressiveOptions {
  fn default() -> Self {
    Self {
      mode: ProgressiveMode::Auto,
      include_overview: true,
      dim_opacity: DEFAULT_DIM_OPACITY,
      stages: Vec::new(),
    }
  }
}

impl ProgressiveOptions {
  /// Returns default progressive presentation options (`Auto` mode, overview enabled).
  #[must_use]
  pub fn new() -> Self {
    Self::default()
  }

  /// Sets the progression mode (`Auto`, `Spotlight`, or `Cumulative`).
  #[must_use]
  pub fn with_mode(mut self, mode: ProgressiveMode) -> Self {
    self.mode = mode;
    self
  }

  /// Controls whether Slide 1 is an un-dimmed full overview slide.
  #[must_use]
  pub fn with_include_overview(mut self, include_overview: bool) -> Self {
    self.include_overview = include_overview;
    self
  }

  /// Sets dimmed context opacity (clamped to `0.06..=0.85`).
  #[must_use]
  pub fn with_dim_opacity(mut self, dim_opacity: f32) -> Self {
    self.dim_opacity = dim_opacity.clamp(0.06, 0.85);
    self
  }

  /// Supplies explicit declarative stages overriding automatic stage derivation.
  #[must_use]
  pub fn with_stages(mut self, stages: Vec<ProgressiveStageSpec>) -> Self {
    self.stages = stages;
    self
  }
}

/// Resolved presentation stage metadata produced by [`plan_progressive_stages`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressiveStage {
  /// 1-based slide/step index.
  pub index: usize,
  /// Filename-safe slug (e.g. `overview`, `step-1`, `primary-hot-path`).
  pub slug: String,
  /// Display title shown in the frame progress footer.
  pub title: String,
  /// Optional short subtitle shown beside the title.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub subtitle: Option<String>,
  /// `true` when this slide renders the full un-dimmed diagram overview.
  pub is_overview: bool,
  /// Node IDs shown at full contrast in this stage.
  pub active_nodes: Vec<String>,
  /// Edge keys shown at full contrast in this stage.
  pub active_edges: Vec<String>,
  /// Group/layer/boundary/section IDs shown at full contrast in this stage.
  pub active_groups: Vec<String>,
  /// Subset of `active_nodes` spotlighted with a crisp accent focus ring.
  pub focus_nodes: Vec<String>,
}

/// Single rendered progressive frame containing pure SVG output(s) and stage metadata.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct ProgressiveFrame {
  pub stage: ProgressiveStage,
  /// Browser-clean pure SVG (`BrowserOnly` / `Dual`), zero `<foreignObject>`.
  pub svg: String,
  /// Exact-coordinate SVG (`UsvgOnly` / `Dual`) for PNG / PDF export.
  pub svg_usvg: String,
  pub width: u32,
  pub height: u32,
}

/// Complete multi-step progressive presentation output for a [`Document`].
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct ProgressiveRender {
  pub title: String,
  pub frames: Vec<ProgressiveFrame>,
  pub width: u32,
  pub height: u32,
  pub report: ValidationReport,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct StagesEnvelope {
  stages: Vec<ProgressiveStageSpec>,
}

/// Parses an explicit stages definition from YAML or JSON.
///
/// Accepts either a bare list of [`ProgressiveStageSpec`] items (`- title: ...`) or a
/// mapping with a top-level `stages:` key (`stages: [...]`).
pub fn parse_stages_spec(raw: &str) -> Result<Vec<ProgressiveStageSpec>, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Err("stages specification is empty".to_owned());
  }
  let is_json = trimmed.starts_with('[') || trimmed.starts_with('{');
  if is_json {
    if trimmed.starts_with('[') {
      serde_json::from_str::<Vec<ProgressiveStageSpec>>(trimmed)
        .map_err(|e| format!("invalid stages JSON array: {e}"))
    } else {
      serde_json::from_str::<StagesEnvelope>(trimmed)
        .map(|env| env.stages)
        .map_err(|e| format!("invalid stages JSON object (expected `{{\"stages\": [...]}}`): {e}"))
    }
  } else if trimmed.starts_with('-') {
    serde_saphyr::from_str::<Vec<ProgressiveStageSpec>>(trimmed)
      .map_err(|e| format!("invalid stages YAML list: {e}"))
  } else {
    serde_saphyr::from_str::<StagesEnvelope>(trimmed)
      .map(|env| env.stages)
      .or_else(|obj_err| {
        serde_saphyr::from_str::<Vec<ProgressiveStageSpec>>(trimmed)
          .map_err(|_| format!("invalid stages YAML (expected `stages:` list): {obj_err}"))
      })
  }
}

// ============================================================================
// Diagram Topology Extraction for Stage Planning
// ============================================================================

#[derive(Debug, Clone)]
struct GraphNode {
  id: String,
  group: Option<String>,
  is_container: bool,
  is_critical: bool,
}

#[derive(Debug, Clone)]
struct GraphEdge {
  key: String,
  from: String,
  to: String,
  label: Option<String>,
  kind: EdgeKind,
  step: Option<u8>,
}

#[derive(Debug, Clone)]
struct GraphGroup {
  id: String,
  title: String,
  members: Vec<String>,
}

#[derive(Debug, Default)]
struct ExtractedTopology {
  nodes: Vec<GraphNode>,
  edges: Vec<GraphEdge>,
  groups: Vec<GraphGroup>,
  /// Mindmap root + depth-1 branch specs `(branch_title, subtree_node_ids)`.
  mindmap_branches: Vec<(String, Vec<String>)>,
  mindmap_root_id: Option<String>,
  /// Sequence phases `(phase_title, message_edge_keys)`.
  sequence_phases: Vec<(String, Vec<String>)>,
}

impl ExtractedTopology {
  fn node_set(&self) -> HashSet<&str> {
    self.nodes.iter().map(|n| n.id.as_str()).collect()
  }

  fn edge_set(&self) -> HashSet<&str> {
    self.edges.iter().map(|e| e.key.as_str()).collect()
  }

  fn group_map(&self) -> HashMap<&str, &GraphGroup> {
    self.groups.iter().map(|g| (g.id.as_str(), g)).collect()
  }

  fn all_node_ids(&self) -> Vec<String> {
    self.nodes.iter().map(|n| n.id.clone()).collect()
  }

  fn all_edge_keys(&self) -> Vec<String> {
    self.edges.iter().map(|e| e.key.clone()).collect()
  }

  fn all_group_ids(&self) -> Vec<String> {
    self.groups.iter().map(|g| g.id.clone()).collect()
  }

  fn groups_for_nodes(&self, active_nodes: &HashSet<String>) -> Vec<String> {
    self
      .groups
      .iter()
      .filter(|g| g.members.iter().any(|m| active_nodes.contains(m)))
      .map(|g| g.id.clone())
      .collect()
  }
}

fn alloc_edge_key(
  explicit_id: Option<&str>,
  from: &str,
  to: &str,
  pair_counts: &mut HashMap<(String, String), usize>,
) -> String {
  let count = pair_counts
    .entry((from.to_owned(), to.to_owned()))
    .or_insert(0);
  let occ = *count;
  *count += 1;
  deterministic_edge_key(explicit_id, from, to, occ)
}

fn clean_single_line(raw: &str) -> String {
  raw
    .replace(['\n', '\r'], " ")
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ")
}

fn extract_topology(doc: &Document) -> ExtractedTopology {
  let mut topo = ExtractedTopology::default();
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();

  match &doc.diagram {
    Diagram::Arch(arch) => {
      for layer in &arch.layers {
        let mut members = Vec::new();
        for n in &layer.nodes {
          members.push(n.id.clone());
          topo.nodes.push(GraphNode {
            id: n.id.clone(),
            group: Some(layer.id.clone()),
            is_container: !n.enclose.is_empty(),
            is_critical: n.featured,
          });
        }
        topo.groups.push(GraphGroup {
          id: layer.id.clone(),
          title: clean_single_line(&layer.name),
          members,
        });
      }
      for e in &arch.edges {
        let key = alloc_edge_key(e.id.as_deref(), &e.from, &e.to, &mut pair_counts);
        topo.edges.push(GraphEdge {
          key,
          from: e.from.clone(),
          to: e.to.clone(),
          label: e.label.clone(),
          kind: e.kind,
          step: e.step,
        });
      }
    }
    Diagram::C4(c4) => {
      let mut by_group: HashMap<String, Vec<String>> = HashMap::new();
      for el in &c4.elements {
        if let Some(b) = &el.boundary {
          by_group.entry(b.clone()).or_default().push(el.id.clone());
        }
        topo.nodes.push(GraphNode {
          id: el.id.clone(),
          group: el.boundary.clone(),
          is_container: false,
          is_critical: false,
        });
      }
      for b in &c4.boundaries {
        topo.groups.push(GraphGroup {
          id: b.id.clone(),
          title: clean_single_line(&b.title),
          members: by_group.remove(&b.id).unwrap_or_default(),
        });
      }
      for rel in &c4.relations {
        let key = alloc_edge_key(rel.id.as_deref(), &rel.from, &rel.to, &mut pair_counts);
        topo.edges.push(GraphEdge {
          key,
          from: rel.from.clone(),
          to: rel.to.clone(),
          label: rel.label.clone(),
          kind: rel.kind,
          step: None,
        });
      }
    }
    Diagram::Flowchart(flow) => {
      let mut by_group: HashMap<String, Vec<String>> = HashMap::new();
      for n in &flow.nodes {
        if let Some(g) = &n.group {
          by_group.entry(g.clone()).or_default().push(n.id.clone());
        }
        topo.nodes.push(GraphNode {
          id: n.id.clone(),
          group: n.group.clone(),
          is_container: false,
          is_critical: false,
        });
      }
      for g in &flow.groups {
        topo.groups.push(GraphGroup {
          id: g.id.clone(),
          title: clean_single_line(&g.title),
          members: by_group.remove(&g.id).unwrap_or_default(),
        });
      }
      for e in &flow.edges {
        let key = alloc_edge_key(e.id.as_deref(), &e.from, &e.to, &mut pair_counts);
        topo.edges.push(GraphEdge {
          key,
          from: e.from.clone(),
          to: e.to.clone(),
          label: e.label.clone(),
          kind: e.kind,
          step: None,
        });
      }
    }
    Diagram::Class(cls) => {
      let mut by_group: HashMap<String, Vec<String>> = HashMap::new();
      for c in &cls.classes {
        if let Some(p) = &c.package {
          by_group.entry(p.clone()).or_default().push(c.id.clone());
        }
        topo.nodes.push(GraphNode {
          id: c.id.clone(),
          group: c.package.clone(),
          is_container: false,
          is_critical: false,
        });
      }
      for p in &cls.packages {
        topo.groups.push(GraphGroup {
          id: p.id.clone(),
          title: clean_single_line(&p.title),
          members: by_group.remove(&p.id).unwrap_or_default(),
        });
      }
      for r in &cls.relations {
        let key = alloc_edge_key(r.id.as_deref(), &r.from, &r.to, &mut pair_counts);
        topo.edges.push(GraphEdge {
          key,
          from: r.from.clone(),
          to: r.to.clone(),
          label: r.label.clone(),
          kind: EdgeKind::Normal,
          step: None,
        });
      }
    }
    Diagram::Er(er) => {
      let mut by_group: HashMap<String, Vec<String>> = HashMap::new();
      for ent in &er.entities {
        if let Some(g) = &ent.group {
          by_group.entry(g.clone()).or_default().push(ent.id.clone());
        }
        topo.nodes.push(GraphNode {
          id: ent.id.clone(),
          group: ent.group.clone(),
          is_container: false,
          is_critical: false,
        });
      }
      for g in &er.groups {
        topo.groups.push(GraphGroup {
          id: g.id.clone(),
          title: clean_single_line(&g.title),
          members: by_group.remove(&g.id).unwrap_or_default(),
        });
      }
      for r in &er.relations {
        let key = alloc_edge_key(r.id.as_deref(), &r.from, &r.to, &mut pair_counts);
        topo.edges.push(GraphEdge {
          key,
          from: r.from.clone(),
          to: r.to.clone(),
          label: r.label.clone(),
          kind: if r.identifying {
            EdgeKind::Main
          } else {
            EdgeKind::Normal
          },
          step: None,
        });
      }
    }
    Diagram::State(st) => {
      let mut by_group: HashMap<String, Vec<String>> = HashMap::new();
      for s in &st.states {
        if let Some(r) = &s.region {
          by_group.entry(r.clone()).or_default().push(s.id.clone());
        }
        topo.nodes.push(GraphNode {
          id: s.id.clone(),
          group: s.region.clone(),
          is_container: false,
          is_critical: false,
        });
      }
      for reg in &st.regions {
        topo.groups.push(GraphGroup {
          id: reg.id.clone(),
          title: clean_single_line(&reg.title),
          members: by_group.remove(&reg.id).unwrap_or_default(),
        });
      }
      for tr in &st.transitions {
        let key = alloc_edge_key(tr.id.as_deref(), &tr.from, &tr.to, &mut pair_counts);
        topo.edges.push(GraphEdge {
          key,
          from: tr.from.clone(),
          to: tr.to.clone(),
          label: tr.event.clone(),
          kind: tr.kind,
          step: None,
        });
      }
    }
    Diagram::Mindmap(mm) => {
      topo.mindmap_root_id = Some(mm.root.id.clone());
      collect_mindmap_nodes(&mm.root, &mut topo.nodes);
      for child in &mm.root.children {
        let mut subtree = Vec::new();
        collect_mindmap_subtree_ids(child, &mut subtree);
        topo
          .mindmap_branches
          .push((clean_single_line(&child.title), subtree));
      }
      for rel in &mm.relations {
        let key = alloc_edge_key(rel.id.as_deref(), &rel.from, &rel.to, &mut pair_counts);
        topo.edges.push(GraphEdge {
          key,
          from: rel.from.clone(),
          to: rel.to.clone(),
          label: rel.label.clone(),
          kind: rel.kind,
          step: None,
        });
      }
    }
    Diagram::Sequence(seq) => {
      for p in &seq.participants {
        topo.nodes.push(GraphNode {
          id: p.id.clone(),
          group: None,
          is_container: false,
          is_critical: false,
        });
      }
      extract_sequence_phases(
        &seq.events,
        &mut topo.edges,
        &mut topo.sequence_phases,
        &mut pair_counts,
      );
    }
    Diagram::Gantt(gantt) => {
      let mut by_sec: HashMap<String, Vec<String>> = HashMap::new();
      for t in &gantt.tasks {
        if let Some(s) = &t.section {
          by_sec.entry(s.clone()).or_default().push(t.id.clone());
        }
        topo.nodes.push(GraphNode {
          id: t.id.clone(),
          group: t.section.clone(),
          is_container: false,
          is_critical: matches!(
            t.status,
            GanttTaskStatus::Critical | GanttTaskStatus::Milestone
          ),
        });
      }
      for sec in &gantt.sections {
        topo.groups.push(GraphGroup {
          id: sec.id.clone(),
          title: clean_single_line(&sec.title),
          members: by_sec.remove(&sec.id).unwrap_or_default(),
        });
      }
      for dep in gantt.effective_dependencies() {
        topo.edges.push(GraphEdge {
          key: dep.key,
          from: dep.from,
          to: dep.to,
          label: dep.label,
          kind: dep.kind,
          step: None,
        });
      }
    }
  }

  topo
}

fn collect_mindmap_nodes(node: &MindmapNode, out: &mut Vec<GraphNode>) {
  out.push(GraphNode {
    id: node.id.clone(),
    group: None,
    is_container: false,
    is_critical: false,
  });
  for c in &node.children {
    collect_mindmap_nodes(c, out);
  }
}

fn collect_mindmap_subtree_ids(node: &MindmapNode, out: &mut Vec<String>) {
  out.push(node.id.clone());
  for c in &node.children {
    collect_mindmap_subtree_ids(c, out);
  }
}

fn collect_seq_group_edges(
  events: &[SeqEvent],
  edges: &mut Vec<GraphEdge>,
  keys_out: &mut Vec<String>,
  pair_counts: &mut HashMap<(String, String), usize>,
) {
  for ev in events {
    match ev {
      SeqEvent::Message(msg) => {
        let key = alloc_edge_key(msg.id.as_deref(), &msg.from, &msg.to, pair_counts);
        edges.push(GraphEdge {
          key: key.clone(),
          from: msg.from.clone(),
          to: msg.to.clone(),
          label: Some(msg.label.clone()),
          kind: EdgeKind::Normal,
          step: None,
        });
        keys_out.push(key);
      }
      SeqEvent::Group(grp) => {
        collect_seq_group_edges(&grp.events, edges, keys_out, pair_counts);
        for br in &grp.else_branches {
          collect_seq_group_edges(&br.events, edges, keys_out, pair_counts);
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
}

fn extract_sequence_phases(
  events: &[SeqEvent],
  edges: &mut Vec<GraphEdge>,
  phases: &mut Vec<(String, Vec<String>)>,
  pair_counts: &mut HashMap<(String, String), usize>,
) {
  let has_divider = events.iter().any(|e| matches!(e, SeqEvent::Divider(_)));
  let has_group = events.iter().any(|e| matches!(e, SeqEvent::Group(_)));

  if has_divider {
    let mut cur_title = "Initial Interaction".to_owned();
    let mut cur_keys: Vec<String> = Vec::new();
    for ev in events {
      match ev {
        SeqEvent::Divider(div) => {
          if !cur_keys.is_empty() {
            phases.push((cur_title, std::mem::take(&mut cur_keys)));
          }
          cur_title = clean_single_line(&div.label);
        }
        other => collect_seq_group_edges(
          std::slice::from_ref(other),
          edges,
          &mut cur_keys,
          pair_counts,
        ),
      }
    }
    if !cur_keys.is_empty() {
      phases.push((cur_title, cur_keys));
    }
    return;
  }

  if has_group {
    let mut standalone: Vec<String> = Vec::new();
    let mut seq_idx = 0usize;
    for ev in events {
      match ev {
        SeqEvent::Message(msg) => {
          let key = alloc_edge_key(msg.id.as_deref(), &msg.from, &msg.to, pair_counts);
          edges.push(GraphEdge {
            key: key.clone(),
            from: msg.from.clone(),
            to: msg.to.clone(),
            label: Some(msg.label.clone()),
            kind: EdgeKind::Normal,
            step: None,
          });
          standalone.push(key);
        }
        SeqEvent::Group(grp) => {
          if !standalone.is_empty() {
            seq_idx += 1;
            phases.push((
              format!("Phase {seq_idx} · Request Flow"),
              std::mem::take(&mut standalone),
            ));
          }
          let mut grp_keys = Vec::new();
          collect_seq_group_edges(&grp.events, edges, &mut grp_keys, pair_counts);
          for br in &grp.else_branches {
            collect_seq_group_edges(&br.events, edges, &mut grp_keys, pair_counts);
          }
          if !grp_keys.is_empty() {
            let label = clean_single_line(&grp.label);
            let title = if label.is_empty() {
              format!("{:?} Block", grp.kind)
            } else {
              format!("{:?}: {label}", grp.kind)
            };
            phases.push((title, grp_keys));
          }
        }
        SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
      }
    }
    if !standalone.is_empty() {
      let title = if phases.is_empty() {
        "Sequence Flow".to_owned()
      } else {
        "Finalization & Output".to_owned()
      };
      phases.push((title, standalone));
    }
    return;
  }

  // Flat message list: split into balanced chronological chunks (2–4 phases).
  let mut all_keys = Vec::new();
  collect_seq_group_edges(events, edges, &mut all_keys, pair_counts);
  if all_keys.len() <= 2 {
    if !all_keys.is_empty() {
      phases.push(("Message Exchange".to_owned(), all_keys));
    }
    return;
  }
  let target_phases = if all_keys.len() <= 4 {
    2
  } else if all_keys.len() <= 9 {
    3
  } else {
    4
  };
  let chunk_size = all_keys.len().div_ceil(target_phases);
  for (idx, chunk) in all_keys.chunks(chunk_size).enumerate() {
    let first_lbl = chunk
      .first()
      .and_then(|k| edges.iter().find(|e| e.key == *k))
      .and_then(|e| e.label.as_deref())
      .map(clean_single_line)
      .filter(|s| !s.is_empty());
    let title = match first_lbl {
      Some(lbl) => format!("Phase {} · {lbl}", idx + 1),
      None => format!("Phase {}", idx + 1),
    };
    phases.push((title, chunk.to_vec()));
  }
}

// ============================================================================
// Progressive Stage Planning
// ============================================================================

/// Derives the ordered list of presentation stages for `doc` according to `opts`.
///
/// Validates explicit stage entity references when `opts.stages` is non-empty.
pub fn plan_progressive_stages(
  doc: &Document,
  opts: &ProgressiveOptions,
) -> Result<Vec<ProgressiveStage>, RenderError> {
  let topo = extract_topology(doc);
  let mut stages: Vec<ProgressiveStage> = Vec::new();

  if opts.include_overview {
    stages.push(ProgressiveStage {
      index: 1,
      slug: "overview".to_owned(),
      title: "Full Architecture Overview".to_owned(),
      subtitle: doc.meta.subtitle.clone(),
      is_overview: true,
      active_nodes: topo.all_node_ids(),
      active_edges: topo.all_edge_keys(),
      active_groups: topo.all_group_ids(),
      focus_nodes: Vec::new(),
    });
  }

  if !opts.stages.is_empty() {
    let explicit = plan_explicit_stages(&topo, &opts.stages, opts.mode)?;
    stages.extend(explicit);
  } else {
    let derived = plan_auto_stages(doc.kind(), &topo, opts.mode);
    stages.extend(derived);
  }

  if stages.is_empty() {
    stages.push(ProgressiveStage {
      index: 1,
      slug: "overview".to_owned(),
      title: clean_single_line(&doc.meta.title),
      subtitle: doc.meta.subtitle.clone(),
      is_overview: true,
      active_nodes: topo.all_node_ids(),
      active_edges: topo.all_edge_keys(),
      active_groups: topo.all_group_ids(),
      focus_nodes: Vec::new(),
    });
  }

  for (i, st) in stages.iter_mut().enumerate() {
    st.index = i + 1;
  }

  Ok(stages)
}

fn plan_explicit_stages(
  topo: &ExtractedTopology,
  specs: &[ProgressiveStageSpec],
  global_mode: ProgressiveMode,
) -> Result<Vec<ProgressiveStage>, RenderError> {
  let valid_nodes = topo.node_set();
  let valid_edges = topo.edge_set();
  let group_map = topo.group_map();
  let edge_by_key: HashMap<&str, &GraphEdge> =
    topo.edges.iter().map(|e| (e.key.as_str(), e)).collect();

  let mut out = Vec::with_capacity(specs.len());
  let mut acc_nodes: HashSet<String> = HashSet::new();
  let mut acc_edges: HashSet<String> = HashSet::new();
  let mut acc_groups: HashSet<String> = HashSet::new();

  for (idx, spec) in specs.iter().enumerate() {
    let title = clean_single_line(&spec.title);
    if title.is_empty() {
      return Err(RenderError::Pptx(format!(
        "progressive stage #{} has an empty title",
        idx + 1
      )));
    }
    let mut stage_nodes: HashSet<String> = HashSet::new();
    let mut stage_edges: HashSet<String> = HashSet::new();
    let mut stage_groups: HashSet<String> = HashSet::new();

    for gid in &spec.groups {
      let Some(grp) = group_map.get(gid.as_str()) else {
        return Err(RenderError::Pptx(format!(
          "progressive stage '{}' references unknown group '{}'",
          title, gid
        )));
      };
      stage_groups.insert(gid.clone());
      for m in &grp.members {
        stage_nodes.insert(m.clone());
      }
    }

    for nid in &spec.nodes {
      if !valid_nodes.contains(nid.as_str()) {
        return Err(RenderError::Pptx(format!(
          "progressive stage '{}' references unknown node '{}'",
          title, nid
        )));
      }
      stage_nodes.insert(nid.clone());
    }

    for ek in &spec.edges {
      if !valid_edges.contains(ek.as_str()) {
        return Err(RenderError::Pptx(format!(
          "progressive stage '{}' references unknown edge '{}'",
          title, ek
        )));
      }
      stage_edges.insert(ek.clone());
      if let Some(edge) = edge_by_key.get(ek.as_str()) {
        stage_nodes.insert(edge.from.clone());
        stage_nodes.insert(edge.to.clone());
      }
    }

    // If the stage named nodes/groups without explicitly pinning edges, activate edges
    // connecting active nodes so flows light up naturally.
    if spec.edges.is_empty() {
      for edge in &topo.edges {
        if stage_nodes.contains(&edge.from) && stage_nodes.contains(&edge.to) {
          stage_edges.insert(edge.key.clone());
        }
      }
    }

    let is_cumulative = spec
      .cumulative
      .unwrap_or(matches!(global_mode, ProgressiveMode::Cumulative));

    let focus_nodes = ordered_subset(&topo.all_node_ids(), &stage_nodes);

    if is_cumulative {
      acc_nodes.extend(stage_nodes);
      acc_edges.extend(stage_edges);
      acc_groups.extend(stage_groups);
      if spec.edges.is_empty() {
        for edge in &topo.edges {
          if acc_nodes.contains(&edge.from) && acc_nodes.contains(&edge.to) {
            acc_edges.insert(edge.key.clone());
          }
        }
      }
      for g in topo.groups_for_nodes(&acc_nodes) {
        acc_groups.insert(g);
      }
      out.push(ProgressiveStage {
        index: 0,
        slug: slugify_stage(&title, idx + 1),
        title,
        subtitle: spec.subtitle.clone(),
        is_overview: false,
        active_nodes: ordered_subset(&topo.all_node_ids(), &acc_nodes),
        active_edges: ordered_subset(&topo.all_edge_keys(), &acc_edges),
        active_groups: ordered_subset(&topo.all_group_ids(), &acc_groups),
        focus_nodes,
      });
    } else {
      for g in topo.groups_for_nodes(&stage_nodes) {
        stage_groups.insert(g);
      }
      out.push(ProgressiveStage {
        index: 0,
        slug: slugify_stage(&title, idx + 1),
        title,
        subtitle: spec.subtitle.clone(),
        is_overview: false,
        active_nodes: ordered_subset(&topo.all_node_ids(), &stage_nodes),
        active_edges: ordered_subset(&topo.all_edge_keys(), &stage_edges),
        active_groups: ordered_subset(&topo.all_group_ids(), &stage_groups),
        focus_nodes,
      });
    }
  }

  Ok(out)
}

fn plan_auto_stages(
  kind: DiagramKind,
  topo: &ExtractedTopology,
  mode: ProgressiveMode,
) -> Vec<ProgressiveStage> {
  // Priority 1: Explicit numbered `step` values on edges (e.g., Arch step 1..N).
  let mut by_step: BTreeMap<u8, Vec<&GraphEdge>> = BTreeMap::new();
  let mut unstepped_edges: Vec<&GraphEdge> = Vec::new();
  for edge in &topo.edges {
    if let Some(step) = edge.step {
      by_step.entry(step).or_default().push(edge);
    } else {
      unstepped_edges.push(edge);
    }
  }
  if by_step.len() >= 2 {
    let cumulative = !matches!(mode, ProgressiveMode::Spotlight);
    return build_step_stages(topo, &by_step, &unstepped_edges, cumulative);
  }

  // Priority 2: Diagram-kind natural progressions (Sequence, Mindmap, Gantt).
  match kind {
    DiagramKind::Sequence if !topo.sequence_phases.is_empty() => {
      let cumulative = !matches!(mode, ProgressiveMode::Spotlight);
      return build_sequence_stages(topo, cumulative);
    }
    DiagramKind::Mindmap if topo.mindmap_branches.len() >= 2 => {
      let cumulative = matches!(mode, ProgressiveMode::Cumulative);
      return build_mindmap_stages(topo, cumulative);
    }
    DiagramKind::Gantt if topo.groups.len() >= 2 || topo.nodes.iter().any(|n| n.is_critical) => {
      let cumulative = matches!(mode, ProgressiveMode::Cumulative);
      return build_gantt_stages(topo, cumulative);
    }
    _ => {}
  }

  // Priority 3: Layered / grouped diagrams (`Arch`, `C4`, `Flowchart`, `Class`, `Er`, `State`).
  let non_empty_groups: Vec<&GraphGroup> = topo
    .groups
    .iter()
    .filter(|g| !g.members.is_empty())
    .collect();
  if non_empty_groups.len() >= 2 {
    let cumulative = matches!(mode, ProgressiveMode::Cumulative);
    return build_group_stages(topo, &non_empty_groups, cumulative);
  }

  // Priority 4: Primary hot-path (`kind: main`) vs supporting/secondary paths.
  let main_edges: Vec<&GraphEdge> = topo
    .edges
    .iter()
    .filter(|e| e.kind == EdgeKind::Main)
    .collect();
  let other_edges: Vec<&GraphEdge> = topo
    .edges
    .iter()
    .filter(|e| e.kind != EdgeKind::Main)
    .collect();
  if !main_edges.is_empty() && !other_edges.is_empty() {
    let cumulative = matches!(mode, ProgressiveMode::Cumulative);
    return build_hot_path_stages(topo, &main_edges, &other_edges, cumulative);
  }

  // Priority 5: Topological BFS depth waves (fallback for flat ungrouped graphs).
  build_topological_wave_stages(topo, matches!(mode, ProgressiveMode::Cumulative))
}

fn build_step_stages(
  topo: &ExtractedTopology,
  by_step: &BTreeMap<u8, Vec<&GraphEdge>>,
  unstepped: &[&GraphEdge],
  cumulative: bool,
) -> Vec<ProgressiveStage> {
  let mut stages = Vec::new();
  let mut acc_nodes: HashSet<String> = HashSet::new();
  let mut acc_edges: HashSet<String> = HashSet::new();

  for (&step_num, step_edges) in by_step {
    let mut step_nodes: HashSet<String> = HashSet::new();
    let mut step_edge_keys: HashSet<String> = HashSet::new();
    for e in step_edges {
      step_nodes.insert(e.from.clone());
      step_nodes.insert(e.to.clone());
      step_edge_keys.insert(e.key.clone());
    }

    let label_hint = step_edges
      .iter()
      .filter_map(|e| e.label.as_deref())
      .map(clean_single_line)
      .find(|s| !s.is_empty());
    let title = match label_hint {
      Some(lbl) => format!("Step {step_num} · {lbl}"),
      None => format!("Step {step_num}"),
    };
    let focus_nodes = ordered_subset(&topo.all_node_ids(), &step_nodes);

    if cumulative {
      acc_nodes.extend(step_nodes);
      acc_edges.extend(step_edge_keys);
      let active_groups = topo.groups_for_nodes(&acc_nodes);
      stages.push(ProgressiveStage {
        index: 0,
        slug: format!("step-{step_num}"),
        title,
        subtitle: None,
        is_overview: false,
        active_nodes: ordered_subset(&topo.all_node_ids(), &acc_nodes),
        active_edges: ordered_subset(&topo.all_edge_keys(), &acc_edges),
        active_groups,
        focus_nodes,
      });
    } else {
      let active_groups = topo.groups_for_nodes(&step_nodes);
      stages.push(ProgressiveStage {
        index: 0,
        slug: format!("step-{step_num}"),
        title,
        subtitle: None,
        is_overview: false,
        active_nodes: ordered_subset(&topo.all_node_ids(), &step_nodes),
        active_edges: ordered_subset(&topo.all_edge_keys(), &step_edge_keys),
        active_groups,
        focus_nodes,
      });
    }
  }

  if !unstepped.is_empty() {
    let mut rem_nodes: HashSet<String> = HashSet::new();
    let mut rem_edges: HashSet<String> = HashSet::new();
    for e in unstepped {
      rem_nodes.insert(e.from.clone());
      rem_nodes.insert(e.to.clone());
      rem_edges.insert(e.key.clone());
    }
    let focus_nodes = ordered_subset(&topo.all_node_ids(), &rem_nodes);
    if cumulative {
      acc_nodes.extend(rem_nodes);
      acc_edges.extend(rem_edges);
      let active_groups = topo.groups_for_nodes(&acc_nodes);
      stages.push(ProgressiveStage {
        index: 0,
        slug: "supporting-paths".to_owned(),
        title: "Supporting & Async Paths".to_owned(),
        subtitle: None,
        is_overview: false,
        active_nodes: ordered_subset(&topo.all_node_ids(), &acc_nodes),
        active_edges: ordered_subset(&topo.all_edge_keys(), &acc_edges),
        active_groups,
        focus_nodes,
      });
    } else {
      let active_groups = topo.groups_for_nodes(&rem_nodes);
      stages.push(ProgressiveStage {
        index: 0,
        slug: "supporting-paths".to_owned(),
        title: "Supporting & Async Paths".to_owned(),
        subtitle: None,
        is_overview: false,
        active_nodes: ordered_subset(&topo.all_node_ids(), &rem_nodes),
        active_edges: ordered_subset(&topo.all_edge_keys(), &rem_edges),
        active_groups,
        focus_nodes,
      });
    }
  }

  stages
}

fn build_sequence_stages(topo: &ExtractedTopology, cumulative: bool) -> Vec<ProgressiveStage> {
  let edge_map: HashMap<&str, &GraphEdge> =
    topo.edges.iter().map(|e| (e.key.as_str(), e)).collect();
  let mut stages = Vec::with_capacity(topo.sequence_phases.len());
  let mut acc_nodes: HashSet<String> = HashSet::new();
  let mut acc_edges: HashSet<String> = HashSet::new();

  for (idx, (title, keys)) in topo.sequence_phases.iter().enumerate() {
    let mut phase_nodes: HashSet<String> = HashSet::new();
    let mut phase_edges: HashSet<String> = HashSet::new();
    for k in keys {
      phase_edges.insert(k.clone());
      if let Some(edge) = edge_map.get(k.as_str()) {
        phase_nodes.insert(edge.from.clone());
        phase_nodes.insert(edge.to.clone());
      }
    }
    let focus_nodes = ordered_subset(&topo.all_node_ids(), &phase_nodes);

    if cumulative {
      acc_nodes.extend(phase_nodes);
      acc_edges.extend(phase_edges);
      stages.push(ProgressiveStage {
        index: 0,
        slug: slugify_stage(title, idx + 1),
        title: title.clone(),
        subtitle: None,
        is_overview: false,
        active_nodes: ordered_subset(&topo.all_node_ids(), &acc_nodes),
        active_edges: ordered_subset(&topo.all_edge_keys(), &acc_edges),
        active_groups: Vec::new(),
        focus_nodes,
      });
    } else {
      stages.push(ProgressiveStage {
        index: 0,
        slug: slugify_stage(title, idx + 1),
        title: title.clone(),
        subtitle: None,
        is_overview: false,
        active_nodes: ordered_subset(&topo.all_node_ids(), &phase_nodes),
        active_edges: ordered_subset(&topo.all_edge_keys(), &phase_edges),
        active_groups: Vec::new(),
        focus_nodes,
      });
    }
  }

  stages
}

fn build_mindmap_stages(topo: &ExtractedTopology, cumulative: bool) -> Vec<ProgressiveStage> {
  let mut stages = Vec::with_capacity(topo.mindmap_branches.len());
  let mut acc_nodes: HashSet<String> = HashSet::new();
  if let Some(root) = &topo.mindmap_root_id {
    acc_nodes.insert(root.clone());
  }

  for (idx, (branch_title, subtree)) in topo.mindmap_branches.iter().enumerate() {
    let mut stage_nodes: HashSet<String> = HashSet::new();
    if let Some(root) = &topo.mindmap_root_id {
      stage_nodes.insert(root.clone());
    }
    for id in subtree {
      stage_nodes.insert(id.clone());
    }
    let focus_nodes = subtree.first().cloned().into_iter().collect::<Vec<_>>();

    let active_set = if cumulative {
      acc_nodes.extend(stage_nodes);
      acc_nodes.clone()
    } else {
      stage_nodes
    };
    let active_edges: HashSet<String> = topo
      .edges
      .iter()
      .filter(|e| active_set.contains(&e.from) && active_set.contains(&e.to))
      .map(|e| e.key.clone())
      .collect();

    stages.push(ProgressiveStage {
      index: 0,
      slug: slugify_stage(branch_title, idx + 1),
      title: branch_title.clone(),
      subtitle: None,
      is_overview: false,
      active_nodes: ordered_subset(&topo.all_node_ids(), &active_set),
      active_edges: ordered_subset(&topo.all_edge_keys(), &active_edges),
      active_groups: Vec::new(),
      focus_nodes,
    });
  }

  stages
}

fn build_gantt_stages(topo: &ExtractedTopology, cumulative: bool) -> Vec<ProgressiveStage> {
  let mut stages = Vec::new();
  let mut acc_nodes: HashSet<String> = HashSet::new();
  let mut acc_edges: HashSet<String> = HashSet::new();

  let critical_nodes: HashSet<String> = topo
    .nodes
    .iter()
    .filter(|n| n.is_critical)
    .map(|n| n.id.clone())
    .collect();
  if !critical_nodes.is_empty() && critical_nodes.len() < topo.nodes.len() {
    let crit_edges: HashSet<String> = topo
      .edges
      .iter()
      .filter(|e| {
        e.kind == EdgeKind::Main
          || (critical_nodes.contains(&e.from) && critical_nodes.contains(&e.to))
      })
      .map(|e| e.key.clone())
      .collect();
    let mut nodes_with_deps = critical_nodes.clone();
    for e in &topo.edges {
      if crit_edges.contains(&e.key) {
        nodes_with_deps.insert(e.from.clone());
        nodes_with_deps.insert(e.to.clone());
      }
    }
    let focus_nodes = ordered_subset(&topo.all_node_ids(), &critical_nodes);
    let active_groups = topo.groups_for_nodes(&nodes_with_deps);
    if cumulative {
      acc_nodes.extend(nodes_with_deps.iter().cloned());
      acc_edges.extend(crit_edges.iter().cloned());
    }
    stages.push(ProgressiveStage {
      index: 0,
      slug: "critical-path".to_owned(),
      title: "Critical Path & Milestones".to_owned(),
      subtitle: None,
      is_overview: false,
      active_nodes: ordered_subset(&topo.all_node_ids(), &nodes_with_deps),
      active_edges: ordered_subset(&topo.all_edge_keys(), &crit_edges),
      active_groups,
      focus_nodes,
    });
  }

  for (idx, grp) in topo.groups.iter().enumerate() {
    if grp.members.is_empty() {
      continue;
    }
    let sec_nodes: HashSet<String> = grp.members.iter().cloned().collect();
    let focus_nodes = ordered_subset(&topo.all_node_ids(), &sec_nodes);
    let (active_nodes_set, active_edges_set) = if cumulative {
      acc_nodes.extend(sec_nodes);
      for e in &topo.edges {
        if acc_nodes.contains(&e.from) && acc_nodes.contains(&e.to) {
          acc_edges.insert(e.key.clone());
        }
      }
      (acc_nodes.clone(), acc_edges.clone())
    } else {
      let mut sec_edges = HashSet::new();
      for e in &topo.edges {
        if sec_nodes.contains(&e.from) || sec_nodes.contains(&e.to) {
          sec_edges.insert(e.key.clone());
        }
      }
      (sec_nodes, sec_edges)
    };
    let active_groups = if cumulative {
      topo.groups_for_nodes(&active_nodes_set)
    } else {
      vec![grp.id.clone()]
    };
    stages.push(ProgressiveStage {
      index: 0,
      slug: slugify_stage(&grp.title, idx + 1),
      title: grp.title.clone(),
      subtitle: None,
      is_overview: false,
      active_nodes: ordered_subset(&topo.all_node_ids(), &active_nodes_set),
      active_edges: ordered_subset(&topo.all_edge_keys(), &active_edges_set),
      active_groups,
      focus_nodes,
    });
  }

  stages
}

fn build_group_stages(
  topo: &ExtractedTopology,
  groups: &[&GraphGroup],
  cumulative: bool,
) -> Vec<ProgressiveStage> {
  let mut stages = Vec::new();
  let mut acc_nodes: HashSet<String> = HashSet::new();
  let mut acc_edges: HashSet<String> = HashSet::new();

  // Include any ungrouped external actors (e.g. C4 Person outside System Boundary) as a first context stage.
  let ungrouped: Vec<String> = topo
    .nodes
    .iter()
    .filter(|n| n.group.is_none() && !n.is_container)
    .map(|n| n.id.clone())
    .collect();
  if !ungrouped.is_empty() {
    let ug_set: HashSet<String> = ungrouped.iter().cloned().collect();
    let ug_edges: HashSet<String> = topo
      .edges
      .iter()
      .filter(|e| ug_set.contains(&e.from) || ug_set.contains(&e.to))
      .map(|e| e.key.clone())
      .collect();
    let mut expanded = ug_set.clone();
    for e in &topo.edges {
      if ug_edges.contains(&e.key) {
        expanded.insert(e.from.clone());
        expanded.insert(e.to.clone());
      }
    }
    if cumulative {
      acc_nodes.extend(ug_set.iter().cloned());
    }
    let active_groups = topo.groups_for_nodes(&expanded);
    stages.push(ProgressiveStage {
      index: 0,
      slug: "external-actors".to_owned(),
      title: "External Entry & Actors".to_owned(),
      subtitle: None,
      is_overview: false,
      active_nodes: ordered_subset(&topo.all_node_ids(), &expanded),
      active_edges: ordered_subset(&topo.all_edge_keys(), &ug_edges),
      active_groups,
      focus_nodes: ungrouped,
    });
  }

  for (idx, grp) in groups.iter().enumerate() {
    let grp_nodes: HashSet<String> = grp.members.iter().cloned().collect();
    let focus_nodes: Vec<String> = topo
      .nodes
      .iter()
      .filter(|n| !n.is_container && grp_nodes.contains(&n.id))
      .map(|n| n.id.clone())
      .collect();

    if cumulative {
      acc_nodes.extend(grp_nodes);
      for e in &topo.edges {
        if acc_nodes.contains(&e.from) && acc_nodes.contains(&e.to) {
          acc_edges.insert(e.key.clone());
        }
      }
      let active_groups = topo.groups_for_nodes(&acc_nodes);
      stages.push(ProgressiveStage {
        index: 0,
        slug: slugify_stage(&grp.title, idx + 1),
        title: grp.title.clone(),
        subtitle: None,
        is_overview: false,
        active_nodes: ordered_subset(&topo.all_node_ids(), &acc_nodes),
        active_edges: ordered_subset(&topo.all_edge_keys(), &acc_edges),
        active_groups,
        focus_nodes,
      });
    } else {
      let mut stage_edges = HashSet::new();
      let mut stage_nodes = grp_nodes.clone();
      for e in &topo.edges {
        if grp_nodes.contains(&e.from) && grp_nodes.contains(&e.to) {
          stage_edges.insert(e.key.clone());
        } else if grp_nodes.contains(&e.to) && !grp_nodes.contains(&e.from) {
          // Light up direct incoming calls so layer boundaries show how traffic enters.
          stage_edges.insert(e.key.clone());
          stage_nodes.insert(e.from.clone());
        }
      }
      let active_groups = topo.groups_for_nodes(&stage_nodes);
      stages.push(ProgressiveStage {
        index: 0,
        slug: slugify_stage(&grp.title, idx + 1),
        title: grp.title.clone(),
        subtitle: None,
        is_overview: false,
        active_nodes: ordered_subset(&topo.all_node_ids(), &stage_nodes),
        active_edges: ordered_subset(&topo.all_edge_keys(), &stage_edges),
        active_groups,
        focus_nodes,
      });
    }
  }

  // Append a dedicated Primary Hot-Path spotlight whenever `kind: main` edges exist and
  // form a meaningful subset of the overall diagram.
  let main_edges: Vec<&GraphEdge> = topo
    .edges
    .iter()
    .filter(|e| e.kind == EdgeKind::Main)
    .collect();
  if !main_edges.is_empty() && main_edges.len() < topo.edges.len() {
    let mut hot_nodes: HashSet<String> = HashSet::new();
    let mut hot_edges: HashSet<String> = HashSet::new();
    for e in &main_edges {
      hot_nodes.insert(e.from.clone());
      hot_nodes.insert(e.to.clone());
      hot_edges.insert(e.key.clone());
    }
    let focus_nodes = ordered_subset(&topo.all_node_ids(), &hot_nodes);
    let active_groups = topo.groups_for_nodes(&hot_nodes);
    stages.push(ProgressiveStage {
      index: 0,
      slug: "primary-hot-path".to_owned(),
      title: "Primary Hot-Path".to_owned(),
      subtitle: None,
      is_overview: false,
      active_nodes: ordered_subset(&topo.all_node_ids(), &hot_nodes),
      active_edges: ordered_subset(&topo.all_edge_keys(), &hot_edges),
      active_groups,
      focus_nodes,
    });
  }

  stages
}

fn build_hot_path_stages(
  topo: &ExtractedTopology,
  main_edges: &[&GraphEdge],
  other_edges: &[&GraphEdge],
  cumulative: bool,
) -> Vec<ProgressiveStage> {
  let mut main_nodes: HashSet<String> = HashSet::new();
  let mut main_keys: HashSet<String> = HashSet::new();
  for e in main_edges {
    main_nodes.insert(e.from.clone());
    main_nodes.insert(e.to.clone());
    main_keys.insert(e.key.clone());
  }
  let main_focus = ordered_subset(&topo.all_node_ids(), &main_nodes);
  let main_groups = topo.groups_for_nodes(&main_nodes);

  let mut other_nodes: HashSet<String> = HashSet::new();
  let mut other_keys: HashSet<String> = HashSet::new();
  for e in other_edges {
    other_nodes.insert(e.from.clone());
    other_nodes.insert(e.to.clone());
    other_keys.insert(e.key.clone());
  }
  let other_focus = ordered_subset(&topo.all_node_ids(), &other_nodes);

  let mut stages = vec![ProgressiveStage {
    index: 0,
    slug: "primary-hot-path".to_owned(),
    title: "Primary Hot-Path".to_owned(),
    subtitle: None,
    is_overview: false,
    active_nodes: ordered_subset(&topo.all_node_ids(), &main_nodes),
    active_edges: ordered_subset(&topo.all_edge_keys(), &main_keys),
    active_groups: main_groups,
    focus_nodes: main_focus,
  }];

  if cumulative {
    let all_nodes = topo.all_node_ids();
    let all_edges = topo.all_edge_keys();
    let all_groups = topo.all_group_ids();
    stages.push(ProgressiveStage {
      index: 0,
      slug: "supporting-paths".to_owned(),
      title: "Supporting & Branch Paths".to_owned(),
      subtitle: None,
      is_overview: false,
      active_nodes: all_nodes,
      active_edges: all_edges,
      active_groups: all_groups,
      focus_nodes: other_focus,
    });
  } else {
    let other_groups = topo.groups_for_nodes(&other_nodes);
    stages.push(ProgressiveStage {
      index: 0,
      slug: "supporting-paths".to_owned(),
      title: "Supporting & Branch Paths".to_owned(),
      subtitle: None,
      is_overview: false,
      active_nodes: ordered_subset(&topo.all_node_ids(), &other_nodes),
      active_edges: ordered_subset(&topo.all_edge_keys(), &other_keys),
      active_groups: other_groups,
      focus_nodes: other_focus,
    });
  }

  stages
}

fn build_topological_wave_stages(
  topo: &ExtractedTopology,
  cumulative: bool,
) -> Vec<ProgressiveStage> {
  if topo.nodes.len() <= 1 {
    return Vec::new();
  }

  let mut in_deg: HashMap<&str, usize> = topo.nodes.iter().map(|n| (n.id.as_str(), 0)).collect();
  let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
  for e in &topo.edges {
    if e.from != e.to {
      adj.entry(e.from.as_str()).or_default().push(e.to.as_str());
      if let Some(d) = in_deg.get_mut(e.to.as_str()) {
        *d += 1;
      }
    }
  }

  let mut depth: HashMap<&str, usize> = HashMap::new();
  let mut queue: VecDeque<&str> = VecDeque::new();
  for n in &topo.nodes {
    if in_deg.get(n.id.as_str()).copied().unwrap_or(0) == 0 {
      depth.insert(n.id.as_str(), 0);
      queue.push_back(n.id.as_str());
    }
  }
  if queue.is_empty()
    && let Some(first) = topo.nodes.first()
  {
    depth.insert(first.id.as_str(), 0);
    queue.push_back(first.id.as_str());
  }

  while let Some(u) = queue.pop_front() {
    let d = depth.get(u).copied().unwrap_or(0);
    if let Some(neighbors) = adj.get(u) {
      for &v in neighbors {
        if !depth.contains_key(v) {
          depth.insert(v, d + 1);
          queue.push_back(v);
        }
      }
    }
  }
  let max_d = depth.values().copied().max().unwrap_or(0);
  for n in &topo.nodes {
    depth.entry(n.id.as_str()).or_insert(max_d);
  }

  let mut by_depth: BTreeMap<usize, Vec<String>> = BTreeMap::new();
  for n in &topo.nodes {
    let d = depth.get(n.id.as_str()).copied().unwrap_or(0);
    by_depth.entry(d).or_default().push(n.id.clone());
  }

  // Merge depths into at most 4 balanced visual waves.
  let raw_waves: Vec<Vec<String>> = by_depth.into_values().collect();
  if raw_waves.len() <= 1 {
    return Vec::new();
  }
  let waves: Vec<Vec<String>> = if raw_waves.len() <= 4 {
    raw_waves
  } else {
    let per_bucket = raw_waves.len().div_ceil(4);
    raw_waves
      .chunks(per_bucket)
      .map(|chunk| chunk.iter().flat_map(|v| v.iter().cloned()).collect())
      .collect()
  };

  let mut stages = Vec::with_capacity(waves.len());
  let mut acc_nodes: HashSet<String> = HashSet::new();
  let mut acc_edges: HashSet<String> = HashSet::new();

  for (idx, wave_nodes) in waves.into_iter().enumerate() {
    let wave_set: HashSet<String> = wave_nodes.iter().cloned().collect();
    let title = match idx {
      0 => "Stage 1 · Entry & Sources".to_owned(),
      i if i + 1 == stages.capacity() => format!("Stage {} · Outputs & Sinks", i + 1),
      i => format!("Stage {} · Processing Flow", i + 1),
    };
    let focus_nodes = ordered_subset(&topo.all_node_ids(), &wave_set);

    if cumulative {
      acc_nodes.extend(wave_set);
      for e in &topo.edges {
        if acc_nodes.contains(&e.from) && acc_nodes.contains(&e.to) {
          acc_edges.insert(e.key.clone());
        }
      }
      let active_groups = topo.groups_for_nodes(&acc_nodes);
      stages.push(ProgressiveStage {
        index: 0,
        slug: format!("stage-{}", idx + 1),
        title,
        subtitle: None,
        is_overview: false,
        active_nodes: ordered_subset(&topo.all_node_ids(), &acc_nodes),
        active_edges: ordered_subset(&topo.all_edge_keys(), &acc_edges),
        active_groups,
        focus_nodes,
      });
    } else {
      let mut stage_edges = HashSet::new();
      let mut stage_nodes = wave_set.clone();
      for e in &topo.edges {
        if wave_set.contains(&e.from) && wave_set.contains(&e.to) {
          stage_edges.insert(e.key.clone());
        } else if wave_set.contains(&e.to) {
          stage_edges.insert(e.key.clone());
          stage_nodes.insert(e.from.clone());
        }
      }
      let active_groups = topo.groups_for_nodes(&stage_nodes);
      stages.push(ProgressiveStage {
        index: 0,
        slug: format!("stage-{}", idx + 1),
        title,
        subtitle: None,
        is_overview: false,
        active_nodes: ordered_subset(&topo.all_node_ids(), &stage_nodes),
        active_edges: ordered_subset(&topo.all_edge_keys(), &stage_edges),
        active_groups,
        focus_nodes,
      });
    }
  }

  stages
}

fn ordered_subset(all_ordered: &[String], set: &HashSet<String>) -> Vec<String> {
  all_ordered
    .iter()
    .filter(|id| set.contains(*id))
    .cloned()
    .collect()
}

fn slugify_stage(title: &str, fallback_idx: usize) -> String {
  let mut slug = String::new();
  let mut last_dash = false;
  for ch in title.chars() {
    if ch.is_ascii_alphanumeric() {
      slug.push(ch.to_ascii_lowercase());
      last_dash = false;
    } else if !last_dash && !slug.is_empty() {
      slug.push('-');
      last_dash = true;
    }
  }
  while slug.ends_with('-') {
    slug.pop();
  }
  if slug.len() > 36 {
    slug.truncate(36);
    while slug.ends_with('-') {
      slug.pop();
    }
  }
  if slug.is_empty() {
    format!("stage-{fallback_idx}")
  } else {
    slug
  }
}

// ============================================================================
// Progressive Pure-SVG Frame Generation & Multi-Slide PPTX Export
// ============================================================================

/// Renders `doc` once and builds the complete progressive sequence of pure-SVG frames.
pub fn render_progressive_with_target(
  engine: &mut Engine,
  doc: &Document,
  opts: &ProgressiveOptions,
  target: RenderTarget,
) -> Result<ProgressiveRender, RenderError> {
  let stages = plan_progressive_stages(doc, opts)?;
  let theme = ResolvedTheme::resolve(&doc.theme);
  let base = engine.render_with_target(doc, target)?;
  let dim_opacity = opts.dim_opacity.clamp(0.06, 0.85);
  let base_w = base.width;
  let base_h = base.height;
  let final_h = base_h.saturating_add(PROGRESSIVE_FOOTER_HEIGHT);
  let total_stages = stages.len();
  let kind = doc.kind();

  let mut frames = Vec::with_capacity(total_stages);
  for stage in stages {
    let svg = if target.wants_browser() && !base.svg.is_empty() {
      build_stage_svg(
        &base.svg,
        &base.scene,
        kind,
        &stage,
        total_stages,
        dim_opacity,
        base_w,
        base_h,
        final_h,
        &theme,
        engine.text_engine_mut(),
        TextRenderMode::BrowserClean,
      )
    } else {
      String::new()
    };

    let svg_usvg = if target.wants_usvg() && !base.svg_usvg.is_empty() {
      build_stage_svg(
        &base.svg_usvg,
        &base.scene,
        kind,
        &stage,
        total_stages,
        dim_opacity,
        base_w,
        base_h,
        final_h,
        &theme,
        engine.text_engine_mut(),
        TextRenderMode::UsvgExact,
      )
    } else {
      String::new()
    };

    frames.push(ProgressiveFrame {
      stage,
      svg,
      svg_usvg,
      width: base_w,
      height: final_h,
    });
  }

  Ok(ProgressiveRender {
    title: clean_single_line(&doc.meta.title),
    frames,
    width: base_w,
    height: final_h,
    report: base.report,
  })
}

/// Exports all frames of a [`ProgressiveRender`] as a single multi-slide editable
/// DrawingML `.pptx` deck (`slide1.xml` .. `slideN.xml`).
#[cfg(feature = "export-pptx")]
pub fn export_progressive_pptx(progressive: &ProgressiveRender) -> Result<Vec<u8>, RenderError> {
  if progressive.frames.is_empty() {
    return Err(RenderError::Pptx(
      "progressive render contains no frames to export".into(),
    ));
  }
  let mut svgs: Vec<&str> = Vec::with_capacity(progressive.frames.len());
  for frame in &progressive.frames {
    let payload = if !frame.svg.is_empty() {
      frame.svg.as_str()
    } else if !frame.svg_usvg.is_empty() {
      frame.svg_usvg.as_str()
    } else {
      return Err(RenderError::Pptx(
        "progressive frame lacks SVG payload (render with BrowserOnly, UsvgOnly, or Dual)".into(),
      ));
    };
    svgs.push(payload);
  }
  let title = (!progressive.title.trim().is_empty()).then_some(progressive.title.as_str());
  crate::render::pptx::svgs_to_pptx(title, &svgs)
}

#[allow(clippy::too_many_arguments)]
fn build_stage_svg(
  base_svg: &str,
  scene: &LintScene,
  kind: DiagramKind,
  stage: &ProgressiveStage,
  total_stages: usize,
  dim_opacity: f32,
  base_w: u32,
  base_h: u32,
  final_h: u32,
  theme: &ResolvedTheme,
  text_engine: &mut TextEngine,
  mode: TextRenderMode,
) -> String {
  let active_nodes: HashSet<&str> = stage.active_nodes.iter().map(String::as_str).collect();
  let active_edges: HashSet<&str> = stage.active_edges.iter().map(String::as_str).collect();
  let active_groups: HashSet<&str> = stage.active_groups.iter().map(String::as_str).collect();

  // 1. Apply deterministic pure-SVG opacity dimming to inactive elements on non-overview slides.
  let mut svg = if stage.is_overview {
    base_svg.to_owned()
  } else {
    rewrite_svg_dimming(
      base_svg,
      kind,
      &active_nodes,
      &active_edges,
      &active_groups,
      dim_opacity,
    )
  };

  // 2. Extend root <svg> height & viewBox cleanly for the stationary stage footer bar.
  let old_dims = format!(r#"width="{base_w}" height="{base_h}" viewBox="0 0 {base_w} {base_h}""#);
  let new_dims = format!(r#"width="{base_w}" height="{final_h}" viewBox="0 0 {base_w} {final_h}""#);
  svg = svg.replacen(&old_dims, &new_dims, 1);

  // 3. Build focus-ring overlay + stationary bottom stage footer bar (zero <foreignObject>).
  let overlay = build_stage_overlay(
    scene,
    stage,
    total_stages,
    base_w,
    base_h,
    theme,
    text_engine,
    mode,
  );

  if let Some(close_pos) = svg.rfind("</svg>") {
    svg.insert_str(close_pos, &overlay);
  } else {
    svg.push_str(&overlay);
  }
  svg
}

#[allow(clippy::too_many_arguments)]
fn build_stage_overlay(
  scene: &LintScene,
  stage: &ProgressiveStage,
  total_stages: usize,
  base_w: u32,
  base_h: u32,
  theme: &ResolvedTheme,
  text_engine: &mut TextEngine,
  mode: TextRenderMode,
) -> String {
  let mut out = String::with_capacity(2_048);
  let _ = writeln!(
    out,
    r#"  <g class="specdraw-progressive-overlay" data-stage-index="{}" data-stage-slug="{}">"#,
    stage.index,
    xml_escape(&stage.slug),
  );

  // Subtle focus accent rings on spotlighted nodes (non-overview slides only).
  if !stage.is_overview && !stage.focus_nodes.is_empty() {
    let focus_set: HashSet<&str> = stage.focus_nodes.iter().map(String::as_str).collect();
    for node in &scene.nodes {
      if node.is_container || !focus_set.contains(node.id.as_str()) {
        continue;
      }
      let r = node.rect.inflate(3.0);
      let _ = writeln!(
        out,
        r#"    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="10" fill="none" stroke="{}" stroke-width="2.0" stroke-opacity="0.78" pointer-events="none"/>"#,
        r.x, r.y, r.w, r.h, theme.accent
      );
    }
  }

  // Stationary bottom stage footer bar.
  let bar_y = f64::from(base_h);
  let bar_h = f64::from(PROGRESSIVE_FOOTER_HEIGHT);
  let pad_x = 24.0_f64;
  let _ = writeln!(
    out,
    r#"    <rect x="0" y="{bar_y:.1}" width="{base_w}" height="{bar_h:.1}" fill="{}"/>"#,
    theme.bg
  );
  let _ = writeln!(
    out,
    r#"    <line x1="{pad_x:.1}" y1="{y:.1}" x2="{x2:.1}" y2="{y:.1}" stroke="{}" stroke-width="1"/>"#,
    theme.border_subtle,
    y = bar_y + 1.0,
    x2 = (f64::from(base_w) - pad_x).max(pad_x + 1.0),
  );

  // Left step counter pill.
  let pill_label = if stage.is_overview {
    format!("OVERVIEW · {} / {}", stage.index, total_stages)
  } else {
    format!("STEP {} / {}", stage.index, total_stages)
  };
  let pill_style = TextStyle {
    font_size: 11.0,
    line_height: 14.0,
    weight: FontWeight::Bold,
    mono: false,
    parse_backticks: false,
  };
  let pill_shaped = text_engine.shape(&pill_label, pill_style, None);
  let pill_w = (f64::from(pill_shaped.max_line_width) + 18.0).max(74.0);
  let pill_h = 22.0;
  let pill_x = pad_x;
  let pill_y = bar_y + (bar_h - pill_h) * 0.5;
  let pill_ink = auto_contrast_ink(&theme.accent);
  let _ = writeln!(
    out,
    r#"    <rect x="{pill_x:.1}" y="{pill_y:.1}" width="{pill_w:.1}" height="{pill_h:.1}" rx="11" fill="{}"/>"#,
    theme.accent
  );
  let pill_text_y = pill_y + (pill_h - f64::from(pill_shaped.total_height)) * 0.5;
  out.push_str(&pill_shaped.render_svg_text(
    pill_x as f32,
    pill_text_y as f32,
    pill_w as f32,
    TextAlign::Center,
    pill_ink,
    mode,
  ));

  // Right progress indicator dots (capped cleanly when there are many stages).
  let dot_count = total_stages.min(16);
  let dot_r = 3.6_f64;
  let dot_step = 13.0_f64;
  let dots_total_w = if dot_count > 0 {
    (dot_count.saturating_sub(1) as f64) * dot_step + dot_r * 2.0
  } else {
    0.0
  };
  let dots_start_x = (f64::from(base_w) - pad_x - dots_total_w).max(pill_x + pill_w + 16.0);
  let dot_cy = bar_y + bar_h * 0.5;
  let active_dot = if total_stages <= 16 {
    stage.index.saturating_sub(1)
  } else {
    ((stage.index.saturating_sub(1)) * (dot_count.saturating_sub(1)))
      / total_stages.saturating_sub(1).max(1)
  };
  for d in 0..dot_count {
    let cx = dots_start_x + dot_r + (d as f64) * dot_step;
    let (fill, opacity, r) = if d == active_dot {
      (theme.accent.as_str(), 1.0_f64, dot_r + 0.8)
    } else if d < active_dot {
      (theme.accent.as_str(), 0.45_f64, dot_r)
    } else {
      (theme.border.as_str(), 0.85_f64, dot_r)
    };
    let _ = writeln!(
      out,
      r#"    <circle cx="{cx:.1}" cy="{dot_cy:.1}" r="{r:.1}" fill="{fill}" opacity="{opacity:.2}"/>"#
    );
  }

  // Middle stage title (+ optional subtitle), pixel-width truncated so it never collides with dots.
  let title_x = pill_x + pill_w + 14.0;
  let title_max_w = (dots_start_x - 16.0 - title_x).max(60.0);
  let combined_title = match stage
    .subtitle
    .as_deref()
    .map(clean_single_line)
    .filter(|s| !s.is_empty())
  {
    Some(sub) => format!("{} — {sub}", stage.title),
    None => stage.title.clone(),
  };
  let title_style = TextStyle {
    font_size: 12.5,
    line_height: 16.5,
    weight: FontWeight::Bold,
    mono: false,
    parse_backticks: false,
  };
  let fitted = fit_single_line_text(
    text_engine,
    &combined_title,
    title_style,
    title_max_w as f32,
  );
  let title_shaped = text_engine.shape(&fitted, title_style, None);
  let title_y = bar_y + (bar_h - f64::from(title_shaped.total_height)) * 0.5;
  out.push_str(&title_shaped.render_svg_text(
    title_x as f32,
    title_y as f32,
    title_max_w as f32,
    TextAlign::Left,
    &theme.ink,
    mode,
  ));

  out.push_str("  </g>\n");
  out
}

fn fit_single_line_text(
  text_engine: &mut TextEngine,
  raw: &str,
  style: TextStyle,
  max_w: f32,
) -> String {
  let clean = clean_single_line(raw);
  let (natural_w, _) = text_engine.measure_natural(&clean, style);
  if natural_w <= max_w {
    return clean;
  }
  let chars: Vec<char> = clean.chars().collect();
  let mut lo = 0usize;
  let mut hi = chars.len();
  while lo < hi {
    let mid = (lo + hi).div_ceil(2);
    let mut candidate: String = chars[..mid].iter().collect();
    candidate.push('…');
    let (w, _) = text_engine.measure_natural(&candidate, style);
    if w <= max_w {
      lo = mid;
    } else {
      hi = mid.saturating_sub(1);
    }
  }
  if lo == 0 {
    "…".to_owned()
  } else {
    let mut out: String = chars[..lo].iter().collect();
    out.push('…');
    out
  }
}

// ============================================================================
// Zero-Dependency Lossless SVG Opening-Tag Opacity Rewriter
// ============================================================================

#[derive(Debug, Clone, Copy)]
enum TagRewrite {
  Dim(f32),
  Hide,
}

/// Rewrites opening SVG tags of inactive entities with pure-SVG `opacity="..."`
/// (or `display="none"` on inactive flow pulses) without altering `<defs>`, `<style>`,
/// coordinates, or XML well-formedness.
fn rewrite_svg_dimming(
  svg: &str,
  kind: DiagramKind,
  active_nodes: &HashSet<&str>,
  active_edges: &HashSet<&str>,
  active_groups: &HashSet<&str>,
  dim_opacity: f32,
) -> String {
  let bytes = svg.as_bytes();
  let len = bytes.len();
  let mut out = String::with_capacity(len + 1024);
  let mut pos = 0usize;
  let mut skip_depth_defs = 0usize;
  let mut skip_depth_style = 0usize;

  while pos < len {
    let Some(rel_lt) = svg[pos..].find('<') else {
      out.push_str(&svg[pos..]);
      break;
    };
    let lt = pos + rel_lt;
    out.push_str(&svg[pos..lt]);

    // Preserve XML comments, processing instructions, CDATA, and DOCTYPE verbatim.
    if svg[lt..].starts_with("<!--") {
      let end = svg[lt + 4..]
        .find("-->")
        .map(|off| lt + 4 + off + 3)
        .unwrap_or(len);
      out.push_str(&svg[lt..end]);
      pos = end;
      continue;
    }
    if svg[lt..].starts_with("<![CDATA[") {
      let end = svg[lt + 9..]
        .find("]]>")
        .map(|off| lt + 9 + off + 3)
        .unwrap_or(len);
      out.push_str(&svg[lt..end]);
      pos = end;
      continue;
    }
    if svg[lt..].starts_with("<?") || svg[lt..].starts_with("<!") {
      let end = find_tag_end(svg, lt).unwrap_or(len);
      out.push_str(&svg[lt..end]);
      pos = end;
      continue;
    }

    let Some(tag_end) = find_tag_end(svg, lt) else {
      out.push_str(&svg[lt..]);
      break;
    };
    let tag_slice = &svg[lt..tag_end];
    let inner = &tag_slice[1..tag_slice.len().saturating_sub(1)];
    let trimmed = inner.trim();

    if let Some(closing) = trimmed.strip_prefix('/') {
      let name = closing.split_whitespace().next().unwrap_or("");
      if name == "defs" {
        skip_depth_defs = skip_depth_defs.saturating_sub(1);
      } else if name == "style" {
        skip_depth_style = skip_depth_style.saturating_sub(1);
      }
      out.push_str(tag_slice);
      pos = tag_end;
      continue;
    }

    let self_closing = trimmed.ends_with('/');
    let name = trimmed
      .trim_end_matches('/')
      .split(|c: char| c.is_ascii_whitespace() || c == '/')
      .next()
      .unwrap_or("");

    if name == "defs" && !self_closing {
      skip_depth_defs += 1;
      out.push_str(tag_slice);
      pos = tag_end;
      continue;
    }
    if name == "style" && !self_closing {
      skip_depth_style += 1;
      out.push_str(tag_slice);
      pos = tag_end;
      continue;
    }

    if skip_depth_defs > 0 || skip_depth_style > 0 {
      out.push_str(tag_slice);
      pos = tag_end;
      continue;
    }

    let rewrite = classify_tag_rewrite(
      tag_slice,
      kind,
      active_nodes,
      active_edges,
      active_groups,
      dim_opacity,
    );

    match rewrite {
      None => out.push_str(tag_slice),
      Some(TagRewrite::Hide) => out.push_str(&apply_display_none(tag_slice)),
      Some(TagRewrite::Dim(op)) => out.push_str(&apply_tag_opacity(tag_slice, op)),
    }

    pos = tag_end;
  }

  out
}

fn find_tag_end(s: &str, start: usize) -> Option<usize> {
  let bytes = s.as_bytes();
  let mut i = start + 1;
  let mut quote: Option<u8> = None;
  while i < bytes.len() {
    let b = bytes[i];
    match quote {
      Some(q) => {
        if b == q {
          quote = None;
        }
      }
      None => {
        if b == b'"' || b == b'\'' {
          quote = Some(b);
        } else if b == b'>' {
          return Some(i + 1);
        }
      }
    }
    i += 1;
  }
  None
}

fn extract_xml_attr(tag: &str, attr_name: &str) -> Option<String> {
  find_attr_span(tag, attr_name)
    .map(|(_, val_start, val_end)| unescape_xml(&tag[val_start..val_end]))
}

/// Finds `(attr_start, val_start, val_end)` for a standalone XML attribute inside an opening tag.
fn find_attr_span(tag: &str, attr_name: &str) -> Option<(usize, usize, usize)> {
  let bytes = tag.as_bytes();
  let name_bytes = attr_name.as_bytes();
  let len = bytes.len();
  let mut i = 1usize;

  // Skip tag name.
  while i < len && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/' {
    i += 1;
  }

  while i < len {
    while i < len && bytes[i].is_ascii_whitespace() {
      i += 1;
    }
    if i >= len || bytes[i] == b'>' || bytes[i] == b'/' {
      break;
    }
    let key_start = i;
    while i < len
      && !bytes[i].is_ascii_whitespace()
      && bytes[i] != b'='
      && bytes[i] != b'>'
      && bytes[i] != b'/'
    {
      i += 1;
    }
    let key_end = i;
    while i < len && bytes[i].is_ascii_whitespace() {
      i += 1;
    }
    if i >= len || bytes[i] != b'=' {
      continue;
    }
    i += 1; // '='
    while i < len && bytes[i].is_ascii_whitespace() {
      i += 1;
    }
    if i >= len || (bytes[i] != b'"' && bytes[i] != b'\'') {
      break;
    }
    let quote = bytes[i];
    i += 1;
    let val_start = i;
    while i < len && bytes[i] != quote {
      i += 1;
    }
    let val_end = i;
    if i < len {
      i += 1; // closing quote
    }

    if &bytes[key_start..key_end] == name_bytes {
      return Some((key_start, val_start, val_end));
    }
  }
  None
}

fn unescape_xml(raw: &str) -> String {
  if !raw.contains('&') {
    return raw.to_owned();
  }
  raw
    .replace("&quot;", "\"")
    .replace("&apos;", "'")
    .replace("&#39;", "'")
    .replace("&lt;", "<")
    .replace("&gt;", ">")
    .replace("&amp;", "&")
}

fn is_node_id_active(kind: DiagramKind, id: &str, active_nodes: &HashSet<&str>) -> bool {
  if active_nodes.contains(id) {
    return true;
  }
  if kind == DiagramKind::Sequence
    && let Some(base) = id.strip_suffix("_footer")
  {
    return active_nodes.contains(base);
  }
  false
}

fn classify_tag_rewrite(
  tag: &str,
  kind: DiagramKind,
  active_nodes: &HashSet<&str>,
  active_edges: &HashSet<&str>,
  active_groups: &HashSet<&str>,
  dim_opacity: f32,
) -> Option<TagRewrite> {
  if let Some(pulse_key) = extract_xml_attr(tag, "data-edge-pulse") {
    return (!active_edges.contains(pulse_key.as_str())).then_some(TagRewrite::Hide);
  }
  if let Some(node_id) = extract_xml_attr(tag, "data-node") {
    return (!is_node_id_active(kind, &node_id, active_nodes))
      .then_some(TagRewrite::Dim(dim_opacity));
  }
  if let Some(group_id) = extract_xml_attr(tag, "data-group") {
    // Keep inactive swimlane/group frames softly legible slightly above node dim.
    let group_dim = (dim_opacity * 1.45).min(0.45);
    return (!active_groups.contains(group_id.as_str())).then_some(TagRewrite::Dim(group_dim));
  }
  if let Some(edge_key) = extract_xml_attr(tag, "data-edge-label")
    .or_else(|| extract_xml_attr(tag, "data-edge-halo"))
    .or_else(|| extract_xml_attr(tag, "data-edge"))
  {
    return (!active_edges.contains(edge_key.as_str())).then_some(TagRewrite::Dim(dim_opacity));
  }
  if let Some(branch_to) = extract_xml_attr(tag, "data-branch-to") {
    return (!active_nodes.contains(branch_to.as_str())).then_some(TagRewrite::Dim(dim_opacity));
  }
  if let Some(pid) = extract_xml_attr(tag, "data-seq-lifeline")
    .or_else(|| extract_xml_attr(tag, "data-seq-activation"))
  {
    return (!active_nodes.contains(pid.as_str())).then_some(TagRewrite::Dim(dim_opacity));
  }
  None
}

fn apply_tag_opacity(tag: &str, opacity: f32) -> String {
  let op_str = format!("{:.2}", opacity.clamp(0.05, 1.0));
  if let Some((_, val_start, val_end)) = find_attr_span(tag, "opacity") {
    let existing = tag[val_start..val_end].trim().parse::<f32>().unwrap_or(1.0);
    let combined = (existing * opacity).clamp(0.05, 1.0);
    let mut out = String::with_capacity(tag.len() + 8);
    out.push_str(&tag[..val_start]);
    let _ = write!(out, "{combined:.2}");
    out.push_str(&tag[val_end..]);
    return out;
  }
  insert_attr_before_close(tag, &format!(r#" opacity="{op_str}""#))
}

fn apply_display_none(tag: &str) -> String {
  if find_attr_span(tag, "display").is_some() {
    return tag.to_owned();
  }
  insert_attr_before_close(tag, r#" display="none""#)
}

fn insert_attr_before_close(tag: &str, attr: &str) -> String {
  let insert_at = if tag.ends_with("/>") {
    tag.len().saturating_sub(2)
  } else if tag.ends_with('>') {
    tag.len().saturating_sub(1)
  } else {
    tag.len()
  };
  let mut out = String::with_capacity(tag.len() + attr.len());
  out.push_str(&tag[..insert_at]);
  out.push_str(attr);
  out.push_str(&tag[insert_at..]);
  out
}

/// Deduplicates IDs while preserving first-seen order (used by tests and callers).
#[allow(dead_code)]
fn dedup_preserve_order(items: Vec<String>) -> Vec<String> {
  let mut seen: BTreeSet<String> = BTreeSet::new();
  let mut out = Vec::with_capacity(items.len());
  for item in items {
    if seen.insert(item.clone()) {
      out.push(item);
    }
  }
  out
}

#[cfg(all(test, feature = "bundled-fonts"))]
#[allow(clippy::expect_used)]
mod tests {
  use super::*;
  use crate::ir::ThemePreset;

  #[test]
  fn step_numbered_arch_derives_cumulative_stages_and_preserves_zero_foreign_object() {
    let doc = Document::from_yaml(include_str!("../../../fixtures/arch-engine.specdraw.yaml"))
      .expect("parse arch-engine");
    let mut engine = Engine::bundled();
    let prog = engine
      .render_progressive_with_target(&doc, &ProgressiveOptions::default(), RenderTarget::Dual)
      .expect("render progressive");

    assert!(prog.report.ok);
    assert!(
      prog.frames.len() >= 4,
      "expected overview + numbered steps + supporting paths, got {}",
      prog.frames.len()
    );
    assert!(prog.frames[0].stage.is_overview);
    assert!(prog.frames[1].stage.title.starts_with("Step 1"));

    // All frames share identical stationary dimensions and zero <foreignObject>.
    for frame in &prog.frames {
      assert_eq!(frame.width, prog.width);
      assert_eq!(frame.height, prog.height);
      assert!(!frame.svg.contains("<foreignObject"));
      assert!(!frame.svg_usvg.contains("<foreignObject"));
      assert!(frame.svg.contains("specdraw-progressive-overlay"));
    }

    // Slide 2 (Step 1) must dim inactive nodes (e.g. `exporters`) while keeping `ai_skill` crisp.
    let step1_svg = &prog.frames[1].svg;
    assert!(
      step1_svg.contains(r#"<g data-node="ai_skill">"#),
      "active node ai_skill must remain at full contrast"
    );
    assert!(
      step1_svg.contains(r#"<g data-node="exporters" opacity="0.20">"#),
      "inactive node exporters must be dimmed"
    );
    // Cumulative progression: later step keeps earlier active nodes lit.
    let step2_nodes: HashSet<&str> = prog.frames[2]
      .stage
      .active_nodes
      .iter()
      .map(String::as_str)
      .collect();
    for n in &prog.frames[1].stage.active_nodes {
      assert!(
        step2_nodes.contains(n.as_str()),
        "cumulative step 2 must retain step 1 node '{n}'"
      );
    }
  }

  #[test]
  fn layered_arch_with_hot_path_derives_layer_and_hot_path_stages_across_all_five_themes() {
    let mut doc = Document::from_yaml(include_str!(
      "../../../fixtures/arch-cloud-ai-icons.specdraw.yaml"
    ))
    .expect("parse arch-cloud-ai-icons");
    let mut engine = Engine::bundled();

    for preset in ThemePreset::ALL {
      doc.theme.preset = preset;
      let prog = engine
        .render_progressive_with_target(
          &doc,
          &ProgressiveOptions::default(),
          RenderTarget::BrowserOnly,
        )
        .expect("render themed progressive");
      assert!(prog.report.ok);
      assert!(
        prog.frames.len() >= 5,
        "expected overview + 3 layers + primary hot-path, got {}",
        prog.frames.len()
      );
      assert!(
        prog
          .frames
          .iter()
          .any(|f| f.stage.slug == "primary-hot-path"),
        "must include dedicated primary-hot-path stage"
      );
      for frame in &prog.frames {
        assert!(!frame.svg.contains("<foreignObject"));
        assert!(frame.svg.contains("specdraw-progressive-overlay"));
      }
    }
  }

  #[test]
  fn explicit_stages_spec_parses_yaml_and_json_and_rejects_unknown_ids() {
    let yaml = r#"
stages:
  - title: "客户端入口"
    subtitle: "CLI 与 Web Console 接入"
    nodes: ["web_ui", "cli_app", "cf_edge"]
  - title: "核心推理链路"
    groups: ["compute"]
    cumulative: true
"#;
    let parsed = parse_stages_spec(yaml).expect("parse stages yaml");
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].title, "客户端入口");
    assert_eq!(parsed[1].cumulative, Some(true));

    let json = r#"[{"title":"Edge","nodes":["web_ui","cf_edge"]}]"#;
    let parsed_json = parse_stages_spec(json).expect("parse stages json");
    assert_eq!(parsed_json.len(), 1);

    let doc = Document::from_yaml(include_str!(
      "../../../fixtures/arch-cloud-ai-icons.specdraw.yaml"
    ))
    .expect("parse arch");
    let mut engine = Engine::bundled();

    // Valid custom CJK stages render cleanly.
    let opts = ProgressiveOptions::new().with_stages(parsed);
    let prog = engine
      .render_progressive_with_target(&doc, &opts, RenderTarget::BrowserOnly)
      .expect("render custom stages");
    assert_eq!(prog.frames.len(), 3); // overview + 2 custom stages
    assert!(prog.frames[1].svg.contains("客户端入口"));
    assert!(prog.frames[1].svg.contains("Noto Sans SC"));

    // Reverse check: unknown node ID must fail with explicit error.
    let bad_opts = ProgressiveOptions::new().with_stages(vec![
      ProgressiveStageSpec::new("Bad").with_nodes(["ghost_node"]),
    ]);
    let err = engine
      .render_progressive_with_target(&doc, &bad_opts, RenderTarget::BrowserOnly)
      .expect_err("unknown node must return Err");
    assert!(err.to_string().contains("ghost_node"));

    // Reverse check: unknown group ID must fail.
    let bad_grp = ProgressiveOptions::new().with_stages(vec![
      ProgressiveStageSpec::new("BadGrp").with_groups(["no_layer"]),
    ]);
    assert!(
      engine
        .render_progressive_with_target(&doc, &bad_grp, RenderTarget::BrowserOnly)
        .is_err()
    );
  }

  #[cfg(feature = "export-pptx")]
  #[test]
  fn multi_slide_progressive_pptx_is_valid_ooxml_across_all_nine_diagram_kinds() {
    use std::io::Read;

    use flate2::read::DeflateDecoder;
    use roxmltree::Document as XmlDocument;

    let fixtures: [(&str, &str); 9] = [
      (
        "arch",
        include_str!("../../../fixtures/arch-engine.specdraw.yaml"),
      ),
      (
        "c4",
        include_str!("../../../fixtures/c4-ecommerce-containers.specdraw.yaml"),
      ),
      (
        "flowchart",
        include_str!("../../../fixtures/flowchart-ecommerce.specdraw.yaml"),
      ),
      (
        "sequence",
        include_str!("../../../fixtures/sequence-self-heal.specdraw.yaml"),
      ),
      (
        "mindmap",
        include_str!("../../../fixtures/mindmap-roadmap.specdraw.yaml"),
      ),
      (
        "class",
        include_str!("../../../fixtures/class-order-domain.specdraw.yaml"),
      ),
      (
        "er",
        include_str!("../../../fixtures/er-saas-billing.specdraw.yaml"),
      ),
      (
        "state",
        include_str!("../../../fixtures/state-order-lifecycle.specdraw.yaml"),
      ),
      (
        "gantt",
        include_str!("../../../fixtures/gantt-release-roadmap.specdraw.yaml"),
      ),
    ];

    let mut engine = Engine::bundled();
    for (name, yaml) in fixtures {
      let doc = Document::from_yaml(yaml).expect("parse fixture");
      let prog = engine
        .render_progressive_with_target(
          &doc,
          &ProgressiveOptions::default(),
          RenderTarget::BrowserOnly,
        )
        .expect("render progressive");
      assert!(
        prog.frames.len() >= 2,
        "{name}: expected at least 2 progressive slides, got {}",
        prog.frames.len()
      );

      // Every frame SVG must parse cleanly as strict XML (catches duplicate opacity attrs).
      for frame in &prog.frames {
        XmlDocument::parse(&frame.svg)
          .unwrap_or_else(|e| panic!("{name} step {}: malformed SVG XML: {e}", frame.stage.index));
      }

      let pptx = engine
        .export_progressive_pptx(&prog)
        .expect("export progressive pptx");
      assert!(pptx.starts_with(b"PK\x03\x04"));

      // Deterministic byte-for-byte reproducibility.
      let pptx2 = engine
        .export_progressive_pptx(&prog)
        .expect("export progressive pptx 2");
      assert_eq!(
        pptx, pptx2,
        "{name}: progressive PPTX must be deterministic"
      );

      // Parse PKZIP entries and validate OOXML multi-slide manifest.
      let entries = unzip_xml(&pptx);
      let n = prog.frames.len();
      let app_xml = entries.get("docProps/app.xml").expect("app.xml");
      assert!(
        app_xml.contains(&format!("<Slides>{n}</Slides>")),
        "{name}: app.xml must declare <Slides>{n}</Slides>"
      );
      let pres_xml = entries
        .get("ppt/presentation.xml")
        .expect("presentation.xml");
      let rels_xml = entries
        .get("ppt/_rels/presentation.xml.rels")
        .expect("presentation.xml.rels");
      let ct_xml = entries
        .get("[Content_Types].xml")
        .expect("[Content_Types].xml");

      let mut saw_alpha_dim = false;
      for k in 1..=n {
        let slide_part = format!("ppt/slides/slide{k}.xml");
        let rel_part = format!("ppt/slides/_rels/slide{k}.xml.rels");
        let slide_xml = entries
          .get(&slide_part)
          .unwrap_or_else(|| panic!("{name}: missing {slide_part}"));
        assert!(
          entries.contains_key(&rel_part),
          "{name}: missing {rel_part}"
        );
        assert!(
          ct_xml.contains(&format!("/ppt/slides/slide{k}.xml")),
          "{name}: [Content_Types].xml missing slide{k}.xml"
        );
        assert!(
          pres_xml.contains(&format!("r:id=\"rId{}\"", k + 1)),
          "{name}: presentation.xml missing rId{}",
          k + 1
        );
        assert!(
          rels_xml.contains(&format!("Target=\"slides/slide{k}.xml\"")),
          "{name}: presentation.xml.rels missing slide{k}.xml"
        );
        XmlDocument::parse(slide_xml)
          .unwrap_or_else(|e| panic!("{name}: malformed XML in {slide_part}: {e}"));
        if k > 1 && slide_xml.contains("<a:alpha val=\"") {
          saw_alpha_dim = true;
        }
      }
      assert!(
        saw_alpha_dim,
        "{name}: dimmed slides (2..={n}) must emit DrawingML <a:alpha> dimming"
      );

      fn unzip_xml(bytes: &[u8]) -> HashMap<String, String> {
        let eocd = bytes
          .windows(4)
          .rposition(|w| w == 0x0605_4b50u32.to_le_bytes())
          .expect("eocd");
        let count = u16::from_le_bytes([bytes[eocd + 10], bytes[eocd + 11]]) as usize;
        let mut pos = u32::from_le_bytes([
          bytes[eocd + 16],
          bytes[eocd + 17],
          bytes[eocd + 18],
          bytes[eocd + 19],
        ]) as usize;
        let mut out = HashMap::new();
        for _ in 0..count {
          let comp_size = u32::from_le_bytes([
            bytes[pos + 20],
            bytes[pos + 21],
            bytes[pos + 22],
            bytes[pos + 23],
          ]) as usize;
          let name_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
          let extra_len = u16::from_le_bytes([bytes[pos + 30], bytes[pos + 31]]) as usize;
          let comment_len = u16::from_le_bytes([bytes[pos + 32], bytes[pos + 33]]) as usize;
          let local_off = u32::from_le_bytes([
            bytes[pos + 42],
            bytes[pos + 43],
            bytes[pos + 44],
            bytes[pos + 45],
          ]) as usize;
          let name =
            String::from_utf8(bytes[pos + 46..pos + 46 + name_len].to_vec()).expect("utf8");
          let l_name = u16::from_le_bytes([bytes[local_off + 26], bytes[local_off + 27]]) as usize;
          let l_extra = u16::from_le_bytes([bytes[local_off + 28], bytes[local_off + 29]]) as usize;
          let start = local_off + 30 + l_name + l_extra;
          let mut dec = DeflateDecoder::new(&bytes[start..start + comp_size]);
          let mut buf = String::new();
          dec.read_to_string(&mut buf).expect("inflate");
          out.insert(name, buf);
          pos += 46 + name_len + extra_len + comment_len;
        }
        out
      }
    }
  }
}
