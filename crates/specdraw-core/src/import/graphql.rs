//! Zero-dependency deterministic GraphQL SDL (`.graphql` / `.gql`) importer
//! producing canonical UML [`ClassDiagram`] (default / `--to class`), [`ErDiagram`]
//! (`--to er`), or root operation [`SequenceDiagram`] (`--to sequence`).
//!
//! Parses `type`, `interface`, `union`, `input`, `enum`, `extend type`, and root
//! `Query` / `Mutation` / `Subscription` definitions while stripping `#` comments,
//! `"""..."""` block descriptions, and `@directive(...)` annotations. Also extracts
//! normalized schema contracts for breaking-change detection in `specdraw diff`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::ir::{
  CanvasConfig, Cardinality, ClassDiagram, ClassMember, ClassNode, ClassRelation,
  ClassRelationKind, ClassStereotype, Diagram, Document, ErColumn, ErDiagram, ErEntity, ErKeyKind,
  ErRelation, FlowDirection, MessageKind, Meta, Overrides, Participant, ParticipantKind, SeqEvent,
  SeqMessage, SequenceDiagram, ThemeConfig, Tone, Visibility, default_ir_version,
};

use super::mermaid::sanitize_id;
use super::{
  ImportError, ImportOptions, ImportResult, ImportSourceFormat, ImportTargetKind, ImportWarning,
  derive_import_slug,
};

const GRAPHQL_BUILTIN_SCALARS: &[&str] = &["ID", "String", "Int", "Float", "Boolean"];

// ============================================================================
// Public Entry Point & Contract Extraction for Breaking Diffs
// ============================================================================

/// Imports a GraphQL SDL schema (`.graphql` / `.gql`) into a canonical
/// [`ClassDiagram`] (default / `--to class`), [`ErDiagram`] (`--to er`), or
/// [`SequenceDiagram`] (`--to sequence`).
pub fn import_graphql(input: &str, options: &ImportOptions) -> Result<ImportResult, ImportError> {
  if input.trim().is_empty() {
    return Err(ImportError::EmptyInput);
  }

  let target = match options.target_kind {
    ImportTargetKind::Auto | ImportTargetKind::Class => GraphQlTarget::Class,
    ImportTargetKind::Er => GraphQlTarget::Er,
    ImportTargetKind::Sequence => GraphQlTarget::Sequence,
    other => {
      return Err(ImportError::ParseError {
        line: 1,
        message: format!(
          "target kind '{}' is not supported for 'graphql' input (expected 'auto', 'class', 'er', or 'sequence')",
          other.as_str()
        ),
      });
    }
  };

  let mut warnings = Vec::new();
  let schema = parse_graphql_schema(input, &mut warnings)?;

  let document = match target {
    GraphQlTarget::Class => build_class_document(&schema, options),
    GraphQlTarget::Er => build_er_document(&schema, options)?,
    GraphQlTarget::Sequence => build_sequence_document(&schema, options)?,
  };

  Ok(ImportResult {
    document,
    source_format: ImportSourceFormat::GraphQl,
    source_kind: "graphql_sdl".to_owned(),
    warnings,
  })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GraphQlTarget {
  Class,
  Er,
  Sequence,
}

/// Normalized contract snapshot for a single GraphQL type/interface/input/enum/union.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GraphQlTypeContract {
  pub node_id: String,
  pub label: String,
  pub is_input: bool,
  pub kind: &'static str, // "field" | "enum" | "union"
  /// Member name -> `(signature, is_required_without_default)`.
  pub members: BTreeMap<String, (String, bool)>,
}

/// Extracts normalized GraphQL type contracts keyed by deterministic entity ID
/// so `specdraw diff` and `specdraw diff --git` detect removed fields, type
/// changes, removed enum/union members, and added required input fields.
pub(crate) fn extract_graphql_contracts(
  input: &str,
) -> Result<BTreeMap<String, GraphQlTypeContract>, ImportError> {
  let mut warnings = Vec::new();
  let schema = parse_graphql_schema(input, &mut warnings)?;
  let mut out = BTreeMap::new();

  for ty in &schema.objects {
    let mut members = BTreeMap::new();
    for f in &ty.fields {
      let sig = if f.args.is_empty() {
        f.raw_type.clone()
      } else {
        format!("({}) -> {}", f.args, f.raw_type)
      };
      let req_input = ty.kind == GqlObjKind::Input && f.is_non_null && !f.has_default;
      members.insert(f.name.clone(), (sig, req_input));
    }
    out.insert(
      ty.id.clone(),
      GraphQlTypeContract {
        node_id: ty.id.clone(),
        label: ty.name.clone(),
        is_input: ty.kind == GqlObjKind::Input,
        kind: "field",
        members,
      },
    );
  }

  for en in &schema.enums {
    let mut members = BTreeMap::new();
    for v in &en.values {
      members.insert(v.clone(), (v.clone(), false));
    }
    out.insert(
      en.id.clone(),
      GraphQlTypeContract {
        node_id: en.id.clone(),
        label: en.name.clone(),
        is_input: false,
        kind: "enum",
        members,
      },
    );
  }

  for un in &schema.unions {
    let mut members = BTreeMap::new();
    for m in &un.members {
      members.insert(m.clone(), (m.clone(), false));
    }
    out.insert(
      un.id.clone(),
      GraphQlTypeContract {
        node_id: un.id.clone(),
        label: un.name.clone(),
        is_input: false,
        kind: "union",
        members,
      },
    );
  }

  Ok(out)
}

