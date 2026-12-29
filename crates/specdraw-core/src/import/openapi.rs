//! Zero-dependency deterministic OpenAPI 3.0 / 3.1 (YAML & JSON) importer
//! producing either a tag-grouped layered [`ArchDiagram`] (default / `--to arch`)
//! or an endpoint call [`SequenceDiagram`] (`--to sequence`).
//!
//! Reuses `serde_json` and `serde-saphyr` already bundled in `specdraw-core` so
//! the importer stays fast, deterministic, and `wasm32-unknown-unknown` compatible.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::Value;

use crate::convert::compute_editorial_slots;
use crate::ir::{
  ArchDiagram, ArchEdge, ArchLayer, ArchNode, ArchShape, CanvasConfig, Diagram, Document, EdgeKind,
  LegendItem, MessageKind, Meta, Overrides, Participant, ParticipantKind, SeqBranch, SeqDivider,
  SeqEvent, SeqGroup, SeqGroupKind, SeqMessage, SequenceDiagram, ThemeConfig, Tone,
  default_ir_version,
};

use super::mermaid::{sanitize_id, slugify};
use super::{
  ImportError, ImportOptions, ImportResult, ImportSourceFormat, ImportTargetKind, ImportWarning,
  derive_import_slug,
};

/// Maximum number of individual schema cards in the bottom `arch` swimlane before folding.
const MAX_SCHEMA_CARDS: usize = 4;
/// Maximum number of operations rendered in a single `sequence` diagram before truncating.
const MAX_SEQUENCE_OPS: usize = 8;
/// Maximum number of distinct tag service lifelines in a `sequence` diagram before grouping tail.
const MAX_SEQUENCE_TAG_PARTICIPANTS: usize = 4;

const HTTP_METHODS: [&str; 7] = ["get", "post", "put", "patch", "delete", "head", "options"];

// ============================================================================
// Public Entry Point
// ============================================================================

/// Imports an OpenAPI 3.0 / 3.1 YAML or JSON specification into a canonical
/// [`ArchDiagram`] (default / `--to arch`) or [`SequenceDiagram`] (`--to sequence`).
pub fn import_openapi(input: &str, options: &ImportOptions) -> Result<ImportResult, ImportError> {
  let trimmed = input.trim();
  if trimmed.is_empty() {
    return Err(ImportError::EmptyInput);
  }

  let as_sequence = match options.target_kind {
    ImportTargetKind::Auto | ImportTargetKind::Arch => false,
    ImportTargetKind::Sequence => true,
    other => {
      return Err(ImportError::ParseError {
        line: 1,
        message: format!(
          "target kind '{}' is not supported for 'openapi' input (expected 'auto', 'arch', or 'sequence')",
          other.as_str()
        ),
      });
    }
  };

  let root: Value = if trimmed.starts_with('{') {
    serde_json::from_str(trimmed).map_err(|err| ImportError::ParseError {
      line: err.line().max(1),
      message: format!("invalid OpenAPI JSON: {err}"),
    })?
  } else {
    serde_saphyr::from_str(trimmed).map_err(|err| ImportError::ParseError {
      line: 1,
      message: format!("invalid OpenAPI YAML: {err}"),
    })?
  };

  let mut warnings = Vec::new();
  let spec = extract_openapi_spec(&root, &mut warnings)?;

  let document = if as_sequence {
    build_sequence_document(&spec, options, &mut warnings)
  } else {
    build_arch_document(&spec, options)
  };

  let source_kind = if spec.spec_version.starts_with("2.") {
    "swagger_2".to_owned()
  } else {
    "openapi_3".to_owned()
  };

  Ok(ImportResult {
    document,
    source_format: ImportSourceFormat::OpenApi,
    source_kind,
    warnings,
  })
}

/// Normalized endpoint contract for a single OpenAPI tag domain, used by
/// `specdraw-core::diff::augment_source_diff` (closing `DF-01`) so deleting
/// an HTTP `(METHOD, path)` endpoint is always flagged as a breaking change
/// even when the visual `arch` summary folds endpoints into a single tag card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenApiTagContract {
  pub node_id: String,
  pub label: String,
  /// `"METHOD /path"` -> compact summary (`"operationId (status)"`).
  pub endpoints: BTreeMap<String, String>,
}

