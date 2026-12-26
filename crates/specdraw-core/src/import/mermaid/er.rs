//! Mermaid `erDiagram` importer to IR v0.1 [`ErDiagram`].

use std::collections::HashMap;

use crate::ir::{
  CanvasConfig, Cardinality, Diagram, Document, ErColumn, ErDiagram, ErEntity, ErKeyKind,
  ErRelation, FlowDirection, Meta, Overrides, ThemeConfig, Tone, default_ir_version,
};

use super::{
  GROUP_TONES, ImportError, ImportWarning, MermaidImportOptions, MermaidImportResult, MermaidKind,
  SourceLine, parse_classdef_tones, parse_direction_token, sanitize_id, slugify,
  split_single_colon, strip_prefix_ci, unquote_label,
};

pub(super) fn parse_er(
  body: &[SourceLine],
  frontmatter_title: Option<String>,
  options: &MermaidImportOptions,
) -> Result<MermaidImportResult, ImportError> {
  let mut direction = FlowDirection::Tb;
  let mut warnings = Vec::new();
  let mut doc_title = frontmatter_title;

  let mut entities: Vec<ErEntity> = Vec::new();
  let mut entity_index: HashMap<String, usize> = HashMap::new();
  let mut relations: Vec<ErRelation> = Vec::new();
  let mut active_entity: Option<String> = None;
  let mut seq = 0usize;

  let mut class_tones: HashMap<String, Tone> = HashMap::new();
  let mut pending_tone_assigns: Vec<(Vec<String>, String)> = Vec::new();

  for src_line in body {
    let trimmed = src_line.text.trim();
    if trimmed.is_empty() {
      continue;
    }

    // Inside `ENTITY { ... }` column definitions.
    if let Some(ent_id) = active_entity.clone() {
      if trimmed == "}" {
        active_entity = None;
        continue;
      }
      if let Some(before_brace) = trimmed.strip_suffix('}') {
        let inner = before_brace.trim();
        if !inner.is_empty()
          && let Some(col) = parse_er_column(inner)
          && let Some(&idx) = entity_index.get(&ent_id)
        {
          entities[idx].columns.push(col);
        }
        active_entity = None;
        continue;
      }
      if let Some(col) = parse_er_column(trimmed)
        && let Some(&idx) = entity_index.get(&ent_id)
      {
        entities[idx].columns.push(col);
      }
      continue;
    }

    // Title & accessibility directives.
    if let Some(rest) =
      strip_prefix_ci(trimmed, "title:").or_else(|| strip_prefix_ci(trimmed, "acctitle:"))
    {
      let val = unquote_label(rest);
      if doc_title.is_none() && !val.is_empty() {
        doc_title = Some(val);
      }
      continue;
    }
    if strip_prefix_ci(trimmed, "accdescr:").is_some() {
      continue;
    }

    // Diagram direction (`direction TB|LR|RL|BT`).
    if let Some(rest) = strip_prefix_ci(trimmed, "direction ") {
      if let Some(dir) = parse_direction_token(rest) {
        direction = dir;
      }
      continue;
    }

    // Styling directives.
    if let Some(rest) = strip_prefix_ci(trimmed, "classdef ") {
      for (cls, tone) in parse_classdef_tones(rest) {
        class_tones.insert(cls, tone);
      }
      warnings.push(ImportWarning::new(
        src_line.line_no,
        "STYLE_DIRECTIVE_SIMPLIFIED",
        "Mermaid `classDef` styling is mapped to semantic theme tones where possible.",
      ));
      continue;
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "class ") {
      let mut parts = rest.split_whitespace().collect::<Vec<_>>();
      if parts.len() >= 2 {
        let cls = parts.pop().unwrap_or_default().to_owned();
        let targets: Vec<String> = parts
          .join(" ")
          .split(',')
          .map(|s| s.trim().to_owned())
          .filter(|s| !s.is_empty())
          .collect();
        pending_tone_assigns.push((targets, cls));
      }
      continue;
    }
    if strip_prefix_ci(trimmed, "style ").is_some() {
      warnings.push(ImportWarning::new(
        src_line.line_no,
        "DIRECTIVE_SKIPPED",
        "Skipped visual Mermaid `style` directive (styling is controlled by theme tokens).",
      ));
      continue;
    }

    // Relationship line MUST be checked BEFORE entity `{` blocks because Crow's-Foot
    // cardinality tokens (`o{`, `|{`) contain `{`.
    if let Some(rel) = parse_er_relation(
      trimmed,
      &mut seq,
      &mut entities,
      &mut entity_index,
      &mut pending_tone_assigns,
    ) {
      relations.push(rel);
      continue;
    }

    // Entity block declaration: `ENTITY {` / `ENTITY["Alias"] {` / `ENTITY {}`.
    if let Some(open_pos) = find_brace_outside_quotes(trimmed, b'{') {
      let header = trimmed[..open_pos].trim();
      let after = trimmed[open_pos + 1..].trim();
      let parsed = parse_er_entity_ref(header, &mut seq);
      if !parsed.id.is_empty() {
        let idx = upsert_entity(
          &parsed,
          &mut entities,
          &mut entity_index,
          &mut pending_tone_assigns,
        );
        let ent_id = entities[idx].id.clone();
        if let Some(close_pos) = after.rfind('}') {
          let body_str = after[..close_pos].trim();
          if !body_str.is_empty() {
            for col_line in body_str.split(';') {
              if let Some(col) = parse_er_column(col_line.trim()) {
                entities[idx].columns.push(col);
              }
            }
          }
        } else {
          if !after.is_empty()
            && let Some(col) = parse_er_column(after)
          {
            entities[idx].columns.push(col);
          }
          active_entity = Some(ent_id);
        }
      }
      continue;
    }

    // Standalone entity declaration (e.g., `CUSTOMER["Customer Account"]`).
    if !trimmed.contains(char::is_whitespace) || trimmed.contains('[') {
      let parsed = parse_er_entity_ref(trimmed, &mut seq);
      if !parsed.id.is_empty() {
        upsert_entity(
          &parsed,
          &mut entities,
          &mut entity_index,
          &mut pending_tone_assigns,
        );
        continue;
      }
    }

    warnings.push(ImportWarning::new(
      src_line.line_no,
      "UNPARSED_STATEMENT",
      format!("Skipped unrecognized erDiagram statement: `{trimmed}`"),
    ));
  }

  if active_entity.is_some() {
    warnings.push(ImportWarning::new(
      body.last().map_or(1, |l| l.line_no),
      "UNCLOSED_BLOCK",
      "Auto-closed unclosed ER entity block at end of input.",
    ));
  }

  if entities.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "erDiagram contains no entities".into(),
    });
  }

  // Apply explicit `classDef` tones first, then assign balanced tones to remaining tables.
  for (targets, cls) in pending_tone_assigns {
    if let Some(&tone) = class_tones.get(&cls) {
      for target in targets {
        if let Some(&idx) = entity_index.get(&target) {
          entities[idx].tone = Some(tone);
        }
      }
    }
  }
  if !options.enhance {
    for (i, ent) in entities.iter_mut().enumerate() {
      if ent.tone.is_none() {
        ent.tone = Some(GROUP_TONES[i % GROUP_TONES.len()]);
      }
    }
  }

  let title = options
    .title
    .clone()
    .or(doc_title)
    .unwrap_or_else(|| "Imported Mermaid ER Diagram".to_owned());
  let slug = options
    .slug
    .clone()
    .unwrap_or_else(|| slugify(&title, "mermaid-er"));

  let document = Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some("Imported from Mermaid erDiagram".to_owned()),
      domain: None,
      stack: String::new(),
      caption: None,
      alt: None,
      forbidden: Vec::new(),
    },
    theme: ThemeConfig {
      preset: options.theme,
      ..ThemeConfig::default()
    },
    canvas: CanvasConfig::default(),
    diagram: Diagram::Er(ErDiagram {
      direction,
      groups: Vec::new(),
      entities,
      relations,
    }),
    overrides: Overrides::default(),
  };

  Ok(MermaidImportResult {
    document,
    source_kind: MermaidKind::Er,
    warnings,
  })
}

