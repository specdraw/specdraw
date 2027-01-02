//! Zero-dependency deterministic GitHub Actions workflow (`.github/workflows/*.yml`)
//! importer (`import --from gha`) producing zero-crossing, critical-path-highlighted
//! [`FlowchartDiagram`] (default / `--to auto`) or [`crate::ir::ArchDiagram`] (`--to arch`)
//! diagrams, plus CI/CD safety-gate breaking-change contract extraction for
//! `specdraw diff` and `specdraw diff --git`.
//!
//! Parses `on` triggers (scalar, sequence, or mapping), `jobs`, `needs` DAG
//! dependencies, `strategy.matrix`, `if` conditional guards, `environment`
//! approval gates, reusable workflow `uses`, and key `steps`/`uses` tech icons
//! while remaining 100% `wasm32-unknown-unknown` compatible.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use serde_json::Value;

use crate::convert::convert_flowchart_to_arch;
use crate::ir::{
  CanvasConfig, Diagram, Document, EdgeKind, FlowDirection, FlowEdge, FlowGroup, FlowNode,
  FlowShape, FlowchartDiagram, LegendItem, Meta, Overrides, ThemeConfig, Tone, default_ir_version,
};

use super::mermaid::sanitize_id;
use super::{
  AnyImportResult, ImportError, ImportOptions, ImportTargetKind, ImportWarning, SourceFormat,
  derive_import_slug,
};

// ============================================================================
// Public Entry Point & Format Detection
// ============================================================================

/// Imports a GitHub Actions workflow YAML/JSON file into a canonical
/// [`FlowchartDiagram`] (default / `--to auto`) or [`crate::ir::ArchDiagram`] (`--to arch`).
pub fn import_gha(input: &str, options: &ImportOptions) -> Result<AnyImportResult, ImportError> {
  let trimmed = input.trim();
  if trimmed.is_empty() {
    return Err(ImportError::EmptyInput);
  }

  let as_arch = match options.target_kind {
    ImportTargetKind::Auto => false,
    ImportTargetKind::Arch => true,
    other => {
      return Err(ImportError::ParseError {
        line: 1,
        message: format!(
          "target kind '{}' is not supported for 'gha' input (expected 'auto' or 'arch')",
          other.as_str()
        ),
      });
    }
  };

  let mut warnings = Vec::new();
  let workflow = parse_gha_workflow(trimmed, &mut warnings)?;
  let mut document = build_flowchart_document(&workflow, options);

  if as_arch {
    document = convert_flowchart_to_arch(&document).map_err(|msg| ImportError::ParseError {
      line: 1,
      message: msg,
    })?;
  }

  if options.enhance {
    super::mermaid::apply_specdraw_enhancement(&mut document);
  }

  Ok(AnyImportResult {
    document,
    source_format: SourceFormat::GitHubActions,
    source_kind: "github_actions".to_owned(),
    warnings,
  })
}

/// Returns `true` when `input` carries a strong GitHub Actions workflow signature
/// (top-level `on:` trigger + `jobs:` map + GHA job keywords like `runs-on:`,
/// `steps:`, `uses:`, or `needs:`) without misclassifying Compose, K8s, OpenAPI,
/// or SpecDraw IR YAML.
#[must_use]
pub fn looks_like_gha_workflow(input: &str) -> bool {
  let trimmed = input.trim();
  if trimmed.is_empty() {
    return false;
  }

  if trimmed.starts_with('{') {
    let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
      return false;
    };
    let Some(obj) = val.as_object() else {
      return false;
    };
    if obj.contains_key("openapi")
      || obj.contains_key("apiVersion")
      || obj.contains_key("diagram")
      || obj.contains_key("resource")
    {
      return false;
    }
    return (obj.contains_key("on") || obj.contains_key("true"))
      && obj.get("jobs").is_some_and(Value::is_object);
  }

  let mut has_on = false;
  let mut has_jobs = false;
  let mut has_gha_signal = false;
  let mut has_non_gha_root = false;

  for raw in trimmed.lines() {
    let line = raw.trim_end();
    if line.is_empty() || line == "---" || line == "..." || line.trim_start().starts_with('#') {
      continue;
    }
    if line.starts_with(' ') || line.starts_with('\t') {
      let inner = line.trim_start();
      if inner.starts_with("runs-on:")
        || inner.starts_with("steps:")
        || inner.starts_with("needs:")
        || inner.starts_with("uses:")
        || inner.starts_with("workflow_dispatch")
        || inner.starts_with("workflow_call")
        || inner.starts_with("pull_request")
        || inner.starts_with("strategy:")
      {
        has_gha_signal = true;
      }
      continue;
    }
    if line == "on:"
      || line.starts_with("on:")
      || line == "\"on\":"
      || line.starts_with("\"on\":")
      || line == "'on':"
      || line.starts_with("'on':")
    {
      has_on = true;
      let rest = line.split_once(':').map(|(_, r)| r.trim()).unwrap_or("");
      if rest.contains("push")
        || rest.contains("pull_request")
        || rest.contains("workflow_dispatch")
        || rest.contains("schedule")
        || rest.contains("release")
      {
        has_gha_signal = true;
      }
    } else if line == "jobs:" || line.starts_with("jobs:") {
      has_jobs = true;
    } else if line.starts_with("apiVersion:")
      || line.starts_with("openapi:")
      || line.starts_with("swagger:")
      || line == "services:"
      || line == "diagram:"
    {
      has_non_gha_root = true;
    }
  }

  !has_non_gha_root && has_on && has_jobs && has_gha_signal
}