/// Extracts deterministic per-tag OpenAPI `(METHOD, path)` contracts keyed by
/// the exact `tag_<slug>` node ID produced by [`build_arch_document`].
pub(crate) fn extract_openapi_contracts(
  input: &str,
) -> Result<BTreeMap<String, OpenApiTagContract>, ImportError> {
  let trimmed = input.trim();
  if trimmed.is_empty() {
    return Err(ImportError::EmptyInput);
  }
  let root: Value = if trimmed.starts_with('{') {
    serde_json::from_str(trimmed).map_err(|err| ImportError::ParseError {
      line: err.line().max(1),
      message: format!("invalid OpenAPI JSON: {err}"),
    })?
  } else {
    serde_saphyr::from_str(trimmed).map_err(|err| ImportError::ParseError {
      line: 1,
      message: format!("invalid OpenAPI YAML: {err}"),
    })?
  };
  let mut warnings = Vec::new();
  let spec = extract_openapi_spec(&root, &mut warnings)?;

  let mut seq = 0usize;
  let mut used_ids: HashSet<String> = HashSet::new();
  used_ids.insert("api_client".to_owned());
  used_ids.insert("api_gateway".to_owned());

  let mut tag_to_node_id: HashMap<String, String> = HashMap::new();
  for tag in &spec.tag_order {
    let mut nid = format!(
      "tag_{}",
      sanitize_id(tag, "service", &mut seq)
        .replace('-', "_")
        .to_ascii_lowercase()
    );
    while !used_ids.insert(nid.clone()) {
      seq += 1;
      nid = format!("{nid}_{seq}");
    }
    tag_to_node_id.insert(tag.clone(), nid);
  }

  let mut out: BTreeMap<String, OpenApiTagContract> = BTreeMap::new();
  for op in &spec.operations {
    let node_id = tag_to_node_id
      .get(&op.tag)
      .cloned()
      .unwrap_or_else(|| "api_gateway".to_owned());
    let entry = out
      .entry(node_id.clone())
      .or_insert_with(|| OpenApiTagContract {
        node_id,
        label: truncate_text(&op.tag, 22),
        endpoints: BTreeMap::new(),
      });
    let ep_key = format!("{} {}", op.method, op.path);
    let ep_val = match op.operation_id.as_deref() {
      Some(oid) => format!("{oid} ({})", op.success_status),
      None => format!("status {}", op.success_status),
    };
    entry.endpoints.insert(ep_key, ep_val);
  }

  Ok(out)
}

// ============================================================================
// Normalized OpenAPI Model
// ============================================================================

#[derive(Debug, Clone)]
struct ParsedOperation {
  method: String,
  path: String,
  tag: String,
  operation_id: Option<String>,
  summary: Option<String>,
  requires_auth: bool,
  request_schemas: Vec<String>,
  response_schemas: Vec<String>,
  success_status: String,
  error_statuses: Vec<String>,
}

#[derive(Debug, Clone)]
struct ParsedOpenApiSpec {
  spec_version: String,
  api_title: String,
  api_version: Option<String>,
  server_display: Option<String>,
  auth_label: Option<String>,
  tag_order: Vec<String>,
  operations: Vec<ParsedOperation>,
}

fn extract_openapi_spec(
  root: &Value,
  warnings: &mut Vec<ImportWarning>,
) -> Result<ParsedOpenApiSpec, ImportError> {
  let Some(obj) = root.as_object() else {
    return Err(ImportError::ParseError {
      line: 1,
      message: "OpenAPI document root must be a YAML/JSON object".to_owned(),
    });
  };

  let spec_version = if let Some(v) = obj.get("openapi").and_then(Value::as_str) {
    v.trim().to_owned()
  } else if let Some(v) = obj.get("swagger").and_then(Value::as_str) {
    warnings.push(ImportWarning::new(
      1,
      "SWAGGER_2_BEST_EFFORT",
      format!("Detected legacy Swagger {v}; parsed via best-effort OpenAPI 3.x compatibility."),
    ));
    v.trim().to_owned()
  } else {
    return Err(ImportError::ParseError {
      line: 1,
      message: "missing required top-level `openapi` version field".to_owned(),
    });
  };

  let info = obj.get("info").and_then(Value::as_object);
  let api_title = info
    .and_then(|m| m.get("title"))
    .and_then(Value::as_str)
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or("OpenAPI Service")
    .to_owned();
  let api_version = info
    .and_then(|m| m.get("version"))
    .and_then(Value::as_str)
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToOwned::to_owned);

  let server_display = obj
    .get("servers")
    .and_then(Value::as_array)
    .and_then(|arr| arr.first())
    .and_then(|s| s.get("url"))
    .and_then(Value::as_str)
    .map(compact_server_url)
    .filter(|s| !s.is_empty());

  let auth_label = extract_auth_label(obj);
  let root_has_security = obj
    .get("security")
    .and_then(Value::as_array)
    .is_some_and(|arr| !arr.is_empty());

  let mut tag_order: Vec<String> = Vec::new();
  let mut seen_tags: HashSet<String> = HashSet::new();
  if let Some(tags) = obj.get("tags").and_then(Value::as_array) {
    for tag in tags {
      if let Some(name) = tag
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && seen_tags.insert(name.to_owned())
      {
        tag_order.push(name.to_owned());
      }
    }
  }

  let Some(paths_obj) = obj.get("paths").and_then(Value::as_object) else {
    return Err(ImportError::ParseError {
      line: 1,
      message: "OpenAPI specification contains no `paths` object".to_owned(),
    });
  };

  let mut operations: Vec<ParsedOperation> = Vec::new();
  for (path_str, path_item) in paths_obj {
    let Some(item_obj) = path_item.as_object() else {
      continue;
    };
    for method in HTTP_METHODS {
      let Some(op_val) = item_obj.get(method) else {
        continue;
      };
      let Some(op_obj) = op_val.as_object() else {
        continue;
      };

      let tag = op_obj
        .get("tags")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| infer_tag_from_path(path_str));
      if seen_tags.insert(tag.clone()) {
        tag_order.push(tag.clone());
      }

      let operation_id = op_obj
        .get("operationId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
      let summary = op_obj
        .get("summary")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

      let requires_auth = match op_obj.get("security").and_then(Value::as_array) {
        Some(arr) => !arr.is_empty(),
        None => root_has_security,
      };

      let mut req_set = BTreeSet::new();
      if let Some(rb) = op_obj.get("requestBody") {
        collect_schema_refs(rb, &mut req_set);
      }
      if let Some(params) = op_obj.get("parameters") {
        collect_schema_refs(params, &mut req_set);
      }

      let mut resp_set = BTreeSet::new();
      let mut success_status: Option<String> = None;
      let mut error_statuses: Vec<String> = Vec::new();
      if let Some(responses) = op_obj.get("responses").and_then(Value::as_object) {
        for (status, resp_val) in responses {
          if status.starts_with('2') {
            if success_status.is_none() {
              success_status = Some(status.clone());
            }
            collect_schema_refs(resp_val, &mut resp_set);
          } else if status.starts_with('4') || status.starts_with('5') {
            error_statuses.push(status.clone());
          } else if status == "default" && success_status.is_none() {
            collect_schema_refs(resp_val, &mut resp_set);
          }
        }
      }
      error_statuses.sort();

      operations.push(ParsedOperation {
        method: method.to_ascii_uppercase(),
        path: path_str.clone(),
        tag,
        operation_id,
        summary,
        requires_auth,
        request_schemas: req_set.into_iter().collect(),
        response_schemas: resp_set.into_iter().collect(),
        success_status: success_status.unwrap_or_else(|| "200".to_owned()),
        error_statuses,
      });
    }
  }

  if operations.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "OpenAPI specification defines no HTTP operations under `paths`".to_owned(),
    });
  }

  // Keep only tags that actually have at least one operation.
  let active_tags: HashSet<&str> = operations.iter().map(|op| op.tag.as_str()).collect();
  tag_order.retain(|t| active_tags.contains(t.as_str()));

  Ok(ParsedOpenApiSpec {
    spec_version,
    api_title,
    api_version,
    server_display,
    auth_label,
    tag_order,
    operations,
  })
}

