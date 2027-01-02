//! Zero-dependency deterministic Terraform / OpenTofu (`.tf`, `.tofu`, `.tf.json`)
//! importer (`import --from terraform`) producing publication-grade layered
//! [`ArchDiagram`] (default / `--to arch`) or [`C4Diagram`] (`--to c4`) with
//! automatic VPC/network/tier grouping, implicit attribute & explicit `depends_on`
//! topology edge inference, built-in pure-SVG cloud/infra icons, and source-level
//! breaking-change contract extraction (deleted stateful resources, exposed public
//! security group/firewall ports, and destructive stateful replacements).
//!
//! 100% pure Rust with zero external parser crates and full
//! `wasm32-unknown-unknown` compatibility.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::Value;

use crate::convert::compute_editorial_slots;
use crate::ir::{
  ArchDiagram, ArchEdge, ArchLayer, ArchNode, ArchShape, C4Boundary, C4BoundaryKind, C4Diagram,
  C4Element, C4ElementKind, C4Level, C4Relation, CanvasConfig, Corridor, Diagram, Document,
  EdgeKind, FlowDirection, LegendItem, Meta, Overrides, ThemeConfig, Tone, default_ir_version,
};

use super::mermaid::sanitize_id;
use super::{
  AnyImportResult, ImportError, ImportOptions, ImportTargetKind, ImportWarning, SourceFormat,
  derive_import_slug,
};

/// Maximum cards placed on a single 12-column row inside an `arch` swimlane.
const MAX_NODES_PER_ROW: usize = 4;

// ============================================================================
// Public Entry Points & Detection
// ============================================================================

/// Imports a Terraform / OpenTofu HCL2 (`.tf` / `.tofu`) or Terraform JSON
/// (`.tf.json`) configuration into a canonical [`ArchDiagram`] (default / `--to arch`)
/// or [`C4Diagram`] (`--to c4`).
pub fn import_terraform(
  input: &str,
  options: &ImportOptions,
) -> Result<AnyImportResult, ImportError> {
  let trimmed = input.trim();
  if trimmed.is_empty() {
    return Err(ImportError::EmptyInput);
  }

  let as_c4 = match options.target_kind {
    ImportTargetKind::Auto | ImportTargetKind::Arch => false,
    ImportTargetKind::C4 => true,
    other => {
      return Err(ImportError::ParseError {
        line: 1,
        message: format!(
          "target kind '{}' is not supported for 'terraform' input (expected 'auto', 'arch', or 'c4')",
          other.as_str()
        ),
      });
    }
  };

  let mut warnings = Vec::new();
  let parsed = parse_terraform_source(trimmed, &mut warnings)?;

  let mut document = if as_c4 {
    build_c4_document(&parsed, options)
  } else {
    build_arch_document(&parsed, options)
  };

  if options.enhance {
    super::mermaid::apply_specdraw_enhancement(&mut document);
  }

  Ok(AnyImportResult {
    document,
    source_format: SourceFormat::Terraform,
    source_kind: "terraform".to_owned(),
    warnings,
  })
}

/// Returns `true` when `input` carries a strong Terraform / OpenTofu HCL2 or
/// `.tf.json` signature without misclassifying OpenAPI, Kubernetes, Prisma,
/// GraphQL, Protobuf, SQL, Cargo, or SpecDraw IR.
#[must_use]
pub fn looks_like_terraform(input: &str) -> bool {
  let trimmed = input.trim();
  if trimmed.is_empty() {
    return false;
  }

  if trimmed.starts_with('{') {
    let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
      return false;
    };
    return is_terraform_json_object(&val);
  }

  let mut saw_tf_block = false;
  let mut saw_terraform_meta = false;
  let mut saw_required_providers_or_backend = false;
  let mut in_block_comment = false;

  for raw in trimmed.lines() {
    let line = strip_hcl_line_comments(raw, &mut in_block_comment);
    let t = line.trim();
    if t.is_empty() {
      continue;
    }

    if t.contains("required_providers")
      || t.contains("required_version")
      || t.starts_with("backend \"")
    {
      saw_required_providers_or_backend = true;
    }

    // Top-level unindented block headers:
    //   resource "aws_s3_bucket" "logs" {
    //   data "aws_ami" "ubuntu" {
    //   module "vpc" {
    //   provider "aws" {
    //   variable "region" {
    //   output "endpoint" {
    //   terraform {
    if raw.starts_with(' ') || raw.starts_with('\t') {
      continue;
    }
    if matches_hcl_labeled_block(t, "resource", 2)
      || matches_hcl_labeled_block(t, "data", 2)
      || matches_hcl_labeled_block(t, "module", 1)
      || matches_hcl_labeled_block(t, "provider", 1)
      || matches_hcl_labeled_block(t, "variable", 1)
      || matches_hcl_labeled_block(t, "output", 1)
    {
      saw_tf_block = true;
      break;
    }
    if t == "terraform {" || t.starts_with("terraform {") {
      saw_terraform_meta = true;
    }
  }

  saw_tf_block || (saw_terraform_meta && saw_required_providers_or_backend)
}

fn is_terraform_json_object(val: &Value) -> bool {
  let Some(obj) = val.as_object() else {
    return false;
  };
  // Never steal OpenAPI, Kubernetes, Cargo metadata, or SpecDraw IR JSON.
  if obj.contains_key("openapi")
    || obj.contains_key("swagger")
    || obj.contains_key("apiVersion")
    || obj.contains_key("packages")
    || (obj.contains_key("diagram") && (obj.contains_key("meta") || obj.contains_key("version")))
  {
    return false;
  }

  let has_resource = obj
    .get("resource")
    .is_some_and(|v| v.is_object() || v.is_array());
  let has_module = obj
    .get("module")
    .is_some_and(|v| v.is_object() || v.is_array());
  let has_data = obj
    .get("data")
    .is_some_and(|v| v.is_object() || v.is_array());
  let has_terraform = obj
    .get("terraform")
    .is_some_and(|v| v.is_object() || v.is_array());

  has_resource || has_module || has_data || has_terraform
}

fn strip_hcl_line_comments(line: &str, in_block_comment: &mut bool) -> String {
  let bytes = line.as_bytes();
  let mut out = String::with_capacity(line.len());
  let mut i = 0usize;
  let mut in_str = false;
  while i < bytes.len() {
    if *in_block_comment {
      if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
        *in_block_comment = false;
        i += 2;
      } else {
        i += 1;
      }
      continue;
    }
    if in_str {
      out.push(bytes[i] as char);
      if bytes[i] == b'\\' && i + 1 < bytes.len() {
        out.push(bytes[i + 1] as char);
        i += 2;
        continue;
      }
      if bytes[i] == b'"' {
        in_str = false;
      }
      i += 1;
      continue;
    }
    if bytes[i] == b'"' {
      in_str = true;
      out.push('"');
      i += 1;
      continue;
    }
    if bytes[i] == b'#' {
      break;
    }
    if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
      break;
    }
    if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
      *in_block_comment = true;
      i += 2;
      continue;
    }
    out.push(bytes[i] as char);
    i += 1;
  }
  out
}

fn matches_hcl_labeled_block(line: &str, keyword: &str, expected_labels: usize) -> bool {
  let Some(rest) = line.strip_prefix(keyword) else {
    return false;
  };
  if !rest.starts_with(|c: char| c.is_ascii_whitespace()) {
    return false;
  }
  let mut cur = rest.trim_start();
  for _ in 0..expected_labels {
    let Some(after_open) = cur.strip_prefix('"') else {
      return false;
    };
    let Some(end_idx) = after_open.find('"') else {
      return false;
    };
    if end_idx == 0 {
      return false;
    }
    cur = after_open[end_idx + 1..].trim_start();
  }
  cur.starts_with('{')
}

// ============================================================================
// Source-Level Breaking Contract Extraction (used by specdraw-core::diff)
// ============================================================================

/// Normalized infrastructure contract for a single Terraform resource or module
/// used by `specdraw-core::diff::augment_any_source_diff` to flag deleted
/// stateful resources, newly exposed public security-group / firewall ports, and
/// destructive force-replacement mutations on stateful resources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TerraformResourceContract {
  pub node_id: String,
  pub label: String,
  pub resource_type: String,
  pub stateful: bool,
  pub prevent_destroy: bool,
  /// Force-new / identity attributes for stateful resources (`engine`, `bucket`, `identifier`, etc.).
  pub force_new_attrs: BTreeMap<String, String>,
  /// Publicly exposed ingress rules keyed by `"{proto}:{port_range}"` -> normalized CIDR list.
  pub public_ingress_rules: BTreeMap<String, String>,
}

/// Extracts deterministic [`TerraformResourceContract`] records keyed by
/// canonical node ID so `specdraw diff` and `specdraw diff --git` flag
/// Terraform breaking changes accurately.
pub(crate) fn extract_terraform_contracts(
  input: &str,
) -> Result<BTreeMap<String, TerraformResourceContract>, ImportError> {
  let mut warnings = Vec::new();
  let parsed = parse_terraform_source(input.trim(), &mut warnings)?;
  let mut out = BTreeMap::new();
  for node in &parsed.nodes {
    out.insert(
      node.id.clone(),
      TerraformResourceContract {
        node_id: node.id.clone(),
        label: node.address.clone(),
        resource_type: node.resource_type.clone(),
        stateful: node.stateful,
        prevent_destroy: node.prevent_destroy,
        force_new_attrs: node.force_new_attrs.clone(),
        public_ingress_rules: node.public_ingress_rules.clone(),
      },
    );
  }
  Ok(out)
}

// ============================================================================
// Normalized Terraform Model
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TfBlockKind {
  Resource,
  Data,
  Module,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum TfTier {
  Edge = 0,
  Network = 1,
  Compute = 2,
  Data = 3,
}

impl TfTier {
  const fn layer_id(self) -> &'static str {
    match self {
      Self::Edge => "layer_edge",
      Self::Network => "layer_network",
      Self::Compute => "layer_compute",
      Self::Data => "layer_data",
    }
  }

  const fn layer_name(self) -> &'static str {
    match self {
      Self::Edge => "Edge, DNS & Ingress",
      Self::Network => "Network & Security",
      Self::Compute => "Compute, Services & Modules",
      Self::Data => "Data, Messaging & Storage",
    }
  }

  const fn tone(self) -> Tone {
    match self {
      Self::Edge => Tone::Blue,
      Self::Network => Tone::Slate,
      Self::Compute => Tone::Teal,
      Self::Data => Tone::Purple,
    }
  }
}

#[derive(Debug, Clone)]
struct TfNode {
  id: String,
  /// Canonical Terraform address (`aws_db_instance.main`, `module.vpc`, `data.aws_ami.ubuntu`).
  address: String,
  block_kind: TfBlockKind,
  /// Resource / data type (e.g. `aws_db_instance`) or `"module"` for module blocks.
  resource_type: String,
  display_title: String,
  subtitle: Option<String>,
  tier: TfTier,
  tone: Tone,
  arch_shape: ArchShape,
  c4_kind: C4ElementKind,
  icon: &'static str,
  stateful: bool,
  prevent_destroy: bool,
  force_new_attrs: BTreeMap<String, String>,
  public_ingress_rules: BTreeMap<String, String>,
  /// Raw references to other Terraform addresses discovered in expressions / interpolations.
  implicit_refs: BTreeSet<String>,
  /// Explicit `depends_on = [...]` targets.
  explicit_depends: BTreeSet<String>,
}

#[derive(Debug, Clone)]
struct TfEdge {
  from_id: String,
  to_id: String,
  label: Option<String>,
  kind: EdgeKind,
}

#[derive(Debug, Clone)]
struct ParsedTerraform {
  nodes: Vec<TfNode>,
  edges: Vec<TfEdge>,
  providers: BTreeSet<String>,
  variable_count: usize,
  output_count: usize,
}

// ============================================================================
// Pure-Rust HCL2 & Terraform JSON Parser
// ============================================================================

#[derive(Debug, Clone)]
struct RawBlock {
  kind: String,
  labels: Vec<String>,
  line: usize,
  body: String,
}

fn parse_terraform_source(
  trimmed: &str,
  warnings: &mut Vec<ImportWarning>,
) -> Result<ParsedTerraform, ImportError> {
  if trimmed.starts_with('{') {
    return parse_terraform_json(trimmed, warnings);
  }
  parse_terraform_hcl(trimmed, warnings)
}

