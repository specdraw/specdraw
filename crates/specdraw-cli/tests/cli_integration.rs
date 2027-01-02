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
  assert_eq!(paths.len(), 9, "expected all 9 skill example files");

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
  assert_eq!(json["total"], 9);
  assert_eq!(json["passed"], 9);
}

#[test]
fn cli_completions_emits_valid_scripts_for_all_shells_and_rejects_unknown() {
  for shell in ["bash", "zsh", "fish", "powershell"] {
    let out = Command::new(BIN)
      .args(["completions", shell])
      .output()
      .expect("run specdraw completions");
    assert!(
      out.status.success(),
      "completions {shell} failed: {}",
      String::from_utf8_lossy(&out.stderr)
    );
    let script = String::from_utf8(out.stdout).expect("utf8 completion script");
    assert!(script.contains("watch"), "{shell} missing watch");
    assert!(
      script.contains("completions"),
      "{shell} missing completions"
    );
    assert!(script.contains("gantt"), "{shell} missing gantt");

    // Syntax-check generated shell scripts when bash/zsh binaries are present.
    #[cfg(unix)]
    if matches!(shell, "bash" | "zsh") {
      let shell_bin = format!("/bin/{shell}");
      if PathBuf::from(&shell_bin).exists() {
        let mut child = Command::new(&shell_bin)
          .arg("-n")
          .stdin(Stdio::piped())
          .stdout(Stdio::null())
          .stderr(Stdio::piped())
          .spawn()
          .expect("spawn shell syntax check");
        {
          use std::io::Write;
          let stdin = child.stdin.as_mut().expect("stdin");
          stdin.write_all(script.as_bytes()).expect("write script");
        }
        let check = child.wait_with_output().expect("wait shell check");
        assert!(
          check.status.success(),
          "{shell} -n syntax check failed: {}",
          String::from_utf8_lossy(&check.stderr)
        );
      }
    }
  }

  let bad = Command::new(BIN)
    .args(["completions", "tcsh"])
    .output()
    .expect("run bad completions");
  assert!(!bad.status.success());
}

