//! Git-native multi-source architecture diff engine (`specdraw diff --git <RANGE>`).
//!
//! Reads base and head snapshots directly from the Git object database (or working
//! tree for single-ref comparisons), detects changed `.specdraw.{yaml,json}` files
//! alongside external architecture sources (`.sql`, `schema.prisma`, Docker Compose,
//! `openapi.yaml`, `Cargo.toml`, `.mmd`), deterministically normalizes each pair to
//! SpecDraw IR v0.1, computes [`DiagramDiff`]s, and renders optional three-tone
//! highlighted pure SVGs (zero `<foreignObject>`).

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use specdraw_core::diff::{
  DiagramDiff, augment_any_source_diff, diff_added_document, diff_documents, diff_removed_document,
  render_diff_svg,
};
use specdraw_core::import::{
  ImportOptions, ImportTargetKind, SourceFormat, import_any_source, looks_like_gha_workflow,
  looks_like_k8s_manifest, looks_like_terraform,
};
use specdraw_core::ir::{Document, ThemePreset};
use specdraw_core::render::Engine;
use specdraw_core::rules::{RulesConfig, RulesReport, check_rules};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiffOutputFormat {
  Text,
  Markdown,
  Json,
}

impl DiffOutputFormat {
  pub(crate) fn parse(raw: &str) -> Option<Self> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "text" | "plain" => Some(Self::Text),
      "markdown" | "md" => Some(Self::Markdown),
      "json" => Some(Self::Json),
      _ => None,
    }
  }
}

