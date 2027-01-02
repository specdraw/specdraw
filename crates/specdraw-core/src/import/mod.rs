//! One-way importers converting external diagram, schema, and code formats into
//! canonical IR v1.0 (`mermaid`, `sql`, `cargo`, `openapi`, `compose`, `prisma`,
//! `k8s`, `proto`, `graphql`) with deterministic auto-detection (`--from auto`).
//!
//! # Example
//!
//! ```
//! use specdraw_core::import::{ImportFormat, ImportOptions, import_source};
//!
//! let mmd = "flowchart TB\n  a[API Gateway] --> b[(PostgreSQL)]";
//! let result = import_source(mmd, &ImportOptions {
//!   from: ImportFormat::Auto,
//!   ..ImportOptions::default()
//! }).expect("import mermaid");
//! assert_eq!(result.document.version, "1.0");
//! assert!(result.document.validate().ok);
//! ```

pub(crate) mod cargo;
pub(crate) mod compose;
pub(crate) mod gha;
pub(crate) mod graphql;
pub(crate) mod k8s;
pub(crate) mod mermaid;
pub(crate) mod openapi;
pub(crate) mod prisma;
pub(crate) mod proto;
pub(crate) mod sql;
pub(crate) mod terraform;

use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::convert::convert_flowchart_to_arch;
use crate::ir::{DiagramKind, Document, ThemePreset};

pub use cargo::import_cargo;
pub use compose::import_compose;
pub use gha::{import_gha, looks_like_gha_workflow};
pub use graphql::import_graphql;
pub use k8s::{import_k8s, looks_like_k8s_manifest};
pub use mermaid::{
  MermaidImportOptions, MermaidImportResult, MermaidKind, import_mermaid, warning_code_histogram,
};
pub use openapi::import_openapi;
pub use prisma::import_prisma;
pub use proto::import_proto;
pub use sql::import_sql;
pub use terraform::{import_terraform, looks_like_terraform};

/// Non-fatal import diagnostic for skipped directives or degraded constructs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportWarning {
  /// 1-based source line number where the warning originated.
  pub line: usize,
  /// Machine-readable warning code.
  pub code: String,
  /// Human-readable explanation.
  pub message: String,
}

impl ImportWarning {
  /// Creates a new import warning at a 1-based line number.
  #[must_use]
  pub fn new(line: usize, code: impl Into<String>, message: impl Into<String>) -> Self {
    Self {
      line,
      code: code.into(),
      message: message.into(),
    }
  }
}

/// Fatal errors emitted when an imported source cannot be recognized or parsed.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ImportError {
  #[error("empty import input")]
  EmptyInput,
  #[error("unsupported or unrecognized diagram/source header: '{0}'")]
  UnsupportedDiagram(String),
  #[error("{}", format_unrecognized_error(.hint.as_deref()))]
  UnrecognizedFormat { hint: Option<String> },
  #[error("import parse error at line {line}: {message}")]
  ParseError { line: usize, message: String },
}

fn format_unrecognized_error(hint: Option<&str>) -> String {
  match hint {
    Some(detail) => format!(
      "could not auto-detect input format ({detail}); pass `--from mermaid|sql|cargo|openapi|compose|prisma|k8s|proto|graphql|terraform|gha` explicitly"
    ),
    None => "could not auto-detect input format; expected Mermaid, SQL DDL, Cargo.toml / `cargo metadata` JSON, OpenAPI 3.x YAML/JSON, Docker Compose YAML, Prisma Schema, Kubernetes YAML/JSON, Protobuf `.proto`, GraphQL SDL, Terraform/OpenTofu `.tf`/`.tf.json`, or GitHub Actions workflow YAML (pass `--from mermaid|sql|cargo|openapi|compose|prisma|k8s|proto|graphql|terraform|gha` explicitly)".to_owned(),
  }
}

/// Concrete source syntax recognized by SpecDraw's deterministic importers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportSourceFormat {
  Mermaid,
  Sql,
  Cargo,
  #[serde(rename = "openapi")]
  OpenApi,
  Compose,
  Prisma,
  #[serde(rename = "k8s")]
  Kubernetes,
  #[serde(rename = "proto")]
  Protobuf,
  #[serde(rename = "graphql")]
  GraphQl,
}

impl ImportSourceFormat {
  /// All concrete external import formats supported by SpecDraw.
  pub const ALL: [Self; 9] = [
    Self::Mermaid,
    Self::Sql,
    Self::Cargo,
    Self::OpenApi,
    Self::Compose,
    Self::Prisma,
    Self::Kubernetes,
    Self::Protobuf,
    Self::GraphQl,
  ];

  /// Canonical lowercase CLI/MCP identifier.
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Mermaid => "mermaid",
      Self::Sql => "sql",
      Self::Cargo => "cargo",
      Self::OpenApi => "openapi",
      Self::Compose => "compose",
      Self::Prisma => "prisma",
      Self::Kubernetes => "k8s",
      Self::Protobuf => "proto",
      Self::GraphQl => "graphql",
    }
  }

  /// Human-readable format label for UI notifications.
  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Mermaid => "Mermaid",
      Self::Sql => "SQL DDL",
      Self::Cargo => "Cargo",
      Self::OpenApi => "OpenAPI 3.x",
      Self::Compose => "Docker Compose",
      Self::Prisma => "Prisma Schema",
      Self::Kubernetes => "Kubernetes",
      Self::Protobuf => "Protobuf",
      Self::GraphQl => "GraphQL SDL",
    }
  }

  /// Parses an explicit source format identifier or common alias.
  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "mermaid" | "mmd" => Some(Self::Mermaid),
      "sql" | "ddl" => Some(Self::Sql),
      "cargo" | "cargo-metadata" | "cargo_metadata" => Some(Self::Cargo),
      "openapi" | "oas" | "swagger" => Some(Self::OpenApi),
      "compose" | "docker-compose" | "docker_compose" => Some(Self::Compose),
      "prisma" | "prisma-schema" | "prisma_schema" => Some(Self::Prisma),
      "k8s" | "kubernetes" | "kube" => Some(Self::Kubernetes),
      "proto" | "protobuf" | "grpc" => Some(Self::Protobuf),
      "graphql" | "gql" | "graphqls" => Some(Self::GraphQl),
      _ => None,
    }
  }
}