// ============================================================================
// Source-Level Breaking Contract Extraction (used by specdraw-core::diff)
// ============================================================================

/// Normalized CI/CD safety contract for a GitHub Actions workflow used by
/// `specdraw-core::diff::augment_any_source_diff` to flag removed triggers,
/// dropped `needs:` safety-gate dependencies, or removed deployment
/// `environment:` protection gates as breaking changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GhaWorkflowContract {
  pub triggers: BTreeSet<String>,
  pub jobs: BTreeMap<String, GhaJobContract>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GhaJobContract {
  pub node_id: String,
  pub label: String,
  pub needs: BTreeSet<String>,
  pub environment: Option<String>,
}

pub(crate) fn extract_gha_contracts(input: &str) -> Result<GhaWorkflowContract, ImportError> {
  let mut warnings = Vec::new();
  let wf = parse_gha_workflow(input.trim(), &mut warnings)?;
  let triggers: BTreeSet<String> = wf.triggers.iter().map(|t| t.event.clone()).collect();
  let mut jobs = BTreeMap::new();
  for job in &wf.jobs {
    jobs.insert(
      job.node_id.clone(),
      GhaJobContract {
        node_id: job.node_id.clone(),
        label: job.display_name.clone(),
        needs: job.needs.iter().cloned().collect(),
        environment: job.environment.clone(),
      },
    );
  }
  Ok(GhaWorkflowContract { triggers, jobs })
}

// ============================================================================
// Normalized GitHub Actions Workflow Model
// ============================================================================

#[derive(Debug, Clone)]
struct GhaTrigger {
  event: String,
  detail: Option<String>,
}

#[derive(Debug, Clone)]
struct GhaJob {
  raw_id: String,
  node_id: String,
  display_name: String,
  runs_on: Option<String>,
  needs: Vec<String>,
  if_expr: Option<String>,
  environment: Option<String>,
  reusable_uses: Option<String>,
  matrix_summary: Option<String>,
  step_count: usize,
  key_actions: Vec<String>,
  icon: Option<&'static str>,
  is_deploy: bool,
  depth: usize,
}

#[derive(Debug, Clone)]
struct ParsedGhaWorkflow {
  name: Option<String>,
  triggers: Vec<GhaTrigger>,
  jobs: Vec<GhaJob>,
}

// ============================================================================
// YAML / JSON Workflow Parser
// ============================================================================

fn parse_gha_workflow(
  src: &str,
  warnings: &mut Vec<ImportWarning>,
) -> Result<ParsedGhaWorkflow, ImportError> {
  let root: Value = if src.starts_with('{') {
    serde_json::from_str(src).map_err(|e| ImportError::ParseError {
      line: e.line().max(1),
      message: format!("invalid GitHub Actions JSON: {e}"),
    })?
  } else {
    serde_saphyr::from_str(src).map_err(|e| ImportError::ParseError {
      line: 1,
      message: format!("invalid GitHub Actions YAML: {e}"),
    })?
  };

  let Some(obj) = root.as_object() else {
    return Err(ImportError::ParseError {
      line: 1,
      message: "GitHub Actions workflow root must be a YAML/JSON mapping".to_owned(),
    });
  };

  let name = obj
    .get("name")
    .and_then(Value::as_str)
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToOwned::to_owned);

  // Handle YAML 1.2 `"on"` and YAML 1.1 boolean-coerced `"true"` fallback.
  let on_val = obj.get("on").or_else(|| obj.get("true"));
  let triggers = extract_triggers(on_val);
  if triggers.is_empty() {
    warnings.push(ImportWarning::new(
      1,
      "GHA_MISSING_TRIGGERS",
      "workflow does not declare an `on:` trigger; defaulting to manual trigger",
    ));
  }

  let Some(jobs_obj) = obj.get("jobs").and_then(Value::as_object) else {
    return Err(ImportError::ParseError {
      line: 1,
      message: "GitHub Actions workflow missing top-level `jobs:` mapping".to_owned(),
    });
  };
  if jobs_obj.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "GitHub Actions workflow `jobs:` mapping is empty".to_owned(),
    });
  }

  // Preserve source declaration order from the YAML text where available (since
  // serde_json::Map defaults to BTreeMap alphabetical ordering).
  let decl_order = scan_yaml_job_order(src, jobs_obj);

  let mut used_ids: HashSet<String> = HashSet::new();
  used_ids.insert("trigger".to_owned());
  let mut seq = 0usize;
  let mut jobs: Vec<GhaJob> = Vec::with_capacity(decl_order.len());

  for raw_id in decl_order {
    let Some(job_val) = jobs_obj.get(&raw_id) else {
      continue;
    };
    let Some(job_map) = job_val.as_object() else {
      warnings.push(ImportWarning::new(
        1,
        "GHA_INVALID_JOB",
        format!("skipped job '{raw_id}' whose body is not a mapping"),
      ));
      continue;
    };

    let node_id = unique_job_node_id(&raw_id, &mut used_ids, &mut seq);
    let display_name = job_map
      .get("name")
      .and_then(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToOwned::to_owned)
      .unwrap_or_else(|| humanize_job_id(&raw_id));

    let runs_on = extract_runs_on(job_map.get("runs-on"));
    let needs = extract_needs(job_map.get("needs"));
    let if_expr = job_map
      .get("if")
      .and_then(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToOwned::to_owned);
    let environment = extract_environment(job_map.get("environment"));
    let reusable_uses = job_map
      .get("uses")
      .and_then(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToOwned::to_owned);
    let matrix_summary = extract_matrix_summary(job_map.get("strategy"));

    let (step_count, key_actions) = extract_steps_info(job_map.get("steps"));
    let icon = infer_job_icon(
      &raw_id,
      &display_name,
      runs_on.as_deref(),
      reusable_uses.as_deref(),
      &key_actions,
    );
    let is_deploy = is_deploy_or_release_job(&raw_id, &display_name, environment.is_some());

    jobs.push(GhaJob {
      raw_id,
      node_id,
      display_name,
      runs_on,
      needs,
      if_expr,
      environment,
      reusable_uses,
      matrix_summary,
      step_count,
      key_actions,
      icon,
      is_deploy,
      depth: 0,
    });
  }

  if jobs.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "no valid jobs found in GitHub Actions workflow".to_owned(),
    });
  }

  compute_job_depths(&mut jobs, warnings);

  Ok(ParsedGhaWorkflow {
    name,
    triggers,
    jobs,
  })
}

