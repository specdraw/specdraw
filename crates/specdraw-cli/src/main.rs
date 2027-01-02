//! Single-binary headless CLI and stdio MCP server for `specdraw`.
//!
//! Subcommands:
//! - `init`        Generate a zero-lint starter `.specdraw.yaml` / `.specdraw.json`
//! - `import`      Convert external syntax (`--from mermaid`) into canonical IR + auto-lint
//! - `convert`     Transform canonical IR diagrams (e.g. `flowchart` -> `arch`)
//! - `fmt`         Canonicalize YAML/JSON formatting and optionally prune orphan overrides
//! - `migrate`     Idempotently upgrade legacy IR v0.1 documents to canonical IR v1.0
//! - `validate`    Validate one or more IR documents through layout, A* routing & 8 lint gates
//! - `render`      Render SVG / PNG / PDF / PPTX artifacts (supports batch files & `--stdout`)
//! - `md`          Render & CI-check ```` ```specdraw ```` fenced blocks inside Markdown docs
//! - `watch`       Watch diagram file(s) and re-render on save reusing one bundled engine
//! - `schema`      Export Draft 2020-12 JSON Schema for the IR v1.0 contract
//! - `completions` Emit shell completion scripts (`bash`, `zsh`, `fish`, `powershell`)
//! - `mcp`         Start the stdio JSON-RPC 2.0 MCP server for AI Agents

mod completions;
mod git_diff;
mod mcp;
mod md;
mod templates;
mod watch;

use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use serde_json::json;
use specdraw_core::config::{LoadedProjectConfig, ProjectConfig};
use specdraw_core::convert_flowchart_to_arch;
use specdraw_core::diff::{augment_any_source_diff, diff_documents, render_diff_svg};
use specdraw_core::import::{
  ImportOptions, ImportTargetKind, SourceFormat, detect_source_format, import_any_source,
};
use specdraw_core::ir::{
  DiagramKind, Document, ThemePreset, diagram_kind_schema, document_json_schema_pretty,
  fix_document, migrate_source, syntax_error_report, syntax_error_report_from_message,
};
use specdraw_core::progressive::{ProgressiveMode, ProgressiveOptions, parse_stages_spec};
use specdraw_core::render::{Engine, RenderTarget};
use specdraw_core::rules::{RulesConfig, check_rules};
use specdraw_core::text::FontBundle;

use crate::git_diff::{DiffOutputFormat, GitDiffOptions, run_git_diff};
use crate::mcp::parse_kind;
use crate::templates::starter_content;

pub(crate) const MIN_EXPORT_SCALE: f32 = 0.25;
pub(crate) const MAX_EXPORT_SCALE: f32 = 8.0;

pub(crate) fn build_engine(
  font_dir: Option<&Path>,
  icon_dir: Option<&Path>,
) -> Result<Engine, String> {
  let mut engine = match font_dir {
    None => Engine::bundled(),
    Some(dir) => {
      let bundle = FontBundle::bundled()
        .with_dir(dir)
        .map_err(|e| format!("failed loading --font-dir: {e}"))?;
      Engine::from_bundle(bundle)
    }
  };
  if let Some(idir) = icon_dir {
    engine = engine
      .with_icon_dir(idir)
      .map_err(|e| format!("failed loading --icon-dir: {e}"))?;
  }
  Ok(engine)
}

pub(crate) fn load_project_config(
  explicit: Option<&Path>,
  no_config: bool,
  hint_input: Option<&str>,
) -> Result<Option<LoadedProjectConfig>, String> {
  if no_config && explicit.is_some() {
    return Err("cannot combine `--config` and `--no-config`".to_owned());
  }
  if no_config {
    return Ok(None);
  }
  if let Some(path) = explicit {
    return ProjectConfig::from_file(path)
      .map(Some)
      .map_err(|e| e.to_string());
  }
  let start = match hint_input {
    Some(p) if p != "-" => PathBuf::from(p),
    _ => env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
  };
  ProjectConfig::discover(&start).map_err(|e| e.to_string())
}

pub(crate) fn build_engine_with_config(
  cli_font_dir: Option<&Path>,
  cli_icon_dir: Option<&Path>,
  loaded: Option<&LoadedProjectConfig>,
) -> Result<Engine, String> {
  if let Some(cfg) = loaded {
    let bundle = cfg.build_font_bundle(cli_font_dir)?;
    let icons = cfg.build_icon_registry(cli_icon_dir)?;
    Ok(Engine::from_bundle(bundle).with_icons(icons))
  } else {
    build_engine(cli_font_dir, cli_icon_dir)
  }
}

pub(crate) fn validate_export_scale(scale: f32) -> Result<f32, String> {
  if !scale.is_finite() || !(MIN_EXPORT_SCALE..=MAX_EXPORT_SCALE).contains(&scale) {
    return Err(format!(
      "invalid scale {scale}; expected a finite number in {MIN_EXPORT_SCALE}..={MAX_EXPORT_SCALE}"
    ));
  }
  Ok(scale)
}

fn main() -> ExitCode {
  let args: Vec<String> = env::args().skip(1).collect();
  match run(&args) {
    Ok(code) => code,
    Err(msg) => {
      eprintln!("error: {msg}");
      ExitCode::FAILURE
    }
  }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
  let Some(cmd) = args.first().map(String::as_str) else {
    print_usage();
    return Ok(ExitCode::SUCCESS);
  };

  match cmd {
    "-h" | "--help" | "help" => {
      print_usage();
      Ok(ExitCode::SUCCESS)
    }
    "-V" | "--version" => {
      println!(
        "specdraw v{} ({})",
        env!("CARGO_PKG_VERSION"),
        specdraw_core::engine_banner()
      );
      Ok(ExitCode::SUCCESS)
    }
    "init" => cmd_init(&args[1..]),
    "import" => cmd_import(&args[1..]),
    "convert" => cmd_convert(&args[1..]),
    "fmt" => cmd_fmt(&args[1..]),
    "migrate" => cmd_migrate(&args[1..]),
    "validate" => cmd_validate(&args[1..]),
    "check-rules" => cmd_check_rules(&args[1..]),
    "diff" => cmd_diff(&args[1..]),
    "render" => cmd_render(&args[1..]),
    "md" => md::cmd_md(&args[1..]),
    "watch" => watch::cmd_watch(&args[1..]),
    "schema" => cmd_schema(&args[1..]),
    "completions" => completions::cmd_completions(&args[1..]),
    "mcp" => cmd_mcp(&args[1..]),
    other => Err(format!(
      "unknown subcommand '{other}'. Run `specdraw --help` for usage."
    )),
  }
}

