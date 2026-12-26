//! Single-binary headless CLI and stdio MCP server for `specdraw`.
//!
//! Subcommands:
//! - `init`     Generate a zero-lint starter `.specdraw.yaml` / `.specdraw.json`
//! - `validate` Validate IR + layout + A* routing + all 8 geometric lint gates (JSON output)
//! - `render`   Render SVG / PNG / PDF in light, dark, or both themes
//! - `schema`   Export Draft 2020-12 JSON Schema for the IR v0.1 contract
//! - `mcp`      Start the stdio JSON-RPC 2.0 MCP server for AI Agents

mod mcp;
mod templates;

use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use serde_json::json;
use specdraw_core::convert_flowchart_to_arch;
use specdraw_core::import::{MermaidImportOptions, import_mermaid};
use specdraw_core::ir::{
  DiagramKind, Document, ThemePreset, diagram_kind_schema, document_json_schema_pretty,
};
use specdraw_core::render::{Engine, RenderTarget};

use crate::mcp::{parse_kind, syntax_error_report};
use crate::templates::starter_content;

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
    "validate" => cmd_validate(&args[1..]),
    "render" => cmd_render(&args[1..]),
    "schema" => cmd_schema(&args[1..]),
    "mcp" => {
      let stdin = io::stdin();
      let stdout = io::stdout();
      mcp::serve_stdio(stdin.lock(), stdout.lock())?;
      Ok(ExitCode::SUCCESS)
    }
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
  init       Generate a valid starter template (--kind arch|mindmap|sequence|flowchart|class|er|state)
  import     Convert external syntax (--from mermaid) into canonical IR + auto-lint
  validate   Run IR + layout + A* routing + 8-gate geometric lint (outputs JSON report)
  render     Render SVG / PNG / PDF artifacts (--formats svg,png,pdf --themes doc|light|dark|both)
  schema     Export canonical IR v0.1 JSON Schema (--kind optional)
  mcp        Start stdio JSON-RPC 2.0 MCP server for AI agents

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
          "Usage: specdraw init [--kind arch|mindmap|sequence|flowchart|class|er|state] [--format yaml|json] [--slug NAME] [--out PATH]"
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
  let mut from_fmt = String::from("mermaid");
  let mut as_json = false;
  let mut out_path: Option<PathBuf> = None;
  let mut title: Option<String> = None;
  let mut slug: Option<String> = None;
  let mut theme = ThemePreset::EditorialLight;
  let mut strict = false;
  let mut json_report = false;
  let mut enhance = false;
  let mut as_arch = false;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw import <INPUT.mmd|-> --from mermaid [--format yaml|json] [--out PATH] [--title TITLE] [--slug SLUG] [--theme light|dark|blueprint|academic|sketch] [--enhance] [--as-arch] [--json] [--strict]"
        );
        return Ok(ExitCode::SUCCESS);
      }
      "--from" => {
        i += 1;
        from_fmt = args
          .get(i)
          .ok_or("--from requires a source format (mermaid)")?
          .to_ascii_lowercase();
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
        theme = ThemePreset::parse(val).ok_or_else(|| {
          format!("invalid --theme '{val}'; expected light, dark, blueprint, academic, or sketch")
        })?;
      }
      "--strict" => strict = true,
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

  if from_fmt != "mermaid" {
    return Err(format!(
      "unsupported --from format '{from_fmt}'; currently supported: mermaid"
    ));
  }

  let input_arg = input.ok_or("missing input path (use `-` to read from stdin)")?;
  let raw = read_input(&input_arg)?;
  let opts = MermaidImportOptions {
    title,
    slug,
    theme,
    enhance,
  };
  let mut imported = import_mermaid(&raw, &opts).map_err(|e| e.to_string())?;
  if as_arch {
    imported.document = convert_flowchart_to_arch(&imported.document)?;
  }

  let mut engine = Engine::bundled();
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
    report.ok && (!strict || (report.warning_count == 0 && imported.warnings.is_empty()));
  Ok(if passed {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  })
}

fn cmd_validate(args: &[String]) -> Result<ExitCode, String> {
  let mut input: Option<String> = None;
  let mut strict = false;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!("Usage: specdraw validate <INPUT.specdraw.yaml|-> [--json] [--strict]");
        return Ok(ExitCode::SUCCESS);
      }
      "--json" => {}
      "--strict" => strict = true,
      val if val.starts_with('-') && val != "-" => {
        return Err(format!("unknown option '{val}' in `validate`"));
      }
      val => input = Some(val.to_owned()),
    }
    i += 1;
  }

  let input_arg = input.ok_or("missing input path (use `-` to read from stdin)")?;
  let raw = read_input(&input_arg)?;

  let report = match Document::parse(&raw) {
    Ok(doc) => {
      let mut engine = Engine::bundled();
      engine.validate(&doc)
    }
    Err(err) => syntax_error_report(err.to_string()),
  };

  println!(
    "{}",
    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
  );

  let passed = report.ok && (!strict || report.warning_count == 0);
  Ok(if passed {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  })
}