struct ParsedEntityRef {
  id: String,
  name: String,
  subtitle: Option<String>,
  css_class: Option<String>,
}

fn parse_er_entity_ref(raw: &str, seq: &mut usize) -> ParsedEntityRef {
  let mut rest = raw.trim();
  let mut css_class = None;
  if let Some(pos) = rest.rfind(":::") {
    let cls = rest[pos + 3..].trim();
    if !cls.is_empty() && !cls.contains(char::is_whitespace) {
      css_class = Some(cls.to_owned());
      rest = rest[..pos].trim();
    }
  }

  let mut subtitle = None;
  if !rest.starts_with('"')
    && let Some(open) = rest.find('[')
    && rest.ends_with(']')
  {
    let alias = unquote_label(&rest[open + 1..rest.len() - 1]);
    if !alias.is_empty() {
      subtitle = Some(alias);
    }
    rest = rest[..open].trim();
  }

  let name = unquote_label(rest);
  let id = if name.is_empty() {
    String::new()
  } else {
    sanitize_id(&name, "ent", seq)
  };

  ParsedEntityRef {
    id,
    name,
    subtitle,
    css_class,
  }
}

fn upsert_entity(
  parsed: &ParsedEntityRef,
  entities: &mut Vec<ErEntity>,
  entity_index: &mut HashMap<String, usize>,
  pending_tone_assigns: &mut Vec<(Vec<String>, String)>,
) -> usize {
  if let Some(css) = &parsed.css_class {
    pending_tone_assigns.push((vec![parsed.id.clone()], css.clone()));
  }
  if let Some(&idx) = entity_index.get(&parsed.id) {
    if parsed.subtitle.is_some() {
      entities[idx].subtitle = parsed.subtitle.clone();
    }
    idx
  } else {
    let idx = entities.len();
    entity_index.insert(parsed.id.clone(), idx);
    entities.push(ErEntity {
      id: parsed.id.clone(),
      name: parsed.name.clone(),
      subtitle: parsed.subtitle.clone(),
      group: None,
      tone: None,
      columns: Vec::new(),
    });
    idx
  }
}

