//! Minimal zero-dependency stdio JSON-RPC 2.0 MCP Server (`specdraw mcp`).
//!
//! Exposes 5 tools reusing a single long-lived [`Engine`]:
//! - `specdraw_schema`: export IR v0.1 JSON Schema (full document or specific diagram kind)
//! - `specdraw_init`: generate a valid 0-lint starter `.specdraw.yaml` / `.specdraw.json`
//! - `specdraw_import`: convert external syntax (e.g., Mermaid) into canonical IR + auto-lint
//! - `specdraw_validate`: parse, layout, A* route, and run all 8 deterministic geometric lint gates
//! - `specdraw_render`: render SVG / PNG / PDF (inline SVG and/or written to `out_dir`)

use std::fs;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specdraw_core::convert_flowchart_to_arch;
use specdraw_core::diagnostics::{Diagnostic, DiagnosticCode, ValidationMetrics, ValidationReport};
use specdraw_core::import::{MermaidImportOptions, import_mermaid};
use specdraw_core::ir::{
  DiagramKind, Document, ThemePreset, diagram_kind_schema, document_json_schema,
};
use specdraw_core::render::{Engine, RenderTarget};

use crate::templates::starter_content;

const SERVER_NAME: &str = "specdraw";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
const DEFAULT_PROTOCOL_VERSION: &str = "2024-11-05";

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
  #[allow(dead_code)]
  jsonrpc: Option<String>,
  id: Option<Value>,
  method: String,
  #[serde(default)]
  params: Value,
}

#[derive(Debug, Serialize)]
struct JsonRpcResponse {
  jsonrpc: &'static str,
  id: Value,
  #[serde(skip_serializing_if = "Option::is_none")]
  result: Option<Value>,
  #[serde(skip_serializing_if = "Option::is_none")]
  error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
struct JsonRpcError {
  code: i32,
  message: String,
}

/// Runs the stdio JSON-RPC loop over arbitrary `reader` and `writer` streams.
pub fn serve_stdio<R: BufRead, W: Write>(mut reader: R, mut writer: W) -> Result<(), String> {
  let mut engine = Engine::bundled();
  let mut line = String::new();

  loop {
    line.clear();
    let n = reader.read_line(&mut line).map_err(|e| e.to_string())?;
    if n == 0 {
      break;
    }
    let trimmed = line.trim();
    if trimmed.is_empty() {
      continue;
    }

    let req: JsonRpcRequest = match serde_json::from_str(trimmed) {
      Ok(r) => r,
      Err(err) => {
        let resp = JsonRpcResponse {
          jsonrpc: "2.0",
          id: Value::Null,
          result: None,
          error: Some(JsonRpcError {
            code: -32700,
            message: format!("Parse error: {err}"),
          }),
        };
        write_response(&mut writer, &resp)?;
        continue;
      }
    };

    // Notifications (no `id`) require no response per JSON-RPC 2.0.
    let Some(id) = req.id else {
      continue;
    };

    let resp = dispatch_request(&mut engine, id, &req.method, &req.params);
    write_response(&mut writer, &resp)?;
  }

  Ok(())
}

fn write_response<W: Write>(writer: &mut W, resp: &JsonRpcResponse) -> Result<(), String> {
  let encoded = serde_json::to_string(resp).map_err(|e| e.to_string())?;
  writer
    .write_all(encoded.as_bytes())
    .and_then(|_| writer.write_all(b"\n"))
    .and_then(|_| writer.flush())
    .map_err(|e| e.to_string())
}

fn dispatch_request(
  engine: &mut Engine,
  id: Value,
  method: &str,
  params: &Value,
) -> JsonRpcResponse {
  match method {
    "initialize" => {
      let proto = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_PROTOCOL_VERSION);
      ok_resp(
        id,
        json!({
          "protocolVersion": proto,
          "capabilities": {
            "tools": { "listChanged": false }
          },
          "serverInfo": {
            "name": SERVER_NAME,
            "version": SERVER_VERSION
          }
        }),
      )
    }
    "ping" => ok_resp(id, json!({})),
    "tools/list" => ok_resp(id, json!({ "tools": tool_definitions() })),
    "tools/call" => handle_tool_call(engine, id, params),
    _ => err_resp(id, -32601, format!("Method not found: {method}")),
  }
}

