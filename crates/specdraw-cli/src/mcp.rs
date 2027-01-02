//! Minimal zero-dependency stdio JSON-RPC 2.0 MCP Server (`specdraw mcp`).
//!
//! Exposes 9 tools reusing a single long-lived [`Engine`]:
//! - `specdraw_schema`: export IR v1.0 JSON Schema (full document or specific diagram kind)
//! - `specdraw_init`: generate a valid 0-lint starter `.specdraw.yaml` / `.specdraw.json`
//! - `specdraw_import`: convert external syntax (e.g., Mermaid, Terraform, GHA) into canonical IR + auto-lint
//! - `specdraw_convert`: upgrade canonical IR diagrams (e.g., `flowchart` -> `arch`) + auto-lint
//! - `specdraw_format`: canonicalize YAML/JSON IR formatting and optionally prune orphan overrides
//! - `specdraw_diff`: compute semantic topology diff and optional three-tone highlighted SVG
//! - `specdraw_check_rules`: evaluate declarative `specdraw.toml` architecture topology rules
//! - `specdraw_validate`: parse, layout, A* route, and run all 8 deterministic geometric lint gates
//! - `specdraw_render`: render SVG / PNG / PDF / PPTX (including progressive multi-slide decks & Base64 PNG preview)

use std::fs;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specdraw_core::convert_flowchart_to_arch;
use specdraw_core::diagnostics::ValidationReport;
use specdraw_core::diff::{augment_any_source_diff, diff_documents, render_diff_svg};
use specdraw_core::import::{
  ImportOptions, ImportTargetKind, SourceFormat, detect_source_format, import_any_source,
};
use specdraw_core::ir::{
  DiagramKind, Document, ThemePreset, diagram_kind_schema, document_json_schema, fix_document,
  syntax_error_report as core_syntax_error_report, syntax_error_report_from_message,
};
use specdraw_core::progressive::{ProgressiveMode, ProgressiveOptions, ProgressiveStageSpec};
use specdraw_core::render::{Engine, RenderTarget};
use specdraw_core::rules::{RulesConfig, check_rules};

use crate::templates::starter_content;
use crate::{detect_is_json, resolve_theme_variants, validate_export_scale};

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

/// Runs the stdio JSON-RPC loop over arbitrary `reader` and `writer` streams using bundled fonts.
#[cfg(test)]
pub fn serve_stdio<R: BufRead, W: Write>(reader: R, writer: W) -> Result<(), String> {
  serve_stdio_with_engine(reader, writer, Engine::bundled())
}