#[derive(Debug, Clone)]
pub(crate) struct GitDiffOptions {
  pub range: String,
  pub repo_dir: Option<PathBuf>,
  pub path_filters: Vec<String>,
  pub from_fmt: Option<Option<SourceFormat>>,
  pub target_kind: ImportTargetKind,
  pub render_svg_file: Option<PathBuf>,
  pub render_svg_dir: Option<PathBuf>,
  pub theme: Option<ThemePreset>,
  pub rules_config: Option<RulesConfig>,
  pub strict_rules: bool,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct RenderedSvgMeta {
  pub path: String,
  pub width: u32,
  pub height: u32,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct GitFileDiffEntry {
  pub path: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub old_path: Option<String>,
  pub git_status: String,
  pub source_kind: String,
  pub status: String,
  pub has_changes: bool,
  pub has_breaking: bool,
  #[serde(default, skip_serializing_if = "is_false")]
  pub has_rule_violations: bool,
  #[serde(default, skip_serializing_if = "is_zero")]
  pub rule_violation_count: usize,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub diff: Option<DiagramDiff>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub rules_report: Option<RulesReport>,
  pub summary_text: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub rendered_svg: Option<RenderedSvgMeta>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub note: Option<String>,
}

fn is_false(b: &bool) -> bool {
  !*b
}

fn is_zero(n: &usize) -> bool {
  *n == 0
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct GitDiffReport {
  pub ok: bool,
  pub range: String,
  pub base_ref: String,
  pub head_ref: String,
  pub has_changes: bool,
  pub has_breaking: bool,
  pub has_rule_violations: bool,
  pub scanned_files: usize,
  pub changed_files: usize,
  pub breaking_files: usize,
  pub rule_violation_files: usize,
  pub total_added: usize,
  pub total_modified: usize,
  pub total_removed: usize,
  pub total_breaking: usize,
  pub total_rule_violations: usize,
  pub files: Vec<GitFileDiffEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceKind {
  SpecDrawIr,
  External(Option<SourceFormat>),
}

impl SourceKind {
  const fn label(self) -> &'static str {
    match self {
      Self::SpecDrawIr => "specdraw",
      Self::External(Some(fmt)) => fmt.as_str(),
      Self::External(None) => "auto",
    }
  }
}

#[derive(Debug, Clone)]
struct GitChangedPath {
  status_code: String,
  old_path: Option<String>,
  path: String,
}

#[derive(Debug, Clone)]
struct ResolvedGitRange {
  base_rev: String,
  head_rev: Option<String>,
  base_label: String,
  head_label: String,
  diff_spec: Vec<String>,
}

fn run_git(repo_dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
  let out = Command::new("git")
    .arg("-C")
    .arg(repo_dir)
    .args(args)
    .output()
    .map_err(|e| format!("failed executing `git`: {e}"))?;
  if !out.status.success() {
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    return Err(if stderr.is_empty() {
      format!("git {:?} exited with {}", args, out.status)
    } else {
      format!("git {:?} failed: {stderr}", args)
    });
  }
  Ok(out.stdout)
}

fn run_git_utf8(repo_dir: &Path, args: &[&str]) -> Result<String, String> {
  let bytes = run_git(repo_dir, args)?;
  String::from_utf8(bytes).map_err(|e| format!("git output was not valid UTF-8: {e}"))
}

fn resolve_repo_root(start_dir: &Path) -> Result<PathBuf, String> {
  let raw = run_git_utf8(start_dir, &["rev-parse", "--show-toplevel"])?;
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Err("failed resolving Git repository root".to_owned());
  }
  Ok(PathBuf::from(trimmed))
}

fn verify_rev(repo_root: &Path, rev: &str) -> Result<String, String> {
  let spec = format!("{rev}^{{commit}}");
  let out = run_git_utf8(repo_root, &["rev-parse", "--verify", &spec])
    .map_err(|_| format!("invalid Git revision '{rev}'"))?;
  Ok(out.trim().to_owned())
}

fn resolve_git_range(repo_root: &Path, range: &str) -> Result<ResolvedGitRange, String> {
  let trimmed = range.trim();
  if trimmed.is_empty() {
    return Err("--git requires a non-empty revision range (e.g. main..HEAD)".to_owned());
  }

  if let Some((base_raw, head_raw)) = trimmed.split_once("...") {
    let base_label = if base_raw.trim().is_empty() {
      "HEAD"
    } else {
      base_raw.trim()
    };
    let head_label = if head_raw.trim().is_empty() {
      "HEAD"
    } else {
      head_raw.trim()
    };
    let base_commit = verify_rev(repo_root, base_label)?;
    let head_commit = verify_rev(repo_root, head_label)?;
    let merge_base = run_git_utf8(repo_root, &["merge-base", &base_commit, &head_commit])
      .map(|s| s.trim().to_owned())
      .unwrap_or_else(|_| base_commit.clone());
    return Ok(ResolvedGitRange {
      base_rev: merge_base.clone(),
      head_rev: Some(head_commit.clone()),
      base_label: base_label.to_owned(),
      head_label: head_label.to_owned(),
      diff_spec: vec![format!("{merge_base}..{head_commit}")],
    });
  }

  if let Some((base_raw, head_raw)) = trimmed.split_once("..") {
    let base_label = if base_raw.trim().is_empty() {
      "HEAD"
    } else {
      base_raw.trim()
    };
    let head_label = if head_raw.trim().is_empty() {
      "HEAD"
    } else {
      head_raw.trim()
    };
    let base_commit = verify_rev(repo_root, base_label)?;
    let head_commit = verify_rev(repo_root, head_label)?;
    return Ok(ResolvedGitRange {
      base_rev: base_commit.clone(),
      head_rev: Some(head_commit.clone()),
      base_label: base_label.to_owned(),
      head_label: head_label.to_owned(),
      diff_spec: vec![format!("{base_commit}..{head_commit}")],
    });
  }

  // Single revision compares `<rev>` against current working tree.
  let base_commit = verify_rev(repo_root, trimmed)?;
  Ok(ResolvedGitRange {
    base_rev: base_commit.clone(),
    head_rev: None,
    base_label: trimmed.to_owned(),
    head_label: "WORKTREE".to_owned(),
    diff_spec: vec![base_commit],
  })
}

fn list_changed_paths(
  repo_root: &Path,
  resolved: &ResolvedGitRange,
  path_filters: &[String],
) -> Result<Vec<GitChangedPath>, String> {
  let mut args: Vec<&str> = vec!["diff", "--name-status", "-z", "--find-renames"];
  for s in &resolved.diff_spec {
    args.push(s.as_str());
  }
  if !path_filters.is_empty() {
    args.push("--");
    for p in path_filters {
      args.push(p.as_str());
    }
  }

  let raw = run_git(repo_root, &args)?;
  parse_nul_name_status(&raw)
}

fn parse_nul_name_status(raw: &[u8]) -> Result<Vec<GitChangedPath>, String> {
  let mut entries = Vec::new();
  let mut parts = raw.split(|&b| b == 0).peekable();

  while let Some(status_bytes) = parts.next() {
    if status_bytes.is_empty() {
      continue;
    }
    let status_code = String::from_utf8_lossy(status_bytes).into_owned();
    let kind_ch = status_code.chars().next().unwrap_or('?');
    if matches!(kind_ch, 'R' | 'C') {
      let old_bytes = parts
        .next()
        .ok_or_else(|| format!("malformed git diff -z output after '{status_code}'"))?;
      let new_bytes = parts
        .next()
        .ok_or_else(|| format!("malformed git diff -z output after '{status_code}'"))?;
      entries.push(GitChangedPath {
        status_code,
        old_path: Some(String::from_utf8_lossy(old_bytes).into_owned()),
        path: String::from_utf8_lossy(new_bytes).into_owned(),
      });
    } else {
      let path_bytes = parts
        .next()
        .ok_or_else(|| format!("malformed git diff -z output after '{status_code}'"))?;
      entries.push(GitChangedPath {
        status_code,
        old_path: None,
        path: String::from_utf8_lossy(path_bytes).into_owned(),
      });
    }
  }
  Ok(entries)
}

fn read_git_blob(repo_root: &Path, rev: &str, rel_path: &str) -> Result<String, String> {
  let spec = format!("{rev}:{rel_path}");
  run_git_utf8(repo_root, &["show", &spec])
}

fn read_head_snapshot(
  repo_root: &Path,
  head_rev: Option<&str>,
  rel_path: &str,
) -> Result<String, String> {
  match head_rev {
    Some(rev) => read_git_blob(repo_root, rev, rel_path),
    None => fs::read_to_string(repo_root.join(rel_path))
      .map_err(|e| format!("failed reading working-tree file '{rel_path}': {e}")),
  }
}

fn is_specdraw_ir_path(lower: &str) -> bool {
  lower.ends_with(".specdraw.yaml")
    || lower.ends_with(".specdraw.yml")
    || lower.ends_with(".specdraw.json")
    || lower.ends_with(".specdraw")
}

fn is_ignored_external_dir(lower: &str) -> bool {
  lower.starts_with(".github/")
    || lower.contains("/.github/")
    || lower.starts_with("node_modules/")
    || lower.contains("/node_modules/")
    || lower.starts_with("target/")
    || lower.contains("/target/")
}

fn is_compose_filename(file_name_lower: &str) -> bool {
  matches!(
    file_name_lower,
    "compose.yml" | "compose.yaml" | "docker-compose.yml" | "docker-compose.yaml"
  ) || file_name_lower.starts_with("docker-compose.")
    && (file_name_lower.ends_with(".yml") || file_name_lower.ends_with(".yaml"))
    || file_name_lower.ends_with(".compose.yml")
    || file_name_lower.ends_with(".compose.yaml")
}

fn looks_like_openapi(sample: &str) -> bool {
  let head: String = sample.chars().take(1_200).collect();
  head.lines().any(|line| {
    let trimmed = line.trim_start();
    trimmed.starts_with("openapi:")
      || trimmed.starts_with("\"openapi\"")
      || trimmed.starts_with("'openapi'")
  })
}

fn looks_like_sql_ddl(sample: &str) -> bool {
  sample.to_ascii_lowercase().contains("create table")
}

fn looks_like_prisma(sample: &str) -> bool {
  sample.lines().any(|l| l.trim_start().starts_with("model "))
}

fn detect_source_kind(
  rel_path: &str,
  sample_content: &str,
  explicit_from: Option<Option<SourceFormat>>,
) -> Option<SourceKind> {
  let lower = rel_path.to_ascii_lowercase();
  if is_specdraw_ir_path(&lower) {
    return Some(SourceKind::SpecDrawIr);
  }
  if let Some(fmt) = explicit_from {
    return Some(SourceKind::External(fmt));
  }
  if (lower.starts_with(".github/workflows/") || lower.contains("/.github/workflows/"))
    && (lower.ends_with(".yml") || lower.ends_with(".yaml"))
  {
    return looks_like_gha_workflow(sample_content)
      .then_some(SourceKind::External(Some(SourceFormat::GitHubActions)));
  }
  if is_ignored_external_dir(&lower) {
    return None;
  }

  let file_name = Path::new(&lower)
    .file_name()
    .and_then(|n| n.to_str())
    .unwrap_or("");

  if lower.ends_with(".sql") || lower.ends_with(".ddl") {
    return looks_like_sql_ddl(sample_content)
      .then_some(SourceKind::External(Some(SourceFormat::Sql)));
  }
  if lower.ends_with(".prisma") {
    return looks_like_prisma(sample_content)
      .then_some(SourceKind::External(Some(SourceFormat::Prisma)));
  }
  if is_compose_filename(file_name) {
    return Some(SourceKind::External(Some(SourceFormat::Compose)));
  }
  if file_name == "cargo.toml" {
    return Some(SourceKind::External(Some(SourceFormat::Cargo)));
  }
  if lower.ends_with(".mmd") || lower.ends_with(".mermaid") {
    return Some(SourceKind::External(Some(SourceFormat::Mermaid)));
  }
  if lower.ends_with(".proto") {
    return Some(SourceKind::External(Some(SourceFormat::Protobuf)));
  }
  if lower.ends_with(".graphql") || lower.ends_with(".gql") || lower.ends_with(".graphqls") {
    return Some(SourceKind::External(Some(SourceFormat::GraphQl)));
  }
  if lower.ends_with(".tf") || lower.ends_with(".tofu") || lower.ends_with(".tf.json") {
    return looks_like_terraform(sample_content)
      .then_some(SourceKind::External(Some(SourceFormat::Terraform)));
  }
  if lower.ends_with(".yaml") || lower.ends_with(".yml") || lower.ends_with(".json") {
    if looks_like_k8s_manifest(sample_content) {
      return Some(SourceKind::External(Some(SourceFormat::Kubernetes)));
    }
    if looks_like_gha_workflow(sample_content) {
      return Some(SourceKind::External(Some(SourceFormat::GitHubActions)));
    }
    let name_hint = file_name.contains("openapi") || file_name.contains("swagger");
    if (name_hint || looks_like_openapi(sample_content)) && looks_like_openapi(sample_content) {
      return Some(SourceKind::External(Some(SourceFormat::OpenApi)));
    }
  }
  None
}

fn parse_snapshot_to_doc(
  kind: SourceKind,
  raw: &str,
  rel_path: &str,
  target_kind: ImportTargetKind,
) -> Result<(Document, Option<SourceFormat>), String> {
  match kind {
    SourceKind::SpecDrawIr => Document::parse(raw)
      .map(|doc| (doc, None))
      .map_err(|e| format!("failed parsing IR '{rel_path}': {e}")),
    SourceKind::External(from) => {
      let opts = ImportOptions {
        source_name: Some(rel_path.to_owned()),
        target_kind,
        ..ImportOptions::default()
      };
      let imported = import_any_source(raw, from, &opts)
        .map_err(|e| format!("failed importing '{rel_path}': {e}"))?;
      Ok((imported.document, Some(imported.source_format)))
    }
  }
}

fn sanitize_svg_filename(rel_path: &str) -> String {
  let mut out = String::with_capacity(rel_path.len() + 10);
  for ch in rel_path.chars() {
    if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
      out.push(ch);
    } else {
      out.push('_');
    }
  }
  let trimmed = out.trim_matches('_');
  let stem = if trimmed.is_empty() {
    "diagram"
  } else {
    trimmed
  };
  format!("{stem}.diff.svg")
}

/// Executes `specdraw diff --git <RANGE>` and returns the structured report.
pub(crate) fn run_git_diff(
  opts: &GitDiffOptions,
  mut engine_factory: impl FnMut() -> Result<Engine, String>,
) -> Result<GitDiffReport, String> {
  let start_dir = opts.repo_dir.clone().unwrap_or_else(|| PathBuf::from("."));
  let repo_root = resolve_repo_root(&start_dir)?;
  let resolved = resolve_git_range(&repo_root, &opts.range)?;
  let changed_paths = list_changed_paths(&repo_root, &resolved, &opts.path_filters)?;

  let mut engine: Option<Engine> = None;
  let mut entries: Vec<GitFileDiffEntry> = Vec::new();
  let mut pending_svgs: Vec<(usize, Document, DiagramDiff)> = Vec::new();

  for item in changed_paths {
    let status_ch = item.status_code.chars().next().unwrap_or('?');
    let old_rel = item.old_path.as_deref().unwrap_or(item.path.as_str());

    let (old_raw, new_raw) = match status_ch {
      'A' => {
        let Ok(new_text) = read_head_snapshot(&repo_root, resolved.head_rev.as_deref(), &item.path)
        else {
          continue;
        };
        (None, Some(new_text))
      }
      'D' => {
        let Ok(old_text) = read_git_blob(&repo_root, &resolved.base_rev, old_rel) else {
          continue;
        };
        (Some(old_text), None)
      }
      'M' | 'R' | 'C' | 'T' => {
        let old_text = read_git_blob(&repo_root, &resolved.base_rev, old_rel).ok();
        let new_text =
          read_head_snapshot(&repo_root, resolved.head_rev.as_deref(), &item.path).ok();
        (old_text, new_text)
      }
      _ => continue,
    };

    let sample = new_raw
      .as_deref()
      .or(old_raw.as_deref())
      .unwrap_or_default();
    let Some(source_kind) = detect_source_kind(&item.path, sample, opts.from_fmt) else {
      continue;
    };

    match (old_raw, new_raw) {
      (Some(old_text), Some(new_text)) => {
        let (old_doc, old_fmt) =
          parse_snapshot_to_doc(source_kind, &old_text, old_rel, opts.target_kind)?;
        let (new_doc, new_fmt) =
          parse_snapshot_to_doc(source_kind, &new_text, &item.path, opts.target_kind)?;
        let mut diff = diff_documents(&old_doc, &new_doc);
        if let Some(src_fmt) = new_fmt.or(old_fmt) {
          augment_any_source_diff(src_fmt, &old_text, &new_text, &mut diff);
        }
        let summary_text = diff.format_text();
        let has_changes = diff.has_changes;
        let has_breaking = diff.has_breaking;
        let rules_report = opts
          .rules_config
          .as_ref()
          .filter(|r| !r.is_empty())
          .map(|r| check_rules(&new_doc, r));
        let (has_rule_violations, rule_violation_count) = match &rules_report {
          Some(rr) => (
            !rr.passed(opts.strict_rules),
            if opts.strict_rules {
              rr.error_count + rr.warning_count
            } else {
              rr.error_count
            },
          ),
          None => (false, 0),
        };
        let idx = entries.len();
        entries.push(GitFileDiffEntry {
          path: item.path.clone(),
          old_path: item.old_path.clone(),
          git_status: item.status_code.clone(),
          source_kind: source_kind.label().to_owned(),
          status: if has_changes {
            "changed".to_owned()
          } else {
            "unchanged".to_owned()
          },
          has_changes,
          has_breaking,
          has_rule_violations,
          rule_violation_count,
          diff: Some(diff.clone()),
          rules_report,
          summary_text,
          rendered_svg: None,
          note: (!has_changes).then(|| {
            "Formatting or visual overrides changed with zero semantic architecture delta."
              .to_owned()
          }),
        });
        if has_changes {
          pending_svgs.push((idx, new_doc, diff));
        }
      }
      (None, Some(new_text)) => {
        let (new_doc, _) =
          parse_snapshot_to_doc(source_kind, &new_text, &item.path, opts.target_kind)?;
        let diff = diff_added_document(&new_doc);
        let summary_text = diff.format_text();
        let has_changes = diff.has_changes;
        let rules_report = opts
          .rules_config
          .as_ref()
          .filter(|r| !r.is_empty())
          .map(|r| check_rules(&new_doc, r));
        let (has_rule_violations, rule_violation_count) = match &rules_report {
          Some(rr) => (
            !rr.passed(opts.strict_rules),
            if opts.strict_rules {
              rr.error_count + rr.warning_count
            } else {
              rr.error_count
            },
          ),
          None => (false, 0),
        };
        let idx = entries.len();
        entries.push(GitFileDiffEntry {
          path: item.path.clone(),
          old_path: None,
          git_status: item.status_code.clone(),
          source_kind: source_kind.label().to_owned(),
          status: "added_file".to_owned(),
          has_changes,
          has_breaking: false,
          has_rule_violations,
          rule_violation_count,
          diff: Some(diff.clone()),
          rules_report,
          summary_text,
          rendered_svg: None,
          note: Some("New architecture source added in range.".to_owned()),
        });
        if has_changes {
          pending_svgs.push((idx, new_doc, diff));
        }
      }
      (Some(old_text), None) => {
        let (old_doc, _) =
          parse_snapshot_to_doc(source_kind, &old_text, old_rel, opts.target_kind)?;
        let diff = diff_removed_document(&old_doc);
        let summary_text = diff.format_text();
        entries.push(GitFileDiffEntry {
          path: item.path.clone(),
          old_path: item.old_path.clone(),
          git_status: item.status_code.clone(),
          source_kind: source_kind.label().to_owned(),
          status: "removed_file".to_owned(),
          has_changes: true,
          has_breaking: true,
          has_rule_violations: false,
          rule_violation_count: 0,
          diff: Some(diff),
          rules_report: None,
          summary_text,
          rendered_svg: None,
          note: Some("Architecture source deleted in range [BREAKING].".to_owned()),
        });
      }
      (None, None) => {}
    }
  }

  // Render three-tone highlighted SVGs if requested.
  if (opts.render_svg_dir.is_some() || opts.render_svg_file.is_some()) && !pending_svgs.is_empty() {
    if opts.render_svg_dir.is_none() && opts.render_svg_file.is_some() && pending_svgs.len() > 1 {
      return Err(format!(
        "--render-svg targets a single file, but {} architecture files changed; use --render-svg-dir <DIR> instead",
        pending_svgs.len()
      ));
    }

    let eng = match engine.as_mut() {
      Some(e) => e,
      None => {
        engine = Some(engine_factory()?);
        engine
          .as_mut()
          .ok_or_else(|| "failed initializing render engine".to_owned())?
      }
    };

    for (entry_idx, new_doc, diff) in pending_svgs {
      let target_path = if let Some(dir) = &opts.render_svg_dir {
        dir.join(sanitize_svg_filename(&entries[entry_idx].path))
      } else if let Some(single) = &opts.render_svg_file {
        single.clone()
      } else {
        continue;
      };

      let rendered = render_diff_svg(eng, &new_doc, &diff, opts.theme).map_err(|e| {
        format!(
          "failed rendering diff SVG for '{}': {e}",
          entries[entry_idx].path
        )
      })?;
      if let Some(parent) = target_path.parent()
        && !parent.as_os_str().is_empty()
      {
        fs::create_dir_all(parent)
          .map_err(|e| format!("failed creating output dir '{}': {e}", parent.display()))?;
      }
      fs::write(&target_path, rendered.svg.as_bytes())
        .map_err(|e| format!("failed writing '{}': {e}", target_path.display()))?;
      entries[entry_idx].rendered_svg = Some(RenderedSvgMeta {
        path: target_path.display().to_string(),
        width: rendered.width,
        height: rendered.height,
      });
    }
  }

  let scanned_files = entries.len();
  let mut changed_files = 0usize;
  let mut breaking_files = 0usize;
  let mut rule_violation_files = 0usize;
  let mut total_added = 0usize;
  let mut total_modified = 0usize;
  let mut total_removed = 0usize;
  let mut total_breaking = 0usize;
  let mut total_rule_violations = 0usize;

  for entry in &entries {
    if entry.has_changes {
      changed_files += 1;
    }
    if entry.has_breaking {
      breaking_files += 1;
    }
    if entry.has_rule_violations {
      rule_violation_files += 1;
      total_rule_violations += entry.rule_violation_count;
    }
    if let Some(d) = &entry.diff {
      total_added += d.counts.total_added();
      total_modified += d.counts.total_modified();
      total_removed += d.counts.total_removed();
      total_breaking += d.counts.breaking_changes;
    }
  }

  Ok(GitDiffReport {
    ok: rule_violation_files == 0,
    range: opts.range.clone(),
    base_ref: resolved.base_label,
    head_ref: resolved.head_label,
    has_changes: changed_files > 0,
    has_breaking: breaking_files > 0,
    has_rule_violations: rule_violation_files > 0,
    scanned_files,
    changed_files,
    breaking_files,
    rule_violation_files,
    total_added,
    total_modified,
    total_removed,
    total_breaking,
    total_rule_violations,
    files: entries,
  })
}

impl GitDiffReport {
  /// Formats a concise terminal report across all scanned architecture sources.
  #[must_use]
  pub(crate) fn format_text(&self) -> String {
    let mut out = String::new();
    if !self.has_changes {
      let _ = writeln!(
        out,
        "No semantic architecture changes in Git range '{}' ({} file(s) scanned).",
        self.range, self.scanned_files
      );
      return out;
    }

    let brk = if self.has_breaking {
      format!(" [BREAKING: {}]", self.total_breaking)
    } else {
      String::new()
    };
    let _ = writeln!(
      out,
      "SpecDraw Git Architecture Diff ({}): {} changed file(s), +{} added, ~{} modified, -{} removed{brk}",
      self.range, self.changed_files, self.total_added, self.total_modified, self.total_removed
    );

    for entry in &self.files {
      if !entry.has_changes && !entry.has_rule_violations {
        continue;
      }
      let _ = writeln!(
        out,
        "\n=== {} [{} | {}] ===",
        entry.path, entry.source_kind, entry.status
      );
      if entry.has_changes {
        out.push_str(&entry.summary_text);
      }
      if let Some(rr) = &entry.rules_report
        && !rr.violations.is_empty()
      {
        out.push_str(&rr.format_text());
      }
      if let Some(svg) = &entry.rendered_svg {
        let _ = writeln!(
          out,
          "Wrote highlighted diff SVG: {} ({}x{})",
          svg.path, svg.width, svg.height
        );
      }
    }
    out
  }