fn tool_definitions() -> Value {
  json!([
    {
      "name": "specdraw_schema",
      "description": "Export the canonical IR v0.1 JSON Schema (full Document or specific diagram kind: arch, mindmap, sequence, flowchart, class, er, state).",
      "inputSchema": {
        "type": "object",
        "properties": {
          "kind": {
            "type": "string",
            "enum": ["arch", "mindmap", "sequence", "flowchart", "class", "er", "state"],
            "description": "Optional diagram kind to scope schema; omit for full Document schema."
          }
        },
        "additionalProperties": false
      }
    },
    {
      "name": "specdraw_init",
      "description": "Generate a clean, zero-lint starter IR template for arch, mindmap, sequence, flowchart, class, er, or state.",
      "inputSchema": {
        "type": "object",
        "properties": {
          "kind": {
            "type": "string",
            "enum": ["arch", "mindmap", "sequence", "flowchart", "class", "er", "state"]
          },
          "format": {
            "type": "string",
            "enum": ["yaml", "json"],
            "default": "yaml"
          },
          "slug": {
            "type": "string",
            "default": "diagram"
          }
        },
        "required": ["kind"],
        "additionalProperties": false
      }
    },
    {
      "name": "specdraw_validate",
      "description": "Validate a .specdraw.yaml/.specdraw.json string or JSON Document object through IR checks, layout, 8px A* orthogonal routing, and all 8 deterministic geometric quality gates.",
      "inputSchema": {
        "type": "object",
        "properties": {
          "source": {
            "type": "string",
            "description": "Raw .specdraw.yaml or .specdraw.json document text."
          },
          "document": {
            "type": "object",
            "description": "Structured IR v0.1 Document JSON object (alternative to `source`)."
          }
        },
        "additionalProperties": false
      }
    },
    {
      "name": "specdraw_render",
      "description": "Render an IR v0.1 diagram to SVG, PNG, and/or PDF in light, dark, or both themes, returning validation metrics, file paths, and optional inline SVG.",
      "inputSchema": {
        "type": "object",
        "properties": {
          "source": {
            "type": "string",
            "description": "Raw .specdraw.yaml or .specdraw.json document text."
          },
          "document": {
            "type": "object",
            "description": "Structured IR v0.1 Document JSON object (alternative to `source`)."
          },
          "out_dir": {
            "type": "string",
            "description": "Optional directory path where rendered artifacts will be written."
          },
          "stem": {
            "type": "string",
            "description": "Optional output filename stem (defaults to meta.slug)."
          },
          "formats": {
            "type": "array",
            "items": { "type": "string", "enum": ["svg", "png", "pdf"] },
            "default": ["svg"]
          },
          "themes": {
            "type": "string",
            "enum": ["doc", "light", "dark", "both", "blueprint", "academic", "sketch", "all"],
            "default": "doc"
          },
          "scale": {
            "type": "number",
            "default": 2.0
          },
          "include_svg": {
            "type": "boolean",
            "description": "Include raw SVG text in tool response (defaults to true when out_dir is omitted)."
          }
        },
        "additionalProperties": false
      }
    },
    {
      "name": "specdraw_import",
      "description": "Convert a Mermaid diagram (flowchart/graph, sequenceDiagram, mindmap, classDiagram, erDiagram, or stateDiagram-v2) into canonical IR v0.1 YAML/JSON and immediately run all 8 deterministic geometric lint gates.",
      "inputSchema": {
        "type": "object",
        "properties": {
          "from": {
            "type": "string",
            "enum": ["mermaid"],
            "default": "mermaid"
          },
          "source": {
            "type": "string",
            "description": "Raw Mermaid source text (flowchart/graph, sequenceDiagram, mindmap, classDiagram, erDiagram, or stateDiagram-v2)."
          },
          "format": {
            "type": "string",
            "enum": ["yaml", "json"],
            "default": "yaml"
          },
          "title": { "type": "string" },
          "slug": { "type": "string" },
          "enhance": {
            "type": "boolean",
            "default": false,
            "description": "Opt-in SpecDraw visual polish: assign semantic tones by node shape/role and animate primary paths without altering topology or explicit Mermaid colors."
          },
          "target_kind": {
            "type": "string",
            "enum": ["auto", "arch"],
            "default": "auto",
            "description": "Optional target IR kind. Set `arch` to upgrade a Mermaid flowchart into a 12-column layered architecture diagram."
          }
        },
        "required": ["source"],
        "additionalProperties": false
      }
    }
  ])
}

