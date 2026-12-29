//! Unified declarative Intermediate Representation (IR v1.0, backward-compatible with v0.1).
//!
//! Supports lossless dual encoding in YAML (`.specdraw.yaml`) and JSON (`.specdraw.json`),
//! strict unknown-field rejection, JSON Schema export via `schemars`, structural
//! validation, idempotent version migration, and clean separation between semantic
//! topology (`diagram`) and interactive visual tweaks (`overrides`).

pub(crate) mod fix;
pub(crate) mod gantt_time;
pub(crate) mod migrate;
pub(crate) mod syntax;
pub(crate) mod validate;

use std::collections::{BTreeMap, HashMap, HashSet};

#[cfg(feature = "schema")]
use schemars::{Schema, schema_for};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::IR_VERSION;
use crate::diagnostics::{Diagnostic, ValidationReport};

pub use fix::{FixAction, FixResult, fix_document};
pub use gantt_time::{CivilDate, parse_duration_days};
pub use migrate::{MigrateResult, migrate_document, migrate_source};
pub use syntax::{
  extract_location_from_message, syntax_error_diagnostic, syntax_error_from_message,
  syntax_error_report, syntax_error_report_from_message,
};
pub use validate::{
  ResolvedOverrides, resolve_overrides, validate_document, validate_document_with_icons,
};

/// Errors produced while parsing, serializing, migrating, or exporting IR documents.
#[derive(Debug, Error)]
pub enum IrError {
  #[error("YAML parse error: {0}")]
  YamlParse(String),
  #[error("YAML serialize error: {0}")]
  YamlSerialize(String),
  #[error("JSON parse error: {0}")]
  JsonParse(#[from] serde_json::Error),
  #[error("Unsupported IR version '{0}'; expected '1.0' (or legacy '0.1')")]
  UnsupportedVersion(String),
}

/// Top-level declarative diagram document envelope (`ir-spec-v1.0` section 2).
///
/// # Example
///
/// ```
/// use specdraw_core::ir::{DiagramKind, Document};
/// use specdraw_core::templates::starter_yaml;
///
/// let yaml = starter_yaml(DiagramKind::Er, "billing");
/// let doc = Document::parse(&yaml).expect("parse YAML");
/// let json = doc.to_json_pretty().expect("serialize JSON");
/// assert_eq!(Document::parse(&json).expect("parse JSON"), doc);
/// assert!(doc.validate().ok);
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Document {
  /// IR schema version. Canonical value is `"1.0"` (legacy `"0.1"` is accepted throughout `1.x`).
  pub version: String,
  /// Document metadata and publication attributes.
  pub meta: Meta,
  /// Visual theme preset and whitelisted token overrides.
  #[serde(default)]
  pub theme: ThemeConfig,
  /// Canvas sizing and outer padding.
  #[serde(default)]
  pub canvas: CanvasConfig,
  /// Semantic diagram payload discriminated by `kind`.
  pub diagram: Diagram,
  /// Optional interactive adjustments separated from semantic topology.
  #[serde(default, skip_serializing_if = "Overrides::is_empty")]
  pub overrides: Overrides,
}

impl Document {
  /// Parses a document from YAML (`.specdraw.yaml` or `.specdraw`).
  pub fn from_yaml(input: &str) -> Result<Self, IrError> {
    serde_saphyr::from_str(input).map_err(|e| {
      let rendered = e.to_string();
      if let Some(loc) = e.location()
        && loc.line() > 0
        && syntax::extract_location_from_message(&rendered).0.is_none()
      {
        IrError::YamlParse(format!(
          "{rendered} at line {}, column {}",
          loc.line(),
          loc.column().max(1)
        ))
      } else {
        IrError::YamlParse(rendered)
      }
    })
  }

  /// Parses a document from JSON (`.specdraw.json`).
  pub fn from_json(input: &str) -> Result<Self, IrError> {
    Ok(serde_json::from_str(input)?)
  }

  /// Auto-detects JSON vs YAML input and parses a `Document`.
  ///
  /// Inputs whose first non-whitespace character is `{` are routed to the JSON
  /// parser for precise JSON diagnostics; all other inputs use the YAML parser.
  pub fn parse(input: &str) -> Result<Self, IrError> {
    if input.trim_start().starts_with('{') {
      Self::from_json(input)
    } else {
      Self::from_yaml(input)
    }
  }

  /// Serializes this document to canonical YAML.
  pub fn to_yaml(&self) -> Result<String, IrError> {
    serde_saphyr::to_string(self).map_err(|e| IrError::YamlSerialize(e.to_string()))
  }

  /// Serializes this document to pretty-printed JSON.
  pub fn to_json_pretty(&self) -> Result<String, IrError> {
    Ok(serde_json::to_string_pretty(self)?)
  }

  /// Serializes this document to compact single-line JSON.
  pub fn to_json_compact(&self) -> Result<String, IrError> {
    Ok(serde_json::to_string(self)?)
  }

  /// Runs full structural validation and override orphan checks.
  #[must_use]
  pub fn validate(&self) -> ValidationReport {
    validate_document(self)
  }

  /// Runs full structural validation against both built-in and custom loaded SVG icons.
  #[must_use]
  pub fn validate_with_icons(
    &self,
    custom_icons: &crate::render::icons::CustomIconRegistry,
  ) -> ValidationReport {
    validate_document_with_icons(self, custom_icons)
  }

  /// Resolves active overrides against the current diagram topology and emits
  /// `ORPHAN_OVERRIDE` warnings for stale entries without mutating the document.
  #[must_use]
  pub fn resolve_overrides(&self) -> ResolvedOverrides {
    resolve_overrides(self)
  }

  /// Merges incoming overrides into `self.overrides`, preserving unaffected
  /// existing entries and returning any resulting `ORPHAN_OVERRIDE` warnings.
  pub fn merge_overrides(&mut self, incoming: Overrides) -> Vec<Diagnostic> {
    for (node_id, ov) in incoming.nodes {
      let entry = self.overrides.nodes.entry(node_id).or_default();
      if ov.x.is_some() {
        entry.x = ov.x;
      }
      if ov.y.is_some() {
        entry.y = ov.y;
      }
      entry.dx += ov.dx;
      entry.dy += ov.dy;
      if ov.width.is_some() {
        entry.width = ov.width;
      }
      if ov.collapsed.is_some() {
        entry.collapsed = ov.collapsed;
      }
      if ov.tone.is_some() {
        entry.tone = ov.tone;
      }
    }
    for (edge_key, ov) in incoming.edges {
      let entry = self.overrides.edges.entry(edge_key).or_default();
      if ov.from_side.is_some() {
        entry.from_side = ov.from_side;
      }
      if ov.to_side.is_some() {
        entry.to_side = ov.to_side;
      }
      if ov.corridor.is_some() {
        entry.corridor = ov.corridor;
      }
      entry.label_dx += ov.label_dx;
      entry.label_dy += ov.label_dy;
      if ov.tone.is_some() {
        entry.tone = ov.tone;
      }
      if ov.color.is_some() {
        entry.color = ov.color;
      }
      if ov.animated.is_some() {
        entry.animated = ov.animated;
      }
      if ov.line_style.is_some() {
        entry.line_style = ov.line_style;
      }
      if ov.start_marker.is_some() {
        entry.start_marker = ov.start_marker;
      }
      if ov.end_marker.is_some() {
        entry.end_marker = ov.end_marker;
      }
      if !ov.waypoints.is_empty() {
        entry.waypoints = ov.waypoints;
      }
    }
    if incoming.viewport.is_some() {
      self.overrides.viewport = incoming.viewport;
    }
    resolve_overrides(self).warnings
  }

  /// Removes any stale entries in `overrides.nodes` / `overrides.edges` that no
  /// longer exist in `self.diagram`, returning the removed keys.
  pub fn prune_orphan_overrides(&mut self) -> Vec<String> {
    let resolved = resolve_overrides(self);
    let mut removed = Vec::new();
    self.overrides.nodes.retain(|k, _| {
      let keep = resolved.nodes.contains_key(k);
      if !keep {
        removed.push(k.clone());
      }
      keep
    });
    self.overrides.edges.retain(|k, _| {
      let keep = resolved.edges.contains_key(k);
      if !keep {
        removed.push(k.clone());
      }
      keep
    });
    removed
  }

  /// Returns the explicit `meta.caption` or synthesizes a deterministic caption.
  #[must_use]
  pub fn effective_caption(&self) -> String {
    if let Some(caption) = self
      .meta
      .caption
      .as_deref()
      .filter(|s| !s.trim().is_empty())
    {
      return caption.to_owned();
    }
    let prefix = if self.meta.stack.trim().is_empty() {
      String::new()
    } else {
      format!("{} ", self.meta.stack.trim())
    };
    match self.meta.domain.as_deref().filter(|s| !s.trim().is_empty()) {
      Some(domain) => format!("{prefix}{domain} — {}", self.meta.title),
      None => format!("{prefix}{}", self.meta.title),
    }
  }

  /// Returns the explicit `meta.alt` or synthesizes an accessible SVG `<desc>`.
  #[must_use]
  pub fn effective_alt(&self) -> String {
    if let Some(alt) = self.meta.alt.as_deref().filter(|s| !s.trim().is_empty()) {
      return alt.to_owned();
    }
    match self
      .meta
      .subtitle
      .as_deref()
      .filter(|s| !s.trim().is_empty())
    {
      Some(sub) => format!("{}: {sub}", self.effective_caption()),
      None => self.effective_caption(),
    }
  }

