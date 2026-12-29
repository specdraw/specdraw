//! Zero-dependency deterministic Docker Compose (`docker-compose.yml` / `compose.yaml`)
//! importer producing publication-grade layered [`ArchDiagram`] (default / `--to arch`)
//! or [`C4Diagram`] (`--to c4`) with automatic built-in tech-stack vector icons.
//!
//! Reuses `serde-saphyr` + `serde_json::Value` already bundled in `specdraw-core` so
//! the importer stays fast, deterministic, and `wasm32-unknown-unknown` compatible.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;

use crate::convert::compute_editorial_slots;
use crate::ir::{
  ArchDiagram, ArchEdge, ArchLayer, ArchNode, ArchShape, C4Boundary, C4BoundaryKind, C4Diagram,
  C4Element, C4ElementKind, C4Level, C4Relation, CanvasConfig, Diagram, Document, EdgeKind,
  FlowDirection, LegendItem, Meta, Overrides, ThemeConfig, Tone, default_ir_version,
};

use super::mermaid::{sanitize_id, slugify};
use super::{
  ImportError, ImportOptions, ImportResult, ImportSourceFormat, ImportTargetKind, ImportWarning,
  derive_import_slug,
};

/// Maximum cards placed on a single 12-column row inside an `arch` swimlane.
const MAX_NODES_PER_ROW: usize = 4;

// ============================================================================
// Public Entry Point
// ============================================================================

/// Imports a Docker Compose YAML specification (`docker-compose.yml` / `compose.yaml`)
/// into a canonical [`ArchDiagram`] (default / `--to arch`) or [`C4Diagram`] (`--to c4`).
pub fn import_compose(input: &str, options: &ImportOptions) -> Result<ImportResult, ImportError> {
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
          "target kind '{}' is not supported for 'compose' input (expected 'auto', 'arch', or 'c4')",
          other.as_str()
        ),
      });
    }
  };

  let root: Value = if trimmed.starts_with('{') {
    serde_json::from_str(trimmed).map_err(|err| ImportError::ParseError {
      line: err.line().max(1),
      message: format!("invalid Compose JSON: {err}"),
    })?
  } else {
    serde_saphyr::from_str(trimmed).map_err(|err| ImportError::ParseError {
      line: 1,
      message: format!("invalid Compose YAML: {err}"),
    })?
  };

  let mut warnings = Vec::new();
  let spec = extract_compose_spec(&root, &mut warnings)?;

  let document = if as_c4 {
    build_c4_document(&spec, options)
  } else {
    build_arch_document(&spec, options)
  };

  Ok(ImportResult {
    document,
    source_format: ImportSourceFormat::Compose,
    source_kind: "docker_compose".to_owned(),
    warnings,
  })
}

// ============================================================================
// Normalized Compose Model & Tech-Stack Classification
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ServiceTier {
  Edge,
  Application,
  Middleware,
  Data,
}

impl ServiceTier {
  const fn layer_id(self) -> &'static str {
    match self {
      Self::Edge => "layer_edge",
      Self::Application => "layer_app",
      Self::Middleware => "layer_middleware",
      Self::Data => "layer_data",
    }
  }

  const fn layer_title(self) -> &'static str {
    match self {
      Self::Edge => "Edge & Ingress",
      Self::Application => "Application & AI Services",
      Self::Middleware => "Messaging, Cache & Observability",
      Self::Data => "Data & Persistence",
    }
  }

  const fn layer_tone(self) -> Tone {
    match self {
      Self::Edge => Tone::Blue,
      Self::Application => Tone::Teal,
      Self::Middleware => Tone::Amber,
      Self::Data => Tone::Purple,
    }
  }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ServiceProfile {
  tier: ServiceTier,
  pub(crate) arch_shape: ArchShape,
  pub(crate) c4_kind: C4ElementKind,
  pub(crate) icon: &'static str,
  pub(crate) tone: Tone,
}

#[derive(Debug, Clone)]
struct ComposeDep {
  target: String,
  condition: Option<String>,
}

#[derive(Debug, Clone)]
struct ParsedService {
  raw_name: String,
  id: String,
  image: Option<String>,
  build_hint: Option<String>,
  ports: Vec<String>,
  depends_on: Vec<ComposeDep>,
  networks: Vec<String>,
  named_volumes: Vec<String>,
  profile: ServiceProfile,
}

#[derive(Debug, Clone)]
struct ParsedComposeSpec {
  stack_name: Option<String>,
  services: Vec<ParsedService>,
  networks: Vec<String>,
  volumes: Vec<String>,
}