#[test]
fn cli_watch_renders_initial_and_atomic_updates_and_recovers_from_syntax_errors() {
  use std::io::{BufRead, BufReader};
  use std::sync::mpsc;
  use std::time::Duration;

  // Reject stdin and out-of-range debounce upfront.
  assert!(
    !Command::new(BIN)
      .args(["watch", "-"])
      .output()
      .expect("watch stdin")
      .status
      .success()
  );
  assert!(
    !Command::new(BIN)
      .args(["watch", "missing.yaml", "--debounce-ms", "1"])
      .output()
      .expect("watch bad debounce")
      .status
      .success()
  );

  let dir = temp_dir("watch");
  let src_path = dir.join("watch-smoke.specdraw.yaml");
  let tmp_path = dir.join(".watch-smoke.specdraw.yaml.tmp");
  let out_dir = dir.join("out");

  let make_doc = |title: &str| {
    format!(
      r#"version: "0.1"
meta:
  slug: "watch-smoke"
  title: "{title}"
diagram:
  kind: "flowchart"
  nodes:
    - {{ id: "a", label: "Start", shape: "start" }}
    - {{ id: "b", label: "End", shape: "end" }}
  edges:
    - {{ from: "a", to: "b", kind: "main" }}
"#
    )
  };
  fs::write(&src_path, make_doc("Initial Watch Title")).expect("write initial doc");

  let mut child = Command::new(BIN)
    .args([
      "watch",
      &src_path.display().to_string(),
      "--out-dir",
      &out_dir.display().to_string(),
      "--formats",
      "svg",
      "--themes",
      "light",
      "--debounce-ms",
      "60",
      "--json",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .expect("spawn specdraw watch");

  let stdout = child.stdout.take().expect("watch stdout");
  let (tx, rx) = mpsc::channel::<Value>();
  let reader_handle = std::thread::spawn(move || {
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
      if let Ok(val) = serde_json::from_str::<Value>(&line) {
        let _ = tx.send(val);
      }
    }
  });

  // 1. Initial render arrives immediately.
  let initial = rx
    .recv_timeout(Duration::from_secs(10))
    .expect("receive initial watch event");
  assert_eq!(initial["event"], "render");
  assert_eq!(initial["trigger"], "initial");
  assert_eq!(initial["ok"], true);
  let svg_path = out_dir.join("watch-smoke.light.svg");
  let initial_svg = fs::read_to_string(&svg_path).expect("read initial svg");
  assert!(initial_svg.contains("Initial Watch Title"));

  // Allow macOS FSEvents startup events to settle before triggering edits.
  while rx.recv_timeout(Duration::from_millis(250)).is_ok() {}

  // 2. Broken syntax emits an error event without terminating watch mode.
  fs::write(&src_path, "not: valid: [").expect("write broken yaml");
  let mut saw_error = false;
  for _ in 0..5 {
    if let Ok(ev) = rx.recv_timeout(Duration::from_secs(5))
      && ev["ok"] == false
    {
      saw_error = true;
      break;
    }
  }
  assert!(saw_error, "expected watch error event on broken YAML");

  // 3. Atomic temp-file + rename restores valid YAML and re-renders SVG cleanly.
  fs::write(&tmp_path, make_doc("Updated Watch Title")).expect("write atomic tmp");
  fs::rename(&tmp_path, &src_path).expect("atomic rename");
  let mut saw_updated = false;
  for _ in 0..8 {
    if let Ok(ev) = rx.recv_timeout(Duration::from_secs(5))
      && ev["ok"] == true
      && fs::read_to_string(&svg_path)
        .map(|s| s.contains("Updated Watch Title"))
        .unwrap_or(false)
    {
      saw_updated = true;
      break;
    }
  }
  assert!(saw_updated, "expected watch to re-render after atomic save");

  let _ = child.kill();
  let _ = child.wait();
  let _ = reader_handle.join();
  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_validate_fix_dry_run_and_in_place_heals_warnings_deterministically() {
  let dir = temp_dir("validate-fix");
  let src_path = dir.join("wide-pipeline.specdraw.yaml");
  let broken_yaml = r#"version: "0.1"
meta:
  slug: "wide-pipeline"
  title: "Wide Pipeline"
diagram:
  kind: "flowchart"
  direction: "lr"
  nodes:
    - { id: "a", label: "Start", shape: "start" }
    - { id: "b", label: "Parse" }
    - { id: "c", label: "Validate" }
    - { id: "d", label: "Store", shape: "database" }
    - { id: "e", label: "Notify" }
    - { id: "f", label: "Done", shape: "end" }
  edges:
    - { from: "a", to: "b", label: "req", kind: "main" }
    - { from: "a", to: "b", label: "REQ" }
    - { from: "b", to: "c", kind: "main" }
    - { from: "c", to: "d", kind: "main" }
    - { from: "d", to: "e", kind: "main" }
    - { from: "e", to: "f", kind: "main" }
overrides:
  nodes:
    stale_ghost: { dx: 12 }
"#;
  fs::write(&src_path, broken_yaml).expect("write broken yaml");

  // 1. Plain `--strict` fails due to orphan override + duplicate edge + aspect ratio warning.
  let before = Command::new(BIN)
    .args(["validate", &src_path.display().to_string(), "--strict"])
    .output()
    .expect("run validate strict before");
  assert!(!before.status.success());

  // 2. `--fix --dry-run --strict` previews fixes and passes without mutating disk.
  let dry = Command::new(BIN)
    .args([
      "validate",
      &src_path.display().to_string(),
      "--fix",
      "--dry-run",
      "--strict",
    ])
    .output()
    .expect("run validate --fix --dry-run");
  assert!(
    dry.status.success(),
    "dry-run fix failed: stdout={} stderr={}",
    String::from_utf8_lossy(&dry.stdout),
    String::from_utf8_lossy(&dry.stderr)
  );
  let dry_json: Value = serde_json::from_slice(&dry.stdout).expect("parse dry json");
  assert_eq!(dry_json["ok"], true);
  assert_eq!(dry_json["changed"], true);
  assert_eq!(dry_json["written"], false);
  assert!(dry_json["fixed_output"].as_str().is_some());
  assert_eq!(
    fs::read_to_string(&src_path).expect("read unchanged"),
    broken_yaml
  );

  // 3. `--fix --in-place --strict` writes the healed IR to disk so subsequent `--strict` passes.
  let applied = Command::new(BIN)
    .args([
      "validate",
      &src_path.display().to_string(),
      "--fix",
      "--in-place",
      "--strict",
    ])
    .output()
    .expect("run validate --fix --in-place");
  assert!(applied.status.success());
  let applied_json: Value = serde_json::from_slice(&applied.stdout).expect("parse applied json");
  assert_eq!(applied_json["ok"], true);
  assert_eq!(applied_json["written"], true);

  let after = Command::new(BIN)
    .args(["validate", &src_path.display().to_string(), "--strict"])
    .output()
    .expect("run validate strict after");
  assert!(after.status.success());
  let after_json: Value = serde_json::from_slice(&after.stdout).expect("parse after json");
  assert_eq!(after_json["warning_count"], 0);
  assert_eq!(after_json["summary"]["kind"], "flowchart");

  // 4. Reject invalid flag combinations (`--in-place` without `--fix`, or `--in-place --dry-run`).
  assert!(
    !Command::new(BIN)
      .args(["validate", &src_path.display().to_string(), "--in-place"])
      .output()
      .expect("bad --in-place")
      .status
      .success()
  );
  assert!(
    !Command::new(BIN)
      .args([
        "validate",
        &src_path.display().to_string(),
        "--fix",
        "--in-place",
        "--dry-run"
      ])
      .output()
      .expect("bad --in-place --dry-run")
      .status
      .success()
  );

  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_md_renders_fenced_blocks_writes_embeds_and_enforces_check_gate() {
  let dir = temp_dir("md-pipeline");
  let docs_dir = dir.join("docs");
  fs::create_dir_all(&docs_dir).expect("create docs dir");
  let doc_path = docs_dir.join("architecture.md");

  let initial_md = r#"# Service Architecture

Write declarative diagrams right in Markdown:

```specdraw slug="order-flow"
version: "0.1"
meta:
  slug: "order-flow"
  title: "Order Service Flow"
diagram:
  kind: "flowchart"
  nodes:
    - { id: "start", label: "Receive Order", shape: "start" }
    - { id: "pay", label: "Authorize Payment" }
    - { id: "done", label: "Confirm", shape: "end" }
  edges:
    - { from: "start", to: "pay", label: "HTTPS", kind: "main" }
    - { from: "pay", to: "done", label: "OK", kind: "main" }
```

````markdown
```specdraw slug="nested-doc-example"
not: valid: [
```
````
"#;
  fs::write(&doc_path, initial_md).expect("write initial md");

  // 1. `--check` BEFORE rendering must fail (RED) because SVGs are missing/stale.
  let check_red = Command::new(BIN)
    .args(["md", &docs_dir.display().to_string(), "--check"])
    .output()
    .expect("run md --check before render");
  assert!(!check_red.status.success());
  let red_json: Value = serde_json::from_slice(&check_red.stdout).expect("parse red md json");
  assert_eq!(red_json["ok"], false);
  assert_eq!(red_json["stale"], 1);

  // 2. `--write` renders dual-theme SVGs and inserts a managed `<picture>` block.
  let write_out = Command::new(BIN)
    .args(["md", &docs_dir.display().to_string(), "--write", "--strict"])
    .output()
    .expect("run md --write");
  assert!(
    write_out.status.success(),
    "md --write failed: stdout={} stderr={}",
    String::from_utf8_lossy(&write_out.stdout),
    String::from_utf8_lossy(&write_out.stderr)
  );
  let write_json: Value = serde_json::from_slice(&write_out.stdout).expect("parse write json");
  assert_eq!(write_json["ok"], true);
  assert_eq!(write_json["blocks_total"], 1);
  assert_eq!(write_json["rendered"], 1);
  assert_eq!(write_json["files"][0]["markdown_updated"], true);

  let light_svg = docs_dir.join("diagrams").join("order-flow.light.svg");
  let dark_svg = docs_dir.join("diagrams").join("order-flow.dark.svg");
  assert!(light_svg.exists() && dark_svg.exists());
  let updated_md = fs::read_to_string(&doc_path).expect("read updated md");
  assert!(updated_md.contains("<!-- specdraw:begin slug=\"order-flow\""));
  assert!(updated_md.contains("<picture>"));
  assert!(updated_md.contains("./diagrams/order-flow.dark.svg"));
  assert!(updated_md.contains("./diagrams/order-flow.light.svg"));

  // 3. Re-running `--write` is strictly idempotent (up_to_date == 1, rendered == 0, markdown_updated == false).
  let second_out = Command::new(BIN)
    .args(["md", &docs_dir.display().to_string(), "--write"])
    .output()
    .expect("run md --write second time");
  assert!(second_out.status.success());
  let second_json: Value = serde_json::from_slice(&second_out.stdout).expect("parse second json");
  assert_eq!(second_json["rendered"], 0);
  assert_eq!(second_json["up_to_date"], 1);
  assert_eq!(second_json["files"][0]["markdown_updated"], false);

  // 4. `--check` now passes (GREEN).
  let check_green = Command::new(BIN)
    .args(["md", &docs_dir.display().to_string(), "--check"])
    .output()
    .expect("run md --check green");
  assert!(check_green.status.success());

  // 5. Mutating the diagram source inside Markdown makes `--check` fail (RED) again until refreshed.
  let mutated_md = updated_md.replace("Authorize Payment", "Charge Card");
  fs::write(&doc_path, &mutated_md).expect("write mutated md");
  let stale_check = Command::new(BIN)
    .args(["md", &docs_dir.display().to_string(), "--check"])
    .output()
    .expect("run md --check stale");
  assert!(!stale_check.status.success());
  let stale_json: Value = serde_json::from_slice(&stale_check.stdout).expect("parse stale json");
  assert_eq!(stale_json["stale"], 1);

  // 6. Refreshing with `--embed dioxuspress --write` updates both SVGs and switches managed block to DioxusPress syntax.
  let dp_out = Command::new(BIN)
    .args([
      "md",
      &docs_dir.display().to_string(),
      "--embed",
      "dioxuspress",
      "--write",
      "--strict",
    ])
    .output()
    .expect("run md --embed dioxuspress --write");
  assert!(dp_out.status.success());
  let dp_md = fs::read_to_string(&doc_path).expect("read dp md");
  assert!(dp_md.contains("](./diagrams/order-flow.light.svg \""));
  assert!(!dp_md.contains("<picture>"));

  let dp_check = Command::new(BIN)
    .args([
      "md",
      &docs_dir.display().to_string(),
      "--embed",
      "dioxuspress",
      "--check",
    ])
    .output()
    .expect("run md --embed dioxuspress --check");
  assert!(dp_check.status.success());

  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_import_cargo_metadata_from_specdraw_workspace_passes_strict_arch_and_c4() {
  let manifest_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    .join("..")
    .join("..")
    .join("Cargo.toml");

  // Run `cargo metadata --format-version 1 --no-deps` on this very workspace (offline & fast).
  let meta_out = Command::new("cargo")
    .args([
      "metadata",
      "--format-version",
      "1",
      "--no-deps",
      "--manifest-path",
      &manifest_path.display().to_string(),
    ])
    .output()
    .expect("run cargo metadata on workspace");
  assert!(
    meta_out.status.success(),
    "cargo metadata failed: {}",
    String::from_utf8_lossy(&meta_out.stderr)
  );

  // 1. Default auto-detected Arch projection with `--strict` (0 errors, 0 warnings).
  let mut arch_child = Command::new(BIN)
    .args(["import", "-", "--json", "--strict"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("spawn specdraw import arch");
  {
    use std::io::Write;
    arch_child
      .stdin
      .as_mut()
      .expect("stdin")
      .write_all(&meta_out.stdout)
      .expect("write cargo metadata");
  }
  let arch_res = arch_child.wait_with_output().expect("wait arch import");
  assert!(
    arch_res.status.success(),
    "specdraw import cargo (arch --strict) failed:\nstdout={}\nstderr={}",
    String::from_utf8_lossy(&arch_res.stdout),
    String::from_utf8_lossy(&arch_res.stderr)
  );
  let arch_json: Value = serde_json::from_slice(&arch_res.stdout).expect("parse arch manifest");
  assert_eq!(arch_json["ok"], true);
  assert_eq!(arch_json["source_format"], "cargo");
  assert_eq!(arch_json["source_kind"], "cargo_metadata");
  assert_eq!(arch_json["report"]["warning_count"], 0);
  let arch_doc =
    Document::from_yaml(arch_json["output"].as_str().expect("arch yaml")).expect("parse arch");
  assert_eq!(arch_doc.kind(), DiagramKind::Arch);

  // 2. `--to c4 --strict` projection (0 errors, 0 warnings).
  let mut c4_child = Command::new(BIN)
    .args(["import", "-", "--to", "c4", "--json", "--strict"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("spawn specdraw import c4");
  {
    use std::io::Write;
    c4_child
      .stdin
      .as_mut()
      .expect("stdin")
      .write_all(&meta_out.stdout)
      .expect("write cargo metadata");
  }
  let c4_res = c4_child.wait_with_output().expect("wait c4 import");
  assert!(
    c4_res.status.success(),
    "specdraw import cargo (c4 --strict) failed:\nstdout={}\nstderr={}",
    String::from_utf8_lossy(&c4_res.stdout),
    String::from_utf8_lossy(&c4_res.stderr)
  );
  let c4_json: Value = serde_json::from_slice(&c4_res.stdout).expect("parse c4 manifest");
  assert_eq!(c4_json["ok"], true);
  assert_eq!(c4_json["report"]["warning_count"], 0);
  let c4_doc = Document::from_yaml(c4_json["output"].as_str().expect("c4 yaml")).expect("parse c4");
  assert_eq!(c4_doc.kind(), DiagramKind::C4);

  // 3. Direct workspace `Cargo.toml` import passes `--strict`.
  let toml_out = Command::new(BIN)
    .args([
      "import",
      &manifest_path.display().to_string(),
      "--json",
      "--strict",
    ])
    .output()
    .expect("run specdraw import Cargo.toml");
  assert!(
    toml_out.status.success(),
    "specdraw import Cargo.toml failed:\nstdout={}\nstderr={}",
    String::from_utf8_lossy(&toml_out.stdout),
    String::from_utf8_lossy(&toml_out.stderr)
  );
  let toml_json: Value = serde_json::from_slice(&toml_out.stdout).expect("parse toml json");
  assert_eq!(toml_json["source_format"], "cargo");
  assert_eq!(toml_json["source_kind"], "cargo_toml");
  assert_eq!(toml_json["report"]["warning_count"], 0);
}

#[test]
fn cli_render_exports_editable_pptx_and_rejects_pptx_to_stdout() {
  let tmp = std::env::temp_dir().join(format!("specdraw-cli-pptx-{}", std::process::id()));
  let _ = fs::remove_dir_all(&tmp);
  fs::create_dir_all(&tmp).expect("create temp dir");

  let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
  let arch_fixture = manifest_dir.join("../../fixtures/arch-cloud-ai-icons.specdraw.yaml");
  let er_fixture = manifest_dir.join("../../fixtures/er-saas-billing.specdraw.yaml");

  // 1. Batch render dual-theme SVG + editable PPTX.
  let out = Command::new(BIN)
    .args([
      "render",
      &arch_fixture.display().to_string(),
      &er_fixture.display().to_string(),
      "--out-dir",
      &tmp.display().to_string(),
      "--formats",
      "svg,pptx",
      "--themes",
      "both",
    ])
    .output()
    .expect("run specdraw render --formats svg,pptx");
  assert!(
    out.status.success(),
    "render pptx failed:\nstdout={}\nstderr={}",
    String::from_utf8_lossy(&out.stdout),
    String::from_utf8_lossy(&out.stderr)
  );
  let manifest: Value = serde_json::from_slice(&out.stdout).expect("parse render manifest");
  assert_eq!(manifest["ok"], true);
  assert_eq!(manifest["total"], 2);

  for expected in [
    "arch-cloud-ai-icons.light.pptx",
    "arch-cloud-ai-icons.dark.pptx",
    "er-saas-billing.light.pptx",
    "er-saas-billing.dark.pptx",
  ] {
    let p = tmp.join(expected);
    let data = fs::read(&p).unwrap_or_else(|e| panic!("missing {}: {e}", p.display()));
    assert!(
      data.starts_with(b"PK\x03\x04"),
      "{expected} must be a valid PKZIP OOXML archive"
    );
    assert!(
      data.len() > 2_000,
      "{expected} unexpectedly small: {}",
      data.len()
    );
  }

  // 2. Reverse check: `--stdout` must reject `--formats pptx`.
  let bad = Command::new(BIN)
    .args([
      "render",
      &arch_fixture.display().to_string(),
      "--formats",
      "pptx",
      "--stdout",
    ])
    .output()
    .expect("run render pptx --stdout");
  assert!(
    !bad.status.success(),
    "--formats pptx --stdout must be rejected"
  );

  let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_diff_detects_semantic_and_breaking_changes_and_renders_highlight_svg() {
  let tmp = temp_dir("cli-diff");
  let old_path = tmp.join("v1.specdraw.yaml");
  let new_path = tmp.join("v2.specdraw.yaml");
  let diff_svg = tmp.join("arch-diff.svg");

  let v1 = r#"version: "0.1"
meta:
  slug: "svc-diff"
  title: "Service Platform"
diagram:
  kind: "arch"
  layers:
    - id: "edge"
      name: "Edge"
      tone: "blue"
      nodes:
        - { id: "gw", title: "API Gateway", icon: "envoy" }
    - id: "data"
      name: "Data"
      tone: "purple"
      nodes:
        - { id: "pg", title: "PostgreSQL", shape: "database", icon: "postgres" }
        - { id: "legacy", title: "Legacy Cache", shape: "cache" }
  edges:
    - { from: "gw", to: "pg", kind: "main" }
    - { from: "gw", to: "legacy", kind: "normal" }
"#;
  let v2 = r#"version: "0.1"
meta:
  slug: "svc-diff"
  title: "Service Platform"
diagram:
  kind: "arch"
  layers:
    - id: "edge"
      name: "Edge"
      tone: "blue"
      nodes:
        - { id: "gw", title: "Envoy Gateway", icon: "envoy" }
    - id: "data"
      name: "Data"
      tone: "purple"
      nodes:
        - { id: "pg", title: "PostgreSQL", shape: "database", icon: "postgres" }
        - { id: "redis", title: "Redis Cluster", shape: "cache", icon: "redis" }
  edges:
    - { from: "gw", to: "pg", kind: "main" }
    - { from: "gw", to: "redis", kind: "normal" }
"#;
  fs::write(&old_path, v1).expect("write v1");
  fs::write(&new_path, v2).expect("write v2");

  // 1. Identical document passes `--fail-on-changes` with exit 0.
  let same = Command::new(BIN)
    .args([
      "diff",
      &old_path.display().to_string(),
      &old_path.display().to_string(),
      "--fail-on-changes",
    ])
    .output()
    .expect("run diff identical");
  assert!(same.status.success());

  // 2. Semantic diff with JSON + highlighted SVG succeeds cleanly.
  let out = Command::new(BIN)
    .args([
      "diff",
      &old_path.display().to_string(),
      &new_path.display().to_string(),
      "--json",
      "--render-svg",
      &diff_svg.display().to_string(),
      "--theme",
      "light",
    ])
    .output()
    .expect("run diff json + svg");
  assert!(
    out.status.success(),
    "diff failed: {}",
    String::from_utf8_lossy(&out.stderr)
  );
  let payload: Value = serde_json::from_slice(&out.stdout).expect("parse diff json");
  assert_eq!(payload["has_changes"], true);
  assert_eq!(payload["has_breaking"], true);
  assert_eq!(payload["counts"]["nodes_added"], 1);
  assert_eq!(payload["counts"]["nodes_removed"], 1);
  assert_eq!(payload["counts"]["nodes_modified"], 1);
  assert_eq!(payload["counts"]["edges_added"], 1);
  assert_eq!(payload["counts"]["edges_removed"], 1);

  let svg = fs::read_to_string(&diff_svg).expect("read diff svg");
  assert!(svg.contains("specdraw-diff-overlay"));
  assert!(svg.contains("+ NEW"));
  assert!(svg.contains("~ MOD"));
  assert!(svg.contains("Removed:"));
  assert!(!svg.contains("<foreignObject"));

  // 3. Reverse check: `--fail-on-breaking` exits non-zero when nodes/edges are removed.
  let brk = Command::new(BIN)
    .args([
      "diff",
      &old_path.display().to_string(),
      &new_path.display().to_string(),
      "--fail-on-breaking",
    ])
    .output()
    .expect("run diff fail-on-breaking");
  assert!(
    !brk.status.success(),
    "--fail-on-breaking must exit non-zero when breaking deletions exist"
  );

  let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_font_dir_loads_external_fonts_and_fails_fast_on_invalid_or_empty_dir() {
  let tmp = std::env::temp_dir().join(format!("specdraw-cli-fontdir-{}", std::process::id()));
  let _ = fs::remove_dir_all(&tmp);
  let empty_dir = tmp.join("empty");
  let valid_dir = tmp.join("fonts");
  let out_dir = tmp.join("out");
  fs::create_dir_all(&empty_dir).expect("create empty dir");
  fs::create_dir_all(&valid_dir).expect("create valid font dir");

  let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
  let sample = manifest_dir.join("../../fixtures/arch-engine.specdraw.yaml");
  let bundled_ttf = manifest_dir.join("../specdraw-core/assets/fonts/Inter-Regular.ttf");
  fs::copy(&bundled_ttf, valid_dir.join("CustomInter.ttf")).expect("copy font");

  // 1. Non-existent --font-dir fails fast with descriptive stderr.
  let missing = Command::new(BIN)
    .args([
      "validate",
      &sample.display().to_string(),
      "--font-dir",
      &tmp.join("missing").display().to_string(),
    ])
    .output()
    .expect("run validate missing font-dir");
  assert!(!missing.status.success());
  assert!(String::from_utf8_lossy(&missing.stderr).contains("--font-dir"));

  // 2. Empty --font-dir fails fast (no .ttf/.otf/.ttc files).
  let empty = Command::new(BIN)
    .args([
      "validate",
      &sample.display().to_string(),
      "--font-dir",
      &empty_dir.display().to_string(),
    ])
    .output()
    .expect("run validate empty font-dir");
  assert!(!empty.status.success());
  assert!(String::from_utf8_lossy(&empty.stderr).contains("no .ttf, .otf, or .ttc"));

  // 3. Valid --font-dir passes strict validate AND renders SVG+PNG cleanly.
  let ok_val = Command::new(BIN)
    .args([
      "validate",
      &sample.display().to_string(),
      "--font-dir",
      &valid_dir.display().to_string(),
      "--strict",
    ])
    .output()
    .expect("run validate valid font-dir");
  assert!(
    ok_val.status.success(),
    "validate --font-dir failed: {}",
    String::from_utf8_lossy(&ok_val.stderr)
  );

  let ok_render = Command::new(BIN)
    .args([
      "render",
      &sample.display().to_string(),
      "--font-dir",
      &valid_dir.display().to_string(),
      "--out-dir",
      &out_dir.display().to_string(),
      "--stem",
      "arch-engine",
      "--formats",
      "svg,png",
      "--themes",
      "light",
    ])
    .output()
    .expect("run render valid font-dir");
  assert!(
    ok_render.status.success(),
    "render --font-dir failed: {}",
    String::from_utf8_lossy(&ok_render.stderr)
  );
  assert!(out_dir.join("arch-engine.light.svg").exists());
  assert!(out_dir.join("arch-engine.light.png").exists());

  let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_specdraw_toml_discovery_precedence_and_no_config_isolation() {
  let tmp = std::env::temp_dir().join(format!("specdraw-cli-toml-{}", std::process::id()));
  let _ = fs::remove_dir_all(&tmp);
  let repo = tmp.join("repo");
  let docs_dir = repo.join("docs/diagrams");
  let fonts_dir = repo.join("fonts");
  fs::create_dir_all(&docs_dir).expect("mkdir docs");
  fs::create_dir_all(&fonts_dir).expect("mkdir fonts");
  fs::create_dir_all(repo.join(".git")).expect("mkdir .git");

  let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
  let bundled_ttf = manifest_dir.join("../specdraw-core/assets/fonts/Inter-Regular.ttf");
  fs::copy(&bundled_ttf, fonts_dir.join("BrandInter.ttf")).expect("copy font");

  // Repository-level specdraw.toml setting theme, accent token, out_dir, font_dir, and strict=true.
  fs::write(
    repo.join("specdraw.toml"),
    r##"
theme = "blueprint"
out_dir = "dist/svg-out"
font_dir = "fonts"
strict = true

[theme.tokens]
accent = "#F59E0B"

[render]
formats = ["svg"]
themes = "doc"
"##,
  )
  .expect("write specdraw.toml");

  // Minimal diagram omitting `theme:` -> inherits blueprint + accent from specdraw.toml.
  let min_doc = docs_dir.join("minimal.specdraw.yaml");
  fs::write(
    &min_doc,
    r#"
version: "0.1"
meta:
  slug: "minimal-toml"
  title: "Minimal Diagram"
diagram:
  kind: "flowchart"
  direction: "tb"
  nodes:
    - { id: "a", label: "Service A" }
    - { id: "b", label: "Service B" }
  edges:
    - { from: "a", to: "b", label: "HTTP", kind: "main" }
"#,
  )
  .expect("write minimal doc");

  // 1. Auto-discovered specdraw.toml applies out_dir, theme=blueprint, formats=["svg"], and accent token.
  let render_out = Command::new(BIN)
    .args(["render", &min_doc.display().to_string()])
    .output()
    .expect("run render with auto-discovered specdraw.toml");
  assert!(
    render_out.status.success(),
    "render with specdraw.toml failed: {}",
    String::from_utf8_lossy(&render_out.stderr)
  );
  let expected_svg = repo.join("dist/svg-out/minimal-toml.svg");
  assert!(
    expected_svg.exists(),
    "expected output at {} from specdraw.toml out_dir",
    expected_svg.display()
  );
  let svg_text = fs::read_to_string(&expected_svg).expect("read rendered svg");
  assert!(
    svg_text.contains("bp-major"),
    "expected specdraw.toml blueprint theme pattern in SVG"
  );
  assert!(
    svg_text.contains("#F59E0B"),
    "expected specdraw.toml accent token in SVG"
  );
  assert!(
    !repo.join("dist/svg-out/minimal-toml.png").exists(),
    "formats=['svg'] in specdraw.toml should skip PNG"
  );

  // 2. CLI flags (`--themes light --out-dir ...`) beat specdraw.toml defaults.
  let cli_out_dir = tmp.join("cli-override-out");
  let override_out = Command::new(BIN)
    .args([
      "render",
      &min_doc.display().to_string(),
      "--themes",
      "light",
      "--out-dir",
      &cli_out_dir.display().to_string(),
    ])
    .output()
    .expect("run render with CLI overrides");
  assert!(override_out.status.success());
  assert!(cli_out_dir.join("minimal-toml.light.svg").exists());

  // 3. `--no-config` ignores specdraw.toml completely (uses built-in editorial-light).
  let no_cfg_dir = tmp.join("no-cfg-out");
  let no_cfg_out = Command::new(BIN)
    .args([
      "render",
      &min_doc.display().to_string(),
      "--no-config",
      "--formats",
      "svg",
      "--out-dir",
      &no_cfg_dir.display().to_string(),
    ])
    .output()
    .expect("run render with --no-config");
  assert!(no_cfg_out.status.success());
  assert!(no_cfg_dir.join("minimal-toml.svg").exists());
  let no_cfg_svg =
    fs::read_to_string(no_cfg_dir.join("minimal-toml.svg")).expect("read no-cfg svg");
  assert!(
    !no_cfg_svg.contains("bp-major") && !no_cfg_svg.contains("#F59E0B"),
    "--no-config must not inject specdraw.toml theme or accent token"
  );

  // 4. Invalid explicit `--config` fails fast with exact line number.
  let bad_toml = tmp.join("bad.toml");
  fs::write(&bad_toml, "theme = \"light\"\nnot_a_real_key = 42\n").expect("write bad toml");
  let bad_out = Command::new(BIN)
    .args([
      "validate",
      &min_doc.display().to_string(),
      "--config",
      &bad_toml.display().to_string(),
    ])
    .output()
    .expect("run validate with bad --config");
  assert!(!bad_out.status.success());
  let stderr = String::from_utf8_lossy(&bad_out.stderr);
  assert!(
    stderr.contains(":2:") && stderr.contains("not_a_real_key"),
    "expected exact line diagnostic in stderr, got: {stderr}"
  );

  let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_diff_git_range_analyzes_ir_and_multi_source_changes_with_exit_codes() {
  let tmp = temp_dir("git-diff");
  let repo = tmp.join("repo");
  fs::create_dir_all(repo.join("docs")).expect("mkdir docs");
  fs::create_dir_all(repo.join("db")).expect("mkdir db");
  fs::create_dir_all(repo.join("prisma")).expect("mkdir prisma");
  fs::create_dir_all(repo.join("api")).expect("mkdir api");

  let run_git = |args: &[&str]| {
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

  run_git(&["init", "-b", "main"]);
  run_git(&["config", "user.email", "test@specdraw.dev"]);
  run_git(&["config", "user.name", "SpecDraw Test"]);

  let ir_v1 = r#"version: "0.1"
meta:
  slug: "orders-flow"
  title: "Orders Flow"
diagram:
  kind: "flowchart"
  nodes:
    - { id: "start", label: "Start", shape: "start" }
    - { id: "pay", label: "Charge", shape: "process" }
    - { id: "done", label: "Done", shape: "end" }
  edges:
    - { from: "start", to: "pay", kind: "main" }
    - { from: "pay", to: "done", kind: "main" }
"#;
  let sql_v1 = r#"CREATE TABLE users (
  id UUID PRIMARY KEY,
  email VARCHAR(255) NOT NULL,
  legacy_token VARCHAR(64)
);
CREATE TABLE orders (
  id UUID PRIMARY KEY,
  user_id UUID NOT NULL REFERENCES users(id)
);
"#;
  let prisma_v1 = r#"datasource db {
  provider = "postgresql"
}
model Tenant {
  id   String @id
  slug String @unique
}
"#;
  let compose_v1 = r#"name: acme-stack
services:
  gateway:
    image: nginx:1.27
    depends_on: [api, legacy_worker]
  api:
    image: ghcr.io/acme/api:1.0
  legacy_worker:
    image: ghcr.io/acme/worker:1.0
"#;
  let openapi_v1 = r#"openapi: 3.1.0
info:
  title: Acme API
  version: 1.0.0
paths:
  /v1/orders:
    get:
      tags: [Orders]
      operationId: listOrders
      responses:
        '200':
          description: OK
"#;
  let cargo_v1 = r#"[package]
name = "acme-gateway"
version = "0.1.0"
edition = "2024"

[dependencies]
serde = "1.0"
"#;

  fs::write(repo.join("docs/orders.specdraw.yaml"), ir_v1).expect("write ir v1");
  fs::write(repo.join("db/schema.sql"), sql_v1).expect("write sql v1");
  fs::write(repo.join("prisma/schema.prisma"), prisma_v1).expect("write prisma v1");
  fs::write(repo.join("docker-compose.yml"), compose_v1).expect("write compose v1");
  fs::write(repo.join("api/openapi.yaml"), openapi_v1).expect("write openapi v1");
  fs::write(repo.join("Cargo.toml"), cargo_v1).expect("write cargo v1");
  fs::write(repo.join("README.md"), "# Acme\n").expect("write readme v1");

  run_git(&["add", "."]);
  run_git(&["commit", "-m", "Initial baseline"]);

  // Commit 2: Visual override-only change in IR + README edit -> ZERO semantic changes.
  let ir_override_only = format!("{ir_v1}overrides:\n  nodes:\n    pay: {{ dx: 16, dy: -8 }}\n");
  fs::write(repo.join("docs/orders.specdraw.yaml"), &ir_override_only).expect("write override ir");
  fs::write(repo.join("README.md"), "# Acme v1.1\nUpdated docs.\n").expect("write readme v2");
  run_git(&["add", "."]);
  run_git(&["commit", "-m", "Visual override and docs only"]);

  let no_delta = Command::new(BIN)
    .args([
      "diff",
      "--git",
      "HEAD~1..HEAD",
      "--repo",
      &repo.display().to_string(),
      "--json",
      "--fail-on-changes",
    ])
    .output()
    .expect("run zero-delta git diff");
  assert!(
    no_delta.status.success(),
    "override-only commit must exit 0 even with --fail-on-changes: stdout={} stderr={}",
    String::from_utf8_lossy(&no_delta.stdout),
    String::from_utf8_lossy(&no_delta.stderr)
  );
  let no_delta_json: Value = serde_json::from_slice(&no_delta.stdout).expect("parse zero json");
  assert_eq!(no_delta_json["has_changes"], false);
  assert_eq!(no_delta_json["has_breaking"], false);
  assert_eq!(no_delta_json["scanned_files"], 1);
  assert_eq!(no_delta_json["changed_files"], 0);

  // Commit 3: Non-breaking additive change on Prisma only.
  let prisma_v2 = r#"datasource db {
  provider = "postgresql"
}
model Tenant {
  id       String    @id
  slug     String    @unique
  projects Project[]
}
model Project {
  id       String @id
  tenantId String
  tenant   Tenant @relation(fields: [tenantId], references: [id])
}
"#;
  fs::write(repo.join("prisma/schema.prisma"), prisma_v2).expect("write prisma v2");
  run_git(&["add", "."]);
  run_git(&["commit", "-m", "Add Project model"]);

  let additive_brk_ok = Command::new(BIN)
    .args([
      "diff",
      "--git",
      "HEAD~1..HEAD",
      "--repo",
      &repo.display().to_string(),
      "--fail-on-breaking",
    ])
    .output()
    .expect("run additive diff with --fail-on-breaking");
  assert!(
    additive_brk_ok.status.success(),
    "additive-only change must pass --fail-on-breaking"
  );
  let additive_chg_fail = Command::new(BIN)
    .args([
      "diff",
      "--git",
      "HEAD~1..HEAD",
      "--repo",
      &repo.display().to_string(),
      "--fail-on-changes",
    ])
    .output()
    .expect("run additive diff with --fail-on-changes");
  assert!(
    !additive_chg_fail.status.success(),
    "additive change must fail under --fail-on-changes"
  );

  // Commit 4: Breaking multi-source architecture changes across IR, SQL, Compose, OpenAPI, Cargo.
  let ir_v2 = r#"version: "0.1"
meta:
  slug: "orders-flow"
  title: "Orders Flow v2"
diagram:
  kind: "flowchart"
  nodes:
    - { id: "start", label: "Start", shape: "start" }
    - { id: "fraud", label: "Fraud Check", shape: "decision" }
    - { id: "pay", label: "Charge v2", shape: "process" }
    - { id: "done", label: "Done", shape: "end" }
  edges:
    - { from: "start", to: "fraud", kind: "main" }
    - { from: "fraud", to: "pay", kind: "main" }
    - { from: "pay", to: "done", kind: "main" }
"#;
  let sql_v2 = r#"CREATE TABLE users (
  id UUID PRIMARY KEY,
  email VARCHAR(255) NOT NULL
);
CREATE TABLE orders (
  id UUID PRIMARY KEY,
  user_id UUID NOT NULL REFERENCES users(id)
);
CREATE TABLE audit_logs (
  id UUID PRIMARY KEY,
  user_id UUID NOT NULL REFERENCES users(id)
);
"#;
  let compose_v2 = r#"name: acme-stack
services:
  gateway:
    image: nginx:1.27
    depends_on: [api, kafka]
  api:
    image: ghcr.io/acme/api:2.0
  kafka:
    image: bitnami/kafka:3.8
"#;
  let openapi_v2 = r#"openapi: 3.1.0
info:
  title: Acme API
  version: 2.0.0
paths:
  /v2/orders:
    post:
      tags: [Orders]
      operationId: createOrder
      responses:
        '201':
          description: Created
"#;
  let cargo_v2 = r#"[package]
name = "acme-gateway"
version = "0.2.0"
edition = "2024"

[dependencies]
serde = "1.0"
axum = "0.8"
"#;

  fs::write(repo.join("docs/orders.specdraw.yaml"), ir_v2).expect("write ir v2");
  fs::write(repo.join("db/schema.sql"), sql_v2).expect("write sql v2");
  fs::write(repo.join("docker-compose.yml"), compose_v2).expect("write compose v2");
  fs::write(repo.join("api/openapi.yaml"), openapi_v2).expect("write openapi v2");
  fs::write(repo.join("Cargo.toml"), cargo_v2).expect("write cargo v2");
  run_git(&["add", "."]);
  run_git(&["commit", "-m", "Multi-source architecture v2"]);

  let svg_dir = tmp.join("diff-svgs");
  let multi_out = Command::new(BIN)
    .args([
      "diff",
      "--git",
      "HEAD~1..HEAD",
      "--repo",
      &repo.display().to_string(),
      "--render-svg-dir",
      &svg_dir.display().to_string(),
      "--json",
      "--fail-on-breaking",
    ])
    .output()
    .expect("run multi-source git diff");
  assert!(
    !multi_out.status.success(),
    "breaking multi-source commit must exit non-zero under --fail-on-breaking"
  );
  let multi_json: Value = serde_json::from_slice(&multi_out.stdout).expect("parse multi json");
  assert_eq!(multi_json["ok"], true);
  assert_eq!(multi_json["has_changes"], true);
  assert_eq!(multi_json["has_breaking"], true);
  assert_eq!(multi_json["changed_files"], 5);
  assert!(multi_json["breaking_files"].as_u64().unwrap_or(0) >= 3);

  let files = multi_json["files"].as_array().expect("files array");
  for f in files {
    let svg_path = f["rendered_svg"]["path"]
      .as_str()
      .expect("rendered svg path");
    let svg_content = fs::read_to_string(svg_path).expect("read rendered diff svg");
    assert!(svg_content.starts_with("<svg "));
    assert!(!svg_content.contains("<foreignObject"));
    assert!(svg_content.contains("specdraw-diff-overlay"));
  }

  // Markdown format emits GitHub PR table + breaking warning banner.
  let md_out = Command::new(BIN)
    .args([
      "diff",
      "--git",
      "HEAD~1..HEAD",
      "--repo",
      &repo.display().to_string(),
      "--markdown",
    ])
    .output()
    .expect("run markdown git diff");
  assert!(md_out.status.success());
  let md_text = String::from_utf8(md_out.stdout).expect("utf8 md");
  assert!(md_text.contains("## SpecDraw Architecture Diff (`HEAD~1..HEAD`)"));
  assert!(md_text.contains("> [!WARNING]"));
  assert!(md_text.contains("| `db/schema.sql` | `sql` | `er` |"));
  assert!(md_text.contains("| `docker-compose.yml` | `compose` |"));
  assert!(md_text.contains("<details>"));

  // Single-ref working tree diff (`--git HEAD`) detects uncommitted edits.
  let ir_worktree = ir_v2.replace("Fraud Check", "Fraud AI v3");
  fs::write(repo.join("docs/orders.specdraw.yaml"), ir_worktree).expect("write worktree ir");
  let wt_out = Command::new(BIN)
    .args([
      "diff",
      "--git",
      "HEAD",
      "--repo",
      &repo.display().to_string(),
      "--json",
    ])
    .output()
    .expect("run worktree git diff");
  assert!(wt_out.status.success());
  let wt_json: Value = serde_json::from_slice(&wt_out.stdout).expect("parse worktree json");
  assert_eq!(wt_json["has_changes"], true);
  assert_eq!(wt_json["head_ref"], "WORKTREE");

  // Invalid revision fails cleanly.
  let bad_rev = Command::new(BIN)
    .args([
      "diff",
      "--git",
      "nonexistent_ref_xyz..HEAD",
      "--repo",
      &repo.display().to_string(),
    ])
    .output()
    .expect("run bad rev diff");
  assert!(!bad_rev.status.success());

  let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_icon_dir_and_specdraw_toml_render_custom_svg_icons_and_reject_unsafe_svgs() {
  let tmp = std::env::temp_dir().join(format!("specdraw-cli-icon-dir-{}", std::process::id()));
  let _ = fs::remove_dir_all(&tmp);
  let repo = tmp.join("repo");
  let icons_dir = repo.join("icons");
  let bad_dir = tmp.join("bad-icons");
  let out_dir = tmp.join("out");
  fs::create_dir_all(&icons_dir).expect("mkdir icons");
  fs::create_dir_all(&bad_dir).expect("mkdir bad icons");
  fs::create_dir_all(repo.join(".git")).expect("mkdir .git");

  fs::write(
    icons_dir.join("acme-kms.svg"),
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor"><rect x="4" y="10" width="16" height="10" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/></svg>"#,
  )
  .expect("write clean custom icon");
  fs::write(
    bad_dir.join("evil.svg"),
    r#"<svg viewBox="0 0 24 24"><script>alert(1)</script><path d="M0 0h24"/></svg>"#,
  )
  .expect("write malicious svg");

  let diag_path = repo.join("platform.specdraw.yaml");
  fs::write(
    &diag_path,
    r#"version: "0.1"
meta:
  slug: "team-kms"
  title: "Team KMS Architecture"
canvas:
  width: 880
diagram:
  kind: "arch"
  layers:
    - id: "edge"
      name: "Edge API"
      tone: "blue"
      nodes:
        - { id: "gw", title: "API Gateway", icon: "rust" }
    - id: "sec"
      name: "Security"
      tone: "purple"
      nodes:
        - { id: "kms", title: "Acme KMS", subtitle: "Hardware HSM", icon: "acme_kms" }
  edges:
    - { from: "gw", to: "kms", kind: "main", label: "mTLS" }
"#,
  )
  .expect("write diag");

  // 1. Without --icon-dir or specdraw.toml, unknown custom icon fails validation.
  let no_icons = Command::new(BIN)
    .args(["validate", &diag_path.display().to_string(), "--no-config"])
    .output()
    .expect("run validate without icons");
  assert!(!no_icons.status.success());

  // 2. Malicious SVG directory fails fast with security error.
  let evil = Command::new(BIN)
    .args([
      "validate",
      &diag_path.display().to_string(),
      "--icon-dir",
      &bad_dir.display().to_string(),
      "--no-config",
    ])
    .output()
    .expect("run validate evil icons");
  assert!(!evil.status.success());
  assert!(String::from_utf8_lossy(&evil.stderr).contains("<script>"));

  // 3. Explicit --icon-dir passes --strict validate and renders SVG + PNG across themes.
  let ok_val = Command::new(BIN)
    .args([
      "validate",
      &diag_path.display().to_string(),
      "--icon-dir",
      &icons_dir.display().to_string(),
      "--strict",
      "--no-config",
    ])
    .output()
    .expect("run validate with --icon-dir");
  assert!(
    ok_val.status.success(),
    "validate --icon-dir failed: stdout={} stderr={}",
    String::from_utf8_lossy(&ok_val.stdout),
    String::from_utf8_lossy(&ok_val.stderr)
  );

  // 4. Auto-discovered `specdraw.toml` `icon_dir = "icons"` works without CLI flag.
  fs::write(repo.join("specdraw.toml"), "icon_dir = \"icons\"\n").expect("write specdraw.toml");
  let ok_render = Command::new(BIN)
    .args([
      "render",
      &diag_path.display().to_string(),
      "--out-dir",
      &out_dir.display().to_string(),
      "--formats",
      "svg,png",
      "--themes",
      "all",
    ])
    .output()
    .expect("run render via specdraw.toml icon_dir");
  assert!(
    ok_render.status.success(),
    "render with specdraw.toml icon_dir failed: stdout={} stderr={}",
    String::from_utf8_lossy(&ok_render.stdout),
    String::from_utf8_lossy(&ok_render.stderr)
  );
  let dark_svg = fs::read_to_string(out_dir.join("team-kms.dark.svg")).expect("read dark svg");
  assert!(dark_svg.contains(r#"data-icon="acme_kms""#));
  assert!(!dark_svg.contains("<foreignObject"));
  assert!(out_dir.join("team-kms.light.png").exists());

  let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_migrate_is_idempotent_checks_ci_and_validates_frozen_v0_1_compat_fixtures() {
  let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    .parent()
    .and_then(|p| p.parent())
    .expect("workspace root")
    .to_path_buf();

  // 1. All frozen IR v0.1 compatibility fixtures must pass `validate --strict` with 0 warnings.
  for rel in [
    "fixtures/compat/v0.1-arch.specdraw.yaml",
    "fixtures/compat/v0.1-flowchart.specdraw.yaml",
    "fixtures/compat/v0.1-er.specdraw.json",
  ] {
    let path = root.join(rel);
    let out = Command::new(BIN)
      .args(["validate", &path.display().to_string(), "--strict"])
      .output()
      .expect("validate frozen v0.1 fixture");
    assert!(
      out.status.success(),
      "frozen v0.1 fixture {rel} failed --strict: stdout={} stderr={}",
      String::from_utf8_lossy(&out.stdout),
      String::from_utf8_lossy(&out.stderr)
    );
  }

  // 2. Copy a v0.1 YAML fixture with comments into a temp dir and test `--check` (RED) -> `--in-place` -> `--check` (GREEN).
  let tmp = temp_dir("migrate");

  let yaml_copy = tmp.join("legacy.specdraw.yaml");
  let orig_yaml = fs::read_to_string(root.join("fixtures/compat/v0.1-arch.specdraw.yaml"))
    .expect("read compat yaml");
  fs::write(&yaml_copy, &orig_yaml).expect("write yaml copy");

  let check_red = Command::new(BIN)
    .args([
      "migrate",
      "--check",
      "--json",
      &yaml_copy.display().to_string(),
    ])
    .output()
    .expect("run migrate --check on v0.1");
  assert!(
    !check_red.status.success(),
    "migrate --check must fail on legacy v0.1 file"
  );
  let red_val: Value = serde_json::from_slice(&check_red.stdout).expect("valid check json");
  assert_eq!(red_val["ok"], false);
  assert_eq!(red_val["pending_migrations"], 1);

  let mig_in_place = Command::new(BIN)
    .args([
      "migrate",
      "--in-place",
      "--json",
      &yaml_copy.display().to_string(),
    ])
    .output()
    .expect("run migrate --in-place");
  assert!(
    mig_in_place.status.success(),
    "migrate --in-place failed: {}",
    String::from_utf8_lossy(&mig_in_place.stderr)
  );
  let after_first = fs::read_to_string(&yaml_copy).expect("read migrated yaml");
  assert!(after_first.contains("version: \"1.0\""));
  assert!(
    after_first.starts_with("# Frozen IR v0.1"),
    "migrate must preserve leading YAML comments"
  );

  // Second run is strictly idempotent (`changed: false`, byte-identical).
  let mig_again = Command::new(BIN)
    .args([
      "migrate",
      "--in-place",
      "--json",
      &yaml_copy.display().to_string(),
    ])
    .output()
    .expect("run second migrate --in-place");
  assert!(mig_again.status.success());
  let again_val: Value =
    serde_json::from_slice(&mig_again.stdout).expect("valid second migrate json");
  assert_eq!(again_val["files"][0]["changed"], false);
  assert_eq!(
    fs::read_to_string(&yaml_copy).expect("re-read"),
    after_first
  );

  // `--check` now passes GREEN.
  let check_green = Command::new(BIN)
    .args(["migrate", "--check", &yaml_copy.display().to_string()])
    .output()
    .expect("run migrate --check after migration");
  assert!(
    check_green.status.success(),
    "migrate --check must pass after migration: stderr={}",
    String::from_utf8_lossy(&check_green.stderr)
  );

  // 3. Reverse test: unsupported future version fails cleanly.
  let bad_path = tmp.join("future.specdraw.yaml");
  fs::write(
    &bad_path,
    "version: \"9.9\"\nmeta:\n  title: \"Future\"\ndiagram:\n  kind: \"flowchart\"\n  nodes:\n    - { id: \"a\", label: \"A\" }\n",
  )
  .expect("write bad version");
  let bad_out = Command::new(BIN)
    .args(["migrate", &bad_path.display().to_string()])
    .output()
    .expect("run migrate on unsupported version");
  assert!(!bad_out.status.success());
  assert!(
    String::from_utf8_lossy(&bad_out.stderr).contains("Unsupported IR version '9.9'"),
    "unexpected stderr: {}",
    String::from_utf8_lossy(&bad_out.stderr)
  );

  let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_render_progressive_exports_multi_slide_pptx_stepped_svgs_pngs_and_custom_stages() {
  let tmp = temp_dir("progressive");
  let out_auto = tmp.join("auto");
  let out_custom = tmp.join("custom");
  let stages_file = tmp.join("stages.yaml");

  let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
  let arch_fixture = manifest_dir.join("../../fixtures/arch-engine.specdraw.yaml");
  let icons_fixture = manifest_dir.join("../../fixtures/arch-cloud-ai-icons.specdraw.yaml");

  // 1. Auto progressive mode (step-numbered arch) emits stepped SVGs, PNGs, and multi-slide PPTX.
  let auto_out = Command::new(BIN)
    .args([
      "render",
      &arch_fixture.display().to_string(),
      "--out-dir",
      &out_auto.display().to_string(),
      "--stem",
      "engine",
      "--formats",
      "svg,png,pptx",
      "--themes",
      "light",
      "--progressive",
      "--scale",
      "1.0",
    ])
    .output()
    .expect("run progressive render");
  assert!(
    auto_out.status.success(),
    "progressive render failed: stdout={} stderr={}",
    String::from_utf8_lossy(&auto_out.stdout),
    String::from_utf8_lossy(&auto_out.stderr)
  );
  let manifest: Value = serde_json::from_slice(&auto_out.stdout).expect("parse manifest");
  assert_eq!(manifest["ok"], true);
  assert_eq!(manifest["outputs"][0]["progressive"], true);
  let slide_count = manifest["outputs"][0]["slide_count"]
    .as_u64()
    .expect("slide_count") as usize;
  assert!(
    slide_count >= 4,
    "expected >= 4 progressive slides, got {slide_count}"
  );
  assert!(out_auto.join("engine.light.pptx").exists());
  let pptx_bytes = fs::read(out_auto.join("engine.light.pptx")).expect("read pptx");
  assert!(pptx_bytes.starts_with(b"PK\x03\x04"));
  for idx in 1..=slide_count {
    let svg_path = out_auto.join(format!("engine.light.step-{idx:02}.svg"));
    let png_path = out_auto.join(format!("engine.light.step-{idx:02}.png"));
    assert!(svg_path.exists(), "missing {}", svg_path.display());
    assert!(png_path.exists(), "missing {}", png_path.display());
    let svg_text = fs::read_to_string(&svg_path).expect("read step svg");
    assert!(!svg_text.contains("<foreignObject"));
    assert!(svg_text.contains("specdraw-progressive-overlay"));
    let png_bytes = fs::read(&png_path).expect("read step png");
    assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
  }

  // 2. Explicit --stages + --no-overview renders exact custom CJK stage deck.
  fs::write(
    &stages_file,
    r#"
stages:
  - title: "客户端接入"
    nodes: ["web_ui", "cli_app", "cf_edge"]
  - title: "推理编排与数据面"
    groups: ["compute", "data"]
"#,
  )
  .expect("write stages file");

  let custom_out = Command::new(BIN)
    .args([
      "render",
      &icons_fixture.display().to_string(),
      "--out-dir",
      &out_custom.display().to_string(),
      "--stem",
      "cloud",
      "--formats",
      "svg,pptx",
      "--stages",
      &stages_file.display().to_string(),
      "--no-overview",
    ])
    .output()
    .expect("run custom progressive render");
  assert!(
    custom_out.status.success(),
    "custom stages render failed: {}",
    String::from_utf8_lossy(&custom_out.stderr)
  );
  let custom_manifest: Value = serde_json::from_slice(&custom_out.stdout).expect("custom json");
  assert_eq!(custom_manifest["outputs"][0]["slide_count"], 2);
  let step1_svg = fs::read_to_string(out_custom.join("cloud.step-01.svg")).expect("read step1");
  assert!(step1_svg.contains("客户端接入"));
  assert!(out_custom.join("cloud.pptx").exists());

  // 3. Reverse check: --progressive + --stdout must fail cleanly.
  let bad_stdout = Command::new(BIN)
    .args([
      "render",
      &arch_fixture.display().to_string(),
      "--progressive",
      "--stdout",
    ])
    .output()
    .expect("run progressive stdout");
  assert!(!bad_stdout.status.success());
  assert!(
    String::from_utf8_lossy(&bad_stdout.stderr).contains("--stdout cannot be combined"),
    "unexpected stderr: {}",
    String::from_utf8_lossy(&bad_stdout.stderr)
  );

  let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_check_rules_and_git_diff_rules_gate_red_to_green() {
  let tmp = temp_dir("check-rules");
  let repo = tmp.join("repo");
  fs::create_dir_all(repo.join("docs")).expect("mkdir docs");
  fs::create_dir_all(repo.join("infra")).expect("mkdir infra");

  let run_git_ok = |args: &[&str]| {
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
  run_git_ok(&["init", "-b", "main"]);
  run_git_ok(&["config", "user.email", "ci@specdraw.dev"]);
  run_git_ok(&["config", "user.name", "SpecDraw CI"]);

  // Repository specdraw.toml combining theme defaults + declarative architecture rules.
  fs::write(
    repo.join("specdraw.toml"),
    r#"
theme = "editorial-light"

[rules]
forbid_cycles = true
max_fan_out = 3

[[rules.forbid_edge]]
id = "no-clients-to-data"
from = "group:clients"
to = "group:data"
reason = "Clients must never bypass API layer to call Data directly"
"#,
  )
  .expect("write specdraw.toml");

  let clean_doc = r#"
version: "1.0"
meta:
  slug: "app"
  title: "Clean Layered App"
diagram:
  kind: "arch"
  layers:
    - id: "clients"
      name: "Clients"
      tone: "blue"
      nodes: [{ id: "web", title: "Web UI" }]
    - id: "api"
      name: "API"
      tone: "teal"
      nodes: [{ id: "svc", title: "API Gateway" }]
    - id: "data"
      name: "Data"
      tone: "purple"
      nodes: [{ id: "pg", title: "PostgreSQL" }]
  edges:
    - { from: "web", to: "svc", kind: "main" }
    - { from: "svc", to: "pg", kind: "main" }
"#;
  let arch_path = repo.join("docs/app.specdraw.yaml");
  fs::write(&arch_path, clean_doc).expect("write clean arch");
  let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
  let aws_tf = fs::read_to_string(manifest_dir.join("../../fixtures/terraform/aws-cloud-stack.tf"))
    .expect("read aws tf");
  let tf_path = repo.join("infra/main.tf");
  fs::write(&tf_path, &aws_tf).expect("write tf");
  run_git_ok(&["add", "."]);
  run_git_ok(&["commit", "-m", "initial clean stack"]);

  // 1. GREEN: auto-discovered specdraw.toml passes across both native IR and Terraform .tf.
  let green_check = Command::new(BIN)
    .args([
      "check-rules",
      &arch_path.display().to_string(),
      &tf_path.display().to_string(),
      "--json",
    ])
    .output()
    .expect("run green check-rules");
  assert!(
    green_check.status.success(),
    "clean check-rules failed: stdout={} stderr={}",
    String::from_utf8_lossy(&green_check.stdout),
    String::from_utf8_lossy(&green_check.stderr)
  );
  let green_json: Value = serde_json::from_slice(&green_check.stdout).expect("parse green json");
  assert_eq!(green_json["ok"], true);
  assert_eq!(green_json["total_files"], 2);
  assert_eq!(green_json["files"][0]["source"], "specdraw");
  assert_eq!(green_json["files"][1]["source"], "terraform");

  // 2. RED: Add forbidden `web -> pg` edge and verify both `check-rules` AND `diff --git --fail-on-rule-violations` fail!
  let bad_doc = format!("{clean_doc}    - {{ from: \"web\", to: \"pg\", kind: \"dashed\" }}\n");
  fs::write(&arch_path, &bad_doc).expect("write bad arch");
  run_git_ok(&["add", "."]);
  run_git_ok(&["commit", "-m", "add forbidden client->db call"]);

  let red_check = Command::new(BIN)
    .args(["check-rules", &arch_path.display().to_string(), "--json"])
    .output()
    .expect("run red check-rules");
  assert!(
    !red_check.status.success(),
    "violated check-rules must exit non-zero"
  );
  let red_json: Value = serde_json::from_slice(&red_check.stdout).expect("parse red json");
  assert_eq!(red_json["ok"], false);
  assert_eq!(red_json["report"]["error_count"], 1);
  assert_eq!(red_json["report"]["violations"][0]["code"], "FORBID_EDGE");

  let red_git_diff = Command::new(BIN)
    .args([
      "diff",
      "--git",
      "HEAD~1..HEAD",
      "--repo",
      &repo.display().to_string(),
      "--fail-on-rule-violations",
      "--json",
    ])
    .output()
    .expect("run diff --git --fail-on-rule-violations");
  assert!(
    !red_git_diff.status.success(),
    "diff --git --fail-on-rule-violations must exit non-zero on rule violation"
  );
  let diff_json: Value = serde_json::from_slice(&red_git_diff.stdout).expect("parse diff json");
  assert_eq!(diff_json["has_rule_violations"], true);
  assert_eq!(diff_json["total_rule_violations"], 1);

  let _ = fs::remove_dir_all(&tmp);
}