  /// Returns the diagram kind tag.
  #[must_use]
  pub fn kind(&self) -> DiagramKind {
    self.diagram.kind()
  }
}

/// Returns the canonical JSON Schema (Draft 2020-12) for a full IR v1.0 `Document`.
#[cfg(feature = "schema")]
#[must_use]
pub fn document_json_schema() -> Schema {
  schema_for!(Document)
}

/// Returns a pretty-printed JSON Schema string for a full IR v1.0 `Document`.
#[cfg(feature = "schema")]
pub fn document_json_schema_pretty() -> Result<String, IrError> {
  Ok(serde_json::to_string_pretty(&document_json_schema())?)
}

/// Returns the JSON Schema for a specific diagram kind's payload struct.
#[cfg(feature = "schema")]
#[must_use]
pub fn diagram_kind_schema(kind: DiagramKind) -> Schema {
  match kind {
    DiagramKind::Arch => schema_for!(ArchDiagram),
    DiagramKind::Mindmap => schema_for!(MindmapDiagram),
    DiagramKind::Sequence => schema_for!(SequenceDiagram),
    DiagramKind::Flowchart => schema_for!(FlowchartDiagram),
    DiagramKind::Class => schema_for!(ClassDiagram),
    DiagramKind::Er => schema_for!(ErDiagram),
    DiagramKind::State => schema_for!(StateDiagram),
    DiagramKind::C4 => schema_for!(C4Diagram),
    DiagramKind::Gantt => schema_for!(GanttDiagram),
  }
}

/// Returns a pretty-printed Draft 2020-12 JSON Schema string for a single [`DiagramKind`].
#[cfg(feature = "schema")]
pub fn diagram_kind_schema_pretty(kind: DiagramKind) -> Result<String, IrError> {
  Ok(serde_json::to_string_pretty(&diagram_kind_schema(kind))?)
}

/// Computes the deterministic lookup key used in `overrides.edges`.
///
/// If an edge has an explicit `id`, that `id` is returned. Otherwise the first
/// edge connecting `(from, to)` gets `"{from}->{to}"` and subsequent parallel
/// edges get `"{from}->{to}#{occurrence_index}"` (`#1`, `#2`, ...).
#[must_use]
pub fn deterministic_edge_key(
  explicit_id: Option<&str>,
  from: &str,
  to: &str,
  occurrence_index: usize,
) -> String {
  if let Some(id) = explicit_id.filter(|s| !s.is_empty()) {
    return id.to_owned();
  }
  if occurrence_index == 0 {
    format!("{from}->{to}")
  } else {
    format!("{from}->{to}#{occurrence_index}")
  }
}

/// Returns `"1.0"` as the default IR version string when constructing programmatically.
#[must_use]
pub fn default_ir_version() -> String {
  IR_VERSION.to_owned()
}

fn default_slug() -> String {
  "diagram".to_owned()
}

fn default_palette() -> String {
  "default".to_owned()
}

fn default_padding() -> u32 {
  36
}

fn default_height_weight() -> f32 {
  1.0
}

fn default_zoom() -> f64 {
  1.0
}

fn is_default_slug(s: &str) -> bool {
  s == "diagram"
}

fn is_default_palette(s: &str) -> bool {
  s == "default"
}

fn is_default_padding(p: &u32) -> bool {
  *p == 36
}

fn is_default_height_weight(w: &f32) -> bool {
  (*w - 1.0).abs() <= f32::EPSILON
}

fn is_zero_f64(v: &f64) -> bool {
  *v == 0.0
}

fn is_zero_u8(v: &u8) -> bool {
  *v == 0
}

fn is_false(v: &bool) -> bool {
  !*v
}

/// Document metadata and publication/SEO fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Meta {
  #[serde(default = "default_slug", skip_serializing_if = "is_default_slug")]
  pub slug: String,
  pub title: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub subtitle: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub domain: Option<String>,
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub stack: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub caption: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub alt: Option<String>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub forbidden: Vec<String>,
}

/// Built-in aesthetic theme preset.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ThemePreset {
  #[default]
  #[serde(rename = "editorial-light")]
  EditorialLight,
  #[serde(rename = "editorial-dark")]
  EditorialDark,
  #[serde(rename = "blueprint")]
  Blueprint,
  #[serde(rename = "academic")]
  Academic,
  #[serde(rename = "sketch")]
  Sketch,
}

impl ThemePreset {
  /// All built-in visual theme presets in display order.
  pub const ALL: [Self; 5] = [
    Self::EditorialLight,
    Self::EditorialDark,
    Self::Blueprint,
    Self::Academic,
    Self::Sketch,
  ];

  /// Canonical kebab-case identifier used in IR YAML/JSON and filenames.
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::EditorialLight => "editorial-light",
      Self::EditorialDark => "editorial-dark",
      Self::Blueprint => "blueprint",
      Self::Academic => "academic",
      Self::Sketch => "sketch",
    }
  }

  /// Human-readable display label for CLI / Desktop UI.
  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::EditorialLight => "Editorial Light",
      Self::EditorialDark => "Editorial Dark",
      Self::Blueprint => "Blueprint",
      Self::Academic => "Academic",
      Self::Sketch => "Sketch",
    }
  }

  /// Short suffix used for multi-theme exported filenames.
  #[must_use]
  pub const fn file_suffix(self) -> &'static str {
    match self {
      Self::EditorialLight => "light",
      Self::EditorialDark => "dark",
      Self::Blueprint => "blueprint",
      Self::Academic => "academic",
      Self::Sketch => "sketch",
    }
  }

  /// Whether this theme uses a dark background surface.
  #[must_use]
  pub const fn is_dark(self) -> bool {
    matches!(self, Self::EditorialDark | Self::Blueprint)
  }

  /// Parses a preset name or common shorthand (`light`, `dark`, `blueprint`, `academic`, `sketch`).
  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "light" | "editorial-light" => Some(Self::EditorialLight),
      "dark" | "editorial-dark" => Some(Self::EditorialDark),
      "blueprint" => Some(Self::Blueprint),
      "academic" => Some(Self::Academic),
      "sketch" => Some(Self::Sketch),
      _ => None,
    }
  }
}

/// Whitelisted visual token overrides (`ir-spec-v1.0` section 2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ThemeTokens {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub bg: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub surface: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub border: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub ink: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub muted: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub accent: Option<String>,
}

impl ThemeTokens {
  /// Returns `true` if no visual token overrides are set.
  #[must_use]
  pub fn is_empty(&self) -> bool {
    self.bg.is_none()
      && self.surface.is_none()
      && self.border.is_none()
      && self.ink.is_none()
      && self.muted.is_none()
      && self.accent.is_none()
  }
}

/// Document theme selection and optional token overrides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ThemeConfig {
  #[serde(default)]
  pub preset: ThemePreset,
  #[serde(
    default = "default_palette",
    skip_serializing_if = "is_default_palette"
  )]
  pub palette: String,
  #[serde(default, skip_serializing_if = "ThemeTokens::is_empty")]
  pub tokens: ThemeTokens,
}

impl Default for ThemeConfig {
  fn default() -> Self {
    Self {
      preset: ThemePreset::EditorialLight,
      palette: default_palette(),
      tokens: ThemeTokens::default(),
    }
  }
}

/// Canvas dimension hints and outer padding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CanvasConfig {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub width: Option<u32>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub height: Option<u32>,
  #[serde(
    default = "default_padding",
    skip_serializing_if = "is_default_padding"
  )]
  pub padding: u32,
}

impl Default for CanvasConfig {
  fn default() -> Self {
    Self {
      width: None,
      height: None,
      padding: default_padding(),
    }
  }
}

/// Normalizes a CSS hex color (`#RGB` or `#RRGGBB`) to canonical uppercase `#RRGGBB`.
///
/// Returns `None` if `raw` is not a valid 3- or 6-digit hex color string.
#[must_use]
pub fn normalize_hex_color(raw: &str) -> Option<String> {
  let trimmed = raw.trim();
  let hex = trimmed.strip_prefix('#')?;
  if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
    return None;
  }
  match hex.len() {
    3 => {
      let mut out = String::with_capacity(7);
      out.push('#');
      for ch in hex.chars() {
        let up = ch.to_ascii_uppercase();
        out.push(up);
        out.push(up);
      }
      Some(out)
    }
    6 => Some(format!("#{}", hex.to_ascii_uppercase())),
    _ => None,
  }
}

/// Shared cross-diagram semantic color tone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Tone {
  Blue,
  Green,
  Purple,
  Amber,
  Red,
  Teal,
  Slate,
  Neutral,
}

impl Tone {
  /// All 8 built-in WCAG-AA semantic tones in display order.
  pub const ALL: [Self; 8] = [
    Self::Blue,
    Self::Green,
    Self::Purple,
    Self::Amber,
    Self::Red,
    Self::Teal,
    Self::Slate,
    Self::Neutral,
  ];

  /// Canonical snake_case identifier used in IR YAML/JSON.
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Blue => "blue",
      Self::Green => "green",
      Self::Purple => "purple",
      Self::Amber => "amber",
      Self::Red => "red",
      Self::Teal => "teal",
      Self::Slate => "slate",
      Self::Neutral => "neutral",
    }
  }

  /// Human-readable display label for Studio Inspector swatches.
  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Blue => "Blue",
      Self::Green => "Green",
      Self::Purple => "Purple",
      Self::Amber => "Amber",
      Self::Red => "Red",
      Self::Teal => "Teal",
      Self::Slate => "Slate",
      Self::Neutral => "Neutral",
    }
  }

  /// Parses a case-insensitive tone name.
  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "blue" => Some(Self::Blue),
      "green" => Some(Self::Green),
      "purple" => Some(Self::Purple),
      "amber" => Some(Self::Amber),
      "red" => Some(Self::Red),
      "teal" => Some(Self::Teal),
      "slate" => Some(Self::Slate),
      "neutral" => Some(Self::Neutral),
      _ => None,
    }
  }
}

/// Shared connector line semantics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
  Main,
  #[default]
  Normal,
  Dashed,
  Error,
}

impl EdgeKind {
  /// All connector line semantics in canonical Studio display order.
  pub const ALL: [Self; 4] = [Self::Normal, Self::Main, Self::Dashed, Self::Error];

