//! Zero-dependency deterministic Kubernetes manifest importer (`import --from k8s`)
//! producing publication-grade layered [`ArchDiagram`] (default / `--to arch`) or
//! [`C4Diagram`] (`--to c4`) with namespace grouping, automatic selector/Ingress/
//! ConfigMap/PVC edge inference, and built-in pure-SVG tech-stack icons.
//!
//! Supports multi-document YAML (`---`), JSON manifests, and `kind: List` / `*List`
//! bundles (`kubectl get -o yaml|json`) while remaining 100% `wasm32-unknown-unknown`
//! compatible.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;

use crate::convert::compute_editorial_slots;
use crate::ir::{
  ArchDiagram, ArchEdge, ArchLayer, ArchNode, ArchShape, C4Boundary, C4BoundaryKind, C4Diagram,
  C4Element, C4ElementKind, C4Level, C4Relation, CanvasConfig, Corridor, Diagram, Document,
  EdgeKind, FlowDirection, LegendItem, Meta, Overrides, ThemeConfig, Tone, default_ir_version,
};

use super::compose::classify_service;
use super::mermaid::{sanitize_id, slugify};
use super::{
  ImportError, ImportOptions, ImportResult, ImportSourceFormat, ImportTargetKind, ImportWarning,
  derive_import_slug,
};

/// Maximum cards placed on a single 12-column row inside an `arch` swimlane.
const MAX_NODES_PER_ROW: usize = 4;

/// Well-known Kubernetes kinds recognized during `--from auto` sniffing.
pub(crate) const K8S_KNOWN_KINDS: &[&str] = &[
  "Ingress",
  "Service",
  "Deployment",
  "StatefulSet",
  "DaemonSet",
  "CronJob",
  "Job",
  "ConfigMap",
  "PersistentVolumeClaim",
  "Pod",
  "Namespace",
  "List",
  "ServiceAccount",
  "HorizontalPodAutoscaler",
  "PodDisruptionBudget",
  "NetworkPolicy",
  "Secret",
  "Role",
  "RoleBinding",
  "ClusterRole",
  "ClusterRoleBinding",
  "IngressClass",
  "StorageClass",
];

// ============================================================================
// Public Entry Point & Contract Extraction for Breaking Diffs
// ============================================================================

/// Imports a Kubernetes YAML (single or multi-doc `---`) or JSON manifest into a
/// canonical [`ArchDiagram`] (default / `--to arch`) or [`C4Diagram`] (`--to c4`).
pub fn import_k8s(input: &str, options: &ImportOptions) -> Result<ImportResult, ImportError> {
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
          "target kind '{}' is not supported for 'k8s' input (expected 'auto', 'arch', or 'c4')",
          other.as_str()
        ),
      });
    }
  };

  let mut warnings = Vec::new();
  let spec = parse_k8s_manifest(trimmed, &mut warnings)?;

  let document = if as_c4 {
    build_c4_document(&spec, options)
  } else {
    build_arch_document(&spec, options)
  };

  Ok(ImportResult {
    document,
    source_format: ImportSourceFormat::Kubernetes,
    source_kind: "kubernetes".to_owned(),
    warnings,
  })
}

/// Normalized port contract for a single Kubernetes `Service` used by
/// `specdraw-core::diff` to flag port removals/mutations as breaking changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct K8sServiceContract {
  pub node_id: String,
  pub label: String,
  pub service_type: String,
  /// Port key (`name` if provided, otherwise `{port}`) -> normalized `"{port}->{target}/{proto}"`.
  pub ports: BTreeMap<String, String>,
}

/// Extracts deterministic [`K8sServiceContract`] entries keyed by canonical node ID
/// so `specdraw diff` and `specdraw diff --git` flag changed or removed K8s service
/// ports and service-type downgrades as breaking changes.
pub(crate) fn extract_k8s_service_contracts(
  input: &str,
) -> Result<BTreeMap<String, K8sServiceContract>, ImportError> {
  let mut warnings = Vec::new();
  let spec = parse_k8s_manifest(input.trim(), &mut warnings)?;
  let mut out = BTreeMap::new();
  for res in &spec.resources {
    if res.kind != K8sKind::Service {
      continue;
    }
    let mut ports = BTreeMap::new();
    for p in &res.service_ports {
      let key = p
        .name
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| p.port.to_string());
      ports.insert(key, p.contract_signature());
    }
    out.insert(
      res.id.clone(),
      K8sServiceContract {
        node_id: res.id.clone(),
        label: res.name.clone(),
        service_type: res
          .service_type
          .clone()
          .unwrap_or_else(|| "ClusterIP".to_owned()),
        ports,
      },
    );
  }
  Ok(out)
}

/// Returns `true` when `input` carries a strong Kubernetes manifest signature
/// (`apiVersion` + known `kind` + `metadata`/`items`) in YAML or JSON.
#[must_use]
pub fn looks_like_k8s_manifest(input: &str) -> bool {
  let trimmed = input.trim();
  if trimmed.is_empty() {
    return false;
  }
  if trimmed.starts_with('{') {
    let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
      return false;
    };
    return is_k8s_json_object(&val);
  }

  let mut has_api_version = false;
  let mut has_known_kind = false;
  let mut has_metadata_or_items = false;

  for raw in trimmed.lines() {
    let line = raw.trim_end();
    if line.is_empty() || line.starts_with('#') {
      continue;
    }
    if line == "---" || line == "..." {
      if has_api_version && has_known_kind && has_metadata_or_items {
        return true;
      }
      has_api_version = false;
      has_known_kind = false;
      has_metadata_or_items = false;
      continue;
    }
    if line.starts_with(' ') || line.starts_with('\t') {
      continue;
    }
    if let Some(rest) = line.strip_prefix("apiVersion:") {
      let val = strip_yaml_scalar(rest);
      if !val.is_empty() {
        has_api_version = true;
      }
    } else if let Some(rest) = line.strip_prefix("kind:") {
      let val = strip_yaml_scalar(rest);
      if is_known_k8s_kind(val) {
        has_known_kind = true;
      }
    } else if line == "metadata:"
      || line.starts_with("metadata:")
      || line == "items:"
      || line.starts_with("items:")
    {
      has_metadata_or_items = true;
    }
  }
  has_api_version && has_known_kind && has_metadata_or_items
}

fn is_k8s_json_object(val: &Value) -> bool {
  let Some(obj) = val.as_object() else {
    return false;
  };
  let has_api = obj
    .get("apiVersion")
    .and_then(Value::as_str)
    .is_some_and(|s| !s.trim().is_empty());
  let has_kind = obj
    .get("kind")
    .and_then(Value::as_str)
    .is_some_and(is_known_k8s_kind);
  let has_meta = obj.contains_key("metadata") || obj.contains_key("items");
  has_api && has_kind && has_meta
}

fn is_known_k8s_kind(kind: &str) -> bool {
  K8S_KNOWN_KINDS.contains(&kind)
    || (kind.ends_with("List") && kind.len() > 4 && kind.as_bytes()[0].is_ascii_uppercase())
}

fn strip_yaml_scalar(raw: &str) -> &str {
  let no_comment = raw.split(" #").next().unwrap_or(raw).trim();
  no_comment.trim_matches(|c| c == '"' || c == '\'')
}

// ============================================================================
// Normalized Kubernetes Model
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum K8sKind {
  Ingress,
  Service,
  Deployment,
  StatefulSet,
  DaemonSet,
  CronJob,
  ConfigMap,
  Pvc,
}

impl K8sKind {
  fn parse(raw: &str) -> Option<Self> {
    match raw {
      "Ingress" => Some(Self::Ingress),
      "Service" => Some(Self::Service),
      "Deployment" => Some(Self::Deployment),
      "StatefulSet" => Some(Self::StatefulSet),
      "DaemonSet" => Some(Self::DaemonSet),
      "CronJob" | "Job" => Some(Self::CronJob),
      "ConfigMap" => Some(Self::ConfigMap),
      "PersistentVolumeClaim" | "PVC" => Some(Self::Pvc),
      _ => None,
    }
  }

