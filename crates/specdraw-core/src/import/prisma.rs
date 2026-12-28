//! Zero-dependency deterministic Prisma Schema (`schema.prisma`) -> IR v0.1 [`ErDiagram`] importer.
//!
//! Parses `datasource`, `enum`, `model`, `view`, field modifiers (`?`, `[]`), field attributes
//! (`@id`, `@unique`, `@default(...)`, `@map(...)`, `@relation(...)`), and model block attributes
//! (`@@id([...])`, `@@unique([...])`, `@@map(...)`, `@@schema(...)`), deterministically inferring
//! Crow's-Foot cardinality (`1:1`, `1:0..1`, `0..1:0..1`, `1:0..*`, `0..1:0..*`, implicit `M:N`)
//! and identifying vs non-identifying relationships.

use std::collections::{BTreeSet, HashMap};

use crate::ir::{
  CanvasConfig, Cardinality, Diagram, DiagramKind, Document, ErColumn, ErDiagram, ErEntity,
  ErGroup, ErKeyKind, ErRelation, FlowDirection, Meta, Overrides, ThemeConfig, default_ir_version,
};

use super::mermaid::{GROUP_TONES, sanitize_id};
use super::{
  ImportError, ImportOptions, ImportResult, ImportSourceFormat, ImportWarning, derive_import_slug,
  ensure_compatible_target,
};

// ============================================================================
// Public Entry Point
// ============================================================================

/// Imports a Prisma Schema (`schema.prisma`) into a canonical [`ErDiagram`] [`Document`].
pub fn import_prisma(input: &str, options: &ImportOptions) -> Result<ImportResult, ImportError> {
  if input.trim().is_empty() {
    return Err(ImportError::EmptyInput);
  }
  ensure_compatible_target(
    ImportSourceFormat::Prisma,
    DiagramKind::Er,
    options.target_kind,
  )?;

  let mut warnings = Vec::new();
  let schema = parse_prisma_schema(input, &mut warnings)?;

  if schema.models.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "Prisma schema contains no `model` definitions".to_owned(),
    });
  }

  let document = build_er_document(&schema, options, &mut warnings);

  Ok(ImportResult {
    document,
    source_format: ImportSourceFormat::Prisma,
    source_kind: "prisma_schema".to_owned(),
    warnings,
  })
}

// ============================================================================
// Prisma Schema AST & Zero-Dependency Block Parser
// ============================================================================

#[derive(Debug, Clone)]
struct ParsedField {
  name: String,
  field_type: String,
  is_optional: bool,
  is_list: bool,
  is_id: bool,
  is_unique: bool,
  relation_name: Option<String>,
  relation_fields: Vec<String>,
  doc_comment: Option<String>,
}

#[derive(Debug, Clone)]
struct ParsedModel {
  name: String,
  mapped_name: Option<String>,
  schema_name: Option<String>,
  doc_comment: Option<String>,
  fields: Vec<ParsedField>,
  composite_id: Vec<String>,
  composite_uniques: Vec<Vec<String>>,
}

#[derive(Debug, Default)]
struct ParsedPrismaSchema {
  provider: Option<String>,
  enums: BTreeSet<String>,
  models: Vec<ParsedModel>,
}