fn parse_er_column(line: &str) -> Option<ErColumn> {
  let trimmed = line.trim();
  if trimmed.is_empty() {
    return None;
  }

  // Extract optional trailing quoted comment (`"primary key"`).
  let (core, mut note) = if let Some(without_end) = trimmed.strip_suffix('"')
    && let Some(start_q) = without_end.rfind('"')
  {
    let comment = without_end[start_q + 1..].trim().to_owned();
    (
      without_end[..start_q].trim(),
      (!comment.is_empty()).then_some(comment),
    )
  } else {
    (trimmed, None)
  };

  let tokens = split_paren_aware_tokens(core);
  if tokens.is_empty() {
    return None;
  }

  let (raw_type, raw_name, key_tokens) = if tokens.len() >= 2 {
    (&tokens[0], &tokens[1], &tokens[2..])
  } else {
    // Single-token fallback: treat as column name with generic type.
    return Some(ErColumn {
      name: tokens[0].trim_end_matches('?').to_owned(),
      data_type: "TEXT".to_owned(),
      key: None,
      nullable: tokens[0].ends_with('?'),
      note,
    });
  };

  let mut nullable = raw_type.ends_with('?')
    || raw_name.ends_with('?')
    || note
      .as_deref()
      .is_some_and(|n| n.to_ascii_lowercase().contains("nullable"));
  let data_type = raw_type.trim_end_matches('?').to_owned();
  let name = raw_name.trim_end_matches('?').to_owned();

  let mut has_pk = false;
  let mut has_fk = false;
  let mut has_uk = false;
  for tok in key_tokens {
    for part in tok.split(',') {
      match part.trim().to_ascii_uppercase().as_str() {
        "PK" => has_pk = true,
        "FK" => has_fk = true,
        "UK" => has_uk = true,
        "NULL" | "NULLABLE" => nullable = true,
        _ => {}
      }
    }
  }

  let key = if has_pk {
    if has_fk {
      append_note(&mut note, "FK");
    }
    if has_uk {
      append_note(&mut note, "UK");
    }
    Some(ErKeyKind::Pk)
  } else if has_fk {
    if has_uk {
      append_note(&mut note, "UK");
    }
    Some(ErKeyKind::Fk)
  } else if has_uk {
    Some(ErKeyKind::Uk)
  } else {
    None
  };

  Some(ErColumn {
    name,
    data_type,
    key,
    nullable,
    note,
  })
}

