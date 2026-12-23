//! Pure, UI-independent Studio workspace state, outline builder, file I/O,
//! external reload reconciliation, and entity geometry lookup.
//!
//! Keeping all document/layout/override state in a pure Rust module makes every
//! workflow deterministically unit-testable without requiring a live WebView.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use diagram_core::diagnostics::{Diagnostic, DiagnosticCode, ValidationReport};
use diagram_core::geometry::{Point, Rect};
use diagram_core::ir::{
  Diagram, DiagramKind, Document, FlowEdge, MindmapNode, Overrides, SeqEvent, ThemePreset,
  deterministic_edge_key,
};
use diagram_core::render::{Engine, RenderedDiagram};

const SAMPLE_ARCH_YAML: &str = include_str!("../../../fixtures/arch-engine.darch.yaml");
const SAMPLE_MINDMAP_YAML: &str = include_str!("../../../fixtures/mindmap-roadmap.darch.yaml");
const SAMPLE_SEQUENCE_YAML: &str = include_str!("../../../fixtures/sequence-self-heal.darch.yaml");
const SAMPLE_FLOWCHART_YAML: &str =
  include_str!("../../../fixtures/flowchart-ecommerce.darch.yaml");

/// Built-in golden fixture samples bundled into Desktop Studio for instant exploration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuiltInSample {
  Arch,
  Mindmap,
  Sequence,
  Flowchart,
}

impl BuiltInSample {
  /// All 4 built-in v0.1 diagram samples in canonical order.
  pub const ALL: [Self; 4] = [Self::Arch, Self::Mindmap, Self::Sequence, Self::Flowchart];

  #[must_use]
  pub const fn id(self) -> &'static str {
    match self {
      Self::Arch => "arch",
      Self::Mindmap => "mindmap",
      Self::Sequence => "sequence",
      Self::Flowchart => "flowchart",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Arch => "Architecture",
      Self::Mindmap => "Mindmap",
      Self::Sequence => "Sequence",
      Self::Flowchart => "Flowchart",
    }
  }

  #[must_use]
  pub const fn source(self) -> &'static str {
    match self {
      Self::Arch => SAMPLE_ARCH_YAML,
      Self::Mindmap => SAMPLE_MINDMAP_YAML,
      Self::Sequence => SAMPLE_SEQUENCE_YAML,
      Self::Flowchart => SAMPLE_FLOWCHART_YAML,
    }
  }

  #[must_use]
  pub fn from_id(id: &str) -> Option<Self> {
    match id {
      "arch" => Some(Self::Arch),
      "mindmap" => Some(Self::Mindmap),
      "sequence" => Some(Self::Sequence),
      "flowchart" => Some(Self::Flowchart),
      _ => None,
    }
  }
}

/// Serialization format preserved when saving a workspace file back to disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFormat {
  Yaml,
  Json,
}

impl SourceFormat {
  /// Infers format from file extension first, falling back to content sniffing.
  #[must_use]
  pub fn detect(path: Option<&Path>, raw: &str) -> Self {
    if let Some(ext) = path.and_then(|p| p.extension()).and_then(|e| e.to_str()) {
      if ext.eq_ignore_ascii_case("json") {
        return Self::Json;
      }
      if ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml") {
        return Self::Yaml;
      }
    }
    if raw.trim_start().starts_with('{') {
      Self::Json
    } else {
      Self::Yaml
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Yaml => "YAML",
      Self::Json => "JSON",
    }
  }
}

/// Semantic entity category in the diagram outline & canvas selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntityKind {
  Node,
  Edge,
  Group,
  Layer,
  Label,
}

impl EntityKind {
  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Node => "Node",
      Self::Edge => "Edge",
      Self::Group => "Group",
      Self::Layer => "Layer",
      Self::Label => "Label",
    }
  }
}

/// Currently focused/selected semantic entity in Desktop Studio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntitySelection {
  pub id: String,
  pub kind: EntityKind,
}

/// Hierarchical outline tree item built directly from a [`Document`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineEntry {
  pub id: String,
  pub label: String,
  pub detail: Option<String>,
  pub kind: EntityKind,
  pub children: Vec<OutlineEntry>,
}