  /// Formats a GitHub-flavored Markdown report ready for PR comments and job summaries.
  #[must_use]
  pub(crate) fn format_markdown(&self) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "## SpecDraw Architecture Diff (`{}`)\n", self.range);

    if !self.has_changes && !self.has_rule_violations {
      let _ = writeln!(
        out,
        "No semantic architecture changes detected across {} scanned file(s).",
        self.scanned_files
      );
      return out;
    }

    if self.has_breaking {
      let _ = writeln!(
        out,
        "> [!WARNING]\n> **{} breaking architecture change(s)** detected across **{}** file(s) (removed services, tables, columns, endpoints, or public members).\n",
        self.total_breaking, self.breaking_files
      );
    }

    if self.has_rule_violations {
      let _ = writeln!(
        out,
        "> [!CAUTION]\n> **{} architecture rule violation(s)** detected across **{}** file(s).\n",
        self.total_rule_violations, self.rule_violation_files
      );
    }

    let _ = writeln!(
      out,
      "**Summary:** {} file(s) changed · **+{}** added · **~{}** modified · **-{}** removed{}\n",
      self.changed_files,
      self.total_added,
      self.total_modified,
      self.total_removed,
      if self.has_breaking {
        format!(" · **{} breaking**", self.total_breaking)
      } else {
        String::new()
      }
    );

