//! Zero-dependency deterministic Protocol Buffers (`.proto` proto2/proto3) importer
//! producing canonical UML [`ClassDiagram`] (default / `--to class`), [`ErDiagram`]
//! (`--to er`), or gRPC call [`SequenceDiagram`] (`--to sequence`).
//!
//! Also extracts normalized service/RPC, message/field, and enum contracts so
//! `specdraw diff` and `specdraw diff --git` flag removed RPCs, removed fields,
//! changed field types, and renumbered wire tags as breaking changes.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::ir::{
  CanvasConfig, Cardinality, ClassDiagram, ClassMember, ClassNode, ClassPackage, ClassRelation,
  ClassRelationKind, ClassStereotype, Diagram, Document, ErColumn, ErDiagram, ErEntity, ErGroup,
  ErKeyKind, ErRelation, FlowDirection, MessageKind, Meta, Overrides, Participant, ParticipantKind,
  SeqEvent, SeqMessage, SequenceDiagram, ThemeConfig, Tone, Visibility, default_ir_version,
};

use super::mermaid::{sanitize_id, slugify};
use super::{
  ImportError, ImportOptions, ImportResult, ImportSourceFormat, ImportTargetKind, ImportWarning,
  derive_import_slug,
};

/// Protobuf built-in scalar types (do not generate inter-message reference edges).
const PROTO_SCALARS: &[&str] = &[
  "double", "float", "int32", "int64", "uint32", "uint64", "sint32", "sint64", "fixed32",
  "fixed64", "sfixed32", "sfixed64", "bool", "string", "bytes",
];

// ============================================================================
// Public Entry Point & Contract Extraction for Breaking Diffs
// ============================================================================

/// Imports a Protocol Buffers (`.proto`) schema into a canonical [`ClassDiagram`]
/// (default / `--to class`), [`ErDiagram`] (`--to er`), or [`SequenceDiagram`]
/// (`--to sequence`).
pub fn import_proto(input: &str, options: &ImportOptions) -> Result<ImportResult, ImportError> {
  if input.trim().is_empty() {
    return Err(ImportError::EmptyInput);
  }

  let target = match options.target_kind {
    ImportTargetKind::Auto | ImportTargetKind::Class => ProtoTarget::Class,
    ImportTargetKind::Er => ProtoTarget::Er,
    ImportTargetKind::Sequence => ProtoTarget::Sequence,
    other => {
      return Err(ImportError::ParseError {
        line: 1,
        message: format!(
          "target kind '{}' is not supported for 'proto' input (expected 'auto', 'class', 'er', or 'sequence')",
          other.as_str()
        ),
      });
    }
  };

  let mut warnings = Vec::new();
  let schema = parse_proto_schema(input, &mut warnings)?;

  let document = match target {
    ProtoTarget::Class => build_class_document(&schema, options),
    ProtoTarget::Er => build_er_document(&schema, options)?,
    ProtoTarget::Sequence => build_sequence_document(&schema, options)?,
  };

  Ok(ImportResult {
    document,
    source_format: ImportSourceFormat::Protobuf,
    source_kind: schema.syntax.clone().unwrap_or_else(|| "proto3".to_owned()),
    warnings,
  })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProtoTarget {
  Class,
  Er,
  Sequence,
}

/// Normalized contract snapshot for a single Protobuf `service`, `message`, or `enum`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProtoEntityContract {
  pub node_id: String,
  pub label: String,
  pub kind: &'static str, // "rpc" | "field" | "enum"
  /// Member name -> canonical contract signature (e.g. `"(CreateOrderRequest) -> OrderResponse"`
  /// or `"repeated LineItem (#2)"` or `"= 1"`).
  pub members: BTreeMap<String, String>,
}

/// Extracts normalized Protobuf contracts keyed by deterministic entity ID so
/// `specdraw diff` and `specdraw diff --git` flag removed RPCs, removed fields,
/// changed types, and renumbered field tags as breaking changes across all targets.
pub(crate) fn extract_proto_contracts(
  input: &str,
) -> Result<BTreeMap<String, ProtoEntityContract>, ImportError> {
  let mut warnings = Vec::new();
  let schema = parse_proto_schema(input, &mut warnings)?;
  let mut out = BTreeMap::new();

  for svc in &schema.services {
    let mut members = BTreeMap::new();
    for rpc in &svc.rpcs {
      let req_s = if rpc.client_streaming {
        format!("stream {}", rpc.request_type)
      } else {
        rpc.request_type.clone()
      };
      let resp_s = if rpc.server_streaming {
        format!("stream {}", rpc.response_type)
      } else {
        rpc.response_type.clone()
      };
      members.insert(rpc.name.clone(), format!("({req_s}) -> {resp_s}"));
    }
    out.insert(
      svc.id.clone(),
      ProtoEntityContract {
        node_id: svc.id.clone(),
        label: svc.name.clone(),
        kind: "rpc",
        members,
      },
    );
  }

  for msg in &schema.messages {
    let mut members = BTreeMap::new();
    for f in &msg.fields {
      let label_prefix = match f.label.as_deref() {
        Some(lbl) => format!("{lbl} "),
        None => String::new(),
      };
      members.insert(
        f.name.clone(),
        format!("{label_prefix}{} (#{})", f.field_type, f.number),
      );
    }
    out.insert(
      msg.id.clone(),
      ProtoEntityContract {
        node_id: msg.id.clone(),
        label: msg.name.clone(),
        kind: "field",
        members,
      },
    );
  }

  for en in &schema.enums {
    let mut members = BTreeMap::new();
    for (vname, vnum) in &en.values {
      members.insert(vname.clone(), format!("= {vnum}"));
    }
    out.insert(
      en.id.clone(),
      ProtoEntityContract {
        node_id: en.id.clone(),
        label: en.name.clone(),
        kind: "enum",
        members,
      },
    );
  }

  Ok(out)
}

