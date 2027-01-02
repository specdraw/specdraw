//! Pure, UI-independent Studio workspace state, outline builder, file I/O,
//! external reload reconciliation, and entity geometry lookup.
//!
//! Keeping all document/layout/override state in a pure Rust module makes every
//! workflow deterministically unit-testable without requiring a live WebView.

mod commands;
mod diff_view;
mod edge_style;
mod export;
mod ops;
#[cfg(test)]
mod tests;

pub use commands::rank_command_actions;
pub use diff_view::{DiffBaseSource, StudioDiffState};
pub use export::{
  ExportJobFuture, export_bundle_with_engine, export_single_file_with_engine,
  render_clipboard_png_with_engine, render_clipboard_rgba_with_engine, run_in_export_thread,
  run_in_export_thread_with_dirs, run_in_export_thread_with_font_dir,
};

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use specdraw_core::config::{LoadedProjectConfig, ProjectConfig};
use specdraw_core::diagnostics::{Diagnostic, DiagnosticCode, ValidationReport};
use specdraw_core::geometry::{Point, Rect, snap_to_grid};
use specdraw_core::import::{
  ImportOptions, ImportTargetKind, SourceFormat as CoreSourceFormat, import_any_source,
};
use specdraw_core::ir::{
  ArchEdge, ArchLayer, ArchNode, ArchShape, C4Element, C4ElementKind, C4Level, C4Relation,
  Cardinality, ClassMember, ClassNode, ClassRelation, ClassRelationKind, ClassStereotype, Diagram,
  DiagramKind, Document, EdgeKind, EdgeLineStyle, EdgeMarker, EdgeOverride, ErColumn, ErEntity,
  ErKeyKind, ErRelation, FlowDirection, FlowEdge, FlowNode, FlowShape, GanttDependency, GanttTask,
  GanttTaskStatus, GanttTickUnit, MessageKind, MindmapLayout, MindmapNode, MindmapRelation,
  MindmapSide, NodeOverride, Overrides, Participant, ParticipantKind, SeqEvent, SeqMessage, Side,
  StateKind, StateNode, StateTransition, ThemeConfig, ThemePreset, ThemeTokens, Tone,
  ViewportState, Visibility, Waypoint, deterministic_edge_key, normalize_hex_color,
  syntax_error_diagnostic, syntax_error_from_message,
};
use specdraw_core::render::{Engine, RenderTarget, RenderedDiagram, RgbaImage};
use specdraw_core::theme::ResolvedTheme;

use crate::i18n::{self, UiLocale};
use crate::viewport::{PeerNodeBox, ViewportCamera};

const SAMPLE_ARCH_YAML: &str = include_str!("../../../../fixtures/arch-engine.specdraw.yaml");
const SAMPLE_MINDMAP_YAML: &str =
  include_str!("../../../../fixtures/mindmap-roadmap.specdraw.yaml");
const SAMPLE_SEQUENCE_YAML: &str =
  include_str!("../../../../fixtures/sequence-self-heal.specdraw.yaml");
const SAMPLE_FLOWCHART_YAML: &str =
  include_str!("../../../../fixtures/flowchart-ecommerce.specdraw.yaml");
const SAMPLE_CLASS_YAML: &str =
  include_str!("../../../../fixtures/class-order-domain.specdraw.yaml");
const SAMPLE_ER_YAML: &str = include_str!("../../../../fixtures/er-saas-billing.specdraw.yaml");
const SAMPLE_STATE_YAML: &str =
  include_str!("../../../../fixtures/state-order-lifecycle.specdraw.yaml");
const SAMPLE_C4_YAML: &str =
  include_str!("../../../../fixtures/c4-ecommerce-containers.specdraw.yaml");
const SAMPLE_GANTT_YAML: &str =
  include_str!("../../../../fixtures/gantt-release-roadmap.specdraw.yaml");

/// Built-in golden fixture samples bundled into Desktop Studio for instant exploration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuiltInSample {
  Arch,
  C4,
  Gantt,
  Mindmap,
  Sequence,
  Flowchart,
  Class,
  Er,
  State,
}

impl BuiltInSample {
  /// All 9 built-in diagram samples in canonical order.
  pub const ALL: [Self; 9] = [
    Self::Arch,
    Self::C4,
    Self::Gantt,
    Self::Mindmap,
    Self::Sequence,
    Self::Flowchart,
    Self::Class,
    Self::Er,
    Self::State,
  ];

  #[must_use]
  pub const fn id(self) -> &'static str {
    match self {
      Self::Arch => "arch",
      Self::C4 => "c4",
      Self::Gantt => "gantt",
      Self::Mindmap => "mindmap",
      Self::Sequence => "sequence",
      Self::Flowchart => "flowchart",
      Self::Class => "class",
      Self::Er => "er",
      Self::State => "state",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Arch => "Architecture",
      Self::C4 => "C4 Model",
      Self::Gantt => "Gantt Roadmap",
      Self::Mindmap => "Mindmap",
      Self::Sequence => "Sequence",
      Self::Flowchart => "Flowchart",
      Self::Class => "UML Class",
      Self::Er => "ER Schema",
      Self::State => "State Machine",
    }
  }

  #[must_use]
  pub const fn source(self) -> &'static str {
    match self {
      Self::Arch => SAMPLE_ARCH_YAML,
      Self::C4 => SAMPLE_C4_YAML,
      Self::Gantt => SAMPLE_GANTT_YAML,
      Self::Mindmap => SAMPLE_MINDMAP_YAML,
      Self::Sequence => SAMPLE_SEQUENCE_YAML,
      Self::Flowchart => SAMPLE_FLOWCHART_YAML,
      Self::Class => SAMPLE_CLASS_YAML,
      Self::Er => SAMPLE_ER_YAML,
      Self::State => SAMPLE_STATE_YAML,
    }
  }

  #[must_use]
  pub fn from_id(id: &str) -> Option<Self> {
    match id {
      "arch" => Some(Self::Arch),
      "c4" => Some(Self::C4),
      "gantt" => Some(Self::Gantt),
      "mindmap" => Some(Self::Mindmap),
      "sequence" => Some(Self::Sequence),
      "flowchart" => Some(Self::Flowchart),
      "class" => Some(Self::Class),
      "er" => Some(Self::Er),
      "state" => Some(Self::State),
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

/// Editable display text fields for a selected node, edge, group, or layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityTextFields {
  pub primary_label_title: &'static str,
  pub primary: String,
  pub allow_empty_primary: bool,
  pub secondary_label_title: Option<&'static str>,
  pub secondary: Option<String>,
}

/// Summary of a completed node or edge deletion for toast feedback and testing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteOutcome {
  pub id: String,
  pub kind: EntityKind,
  pub removed_edges: usize,
}

/// Which endpoint of a directed edge is being reconnected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeEnd {
  From,
  To,
}

/// Summary of a semantic edge incident to a node (used by Inspector quick-disconnect & reverse).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncidentEdgeInfo {
  pub key: String,
  pub from_id: String,
  pub to_id: String,
  pub other_id: String,
  pub other_label: String,
  pub outgoing: bool,
  pub label: Option<String>,
}