fn extract_auth_label(root_obj: &serde_json::Map<String, Value>) -> Option<String> {
  let schemes = root_obj
    .get("components")
    .and_then(|c| c.get("securitySchemes"))
    .and_then(Value::as_object)
    .or_else(|| {
      root_obj
        .get("securityDefinitions")
        .and_then(Value::as_object)
    })?;
  let (name, def) = schemes.iter().next()?;
  let kind = def
    .get("type")
    .and_then(Value::as_str)
    .unwrap_or("")
    .to_ascii_lowercase();
  let scheme = def
    .get("scheme")
    .and_then(Value::as_str)
    .unwrap_or("")
    .to_ascii_lowercase();
  let label = match (kind.as_str(), scheme.as_str()) {
    ("http", "bearer") => "Bearer JWT".to_owned(),
    ("http", "basic") => "Basic Auth".to_owned(),
    ("apikey", _) => "API Key".to_owned(),
    ("oauth2", _) => "OAuth 2.0".to_owned(),
    ("openidconnect", _) => "OIDC".to_owned(),
    _ => truncate_text(name, 18),
  };
  Some(label)
}

fn collect_schema_refs(val: &Value, out: &mut BTreeSet<String>) {
  match val {
    Value::Object(map) => {
      if let Some(ref_str) = map.get("$ref").and_then(Value::as_str)
        && let Some(schema_name) = extract_schema_name_from_ref(ref_str)
      {
        out.insert(schema_name.to_owned());
      }
      for child in map.values() {
        collect_schema_refs(child, out);
      }
    }
    Value::Array(arr) => {
      for item in arr {
        collect_schema_refs(item, out);
      }
    }
    _ => {}
  }
}

fn extract_schema_name_from_ref(ref_str: &str) -> Option<&str> {
  ref_str
    .strip_prefix("#/components/schemas/")
    .or_else(|| ref_str.strip_prefix("#/definitions/"))
    .map(str::trim)
    .filter(|s| !s.is_empty() && !s.contains('/'))
}

fn infer_tag_from_path(path: &str) -> String {
  for seg in path.split('/') {
    let s = seg.trim();
    if s.is_empty() || s.starts_with('{') {
      continue;
    }
    let lower = s.to_ascii_lowercase();
    if lower == "api"
      || (lower.starts_with('v')
        && lower.len() <= 3
        && lower[1..].bytes().all(|b| b.is_ascii_digit()))
    {
      continue;
    }
    let mut chars = s.chars();
    return match chars.next() {
      Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
      None => "Core API".to_owned(),
    };
  }
  "Core API".to_owned()
}

fn compact_server_url(raw: &str) -> String {
  let stripped = raw
    .trim()
    .strip_prefix("https://")
    .or_else(|| raw.trim().strip_prefix("http://"))
    .unwrap_or(raw.trim())
    .trim_end_matches('/');
  truncate_text(stripped, 28)
}

// ============================================================================
// Projection 1: Layered API Architecture Overview (`kind: "arch"`)
// ============================================================================

