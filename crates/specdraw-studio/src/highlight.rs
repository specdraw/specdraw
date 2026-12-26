//! Zero-dependency pure-Rust YAML, JSON & Mermaid syntax highlighter for Studio's code editors.
//!
//! Renders exact character-aligned HTML inside a `<pre><code>` layer positioned
//! directly beneath a transparent `<textarea>` so caret alignment, horizontal
//! scrolling, and mixed Latin/CJK monospace metrics stay pixel-locked with zero
//! `'unsafe-eval'` or external editor dependencies.

use crate::state::{EntityKind, SourceFormat};

/// Infers the best highlighting grammar for the live editor buffer so pasting
/// JSON while in YAML mode (or vice versa) immediately highlights accurately.
#[must_use]
pub fn detect_highlight_format(source: &str, fallback: SourceFormat) -> SourceFormat {
  let trimmed = source.trim_start();
  if trimmed.starts_with('{') || trimmed.starts_with('[') {
    SourceFormat::Json
  } else if trimmed.is_empty() {
    fallback
  } else {
    SourceFormat::Yaml
  }
}

/// Extracts a 1-based line number from `serde-saphyr` or `serde_json` syntax error strings
/// (e.g., `"at line 14 column 5"`, `"line 14, column 3"`).
#[must_use]
pub fn extract_error_line(parse_error: Option<&str>) -> Option<usize> {
  let err = parse_error?;
  let lower = err.to_ascii_lowercase();
  let bytes = lower.as_bytes();
  let needle = b"line ";
  let mut idx = 0;
  while idx + needle.len() < bytes.len() {
    if &bytes[idx..idx + needle.len()] == needle {
      let start = idx + needle.len();
      let mut end = start;
      while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
      }
      if end > start
        && let Ok(line) = lower[start..end].parse::<usize>()
        && line > 0
      {
        return Some(line);
      }
    }
    idx += 1;
  }
  None
}

/// Locates the 1-based inclusive `(start_line, end_line)` defining `entity_id`
/// in `source` (YAML or JSON), preferring definitions under `diagram` over
/// `overrides` and supporting both explicit `id` fields and synthetic `from->to`
/// edge keys across all 7 diagram kinds.
#[must_use]
pub fn locate_entity_line_range(
  source: &str,
  format: SourceFormat,
  entity_id: &str,
  kind: EntityKind,
) -> Option<(usize, usize)> {
  let trimmed_id = entity_id.trim();
  if trimmed_id.is_empty() || source.trim().is_empty() {
    return None;
  }
  match detect_highlight_format(source, format) {
    SourceFormat::Yaml => locate_yaml_entity(source, trimmed_id, kind),
    SourceFormat::Json => locate_json_entity(source, trimmed_id, kind),
  }
}