  /// Canonical snake_case identifier used in IR YAML/JSON.
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Main => "main",
      Self::Normal => "normal",
      Self::Dashed => "dashed",
      Self::Error => "error",
    }
  }

  /// Human-readable display label for Studio selectors.
  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Main => "Main Path",
      Self::Normal => "Normal",
      Self::Dashed => "Dashed",
      Self::Error => "Error",
    }
  }

  /// Compact line glyph preview rendered inside Studio chips & menus.
  #[must_use]
  pub const fn symbol(self) -> &'static str {
    match self {
      Self::Main => "━━▶",
      Self::Normal => "──▶",
      Self::Dashed => "- -▶",
      Self::Error => "- -×",
    }
  }

  /// Parses a case-insensitive connector line kind.
  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "main" => Some(Self::Main),
      "normal" => Some(Self::Normal),
      "dashed" => Some(Self::Dashed),
      "error" => Some(Self::Error),
      _ => None,
    }
  }
}

fn is_default_edge_kind(k: &EdgeKind) -> bool {
  *k == EdgeKind::Normal
}

fn default_dashed_edge_kind() -> EdgeKind {
  EdgeKind::Dashed
}

fn is_dashed_edge_kind(k: &EdgeKind) -> bool {
  *k == EdgeKind::Dashed
}

/// Explicit connector stroke style usable across all 7 diagram kinds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum EdgeLineStyle {
  #[default]
  Solid,
  Dashed,
  Dotted,
  Thick,
}

impl EdgeLineStyle {
  /// All connector stroke styles in Studio display order.
  pub const ALL: [Self; 4] = [Self::Solid, Self::Dashed, Self::Dotted, Self::Thick];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Solid => "solid",
      Self::Dashed => "dashed",
      Self::Dotted => "dotted",
      Self::Thick => "thick",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Solid => "Solid",
      Self::Dashed => "Dashed",
      Self::Dotted => "Dotted",
      Self::Thick => "Thick",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "solid" => Some(Self::Solid),
      "dashed" => Some(Self::Dashed),
      "dotted" => Some(Self::Dotted),
      "thick" => Some(Self::Thick),
      _ => None,
    }
  }
}

/// Explicit connector endpoint marker usable symmetrically on both start and end
/// of any edge across all 7 diagram kinds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum EdgeMarker {
  #[default]
  None,
  Arrow,
  OpenArrow,
  HollowTriangle,
  FilledDiamond,
  HollowDiamond,
  Cross,
  Dot,
  ErOne,
  ErZeroOne,
  ErOneMore,
  ErZeroMore,
}

impl EdgeMarker {
  /// All 12 endpoint markers.
  pub const ALL: [Self; 12] = [
    Self::None,
    Self::Arrow,
    Self::OpenArrow,
    Self::HollowTriangle,
    Self::FilledDiamond,
    Self::HollowDiamond,
    Self::Cross,
    Self::Dot,
    Self::ErOne,
    Self::ErZeroOne,
    Self::ErOneMore,
    Self::ErZeroMore,
  ];

  /// 8 general-purpose arrow & UML endpoint markers (Flowchart / Arch / State / Mindmap).
  pub const GENERAL: [Self; 8] = [
    Self::None,
    Self::Arrow,
    Self::OpenArrow,
    Self::HollowTriangle,
    Self::FilledDiamond,
    Self::HollowDiamond,
    Self::Dot,
    Self::Cross,
  ];

  /// 8 endpoint markers ordered for UML Class diagrams.
  pub const UML: [Self; 8] = [
    Self::None,
    Self::OpenArrow,
    Self::HollowTriangle,
    Self::FilledDiamond,
    Self::HollowDiamond,
    Self::Arrow,
    Self::Dot,
    Self::Cross,
  ];

  /// 4 primary endpoint markers for UML Sequence diagrams.
  pub const SEQUENCE_PRIMARY: [Self; 4] = [Self::None, Self::Arrow, Self::OpenArrow, Self::Cross];

  /// 4 secondary endpoint markers expandable on UML Sequence diagrams.
  pub const SEQUENCE_EXTRA: [Self; 4] = [
    Self::HollowTriangle,
    Self::FilledDiamond,
    Self::HollowDiamond,
    Self::Dot,
  ];

  /// 4 Crow's-Foot cardinality markers + plain None for ER diagrams.
  pub const ER_PRIMARY: [Self; 5] = [
    Self::ErOne,
    Self::ErZeroOne,
    Self::ErOneMore,
    Self::ErZeroMore,
    Self::None,
  ];

  /// 7 general arrow markers expandable on ER diagrams.
  pub const ER_EXTRA: [Self; 7] = [
    Self::Arrow,
    Self::OpenArrow,
    Self::HollowTriangle,
    Self::FilledDiamond,
    Self::HollowDiamond,
    Self::Dot,
    Self::Cross,
  ];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::None => "none",
      Self::Arrow => "arrow",
      Self::OpenArrow => "open_arrow",
      Self::HollowTriangle => "hollow_triangle",
      Self::FilledDiamond => "filled_diamond",
      Self::HollowDiamond => "hollow_diamond",
      Self::Cross => "cross",
      Self::Dot => "dot",
      Self::ErOne => "er_one",
      Self::ErZeroOne => "er_zero_one",
      Self::ErOneMore => "er_one_more",
      Self::ErZeroMore => "er_zero_more",
    }
  }

  /// Human-readable full name for tooltips and accessible labels.
  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::None => "None",
      Self::Arrow => "Filled Arrow",
      Self::OpenArrow => "Open Arrow",
      Self::HollowTriangle => "Hollow Triangle",
      Self::FilledDiamond => "Filled Diamond",
      Self::HollowDiamond => "Hollow Diamond",
      Self::Cross => "Cross",
      Self::Dot => "Dot",
      Self::ErOne => "Exactly One (1)",
      Self::ErZeroOne => "Zero or One (0..1)",
      Self::ErOneMore => "One or More (1..*)",
      Self::ErZeroMore => "Zero or More (0..*)",
    }
  }

  /// Concise caption shown below vector SVG icon buttons.
  #[must_use]
  pub const fn short_label(self) -> &'static str {
    match self {
      Self::None => "None",
      Self::Arrow => "Filled",
      Self::OpenArrow => "Open",
      Self::HollowTriangle => "Inherit",
      Self::FilledDiamond => "Comp",
      Self::HollowDiamond => "Aggr",
      Self::Cross => "Cross",
      Self::Dot => "Dot",
      Self::ErOne => "1",
      Self::ErZeroOne => "0..1",
      Self::ErOneMore => "1..*",
      Self::ErZeroMore => "0..*",
    }
  }

  /// Canonical SVG `<marker>` template ID in `SvgCanvas`, or `None` for plain endpoints.
  #[must_use]
  pub const fn svg_marker_template(self) -> Option<&'static str> {
    match self {
      Self::None => None,
      Self::Arrow => Some("arrow-normal"),
      Self::OpenArrow => Some("uml-open-arrow"),
      Self::HollowTriangle => Some("uml-hollow-triangle"),
      Self::FilledDiamond => Some("uml-filled-diamond"),
      Self::HollowDiamond => Some("uml-hollow-diamond"),
      Self::Cross => Some("marker-cross"),
      Self::Dot => Some("marker-dot"),
      Self::ErOne => Some("er-one"),
      Self::ErZeroOne => Some("er-zero-one"),
      Self::ErOneMore => Some("er-one-more"),
      Self::ErZeroMore => Some("er-zero-more"),
    }
  }

  /// Converts an ER Crow's-Foot marker to its semantic [`Cardinality`], if applicable.
  #[must_use]
  pub const fn to_cardinality(self) -> Option<Cardinality> {
    match self {
      Self::ErOne => Some(Cardinality::One),
      Self::ErZeroOne => Some(Cardinality::ZeroOrOne),
      Self::ErOneMore => Some(Cardinality::OneOrMore),
      Self::ErZeroMore => Some(Cardinality::ZeroOrMore),
      _ => None,
    }
  }

  /// Converts a semantic ER [`Cardinality`] to its corresponding Crow's-Foot marker.
  #[must_use]
  pub const fn from_cardinality(card: Cardinality) -> Self {
    match card {
      Cardinality::One => Self::ErOne,
      Cardinality::ZeroOrOne => Self::ErZeroOne,
      Cardinality::OneOrMore => Self::ErOneMore,
      Cardinality::ZeroOrMore => Self::ErZeroMore,
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "none" => Some(Self::None),
      "arrow" => Some(Self::Arrow),
      "open_arrow" => Some(Self::OpenArrow),
      "hollow_triangle" => Some(Self::HollowTriangle),
      "filled_diamond" => Some(Self::FilledDiamond),
      "hollow_diamond" => Some(Self::HollowDiamond),
      "cross" => Some(Self::Cross),
      "dot" => Some(Self::Dot),
      "er_one" => Some(Self::ErOne),
      "er_zero_one" => Some(Self::ErZeroOne),
      "er_one_more" => Some(Self::ErOneMore),
      "er_zero_more" => Some(Self::ErZeroMore),
      _ => None,
    }
  }
}

/// Node attachment port side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Side {
  Top,
  Bottom,
  Left,
  Right,
}

/// Outer routing corridor for long skip or back-edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Corridor {
  Left,
  Right,
  Top,
  Bottom,
}

/// Interactive visual adjustments decoupled from semantic `diagram` content.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Overrides {
  #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
  pub nodes: BTreeMap<String, NodeOverride>,
  #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
  pub edges: BTreeMap<String, EdgeOverride>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub viewport: Option<ViewportState>,
}

impl Overrides {
  /// Returns `true` when no node, edge, or viewport overrides are present.
  #[must_use]
  pub fn is_empty(&self) -> bool {
    self.nodes.is_empty() && self.edges.is_empty() && self.viewport.is_none()
  }
}