fn handle_tool_call(engine: &mut Engine, id: Value, params: &Value) -> JsonRpcResponse {
  let Some(name) = params.get("name").and_then(Value::as_str) else {
    return err_resp(id, -32602, "Missing tool `name`".into());
  };
  let args = params
    .get("arguments")
    .cloned()
    .unwrap_or_else(|| json!({}));

  match name {
    "specdraw_schema" => {
      let schema = match args.get("kind").and_then(Value::as_str) {
        None => document_json_schema(),
        Some(k) => match parse_kind(k) {
          Ok(kind) => diagram_kind_schema(kind),
          Err(msg) => return tool_error(id, msg),
        },
      };
      match serde_json::to_string_pretty(&schema) {
        Ok(text) => tool_text(id, text, false),
        Err(e) => tool_error(id, e.to_string()),
      }
    }
    "specdraw_init" => {
      let kind_str = args.get("kind").and_then(Value::as_str).unwrap_or("arch");
      let kind = match parse_kind(kind_str) {
        Ok(k) => k,
        Err(msg) => return tool_error(id, msg),
      };
      let as_json = args
        .get("format")
        .and_then(Value::as_str)
        .is_some_and(|f| f.eq_ignore_ascii_case("json"));
      let slug = args
        .get("slug")
        .and_then(Value::as_str)
        .unwrap_or("diagram");
      match starter_content(kind, slug, as_json) {
        Ok(content) => tool_text(id, content, false),
        Err(e) => tool_error(id, e),
      }
    }
    "specdraw_validate" => {
      let report = match extract_document(&args) {
        Ok(doc) => engine.validate(&doc),
        Err(syntax_report) => syntax_report,
      };
      let is_err = !report.ok;
      match serde_json::to_string_pretty(&report) {
        Ok(text) => tool_text(id, text, is_err),
        Err(e) => tool_error(id, e.to_string()),
      }
    }
    "specdraw_render" => handle_render_tool(engine, id, &args),
    "specdraw_import" => handle_import_tool(engine, id, &args),
    _ => err_resp(id, -32602, format!("Unknown tool: {name}")),
  }
}

fn handle_import_tool(engine: &mut Engine, id: Value, args: &Value) -> JsonRpcResponse {
  let from = args
    .get("from")
    .and_then(Value::as_str)
    .unwrap_or("mermaid");
  if !from.eq_ignore_ascii_case("mermaid") {
    return tool_error(
      id,
      format!("Unsupported import source '{from}'; expected 'mermaid'."),
    );
  }
  let Some(source) = args.get("source").and_then(Value::as_str) else {
    return tool_error(id, "Missing required string field `source`.".into());
  };
  let as_json = args
    .get("format")
    .and_then(Value::as_str)
    .is_some_and(|f| f.eq_ignore_ascii_case("json"));
  let opts = MermaidImportOptions {
    title: args
      .get("title")
      .and_then(Value::as_str)
      .map(ToOwned::to_owned),
    slug: args
      .get("slug")
      .and_then(Value::as_str)
      .map(ToOwned::to_owned),
    theme: ThemePreset::EditorialLight,
    enhance: args
      .get("enhance")
      .and_then(Value::as_bool)
      .unwrap_or(false),
  };
  let mut imported = match import_mermaid(source, &opts) {
    Ok(r) => r,
    Err(err) => return tool_error(id, err.to_string()),
  };
  let target_kind = args
    .get("target_kind")
    .and_then(Value::as_str)
    .unwrap_or("auto");
  if target_kind.eq_ignore_ascii_case("arch") {
    match convert_flowchart_to_arch(&imported.document) {
      Ok(converted) => imported.document = converted,
      Err(err) => return tool_error(id, err),
    }
  } else if !target_kind.eq_ignore_ascii_case("auto") {
    return tool_error(
      id,
      format!("Unsupported target_kind '{target_kind}'; expected 'auto' or 'arch'."),
    );
  }
  let report = engine.validate(&imported.document);
  let output = if as_json {
    imported.document.to_json_pretty()
  } else {
    imported.document.to_yaml()
  };
  let serialized = match output {
    Ok(s) => s,
    Err(e) => return tool_error(id, e.to_string()),
  };
  let payload = json!({
    "ok": report.ok,
    "source_kind": imported.source_kind,
    "format": if as_json { "json" } else { "yaml" },
    "output": serialized,
    "warnings": imported.warnings,
    "report": report,
  });
  match serde_json::to_string_pretty(&payload) {
    Ok(text) => tool_text(id, text, !report.ok),
    Err(e) => tool_error(id, e.to_string()),
  }
}