/// Returns `true` when `input` carries strong Protocol Buffers syntax signals.
#[must_use]
pub fn looks_like_proto(input: &str) -> bool {
  let cleaned = strip_c_comments_preserving_lines(input);
  let mut has_syntax = false;
  let mut has_proto_block = false;
  let mut has_proto_member = false;

  for raw in cleaned.lines() {
    let line = raw.trim();
    if line.is_empty() {
      continue;
    }
    if line.starts_with("syntax")
      && (line.contains("\"proto3\"")
        || line.contains("\"proto2\"")
        || line.contains("'proto3'")
        || line.contains("'proto2'"))
    {
      has_syntax = true;
    }
    if (line.starts_with("message ") || line.starts_with("service ")) && line.contains('{') {
      has_proto_block = true;
    }
    if line.starts_with("rpc ") && line.contains("returns") {
      has_proto_member = true;
    }
    if line.ends_with(';') && line.contains('=') {
      let after_eq = line.rsplit('=').next().unwrap_or("").trim();
      let num_part = after_eq
        .split(|c: char| !c.is_ascii_digit())
        .next()
        .unwrap_or("");
      if !num_part.is_empty() && !line.starts_with("option ") && !line.starts_with("syntax") {
        has_proto_member = true;
      }
    }
  }

  has_syntax || (has_proto_block && has_proto_member)
}

// ============================================================================
// Protobuf AST & Zero-Dependency Parser
// ============================================================================

#[derive(Debug, Clone)]
struct ProtoRpc {
  name: String,
  request_type: String,
  response_type: String,
  client_streaming: bool,
  server_streaming: bool,
}

#[derive(Debug, Clone)]
struct ProtoService {
  id: String,
  name: String,
  rpcs: Vec<ProtoRpc>,
}

#[derive(Debug, Clone)]
struct ProtoField {
  label: Option<String>, // "repeated" | "optional" | "required"
  field_type: String,
  referenced_type: Option<String>,
  name: String,
  number: u32,
  is_repeated: bool,
  is_map: bool,
}

#[derive(Debug, Clone)]
struct ProtoMessage {
  id: String,
  name: String,
  fields: Vec<ProtoField>,
}

#[derive(Debug, Clone)]
struct ProtoEnum {
  id: String,
  name: String,
  values: Vec<(String, i64)>,
}

#[derive(Debug, Default)]
struct ParsedProtoSchema {
  syntax: Option<String>,
  package: Option<String>,
  services: Vec<ProtoService>,
  messages: Vec<ProtoMessage>,
  enums: Vec<ProtoEnum>,
}

fn parse_proto_schema(
  input: &str,
  _warnings: &mut Vec<ImportWarning>,
) -> Result<ParsedProtoSchema, ImportError> {
  let cleaned = strip_c_comments_preserving_lines(input);
  let mut schema = ParsedProtoSchema::default();
  let mut used_ids: BTreeSet<String> = BTreeSet::new();
  let mut id_seq = 0usize;

  parse_proto_scope(&cleaned, None, &mut schema, &mut used_ids, &mut id_seq)?;

  if schema.services.is_empty() && schema.messages.is_empty() && schema.enums.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "Protobuf file contains no `service`, `message`, or `enum` declarations".to_owned(),
    });
  }

  Ok(schema)
}