/// Result of attempting to hot-reload the active file from disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReloadOutcome {
  /// No file path is attached to the current workspace.
  NoFileAttached,
  /// Disk contents match our own last save hash (suppressed self-write).
  SkippedSelfWrite,
  /// Successfully parsed and re-rendered the updated file.
  Reloaded {
    preserved_overrides: bool,
    orphan_warnings: usize,
  },
  /// File could not be read or parsed; last valid rendered SVG is preserved.
  Error(String),
}

/// Lightweight notification severity mapped to `dioxus-shadcn` `SonnerVariant`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeLevel {
  Info,
  Success,
  Warning,
  Error,
}

/// Pending toast notification queued by Studio actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StudioNotice {
  pub id: u64,
  pub title: String,
  pub description: String,
  pub level: NoticeLevel,
}

/// Deterministic 64-bit FNV-1a hash used for self-write suppression.
#[must_use]
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
  let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
  for &b in bytes {
    hash ^= u64::from(b);
    hash = hash.wrapping_mul(0x0100_0000_01b3);
  }
  hash
}

/// Core workspace state owned by Desktop Studio.
pub struct StudioWorkspace {
  engine: Engine,
  pub doc: Document,
  pub rendered: RenderedDiagram,
  pub raw_source: String,
  pub file_path: Option<PathBuf>,
  pub format: SourceFormat,
  pub active_sample: Option<BuiltInSample>,
  pub dirty: bool,
  pub parse_error: Option<String>,
  pub last_saved_hash: Option<u64>,
  pub selected: Option<EntitySelection>,
  pub outline: Vec<OutlineEntry>,
  pub reload_count: usize,
}

impl StudioWorkspace {
  /// Opens one of the 4 built-in golden fixture samples.
  pub fn from_sample(sample: BuiltInSample) -> Result<Self, String> {
    let mut ws = Self::from_source_str(sample.source(), None)?;
    ws.active_sample = Some(sample);
    Ok(ws)
  }

  /// Opens a `.darch.yaml` or `.darch.json` file from disk.
  pub fn from_file(path: impl AsRef<Path>) -> Result<Self, String> {
    let path_ref = path.as_ref();
    let raw = fs::read_to_string(path_ref)
      .map_err(|e| format!("failed to read {}: {e}", path_ref.display()))?;
    let mut ws = Self::from_source_str(&raw, Some(path_ref.to_path_buf()))?;
    ws.last_saved_hash = Some(fnv1a_64(raw.as_bytes()));
    Ok(ws)
  }

  /// Parses and renders an in-memory YAML/JSON IR string.
  pub fn from_source_str(raw: &str, file_path: Option<PathBuf>) -> Result<Self, String> {
    let doc = Document::parse(raw).map_err(|e| e.to_string())?;
    let mut engine = Engine::bundled();
    let rendered = engine.render(&doc).map_err(|e| e.to_string())?;
    let format = SourceFormat::detect(file_path.as_deref(), raw);
    let outline = build_outline(&doc);

    Ok(Self {
      engine,
      doc,
      rendered,
      raw_source: raw.to_owned(),
      file_path,
      format,
      active_sample: None,
      dirty: false,
      parse_error: None,
      last_saved_hash: None,
      selected: None,
      outline,
      reload_count: 0,
    })
  }

  /// Switches the workspace to a built-in sample, reusing the cached `Engine` & fonts.
  pub fn load_sample(&mut self, sample: BuiltInSample) -> Result<(), String> {
    self.load_raw_source(sample.source(), None, Some(sample))
  }

  /// Opens a new file from disk while reusing the cached `Engine` & fonts.
  pub fn open_file(&mut self, path: impl AsRef<Path>) -> Result<(), String> {
    let path_ref = path.as_ref();
    let raw = fs::read_to_string(path_ref)
      .map_err(|e| format!("failed to read {}: {e}", path_ref.display()))?;
    self.load_raw_source(&raw, Some(path_ref.to_path_buf()), None)?;
    self.last_saved_hash = Some(fnv1a_64(raw.as_bytes()));
    Ok(())
  }