fn handle_render_tool(engine: &mut Engine, id: Value, args: &Value) -> JsonRpcResponse {
  let doc = match extract_document(args) {
    Ok(d) => d,
    Err(report) => {
      let text = serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".into());
      return tool_text(id, text, true);
    }
  };

  let ir_report = doc.validate();
  if !ir_report.ok {
    let text = serde_json::to_string_pretty(&ir_report).unwrap_or_else(|_| "{}".into());
    return tool_text(id, text, true);
  }

  let out_dir = args
    .get("out_dir")
    .and_then(Value::as_str)
    .map(PathBuf::from);
  if let Some(dir) = &out_dir
    && let Err(e) = fs::create_dir_all(dir)
  {
    return tool_error(id, format!("Failed to create out_dir: {e}"));
  }

  let stem = args
    .get("stem")
    .and_then(Value::as_str)
    .filter(|s| !s.trim().is_empty())
    .unwrap_or(doc.meta.slug.as_str());
  let scale = args
    .get("scale")
    .and_then(Value::as_f64)
    .map_or(2.0_f32, |s| s as f32);
  let include_svg = args
    .get("include_svg")
    .and_then(Value::as_bool)
    .unwrap_or(out_dir.is_none());

  let formats: Vec<&str> = args
    .get("formats")
    .and_then(Value::as_array)
    .map(|arr| arr.iter().filter_map(Value::as_str).collect())
    .filter(|v: &Vec<&str>| !v.is_empty())
    .unwrap_or_else(|| vec!["svg"]);
  let want_svg = formats.contains(&"svg");
  let want_png = formats.contains(&"png");
  let want_pdf = formats.contains(&"pdf");

  let themes_mode = args.get("themes").and_then(Value::as_str).unwrap_or("doc");
  let variants: Vec<(Option<&str>, ThemePreset)> = match themes_mode {
    "both" => vec![
      (Some("light"), ThemePreset::EditorialLight),
      (Some("dark"), ThemePreset::EditorialDark),
    ],
    "all" => ThemePreset::ALL
      .iter()
      .map(|&p| (Some(p.file_suffix()), p))
      .collect(),
    "doc" => vec![(None, doc.theme.preset)],
    other => match ThemePreset::parse(other) {
      Some(p) => vec![(Some(p.file_suffix()), p)],
      None => vec![(None, doc.theme.preset)],
    },
  };

  let mut outputs = Vec::new();
  let mut all_ok = true;

  let need_browser = include_svg || (out_dir.is_some() && want_svg);
  let need_usvg = out_dir.is_some() && (want_png || want_pdf);
  let target = RenderTarget::from_outputs(need_browser, need_usvg);

  for (suffix, preset) in variants {
    let mut themed = doc.clone();
    themed.theme.preset = preset;

    let t0 = Instant::now();
    let rendered = match engine.render_with_target(&themed, target) {
      Ok(r) => r,
      Err(e) => return tool_error(id, e.to_string()),
    };
    let render_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
    all_ok &= rendered.report.ok;

    let mut files = Vec::new();
    let base_name = match suffix {
      Some(s) => format!("{stem}.{s}"),
      None => stem.to_owned(),
    };

    if let Some(dir) = &out_dir {
      if want_svg {
        let p = dir.join(format!("{base_name}.svg"));
        if let Err(e) = fs::write(&p, &rendered.svg) {
          return tool_error(id, format!("Failed writing SVG: {e}"));
        }
        files.push(p.display().to_string());
      }
      if want_png && want_pdf {
        match engine.export_png_and_pdf(&rendered, scale) {
          Ok((png, pdf)) => {
            let pp = dir.join(format!("{base_name}.png"));
            let pf = dir.join(format!("{base_name}.pdf"));
            if let Err(e) = fs::write(&pp, png).and_then(|_| fs::write(&pf, pdf)) {
              return tool_error(id, format!("Failed writing PNG/PDF: {e}"));
            }
            files.push(pp.display().to_string());
            files.push(pf.display().to_string());
          }
          Err(e) => return tool_error(id, e.to_string()),
        }
      } else if want_png {
        match engine.export_png(&rendered, scale) {
          Ok(png) => {
            let pp = dir.join(format!("{base_name}.png"));
            if let Err(e) = fs::write(&pp, png) {
              return tool_error(id, format!("Failed writing PNG: {e}"));
            }
            files.push(pp.display().to_string());
          }
          Err(e) => return tool_error(id, e.to_string()),
        }
      } else if want_pdf {
        match engine.export_pdf(&rendered) {
          Ok(pdf) => {
            let pf = dir.join(format!("{base_name}.pdf"));
            if let Err(e) = fs::write(&pf, pdf) {
              return tool_error(id, format!("Failed writing PDF: {e}"));
            }
            files.push(pf.display().to_string());
          }
          Err(e) => return tool_error(id, e.to_string()),
        }
      }
    }

    let mut entry = json!({
      "theme": preset.as_str(),
      "width": rendered.width,
      "height": rendered.height,
      "render_ms": render_ms,
      "files": files,
      "report": rendered.report,
    });
    if include_svg && let Some(obj) = entry.as_object_mut() {
      obj.insert("svg".into(), Value::String(rendered.svg));
    }
    outputs.push(entry);
  }

  let payload = json!({
    "ok": all_ok,
    "outputs": outputs,
  });
  match serde_json::to_string_pretty(&payload) {
    Ok(text) => tool_text(id, text, !all_ok),
    Err(e) => tool_error(id, e.to_string()),
  }
}