fn parse_terraform_hcl(
  src: &str,
  warnings: &mut Vec<ImportWarning>,
) -> Result<ParsedTerraform, ImportError> {
  let raw_blocks = scan_top_level_hcl_blocks(src)?;
  let mut providers: BTreeSet<String> = BTreeSet::new();
  let mut locals_refs: HashMap<String, BTreeSet<String>> = HashMap::new();
  let mut variable_count = 0usize;
  let mut output_count = 0usize;
  let mut nodes: Vec<TfNode> = Vec::new();
  let mut used_ids: HashSet<String> = HashSet::new();
  let mut id_seq = 0usize;

  for block in &raw_blocks {
    match block.kind.as_str() {
      "resource" => {
        if block.labels.len() < 2 {
          warnings.push(ImportWarning::new(
            block.line,
            "TF_INVALID_RESOURCE",
            "skipped `resource` block missing type or name label",
          ));
          continue;
        }
        let rtype = block.labels[0].trim();
        let rname = block.labels[1].trim();
        if let Some(prov) = infer_provider_from_type(rtype) {
          providers.insert(prov.to_owned());
        }
        let address = format!("{rtype}.{rname}");
        let node = build_tf_node_from_hcl(
          TfBlockKind::Resource,
          rtype,
          rname,
          address,
          &block.body,
          &mut used_ids,
          &mut id_seq,
        );
        nodes.push(node);
      }
      "data" => {
        if block.labels.len() < 2 {
          warnings.push(ImportWarning::new(
            block.line,
            "TF_INVALID_DATA",
            "skipped `data` block missing type or name label",
          ));
          continue;
        }
        let dtype = block.labels[0].trim();
        let dname = block.labels[1].trim();
        if let Some(prov) = infer_provider_from_type(dtype) {
          providers.insert(prov.to_owned());
        }
        let address = format!("data.{dtype}.{dname}");
        let node = build_tf_node_from_hcl(
          TfBlockKind::Data,
          dtype,
          dname,
          address,
          &block.body,
          &mut used_ids,
          &mut id_seq,
        );
        nodes.push(node);
      }
      "module" => {
        let Some(mname) = block
          .labels
          .first()
          .map(|s| s.trim())
          .filter(|s| !s.is_empty())
        else {
          warnings.push(ImportWarning::new(
            block.line,
            "TF_INVALID_MODULE",
            "skipped `module` block missing name label",
          ));
          continue;
        };
        let address = format!("module.{mname}");
        let node = build_tf_node_from_hcl(
          TfBlockKind::Module,
          "module",
          mname,
          address,
          &block.body,
          &mut used_ids,
          &mut id_seq,
        );
        if let Some(src_val) = extract_hcl_string_attr(&block.body, "source")
          && let Some(prov) = infer_provider_from_hint(&src_val)
        {
          providers.insert(prov.to_owned());
        }
        nodes.push(node);
      }
      "locals" => {
        extract_locals_refs(&block.body, &mut locals_refs);
      }
      "variable" => {
        variable_count += 1;
      }
      "output" => {
        output_count += 1;
      }
      "provider" => {
        if let Some(p) = block.labels.first()
          && let Some(norm) = normalize_provider_name(p)
        {
          providers.insert(norm.to_owned());
        }
      }
      "terraform" => {
        for p in ["aws", "google", "azurerm", "cloudflare", "kubernetes"] {
          if block.body.contains(p)
            && let Some(norm) = normalize_provider_name(p)
          {
            providers.insert(norm.to_owned());
          }
        }
      }
      "moved" | "import" | "removed" | "check" => {
        // Valid Terraform 1.1+ / OpenTofu lifecycle blocks; non-visual.
      }
      other => {
        warnings.push(ImportWarning::new(
          block.line,
          "TF_UNSUPPORTED_BLOCK",
          format!("ignored unsupported top-level Terraform block '{other}'"),
        ));
      }
    }
  }

  if nodes.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "no Terraform `resource`, `module`, or `data` blocks found".to_owned(),
    });
  }

  expand_locals_into_nodes(&mut nodes, &locals_refs);
  let edges = infer_terraform_edges(&nodes);
  order_nodes_by_barycenter(&mut nodes, &edges);

  Ok(ParsedTerraform {
    nodes,
    edges,
    providers,
    variable_count,
    output_count,
  })
}

fn scan_top_level_hcl_blocks(src: &str) -> Result<Vec<RawBlock>, ImportError> {
  let bytes = src.as_bytes();
  let mut i = 0usize;
  let mut line = 1usize;
  let mut blocks = Vec::new();

  while i < bytes.len() {
    skip_ws_and_comments(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }

    let block_line = line;
    let Some(kind) = read_hcl_ident(bytes, &mut i) else {
      // Skip stray tokens to next line or block so partial snippets still recover cleanly.
      while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
      }
      continue;
    };

    let mut labels = Vec::new();
    let mut found_brace = false;
    while i < bytes.len() {
      skip_ws_and_comments(bytes, &mut i, &mut line);
      if i >= bytes.len() {
        break;
      }
      match bytes[i] {
        b'"' => {
          let label = read_hcl_quoted_string(bytes, &mut i, &mut line)?;
          labels.push(label);
        }
        b'{' => {
          found_brace = true;
          i += 1;
          break;
        }
        b'=' => {
          // Stray top-level attribute (not a block) — skip to end of line.
          while i < bytes.len() && bytes[i] != b'\n' {
            i += 1;
          }
          break;
        }
        c if is_ident_start(c) => {
          if let Some(ident) = read_hcl_ident(bytes, &mut i) {
            labels.push(ident);
          }
        }
        _ => {
          i += 1;
        }
      }
    }

    if !found_brace {
      continue;
    }

    let body_start = i;
    let body_end = scan_matching_brace(bytes, &mut i, &mut line, block_line)?;
    let body = src[body_start..body_end].to_owned();
    blocks.push(RawBlock {
      kind,
      labels,
      line: block_line,
      body,
    });
  }

  Ok(blocks)
}

fn skip_ws_and_comments(bytes: &[u8], i: &mut usize, line: &mut usize) {
  while *i < bytes.len() {
    match bytes[*i] {
      b' ' | b'\t' | b'\r' => {
        *i += 1;
      }
      b'\n' => {
        *line += 1;
        *i += 1;
      }
      b'#' => {
        while *i < bytes.len() && bytes[*i] != b'\n' {
          *i += 1;
        }
      }
      b'/' if *i + 1 < bytes.len() && bytes[*i + 1] == b'/' => {
        *i += 2;
        while *i < bytes.len() && bytes[*i] != b'\n' {
          *i += 1;
        }
      }
      b'/' if *i + 1 < bytes.len() && bytes[*i + 1] == b'*' => {
        *i += 2;
        while *i + 1 < bytes.len() && !(bytes[*i] == b'*' && bytes[*i + 1] == b'/') {
          if bytes[*i] == b'\n' {
            *line += 1;
          }
          *i += 1;
        }
        *i = (*i + 2).min(bytes.len());
      }
      _ => break,
    }
  }
}

