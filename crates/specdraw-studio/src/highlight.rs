//! Zero-dependency pure-Rust YAML & JSON syntax highlighter for Studio's IR editor.
//!
//! Renders exact character-aligned HTML inside a `<pre><code>` layer positioned
//! directly beneath a transparent `<textarea>` so caret alignment, horizontal
//! scrolling, and mixed Latin/CJK monospace metrics stay pixel-locked with zero
//! `'unsafe-eval'` or external editor dependencies.

use crate::state::SourceFormat;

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

/// Renders line-by-line highlighted HTML for `source` in `format`, optionally
/// marking 1-based `error_line` with `.is-err`.
#[must_use]
pub fn highlight_ir_html(source: &str, format: SourceFormat, error_line: Option<usize>) -> String {
  let effective = detect_highlight_format(source, format);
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

/// Renders the synchronized 1-based line-number gutter HTML for `source`.
#[must_use]
pub fn gutter_html(source: &str, error_line: Option<usize>) -> String {
  let count = source.split('\n').count().max(1);
  let mut out = String::with_capacity(count * 32);
  for line_no in 1..=count {
    if error_line == Some(line_no) {
      out.push_str(r#"<div class="hl-ln is-err">"#);
    } else {
      out.push_str(r#"<div class="hl-ln">"#);
    }
    out.push_str(&line_no.to_string());
    out.push_str("</div>");
  }
  out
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

    let html = highlight_ir_html(yaml, SourceFormat::Yaml, Some(4));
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
    let html = highlight_ir_html(json, SourceFormat::Json, Some(3));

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
    let g = gutter_html("a\nb\nc", Some(2));
    assert!(g.contains(r#"<div class="hl-ln">1</div>"#));
    assert!(g.contains(r#"<div class="hl-ln is-err">2</div>"#));
    assert!(g.contains(r#"<div class="hl-ln">3</div>"#));
  }
}