/// Per-node absolute position pin, layout delta, and interactive state override.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct NodeOverride {
  /// Optional pinned pre-expansion top-left X coordinate in canvas pixels.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub x: Option<f64>,
  /// Optional pinned pre-expansion top-left Y coordinate in canvas pixels.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub y: Option<f64>,
  #[serde(default, skip_serializing_if = "is_zero_f64")]
  pub dx: f64,
  #[serde(default, skip_serializing_if = "is_zero_f64")]
  pub dy: f64,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub width: Option<f64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub collapsed: Option<bool>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
}

/// Explicit orthogonal bend point in pre-expansion canvas coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Waypoint {
  pub x: f64,
  pub y: f64,
}

/// Per-edge routing, waypoints, color, flow animation, and label offset override.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EdgeOverride {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub from_side: Option<Side>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub to_side: Option<Side>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub corridor: Option<Corridor>,
  #[serde(default, skip_serializing_if = "is_zero_f64")]
  pub label_dx: f64,
  #[serde(default, skip_serializing_if = "is_zero_f64")]
  pub label_dy: f64,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub color: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub animated: Option<bool>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub line_style: Option<EdgeLineStyle>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub start_marker: Option<EdgeMarker>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub end_marker: Option<EdgeMarker>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub waypoints: Vec<Waypoint>,
}

/// Saved Desktop Studio viewport zoom and pan state (ignored by headless CLI export).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ViewportState {
  #[serde(default = "default_zoom")]
  pub zoom: f64,
  #[serde(default)]
  pub pan_x: f64,
  #[serde(default)]
  pub pan_y: f64,
}

impl Default for ViewportState {
  fn default() -> Self {
    Self {
      zoom: default_zoom(),
      pan_x: 0.0,
      pan_y: 0.0,
    }
  }
}

/// Discriminator enum identifying all supported diagram types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DiagramKind {
  Arch,
  Mindmap,
  Sequence,
  Flowchart,
  Class,
  Er,
  State,
  C4,
  Gantt,
}

impl DiagramKind {
  /// All 9 supported diagram kinds in canonical display order.
  pub const ALL: [Self; 9] = [
    Self::Arch,
    Self::C4,
    Self::Flowchart,
    Self::Sequence,
    Self::Mindmap,
    Self::Class,
    Self::Er,
    Self::State,
    Self::Gantt,
  ];

  /// Canonical snake_case identifier used in IR and SVG `data-diagram-kind`.
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Arch => "arch",
      Self::Mindmap => "mindmap",
      Self::Sequence => "sequence",
      Self::Flowchart => "flowchart",
      Self::Class => "class",
      Self::Er => "er",
      Self::State => "state",
      Self::C4 => "c4",
      Self::Gantt => "gantt",
    }
  }

  /// Human-readable display label for Studio pickers and menus.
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
      Self::C4 => "C4 Model",
      Self::Gantt => "Gantt",
    }
  }

  /// Short subtitle describing the diagram family in starter pickers.
  #[must_use]
  pub const fn description(self) -> &'static str {
    match self {
      Self::Arch => "12-column layered system swimlanes & orthogonal dataflows",
      Self::Mindmap => "Balanced bidirectional tree with branch color inheritance",
      Self::Sequence => "Lifelines, activations, alt/loop fragments & autonumbering",
      Self::Flowchart => "Layered topology with subgraphs, decisions & retry loops",
      Self::Class => "UML packages, stereotypes, attributes, methods & relations",
      Self::Er => "Database tables, PK/FK/UK keys & crow's-foot cardinality",
      Self::State => "Finite state transitions, guards, actions & self-loops",
      Self::C4 => "C4 Context, Container & Component boundaries with protocols",
      Self::Gantt => "Timeline roadmap with swimlanes, progress bars, milestones & dependencies",
    }
  }

  /// Parses a canonical `DiagramKind` identifier.
  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "arch" => Some(Self::Arch),
      "mindmap" => Some(Self::Mindmap),
      "sequence" => Some(Self::Sequence),
      "flowchart" => Some(Self::Flowchart),
      "class" => Some(Self::Class),
      "er" => Some(Self::Er),
      "state" => Some(Self::State),
      "c4" => Some(Self::C4),
      "gantt" => Some(Self::Gantt),
      _ => None,
    }
  }

  /// Whether this diagram family enables lightweight directional flow animation by default.
  #[must_use]
  pub const fn default_flow_animated(self) -> bool {
    matches!(self, Self::Flowchart | Self::Class)
  }
}

/// Tagged union of all declarative diagram payloads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Diagram {
  Arch(ArchDiagram),
  Mindmap(MindmapDiagram),
  Sequence(SequenceDiagram),
  Flowchart(FlowchartDiagram),
  Class(ClassDiagram),
  Er(ErDiagram),
  State(StateDiagram),
  C4(C4Diagram),
  Gantt(GanttDiagram),
}

impl Diagram {
  /// Returns the `DiagramKind` tag for this diagram.
  #[must_use]
  pub fn kind(&self) -> DiagramKind {
    match self {
      Self::Arch(_) => DiagramKind::Arch,
      Self::Mindmap(_) => DiagramKind::Mindmap,
      Self::Sequence(_) => DiagramKind::Sequence,
      Self::Flowchart(_) => DiagramKind::Flowchart,
      Self::Class(_) => DiagramKind::Class,
      Self::Er(_) => DiagramKind::Er,
      Self::State(_) => DiagramKind::State,
      Self::C4(_) => DiagramKind::C4,
      Self::Gantt(_) => DiagramKind::Gantt,
    }
  }
}

// ============================================================================
// 3.1 Layered Architecture Diagram (`arch`)
// ============================================================================

/// Layered architecture diagram (`kind: "arch"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ArchDiagram {
  pub layers: Vec<ArchLayer>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub edges: Vec<ArchEdge>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub legend: Vec<LegendItem>,
}

/// Horizontal swimlane inside an architecture diagram.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ArchLayer {
  pub id: String,
  pub name: String,
  pub tone: Tone,
  #[serde(
    default = "default_height_weight",
    skip_serializing_if = "is_default_height_weight"
  )]
  pub height_weight: f32,
  pub nodes: Vec<ArchNode>,
}

/// Semantic visual shape for an architecture node.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ArchShape {
  #[default]
  Auto,
  Card,
  Queue,
  Macro,
  Kernel,
  Database,
  Container,
  Cloud,
  Gateway,
  Cache,
  User,
}

impl ArchShape {
  /// All architecture node shapes in canonical display order.
  pub const ALL: [Self; 11] = [
    Self::Auto,
    Self::Card,
    Self::Queue,
    Self::Macro,
    Self::Kernel,
    Self::Database,
    Self::Container,
    Self::Cloud,
    Self::Gateway,
    Self::Cache,
    Self::User,
  ];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Auto => "auto",
      Self::Card => "card",
      Self::Queue => "queue",
      Self::Macro => "macro",
      Self::Kernel => "kernel",
      Self::Database => "database",
      Self::Container => "container",
      Self::Cloud => "cloud",
      Self::Gateway => "gateway",
      Self::Cache => "cache",
      Self::User => "user",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Auto => "Auto",
      Self::Card => "Card",
      Self::Queue => "Queue",
      Self::Macro => "Macro",
      Self::Kernel => "Kernel",
      Self::Database => "Database",
      Self::Container => "Container",
      Self::Cloud => "Cloud",
      Self::Gateway => "Gateway",
      Self::Cache => "Cache",
      Self::User => "User",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "auto" => Some(Self::Auto),
      "card" => Some(Self::Card),
      "queue" => Some(Self::Queue),
      "macro" => Some(Self::Macro),
      "kernel" => Some(Self::Kernel),
      "database" => Some(Self::Database),
      "container" => Some(Self::Container),
      "cloud" => Some(Self::Cloud),
      "gateway" => Some(Self::Gateway),
      "cache" => Some(Self::Cache),
      "user" => Some(Self::User),
      _ => None,
    }
  }
}

fn is_default_arch_shape(s: &ArchShape) -> bool {
  *s == ArchShape::Auto
}

/// Node placed on the 12-column grid of an `ArchLayer`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ArchNode {
  pub id: String,
  pub title: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub subtitle: Option<String>,
  #[serde(default, skip_serializing_if = "is_default_arch_shape")]
  pub shape: ArchShape,
  /// Optional built-in pure-SVG tech-stack vector icon identifier (e.g. `"rust"`, `"postgres"`, `"kafka"`, `"kubernetes"`, `"llm"`).
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub icon: Option<String>,
  #[serde(default, skip_serializing_if = "is_zero_u8")]
  pub row: u8,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub col: Option<f32>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub span: Option<f32>,
  #[serde(default, skip_serializing_if = "is_false")]
  pub featured: bool,
  #[serde(default, skip_serializing_if = "is_false")]
  pub dashed: bool,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub enclose: Vec<String>,
}

/// Orthogonal edge connecting nodes or whole layers (`"layer:<layer_id>"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ArchEdge {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub id: Option<String>,
  pub from: String,
  pub to: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub label: Option<String>,
  #[serde(default, skip_serializing_if = "is_default_edge_kind")]
  pub kind: EdgeKind,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub step: Option<u8>,
  #[serde(default, skip_serializing_if = "is_false")]
  pub bidirectional: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub via: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub from_side: Option<Side>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub to_side: Option<Side>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub corridor: Option<Corridor>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub color: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub animated: Option<bool>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub line_style: Option<EdgeLineStyle>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub start_marker: Option<EdgeMarker>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub end_marker: Option<EdgeMarker>,
}

/// Legend entry displayed at the bottom-right corner of an architecture diagram.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct LegendItem {
  pub kind: EdgeKind,
  pub label: String,
}

// ============================================================================
// 3.2 Mindmap Diagram (`mindmap`)
// ============================================================================