  fn load_raw_source(
    &mut self,
    raw: &str,
    file_path: Option<PathBuf>,
    sample: Option<BuiltInSample>,
  ) -> Result<(), String> {
    let doc = Document::parse(raw).map_err(|e| e.to_string())?;
    let rendered = self.engine.render(&doc).map_err(|e| e.to_string())?;
    self.format = SourceFormat::detect(file_path.as_deref(), raw);
    self.outline = build_outline(&doc);
    self.doc = doc;
    self.rendered = rendered;
    self.raw_source = raw.to_owned();
    self.file_path = file_path;
    self.active_sample = sample;
    self.dirty = false;
    self.parse_error = None;
    self.selected = None;
    Ok(())
  }

  /// Re-renders `self.doc`, updates `self.raw_source`, and rebuilds the outline tree.
  pub fn rerender_from_doc(&mut self, mark_dirty: bool) -> Result<(), String> {
    let rendered = self.engine.render(&self.doc).map_err(|e| e.to_string())?;
    let serialized = serialize_doc(&self.doc, self.format)?;
    self.rendered = rendered;
    self.raw_source = serialized;
    self.outline = build_outline(&self.doc);
    self.parse_error = None;
    if mark_dirty {
      self.dirty = true;
    }
    Ok(())
  }

  /// Applies an updated raw source buffer (for live external reload or source edits).
  ///
  /// When parsing fails, preserves the previous valid `doc` and `rendered` SVG
  /// while recording a structured `parse_error` banner so the UI never crashes
  /// or flashes blank while an AI agent or human is mid-edit.
  pub fn apply_external_source(&mut self, raw: &str) -> ReloadOutcome {
    let incoming_hash = fnv1a_64(raw.as_bytes());
    if self.last_saved_hash == Some(incoming_hash) {
      return ReloadOutcome::SkippedSelfWrite;
    }

    match Document::parse(raw) {
      Ok(mut incoming) => {
        // Preserve valid human `overrides` when an external tool (e.g. AI Agent)
        // rewrites semantic `diagram` without carrying over the `overrides` section.
        let mut preserved_overrides = false;
        if incoming.overrides.is_empty() && !self.doc.overrides.is_empty() {
          incoming.overrides = self.doc.overrides.clone();
          preserved_overrides = true;
        }

        match self.engine.render(&incoming) {
          Ok(rendered) => {
            let orphan_warnings = rendered
              .report
              .diagnostics
              .iter()
              .filter(|d| d.code == DiagnosticCode::OrphanOverride)
              .count();
            self.outline = build_outline(&incoming);
            self.doc = incoming;
            self.rendered = rendered;
            self.raw_source = if preserved_overrides {
              serialize_doc(&self.doc, self.format).unwrap_or_else(|_| raw.to_owned())
            } else {
              raw.to_owned()
            };
            self.parse_error = None;
            self.dirty = preserved_overrides;
            self.last_saved_hash = Some(incoming_hash);
            self.reload_count += 1;
            ReloadOutcome::Reloaded {
              preserved_overrides,
              orphan_warnings,
            }
          }
          Err(err) => {
            let msg = err.to_string();
            self.parse_error = Some(msg.clone());
            ReloadOutcome::Error(msg)
          }
        }
      }
      Err(err) => {
        let msg = err.to_string();
        self.parse_error = Some(msg.clone());
        ReloadOutcome::Error(msg)
      }
    }
  }

  /// Reads the attached file from disk and reconciles it into the workspace.
  pub fn reload_from_disk(&mut self) -> ReloadOutcome {
    let Some(path) = self.file_path.clone() else {
      return ReloadOutcome::NoFileAttached;
    };
    match fs::read_to_string(&path) {
      Ok(raw) => self.apply_external_source(&raw),
      Err(err) => {
        let msg = format!("failed to read {}: {err}", path.display());
        self.parse_error = Some(msg.clone());
        ReloadOutcome::Error(msg)
      }
    }
  }

  /// Atomically persists the current `Document` back to `self.file_path`.
  pub fn save_to_disk(&mut self) -> Result<PathBuf, String> {
    let path = self
      .file_path
      .clone()
      .ok_or_else(|| "no file path attached to current workspace".to_owned())?;
    self.save_as(&path)?;
    Ok(path)
  }