/// Requested `--from` format selector (either automatic detection or an explicit syntax).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportFormat {
  #[default]
  Auto,
  Mermaid,
  Sql,
  Cargo,
  #[serde(rename = "openapi")]
  OpenApi,
  Compose,
  Prisma,
  #[serde(rename = "k8s")]
  Kubernetes,
  #[serde(rename = "proto")]
  Protobuf,
  #[serde(rename = "graphql")]
  GraphQl,
}

impl ImportFormat {
  /// Canonical lowercase CLI/MCP identifier.
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Auto => "auto",
      Self::Mermaid => "mermaid",
      Self::Sql => "sql",
      Self::Cargo => "cargo",
      Self::OpenApi => "openapi",
      Self::Compose => "compose",
      Self::Prisma => "prisma",
      Self::Kubernetes => "k8s",
      Self::Protobuf => "proto",
      Self::GraphQl => "graphql",
    }
  }

  /// Parses `--from` values (`auto`, `mermaid`, `sql`, `cargo`, `openapi`, `compose`, `prisma`, `k8s`, `proto`, `graphql`).
  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    if raw.trim().eq_ignore_ascii_case("auto") {
      return Some(Self::Auto);
    }
    ImportSourceFormat::parse(raw).map(Self::from)
  }
}

impl From<ImportSourceFormat> for ImportFormat {
  fn from(value: ImportSourceFormat) -> Self {
    match value {
      ImportSourceFormat::Mermaid => Self::Mermaid,
      ImportSourceFormat::Sql => Self::Sql,
      ImportSourceFormat::Cargo => Self::Cargo,
      ImportSourceFormat::OpenApi => Self::OpenApi,
      ImportSourceFormat::Compose => Self::Compose,
      ImportSourceFormat::Prisma => Self::Prisma,
      ImportSourceFormat::Kubernetes => Self::Kubernetes,
      ImportSourceFormat::Protobuf => Self::Protobuf,
      ImportSourceFormat::GraphQl => Self::GraphQl,
    }
  }
}

/// Optional target IR diagram kind selector for importers supporting multiple projections
/// (for example: Mermaid `flowchart -> arch`, Cargo/Compose/K8s `arch | c4`, OpenAPI `arch | sequence`,
/// Protobuf/GraphQL `class | er | sequence`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportTargetKind {
  #[default]
  Auto,
  Arch,
  C4,
  Sequence,
  Er,
  Class,
}

impl ImportTargetKind {
  /// Canonical lowercase identifier.
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Auto => "auto",
      Self::Arch => "arch",
      Self::C4 => "c4",
      Self::Sequence => "sequence",
      Self::Er => "er",
      Self::Class => "class",
    }
  }

  /// Parses `--to` / `target_kind` values.
  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "auto" => Some(Self::Auto),
      "arch" => Some(Self::Arch),
      "c4" => Some(Self::C4),
      "sequence" => Some(Self::Sequence),
      "er" => Some(Self::Er),
      "class" => Some(Self::Class),
      _ => None,
    }
  }
}

/// Unified options for [`import_source`].
#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
  /// Source format selector (`Auto` detects from content and optional `source_name`).
  pub from: ImportFormat,
  /// Optional source filename or path hint (used for extension tie-breaking and default slug/title).
  pub source_name: Option<String>,
  /// Explicit title overriding any inferred title.
  pub title: Option<String>,
  /// Explicit slug overriding the auto-generated slug.
  pub slug: Option<String>,
  /// Target theme preset for the imported document.
  pub theme: ThemePreset,
  /// Opt-in SpecDraw visual polish (semantic tones + animated primary paths).
  pub enhance: bool,
  /// Optional target IR projection (`auto`, `arch`, `c4`, `sequence`, `er`).
  pub target_kind: ImportTargetKind,
}

/// Unified output of [`import_source`].
#[derive(Debug, Clone)]
pub struct ImportResult {
  pub document: Document,
  pub source_format: ImportSourceFormat,
  pub source_kind: String,
  pub warnings: Vec<ImportWarning>,
}

/// Extensible source syntax identifier covering all `v1.0` and `v1.x` importers
/// (including Terraform / OpenTofu and future additions without breaking `1.x` SemVer).
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceFormat {
  Mermaid,
  Sql,
  Cargo,
  #[serde(rename = "openapi")]
  OpenApi,
  Compose,
  Prisma,
  #[serde(rename = "k8s")]
  Kubernetes,
  #[serde(rename = "proto")]
  Protobuf,
  #[serde(rename = "graphql")]
  GraphQl,
  Terraform,
  #[serde(rename = "gha")]
  GitHubActions,
}

