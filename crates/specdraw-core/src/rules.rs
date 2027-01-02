//! Declarative lightweight architecture compliance rules (`specdraw check-rules`).
//!
//! Evaluates repository-level topology assertions defined in `specdraw.toml`
//! (`[rules]`, `[[rules.forbid_edge]]`, `[[rules.allow_only_edges]]`,
//! `[[rules.max_fan_out_rule]]`, `[[rules.require_group_rule]]`) uniformly across
//! native `.specdraw` IR v1.0 documents and all 11 external code/schema/infra
//! importers (Terraform, GitHub Actions, Kubernetes, Docker Compose, SQL, Prisma,
//! Cargo, OpenAPI, Protobuf, GraphQL, Mermaid).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::config::ConfigError;
#[cfg(not(target_arch = "wasm32"))]
use crate::config::PROJECT_CONFIG_FILE;
use crate::ir::{
  Diagram, DiagramKind, Document, EdgeKind, MindmapNode, SeqEvent, deterministic_edge_key,
};

/// Severity of an architecture compliance rule violation.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleSeverity {
  #[default]
  Error,
  Warning,
}

impl RuleSeverity {
  /// Canonical lowercase identifier (`error` or `warning`).
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Error => "error",
      Self::Warning => "warning",
    }
  }

  /// Parses `error` or `warning` (case-insensitive).
  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "error" | "err" => Some(Self::Error),
      "warning" | "warn" => Some(Self::Warning),
      _ => None,
    }
  }
}

/// Machine-readable diagnostic code identifying the violated architecture rule kind.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RuleCode {
  ForbidEdge,
  AllowOnlyEdges,
  ForbidCycles,
  RequireGroup,
  MaxFanOut,
  MaxFanIn,
}

impl RuleCode {
  /// Canonical `SCREAMING_SNAKE_CASE` code string.
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::ForbidEdge => "FORBID_EDGE",
      Self::AllowOnlyEdges => "ALLOW_ONLY_EDGES",
      Self::ForbidCycles => "FORBID_CYCLES",
      Self::RequireGroup => "REQUIRE_GROUP",
      Self::MaxFanOut => "MAX_FAN_OUT",
      Self::MaxFanIn => "MAX_FAN_IN",
    }
  }
}

/// Forbids edges from any node matching `from` to any node matching `to`.
///
/// Selectors accept `group:<glob>`, `node:<glob>`, or a bare `<glob>` matching
/// either node ID/label or owning layer/group/boundary/package/section ID/title.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForbidEdgeRule {
  pub id: String,
  pub from: String,
  pub to: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub reason: Option<String>,
  #[serde(default)]
  pub severity: RuleSeverity,
  /// When `true`, also flags indirect paths `from -> ... -> to` across intermediate nodes.
  #[serde(default)]
  pub transitive: bool,
  /// Optional filter restricting the rule to specific edge kinds (`main`, `normal`, `dashed`, `error`).
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub edge_kinds: Vec<EdgeKind>,
}

impl ForbidEdgeRule {
  /// Creates a direct forbidden-edge rule with default `Error` severity.
  #[must_use]
  pub fn new(id: impl Into<String>, from: impl Into<String>, to: impl Into<String>) -> Self {
    Self {
      id: id.into(),
      from: from.into(),
      to: to.into(),
      reason: None,
      severity: RuleSeverity::Error,
      transitive: false,
      edge_kinds: Vec::new(),
    }
  }

  /// Attaches a human-readable architectural rationale.
  #[must_use]
  pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
    self.reason = Some(reason.into());
    self
  }

  /// Sets rule severity (`Error` or `Warning`).
  #[must_use]
  pub fn with_severity(mut self, severity: RuleSeverity) -> Self {
    self.severity = severity;
    self
  }

  /// Enables or disables transitive path detection (`from -> ... -> to`).
  #[must_use]
  pub fn with_transitive(mut self, transitive: bool) -> Self {
    self.transitive = transitive;
    self
  }
}

/// Restricts outgoing dependencies from `from` so targets must match at least one `to` selector.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowOnlyEdgesRule {
  pub id: String,
  pub from: String,
  pub to: Vec<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub reason: Option<String>,
  #[serde(default)]
  pub severity: RuleSeverity,
  /// When `true` (default), edges staying within the same group as the source node are allowed.
  #[serde(default = "default_true")]
  pub allow_same_group: bool,
}

impl AllowOnlyEdgesRule {
  /// Creates an allow-list rule restricting outgoing targets from `from`.
  #[must_use]
  pub fn new<I, S>(id: impl Into<String>, from: impl Into<String>, to: I) -> Self
  where
    I: IntoIterator<Item = S>,
    S: Into<String>,
  {
    Self {
      id: id.into(),
      from: from.into(),
      to: to.into_iter().map(Into::into).collect(),
      reason: None,
      severity: RuleSeverity::Error,
      allow_same_group: true,
    }
  }

  /// Attaches a human-readable architectural rationale.
  #[must_use]
  pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
    self.reason = Some(reason.into());
    self
  }
}

/// Scoped fan-out threshold rule limiting outgoing unique targets on matching nodes.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaxFanOutRule {
  pub id: String,
  pub target: String,
  pub max: usize,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub reason: Option<String>,
  #[serde(default)]
  pub severity: RuleSeverity,
}

impl MaxFanOutRule {
  /// Creates a targeted `max_fan_out` rule.
  #[must_use]
  pub fn new(id: impl Into<String>, target: impl Into<String>, max: usize) -> Self {
    Self {
      id: id.into(),
      target: target.into(),
      max,
      reason: None,
      severity: RuleSeverity::Error,
    }
  }
}

/// Scoped group membership assertion requiring matching nodes to belong to one of `allowed_groups`.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequireGroupRule {
  pub id: String,
  pub target: String,
  /// Optional whitelist of allowed group IDs/titles (supports globs). When empty, any group suffices.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub allowed_groups: Vec<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub reason: Option<String>,
  #[serde(default)]
  pub severity: RuleSeverity,
}

impl RequireGroupRule {
  /// Creates a targeted `require_group` rule.
  #[must_use]
  pub fn new(id: impl Into<String>, target: impl Into<String>) -> Self {
    Self {
      id: id.into(),
      target: target.into(),
      allowed_groups: Vec::new(),
      reason: None,
      severity: RuleSeverity::Error,
    }
  }

  /// Restricts matching nodes to the given group ID/title glob patterns.
  #[must_use]
  pub fn with_allowed_groups<I, S>(mut self, groups: I) -> Self
  where
    I: IntoIterator<Item = S>,
    S: Into<String>,
  {
    self.allowed_groups = groups.into_iter().map(Into::into).collect();
    self
  }
}

/// Declarative repository architecture rules parsed from `specdraw.toml` `[rules]` sections.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesConfig {
  /// Forbid directed cycles of length >= 2 (`A -> B -> A`, etc.).
  #[serde(default)]
  pub forbid_cycles: bool,
  /// Also flag self-loop edges (`A -> A`) when `forbid_cycles` is enabled (default: `false`).
  #[serde(default)]
  pub forbid_self_loops: bool,
  /// Require every non-container node (excluding `require_group_ignore`) to belong to a group/layer.
  #[serde(default)]
  pub require_group: bool,
  /// Optional node selectors exempted from global `require_group`.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub require_group_ignore: Vec<String>,
  /// Optional global cap on outgoing unique targets per node.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub max_fan_out: Option<usize>,
  /// Optional global cap on incoming unique sources per node.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub max_fan_in: Option<usize>,
  /// Forbidden cross-layer / cross-group / node-to-node edge assertions.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub forbid_edge: Vec<ForbidEdgeRule>,
  /// Dependency-direction allow-list assertions.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub allow_only_edges: Vec<AllowOnlyEdgesRule>,
  /// Per-selector fan-out cap assertions.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub max_fan_out_rule: Vec<MaxFanOutRule>,
  /// Per-selector group membership assertions.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub require_group_rule: Vec<RequireGroupRule>,
}

/// Loaded [`RulesConfig`] paired with its canonical source file path.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedRulesConfig {
  pub path: PathBuf,
  pub rules: RulesConfig,
}

/// Single deterministic rule violation emitted by [`check_rules`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleViolation {
  pub rule_id: String,
  pub code: RuleCode,
  pub severity: RuleSeverity,
  pub message: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub reason: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub source_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub target_id: Option<String>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub path: Vec<String>,
}