/// Runs the stdio JSON-RPC loop reusing a caller-supplied [`Engine`] (e.g. with `--font-dir`).
pub fn serve_stdio_with_engine<R: BufRead, W: Write>(
  mut reader: R,
  mut writer: W,
  mut engine: Engine,
) -> Result<(), String> {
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
      "description": "Export the canonical IR v1.0 JSON Schema (full Document or specific diagram kind: arch, mindmap, sequence, flowchart, class, er, state, c4, gantt).",
      "inputSchema": {
        "type": "object",
        "properties": {
          "kind": {
            "type": "string",
            "enum": ["arch", "mindmap", "sequence", "flowchart", "class", "er", "state", "c4", "gantt"],
            "description": "Optional diagram kind to scope schema; omit for full Document schema."
          }
        },
        "additionalProperties": false
      }
    },
    {
      "name": "specdraw_init",
      "description": "Generate a clean, zero-lint starter IR template for arch, mindmap, sequence, flowchart, class, er, state, c4, or gantt.",
      "inputSchema": {
        "type": "object",
        "properties": {
          "kind": {
            "type": "string",
            "enum": ["arch", "mindmap", "sequence", "flowchart", "class", "er", "state", "c4", "gantt"]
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
      "description": "Validate a .specdraw.yaml/.specdraw.json/.specdraw file (`path`), raw text (`source`), or JSON Document (`document`) through IR checks, AI semantic quality lint, layout, 8px A* orthogonal routing, and all geometric quality gates. Supports compact topology `summary` and safe deterministic `fix`.",
      "inputSchema": {
        "type": "object",
        "properties": {
          "path": {
            "type": "string",
            "description": "Local path to a .specdraw.yaml, .specdraw.json, or .specdraw file (saves context tokens)."
          },
          "source": {
            "type": "string",
            "description": "Raw .specdraw.yaml or .specdraw.json document text."
          },
          "document": {
            "type": "object",
            "description": "Structured IR v1.0 Document JSON object (alternative to `path`/`source`)."
          },
          "strict": {
            "type": "boolean",
            "default": false,
            "description": "When true, treat warnings (such as ASPECT_RATIO_OUT_OF_RANGE, DISCONNECTED_NODE, PLACEHOLDER_TEXT, or ORPHAN_OVERRIDE) as errors."
          },
          "include_summary": {
            "type": "boolean",
            "default": true,
            "description": "Include compact topology `summary` (kind, groups, node_ids, disconnected_node_ids, main_path) in the report."
          },
          "fix": {
            "type": "boolean",
            "default": false,
            "description": "When true, apply safe deterministic auto-fixes (prune orphan overrides, deduplicate identical parallel edges, balance aspect ratio) and return `applied_fixes` + `fixed_output`."
          }
        },
        "additionalProperties": false
      }
    },
    {
      "name": "specdraw_render",
      "description": "Render an IR v1.0 diagram from `path`, `source`, or `document` to SVG, PNG, PDF, and/or native editable DrawingML PPTX across themes, returning validation metrics, file paths, optional inline SVG, and optional Base64 PNG `image` content blocks for multimodal visual self-checking.",
      "inputSchema": {
        "type": "object",
        "properties": {
          "path": {
            "type": "string",
            "description": "Local path to a .specdraw.yaml or .specdraw.json file (saves context tokens)."
          },
          "source": {
            "type": "string",
            "description": "Raw .specdraw.yaml or .specdraw.json document text."
          },
          "document": {
            "type": "object",
            "description": "Structured IR v1.0 Document JSON object (alternative to `path`/`source`)."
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
            "items": { "type": "string", "enum": ["svg", "png", "pdf", "pptx"] },
            "default": ["svg"]
          },
          "themes": {
            "type": "string",
            "enum": ["doc", "light", "dark", "both", "blueprint", "academic", "sketch", "all"],
            "default": "doc"
          },
          "scale": {
            "type": "number",
            "minimum": 0.25,
            "maximum": 8.0,
            "default": 2.0
          },
          "include_svg": {
            "type": "boolean",
            "description": "Include raw SVG text in tool response (defaults to true when out_dir is omitted and include_png_preview is false)."
          },
          "include_png_preview": {
            "type": "boolean",
            "default": false,
            "description": "When true, also emit standard MCP `image` (`image/png`, Base64) content block(s) for multimodal visual inspection."
          },
          "progressive": {
            "type": "boolean",
            "default": false,
            "description": "When true, emit progressive walkthrough frames (Slide 1 overview + Slides 2..N spotlighting active steps/layers/hot-path) as multi-slide editable PPTX and/or stepped pure SVGs."
          },
          "progressive_mode": {
            "type": "string",
            "enum": ["auto", "spotlight", "cumulative"],
            "default": "auto",
            "description": "Highlighting strategy when `progressive` is true."
          },
          "include_overview": {
            "type": "boolean",
            "default": true,
            "description": "When `progressive` is true, include Slide 1 as an un-dimmed full diagram overview."
          },
          "stages": {
            "type": "array",
            "description": "Optional explicit stage definitions (`title`, optional `subtitle`, `nodes`, `edges`, `groups`, `cumulative`) overriding auto stage derivation.",
            "items": {
              "type": "object",
              "properties": {
                "title": { "type": "string" },
                "subtitle": { "type": "string" },
                "nodes": { "type": "array", "items": { "type": "string" } },
                "edges": { "type": "array", "items": { "type": "string" } },
                "groups": { "type": "array", "items": { "type": "string" } },
                "cumulative": { "type": "boolean" }
              },
              "required": ["title"],
              "additionalProperties": false
            }
          }
        },
        "additionalProperties": false
      }
    },
    {
      "name": "specdraw_import",
      "description": "Convert Mermaid, SQL DDL, Cargo.toml / `cargo metadata` JSON, OpenAPI 3.x YAML/JSON, Docker Compose YAML, Prisma Schema, Kubernetes YAML/JSON, Protobuf `.proto`, GraphQL SDL, Terraform/OpenTofu `.tf`/`.tf.json`, or GitHub Actions workflow YAML from `path` or `source` (`from: \"auto\"` auto-detects format) into canonical IR v1.0 YAML/JSON and immediately run all deterministic geometric & semantic lint gates.",
      "inputSchema": {
        "type": "object",
        "properties": {
          "from": {
            "type": "string",
            "enum": ["auto", "mermaid", "sql", "cargo", "openapi", "compose", "prisma", "k8s", "proto", "graphql", "terraform", "gha"],
            "default": "auto",
            "description": "Source syntax (`auto` detects Mermaid, SQL DDL, Cargo, OpenAPI, Docker Compose, Prisma Schema, Kubernetes manifests, Protobuf `.proto`, GraphQL SDL, Terraform/OpenTofu `.tf`/`.tf.json`, or GitHub Actions workflows from content & optional `path`)."
          },
          "path": {
            "type": "string",
            "description": "Local path to an importable file (.mmd, .sql, Cargo.toml, cargo metadata JSON, OpenAPI YAML/JSON, docker-compose.yml / compose.yaml, schema.prisma, Kubernetes manifest YAML/JSON, .proto, .graphql/.gql, .tf/.tofu/.tf.json, or .github/workflows/*.yml; alternative to `source`)."
          },
          "source": {
            "type": "string",
            "description": "Raw source text (Mermaid, SQL DDL, Cargo.toml / `cargo metadata` JSON, OpenAPI 3.x YAML/JSON, Docker Compose YAML, Prisma Schema, Kubernetes YAML/JSON, Protobuf `.proto`, GraphQL SDL, Terraform/OpenTofu HCL2/JSON, or GitHub Actions workflow YAML)."
          },
          "format": {
            "type": "string",
            "enum": ["yaml", "json"],
            "default": "yaml"
          },
          "title": { "type": "string" },
          "slug": { "type": "string" },
          "theme": {
            "type": "string",
            "enum": ["light", "dark", "editorial-light", "editorial-dark", "blueprint", "academic", "sketch"],
            "default": "editorial-light",
            "description": "Target theme preset applied to the imported IR document."
          },
          "enhance": {
            "type": "boolean",
            "default": false,
            "description": "Opt-in SpecDraw visual polish: assign semantic tones by node shape/role and animate primary paths without altering topology or explicit colors."
          },
          "target_kind": {
            "type": "string",
            "enum": ["auto", "arch", "c4", "sequence", "er", "class"],
            "default": "auto",
            "description": "Optional target IR projection (e.g. `arch` for Mermaid flowchart/Cargo/OpenAPI/Compose/K8s/Terraform, `c4` for Cargo/Compose/K8s/Terraform, `class`/`er`/`sequence` for Protobuf/GraphQL, `sequence` for OpenAPI, `er` for SQL/Prisma)."
          }
        },
        "additionalProperties": false
      }
    },
    {
      "name": "specdraw_convert",
      "description": "Transform a canonical IR v1.0 diagram (e.g. upgrade `flowchart` to a 12-column layered `arch` diagram) and immediately validate through all 8 geometric lint gates.",
      "inputSchema": {
        "type": "object",
        "properties": {
          "path": {
            "type": "string",
            "description": "Local path to a .specdraw.yaml or .specdraw.json file."
          },
          "source": {
            "type": "string",
            "description": "Raw .specdraw.yaml or .specdraw.json document text."
          },
          "document": {
            "type": "object",
            "description": "Structured IR v1.0 Document JSON object."
          },
          "to": {
            "type": "string",
            "enum": ["arch"],
            "default": "arch",
            "description": "Target diagram kind (currently `arch`)."
          },
          "format": {
            "type": "string",
            "enum": ["yaml", "json"],
            "default": "yaml"
          },
          "out_path": {
            "type": "string",
            "description": "Optional local path where the converted IR file will be written."
          }
        },
        "additionalProperties": false
      }
    },
    {
      "name": "specdraw_format",
      "description": "Canonicalize a .specdraw.yaml/.specdraw.json document (convert YAML <-> JSON and optionally prune stale `overrides` entries via `prune_overrides`).",
      "inputSchema": {
        "type": "object",
        "properties": {
          "path": {
            "type": "string",
            "description": "Local path to a .specdraw.yaml or .specdraw.json file."
          },
          "source": {
            "type": "string",
            "description": "Raw .specdraw.yaml or .specdraw.json document text."
          },
          "document": {
            "type": "object",
            "description": "Structured IR v1.0 Document JSON object."
          },
          "format": {
            "type": "string",
            "enum": ["yaml", "json"],
            "description": "Output serialization format (defaults to detected input format or yaml)."
          },
          "prune_overrides": {
            "type": "boolean",
            "default": false,
            "description": "When true, remove orphan entries from `overrides.nodes` and `overrides.edges`."
          },
          "in_place": {
            "type": "boolean",
            "default": false,
            "description": "When true, overwrite `path` in place."
          },
          "out_path": {
            "type": "string",
            "description": "Optional destination path to write the formatted document."
          }
        },
        "additionalProperties": false
      }
    },
    {
      "name": "specdraw_diff",
      "description": "Compute a deterministic semantic topology diff between two SpecDraw IR documents (or two external sources when `from` is set), flagging breaking changes and optionally writing a three-tone highlighted diff SVG.",
      "inputSchema": {
        "type": "object",
        "properties": {
          "old_path": {
            "type": "string",
            "description": "Local path to the baseline (before) IR or external source file."
          },
          "old_source": {
            "type": "string",
            "description": "Raw baseline (before) IR or external source text."
          },
          "new_path": {
            "type": "string",
            "description": "Local path to the target (after) IR or external source file."
          },
          "new_source": {
            "type": "string",
            "description": "Raw target (after) IR or external source text."
          },
          "from": {
            "type": "string",
            "enum": ["auto", "mermaid", "sql", "cargo", "openapi", "compose", "prisma", "k8s", "proto", "graphql", "terraform", "gha"],
            "description": "Optional external source format; when omitted, inputs are parsed directly as SpecDraw IR."
          },
          "target_kind": {
            "type": "string",
            "enum": ["auto", "arch", "c4", "sequence", "er", "class"],
            "default": "auto",
            "description": "Optional projection target when `from` is set."
          },
          "render_svg_path": {
            "type": "string",
            "description": "Optional local output path where a pure-SVG three-tone highlighted diff diagram will be written."
          },
          "theme": {
            "type": "string",
            "enum": ["editorial-light", "editorial-dark", "light", "dark", "blueprint", "academic", "sketch"],
            "description": "Optional theme override when rendering `render_svg_path`."
          }
        },
        "additionalProperties": false
      }
    },
    {
      "name": "specdraw_check_rules",
      "description": "Evaluate declarative architecture topology rules (`forbid_edge`, `allow_only_edges`, `forbid_cycles`, `require_group`, `max_fan_out`, `max_fan_in`) from `specdraw.toml` or inline `rules_toml` against a `.specdraw` IR document or any of the 11 external code/schema/infra import sources.",
      "inputSchema": {
        "type": "object",
        "properties": {
          "path": {
            "type": "string",
            "description": "Local path to a `.specdraw.yaml`/`.specdraw.json` file or external source (`.tf`, `.github/workflows/*.yml`, `Cargo.toml`, `.sql`, `schema.prisma`, K8s, Compose, OpenAPI, `.proto`, `.graphql`, `.mmd`)."
          },
          "source": {
            "type": "string",
            "description": "Raw IR or external source text (alternative to `path` / `document`)."
          },
          "document": {
            "type": "object",
            "description": "Structured IR v1.0 Document JSON object."
          },
          "from": {
            "type": "string",
            "enum": ["auto", "mermaid", "sql", "cargo", "openapi", "compose", "prisma", "k8s", "proto", "graphql", "terraform", "gha"],
            "description": "Optional external source syntax (omit to auto-detect IR vs external source)."
          },
          "target_kind": {
            "type": "string",
            "enum": ["auto", "arch", "c4", "sequence", "er", "class"],
            "default": "auto"
          },
          "rules_path": {
            "type": "string",
            "description": "Optional path to `specdraw.toml` or a standalone TOML rules file (otherwise discovered upward from `path`)."
          },
          "rules_toml": {
            "type": "string",
            "description": "Optional inline TOML string defining `[rules]` / `[[rules.*]]` blocks."
          },
          "strict": {
            "type": "boolean",
            "default": false,
            "description": "When true, treat warning-severity rule violations as failures."
          }
        },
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
      let strict = args.get("strict").and_then(Value::as_bool).unwrap_or(false);
      let include_summary = args
        .get("include_summary")
        .and_then(Value::as_bool)
        .unwrap_or(true);
      let auto_fix = args.get("fix").and_then(Value::as_bool).unwrap_or(false);
      if auto_fix {
        match extract_document(&args) {
          Ok(doc) => {
            let mut fix_res = fix_document(engine, &doc);
            if !include_summary {
              fix_res.report.summary = None;
            }
            let fixed_output = if fix_res.changed {
              fix_res.document.to_yaml().ok()
            } else {
              None
            };
            let is_err = !fix_res.report.ok || (strict && fix_res.report.warning_count > 0);
            let payload = json!({
              "ok": !is_err,
              "changed": fix_res.changed,
              "applied_fixes": fix_res.applied_fixes,
              "fixed_output": fixed_output,
              "report": fix_res.report,
            });
            match serde_json::to_string_pretty(&payload) {
              Ok(text) => tool_text(id, text, is_err),
              Err(e) => tool_error(id, e.to_string()),
            }
          }
          Err(syntax_report) => {
            let is_err = true;
            match serde_json::to_string_pretty(&*syntax_report) {
              Ok(text) => tool_text(id, text, is_err),
              Err(e) => tool_error(id, e.to_string()),
            }
          }
        }
      } else {
        let mut report = match extract_document(&args) {
          Ok(doc) => engine.validate(&doc),
          Err(syntax_report) => *syntax_report,
        };
        if !include_summary {
          report.summary = None;
        }
        let is_err = !report.ok || (strict && report.warning_count > 0);
        match serde_json::to_string_pretty(&report) {
          Ok(text) => tool_text(id, text, is_err),
          Err(e) => tool_error(id, e.to_string()),
        }
      }
    }
    "specdraw_render" => handle_render_tool(engine, id, &args),
    "specdraw_import" => handle_import_tool(engine, id, &args),
    "specdraw_convert" => handle_convert_tool(engine, id, &args),
    "specdraw_format" => handle_format_tool(id, &args),
    "specdraw_diff" => handle_diff_tool(engine, id, &args),
    "specdraw_check_rules" => handle_check_rules_tool(id, &args),
    _ => err_resp(id, -32602, format!("Unknown tool: {name}")),
  }
}

fn handle_check_rules_tool(id: Value, args: &Value) -> JsonRpcResponse {
  let strict = args.get("strict").and_then(Value::as_bool).unwrap_or(false);
  let from_fmt: Option<Option<SourceFormat>> = match args.get("from").and_then(Value::as_str) {
    None => None,
    Some(raw) => match SourceFormat::parse_selector(raw) {
      Some(fmt) => Some(fmt),
      None => {
        return tool_error(
          id,
          format!(
            "Unsupported `from` format '{raw}'; expected auto, mermaid, sql, cargo, openapi, compose, prisma, k8s, proto, graphql, terraform, or gha."
          ),
        );
      }
    },
  };
  let target_kind = match args.get("target_kind").and_then(Value::as_str) {
    None => ImportTargetKind::Auto,
    Some(raw) => match ImportTargetKind::parse(raw) {
      Some(tk) => tk,
      None => {
        return tool_error(
          id,
          format!(
            "Unsupported `target_kind` '{raw}'; expected auto, arch, c4, sequence, er, or class."
          ),
        );
      }
    },
  };

  let (rules_cfg, rules_source) =
    if let Some(inline) = args.get("rules_toml").and_then(Value::as_str) {
      match RulesConfig::parse_toml(inline, "<inline>") {
        Ok(cfg) => (cfg, "<inline>".to_owned()),
        Err(e) => return tool_error(id, format!("Invalid `rules_toml`: {e}")),
      }
    } else if let Some(rp) = args.get("rules_path").and_then(Value::as_str) {
      match RulesConfig::from_file(std::path::Path::new(rp)) {
        Ok(loaded) => (loaded.rules, loaded.path.display().to_string()),
        Err(e) => return tool_error(id, format!("Failed loading `rules_path`: {e}")),
      }
    } else {
      let start = args
        .get("path")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
      match RulesConfig::discover(&start) {
        Ok(Some(loaded)) => (loaded.rules, loaded.path.display().to_string()),
        Ok(None) => {
          return tool_error(
            id,
            "No `specdraw.toml` found; provide `rules_toml` or `rules_path`.".into(),
          );
        }
        Err(e) => return tool_error(id, e.to_string()),
      }
    };

  let (doc, source_label) = if let Some(doc_val) = args.get("document") {
    match serde_json::from_value::<Document>(doc_val.clone()) {
      Ok(d) => (d, "specdraw".to_owned()),
      Err(e) => return tool_error(id, format!("Invalid `document`: {e}")),
    }
  } else {
    let (raw, path_hint) = if let Some(p) = args.get("path").and_then(Value::as_str) {
      match fs::read_to_string(p) {
        Ok(s) => (s, Some(p.to_owned())),
        Err(e) => return tool_error(id, format!("Failed reading '{p}': {e}")),
      }
    } else if let Some(s) = args.get("source").and_then(Value::as_str) {
      (s.to_owned(), None)
    } else {
      return tool_error(id, "Provide one of `path`, `source`, or `document`.".into());
    };

    if let Some(from) = from_fmt {
      let opts = ImportOptions {
        source_name: path_hint,
        target_kind,
        ..ImportOptions::default()
      };
      match import_any_source(&raw, from, &opts) {
        Ok(imp) => (imp.document, imp.source_format.as_str().to_owned()),
        Err(e) => return tool_error(id, e.to_string()),
      }
    } else if let Ok(d) = Document::parse(&raw) {
      (d, "specdraw".to_owned())
    } else if detect_source_format(&raw, path_hint.as_deref()).is_ok() {
      let opts = ImportOptions {
        source_name: path_hint,
        target_kind,
        ..ImportOptions::default()
      };
      match import_any_source(&raw, None, &opts) {
        Ok(imp) => (imp.document, imp.source_format.as_str().to_owned()),
        Err(e) => return tool_error(id, e.to_string()),
      }
    } else {
      return tool_error(
        id,
        "Failed parsing input as SpecDraw IR or external source.".into(),
      );
    }
  };

  let report = check_rules(&doc, &rules_cfg);
  let passed = report.passed(strict);
  let payload = json!({
    "ok": passed,
    "strict": strict,
    "source": source_label,
    "rules_source": rules_source,
    "text": report.format_text(),
    "report": report,
  });
  match serde_json::to_string_pretty(&payload) {
    Ok(text) => tool_text(id, text, !passed),
    Err(e) => tool_error(id, e.to_string()),
  }
}

fn handle_diff_tool(engine: &mut Engine, id: Value, args: &Value) -> JsonRpcResponse {
  let from_fmt: Option<Option<SourceFormat>> = match args.get("from").and_then(Value::as_str) {
    None => None,
    Some(raw) => match SourceFormat::parse_selector(raw) {
      Some(fmt) => Some(fmt),
      None => {
        return tool_error(
          id,
          format!(
            "Unsupported `from` format '{raw}'; expected auto, mermaid, sql, cargo, openapi, compose, prisma, k8s, proto, graphql, terraform, or gha"
          ),
        );
      }
    },
  };
  let target_kind = match args.get("target_kind").and_then(Value::as_str) {
    None => ImportTargetKind::Auto,
    Some(raw) => match ImportTargetKind::parse(raw) {
      Some(tk) => tk,
      None => {
        return tool_error(
          id,
          format!(
            "Unsupported `target_kind` '{raw}'; expected auto, arch, c4, sequence, er, or class"
          ),
        );
      }
    },
  };
  let theme_override = match args.get("theme").and_then(Value::as_str) {
    None => None,
    Some(raw) => match ThemePreset::parse(raw) {
      Some(preset) => Some(preset),
      None => {
        return tool_error(
          id,
          format!(
            "Unsupported `theme` '{raw}'; expected editorial-light, editorial-dark, blueprint, academic, or sketch"
          ),
        );
      }
    },
  };

  let load_side =
    |path_key: &str, src_key: &str| -> Result<(Document, Option<(SourceFormat, String)>), String> {
      let (raw, src_name) = if let Some(p) = args.get(path_key).and_then(Value::as_str) {
        let text = fs::read_to_string(p).map_err(|e| format!("failed reading '{p}': {e}"))?;
        (text, Some(p.to_owned()))
      } else if let Some(s) = args.get(src_key).and_then(Value::as_str) {
        (s.to_owned(), None)
      } else {
        return Err(format!("Provide `{path_key}` or `{src_key}`"));
      };
      if let Some(from) = from_fmt {
        let opts = ImportOptions {
          source_name: src_name,
          target_kind,
          ..ImportOptions::default()
        };
        let imported = import_any_source(&raw, from, &opts).map_err(|e| e.to_string())?;
        Ok((imported.document, Some((imported.source_format, raw))))
      } else {
        let doc = Document::parse(&raw).map_err(|e| e.to_string())?;
        Ok((doc, None))
      }
    };

  let (old_doc, old_ext) = match load_side("old_path", "old_source") {
    Ok(d) => d,
    Err(msg) => return tool_error(id, msg),
  };
  let (new_doc, new_ext) = match load_side("new_path", "new_source") {
    Ok(d) => d,
    Err(msg) => return tool_error(id, msg),
  };

  let mut diff = diff_documents(&old_doc, &new_doc);
  if let (Some((old_fmt, old_raw)), Some((new_fmt, new_raw))) = (old_ext, new_ext)
    && old_fmt == new_fmt
  {
    augment_any_source_diff(new_fmt, &old_raw, &new_raw, &mut diff);
  }
  let mut payload = match serde_json::to_value(&diff) {
    Ok(v) => v,
    Err(e) => return tool_error(id, e.to_string()),
  };
  if let Some(obj) = payload.as_object_mut() {
    obj.insert("text".to_owned(), json!(diff.format_text()));
  }

  if let Some(svg_out_raw) = args.get("render_svg_path").and_then(Value::as_str) {
    let rendered = match render_diff_svg(engine, &new_doc, &diff, theme_override) {
      Ok(r) => r,
      Err(e) => return tool_error(id, format!("failed rendering diff SVG: {e}")),
    };
    let svg_path = std::path::Path::new(svg_out_raw);
    if let Some(parent) = svg_path.parent()
      && !parent.as_os_str().is_empty()
      && let Err(e) = fs::create_dir_all(parent)
    {
      return tool_error(id, format!("failed creating diff SVG directory: {e}"));
    }
    if let Err(e) = fs::write(svg_path, rendered.svg.as_bytes()) {
      return tool_error(
        id,
        format!("failed writing diff SVG '{}': {e}", svg_path.display()),
      );
    }
    if let Some(obj) = payload.as_object_mut() {
      obj.insert(
        "rendered_svg".to_owned(),
        json!({
          "path": svg_path.display().to_string(),
          "width": rendered.width,
          "height": rendered.height,
        }),
      );
    }
  }

  match serde_json::to_string_pretty(&payload) {
    Ok(text) => tool_text(id, text, false),
    Err(e) => tool_error(id, e.to_string()),
  }
}

fn handle_import_tool(engine: &mut Engine, id: Value, args: &Value) -> JsonRpcResponse {
  let from_raw = args.get("from").and_then(Value::as_str).unwrap_or("auto");
  let Some(from) = SourceFormat::parse_selector(from_raw) else {
    return tool_error(
      id,
      format!(
        "Unsupported import source '{from_raw}'; expected 'auto', 'mermaid', 'sql', 'cargo', 'openapi', 'compose', 'prisma', 'k8s', 'proto', 'graphql', 'terraform', or 'gha'."
      ),
    );
  };
  let source = match extract_raw_source(args) {
    Ok(s) => s,
    Err(msg) => return tool_error(id, msg),
  };
  let as_json = match parse_optional_format_arg(args) {
    Ok(Some(v)) => v,
    Ok(None) => false,
    Err(msg) => return tool_error(id, msg),
  };
  let theme = match args.get("theme").and_then(Value::as_str) {
    None => ThemePreset::EditorialLight,
    Some(raw_theme) => match ThemePreset::parse(raw_theme) {
      Some(preset) => preset,
      None => {
        return tool_error(
          id,
          format!(
            "Invalid theme '{raw_theme}'; expected light, dark, blueprint, academic, or sketch."
          ),
        );
      }
    },
  };
  let target_raw = args
    .get("target_kind")
    .and_then(Value::as_str)
    .unwrap_or("auto");
  let Some(target_kind) = ImportTargetKind::parse(target_raw) else {
    return tool_error(
      id,
      format!(
        "Unsupported target_kind '{target_raw}'; expected 'auto', 'arch', 'c4', 'sequence', 'er', or 'class'."
      ),
    );
  };
  let opts = ImportOptions {
    source_name: args
      .get("path")
      .and_then(Value::as_str)
      .map(ToOwned::to_owned),
    title: args
      .get("title")
      .and_then(Value::as_str)
      .map(ToOwned::to_owned),
    slug: args
      .get("slug")
      .and_then(Value::as_str)
      .map(ToOwned::to_owned),
    theme,
    enhance: args
      .get("enhance")
      .and_then(Value::as_bool)
      .unwrap_or(false),
    target_kind,
    ..ImportOptions::default()
  };
  let imported = match import_any_source(&source, from, &opts) {
    Ok(r) => r,
    Err(err) => return tool_error(id, err.to_string()),
  };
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
    "source_format": imported.source_format,
    "source_kind": imported.source_kind,
    "format": if as_json { "json" } else { "yaml" },
    "theme": imported.document.theme.preset.as_str(),
    "output": serialized,
    "warnings": imported.warnings,
    "report": report,
  });
  match serde_json::to_string_pretty(&payload) {
    Ok(text) => tool_text(id, text, !report.ok),
    Err(e) => tool_error(id, e.to_string()),
  }
}