impl SourceFormat {
  /// All concrete external import formats supported by this version of SpecDraw.
  pub const ALL: &'static [Self] = &[
    Self::Mermaid,
    Self::Sql,
    Self::Cargo,
    Self::OpenApi,
    Self::Compose,
    Self::Prisma,
    Self::Kubernetes,
    Self::Protobuf,
    Self::GraphQl,
    Self::Terraform,
    Self::GitHubActions,
  ];

  /// Canonical lowercase CLI/MCP identifier.
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Mermaid => "mermaid",
      Self::Sql => "sql",
      Self::Cargo => "cargo",
      Self::OpenApi => "openapi",
      Self::Compose => "compose",
      Self::Prisma => "prisma",
      Self::Kubernetes => "k8s",
      Self::Protobuf => "proto",
      Self::GraphQl => "graphql",
      Self::Terraform => "terraform",
      Self::GitHubActions => "gha",
    }
  }

  /// Human-readable format label for UI notifications.
  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Mermaid => "Mermaid",
      Self::Sql => "SQL DDL",
      Self::Cargo => "Cargo",
      Self::OpenApi => "OpenAPI 3.x",
      Self::Compose => "Docker Compose",
      Self::Prisma => "Prisma Schema",
      Self::Kubernetes => "Kubernetes",
      Self::Protobuf => "Protobuf",
      Self::GraphQl => "GraphQL SDL",
      Self::Terraform => "Terraform",
      Self::GitHubActions => "GitHub Actions",
    }
  }

  /// Parses an explicit source format identifier or common alias.
  #[must_use]
  pub fn parse(raw: &str) -> Option<Self> {
    if let Some(legacy) = ImportSourceFormat::parse(raw) {
      return Some(Self::from(legacy));
    }
    match raw.trim().to_ascii_lowercase().as_str() {
      "terraform" | "tf" | "hcl" | "opentofu" | "tofu" => Some(Self::Terraform),
      "gha" | "github-actions" | "github_actions" | "workflow" => Some(Self::GitHubActions),
      _ => None,
    }
  }

  /// Parses `--from` selector strings (`"auto"` -> `Some(None)`, concrete format -> `Some(Some(fmt))`).
  #[must_use]
  pub fn parse_selector(raw: &str) -> Option<Option<Self>> {
    if raw.trim().eq_ignore_ascii_case("auto") {
      return Some(None);
    }
    Self::parse(raw).map(Some)
  }
}

impl From<ImportSourceFormat> for SourceFormat {
  fn from(value: ImportSourceFormat) -> Self {
    match value {
      ImportSourceFormat::Mermaid => Self::Mermaid,
      ImportSourceFormat::Sql => Self::Sql,
      ImportSourceFormat::Cargo => Self::Cargo,
      ImportSourceFormat::OpenApi => Self::OpenApi,
      ImportSourceFormat::Compose => Self::Compose,
      ImportSourceFormat::Prisma => Self::Prisma,
      ImportSourceFormat::Kubernetes => Self::Kubernetes,
      ImportSourceFormat::Protobuf => Self::Protobuf,
      ImportSourceFormat::GraphQl => Self::GraphQl,
    }
  }
}

impl TryFrom<SourceFormat> for ImportSourceFormat {
  type Error = SourceFormat;

  fn try_from(value: SourceFormat) -> Result<Self, Self::Error> {
    match value {
      SourceFormat::Mermaid => Ok(Self::Mermaid),
      SourceFormat::Sql => Ok(Self::Sql),
      SourceFormat::Cargo => Ok(Self::Cargo),
      SourceFormat::OpenApi => Ok(Self::OpenApi),
      SourceFormat::Compose => Ok(Self::Compose),
      SourceFormat::Prisma => Ok(Self::Prisma),
      SourceFormat::Kubernetes => Ok(Self::Kubernetes),
      SourceFormat::Protobuf => Ok(Self::Protobuf),
      SourceFormat::GraphQl => Ok(Self::GraphQl),
      other => Err(other),
    }
  }
}

/// Unified output of [`import_any_source`] supporting all `v1.0` and `v1.x` formats.
#[derive(Debug, Clone)]
pub struct AnyImportResult {
  pub document: Document,
  pub source_format: SourceFormat,
  pub source_kind: String,
  pub warnings: Vec<ImportWarning>,
}

impl From<ImportResult> for AnyImportResult {
  fn from(res: ImportResult) -> Self {
    Self {
      document: res.document,
      source_format: SourceFormat::from(res.source_format),
      source_kind: res.source_kind,
      warnings: res.warnings,
    }
  }
}

/// Deterministically detects the source format of `input` across all `v1.0` and
/// `v1.x` importers (including Terraform / OpenTofu `.tf`, `.tofu`, `.tf.json`).
pub fn detect_source_format(
  input: &str,
  source_name: Option<&str>,
) -> Result<SourceFormat, ImportError> {
  let trimmed = input.trim();
  if trimmed.is_empty() {
    return Err(ImportError::EmptyInput);
  }

  // Try all v1.0 formats first (note: JSON error for IR documents must propagate).
  match detect_import_format(trimmed, None) {
    Ok(legacy) => return Ok(SourceFormat::from(legacy)),
    Err(ImportError::UnrecognizedFormat { hint: Some(h) }) if h.contains("SpecDraw IR") => {
      return Err(ImportError::UnrecognizedFormat { hint: Some(h) });
    }
    Err(_) => {}
  }

  // Terraform / OpenTofu HCL2 or `.tf.json` signature.
  if terraform::looks_like_terraform(trimmed) {
    return Ok(SourceFormat::Terraform);
  }

  // GitHub Actions workflow YAML/JSON signature.
  if gha::looks_like_gha_workflow(trimmed) {
    return Ok(SourceFormat::GitHubActions);
  }

  // Unambiguous filename/extension fallback.
  if let Some(legacy) = detect_from_unambiguous_filename(source_name) {
    return Ok(SourceFormat::from(legacy));
  }
  if is_terraform_filename(source_name) {
    return Ok(SourceFormat::Terraform);
  }
  if is_gha_workflow_filename(source_name) {
    return Ok(SourceFormat::GitHubActions);
  }

  Err(ImportError::UnrecognizedFormat { hint: None })
}