/// Returns `true` when `input` carries strong GraphQL SDL signals (`type`/`interface`/
/// `input`/`union`/`schema` + `field: Type` syntax).
#[must_use]
pub fn looks_like_graphql(input: &str) -> bool {
  let cleaned = strip_graphql_trivia(input);
  let mut has_gql_decl = false;
  let mut has_gql_field_or_union = false;

  for raw in cleaned.lines() {
    let line = raw.trim();
    if line.is_empty() {
      continue;
    }
    let normalized = line.strip_prefix("extend ").unwrap_or(line).trim_start();
    if (normalized.starts_with("type ")
      || normalized.starts_with("interface ")
      || normalized.starts_with("input ")
      || normalized.starts_with("schema "))
      && normalized.contains('{')
    {
      has_gql_decl = true;
    }
    if normalized.starts_with("union ") && normalized.contains('=') {
      has_gql_decl = true;
      has_gql_field_or_union = true;
    }
    if let Some(rest_raw) = normalized.strip_prefix("scalar ") {
      let rest = rest_raw.trim();
      if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        has_gql_decl = true;
      }
    }
    let field_region = line.rsplit('{').next().unwrap_or(line).trim();
    if let Some((lhs, rhs)) = field_region.split_once(':') {
      let lhs_t = lhs.trim();
      let rhs_t = rhs.trim();
      let field_head = lhs_t.split('(').next().unwrap_or(lhs_t).trim();
      let is_ident = !field_head.is_empty()
        && field_head
          .bytes()
          .all(|b| b.is_ascii_alphanumeric() || b == b'_');
      let rhs_first = rhs_t.trim_start_matches('[');
      let is_type_like = rhs_first
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_uppercase())
        && !rhs_t.ends_with(';');
      if is_ident && is_type_like {
        has_gql_field_or_union = true;
      }
    }
  }

  has_gql_decl && has_gql_field_or_union
}

// ============================================================================
// GraphQL SDL AST & Zero-Dependency Parser
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GqlObjKind {
  RootOperation, // Query / Mutation / Subscription
  Object,
  Interface,
  Input,
}

#[derive(Debug, Clone)]
struct GqlField {
  name: String,
  args: String,
  raw_type: String,
  base_type: String,
  is_list: bool,
  is_non_null: bool,
  has_default: bool,
}

#[derive(Debug, Clone)]
struct GqlObject {
  id: String,
  name: String,
  kind: GqlObjKind,
  implements: Vec<String>,
  fields: Vec<GqlField>,
}

#[derive(Debug, Clone)]
struct GqlEnum {
  id: String,
  name: String,
  values: Vec<String>,
}

#[derive(Debug, Clone)]
struct GqlUnion {
  id: String,
  name: String,
  members: Vec<String>,
}

#[derive(Debug, Default)]
struct ParsedGraphQlSchema {
  scalars: BTreeSet<String>,
  objects: Vec<GqlObject>,
  enums: Vec<GqlEnum>,
  unions: Vec<GqlUnion>,
}