fn scan_yaml_job_order(src: &str, jobs_obj: &serde_json::Map<String, Value>) -> Vec<String> {
  let mut order = Vec::with_capacity(jobs_obj.len());
  let mut seen = HashSet::new();
  let mut in_jobs = false;
  let mut job_indent: Option<usize> = None;

  for raw in src.lines() {
    let trimmed_end = raw.trim_end();
    if trimmed_end.is_empty() || trimmed_end.trim_start().starts_with('#') {
      continue;
    }
    let indent = raw.bytes().take_while(|&b| b == b' ').count();
    if indent == 0 {
      in_jobs = trimmed_end == "jobs:" || trimmed_end.starts_with("jobs:");
      job_indent = None;
      continue;
    }
    if !in_jobs {
      continue;
    }
    if job_indent.is_none() {
      job_indent = Some(indent);
    }
    if Some(indent) == job_indent {
      let rest = trimmed_end[indent..].trim_start();
      if let Some((key_raw, _)) = rest.split_once(':') {
        let key = key_raw.trim().trim_matches(|c| c == '"' || c == '\'');
        if jobs_obj.contains_key(key) && seen.insert(key.to_owned()) {
          order.push(key.to_owned());
        }
      }
    }
  }

  // Append any jobs not matched by indentation scan (e.g. JSON or flow-style YAML).
  for k in jobs_obj.keys() {
    if seen.insert(k.clone()) {
      order.push(k.clone());
    }
  }
  order
}

fn extract_triggers(on_val: Option<&Value>) -> Vec<GhaTrigger> {
  let Some(val) = on_val else {
    return Vec::new();
  };
  let mut out = Vec::new();
  match val {
    Value::String(s) => {
      let t = s.trim();
      if !t.is_empty() {
        out.push(GhaTrigger {
          event: t.to_owned(),
          detail: None,
        });
      }
    }
    Value::Array(arr) => {
      for item in arr {
        if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
          out.push(GhaTrigger {
            event: s.to_owned(),
            detail: None,
          });
        }
      }
    }
    Value::Object(map) => {
      for (event, cfg) in map {
        let detail = summarize_trigger_config(event, cfg);
        out.push(GhaTrigger {
          event: event.clone(),
          detail,
        });
      }
    }
    _ => {}
  }
  out
}

fn summarize_trigger_config(event: &str, cfg: &Value) -> Option<String> {
  let Some(obj) = cfg.as_object() else {
    if event == "schedule"
      && let Some(arr) = cfg.as_array()
      && let Some(cron) = arr
        .first()
        .and_then(|v| v.get("cron"))
        .and_then(Value::as_str)
    {
      return Some(cron.to_owned());
    }
    return None;
  };
  let mut parts = Vec::new();
  if let Some(branches) = obj.get("branches").and_then(Value::as_array) {
    let list: Vec<&str> = branches.iter().filter_map(Value::as_str).take(2).collect();
    if !list.is_empty() {
      parts.push(list.join(","));
    }
  }
  if let Some(tags) = obj.get("tags").and_then(Value::as_array) {
    let list: Vec<&str> = tags.iter().filter_map(Value::as_str).take(2).collect();
    if !list.is_empty() {
      parts.push(format!("tags:{}", list.join(",")));
    }
  }
  if let Some(types) = obj.get("types").and_then(Value::as_array) {
    let list: Vec<&str> = types.iter().filter_map(Value::as_str).take(2).collect();
    if !list.is_empty() {
      parts.push(list.join(","));
    }
  }
  (!parts.is_empty()).then(|| parts.join(" · "))
}

fn extract_runs_on(val: Option<&Value>) -> Option<String> {
  match val? {
    Value::String(s) => {
      let t = s.trim();
      (!t.is_empty()).then(|| t.to_owned())
    }
    Value::Array(arr) => {
      let items: Vec<&str> = arr.iter().filter_map(Value::as_str).take(2).collect();
      (!items.is_empty()).then(|| items.join(", "))
    }
    Value::Object(obj) => obj
      .get("group")
      .and_then(Value::as_str)
      .map(ToOwned::to_owned),
    _ => None,
  }
}

fn extract_needs(val: Option<&Value>) -> Vec<String> {
  match val {
    Some(Value::String(s)) => {
      let t = s.trim();
      if t.is_empty() {
        Vec::new()
      } else {
        vec![t.to_owned()]
      }
    }
    Some(Value::Array(arr)) => arr
      .iter()
      .filter_map(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToOwned::to_owned)
      .collect(),
    _ => Vec::new(),
  }
}

fn extract_environment(val: Option<&Value>) -> Option<String> {
  match val? {
    Value::String(s) => {
      let t = s.trim();
      (!t.is_empty()).then(|| t.to_owned())
    }
    Value::Object(map) => map
      .get("name")
      .and_then(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToOwned::to_owned),
    _ => None,
  }
}