  const fn short_prefix(self) -> &'static str {
    match self {
      Self::Ingress => "ing",
      Self::Service => "svc",
      Self::Deployment => "deploy",
      Self::StatefulSet => "sts",
      Self::DaemonSet => "ds",
      Self::CronJob => "cron",
      Self::ConfigMap => "cm",
      Self::Pvc => "pvc",
    }
  }

  const fn display_kind(self) -> &'static str {
    match self {
      Self::Ingress => "Ingress",
      Self::Service => "Service",
      Self::Deployment => "Deployment",
      Self::StatefulSet => "StatefulSet",
      Self::DaemonSet => "DaemonSet",
      Self::CronJob => "CronJob",
      Self::ConfigMap => "ConfigMap",
      Self::Pvc => "PVC",
    }
  }

  /// Vertical row tier within a namespace swimlane (`0 = Ingress`, `1 = Service`,
  /// `2 = Workload`, `3 = Config & Storage`) so edges flow strictly downward.
  const fn row_tier(self) -> u8 {
    match self {
      Self::Ingress => 0,
      Self::Service => 1,
      Self::Deployment | Self::StatefulSet | Self::DaemonSet | Self::CronJob => 2,
      Self::ConfigMap | Self::Pvc => 3,
    }
  }

  const fn is_workload(self) -> bool {
    matches!(
      self,
      Self::Deployment | Self::StatefulSet | Self::DaemonSet | Self::CronJob
    )
  }
}

fn is_silent_helper_kind(kind: &str) -> bool {
  matches!(
    kind,
    "Namespace"
      | "ServiceAccount"
      | "Role"
      | "RoleBinding"
      | "ClusterRole"
      | "ClusterRoleBinding"
      | "HorizontalPodAutoscaler"
      | "PodDisruptionBudget"
      | "NetworkPolicy"
      | "LimitRange"
      | "ResourceQuota"
      | "Secret"
      | "IngressClass"
      | "StorageClass"
  )
}

#[derive(Debug, Clone)]
struct K8sServicePort {
  name: Option<String>,
  port: i64,
  target_port: Option<String>,
  protocol: String,
}

impl K8sServicePort {
  fn short_label(&self) -> String {
    match self.target_port.as_deref() {
      Some(tp) if tp != self.port.to_string() => format!(":{}->{tp}", self.port),
      _ => format!(":{}", self.port),
    }
  }

  fn contract_signature(&self) -> String {
    let tp = self
      .target_port
      .clone()
      .unwrap_or_else(|| self.port.to_string());
    format!("{}->{}/{}", self.port, tp, self.protocol)
  }
}

#[derive(Debug, Clone)]
struct K8sIngressBackend {
  service_name: String,
  path: Option<String>,
  port: Option<String>,
}

#[derive(Debug, Clone)]
struct K8sResource {
  id: String,
  kind: K8sKind,
  name: String,
  namespace: String,
  // Ingress fields
  ingress_class: Option<String>,
  ingress_hosts: Vec<String>,
  ingress_backends: Vec<K8sIngressBackend>,
  // Service fields
  service_type: Option<String>,
  service_selector: BTreeMap<String, String>,
  service_ports: Vec<K8sServicePort>,
  // Workload fields
  replicas: Option<u64>,
  schedule: Option<String>,
  pod_labels: BTreeMap<String, String>,
  primary_image: Option<String>,
  configmap_refs: Vec<String>,
  pvc_refs: Vec<String>,
  env_values: Vec<String>,
  // ConfigMap / PVC fields
  data_key_count: usize,
  storage_request: Option<String>,
  // Visual classification
  arch_shape: ArchShape,
  c4_kind: C4ElementKind,
  icon: &'static str,
  tone: Tone,
}

#[derive(Debug, Clone)]
struct K8sEdge {
  from_id: String,
  to_id: String,
  label: Option<String>,
  kind: EdgeKind,
}

#[derive(Debug, Clone)]
struct ParsedK8sSpec {
  resources: Vec<K8sResource>,
  edges: Vec<K8sEdge>,
  namespaces: Vec<String>,
}

// ============================================================================
// Multi-Document YAML & JSON Manifest Parsing
// ============================================================================

/// Splits a multi-document YAML stream on top-level `---` / `...` markers while
/// preserving 1-based start line numbers and skipping markers inside block scalars.
fn split_yaml_documents(input: &str) -> Vec<(usize, String)> {
  let mut docs = Vec::new();
  let mut cur = String::new();
  let mut cur_start_line = 1usize;
  let mut block_scalar_indent: Option<usize> = None;

  for (idx, raw_line) in input.lines().enumerate() {
    let line_no = idx + 1;
    let trimmed_end = raw_line.trim_end();
    let indent = raw_line.len() - raw_line.trim_start_matches(' ').len();

    if let Some(min_indent) = block_scalar_indent {
      if trimmed_end.trim().is_empty() || indent > min_indent {
        if cur.is_empty() {
          cur_start_line = line_no;
        }
        cur.push_str(raw_line);
        cur.push('\n');
        continue;
      }
      block_scalar_indent = None;
    }

    let is_sep = (trimmed_end == "---"
      || trimmed_end.starts_with("--- ")
      || trimmed_end == "..."
      || trimmed_end.starts_with("... "))
      && indent == 0;
    if is_sep {
      if !cur.trim().is_empty() {
        docs.push((cur_start_line, std::mem::take(&mut cur)));
      } else {
        cur.clear();
      }
      cur_start_line = line_no + 1;
      continue;
    }

    if cur.is_empty() && !trimmed_end.trim().is_empty() {
      cur_start_line = line_no;
    }
    cur.push_str(raw_line);
    cur.push('\n');

    // Detect literal (`|`) or folded (`>`) block scalar header on a mapping/sequence line.
    let no_comment = trimmed_end
      .split(" #")
      .next()
      .unwrap_or(trimmed_end)
      .trim_end();
    if let Some(last_tok) = no_comment.split_whitespace().last() {
      let is_block = (last_tok.starts_with('|') || last_tok.starts_with('>'))
        && last_tok
          .chars()
          .skip(1)
          .all(|c| matches!(c, '+' | '-' | '1'..='9'));
      if is_block && (no_comment.contains(':') || no_comment.trim_start().starts_with('-')) {
        block_scalar_indent = Some(indent);
      }
    }
  }

  if !cur.trim().is_empty() {
    docs.push((cur_start_line, cur));
  }
  docs
}

fn parse_raw_k8s_objects(input: &str) -> Result<Vec<(usize, Value)>, ImportError> {
  if input.starts_with('{') || input.starts_with('[') {
    let val: Value = serde_json::from_str(input).map_err(|err| ImportError::ParseError {
      line: err.line().max(1),
      message: format!("invalid Kubernetes JSON manifest: {err}"),
    })?;
    let mut out = Vec::new();
    flatten_k8s_value(1, val, &mut out);
    return Ok(out);
  }

  let chunks = split_yaml_documents(input);
  let mut out = Vec::new();
  for (start_line, doc_str) in chunks {
    // Skip comment-only chunks.
    if doc_str.lines().all(|l| {
      let t = l.trim();
      t.is_empty() || t.starts_with('#')
    }) {
      continue;
    }
    let val: Value = serde_saphyr::from_str(&doc_str).map_err(|err| ImportError::ParseError {
      line: start_line,
      message: format!("invalid Kubernetes YAML document: {err}"),
    })?;
    flatten_k8s_value(start_line, val, &mut out);
  }
  Ok(out)
}