    out.push_str("| File | Source | Kind | +Added | ~Modified | -Removed | Breaking |\n");
    out.push_str("| :--- | :---: | :---: | :---: | :---: | :---: | :---: |\n");
    for entry in &self.files {
      if !entry.has_changes {
        continue;
      }
      let (kind_str, add, mod_n, rem, brk) = match &entry.diff {
        Some(d) => (
          d.new_kind.as_str(),
          d.counts.total_added(),
          d.counts.total_modified(),
          d.counts.total_removed(),
          d.counts.breaking_changes,
        ),
        None => ("-", 0, 0, 0, 0),
      };
      let brk_cell = if brk > 0 {
        format!("**YES ({brk})**")
      } else {
        "No".to_owned()
      };
      let _ = writeln!(
        out,
        "| `{}` | `{}` | `{}` | +{} | ~{} | -{} | {} |",
        entry.path, entry.source_kind, kind_str, add, mod_n, rem, brk_cell
      );
    }

    for entry in &self.files {
      if !entry.has_changes {
        continue;
      }
      let badge = if entry.has_breaking {
        " — BREAKING"
      } else {
        ""
      };
      let _ = writeln!(
        out,
        "\n<details>\n<summary><code>{}</code> ({}{})</summary>\n",
        entry.path, entry.source_kind, badge
      );
      if let Some(note) = &entry.note {
        let _ = writeln!(out, "_{note}_\n");
      }
      let safe_summary = entry.summary_text.replace("```", "` ` `");
      let _ = writeln!(out, "```text\n{}\n```", safe_summary.trim_end());
      if let Some(rr) = &entry.rules_report
        && !rr.violations.is_empty()
      {
        let _ = writeln!(out, "\n**Architecture Rule Violations:**\n");
        out.push_str(&rr.format_markdown());
      }
      if let Some(svg) = &entry.rendered_svg {
        let _ = writeln!(
          out,
          "\nVisual diff SVG: `{}` ({}x{})",
          svg.path, svg.width, svg.height
        );
      }
      out.push_str("\n</details>\n");
    }