/// Structured machine-readable report returned by [`check_rules`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesReport {
  pub ok: bool,
  pub rules_evaluated: usize,
  pub error_count: usize,
  pub warning_count: usize,
  pub diagram_kind: DiagramKind,
  pub node_count: usize,
  pub edge_count: usize,
  pub violations: Vec<RuleViolation>,
}

impl RulesConfig {
  /// Returns `true` when no compliance rules are configured.
  #[must_use]
  pub fn is_empty(&self) -> bool {
    self.rule_count() == 0
  }

  /// Counts the total number of active declarative rules in this configuration.
  #[must_use]
  pub fn rule_count(&self) -> usize {
    usize::from(self.forbid_cycles)
      + usize::from(self.require_group)
      + usize::from(self.max_fan_out.is_some())
      + usize::from(self.max_fan_in.is_some())
      + self.forbid_edge.len()
      + self.allow_only_edges.len()
      + self.max_fan_out_rule.len()
      + self.require_group_rule.len()
  }

  /// Parses `[rules]` and `[[rules.*]]` sections from a `specdraw.toml` (or standalone rules TOML)
  /// string with exact 1-based line diagnostics. Non-rule `specdraw.toml` sections are ignored.
  pub fn parse_toml(input: &str, source_label: &str) -> Result<Self, ConfigError> {
    parse_rules_toml(input, source_label)
  }

  /// Loads and parses architecture rules from an explicit TOML file path.
  #[cfg(not(target_arch = "wasm32"))]
  pub fn from_file(path: &Path) -> Result<LoadedRulesConfig, ConfigError> {
    let raw = fs::read_to_string(path).map_err(|source| ConfigError::Io {
      path: path.to_path_buf(),
      source,
    })?;
    let label = path.display().to_string();
    let rules = Self::parse_toml(&raw, &label)?;
    let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    Ok(LoadedRulesConfig { path: abs, rules })
  }

  /// Discovers the nearest `specdraw.toml` walking upward from `start_dir` (bounded by `.git`)
  /// and parses its `[rules]` sections.
  #[cfg(not(target_arch = "wasm32"))]
  pub fn discover(start_dir: &Path) -> Result<Option<LoadedRulesConfig>, ConfigError> {
    let mut cur = if start_dir.is_file() {
      start_dir
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
    } else {
      start_dir.to_path_buf()
    };

    loop {
      let candidate = cur.join(PROJECT_CONFIG_FILE);
      if candidate.is_file() {
        return Self::from_file(&candidate).map(Some);
      }
      if cur.join(".git").exists() {
        break;
      }
      let Some(parent) = cur.parent() else {
        break;
      };
      if parent == cur {
        break;
      }
      cur = parent.to_path_buf();
    }
    Ok(None)
  }
}

impl RulesReport {
  /// Returns `true` when zero errors exist (and zero warnings when `strict` is `true`).
  #[must_use]
  pub const fn passed(&self, strict: bool) -> bool {
    self.error_count == 0 && (!strict || self.warning_count == 0)
  }

  /// Formats a human-readable terminal summary.
  #[must_use]
  pub fn format_text(&self) -> String {
    let mut out = String::new();
    if self.violations.is_empty() {
      let _ = writeln!(
        out,
        "PASS: {} rule(s) checked across {} node(s) and {} edge(s) (0 violations).",
        self.rules_evaluated, self.node_count, self.edge_count
      );
      return out;
    }

    let _ = writeln!(
      out,
      "FAIL: {} error(s), {} warning(s) across {} rule(s) ({} node(s), {} edge(s)):",
      self.error_count, self.warning_count, self.rules_evaluated, self.node_count, self.edge_count
    );
    for v in &self.violations {
      let _ = writeln!(
        out,
        "  [{}] {} ({}): {}",
        v.severity.as_str().to_uppercase(),
        v.code.as_str(),
        v.rule_id,
        v.message
      );
      if let Some(reason) = &v.reason {
        let _ = writeln!(out, "    reason: {reason}");
      }
    }
    out
  }

  /// Formats a compact GitHub-flavored Markdown violation list.
  #[must_use]
  pub fn format_markdown(&self) -> String {
    let mut out = String::new();
    if self.violations.is_empty() {
      let _ = writeln!(
        out,
        "All **{}** architecture rule(s) passed ({} nodes, {} edges).",
        self.rules_evaluated, self.node_count, self.edge_count
      );
      return out;
    }
    for v in &self.violations {
      let sev = if v.severity == RuleSeverity::Error {
        "ERROR"
      } else {
        "WARN"
      };
      let reason_suffix = v
        .reason
        .as_deref()
        .map(|r| format!(" — _{r}_"))
        .unwrap_or_default();
      let _ = writeln!(
        out,
        "- **[{sev}] `{}` (`{}`)**: {}{reason_suffix}",
        v.code.as_str(),
        v.rule_id,
        v.message
      );
    }
    out
  }
}

fn default_true() -> bool {
  true
}

// ============================================================================
// Zero-Dependency TOML Rules Parser
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveSection {
  Other,
  Rules,
  ForbidEdge(usize),
  AllowOnlyEdges(usize),
  MaxFanOutRule(usize),
  RequireGroupRule(usize),
}

/// Validates and parses all `[rules]` / `[[rules.*]]` blocks in a TOML file.
pub(crate) fn parse_rules_toml(
  input: &str,
  source_label: &str,
) -> Result<RulesConfig, ConfigError> {
  let mut cfg = RulesConfig::default();
  let mut active = ActiveSection::Other;

  for (idx, raw_line) in input.lines().enumerate() {
    let line_no = idx + 1;
    let stripped = strip_toml_comment(raw_line, source_label, line_no)?;
    let line = stripped.trim();
    if line.is_empty() {
      continue;
    }

    if line.starts_with("[[") {
      if !line.ends_with("]]") {
        return Err(parse_err(
          source_label,
          line_no,
          "unclosed TOML array-of-tables header (expected `]]`)".to_owned(),
        ));
      }
      let header = line[2..line.len() - 2].trim();
      match header {
        "rules.forbid_edge" => {
          let rule_idx = cfg.forbid_edge.len();
          cfg.forbid_edge.push(ForbidEdgeRule {
            id: format!("forbid-edge-{}", rule_idx + 1),
            ..ForbidEdgeRule::default()
          });
          active = ActiveSection::ForbidEdge(rule_idx);
        }
        "rules.allow_only_edges" => {
          let rule_idx = cfg.allow_only_edges.len();
          cfg.allow_only_edges.push(AllowOnlyEdgesRule {
            id: format!("allow-only-edges-{}", rule_idx + 1),
            allow_same_group: true,
            ..AllowOnlyEdgesRule::default()
          });
          active = ActiveSection::AllowOnlyEdges(rule_idx);
        }
        "rules.max_fan_out_rule" | "rules.max_fan_out" => {
          let rule_idx = cfg.max_fan_out_rule.len();
          cfg.max_fan_out_rule.push(MaxFanOutRule {
            id: format!("max-fan-out-{}", rule_idx + 1),
            ..MaxFanOutRule::default()
          });
          active = ActiveSection::MaxFanOutRule(rule_idx);
        }
        "rules.require_group_rule" | "rules.require_group" => {
          let rule_idx = cfg.require_group_rule.len();
          cfg.require_group_rule.push(RequireGroupRule {
            id: format!("require-group-{}", rule_idx + 1),
            ..RequireGroupRule::default()
          });
          active = ActiveSection::RequireGroupRule(rule_idx);
        }
        other if other.starts_with("rules.") => {
          return Err(parse_err(
            source_label,
            line_no,
            format!(
              "unknown rules table `[[{other}]]`; expected `[[rules.forbid_edge]]`, `[[rules.allow_only_edges]]`, `[[rules.max_fan_out_rule]]`, or `[[rules.require_group_rule]]`"
            ),
          ));
        }
        _ => {
          active = ActiveSection::Other;
        }
      }
      continue;
    }

    if line.starts_with('[') {
      if !line.ends_with(']') {
        return Err(parse_err(
          source_label,
          line_no,
          "unclosed TOML section header (expected `]`)".to_owned(),
        ));
      }
      let header = line[1..line.len() - 1].trim();
      active = if header == "rules" {
        ActiveSection::Rules
      } else {
        ActiveSection::Other
      };
      continue;
    }

    if active == ActiveSection::Other {
      continue;
    }

    let Some((raw_key, raw_val)) = line.split_once('=') else {
      return Err(parse_err(
        source_label,
        line_no,
        "expected `key = value` assignment inside `[rules]` section".to_owned(),
      ));
    };
    let key = raw_key.trim();
    let val = raw_val.trim();
    if key.is_empty() || val.is_empty() {
      return Err(parse_err(
        source_label,
        line_no,
        "both key and value must be non-empty in `key = value`".to_owned(),
      ));
    }

    apply_rule_kv(&mut cfg, active, key, val, source_label, line_no)?;
  }

  validate_parsed_rules(&cfg, source_label)?;
  Ok(cfg)
}