fn build_arch_document(spec: &ParsedOpenApiSpec, options: &ImportOptions) -> Document {
  let mut seq = 0usize;
  let mut used_ids: HashSet<String> = HashSet::new();
  used_ids.insert("api_client".to_owned());
  used_ids.insert("api_gateway".to_owned());

  // Layer 1: Clients & API Gateway.
  let client_sub = spec
    .server_display
    .clone()
    .unwrap_or_else(|| "HTTPS / JSON".to_owned());
  let gw_sub = match &spec.auth_label {
    Some(auth) => format!("OpenAPI {} · {auth}", short_oas_version(&spec.spec_version)),
    None => format!("OpenAPI {} Router", short_oas_version(&spec.spec_version)),
  };

  let entry_slots = compute_editorial_slots(2);
  let layer_entry = ArchLayer {
    id: "layer_entry".to_owned(),
    name: "Clients & API Gateway".to_owned(),
    tone: Tone::Blue,
    height_weight: 1.0,
    nodes: vec![
      ArchNode {
        id: "api_client".to_owned(),
        title: "API Client".to_owned(),
        subtitle: Some(client_sub),
        shape: ArchShape::User,
        icon: None,
        row: 0,
        col: Some(entry_slots[0].0),
        span: Some(entry_slots[0].1),
        featured: false,
        dashed: false,
        enclose: Vec::new(),
      },
      ArchNode {
        id: "api_gateway".to_owned(),
        title: "API Gateway".to_owned(),
        subtitle: Some(gw_sub),
        shape: ArchShape::Gateway,
        icon: None,
        row: 0,
        col: Some(entry_slots[1].0),
        span: Some(entry_slots[1].1),
        featured: true,
        dashed: false,
        enclose: Vec::new(),
      },
    ],
  };

  // Group operations by tag.
  let mut ops_by_tag: HashMap<&str, Vec<&ParsedOperation>> = HashMap::new();
  for op in &spec.operations {
    ops_by_tag.entry(op.tag.as_str()).or_default().push(op);
  }

  // Layer 2: Tag-grouped API service cards (chunked cleanly to <= 4 per row).
  let mut layers: Vec<ArchLayer> = vec![layer_entry];
  let mut edges: Vec<ArchEdge> = vec![ArchEdge {
    id: None,
    from: "api_client".to_owned(),
    to: "api_gateway".to_owned(),
    label: Some("HTTPS".to_owned()),
    kind: EdgeKind::Main,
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
  }];

  let mut tag_node_id: HashMap<&str, String> = HashMap::new();
  let mut tag_col_center: HashMap<String, f32> = HashMap::new();
  let tag_chunks: Vec<&[String]> = spec.tag_order.chunks(4).collect();
  let multi_tag_layers = tag_chunks.len() > 1;

  for (ci, chunk) in tag_chunks.into_iter().enumerate() {
    let slots = compute_editorial_slots(chunk.len());
    let mut nodes = Vec::with_capacity(chunk.len());
    for (pos, tag) in chunk.iter().enumerate() {
      let mut nid = format!(
        "tag_{}",
        sanitize_id(tag, "service", &mut seq)
          .replace('-', "_")
          .to_ascii_lowercase()
      );
      while !used_ids.insert(nid.clone()) {
        seq += 1;
        nid = format!("{nid}_{seq}");
      }
      let ops = ops_by_tag
        .get(tag.as_str())
        .map(Vec::as_slice)
        .unwrap_or(&[]);
      let methods: BTreeSet<&str> = ops.iter().map(|o| o.method.as_str()).collect();
      let methods_str: Vec<&str> = methods.into_iter().take(3).collect();
      let op_word = if ops.len() == 1 { "op" } else { "ops" };
      let subtitle = format!("{} {op_word} · {}", ops.len(), methods_str.join(", "));
      let (col, span) = slots[pos];
      tag_col_center.insert(nid.clone(), col + span * 0.5);
      tag_node_id.insert(tag.as_str(), nid.clone());

      nodes.push(ArchNode {
        id: nid.clone(),
        title: truncate_text(tag, 22),
        subtitle: Some(truncate_text(&subtitle, 28)),
        shape: ArchShape::Card,
        icon: None,
        row: 0,
        col: Some(col),
        span: Some(span),
        featured: false,
        dashed: false,
        enclose: Vec::new(),
      });

      let route_prefix = common_path_prefix(ops);
      edges.push(ArchEdge {
        id: None,
        from: "api_gateway".to_owned(),
        to: nid,
        label: route_prefix,
        kind: EdgeKind::Main,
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

    layers.push(ArchLayer {
      id: if multi_tag_layers {
        format!("layer_services_{}", ci + 1)
      } else {
        "layer_services".to_owned()
      },
      name: if multi_tag_layers {
        format!("API Domains ({})", ci + 1)
      } else {
        "API Domains".to_owned()
      },
      tone: Tone::Teal,
      height_weight: 1.0,
      nodes,
    });
  }

  // Layer 3: Referenced Domain Schemas (`components.schemas`) with barycenter ordering & folding.
  let mut schema_owners: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
  for op in &spec.operations {
    let Some(tid) = tag_node_id.get(op.tag.as_str()) else {
      continue;
    };
    for s in op.request_schemas.iter().chain(op.response_schemas.iter()) {
      schema_owners
        .entry(s.clone())
        .or_default()
        .insert(tid.clone());
    }
  }

  let mut has_schema_edges = false;
  if !schema_owners.is_empty() {
    let mut ranked: Vec<(String, Vec<String>)> = schema_owners
      .into_iter()
      .map(|(name, owners)| (name, owners.into_iter().collect()))
      .collect();
    ranked.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));

    struct SchemaCard {
      id: String,
      title: String,
      subtitle: Option<String>,
      dashed: bool,
      owners: Vec<String>,
    }

    let mut cards: Vec<SchemaCard> = Vec::new();
    if ranked.len() <= MAX_SCHEMA_CARDS {
      for (name, owners) in ranked {
        let mut sid = format!(
          "schema_{}",
          sanitize_id(&name, "model", &mut seq)
            .replace('-', "_")
            .to_ascii_lowercase()
        );
        while !used_ids.insert(sid.clone()) {
          seq += 1;
          sid = format!("{sid}_{seq}");
        }
        cards.push(SchemaCard {
          id: sid,
          title: truncate_text(&name, 22),
          subtitle: Some("Schema".to_owned()),
          dashed: false,
          owners,
        });
      }
    } else {
      let cap = MAX_SCHEMA_CARDS.saturating_sub(1);
      let (head, tail) = ranked.split_at(cap);
      for (name, owners) in head {
        let mut sid = format!(
          "schema_{}",
          sanitize_id(name, "model", &mut seq)
            .replace('-', "_")
            .to_ascii_lowercase()
        );
        while !used_ids.insert(sid.clone()) {
          seq += 1;
          sid = format!("{sid}_{seq}");
        }
        cards.push(SchemaCard {
          id: sid,
          title: truncate_text(name, 22),
          subtitle: Some("Schema".to_owned()),
          dashed: false,
          owners: owners.clone(),
        });
      }
      let mut folded_owners: BTreeSet<String> = BTreeSet::new();
      for (_, owners) in tail {
        for o in owners {
          folded_owners.insert(o.clone());
        }
      }
      let preview: Vec<&str> = tail.iter().take(2).map(|(n, _)| n.as_str()).collect();
      let sub = if tail.len() > 2 {
        format!("{}…", preview.join(", "))
      } else {
        preview.join(", ")
      };
      cards.push(SchemaCard {
        id: "schema_more".to_owned(),
        title: format!("+{} Schemas", tail.len()),
        subtitle: Some(truncate_text(&sub, 28)),
        dashed: true,
        owners: folded_owners.into_iter().collect(),
      });
    }

    // Order schema cards horizontally by average column of referencing tags to minimize crossings.
    cards.sort_by(|a, b| {
      let ba = schema_barycenter(&a.owners, &tag_col_center);
      let bb = schema_barycenter(&b.owners, &tag_col_center);
      ba.total_cmp(&bb)
        .then_with(|| a.dashed.cmp(&b.dashed))
        .then_with(|| a.title.cmp(&b.title))
    });

    let slots = compute_editorial_slots(cards.len());
    let mut schema_nodes = Vec::with_capacity(cards.len());
    for (pos, card) in cards.into_iter().enumerate() {
      let (col, span) = slots[pos];
      schema_nodes.push(ArchNode {
        id: card.id.clone(),
        title: card.title,
        subtitle: card.subtitle,
        shape: ArchShape::Database,
        icon: None,
        row: 0,
        col: Some(col),
        span: Some(span),
        featured: false,
        dashed: card.dashed,
        enclose: Vec::new(),
      });
      for owner in card.owners {
        has_schema_edges = true;
        edges.push(ArchEdge {
          id: None,
          from: owner,
          to: card.id.clone(),
          label: None,
          kind: EdgeKind::Dashed,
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
    }

    layers.push(ArchLayer {
      id: "layer_schemas".to_owned(),
      name: "Domain Schemas".to_owned(),
      tone: Tone::Purple,
      height_weight: 1.0,
      nodes: schema_nodes,
    });
  }

  let mut legend = vec![LegendItem {
    kind: EdgeKind::Main,
    label: "API Route".to_owned(),
  }];
  if has_schema_edges {
    legend.push(LegendItem {
      kind: EdgeKind::Dashed,
      label: "Schema Contract".to_owned(),
    });
  }

  let canvas = if layers.len() <= 2 {
    CanvasConfig {
      width: Some(860),
      height: None,
      padding: 36,
    }
  } else {
    CanvasConfig::default()
  };

  let title = options
    .title
    .clone()
    .unwrap_or_else(|| format!("{} — API Architecture", spec.api_title));
  let slug = derive_import_slug(options, &slugify(&spec.api_title, "openapi-arch"));
  let ver_suffix = spec
    .api_version
    .as_deref()
    .map(|v| format!(" v{v}"))
    .unwrap_or_default();

  Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(format!(
        "OpenAPI {}{ver_suffix} ({} tags, {} operations)",
        short_oas_version(&spec.spec_version),
        spec.tag_order.len(),
        spec.operations.len()
      )),
      domain: Some("REST API".to_owned()),
      stack: format!("OpenAPI {}", short_oas_version(&spec.spec_version)),
      caption: None,
      alt: None,
      forbidden: Vec::new(),
    },
    theme: ThemeConfig {
      preset: options.theme,
      ..ThemeConfig::default()
    },
    canvas,
    diagram: Diagram::Arch(ArchDiagram {
      layers,
      edges,
      legend,
    }),
    overrides: Overrides::default(),
  }
}

// ============================================================================
// Projection 2: Endpoint Call Sequence (`kind: "sequence"`)
// ============================================================================

fn build_sequence_document(
  spec: &ParsedOpenApiSpec,
  options: &ImportOptions,
  warnings: &mut Vec<ImportWarning>,
) -> Document {
  let mut seq = 0usize;
  let mut used_ids: HashSet<String> = HashSet::new();
  used_ids.insert("client".to_owned());
  used_ids.insert("gateway".to_owned());
  used_ids.insert("auth".to_owned());

  // Order operations by declared tag order so grouped dividers stay contiguous.
  let tag_pos: HashMap<&str, usize> = spec
    .tag_order
    .iter()
    .enumerate()
    .map(|(i, t)| (t.as_str(), i))
    .collect();
  let mut ordered_ops: Vec<&ParsedOperation> = spec.operations.iter().collect();
  ordered_ops.sort_by_key(|op| tag_pos.get(op.tag.as_str()).copied().unwrap_or(usize::MAX));

  if ordered_ops.len() > MAX_SEQUENCE_OPS {
    warnings.push(ImportWarning::new(
      1,
      "OPENAPI_OPS_TRUNCATED",
      format!(
        "OpenAPI spec defines {} operations; sequence projection displays the first {MAX_SEQUENCE_OPS} for readability.",
        ordered_ops.len()
      ),
    ));
    ordered_ops.truncate(MAX_SEQUENCE_OPS);
  }

  let any_auth = ordered_ops.iter().any(|op| op.requires_auth) && spec.auth_label.is_some();

  let mut participants: Vec<Participant> = vec![
    Participant {
      id: "client".to_owned(),
      label: "API Client".to_owned(),
      subtitle: Some("Consumer".to_owned()),
      kind: ParticipantKind::Client,
      tone: Some(Tone::Blue),
    },
    Participant {
      id: "gateway".to_owned(),
      label: "API Gateway".to_owned(),
      subtitle: spec.server_display.clone(),
      kind: ParticipantKind::Service,
      tone: Some(Tone::Teal),
    },
  ];

  if any_auth {
    participants.push(Participant {
      id: "auth".to_owned(),
      label: "Auth Guard".to_owned(),
      subtitle: spec.auth_label.clone(),
      kind: ParticipantKind::External,
      tone: Some(Tone::Amber),
    });
  }

  // Assign service participants to active tags (folding overflow beyond MAX_SEQUENCE_TAG_PARTICIPANTS).
  let mut tag_to_pid: HashMap<&str, String> = HashMap::new();
  let mut active_tag_order: Vec<&str> = Vec::new();
  for op in &ordered_ops {
    if !active_tag_order.contains(&op.tag.as_str()) {
      active_tag_order.push(op.tag.as_str());
    }
  }
  let svc_tones = [Tone::Green, Tone::Purple, Tone::Blue, Tone::Slate];
  let fold_overflow = active_tag_order.len() > MAX_SEQUENCE_TAG_PARTICIPANTS;
  let individual_limit = if fold_overflow {
    MAX_SEQUENCE_TAG_PARTICIPANTS.saturating_sub(1)
  } else {
    active_tag_order.len()
  };

  for (idx, &tag) in active_tag_order.iter().enumerate() {
    if idx < individual_limit {
      let mut pid = format!(
        "svc_{}",
        sanitize_id(tag, "api", &mut seq)
          .replace('-', "_")
          .to_ascii_lowercase()
      );
      while !used_ids.insert(pid.clone()) {
        seq += 1;
        pid = format!("{pid}_{seq}");
      }
      participants.push(Participant {
        id: pid.clone(),
        label: truncate_text(tag, 18),
        subtitle: Some("Service".to_owned()),
        kind: ParticipantKind::Service,
        tone: Some(svc_tones[idx % svc_tones.len()]),
      });
      tag_to_pid.insert(tag, pid);
    } else {
      tag_to_pid.insert(tag, "svc_domain".to_owned());
    }
  }
  if fold_overflow {
    participants.push(Participant {
      id: "svc_domain".to_owned(),
      label: "Domain APIs".to_owned(),
      subtitle: Some("Other Tags".to_owned()),
      kind: ParticipantKind::Service,
      tone: Some(Tone::Slate),
    });
  }

  // Emit structured sequence events.
  let mut events: Vec<SeqEvent> = Vec::new();
  if any_auth {
    let auth_scheme = spec.auth_label.as_deref().unwrap_or("Credentials");
    events.push(SeqEvent::Divider(SeqDivider {
      label: "Authentication".to_owned(),
    }));
    events.push(SeqEvent::Message(seq_msg(
      "gateway",
      "auth",
      format!("Verify {auth_scheme}"),
      MessageKind::Sync,
      false,
      false,
    )));
    events.push(SeqEvent::Message(seq_msg(
      "auth",
      "gateway",
      "Principal OK".to_owned(),
      MessageKind::Return,
      false,
      false,
    )));
  }

  let show_tag_dividers = active_tag_order.len() >= 2;
  let mut last_tag: Option<&str> = None;
  let mut used_alt_error = false;

  for op in &ordered_ops {
    if show_tag_dividers && last_tag != Some(op.tag.as_str()) {
      events.push(SeqEvent::Divider(SeqDivider {
        label: format!("{} Endpoints", op.tag),
      }));
      last_tag = Some(op.tag.as_str());
    }

    let svc_pid = tag_to_pid
      .get(op.tag.as_str())
      .cloned()
      .unwrap_or_else(|| "gateway".to_owned());

    let req_label = format!("{} {}", op.method, truncate_text(&op.path, 34));
    let dispatch_label = format_operation_call_label(op);
    let resp_label = format_operation_response_label(op);

    events.push(SeqEvent::Message(seq_msg(
      "client",
      "gateway",
      req_label,
      MessageKind::Sync,
      true,
      false,
    )));
    events.push(SeqEvent::Message(seq_msg(
      "gateway",
      &svc_pid,
      dispatch_label,
      MessageKind::Sync,
      false,
      false,
    )));

    // Render one concise `alt` fragment on the first write endpoint with explicit 4xx/5xx errors.
    let should_show_alt = !used_alt_error
      && ordered_ops.len() <= 6
      && matches!(op.method.as_str(), "POST" | "PUT" | "PATCH")
      && !op.error_statuses.is_empty();

    if should_show_alt {
      used_alt_error = true;
      let err_codes = op
        .error_statuses
        .iter()
        .take(2)
        .cloned()
        .collect::<Vec<_>>()
        .join(" / ");
      events.push(SeqEvent::Group(SeqGroup {
        id: None,
        kind: SeqGroupKind::Alt,
        label: format!("{} OK", op.success_status),
        events: vec![
          SeqEvent::Message(seq_msg(
            &svc_pid,
            "gateway",
            resp_label.clone(),
            MessageKind::Return,
            false,
            false,
          )),
          SeqEvent::Message(seq_msg(
            "gateway",
            "client",
            resp_label,
            MessageKind::Return,
            false,
            true,
          )),
        ],
        else_branches: vec![SeqBranch {
          label: format!("{err_codes} Error"),
          events: vec![SeqEvent::Message(seq_msg(
            "gateway",
            "client",
            format!("{err_codes} Error"),
            MessageKind::Error,
            false,
            false,
          ))],
        }],
      }));
    } else {
      events.push(SeqEvent::Message(seq_msg(
        &svc_pid,
        "gateway",
        resp_label.clone(),
        MessageKind::Return,
        false,
        false,
      )));
      events.push(SeqEvent::Message(seq_msg(
        "gateway",
        "client",
        resp_label,
        MessageKind::Return,
        false,
        true,
      )));
    }
  }

  let title = options
    .title
    .clone()
    .unwrap_or_else(|| format!("{} — API Call Sequence", spec.api_title));
  let slug = derive_import_slug(options, &slugify(&spec.api_title, "openapi-sequence"));

  Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(format!(
        "Generated from OpenAPI {} ({} operations)",
        short_oas_version(&spec.spec_version),
        ordered_ops.len()
      )),
      domain: Some("REST API".to_owned()),
      stack: format!("OpenAPI {}", short_oas_version(&spec.spec_version)),
      caption: None,
      alt: None,
      forbidden: Vec::new(),
    },
    theme: ThemeConfig {
      preset: options.theme,
      ..ThemeConfig::default()
    },
    canvas: CanvasConfig::default(),
    diagram: Diagram::Sequence(SequenceDiagram {
      autonumber: true,
      participants,
      events,
    }),
    overrides: Overrides::default(),
  }
}