fn flatten_k8s_value(line: usize, val: Value, out: &mut Vec<(usize, Value)>) {
  match val {
    Value::Null => {}
    Value::Array(items) => {
      for item in items {
        flatten_k8s_value(line, item, out);
      }
    }
    Value::Object(ref map) => {
      let is_list = map
        .get("kind")
        .and_then(Value::as_str)
        .is_some_and(|k| k == "List" || k.ends_with("List"));
      if is_list && let Some(items) = map.get("items").and_then(Value::as_array) {
        for item in items {
          flatten_k8s_value(line, item.clone(), out);
        }
        return;
      }
      out.push((line, val));
    }
    _ => {}
  }
}

fn parse_k8s_manifest(
  input: &str,
  warnings: &mut Vec<ImportWarning>,
) -> Result<ParsedK8sSpec, ImportError> {
  let raw_objects = parse_raw_k8s_objects(input)?;
  if raw_objects.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "Kubernetes manifest contains no YAML/JSON documents".to_owned(),
    });
  }

  let mut used_ids: BTreeSet<String> = BTreeSet::new();
  let mut id_seq = 0usize;
  let mut resources: Vec<K8sResource> = Vec::new();
  let mut seen_namespaces: Vec<String> = Vec::new();
  let mut saw_any_k8s_object = false;

  for (line, val) in raw_objects {
    let Some(obj) = val.as_object() else {
      continue;
    };
    let Some(raw_kind) = obj
      .get("kind")
      .and_then(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty())
    else {
      return Err(ImportError::ParseError {
        line,
        message: "Kubernetes manifest object is missing required `kind` field".to_owned(),
      });
    };
    saw_any_k8s_object = true;

    if is_silent_helper_kind(raw_kind) {
      continue;
    }

    let Some(kind) = K8sKind::parse(raw_kind) else {
      warnings.push(ImportWarning::new(
        line,
        "K8S_UNSUPPORTED_KIND",
        format!("skipped unsupported Kubernetes kind '{raw_kind}'"),
      ));
      continue;
    };

    let meta = obj.get("metadata").and_then(Value::as_object);
    let Some(name) = meta
      .and_then(|m| m.get("name"))
      .and_then(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToOwned::to_owned)
    else {
      warnings.push(ImportWarning::new(
        line,
        "K8S_MISSING_NAME",
        format!("skipped {raw_kind} missing `metadata.name`"),
      ));
      continue;
    };

    let namespace = meta
      .and_then(|m| m.get("namespace"))
      .and_then(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .unwrap_or("default")
      .to_owned();

    if !seen_namespaces.contains(&namespace) {
      seen_namespaces.push(namespace.clone());
    }

    let id = make_resource_id(&namespace, kind, &name, &mut used_ids, &mut id_seq);
    let spec_obj = obj.get("spec").and_then(Value::as_object);
    let meta_labels = meta
      .and_then(|m| m.get("labels"))
      .map(extract_string_map)
      .unwrap_or_default();
    let meta_annotations = meta
      .and_then(|m| m.get("annotations"))
      .map(extract_string_map)
      .unwrap_or_default();

    let mut res = K8sResource {
      id,
      kind,
      name: name.clone(),
      namespace,
      ingress_class: None,
      ingress_hosts: Vec::new(),
      ingress_backends: Vec::new(),
      service_type: None,
      service_selector: BTreeMap::new(),
      service_ports: Vec::new(),
      replicas: None,
      schedule: None,
      pod_labels: BTreeMap::new(),
      primary_image: None,
      configmap_refs: Vec::new(),
      pvc_refs: Vec::new(),
      env_values: Vec::new(),
      data_key_count: 0,
      storage_request: None,
      arch_shape: ArchShape::Card,
      c4_kind: C4ElementKind::Container,
      icon: "kubernetes",
      tone: Tone::Teal,
    };

    match kind {
      K8sKind::Ingress => {
        res.ingress_class = spec_obj
          .and_then(|s| s.get("ingressClassName"))
          .and_then(Value::as_str)
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .map(ToOwned::to_owned)
          .or_else(|| meta_annotations.get("kubernetes.io/ingress.class").cloned());
        if let Some(spec) = spec_obj {
          extract_ingress_details(spec, &mut res.ingress_hosts, &mut res.ingress_backends);
        }
        let class_hay = format!(
          "{} {}",
          res.ingress_class.as_deref().unwrap_or(""),
          res.name
        )
        .to_ascii_lowercase();
        let icon = if class_hay.contains("nginx") {
          "nginx"
        } else if class_hay.contains("cloudflare") {
          "cloudflare"
        } else if class_hay.contains("envoy")
          || class_hay.contains("istio")
          || class_hay.contains("traefik")
          || class_hay.contains("kong")
        {
          "envoy"
        } else {
          "kubernetes"
        };
        res.arch_shape = ArchShape::Gateway;
        res.c4_kind = C4ElementKind::Container;
        res.icon = icon;
        res.tone = Tone::Blue;
      }
      K8sKind::Service => {
        res.service_type = spec_obj
          .and_then(|s| s.get("type"))
          .and_then(Value::as_str)
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .map(ToOwned::to_owned)
          .or_else(|| Some("ClusterIP".to_owned()));
        if let Some(spec) = spec_obj {
          if let Some(sel) = spec.get("selector") {
            res.service_selector = extract_string_map(sel);
          }
          if let Some(ports) = spec.get("ports").and_then(Value::as_array) {
            res.service_ports = extract_service_ports(ports);
          }
        }
        let is_external_svc = matches!(
          res.service_type.as_deref(),
          Some("LoadBalancer" | "NodePort" | "ExternalName")
        );
        res.arch_shape = if is_external_svc {
          ArchShape::Gateway
        } else {
          ArchShape::Card
        };
        res.c4_kind = C4ElementKind::Container;
        res.icon = "kubernetes";
        res.tone = Tone::Blue;
      }
      K8sKind::Deployment | K8sKind::StatefulSet | K8sKind::DaemonSet | K8sKind::CronJob => {
        if let Some(spec) = spec_obj {
          res.replicas = spec.get("replicas").and_then(Value::as_u64);
          res.schedule = spec
            .get("schedule")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
          let pod_template = if kind == K8sKind::CronJob {
            spec
              .get("jobTemplate")
              .and_then(|jt| jt.get("spec"))
              .and_then(|js| js.get("template"))
          } else {
            spec.get("template")
          };
          if let Some(tpl) = pod_template.and_then(Value::as_object) {
            let tpl_labels = tpl
              .get("metadata")
              .and_then(|m| m.get("labels"))
              .map(extract_string_map)
              .unwrap_or_default();
            res.pod_labels = if tpl_labels.is_empty() {
              meta_labels
            } else {
              tpl_labels
            };
            if let Some(pod_spec) = tpl.get("spec").and_then(Value::as_object) {
              extract_pod_spec_details(
                pod_spec,
                &mut res.primary_image,
                &mut res.configmap_refs,
                &mut res.pvc_refs,
                &mut res.env_values,
              );
            }
          } else {
            res.pod_labels = meta_labels;
          }
        } else {
          res.pod_labels = meta_labels;
        }
        let profile = classify_service(&res.name, res.primary_image.as_deref(), None);
        res.icon = if profile.icon == "docker" {
          "kubernetes"
        } else {
          profile.icon
        };
        res.arch_shape = if kind == K8sKind::StatefulSet && profile.arch_shape == ArchShape::Card {
          ArchShape::Database
        } else {
          profile.arch_shape
        };
        res.c4_kind = if kind == K8sKind::StatefulSet && profile.c4_kind == C4ElementKind::Container
        {
          C4ElementKind::Database
        } else {
          profile.c4_kind
        };
        res.tone = profile.tone;
      }
      K8sKind::ConfigMap => {
        res.data_key_count = obj
          .get("data")
          .and_then(Value::as_object)
          .map_or(0, serde_json::Map::len)
          + obj
            .get("binaryData")
            .and_then(Value::as_object)
            .map_or(0, serde_json::Map::len);
        res.arch_shape = ArchShape::Card;
        res.c4_kind = C4ElementKind::Component;
        res.icon = "kubernetes";
        res.tone = Tone::Slate;
      }
      K8sKind::Pvc => {
        res.storage_request = spec_obj
          .and_then(|s| s.get("resources"))
          .and_then(|r| r.get("requests"))
          .and_then(|rq| rq.get("storage"))
          .and_then(Value::as_str)
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .map(ToOwned::to_owned);
        res.arch_shape = ArchShape::Database;
        res.c4_kind = C4ElementKind::Database;
        res.icon = "kubernetes";
        res.tone = Tone::Amber;
      }
    }

    resources.push(res);
  }

  if !saw_any_k8s_object || resources.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "Kubernetes manifest contains no supported topology resources (Ingress, Service, Deployment, StatefulSet, DaemonSet, CronJob, ConfigMap, PersistentVolumeClaim)".to_owned(),
    });
  }

  let edges = infer_k8s_edges(&resources);

  // Order namespaces top-to-bottom by dominant architectural role (Ingress/Edge -> App -> Data)
  // while preserving declaration order on ties.
  let mut ns_rank: HashMap<&str, (u8, usize)> = HashMap::new();
  for (order_idx, ns) in seen_namespaces.iter().enumerate() {
    let mut has_ingress = false;
    let mut has_app_deploy = false;
    let mut has_stateful_or_pvc = false;
    for r in resources.iter().filter(|r| &r.namespace == ns) {
      match r.kind {
        K8sKind::Ingress => has_ingress = true,
        K8sKind::Deployment | K8sKind::DaemonSet | K8sKind::CronJob => has_app_deploy = true,
        K8sKind::StatefulSet | K8sKind::Pvc => has_stateful_or_pvc = true,
        K8sKind::Service | K8sKind::ConfigMap => {}
      }
    }
    let tier_score = if has_ingress {
      0
    } else if has_app_deploy && !has_stateful_or_pvc {
      1
    } else if has_stateful_or_pvc {
      2
    } else {
      1
    };
    ns_rank.insert(ns.as_str(), (tier_score, order_idx));
  }
  let mut namespaces = seen_namespaces.clone();
  namespaces.sort_by(|a, b| {
    let ra = ns_rank.get(a.as_str()).copied().unwrap_or((1, usize::MAX));
    let rb = ns_rank.get(b.as_str()).copied().unwrap_or((1, usize::MAX));
    ra.cmp(&rb)
  });

  Ok(ParsedK8sSpec {
    resources,
    edges,
    namespaces,
  })
}