    out
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn detects_all_supported_git_source_types_and_ignores_non_arch_files() {
    assert_eq!(
      detect_source_kind("docs/system.specdraw.yaml", "", None),
      Some(SourceKind::SpecDrawIr)
    );
    assert_eq!(
      detect_source_kind(
        "db/schema.sql",
        "CREATE TABLE users (id INT PRIMARY KEY);",
        None
      ),
      Some(SourceKind::External(Some(SourceFormat::Sql)))
    );
    assert_eq!(
      detect_source_kind("db/seed.sql", "INSERT INTO users VALUES (1);", None),
      None
    );
    assert_eq!(
      detect_source_kind(
        "prisma/schema.prisma",
        "model User {\n  id String @id\n}",
        None
      ),
      Some(SourceKind::External(Some(SourceFormat::Prisma)))
    );
    assert_eq!(
      detect_source_kind(
        "docker-compose.yml",
        "services:\n  api:\n    image: nginx",
        None
      ),
      Some(SourceKind::External(Some(SourceFormat::Compose)))
    );
    assert_eq!(
      detect_source_kind("Cargo.toml", "[package]\nname = \"demo\"", None),
      Some(SourceKind::External(Some(SourceFormat::Cargo)))
    );
    assert_eq!(
      detect_source_kind(
        "api/openapi.yaml",
        "openapi: 3.1.0\ninfo:\n  title: API",
        None
      ),
      Some(SourceKind::External(Some(SourceFormat::OpenApi)))
    );
    assert_eq!(
      detect_source_kind(
        "deploy/k8s/platform.yaml",
        "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: api\n",
        None
      ),
      Some(SourceKind::External(Some(SourceFormat::Kubernetes)))
    );
    assert_eq!(
      detect_source_kind("proto/orders.proto", "syntax = \"proto3\";\n", None),
      Some(SourceKind::External(Some(SourceFormat::Protobuf)))
    );
    assert_eq!(
      detect_source_kind("api/schema.graphql", "type Query { ok: Boolean }\n", None),
      Some(SourceKind::External(Some(SourceFormat::GraphQl)))
    );
    assert_eq!(
      detect_source_kind(
        "infra/main.tf",
        "resource \"aws_s3_bucket\" \"logs\" {\n  bucket = \"logs\"\n}\n",
        None
      ),
      Some(SourceKind::External(Some(SourceFormat::Terraform)))
    );
    assert_eq!(
      detect_source_kind(
        ".github/workflows/ci.yml",
        "name: CI\non: push\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - run: cargo test\n",
        None
      ),
      Some(SourceKind::External(Some(SourceFormat::GitHubActions)))
    );
    assert_eq!(
      detect_source_kind(".github/dependabot.yml", "version: 2\nupdates: []", None),
      None
    );
    assert_eq!(detect_source_kind("README.md", "# Hello", None), None);
  }