fn extract_document(args: &Value) -> Result<Document, ValidationReport> {
  if let Some(src) = args.get("source").and_then(Value::as_str) {
    return Document::parse(src).map_err(|err| syntax_error_report(err.to_string()));
  }
  if let Some(doc_val) = args.get("document") {
    return serde_json::from_value::<Document>(doc_val.clone())
      .map_err(|err| syntax_error_report(err.to_string()));
  }
  Err(syntax_error_report(
    "Provide either `source` (YAML/JSON string) or `document` (IR JSON object).".into(),
  ))
}

/// Builds a structured `ValidationReport` wrapping a parse/syntax error.
#[must_use]
pub fn syntax_error_report(message: String) -> ValidationReport {
  ValidationReport::from_parts(
    vec![Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      None,
      message,
      "Check YAML/JSON syntax and confirm all field names match `specdraw schema`.",
    )],
    ValidationMetrics::default(),
  )
}

pub fn parse_kind(raw: &str) -> Result<DiagramKind, String> {
  match raw.to_ascii_lowercase().as_str() {
    "arch" => Ok(DiagramKind::Arch),
    "mindmap" => Ok(DiagramKind::Mindmap),
    "sequence" => Ok(DiagramKind::Sequence),
    "flowchart" => Ok(DiagramKind::Flowchart),
    "class" => Ok(DiagramKind::Class),
    "er" => Ok(DiagramKind::Er),
    "state" => Ok(DiagramKind::State),
    other => Err(format!(
      "Unknown diagram kind '{other}'; expected one of: arch, mindmap, sequence, flowchart, class, er, state"
    )),
  }
}

fn ok_resp(id: Value, result: Value) -> JsonRpcResponse {
  JsonRpcResponse {
    jsonrpc: "2.0",
    id,
    result: Some(result),
    error: None,
  }
}

fn err_resp(id: Value, code: i32, message: String) -> JsonRpcResponse {
  JsonRpcResponse {
    jsonrpc: "2.0",
    id,
    result: None,
    error: Some(JsonRpcError { code, message }),
  }
}

fn tool_text(id: Value, text: String, is_error: bool) -> JsonRpcResponse {
  ok_resp(
    id,
    json!({
      "content": [{ "type": "text", "text": text }],
      "isError": is_error
    }),
  )
}

fn tool_error(id: Value, msg: String) -> JsonRpcResponse {
  tool_text(id, msg, true)
}

#[cfg(test)]
mod tests {
  use std::io::Cursor;

  use super::*;