/// Diagram-specific semantic properties of a selected edge / message / relation / transition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EdgeSemantics {
  Arch {
    kind: EdgeKind,
    bidirectional: bool,
    step: Option<u8>,
  },
  Mindmap {
    kind: EdgeKind,
  },
  Sequence {
    kind: MessageKind,
    activate: bool,
    deactivate: bool,
  },
  Flowchart {
    kind: EdgeKind,
    bidirectional: bool,
  },
  Class {
    kind: ClassRelationKind,
    from_cardinality: Option<String>,
    to_cardinality: Option<String>,
  },
  Er {
    from_card: Cardinality,
    to_card: Cardinality,
    identifying: bool,
  },
  State {
    kind: EdgeKind,
    action: Option<String>,
  },
  C4 {
    kind: EdgeKind,
    bidirectional: bool,
  },
  Gantt {
    kind: EdgeKind,
  },
}

/// Resolved WYSIWYG visual connector style (line style + start/end markers) for any edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeVisualStyle {
  pub from_id: String,
  pub to_id: String,
  pub from_label: String,
  pub to_label: String,
  pub line_style: EdgeLineStyle,
  pub start_marker: EdgeMarker,
  pub end_marker: EdgeMarker,
  pub semantic_badge: String,
  pub has_visual_override: bool,
}

/// Optional semantic style preset when creating a new connection from Quick Connect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewEdgeStyle {
  EdgeKind(EdgeKind),
  Class(ClassRelationKind),
  Er {
    from_card: Cardinality,
    to_card: Cardinality,
    identifying: bool,
  },
  Sequence(MessageKind),
}

/// Diagram-specific semantic properties of a selected node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeSemantics {
  Arch {
    shape: ArchShape,
    featured: bool,
    dashed: bool,
    icon: Option<String>,
  },
  Mindmap {
    is_top_level: bool,
    side: Option<MindmapSide>,
    badge: Option<String>,
  },
  Sequence {
    kind: ParticipantKind,
  },
  Flowchart {
    shape: FlowShape,
    icon: Option<String>,
  },
  Class {
    stereotype: ClassStereotype,
    attributes: Vec<ClassMember>,
    methods: Vec<ClassMember>,
  },
  Er {
    columns: Vec<ErColumn>,
  },
  State {
    kind: StateKind,
    entry_action: Option<String>,
    exit_action: Option<String>,
  },
  C4 {
    kind: C4ElementKind,
    technology: Option<String>,
    external: bool,
    icon: Option<String>,
  },
  Gantt {
    status: GanttTaskStatus,
    progress: Option<u8>,
    start: Option<String>,
    duration: Option<String>,
    owner: Option<String>,
  },
}

/// Target compartment when adding, editing, or removing a UML class member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassMemberSlot {
  Attribute,
  Method,
}

/// Document-level layout control state exposed in the Studio Document Inspector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiagramLayoutConfig {
  Direction(FlowDirection),
  C4 {
    level: C4Level,
    direction: FlowDirection,
  },
  Gantt {
    tick_unit: GanttTickUnit,
    today: Option<String>,
  },
  MindmapLayout(MindmapLayout),
  SequenceAutonumber(bool),
  ArchFixed,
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

/// Encoded lossless PNG payload ready for direct OS PNG pasteboard copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardPng {
  pub width: u32,
  pub height: u32,
  pub bytes: Vec<u8>,
}

/// Bounded document snapshot history supporting deterministic Undo / Redo.
#[derive(Debug, Clone)]
pub struct HistoryStack {
  max_entries: usize,
  undo_stack: Vec<(Document, String)>,
  redo_stack: Vec<(Document, String)>,
}

impl Default for HistoryStack {
  fn default() -> Self {
    Self::with_capacity(100)
  }
}

impl HistoryStack {
  /// Creates an empty history stack bounded to `max_entries` undo steps.
  #[must_use]
  pub fn with_capacity(max_entries: usize) -> Self {
    Self {
      max_entries: max_entries.max(1),
      undo_stack: Vec::new(),
      redo_stack: Vec::new(),
    }
  }

  /// Records a snapshot taken immediately before a mutation and clears any redo branch.
  pub fn push(&mut self, before: Document, label: impl Into<String>) {
    self.redo_stack.clear();
    if self.undo_stack.len() >= self.max_entries {
      self.undo_stack.remove(0);
    }
    self.undo_stack.push((before, label.into()));
  }

  /// Pops the previous snapshot, pushing `current` onto the redo stack.
  pub fn undo(&mut self, current: Document) -> Option<(Document, String)> {
    let (prev, label) = self.undo_stack.pop()?;
    self.redo_stack.push((current, label.clone()));
    Some((prev, label))
  }

  /// Pops the next redo snapshot, pushing `current` back onto the undo stack.
  pub fn redo(&mut self, current: Document) -> Option<(Document, String)> {
    let (next, label) = self.redo_stack.pop()?;
    self.undo_stack.push((current, label.clone()));
    Some((next, label))
  }

  #[must_use]
  pub fn can_undo(&self) -> bool {
    !self.undo_stack.is_empty()
  }

  #[must_use]
  pub fn can_redo(&self) -> bool {
    !self.redo_stack.is_empty()
  }

  #[must_use]
  pub fn undo_label(&self) -> Option<&str> {
    self.undo_stack.last().map(|(_, label)| label.as_str())
  }

  #[must_use]
  pub fn redo_label(&self) -> Option<&str> {
    self.redo_stack.last().map(|(_, label)| label.as_str())
  }

  #[must_use]
  pub fn undo_len(&self) -> usize {
    self.undo_stack.len()
  }

  #[must_use]
  pub fn redo_len(&self) -> usize {
    self.redo_stack.len()
  }

  pub fn clear(&mut self) {
    self.undo_stack.clear();
    self.redo_stack.clear();
  }

  pub fn truncate_undo_to(&mut self, len: usize) {
    self.undo_stack.truncate(len);
  }
}

/// Global Studio / Playground directional flow preview mode (`data-flow-mode`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FlowPreviewMode {
  /// Static at idle (0% WebKit GPU/CPU); flows incident dependency edges live when hovering a node.
  #[default]
  Hover,
  /// Flows diagram kinds that enable flow by default (`flowchart`, `class`) plus explicit `animated: true` edges.
  Auto,
  /// Flows every edge in the diagram regardless of kind.
  All,
  /// Flows only edges explicitly marked `animated: true`.
  Marked,
  /// Pauses all flow animations cleanly (WCAG 2.2.2 Pause/Stop control).
  Off,
}

