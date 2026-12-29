//! Event-driven debounced file watcher for `specdraw watch`.
//!
//! Keeps a single `Engine::bundled()` alive across saves, watches parent
//! directories so atomic temp-file + rename writes reliably trigger renders,
//! and blocks in `mpsc::Receiver::recv()` while idle (zero polling wakeups).

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecursiveMode, Watcher};
use serde_json::json;
use specdraw_core::config::LoadedProjectConfig;
use specdraw_core::ir::{Document, syntax_error_report, syntax_error_report_from_message};
use specdraw_core::render::{Engine, RenderTarget};

use crate::{
  batch_output_stem, build_engine_with_config, load_project_config, parse_formats_arg,
  render_document_variants, resolve_theme_variants, validate_export_scale, validate_themes_arg,
};

const MIN_DEBOUNCE_MS: u64 = 10;
const MAX_DEBOUNCE_MS: u64 = 10_000;
const DEFAULT_DEBOUNCE_MS: u64 = 120;

#[derive(Debug, Clone)]
struct WatchedTarget {
  display: String,
  canonical_path: PathBuf,
  parent_dir: PathBuf,
  file_name: OsString,
}

#[derive(Debug)]
struct WatchConfig {
  inputs: Vec<String>,
  out_dir: Option<PathBuf>,
  font_dir: Option<PathBuf>,
  icon_dir: Option<PathBuf>,
  config_path: Option<PathBuf>,
  no_config: bool,
  stem_override: Option<String>,
  formats_arg: Option<String>,
  themes_arg: Option<String>,
  scale: Option<f32>,
  debounce: Duration,
  strict: Option<bool>,
  json_output: bool,
}

struct ResolvedWatchConfig {
  input_count: usize,
  out_dir: PathBuf,
  stem_override: Option<String>,
  want_svg: bool,
  want_png: bool,
  want_pdf: bool,
  want_pptx: bool,
  themes_arg: String,
  scale: f32,
  debounce: Duration,
  strict: bool,
  json_output: bool,
  project_cfg: Option<LoadedProjectConfig>,
}