fn print_usage() {
  println!(
    r#"specdraw v{} — AI-Native Declarative Engineering Diagram Engine

USAGE:
  specdraw <SUBCOMMAND> [OPTIONS]

SUBCOMMANDS:
  init         Generate a valid starter template (--kind arch|c4|gantt|mindmap|sequence|flowchart|class|er|state)
  import       Convert Mermaid, SQL, Cargo, OpenAPI, Compose, or Prisma (--from auto|...) into IR + lint
  convert      Upgrade canonical IR diagrams (e.g. --to arch for flowcharts) + auto-lint
  fmt          Canonicalize YAML/JSON formatting and optionally --prune-overrides
  migrate      Idempotently upgrade legacy IR v0.1 documents to canonical IR v1.0 (--in-place, --check)
  validate     Run IR + layout + A* routing + 8-gate geometric lint (supports multiple files)
  check-rules  Evaluate declarative specdraw.toml topology rules against IR or 11 code/infra sources
  diff         Compute semantic architecture diff and optional highlighted SVG (--render-svg, --fail-on-breaking)
  render       Render SVG / PNG / PDF / PPTX artifacts (--formats, --themes, --scale, --stdout, batch files)
  md           Render & CI-check ```specdraw fenced blocks in Markdown (--write, --check, --embed)
  watch        Watch one or more diagram files and re-render on save (reuses single engine)
  schema       Export canonical IR v1.0 JSON Schema (--kind optional)
  completions  Generate shell completions (bash | zsh | fish | powershell)
  mcp          Start stdio JSON-RPC 2.0 MCP server for AI agents

OPTIONS:
  -h, --help      Print help information
  -V, --version   Print version information"#,
    env!("CARGO_PKG_VERSION")
  );
}

fn cmd_init(args: &[String]) -> Result<ExitCode, String> {
  let mut kind = DiagramKind::Arch;
  let mut as_json = false;
  let mut slug = String::from("diagram");
  let mut out_path: Option<PathBuf> = None;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw init [--kind arch|c4|gantt|mindmap|sequence|flowchart|class|er|state] [--format yaml|json] [--slug NAME] [--out PATH]"
        );
        return Ok(ExitCode::SUCCESS);
      }
      "--kind" | "-k" => {
        i += 1;
        let val = args.get(i).ok_or("--kind requires a value")?;
        kind = parse_kind(val)?;
      }
      "--format" | "-f" => {
        i += 1;
        let val = args.get(i).ok_or("--format requires yaml or json")?;
        as_json = match val.to_ascii_lowercase().as_str() {
          "yaml" | "yml" => false,
          "json" => true,
          other => return Err(format!("invalid --format '{other}'; expected yaml or json")),
        };
      }
      "--slug" => {
        i += 1;
        slug = args.get(i).ok_or("--slug requires a value")?.clone();
      }
      "--out" | "-o" => {
        i += 1;
        out_path = Some(PathBuf::from(args.get(i).ok_or("--out requires a path")?));
      }
      other => return Err(format!("unexpected argument '{other}' in `init`")),
    }
    i += 1;
  }

  let content = starter_content(kind, &slug, as_json)?;
  if let Some(path) = out_path {
    if let Some(parent) = path.parent()
      && !parent.as_os_str().is_empty()
    {
      fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, &content).map_err(|e| e.to_string())?;
    let summary = json!({
      "ok": true,
      "path": path.display().to_string(),
      "kind": kind,
      "format": if as_json { "json" } else { "yaml" },
    });
    println!(
      "{}",
      serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?
    );
  } else {
    print!("{content}");
  }

  Ok(ExitCode::SUCCESS)
}

fn cmd_import(args: &[String]) -> Result<ExitCode, String> {
  let mut input: Option<String> = None;
  let mut from_fmt: Option<SourceFormat> = None;
  let mut target_kind: Option<ImportTargetKind> = None;
  let mut as_json = false;
  let mut out_path: Option<PathBuf> = None;
  let mut title: Option<String> = None;
  let mut slug: Option<String> = None;
  let mut theme: Option<ThemePreset> = None;
  let mut strict: Option<bool> = None;
  let mut json_report = false;
  let mut enhance = false;
  let mut as_arch = false;
  let mut font_dir: Option<PathBuf> = None;
  let mut icon_dir: Option<PathBuf> = None;
  let mut config_path: Option<PathBuf> = None;
  let mut no_config = false;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw import <INPUT|-> [--from auto|mermaid|sql|cargo|openapi|compose|prisma|k8s|proto|graphql|terraform|gha] [--to auto|arch|c4|sequence|er|class] [--format yaml|json] [--out PATH] [--title TITLE] [--slug SLUG] [--theme light|dark|blueprint|academic|sketch] [--font-dir DIR] [--icon-dir DIR] [--config PATH|--no-config] [--enhance] [--as-arch] [--json] [--strict|--no-strict]"
        );
        return Ok(ExitCode::SUCCESS);
      }
      "--from" => {
        i += 1;
        let val = args.get(i).ok_or(
          "--from requires a source format (auto, mermaid, sql, cargo, openapi, compose, prisma, k8s, proto, graphql, terraform, gha)",
        )?;
        from_fmt = SourceFormat::parse_selector(val).ok_or_else(|| {
          format!(
            "unsupported --from format '{val}'; expected auto, mermaid, sql, cargo, openapi, compose, prisma, k8s, proto, graphql, terraform, or gha"
          )
        })?;
      }
      "--to" => {
        i += 1;
        let val = args
          .get(i)
          .ok_or("--to requires a target kind (auto, arch, c4, sequence, er, class)")?;
        target_kind = Some(ImportTargetKind::parse(val).ok_or_else(|| {
          format!(
            "unsupported --to target '{val}'; expected auto, arch, c4, sequence, er, or class"
          )
        })?);
      }
      "--format" | "-f" => {
        i += 1;
        let val = args.get(i).ok_or("--format requires yaml or json")?;
        as_json = match val.to_ascii_lowercase().as_str() {
          "yaml" | "yml" => false,
          "json" => true,
          other => return Err(format!("invalid --format '{other}'; expected yaml or json")),
        };
      }
      "--out" | "-o" => {
        i += 1;
        out_path = Some(PathBuf::from(args.get(i).ok_or("--out requires a path")?));
      }
      "--title" => {
        i += 1;
        title = Some(args.get(i).ok_or("--title requires a value")?.clone());
      }
      "--slug" => {
        i += 1;
        slug = Some(args.get(i).ok_or("--slug requires a value")?.clone());
      }
      "--theme" | "-t" => {
        i += 1;
        let val = args
          .get(i)
          .ok_or("--theme requires light|dark|blueprint|academic|sketch")?;
        theme = Some(ThemePreset::parse(val).ok_or_else(|| {
          format!("invalid --theme '{val}'; expected light, dark, blueprint, academic, or sketch")
        })?);
      }
      "--font-dir" => {
        i += 1;
        font_dir = Some(PathBuf::from(
          args.get(i).ok_or("--font-dir requires a directory path")?,
        ));
      }
      "--icon-dir" => {
        i += 1;
        icon_dir = Some(PathBuf::from(
          args.get(i).ok_or("--icon-dir requires a directory path")?,
        ));
      }
      "--config" => {
        i += 1;
        config_path = Some(PathBuf::from(
          args.get(i).ok_or("--config requires a file path")?,
        ));
      }
      "--no-config" => no_config = true,
      "--strict" => strict = Some(true),
      "--no-strict" => strict = Some(false),
      "--json" => json_report = true,
      "--enhance" => enhance = true,
      "--as-arch" => as_arch = true,
      val if val.starts_with('-') && val != "-" => {
        return Err(format!("unknown option '{val}' in `import`"));
      }
      val => input = Some(val.to_owned()),
    }
    i += 1;
  }

  let resolved_target = match (as_arch, target_kind) {
    (true, Some(other)) if other != ImportTargetKind::Arch && other != ImportTargetKind::Auto => {
      return Err(format!(
        "cannot combine `--as-arch` with `--to {}`",
        other.as_str()
      ));
    }
    (true, _) => ImportTargetKind::Arch,
    (false, Some(t)) => t,
    (false, None) => ImportTargetKind::Auto,
  };

  let input_arg = input.ok_or("missing input path (use `-` to read from stdin)")?;
  let project_cfg = load_project_config(config_path.as_deref(), no_config, Some(&input_arg))?;
  let effective_theme = theme
    .or_else(|| project_cfg.as_ref().and_then(|c| c.config.theme))
    .unwrap_or(ThemePreset::EditorialLight);
  let effective_strict = strict
    .or_else(|| project_cfg.as_ref().and_then(|c| c.config.strict))
    .unwrap_or(false);

  let raw = read_input(&input_arg)?;
  let opts = ImportOptions {
    source_name: (input_arg != "-").then(|| input_arg.clone()),
    title,
    slug,
    theme: effective_theme,
    enhance,
    target_kind: resolved_target,
    ..ImportOptions::default()
  };
  let imported = import_any_source(&raw, from_fmt, &opts).map_err(|e| e.to_string())?;

  let mut engine = build_engine_with_config(
    font_dir.as_deref(),
    icon_dir.as_deref(),
    project_cfg.as_ref(),
  )?;
  let report = engine.validate(&imported.document);

  let serialized = if as_json {
    imported
      .document
      .to_json_pretty()
      .map_err(|e| e.to_string())?
  } else {
    imported.document.to_yaml().map_err(|e| e.to_string())?
  };

  if let Some(path) = &out_path {
    if let Some(parent) = path.parent()
      && !parent.as_os_str().is_empty()
    {
      fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, &serialized).map_err(|e| e.to_string())?;
  }

  if out_path.is_some() || json_report {
    let manifest = json!({
      "ok": report.ok,
      "source_format": imported.source_format,
      "source_kind": imported.source_kind,
      "format": if as_json { "json" } else { "yaml" },
      "path": out_path.as_ref().map(|p| p.display().to_string()),
      "warnings": imported.warnings,
      "report": report,
      "output": if out_path.is_none() { Some(&serialized) } else { None },
    });
    println!(
      "{}",
      serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?
    );
  } else {
    print!("{serialized}");
  }

  let passed =
    report.ok && (!effective_strict || (report.warning_count == 0 && imported.warnings.is_empty()));
  Ok(if passed {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  })
}

fn cmd_convert(args: &[String]) -> Result<ExitCode, String> {
  let mut input: Option<String> = None;
  let mut target_kind: Option<String> = None;
  let mut as_json = false;
  let mut out_path: Option<PathBuf> = None;
  let mut strict = false;
  let mut json_report = false;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw convert <INPUT|-> --to arch [--format yaml|json] [--out PATH] [--json] [--strict]"
        );
        return Ok(ExitCode::SUCCESS);
      }
      "--to" => {
        i += 1;
        target_kind = Some(
          args
            .get(i)
            .ok_or("--to requires a target kind (currently supported: arch)")?
            .to_ascii_lowercase(),
        );
      }
      "--format" | "-f" => {
        i += 1;
        let val = args.get(i).ok_or("--format requires yaml or json")?;
        as_json = parse_output_format_is_json(val)?;
      }
      "--out" | "-o" => {
        i += 1;
        out_path = Some(PathBuf::from(args.get(i).ok_or("--out requires a path")?));
      }
      "--json" => json_report = true,
      "--strict" => strict = true,
      val if val.starts_with('-') && val != "-" => {
        return Err(format!("unknown option '{val}' in `convert`"));
      }
      val => {
        if input.is_some() {
          return Err(format!("unexpected extra input '{val}' in `convert`"));
        }
        input = Some(val.to_owned());
      }
    }
    i += 1;
  }

  let input_arg = input.ok_or("missing input path (use `-` to read from stdin)")?;
  let to = target_kind.ok_or("missing required --to <target> (currently supported: arch)")?;
  if to != "arch" {
    return Err(format!(
      "unsupported --to target '{to}'; currently supported: arch"
    ));
  }

  let raw = read_input(&input_arg)?;
  let doc = Document::parse(&raw).map_err(|e| e.to_string())?;
  let from_kind = doc.kind();
  let converted = convert_flowchart_to_arch(&doc)?;

  let mut engine = Engine::bundled();
  let report = engine.validate(&converted);

  let serialized = if as_json {
    converted.to_json_pretty().map_err(|e| e.to_string())?
  } else {
    converted.to_yaml().map_err(|e| e.to_string())?
  };

  if let Some(path) = &out_path {
    write_file_creating_parents(path, serialized.as_bytes())?;
  }

  if out_path.is_some() || json_report {
    let manifest = json!({
      "ok": report.ok,
      "from_kind": from_kind,
      "to_kind": converted.kind(),
      "format": if as_json { "json" } else { "yaml" },
      "path": out_path.as_ref().map(|p| p.display().to_string()),
      "report": report,
      "output": if out_path.is_none() { Some(&serialized) } else { None },
    });
    println!(
      "{}",
      serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?
    );
  } else {
    print!("{serialized}");
  }

  let passed = report.ok && (!strict || report.warning_count == 0);
  Ok(if passed {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  })
}

fn cmd_fmt(args: &[String]) -> Result<ExitCode, String> {
  let mut inputs: Vec<String> = Vec::new();
  let mut format_override: Option<bool> = None;
  let mut prune_overrides = false;
  let mut in_place = false;
  let mut out_path: Option<PathBuf> = None;
  let mut json_report = false;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw fmt <INPUT|->... [--format yaml|json] [--prune-overrides] [--in-place|-i] [--out PATH] [--json]"
        );
        return Ok(ExitCode::SUCCESS);
      }
      "--format" | "-f" => {
        i += 1;
        let val = args.get(i).ok_or("--format requires yaml or json")?;
        format_override = Some(parse_output_format_is_json(val)?);
      }
      "--prune-overrides" => prune_overrides = true,
      "--in-place" | "-i" => in_place = true,
      "--out" | "-o" => {
        i += 1;
        out_path = Some(PathBuf::from(args.get(i).ok_or("--out requires a path")?));
      }
      "--json" => json_report = true,
      val if val.starts_with('-') && val != "-" => {
        return Err(format!("unknown option '{val}' in `fmt`"));
      }
      val => inputs.push(val.to_owned()),
    }
    i += 1;
  }

  if inputs.is_empty() {
    return Err("missing input path (use `-` to read from stdin)".into());
  }
  if in_place && out_path.is_some() {
    return Err("cannot combine --in-place and --out in `fmt`".into());
  }
  if inputs.len() > 1 && !in_place {
    return Err("multiple inputs in `fmt` require --in-place".into());
  }
  if in_place && inputs.iter().any(|p| p == "-") {
    return Err("cannot use --in-place with stdin (`-`)".into());
  }

  let mut summaries = Vec::with_capacity(inputs.len());
  for input_arg in &inputs {
    let raw = read_input(input_arg)?;
    let mut doc = Document::parse(&raw).map_err(|e| format!("{input_arg}: {e}"))?;
    let pruned_keys = if prune_overrides {
      doc.prune_orphan_overrides()
    } else {
      Vec::new()
    };

    let as_json = match format_override {
      Some(explicit) => explicit,
      None => detect_is_json(input_arg, &raw),
    };
    let formatted = if as_json {
      let mut s = doc.to_json_pretty().map_err(|e| e.to_string())?;
      if !s.ends_with('\n') {
        s.push('\n');
      }
      s
    } else {
      doc.to_yaml().map_err(|e| e.to_string())?
    };

    let changed = formatted != raw;
    if in_place {
      if changed {
        fs::write(input_arg, &formatted)
          .map_err(|e| format!("failed writing '{input_arg}': {e}"))?;
      }
      summaries.push(json!({
        "path": input_arg,
        "format": if as_json { "json" } else { "yaml" },
        "changed": changed,
        "pruned_overrides": pruned_keys,
      }));
    } else if let Some(path) = &out_path {
      write_file_creating_parents(path, formatted.as_bytes())?;
      summaries.push(json!({
        "path": path.display().to_string(),
        "format": if as_json { "json" } else { "yaml" },
        "changed": changed,
        "pruned_overrides": pruned_keys,
      }));
    } else if json_report {
      summaries.push(json!({
        "input": input_arg,
        "format": if as_json { "json" } else { "yaml" },
        "changed": changed,
        "pruned_overrides": pruned_keys,
        "output": formatted,
      }));
    } else {
      print!("{formatted}");
    }
  }

  if in_place || out_path.is_some() || json_report {
    let payload = json!({
      "ok": true,
      "files": summaries,
    });
    println!(
      "{}",
      serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
    );
  }

  Ok(ExitCode::SUCCESS)
}

fn cmd_migrate(args: &[String]) -> Result<ExitCode, String> {
  let mut inputs: Vec<String> = Vec::new();
  let mut in_place = false;
  let mut check_only = false;
  let mut out_path: Option<PathBuf> = None;
  let mut json_report = false;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw migrate <INPUT|->... [--in-place|-i] [--check] [--out PATH] [--json]"
        );
        return Ok(ExitCode::SUCCESS);
      }
      "--in-place" | "-i" => in_place = true,
      "--check" => check_only = true,
      "--out" | "-o" => {
        i += 1;
        out_path = Some(PathBuf::from(args.get(i).ok_or("--out requires a path")?));
      }
      "--json" => json_report = true,
      val if val.starts_with('-') && val != "-" => {
        return Err(format!("unknown option '{val}' in `migrate`"));
      }
      val => inputs.push(val.to_owned()),
    }
    i += 1;
  }

  if inputs.is_empty() {
    return Err("missing input path (use `-` to read from stdin)".into());
  }
  if in_place && out_path.is_some() {
    return Err("cannot combine --in-place and --out in `migrate`".into());
  }
  if check_only && (in_place || out_path.is_some()) {
    return Err("cannot combine --check with --in-place or --out in `migrate`".into());
  }
  if inputs.len() > 1 && !in_place && !check_only {
    return Err("multiple inputs in `migrate` require --in-place or --check".into());
  }
  if in_place && inputs.iter().any(|p| p == "-") {
    return Err("cannot use --in-place with stdin (`-`)".into());
  }

  let mut summaries = Vec::with_capacity(inputs.len());
  let mut pending_migrations = 0usize;

  for input_arg in &inputs {
    let raw = read_input(input_arg)?;
    let (migrated, res) = migrate_source(&raw).map_err(|e| format!("{input_arg}: {e}"))?;
    if res.changed {
      pending_migrations += 1;
    }

    if check_only {
      summaries.push(json!({
        "path": input_arg,
        "from_version": res.from_version,
        "to_version": res.to_version,
        "needs_migration": res.changed,
        "notes": res.notes,
      }));
    } else if in_place {
      if res.changed {
        fs::write(input_arg, &migrated)
          .map_err(|e| format!("failed writing '{input_arg}': {e}"))?;
      }
      summaries.push(json!({
        "path": input_arg,
        "from_version": res.from_version,
        "to_version": res.to_version,
        "changed": res.changed,
        "notes": res.notes,
      }));
    } else if let Some(path) = &out_path {
      write_file_creating_parents(path, migrated.as_bytes())?;
      summaries.push(json!({
        "path": path.display().to_string(),
        "from_version": res.from_version,
        "to_version": res.to_version,
        "changed": res.changed,
        "notes": res.notes,
      }));
    } else if json_report {
      summaries.push(json!({
        "input": input_arg,
        "from_version": res.from_version,
        "to_version": res.to_version,
        "changed": res.changed,
        "notes": res.notes,
        "output": migrated,
      }));
    } else {
      print!("{migrated}");
    }
  }

  if check_only {
    let ok = pending_migrations == 0;
    if json_report {
      let payload = json!({
        "ok": ok,
        "target_version": specdraw_core::IR_VERSION,
        "pending_migrations": pending_migrations,
        "files": summaries,
      });
      println!(
        "{}",
        serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
      );
    } else if ok {
      println!(
        "All {} file(s) already use canonical IR v{}.",
        inputs.len(),
        specdraw_core::IR_VERSION
      );
    } else {
      eprintln!(
        "{pending_migrations} of {} file(s) still use legacy IR version(s); run `specdraw migrate --in-place`.",
        inputs.len()
      );
    }
    return Ok(if ok {
      ExitCode::SUCCESS
    } else {
      ExitCode::FAILURE
    });
  }

  if in_place || out_path.is_some() || json_report {
    let payload = json!({
      "ok": true,
      "target_version": specdraw_core::IR_VERSION,
      "files": summaries,
    });
    println!(
      "{}",
      serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
    );
  }

  Ok(ExitCode::SUCCESS)
}

fn cmd_validate(args: &[String]) -> Result<ExitCode, String> {
  let mut inputs: Vec<String> = Vec::new();
  let mut strict: Option<bool> = None;
  let mut auto_fix = false;
  let mut in_place = false;
  let mut dry_run = false;
  let mut font_dir: Option<PathBuf> = None;
  let mut icon_dir: Option<PathBuf> = None;
  let mut config_path: Option<PathBuf> = None;
  let mut no_config = false;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw validate <INPUT.specdraw.yaml|->... [--font-dir DIR] [--icon-dir DIR] [--config PATH|--no-config] [--json] [--strict|--no-strict] [--fix [--in-place|-i | --dry-run]]"
        );
        return Ok(ExitCode::SUCCESS);
      }
      "--font-dir" => {
        i += 1;
        font_dir = Some(PathBuf::from(
          args.get(i).ok_or("--font-dir requires a directory path")?,
        ));
      }
      "--icon-dir" => {
        i += 1;
        icon_dir = Some(PathBuf::from(
          args.get(i).ok_or("--icon-dir requires a directory path")?,
        ));
      }
      "--config" => {
        i += 1;
        config_path = Some(PathBuf::from(
          args.get(i).ok_or("--config requires a file path")?,
        ));
      }
      "--no-config" => no_config = true,
      "--json" => {}
      "--strict" => strict = Some(true),
      "--no-strict" => strict = Some(false),
      "--fix" => auto_fix = true,
      "--in-place" | "-i" => in_place = true,
      "--dry-run" => dry_run = true,
      val if val.starts_with('-') && val != "-" => {
        return Err(format!("unknown option '{val}' in `validate`"));
      }
      val => inputs.push(val.to_owned()),
    }
    i += 1;
  }

  if inputs.is_empty() {
    return Err("missing input path (use `-` to read from stdin)".into());
  }
  if inputs.iter().filter(|p| p.as_str() == "-").count() > 1 {
    return Err("stdin (`-`) can only be specified once in `validate`".into());
  }
  if (in_place || dry_run) && !auto_fix {
    return Err("`--in-place` and `--dry-run` require `--fix` in `validate`".into());
  }
  if in_place && dry_run {
    return Err("cannot combine `--in-place` and `--dry-run` in `validate`".into());
  }
  if in_place && inputs.iter().any(|p| p == "-") {
    return Err("cannot use `--in-place` with stdin (`-`) in `validate`".into());
  }

  let project_cfg = load_project_config(
    config_path.as_deref(),
    no_config,
    inputs.first().map(String::as_str),
  )?;
  let strict = strict
    .or_else(|| project_cfg.as_ref().and_then(|c| c.config.strict))
    .unwrap_or(false);
  let mut engine = build_engine_with_config(
    font_dir.as_deref(),
    icon_dir.as_deref(),
    project_cfg.as_ref(),
  )?;

  if inputs.len() == 1 {
    let input_arg = &inputs[0];
    let raw = read_input(input_arg)?;
    if !auto_fix {
      let report = match Document::parse(&raw) {
        Ok(mut doc) => {
          if let Some(cfg) = project_cfg.as_ref() {
            cfg.config.apply_to_document(&mut doc, Some(&raw));
          }
          engine.validate(&doc)
        }
        Err(err) => syntax_error_report(&raw, &err),
      };
      println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
      );
      let passed = report.ok && (!strict || report.warning_count == 0);
      return Ok(if passed {
        ExitCode::SUCCESS
      } else {
        ExitCode::FAILURE
      });
    }

    let (passed, payload) = validate_and_fix_one(&mut engine, input_arg, &raw, in_place, strict)?;
    println!(
      "{}",
      serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
    );
    return Ok(if passed {
      ExitCode::SUCCESS
    } else {
      ExitCode::FAILURE
    });
  }

  let mut results = Vec::with_capacity(inputs.len());
  let mut passed_count = 0usize;
  for input_arg in &inputs {
    if auto_fix {
      match read_input(input_arg) {
        Ok(raw) => {
          let (passed, mut payload) =
            validate_and_fix_one(&mut engine, input_arg, &raw, in_place, strict)?;
          if passed {
            passed_count += 1;
          }
          if let Some(obj) = payload.as_object_mut() {
            obj.insert("input".to_owned(), json!(input_arg));
          }
          results.push(payload);
        }
        Err(err) => {
          results.push(json!({
            "input": input_arg,
            "ok": false,
            "changed": false,
            "written": false,
            "applied_fixes": [],
            "report": syntax_error_report_from_message(None, err),
          }));
        }
      }
      continue;
    }

    let report = match read_input(input_arg) {
      Ok(raw) => match Document::parse(&raw) {
        Ok(mut doc) => {
          if let Some(cfg) = project_cfg.as_ref() {
            cfg.config.apply_to_document(&mut doc, Some(&raw));
          }
          engine.validate(&doc)
        }
        Err(err) => syntax_error_report(&raw, &err),
      },
      Err(err) => syntax_error_report_from_message(None, err),
    };
    let passed = report.ok && (!strict || report.warning_count == 0);
    if passed {
      passed_count += 1;
    }
    results.push(json!({
      "input": input_arg,
      "ok": passed,
      "report": report,
    }));
  }

  let total = results.len();
  let failed_count = total - passed_count;
  let all_ok = failed_count == 0;
  let batch = json!({
    "ok": all_ok,
    "total": total,
    "passed": passed_count,
    "failed": failed_count,
    "results": results,
  });
  println!(
    "{}",
    serde_json::to_string_pretty(&batch).map_err(|e| e.to_string())?
  );

  Ok(if all_ok {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  })
}

fn validate_and_fix_one(
  engine: &mut Engine,
  input_arg: &str,
  raw: &str,
  in_place: bool,
  strict: bool,
) -> Result<(bool, serde_json::Value), String> {
  let doc = match Document::parse(raw) {
    Ok(d) => d,
    Err(err) => {
      let report = syntax_error_report(raw, &err);
      return Ok((
        false,
        json!({
          "ok": false,
          "changed": false,
          "written": false,
          "applied_fixes": [],
          "report": report,
        }),
      ));
    }
  };

  let fix_res = fix_document(engine, &doc);
  let as_json = detect_is_json(input_arg, raw);
  let serialized = if as_json {
    let mut s = fix_res
      .document
      .to_json_pretty()
      .map_err(|e| e.to_string())?;
    if !s.ends_with('\n') {
      s.push('\n');
    }
    s
  } else {
    fix_res.document.to_yaml().map_err(|e| e.to_string())?
  };

  let mut written = false;
  if in_place && fix_res.changed {
    fs::write(input_arg, &serialized)
      .map_err(|e| format!("failed writing fixed IR to '{input_arg}': {e}"))?;
    written = true;
  }

  let passed = fix_res.report.ok && (!strict || fix_res.report.warning_count == 0);
  let payload = json!({
    "ok": passed,
    "changed": fix_res.changed,
    "written": written,
    "format": if as_json { "json" } else { "yaml" },
    "applied_fixes": fix_res.applied_fixes,
    "fixed_output": if !in_place && fix_res.changed { Some(&serialized) } else { None },
    "report": fix_res.report,
  });
  Ok((passed, payload))
}

fn cmd_render(args: &[String]) -> Result<ExitCode, String> {
  let mut inputs: Vec<String> = Vec::new();
  let mut out_dir: Option<PathBuf> = None;
  let mut stem_override: Option<String> = None;
  let mut formats_arg: Option<String> = None;
  let mut themes_arg: Option<String> = None;
  let mut scale: Option<f32> = None;
  let mut to_stdout = false;
  let mut progressive = false;
  let mut progressive_mode: Option<ProgressiveMode> = None;
  let mut stages_path: Option<PathBuf> = None;
  let mut include_overview = true;
  let mut font_dir: Option<PathBuf> = None;
  let mut icon_dir: Option<PathBuf> = None;
  let mut config_path: Option<PathBuf> = None;
  let mut no_config = false;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw render <INPUT|->... [--out-dir DIR] [--stem NAME] [--formats svg,png,pdf,pptx] [--themes doc|light|dark|both|blueprint|academic|sketch|all] [--scale 0.25..=8.0] [--progressive] [--progressive-mode auto|spotlight|cumulative] [--stages PATH] [--no-overview] [--font-dir DIR] [--icon-dir DIR] [--config PATH|--no-config] [--stdout]"
        );
        return Ok(ExitCode::SUCCESS);
      }
      "--font-dir" => {
        i += 1;
        font_dir = Some(PathBuf::from(
          args.get(i).ok_or("--font-dir requires a directory path")?,
        ));
      }
      "--icon-dir" => {
        i += 1;
        icon_dir = Some(PathBuf::from(
          args.get(i).ok_or("--icon-dir requires a directory path")?,
        ));
      }
      "--config" => {
        i += 1;
        config_path = Some(PathBuf::from(
          args.get(i).ok_or("--config requires a file path")?,
        ));
      }
      "--no-config" => no_config = true,
      "--out-dir" | "-o" => {
        i += 1;
        out_dir = Some(PathBuf::from(
          args.get(i).ok_or("--out-dir requires a path")?,
        ));
      }
      "--stem" => {
        i += 1;
        stem_override = Some(args.get(i).ok_or("--stem requires a name")?.clone());
      }
      "--formats" | "-f" => {
        i += 1;
        formats_arg = Some(args.get(i).ok_or("--formats requires a list")?.clone());
      }
      "--themes" | "-t" => {
        i += 1;
        themes_arg = Some(
          args
            .get(i)
            .ok_or("--themes requires doc|light|dark|both|blueprint|academic|sketch|all")?
            .clone(),
        );
      }
      "--scale" => {
        i += 1;
        let raw_s = args.get(i).ok_or("--scale requires a number")?;
        let parsed = raw_s
          .parse::<f32>()
          .map_err(|_| format!("invalid --scale '{raw_s}'"))?;
        scale = Some(validate_export_scale(parsed)?);
      }
      "--progressive" => progressive = true,
      "--progressive-mode" => {
        i += 1;
        let raw_mode = args
          .get(i)
          .ok_or("--progressive-mode requires auto, spotlight, or cumulative")?;
        let parsed = ProgressiveMode::parse(raw_mode).ok_or_else(|| {
          format!(
            "invalid --progressive-mode '{raw_mode}'; expected auto, spotlight, or cumulative"
          )
        })?;
        progressive = true;
        progressive_mode = Some(parsed);
      }
      "--stages" => {
        i += 1;
        stages_path = Some(PathBuf::from(
          args
            .get(i)
            .ok_or("--stages requires a YAML or JSON file path")?,
        ));
        progressive = true;
      }
      "--no-overview" => {
        include_overview = false;
        progressive = true;
      }
      "--stdout" => to_stdout = true,
      "--json" => {}
      val if val.starts_with('-') && val != "-" => {
        return Err(format!("unknown option '{val}' in `render`"));
      }
      val => inputs.push(val.to_owned()),
    }
    i += 1;
  }

  if inputs.is_empty() {
    return Err("missing input path (use `-` to read from stdin)".into());
  }
  if inputs.iter().filter(|p| p.as_str() == "-").count() > 1 {
    return Err("stdin (`-`) can only be specified once in `render`".into());
  }
  if inputs.len() > 1 && to_stdout {
    return Err("--stdout only supports a single input document".into());
  }
  if to_stdout && progressive {
    return Err(
      "--stdout cannot be combined with --progressive (use --out-dir to write stepped artifacts)"
        .into(),
    );
  }
  if inputs.len() > 1 && stem_override.is_some() {
    return Err("--stem cannot be used with multiple inputs in `render`".into());
  }
  if inputs.len() > 1 && stages_path.is_some() {
    return Err("--stages can only be used with a single input document".into());
  }

  let progressive_opts = if progressive {
    let mut opts = ProgressiveOptions::new()
      .with_mode(progressive_mode.unwrap_or(ProgressiveMode::Auto))
      .with_include_overview(include_overview);
    if let Some(ref sp) = stages_path {
      let raw_stages = fs::read_to_string(sp)
        .map_err(|e| format!("failed reading --stages '{}': {e}", sp.display()))?;
      let parsed = parse_stages_spec(&raw_stages)
        .map_err(|e| format!("invalid --stages '{}': {e}", sp.display()))?;
      opts = opts.with_stages(parsed);
    }
    Some(opts)
  } else {
    None
  };

  let project_cfg = load_project_config(
    config_path.as_deref(),
    no_config,
    inputs.first().map(String::as_str),
  )?;
  let out_dir = out_dir
    .or_else(|| project_cfg.as_ref().and_then(|c| c.resolved_out_dir()))
    .unwrap_or_else(|| PathBuf::from("."));
  let scale = scale
    .or_else(|| project_cfg.as_ref().and_then(|c| c.config.render.scale))
    .unwrap_or(2.0);
  let themes_arg = themes_arg
    .or_else(|| {
      if to_stdout {
        None
      } else {
        project_cfg
          .as_ref()
          .and_then(|c| c.config.render.themes.clone())
      }
    })
    .unwrap_or_else(|| String::from("doc"));

  let effective_formats = formats_arg.unwrap_or_else(|| {
    if to_stdout {
      "svg".to_owned()
    } else {
      project_cfg
        .as_ref()
        .and_then(|c| c.config.render_formats_csv())
        .unwrap_or_else(|| "svg,png".to_owned())
    }
  });
  let (want_svg, want_png, want_pdf, want_pptx) = parse_formats_arg(&effective_formats)?;

  if to_stdout && (!want_svg || want_png || want_pdf || want_pptx) {
    return Err("--stdout only supports SVG output (`--formats svg`)".into());
  }

  // Validate `--themes` upfront before reading or creating output directories.
  validate_themes_arg(&themes_arg)?;
  if to_stdout && matches!(themes_arg.to_ascii_lowercase().as_str(), "both" | "all") {
    return Err("--stdout only supports a single theme (not `both` or `all`)".into());
  }

  if !to_stdout {
    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
  }

  let mut engine = build_engine_with_config(
    font_dir.as_deref(),
    icon_dir.as_deref(),
    project_cfg.as_ref(),
  )?;
  let target = RenderTarget::from_outputs(want_svg || want_pptx, want_png || want_pdf);

  if inputs.len() == 1 {
    let raw = read_input(&inputs[0])?;
    let mut doc = match Document::parse(&raw) {
      Ok(d) => d,
      Err(err) => {
        let rep = syntax_error_report(&raw, &err);
        let encoded = serde_json::to_string_pretty(&rep).map_err(|e| e.to_string())?;
        if to_stdout {
          eprintln!("{encoded}");
        } else {
          println!("{encoded}");
        }
        return Ok(ExitCode::FAILURE);
      }
    };
    if let Some(cfg) = project_cfg.as_ref() {
      cfg.config.apply_to_document(&mut doc, Some(&raw));
    }

    let ir_report = doc.validate_with_icons(engine.icons());
    if !ir_report.ok {
      let encoded = serde_json::to_string_pretty(&ir_report).map_err(|e| e.to_string())?;
      if to_stdout {
        eprintln!("{encoded}");
      } else {
        println!("{encoded}");
      }
      return Ok(ExitCode::FAILURE);
    }

    let variants = resolve_theme_variants(&themes_arg, doc.theme.preset)?;
    if to_stdout {
      let (_, preset) = variants[0];
      let mut themed = doc.clone();
      themed.theme.preset = preset;
      let rendered = engine
        .render_with_target(&themed, RenderTarget::BrowserOnly)
        .map_err(|e| e.to_string())?;
      if !rendered.report.ok {
        let encoded = serde_json::to_string_pretty(&rendered.report).map_err(|e| e.to_string())?;
        eprintln!("{encoded}");
        return Ok(ExitCode::FAILURE);
      }
      print!("{}", rendered.svg);
      return Ok(ExitCode::SUCCESS);
    }

    let stem = stem_override.as_deref().unwrap_or(doc.meta.slug.as_str());
    let (all_ok, outputs) = if let Some(ref prog_opts) = progressive_opts {
      render_document_progressive_variants(
        &mut engine,
        &doc,
        prog_opts,
        &variants,
        &out_dir,
        stem,
        want_svg,
        want_png,
        want_pdf,
        want_pptx,
        scale,
        target,
      )?
    } else {
      render_document_variants(
        &mut engine,
        &doc,
        &variants,
        &out_dir,
        stem,
        want_svg,
        want_png,
        want_pdf,
        want_pptx,
        scale,
        target,
      )?
    };

    let manifest = json!({
      "ok": all_ok,
      "outputs": outputs,
    });
    println!(
      "{}",
      serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?
    );

    return Ok(if all_ok {
      ExitCode::SUCCESS
    } else {
      ExitCode::FAILURE
    });
  }

  // Batch mode: reuse single `Engine::bundled()` across all input documents.
  let mut file_entries = Vec::with_capacity(inputs.len());
  let mut all_ok = true;

  for input_arg in &inputs {
    let raw = match read_input(input_arg) {
      Ok(r) => r,
      Err(err) => {
        all_ok = false;
        file_entries.push(json!({
          "input": input_arg,
          "ok": false,
          "report": syntax_error_report_from_message(None, err),
          "outputs": [],
        }));
        continue;
      }
    };
    let mut doc = match Document::parse(&raw) {
      Ok(d) => d,
      Err(err) => {
        all_ok = false;
        file_entries.push(json!({
          "input": input_arg,
          "ok": false,
          "report": syntax_error_report(&raw, &err),
          "outputs": [],
        }));
        continue;
      }
    };
    if let Some(cfg) = project_cfg.as_ref() {
      cfg.config.apply_to_document(&mut doc, Some(&raw));
    }
    let ir_report = doc.validate_with_icons(engine.icons());
    if !ir_report.ok {
      all_ok = false;
      file_entries.push(json!({
        "input": input_arg,
        "ok": false,
        "report": ir_report,
        "outputs": [],
      }));
      continue;
    }

    let variants = resolve_theme_variants(&themes_arg, doc.theme.preset)?;
    let stem = batch_output_stem(&doc, input_arg);
    let (doc_ok, outputs) = if let Some(ref prog_opts) = progressive_opts {
      render_document_progressive_variants(
        &mut engine,
        &doc,
        prog_opts,
        &variants,
        &out_dir,
        &stem,
        want_svg,
        want_png,
        want_pdf,
        want_pptx,
        scale,
        target,
      )?
    } else {
      render_document_variants(
        &mut engine,
        &doc,
        &variants,
        &out_dir,
        &stem,
        want_svg,
        want_png,
        want_pdf,
        want_pptx,
        scale,
        target,
      )?
    };
    all_ok &= doc_ok;
    file_entries.push(json!({
      "input": input_arg,
      "ok": doc_ok,
      "outputs": outputs,
    }));
  }

  let manifest = json!({
    "ok": all_ok,
    "total": file_entries.len(),
    "files": file_entries,
  });
  println!(
    "{}",
    serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?
  );

  Ok(if all_ok {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  })
}

fn parse_output_format_is_json(val: &str) -> Result<bool, String> {
  match val.to_ascii_lowercase().as_str() {
    "yaml" | "yml" => Ok(false),
    "json" => Ok(true),
    other => Err(format!("invalid --format '{other}'; expected yaml or json")),
  }
}

pub(crate) fn detect_is_json(input_arg: &str, raw: &str) -> bool {
  if input_arg != "-"
    && let Some(ext) = Path::new(input_arg).extension().and_then(|e| e.to_str())
  {
    if ext.eq_ignore_ascii_case("json") {
      return true;
    }
    if ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml") {
      return false;
    }
  }
  raw.trim_start().starts_with('{')
}

fn write_file_creating_parents(path: &Path, data: &[u8]) -> Result<(), String> {
  if let Some(parent) = path.parent()
    && !parent.as_os_str().is_empty()
  {
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
  }
  fs::write(path, data).map_err(|e| e.to_string())
}

pub(crate) fn parse_formats_arg(formats_arg: &str) -> Result<(bool, bool, bool, bool), String> {
  let fmt_tokens: Vec<String> = formats_arg
    .split(',')
    .map(|s| s.trim().to_ascii_lowercase())
    .filter(|s| !s.is_empty())
    .collect();
  if fmt_tokens.is_empty() {
    return Err("--formats must include at least one of svg, png, pdf, pptx".into());
  }
  for tok in &fmt_tokens {
    if !matches!(tok.as_str(), "svg" | "png" | "pdf" | "pptx") {
      return Err(format!(
        "unsupported format '{tok}'; expected subset of svg,png,pdf,pptx"
      ));
    }
  }
  Ok((
    fmt_tokens.iter().any(|f| f == "svg"),
    fmt_tokens.iter().any(|f| f == "png"),
    fmt_tokens.iter().any(|f| f == "pdf"),
    fmt_tokens.iter().any(|f| f == "pptx"),
  ))
}

pub(crate) fn validate_themes_arg(themes_arg: &str) -> Result<(), String> {
  let _ = resolve_theme_variants(themes_arg, ThemePreset::EditorialLight)?;
  Ok(())
}

pub(crate) fn resolve_theme_variants(
  themes_arg: &str,
  doc_preset: ThemePreset,
) -> Result<Vec<(Option<&'static str>, ThemePreset)>, String> {
  match themes_arg.trim().to_ascii_lowercase().as_str() {
    "doc" => Ok(vec![(None, doc_preset)]),
    "both" => Ok(vec![
      (Some("light"), ThemePreset::EditorialLight),
      (Some("dark"), ThemePreset::EditorialDark),
    ]),
    "all" => Ok(
      ThemePreset::ALL
        .iter()
        .map(|&p| (Some(p.file_suffix()), p))
        .collect(),
    ),
    other => match ThemePreset::parse(other) {
      Some(preset) => Ok(vec![(Some(preset.file_suffix()), preset)]),
      None => Err(format!(
        "invalid --themes '{other}'; expected doc, light, dark, both, blueprint, academic, sketch, or all"
      )),
    },
  }
}

fn strip_ir_extension(fname: &str) -> &str {
  let lower = fname.to_ascii_lowercase();
  for suffix in [
    ".specdraw.yaml",
    ".specdraw.yml",
    ".specdraw.json",
    ".specdraw",
    ".yaml",
    ".yml",
    ".json",
  ] {
    if lower.ends_with(suffix) && fname.len() > suffix.len() {
      return &fname[..fname.len() - suffix.len()];
    }
  }
  fname
}

pub(crate) fn batch_output_stem(doc: &Document, input_arg: &str) -> String {
  if doc.meta.slug != "diagram" && !doc.meta.slug.trim().is_empty() {
    return doc.meta.slug.clone();
  }
  if input_arg != "-" {
    let fname = Path::new(input_arg)
      .file_name()
      .and_then(|n| n.to_str())
      .unwrap_or("diagram");
    let stripped = strip_ir_extension(fname);
    if !stripped.trim().is_empty() {
      return stripped.to_owned();
    }
  }
  doc.meta.slug.clone()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_document_variants(
  engine: &mut Engine,
  doc: &Document,
  variants: &[(Option<&'static str>, ThemePreset)],
  out_dir: &Path,
  stem: &str,
  want_svg: bool,
  want_png: bool,
  want_pdf: bool,
  want_pptx: bool,
  scale: f32,
  target: RenderTarget,
) -> Result<(bool, Vec<serde_json::Value>), String> {
  let mut outputs = Vec::with_capacity(variants.len());
  let mut all_ok = true;

  for &(suffix, preset) in variants {
    let mut themed = doc.clone();
    themed.theme.preset = preset;

    let t0 = Instant::now();
    let rendered = engine
      .render_with_target(&themed, target)
      .map_err(|e| e.to_string())?;
    let svg_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
    all_ok &= rendered.report.ok;

    let base_name = match suffix {
      Some(s) => format!("{stem}.{s}"),
      None => stem.to_owned(),
    };
    let mut files = Vec::new();

    if want_svg {
      let path = out_dir.join(format!("{base_name}.svg"));
      fs::write(&path, &rendered.svg).map_err(|e| e.to_string())?;
      files.push(path.display().to_string());
    }

    let t_exp = Instant::now();
    if want_png && want_pdf {
      let (png, pdf) = engine
        .export_png_and_pdf(&rendered, scale)
        .map_err(|e| e.to_string())?;
      let pp = out_dir.join(format!("{base_name}.png"));
      let pf = out_dir.join(format!("{base_name}.pdf"));
      fs::write(&pp, png).map_err(|e| e.to_string())?;
      fs::write(&pf, pdf).map_err(|e| e.to_string())?;
      files.push(pp.display().to_string());
      files.push(pf.display().to_string());
    } else if want_png {
      let png = engine
        .export_png(&rendered, scale)
        .map_err(|e| e.to_string())?;
      let pp = out_dir.join(format!("{base_name}.png"));
      fs::write(&pp, png).map_err(|e| e.to_string())?;
      files.push(pp.display().to_string());
    } else if want_pdf {
      let pdf = engine.export_pdf(&rendered).map_err(|e| e.to_string())?;
      let pf = out_dir.join(format!("{base_name}.pdf"));
      fs::write(&pf, pdf).map_err(|e| e.to_string())?;
      files.push(pf.display().to_string());
    }
    if want_pptx {
      let pptx = engine.export_pptx(&rendered).map_err(|e| e.to_string())?;
      let px = out_dir.join(format!("{base_name}.pptx"));
      fs::write(&px, pptx).map_err(|e| e.to_string())?;
      files.push(px.display().to_string());
    }
    let export_ms = (t_exp.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

    outputs.push(json!({
      "theme": preset.as_str(),
      "width": rendered.width,
      "height": rendered.height,
      "svg_ms": svg_ms,
      "export_ms": export_ms,
      "files": files,
      "report": rendered.report,
    }));
  }

  Ok((all_ok, outputs))
}

#[allow(clippy::too_many_arguments)]
fn render_document_progressive_variants(
  engine: &mut Engine,
  doc: &Document,
  opts: &ProgressiveOptions,
  variants: &[(Option<&'static str>, ThemePreset)],
  out_dir: &Path,
  stem: &str,
  want_svg: bool,
  want_png: bool,
  want_pdf: bool,
  want_pptx: bool,
  scale: f32,
  target: RenderTarget,
) -> Result<(bool, Vec<serde_json::Value>), String> {
  let mut outputs = Vec::with_capacity(variants.len());
  let mut all_ok = true;

  for &(suffix, preset) in variants {
    let mut themed = doc.clone();
    themed.theme.preset = preset;

    let t0 = Instant::now();
    let progressive = engine
      .render_progressive_with_target(&themed, opts, target)
      .map_err(|e| e.to_string())?;
    let svg_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
    all_ok &= progressive.report.ok;

    let base_name = match suffix {
      Some(s) => format!("{stem}.{s}"),
      None => stem.to_owned(),
    };
    let mut files = Vec::new();
    let mut stage_entries = Vec::with_capacity(progressive.frames.len());

    let t_exp = Instant::now();
    for frame in &progressive.frames {
      let step_prefix = format!("{base_name}.step-{:02}", frame.stage.index);
      let mut frame_files = Vec::new();
      if want_svg {
        let p = out_dir.join(format!("{step_prefix}.svg"));
        fs::write(&p, &frame.svg).map_err(|e| e.to_string())?;
        let s = p.display().to_string();
        frame_files.push(s.clone());
        files.push(s);
      }
      if want_png {
        let png = engine
          .export_progressive_frame_png(frame, scale)
          .map_err(|e| e.to_string())?;
        let p = out_dir.join(format!("{step_prefix}.png"));
        fs::write(&p, png).map_err(|e| e.to_string())?;
        let s = p.display().to_string();
        frame_files.push(s.clone());
        files.push(s);
      }
      if want_pdf {
        let pdf = engine
          .export_progressive_frame_pdf(frame)
          .map_err(|e| e.to_string())?;
        let p = out_dir.join(format!("{step_prefix}.pdf"));
        fs::write(&p, pdf).map_err(|e| e.to_string())?;
        let s = p.display().to_string();
        frame_files.push(s.clone());
        files.push(s);
      }
      stage_entries.push(json!({
        "index": frame.stage.index,
        "slug": frame.stage.slug,
        "title": frame.stage.title,
        "subtitle": frame.stage.subtitle,
        "is_overview": frame.stage.is_overview,
        "active_nodes": frame.stage.active_nodes,
        "active_edges": frame.stage.active_edges,
        "files": frame_files,
      }));
    }

    if want_pptx {
      let pptx = engine
        .export_progressive_pptx(&progressive)
        .map_err(|e| e.to_string())?;
      let px = out_dir.join(format!("{base_name}.pptx"));
      fs::write(&px, pptx).map_err(|e| e.to_string())?;
      files.push(px.display().to_string());
    }
    let export_ms = (t_exp.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

    outputs.push(json!({
      "theme": preset.as_str(),
      "progressive": true,
      "slide_count": progressive.frames.len(),
      "width": progressive.width,
      "height": progressive.height,
      "svg_ms": svg_ms,
      "export_ms": export_ms,
      "files": files,
      "stages": stage_entries,
      "report": progressive.report,
    }));
  }

  Ok((all_ok, outputs))
}

fn cmd_schema(args: &[String]) -> Result<ExitCode, String> {
  let mut kind: Option<DiagramKind> = None;
  let mut out_path: Option<PathBuf> = None;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw schema [--kind arch|c4|gantt|mindmap|sequence|flowchart|class|er|state] [--out PATH]"
        );
        return Ok(ExitCode::SUCCESS);
      }
      "--kind" | "-k" => {
        i += 1;
        let val = args.get(i).ok_or("--kind requires a value")?;
        kind = Some(parse_kind(val)?);
      }
      "--out" | "-o" => {
        i += 1;
        out_path = Some(PathBuf::from(args.get(i).ok_or("--out requires a path")?));
      }
      other => return Err(format!("unknown argument '{other}' in `schema`")),
    }
    i += 1;
  }

  let json_schema = match kind {
    None => document_json_schema_pretty().map_err(|e| e.to_string())?,
    Some(k) => serde_json::to_string_pretty(&diagram_kind_schema(k)).map_err(|e| e.to_string())?,
  };

  if let Some(path) = out_path {
    if let Some(parent) = path.parent()
      && !parent.as_os_str().is_empty()
    {
      fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, &json_schema).map_err(|e| e.to_string())?;
  } else {
    println!("{json_schema}");
  }

  Ok(ExitCode::SUCCESS)
}

fn read_input(path_arg: &str) -> Result<String, String> {
  if path_arg == "-" {
    let mut buf = String::new();
    io::stdin()
      .read_to_string(&mut buf)
      .map_err(|e| format!("failed reading stdin: {e}"))?;
    Ok(buf)
  } else {
    fs::read_to_string(path_arg).map_err(|e| format!("failed reading '{path_arg}': {e}"))
  }
}

fn cmd_mcp(args: &[String]) -> Result<ExitCode, String> {
  let mut font_dir: Option<PathBuf> = None;
  let mut icon_dir: Option<PathBuf> = None;
  let mut config_path: Option<PathBuf> = None;
  let mut no_config = false;
  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw mcp [--font-dir DIR] [--icon-dir DIR] [--config PATH|--no-config]"
        );
        return Ok(ExitCode::SUCCESS);
      }
      "--font-dir" => {
        i += 1;
        font_dir = Some(PathBuf::from(
          args.get(i).ok_or("--font-dir requires a directory path")?,
        ));
      }
      "--icon-dir" => {
        i += 1;
        icon_dir = Some(PathBuf::from(
          args.get(i).ok_or("--icon-dir requires a directory path")?,
        ));
      }
      "--config" => {
        i += 1;
        config_path = Some(PathBuf::from(
          args.get(i).ok_or("--config requires a file path")?,
        ));
      }
      "--no-config" => no_config = true,
      other => return Err(format!("unknown option '{other}' in `mcp`")),
    }
    i += 1;
  }

  let project_cfg = load_project_config(config_path.as_deref(), no_config, None)?;
  let engine = build_engine_with_config(
    font_dir.as_deref(),
    icon_dir.as_deref(),
    project_cfg.as_ref(),
  )?;
  let stdin = io::stdin();
  let stdout = io::stdout();
  mcp::serve_stdio_with_engine(stdin.lock(), stdout.lock(), engine)?;
  Ok(ExitCode::SUCCESS)
}

fn load_document_for_diff(
  path_arg: &str,
  from_fmt: Option<Option<SourceFormat>>,
  target_kind: ImportTargetKind,
) -> Result<(Document, Option<(SourceFormat, String)>), String> {
  let raw = read_input(path_arg)?;
  if let Some(from) = from_fmt {
    let opts = ImportOptions {
      source_name: (path_arg != "-").then(|| path_arg.to_owned()),
      target_kind,
      ..ImportOptions::default()
    };
    let imported = import_any_source(&raw, from, &opts)
      .map_err(|e| format!("import '{path_arg}' failed: {e}"))?;
    return Ok((imported.document, Some((imported.source_format, raw))));
  }
  let doc = Document::parse(&raw).map_err(|e| format!("failed parsing IR '{path_arg}': {e}"))?;
  Ok((doc, None))
}

fn cmd_check_rules(args: &[String]) -> Result<ExitCode, String> {
  let mut inputs: Vec<String> = Vec::new();
  let mut rules_path: Option<PathBuf> = None;
  let mut config_path: Option<PathBuf> = None;
  let mut from_fmt: Option<Option<SourceFormat>> = None;
  let mut target_kind = ImportTargetKind::Auto;
  let mut out_format = DiffOutputFormat::Text;
  let mut strict = false;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw check-rules <INPUT|->... [--rules PATH | --config PATH] [--from auto|mermaid|sql|cargo|openapi|compose|prisma|k8s|proto|graphql|terraform|gha] [--to auto|arch|c4|sequence|er|class] [--format text|markdown|json|--json|--markdown] [--strict]"
        );
        return Ok(ExitCode::SUCCESS);
      }
      "--rules" => {
        i += 1;
        rules_path = Some(PathBuf::from(
          args.get(i).ok_or("--rules requires a TOML file path")?,
        ));
      }
      "--config" => {
        i += 1;
        config_path = Some(PathBuf::from(
          args.get(i).ok_or("--config requires a file path")?,
        ));
      }
      "--from" => {
        i += 1;
        let val = args.get(i).ok_or(
          "--from requires a source format (auto, mermaid, sql, cargo, openapi, compose, prisma, k8s, proto, graphql, terraform, gha)",
        )?;
        let parsed = SourceFormat::parse_selector(val).ok_or_else(|| {
          format!(
            "unsupported --from format '{val}'; expected auto, mermaid, sql, cargo, openapi, compose, prisma, k8s, proto, graphql, terraform, or gha"
          )
        })?;
        from_fmt = Some(parsed);
      }
      "--to" => {
        i += 1;
        let val = args
          .get(i)
          .ok_or("--to requires a target kind (auto, arch, c4, sequence, er, class)")?;
        target_kind = ImportTargetKind::parse(val).ok_or_else(|| {
          format!(
            "unsupported --to target '{val}'; expected auto, arch, c4, sequence, er, or class"
          )
        })?;
      }
      "--format" | "-f" => {
        i += 1;
        let val = args
          .get(i)
          .ok_or("--format requires one of text, markdown, or json")?;
        out_format = DiffOutputFormat::parse(val).ok_or_else(|| {
          format!("unsupported --format '{val}'; expected text, markdown, or json")
        })?;
      }
      "--json" => out_format = DiffOutputFormat::Json,
      "--markdown" => out_format = DiffOutputFormat::Markdown,
      "--strict" => strict = true,
      val if val.starts_with('-') && val != "-" => {
        return Err(format!("unknown option '{val}' in `check-rules`"));
      }
      val => inputs.push(val.to_owned()),
    }
    i += 1;
  }

  if inputs.is_empty() {
    return Err("missing input path (use `-` to read from stdin)".into());
  }
  if inputs.iter().filter(|p| p.as_str() == "-").count() > 1 {
    return Err("stdin (`-`) can only be specified once in `check-rules`".into());
  }

  let loaded_rules = if let Some(rp) = rules_path.as_deref().or(config_path.as_deref()) {
    RulesConfig::from_file(rp).map_err(|e| e.to_string())?
  } else {
    let start = match inputs.first().map(String::as_str) {
      Some(p) if p != "-" => PathBuf::from(p),
      _ => env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    };
    RulesConfig::discover(&start)
      .map_err(|e| e.to_string())?
      .ok_or_else(|| {
        "no `specdraw.toml` found (pass `--rules <PATH>` or create `specdraw.toml` with a `[rules]` section)".to_owned()
      })?
  };

  let mut all_ok = true;
  let mut total_errors = 0usize;
  let mut total_warnings = 0usize;
  let mut file_results = Vec::with_capacity(inputs.len());
  let mut text_buf = String::new();
  let mut md_buf = String::new();

  for input_arg in &inputs {
    let (doc, source_label) = load_document_for_rules(input_arg, from_fmt, target_kind)?;
    let report = check_rules(&doc, &loaded_rules.rules);
    let passed = report.passed(strict);
    all_ok &= passed;
    total_errors += report.error_count;
    total_warnings += report.warning_count;

    if inputs.len() > 1 {
      text_buf.push_str(&format!("=== {input_arg} [{source_label}] ===\n"));
      md_buf.push_str(&format!("### `{input_arg}` (`{source_label}`)\n\n"));
    }
    text_buf.push_str(&report.format_text());
    md_buf.push_str(&report.format_markdown());
    if inputs.len() > 1 {
      md_buf.push('\n');
    }

    file_results.push(json!({
      "input": input_arg,
      "source": source_label,
      "ok": passed,
      "report": report,
    }));
  }

  match out_format {
    DiffOutputFormat::Json => {
      let payload = if file_results.len() == 1 {
        let mut single = file_results[0].clone();
        if let Some(obj) = single.as_object_mut() {
          obj.insert(
            "rules_path".to_owned(),
            json!(loaded_rules.path.display().to_string()),
          );
          obj.insert("strict".to_owned(), json!(strict));
        }
        single
      } else {
        json!({
          "ok": all_ok,
          "strict": strict,
          "rules_path": loaded_rules.path.display().to_string(),
          "rules_evaluated": loaded_rules.rules.rule_count(),
          "total_files": file_results.len(),
          "error_count": total_errors,
          "warning_count": total_warnings,
          "files": file_results,
        })
      };
      println!(
        "{}",
        serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
      );
    }
    DiffOutputFormat::Markdown => print!("{md_buf}"),
    DiffOutputFormat::Text => print!("{text_buf}"),
  }

  Ok(if all_ok {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  })
}

fn load_document_for_rules(
  path_arg: &str,
  from_fmt: Option<Option<SourceFormat>>,
  target_kind: ImportTargetKind,
) -> Result<(Document, String), String> {
  let raw = read_input(path_arg)?;
  if let Some(from) = from_fmt {
    let opts = ImportOptions {
      source_name: (path_arg != "-").then(|| path_arg.to_owned()),
      target_kind,
      ..ImportOptions::default()
    };
    let imported = import_any_source(&raw, from, &opts)
      .map_err(|e| format!("import '{path_arg}' failed: {e}"))?;
    return Ok((
      imported.document,
      imported.source_format.as_str().to_owned(),
    ));
  }

  let lower = path_arg.to_ascii_lowercase();
  let looks_like_ir_ext = lower.ends_with(".specdraw.yaml")
    || lower.ends_with(".specdraw.yml")
    || lower.ends_with(".specdraw.json")
    || lower.ends_with(".specdraw");

  if looks_like_ir_ext {
    let doc = Document::parse(&raw).map_err(|e| format!("failed parsing IR '{path_arg}': {e}"))?;
    return Ok((doc, "specdraw".to_owned()));
  }

  if let Ok(doc) = Document::parse(&raw) {
    return Ok((doc, "specdraw".to_owned()));
  }

  let src_name = (path_arg != "-").then_some(path_arg);
  if detect_source_format(&raw, src_name).is_ok() {
    let opts = ImportOptions {
      source_name: src_name.map(ToOwned::to_owned),
      target_kind,
      ..ImportOptions::default()
    };
    let imported = import_any_source(&raw, None, &opts)
      .map_err(|e| format!("import '{path_arg}' failed: {e}"))?;
    return Ok((
      imported.document,
      imported.source_format.as_str().to_owned(),
    ));
  }

  let doc = Document::parse(&raw).map_err(|e| format!("failed parsing '{path_arg}': {e}"))?;
  Ok((doc, "specdraw".to_owned()))
}

fn cmd_diff(args: &[String]) -> Result<ExitCode, String> {
  let mut positionals: Vec<String> = Vec::new();
  let mut git_range: Option<String> = None;
  let mut repo_dir: Option<PathBuf> = None;
  let mut from_fmt: Option<Option<SourceFormat>> = None;
  let mut target_kind = ImportTargetKind::Auto;
  let mut render_svg_path: Option<PathBuf> = None;
  let mut render_svg_dir: Option<PathBuf> = None;
  let mut theme_override: Option<ThemePreset> = None;
  let mut font_dir: Option<PathBuf> = None;
  let mut icon_dir: Option<PathBuf> = None;
  let mut config_path: Option<PathBuf> = None;
  let mut rules_path: Option<PathBuf> = None;
  let mut no_config = false;
  let mut out_format = DiffOutputFormat::Text;
  let mut fail_on_breaking = false;
  let mut fail_on_changes = false;
  let mut check_rules_flag = false;
  let mut fail_on_rule_violations = false;
  let mut strict_rules = false;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage:\n  specdraw diff <OLD> <NEW> [--from auto|mermaid|sql|cargo|openapi|compose|prisma|k8s|proto|graphql|terraform|gha] [--to auto|arch|c4|sequence|er|class] [--render-svg PATH] [--theme light|dark|blueprint|academic|sketch] [--font-dir DIR] [--icon-dir DIR] [--config PATH|--no-config] [--format text|markdown|json|--json|--markdown] [--fail-on-breaking] [--fail-on-changes]\n  specdraw diff --git <RANGE> [--repo DIR] [PATH...] [--from ...] [--to ...] [--render-svg PATH | --render-svg-dir DIR] [--theme ...] [--font-dir DIR] [--icon-dir DIR] [--config PATH|--no-config] [--rules PATH] [--check-rules] [--fail-on-rule-violations] [--strict-rules] [--format text|markdown|json|--json|--markdown] [--fail-on-breaking] [--fail-on-changes]"
        );
        return Ok(ExitCode::SUCCESS);
      }
      "--git" => {
        i += 1;
        git_range = Some(
          args
            .get(i)
            .ok_or("--git requires a Git range (e.g. main..HEAD, main...HEAD, or HEAD)")?
            .clone(),
        );
      }
      "--repo" => {
        i += 1;
        repo_dir = Some(PathBuf::from(
          args
            .get(i)
            .ok_or("--repo requires a Git repository directory")?,
        ));
      }
      "--font-dir" => {
        i += 1;
        font_dir = Some(PathBuf::from(
          args.get(i).ok_or("--font-dir requires a directory path")?,
        ));
      }
      "--icon-dir" => {
        i += 1;
        icon_dir = Some(PathBuf::from(
          args.get(i).ok_or("--icon-dir requires a directory path")?,
        ));
      }
      "--config" => {
        i += 1;
        config_path = Some(PathBuf::from(
          args.get(i).ok_or("--config requires a file path")?,
        ));
      }
      "--rules" => {
        i += 1;
        rules_path = Some(PathBuf::from(
          args.get(i).ok_or("--rules requires a TOML file path")?,
        ));
        check_rules_flag = true;
      }
      "--no-config" => no_config = true,
      "--check-rules" => check_rules_flag = true,
      "--fail-on-rule-violations" => {
        check_rules_flag = true;
        fail_on_rule_violations = true;
      }
      "--strict-rules" => {
        check_rules_flag = true;
        strict_rules = true;
      }
      "--from" => {
        i += 1;
        let val = args.get(i).ok_or(
          "--from requires a source format (auto, mermaid, sql, cargo, openapi, compose, prisma, k8s, proto, graphql, terraform, gha)",
        )?;
        let parsed = SourceFormat::parse_selector(val).ok_or_else(|| {
          format!(
            "unsupported --from format '{val}'; expected auto, mermaid, sql, cargo, openapi, compose, prisma, k8s, proto, graphql, terraform, or gha"
          )
        })?;
        from_fmt = Some(parsed);
      }
      "--to" => {
        i += 1;
        let val = args
          .get(i)
          .ok_or("--to requires a target kind (auto, arch, c4, sequence, er, class)")?;
        target_kind = ImportTargetKind::parse(val).ok_or_else(|| {
          format!(
            "unsupported --to target '{val}'; expected auto, arch, c4, sequence, er, or class"
          )
        })?;
      }
      "--render-svg" => {
        i += 1;
        let val = args.get(i).ok_or("--render-svg requires an output path")?;
        render_svg_path = Some(PathBuf::from(val));
      }
      "--render-svg-dir" => {
        i += 1;
        let val = args
          .get(i)
          .ok_or("--render-svg-dir requires an output directory path")?;
        render_svg_dir = Some(PathBuf::from(val));
      }
      "--theme" | "-t" => {
        i += 1;
        let val = args.get(i).ok_or("--theme requires a theme preset")?;
        let parsed = ThemePreset::parse(val).ok_or_else(|| {
          format!(
            "unsupported --theme '{val}'; expected light, dark, blueprint, academic, or sketch"
          )
        })?;
        theme_override = Some(parsed);
      }
      "--format" | "-f" => {
        i += 1;
        let val = args
          .get(i)
          .ok_or("--format requires one of text, markdown, or json")?;
        out_format = DiffOutputFormat::parse(val).ok_or_else(|| {
          format!("unsupported --format '{val}'; expected text, markdown, or json")
        })?;
      }
      "--json" => out_format = DiffOutputFormat::Json,
      "--markdown" => out_format = DiffOutputFormat::Markdown,
      "--fail-on-breaking" => fail_on_breaking = true,
      "--fail-on-changes" => fail_on_changes = true,
      other if other.starts_with('-') && other != "-" => {
        return Err(format!("unexpected argument '{other}' in `diff`"));
      }
      other => positionals.push(other.to_owned()),
    }
    i += 1;
  }

  if let Some(range) = git_range {
    let cfg_anchor = repo_dir.as_ref().map(|p| p.display().to_string());
    let project_cfg =
      load_project_config(config_path.as_deref(), no_config, cfg_anchor.as_deref())?;
    let effective_theme =
      theme_override.or_else(|| project_cfg.as_ref().and_then(|c| c.config.theme));
    let rules_config = if check_rules_flag {
      let loaded_rules = if let Some(rp) = rules_path.as_deref() {
        Some(RulesConfig::from_file(rp).map_err(|e| e.to_string())?)
      } else if let Some(cp) = config_path.as_deref() {
        Some(RulesConfig::from_file(cp).map_err(|e| e.to_string())?)
      } else if !no_config {
        let start = repo_dir
          .clone()
          .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        RulesConfig::discover(&start).map_err(|e| e.to_string())?
      } else {
        None
      };
      loaded_rules.map(|l| l.rules)
    } else {
      None
    };
    let git_opts = GitDiffOptions {
      range,
      repo_dir,
      path_filters: positionals,
      from_fmt,
      target_kind,
      render_svg_file: render_svg_path,
      render_svg_dir,
      theme: effective_theme,
      rules_config,
      strict_rules,
    };
    let report = run_git_diff(&git_opts, || {
      build_engine_with_config(
        font_dir.as_deref(),
        icon_dir.as_deref(),
        project_cfg.as_ref(),
      )
    })?;

    match out_format {
      DiffOutputFormat::Json => {
        let pretty = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        println!("{pretty}");
      }
      DiffOutputFormat::Markdown => {
        print!("{}", report.format_markdown());
      }
      DiffOutputFormat::Text => {
        print!("{}", report.format_text());
      }
    }

    if (fail_on_breaking && report.has_breaking)
      || (fail_on_changes && report.has_changes)
      || (fail_on_rule_violations && report.has_rule_violations)
    {
      return Ok(ExitCode::FAILURE);
    }
    return Ok(ExitCode::SUCCESS);
  }

  if repo_dir.is_some() || render_svg_dir.is_some() {
    return Err("--repo and --render-svg-dir require `--git <RANGE>`".to_owned());
  }

  if positionals.len() != 2 {
    return Err(
      "diff requires two inputs (`specdraw diff <OLD> <NEW>`) or `--git <RANGE>` (run `specdraw diff --help`)"
        .to_owned(),
    );
  }
  if positionals[0] == "-" && positionals[1] == "-" {
    return Err("diff cannot read both <OLD> and <NEW> from stdin (`-`)".to_owned());
  }

  let (old_doc, old_ext) = load_document_for_diff(&positionals[0], from_fmt, target_kind)?;
  let (new_doc, new_ext) = load_document_for_diff(&positionals[1], from_fmt, target_kind)?;
  let mut diff = diff_documents(&old_doc, &new_doc);
  if let (Some((old_fmt, old_raw)), Some((new_fmt, new_raw))) = (old_ext, new_ext)
    && old_fmt == new_fmt
  {
    augment_any_source_diff(new_fmt, &old_raw, &new_raw, &mut diff);
  }

  let project_cfg = load_project_config(
    config_path.as_deref(),
    no_config,
    positionals.get(1).map(String::as_str),
  )?;
  let effective_theme =
    theme_override.or_else(|| project_cfg.as_ref().and_then(|c| c.config.theme));

  let mut svg_meta: Option<serde_json::Value> = None;
  if let Some(svg_path) = &render_svg_path {
    let mut engine = build_engine_with_config(
      font_dir.as_deref(),
      icon_dir.as_deref(),
      project_cfg.as_ref(),
    )?;
    let rendered = render_diff_svg(&mut engine, &new_doc, &diff, effective_theme)
      .map_err(|e| format!("failed rendering diff SVG: {e}"))?;
    if let Some(parent) = svg_path.parent()
      && !parent.as_os_str().is_empty()
    {
      fs::create_dir_all(parent).map_err(|e| format!("failed creating output dir: {e}"))?;
    }
    fs::write(svg_path, rendered.svg.as_bytes())
      .map_err(|e| format!("failed writing '{}': {e}", svg_path.display()))?;
    svg_meta = Some(json!({
      "path": svg_path.display().to_string(),
      "width": rendered.width,
      "height": rendered.height,
    }));
  }

  match out_format {
    DiffOutputFormat::Json => {
      let mut payload = serde_json::to_value(&diff).map_err(|e| e.to_string())?;
      if let (Some(obj), Some(svg_info)) = (payload.as_object_mut(), svg_meta) {
        obj.insert("rendered_svg".to_owned(), svg_info);
      }
      let pretty = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
      println!("{pretty}");
    }
    DiffOutputFormat::Markdown => {
      println!(
        "## SpecDraw Architecture Diff\n\n```text\n{}\n```",
        diff.format_text().trim_end()
      );
      if let Some(svg_path) = &render_svg_path {
        println!("\nVisual diff SVG: `{}`", svg_path.display());
      }
    }
    DiffOutputFormat::Text => {
      print!("{}", diff.format_text());
      if let Some(svg_path) = &render_svg_path {
        println!("Wrote highlighted diff SVG: {}", svg_path.display());
      }
    }
  }

  if (fail_on_breaking && diff.has_breaking) || (fail_on_changes && diff.has_changes) {
    return Ok(ExitCode::FAILURE);
  }
  Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn all_seven_init_templates_parse_and_pass_all_eight_lint_gates() {
    let mut engine = Engine::bundled();
    for kind in [
      DiagramKind::Arch,
      DiagramKind::C4,
      DiagramKind::Gantt,
      DiagramKind::Mindmap,
      DiagramKind::Sequence,
      DiagramKind::Flowchart,
      DiagramKind::Class,
      DiagramKind::Er,
      DiagramKind::State,
    ] {
      let yaml = starter_content(kind, "starter", false).expect("starter yaml");
      let doc = Document::from_yaml(&yaml).expect("parse starter yaml");
      let report = engine.validate(&doc);
      assert!(
        report.ok,
        "starter template for {:?} must have 0 lint errors, got: {:?}",
        kind, report.diagnostics
      );
      assert_eq!(report.warning_count, 0);

      let json_str = starter_content(kind, "starter", true).expect("starter json");
      let doc_json = Document::from_json(&json_str).expect("parse starter json");
      assert_eq!(doc, doc_json);
    }
  }

  #[test]
  fn cli_import_converts_mermaid_fixtures_and_writes_zero_lint_yaml() {
    let tmp_dir = env::temp_dir().join(format!("specdraw-cli-import-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).expect("create temp dir");

    let fixtures = [
      (
        "flow",
        include_str!("../../../fixtures/mermaid/order-flow.mmd"),
        DiagramKind::Flowchart,
        true,
      ),
      (
        "sequence",
        include_str!("../../../fixtures/mermaid/oauth-sequence.mmd"),
        DiagramKind::Sequence,
        false,
      ),
      (
        "class",
        include_str!("../../../fixtures/mermaid/payment-class.mmd"),
        DiagramKind::Class,
        true,
      ),
      (
        "er",
        include_str!("../../../fixtures/mermaid/saas-billing-er.mmd"),
        DiagramKind::Er,
        true,
      ),
      (
        "state",
        include_str!("../../../fixtures/mermaid/order-state.mmd"),
        DiagramKind::State,
        false,
      ),
      (
        "mindmap",
        include_str!("../../../fixtures/mermaid/specdraw-mindmap.mmd"),
        DiagramKind::Mindmap,
        true,
      ),
      (
        "styled-flow",
        include_str!("../../../fixtures/mermaid/styled-deploy-flow.mmd"),
        DiagramKind::Flowchart,
        false,
      ),
      (
        "c4-containers",
        include_str!("../../../fixtures/mermaid/c4-containers.mmd"),
        DiagramKind::C4,
        true,
      ),
      (
        "release-gantt",
        include_str!("../../../fixtures/mermaid/release-gantt.mmd"),
        DiagramKind::Gantt,
        true,
      ),
    ];

    let mut engine = Engine::bundled();
    for (stem, src, expected_kind, strict) in fixtures {
      let mmd_path = tmp_dir.join(format!("{stem}.mmd"));
      let out_yaml = tmp_dir.join(format!("{stem}.specdraw.yaml"));
      fs::write(&mmd_path, src).expect("write mmd");

      let mut args = vec![
        "import".to_owned(),
        mmd_path.display().to_string(),
        "--from".to_owned(),
        "mermaid".to_owned(),
        "--out".to_owned(),
        out_yaml.display().to_string(),
      ];
      if strict {
        args.push("--strict".to_owned());
      }
      let code = run(&args).expect("cli import succeeds");
      assert_eq!(code, ExitCode::SUCCESS, "import failed for {stem}");

      let saved = fs::read_to_string(&out_yaml).expect("read imported yaml");
      let doc = Document::from_yaml(&saved).expect("parse imported yaml");
      assert_eq!(doc.kind(), expected_kind);
      let rep = engine.validate(&doc);
      assert!(
        rep.ok,
        "imported {stem} YAML failed lint: {:?}",
        rep.diagnostics
      );
    }

    // Verify `--enhance --as-arch` upgrades a Mermaid flowchart into zero-lint layered `arch`.
    let arch_out = tmp_dir.join("flow-as-arch.specdraw.yaml");
    let arch_code = run(&[
      "import".into(),
      tmp_dir.join("flow.mmd").display().to_string(),
      "--from".into(),
      "mermaid".into(),
      "--enhance".into(),
      "--as-arch".into(),
      "--out".into(),
      arch_out.display().to_string(),
    ])
    .expect("cli import --enhance --as-arch succeeds");
    assert_eq!(arch_code, ExitCode::SUCCESS);
    let arch_doc =
      Document::from_yaml(&fs::read_to_string(&arch_out).expect("read arch yaml")).expect("parse");
    assert_eq!(arch_doc.kind(), DiagramKind::Arch);
    assert!(engine.validate(&arch_doc).ok);

    // Verify default `--from auto` (omitted `--from`) and `--to arch` work seamlessly.
    let auto_arch_out = tmp_dir.join("flow-auto-arch.specdraw.yaml");
    let auto_code = run(&[
      "import".into(),
      tmp_dir.join("flow.mmd").display().to_string(),
      "--to".into(),
      "arch".into(),
      "--out".into(),
      auto_arch_out.display().to_string(),
    ])
    .expect("cli import --from auto --to arch succeeds");
    assert_eq!(auto_code, ExitCode::SUCCESS);
    let auto_doc =
      Document::from_yaml(&fs::read_to_string(&auto_arch_out).expect("read auto arch"))
        .expect("parse");
    assert_eq!(auto_doc.kind(), DiagramKind::Arch);
    assert!(engine.validate(&auto_doc).ok);

    // Conflicting `--as-arch` + `--to c4` must fail cleanly.
    let conflict = run(&[
      "import".into(),
      tmp_dir.join("flow.mmd").display().to_string(),
      "--as-arch".into(),
      "--to".into(),
      "c4".into(),
    ]);
    assert!(conflict.is_err());

    // Unsupported source format returns an explicit error.
    let bad = run(&[
      "import".into(),
      tmp_dir.join("flow.mmd").display().to_string(),
      "--from".into(),
      "dot".into(),
    ]);
    assert!(bad.is_err());

    // Verify S17.2 SQL DDL -> ER auto-detection across PostgreSQL, MySQL, and SQLite (`--strict`).
    for (name, sql_src) in [
      (
        "pg.sql",
        include_str!("../../../fixtures/sql/postgres-saas.sql"),
      ),
      (
        "mysql.sql",
        include_str!("../../../fixtures/sql/mysql-ecommerce.sql"),
      ),
      (
        "sqlite.sql",
        include_str!("../../../fixtures/sql/sqlite-blog.sql"),
      ),
    ] {
      let sql_path = tmp_dir.join(name);
      let er_out = tmp_dir.join(format!("{name}.specdraw.yaml"));
      fs::write(&sql_path, sql_src).expect("write sql");
      let code = run(&[
        "import".into(),
        sql_path.display().to_string(),
        "--strict".into(),
        "--out".into(),
        er_out.display().to_string(),
      ])
      .unwrap_or_else(|e| panic!("cli import {name} failed: {e}"));
      assert_eq!(code, ExitCode::SUCCESS, "strict SQL import failed: {name}");
      let doc = Document::from_yaml(&fs::read_to_string(&er_out).expect("read er yaml"))
        .expect("parse er yaml");
      assert_eq!(doc.kind(), DiagramKind::Er);
      let rep = engine.validate(&doc);
      assert!(
        rep.ok && rep.warning_count == 0,
        "imported {name} failed strict lint: {:?}",
        rep.diagnostics
      );
    }

    // Verify S17.4 OpenAPI 3.x YAML & JSON auto-detection into both Arch and Sequence (`--strict`).
    for (name, oas_src) in [
      (
        "commerce-api.yaml",
        include_str!("../../../fixtures/openapi/commerce-api.yaml"),
      ),
      (
        "webhooks-api.json",
        include_str!("../../../fixtures/openapi/webhooks-api.json"),
      ),
    ] {
      let oas_path = tmp_dir.join(name);
      fs::write(&oas_path, oas_src).expect("write openapi");

      for (to_arg, expected_kind) in [
        ("arch", DiagramKind::Arch),
        ("sequence", DiagramKind::Sequence),
      ] {
        let out_yaml = tmp_dir.join(format!("{name}-{to_arg}.specdraw.yaml"));
        let code = run(&[
          "import".into(),
          oas_path.display().to_string(),
          "--to".into(),
          to_arg.into(),
          "--strict".into(),
          "--out".into(),
          out_yaml.display().to_string(),
        ])
        .unwrap_or_else(|e| panic!("cli import {name} --to {to_arg} failed: {e}"));
        assert_eq!(
          code,
          ExitCode::SUCCESS,
          "strict OpenAPI import failed: {name} -> {to_arg}"
        );
        let doc = Document::from_yaml(&fs::read_to_string(&out_yaml).expect("read oas yaml"))
          .expect("parse oas yaml");
        assert_eq!(doc.kind(), expected_kind);
        let rep = engine.validate(&doc);
        assert!(
          rep.ok && rep.warning_count == 0,
          "imported {name} ({to_arg}) failed strict lint: {:?}",
          rep.diagnostics
        );
      }
    }

    // Verify S19.3 Docker Compose (Arch + C4) and Prisma Schema (ER) auto-detection (`--strict`).
    let compose_path = tmp_dir.join("cloud-ai-stack.compose.yaml");
    fs::write(
      &compose_path,
      include_str!("../../../fixtures/compose/cloud-ai-stack.compose.yaml"),
    )
    .expect("write compose");
    for (to_arg, expected_kind) in [("arch", DiagramKind::Arch), ("c4", DiagramKind::C4)] {
      let out_yaml = tmp_dir.join(format!("compose-{to_arg}.specdraw.yaml"));
      let code = run(&[
        "import".into(),
        compose_path.display().to_string(),
        "--to".into(),
        to_arg.into(),
        "--enhance".into(),
        "--strict".into(),
        "--out".into(),
        out_yaml.display().to_string(),
      ])
      .unwrap_or_else(|e| panic!("cli import compose --to {to_arg} failed: {e}"));
      assert_eq!(code, ExitCode::SUCCESS);
      let doc = Document::from_yaml(&fs::read_to_string(&out_yaml).expect("read compose yaml"))
        .expect("parse compose yaml");
      assert_eq!(doc.kind(), expected_kind);
      let rep = engine.validate(&doc);
      assert!(
        rep.ok && rep.warning_count == 0,
        "imported compose ({to_arg}) failed strict lint: {:?}",
        rep.diagnostics
      );
    }

    let prisma_path = tmp_dir.join("saas-billing.prisma");
    fs::write(
      &prisma_path,
      include_str!("../../../fixtures/prisma/saas-billing.prisma"),
    )
    .expect("write prisma");
    let prisma_out = tmp_dir.join("prisma-er.specdraw.yaml");
    let prisma_code = run(&[
      "import".into(),
      prisma_path.display().to_string(),
      "--strict".into(),
      "--out".into(),
      prisma_out.display().to_string(),
    ])
    .expect("cli import prisma");
    assert_eq!(prisma_code, ExitCode::SUCCESS);
    let prisma_doc =
      Document::from_yaml(&fs::read_to_string(&prisma_out).expect("read prisma yaml"))
        .expect("parse prisma yaml");
    assert_eq!(prisma_doc.kind(), DiagramKind::Er);
    let prisma_rep = engine.validate(&prisma_doc);
    assert!(
      prisma_rep.ok && prisma_rep.warning_count == 0,
      "imported prisma failed strict lint: {:?}",
      prisma_rep.diagnostics
    );

    let k8s_path = tmp_dir.join("cloud-ai-platform.k8s.yaml");
    let k8s_raw = include_str!("../../../fixtures/k8s/cloud-ai-platform.k8s.yaml");
    fs::write(&k8s_path, k8s_raw).expect("write k8s");
    for (to_arg, expected_kind) in [("arch", DiagramKind::Arch), ("c4", DiagramKind::C4)] {
      let out_yaml = tmp_dir.join(format!("k8s-{to_arg}.specdraw.yaml"));
      let code = run(&[
        "import".into(),
        k8s_path.display().to_string(),
        "--to".into(),
        to_arg.into(),
        "--strict".into(),
        "--out".into(),
        out_yaml.display().to_string(),
      ])
      .unwrap_or_else(|e| panic!("cli import k8s --to {to_arg} failed: {e}"));
      assert_eq!(code, ExitCode::SUCCESS);
      let doc = Document::from_yaml(&fs::read_to_string(&out_yaml).expect("read k8s yaml"))
        .expect("parse k8s yaml");
      assert_eq!(doc.kind(), expected_kind);
      let rep = engine.validate(&doc);
      assert!(
        rep.ok && rep.warning_count == 0,
        "imported k8s ({to_arg}) failed strict lint: {:?}",
        rep.diagnostics
      );
    }

    // Verify 2-file `specdraw diff --from k8s --fail-on-breaking` catches Service port changes.
    let k8s_mut_path = tmp_dir.join("cloud-ai-platform-mut.k8s.yaml");
    let k8s_mut = k8s_raw.replacen(
      "port: 80\n      targetPort: 8080",
      "port: 8081\n      targetPort: 8080",
      1,
    );
    fs::write(&k8s_mut_path, &k8s_mut).expect("write mutated k8s");
    let diff_code = run(&[
      "diff".into(),
      k8s_path.display().to_string(),
      k8s_mut_path.display().to_string(),
      "--from".into(),
      "k8s".into(),
      "--fail-on-breaking".into(),
      "--json".into(),
    ])
    .expect("cli diff k8s");
    assert_eq!(
      diff_code,
      ExitCode::FAILURE,
      "K8s service port change must exit non-zero under --fail-on-breaking"
    );

    // Verify Protobuf & GraphQL CLI import across class/er/sequence with --strict.
    let proto_path = tmp_dir.join("orders.proto");
    fs::write(
      &proto_path,
      include_str!("../../../fixtures/proto/orders.proto"),
    )
    .expect("write proto");
    for (to_arg, expected_kind) in [
      ("class", DiagramKind::Class),
      ("er", DiagramKind::Er),
      ("sequence", DiagramKind::Sequence),
    ] {
      let out_yaml = tmp_dir.join(format!("proto-{to_arg}.specdraw.yaml"));
      let code = run(&[
        "import".into(),
        proto_path.display().to_string(),
        "--to".into(),
        to_arg.into(),
        "--strict".into(),
        "--out".into(),
        out_yaml.display().to_string(),
      ])
      .unwrap_or_else(|e| panic!("cli import proto --to {to_arg} failed: {e}"));
      assert_eq!(code, ExitCode::SUCCESS);
      let doc = Document::from_yaml(&fs::read_to_string(&out_yaml).expect("read proto yaml"))
        .expect("parse proto yaml");
      assert_eq!(doc.kind(), expected_kind);
    }

    let gql_path = tmp_dir.join("commerce.graphql");
    fs::write(
      &gql_path,
      include_str!("../../../fixtures/graphql/commerce.graphql"),
    )
    .expect("write gql");
    for (to_arg, expected_kind) in [
      ("class", DiagramKind::Class),
      ("er", DiagramKind::Er),
      ("sequence", DiagramKind::Sequence),
    ] {
      let out_yaml = tmp_dir.join(format!("gql-{to_arg}.specdraw.yaml"));
      let code = run(&[
        "import".into(),
        gql_path.display().to_string(),
        "--to".into(),
        to_arg.into(),
        "--strict".into(),
        "--out".into(),
        out_yaml.display().to_string(),
      ])
      .unwrap_or_else(|e| panic!("cli import graphql --to {to_arg} failed: {e}"));
      assert_eq!(code, ExitCode::SUCCESS);
      let doc = Document::from_yaml(&fs::read_to_string(&out_yaml).expect("read gql yaml"))
        .expect("parse gql yaml");
      assert_eq!(doc.kind(), expected_kind);
    }

    let _ = fs::remove_dir_all(&tmp_dir);
  }

  #[test]
  fn specdraw_single_extension_alias_works_for_stem_format_and_validate() {
    let tmp_dir = env::temp_dir().join(format!("specdraw-alias-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).expect("create temp dir");

    let starter_yaml = starter_content(DiagramKind::Flowchart, "diagram", false).expect("yaml");
    let doc = Document::from_yaml(&starter_yaml).expect("parse starter");
    let starter_json = doc.to_json_pretty().expect("json");

    assert_eq!(batch_output_stem(&doc, "docs/order.specdraw"), "order");
    assert_eq!(batch_output_stem(&doc, "docs/ORDER.SPECDRAW"), "ORDER");
    assert_eq!(batch_output_stem(&doc, "docs/order.specdraw.yaml"), "order");
    assert!(!detect_is_json("order.specdraw", &starter_yaml));
    assert!(detect_is_json("order.specdraw", &starter_json));

    let yaml_alias = tmp_dir.join("flow-yaml.specdraw");
    let json_alias = tmp_dir.join("flow-json.specdraw");
    fs::write(&yaml_alias, &starter_yaml).expect("write yaml .specdraw");
    fs::write(&json_alias, &starter_json).expect("write json .specdraw");

    assert_eq!(
      run(&[
        "validate".into(),
        yaml_alias.display().to_string(),
        "--strict".into()
      ])
      .expect("validate yaml .specdraw"),
      ExitCode::SUCCESS
    );
    assert_eq!(
      run(&[
        "validate".into(),
        json_alias.display().to_string(),
        "--strict".into()
      ])
      .expect("validate json .specdraw"),
      ExitCode::SUCCESS
    );

    // Format in-place preserves JSON encoding on a JSON-encoded `.specdraw` file.
    assert_eq!(
      run(&[
        "fmt".into(),
        json_alias.display().to_string(),
        "--in-place".into()
      ])
      .expect("fmt json .specdraw"),
      ExitCode::SUCCESS
    );
    let after_fmt = fs::read_to_string(&json_alias).expect("read formatted .specdraw");
    assert!(after_fmt.trim_start().starts_with('{'));

    let _ = fs::remove_dir_all(&tmp_dir);
  }
}