  /// Atomically persists the current `Document` to `path` (temp file + rename).
  pub fn save_as(&mut self, path: impl AsRef<Path>) -> Result<(), String> {
    let path = path.as_ref();
    let format = SourceFormat::detect(Some(path), &self.raw_source);
    let content = serialize_doc(&self.doc, format)?;

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
      .file_name()
      .and_then(|n| n.to_str())
      .unwrap_or("diagram.darch.yaml");
    let tmp_path = parent.join(format!(".{file_name}.darch-tmp"));

    fs::write(&tmp_path, content.as_bytes())
      .map_err(|e| format!("failed to write temp file {}: {e}", tmp_path.display()))?;
    fs::rename(&tmp_path, path)
      .map_err(|e| format!("failed to atomically replace {}: {e}", path.display()))?;

    self.format = format;
    self.raw_source = content;
    self.last_saved_hash = Some(fnv1a_64(self.raw_source.as_bytes()));
    self.file_path = Some(path.to_path_buf());
    self.active_sample = None;
    self.dirty = false;
    Ok(())
  }

  /// Updates the document theme preset (`editorial-light` / `editorial-dark`) and re-renders.
  pub fn set_theme_preset(&mut self, preset: ThemePreset) -> Result<(), String> {
    if self.doc.theme.preset == preset {
      return Ok(());
    }
    self.doc.theme.preset = preset;
    self.rerender_from_doc(true)
  }

  /// Removes stale `overrides` entries and re-renders.
  pub fn prune_orphan_overrides(&mut self) -> Result<Vec<String>, String> {
    let removed = self.doc.prune_orphan_overrides();
    if !removed.is_empty() {
      self.rerender_from_doc(true)?;
    }
    Ok(removed)
  }

  /// Clears all visual overrides and re-renders.
  pub fn reset_all_overrides(&mut self) -> Result<bool, String> {
    if self.doc.overrides.is_empty() {
      return Ok(false);
    }
    self.doc.overrides = Overrides::default();
    self.rerender_from_doc(true)?;
    Ok(true)
  }

  /// Returns a combined validation report, prepending `IR_SYNTAX_ERROR` when a
  /// live parse error is currently active.
  #[must_use]
  pub fn effective_report(&self) -> ValidationReport {
    let mut report = self.rendered.report.clone();
    if let Some(err) = &self.parse_error {
      let mut diags = Vec::with_capacity(report.diagnostics.len() + 1);
      diags.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        err.clone(),
        "Fix the YAML/JSON syntax error in the source file and save to trigger hot-reload.",
      ));
      diags.extend(report.diagnostics);
      report = ValidationReport::from_parts(diags, report.metrics);
    }
    report
  }

  /// Looks up the laid-out SVG bounding box for any node, group, edge, or label ID.
  #[must_use]
  pub fn entity_bounds(&self, target_id: &str) -> Option<Rect> {
    let scene = &self.rendered.scene;
    if let Some(node) = scene.nodes.iter().find(|n| n.id == target_id) {
      return Some(node.rect);
    }
    if let Some(group) = scene.groups.iter().find(|g| g.id == target_id) {
      return Some(group.rect);
    }
    if let Some(label) = scene.labels.iter().find(|l| l.target_id == target_id) {
      return Some(label.rect);
    }
    if let Some(edge) = scene.edges.iter().find(|e| e.key == target_id) {
      return polyline_bounds(&edge.points);
    }
    // Arch layer sidebar fallback (`__sidebar:<layer_id>`).
    let sidebar_key = format!("__sidebar:{target_id}");
    if let Some(node) = scene.nodes.iter().find(|n| n.id == sidebar_key) {
      return Some(node.rect);
    }
    None
  }

  /// Returns a concise display title for the window header & status bar.
  #[must_use]
  pub fn display_name(&self) -> String {
    if let Some(path) = &self.file_path {
      return path
        .file_name()
        .and_then(|n| n.to_str())
        .map_or_else(|| path.display().to_string(), str::to_owned);
    }
    if let Some(sample) = self.active_sample {
      return format!("{}.darch.yaml (sample)", sample.id());
    }
    format!("{}.darch.yaml", self.doc.meta.slug)
  }

  /// Returns a mutable reference to the reusable rendering engine.
  pub fn engine_mut(&mut self) -> &mut Engine {
    &mut self.engine
  }

  /// Returns an immutable reference to the reusable rendering engine.
  #[must_use]
  pub fn engine(&self) -> &Engine {
    &self.engine
  }
}