fn is_ident_start(b: u8) -> bool {
  b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_char(b: u8) -> bool {
  b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

fn read_hcl_ident(bytes: &[u8], i: &mut usize) -> Option<String> {
  if *i >= bytes.len() || !is_ident_start(bytes[*i]) {
    return None;
  }
  let start = *i;
  while *i < bytes.len() && is_ident_char(bytes[*i]) {
    *i += 1;
  }
  std::str::from_utf8(&bytes[start..*i])
    .ok()
    .map(ToOwned::to_owned)
}

fn read_hcl_quoted_string(
  bytes: &[u8],
  i: &mut usize,
  line: &mut usize,
) -> Result<String, ImportError> {
  let start_line = *line;
  *i += 1; // skip opening '"'
  let mut out = String::new();
  while *i < bytes.len() {
    let b = bytes[*i];
    if b == b'\\' && *i + 1 < bytes.len() {
      let next = bytes[*i + 1];
      match next {
        b'n' => out.push('\n'),
        b't' => out.push('\t'),
        b'"' => out.push('"'),
        b'\\' => out.push('\\'),
        other => {
          out.push('\\');
          out.push(other as char);
        }
      }
      *i += 2;
      continue;
    }
    if b == b'"' {
      *i += 1;
      return Ok(out);
    }
    if b == b'\n' {
      *line += 1;
    }
    // Preserve UTF-8 multi-byte chars cleanly.
    let rest = &bytes[*i..];
    if let Ok(s) = std::str::from_utf8(rest)
      && let Some(ch) = s.chars().next()
    {
      out.push(ch);
      *i += ch.len_utf8();
    } else {
      *i += 1;
    }
  }
  Err(ImportError::ParseError {
    line: start_line,
    message: "unterminated HCL string literal".to_owned(),
  })
}

/// Scans past a balanced `{ ... }` block body (handling strings, interpolations,
/// comments, and `<<EOF`/`<<-EOF` heredocs) and returns the index of the closing `}`.
fn scan_matching_brace(
  bytes: &[u8],
  i: &mut usize,
  line: &mut usize,
  open_line: usize,
) -> Result<usize, ImportError> {
  let mut depth = 1usize;
  while *i < bytes.len() {
    let b = bytes[*i];
    match b {
      b'\n' => {
        *line += 1;
        *i += 1;
      }
      b'#' => {
        while *i < bytes.len() && bytes[*i] != b'\n' {
          *i += 1;
        }
      }
      b'/' if *i + 1 < bytes.len() && bytes[*i + 1] == b'/' => {
        *i += 2;
        while *i < bytes.len() && bytes[*i] != b'\n' {
          *i += 1;
        }
      }
      b'/' if *i + 1 < bytes.len() && bytes[*i + 1] == b'*' => {
        *i += 2;
        while *i + 1 < bytes.len() && !(bytes[*i] == b'*' && bytes[*i + 1] == b'/') {
          if bytes[*i] == b'\n' {
            *line += 1;
          }
          *i += 1;
        }
        *i = (*i + 2).min(bytes.len());
      }
      b'"' => {
        skip_hcl_string(bytes, i, line);
      }
      b'<' if *i + 1 < bytes.len() && bytes[*i + 1] == b'<' => {
        if !try_skip_heredoc(bytes, i, line) {
          *i += 1;
        }
      }
      b'{' => {
        depth += 1;
        *i += 1;
      }
      b'}' => {
        depth -= 1;
        if depth == 0 {
          let close_pos = *i;
          *i += 1;
          return Ok(close_pos);
        }
        *i += 1;
      }
      _ => {
        *i += 1;
      }
    }
  }
  Err(ImportError::ParseError {
    line: open_line,
    message: "unclosed Terraform HCL block (missing '}')".to_owned(),
  })
}

fn skip_hcl_string(bytes: &[u8], i: &mut usize, line: &mut usize) {
  *i += 1; // opening '"'
  while *i < bytes.len() {
    let b = bytes[*i];
    if b == b'\\' && *i + 1 < bytes.len() {
      *i += 2;
      continue;
    }
    if b == b'$' && *i + 1 < bytes.len() && bytes[*i + 1] == b'{' {
      *i += 2;
      let mut interp_depth = 1usize;
      while *i < bytes.len() && interp_depth > 0 {
        match bytes[*i] {
          b'"' => skip_hcl_string(bytes, i, line),
          b'{' => {
            interp_depth += 1;
            *i += 1;
          }
          b'}' => {
            interp_depth -= 1;
            *i += 1;
          }
          b'\n' => {
            *line += 1;
            *i += 1;
          }
          _ => *i += 1,
        }
      }
      continue;
    }
    if b == b'"' {
      *i += 1;
      return;
    }
    if b == b'\n' {
      *line += 1;
    }
    *i += 1;
  }
}

fn try_skip_heredoc(bytes: &[u8], i: &mut usize, line: &mut usize) -> bool {
  let start = *i;
  let mut p = *i + 2;
  let indented = if p < bytes.len() && bytes[p] == b'-' {
    p += 1;
    true
  } else {
    false
  };
  let marker_start = p;
  while p < bytes.len()
    && (bytes[p].is_ascii_alphanumeric() || bytes[p] == b'_' || bytes[p] == b'-')
  {
    p += 1;
  }
  if p == marker_start {
    return false;
  }
  let marker = &bytes[marker_start..p];
  // Must be followed only by horizontal whitespace and newline.
  while p < bytes.len() && (bytes[p] == b' ' || bytes[p] == b'\t' || bytes[p] == b'\r') {
    p += 1;
  }
  if p >= bytes.len() || bytes[p] != b'\n' {
    return false;
  }
  p += 1;
  *line += 1;

  while p < bytes.len() {
    let line_start = p;
    while p < bytes.len() && bytes[p] != b'\n' {
      p += 1;
    }
    let mut line_slice = &bytes[line_start..p];
    if line_slice.ends_with(b"\r") {
      line_slice = &line_slice[..line_slice.len() - 1];
    }
    let candidate = if indented {
      trim_ascii_leading_ws(line_slice)
    } else {
      line_slice
    };
    if p < bytes.len() && bytes[p] == b'\n' {
      p += 1;
      *line += 1;
    }
    if candidate == marker {
      *i = p;
      return true;
    }
  }
  *i = start;
  false
}

fn trim_ascii_leading_ws(mut s: &[u8]) -> &[u8] {
  while let Some(&first) = s.first() {
    if first == b' ' || first == b'\t' {
      s = &s[1..];
    } else {
      break;
    }
  }
  s
}

// ============================================================================
// Terraform JSON (`.tf.json`) Parser
// ============================================================================

fn parse_terraform_json(
  src: &str,
  warnings: &mut Vec<ImportWarning>,
) -> Result<ParsedTerraform, ImportError> {
  let root: Value = serde_json::from_str(src).map_err(|e| ImportError::ParseError {
    line: e.line().max(1),
    message: format!("invalid Terraform JSON: {e}"),
  })?;
  let Some(obj) = root.as_object() else {
    return Err(ImportError::ParseError {
      line: 1,
      message: "Terraform JSON root must be a JSON object".to_owned(),
    });
  };

  let mut providers: BTreeSet<String> = BTreeSet::new();
  let mut locals_refs: HashMap<String, BTreeSet<String>> = HashMap::new();
  let mut nodes: Vec<TfNode> = Vec::new();
  let mut used_ids: HashSet<String> = HashSet::new();
  let mut id_seq = 0usize;

  let variable_count = count_json_named_entries(obj.get("variable"));
  let output_count = count_json_named_entries(obj.get("output"));

  if let Some(prov_val) = obj.get("provider") {
    for entry in iter_json_objects(prov_val) {
      for key in entry.keys() {
        if let Some(norm) = normalize_provider_name(key) {
          providers.insert(norm.to_owned());
        }
      }
    }
  }

  if let Some(locals_val) = obj.get("locals") {
    for entry in iter_json_objects(locals_val) {
      for (k, v) in entry {
        let mut refs = BTreeSet::new();
        collect_json_refs(v, &mut refs);
        locals_refs.entry(k.clone()).or_default().extend(refs);
      }
    }
  }

  if let Some(res_val) = obj.get("resource") {
    for type_map in iter_json_objects(res_val) {
      for (rtype, names_val) in type_map {
        for name_map in iter_json_objects(names_val) {
          for (rname, body_val) in name_map {
            if let Some(prov) = infer_provider_from_type(rtype) {
              providers.insert(prov.to_owned());
            }
            let address = format!("{rtype}.{rname}");
            let node = build_tf_node_from_json(
              TfBlockKind::Resource,
              rtype,
              rname,
              address,
              body_val,
              &mut used_ids,
              &mut id_seq,
            );
            nodes.push(node);
          }
        }
      }
    }
  }

  if let Some(data_val) = obj.get("data") {
    for type_map in iter_json_objects(data_val) {
      for (dtype, names_val) in type_map {
        for name_map in iter_json_objects(names_val) {
          for (dname, body_val) in name_map {
            if let Some(prov) = infer_provider_from_type(dtype) {
              providers.insert(prov.to_owned());
            }
            let address = format!("data.{dtype}.{dname}");
            let node = build_tf_node_from_json(
              TfBlockKind::Data,
              dtype,
              dname,
              address,
              body_val,
              &mut used_ids,
              &mut id_seq,
            );
            nodes.push(node);
          }
        }
      }
    }
  }

  if let Some(mod_val) = obj.get("module") {
    for mod_map in iter_json_objects(mod_val) {
      for (mname, body_val) in mod_map {
        if let Some(src_str) = body_val.get("source").and_then(Value::as_str)
          && let Some(prov) = infer_provider_from_hint(src_str)
        {
          providers.insert(prov.to_owned());
        }
        let address = format!("module.{mname}");
        let node = build_tf_node_from_json(
          TfBlockKind::Module,
          "module",
          mname,
          address,
          body_val,
          &mut used_ids,
          &mut id_seq,
        );
        nodes.push(node);
      }
    }
  }

  if nodes.is_empty() {
    warnings.push(ImportWarning::new(
      1,
      "TF_EMPTY_JSON",
      "Terraform JSON contained no resource, module, or data declarations",
    ));
    return Err(ImportError::ParseError {
      line: 1,
      message: "no Terraform `resource`, `module`, or `data` entries found in JSON".to_owned(),
    });
  }

  expand_locals_into_nodes(&mut nodes, &locals_refs);
  let edges = infer_terraform_edges(&nodes);
  order_nodes_by_barycenter(&mut nodes, &edges);

  Ok(ParsedTerraform {
    nodes,
    edges,
    providers,
    variable_count,
    output_count,
  })
}

fn iter_json_objects(val: &Value) -> Vec<&serde_json::Map<String, Value>> {
  match val {
    Value::Object(m) => vec![m],
    Value::Array(arr) => arr.iter().filter_map(Value::as_object).collect(),
    _ => Vec::new(),
  }
}

fn count_json_named_entries(val: Option<&Value>) -> usize {
  let Some(v) = val else {
    return 0;
  };
  iter_json_objects(v).into_iter().map(|m| m.len()).sum()
}

// ============================================================================
// Attribute, Reference, Security Rule & Node Extraction
// ============================================================================

fn build_tf_node_from_hcl(
  block_kind: TfBlockKind,
  resource_type: &str,
  name: &str,
  address: String,
  body: &str,
  used_ids: &mut HashSet<String>,
  id_seq: &mut usize,
) -> TfNode {
  let id = unique_node_id(&address, used_ids, id_seq);
  let attrs = extract_top_level_hcl_scalars(body);
  let source_hint = attrs.get("source").map(String::as_str);
  let engine_hint = attrs
    .get("engine")
    .or_else(|| attrs.get("database_version"))
    .or_else(|| attrs.get("runtime"))
    .map(String::as_str);

  let (tier, icon, arch_shape, c4_kind, tone, stateful) =
    classify_terraform_resource(block_kind, resource_type, name, source_hint, engine_hint);

  let prevent_destroy = extract_hcl_prevent_destroy(body);
  let force_new_attrs = extract_force_new_attrs(stateful, &attrs);
  let public_ingress_rules = extract_hcl_public_ingress(resource_type, body, &attrs);
  let explicit_depends = extract_hcl_depends_on(body);
  let mut implicit_refs = BTreeSet::new();
  collect_hcl_refs(body, &mut implicit_refs);
  implicit_refs.remove(&address);
  for dep in &explicit_depends {
    implicit_refs.remove(dep);
  }

  let display_title = format_display_title(block_kind, resource_type, name);
  let subtitle = format_tf_subtitle(block_kind, resource_type, &attrs, &public_ingress_rules);

  TfNode {
    id,
    address,
    block_kind,
    resource_type: resource_type.to_owned(),
    display_title,
    subtitle,
    tier,
    tone,
    arch_shape,
    c4_kind,
    icon,
    stateful,
    prevent_destroy,
    force_new_attrs,
    public_ingress_rules,
    implicit_refs,
    explicit_depends,
  }
}

fn build_tf_node_from_json(
  block_kind: TfBlockKind,
  resource_type: &str,
  name: &str,
  address: String,
  body: &Value,
  used_ids: &mut HashSet<String>,
  id_seq: &mut usize,
) -> TfNode {
  let id = unique_node_id(&address, used_ids, id_seq);
  let mut attrs = BTreeMap::new();
  let mut explicit_depends = BTreeSet::new();
  let mut prevent_destroy = false;

  if let Some(obj) = body.as_object() {
    for (k, v) in obj {
      if k == "depends_on"
        && let Some(arr) = v.as_array()
      {
        for item in arr {
          if let Some(s) = item.as_str() {
            let trimmed = strip_interpolation_wrap(s);
            if !trimmed.is_empty() {
              explicit_depends.insert(trimmed.to_owned());
            }
          }
        }
      } else if k == "lifecycle" {
        for lc in iter_json_objects(v) {
          if lc.get("prevent_destroy").and_then(Value::as_bool) == Some(true) {
            prevent_destroy = true;
          }
        }
      } else if let Some(s) = json_scalar_string(v) {
        attrs.insert(k.clone(), s);
      }
    }
  }

  let source_hint = attrs.get("source").map(String::as_str);
  let engine_hint = attrs
    .get("engine")
    .or_else(|| attrs.get("database_version"))
    .or_else(|| attrs.get("runtime"))
    .map(String::as_str);

  let (tier, icon, arch_shape, c4_kind, tone, stateful) =
    classify_terraform_resource(block_kind, resource_type, name, source_hint, engine_hint);

  let force_new_attrs = extract_force_new_attrs(stateful, &attrs);
  let public_ingress_rules = extract_json_public_ingress(resource_type, body, &attrs);
  let mut implicit_refs = BTreeSet::new();
  collect_json_refs(body, &mut implicit_refs);
  implicit_refs.remove(&address);
  for dep in &explicit_depends {
    implicit_refs.remove(dep);
  }

  let display_title = format_display_title(block_kind, resource_type, name);
  let subtitle = format_tf_subtitle(block_kind, resource_type, &attrs, &public_ingress_rules);

  TfNode {
    id,
    address,
    block_kind,
    resource_type: resource_type.to_owned(),
    display_title,
    subtitle,
    tier,
    tone,
    arch_shape,
    c4_kind,
    icon,
    stateful,
    prevent_destroy,
    force_new_attrs,
    public_ingress_rules,
    implicit_refs,
    explicit_depends,
  }
}

fn json_scalar_string(v: &Value) -> Option<String> {
  match v {
    Value::String(s) => {
      let t = s.trim();
      (!t.is_empty()).then(|| t.to_owned())
    }
    Value::Number(n) => Some(n.to_string()),
    Value::Bool(b) => Some(b.to_string()),
    _ => None,
  }
}

fn strip_interpolation_wrap(s: &str) -> &str {
  let t = s.trim();
  if let Some(inner) = t.strip_prefix("${").and_then(|x| x.strip_suffix('}')) {
    inner.trim()
  } else {
    t
  }
}

fn unique_node_id(address: &str, used: &mut HashSet<String>, seq: &mut usize) -> String {
  let raw = address.replace(['.', '-'], "_").to_ascii_lowercase();
  let base = sanitize_id(&raw, "tf_node", seq);
  if used.insert(base.clone()) {
    return base;
  }
  let mut n = 2usize;
  loop {
    let cand = format!("{base}_{n}");
    if used.insert(cand.clone()) {
      return cand;
    }
    n += 1;
  }
}

/// Extracts top-level `key = "val"` / `key = 123` / `key = true` attributes from
/// an HCL block body without descending into nested `{ ... }` blocks.
fn extract_top_level_hcl_scalars(body: &str) -> BTreeMap<String, String> {
  let mut out = BTreeMap::new();
  let bytes = body.as_bytes();
  let mut i = 0usize;
  let mut line = 1usize;

  while i < bytes.len() {
    skip_ws_and_comments(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }

    let Some(key) = read_hcl_ident(bytes, &mut i) else {
      i += 1;
      continue;
    };

    skip_ws_and_comments(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }

    if bytes[i] == b'=' {
      i += 1;
      skip_ws_and_comments(bytes, &mut i, &mut line);
      if i >= bytes.len() {
        break;
      }
      match bytes[i] {
        b'"' => {
          if let Ok(val) = read_hcl_quoted_string(bytes, &mut i, &mut line)
            && !val.contains("${")
            && !val.is_empty()
          {
            out.entry(key).or_insert(val);
          }
        }
        b'{' => {
          let open_line = line;
          i += 1;
          let _ = scan_matching_brace(bytes, &mut i, &mut line, open_line);
        }
        b'[' => {
          skip_balanced(bytes, &mut i, &mut line, b'[', b']');
        }
        b'<' if i + 1 < bytes.len() && bytes[i + 1] == b'<' => {
          if !try_skip_heredoc(bytes, &mut i, &mut line) {
            i += 1;
          }
        }
        _ => {
          let start = i;
          while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'#' {
            if bytes[i] == b'/'
              && i + 1 < bytes.len()
              && (bytes[i + 1] == b'/' || bytes[i + 1] == b'*')
            {
              break;
            }
            if bytes[i] == b'(' {
              skip_balanced(bytes, &mut i, &mut line, b'(', b')');
              continue;
            }
            i += 1;
          }
          if let Ok(raw_expr) = std::str::from_utf8(&bytes[start..i]) {
            let val = raw_expr.trim();
            if val == "true"
              || val == "false"
              || (!val.is_empty()
                && val
                  .bytes()
                  .all(|b| b.is_ascii_digit() || b == b'-' || b == b'.'))
            {
              out.entry(key).or_insert_with(|| val.to_owned());
            }
          }
        }
      }
    } else {
      // Nested block header (`ingress { ... }`, `lifecycle { ... }`) — skip entire block.
      while i < bytes.len() && bytes[i] != b'{' && bytes[i] != b'\n' {
        if bytes[i] == b'"' {
          skip_hcl_string(bytes, &mut i, &mut line);
        } else {
          i += 1;
        }
      }
      if i < bytes.len() && bytes[i] == b'{' {
        let open_line = line;
        i += 1;
        let _ = scan_matching_brace(bytes, &mut i, &mut line, open_line);
      }
    }
  }
  out
}

fn extract_hcl_string_attr(body: &str, key: &str) -> Option<String> {
  extract_top_level_hcl_scalars(body).remove(key)
}

fn skip_balanced(bytes: &[u8], i: &mut usize, line: &mut usize, open: u8, close: u8) {
  if *i >= bytes.len() || bytes[*i] != open {
    return;
  }
  *i += 1;
  let mut depth = 1usize;
  while *i < bytes.len() && depth > 0 {
    let b = bytes[*i];
    if b == b'"' {
      skip_hcl_string(bytes, i, line);
      continue;
    }
    if b == b'#' {
      while *i < bytes.len() && bytes[*i] != b'\n' {
        *i += 1;
      }
      continue;
    }
    if b == b'\n' {
      *line += 1;
    } else if b == open {
      depth += 1;
    } else if b == close {
      depth -= 1;
    }
    *i += 1;
  }
}

/// Finds all direct nested blocks with a given block keyword (e.g. `ingress`, `lifecycle`, `allow`).
fn extract_nested_hcl_blocks(body: &str, target_keyword: &str) -> Vec<String> {
  let mut found = Vec::new();
  let bytes = body.as_bytes();
  let mut i = 0usize;
  let mut line = 1usize;

  while i < bytes.len() {
    skip_ws_and_comments(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }
    let Some(ident) = read_hcl_ident(bytes, &mut i) else {
      i += 1;
      continue;
    };
    skip_ws_and_comments(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }
    if bytes[i] == b'=' {
      // Attribute assignment — skip RHS value.
      i += 1;
      skip_ws_and_comments(bytes, &mut i, &mut line);
      if i < bytes.len() {
        match bytes[i] {
          b'"' => skip_hcl_string(bytes, &mut i, &mut line),
          b'{' => {
            let open_line = line;
            i += 1;
            let _ = scan_matching_brace(bytes, &mut i, &mut line, open_line);
          }
          b'[' => skip_balanced(bytes, &mut i, &mut line, b'[', b']'),
          b'<' if i + 1 < bytes.len() && bytes[i + 1] == b'<' => {
            if !try_skip_heredoc(bytes, &mut i, &mut line) {
              i += 1;
            }
          }
          _ => {
            while i < bytes.len() && bytes[i] != b'\n' {
              i += 1;
            }
          }
        }
      }
      continue;
    }

    // Nested block: skip optional labels until `{`.
    while i < bytes.len() && bytes[i] != b'{' && bytes[i] != b'\n' {
      if bytes[i] == b'"' {
        skip_hcl_string(bytes, &mut i, &mut line);
      } else {
        i += 1;
      }
    }
    if i < bytes.len() && bytes[i] == b'{' {
      let open_line = line;
      i += 1;
      let start = i;
      if let Ok(end) = scan_matching_brace(bytes, &mut i, &mut line, open_line)
        && ident == target_keyword
      {
        found.push(body[start..end].to_owned());
      }
    }
  }

  found
}

fn extract_hcl_prevent_destroy(body: &str) -> bool {
  for lc_body in extract_nested_hcl_blocks(body, "lifecycle") {
    let attrs = extract_top_level_hcl_scalars(&lc_body);
    if attrs.get("prevent_destroy").map(String::as_str) == Some("true") {
      return true;
    }
  }
  false
}

fn extract_hcl_depends_on(body: &str) -> BTreeSet<String> {
  let mut out = BTreeSet::new();
  let bytes = body.as_bytes();
  let mut i = 0usize;
  let mut line = 1usize;

  while i < bytes.len() {
    skip_ws_and_comments(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }
    let Some(ident) = read_hcl_ident(bytes, &mut i) else {
      i += 1;
      continue;
    };
    skip_ws_and_comments(bytes, &mut i, &mut line);
    if ident == "depends_on" && i < bytes.len() && bytes[i] == b'=' {
      i += 1;
      skip_ws_and_comments(bytes, &mut i, &mut line);
      if i < bytes.len() && bytes[i] == b'[' {
        let start = i + 1;
        skip_balanced(bytes, &mut i, &mut line, b'[', b']');
        let end = i.saturating_sub(1);
        if start < end {
          collect_hcl_refs(&body[start..end], &mut out);
        }
      }
    } else if i < bytes.len() && bytes[i] == b'{' {
      let open_line = line;
      i += 1;
      let _ = scan_matching_brace(bytes, &mut i, &mut line, open_line);
    } else if i < bytes.len() && bytes[i] == b'=' {
      i += 1;
      skip_ws_and_comments(bytes, &mut i, &mut line);
      if i < bytes.len() {
        match bytes[i] {
          b'"' => skip_hcl_string(bytes, &mut i, &mut line),
          b'{' => {
            let open_line = line;
            i += 1;
            let _ = scan_matching_brace(bytes, &mut i, &mut line, open_line);
          }
          b'[' => skip_balanced(bytes, &mut i, &mut line, b'[', b']'),
          b'<' if i + 1 < bytes.len() && bytes[i + 1] == b'<' => {
            if !try_skip_heredoc(bytes, &mut i, &mut line) {
              i += 1;
            }
          }
          _ => {
            while i < bytes.len() && bytes[i] != b'\n' {
              i += 1;
            }
          }
        }
      }
    }
  }
  out
}

fn extract_hcl_string_list_attr(body: &str, key: &str) -> Vec<String> {
  let bytes = body.as_bytes();
  let mut i = 0usize;
  let mut line = 1usize;

  while i < bytes.len() {
    skip_ws_and_comments(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }
    let Some(ident) = read_hcl_ident(bytes, &mut i) else {
      i += 1;
      continue;
    };
    skip_ws_and_comments(bytes, &mut i, &mut line);
    if ident == key && i < bytes.len() && bytes[i] == b'=' {
      i += 1;
      skip_ws_and_comments(bytes, &mut i, &mut line);
      if i < bytes.len() && bytes[i] == b'[' {
        let start = i + 1;
        skip_balanced(bytes, &mut i, &mut line, b'[', b']');
        let end = i.saturating_sub(1);
        if start < end {
          return parse_hcl_string_items(&body[start..end]);
        }
      }
    } else if i < bytes.len() && bytes[i] == b'{' {
      let open_line = line;
      i += 1;
      let _ = scan_matching_brace(bytes, &mut i, &mut line, open_line);
    } else if i < bytes.len() && bytes[i] == b'=' {
      i += 1;
      skip_ws_and_comments(bytes, &mut i, &mut line);
      if i < bytes.len() {
        match bytes[i] {
          b'"' => skip_hcl_string(bytes, &mut i, &mut line),
          b'{' => {
            let open_line = line;
            i += 1;
            let _ = scan_matching_brace(bytes, &mut i, &mut line, open_line);
          }
          b'[' => skip_balanced(bytes, &mut i, &mut line, b'[', b']'),
          _ => {
            while i < bytes.len() && bytes[i] != b'\n' {
              i += 1;
            }
          }
        }
      }
    }
  }
  Vec::new()
}

fn parse_hcl_string_items(slice: &str) -> Vec<String> {
  let bytes = slice.as_bytes();
  let mut i = 0usize;
  let mut line = 1usize;
  let mut items = Vec::new();
  while i < bytes.len() {
    skip_ws_and_comments(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }
    if bytes[i] == b'"' {
      if let Ok(s) = read_hcl_quoted_string(bytes, &mut i, &mut line)
        && !s.trim().is_empty()
      {
        items.push(s.trim().to_owned());
      }
    } else {
      i += 1;
    }
  }
  items
}

fn extract_locals_refs(body: &str, locals_refs: &mut HashMap<String, BTreeSet<String>>) {
  let bytes = body.as_bytes();
  let mut i = 0usize;
  let mut line = 1usize;
  while i < bytes.len() {
    skip_ws_and_comments(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }
    let Some(key) = read_hcl_ident(bytes, &mut i) else {
      i += 1;
      continue;
    };
    skip_ws_and_comments(bytes, &mut i, &mut line);
    if i >= bytes.len() || bytes[i] != b'=' {
      continue;
    }
    i += 1;
    let expr_start = i;
    skip_ws_and_comments(bytes, &mut i, &mut line);
    if i < bytes.len() {
      match bytes[i] {
        b'{' => {
          let open_line = line;
          i += 1;
          let _ = scan_matching_brace(bytes, &mut i, &mut line, open_line);
        }
        b'[' => skip_balanced(bytes, &mut i, &mut line, b'[', b']'),
        b'"' => skip_hcl_string(bytes, &mut i, &mut line),
        _ => {
          while i < bytes.len() && bytes[i] != b'\n' {
            if bytes[i] == b'(' {
              skip_balanced(bytes, &mut i, &mut line, b'(', b')');
              continue;
            }
            if bytes[i] == b'"' {
              skip_hcl_string(bytes, &mut i, &mut line);
              continue;
            }
            i += 1;
          }
        }
      }
    }
    let expr_slice = &body[expr_start..i.min(bytes.len())];
    let mut refs = BTreeSet::new();
    collect_hcl_refs(expr_slice, &mut refs);
    locals_refs.entry(key).or_default().extend(refs);
  }
}

/// Scans an HCL expression/body (including `${...}` template interpolations inside
/// strings, while skipping comments and plain string text) for Terraform address
/// references: `data.<type>.<name>`, `module.<name>`, `local.<name>`, and
/// `<resource_type>.<name>`.
fn collect_hcl_refs(src: &str, out: &mut BTreeSet<String>) {
  let bytes = src.as_bytes();
  let mut i = 0usize;
  while i < bytes.len() {
    match bytes[i] {
      b'#' => {
        while i < bytes.len() && bytes[i] != b'\n' {
          i += 1;
        }
      }
      b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
        i += 2;
        while i < bytes.len() && bytes[i] != b'\n' {
          i += 1;
        }
      }
      b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
        i += 2;
        while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
          i += 1;
        }
        i = (i + 2).min(bytes.len());
      }
      b'"' => {
        i += 1;
        while i < bytes.len() {
          if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
          }
          if bytes[i] == b'$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            i += 2;
            let interp_start = i;
            let mut depth = 1usize;
            let mut dummy_line = 1usize;
            while i < bytes.len() && depth > 0 {
              match bytes[i] {
                b'"' => skip_hcl_string(bytes, &mut i, &mut dummy_line),
                b'{' => {
                  depth += 1;
                  i += 1;
                }
                b'}' => {
                  depth -= 1;
                  i += 1;
                }
                _ => i += 1,
              }
            }
            let interp_end = i.saturating_sub(1);
            if interp_start < interp_end {
              collect_hcl_refs(&src[interp_start..interp_end], out);
            }
            continue;
          }
          if bytes[i] == b'"' {
            i += 1;
            break;
          }
          i += 1;
        }
      }
      c if is_ident_start(c) => {
        let start = i;
        while i < bytes.len() && is_ident_char(bytes[i]) {
          i += 1;
        }
        let Ok(first) = std::str::from_utf8(&bytes[start..i]) else {
          continue;
        };
        if i >= bytes.len() || bytes[i] != b'.' {
          continue;
        }
        // Read dot-separated segments (`a.b.c`).
        let mut segs: Vec<&str> = vec![first];
        while i < bytes.len() && bytes[i] == b'.' {
          let dot_pos = i;
          i += 1;
          if i < bytes.len() && is_ident_start(bytes[i]) {
            let s_start = i;
            while i < bytes.len() && is_ident_char(bytes[i]) {
              i += 1;
            }
            if let Ok(seg) = std::str::from_utf8(&bytes[s_start..i]) {
              segs.push(seg);
            }
            // Skip optional `[0]` / `["k"]` / `[*]` index after segment before next `.`.
            if i < bytes.len() && bytes[i] == b'[' {
              let mut dummy_line = 1usize;
              skip_balanced(bytes, &mut i, &mut dummy_line, b'[', b']');
            }
          } else {
            i = dot_pos + 1;
            break;
          }
        }
        record_segmented_ref(&segs, out);
      }
      _ => {
        i += 1;
      }
    }
  }
}