fn parse_graphql_schema(
  input: &str,
  _warnings: &mut Vec<ImportWarning>,
) -> Result<ParsedGraphQlSchema, ImportError> {
  let cleaned = strip_graphql_trivia(input);
  let bytes = cleaned.as_bytes();
  let mut schema = ParsedGraphQlSchema::default();
  let mut used_ids: BTreeSet<String> = BTreeSet::new();
  let mut id_seq = 0usize;
  let mut obj_index_by_name: HashMap<String, usize> = HashMap::new();

  let mut i = 0usize;
  let mut line = 1usize;

  while i < bytes.len() {
    skip_ws_comma(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }
    let start_line = line;
    let mut kw = read_word(&cleaned, &mut i);
    let is_extend = kw == "extend";
    if is_extend {
      skip_ws_comma(bytes, &mut i, &mut line);
      kw = read_word(&cleaned, &mut i);
    }

    match kw {
      "scalar" => {
        skip_ws_comma(bytes, &mut i, &mut line);
        let name = read_word(&cleaned, &mut i);
        if !name.is_empty() {
          schema.scalars.insert(name.to_owned());
        }
        skip_directives(&cleaned, &mut i, &mut line);
      }
      "schema" => {
        skip_directives(&cleaned, &mut i, &mut line);
        let _ = read_brace_block(&cleaned, &mut i, &mut line, start_line)?;
      }
      "directive" => {
        skip_until_newline(&cleaned, &mut i, &mut line);
      }
      "type" | "interface" | "input" => {
        skip_ws_comma(bytes, &mut i, &mut line);
        let name = read_word(&cleaned, &mut i).to_owned();
        if name.is_empty() {
          return Err(ImportError::ParseError {
            line: start_line,
            message: format!("expected type name after `{kw}`"),
          });
        }
        let mut implements = Vec::new();
        loop {
          skip_ws_comma(bytes, &mut i, &mut line);
          if cleaned[i..].starts_with("implements")
            && cleaned[i + "implements".len()..]
              .chars()
              .next()
              .is_some_and(|c| c.is_whitespace() || c == '&')
          {
            i += "implements".len();
            loop {
              skip_ws_comma(bytes, &mut i, &mut line);
              if i < bytes.len() && bytes[i] == b'&' {
                i += 1;
                skip_ws_comma(bytes, &mut i, &mut line);
              }
              if i >= bytes.len() || bytes[i] == b'{' || bytes[i] == b'@' {
                break;
              }
              let iface = read_word(&cleaned, &mut i);
              if iface.is_empty() {
                break;
              }
              implements.push(iface.to_owned());
              skip_ws_comma(bytes, &mut i, &mut line);
              if i < bytes.len() && bytes[i] == b'&' {
                i += 1;
                continue;
              }
              break;
            }
          } else if i < bytes.len() && bytes[i] == b'@' {
            skip_directives(&cleaned, &mut i, &mut line);
          } else {
            break;
          }
        }
        let body = read_brace_block(&cleaned, &mut i, &mut line, start_line)?;
        let fields = parse_object_fields(&body);
        let kind = match kw {
          "interface" => GqlObjKind::Interface,
          "input" => GqlObjKind::Input,
          _ if matches!(name.as_str(), "Query" | "Mutation" | "Subscription") => {
            GqlObjKind::RootOperation
          }
          _ => GqlObjKind::Object,
        };

        if let Some(&idx) = obj_index_by_name.get(&name) {
          let existing = &mut schema.objects[idx];
          for imp in implements {
            if !existing.implements.contains(&imp) {
              existing.implements.push(imp);
            }
          }
          existing.fields.extend(fields);
        } else {
          let id = alloc_gql_id(
            match kind {
              GqlObjKind::RootOperation => "root",
              GqlObjKind::Interface => "iface",
              GqlObjKind::Input => "input",
              GqlObjKind::Object => "type",
            },
            &name,
            &mut used_ids,
            &mut id_seq,
          );
          obj_index_by_name.insert(name.clone(), schema.objects.len());
          schema.objects.push(GqlObject {
            id,
            name,
            kind,
            implements,
            fields,
          });
        }
      }
      "enum" => {
        skip_ws_comma(bytes, &mut i, &mut line);
        let name = read_word(&cleaned, &mut i).to_owned();
        if name.is_empty() {
          return Err(ImportError::ParseError {
            line: start_line,
            message: "expected enum name after `enum`".to_owned(),
          });
        }
        skip_directives(&cleaned, &mut i, &mut line);
        let body = read_brace_block(&cleaned, &mut i, &mut line, start_line)?;
        let values = parse_enum_values(&body);
        let id = alloc_gql_id("enum", &name, &mut used_ids, &mut id_seq);
        schema.enums.push(GqlEnum { id, name, values });
      }
      "union" => {
        skip_ws_comma(bytes, &mut i, &mut line);
        let name = read_word(&cleaned, &mut i).to_owned();
        if name.is_empty() {
          return Err(ImportError::ParseError {
            line: start_line,
            message: "expected union name after `union`".to_owned(),
          });
        }
        skip_directives(&cleaned, &mut i, &mut line);
        skip_ws_comma(bytes, &mut i, &mut line);
        if i < bytes.len() && bytes[i] == b'=' {
          i += 1;
        }
        let mut members = Vec::new();
        loop {
          skip_ws_comma(bytes, &mut i, &mut line);
          if i < bytes.len() && bytes[i] == b'|' {
            i += 1;
            skip_ws_comma(bytes, &mut i, &mut line);
          }
          let member = read_word(&cleaned, &mut i);
          if member.is_empty() {
            break;
          }
          members.push(member.to_owned());
          let save_i = i;
          let save_line = line;
          skip_ws_comma(bytes, &mut i, &mut line);
          if i < bytes.len() && bytes[i] == b'|' {
            i += 1;
            continue;
          }
          i = save_i;
          line = save_line;
          break;
        }
        let id = alloc_gql_id("union", &name, &mut used_ids, &mut id_seq);
        schema.unions.push(GqlUnion { id, name, members });
      }
      _ => {
        if i < bytes.len() {
          i += 1;
        }
      }
    }
  }

  if schema.objects.is_empty() && schema.enums.is_empty() && schema.unions.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message:
        "GraphQL schema contains no `type`, `interface`, `input`, `enum`, or `union` definitions"
          .to_owned(),
    });
  }

  Ok(schema)
}