  #[test]
  fn parses_nul_delimited_git_name_status_including_renames() {
    let raw =
      b"M\0docs/arch.specdraw.yaml\0R100\0db/old.sql\0db/new.sql\0A\0prisma/schema.prisma\0";
    let parsed = parse_nul_name_status(raw).expect("parse git -z");
    assert_eq!(parsed.len(), 3);
    assert_eq!(parsed[0].status_code, "M");
    assert_eq!(parsed[0].path, "docs/arch.specdraw.yaml");
    assert_eq!(parsed[1].status_code, "R100");
    assert_eq!(parsed[1].old_path.as_deref(), Some("db/old.sql"));
    assert_eq!(parsed[1].path, "db/new.sql");
    assert_eq!(parsed[2].status_code, "A");
    assert_eq!(parsed[2].path, "prisma/schema.prisma");
  }

  #[test]
  fn git_diff_detects_k8s_service_removal_and_port_change_as_breaking() {
    let unique = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map(|d| d.as_nanos())
      .unwrap_or(0);
    let repo = std::env::temp_dir().join(format!("specdraw-git-k8s-test-{unique}"));
    let _ = fs::remove_dir_all(&repo);
    fs::create_dir_all(repo.join("k8s")).expect("mkdir k8s");

    let run_ok = |args: &[&str]| {
      run_git(&repo, args).unwrap_or_else(|e| panic!("git {:?} failed: {e}", args));
    };
    run_ok(&["init", "-b", "main"]);
    run_ok(&["config", "user.name", "SpecDraw Test"]);
    run_ok(&["config", "user.email", "test@specdraw.dev"]);

    let base_k8s = include_str!("../../../fixtures/k8s/cloud-ai-platform.k8s.yaml");
    fs::write(repo.join("k8s/platform.yaml"), base_k8s).expect("write base k8s");
    run_ok(&["add", "."]);
    run_ok(&["commit", "-m", "init k8s"]);

    // Commit 2: change `api-svc` port 80 -> 8081 (breaking port change).
    let changed_port = base_k8s.replacen(
      "port: 80\n      targetPort: 8080",
      "port: 8081\n      targetPort: 8080",
      1,
    );
    assert_ne!(changed_port, base_k8s);
    fs::write(repo.join("k8s/platform.yaml"), &changed_port).expect("write mutated k8s");
    run_ok(&["add", "."]);
    run_ok(&["commit", "-m", "change api-svc port"]);

    let report = run_git_diff(
      &GitDiffOptions {
        range: "HEAD~1..HEAD".to_owned(),
        repo_dir: Some(repo.clone()),
        path_filters: Vec::new(),
        from_fmt: None,
        target_kind: ImportTargetKind::Auto,
        render_svg_file: None,
        render_svg_dir: None,
        theme: None,
        rules_config: None,
        strict_rules: false,
      },
      || Ok(Engine::bundled()),
    )
    .expect("run k8s git diff");

    assert!(report.has_changes);
    assert!(
      report.has_breaking,
      "changing K8s service port must trigger breaking change in git diff: {report:?}"
    );
    assert_eq!(report.files.len(), 1);
    assert_eq!(report.files[0].source_kind, "k8s");
    assert!(report.files[0].summary_text.contains("k8s.port.http"));

    let _ = fs::remove_dir_all(&repo);
  }

  #[test]
  fn git_diff_detects_proto_graphql_and_openapi_breaking_contract_changes() {
    let unique = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map(|d| d.as_nanos())
      .unwrap_or(0);
    let repo = std::env::temp_dir().join(format!("specdraw-git-contracts-test-{unique}"));
    let _ = fs::remove_dir_all(&repo);
    fs::create_dir_all(repo.join("api")).expect("mkdir api");

    let run_ok = |args: &[&str]| {
      run_git(&repo, args).unwrap_or_else(|e| panic!("git {:?} failed: {e}", args));
    };
    run_ok(&["init", "-b", "main"]);
    run_ok(&["config", "user.name", "SpecDraw Test"]);
    run_ok(&["config", "user.email", "test@specdraw.dev"]);

    let base_proto = include_str!("../../../fixtures/proto/orders.proto");
    let base_gql = include_str!("../../../fixtures/graphql/commerce.graphql");
    let base_oapi = include_str!("../../../fixtures/openapi/commerce-api.yaml");
    fs::write(repo.join("api/orders.proto"), base_proto).expect("write proto");
    fs::write(repo.join("api/commerce.graphql"), base_gql).expect("write graphql");
    fs::write(repo.join("api/openapi.yaml"), base_oapi).expect("write openapi");
    run_ok(&["add", "."]);
    run_ok(&["commit", "-m", "init contracts"]);

    // Commit 2: remove RPC in proto, change field type in GraphQL, delete endpoint in OpenAPI.
    let mut_proto = base_proto.replace(
      "  rpc GetOrder(GetOrderRequest) returns (OrderResponse);\n",
      "",
    );
    let mut_gql = base_gql.replace("priceCents: Int!", "priceCents: Float!");
    let start_ep = base_oapi.find("  /v2/orders/{orderId}:").expect("ep start");
    let end_ep = base_oapi.find("  /v2/payments/authorize:").expect("ep end");
    let mut_oapi = format!("{}{}", &base_oapi[..start_ep], &base_oapi[end_ep..]);
    fs::write(repo.join("api/orders.proto"), &mut_proto).expect("write mut proto");
    fs::write(repo.join("api/commerce.graphql"), &mut_gql).expect("write mut gql");
    fs::write(repo.join("api/openapi.yaml"), &mut_oapi).expect("write mut openapi");
    run_ok(&["add", "."]);
    run_ok(&["commit", "-m", "breaking api contracts"]);

    let report = run_git_diff(
      &GitDiffOptions {
        range: "HEAD~1..HEAD".to_owned(),
        repo_dir: Some(repo.clone()),
        path_filters: Vec::new(),
        from_fmt: None,
        target_kind: ImportTargetKind::Auto,
        render_svg_file: None,
        render_svg_dir: None,
        theme: None,
        rules_config: None,
        strict_rules: false,
      },
      || Ok(Engine::bundled()),
    )
    .expect("run contract git diff");

    assert!(report.has_breaking);
    assert_eq!(report.files.len(), 3);
    assert_eq!(
      report.breaking_files, 3,
      "all 3 files must be breaking: {report:?}"
    );
    assert!(report.files.iter().any(|f| f.source_kind == "proto"
      && f.has_breaking
      && f.summary_text.contains("proto.rpc.GetOrder")));
    assert!(report.files.iter().any(|f| f.source_kind == "graphql"
      && f.has_breaking
      && f.summary_text.contains("graphql.field.priceCents")));
    assert!(report.files.iter().any(|f| {
      f.source_kind == "openapi"
        && f.has_breaking
        && f
          .summary_text
          .contains("openapi.endpoint.GET /v2/orders/{orderId}")
    }));

    let _ = fs::remove_dir_all(&repo);
  }