/// Imports external diagram, schema, or infrastructure source into canonical IR v1.0
/// across all `v1.0` and `v1.x` importers. Pass `from: None` to auto-detect.
pub fn import_any_source(
  input: &str,
  from: Option<SourceFormat>,
  options: &ImportOptions,
) -> Result<AnyImportResult, ImportError> {
  let resolved = match from {
    Some(fmt) => fmt,
    None => detect_source_format(input, options.source_name.as_deref())?,
  };

  match resolved {
    SourceFormat::Terraform => terraform::import_terraform(input, options),
    SourceFormat::GitHubActions => gha::import_gha(input, options),
    other => {
      let legacy = ImportSourceFormat::try_from(other).map_err(|f| {
        ImportError::UnsupportedDiagram(format!("unsupported source format '{}'", f.as_str()))
      })?;
      let mut legacy_opts = options.clone();
      legacy_opts.from = ImportFormat::from(legacy);
      import_source(input, &legacy_opts).map(AnyImportResult::from)
    }
  }
}

fn is_terraform_filename(source_name: Option<&str>) -> bool {
  let Some(raw) = source_name
    .map(str::trim)
    .filter(|s| !s.is_empty() && *s != "-")
  else {
    return false;
  };
  let lower = raw.to_ascii_lowercase();
  lower.ends_with(".tf") || lower.ends_with(".tofu") || lower.ends_with(".tf.json")
}

fn is_gha_workflow_filename(source_name: Option<&str>) -> bool {
  let Some(raw) = source_name
    .map(str::trim)
    .filter(|s| !s.is_empty() && *s != "-")
  else {
    return false;
  };
  let norm = raw.replace('\\', "/").to_ascii_lowercase();
  norm.contains(".github/workflows/") && (norm.ends_with(".yml") || norm.ends_with(".yaml"))
}

/// Deterministically detects the source format of `input` using strong content signatures
/// first, followed by unambiguous filename/extension hints (`.mmd`, `.mermaid`, `.sql`,
/// `.ddl`, `Cargo.toml`).
///
/// Generic extensions (`.json`, `.yaml`, `.yml`, `.toml`, `.txt`) never guess blindly:
/// they require a matching content signature and otherwise return an error.
pub fn detect_import_format(
  input: &str,
  source_name: Option<&str>,
) -> Result<ImportSourceFormat, ImportError> {
  let trimmed = input.trim();
  if trimmed.is_empty() {
    return Err(ImportError::EmptyInput);
  }

  // 1. Strong Mermaid header detection (handles ```mermaid fences, YAML frontmatter, %% comments).
  if mermaid::looks_like_mermaid(trimmed) {
    return Ok(ImportSourceFormat::Mermaid);
  }

  // 2. JSON payload inspection (OpenAPI JSON vs `cargo metadata` JSON vs SpecDraw IR JSON).
  if trimmed.starts_with('{') {
    return detect_json_format(trimmed);
  }

  // 3. YAML OpenAPI 3.x / Swagger 2.0, Kubernetes, Docker Compose, or SpecDraw IR YAML.
  if k8s::looks_like_k8s_manifest(trimmed) {
    return Ok(ImportSourceFormat::Kubernetes);
  }
  if let Some(yaml_res) = detect_yaml_format(trimmed) {
    return yaml_res;
  }

  // 4. Prisma Schema signature (`model <Ident> { ... }` + Prisma keywords/attributes).
  if looks_like_prisma_schema(trimmed) {
    return Ok(ImportSourceFormat::Prisma);
  }

  // 4b. Protocol Buffers (`.proto` — `syntax = "proto3";` or `message`/`service` + tag numbers/rpcs).
  if proto::looks_like_proto(trimmed) {
    return Ok(ImportSourceFormat::Protobuf);
  }

  // 4c. GraphQL SDL (`.graphql`/`.gql` — `type`/`interface`/`input`/`union` + `field: Type`).
  if graphql::looks_like_graphql(trimmed) {
    return Ok(ImportSourceFormat::GraphQl);
  }

  // 5. SQL DDL signature (CREATE [TEMP|UNLOGGED|OR REPLACE] TABLE / ALTER TABLE ... FOREIGN KEY).
  if looks_like_sql_ddl(trimmed) {
    return Ok(ImportSourceFormat::Sql);
  }

  // 6. Cargo.toml signature ([package] / [workspace] + cargo keys).
  if looks_like_cargo_toml(trimmed) {
    return Ok(ImportSourceFormat::Cargo);
  }

  // 7. Unambiguous filename/extension fallback so syntax-broken `.mmd`/`.sql`/`Cargo.toml`/
  // `compose.yaml`/`schema.prisma` files route to their dedicated parser for richer diagnostics.
  if let Some(hint_fmt) = detect_from_unambiguous_filename(source_name) {
    return Ok(hint_fmt);
  }

  Err(ImportError::UnrecognizedFormat { hint: None })
}

/// Imports external diagram, schema, or code input into canonical IR v0.1,
/// auto-detecting the source format when `options.from == ImportFormat::Auto`.
pub fn import_source(input: &str, options: &ImportOptions) -> Result<ImportResult, ImportError> {
  let source_format = match options.from {
    ImportFormat::Auto => detect_import_format(input, options.source_name.as_deref())?,
    ImportFormat::Mermaid => ImportSourceFormat::Mermaid,
    ImportFormat::Sql => ImportSourceFormat::Sql,
    ImportFormat::Cargo => ImportSourceFormat::Cargo,
    ImportFormat::OpenApi => ImportSourceFormat::OpenApi,
    ImportFormat::Compose => ImportSourceFormat::Compose,
    ImportFormat::Prisma => ImportSourceFormat::Prisma,
    ImportFormat::Kubernetes => ImportSourceFormat::Kubernetes,
    ImportFormat::Protobuf => ImportSourceFormat::Protobuf,
    ImportFormat::GraphQl => ImportSourceFormat::GraphQl,
  };

  let mut result = match source_format {
    ImportSourceFormat::Mermaid => import_mermaid_unified(input, options)?,
    ImportSourceFormat::Sql => sql::import_sql(input, options)?,
    ImportSourceFormat::Cargo => cargo::import_cargo(input, options)?,
    ImportSourceFormat::OpenApi => openapi::import_openapi(input, options)?,
    ImportSourceFormat::Compose => compose::import_compose(input, options)?,
    ImportSourceFormat::Prisma => prisma::import_prisma(input, options)?,
    ImportSourceFormat::Kubernetes => k8s::import_k8s(input, options)?,
    ImportSourceFormat::Protobuf => proto::import_proto(input, options)?,
    ImportSourceFormat::GraphQl => graphql::import_graphql(input, options)?,
  };

  if options.enhance {
    mermaid::apply_specdraw_enhancement(&mut result.document);
  }
  Ok(result)
}

