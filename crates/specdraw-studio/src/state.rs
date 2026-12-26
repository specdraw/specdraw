//! Pure, UI-independent Studio workspace state, outline builder, file I/O,
//! external reload reconciliation, and entity geometry lookup.
//!
//! Keeping all document/layout/override state in a pure Rust module makes every
//! workflow deterministically unit-testable without requiring a live WebView.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use specdraw_core::diagnostics::{Diagnostic, DiagnosticCode, ValidationReport};
use specdraw_core::geometry::{Point, Rect, snap_to_grid};
use specdraw_core::import::{MermaidImportOptions, import_mermaid};
use specdraw_core::ir::{
  ArchEdge, ArchLayer, ArchNode, ArchShape, Cardinality, ClassMember, ClassNode, ClassRelation,
  ClassRelationKind, ClassStereotype, Diagram, DiagramKind, Document, EdgeKind, EdgeLineStyle,
  EdgeMarker, EdgeOverride, ErColumn, ErEntity, ErKeyKind, ErRelation, FlowDirection, FlowEdge,
  FlowNode, FlowShape, MessageKind, MindmapLayout, MindmapNode, MindmapRelation, MindmapSide,
  NodeOverride, Overrides, Participant, ParticipantKind, SeqEvent, SeqMessage, Side, StateKind,
  StateNode, StateTransition, ThemeConfig, ThemePreset, ThemeTokens, Tone, ViewportState,
  Visibility, Waypoint, deterministic_edge_key, normalize_hex_color,
};
use specdraw_core::render::{Engine, RenderTarget, RenderedDiagram, RgbaImage};
use specdraw_core::theme::ResolvedTheme;

use crate::i18n::{self, UiLocale};
use crate::viewport::{PeerNodeBox, ViewportCamera};

const SAMPLE_ARCH_YAML: &str = include_str!("../../../fixtures/arch-engine.specdraw.yaml");
const SAMPLE_MINDMAP_YAML: &str = include_str!("../../../fixtures/mindmap-roadmap.specdraw.yaml");
const SAMPLE_SEQUENCE_YAML: &str =
  include_str!("../../../fixtures/sequence-self-heal.specdraw.yaml");
const SAMPLE_FLOWCHART_YAML: &str =
  include_str!("../../../fixtures/flowchart-ecommerce.specdraw.yaml");
const SAMPLE_CLASS_YAML: &str = include_str!("../../../fixtures/class-order-domain.specdraw.yaml");
const SAMPLE_ER_YAML: &str = include_str!("../../../fixtures/er-saas-billing.specdraw.yaml");
const SAMPLE_STATE_YAML: &str =
  include_str!("../../../fixtures/state-order-lifecycle.specdraw.yaml");

/// Built-in golden fixture samples bundled into Desktop Studio for instant exploration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuiltInSample {
  Arch,
  Mindmap,
  Sequence,
  Flowchart,
  Class,
  Er,
  State,
}

impl BuiltInSample {
  /// All 7 built-in diagram samples in canonical order.
  pub const ALL: [Self; 7] = [
    Self::Arch,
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
}

/// Target compartment when adding, editing, or removing a UML class member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassMemberSlot {
  Attribute,
  Method,
}

/// Document-level layout control state exposed in the Studio Document Inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagramLayoutConfig {
  Direction(FlowDirection),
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

/// Configuration for exporting SVG / PNG / PDF artifacts from Desktop Studio.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportOptions {
  pub output_dir: PathBuf,
  pub svg: bool,
  pub png: bool,
  pub pdf: bool,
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
}