/// Overall mindmap growth direction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum MindmapLayout {
  #[default]
  Balanced,
  Right,
  Left,
}

impl MindmapLayout {
  /// All mindmap layout modes in display order.
  pub const ALL: [Self; 3] = [Self::Balanced, Self::Right, Self::Left];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Balanced => "balanced",
      Self::Right => "right",
      Self::Left => "left",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Balanced => "Balanced",
      Self::Right => "Right",
      Self::Left => "Left",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "balanced" => Some(Self::Balanced),
      "right" => Some(Self::Right),
      "left" => Some(Self::Left),
      _ => None,
    }
  }
}

fn is_default_mindmap_layout(l: &MindmapLayout) -> bool {
  *l == MindmapLayout::Balanced
}

/// Explicit branch side for top-level mindmap children.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum MindmapSide {
  Left,
  Right,
}

impl MindmapSide {
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Left => "left",
      Self::Right => "right",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "left" => Some(Self::Left),
      "right" => Some(Self::Right),
      _ => None,
    }
  }
}

/// Recursive mindmap diagram (`kind: "mindmap"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct MindmapDiagram {
  #[serde(default, skip_serializing_if = "is_default_mindmap_layout")]
  pub layout: MindmapLayout,
  pub root: MindmapNode,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub relations: Vec<MindmapRelation>,
}

/// Recursive node inside a mindmap outline tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct MindmapNode {
  pub id: String,
  pub title: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub note: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub badge: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub side: Option<MindmapSide>,
  #[serde(default, skip_serializing_if = "is_false")]
  pub collapsed: bool,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub children: Vec<MindmapNode>,
}

/// Cross-branch association between two mindmap nodes (dashed by default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct MindmapRelation {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub id: Option<String>,
  pub from: String,
  pub to: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub label: Option<String>,
  #[serde(
    default = "default_dashed_edge_kind",
    skip_serializing_if = "is_dashed_edge_kind"
  )]
  pub kind: EdgeKind,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub color: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub animated: Option<bool>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub line_style: Option<EdgeLineStyle>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub start_marker: Option<EdgeMarker>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub end_marker: Option<EdgeMarker>,
}

// ============================================================================
// 3.3 UML Sequence Diagram (`sequence`)
// ============================================================================

/// UML sequence diagram (`kind: "sequence"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SequenceDiagram {
  #[serde(default, skip_serializing_if = "is_false")]
  pub autonumber: bool,
  pub participants: Vec<Participant>,
  pub events: Vec<SeqEvent>,
}

/// Visual role icon / header style for a sequence lifeline participant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ParticipantKind {
  Actor,
  Client,
  #[default]
  Service,
  Database,
  Queue,
  External,
}

impl ParticipantKind {
  /// All sequence participant role kinds in canonical display order.
  pub const ALL: [Self; 6] = [
    Self::Actor,
    Self::Client,
    Self::Service,
    Self::Database,
    Self::Queue,
    Self::External,
  ];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Actor => "actor",
      Self::Client => "client",
      Self::Service => "service",
      Self::Database => "database",
      Self::Queue => "queue",
      Self::External => "external",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Actor => "Actor",
      Self::Client => "Client",
      Self::Service => "Service",
      Self::Database => "Database",
      Self::Queue => "Queue",
      Self::External => "External",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "actor" => Some(Self::Actor),
      "client" => Some(Self::Client),
      "service" => Some(Self::Service),
      "database" => Some(Self::Database),
      "queue" => Some(Self::Queue),
      "external" => Some(Self::External),
      _ => None,
    }
  }
}

fn is_default_participant_kind(k: &ParticipantKind) -> bool {
  *k == ParticipantKind::Service
}

/// Ordered lifeline participant from left to right.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Participant {
  pub id: String,
  pub label: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub subtitle: Option<String>,
  #[serde(default, skip_serializing_if = "is_default_participant_kind")]
  pub kind: ParticipantKind,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
}

/// Sequence interaction event discriminated by `type`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SeqEvent {
  Message(SeqMessage),
  Group(SeqGroup),
  Note(SeqNote),
  Divider(SeqDivider),
}

/// Message arrow style.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
  #[default]
  Sync,
  Async,
  Return,
  Error,
}

impl MessageKind {
  /// All UML sequence message arrow styles in display order.
  pub const ALL: [Self; 4] = [Self::Sync, Self::Async, Self::Return, Self::Error];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Sync => "sync",
      Self::Async => "async",
      Self::Return => "return",
      Self::Error => "error",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Sync => "Sync Call",
      Self::Async => "Async Msg",
      Self::Return => "Return",
      Self::Error => "Error",
    }
  }

  #[must_use]
  pub const fn symbol(self) -> &'static str {
    match self {
      Self::Sync => "──▶",
      Self::Async => "──>",
      Self::Return => "- -▶",
      Self::Error => "- -×",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "sync" => Some(Self::Sync),
      "async" => Some(Self::Async),
      "return" => Some(Self::Return),
      "error" => Some(Self::Error),
      _ => None,
    }
  }
}

fn is_default_message_kind(k: &MessageKind) -> bool {
  *k == MessageKind::Sync
}

/// Message passing between two participants (or self-call when `from == to`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SeqMessage {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub id: Option<String>,
  pub from: String,
  pub to: String,
  pub label: String,
  #[serde(default, skip_serializing_if = "is_default_message_kind")]
  pub kind: MessageKind,
  #[serde(default, skip_serializing_if = "is_false")]
  pub activate: bool,
  #[serde(default, skip_serializing_if = "is_false")]
  pub deactivate: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub color: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub animated: Option<bool>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub line_style: Option<EdgeLineStyle>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub start_marker: Option<EdgeMarker>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub end_marker: Option<EdgeMarker>,
}

/// Combined fragment operator kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum SeqGroupKind {
  Alt,
  Opt,
  Loop,
  Par,
  Critical,
  Break,
}

/// Combined fragment (`alt`/`opt`/`loop`/`par`/`critical`/`break`) with optional branches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SeqGroup {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub id: Option<String>,
  pub kind: SeqGroupKind,
  pub label: String,
  pub events: Vec<SeqEvent>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub else_branches: Vec<SeqBranch>,
}

/// Secondary branch inside an `alt` or `par` combined fragment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SeqBranch {
  pub label: String,
  pub events: Vec<SeqEvent>,
}

/// Relative placement of a sequence note.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum NotePosition {
  #[default]
  Over,
  Left,
  Right,
}

fn is_default_note_position(p: &NotePosition) -> bool {
  *p == NotePosition::Over
}

/// Annotation note placed over or beside one or more participants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SeqNote {
  pub over: Vec<String>,
  #[serde(default, skip_serializing_if = "is_default_note_position")]
  pub position: NotePosition,
  pub text: String,
}

/// Full-width phase separator across all lifelines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SeqDivider {
  pub label: String,
}

// ============================================================================
// 3.4 Flowchart Diagram (`flowchart`)
// ============================================================================

/// Primary flow direction for a flowchart.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum FlowDirection {
  #[default]
  Tb,
  Lr,
  Bt,
  Rl,
}

impl FlowDirection {
  /// All layered diagram growth directions in canonical order.
  pub const ALL: [Self; 4] = [Self::Tb, Self::Lr, Self::Bt, Self::Rl];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Tb => "tb",
      Self::Lr => "lr",
      Self::Bt => "bt",
      Self::Rl => "rl",
    }
  }

  #[must_use]
  pub const fn short_label(self) -> &'static str {
    match self {
      Self::Tb => "TB",
      Self::Lr => "LR",
      Self::Bt => "BT",
      Self::Rl => "RL",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Tb => "Top → Bottom",
      Self::Lr => "Left → Right",
      Self::Bt => "Bottom → Top",
      Self::Rl => "Right → Left",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "tb" | "td" => Some(Self::Tb),
      "lr" => Some(Self::Lr),
      "bt" => Some(Self::Bt),
      "rl" => Some(Self::Rl),
      _ => None,
    }
  }
}

fn is_default_flow_direction(d: &FlowDirection) -> bool {
  *d == FlowDirection::Tb
}

/// Flowchart diagram (`kind: "flowchart"`), supporting nested subgraphs and cycles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct FlowchartDiagram {
  #[serde(default, skip_serializing_if = "is_default_flow_direction")]
  pub direction: FlowDirection,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub groups: Vec<FlowGroup>,
  pub nodes: Vec<FlowNode>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub edges: Vec<FlowEdge>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub legend: Vec<LegendItem>,
}

/// Nestable subgraph container inside a flowchart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct FlowGroup {
  pub id: String,
  pub title: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub parent: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
}

/// Semantic flowchart node shape.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum FlowShape {
  Start,
  End,
  #[default]
  Process,
  Decision,
  Io,
  Database,
  Queue,
  Subroutine,
  Cloud,
  Gateway,
  Cache,
  User,
}

impl FlowShape {
  /// All flowchart node shapes in canonical display order.
  pub const ALL: [Self; 12] = [
    Self::Start,
    Self::Process,
    Self::Decision,
    Self::Io,
    Self::Database,
    Self::Queue,
    Self::Subroutine,
    Self::Cloud,
    Self::Gateway,
    Self::Cache,
    Self::User,
    Self::End,
  ];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Start => "start",
      Self::End => "end",
      Self::Process => "process",
      Self::Decision => "decision",
      Self::Io => "io",
      Self::Database => "database",
      Self::Queue => "queue",
      Self::Subroutine => "subroutine",
      Self::Cloud => "cloud",
      Self::Gateway => "gateway",
      Self::Cache => "cache",
      Self::User => "user",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Start => "Start",
      Self::End => "End",
      Self::Process => "Process",
      Self::Decision => "Decision",
      Self::Io => "Input / Output",
      Self::Database => "Database",
      Self::Queue => "Queue",
      Self::Subroutine => "Subroutine",
      Self::Cloud => "Cloud",
      Self::Gateway => "Gateway",
      Self::Cache => "Cache",
      Self::User => "User",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "start" => Some(Self::Start),
      "end" => Some(Self::End),
      "process" => Some(Self::Process),
      "decision" => Some(Self::Decision),
      "io" => Some(Self::Io),
      "database" => Some(Self::Database),
      "queue" => Some(Self::Queue),
      "subroutine" => Some(Self::Subroutine),
      "cloud" => Some(Self::Cloud),
      "gateway" => Some(Self::Gateway),
      "cache" => Some(Self::Cache),
      "user" => Some(Self::User),
      _ => None,
    }
  }
}