fn serialize_doc(doc: &Document, format: SourceFormat) -> Result<String, String> {
  match format {
    SourceFormat::Yaml => doc.to_yaml().map_err(|e| e.to_string()),
    SourceFormat::Json => doc.to_json_pretty().map_err(|e| e.to_string()),
  }
}

fn polyline_bounds(points: &[Point]) -> Option<Rect> {
  let first = points.first()?;
  let mut min_x = first.x;
  let mut max_x = first.x;
  let mut min_y = first.y;
  let mut max_y = first.y;
  for p in points.iter().skip(1) {
    min_x = min_x.min(p.x);
    max_x = max_x.max(p.x);
    min_y = min_y.min(p.y);
    max_y = max_y.max(p.y);
  }
  let w = (max_x - min_x).max(24.0);
  let h = (max_y - min_y).max(24.0);
  Some(Rect::new(min_x, min_y, w, h))
}

/// Builds a hierarchical outline tree for any of the 4 v0.1 diagram kinds.
#[must_use]
pub fn build_outline(doc: &Document) -> Vec<OutlineEntry> {
  match &doc.diagram {
    Diagram::Arch(arch) => {
      let mut roots = Vec::with_capacity(arch.layers.len() + 1);
      for layer in &arch.layers {
        let children = layer
          .nodes
          .iter()
          .map(|n| OutlineEntry {
            id: n.id.clone(),
            label: n.title.replace('\n', " "),
            detail: Some(n.id.clone()),
            kind: EntityKind::Node,
            children: Vec::new(),
          })
          .collect();
        roots.push(OutlineEntry {
          id: layer.id.clone(),
          label: layer.name.replace('\n', " "),
          detail: Some(format!("{} nodes", layer.nodes.len())),
          kind: EntityKind::Layer,
          children,
        });
      }
      if !arch.edges.is_empty() {
        let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
        let edge_items = arch
          .edges
          .iter()
          .map(|e| {
            let count = pair_counts
              .entry((e.from.as_str(), e.to.as_str()))
              .or_insert(0);
            let occ = *count;
            *count += 1;
            let key = deterministic_edge_key(e.id.as_deref(), &e.from, &e.to, occ);
            OutlineEntry {
              id: key.clone(),
              label: e
                .label
                .clone()
                .unwrap_or_else(|| format!("{} → {}", e.from, e.to)),
              detail: Some(key),
              kind: EntityKind::Edge,
              children: Vec::new(),
            }
          })
          .collect();
        roots.push(OutlineEntry {
          id: "__edges".to_owned(),
          label: format!("Edges ({})", arch.edges.len()),
          detail: None,
          kind: EntityKind::Group,
          children: edge_items,
        });
      }
      roots
    }
    Diagram::Mindmap(mm) => {
      let mut roots = vec![build_mindmap_outline(&mm.root)];
      if !mm.relations.is_empty() {
        let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
        let rel_items = mm
          .relations
          .iter()
          .map(|r| {
            let count = pair_counts
              .entry((r.from.as_str(), r.to.as_str()))
              .or_insert(0);
            let occ = *count;
            *count += 1;
            let key = deterministic_edge_key(r.id.as_deref(), &r.from, &r.to, occ);
            OutlineEntry {
              id: key.clone(),
              label: r
                .label
                .clone()
                .unwrap_or_else(|| format!("{} ⇢ {}", r.from, r.to)),
              detail: Some(key),
              kind: EntityKind::Edge,
              children: Vec::new(),
            }
          })
          .collect();
        roots.push(OutlineEntry {
          id: "__relations".to_owned(),
          label: format!("Relations ({})", mm.relations.len()),
          detail: None,
          kind: EntityKind::Group,
          children: rel_items,
        });
      }
      roots
    }
    Diagram::Sequence(seq) => {
      let participants = seq
        .participants
        .iter()
        .map(|p| OutlineEntry {
          id: p.id.clone(),
          label: p.label.replace('\n', " "),
          detail: Some(p.id.clone()),
          kind: EntityKind::Node,
          children: Vec::new(),
        })
        .collect();
      let mut msg_items = Vec::new();
      let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
      collect_seq_messages(&seq.events, &mut pair_counts, &mut msg_items);

      vec![
        OutlineEntry {
          id: "__participants".to_owned(),
          label: format!("Participants ({})", seq.participants.len()),
          detail: None,
          kind: EntityKind::Group,
          children: participants,
        },
        OutlineEntry {
          id: "__messages".to_owned(),
          label: format!("Messages ({})", msg_items.len()),
          detail: None,
          kind: EntityKind::Group,
          children: msg_items,
        },
      ]
    }
    Diagram::Flowchart(flow) => {
      let mut roots = Vec::new();
      // Top-level groups + nested children.
      let mut children_by_parent: HashMap<Option<&str>, Vec<&diagram_core::ir::FlowGroup>> =
        HashMap::new();
      for g in &flow.groups {
        children_by_parent
          .entry(g.parent.as_deref())
          .or_default()
          .push(g);
      }
      for top_group in children_by_parent.get(&None).into_iter().flatten() {
        roots.push(build_flow_group_outline(
          top_group,
          &children_by_parent,
          &flow.nodes,
        ));
      }
      let ungrouped: Vec<OutlineEntry> = flow
        .nodes
        .iter()
        .filter(|n| n.group.is_none())
        .map(|n| OutlineEntry {
          id: n.id.clone(),
          label: n.label.replace('\n', " "),
          detail: Some(n.id.clone()),
          kind: EntityKind::Node,
          children: Vec::new(),
        })
        .collect();
      if !ungrouped.is_empty() {
        roots.push(OutlineEntry {
          id: "__ungrouped".to_owned(),
          label: format!("Top-Level Nodes ({})", ungrouped.len()),
          detail: None,
          kind: EntityKind::Group,
          children: ungrouped,
        });
      }
      if !flow.edges.is_empty() {
        let edge_items = build_flow_edge_outline(&flow.edges);
        roots.push(OutlineEntry {
          id: "__edges".to_owned(),
          label: format!("Edges ({})", flow.edges.len()),
          detail: None,
          kind: EntityKind::Group,
          children: edge_items,
        });
      }
      roots
    }
  }
}