fn extract_compose_spec(
  root: &Value,
  warnings: &mut Vec<ImportWarning>,
) -> Result<ParsedComposeSpec, ImportError> {
  let Some(obj) = root.as_object() else {
    return Err(ImportError::ParseError {
      line: 1,
      message: "Docker Compose document must be a YAML/JSON mapping".to_owned(),
    });
  };

  let Some(services_val) = obj.get("services").and_then(Value::as_object) else {
    return Err(ImportError::ParseError {
      line: 1,
      message: "Docker Compose document is missing a top-level `services` mapping".to_owned(),
    });
  };

  if services_val.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "Docker Compose `services` mapping contains no services".to_owned(),
    });
  }

  let stack_name = obj
    .get("name")
    .and_then(Value::as_str)
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToOwned::to_owned);

  let top_networks: Vec<String> = obj
    .get("networks")
    .and_then(Value::as_object)
    .map(|m| m.keys().cloned().collect())
    .unwrap_or_default();

  let top_volumes: Vec<String> = obj
    .get("volumes")
    .and_then(Value::as_object)
    .map(|m| m.keys().cloned().collect())
    .unwrap_or_default();
  let top_volume_set: BTreeSet<&str> = top_volumes.iter().map(String::as_str).collect();

  // First pass: assign deterministic collision-free IDs in source key order.
  let mut used_ids: BTreeSet<String> = BTreeSet::new();
  let mut id_seq = 0usize;
  let mut name_to_id: HashMap<String, String> = HashMap::new();
  let mut ordered_raw_names: Vec<String> = Vec::with_capacity(services_val.len());
  for raw_name in services_val.keys() {
    let base = sanitize_id(raw_name, "svc", &mut id_seq);
    let id = alloc_unique_id(&base, &mut used_ids);
    name_to_id.insert(raw_name.clone(), id);
    ordered_raw_names.push(raw_name.clone());
  }

  // Second pass: parse each service's image, build, ports, depends_on, networks, volumes.
  let mut services = Vec::with_capacity(ordered_raw_names.len());
  for raw_name in ordered_raw_names {
    let Some(svc_val) = services_val.get(&raw_name) else {
      continue;
    };
    let Some(svc_obj) = svc_val.as_object() else {
      warnings.push(ImportWarning::new(
        1,
        "COMPOSE_NON_OBJECT_SERVICE",
        format!("skipped non-mapping service '{raw_name}'"),
      ));
      continue;
    };

    let id = name_to_id
      .get(&raw_name)
      .cloned()
      .unwrap_or_else(|| sanitize_id(&raw_name, "svc", &mut id_seq));

    let image = svc_obj
      .get("image")
      .and_then(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToOwned::to_owned);

    let build_hint = svc_obj.get("build").and_then(extract_build_hint);
    let ports = svc_obj.get("ports").map(extract_ports).unwrap_or_default();
    let networks = svc_obj
      .get("networks")
      .map(extract_networks)
      .unwrap_or_default();
    let named_volumes = svc_obj
      .get("volumes")
      .map(|v| extract_named_volumes(v, &top_volume_set))
      .unwrap_or_default();

    let mut depends_on = Vec::new();
    let mut seen_dep_targets: BTreeSet<String> = BTreeSet::new();
    if let Some(deps_val) = svc_obj.get("depends_on") {
      for dep in extract_depends_on(deps_val) {
        if dep.target == raw_name {
          continue;
        }
        if name_to_id.contains_key(&dep.target) {
          if seen_dep_targets.insert(dep.target.clone()) {
            depends_on.push(dep);
          }
        } else {
          warnings.push(ImportWarning::new(
            1,
            "COMPOSE_UNKNOWN_DEPENDS_ON",
            format!(
              "service '{raw_name}' depends_on unknown service '{}' (skipped)",
              dep.target
            ),
          ));
        }
      }
    }
    if let Some(links_val) = svc_obj.get("links").and_then(Value::as_array) {
      for entry in links_val {
        if let Some(raw_link) = entry.as_str() {
          let target = raw_link.split(':').next().unwrap_or("").trim();
          if !target.is_empty()
            && target != raw_name
            && name_to_id.contains_key(target)
            && seen_dep_targets.insert(target.to_owned())
          {
            depends_on.push(ComposeDep {
              target: target.to_owned(),
              condition: None,
            });
          }
        }
      }
    }

    let profile = classify_service(&raw_name, image.as_deref(), build_hint.as_deref());
    services.push(ParsedService {
      raw_name,
      id,
      image,
      build_hint,
      ports,
      depends_on,
      networks,
      named_volumes,
      profile,
    });
  }

  if services.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "Docker Compose `services` contains no valid service definitions".to_owned(),
    });
  }

  Ok(ParsedComposeSpec {
    stack_name,
    services,
    networks: top_networks,
    volumes: top_volumes,
  })
}