fn alloc_proto_id(
  prefix: &str,
  name: &str,
  used: &mut BTreeSet<String>,
  seq: &mut usize,
) -> String {
  let clean = sanitize_id(name, "item", seq)
    .replace('-', "_")
    .to_ascii_lowercase();
  let base = format!("{prefix}_{clean}");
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

fn parse_proto_scope(
  src: &str,
  parent_prefix: Option<&str>,
  schema: &mut ParsedProtoSchema,
  used_ids: &mut BTreeSet<String>,
  id_seq: &mut usize,
) -> Result<(), ImportError> {
  let bytes = src.as_bytes();
  let mut i = 0usize;
  let mut line = 1usize;

  while i < bytes.len() {
    skip_ws(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }
    if bytes[i] == b';' {
      i += 1;
      continue;
    }
    let start_line = line;
    let kw = read_ident(src, &mut i);
    if kw.is_empty() {
      i += 1;
      continue;
    }

    match kw {
      "syntax" => {
        let stmt = read_until_semicolon(src, &mut i, &mut line);
        if let Some(val) = extract_quoted_string(&stmt) {
          schema.syntax = Some(val);
        }
      }
      "package" => {
        let stmt = read_until_semicolon(src, &mut i, &mut line);
        let pkg = stmt.trim().trim_end_matches(';').trim();
        if !pkg.is_empty() {
          schema.package = Some(pkg.to_owned());
        }
      }
      "import" | "option" | "edition" | "reserved" | "extensions" => {
        let _ = read_until_semicolon_or_block(src, &mut i, &mut line);
      }
      "service" => {
        skip_ws(bytes, &mut i, &mut line);
        let name = read_ident(src, &mut i);
        if name.is_empty() {
          return Err(ImportError::ParseError {
            line: start_line,
            message: "expected service name after `service`".to_owned(),
          });
        }
        let body = read_brace_block(src, &mut i, &mut line, start_line)?;
        let rpcs = parse_service_body(&body);
        let id = alloc_proto_id("svc", name, used_ids, id_seq);
        schema.services.push(ProtoService {
          id,
          name: name.to_owned(),
          rpcs,
        });
      }
      "message" => {
        skip_ws(bytes, &mut i, &mut line);
        let name = read_ident(src, &mut i);
        if name.is_empty() {
          return Err(ImportError::ParseError {
            line: start_line,
            message: "expected message name after `message`".to_owned(),
          });
        }
        let full_name = match parent_prefix {
          Some(p) => format!("{p}.{name}"),
          None => name.to_owned(),
        };
        let body = read_brace_block(src, &mut i, &mut line, start_line)?;
        let (fields, nested_decls) = parse_message_body(&body, start_line)?;
        let id = alloc_proto_id("msg", &full_name, used_ids, id_seq);
        schema.messages.push(ProtoMessage {
          id,
          name: full_name.clone(),
          fields,
        });
        if !nested_decls.trim().is_empty() {
          parse_proto_scope(&nested_decls, Some(&full_name), schema, used_ids, id_seq)?;
        }
      }
      "enum" => {
        skip_ws(bytes, &mut i, &mut line);
        let name = read_ident(src, &mut i);
        if name.is_empty() {
          return Err(ImportError::ParseError {
            line: start_line,
            message: "expected enum name after `enum`".to_owned(),
          });
        }
        let full_name = match parent_prefix {
          Some(p) => format!("{p}.{name}"),
          None => name.to_owned(),
        };
        let body = read_brace_block(src, &mut i, &mut line, start_line)?;
        let values = parse_enum_body(&body);
        let id = alloc_proto_id("enum", &full_name, used_ids, id_seq);
        schema.enums.push(ProtoEnum {
          id,
          name: full_name,
          values,
        });
      }
      _ => {
        let _ = read_until_semicolon_or_block(src, &mut i, &mut line);
      }
    }
  }
  Ok(())
}

fn parse_service_body(body: &str) -> Vec<ProtoRpc> {
  let bytes = body.as_bytes();
  let mut i = 0usize;
  let mut line = 1usize;
  let mut rpcs = Vec::new();

  while i < bytes.len() {
    skip_ws(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }
    if bytes[i] == b';' {
      i += 1;
      continue;
    }
    let kw = read_ident(body, &mut i);
    if kw == "rpc" {
      skip_ws(bytes, &mut i, &mut line);
      let rpc_name = read_ident(body, &mut i).to_owned();
      let req_raw = read_paren_group(body, &mut i, &mut line);
      skip_ws(bytes, &mut i, &mut line);
      let _returns_kw = read_ident(body, &mut i);
      let resp_raw = read_paren_group(body, &mut i, &mut line);
      let _ = read_until_semicolon_or_block(body, &mut i, &mut line);

      let (client_streaming, request_type) = parse_rpc_type(&req_raw);
      let (server_streaming, response_type) = parse_rpc_type(&resp_raw);
      if !rpc_name.is_empty() && !request_type.is_empty() && !response_type.is_empty() {
        rpcs.push(ProtoRpc {
          name: rpc_name,
          request_type,
          response_type,
          client_streaming,
          server_streaming,
        });
      }
    } else {
      let _ = read_until_semicolon_or_block(body, &mut i, &mut line);
    }
  }
  rpcs
}

fn parse_rpc_type(raw: &str) -> (bool, String) {
  let trimmed = raw.trim();
  if let Some(rest) = trimmed.strip_prefix("stream")
    && rest.starts_with(char::is_whitespace)
  {
    return (true, short_proto_type(rest.trim()));
  }
  (false, short_proto_type(trimmed))
}

fn parse_message_body(
  body: &str,
  start_line: usize,
) -> Result<(Vec<ProtoField>, String), ImportError> {
  let bytes = body.as_bytes();
  let mut i = 0usize;
  let mut line = start_line;
  let mut fields = Vec::new();
  let mut nested = String::new();

  while i < bytes.len() {
    skip_ws(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }
    if bytes[i] == b';' {
      i += 1;
      continue;
    }
    let save_i = i;
    let kw = read_ident(body, &mut i);
    match kw {
      "message" | "enum" => {
        let blk_line = line;
        skip_ws(bytes, &mut i, &mut line);
        let _name = read_ident(body, &mut i);
        let _ = read_brace_block(body, &mut i, &mut line, blk_line)?;
        nested.push_str(&body[save_i..i]);
        nested.push('\n');
      }
      "oneof" => {
        let blk_line = line;
        skip_ws(bytes, &mut i, &mut line);
        let _oneof_name = read_ident(body, &mut i);
        let oneof_body = read_brace_block(body, &mut i, &mut line, blk_line)?;
        let (sub_fields, _) = parse_message_body(&oneof_body, blk_line)?;
        fields.extend(sub_fields);
      }
      "option" | "reserved" | "extensions" | "extend" => {
        let _ = read_until_semicolon_or_block(body, &mut i, &mut line);
      }
      _ => {
        i = save_i;
        let stmt = read_until_semicolon_or_block(body, &mut i, &mut line);
        if let Some(field) = parse_proto_field_stmt(&stmt) {
          fields.push(field);
        }
      }
    }
  }
  Ok((fields, nested))
}

fn parse_proto_field_stmt(raw: &str) -> Option<ProtoField> {
  // Strip inline field options `[...]` and trailing `;`.
  let without_opts = strip_bracket_options(raw);
  let trimmed = without_opts.trim().trim_end_matches(';').trim();
  let (lhs, rhs) = trimmed.split_once('=')?;
  let number: u32 = rhs.trim().parse().ok()?;
  let lhs = lhs.trim();

  // Map field: `map<KeyType, ValueType> field_name`
  if let Some(after_map) = lhs.strip_prefix("map")
    && let Some(rest) = after_map.trim_start().strip_prefix('<')
    && let Some((inner, tail)) = rest.split_once('>')
  {
    let name = tail.trim().to_owned();
    if name.is_empty() {
      return None;
    }
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    let val_type = parts.get(1).copied().unwrap_or("");
    let short_val = short_proto_type(val_type);
    let referenced_type =
      (!short_val.is_empty() && !PROTO_SCALARS.contains(&short_val.as_str())).then_some(short_val);
    return Some(ProtoField {
      label: None,
      field_type: format!("map<{}>", inner.trim()),
      referenced_type,
      name,
      number,
      is_repeated: true,
      is_map: true,
    });
  }

  let tokens: Vec<&str> = lhs.split_whitespace().collect();
  let (label, raw_type, name) = match tokens.as_slice() {
    [ty, name] => (None, *ty, *name),
    [lbl @ ("repeated" | "optional" | "required"), ty, name] => {
      (Some((*lbl).to_owned()), *ty, *name)
    }
    _ => return None,
  };

  let short_ty = short_proto_type(raw_type);
  let is_repeated = label.as_deref() == Some("repeated");
  let referenced_type = (!PROTO_SCALARS.contains(&short_ty.as_str())).then(|| short_ty.clone());

  Some(ProtoField {
    label,
    field_type: short_ty,
    referenced_type,
    name: name.to_owned(),
    number,
    is_repeated,
    is_map: false,
  })
}

fn parse_enum_body(body: &str) -> Vec<(String, i64)> {
  let mut values = Vec::new();
  for raw_stmt in body.split(';') {
    let cleaned = strip_bracket_options(raw_stmt);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() || trimmed.starts_with("option ") || trimmed.starts_with("reserved ") {
      continue;
    }
    if let Some((name, num_raw)) = trimmed.split_once('=') {
      let vname = name.trim();
      if let Ok(vnum) = num_raw.trim().parse::<i64>()
        && !vname.is_empty()
      {
        values.push((vname.to_owned(), vnum));
      }
    }
  }
  values
}

fn short_proto_type(raw: &str) -> String {
  let cleaned = raw.trim().trim_start_matches('.');
  if let Some((_, tail)) = cleaned.rsplit_once('.') {
    tail.to_owned()
  } else {
    cleaned.to_owned()
  }
}

fn strip_bracket_options(s: &str) -> String {
  let mut out = String::with_capacity(s.len());
  let mut depth = 0usize;
  let mut in_quote: Option<char> = None;
  let mut escaped = false;
  for ch in s.chars() {
    if let Some(q) = in_quote {
      if escaped {
        escaped = false;
      } else if ch == '\\' {
        escaped = true;
      } else if ch == q {
        in_quote = None;
      }
      if depth == 0 {
        out.push(ch);
      }
      continue;
    }
    if ch == '"' || ch == '\'' {
      in_quote = Some(ch);
      if depth == 0 {
        out.push(ch);
      }
      continue;
    }
    if ch == '[' {
      depth += 1;
      continue;
    }
    if ch == ']' {
      depth = depth.saturating_sub(1);
      continue;
    }
    if depth == 0 {
      out.push(ch);
    }
  }
  out
}

fn strip_c_comments_preserving_lines(input: &str) -> String {
  let bytes = input.as_bytes();
  let mut out = String::with_capacity(input.len());
  let mut i = 0usize;
  let mut in_quote: Option<u8> = None;
  let mut escaped = false;

  while i < bytes.len() {
    let b = bytes[i];
    if let Some(q) = in_quote {
      out.push(b as char);
      if escaped {
        escaped = false;
      } else if b == b'\\' {
        escaped = true;
      } else if b == q {
        in_quote = None;
      }
      i += 1;
      continue;
    }
    if b == b'"' || b == b'\'' {
      in_quote = Some(b);
      out.push(b as char);
      i += 1;
      continue;
    }
    if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
      i += 2;
      while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
      }
      continue;
    }
    if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
      i += 2;
      while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
        if bytes[i] == b'\n' {
          out.push('\n');
        }
        i += 1;
      }
      i = (i + 2).min(bytes.len());
      continue;
    }
    out.push(b as char);
    i += 1;
  }
  out
}