fn cmd_render(args: &[String]) -> Result<ExitCode, String> {
  let mut input: Option<String> = None;
  let mut out_dir = PathBuf::from(".");
  let mut stem_override: Option<String> = None;
  let mut formats_arg = String::from("svg,png");
  let mut themes_arg = String::from("doc");
  let mut scale = 2.0_f32;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw render <INPUT|-> [--out-dir DIR] [--stem NAME] [--formats svg,png,pdf] [--themes doc|light|dark|both|blueprint|academic|sketch|all] [--scale 2.0]"
        );
        return Ok(ExitCode::SUCCESS);
      }
      "--out-dir" | "-o" => {
        i += 1;
        out_dir = PathBuf::from(args.get(i).ok_or("--out-dir requires a path")?);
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
        scale = raw_s
          .parse::<f32>()
          .map_err(|_| format!("invalid --scale '{raw_s}'"))?;
      }
      "--json" => {}
      val if val.starts_with('-') && val != "-" => {
        return Err(format!("unknown option '{val}' in `render`"));
      }
      val => input = Some(val.to_owned()),
    }
    i += 1;
  }

  let input_arg = input.ok_or("missing input path (use `-` to read from stdin)")?;
  let raw = read_input(&input_arg)?;
  let doc = match Document::parse(&raw) {
    Ok(d) => d,
    Err(err) => {
      let rep = syntax_error_report(err.to_string());
      println!(
        "{}",
        serde_json::to_string_pretty(&rep).map_err(|e| e.to_string())?
      );
      return Ok(ExitCode::FAILURE);
    }
  };

  let ir_report = doc.validate();
  if !ir_report.ok {
    println!(
      "{}",
      serde_json::to_string_pretty(&ir_report).map_err(|e| e.to_string())?
    );
    return Ok(ExitCode::FAILURE);
  }

  let fmt_tokens: Vec<String> = formats_arg
    .split(',')
    .map(|s| s.trim().to_ascii_lowercase())
    .filter(|s| !s.is_empty())
    .collect();
  for tok in &fmt_tokens {
    if !matches!(tok.as_str(), "svg" | "png" | "pdf") {
      return Err(format!(
        "unsupported format '{tok}'; expected subset of svg,png,pdf"
      ));
    }
  }
  let want_svg = fmt_tokens.iter().any(|f| f == "svg");
  let want_png = fmt_tokens.iter().any(|f| f == "png");
  let want_pdf = fmt_tokens.iter().any(|f| f == "pdf");

  let variants: Vec<(Option<&str>, ThemePreset)> = match themes_arg.to_ascii_lowercase().as_str() {
    "doc" => vec![(None, doc.theme.preset)],
    "both" => vec![
      (Some("light"), ThemePreset::EditorialLight),
      (Some("dark"), ThemePreset::EditorialDark),
    ],
    "all" => ThemePreset::ALL
      .iter()
      .map(|&p| (Some(p.file_suffix()), p))
      .collect(),
    other => match ThemePreset::parse(other) {
      Some(preset) => vec![(Some(preset.file_suffix()), preset)],
      None => {
        return Err(format!(
          "invalid --themes '{other}'; expected doc, light, dark, both, blueprint, academic, sketch, or all"
        ));
      }
    },
  };

  fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
  let stem = stem_override.as_deref().unwrap_or(doc.meta.slug.as_str());
  let mut engine = Engine::bundled();

  let mut outputs = Vec::new();
  let mut all_ok = true;

  let target = RenderTarget::from_outputs(want_svg, want_png || want_pdf);
  for (suffix, preset) in variants {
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

  let manifest = json!({
    "ok": all_ok,
    "outputs": outputs,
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

fn cmd_schema(args: &[String]) -> Result<ExitCode, String> {
  let mut kind: Option<DiagramKind> = None;
  let mut out_path: Option<PathBuf> = None;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw schema [--kind arch|mindmap|sequence|flowchart|class|er|state] [--out PATH]"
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

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn all_seven_init_templates_parse_and_pass_all_eight_lint_gates() {
    let mut engine = Engine::bundled();
    for kind in [
      DiagramKind::Arch,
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

    // Unsupported source format returns an explicit error.
    let bad = run(&[
      "import".into(),
      tmp_dir.join("flow.mmd").display().to_string(),
      "--from".into(),
      "dot".into(),
    ]);
    assert!(bad.is_err());

    let _ = fs::remove_dir_all(&tmp_dir);
  }
}