fn handle_convert_tool(engine: &mut Engine, id: Value, args: &Value) -> JsonRpcResponse {
  let doc = match extract_document(args) {
    Ok(d) => d,
    Err(report) => {
      let text = serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".into());
      return tool_text(id, text, true);
    }
  };
  let to = args.get("to").and_then(Value::as_str).unwrap_or("arch");
  if !to.eq_ignore_ascii_case("arch") {
    return tool_error(
      id,
      format!("Unsupported conversion target '{to}'; currently supported: 'arch'."),
    );
  }
  let as_json = match parse_optional_format_arg(args) {
    Ok(Some(v)) => v,
    Ok(None) => false,
    Err(msg) => return tool_error(id, msg),
  };

  let from_kind = doc.kind();
  let converted = match convert_flowchart_to_arch(&doc) {
    Ok(d) => d,
    Err(err) => return tool_error(id, err),
  };
  let report = engine.validate(&converted);
  let serialized = match if as_json {
    converted.to_json_pretty()
  } else {
    converted.to_yaml()
  } {
    Ok(s) => s,
    Err(e) => return tool_error(id, e.to_string()),
  };

  let out_path = args
    .get("out_path")
    .and_then(Value::as_str)
    .map(PathBuf::from);
  if let Some(path) = &out_path {
    if let Some(parent) = path.parent()
      && !parent.as_os_str().is_empty()
      && let Err(e) = fs::create_dir_all(parent)
    {
      return tool_error(id, format!("Failed creating output directory: {e}"));
    }
    if let Err(e) = fs::write(path, &serialized) {
      return tool_error(id, format!("Failed writing converted IR: {e}"));
    }
  }

  let payload = json!({
    "ok": report.ok,
    "from_kind": from_kind,
    "to_kind": converted.kind(),
    "format": if as_json { "json" } else { "yaml" },
    "path": out_path.as_ref().map(|p| p.display().to_string()),
    "output": serialized,
    "report": report,
  });
  match serde_json::to_string_pretty(&payload) {
    Ok(text) => tool_text(id, text, !report.ok),
    Err(e) => tool_error(id, e.to_string()),
  }
}