fn alloc_unique_id(base: &str, used: &mut BTreeSet<String>) -> String {
  if used.insert(base.to_owned()) {
    return base.to_owned();
  }
  let mut idx = 2usize;
  loop {
    let candidate = format!("{base}_{idx}");
    if used.insert(candidate.clone()) {
      return candidate;
    }
    idx += 1;
  }
}

fn extract_build_hint(val: &Value) -> Option<String> {
  if let Some(s) = val.as_str() {
    let t = s.trim();
    if !t.is_empty() {
      return Some(t.to_owned());
    }
  }
  if let Some(obj) = val.as_object() {
    if let Some(ctx) = obj
      .get("context")
      .and_then(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      return Some(ctx.to_owned());
    }
    if let Some(df) = obj
      .get("dockerfile")
      .and_then(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      return Some(df.to_owned());
    }
  }
  None
}

fn extract_ports(val: &Value) -> Vec<String> {
  let Some(arr) = val.as_array() else {
    return Vec::new();
  };
  let mut out = Vec::new();
  for item in arr {
    if let Some(s) = item.as_str() {
      let cleaned = format_port_short(s);
      if !cleaned.is_empty() && !out.contains(&cleaned) {
        out.push(cleaned);
      }
    } else if let Some(n) = item.as_u64() {
      let cleaned = format!(":{n}");
      if !out.contains(&cleaned) {
        out.push(cleaned);
      }
    } else if let Some(obj) = item.as_object() {
      let published = obj.get("published").and_then(|v| {
        v.as_str()
          .map(ToOwned::to_owned)
          .or_else(|| v.as_u64().map(|n| n.to_string()))
      });
      let target = obj.get("target").and_then(|v| {
        v.as_str()
          .map(ToOwned::to_owned)
          .or_else(|| v.as_u64().map(|n| n.to_string()))
      });
      let formatted = match (published, target) {
        (Some(p), Some(t)) if p != t => format!(":{p}->{t}"),
        (Some(p), _) => format!(":{p}"),
        (None, Some(t)) => format!(":{t}"),
        (None, None) => String::new(),
      };
      if !formatted.is_empty() && !out.contains(&formatted) {
        out.push(formatted);
      }
    }
  }
  out
}

fn format_port_short(raw: &str) -> String {
  let no_proto = raw.trim().split('/').next().unwrap_or("").trim();
  if no_proto.is_empty() {
    return String::new();
  }
  let parts: Vec<&str> = no_proto.split(':').collect();
  match parts.as_slice() {
    [single] => format!(":{single}"),
    [host, container] => {
      if host == container {
        format!(":{host}")
      } else {
        format!(":{host}->{container}")
      }
    }
    [.., host, container] => {
      if host == container {
        format!(":{host}")
      } else {
        format!(":{host}->{container}")
      }
    }
    [] => String::new(),
  }
}

fn extract_networks(val: &Value) -> Vec<String> {
  if let Some(arr) = val.as_array() {
    return arr
      .iter()
      .filter_map(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToOwned::to_owned)
      .collect();
  }
  if let Some(obj) = val.as_object() {
    return obj.keys().cloned().collect();
  }
  Vec::new()
}

fn extract_named_volumes(val: &Value, top_volume_set: &BTreeSet<&str>) -> Vec<String> {
  let Some(arr) = val.as_array() else {
    return Vec::new();
  };
  let mut out = Vec::new();
  for item in arr {
    let source = if let Some(s) = item.as_str() {
      s.split(':').next().map(str::trim)
    } else if let Some(obj) = item.as_object() {
      let is_vol = obj
        .get("type")
        .and_then(Value::as_str)
        .is_none_or(|t| t == "volume");
      if is_vol {
        obj.get("source").and_then(Value::as_str).map(str::trim)
      } else {
        None
      }
    } else {
      None
    };

    if let Some(src) = source
      && !src.is_empty()
      && !src.starts_with('.')
      && !src.starts_with('/')
      && (top_volume_set.is_empty() || top_volume_set.contains(src))
      && !out.iter().any(|existing| existing == src)
    {
      out.push(src.to_owned());
    }
  }
  out
}