fn extract_matrix_summary(strategy: Option<&Value>) -> Option<String> {
  let matrix = strategy?.get("matrix")?.as_object()?;
  let mut dims: Vec<(String, usize)> = Vec::new();
  for (k, v) in matrix {
    if k == "exclude" {
      continue;
    }
    if k == "include" {
      if let Some(arr) = v.as_array()
        && dims.is_empty()
        && !arr.is_empty()
      {
        return Some(format!("matrix ×{}", arr.len()));
      }
      continue;
    }
    if let Some(arr) = v.as_array()
      && !arr.is_empty()
    {
      dims.push((k.clone(), arr.len()));
    }
  }
  if dims.is_empty() {
    return None;
  }
  let total: usize = dims
    .iter()
    .map(|(_, n)| *n)
    .fold(1usize, |a, b| a.saturating_mul(b));
  let keys: Vec<&str> = dims.iter().take(2).map(|(k, _)| k.as_str()).collect();
  Some(format!("matrix {} (×{total})", keys.join("×")))
}

fn extract_steps_info(steps_val: Option<&Value>) -> (usize, Vec<String>) {
  let Some(arr) = steps_val.and_then(Value::as_array) else {
    return (0, Vec::new());
  };
  let mut actions = Vec::new();
  for step in arr {
    let Some(obj) = step.as_object() else {
      continue;
    };
    if let Some(uses) = obj.get("uses").and_then(Value::as_str) {
      let clean = uses.split('@').next().unwrap_or(uses).trim();
      if !clean.is_empty()
        && !clean.starts_with("actions/checkout")
        && !actions.iter().any(|a| a == clean)
      {
        actions.push(clean.to_owned());
      }
    } else if let Some(run_str) = obj.get("run").and_then(Value::as_str) {
      let lower = run_str.to_ascii_lowercase();
      for tool in [
        "cargo",
        "npm",
        "pytest",
        "docker",
        "kubectl",
        "terraform",
        "wrangler",
      ] {
        if lower.contains(tool) && !actions.iter().any(|a| a == tool) {
          actions.push(tool.to_owned());
        }
      }
    }
  }
  (arr.len(), actions)
}

fn infer_job_icon(
  raw_id: &str,
  display_name: &str,
  runs_on: Option<&str>,
  reusable_uses: Option<&str>,
  key_actions: &[String],
) -> Option<&'static str> {
  let mut blob = format!(
    "{} {} {} {}",
    raw_id,
    display_name,
    runs_on.unwrap_or(""),
    reusable_uses.unwrap_or("")
  );
  for a in key_actions {
    blob.push(' ');
    blob.push_str(a);
  }
  let lower = blob.to_ascii_lowercase();

  if lower.contains("cloudflare") || lower.contains("wrangler") {
    Some("cloudflare")
  } else if lower.contains("aws-actions") || lower.contains("aws ") || lower.contains("_aws") {
    Some("aws")
  } else if lower.contains("google-github-actions") || lower.contains("gcp") {
    Some("gcp")
  } else if lower.contains("kubernetes") || lower.contains("kubectl") || lower.contains("helm") {
    Some("kubernetes")
  } else if lower.contains("docker") || lower.contains("container") {
    Some("docker")
  } else if lower.contains("rust") || lower.contains("cargo") || lower.contains("clippy") {
    Some("rust")
  } else if lower.contains("wasm") {
    Some("wasm")
  } else if lower.contains("node")
    || lower.contains("npm")
    || lower.contains("typescript")
    || lower.contains("tsc")
  {
    Some("typescript")
  } else if lower.contains("python") || lower.contains("pytest") || lower.contains("ruff") {
    Some("python")
  } else if lower.contains("setup-go") || lower.contains("golang") {
    Some("go")
  } else if lower.contains("audit")
    || lower.contains("security")
    || lower.contains("sign")
    || lower.contains("notary")
  {
    Some("auth")
  } else if lower.contains("pages") || lower.contains("site") || lower.contains("web") {
    Some("browser")
  } else {
    Some("terminal")
  }
}

fn is_deploy_or_release_job(raw_id: &str, display_name: &str, has_env: bool) -> bool {
  if has_env {
    return true;
  }
  let lower = format!("{raw_id} {display_name}").to_ascii_lowercase();
  lower.contains("deploy")
    || lower.contains("publish")
    || lower.contains("release")
    || lower.contains("promote")
    || lower.contains("homebrew")
    || lower.contains("marketplace")
}