fn parse_prisma_schema(
  input: &str,
  warnings: &mut Vec<ImportWarning>,
) -> Result<ParsedPrismaSchema, ImportError> {
  let cleaned = strip_block_comments_preserving_lines(input);
  let lines: Vec<&str> = cleaned.lines().collect();
  let mut schema = ParsedPrismaSchema::default();

  let mut i = 0usize;
  let mut pending_doc: Option<String> = None;

  while i < lines.len() {
    let raw = lines[i];
    let trimmed = raw.trim();
    if trimmed.is_empty() {
      pending_doc = None;
      i += 1;
      continue;
    }
    if let Some(doc) = trimmed.strip_prefix("///") {
      let text = doc.trim();
      if !text.is_empty() && pending_doc.is_none() {
        pending_doc = Some(text.to_owned());
      }
      i += 1;
      continue;
    }
    if trimmed.starts_with("//") {
      i += 1;
      continue;
    }

    // Strip trailing inline `//` comment outside string literals.
    let code = strip_line_comment(trimmed).trim();
    if code.is_empty() {
      i += 1;
      continue;
    }

    let mut words = code.split_whitespace();
    let Some(keyword) = words.next() else {
      i += 1;
      continue;
    };

    if matches!(
      keyword,
      "datasource" | "generator" | "enum" | "model" | "view" | "type"
    ) {
      let block_name = words
        .next()
        .map(|w| w.trim_end_matches('{').trim())
        .filter(|w| !w.is_empty())
        .map(ToOwned::to_owned);

      let start_line = i + 1;
      let (body_lines, next_idx) = collect_brace_block(&lines, i)?;
      let doc = pending_doc.take();

      match keyword {
        "datasource" => {
          for (_, bline) in &body_lines {
            if let Some(prov) = extract_provider_value(bline) {
              schema.provider = Some(prov);
            }
          }
        }
        "enum" => {
          if let Some(name) = block_name {
            schema.enums.insert(name);
          }
        }
        "model" | "view" => {
          if let Some(name) = block_name {
            let model = parse_model_block(name, doc, &body_lines, warnings);
            schema.models.push(model);
          } else {
            return Err(ImportError::ParseError {
              line: start_line,
              message: format!("expected name after `{keyword}`"),
            });
          }
        }
        _ => {}
      }

      i = next_idx;
      continue;
    }

    pending_doc = None;
    i += 1;
  }

  Ok(schema)
}

fn strip_block_comments_preserving_lines(input: &str) -> String {
  let bytes = input.as_bytes();
  let mut out = String::with_capacity(input.len());
  let mut i = 0usize;
  let mut in_string = false;
  let mut escaped = false;

  while i < bytes.len() {
    let b = bytes[i];
    if in_string {
      out.push(b as char);
      if escaped {
        escaped = false;
      } else if b == b'\\' {
        escaped = true;
      } else if b == b'"' {
        in_string = false;
      }
      i += 1;
      continue;
    }
    if b == b'"' {
      in_string = true;
      out.push('"');
      i += 1;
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
    // Preserve UTF-8 cleanly by decoding full char.
    if let Some(ch) = input[i..].chars().next() {
      out.push(ch);
      i += ch.len_utf8();
    } else {
      break;
    }
  }
  out
}

fn strip_line_comment(line: &str) -> &str {
  let mut in_string = false;
  let mut escaped = false;
  let bytes = line.as_bytes();
  let mut i = 0usize;
  while i < bytes.len() {
    let b = bytes[i];
    if in_string {
      if escaped {
        escaped = false;
      } else if b == b'\\' {
        escaped = true;
      } else if b == b'"' {
        in_string = false;
      }
      i += 1;
      continue;
    }
    if b == b'"' {
      in_string = true;
      i += 1;
      continue;
    }
    if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
      return &line[..i];
    }
    i += 1;
  }
  line
}

type IndexedLine<'a> = (usize, &'a str);

fn collect_brace_block<'a>(
  lines: &[&'a str],
  start_idx: usize,
) -> Result<(Vec<IndexedLine<'a>>, usize), ImportError> {
  let mut depth = 0i32;
  let mut opened = false;
  let mut body = Vec::new();
  let mut i = start_idx;

  while i < lines.len() {
    let raw = lines[i];
    let code = strip_line_comment(raw);
    let mut in_string = false;
    let mut escaped = false;
    let mut open_delta = 0i32;

    for b in code.bytes() {
      if in_string {
        if escaped {
          escaped = false;
        } else if b == b'\\' {
          escaped = true;
        } else if b == b'"' {
          in_string = false;
        }
        continue;
      }
      match b {
        b'"' => in_string = true,
        b'{' => {
          open_delta += 1;
          opened = true;
        }
        b'}' => open_delta -= 1,
        _ => {}
      }
    }

    let prev_depth = depth;
    depth += open_delta;

    if prev_depth >= 1 && depth >= 1 {
      body.push((i + 1, raw));
    } else if prev_depth >= 1 && depth == 0 {
      // Check for inline content before closing `}` on the same line.
      if let Some(before) = code.split('}').next()
        && !before.trim().is_empty()
      {
        body.push((i + 1, before));
      }
    }

    i += 1;
    if opened && depth <= 0 {
      return Ok((body, i));
    }
  }

  Err(ImportError::ParseError {
    line: start_idx + 1,
    message: "unclosed `{` block in Prisma schema".to_owned(),
  })
}