fn alloc_gql_id(prefix: &str, name: &str, used: &mut BTreeSet<String>, seq: &mut usize) -> String {
  let clean = sanitize_id(name, "type", seq)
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

fn parse_object_fields(body: &str) -> Vec<GqlField> {
  let bytes = body.as_bytes();
  let mut i = 0usize;
  let mut line = 1usize;
  let mut fields = Vec::new();

  while i < bytes.len() {
    skip_ws_comma(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }
    if bytes[i] == b'@' {
      skip_directives(body, &mut i, &mut line);
      continue;
    }
    let name = read_word(body, &mut i).to_owned();
    if name.is_empty() {
      i += 1;
      continue;
    }
    skip_ws_comma(bytes, &mut i, &mut line);
    let args = if i < bytes.len() && bytes[i] == b'(' {
      read_balanced(body, &mut i, &mut line, b'(', b')')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
    } else {
      String::new()
    };
    skip_ws_comma(bytes, &mut i, &mut line);
    if i >= bytes.len() || bytes[i] != b':' {
      skip_until_newline(body, &mut i, &mut line);
      continue;
    }
    i += 1; // skip ':'
    skip_ws_comma(bytes, &mut i, &mut line);
    let raw_type = read_graphql_type(body, &mut i);
    if raw_type.is_empty() {
      continue;
    }

    // Optional `= defaultValue` (valid on `input` fields).
    let mut has_default = false;
    skip_ws_comma(bytes, &mut i, &mut line);
    if i < bytes.len() && bytes[i] == b'=' {
      has_default = true;
      i += 1;
      skip_default_value(body, &mut i, &mut line);
    }
    skip_directives(body, &mut i, &mut line);

    let (base_type, is_list, is_non_null) = analyze_graphql_type(&raw_type);
    fields.push(GqlField {
      name,
      args,
      raw_type,
      base_type,
      is_list,
      is_non_null,
      has_default,
    });
  }

  fields
}

fn parse_enum_values(body: &str) -> Vec<String> {
  let bytes = body.as_bytes();
  let mut i = 0usize;
  let mut line = 1usize;
  let mut values = Vec::new();
  while i < bytes.len() {
    skip_ws_comma(bytes, &mut i, &mut line);
    if i >= bytes.len() {
      break;
    }
    if bytes[i] == b'@' {
      skip_directives(body, &mut i, &mut line);
      continue;
    }
    let val = read_word(body, &mut i);
    if !val.is_empty() {
      values.push(val.to_owned());
      skip_directives(body, &mut i, &mut line);
    } else {
      i += 1;
    }
  }
  values
}

fn read_graphql_type(src: &str, i: &mut usize) -> String {
  let bytes = src.as_bytes();
  let start = *i;
  let mut bracket_depth = 0usize;
  while *i < bytes.len() {
    let b = bytes[*i];
    if b == b'[' {
      bracket_depth += 1;
      *i += 1;
    } else if b == b']' {
      bracket_depth = bracket_depth.saturating_sub(1);
      *i += 1;
    } else if b == b'!'
      || b.is_ascii_alphanumeric()
      || b == b'_'
      || (bracket_depth > 0 && b.is_ascii_whitespace())
    {
      *i += 1;
    } else {
      break;
    }
  }
  src[start..*i]
    .chars()
    .filter(|c| !c.is_whitespace())
    .collect()
}

fn analyze_graphql_type(raw: &str) -> (String, bool, bool) {
  let is_non_null = raw.ends_with('!');
  let is_list = raw.contains('[');
  let base: String = raw
    .chars()
    .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
    .collect();
  (base, is_list, is_non_null)
}

/// Strips `#` comments and `"""..."""` / `"..."` description blocks while keeping
/// newline counts intact (and preserving string literals inside `= "..."` defaults).
fn strip_graphql_trivia(input: &str) -> String {
  let bytes = input.as_bytes();
  let mut out = String::with_capacity(input.len());
  let mut i = 0usize;

  while i < bytes.len() {
    // Triple-quoted block string `"""..."""` (GraphQL description).
    if bytes[i] == b'"' && i + 2 < bytes.len() && bytes[i + 1] == b'"' && bytes[i + 2] == b'"' {
      i += 3;
      while i < bytes.len() {
        if bytes[i] == b'\\'
          && i + 3 < bytes.len()
          && bytes[i + 1] == b'"'
          && bytes[i + 2] == b'"'
          && bytes[i + 3] == b'"'
        {
          i += 4;
          continue;
        }
        if bytes[i] == b'"' && i + 2 < bytes.len() && bytes[i + 1] == b'"' && bytes[i + 2] == b'"' {
          i += 3;
          break;
        }
        if bytes[i] == b'\n' {
          out.push('\n');
        }
        i += 1;
      }
      out.push(' ');
      continue;
    }
    // Single-line `#` comment.
    if bytes[i] == b'#' {
      while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
      }
      continue;
    }
    // Quoted string literal: keep as opaque token so `= "default"` works without breaking.
    if bytes[i] == b'"' {
      let prev_non_ws = out.bytes().rev().find(|b| !b.is_ascii_whitespace());
      let is_value_literal = matches!(prev_non_ws, Some(b'=' | b':' | b'(' | b'[' | b','));
      if is_value_literal {
        out.push('"');
      }
      i += 1;
      let mut escaped = false;
      while i < bytes.len() {
        let b = bytes[i];
        i += 1;
        if is_value_literal {
          out.push(b as char);
        }
        if escaped {
          escaped = false;
        } else if b == b'\\' {
          escaped = true;
        } else if b == b'"' {
          break;
        }
      }
      if !is_value_literal {
        out.push(' ');
      }
      continue;
    }
    out.push(bytes[i] as char);
    i += 1;
  }
  out
}