fn extract_depends_on(val: &Value) -> Vec<ComposeDep> {
  let mut out = Vec::new();
  if let Some(arr) = val.as_array() {
    for item in arr {
      if let Some(target) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        out.push(ComposeDep {
          target: target.to_owned(),
          condition: None,
        });
      }
    }
  } else if let Some(obj) = val.as_object() {
    for (target, cfg) in obj {
      let condition = cfg
        .as_object()
        .and_then(|m| m.get("condition"))
        .and_then(Value::as_str)
        .map(short_dep_condition);
      out.push(ComposeDep {
        target: target.clone(),
        condition,
      });
    }
  }
  out
}

fn short_dep_condition(raw: &str) -> String {
  match raw.trim() {
    "service_healthy" => "healthy".to_owned(),
    "service_completed_successfully" => "completed".to_owned(),
    "service_started" => "started".to_owned(),
    other => other.to_owned(),
  }
}

/// Maps a container workload's image, build path, and name onto a semantic tier,
/// node shape, and guaranteed-valid built-in pure-SVG tech-stack icon ID.
pub(crate) fn classify_service(
  raw_name: &str,
  image: Option<&str>,
  build: Option<&str>,
) -> ServiceProfile {
  let image_repo = image
    .map(|img| {
      let without_digest = img.split('@').next().unwrap_or(img);
      // Strip `:tag` only after the last `/` so registry ports like `localhost:5000/app` survive.
      let last_slash = without_digest.rfind('/').unwrap_or(0);
      let after_slash = &without_digest[last_slash..];
      if let Some(colon) = after_slash.find(':') {
        &without_digest[..last_slash + colon]
      } else {
        without_digest
      }
    })
    .unwrap_or("");
  let hay = format!(
    "{} {} {}",
    image_repo.to_ascii_lowercase(),
    raw_name.to_ascii_lowercase(),
    build.unwrap_or("").to_ascii_lowercase()
  );

  // 1. Data & Storage tier (databases, vector stores, object storage).
  if contains_any(&hay, &["postgres", "postgis", "timescaledb", "cockroach"]) {
    return ServiceProfile {
      tier: ServiceTier::Data,
      arch_shape: ArchShape::Database,
      c4_kind: C4ElementKind::Database,
      icon: "postgres",
      tone: Tone::Purple,
    };
  }
  if contains_any(&hay, &["mysql", "mariadb", "percona"]) {
    return ServiceProfile {
      tier: ServiceTier::Data,
      arch_shape: ArchShape::Database,
      c4_kind: C4ElementKind::Database,
      icon: "mysql",
      tone: Tone::Purple,
    };
  }
  if contains_any(&hay, &["mongo"]) {
    return ServiceProfile {
      tier: ServiceTier::Data,
      arch_shape: ArchShape::Database,
      c4_kind: C4ElementKind::Database,
      icon: "mongodb",
      tone: Tone::Green,
    };
  }
  if contains_any(&hay, &["sqlite"]) {
    return ServiceProfile {
      tier: ServiceTier::Data,
      arch_shape: ArchShape::Database,
      c4_kind: C4ElementKind::Database,
      icon: "sqlite",
      tone: Tone::Slate,
    };
  }
  if contains_any(
    &hay,
    &[
      "qdrant", "milvus", "weaviate", "chroma", "pgvector", "vector",
    ],
  ) {
    return ServiceProfile {
      tier: ServiceTier::Data,
      arch_shape: ArchShape::Database,
      c4_kind: C4ElementKind::Database,
      icon: "vector",
      tone: Tone::Purple,
    };
  }
  if contains_any(&hay, &["minio", "localstack", "seaweedfs", "garage", "s3"]) {
    return ServiceProfile {
      tier: ServiceTier::Data,
      arch_shape: ArchShape::Database,
      c4_kind: C4ElementKind::Database,
      icon: "s3",
      tone: Tone::Amber,
    };
  }

  // 2. Messaging, Cache & Observability tier.
  if contains_any(&hay, &["kafka", "redpanda", "confluent"]) {
    return ServiceProfile {
      tier: ServiceTier::Middleware,
      arch_shape: ArchShape::Queue,
      c4_kind: C4ElementKind::Queue,
      icon: "kafka",
      tone: Tone::Amber,
    };
  }
  if contains_any(&hay, &["rabbitmq", "nats", "activemq", "pulsar"]) {
    return ServiceProfile {
      tier: ServiceTier::Middleware,
      arch_shape: ArchShape::Queue,
      c4_kind: C4ElementKind::Queue,
      icon: "rabbitmq",
      tone: Tone::Amber,
    };
  }
  if contains_any(&hay, &["redis", "valkey", "memcached", "dragonfly"]) {
    return ServiceProfile {
      tier: ServiceTier::Middleware,
      arch_shape: ArchShape::Cache,
      c4_kind: C4ElementKind::Database,
      icon: "redis",
      tone: Tone::Red,
    };
  }
  if contains_any(
    &hay,
    &[
      "prometheus",
      "grafana",
      "jaeger",
      "otel",
      "opentelemetry",
      "loki",
      "tempo",
      "datadog",
    ],
  ) {
    return ServiceProfile {
      tier: ServiceTier::Middleware,
      arch_shape: ArchShape::Card,
      c4_kind: C4ElementKind::Container,
      icon: "observability",
      tone: Tone::Slate,
    };
  }

  // 3. Edge & Ingress tier.
  if contains_any(&hay, &["nginx"]) {
    return ServiceProfile {
      tier: ServiceTier::Edge,
      arch_shape: ArchShape::Gateway,
      c4_kind: C4ElementKind::Container,
      icon: "nginx",
      tone: Tone::Blue,
    };
  }
  if contains_any(
    &hay,
    &["envoy", "traefik", "haproxy", "caddy", "kong", "apisix"],
  ) {
    return ServiceProfile {
      tier: ServiceTier::Edge,
      arch_shape: ArchShape::Gateway,
      c4_kind: C4ElementKind::Container,
      icon: "envoy",
      tone: Tone::Blue,
    };
  }
  if contains_any(&hay, &["cloudflare", "cloudflared"]) {
    return ServiceProfile {
      tier: ServiceTier::Edge,
      arch_shape: ArchShape::Cloud,
      c4_kind: C4ElementKind::ExternalSystem,
      icon: "cloudflare",
      tone: Tone::Blue,
    };
  }
  if contains_any(
    &hay,
    &[
      "frontend", "webapp", "web-ui", "nextjs", "vite", "react", "spa",
    ],
  ) {
    return ServiceProfile {
      tier: ServiceTier::Edge,
      arch_shape: ArchShape::Card,
      c4_kind: C4ElementKind::Container,
      icon: "browser",
      tone: Tone::Teal,
    };
  }

  // 4. Application & AI Services tier (fine-grained tech-stack icons).
  if contains_any(
    &hay,
    &["vllm", "ollama", "litellm", "tgi", "llm", "inference"],
  ) {
    return ServiceProfile {
      tier: ServiceTier::Application,
      arch_shape: ArchShape::Kernel,
      c4_kind: C4ElementKind::Container,
      icon: "llm",
      tone: Tone::Purple,
    };
  }
  if contains_any(&hay, &["agent", "mcp", "langgraph", "crewai"]) {
    return ServiceProfile {
      tier: ServiceTier::Application,
      arch_shape: ArchShape::Card,
      c4_kind: C4ElementKind::Container,
      icon: "agent",
      tone: Tone::Purple,
    };
  }
  if contains_any(&hay, &["graphql", "hasura", "apollo"]) {
    return ServiceProfile {
      tier: ServiceTier::Application,
      arch_shape: ArchShape::Card,
      c4_kind: C4ElementKind::Container,
      icon: "graphql",
      tone: Tone::Blue,
    };
  }
  if contains_any(&hay, &["keycloak", "authentik", "auth", "ory", "dex"]) {
    return ServiceProfile {
      tier: ServiceTier::Application,
      arch_shape: ArchShape::Card,
      c4_kind: C4ElementKind::Container,
      icon: "auth",
      tone: Tone::Amber,
    };
  }
  if contains_any(&hay, &["grpc", "tonic", "protobuf"]) {
    return ServiceProfile {
      tier: ServiceTier::Application,
      arch_shape: ArchShape::Card,
      c4_kind: C4ElementKind::Container,
      icon: "grpc",
      tone: Tone::Teal,
    };
  }
  if contains_any(&hay, &["rust", "cargo", "axum", "actix"]) {
    return ServiceProfile {
      tier: ServiceTier::Application,
      arch_shape: ArchShape::Card,
      c4_kind: C4ElementKind::Container,
      icon: "rust",
      tone: Tone::Teal,
    };
  }
  if contains_any(
    &hay,
    &["python", "fastapi", "django", "uvicorn", "celery", "flask"],
  ) {
    return ServiceProfile {
      tier: ServiceTier::Application,
      arch_shape: ArchShape::Card,
      c4_kind: C4ElementKind::Container,
      icon: "python",
      tone: Tone::Teal,
    };
  }
  if contains_any(
    &hay,
    &["node", "typescript", "bun", "deno", "nestjs", "express"],
  ) {
    return ServiceProfile {
      tier: ServiceTier::Application,
      arch_shape: ArchShape::Card,
      c4_kind: C4ElementKind::Container,
      icon: "typescript",
      tone: Tone::Blue,
    };
  }
  if contains_any(&hay, &["golang", "go-", "-go"]) {
    return ServiceProfile {
      tier: ServiceTier::Application,
      arch_shape: ArchShape::Card,
      c4_kind: C4ElementKind::Container,
      icon: "go",
      tone: Tone::Teal,
    };
  }
  if contains_any(&hay, &["java", "openjdk", "spring", "quarkus", "kotlin"]) {
    return ServiceProfile {
      tier: ServiceTier::Application,
      arch_shape: ArchShape::Card,
      c4_kind: C4ElementKind::Container,
      icon: "java",
      tone: Tone::Amber,
    };
  }
  if contains_any(&hay, &["gateway", "api", "backend", "server"]) {
    return ServiceProfile {
      tier: ServiceTier::Application,
      arch_shape: ArchShape::Card,
      c4_kind: C4ElementKind::Container,
      icon: "api",
      tone: Tone::Blue,
    };
  }

  ServiceProfile {
    tier: ServiceTier::Application,
    arch_shape: ArchShape::Card,
    c4_kind: C4ElementKind::Container,
    icon: "docker",
    tone: Tone::Teal,
  }
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
  needles.iter().any(|n| haystack.contains(n))
}