pub(crate) fn cmd_watch(args: &[String]) -> Result<ExitCode, String> {
  let Some(raw_cfg) = parse_watch_args(args)? else {
    return Ok(ExitCode::SUCCESS);
  };

  let project_cfg = load_project_config(
    raw_cfg.config_path.as_deref(),
    raw_cfg.no_config,
    raw_cfg.inputs.first().map(String::as_str),
  )?;
  let out_dir = raw_cfg
    .out_dir
    .clone()
    .or_else(|| project_cfg.as_ref().and_then(|c| c.resolved_out_dir()))
    .unwrap_or_else(|| PathBuf::from("."));
  let formats_str = raw_cfg
    .formats_arg
    .clone()
    .or_else(|| {
      project_cfg
        .as_ref()
        .and_then(|c| c.config.render_formats_csv())
    })
    .unwrap_or_else(|| String::from("svg"));
  let (want_svg, want_png, want_pdf, want_pptx) = parse_formats_arg(&formats_str)?;
  let themes_arg = raw_cfg
    .themes_arg
    .clone()
    .or_else(|| {
      project_cfg
        .as_ref()
        .and_then(|c| c.config.render.themes.clone())
    })
    .unwrap_or_else(|| String::from("doc"));
  validate_themes_arg(&themes_arg)?;
  let scale = raw_cfg
    .scale
    .or_else(|| project_cfg.as_ref().and_then(|c| c.config.render.scale))
    .unwrap_or(2.0);
  let strict = raw_cfg
    .strict
    .or_else(|| project_cfg.as_ref().and_then(|c| c.config.strict))
    .unwrap_or(false);

  let mut engine = build_engine_with_config(
    raw_cfg.font_dir.as_deref(),
    raw_cfg.icon_dir.as_deref(),
    project_cfg.as_ref(),
  )?;
  let cfg = ResolvedWatchConfig {
    input_count: raw_cfg.inputs.len(),
    out_dir,
    stem_override: raw_cfg.stem_override,
    want_svg,
    want_png,
    want_pdf,
    want_pptx,
    themes_arg,
    scale,
    debounce: raw_cfg.debounce,
    strict,
    json_output: raw_cfg.json_output,
    project_cfg,
  };

  fs::create_dir_all(&cfg.out_dir).map_err(|e| e.to_string())?;

  let mut targets = Vec::with_capacity(raw_cfg.inputs.len());
  let mut seen_paths = HashSet::new();
  for input in &raw_cfg.inputs {
    let target = resolve_watched_target(input)?;
    if seen_paths.insert(target.canonical_path.clone()) {
      targets.push(target);
    }
  }

  let render_target =
    RenderTarget::from_outputs(cfg.want_svg || cfg.want_pptx, cfg.want_png || cfg.want_pdf);

  let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
  let mut watcher = notify::recommended_watcher(move |res| {
    let _ = tx.send(res);
  })
  .map_err(|e| format!("failed to initialize file watcher: {e}"))?;

  let mut watched_parents = HashSet::new();
  for target in &targets {
    if watched_parents.insert(target.parent_dir.clone()) {
      watcher
        .watch(&target.parent_dir, RecursiveMode::NonRecursive)
        .map_err(|e| {
          format!(
            "failed to watch directory '{}': {e}",
            target.parent_dir.display()
          )
        })?;
    }
  }

  if !cfg.json_output {
    eprintln!(
      "specdraw watch: monitoring {} file(s) -> {} (debounce {}ms; Ctrl-C to stop)",
      targets.len(),
      cfg.out_dir.display(),
      cfg.debounce.as_millis()
    );
  }

  // Initial render pass before entering idle wait.
  for target in &targets {
    let event = render_watched_target(&mut engine, target, &cfg, render_target, "initial");
    emit_watch_event(&event, cfg.json_output)?;
  }

  let mut pending: HashMap<PathBuf, Instant> = HashMap::new();
  loop {
    let incoming = match next_deadline(&pending) {
      None => match rx.recv() {
        Ok(res) => Some(res),
        Err(_) => break,
      },
      Some(deadline) => {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
          None
        } else {
          match rx.recv_timeout(remaining) {
            Ok(res) => Some(res),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
          }
        }
      }
    };

    if let Some(fs_res) = incoming {
      match fs_res {
        Ok(event) => {
          if matches!(
            event.kind,
            EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) | EventKind::Any
          ) {
            let deadline = Instant::now() + cfg.debounce;
            for target in &targets {
              if event_matches_target(&event, target) {
                pending.insert(target.canonical_path.clone(), deadline);
              }
            }
          }
        }
        Err(err) => {
          let payload = json!({
            "event": "watcher_error",
            "ok": false,
            "error": err.to_string(),
          });
          emit_watch_event(&payload, cfg.json_output)?;
        }
      }
    }

    let due = take_due_paths(&mut pending, Instant::now());
    for path in due {
      if let Some(target) = targets.iter().find(|t| t.canonical_path == path) {
        let payload = render_watched_target(&mut engine, target, &cfg, render_target, "change");
        emit_watch_event(&payload, cfg.json_output)?;
      }
    }
  }

  drop(watcher);
  Ok(ExitCode::SUCCESS)
}