fn seq_msg(
  from: &str,
  to: &str,
  label: String,
  kind: MessageKind,
  activate: bool,
  deactivate: bool,
) -> SeqMessage {
  SeqMessage {
    id: None,
    from: from.to_owned(),
    to: to.to_owned(),
    label,
    kind,
    activate,
    deactivate,
    tone: None,
    color: None,
    animated: None,
    line_style: None,
    start_marker: None,
    end_marker: None,
  }
}

fn format_operation_call_label(op: &ParsedOperation) -> String {
  let base = op
    .operation_id
    .as_deref()
    .or(op.summary.as_deref())
    .unwrap_or(op.path.as_str());
  if let Some(req) = op.request_schemas.first() {
    truncate_text(&format!("{base}({req})"), 34)
  } else {
    truncate_text(base, 34)
  }
}

fn format_operation_response_label(op: &ParsedOperation) -> String {
  if let Some(resp) = op.response_schemas.first() {
    truncate_text(&format!("{} {resp}", op.success_status), 28)
  } else {
    let phrase = match op.success_status.as_str() {
      "201" => "Created",
      "202" => "Accepted",
      "204" => "No Content",
      _ => "OK",
    };
    format!("{} {phrase}", op.success_status)
  }
}

// ============================================================================
// Shared Formatting & Geometry Helpers
// ============================================================================