/// Renders line-by-line highlighted HTML for `source` in `format`, optionally
/// marking 1-based `error_line` with `.is-err` (highest priority) and
/// `selected_range` with `.is-selected`.
#[must_use]
pub fn highlight_ir_html(
  source: &str,
  format: SourceFormat,
  error_line: Option<usize>,
  selected_range: Option<(usize, usize)>,
) -> String {
  let effective = detect_highlight_format(source, format);
  let mut out = String::with_capacity(source.len().saturating_mul(2).max(64));
  let mut lines = source.split('\n').enumerate().peekable();

  while let Some((idx, line)) = lines.next() {
    let line_no = idx + 1;
    let is_last = lines.peek().is_none();
    let is_selected = selected_range.is_some_and(|(s, e)| line_no >= s && line_no <= e);
    if error_line == Some(line_no) {
      out.push_str(r#"<span class="hl-line is-err">"#);
    } else if is_selected {
      out.push_str(r#"<span class="hl-line is-selected">"#);
    } else {
      out.push_str(r#"<span class="hl-line">"#);
    }
    match effective {
      SourceFormat::Json => highlight_json_line(line, &mut out),
      SourceFormat::Yaml => highlight_yaml_line(line, &mut out),
    }
    if is_last && line.is_empty() {
      // Prevent HTML `<pre>` from collapsing a trailing empty line after `\n`.
      out.push(' ');
    }
    out.push_str("</span>");
    if !is_last {
      out.push('\n');
    }
  }
  out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MermaidDialect {
  Unknown,
  Flowchart,
  Sequence,
  Mindmap,
  Class,
  Er,
  State,
  C4,
  Gantt,
}

/// Renders line-by-line syntax-highlighted HTML for Mermaid diagram source
/// (`flowchart`/`graph`, `sequenceDiagram`, `mindmap`, `classDiagram`,
/// `erDiagram`, `stateDiagram-v2`, `C4Context`/`C4Container`/`C4Component`,
/// and `gantt`, including YAML frontmatter and `%%` comments),
/// optionally marking 1-based `error_line` with `.is-err`.
#[must_use]
pub fn highlight_mermaid_html(source: &str, error_line: Option<usize>) -> String {
  if source.is_empty() {
    return String::new();
  }

  let has_frontmatter = has_closed_yaml_frontmatter(source);
  let mut frontmatter_state: u8 = if has_frontmatter { 1 } else { 0 };
  let mut dialect = MermaidDialect::Unknown;

  let mut out = String::with_capacity(source.len().saturating_mul(2).max(64));
  let mut lines = source.split('\n').enumerate().peekable();

  while let Some((idx, line)) = lines.next() {
    let line_no = idx + 1;
    let is_last = lines.peek().is_none();
    if error_line == Some(line_no) {
      out.push_str(r#"<span class="hl-line is-err">"#);
    } else {
      out.push_str(r#"<span class="hl-line">"#);
    }

    let trimmed = line.trim();
    if frontmatter_state == 1 {
      // Opening `---` fence on line 1.
      highlight_mermaid_fence_line(line, &mut out);
      frontmatter_state = 2;
    } else if frontmatter_state == 2 {
      if trimmed == "---" {
        highlight_mermaid_fence_line(line, &mut out);
        frontmatter_state = 0;
      } else {
        highlight_yaml_line(line, &mut out);
      }
    } else {
      if dialect == MermaidDialect::Unknown && !trimmed.is_empty() && !trimmed.starts_with("%%") {
        dialect = detect_mermaid_dialect(trimmed);
      }
      highlight_mermaid_line(line, dialect, &mut out);
    }

    if is_last && line.is_empty() {
      // Prevent HTML `<pre>` from collapsing a trailing empty line after `\n`.
      out.push(' ');
    }
    out.push_str("</span>");
    if !is_last {
      out.push('\n');
    }
  }
  out
}

/// Renders the synchronized 1-based line-number gutter HTML for `source`.
#[must_use]
pub fn gutter_html(
  source: &str,
  error_line: Option<usize>,
  selected_range: Option<(usize, usize)>,
) -> String {
  let count = source.split('\n').count().max(1);
  let mut out = String::with_capacity(count * 32);
  for line_no in 1..=count {
    let is_selected = selected_range.is_some_and(|(s, e)| line_no >= s && line_no <= e);
    if error_line == Some(line_no) {
      out.push_str(r#"<div class="hl-ln is-err">"#);
    } else if is_selected {
      out.push_str(r#"<div class="hl-ln is-selected">"#);
    } else {
      out.push_str(r#"<div class="hl-ln">"#);
    }
    out.push_str(&line_no.to_string());
    out.push_str("</div>");
  }
  out
}

fn line_indent(line: &str) -> usize {
  line
    .bytes()
    .take_while(|&b| b == b' ' || b == b'\t')
    .count()
}

fn unquote_scalar(raw: &str) -> &str {
  let (val, _) = split_yaml_inline_comment(raw.trim());
  let val = val.trim();
  if val.len() >= 2
    && ((val.starts_with('"') && val.ends_with('"'))
      || (val.starts_with('\'') && val.ends_with('\'')))
  {
    &val[1..val.len() - 1]
  } else {
    val
  }
}

fn parse_yaml_kv(trimmed: &str) -> Option<(&str, &str)> {
  let body = trimmed
    .strip_prefix("- ")
    .map(str::trim_start)
    .unwrap_or(trimmed);
  let colon = find_yaml_mapping_colon(body)?;
  let key = unquote_scalar(&body[..colon]);
  let val = unquote_scalar(&body[colon + 1..]);
  Some((key, val))
}

fn extract_flow_field<'a>(line: &'a str, field: &str) -> Option<&'a str> {
  let brace_start = line.find('{')?;
  let brace_end = line.rfind('}')?;
  if brace_end <= brace_start {
    return None;
  }
  let inner = &line[brace_start + 1..brace_end];
  for part in inner.split(',') {
    if let Some((k, v)) = parse_yaml_kv(part.trim())
      && k == field
    {
      return Some(v);
    }
  }
  None
}

fn is_nested_collection_key(key: &str) -> bool {
  matches!(
    key,
    "children" | "nodes" | "subgraphs" | "states" | "items" | "fragments"
  )
}

fn parse_synthetic_edge_key(entity_id: &str) -> Option<(&str, &str, usize)> {
  let (from, rest) = entity_id.split_once("->")?;
  if from.is_empty() || rest.is_empty() {
    return None;
  }
  if let Some((to, idx_str)) = rest.rsplit_once('#')
    && let Ok(occ) = idx_str.parse::<usize>()
    && !to.is_empty()
  {
    Some((from, to, occ))
  } else {
    Some((from, rest, 0))
  }
}

fn yaml_block_range(lines: &[&str], match_idx: usize, kind: EntityKind) -> (usize, usize) {
  let matched = lines[match_idx];
  let matched_indent = line_indent(matched);
  let matched_trimmed = matched.trim_start();

  // Determine the enclosing YAML mapping/list-item start line and base indent.
  let (start_idx, stop_indent, is_list_item) = if matched_trimmed.starts_with("- ") {
    (match_idx, matched_indent, true)
  } else {
    let mut start = match_idx;
    let mut base_indent = matched_indent.saturating_sub(1);
    let mut found_list = false;
    let mut i = match_idx;
    while i > 0 {
      i -= 1;
      let prev = lines[i];
      let pt = prev.trim();
      if pt.is_empty() || pt.starts_with('#') {
        continue;
      }
      let pi = line_indent(prev);
      if pi < matched_indent {
        if prev.trim_start().starts_with("- ") {
          start = i;
          base_indent = pi;
          found_list = true;
        }
        break;
      }
      if pi == matched_indent {
        if prev.trim_start().starts_with("- ") {
          start = i;
          base_indent = pi;
          found_list = true;
          break;
        }
        start = i;
      }
    }
    (start, base_indent, found_list)
  };

  let mut end_idx = match_idx;
  for (i, &raw) in lines.iter().enumerate().skip(start_idx + 1) {
    let t = raw.trim();
    if t.is_empty() || t.starts_with('#') {
      continue;
    }
    let ind = line_indent(raw);
    if is_list_item {
      if ind <= stop_indent {
        break;
      }
    } else if ind <= stop_indent || (ind == matched_indent && raw.trim_start().starts_with("- ")) {
      break;
    }
    // Keep highlights scoped to an entity's own fields rather than painting huge child subtrees.
    if kind != EntityKind::Edge
      && let Some((k, v)) = parse_yaml_kv(raw.trim_start())
      && v.is_empty()
      && is_nested_collection_key(k)
    {
      break;
    }
    end_idx = i;
  }

  (start_idx + 1, end_idx + 1)
}

fn locate_yaml_entity(source: &str, entity_id: &str, kind: EntityKind) -> Option<(usize, usize)> {
  let lines: Vec<&str> = source.split('\n').collect();
  let mut section = "";
  let mut fallback_match: Option<(usize, usize)> = None;

  // Pass 1: explicit `id: <entity_id>` match (preferring `diagram:` over `overrides:`).
  for (idx, &line) in lines.iter().enumerate() {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
      continue;
    }
    let ind = line_indent(line);
    if ind == 0
      && let Some((k, _)) = parse_yaml_kv(trimmed)
    {
      section = k;
    }
    let id_val = parse_yaml_kv(trimmed)
      .and_then(|(k, v)| (k == "id").then_some(v))
      .or_else(|| extract_flow_field(trimmed, "id"));
    if id_val == Some(entity_id) {
      let range = yaml_block_range(&lines, idx, kind);
      if section != "overrides" {
        return Some(range);
      }
      if fallback_match.is_none() {
        fallback_match = Some(range);
      }
    }
  }

  // Pass 2: synthetic `from->to[#N]` edge key lookup inside `diagram:`.
  if kind == EntityKind::Edge
    && let Some((want_from, want_to, want_occ)) = parse_synthetic_edge_key(entity_id)
  {
    let mut section_2 = "";
    let mut seen = 0usize;
    let mut i = 0usize;
    while i < lines.len() {
      let line = lines[i];
      let trimmed = line.trim();
      if trimmed.is_empty() || trimmed.starts_with('#') {
        i += 1;
        continue;
      }
      let ind = line_indent(line);
      if ind == 0
        && let Some((k, _)) = parse_yaml_kv(trimmed)
      {
        section_2 = k;
      }
      if section_2 != "overrides" && trimmed.starts_with("- ") {
        let (start_line, end_line) = yaml_block_range(&lines, i, EntityKind::Edge);
        let mut from_val: Option<&str> = None;
        let mut to_val: Option<&str> = None;
        for &blk_line in &lines[(start_line - 1)..end_line] {
          let bt = blk_line.trim();
          if let Some((k, v)) = parse_yaml_kv(bt) {
            if k == "from" {
              from_val = Some(v);
            } else if k == "to" {
              to_val = Some(v);
            }
          }
          if from_val.is_none() {
            from_val = extract_flow_field(bt, "from");
          }
          if to_val.is_none() {
            to_val = extract_flow_field(bt, "to");
          }
        }
        if from_val == Some(want_from) && to_val == Some(want_to) {
          if seen == want_occ {
            return Some((start_line, end_line));
          }
          seen += 1;
        }
        i = end_line;
        continue;
      }
      i += 1;
    }
  }

  fallback_match
}

fn extract_json_kv<'a>(line: &'a str, key: &str) -> Option<&'a str> {
  let needle = format!("\"{key}\"");
  let pos = line.find(&needle)?;
  let after_key = line[pos + needle.len()..].trim_start();
  let after_colon = after_key.strip_prefix(':')?.trim_start();
  let rest = after_colon.strip_prefix('"')?;
  let bytes = rest.as_bytes();
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] == b'\\' && i + 1 < bytes.len() {
      i += 2;
      continue;
    }
    if bytes[i] == b'"' {
      return Some(&rest[..i]);
    }
    i += 1;
  }
  None
}

fn json_enclosing_object_range(
  lines: &[&str],
  match_idx: usize,
  kind: EntityKind,
) -> (usize, usize) {
  let mut start_idx = match_idx;
  let mut depth = 0i32;
  for i in (0..=match_idx).rev() {
    for b in lines[i].bytes().rev() {
      if b == b'}' {
        depth += 1;
      } else if b == b'{' {
        if depth == 0 {
          start_idx = i;
          break;
        }
        depth -= 1;
      }
    }
    if start_idx == i && lines[i].contains('{') && depth == 0 {
      break;
    }
  }

  let mut end_idx = match_idx;
  let mut fwd_depth = 0i32;
  for (i, &line) in lines.iter().enumerate().skip(start_idx) {
    if i > match_idx && kind != EntityKind::Edge && fwd_depth == 1 {
      let t = line.trim_start();
      if t.starts_with("\"children\"")
        || t.starts_with("\"nodes\"")
        || t.starts_with("\"subgraphs\"")
        || t.starts_with("\"states\"")
        || t.starts_with("\"items\"")
      {
        end_idx = i.saturating_sub(1).max(match_idx);
        return (start_idx + 1, end_idx + 1);
      }
    }
    for b in line.bytes() {
      if b == b'{' {
        fwd_depth += 1;
      } else if b == b'}' {
        fwd_depth -= 1;
        if fwd_depth <= 0 {
          end_idx = i;
          return (start_idx + 1, end_idx + 1);
        }
      }
    }
    end_idx = i;
  }

  (start_idx + 1, end_idx + 1)
}

fn locate_json_entity(source: &str, entity_id: &str, kind: EntityKind) -> Option<(usize, usize)> {
  let lines: Vec<&str> = source.split('\n').collect();
  let mut in_overrides = false;
  let mut overrides_depth = 0i32;
  let mut depth = 0i32;
  let mut fallback: Option<(usize, usize)> = None;

  for (idx, &line) in lines.iter().enumerate() {
    let trimmed = line.trim();
    if depth == 1 && trimmed.starts_with("\"overrides\"") {
      in_overrides = true;
      overrides_depth = depth;
    }
    if extract_json_kv(trimmed, "id") == Some(entity_id) {
      let range = json_enclosing_object_range(&lines, idx, kind);
      if !in_overrides {
        return Some(range);
      }
      if fallback.is_none() {
        fallback = Some(range);
      }
    }
    for b in line.bytes() {
      if b == b'{' {
        depth += 1;
      } else if b == b'}' {
        depth -= 1;
        if in_overrides && depth <= overrides_depth {
          in_overrides = false;
        }
      }
    }
  }

  if kind == EntityKind::Edge
    && let Some((want_from, want_to, want_occ)) = parse_synthetic_edge_key(entity_id)
  {
    let mut seen = 0usize;
    let mut in_ovr = false;
    let mut ovr_depth = 0i32;
    let mut d = 0i32;
    let mut i = 0usize;
    while i < lines.len() {
      let line = lines[i];
      let trimmed = line.trim();
      if d == 1 && trimmed.starts_with("\"overrides\"") {
        in_ovr = true;
        ovr_depth = d;
      }
      if !in_ovr && extract_json_kv(trimmed, "from") == Some(want_from) {
        let (s, e) = json_enclosing_object_range(&lines, i, EntityKind::Edge);
        let has_to = lines[(s - 1)..e]
          .iter()
          .any(|l| extract_json_kv(l.trim(), "to") == Some(want_to));
        if has_to {
          if seen == want_occ {
            return Some((s, e));
          }
          seen += 1;
        }
        i = e;
        continue;
      }
      for b in line.bytes() {
        if b == b'{' {
          d += 1;
        } else if b == b'}' {
          d -= 1;
          if in_ovr && d <= ovr_depth {
            in_ovr = false;
          }
        }
      }
      i += 1;
    }
  }

  fallback
}

fn push_escaped(out: &mut String, text: &str) {
  for ch in text.chars() {
    match ch {
      '&' => out.push_str("&amp;"),
      '<' => out.push_str("&lt;"),
      '>' => out.push_str("&gt;"),
      _ => out.push(ch),
    }
  }
}

fn push_span(out: &mut String, class: &str, text: &str) {
  if text.is_empty() {
    return;
  }
  out.push_str(r#"<span class=""#);
  out.push_str(class);
  out.push_str(r#"">"#);
  push_escaped(out, text);
  out.push_str("</span>");
}

fn highlight_json_line(line: &str, out: &mut String) {
  let bytes = line.as_bytes();
  let len = bytes.len();
  let mut i = 0;

  while i < len {
    let b = bytes[i];
    if b.is_ascii_whitespace() {
      let start = i;
      while i < len && bytes[i].is_ascii_whitespace() {
        i += 1;
      }
      push_escaped(out, &line[start..i]);
      continue;
    }

    if b == b'"' {
      let end = scan_double_quoted(bytes, i);
      let mut look = end;
      while look < len && bytes[look].is_ascii_whitespace() {
        look += 1;
      }
      let class = if look < len && bytes[look] == b':' {
        "hl-key"
      } else {
        "hl-str"
      };
      push_span(out, class, &line[i..end]);
      i = end;
      continue;
    }

    if matches!(b, b'{' | b'}' | b'[' | b']' | b':' | b',') {
      push_span(out, "hl-punct", &line[i..i + 1]);
      i += 1;
      continue;
    }

    if (b == b'-' || b.is_ascii_digit())
      && let Some(end) = scan_number(bytes, i)
    {
      push_span(out, "hl-num", &line[i..end]);
      i = end;
      continue;
    }

    if let Some(end) = match_keyword(bytes, i, &[b"true", b"false", b"null"]) {
      push_span(out, "hl-bool", &line[i..end]);
      i = end;
      continue;
    }

    let next = next_char_boundary(line, i);
    push_escaped(out, &line[i..next]);
    i = next;
  }
}

fn highlight_yaml_line(line: &str, out: &mut String) {
  let bytes = line.as_bytes();
  let len = bytes.len();
  let mut i = 0;

  // Preserve leading indentation verbatim.
  while i < len && matches!(bytes[i], b' ' | b'\t') {
    i += 1;
  }
  if i > 0 {
    push_escaped(out, &line[..i]);
  }
  if i >= len {
    return;
  }

  let rest = &line[i..];

  // Full-line comment.
  if rest.starts_with('#') {
    push_span(out, "hl-comment", rest);
    return;
  }

  // Document start/end marker.
  if i == 0
    && (rest == "---" || rest == "..." || rest.starts_with("--- ") || rest.starts_with("... "))
  {
    push_span(out, "hl-punct", &rest[..3]);
    highlight_yaml_value(&rest[3..], out);
    return;
  }

  // Sequence item marker `- ` or bare `-`.
  if let Some(after_dash) = rest.strip_prefix('-')
    && (after_dash.is_empty() || after_dash.starts_with(' ') || after_dash.starts_with('\t'))
  {
    push_span(out, "hl-punct", "-");
    highlight_yaml_after_dash(after_dash, out);
    return;
  }

  highlight_yaml_segment(rest, out);
}

fn highlight_yaml_after_dash(rest: &str, out: &mut String) {
  let ws_len = rest
    .bytes()
    .take_while(|&b| b == b' ' || b == b'\t')
    .count();
  if ws_len > 0 {
    push_escaped(out, &rest[..ws_len]);
  }
  let tail = &rest[ws_len..];
  if tail.is_empty() {
    return;
  }
  if tail.starts_with('#') {
    push_span(out, "hl-comment", tail);
    return;
  }
  highlight_yaml_segment(tail, out);
}

fn highlight_yaml_segment(segment: &str, out: &mut String) {
  if segment.starts_with('{') || segment.starts_with('[') {
    highlight_yaml_flow(segment, out);
    return;
  }

  if let Some(colon_idx) = find_yaml_mapping_colon(segment) {
    let key = &segment[..colon_idx];
    let after_colon = &segment[colon_idx + 1..];
    push_span(out, "hl-key", key);
    push_span(out, "hl-punct", ":");
    highlight_yaml_value(after_colon, out);
  } else {
    highlight_yaml_value(segment, out);
  }
}

fn highlight_yaml_value(raw: &str, out: &mut String) {
  if raw.is_empty() {
    return;
  }
  let ws_len = raw.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
  if ws_len > 0 {
    push_escaped(out, &raw[..ws_len]);
  }
  let rest = &raw[ws_len..];
  if rest.is_empty() {
    return;
  }
  if rest.starts_with('#') {
    push_span(out, "hl-comment", rest);
    return;
  }
  if rest.starts_with('{') || rest.starts_with('[') {
    highlight_yaml_flow(rest, out);
    return;
  }

  // Split trailing inline comment (` #...`) outside quotes.
  let (val_part, comment_part) = split_yaml_inline_comment(rest);
  let trimmed_end = val_part.trim_end_matches([' ', '\t']);
  let trailing_ws = &val_part[trimmed_end.len()..];

  highlight_yaml_scalar(trimmed_end, out);
  if !trailing_ws.is_empty() {
    push_escaped(out, trailing_ws);
  }
  if let Some(comment) = comment_part {
    push_span(out, "hl-comment", comment);
  }
}

fn highlight_yaml_scalar(scalar: &str, out: &mut String) {
  if scalar.is_empty() {
    return;
  }
  if (scalar.starts_with('"') && scalar.ends_with('"') && scalar.len() >= 2)
    || (scalar.starts_with('\'') && scalar.ends_with('\'') && scalar.len() >= 2)
    || scalar.starts_with('"')
    || scalar.starts_with('\'')
  {
    push_span(out, "hl-str", scalar);
    return;
  }
  if matches!(scalar, "true" | "false" | "null" | "~") {
    push_span(out, "hl-bool", scalar);
    return;
  }
  if is_yaml_number(scalar) {
    push_span(out, "hl-num", scalar);
    return;
  }
  if matches!(scalar, "|" | "|-" | "|+" | ">" | ">-" | ">+") {
    push_span(out, "hl-punct", scalar);
    return;
  }
  if scalar.starts_with('&') || scalar.starts_with('*') {
    push_span(out, "hl-key", scalar);
    return;
  }
  push_span(out, "hl-str", scalar);
}

fn highlight_yaml_flow(flow: &str, out: &mut String) {
  let bytes = flow.as_bytes();
  let len = bytes.len();
  let mut i = 0;

  while i < len {
    let b = bytes[i];
    if b.is_ascii_whitespace() {
      let start = i;
      while i < len && bytes[i].is_ascii_whitespace() {
        i += 1;
      }
      push_escaped(out, &flow[start..i]);
      continue;
    }

    if b == b'#' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
      push_span(out, "hl-comment", &flow[i..]);
      break;
    }

    if b == b'"' {
      let end = scan_double_quoted(bytes, i);
      let mut look = end;
      while look < len && bytes[look].is_ascii_whitespace() {
        look += 1;
      }
      let class = if look < len && bytes[look] == b':' {
        "hl-key"
      } else {
        "hl-str"
      };
      push_span(out, class, &flow[i..end]);
      i = end;
      continue;
    }

    if b == b'\'' {
      let end = scan_single_quoted(bytes, i);
      let mut look = end;
      while look < len && bytes[look].is_ascii_whitespace() {
        look += 1;
      }
      let class = if look < len && bytes[look] == b':' {
        "hl-key"
      } else {
        "hl-str"
      };
      push_span(out, class, &flow[i..end]);
      i = end;
      continue;
    }

    if matches!(b, b'{' | b'}' | b'[' | b']' | b':' | b',') {
      push_span(out, "hl-punct", &flow[i..i + 1]);
      i += 1;
      continue;
    }

    // Unquoted flow token up to delimiter or whitespace.
    let start = i;
    while i < len
      && !bytes[i].is_ascii_whitespace()
      && !matches!(bytes[i], b'{' | b'}' | b'[' | b']' | b':' | b',')
    {
      i = next_char_boundary(flow, i);
    }
    let token = &flow[start..i];
    let mut look = i;
    while look < len && bytes[look].is_ascii_whitespace() {
      look += 1;
    }
    if look < len && bytes[look] == b':' {
      push_span(out, "hl-key", token);
    } else if matches!(token, "true" | "false" | "null" | "~") {
      push_span(out, "hl-bool", token);
    } else if is_yaml_number(token) {
      push_span(out, "hl-num", token);
    } else {
      push_span(out, "hl-str", token);
    }
  }
}

fn find_yaml_mapping_colon(segment: &str) -> Option<usize> {
  let bytes = segment.as_bytes();
  let len = bytes.len();
  if len == 0 {
    return None;
  }
  let mut i = 0;
  if bytes[0] == b'"' {
    let end = scan_double_quoted(bytes, 0);
    if end < len && bytes[end] == b':' && (end + 1 == len || bytes[end + 1].is_ascii_whitespace()) {
      return Some(end);
    }
    return None;
  }
  if bytes[0] == b'\'' {
    let end = scan_single_quoted(bytes, 0);
    if end < len && bytes[end] == b':' && (end + 1 == len || bytes[end + 1].is_ascii_whitespace()) {
      return Some(end);
    }
    return None;
  }

  while i < len {
    let b = bytes[i];
    if matches!(b, b'{' | b'}' | b'[' | b']' | b'#') {
      return None;
    }
    if b == b':' && (i + 1 == len || bytes[i + 1] == b' ' || bytes[i + 1] == b'\t') {
      return (i > 0).then_some(i);
    }
    i = next_char_boundary(segment, i);
  }
  None
}

fn split_yaml_inline_comment(rest: &str) -> (&str, Option<&str>) {
  let bytes = rest.as_bytes();
  let len = bytes.len();
  let mut i = 0;
  let mut in_double = false;
  let mut in_single = false;

  while i < len {
    let b = bytes[i];
    if in_double {
      if b == b'\\' && i + 1 < len {
        i += 2;
        continue;
      }
      if b == b'"' {
        in_double = false;
      }
      i += 1;
      continue;
    }
    if in_single {
      if b == b'\'' {
        if i + 1 < len && bytes[i + 1] == b'\'' {
          i += 2;
          continue;
        }
        in_single = false;
      }
      i += 1;
      continue;
    }
    if b == b'"' {
      in_double = true;
      i += 1;
      continue;
    }
    if b == b'\'' {
      in_single = true;
      i += 1;
      continue;
    }
    if b == b'#' && i > 0 && matches!(bytes[i - 1], b' ' | b'\t') {
      return (&rest[..i], Some(&rest[i..]));
    }
    i += 1;
  }
  (rest, None)
}

fn scan_double_quoted(bytes: &[u8], start: usize) -> usize {
  let mut i = start + 1;
  while i < bytes.len() {
    if bytes[i] == b'\\' && i + 1 < bytes.len() {
      i += 2;
      continue;
    }
    if bytes[i] == b'"' {
      return i + 1;
    }
    i += 1;
  }
  bytes.len()
}

fn scan_single_quoted(bytes: &[u8], start: usize) -> usize {
  let mut i = start + 1;
  while i < bytes.len() {
    if bytes[i] == b'\'' {
      if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
        i += 2;
        continue;
      }
      return i + 1;
    }
    i += 1;
  }
  bytes.len()
}

fn scan_number(bytes: &[u8], start: usize) -> Option<usize> {
  let len = bytes.len();
  let mut i = start;
  if i < len && bytes[i] == b'-' {
    i += 1;
  }
  let digit_start = i;
  while i < len && bytes[i].is_ascii_digit() {
    i += 1;
  }
  if i == digit_start {
    return None;
  }
  if i < len && bytes[i] == b'.' {
    let frac_start = i + 1;
    let mut j = frac_start;
    while j < len && bytes[j].is_ascii_digit() {
      j += 1;
    }
    if j > frac_start {
      i = j;
    }
  }
  if i < len && matches!(bytes[i], b'e' | b'E') {
    let mut j = i + 1;
    if j < len && matches!(bytes[j], b'+' | b'-') {
      j += 1;
    }
    let exp_start = j;
    while j < len && bytes[j].is_ascii_digit() {
      j += 1;
    }
    if j > exp_start {
      i = j;
    }
  }
  if i < len && !bytes[i].is_ascii_whitespace() && !matches!(bytes[i], b',' | b'}' | b']') {
    return None;
  }
  Some(i)
}

fn is_yaml_number(token: &str) -> bool {
  let bytes = token.as_bytes();
  scan_number(bytes, 0) == Some(bytes.len())
}

fn match_keyword(bytes: &[u8], start: usize, keywords: &[&[u8]]) -> Option<usize> {
  for kw in keywords {
    let end = start + kw.len();
    if end <= bytes.len()
      && &bytes[start..end] == *kw
      && (end == bytes.len()
        || bytes[end].is_ascii_whitespace()
        || matches!(bytes[end], b',' | b'}' | b']'))
    {
      return Some(end);
    }
  }
  None
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
  let mut next = idx + 1;
  while next < s.len() && !s.is_char_boundary(next) {
    next += 1;
  }
  next.min(s.len())
}

fn has_closed_yaml_frontmatter(source: &str) -> bool {
  let mut lines = source.split('\n');
  let Some(first) = lines.next() else {
    return false;
  };
  if first.trim() != "---" {
    return false;
  }
  lines.any(|line| line.trim() == "---")
}

fn highlight_mermaid_fence_line(line: &str, out: &mut String) {
  let indent = line_indent(line);
  if indent > 0 {
    push_escaped(out, &line[..indent]);
  }
  let rest = &line[indent..];
  if let Some(after) = rest.strip_prefix("---") {
    push_span(out, "hl-punct", "---");
    if !after.is_empty() {
      push_escaped(out, after);
    }
  } else {
    push_escaped(out, rest);
  }
}

fn detect_mermaid_dialect(trimmed: &str) -> MermaidDialect {
  let first = trimmed.split_whitespace().next().unwrap_or("");
  match first {
    "flowchart" | "graph" => MermaidDialect::Flowchart,
    "sequenceDiagram" => MermaidDialect::Sequence,
    "mindmap" => MermaidDialect::Mindmap,
    "classDiagram" | "classDiagram-v2" => MermaidDialect::Class,
    "erDiagram" => MermaidDialect::Er,
    "stateDiagram" | "stateDiagram-v2" => MermaidDialect::State,
    "C4Context" | "C4Container" | "C4Component" | "C4Dynamic" | "C4Deployment" => {
      MermaidDialect::C4
    }
    "gantt" => MermaidDialect::Gantt,
    _ => MermaidDialect::Unknown,
  }
}

fn split_mermaid_inline_comment(rest: &str) -> (&str, Option<&str>) {
  let bytes = rest.as_bytes();
  let len = bytes.len();
  let mut i = 0;
  let mut in_double = false;

  while i < len {
    let b = bytes[i];
    if in_double {
      if b == b'\\' && i + 1 < len {
        i += 2;
        continue;
      }
      if b == b'"' {
        in_double = false;
      }
      i += 1;
      continue;
    }
    if b == b'"' {
      in_double = true;
      i += 1;
      continue;
    }
    if b == b'%' && i + 1 < len && bytes[i + 1] == b'%' {
      return (&rest[..i], Some(&rest[i..]));
    }
    i += 1;
  }
  (rest, None)
}

fn highlight_mermaid_line(line: &str, dialect: MermaidDialect, out: &mut String) {
  let indent = line_indent(line);
  if indent > 0 {
    push_escaped(out, &line[..indent]);
  }
  let rest = &line[indent..];
  if rest.is_empty() {
    return;
  }

  if rest.starts_with("%%{") {
    push_span(out, "hl-bool", rest);
    return;
  }
  if rest.starts_with("%%") {
    push_span(out, "hl-comment", rest);
    return;
  }

  let (code, comment) = split_mermaid_inline_comment(rest);
  let bytes = code.as_bytes();
  let len = bytes.len();
  let mut i = 0;
  let mut is_first_token = true;
  let mut seen_arrow = false;

  while i < len {
    let b = bytes[i];
    if b.is_ascii_whitespace() {
      let start = i;
      while i < len && bytes[i].is_ascii_whitespace() {
        i += 1;
      }
      push_escaped(out, &code[start..i]);
      continue;
    }

    // After a relationship/message/transition arrow, highlight `: message/label` as string.
    if seen_arrow
      && b == b':'
      && matches!(
        dialect,
        MermaidDialect::Sequence
          | MermaidDialect::Class
          | MermaidDialect::Er
          | MermaidDialect::State
      )
    {
      push_span(out, "hl-punct", ":");
      i += 1;
      let ws_start = i;
      while i < len && bytes[i].is_ascii_whitespace() {
        i += 1;
      }
      if i > ws_start {
        push_escaped(out, &code[ws_start..i]);
      }
      if i < len {
        let tail = &code[i..];
        let trimmed_end = tail.trim_end_matches([' ', '\t']);
        if !trimmed_end.is_empty() {
          push_span(out, "hl-str", trimmed_end);
        }
        if trimmed_end.len() < tail.len() {
          push_escaped(out, &tail[trimmed_end.len()..]);
        }
      }
      break;
    }

    // Quoted strings (`"..."`).
    if b == b'"' {
      let end = scan_double_quoted(bytes, i);
      push_span(out, "hl-str", &code[i..end]);
      i = end;
      is_first_token = false;
      continue;
    }

    let tail = &code[i..];

    // Mermaid class shorthand `:::className` and `::icon(...)`.
    if let Some(after_colons) = tail.strip_prefix(":::") {
      let id_len = after_colons
        .bytes()
        .take_while(|&c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        .count();
      let end = i + 3 + id_len;
      push_span(out, "hl-bool", &code[i..end]);
      i = end;
      is_first_token = false;
      continue;
    }
    if tail.starts_with("::icon(")
      && let Some(close) = tail[7..].find(')')
    {
      let end = i + 7 + close + 1;
      push_span(out, "hl-bool", &code[i..end]);
      i = end;
      is_first_token = false;
      continue;
    }

    // State start/end pseudostate `[*]`.
    if tail.starts_with("[*]") {
      push_span(out, "hl-bool", "[*]");
      i += 3;
      is_first_token = false;
      continue;
    }

    // ER crow's-foot connectors (e.g. `||--o{`, `||..o{`, `}|--||`, `}o--o{`).
    if dialect == MermaidDialect::Er
      && let Some(er_len) = scan_er_connector(tail)
    {
      push_span(out, "hl-num", &code[i..i + er_len]);
      i += er_len;
      seen_arrow = true;
      is_first_token = false;
      continue;
    }

    // Arrows & connectors (must run before stereotypes so `<<->>` / `<<-->>` match as arrows).
    let prev_byte = i.checked_sub(1).map(|p| bytes[p]);
    if let Some(arrow_len) = scan_mermaid_arrow(tail, prev_byte, dialect) {
      push_span(out, "hl-num", &code[i..i + arrow_len]);
      i += arrow_len;
      seen_arrow = true;
      is_first_token = false;
      continue;
    }

    // Stereotypes & annotations (`<<interface>>`, `<<service>>`, `<<choice>>`, ...).
    if let Some(stereo_len) = scan_mermaid_stereotype(tail) {
      push_span(out, "hl-bool", &code[i..i + stereo_len]);
      i += stereo_len;
      is_first_token = false;
      continue;
    }

    // Hex colors (`#rgb`, `#rrggbb`, `#rrggbbaa`).
    if b == b'#'
      && let Some(hex_len) = scan_hex_color(bytes, i)
    {
      push_span(out, "hl-str", &code[i..i + hex_len]);
      i += hex_len;
      is_first_token = false;
      continue;
    }

    // Flowchart pipe edge label `|...|`.
    if b == b'|'
      && (dialect == MermaidDialect::Flowchart || seen_arrow)
      && let Some(close) = tail[1..].find('|')
    {
      push_span(out, "hl-punct", "|");
      let inner = &tail[1..1 + close];
      if !inner.is_empty() {
        push_span(out, "hl-str", inner);
      }
      push_span(out, "hl-punct", "|");
      i += close + 2;
      is_first_token = false;
      continue;
    }

    // Flowchart & Mindmap node shape delimiters with inline label text.
    if matches!(dialect, MermaidDialect::Flowchart | MermaidDialect::Mindmap)
      && let Some((open_len, inner_len, close_len)) =
        scan_mermaid_shape_label(tail, prev_byte, dialect)
    {
      let open_end = i + open_len;
      let inner_end = open_end + inner_len;
      let close_end = inner_end + close_len;
      push_span(out, "hl-punct", &code[i..open_end]);
      if inner_len > 0 {
        push_span(out, "hl-str", &code[open_end..inner_end]);
      }
      push_span(out, "hl-punct", &code[inner_end..close_end]);
      i = close_end;
      is_first_token = false;
      continue;
    }

    // Class member visibility prefix (`+`, `-`, `#`, `~`) at start of member line.
    if dialect == MermaidDialect::Class
      && is_first_token
      && matches!(b, b'+' | b'-' | b'#' | b'~')
      && i + 1 < len
      && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_')
    {
      push_span(out, "hl-bool", &code[i..i + 1]);
      i += 1;
      is_first_token = false;
      continue;
    }

    // Standalone numbers.
    if b.is_ascii_digit()
      && prev_byte.is_none_or(|p| !p.is_ascii_alphanumeric() && p != b'_')
      && let Some(num_end) = scan_mermaid_number(bytes, i)
    {
      push_span(out, "hl-num", &code[i..num_end]);
      i = num_end;
      is_first_token = false;
      continue;
    }

    // ASCII identifier / keyword tokens.
    if b.is_ascii_alphabetic() || b == b'_' {
      let start = i;
      i += 1;
      while i < len {
        let ch = bytes[i];
        if ch.is_ascii_alphanumeric() || ch == b'_' || (ch == b'-' && is_identifier_hyphen(code, i))
        {
          i += 1;
        } else {
          break;
        }
      }
      let word = &code[start..i];
      let followed_by_colon = i < len && bytes[i] == b':';
      if is_mermaid_keyword(word)
        || (followed_by_colon && is_mermaid_style_key(word))
        || (dialect == MermaidDialect::Er
          && is_first_token
          && indent > 0
          && is_er_column_type(word))
      {
        push_span(out, "hl-key", word);
      } else if is_mermaid_constant(word) {
        push_span(out, "hl-bool", word);
      } else {
        push_escaped(out, word);
      }
      is_first_token = false;
      continue;
    }

    // Punctuation delimiters.
    if matches!(
      b,
      b'{' | b'}' | b'[' | b']' | b'(' | b')' | b':' | b',' | b';' | b'/' | b'~' | b'|'
    ) {
      push_span(out, "hl-punct", &code[i..i + 1]);
      i += 1;
      is_first_token = false;
      continue;
    }

    let next = next_char_boundary(code, i);
    push_escaped(out, &code[i..next]);
    i = next;
    is_first_token = false;
  }

  if let Some(c) = comment {
    let class = if c.starts_with("%%{") {
      "hl-bool"
    } else {
      "hl-comment"
    };
    push_span(out, class, c);
  }
}

fn is_identifier_hyphen(code: &str, idx: usize) -> bool {
  let bytes = code.as_bytes();
  // Never consume `-` if it begins an arrow (`->`, `--`, `-.`, `-x`, `-)`).
  let Some(&next) = bytes.get(idx + 1) else {
    return false;
  };
  if !next.is_ascii_alphanumeric() {
    return false;
  }
  // Avoid eating `-x` sequence cross-arrow (e.g. `User-xAPI` -> wait: `-x ` or `-x` followed by space/colon).
  if next == b'x' && bytes.get(idx + 2).is_none_or(|&b| b.is_ascii_whitespace()) {
    return false;
  }
  true
}

fn is_mermaid_keyword(word: &str) -> bool {
  matches!(
    word,
    "flowchart"
      | "graph"
      | "sequenceDiagram"
      | "mindmap"
      | "classDiagram"
      | "classDiagram-v2"
      | "erDiagram"
      | "stateDiagram"
      | "stateDiagram-v2"
      | "C4Context"
      | "C4Container"
      | "C4Component"
      | "C4Dynamic"
      | "C4Deployment"
      | "gantt"
      | "dateFormat"
      | "axisFormat"
      | "tickInterval"
      | "todayMarker"
      | "excludes"
      | "includes"
      | "weekday"
      | "weekend"
      | "section"
      | "after"
      | "until"
      | "Person"
      | "Person_Ext"
      | "System"
      | "System_Ext"
      | "SystemDb"
      | "SystemDb_Ext"
      | "SystemQueue"
      | "SystemQueue_Ext"
      | "Container"
      | "Container_Ext"
      | "ContainerDb"
      | "ContainerDb_Ext"
      | "ContainerQueue"
      | "ContainerQueue_Ext"
      | "Component"
      | "Component_Ext"
      | "ComponentDb"
      | "ComponentDb_Ext"
      | "ComponentQueue"
      | "ComponentQueue_Ext"
      | "Enterprise_Boundary"
      | "System_Boundary"
      | "Container_Boundary"
      | "Boundary"
      | "Rel"
      | "Rel_D"
      | "Rel_U"
      | "Rel_L"
      | "Rel_R"
      | "Rel_Back"
      | "BiRel"
      | "RelIndex"
      | "UpdateElementStyle"
      | "UpdateRelStyle"
      | "UpdateLayoutConfig"
      | "title"
      | "direction"
      | "subgraph"
      | "end"
      | "participant"
      | "actor"
      | "autonumber"
      | "activate"
      | "deactivate"
      | "loop"
      | "alt"
      | "else"
      | "opt"
      | "par"
      | "and"
      | "critical"
      | "option"
      | "break"
      | "rect"
      | "Note"
      | "note"
      | "over"
      | "box"
      | "create"
      | "destroy"
      | "namespace"
      | "class"
      | "state"
      | "as"
      | "style"
      | "classDef"
      | "linkStyle"
      | "click"
      | "accTitle"
      | "accDescr"
  )
}

fn is_mermaid_style_key(word: &str) -> bool {
  matches!(
    word,
    "fill"
      | "stroke"
      | "color"
      | "stroke-width"
      | "stroke-dasharray"
      | "font-size"
      | "font-weight"
      | "rx"
      | "ry"
  )
}

fn is_mermaid_constant(word: &str) -> bool {
  matches!(
    word,
    "TB"
      | "TD"
      | "LR"
      | "RL"
      | "BT"
      | "PK"
      | "FK"
      | "UK"
      | "entry"
      | "exit"
      | "true"
      | "false"
      | "done"
      | "active"
      | "crit"
      | "milestone"
      | "vert"
  )
}

fn is_er_column_type(word: &str) -> bool {
  matches!(
    word.to_ascii_lowercase().as_str(),
    "uuid"
      | "varchar"
      | "char"
      | "text"
      | "string"
      | "int"
      | "integer"
      | "bigint"
      | "smallint"
      | "float"
      | "double"
      | "decimal"
      | "numeric"
      | "bool"
      | "boolean"
      | "date"
      | "time"
      | "timestamp"
      | "timestamptz"
      | "json"
      | "jsonb"
      | "bytea"
  )
}

fn is_er_card_pair(pair: &[u8]) -> bool {
  matches!(pair, b"||" | b"|o" | b"o|" | b"}|" | b"|{" | b"}o" | b"o{")
}

fn scan_er_connector(tail: &str) -> Option<usize> {
  let bytes = tail.as_bytes();
  if bytes.len() < 6 {
    return None;
  }
  if is_er_card_pair(&bytes[0..2])
    && (&bytes[2..4] == b"--" || &bytes[2..4] == b"..")
    && is_er_card_pair(&bytes[4..6])
  {
    return Some(6);
  }
  None
}

fn scan_mermaid_arrow(tail: &str, prev_byte: Option<u8>, dialect: MermaidDialect) -> Option<usize> {
  const LONG_ARROWS: &[&str] = &[
    "<<-->>", "<<->>", "<-.->", "-.->", "-.-x", "-.-o", "<==>", "<-->", "<..>", "<|--", "<|..",
    "--|>", "..|>", "*--*", "o--o", "x--x", "-->>", "->>", "==>", "===", "-->", "<--", "---",
    "-.-", "--x", "--o", "x--", "o--", "*--", "--*", "..>", "<..", "--)",
  ];
  for &op in LONG_ARROWS {
    if let Some(after) = tail.strip_prefix(op) {
      // Avoid matching `o--` inside a word like `foo--bar`; require non-alnum before `o`/`x`.
      if (op.starts_with('o') || op.starts_with('x'))
        && prev_byte.is_some_and(|p| p.is_ascii_alphanumeric() || p == b'_')
      {
        continue;
      }
      // Avoid matching `--o` / `--x` if followed by identifier char (e.g. `--option`).
      if (op.ends_with('o') || op.ends_with('x'))
        && after
          .as_bytes()
          .first()
          .is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'_')
      {
        continue;
      }
      return Some(op.len());
    }
  }

  // Sequence 2-char arrows (`->`, `-x`, `-)`).
  if dialect == MermaidDialect::Sequence {
    for &op in &["->", "-x", "-)"] {
      if tail.starts_with(op) {
        return Some(op.len());
      }
    }
  }

  // Bare 2-char `--` or `..` connectors when surrounded by whitespace (e.g. `A -- B`, `A .. B`).
  if prev_byte.is_some_and(|p| p.is_ascii_whitespace()) {
    for &op in &["--", ".."] {
      if let Some(after) = tail.strip_prefix(op)
        && after
          .as_bytes()
          .first()
          .is_none_or(|&c| c.is_ascii_whitespace())
      {
        return Some(2);
      }
    }
  }

  None
}

fn scan_mermaid_stereotype(tail: &str) -> Option<usize> {
  if !tail.starts_with("<<") {
    return None;
  }
  let close = tail[2..].find(">>")?;
  if close == 0 {
    return None;
  }
  let inner = &tail[2..2 + close];
  if inner
    .bytes()
    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b' '))
  {
    Some(close + 4)
  } else {
    None
  }
}