fn append_note(note: &mut Option<String>, tag: &str) {
  match note {
    Some(existing) if !existing.contains(tag) => {
      existing.push_str(" · ");
      existing.push_str(tag);
    }
    None => *note = Some(tag.to_owned()),
    _ => {}
  }
}

fn split_paren_aware_tokens(s: &str) -> Vec<String> {
  let mut out = Vec::new();
  let mut cur = String::new();
  let mut depth = 0i32;
  for ch in s.chars() {
    match ch {
      '(' => {
        depth += 1;
        cur.push(ch);
      }
      ')' => {
        depth = (depth - 1).max(0);
        cur.push(ch);
      }
      c if c.is_whitespace() && depth == 0 => {
        if !cur.is_empty() {
          out.push(std::mem::take(&mut cur));
        }
      }
      _ => cur.push(ch),
    }
  }
  if !cur.is_empty() {
    out.push(cur);
  }
  out
}

fn find_brace_outside_quotes(s: &str, target: u8) -> Option<usize> {
  let bytes = s.as_bytes();
  let mut in_quotes = false;
  for (i, &b) in bytes.iter().enumerate() {
    if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
      in_quotes = !in_quotes;
    } else if !in_quotes && b == target {
      return Some(i);
    }
  }
  None
}

fn parse_er_relation(
  line: &str,
  seq: &mut usize,
  entities: &mut Vec<ErEntity>,
  entity_index: &mut HashMap<String, usize>,
  pending_tone_assigns: &mut Vec<(Vec<String>, String)>,
) -> Option<ErRelation> {
  let (rel_part, label_raw) = match split_single_colon(line) {
    Some((lhs, rhs)) => (lhs.trim(), Some(rhs.trim())),
    None => (line.trim(), None),
  };

  let (lhs_raw, from_card, identifying, to_card, rhs_raw) =
    parse_crows_foot_relation(rel_part).or_else(|| parse_english_er_relation(rel_part))?;

  let left_ent = parse_er_entity_ref(lhs_raw, seq);
  let right_ent = parse_er_entity_ref(rhs_raw, seq);
  if left_ent.id.is_empty() || right_ent.id.is_empty() {
    return None;
  }

  let from_idx = upsert_entity(&left_ent, entities, entity_index, pending_tone_assigns);
  let to_idx = upsert_entity(&right_ent, entities, entity_index, pending_tone_assigns);
  let from = entities[from_idx].id.clone();
  let to = entities[to_idx].id.clone();

  let label = label_raw.map(unquote_label).filter(|s| !s.is_empty());

  Some(ErRelation {
    id: None,
    from,
    to,
    from_card,
    to_card,
    label,
    identifying,
    from_side: None,
    to_side: None,
    corridor: None,
    tone: None,
    color: None,
    animated: None,
    line_style: None,
    start_marker: None,
    end_marker: None,
  })
}