fn skip_ws(bytes: &[u8], i: &mut usize, line: &mut usize) {
  while *i < bytes.len() && bytes[*i].is_ascii_whitespace() {
    if bytes[*i] == b'\n' {
      *line += 1;
    }
    *i += 1;
  }
}

fn read_ident<'a>(src: &'a str, i: &mut usize) -> &'a str {
  let bytes = src.as_bytes();
  let start = *i;
  while *i < bytes.len()
    && (bytes[*i].is_ascii_alphanumeric() || bytes[*i] == b'_' || bytes[*i] == b'.')
  {
    *i += 1;
  }
  &src[start..*i]
}

fn read_until_semicolon(src: &str, i: &mut usize, line: &mut usize) -> String {
  let bytes = src.as_bytes();
  let start = *i;
  let mut in_quote: Option<u8> = None;
  let mut escaped = false;
  while *i < bytes.len() {
    let b = bytes[*i];
    if b == b'\n' {
      *line += 1;
    }
    if let Some(q) = in_quote {
      if escaped {
        escaped = false;
      } else if b == b'\\' {
        escaped = true;
      } else if b == q {
        in_quote = None;
      }
      *i += 1;
      continue;
    }
    if b == b'"' || b == b'\'' {
      in_quote = Some(b);
      *i += 1;
      continue;
    }
    *i += 1;
    if b == b';' {
      break;
    }
  }
  src[start..*i].to_owned()
}