fn collect_json_refs(val: &Value, out: &mut BTreeSet<String>) {
  match val {
    Value::String(s) => {
      // Terraform JSON uses `${aws_vpc.main.id}` template syntax.
      let bytes = s.as_bytes();
      let mut i = 0usize;
      while i + 1 < bytes.len() {
        if bytes[i] == b'$' && bytes[i + 1] == b'{' {
          i += 2;
          let start = i;
          let mut depth = 1usize;
          while i < bytes.len() && depth > 0 {
            if bytes[i] == b'{' {
              depth += 1;
            } else if bytes[i] == b'}' {
              depth -= 1;
            }
            i += 1;
          }
          let end = i.saturating_sub(1);
          if start < end {
            collect_hcl_refs(&s[start..end], out);
          }
        } else {
          i += 1;
        }
      }
    }
    Value::Array(arr) => {
      for item in arr {
        collect_json_refs(item, out);
      }
    }
    Value::Object(map) => {
      for v in map.values() {
        collect_json_refs(v, out);
      }
    }
    _ => {}
  }
}

fn record_segmented_ref(segs: &[&str], out: &mut BTreeSet<String>) {
  if segs.len() < 2 {
    return;
  }
  match segs[0] {
    "var" | "each" | "count" | "self" | "path" | "terraform" => {}
    "local" => {
      out.insert(format!("local.{}", segs[1]));
    }
    "module" => {
      out.insert(format!("module.{}", segs[1]));
    }
    "data" => {
      if segs.len() >= 3 {
        out.insert(format!("data.{}.{}", segs[1], segs[2]));
      }
    }
    rtype => {
      // Terraform resource types always contain an underscore (`aws_vpc`, `google_sql_...`, `null_resource`).
      if rtype.contains('_') {
        out.insert(format!("{rtype}.{}", segs[1]));
      }
    }
  }
}