fn common_path_prefix(ops: &[&ParsedOperation]) -> Option<String> {
  if ops.is_empty() {
    return None;
  }
  let split_paths: Vec<Vec<&str>> = ops
    .iter()
    .map(|o| o.path.split('/').filter(|s| !s.is_empty()).collect())
    .collect();
  let mut prefix: Vec<&str> = Vec::new();
  let min_len = split_paths.iter().map(Vec::len).min().unwrap_or(0);
  for i in 0..min_len {
    let seg = split_paths[0][i];
    if seg.starts_with('{') {
      break;
    }
    if split_paths.iter().all(|p| p[i] == seg) {
      prefix.push(seg);
    } else {
      break;
    }
  }
  if prefix.is_empty() {
    let first = split_paths[0].first().copied()?;
    if first.starts_with('{') {
      return None;
    }
    Some(truncate_text(&format!("/{first}"), 20))
  } else {
    Some(truncate_text(&format!("/{}", prefix.join("/")), 20))
  }
}

fn schema_barycenter(owners: &[String], tag_col_center: &HashMap<String, f32>) -> f32 {
  let mut sum = 0.0_f32;
  let mut count = 0usize;
  for owner in owners {
    if let Some(&col) = tag_col_center.get(owner) {
      sum += col;
      count += 1;
    }
  }
  if count == 0 {
    6.0
  } else {
    sum / (count as f32)
  }
}