fn validate_parsed_rules(cfg: &RulesConfig, source_label: &str) -> Result<(), ConfigError> {
  for rule in &cfg.forbid_edge {
    if rule.from.trim().is_empty() || rule.to.trim().is_empty() {
      return Err(parse_err(
        source_label,
        1,
        format!(
          "[[rules.forbid_edge]] '{}' must define non-empty `from` and `to` selectors",
          rule.id
        ),
      ));
    }
  }
  for rule in &cfg.allow_only_edges {
    if rule.from.trim().is_empty() || rule.to.is_empty() {
      return Err(parse_err(
        source_label,
        1,
        format!(
          "[[rules.allow_only_edges]] '{}' must define non-empty `from` and `to` list",
          rule.id
        ),
      ));
    }
  }
  for rule in &cfg.max_fan_out_rule {
    if rule.target.trim().is_empty() {
      return Err(parse_err(
        source_label,
        1,
        format!(
          "[[rules.max_fan_out_rule]] '{}' must define a non-empty `target` selector",
          rule.id
        ),
      ));
    }
  }
  for rule in &cfg.require_group_rule {
    if rule.target.trim().is_empty() {
      return Err(parse_err(
        source_label,
        1,
        format!(
          "[[rules.require_group_rule]] '{}' must define a non-empty `target` selector",
          rule.id
        ),
      ));
    }
  }
  Ok(())
}

fn apply_rule_kv(
  cfg: &mut RulesConfig,
  active: ActiveSection,
  key: &str,
  val: &str,
  path: &str,
  line: usize,
) -> Result<(), ConfigError> {
  match active {
    ActiveSection::Other => Ok(()),
    ActiveSection::Rules => match key {
      "forbid_cycles" => {
        cfg.forbid_cycles = parse_bool(val, path, line)?;
        Ok(())
      }
      "forbid_self_loops" => {
        cfg.forbid_self_loops = parse_bool(val, path, line)?;
        Ok(())
      }
      "require_group" => {
        cfg.require_group = parse_bool(val, path, line)?;
        Ok(())
      }
      "require_group_ignore" => {
        cfg.require_group_ignore = parse_string_list(val, path, line)?;
        Ok(())
      }
      "max_fan_out" => {
        cfg.max_fan_out = Some(parse_usize(val, path, line)?);
        Ok(())
      }
      "max_fan_in" => {
        cfg.max_fan_in = Some(parse_usize(val, path, line)?);
        Ok(())
      }
      other => Err(parse_err(
        path,
        line,
        format!("unknown config key `rules.{other}`"),
      )),
    },
    ActiveSection::ForbidEdge(idx) => {
      let Some(rule) = cfg.forbid_edge.get_mut(idx) else {
        return Ok(());
      };
      match key {
        "id" => rule.id = parse_string(val, path, line)?,
        "from" => rule.from = parse_string(val, path, line)?,
        "to" => rule.to = parse_string(val, path, line)?,
        "reason" => rule.reason = Some(parse_string(val, path, line)?),
        "severity" => {
          let s = parse_string(val, path, line)?;
          rule.severity = RuleSeverity::parse(&s).ok_or_else(|| {
            parse_err(
              path,
              line,
              format!("invalid severity '{s}'; expected `error` or `warning`"),
            )
          })?;
        }
        "transitive" => rule.transitive = parse_bool(val, path, line)?,
        "edge_kinds" => {
          let items = parse_string_list(val, path, line)?;
          let mut parsed = Vec::with_capacity(items.len());
          for item in items {
            let ek = EdgeKind::parse(&item).ok_or_else(|| {
              parse_err(
                path,
                line,
                format!("invalid edge kind '{item}'; expected main, normal, dashed, or error"),
              )
            })?;
            parsed.push(ek);
          }
          rule.edge_kinds = parsed;
        }
        other => {
          return Err(parse_err(
            path,
            line,
            format!("unknown key `{other}` in `[[rules.forbid_edge]]`"),
          ));
        }
      }
      Ok(())
    }
    ActiveSection::AllowOnlyEdges(idx) => {
      let Some(rule) = cfg.allow_only_edges.get_mut(idx) else {
        return Ok(());
      };
      match key {
        "id" => rule.id = parse_string(val, path, line)?,
        "from" => rule.from = parse_string(val, path, line)?,
        "to" => rule.to = parse_string_list(val, path, line)?,
        "reason" => rule.reason = Some(parse_string(val, path, line)?),
        "allow_same_group" => rule.allow_same_group = parse_bool(val, path, line)?,
        "severity" => {
          let s = parse_string(val, path, line)?;
          rule.severity = RuleSeverity::parse(&s).ok_or_else(|| {
            parse_err(
              path,
              line,
              format!("invalid severity '{s}'; expected `error` or `warning`"),
            )
          })?;
        }
        other => {
          return Err(parse_err(
            path,
            line,
            format!("unknown key `{other}` in `[[rules.allow_only_edges]]`"),
          ));
        }
      }
      Ok(())
    }
    ActiveSection::MaxFanOutRule(idx) => {
      let Some(rule) = cfg.max_fan_out_rule.get_mut(idx) else {
        return Ok(());
      };
      match key {
        "id" => rule.id = parse_string(val, path, line)?,
        "target" => rule.target = parse_string(val, path, line)?,
        "max" => rule.max = parse_usize(val, path, line)?,
        "reason" => rule.reason = Some(parse_string(val, path, line)?),
        "severity" => {
          let s = parse_string(val, path, line)?;
          rule.severity = RuleSeverity::parse(&s).ok_or_else(|| {
            parse_err(
              path,
              line,
              format!("invalid severity '{s}'; expected `error` or `warning`"),
            )
          })?;
        }
        other => {
          return Err(parse_err(
            path,
            line,
            format!("unknown key `{other}` in `[[rules.max_fan_out_rule]]`"),
          ));
        }
      }
      Ok(())
    }
    ActiveSection::RequireGroupRule(idx) => {
      let Some(rule) = cfg.require_group_rule.get_mut(idx) else {
        return Ok(());
      };
      match key {
        "id" => rule.id = parse_string(val, path, line)?,
        "target" => rule.target = parse_string(val, path, line)?,
        "allowed_groups" => rule.allowed_groups = parse_string_list(val, path, line)?,
        "reason" => rule.reason = Some(parse_string(val, path, line)?),
        "severity" => {
          let s = parse_string(val, path, line)?;
          rule.severity = RuleSeverity::parse(&s).ok_or_else(|| {
            parse_err(
              path,
              line,
              format!("invalid severity '{s}'; expected `error` or `warning`"),
            )
          })?;
        }
        other => {
          return Err(parse_err(
            path,
            line,
            format!("unknown key `{other}` in `[[rules.require_group_rule]]`"),
          ));
        }
      }
      Ok(())
    }
  }
}

fn parse_err(path: &str, line: usize, message: String) -> ConfigError {
  ConfigError::Parse {
    path: path.to_owned(),
    line,
    message,
  }
}

fn strip_toml_comment<'a>(
  line: &'a str,
  path: &str,
  line_no: usize,
) -> Result<&'a str, ConfigError> {
  let mut in_double = false;
  let mut in_single = false;
  let mut escaped = false;
  for (byte_idx, ch) in line.char_indices() {
    if in_double {
      if escaped {
        escaped = false;
      } else if ch == '\\' {
        escaped = true;
      } else if ch == '"' {
        in_double = false;
      }
    } else if in_single {
      if ch == '\'' {
        in_single = false;
      }
    } else {
      match ch {
        '"' => in_double = true,
        '\'' => in_single = true,
        '#' => return Ok(&line[..byte_idx]),
        _ => {}
      }
    }
  }
  if in_double || in_single {
    return Err(parse_err(
      path,
      line_no,
      "unterminated string literal".to_owned(),
    ));
  }
  Ok(line)
}