  #[test]
  fn git_diff_detects_terraform_stateful_deletion_and_sg_exposure_red_to_green() {
    let unique = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map(|d| d.as_nanos())
      .unwrap_or(0);
    let repo = std::env::temp_dir().join(format!("specdraw-git-tf-test-{unique}"));
    let _ = fs::remove_dir_all(&repo);
    fs::create_dir_all(repo.join("infra")).expect("create infra dir");

    let run_ok = |args: &[&str]| {
      let out = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(args)
        .output()
        .expect("run git");
      assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
      );
    };
    run_ok(&["init", "-b", "main"]);
    run_ok(&["config", "user.email", "ci@specdraw.dev"]);
    run_ok(&["config", "user.name", "SpecDraw CI"]);

    let base_tf = include_str!("../../../fixtures/terraform/aws-cloud-stack.tf");
    fs::write(repo.join("infra/main.tf"), base_tf).expect("write base tf");
    run_ok(&["add", "."]);
    run_ok(&["commit", "-m", "init terraform"]);

    // Commit 2 (RED): Delete stateful S3 bucket + expose SSH 22 publicly on api_sg.
    let breaking_tf = base_tf
      .replace(
        "resource \"aws_s3_bucket\" \"assets\" {\n  bucket = \"acme-prod-assets\"\n}\n",
        "",
      )
      .replace(
        "    cidr_blocks = [\"0.0.0.0/0\"]\n  }",
        "    cidr_blocks = [\"0.0.0.0/0\"]\n  }\n  ingress {\n    from_port   = 22\n    to_port     = 22\n    protocol    = \"tcp\"\n    cidr_blocks = [\"0.0.0.0/0\"]\n  }",
      );
    fs::write(repo.join("infra/main.tf"), &breaking_tf).expect("write breaking tf");
    run_ok(&["add", "."]);
    run_ok(&["commit", "-m", "breaking infra change"]);

    let svg_dir = repo.join("diff-svgs");
    let report = run_git_diff(
      &GitDiffOptions {
        range: "HEAD~1..HEAD".to_owned(),
        repo_dir: Some(repo.clone()),
        path_filters: Vec::new(),
        from_fmt: None,
        target_kind: ImportTargetKind::Auto,
        render_svg_file: None,
        render_svg_dir: Some(svg_dir.clone()),
        theme: Some(ThemePreset::EditorialLight),
        rules_config: None,
        strict_rules: false,
      },
      || Ok(Engine::bundled()),
    )
    .expect("run terraform git diff");

    assert!(report.has_changes);
    assert!(report.has_breaking, "expected breaking tf diff: {report:?}");
    assert_eq!(report.files.len(), 1);
    let entry = &report.files[0];
    assert_eq!(entry.source_kind, "terraform");
    assert!(entry.summary_text.contains("stateful resource deleted"));
    assert!(
      entry
        .summary_text
        .contains("terraform.security.public_ingress.tcp:22")
    );
    let svg_meta = entry.rendered_svg.as_ref().expect("rendered diff svg");
    let svg = fs::read_to_string(&svg_meta.path).expect("read diff svg");
    assert!(svg.contains("<svg") && !svg.contains("<foreignObject"));

    // Commit 3 (GREEN): Revert SSH exposure & harden 443 to internal CIDR -> non-breaking.
    let hardened_tf = breaking_tf
      .replace(
        "  ingress {\n    from_port   = 22\n    to_port     = 22\n    protocol    = \"tcp\"\n    cidr_blocks = [\"0.0.0.0/0\"]\n  }",
        "",
      )
      .replace("cidr_blocks = [\"0.0.0.0/0\"]", "cidr_blocks = [\"10.0.0.0/8\"]");
    fs::write(repo.join("infra/main.tf"), &hardened_tf).expect("write hardened tf");
    run_ok(&["add", "."]);
    run_ok(&["commit", "-m", "harden sg rules"]);

    let green_report = run_git_diff(
      &GitDiffOptions {
        range: "HEAD~1..HEAD".to_owned(),
        repo_dir: Some(repo.clone()),
        path_filters: Vec::new(),
        from_fmt: None,
        target_kind: ImportTargetKind::Auto,
        render_svg_file: None,
        render_svg_dir: None,
        theme: None,
        rules_config: None,
        strict_rules: false,
      },
      || Ok(Engine::bundled()),
    )
    .expect("run hardened tf git diff");
    assert!(green_report.has_changes);
    assert!(
      !green_report.has_breaking,
      "hardening SG must NOT be breaking: {green_report:?}"
    );