fn extract_provider_value(raw_line: &str) -> Option<String> {
  let code = strip_line_comment(raw_line).trim();
  let rest = code.strip_prefix("provider")?.trim();
  let val = rest.strip_prefix('=')?.trim();
  let unquoted = val.trim_matches(|c| c == '"' || c == '\'').trim();
  if unquoted.is_empty() {
    None
  } else {
    Some(unquoted.to_owned())
  }
}

fn parse_model_block(
  name: String,
  doc_comment: Option<String>,
  body_lines: &[(usize, &str)],
  warnings: &mut Vec<ImportWarning>,
) -> ParsedModel {
  let mut model = ParsedModel {
    name,
    mapped_name: None,
    schema_name: None,
    doc_comment,
    fields: Vec::new(),
    composite_id: Vec::new(),
    composite_uniques: Vec::new(),
  };

  let mut pending_field_doc: Option<String> = None;

  for &(line_no, raw_line) in body_lines {
    let trimmed = raw_line.trim();
    if trimmed.is_empty() {
      pending_field_doc = None;
      continue;
    }
    if let Some(doc) = trimmed.strip_prefix("///") {
      let text = doc.trim();
      if !text.is_empty() && pending_field_doc.is_none() {
        pending_field_doc = Some(text.to_owned());
      }
      continue;
    }
    if trimmed.starts_with("//") {
      continue;
    }

    let code = strip_line_comment(trimmed).trim();
    if code.is_empty() {
      continue;
    }

    // Model-level block attributes (`@@id`, `@@unique`, `@@map`, `@@schema`, `@@index`, ...).
    if code.starts_with("@@") {
      pending_field_doc = None;
      if let Some(args) = extract_attr_args(code, "@@id") {
        let cols = extract_bracketed_idents(args);
        if !cols.is_empty() {
          model.composite_id = cols;
        }
      } else if let Some(args) = extract_attr_args(code, "@@unique") {
        let cols = extract_bracketed_idents(args);
        if !cols.is_empty() {
          model.composite_uniques.push(cols);
        }
      } else if let Some(args) = extract_attr_args(code, "@@map") {
        if let Some(s) = extract_first_quoted_string(args) {
          model.mapped_name = Some(s);
        }
      } else if let Some(args) = extract_attr_args(code, "@@schema")
        && let Some(s) = extract_first_quoted_string(args)
      {
        model.schema_name = Some(s);
      }
      continue;
    }

    // Field line: `<field_name> <Type>[? | []] [@attr ...]`
    let mut parts = code.splitn(3, char::is_whitespace);
    let Some(field_name) = parts.next().filter(|s| is_valid_ident(s)) else {
      warnings.push(ImportWarning::new(
        line_no,
        "PRISMA_SKIPPED_LINE",
        format!("skipped unrecognized line in model '{}'", model.name),
      ));
      pending_field_doc = None;
      continue;
    };
    let rest_after_name = parts.next().unwrap_or("").trim();
    let tail_attrs = parts.next().unwrap_or("").trim();
    // Handle multi-space gaps between field name and type cleanly.
    let (raw_type, attrs_str) = if rest_after_name.is_empty() {
      let mut sub = tail_attrs.splitn(2, char::is_whitespace);
      let ty = sub.next().unwrap_or("").trim();
      let attrs = sub.next().unwrap_or("").trim();
      (ty, attrs)
    } else {
      (rest_after_name, tail_attrs)
    };

    if raw_type.is_empty() {
      pending_field_doc = None;
      continue;
    }

    let (field_type, is_optional, is_list) = parse_field_type(raw_type);
    let is_id = has_bare_attr(attrs_str, "@id");
    let is_unique = has_bare_attr(attrs_str, "@unique");

    let mut relation_name = None;
    let mut relation_fields = Vec::new();
    if let Some(rel_args) = extract_attr_args(attrs_str, "@relation") {
      relation_name = extract_relation_name(rel_args);
      if let Some(fields_arg) = extract_named_bracket_arg(rel_args, "fields") {
        relation_fields = fields_arg;
      }
    }

    model.fields.push(ParsedField {
      name: field_name.to_owned(),
      field_type,
      is_optional,
      is_list,
      is_id,
      is_unique,
      relation_name,
      relation_fields,
      doc_comment: pending_field_doc.take(),
    });
  }

  model
}