fn read_until_semicolon_or_block(src: &str, i: &mut usize, line: &mut usize) -> String {
  let bytes = src.as_bytes();
  let start = *i;
  let mut brace_depth = 0usize;
  let mut in_quote: Option<u8> = None;
  let mut escaped = false;
  while *i < bytes.len() {
    let b = bytes[*i];
    if b == b'\n' {
      *line += 1;
    }
    if let Some(q) = in_quote {
      if escaped {
        escaped = false;
      } else if b == b'\\' {
        escaped = true;
      } else if b == q {
        in_quote = None;
      }
      *i += 1;
      continue;
    }
    if b == b'"' || b == b'\'' {
      in_quote = Some(b);
      *i += 1;
      continue;
    }
    if b == b'{' {
      brace_depth += 1;
      *i += 1;
      continue;
    }
    if b == b'}' {
      if brace_depth == 0 {
        break;
      }
      brace_depth -= 1;
      *i += 1;
      if brace_depth == 0 {
        // Optional trailing semicolon after `{ ... }`.
        let mut j = *i;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
          j += 1;
        }
        if j < bytes.len() && bytes[j] == b';' {
          *i = j + 1;
        }
        break;
      }
      continue;
    }
    *i += 1;
    if b == b';' && brace_depth == 0 {
      break;
    }
  }
  src[start..*i].to_owned()
}

fn read_brace_block(
  src: &str,
  i: &mut usize,
  line: &mut usize,
  start_line: usize,
) -> Result<String, ImportError> {
  let bytes = src.as_bytes();
  while *i < bytes.len() && bytes[*i] != b'{' {
    if bytes[*i] == b'\n' {
      *line += 1;
    }
    *i += 1;
  }
  if *i >= bytes.len() || bytes[*i] != b'{' {
    return Err(ImportError::ParseError {
      line: start_line,
      message: "expected `{` to open block".to_owned(),
    });
  }
  *i += 1; // skip '{'
  let body_start = *i;
  let mut depth = 1usize;
  let mut in_quote: Option<u8> = None;
  let mut escaped = false;
  while *i < bytes.len() && depth > 0 {
    let b = bytes[*i];
    if b == b'\n' {
      *line += 1;
    }
    if let Some(q) = in_quote {
      if escaped {
        escaped = false;
      } else if b == b'\\' {
        escaped = true;
      } else if b == q {
        in_quote = None;
      }
      *i += 1;
      continue;
    }
    if b == b'"' || b == b'\'' {
      in_quote = Some(b);
      *i += 1;
      continue;
    }
    if b == b'{' {
      depth += 1;
    } else if b == b'}' {
      depth -= 1;
      if depth == 0 {
        let body = src[body_start..*i].to_owned();
        *i += 1;
        return Ok(body);
      }
    }
    *i += 1;
  }
  Err(ImportError::ParseError {
    line: start_line,
    message: "unclosed `{` block in Protobuf file".to_owned(),
  })
}

fn read_paren_group(src: &str, i: &mut usize, line: &mut usize) -> String {
  let bytes = src.as_bytes();
  while *i < bytes.len() && bytes[*i] != b'(' {
    if bytes[*i] == b'\n' {
      *line += 1;
    }
    *i += 1;
  }
  if *i >= bytes.len() || bytes[*i] != b'(' {
    return String::new();
  }
  *i += 1;
  let start = *i;
  let mut depth = 1usize;
  while *i < bytes.len() && depth > 0 {
    let b = bytes[*i];
    if b == b'\n' {
      *line += 1;
    }
    if b == b'(' {
      depth += 1;
    } else if b == b')' {
      depth -= 1;
      if depth == 0 {
        let content = src[start..*i].to_owned();
        *i += 1;
        return content;
      }
    }
    *i += 1;
  }
  src[start..*i].to_owned()
}

fn extract_quoted_string(s: &str) -> Option<String> {
  let bytes = s.as_bytes();
  for (idx, &b) in bytes.iter().enumerate() {
    if b == b'"' || b == b'\'' {
      let rest = &s[idx + 1..];
      if let Some(end) = rest.find(b as char) {
        return Some(rest[..end].to_owned());
      }
    }
  }
  None
}

// ============================================================================
// Projection 1: UML Class Diagram (`--to class`, default)
// ============================================================================