fn build_mindmap_outline(node: &MindmapNode) -> OutlineEntry {
  OutlineEntry {
    id: node.id.clone(),
    label: node.title.replace('\n', " "),
    detail: node.badge.clone().or_else(|| Some(node.id.clone())),
    kind: EntityKind::Node,
    children: node.children.iter().map(build_mindmap_outline).collect(),
  }
}

fn collect_seq_messages<'a>(
  events: &'a [SeqEvent],
  pair_counts: &mut HashMap<(&'a str, &'a str), usize>,
  out: &mut Vec<OutlineEntry>,
) {
  for ev in events {
    match ev {
      SeqEvent::Message(m) => {
        let count = pair_counts
          .entry((m.from.as_str(), m.to.as_str()))
          .or_insert(0);
        let occ = *count;
        *count += 1;
        let key = deterministic_edge_key(m.id.as_deref(), &m.from, &m.to, occ);
        out.push(OutlineEntry {
          id: key.clone(),
          label: m.label.replace('\n', " "),
          detail: Some(format!("{} → {}", m.from, m.to)),
          kind: EntityKind::Edge,
          children: Vec::new(),
        });
      }
      SeqEvent::Group(g) => {
        collect_seq_messages(&g.events, pair_counts, out);
        for b in &g.else_branches {
          collect_seq_messages(&b.events, pair_counts, out);
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
}

fn build_flow_group_outline(
  group: &diagram_core::ir::FlowGroup,
  children_by_parent: &HashMap<Option<&str>, Vec<&diagram_core::ir::FlowGroup>>,
  nodes: &[diagram_core::ir::FlowNode],
) -> OutlineEntry {
  let mut children: Vec<OutlineEntry> = children_by_parent
    .get(&Some(group.id.as_str()))
    .into_iter()
    .flatten()
    .map(|sub| build_flow_group_outline(sub, children_by_parent, nodes))
    .collect();
  for n in nodes
    .iter()
    .filter(|n| n.group.as_deref() == Some(group.id.as_str()))
  {
    children.push(OutlineEntry {
      id: n.id.clone(),
      label: n.label.replace('\n', " "),
      detail: Some(n.id.clone()),
      kind: EntityKind::Node,
      children: Vec::new(),
    });
  }
  OutlineEntry {
    id: group.id.clone(),
    label: group.title.replace('\n', " "),
    detail: Some(group.id.clone()),
    kind: EntityKind::Group,
    children,
  }
}

fn build_flow_edge_outline(edges: &[FlowEdge]) -> Vec<OutlineEntry> {
  let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
  edges
    .iter()
    .map(|e| {
      let count = pair_counts
        .entry((e.from.as_str(), e.to.as_str()))
        .or_insert(0);
      let occ = *count;
      *count += 1;
      let key = deterministic_edge_key(e.id.as_deref(), &e.from, &e.to, occ);
      OutlineEntry {
        id: key.clone(),
        label: e
          .label
          .clone()
          .unwrap_or_else(|| format!("{} → {}", e.from, e.to)),
        detail: Some(key),
        kind: EntityKind::Edge,
        children: Vec::new(),
      }
    })
    .collect()
}

/// Returns a readable label for a [`DiagramKind`].
#[must_use]
pub const fn kind_badge_label(kind: DiagramKind) -> &'static str {
  match kind {
    DiagramKind::Arch => "arch",
    DiagramKind::Mindmap => "mindmap",
    DiagramKind::Sequence => "sequence",
    DiagramKind::Flowchart => "flowchart",
  }
}

/// Collects all expandable branch IDs from an outline tree (for sensible default expansion).
#[must_use]
pub fn default_expanded_outline_ids(entries: &[OutlineEntry]) -> Vec<String> {
  let mut out = Vec::new();
  for entry in entries {
    if !entry.children.is_empty() {
      out.push(entry.id.clone());
      for child in &entry.children {
        if !child.children.is_empty() {
          out.push(child.id.clone());
        }
      }
    }
  }
  out
}

/// Finds the [`EntityKind`] for an outline ID (ignoring synthetic folder IDs starting with `__`).
#[must_use]
pub fn find_outline_entity(entries: &[OutlineEntry], target_id: &str) -> Option<EntitySelection> {
  if target_id.starts_with("__") {
    return None;
  }
  for entry in entries {
    if entry.id == target_id {
      return Some(EntitySelection {
        id: entry.id.clone(),
        kind: entry.kind,
      });
    }
    if let Some(found) = find_outline_entity(&entry.children, target_id) {
      return Some(found);
    }
  }
  None
}

#[cfg(test)]
mod tests {
  use super::*;
  use diagram_core::ir::NodeOverride;

  #[test]
  fn loads_all_four_built_in_samples_with_zero_warnings_and_scene_bounds() {
    for sample in BuiltInSample::ALL {
      let ws = StudioWorkspace::from_sample(sample).expect("load built-in sample");
      assert!(
        ws.rendered.report.ok,
        "sample {:?} had errors: {:?}",
        sample, ws.rendered.report.diagnostics
      );
      assert_eq!(ws.rendered.report.warning_count, 0, "sample {:?}", sample);
      assert!(!ws.rendered.svg.contains("<foreignObject"));
      assert!(!ws.outline.is_empty());
      assert!(!ws.rendered.scene.nodes.is_empty());

      // Every node in `scene.nodes` (excluding synthetic sidebars) resolves cleanly via `entity_bounds`.
      for node in &ws.rendered.scene.nodes {
        if !node.id.starts_with("__") {
          let rect = ws
            .entity_bounds(&node.id)
            .expect("node must resolve bounds");
          assert!(rect.w > 0.0 && rect.h > 0.0);
        }
      }
    }
  }

  #[test]
  fn atomic_save_and_self_write_suppression_work_for_yaml_and_json() {
    let dir = tempfile::tempdir().expect("tempdir");
    let yaml_path = dir.path().join("arch.darch.yaml");
    let json_path = dir.path().join("arch.darch.json");

    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load sample");
    ws.set_theme_preset(ThemePreset::EditorialDark)
      .expect("switch to dark");
    assert!(ws.dirty);

    ws.save_as(&yaml_path).expect("save yaml");
    assert!(!ws.dirty);
    assert_eq!(ws.format, SourceFormat::Yaml);

    // Immediate reload from disk must be suppressed as our own write.
    assert_eq!(ws.reload_from_disk(), ReloadOutcome::SkippedSelfWrite);

    // Save as JSON and verify clean JSON reload.
    ws.save_as(&json_path).expect("save json");
    assert_eq!(ws.format, SourceFormat::Json);
    let reopened = StudioWorkspace::from_file(&json_path).expect("open json");
    assert_eq!(reopened.doc.theme.preset, ThemePreset::EditorialDark);
    assert_eq!(reopened.format, SourceFormat::Json);
  }

  #[test]
  fn external_reload_preserves_valid_overrides_and_surfaces_orphan_warnings() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("arch.darch.yaml");
    fs::write(&path, BuiltInSample::Arch.source()).expect("write fixture");

    let mut ws = StudioWorkspace::from_file(&path).expect("open fixture");
    let before_rect = ws.entity_bounds("ir_codec").expect("ir_codec rect before");
    // Simulate a user dragging `ir_codec` and a phantom stale override.
    ws.doc.overrides.nodes.insert(
      "ir_codec".to_owned(),
      NodeOverride {
        dx: 16.0,
        dy: -8.0,
        ..NodeOverride::default()
      },
    );
    ws.doc.overrides.nodes.insert(
      "deleted_node".to_owned(),
      NodeOverride {
        dx: 8.0,
        dy: 0.0,
        ..NodeOverride::default()
      },
    );
    ws.rerender_from_doc(true).expect("rerender");

    // Simulate an AI Agent editing the semantic title on disk without knowing about `overrides`.
    let updated_yaml = BuiltInSample::Arch
      .source()
      .replace("`diagram-arch` 核心引擎分层架构", "AI 更新后的架构图标题");
    assert_ne!(updated_yaml, BuiltInSample::Arch.source());
    fs::write(&path, updated_yaml).expect("write AI edit");

    let outcome = ws.reload_from_disk();
    assert_eq!(
      outcome,
      ReloadOutcome::Reloaded {
        preserved_overrides: true,
        orphan_warnings: 1
      }
    );
    assert_eq!(ws.doc.meta.title, "AI 更新后的架构图标题");
    assert_eq!(
      ws.doc.overrides.nodes.get("ir_codec").map(|o| (o.dx, o.dy)),
      Some((16.0, -8.0))
    );
    let after_rect = ws.entity_bounds("ir_codec").expect("ir_codec rect after");
    assert!(
      (after_rect.x - before_rect.x - 16.0).abs() <= 8.0,
      "before={} after={}",
      before_rect.x,
      after_rect.x
    );
    assert!(
      (after_rect.y - before_rect.y - (-8.0)).abs() <= 8.0,
      "before={} after={}",
      before_rect.y,
      after_rect.y
    );

    // Pruning removes the stale key while keeping `ir_codec`.
    let removed = ws.prune_orphan_overrides().expect("prune");
    assert_eq!(removed, vec!["deleted_node".to_owned()]);
    assert!(ws.doc.overrides.nodes.contains_key("ir_codec"));
  }

  #[test]
  fn invalid_external_yaml_preserves_previous_svg_and_emits_syntax_diagnostic() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("load flowchart");
    let prev_svg = ws.rendered.svg.clone();

    let outcome = ws.apply_external_source("version: [broken: yaml: :::");
    assert!(matches!(outcome, ReloadOutcome::Error(_)));
    assert_eq!(ws.rendered.svg, prev_svg);

    let report = ws.effective_report();
    assert!(!report.ok);
    assert_eq!(report.diagnostics[0].code, DiagnosticCode::IrSyntaxError);
  }
}