fn scan_hex_color(bytes: &[u8], start: usize) -> Option<usize> {
  let mut i = start + 1;
  while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
    i += 1;
  }
  let digits = i - (start + 1);
  if matches!(digits, 3 | 6 | 8)
    && bytes
      .get(i)
      .is_none_or(|&b| !b.is_ascii_alphanumeric() && b != b'_')
  {
    Some(1 + digits)
  } else {
    None
  }
}

fn scan_mermaid_number(bytes: &[u8], start: usize) -> Option<usize> {
  let mut i = start;
  while i < bytes.len() && bytes[i].is_ascii_digit() {
    i += 1;
  }
  if i == start {
    return None;
  }
  if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
    i += 1;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
      i += 1;
    }
  }
  // Optional CSS unit suffix (`px`, `em`, `%`) in style directives.
  if bytes.get(i..i + 2) == Some(b"px") {
    i += 2;
  }
  if bytes
    .get(i)
    .is_some_and(|&b| b.is_ascii_alphanumeric() || b == b'_')
  {
    return None;
  }
  Some(i)
}

fn scan_mermaid_shape_label(
  tail: &str,
  prev_byte: Option<u8>,
  dialect: MermaidDialect,
) -> Option<(usize, usize, usize)> {
  // In flowchart, node shape brackets immediately follow a node identifier (no leading space),
  // avoiding false matches on standalone `{` block openers.
  if dialect == MermaidDialect::Flowchart
    && !prev_byte.is_some_and(|p| p.is_ascii_alphanumeric() || p == b'_')
  {
    return None;
  }

  let pairs: &[(&str, &str)] = match dialect {
    MermaidDialect::Mindmap => &[
      ("((", "))"),
      ("))", "(("),
      ("([", "])"),
      ("{{", "}}"),
      ("[", "]"),
      ("(", ")"),
      (")", "("),
    ],
    _ => &[
      ("([", "])"),
      ("[(", ")]"),
      ("((", "))"),
      ("{{", "}}"),
      ("[/", "/]"),
      ("[\\", "\\]"),
      ("[[", "]]"),
      ("[", "]"),
      ("{", "}"),
      ("(", ")"),
    ],
  };

  for &(open, close) in pairs {
    if let Some(after_open) = tail.strip_prefix(open) {
      // Find matching closing delimiter on the same line, respecting double quotes.
      let bytes = after_open.as_bytes();
      let close_bytes = close.as_bytes();
      let mut j = 0;
      let mut in_double = false;
      while j + close_bytes.len() <= bytes.len() {
        let b = bytes[j];
        if in_double {
          if b == b'\\' && j + 1 < bytes.len() {
            j += 2;
            continue;
          }
          if b == b'"' {
            in_double = false;
          }
          j += 1;
          continue;
        }
        if b == b'"' {
          in_double = true;
          j += 1;
          continue;
        }
        if &bytes[j..j + close_bytes.len()] == close_bytes {
          return Some((open.len(), j, close.len()));
        }
        j += 1;
      }
    }
  }
  None
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Strips all HTML tags and unescapes `&lt;` / `&gt;` / `&amp;` to guarantee
  /// character-for-character alignment with the underlying `<textarea>` text.
  fn strip_html_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
      if ch == '<' {
        in_tag = true;
      } else if ch == '>' {
        in_tag = false;
      } else if !in_tag {
        out.push(ch);
      }
    }
    out
      .replace("&lt;", "<")
      .replace("&gt;", ">")
      .replace("&amp;", "&")
  }

  #[test]
  fn yaml_highlighter_classifies_keys_strings_numbers_bools_flow_and_comments() {
    let yaml = concat!(
      "# SpecDraw header\n",
      "version: \"0.1\"\n",
      "meta:\n",
      "  title: \"支付 <核心> & 结算\" # inline note\n",
      "theme:\n",
      "  tokens:\n",
      "    accent: \"#2563EB\"\n",
      "diagram:\n",
      "  nodes:\n",
      "    - { id: \"n1\", span: 4.5, featured: true, note: null }\n",
    );

    let html = highlight_ir_html(yaml, SourceFormat::Yaml, Some(4), None);
    assert!(html.contains(r#"<span class="hl-comment"># SpecDraw header</span>"#));
    assert!(html.contains(r#"<span class="hl-key">version</span><span class="hl-punct">:</span> <span class="hl-str">"0.1"</span>"#));
    assert!(html.contains(r#"<span class="hl-line is-err">"#));
    assert!(html.contains(r#"&lt;核心&gt; &amp; 结算"#));
    assert!(html.contains(r#"<span class="hl-comment"># inline note</span>"#));
    // Hex color inside double quotes MUST stay hl-str, never hl-comment.
    assert!(html.contains(r##"<span class="hl-str">"#2563EB"</span>"##));
    // Flow object tokens.
    assert!(html.contains(r#"<span class="hl-key">id</span>"#));
    assert!(html.contains(r#"<span class="hl-num">4.5</span>"#));
    assert!(html.contains(r#"<span class="hl-bool">true</span>"#));
    assert!(html.contains(r#"<span class="hl-bool">null</span>"#));

    // Character-exact alignment invariant (trailing space on final empty line allowed).
    let stripped = strip_html_tags(&html);
    assert_eq!(stripped.trim_end_matches(' '), yaml);
  }

  #[test]
  fn json_highlighter_distinguishes_keys_from_string_values_and_escapes_html() {
    let json = "{\n  \"version\": \"0.1\",\n  \"count\": -42.5,\n  \"ok\": true,\n  \"empty\": null,\n  \"label\": \"A -> <B> & \\\"C\\\"\"\n}";
    let html = highlight_ir_html(json, SourceFormat::Json, Some(3), None);

    assert!(html.contains(r#"<span class="hl-key">"version"</span>"#));
    assert!(html.contains(r#"<span class="hl-str">"0.1"</span>"#));
    assert!(html.contains(r#"<span class="hl-num">-42.5</span>"#));
    assert!(html.contains(r#"<span class="hl-bool">true</span>"#));
    assert!(html.contains(r#"<span class="hl-bool">null</span>"#));
    assert!(html.contains(r#"<span class="hl-line is-err">"#));
    assert!(html.contains("&lt;B&gt; &amp;"));
    assert_eq!(strip_html_tags(&html), json);
  }

  #[test]
  fn extract_error_line_parses_yaml_and_json_diagnostics() {
    assert_eq!(
      extract_error_line(Some("YAML parse error: invalid type at line 18, column 5")),
      Some(18)
    );
    assert_eq!(
      extract_error_line(Some("JSON parse error: expected `,` at line 7 column 12")),
      Some(7)
    );
    assert_eq!(extract_error_line(Some("unknown failure")), None);
    assert_eq!(extract_error_line(None), None);
  }

  #[test]
  fn gutter_html_emits_exact_line_numbers_and_marks_error_line() {
    let g = gutter_html("a\nb\nc", Some(2), Some((2, 3)));
    assert!(g.contains(r#"<div class="hl-ln">1</div>"#));
    assert!(g.contains(r#"<div class="hl-ln is-err">2</div>"#));
    assert!(g.contains(r#"<div class="hl-ln is-selected">3</div>"#));
  }

  #[test]
  fn locate_entity_line_range_covers_all_seven_diagram_kinds_in_yaml_and_json() {
    use specdraw_core::ir::{Diagram, DiagramKind, Document};
    use specdraw_core::templates::starter_yaml;

    for kind in DiagramKind::ALL {
      let yaml = starter_yaml(kind, "sync-test");
      let doc = Document::parse(&yaml).expect("parse template");
      let entity_id = match &doc.diagram {
        Diagram::Arch(a) => a.layers[0].nodes[0].id.clone(),
        Diagram::Mindmap(m) => m.root.id.clone(),
        Diagram::Sequence(s) => s.participants[0].id.clone(),
        Diagram::Flowchart(f) => f.nodes[0].id.clone(),
        Diagram::Class(c) => c.classes[0].id.clone(),
        Diagram::Er(e) => e.entities[0].id.clone(),
        Diagram::State(st) => st.states[0].id.clone(),
        Diagram::C4(c4) => c4.elements[0].id.clone(),
        Diagram::Gantt(g) => g.tasks[0].id.clone(),
      };

      let yaml_range =
        locate_entity_line_range(&yaml, SourceFormat::Yaml, &entity_id, EntityKind::Node);
      assert!(
        yaml_range.is_some(),
        "YAML locator must find `{entity_id}` in {kind:?} template"
      );
      let (ys, ye) = yaml_range.expect("yaml range");
      assert!(ys >= 1 && ye >= ys, "invalid YAML range ({ys}, {ye})");
      let yaml_html = highlight_ir_html(&yaml, SourceFormat::Yaml, None, Some((ys, ye)));
      assert!(yaml_html.contains(r#"<span class="hl-line is-selected">"#));

      let json = doc.to_json_pretty().expect("serialize JSON");
      let json_range =
        locate_entity_line_range(&json, SourceFormat::Json, &entity_id, EntityKind::Node);
      assert!(
        json_range.is_some(),
        "JSON locator must find `{entity_id}` in {kind:?} template"
      );
      let (js, je) = json_range.expect("json range");
      assert!(js >= 1 && je >= js, "invalid JSON range ({js}, {je})");
    }

    // Synthetic `from->to` edge key & skipping `overrides` section in favor of `diagram`.
    let yaml_with_override = concat!(
      "version: \"0.1\"\n",
      "meta:\n  slug: demo\n  title: Demo\n",
      "diagram:\n  kind: flowchart\n  nodes:\n    - id: start\n      label: Start\n    - id: auth\n      label: Auth\n",
      "  edges:\n    - from: start\n      to: auth\n      label: OK\n",
      "overrides:\n  nodes:\n    start:\n      dx: 16\n",
    );
    let node_range = locate_entity_line_range(
      yaml_with_override,
      SourceFormat::Yaml,
      "start",
      EntityKind::Node,
    );
    assert_eq!(node_range, Some((8, 9)));
    let edge_range = locate_entity_line_range(
      yaml_with_override,
      SourceFormat::Yaml,
      "start->auth",
      EntityKind::Edge,
    );
    assert_eq!(edge_range, Some((13, 15)));

    // Error line takes visual precedence over selected range.
    let html = highlight_ir_html(
      "a: 1\nb: 2\nc: 3",
      SourceFormat::Yaml,
      Some(2),
      Some((1, 3)),
    );
    let lines: Vec<&str> = html.split('\n').collect();
    assert!(lines[0].contains("is-selected"));
    assert!(lines[1].contains("is-err") && !lines[1].contains("is-selected"));
    assert!(lines[2].contains("is-selected"));
  }

  #[test]
  fn mermaid_highlighter_preserves_exact_text_across_all_six_grammars() {
    let flow = "flowchart TB\n  %% primary path\n  start([Start Order]) ==> auth[API Auth]\n  auth -->|OK| risk{Risk <Check> & Verify}\n  risk -.->|High| rev[/Manual Review/]\n  style start fill:#dcfce7,stroke:#10b981,stroke-width:2px\n";
    let seq = "sequenceDiagram\n  autonumber\n  actor User\n  participant API as Gateway\n  User->>API: POST /orders\n  API-->>User: 201 Created\n";
    let mindmap = include_str!("../../../fixtures/mermaid/specdraw-mindmap.mmd");
    let class_src = include_str!("../../../fixtures/mermaid/payment-class.mmd");
    let er_src = include_str!("../../../fixtures/mermaid/saas-billing-er.mmd");
    let state_src = include_str!("../../../fixtures/mermaid/order-state.mmd");
    let c4_src = include_str!("../../../fixtures/mermaid/c4-containers.mmd");

    for (name, src) in [
      ("flowchart", flow),
      ("sequence", seq),
      ("mindmap", mindmap),
      ("class", class_src),
      ("er", er_src),
      ("state", state_src),
      ("c4", c4_src),
    ] {
      let html = highlight_mermaid_html(src, Some(2));
      assert!(
        html.contains(r#"<span class="hl-line is-err">"#),
        "{name}: must mark requested error line"
      );
      let stripped = strip_html_tags(&html);
      assert_eq!(
        stripped.trim_end_matches(' '),
        src,
        "{name}: highlighted HTML text must match source character-for-character"
      );
    }

    // Spot-check semantic token classification across dialects.
    let flow_html = highlight_mermaid_html(flow, None);
    assert!(flow_html.contains(r#"<span class="hl-key">flowchart</span>"#));
    assert!(flow_html.contains(r#"<span class="hl-bool">TB</span>"#));
    assert!(flow_html.contains(r#"<span class="hl-comment">%% primary path</span>"#));
    assert!(flow_html.contains(r#"<span class="hl-str">Start Order</span>"#));
    assert!(flow_html.contains(r#"<span class="hl-num">==&gt;</span>"#));
    assert!(flow_html.contains(r#"<span class="hl-str">OK</span>"#));
    assert!(flow_html.contains(r#"Risk &lt;Check&gt; &amp; Verify"#));
    assert!(flow_html.contains(r##"<span class="hl-str">#dcfce7</span>"##));
    assert!(flow_html.contains(r#"<span class="hl-num">2px</span>"#));

    let seq_html = highlight_mermaid_html(seq, None);
    assert!(seq_html.contains(r#"<span class="hl-key">sequenceDiagram</span>"#));
    assert!(seq_html.contains(r#"<span class="hl-key">participant</span>"#));
    assert!(seq_html.contains(r#"<span class="hl-num">-&gt;&gt;</span>"#));
    assert!(seq_html.contains(r#"<span class="hl-str">POST /orders</span>"#));

    let mm_html = highlight_mermaid_html(mindmap, None);
    assert!(mm_html.contains(r#"<span class="hl-key">title</span>"#));
    assert!(mm_html.contains(r#"<span class="hl-key">mindmap</span>"#));
    assert!(mm_html.contains(r#"<span class="hl-bool">:::blue</span>"#));
    assert!(mm_html.contains(r#"<span class="hl-str">SpecDraw</span>"#));

    let cls_html = highlight_mermaid_html(class_src, None);
    assert!(cls_html.contains(r#"<span class="hl-key">classDiagram</span>"#));
    assert!(cls_html.contains(r#"<span class="hl-bool">&lt;&lt;interface&gt;&gt;</span>"#));
    assert!(cls_html.contains(r#"<span class="hl-num">&lt;|..</span>"#));
    assert!(cls_html.contains(r#"<span class="hl-str">"0..*"</span>"#));
    assert!(cls_html.contains(r#"<span class="hl-str">implements</span>"#));

    let er_html = highlight_mermaid_html(er_src, None);
    assert!(er_html.contains(r#"<span class="hl-key">erDiagram</span>"#));
    assert!(er_html.contains(r#"<span class="hl-key">uuid</span>"#));
    assert!(er_html.contains(r#"<span class="hl-bool">PK</span>"#));
    assert!(er_html.contains(r#"<span class="hl-num">||--o{</span>"#));
    assert!(er_html.contains(r#"<span class="hl-str">owns</span>"#));

    let st_html = highlight_mermaid_html(state_src, None);
    assert!(st_html.contains(r#"<span class="hl-key">stateDiagram-v2</span>"#));
    assert!(st_html.contains(r#"<span class="hl-bool">[*]</span>"#));
    assert!(st_html.contains(r#"<span class="hl-bool">&lt;&lt;choice&gt;&gt;</span>"#));
    assert!(st_html.contains(r#"<span class="hl-bool">entry</span>"#));
    assert!(st_html.contains(r#"<span class="hl-key">classDef</span>"#));

    let c4_html = highlight_mermaid_html(c4_src, None);
    assert!(c4_html.contains(r#"<span class="hl-key">C4Container</span>"#));

    let gantt_mmd = "gantt\n  title Release\n  dateFormat YYYY-MM-DD\n  section Core\n  Spec :done, s1, 2026-01-01, 14d\n  Ship :crit, milestone, m1, after s1, 0d";
    let gantt_html = highlight_mermaid_html(gantt_mmd, None);
    assert!(gantt_html.contains(r#"<span class="hl-key">gantt</span>"#));
    assert!(gantt_html.contains(r#"<span class="hl-key">section</span>"#));
    assert!(gantt_html.contains(r#"<span class="hl-key">after</span>"#));
    assert!(gantt_html.contains(r#"<span class="hl-bool">done</span>"#));
    assert!(gantt_html.contains(r#"<span class="hl-bool">crit</span>"#));
    assert!(gantt_html.contains(r#"<span class="hl-bool">milestone</span>"#));
    assert_eq!(strip_html_tags(&gantt_html), gantt_mmd);
    assert!(c4_html.contains(r#"<span class="hl-key">System_Boundary</span>"#));
    assert!(c4_html.contains(r#"<span class="hl-key">ContainerDb</span>"#));
    assert!(c4_html.contains(r#"<span class="hl-key">Rel</span>"#));

    // Empty input stays empty so textarea placeholder renders cleanly.
    assert_eq!(highlight_mermaid_html("", None), "");
  }
}