fn expand_locals_into_nodes(nodes: &mut [TfNode], locals_refs: &HashMap<String, BTreeSet<String>>) {
  if locals_refs.is_empty() {
    return;
  }
  // Transitive closure over `local.*` with cycle guard.
  let mut resolved: HashMap<String, BTreeSet<String>> = HashMap::new();
  for key in locals_refs.keys() {
    let mut visited = HashSet::new();
    let mut acc = BTreeSet::new();
    resolve_local_recursive(key, locals_refs, &mut visited, &mut acc);
    resolved.insert(format!("local.{key}"), acc);
  }

  for node in nodes {
    let mut extra = BTreeSet::new();
    for r in &node.implicit_refs {
      if let Some(targets) = resolved.get(r) {
        extra.extend(targets.iter().cloned());
      }
    }
    extra.remove(&node.address);
    node.implicit_refs.extend(extra);
  }
}

fn resolve_local_recursive(
  key: &str,
  locals_refs: &HashMap<String, BTreeSet<String>>,
  visited: &mut HashSet<String>,
  acc: &mut BTreeSet<String>,
) {
  if !visited.insert(key.to_owned()) {
    return;
  }
  let Some(direct) = locals_refs.get(key) else {
    return;
  };
  for target in direct {
    if let Some(nested_key) = target.strip_prefix("local.") {
      resolve_local_recursive(nested_key, locals_refs, visited, acc);
    } else {
      acc.insert(target.clone());
    }
  }
}

// ============================================================================
// Security Group / Firewall Public Ingress Extraction (for Breaking Diff)
// ============================================================================

fn is_public_cidr(cidr: &str) -> bool {
  let norm = cidr.trim().to_ascii_lowercase();
  matches!(
    norm.as_str(),
    "0.0.0.0/0" | "::/0" | "*" | "internet" | "any"
  )
}

fn format_port_range(from_port: Option<&str>, to_port: Option<&str>) -> String {
  match (from_port, to_port) {
    (Some(f), Some(t)) if f == t => {
      if f == "0" || f == "-1" {
        "all".to_owned()
      } else {
        f.to_owned()
      }
    }
    (Some(f), Some(t)) => format!("{f}-{t}"),
    (Some(f), None) | (None, Some(f)) => f.to_owned(),
    (None, None) => "all".to_owned(),
  }
}

fn normalize_proto(raw: Option<&str>) -> String {
  match raw.map(str::trim) {
    None | Some("") | Some("-1") | Some("all") | Some("*") => "all".to_owned(),
    Some(p) => p.to_ascii_lowercase(),
  }
}

fn extract_hcl_public_ingress(
  resource_type: &str,
  body: &str,
  top_attrs: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
  let mut rules = BTreeMap::new();

  match resource_type {
    "aws_security_group" => {
      for ingress_body in extract_nested_hcl_blocks(body, "ingress") {
        let attrs = extract_top_level_hcl_scalars(&ingress_body);
        let mut cidrs = extract_hcl_string_list_attr(&ingress_body, "cidr_blocks");
        cidrs.extend(extract_hcl_string_list_attr(
          &ingress_body,
          "ipv6_cidr_blocks",
        ));
        let pub_cidrs: Vec<String> = cidrs.into_iter().filter(|c| is_public_cidr(c)).collect();
        if !pub_cidrs.is_empty() {
          let proto = normalize_proto(attrs.get("protocol").map(String::as_str));
          let port = format_port_range(
            attrs.get("from_port").map(String::as_str),
            attrs.get("to_port").map(String::as_str),
          );
          rules.insert(format!("{proto}:{port}"), pub_cidrs.join(","));
        }
      }
    }
    "aws_security_group_rule" => {
      if top_attrs
        .get("type")
        .is_some_and(|t| t.eq_ignore_ascii_case("ingress"))
      {
        let mut cidrs = extract_hcl_string_list_attr(body, "cidr_blocks");
        cidrs.extend(extract_hcl_string_list_attr(body, "ipv6_cidr_blocks"));
        let pub_cidrs: Vec<String> = cidrs.into_iter().filter(|c| is_public_cidr(c)).collect();
        if !pub_cidrs.is_empty() {
          let proto = normalize_proto(top_attrs.get("protocol").map(String::as_str));
          let port = format_port_range(
            top_attrs.get("from_port").map(String::as_str),
            top_attrs.get("to_port").map(String::as_str),
          );
          rules.insert(format!("{proto}:{port}"), pub_cidrs.join(","));
        }
      }
    }
    "aws_vpc_security_group_ingress_rule" => {
      let mut pub_cidrs = Vec::new();
      if let Some(c4) = top_attrs.get("cidr_ipv4")
        && is_public_cidr(c4)
      {
        pub_cidrs.push(c4.clone());
      }
      if let Some(c6) = top_attrs.get("cidr_ipv6")
        && is_public_cidr(c6)
      {
        pub_cidrs.push(c6.clone());
      }
      if !pub_cidrs.is_empty() {
        let proto = normalize_proto(top_attrs.get("ip_protocol").map(String::as_str));
        let port = format_port_range(
          top_attrs.get("from_port").map(String::as_str),
          top_attrs.get("to_port").map(String::as_str),
        );
        rules.insert(format!("{proto}:{port}"), pub_cidrs.join(","));
      }
    }
    "google_compute_firewall" => {
      let dir = top_attrs
        .get("direction")
        .map(String::as_str)
        .unwrap_or("INGRESS");
      if dir.eq_ignore_ascii_case("INGRESS") {
        let ranges = extract_hcl_string_list_attr(body, "source_ranges");
        let pub_cidrs: Vec<String> = ranges.into_iter().filter(|c| is_public_cidr(c)).collect();
        if !pub_cidrs.is_empty() {
          let allow_blocks = extract_nested_hcl_blocks(body, "allow");
          if allow_blocks.is_empty() {
            rules.insert("all:all".to_owned(), pub_cidrs.join(","));
          } else {
            for ab in allow_blocks {
              let a_attrs = extract_top_level_hcl_scalars(&ab);
              let proto = normalize_proto(a_attrs.get("protocol").map(String::as_str));
              let ports = extract_hcl_string_list_attr(&ab, "ports");
              if ports.is_empty() {
                rules.insert(format!("{proto}:all"), pub_cidrs.join(","));
              } else {
                for p in ports {
                  rules.insert(format!("{proto}:{p}"), pub_cidrs.join(","));
                }
              }
            }
          }
        }
      }
    }
    "azurerm_network_security_rule" => {
      let inbound = top_attrs
        .get("direction")
        .is_some_and(|d| d.eq_ignore_ascii_case("Inbound"));
      let allow = top_attrs
        .get("access")
        .is_some_and(|a| a.eq_ignore_ascii_case("Allow"));
      if inbound && allow {
        let mut pub_cidrs = Vec::new();
        if let Some(p) = top_attrs.get("source_address_prefix")
          && is_public_cidr(p)
        {
          pub_cidrs.push(p.clone());
        }
        for p in extract_hcl_string_list_attr(body, "source_address_prefixes") {
          if is_public_cidr(&p) {
            pub_cidrs.push(p);
          }
        }
        if !pub_cidrs.is_empty() {
          let proto = normalize_proto(top_attrs.get("protocol").map(String::as_str));
          let port = top_attrs
            .get("destination_port_range")
            .cloned()
            .unwrap_or_else(|| "all".to_owned());
          let norm_port = if port == "*" { "all".to_owned() } else { port };
          rules.insert(format!("{proto}:{norm_port}"), pub_cidrs.join(","));
        }
      }
    }
    _ => {}
  }

  rules
}

fn extract_json_public_ingress(
  resource_type: &str,
  body: &Value,
  top_attrs: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
  let mut rules = BTreeMap::new();
  let Some(obj) = body.as_object() else {
    return rules;
  };
  if resource_type == "aws_security_group"
    && let Some(ingress_val) = obj.get("ingress")
  {
    for ing in iter_json_objects(ingress_val) {
      let mut pub_cidrs = Vec::new();
      for key in ["cidr_blocks", "ipv6_cidr_blocks"] {
        if let Some(arr) = ing.get(key).and_then(Value::as_array) {
          for v in arr {
            if let Some(s) = v.as_str()
              && is_public_cidr(s)
            {
              pub_cidrs.push(s.trim().to_owned());
            }
          }
        }
      }
      if !pub_cidrs.is_empty() {
        let proto = normalize_proto(ing.get("protocol").and_then(Value::as_str));
        let from_p = ing.get("from_port").and_then(json_scalar_string);
        let to_p = ing.get("to_port").and_then(json_scalar_string);
        let port = format_port_range(from_p.as_deref(), to_p.as_deref());
        rules.insert(format!("{proto}:{port}"), pub_cidrs.join(","));
      }
    }
  } else if resource_type == "aws_vpc_security_group_ingress_rule" {
    let mut pub_cidrs = Vec::new();
    for k in ["cidr_ipv4", "cidr_ipv6"] {
      if let Some(c) = top_attrs.get(k)
        && is_public_cidr(c)
      {
        pub_cidrs.push(c.clone());
      }
    }
    if !pub_cidrs.is_empty() {
      let proto = normalize_proto(top_attrs.get("ip_protocol").map(String::as_str));
      let port = format_port_range(
        top_attrs.get("from_port").map(String::as_str),
        top_attrs.get("to_port").map(String::as_str),
      );
      rules.insert(format!("{proto}:{port}"), pub_cidrs.join(","));
    }
  }
  rules
}

fn extract_force_new_attrs(
  stateful: bool,
  attrs: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
  if !stateful {
    return BTreeMap::new();
  }
  const FORCE_NEW_KEYS: &[&str] = &[
    "engine",
    "database_version",
    "identifier",
    "cluster_identifier",
    "bucket",
    "name",
    "availability_zone",
    "location",
    "storage_type",
    "hash_key",
  ];
  let mut out = BTreeMap::new();
  for &k in FORCE_NEW_KEYS {
    if let Some(v) = attrs.get(k) {
      out.insert(k.to_owned(), v.clone());
    }
  }
  out
}

// ============================================================================
// Cloud Resource Classification & Visual Mapping
// ============================================================================