fn is_valid_ident(s: &str) -> bool {
  let mut chars = s.chars();
  let Some(first) = chars.next() else {
    return false;
  };
  (first.is_ascii_alphabetic() || first == '_')
    && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn parse_field_type(raw: &str) -> (String, bool, bool) {
  let t = raw.trim();
  if let Some(base) = t.strip_suffix("[]") {
    return (base.trim_end_matches('?').to_owned(), false, true);
  }
  if let Some(base) = t.strip_suffix('?') {
    return (base.to_owned(), true, false);
  }
  (t.to_owned(), false, false)
}

fn has_bare_attr(attrs: &str, needle: &str) -> bool {
  let mut search_from = 0usize;
  while let Some(pos) = attrs[search_from..].find(needle) {
    let abs = search_from + pos;
    let prev_ok = abs == 0
      || !attrs.as_bytes()[abs - 1].is_ascii_alphanumeric() && attrs.as_bytes()[abs - 1] != b'@';
    let after = abs + needle.len();
    let next_ok = after >= attrs.len()
      || !attrs.as_bytes()[after].is_ascii_alphanumeric() && attrs.as_bytes()[after] != b'_';
    if prev_ok && next_ok {
      return true;
    }
    search_from = after;
  }
  false
}

/// Extracts the parenthesized argument slice of an attribute like `@relation(...)` or `@@id(...)`.
fn extract_attr_args<'a>(src: &'a str, attr_name: &str) -> Option<&'a str> {
  let mut search_from = 0usize;
  while let Some(pos) = src[search_from..].find(attr_name) {
    let abs = search_from + pos;
    let prev_ok = abs == 0
      || (!src.as_bytes()[abs - 1].is_ascii_alphanumeric() && src.as_bytes()[abs - 1] != b'@');
    let after = abs + attr_name.len();
    if !prev_ok {
      search_from = after;
      continue;
    }
    let tail = src[after..].trim_start();
    if let Some(inner_start) = tail.strip_prefix('(') {
      // Find matching closing `)` respecting string literals and nested parens.
      let mut depth = 1i32;
      let mut in_str = false;
      let mut esc = false;
      for (idx, b) in inner_start.bytes().enumerate() {
        if in_str {
          if esc {
            esc = false;
          } else if b == b'\\' {
            esc = true;
          } else if b == b'"' {
            in_str = false;
          }
          continue;
        }
        match b {
          b'"' => in_str = true,
          b'(' => depth += 1,
          b')' => {
            depth -= 1;
            if depth == 0 {
              return Some(&inner_start[..idx]);
            }
          }
          _ => {}
        }
      }
    }
    search_from = after;
  }
  None
}

fn extract_first_quoted_string(s: &str) -> Option<String> {
  let start = s.find('"')?;
  let rest = &s[start + 1..];
  let mut out = String::new();
  let mut esc = false;
  for ch in rest.chars() {
    if esc {
      out.push(ch);
      esc = false;
    } else if ch == '\\' {
      esc = true;
    } else if ch == '"' {
      return Some(out);
    } else {
      out.push(ch);
    }
  }
  None
}

fn extract_relation_name(args: &str) -> Option<String> {
  let trimmed = args.trim();
  if trimmed.starts_with('"') {
    return extract_first_quoted_string(trimmed);
  }
  if let Some(pos) = trimmed.find("name:") {
    return extract_first_quoted_string(&trimmed[pos + 5..]);
  }
  None
}

fn extract_bracketed_idents(s: &str) -> Vec<String> {
  let Some(open) = s.find('[') else {
    return Vec::new();
  };
  let rest = &s[open + 1..];
  let Some(close) = rest.find(']') else {
    return Vec::new();
  };
  rest[..close]
    .split(',')
    .map(|item| {
      // Strip optional sort/length suffixes like `slug(sort: Desc)`.
      let ident = item.trim().split('(').next().unwrap_or("").trim();
      ident.to_owned()
    })
    .filter(|id| !id.is_empty())
    .collect()
}