fn is_default_flow_shape(s: &FlowShape) -> bool {
  *s == FlowShape::Process
}

/// Node inside a flowchart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct FlowNode {
  pub id: String,
  pub label: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub subtitle: Option<String>,
  #[serde(default, skip_serializing_if = "is_default_flow_shape")]
  pub shape: FlowShape,
  /// Optional built-in pure-SVG tech-stack vector icon identifier (e.g. `"rust"`, `"postgres"`, `"kafka"`, `"kubernetes"`, `"llm"`).
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub icon: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub group: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
}

/// Directed edge between two flowchart nodes (including retry / back-edges).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct FlowEdge {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub id: Option<String>,
  pub from: String,
  pub to: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub label: Option<String>,
  #[serde(default, skip_serializing_if = "is_default_edge_kind")]
  pub kind: EdgeKind,
  #[serde(default, skip_serializing_if = "is_false")]
  pub bidirectional: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub from_side: Option<Side>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub to_side: Option<Side>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub corridor: Option<Corridor>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub color: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub animated: Option<bool>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub line_style: Option<EdgeLineStyle>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub start_marker: Option<EdgeMarker>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub end_marker: Option<EdgeMarker>,
}

// ============================================================================
// 3.5 UML Class Diagram (`class`)
// ============================================================================

/// UML class diagram (`kind: "class"`), supporting packages, stereotypes,
/// visibility-prefixed attributes/methods, and UML relationship markers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ClassDiagram {
  #[serde(default, skip_serializing_if = "is_default_flow_direction")]
  pub direction: FlowDirection,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub packages: Vec<ClassPackage>,
  pub classes: Vec<ClassNode>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub relations: Vec<ClassRelation>,
}

/// Nestable package container grouping related classes or traits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ClassPackage {
  pub id: String,
  pub title: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub parent: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
}

/// Semantic UML stereotype displayed in a class header.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ClassStereotype {
  #[default]
  Class,
  Interface,
  Abstract,
  Enum,
  Struct,
  Trait,
  Service,
}

impl ClassStereotype {
  /// All UML class stereotypes in canonical display order.
  pub const ALL: [Self; 7] = [
    Self::Class,
    Self::Interface,
    Self::Abstract,
    Self::Enum,
    Self::Struct,
    Self::Trait,
    Self::Service,
  ];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Class => "class",
      Self::Interface => "interface",
      Self::Abstract => "abstract",
      Self::Enum => "enum",
      Self::Struct => "struct",
      Self::Trait => "trait",
      Self::Service => "service",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Class => "Class",
      Self::Interface => "«interface»",
      Self::Abstract => "«abstract»",
      Self::Enum => "«enum»",
      Self::Struct => "«struct»",
      Self::Trait => "«trait»",
      Self::Service => "«service»",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "class" => Some(Self::Class),
      "interface" => Some(Self::Interface),
      "abstract" => Some(Self::Abstract),
      "enum" => Some(Self::Enum),
      "struct" => Some(Self::Struct),
      "trait" => Some(Self::Trait),
      "service" => Some(Self::Service),
      _ => None,
    }
  }
}

fn is_default_class_stereotype(s: &ClassStereotype) -> bool {
  *s == ClassStereotype::Class
}

/// UML member visibility marker (`+`, `-`, `#`, `~`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
  #[default]
  Public,
  Private,
  Protected,
  Package,
}

fn is_default_visibility(v: &Visibility) -> bool {
  *v == Visibility::Public
}

impl Visibility {
  /// All UML member visibilities in display order.
  pub const ALL: [Self; 4] = [Self::Public, Self::Private, Self::Protected, Self::Package];

  /// Returns the canonical UML visibility symbol.
  #[must_use]
  pub const fn symbol(self) -> &'static str {
    match self {
      Self::Public => "+",
      Self::Private => "-",
      Self::Protected => "#",
      Self::Package => "~",
    }
  }

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Public => "public",
      Self::Private => "private",
      Self::Protected => "protected",
      Self::Package => "package",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "public" | "+" => Some(Self::Public),
      "private" | "-" => Some(Self::Private),
      "protected" | "#" => Some(Self::Protected),
      "package" | "~" => Some(Self::Package),
      _ => None,
    }
  }
}

/// Single attribute or method entry inside a UML class compartment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ClassMember {
  #[serde(default, skip_serializing_if = "is_default_visibility")]
  pub visibility: Visibility,
  pub name: String,
  #[serde(default, skip_serializing_if = "is_false")]
  pub is_static: bool,
}

/// Compartmentalized UML class / interface / trait / enum box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ClassNode {
  pub id: String,
  pub name: String,
  #[serde(default, skip_serializing_if = "is_default_class_stereotype")]
  pub stereotype: ClassStereotype,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub package: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub attributes: Vec<ClassMember>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub methods: Vec<ClassMember>,
}

/// UML structural relationship kind with dedicated endpoint markers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ClassRelationKind {
  Inheritance,
  Realization,
  Composition,
  Aggregation,
  #[default]
  Association,
  Link,
  Dependency,
}

impl ClassRelationKind {
  /// All 7 UML structural relationship types in Studio display order.
  pub const ALL: [Self; 7] = [
    Self::Association,
    Self::Link,
    Self::Inheritance,
    Self::Realization,
    Self::Composition,
    Self::Aggregation,
    Self::Dependency,
  ];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Inheritance => "inheritance",
      Self::Realization => "realization",
      Self::Composition => "composition",
      Self::Aggregation => "aggregation",
      Self::Association => "association",
      Self::Link => "link",
      Self::Dependency => "dependency",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Inheritance => "Inheritance",
      Self::Realization => "Realization",
      Self::Composition => "Composition",
      Self::Aggregation => "Aggregation",
      Self::Association => "Association",
      Self::Link => "Solid Link",
      Self::Dependency => "Dependency",
    }
  }

  #[must_use]
  pub const fn symbol(self) -> &'static str {
    match self {
      Self::Inheritance => "──▷",
      Self::Realization => "- -▷",
      Self::Composition => "◆──>",
      Self::Aggregation => "◇──>",
      Self::Association => "──>",
      Self::Link => "───",
      Self::Dependency => "- ->",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "inheritance" => Some(Self::Inheritance),
      "realization" => Some(Self::Realization),
      "composition" => Some(Self::Composition),
      "aggregation" => Some(Self::Aggregation),
      "association" => Some(Self::Association),
      "link" => Some(Self::Link),
      "dependency" => Some(Self::Dependency),
      _ => None,
    }
  }
}

fn is_default_class_relation_kind(k: &ClassRelationKind) -> bool {
  *k == ClassRelationKind::Association
}

/// Relationship edge between two UML classes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ClassRelation {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub id: Option<String>,
  pub from: String,
  pub to: String,
  #[serde(default, skip_serializing_if = "is_default_class_relation_kind")]
  pub kind: ClassRelationKind,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub label: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub from_cardinality: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub to_cardinality: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub from_side: Option<Side>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub to_side: Option<Side>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub corridor: Option<Corridor>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub color: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub animated: Option<bool>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub line_style: Option<EdgeLineStyle>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub start_marker: Option<EdgeMarker>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub end_marker: Option<EdgeMarker>,
}

// ============================================================================
// 3.6 Entity-Relationship Diagram (`er`)
// ============================================================================

/// Entity-Relationship schema diagram (`kind: "er"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ErDiagram {
  #[serde(default, skip_serializing_if = "is_default_flow_direction")]
  pub direction: FlowDirection,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub groups: Vec<ErGroup>,
  pub entities: Vec<ErEntity>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub relations: Vec<ErRelation>,
}

/// Optional domain / schema grouping frame for ER entities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ErGroup {
  pub id: String,
  pub title: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub parent: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
}

/// Relational key constraint badge displayed on an ER column row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ErKeyKind {
  Pk,
  Fk,
  Uk,
}

impl ErKeyKind {
  pub const ALL: [Self; 3] = [Self::Pk, Self::Fk, Self::Uk];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Pk => "pk",
      Self::Fk => "fk",
      Self::Uk => "uk",
    }
  }

  #[must_use]
  pub const fn badge(self) -> &'static str {
    match self {
      Self::Pk => "PK",
      Self::Fk => "FK",
      Self::Uk => "UK",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "pk" => Some(Self::Pk),
      "fk" => Some(Self::Fk),
      "uk" => Some(Self::Uk),
      _ => None,
    }
  }
}

/// Single column / attribute row inside an ER entity table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ErColumn {
  pub name: String,
  pub data_type: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub key: Option<ErKeyKind>,
  #[serde(default, skip_serializing_if = "is_false")]
  pub nullable: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub note: Option<String>,
}

/// Database table / entity node in an ER diagram.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ErEntity {
  pub id: String,
  pub name: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub subtitle: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub group: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub columns: Vec<ErColumn>,
}

/// Crow's-foot cardinality notation at each end of an ER relationship.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Cardinality {
  #[default]
  One,
  ZeroOrOne,
  OneOrMore,
  ZeroOrMore,
}

fn is_default_cardinality_one(c: &Cardinality) -> bool {
  *c == Cardinality::One
}

fn default_zero_or_more() -> Cardinality {
  Cardinality::ZeroOrMore
}