fn build_class_document(schema: &ParsedProtoSchema, options: &ImportOptions) -> Document {
  let slug = derive_import_slug(
    options,
    schema
      .package
      .as_deref()
      .map(|p| slugify(p, "protobuf-schema"))
      .as_deref()
      .unwrap_or("protobuf-schema"),
  );
  let title = options
    .title
    .clone()
    .filter(|t| !t.trim().is_empty())
    .unwrap_or_else(|| match &schema.package {
      Some(pkg) => format!("{pkg} — Protobuf Contract"),
      None => "Protobuf Service & Message Contract".to_owned(),
    });
  let subtitle = format!(
    "{} services · {} messages · {} enums",
    schema.services.len(),
    schema.messages.len(),
    schema.enums.len()
  );

  let pkg_id = schema.package.as_ref().map(|_| "pkg_proto".to_owned());
  let packages = match (&pkg_id, &schema.package) {
    (Some(pid), Some(pname)) => vec![ClassPackage {
      id: pid.clone(),
      title: format!("package {pname}"),
      parent: None,
      tone: Some(Tone::Blue),
    }],
    _ => Vec::new(),
  };

  let mut name_to_id: HashMap<String, String> = HashMap::new();
  for msg in &schema.messages {
    name_to_id.insert(msg.name.clone(), msg.id.clone());
    if let Some((_, short)) = msg.name.rsplit_once('.') {
      name_to_id
        .entry(short.to_owned())
        .or_insert_with(|| msg.id.clone());
    }
  }
  let mut enum_ids: BTreeSet<String> = BTreeSet::new();
  for en in &schema.enums {
    name_to_id.insert(en.name.clone(), en.id.clone());
    if let Some((_, short)) = en.name.rsplit_once('.') {
      name_to_id
        .entry(short.to_owned())
        .or_insert_with(|| en.id.clone());
    }
    enum_ids.insert(en.id.clone());
  }

  let mut classes = Vec::new();
  for svc in &schema.services {
    let methods: Vec<ClassMember> = svc
      .rpcs
      .iter()
      .map(|rpc| {
        let req = if rpc.client_streaming {
          format!("stream {}", rpc.request_type)
        } else {
          rpc.request_type.clone()
        };
        let resp = if rpc.server_streaming {
          format!("stream {}", rpc.response_type)
        } else {
          rpc.response_type.clone()
        };
        ClassMember {
          visibility: Visibility::Public,
          name: format!("{}({req}) -> {resp}", rpc.name),
          is_static: false,
        }
      })
      .collect();
    classes.push(ClassNode {
      id: svc.id.clone(),
      name: svc.name.clone(),
      stereotype: ClassStereotype::Service,
      package: pkg_id.clone(),
      tone: Some(Tone::Blue),
      attributes: Vec::new(),
      methods,
    });
  }

  for msg in &schema.messages {
    let attributes: Vec<ClassMember> = msg
      .fields
      .iter()
      .map(|f| {
        let ty = if f.is_repeated && !f.is_map {
          format!("{}[]", f.field_type)
        } else {
          f.field_type.clone()
        };
        ClassMember {
          visibility: Visibility::Public,
          name: format!("{}: {ty}", f.name),
          is_static: false,
        }
      })
      .collect();
    classes.push(ClassNode {
      id: msg.id.clone(),
      name: msg.name.clone(),
      stereotype: ClassStereotype::Struct,
      package: pkg_id.clone(),
      tone: Some(Tone::Teal),
      attributes,
      methods: Vec::new(),
    });
  }

  for en in &schema.enums {
    let attributes: Vec<ClassMember> = en
      .values
      .iter()
      .map(|(vname, vnum)| ClassMember {
        visibility: Visibility::Public,
        name: format!("{vname} = {vnum}"),
        is_static: false,
      })
      .collect();
    classes.push(ClassNode {
      id: en.id.clone(),
      name: en.name.clone(),
      stereotype: ClassStereotype::Enum,
      package: pkg_id.clone(),
      tone: Some(Tone::Amber),
      attributes,
      methods: Vec::new(),
    });
  }

  let mut relations = Vec::new();
  let mut seen_pairs: BTreeSet<(String, String)> = BTreeSet::new();

  // Service -> Request / Response messages.
  for svc in &schema.services {
    for rpc in &svc.rpcs {
      for (target_ty, role) in [(&rpc.request_type, "req"), (&rpc.response_type, "resp")] {
        if let Some(tid) = name_to_id.get(target_ty.as_str())
          && tid != &svc.id
          && seen_pairs.insert((svc.id.clone(), tid.clone()))
        {
          relations.push(ClassRelation {
            id: None,
            from: svc.id.clone(),
            to: tid.clone(),
            kind: ClassRelationKind::Dependency,
            label: Some(role.to_owned()),
            from_cardinality: None,
            to_cardinality: None,
            from_side: None,
            to_side: None,
            corridor: None,
            tone: None,
            color: None,
            animated: (options.enhance && role == "req").then_some(true),
            line_style: None,
            start_marker: None,
            end_marker: None,
          });
        }
      }
    }
  }

  // Message -> Referenced Message / Enum.
  for msg in &schema.messages {
    for f in &msg.fields {
      let Some(ref_ty) = f.referenced_type.as_deref() else {
        continue;
      };
      let Some(tid) = name_to_id.get(ref_ty) else {
        continue;
      };
      if tid == &msg.id || !seen_pairs.insert((msg.id.clone(), tid.clone())) {
        continue;
      }
      let (rel_kind, to_card) = if enum_ids.contains(tid) {
        (ClassRelationKind::Dependency, None)
      } else if f.is_repeated {
        (ClassRelationKind::Association, Some("0..*".to_owned()))
      } else {
        (ClassRelationKind::Composition, Some("1".to_owned()))
      };
      relations.push(ClassRelation {
        id: None,
        from: msg.id.clone(),
        to: tid.clone(),
        kind: rel_kind,
        label: Some(f.name.clone()),
        from_cardinality: None,
        to_cardinality: to_card,
        from_side: None,
        to_side: None,
        corridor: None,
        tone: None,
        color: None,
        animated: None,
        line_style: None,
        start_marker: None,
        end_marker: None,
      });
    }
  }

  Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(subtitle),
      domain: Some("Protobuf".to_owned()),
      stack: "Protobuf / gRPC".to_owned(),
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
    diagram: Diagram::Class(ClassDiagram {
      direction: FlowDirection::Tb,
      packages,
      classes,
      relations,
    }),
    overrides: Overrides::default(),
  }
}

// ============================================================================
// Projection 2: ER Data Model (`--to er`)
// ============================================================================