fn parse_watch_args(args: &[String]) -> Result<Option<WatchConfig>, String> {
  let mut inputs: Vec<String> = Vec::new();
  let mut out_dir: Option<PathBuf> = None;
  let mut font_dir: Option<PathBuf> = None;
  let mut icon_dir: Option<PathBuf> = None;
  let mut config_path: Option<PathBuf> = None;
  let mut no_config = false;
  let mut stem_override: Option<String> = None;
  let mut formats_arg: Option<String> = None;
  let mut themes_arg: Option<String> = None;
  let mut scale: Option<f32> = None;
  let mut debounce_ms = DEFAULT_DEBOUNCE_MS;
  let mut strict: Option<bool> = None;
  let mut json_output = false;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw watch <INPUT>... [--out-dir DIR] [--font-dir DIR] [--icon-dir DIR] [--config PATH|--no-config] [--stem NAME] [--formats svg,png,pdf,pptx] [--themes doc|light|dark|both|blueprint|academic|sketch|all] [--scale 0.25..=8.0] [--debounce-ms 10..=10000] [--strict|--no-strict] [--json]"
        );
        return Ok(None);
      }
      "--out-dir" | "-o" => {
        i += 1;
        out_dir = Some(PathBuf::from(
          args.get(i).ok_or("--out-dir requires a path")?,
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
      "--no-config" => no_config = true,
      "--stem" => {
        i += 1;
        stem_override = Some(args.get(i).ok_or("--stem requires a name")?.clone());
      }
      "--formats" | "-f" => {
        i += 1;
        let val = args.get(i).ok_or("--formats requires a list")?.clone();
        parse_formats_arg(&val)?;
        formats_arg = Some(val);
      }
      "--themes" | "-t" => {
        i += 1;
        let val = args
          .get(i)
          .ok_or("--themes requires doc|light|dark|both|blueprint|academic|sketch|all")?
          .clone();
        validate_themes_arg(&val)?;
        themes_arg = Some(val);
      }
      "--scale" => {
        i += 1;
        let raw_s = args.get(i).ok_or("--scale requires a number")?;
        let parsed = raw_s
          .parse::<f32>()
          .map_err(|_| format!("invalid --scale '{raw_s}'"))?;
        scale = Some(validate_export_scale(parsed)?);
      }
      "--debounce-ms" => {
        i += 1;
        let raw_d = args.get(i).ok_or("--debounce-ms requires an integer")?;
        let parsed = raw_d
          .parse::<u64>()
          .map_err(|_| format!("invalid --debounce-ms '{raw_d}'"))?;
        if !(MIN_DEBOUNCE_MS..=MAX_DEBOUNCE_MS).contains(&parsed) {
          return Err(format!(
            "invalid --debounce-ms {parsed}; expected {MIN_DEBOUNCE_MS}..={MAX_DEBOUNCE_MS}"
          ));
        }
        debounce_ms = parsed;
      }
      "--strict" => strict = Some(true),
      "--no-strict" => strict = Some(false),
      "--json" => json_output = true,
      "-" => {
        return Err("stdin (`-`) cannot be watched; pass one or more file paths".into());
      }
      val if val.starts_with('-') => {
        return Err(format!("unknown option '{val}' in `watch`"));
      }
      val => inputs.push(val.to_owned()),
    }
    i += 1;
  }

  if inputs.is_empty() {
    return Err("missing input file path(s) for `watch`".into());
  }
  if inputs.len() > 1 && stem_override.is_some() {
    return Err("--stem cannot be used with multiple inputs in `watch`".into());
  }

  Ok(Some(WatchConfig {
    inputs,
    out_dir,
    font_dir,
    icon_dir,
    config_path,
    no_config,
    stem_override,
    formats_arg,
    themes_arg,
    scale,
    debounce: Duration::from_millis(debounce_ms),
    strict,
    json_output,
  }))
}

fn resolve_watched_target(input: &str) -> Result<WatchedTarget, String> {
  let raw_path = PathBuf::from(input);
  let abs_path = if raw_path.is_absolute() {
    raw_path
  } else {
    std::env::current_dir()
      .map_err(|e| format!("failed resolving current directory: {e}"))?
      .join(raw_path)
  };
  let file_name = abs_path
    .file_name()
    .ok_or_else(|| format!("watched path has no file name: '{input}'"))?
    .to_os_string();
  let raw_parent = abs_path
    .parent()
    .ok_or_else(|| format!("watched path has no parent directory: '{input}'"))?;
  let parent_dir = raw_parent
    .canonicalize()
    .map_err(|e| format!("cannot watch parent directory of '{input}': {e}"))?;
  let canonical_path = parent_dir.join(&file_name);

  Ok(WatchedTarget {
    display: input.to_owned(),
    canonical_path,
    parent_dir,
    file_name,
  })
}