fn short_oas_version(raw: &str) -> String {
  let mut parts = raw.split('.');
  match (parts.next(), parts.next()) {
    (Some(maj), Some(min)) => format!("{maj}.{min}"),
    _ => raw.to_owned(),
  }
}

fn truncate_text(raw: &str, max_chars: usize) -> String {
  let clean = raw.split_whitespace().collect::<Vec<_>>().join(" ");
  if clean.chars().count() <= max_chars {
    clean
  } else {
    let prefix: String = clean.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{}…", prefix.trim_end())
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::import::{ImportFormat, import_source};
  use crate::render::Engine;

  #[test]
  fn imports_golden_openapi_yaml_and_json_into_zero_lint_arch_and_sequence() {
    let mut engine = Engine::bundled();
    let specs = [
      (
        "commerce-api.yaml",
        include_str!("../../../../fixtures/openapi/commerce-api.yaml"),
      ),
      (
        "webhooks-api.json",
        include_str!("../../../../fixtures/openapi/webhooks-api.json"),
      ),
    ];

    for (name, raw) in specs {
      // 1. Default auto-detected Arch projection (`--strict`).
      let arch_res = import_source(
        raw,
        &ImportOptions {
          from: ImportFormat::Auto,
          source_name: Some(name.to_owned()),
          ..ImportOptions::default()
        },
      )
      .unwrap_or_else(|e| panic!("failed arch import for {name}: {e}"));
      assert_eq!(arch_res.source_format, ImportSourceFormat::OpenApi);
      assert_eq!(arch_res.source_kind, "openapi_3");
      assert_eq!(arch_res.document.kind(), crate::ir::DiagramKind::Arch);
      assert!(
        arch_res.warnings.is_empty(),
        "unexpected warnings for {name}: {:?}",
        arch_res.warnings
      );
      let arch_rep = engine.validate(&arch_res.document);
      assert!(
        arch_rep.ok && arch_rep.warning_count == 0,
        "OpenAPI Arch failed strict lint for {name}: {:?}",
        arch_rep.diagnostics
      );

      // 2. `--to sequence` projection (`--strict`).
      let seq_res = import_source(
        raw,
        &ImportOptions {
          from: ImportFormat::Auto,
          source_name: Some(name.to_owned()),
          target_kind: ImportTargetKind::Sequence,
          ..ImportOptions::default()
        },
      )
      .unwrap_or_else(|e| panic!("failed sequence import for {name}: {e}"));
      assert_eq!(seq_res.document.kind(), crate::ir::DiagramKind::Sequence);
      let seq_rep = engine.validate(&seq_res.document);
      assert!(
        seq_rep.ok && seq_rep.warning_count == 0,
        "OpenAPI Sequence failed strict lint for {name}: {:?}",
        seq_rep.diagnostics
      );
    }
  }

  #[test]
  fn rejects_empty_paths_and_incompatible_target_kind() {
    let empty_paths = "openapi: 3.1.0\ninfo:\n  title: Empty\n  version: 1.0.0\npaths: {}\n";
    assert!(import_openapi(empty_paths, &ImportOptions::default()).is_err());

    let valid = include_str!("../../../../fixtures/openapi/webhooks-api.json");
    assert!(
      import_openapi(
        valid,
        &ImportOptions {
          target_kind: ImportTargetKind::Er,
          ..ImportOptions::default()
        }
      )
      .is_err()
    );
  }

  #[test]
  fn df01_openapi_endpoint_deletion_flags_breaking_even_under_arch_summary() {
    use crate::diff::{augment_source_diff, diff_documents};

    let base = include_str!("../../../../fixtures/openapi/commerce-api.yaml");
    // Delete `GET /v2/orders/{orderId}` while keeping `POST /v2/orders` in the same `Orders` tag.
    let marker_start = base
      .find("  /v2/orders/{orderId}:")
      .expect("fixture has /v2/orders/{orderId}");
    let marker_end = base
      .find("  /v2/payments/authorize:")
      .expect("fixture has /v2/payments/authorize");
    let mutated = format!("{}{}", &base[..marker_start], &base[marker_end..]);

    let old_doc = import_openapi(base, &ImportOptions::default())
      .expect("old openapi")
      .document;
    let new_doc = import_openapi(&mutated, &ImportOptions::default())
      .expect("new openapi")
      .document;

    let mut diff = diff_documents(&old_doc, &new_doc);
    augment_source_diff(ImportSourceFormat::OpenApi, base, &mutated, &mut diff);
    assert!(
      diff.has_breaking,
      "DF-01: deleting GET /v2/orders/{{orderId}} must set has_breaking=true: {diff:?}"
    );
    assert!(
      diff.nodes.modified.iter().any(|m| {
        m.breaking
          && m
            .changes
            .iter()
            .any(|c| c.field == "openapi.endpoint.GET /v2/orders/{orderId}" && c.breaking)
      }),
      "expected explicit breaking openapi.endpoint.GET /v2/orders/{{orderId}} delta: {:?}",
      diff.nodes.modified
    );
  }
}