fn make_resource_id(
  namespace: &str,
  kind: K8sKind,
  name: &str,
  used: &mut BTreeSet<String>,
  seq: &mut usize,
) -> String {
  let clean_name = sanitize_id(name, "res", seq)
    .replace('-', "_")
    .to_ascii_lowercase();
  let base = if namespace == "default" {
    format!("{}_{clean_name}", kind.short_prefix())
  } else {
    let clean_ns = sanitize_id(namespace, "ns", seq)
      .replace('-', "_")
      .to_ascii_lowercase();
    format!("{clean_ns}_{}_{clean_name}", kind.short_prefix())
  };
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

fn extract_string_map(val: &Value) -> BTreeMap<String, String> {
  let Some(obj) = val.as_object() else {
    return BTreeMap::new();
  };
  let mut out = BTreeMap::new();
  for (k, v) in obj {
    if let Some(s) = v.as_str() {
      out.insert(k.clone(), s.to_owned());
    } else if let Some(n) = v.as_i64() {
      out.insert(k.clone(), n.to_string());
    } else if let Some(b) = v.as_bool() {
      out.insert(k.clone(), b.to_string());
    }
  }
  out
}

fn extract_ingress_details(
  spec: &serde_json::Map<String, Value>,
  hosts: &mut Vec<String>,
  backends: &mut Vec<K8sIngressBackend>,
) {
  let mut push_backend = |svc: &str, path: Option<String>, port: Option<String>| {
    let trimmed = svc.trim();
    if trimmed.is_empty() {
      return;
    }
    backends.push(K8sIngressBackend {
      service_name: trimmed.to_owned(),
      path,
      port,
    });
  };

  if let Some(def) = spec.get("defaultBackend").and_then(Value::as_object)
    && let Some((svc, port)) = extract_backend_service(def)
  {
    push_backend(&svc, Some("/".to_owned()), port);
  }

  if let Some(rules) = spec.get("rules").and_then(Value::as_array) {
    for rule in rules {
      let Some(rule_obj) = rule.as_object() else {
        continue;
      };
      if let Some(host) = rule_obj
        .get("host")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !hosts.iter().any(|h| h == host)
      {
        hosts.push(host.to_owned());
      }
      if let Some(paths) = rule_obj
        .get("http")
        .and_then(|h| h.get("paths"))
        .and_then(Value::as_array)
      {
        for path_item in paths {
          let Some(pobj) = path_item.as_object() else {
            continue;
          };
          let path_str = pobj
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
          if let Some(backend) = pobj.get("backend").and_then(Value::as_object)
            && let Some((svc, port)) = extract_backend_service(backend)
          {
            push_backend(&svc, path_str, port);
          }
        }
      }
    }
  }
}

fn extract_backend_service(
  backend: &serde_json::Map<String, Value>,
) -> Option<(String, Option<String>)> {
  // networking.k8s.io/v1: backend.service.{name, port.{number|name}}
  if let Some(svc_obj) = backend.get("service").and_then(Value::as_object)
    && let Some(name) = svc_obj.get("name").and_then(Value::as_str)
  {
    let port = svc_obj
      .get("port")
      .and_then(Value::as_object)
      .and_then(|p| {
        p.get("number")
          .and_then(Value::as_i64)
          .map(|n| n.to_string())
          .or_else(|| p.get("name").and_then(Value::as_str).map(ToOwned::to_owned))
      });
    return Some((name.to_owned(), port));
  }
  // extensions/v1beta1 fallback: backend.{serviceName, servicePort}
  if let Some(name) = backend.get("serviceName").and_then(Value::as_str) {
    let port = backend.get("servicePort").and_then(scalar_to_string);
    return Some((name.to_owned(), port));
  }
  None
}

fn scalar_to_string(val: &Value) -> Option<String> {
  if let Some(s) = val.as_str() {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_owned())
  } else if let Some(n) = val.as_i64() {
    Some(n.to_string())
  } else {
    val.as_u64().map(|n| n.to_string())
  }
}

fn extract_service_ports(ports: &[Value]) -> Vec<K8sServicePort> {
  let mut out = Vec::new();
  for item in ports {
    let Some(obj) = item.as_object() else {
      continue;
    };
    let Some(port) = obj.get("port").and_then(Value::as_i64) else {
      continue;
    };
    let name = obj
      .get("name")
      .and_then(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToOwned::to_owned);
    let target_port = obj.get("targetPort").and_then(scalar_to_string);
    let protocol = obj
      .get("protocol")
      .and_then(Value::as_str)
      .map(|s| s.trim().to_ascii_uppercase())
      .filter(|s| !s.is_empty())
      .unwrap_or_else(|| "TCP".to_owned());
    out.push(K8sServicePort {
      name,
      port,
      target_port,
      protocol,
    });
  }
  out
}

