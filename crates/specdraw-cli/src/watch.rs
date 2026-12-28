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
use specdraw_core::ir::{Document, syntax_error_report, syntax_error_report_from_message};
use specdraw_core::render::{Engine, RenderTarget};

use crate::{
  batch_output_stem, build_engine, parse_formats_arg, render_document_variants,
  resolve_theme_variants, validate_export_scale, validate_themes_arg,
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
  out_dir: PathBuf,
  font_dir: Option<PathBuf>,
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
}

pub(crate) fn cmd_watch(args: &[String]) -> Result<ExitCode, String> {
  let Some(cfg) = parse_watch_args(args)? else {
    return Ok(ExitCode::SUCCESS);
  };

  fs::create_dir_all(&cfg.out_dir).map_err(|e| e.to_string())?;

  let mut targets = Vec::with_capacity(cfg.inputs.len());
  let mut seen_paths = HashSet::new();
  for input in &cfg.inputs {
    let target = resolve_watched_target(input)?;
    if seen_paths.insert(target.canonical_path.clone()) {
      targets.push(target);
    }
  }

  let mut engine = build_engine(cfg.font_dir.as_deref())?;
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
  let mut out_dir = PathBuf::from(".");
  let mut font_dir: Option<PathBuf> = None;
  let mut stem_override: Option<String> = None;
  let mut formats_arg = String::from("svg");
  let mut themes_arg = String::from("doc");
  let mut scale = 2.0_f32;
  let mut debounce_ms = DEFAULT_DEBOUNCE_MS;
  let mut strict = false;
  let mut json_output = false;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw watch <INPUT>... [--out-dir DIR] [--font-dir DIR] [--stem NAME] [--formats svg,png,pdf,pptx] [--themes doc|light|dark|both|blueprint|academic|sketch|all] [--scale 0.25..=8.0] [--debounce-ms 10..=10000] [--strict] [--json]"
        );
        return Ok(None);
      }
      "--out-dir" | "-o" => {
        i += 1;
        out_dir = PathBuf::from(args.get(i).ok_or("--out-dir requires a path")?);
      }
      "--font-dir" => {
        i += 1;
        font_dir = Some(PathBuf::from(
          args.get(i).ok_or("--font-dir requires a directory path")?,
        ));
      }
      "--stem" => {
        i += 1;
        stem_override = Some(args.get(i).ok_or("--stem requires a name")?.clone());
      }
      "--formats" | "-f" => {
        i += 1;
        formats_arg = args.get(i).ok_or("--formats requires a list")?.clone();
      }
      "--themes" | "-t" => {
        i += 1;
        themes_arg = args
          .get(i)
          .ok_or("--themes requires doc|light|dark|both|blueprint|academic|sketch|all")?
          .clone();
      }
      "--scale" => {
        i += 1;
        let raw_s = args.get(i).ok_or("--scale requires a number")?;
        let parsed = raw_s
          .parse::<f32>()
          .map_err(|_| format!("invalid --scale '{raw_s}'"))?;
        scale = validate_export_scale(parsed)?;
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
      "--strict" => strict = true,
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

  let (want_svg, want_png, want_pdf, want_pptx) = parse_formats_arg(&formats_arg)?;
  validate_themes_arg(&themes_arg)?;

  Ok(Some(WatchConfig {
    inputs,
    out_dir,
    font_dir,
    stem_override,
    want_svg,
    want_png,
    want_pdf,
    want_pptx,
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
  cfg: &WatchConfig,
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

  let doc = match Document::parse(&raw) {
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

  let ir_report = doc.validate();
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
  } else if cfg.inputs.len() > 1 {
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
    assert!(cfg.want_svg && cfg.want_png && !cfg.want_pdf);
    assert_eq!(cfg.debounce, Duration::from_millis(80));
    assert!(cfg.strict && cfg.json_output);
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