fn parse_string(raw: &str, path: &str, line: usize) -> Result<String, ConfigError> {
  let trimmed = raw.trim();
  if let Some(inner) = trimmed
    .strip_prefix('\'')
    .and_then(|s| s.strip_suffix('\''))
  {
    return Ok(inner.to_owned());
  }
  let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
    return Err(parse_err(
      path,
      line,
      format!("expected quoted string, found `{trimmed}`"),
    ));
  };
  let mut out = String::with_capacity(inner.len());
  let mut chars = inner.chars();
  while let Some(ch) = chars.next() {
    if ch == '\\' {
      let Some(esc) = chars.next() else {
        return Err(parse_err(
          path,
          line,
          "trailing backslash in string literal".to_owned(),
        ));
      };
      match esc {
        '"' => out.push('"'),
        '\\' => out.push('\\'),
        'n' => out.push('\n'),
        't' => out.push('\t'),
        'r' => out.push('\r'),
        other => {
          return Err(parse_err(
            path,
            line,
            format!("unsupported escape sequence `\\{other}`"),
          ));
        }
      }
    } else {
      out.push(ch);
    }
  }
  Ok(out)
}

fn parse_bool(raw: &str, path: &str, line: usize) -> Result<bool, ConfigError> {
  match raw.trim() {
    "true" => Ok(true),
    "false" => Ok(false),
    other => Err(parse_err(
      path,
      line,
      format!("expected boolean (`true` or `false`), found `{other}`"),
    )),
  }
}

fn parse_usize(raw: &str, path: &str, line: usize) -> Result<usize, ConfigError> {
  raw.trim().parse::<usize>().map_err(|_| {
    parse_err(
      path,
      line,
      format!("expected non-negative integer, found `{}`", raw.trim()),
    )
  })
}

fn parse_string_list(raw: &str, path: &str, line: usize) -> Result<Vec<String>, ConfigError> {
  let trimmed = raw.trim();
  if !trimmed.starts_with('[') {
    return Ok(vec![parse_string(trimmed, path, line)?]);
  }
  let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
    return Err(parse_err(
      path,
      line,
      "unclosed TOML array (expected `]`)".to_owned(),
    ));
  };
  let mut items = Vec::new();
  let mut start = 0usize;
  let mut in_double = false;
  let mut in_single = false;
  let mut escaped = false;
  for (byte_idx, ch) in inner.char_indices() {
    if in_double {
      if escaped {
        escaped = false;
      } else if ch == '\\' {
        escaped = true;
      } else if ch == '"' {
        in_double = false;
      }
    } else if in_single {
      if ch == '\'' {
        in_single = false;
      }
    } else {
      match ch {
        '"' => in_double = true,
        '\'' => in_single = true,
        ',' => {
          let part = inner[start..byte_idx].trim();
          if !part.is_empty() {
            items.push(parse_string(part, path, line)?);
          }
          start = byte_idx + 1;
        }
        _ => {}
      }
    }
  }
  let tail = inner[start..].trim();
  if !tail.is_empty() {
    items.push(parse_string(tail, path, line)?);
  }
  Ok(items)
}

// ============================================================================
// Unified Graph Model & Selector Glob Matcher
// ============================================================================

#[derive(Debug, Clone)]
struct RuleNode {
  id: String,
  label: String,
  group_id: Option<String>,
  group_title: Option<String>,
  is_container: bool,
}

#[derive(Debug, Clone)]
struct RuleEdge {
  key: String,
  from: String,
  to: String,
  kind: EdgeKind,
}

#[derive(Debug, Default)]
struct RuleGraph {
  nodes: Vec<RuleNode>,
  edges: Vec<RuleEdge>,
}