impl FlowPreviewMode {
  pub const ALL: [Self; 5] = [Self::Hover, Self::Auto, Self::All, Self::Marked, Self::Off];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Hover => "hover",
      Self::Auto => "auto",
      Self::All => "all",
      Self::Marked => "marked",
      Self::Off => "off",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Hover => "Flow: Hover",
      Self::Auto => "Flow: Auto",
      Self::All => "Flow: All",
      Self::Marked => "Flow: Marked",
      Self::Off => "Flow: Off",
    }
  }

  #[must_use]
  pub const fn next(self) -> Self {
    match self {
      Self::Hover => Self::Auto,
      Self::Auto => Self::All,
      Self::All => Self::Marked,
      Self::Marked => Self::Off,
      Self::Off => Self::Hover,
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Self {
    match raw.trim().to_ascii_lowercase().as_str() {
      "auto" => Self::Auto,
      "all" => Self::All,
      "marked" => Self::Marked,
      "off" => Self::Off,
      _ => Self::Hover,
    }
  }
}

/// Theme scope for one-click Desktop Studio export.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportThemeMode {
  #[default]
  Both,
  Light,
  Dark,
  Current,
  All,
}

impl ExportThemeMode {
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Both => "both",
      Self::Light => "light",
      Self::Dark => "dark",
      Self::Current => "current",
      Self::All => "all",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Self {
    match raw {
      "light" => Self::Light,
      "dark" => Self::Dark,
      "current" => Self::Current,
      "all" => Self::All,
      _ => Self::Both,
    }
  }

  #[must_use]
  pub fn button_label(self, active: ThemePreset) -> String {
    match self {
      Self::Both => "Export Light + Dark Bundle".to_owned(),
      Self::Light => "Export Editorial Light".to_owned(),
      Self::Dark => "Export Editorial Dark".to_owned(),
      Self::Current => format!("Export {}", active.label()),
      Self::All => "Export All 5 Themes".to_owned(),
    }
  }
}

/// Configuration for exporting SVG / PNG / PDF / PPTX artifacts from Desktop Studio.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportOptions {
  pub output_dir: PathBuf,
  pub svg: bool,
  pub png: bool,
  pub pdf: bool,
  pub pptx: bool,
  pub png_scale: f32,
  pub themes: ExportThemeMode,
}

impl Default for ExportOptions {
  fn default() -> Self {
    Self {
      output_dir: PathBuf::from("exports"),
      svg: true,
      png: true,
      pdf: true,
      pptx: false,
      png_scale: 2.0,
      themes: ExportThemeMode::Both,
    }
  }
}

/// Single-file export target format for native "Save As..." dialogs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SingleExportFormat {
  Svg,
  Png,
  Pdf,
  Pptx,
}

impl SingleExportFormat {
  #[must_use]
  pub const fn extension(self) -> &'static str {
    match self {
      Self::Svg => "svg",
      Self::Png => "png",
      Self::Pdf => "pdf",
      Self::Pptx => "pptx",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Svg => "SVG",
      Self::Png => "PNG",
      Self::Pdf => "PDF",
      Self::Pptx => "PPTX",
    }
  }

  #[must_use]
  pub const fn filter_name(self) -> &'static str {
    match self {
      Self::Svg => "Scalable Vector Graphics (.svg)",
      Self::Png => "Portable Network Graphics (.png)",
      Self::Pdf => "Vector PDF Document (.pdf)",
      Self::Pptx => "Editable PowerPoint Slide (.pptx)",
    }
  }
}

/// Record of a single exported file written to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportArtifact {
  pub path: PathBuf,
  pub theme: &'static str,
  pub format: &'static str,
  pub bytes: usize,
}

/// Whitelisted theme token slots exposed in the Studio Theme Inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeTokenField {
  Bg,
  Surface,
  Border,
  Ink,
  Muted,
  Accent,
}

/// Searchable action rendered inside the Studio Command Palette (`⌘K`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandAction {
  pub id: String,
  pub group: &'static str,
  pub label: String,
  /// Optional bilingual search aliases (populated with English command labels in `zh-CN`
  /// mode so users can search by either Chinese or English keywords like `export`, `png`, `fit`).
  pub keywords: String,
  pub shortcut: Option<&'static str>,
}

/// Six-way alignment axis for multi-selected nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeAlignKind {
  Left,
  CenterX,
  Right,
  Top,
  MiddleY,
  Bottom,
}

impl NodeAlignKind {
  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Left => "Align Left",
      Self::CenterX => "Align Center",
      Self::Right => "Align Right",
      Self::Top => "Align Top",
      Self::MiddleY => "Align Middle",
      Self::Bottom => "Align Bottom",
    }
  }
}

/// Two-way equal-gap distribution axis for `>= 3` multi-selected nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeDistributeAxis {
  Horizontal,
  Vertical,
}

impl NodeDistributeAxis {
  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Horizontal => "Distribute Horizontally",
      Self::Vertical => "Distribute Vertically",
    }
  }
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
  pub parse_error_diag: Option<Diagnostic>,
  pub last_saved_hash: Option<u64>,
  pub selected: Option<EntitySelection>,
  /// Ordered, deduplicated set of selected semantic node IDs for multi-select operations.
  pub multi_selected_nodes: Vec<String>,
  pub outline: Vec<OutlineEntry>,
  pub camera: ViewportCamera,
  pub history: HistoryStack,
  pending_history_before: Option<(Document, String)>,
  pub reload_count: usize,
  pub custom_font_dir: Option<PathBuf>,
  pub custom_icon_dir: Option<PathBuf>,
  /// Optional repository-level `specdraw.toml` discovered when opening a file from disk.
  pub project_config: Option<LoadedProjectConfig>,
  /// Optional active read-only three-tone Visual Diff state (Disk or Git HEAD).
  pub active_diff: Option<StudioDiffState>,
}

fn apply_project_config_clone(
  doc: &Document,
  raw_source: &str,
  project_config: Option<&LoadedProjectConfig>,
) -> Document {
  let mut out = doc.clone();
  if let Some(pcfg) = project_config {
    pcfg.config.apply_to_document(&mut out, Some(raw_source));
  }
  out
}

impl StudioWorkspace {
  /// Opens one of the 4 built-in golden fixture samples.
  pub fn from_sample(sample: BuiltInSample) -> Result<Self, String> {
    let mut ws = Self::from_source_str(sample.source(), None)?;
    ws.active_sample = Some(sample);
    Ok(ws)
  }

  /// Opens a `.specdraw.yaml` or `.specdraw.json` file from disk.
  pub fn from_file(path: impl AsRef<Path>) -> Result<Self, String> {
    let path_ref = path.as_ref();
    let raw = fs::read_to_string(path_ref)
      .map_err(|e| format!("failed to read {}: {e}", path_ref.display()))?;
    let mut ws = Self::from_source_str(&raw, Some(path_ref.to_path_buf()))?;
    ws.last_saved_hash = Some(fnv1a_64(raw.as_bytes()));
    Ok(ws)
  }

  /// Imports an external diagram/schema file (Mermaid, SQL, Prisma, Compose,
  /// Kubernetes, Cargo, OpenAPI, Protobuf, GraphQL, Terraform) into a fresh workspace
  /// without binding the external path as the writable IR destination.
  pub fn from_external_file(path: impl AsRef<Path>) -> Result<Self, String> {
    let path_ref = path.as_ref();
    let raw = fs::read_to_string(path_ref)
      .map_err(|e| format!("failed to read {}: {e}", path_ref.display()))?;
    let opts = ImportOptions {
      source_name: path_ref.to_str().map(ToOwned::to_owned),
      title: None,
      slug: None,
      theme: ThemePreset::EditorialLight,
      enhance: false,
      target_kind: ImportTargetKind::Auto,
      ..ImportOptions::default()
    };
    let imported = import_any_source(&raw, None, &opts).map_err(|e| e.to_string())?;
    let serialized = serialize_doc(&imported.document, SourceFormat::Yaml)?;
    Self::from_source_str(&serialized, None)
  }