fn unique_job_node_id(raw_id: &str, used: &mut HashSet<String>, seq: &mut usize) -> String {
  let clean = raw_id.replace('-', "_").to_ascii_lowercase();
  let base = sanitize_id(&clean, "job", seq);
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

fn humanize_job_id(raw_id: &str) -> String {
  raw_id
    .split(['-', '_'])
    .filter(|s| !s.is_empty())
    .map(|seg| {
      let mut chars = seg.chars();
      match chars.next() {
        Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
        None => String::new(),
      }
    })
    .collect::<Vec<_>>()
    .join(" ")
}

fn compute_job_depths(jobs: &mut [GhaJob], warnings: &mut Vec<ImportWarning>) {
  let idx_by_raw: HashMap<String, usize> = jobs
    .iter()
    .enumerate()
    .map(|(i, j)| (j.raw_id.clone(), i))
    .collect();

  let n = jobs.len();
  let mut in_deg = vec![0usize; n];
  let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];

  for (idx, job) in jobs.iter().enumerate() {
    for need in &job.needs {
      if let Some(&parent) = idx_by_raw.get(need) {
        if parent != idx {
          children[parent].push(idx);
          in_deg[idx] += 1;
        }
      } else {
        warnings.push(ImportWarning::new(
          1,
          "GHA_UNKNOWN_NEED",
          format!(
            "job '{}' references unknown `needs` dependency '{need}'",
            job.raw_id
          ),
        ));
      }
    }
  }

  let mut queue: VecDeque<usize> = VecDeque::new();
  for (i, &deg) in in_deg.iter().enumerate() {
    if deg == 0 {
      queue.push_back(i);
    }
  }

  let mut visited = 0usize;
  let mut depths = vec![0usize; n];
  while let Some(u) = queue.pop_front() {
    visited += 1;
    for &v in &children[u] {
      depths[v] = depths[v].max(depths[u] + 1);
      in_deg[v] -= 1;
      if in_deg[v] == 0 {
        queue.push_back(v);
      }
    }
  }

  if visited < n {
    warnings.push(ImportWarning::new(
      1,
      "GHA_CYCLE_DETECTED",
      "cyclic `needs:` dependency detected between jobs; fell back to declaration order",
    ));
  }

  for (i, job) in jobs.iter_mut().enumerate() {
    job.depth = depths[i];
  }
}

// ============================================================================
// Flowchart Builder (Zero-Crossing + Critical Path Highlighting)
// ============================================================================