fn short_image_label(image: &str) -> String {
  let no_digest = image.split('@').next().unwrap_or(image);
  // Keep at most the last 2 path segments (`org/image:tag` or `image:tag`).
  let segments: Vec<&str> = no_digest.split('/').collect();
  if segments.len() >= 2 {
    format!(
      "{}/{}",
      segments[segments.len() - 2],
      segments[segments.len() - 1]
    )
  } else {
    no_digest.to_owned()
  }
}

fn format_service_subtitle(svc: &ParsedService) -> Option<String> {
  let mut parts: Vec<String> = Vec::new();
  if let Some(img) = &svc.image {
    parts.push(short_image_label(img));
  } else if let Some(build) = &svc.build_hint {
    parts.push(format!("build: {build}"));
  }
  if let Some(first_port) = svc.ports.first() {
    parts.push(first_port.clone());
  } else if let Some(first_vol) = svc.named_volumes.first() {
    parts.push(format!("vol:{first_vol}"));
  }
  if parts.is_empty() {
    None
  } else {
    Some(parts.join(" · "))
  }
}

fn humanize_service_title(raw_name: &str) -> String {
  raw_name.to_owned()
}

// ============================================================================
// Arch Diagram Builder (12-Column Swimlanes + Auto Tech Icons)
// ============================================================================