fn skip_ws_comma(bytes: &[u8], i: &mut usize, line: &mut usize) {
  while *i < bytes.len() && (bytes[*i].is_ascii_whitespace() || bytes[*i] == b',') {
    if bytes[*i] == b'\n' {
      *line += 1;
    }
    *i += 1;
  }
}

fn read_word<'a>(src: &'a str, i: &mut usize) -> &'a str {
  let bytes = src.as_bytes();
  let start = *i;
  while *i < bytes.len() && (bytes[*i].is_ascii_alphanumeric() || bytes[*i] == b'_') {
    *i += 1;
  }
  &src[start..*i]
}

fn skip_directives(src: &str, i: &mut usize, line: &mut usize) {
  let bytes = src.as_bytes();
  loop {
    skip_ws_comma(bytes, i, line);
    if *i >= bytes.len() || bytes[*i] != b'@' {
      break;
    }
    *i += 1;
    let _ = read_word(src, i);
    skip_ws_comma(bytes, i, line);
    if *i < bytes.len() && bytes[*i] == b'(' {
      let _ = read_balanced(src, i, line, b'(', b')');
    }
  }
}

fn skip_default_value(src: &str, i: &mut usize, line: &mut usize) {
  let bytes = src.as_bytes();
  skip_ws_comma(bytes, i, line);
  if *i >= bytes.len() {
    return;
  }
  match bytes[*i] {
    b'[' => {
      let _ = read_balanced(src, i, line, b'[', b']');
    }
    b'{' => {
      let _ = read_balanced(src, i, line, b'{', b'}');
    }
    b'"' => {
      *i += 1;
      let mut escaped = false;
      while *i < bytes.len() {
        let b = bytes[*i];
        *i += 1;
        if escaped {
          escaped = false;
        } else if b == b'\\' {
          escaped = true;
        } else if b == b'"' {
          break;
        }
      }
    }
    _ => {
      while *i < bytes.len()
        && !bytes[*i].is_ascii_whitespace()
        && !matches!(bytes[*i], b',' | b')' | b'}' | b'@')
      {
        *i += 1;
      }
    }
  }
}

fn skip_until_newline(src: &str, i: &mut usize, line: &mut usize) {
  let bytes = src.as_bytes();
  while *i < bytes.len() {
    let b = bytes[*i];
    *i += 1;
    if b == b'\n' {
      *line += 1;
      break;
    }
  }
}