fn build_flowchart_document(wf: &ParsedGhaWorkflow, options: &ImportOptions) -> Document {
  let slug = derive_import_slug(options, "github-actions-workflow");
  let title = options
    .title
    .clone()
    .filter(|t| !t.trim().is_empty())
    .or_else(|| wf.name.clone())
    .unwrap_or_else(|| "GitHub Actions CI/CD Workflow".to_owned());

  let trig_names: Vec<&str> = if wf.triggers.is_empty() {
    vec!["manual"]
  } else {
    wf.triggers.iter().map(|t| t.event.as_str()).collect()
  };
  let subtitle = format!(
    "Triggers: {} · {} jobs",
    truncate_ellipsis(&trig_names.join(", "), 44),
    wf.jobs.len()
  );

  // Build maps for DAG analysis & critical path.
  let idx_by_raw: HashMap<&str, usize> = wf
    .jobs
    .iter()
    .enumerate()
    .map(|(i, j)| (j.raw_id.as_str(), i))
    .collect();

  let critical_edges = compute_critical_path_edges(&wf.jobs, &idx_by_raw);
  let max_depth = wf.jobs.iter().map(|j| j.depth).max().unwrap_or(0);
  let mut width_by_depth: BTreeMap<usize, usize> = BTreeMap::new();
  for j in &wf.jobs {
    *width_by_depth.entry(j.depth).or_insert(0) += 1;
  }
  let max_width = width_by_depth.values().copied().max().unwrap_or(1);

  // Choose TB vs LR using realistic node-box dimensions so both wide fan-out
  // pipelines (e.g. 7 parallel builds -> LR) and multi-stage pipelines (TB)
  // land squarely inside SpecDraw's 0.45..=2.60 ideal aspect ratio range.
  let total_stages = max_depth + 2; // trigger + job depths
  let tb_ar = ((max_width * 260 + 140) as f64) / ((total_stages * 140 + 120) as f64);
  let lr_ar = ((total_stages * 300 + 140) as f64) / ((max_width * 140 + 120) as f64);
  let score = |ar: f64| -> f64 {
    let penalty = if !(0.55..=2.35).contains(&ar) {
      10.0
    } else {
      0.0
    };
    penalty + (ar - 1.45).abs()
  };
  let direction = if score(lr_ar) + 0.15 < score(tb_ar) {
    FlowDirection::Lr
  } else {
    FlowDirection::Tb
  };

  // Optional semantic stage groups when workflow has >= 2 distinct stages and >= 4 jobs
  // (skip grouping for very large fan-out workflows > 10 jobs so dagre routes with 0 crossings).
  let use_groups = max_depth >= 1 && wf.jobs.len() >= 4 && wf.jobs.len() <= 10;
  let mut groups: Vec<FlowGroup> = Vec::new();
  let mut job_group: HashMap<usize, String> = HashMap::new();
  if use_groups {
    let mut stage_buckets: BTreeMap<u8, Vec<usize>> = BTreeMap::new();
    for (idx, job) in wf.jobs.iter().enumerate() {
      let bucket = if job.is_deploy {
        2u8
      } else if job.depth == 0 {
        0u8
      } else {
        1u8
      };
      stage_buckets.entry(bucket).or_default().push(idx);
    }
    if stage_buckets.len() >= 2 {
      for (bucket_id, members) in stage_buckets {
        let (gid, gtitle, gtone) = match bucket_id {
          0 => ("stage_ci", "CI Checks & Tests", Tone::Blue),
          1 => ("stage_build", "Build & Package", Tone::Teal),
          _ => ("stage_deploy", "Release & Deploy", Tone::Green),
        };
        groups.push(FlowGroup {
          id: gid.to_owned(),
          title: gtitle.to_owned(),
          parent: None,
          tone: Some(gtone),
        });
        for idx in members {
          job_group.insert(idx, gid.to_owned());
        }
      }
    }
  }

  let mut nodes: Vec<FlowNode> = Vec::with_capacity(wf.jobs.len() + 1);
  let trigger_label = format_trigger_node_label(&wf.triggers);
  let trigger_sub = format_trigger_node_subtitle(&wf.triggers);
  nodes.push(FlowNode {
    id: "trigger".to_owned(),
    label: trigger_label,
    subtitle: trigger_sub,
    shape: FlowShape::Start,
    icon: None,
    group: None,
    tone: Some(Tone::Blue),
  });

  // Order jobs by (depth, declaration order) so layout places parallel jobs neatly side-by-side.
  let mut ordered_indices: Vec<usize> = (0..wf.jobs.len()).collect();
  ordered_indices.sort_by_key(|&i| (wf.jobs[i].depth, i));

  for idx in ordered_indices {
    let job = &wf.jobs[idx];
    let shape = if job.reusable_uses.is_some() {
      FlowShape::Subroutine
    } else if job.environment.is_some() {
      FlowShape::End
    } else {
      FlowShape::Process
    };
    let tone = if job.environment.is_some() {
      Tone::Green
    } else if job.is_deploy {
      Tone::Amber
    } else if job.matrix_summary.is_some() {
      Tone::Purple
    } else if job.if_expr.is_some() {
      Tone::Amber
    } else {
      Tone::Teal
    };

    nodes.push(FlowNode {
      id: job.node_id.clone(),
      label: truncate_ellipsis(&job.display_name, 30),
      subtitle: format_job_subtitle(job),
      shape,
      icon: job.icon.map(ToOwned::to_owned),
      group: job_group.get(&idx).cloned(),
      tone: Some(tone),
    });
  }

  // Compute visual transitive reduction over the `needs:` DAG so redundant
  // GitHub Actions `needs.*.outputs` shortcuts (`A -> C` when `A -> B -> C`
  // already exists) do not slice across intermediate pipeline stages.
  let ancestors = compute_dag_ancestors(&wf.jobs, &idx_by_raw);

  let mut edges: Vec<FlowEdge> = Vec::new();
  let mut seen_edges: BTreeSet<(String, String)> = BTreeSet::new();

  for (idx, job) in wf.jobs.iter().enumerate() {
    let raw_parents: Vec<usize> = job
      .needs
      .iter()
      .filter_map(|n| idx_by_raw.get(n.as_str()).copied())
      .filter(|&p| p != idx)
      .collect();
    let valid_parents: Vec<usize> = raw_parents
      .iter()
      .copied()
      .filter(|&p| {
        !raw_parents
          .iter()
          .any(|&other| other != p && ancestors[other].contains(&p))
      })
      .collect();

    if valid_parents.is_empty() {
      if seen_edges.insert(("trigger".to_owned(), job.node_id.clone())) {
        let on_crit = critical_edges.contains(&("trigger".to_owned(), job.node_id.clone()));
        let kind = if on_crit {
          EdgeKind::Main
        } else if job.if_expr.is_some() {
          EdgeKind::Dashed
        } else {
          EdgeKind::Normal
        };
        let label = job.if_expr.as_deref().map(compact_if_expr);
        edges.push(FlowEdge {
          id: None,
          from: "trigger".to_owned(),
          to: job.node_id.clone(),
          label,
          kind,
          bidirectional: false,
          from_side: None,
          to_side: None,
          corridor: None,
          tone: None,
          color: None,
          animated: (options.enhance && kind == EdgeKind::Main).then_some(true),
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
    } else {
      for (p_pos, &parent_idx) in valid_parents.iter().enumerate() {
        let parent = &wf.jobs[parent_idx];
        if !seen_edges.insert((parent.node_id.clone(), job.node_id.clone())) {
          continue;
        }
        let on_crit = critical_edges.contains(&(parent.node_id.clone(), job.node_id.clone()));
        let kind = if on_crit {
          EdgeKind::Main
        } else if job.if_expr.is_some() {
          EdgeKind::Dashed
        } else {
          EdgeKind::Normal
        };
        // Avoid duplicating the same `if:` label across multiple incoming fan-in edges.
        let label = if p_pos == 0 {
          job
            .if_expr
            .as_deref()
            .map(compact_if_expr)
            .or_else(|| job.environment.as_deref().map(|e| format!("env: {e}")))
        } else {
          None
        };
        edges.push(FlowEdge {
          id: None,
          from: parent.node_id.clone(),
          to: job.node_id.clone(),
          label,
          kind,
          bidirectional: false,
          from_side: None,
          to_side: None,
          corridor: None,
          tone: None,
          color: None,
          animated: (options.enhance && kind == EdgeKind::Main).then_some(true),
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
    }
  }

  let legend = vec![
    LegendItem {
      label: "Critical pipeline path".to_owned(),
      kind: EdgeKind::Main,
    },
    LegendItem {
      label: "Job `needs` dependency".to_owned(),
      kind: EdgeKind::Normal,
    },
    LegendItem {
      label: "Conditional `if:` branch".to_owned(),
      kind: EdgeKind::Dashed,
    },
  ];

  Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(subtitle),
      domain: Some("CI/CD Pipeline".to_owned()),
      stack: "GitHub Actions".to_owned(),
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
    diagram: Diagram::Flowchart(FlowchartDiagram {
      direction,
      groups,
      nodes,
      edges,
      legend,
    }),
    overrides: Overrides::default(),
  }
}

/// Computes the longest DAG path from `"trigger"` through `jobs` (preferring
/// deployment/release terminal nodes on ties) so the primary pipeline storyline
/// receives `EdgeKind::Main`.
fn compute_critical_path_edges(
  jobs: &[GhaJob],
  idx_by_raw: &HashMap<&str, usize>,
) -> HashSet<(String, String)> {
  let n = jobs.len();
  let mut best_len = vec![1usize; n];
  let mut prev: Vec<Option<usize>> = vec![None; n];

  // Process jobs in topological depth order.
  let mut order: Vec<usize> = (0..n).collect();
  order.sort_by_key(|&i| (jobs[i].depth, i));

  for &idx in &order {
    let mut best_parent: Option<(usize, usize)> = None;
    for need in &jobs[idx].needs {
      if let Some(&p) = idx_by_raw.get(need.as_str())
        && p != idx
      {
        let cand_len = best_len[p] + 1;
        if best_parent.is_none_or(|(bl, _)| cand_len > bl) {
          best_parent = Some((cand_len, p));
        }
      }
    }
    if let Some((len, p)) = best_parent {
      best_len[idx] = len;
      prev[idx] = Some(p);
    }
  }

  let terminal = (0..n).max_by_key(|&i| {
    (
      best_len[i],
      usize::from(jobs[i].is_deploy),
      usize::from(jobs[i].environment.is_some()),
    )
  });
  let mut out = HashSet::new();
  let mut cur = terminal;
  let mut guard = 0usize;
  while let Some(idx) = cur {
    guard += 1;
    if guard > n + 1 {
      break;
    }
    if let Some(p) = prev[idx] {
      out.insert((jobs[p].node_id.clone(), jobs[idx].node_id.clone()));
      cur = Some(p);
    } else {
      out.insert(("trigger".to_owned(), jobs[idx].node_id.clone()));
      break;
    }
  }
  out
}

/// Computes the transitive ancestor set for every job in the `needs:` DAG so
/// visual edges can apply transitive reduction without altering reachability.
fn compute_dag_ancestors(
  jobs: &[GhaJob],
  idx_by_raw: &HashMap<&str, usize>,
) -> Vec<HashSet<usize>> {
  let n = jobs.len();
  let mut order: Vec<usize> = (0..n).collect();
  order.sort_by_key(|&i| (jobs[i].depth, i));

  let mut ancestors: Vec<HashSet<usize>> = vec![HashSet::new(); n];
  for &idx in &order {
    let mut set = HashSet::new();
    for need in &jobs[idx].needs {
      if let Some(&p) = idx_by_raw.get(need.as_str())
        && p != idx
      {
        set.insert(p);
        for &anc in &ancestors[p] {
          if anc != idx {
            set.insert(anc);
          }
        }
      }
    }
    ancestors[idx] = set;
  }
  ancestors
}

fn format_trigger_node_label(triggers: &[GhaTrigger]) -> String {
  if triggers.is_empty() {
    return "on: manual".to_owned();
  }
  let names: Vec<&str> = triggers.iter().take(3).map(|t| t.event.as_str()).collect();
  let suffix = if triggers.len() > 3 {
    format!(" +{}", triggers.len() - 3)
  } else {
    String::new()
  };
  format!("on: {}{suffix}", names.join(" / "))
}

fn format_trigger_node_subtitle(triggers: &[GhaTrigger]) -> Option<String> {
  let details: Vec<String> = triggers
    .iter()
    .filter_map(|t| t.detail.as_ref().map(|d| format!("{} ({d})", t.event)))
    .take(2)
    .collect();
  if details.is_empty() {
    None
  } else {
    Some(truncate_ellipsis(&details.join(" · "), 38))
  }
}

fn format_job_subtitle(job: &GhaJob) -> Option<String> {
  let mut parts: Vec<String> = Vec::new();
  if let Some(env) = &job.environment {
    parts.push(format!("env: {env}"));
  }
  if let Some(matrix) = &job.matrix_summary {
    parts.push(matrix.clone());
  } else if let Some(uses) = &job.reusable_uses {
    let short = uses.rsplit('/').next().unwrap_or(uses);
    parts.push(format!("uses: {short}"));
  } else if let Some(runner) = &job.runs_on {
    let compact_runner = if runner.contains("${{") {
      "matrix runner".to_owned()
    } else {
      runner.clone()
    };
    parts.push(compact_runner);
  }
  if let Some(first_action) = job.key_actions.first()
    && parts.len() < 2
  {
    let short_act = first_action.rsplit('/').next().unwrap_or(first_action);
    parts.push(short_act.to_owned());
  } else if job.step_count > 0 && parts.len() < 2 {
    let word = if job.step_count == 1 { "step" } else { "steps" };
    parts.push(format!("{} {word}", job.step_count));
  }
  if parts.is_empty() {
    None
  } else {
    Some(truncate_ellipsis(&parts.join(" · "), 34))
  }
}

fn compact_if_expr(raw: &str) -> String {
  let cleaned = raw
    .trim()
    .trim_start_matches("${{")
    .trim_end_matches("}}")
    .trim()
    .replace("github.ref == 'refs/heads/", "branch == ")
    .replace("github.event_name == ", "event == ")
    .replace("startsWith(github.ref, 'refs/tags/", "tag ")
    .replace(['\'', ')'], "");
  truncate_ellipsis(&format!("if: {cleaned}"), 24)
}

fn truncate_ellipsis(s: &str, max_chars: usize) -> String {
  if s.chars().count() <= max_chars {
    return s.to_owned();
  }
  let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
  format!("{head}…")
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

  const RELEASE_FLOW_YML: &str = include_str!("../../../../fixtures/gha/ci-cd-release.yml");

  #[test]
  fn looks_like_gha_detects_workflows_without_false_positives() {
    assert!(looks_like_gha_workflow(RELEASE_FLOW_YML));
    assert!(looks_like_gha_workflow(
      "name: CI\non: [push, pull_request]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo ok\n"
    ));
    assert!(!looks_like_gha_workflow("openapi: 3.1.0\npaths: {}"));
    assert!(!looks_like_gha_workflow(
      "services:\n  api:\n    image: nginx\n"
    ));
    assert!(!looks_like_gha_workflow(
      "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: api\n"
    ));
    assert!(!looks_like_gha_workflow(
      "version: \"1.0\"\nmeta:\n  title: Demo\ndiagram:\n  kind: arch\n"
    ));
  }

  #[test]
  fn imports_golden_ci_cd_workflow_with_zero_warnings_and_zero_crossings() {
    let opts = ImportOptions {
      enhance: true,
      ..ImportOptions::default()
    };
    let res = import_gha(RELEASE_FLOW_YML, &opts).expect("import golden gha");
    assert_eq!(res.source_format, SourceFormat::GitHubActions);
    assert_eq!(res.document.kind(), DiagramKind::Flowchart);

    let Diagram::Flowchart(ref flow) = res.document.diagram else {
      panic!("expected flowchart");
    };
    assert!(flow.nodes.iter().any(|n| n.id == "trigger"));
    assert!(flow.nodes.iter().any(
      |n| n.id == "test_matrix" && n.subtitle.as_deref().is_some_and(|s| s.contains("matrix"))
    ));
    assert!(flow.nodes.iter().any(|n| {
      n.id == "deploy_production"
        && n
          .subtitle
          .as_deref()
          .is_some_and(|s| s.contains("production"))
    }));
    assert!(flow.edges.iter().any(|e| e.kind == EdgeKind::Main));

    let mut engine = Engine::bundled();
    let rendered = engine.render(&res.document).expect("render gha flowchart");
    assert!(
      rendered.report.ok && rendered.report.warning_count == 0,
      "expected zero lint errors & warnings: {:?}",
      rendered.report.diagnostics
    );
    assert_eq!(
      rendered.report.metrics.crossings,
      Some(0),
      "expected 0 crossings on golden CI/CD flowchart"
    );
    assert!(!rendered.svg.contains("<foreignObject"));

    // Dogfood SpecDraw's own real CI, Pages, and 14-job Release workflows!
    for (name, raw) in [
      (
        "ci.yml",
        include_str!("../../../../.github/workflows/ci.yml"),
      ),
      (
        "pages.yml",
        include_str!("../../../../.github/workflows/pages.yml"),
      ),
      (
        "release.yml",
        include_str!("../../../../.github/workflows/release.yml"),
      ),
    ] {
      assert!(
        looks_like_gha_workflow(raw),
        "{name} should be detected as gha"
      );
      let wf_res = import_gha(raw, &opts).expect("import own workflow");
      let wf_render = engine
        .render(&wf_res.document)
        .expect("render own workflow");
      assert!(
        wf_render.report.ok && wf_render.report.warning_count == 0,
        "workflow {name} had lint issues: {:?}",
        wf_render.report.diagnostics
      );
      assert!(!wf_render.svg.contains("<foreignObject"));
    }
  }

  #[test]
  fn breaking_diff_flags_removed_needs_gate_and_removed_environment_red_to_green() {
    let base_doc = import_gha(RELEASE_FLOW_YML, &ImportOptions::default())
      .expect("base")
      .document;

    // RED 1: Dropping `security-audit` from `build-artifacts` `needs:` must be breaking.
    let dropped_need = RELEASE_FLOW_YML.replace(
      "needs: [lint, test-matrix, security-audit]",
      "needs: [lint, test-matrix]",
    );
    let dropped_doc = import_gha(&dropped_need, &ImportOptions::default())
      .expect("dropped need")
      .document;
    let mut diff_need = diff_documents(&base_doc, &dropped_doc);
    augment_any_source_diff(
      SourceFormat::GitHubActions,
      RELEASE_FLOW_YML,
      &dropped_need,
      &mut diff_need,
    );
    assert!(diff_need.has_breaking);
    assert!(
      diff_need
        .nodes
        .modified
        .iter()
        .flat_map(|m| m.changes.iter())
        .any(|c| c.field == "gha.job.needs.security-audit" && c.breaking)
    );

    // RED 2: Removing `environment: staging` protection gate must be breaking.
    let dropped_env = RELEASE_FLOW_YML.replace("    environment: staging\n", "");
    let env_doc = import_gha(&dropped_env, &ImportOptions::default())
      .expect("dropped env")
      .document;
    let mut diff_env = diff_documents(&base_doc, &env_doc);
    augment_any_source_diff(
      SourceFormat::GitHubActions,
      RELEASE_FLOW_YML,
      &dropped_env,
      &mut diff_env,
    );
    assert!(diff_env.has_breaking);
    assert!(
      diff_env
        .nodes
        .modified
        .iter()
        .flat_map(|m| m.changes.iter())
        .any(|c| c.field == "gha.job.environment" && c.breaking)
    );

    // GREEN: Adding an extra matrix OS entry is additive and non-breaking.
    let expanded_matrix = RELEASE_FLOW_YML.replace(
      "os: [ubuntu-latest, macos-15, windows-latest]",
      "os: [ubuntu-latest, macos-15, macos-14, windows-latest]",
    );
    let exp_doc = import_gha(&expanded_matrix, &ImportOptions::default())
      .expect("expanded")
      .document;
    let mut diff_add = diff_documents(&base_doc, &exp_doc);
    augment_any_source_diff(
      SourceFormat::GitHubActions,
      RELEASE_FLOW_YML,
      &expanded_matrix,
      &mut diff_add,
    );
    assert!(
      !diff_add.has_breaking,
      "expanding test matrix must NOT be breaking: {:?}",
      diff_add.nodes.modified
    );
  }
}