    let _ = fs::remove_dir_all(&repo);
  }

  #[test]
  fn git_diff_detects_gha_dropped_needs_gate_and_environment_as_breaking() {
    let unique = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map(|d| d.as_nanos())
      .unwrap_or(0);
    let repo = std::env::temp_dir().join(format!("specdraw-git-gha-test-{unique}"));
    let _ = fs::remove_dir_all(&repo);
    fs::create_dir_all(repo.join(".github/workflows")).expect("create workflows dir");

    let run_ok = |args: &[&str]| {
      let out = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(args)
        .output()
        .expect("run git");
      assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
      );
    };
    run_ok(&["init", "-b", "main"]);
    run_ok(&["config", "user.email", "ci@specdraw.dev"]);
    run_ok(&["config", "user.name", "SpecDraw CI"]);

    let base_yml = include_str!("../../../fixtures/gha/ci-cd-release.yml");
    fs::write(repo.join(".github/workflows/release.yml"), base_yml).expect("write base gha");
    run_ok(&["add", "."]);
    run_ok(&["commit", "-m", "init workflow"]);

    // Commit 2 (RED): Drop security-audit from build-artifacts `needs:` and remove staging environment.
    let breaking_yml = base_yml
      .replace(
        "needs: [lint, test-matrix, security-audit]",
        "needs: [lint, test-matrix]",
      )
      .replace("    environment: staging\n", "");
    fs::write(repo.join(".github/workflows/release.yml"), &breaking_yml)
      .expect("write breaking gha");
    run_ok(&["add", "."]);
    run_ok(&["commit", "-m", "relax ci gates"]);

    let report = run_git_diff(
      &GitDiffOptions {
        range: "HEAD~1..HEAD".to_owned(),
        repo_dir: Some(repo.clone()),
        path_filters: Vec::new(),
        from_fmt: None,
        target_kind: ImportTargetKind::Auto,
        render_svg_file: None,
        render_svg_dir: None,
        theme: None,
        rules_config: None,
        strict_rules: false,
      },
      || Ok(Engine::bundled()),
    )
    .expect("run gha git diff");

    assert!(report.has_changes);
    assert!(
      report.has_breaking,
      "expected breaking gha diff: {report:?}"
    );
    assert_eq!(report.files.len(), 1);
    assert_eq!(report.files[0].source_kind, "gha");
    assert!(
      report.files[0]
        .summary_text
        .contains("gha.job.needs.security-audit")
    );
    assert!(report.files[0].summary_text.contains("gha.job.environment"));

    let _ = fs::remove_dir_all(&repo);
  }

  #[test]
  fn git_diff_evaluates_specdraw_toml_rules_red_to_green() {
    let unique = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map(|d| d.as_nanos())
      .unwrap_or(0);
    let repo = std::env::temp_dir().join(format!("specdraw-git-rules-test-{unique}"));
    let _ = fs::remove_dir_all(&repo);
    fs::create_dir_all(repo.join("docs")).expect("create docs dir");

    let run_ok = |args: &[&str]| {
      let out = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(args)
        .output()
        .expect("run git");
      assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
      );
    };
    run_ok(&["init", "-b", "main"]);
    run_ok(&["config", "user.email", "ci@specdraw.dev"]);
    run_ok(&["config", "user.name", "SpecDraw CI"]);

    let clean_arch = r#"
version: "1.0"
meta:
  slug: "layered-app"
  title: "Layered App"
diagram:
  kind: "arch"
  layers:
    - id: "clients"
      name: "Clients"
      tone: "blue"
      nodes: [{ id: "web", title: "Web SPA" }]
    - id: "api"
      name: "API"
      tone: "teal"
      nodes: [{ id: "svc", title: "Order Service" }]
    - id: "data"
      name: "Data"
      tone: "purple"
      nodes: [{ id: "pg", title: "PostgreSQL" }]
  edges:
    - { from: "web", to: "svc", kind: "main" }
    - { from: "svc", to: "pg", kind: "main" }
"#;
    fs::write(repo.join("docs/arch.specdraw.yaml"), clean_arch).expect("write clean");
    run_ok(&["add", "."]);
    run_ok(&["commit", "-m", "clean architecture"]);

    // Commit 2 (RED): Introduce forbidden direct bypass `web -> pg`.
    let violated_arch =
      format!("{clean_arch}    - {{ from: \"web\", to: \"pg\", kind: \"dashed\" }}\n");
    fs::write(repo.join("docs/arch.specdraw.yaml"), &violated_arch).expect("write violated");
    run_ok(&["add", "."]);
    run_ok(&["commit", "-m", "bypass api to db"]);

    let rules = RulesConfig::parse_toml(
      r#"
[rules]
forbid_cycles = true

[[rules.forbid_edge]]
id = "no-client-db"
from = "group:clients"
to = "group:data"
reason = "Clients must go through API layer"
"#,
      "specdraw.toml",
    )
    .expect("parse rules");

    let red = run_git_diff(
      &GitDiffOptions {
        range: "HEAD~1..HEAD".to_owned(),
        repo_dir: Some(repo.clone()),
        path_filters: Vec::new(),
        from_fmt: None,
        target_kind: ImportTargetKind::Auto,
        render_svg_file: None,
        render_svg_dir: None,
        theme: None,
        rules_config: Some(rules.clone()),
        strict_rules: false,
      },
      || Ok(Engine::bundled()),
    )
    .expect("run red git diff");
    assert!(red.has_rule_violations);
    assert_eq!(red.total_rule_violations, 1);
    assert!(red.format_markdown().contains("[!CAUTION]"));
    assert!(red.format_markdown().contains("no-client-db"));

    // Commit 3 (GREEN): Remove bypass -> zero rule violations.
    fs::write(repo.join("docs/arch.specdraw.yaml"), clean_arch).expect("restore clean");
    run_ok(&["add", "."]);
    run_ok(&["commit", "-m", "remove direct db bypass"]);

    let green = run_git_diff(
      &GitDiffOptions {
        range: "HEAD~1..HEAD".to_owned(),
        repo_dir: Some(repo.clone()),
        path_filters: Vec::new(),
        from_fmt: None,
        target_kind: ImportTargetKind::Auto,
        render_svg_file: None,
        render_svg_dir: None,
        theme: None,
        rules_config: Some(rules),
        strict_rules: false,
      },
      || Ok(Engine::bundled()),
    )
    .expect("run green git diff");
    assert!(!green.has_rule_violations);
    assert_eq!(green.total_rule_violations, 0);

    let _ = fs::remove_dir_all(&repo);
  }
}