impl SingleExportFormat {
  #[must_use]
  pub const fn extension(self) -> &'static str {
    match self {
      Self::Svg => "svg",
      Self::Png => "png",
      Self::Pdf => "pdf",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Svg => "SVG",
      Self::Png => "PNG",
      Self::Pdf => "PDF",
    }
  }

  #[must_use]
  pub const fn filter_name(self) -> &'static str {
    match self {
      Self::Svg => "Scalable Vector Graphics (.svg)",
      Self::Png => "Portable Network Graphics (.png)",
      Self::Pdf => "Vector PDF Document (.pdf)",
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
  pub last_saved_hash: Option<u64>,
  pub selected: Option<EntitySelection>,
  /// Ordered, deduplicated set of selected semantic node IDs for multi-select operations.
  pub multi_selected_nodes: Vec<String>,
  pub outline: Vec<OutlineEntry>,
  pub camera: ViewportCamera,
  pub history: HistoryStack,
  pending_history_before: Option<(Document, String)>,
  pub reload_count: usize,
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

  /// Parses and renders an in-memory YAML/JSON IR string.
  pub fn from_source_str(raw: &str, file_path: Option<PathBuf>) -> Result<Self, String> {
    let doc = Document::parse(raw).map_err(|e| e.to_string())?;
    let mut engine = Engine::bundled();
    let rendered = engine
      .render_with_target(&doc, RenderTarget::BrowserOnly)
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
      last_saved_hash: None,
      selected: None,
      multi_selected_nodes: Vec::new(),
      outline,
      camera,
      history: HistoryStack::default(),
      pending_history_before: None,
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
    let rendered = self
      .engine
      .render_with_target(&doc, RenderTarget::BrowserOnly)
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
    self.dirty = false;
    self.parse_error = None;
    self.selected = None;
    self.multi_selected_nodes.clear();
    Ok(())
  }

  /// Re-renders `self.doc`, compensates camera pan for any left/top SVG origin expansion
  /// so untouched nodes stay stationary on screen, updates `self.raw_source`, and
  /// rebuilds the outline tree.
  pub fn rerender_from_doc(&mut self, mark_dirty: bool) -> Result<(), String> {
    let prev_origin_x = self.rendered.scene.origin_shift_x;
    let prev_origin_y = self.rendered.scene.origin_shift_y;
    let rendered = self
      .engine
      .render_with_target(&self.doc, RenderTarget::BrowserOnly)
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
        let msg = err.to_string();
        self.parse_error = Some(msg.clone());
        return Err(msg);
      }
    };

    if incoming == self.doc {
      self.parse_error = None;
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

  /// Imports a supported Mermaid diagram (`flowchart`/`graph`, `sequenceDiagram`,
  /// `mindmap`, `classDiagram`, `erDiagram`, or `stateDiagram-v2`) into the active
  /// workspace, preserving Undo history and returning any non-fatal warning count.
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
    self.flush_pending_history();
    let opts = MermaidImportOptions {
      title: None,
      slug: None,
      theme: self.doc.theme.preset,
      enhance,
    };
    let imported = import_mermaid(mermaid_src, &opts).map_err(|e| e.to_string())?;
    let rendered = self
      .engine
      .render_with_target(&imported.document, RenderTarget::BrowserOnly)
      .map_err(|e| e.to_string())?;
    let serialized = serialize_doc(&imported.document, self.format)?;
    let warning_count = imported.warnings.len();

    let before = self.doc.clone();
    self.outline = build_outline(&imported.document);
    self.doc = imported.document;
    self.rendered = rendered;
    self.raw_source = serialized;
    self.parse_error = None;
    self.active_sample = None;
    self.file_path = None;
    self.last_saved_hash = None;
    self.selected = None;
    self.dirty = true;
    let label = if enhance {
      "Import Mermaid (Enhanced)"
    } else {
      "Import Mermaid"
    };
    self.history.push(before, label);
    Ok(warning_count)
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

  /// Commits a discrete node drag delta (from `pointerup`) into `overrides.nodes[node_id]`
  /// (locking `dy = 0` for `sequence` participants) and records an Undo snapshot.
  pub fn commit_node_drag(&mut self, node_id: &str, dx: f64, dy: f64) -> Result<bool, String> {
    self.flush_pending_history();
    if !dx.is_finite() || !dy.is_finite() {
      return Ok(false);
    }
    let clean_dx = dx.round();
    let clean_dy = if self.doc.kind() == DiagramKind::Sequence {
      0.0
    } else {
      dy.round()
    };
    if clean_dx == 0.0 && clean_dy == 0.0 {
      return Ok(false);
    }
    let before = self.doc.clone();
    let is_seq = self.doc.kind() == DiagramKind::Sequence;
    let entry = self
      .doc
      .overrides
      .nodes
      .entry(node_id.to_owned())
      .or_default();
    apply_node_delta(entry, clean_dx, clean_dy, is_seq);
    if is_empty_node_override(entry) {
      self.doc.overrides.nodes.remove(node_id);
    }
    self.selected = Some(EntitySelection {
      id: node_id.to_owned(),
      kind: EntityKind::Node,
    });
    self.multi_selected_nodes = vec![node_id.to_owned()];
    self.rerender_from_doc(true)?;
    self.history.push(
      before,
      format!("Move {node_id} ({clean_dx:+.0}, {clean_dy:+.0})"),
    );
    Ok(true)
  }

  /// Replaces the active selection with a single entity (syncing `multi_selected_nodes`).
  pub fn set_single_selection(&mut self, sel: Option<EntitySelection>) {
    self.multi_selected_nodes = match &sel {
      Some(s) if s.kind == EntityKind::Node => vec![s.id.clone()],
      _ => Vec::new(),
    };
    self.selected = sel;
  }

  /// Toggles `node_id` in or out of `multi_selected_nodes` (`Shift+Click`).
  pub fn toggle_node_in_selection(&mut self, node_id: &str) {
    if self.multi_selected_nodes.is_empty()
      && let Some(ref cur) = self.selected
      && cur.kind == EntityKind::Node
    {
      self.multi_selected_nodes.push(cur.id.clone());
    }
    if let Some(pos) = self
      .multi_selected_nodes
      .iter()
      .position(|id| id == node_id)
    {
      self.multi_selected_nodes.remove(pos);
      self.selected = self.multi_selected_nodes.last().map(|id| EntitySelection {
        id: id.clone(),
        kind: EntityKind::Node,
      });
    } else {
      self.multi_selected_nodes.push(node_id.to_owned());
      self.selected = Some(EntitySelection {
        id: node_id.to_owned(),
        kind: EntityKind::Node,
      });
    }
  }

  /// Sets `multi_selected_nodes` from a marquee box or `⌘A` selection (deduplicated & validated).
  pub fn set_multi_node_selection(&mut self, ids: Vec<String>) {
    let valid: HashSet<String> = self
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();
    let mut clean = Vec::new();
    for id in ids {
      if valid.contains(&id) && !clean.contains(&id) {
        clean.push(id);
      }
    }
    self.selected = clean.first().map(|id| EntitySelection {
      id: id.clone(),
      kind: EntityKind::Node,
    });
    self.multi_selected_nodes = clean;
  }

  /// Selects all movable semantic nodes in the active diagram (`⌘A`).
  pub fn select_all_nodes(&mut self) -> usize {
    let ids: Vec<String> = self
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();
    let count = ids.len();
    self.set_multi_node_selection(ids);
    count
  }

  /// Commits a batch `(dx, dy)` drag across multiple nodes in ONE atomic Undo entry.
  pub fn commit_nodes_move(
    &mut self,
    node_ids: &[String],
    dx: f64,
    dy: f64,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    if !dx.is_finite() || !dy.is_finite() || node_ids.is_empty() {
      return Ok(false);
    }
    let clean_dx = dx.round();
    let clean_dy = if self.doc.kind() == DiagramKind::Sequence {
      0.0
    } else {
      dy.round()
    };
    if clean_dx == 0.0 && clean_dy == 0.0 {
      return Ok(false);
    }
    let mut unique = Vec::new();
    for id in node_ids {
      if !unique.contains(id) {
        unique.push(id.clone());
      }
    }
    let before = self.doc.clone();
    let is_seq = self.doc.kind() == DiagramKind::Sequence;
    for id in &unique {
      let entry = self.doc.overrides.nodes.entry(id.clone()).or_default();
      apply_node_delta(entry, clean_dx, clean_dy, is_seq);
      if is_empty_node_override(entry) {
        self.doc.overrides.nodes.remove(id);
      }
    }
    self.set_multi_node_selection(unique.clone());
    self.rerender_from_doc(true)?;
    self.history.push(
      before,
      format!(
        "Move {} nodes ({clean_dx:+.0}, {clean_dy:+.0})",
        unique.len()
      ),
    );
    Ok(true)
  }

  /// Batch-applies or clears a semantic color tone across `node_ids` in ONE atomic Undo entry.
  pub fn set_multi_node_tone(
    &mut self,
    node_ids: &[String],
    tone: Option<Tone>,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    if node_ids.is_empty() {
      return Ok(false);
    }
    let before = self.doc.clone();
    for id in node_ids {
      let entry = self.doc.overrides.nodes.entry(id.clone()).or_default();
      entry.tone = tone;
      if is_empty_node_override(entry) {
        self.doc.overrides.nodes.remove(id);
      }
    }
    if self.doc == before {
      return Ok(false);
    }
    self.rerender_from_doc(true)?;
    self
      .history
      .push(before, format!("Set Tone on {} nodes", node_ids.len()));
    Ok(true)
  }

  /// Batch-clears node overrides for all `node_ids` in ONE atomic Undo entry.
  pub fn reset_multi_node_overrides(&mut self, node_ids: &[String]) -> Result<bool, String> {
    self.flush_pending_history();
    let before = self.doc.clone();
    let mut removed = false;
    for id in node_ids {
      if self.doc.overrides.nodes.remove(id).is_some() {
        removed = true;
      }
    }
    if !removed {
      return Ok(false);
    }
    self.rerender_from_doc(true)?;
    self.history.push(
      before,
      format!("Reset Overrides ({} nodes)", node_ids.len()),
    );
    Ok(true)
  }

  /// Aligns `multi_selected_nodes` (`>= 2`) along one of 6 geometric axes in ONE atomic Undo entry.
  pub fn align_selected_nodes(&mut self, kind: NodeAlignKind) -> Result<bool, String> {
    self.flush_pending_history();
    if self.doc.kind() == DiagramKind::Sequence
      && matches!(
        kind,
        NodeAlignKind::Top | NodeAlignKind::MiddleY | NodeAlignKind::Bottom
      )
    {
      return Err(
        "Sequence participants align horizontally only (lifeline Y is fixed).".to_owned(),
      );
    }

    let items: Vec<(String, Rect)> = self
      .multi_selected_nodes
      .iter()
      .filter_map(|id| self.entity_bounds(id).map(|r| (id.clone(), r)))
      .collect();
    if items.len() < 2 {
      return Err("Select at least 2 nodes to align.".to_owned());
    }

    let min_x = items.iter().map(|(_, r)| r.x).fold(f64::INFINITY, f64::min);
    let max_r = items
      .iter()
      .map(|(_, r)| r.right())
      .fold(f64::NEG_INFINITY, f64::max);
    let min_y = items.iter().map(|(_, r)| r.y).fold(f64::INFINITY, f64::min);
    let max_b = items
      .iter()
      .map(|(_, r)| r.bottom())
      .fold(f64::NEG_INFINITY, f64::max);
    let center_x = (min_x + max_r) * 0.5;
    let middle_y = (min_y + max_b) * 0.5;

    let before = self.doc.clone();
    let is_seq = self.doc.kind() == DiagramKind::Sequence;
    let mut changed = false;
    for (id, rect) in &items {
      let (dx, dy) = match kind {
        NodeAlignKind::Left => ((min_x - rect.x).round(), 0.0),
        NodeAlignKind::CenterX => ((center_x - rect.center_x()).round(), 0.0),
        NodeAlignKind::Right => ((max_r - rect.right()).round(), 0.0),
        NodeAlignKind::Top => (0.0, (min_y - rect.y).round()),
        NodeAlignKind::MiddleY => (0.0, (middle_y - rect.center_y()).round()),
        NodeAlignKind::Bottom => (0.0, (max_b - rect.bottom()).round()),
      };
      if dx != 0.0 || dy != 0.0 {
        let entry = self.doc.overrides.nodes.entry(id.clone()).or_default();
        apply_node_delta(entry, dx, dy, is_seq);
        if is_empty_node_override(entry) {
          self.doc.overrides.nodes.remove(id);
        }
        changed = true;
      }
    }

    if !changed {
      return Ok(false);
    }
    self.rerender_from_doc(true)?;
    self
      .history
      .push(before, format!("{} ({} nodes)", kind.label(), items.len()));
    Ok(true)
  }

  /// Distributes `multi_selected_nodes` (`>= 3`) with equal spacing between outer
  /// endpoints along `axis` in ONE atomic Undo entry.
  pub fn distribute_selected_nodes(&mut self, axis: NodeDistributeAxis) -> Result<bool, String> {
    self.flush_pending_history();
    if self.doc.kind() == DiagramKind::Sequence && axis == NodeDistributeAxis::Vertical {
      return Err(
        "Sequence participants can only be distributed horizontally (lifeline Y is fixed)."
          .to_owned(),
      );
    }

    let mut items: Vec<(String, Rect)> = self
      .multi_selected_nodes
      .iter()
      .filter_map(|id| self.entity_bounds(id).map(|r| (id.clone(), r)))
      .collect();
    if items.len() < 3 {
      return Err("Select at least 3 nodes to distribute.".to_owned());
    }

    match axis {
      NodeDistributeAxis::Horizontal => {
        items.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
      }
      NodeDistributeAxis::Vertical => {
        items.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
      }
    }

    let n = items.len();
    let before = self.doc.clone();
    let mut changed = false;

    match axis {
      NodeDistributeAxis::Horizontal => {
        let first_x = items[0].1.x;
        let last_right = items[n - 1].1.right();
        let total_w: f64 = items.iter().map(|(_, r)| r.w).sum();
        let gap = ((last_right - first_x) - total_w) / ((n - 1) as f64);
        let mut cursor = first_x;
        let is_seq = self.doc.kind() == DiagramKind::Sequence;
        for (id, rect) in &items {
          let dx = (cursor - rect.x).round();
          if dx != 0.0 {
            let entry = self.doc.overrides.nodes.entry(id.clone()).or_default();
            apply_node_delta(entry, dx, 0.0, is_seq);
            if is_empty_node_override(entry) {
              self.doc.overrides.nodes.remove(id);
            }
            changed = true;
          }
          cursor += rect.w + gap;
        }
      }
      NodeDistributeAxis::Vertical => {
        let first_y = items[0].1.y;
        let last_bottom = items[n - 1].1.bottom();
        let total_h: f64 = items.iter().map(|(_, r)| r.h).sum();
        let gap = ((last_bottom - first_y) - total_h) / ((n - 1) as f64);
        let mut cursor = first_y;
        for (id, rect) in &items {
          let dy = (cursor - rect.y).round();
          if dy != 0.0 {
            let entry = self.doc.overrides.nodes.entry(id.clone()).or_default();
            apply_node_delta(entry, 0.0, dy, false);
            if is_empty_node_override(entry) {
              self.doc.overrides.nodes.remove(id);
            }
            changed = true;
          }
          cursor += rect.h + gap;
        }
      }
    }

    if !changed {
      return Ok(false);
    }
    self.rerender_from_doc(true)?;
    self
      .history
      .push(before, format!("{} ({n} nodes)", axis.label()));
    Ok(true)
  }

  /// Safely batch-deletes selected nodes in ONE atomic Undo snapshot while enforcing
  /// per-kind minimum structure invariants and pruning incident edges/overrides.
  pub fn delete_multi_nodes(&mut self, node_ids: &[String]) -> Result<usize, String> {
    self.flush_pending_history();
    if node_ids.is_empty() {
      return Err("No nodes selected to delete.".to_owned());
    }
    let before = self.doc.clone();
    self.pin_all_node_positions(true);
    let targets: Vec<String> = node_ids.to_vec();
    let mut deleted_count = 0usize;
    let saved_history_len = self.history.undo_len();

    for id in &targets {
      let sel = EntitySelection {
        id: id.clone(),
        kind: EntityKind::Node,
      };
      if self.can_delete_entity(&sel) && self.delete_entity(&sel).is_ok() {
        deleted_count += 1;
      }
    }

    if deleted_count == 0 {
      self.doc = before;
      return Err(
        "Selected nodes cannot be deleted without violating diagram minimums.".to_owned(),
      );
    }

    self.history.truncate_undo_to(saved_history_len);
    self
      .history
      .push(before, format!("Delete {deleted_count} nodes"));
    self.selected = None;
    self.multi_selected_nodes.clear();
    Ok(deleted_count)
  }

  /// Live-previews a node override change (e.g. while typing in a `NumberInput`)
  /// without pushing per-keystroke Undo entries. Captures the pre-edit baseline
  /// once so [`commit_node_override`](Self::commit_node_override) records a single
  /// atomic Undo snapshot.
  pub fn preview_node_override(&mut self, node_id: &str, next: NodeOverride) -> Result<(), String> {
    self.capture_pending_history(format!("Edit node {node_id}"));
    self.set_node_override(node_id, next, false)
  }

  /// Commits a node override edit (e.g. from `NumberInput::on_value_commit`),
  /// recording at most one Undo snapshot back to the pre-preview baseline.
  pub fn commit_node_override(&mut self, node_id: &str, next: NodeOverride) -> Result<(), String> {
    let label = format!("Edit node {node_id}");
    let baseline = match self.pending_history_before.take() {
      Some((prev, prev_label)) if prev_label == label => prev,
      Some((prev, prev_label)) => {
        if prev != self.doc {
          self.history.push(prev, prev_label);
        }
        self.doc.clone()
      }
      None => self.doc.clone(),
    };
    self.set_node_override(node_id, next, false)?;
    if self.doc != baseline {
      self.history.push(baseline, label);
    }
    Ok(())
  }

  /// Replaces a node's visual override entry (used by the Inspector controls) with Undo support.
  pub fn set_node_override(
    &mut self,
    node_id: &str,
    next: NodeOverride,
    record_history: bool,
  ) -> Result<(), String> {
    if record_history {
      self.flush_pending_history();
    }
    let before = self.doc.clone();
    if is_empty_node_override(&next) {
      self.doc.overrides.nodes.remove(node_id);
    } else {
      self.doc.overrides.nodes.insert(node_id.to_owned(), next);
    }
    if self.doc == before {
      return Ok(());
    }
    self.rerender_from_doc(true)?;
    if record_history {
      self.history.push(before, format!("Edit node {node_id}"));
    }
    Ok(())
  }

  /// Resets a single node's override back to pure semantic layout.
  pub fn reset_node_override(&mut self, node_id: &str) -> Result<bool, String> {
    self.flush_pending_history();
    if !self.doc.overrides.nodes.contains_key(node_id) {
      return Ok(false);
    }
    let before = self.doc.clone();
    self.doc.overrides.nodes.remove(node_id);
    self.rerender_from_doc(true)?;
    self.history.push(before, format!("Reset node {node_id}"));
    Ok(true)
  }

  /// Toggles `overrides.nodes[node_id].collapsed` (for mindmap subtrees) with Undo support.
  pub fn toggle_node_collapsed(&mut self, node_id: &str) -> Result<bool, String> {
    let current = self
      .doc
      .overrides
      .nodes
      .get(node_id)
      .and_then(|o| o.collapsed)
      .unwrap_or(false);
    let next_collapsed = !current;
    let mut ov = self
      .doc
      .overrides
      .nodes
      .get(node_id)
      .cloned()
      .unwrap_or_default();
    ov.collapsed = if next_collapsed { Some(true) } else { None };
    self.set_node_override(node_id, ov, true)?;
    Ok(next_collapsed)
  }

  /// Live-previews an edge override change without pushing per-keystroke Undo entries.
  pub fn preview_edge_override(
    &mut self,
    edge_key: &str,
    next: EdgeOverride,
  ) -> Result<(), String> {
    self.capture_pending_history(format!("Edit edge {edge_key}"));
    self.set_edge_override(edge_key, next, false)
  }

  /// Commits an edge override edit, recording at most one Undo snapshot back to
  /// the pre-preview baseline.
  pub fn commit_edge_override(&mut self, edge_key: &str, next: EdgeOverride) -> Result<(), String> {
    let label = format!("Edit edge {edge_key}");
    let baseline = match self.pending_history_before.take() {
      Some((prev, prev_label)) if prev_label == label => prev,
      Some((prev, prev_label)) => {
        if prev != self.doc {
          self.history.push(prev, prev_label);
        }
        self.doc.clone()
      }
      None => self.doc.clone(),
    };
    self.set_edge_override(edge_key, next, false)?;
    if self.doc != baseline {
      self.history.push(baseline, label);
    }
    Ok(())
  }

  /// Replaces an edge's visual override entry (port sides, corridor, label offset) with Undo support.
  pub fn set_edge_override(
    &mut self,
    edge_key: &str,
    next: EdgeOverride,
    record_history: bool,
  ) -> Result<(), String> {
    if record_history {
      self.flush_pending_history();
    }
    let before = self.doc.clone();
    if is_empty_edge_override(&next) {
      self.doc.overrides.edges.remove(edge_key);
    } else {
      self.doc.overrides.edges.insert(edge_key.to_owned(), next);
    }
    if self.doc == before {
      return Ok(());
    }
    self.rerender_from_doc(true)?;
    if record_history {
      self.history.push(before, format!("Edit edge {edge_key}"));
    }
    Ok(())
  }

  /// Commits explicit SVG-space edge waypoints (from `viewport.js` handle drag or
  /// double-click delete) into `overrides.edges[edge_key].waypoints`, converting out of
  /// the current `origin_shift` back into pre-expansion canvas coordinates with Undo support.
  pub fn commit_edge_waypoints(
    &mut self,
    edge_key: &str,
    svg_waypoints: &[(f64, f64)],
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let ox = self.rendered.scene.origin_shift_x;
    let oy = self.rendered.scene.origin_shift_y;
    let base_waypoints: Vec<Waypoint> = svg_waypoints
      .iter()
      .filter(|(x, y)| x.is_finite() && y.is_finite())
      .map(|(x, y)| Waypoint {
        x: (x - ox).round(),
        y: (y - oy).round(),
      })
      .collect();

    let before = self.doc.clone();
    let mut ov = self
      .doc
      .overrides
      .edges
      .get(edge_key)
      .cloned()
      .unwrap_or_default();
    if ov.waypoints == base_waypoints {
      return Ok(false);
    }
    let cleared = base_waypoints.is_empty();
    ov.waypoints = base_waypoints;
    if is_empty_edge_override(&ov) {
      self.doc.overrides.edges.remove(edge_key);
    } else {
      self.doc.overrides.edges.insert(edge_key.to_owned(), ov);
    }
    self.selected = Some(EntitySelection {
      id: edge_key.to_owned(),
      kind: EntityKind::Edge,
    });
    self.rerender_from_doc(true)?;
    let label = if cleared {
      format!("Clear waypoints {edge_key}")
    } else {
      format!("Edit waypoints {edge_key}")
    };
    self.history.push(before, label);
    Ok(true)
  }

  /// Clears manual waypoints on a single edge while preserving its other overrides.
  pub fn clear_edge_waypoints(&mut self, edge_key: &str) -> Result<bool, String> {
    let has_wps = self
      .doc
      .overrides
      .edges
      .get(edge_key)
      .is_some_and(|o| !o.waypoints.is_empty());
    if !has_wps {
      return Ok(false);
    }
    self.commit_edge_waypoints(edge_key, &[])
  }

  /// Resets a single edge's routing/label override back to automatic routing.
  pub fn reset_edge_override(&mut self, edge_key: &str) -> Result<bool, String> {
    self.flush_pending_history();
    if !self.doc.overrides.edges.contains_key(edge_key) {
      return Ok(false);
    }
    let before = self.doc.clone();
    self.doc.overrides.edges.remove(edge_key);
    self.rerender_from_doc(true)?;
    self.history.push(before, format!("Reset edge {edge_key}"));
    Ok(true)
  }

  /// Updates the document title (`meta.title`) with atomic Undo/Redo history.
  pub fn set_doc_title(&mut self, next_title: &str) -> Result<bool, String> {
    self.flush_pending_history();
    let trimmed = next_title.trim();
    if trimmed.is_empty() {
      return Err("Document title cannot be empty.".to_owned());
    }
    if self.doc.meta.title == trimmed {
      return Ok(false);
    }
    let before = self.doc.clone();
    self.doc.meta.title = trimmed.to_owned();
    self.rerender_from_doc(true)?;
    self.history.push(before, "Rename document title");
    Ok(true)
  }

  /// Reads the editable display text fields for any selected node, edge, group, or layer
  /// across all 7 diagram kinds.
  #[must_use]
  pub fn entity_text_fields(&self, sel: &EntitySelection) -> Option<EntityTextFields> {
    let (clean_id, eff_kind) = normalize_entity_target(sel);
    match (&self.doc.diagram, eff_kind) {
      (Diagram::Arch(arch), EntityKind::Node) => {
        for layer in &arch.layers {
          if let Some(n) = layer.nodes.iter().find(|n| n.id == clean_id) {
            return Some(EntityTextFields {
              primary_label_title: "Node Title",
              primary: n.title.clone(),
              allow_empty_primary: false,
              secondary_label_title: Some("Subtitle"),
              secondary: n.subtitle.clone(),
            });
          }
        }
        None
      }
      (Diagram::Arch(arch), EntityKind::Layer) => arch
        .layers
        .iter()
        .find(|l| l.id == clean_id)
        .map(|l| EntityTextFields {
          primary_label_title: "Layer Name",
          primary: l.name.clone(),
          allow_empty_primary: false,
          secondary_label_title: None,
          secondary: None,
        }),
      (Diagram::Arch(arch), EntityKind::Edge) => find_edge_by_key(&arch.edges, clean_id, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| EntityTextFields {
        primary_label_title: "Edge Label",
        primary: e.label.clone().unwrap_or_default(),
        allow_empty_primary: true,
        secondary_label_title: None,
        secondary: None,
      }),
      (Diagram::Mindmap(mm), EntityKind::Node) => {
        find_mindmap_node(&mm.root, clean_id).map(|n| EntityTextFields {
          primary_label_title: "Node Title",
          primary: n.title.clone(),
          allow_empty_primary: false,
          secondary_label_title: Some("Note"),
          secondary: n.note.clone(),
        })
      }
      (Diagram::Mindmap(mm), EntityKind::Edge) => find_edge_by_key(&mm.relations, clean_id, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| EntityTextFields {
        primary_label_title: "Relation Label",
        primary: r.label.clone().unwrap_or_default(),
        allow_empty_primary: true,
        secondary_label_title: None,
        secondary: None,
      }),
      (Diagram::Sequence(seq), EntityKind::Node) => seq
        .participants
        .iter()
        .find(|p| p.id == clean_id)
        .map(|p| EntityTextFields {
          primary_label_title: "Participant Label",
          primary: p.label.clone(),
          allow_empty_primary: false,
          secondary_label_title: Some("Subtitle"),
          secondary: p.subtitle.clone(),
        }),
      (Diagram::Sequence(seq), EntityKind::Edge) => {
        let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
        find_seq_message(&seq.events, clean_id, &mut pair_counts).map(|m| EntityTextFields {
          primary_label_title: "Message Label",
          primary: m.label.clone(),
          allow_empty_primary: false,
          secondary_label_title: None,
          secondary: None,
        })
      }
      (Diagram::Flowchart(flow), EntityKind::Node) => flow
        .nodes
        .iter()
        .find(|n| n.id == clean_id)
        .map(|n| EntityTextFields {
          primary_label_title: "Node Label",
          primary: n.label.clone(),
          allow_empty_primary: false,
          secondary_label_title: Some("Subtitle"),
          secondary: n.subtitle.clone(),
        }),
      (Diagram::Flowchart(flow), EntityKind::Group) => flow
        .groups
        .iter()
        .find(|g| g.id == clean_id)
        .map(|g| EntityTextFields {
          primary_label_title: "Group Title",
          primary: g.title.clone(),
          allow_empty_primary: false,
          secondary_label_title: None,
          secondary: None,
        }),
      (Diagram::Flowchart(flow), EntityKind::Edge) => {
        find_edge_by_key(&flow.edges, clean_id, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        })
        .map(|e| EntityTextFields {
          primary_label_title: "Edge Label",
          primary: e.label.clone().unwrap_or_default(),
          allow_empty_primary: true,
          secondary_label_title: None,
          secondary: None,
        })
      }
      (Diagram::Class(cd), EntityKind::Node) => {
        cd.classes
          .iter()
          .find(|c| c.id == clean_id)
          .map(|c| EntityTextFields {
            primary_label_title: "Class Name",
            primary: c.name.clone(),
            allow_empty_primary: false,
            secondary_label_title: None,
            secondary: None,
          })
      }
      (Diagram::Class(cd), EntityKind::Group) => {
        cd.packages
          .iter()
          .find(|p| p.id == clean_id)
          .map(|p| EntityTextFields {
            primary_label_title: "Package Title",
            primary: p.title.clone(),
            allow_empty_primary: false,
            secondary_label_title: None,
            secondary: None,
          })
      }
      (Diagram::Class(cd), EntityKind::Edge) => find_edge_by_key(&cd.relations, clean_id, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| EntityTextFields {
        primary_label_title: "Relation Label",
        primary: r.label.clone().unwrap_or_default(),
        allow_empty_primary: true,
        secondary_label_title: None,
        secondary: None,
      }),
      (Diagram::Er(er), EntityKind::Node) => {
        er.entities
          .iter()
          .find(|e| e.id == clean_id)
          .map(|e| EntityTextFields {
            primary_label_title: "Entity Name",
            primary: e.name.clone(),
            allow_empty_primary: false,
            secondary_label_title: Some("Subtitle"),
            secondary: e.subtitle.clone(),
          })
      }
      (Diagram::Er(er), EntityKind::Group) => {
        er.groups
          .iter()
          .find(|g| g.id == clean_id)
          .map(|g| EntityTextFields {
            primary_label_title: "Group Title",
            primary: g.title.clone(),
            allow_empty_primary: false,
            secondary_label_title: None,
            secondary: None,
          })
      }
      (Diagram::Er(er), EntityKind::Edge) => find_edge_by_key(&er.relations, clean_id, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| EntityTextFields {
        primary_label_title: "Relation Label",
        primary: r.label.clone().unwrap_or_default(),
        allow_empty_primary: true,
        secondary_label_title: None,
        secondary: None,
      }),
      (Diagram::State(sd), EntityKind::Node) => {
        sd.states
          .iter()
          .find(|s| s.id == clean_id)
          .map(|s| EntityTextFields {
            primary_label_title: "State Label",
            primary: s.label.clone(),
            allow_empty_primary: false,
            secondary_label_title: None,
            secondary: None,
          })
      }
      (Diagram::State(sd), EntityKind::Group) => {
        sd.regions
          .iter()
          .find(|r| r.id == clean_id)
          .map(|r| EntityTextFields {
            primary_label_title: "Region Title",
            primary: r.title.clone(),
            allow_empty_primary: false,
            secondary_label_title: None,
            secondary: None,
          })
      }
      (Diagram::State(sd), EntityKind::Edge) => find_edge_by_key(&sd.transitions, clean_id, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .map(|t| EntityTextFields {
        primary_label_title: "Transition Event",
        primary: t.event.clone().unwrap_or_default(),
        allow_empty_primary: true,
        secondary_label_title: Some("Guard"),
        secondary: t.guard.clone(),
      }),
      _ => None,
    }
  }

  /// Renames a node, edge, group, or layer's display text (and optional secondary text)
  /// across all 7 diagram kinds while keeping its stable `id`, edges, and `overrides` intact.
  pub fn rename_entity(
    &mut self,
    sel: &EntitySelection,
    primary: &str,
    secondary: Option<&str>,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let current = self
      .entity_text_fields(sel)
      .ok_or_else(|| format!("Selected entity '{}' is not directly renameable.", sel.id))?;
    let next_primary = primary.trim();
    if !current.allow_empty_primary && next_primary.is_empty() {
      return Err(format!("{} cannot be empty.", current.primary_label_title));
    }
    let next_secondary = secondary
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    let primary_changed = current.primary != next_primary;
    let secondary_changed = current.secondary_label_title.is_some()
      && secondary.is_some()
      && current.secondary != next_secondary;
    if !primary_changed && !secondary_changed {
      return Ok(false);
    }

    let before = self.doc.clone();
    let (clean_id, eff_kind) = normalize_entity_target(sel);
    let opt_primary = (!next_primary.is_empty()).then(|| next_primary.to_owned());

    let updated = match (&mut self.doc.diagram, eff_kind) {
      (Diagram::Arch(arch), EntityKind::Node) => {
        let mut found = false;
        for layer in &mut arch.layers {
          if let Some(n) = layer.nodes.iter_mut().find(|n| n.id == clean_id) {
            n.title = next_primary.to_owned();
            if secondary.is_some() {
              n.subtitle = next_secondary.clone();
            }
            found = true;
            break;
          }
        }
        found
      }
      (Diagram::Arch(arch), EntityKind::Layer) => {
        if let Some(l) = arch.layers.iter_mut().find(|l| l.id == clean_id) {
          l.name = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::Arch(arch), EntityKind::Edge) => {
        if let Some(e) = find_edge_by_key_mut(&mut arch.edges, clean_id, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        }) {
          e.label = opt_primary;
          true
        } else {
          false
        }
      }
      (Diagram::Mindmap(mm), EntityKind::Node) => {
        if let Some(n) = find_mindmap_node_mut(&mut mm.root, clean_id) {
          n.title = next_primary.to_owned();
          if secondary.is_some() {
            n.note = next_secondary.clone();
          }
          true
        } else {
          false
        }
      }
      (Diagram::Mindmap(mm), EntityKind::Edge) => {
        if let Some(r) = find_edge_by_key_mut(&mut mm.relations, clean_id, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) {
          r.label = opt_primary;
          true
        } else {
          false
        }
      }
      (Diagram::Sequence(seq), EntityKind::Node) => {
        if let Some(p) = seq.participants.iter_mut().find(|p| p.id == clean_id) {
          p.label = next_primary.to_owned();
          if secondary.is_some() {
            p.subtitle = next_secondary.clone();
          }
          true
        } else {
          false
        }
      }
      (Diagram::Sequence(seq), EntityKind::Edge) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        if let Some(m) = find_seq_message_mut(&mut seq.events, clean_id, &mut pair_counts) {
          m.label = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::Flowchart(flow), EntityKind::Node) => {
        if let Some(n) = flow.nodes.iter_mut().find(|n| n.id == clean_id) {
          n.label = next_primary.to_owned();
          if secondary.is_some() {
            n.subtitle = next_secondary.clone();
          }
          true
        } else {
          false
        }
      }
      (Diagram::Flowchart(flow), EntityKind::Group) => {
        if let Some(g) = flow.groups.iter_mut().find(|g| g.id == clean_id) {
          g.title = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::Flowchart(flow), EntityKind::Edge) => {
        if let Some(e) = find_edge_by_key_mut(&mut flow.edges, clean_id, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        }) {
          e.label = opt_primary;
          true
        } else {
          false
        }
      }
      (Diagram::Class(cd), EntityKind::Node) => {
        if let Some(c) = cd.classes.iter_mut().find(|c| c.id == clean_id) {
          c.name = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::Class(cd), EntityKind::Group) => {
        if let Some(p) = cd.packages.iter_mut().find(|p| p.id == clean_id) {
          p.title = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::Class(cd), EntityKind::Edge) => {
        if let Some(r) = find_edge_by_key_mut(&mut cd.relations, clean_id, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) {
          r.label = opt_primary;
          true
        } else {
          false
        }
      }
      (Diagram::Er(er), EntityKind::Node) => {
        if let Some(e) = er.entities.iter_mut().find(|e| e.id == clean_id) {
          e.name = next_primary.to_owned();
          if secondary.is_some() {
            e.subtitle = next_secondary.clone();
          }
          true
        } else {
          false
        }
      }
      (Diagram::Er(er), EntityKind::Group) => {
        if let Some(g) = er.groups.iter_mut().find(|g| g.id == clean_id) {
          g.title = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::Er(er), EntityKind::Edge) => {
        if let Some(r) = find_edge_by_key_mut(&mut er.relations, clean_id, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) {
          r.label = opt_primary;
          true
        } else {
          false
        }
      }
      (Diagram::State(sd), EntityKind::Node) => {
        if let Some(s) = sd.states.iter_mut().find(|s| s.id == clean_id) {
          s.label = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::State(sd), EntityKind::Group) => {
        if let Some(r) = sd.regions.iter_mut().find(|r| r.id == clean_id) {
          r.title = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::State(sd), EntityKind::Edge) => {
        if let Some(t) = find_edge_by_key_mut(&mut sd.transitions, clean_id, |t| {
          (t.id.as_deref(), t.from.as_str(), t.to.as_str())
        }) {
          t.event = opt_primary;
          if secondary.is_some() {
            t.guard = next_secondary.clone();
          }
          true
        } else {
          false
        }
      }
      _ => false,
    };

    if !updated {
      self.doc = before;
      return Err(format!("Could not find entity '{}' to rename.", sel.id));
    }

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(before, format!("Rename {}", sel.id));
    Ok(true)
  }

  /// Returns `true` when `sel` refers to a node or edge that can be safely deleted
  /// without violating diagram-level minimum invariants (e.g. mindmap root, last node).
  #[must_use]
  pub fn can_delete_entity(&self, sel: &EntitySelection) -> bool {
    let (clean_id, eff_kind) = normalize_entity_target(sel);
    match (&self.doc.diagram, eff_kind) {
      (Diagram::Arch(arch), EntityKind::Node) => {
        let total: usize = arch.layers.iter().map(|l| l.nodes.len()).sum();
        total > 1
          && arch
            .layers
            .iter()
            .any(|l| l.nodes.iter().any(|n| n.id == clean_id))
      }
      (Diagram::Arch(arch), EntityKind::Edge) => find_edge_by_key(&arch.edges, clean_id, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .is_some(),
      (Diagram::Mindmap(mm), EntityKind::Node) => {
        clean_id != mm.root.id && find_mindmap_node(&mm.root, clean_id).is_some()
      }
      (Diagram::Mindmap(mm), EntityKind::Edge) => find_edge_by_key(&mm.relations, clean_id, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .is_some(),
      (Diagram::Sequence(seq), EntityKind::Node) => {
        seq.participants.len() > 1 && seq.participants.iter().any(|p| p.id == clean_id)
      }
      (Diagram::Sequence(seq), EntityKind::Edge) => {
        let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
        find_seq_message(&seq.events, clean_id, &mut pair_counts).is_some()
      }
      (Diagram::Flowchart(flow), EntityKind::Node) => {
        flow.nodes.len() > 1 && flow.nodes.iter().any(|n| n.id == clean_id)
      }
      (Diagram::Flowchart(flow), EntityKind::Edge) => {
        find_edge_by_key(&flow.edges, clean_id, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        })
        .is_some()
      }
      (Diagram::Class(cd), EntityKind::Node) => {
        cd.classes.len() > 1 && cd.classes.iter().any(|c| c.id == clean_id)
      }
      (Diagram::Class(cd), EntityKind::Edge) => find_edge_by_key(&cd.relations, clean_id, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .is_some(),
      (Diagram::Er(er), EntityKind::Node) => {
        er.entities.len() > 1 && er.entities.iter().any(|e| e.id == clean_id)
      }
      (Diagram::Er(er), EntityKind::Edge) => find_edge_by_key(&er.relations, clean_id, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .is_some(),
      (Diagram::State(sd), EntityKind::Node) => {
        sd.states.len() > 1 && sd.states.iter().any(|s| s.id == clean_id)
      }
      (Diagram::State(sd), EntityKind::Edge) => find_edge_by_key(&sd.transitions, clean_id, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .is_some(),
      _ => false,
    }
  }

  /// Safely deletes a selected node or edge across all 7 diagram kinds, cascade-removing
  /// incident edges/relations and stale `overrides`, with atomic rollback on constraint
  /// violation and single-step `HistoryStack` Undo support.
  pub fn delete_entity(&mut self, sel: &EntitySelection) -> Result<DeleteOutcome, String> {
    self.flush_pending_history();
    let (clean_id_ref, eff_kind) = normalize_entity_target(sel);
    let clean_id = clean_id_ref.to_owned();
    let before = self.doc.clone();
    self.pin_all_node_positions(eff_kind == EntityKind::Node);
    let mut removed_edges = 0usize;

    let deleted = match (&mut self.doc.diagram, eff_kind) {
      (Diagram::Arch(arch), EntityKind::Node) => {
        let total: usize = arch.layers.iter().map(|l| l.nodes.len()).sum();
        if total <= 1 {
          self.doc = before;
          return Err("Cannot delete the last remaining node in the diagram.".to_owned());
        }
        let mut found = false;
        let mut emptied_layers: HashSet<String> = HashSet::new();
        for layer in &mut arch.layers {
          let before_len = layer.nodes.len();
          layer.nodes.retain(|n| n.id != clean_id);
          if layer.nodes.len() < before_len {
            found = true;
          }
          for n in &mut layer.nodes {
            n.enclose.retain(|enc| enc != &clean_id);
          }
          if layer.nodes.is_empty() {
            emptied_layers.insert(format!("layer:{}", layer.id));
          }
        }
        if found {
          arch.layers.retain(|l| !l.nodes.is_empty());
          let prev_edges = arch.edges.len();
          arch.edges.retain(|e| {
            e.from != clean_id
              && e.to != clean_id
              && e.via.as_deref() != Some(clean_id.as_str())
              && !emptied_layers.contains(&e.from)
              && !emptied_layers.contains(&e.to)
          });
          removed_edges = prev_edges - arch.edges.len();
        }
        found
      }
      (Diagram::Arch(arch), EntityKind::Edge) => {
        let removed = remove_edge_by_key(&mut arch.edges, &clean_id, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        });
        if removed {
          removed_edges = 1;
        }
        removed
      }
      (Diagram::Mindmap(mm), EntityKind::Node) => {
        if clean_id == mm.root.id {
          self.doc = before;
          return Err("Cannot delete the root node of a mindmap.".to_owned());
        }
        let mut removed_ids = HashSet::new();
        let found = remove_mindmap_subtree(&mut mm.root, &clean_id, &mut removed_ids);
        if found {
          let prev_rels = mm.relations.len();
          mm.relations
            .retain(|r| !removed_ids.contains(&r.from) && !removed_ids.contains(&r.to));
          removed_edges = prev_rels - mm.relations.len();
        }
        found
      }
      (Diagram::Mindmap(mm), EntityKind::Edge) => {
        let removed = remove_edge_by_key(&mut mm.relations, &clean_id, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        });
        if removed {
          removed_edges = 1;
        }
        removed
      }
      (Diagram::Sequence(seq), EntityKind::Node) => {
        if seq.participants.len() <= 1 {
          self.doc = before;
          return Err("Cannot delete the last remaining participant.".to_owned());
        }
        let before_len = seq.participants.len();
        seq.participants.retain(|p| p.id != clean_id);
        let found = seq.participants.len() < before_len;
        if found {
          removed_edges = prune_seq_events_for_participant(&mut seq.events, &clean_id);
          if seq.events.is_empty() {
            self.doc = before;
            return Err(
              "Cannot delete this participant because no sequence events would remain.".to_owned(),
            );
          }
        }
        found
      }
      (Diagram::Sequence(seq), EntityKind::Edge) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        let removed = remove_seq_message_by_key(&mut seq.events, &clean_id, &mut pair_counts);
        if removed {
          if seq.events.is_empty() {
            self.doc = before;
            return Err("Cannot delete the last remaining event in a sequence diagram.".to_owned());
          }
          removed_edges = 1;
        }
        removed
      }
      (Diagram::Flowchart(flow), EntityKind::Node) => {
        if flow.nodes.len() <= 1 {
          self.doc = before;
          return Err("Cannot delete the last remaining node in the flowchart.".to_owned());
        }
        let before_len = flow.nodes.len();
        flow.nodes.retain(|n| n.id != clean_id);
        let found = flow.nodes.len() < before_len;
        if found {
          let prev_edges = flow.edges.len();
          flow
            .edges
            .retain(|e| e.from != clean_id && e.to != clean_id);
          removed_edges = prev_edges - flow.edges.len();
        }
        found
      }
      (Diagram::Flowchart(flow), EntityKind::Edge) => {
        let removed = remove_edge_by_key(&mut flow.edges, &clean_id, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        });
        if removed {
          removed_edges = 1;
        }
        removed
      }
      (Diagram::Class(cd), EntityKind::Node) => {
        if cd.classes.len() <= 1 {
          self.doc = before;
          return Err("Cannot delete the last remaining class in the diagram.".to_owned());
        }
        let before_len = cd.classes.len();
        cd.classes.retain(|c| c.id != clean_id);
        let found = cd.classes.len() < before_len;
        if found {
          let prev_rels = cd.relations.len();
          cd.relations
            .retain(|r| r.from != clean_id && r.to != clean_id);
          removed_edges = prev_rels - cd.relations.len();
        }
        found
      }
      (Diagram::Class(cd), EntityKind::Edge) => {
        let removed = remove_edge_by_key(&mut cd.relations, &clean_id, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        });
        if removed {
          removed_edges = 1;
        }
        removed
      }
      (Diagram::Er(er), EntityKind::Node) => {
        if er.entities.len() <= 1 {
          self.doc = before;
          return Err("Cannot delete the last remaining entity in the ER diagram.".to_owned());
        }
        let before_len = er.entities.len();
        er.entities.retain(|e| e.id != clean_id);
        let found = er.entities.len() < before_len;
        if found {
          let prev_rels = er.relations.len();
          er.relations
            .retain(|r| r.from != clean_id && r.to != clean_id);
          removed_edges = prev_rels - er.relations.len();
        }
        found
      }
      (Diagram::Er(er), EntityKind::Edge) => {
        let removed = remove_edge_by_key(&mut er.relations, &clean_id, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        });
        if removed {
          removed_edges = 1;
        }
        removed
      }
      (Diagram::State(sd), EntityKind::Node) => {
        if sd.states.len() <= 1 {
          self.doc = before;
          return Err("Cannot delete the last remaining state in the diagram.".to_owned());
        }
        let before_len = sd.states.len();
        sd.states.retain(|s| s.id != clean_id);
        let found = sd.states.len() < before_len;
        if found {
          let prev_tr = sd.transitions.len();
          sd.transitions
            .retain(|t| t.from != clean_id && t.to != clean_id);
          removed_edges = prev_tr - sd.transitions.len();
        }
        found
      }
      (Diagram::State(sd), EntityKind::Edge) => {
        let removed = remove_edge_by_key(&mut sd.transitions, &clean_id, |t| {
          (t.id.as_deref(), t.from.as_str(), t.to.as_str())
        });
        if removed {
          removed_edges = 1;
        }
        removed
      }
      _ => false,
    };

    if !deleted {
      self.doc = before;
      return Err(format!("Selected entity '{}' cannot be deleted.", sel.id));
    }

    // Cascade-clean overrides for the deleted node and any removed edges so zero orphan warnings linger.
    let _ = self.doc.prune_orphan_overrides();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.selected = None;
    self.multi_selected_nodes.clear();
    self
      .history
      .push(before, format!("Delete {} {}", eff_kind.label(), clean_id));
    Ok(DeleteOutcome {
      id: clean_id,
      kind: eff_kind,
      removed_edges,
    })
  }

  /// Returns `(id, label)` pairs for all connectable nodes / participants / classes /
  /// entities / states in the active diagram, used by the Studio "Connect to…" UI.
  #[must_use]
  pub fn connectable_node_options(&self) -> Vec<(String, String)> {
    let mut out = Vec::new();
    match &self.doc.diagram {
      Diagram::Arch(arch) => {
        for layer in &arch.layers {
          for node in &layer.nodes {
            out.push((node.id.clone(), node.title.clone()));
          }
        }
      }
      Diagram::Mindmap(mm) => {
        collect_mindmap_node_options(&mm.root, &mut out);
      }
      Diagram::Sequence(seq) => {
        for p in &seq.participants {
          out.push((p.id.clone(), p.label.clone()));
        }
      }
      Diagram::Flowchart(flow) => {
        for n in &flow.nodes {
          out.push((n.id.clone(), n.label.clone()));
        }
      }
      Diagram::Class(cd) => {
        for c in &cd.classes {
          out.push((c.id.clone(), c.name.clone()));
        }
      }
      Diagram::Er(er) => {
        for e in &er.entities {
          out.push((e.id.clone(), e.name.clone()));
        }
      }
      Diagram::State(sd) => {
        for s in &sd.states {
          out.push((s.id.clone(), s.label.clone()));
        }
      }
    }
    out
  }

  /// Snapshots every semantic node's current pre-expansion top-left canvas coordinate
  /// into `doc.overrides.nodes` so topology edits (deleting/adding/rewiring edges or
  /// adding/deleting nodes) leave all untouched nodes at exact 0.0px delta.
  fn pin_all_node_positions(&mut self, preserve_arch_auto_widths: bool) {
    let valid_ids: HashSet<String> = self
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();
    let is_seq = self.doc.kind() == DiagramKind::Sequence;
    let ox = self.rendered.scene.origin_shift_x;
    let oy = self.rendered.scene.origin_shift_y;
    let mut arch_auto_span_ids: HashSet<String> = HashSet::new();
    if preserve_arch_auto_widths && let Diagram::Arch(arch) = &self.doc.diagram {
      for layer in &arch.layers {
        for n in &layer.nodes {
          if n.span.is_none() && n.enclose.is_empty() {
            arch_auto_span_ids.insert(n.id.clone());
          }
        }
      }
    }
    for node in &self.rendered.scene.nodes {
      if node.is_container || !valid_ids.contains(&node.id) {
        continue;
      }
      let entry = self.doc.overrides.nodes.entry(node.id.clone()).or_default();
      entry.x = Some(node.rect.x - ox);
      entry.dx = 0.0;
      if !is_seq {
        entry.y = Some(node.rect.y - oy);
        entry.dy = 0.0;
      }
      if arch_auto_span_ids.contains(&node.id) && entry.width.is_none() {
        entry.width = Some(node.rect.w);
      }
    }
  }

  /// Returns `true` if any node has pinned `(x, y)` coordinates or non-zero `(dx, dy)`
  /// drag offsets, or any edge has manual waypoints (enables `Auto-Layout`).
  #[must_use]
  pub fn has_positional_overrides(&self) -> bool {
    self.doc.overrides.nodes.values().any(|ov| {
      ov.x.is_some() || ov.y.is_some() || ov.dx.abs() > f64::EPSILON || ov.dy.abs() > f64::EPSILON
    }) || self
      .doc
      .overrides
      .edges
      .values()
      .any(|ov| !ov.waypoints.is_empty())
  }

  fn clear_positional_overrides_in_place(&mut self) -> bool {
    let mut changed = false;

    let mut empty_nodes = Vec::new();
    for (id, ov) in &mut self.doc.overrides.nodes {
      if ov.x.is_some()
        || ov.y.is_some()
        || ov.dx.abs() > f64::EPSILON
        || ov.dy.abs() > f64::EPSILON
      {
        ov.x = None;
        ov.y = None;
        ov.dx = 0.0;
        ov.dy = 0.0;
        changed = true;
      }
      if is_empty_node_override(ov) {
        empty_nodes.push(id.clone());
      }
    }
    for id in empty_nodes {
      self.doc.overrides.nodes.remove(&id);
    }

    let mut empty_edges = Vec::new();
    for (key, ov) in &mut self.doc.overrides.edges {
      if !ov.waypoints.is_empty() {
        ov.waypoints.clear();
        changed = true;
      }
      if is_empty_edge_override(ov) {
        empty_edges.push(key.clone());
      }
    }
    for key in empty_edges {
      self.doc.overrides.edges.remove(&key);
    }

    changed
  }

  /// Clears all positional overrides (`x`, `y`, `dx`, `dy`, and manual edge waypoints)
  /// to re-run deterministic auto-layout while preserving semantic tones, widths,
  /// collapsed states, and edge visual styling (single-step Undo).
  pub fn auto_layout(&mut self) -> Result<bool, String> {
    self.flush_pending_history();
    let before = self.doc.clone();
    if !self.clear_positional_overrides_in_place() {
      return Ok(false);
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(before, "Auto-Layout Diagram");
    Ok(true)
  }

  /// Estimated rendered `(width, height)` for a newly inserted semantic node.
  #[must_use]
  fn estimated_new_node_size(&self, shape_hint: Option<FlowShape>) -> (f64, f64) {
    match self.doc.kind() {
      DiagramKind::Arch => (208.0, 64.0),
      DiagramKind::Mindmap => (136.0, 44.0),
      DiagramKind::Sequence => (152.0, 56.0),
      DiagramKind::Flowchart => match shape_hint.unwrap_or(FlowShape::Process) {
        FlowShape::Decision => (168.0, 56.0),
        FlowShape::Database => (152.0, 64.0),
        _ => (144.0, 48.0),
      },
      DiagramKind::Class => (184.0, 108.0),
      DiagramKind::Er => (196.0, 92.0),
      DiagramKind::State => (144.0, 48.0),
    }
  }

  /// Finds the deepest group/package/region containing `(svg_x, svg_y)` in rendered coordinates.
  fn find_group_at_svg_point(&self, svg_x: f64, svg_y: f64) -> Option<String> {
    self
      .rendered
      .scene
      .groups
      .iter()
      .filter(|g| {
        svg_x >= g.rect.x
          && svg_x <= g.rect.right()
          && svg_y >= g.rect.y
          && svg_y <= g.rect.bottom()
      })
      .min_by(|a, b| (a.rect.w * a.rect.h).total_cmp(&(b.rect.w * b.rect.h)))
      .map(|g| g.id.clone())
  }

  /// Finds the best non-overlapping pre-expansion top-left `(x, y)` slot for a new node,
  /// preferring positions adjacent to `anchor` and avoiding solid nodes and foreign groups.
  fn find_open_node_slot(
    &self,
    anchor: Option<Rect>,
    est_w: f64,
    est_h: f64,
    target_group: Option<&str>,
    prefer_left: bool,
  ) -> (f64, f64) {
    let ox = self.rendered.scene.origin_shift_x;
    let oy = self.rendered.scene.origin_shift_y;
    let valid_ids: HashSet<String> = self
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();

    let node_rects: Vec<(String, Rect)> = self
      .rendered
      .scene
      .nodes
      .iter()
      .filter(|n| !n.is_container && valid_ids.contains(&n.id))
      .map(|n| {
        (
          n.id.clone(),
          Rect::new(n.rect.x - ox, n.rect.y - oy, n.rect.w, n.rect.h),
        )
      })
      .collect();
    let group_rects: Vec<(&str, Rect)> = self
      .rendered
      .scene
      .groups
      .iter()
      .map(|g| {
        (
          g.id.as_str(),
          Rect::new(g.rect.x - ox, g.rect.y - oy, g.rect.w, g.rect.h),
        )
      })
      .collect();

    let safe_left = f64::from(self.doc.canvas.padding) + 44.0;
    let min_node_y = node_rects
      .iter()
      .map(|(_, r)| r.y)
      .fold(f64::INFINITY, f64::min);
    let safe_top = snap_to_grid(if min_node_y.is_finite() {
      min_node_y.clamp(88.0, 112.0)
    } else {
      112.0
    });

    if self.doc.kind() == DiagramKind::Sequence {
      let max_right = node_rects
        .iter()
        .map(|(_, r)| r.right())
        .fold(safe_left, f64::max);
      return (snap_to_grid(max_right + 64.0), safe_top);
    }

    let min_x = node_rects
      .iter()
      .map(|(_, r)| r.x)
      .fold(safe_left, f64::min)
      .max(safe_left);
    let max_x = node_rects
      .iter()
      .map(|(_, r)| r.right())
      .fold(safe_left + 160.0, f64::max);
    let max_y = node_rects
      .iter()
      .map(|(_, r)| r.bottom())
      .chain(group_rects.iter().map(|(_, r)| r.bottom()))
      .fold(safe_top + 120.0, f64::max);

    let pad = 20.0;
    let is_free = |cand: Rect| -> bool {
      if cand.x < safe_left - 0.5 || cand.y < safe_top - 0.5 {
        return false;
      }
      let padded = Rect::new(
        cand.x - pad,
        cand.y - pad,
        cand.w + pad * 2.0,
        cand.h + pad * 2.0,
      );
      if node_rects.iter().any(|(_, r)| padded.intersects(r)) {
        return false;
      }
      for &(gid, gr) in &group_rects {
        if target_group != Some(gid) && padded.intersects(&gr) {
          return false;
        }
      }
      // For `arch`, avoid overlapping lane sidebar labels (`x < padding + 152`).
      !(self.doc.kind() == DiagramKind::Arch && cand.x < f64::from(self.doc.canvas.padding) + 152.0)
    };

    let gap_x = 56.0;
    let gap_y = 64.0;
    let mut candidates: Vec<(f64, f64)> = Vec::new();
    if let Some(a_post) = anchor {
      let a = Rect::new(a_post.x - ox, a_post.y - oy, a_post.w, a_post.h);
      if prefer_left {
        candidates.extend([
          (a.x - est_w - gap_x, a.y),
          (a.x - est_w - gap_x, a.bottom() + gap_y * 0.5),
          (a.x - est_w - gap_x, a.y - est_h - gap_y * 0.5),
          (a.x, a.bottom() + gap_y),
          (a.right() + gap_x, a.y),
          (a.x, a.y - est_h - gap_y),
        ]);
      } else {
        candidates.extend([
          (a.right() + gap_x, a.y),
          (a.x, a.bottom() + gap_y),
          (a.right() + gap_x, a.bottom() + gap_y * 0.5),
          (a.x - est_w - gap_x, a.y),
          (a.x, a.y - est_h - gap_y),
          (a.right() + gap_x * 2.0 + est_w, a.y),
          (a.x, a.bottom() + gap_y * 2.0 + est_h),
        ]);
      }
    }

    // Systematic open-row sweep below the diagram and open column to the right.
    let base_row_y = snap_to_grid(max_y + 56.0);
    for col in 0..8 {
      candidates.push((min_x + (col as f64) * (est_w + 48.0), base_row_y));
    }
    let base_col_x = snap_to_grid(max_x + 56.0);
    for row in 0..8 {
      candidates.push((base_col_x, safe_top + (row as f64) * (est_h + 48.0)));
    }

    for (cx, cy) in candidates {
      let sx = snap_to_grid(cx);
      let sy = snap_to_grid(cy);
      let cand = Rect::new(sx, sy, est_w, est_h);
      if is_free(cand) {
        return (sx, sy);
      }
    }

    (snap_to_grid(min_x), snap_to_grid(max_y + 64.0))
  }

  /// Inserts a new semantic node into `self.doc.diagram`, returning `(new_id, effective_group)`.
  fn insert_semantic_node(
    &mut self,
    parent_hint_id: Option<&str>,
    parent_hint_kind: Option<EntityKind>,
    explicit_group: Option<String>,
    shape_hint: Option<FlowShape>,
  ) -> Result<String, String> {
    let prefix = match &self.doc.diagram {
      Diagram::Arch(_) => "svc",
      Diagram::Mindmap(_) => "node",
      Diagram::Sequence(_) => "p",
      Diagram::Flowchart(_) => "step",
      Diagram::Class(_) => "cls",
      Diagram::Er(_) => "tbl",
      Diagram::State(_) => "st",
    };
    let (new_id, ordinal) = next_unique_id(&self.doc, prefix);

    match &mut self.doc.diagram {
      Diagram::Arch(arch) => {
        let target_idx = parent_hint_id
          .and_then(|sid| {
            if parent_hint_kind == Some(EntityKind::Layer) {
              let clean = sid.strip_prefix("layer:").unwrap_or(sid);
              arch.layers.iter().position(|l| l.id == clean)
            } else {
              arch
                .layers
                .iter()
                .position(|l| l.nodes.iter().any(|n| n.id == sid))
            }
          })
          .unwrap_or_else(|| arch.layers.len().saturating_sub(1));
        let Some(layer) = arch.layers.get_mut(target_idx) else {
          return Err("Architecture diagram has no layers.".to_owned());
        };
        let (row, col, span) = next_arch_slot(layer);
        layer.nodes.push(ArchNode {
          id: new_id.clone(),
          title: format!("Service {ordinal}"),
          subtitle: Some("New component".to_owned()),
          shape: ArchShape::Card,
          row,
          col,
          span,
          featured: false,
          dashed: false,
          enclose: Vec::new(),
        });
      }
      Diagram::Mindmap(mm) => {
        let child = MindmapNode {
          id: new_id.clone(),
          title: format!("Topic {ordinal}"),
          note: None,
          badge: None,
          tone: None,
          side: None,
          collapsed: false,
          children: Vec::new(),
        };
        let inserted =
          parent_hint_id.is_some_and(|sid| append_mindmap_child(&mut mm.root, sid, child.clone()));
        if !inserted {
          mm.root.collapsed = false;
          mm.root.children.push(child);
        }
      }
      Diagram::Sequence(seq) => {
        seq.participants.push(Participant {
          id: new_id.clone(),
          label: format!("Service {ordinal}"),
          subtitle: None,
          kind: ParticipantKind::Service,
          tone: None,
        });
      }
      Diagram::Flowchart(flow) => {
        let shape = shape_hint.unwrap_or(FlowShape::Process);
        let label = match shape {
          FlowShape::Decision => format!("Decision {ordinal}?"),
          FlowShape::Database => format!("Store {ordinal}"),
          FlowShape::Start => format!("Start {ordinal}"),
          FlowShape::End => format!("End {ordinal}"),
          FlowShape::Io => format!("Data {ordinal}"),
          _ => format!("Step {ordinal}"),
        };
        flow.nodes.push(FlowNode {
          id: new_id.clone(),
          label,
          subtitle: None,
          shape,
          group: explicit_group,
          tone: None,
        });
      }
      Diagram::Class(cd) => {
        cd.classes.push(ClassNode {
          id: new_id.clone(),
          name: format!("Class{ordinal}"),
          stereotype: ClassStereotype::Class,
          package: explicit_group,
          tone: None,
          attributes: vec![ClassMember {
            visibility: Visibility::Private,
            name: "id: String".to_owned(),
            is_static: false,
          }],
          methods: vec![ClassMember {
            visibility: Visibility::Public,
            name: "run()".to_owned(),
            is_static: false,
          }],
        });
      }
      Diagram::Er(er) => {
        er.entities.push(ErEntity {
          id: new_id.clone(),
          name: format!("table_{ordinal}"),
          subtitle: None,
          group: explicit_group,
          tone: None,
          columns: vec![ErColumn {
            name: "id".to_owned(),
            data_type: "uuid".to_owned(),
            key: Some(ErKeyKind::Pk),
            nullable: false,
            note: None,
          }],
        });
      }
      Diagram::State(sd) => {
        sd.states.push(StateNode {
          id: new_id.clone(),
          label: format!("State {ordinal}"),
          kind: StateKind::Normal,
          region: explicit_group,
          tone: None,
          entry_action: None,
          exit_action: None,
        });
      }
    }

    Ok(new_id)
  }

  /// Pushes a semantic edge/message/relation/transition into `self.doc.diagram`.
  fn push_semantic_edge(
    &mut self,
    from: &str,
    to: &str,
    clean_label: Option<String>,
    kind: EdgeKind,
    from_side: Option<Side>,
    to_side: Option<Side>,
  ) -> String {
    let edge_prefix = match &self.doc.diagram {
      Diagram::Sequence(_) => "msg",
      Diagram::State(_) => "tr",
      Diagram::Mindmap(_) => "rel",
      _ => "e",
    };
    let (edge_id, _) = next_unique_id(&self.doc, edge_prefix);

    match &mut self.doc.diagram {
      Diagram::Arch(arch) => {
        arch.edges.push(ArchEdge {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          label: clean_label,
          kind,
          step: None,
          bidirectional: false,
          via: None,
          from_side,
          to_side,
          corridor: None,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
      Diagram::Mindmap(mm) => {
        mm.relations.push(MindmapRelation {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          label: clean_label,
          kind: EdgeKind::Dashed,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
      Diagram::Sequence(seq) => {
        let msg_kind = match kind {
          EdgeKind::Dashed => MessageKind::Return,
          EdgeKind::Error => MessageKind::Error,
          EdgeKind::Main | EdgeKind::Normal => MessageKind::Sync,
        };
        seq.events.push(SeqEvent::Message(SeqMessage {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          label: clean_label.unwrap_or_else(|| "request()".to_owned()),
          kind: msg_kind,
          activate: false,
          deactivate: false,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        }));
      }
      Diagram::Flowchart(flow) => {
        flow.edges.push(FlowEdge {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          label: clean_label,
          kind,
          bidirectional: false,
          from_side,
          to_side,
          corridor: None,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
      Diagram::Class(cd) => {
        let rel_kind = match kind {
          EdgeKind::Dashed => ClassRelationKind::Dependency,
          EdgeKind::Main => ClassRelationKind::Composition,
          EdgeKind::Normal | EdgeKind::Error => ClassRelationKind::Association,
        };
        cd.relations.push(ClassRelation {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          kind: rel_kind,
          label: clean_label,
          from_cardinality: None,
          to_cardinality: None,
          from_side,
          to_side,
          corridor: None,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
      Diagram::Er(er) => {
        er.relations.push(ErRelation {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          from_card: Cardinality::One,
          to_card: Cardinality::ZeroOrMore,
          label: clean_label,
          identifying: kind != EdgeKind::Dashed,
          from_side,
          to_side,
          corridor: None,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
      Diagram::State(sd) => {
        sd.transitions.push(StateTransition {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          event: clean_label.or_else(|| Some("next".to_owned())),
          guard: None,
          action: None,
          kind,
          from_side,
          to_side,
          corridor: None,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
    }

    edge_id
  }

  /// Appends a clean, lint-safe semantic node across all 7 diagram kinds in a
  /// collision-free open slot while freezing existing node positions (0px jump),
  /// selects the new node, and pushes a single atomic `HistoryStack` snapshot.
  pub fn add_node(&mut self) -> Result<String, String> {
    self.flush_pending_history();
    let before = self.doc.clone();
    let selected_id = self.selected.as_ref().map(|s| s.id.clone());
    let selected_kind = self.selected.as_ref().map(|s| s.kind);
    let anchor = selected_id
      .as_deref()
      .filter(|_| selected_kind == Some(EntityKind::Node))
      .and_then(|id| self.entity_bounds(id));
    let freeze_tree = self.doc.kind() != DiagramKind::Mindmap || self.has_positional_overrides();
    let slot = if freeze_tree {
      let (est_w, est_h) = self.estimated_new_node_size(None);
      let prefer_left = self.doc.kind() == DiagramKind::Mindmap
        && anchor.is_some_and(|a| {
          self
            .entity_bounds(match &self.doc.diagram {
              Diagram::Mindmap(mm) => mm.root.id.as_str(),
              _ => "",
            })
            .is_some_and(|root_r| a.center_x() < root_r.center_x() - 4.0)
        });
      // Place standalone new nodes outside foreign subgraphs so adding a node never
      // triggers Gate 5 foreign intrusion when existing nodes are spatially frozen.
      let pos = self.find_open_node_slot(anchor, est_w, est_h, None, prefer_left);
      self.pin_all_node_positions(true);
      Some(pos)
    } else {
      None
    };

    let new_id = match self.insert_semantic_node(selected_id.as_deref(), selected_kind, None, None)
    {
      Ok(id) => id,
      Err(err) => {
        self.doc = before;
        return Err(err);
      }
    };

    if let Some((slot_x, slot_y)) = slot {
      let is_seq = self.doc.kind() == DiagramKind::Sequence;
      self.doc.overrides.nodes.insert(
        new_id.clone(),
        NodeOverride {
          x: Some(slot_x),
          y: if is_seq { None } else { Some(slot_y) },
          ..NodeOverride::default()
        },
      );
    }

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: new_id.clone(),
      kind: EntityKind::Node,
    }));
    self.history.push(before, format!("Add Node {new_id}"));
    Ok(new_id)
  }

  /// Creates a new semantic node centered at explicit rendered canvas coordinates
  /// `(svg_x, svg_y)` (e.g. right-click empty canvas -> "Add Node Here"), freezing
  /// all existing nodes at 0px delta with single-step Undo.
  pub fn add_node_at(
    &mut self,
    svg_x: f64,
    svg_y: f64,
    shape_hint: Option<FlowShape>,
  ) -> Result<String, String> {
    if !svg_x.is_finite() || !svg_y.is_finite() {
      return self.add_node();
    }
    self.flush_pending_history();
    let before = self.doc.clone();
    let ox = self.rendered.scene.origin_shift_x;
    let oy = self.rendered.scene.origin_shift_y;
    let (est_w, est_h) = self.estimated_new_node_size(shape_hint);
    let target_group = self.find_group_at_svg_point(svg_x, svg_y);
    let selected_id = self.selected.as_ref().map(|s| s.id.clone());
    let selected_kind = self.selected.as_ref().map(|s| s.kind);

    let pre_x = snap_to_grid((svg_x - ox) - est_w * 0.5);
    let pre_y = snap_to_grid(((svg_y - oy) - est_h * 0.5).max(88.0));

    self.pin_all_node_positions(true);
    let new_id = match self.insert_semantic_node(
      selected_id.as_deref(),
      selected_kind,
      target_group,
      shape_hint,
    ) {
      Ok(id) => id,
      Err(err) => {
        self.doc = before;
        return Err(err);
      }
    };

    let is_seq = self.doc.kind() == DiagramKind::Sequence;
    self.doc.overrides.nodes.insert(
      new_id.clone(),
      NodeOverride {
        x: Some(pre_x),
        y: if is_seq { None } else { Some(pre_y) },
        ..NodeOverride::default()
      },
    );

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: new_id.clone(),
      kind: EntityKind::Node,
    }));
    self.history.push(before, format!("Add Node {new_id}"));
    Ok(new_id)
  }

  /// Creates a semantic connection (edge / message / relation / transition / link)
  /// from `from_id` to `to_id` across all 7 diagram kinds while freezing node positions
  /// (0px jump) and supporting single-step Undo.
  pub fn add_edge(
    &mut self,
    from_id: &str,
    to_id: &str,
    label: Option<String>,
    kind: EdgeKind,
  ) -> Result<String, String> {
    self.add_edge_with_sides(from_id, to_id, label, kind, None, None)
  }

  /// Creates a semantic connection with optional explicit `from_side` / `to_side` port
  /// hints (used by canvas port-drag direct connection), freezing node positions at 0px.
  pub fn add_edge_with_sides(
    &mut self,
    from_id: &str,
    to_id: &str,
    label: Option<String>,
    kind: EdgeKind,
    from_side: Option<Side>,
    to_side: Option<Side>,
  ) -> Result<String, String> {
    self.add_edge_styled(
      from_id,
      to_id,
      label,
      NewEdgeStyle::EdgeKind(kind),
      from_side,
      to_side,
    )
  }

  /// Creates a semantic connection using a diagram-specific [`NewEdgeStyle`] preset
  /// (e.g. UML relation kind, ER crow's-foot pair, or Sequence message kind), freezing
  /// all existing nodes at 0px delta with single-step Undo.
  pub fn add_edge_styled(
    &mut self,
    from_id: &str,
    to_id: &str,
    label: Option<String>,
    style: NewEdgeStyle,
    from_side: Option<Side>,
    to_side: Option<Side>,
  ) -> Result<String, String> {
    self.flush_pending_history();
    let from = from_id.trim();
    let to = to_id.trim();
    if from.is_empty() || to.is_empty() {
      return Err("Both source and target nodes must be selected.".to_owned());
    }
    let clean_label = label.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());

    let self_loop = from == to;
    if self_loop
      && matches!(
        self.doc.diagram,
        Diagram::Arch(_) | Diagram::Mindmap(_) | Diagram::Er(_)
      )
    {
      return Err(
        "Self-loop connections are only supported in sequence, flowchart, class, and state diagrams."
          .to_owned(),
      );
    }

    let valid_ids: HashSet<String> = self
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();
    if !valid_ids.contains(from) || !valid_ids.contains(to) {
      return Err(format!(
        "Cannot connect '{from}' -> '{to}': node does not exist."
      ));
    }

    let before = self.doc.clone();
    self.pin_all_node_positions(false);
    let fallback_kind = match style {
      NewEdgeStyle::EdgeKind(k) => k,
      _ => EdgeKind::Normal,
    };
    let edge_id = self.push_semantic_edge(from, to, clean_label, fallback_kind, from_side, to_side);

    match (&mut self.doc.diagram, style) {
      (Diagram::Class(cd), NewEdgeStyle::Class(rel_kind)) => {
        if let Some(rel) = cd.relations.last_mut() {
          rel.kind = rel_kind;
        }
      }
      (
        Diagram::Er(er),
        NewEdgeStyle::Er {
          from_card,
          to_card,
          identifying,
        },
      ) => {
        if let Some(rel) = er.relations.last_mut() {
          rel.from_card = from_card;
          rel.to_card = to_card;
          rel.identifying = identifying;
        }
      }
      (Diagram::Sequence(seq), NewEdgeStyle::Sequence(msg_kind)) => {
        if let Some(SeqEvent::Message(msg)) = seq.events.last_mut() {
          msg.kind = msg_kind;
        }
      }
      (Diagram::Mindmap(mm), NewEdgeStyle::EdgeKind(k)) => {
        if let Some(rel) = mm.relations.last_mut() {
          rel.kind = k;
        }
      }
      _ => {}
    }

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: edge_id.clone(),
      kind: EntityKind::Edge,
    }));
    self.history.push(before, format!("Connect {from} -> {to}"));
    Ok(edge_id)
  }

  /// Creates a new semantic node AND wires `from_id -> new_node` in ONE atomic Undo
  /// step while freezing all existing nodes at 0px delta.
  ///
  /// When `svg_pos` is `Some((x, y))` (port drag-to-empty-canvas), places the new node
  /// centered there; otherwise picks an adjacent collision-free open slot.
  pub fn add_connected_node(
    &mut self,
    from_id: &str,
    svg_pos: Option<(f64, f64)>,
    from_side: Option<Side>,
  ) -> Result<(String, String), String> {
    self.flush_pending_history();
    let from = from_id.trim();
    let valid_ids: HashSet<String> = self
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();
    if !valid_ids.contains(from) {
      return Err(format!("Source node '{from}' does not exist."));
    }

    let before = self.doc.clone();
    let ox = self.rendered.scene.origin_shift_x;
    let oy = self.rendered.scene.origin_shift_y;
    let (est_w, est_h) = self.estimated_new_node_size(None);
    let from_rect = self.entity_bounds(from);

    let (slot_x, slot_y, target_group) = match svg_pos {
      Some((sx, sy)) if sx.is_finite() && sy.is_finite() => (
        snap_to_grid((sx - ox) - est_w * 0.5),
        snap_to_grid(((sy - oy) - est_h * 0.5).max(88.0)),
        self.find_group_at_svg_point(sx, sy),
      ),
      _ => {
        let prefer_left = from_side == Some(Side::Left);
        let (x, y) = self.find_open_node_slot(from_rect, est_w, est_h, None, prefer_left);
        (x, y, None)
      }
    };

    self.pin_all_node_positions(true);
    let new_id =
      match self.insert_semantic_node(Some(from), Some(EntityKind::Node), target_group, None) {
        Ok(id) => id,
        Err(err) => {
          self.doc = before;
          return Err(err);
        }
      };

    let is_seq = self.doc.kind() == DiagramKind::Sequence;
    self.doc.overrides.nodes.insert(
      new_id.clone(),
      NodeOverride {
        x: Some(slot_x),
        y: if is_seq { None } else { Some(slot_y) },
        ..NodeOverride::default()
      },
    );

    // Mindmap parent->child tree branch already connects `from -> new_id`; other kinds add an explicit edge.
    let edge_id = if self.doc.kind() == DiagramKind::Mindmap {
      format!("{from}->{new_id}")
    } else {
      let to_side = from_side.map(opposite_side);
      self.push_semantic_edge(from, &new_id, None, EdgeKind::Normal, from_side, to_side)
    };

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: new_id.clone(),
      kind: EntityKind::Node,
    }));
    self
      .history
      .push(before, format!("Add Connected Node {new_id}"));
    Ok((new_id, edge_id))
  }

  /// Splits an existing edge `A -> B` into `A -> new_node -> B` in ONE atomic Undo step
  /// while keeping all existing nodes at exact 0px delta.
  pub fn insert_node_on_edge(
    &mut self,
    edge_key: &str,
    svg_pos: Option<(f64, f64)>,
  ) -> Result<String, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    if key.is_empty() {
      return Err("No edge selected to insert a node on.".to_owned());
    }

    // Locate midpoint of the edge from the rendered scene before mutating.
    let edge_midpoint = self
      .rendered
      .scene
      .edges
      .iter()
      .find(|e| e.key == key)
      .and_then(|e| {
        if e.points.is_empty() {
          None
        } else {
          let mid = &e.points[e.points.len() / 2];
          Some((mid.x, mid.y))
        }
      });

    let before = self.doc.clone();
    let ox = self.rendered.scene.origin_shift_x;
    let oy = self.rendered.scene.origin_shift_y;
    let (est_w, est_h) = self.estimated_new_node_size(None);

    // Inspect endpoints first so we know where to place the inserted node cleanly.
    let endpoints = self
      .find_edge_endpoints(key)
      .ok_or_else(|| format!("Edge '{key}' was not found in the active diagram."))?;
    let (from_id, to_id) = endpoints;

    let (mid_svg_x, mid_svg_y) = svg_pos
      .filter(|(x, y)| x.is_finite() && y.is_finite())
      .or(edge_midpoint)
      .or_else(|| {
        let a = self.entity_bounds(&from_id)?;
        let b = self.entity_bounds(&to_id)?;
        Some((
          (a.center_x() + b.center_x()) * 0.5,
          (a.center_y() + b.center_y()) * 0.5,
        ))
      })
      .unwrap_or((320.0, 220.0));

    let target_group = self.find_group_at_svg_point(mid_svg_x, mid_svg_y);
    let pre_x = snap_to_grid((mid_svg_x - ox) - est_w * 0.5);
    let pre_y = snap_to_grid(((mid_svg_y - oy) - est_h * 0.5).max(88.0));

    self.pin_all_node_positions(true);
    let new_id =
      match self.insert_semantic_node(Some(&from_id), Some(EntityKind::Node), target_group, None) {
        Ok(id) => id,
        Err(err) => {
          self.doc = before;
          return Err(err);
        }
      };

    let is_seq = self.doc.kind() == DiagramKind::Sequence;
    self.doc.overrides.nodes.insert(
      new_id.clone(),
      NodeOverride {
        x: Some(pre_x),
        y: if is_seq { None } else { Some(pre_y) },
        ..NodeOverride::default()
      },
    );

    let old_edge_ov = self.doc.overrides.edges.remove(key);
    let edge_prefix = match &self.doc.diagram {
      Diagram::Sequence(_) => "msg",
      Diagram::State(_) => "tr",
      Diagram::Mindmap(_) => "rel",
      _ => "e",
    };
    let (id1, _) = next_unique_id(&self.doc, edge_prefix);
    let mut temp_ids = collect_all_doc_ids(&self.doc);
    temp_ids.insert(id1.clone());
    let mut id2_idx = 1usize;
    let id2 = loop {
      let cand = format!("{edge_prefix}_{id2_idx}");
      if !temp_ids.contains(&cand) {
        break cand;
      }
      id2_idx += 1;
    };

    let split_ok = match &mut self.doc.diagram {
      Diagram::Arch(arch) => {
        if let Some(idx) = find_edge_index_by_key(&arch.edges, key, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        }) {
          let orig = arch.edges.remove(idx);
          let first = ArchEdge {
            id: Some(id1.clone()),
            from: orig.from,
            to: new_id.clone(),
            label: orig.label,
            kind: orig.kind,
            step: orig.step,
            bidirectional: orig.bidirectional,
            via: None,
            from_side: orig.from_side,
            to_side: None,
            corridor: None,
            tone: orig.tone,
            color: orig.color.clone(),
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: orig.start_marker,
            end_marker: None,
          };
          let second = ArchEdge {
            id: Some(id2.clone()),
            from: new_id.clone(),
            to: orig.to,
            label: None,
            kind: orig.kind,
            step: None,
            bidirectional: orig.bidirectional,
            via: None,
            from_side: None,
            to_side: orig.to_side,
            corridor: None,
            tone: orig.tone,
            color: orig.color,
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: None,
            end_marker: orig.end_marker,
          };
          arch.edges.insert(idx, second);
          arch.edges.insert(idx, first);
          true
        } else {
          false
        }
      }
      Diagram::Mindmap(mm) => {
        if let Some(idx) = find_edge_index_by_key(&mm.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) {
          // `new_id` was already attached as child of `from_id`, so rewire relation to `new_id -> to`.
          mm.relations[idx].id = Some(id1.clone());
          mm.relations[idx].from = new_id.clone();
          true
        } else {
          false
        }
      }
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        split_seq_message_by_key(&mut seq.events, key, &new_id, &id1, &id2, &mut pair_counts)
      }
      Diagram::Flowchart(flow) => {
        if let Some(idx) = find_edge_index_by_key(&flow.edges, key, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        }) {
          let orig = flow.edges.remove(idx);
          let first = FlowEdge {
            id: Some(id1.clone()),
            from: orig.from,
            to: new_id.clone(),
            label: orig.label,
            kind: orig.kind,
            bidirectional: orig.bidirectional,
            from_side: orig.from_side,
            to_side: None,
            corridor: None,
            tone: orig.tone,
            color: orig.color.clone(),
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: orig.start_marker,
            end_marker: None,
          };
          let second = FlowEdge {
            id: Some(id2.clone()),
            from: new_id.clone(),
            to: orig.to,
            label: None,
            kind: orig.kind,
            bidirectional: orig.bidirectional,
            from_side: None,
            to_side: orig.to_side,
            corridor: None,
            tone: orig.tone,
            color: orig.color,
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: None,
            end_marker: orig.end_marker,
          };
          flow.edges.insert(idx, second);
          flow.edges.insert(idx, first);
          true
        } else {
          false
        }
      }
      Diagram::Class(cd) => {
        if let Some(idx) = find_edge_index_by_key(&cd.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) {
          let orig = cd.relations.remove(idx);
          let first = ClassRelation {
            id: Some(id1.clone()),
            from: orig.from,
            to: new_id.clone(),
            kind: orig.kind,
            label: orig.label,
            from_cardinality: orig.from_cardinality,
            to_cardinality: None,
            from_side: orig.from_side,
            to_side: None,
            corridor: None,
            tone: orig.tone,
            color: orig.color.clone(),
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: orig.start_marker,
            end_marker: None,
          };
          let second = ClassRelation {
            id: Some(id2.clone()),
            from: new_id.clone(),
            to: orig.to,
            kind: orig.kind,
            label: None,
            from_cardinality: None,
            to_cardinality: orig.to_cardinality,
            from_side: None,
            to_side: orig.to_side,
            corridor: None,
            tone: orig.tone,
            color: orig.color,
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: None,
            end_marker: orig.end_marker,
          };
          cd.relations.insert(idx, second);
          cd.relations.insert(idx, first);
          true
        } else {
          false
        }
      }
      Diagram::Er(er) => {
        if let Some(idx) = find_edge_index_by_key(&er.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) {
          let orig = er.relations.remove(idx);
          let first = ErRelation {
            id: Some(id1.clone()),
            from: orig.from,
            to: new_id.clone(),
            from_card: orig.from_card,
            to_card: orig.to_card,
            label: orig.label,
            identifying: orig.identifying,
            from_side: orig.from_side,
            to_side: None,
            corridor: None,
            tone: orig.tone,
            color: orig.color.clone(),
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: orig.start_marker,
            end_marker: None,
          };
          let second = ErRelation {
            id: Some(id2.clone()),
            from: new_id.clone(),
            to: orig.to,
            from_card: orig.from_card,
            to_card: orig.to_card,
            label: None,
            identifying: orig.identifying,
            from_side: None,
            to_side: orig.to_side,
            corridor: None,
            tone: orig.tone,
            color: orig.color,
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: None,
            end_marker: orig.end_marker,
          };
          er.relations.insert(idx, second);
          er.relations.insert(idx, first);
          true
        } else {
          false
        }
      }
      Diagram::State(sd) => {
        if let Some(idx) = find_edge_index_by_key(&sd.transitions, key, |t| {
          (t.id.as_deref(), t.from.as_str(), t.to.as_str())
        }) {
          let orig = sd.transitions.remove(idx);
          let first = StateTransition {
            id: Some(id1.clone()),
            from: orig.from,
            to: new_id.clone(),
            event: orig.event,
            guard: orig.guard,
            action: orig.action,
            kind: orig.kind,
            from_side: orig.from_side,
            to_side: None,
            corridor: None,
            tone: orig.tone,
            color: orig.color.clone(),
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: orig.start_marker,
            end_marker: None,
          };
          let second = StateTransition {
            id: Some(id2.clone()),
            from: new_id.clone(),
            to: orig.to,
            event: Some("next".to_owned()),
            guard: None,
            action: None,
            kind: orig.kind,
            from_side: None,
            to_side: orig.to_side,
            corridor: None,
            tone: orig.tone,
            color: orig.color,
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: None,
            end_marker: orig.end_marker,
          };
          sd.transitions.insert(idx, second);
          sd.transitions.insert(idx, first);
          true
        } else {
          false
        }
      }
    };

    if !split_ok {
      self.doc = before;
      return Err(format!("Edge '{key}' could not be split."));
    }

    // Carry visual style overrides (`tone`/`color`/`animated`/`line_style`/endpoints) onto split edges.
    if let Some(ov) = old_edge_ov {
      let first_style = EdgeOverride {
        tone: ov.tone,
        color: ov.color.clone(),
        animated: ov.animated,
        line_style: ov.line_style,
        start_marker: ov.start_marker,
        ..EdgeOverride::default()
      };
      if !is_empty_edge_override(&first_style) {
        self.doc.overrides.edges.insert(id1, first_style);
      }
      if self.doc.kind() != DiagramKind::Mindmap {
        let second_style = EdgeOverride {
          tone: ov.tone,
          color: ov.color,
          animated: ov.animated,
          line_style: ov.line_style,
          end_marker: ov.end_marker,
          ..EdgeOverride::default()
        };
        if !is_empty_edge_override(&second_style) {
          self.doc.overrides.edges.insert(id2, second_style);
        }
      }
    }

    let _ = self.doc.prune_orphan_overrides();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: new_id.clone(),
      kind: EntityKind::Node,
    }));
    self
      .history
      .push(before, format!("Insert Node on Edge {key}"));
    Ok(new_id)
  }

  /// Rewires one endpoint (`From` or `To`) of an existing edge to `new_node_id` across
  /// all 7 diagram kinds with 0px node movement, migrating edge overrides cleanly.
  pub fn reconnect_edge(
    &mut self,
    edge_key: &str,
    end: EdgeEnd,
    new_node_id: &str,
  ) -> Result<String, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let target = new_node_id.trim();
    let valid_ids: HashSet<String> = self
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();
    if !valid_ids.contains(target) {
      return Err(format!("Target node '{target}' does not exist."));
    }

    let (old_from, old_to) = self
      .find_edge_endpoints(key)
      .ok_or_else(|| format!("Edge '{key}' was not found."))?;
    let (next_from, next_to) = match end {
      EdgeEnd::From => (target, old_to.as_str()),
      EdgeEnd::To => (old_from.as_str(), target),
    };
    if next_from == old_from && next_to == old_to {
      return Ok(key.to_owned());
    }
    if next_from == next_to
      && matches!(
        self.doc.diagram,
        Diagram::Arch(_) | Diagram::Mindmap(_) | Diagram::Er(_)
      )
    {
      return Err(
        "Self-loop connections are only supported in sequence, flowchart, class, and state diagrams."
          .to_owned(),
      );
    }

    let before = self.doc.clone();
    self.pin_all_node_positions(false);

    let new_key_opt = match &mut self.doc.diagram {
      Diagram::Arch(arch) => find_edge_index_by_key(&arch.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|idx| {
        match end {
          EdgeEnd::From => {
            arch.edges[idx].from = target.to_owned();
            arch.edges[idx].from_side = None;
          }
          EdgeEnd::To => {
            arch.edges[idx].to = target.to_owned();
            arch.edges[idx].to_side = None;
          }
        }
        compute_edge_key_at(&arch.edges, idx, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        })
      }),
      Diagram::Mindmap(mm) => find_edge_index_by_key(&mm.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|idx| {
        match end {
          EdgeEnd::From => mm.relations[idx].from = target.to_owned(),
          EdgeEnd::To => mm.relations[idx].to = target.to_owned(),
        }
        compute_edge_key_at(&mm.relations, idx, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        })
      }),
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        if let Some(msg) = find_seq_message_mut(&mut seq.events, key, &mut pair_counts) {
          match end {
            EdgeEnd::From => msg.from = target.to_owned(),
            EdgeEnd::To => msg.to = target.to_owned(),
          }
          let explicit = msg.id.clone();
          let new_from = msg.from.clone();
          let new_to = msg.to.clone();
          Some(explicit.unwrap_or_else(|| format!("{new_from}->{new_to}")))
        } else {
          None
        }
      }
      Diagram::Flowchart(flow) => find_edge_index_by_key(&flow.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|idx| {
        match end {
          EdgeEnd::From => {
            flow.edges[idx].from = target.to_owned();
            flow.edges[idx].from_side = None;
          }
          EdgeEnd::To => {
            flow.edges[idx].to = target.to_owned();
            flow.edges[idx].to_side = None;
          }
        }
        compute_edge_key_at(&flow.edges, idx, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        })
      }),
      Diagram::Class(cd) => find_edge_index_by_key(&cd.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|idx| {
        match end {
          EdgeEnd::From => {
            cd.relations[idx].from = target.to_owned();
            cd.relations[idx].from_side = None;
          }
          EdgeEnd::To => {
            cd.relations[idx].to = target.to_owned();
            cd.relations[idx].to_side = None;
          }
        }
        compute_edge_key_at(&cd.relations, idx, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        })
      }),
      Diagram::Er(er) => find_edge_index_by_key(&er.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|idx| {
        match end {
          EdgeEnd::From => {
            er.relations[idx].from = target.to_owned();
            er.relations[idx].from_side = None;
          }
          EdgeEnd::To => {
            er.relations[idx].to = target.to_owned();
            er.relations[idx].to_side = None;
          }
        }
        compute_edge_key_at(&er.relations, idx, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        })
      }),
      Diagram::State(sd) => find_edge_index_by_key(&sd.transitions, key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .map(|idx| {
        match end {
          EdgeEnd::From => {
            sd.transitions[idx].from = target.to_owned();
            sd.transitions[idx].from_side = None;
          }
          EdgeEnd::To => {
            sd.transitions[idx].to = target.to_owned();
            sd.transitions[idx].to_side = None;
          }
        }
        compute_edge_key_at(&sd.transitions, idx, |t| {
          (t.id.as_deref(), t.from.as_str(), t.to.as_str())
        })
      }),
    };

    let Some(new_key) = new_key_opt else {
      self.doc = before;
      return Err(format!("Edge '{key}' could not be reconnected."));
    };

    self.migrate_edge_override(
      key,
      &new_key,
      true,
      end == EdgeEnd::From,
      end == EdgeEnd::To,
      false,
    );
    let _ = self.doc.prune_orphan_overrides();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: new_key.clone(),
      kind: EntityKind::Edge,
    }));
    self
      .history
      .push(before, format!("Reconnect Edge {key} -> {target}"));
    Ok(new_key)
  }

  /// Reverses the direction (`from` <-> `to`) of an edge across all 7 diagram kinds
  /// while keeping all nodes at 0px delta and migrating edge overrides/waypoints cleanly.
  pub fn reverse_edge(&mut self, edge_key: &str) -> Result<String, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let (old_from, old_to) = self
      .find_edge_endpoints(key)
      .ok_or_else(|| format!("Edge '{key}' was not found."))?;
    if old_from == old_to {
      return Err("Cannot reverse a self-loop edge.".to_owned());
    }

    let before = self.doc.clone();
    self.pin_all_node_positions(false);

    let new_key_opt = match &mut self.doc.diagram {
      Diagram::Arch(arch) => find_edge_index_by_key(&arch.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|idx| {
        let e = &mut arch.edges[idx];
        std::mem::swap(&mut e.from, &mut e.to);
        std::mem::swap(&mut e.from_side, &mut e.to_side);
        std::mem::swap(&mut e.start_marker, &mut e.end_marker);
        compute_edge_key_at(&arch.edges, idx, |item| {
          (item.id.as_deref(), item.from.as_str(), item.to.as_str())
        })
      }),
      Diagram::Mindmap(mm) => find_edge_index_by_key(&mm.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|idx| {
        let r = &mut mm.relations[idx];
        std::mem::swap(&mut r.from, &mut r.to);
        std::mem::swap(&mut r.start_marker, &mut r.end_marker);
        compute_edge_key_at(&mm.relations, idx, |item| {
          (item.id.as_deref(), item.from.as_str(), item.to.as_str())
        })
      }),
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        if let Some(msg) = find_seq_message_mut(&mut seq.events, key, &mut pair_counts) {
          std::mem::swap(&mut msg.from, &mut msg.to);
          std::mem::swap(&mut msg.start_marker, &mut msg.end_marker);
          let explicit = msg.id.clone();
          let nf = msg.from.clone();
          let nt = msg.to.clone();
          Some(explicit.unwrap_or_else(|| format!("{nf}->{nt}")))
        } else {
          None
        }
      }
      Diagram::Flowchart(flow) => find_edge_index_by_key(&flow.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|idx| {
        let e = &mut flow.edges[idx];
        std::mem::swap(&mut e.from, &mut e.to);
        std::mem::swap(&mut e.from_side, &mut e.to_side);
        std::mem::swap(&mut e.start_marker, &mut e.end_marker);
        compute_edge_key_at(&flow.edges, idx, |item| {
          (item.id.as_deref(), item.from.as_str(), item.to.as_str())
        })
      }),
      Diagram::Class(cd) => find_edge_index_by_key(&cd.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|idx| {
        let r = &mut cd.relations[idx];
        std::mem::swap(&mut r.from, &mut r.to);
        std::mem::swap(&mut r.from_side, &mut r.to_side);
        std::mem::swap(&mut r.from_cardinality, &mut r.to_cardinality);
        std::mem::swap(&mut r.start_marker, &mut r.end_marker);
        compute_edge_key_at(&cd.relations, idx, |item| {
          (item.id.as_deref(), item.from.as_str(), item.to.as_str())
        })
      }),
      Diagram::Er(er) => find_edge_index_by_key(&er.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|idx| {
        let r = &mut er.relations[idx];
        std::mem::swap(&mut r.from, &mut r.to);
        std::mem::swap(&mut r.from_side, &mut r.to_side);
        std::mem::swap(&mut r.from_card, &mut r.to_card);
        std::mem::swap(&mut r.start_marker, &mut r.end_marker);
        compute_edge_key_at(&er.relations, idx, |item| {
          (item.id.as_deref(), item.from.as_str(), item.to.as_str())
        })
      }),
      Diagram::State(sd) => find_edge_index_by_key(&sd.transitions, key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .map(|idx| {
        let t = &mut sd.transitions[idx];
        std::mem::swap(&mut t.from, &mut t.to);
        std::mem::swap(&mut t.from_side, &mut t.to_side);
        std::mem::swap(&mut t.start_marker, &mut t.end_marker);
        compute_edge_key_at(&sd.transitions, idx, |item| {
          (item.id.as_deref(), item.from.as_str(), item.to.as_str())
        })
      }),
    };

    let Some(new_key) = new_key_opt else {
      self.doc = before;
      return Err(format!("Edge '{key}' could not be reversed."));
    };

    self.migrate_edge_override(key, &new_key, false, false, false, true);
    let _ = self.doc.prune_orphan_overrides();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: new_key.clone(),
      kind: EntityKind::Edge,
    }));
    self.history.push(before, format!("Reverse Edge {key}"));
    Ok(new_key)
  }

  /// Returns all semantic edges/messages/relations/transitions incident to `node_id`.
  #[must_use]
  pub fn incident_edges(&self, node_id: &str) -> Vec<IncidentEdgeInfo> {
    let label_map: HashMap<String, String> = self.connectable_node_options().into_iter().collect();
    let mut out = Vec::new();
    let mut push_item = |key: String, from: &str, to: &str, label: Option<String>| {
      if from != node_id && to != node_id {
        return;
      }
      let outgoing = from == node_id;
      let other_id = if outgoing { to } else { from }.to_owned();
      let other_label = label_map
        .get(&other_id)
        .cloned()
        .unwrap_or_else(|| other_id.clone());
      out.push(IncidentEdgeInfo {
        key,
        from_id: from.to_owned(),
        to_id: to.to_owned(),
        other_id,
        other_label,
        outgoing,
        label: label.filter(|s| !s.trim().is_empty()),
      });
    };

    let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
    let mut next_key = |id: Option<&str>, from: &str, to: &str| {
      let occ = if id.is_some() {
        0
      } else {
        let entry = pair_counts
          .entry((from.to_owned(), to.to_owned()))
          .or_insert(0);
        let c = *entry;
        *entry += 1;
        c
      };
      deterministic_edge_key(id, from, to, occ)
    };

    match &self.doc.diagram {
      Diagram::Arch(arch) => {
        for e in &arch.edges {
          let k = next_key(e.id.as_deref(), &e.from, &e.to);
          push_item(k, &e.from, &e.to, e.label.clone());
        }
      }
      Diagram::Mindmap(mm) => {
        for r in &mm.relations {
          let k = next_key(r.id.as_deref(), &r.from, &r.to);
          push_item(k, &r.from, &r.to, r.label.clone());
        }
      }
      Diagram::Sequence(seq) => {
        collect_seq_incident_edges(&seq.events, node_id, &label_map, &mut pair_counts, &mut out);
      }
      Diagram::Flowchart(flow) => {
        for e in &flow.edges {
          let k = next_key(e.id.as_deref(), &e.from, &e.to);
          push_item(k, &e.from, &e.to, e.label.clone());
        }
      }
      Diagram::Class(cd) => {
        for r in &cd.relations {
          let k = next_key(r.id.as_deref(), &r.from, &r.to);
          push_item(k, &r.from, &r.to, r.label.clone());
        }
      }
      Diagram::Er(er) => {
        for r in &er.relations {
          let k = next_key(r.id.as_deref(), &r.from, &r.to);
          push_item(k, &r.from, &r.to, r.label.clone());
        }
      }
      Diagram::State(sd) => {
        for t in &sd.transitions {
          let k = next_key(t.id.as_deref(), &t.from, &t.to);
          push_item(k, &t.from, &t.to, t.formatted_label());
        }
      }
    }

    out
  }

  /// Disconnects (deletes) all edges/messages/relations incident to `node_id` in ONE
  /// atomic Undo step while keeping every node at exact 0px delta.
  pub fn disconnect_node_edges(&mut self, node_id: &str) -> Result<usize, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let before = self.doc.clone();
    self.pin_all_node_positions(false);

    let removed = match &mut self.doc.diagram {
      Diagram::Arch(arch) => {
        let prev = arch.edges.len();
        arch
          .edges
          .retain(|e| e.from != id && e.to != id && e.via.as_deref() != Some(id));
        prev - arch.edges.len()
      }
      Diagram::Mindmap(mm) => {
        let prev = mm.relations.len();
        mm.relations.retain(|r| r.from != id && r.to != id);
        prev - mm.relations.len()
      }
      Diagram::Sequence(seq) => {
        let count = prune_seq_messages_for_participant(&mut seq.events, id);
        if seq.events.is_empty() {
          self.doc = before;
          return Err(
            "Cannot disconnect all messages from this participant because no sequence events would remain."
              .to_owned(),
          );
        }
        count
      }
      Diagram::Flowchart(flow) => {
        let prev = flow.edges.len();
        flow.edges.retain(|e| e.from != id && e.to != id);
        prev - flow.edges.len()
      }
      Diagram::Class(cd) => {
        let prev = cd.relations.len();
        cd.relations.retain(|r| r.from != id && r.to != id);
        prev - cd.relations.len()
      }
      Diagram::Er(er) => {
        let prev = er.relations.len();
        er.relations.retain(|r| r.from != id && r.to != id);
        prev - er.relations.len()
      }
      Diagram::State(sd) => {
        let prev = sd.transitions.len();
        sd.transitions.retain(|t| t.from != id && t.to != id);
        prev - sd.transitions.len()
      }
    };

    if removed == 0 {
      self.doc = before;
      return Ok(0);
    }

    let _ = self.doc.prune_orphan_overrides();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: id.to_owned(),
      kind: EntityKind::Node,
    }));
    self
      .history
      .push(before, format!("Disconnect {removed} edge(s) from {id}"));
    Ok(removed)
  }

  /// Resolves `(from_id, to_id)` for a semantic edge key across all 7 diagram kinds.
  fn find_edge_endpoints(&self, edge_key: &str) -> Option<(String, String)> {
    match &self.doc.diagram {
      Diagram::Arch(arch) => find_edge_by_key(&arch.edges, edge_key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| (e.from.clone(), e.to.clone())),
      Diagram::Mindmap(mm) => find_edge_by_key(&mm.relations, edge_key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| (r.from.clone(), r.to.clone())),
      Diagram::Sequence(seq) => {
        let mut pair_counts = HashMap::new();
        find_seq_message(&seq.events, edge_key, &mut pair_counts)
          .map(|m| (m.from.clone(), m.to.clone()))
      }
      Diagram::Flowchart(flow) => find_edge_by_key(&flow.edges, edge_key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| (e.from.clone(), e.to.clone())),
      Diagram::Class(cd) => find_edge_by_key(&cd.relations, edge_key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| (r.from.clone(), r.to.clone())),
      Diagram::Er(er) => find_edge_by_key(&er.relations, edge_key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| (r.from.clone(), r.to.clone())),
      Diagram::State(sd) => find_edge_by_key(&sd.transitions, edge_key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .map(|t| (t.from.clone(), t.to.clone())),
    }
  }

  /// Migrates an `EdgeOverride` when an edge is reconnected or reversed.
  fn migrate_edge_override(
    &mut self,
    old_key: &str,
    new_key: &str,
    clear_waypoints: bool,
    clear_from_side: bool,
    clear_to_side: bool,
    reverse: bool,
  ) {
    if let Some(mut ov) = self.doc.overrides.edges.remove(old_key) {
      if reverse {
        std::mem::swap(&mut ov.from_side, &mut ov.to_side);
        std::mem::swap(&mut ov.start_marker, &mut ov.end_marker);
        ov.waypoints.reverse();
      }
      if clear_waypoints {
        ov.waypoints.clear();
      }
      if clear_from_side {
        ov.from_side = None;
      }
      if clear_to_side {
        ov.to_side = None;
      }
      if !is_empty_edge_override(&ov) {
        self.doc.overrides.edges.insert(new_key.to_owned(), ov);
      }
    }
  }

  /// Deep-clones the currently selected node with a collision-free ID and `"Copy"`
  /// label suffix in an adjacent non-overlapping slot while freezing existing nodes
  /// at 0px delta, preserving single-step Undo.
  pub fn duplicate_selected_node(&mut self) -> Result<String, String> {
    self.flush_pending_history();
    let Some(sel) = self.selected.clone() else {
      return Err("Select a node to duplicate.".to_owned());
    };
    if sel.kind != EntityKind::Node {
      return Err("Only semantic nodes can be duplicated.".to_owned());
    }

    let before = self.doc.clone();
    let orig_bounds = self.entity_bounds(&sel.id);
    let freeze_tree = self.doc.kind() != DiagramKind::Mindmap || self.has_positional_overrides();
    let slot = if freeze_tree {
      let (est_w, est_h) = orig_bounds
        .map(|r| (r.w, r.h))
        .unwrap_or_else(|| self.estimated_new_node_size(None));
      let prefer_left = self.doc.kind() == DiagramKind::Mindmap
        && orig_bounds.is_some_and(|a| {
          self
            .entity_bounds(match &self.doc.diagram {
              Diagram::Mindmap(mm) => mm.root.id.as_str(),
              _ => "",
            })
            .is_some_and(|root_r| a.center_x() < root_r.center_x() - 4.0)
        });
      let pos = self.find_open_node_slot(orig_bounds, est_w, est_h, None, prefer_left);
      self.pin_all_node_positions(true);
      Some(pos)
    } else {
      None
    };

    let copy_prefix = format!("{}_copy", sel.id);
    let (new_id, _) = next_unique_id(&self.doc, &copy_prefix);

    let duplicated = match &mut self.doc.diagram {
      Diagram::Arch(arch) => {
        let mut found = false;
        for layer in &mut arch.layers {
          if let Some(orig) = layer.nodes.iter().find(|n| n.id == sel.id).cloned() {
            let (row, col, span) = next_arch_slot(layer);
            let mut copy = orig;
            copy.id = new_id.clone();
            copy.title = format!("{} Copy", copy.title);
            copy.row = row;
            copy.col = col;
            copy.span = span;
            copy.enclose.clear();
            layer.nodes.push(copy);
            found = true;
            break;
          }
        }
        found
      }
      Diagram::Mindmap(mm) => {
        if sel.id == mm.root.id {
          self.doc = before;
          return Err(
            "Cannot duplicate the mindmap root node; use Add Node to append a branch.".to_owned(),
          );
        }
        duplicate_mindmap_sibling(&mut mm.root, &sel.id, &new_id)
      }
      Diagram::Sequence(seq) => {
        if let Some(idx) = seq.participants.iter().position(|p| p.id == sel.id) {
          let mut copy = seq.participants[idx].clone();
          copy.id = new_id.clone();
          copy.label = format!("{} Copy", copy.label);
          seq.participants.insert(idx + 1, copy);
          true
        } else {
          false
        }
      }
      Diagram::Flowchart(flow) => {
        if let Some(idx) = flow.nodes.iter().position(|n| n.id == sel.id) {
          let mut copy = flow.nodes[idx].clone();
          copy.id = new_id.clone();
          copy.label = format!("{} Copy", copy.label);
          copy.group = None;
          flow.nodes.insert(idx + 1, copy);
          true
        } else {
          false
        }
      }
      Diagram::Class(cd) => {
        if let Some(idx) = cd.classes.iter().position(|c| c.id == sel.id) {
          let mut copy = cd.classes[idx].clone();
          copy.id = new_id.clone();
          copy.name = format!("{}Copy", copy.name);
          copy.package = None;
          cd.classes.insert(idx + 1, copy);
          true
        } else {
          false
        }
      }
      Diagram::Er(er) => {
        if let Some(idx) = er.entities.iter().position(|e| e.id == sel.id) {
          let mut copy = er.entities[idx].clone();
          copy.id = new_id.clone();
          copy.name = format!("{}_copy", copy.name);
          copy.group = None;
          er.entities.insert(idx + 1, copy);
          true
        } else {
          false
        }
      }
      Diagram::State(sd) => {
        if let Some(idx) = sd.states.iter().position(|s| s.id == sel.id) {
          let mut copy = sd.states[idx].clone();
          copy.id = new_id.clone();
          copy.label = format!("{} Copy", copy.label);
          copy.region = None;
          if matches!(copy.kind, StateKind::Initial | StateKind::Final) {
            copy.kind = StateKind::Normal;
          }
          sd.states.insert(idx + 1, copy);
          true
        } else {
          false
        }
      }
    };

    if !duplicated {
      self.doc = before;
      return Err(format!(
        "Selected node '{}' could not be duplicated.",
        sel.id
      ));
    }

    if let Some((slot_x, slot_y)) = slot {
      let is_seq = self.doc.kind() == DiagramKind::Sequence;
      self.doc.overrides.nodes.insert(
        new_id.clone(),
        NodeOverride {
          x: Some(slot_x),
          y: if is_seq { None } else { Some(slot_y) },
          ..NodeOverride::default()
        },
      );
    }

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: new_id.clone(),
      kind: EntityKind::Node,
    }));
    self
      .history
      .push(before, format!("Duplicate Node {}", sel.id));
    Ok(new_id)
  }

  /// Sets or clears a node's semantic tone override (`overrides.nodes[id].tone`) with Undo support.
  pub fn set_node_tone(&mut self, node_id: &str, tone: Option<Tone>) -> Result<(), String> {
    let mut ov = self
      .doc
      .overrides
      .nodes
      .get(node_id)
      .cloned()
      .unwrap_or_default();
    ov.tone = tone;
    self.set_node_override(node_id, ov, true)
  }

  /// Sets or clears an edge's semantic tone override (clearing custom hex color so tone takes effect).
  pub fn set_edge_tone(&mut self, edge_key: &str, tone: Option<Tone>) -> Result<(), String> {
    let mut ov = self
      .doc
      .overrides
      .edges
      .get(edge_key)
      .cloned()
      .unwrap_or_default();
    ov.tone = tone;
    ov.color = None;
    self.set_edge_override(edge_key, ov, true)
  }

  fn build_edge_color_override(
    &self,
    edge_key: &str,
    raw_hex: Option<&str>,
  ) -> Result<EdgeOverride, String> {
    let normalized = match raw_hex.map(str::trim).filter(|s| !s.is_empty()) {
      Some(raw) => Some(normalize_hex_color(raw).ok_or_else(|| {
        format!("Invalid hex color '{raw}'. Expected #RGB or #RRGGBB (e.g. #2563EB).")
      })?),
      None => None,
    };
    let mut ov = self
      .doc
      .overrides
      .edges
      .get(edge_key)
      .cloned()
      .unwrap_or_default();
    ov.color = normalized;
    if ov.color.is_some() {
      ov.tone = None;
    }
    Ok(ov)
  }

  /// Live-previews a custom HEX stroke color on an edge without pushing per-event
  /// Undo entries (paired with `ColorPicker::on_value_change`).
  pub fn preview_edge_color(
    &mut self,
    edge_key: &str,
    raw_hex: Option<&str>,
  ) -> Result<(), String> {
    let ov = self.build_edge_color_override(edge_key, raw_hex)?;
    self.preview_edge_override(edge_key, ov)
  }

  /// Commits a custom HEX stroke color on an edge (paired with `ColorPicker::on_value_commit`),
  /// recording at most one Undo snapshot back to the pre-preview baseline.
  pub fn commit_edge_color(&mut self, edge_key: &str, raw_hex: Option<&str>) -> Result<(), String> {
    let ov = self.build_edge_color_override(edge_key, raw_hex)?;
    self.commit_edge_override(edge_key, ov)
  }

  /// Sets or clears an edge's custom HEX stroke color (`#RGB` / `#RRGGBB`), validating before commit.
  pub fn set_edge_color(&mut self, edge_key: &str, raw_hex: Option<&str>) -> Result<(), String> {
    let ov = self.build_edge_color_override(edge_key, raw_hex)?;
    self.set_edge_override(edge_key, ov, true)
  }

  /// Sets or clears an edge's flow animation override (`None` = inherit diagram default).
  pub fn set_edge_animated(
    &mut self,
    edge_key: &str,
    animated: Option<bool>,
  ) -> Result<(), String> {
    let mut ov = self
      .doc
      .overrides
      .edges
      .get(edge_key)
      .cloned()
      .unwrap_or_default();
    ov.animated = animated;
    self.set_edge_override(edge_key, ov, true)
  }

  /// Toggles an edge's effective flow animation state, returning the new active boolean.
  pub fn toggle_edge_animated(&mut self, edge_key: &str) -> Result<bool, String> {
    let cur_ov = self
      .doc
      .overrides
      .edges
      .get(edge_key)
      .and_then(|o| o.animated);
    let effective = cur_ov.unwrap_or_else(|| self.doc.kind().default_flow_animated());
    let next = !effective;
    self.set_edge_animated(edge_key, Some(next))?;
    Ok(next)
  }

  /// Nudges the currently selected node by `(dx, dy)` pixels (locking `dy = 0` for `sequence`).
  pub fn nudge_selected_node(&mut self, dx: f64, dy: f64) -> Result<bool, String> {
    let Some(sel) = self.selected.clone() else {
      return Ok(false);
    };
    if sel.kind != EntityKind::Node {
      return Ok(false);
    }
    let eff_dy = if self.doc.kind() == DiagramKind::Sequence {
      0.0
    } else {
      dy
    };
    self.commit_node_drag(&sel.id, dx, eff_dy)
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

  fn parse_theme_token_override(
    &self,
    field: ThemeTokenField,
    raw_value: &str,
  ) -> Result<Option<String>, String> {
    let trimmed = raw_value.trim();
    if trimmed.is_empty() {
      return Ok(None);
    }
    let normalized = normalize_hex_color(trimmed).ok_or_else(|| {
      format!("Invalid hex color '{trimmed}'. Expected #RGB or #RRGGBB (e.g. #2563EB).")
    })?;
    let defaults = ResolvedTheme::resolve(&ThemeConfig {
      preset: self.doc.theme.preset,
      tokens: ThemeTokens::default(),
      ..ThemeConfig::default()
    });
    let preset_default = match field {
      ThemeTokenField::Bg => defaults.bg.as_str(),
      ThemeTokenField::Surface => defaults.surface.as_str(),
      ThemeTokenField::Border => defaults.border.as_str(),
      ThemeTokenField::Ink => defaults.ink.as_str(),
      ThemeTokenField::Muted => defaults.muted.as_str(),
      ThemeTokenField::Accent => defaults.accent.as_str(),
    };
    if normalized.eq_ignore_ascii_case(preset_default) {
      Ok(None)
    } else {
      Ok(Some(normalized))
    }
  }

  fn apply_parsed_theme_token_override(
    &mut self,
    field: ThemeTokenField,
    next_val: Option<String>,
    record_history: bool,
  ) -> Result<(), String> {
    if record_history {
      self.flush_pending_history();
    }
    let before = self.doc.clone();
    let slot = match field {
      ThemeTokenField::Bg => &mut self.doc.theme.tokens.bg,
      ThemeTokenField::Surface => &mut self.doc.theme.tokens.surface,
      ThemeTokenField::Border => &mut self.doc.theme.tokens.border,
      ThemeTokenField::Ink => &mut self.doc.theme.tokens.ink,
      ThemeTokenField::Muted => &mut self.doc.theme.tokens.muted,
      ThemeTokenField::Accent => &mut self.doc.theme.tokens.accent,
    };
    if *slot == next_val {
      return Ok(());
    }
    *slot = next_val;
    self.rerender_from_doc(true)?;
    if record_history {
      self
        .history
        .push(before, format!("Theme token {:?}", field));
    }
    Ok(())
  }

  /// Live-previews a whitelisted theme token edit without pushing per-event
  /// Undo entries (paired with `ColorPicker::on_value_change`).
  pub fn preview_theme_token(
    &mut self,
    field: ThemeTokenField,
    raw_value: &str,
  ) -> Result<(), String> {
    let next_val = self.parse_theme_token_override(field, raw_value)?;
    self.capture_pending_history(format!("Theme token {:?}", field));
    self.apply_parsed_theme_token_override(field, next_val, false)
  }

  /// Commits a whitelisted theme token edit (paired with `ColorPicker::on_value_commit`),
  /// recording at most one Undo snapshot back to the pre-preview baseline.
  pub fn commit_theme_token(
    &mut self,
    field: ThemeTokenField,
    raw_value: &str,
  ) -> Result<(), String> {
    let next_val = self.parse_theme_token_override(field, raw_value)?;
    let label = format!("Theme token {:?}", field);
    let baseline = match self.pending_history_before.take() {
      Some((prev, prev_label)) if prev_label == label => prev,
      Some((prev, prev_label)) => {
        if prev != self.doc {
          self.history.push(prev, prev_label);
        }
        self.doc.clone()
      }
      None => self.doc.clone(),
    };
    self.apply_parsed_theme_token_override(field, next_val, false)?;
    if self.doc != baseline {
      self.history.push(baseline, label);
    }
    Ok(())
  }

  /// Updates a single whitelisted theme token (`bg`/`surface`/`border`/`ink`/`muted`/`accent`)
  /// and records an Undo snapshot.
  pub fn set_theme_token(&mut self, field: ThemeTokenField, raw_value: &str) -> Result<(), String> {
    let next_val = self.parse_theme_token_override(field, raw_value)?;
    self.apply_parsed_theme_token_override(field, next_val, true)
  }

  /// Clears all custom theme token overrides back to preset defaults.
  pub fn reset_theme_tokens(&mut self) -> Result<bool, String> {
    self.flush_pending_history();
    if self.doc.theme.tokens.is_empty() {
      return Ok(false);
    }
    let before = self.doc.clone();
    self.doc.theme.tokens = ThemeTokens::default();
    self.rerender_from_doc(true)?;
    self.history.push(before, "Reset theme tokens");
    Ok(true)
  }

  /// Selects `target_id` and centers the viewport camera on its laid-out bounding box.
  pub fn focus_entity(
    &mut self,
    target_id: &str,
    viewport_w: f64,
    viewport_h: f64,
  ) -> Option<ViewportCamera> {
    let rect = self.entity_bounds(target_id)?;
    let kind = find_outline_entity(&self.outline, target_id)
      .map(|s| s.kind)
      .unwrap_or_else(|| self.infer_entity_kind(target_id));
    self.selected = Some(EntitySelection {
      id: target_id.to_owned(),
      kind,
    });
    let next_cam = self.camera.focus_rect(rect, viewport_w, viewport_h);
    self.camera = next_cam;
    Some(next_cam)
  }

  fn infer_entity_kind(&self, target_id: &str) -> EntityKind {
    let scene = &self.rendered.scene;
    if scene.edges.iter().any(|e| e.key == target_id) {
      EntityKind::Edge
    } else if scene.groups.iter().any(|g| g.id == target_id) {
      EntityKind::Group
    } else if scene.labels.iter().any(|l| l.target_id == target_id) {
      EntityKind::Label
    } else {
      EntityKind::Node
    }
  }

  /// Exports Light / Dark SVG, PNG, and/or vector PDF artifacts into `opts.output_dir`.
  pub fn export_bundle(&mut self, opts: &ExportOptions) -> Result<Vec<ExportArtifact>, String> {
    if !opts.svg && !opts.png && !opts.pdf {
      return Err("Select at least one output format (SVG, PNG, or PDF).".to_owned());
    }
    if opts.png && (!opts.png_scale.is_finite() || opts.png_scale <= 0.0 || opts.png_scale > 8.0) {
      return Err(format!("Invalid PNG scale: {}", opts.png_scale));
    }

    fs::create_dir_all(&opts.output_dir).map_err(|e| {
      format!(
        "failed to create export directory {}: {e}",
        opts.output_dir.display()
      )
    })?;

    let presets: Vec<(ThemePreset, &'static str)> = match opts.themes {
      ExportThemeMode::Both => vec![
        (ThemePreset::EditorialLight, "light"),
        (ThemePreset::EditorialDark, "dark"),
      ],
      ExportThemeMode::Light => vec![(ThemePreset::EditorialLight, "light")],
      ExportThemeMode::Dark => vec![(ThemePreset::EditorialDark, "dark")],
      ExportThemeMode::Current => {
        let p = self.doc.theme.preset;
        vec![(p, p.file_suffix())]
      }
      ExportThemeMode::All => ThemePreset::ALL
        .iter()
        .map(|&p| (p, p.file_suffix()))
        .collect(),
    };

    let slug = sanitize_file_slug(&self.doc.meta.slug);
    let mut artifacts = Vec::new();
    let target = RenderTarget::from_outputs(opts.svg, opts.png || opts.pdf);

    for (preset, suffix) in presets {
      let mut themed_doc = self.doc.clone();
      themed_doc.theme.preset = preset;
      let rendered = self
        .engine
        .render_with_target(&themed_doc, target)
        .map_err(|e| format!("render failed for {suffix} theme: {e}"))?;

      if opts.svg {
        let path = opts.output_dir.join(format!("{slug}.{suffix}.svg"));
        fs::write(&path, rendered.svg.as_bytes())
          .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        artifacts.push(ExportArtifact {
          path,
          theme: suffix,
          format: "svg",
          bytes: rendered.svg.len(),
        });
      }

      if opts.png && opts.pdf {
        let (png_bytes, pdf_bytes) = self
          .engine
          .export_png_and_pdf(&rendered, opts.png_scale)
          .map_err(|e| format!("PNG/PDF export failed for {suffix} theme: {e}"))?;
        let png_path = opts.output_dir.join(format!("{slug}.{suffix}.png"));
        fs::write(&png_path, &png_bytes)
          .map_err(|e| format!("failed to write {}: {e}", png_path.display()))?;
        artifacts.push(ExportArtifact {
          path: png_path,
          theme: suffix,
          format: "png",
          bytes: png_bytes.len(),
        });
        let pdf_path = opts.output_dir.join(format!("{slug}.{suffix}.pdf"));
        fs::write(&pdf_path, &pdf_bytes)
          .map_err(|e| format!("failed to write {}: {e}", pdf_path.display()))?;
        artifacts.push(ExportArtifact {
          path: pdf_path,
          theme: suffix,
          format: "pdf",
          bytes: pdf_bytes.len(),
        });
      } else if opts.png {
        let png_bytes = self
          .engine
          .export_png(&rendered, opts.png_scale)
          .map_err(|e| format!("PNG export failed for {suffix} theme: {e}"))?;
        let png_path = opts.output_dir.join(format!("{slug}.{suffix}.png"));
        fs::write(&png_path, &png_bytes)
          .map_err(|e| format!("failed to write {}: {e}", png_path.display()))?;
        artifacts.push(ExportArtifact {
          path: png_path,
          theme: suffix,
          format: "png",
          bytes: png_bytes.len(),
        });
      } else if opts.pdf {
        let pdf_bytes = self
          .engine
          .export_pdf(&rendered)
          .map_err(|e| format!("PDF export failed for {suffix} theme: {e}"))?;
        let pdf_path = opts.output_dir.join(format!("{slug}.{suffix}.pdf"));
        fs::write(&pdf_path, &pdf_bytes)
          .map_err(|e| format!("failed to write {}: {e}", pdf_path.display()))?;
        artifacts.push(ExportArtifact {
          path: pdf_path,
          theme: suffix,
          format: "pdf",
          bytes: pdf_bytes.len(),
        });
      }
    }

    Ok(artifacts)
  }

  /// Suggests a default filename (`<slug>.<theme>.<ext>`) for single-file "Export As...".
  #[must_use]
  pub fn suggested_single_export_filename(&self, format: SingleExportFormat) -> String {
    let slug = sanitize_file_slug(&self.doc.meta.slug);
    let suffix = self.doc.theme.preset.file_suffix();
    format!("{slug}.{suffix}.{}", format.extension())
  }

  /// Exports the active diagram in its current theme to a single explicit target `path`.
  pub fn export_single_file(
    &mut self,
    path: &Path,
    format: SingleExportFormat,
    png_scale: f32,
  ) -> Result<ExportArtifact, String> {
    if format == SingleExportFormat::Png
      && (!png_scale.is_finite() || png_scale <= 0.0 || png_scale > 8.0)
    {
      return Err(format!("Invalid PNG scale: {png_scale}"));
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
      fs::create_dir_all(parent)
        .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
    }

    let suffix = self.doc.theme.preset.file_suffix();
    let bytes = match format {
      SingleExportFormat::Svg => {
        let data = self.rendered.svg.as_bytes();
        fs::write(path, data).map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        data.len()
      }
      SingleExportFormat::Png => {
        self.ensure_usvg_ready()?;
        let png_bytes = self
          .engine
          .export_png(&self.rendered, png_scale)
          .map_err(|e| format!("PNG export failed: {e}"))?;
        fs::write(path, &png_bytes)
          .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        png_bytes.len()
      }
      SingleExportFormat::Pdf => {
        self.ensure_usvg_ready()?;
        let pdf_bytes = self
          .engine
          .export_pdf(&self.rendered)
          .map_err(|e| format!("PDF export failed: {e}"))?;
        fs::write(path, &pdf_bytes)
          .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        pdf_bytes.len()
      }
    };

    Ok(ExportArtifact {
      path: path.to_path_buf(),
      theme: suffix,
      format: format.extension(),
      bytes,
    })
  }

  /// Lazily populates `self.rendered.svg_usvg` on demand before PNG / RGBA / PDF export
  /// so interactive previews stay on `RenderTarget::BrowserOnly`.
  fn ensure_usvg_ready(&mut self) -> Result<(), String> {
    if self.rendered.svg_usvg.is_empty() {
      let usvg_rendered = self
        .engine
        .render_with_target(&self.doc, RenderTarget::UsvgOnly)
        .map_err(|e| format!("export SVG generation failed: {e}"))?;
      self.rendered.svg_usvg = usvg_rendered.svg_usvg;
    }
    Ok(())
  }

  /// Rasterizes the active diagram into straight RGBA pixels ready for OS clipboard transfer.
  pub fn render_clipboard_rgba(&mut self, scale: f32) -> Result<RgbaImage, String> {
    if !scale.is_finite() || scale <= 0.0 || scale > 8.0 {
      return Err(format!("Invalid clipboard PNG scale: {scale}"));
    }
    self.ensure_usvg_ready()?;
    self
      .engine
      .export_rgba(&self.rendered, scale)
      .map_err(|e| format!("clipboard PNG rasterization failed: {e}"))
  }

  /// Encodes the active diagram directly to lossless PNG bytes with exact pixel dimensions
  /// for native OS PNG pasteboard writes (bypassing macOS `NSImage`/`ImageIO` TIFF transcoding).
  pub fn render_clipboard_png(&mut self, scale: f32) -> Result<ClipboardPng, String> {
    if !scale.is_finite() || scale <= 0.0 || scale > 8.0 {
      return Err(format!("Invalid clipboard PNG scale: {scale}"));
    }
    self.ensure_usvg_ready()?;
    let bytes = self
      .engine
      .export_png(&self.rendered, scale)
      .map_err(|e| format!("clipboard PNG export failed: {e}"))?;
    let (width, height) = crate::clipboard::validate_png_bytes(&bytes)?;
    Ok(ClipboardPng {
      width,
      height,
      bytes,
    })
  }

  /// Returns the current pure standard SVG markup for clipboard copy.
  #[must_use]
  pub fn clipboard_svg(&self) -> &str {
    &self.rendered.svg
  }

  /// Serializes the active document (including live overrides) in the current IR format
  /// (`YAML` or `JSON`) for clipboard copy.
  pub fn clipboard_ir(&self) -> Result<String, String> {
    serialize_doc(&self.doc, self.format)
  }

  /// Suggests a sensible default export directory next to the open file or `./exports`.
  #[must_use]
  pub fn default_export_dir(&self) -> PathBuf {
    if let Some(parent) = self.file_path.as_deref().and_then(Path::parent) {
      return parent.join("exports");
    }
    PathBuf::from("exports")
  }

  /// Builds the searchable command palette action catalog in English.
  #[must_use]
  pub fn build_command_actions(&self) -> Vec<CommandAction> {
    self.build_command_actions_for_locale(UiLocale::En)
  }

  /// Builds the searchable command palette action catalog localized for `locale`,
  /// keeping English search aliases in `zh-CN` mode so both Chinese and English queries match.
  #[must_use]
  pub fn build_command_actions_for_locale(&self, locale: UiLocale) -> Vec<CommandAction> {
    let mk = |id: &str,
              group: &'static str,
              en: &'static str,
              zh: &'static str,
              shortcut: Option<&'static str>| CommandAction {
      id: id.to_owned(),
      group,
      label: locale.t(en, zh).to_owned(),
      keywords: if locale.is_zh() {
        en.to_owned()
      } else {
        String::new()
      },
      shortcut,
    };

    let mut actions = vec![
      mk(
        "cmd:new-diagram",
        "Actions",
        "New Diagram from Template...",
        "从模板新建图表…",
        Some("⌘N"),
      ),
      mk(
        "cmd:open-file",
        "Actions",
        "Open Diagram File...",
        "打开图表文件…",
        Some("⌘O"),
      ),
      mk(
        "cmd:save-as",
        "Actions",
        "Save Diagram As...",
        "图表另存为…",
        Some("⇧⌘S"),
      ),
      mk(
        "cmd:import-mermaid",
        "Actions",
        "Import from Mermaid...",
        "导入 Mermaid 代码…",
        Some("⇧⌘M"),
      ),
      mk(
        "cmd:copy-png",
        "Actions",
        "Copy PNG Image (2x) to Clipboard",
        "拷贝 PNG 图片 (2x) 到剪贴板",
        Some("⇧⌘C"),
      ),
      mk(
        "cmd:copy-svg",
        "Actions",
        "Copy Pure SVG to Clipboard",
        "拷贝纯标准 SVG 到剪贴板",
        Some("⌥⌘C"),
      ),
      mk(
        "cmd:copy-ir",
        "Actions",
        "Copy IR Source (YAML/JSON)",
        "拷贝 IR 源码 (YAML/JSON)",
        None,
      ),
      mk(
        "cmd:export-svg-as",
        "Actions",
        "Export SVG As...",
        "导出 SVG 为…",
        None,
      ),
      mk(
        "cmd:export-png-as",
        "Actions",
        "Export PNG As...",
        "导出 PNG 为…",
        None,
      ),
      mk(
        "cmd:export-pdf-as",
        "Actions",
        "Export PDF As...",
        "导出 PDF 为…",
        None,
      ),
      mk(
        "cmd:export-dual",
        "Actions",
        "Export Dual-Theme SVG + PNG + PDF",
        "批量导出双主题 SVG + PNG + PDF",
        Some("⇧⌘E"),
      ),
      mk(
        "cmd:export-all",
        "Actions",
        "Export All 5 Themes Bundle",
        "批量导出全部 5 套主题",
        None,
      ),
      mk(
        "cmd:fit",
        "Actions",
        "Fit Canvas to Viewport",
        "画布适配视口",
        Some("⌘0"),
      ),
      mk(
        "cmd:reload-disk",
        "Actions",
        "Reload Active File from Disk",
        "从磁盘重载当前文件",
        Some("⌘R"),
      ),
      mk(
        "cmd:toggle-left-panel",
        "View",
        "Toggle Left Sidebar (Outline & IR)",
        "切换左侧栏（大纲与 IR）",
        Some("⌘["),
      ),
      mk(
        "cmd:toggle-right-panel",
        "View",
        "Toggle Right Sidebar (Inspector)",
        "切换右侧栏（属性检查器）",
        Some("⌘]"),
      ),
      mk(
        "cmd:toggle-zen-mode",
        "View",
        "Toggle Zen Focus Mode (Hide Both Sidebars)",
        "切换专注模式（隐藏两侧栏）",
        Some("⌘\\"),
      ),
      mk(
        "cmd:toggle-minimap",
        "View",
        "Toggle Canvas Minimap Navigator",
        "切换画布缩略导览图",
        Some("M"),
      ),
      mk(
        "cmd:shortcuts",
        "View",
        "Keyboard Shortcuts Reference",
        "快捷键速查表",
        Some("?"),
      ),
      mk(
        "cmd:flow-hover",
        "Actions",
        "Flow Animation: On Hover (0% Idle CPU)",
        "连线流动：悬停流动（空闲 0% CPU）",
        None,
      ),
      mk(
        "cmd:flow-auto",
        "Actions",
        "Flow Animation: Auto (Flowchart & Class)",
        "连线流动：自动（流程图与类图）",
        None,
      ),
      mk(
        "cmd:flow-all",
        "Actions",
        "Flow Animation: All Edges",
        "连线流动：全部连线",
        None,
      ),
      mk(
        "cmd:flow-marked",
        "Actions",
        "Flow Animation: Marked Edges Only",
        "连线流动：仅标记连线",
        None,
      ),
      mk(
        "cmd:flow-off",
        "Actions",
        "Flow Animation: Off (Pause All)",
        "连线流动：关闭（暂停全部）",
        None,
      ),
      mk(
        "cmd:theme-light",
        "Actions",
        "Switch Theme: Editorial Light",
        "切换图表主题：编辑浅色 (Editorial Light)",
        None,
      ),
      mk(
        "cmd:theme-dark",
        "Actions",
        "Switch Theme: Editorial Dark",
        "切换图表主题：编辑深色 (Editorial Dark)",
        None,
      ),
      mk(
        "cmd:theme-blueprint",
        "Actions",
        "Switch Theme: Blueprint",
        "切换图表主题：工程蓝图 (Blueprint)",
        None,
      ),
      mk(
        "cmd:theme-academic",
        "Actions",
        "Switch Theme: Academic",
        "切换图表主题：学术论文 (Academic)",
        None,
      ),
      mk(
        "cmd:theme-sketch",
        "Actions",
        "Switch Theme: Sketch",
        "切换图表主题：手绘草图 (Sketch)",
        None,
      ),
      mk(
        "cmd:settings",
        "Actions",
        "Open Studio Settings…",
        "打开应用设置（语言、外观与字体）…",
        Some("⌘,"),
      ),
      mk(
        "cmd:editor-font",
        "Actions",
        "Code Editor Font & Size…",
        "代码编辑器字体与字号…",
        None,
      ),
      mk(
        "cmd:undo",
        "Actions",
        "Undo Last Edit",
        "撤销上一步编辑",
        Some("⌘Z"),
      ),
      mk(
        "cmd:redo",
        "Actions",
        "Redo Last Edit",
        "重做上一步编辑",
        Some("⇧⌘Z"),
      ),
      mk(
        "cmd:add-node",
        "Edit",
        "Add Semantic Node",
        "添加语义节点",
        None,
      ),
      mk(
        "cmd:duplicate-node",
        "Edit",
        "Duplicate Selected Node",
        "复制选中节点",
        Some("⌘D"),
      ),
      mk(
        "cmd:connect-canvas",
        "Edit",
        "Connect from Selected Node on Canvas",
        "在画布上从选中节点开始连线",
        Some("C"),
      ),
      mk(
        "cmd:connect-node",
        "Edit",
        "Connect Selected Node to…",
        "将选中节点连接至…",
        None,
      ),
      mk(
        "cmd:auto-layout",
        "Edit",
        "Auto-Layout Diagram (Clear Pinned Positions)",
        "自动重排图表（清空固定坐标）",
        None,
      ),
      mk(
        "cmd:delete-selected",
        "Actions",
        "Delete Selected Node / Edge",
        "删除选中节点 / 连线",
        Some("⌫"),
      ),
      mk(
        "cmd:prune-orphans",
        "Actions",
        "Prune Orphan Overrides",
        "清理孤立视觉覆写",
        None,
      ),
      mk(
        "cmd:reset-overrides",
        "Actions",
        "Reset All Visual Overrides",
        "重置全部视觉覆写",
        None,
      ),
    ];

    for kind in DiagramKind::ALL {
      let en_lbl = format!("New Diagram: {}", kind.label());
      actions.push(CommandAction {
        id: format!("new:{}", kind.as_str()),
        group: "Templates",
        label: if locale.is_zh() {
          format!("新建图表：{}", i18n::diagram_kind_label(locale, kind))
        } else {
          en_lbl.clone()
        },
        keywords: if locale.is_zh() {
          en_lbl
        } else {
          String::new()
        },
        shortcut: None,
      });
    }

    for sample in BuiltInSample::ALL {
      let en_lbl = format!("Open Sample: {}", sample.label());
      actions.push(CommandAction {
        id: format!("sample:{}", sample.id()),
        group: "Samples",
        label: if locale.is_zh() {
          format!("打开示例：{}", i18n::sample_label(locale, sample))
        } else {
          en_lbl.clone()
        },
        keywords: if locale.is_zh() {
          en_lbl
        } else {
          String::new()
        },
        shortcut: None,
      });
    }

    collect_outline_actions(&self.outline, locale, &mut actions);
    actions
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

  /// Reads the diagram-specific semantic fields of an edge across all 7 diagram kinds.
  #[must_use]
  pub fn edge_semantics(&self, edge_key: &str) -> Option<EdgeSemantics> {
    let key = edge_key.trim();
    match &self.doc.diagram {
      Diagram::Arch(arch) => find_edge_by_key(&arch.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| EdgeSemantics::Arch {
        kind: e.kind,
        bidirectional: e.bidirectional,
        step: e.step,
      }),
      Diagram::Mindmap(mm) => find_edge_by_key(&mm.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| EdgeSemantics::Mindmap { kind: r.kind }),
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
        find_seq_message(&seq.events, key, &mut pair_counts).map(|m| EdgeSemantics::Sequence {
          kind: m.kind,
          activate: m.activate,
          deactivate: m.deactivate,
        })
      }
      Diagram::Flowchart(flow) => find_edge_by_key(&flow.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| EdgeSemantics::Flowchart {
        kind: e.kind,
        bidirectional: e.bidirectional,
      }),
      Diagram::Class(cd) => find_edge_by_key(&cd.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| EdgeSemantics::Class {
        kind: r.kind,
        from_cardinality: r.from_cardinality.clone(),
        to_cardinality: r.to_cardinality.clone(),
      }),
      Diagram::Er(er) => find_edge_by_key(&er.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| EdgeSemantics::Er {
        from_card: r.from_card,
        to_card: r.to_card,
        identifying: r.identifying,
      }),
      Diagram::State(sd) => find_edge_by_key(&sd.transitions, key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .map(|t| EdgeSemantics::State {
        kind: t.kind,
        action: t.action.clone(),
      }),
    }
  }

  fn inline_edge_visual_fields(
    &self,
    key: &str,
  ) -> Option<(
    Option<EdgeLineStyle>,
    Option<EdgeMarker>,
    Option<EdgeMarker>,
  )> {
    match &self.doc.diagram {
      Diagram::Arch(arch) => find_edge_by_key(&arch.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| (e.line_style, e.start_marker, e.end_marker)),
      Diagram::Mindmap(mm) => find_edge_by_key(&mm.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| (r.line_style, r.start_marker, r.end_marker)),
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
        find_seq_message(&seq.events, key, &mut pair_counts)
          .map(|m| (m.line_style, m.start_marker, m.end_marker))
      }
      Diagram::Flowchart(flow) => find_edge_by_key(&flow.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| (e.line_style, e.start_marker, e.end_marker)),
      Diagram::Class(cd) => find_edge_by_key(&cd.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| (r.line_style, r.start_marker, r.end_marker)),
      Diagram::Er(er) => find_edge_by_key(&er.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| (r.line_style, r.start_marker, r.end_marker)),
      Diagram::State(sd) => find_edge_by_key(&sd.transitions, key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .map(|t| (t.line_style, t.start_marker, t.end_marker)),
    }
  }

  /// Resolves the effective WYSIWYG visual connector style (`line_style`, `start_marker`,
  /// `end_marker`, endpoint node titles, and semantic badge) for any edge across all 7 kinds.
  ///
  /// Visual precedence matches `specdraw-core` renderers:
  /// `overrides.edges.<key> > inline edge fields > semantic defaults`.
  #[must_use]
  pub fn edge_visual_style(&self, edge_key: &str) -> Option<EdgeVisualStyle> {
    let key = edge_key.trim();
    let sem = self.edge_semantics(key)?;
    let (from_id, to_id) = self.find_edge_endpoints(key)?;
    let label_map: HashMap<String, String> = self.connectable_node_options().into_iter().collect();
    let from_label = label_map
      .get(&from_id)
      .cloned()
      .unwrap_or_else(|| from_id.clone());
    let to_label = label_map
      .get(&to_id)
      .cloned()
      .unwrap_or_else(|| to_id.clone());

    let (def_line, def_start, def_end) = semantic_edge_visual_defaults(&sem);
    let (in_line, in_start, in_end) = self
      .inline_edge_visual_fields(key)
      .unwrap_or((None, None, None));
    let ov = self.doc.overrides.edges.get(key);
    let line_style = ov
      .and_then(|o| o.line_style)
      .or(in_line)
      .unwrap_or(def_line);
    let start_marker = ov
      .and_then(|o| o.start_marker)
      .or(in_start)
      .unwrap_or(def_start);
    let end_marker = ov.and_then(|o| o.end_marker).or(in_end).unwrap_or(def_end);
    let has_visual_override = ov.is_some_and(|o| {
      o.line_style.is_some() || o.start_marker.is_some() || o.end_marker.is_some()
    }) || in_line.is_some()
      || in_start.is_some()
      || in_end.is_some();
    let semantic_badge = describe_edge_visual_badge(
      &sem,
      line_style,
      start_marker,
      end_marker,
      has_visual_override,
    );

    Some(EdgeVisualStyle {
      from_id,
      to_id,
      from_label,
      to_label,
      line_style,
      start_marker,
      end_marker,
      semantic_badge,
      has_visual_override,
    })
  }

  /// Sets the complete WYSIWYG `(line_style, start_marker, end_marker)` of an edge
  /// across all 7 diagram kinds while keeping `from`/`to` unchanged and nodes at 0px delta.
  ///
  /// When the chosen tuple matches a canonical semantic form for the active diagram kind,
  /// writes directly to canonical semantic `diagram.*` fields and clears custom inline visual
  /// fields; otherwise writes exact `line_style` / `start_marker` / `end_marker` inline on the
  /// semantic edge (Option A) and clears redundant visual entries in `overrides.edges.<key>`.
  pub fn set_edge_visual_style(
    &mut self,
    edge_key: &str,
    line_style: EdgeLineStyle,
    start_marker: EdgeMarker,
    end_marker: EdgeMarker,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let cur = self
      .edge_visual_style(key)
      .ok_or_else(|| format!("Edge '{key}' was not found."))?;
    if cur.line_style == line_style
      && cur.start_marker == start_marker
      && cur.end_marker == end_marker
    {
      return Ok(false);
    }

    let before = self.doc.clone();
    let mut in_line: Option<EdgeLineStyle> = None;
    let mut in_start: Option<EdgeMarker> = None;
    let mut in_end: Option<EdgeMarker> = None;

    match &mut self.doc.diagram {
      Diagram::Class(cd) => {
        let Some(r) = find_edge_by_key_mut(&mut cd.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) else {
          return Err(format!("Relation '{key}' was not found."));
        };
        if let Some(matched) = match_canonical_class_relation(line_style, start_marker, end_marker)
        {
          r.kind = matched;
        } else {
          let (def_l, def_s, def_e) = class_relation_visual_defaults(r.kind);
          in_line = (line_style != def_l).then_some(line_style);
          in_start = (start_marker != def_s).then_some(start_marker);
          in_end = (end_marker != def_e).then_some(end_marker);
        }
        r.line_style = in_line;
        r.start_marker = in_start;
        r.end_marker = in_end;
      }
      Diagram::Er(er) => {
        let next_fc = start_marker.to_cardinality();
        let next_tc = end_marker.to_cardinality();
        let card_will_change = find_edge_by_key(&er.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        })
        .is_some_and(|r| {
          next_fc.is_some_and(|fc| fc != r.from_card) || next_tc.is_some_and(|tc| tc != r.to_card)
        });
        if card_will_change {
          self.pin_all_node_positions(false);
        }
        let Diagram::Er(er) = &mut self.doc.diagram else {
          unreachable!("diagram kind verified as Er");
        };
        let Some(r) = find_edge_by_key_mut(&mut er.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) else {
          return Err(format!("ER relation '{key}' was not found."));
        };
        if let Some(fc) = next_fc {
          r.from_card = fc;
        } else {
          in_start = Some(start_marker);
        }
        if let Some(tc) = next_tc {
          r.to_card = tc;
        } else {
          in_end = Some(end_marker);
        }
        match line_style {
          EdgeLineStyle::Solid => r.identifying = true,
          EdgeLineStyle::Dashed => r.identifying = false,
          EdgeLineStyle::Dotted | EdgeLineStyle::Thick => {
            in_line = Some(line_style);
          }
        }
        r.line_style = in_line;
        r.start_marker = in_start;
        r.end_marker = in_end;
      }
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        let Some(m) = find_seq_message_mut(&mut seq.events, key, &mut pair_counts) else {
          return Err(format!("Sequence message '{key}' was not found."));
        };
        if let Some(matched) = match_canonical_seq_message(line_style, start_marker, end_marker) {
          m.kind = matched;
        } else {
          let (def_l, def_s, def_e) = seq_message_visual_defaults(m.kind);
          in_line = (line_style != def_l).then_some(line_style);
          in_start = (start_marker != def_s).then_some(start_marker);
          in_end = (end_marker != def_e).then_some(end_marker);
        }
        m.line_style = in_line;
        m.start_marker = in_start;
        m.end_marker = in_end;
      }
      Diagram::Flowchart(flow) => {
        let Some(e) = find_edge_by_key_mut(&mut flow.edges, key, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        }) else {
          return Err(format!("Flowchart edge '{key}' was not found."));
        };
        apply_generic_edge_visual(
          &mut e.kind,
          Some(&mut e.bidirectional),
          line_style,
          start_marker,
          end_marker,
          &mut in_line,
          &mut in_start,
          &mut in_end,
        );
        e.line_style = in_line;
        e.start_marker = in_start;
        e.end_marker = in_end;
      }
      Diagram::Arch(arch) => {
        let Some(e) = find_edge_by_key_mut(&mut arch.edges, key, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        }) else {
          return Err(format!("Architecture edge '{key}' was not found."));
        };
        apply_generic_edge_visual(
          &mut e.kind,
          Some(&mut e.bidirectional),
          line_style,
          start_marker,
          end_marker,
          &mut in_line,
          &mut in_start,
          &mut in_end,
        );
        e.line_style = in_line;
        e.start_marker = in_start;
        e.end_marker = in_end;
      }
      Diagram::State(sd) => {
        let Some(t) = find_edge_by_key_mut(&mut sd.transitions, key, |t| {
          (t.id.as_deref(), t.from.as_str(), t.to.as_str())
        }) else {
          return Err(format!("State transition '{key}' was not found."));
        };
        apply_generic_edge_visual(
          &mut t.kind,
          None,
          line_style,
          start_marker,
          end_marker,
          &mut in_line,
          &mut in_start,
          &mut in_end,
        );
        t.line_style = in_line;
        t.start_marker = in_start;
        t.end_marker = in_end;
      }
      Diagram::Mindmap(mm) => {
        let Some(r) = find_edge_by_key_mut(&mut mm.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) else {
          return Err(format!("Mindmap relation '{key}' was not found."));
        };
        apply_generic_edge_visual(
          &mut r.kind,
          None,
          line_style,
          start_marker,
          end_marker,
          &mut in_line,
          &mut in_start,
          &mut in_end,
        );
        r.line_style = in_line;
        r.start_marker = in_start;
        r.end_marker = in_end;
      }
    }

    // Clear legacy visual entries in `overrides.edges.<key>` so inline edge fields stay single source of truth.
    self.update_edge_visual_override_fields(key, Some(None), Some(None), Some(None));

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(before, format!("Style Connector {key}"));
    Ok(true)
  }

  /// Updates only the line style (`Solid`/`Dashed`/`Dotted`/`Thick`) of an edge while
  /// preserving its current start and end markers.
  pub fn set_edge_line_style(
    &mut self,
    edge_key: &str,
    line_style: EdgeLineStyle,
  ) -> Result<bool, String> {
    let cur = self
      .edge_visual_style(edge_key)
      .ok_or_else(|| format!("Edge '{edge_key}' was not found."))?;
    self.set_edge_visual_style(edge_key, line_style, cur.start_marker, cur.end_marker)
  }

  /// Updates only the start endpoint marker of an edge while keeping `from`/`to`,
  /// line style, and end marker unchanged.
  pub fn set_edge_start_marker(
    &mut self,
    edge_key: &str,
    start_marker: EdgeMarker,
  ) -> Result<bool, String> {
    let cur = self
      .edge_visual_style(edge_key)
      .ok_or_else(|| format!("Edge '{edge_key}' was not found."))?;
    self.set_edge_visual_style(edge_key, cur.line_style, start_marker, cur.end_marker)
  }

  /// Updates only the end endpoint marker of an edge while keeping `from`/`to`,
  /// line style, and start marker unchanged.
  pub fn set_edge_end_marker(
    &mut self,
    edge_key: &str,
    end_marker: EdgeMarker,
  ) -> Result<bool, String> {
    let cur = self
      .edge_visual_style(edge_key)
      .ok_or_else(|| format!("Edge '{edge_key}' was not found."))?;
    self.set_edge_visual_style(edge_key, cur.line_style, cur.start_marker, end_marker)
  }

  /// Swaps the start and end endpoint markers in place without modifying `from`/`to`.
  pub fn swap_edge_markers(&mut self, edge_key: &str) -> Result<bool, String> {
    let cur = self
      .edge_visual_style(edge_key)
      .ok_or_else(|| format!("Edge '{edge_key}' was not found."))?;
    if cur.start_marker == cur.end_marker {
      return Ok(false);
    }
    self.set_edge_visual_style(edge_key, cur.line_style, cur.end_marker, cur.start_marker)
  }

  fn update_edge_visual_override_fields(
    &mut self,
    edge_key: &str,
    line_style: Option<Option<EdgeLineStyle>>,
    start_marker: Option<Option<EdgeMarker>>,
    end_marker: Option<Option<EdgeMarker>>,
  ) {
    let mut ov = self
      .doc
      .overrides
      .edges
      .get(edge_key)
      .cloned()
      .unwrap_or_default();
    if let Some(ls) = line_style {
      ov.line_style = ls;
    }
    if let Some(sm) = start_marker {
      ov.start_marker = sm;
    }
    if let Some(em) = end_marker {
      ov.end_marker = em;
    }
    if is_empty_edge_override(&ov) {
      self.doc.overrides.edges.remove(edge_key);
    } else {
      self.doc.overrides.edges.insert(edge_key.to_owned(), ov);
    }
  }

  /// Updates `kind: EdgeKind` on `arch`, `flowchart`, `state`, or `mindmap` edges with single-step Undo.
  pub fn set_edge_kind(&mut self, edge_key: &str, kind: EdgeKind) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let before = self.doc.clone();
    let had_line_ov = self
      .doc
      .overrides
      .edges
      .get(key)
      .is_some_and(|o| o.line_style.is_some());
    let updated = match &mut self.doc.diagram {
      Diagram::Arch(arch) => find_edge_by_key_mut(&mut arch.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| {
        let changed = e.kind != kind || e.line_style.is_some() || had_line_ov;
        e.kind = kind;
        e.line_style = None;
        changed
      }),
      Diagram::Flowchart(flow) => find_edge_by_key_mut(&mut flow.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| {
        let changed = e.kind != kind || e.line_style.is_some() || had_line_ov;
        e.kind = kind;
        e.line_style = None;
        changed
      }),
      Diagram::State(sd) => find_edge_by_key_mut(&mut sd.transitions, key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .map(|t| {
        let changed = t.kind != kind || t.line_style.is_some() || had_line_ov;
        t.kind = kind;
        t.line_style = None;
        changed
      }),
      Diagram::Mindmap(mm) => find_edge_by_key_mut(&mut mm.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| {
        let changed = r.kind != kind || r.line_style.is_some() || had_line_ov;
        r.kind = kind;
        r.line_style = None;
        changed
      }),
      _ => return Err("EdgeKind is not used on this diagram kind.".to_owned()),
    };

    match updated {
      None => Err(format!("Edge '{key}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        self.update_edge_visual_override_fields(key, Some(None), None, None);
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self
          .history
          .push(before, format!("Edge {key} -> {}", kind.label()));
        Ok(true)
      }
    }
  }

  /// Toggles `bidirectional` on `arch` or `flowchart` edges with single-step Undo.
  pub fn set_edge_bidirectional(
    &mut self,
    edge_key: &str,
    bidirectional: bool,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let before = self.doc.clone();
    let had_marker_ov = self
      .doc
      .overrides
      .edges
      .get(key)
      .is_some_and(|o| o.start_marker.is_some() || o.end_marker.is_some());
    let updated = match &mut self.doc.diagram {
      Diagram::Arch(arch) => find_edge_by_key_mut(&mut arch.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| {
        let changed = e.bidirectional != bidirectional
          || e.start_marker.is_some()
          || e.end_marker.is_some()
          || had_marker_ov;
        e.bidirectional = bidirectional;
        e.start_marker = None;
        e.end_marker = None;
        changed
      }),
      Diagram::Flowchart(flow) => find_edge_by_key_mut(&mut flow.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| {
        let changed = e.bidirectional != bidirectional
          || e.start_marker.is_some()
          || e.end_marker.is_some()
          || had_marker_ov;
        e.bidirectional = bidirectional;
        e.start_marker = None;
        e.end_marker = None;
        changed
      }),
      _ => return Err("Bidirectional toggle is only supported on arch and flowchart.".to_owned()),
    };

    match updated {
      None => Err(format!("Edge '{key}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        self.update_edge_visual_override_fields(key, None, Some(None), Some(None));
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(
          before,
          format!(
            "Edge {key} {}",
            if bidirectional {
              "Bidirectional"
            } else {
              "Directed"
            }
          ),
        );
        Ok(true)
      }
    }
  }

  /// Sets or clears the numbered step badge (`1..=20`) on an `arch` edge with single-step Undo.
  pub fn set_arch_edge_step(&mut self, edge_key: &str, step: Option<u8>) -> Result<bool, String> {
    self.flush_pending_history();
    if let Some(s) = step
      && !(1..=20).contains(&s)
    {
      return Err("Architecture edge step badge must be between 1 and 20.".to_owned());
    }
    let key = edge_key.trim();
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Arch(arch) => find_edge_by_key_mut(&mut arch.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| {
        let changed = e.step != step;
        e.step = step;
        changed
      }),
      _ => return Err("Step badges are only supported on architecture diagrams.".to_owned()),
    };

    match updated {
      None => Err(format!("Edge '{key}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(before, format!("Set Step Badge {key}"));
        Ok(true)
      }
    }
  }

  /// Updates the UML relationship type (`ClassRelationKind`) on a `class` edge
  /// and clears any custom line/marker overrides so the preset takes effect cleanly.
  pub fn set_class_relation_kind(
    &mut self,
    edge_key: &str,
    kind: ClassRelationKind,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let before = self.doc.clone();
    let had_vis_ov = self.doc.overrides.edges.get(key).is_some_and(|o| {
      o.line_style.is_some() || o.start_marker.is_some() || o.end_marker.is_some()
    });
    let updated = match &mut self.doc.diagram {
      Diagram::Class(cd) => find_edge_by_key_mut(&mut cd.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| {
        let changed = r.kind != kind
          || r.line_style.is_some()
          || r.start_marker.is_some()
          || r.end_marker.is_some()
          || had_vis_ov;
        r.kind = kind;
        r.line_style = None;
        r.start_marker = None;
        r.end_marker = None;
        changed
      }),
      _ => return Err("ClassRelationKind is only supported on UML class diagrams.".to_owned()),
    };

    match updated {
      None => Err(format!("Relation '{key}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        self.update_edge_visual_override_fields(key, Some(None), Some(None), Some(None));
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self
          .history
          .push(before, format!("UML Relation {key} -> {}", kind.label()));
        Ok(true)
      }
    }
  }

  /// Updates `from_cardinality` and `to_cardinality` on a UML `class` relation while
  /// freezing node positions so pill width changes never shift class boxes.
  pub fn set_class_relation_cardinalities(
    &mut self,
    edge_key: &str,
    from_card: Option<&str>,
    to_card: Option<&str>,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let next_from = from_card
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    let next_to = to_card
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);

    let unchanged = match &self.doc.diagram {
      Diagram::Class(cd) => find_edge_by_key(&cd.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .ok_or_else(|| format!("Relation '{key}' was not found."))
      .map(|r| r.from_cardinality == next_from && r.to_cardinality == next_to)?,
      _ => return Err("Multiplicity is only supported on UML class diagrams.".to_owned()),
    };
    if unchanged {
      return Ok(false);
    }

    let before = self.doc.clone();
    self.pin_all_node_positions(false);
    if let Diagram::Class(cd) = &mut self.doc.diagram
      && let Some(r) = find_edge_by_key_mut(&mut cd.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
    {
      r.from_cardinality = next_from;
      r.to_cardinality = next_to;
    }

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("Edit Multiplicity {key}"));
    Ok(true)
  }

  /// Updates Crow's-Foot `(from_card, to_card)` on an ER relationship while freezing
  /// entity positions at 0px delta and clearing any custom endpoint overrides.
  pub fn set_er_relation_cardinalities(
    &mut self,
    edge_key: &str,
    from_card: Cardinality,
    to_card: Cardinality,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let had_marker_ov = self
      .doc
      .overrides
      .edges
      .get(key)
      .is_some_and(|o| o.start_marker.is_some() || o.end_marker.is_some());
    let unchanged = match &self.doc.diagram {
      Diagram::Er(er) => find_edge_by_key(&er.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .ok_or_else(|| format!("ER relation '{key}' was not found."))
      .map(|r| {
        r.from_card == from_card
          && r.to_card == to_card
          && r.start_marker.is_none()
          && r.end_marker.is_none()
          && !had_marker_ov
      })?,
      _ => return Err("Crow's-Foot cardinality is only supported on ER diagrams.".to_owned()),
    };
    if unchanged {
      return Ok(false);
    }

    let before = self.doc.clone();
    self.pin_all_node_positions(false);
    if let Diagram::Er(er) = &mut self.doc.diagram
      && let Some(r) = find_edge_by_key_mut(&mut er.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
    {
      r.from_card = from_card;
      r.to_card = to_card;
      r.start_marker = None;
      r.end_marker = None;
    }
    self.update_edge_visual_override_fields(key, None, Some(None), Some(None));

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(
      before,
      format!(
        "ER Cardinality {key} ({}:{})",
        from_card.label(),
        to_card.label()
      ),
    );
    Ok(true)
  }

  /// Toggles solid (`identifying: true`) vs dashed (`identifying: false`) on an ER relation
  /// and clears any custom `line_style` override.
  pub fn set_er_relation_identifying(
    &mut self,
    edge_key: &str,
    identifying: bool,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let before = self.doc.clone();
    let had_line_ov = self
      .doc
      .overrides
      .edges
      .get(key)
      .is_some_and(|o| o.line_style.is_some());
    let updated = match &mut self.doc.diagram {
      Diagram::Er(er) => find_edge_by_key_mut(&mut er.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| {
        let changed = r.identifying != identifying || r.line_style.is_some() || had_line_ov;
        r.identifying = identifying;
        r.line_style = None;
        changed
      }),
      _ => return Err("Identifying toggle is only supported on ER diagrams.".to_owned()),
    };

    match updated {
      None => Err(format!("ER relation '{key}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        self.update_edge_visual_override_fields(key, Some(None), None, None);
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(
          before,
          format!(
            "ER Relation {key} -> {}",
            if identifying {
              "Identifying"
            } else {
              "Non-Identifying"
            }
          ),
        );
        Ok(true)
      }
    }
  }

  /// Updates `MessageKind` (`sync`/`async`/`return`/`error`) on a UML `sequence` message
  /// and clears any custom visual overrides so the preset takes effect cleanly.
  pub fn set_seq_message_kind(
    &mut self,
    edge_key: &str,
    kind: MessageKind,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let before = self.doc.clone();
    let had_vis_ov = self.doc.overrides.edges.get(key).is_some_and(|o| {
      o.line_style.is_some() || o.start_marker.is_some() || o.end_marker.is_some()
    });
    let updated = match &mut self.doc.diagram {
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        find_seq_message_mut(&mut seq.events, key, &mut pair_counts).map(|m| {
          let changed = m.kind != kind
            || m.line_style.is_some()
            || m.start_marker.is_some()
            || m.end_marker.is_some()
            || had_vis_ov;
          m.kind = kind;
          m.line_style = None;
          m.start_marker = None;
          m.end_marker = None;
          changed
        })
      }
      _ => return Err("MessageKind is only supported on sequence diagrams.".to_owned()),
    };

    match updated {
      None => Err(format!("Sequence message '{key}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        self.update_edge_visual_override_fields(key, Some(None), Some(None), Some(None));
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self
          .history
          .push(before, format!("Message {key} -> {}", kind.label()));
        Ok(true)
      }
    }
  }

  /// Updates `activate` / `deactivate` lifeline activation flags on a UML `sequence` message.
  pub fn set_seq_message_activation(
    &mut self,
    edge_key: &str,
    activate: bool,
    deactivate: bool,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        find_seq_message_mut(&mut seq.events, key, &mut pair_counts).map(|m| {
          let changed = m.activate != activate || m.deactivate != deactivate;
          m.activate = activate;
          m.deactivate = deactivate;
          changed
        })
      }
      _ => return Err("Activation flags are only supported on sequence diagrams.".to_owned()),
    };

    match updated {
      None => Err(format!("Sequence message '{key}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self
          .history
          .push(before, format!("Toggle Activation on {key}"));
        Ok(true)
      }
    }
  }

  /// Updates the `/ action` field on a UML `state` transition while keeping states at 0px delta.
  pub fn set_state_transition_action(
    &mut self,
    edge_key: &str,
    action: Option<&str>,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let next_action = action
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);

    let unchanged = match &self.doc.diagram {
      Diagram::State(sd) => find_edge_by_key(&sd.transitions, key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .ok_or_else(|| format!("State transition '{key}' was not found."))
      .map(|t| t.action == next_action)?,
      _ => return Err("Transition action is only supported on state diagrams.".to_owned()),
    };
    if unchanged {
      return Ok(false);
    }

    let before = self.doc.clone();
    self.pin_all_node_positions(false);
    if let Diagram::State(sd) = &mut self.doc.diagram
      && let Some(t) = find_edge_by_key_mut(&mut sd.transitions, key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
    {
      t.action = next_action;
    }

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("Edit Transition Action {key}"));
    Ok(true)
  }

  /// Reads the diagram-specific semantic fields of a node across all 7 diagram kinds.
  #[must_use]
  pub fn node_semantics(&self, node_id: &str) -> Option<NodeSemantics> {
    let id = node_id.trim();
    match &self.doc.diagram {
      Diagram::Arch(arch) => {
        for layer in &arch.layers {
          if let Some(n) = layer.nodes.iter().find(|n| n.id == id) {
            return Some(NodeSemantics::Arch {
              shape: n.shape,
              featured: n.featured,
              dashed: n.dashed,
            });
          }
        }
        None
      }
      Diagram::Mindmap(mm) => find_mindmap_node(&mm.root, id).map(|n| {
        let is_top_level = mm.root.children.iter().any(|c| c.id == id);
        NodeSemantics::Mindmap {
          is_top_level,
          side: n.side,
          badge: n.badge.clone(),
        }
      }),
      Diagram::Sequence(seq) => seq
        .participants
        .iter()
        .find(|p| p.id == id)
        .map(|p| NodeSemantics::Sequence { kind: p.kind }),
      Diagram::Flowchart(flow) => flow
        .nodes
        .iter()
        .find(|n| n.id == id)
        .map(|n| NodeSemantics::Flowchart { shape: n.shape }),
      Diagram::Class(cd) => cd
        .classes
        .iter()
        .find(|c| c.id == id)
        .map(|c| NodeSemantics::Class {
          stereotype: c.stereotype,
          attributes: c.attributes.clone(),
          methods: c.methods.clone(),
        }),
      Diagram::Er(er) => er
        .entities
        .iter()
        .find(|e| e.id == id)
        .map(|e| NodeSemantics::Er {
          columns: e.columns.clone(),
        }),
      Diagram::State(sd) => sd
        .states
        .iter()
        .find(|s| s.id == id)
        .map(|s| NodeSemantics::State {
          kind: s.kind,
          entry_action: s.entry_action.clone(),
          exit_action: s.exit_action.clone(),
        }),
    }
  }

  /// Changes the semantic [`FlowShape`] of a flowchart node with single-step Undo.
  pub fn set_flow_node_shape(&mut self, node_id: &str, shape: FlowShape) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Flowchart(flow) => flow.nodes.iter_mut().find(|n| n.id == id).map(|n| {
        let changed = n.shape != shape;
        n.shape = shape;
        changed
      }),
      _ => return Err("FlowShape is only supported on flowcharts.".to_owned()),
    };
    match updated {
      None => Err(format!("Node '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self
          .history
          .push(before, format!("Shape {id} -> {}", shape.label()));
        Ok(true)
      }
    }
  }

  /// Updates `shape`, `featured`, and `dashed` on an `arch` node with single-step Undo.
  pub fn set_arch_node_style(
    &mut self,
    node_id: &str,
    shape: ArchShape,
    featured: bool,
    dashed: bool,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let before = self.doc.clone();
    let mut found = None;
    if let Diagram::Arch(arch) = &mut self.doc.diagram {
      for layer in &mut arch.layers {
        if let Some(n) = layer.nodes.iter_mut().find(|n| n.id == id) {
          let changed = n.shape != shape || n.featured != featured || n.dashed != dashed;
          n.shape = shape;
          n.featured = featured;
          n.dashed = dashed;
          found = Some(changed);
          break;
        }
      }
    } else {
      return Err("ArchShape is only supported on architecture diagrams.".to_owned());
    }
    match found {
      None => Err(format!("Node '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(before, format!("Style Arch Node {id}"));
        Ok(true)
      }
    }
  }

  /// Changes the [`ClassStereotype`] on a UML class card with single-step Undo.
  pub fn set_class_stereotype(
    &mut self,
    node_id: &str,
    stereotype: ClassStereotype,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Class(cd) => cd.classes.iter_mut().find(|c| c.id == id).map(|c| {
        let changed = c.stereotype != stereotype;
        c.stereotype = stereotype;
        changed
      }),
      _ => return Err("ClassStereotype is only supported on UML class diagrams.".to_owned()),
    };
    match updated {
      None => Err(format!("Class '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self
          .history
          .push(before, format!("Stereotype {id} -> {}", stereotype.label()));
        Ok(true)
      }
    }
  }

  /// Appends an attribute or method to a UML class card with single-step Undo.
  pub fn add_class_member(
    &mut self,
    node_id: &str,
    slot: ClassMemberSlot,
    member: ClassMember,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let clean_name = member.name.trim().to_owned();
    if clean_name.is_empty() {
      return Err("Member name cannot be empty.".to_owned());
    }
    let id = node_id.trim();
    let before = self.doc.clone();
    let entry = ClassMember {
      visibility: member.visibility,
      name: clean_name,
      is_static: member.is_static,
    };
    let ok = match &mut self.doc.diagram {
      Diagram::Class(cd) => {
        if let Some(c) = cd.classes.iter_mut().find(|c| c.id == id) {
          match slot {
            ClassMemberSlot::Attribute => c.attributes.push(entry),
            ClassMemberSlot::Method => c.methods.push(entry),
          }
          true
        } else {
          false
        }
      }
      _ => return Err("Class members are only supported on UML class diagrams.".to_owned()),
    };
    if !ok {
      return Err(format!("Class '{id}' was not found."));
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    let kind_lbl = match slot {
      ClassMemberSlot::Attribute => "Attribute",
      ClassMemberSlot::Method => "Method",
    };
    self.history.push(before, format!("Add {kind_lbl} to {id}"));
    Ok(true)
  }

  /// Updates an existing UML class attribute or method at `index` with single-step Undo.
  pub fn update_class_member(
    &mut self,
    node_id: &str,
    slot: ClassMemberSlot,
    index: usize,
    member: ClassMember,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let clean_name = member.name.trim().to_owned();
    if clean_name.is_empty() {
      return Err("Member name cannot be empty.".to_owned());
    }
    let id = node_id.trim();
    let next = ClassMember {
      visibility: member.visibility,
      name: clean_name,
      is_static: member.is_static,
    };
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Class(cd) => cd.classes.iter_mut().find(|c| c.id == id).and_then(|c| {
        let list = match slot {
          ClassMemberSlot::Attribute => &mut c.attributes,
          ClassMemberSlot::Method => &mut c.methods,
        };
        list.get_mut(index).map(|cur| {
          let changed = *cur != next;
          *cur = next;
          changed
        })
      }),
      _ => return Err("Class members are only supported on UML class diagrams.".to_owned()),
    };
    match updated {
      None => Err(format!("Member #{index} on class '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(before, format!("Edit Member on {id}"));
        Ok(true)
      }
    }
  }

  /// Removes a UML class attribute or method at `index` with single-step Undo.
  pub fn remove_class_member(
    &mut self,
    node_id: &str,
    slot: ClassMemberSlot,
    index: usize,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let before = self.doc.clone();
    let removed = match &mut self.doc.diagram {
      Diagram::Class(cd) => {
        if let Some(c) = cd.classes.iter_mut().find(|c| c.id == id) {
          let list = match slot {
            ClassMemberSlot::Attribute => &mut c.attributes,
            ClassMemberSlot::Method => &mut c.methods,
          };
          if index < list.len() {
            list.remove(index);
            true
          } else {
            false
          }
        } else {
          false
        }
      }
      _ => return Err("Class members are only supported on UML class diagrams.".to_owned()),
    };
    if !removed {
      return Err(format!("Member #{index} on class '{id}' was not found."));
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(before, format!("Remove Member on {id}"));
    Ok(true)
  }

  /// Appends a column to an ER entity table with single-step Undo.
  pub fn add_er_column(&mut self, node_id: &str, col: ErColumn) -> Result<bool, String> {
    self.flush_pending_history();
    let clean_name = col.name.trim().to_owned();
    let clean_type = col.data_type.trim().to_owned();
    if clean_name.is_empty() || clean_type.is_empty() {
      return Err("Column name and data type cannot be empty.".to_owned());
    }
    let id = node_id.trim();
    let before = self.doc.clone();
    let entry = ErColumn {
      name: clean_name,
      data_type: clean_type,
      key: col.key,
      nullable: col.nullable,
      note: col
        .note
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty()),
    };
    let ok = match &mut self.doc.diagram {
      Diagram::Er(er) => {
        if let Some(ent) = er.entities.iter_mut().find(|e| e.id == id) {
          ent.columns.push(entry);
          true
        } else {
          false
        }
      }
      _ => return Err("ER columns are only supported on ER diagrams.".to_owned()),
    };
    if !ok {
      return Err(format!("Entity '{id}' was not found."));
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(before, format!("Add Column to {id}"));
    Ok(true)
  }

  /// Updates an existing ER column at `index` with single-step Undo.
  pub fn update_er_column(
    &mut self,
    node_id: &str,
    index: usize,
    col: ErColumn,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let clean_name = col.name.trim().to_owned();
    let clean_type = col.data_type.trim().to_owned();
    if clean_name.is_empty() || clean_type.is_empty() {
      return Err("Column name and data type cannot be empty.".to_owned());
    }
    let id = node_id.trim();
    let next = ErColumn {
      name: clean_name,
      data_type: clean_type,
      key: col.key,
      nullable: col.nullable,
      note: col
        .note
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty()),
    };
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Er(er) => er
        .entities
        .iter_mut()
        .find(|e| e.id == id)
        .and_then(|ent| ent.columns.get_mut(index))
        .map(|cur| {
          let changed = *cur != next;
          *cur = next;
          changed
        }),
      _ => return Err("ER columns are only supported on ER diagrams.".to_owned()),
    };
    match updated {
      None => Err(format!("Column #{index} on entity '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(before, format!("Edit Column on {id}"));
        Ok(true)
      }
    }
  }

  /// Removes an ER column at `index` with single-step Undo.
  pub fn remove_er_column(&mut self, node_id: &str, index: usize) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let before = self.doc.clone();
    let removed = match &mut self.doc.diagram {
      Diagram::Er(er) => {
        if let Some(ent) = er.entities.iter_mut().find(|e| e.id == id)
          && index < ent.columns.len()
        {
          ent.columns.remove(index);
          true
        } else {
          false
        }
      }
      _ => return Err("ER columns are only supported on ER diagrams.".to_owned()),
    };
    if !removed {
      return Err(format!("Column #{index} on entity '{id}' was not found."));
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(before, format!("Remove Column on {id}"));
    Ok(true)
  }

  /// Changes the [`ParticipantKind`] role icon of a UML sequence participant.
  pub fn set_participant_kind(
    &mut self,
    node_id: &str,
    kind: ParticipantKind,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Sequence(seq) => seq.participants.iter_mut().find(|p| p.id == id).map(|p| {
        let changed = p.kind != kind;
        p.kind = kind;
        changed
      }),
      _ => return Err("ParticipantKind is only supported on sequence diagrams.".to_owned()),
    };
    match updated {
      None => Err(format!("Participant '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self
          .history
          .push(before, format!("Participant {id} -> {}", kind.label()));
        Ok(true)
      }
    }
  }

  /// Updates `StateKind` and optional `entry_action`/`exit_action` on a UML state node.
  pub fn set_state_node_semantics(
    &mut self,
    node_id: &str,
    kind: StateKind,
    entry_action: Option<&str>,
    exit_action: Option<&str>,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let next_entry = entry_action
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    let next_exit = exit_action
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::State(sd) => sd.states.iter_mut().find(|s| s.id == id).map(|s| {
        let changed = s.kind != kind || s.entry_action != next_entry || s.exit_action != next_exit;
        s.kind = kind;
        s.entry_action = next_entry;
        s.exit_action = next_exit;
        changed
      }),
      _ => return Err("StateKind is only supported on state machine diagrams.".to_owned()),
    };
    match updated {
      None => Err(format!("State '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(before, format!("Update State {id}"));
        Ok(true)
      }
    }
  }

  /// Updates top-level branch `side` and optional micro `badge` on a mindmap node.
  pub fn set_mindmap_node_meta(
    &mut self,
    node_id: &str,
    side: Option<MindmapSide>,
    badge: Option<&str>,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let next_badge = badge
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Mindmap(mm) => {
        let is_top_level = mm.root.children.iter().any(|c| c.id == id);
        find_mindmap_node_mut(&mut mm.root, id).map(|n| {
          let next_side = if is_top_level { side } else { n.side };
          let changed = n.side != next_side || n.badge != next_badge;
          n.side = next_side;
          n.badge = next_badge;
          changed
        })
      }
      _ => return Err("Mindmap metadata is only supported on mindmaps.".to_owned()),
    };
    match updated {
      None => Err(format!("Mindmap node '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(before, format!("Edit Mindmap Node {id}"));
        Ok(true)
      }
    }
  }

  /// Reads the document-level layout configuration for the active diagram kind.
  #[must_use]
  pub fn diagram_layout_config(&self) -> DiagramLayoutConfig {
    match &self.doc.diagram {
      Diagram::Flowchart(flow) => DiagramLayoutConfig::Direction(flow.direction),
      Diagram::Class(cd) => DiagramLayoutConfig::Direction(cd.direction),
      Diagram::Er(er) => DiagramLayoutConfig::Direction(er.direction),
      Diagram::State(sd) => DiagramLayoutConfig::Direction(sd.direction),
      Diagram::Mindmap(mm) => DiagramLayoutConfig::MindmapLayout(mm.layout),
      Diagram::Sequence(seq) => DiagramLayoutConfig::SequenceAutonumber(seq.autonumber),
      Diagram::Arch(_) => DiagramLayoutConfig::ArchFixed,
    }
  }

  /// Changes the primary growth direction (`TB`/`LR`/`BT`/`RL`) on layered diagrams
  /// (`flowchart`, `class`, `er`, `state`), clearing stale positional pins in the same
  /// atomic Undo snapshot so the new direction takes effect immediately.
  pub fn set_diagram_direction(&mut self, dir: FlowDirection) -> Result<bool, String> {
    self.flush_pending_history();
    let current = match &self.doc.diagram {
      Diagram::Flowchart(flow) => flow.direction,
      Diagram::Class(cd) => cd.direction,
      Diagram::Er(er) => er.direction,
      Diagram::State(sd) => sd.direction,
      _ => {
        return Err(
          "Direction switching is only supported on flowchart, class, ER, and state diagrams."
            .to_owned(),
        );
      }
    };
    if current == dir {
      return Ok(false);
    }
    let before = self.doc.clone();
    match &mut self.doc.diagram {
      Diagram::Flowchart(flow) => flow.direction = dir,
      Diagram::Class(cd) => cd.direction = dir,
      Diagram::Er(er) => er.direction = dir,
      Diagram::State(sd) => sd.direction = dir,
      _ => {}
    }
    self.clear_positional_overrides_in_place();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("Layout Direction -> {}", dir.short_label()));
    Ok(true)
  }

  /// Changes the growth layout (`Balanced`/`Right`/`Left`) of a `mindmap` diagram,
  /// clearing stale positional pins in the same atomic Undo snapshot.
  pub fn set_mindmap_layout(&mut self, layout: MindmapLayout) -> Result<bool, String> {
    self.flush_pending_history();
    let current = match &self.doc.diagram {
      Diagram::Mindmap(mm) => mm.layout,
      _ => return Err("Mindmap layout is only supported on mindmaps.".to_owned()),
    };
    if current == layout {
      return Ok(false);
    }
    let before = self.doc.clone();
    if let Diagram::Mindmap(mm) = &mut self.doc.diagram {
      mm.layout = layout;
    }
    self.clear_positional_overrides_in_place();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("Mindmap Layout -> {}", layout.label()));
    Ok(true)
  }

  /// Toggles automatic message numbering (`autonumber`) on a UML `sequence` diagram.
  pub fn set_sequence_autonumber(&mut self, autonumber: bool) -> Result<bool, String> {
    self.flush_pending_history();
    let current = match &self.doc.diagram {
      Diagram::Sequence(seq) => seq.autonumber,
      _ => return Err("Autonumber is only supported on sequence diagrams.".to_owned()),
    };
    if current == autonumber {
      return Ok(false);
    }
    let before = self.doc.clone();
    if let Diagram::Sequence(seq) = &mut self.doc.diagram {
      seq.autonumber = autonumber;
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(
      before,
      format!(
        "Sequence Autonumber {}",
        if autonumber { "On" } else { "Off" }
      ),
    );
    Ok(true)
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

/// Filters and ranks Command Palette actions using `dioxus-shadcn` 0.10
/// [`command_fuzzy_score`](dioxus_shadcn::command_fuzzy_score) (RFC 0085),
/// preserving curated ordering on empty queries and ties.
#[must_use]
pub fn rank_command_actions(
  actions: Vec<CommandAction>,
  query: &str,
  limit: usize,
) -> Vec<CommandAction> {
  if query.trim().is_empty() {
    return actions.into_iter().take(limit).collect();
  }
  let mut scored: Vec<(u32, usize, CommandAction)> = actions
    .into_iter()
    .enumerate()
    .filter_map(|(idx, action)| {
      let primary = dioxus_shadcn::command_fuzzy_score(&action.label, query);
      let alias = if action.keywords.is_empty() {
        None
      } else {
        dioxus_shadcn::command_fuzzy_score(&action.keywords, query)
      };
      primary
        .into_iter()
        .chain(alias)
        .max()
        .map(|score| (score, idx, action))
    })
    .collect();
  scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
  scored
    .into_iter()
    .take(limit)
    .map(|(_, _, action)| action)
    .collect()
}

fn serialize_doc(doc: &Document, format: SourceFormat) -> Result<String, String> {
  match format {
    SourceFormat::Yaml => doc.to_yaml().map_err(|e| e.to_string()),
    SourceFormat::Json => doc.to_json_pretty().map_err(|e| e.to_string()),
  }
}

fn normalize_entity_target(sel: &EntitySelection) -> (&str, EntityKind) {
  if let Some(layer_id) = sel.id.strip_prefix("__sidebar:") {
    return (layer_id, EntityKind::Layer);
  }
  let clean = sel.id.strip_suffix("_footer").unwrap_or(sel.id.as_str());
  (clean, sel.kind)
}

fn find_mindmap_node<'a>(node: &'a MindmapNode, id: &str) -> Option<&'a MindmapNode> {
  if node.id == id {
    return Some(node);
  }
  for child in &node.children {
    if let Some(found) = find_mindmap_node(child, id) {
      return Some(found);
    }
  }
  None
}

fn find_mindmap_node_mut<'a>(node: &'a mut MindmapNode, id: &str) -> Option<&'a mut MindmapNode> {
  if node.id == id {
    return Some(node);
  }
  for child in &mut node.children {
    if let Some(found) = find_mindmap_node_mut(child, id) {
      return Some(found);
    }
  }
  None
}

fn collect_mindmap_ids(node: &MindmapNode, out: &mut HashSet<String>) {
  out.insert(node.id.clone());
  for child in &node.children {
    collect_mindmap_ids(child, out);
  }
}

fn remove_mindmap_subtree(
  parent: &mut MindmapNode,
  target_id: &str,
  removed_ids: &mut HashSet<String>,
) -> bool {
  if let Some(pos) = parent.children.iter().position(|c| c.id == target_id) {
    let removed = parent.children.remove(pos);
    collect_mindmap_ids(&removed, removed_ids);
    return true;
  }
  for child in &mut parent.children {
    if remove_mindmap_subtree(child, target_id, removed_ids) {
      return true;
    }
  }
  false
}

fn find_edge_index_by_key<T>(
  items: &[T],
  target_key: &str,
  extract: impl Fn(&T) -> (Option<&str>, &str, &str),
) -> Option<usize> {
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  for (idx, item) in items.iter().enumerate() {
    let (id, from, to) = extract(item);
    let occ = if id.is_some() {
      0
    } else {
      let count = pair_counts
        .entry((from.to_owned(), to.to_owned()))
        .or_insert(0);
      let cur = *count;
      *count += 1;
      cur
    };
    if deterministic_edge_key(id, from, to, occ) == target_key {
      return Some(idx);
    }
  }
  None
}

fn compute_edge_key_at<T>(
  items: &[T],
  target_idx: usize,
  extract: impl Fn(&T) -> (Option<&str>, &str, &str),
) -> String {
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  for (idx, item) in items.iter().enumerate() {
    let (id, from, to) = extract(item);
    let occ = if id.is_some() {
      0
    } else {
      let count = pair_counts
        .entry((from.to_owned(), to.to_owned()))
        .or_insert(0);
      let cur = *count;
      *count += 1;
      cur
    };
    if idx == target_idx {
      return deterministic_edge_key(id, from, to, occ);
    }
  }
  String::new()
}

fn opposite_side(side: Side) -> Side {
  match side {
    Side::Top => Side::Bottom,
    Side::Bottom => Side::Top,
    Side::Left => Side::Right,
    Side::Right => Side::Left,
  }
}

fn split_seq_message_by_key(
  events: &mut Vec<SeqEvent>,
  target_key: &str,
  mid_participant: &str,
  id1: &str,
  id2: &str,
  pair_counts: &mut HashMap<(String, String), usize>,
) -> bool {
  let mut replaced = false;
  let mut next = Vec::with_capacity(events.len() + 1);
  for ev in events.drain(..) {
    match ev {
      SeqEvent::Message(m) if !replaced => {
        let occ = if m.id.is_some() {
          0
        } else {
          let count = pair_counts
            .entry((m.from.clone(), m.to.clone()))
            .or_insert(0);
          let cur = *count;
          *count += 1;
          cur
        };
        if deterministic_edge_key(m.id.as_deref(), &m.from, &m.to, occ) == target_key {
          let first = SeqMessage {
            id: Some(id1.to_owned()),
            from: m.from,
            to: mid_participant.to_owned(),
            label: m.label,
            kind: m.kind,
            activate: m.activate,
            deactivate: false,
            tone: m.tone,
            color: m.color.clone(),
            animated: m.animated,
            line_style: m.line_style,
            start_marker: m.start_marker,
            end_marker: None,
          };
          let second = SeqMessage {
            id: Some(id2.to_owned()),
            from: mid_participant.to_owned(),
            to: m.to,
            label: "forward()".to_owned(),
            kind: m.kind,
            activate: false,
            deactivate: m.deactivate,
            tone: m.tone,
            color: m.color,
            animated: m.animated,
            line_style: m.line_style,
            start_marker: None,
            end_marker: m.end_marker,
          };
          next.push(SeqEvent::Message(first));
          next.push(SeqEvent::Message(second));
          replaced = true;
        } else {
          next.push(SeqEvent::Message(m));
        }
      }
      SeqEvent::Group(mut g) if !replaced => {
        if split_seq_message_by_key(
          &mut g.events,
          target_key,
          mid_participant,
          id1,
          id2,
          pair_counts,
        ) {
          replaced = true;
        }
        for b in &mut g.else_branches {
          if !replaced
            && split_seq_message_by_key(
              &mut b.events,
              target_key,
              mid_participant,
              id1,
              id2,
              pair_counts,
            )
          {
            replaced = true;
          }
        }
        next.push(SeqEvent::Group(g));
      }
      other => next.push(other),
    }
  }
  *events = next;
  replaced
}

fn collect_seq_incident_edges(
  events: &[SeqEvent],
  node_id: &str,
  label_map: &HashMap<String, String>,
  pair_counts: &mut HashMap<(String, String), usize>,
  out: &mut Vec<IncidentEdgeInfo>,
) {
  for ev in events {
    match ev {
      SeqEvent::Message(m) => {
        let occ = if m.id.is_some() {
          0
        } else {
          let count = pair_counts
            .entry((m.from.clone(), m.to.clone()))
            .or_insert(0);
          let cur = *count;
          *count += 1;
          cur
        };
        let key = deterministic_edge_key(m.id.as_deref(), &m.from, &m.to, occ);
        if m.from == node_id || m.to == node_id {
          let outgoing = m.from == node_id;
          let other_id = if outgoing { &m.to } else { &m.from }.clone();
          let other_label = label_map
            .get(&other_id)
            .cloned()
            .unwrap_or_else(|| other_id.clone());
          out.push(IncidentEdgeInfo {
            key,
            from_id: m.from.clone(),
            to_id: m.to.clone(),
            other_id,
            other_label,
            outgoing,
            label: (!m.label.trim().is_empty()).then(|| m.label.clone()),
          });
        }
      }
      SeqEvent::Group(g) => {
        collect_seq_incident_edges(&g.events, node_id, label_map, pair_counts, out);
        for b in &g.else_branches {
          collect_seq_incident_edges(&b.events, node_id, label_map, pair_counts, out);
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
}

fn prune_seq_messages_for_participant(events: &mut Vec<SeqEvent>, participant_id: &str) -> usize {
  let mut removed = 0usize;
  let mut kept = Vec::with_capacity(events.len());
  for ev in events.drain(..) {
    match ev {
      SeqEvent::Message(m) => {
        if m.from == participant_id || m.to == participant_id {
          removed += 1;
        } else {
          kept.push(SeqEvent::Message(m));
        }
      }
      SeqEvent::Group(mut g) => {
        removed += prune_seq_messages_for_participant(&mut g.events, participant_id);
        for b in &mut g.else_branches {
          removed += prune_seq_messages_for_participant(&mut b.events, participant_id);
        }
        g.else_branches.retain(|b| !b.events.is_empty());
        if !g.events.is_empty() || !g.else_branches.is_empty() {
          kept.push(SeqEvent::Group(g));
        }
      }
      other => kept.push(other),
    }
  }
  *events = kept;
  removed
}

fn remove_edge_by_key<T>(
  items: &mut Vec<T>,
  target_key: &str,
  extract: impl Fn(&T) -> (Option<&str>, &str, &str),
) -> bool {
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  let mut target_idx = None;
  for (idx, item) in items.iter().enumerate() {
    let (id, from, to) = extract(item);
    let occ = {
      let count = pair_counts
        .entry((from.to_owned(), to.to_owned()))
        .or_insert(0);
      let cur = *count;
      *count += 1;
      cur
    };
    if deterministic_edge_key(id, from, to, occ) == target_key {
      target_idx = Some(idx);
      break;
    }
  }
  if let Some(idx) = target_idx {
    items.remove(idx);
    true
  } else {
    false
  }
}

fn prune_seq_events_for_participant(events: &mut Vec<SeqEvent>, participant_id: &str) -> usize {
  let mut removed_msgs = 0usize;
  let mut kept = Vec::with_capacity(events.len());
  for ev in events.drain(..) {
    match ev {
      SeqEvent::Message(m) => {
        if m.from == participant_id || m.to == participant_id {
          removed_msgs += 1;
        } else {
          kept.push(SeqEvent::Message(m));
        }
      }
      SeqEvent::Note(mut n) => {
        n.over.retain(|p| p != participant_id);
        if !n.over.is_empty() {
          kept.push(SeqEvent::Note(n));
        }
      }
      SeqEvent::Group(mut g) => {
        removed_msgs += prune_seq_events_for_participant(&mut g.events, participant_id);
        for b in &mut g.else_branches {
          removed_msgs += prune_seq_events_for_participant(&mut b.events, participant_id);
        }
        g.else_branches.retain(|b| !b.events.is_empty());
        if !g.events.is_empty() || !g.else_branches.is_empty() {
          kept.push(SeqEvent::Group(g));
        }
      }
      SeqEvent::Divider(d) => kept.push(SeqEvent::Divider(d)),
    }
  }
  *events = kept;
  removed_msgs
}

fn remove_seq_message_by_key(
  events: &mut Vec<SeqEvent>,
  target_key: &str,
  pair_counts: &mut HashMap<(String, String), usize>,
) -> bool {
  let mut removed = false;
  let mut kept = Vec::with_capacity(events.len());
  for ev in events.drain(..) {
    match ev {
      SeqEvent::Message(m) => {
        if !removed {
          let occ = if m.id.is_some() {
            0
          } else {
            let count = pair_counts
              .entry((m.from.clone(), m.to.clone()))
              .or_insert(0);
            let cur = *count;
            *count += 1;
            cur
          };
          if deterministic_edge_key(m.id.as_deref(), &m.from, &m.to, occ) == target_key {
            removed = true;
            continue;
          }
        }
        kept.push(SeqEvent::Message(m));
      }
      SeqEvent::Group(mut g) => {
        if !removed && remove_seq_message_by_key(&mut g.events, target_key, pair_counts) {
          removed = true;
        }
        for b in &mut g.else_branches {
          if !removed && remove_seq_message_by_key(&mut b.events, target_key, pair_counts) {
            removed = true;
          }
        }
        g.else_branches.retain(|b| !b.events.is_empty());
        if !g.events.is_empty() || !g.else_branches.is_empty() {
          kept.push(SeqEvent::Group(g));
        }
      }
      other => kept.push(other),
    }
  }
  *events = kept;
  removed
}

fn find_edge_by_key<'a, T>(
  items: &'a [T],
  target_key: &str,
  extract: impl Fn(&T) -> (Option<&str>, &str, &str),
) -> Option<&'a T> {
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  for item in items {
    let (id, from, to) = extract(item);
    let occ = {
      let count = pair_counts
        .entry((from.to_owned(), to.to_owned()))
        .or_insert(0);
      let cur = *count;
      *count += 1;
      cur
    };
    if deterministic_edge_key(id, from, to, occ) == target_key {
      return Some(item);
    }
  }
  None
}

fn find_edge_by_key_mut<'a, T>(
  items: &'a mut [T],
  target_key: &str,
  extract: impl Fn(&T) -> (Option<&str>, &str, &str),
) -> Option<&'a mut T> {
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  for item in items {
    let key = {
      let (id, from, to) = extract(item);
      let occ = {
        let count = pair_counts
          .entry((from.to_owned(), to.to_owned()))
          .or_insert(0);
        let cur = *count;
        *count += 1;
        cur
      };
      deterministic_edge_key(id, from, to, occ)
    };
    if key == target_key {
      return Some(item);
    }
  }
  None
}

fn find_seq_message<'a>(
  events: &'a [SeqEvent],
  target_key: &str,
  pair_counts: &mut HashMap<(&'a str, &'a str), usize>,
) -> Option<&'a specdraw_core::ir::SeqMessage> {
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
        if deterministic_edge_key(m.id.as_deref(), &m.from, &m.to, occ) == target_key {
          return Some(m);
        }
      }
      SeqEvent::Group(g) => {
        if let Some(found) = find_seq_message(&g.events, target_key, pair_counts) {
          return Some(found);
        }
        for b in &g.else_branches {
          if let Some(found) = find_seq_message(&b.events, target_key, pair_counts) {
            return Some(found);
          }
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
  None
}

fn find_seq_message_mut<'a>(
  events: &'a mut [SeqEvent],
  target_key: &str,
  pair_counts: &mut HashMap<(String, String), usize>,
) -> Option<&'a mut specdraw_core::ir::SeqMessage> {
  for ev in events {
    match ev {
      SeqEvent::Message(m) => {
        let occ = if m.id.is_some() {
          0
        } else {
          let count = pair_counts
            .entry((m.from.clone(), m.to.clone()))
            .or_insert(0);
          let cur = *count;
          *count += 1;
          cur
        };
        if deterministic_edge_key(m.id.as_deref(), &m.from, &m.to, occ) == target_key {
          return Some(m);
        }
      }
      SeqEvent::Group(g) => {
        if let Some(found) = find_seq_message_mut(&mut g.events, target_key, pair_counts) {
          return Some(found);
        }
        for b in &mut g.else_branches {
          if let Some(found) = find_seq_message_mut(&mut b.events, target_key, pair_counts) {
            return Some(found);
          }
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
  None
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

fn collect_outline_actions(
  entries: &[OutlineEntry],
  locale: UiLocale,
  out: &mut Vec<CommandAction>,
) {
  for entry in entries {
    if !entry.id.starts_with("__") {
      let en_lbl = format!("Focus {} ({})", entry.label, entry.id);
      out.push(CommandAction {
        id: format!("focus:{}", entry.id),
        group: "Entities",
        label: if locale.is_zh() {
          format!("定位 {} ({})", entry.label, entry.id)
        } else {
          en_lbl.clone()
        },
        keywords: if locale.is_zh() {
          en_lbl
        } else {
          String::new()
        },
        shortcut: None,
      });
    }
    collect_outline_actions(&entry.children, locale, out);
  }
}

fn sanitize_file_slug(raw: &str) -> String {
  let clean: String = raw
    .chars()
    .map(|c| {
      if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
        c
      } else {
        '-'
      }
    })
    .collect();
  let trimmed = clean.trim_matches('-');
  if trimmed.is_empty() {
    "diagram".to_owned()
  } else {
    trimmed.to_owned()
  }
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

fn is_empty_node_override(ov: &NodeOverride) -> bool {
  ov.x.is_none()
    && ov.y.is_none()
    && ov.dx == 0.0
    && ov.dy == 0.0
    && ov.width.is_none()
    && ov.collapsed.is_none()
    && ov.tone.is_none()
}

fn apply_node_delta(entry: &mut NodeOverride, dx: f64, dy: f64, is_sequence: bool) {
  if let Some(px) = entry.x {
    entry.x = Some((px + dx).round());
    entry.dx = 0.0;
  } else {
    entry.dx += dx;
  }
  if !is_sequence {
    if let Some(py) = entry.y {
      entry.y = Some((py + dy).round());
      entry.dy = 0.0;
    } else {
      entry.dy += dy;
    }
  }
}

fn is_empty_edge_override(ov: &EdgeOverride) -> bool {
  ov.from_side.is_none()
    && ov.to_side.is_none()
    && ov.corridor.is_none()
    && ov.label_dx == 0.0
    && ov.label_dy == 0.0
    && ov.tone.is_none()
    && ov.color.is_none()
    && ov.animated.is_none()
    && ov.line_style.is_none()
    && ov.start_marker.is_none()
    && ov.end_marker.is_none()
    && ov.waypoints.is_empty()
}

fn class_relation_visual_defaults(
  kind: ClassRelationKind,
) -> (EdgeLineStyle, EdgeMarker, EdgeMarker) {
  match kind {
    ClassRelationKind::Inheritance => (
      EdgeLineStyle::Solid,
      EdgeMarker::None,
      EdgeMarker::HollowTriangle,
    ),
    ClassRelationKind::Realization => (
      EdgeLineStyle::Dashed,
      EdgeMarker::None,
      EdgeMarker::HollowTriangle,
    ),
    ClassRelationKind::Composition => (
      EdgeLineStyle::Solid,
      EdgeMarker::FilledDiamond,
      EdgeMarker::OpenArrow,
    ),
    ClassRelationKind::Aggregation => (
      EdgeLineStyle::Solid,
      EdgeMarker::HollowDiamond,
      EdgeMarker::OpenArrow,
    ),
    ClassRelationKind::Association => (
      EdgeLineStyle::Solid,
      EdgeMarker::None,
      EdgeMarker::OpenArrow,
    ),
    ClassRelationKind::Link => (EdgeLineStyle::Solid, EdgeMarker::None, EdgeMarker::None),
    ClassRelationKind::Dependency => (
      EdgeLineStyle::Dashed,
      EdgeMarker::None,
      EdgeMarker::OpenArrow,
    ),
  }
}

fn match_canonical_class_relation(
  line_style: EdgeLineStyle,
  start_marker: EdgeMarker,
  end_marker: EdgeMarker,
) -> Option<ClassRelationKind> {
  ClassRelationKind::ALL
    .into_iter()
    .find(|&k| class_relation_visual_defaults(k) == (line_style, start_marker, end_marker))
}

fn seq_message_visual_defaults(kind: MessageKind) -> (EdgeLineStyle, EdgeMarker, EdgeMarker) {
  match kind {
    MessageKind::Sync => (EdgeLineStyle::Solid, EdgeMarker::None, EdgeMarker::Arrow),
    MessageKind::Async => (
      EdgeLineStyle::Solid,
      EdgeMarker::None,
      EdgeMarker::OpenArrow,
    ),
    MessageKind::Return => (EdgeLineStyle::Dashed, EdgeMarker::None, EdgeMarker::Arrow),
    MessageKind::Error => (EdgeLineStyle::Dashed, EdgeMarker::None, EdgeMarker::Cross),
  }
}

fn match_canonical_seq_message(
  line_style: EdgeLineStyle,
  start_marker: EdgeMarker,
  end_marker: EdgeMarker,
) -> Option<MessageKind> {
  MessageKind::ALL
    .into_iter()
    .find(|&k| seq_message_visual_defaults(k) == (line_style, start_marker, end_marker))
}

fn generic_edge_visual_defaults(
  kind: EdgeKind,
  bidirectional: bool,
) -> (EdgeLineStyle, EdgeMarker, EdgeMarker) {
  let ls = match kind {
    EdgeKind::Main => EdgeLineStyle::Thick,
    EdgeKind::Normal => EdgeLineStyle::Solid,
    EdgeKind::Dashed | EdgeKind::Error => EdgeLineStyle::Dashed,
  };
  let start = if bidirectional {
    EdgeMarker::Arrow
  } else {
    EdgeMarker::None
  };
  (ls, start, EdgeMarker::Arrow)
}

#[allow(clippy::too_many_arguments)]
fn apply_generic_edge_visual(
  kind: &mut EdgeKind,
  bidirectional: Option<&mut bool>,
  line_style: EdgeLineStyle,
  start_marker: EdgeMarker,
  end_marker: EdgeMarker,
  ov_line: &mut Option<EdgeLineStyle>,
  ov_start: &mut Option<EdgeMarker>,
  ov_end: &mut Option<EdgeMarker>,
) {
  let supports_bidir = bidirectional.is_some();
  let canonical_markers = end_marker == EdgeMarker::Arrow
    && (start_marker == EdgeMarker::None || (supports_bidir && start_marker == EdgeMarker::Arrow));
  let canonical_line = matches!(
    line_style,
    EdgeLineStyle::Solid | EdgeLineStyle::Dashed | EdgeLineStyle::Thick
  );

  if canonical_markers && canonical_line {
    if let Some(bidir) = bidirectional {
      *bidir = start_marker == EdgeMarker::Arrow;
    }
    match line_style {
      EdgeLineStyle::Thick => *kind = EdgeKind::Main,
      EdgeLineStyle::Solid => *kind = EdgeKind::Normal,
      EdgeLineStyle::Dashed => {
        if *kind != EdgeKind::Error {
          *kind = EdgeKind::Dashed;
        }
      }
      EdgeLineStyle::Dotted => {}
    }
    return;
  }

  let cur_bidir = bidirectional.as_deref().copied().unwrap_or(false);
  let (def_l, def_s, def_e) = generic_edge_visual_defaults(*kind, cur_bidir);
  *ov_line = (line_style != def_l).then_some(line_style);
  *ov_start = (start_marker != def_s).then_some(start_marker);
  *ov_end = (end_marker != def_e).then_some(end_marker);
}

fn semantic_edge_visual_defaults(sem: &EdgeSemantics) -> (EdgeLineStyle, EdgeMarker, EdgeMarker) {
  match sem {
    EdgeSemantics::Class { kind, .. } => class_relation_visual_defaults(*kind),
    EdgeSemantics::Er {
      from_card,
      to_card,
      identifying,
    } => (
      if *identifying {
        EdgeLineStyle::Solid
      } else {
        EdgeLineStyle::Dashed
      },
      EdgeMarker::from_cardinality(*from_card),
      EdgeMarker::from_cardinality(*to_card),
    ),
    EdgeSemantics::Sequence { kind, .. } => seq_message_visual_defaults(*kind),
    EdgeSemantics::Flowchart {
      kind,
      bidirectional,
    }
    | EdgeSemantics::Arch {
      kind,
      bidirectional,
      ..
    } => generic_edge_visual_defaults(*kind, *bidirectional),
    EdgeSemantics::State { kind, .. } | EdgeSemantics::Mindmap { kind } => {
      generic_edge_visual_defaults(*kind, false)
    }
  }
}

fn describe_edge_visual_badge(
  sem: &EdgeSemantics,
  line_style: EdgeLineStyle,
  start_marker: EdgeMarker,
  end_marker: EdgeMarker,
  has_visual_override: bool,
) -> String {
  match sem {
    EdgeSemantics::Class { kind, .. } => {
      if !has_visual_override {
        format!("UML · {}", kind.label())
      } else if let Some(rev) = match_canonical_class_relation(line_style, end_marker, start_marker)
      {
        format!("UML · {} (Reversed)", rev.label())
      } else {
        "UML · Custom".to_owned()
      }
    }
    EdgeSemantics::Er {
      from_card,
      to_card,
      identifying,
    } => {
      if !has_visual_override {
        format!(
          "ER · {}:{} · {}",
          from_card.label(),
          to_card.label(),
          if *identifying { "Solid" } else { "Dashed" }
        )
      } else {
        "ER · Custom".to_owned()
      }
    }
    EdgeSemantics::Sequence { kind, .. } => {
      if !has_visual_override {
        format!("Sequence · {}", kind.label())
      } else {
        "Sequence · Custom".to_owned()
      }
    }
    EdgeSemantics::Flowchart {
      kind,
      bidirectional,
    }
    | EdgeSemantics::Arch {
      kind,
      bidirectional,
      ..
    } => {
      if !has_visual_override {
        if *bidirectional {
          format!("{} · Bidirectional", kind.label())
        } else {
          kind.label().to_owned()
        }
      } else {
        format!("{} · Custom", line_style.label())
      }
    }
    EdgeSemantics::State { kind, .. } | EdgeSemantics::Mindmap { kind } => {
      if !has_visual_override {
        kind.label().to_owned()
      } else {
        format!("{} · Custom", line_style.label())
      }
    }
  }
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

fn collect_all_doc_ids(doc: &Document) -> HashSet<String> {
  let mut ids = HashSet::new();
  match &doc.diagram {
    Diagram::Arch(arch) => {
      for l in &arch.layers {
        ids.insert(l.id.clone());
        for n in &l.nodes {
          ids.insert(n.id.clone());
        }
      }
      for e in &arch.edges {
        if let Some(id) = &e.id {
          ids.insert(id.clone());
        }
      }
    }
    Diagram::Mindmap(mm) => {
      collect_mindmap_ids(&mm.root, &mut ids);
      for r in &mm.relations {
        if let Some(id) = &r.id {
          ids.insert(id.clone());
        }
      }
    }
    Diagram::Sequence(seq) => {
      for p in &seq.participants {
        ids.insert(p.id.clone());
      }
      collect_seq_event_ids(&seq.events, &mut ids);
    }
    Diagram::Flowchart(flow) => {
      for g in &flow.groups {
        ids.insert(g.id.clone());
      }
      for n in &flow.nodes {
        ids.insert(n.id.clone());
      }
      for e in &flow.edges {
        if let Some(id) = &e.id {
          ids.insert(id.clone());
        }
      }
    }
    Diagram::Class(cd) => {
      for p in &cd.packages {
        ids.insert(p.id.clone());
      }
      for c in &cd.classes {
        ids.insert(c.id.clone());
      }
      for r in &cd.relations {
        if let Some(id) = &r.id {
          ids.insert(id.clone());
        }
      }
    }
    Diagram::Er(er) => {
      for g in &er.groups {
        ids.insert(g.id.clone());
      }
      for e in &er.entities {
        ids.insert(e.id.clone());
      }
      for r in &er.relations {
        if let Some(id) = &r.id {
          ids.insert(id.clone());
        }
      }
    }
    Diagram::State(sd) => {
      for r in &sd.regions {
        ids.insert(r.id.clone());
      }
      for s in &sd.states {
        ids.insert(s.id.clone());
      }
      for t in &sd.transitions {
        if let Some(id) = &t.id {
          ids.insert(id.clone());
        }
      }
    }
  }
  ids
}

fn collect_mindmap_node_options(node: &MindmapNode, out: &mut Vec<(String, String)>) {
  out.push((node.id.clone(), node.title.clone()));
  for c in &node.children {
    collect_mindmap_node_options(c, out);
  }
}

fn collect_seq_event_ids(events: &[SeqEvent], out: &mut HashSet<String>) {
  for ev in events {
    match ev {
      SeqEvent::Message(m) => {
        if let Some(id) = &m.id {
          out.insert(id.clone());
        }
      }
      SeqEvent::Group(g) => {
        if let Some(id) = &g.id {
          out.insert(id.clone());
        }
        collect_seq_event_ids(&g.events, out);
        for br in &g.else_branches {
          collect_seq_event_ids(&br.events, out);
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
}

fn next_unique_id(doc: &Document, prefix: &str) -> (String, usize) {
  let existing = collect_all_doc_ids(doc);
  let mut idx = 1usize;
  loop {
    let candidate = format!("{prefix}_{idx}");
    if !existing.contains(&candidate) {
      return (candidate, idx);
    }
    idx += 1;
  }
}

fn next_arch_slot(layer: &ArchLayer) -> (u8, Option<f32>, Option<f32>) {
  let max_row = layer.nodes.iter().map(|n| n.row).max().unwrap_or(0);
  let row_nodes: Vec<&ArchNode> = layer.nodes.iter().filter(|n| n.row == max_row).collect();
  if row_nodes.is_empty() {
    return (0, None, None);
  }
  let any_explicit = row_nodes
    .iter()
    .any(|n| n.col.is_some() || n.span.is_some());
  if any_explicit {
    let rightmost = row_nodes
      .iter()
      .map(|n| n.col.unwrap_or(0.0) + n.span.unwrap_or(3.0))
      .fold(0.0_f32, f32::max);
    if rightmost <= 8.0 {
      (max_row, Some(rightmost), Some((12.0 - rightmost).min(4.0)))
    } else {
      (max_row.saturating_add(1), None, None)
    }
  } else if row_nodes.len() < 3 {
    (max_row, None, None)
  } else {
    (max_row.saturating_add(1), None, None)
  }
}

fn append_mindmap_child(node: &mut MindmapNode, target_id: &str, child: MindmapNode) -> bool {
  if node.id == target_id {
    node.collapsed = false;
    node.children.push(child);
    return true;
  }
  for c in &mut node.children {
    if append_mindmap_child(c, target_id, child.clone()) {
      return true;
    }
  }
  false
}

fn duplicate_mindmap_sibling(parent: &mut MindmapNode, target_id: &str, new_id: &str) -> bool {
  if let Some(idx) = parent.children.iter().position(|c| c.id == target_id) {
    let orig = &parent.children[idx];
    let copy = MindmapNode {
      id: new_id.to_owned(),
      title: format!("{} Copy", orig.title),
      note: orig.note.clone(),
      badge: orig.badge.clone(),
      tone: orig.tone,
      side: orig.side,
      collapsed: false,
      children: Vec::new(),
    };
    parent.children.insert(idx + 1, copy);
    return true;
  }
  for c in &mut parent.children {
    if duplicate_mindmap_sibling(c, target_id, new_id) {
      return true;
    }
  }
  false
}

#[cfg(test)]
mod tests {
  use super::*;
  use specdraw_core::ir::{Corridor, Side};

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
    let yaml_path = dir.path().join("arch.specdraw.yaml");
    let json_path = dir.path().join("arch.specdraw.json");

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
    let path = dir.path().join("arch.specdraw.yaml");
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
      .replace("`SpecDraw` 核心引擎分层架构", "AI 更新后的架构图标题");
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

  #[test]
  fn drag_commit_and_undo_redo_work_across_all_four_diagram_kinds() {
    let cases = [
      (BuiltInSample::Arch, "ir_codec"),
      (BuiltInSample::Mindmap, "b_ir"),
      (BuiltInSample::Sequence, "mcp"),
      (BuiltInSample::Flowchart, "parse"),
      (BuiltInSample::Class, "order"),
      (BuiltInSample::Er, "subscriptions"),
      (BuiltInSample::State, "authorizing"),
    ];

    for (sample, node_id) in cases {
      let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
      let before = ws
        .entity_bounds(node_id)
        .unwrap_or_else(|| panic!("missing {node_id} in {sample:?}"));

      assert!(!ws.commit_node_drag(node_id, 0.0, 0.0).expect("noop drag"));
      assert!(
        !ws
          .commit_node_drag(node_id, f64::NAN, 8.0)
          .expect("nan drag")
      );
      assert!(!ws.history.can_undo());

      assert!(
        ws.commit_node_drag(node_id, 24.0, 16.0)
          .expect("drag commit")
      );
      assert!(ws.history.can_undo());
      assert!(!ws.history.can_redo());
      let moved = ws.entity_bounds(node_id).expect("moved bounds");
      assert!(
        (moved.x - before.x).abs() >= 8.0 || (moved.y - before.y).abs() >= 8.0,
        "expected {node_id} in {sample:?} to shift: before={before:?} moved={moved:?}"
      );

      // Undo restores exact original document & coordinates.
      let undone = ws.undo().expect("undo");
      assert!(undone.is_some());
      assert!(ws.history.can_redo());
      assert!(!ws.doc.overrides.nodes.contains_key(node_id));
      let restored = ws.entity_bounds(node_id).expect("restored bounds");
      assert!((restored.x - before.x).abs() < 1e-6);
      assert!((restored.y - before.y).abs() < 1e-6);

      // Redo re-applies the override cleanly (sequence locks dy=0).
      let expected_dy = if sample == BuiltInSample::Sequence {
        0.0
      } else {
        16.0
      };
      let redone = ws.redo().expect("redo");
      assert!(redone.is_some());
      assert_eq!(
        ws.doc.overrides.nodes.get(node_id).map(|o| (o.dx, o.dy)),
        Some((24.0, expected_dy))
      );
    }
  }

  #[test]
  fn history_stack_truncates_redo_branch_and_respects_capacity() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
    ws.history = HistoryStack::with_capacity(3);

    for i in 1..=5 {
      ws.commit_node_drag("ir_codec", 8.0, 0.0)
        .unwrap_or_else(|e| panic!("step {i} failed: {e}"));
    }
    assert_eq!(ws.history.undo_len(), 3, "bounded capacity must cap at 3");
    assert_eq!(
      ws.doc.overrides.nodes.get("ir_codec").map(|o| o.dx),
      Some(40.0)
    );

    ws.undo().expect("undo 1");
    assert_eq!(ws.history.redo_len(), 1);
    // New mutation after undo must discard redo branch.
    ws.commit_node_drag("ir_codec", 0.0, 16.0)
      .expect("branch edit");
    assert_eq!(ws.history.redo_len(), 0);
    assert_eq!(
      ws.doc.overrides.nodes.get("ir_codec").map(|o| (o.dx, o.dy)),
      Some((32.0, 16.0))
    );
  }

  #[test]
  fn edge_override_and_mindmap_collapse_toggle_round_trip_with_undo() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Mindmap).expect("load mindmap");
    let full_count = ws.rendered.scene.nodes.len();
    let collapsed = ws.toggle_node_collapsed("b_ir").expect("collapse b_ir");
    assert!(collapsed);
    assert!(ws.rendered.scene.nodes.len() < full_count);

    ws.undo().expect("undo collapse");
    assert_eq!(ws.rendered.scene.nodes.len(), full_count);

    // Edge override on arch fixture.
    let mut arch_ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
    arch_ws
      .set_edge_override(
        "e1",
        EdgeOverride {
          from_side: Some(Side::Bottom),
          to_side: Some(Side::Top),
          corridor: Some(Corridor::Right),
          label_dx: 8.0,
          label_dy: -8.0,
          ..EdgeOverride::default()
        },
        true,
      )
      .expect("set edge override");
    assert!(arch_ws.doc.overrides.edges.contains_key("e1"));
    assert!(arch_ws.reset_edge_override("e1").expect("reset edge"));
    assert!(!arch_ws.doc.overrides.edges.contains_key("e1"));
    arch_ws.undo().expect("undo reset edge");
    assert!(arch_ws.doc.overrides.edges.contains_key("e1"));
  }

  #[test]
  fn stress_500_node_document_renders_and_commits_drag_overrides_cleanly() {
    let doc = build_stress_arch_document(500);
    let yaml = doc.to_yaml().expect("serialize 500-node doc");
    let mut ws = StudioWorkspace::from_source_str(&yaml, None).expect("render 500-node doc");

    let peers = ws.peer_node_boxes();
    assert_eq!(peers.len(), 500);
    assert!(!ws.rendered.svg.contains("<foreignObject"));

    let before = ws.entity_bounds("n_0250").expect("n_0250 bounds");
    assert!(
      ws.commit_node_drag("n_0250", 16.0, -8.0)
        .expect("drag n_0250")
    );
    let after = ws.entity_bounds("n_0250").expect("n_0250 after drag");
    assert!((after.x - before.x - 16.0).abs() <= 8.0);
    assert!(ws.undo().expect("undo 500-node drag").is_some());
    assert!(!ws.doc.overrides.nodes.contains_key("n_0250"));
  }

  #[test]
  fn export_bundle_writes_valid_dual_theme_svg_png_and_pdf_for_all_four_samples() {
    for sample in BuiltInSample::ALL {
      let dir = tempfile::tempdir().expect("tempdir");
      let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
      let opts = ExportOptions {
        output_dir: dir.path().to_path_buf(),
        svg: true,
        png: true,
        pdf: true,
        png_scale: 2.0,
        themes: ExportThemeMode::Both,
      };
      let artifacts = ws.export_bundle(&opts).expect("export bundle");
      assert_eq!(
        artifacts.len(),
        6,
        "expected 6 dual-theme files for {sample:?}"
      );

      let mut light_svg = String::new();
      let mut dark_svg = String::new();
      for art in &artifacts {
        assert!(art.path.exists(), "missing exported file: {:?}", art.path);
        assert!(art.bytes > 100);
        let data = fs::read(&art.path).expect("read artifact");
        assert_eq!(data.len(), art.bytes);
        match art.format {
          "svg" => {
            let text = String::from_utf8(data).expect("valid utf8 svg");
            assert!(text.starts_with("<svg "));
            assert!(!text.contains("<foreignObject"));
            if art.theme == "light" {
              light_svg = text;
            } else {
              dark_svg = text;
            }
          }
          "png" => {
            assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n", "invalid PNG magic header");
          }
          "pdf" => {
            assert_eq!(&data[..5], b"%PDF-", "invalid PDF magic header");
          }
          other => panic!("unexpected format {other}"),
        }
      }
      assert_ne!(
        light_svg, dark_svg,
        "light and dark SVG must differ for {sample:?}"
      );
    }

    // Error gate when zero formats selected.
    let dir = tempfile::tempdir().expect("tempdir");
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
    let empty_opts = ExportOptions {
      output_dir: dir.path().to_path_buf(),
      svg: false,
      png: false,
      pdf: false,
      png_scale: 2.0,
      themes: ExportThemeMode::Current,
    };
    assert!(ws.export_bundle(&empty_opts).is_err());
  }

  #[test]
  fn focus_entity_centers_camera_on_node_edge_group_and_diagnostic_targets() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("load flowchart");
    let cam_node = ws
      .focus_entity("pay_cb", 900.0, 680.0)
      .expect("focus flowchart node");
    let rect = ws.entity_bounds("pay_cb").expect("node rect");
    let (sx, sy) = cam_node.svg_to_screen(rect.center_x(), rect.center_y());
    assert!((sx - 450.0).abs() < 1e-6);
    assert!((sy - 340.0).abs() < 1e-6);
    assert_eq!(
      ws.selected.as_ref().map(|s| (&s.id, s.kind)),
      Some((&"pay_cb".to_owned(), EntityKind::Node))
    );

    assert!(ws.focus_entity("sg_pay", 900.0, 680.0).is_some());
    assert_eq!(
      ws.selected.as_ref().map(|s| s.kind),
      Some(EntityKind::Group)
    );
    assert!(ws.focus_entity("nonexistent_id", 900.0, 680.0).is_none());

    // Induce real NODE_OVERLAP diagnostic by dragging `auth` onto `parse`, then focus diagnostic target.
    let parse_rect = ws.entity_bounds("parse").expect("parse");
    let auth_rect = ws.entity_bounds("auth").expect("auth");
    ws.commit_node_drag(
      "auth",
      parse_rect.x - auth_rect.x,
      parse_rect.y - auth_rect.y,
    )
    .expect("force overlap");
    let report = ws.effective_report();
    let overlap = report
      .diagnostics
      .iter()
      .find(|d| d.code == DiagnosticCode::NodeOverlap)
      .expect("expected NODE_OVERLAP diagnostic");
    let target_id = overlap.target_id.as_deref().expect("overlap target_id");
    assert!(ws.focus_entity(target_id, 900.0, 680.0).is_some());
  }

  #[test]
  fn theme_token_override_and_outline_filter_and_command_catalog_work() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
    ws.set_theme_token(ThemeTokenField::Accent, "#DC2626")
      .expect("set accent token");
    assert!(ws.rendered.svg.contains("#DC2626"));
    assert!(ws.history.can_undo());

    ws.undo().expect("undo accent token");
    assert!(ws.doc.theme.tokens.accent.is_none());

    let filtered = filter_outline(&ws.outline, "ir_codec");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].children.len(), 1);
    assert_eq!(filtered[0].children[0].id, "ir_codec");

    let actions = ws.build_command_actions();
    assert!(actions.iter().any(|a| a.id == "cmd:export-dual"));
    assert!(actions.iter().any(|a| a.id == "focus:ir_codec"));
  }

  #[test]
  fn preview_and_commit_node_override_records_single_undo_entry_and_skips_noop() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
    let before = ws.entity_bounds("ir_codec").expect("ir_codec bounds");

    // Simulate typing "1", "2", "0" in compact NumberInput (`on_value_change`).
    for typed in [1.0, 12.0, 120.0] {
      ws.preview_node_override(
        "ir_codec",
        NodeOverride {
          dx: typed,
          ..NodeOverride::default()
        },
      )
      .expect("preview node override");
    }
    assert_eq!(
      ws.history.undo_len(),
      0,
      "per-keystroke previews must not push Undo entries"
    );
    assert!(
      ws.can_undo(),
      "workspace can_undo must report true while a non-empty preview is active"
    );
    assert_eq!(
      ws.doc.overrides.nodes.get("ir_codec").map(|o| o.dx),
      Some(120.0)
    );

    // Final Enter / blur commit pushes exactly ONE Undo snapshot back to 0.0.
    ws.commit_node_override(
      "ir_codec",
      NodeOverride {
        dx: 120.0,
        ..NodeOverride::default()
      },
    )
    .expect("commit node override");
    assert_eq!(ws.history.undo_len(), 1);

    // Single Undo restores exact original coordinates (0.0, override removed).
    ws.undo().expect("undo committed edit");
    assert!(!ws.doc.overrides.nodes.contains_key("ir_codec"));
    let restored = ws.entity_bounds("ir_codec").expect("restored bounds");
    assert!((restored.x - before.x).abs() < 1e-6);

    // Typing a value then returning to 0.0 before blur must produce ZERO Undo entries.
    ws.preview_node_override(
      "ir_codec",
      NodeOverride {
        dx: 16.0,
        ..NodeOverride::default()
      },
    )
    .expect("preview 16");
    ws.preview_node_override("ir_codec", NodeOverride::default())
      .expect("preview back to 0");
    ws.commit_node_override("ir_codec", NodeOverride::default())
      .expect("commit back to 0");
    assert_eq!(ws.history.undo_len(), 0);

    // Discrete stepper click (`on_value_change` + immediate `on_value_commit`) pushes 1 entry.
    let step_ov = NodeOverride {
      dx: 8.0,
      ..NodeOverride::default()
    };
    ws.preview_node_override("ir_codec", step_ov.clone())
      .expect("stepper preview");
    ws.commit_node_override("ir_codec", step_ov)
      .expect("stepper commit");
    assert_eq!(ws.history.undo_len(), 1);
    ws.undo().expect("undo stepper");
    assert!(!ws.doc.overrides.nodes.contains_key("ir_codec"));

    // Mid-edit Cmd+Z before blur cleanly reverts the uncommitted preview.
    ws.preview_node_override(
      "ir_codec",
      NodeOverride {
        dx: 32.0,
        ..NodeOverride::default()
      },
    )
    .expect("uncommitted preview");
    let undone_label = ws.undo().expect("mid-edit undo");
    assert_eq!(undone_label.as_deref(), Some("Edit node ir_codec"));
    assert!(!ws.doc.overrides.nodes.contains_key("ir_codec"));
    ws.redo().expect("redo mid-edit");
    assert_eq!(
      ws.doc.overrides.nodes.get("ir_codec").map(|o| o.dx),
      Some(32.0)
    );
  }

  #[test]
  fn preview_and_commit_edge_override_records_single_undo_entry() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
    for typed in [4.0, 12.0, 24.0] {
      ws.preview_edge_override(
        "e1",
        EdgeOverride {
          label_dx: typed,
          ..EdgeOverride::default()
        },
      )
      .expect("preview edge label_dx");
    }
    assert_eq!(ws.history.undo_len(), 0);

    ws.commit_edge_override(
      "e1",
      EdgeOverride {
        label_dx: 24.0,
        ..EdgeOverride::default()
      },
    )
    .expect("commit edge label_dx");
    assert_eq!(ws.history.undo_len(), 1);
    assert_eq!(
      ws.doc.overrides.edges.get("e1").map(|o| o.label_dx),
      Some(24.0)
    );

    ws.undo().expect("undo edge commit");
    assert!(!ws.doc.overrides.edges.contains_key("e1"));
  }

  #[test]
  fn rank_command_actions_uses_fuzzy_scoring_and_preserves_curated_order() {
    let ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
    let all = ws.build_command_actions();

    // Empty query preserves curated action order up to limit.
    let empty = rank_command_actions(all.clone(), "   ", 5);
    assert_eq!(empty.len(), 5);
    assert_eq!(empty[0].id, "cmd:new-diagram");
    assert_eq!(empty[1].id, "cmd:open-file");

    // Abbreviation queries that substring `command_matches` rejected now rank #1 via fuzzy score.
    let expng = rank_command_actions(all.clone(), "expng", 10);
    assert!(!expng.is_empty(), "expected fuzzy match for 'expng'");
    assert_eq!(expng[0].id, "cmd:export-png-as");
    assert!(expng.iter().any(|a| a.id == "cmd:export-dual"));

    let exdual = rank_command_actions(all.clone(), "exdual", 10);
    assert!(!exdual.is_empty(), "expected fuzzy match for 'exdual'");
    assert_eq!(exdual[0].id, "cmd:export-dual");

    let edark = rank_command_actions(all.clone(), "edark", 10);
    assert!(!edark.is_empty(), "expected fuzzy match for 'edark'");
    assert_eq!(edark[0].id, "cmd:theme-dark");

    let bp = rank_command_actions(all.clone(), "bp", 10);
    assert!(
      bp.iter().any(|a| a.id == "cmd:theme-blueprint"),
      "expected fuzzy match for 'bp' -> Blueprint"
    );

    // Negative / non-matching query returns empty.
    let none = rank_command_actions(all, "zzzz_unmatched_query", 10);
    assert!(none.is_empty());

    // Bilingual zh-CN catalog matches both Chinese labels and English keyword aliases.
    let zh_all = ws.build_command_actions_for_locale(UiLocale::ZhCn);
    assert!(
      rank_command_actions(zh_all.clone(), "设置", 10)
        .iter()
        .any(|a| a.id == "cmd:settings"),
      "zh-CN query '设置' must find cmd:settings"
    );
    assert!(
      rank_command_actions(zh_all.clone(), "settings", 10)
        .iter()
        .any(|a| a.id == "cmd:settings"),
      "English alias 'settings' must also match cmd:settings in zh-CN mode"
    );
    assert!(
      rank_command_actions(zh_all.clone(), "导出", 10)
        .iter()
        .any(|a| a.id == "cmd:export-png-as"),
      "zh-CN query '导出' must find export actions"
    );
    assert!(
      rank_command_actions(zh_all, "expng", 10)
        .iter()
        .any(|a| a.id == "cmd:export-png-as"),
      "English fuzzy alias 'expng' must still find cmd:export-png-as in zh-CN mode"
    );
  }

  #[test]
  fn live_ir_editor_format_switch_mermaid_import_and_all_themes_export_work() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
    let orig_title = ws.doc.meta.title.clone();

    // 1. Valid inline edit updates rendered SVG and pushes 1 Undo entry.
    let edited = ws
      .raw_source
      .replace(&orig_title, "Polished Architecture Title");
    assert!(ws.apply_editor_source(&edited).expect("apply valid edit"));
    assert_eq!(ws.doc.meta.title, "Polished Architecture Title");
    assert!(ws.rendered.svg.contains("Polished Architecture Title"));
    assert_eq!(ws.history.undo_len(), 1);

    // 2. Broken edit preserves last valid SVG and records parse_error.
    let prev_svg = ws.rendered.svg.clone();
    assert!(ws.apply_editor_source("version: [broken").is_err());
    assert!(ws.parse_error.is_some());
    assert_eq!(ws.rendered.svg, prev_svg);

    // 3. Undo restores original document cleanly.
    ws.undo().expect("undo editor edit");
    assert_eq!(ws.doc.meta.title, orig_title);
    assert!(ws.parse_error.is_none());

    // 4. Lossless YAML <-> JSON format toggle.
    ws.set_source_format(SourceFormat::Json)
      .expect("switch to json");
    assert!(ws.raw_source.trim_start().starts_with('{'));
    ws.set_source_format(SourceFormat::Yaml)
      .expect("switch back to yaml");
    assert!(ws.raw_source.contains("version:"));

    // 5. Mermaid import inside workspace produces 0-error diagrams across all 5 families + Undo support.
    for (src, expected_kind) in [
      (
        include_str!("../../../fixtures/mermaid/order-flow.mmd"),
        DiagramKind::Flowchart,
      ),
      (
        include_str!("../../../fixtures/mermaid/payment-class.mmd"),
        DiagramKind::Class,
      ),
      (
        include_str!("../../../fixtures/mermaid/saas-billing-er.mmd"),
        DiagramKind::Er,
      ),
      (
        include_str!("../../../fixtures/mermaid/order-state.mmd"),
        DiagramKind::State,
      ),
      (
        include_str!("../../../fixtures/mermaid/specdraw-mindmap.mmd"),
        DiagramKind::Mindmap,
      ),
      (
        include_str!("../../../fixtures/mermaid/styled-deploy-flow.mmd"),
        DiagramKind::Flowchart,
      ),
    ] {
      ws.import_mermaid_source(src)
        .unwrap_or_else(|e| panic!("import mermaid {expected_kind:?} failed: {e}"));
      assert_eq!(ws.doc.kind(), expected_kind);
      assert!(
        ws.rendered.report.ok,
        "imported {expected_kind:?} failed lint: {:?}",
        ws.rendered.report.diagnostics
      );
      ws.undo().expect("undo mermaid import");
      assert_eq!(ws.doc.kind(), DiagramKind::Arch);
    }
    assert!(ws.import_mermaid_source("pie\n  \"A\" : 50").is_err());

    // 6. ExportThemeMode::All emits all 5 distinct theme SVGs.
    let dir = tempfile::tempdir().expect("tempdir");
    let opts = ExportOptions {
      output_dir: dir.path().to_path_buf(),
      svg: true,
      png: false,
      pdf: false,
      png_scale: 2.0,
      themes: ExportThemeMode::All,
    };
    let artifacts = ws.export_bundle(&opts).expect("export all 5 themes");
    assert_eq!(artifacts.len(), 5);
    assert_eq!(
      ExportThemeMode::Current.button_label(ThemePreset::Blueprint),
      "Export Blueprint"
    );
    assert_eq!(
      ExportThemeMode::All.button_label(ThemePreset::EditorialLight),
      "Export All 5 Themes"
    );
  }

  #[test]
  fn edge_color_tone_flow_and_keyboard_node_nudge_work_with_undo() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Class).expect("load class");

    // 1. Node tone override + Undo
    ws.set_node_tone("order", Some(Tone::Purple))
      .expect("set node tone");
    assert_eq!(
      ws.doc.overrides.nodes.get("order").and_then(|o| o.tone),
      Some(Tone::Purple)
    );
    ws.undo().expect("undo node tone");
    assert!(!ws.doc.overrides.nodes.contains_key("order"));

    // 2. Edge tone -> custom HEX color -> invalid HEX rejection -> flow toggle
    let edge_key = "order->order_item";
    ws.set_edge_tone(edge_key, Some(Tone::Teal))
      .expect("set edge tone");
    assert!(ws.rendered.svg.contains("uml-filled-diamond-c0d9488"));

    ws.set_edge_color(edge_key, Some("#ec4899"))
      .expect("set edge hex");
    assert_eq!(
      ws.doc
        .overrides
        .edges
        .get(edge_key)
        .and_then(|o| o.color.as_deref()),
      Some("#EC4899")
    );
    assert_eq!(
      ws.doc.overrides.edges.get(edge_key).and_then(|o| o.tone),
      None,
      "custom hex color should clear competing tone"
    );
    assert!(ws.rendered.svg.contains("uml-filled-diamond-cec4899"));

    assert!(ws.set_edge_color(edge_key, Some("bad-hex")).is_err());

    // Class diagram defaults to animated=true, so toggle turns it explicitly off.
    let next_anim = ws.toggle_edge_animated(edge_key).expect("toggle flow off");
    assert!(!next_anim);
    assert!(ws.rendered.svg.contains(r#"data-flow="disabled""#));

    // 3. Keyboard 8px nudge on normal node & horizontal-only lock on Sequence participant.
    ws.selected = Some(EntitySelection {
      id: "order".to_owned(),
      kind: EntityKind::Node,
    });
    assert!(
      ws.nudge_selected_node(8.0, -16.0)
        .expect("nudge class node")
    );
    assert_eq!(
      ws.doc.overrides.nodes.get("order").map(|o| (o.dx, o.dy)),
      Some((8.0, -16.0))
    );

    let mut seq_ws = StudioWorkspace::from_sample(BuiltInSample::Sequence).expect("load seq");
    seq_ws.selected = Some(EntitySelection {
      id: "mcp".to_owned(),
      kind: EntityKind::Node,
    });
    assert!(seq_ws.nudge_selected_node(16.0, 24.0).expect("nudge seq"));
    assert_eq!(
      seq_ws.doc.overrides.nodes.get("mcp").map(|o| (o.dx, o.dy)),
      Some((16.0, 0.0)),
      "sequence nudge must lock dy=0"
    );
    assert!(
      seq_ws
        .peer_node_boxes()
        .iter()
        .all(|p| !p.id.ends_with("_footer")),
      "peer_node_boxes must exclude duplicate sequence _footer nodes"
    );
  }

  #[test]
  fn camera_compensation_keeps_dragged_and_untouched_nodes_pixel_locked_on_screen() {
    let cases = [
      (BuiltInSample::Arch, "ai_skill", "svg_gen", false),
      (BuiltInSample::Mindmap, "root", "b_ir", false),
      (BuiltInSample::Sequence, "user", "core", true),
      (BuiltInSample::Flowchart, "start", "risk", false),
      (BuiltInSample::Class, "order", "payment_gateway", false),
      (BuiltInSample::Er, "organizations", "invoices", false),
      (BuiltInSample::State, "init", "authorizing", false),
    ];

    for (sample, target_id, peer_id, is_seq) in cases {
      let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
      ws.camera = ViewportCamera::new(0.75, 120.0, 60.0);

      let old_target = ws.entity_bounds(target_id).expect("old target");
      let old_peer = ws.entity_bounds(peer_id).expect("old peer");
      let old_target_scr = ws.camera.svg_to_screen(old_target.x, old_target.y);
      let old_peer_scr = ws.camera.svg_to_screen(old_peer.x, old_peer.y);

      // Drag far top-left (triggers left & top SVG canvas expansion + camera compensation).
      let dx = -380.0;
      let dy = if is_seq { 0.0 } else { -280.0 };
      assert!(ws.commit_node_drag(target_id, dx, dy).expect("drag commit"));

      let new_target = ws.entity_bounds(target_id).expect("new target");
      let new_peer = ws.entity_bounds(peer_id).expect("new peer");
      let new_target_scr = ws.camera.svg_to_screen(new_target.x, new_target.y);
      let new_peer_scr = ws.camera.svg_to_screen(new_peer.x, new_peer.y);

      assert!(
        (new_target_scr.0 - (old_target_scr.0 + dx * ws.camera.zoom)).abs() < 0.2,
        "{sample:?}: dragged node screen X jumped: got {}, expected {}",
        new_target_scr.0,
        old_target_scr.0 + dx * ws.camera.zoom
      );
      assert!(
        (new_target_scr.1 - (old_target_scr.1 + dy * ws.camera.zoom)).abs() < 0.2,
        "{sample:?}: dragged node screen Y jumped: got {}, expected {}",
        new_target_scr.1,
        old_target_scr.1 + dy * ws.camera.zoom
      );
      assert!(
        (new_peer_scr.0 - old_peer_scr.0).abs() < 0.2
          && (new_peer_scr.1 - old_peer_scr.1).abs() < 0.2,
        "{sample:?}: untouched peer moved on screen: before={old_peer_scr:?} after={new_peer_scr:?}"
      );

      // Undo must restore tight canvas while keeping untouched peer stationary on screen.
      ws.undo().expect("undo");
      let undo_peer = ws.entity_bounds(peer_id).expect("undo peer");
      let undo_peer_scr = ws.camera.svg_to_screen(undo_peer.x, undo_peer.y);
      assert!(
        (undo_peer_scr.0 - old_peer_scr.0).abs() < 0.2
          && (undo_peer_scr.1 - old_peer_scr.1).abs() < 0.2,
        "{sample:?}: undo shifted untouched peer on screen: before={old_peer_scr:?} after={undo_peer_scr:?}"
      );
    }
  }

  #[test]
  fn single_file_export_and_clipboard_payloads_produce_valid_outputs() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("load flowchart");
    let dir = tempfile::tempdir().expect("tempdir");

    // 1. Single-file SVG, PNG, and PDF export for active theme.
    let svg_name = ws.suggested_single_export_filename(SingleExportFormat::Svg);
    assert!(svg_name.ends_with(".light.svg"));

    let svg_path = dir.path().join("nested").join(&svg_name);
    let svg_art = ws
      .export_single_file(&svg_path, SingleExportFormat::Svg, 2.0)
      .expect("single svg");
    assert_eq!(svg_art.format, "svg");
    let svg_text = fs::read_to_string(&svg_path).expect("read svg");
    assert!(svg_text.starts_with("<svg ") && !svg_text.contains("<foreignObject"));

    let png_path = dir.path().join("single.png");
    let png_art = ws
      .export_single_file(&png_path, SingleExportFormat::Png, 2.0)
      .expect("single png");
    assert_eq!(png_art.format, "png");
    let png_bytes = fs::read(&png_path).expect("read png");
    assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

    let pdf_path = dir.path().join("single.pdf");
    let pdf_art = ws
      .export_single_file(&pdf_path, SingleExportFormat::Pdf, 2.0)
      .expect("single pdf");
    assert_eq!(pdf_art.format, "pdf");
    let pdf_bytes = fs::read(&pdf_path).expect("read pdf");
    assert!(pdf_bytes.starts_with(b"%PDF-"));

    // Invalid scale must fail fast.
    assert!(
      ws.export_single_file(&png_path, SingleExportFormat::Png, 0.0)
        .is_err()
    );
    assert!(ws.render_clipboard_rgba(12.0).is_err());
    assert!(ws.render_clipboard_png(12.0).is_err());

    // 2. Clipboard payloads: lossless PNG, RGBA image, pure SVG, and canonical YAML/JSON IR.
    let clip_png = ws.render_clipboard_png(2.0).expect("clipboard png");
    assert_eq!(clip_png.width, ws.rendered.width * 2);
    assert_eq!(clip_png.height, ws.rendered.height * 2);
    assert!(clip_png.bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

    let rgba = ws.render_clipboard_rgba(2.0).expect("clipboard rgba");
    assert_eq!(rgba.width, ws.rendered.width * 2);
    assert_eq!(rgba.height, ws.rendered.height * 2);
    assert_eq!(
      rgba.rgba.len(),
      (rgba.width as usize) * (rgba.height as usize) * 4
    );

    assert!(ws.clipboard_svg().starts_with("<svg "));
    let yaml_ir = ws.clipboard_ir().expect("clipboard yaml");
    assert_eq!(Document::parse(&yaml_ir).expect("reparse yaml"), ws.doc);

    ws.set_source_format(SourceFormat::Json)
      .expect("switch json");
    let json_ir = ws.clipboard_ir().expect("clipboard json");
    assert!(json_ir.trim_start().starts_with('{'));
    assert_eq!(Document::parse(&json_ir).expect("reparse json"), ws.doc);

    // 3. Command palette fuzzy matching discovers the new clipboard & single-export commands.
    let actions = ws.build_command_actions();
    let ranked_png = rank_command_actions(actions.clone(), "cpng", 10);
    assert!(ranked_png.iter().any(|a| a.id == "cmd:copy-png"));
    let ranked_pdf = rank_command_actions(actions, "epdf", 10);
    assert!(ranked_pdf.iter().any(|a| a.id == "cmd:export-pdf-as"));
  }

  #[test]
  fn edge_waypoints_commit_clear_undo_and_camera_compensation_work() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("load flowchart");
    ws.camera = ViewportCamera::new(0.8, 100.0, 50.0);
    let edge_key = "start->auth";
    let peer_before = ws.entity_bounds("risk").expect("risk before");
    let peer_scr_before = ws.camera.svg_to_screen(peer_before.x, peer_before.y);

    // 1. Commit a waypoint past top-left (-110, -70) so canvas expands left/top AND camera compensates.
    assert!(
      ws.commit_edge_waypoints(edge_key, &[(-110.0, -70.0), (240.0, 180.0)])
        .expect("commit waypoints")
    );
    assert_eq!(
      ws.doc
        .overrides
        .edges
        .get(edge_key)
        .map(|o| o.waypoints.len()),
      Some(2)
    );
    assert!(ws.rendered.svg.contains("data-edge-waypoints="));
    assert!(ws.rendered.scene.origin_shift_x > 0.0 && ws.rendered.scene.origin_shift_y > 0.0);

    // Untouched peer node must stay pixel-locked on screen despite 4-way expansion!
    let peer_after = ws.entity_bounds("risk").expect("risk after");
    let peer_scr_after = ws.camera.svg_to_screen(peer_after.x, peer_after.y);
    assert!(
      (peer_scr_after.0 - peer_scr_before.0).abs() < 0.2
        && (peer_scr_after.1 - peer_scr_before.1).abs() < 0.2,
      "waypoint canvas expansion drifted untouched peer on screen: before={peer_scr_before:?} after={peer_scr_after:?}"
    );

    // 2. Subsequent SVG-space edit accounts for active origin_shift cleanly (no double shift!).
    let ox = ws.rendered.scene.origin_shift_x;
    let oy = ws.rendered.scene.origin_shift_y;
    assert!(
      ws.commit_edge_waypoints(edge_key, &[(200.0 + ox, 160.0 + oy)])
        .expect("update single waypoint")
    );
    assert_eq!(
      ws.doc
        .overrides
        .edges
        .get(edge_key)
        .map(|o| o.waypoints.as_slice()),
      Some([Waypoint { x: 200.0, y: 160.0 }].as_slice())
    );

    // 3. Clearing waypoints removes the now-empty EdgeOverride cleanly and records Undo.
    assert!(ws.clear_edge_waypoints(edge_key).expect("clear waypoints"));
    assert!(!ws.doc.overrides.edges.contains_key(edge_key));
    assert!(!ws.clear_edge_waypoints(edge_key).expect("noop clear"));

    ws.undo().expect("undo clear");
    assert_eq!(
      ws.doc
        .overrides
        .edges
        .get(edge_key)
        .map(|o| o.waypoints.len()),
      Some(1)
    );
  }

  #[test]
  fn rename_nodes_edges_groups_and_doc_title_across_all_seven_diagram_kinds() {
    fn first_entity(entries: &[OutlineEntry], kind: EntityKind) -> Option<EntitySelection> {
      for e in entries {
        if e.kind == kind && !e.id.starts_with("__") {
          return Some(EntitySelection {
            id: e.id.clone(),
            kind: e.kind,
          });
        }
        if let Some(found) = first_entity(&e.children, kind) {
          return Some(found);
        }
      }
      None
    }

    for sample in BuiltInSample::ALL {
      let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");

      // 1. Document title rename + empty validation + Undo/Redo.
      let orig_title = ws.doc.meta.title.clone();
      assert!(ws.set_doc_title("   ").is_err());
      assert!(!ws.set_doc_title(&orig_title).expect("noop title"));
      assert!(
        ws.set_doc_title("自定义架构图标题")
          .expect("rename doc title")
      );
      assert_eq!(ws.doc.meta.title, "自定义架构图标题");
      assert!(ws.rendered.svg.contains("自定义架构图标题"));
      ws.undo().expect("undo doc title");
      assert_eq!(ws.doc.meta.title, orig_title);

      // 2. Node rename preserves stable ID + layout overrides, rejects empty, supports Undo/Redo.
      let node_sel = first_entity(&ws.outline, EntityKind::Node)
        .unwrap_or_else(|| panic!("expected node in {sample:?}"));
      ws.set_node_tone(&node_sel.id, Some(Tone::Purple))
        .expect("set node tone before rename");
      let before_fields = ws
        .entity_text_fields(&node_sel)
        .unwrap_or_else(|| panic!("expected editable node in {sample:?}"));
      assert!(ws.rename_entity(&node_sel, "   ", None).is_err());

      let next_sub = before_fields
        .secondary_label_title
        .map(|_| "更新后的副标题");
      assert!(
        ws.rename_entity(&node_sel, "订单开始节点", next_sub)
          .expect("rename node")
      );
      let after_fields = ws.entity_text_fields(&node_sel).expect("read renamed node");
      assert_eq!(after_fields.primary, "订单开始节点");
      if next_sub.is_some() {
        assert_eq!(after_fields.secondary.as_deref(), Some("更新后的副标题"));
      }
      // Stable ID and existing override must remain intact!
      assert_eq!(
        ws.doc
          .overrides
          .nodes
          .get(&node_sel.id)
          .and_then(|o| o.tone),
        Some(Tone::Purple)
      );
      assert!(ws.rendered.svg.contains("订单开始节点"));
      assert!(ws.raw_source.contains("订单开始节点"));

      ws.undo().expect("undo node rename");
      assert_eq!(
        ws.entity_text_fields(&node_sel)
          .expect("reverted node")
          .primary,
        before_fields.primary
      );
      ws.redo().expect("redo node rename");
      assert_eq!(
        ws.entity_text_fields(&node_sel)
          .expect("redone node")
          .primary,
        "订单开始节点"
      );

      // 3. Edge rename across all 7 kinds.
      if let Some(edge_sel) = first_entity(&ws.outline, EntityKind::Edge) {
        let edge_fields = ws
          .entity_text_fields(&edge_sel)
          .unwrap_or_else(|| panic!("expected editable edge in {sample:?}"));
        let next_guard = edge_fields.secondary_label_title.map(|_| "qty > 0");
        assert!(
          ws.rename_entity(&edge_sel, "校验通过", next_guard)
            .expect("rename edge")
        );
        let updated_edge = ws.entity_text_fields(&edge_sel).expect("read renamed edge");
        assert_eq!(updated_edge.primary, "校验通过");
        if edge_fields.allow_empty_primary {
          assert!(
            ws.rename_entity(&edge_sel, "", Some(""))
              .expect("clear optional edge label")
          );
          assert_eq!(
            ws.entity_text_fields(&edge_sel)
              .expect("cleared edge")
              .primary,
            ""
          );
        }
      }

      // 4. Group or Layer rename where present.
      if let Some(group_sel) = first_entity(&ws.outline, EntityKind::Layer)
        .or_else(|| first_entity(&ws.outline, EntityKind::Group))
      {
        assert!(
          ws.rename_entity(&group_sel, "核心分组层", None)
            .expect("rename group/layer")
        );
        assert_eq!(
          ws.entity_text_fields(&group_sel)
            .expect("read renamed group/layer")
            .primary,
          "核心分组层"
        );
      }
    }
  }

  #[test]
  fn preview_and_commit_edge_color_records_single_undo_entry_and_skips_noop() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Class).expect("load class");
    let edge_key = "order->order_item";

    // Simulate dragging native color picker through several colors before releasing.
    for hex in ["#1d4ed8", "#7c3aed", "#ec4899"] {
      ws.preview_edge_color(edge_key, Some(hex))
        .expect("preview edge color");
    }
    assert_eq!(
      ws.history.undo_len(),
      0,
      "live color preview must not spam Undo stack"
    );
    assert!(ws.can_undo(), "mid-preview edit should still allow Undo");
    assert_eq!(
      ws.doc
        .overrides
        .edges
        .get(edge_key)
        .and_then(|o| o.color.as_deref()),
      Some("#EC4899")
    );
    assert!(ws.rendered.svg.contains("uml-filled-diamond-cec4899"));

    // Invalid hex during preview must error without dropping pending baseline.
    assert!(ws.preview_edge_color(edge_key, Some("not-hex")).is_err());

    // Final commit records ONE atomic Undo snapshot back to pre-preview state.
    ws.commit_edge_color(edge_key, Some("#ec4899"))
      .expect("commit edge color");
    assert_eq!(ws.history.undo_len(), 1);
    ws.undo().expect("undo committed edge color");
    assert!(!ws.doc.overrides.edges.contains_key(edge_key));

    // Previewing a color and reverting back to empty before commit skips no-op Undo.
    ws.preview_edge_color(edge_key, Some("#059669"))
      .expect("preview temporary color");
    ws.commit_edge_color(edge_key, None)
      .expect("commit empty back to original");
    assert_eq!(ws.history.undo_len(), 0);

    // Mid-preview Undo before commit restores baseline cleanly.
    ws.preview_edge_color(edge_key, Some("#dc2626"))
      .expect("preview red");
    assert!(ws.undo().expect("undo mid-preview").is_some());
    assert!(!ws.doc.overrides.edges.contains_key(edge_key));
  }

  #[test]
  fn preview_and_commit_theme_token_records_single_undo_and_normalizes_preset_default() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");

    // Focus + blur on a ColorPicker displaying EditorialLight's default accent (#EA580C)
    // must be a pure no-op (no dirty flag, no redundant IR token, no Undo entry).
    ws.commit_theme_token(ThemeTokenField::Accent, "#ea580c")
      .expect("commit preset default accent");
    assert!(ws.doc.theme.tokens.accent.is_none());
    assert!(!ws.dirty);
    assert_eq!(ws.history.undo_len(), 0);

    // Live drag across multiple colors + single commit produces 1 Undo snapshot.
    for hex in ["#1d4ed8", "#7c3aed", "#dc2626"] {
      ws.preview_theme_token(ThemeTokenField::Accent, hex)
        .expect("preview accent");
    }
    assert_eq!(ws.history.undo_len(), 0);
    assert!(ws.can_undo());
    assert!(ws.rendered.svg.contains("#DC2626"));

    assert!(
      ws.commit_theme_token(ThemeTokenField::Accent, "bad-hex")
        .is_err()
    );
    ws.commit_theme_token(ThemeTokenField::Accent, "#dc2626")
      .expect("commit accent");
    assert_eq!(ws.history.undo_len(), 1);
    assert_eq!(ws.doc.theme.tokens.accent.as_deref(), Some("#DC2626"));

    // Clearing to empty or setting back to preset default clears the token override.
    ws.commit_theme_token(ThemeTokenField::Accent, "")
      .expect("clear accent token");
    assert!(ws.doc.theme.tokens.accent.is_none());
    assert_eq!(ws.history.undo_len(), 2);

    // Ink and Muted tokens also work end-to-end with 3-digit hex normalization.
    ws.commit_theme_token(ThemeTokenField::Ink, "#123")
      .expect("commit ink token");
    assert_eq!(ws.doc.theme.tokens.ink.as_deref(), Some("#112233"));
    ws.commit_theme_token(ThemeTokenField::Muted, "#456")
      .expect("commit muted token");
    assert_eq!(ws.doc.theme.tokens.muted.as_deref(), Some("#445566"));
    assert_eq!(ResolvedTheme::resolve(&ws.doc.theme).muted, "#445566");
    assert!(ws.rendered.svg.contains("#112233"));
    assert!(ws.raw_source.contains("#445566"));
  }

  #[test]
  fn new_from_template_creates_all_seven_zero_lint_kinds_with_undo() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
    ws.set_theme_preset(ThemePreset::EditorialDark)
      .expect("switch to dark preset");
    ws.set_source_format(SourceFormat::Json)
      .expect("switch to json");
    let baseline_title = ws.doc.meta.title.clone();

    for kind in DiagramKind::ALL {
      ws.new_from_template(kind)
        .unwrap_or_else(|e| panic!("new_from_template({kind:?}) failed: {e}"));
      assert_eq!(ws.doc.kind(), kind);
      assert_eq!(ws.doc.theme.preset, ThemePreset::EditorialDark);
      assert_eq!(ws.format, SourceFormat::Json);
      assert!(ws.raw_source.trim_start().starts_with('{'));
      assert_eq!(ws.rendered.report.error_count, 0);
      assert_eq!(ws.rendered.report.warning_count, 0);
      assert!(ws.active_sample.is_none());
      assert!(ws.file_path.is_none());
      assert!(ws.dirty);

      // Single Undo restores previous diagram cleanly.
      let undone = ws.undo().expect("undo new template");
      assert!(undone.is_some());
      assert_eq!(ws.doc.meta.title, baseline_title);
    }
  }

  #[test]
  fn delete_nodes_and_edges_cascade_cleanly_across_all_seven_kinds_with_undo() {
    let cases: &[(BuiltInSample, &str, &str)] = &[
      (BuiltInSample::Arch, "cli_mcp", "e1"),
      (BuiltInSample::Mindmap, "b_ir", "ai_lint->c_route"),
      (BuiltInSample::Sequence, "studio", "user->agent"),
      (BuiltInSample::Flowchart, "risk", "start->auth"),
      (BuiltInSample::Class, "order_item", "order->order_item"),
      (BuiltInSample::Er, "payments", "invoices->payments"),
      (BuiltInSample::State, "authorizing", "created->authorizing"),
    ];

    for &(sample, node_id, edge_key) in cases {
      let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
      // Attach overrides to both node and edge to verify cascade override cleanup (0 orphan warnings).
      ws.set_node_tone(node_id, Some(Tone::Blue))
        .expect("set node tone");
      let edge_sel = EntitySelection {
        id: edge_key.to_owned(),
        kind: EntityKind::Edge,
      };
      assert!(
        ws.can_delete_entity(&edge_sel),
        "expected edge {edge_key} in {sample:?} to be deletable"
      );
      let orig_edges = ws.rendered.report.metrics.edge_count;
      let out = ws.delete_entity(&edge_sel).expect("delete edge");
      assert_eq!(out.kind, EntityKind::Edge);
      assert_eq!(out.removed_edges, 1);
      assert!(ws.selected.is_none());
      assert_eq!(ws.rendered.report.error_count, 0);
      assert!(ws.rendered.report.metrics.edge_count < orig_edges);
      ws.undo().expect("undo edge delete");
      assert_eq!(ws.rendered.report.metrics.edge_count, orig_edges);

      let node_sel = EntitySelection {
        id: node_id.to_owned(),
        kind: EntityKind::Node,
      };
      assert!(
        ws.can_delete_entity(&node_sel),
        "expected {node_id} in {sample:?} to be deletable"
      );
      let orig_nodes = ws.rendered.report.metrics.node_count;
      let outcome = ws.delete_entity(&node_sel).expect("delete node");
      assert_eq!(outcome.kind, EntityKind::Node);
      assert!(ws.selected.is_none());
      assert!(!ws.doc.overrides.nodes.contains_key(node_id));
      assert_eq!(ws.rendered.report.error_count, 0);
      assert!(
        !ws
          .rendered
          .report
          .diagnostics
          .iter()
          .any(|d| d.code == DiagnosticCode::OrphanOverride),
        "cascade delete must leave zero orphan override warnings ({sample:?})"
      );
      assert!(ws.rendered.report.metrics.node_count < orig_nodes);

      // Single Undo restores node, incident edges, and overrides cleanly.
      ws.undo().expect("undo node delete");
      assert_eq!(ws.rendered.report.metrics.node_count, orig_nodes);
      assert!(ws.doc.overrides.nodes.contains_key(node_id));
    }

    // Reverse verification: mindmap root cannot be deleted.
    let mut mm = StudioWorkspace::from_sample(BuiltInSample::Mindmap).expect("load mindmap");
    let root_sel = EntitySelection {
      id: "root".to_owned(),
      kind: EntityKind::Node,
    };
    assert!(!mm.can_delete_entity(&root_sel));
    assert!(mm.delete_entity(&root_sel).is_err());

    // Reverse verification: deleting the last node in a 1-node flowchart is rejected cleanly.
    let single_flow = r#"version: "0.1"
meta:
  slug: "single"
  title: "Single Node"
diagram:
  kind: "flowchart"
  nodes:
    - { id: "only", label: "Only Node" }
"#;
    let mut single_ws = StudioWorkspace::from_source_str(single_flow, None).expect("single flow");
    let only_sel = EntitySelection {
      id: "only".to_owned(),
      kind: EntityKind::Node,
    };
    assert!(!single_ws.can_delete_entity(&only_sel));
    assert!(single_ws.delete_entity(&only_sel).is_err());
  }

  #[test]
  fn add_node_connect_edge_and_duplicate_work_across_all_seven_kinds_with_zero_lint_errors() {
    for sample in BuiltInSample::ALL {
      let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
      let orig_semantic = ws.connectable_node_options().len();
      let orig_scene_nodes = ws.rendered.report.metrics.node_count;

      // 1. Add a new semantic node.
      let added_id = ws
        .add_node()
        .unwrap_or_else(|e| panic!("add_node failed for {sample:?}: {e}"));
      assert_eq!(ws.connectable_node_options().len(), orig_semantic + 1);
      assert!(ws.rendered.report.metrics.node_count > orig_scene_nodes);
      assert_eq!(
        ws.selected,
        Some(EntitySelection {
          id: added_id.clone(),
          kind: EntityKind::Node
        })
      );
      assert_eq!(
        ws.rendered.report.error_count, 0,
        "add_node must keep 0 lint errors for {sample:?}: {:?}",
        ws.rendered.report.diagnostics
      );

      // 2. Duplicate the newly added node (`⌘D`).
      let dup_id = ws
        .duplicate_selected_node()
        .unwrap_or_else(|e| panic!("duplicate failed for {sample:?}: {e}"));
      assert_ne!(dup_id, added_id);
      assert_eq!(ws.connectable_node_options().len(), orig_semantic + 2);
      assert_eq!(
        ws.rendered.report.error_count, 0,
        "duplicate_selected_node must keep 0 lint errors for {sample:?}: {:?}",
        ws.rendered.report.diagnostics
      );

      // 3. Connect added_id -> dup_id with a semantic edge.
      let edge_id = ws
        .add_edge(
          &added_id,
          &dup_id,
          Some("sync".to_owned()),
          EdgeKind::Normal,
        )
        .unwrap_or_else(|e| panic!("add_edge failed for {sample:?}: {e}"));
      assert_eq!(
        ws.selected,
        Some(EntitySelection {
          id: edge_id,
          kind: EntityKind::Edge
        })
      );
      assert_eq!(
        ws.rendered.report.error_count, 0,
        "add_edge must keep 0 lint errors for {sample:?}: {:?}",
        ws.rendered.report.diagnostics
      );

      // 4. Three single-step Undos cleanly restore original node counts.
      ws.undo().expect("undo connect");
      ws.undo().expect("undo duplicate");
      ws.undo().expect("undo add");
      assert_eq!(ws.connectable_node_options().len(), orig_semantic);
      assert_eq!(ws.rendered.report.metrics.node_count, orig_scene_nodes);
    }

    // Reverse verification: self-loop rejected on arch/mindmap/er, allowed on flowchart/sequence/state.
    let mut arch = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("arch");
    let first_arch = arch.connectable_node_options()[0].0.clone();
    assert!(
      arch
        .add_edge(&first_arch, &first_arch, None, EdgeKind::Normal)
        .is_err()
    );

    let mut flow = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("flow");
    let first_flow = flow.connectable_node_options()[0].0.clone();
    assert!(
      flow
        .add_edge(
          &first_flow,
          &first_flow,
          Some("retry".into()),
          EdgeKind::Dashed
        )
        .is_ok()
    );

    // Reverse verification: duplicating mindmap root is cleanly rejected.
    let mut mm = StudioWorkspace::from_sample(BuiltInSample::Mindmap).expect("mm");
    mm.selected = Some(EntitySelection {
      id: "root".to_owned(),
      kind: EntityKind::Node,
    });
    assert!(mm.duplicate_selected_node().is_err());
  }

  #[test]
  fn multi_select_batch_move_tone_align_distribute_and_delete_are_single_atomic_undo() {
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("flowchart");
    let all_ids: Vec<String> = ws
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();
    assert!(all_ids.len() >= 4);
    let pick3 = vec![all_ids[0].clone(), all_ids[1].clone(), all_ids[2].clone()];

    // 1. Shift+Click toggle and marquee multi-select.
    ws.set_single_selection(Some(EntitySelection {
      id: pick3[0].clone(),
      kind: EntityKind::Node,
    }));
    ws.toggle_node_in_selection(&pick3[1]);
    assert_eq!(
      ws.multi_selected_nodes,
      vec![pick3[0].clone(), pick3[1].clone()]
    );
    ws.toggle_node_in_selection(&pick3[0]);
    assert_eq!(ws.multi_selected_nodes, vec![pick3[1].clone()]);
    ws.set_multi_node_selection(pick3.clone());
    assert_eq!(ws.multi_selected_nodes, pick3);

    // 2. Batch move -> single Undo snapshot.
    let before_move = ws.doc.clone();
    assert!(
      ws.commit_nodes_move(&pick3, 24.0, -16.0)
        .expect("batch move")
    );
    for id in &pick3 {
      let ov = ws.doc.overrides.nodes.get(id).expect("override created");
      assert_eq!(ov.dx, 24.0);
      assert_eq!(ov.dy, -16.0);
    }
    ws.undo().expect("undo batch move");
    assert_eq!(ws.doc, before_move);

    // 3. Batch tone -> single Undo snapshot.
    assert!(
      ws.set_multi_node_tone(&pick3, Some(Tone::Purple))
        .expect("batch tone")
    );
    for id in &pick3 {
      assert_eq!(
        ws.doc.overrides.nodes.get(id).and_then(|o| o.tone),
        Some(Tone::Purple)
      );
    }
    ws.undo().expect("undo batch tone");
    assert_eq!(ws.doc, before_move);

    // 4. Stagger nodes artificially, then test Align Top & Distribute Horizontally with exact math.
    ws.commit_node_drag(&pick3[1], 120.0, 40.0)
      .expect("stagger 1");
    ws.commit_node_drag(&pick3[2], 320.0, -20.0)
      .expect("stagger 2");
    ws.set_multi_node_selection(pick3.clone());

    let _ = ws
      .align_selected_nodes(NodeAlignKind::Top)
      .expect("align top");
    let ys: Vec<f64> = pick3
      .iter()
      .map(|id| ws.entity_bounds(id).expect("rect").y)
      .collect();
    assert!(
      (ys[0] - ys[1]).abs() <= 1.5 && (ys[1] - ys[2]).abs() <= 1.5,
      "Align Top must line up top edges, got {ys:?}"
    );

    ws.commit_node_drag(&pick3[1], -80.0, 0.0)
      .expect("offset middle");
    ws.set_multi_node_selection(pick3.clone());
    let _ = ws
      .distribute_selected_nodes(NodeDistributeAxis::Horizontal)
      .expect("distribute H");
    let mut rects: Vec<Rect> = pick3
      .iter()
      .map(|id| ws.entity_bounds(id).expect("rect"))
      .collect();
    rects.sort_by(|a, b| a.x.total_cmp(&b.x));
    let gap1 = rects[1].x - rects[0].right();
    let gap2 = rects[2].x - rects[1].right();
    assert!(
      (gap1 - gap2).abs() <= 2.0,
      "Distribute Horizontally must equalize gaps: gap1={gap1}, gap2={gap2}"
    );

    // 5. Batch delete -> single atomic Undo restores all deleted nodes cleanly.
    let before_del_nodes = ws.connectable_node_options().len();
    let del_two = vec![pick3[1].clone(), pick3[2].clone()];
    let removed = ws.delete_multi_nodes(&del_two).expect("batch delete");
    assert_eq!(removed, 2);
    assert_eq!(ws.connectable_node_options().len(), before_del_nodes - 2);
    ws.undo().expect("single undo batch delete");
    assert_eq!(ws.connectable_node_options().len(), before_del_nodes);

    // 6. Select all (`⌘A`).
    let total = ws.select_all_nodes();
    assert_eq!(total, before_del_nodes);
    assert_eq!(ws.multi_selected_nodes.len(), before_del_nodes);
  }

  #[test]
  fn spatial_freeze_on_edge_delete_and_auto_layout_across_all_seven_kinds() {
    let cases: &[(BuiltInSample, &str, &str)] = &[
      (BuiltInSample::Arch, "ai_skill", "e1"),
      (BuiltInSample::Mindmap, "b_ir", "ai_lint->c_route"),
      (BuiltInSample::Sequence, "agent", "user->agent"),
      (BuiltInSample::Flowchart, "risk", "start->auth"),
      (BuiltInSample::Class, "order", "order->order_item"),
      (BuiltInSample::Er, "invoices", "invoices->payments"),
      (BuiltInSample::State, "authorizing", "created->authorizing"),
    ];

    for &(sample, toned_node, edge_key) in cases {
      let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
      ws.set_node_tone(toned_node, Some(Tone::Teal))
        .expect("set tone");
      assert!(!ws.has_positional_overrides());

      let valid_ids: HashSet<String> = ws
        .connectable_node_options()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
      let before_rects: HashMap<String, Rect> = ws
        .rendered
        .scene
        .nodes
        .iter()
        .filter(|n| !n.is_container && valid_ids.contains(&n.id))
        .map(|n| (n.id.clone(), n.rect))
        .collect();

      let edge_sel = EntitySelection {
        id: edge_key.to_owned(),
        kind: EntityKind::Edge,
      };
      ws.delete_entity(&edge_sel).expect("delete edge");
      assert!(ws.has_positional_overrides());

      // Every semantic node must remain at exact 0.0px delta after edge deletion!
      for (nid, orig_r) in &before_rects {
        let after_r = ws.entity_bounds(nid).expect("node rect after delete");
        let dx = (after_r.x - orig_r.x).abs();
        let dy = (after_r.y - orig_r.y).abs();
        assert!(
          dx < 0.05 && dy < 0.05,
          "{sample:?}: node '{nid}' jumped by ({dx:.2}, {dy:.2}) after deleting edge {edge_key}"
        );
      }

      // Dragging a pinned node updates `x`/`y` directly and keeps `dx == 0, dy == 0`.
      ws.commit_node_drag(toned_node, 24.0, -16.0)
        .expect("drag pinned node");
      let pinned_ov = ws
        .doc
        .overrides
        .nodes
        .get(toned_node)
        .expect("pinned override");
      assert!(pinned_ov.x.is_some());
      assert_eq!(pinned_ov.dx, 0.0);
      assert_eq!(pinned_ov.dy, 0.0);

      // Auto-Layout clears positional pins while preserving semantic tone override.
      assert!(ws.auto_layout().expect("auto_layout"));
      assert!(!ws.has_positional_overrides());
      let after_auto_ov = ws
        .doc
        .overrides
        .nodes
        .get(toned_node)
        .expect("tone preserved");
      assert_eq!(after_auto_ov.tone, Some(Tone::Teal));
      assert!(after_auto_ov.x.is_none() && after_auto_ov.y.is_none());

      // Single Undo restores pinned state cleanly.
      ws.undo().expect("undo auto_layout");
      assert!(ws.has_positional_overrides());
    }
  }

  #[test]
  fn authoring_ops_add_at_connected_insert_reconnect_reverse_disconnect_across_all_seven_kinds() {
    let cases: &[(BuiltInSample, &str, &str, &str)] = &[
      (BuiltInSample::Arch, "ai_skill", "e1", "svg_gen"),
      (BuiltInSample::Mindmap, "b_ir", "ai_lint->c_route", "b_core"),
      (BuiltInSample::Sequence, "agent", "user->agent", "studio"),
      (BuiltInSample::Flowchart, "auth", "start->auth", "end"),
      (
        BuiltInSample::Class,
        "order",
        "order->order_item",
        "payment_gateway",
      ),
      (
        BuiltInSample::Er,
        "invoices",
        "invoices->payments",
        "organizations",
      ),
      (
        BuiltInSample::State,
        "authorizing",
        "created->authorizing",
        "paid",
      ),
    ];

    for &(sample, src_node, edge_key, alt_node) in cases {
      let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
      let orig_nodes = ws.connectable_node_options().len();

      // 1. add_node_at places node at clicked coordinates with 0px drift on existing nodes.
      let before_src = ws.entity_bounds(src_node).expect("src rect");
      let placed_id = ws
        .add_node_at(520.0, 320.0, Some(FlowShape::Decision))
        .unwrap_or_else(|e| panic!("{sample:?}: add_node_at failed: {e}"));
      assert_eq!(ws.connectable_node_options().len(), orig_nodes + 1);
      let after_src = ws.entity_bounds(src_node).expect("src rect after add_at");
      assert!(
        (after_src.x - before_src.x - ws.rendered.scene.origin_shift_x).abs() < 0.05
          && (after_src.y - before_src.y - ws.rendered.scene.origin_shift_y).abs() < 0.05,
        "{sample:?}: existing node drifted during add_node_at"
      );
      assert_eq!(
        ws.selected.as_ref().map(|s| s.id.as_str()),
        Some(placed_id.as_str())
      );
      ws.undo().expect("undo add_node_at");
      assert_eq!(ws.connectable_node_options().len(), orig_nodes);

      // 2. add_connected_node creates node + edge in ONE atomic Undo step.
      let orig_edges = ws.rendered.report.metrics.edge_count;
      let (conn_node, _conn_edge) = ws
        .add_connected_node(src_node, Some((560.0, 340.0)), Some(Side::Right))
        .unwrap_or_else(|e| panic!("{sample:?}: add_connected_node failed: {e}"));
      assert_eq!(ws.connectable_node_options().len(), orig_nodes + 1);
      assert!(ws.rendered.report.metrics.edge_count > orig_edges);
      assert_eq!(
        ws.selected.as_ref().map(|s| s.id.as_str()),
        Some(conn_node.as_str())
      );
      ws.undo().expect("single undo add_connected_node");
      assert_eq!(ws.connectable_node_options().len(), orig_nodes);
      assert_eq!(ws.rendered.report.metrics.edge_count, orig_edges);

      // 3. insert_node_on_edge splits A -> B into A -> mid -> B in ONE Undo step & preserves color.
      ws.set_edge_tone(edge_key, Some(Tone::Purple))
        .expect("color edge");
      let mid_id = ws
        .insert_node_on_edge(edge_key, None)
        .unwrap_or_else(|e| panic!("{sample:?}: insert_node_on_edge failed: {e}"));
      assert_eq!(ws.connectable_node_options().len(), orig_nodes + 1);
      assert_eq!(
        ws.selected.as_ref().map(|s| s.id.as_str()),
        Some(mid_id.as_str())
      );
      ws.undo().expect("single undo insert_node_on_edge");
      assert_eq!(ws.connectable_node_options().len(), orig_nodes);

      // 4. reverse_edge flips direction with 0px node drift & migrates edge override cleanly.
      let before_rev = ws.entity_bounds(src_node).expect("src before rev");
      let rev_key = ws
        .reverse_edge(edge_key)
        .unwrap_or_else(|e| panic!("{sample:?}: reverse_edge failed: {e}"));
      assert_eq!(
        ws.doc.overrides.edges.get(&rev_key).and_then(|o| o.tone),
        Some(Tone::Purple),
        "{sample:?}: reverse_edge must migrate edge tone override"
      );
      let after_rev = ws.entity_bounds(src_node).expect("src after rev");
      assert!(
        (after_rev.x - before_rev.x).abs() < 0.05 && (after_rev.y - before_rev.y).abs() < 0.05,
        "{sample:?}: node drifted during reverse_edge"
      );

      // 5. reconnect_edge rewires endpoint to `alt_node` with 0px drift & preserves tone.
      let reconn_key = ws
        .reconnect_edge(&rev_key, EdgeEnd::To, alt_node)
        .unwrap_or_else(|e| panic!("{sample:?}: reconnect_edge failed: {e}"));
      assert_eq!(
        ws.doc.overrides.edges.get(&reconn_key).and_then(|o| o.tone),
        Some(Tone::Purple),
        "{sample:?}: reconnect_edge must migrate edge tone override"
      );
      ws.undo().expect("undo reconnect_edge");
      ws.undo().expect("undo reverse_edge");

      // 6. incident_edges + disconnect_node_edges removes all incident edges atomically.
      let disc_node = if sample == BuiltInSample::Mindmap {
        "ai_lint"
      } else {
        alt_node
      };
      let inc = ws.incident_edges(disc_node);
      assert!(
        !inc.is_empty(),
        "{sample:?}: expected incident edges on {disc_node}"
      );
      let disconnected = ws
        .disconnect_node_edges(disc_node)
        .unwrap_or_else(|e| panic!("{sample:?}: disconnect_node_edges failed: {e}"));
      assert_eq!(disconnected, inc.len());
      assert!(ws.incident_edges(disc_node).is_empty());
      ws.undo().expect("undo disconnect_node_edges");
      assert_eq!(ws.incident_edges(disc_node).len(), inc.len());
    }
  }

  #[test]
  fn stage9_edge_and_node_semantics_members_columns_and_layout_direction_across_all_seven_kinds() {
    // 1. UML Class: switch all 7 relation kinds, edit multiplicity with 0px node drift,
    //    change stereotype, CRUD attributes & methods, and switch diagram direction.
    let mut class_ws = StudioWorkspace::from_sample(BuiltInSample::Class).expect("load class");
    let cls_edge = class_ws.rendered.scene.edges[0].key.clone();
    let cls_node = class_ws.connectable_node_options()[0].0.clone();
    let before_cls_box = class_ws.entity_bounds(&cls_node).expect("cls box");
    for kind in ClassRelationKind::ALL {
      class_ws
        .set_class_relation_kind(&cls_edge, kind)
        .expect("set class rel kind");
      assert_eq!(
        class_ws.edge_semantics(&cls_edge),
        Some(EdgeSemantics::Class {
          kind,
          from_cardinality: match class_ws.edge_semantics(&cls_edge) {
            Some(EdgeSemantics::Class {
              from_cardinality, ..
            }) => from_cardinality,
            _ => None,
          },
          to_cardinality: match class_ws.edge_semantics(&cls_edge) {
            Some(EdgeSemantics::Class { to_cardinality, .. }) => to_cardinality,
            _ => None,
          },
        })
      );
      let after_box = class_ws.entity_bounds(&cls_node).expect("cls box after");
      assert!(
        (after_box.x - before_cls_box.x).abs() < 0.05
          && (after_box.y - before_cls_box.y).abs() < 0.05,
        "class box moved when switching relation kind to {kind:?}"
      );
    }
    class_ws
      .set_class_relation_cardinalities(&cls_edge, Some("1"), Some("0..*"))
      .expect("set multiplicity");
    let after_card_box = class_ws.entity_bounds(&cls_node).expect("cls box card");
    assert!(
      (after_card_box.x - before_cls_box.x).abs() < 0.05
        && (after_card_box.y - before_cls_box.y).abs() < 0.05
    );
    class_ws
      .set_class_stereotype(&cls_node, ClassStereotype::Interface)
      .expect("set stereotype");
    class_ws
      .add_class_member(
        &cls_node,
        ClassMemberSlot::Attribute,
        ClassMember {
          visibility: Visibility::Private,
          name: "trace_id: Uuid".to_owned(),
          is_static: false,
        },
      )
      .expect("add attr");
    let attr_idx = match class_ws.node_semantics(&cls_node) {
      Some(NodeSemantics::Class { attributes, .. }) => attributes.len() - 1,
      other => panic!("expected class node semantics, got {other:?}"),
    };
    class_ws
      .update_class_member(
        &cls_node,
        ClassMemberSlot::Attribute,
        attr_idx,
        ClassMember {
          visibility: Visibility::Protected,
          name: "trace_id: String".to_owned(),
          is_static: true,
        },
      )
      .expect("update attr");
    class_ws
      .remove_class_member(&cls_node, ClassMemberSlot::Attribute, attr_idx)
      .expect("remove attr");
    class_ws
      .add_class_member(
        &cls_node,
        ClassMemberSlot::Method,
        ClassMember {
          visibility: Visibility::Public,
          name: "validate() bool".to_owned(),
          is_static: false,
        },
      )
      .expect("add method");
    assert!(class_ws.rendered.svg.contains("validate() bool"));
    class_ws
      .set_diagram_direction(FlowDirection::Lr)
      .expect("switch class direction to LR");
    assert_eq!(
      class_ws.diagram_layout_config(),
      DiagramLayoutConfig::Direction(FlowDirection::Lr)
    );
    assert!(!class_ws.has_positional_overrides());
    class_ws.undo().expect("undo class direction");
    assert_eq!(
      class_ws.diagram_layout_config(),
      DiagramLayoutConfig::Direction(FlowDirection::Tb)
    );

    // 2. ER Schema: switch Crow's-Foot cardinalities & identifying toggle with 0px drift,
    //    Quick Connect styled ER relation, and CRUD table columns.
    let mut er_ws = StudioWorkspace::from_sample(BuiltInSample::Er).expect("load er");
    let er_edge = er_ws.rendered.scene.edges[0].key.clone();
    let er_nodes = er_ws.connectable_node_options();
    let er_node = er_nodes[0].0.clone();
    let er_node2 = er_nodes[1].0.clone();
    let before_er_box = er_ws.entity_bounds(&er_node).expect("er box");
    er_ws
      .set_er_relation_cardinalities(&er_edge, Cardinality::ZeroOrOne, Cardinality::OneOrMore)
      .expect("set er cards");
    er_ws
      .set_er_relation_identifying(&er_edge, false)
      .expect("set er non-identifying");
    assert_eq!(
      er_ws.edge_semantics(&er_edge),
      Some(EdgeSemantics::Er {
        from_card: Cardinality::ZeroOrOne,
        to_card: Cardinality::OneOrMore,
        identifying: false,
      })
    );
    let after_er_box = er_ws.entity_bounds(&er_node).expect("er box after");
    assert!(
      (after_er_box.x - before_er_box.x).abs() < 0.05
        && (after_er_box.y - before_er_box.y).abs() < 0.05
    );
    let styled_er = er_ws
      .add_edge_styled(
        &er_node,
        &er_node2,
        Some("audits".to_owned()),
        NewEdgeStyle::Er {
          from_card: Cardinality::One,
          to_card: Cardinality::One,
          identifying: false,
        },
        None,
        None,
      )
      .expect("styled er connect");
    assert_eq!(
      er_ws.edge_semantics(&styled_er),
      Some(EdgeSemantics::Er {
        from_card: Cardinality::One,
        to_card: Cardinality::One,
        identifying: false,
      })
    );
    er_ws
      .add_er_column(
        &er_node,
        ErColumn {
          name: "external_ref".to_owned(),
          data_type: "varchar(64)".to_owned(),
          key: Some(ErKeyKind::Uk),
          nullable: true,
          note: None,
        },
      )
      .expect("add er col");
    let col_idx = match er_ws.node_semantics(&er_node) {
      Some(NodeSemantics::Er { columns }) => columns.len() - 1,
      other => panic!("expected er semantics, got {other:?}"),
    };
    er_ws
      .update_er_column(
        &er_node,
        col_idx,
        ErColumn {
          name: "external_id".to_owned(),
          data_type: "uuid".to_owned(),
          key: Some(ErKeyKind::Fk),
          nullable: false,
          note: None,
        },
      )
      .expect("update er col");
    assert!(er_ws.rendered.svg.contains("external_id"));
    er_ws
      .remove_er_column(&er_node, col_idx)
      .expect("remove er col");
    er_ws.undo().expect("undo remove er col");
    assert!(er_ws.rendered.svg.contains("external_id"));

    // 3. UML Sequence: switch message kinds, activation flags, participant kind, autonumber.
    let mut seq_ws = StudioWorkspace::from_sample(BuiltInSample::Sequence).expect("load seq");
    let seq_msg = seq_ws.rendered.scene.labels[0].target_id.clone();
    let seq_p = seq_ws.connectable_node_options()[0].0.clone();
    seq_ws
      .set_seq_message_kind(&seq_msg, MessageKind::Async)
      .expect("set async");
    seq_ws
      .set_seq_message_activation(&seq_msg, true, false)
      .expect("set activate");
    assert_eq!(
      seq_ws.edge_semantics(&seq_msg),
      Some(EdgeSemantics::Sequence {
        kind: MessageKind::Async,
        activate: true,
        deactivate: false,
      })
    );
    seq_ws
      .set_participant_kind(&seq_p, ParticipantKind::Database)
      .expect("set participant db");
    assert_eq!(
      seq_ws.node_semantics(&seq_p),
      Some(NodeSemantics::Sequence {
        kind: ParticipantKind::Database,
      })
    );
    let orig_auto = match seq_ws.diagram_layout_config() {
      DiagramLayoutConfig::SequenceAutonumber(v) => v,
      other => panic!("expected sequence autonumber, got {other:?}"),
    };
    seq_ws
      .set_sequence_autonumber(!orig_auto)
      .expect("toggle autonumber");
    assert_eq!(
      seq_ws.diagram_layout_config(),
      DiagramLayoutConfig::SequenceAutonumber(!orig_auto)
    );

    // 4. Flowchart: edge kind + bidirectional + node shape + direction.
    let mut flow_ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("load flow");
    let fl_edge = flow_ws.rendered.scene.edges[0].key.clone();
    let fl_node = flow_ws.connectable_node_options()[1].0.clone();
    flow_ws
      .set_edge_kind(&fl_edge, EdgeKind::Main)
      .expect("flow edge main");
    flow_ws
      .set_edge_bidirectional(&fl_edge, true)
      .expect("flow edge bidir");
    assert_eq!(
      flow_ws.edge_semantics(&fl_edge),
      Some(EdgeSemantics::Flowchart {
        kind: EdgeKind::Main,
        bidirectional: true,
      })
    );
    flow_ws
      .set_flow_node_shape(&fl_node, FlowShape::Database)
      .expect("flow shape db");
    assert_eq!(
      flow_ws.node_semantics(&fl_node),
      Some(NodeSemantics::Flowchart {
        shape: FlowShape::Database,
      })
    );
    flow_ws
      .set_diagram_direction(FlowDirection::Lr)
      .expect("flow LR");

    // 5. Architecture: edge kind + bidirectional + step badge + node style.
    let mut arch_ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
    let ar_edge = arch_ws.rendered.scene.edges[0].key.clone();
    let ar_node = arch_ws.connectable_node_options()[0].0.clone();
    arch_ws
      .set_edge_kind(&ar_edge, EdgeKind::Error)
      .expect("arch edge error");
    arch_ws
      .set_edge_bidirectional(&ar_edge, true)
      .expect("arch edge bidir");
    arch_ws
      .set_arch_edge_step(&ar_edge, Some(7))
      .expect("arch step 7");
    assert!(arch_ws.set_arch_edge_step(&ar_edge, Some(25)).is_err());
    assert_eq!(
      arch_ws.edge_semantics(&ar_edge),
      Some(EdgeSemantics::Arch {
        kind: EdgeKind::Error,
        bidirectional: true,
        step: Some(7),
      })
    );
    arch_ws
      .set_arch_node_style(&ar_node, ArchShape::Database, true, true)
      .expect("arch node style");
    assert_eq!(
      arch_ws.node_semantics(&ar_node),
      Some(NodeSemantics::Arch {
        shape: ArchShape::Database,
        featured: true,
        dashed: true,
      })
    );

    // 6. State Machine: transition kind + action + state kind & entry/exit actions.
    let mut state_ws = StudioWorkspace::from_sample(BuiltInSample::State).expect("load state");
    let st_edge = state_ws.rendered.scene.edges[0].key.clone();
    let st_node = state_ws.connectable_node_options()[1].0.clone();
    state_ws
      .set_edge_kind(&st_edge, EdgeKind::Dashed)
      .expect("state edge dashed");
    state_ws
      .set_state_transition_action(&st_edge, Some("emitAudit()"))
      .expect("state action");
    assert_eq!(
      state_ws.edge_semantics(&st_edge),
      Some(EdgeSemantics::State {
        kind: EdgeKind::Dashed,
        action: Some("emitAudit()".to_owned()),
      })
    );
    assert!(state_ws.rendered.svg.contains("/ emitAudit()"));
    state_ws
      .set_state_node_semantics(
        &st_node,
        StateKind::Normal,
        Some("startTimer()"),
        Some("stopTimer()"),
      )
      .expect("state entry/exit");
    assert!(state_ws.rendered.svg.contains("entry / startTimer()"));
    assert!(state_ws.rendered.svg.contains("exit / stopTimer()"));

    // 7. Mindmap: relation kind + top-level side/badge + mindmap layout.
    let mut mm_ws = StudioWorkspace::from_sample(BuiltInSample::Mindmap).expect("load mindmap");
    let mm_rel = match &mm_ws.doc.diagram {
      Diagram::Mindmap(mm) => deterministic_edge_key(
        mm.relations[0].id.as_deref(),
        &mm.relations[0].from,
        &mm.relations[0].to,
        0,
      ),
      _ => unreachable!("mindmap fixture"),
    };
    let top_branch = match &mm_ws.doc.diagram {
      Diagram::Mindmap(mm) => mm.root.children[0].id.clone(),
      _ => unreachable!("mindmap fixture"),
    };
    mm_ws
      .set_edge_kind(&mm_rel, EdgeKind::Main)
      .expect("mindmap rel main");
    assert_eq!(
      mm_ws.edge_semantics(&mm_rel),
      Some(EdgeSemantics::Mindmap {
        kind: EdgeKind::Main,
      })
    );
    mm_ws
      .set_mindmap_node_meta(&top_branch, Some(MindmapSide::Left), Some("P0"))
      .expect("mindmap meta");
    assert_eq!(
      mm_ws.node_semantics(&top_branch),
      Some(NodeSemantics::Mindmap {
        is_top_level: true,
        side: Some(MindmapSide::Left),
        badge: Some("P0".to_owned()),
      })
    );
    mm_ws
      .set_mindmap_layout(MindmapLayout::Right)
      .expect("mindmap right layout");
    assert_eq!(
      mm_ws.diagram_layout_config(),
      DiagramLayoutConfig::MindmapLayout(MindmapLayout::Right)
    );
  }

  #[test]
  fn stage9_7_visual_connector_style_canonicalization_wysiwyg_swap_and_undo_across_all_seven_kinds()
  {
    // 1. UML Class: canonical forward writes semantic kind (no override),
    //    reversed start hollow triangle keeps From/To intact via WYSIWYG override,
    //    swap_edge_markers flips back to clean semantic Inheritance, and Undo restores cleanly.
    let mut cls_ws = StudioWorkspace::from_sample(BuiltInSample::Class).expect("load class");
    let cls_edge = cls_ws.rendered.scene.edges[0].key.clone();
    let orig_vis = cls_ws.edge_visual_style(&cls_edge).expect("initial visual");
    assert!(!orig_vis.from_label.is_empty());
    assert!(!orig_vis.to_label.is_empty());

    // Canonical Inheritance (Solid + None + HollowTriangle) -> clean semantic IR, zero override.
    assert!(
      cls_ws
        .set_edge_visual_style(
          &cls_edge,
          EdgeLineStyle::Solid,
          EdgeMarker::None,
          EdgeMarker::HollowTriangle,
        )
        .expect("set inheritance visually")
    );
    // Setting the exact same tuple again is a no-op (`Ok(false)`).
    assert!(
      !cls_ws
        .set_edge_visual_style(
          &cls_edge,
          EdgeLineStyle::Solid,
          EdgeMarker::None,
          EdgeMarker::HollowTriangle,
        )
        .expect("noop inheritance")
    );
    assert!(
      !cls_ws
        .edge_visual_style(&cls_edge)
        .expect("vis")
        .has_visual_override
    );
    assert!(matches!(
      cls_ws.edge_semantics(&cls_edge),
      Some(EdgeSemantics::Class {
        kind: ClassRelationKind::Inheritance,
        ..
      })
    ));

    // Reversed start marker (HollowTriangle on Start, None on End) keeps from/to unchanged!
    assert!(
      cls_ws
        .set_edge_start_marker(&cls_edge, EdgeMarker::HollowTriangle)
        .expect("set start hollow")
    );
    assert!(
      cls_ws
        .set_edge_end_marker(&cls_edge, EdgeMarker::None)
        .expect("clear end")
    );
    let rev_vis = cls_ws.edge_visual_style(&cls_edge).expect("reversed vis");
    assert_eq!(rev_vis.from_id, orig_vis.from_id);
    assert_eq!(rev_vis.to_id, orig_vis.to_id);
    assert_eq!(rev_vis.start_marker, EdgeMarker::HollowTriangle);
    assert_eq!(rev_vis.end_marker, EdgeMarker::None);
    assert!(rev_vis.has_visual_override);
    assert!(rev_vis.semantic_badge.contains("Reversed"));

    // Swap markers flips back to canonical Inheritance and cleans up override!
    assert!(cls_ws.swap_edge_markers(&cls_edge).expect("swap markers"));
    let swapped = cls_ws.edge_visual_style(&cls_edge).expect("swapped vis");
    assert_eq!(swapped.start_marker, EdgeMarker::None);
    assert_eq!(swapped.end_marker, EdgeMarker::HollowTriangle);
    assert!(!swapped.has_visual_override);

    // Custom dotted + filled diamond on end works, then clicking semantic preset clears override!
    cls_ws
      .set_edge_visual_style(
        &cls_edge,
        EdgeLineStyle::Dotted,
        EdgeMarker::Dot,
        EdgeMarker::FilledDiamond,
      )
      .expect("custom class visual");
    assert!(
      cls_ws
        .edge_visual_style(&cls_edge)
        .expect("custom vis")
        .has_visual_override
    );
    assert!(
      cls_ws
        .set_class_relation_kind(&cls_edge, ClassRelationKind::Aggregation)
        .expect("preset clears visual override")
    );
    let aggr_vis = cls_ws.edge_visual_style(&cls_edge).expect("aggr vis");
    assert_eq!(aggr_vis.line_style, EdgeLineStyle::Solid);
    assert_eq!(aggr_vis.start_marker, EdgeMarker::HollowDiamond);
    assert_eq!(aggr_vis.end_marker, EdgeMarker::OpenArrow);
    assert!(!aggr_vis.has_visual_override);
    cls_ws.undo().expect("undo preset");
    assert_eq!(
      cls_ws
        .edge_visual_style(&cls_edge)
        .expect("after undo")
        .line_style,
      EdgeLineStyle::Dotted
    );

    // 2. ER Schema: Crow's-Foot visual updates write canonical semantic cardinality (0px drift);
    //    plain Arrow/Dotted falls back cleanly to override; preset clears override.
    let mut er_ws = StudioWorkspace::from_sample(BuiltInSample::Er).expect("load er");
    let er_edge = er_ws.rendered.scene.edges[0].key.clone();
    let before_rects: HashMap<String, Rect> = er_ws
      .rendered
      .scene
      .nodes
      .iter()
      .map(|n| (n.id.clone(), n.rect))
      .collect();
    assert!(
      er_ws
        .set_edge_visual_style(
          &er_edge,
          EdgeLineStyle::Dashed,
          EdgeMarker::ErZeroOne,
          EdgeMarker::ErOneMore,
        )
        .expect("set er crows foot visually")
    );
    let er_vis = er_ws.edge_visual_style(&er_edge).expect("er vis");
    assert!(!er_vis.has_visual_override);
    assert_eq!(
      er_ws.edge_semantics(&er_edge),
      Some(EdgeSemantics::Er {
        from_card: Cardinality::ZeroOrOne,
        to_card: Cardinality::OneOrMore,
        identifying: false,
      })
    );
    for node in &er_ws.rendered.scene.nodes {
      if let Some(prev) = before_rects.get(&node.id) {
        assert!((node.rect.x - prev.x).abs() < 0.05);
        assert!((node.rect.y - prev.y).abs() < 0.05);
      }
    }
    assert!(
      er_ws
        .set_edge_end_marker(&er_edge, EdgeMarker::Arrow)
        .expect("er custom arrow")
    );
    assert!(
      er_ws
        .edge_visual_style(&er_edge)
        .expect("er custom")
        .has_visual_override
    );
    assert!(
      er_ws
        .set_er_relation_cardinalities(&er_edge, Cardinality::One, Cardinality::ZeroOrMore)
        .expect("er preset clears marker override")
    );
    assert!(
      !er_ws
        .edge_visual_style(&er_edge)
        .expect("er preset vis")
        .has_visual_override
    );

    // 3. Sequence: visual switches map cleanly to Sync/Async/Return/Error + support custom Start/Dotted.
    let mut seq_ws = StudioWorkspace::from_sample(BuiltInSample::Sequence).expect("load seq");
    let seq_edge = match &seq_ws.doc.diagram {
      Diagram::Sequence(seq) => match seq.events.first() {
        Some(SeqEvent::Message(m)) => m
          .id
          .clone()
          .unwrap_or_else(|| format!("{}->{}", m.from, m.to)),
        _ => panic!("expected first seq message"),
      },
      _ => unreachable!(),
    };
    assert!(
      seq_ws
        .set_edge_visual_style(
          &seq_edge,
          EdgeLineStyle::Dashed,
          EdgeMarker::None,
          EdgeMarker::Cross,
        )
        .expect("seq error visually")
    );
    assert!(matches!(
      seq_ws.edge_semantics(&seq_edge),
      Some(EdgeSemantics::Sequence {
        kind: MessageKind::Error,
        ..
      })
    ));
    assert!(
      !seq_ws
        .edge_visual_style(&seq_edge)
        .expect("seq err vis")
        .has_visual_override
    );
    assert!(
      seq_ws
        .set_edge_start_marker(&seq_edge, EdgeMarker::Arrow)
        .expect("seq start arrow")
    );
    assert!(
      seq_ws
        .edge_visual_style(&seq_edge)
        .expect("seq custom")
        .has_visual_override
    );
    assert!(
      seq_ws
        .set_seq_message_kind(&seq_edge, MessageKind::Async)
        .expect("seq preset async clears override")
    );
    let seq_async = seq_ws.edge_visual_style(&seq_edge).expect("seq async vis");
    assert_eq!(seq_async.end_marker, EdgeMarker::OpenArrow);
    assert!(!seq_async.has_visual_override);

    // 4. Flowchart, Arch, State, Mindmap: canonical Thick/Dashed + custom Dotted/Cross/Reverse swap.
    for sample in [
      BuiltInSample::Flowchart,
      BuiltInSample::Arch,
      BuiltInSample::State,
      BuiltInSample::Mindmap,
    ] {
      let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
      let key = match &ws.doc.diagram {
        Diagram::Mindmap(mm) => deterministic_edge_key(
          mm.relations[0].id.as_deref(),
          &mm.relations[0].from,
          &mm.relations[0].to,
          0,
        ),
        _ => ws.rendered.scene.edges[0].key.clone(),
      };
      assert!(
        ws.set_edge_visual_style(
          &key,
          EdgeLineStyle::Dotted,
          EdgeMarker::HollowDiamond,
          EdgeMarker::Cross,
        )
        .expect("set custom generic edge visual")
      );
      let vis = ws.edge_visual_style(&key).expect("custom generic vis");
      assert_eq!(vis.line_style, EdgeLineStyle::Dotted);
      assert_eq!(vis.start_marker, EdgeMarker::HollowDiamond);
      assert_eq!(vis.end_marker, EdgeMarker::Cross);
      assert!(vis.has_visual_override);

      // Reverse edge swaps start_marker <-> end_marker cleanly!
      let new_key = ws.reverse_edge(&key).expect("reverse edge");
      let rev = ws
        .edge_visual_style(&new_key)
        .expect("reversed generic vis");
      assert_eq!(rev.start_marker, EdgeMarker::Cross);
      assert_eq!(rev.end_marker, EdgeMarker::HollowDiamond);
      assert_eq!(rev.line_style, EdgeLineStyle::Dotted);
    }
  }

  #[test]
  fn stage10_inline_edge_writeback_survives_reset_overrides_and_supports_enhance_and_arch_upgrade()
  {
    // 1. Option A inline writeback across all 7 diagram kinds:
    //    `set_edge_visual_style` writes directly into `diagram.*` inline fields,
    //    leaves `overrides.edges` clean, and survives `reset_all_overrides()`.
    for sample in BuiltInSample::ALL {
      let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
      let key = match &ws.doc.diagram {
        Diagram::Sequence(seq) => match seq.events.first() {
          Some(SeqEvent::Message(m)) => deterministic_edge_key(m.id.as_deref(), &m.from, &m.to, 0),
          _ => panic!("expected first seq message"),
        },
        Diagram::Mindmap(mm) => deterministic_edge_key(
          mm.relations[0].id.as_deref(),
          &mm.relations[0].from,
          &mm.relations[0].to,
          0,
        ),
        _ => ws.rendered.scene.edges[0].key.clone(),
      };

      // Seed a legacy visual override first to verify precedence + cleanup on edit.
      ws.doc.overrides.edges.insert(
        key.clone(),
        EdgeOverride {
          line_style: Some(EdgeLineStyle::Thick),
          ..EdgeOverride::default()
        },
      );
      assert_eq!(
        ws.edge_visual_style(&key)
          .expect("legacy ov vis")
          .line_style,
        EdgeLineStyle::Thick
      );

      assert!(
        ws.set_edge_visual_style(
          &key,
          EdgeLineStyle::Dotted,
          EdgeMarker::Dot,
          EdgeMarker::Cross,
        )
        .expect("write inline style")
      );
      assert!(
        !ws.doc.overrides.edges.contains_key(&key),
        "{sample:?}: custom visual style must write inline and clear overrides.edges"
      );
      assert!(
        ws.raw_source.contains("line_style: dotted")
          && ws.raw_source.contains("start_marker: dot")
          && ws.raw_source.contains("end_marker: cross"),
        "{sample:?}: YAML source should contain inline edge visual fields"
      );

      // Adding a positional node override then calling `reset_all_overrides()` must preserve inline edge style!
      ws.pin_all_node_positions(false);
      assert!(ws.reset_all_overrides().expect("reset overrides"));
      let after_reset = ws.edge_visual_style(&key).expect("after reset vis");
      assert_eq!(after_reset.line_style, EdgeLineStyle::Dotted);
      assert_eq!(after_reset.start_marker, EdgeMarker::Dot);
      assert_eq!(after_reset.end_marker, EdgeMarker::Cross);
    }

    // 2. Mermaid import with `enhance: true` vs `false` + single-step Undoable `convert_flowchart_to_arch`.
    let mmd = r#"
flowchart TB
  start([Start Order]) ==> auth[API Auth]
  auth -->|OK| risk{Risk Check}
  risk -->|Low| db[(Orders DB)]
  risk -.->|High| rev[/Manual Review/]
  rev --> db
  db --o done([Complete])
"#;
    let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
    ws.import_mermaid_source_with_options(mmd, true)
      .expect("import enhanced");
    assert_eq!(ws.doc.kind(), DiagramKind::Flowchart);
    if let Diagram::Flowchart(fc) = &ws.doc.diagram {
      assert_eq!(
        fc.nodes.iter().find(|n| n.id == "start").unwrap().tone,
        Some(Tone::Green)
      );
      assert_eq!(fc.edges[0].animated, Some(true));
      assert_eq!(
        fc.edges
          .iter()
          .find(|e| e.from == "db" && e.to == "done")
          .unwrap()
          .end_marker,
        Some(EdgeMarker::Dot)
      );
    } else {
      panic!("expected flowchart");
    }

    // Upgrade to Layered Architecture (`arch`), assert zero lint errors, and Undo back to exact Flowchart!
    ws.convert_flowchart_to_arch()
      .expect("convert flowchart to arch");
    assert_eq!(ws.doc.kind(), DiagramKind::Arch);
    assert!(
      ws.rendered.report.ok,
      "converted arch lint failed: {:?}",
      ws.rendered.report.diagnostics
    );
    assert!(ws.raw_source.contains("end_marker: dot"));
    assert!(ws.convert_flowchart_to_arch().is_err());

    assert!(ws.undo().expect("undo arch upgrade").is_some());
    assert_eq!(ws.doc.kind(), DiagramKind::Flowchart);
  }
}