fn extract_pod_spec_details(
  pod_spec: &serde_json::Map<String, Value>,
  primary_image: &mut Option<String>,
  configmap_refs: &mut Vec<String>,
  pvc_refs: &mut Vec<String>,
  env_values: &mut Vec<String>,
) {
  let push_unique = |target: &mut Vec<String>, val: &str| {
    let t = val.trim();
    if !t.is_empty() && !target.iter().any(|existing| existing == t) {
      target.push(t.to_owned());
    }
  };

  if let Some(containers) = pod_spec.get("containers").and_then(Value::as_array) {
    for c in containers {
      let Some(cobj) = c.as_object() else {
        continue;
      };
      if primary_image.is_none()
        && let Some(img) = cobj
          .get("image")
          .and_then(Value::as_str)
          .map(str::trim)
          .filter(|s| !s.is_empty())
      {
        *primary_image = Some(img.to_owned());
      }
      if let Some(env_from) = cobj.get("envFrom").and_then(Value::as_array) {
        for ef in env_from {
          if let Some(cm) = ef
            .get("configMapRef")
            .and_then(|r| r.get("name"))
            .and_then(Value::as_str)
          {
            push_unique(configmap_refs, cm);
          }
        }
      }
      if let Some(envs) = cobj.get("env").and_then(Value::as_array) {
        for ev in envs {
          if let Some(v) = ev.get("value").and_then(Value::as_str) {
            env_values.push(v.to_owned());
          }
          if let Some(cm) = ev
            .get("valueFrom")
            .and_then(|vf| vf.get("configMapKeyRef"))
            .and_then(|r| r.get("name"))
            .and_then(Value::as_str)
          {
            push_unique(configmap_refs, cm);
          }
        }
      }
    }
  }

  if let Some(volumes) = pod_spec.get("volumes").and_then(Value::as_array) {
    for vol in volumes {
      let Some(vobj) = vol.as_object() else {
        continue;
      };
      if let Some(cm) = vobj
        .get("configMap")
        .and_then(|c| c.get("name"))
        .and_then(Value::as_str)
      {
        push_unique(configmap_refs, cm);
      }
      if let Some(pvc) = vobj
        .get("persistentVolumeClaim")
        .and_then(|p| p.get("claimName"))
        .and_then(Value::as_str)
      {
        push_unique(pvc_refs, pvc);
      }
    }
  }
}

// ============================================================================
// Deterministic Edge Inference
// ============================================================================

fn infer_k8s_edges(resources: &[K8sResource]) -> Vec<K8sEdge> {
  // Lookup tables keyed by `(namespace, name)` -> resource ID.
  let mut svc_by_ns_name: HashMap<(&str, &str), &K8sResource> = HashMap::new();
  let mut cm_by_ns_name: HashMap<(&str, &str), &K8sResource> = HashMap::new();
  let mut pvc_by_ns_name: HashMap<(&str, &str), &K8sResource> = HashMap::new();

  for r in resources {
    match r.kind {
      K8sKind::Service => {
        svc_by_ns_name.insert((r.namespace.as_str(), r.name.as_str()), r);
      }
      K8sKind::ConfigMap => {
        cm_by_ns_name.insert((r.namespace.as_str(), r.name.as_str()), r);
      }
      K8sKind::Pvc => {
        pvc_by_ns_name.insert((r.namespace.as_str(), r.name.as_str()), r);
      }
      _ => {}
    }
  }

  let mut edges: Vec<K8sEdge> = Vec::new();
  let mut seen_pairs: BTreeSet<(String, String)> = BTreeSet::new();
  let mut push_edge = |from_id: &str, to_id: &str, label: Option<String>, kind: EdgeKind| {
    if from_id == to_id {
      return;
    }
    if seen_pairs.insert((from_id.to_owned(), to_id.to_owned())) {
      edges.push(K8sEdge {
        from_id: from_id.to_owned(),
        to_id: to_id.to_owned(),
        label,
        kind,
      });
    }
  };

  // Track which workloads each Service selects so env DNS inference never creates reverse cycles.
  let mut svc_backends: BTreeSet<(String, String)> = BTreeSet::new();

  // 1. Ingress -> Service (same namespace).
  for res in resources.iter().filter(|r| r.kind == K8sKind::Ingress) {
    let mut grouped: BTreeMap<&str, Vec<&K8sIngressBackend>> = BTreeMap::new();
    for b in &res.ingress_backends {
      grouped.entry(b.service_name.as_str()).or_default().push(b);
    }
    for (svc_name, items) in grouped {
      let Some(target) = svc_by_ns_name.get(&(res.namespace.as_str(), svc_name)) else {
        continue;
      };
      let first = items[0];
      let label = match (first.path.as_deref(), first.port.as_deref()) {
        (Some(p), Some(port)) if p != "/" => Some(format!("{p} :{port}")),
        (Some(p), _) if p != "/" => Some(p.to_owned()),
        (_, Some(port)) => Some(format!(":{port}")),
        _ => Some("HTTP".to_owned()),
      };
      push_edge(&res.id, &target.id, label, EdgeKind::Main);
    }
  }

  // 2. Service -> Workload via exact `spec.selector` ⊆ `pod_labels` (same namespace).
  for svc in resources.iter().filter(|r| r.kind == K8sKind::Service) {
    if svc.service_selector.is_empty() {
      continue;
    }
    let port_lbl = svc.service_ports.first().map(K8sServicePort::short_label);
    for wl in resources
      .iter()
      .filter(|r| r.kind.is_workload() && r.namespace == svc.namespace)
    {
      if !wl.pod_labels.is_empty()
        && svc
          .service_selector
          .iter()
          .all(|(k, v)| wl.pod_labels.get(k) == Some(v))
      {
        svc_backends.insert((svc.id.clone(), wl.id.clone()));
        push_edge(&svc.id, &wl.id, port_lbl.clone(), EdgeKind::Main);
      }
    }
  }

  // 3. Workload -> ConfigMap, Workload -> PVC, and Workload -> Service (env DNS references).
  for wl in resources.iter().filter(|r| r.kind.is_workload()) {
    for cm_name in &wl.configmap_refs {
      if let Some(cm) = cm_by_ns_name.get(&(wl.namespace.as_str(), cm_name.as_str())) {
        push_edge(&wl.id, &cm.id, Some("config".to_owned()), EdgeKind::Dashed);
      }
    }
    for pvc_name in &wl.pvc_refs {
      if let Some(pvc) = pvc_by_ns_name.get(&(wl.namespace.as_str(), pvc_name.as_str())) {
        push_edge(&wl.id, &pvc.id, Some("pvc".to_owned()), EdgeKind::Dashed);
      }
    }
    for env_val in &wl.env_values {
      for target_svc in match_env_service_targets(env_val, &wl.namespace, resources) {
        if svc_backends.contains(&(target_svc.id.clone(), wl.id.clone())) {
          continue;
        }
        let port_lbl = target_svc
          .service_ports
          .first()
          .map(|p| format!(":{}", p.port));
        push_edge(&wl.id, &target_svc.id, port_lbl, EdgeKind::Normal);
      }
    }
  }

  edges
}

fn match_env_service_targets<'a>(
  env_val: &str,
  workload_ns: &str,
  resources: &'a [K8sResource],
) -> Vec<&'a K8sResource> {
  let mut matched = Vec::new();
  let mut seen: BTreeSet<&str> = BTreeSet::new();

  // Extract clean host-like tokens from URLs or comma-separated host:port strings.
  for chunk in env_val.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '"' | '\'')) {
    let after_scheme = chunk.split("://").last().unwrap_or(chunk);
    let after_auth = after_scheme.rsplit('@').next().unwrap_or(after_scheme);
    let authority = after_auth.split('/').next().unwrap_or(after_auth);
    let host = authority.split(':').next().unwrap_or(authority).trim();
    if host.is_empty() {
      continue;
    }

    for svc in resources.iter().filter(|r| r.kind == K8sKind::Service) {
      let fqdn_prefix = format!("{}.{}.svc", svc.name, svc.namespace);
      let short_ns = format!("{}.{}", svc.name, svc.namespace);
      let is_match = host == fqdn_prefix
        || host.starts_with(&format!("{fqdn_prefix}."))
        || host == short_ns
        || (svc.namespace == workload_ns && host == svc.name);
      if is_match && seen.insert(svc.id.as_str()) {
        matched.push(svc);
      }
    }
  }

  matched
}