fn event_matches_target(event: &Event, target: &WatchedTarget) -> bool {
  event.paths.iter().any(|p| {
    if p == &target.canonical_path {
      return true;
    }
    if p.file_name() != Some(target.file_name.as_os_str()) {
      return false;
    }
    match p.parent().and_then(|dir| dir.canonicalize().ok()) {
      Some(dir) => dir == target.parent_dir,
      None => true,
    }
  })
}

fn next_deadline(pending: &HashMap<PathBuf, Instant>) -> Option<Instant> {
  pending.values().copied().min()
}

fn take_due_paths(pending: &mut HashMap<PathBuf, Instant>, now: Instant) -> Vec<PathBuf> {
  let mut due: Vec<PathBuf> = pending
    .iter()
    .filter(|(_, deadline)| **deadline <= now)
    .map(|(path, _)| path.clone())
    .collect();
  due.sort();
  for path in &due {
    pending.remove(path);
  }
  due
}

fn render_watched_target(
  engine: &mut Engine,
  target: &WatchedTarget,
  cfg: &ResolvedWatchConfig,
  render_target: RenderTarget,
  trigger: &'static str,
) -> serde_json::Value {
  if !target.canonical_path.exists() {
    return json!({
      "event": "file_missing",
      "trigger": trigger,
      "input": target.display,
      "ok": false,
      "outputs": [],
      "error": format!("file removed or missing: '{}'", target.display),
    });
  }

  let raw = match fs::read_to_string(&target.canonical_path) {
    Ok(text) => text,
    Err(err) => {
      return json!({
        "event": "render",
        "trigger": trigger,
        "input": target.display,
        "ok": false,
        "outputs": [],
        "report": syntax_error_report_from_message(
          None,
          format!("failed reading '{}': {err}", target.display),
        ),
      });
    }
  };

  let mut doc = match Document::parse(&raw) {
    Ok(d) => d,
    Err(err) => {
      return json!({
        "event": "render",
        "trigger": trigger,
        "input": target.display,
        "ok": false,
        "outputs": [],
        "report": syntax_error_report(&raw, &err),
      });
    }
  };
  if let Some(pcfg) = cfg.project_cfg.as_ref() {
    pcfg.config.apply_to_document(&mut doc, Some(&raw));
  }

  let ir_report = doc.validate_with_icons(engine.icons());
  if !ir_report.ok || (cfg.strict && ir_report.warning_count > 0) {
    return json!({
      "event": "render",
      "trigger": trigger,
      "input": target.display,
      "ok": false,
      "outputs": [],
      "report": ir_report,
    });
  }

  let variants = match resolve_theme_variants(&cfg.themes_arg, doc.theme.preset) {
    Ok(v) => v,
    Err(err) => {
      return json!({
        "event": "render",
        "trigger": trigger,
        "input": target.display,
        "ok": false,
        "outputs": [],
        "error": err,
      });
    }
  };

  let stem = if let Some(explicit) = &cfg.stem_override {
    explicit.clone()
  } else if cfg.input_count > 1 {
    batch_output_stem(&doc, &target.display)
  } else {
    doc.meta.slug.clone()
  };

  match render_document_variants(
    engine,
    &doc,
    &variants,
    &cfg.out_dir,
    &stem,
    cfg.want_svg,
    cfg.want_png,
    cfg.want_pdf,
    cfg.want_pptx,
    cfg.scale,
    render_target,
  ) {
    Ok((variants_ok, outputs)) => {
      let has_warnings = outputs.iter().any(|item| {
        item["report"]["warning_count"]
          .as_u64()
          .is_some_and(|w| w > 0)
      });
      let ok = variants_ok && (!cfg.strict || !has_warnings);
      json!({
        "event": "render",
        "trigger": trigger,
        "input": target.display,
        "ok": ok,
        "outputs": outputs,
      })
    }
    Err(err) => json!({
      "event": "render",
      "trigger": trigger,
      "input": target.display,
      "ok": false,
      "outputs": [],
      "error": err,
    }),
  }
}