fn extract_named_bracket_arg(args: &str, key: &str) -> Option<Vec<String>> {
  let pattern = format!("{key}:");
  let pos = args.find(&pattern)?;
  let after = args[pos + pattern.len()..].trim_start();
  if !after.starts_with('[') {
    return None;
  }
  Some(extract_bracketed_idents(after))
}

// ============================================================================
// ER Diagram & Crow's-Foot Cardinality Builder
// ============================================================================

fn build_er_document(
  schema: &ParsedPrismaSchema,
  options: &ImportOptions,
  warnings: &mut Vec<ImportWarning>,
) -> Document {
  let slug = derive_import_slug(options, "prisma-er");
  let title = options
    .title
    .clone()
    .filter(|t| !t.trim().is_empty())
    .unwrap_or_else(|| "Prisma Schema ER Diagram".to_owned());

  let provider_label = match schema.provider.as_deref() {
    Some("postgresql" | "postgres") => "PostgreSQL",
    Some("mysql") => "MySQL",
    Some("sqlite") => "SQLite",
    Some("sqlserver") => "SQL Server",
    Some("mongodb") => "MongoDB",
    Some("cockroachdb") => "CockroachDB",
    Some(other) => other,
    None => "Prisma",
  };

  let mut used_ids: BTreeSet<String> = BTreeSet::new();
  let mut id_seq = 0usize;
  let mut model_id_by_name: HashMap<&str, String> = HashMap::new();
  let mut model_by_name: HashMap<&str, &ParsedModel> = HashMap::new();
  for model in &schema.models {
    let base = sanitize_id(&model.name, "model", &mut id_seq);
    let id = alloc_unique_id(&base, &mut used_ids);
    model_id_by_name.insert(model.name.as_str(), id);
    model_by_name.insert(model.name.as_str(), model);
  }

  // Collect explicit FK columns per model and emit canonical ER relations.
  let mut fk_cols_by_model: HashMap<&str, BTreeSet<String>> = HashMap::new();
  let mut relations: Vec<ErRelation> = Vec::new();
  let mut emitted_edge_keys: BTreeSet<(String, String, String)> = BTreeSet::new();

  // Pass 1: Explicit `@relation(fields: [...], references: [...])` relations.
  for model in &schema.models {
    let Some(child_id) = model_id_by_name.get(model.name.as_str()) else {
      continue;
    };
    let pk_set = collect_pk_set(model);
    let unique_sets = collect_unique_sets(model);

    for field in &model.fields {
      if !model_by_name.contains_key(field.field_type.as_str()) {
        continue;
      }
      if field.relation_fields.is_empty() {
        continue;
      }
      let Some(parent_model) = model_by_name.get(field.field_type.as_str()).copied() else {
        continue;
      };
      let Some(parent_id) = model_id_by_name.get(parent_model.name.as_str()) else {
        continue;
      };

      for fk_col in &field.relation_fields {
        fk_cols_by_model
          .entry(model.name.as_str())
          .or_default()
          .insert(fk_col.clone());
      }

      // Check whether all FK columns are non-nullable on the child model.
      let all_fk_not_null = field.relation_fields.iter().all(|col_name| {
        model
          .fields
          .iter()
          .find(|f| f.name == *col_name)
          .is_some_and(|f| !f.is_optional)
      });

      // Check whether the FK column set is guaranteed unique on the child model.
      let fk_set: BTreeSet<&str> = field.relation_fields.iter().map(String::as_str).collect();
      let is_unique_fk = (!pk_set.is_empty() && pk_set == fk_set)
        || unique_sets.iter().any(|u| !u.is_empty() && u == &fk_set);
      let is_identifying = !pk_set.is_empty() && fk_set.iter().all(|col| pk_set.contains(col));

      // Inspect inverse relation field on parent model if available.
      let parent_inverse =
        find_inverse_relation_field(parent_model, &model.name, field.relation_name.as_deref());

      // `from` = parent (referenced table), `to` = child (holding FK).
      let from_card = if all_fk_not_null {
        Cardinality::One
      } else {
        Cardinality::ZeroOrOne
      };
      let to_card = if is_unique_fk {
        if parent_inverse.is_some_and(|inv| !inv.is_optional && !inv.is_list) {
          Cardinality::One
        } else {
          Cardinality::ZeroOrOne
        }
      } else {
        Cardinality::ZeroOrMore
      };

      let label = field.relation_fields.join(", ");
      let dedup_key = (parent_id.clone(), child_id.clone(), label.clone());
      if emitted_edge_keys.insert(dedup_key) {
        relations.push(ErRelation {
          id: None,
          from: parent_id.clone(),
          to: child_id.clone(),
          from_card,
          to_card,
          label: Some(label),
          identifying: is_identifying,
          from_side: None,
          to_side: None,
          corridor: None,
          tone: None,
          color: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
          animated: None,
        });
      }
    }
  }

  // Pass 2: Prisma implicit M:N relations (`a: B[]` <-> `b: A[]` with no `fields:` on either side).
  let mut seen_mn_pairs: BTreeSet<(String, String, String)> = BTreeSet::new();
  for model in &schema.models {
    let Some(from_id) = model_id_by_name.get(model.name.as_str()) else {
      continue;
    };
    for field in &model.fields {
      if !field.is_list || !field.relation_fields.is_empty() {
        continue;
      }
      let Some(other_model) = model_by_name.get(field.field_type.as_str()).copied() else {
        continue;
      };
      let Some(other_id) = model_id_by_name.get(other_model.name.as_str()) else {
        continue;
      };
      if let Some(inv) =
        find_inverse_relation_field(other_model, &model.name, field.relation_name.as_deref())
        && inv.is_list
        && inv.relation_fields.is_empty()
      {
        let (lo, hi) = if from_id <= other_id {
          (from_id.clone(), other_id.clone())
        } else {
          (other_id.clone(), from_id.clone())
        };
        let rel_key = field.relation_name.clone().unwrap_or_default();
        if seen_mn_pairs.insert((lo.clone(), hi.clone(), rel_key.clone())) {
          let label = if rel_key.is_empty() {
            "m:n".to_owned()
          } else {
            rel_key
          };
          relations.push(ErRelation {
            id: None,
            from: lo,
            to: hi,
            from_card: Cardinality::ZeroOrMore,
            to_card: Cardinality::ZeroOrMore,
            label: Some(label),
            identifying: false,
            from_side: None,
            to_side: None,
            corridor: None,
            tone: None,
            color: None,
            line_style: None,
            start_marker: None,
            end_marker: None,
            animated: None,
          });
        }
      }
    }
  }

  // Multi-schema grouping (`@@schema("...")`) if >= 2 distinct schemas are declared.
  let distinct_schemas: BTreeSet<&str> = schema
    .models
    .iter()
    .filter_map(|m| m.schema_name.as_deref())
    .collect();
  let use_groups = distinct_schemas.len() >= 2;
  let mut groups = Vec::new();
  let mut group_id_by_schema: HashMap<&str, String> = HashMap::new();
  if use_groups {
    for (idx, sc) in distinct_schemas.iter().enumerate() {
      let gid = format!("grp_{}", sanitize_id(sc, "schema", &mut id_seq));
      group_id_by_schema.insert(*sc, gid.clone());
      groups.push(ErGroup {
        id: gid,
        title: (*sc).to_owned(),
        parent: None,
        tone: Some(GROUP_TONES[idx % GROUP_TONES.len()]),
      });
    }
  }

  // Build ER entities from scalar & enum fields (excluding pure relation navigation fields).
  let mut entities = Vec::with_capacity(schema.models.len());
  for (idx, model) in schema.models.iter().enumerate() {
    let Some(entity_id) = model_id_by_name.get(model.name.as_str()).cloned() else {
      continue;
    };
    let pk_set = collect_pk_set(model);
    let unique_single_set: BTreeSet<&str> = collect_unique_sets(model)
      .into_iter()
      .filter(|s| s.len() == 1)
      .flatten()
      .collect();
    let fk_set = fk_cols_by_model.get(model.name.as_str());

    let mut columns = Vec::new();
    for field in &model.fields {
      // Skip virtual relation navigation properties referencing another model.
      if model_by_name.contains_key(field.field_type.as_str()) {
        continue;
      }

      let is_pk = pk_set.contains(field.name.as_str());
      let is_fk = fk_set.is_some_and(|s| s.contains(&field.name));
      let is_uk = unique_single_set.contains(field.name.as_str());
      let key = if is_pk {
        Some(ErKeyKind::Pk)
      } else if is_fk {
        Some(ErKeyKind::Fk)
      } else if is_uk {
        Some(ErKeyKind::Uk)
      } else {
        None
      };

      let mut col_type = field.field_type.clone();
      if field.is_list {
        col_type.push_str("[]");
      }

      let note = if is_pk && is_fk {
        Some("FK".to_owned())
      } else if is_fk && is_uk {
        Some("UK".to_owned())
      } else if schema.enums.contains(&field.field_type) {
        Some("enum".to_owned())
      } else {
        field.doc_comment.as_deref().map(truncate_note)
      };

      columns.push(ErColumn {
        name: field.name.clone(),
        data_type: col_type,
        key,
        nullable: field.is_optional,
        note,
      });
    }

    if columns.is_empty() {
      warnings.push(ImportWarning::new(
        1,
        "PRISMA_EMPTY_MODEL",
        format!("model '{}' has no scalar columns", model.name),
      ));
    }

    let subtitle = model
      .mapped_name
      .as_deref()
      .map(|m| format!("table: {m}"))
      .or_else(|| model.doc_comment.as_deref().map(truncate_note));
    let group = model
      .schema_name
      .as_deref()
      .and_then(|s| group_id_by_schema.get(s).cloned());
    let tone = Some(GROUP_TONES[idx % GROUP_TONES.len()]);

    entities.push(ErEntity {
      id: entity_id,
      name: model.name.clone(),
      subtitle,
      group,
      tone,
      columns,
    });
  }

  let subtitle = format!(
    "Prisma ({provider_label}) · {} models · {} relations",
    entities.len(),
    relations.len()
  );
  let direction = if entities.len() >= 6 {
    FlowDirection::Lr
  } else {
    FlowDirection::Tb
  };

  Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(subtitle),
      domain: Some("Prisma Schema".to_owned()),
      stack: provider_label.to_owned(),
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
      direction,
      groups,
      entities,
      relations,
    }),
    overrides: Overrides::default(),
  }
}