fn classify_terraform_resource(
  block_kind: TfBlockKind,
  resource_type: &str,
  name: &str,
  source_hint: Option<&str>,
  engine_hint: Option<&str>,
) -> (TfTier, &'static str, ArchShape, C4ElementKind, Tone, bool) {
  let rt = resource_type.to_ascii_lowercase();
  let nm = name.to_ascii_lowercase();
  let src = source_hint.unwrap_or("").to_ascii_lowercase();
  let eng = engine_hint.unwrap_or("").to_ascii_lowercase();
  let combined = format!("{rt} {nm} {src} {eng}");

  // --- Module classification ---
  if block_kind == TfBlockKind::Module {
    if contains_any(
      &combined,
      &["vpc", "network", "subnet", "firewall", "security", "iam"],
    ) {
      let icon = if contains_any(&combined, &["iam", "auth", "security", "kms"]) {
        "auth"
      } else {
        provider_fallback_icon(&combined)
      };
      return (
        TfTier::Network,
        icon,
        ArchShape::Card,
        C4ElementKind::Container,
        Tone::Slate,
        false,
      );
    }
    if contains_any(
      &combined,
      &[
        "rds", "postgres", "mysql", "database", "db", "s3", "storage", "redis", "cache", "kafka",
        "queue", "bucket",
      ],
    ) {
      let (icon, shape, c4) = infer_data_visual(&combined);
      return (TfTier::Data, icon, shape, c4, Tone::Purple, true);
    }
    if contains_any(
      &combined,
      &[
        "cdn",
        "cloudfront",
        "alb",
        "nlb",
        "ingress",
        "gateway",
        "dns",
        "waf",
        "edge",
      ],
    ) {
      let icon = infer_edge_icon(&combined);
      return (
        TfTier::Edge,
        icon,
        ArchShape::Card,
        C4ElementKind::Container,
        Tone::Blue,
        false,
      );
    }
    let icon = if contains_any(&combined, &["eks", "gke", "aks", "k8s", "kubernetes"]) {
      "kubernetes"
    } else if contains_any(&combined, &["ecs", "docker", "container"]) {
      "docker"
    } else {
      provider_fallback_icon(&combined)
    };
    return (
      TfTier::Compute,
      icon,
      ArchShape::Card,
      C4ElementKind::Container,
      Tone::Teal,
      false,
    );
  }

  // --- Stateful Data, Messaging & Storage (Tier 3) ---
  if is_stateful_resource_type(&rt)
    || contains_any(
      &rt,
      &[
        "cloudwatch",
        "datadog_",
        "grafana_",
        "prometheus",
        "secretsmanager",
        "secret_manager",
        "kms_key",
        "ssm_parameter",
        "eventbridge",
        "sns_topic",
      ],
    )
  {
    let stateful = is_stateful_resource_type(&rt);
    let (icon, shape, c4) = infer_data_visual(&combined);
    let tone = if contains_any(&rt, &["cloudwatch", "datadog", "grafana", "prometheus"]) {
      Tone::Slate
    } else {
      Tone::Purple
    };
    return (TfTier::Data, icon, shape, c4, tone, stateful);
  }

  // --- Edge, DNS, WAF, CDN, API Gateway, Load Balancers (Tier 0) ---
  if contains_any(
    &rt,
    &[
      "cloudfront",
      "route53",
      "apigateway",
      "api_gateway",
      "waf",
      "aws_lb",
      "aws_alb",
      "aws_elb",
      "global_forwarding_rule",
      "compute_url_map",
      "compute_backend_service",
      "dns_record",
      "dns_managed_zone",
      "application_gateway",
      "frontdoor",
      "cdn_",
      "cloudflare_record",
      "cloudflare_zone",
      "cloudflare_worker",
      "cloudflare_ruleset",
      "kubernetes_ingress",
    ],
  ) {
    let icon = infer_edge_icon(&combined);
    return (
      TfTier::Edge,
      icon,
      ArchShape::Card,
      C4ElementKind::Container,
      Tone::Blue,
      false,
    );
  }

  // --- Network, VPC, Subnets, Firewalls, Security Groups, IAM (Tier 1) ---
  if contains_any(
    &rt,
    &[
      "_vpc",
      "subnet",
      "security_group",
      "firewall",
      "network_security",
      "virtual_network",
      "compute_network",
      "compute_subnetwork",
      "route_table",
      "internet_gateway",
      "nat_gateway",
      "vpc_endpoint",
      "iam_",
      "cognito",
      "service_account",
      "role_assignment",
      "acm_certificate",
      "tls_",
    ],
  ) {
    let icon = if contains_any(
      &rt,
      &[
        "iam_", "security", "firewall", "cognito", "acm_", "tls_", "auth", "role",
      ],
    ) {
      "auth"
    } else {
      provider_fallback_icon(&combined)
    };
    return (
      TfTier::Network,
      icon,
      ArchShape::Card,
      C4ElementKind::Container,
      Tone::Slate,
      false,
    );
  }

  // --- Compute, Containers, Serverless, Kubernetes Workloads (Tier 2) ---
  let icon = if contains_any(&combined, &["eks", "gke", "aks", "kubernetes_", "helm_"]) {
    "kubernetes"
  } else if contains_any(
    &combined,
    &["ecs", "fargate", "docker", "container", "cloud_run"],
  ) {
    "docker"
  } else if contains_any(
    &combined,
    &["sagemaker", "bedrock", "vertex", "llm", "openai"],
  ) {
    "llm"
  } else if contains_any(&combined, &["gpu", "p4d", "g5", "a100", "h100"]) {
    "gpu"
  } else if contains_any(&combined, &["lambda", "cloudfunctions", "function_app"]) {
    if eng.contains("python") {
      "python"
    } else if eng.contains("node") || eng.contains("ts") {
      "typescript"
    } else if eng.contains("go") {
      "go"
    } else if eng.contains("rust") {
      "rust"
    } else {
      "api"
    }
  } else {
    provider_fallback_icon(&combined)
  };

  let c4_kind = if block_kind == TfBlockKind::Data {
    C4ElementKind::ExternalSystem
  } else {
    C4ElementKind::Container
  };

  (
    TfTier::Compute,
    icon,
    ArchShape::Card,
    c4_kind,
    Tone::Teal,
    false,
  )
}

fn is_stateful_resource_type(rt: &str) -> bool {
  contains_any(
    rt,
    &[
      "aws_db_instance",
      "aws_rds_cluster",
      "aws_dynamodb_table",
      "aws_s3_bucket",
      "aws_elasticache_",
      "aws_memorydb_",
      "aws_msk_cluster",
      "aws_sqs_queue",
      "aws_kinesis_",
      "aws_efs_file_system",
      "aws_ebs_volume",
      "aws_redshift_",
      "aws_opensearch_",
      "aws_elasticsearch_",
      "aws_docdb_",
      "aws_neptune_",
      "google_sql_database",
      "google_storage_bucket",
      "google_spanner_",
      "google_redis_",
      "google_firestore_",
      "google_bigquery_dataset",
      "google_bigtable_",
      "google_pubsub_topic",
      "google_pubsub_subscription",
      "azurerm_mssql_",
      "azurerm_postgresql_",
      "azurerm_mysql_",
      "azurerm_cosmosdb_",
      "azurerm_storage_account",
      "azurerm_storage_container",
      "azurerm_redis_cache",
      "azurerm_servicebus_",
      "azurerm_eventhub_",
      "cloudflare_r2_bucket",
      "cloudflare_d1_database",
      "cloudflare_workers_kv_namespace",
      "kubernetes_persistent_volume_claim",
    ],
  )
}

fn infer_data_visual(combined: &str) -> (&'static str, ArchShape, C4ElementKind) {
  if contains_any(
    combined,
    &[
      "cloudwatch",
      "datadog",
      "grafana",
      "prometheus",
      "log_group",
    ],
  ) {
    return ("observability", ArchShape::Card, C4ElementKind::Container);
  }
  if contains_any(
    combined,
    &["secretsmanager", "secret_manager", "kms_", "ssm_parameter"],
  ) {
    return ("auth", ArchShape::Card, C4ElementKind::Container);
  }
  if contains_any(
    combined,
    &[
      "kafka",
      "msk",
      "kinesis",
      "eventhub",
      "pubsub",
      "eventbridge",
    ],
  ) {
    return ("kafka", ArchShape::Queue, C4ElementKind::Queue);
  }
  if contains_any(combined, &["sqs", "sns", "servicebus", "rabbitmq", "queue"]) {
    return ("rabbitmq", ArchShape::Queue, C4ElementKind::Queue);
  }
  if contains_any(
    combined,
    &["redis", "elasticache", "memorydb", "valkey", "kv_namespace"],
  ) {
    return ("redis", ArchShape::Cache, C4ElementKind::Database);
  }
  if contains_any(combined, &["mysql", "mariadb"]) {
    return ("mysql", ArchShape::Database, C4ElementKind::Database);
  }
  if contains_any(
    combined,
    &["mongo", "docdb", "cosmosdb", "dynamodb", "firestore"],
  ) {
    return ("mongodb", ArchShape::Database, C4ElementKind::Database);
  }
  if contains_any(
    combined,
    &[
      "s3_bucket",
      "storage_bucket",
      "storage_account",
      "r2_bucket",
      "efs_",
      "ebs_",
    ],
  ) {
    return ("s3", ArchShape::Database, C4ElementKind::Database);
  }
  if contains_any(combined, &["vector", "opensearch", "pinecone", "qdrant"]) {
    return ("vector", ArchShape::Database, C4ElementKind::Database);
  }
  if contains_any(
    combined,
    &[
      "postgres",
      "rds",
      "db_instance",
      "sql_database",
      "spanner",
      "d1_database",
      "mssql",
    ],
  ) {
    return ("postgres", ArchShape::Database, C4ElementKind::Database);
  }
  ("s3", ArchShape::Database, C4ElementKind::Database)
}

fn infer_edge_icon(combined: &str) -> &'static str {
  if combined.contains("cloudflare") {
    "cloudflare"
  } else if combined.contains("apigateway") || combined.contains("api_gateway") {
    "api"
  } else if combined.contains("waf") {
    "auth"
  } else if contains_any(
    combined,
    &["alb", "nlb", "lb", "ingress", "forwarding", "gateway"],
  ) {
    "envoy"
  } else {
    provider_fallback_icon(combined)
  }
}

fn provider_fallback_icon(combined: &str) -> &'static str {
  if combined.contains("aws_") || combined.contains("terraform-aws") || combined.contains(" aws") {
    "aws"
  } else if combined.contains("google_") || combined.contains("gcp") {
    "gcp"
  } else if combined.contains("cloudflare") {
    "cloudflare"
  } else if combined.contains("kubernetes_") || combined.contains("k8s") {
    "kubernetes"
  } else {
    "api"
  }
}

fn infer_provider_from_type(rtype: &str) -> Option<&'static str> {
  let prefix = rtype.split('_').next()?;
  normalize_provider_name(prefix)
}

fn infer_provider_from_hint(hint: &str) -> Option<&'static str> {
  let lower = hint.to_ascii_lowercase();
  if lower.contains("aws") {
    Some("AWS")
  } else if lower.contains("google") || lower.contains("gcp") {
    Some("GCP")
  } else if lower.contains("azurerm") || lower.contains("azure") {
    Some("Azure")
  } else if lower.contains("cloudflare") {
    Some("Cloudflare")
  } else if lower.contains("kubernetes") || lower.contains("k8s") {
    Some("Kubernetes")
  } else {
    None
  }
}

fn normalize_provider_name(raw: &str) -> Option<&'static str> {
  match raw.trim().to_ascii_lowercase().as_str() {
    "aws" | "awscc" => Some("AWS"),
    "google" | "google-beta" | "gcp" => Some("GCP"),
    "azurerm" | "azuread" | "azure" => Some("Azure"),
    "cloudflare" => Some("Cloudflare"),
    "kubernetes" | "helm" => Some("Kubernetes"),
    "datadog" => Some("Datadog"),
    _ => None,
  }
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
  needles.iter().any(|n| haystack.contains(n))
}

fn format_display_title(block_kind: TfBlockKind, resource_type: &str, name: &str) -> String {
  match block_kind {
    TfBlockKind::Module => format!("module.{name}"),
    TfBlockKind::Data => format!("data.{name}"),
    TfBlockKind::Resource => {
      let short_type = short_resource_type(resource_type);
      if name.eq_ignore_ascii_case("main")
        || name.eq_ignore_ascii_case("default")
        || name.eq_ignore_ascii_case("this")
      {
        format!("{short_type} ({name})")
      } else {
        truncate_ellipsis(name, 26)
      }
    }
  }
}

fn short_resource_type(rtype: &str) -> String {
  let stripped = rtype
    .strip_prefix("aws_")
    .or_else(|| rtype.strip_prefix("google_"))
    .or_else(|| rtype.strip_prefix("azurerm_"))
    .or_else(|| rtype.strip_prefix("cloudflare_"))
    .or_else(|| rtype.strip_prefix("kubernetes_"))
    .unwrap_or(rtype);
  stripped
    .split('_')
    .map(|seg| match seg {
      "db" | "rds" | "vpc" | "alb" | "nlb" | "lb" | "eks" | "ecs" | "sqs" | "sns" | "s3"
      | "kms" | "iam" | "waf" | "cdn" | "dns" | "sql" | "gke" | "aks" | "efs" | "ebs" | "msk"
      | "sg" | "r2" | "d1" | "kv" | "pvc" => seg.to_ascii_uppercase(),
      other => {
        let mut chars = other.chars();
        match chars.next() {
          Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
          None => String::new(),
        }
      }
    })
    .collect::<Vec<_>>()
    .join(" ")
}

fn format_tf_subtitle(
  block_kind: TfBlockKind,
  resource_type: &str,
  attrs: &BTreeMap<String, String>,
  public_ingress: &BTreeMap<String, String>,
) -> Option<String> {
  let mut parts: Vec<String> = Vec::new();
  match block_kind {
    TfBlockKind::Module => {
      if let Some(src) = attrs.get("source") {
        parts.push(truncate_ellipsis(src, 28));
      } else {
        parts.push("Terraform Module".to_owned());
      }
    }
    TfBlockKind::Data => {
      parts.push(format!("data · {}", short_resource_type(resource_type)));
    }
    TfBlockKind::Resource => {
      parts.push(short_resource_type(resource_type));
      if let Some(eng) = attrs
        .get("engine")
        .or_else(|| attrs.get("database_version"))
      {
        parts.push(eng.clone());
      } else if let Some(rt) = attrs.get("runtime") {
        parts.push(rt.clone());
      } else if let Some(cls) = attrs
        .get("instance_class")
        .or_else(|| attrs.get("instance_type"))
        .or_else(|| attrs.get("node_type"))
        .or_else(|| attrs.get("cidr_block"))
      {
        parts.push(cls.clone());
      } else if let Some(bucket) = attrs.get("bucket") {
        parts.push(truncate_ellipsis(bucket, 18));
      }
      if !public_ingress.is_empty() {
        let ports: Vec<&str> = public_ingress
          .keys()
          .take(2)
          .map(|k| k.split(':').nth(1).unwrap_or(k))
          .collect();
        parts.push(format!("public :{}", ports.join(",")));
      }
    }
  }
  let joined = parts.join(" · ");
  if joined.is_empty() {
    None
  } else {
    Some(truncate_ellipsis(&joined, 34))
  }
}