fn import_mermaid_unified(
  input: &str,
  options: &ImportOptions,
) -> Result<ImportResult, ImportError> {
  let mmd_opts = MermaidImportOptions {
    title: options.title.clone(),
    slug: options.slug.clone(),
    theme: options.theme,
    enhance: options.enhance,
  };
  let mut imported = import_mermaid(input, &mmd_opts)?;
  match options.target_kind {
    ImportTargetKind::Auto => {}
    ImportTargetKind::Arch => {
      imported.document =
        convert_flowchart_to_arch(&imported.document).map_err(|msg| ImportError::ParseError {
          line: 1,
          message: msg,
        })?;
    }
    other => {
      if imported.document.kind().as_str() != other.as_str() {
        return Err(ImportError::ParseError {
          line: 1,
          message: format!(
            "target kind '{}' is not supported for Mermaid '{}' input (supported: auto, arch for flowchart)",
            other.as_str(),
            imported.source_kind.as_str()
          ),
        });
      }
    }
  }
  Ok(ImportResult {
    document: imported.document,
    source_format: ImportSourceFormat::Mermaid,
    source_kind: imported.source_kind.as_str().to_owned(),
    warnings: imported.warnings,
  })
}

fn detect_json_format(trimmed: &str) -> Result<ImportSourceFormat, ImportError> {
  let val: serde_json::Value =
    serde_json::from_str(trimmed).map_err(|err| ImportError::ParseError {
      line: err.line().max(1),
      message: format!("invalid JSON input: {err}"),
    })?;
  let Some(obj) = val.as_object() else {
    return Err(ImportError::UnrecognizedFormat {
      hint: Some("JSON root must be an object".to_owned()),
    });
  };

  if obj
    .get("openapi")
    .and_then(serde_json::Value::as_str)
    .is_some()
    || (obj
      .get("swagger")
      .and_then(serde_json::Value::as_str)
      .is_some()
      && obj.contains_key("paths"))
  {
    return Ok(ImportSourceFormat::OpenApi);
  }

  if obj
    .get("packages")
    .and_then(serde_json::Value::as_array)
    .is_some()
    && (obj.contains_key("workspace_members")
      || obj.contains_key("resolve")
      || obj.contains_key("target_directory")
      || obj.contains_key("version"))
  {
    return Ok(ImportSourceFormat::Cargo);
  }

  if obj.contains_key("diagram") && (obj.contains_key("meta") || obj.contains_key("version")) {
    return Err(ImportError::UnrecognizedFormat {
      hint: Some(
        "input looks like a SpecDraw IR JSON document; use `specdraw validate` or `specdraw render` instead of `import`"
          .to_owned(),
      ),
    });
  }

  if k8s::looks_like_k8s_manifest(trimmed) {
    return Ok(ImportSourceFormat::Kubernetes);
  }

  Err(ImportError::UnrecognizedFormat {
    hint: Some(
      "JSON object is neither OpenAPI 3.x, `cargo metadata`, nor Kubernetes manifest".to_owned(),
    ),
  })
}

fn detect_yaml_format(trimmed: &str) -> Option<Result<ImportSourceFormat, ImportError>> {
  let mut has_openapi = false;
  let mut has_swagger = false;
  let mut has_paths = false;
  let mut has_services = false;
  let mut has_compose_signal = false;
  let mut has_ir_version = false;
  let mut has_ir_meta = false;
  let mut has_ir_diagram = false;

  for raw_line in trimmed.lines() {
    let line = raw_line.trim_end();
    if line.is_empty() || line == "---" || line == "..." || line.starts_with('#') {
      continue;
    }
    if line.starts_with(' ') || line.starts_with('\t') {
      let inner = line.trim_start();
      if inner.starts_with("image:")
        || inner.starts_with("build:")
        || inner.starts_with("depends_on:")
        || inner.starts_with("ports:")
        || inner.starts_with("container_name:")
      {
        has_compose_signal = true;
      }
      continue;
    }
    if let Some(rest) = line.strip_prefix("openapi:") {
      let val = rest.trim().trim_matches(|c| c == '"' || c == '\'');
      if val.starts_with("3.") || val.starts_with("2.") {
        has_openapi = true;
      }
    } else if let Some(rest) = line.strip_prefix("swagger:") {
      let val = rest.trim().trim_matches(|c| c == '"' || c == '\'');
      if val.starts_with("2.") {
        has_swagger = true;
      }
    } else if line == "paths:" || line.starts_with("paths:") {
      has_paths = true;
    } else if line == "services:" || line.starts_with("services:") {
      has_services = true;
    } else if line == "networks:"
      || line.starts_with("networks:")
      || line == "volumes:"
      || line.starts_with("volumes:")
    {
      has_compose_signal = true;
    } else if line.starts_with("version:") {
      has_ir_version = true;
    } else if line == "meta:" || line.starts_with("meta:") {
      has_ir_meta = true;
    } else if line == "diagram:" || line.starts_with("diagram:") {
      has_ir_diagram = true;
    }
  }

  if has_openapi || (has_swagger && has_paths) {
    return Some(Ok(ImportSourceFormat::OpenApi));
  }
  if has_ir_diagram && (has_ir_meta || has_ir_version) {
    return Some(Err(ImportError::UnrecognizedFormat {
      hint: Some(
        "input looks like a SpecDraw IR YAML document; use `specdraw validate` or `specdraw render` instead of `import`"
          .to_owned(),
      ),
    }));
  }
  if has_services && has_compose_signal {
    return Some(Ok(ImportSourceFormat::Compose));
  }
  None
}