fn is_default_cardinality_zero_or_more(c: &Cardinality) -> bool {
  *c == Cardinality::ZeroOrMore
}

impl Cardinality {
  /// All 4 Crow's-Foot cardinality notations in display order.
  pub const ALL: [Self; 4] = [
    Self::One,
    Self::ZeroOrOne,
    Self::OneOrMore,
    Self::ZeroOrMore,
  ];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::One => "one",
      Self::ZeroOrOne => "zero_or_one",
      Self::OneOrMore => "one_or_more",
      Self::ZeroOrMore => "zero_or_more",
    }
  }

  /// Short mathematical notation displayed in pill labels.
  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::One => "1",
      Self::ZeroOrOne => "0..1",
      Self::OneOrMore => "1..*",
      Self::ZeroOrMore => "0..*",
    }
  }

  /// Crow's-Foot ASCII symbol shown in Studio selectors.
  #[must_use]
  pub const fn crow_symbol(self) -> &'static str {
    match self {
      Self::One => "||",
      Self::ZeroOrOne => "o|",
      Self::OneOrMore => "|<",
      Self::ZeroOrMore => "o<",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "one" | "1" => Some(Self::One),
      "zero_or_one" | "0..1" => Some(Self::ZeroOrOne),
      "one_or_more" | "1..*" => Some(Self::OneOrMore),
      "zero_or_more" | "0..*" => Some(Self::ZeroOrMore),
      _ => None,
    }
  }
}

fn default_true() -> bool {
  true
}

fn is_true(v: &bool) -> bool {
  *v
}

/// Crow's-foot relationship connecting two ER entities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ErRelation {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub id: Option<String>,
  pub from: String,
  pub to: String,
  #[serde(default, skip_serializing_if = "is_default_cardinality_one")]
  pub from_card: Cardinality,
  #[serde(
    default = "default_zero_or_more",
    skip_serializing_if = "is_default_cardinality_zero_or_more"
  )]
  pub to_card: Cardinality,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub label: Option<String>,
  #[serde(default = "default_true", skip_serializing_if = "is_true")]
  pub identifying: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub from_side: Option<Side>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub to_side: Option<Side>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub corridor: Option<Corridor>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub color: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub animated: Option<bool>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub line_style: Option<EdgeLineStyle>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub start_marker: Option<EdgeMarker>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub end_marker: Option<EdgeMarker>,
}

// ============================================================================
// 3.7 State Machine Diagram (`state`)
// ============================================================================

/// UML finite state machine diagram (`kind: "state"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct StateDiagram {
  #[serde(default, skip_serializing_if = "is_default_flow_direction")]
  pub direction: FlowDirection,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub regions: Vec<StateRegion>,
  pub states: Vec<StateNode>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub transitions: Vec<StateTransition>,
}

/// Composite parent state / orthogonal region enclosing nested child states.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct StateRegion {
  pub id: String,
  pub title: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub parent: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
}

/// UML state or pseudostate node kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum StateKind {
  Initial,
  Final,
  #[default]
  Normal,
  Choice,
  ForkJoin,
}

impl StateKind {
  /// All UML state & pseudostate node kinds in display order.
  pub const ALL: [Self; 5] = [
    Self::Initial,
    Self::Normal,
    Self::Choice,
    Self::ForkJoin,
    Self::Final,
  ];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Initial => "initial",
      Self::Final => "final",
      Self::Normal => "normal",
      Self::Choice => "choice",
      Self::ForkJoin => "fork_join",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Initial => "Initial (●)",
      Self::Final => "Final (◉)",
      Self::Normal => "State",
      Self::Choice => "Choice (◇)",
      Self::ForkJoin => "Fork / Join (▬)",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "initial" => Some(Self::Initial),
      "final" => Some(Self::Final),
      "normal" => Some(Self::Normal),
      "choice" => Some(Self::Choice),
      "fork_join" => Some(Self::ForkJoin),
      _ => None,
    }
  }
}

fn is_default_state_kind(k: &StateKind) -> bool {
  *k == StateKind::Normal
}

/// State or pseudostate inside a state machine diagram.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct StateNode {
  pub id: String,
  pub label: String,
  #[serde(default, skip_serializing_if = "is_default_state_kind")]
  pub kind: StateKind,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub region: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub entry_action: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub exit_action: Option<String>,
}

/// Directed state transition supporting UML `event [guard] / action` triggers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct StateTransition {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub id: Option<String>,
  pub from: String,
  pub to: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub event: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub guard: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub action: Option<String>,
  #[serde(default, skip_serializing_if = "is_default_edge_kind")]
  pub kind: EdgeKind,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub from_side: Option<Side>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub to_side: Option<Side>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub corridor: Option<Corridor>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub color: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub animated: Option<bool>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub line_style: Option<EdgeLineStyle>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub start_marker: Option<EdgeMarker>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub end_marker: Option<EdgeMarker>,
}

impl StateTransition {
  /// Formats canonical UML transition text: `event [guard] / action`.
  #[must_use]
  pub fn formatted_label(&self) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(ev) = self.event.as_deref().filter(|s| !s.trim().is_empty()) {
      parts.push(ev.trim().to_owned());
    }
    if let Some(g) = self.guard.as_deref().filter(|s| !s.trim().is_empty()) {
      let trimmed = g.trim();
      if trimmed.starts_with('[') && trimmed.ends_with(']') {
        parts.push(trimmed.to_owned());
      } else {
        parts.push(format!("[{trimmed}]"));
      }
    }
    if let Some(act) = self.action.as_deref().filter(|s| !s.trim().is_empty()) {
      parts.push(format!("/ {}", act.trim()));
    }
    if parts.is_empty() {
      None
    } else {
      Some(parts.join(" "))
    }
  }
}

// ============================================================================
// 3.8 C4 Software Architecture Model (`c4`)
// ============================================================================

/// Abstraction zoom level of a C4 software architecture diagram.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum C4Level {
  Context,
  #[default]
  Container,
  Component,
}

impl C4Level {
  /// All 3 core C4 zoom levels in architectural top-down order.
  pub const ALL: [Self; 3] = [Self::Context, Self::Container, Self::Component];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Context => "context",
      Self::Container => "container",
      Self::Component => "component",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Context => "System Context",
      Self::Container => "Container",
      Self::Component => "Component",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "context" | "c4context" => Some(Self::Context),
      "container" | "c4container" => Some(Self::Container),
      "component" | "c4component" => Some(Self::Component),
      _ => None,
    }
  }
}

fn is_default_c4_level(l: &C4Level) -> bool {
  *l == C4Level::Container
}

/// Semantic scope kind for a dashed C4 boundary frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum C4BoundaryKind {
  Enterprise,
  #[default]
  System,
  Container,
  Boundary,
}

impl C4BoundaryKind {
  pub const ALL: [Self; 4] = [
    Self::Enterprise,
    Self::System,
    Self::Container,
    Self::Boundary,
  ];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Enterprise => "enterprise",
      Self::System => "system",
      Self::Container => "container",
      Self::Boundary => "boundary",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Enterprise => "Enterprise",
      Self::System => "Software System",
      Self::Container => "Container",
      Self::Boundary => "Boundary",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "enterprise" => Some(Self::Enterprise),
      "system" | "software_system" => Some(Self::System),
      "container" => Some(Self::Container),
      "boundary" => Some(Self::Boundary),
      _ => None,
    }
  }
}

fn is_default_c4_boundary_kind(k: &C4BoundaryKind) -> bool {
  *k == C4BoundaryKind::System
}

/// Dashed scope boundary enclosing C4 elements or nested boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct C4Boundary {
  pub id: String,
  pub title: String,
  #[serde(default, skip_serializing_if = "is_default_c4_boundary_kind")]
  pub kind: C4BoundaryKind,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub parent: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
}

/// Semantic architectural element kind in a C4 diagram.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum C4ElementKind {
  Person,
  ExternalPerson,
  System,
  ExternalSystem,
  #[default]
  Container,
  Component,
  Database,
  Queue,
}

impl C4ElementKind {
  /// All 8 C4 architectural element kinds in Studio display order.
  pub const ALL: [Self; 8] = [
    Self::Person,
    Self::ExternalPerson,
    Self::System,
    Self::ExternalSystem,
    Self::Container,
    Self::Component,
    Self::Database,
    Self::Queue,
  ];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Person => "person",
      Self::ExternalPerson => "external_person",
      Self::System => "system",
      Self::ExternalSystem => "external_system",
      Self::Container => "container",
      Self::Component => "component",
      Self::Database => "database",
      Self::Queue => "queue",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Person => "Person",
      Self::ExternalPerson => "External Person",
      Self::System => "Software System",
      Self::ExternalSystem => "External System",
      Self::Container => "Container",
      Self::Component => "Component",
      Self::Database => "Database",
      Self::Queue => "Queue",
    }
  }

  /// Whether this kind inherently represents an external actor or external system.
  #[must_use]
  pub const fn is_external_kind(self) -> bool {
    matches!(self, Self::ExternalPerson | Self::ExternalSystem)
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "person" => Some(Self::Person),
      "external_person" | "person_ext" => Some(Self::ExternalPerson),
      "system" | "software_system" => Some(Self::System),
      "external_system" | "system_ext" => Some(Self::ExternalSystem),
      "container" => Some(Self::Container),
      "component" => Some(Self::Component),
      "database" | "db" => Some(Self::Database),
      "queue" | "broker" => Some(Self::Queue),
      _ => None,
    }
  }
}

fn is_default_c4_element_kind(k: &C4ElementKind) -> bool {
  *k == C4ElementKind::Container
}