fn single_line(s: &str) -> String {
  s.replace(['\n', '\r'], " ")
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ")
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

fn extract_rule_graph(doc: &Document) -> RuleGraph {
  let mut graph = RuleGraph::default();
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();

  match &doc.diagram {
    Diagram::Arch(arch) => {
      for layer in &arch.layers {
        let gtitle = single_line(&layer.name);
        for n in &layer.nodes {
          graph.nodes.push(RuleNode {
            id: n.id.clone(),
            label: single_line(&n.title),
            group_id: Some(layer.id.clone()),
            group_title: Some(gtitle.clone()),
            is_container: !n.enclose.is_empty(),
          });
        }
      }
      for e in &arch.edges {
        let key = alloc_edge_key(e.id.as_deref(), &e.from, &e.to, &mut pair_counts);
        graph.edges.push(RuleEdge {
          key,
          from: e.from.clone(),
          to: e.to.clone(),
          kind: e.kind,
        });
      }
    }
    Diagram::C4(c4) => {
      let group_titles: HashMap<&str, String> = c4
        .boundaries
        .iter()
        .map(|b| (b.id.as_str(), single_line(&b.title)))
        .collect();
      for el in &c4.elements {
        graph.nodes.push(RuleNode {
          id: el.id.clone(),
          label: single_line(&el.name),
          group_id: el.boundary.clone(),
          group_title: el
            .boundary
            .as_deref()
            .and_then(|g| group_titles.get(g).cloned()),
          is_container: false,
        });
      }
      for rel in &c4.relations {
        let key = alloc_edge_key(rel.id.as_deref(), &rel.from, &rel.to, &mut pair_counts);
        graph.edges.push(RuleEdge {
          key,
          from: rel.from.clone(),
          to: rel.to.clone(),
          kind: rel.kind,
        });
      }
    }
    Diagram::Flowchart(flow) => {
      let group_titles: HashMap<&str, String> = flow
        .groups
        .iter()
        .map(|g| (g.id.as_str(), single_line(&g.title)))
        .collect();
      for n in &flow.nodes {
        graph.nodes.push(RuleNode {
          id: n.id.clone(),
          label: single_line(&n.label),
          group_id: n.group.clone(),
          group_title: n
            .group
            .as_deref()
            .and_then(|g| group_titles.get(g).cloned()),
          is_container: false,
        });
      }
      for e in &flow.edges {
        let key = alloc_edge_key(e.id.as_deref(), &e.from, &e.to, &mut pair_counts);
        graph.edges.push(RuleEdge {
          key,
          from: e.from.clone(),
          to: e.to.clone(),
          kind: e.kind,
        });
      }
    }
    Diagram::Class(cls) => {
      let group_titles: HashMap<&str, String> = cls
        .packages
        .iter()
        .map(|p| (p.id.as_str(), single_line(&p.title)))
        .collect();
      for c in &cls.classes {
        graph.nodes.push(RuleNode {
          id: c.id.clone(),
          label: single_line(&c.name),
          group_id: c.package.clone(),
          group_title: c
            .package
            .as_deref()
            .and_then(|g| group_titles.get(g).cloned()),
          is_container: false,
        });
      }
      for r in &cls.relations {
        let key = alloc_edge_key(r.id.as_deref(), &r.from, &r.to, &mut pair_counts);
        graph.edges.push(RuleEdge {
          key,
          from: r.from.clone(),
          to: r.to.clone(),
          kind: EdgeKind::Normal,
        });
      }
    }
    Diagram::Er(er) => {
      let group_titles: HashMap<&str, String> = er
        .groups
        .iter()
        .map(|g| (g.id.as_str(), single_line(&g.title)))
        .collect();
      for ent in &er.entities {
        graph.nodes.push(RuleNode {
          id: ent.id.clone(),
          label: single_line(&ent.name),
          group_id: ent.group.clone(),
          group_title: ent
            .group
            .as_deref()
            .and_then(|g| group_titles.get(g).cloned()),
          is_container: false,
        });
      }
      for r in &er.relations {
        let key = alloc_edge_key(r.id.as_deref(), &r.from, &r.to, &mut pair_counts);
        graph.edges.push(RuleEdge {
          key,
          from: r.from.clone(),
          to: r.to.clone(),
          kind: if r.identifying {
            EdgeKind::Main
          } else {
            EdgeKind::Normal
          },
        });
      }
    }
    Diagram::State(st) => {
      let group_titles: HashMap<&str, String> = st
        .regions
        .iter()
        .map(|r| (r.id.as_str(), single_line(&r.title)))
        .collect();
      for s in &st.states {
        graph.nodes.push(RuleNode {
          id: s.id.clone(),
          label: single_line(&s.label),
          group_id: s.region.clone(),
          group_title: s
            .region
            .as_deref()
            .and_then(|g| group_titles.get(g).cloned()),
          is_container: false,
        });
      }
      for tr in &st.transitions {
        let key = alloc_edge_key(tr.id.as_deref(), &tr.from, &tr.to, &mut pair_counts);
        graph.edges.push(RuleEdge {
          key,
          from: tr.from.clone(),
          to: tr.to.clone(),
          kind: tr.kind,
        });
      }
    }
    Diagram::Mindmap(mm) => {
      collect_mindmap_graph(&mm.root, None, &mut graph, &mut pair_counts);
      for rel in &mm.relations {
        let key = alloc_edge_key(rel.id.as_deref(), &rel.from, &rel.to, &mut pair_counts);
        graph.edges.push(RuleEdge {
          key,
          from: rel.from.clone(),
          to: rel.to.clone(),
          kind: rel.kind,
        });
      }
    }
    Diagram::Sequence(seq) => {
      for p in &seq.participants {
        graph.nodes.push(RuleNode {
          id: p.id.clone(),
          label: single_line(&p.label),
          group_id: None,
          group_title: None,
          is_container: false,
        });
      }
      collect_seq_edges(&seq.events, &mut graph.edges, &mut pair_counts);
    }
    Diagram::Gantt(gantt) => {
      let group_titles: HashMap<&str, String> = gantt
        .sections
        .iter()
        .map(|s| (s.id.as_str(), single_line(&s.title)))
        .collect();
      for t in &gantt.tasks {
        graph.nodes.push(RuleNode {
          id: t.id.clone(),
          label: single_line(&t.label),
          group_id: t.section.clone(),
          group_title: t
            .section
            .as_deref()
            .and_then(|g| group_titles.get(g).cloned()),
          is_container: false,
        });
      }
      for dep in gantt.effective_dependencies() {
        graph.edges.push(RuleEdge {
          key: dep.key,
          from: dep.from,
          to: dep.to,
          kind: dep.kind,
        });
      }
    }
  }

  graph
}

fn collect_mindmap_graph(
  node: &MindmapNode,
  parent: Option<&str>,
  graph: &mut RuleGraph,
  pair_counts: &mut HashMap<(String, String), usize>,
) {
  graph.nodes.push(RuleNode {
    id: node.id.clone(),
    label: single_line(&node.title),
    group_id: parent.map(ToOwned::to_owned),
    group_title: None,
    is_container: false,
  });
  if let Some(pid) = parent {
    let key = alloc_edge_key(None, pid, &node.id, pair_counts);
    graph.edges.push(RuleEdge {
      key,
      from: pid.to_owned(),
      to: node.id.clone(),
      kind: EdgeKind::Normal,
    });
  }
  for c in &node.children {
    collect_mindmap_graph(c, Some(&node.id), graph, pair_counts);
  }
}

fn collect_seq_edges(
  events: &[SeqEvent],
  edges: &mut Vec<RuleEdge>,
  pair_counts: &mut HashMap<(String, String), usize>,
) {
  for ev in events {
    match ev {
      SeqEvent::Message(msg) => {
        let key = alloc_edge_key(msg.id.as_deref(), &msg.from, &msg.to, pair_counts);
        edges.push(RuleEdge {
          key,
          from: msg.from.clone(),
          to: msg.to.clone(),
          kind: EdgeKind::Normal,
        });
      }
      SeqEvent::Group(grp) => {
        collect_seq_edges(&grp.events, edges, pair_counts);
        for br in &grp.else_branches {
          collect_seq_edges(&br.events, edges, pair_counts);
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
}

fn matches_selector(node: &RuleNode, raw_selector: &str) -> bool {
  let sel = raw_selector.trim();
  if sel.is_empty() {
    return false;
  }
  if let Some(pat) = sel
    .strip_prefix("group:")
    .or_else(|| sel.strip_prefix("layer:"))
  {
    return node
      .group_id
      .as_deref()
      .is_some_and(|g| glob_match_ci(pat, g))
      || node
        .group_title
        .as_deref()
        .is_some_and(|t| glob_match_ci(pat, t));
  }
  if let Some(pat) = sel.strip_prefix("node:") {
    return glob_match_ci(pat, &node.id) || glob_match_ci(pat, &node.label);
  }
  glob_match_ci(sel, &node.id)
    || glob_match_ci(sel, &node.label)
    || node
      .group_id
      .as_deref()
      .is_some_and(|g| glob_match_ci(sel, g))
    || node
      .group_title
      .as_deref()
      .is_some_and(|t| glob_match_ci(sel, t))
}

fn glob_match_ci(pattern: &str, text: &str) -> bool {
  let p: Vec<char> = pattern.trim().to_ascii_lowercase().chars().collect();
  let t: Vec<char> = text.trim().to_ascii_lowercase().chars().collect();
  let (mut pi, mut ti) = (0usize, 0usize);
  let mut star_idx: Option<usize> = None;
  let mut match_idx = 0usize;

  while ti < t.len() {
    if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
      pi += 1;
      ti += 1;
    } else if pi < p.len() && p[pi] == '*' {
      star_idx = Some(pi);
      match_idx = ti;
      pi += 1;
    } else if let Some(s_idx) = star_idx {
      pi = s_idx + 1;
      match_idx += 1;
      ti = match_idx;
    } else {
      return false;
    }
  }

  while pi < p.len() && p[pi] == '*' {
    pi += 1;
  }
  pi == p.len()
}

// ============================================================================
// Rule Evaluation Engine
// ============================================================================

/// Evaluates all configured architectural compliance assertions in `rules` against `doc`.
#[must_use]
pub fn check_rules(doc: &Document, rules: &RulesConfig) -> RulesReport {
  let graph = extract_rule_graph(doc);
  let node_map: HashMap<&str, &RuleNode> = graph.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
  let mut violations: Vec<RuleViolation> = Vec::new();

  // 1. `[[rules.forbid_edge]]`
  for rule in &rules.forbid_edge {
    if rule.transitive {
      check_forbid_edge_transitive(&graph, &node_map, rule, &mut violations);
    } else {
      for edge in &graph.edges {
        if !rule.edge_kinds.is_empty() && !rule.edge_kinds.contains(&edge.kind) {
          continue;
        }
        let (Some(src), Some(dst)) = (
          node_map.get(edge.from.as_str()),
          node_map.get(edge.to.as_str()),
        ) else {
          continue;
        };
        if matches_selector(src, &rule.from) && matches_selector(dst, &rule.to) {
          violations.push(RuleViolation {
            rule_id: rule.id.clone(),
            code: RuleCode::ForbidEdge,
            severity: rule.severity,
            message: format!(
              "Forbidden edge '{}' ({} -> {}) matches '{}' -> '{}'",
              edge.key, src.id, dst.id, rule.from, rule.to
            ),
            reason: rule.reason.clone(),
            source_id: Some(src.id.clone()),
            target_id: Some(dst.id.clone()),
            path: vec![src.id.clone(), dst.id.clone()],
          });
        }
      }
    }
  }

  // 2. `[[rules.allow_only_edges]]`
  for rule in &rules.allow_only_edges {
    for edge in &graph.edges {
      let (Some(src), Some(dst)) = (
        node_map.get(edge.from.as_str()),
        node_map.get(edge.to.as_str()),
      ) else {
        continue;
      };
      if !matches_selector(src, &rule.from) {
        continue;
      }
      if src.id == dst.id {
        continue;
      }
      if rule.allow_same_group && src.group_id.is_some() && src.group_id == dst.group_id {
        continue;
      }
      let allowed = rule.to.iter().any(|sel| matches_selector(dst, sel));
      if !allowed {
        violations.push(RuleViolation {
          rule_id: rule.id.clone(),
          code: RuleCode::AllowOnlyEdges,
          severity: rule.severity,
          message: format!(
            "Disallowed dependency '{}' ({} -> {}): '{}' may only depend on [{}]",
            edge.key,
            src.id,
            dst.id,
            rule.from,
            rule.to.join(", ")
          ),
          reason: rule.reason.clone(),
          source_id: Some(src.id.clone()),
          target_id: Some(dst.id.clone()),
          path: vec![src.id.clone(), dst.id.clone()],
        });
      }
    }
  }

  // 3. `forbid_cycles = true`
  if rules.forbid_cycles {
    check_forbid_cycles(&graph, rules.forbid_self_loops, &mut violations);
  }

  // 4. `require_group = true` + `[[rules.require_group_rule]]`
  if rules.require_group {
    for node in &graph.nodes {
      if node.is_container {
        continue;
      }
      if rules
        .require_group_ignore
        .iter()
        .any(|pat| matches_selector(node, pat))
      {
        continue;
      }
      if node.group_id.is_none() {
        violations.push(RuleViolation {
          rule_id: "require-group".to_owned(),
          code: RuleCode::RequireGroup,
          severity: RuleSeverity::Error,
          message: format!(
            "Node '{}' ({}) is not assigned to any layer, group, boundary, package, or section",
            node.id, node.label
          ),
          reason: Some(
            "All architectural components must belong to an explicit logical group".to_owned(),
          ),
          source_id: Some(node.id.clone()),
          target_id: None,
          path: vec![node.id.clone()],
        });
      }
    }
  }

  for rule in &rules.require_group_rule {
    for node in &graph.nodes {
      if node.is_container || !matches_selector(node, &rule.target) {
        continue;
      }
      let ok = match node.group_id.as_deref() {
        None => false,
        Some(gid) => {
          rule.allowed_groups.is_empty()
            || rule.allowed_groups.iter().any(|pat| {
              glob_match_ci(pat, gid)
                || node
                  .group_title
                  .as_deref()
                  .is_some_and(|t| glob_match_ci(pat, t))
            })
        }
      };
      if !ok {
        let actual = node.group_id.as_deref().unwrap_or("<ungrouped>");
        let expect_msg = if rule.allowed_groups.is_empty() {
          "an explicit group".to_owned()
        } else {
          format!("one of [{}]", rule.allowed_groups.join(", "))
        };
        violations.push(RuleViolation {
          rule_id: rule.id.clone(),
          code: RuleCode::RequireGroup,
          severity: rule.severity,
          message: format!(
            "Node '{}' ({}) is in group '{actual}', expected {expect_msg}",
            node.id, node.label
          ),
          reason: rule.reason.clone(),
          source_id: Some(node.id.clone()),
          target_id: None,
          path: vec![node.id.clone()],
        });
      }
    }
  }

  // 5. `max_fan_out` & `max_fan_in` (unique neighbors excluding self-loops)
  let mut out_neighbors: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
  let mut in_neighbors: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
  for edge in &graph.edges {
    if edge.from != edge.to {
      out_neighbors
        .entry(edge.from.as_str())
        .or_default()
        .insert(edge.to.as_str());
      in_neighbors
        .entry(edge.to.as_str())
        .or_default()
        .insert(edge.from.as_str());
    }
  }

  if let Some(max_out) = rules.max_fan_out {
    for node in &graph.nodes {
      if node.is_container {
        continue;
      }
      if let Some(targets) = out_neighbors.get(node.id.as_str())
        && targets.len() > max_out
      {
        let target_list: Vec<&str> = targets.iter().copied().collect();
        violations.push(RuleViolation {
          rule_id: "max-fan-out".to_owned(),
          code: RuleCode::MaxFanOut,
          severity: RuleSeverity::Error,
          message: format!(
            "Node '{}' ({}) has fan-out {} exceeding max_fan_out={} (targets: {})",
            node.id,
            node.label,
            targets.len(),
            max_out,
            target_list.join(", ")
          ),
          reason: Some(
            "Excessive outgoing coupling indicates a god-service or missing facade".to_owned(),
          ),
          source_id: Some(node.id.clone()),
          target_id: None,
          path: vec![node.id.clone()],
        });
      }
    }
  }

  for rule in &rules.max_fan_out_rule {
    for node in &graph.nodes {
      if node.is_container || !matches_selector(node, &rule.target) {
        continue;
      }
      if let Some(targets) = out_neighbors.get(node.id.as_str())
        && targets.len() > rule.max
      {
        let target_list: Vec<&str> = targets.iter().copied().collect();
        violations.push(RuleViolation {
          rule_id: rule.id.clone(),
          code: RuleCode::MaxFanOut,
          severity: rule.severity,
          message: format!(
            "Node '{}' ({}) has fan-out {} exceeding max={} (targets: {})",
            node.id,
            node.label,
            targets.len(),
            rule.max,
            target_list.join(", ")
          ),
          reason: rule.reason.clone(),
          source_id: Some(node.id.clone()),
          target_id: None,
          path: vec![node.id.clone()],
        });
      }
    }
  }

  if let Some(max_in) = rules.max_fan_in {
    for node in &graph.nodes {
      if node.is_container {
        continue;
      }
      if let Some(sources) = in_neighbors.get(node.id.as_str())
        && sources.len() > max_in
      {
        let source_list: Vec<&str> = sources.iter().copied().collect();
        violations.push(RuleViolation {
          rule_id: "max-fan-in".to_owned(),
          code: RuleCode::MaxFanIn,
          severity: RuleSeverity::Error,
          message: format!(
            "Node '{}' ({}) has fan-in {} exceeding max_fan_in={} (callers: {})",
            node.id,
            node.label,
            sources.len(),
            max_in,
            source_list.join(", ")
          ),
          reason: Some(
            "Excessive incoming dependencies indicate a tight shared bottleneck".to_owned(),
          ),
          source_id: None,
          target_id: Some(node.id.clone()),
          path: vec![node.id.clone()],
        });
      }
    }
  }

  let error_count = violations
    .iter()
    .filter(|v| v.severity == RuleSeverity::Error)
    .count();
  let warning_count = violations
    .iter()
    .filter(|v| v.severity == RuleSeverity::Warning)
    .count();

  RulesReport {
    ok: error_count == 0,
    rules_evaluated: rules.rule_count(),
    error_count,
    warning_count,
    diagram_kind: doc.kind(),
    node_count: graph.nodes.len(),
    edge_count: graph.edges.len(),
    violations,
  }
}

fn check_forbid_edge_transitive(
  graph: &RuleGraph,
  node_map: &HashMap<&str, &RuleNode>,
  rule: &ForbidEdgeRule,
  violations: &mut Vec<RuleViolation>,
) {
  let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
  for edge in &graph.edges {
    if !rule.edge_kinds.is_empty() && !rule.edge_kinds.contains(&edge.kind) {
      continue;
    }
    adj
      .entry(edge.from.as_str())
      .or_default()
      .push(edge.to.as_str());
  }
  for list in adj.values_mut() {
    list.sort_unstable();
    list.dedup();
  }

  for start in &graph.nodes {
    if !matches_selector(start, &rule.from) {
      continue;
    }
    let mut visited: HashSet<&str> = HashSet::new();
    let mut parent: HashMap<&str, &str> = HashMap::new();
    let mut queue: VecDeque<&str> = VecDeque::new();
    visited.insert(start.id.as_str());
    queue.push_back(start.id.as_str());

    let mut reported_targets: BTreeSet<&str> = BTreeSet::new();
    while let Some(cur) = queue.pop_front() {
      let Some(neighbors) = adj.get(cur) else {
        continue;
      };
      for &next in neighbors {
        if let Some(dst) = node_map.get(next)
          && next != start.id.as_str()
          && matches_selector(dst, &rule.to)
          && reported_targets.insert(next)
        {
          let mut path = vec![next.to_owned()];
          let mut back = cur;
          path.push(back.to_owned());
          while let Some(&p) = parent.get(back) {
            path.push(p.to_owned());
            back = p;
          }
          path.reverse();
          violations.push(RuleViolation {
            rule_id: rule.id.clone(),
            code: RuleCode::ForbidEdge,
            severity: rule.severity,
            message: format!(
              "Forbidden transitive dependency path ({}) matches '{}' -> '{}'",
              path.join(" -> "),
              rule.from,
              rule.to
            ),
            reason: rule.reason.clone(),
            source_id: Some(start.id.clone()),
            target_id: Some(dst.id.clone()),
            path,
          });
        }
        if visited.insert(next) {
          parent.insert(next, cur);
          queue.push_back(next);
        }
      }
    }
  }
}

fn check_forbid_cycles(
  graph: &RuleGraph,
  forbid_self_loops: bool,
  violations: &mut Vec<RuleViolation>,
) {
  let mut adj: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
  for node in &graph.nodes {
    adj.entry(node.id.as_str()).or_default();
  }

  let mut reported_self: BTreeSet<&str> = BTreeSet::new();
  for edge in &graph.edges {
    if edge.from == edge.to {
      if forbid_self_loops && reported_self.insert(edge.from.as_str()) {
        violations.push(RuleViolation {
          rule_id: "forbid-cycles".to_owned(),
          code: RuleCode::ForbidCycles,
          severity: RuleSeverity::Error,
          message: format!("Self-loop dependency detected on node '{}'", edge.from),
          reason: Some("Dependency graph must be acyclic".to_owned()),
          source_id: Some(edge.from.clone()),
          target_id: Some(edge.to.clone()),
          path: vec![edge.from.clone(), edge.to.clone()],
        });
      }
      continue;
    }
    adj
      .entry(edge.from.as_str())
      .or_default()
      .insert(edge.to.as_str());
  }

  // Deterministic Tarjan strongly connected components (captures every cyclic SCC cleanly).
  struct TarjanState<'a> {
    index: usize,
    indices: HashMap<&'a str, usize>,
    lowlink: HashMap<&'a str, usize>,
    on_stack: HashSet<&'a str>,
    stack: Vec<&'a str>,
    sccs: Vec<Vec<&'a str>>,
  }

  fn strongconnect<'a>(
    v: &'a str,
    adj: &BTreeMap<&'a str, BTreeSet<&'a str>>,
    st: &mut TarjanState<'a>,
  ) {
    st.indices.insert(v, st.index);
    st.lowlink.insert(v, st.index);
    st.index += 1;
    st.stack.push(v);
    st.on_stack.insert(v);

    if let Some(neighbors) = adj.get(v) {
      for &w in neighbors {
        if !st.indices.contains_key(w) {
          strongconnect(w, adj, st);
          let lw = st.lowlink.get(w).copied().unwrap_or(usize::MAX);
          if let Some(lv) = st.lowlink.get_mut(v)
            && lw < *lv
          {
            *lv = lw;
          }
        } else if st.on_stack.contains(w) {
          let iw = st.indices.get(w).copied().unwrap_or(usize::MAX);
          if let Some(lv) = st.lowlink.get_mut(v)
            && iw < *lv
          {
            *lv = iw;
          }
        }
      }
    }

    if st.lowlink.get(v) == st.indices.get(v) {
      let mut comp = Vec::new();
      while let Some(w) = st.stack.pop() {
        st.on_stack.remove(w);
        comp.push(w);
        if w == v {
          break;
        }
      }
      if comp.len() >= 2 {
        comp.sort_unstable();
        st.sccs.push(comp);
      }
    }
  }

  let mut state = TarjanState {
    index: 0,
    indices: HashMap::new(),
    lowlink: HashMap::new(),
    on_stack: HashSet::new(),
    stack: Vec::new(),
    sccs: Vec::new(),
  };
  let all_keys: Vec<&str> = adj.keys().copied().collect();
  for v in all_keys {
    if !state.indices.contains_key(v) {
      strongconnect(v, &adj, &mut state);
    }
  }

  let mut sccs = state.sccs;
  sccs.sort();
  for scc in sccs {
    // Reconstruct a minimal witness cycle starting at the lexicographically smallest node in SCC.
    let scc_set: HashSet<&str> = scc.iter().copied().collect();
    let start = scc[0];
    let witness = shortest_cycle_in_scc(start, &scc_set, &adj);
    violations.push(RuleViolation {
      rule_id: "forbid-cycles".to_owned(),
      code: RuleCode::ForbidCycles,
      severity: RuleSeverity::Error,
      message: format!("Dependency cycle detected: {}", witness.join(" -> ")),
      reason: Some("Architecture dependency graph must remain acyclic".to_owned()),
      source_id: Some(start.to_owned()),
      target_id: Some(start.to_owned()),
      path: witness,
    });
  }
}

fn shortest_cycle_in_scc<'a>(
  start: &'a str,
  scc: &HashSet<&'a str>,
  adj: &BTreeMap<&'a str, BTreeSet<&'a str>>,
) -> Vec<String> {
  let mut queue: VecDeque<&'a str> = VecDeque::new();
  let mut parent: HashMap<&'a str, &'a str> = HashMap::new();
  let mut visited: HashSet<&'a str> = HashSet::new();

  if let Some(first_hops) = adj.get(start) {
    for &next in first_hops {
      if scc.contains(next) && visited.insert(next) {
        parent.insert(next, start);
        queue.push_back(next);
      }
    }
  }

  while let Some(cur) = queue.pop_front() {
    if let Some(neighbors) = adj.get(cur) {
      for &next in neighbors {
        if next == start {
          let mut path = vec![start.to_owned()];
          let mut back = cur;
          path.push(back.to_owned());
          while let Some(&p) = parent.get(back) {
            path.push(p.to_owned());
            if p == start {
              break;
            }
            back = p;
          }
          path.reverse();
          return path;
        }
        if scc.contains(next) && visited.insert(next) {
          parent.insert(next, cur);
          queue.push_back(next);
        }
      }
    }
  }

  let mut fallback: Vec<String> = scc.iter().map(|s| (*s).to_owned()).collect();
  fallback.sort();
  if let Some(first) = fallback.first().cloned() {
    fallback.push(first);
  }
  fallback
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
  use super::*;
  use crate::import::{ImportOptions, SourceFormat, import_any_source};

  #[test]
  fn parses_full_rules_toml_and_reports_exact_line_on_invalid_keys() {
    let raw = r#"
theme = "editorial-light"

[rules]
forbid_cycles = true
require_group = true
require_group_ignore = ["ext_*"]
max_fan_out = 4
max_fan_in = 6

[[rules.forbid_edge]]
id = "no-edge-to-db"
from = "group:clients"
to = "group:data"
reason = "Clients must go through compute tier"
severity = "error"
transitive = false

[[rules.allow_only_edges]]
id = "compute-outbound"
from = "group:compute"
to = ["group:data"]
allow_same_group = true
severity = "warning"

[[rules.max_fan_out_rule]]
id = "gw-cap"
target = "node:*gw*"
max = 2

[[rules.require_group_rule]]
id = "db-in-data"
target = "node:*pg*"
allowed_groups = ["data", "storage"]
"#;
    let parsed = RulesConfig::parse_toml(raw, "specdraw.toml").expect("parse rules toml");
    assert_eq!(parsed.rule_count(), 8);
    assert!(parsed.forbid_cycles);
    assert!(parsed.require_group);
    assert_eq!(parsed.require_group_ignore, vec!["ext_*"]);
    assert_eq!(parsed.max_fan_out, Some(4));
    assert_eq!(parsed.max_fan_in, Some(6));
    assert_eq!(parsed.forbid_edge.len(), 1);
    assert_eq!(parsed.forbid_edge[0].id, "no-edge-to-db");
    assert_eq!(parsed.allow_only_edges.len(), 1);
    assert_eq!(parsed.allow_only_edges[0].severity, RuleSeverity::Warning);
    assert_eq!(parsed.max_fan_out_rule.len(), 1);
    assert_eq!(parsed.require_group_rule.len(), 1);

    // Reverse check: invalid key inside [rules] reports exact line number.
    let bad = "[rules]\nforbid_cycles = true\nunknown_rule = 123\n";
    let err = RulesConfig::parse_toml(bad, "specdraw.toml").expect_err("reject unknown key");
    assert!(err.to_string().contains("specdraw.toml:3:"));

    // Reverse check: invalid [[rules.*]] table name reports exact line number.
    let bad_tbl = "[[rules.nonexistent]]\nid = \"x\"\n";
    let err_tbl = RulesConfig::parse_toml(bad_tbl, "specdraw.toml").expect_err("reject table");
    assert!(err_tbl.to_string().contains("specdraw.toml:1:"));
  }

  #[test]
  fn forbid_edge_direct_and_transitive_red_to_green() {
    let bad_yaml = r#"
version: "1.0"
meta:
  title: "Layered Violation"
diagram:
  kind: "arch"
  layers:
    - id: "clients"
      name: "Clients"
      tone: "blue"
      nodes: [{ id: "web", title: "Web UI" }]
    - id: "compute"
      name: "Compute"
      tone: "teal"
      nodes: [{ id: "api", title: "API" }]
    - id: "data"
      name: "Data"
      tone: "purple"
      nodes: [{ id: "pg", title: "PostgreSQL" }]
  edges:
    - { from: "web", to: "api", kind: "main" }
    - { from: "api", to: "pg", kind: "main" }
    - { from: "web", to: "pg", kind: "dashed" }
"#;
    let good_yaml = bad_yaml.replace(r#"    - { from: "web", to: "pg", kind: "dashed" }"#, "");

    let rules = RulesConfig {
      forbid_edge: vec![
        ForbidEdgeRule::new("no-client-to-db", "group:clients", "group:data")
          .with_reason("Clients must call API"),
      ],
      ..RulesConfig::default()
    };

    // RED: direct bypass web -> pg fails.
    let bad_doc = Document::parse(bad_yaml).expect("parse bad");
    let red = check_rules(&bad_doc, &rules);
    assert!(!red.ok);
    assert_eq!(red.error_count, 1);
    assert_eq!(red.violations[0].code, RuleCode::ForbidEdge);
    assert_eq!(red.violations[0].source_id.as_deref(), Some("web"));
    assert_eq!(red.violations[0].target_id.as_deref(), Some("pg"));

    // GREEN: removing web -> pg passes direct rule.
    let good_doc = Document::parse(&good_yaml).expect("parse good");
    let green = check_rules(&good_doc, &rules);
    assert!(green.ok);
    assert_eq!(green.error_count, 0);

    // Transitive rule catches indirect web -> api -> pg path too!
    let trans_rules = RulesConfig {
      forbid_edge: vec![
        ForbidEdgeRule::new("no-transitive-db", "group:clients", "group:data")
          .with_transitive(true),
      ],
      ..RulesConfig::default()
    };
    let trans_red = check_rules(&good_doc, &trans_rules);
    assert!(!trans_red.ok);
    assert_eq!(trans_red.violations[0].path, vec!["web", "api", "pg"]);
  }

  #[test]
  fn forbid_cycles_red_to_green() {
    let cyclic = r#"
version: "1.0"
meta: { title: "Cyclic Services" }
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "Auth" }
    - { id: "b", label: "Billing" }
    - { id: "c", label: "Core" }
  edges:
    - { from: "a", to: "b" }
    - { from: "b", to: "c" }
    - { from: "c", to: "a" }
"#;
    let acyclic = cyclic.replace(r#"    - { from: "c", to: "a" }"#, "");
    let rules = RulesConfig {
      forbid_cycles: true,
      ..RulesConfig::default()
    };

    let red = check_rules(&Document::parse(cyclic).expect("cyclic"), &rules);
    assert!(!red.ok);
    assert_eq!(red.violations.len(), 1);
    assert_eq!(red.violations[0].code, RuleCode::ForbidCycles);
    assert_eq!(red.violations[0].path, vec!["a", "b", "c", "a"]);

    let green = check_rules(&Document::parse(&acyclic).expect("acyclic"), &rules);
    assert!(green.ok);
    assert!(green.violations.is_empty());
  }

  #[test]
  fn require_group_and_allowed_groups_red_to_green() {
    let ungrouped = r#"
version: "1.0"
meta: { title: "Grouping Check" }
diagram:
  kind: "flowchart"
  groups:
    - { id: "core", title: "Core Services" }
    - { id: "data", title: "Data Stores" }
  nodes:
    - { id: "api", label: "API", group: "core" }
    - { id: "pg_db", label: "Postgres", group: "core" }
    - { id: "orphan", label: "Rogue Worker" }
  edges:
    - { from: "api", to: "pg_db" }
    - { from: "api", to: "orphan" }
"#;
    let fixed = r#"
version: "1.0"
meta: { title: "Grouping Check" }
diagram:
  kind: "flowchart"
  groups:
    - { id: "core", title: "Core Services" }
    - { id: "data", title: "Data Stores" }
  nodes:
    - { id: "api", label: "API", group: "core" }
    - { id: "pg_db", label: "Postgres", group: "data" }
    - { id: "orphan", label: "Rogue Worker", group: "core" }
  edges:
    - { from: "api", to: "pg_db" }
    - { from: "api", to: "orphan" }
"#;
    let rules = RulesConfig {
      require_group: true,
      require_group_rule: vec![
        RequireGroupRule::new("db-in-data", "node:*pg*").with_allowed_groups(["data"]),
      ],
      ..RulesConfig::default()
    };

    let red = check_rules(&Document::parse(ungrouped).expect("ungrouped"), &rules);
    assert!(!red.ok);
    assert_eq!(red.error_count, 2);
    assert!(
      red
        .violations
        .iter()
        .any(|v| v.source_id.as_deref() == Some("orphan"))
    );
    assert!(
      red
        .violations
        .iter()
        .any(|v| v.source_id.as_deref() == Some("pg_db"))
    );

    let green = check_rules(&Document::parse(fixed).expect("fixed"), &rules);
    assert!(green.ok);
    assert_eq!(green.error_count, 0);
  }

  #[test]
  fn max_fan_out_max_fan_in_and_allow_only_edges_red_to_green() {
    let hub_yaml = r#"
version: "1.0"
meta: { title: "Coupling Check" }
diagram:
  kind: "arch"
  layers:
    - id: "domain"
      name: "Domain"
      tone: "blue"
      nodes:
        - { id: "hub", title: "God Service" }
    - id: "infra"
      name: "Infra"
      tone: "slate"
      nodes:
        - { id: "s1", title: "S1" }
        - { id: "s2", title: "S2" }
        - { id: "s3", title: "S3" }
        - { id: "sink", title: "Shared Bottleneck" }
  edges:
    - { from: "hub", to: "s1" }
    - { from: "hub", to: "s2" }
    - { from: "hub", to: "s3" }
    - { from: "s1", to: "sink" }
    - { from: "s2", to: "sink" }
    - { from: "s3", to: "sink" }
"#;
    let slim_yaml = r#"
version: "1.0"
meta: { title: "Coupling Check" }
diagram:
  kind: "arch"
  layers:
    - id: "domain"
      name: "Domain"
      tone: "blue"
      nodes:
        - { id: "hub", title: "Clean Service" }
        - { id: "helper", title: "Domain Helper" }
    - id: "infra"
      name: "Infra"
      tone: "slate"
      nodes:
        - { id: "s1", title: "S1" }
  edges:
    - { from: "hub", to: "helper" }
"#;
    let rules = RulesConfig {
      max_fan_out: Some(2),
      max_fan_in: Some(2),
      allow_only_edges: vec![AllowOnlyEdgesRule::new(
        "domain-pure",
        "group:domain",
        ["group:domain"],
      )],
      ..RulesConfig::default()
    };

    let red = check_rules(&Document::parse(hub_yaml).expect("hub"), &rules);
    assert!(!red.ok);
    assert!(red.violations.iter().any(|v| v.code == RuleCode::MaxFanOut));
    assert!(red.violations.iter().any(|v| v.code == RuleCode::MaxFanIn));
    assert!(
      red
        .violations
        .iter()
        .any(|v| v.code == RuleCode::AllowOnlyEdges)
    );

    let green = check_rules(&Document::parse(slim_yaml).expect("slim"), &rules);
    assert!(green.ok);
    assert!(green.violations.is_empty());
  }

  #[test]
  fn rules_work_uniformly_on_imported_terraform_and_gha_and_cargo_sources() {
    // 1. Imported Terraform AWS stack: verify zero cycles and check edge-to-data direct isolation.
    let tf_src = include_str!("../../../fixtures/terraform/aws-cloud-stack.tf");
    let tf_doc = import_any_source(
      tf_src,
      Some(SourceFormat::Terraform),
      &ImportOptions::default(),
    )
    .expect("import terraform")
    .document;
    let tf_rules = RulesConfig {
      forbid_cycles: true,
      forbid_edge: vec![ForbidEdgeRule::new(
        "no-edge-to-db",
        "group:edge",
        "group:data",
      )],
      ..RulesConfig::default()
    };
    let tf_report = check_rules(&tf_doc, &tf_rules);
    assert!(
      tf_report.ok,
      "clean AWS terraform stack must pass edge->data and acyclic rules: {:?}",
      tf_report.violations
    );

    // 2. Imported GitHub Actions workflow: must be strictly acyclic!
    let gha_src = include_str!("../../../fixtures/gha/ci-cd-release.yml");
    let gha_doc = import_any_source(
      gha_src,
      Some(SourceFormat::GitHubActions),
      &ImportOptions::default(),
    )
    .expect("import gha")
    .document;
    let gha_report = check_rules(
      &gha_doc,
      &RulesConfig {
        forbid_cycles: true,
        ..RulesConfig::default()
      },
    );
    assert!(gha_report.ok);

    // 3. Imported Cargo workspace: verify `forbid_edge` catches forbidden crate dependency (RED -> GREEN).
    let cargo_bad = r#"
[workspace]
members = ["crates/core", "crates/ui"]

[package]
name = "core"
version = "0.1.0"

[dependencies]
ui = { path = "../ui" }
"#;
    let cargo_doc = import_any_source(
      cargo_bad,
      Some(SourceFormat::Cargo),
      &ImportOptions::default(),
    )
    .expect("import cargo")
    .document;
    let cargo_rules = RulesConfig {
      forbid_edge: vec![ForbidEdgeRule::new("core-no-ui", "node:core", "node:ui")],
      ..RulesConfig::default()
    };
    let cargo_red = check_rules(&cargo_doc, &cargo_rules);
    assert!(!cargo_red.ok);
    assert_eq!(cargo_red.violations[0].code, RuleCode::ForbidEdge);
  }
}