  /// Parses and renders an in-memory YAML/JSON IR string.
  pub fn from_source_str(raw: &str, file_path: Option<PathBuf>) -> Result<Self, String> {
    let doc = Document::parse(raw).map_err(|e| e.to_string())?;
    let project_config = file_path
      .as_deref()
      .and_then(|p| ProjectConfig::discover(p).ok().flatten());
    let mut engine = match project_config.as_ref() {
      Some(pcfg) => {
        let mut eng = pcfg
          .build_font_bundle(None)
          .map(Engine::from_bundle)
          .unwrap_or_else(|_| Engine::bundled());
        if let Ok(icons) = pcfg.build_icon_registry(None) {
          eng.set_icons(icons);
        }
        eng
      }
      None => Engine::bundled(),
    };
    let effective_doc = apply_project_config_clone(&doc, raw, project_config.as_ref());
    let rendered = engine
      .render_with_target(&effective_doc, RenderTarget::BrowserOnly)
      .map_err(|e| e.to_string())?;
    let format = SourceFormat::detect(file_path.as_deref(), raw);
    let outline = build_outline(&doc);
    let camera = camera_from_doc(&doc);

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
      parse_error_diag: None,
      last_saved_hash: None,
      selected: None,
      multi_selected_nodes: Vec::new(),
      outline,
      camera,
      history: HistoryStack::default(),
      pending_history_before: None,
      reload_count: 0,
      custom_font_dir: None,
      custom_icon_dir: None,
      project_config,
      active_diff: None,
    })
  }

  /// Returns a cloned document with discovered `specdraw.toml` defaults applied
  /// non-destructively (preserving `self.doc` and `self.raw_source` cleanly on save).
  #[must_use]
  pub fn effective_render_doc(&self) -> Document {
    apply_project_config_clone(&self.doc, &self.raw_source, self.project_config.as_ref())
  }

  /// Returns the effective custom font directory (`Studio manual setting > specdraw.toml`).
  #[must_use]
  pub fn effective_font_dir(&self) -> Option<PathBuf> {
    self.custom_font_dir.clone().or_else(|| {
      self
        .project_config
        .as_ref()
        .and_then(|c| c.resolved_font_dir())
    })
  }

  /// Returns the effective custom SVG icon directory (`Studio manual setting > specdraw.toml`).
  #[must_use]
  pub fn effective_icon_dir(&self) -> Option<PathBuf> {
    self.custom_icon_dir.clone().or_else(|| {
      self
        .project_config
        .as_ref()
        .and_then(|c| c.resolved_icon_dir())
    })
  }

  /// Returns the currently active custom SVG icon registry.
  #[must_use]
  pub fn icon_registry(&self) -> &specdraw_core::render::icons::CustomIconRegistry {
    self.engine.icons()
  }

  /// Applies or clears an external custom `.ttf`/`.otf`/`.ttc` font directory on the
  /// active diagram rendering engine, re-rendering the current document immediately.
  ///
  /// Fails fast without modifying the active engine if `dir` is invalid or empty.
  pub fn set_custom_font_dir(&mut self, dir: Option<&Path>) -> Result<usize, String> {
    let (bundle, loaded_count, next_dir) = match dir {
      Some(path) => {
        let mut b = specdraw_core::text::FontBundle::bundled();
        let n = b.load_dir(path).map_err(|e| e.to_string())?;
        (b, n, Some(path.to_path_buf()))
      }
      None => match self.project_config.as_ref() {
        Some(pcfg) => {
          let b = pcfg
            .build_font_bundle(None)
            .unwrap_or_else(|_| specdraw_core::text::FontBundle::bundled());
          (b, 0, None)
        }
        None => (specdraw_core::text::FontBundle::bundled(), 0, None),
      },
    };
    let mut next_engine = Engine::from_bundle(bundle).with_icons(self.engine.icons().clone());
    let effective_doc = self.effective_render_doc();
    let rendered = next_engine
      .render_with_target(&effective_doc, RenderTarget::BrowserOnly)
      .map_err(|e| e.to_string())?;
    self.engine = next_engine;
    self.rendered = rendered;
    self.custom_font_dir = next_dir;
    Ok(loaded_count)
  }

  /// Applies or clears an external custom `.svg` icon directory on the active diagram
  /// rendering engine, re-rendering the current document immediately.
  ///
  /// Fails fast without modifying the active engine if `dir` is invalid, empty, or contains
  /// an unsafe/malformed SVG.
  pub fn set_custom_icon_dir(&mut self, dir: Option<&Path>) -> Result<usize, String> {
    let (next_icons, loaded_count, next_dir) = match dir {
      Some(path) => {
        let reg = specdraw_core::render::icons::CustomIconRegistry::load_dir(path)?;
        let n = reg.len();
        (reg, n, Some(path.to_path_buf()))
      }
      None => match self.project_config.as_ref() {
        Some(pcfg) => {
          let reg = pcfg.build_icon_registry(None).unwrap_or_default();
          (reg, 0, None)
        }
        None => (
          specdraw_core::render::icons::CustomIconRegistry::new(),
          0,
          None,
        ),
      },
    };
    let prev_icons = self.engine.icons().clone();
    self.engine.set_icons(next_icons);
    let effective_doc = self.effective_render_doc();
    let rendered = match self
      .engine
      .render_with_target(&effective_doc, RenderTarget::BrowserOnly)
    {
      Ok(r) => r,
      Err(err) => {
        self.engine.set_icons(prev_icons);
        return Err(err.to_string());
      }
    };
    self.rendered = rendered;
    self.custom_icon_dir = next_dir;
    Ok(loaded_count)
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
    let project_config = file_path
      .as_deref()
      .and_then(|p| ProjectConfig::discover(p).ok().flatten());
    if project_config != self.project_config {
      if self.custom_font_dir.is_none() {
        let prev_icons = self.engine.icons().clone();
        self.engine = match project_config.as_ref() {
          Some(pcfg) => pcfg
            .build_font_bundle(None)
            .map(Engine::from_bundle)
            .unwrap_or_else(|_| Engine::bundled()),
          None => Engine::bundled(),
        }
        .with_icons(prev_icons);
      }
      if self.custom_icon_dir.is_none() {
        let next_icons = project_config
          .as_ref()
          .and_then(|pcfg| pcfg.build_icon_registry(None).ok())
          .unwrap_or_default();
        self.engine.set_icons(next_icons);
      }
    }
    let effective_doc = apply_project_config_clone(&doc, raw, project_config.as_ref());
    let rendered = self
      .engine
      .render_with_target(&effective_doc, RenderTarget::BrowserOnly)
      .map_err(|e| e.to_string())?;
    self.format = SourceFormat::detect(file_path.as_deref(), raw);
    self.outline = build_outline(&doc);
    self.camera = camera_from_doc(&doc);
    self.history.clear();
    self.pending_history_before = None;
    self.doc = doc;
    self.rendered = rendered;
    self.raw_source = raw.to_owned();
    self.file_path = file_path;
    self.active_sample = sample;
    self.project_config = project_config;
    self.dirty = false;
    self.parse_error = None;
    self.parse_error_diag = None;
    self.selected = None;
    self.multi_selected_nodes.clear();
    self.active_diff = None;
    Ok(())
  }

  /// Re-renders `self.doc`, compensates camera pan for any left/top SVG origin expansion
  /// so untouched nodes stay stationary on screen, updates `self.raw_source`, and
  /// rebuilds the outline tree.
  pub fn rerender_from_doc(&mut self, mark_dirty: bool) -> Result<(), String> {
    let prev_origin_x = self.rendered.scene.origin_shift_x;
    let prev_origin_y = self.rendered.scene.origin_shift_y;
    let serialized = serialize_doc(&self.doc, self.format)?;
    let effective_doc =
      apply_project_config_clone(&self.doc, &serialized, self.project_config.as_ref());
    let rendered = self
      .engine
      .render_with_target(&effective_doc, RenderTarget::BrowserOnly)
      .map_err(|e| e.to_string())?;
    let delta_origin_x = rendered.scene.origin_shift_x - prev_origin_x;
    let delta_origin_y = rendered.scene.origin_shift_y - prev_origin_y;
    if delta_origin_x.abs() > 1e-6 || delta_origin_y.abs() > 1e-6 {
      self.camera = ViewportCamera::new(
        self.camera.zoom,
        self.camera.pan_x - delta_origin_x * self.camera.zoom,
        self.camera.pan_y - delta_origin_y * self.camera.zoom,
      );
      if let Some(vp) = self.doc.overrides.viewport.as_mut() {
        vp.pan_x = self.camera.pan_x.round();
        vp.pan_y = self.camera.pan_y.round();
      }
    }
    let serialized = serialize_doc(&self.doc, self.format)?;
    self.rendered = rendered;
    self.raw_source = serialized;
    self.outline = build_outline(&self.doc);
    self.parse_error = None;
    self.parse_error_diag = None;
    if mark_dirty {
      self.dirty = true;
    }
    Ok(())
  }

  /// Applies user edits made in the built-in Studio IR editor (`YAML` / `JSON`).
  ///
  /// Preserves the last valid SVG when syntax or schema validation fails while
  /// recording `parse_error`. On success, pushes one Undo snapshot if the semantic
  /// document changed and returns `Ok(true)`.
  pub fn apply_editor_source(&mut self, raw: &str) -> Result<bool, String> {
    self.flush_pending_history();
    let incoming = match Document::parse(raw) {
      Ok(doc) => doc,
      Err(err) => {
        let diag = syntax_error_diagnostic(raw, &err);
        let msg = diag.message.clone();
        self.parse_error = Some(msg.clone());
        self.parse_error_diag = Some(diag);
        return Err(msg);
      }
    };

    if incoming == self.doc {
      self.parse_error = None;
      self.parse_error_diag = None;
      self.raw_source = raw.to_owned();
      return Ok(false);
    }

    let rendered = match self
      .engine
      .render_with_target(&incoming, RenderTarget::BrowserOnly)
    {
      Ok(r) => r,
      Err(err) => {
        let msg = err.to_string();
        self.parse_error = Some(msg.clone());
        self.parse_error_diag = Some(syntax_error_from_message(Some(raw), msg.clone()));
        return Err(msg);
      }
    };

    let before = self.doc.clone();
    self.format = SourceFormat::detect(None, raw);
    self.outline = build_outline(&incoming);
    self.doc = incoming;
    self.rendered = rendered;
    self.raw_source = raw.to_owned();
    self.parse_error = None;
    self.parse_error_diag = None;
    self.dirty = true;
    self.history.push(before, "Edit IR Source");
    Ok(true)
  }

  /// Losslessly switches the active source buffer between YAML and JSON.
  pub fn set_source_format(&mut self, next: SourceFormat) -> Result<(), String> {
    if self.format == next {
      return Ok(());
    }
    let serialized = serialize_doc(&self.doc, next)?;
    self.format = next;
    self.raw_source = serialized;
    Ok(())
  }

  /// Imports an external source (Mermaid, SQL DDL, Cargo, OpenAPI, Compose, Prisma,
  /// Kubernetes, Protobuf, GraphQL, or Terraform) using the unified `specdraw-core`
  /// importer with optional auto-detection (`from: None`), preserving Undo history.
  pub fn import_external_source(
    &mut self,
    src: &str,
    from: Option<CoreSourceFormat>,
    source_name: Option<String>,
    enhance: bool,
    target_kind: ImportTargetKind,
  ) -> Result<(CoreSourceFormat, usize), String> {
    self.flush_pending_history();
    let opts = ImportOptions {
      source_name,
      title: None,
      slug: None,
      theme: self.doc.theme.preset,
      enhance,
      target_kind,
      ..ImportOptions::default()
    };
    let imported = import_any_source(src, from, &opts).map_err(|e| e.to_string())?;
    let rendered = self
      .engine
      .render_with_target(&imported.document, RenderTarget::BrowserOnly)
      .map_err(|e| e.to_string())?;
    let serialized = serialize_doc(&imported.document, self.format)?;
    let warning_count = imported.warnings.len();
    let source_format = imported.source_format;

    let before = self.doc.clone();
    self.outline = build_outline(&imported.document);
    self.doc = imported.document;
    self.rendered = rendered;
    self.raw_source = serialized;
    self.parse_error = None;
    self.parse_error_diag = None;
    self.active_sample = None;
    self.file_path = None;
    self.last_saved_hash = None;
    self.selected = None;
    self.dirty = true;
    let label = if enhance {
      format!("Import {} (Enhanced)", source_format.label())
    } else {
      format!("Import {}", source_format.label())
    };
    self.history.push(before, label);
    Ok((source_format, warning_count))
  }

  /// Imports a supported Mermaid diagram (`flowchart`/`graph`, `sequenceDiagram`,
  /// `mindmap`, `classDiagram`, `erDiagram`, `stateDiagram-v2`, `C4*`, or `gantt`)
  /// into the active workspace, preserving Undo history and returning any non-fatal warning count.
  pub fn import_mermaid_source(&mut self, mermaid_src: &str) -> Result<usize, String> {
    self.import_mermaid_source_with_options(mermaid_src, false)
  }

  /// Imports a supported Mermaid diagram with optional SpecDraw aesthetic enhancement
  /// (`enhance: true` fills missing semantic tones by shape/role and animates primary
  /// paths without overriding explicit Mermaid colors), preserving Undo history.
  pub fn import_mermaid_source_with_options(
    &mut self,
    mermaid_src: &str,
    enhance: bool,
  ) -> Result<usize, String> {
    let (_, warn_count) = self.import_external_source(
      mermaid_src,
      Some(CoreSourceFormat::Mermaid),
      None,
      enhance,
      ImportTargetKind::Auto,
    )?;
    Ok(warn_count)
  }

  /// Upgrades an active `flowchart` diagram into a 12-column layered architecture
  /// (`arch`) diagram with single-step atomic Undo back to the original flowchart.
  pub fn convert_flowchart_to_arch(&mut self) -> Result<(), String> {
    self.flush_pending_history();
    let converted = specdraw_core::convert_flowchart_to_arch(&self.doc)?;
    let rendered = self
      .engine
      .render_with_target(&converted, RenderTarget::BrowserOnly)
      .map_err(|e| e.to_string())?;
    let serialized = serialize_doc(&converted, self.format)?;

    let before = self.doc.clone();
    self.outline = build_outline(&converted);
    self.doc = converted;
    self.rendered = rendered;
    self.raw_source = serialized;
    self.parse_error = None;
    self.parse_error_diag = None;
    self.active_sample = None;
    self.set_single_selection(None);
    self.dirty = true;
    self
      .history
      .push(before, "Upgrade Flowchart to Layered Architecture");
    Ok(())
  }

  /// Creates a fresh zero-lint starter diagram for `kind`, preserving the active
  /// theme preset and IR serialization format (`YAML`/`JSON`) with atomic Undo support.
  pub fn new_from_template(&mut self, kind: DiagramKind) -> Result<(), String> {
    self.flush_pending_history();
    let slug = format!("new-{}", kind.as_str());
    let yaml = specdraw_core::templates::starter_yaml(kind, &slug);
    let mut doc = Document::from_yaml(&yaml).map_err(|e| e.to_string())?;
    doc.theme.preset = self.doc.theme.preset;
    let rendered = self
      .engine
      .render_with_target(&doc, RenderTarget::BrowserOnly)
      .map_err(|e| e.to_string())?;
    let serialized = serialize_doc(&doc, self.format)?;

    let before = self.doc.clone();
    self.outline = build_outline(&doc);
    self.doc = doc;
    self.rendered = rendered;
    self.raw_source = serialized;
    self.parse_error = None;
    self.parse_error_diag = None;
    self.active_sample = None;
    self.file_path = None;
    self.last_saved_hash = None;
    self.selected = None;
    self.dirty = true;
    self
      .history
      .push(before, format!("New {} Diagram", kind.label()));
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

        match self
          .engine
          .render_with_target(&incoming, RenderTarget::BrowserOnly)
        {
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
            self.parse_error_diag = None;
            self.dirty = preserved_overrides;
            self.last_saved_hash = Some(incoming_hash);
            self.pending_history_before = None;
            self.reload_count += 1;
            ReloadOutcome::Reloaded {
              preserved_overrides,
              orphan_warnings,
            }
          }
          Err(err) => {
            let msg = err.to_string();
            self.parse_error = Some(msg.clone());
            self.parse_error_diag = Some(syntax_error_from_message(Some(raw), msg.clone()));
            ReloadOutcome::Error(msg)
          }
        }
      }
      Err(err) => {
        let diag = syntax_error_diagnostic(raw, &err);
        let msg = diag.message.clone();
        self.parse_error = Some(msg.clone());
        self.parse_error_diag = Some(diag);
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
        self.parse_error_diag = Some(syntax_error_from_message(None, msg.clone()));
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
      .unwrap_or("diagram.specdraw.yaml");
    let tmp_path = parent.join(format!(".{file_name}.specdraw-tmp"));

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

  /// Returns true if either committed Undo history or an uncommitted live preview
  /// edit can be undone.
  #[must_use]
  pub fn can_undo(&self) -> bool {
    self.history.can_undo()
      || self
        .pending_history_before
        .as_ref()
        .is_some_and(|(baseline, _)| baseline != &self.doc)
  }

  fn flush_pending_history(&mut self) {
    if let Some((baseline, label)) = self.pending_history_before.take()
      && baseline != self.doc
    {
      self.history.push(baseline, label);
    }
  }

  fn capture_pending_history(&mut self, label: String) {
    if let Some((_, existing_label)) = &self.pending_history_before
      && existing_label != &label
    {
      self.flush_pending_history();
    }
    if self.pending_history_before.is_none() {
      self.pending_history_before = Some((self.doc.clone(), label));
    }
  }

  /// Updates the document theme preset and re-renders.
  pub fn set_theme_preset(&mut self, preset: ThemePreset) -> Result<(), String> {
    self.flush_pending_history();
    if self.doc.theme.preset == preset {
      return Ok(());
    }
    let before = self.doc.clone();
    self.doc.theme.preset = preset;
    self.rerender_from_doc(true)?;
    self.history.push(before, format!("Theme {:?}", preset));
    Ok(())
  }

  /// Commits a settled camera pan/zoom from `viewport.js` without polluting Undo history.
  pub fn commit_viewport(&mut self, zoom: f64, pan_x: f64, pan_y: f64) {
    self.camera = ViewportCamera::new(zoom, pan_x, pan_y);
    self.doc.overrides.viewport = Some(ViewportState {
      zoom: (self.camera.zoom * 1000.0).round() / 1000.0,
      pan_x: self.camera.pan_x.round(),
      pan_y: self.camera.pan_y.round(),
    });
  }

  /// Undoes the last document edit and re-renders.
  pub fn undo(&mut self) -> Result<Option<String>, String> {
    self.flush_pending_history();
    let current = self.doc.clone();
    let Some((prev, label)) = self.history.undo(current) else {
      return Ok(None);
    };
    self.doc = prev;
    self.rerender_from_doc(true)?;
    Ok(Some(label))
  }

  /// Redoes the last undone edit and re-renders.
  pub fn redo(&mut self) -> Result<Option<String>, String> {
    self.pending_history_before = None;
    let current = self.doc.clone();
    let Some((next, label)) = self.history.redo(current) else {
      return Ok(None);
    };
    self.doc = next;
    self.rerender_from_doc(true)?;
    Ok(Some(label))
  }

  /// Returns all solid laid-out node rectangles for `viewport.js` magnetic snap guides
  /// (excluding container enclosures, internal sidebars, and sequence duplicate footers).
  #[must_use]
  pub fn peer_node_boxes(&self) -> Vec<PeerNodeBox> {
    self
      .rendered
      .scene
      .nodes
      .iter()
      .filter(|n| !n.is_container && !n.id.starts_with("__") && !n.id.ends_with("_footer"))
      .map(|n| PeerNodeBox::from_rect(n.id.clone(), n.rect))
      .collect()
  }

  /// Removes stale `overrides` entries and re-renders.
  pub fn prune_orphan_overrides(&mut self) -> Result<Vec<String>, String> {
    self.flush_pending_history();
    let before = self.doc.clone();
    let removed = self.doc.prune_orphan_overrides();
    if !removed.is_empty() {
      self.rerender_from_doc(true)?;
      self
        .history
        .push(before, format!("Prune {} orphan(s)", removed.len()));
    }
    Ok(removed)
  }

  /// Clears all visual overrides and re-renders.
  pub fn reset_all_overrides(&mut self) -> Result<bool, String> {
    self.flush_pending_history();
    if self.doc.overrides.is_empty() {
      return Ok(false);
    }
    let before = self.doc.clone();
    self.doc.overrides = Overrides::default();
    self.rerender_from_doc(true)?;
    self.history.push(before, "Reset all overrides");
    Ok(true)
  }

  /// Returns a combined validation report, prepending `IR_SYNTAX_ERROR` when a
  /// live parse error is currently active.
  #[must_use]
  pub fn effective_report(&self) -> ValidationReport {
    let mut report = self.rendered.report.clone();
    if let Some(diag) = &self.parse_error_diag {
      let mut diags = Vec::with_capacity(report.diagnostics.len() + 1);
      diags.push(diag.clone());
      diags.extend(report.diagnostics);
      report = ValidationReport::from_parts(diags, report.metrics);
    } else if let Some(err) = &self.parse_error {
      let mut diags = Vec::with_capacity(report.diagnostics.len() + 1);
      diags.push(syntax_error_from_message(
        Some(&self.raw_source),
        err.clone(),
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
      return format!("{}.specdraw.yaml (sample)", sample.id());
    }
    format!("{}.specdraw.yaml", self.doc.meta.slug)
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
      let mut children_by_parent: HashMap<Option<&str>, Vec<&specdraw_core::ir::FlowGroup>> =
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
    Diagram::Class(class_diag) => {
      let groups: Vec<(&str, &str, Option<&str>)> = class_diag
        .packages
        .iter()
        .map(|p| (p.id.as_str(), p.title.as_str(), p.parent.as_deref()))
        .collect();
      let nodes: Vec<(&str, &str, Option<&str>)> = class_diag
        .classes
        .iter()
        .map(|c| (c.id.as_str(), c.name.as_str(), c.package.as_deref()))
        .collect();
      let edges: Vec<(Option<&str>, &str, &str, Option<&str>)> = class_diag
        .relations
        .iter()
        .map(|r| {
          (
            r.id.as_deref(),
            r.from.as_str(),
            r.to.as_str(),
            r.label.as_deref(),
          )
        })
        .collect();
      build_compound_outline("Classes", "Relations", &groups, &nodes, &edges)
    }
    Diagram::Er(er) => {
      let groups: Vec<(&str, &str, Option<&str>)> = er
        .groups
        .iter()
        .map(|g| (g.id.as_str(), g.title.as_str(), g.parent.as_deref()))
        .collect();
      let nodes: Vec<(&str, &str, Option<&str>)> = er
        .entities
        .iter()
        .map(|e| (e.id.as_str(), e.name.as_str(), e.group.as_deref()))
        .collect();
      let edges: Vec<(Option<&str>, &str, &str, Option<&str>)> = er
        .relations
        .iter()
        .map(|r| {
          (
            r.id.as_deref(),
            r.from.as_str(),
            r.to.as_str(),
            r.label.as_deref(),
          )
        })
        .collect();
      build_compound_outline("Entities", "Relations", &groups, &nodes, &edges)
    }
    Diagram::State(state_diag) => {
      let groups: Vec<(&str, &str, Option<&str>)> = state_diag
        .regions
        .iter()
        .map(|r| (r.id.as_str(), r.title.as_str(), r.parent.as_deref()))
        .collect();
      let nodes: Vec<(&str, &str, Option<&str>)> = state_diag
        .states
        .iter()
        .map(|s| (s.id.as_str(), s.label.as_str(), s.region.as_deref()))
        .collect();
      let tr_labels: Vec<Option<String>> = state_diag
        .transitions
        .iter()
        .map(|t| t.formatted_label())
        .collect();
      let edges: Vec<(Option<&str>, &str, &str, Option<&str>)> = state_diag
        .transitions
        .iter()
        .enumerate()
        .map(|(i, t)| {
          (
            t.id.as_deref(),
            t.from.as_str(),
            t.to.as_str(),
            tr_labels[i].as_deref(),
          )
        })
        .collect();
      build_compound_outline("States", "Transitions", &groups, &nodes, &edges)
    }
    Diagram::C4(c4) => {
      let groups: Vec<(&str, &str, Option<&str>)> = c4
        .boundaries
        .iter()
        .map(|b| (b.id.as_str(), b.title.as_str(), b.parent.as_deref()))
        .collect();
      let nodes: Vec<(&str, &str, Option<&str>)> = c4
        .elements
        .iter()
        .map(|e| (e.id.as_str(), e.name.as_str(), e.boundary.as_deref()))
        .collect();
      let rel_labels: Vec<Option<String>> =
        c4.relations.iter().map(|r| r.formatted_label()).collect();
      let edges: Vec<(Option<&str>, &str, &str, Option<&str>)> = c4
        .relations
        .iter()
        .enumerate()
        .map(|(i, r)| {
          (
            r.id.as_deref(),
            r.from.as_str(),
            r.to.as_str(),
            rel_labels[i].as_deref(),
          )
        })
        .collect();
      build_compound_outline("Elements", "Relations", &groups, &nodes, &edges)
    }
    Diagram::Gantt(gantt) => {
      let groups: Vec<(&str, &str, Option<&str>)> = gantt
        .sections
        .iter()
        .map(|s| (s.id.as_str(), s.title.as_str(), None))
        .collect();
      let nodes: Vec<(&str, &str, Option<&str>)> = gantt
        .tasks
        .iter()
        .map(|t| (t.id.as_str(), t.label.as_str(), t.section.as_deref()))
        .collect();
      let eff = gantt.effective_dependencies();
      let edges: Vec<(Option<&str>, &str, &str, Option<&str>)> = eff
        .iter()
        .map(|d| {
          let explicit_id = d
            .explicit_index
            .and_then(|idx| gantt.dependencies.get(idx))
            .and_then(|raw| raw.id.as_deref());
          (
            explicit_id,
            d.from.as_str(),
            d.to.as_str(),
            d.label.as_deref(),
          )
        })
        .collect();
      build_compound_outline("Tasks", "Dependencies", &groups, &nodes, &edges)
    }
  }
}

fn build_compound_outline(
  node_bucket: &str,
  edge_bucket: &str,
  groups: &[(&str, &str, Option<&str>)],
  nodes: &[(&str, &str, Option<&str>)],
  edges: &[(Option<&str>, &str, &str, Option<&str>)],
) -> Vec<OutlineEntry> {
  let mut roots = Vec::new();
  let mut children_by_parent: HashMap<Option<&str>, Vec<(&str, &str)>> = HashMap::new();
  for &(id, title, parent) in groups {
    children_by_parent
      .entry(parent)
      .or_default()
      .push((id, title));
  }

  fn walk_group(
    id: &str,
    title: &str,
    children_by_parent: &HashMap<Option<&str>, Vec<(&str, &str)>>,
    nodes: &[(&str, &str, Option<&str>)],
  ) -> OutlineEntry {
    let mut children: Vec<OutlineEntry> = children_by_parent
      .get(&Some(id))
      .into_iter()
      .flatten()
      .map(|&(cid, ctitle)| walk_group(cid, ctitle, children_by_parent, nodes))
      .collect();
    for &(nid, nlabel, ng) in nodes {
      if ng == Some(id) {
        children.push(OutlineEntry {
          id: nid.to_owned(),
          label: nlabel.replace('\n', " "),
          detail: Some(nid.to_owned()),
          kind: EntityKind::Node,
          children: Vec::new(),
        });
      }
    }
    OutlineEntry {
      id: id.to_owned(),
      label: title.replace('\n', " "),
      detail: Some(id.to_owned()),
      kind: EntityKind::Group,
      children,
    }
  }

  for &(gid, gtitle) in children_by_parent.get(&None).into_iter().flatten() {
    roots.push(walk_group(gid, gtitle, &children_by_parent, nodes));
  }

  let ungrouped: Vec<OutlineEntry> = nodes
    .iter()
    .filter(|(_, _, g)| g.is_none())
    .map(|&(nid, nlabel, _)| OutlineEntry {
      id: nid.to_owned(),
      label: nlabel.replace('\n', " "),
      detail: Some(nid.to_owned()),
      kind: EntityKind::Node,
      children: Vec::new(),
    })
    .collect();
  if !ungrouped.is_empty() {
    roots.push(OutlineEntry {
      id: "__ungrouped".to_owned(),
      label: format!("{node_bucket} ({})", ungrouped.len()),
      detail: None,
      kind: EntityKind::Group,
      children: ungrouped,
    });
  }

  if !edges.is_empty() {
    let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
    let edge_items: Vec<OutlineEntry> = edges
      .iter()
      .map(|&(eid, from, to, label)| {
        let count = pair_counts.entry((from, to)).or_insert(0);
        let occ = *count;
        *count += 1;
        let key = deterministic_edge_key(eid, from, to, occ);
        OutlineEntry {
          id: key.clone(),
          label: label
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("{from} → {to}")),
          detail: Some(key),
          kind: EntityKind::Edge,
          children: Vec::new(),
        }
      })
      .collect();
    roots.push(OutlineEntry {
      id: "__edges".to_owned(),
      label: format!("{edge_bucket} ({})", edge_items.len()),
      detail: None,
      kind: EntityKind::Group,
      children: edge_items,
    });
  }

  roots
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
        let occ = if m.id.is_some() {
          0
        } else {
          let count = pair_counts
            .entry((m.from.as_str(), m.to.as_str()))
            .or_insert(0);
          let cur = *count;
          *count += 1;
          cur
        };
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
  group: &specdraw_core::ir::FlowGroup,
  children_by_parent: &HashMap<Option<&str>, Vec<&specdraw_core::ir::FlowGroup>>,
  nodes: &[specdraw_core::ir::FlowNode],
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
    DiagramKind::Class => "class",
    DiagramKind::Er => "er",
    DiagramKind::State => "state",
    DiagramKind::C4 => "c4",
    DiagramKind::Gantt => "gantt",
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

/// Filters an outline tree recursively by case-insensitive substring match on label/id/detail.
#[must_use]
pub fn filter_outline(entries: &[OutlineEntry], query: &str) -> Vec<OutlineEntry> {
  let q = query.trim().to_lowercase();
  if q.is_empty() {
    return entries.to_vec();
  }
  let mut out = Vec::new();
  for entry in entries {
    let filtered_children = filter_outline(&entry.children, &q);
    let self_matches = entry.label.to_lowercase().contains(&q)
      || entry.id.to_lowercase().contains(&q)
      || entry
        .detail
        .as_deref()
        .is_some_and(|d| d.to_lowercase().contains(&q));
    if self_matches || !filtered_children.is_empty() {
      let mut copy = entry.clone();
      copy.children = if self_matches && filtered_children.is_empty() {
        entry.children.clone()
      } else {
        filtered_children
      };
      out.push(copy);
    }
  }
  out
}

fn camera_from_doc(doc: &Document) -> ViewportCamera {
  doc
    .overrides
    .viewport
    .as_ref()
    .map_or_else(ViewportCamera::default, |vp| {
      ViewportCamera::new(vp.zoom, vp.pan_x, vp.pan_y)
    })
}

/// Builds a synthetic `node_count`-node multi-layer architecture document used to
/// verify 500-node stress rendering, drag overrides, and Undo/Redo performance.
#[must_use]
pub fn build_stress_arch_document(node_count: usize) -> Document {
  use specdraw_core::ir::{
    ArchDiagram, ArchEdge, ArchLayer, ArchNode, ArchShape, CanvasConfig, EdgeKind, Meta,
    ThemeConfig, Tone, default_ir_version,
  };

  let nodes_per_row = 5usize;
  let rows_per_layer = 5usize;
  let nodes_per_layer = nodes_per_row * rows_per_layer;
  let layer_count = node_count.div_ceil(nodes_per_layer).max(1);
  let tones = [
    Tone::Blue,
    Tone::Purple,
    Tone::Green,
    Tone::Teal,
    Tone::Amber,
  ];

  let mut layers = Vec::with_capacity(layer_count);
  let mut edges = Vec::new();
  let mut created = 0usize;

  for li in 0..layer_count {
    let mut nodes = Vec::new();
    for ri in 0..rows_per_layer {
      for ci in 0..nodes_per_row {
        if created >= node_count {
          break;
        }
        let id = format!("n_{created:04}");
        nodes.push(ArchNode {
          id: id.clone(),
          title: format!("Service {created:03}"),
          subtitle: None,
          shape: ArchShape::Card,
          icon: None,
          row: ri as u8,
          col: Some(0.2 + (ci as f32) * 2.3),
          span: Some(2.1),
          featured: false,
          dashed: false,
          enclose: Vec::new(),
        });
        if created > 0 && created.is_multiple_of(10) {
          edges.push(ArchEdge {
            id: Some(format!("e_{created:04}")),
            from: format!("n_{:04}", created - 1),
            to: id,
            label: None,
            kind: EdgeKind::Normal,
            step: None,
            bidirectional: false,
            via: None,
            from_side: None,
            to_side: None,
            corridor: None,
            tone: None,
            color: None,
            animated: None,
            line_style: None,
            start_marker: None,
            end_marker: None,
          });
        }
        created += 1;
      }
    }
    layers.push(ArchLayer {
      id: format!("layer_{li:02}"),
      name: format!("Layer {li:02}"),
      tone: tones[li % tones.len()],
      height_weight: 1.0,
      nodes,
    });
  }

  Document {
    version: default_ir_version(),
    meta: Meta {
      slug: format!("stress-{node_count}"),
      title: format!("Stress Benchmark ({node_count} Nodes)"),
      subtitle: Some("Automated 500-node Desktop Studio stress verification".to_owned()),
      domain: None,
      stack: String::new(),
      caption: None,
      alt: None,
      forbidden: Vec::new(),
    },
    theme: ThemeConfig::default(),
    canvas: CanvasConfig {
      width: Some(1440),
      height: None,
      padding: 36,
    },
    diagram: Diagram::Arch(ArchDiagram {
      layers,
      edges,
      legend: Vec::new(),
    }),
    overrides: Overrides::default(),
  }
}