fn emit_watch_event(payload: &serde_json::Value, json_output: bool) -> Result<(), String> {
  if json_output {
    let mut stdout = io::stdout().lock();
    let line = serde_json::to_string(payload).map_err(|e| e.to_string())?;
    writeln!(stdout, "{line}").map_err(|e| e.to_string())?;
    stdout.flush().map_err(|e| e.to_string())?;
    return Ok(());
  }

  let input = payload["input"].as_str().unwrap_or("<watcher>");
  let trigger = payload["trigger"].as_str().unwrap_or("event");
  let ok = payload["ok"].as_bool().unwrap_or(false);
  if ok {
    let mut files = Vec::new();
    let mut total_ms = 0.0_f64;
    if let Some(outputs) = payload["outputs"].as_array() {
      for item in outputs {
        total_ms += item["svg_ms"].as_f64().unwrap_or(0.0);
        total_ms += item["export_ms"].as_f64().unwrap_or(0.0);
        if let Some(arr) = item["files"].as_array() {
          for f in arr {
            if let Some(s) = f.as_str() {
              files.push(s.to_owned());
            }
          }
        }
      }
    }
    eprintln!(
      "[ok] ({trigger}) {input} -> {} ({total_ms:.1}ms)",
      files.join(", ")
    );
  } else if let Some(err) = payload["error"].as_str() {
    eprintln!("[err] ({trigger}) {input}: {err}");
  } else {
    let err_count = payload["report"]["error_count"].as_u64().unwrap_or(0);
    let warn_count = payload["report"]["warning_count"].as_u64().unwrap_or(0);
    eprintln!("[err] ({trigger}) {input}: {err_count} error(s), {warn_count} warning(s)");
    if let Some(diags) = payload["report"]["diagnostics"].as_array() {
      for d in diags.iter().take(5) {
        let code = d["code"].as_str().unwrap_or("LINT");
        let msg = d["message"].as_str().unwrap_or("");
        eprintln!("  [{code}] {msg}");
      }
    }
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parse_watch_args_validates_bounds_and_rejects_stdin() {
    assert!(parse_watch_args(&[]).is_err());
    assert!(parse_watch_args(&["-".into()]).is_err());
    assert!(parse_watch_args(&["a.yaml".into(), "--debounce-ms".into(), "5".into()]).is_err());
    assert!(parse_watch_args(&["a.yaml".into(), "--debounce-ms".into(), "50000".into()]).is_err());
    assert!(parse_watch_args(&["a.yaml".into(), "--scale".into(), "0".into()]).is_err());
    assert!(
      parse_watch_args(&[
        "a.yaml".into(),
        "b.yaml".into(),
        "--stem".into(),
        "same".into()
      ])
      .is_err()
    );

    let cfg = parse_watch_args(&[
      "a.yaml".into(),
      "--out-dir".into(),
      "/tmp/out".into(),
      "--formats".into(),
      "svg,png".into(),
      "--themes".into(),
      "both".into(),
      "--debounce-ms".into(),
      "80".into(),
      "--strict".into(),
      "--json".into(),
    ])
    .expect("valid watch args")
    .expect("not help");
    assert_eq!(cfg.inputs, vec!["a.yaml"]);
    assert_eq!(cfg.formats_arg.as_deref(), Some("svg,png"));
    assert_eq!(cfg.debounce, Duration::from_millis(80));
    assert_eq!(cfg.strict, Some(true));
    assert!(cfg.json_output);
  }

  #[test]
  fn take_due_paths_returns_only_expired_entries_sorted() {
    let now = Instant::now();
    let mut pending = HashMap::new();
    pending.insert(PathBuf::from("/tmp/b.yaml"), now - Duration::from_millis(5));
    pending.insert(
      PathBuf::from("/tmp/a.yaml"),
      now - Duration::from_millis(10),
    );
    pending.insert(
      PathBuf::from("/tmp/c.yaml"),
      now + Duration::from_millis(500),
    );

    let due = take_due_paths(&mut pending, now);
    assert_eq!(
      due,
      vec![PathBuf::from("/tmp/a.yaml"), PathBuf::from("/tmp/b.yaml")]
    );
    assert_eq!(pending.len(), 1);
    assert!(pending.contains_key(&PathBuf::from("/tmp/c.yaml")));
  }
}