fn collect_pk_set(model: &ParsedModel) -> BTreeSet<&str> {
  let mut set = BTreeSet::new();
  for col in &model.composite_id {
    set.insert(col.as_str());
  }
  for f in &model.fields {
    if f.is_id {
      set.insert(f.name.as_str());
    }
  }
  set
}

fn collect_unique_sets(model: &ParsedModel) -> Vec<BTreeSet<&str>> {
  let mut out = Vec::new();
  for f in &model.fields {
    if f.is_unique {
      let mut s = BTreeSet::new();
      s.insert(f.name.as_str());
      out.push(s);
    }
  }
  for comp in &model.composite_uniques {
    let s: BTreeSet<&str> = comp.iter().map(String::as_str).collect();
    if !s.is_empty() {
      out.push(s);
    }
  }
  out
}

fn find_inverse_relation_field<'a>(
  parent: &'a ParsedModel,
  child_model_name: &str,
  relation_name: Option<&str>,
) -> Option<&'a ParsedField> {
  let matches: Vec<&ParsedField> = parent
    .fields
    .iter()
    .filter(|f| f.field_type == child_model_name)
    .collect();
  if let Some(rname) = relation_name
    && let Some(exact) = matches
      .iter()
      .copied()
      .find(|f| f.relation_name.as_deref() == Some(rname))
  {
    return Some(exact);
  }
  matches.first().copied()
}

