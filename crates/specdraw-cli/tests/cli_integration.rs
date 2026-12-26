//! End-to-end integration tests for the `specdraw` CLI binary (`convert`, `fmt`,
//! batch `validate`/`render`, `render --stdout`, and strict `--scale` validation).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use specdraw_core::ir::{DiagramKind, Document};

const BIN: &str = env!("CARGO_BIN_EXE_specdraw");
const FIXTURE_FLOWCHART: &str = include_str!("../../../fixtures/flowchart-ecommerce.specdraw.yaml");
const FIXTURE_ARCH: &str = include_str!("../../../fixtures/arch-engine.specdraw.yaml");

fn temp_dir(tag: &str) -> PathBuf {
  let nanos = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_nanos())
    .unwrap_or(0);
  let dir = std::env::temp_dir().join(format!(
    "specdraw-cli-integ-{tag}-{}-{nanos}",
    std::process::id()
  ));
  fs::create_dir_all(&dir).expect("create temp test dir");
  dir
}

#[test]
fn cli_convert_upgrades_flowchart_to_arch_and_rejects_invalid_targets() {
  let dir = temp_dir("convert");
  let flow_path = dir.join("flow.specdraw.yaml");
  let arch_out = dir.join("converted.specdraw.yaml");
  fs::write(&flow_path, FIXTURE_FLOWCHART).expect("write flow fixture");

  let out = Command::new(BIN)
    .args([
      "convert",
      &flow_path.display().to_string(),
      "--to",
      "arch",
      "--out",
      &arch_out.display().to_string(),
    ])
    .output()
    .expect("run specdraw convert");
  assert!(
    out.status.success(),
    "convert failed: stdout={} stderr={}",
    String::from_utf8_lossy(&out.stdout),
    String::from_utf8_lossy(&out.stderr)
  );
  let manifest: Value = serde_json::from_slice(&out.stdout).expect("parse convert manifest");
  assert_eq!(manifest["ok"], true);
  assert_eq!(manifest["from_kind"], "flowchart");
  assert_eq!(manifest["to_kind"], "arch");

  let saved = fs::read_to_string(&arch_out).expect("read converted arch");
  let doc = Document::from_yaml(&saved).expect("parse converted yaml");
  assert_eq!(doc.kind(), DiagramKind::Arch);

  // Piping to stdout in JSON format without `--out` yields valid JSON Document.
  let pipe_out = Command::new(BIN)
    .args([
      "convert",
      &flow_path.display().to_string(),
      "--to",
      "arch",
      "--format",
      "json",
    ])
    .output()
    .expect("run convert json stdout");
  assert!(pipe_out.status.success());
  let json_doc = Document::from_json(&String::from_utf8(pipe_out.stdout).expect("utf8"))
    .expect("parse stdout json");
  assert_eq!(json_doc.kind(), DiagramKind::Arch);

  // Unsupported target kind must exit non-zero.
  let bad = Command::new(BIN)
    .args(["convert", &flow_path.display().to_string(), "--to", "er"])
    .output()
    .expect("run bad convert");
  assert!(!bad.status.success());

  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_fmt_canonicalizes_yaml_json_and_prunes_orphan_overrides_in_place() {
  let dir = temp_dir("fmt");
  let dirty_yaml = format!(
    "{FIXTURE_FLOWCHART}\noverrides:\n  nodes:\n    stale_deleted_node: {{ dx: 16 }}\n    start: {{ dx: 8 }}\n  edges:\n    \"ghost->none\": {{ label_dx: 4 }}\n"
  );
  let path = dir.join("dirty.specdraw.yaml");
  fs::write(&path, &dirty_yaml).expect("write dirty yaml");

  // 1. Prune orphan overrides in-place while preserving valid `start` override.
  let out = Command::new(BIN)
    .args([
      "fmt",
      &path.display().to_string(),
      "--prune-overrides",
      "--in-place",
    ])
    .output()
    .expect("run specdraw fmt");
  assert!(
    out.status.success(),
    "fmt failed: {}",
    String::from_utf8_lossy(&out.stderr)
  );
  let summary: Value = serde_json::from_slice(&out.stdout).expect("parse fmt summary");
  assert_eq!(summary["ok"], true);
  assert_eq!(summary["files"][0]["changed"], true);
  let pruned = summary["files"][0]["pruned_overrides"]
    .as_array()
    .expect("pruned array");
  assert_eq!(pruned.len(), 2);

  let cleaned = fs::read_to_string(&path).expect("read formatted yaml");
  let doc = Document::from_yaml(&cleaned).expect("parse cleaned yaml");
  assert!(doc.overrides.nodes.contains_key("start"));
  assert!(!doc.overrides.nodes.contains_key("stale_deleted_node"));
  assert!(doc.overrides.edges.is_empty());

  // 2. Convert YAML -> JSON to stdout.
  let to_json = Command::new(BIN)
    .args(["fmt", &path.display().to_string(), "--format", "json"])
    .output()
    .expect("run fmt --format json");
  assert!(to_json.status.success());
  let parsed_json =
    Document::from_json(&String::from_utf8(to_json.stdout).expect("utf8")).expect("parse json");
  assert_eq!(parsed_json, doc);

  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_batch_validate_and_render_plus_stdout_and_strict_scale_validation() {
  let dir = temp_dir("batch");
  let f1 = dir.join("arch.specdraw.yaml");
  let f2 = dir.join("flow.specdraw.yaml");
  let out_dir = dir.join("out");
  fs::write(&f1, FIXTURE_ARCH).expect("write f1");
  fs::write(&f2, FIXTURE_FLOWCHART).expect("write f2");

  // 1. Batch validate shares single Engine and emits structured batch JSON.
  let val_out = Command::new(BIN)
    .args([
      "validate",
      &f1.display().to_string(),
      &f2.display().to_string(),
      "--strict",
    ])
    .output()
    .expect("run batch validate");
  assert!(
    val_out.status.success(),
    "batch validate failed: stdout={} stderr={}",
    String::from_utf8_lossy(&val_out.stdout),
    String::from_utf8_lossy(&val_out.stderr)
  );
  let val_json: Value = serde_json::from_slice(&val_out.stdout).expect("parse batch validate json");
  assert_eq!(val_json["ok"], true);
  assert_eq!(val_json["total"], 2);
  assert_eq!(val_json["passed"], 2);
  assert_eq!(val_json["failed"], 0);

  // 2. Batch render shares single Engine and outputs both diagrams' SVG files.
  let ren_out = Command::new(BIN)
    .args([
      "render",
      &f1.display().to_string(),
      &f2.display().to_string(),
      "--out-dir",
      &out_dir.display().to_string(),
      "--formats",
      "svg",
      "--themes",
      "light",
    ])
    .output()
    .expect("run batch render");
  assert!(
    ren_out.status.success(),
    "batch render failed: stdout={} stderr={}",
    String::from_utf8_lossy(&ren_out.stdout),
    String::from_utf8_lossy(&ren_out.stderr)
  );
  let ren_json: Value = serde_json::from_slice(&ren_out.stdout).expect("parse batch render json");
  assert_eq!(ren_json["ok"], true);
  assert_eq!(ren_json["total"], 2);
  assert_eq!(ren_json["files"].as_array().expect("files array").len(), 2);

  // 3. `render --stdout` streams clean SVG directly to stdout with no files written.
  let stdout_out = Command::new(BIN)
    .args([
      "render",
      &f1.display().to_string(),
      "--themes",
      "dark",
      "--stdout",
    ])
    .output()
    .expect("run render --stdout");
  assert!(stdout_out.status.success());
  let svg_text = String::from_utf8(stdout_out.stdout).expect("utf8 svg");
  assert!(svg_text.starts_with("<svg "));
  assert!(svg_text.contains("#0B1120"));

  // `--stdout` rejects multi-theme (`both`) and non-SVG formats (`png`).
  let bad_stdout_theme = Command::new(BIN)
    .args([
      "render",
      &f1.display().to_string(),
      "--themes",
      "both",
      "--stdout",
    ])
    .output()
    .expect("run bad stdout theme");
  assert!(!bad_stdout_theme.status.success());

  let bad_stdout_fmt = Command::new(BIN)
    .args([
      "render",
      &f1.display().to_string(),
      "--formats",
      "png",
      "--stdout",
    ])
    .output()
    .expect("run bad stdout fmt");
  assert!(!bad_stdout_fmt.status.success());

  // 4. Reverse validation on `--scale`: reject negative, 0, < 0.25, > 8.0, NaN.
  for bad_scale in ["-5", "0", "0.1", "8.5", "NaN", "inf"] {
    let bad = Command::new(BIN)
      .args([
        "render",
        &f1.display().to_string(),
        "--out-dir",
        &out_dir.display().to_string(),
        "--formats",
        "png",
        "--scale",
        bad_scale,
      ])
      .stdin(Stdio::null())
      .output()
      .expect("run bad scale");
    assert!(
      !bad.status.success(),
      "expected --scale {bad_scale} to exit non-zero"
    );
  }

  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn all_skill_examples_pass_batch_validate_strict() {
  let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
  let examples_dir = manifest_dir
    .join("..")
    .join("..")
    .join("skills")
    .join("specdraw")
    .join("examples");
  let mut paths: Vec<String> = fs::read_dir(&examples_dir)
    .expect("read skills/specdraw/examples")
    .filter_map(|e| e.ok().map(|ent| ent.path()))
    .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("yaml"))
    .map(|p| p.display().to_string())
    .collect();
  paths.sort();
  assert_eq!(paths.len(), 7, "expected all 7 skill example files");

  let mut args = vec!["validate".to_owned()];
  args.extend(paths);
  args.push("--strict".to_owned());

  let out = Command::new(BIN)
    .args(&args)
    .output()
    .expect("run batch validate --strict on skill examples");
  assert!(
    out.status.success(),
    "skill examples failed strict batch validation:\nstdout={}\nstderr={}",
    String::from_utf8_lossy(&out.stdout),
    String::from_utf8_lossy(&out.stderr)
  );
  let json: Value = serde_json::from_slice(&out.stdout).expect("parse batch json");
  assert_eq!(json["ok"], true);
  assert_eq!(json["total"], 7);
  assert_eq!(json["passed"], 7);
}