fn looks_like_prisma_schema(input: &str) -> bool {
  let mut has_model_block = false;
  let mut has_prisma_signal = false;

  for raw in input.lines() {
    let line = raw.split("//").next().unwrap_or("").trim();
    if line.is_empty() {
      continue;
    }
    if (line.starts_with("model ") || line.starts_with("view ")) && line.contains('{') {
      has_model_block = true;
    }
    if (line.starts_with("datasource ") || line.starts_with("generator ")) && line.contains('{') {
      has_prisma_signal = true;
    }
    if line.contains("@id")
      || line.contains("@relation")
      || line.contains("@@id")
      || line.contains("@@unique")
      || line.contains("@default(")
      || line.contains("@unique")
      || line.contains("@map(")
    {
      has_prisma_signal = true;
    }
  }

  has_model_block && has_prisma_signal
}

fn looks_like_sql_ddl(input: &str) -> bool {
  let stripped = strip_sql_comments_for_detect(input);
  let words: Vec<String> = stripped
    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
    .filter(|w| !w.is_empty())
    .map(|w| w.to_ascii_uppercase())
    .collect();

  for i in 0..words.len() {
    if words[i] == "CREATE" {
      let mut j = i + 1;
      // Skip optional modifiers: OR REPLACE, TEMP, TEMPORARY, UNLOGGED, GLOBAL, LOCAL, EXTERNAL.
      while j < words.len()
        && matches!(
          words[j].as_str(),
          "OR" | "REPLACE" | "TEMP" | "TEMPORARY" | "UNLOGGED" | "GLOBAL" | "LOCAL" | "EXTERNAL"
        )
      {
        j += 1;
      }
      if j < words.len() && words[j] == "TABLE" {
        return true;
      }
    } else if words[i] == "ALTER" && i + 1 < words.len() && words[i + 1] == "TABLE" {
      let lookahead = &words[i + 2..(i + 20).min(words.len())];
      if lookahead
        .iter()
        .any(|w| w == "FOREIGN" || w == "CONSTRAINT")
      {
        return true;
      }
    }
  }
  false
}

fn strip_sql_comments_for_detect(input: &str) -> String {
  let bytes = input.as_bytes();
  let mut out = String::with_capacity(input.len());
  let mut i = 0usize;
  let mut in_single = false;
  let mut in_double = false;
  while i < bytes.len() {
    let b = bytes[i];
    if in_single {
      if b == b'\'' {
        if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
          i += 2;
          continue;
        }
        in_single = false;
      }
      i += 1;
      continue;
    }
    if in_double {
      if b == b'"' {
        in_double = false;
      }
      i += 1;
      continue;
    }
    if b == b'\'' {
      in_single = true;
      out.push(' ');
      i += 1;
      continue;
    }
    if b == b'"' {
      in_double = true;
      out.push(' ');
      i += 1;
      continue;
    }
    if b == b'-' && i + 1 < bytes.len() && bytes[i + 1] == b'-' {
      i += 2;
      while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
      }
      out.push('\n');
      continue;
    }
    if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
      i += 2;
      while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
        i += 1;
      }
      i = (i + 2).min(bytes.len());
      out.push(' ');
      continue;
    }
    if b.is_ascii() {
      out.push(b as char);
    } else {
      out.push(' ');
    }
    i += 1;
  }
  out
}

fn looks_like_cargo_toml(input: &str) -> bool {
  let mut has_package = false;
  let mut has_workspace = false;
  let mut has_cargo_signal = false;

  for raw in input.lines() {
    let line = raw.split('#').next().unwrap_or("").trim();
    if line.is_empty() {
      continue;
    }
    if line == "[package]" {
      has_package = true;
    } else if line == "[workspace]" {
      has_workspace = true;
    } else if line == "[dependencies]"
      || line == "[dev-dependencies]"
      || line == "[build-dependencies]"
      || line == "[workspace.dependencies]"
      || line == "[workspace.package]"
      || line.starts_with("[dependencies.")
      || line.starts_with("[target.")
      || (has_workspace && line.starts_with("members"))
      || (has_package && (line.starts_with("edition") || line.starts_with("version")))
    {
      has_cargo_signal = true;
    }
  }

  (has_package || has_workspace) && has_cargo_signal
}

fn detect_from_unambiguous_filename(source_name: Option<&str>) -> Option<ImportSourceFormat> {
  let raw = source_name?.trim();
  if raw.is_empty() || raw == "-" {
    return None;
  }
  let path = Path::new(raw);
  if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
    let lower = file_name.to_ascii_lowercase();
    if lower == "cargo.toml" {
      return Some(ImportSourceFormat::Cargo);
    }
    if lower == "compose.yml"
      || lower == "compose.yaml"
      || lower.starts_with("docker-compose.")
        && (lower.ends_with(".yml") || lower.ends_with(".yaml"))
      || lower.ends_with(".compose.yml")
      || lower.ends_with(".compose.yaml")
    {
      return Some(ImportSourceFormat::Compose);
    }
  }
  let ext = path.extension().and_then(|e| e.to_str())?;
  match ext.to_ascii_lowercase().as_str() {
    "mmd" | "mermaid" => Some(ImportSourceFormat::Mermaid),
    "sql" | "ddl" => Some(ImportSourceFormat::Sql),
    "prisma" => Some(ImportSourceFormat::Prisma),
    "proto" => Some(ImportSourceFormat::Protobuf),
    "graphql" | "gql" | "graphqls" => Some(ImportSourceFormat::GraphQl),
    _ => None,
  }
}