fn alloc_unique_id(base: &str, used: &mut BTreeSet<String>) -> String {
  if used.insert(base.to_owned()) {
    return base.to_owned();
  }
  let mut idx = 2usize;
  loop {
    let candidate = format!("{base}_{idx}");
    if used.insert(candidate.clone()) {
      return candidate;
    }
    idx += 1;
  }
}

fn truncate_note(raw: &str) -> String {
  let trimmed = raw.trim();
  if trimmed.chars().count() <= 28 {
    trimmed.to_owned()
  } else {
    let mut s: String = trimmed.chars().take(25).collect();
    s.push_str("...");
    s
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::import::ImportTargetKind;
  use crate::render::{Engine, RenderTarget};

  #[test]
  fn imports_golden_saas_prisma_schema_into_strict_zero_lint_er_diagram() {
    let prisma_src = include_str!("../../../../fixtures/prisma/saas-billing.prisma");
    let res = import_prisma(prisma_src, &ImportOptions::default()).expect("import prisma");
    assert_eq!(res.source_format, ImportSourceFormat::Prisma);
    assert_eq!(res.source_kind, "prisma_schema");
    assert_eq!(res.document.kind(), DiagramKind::Er);
    assert!(res.warnings.is_empty());

    let Diagram::Er(er) = &res.document.diagram else {
      panic!("expected Er diagram");
    };
    assert_eq!(er.entities.len(), 7);
    // Relations:
    // Organization -> Membership (identifying 1:0..*), User -> Membership (identifying 1:0..*),
    // Organization -> Subscription (1:0..1 via @unique orgId),
    // Subscription -> Invoice (1:0..*), Organization -> Project (1:0..*),
    // Project -> ApiKey (1:0..*), User -> ApiKey (0..1:0..* via optional ownerId)
    assert_eq!(er.relations.len(), 7);

    let sub_rel = er
      .relations
      .iter()
      .find(|r| r.from == "Organization" && r.to == "Subscription")
      .expect("Organization -> Subscription relation");
    assert_eq!(sub_rel.from_card, Cardinality::One);
    assert_eq!(sub_rel.to_card, Cardinality::ZeroOrOne);
    assert!(!sub_rel.identifying);

    let mem_rel = er
      .relations
      .iter()
      .find(|r| r.from == "Organization" && r.to == "Membership")
      .expect("Organization -> Membership relation");
    assert!(mem_rel.identifying);

    let optional_owner = er
      .relations
      .iter()
      .find(|r| r.from == "User" && r.to == "ApiKey")
      .expect("User -> ApiKey relation");
    assert_eq!(optional_owner.from_card, Cardinality::ZeroOrOne);
    assert_eq!(optional_owner.to_card, Cardinality::ZeroOrMore);

    let mut engine = Engine::bundled();
    let rendered = engine
      .render_with_target(&res.document, RenderTarget::LintOnly)
      .expect("render prisma er");
    assert!(
      rendered.report.ok && rendered.report.warning_count == 0,
      "Prisma golden ER must pass --strict with 0 errors and 0 warnings, got: {:?}",
      rendered.report.diagnostics
    );
  }

  #[test]
  fn supports_implicit_many_to_many_and_multi_schema_groups() {
    let src = r#"
datasource db {
  provider = "postgresql"
}

model Post {
  id    Int    @id @default(autoincrement())
  title String
  tags  Tag[]
  @@schema("content")
}

model Tag {
  id    Int    @id @default(autoincrement())
  name  String @unique
  posts Post[]
  @@schema("taxonomy")
}
"#;
    let res = import_prisma(src, &ImportOptions::default()).expect("import implicit m:n prisma");
    let Diagram::Er(er) = &res.document.diagram else {
      panic!("expected Er diagram");
    };
    assert_eq!(er.groups.len(), 2);
    assert_eq!(er.relations.len(), 1);
    assert_eq!(er.relations[0].from_card, Cardinality::ZeroOrMore);
    assert_eq!(er.relations[0].to_card, Cardinality::ZeroOrMore);

    let mut engine = Engine::bundled();
    let rendered = engine
      .render_with_target(&res.document, RenderTarget::LintOnly)
      .expect("render implicit m:n er");
    assert!(
      rendered.report.ok && rendered.report.warning_count == 0,
      "Implicit M:N Prisma ER must pass --strict cleanly: {:?}",
      rendered.report.diagnostics
    );
  }

  #[test]
  fn rejects_empty_missing_models_and_incompatible_targets() {
    assert_eq!(
      import_prisma("  ", &ImportOptions::default()).unwrap_err(),
      ImportError::EmptyInput
    );
    assert!(matches!(
      import_prisma(
        "datasource db { provider = \"sqlite\" }",
        &ImportOptions::default()
      ),
      Err(ImportError::ParseError { .. })
    ));
    let minimal = "model User { id Int @id }";
    assert!(matches!(
      import_prisma(
        minimal,
        &ImportOptions {
          target_kind: ImportTargetKind::Arch,
          ..ImportOptions::default()
        }
      ),
      Err(ImportError::ParseError { .. })
    ));
  }
}