/// Parses symbolic Mermaid Crow's-Foot operators such as `||--o{`, `}|..|{`, `|o--||`, `1|--0+`.
fn parse_crows_foot_relation(s: &str) -> Option<(&str, Cardinality, bool, Cardinality, &str)> {
  let bytes = s.as_bytes();
  if bytes.len() < 6 {
    return None;
  }
  let mut in_quotes = false;
  let mut i = 0;
  while i + 1 < bytes.len() {
    let b = bytes[i];
    if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
      in_quotes = !in_quotes;
      i += 1;
      continue;
    }
    if !in_quotes
      && ((b == b'-' && bytes[i + 1] == b'-') || (b == b'.' && bytes[i + 1] == b'.'))
      && i >= 2
      && i + 4 <= bytes.len()
    {
      let left_sym = s.get(i - 2..i)?;
      let right_sym = s.get(i + 2..i + 4)?;
      if let (Some(from_card), Some(to_card)) = (
        parse_cardinality_sym(left_sym),
        parse_cardinality_sym(right_sym),
      ) {
        let lhs = s[..i - 2].trim();
        let rhs = s[i + 4..].trim();
        if !lhs.is_empty() && !rhs.is_empty() {
          let identifying = b == b'-';
          return Some((lhs, from_card, identifying, to_card, rhs));
        }
      }
    }
    i += 1;
  }
  None
}

fn parse_cardinality_sym(sym: &str) -> Option<Cardinality> {
  match sym {
    "||" | "|1" | "1|" | "11" => Some(Cardinality::One),
    "|o" | "o|" | "|0" | "0|" => Some(Cardinality::ZeroOrOne),
    "}|" | "|{" | "1+" => Some(Cardinality::OneOrMore),
    "}o" | "o{" | "0+" => Some(Cardinality::ZeroOrMore),
    _ => None,
  }
}

/// Parses Mermaid v11 English ER syntax: `A only one to zero or more B` / `optionally to`.
fn parse_english_er_relation(s: &str) -> Option<(&str, Cardinality, bool, Cardinality, &str)> {
  let lower = s.to_ascii_lowercase();
  let (mid_pos, mid_len, identifying) = if let Some(p) = lower.find(" optionally to ") {
    (p, " optionally to ".len(), false)
  } else {
    let p = lower.find(" to ")?;
    (p, " to ".len(), true)
  };

  let lhs_full = s[..mid_pos].trim();
  let rhs_full = s[mid_pos + mid_len..].trim();
  let (lhs_ent, from_card) = strip_trailing_english_card(lhs_full)?;
  let (to_card, rhs_ent) = strip_leading_english_card(rhs_full)?;
  if lhs_ent.is_empty() || rhs_ent.is_empty() {
    return None;
  }
  Some((lhs_ent, from_card, identifying, to_card, rhs_ent))
}

const ENGLISH_CARDS: &[(&str, Cardinality)] = &[
  ("zero or more", Cardinality::ZeroOrMore),
  ("zero or one", Cardinality::ZeroOrOne),
  ("one or more", Cardinality::OneOrMore),
  ("only one", Cardinality::One),
  ("many", Cardinality::ZeroOrMore),
  ("one", Cardinality::One),
];

fn strip_trailing_english_card(s: &str) -> Option<(&str, Cardinality)> {
  let lower = s.to_ascii_lowercase();
  for &(phrase, card) in ENGLISH_CARDS {
    if lower.ends_with(phrase)
      && s.len() > phrase.len()
      && s.as_bytes()[s.len() - phrase.len() - 1].is_ascii_whitespace()
    {
      let cut = s.len() - phrase.len();
      return Some((s[..cut].trim(), card));
    }
  }
  None
}

fn strip_leading_english_card(s: &str) -> Option<(Cardinality, &str)> {
  let lower = s.to_ascii_lowercase();
  for &(phrase, card) in ENGLISH_CARDS {
    if lower.starts_with(phrase)
      && s.len() > phrase.len()
      && s.as_bytes()[phrase.len()].is_ascii_whitespace()
    {
      return Some((card, s[phrase.len()..].trim()));
    }
  }
  None
}