/// Architectural node inside a C4 diagram (Person, System, Container, Component, Database, or Queue).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct C4Element {
  pub id: String,
  pub name: String,
  #[serde(default, skip_serializing_if = "is_default_c4_element_kind")]
  pub kind: C4ElementKind,
  /// Optional built-in pure-SVG tech-stack vector icon identifier (e.g. `"rust"`, `"postgres"`, `"kafka"`, `"kubernetes"`, `"llm"`).
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub icon: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub technology: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub description: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub boundary: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "is_false")]
  pub external: bool,
}

impl C4Element {
  /// Returns `true` when this element represents an external actor, system, or datastore.
  #[must_use]
  pub const fn is_external(&self) -> bool {
    self.external || self.kind.is_external_kind()
  }

  /// Formats the C4 bracket tag: `[Kind: Technology]` or `[Kind]`.
  #[must_use]
  pub fn formatted_tag(&self) -> String {
    let base = if self.external && !self.kind.is_external_kind() {
      match self.kind {
        C4ElementKind::Person => "External Person",
        C4ElementKind::System => "External System",
        C4ElementKind::Container => "External Container",
        C4ElementKind::Component => "External Component",
        C4ElementKind::Database => "External Database",
        C4ElementKind::Queue => "External Queue",
        C4ElementKind::ExternalPerson => "External Person",
        C4ElementKind::ExternalSystem => "External System",
      }
    } else {
      self.kind.label()
    };
    match self
      .technology
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      Some(tech) => format!("[{base}: {tech}]"),
      None => format!("[{base}]"),
    }
  }
}

/// Directed relationship between two C4 elements with optional protocol/transport tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct C4Relation {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub id: Option<String>,
  pub from: String,
  pub to: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub label: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub technology: Option<String>,
  #[serde(default, skip_serializing_if = "is_default_edge_kind")]
  pub kind: EdgeKind,
  #[serde(default, skip_serializing_if = "is_false")]
  pub bidirectional: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub from_side: Option<Side>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub to_side: Option<Side>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub corridor: Option<Corridor>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub color: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub animated: Option<bool>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub line_style: Option<EdgeLineStyle>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub start_marker: Option<EdgeMarker>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub end_marker: Option<EdgeMarker>,
}

impl C4Relation {
  /// Formats the canonical C4 relation pill label: `label [technology]`.
  #[must_use]
  pub fn formatted_label(&self) -> Option<String> {
    let lbl = self
      .label
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty());
    let tech = self
      .technology
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty());
    match (lbl, tech) {
      (Some(l), Some(t)) => Some(format!("{l} [{t}]")),
      (Some(l), None) => Some(l.to_owned()),
      (None, Some(t)) => Some(format!("[{t}]")),
      (None, None) => None,
    }
  }
}

/// C4 Software Architecture Model diagram (`kind: "c4"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct C4Diagram {
  #[serde(default, skip_serializing_if = "is_default_c4_level")]
  pub level: C4Level,
  #[serde(default, skip_serializing_if = "is_default_flow_direction")]
  pub direction: FlowDirection,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub boundaries: Vec<C4Boundary>,
  pub elements: Vec<C4Element>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub relations: Vec<C4Relation>,
}

// ============================================================================
// 3.9 Publication-Grade Gantt / Engineering Roadmap (`gantt`)
// ============================================================================

/// Scale / tick granularity hint for a Gantt chart time axis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum GanttTickUnit {
  #[default]
  Auto,
  Day,
  Week,
  Month,
  Quarter,
}

impl GanttTickUnit {
  /// All supported time-axis tick granularities in display order.
  pub const ALL: [Self; 5] = [
    Self::Auto,
    Self::Day,
    Self::Week,
    Self::Month,
    Self::Quarter,
  ];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Auto => "auto",
      Self::Day => "day",
      Self::Week => "week",
      Self::Month => "month",
      Self::Quarter => "quarter",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Auto => "Auto",
      Self::Day => "Day",
      Self::Week => "Week",
      Self::Month => "Month",
      Self::Quarter => "Quarter",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "auto" => Some(Self::Auto),
      "day" | "days" => Some(Self::Day),
      "week" | "weeks" => Some(Self::Week),
      "month" | "months" => Some(Self::Month),
      "quarter" | "quarters" => Some(Self::Quarter),
      _ => None,
    }
  }
}

fn is_default_gantt_tick_unit(u: &GanttTickUnit) -> bool {
  *u == GanttTickUnit::Auto
}

/// Lifecycle status of a Gantt task bar or milestone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum GanttTaskStatus {
  #[default]
  Planned,
  Active,
  Done,
  Critical,
  Milestone,
}

impl GanttTaskStatus {
  /// All 5 Gantt task statuses in Studio display order.
  pub const ALL: [Self; 5] = [
    Self::Planned,
    Self::Active,
    Self::Done,
    Self::Critical,
    Self::Milestone,
  ];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Planned => "planned",
      Self::Active => "active",
      Self::Done => "done",
      Self::Critical => "critical",
      Self::Milestone => "milestone",
    }
  }

  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Planned => "Planned",
      Self::Active => "Active",
      Self::Done => "Done",
      Self::Critical => "Critical",
      Self::Milestone => "Milestone",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "planned" | "normal" | "todo" => Some(Self::Planned),
      "active" | "in_progress" => Some(Self::Active),
      "done" | "complete" | "completed" => Some(Self::Done),
      "critical" | "crit" => Some(Self::Critical),
      "milestone" => Some(Self::Milestone),
      _ => None,
    }
  }
}

fn is_default_gantt_task_status(s: &GanttTaskStatus) -> bool {
  *s == GanttTaskStatus::Planned
}

/// Horizontal swimlane grouping related tasks in a Gantt roadmap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct GanttSection {
  pub id: String,
  pub title: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
}

/// Single task bar or milestone diamond placed along the Gantt timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct GanttTask {
  pub id: String,
  pub label: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub section: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub start: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub end: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub duration: Option<String>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub after: Vec<String>,
  #[serde(default, skip_serializing_if = "is_default_gantt_task_status")]
  pub status: GanttTaskStatus,
  /// Optional completion percentage (`0..=100`).
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub progress: Option<u8>,
  /// Optional owner / team / release tag shown beside or inside the bar.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub owner: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
}

/// Optional explicit dependency connector between two Gantt tasks with full inline styling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct GanttDependency {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub id: Option<String>,
  pub from: String,
  pub to: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub label: Option<String>,
  #[serde(default, skip_serializing_if = "is_default_edge_kind")]
  pub kind: EdgeKind,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub tone: Option<Tone>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub color: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub animated: Option<bool>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub line_style: Option<EdgeLineStyle>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub start_marker: Option<EdgeMarker>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub end_marker: Option<EdgeMarker>,
}

/// Unified dependency edge combining explicit `dependencies` and deduplicated `task.after` links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveGanttEdge {
  pub key: String,
  pub from: String,
  pub to: String,
  pub explicit_index: Option<usize>,
  pub label: Option<String>,
  pub kind: EdgeKind,
  pub tone: Option<Tone>,
  pub color: Option<String>,
  pub animated: Option<bool>,
  pub line_style: Option<EdgeLineStyle>,
  pub start_marker: Option<EdgeMarker>,
  pub end_marker: Option<EdgeMarker>,
}

/// Publication-grade Gantt chart / engineering roadmap (`kind: "gantt"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct GanttDiagram {
  /// Optional vertical today / reference date baseline (`YYYY-MM-DD`).
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub today: Option<String>,
  /// Time-axis tick granularity (`auto` picks day/week/month/quarter by total span).
  #[serde(default, skip_serializing_if = "is_default_gantt_tick_unit")]
  pub tick_unit: GanttTickUnit,
  /// Optional horizontal swimlanes grouping tasks vertically.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub sections: Vec<GanttSection>,
  /// Ordered tasks and milestones placed along the timeline.
  pub tasks: Vec<GanttTask>,
  /// Optional explicit dependency connectors (supplementing or styling `task.after` links).
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub dependencies: Vec<GanttDependency>,
}

impl GanttDiagram {
  /// Returns the canonical deduplicated list of dependency edges shared across
  /// validation, override indexing, layout routing, and Studio editing.
  #[must_use]
  pub fn effective_dependencies(&self) -> Vec<EffectiveGanttEdge> {
    let mut out = Vec::new();
    let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
    let mut explicit_pairs: HashSet<(String, String)> = HashSet::new();

    for (idx, dep) in self.dependencies.iter().enumerate() {
      let occ = if dep.id.is_some() {
        0
      } else {
        let entry = pair_counts
          .entry((dep.from.clone(), dep.to.clone()))
          .or_insert(0);
        let cur = *entry;
        *entry += 1;
        cur
      };
      explicit_pairs.insert((dep.from.clone(), dep.to.clone()));
      out.push(EffectiveGanttEdge {
        key: deterministic_edge_key(dep.id.as_deref(), &dep.from, &dep.to, occ),
        from: dep.from.clone(),
        to: dep.to.clone(),
        explicit_index: Some(idx),
        label: dep.label.clone(),
        kind: dep.kind,
        tone: dep.tone,
        color: dep.color.clone(),
        animated: dep.animated,
        line_style: dep.line_style,
        start_marker: dep.start_marker,
        end_marker: dep.end_marker,
      });
    }

    let mut seen_after: HashSet<(String, String)> = HashSet::new();
    for task in &self.tasks {
      for pred in &task.after {
        let pair = (pred.clone(), task.id.clone());
        if explicit_pairs.contains(&pair) || !seen_after.insert(pair.clone()) {
          continue;
        }
        let entry = pair_counts.entry(pair).or_insert(0);
        let occ = *entry;
        *entry += 1;
        out.push(EffectiveGanttEdge {
          key: deterministic_edge_key(None, pred, &task.id, occ),
          from: pred.clone(),
          to: task.id.clone(),
          explicit_index: None,
          label: None,
          kind: EdgeKind::Normal,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
    }

    out
  }
}