fn handle_format_tool(id: Value, args: &Value) -> JsonRpcResponse {
  let path_arg = args.get("path").and_then(Value::as_str);
  let in_place = args
    .get("in_place")
    .and_then(Value::as_bool)
    .unwrap_or(false);
  let out_path = args
    .get("out_path")
    .and_then(Value::as_str)
    .map(PathBuf::from);
  if in_place && path_arg.is_none() {
    return tool_error(id, "`in_place: true` requires `path`.".into());
  }
  if in_place && out_path.is_some() {
    return tool_error(
      id,
      "Cannot combine `in_place: true` with `out_path`.".into(),
    );
  }

  let format_override = match parse_optional_format_arg(args) {
    Ok(v) => v,
    Err(msg) => return tool_error(id, msg),
  };
  let prune_overrides = args
    .get("prune_overrides")
    .and_then(Value::as_bool)
    .unwrap_or(false);

  let (raw_before, mut doc, detected_json) = if let Some(path) = path_arg {
    let raw = match fs::read_to_string(path) {
      Ok(s) => s,
      Err(e) => return tool_error(id, format!("Failed reading '{path}': {e}")),
    };
    let doc = match Document::parse(&raw) {
      Ok(d) => d,
      Err(e) => {
        let rep = core_syntax_error_report(&raw, &e);
        let text = serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into());
        return tool_text(id, text, true);
      }
    };
    let is_json = detect_is_json(path, &raw);
    (Some(raw), doc, is_json)
  } else if let Some(src) = args.get("source").and_then(Value::as_str) {
    let doc = match Document::parse(src) {
      Ok(d) => d,
      Err(e) => {
        let rep = core_syntax_error_report(src, &e);
        let text = serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into());
        return tool_text(id, text, true);
      }
    };
    let is_json = src.trim_start().starts_with('{');
    (Some(src.to_owned()), doc, is_json)
  } else if let Some(doc_val) = args.get("document") {
    let doc = match serde_json::from_value::<Document>(doc_val.clone()) {
      Ok(d) => d,
      Err(e) => {
        let rep = syntax_error_report_from_message(None, e.to_string());
        let text = serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into());
        return tool_text(id, text, true);
      }
    };
    (None, doc, false)
  } else {
    return tool_error(id, "Provide one of `path`, `source`, or `document`.".into());
  };

  let pruned = if prune_overrides {
    doc.prune_orphan_overrides()
  } else {
    Vec::new()
  };

  let as_json = format_override.unwrap_or(detected_json);
  let formatted = match if as_json {
    doc.to_json_pretty().map(|mut s| {
      if !s.ends_with('\n') {
        s.push('\n');
      }
      s
    })
  } else {
    doc.to_yaml()
  } {
    Ok(s) => s,
    Err(e) => return tool_error(id, e.to_string()),
  };

  let changed = raw_before.as_deref().is_none_or(|orig| orig != formatted);
  let written_path = if in_place {
    if let Some(path) = path_arg {
      if changed && let Err(e) = fs::write(path, &formatted) {
        return tool_error(id, format!("Failed writing '{path}': {e}"));
      }
      Some(path.to_owned())
    } else {
      None
    }
  } else if let Some(path) = &out_path {
    if let Some(parent) = path.parent()
      && !parent.as_os_str().is_empty()
      && let Err(e) = fs::create_dir_all(parent)
    {
      return tool_error(id, format!("Failed creating output directory: {e}"));
    }
    if let Err(e) = fs::write(path, &formatted) {
      return tool_error(id, format!("Failed writing formatted IR: {e}"));
    }
    Some(path.display().to_string())
  } else {
    None
  };

  let payload = json!({
    "ok": true,
    "format": if as_json { "json" } else { "yaml" },
    "path": written_path,
    "changed": changed,
    "pruned_overrides": pruned,
    "output": formatted,
  });
  match serde_json::to_string_pretty(&payload) {
    Ok(text) => tool_text(id, text, false),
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

  let ir_report = doc.validate_with_icons(engine.icons());
  if !ir_report.ok {
    let text = serde_json::to_string_pretty(&ir_report).unwrap_or_else(|_| "{}".into());
    return tool_text(id, text, true);
  }

  let out_dir = args
    .get("out_dir")
    .and_then(Value::as_str)
    .map(PathBuf::from);
  let stem = args
    .get("stem")
    .and_then(Value::as_str)
    .filter(|s| !s.trim().is_empty())
    .unwrap_or(doc.meta.slug.as_str());

  let scale_raw = args.get("scale").and_then(Value::as_f64).unwrap_or(2.0) as f32;
  let scale = match validate_export_scale(scale_raw) {
    Ok(s) => s,
    Err(msg) => return tool_error(id, msg),
  };

  let include_png_preview = args
    .get("include_png_preview")
    .and_then(Value::as_bool)
    .unwrap_or(false);
  let include_svg = args
    .get("include_svg")
    .and_then(Value::as_bool)
    .unwrap_or(out_dir.is_none() && !include_png_preview);

  let formats: Vec<String> = match args.get("formats") {
    None => vec!["svg".to_owned()],
    Some(val) => {
      let Some(arr) = val.as_array() else {
        return tool_error(
          id,
          "`formats` must be an array of strings (svg, png, pdf, pptx).".into(),
        );
      };
      if arr.is_empty() {
        return tool_error(
          id,
          "`formats` must include at least one of svg, png, pdf, pptx.".into(),
        );
      }
      let mut parsed = Vec::with_capacity(arr.len());
      for item in arr {
        let Some(tok) = item.as_str() else {
          return tool_error(id, "Every entry in `formats` must be a string.".into());
        };
        let norm = tok.trim().to_ascii_lowercase();
        if !matches!(norm.as_str(), "svg" | "png" | "pdf" | "pptx") {
          return tool_error(
            id,
            format!("Unsupported format '{tok}'; expected subset of svg, png, pdf, pptx."),
          );
        }
        parsed.push(norm);
      }
      parsed
    }
  };
  let want_svg = formats.iter().any(|f| f == "svg");
  let want_png = formats.iter().any(|f| f == "png");
  let want_pdf = formats.iter().any(|f| f == "pdf");
  let want_pptx = formats.iter().any(|f| f == "pptx");

  let themes_mode = args.get("themes").and_then(Value::as_str).unwrap_or("doc");
  let variants = match resolve_theme_variants(themes_mode, doc.theme.preset) {
    Ok(v) => v,
    Err(msg) => return tool_error(id, msg),
  };

  let progressive_mode = match args.get("progressive_mode").and_then(Value::as_str) {
    None => None,
    Some(raw) => match ProgressiveMode::parse(raw) {
      Some(m) => Some(m),
      None => {
        return tool_error(
          id,
          format!(
            "Unsupported `progressive_mode` '{raw}'; expected auto, spotlight, or cumulative."
          ),
        );
      }
    },
  };
  let explicit_stages: Vec<ProgressiveStageSpec> = match args.get("stages") {
    None => Vec::new(),
    Some(val) => match serde_json::from_value::<Vec<ProgressiveStageSpec>>(val.clone()) {
      Ok(s) => s,
      Err(e) => return tool_error(id, format!("Invalid `stages` specification: {e}")),
    },
  };
  let include_overview = args
    .get("include_overview")
    .and_then(Value::as_bool)
    .unwrap_or(true);
  let progressive = args
    .get("progressive")
    .and_then(Value::as_bool)
    .unwrap_or(false)
    || progressive_mode.is_some()
    || !explicit_stages.is_empty();

  let progressive_opts = progressive.then(|| {
    ProgressiveOptions::new()
      .with_mode(progressive_mode.unwrap_or(ProgressiveMode::Auto))
      .with_include_overview(include_overview)
      .with_stages(explicit_stages)
  });

  if let Some(dir) = &out_dir
    && let Err(e) = fs::create_dir_all(dir)
  {
    return tool_error(id, format!("Failed to create out_dir: {e}"));
  }

  let mut outputs = Vec::new();
  let mut preview_images: Vec<String> = Vec::new();
  let mut all_ok = true;

  let need_browser = include_svg || (out_dir.is_some() && (want_svg || want_pptx));
  let need_usvg = include_png_preview || (out_dir.is_some() && (want_png || want_pdf));
  let target = RenderTarget::from_outputs(need_browser, need_usvg);

  if let Some(prog_opts) = progressive_opts {
    for (suffix, preset) in variants {
      let mut themed = doc.clone();
      themed.theme.preset = preset;

      let t0 = Instant::now();
      let rendered_prog = match engine.render_progressive_with_target(&themed, &prog_opts, target) {
        Ok(r) => r,
        Err(e) => return tool_error(id, e.to_string()),
      };
      let render_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
      all_ok &= rendered_prog.report.ok;

      let base_name = match suffix {
        Some(s) => format!("{stem}.{s}"),
        None => stem.to_owned(),
      };
      let mut files = Vec::new();
      let mut stage_entries = Vec::with_capacity(rendered_prog.frames.len());

      for frame in &rendered_prog.frames {
        let step_prefix = format!("{base_name}.step-{:02}", frame.stage.index);
        let mut frame_files = Vec::new();
        if let Some(dir) = &out_dir {
          if want_svg {
            let p = dir.join(format!("{step_prefix}.svg"));
            if let Err(e) = fs::write(&p, &frame.svg) {
              return tool_error(id, format!("Failed writing progressive SVG: {e}"));
            }
            let s = p.display().to_string();
            frame_files.push(s.clone());
            files.push(s);
          }
          if want_png {
            let png = match engine.export_progressive_frame_png(frame, scale) {
              Ok(b) => b,
              Err(e) => return tool_error(id, e.to_string()),
            };
            let p = dir.join(format!("{step_prefix}.png"));
            if let Err(e) = fs::write(&p, &png) {
              return tool_error(id, format!("Failed writing progressive PNG: {e}"));
            }
            if include_png_preview {
              preview_images.push(encode_base64(&png));
            }
            let s = p.display().to_string();
            frame_files.push(s.clone());
            files.push(s);
          } else if include_png_preview {
            match engine.export_progressive_frame_png(frame, scale) {
              Ok(b) => preview_images.push(encode_base64(&b)),
              Err(e) => return tool_error(id, e.to_string()),
            }
          }
          if want_pdf {
            let pdf = match engine.export_progressive_frame_pdf(frame) {
              Ok(b) => b,
              Err(e) => return tool_error(id, e.to_string()),
            };
            let p = dir.join(format!("{step_prefix}.pdf"));
            if let Err(e) = fs::write(&p, &pdf) {
              return tool_error(id, format!("Failed writing progressive PDF: {e}"));
            }
            let s = p.display().to_string();
            frame_files.push(s.clone());
            files.push(s);
          }
        } else if include_png_preview {
          match engine.export_progressive_frame_png(frame, scale) {
            Ok(b) => preview_images.push(encode_base64(&b)),
            Err(e) => return tool_error(id, e.to_string()),
          }
        }

        let mut st_json = json!({
          "index": frame.stage.index,
          "slug": frame.stage.slug,
          "title": frame.stage.title,
          "subtitle": frame.stage.subtitle,
          "is_overview": frame.stage.is_overview,
          "active_nodes": frame.stage.active_nodes,
          "active_edges": frame.stage.active_edges,
          "files": frame_files,
        });
        if include_svg && let Some(obj) = st_json.as_object_mut() {
          obj.insert("svg".into(), Value::String(frame.svg.clone()));
        }
        stage_entries.push(st_json);
      }

      if let Some(dir) = &out_dir
        && want_pptx
      {
        let pptx_bytes = match engine.export_progressive_pptx(&rendered_prog) {
          Ok(b) => b,
          Err(e) => return tool_error(id, e.to_string()),
        };
        let px = dir.join(format!("{base_name}.pptx"));
        if let Err(e) = fs::write(&px, &pptx_bytes) {
          return tool_error(id, format!("Failed writing progressive PPTX: {e}"));
        }
        files.push(px.display().to_string());
      }

      outputs.push(json!({
        "theme": preset.as_str(),
        "progressive": true,
        "slide_count": rendered_prog.frames.len(),
        "width": rendered_prog.width,
        "height": rendered_prog.height,
        "render_ms": render_ms,
        "files": files,
        "stages": stage_entries,
        "report": rendered_prog.report,
      }));
    }

    let payload = json!({
      "ok": all_ok,
      "outputs": outputs,
    });
    let text = match serde_json::to_string_pretty(&payload) {
      Ok(t) => t,
      Err(e) => return tool_error(id, e.to_string()),
    };
    let mut content = Vec::with_capacity(1 + preview_images.len());
    content.push(json!({ "type": "text", "text": text }));
    for b64 in preview_images {
      content.push(json!({
        "type": "image",
        "data": b64,
        "mimeType": "image/png"
      }));
    }
    return ok_resp(
      id,
      json!({
        "content": content,
        "isError": !all_ok
      }),
    );
  }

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

    let want_disk_png = out_dir.is_some() && want_png;
    let want_disk_pdf = out_dir.is_some() && want_pdf;
    let need_png_bytes = want_disk_png || include_png_preview;

    let (png_bytes, pdf_bytes) = if need_png_bytes && want_disk_pdf {
      match engine.export_png_and_pdf(&rendered, scale) {
        Ok((png, pdf)) => (Some(png), Some(pdf)),
        Err(e) => return tool_error(id, e.to_string()),
      }
    } else if need_png_bytes {
      match engine.export_png(&rendered, scale) {
        Ok(png) => (Some(png), None),
        Err(e) => return tool_error(id, e.to_string()),
      }
    } else if want_disk_pdf {
      match engine.export_pdf(&rendered) {
        Ok(pdf) => (None, Some(pdf)),
        Err(e) => return tool_error(id, e.to_string()),
      }
    } else {
      (None, None)
    };

    if let Some(dir) = &out_dir {
      if want_svg {
        let p = dir.join(format!("{base_name}.svg"));
        if let Err(e) = fs::write(&p, &rendered.svg) {
          return tool_error(id, format!("Failed writing SVG: {e}"));
        }
        files.push(p.display().to_string());
      }
      if want_disk_png && let Some(png) = &png_bytes {
        let pp = dir.join(format!("{base_name}.png"));
        if let Err(e) = fs::write(&pp, png) {
          return tool_error(id, format!("Failed writing PNG: {e}"));
        }
        files.push(pp.display().to_string());
      }
      if want_disk_pdf && let Some(pdf) = &pdf_bytes {
        let pf = dir.join(format!("{base_name}.pdf"));
        if let Err(e) = fs::write(&pf, pdf) {
          return tool_error(id, format!("Failed writing PDF: {e}"));
        }
        files.push(pf.display().to_string());
      }
      if want_pptx {
        let pptx_bytes = match engine.export_pptx(&rendered) {
          Ok(bytes) => bytes,
          Err(e) => return tool_error(id, e.to_string()),
        };
        let px = dir.join(format!("{base_name}.pptx"));
        if let Err(e) = fs::write(&px, &pptx_bytes) {
          return tool_error(id, format!("Failed writing PPTX: {e}"));
        }
        files.push(px.display().to_string());
      }
    }

    if include_png_preview && let Some(png) = &png_bytes {
      preview_images.push(encode_base64(png));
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
  let text = match serde_json::to_string_pretty(&payload) {
    Ok(t) => t,
    Err(e) => return tool_error(id, e.to_string()),
  };
  let mut content = Vec::with_capacity(1 + preview_images.len());
  content.push(json!({ "type": "text", "text": text }));
  for b64 in preview_images {
    content.push(json!({
      "type": "image",
      "data": b64,
      "mimeType": "image/png"
    }));
  }
  ok_resp(
    id,
    json!({
      "content": content,
      "isError": !all_ok
    }),
  )
}

fn extract_raw_source(args: &Value) -> Result<String, String> {
  if let Some(src) = args.get("source").and_then(Value::as_str) {
    return Ok(src.to_owned());
  }
  if let Some(path) = args.get("path").and_then(Value::as_str) {
    return fs::read_to_string(path).map_err(|e| format!("Failed reading '{path}': {e}"));
  }
  Err("Provide either `source` (raw text) or `path` (local file path).".into())
}

fn parse_optional_format_arg(args: &Value) -> Result<Option<bool>, String> {
  match args.get("format").and_then(Value::as_str) {
    None => Ok(None),
    Some(val) => match val.trim().to_ascii_lowercase().as_str() {
      "yaml" | "yml" => Ok(Some(false)),
      "json" => Ok(Some(true)),
      other => Err(format!(
        "Invalid format '{other}'; expected 'yaml' or 'json'."
      )),
    },
  }
}

fn extract_document(args: &Value) -> Result<Document, Box<ValidationReport>> {
  if let Some(src) = args.get("source").and_then(Value::as_str) {
    return Document::parse(src).map_err(|err| Box::new(core_syntax_error_report(src, &err)));
  }
  if let Some(path) = args.get("path").and_then(Value::as_str) {
    let raw = fs::read_to_string(path).map_err(|e| {
      Box::new(syntax_error_report_from_message(
        None,
        format!("Failed reading '{path}': {e}"),
      ))
    })?;
    return Document::parse(&raw).map_err(|err| Box::new(core_syntax_error_report(&raw, &err)));
  }
  if let Some(doc_val) = args.get("document") {
    return serde_json::from_value::<Document>(doc_val.clone())
      .map_err(|err| Box::new(syntax_error_report_from_message(None, err.to_string())));
  }
  Err(Box::new(syntax_error_report_from_message(
    None,
    "Provide one of `path` (local file path), `source` (YAML/JSON string), or `document` (IR JSON object).",
  )))
}

/// Minimal zero-dependency RFC 4648 standard Base64 encoder for MCP PNG image blocks.
fn encode_base64(bytes: &[u8]) -> String {
  const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
  for chunk in bytes.chunks(3) {
    let b0 = u32::from(chunk[0]);
    let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
    let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
    let triple = (b0 << 16) | (b1 << 8) | b2;
    out.push(char::from(TABLE[((triple >> 18) & 0x3F) as usize]));
    out.push(char::from(TABLE[((triple >> 12) & 0x3F) as usize]));
    if chunk.len() > 1 {
      out.push(char::from(TABLE[((triple >> 6) & 0x3F) as usize]));
    } else {
      out.push('=');
    }
    if chunk.len() > 2 {
      out.push(char::from(TABLE[(triple & 0x3F) as usize]));
    } else {
      out.push('=');
    }
  }
  out
}

/// Builds a structured `ValidationReport` wrapping a parse/syntax error message.
#[must_use]
#[allow(dead_code)]
pub fn syntax_error_report(message: String) -> ValidationReport {
  syntax_error_report_from_message(None, message)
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
    "c4" => Ok(DiagramKind::C4),
    "gantt" => Ok(DiagramKind::Gantt),
    other => Err(format!(
      "Unknown diagram kind '{other}'; expected one of: arch, mindmap, sequence, flowchart, class, er, state, c4, gantt"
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

  use specdraw_core::diagnostics::DiagnosticCode;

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
      json!({"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"specdraw_import","arguments":{"from":"mermaid","source": include_str!("../../../fixtures/mermaid/c4-containers.mmd")}}}),
      json!({"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"specdraw_init","arguments":{"kind":"c4","format":"yaml","slug":"c4-demo"}}}),
      json!({"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"specdraw_schema","arguments":{"kind":"c4"}}}),
      json!({"jsonrpc":"2.0","id":16,"method":"tools/call","params":{"name":"specdraw_import","arguments":{"from":"mermaid","source": include_str!("../../../fixtures/mermaid/release-gantt.mmd")}}}),
      json!({"jsonrpc":"2.0","id":17,"method":"tools/call","params":{"name":"specdraw_init","arguments":{"kind":"gantt","format":"yaml","slug":"gantt-demo"}}}),
      json!({"jsonrpc":"2.0","id":18,"method":"tools/call","params":{"name":"specdraw_schema","arguments":{"kind":"gantt"}}}),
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
    // 18 requests with IDs (notification produces no response).
    assert_eq!(lines.len(), 18);

    assert_eq!(lines[0]["result"]["serverInfo"]["name"], "specdraw");
    let tools = lines[1]["result"]["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), 9);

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
      (12usize, "c4"),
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

    // C4 init and schema responses succeed cleanly.
    let c4_init_yaml = lines[13]["result"]["content"][0]["text"]
      .as_str()
      .expect("c4 init yaml");
    assert_eq!(
      Document::from_yaml(c4_init_yaml)
        .expect("parse c4 init")
        .kind(),
      DiagramKind::C4
    );
    let c4_schema = lines[14]["result"]["content"][0]["text"]
      .as_str()
      .expect("c4 schema");
    assert!(c4_schema.contains("C4ElementKind"));

    // Gantt import, init, and schema responses succeed cleanly.
    assert_eq!(lines[15]["result"]["isError"], false);
    let gantt_import_payload: Value = serde_json::from_str(
      lines[15]["result"]["content"][0]["text"]
        .as_str()
        .expect("gantt import"),
    )
    .expect("parse gantt import");
    assert_eq!(gantt_import_payload["ok"], true);
    assert_eq!(gantt_import_payload["source_kind"], "gantt");
    let gantt_init_yaml = lines[16]["result"]["content"][0]["text"]
      .as_str()
      .expect("gantt init yaml");
    assert_eq!(
      Document::from_yaml(gantt_init_yaml)
        .expect("parse gantt init")
        .kind(),
      DiagramKind::Gantt
    );
    let gantt_schema = lines[17]["result"]["content"][0]["text"]
      .as_str()
      .expect("gantt schema");
    assert!(gantt_schema.contains("GanttTaskStatus"));
  }

  #[test]
  fn mcp_path_inputs_png_preview_convert_format_and_strict_checks() {
    // RFC 4648 Base64 vectors.
    assert_eq!(encode_base64(b""), "");
    assert_eq!(encode_base64(b"f"), "Zg==");
    assert_eq!(encode_base64(b"fo"), "Zm8=");
    assert_eq!(encode_base64(b"foo"), "Zm9v");
    assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
    assert_eq!(encode_base64(b"fooba"), "Zm9vYmE=");
    assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");

    let tmp_dir = std::env::temp_dir().join(format!("specdraw-mcp-s12-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).expect("create tmp dir");

    let flow_path = tmp_dir.join("flow.specdraw.yaml");
    let mmd_path = tmp_dir.join("order.mmd");
    let dirty_path = tmp_dir.join("dirty.specdraw.yaml");
    fs::write(
      &flow_path,
      include_str!("../../../fixtures/flowchart-ecommerce.specdraw.yaml"),
    )
    .expect("write flow");
    fs::write(
      &mmd_path,
      include_str!("../../../fixtures/mermaid/order-flow.mmd"),
    )
    .expect("write mmd");
    fs::write(
      &dirty_path,
      format!(
        "{}\noverrides:\n  nodes:\n    stale_ghost: {{ dx: 16 }}\n    start: {{ dx: 8 }}\n",
        include_str!("../../../fixtures/flowchart-ecommerce.specdraw.yaml")
      ),
    )
    .expect("write dirty");

    let requests = [
      // 0: validate via `path`
      json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"specdraw_validate","arguments":{"path": flow_path.display().to_string(), "strict": true}}}),
      // 1: render via `path` with multimodal `include_png_preview: true`
      json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"specdraw_render","arguments":{"path": flow_path.display().to_string(), "themes": "light", "scale": 1.0, "include_png_preview": true}}}),
      // 2: render invalid theme -> isError=true
      json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"specdraw_render","arguments":{"path": flow_path.display().to_string(), "themes": "neon"}}}),
      // 3: render invalid scale -> isError=true
      json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"specdraw_render","arguments":{"path": flow_path.display().to_string(), "scale": -2.0}}}),
      // 4: import via `path` + `theme: "blueprint"` + `enhance: true`
      json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"specdraw_import","arguments":{"path": mmd_path.display().to_string(), "theme": "blueprint", "enhance": true}}}),
      // 5: convert flowchart -> arch via `path`
      json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"specdraw_convert","arguments":{"path": flow_path.display().to_string(), "to": "arch"}}}),
      // 6: format + prune_overrides -> JSON
      json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"specdraw_format","arguments":{"path": dirty_path.display().to_string(), "format": "json", "prune_overrides": true}}}),
    ];

    let mut input = String::new();
    for r in &requests {
      input.push_str(&serde_json::to_string(r).expect("encode"));
      input.push('\n');
    }
    let mut output = Vec::new();
    serve_stdio(Cursor::new(input.as_bytes()), &mut output).expect("serve_stdio");
    let lines: Vec<Value> = String::from_utf8(output)
      .expect("utf8")
      .lines()
      .map(|l| serde_json::from_str(l).expect("json"))
      .collect();
    assert_eq!(lines.len(), 7);

    // 0: path validate strict ok
    assert_eq!(lines[0]["result"]["isError"], false);

    // 1: render with include_png_preview returns text + image/png base64 block
    assert_eq!(lines[1]["result"]["isError"], false);
    let content1 = lines[1]["result"]["content"]
      .as_array()
      .expect("content array");
    assert_eq!(content1.len(), 2);
    assert_eq!(content1[0]["type"], "text");
    assert_eq!(content1[1]["type"], "image");
    assert_eq!(content1[1]["mimeType"], "image/png");
    let b64 = content1[1]["data"].as_str().expect("base64 png");
    // Base64 of PNG signature `\x89PNG\r\n\x1a\n` always starts with `iVBORw0KGgo`.
    assert!(
      b64.starts_with("iVBORw0KGgo"),
      "expected PNG base64 header, got: {}",
      &b64[..b64.len().min(20)]
    );

    // 2 & 3: invalid theme and invalid scale must fail fast with isError=true
    assert_eq!(lines[2]["result"]["isError"], true);
    assert_eq!(lines[3]["result"]["isError"], true);

    // 4: import via path with blueprint theme
    assert_eq!(lines[4]["result"]["isError"], false);
    let imp_val: Value = serde_json::from_str(
      lines[4]["result"]["content"][0]["text"]
        .as_str()
        .expect("import text"),
    )
    .expect("parse import json");
    assert_eq!(imp_val["theme"], "blueprint");
    assert_eq!(imp_val["source_format"], "mermaid");
    assert_eq!(imp_val["source_kind"], "flowchart");
    assert_eq!(imp_val["ok"], true);

    // 5: convert flowchart -> arch
    assert_eq!(lines[5]["result"]["isError"], false);
    let conv_val: Value = serde_json::from_str(
      lines[5]["result"]["content"][0]["text"]
        .as_str()
        .expect("convert text"),
    )
    .expect("parse convert json");
    assert_eq!(conv_val["ok"], true);
    assert_eq!(conv_val["from_kind"], "flowchart");
    assert_eq!(conv_val["to_kind"], "arch");
    let conv_doc = Document::from_yaml(conv_val["output"].as_str().expect("yaml")).expect("parse");
    assert_eq!(conv_doc.kind(), DiagramKind::Arch);

    // 6: format + prune_overrides -> json
    assert_eq!(lines[6]["result"]["isError"], false);
    let fmt_val: Value = serde_json::from_str(
      lines[6]["result"]["content"][0]["text"]
        .as_str()
        .expect("fmt text"),
    )
    .expect("parse fmt json");
    assert_eq!(fmt_val["format"], "json");
    assert_eq!(
      fmt_val["pruned_overrides"]
        .as_array()
        .expect("pruned")
        .len(),
      1
    );
    let fmt_doc = Document::from_json(fmt_val["output"].as_str().expect("json")).expect("parse");
    assert!(fmt_doc.overrides.nodes.contains_key("start"));
    assert!(!fmt_doc.overrides.nodes.contains_key("stale_ghost"));

    let _ = fs::remove_dir_all(&tmp_dir);
  }

  #[test]
  fn mcp_validate_supports_include_summary_and_safe_auto_fix() {
    let dirty_yaml = r#"version: "0.1"
meta:
  title: "MCP AutoFix"
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "Start", shape: "start" }
    - { id: "b", label: "End", shape: "end" }
  edges:
    - { from: "a", to: "b", label: "go", kind: "main" }
    - { from: "a", to: "b", label: "go" }