/// Derives a clean default slug from `options.slug`, `options.source_name`, or `fallback`.
pub(crate) fn derive_import_slug(options: &ImportOptions, fallback: &str) -> String {
  if let Some(slug) = options
    .slug
    .as_deref()
    .map(str::trim)
    .filter(|s| !s.is_empty())
  {
    return mermaid::slugify(slug, fallback);
  }
  if let Some(src_name) = options
    .source_name
    .as_deref()
    .map(str::trim)
    .filter(|s| !s.is_empty() && *s != "-")
    && let Some(stem) = Path::new(src_name).file_stem().and_then(|s| s.to_str())
  {
    return mermaid::slugify(stem, fallback);
  }
  fallback.to_owned()
}

/// Ensures `target_kind` is compatible with a single-kind importer (like SQL -> ER).
pub(crate) fn ensure_compatible_target(
  source_format: ImportSourceFormat,
  actual_kind: DiagramKind,
  requested: ImportTargetKind,
) -> Result<(), ImportError> {
  if requested == ImportTargetKind::Auto || requested.as_str() == actual_kind.as_str() {
    return Ok(());
  }
  Err(ImportError::ParseError {
    line: 1,
    message: format!(
      "target kind '{}' is not supported for '{}' input (expected 'auto' or '{}')",
      requested.as_str(),
      source_format.as_str(),
      actual_kind.as_str()
    ),
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn auto_detects_all_four_source_formats_from_content_alone() {
    // 1. Mermaid (with fence and frontmatter)
    let mmd = "```mermaid\n---\ntitle: Demo\n---\nflowchart LR\n  A[Start] --> B[End]\n```";
    assert_eq!(
      detect_import_format(mmd, None).expect("detect mermaid"),
      ImportSourceFormat::Mermaid
    );

    // 2. SQL DDL (with leading comments and dialect modifiers)
    let sql = "-- PostgreSQL schema\n/* Multi-line */\nCREATE TABLE IF NOT EXISTS users (\n  id UUID PRIMARY KEY\n);";
    assert_eq!(
      detect_import_format(sql, None).expect("detect sql"),
      ImportSourceFormat::Sql
    );
    let pg_unlogged = "CREATE UNLOGGED TABLE sessions (id TEXT PRIMARY KEY);";
    assert_eq!(
      detect_import_format(pg_unlogged, None).expect("detect unlogged sql"),
      ImportSourceFormat::Sql
    );

    // 3. Cargo metadata JSON and Cargo.toml
    let cargo_meta = r#"{"packages": [], "workspace_members": [], "resolve": null, "version": 1}"#;
    assert_eq!(
      detect_import_format(cargo_meta, None).expect("detect cargo metadata"),
      ImportSourceFormat::Cargo
    );
    let cargo_toml = "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"2\"\n";
    assert_eq!(
      detect_import_format(cargo_toml, None).expect("detect cargo toml"),
      ImportSourceFormat::Cargo
    );

    // 4. OpenAPI 3.x YAML and JSON
    let oas_yaml =
      "# API Spec\nopenapi: 3.1.0\ninfo:\n  title: Orders API\n  version: 1.0.0\npaths: {}\n";
    assert_eq!(
      detect_import_format(oas_yaml, Some("api.yaml")).expect("detect openapi yaml"),
      ImportSourceFormat::OpenApi
    );
    let oas_json =
      r#"{"openapi": "3.0.3", "info": {"title": "Orders", "version": "1.0"}, "paths": {}}"#;
    assert_eq!(
      detect_import_format(oas_json, Some("api.json")).expect("detect openapi json"),
      ImportSourceFormat::OpenApi
    );

    // 5. Docker Compose YAML
    let compose_yaml = "services:\n  web:\n    image: nginx:1.27\n    ports:\n      - '8080:80'\n";
    assert_eq!(
      detect_import_format(compose_yaml, Some("stack.yaml")).expect("detect compose yaml"),
      ImportSourceFormat::Compose
    );

    // 6. Prisma Schema
    let prisma_src = "model User {\n  id String @id\n  email String @unique\n}\n";
    assert_eq!(
      detect_import_format(prisma_src, None).expect("detect prisma schema"),
      ImportSourceFormat::Prisma
    );

    // 7. Kubernetes YAML and JSON
    let k8s_yaml =
      "apiVersion: v1\nkind: Service\nmetadata:\n  name: api\nspec:\n  ports:\n    - port: 80\n";
    assert_eq!(
      detect_import_format(k8s_yaml, Some("deploy.yaml")).expect("detect k8s yaml"),
      ImportSourceFormat::Kubernetes
    );
    let k8s_json = r#"{"apiVersion":"apps/v1","kind":"Deployment","metadata":{"name":"web"}}"#;
    assert_eq!(
      detect_import_format(k8s_json, Some("deploy.json")).expect("detect k8s json"),
      ImportSourceFormat::Kubernetes
    );

    // 8. Protobuf `.proto`
    let proto_src = "syntax = \"proto3\";\nmessage Order { string id = 1; }\n";
    assert_eq!(
      detect_import_format(proto_src, None).expect("detect proto"),
      ImportSourceFormat::Protobuf
    );

    // 9. GraphQL SDL
    let gql_src = "type User { id: ID! name: String! }\ntype Query { user(id: ID!): User }\n";
    assert_eq!(
      detect_import_format(gql_src, None).expect("detect graphql"),
      ImportSourceFormat::GraphQl
    );
  }

  #[test]
  fn rejects_empty_unknown_corrupt_and_specdraw_ir_inputs() {
    assert_eq!(
      detect_import_format("   \n\t ", None),
      Err(ImportError::EmptyInput)
    );

    // Plain prose or unrecognized generic files must fail cleanly.
    assert!(matches!(
      detect_import_format("Just some plain markdown prose", None),
      Err(ImportError::UnrecognizedFormat { .. })
    ));
    assert!(matches!(
      detect_import_format("foo: bar\nbaz: 42\n", Some("config.yaml")),
      Err(ImportError::UnrecognizedFormat { .. })
    ));
    assert!(matches!(
      detect_import_format(r#"{"hello": "world"}"#, Some("data.json")),
      Err(ImportError::UnrecognizedFormat { .. })
    ));

    // Malformed JSON reports structured ParseError.
    assert!(matches!(
      detect_import_format("{ \"openapi\": ", Some("broken.json")),
      Err(ImportError::ParseError { .. })
    ));

    // SpecDraw IR passed to `import --from auto` gives an actionable hint instead of misclassifying.
    let ir_yaml = "version: \"0.1\"\nmeta:\n  title: Demo\ndiagram:\n  kind: arch\n";
    let err = detect_import_format(ir_yaml, Some("arch.specdraw.yaml"))
      .expect_err("IR YAML should not be treated as external import");
    assert!(
      err.to_string().contains("SpecDraw IR"),
      "expected helpful SpecDraw IR hint, got: {err}"
    );

    let ir_json = r#"{"version":"0.1","meta":{"title":"Demo"},"diagram":{"kind":"arch"}}"#;
    let err_json = detect_import_format(ir_json, Some("arch.specdraw.json"))
      .expect_err("IR JSON should not be treated as external import");
    assert!(
      err_json.to_string().contains("SpecDraw IR"),
      "expected helpful SpecDraw IR JSON hint, got: {err_json}"
    );
  }

  #[test]
  fn unambiguous_extensions_route_malformed_inputs_to_dedicated_parser() {
    assert_eq!(
      detect_import_format("pie\n  \"A\" : 50", Some("chart.mmd")).expect("mmd hint"),
      ImportSourceFormat::Mermaid
    );
    assert_eq!(
      detect_import_format("SELECT 1;", Some("query.sql")).expect("sql hint"),
      ImportSourceFormat::Sql
    );
    assert_eq!(
      detect_import_format("[package]\nname = \"demo\"", Some("Cargo.toml")).expect("cargo hint"),
      ImportSourceFormat::Cargo
    );
    assert_eq!(
      detect_import_format("services: {}", Some("docker-compose.yml")).expect("compose hint"),
      ImportSourceFormat::Compose
    );
    assert_eq!(
      detect_import_format("datasource db {}", Some("schema.prisma")).expect("prisma hint"),
      ImportSourceFormat::Prisma
    );
  }

  #[test]
  fn unified_import_source_handles_auto_mermaid_and_target_arch() {
    let mmd = "flowchart LR\n  A[Client] --> B[API]\n  B --> C[(Postgres)]";
    let res = import_source(
      mmd,
      &ImportOptions {
        from: ImportFormat::Auto,
        source_name: Some("service.mmd".to_owned()),
        enhance: true,
        target_kind: ImportTargetKind::Arch,
        ..ImportOptions::default()
      },
    )
    .expect("auto import mermaid as arch");
    assert_eq!(res.source_format, ImportSourceFormat::Mermaid);
    assert_eq!(res.source_kind, "flowchart");
    assert_eq!(res.document.kind(), DiagramKind::Arch);
  }

  #[test]
  fn format_and_target_parsers_accept_aliases_and_reject_invalid() {
    assert_eq!(ImportFormat::parse("auto"), Some(ImportFormat::Auto));
    assert_eq!(ImportFormat::parse("mmd"), Some(ImportFormat::Mermaid));
    assert_eq!(ImportFormat::parse("ddl"), Some(ImportFormat::Sql));
    assert_eq!(
      ImportFormat::parse("cargo-metadata"),
      Some(ImportFormat::Cargo)
    );
    assert_eq!(ImportFormat::parse("oas"), Some(ImportFormat::OpenApi));
    assert_eq!(
      ImportFormat::parse("docker-compose"),
      Some(ImportFormat::Compose)
    );
    assert_eq!(ImportFormat::parse("prisma"), Some(ImportFormat::Prisma));
    assert_eq!(ImportFormat::parse("k8s"), Some(ImportFormat::Kubernetes));
    assert_eq!(
      ImportFormat::parse("kubernetes"),
      Some(ImportFormat::Kubernetes)
    );
    assert_eq!(ImportFormat::parse("proto"), Some(ImportFormat::Protobuf));
    assert_eq!(ImportFormat::parse("gql"), Some(ImportFormat::GraphQl));
    assert_eq!(ImportFormat::parse("graphviz"), None);

    assert_eq!(
      ImportTargetKind::parse("auto"),
      Some(ImportTargetKind::Auto)
    );
    assert_eq!(
      ImportTargetKind::parse("arch"),
      Some(ImportTargetKind::Arch)
    );
    assert_eq!(ImportTargetKind::parse("c4"), Some(ImportTargetKind::C4));
    assert_eq!(
      ImportTargetKind::parse("sequence"),
      Some(ImportTargetKind::Sequence)
    );
    assert_eq!(ImportTargetKind::parse("er"), Some(ImportTargetKind::Er));
    assert_eq!(
      ImportTargetKind::parse("class"),
      Some(ImportTargetKind::Class)
    );
    assert_eq!(ImportTargetKind::parse("gantt"), None);
  }
}