// ============================================================================
// Formatting Helpers
// ============================================================================

fn short_image(image: &str) -> String {
  let no_digest = image.split('@').next().unwrap_or(image);
  let parts: Vec<&str> = no_digest.split('/').collect();
  let compact = if parts.len() >= 2 {
    format!("{}/{}", parts[parts.len() - 2], parts[parts.len() - 1])
  } else {
    no_digest.to_owned()
  };
  truncate_ellipsis(&compact, 28)
}

fn truncate_ellipsis(s: &str, max_chars: usize) -> String {
  let count = s.chars().count();
  if count <= max_chars {
    return s.to_owned();
  }
  let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
  format!("{head}…")
}

fn format_resource_subtitle(res: &K8sResource) -> Option<String> {
  match res.kind {
    K8sKind::Ingress => {
      let mut parts = Vec::new();
      if let Some(cls) = &res.ingress_class {
        parts.push(cls.clone());
      } else {
        parts.push("Ingress".to_owned());
      }
      if let Some(host) = res.ingress_hosts.first() {
        parts.push(truncate_ellipsis(host, 20));
      }
      Some(parts.join(" · "))
    }
    K8sKind::Service => {
      let mut parts = vec![
        res
          .service_type
          .clone()
          .unwrap_or_else(|| "ClusterIP".to_owned()),
      ];
      if let Some(p) = res.service_ports.first() {
        parts.push(p.short_label());
      }
      if res.service_ports.len() > 1 {
        parts.push(format!("+{}", res.service_ports.len() - 1));
      }
      Some(parts.join(" · "))
    }
    K8sKind::Deployment | K8sKind::StatefulSet | K8sKind::DaemonSet => {
      let mut parts = Vec::new();
      let kind_tag = match res.kind {
        K8sKind::Deployment => match res.replicas {
          Some(r) => format!("Deploy ×{r}"),
          None => "Deploy".to_owned(),
        },
        K8sKind::StatefulSet => match res.replicas {
          Some(r) => format!("StatefulSet ×{r}"),
          None => "StatefulSet".to_owned(),
        },
        K8sKind::DaemonSet => "DaemonSet".to_owned(),
        _ => res.kind.display_kind().to_owned(),
      };
      parts.push(kind_tag);
      if let Some(img) = &res.primary_image {
        parts.push(short_image(img));
      }
      Some(truncate_ellipsis(&parts.join(" · "), 32))
    }
    K8sKind::CronJob => {
      let mut parts = vec!["CronJob".to_owned()];
      if let Some(sched) = &res.schedule {
        parts.push(sched.clone());
      } else if let Some(img) = &res.primary_image {
        parts.push(short_image(img));
      }
      Some(truncate_ellipsis(&parts.join(" · "), 32))
    }
    K8sKind::ConfigMap => {
      if res.data_key_count > 0 {
        let word = if res.data_key_count == 1 {
          "key"
        } else {
          "keys"
        };
        Some(format!("ConfigMap · {} {word}", res.data_key_count))
      } else {
        Some("ConfigMap".to_owned())
      }
    }
    K8sKind::Pvc => match &res.storage_request {
      Some(sz) => Some(format!("PVC · {sz}")),
      None => Some("PersistentVolumeClaim".to_owned()),
    },
  }
}

fn namespace_layer_tone(ns: &str, idx: usize, resources: &[&K8sResource]) -> Tone {
  let lower = ns.to_ascii_lowercase();
  if lower.contains("ingress") || lower.contains("edge") || lower.contains("gateway") {
    return Tone::Blue;
  }
  if lower.contains("data") || lower.contains("db") || lower.contains("storage") {
    return Tone::Purple;
  }
  if lower.contains("obs") || lower.contains("monitor") || lower.contains("kube") {
    return Tone::Slate;
  }
  if resources.iter().any(|r| r.kind == K8sKind::Ingress) {
    return Tone::Blue;
  }
  if resources
    .iter()
    .any(|r| matches!(r.kind, K8sKind::StatefulSet | K8sKind::Pvc))
    && !resources.iter().any(|r| r.kind == K8sKind::Ingress)
  {
    return Tone::Purple;
  }
  const CYCLE: [Tone; 4] = [Tone::Teal, Tone::Blue, Tone::Purple, Tone::Amber];
  CYCLE[idx % CYCLE.len()]
}

// ============================================================================
// Arch Diagram Builder (`--to arch`, default)
// ============================================================================