  #[test]
  fn mcp_stdio_handles_initialize_list_schema_validate_and_render() {
    let requests = [
      json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}),
      json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
      json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
      json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"specdraw_schema","arguments":{"kind":"flowchart"}}}),
      json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"specdraw_init","arguments":{"kind":"mindmap","format":"json","slug":"demo"}}}),
      json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"specdraw_validate","arguments":{"source":"version: \"0.1\"\nmeta:\n  title: \"Bad\"\n  bogus: 1\ndiagram:\n  kind: \"flowchart\"\n  nodes: [{id: \"a\", label: \"A\"}]\n"}}}),
      json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"specdraw_render","arguments":{"source": include_str!("../../../fixtures/arch-engine.specdraw.yaml"), "formats": ["svg"], "themes": "light"}}}),
      json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"specdraw_import","arguments":{"from":"mermaid","source": include_str!("../../../fixtures/mermaid/oauth-sequence.mmd")}}}),
      json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"specdraw_import","arguments":{"from":"mermaid","source": include_str!("../../../fixtures/mermaid/payment-class.mmd")}}}),
      json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"specdraw_import","arguments":{"from":"mermaid","source": include_str!("../../../fixtures/mermaid/saas-billing-er.mmd")}}}),
      json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"specdraw_import","arguments":{"from":"mermaid","source": include_str!("../../../fixtures/mermaid/order-state.mmd")}}}),
      json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"specdraw_import","arguments":{"from":"mermaid","source": include_str!("../../../fixtures/mermaid/specdraw-mindmap.mmd")}}}),
      json!({"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"specdraw_import","arguments":{"from":"mermaid","source": include_str!("../../../fixtures/mermaid/styled-deploy-flow.mmd")}}}),
    ];

    let mut input = String::new();
    for r in &requests {
      input.push_str(&serde_json::to_string(r).expect("encode req"));
      input.push('\n');
    }

    let mut output = Vec::new();
    serve_stdio(Cursor::new(input.as_bytes()), &mut output).expect("serve_stdio ok");

    let text = String::from_utf8(output).expect("utf8");
    let lines: Vec<Value> = text
      .lines()
      .map(|l| serde_json::from_str(l).expect("valid JSON-RPC response"))
      .collect();
    // 12 requests with IDs (notification produces no response).
    assert_eq!(lines.len(), 12);

    assert_eq!(lines[0]["result"]["serverInfo"]["name"], "specdraw");
    let tools = lines[1]["result"]["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), 5);

    // Schema response contains properties.
    let schema_text = lines[2]["result"]["content"][0]["text"]
      .as_str()
      .expect("schema text");
    assert!(schema_text.contains("FlowDirection"));

    // Init response parses as valid JSON Document.
    let init_text = lines[3]["result"]["content"][0]["text"]
      .as_str()
      .expect("init text");
    let init_doc = Document::from_json(init_text).expect("valid init JSON");
    assert_eq!(init_doc.meta.slug, "demo");

    // Broken validate returns structured IR_SYNTAX_ERROR with isError=true.
    assert_eq!(lines[4]["result"]["isError"], true);
    let bad_report: ValidationReport = serde_json::from_str(
      lines[4]["result"]["content"][0]["text"]
        .as_str()
        .expect("bad report"),
    )
    .expect("parse ValidationReport");
    assert!(!bad_report.ok);
    assert_eq!(
      bad_report.diagnostics[0].code,
      DiagnosticCode::IrSyntaxError
    );

    // Render returns inline SVG with ok=true and 0 errors.
    assert_eq!(lines[5]["result"]["isError"], false);
    let render_payload: Value = serde_json::from_str(
      lines[5]["result"]["content"][0]["text"]
        .as_str()
        .expect("render payload"),
    )
    .expect("parse render payload");
    assert_eq!(render_payload["ok"], true);
    assert!(
      render_payload["outputs"][0]["svg"]
        .as_str()
        .expect("inline svg")
        .starts_with("<svg ")
    );

    // Import converts Mermaid sequenceDiagram, mindmap, classDiagram, erDiagram, stateDiagram-v2, and styled flowchart into zero-lint YAML.
    for (idx, expected_kind) in [
      (6usize, "sequence"),
      (7usize, "class"),
      (8usize, "er"),
      (9usize, "state"),
      (10usize, "mindmap"),
      (11usize, "flowchart"),
    ] {
      assert_eq!(
        lines[idx]["result"]["isError"], false,
        "MCP import failed for {expected_kind}"
      );
      let import_payload: Value = serde_json::from_str(
        lines[idx]["result"]["content"][0]["text"]
          .as_str()
          .expect("import payload"),
      )
      .expect("parse import payload");
      assert_eq!(import_payload["ok"], true);
      assert_eq!(import_payload["source_kind"], expected_kind);
      let imported_yaml = import_payload["output"].as_str().expect("imported yaml");
      assert!(Document::from_yaml(imported_yaml).is_ok());
    }
  }
}