overrides:
  nodes:
    orphan_node: { dx: 8 }
"#;
    let requests = [
      json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"specdraw_validate","arguments":{"source": dirty_yaml, "include_summary": true}}}),
      json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"specdraw_validate","arguments":{"source": dirty_yaml, "include_summary": false}}}),
      json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"specdraw_validate","arguments":{"source": dirty_yaml, "fix": true, "strict": true}}}),
    ];
    let mut input = String::new();
    for r in &requests {
      input.push_str(&r.to_string());
      input.push('\n');
    }
    let mut output = Vec::new();
    serve_stdio(Cursor::new(input), &mut output).expect("serve stdio");
    let lines: Vec<Value> = String::from_utf8(output)
      .expect("utf8")
      .lines()
      .map(|l| serde_json::from_str(l).expect("valid jsonrpc"))
      .collect();
    assert_eq!(lines.len(), 3);

    let r1: Value = serde_json::from_str(
      lines[0]["result"]["content"][0]["text"]
        .as_str()
        .expect("r1"),
    )
    .expect("parse r1");
    assert_eq!(r1["summary"]["kind"], "flowchart");
    assert_eq!(r1["summary"]["node_ids"], json!(["a", "b"]));

    let r2: Value = serde_json::from_str(
      lines[1]["result"]["content"][0]["text"]
        .as_str()
        .expect("r2"),
    )
    .expect("parse r2");
    assert!(r2.get("summary").is_none());

    assert_eq!(lines[2]["result"]["isError"], false);
    let r3: Value = serde_json::from_str(
      lines[2]["result"]["content"][0]["text"]
        .as_str()
        .expect("r3"),
    )
    .expect("parse r3");
    assert_eq!(r3["ok"], true);
    assert_eq!(r3["changed"], true);
    assert_eq!(r3["applied_fixes"].as_array().expect("fixes").len(), 2);
    assert!(r3["fixed_output"].as_str().is_some());
    assert_eq!(r3["report"]["warning_count"], 0);
  }

  #[test]
  fn mcp_import_supports_auto_sql_ddl_to_er() {
    let sql = include_str!("../../../fixtures/sql/mysql-ecommerce.sql");
    let req = json!({
      "jsonrpc": "2.0",
      "id": 1,
      "method": "tools/call",
      "params": {
        "name": "specdraw_import",
        "arguments": {
          "from": "auto",
          "source": sql,
          "theme": "light"
        }
      }
    });
    let mut output = Vec::new();
    let input = format!("{req}\n");
    serve_stdio(Cursor::new(input), &mut output).expect("serve stdio");
    let resp: Value =
      serde_json::from_str(String::from_utf8(output).expect("utf8").trim()).expect("jsonrpc");
    assert_eq!(resp["result"]["isError"], false);
    let payload: Value = serde_json::from_str(
      resp["result"]["content"][0]["text"]
        .as_str()
        .expect("payload text"),
    )
    .expect("parse payload");
    assert_eq!(payload["ok"], true);
    assert_eq!(payload["source_format"], "sql");
    assert_eq!(payload["source_kind"], "sql_ddl");
    assert_eq!(payload["report"]["warning_count"], 0);
    let doc = Document::from_yaml(payload["output"].as_str().expect("yaml")).expect("parse er");
    assert_eq!(doc.kind(), DiagramKind::Er);
  }

  #[test]
  fn mcp_import_supports_auto_cargo_toml_to_arch_and_c4() {
    let cargo_toml = include_str!("../../../Cargo.toml");
    let requests = [
      json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
          "name": "specdraw_import",
          "arguments": {
            "from": "auto",
            "source": cargo_toml,
            "target_kind": "arch"
          }
        }
      }),
      json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
          "name": "specdraw_import",
          "arguments": {
            "from": "cargo",
            "source": cargo_toml,
            "target_kind": "c4"
          }
        }
      }),
    ];
    let input = format!("{}\n{}\n", requests[0], requests[1]);
    let mut output = Vec::new();
    serve_stdio(Cursor::new(input), &mut output).expect("serve stdio");
    let lines: Vec<Value> = String::from_utf8(output)
      .expect("utf8")
      .lines()
      .map(|l| serde_json::from_str(l).expect("jsonrpc"))
      .collect();
    assert_eq!(lines.len(), 2);

    for (idx, expected_kind) in [(0, DiagramKind::Arch), (1, DiagramKind::C4)] {
      assert_eq!(lines[idx]["result"]["isError"], false);
      let payload: Value = serde_json::from_str(
        lines[idx]["result"]["content"][0]["text"]
          .as_str()
          .expect("payload"),
      )
      .expect("parse payload");
      assert_eq!(payload["ok"], true);
      assert_eq!(payload["source_format"], "cargo");
      assert_eq!(payload["report"]["warning_count"], 0);
      let doc = Document::from_yaml(payload["output"].as_str().expect("yaml")).expect("parse doc");
      assert_eq!(doc.kind(), expected_kind);
    }
  }

  #[test]
  fn mcp_import_supports_auto_openapi_yaml_and_json_to_arch_and_sequence() {
    let oas_yaml = include_str!("../../../fixtures/openapi/commerce-api.yaml");
    let oas_json = include_str!("../../../fixtures/openapi/webhooks-api.json");
    let requests = [
      json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
          "name": "specdraw_import",
          "arguments": {
            "from": "auto",
            "source": oas_yaml,
            "target_kind": "arch"
          }
        }
      }),
      json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
          "name": "specdraw_import",
          "arguments": {
            "from": "auto",
            "source": oas_json,
            "target_kind": "sequence"
          }
        }
      }),
    ];
    let input = format!("{}\n{}\n", requests[0], requests[1]);
    let mut output = Vec::new();
    serve_stdio(Cursor::new(input), &mut output).expect("serve stdio");
    let lines: Vec<Value> = String::from_utf8(output)
      .expect("utf8")
      .lines()
      .map(|l| serde_json::from_str(l).expect("jsonrpc"))
      .collect();
    assert_eq!(lines.len(), 2);

    for (idx, expected_kind) in [(0, DiagramKind::Arch), (1, DiagramKind::Sequence)] {
      assert_eq!(lines[idx]["result"]["isError"], false);
      let payload: Value = serde_json::from_str(
        lines[idx]["result"]["content"][0]["text"]
          .as_str()
          .expect("payload"),
      )
      .expect("parse payload");
      assert_eq!(payload["ok"], true);
      assert_eq!(payload["source_format"], "openapi");
      assert_eq!(payload["source_kind"], "openapi_3");
      assert_eq!(payload["report"]["warning_count"], 0);
      let doc = Document::from_yaml(payload["output"].as_str().expect("yaml")).expect("parse doc");
      assert_eq!(doc.kind(), expected_kind);
    }
  }

  #[test]
  fn mcp_render_writes_editable_pptx_slide_deck() {
    let tmp = std::env::temp_dir().join(format!("specdraw-mcp-pptx-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("mkdir");

    let arch_yaml = include_str!("../../../fixtures/arch-cloud-ai-icons.specdraw.yaml");
    let req = json!({
      "jsonrpc": "2.0",
      "id": 1,
      "method": "tools/call",
      "params": {
        "name": "specdraw_render",
        "arguments": {
          "source": arch_yaml,
          "out_dir": tmp.display().to_string(),
          "stem": "mcp-deck",
          "formats": ["pptx"],
          "themes": "light"
        }
      }
    });
    let mut output = Vec::new();
    serve_stdio(Cursor::new(format!("{req}\n")), &mut output).expect("serve stdio");
    let resp: Value =
      serde_json::from_str(String::from_utf8(output).expect("utf8").trim()).expect("jsonrpc");
    assert_eq!(resp["result"]["isError"], false);
    let payload: Value = serde_json::from_str(
      resp["result"]["content"][0]["text"]
        .as_str()
        .expect("payload"),
    )
    .expect("parse payload");
    assert_eq!(payload["ok"], true);
    let pptx_path = tmp.join("mcp-deck.light.pptx");
    let bytes = fs::read(&pptx_path).expect("read generated pptx");
    assert!(bytes.starts_with(b"PK\x03\x04"));
    let _ = fs::remove_dir_all(&tmp);
  }

  #[test]
  fn mcp_import_supports_auto_compose_and_prisma_schemas() {
    let compose_src = include_str!("../../../fixtures/compose/cloud-ai-stack.compose.yaml");
    let prisma_src = include_str!("../../../fixtures/prisma/saas-billing.prisma");
    let requests = [
      json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
          "name": "specdraw_import",
          "arguments": { "source": compose_src, "target_kind": "arch", "enhance": true }
        }
      }),
      json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
          "name": "specdraw_import",
          "arguments": { "source": compose_src, "target_kind": "c4" }
        }
      }),
      json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
          "name": "specdraw_import",
          "arguments": { "source": prisma_src }
        }
      }),
      json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
          "name": "specdraw_import",
          "arguments": { "source": include_str!("../../../fixtures/k8s/cloud-ai-platform.k8s.yaml") }
        }
      }),
      json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {
          "name": "specdraw_import",
          "arguments": { "source": include_str!("../../../fixtures/k8s/cloud-ai-platform.k8s.yaml"), "target_kind": "c4" }
        }
      }),
      json!({
        "jsonrpc": "2.0",
        "id": 6,
        "method": "tools/call",
        "params": {
          "name": "specdraw_import",
          "arguments": { "source": include_str!("../../../fixtures/proto/orders.proto") }
        }
      }),
      json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": {
          "name": "specdraw_import",
          "arguments": { "source": include_str!("../../../fixtures/graphql/commerce.graphql"), "target_kind": "sequence" }
        }
      }),
    ];
    let input = requests
      .iter()
      .map(Value::to_string)
      .collect::<Vec<_>>()
      .join("\n")
      + "\n";
    let mut output = Vec::new();
    serve_stdio(Cursor::new(input), &mut output).expect("serve stdio");
    let lines: Vec<Value> = String::from_utf8(output)
      .expect("utf8")
      .lines()
      .map(|l| serde_json::from_str(l).expect("jsonrpc"))
      .collect();
    assert_eq!(lines.len(), 7);

    for (idx, expected_fmt, expected_kind) in [
      (0, "compose", DiagramKind::Arch),
      (1, "compose", DiagramKind::C4),
      (2, "prisma", DiagramKind::Er),
      (3, "k8s", DiagramKind::Arch),
      (4, "k8s", DiagramKind::C4),
      (5, "proto", DiagramKind::Class),
      (6, "graphql", DiagramKind::Sequence),
    ] {
      assert_eq!(lines[idx]["result"]["isError"], false);
      let payload: Value = serde_json::from_str(
        lines[idx]["result"]["content"][0]["text"]
          .as_str()
          .expect("payload"),
      )
      .expect("parse payload");
      assert_eq!(payload["ok"], true);
      assert_eq!(payload["source_format"], expected_fmt);
      assert_eq!(payload["report"]["warning_count"], 0);
      let doc = Document::from_yaml(payload["output"].as_str().expect("yaml")).expect("parse doc");
      assert_eq!(doc.kind(), expected_kind);
    }
  }

  #[test]
  fn mcp_diff_computes_semantic_delta_and_writes_highlighted_svg() {
    let tmp = std::env::temp_dir().join(format!("specdraw-mcp-diff-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("mkdir");
    let svg_out = tmp.join("schema-diff.svg");

    let old_prisma = "datasource db { provider = \"postgresql\" }\nmodel User { id String @id\n email String @unique }\nmodel LegacyToken { id String @id }\n";
    let new_prisma = "datasource db { provider = \"postgresql\" }\nmodel User { id String @id\n email String @unique\n role String }\nmodel Session { id String @id\n userId String\n user User @relation(fields: [userId], references: [id]) }\n";

    let req = json!({
      "jsonrpc": "2.0",
      "id": 1,
      "method": "tools/call",
      "params": {
        "name": "specdraw_diff",
        "arguments": {
          "old_source": old_prisma,
          "new_source": new_prisma,
          "from": "prisma",
          "render_svg_path": svg_out.display().to_string(),
          "theme": "dark"
        }
      }
    });
    let mut output = Vec::new();
    serve_stdio(Cursor::new(format!("{req}\n")), &mut output).expect("serve stdio");
    let resp: Value =
      serde_json::from_str(String::from_utf8(output).expect("utf8").trim()).expect("jsonrpc");
    assert_eq!(resp["result"]["isError"], false);
    let payload: Value = serde_json::from_str(
      resp["result"]["content"][0]["text"]
        .as_str()
        .expect("payload"),
    )
    .expect("parse payload");
    assert_eq!(payload["has_changes"], true);
    assert_eq!(payload["has_breaking"], true);
    assert_eq!(payload["counts"]["nodes_added"], 1);
    assert_eq!(payload["counts"]["nodes_removed"], 1);
    assert_eq!(payload["counts"]["nodes_modified"], 1);
    let svg = fs::read_to_string(&svg_out).expect("read diff svg");
    assert!(svg.contains("specdraw-diff-overlay"));
    assert!(svg.contains("+ NEW"));
    assert!(svg.contains("~ MOD"));
    assert!(svg.contains("Removed:"));
    assert!(!svg.contains("<foreignObject"));
    let _ = fs::remove_dir_all(&tmp);
  }

  #[test]
  fn mcp_import_and_diff_support_terraform_hcl_with_breaking_detection() {
    let base_tf = include_str!("../../../fixtures/terraform/aws-cloud-stack.tf");
    let exposed_tf = base_tf.replace(
      "    cidr_blocks = [\"0.0.0.0/0\"]\n  }",
      "    cidr_blocks = [\"0.0.0.0/0\"]\n  }\n  ingress {\n    from_port   = 5432\n    to_port     = 5432\n    protocol    = \"tcp\"\n    cidr_blocks = [\"0.0.0.0/0\"]\n  }",
    );

    let import_req = json!({
      "jsonrpc": "2.0",
      "id": 1,
      "method": "tools/call",
      "params": {
        "name": "specdraw_import",
        "arguments": {
          "source": base_tf,
          "from": "auto",
          "enhance": true
        }
      }
    });
    let diff_req = json!({
      "jsonrpc": "2.0",
      "id": 2,
      "method": "tools/call",
      "params": {
        "name": "specdraw_diff",
        "arguments": {
          "old_source": base_tf,
          "new_source": exposed_tf,
          "from": "terraform"
        }
      }
    });

    let mut output = Vec::new();
    serve_stdio(
      Cursor::new(format!("{import_req}\n{diff_req}\n")),
      &mut output,
    )
    .expect("serve stdio");
    let text = String::from_utf8(output).expect("utf8");
    let lines: Vec<Value> = text
      .lines()
      .map(|l| serde_json::from_str(l).expect("json line"))
      .collect();
    assert_eq!(lines.len(), 2);

    let imp: Value = serde_json::from_str(
      lines[0]["result"]["content"][0]["text"]
        .as_str()
        .expect("import payload"),
    )
    .expect("parse import payload");
    assert_eq!(imp["ok"], true);
    assert_eq!(imp["source_format"], "terraform");
    assert_eq!(imp["report"]["warning_count"], 0);

    let diff_payload: Value = serde_json::from_str(
      lines[1]["result"]["content"][0]["text"]
        .as_str()
        .expect("diff payload"),
    )
    .expect("parse diff payload");
    assert_eq!(diff_payload["has_changes"], true);
    assert_eq!(diff_payload["has_breaking"], true);
    assert!(
      diff_payload["text"]
        .as_str()
        .is_some_and(|t| t.contains("terraform.security.public_ingress.tcp:5432"))
    );
  }

  #[test]
  fn mcp_render_progressive_emits_multi_slide_pptx_and_stepped_svgs() {
    let tmp = std::env::temp_dir().join(format!("specdraw-mcp-prog-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("mkdir");

    let req = json!({
      "jsonrpc": "2.0",
      "id": 1,
      "method": "tools/call",
      "params": {
        "name": "specdraw_render",
        "arguments": {
          "source": include_str!("../../../fixtures/arch-cloud-ai-icons.specdraw.yaml"),
          "out_dir": tmp.display().to_string(),
          "stem": "ai-plat",
          "formats": ["svg", "pptx"],
          "progressive": true,
          "progressive_mode": "spotlight",
          "stages": [
            { "title": "Edge Ingress", "groups": ["clients"] },
            { "title": "Inference Core", "groups": ["compute"] }
          ]
        }
      }
    });

    let mut output = Vec::new();
    serve_stdio(Cursor::new(format!("{req}\n")), &mut output).expect("serve stdio");
    let resp: Value =
      serde_json::from_str(String::from_utf8(output).expect("utf8").trim()).expect("jsonrpc");
    assert_eq!(resp["result"]["isError"], false);
    let payload: Value = serde_json::from_str(
      resp["result"]["content"][0]["text"]
        .as_str()
        .expect("payload"),
    )
    .expect("parse payload");
    assert_eq!(payload["ok"], true);
    assert_eq!(payload["outputs"][0]["progressive"], true);
    assert_eq!(payload["outputs"][0]["slide_count"], 3); // overview + 2 stages
    assert!(tmp.join("ai-plat.pptx").exists());
    assert!(tmp.join("ai-plat.step-01.svg").exists());
    assert!(tmp.join("ai-plat.step-02.svg").exists());
    assert!(tmp.join("ai-plat.step-03.svg").exists());

    let _ = fs::remove_dir_all(&tmp);
  }

  #[test]
  fn mcp_check_rules_evaluates_ir_and_external_sources_red_to_green() {
    let rules_toml = r#"
[rules]
forbid_cycles = true

[[rules.forbid_edge]]
id = "no-edge-to-db"
from = "group:clients"
to = "group:data"
"#;
    let bad_doc = r#"
version: "1.0"
meta: { title: "Bad Layered" }
diagram:
  kind: "arch"
  layers:
    - id: "clients"
      name: "Clients"
      tone: "blue"
      nodes: [{ id: "web", title: "Web" }]
    - id: "data"
      name: "Data"
      tone: "purple"
      nodes: [{ id: "pg", title: "PG" }]
  edges:
    - { from: "web", to: "pg" }
"#;
    let red_req = json!({
      "jsonrpc": "2.0",
      "id": 1,
      "method": "tools/call",
      "params": {
        "name": "specdraw_check_rules",
        "arguments": {
          "source": bad_doc,
          "rules_toml": rules_toml
        }
      }
    });
    let green_req = json!({
      "jsonrpc": "2.0",
      "id": 2,
      "method": "tools/call",
      "params": {
        "name": "specdraw_check_rules",
        "arguments": {
          "source": include_str!("../../../fixtures/terraform/aws-cloud-stack.tf"),
          "from": "terraform",
          "rules_toml": "[rules]\nforbid_cycles = true\n"
        }
      }
    });

    let mut output = Vec::new();
    serve_stdio(
      Cursor::new(format!("{red_req}\n{green_req}\n")),
      &mut output,
    )
    .expect("serve stdio");
    let lines: Vec<Value> = String::from_utf8(output)
      .expect("utf8")
      .lines()
      .map(|l| serde_json::from_str(l).expect("jsonrpc"))
      .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["result"]["isError"], true);
    assert_eq!(lines[1]["result"]["isError"], false);

    let red_payload: Value = serde_json::from_str(
      lines[0]["result"]["content"][0]["text"]
        .as_str()
        .expect("red text"),
    )
    .expect("red json");
    assert_eq!(red_payload["ok"], false);
    assert_eq!(red_payload["report"]["error_count"], 1);

    let green_payload: Value = serde_json::from_str(
      lines[1]["result"]["content"][0]["text"]
        .as_str()
        .expect("green text"),
    )
    .expect("green json");
    assert_eq!(green_payload["ok"], true);
    assert_eq!(green_payload["source"], "terraform");
  }
}