fn build_arch_document(spec: &ParsedK8sSpec, options: &ImportOptions) -> Document {
  let slug = derive_import_slug(options, "k8s-architecture");
  let title = options
    .title
    .clone()
    .filter(|t| !t.trim().is_empty())
    .unwrap_or_else(|| "Kubernetes Cluster Architecture".to_owned());
  let subtitle = format!(
    "{} resources · {} namespace{} · {} inferred links",
    spec.resources.len(),
    spec.namespaces.len(),
    if spec.namespaces.len() == 1 { "" } else { "s" },
    spec.edges.len()
  );

  let mut layers = Vec::new();
  let multi_ns = spec.namespaces.len() > 1;

  if multi_ns {
    // Multi-namespace manifests: one swimlane layer per namespace, with role-tiered rows inside.
    let mut seq = 0usize;
    for (ns_idx, ns) in spec.namespaces.iter().enumerate() {
      let members: Vec<&K8sResource> = spec
        .resources
        .iter()
        .filter(|r| &r.namespace == ns)
        .collect();
      if members.is_empty() {
        continue;
      }
      let tone = namespace_layer_tone(ns, ns_idx, &members);
      let nodes = layout_members_by_role_rows(&members);
      let layer_id = format!(
        "ns_{}",
        sanitize_id(ns, "ns", &mut seq)
          .replace('-', "_")
          .to_ascii_lowercase()
      );
      layers.push(ArchLayer {
        id: layer_id,
        name: format!("Namespace: {ns}"),
        tone,
        height_weight: 1.0,
        nodes,
      });
    }
  } else {
    // Single-namespace manifests: group by architectural role tiers annotated with namespace.
    let ns_label = spec
      .namespaces
      .first()
      .map(String::as_str)
      .unwrap_or("default");
    let tier_specs: [(u8, &str, &str, Tone); 4] = [
      (0, "layer_ingress", "Edge & Ingress", Tone::Blue),
      (1, "layer_services", "Kubernetes Services", Tone::Blue),
      (2, "layer_workloads", "Workloads", Tone::Teal),
      (3, "layer_storage", "Config & Storage", Tone::Purple),
    ];
    for (tier_id, lid, base_name, tone) in tier_specs {
      let members: Vec<&K8sResource> = spec
        .resources
        .iter()
        .filter(|r| r.kind.row_tier() == tier_id)
        .collect();
      if members.is_empty() {
        continue;
      }
      let nodes = layout_flat_chunks(&members);
      let layer_name = if ns_label == "default" {
        base_name.to_owned()
      } else {
        format!("{base_name} ({ns_label})")
      };
      layers.push(ArchLayer {
        id: lid.to_owned(),
        name: layer_name,
        tone,
        height_weight: 1.0,
        nodes,
      });
    }
  }

  let mut node_layer: HashMap<&str, &str> = HashMap::new();
  for layer in &layers {
    for node in &layer.nodes {
      node_layer.insert(node.id.as_str(), layer.id.as_str());
    }
  }

  let edges: Vec<ArchEdge> = spec
    .edges
    .iter()
    .map(|e| {
      let same_layer = node_layer
        .get(e.from_id.as_str())
        .zip(node_layer.get(e.to_id.as_str()))
        .is_some_and(|(a, b)| a == b);
      // Intra-layer arch row gaps are compact (20px), so omit redundant pill labels on
      // same-layer edges where node subtitles already show ports/ConfigMap/PVC details.
      let label = if same_layer { None } else { e.label.clone() };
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
      label: "Ingress / Service selector".to_owned(),
      kind: EdgeKind::Main,
    },
    LegendItem {
      label: "Service DNS call".to_owned(),
      kind: EdgeKind::Normal,
    },
    LegendItem {
      label: "ConfigMap / PVC mount".to_owned(),
      kind: EdgeKind::Dashed,
    },
  ];

  Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(subtitle),
      domain: Some("Kubernetes".to_owned()),
      stack: "Kubernetes".to_owned(),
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

fn layout_members_by_role_rows(members: &[&K8sResource]) -> Vec<ArchNode> {
  let mut by_tier: BTreeMap<u8, Vec<&K8sResource>> = BTreeMap::new();
  for r in members {
    by_tier.entry(r.kind.row_tier()).or_default().push(*r);
  }
  let mut nodes = Vec::with_capacity(members.len());
  let mut row_cursor = 0usize;
  for (_tier, tier_members) in by_tier {
    for chunk in tier_members.chunks(MAX_NODES_PER_ROW) {
      let slots = compute_editorial_slots(chunk.len());
      let row_num = u8::try_from(row_cursor).unwrap_or(u8::MAX);
      for (idx, res) in chunk.iter().enumerate() {
        let (col, span) = slots.get(idx).copied().unwrap_or((0.0, 12.0));
        nodes.push(build_arch_node(res, row_num, col, span));
      }
      row_cursor += 1;
    }
  }
  nodes
}

fn layout_flat_chunks(members: &[&K8sResource]) -> Vec<ArchNode> {
  let mut nodes = Vec::with_capacity(members.len());
  for (chunk_idx, chunk) in members.chunks(MAX_NODES_PER_ROW).enumerate() {
    let slots = compute_editorial_slots(chunk.len());
    let row_num = u8::try_from(chunk_idx).unwrap_or(u8::MAX);
    for (idx, res) in chunk.iter().enumerate() {
      let (col, span) = slots.get(idx).copied().unwrap_or((0.0, 12.0));
      nodes.push(build_arch_node(res, row_num, col, span));
    }
  }
  nodes
}

fn build_arch_node(res: &K8sResource, row: u8, col: f32, span: f32) -> ArchNode {
  let featured = res.kind == K8sKind::Ingress;
  let dashed = matches!(res.kind, K8sKind::ConfigMap | K8sKind::Pvc);
  ArchNode {
    id: res.id.clone(),
    title: res.name.clone(),
    subtitle: format_resource_subtitle(res),
    shape: res.arch_shape,
    icon: Some(res.icon.to_owned()),
    row,
    col: Some(col),
    span: Some(span),
    featured,
    dashed,
    enclose: Vec::new(),
  }
}

// ============================================================================
// C4 Container Diagram Builder (`--to c4`)
// ============================================================================

fn build_c4_document(spec: &ParsedK8sSpec, options: &ImportOptions) -> Document {
  let slug = derive_import_slug(options, "k8s-c4");
  let title = options
    .title
    .clone()
    .filter(|t| !t.trim().is_empty())
    .unwrap_or_else(|| "Kubernetes C4 Container Topology".to_owned());
  let subtitle = format!(
    "C4 Container view · {} K8s resources across {} namespace{}",
    spec.resources.len(),
    spec.namespaces.len(),
    if spec.namespaces.len() == 1 { "" } else { "s" }
  );

  let mut seq = 0usize;
  let mut ns_boundary_id: HashMap<&str, String> = HashMap::new();
  let mut boundaries = Vec::with_capacity(spec.namespaces.len());
  for (ns_idx, ns) in spec.namespaces.iter().enumerate() {
    let members: Vec<&K8sResource> = spec
      .resources
      .iter()
      .filter(|r| &r.namespace == ns)
      .collect();
    let bid = format!(
      "b_ns_{}",
      sanitize_id(ns, "ns", &mut seq)
        .replace('-', "_")
        .to_ascii_lowercase()
    );
    let tone = namespace_layer_tone(ns, ns_idx, &members);
    ns_boundary_id.insert(ns.as_str(), bid.clone());
    boundaries.push(C4Boundary {
      id: bid,
      title: format!("Namespace: {ns}"),
      kind: C4BoundaryKind::System,
      parent: None,
      tone: Some(tone),
    });
  }

  let mut sorted_resources: Vec<(usize, &K8sResource)> =
    spec.resources.iter().enumerate().collect();
  let ns_pos: HashMap<&str, usize> = spec
    .namespaces
    .iter()
    .enumerate()
    .map(|(i, ns)| (ns.as_str(), i))
    .collect();
  sorted_resources.sort_by_key(|(orig_idx, r)| {
    (
      ns_pos
        .get(r.namespace.as_str())
        .copied()
        .unwrap_or(usize::MAX),
      r.kind.row_tier(),
      *orig_idx,
    )
  });

  let elements: Vec<C4Element> = sorted_resources
    .into_iter()
    .map(|(_, res)| {
      let boundary = ns_boundary_id.get(res.namespace.as_str()).cloned();
      let technology = match res.kind {
        K8sKind::Deployment | K8sKind::StatefulSet | K8sKind::DaemonSet | K8sKind::CronJob => res
          .primary_image
          .as_deref()
          .map(|img| format!("K8s {} · {}", res.kind.display_kind(), short_image(img)))
          .unwrap_or_else(|| format!("K8s {}", res.kind.display_kind())),
        _ => format!("K8s {}", res.kind.display_kind()),
      };
      let description = format_resource_subtitle(res);
      C4Element {
        id: res.id.clone(),
        name: res.name.clone(),
        kind: res.c4_kind,
        icon: Some(res.icon.to_owned()),
        technology: Some(truncate_ellipsis(&technology, 32)),
        description,
        boundary,
        tone: Some(res.tone),
        external: false,
      }
    })
    .collect();

  // Identify shared ConfigMaps (`>= 2` incoming workload mounts) so auxiliary config edges
  // route cleanly along the left corridor instead of cutting across primary service traffic.
  let cm_ids: BTreeSet<&str> = spec
    .resources
    .iter()
    .filter(|r| r.kind == K8sKind::ConfigMap)
    .map(|r| r.id.as_str())
    .collect();
  let mut cm_in_degree: HashMap<&str, usize> = HashMap::new();
  for e in &spec.edges {
    if cm_ids.contains(e.to_id.as_str()) {
      *cm_in_degree.entry(e.to_id.as_str()).or_insert(0) += 1;
    }
  }

  let relations: Vec<C4Relation> = spec
    .edges
    .iter()
    .map(|e| {
      let is_shared_cm = cm_in_degree.get(e.to_id.as_str()).copied().unwrap_or(0) >= 2;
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
        corridor: is_shared_cm.then_some(Corridor::Left),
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
      slug: slugify(&slug, "k8s-c4"),
      title,
      subtitle: Some(subtitle),
      domain: Some("Kubernetes".to_owned()),
      stack: "C4 / Kubernetes".to_owned(),
      caption: None,
      alt: None,
      forbidden: Vec::new(),
    },
    theme: ThemeConfig {
      preset: options.theme,
      ..ThemeConfig::default()
    },
    canvas: CanvasConfig {
      width: None,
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

#[cfg(test)]
mod tests {
  use super::*;
  use crate::diff::{augment_source_diff, diff_documents};
  use crate::ir::DiagramKind;
  use crate::render::{Engine, RenderTarget};

  #[test]
  fn imports_golden_multidoc_k8s_into_strict_zero_lint_arch_and_c4() {
    let yaml = include_str!("../../../../fixtures/k8s/cloud-ai-platform.k8s.yaml");
    assert!(looks_like_k8s_manifest(yaml));

    let mut engine = Engine::bundled();

    // 1. Arch projection (default)
    let arch_res = import_k8s(
      yaml,
      &ImportOptions {
        enhance: true,
        target_kind: ImportTargetKind::Auto,
        ..ImportOptions::default()
      },
    )
    .expect("import k8s arch");
    assert_eq!(arch_res.source_format, ImportSourceFormat::Kubernetes);
    assert_eq!(arch_res.document.kind(), DiagramKind::Arch);
    assert!(
      arch_res.warnings.is_empty(),
      "unexpected warnings: {:?}",
      arch_res.warnings
    );

    if let Diagram::Arch(arch) = &arch_res.document.diagram {
      assert_eq!(arch.layers.len(), 2, "expected 2 namespace layers");
      assert_eq!(arch.layers[0].name, "Namespace: app");
      assert_eq!(arch.layers[1].name, "Namespace: data");

      let icon_of = |id: &str| {
        arch
          .layers
          .iter()
          .flat_map(|l| l.nodes.iter())
          .find(|n| n.id == id)
          .and_then(|n| n.icon.as_deref())
      };
      assert_eq!(icon_of("app_ing_public_ingress"), Some("envoy"));
      assert_eq!(icon_of("app_svc_api_svc"), Some("kubernetes"));
      assert_eq!(icon_of("app_deploy_api_gateway"), Some("rust"));
      assert_eq!(icon_of("app_deploy_agent_runtime"), Some("agent"));
      assert_eq!(icon_of("app_ds_otel_collector"), Some("observability"));
      assert_eq!(icon_of("app_cron_nightly_eval"), Some("llm"));
      assert_eq!(icon_of("data_sts_postgres_primary"), Some("postgres"));
      assert_eq!(icon_of("data_deploy_redis_cache"), Some("redis"));
      assert_eq!(icon_of("data_sts_qdrant_vector"), Some("vector"));

      // Verify Ingress -> Service, Service -> Workload, Workload -> ConfigMap/PVC, and env DNS edges.
      let has_edge = |from: &str, to: &str| arch.edges.iter().any(|e| e.from == from && e.to == to);
      assert!(has_edge("app_ing_public_ingress", "app_svc_api_svc"));
      assert!(has_edge("app_ing_public_ingress", "app_svc_agent_svc"));
      assert!(has_edge("app_svc_api_svc", "app_deploy_api_gateway"));
      assert!(has_edge("app_svc_agent_svc", "app_deploy_agent_runtime"));
      assert!(has_edge("app_deploy_api_gateway", "app_cm_app_config"));
      assert!(has_edge("app_deploy_api_gateway", "data_svc_postgres_svc"));
      assert!(has_edge("app_deploy_api_gateway", "data_svc_redis_svc"));
      assert!(has_edge(
        "data_svc_postgres_svc",
        "data_sts_postgres_primary"
      ));
      assert!(has_edge(
        "data_sts_postgres_primary",
        "data_pvc_postgres_pvc"
      ));
    } else {
      panic!("expected Arch diagram");
    }

    let arch_rendered = engine
      .render_with_target(&arch_res.document, RenderTarget::LintOnly)
      .expect("render k8s arch");
    assert!(
      arch_rendered.report.ok && arch_rendered.report.warning_count == 0,
      "K8s arch fixture must pass --strict with 0 errors and 0 warnings, got: {:?}",
      arch_rendered.report.diagnostics
    );

    // 2. C4 projection (`--to c4`)
    let c4_res = import_k8s(
      yaml,
      &ImportOptions {
        enhance: true,
        target_kind: ImportTargetKind::C4,
        ..ImportOptions::default()
      },
    )
    .expect("import k8s c4");
    assert_eq!(c4_res.document.kind(), DiagramKind::C4);
    if let Diagram::C4(c4) = &c4_res.document.diagram {
      assert_eq!(c4.boundaries.len(), 2);
    } else {
      panic!("expected C4 diagram");
    }
    let c4_rendered = engine
      .render_with_target(&c4_res.document, RenderTarget::LintOnly)
      .expect("render k8s c4");
    assert!(
      c4_rendered.report.ok && c4_rendered.report.warning_count == 0,
      "K8s C4 fixture must pass --strict with 0 errors and 0 warnings, got: {:?}",
      c4_rendered.report.diagnostics
    );
  }

  #[test]
  fn supports_json_list_single_namespace_and_flags_service_port_changes_as_breaking() {
    let list_json = r#"{
      "apiVersion": "v1",
      "kind": "List",
      "items": [
        {
          "apiVersion": "v1",
          "kind": "Service",
          "metadata": { "name": "orders-svc" },
          "spec": {
            "type": "ClusterIP",
            "selector": { "app": "orders" },
            "ports": [{ "name": "http", "port": 80, "targetPort": 8080 }]
          }
        },
        {
          "apiVersion": "apps/v1",
          "kind": "Deployment",
          "metadata": { "name": "orders" },
          "spec": {
            "replicas": 2,
            "template": {
              "metadata": { "labels": { "app": "orders" } },
              "spec": { "containers": [{ "name": "orders", "image": "ghcr.io/acme/rust-orders:1.0" }] }
            }
          }
        }
      ]
    }"#;
    assert!(looks_like_k8s_manifest(list_json));
    let base_res = import_k8s(list_json, &ImportOptions::default()).expect("import json list");
    assert_eq!(base_res.document.kind(), DiagramKind::Arch);

    // Mutate Service port 80 -> 9090 (breaking change!).
    let mutated_port = list_json.replace(r#""port": 80"#, r#""port": 9090"#);
    let port_res = import_k8s(&mutated_port, &ImportOptions::default()).expect("import mutated");
    let mut diff_port = diff_documents(&base_res.document, &port_res.document);
    augment_source_diff(
      ImportSourceFormat::Kubernetes,
      list_json,
      &mutated_port,
      &mut diff_port,
    );
    assert!(
      diff_port.has_breaking,
      "changing K8s service port must be flagged breaking: {diff_port:?}"
    );
    assert!(
      diff_port
        .nodes
        .modified
        .iter()
        .any(|m| m.id == "svc_orders_svc"
          && m.breaking
          && m
            .changes
            .iter()
            .any(|c| c.field == "k8s.port.http" && c.breaking)),
      "expected breaking k8s.port.http delta, got: {:?}",
      diff_port.nodes.modified
    );

    // Purely additive second port must NOT be breaking.
    let additive_port = list_json.replace(
      r#"[{ "name": "http", "port": 80, "targetPort": 8080 }]"#,
      r#"[{ "name": "http", "port": 80, "targetPort": 8080 }, { "name": "metrics", "port": 9091, "targetPort": 9091 }]"#,
    );
    let add_res = import_k8s(&additive_port, &ImportOptions::default()).expect("import additive");
    let mut diff_add = diff_documents(&base_res.document, &add_res.document);
    augment_source_diff(
      ImportSourceFormat::Kubernetes,
      list_json,
      &additive_port,
      &mut diff_add,
    );
    assert!(diff_add.has_changes);
    assert!(
      !diff_add.has_breaking,
      "adding a new K8s service port without altering existing ports must not be breaking: {diff_add:?}"
    );
  }

  #[test]
  fn does_not_false_positive_on_compose_openapi_or_specdraw_ir() {
    assert!(!looks_like_k8s_manifest(
      "services:\n  web:\n    image: nginx:1.27\n"
    ));
    assert!(!looks_like_k8s_manifest(
      "openapi: 3.1.0\ninfo:\n  title: Demo\npaths: {}\n"
    ));
    assert!(!looks_like_k8s_manifest(
      "version: \"0.1\"\nmeta:\n  title: Demo\ndiagram:\n  kind: arch\n"
    ));
  }
}