fn truncate_ellipsis(s: &str, max_chars: usize) -> String {
  if s.chars().count() <= max_chars {
    return s.to_owned();
  }
  let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
  format!("{head}…")
}

// ============================================================================
// Deterministic Edge Inference & Orientation
// ============================================================================

fn infer_terraform_edges(nodes: &[TfNode]) -> Vec<TfEdge> {
  let by_address: HashMap<&str, &TfNode> = nodes.iter().map(|n| (n.address.as_str(), n)).collect();

  let mut edges: Vec<TfEdge> = Vec::new();
  let mut seen: BTreeSet<(String, String)> = BTreeSet::new();

  let mut push_oriented = |src: &TfNode, dst: &TfNode, explicit_dep: bool| {
    if src.id == dst.id {
      return;
    }
    // Orient edges cleanly along top-to-bottom architectural traffic flow:
    //   Edge (0) -> Network (1) -> Compute (2) -> Data (3)
    // Example: `aws_ecs_service.api` references `aws_vpc.main` (Network -> Compute)
    //          AND `aws_ecs_service.api` references `aws_db_instance.main` (Compute -> Data)
    //          AND `aws_lb_target_group` references `aws_lb` / `aws_ecs_service` (Edge -> Compute).
    let (from, to) = if explicit_dep {
      // Explicit `depends_on` keeps natural architectural tier flow when crossing tiers,
      // and `src -> dst` within the same tier.
      if src.tier <= dst.tier {
        (src, dst)
      } else {
        (dst, src)
      }
    } else if src.tier <= dst.tier {
      (src, dst)
    } else {
      (dst, src)
    };

    if !seen.insert((from.id.clone(), to.id.clone())) {
      return;
    }

    let (kind, label) = if explicit_dep {
      (EdgeKind::Dashed, Some("depends_on".to_owned()))
    } else if src.block_kind == TfBlockKind::Data || dst.block_kind == TfBlockKind::Data {
      (EdgeKind::Dashed, Some("data ref".to_owned()))
    } else if (from.tier == TfTier::Edge && to.tier == TfTier::Compute)
      || (from.tier == TfTier::Compute && to.tier == TfTier::Data)
    {
      (EdgeKind::Main, infer_edge_label(from, to))
    } else {
      (EdgeKind::Normal, infer_edge_label(from, to))
    };

    edges.push(TfEdge {
      from_id: from.id.clone(),
      to_id: to.id.clone(),
      label,
      kind,
    });
  };

  for node in nodes {
    for target_addr in &node.implicit_refs {
      if let Some(&target) = by_address.get(target_addr.as_str()) {
        push_oriented(node, target, false);
      }
    }
    for dep_addr in &node.explicit_depends {
      if let Some(&target) = by_address.get(dep_addr.as_str()) {
        push_oriented(node, target, true);
      }
    }
  }

  edges
}

/// Applies deterministic single-pass top-down Sugiyama barycenter ordering within
/// each architectural tier so sibling nodes align horizontally beneath their
/// connected upstream parents, minimizing edge crossings in both Arch and C4.
fn order_nodes_by_barycenter(nodes: &mut Vec<TfNode>, edges: &[TfEdge]) {
  let mut incoming: HashMap<String, Vec<String>> = HashMap::new();
  for e in edges {
    incoming
      .entry(e.to_id.clone())
      .or_default()
      .push(e.from_id.clone());
  }

  let mut tier_buckets: BTreeMap<TfTier, Vec<TfNode>> = BTreeMap::new();
  for node in nodes.drain(..) {
    tier_buckets.entry(node.tier).or_default().push(node);
  }

  let mut pos_by_id: HashMap<String, f64> = HashMap::new();
  for (_tier, mut bucket) in tier_buckets {
    if bucket.len() > 1 {
      let indexed: Vec<(usize, TfNode)> = bucket.into_iter().enumerate().collect();
      let mut scored: Vec<(f64, usize, TfNode)> = indexed
        .into_iter()
        .map(|(orig_idx, node)| {
          let bary = incoming
            .get(&node.id)
            .and_then(|parents| {
              let mut sum = 0.0f64;
              let mut count = 0usize;
              for p in parents {
                if let Some(&pos) = pos_by_id.get(p) {
                  sum += pos;
                  count += 1;
                }
              }
              (count > 0).then_some(sum / (count as f64))
            })
            .unwrap_or(orig_idx as f64);
          (bary, orig_idx, node)
        })
        .collect();
      scored.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
      bucket = scored.into_iter().map(|(_, _, n)| n).collect();
    }

    let len = bucket.len().max(1) as f64;
    for (idx, node) in bucket.iter().enumerate() {
      let norm_x = (idx as f64 + 0.5) / len;
      pos_by_id.insert(node.id.clone(), norm_x);
    }
    nodes.extend(bucket);
  }
}

fn infer_edge_label(from: &TfNode, to: &TfNode) -> Option<String> {
  if from.tier == to.tier {
    return None;
  }
  match (from.tier, to.tier) {
    (TfTier::Edge, TfTier::Compute) => Some("routes".to_owned()),
    (TfTier::Edge, TfTier::Network) => Some("ingress".to_owned()),
    (TfTier::Edge, TfTier::Data) => Some("origin".to_owned()),
    (TfTier::Network, TfTier::Compute) => Some("hosts".to_owned()),
    (TfTier::Network, TfTier::Data) => Some("secures".to_owned()),
    (TfTier::Compute, TfTier::Data) => {
      if to.arch_shape == ArchShape::Queue {
        Some("pub/sub".to_owned())
      } else if to.icon == "s3" {
        Some("object".to_owned())
      } else if to.icon == "redis" {
        Some("cache".to_owned())
      } else if to.icon == "observability" {
        Some("logs".to_owned())
      } else {
        Some("SQL / R/W".to_owned())
      }
    }
    _ => None,
  }
}

// ============================================================================
// Arch Diagram Builder (`--to arch`, default)
// ============================================================================

fn build_arch_document(parsed: &ParsedTerraform, options: &ImportOptions) -> Document {
  let slug = derive_import_slug(options, "terraform-architecture");
  let cloud_label = format_provider_banner(&parsed.providers);
  let title = options
    .title
    .clone()
    .filter(|t| !t.trim().is_empty())
    .unwrap_or_else(|| format!("{cloud_label} Infrastructure Architecture"));

  let mut sub_parts = vec![
    format!("{} resources", parsed.nodes.len()),
    format!("{} links", parsed.edges.len()),
  ];
  if parsed.variable_count > 0 {
    sub_parts.push(format!("{} vars", parsed.variable_count));
  }
  if parsed.output_count > 0 {
    sub_parts.push(format!("{} outputs", parsed.output_count));
  }
  let subtitle = sub_parts.join(" · ");

  let tiers = [TfTier::Edge, TfTier::Network, TfTier::Compute, TfTier::Data];
  let mut layers = Vec::new();
  for tier in tiers {
    let members: Vec<&TfNode> = parsed.nodes.iter().filter(|n| n.tier == tier).collect();
    if members.is_empty() {
      continue;
    }
    let nodes = layout_tier_nodes(&members);
    layers.push(ArchLayer {
      id: tier.layer_id().to_owned(),
      name: tier.layer_name().to_owned(),
      tone: tier.tone(),
      height_weight: 1.0,
      nodes,
    });
  }

  let mut node_layer: HashMap<&str, &str> = HashMap::new();
  for layer in &layers {
    for node in &layer.nodes {
      node_layer.insert(node.id.as_str(), layer.id.as_str());
    }
  }

  // Detect high fan-out hub nodes (`>= 3` outgoing edges) in Network tier (e.g. shared VPC / SG)
  // and omit redundant edge labels on dense intra-layer edges so labels never collide.
  let mut out_degree: HashMap<&str, usize> = HashMap::new();
  for e in &parsed.edges {
    *out_degree.entry(e.from_id.as_str()).or_insert(0) += 1;
  }

  let edges: Vec<ArchEdge> = parsed
    .edges
    .iter()
    .map(|e| {
      let same_layer = node_layer
        .get(e.from_id.as_str())
        .zip(node_layer.get(e.to_id.as_str()))
        .is_some_and(|(a, b)| a == b);
      let hub_edge = out_degree.get(e.from_id.as_str()).copied().unwrap_or(0) >= 4;
      let label = if same_layer || hub_edge {
        None
      } else {
        e.label.clone()
      };
      ArchEdge {
        id: None,
        from: e.from_id.clone(),
        to: e.to_id.clone(),
        kind: e.kind,
        label,
        step: None,
        bidirectional: false,
        via: None,
        from_side: None,
        to_side: None,
        corridor: None,
        tone: None,
        color: None,
        line_style: None,
        start_marker: None,
        end_marker: None,
        animated: (options.enhance && e.kind == EdgeKind::Main).then_some(true),
      }
    })
    .collect();

  let total_rows: usize = layers
    .iter()
    .map(|l| {
      l.nodes
        .iter()
        .map(|n| usize::from(n.row) + 1)
        .max()
        .unwrap_or(1)
    })
    .sum();
  let canvas_width = if total_rows >= 5 {
    1440
  } else if layers.len() <= 2 {
    1200
  } else {
    1360
  };

  let legend = vec![
    LegendItem {
      label: "Primary traffic / data flow".to_owned(),
      kind: EdgeKind::Main,
    },
    LegendItem {
      label: "Infrastructure reference".to_owned(),
      kind: EdgeKind::Normal,
    },
    LegendItem {
      label: "depends_on / data source".to_owned(),
      kind: EdgeKind::Dashed,
    },
  ];

  Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(subtitle),
      domain: Some("Infrastructure as Code".to_owned()),
      stack: format!("Terraform ({cloud_label})"),
      caption: None,
      alt: None,
      forbidden: Vec::new(),
    },
    theme: ThemeConfig {
      preset: options.theme,
      ..ThemeConfig::default()
    },
    canvas: CanvasConfig {
      width: Some(canvas_width),
      height: None,
      padding: 40,
    },
    diagram: Diagram::Arch(ArchDiagram {
      layers,
      edges,
      legend,
    }),
    overrides: Overrides::default(),
  }
}

fn layout_tier_nodes(members: &[&TfNode]) -> Vec<ArchNode> {
  let mut nodes = Vec::with_capacity(members.len());
  for (chunk_idx, chunk) in members.chunks(MAX_NODES_PER_ROW).enumerate() {
    let slots = compute_editorial_slots(chunk.len());
    let row = u8::try_from(chunk_idx).unwrap_or(u8::MAX);
    for (idx, tf) in chunk.iter().enumerate() {
      let (col, span) = slots.get(idx).copied().unwrap_or((0.0, 12.0));
      let featured = tf.tier == TfTier::Edge || tf.stateful;
      let dashed = tf.block_kind == TfBlockKind::Data;
      nodes.push(ArchNode {
        id: tf.id.clone(),
        title: tf.display_title.clone(),
        subtitle: tf.subtitle.clone(),
        shape: tf.arch_shape,
        icon: Some(tf.icon.to_owned()),
        row,
        col: Some(col),
        span: Some(span),
        featured,
        dashed,
        enclose: Vec::new(),
      });
    }
  }
  nodes
}

// ============================================================================
// C4 Container Diagram Builder (`--to c4`)
// ============================================================================