fn build_arch_document(spec: &ParsedComposeSpec, options: &ImportOptions) -> Document {
  let slug = derive_import_slug(
    options,
    spec
      .stack_name
      .as_deref()
      .map(|s| slugify(s, "docker-compose"))
      .as_deref()
      .unwrap_or("docker-compose"),
  );
  let title = options
    .title
    .clone()
    .filter(|t| !t.trim().is_empty())
    .unwrap_or_else(|| match &spec.stack_name {
      Some(name) => format!("{name} — Docker Compose Architecture"),
      None => "Docker Compose Service Architecture".to_owned(),
    });
  let subtitle = format!(
    "{} services · {} networks · {} named volumes",
    spec.services.len(),
    spec.networks.len().max(1),
    spec.volumes.len()
  );

  // Group services by semantic tier while preserving declaration order within each tier.
  let mut buckets: BTreeMap<ServiceTier, Vec<&ParsedService>> = BTreeMap::new();
  for svc in &spec.services {
    buckets.entry(svc.profile.tier).or_default().push(svc);
  }

  let mut layers = Vec::with_capacity(buckets.len());
  let mut id_by_raw: HashMap<&str, &str> = HashMap::new();
  for svc in &spec.services {
    id_by_raw.insert(svc.raw_name.as_str(), svc.id.as_str());
  }

  for (tier, members) in buckets {
    let mut nodes = Vec::with_capacity(members.len());
    for (chunk_idx, chunk) in members.chunks(MAX_NODES_PER_ROW).enumerate() {
      let slots = compute_editorial_slots(chunk.len());
      let row_num = u8::try_from(chunk_idx).unwrap_or(u8::MAX);
      for (idx, svc) in chunk.iter().enumerate() {
        let (col, span) = slots.get(idx).copied().unwrap_or((0.0, 12.0));
        let featured = tier == ServiceTier::Edge
          || (tier == ServiceTier::Application && chunk_idx == 0 && idx == 0);
        nodes.push(ArchNode {
          id: svc.id.clone(),
          title: humanize_service_title(&svc.raw_name),
          subtitle: format_service_subtitle(svc),
          shape: svc.profile.arch_shape,
          icon: Some(svc.profile.icon.to_owned()),
          row: row_num,
          col: Some(col),
          span: Some(span),
          featured,
          dashed: false,
          enclose: Vec::new(),
        });
      }
    }
    layers.push(ArchLayer {
      id: tier.layer_id().to_owned(),
      name: tier.layer_title().to_owned(),
      tone: tier.layer_tone(),
      height_weight: 1.0,
      nodes,
    });
  }

  let mut edges = Vec::new();
  for svc in &spec.services {
    for dep in &svc.depends_on {
      let Some(&to_id) = id_by_raw.get(dep.target.as_str()) else {
        continue;
      };
      let kind = match svc.profile.tier {
        ServiceTier::Edge => EdgeKind::Main,
        ServiceTier::Application => EdgeKind::Normal,
        ServiceTier::Middleware | ServiceTier::Data => EdgeKind::Dashed,
      };
      let label = dep
        .condition
        .as_deref()
        .filter(|c| *c != "started")
        .map(ToOwned::to_owned);
      edges.push(ArchEdge {
        id: None,
        from: svc.id.clone(),
        to: to_id.to_owned(),
        kind,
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
        animated: (options.enhance && kind == EdgeKind::Main).then_some(true),
      });
    }
  }

  // Pick a clean default canvas width that keeps aspect ratio comfortably inside 0.45..=2.60.
  let canvas_width = if layers.len() <= 2 { 1120 } else { 1320 };

  let legend = vec![
    LegendItem {
      label: "Primary ingress / dependency".to_owned(),
      kind: EdgeKind::Main,
    },
    LegendItem {
      label: "Service dependency (depends_on)".to_owned(),
      kind: EdgeKind::Normal,
    },
  ];

  Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(subtitle),
      domain: Some("Docker Compose".to_owned()),
      stack: "Docker Compose".to_owned(),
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

// ============================================================================
// C4 Container Diagram Builder (`--to c4`)
// ============================================================================

fn build_c4_document(spec: &ParsedComposeSpec, options: &ImportOptions) -> Document {
  let slug = derive_import_slug(
    options,
    spec
      .stack_name
      .as_deref()
      .map(|s| slugify(s, "compose-c4"))
      .as_deref()
      .unwrap_or("compose-c4"),
  );
  let title = options
    .title
    .clone()
    .filter(|t| !t.trim().is_empty())
    .unwrap_or_else(|| match &spec.stack_name {
      Some(name) => format!("{name} — C4 Container Topology"),
      None => "Docker Compose C4 Container Topology".to_owned(),
    });
  let subtitle = format!(
    "C4 Container view · {} Compose services",
    spec.services.len()
  );

  let boundary_id = "b_compose_stack".to_owned();
  let boundary_title = spec
    .stack_name
    .clone()
    .unwrap_or_else(|| "Docker Compose Stack".to_owned());
  let boundaries = vec![C4Boundary {
    id: boundary_id.clone(),
    title: boundary_title,
    kind: C4BoundaryKind::System,
    parent: None,
    tone: Some(Tone::Blue),
  }];

  let mut id_by_raw: HashMap<&str, &str> = HashMap::new();
  for svc in &spec.services {
    id_by_raw.insert(svc.raw_name.as_str(), svc.id.as_str());
  }

  let elements: Vec<C4Element> = spec
    .services
    .iter()
    .map(|svc| {
      let tech = svc
        .image
        .as_deref()
        .map(short_image_label)
        .or_else(|| svc.build_hint.as_deref().map(|b| format!("build: {b}")))
        .unwrap_or_else(|| "Docker Container".to_owned());
      let desc = if !svc.ports.is_empty() {
        Some(format!("Ports: {}", svc.ports.join(", ")))
      } else if !svc.named_volumes.is_empty() {
        Some(format!("Volumes: {}", svc.named_volumes.join(", ")))
      } else if !svc.networks.is_empty() {
        Some(format!("Networks: {}", svc.networks.join(", ")))
      } else {
        None
      };
      C4Element {
        id: svc.id.clone(),
        name: svc.raw_name.clone(),
        kind: svc.profile.c4_kind,
        icon: Some(svc.profile.icon.to_owned()),
        technology: Some(tech),
        description: desc,
        boundary: Some(boundary_id.clone()),
        tone: Some(svc.profile.tone),
        external: false,
      }
    })
    .collect();

  let mut relations = Vec::new();
  for svc in &spec.services {
    for dep in &svc.depends_on {
      let Some(&to_id) = id_by_raw.get(dep.target.as_str()) else {
        continue;
      };
      let label = match dep.condition.as_deref() {
        Some(cond) if cond != "started" => format!("depends_on ({cond})"),
        _ => "depends_on".to_owned(),
      };
      relations.push(C4Relation {
        id: None,
        from: svc.id.clone(),
        to: to_id.to_owned(),
        label: Some(label),
        technology: None,
        kind: if svc.profile.tier == ServiceTier::Edge {
          EdgeKind::Main
        } else {
          EdgeKind::Normal
        },
        bidirectional: false,
        from_side: None,
        to_side: None,
        corridor: None,
        tone: None,
        color: None,
        line_style: None,
        start_marker: None,
        end_marker: None,
        animated: (options.enhance && svc.profile.tier == ServiceTier::Edge).then_some(true),
      });
    }
  }

  Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(subtitle),
      domain: Some("Docker Compose".to_owned()),
      stack: "C4 / Docker Compose".to_owned(),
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
  use crate::ir::DiagramKind;
  use crate::render::{Engine, RenderTarget};

  #[test]
  fn imports_golden_cloud_ai_compose_into_strict_zero_lint_arch_and_c4() {
    let yaml = include_str!("../../../../fixtures/compose/cloud-ai-stack.compose.yaml");
    let mut engine = Engine::bundled();

    // 1. Arch projection (default)
    let arch_res = import_compose(
      yaml,
      &ImportOptions {
        enhance: true,
        target_kind: ImportTargetKind::Auto,
        ..ImportOptions::default()
      },
    )
    .expect("import compose arch");
    assert_eq!(arch_res.source_format, ImportSourceFormat::Compose);
    assert_eq!(arch_res.document.kind(), DiagramKind::Arch);
    assert!(arch_res.warnings.is_empty());

    // Verify automatic built-in tech-stack vector icons on key services.
    if let Diagram::Arch(arch) = &arch_res.document.diagram {
      let icon_of = |id: &str| {
        arch
          .layers
          .iter()
          .flat_map(|l| l.nodes.iter())
          .find(|n| n.id == id)
          .and_then(|n| n.icon.as_deref())
      };
      assert_eq!(icon_of("envoy-edge"), Some("envoy"));
      assert_eq!(icon_of("api-gateway"), Some("rust"));
      assert_eq!(icon_of("agent-runtime"), Some("agent"));
      assert_eq!(icon_of("vllm-inference"), Some("llm"));
      assert_eq!(icon_of("kafka-bus"), Some("kafka"));
      assert_eq!(icon_of("redis-cache"), Some("redis"));
      assert_eq!(icon_of("postgres-db"), Some("postgres"));
      assert_eq!(icon_of("qdrant-vector"), Some("vector"));
    } else {
      panic!("expected Arch diagram");
    }

    let arch_rendered = engine
      .render_with_target(&arch_res.document, RenderTarget::LintOnly)
      .expect("render arch");
    assert!(
      arch_rendered.report.ok && arch_rendered.report.warning_count == 0,
      "Compose arch fixture must pass --strict with 0 errors and 0 warnings, got: {:?}",
      arch_rendered.report.diagnostics
    );

    // 2. C4 projection (`--to c4`)
    let c4_res = import_compose(
      yaml,
      &ImportOptions {
        enhance: true,
        target_kind: ImportTargetKind::C4,
        ..ImportOptions::default()
      },
    )
    .expect("import compose c4");
    assert_eq!(c4_res.document.kind(), DiagramKind::C4);
    let c4_rendered = engine
      .render_with_target(&c4_res.document, RenderTarget::LintOnly)
      .expect("render c4");
    assert!(
      c4_rendered.report.ok && c4_rendered.report.warning_count == 0,
      "Compose C4 fixture must pass --strict with 0 errors and 0 warnings, got: {:?}",
      c4_rendered.report.diagnostics
    );
  }

  #[test]
  fn rejects_empty_missing_services_and_incompatible_targets() {
    assert_eq!(
      import_compose("   ", &ImportOptions::default()).unwrap_err(),
      ImportError::EmptyInput
    );
    assert!(matches!(
      import_compose(
        "version: '3.9'\nnetworks:\n  web: {}\n",
        &ImportOptions::default()
      ),
      Err(ImportError::ParseError { .. })
    ));
    let minimal = "services:\n  api:\n    image: nginx:1.27\n";
    assert!(matches!(
      import_compose(
        minimal,
        &ImportOptions {
          target_kind: ImportTargetKind::Er,
          ..ImportOptions::default()
        }
      ),
      Err(ImportError::ParseError { .. })
    ));
  }
}