fn read_balanced(src: &str, i: &mut usize, line: &mut usize, open: u8, close: u8) -> String {
  let bytes = src.as_bytes();
  if *i >= bytes.len() || bytes[*i] != open {
    return String::new();
  }
  *i += 1;
  let start = *i;
  let mut depth = 1usize;
  let mut in_str = false;
  let mut escaped = false;
  while *i < bytes.len() && depth > 0 {
    let b = bytes[*i];
    if b == b'\n' {
      *line += 1;
    }
    if in_str {
      if escaped {
        escaped = false;
      } else if b == b'\\' {
        escaped = true;
      } else if b == b'"' {
        in_str = false;
      }
      *i += 1;
      continue;
    }
    if b == b'"' {
      in_str = true;
      *i += 1;
      continue;
    }
    if b == open {
      depth += 1;
    } else if b == close {
      depth -= 1;
      if depth == 0 {
        let inner = src[start..*i].to_owned();
        *i += 1;
        return inner;
      }
    }
    *i += 1;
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
  skip_ws_comma(bytes, i, line);
  if *i >= bytes.len() || bytes[*i] != b'{' {
    return Err(ImportError::ParseError {
      line: start_line,
      message: "expected `{` to open GraphQL block".to_owned(),
    });
  }
  Ok(read_balanced(src, i, line, b'{', b'}'))
}

// ============================================================================
// Projection 1: UML Class Diagram (`--to class`, default)
// ============================================================================

fn build_class_document(schema: &ParsedGraphQlSchema, options: &ImportOptions) -> Document {
  let slug = derive_import_slug(options, "graphql-schema");
  let title = options
    .title
    .clone()
    .filter(|t| !t.trim().is_empty())
    .unwrap_or_else(|| "GraphQL Schema Model".to_owned());
  let subtitle = format!(
    "{} types · {} enums · {} unions",
    schema.objects.len(),
    schema.enums.len(),
    schema.unions.len()
  );

  let mut name_to_id: HashMap<&str, String> = HashMap::new();
  let mut enum_ids: BTreeSet<String> = BTreeSet::new();
  for obj in &schema.objects {
    name_to_id.insert(obj.name.as_str(), obj.id.clone());
  }
  for en in &schema.enums {
    name_to_id.insert(en.name.as_str(), en.id.clone());
    enum_ids.insert(en.id.clone());
  }
  for un in &schema.unions {
    name_to_id.insert(un.name.as_str(), un.id.clone());
  }

  let mut classes = Vec::new();
  for obj in &schema.objects {
    let (stereotype, tone) = match obj.kind {
      GqlObjKind::RootOperation => (ClassStereotype::Service, Tone::Blue),
      GqlObjKind::Interface => (ClassStereotype::Interface, Tone::Purple),
      GqlObjKind::Input => (ClassStereotype::Struct, Tone::Slate),
      GqlObjKind::Object => (ClassStereotype::Class, Tone::Teal),
    };
    let mut attributes = Vec::new();
    let mut methods = Vec::new();
    for f in &obj.fields {
      let member = if !f.args.is_empty() || obj.kind == GqlObjKind::RootOperation {
        ClassMember {
          visibility: Visibility::Public,
          name: format!("{}({}): {}", f.name, f.args, f.raw_type),
          is_static: false,
        }
      } else {
        ClassMember {
          visibility: Visibility::Public,
          name: format!("{}: {}", f.name, f.raw_type),
          is_static: false,
        }
      };
      if obj.kind == GqlObjKind::RootOperation || !f.args.is_empty() {
        methods.push(member);
      } else {
        attributes.push(member);
      }
    }
    classes.push(ClassNode {
      id: obj.id.clone(),
      name: obj.name.clone(),
      stereotype,
      package: None,
      tone: Some(tone),
      attributes,
      methods,
    });
  }

  for en in &schema.enums {
    classes.push(ClassNode {
      id: en.id.clone(),
      name: en.name.clone(),
      stereotype: ClassStereotype::Enum,
      package: None,
      tone: Some(Tone::Amber),
      attributes: en
        .values
        .iter()
        .map(|v| ClassMember {
          visibility: Visibility::Public,
          name: v.clone(),
          is_static: false,
        })
        .collect(),
      methods: Vec::new(),
    });
  }

  for un in &schema.unions {
    classes.push(ClassNode {
      id: un.id.clone(),
      name: un.name.clone(),
      stereotype: ClassStereotype::Abstract,
      package: None,
      tone: Some(Tone::Purple),
      attributes: un
        .members
        .iter()
        .map(|m| ClassMember {
          visibility: Visibility::Public,
          name: format!("| {m}"),
          is_static: false,
        })
        .collect(),
      methods: Vec::new(),
    });
  }

  let mut relations = Vec::new();
  let mut seen_pairs: BTreeSet<(String, String)> = BTreeSet::new();

  for obj in &schema.objects {
    // `implements Interface` -> UML Realization.
    for iface in &obj.implements {
      if let Some(iid) = name_to_id.get(iface.as_str())
        && iid != &obj.id
        && seen_pairs.insert((obj.id.clone(), iid.clone()))
      {
        relations.push(ClassRelation {
          id: None,
          from: obj.id.clone(),
          to: iid.clone(),
          kind: ClassRelationKind::Realization,
          label: None,
          from_cardinality: None,
          to_cardinality: None,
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

    // Field references (skip built-in and custom scalars).
    for f in &obj.fields {
      if GRAPHQL_BUILTIN_SCALARS.contains(&f.base_type.as_str())
        || schema.scalars.contains(&f.base_type)
      {
        continue;
      }
      // Also link Mutation/Query input argument types if they reference an `input` type.
      for arg_part in f.args.split(',') {
        if let Some((_, arg_ty_raw)) = arg_part.split_once(':') {
          let arg_ty_clean = arg_ty_raw.split('=').next().unwrap_or(arg_ty_raw).trim();
          let (arg_base, _, _) = analyze_graphql_type(arg_ty_clean);
          if let Some(aid) = name_to_id.get(arg_base.as_str())
            && aid != &obj.id
            && seen_pairs.insert((obj.id.clone(), aid.clone()))
          {
            relations.push(ClassRelation {
              id: None,
              from: obj.id.clone(),
              to: aid.clone(),
              kind: ClassRelationKind::Dependency,
              label: Some("input".to_owned()),
              from_cardinality: None,
              to_cardinality: None,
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
      }

      let Some(tid) = name_to_id.get(f.base_type.as_str()) else {
        continue;
      };
      if tid == &obj.id || !seen_pairs.insert((obj.id.clone(), tid.clone())) {
        continue;
      }
      let (rel_kind, to_card) = if obj.kind == GqlObjKind::RootOperation || enum_ids.contains(tid) {
        (ClassRelationKind::Dependency, None)
      } else if f.is_list {
        (ClassRelationKind::Association, Some("0..*".to_owned()))
      } else if f.is_non_null {
        (ClassRelationKind::Composition, Some("1".to_owned()))
      } else {
        (ClassRelationKind::Association, Some("0..1".to_owned()))
      };
      relations.push(ClassRelation {
        id: None,
        from: obj.id.clone(),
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
        animated: (options.enhance && obj.kind == GqlObjKind::RootOperation).then_some(true),
        line_style: None,
        start_marker: None,
        end_marker: None,
      });
    }
  }

  for un in &schema.unions {
    for member in &un.members {
      if let Some(mid) = name_to_id.get(member.as_str())
        && mid != &un.id
        && seen_pairs.insert((un.id.clone(), mid.clone()))
      {
        relations.push(ClassRelation {
          id: None,
          from: un.id.clone(),
          to: mid.clone(),
          kind: ClassRelationKind::Association,
          label: None,
          from_cardinality: None,
          to_cardinality: None,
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
  }

  Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(subtitle),
      domain: Some("GraphQL".to_owned()),
      stack: "GraphQL SDL".to_owned(),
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
      packages: Vec::new(),
      classes,
      relations,
    }),
    overrides: Overrides::default(),
  }
}

// ============================================================================
// Projection 2: ER Entity Diagram (`--to er`)
// ============================================================================

fn build_er_document(
  schema: &ParsedGraphQlSchema,
  options: &ImportOptions,
) -> Result<Document, ImportError> {
  let domain_objs: Vec<&GqlObject> = schema
    .objects
    .iter()
    .filter(|o| o.kind == GqlObjKind::Object)
    .collect();
  if domain_objs.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "GraphQL `--to er` requires at least one domain `type` (excluding Query/Mutation/Subscription)"
        .to_owned(),
    });
  }

  let slug = derive_import_slug(options, "graphql-er");
  let title = options
    .title
    .clone()
    .filter(|t| !t.trim().is_empty())
    .unwrap_or_else(|| "GraphQL Domain Entity Model".to_owned());

  let obj_ids: HashMap<&str, &str> = domain_objs
    .iter()
    .map(|o| (o.name.as_str(), o.id.as_str()))
    .collect();

  let mut entities = Vec::with_capacity(domain_objs.len());
  let mut relations = Vec::new();
  let mut seen_pairs: BTreeSet<(String, String)> = BTreeSet::new();

  for obj in &domain_objs {
    let mut columns = Vec::new();
    for f in &obj.fields {
      if let Some(&tid) = obj_ids.get(f.base_type.as_str()) {
        if tid != obj.id.as_str()
          && !seen_pairs.contains(&(tid.to_owned(), obj.id.clone()))
          && seen_pairs.insert((obj.id.clone(), tid.to_owned()))
        {
          relations.push(ErRelation {
            id: None,
            from: obj.id.clone(),
            to: tid.to_owned(),
            from_card: Cardinality::One,
            to_card: if f.is_list {
              Cardinality::ZeroOrMore
            } else if f.is_non_null {
              Cardinality::One
            } else {
              Cardinality::ZeroOrOne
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
        }
        continue;
      }

      let key = if f.name == "id" || f.base_type == "ID" && columns.is_empty() {
        Some(ErKeyKind::Pk)
      } else if f.name.ends_with("Id") || f.name.ends_with("_id") {
        Some(ErKeyKind::Fk)
      } else {
        None
      };
      columns.push(ErColumn {
        name: f.name.clone(),
        data_type: f.raw_type.clone(),
        key,
        nullable: !f.is_non_null,
        note: None,
      });
    }

    entities.push(ErEntity {
      id: obj.id.clone(),
      name: obj.name.clone(),
      subtitle: Some(format!("{} fields", columns.len())),
      group: None,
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
        "{} entities · {} relations",
        entities.len(),
        relations.len()
      )),
      domain: Some("GraphQL".to_owned()),
      stack: "GraphQL SDL".to_owned(),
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
      direction: if entities.len() <= 4 {
        FlowDirection::Tb
      } else {
        FlowDirection::Lr
      },
      groups: Vec::new(),
      entities,
      relations,
    }),
    overrides: Overrides::default(),
  })
}

// ============================================================================
// Projection 3: Root Operation Sequence Diagram (`--to sequence`)
// ============================================================================

fn build_sequence_document(
  schema: &ParsedGraphQlSchema,
  options: &ImportOptions,
) -> Result<Document, ImportError> {
  let roots: Vec<&GqlObject> = schema
    .objects
    .iter()
    .filter(|o| o.kind == GqlObjKind::RootOperation && !o.fields.is_empty())
    .collect();
  if roots.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message:
        "GraphQL `--to sequence` requires at least one `Query`, `Mutation`, or `Subscription` type"
          .to_owned(),
    });
  }

  let slug = derive_import_slug(options, "graphql-sequence");
  let title = options
    .title
    .clone()
    .filter(|t| !t.trim().is_empty())
    .unwrap_or_else(|| "GraphQL API Operation Sequence".to_owned());

  let mut participants = vec![Participant {
    id: "gql_client".to_owned(),
    label: "GraphQL Client".to_owned(),
    subtitle: Some("HTTPS / WS".to_owned()),
    kind: ParticipantKind::Client,
    tone: Some(Tone::Blue),
  }];
  for root in &roots {
    participants.push(Participant {
      id: root.id.clone(),
      label: root.name.clone(),
      subtitle: Some("Resolver".to_owned()),
      kind: if root.name == "Subscription" {
        ParticipantKind::Queue
      } else {
        ParticipantKind::Service
      },
      tone: Some(if root.name == "Mutation" {
        Tone::Amber
      } else if root.name == "Subscription" {
        Tone::Purple
      } else {
        Tone::Teal
      }),
    });
  }

  let mut events = Vec::new();
  let mut op_count = 0usize;
  for root in &roots {
    let is_sub = root.name == "Subscription";
    for f in &root.fields {
      op_count += 1;
      let call_lbl = if f.args.is_empty() {
        format!("{}()", f.name)
      } else {
        format!("{}({})", f.name, f.args)
      };
      events.push(SeqEvent::Message(SeqMessage {
        id: None,
        from: "gql_client".to_owned(),
        to: root.id.clone(),
        label: call_lbl,
        kind: if is_sub {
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
        from: root.id.clone(),
        to: "gql_client".to_owned(),
        label: f.raw_type.clone(),
        kind: if is_sub {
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
      subtitle: Some(format!("{op_count} root GraphQL operations")),
      domain: Some("GraphQL".to_owned()),
      stack: "GraphQL".to_owned(),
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
  fn imports_golden_commerce_graphql_into_strict_class_er_and_sequence() {
    let src = include_str!("../../../../fixtures/graphql/commerce.graphql");
    assert!(looks_like_graphql(src));

    let mut engine = Engine::bundled();
    for (target, expected_kind) in [
      (ImportTargetKind::Auto, DiagramKind::Class),
      (ImportTargetKind::Class, DiagramKind::Class),
      (ImportTargetKind::Er, DiagramKind::Er),
      (ImportTargetKind::Sequence, DiagramKind::Sequence),
    ] {
      let res = import_graphql(
        src,
        &ImportOptions {
          enhance: true,
          target_kind: target,
          ..ImportOptions::default()
        },
      )
      .unwrap_or_else(|e| panic!("graphql import {target:?} failed: {e}"));
      assert_eq!(res.source_format, ImportSourceFormat::GraphQl);
      assert_eq!(res.document.kind(), expected_kind);
      let rendered = engine
        .render_with_target(&res.document, RenderTarget::LintOnly)
        .expect("render graphql");
      assert!(
        rendered.report.ok && rendered.report.warning_count == 0,
        "graphql ({target:?}) failed strict lint: {:?}",
        rendered.report.diagnostics
      );
    }
  }

  #[test]
  fn graphql_diff_flags_removed_field_type_change_and_required_input_field_as_breaking() {
    let base = include_str!("../../../../fixtures/graphql/commerce.graphql");
    let base_doc = import_graphql(base, &ImportOptions::default())
      .expect("base graphql")
      .document;

    // 1. Remove `email` field from `Customer` -> breaking.
    let no_email = base.replace("  email: String!\n", "");
    let no_email_doc = import_graphql(&no_email, &ImportOptions::default())
      .expect("no email")
      .document;
    let mut diff_rem = diff_documents(&base_doc, &no_email_doc);
    augment_source_diff(ImportSourceFormat::GraphQl, base, &no_email, &mut diff_rem);
    assert!(diff_rem.has_breaking);
    assert!(
      diff_rem.nodes.modified.iter().any(|m| m
        .changes
        .iter()
        .any(|c| c.field == "graphql.field.email" && c.breaking)),
      "expected breaking graphql.field.email delta: {:?}",
      diff_rem.nodes.modified
    );

    // 2. Change `priceCents: Int!` -> `priceCents: Float!` -> breaking.
    let changed_ty = base.replace("priceCents: Int!", "priceCents: Float!");
    let changed_doc = import_graphql(&changed_ty, &ImportOptions::default())
      .expect("changed ty")
      .document;
    let mut diff_ty = diff_documents(&base_doc, &changed_doc);
    augment_source_diff(ImportSourceFormat::GraphQl, base, &changed_ty, &mut diff_ty);
    assert!(diff_ty.has_breaking);
    assert!(
      diff_ty.nodes.modified.iter().any(|m| m
        .changes
        .iter()
        .any(|c| c.field == "graphql.field.priceCents" && c.breaking)),
      "expected breaking graphql.field.priceCents delta: {:?}",
      diff_ty.nodes.modified
    );

    // 3. Adding a new non-null field to an `input` type without default -> breaking.
    let req_input = base.replace(
      "  couponCode: String\n}",
      "  couponCode: String\n  currency: String!\n}",
    );
    let req_doc = import_graphql(&req_input, &ImportOptions::default())
      .expect("req input")
      .document;
    let mut diff_req = diff_documents(&base_doc, &req_doc);
    augment_source_diff(ImportSourceFormat::GraphQl, base, &req_input, &mut diff_req);
    assert!(
      diff_req.has_breaking,
      "adding required input field must be breaking: {diff_req:?}"
    );

    // 4. Adding a new nullable output field on `Customer` must NOT be breaking.
    let add_out = base.replace("  name: String!\n", "  name: String!\n  nickname: String\n");
    let add_doc = import_graphql(&add_out, &ImportOptions::default())
      .expect("add out")
      .document;
    let mut diff_add = diff_documents(&base_doc, &add_doc);
    augment_source_diff(ImportSourceFormat::GraphQl, base, &add_out, &mut diff_add);
    assert!(diff_add.has_changes);
    assert!(
      !diff_add.has_breaking,
      "adding nullable output field must not be breaking: {diff_add:?}"
    );
  }
}