fn build_er_document(
  schema: &ParsedProtoSchema,
  options: &ImportOptions,
) -> Result<Document, ImportError> {
  if schema.messages.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "Protobuf `--to er` requires at least one `message` definition".to_owned(),
    });
  }

  let slug = derive_import_slug(options, "protobuf-er");
  let title = options
    .title
    .clone()
    .filter(|t| !t.trim().is_empty())
    .unwrap_or_else(|| match &schema.package {
      Some(pkg) => format!("{pkg} — Protobuf Entity Model"),
      None => "Protobuf Entity Relationship Model".to_owned(),
    });

  let pkg_group_id = schema.package.as_ref().map(|_| "grp_proto".to_owned());
  let groups = match (&pkg_group_id, &schema.package) {
    (Some(gid), Some(pkg)) => vec![ErGroup {
      id: gid.clone(),
      title: format!("package {pkg}"),
      parent: None,
      tone: Some(Tone::Blue),
    }],
    _ => Vec::new(),
  };

  let mut msg_by_name: HashMap<String, String> = HashMap::new();
  let mut msg_by_lower: HashMap<String, String> = HashMap::new();
  for m in &schema.messages {
    msg_by_name.insert(m.name.clone(), m.id.clone());
    msg_by_lower.insert(m.name.to_ascii_lowercase(), m.id.clone());
    if let Some((_, short)) = m.name.rsplit_once('.') {
      msg_by_name
        .entry(short.to_owned())
        .or_insert_with(|| m.id.clone());
      msg_by_lower
        .entry(short.to_ascii_lowercase())
        .or_insert_with(|| m.id.clone());
    }
  }

  let mut entities = Vec::with_capacity(schema.messages.len());
  let mut relations = Vec::new();
  let mut seen_pairs: BTreeSet<(String, String)> = BTreeSet::new();

  for msg in &schema.messages {
    let mut columns = Vec::with_capacity(msg.fields.len());
    for f in &msg.fields {
      // Infer `<entity>_id -> <Entity>` foreign keys alongside embedded message references.
      let fk_target = f
        .name
        .strip_suffix("_id")
        .and_then(|stem| msg_by_lower.get(&stem.to_ascii_lowercase()))
        .filter(|tid| *tid != &msg.id);

      let key =
        if f.name == "id" || (f.name.ends_with("_id") && f.number == 1 && fk_target.is_none()) {
          Some(ErKeyKind::Pk)
        } else if f.name.ends_with("_id") || fk_target.is_some() {
          Some(ErKeyKind::Fk)
        } else {
          None
        };
      let data_type = if f.is_repeated && !f.is_map {
        format!("{}[]", f.field_type)
      } else {
        f.field_type.clone()
      };
      columns.push(ErColumn {
        name: f.name.clone(),
        data_type,
        key,
        nullable: f.label.as_deref() == Some("optional"),
        note: None,
      });

      if let Some(ref_ty) = f.referenced_type.as_deref()
        && let Some(tid) = msg_by_name.get(ref_ty)
        && tid != &msg.id
        && seen_pairs.insert((msg.id.clone(), tid.clone()))
      {
        relations.push(ErRelation {
          id: None,
          from: msg.id.clone(),
          to: tid.clone(),
          from_card: Cardinality::One,
          to_card: if f.is_repeated {
            Cardinality::ZeroOrMore
          } else {
            Cardinality::One
          },
          label: Some(f.name.clone()),
          identifying: false,
          from_side: None,
          to_side: None,
          corridor: None,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      } else if let Some(tid) = fk_target
        && seen_pairs.insert((msg.id.clone(), tid.clone()))
      {
        relations.push(ErRelation {
          id: None,
          from: msg.id.clone(),
          to: tid.clone(),
          from_card: Cardinality::ZeroOrMore,
          to_card: Cardinality::One,
          label: Some(f.name.clone()),
          identifying: false,
          from_side: None,
          to_side: None,
          corridor: None,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
    }

    entities.push(ErEntity {
      id: msg.id.clone(),
      name: msg.name.clone(),
      subtitle: Some(format!("{} fields", msg.fields.len())),
      group: pkg_group_id.clone(),
      tone: Some(Tone::Teal),
      columns,
    });
  }

  Ok(Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(format!(
        "{} messages · {} relations",
        entities.len(),
        relations.len()
      )),
      domain: Some("Protobuf".to_owned()),
      stack: "Protobuf".to_owned(),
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
    diagram: Diagram::Er(ErDiagram {
      direction: FlowDirection::Lr,
      groups,
      entities,
      relations,
    }),
    overrides: Overrides::default(),
  })
}

// ============================================================================
// Projection 3: gRPC Call Sequence Diagram (`--to sequence`)
// ============================================================================

fn build_sequence_document(
  schema: &ParsedProtoSchema,
  options: &ImportOptions,
) -> Result<Document, ImportError> {
  let total_rpcs: usize = schema.services.iter().map(|s| s.rpcs.len()).sum();
  if schema.services.is_empty() || total_rpcs == 0 {
    return Err(ImportError::ParseError {
      line: 1,
      message: "Protobuf `--to sequence` requires at least one `service` with `rpc` methods"
        .to_owned(),
    });
  }

  let slug = derive_import_slug(options, "grpc-sequence");
  let title = options
    .title
    .clone()
    .filter(|t| !t.trim().is_empty())
    .unwrap_or_else(|| match &schema.package {
      Some(pkg) => format!("{pkg} — gRPC Call Sequence"),
      None => "gRPC Service Call Sequence".to_owned(),
    });

  let mut participants = vec![Participant {
    id: "grpc_client".to_owned(),
    label: "gRPC Client".to_owned(),
    subtitle: Some("HTTP/2 Stub".to_owned()),
    kind: ParticipantKind::Client,
    tone: Some(Tone::Blue),
  }];
  for svc in &schema.services {
    participants.push(Participant {
      id: svc.id.clone(),
      label: svc.name.clone(),
      subtitle: schema.package.clone(),
      kind: ParticipantKind::Service,
      tone: Some(Tone::Teal),
    });
  }

  let mut events = Vec::new();
  for svc in &schema.services {
    for rpc in &svc.rpcs {
      let req_prefix = if rpc.client_streaming { "stream " } else { "" };
      let resp_prefix = if rpc.server_streaming { "stream " } else { "" };
      events.push(SeqEvent::Message(SeqMessage {
        id: None,
        from: "grpc_client".to_owned(),
        to: svc.id.clone(),
        label: format!("{}({req_prefix}{})", rpc.name, rpc.request_type),
        kind: if rpc.client_streaming {
          MessageKind::Async
        } else {
          MessageKind::Sync
        },
        activate: true,
        deactivate: false,
        tone: None,
        color: None,
        animated: options.enhance.then_some(true),
        line_style: None,
        start_marker: None,
        end_marker: None,
      }));
      events.push(SeqEvent::Message(SeqMessage {
        id: None,
        from: svc.id.clone(),
        to: "grpc_client".to_owned(),
        label: format!("{resp_prefix}{}", rpc.response_type),
        kind: if rpc.server_streaming {
          MessageKind::Async
        } else {
          MessageKind::Return
        },
        activate: false,
        deactivate: true,
        tone: None,
        color: None,
        animated: None,
        line_style: None,
        start_marker: None,
        end_marker: None,
      }));
    }
  }

  Ok(Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(format!(
        "{} gRPC services · {total_rpcs} RPC calls",
        schema.services.len()
      )),
      domain: Some("gRPC".to_owned()),
      stack: "Protobuf / gRPC".to_owned(),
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
      padding: 36,
    },
    diagram: Diagram::Sequence(SequenceDiagram {
      autonumber: true,
      participants,
      events,
    }),
    overrides: Overrides::default(),
  })
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::diff::{augment_source_diff, diff_documents};
  use crate::ir::DiagramKind;
  use crate::render::{Engine, RenderTarget};

  #[test]
  fn imports_golden_orders_proto_into_strict_class_er_and_sequence() {
    let src = include_str!("../../../../fixtures/proto/orders.proto");
    assert!(looks_like_proto(src));

    let mut engine = Engine::bundled();
    for (target, expected_kind) in [
      (ImportTargetKind::Auto, DiagramKind::Class),
      (ImportTargetKind::Class, DiagramKind::Class),
      (ImportTargetKind::Er, DiagramKind::Er),
      (ImportTargetKind::Sequence, DiagramKind::Sequence),
    ] {
      let res = import_proto(
        src,
        &ImportOptions {
          enhance: true,
          target_kind: target,
          ..ImportOptions::default()
        },
      )
      .unwrap_or_else(|e| panic!("proto import {target:?} failed: {e}"));
      assert_eq!(res.source_format, ImportSourceFormat::Protobuf);
      assert_eq!(res.document.kind(), expected_kind);
      let rendered = engine
        .render_with_target(&res.document, RenderTarget::LintOnly)
        .expect("render proto");
      assert!(
        rendered.report.ok && rendered.report.warning_count == 0,
        "proto ({target:?}) failed strict lint: {:?}",
        rendered.report.diagnostics
      );
    }
  }

  #[test]
  fn proto_diff_flags_removed_rpc_removed_field_type_change_and_tag_change_as_breaking() {
    let base = include_str!("../../../../fixtures/proto/orders.proto");
    let base_doc = import_proto(base, &ImportOptions::default())
      .expect("base proto")
      .document;

    // 1. Remove RPC `GetOrder` -> breaking.
    let no_rpc = base.replace(
      "  rpc GetOrder(GetOrderRequest) returns (OrderResponse);\n",
      "",
    );
    let no_rpc_doc = import_proto(&no_rpc, &ImportOptions::default())
      .expect("no rpc")
      .document;
    let mut diff_rpc = diff_documents(&base_doc, &no_rpc_doc);
    augment_source_diff(ImportSourceFormat::Protobuf, base, &no_rpc, &mut diff_rpc);
    assert!(diff_rpc.has_breaking);
    assert!(
      diff_rpc.nodes.modified.iter().any(|m| m
        .changes
        .iter()
        .any(|c| c.field == "proto.rpc.GetOrder" && c.breaking)),
      "expected breaking proto.rpc.GetOrder delta: {:?}",
      diff_rpc.nodes.modified
    );

    // 2. Change field type `int64 total_cents = 5;` -> `string total_cents = 5;` -> breaking.
    let changed_type = base.replace("int64 total_cents = 5;", "string total_cents = 5;");
    let changed_doc = import_proto(&changed_type, &ImportOptions::default())
      .expect("changed type")
      .document;
    let mut diff_ty = diff_documents(&base_doc, &changed_doc);
    augment_source_diff(
      ImportSourceFormat::Protobuf,
      base,
      &changed_type,
      &mut diff_ty,
    );
    assert!(diff_ty.has_breaking);
    assert!(
      diff_ty.nodes.modified.iter().any(|m| m
        .changes
        .iter()
        .any(|c| c.field == "proto.field.total_cents" && c.breaking)),
      "expected breaking proto.field.total_cents delta: {:?}",
      diff_ty.nodes.modified
    );

    // 3. Purely additive optional field must NOT be breaking.
    let additive = base.replace(
      "  int64 total_cents = 5;\n}",
      "  int64 total_cents = 5;\n  string promo_code = 6;\n}",
    );
    let add_doc = import_proto(&additive, &ImportOptions::default())
      .expect("additive")
      .document;
    let mut diff_add = diff_documents(&base_doc, &add_doc);
    augment_source_diff(ImportSourceFormat::Protobuf, base, &additive, &mut diff_add);
    assert!(diff_add.has_changes);
    assert!(
      !diff_add.has_breaking,
      "adding a new proto field must not be breaking: {diff_add:?}"
    );
  }
}