fn build_c4_document(parsed: &ParsedTerraform, options: &ImportOptions) -> Document {
  let slug = derive_import_slug(options, "terraform-c4");
  let cloud_label = format_provider_banner(&parsed.providers);
  let title = options
    .title
    .clone()
    .filter(|t| !t.trim().is_empty())
    .unwrap_or_else(|| format!("{cloud_label} C4 Infrastructure Topology"));
  let subtitle = format!(
    "C4 Container view · {} Terraform resources · {} links",
    parsed.nodes.len(),
    parsed.edges.len()
  );

  let tiers = [TfTier::Edge, TfTier::Network, TfTier::Compute, TfTier::Data];
  let mut boundaries = Vec::new();
  let mut tier_boundary_id: HashMap<TfTier, String> = HashMap::new();
  for tier in tiers {
    if !parsed.nodes.iter().any(|n| n.tier == tier) {
      continue;
    }
    let bid = format!("b_{}", tier.layer_id());
    tier_boundary_id.insert(tier, bid.clone());
    boundaries.push(C4Boundary {
      id: bid,
      title: tier.layer_name().to_owned(),
      kind: C4BoundaryKind::System,
      parent: None,
      tone: Some(tier.tone()),
    });
  }

  let mut sorted: Vec<&TfNode> = parsed.nodes.iter().collect();
  sorted.sort_by_key(|n| n.tier);

  let elements: Vec<C4Element> = sorted
    .into_iter()
    .map(|tf| {
      let tech = match tf.block_kind {
        TfBlockKind::Module => "Terraform Module".to_owned(),
        TfBlockKind::Data => format!("data.{}", tf.resource_type),
        TfBlockKind::Resource => tf.resource_type.clone(),
      };
      C4Element {
        id: tf.id.clone(),
        name: tf.display_title.clone(),
        kind: tf.c4_kind,
        icon: Some(tf.icon.to_owned()),
        technology: Some(truncate_ellipsis(&tech, 32)),
        description: tf.subtitle.clone(),
        boundary: tier_boundary_id.get(&tf.tier).cloned(),
        tone: Some(tf.tone),
        external: tf.block_kind == TfBlockKind::Data,
      }
    })
    .collect();

  // Route cross-tier jump edges (skipping an intermediate boundary, e.g. Edge -> Compute
  // or Network -> Data) and shared dashed dependencies via outer corridors so C4 relations
  // never slice across unrelated middle tiers.
  let tier_by_id: HashMap<&str, TfTier> = parsed
    .nodes
    .iter()
    .map(|n| (n.id.as_str(), n.tier))
    .collect();
  let mut in_degree: HashMap<&str, usize> = HashMap::new();
  for e in &parsed.edges {
    *in_degree.entry(e.to_id.as_str()).or_insert(0) += 1;
  }

  let relations: Vec<C4Relation> = parsed
    .edges
    .iter()
    .map(|e| {
      let from_tier = tier_by_id.get(e.from_id.as_str()).copied();
      let to_tier = tier_by_id.get(e.to_id.as_str()).copied();
      let tier_jump = from_tier
        .zip(to_tier)
        .is_some_and(|(a, b)| (a as usize).abs_diff(b as usize) >= 2);
      let shared_dashed =
        e.kind == EdgeKind::Dashed && in_degree.get(e.to_id.as_str()).copied().unwrap_or(0) >= 2;
      let corridor = if tier_jump {
        match (from_tier, to_tier) {
          (Some(TfTier::Edge), _) => Some(Corridor::Right),
          _ => Some(Corridor::Left),
        }
      } else if shared_dashed {
        Some(Corridor::Left)
      } else {
        None
      };
      C4Relation {
        id: None,
        from: e.from_id.clone(),
        to: e.to_id.clone(),
        label: e.label.clone(),
        technology: None,
        kind: e.kind,
        bidirectional: false,
        from_side: None,
        to_side: None,
        corridor,
        tone: None,
        color: None,
        line_style: None,
        start_marker: None,
        end_marker: None,
        animated: (options.enhance && e.kind == EdgeKind::Main).then_some(true),
      }
    })
    .collect();

  Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(subtitle),
      domain: Some("Infrastructure as Code".to_owned()),
      stack: format!("Terraform ({cloud_label})"),
      caption: None,
      alt: None,
      forbidden: Vec::new(),
    },
    theme: ThemeConfig {
      preset: options.theme,
      ..ThemeConfig::default()
    },
    canvas: CanvasConfig {
      width: Some(1360),
      height: None,
      padding: 40,
    },
    diagram: Diagram::C4(C4Diagram {
      level: C4Level::Container,
      direction: FlowDirection::Tb,
      boundaries,
      elements,
      relations,
    }),
    overrides: Overrides::default(),
  }
}

fn format_provider_banner(providers: &BTreeSet<String>) -> String {
  if providers.is_empty() {
    return "Terraform".to_owned();
  }
  if providers.len() == 1 {
    return providers
      .iter()
      .next()
      .cloned()
      .unwrap_or_else(|| "Terraform".to_owned());
  }
  providers.iter().cloned().collect::<Vec<_>>().join(" + ")
}

// ============================================================================
// Unit & Reverse Verification Tests
// ============================================================================

#[cfg(test)]
mod tests {
  use super::*;
  use crate::diff::{augment_any_source_diff, diff_documents};
  use crate::ir::DiagramKind;
  use crate::render::Engine;

  const AWS_STACK_TF: &str = r#"
terraform {
  required_version = ">= 1.7"
  required_providers {
    aws = { source = "hashicorp/aws", version = "~> 5.60" }
  }
}

provider "aws" {
  region = var.aws_region
}

variable "aws_region" {
  default = "us-east-1"
}

locals {
  db_dsn = "postgres://${aws_db_instance.primary.endpoint}/app"
}

module "vpc" {
  source = "terraform-aws-modules/vpc/aws"
  cidr   = "10.0.0.0/16"
}

resource "aws_lb" "edge_alb" {
  name               = "prod-edge-alb"
  load_balancer_type = "application"
  subnets            = module.vpc.public_subnets
}

resource "aws_security_group" "api_sg" {
  name   = "prod-api-sg"
  vpc_id = module.vpc.vpc_id

  ingress {
    from_port   = 443
    to_port     = 443
    protocol    = "tcp"
    cidr_blocks = ["0.0.0.0/0"]
  }
}

resource "aws_ecs_service" "api" {
  name            = "core-api"
  security_groups = [aws_security_group.api_sg.id]
  depends_on      = [aws_lb.edge_alb]

  environment {
    DB_URL    = local.db_dsn
    REDIS_URL = aws_elasticache_cluster.cache.cache_nodes[0].address
    BUCKET    = aws_s3_bucket.assets.bucket
  }
}

resource "aws_db_instance" "primary" {
  identifier     = "prod-postgres"
  engine         = "postgres"
  instance_class = "db.r6g.large"
  lifecycle {
    prevent_destroy = true
  }
}

resource "aws_elasticache_cluster" "cache" {
  cluster_id = "prod-redis"
  engine     = "redis"
  node_type  = "cache.t4g.medium"
}

resource "aws_s3_bucket" "assets" {
  bucket = "acme-prod-assets"
}

output "alb_dns" {
  value = aws_lb.edge_alb.dns_name
}
"#;

  #[test]
  fn looks_like_terraform_detects_hcl_and_json_without_false_positives() {
    assert!(looks_like_terraform(AWS_STACK_TF));
    assert!(looks_like_terraform(
      r#"{"resource": {"aws_s3_bucket": {"logs": {"bucket": "logs"}}}}"#
    ));
    // Must not misclassify other supported formats.
    assert!(!looks_like_terraform("flowchart TB\n  a --> b"));
    assert!(!looks_like_terraform(
      "CREATE TABLE users (id INT PRIMARY KEY);"
    ));
    assert!(!looks_like_terraform("openapi: 3.1.0\npaths: {}"));
    assert!(!looks_like_terraform(
      "apiVersion: v1\nkind: Service\nmetadata:\n  name: api"
    ));
    assert!(!looks_like_terraform("model User {\n  id String @id\n}"));
    assert!(!looks_like_terraform("type Query { user(id: ID!): User }"));
    assert!(!looks_like_terraform(r#"{"openapi":"3.1.0","paths":{}}"#));
  }

  #[test]
  fn imports_aws_hcl_into_strict_valid_arch_and_c4_with_icons_and_locals() {
    let opts = ImportOptions::default();
    let res = import_terraform(AWS_STACK_TF, &opts).expect("import AWS tf");
    assert_eq!(res.source_format, SourceFormat::Terraform);
    assert_eq!(res.document.kind(), DiagramKind::Arch);
    assert!(res.document.validate().ok);

    let Diagram::Arch(ref arch) = res.document.diagram else {
      panic!("expected arch diagram");
    };
    let node_ids: BTreeSet<&str> = arch
      .layers
      .iter()
      .flat_map(|l| l.nodes.iter().map(|n| n.id.as_str()))
      .collect();
    assert!(node_ids.contains("aws_lb_edge_alb"));
    assert!(node_ids.contains("module_vpc"));
    assert!(node_ids.contains("aws_ecs_service_api"));
    assert!(node_ids.contains("aws_db_instance_primary"));
    assert!(node_ids.contains("aws_s3_bucket_assets"));

    // Transitive `local.db_dsn` reference must connect `api` -> `primary` DB.
    assert!(
      arch
        .edges
        .iter()
        .any(|e| e.from == "aws_ecs_service_api" && e.to == "aws_db_instance_primary"),
      "expected transitive local.db_dsn edge from api to primary RDS"
    );

    // Must pass full rendering + strict 8-gate geometric lint!
    let mut engine = Engine::bundled();
    let rendered = engine.render(&res.document).expect("render tf arch");
    assert!(
      rendered.report.ok,
      "lint errors: {:?}",
      rendered.report.diagnostics
    );
    assert!(!rendered.svg.contains("<foreignObject"));

    // Also verify `--to c4` projection.
    let c4_opts = ImportOptions {
      target_kind: ImportTargetKind::C4,
      ..ImportOptions::default()
    };
    let c4_res = import_terraform(AWS_STACK_TF, &c4_opts).expect("import AWS tf as C4");
    assert_eq!(c4_res.document.kind(), DiagramKind::C4);
    let c4_rendered = engine.render(&c4_res.document).expect("render tf c4");
    assert!(
      c4_rendered.report.ok,
      "C4 lint errors: {:?}",
      c4_rendered.report.diagnostics
    );
  }

  #[test]
  fn imports_terraform_json_configuration() {
    let tf_json = r#"{
      "provider": { "aws": { "region": "us-west-2" } },
      "resource": {
        "aws_lambda_function": {
          "worker": {
            "runtime": "python3.12",
            "environment": { "BUCKET": "${aws_s3_bucket.uploads.bucket}" }
          }
        },
        "aws_s3_bucket": {
          "uploads": { "bucket": "acme-uploads" }
        }
      }
    }"#;
    let res = import_terraform(tf_json, &ImportOptions::default()).expect("import tf.json");
    assert_eq!(res.document.kind(), DiagramKind::Arch);
    let Diagram::Arch(ref arch) = res.document.diagram else {
      panic!("expected arch");
    };
    assert!(
      arch
        .edges
        .iter()
        .any(|e| e.from == "aws_lambda_function_worker" && e.to == "aws_s3_bucket_uploads")
    );
  }

  #[test]
  fn breaking_diff_flags_stateful_deletion_and_public_sg_exposure_red_to_green() {
    // 1. RED: Adding a newly exposed public SSH port (0.0.0.0/0:22) on existing SG must be breaking.
    let exposed_sg = AWS_STACK_TF.replace(
      "cidr_blocks = [\"0.0.0.0/0\"]\n  }",
      "cidr_blocks = [\"0.0.0.0/0\"]\n  }\n  ingress {\n    from_port = 22\n    to_port = 22\n    protocol = \"tcp\"\n    cidr_blocks = [\"0.0.0.0/0\"]\n  }",
    );
    let base_doc = import_terraform(AWS_STACK_TF, &ImportOptions::default())
      .expect("base")
      .document;
    let exposed_doc = import_terraform(&exposed_sg, &ImportOptions::default())
      .expect("exposed")
      .document;
    let mut diff_sg = diff_documents(&base_doc, &exposed_doc);
    augment_any_source_diff(
      SourceFormat::Terraform,
      AWS_STACK_TF,
      &exposed_sg,
      &mut diff_sg,
    );
    assert!(
      diff_sg.has_breaking,
      "exposing 0.0.0.0/0:22 on aws_security_group must be breaking"
    );
    assert!(
      diff_sg
        .nodes
        .modified
        .iter()
        .flat_map(|m| m.changes.iter())
        .any(|c| c.field.contains("terraform.security.public_ingress") && c.breaking),
      "expected terraform.security.public_ingress breaking field change"
    );

    // 2. RED: Deleting stateful `aws_db_instance.primary` must be breaking with stateful detail.
    let dropped_db = AWS_STACK_TF.replace(
      "resource \"aws_db_instance\" \"primary\" {\n  identifier     = \"prod-postgres\"\n  engine         = \"postgres\"\n  instance_class = \"db.r6g.large\"\n  lifecycle {\n    prevent_destroy = true\n  }\n}",
      "",
    );
    let dropped_doc = import_terraform(&dropped_db, &ImportOptions::default())
      .expect("dropped db")
      .document;
    let mut diff_db = diff_documents(&base_doc, &dropped_doc);
    augment_any_source_diff(
      SourceFormat::Terraform,
      AWS_STACK_TF,
      &dropped_db,
      &mut diff_db,
    );
    assert!(diff_db.has_breaking);
    assert!(
      diff_db
        .nodes
        .removed
        .iter()
        .any(|n| n.id == "aws_db_instance_primary"
          && n.detail.as_deref().is_some_and(|d| d.contains("stateful"))),
      "expected stateful deletion warning detail on removed RDS instance"
    );

    // 3. GREEN: Hardening SG (restricting 0.0.0.0/0 -> 10.0.0.0/8) must NOT be breaking.
    let hardened_sg = AWS_STACK_TF.replace(
      "cidr_blocks = [\"0.0.0.0/0\"]",
      "cidr_blocks = [\"10.0.0.0/8\"]",
    );
    let hardened_doc = import_terraform(&hardened_sg, &ImportOptions::default())
      .expect("hardened")
      .document;
    let mut diff_harden = diff_documents(&base_doc, &hardened_doc);
    augment_any_source_diff(
      SourceFormat::Terraform,
      AWS_STACK_TF,
      &hardened_sg,
      &mut diff_harden,
    );
    assert!(
      !diff_harden.has_breaking,
      "hardening public CIDR to private RFC1918 must NOT be breaking: {:?}",
      diff_harden.nodes.modified
    );
  }
}
