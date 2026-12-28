//! Structured diagnostic types shared by IR validation and geometric linting.

use serde::{Deserialize, Serialize};

/// Severity of a validation or geometric lint diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Severity {
  Error,
  Warning,
}

/// Canonical diagnostic codes defined by `ir-spec-v0.1` section 4 plus Stage 16
/// AI semantic quality lint checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DiagnosticCode {
  IrSyntaxError,
  DuplicateId,
  UnknownRef,
  GroupCycle,
  EmptyDiagram,
  TextOverflow,
  NodeOverlap,
  EdgeThroughNode,
  LabelCollision,
  SubgraphBoundaryViolation,
  ForbiddenToken,
  MissingGlyph,
  AspectRatioOutOfRange,
  RoutingFallback,
  OrphanOverride,
  DisconnectedNode,
  DuplicateEdge,
  IncompleteDecision,
  UnusedParticipant,
  PlaceholderText,
  HighEdgeCrossings,
}

/// A single actionable diagnostic entry returned to humans, CLI callers, and AI agents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Diagnostic {
  pub code: DiagnosticCode,
  pub severity: Severity,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub target_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub line: Option<usize>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub column: Option<usize>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub field_path: Option<String>,
  pub message: String,
  pub suggestion: String,
}

impl Diagnostic {
  /// Constructs an error diagnostic.
  #[must_use]
  pub fn error(
    code: DiagnosticCode,
    target_id: Option<String>,
    message: impl Into<String>,
    suggestion: impl Into<String>,
  ) -> Self {
    Self {
      code,
      severity: Severity::Error,
      target_id,
      line: None,
      column: None,
      field_path: None,
      message: message.into(),
      suggestion: suggestion.into(),
    }
  }

  /// Constructs a warning diagnostic.
  #[must_use]
  pub fn warning(
    code: DiagnosticCode,
    target_id: Option<String>,
    message: impl Into<String>,
    suggestion: impl Into<String>,
  ) -> Self {
    Self {
      code,
      severity: Severity::Warning,
      target_id,
      line: None,
      column: None,
      field_path: None,
      message: message.into(),
      suggestion: suggestion.into(),
    }
  }

  /// Attaches a 1-based source line and optional 1-based column to this diagnostic.
  #[must_use]
  pub fn with_location(mut self, line: usize, column: Option<usize>) -> Self {
    self.line = (line > 0).then_some(line);
    self.column = column.filter(|&c| c > 0);
    self
  }

  /// Attaches a dot/bracket field path (e.g. `diagram.nodes[1].shape`) to this diagnostic.
  #[must_use]
  pub fn with_field_path(mut self, field_path: impl Into<String>) -> Self {
    let path = field_path.into();
    if !path.is_empty() {
      self.field_path = Some(path);
    }
    self
  }
}

/// Quantitative diagram summary attached to a validation report.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ValidationMetrics {
  pub node_count: usize,
  pub edge_count: usize,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub canvas_width: Option<u32>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub canvas_height: Option<u32>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub aspect_ratio: Option<f64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub crossings: Option<usize>,
}

/// Compact group/layer/boundary overview inside [`ValidationSummary`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SummaryGroup {
  pub id: String,
  pub label: String,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub node_ids: Vec<String>,
}

/// Compact deterministic topology summary enabling AI agents and humans to verify
/// structural completeness (diagram kind, groupings, declared IDs, disconnected
/// nodes, and primary flow chain) without re-parsing the full IR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ValidationSummary {
  pub kind: String,
  pub title: String,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub groups: Vec<SummaryGroup>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub node_ids: Vec<String>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub disconnected_node_ids: Vec<String>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub main_path: Vec<String>,
}

/// Machine-readable report returned by IR validation, geometric linting, CLI `validate`, and MCP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ValidationReport {
  pub ok: bool,
  pub error_count: usize,
  pub warning_count: usize,
  pub metrics: ValidationMetrics,
  pub diagnostics: Vec<Diagnostic>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub summary: Option<ValidationSummary>,
}

impl ValidationReport {
  /// Assembles a report from diagnostics and metrics, computing counts and `ok`.
  #[must_use]
  pub fn from_parts(diagnostics: Vec<Diagnostic>, metrics: ValidationMetrics) -> Self {
    let error_count = diagnostics
      .iter()
      .filter(|d| d.severity == Severity::Error)
      .count();
    let warning_count = diagnostics
      .iter()
      .filter(|d| d.severity == Severity::Warning)
      .count();
    Self {
      ok: error_count == 0,
      error_count,
      warning_count,
      metrics,
      diagnostics,
      summary: None,
    }
  }

  /// Attaches a compact topology summary to this validation report.
  #[must_use]
  pub fn with_summary(mut self, summary: ValidationSummary) -> Self {
    self.summary = Some(summary);
    self
  }
}
