//! Structured IR syntax error analyzer: extracts 1-based line/column locations,
//! YAML/JSON field paths, and high-confidence `Did you mean "..."?` suggestions
//! from `serde-saphyr` and `serde_json` parse failures.

use crate::diagnostics::{Diagnostic, DiagnosticCode, ValidationMetrics, ValidationReport};
use crate::ir::IrError;

/// Builds a structured `IR_SYNTAX_ERROR` diagnostic from raw IR source text and an [`IrError`].
#[must_use]
pub fn syntax_error_diagnostic(source: &str, err: &IrError) -> Diagnostic {
  match err {
    IrError::JsonParse(json_err) => {
      let msg = format!("JSON parse error: {json_err}");
      let raw_line = (json_err.line() > 0).then_some(json_err.line());
      let raw_col = (json_err.column() > 0).then_some(json_err.column());
      build_syntax_diagnostic(Some(source), msg, raw_line, raw_col, true)
    }
    IrError::YamlParse(yaml_msg) => {
      let msg = format!("YAML parse error: {yaml_msg}");
      let (raw_line, raw_col) = extract_location_from_message(&msg);
      build_syntax_diagnostic(Some(source), msg, raw_line, raw_col, false)
    }
    IrError::YamlSerialize(ser_msg) => Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      None,
      format!("YAML serialize error: {ser_msg}"),
      "Inspect document fields for non-serializable values.",
    ),
    IrError::UnsupportedVersion(ver) => Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      None,
      format!(
        "Unsupported IR version '{ver}'; expected '{}' (or legacy '0.1')",
        crate::IR_VERSION
      ),
      format!(
        "Set `version: \"{}\"` at the top of the document.",
        crate::IR_VERSION
      ),
    ),
  }
}

/// Builds a single-diagnostic [`ValidationReport`] for a parse failure on `source`.
#[must_use]
pub fn syntax_error_report(source: &str, err: &IrError) -> ValidationReport {
  ValidationReport::from_parts(
    vec![syntax_error_diagnostic(source, err)],
    ValidationMetrics::default(),
  )
}

/// Builds a structured `IR_SYNTAX_ERROR` diagnostic from a raw error message and
/// optional source text (used for I/O errors, Studio live parse errors, or `serde_json::Value` errors).
#[must_use]
pub fn syntax_error_from_message(source: Option<&str>, message: impl Into<String>) -> Diagnostic {
  let msg = message.into();
  let (raw_line, raw_col) = extract_location_from_message(&msg);
  let is_json =
    source.is_some_and(|s| s.trim_start().starts_with('{')) || msg.starts_with("JSON parse error:");
  build_syntax_diagnostic(source, msg, raw_line, raw_col, is_json)
}

/// Builds a [`ValidationReport`] from a raw error message and optional source text.
#[must_use]
pub fn syntax_error_report_from_message(
  source: Option<&str>,
  message: impl Into<String>,
) -> ValidationReport {
  ValidationReport::from_parts(
    vec![syntax_error_from_message(source, message)],
    ValidationMetrics::default(),
  )
}

/// Extracts 1-based `(line, column)` from `serde-saphyr` or `serde_json` error messages.
///
/// Recognizes:
/// - `at line 14, column 5` / `at line 14 column 5` / `line 14, col 5`
/// - `--> <input>:14:5` (annotate-snippets format emitted by `serde-saphyr`)
#[must_use]
pub fn extract_location_from_message(message: &str) -> (Option<usize>, Option<usize>) {
  // 1. Check `line N` / `column M` (or `col M`) forms.
  let lower = message.to_ascii_lowercase();
  let bytes = lower.as_bytes();
  let needle = b"line ";
  let mut idx = 0;
  while idx + needle.len() < bytes.len() {
    if &bytes[idx..idx + needle.len()] == needle {
      let prev_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
      let start = idx + needle.len();
      let mut end = start;
      while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
      }
      if prev_ok
        && end > start
        && let Ok(line) = lower[start..end].parse::<usize>()
        && line > 0
      {
        let col = extract_column_after(&lower[end..]);
        return (Some(line), col);
      }
    }
    idx += 1;
  }

  // 2. Check snippet header `--> <source>:LINE:COL`.
  for line in message.lines() {
    let trimmed = line.trim();
    if let Some(after_arrow) = trimmed.strip_prefix("-->") {
      let rest = after_arrow.trim();
      let mut parts = rest.rsplit(':');
      if let (Some(col_s), Some(line_s)) = (parts.next(), parts.next())
        && let Ok(line_no) = line_s.trim().parse::<usize>()
        && line_no > 0
      {
        let col_no = col_s.trim().parse::<usize>().ok().filter(|&c| c > 0);
        return (Some(line_no), col_no);
      }
    }
  }

  (None, None)
}

fn extract_column_after(rest: &str) -> Option<usize> {
  let bytes = rest.as_bytes();
  let mut i = 0;
  while i < bytes.len() && matches!(bytes[i], b',' | b' ' | b':') {
    i += 1;
  }
  let tail = &rest[i..];
  let digits_start = tail
    .strip_prefix("column ")
    .or_else(|| tail.strip_prefix("col "))
    .or_else(|| tail.strip_prefix("col. "))?;
  let digits: String = digits_start
    .chars()
    .take_while(char::is_ascii_digit)
    .collect();
  digits.parse::<usize>().ok().filter(|&c| c > 0)
}

/// Computes optimal string alignment (restricted Damerau-Levenshtein) distance between
/// two strings (case-insensitive on ASCII), treating adjacent transpositions like
/// `shpae` <-> `shape` as distance 1.
#[must_use]
pub fn damerau_levenshtein(a: &str, b: &str) -> usize {
  let a_chars: Vec<char> = a.chars().map(|c| c.to_ascii_lowercase()).collect();
  let b_chars: Vec<char> = b.chars().map(|c| c.to_ascii_lowercase()).collect();
  let m = a_chars.len();
  let n = b_chars.len();
  if m == 0 {
    return n;
  }
  if n == 0 {
    return m;
  }

  let mut d = vec![vec![0usize; n + 1]; m + 1];
  for (i, row) in d.iter_mut().enumerate() {
    row[0] = i;
  }
  for (j, cell) in d[0].iter_mut().enumerate() {
    *cell = j;
  }

  for i in 1..=m {
    for j in 1..=n {
      let cost = usize::from(a_chars[i - 1] != b_chars[j - 1]);
      let mut best = (d[i - 1][j] + 1)
        .min(d[i][j - 1] + 1)
        .min(d[i - 1][j - 1] + cost);
      if i > 1 && j > 1 && a_chars[i - 1] == b_chars[j - 2] && a_chars[i - 2] == b_chars[j - 1] {
        best = best.min(d[i - 2][j - 2] + 1);
      }
      d[i][j] = best;
    }
  }
  d[m][n]
}

/// Suggests the single best candidate matching `input`, checking common AI aliases first
/// and then restricted Damerau-Levenshtein edit distance within a high-confidence bound.
#[must_use]
pub fn suggest_closest<'a>(input: &str, candidates: &[&'a str]) -> Option<&'a str> {
  if candidates.is_empty() {
    return None;
  }
  let lowered = input.trim().to_ascii_lowercase();
  if lowered.is_empty() {
    return None;
  }

  // 1. Exact case-insensitive match (e.g. `FlowChart` -> `flowchart`).
  if let Some(&exact) = candidates.iter().find(|c| c.eq_ignore_ascii_case(&lowered)) {
    return Some(exact);
  }

  // 2. High-signal AI synonym / alias table scoped strictly to `candidates`.
  for &(alias, targets) in AI_SYNONYM_MAP {
    if lowered == alias {
      for &target in targets {
        if let Some(&found) = candidates.iter().find(|&&c| c == target) {
          return Some(found);
        }
      }
    }
  }

  // 3. Edit-distance match with length-scaled confidence threshold.
  let mut best: Option<(&'a str, usize)> = None;
  for &cand in candidates {
    let dist = damerau_levenshtein(&lowered, cand);
    let max_len = lowered.len().max(cand.len());
    let max_dist = match max_len {
      0..=3 => 1,
      4..=6 => 2,
      _ => 3,
    };
    if dist <= max_dist && dist * 2 <= cand.len() + 1 {
      let replace = match best {
        None => true,
        Some((prev_cand, prev_dist)) => {
          let cand_len_diff = cand.len().abs_diff(lowered.len());
          let prev_len_diff = prev_cand.len().abs_diff(lowered.len());
          dist < prev_dist
            || (dist == prev_dist
              && (cand_len_diff < prev_len_diff
                || (cand_len_diff == prev_len_diff && cand.len() < prev_cand.len())))
        }
      };
      if replace {
        best = Some((cand, dist));
      }
    }
  }
  best.map(|(cand, _)| cand)
}

const AI_SYNONYM_MAP: &[(&str, &[&str])] = &[
  // Common field aliases hallucinated by LLMs
  ("type", &["kind", "shape", "stereotype"]),
  ("name", &["label", "title"]),
  ("text", &["label", "title"]),
  ("source", &["from"]),
  ("src", &["from"]),
  ("target", &["to"]),
  ("dst", &["to"]),
  ("dest", &["to"]),
  ("color", &["tone", "color"]),
  ("logo", &["icon"]),
  ("glyph", &["icon"]),
  ("avatar", &["icon"]),
  ("tech_icon", &["icon"]),
  ("subgraphs", &["groups", "boundaries"]),
  ("clusters", &["groups", "boundaries"]),
  ("connections", &["edges", "relations", "transitions"]),
  ("links", &["edges", "relations", "transitions"]),
  (
    "nodes",
    &[
      "elements",
      "entities",
      "classes",
      "states",
      "participants",
      "tasks",
    ],
  ),
  (
    "edges",
    &["relations", "transitions", "events", "dependencies"],
  ),
  // Common theme preset aliases
  ("light", &["editorial-light"]),
  ("dark", &["editorial-dark"]),
  ("light-mode", &["editorial-light"]),
  ("dark-mode", &["editorial-dark"]),
  // Common diagram kind aliases
  ("architecture", &["arch"]),
  ("system", &["arch", "c4"]),
  ("flow", &["flowchart"]),
  ("seq", &["sequence"]),
  ("uml-class", &["class"]),
  ("erd", &["er"]),
  ("fsm", &["state"]),
  ("state-machine", &["state"]),
  ("mind-map", &["mindmap"]),
  ("timeline", &["gantt"]),
  ("roadmap", &["gantt"]),
  // Common direction aliases
  ("td", &["tb"]),
  ("top-down", &["tb"]),
  ("top-to-bottom", &["tb"]),
  ("left-right", &["lr"]),
  ("left-to-right", &["lr"]),
  ("right-left", &["rl"]),
  ("bottom-top", &["bt"]),
  // Common node shape aliases
  ("rect", &["card", "process", "container"]),
  ("rectangle", &["card", "process", "container"]),
  ("box", &["card", "process", "container"]),
  ("diamond", &["decision"]),
  ("if", &["decision"]),
  ("branch", &["decision"]),
  ("db", &["database"]),
  ("cylinder", &["database"]),
  ("terminal", &["start", "end"]),
  ("circle", &["start", "end", "initial", "final"]),
  ("oval", &["start", "end"]),
  ("pill", &["start", "end"]),
  ("actor", &["person", "user"]),
  ("person", &["user", "person"]),
  ("mq", &["queue"]),
  ("kafka", &["queue"]),
  ("redis", &["cache"]),
  ("api", &["gateway"]),
];

#[derive(Debug, PartialEq, Eq)]
enum ParsedSerdeKind<'a> {
  UnknownField {
    field: &'a str,
    expected: Vec<&'a str>,
  },
  UnknownVariant {
    variant: &'a str,
    expected: Vec<&'a str>,
  },
  MissingField {
    field: &'a str,
  },
  Other,
}

fn build_syntax_diagnostic(
  source: Option<&str>,
  message: String,
  raw_line: Option<usize>,
  raw_col: Option<usize>,
  is_json: bool,
) -> Diagnostic {
  let parsed_kind = classify_serde_error(&message);

  // Refine `(line, column)` when Serde's internally-tagged enum buffer reported
  // the enclosing mapping instead of the actual offending key/value line.
  let (line, col) = match (source, &parsed_kind) {
    (Some(src), ParsedSerdeKind::UnknownField { field, .. }) => {
      refine_field_location(src, field, raw_line, raw_col, is_json)
    }
    (Some(src), ParsedSerdeKind::UnknownVariant { variant, .. }) => {
      refine_variant_location(src, variant, raw_line, raw_col, is_json)
    }
    _ => (raw_line, raw_col),
  };

  let mut field_path = match (source, line) {
    (Some(src), Some(line_no)) => {
      if is_json {
        infer_json_field_path(src, line_no, col.unwrap_or(1))
      } else {
        infer_yaml_field_path(src, line_no)
      }
    }
    _ => None,
  };

  // For `missing field \`foo\``, ensure `field_path` names the missing key directly.
  if let ParsedSerdeKind::MissingField { field } = &parsed_kind {
    field_path = match field_path {
      Some(parent) if parent.ends_with(&format!(".{field}")) || parent == *field => Some(parent),
      Some(parent) => Some(format!("{parent}.{field}")),
      None => Some((*field).to_owned()),
    };
  }

  let suggestion = build_suggestion(
    source,
    &message,
    &parsed_kind,
    line,
    field_path.as_deref(),
    is_json,
  );

  let mut diag = Diagnostic::error(DiagnosticCode::IrSyntaxError, None, message, suggestion);
  if let Some(l) = line {
    diag = diag.with_location(l, col);
  }
  if let Some(path) = field_path {
    diag = diag.with_field_path(path);
  }
  diag
}

fn classify_serde_error(message: &str) -> ParsedSerdeKind<'_> {
  if let Some(pos) = message.find("unknown field `") {
    let rest = &message[pos + "unknown field `".len()..];
    if let Some(end) = rest.find('`') {
      let field = &rest[..end];
      let after = &rest[end + 1..];
      let expected = extract_expected_tokens(after);
      return ParsedSerdeKind::UnknownField { field, expected };
    }
  }
  if let Some(pos) = message.find("unknown variant `") {
    let rest = &message[pos + "unknown variant `".len()..];
    if let Some(end) = rest.find('`') {
      let variant = &rest[..end];
      let after = &rest[end + 1..];
      let expected = extract_expected_tokens(after);
      return ParsedSerdeKind::UnknownVariant { variant, expected };
    }
  }
  if let Some(pos) = message.find("missing field `") {
    let rest = &message[pos + "missing field `".len()..];
    if let Some(end) = rest.find('`') {
      return ParsedSerdeKind::MissingField {
        field: &rest[..end],
      };
    }
  }
  ParsedSerdeKind::Other
}

fn extract_expected_tokens(after_bad: &str) -> Vec<&str> {
  let Some(exp_pos) = after_bad.find("expected ") else {
    return Vec::new();
  };
  let slice = &after_bad[exp_pos + "expected ".len()..];
  // Stop at newline or location suffix (` at line ...`) so snippet text is never scanned.
  let bound = slice
    .find('\n')
    .into_iter()
    .chain(slice.find(" at line "))
    .min()
    .unwrap_or(slice.len());
  let segment = &slice[..bound];

  let mut tokens = Vec::new();
  let mut cursor = segment;
  while let Some(start) = cursor.find('`') {
    let tail = &cursor[start + 1..];
    let Some(end) = tail.find('`') else {
      break;
    };
    let tok = &tail[..end];
    if !tok.is_empty() {
      tokens.push(tok);
    }
    cursor = &tail[end + 1..];
  }
  tokens
}

fn build_suggestion(
  source: Option<&str>,
  message: &str,
  kind: &ParsedSerdeKind<'_>,
  line: Option<usize>,
  field_path: Option<&str>,
  is_json: bool,
) -> String {
  match kind {
    ParsedSerdeKind::UnknownField { field, expected } => {
      let valid_list = format_candidate_list(expected);
      if let Some(closest) = suggest_closest(field, expected) {
        if valid_list.is_empty() {
          format!("Unknown field `{field}`. Did you mean `{closest}`?")
        } else {
          format!("Unknown field `{field}`. Did you mean `{closest}`? Valid fields: {valid_list}.")
        }
      } else if !valid_list.is_empty() {
        format!("Remove unknown field `{field}` or replace it with one of: {valid_list}.")
      } else {
        format!("Remove unknown field `{field}` and verify field names against `specdraw schema`.")
      }
    }
    ParsedSerdeKind::UnknownVariant { variant, expected } => {
      let valid_list = format_candidate_list(expected);
      if let Some(closest) = suggest_closest(variant, expected) {
        if valid_list.is_empty() {
          format!("Unknown value `{variant}`. Did you mean `{closest}`?")
        } else {
          format!(
            "Unknown value `{variant}`. Did you mean `{closest}`? Valid values: {valid_list}."
          )
        }
      } else if !valid_list.is_empty() {
        format!("Invalid value `{variant}`; expected one of: {valid_list}.")
      } else {
        format!(
          "Replace invalid value `{variant}` with a supported IR v1.0 enum value (`specdraw schema`)."
        )
      }
    }
    ParsedSerdeKind::MissingField { field } => {
      if *field == "version" {
        return "Add required top-level field `version: \"0.1\"`.".to_owned();
      }
      if *field == "kind" {
        return "Add `kind` under `diagram` (one of: `arch`, `c4`, `gantt`, `mindmap`, `sequence`, `flowchart`, `class`, `er`, `state`).".to_owned();
      }
      let scope = field_path
        .and_then(|p| p.rsplit_once('.').map(|(parent, _)| parent))
        .filter(|p| !p.is_empty());
      match scope {
        Some(parent) => format!("Add required field `{field}` under `{parent}`."),
        None => format!(
          "Add required field `{field}` (run `specdraw schema` to inspect required fields)."
        ),
      }
    }
    ParsedSerdeKind::Other => {
      if !is_json {
        if let (Some(src), Some(line_no)) = (source, line)
          && src
            .lines()
            .nth(line_no.saturating_sub(1))
            .is_some_and(|l| l.contains('\t'))
        {
          return "YAML forbids Tab characters for indentation; replace tabs with 2 spaces."
            .to_owned();
        }
        let lower = message.to_ascii_lowercase();
        if lower.contains("tab") {
          return "YAML forbids Tab characters for indentation; replace tabs with 2 spaces."
            .to_owned();
        }
        if lower.contains("indent")
          || lower.contains("mapping values are not allowed")
          || lower.contains("could not find expected")
          || lower.contains("block mapping")
          || lower.contains("sequence")
        {
          return "Check 2-space YAML indentation and wrap values containing `:` or brackets in quotes (e.g. \"Step 1: Auth\").".to_owned();
        }
        "Check YAML syntax, 2-space indentation, and field names against `specdraw schema`."
          .to_owned()
      } else {
        let lower = message.to_ascii_lowercase();
        if lower.contains("trailing comma") {
          return "Remove the trailing comma; standard JSON does not permit trailing commas."
            .to_owned();
        }
        if lower.contains("eof") {
          return "Unexpected end of JSON input; verify all `{`, `[`, and `\"` delimiters are closed."
            .to_owned();
        }
        if lower.contains("key must be a string") {
          return "Wrap every JSON object property name in double quotes (e.g. `\"title\": \"...\"`)."
            .to_owned();
        }
        "Check JSON syntax (quotes, commas, braces) and field names against `specdraw schema`."
          .to_owned()
      }
    }
  }
}

fn format_candidate_list(candidates: &[&str]) -> String {
  const MAX_SHOWN: usize = 10;
  if candidates.is_empty() {
    return String::new();
  }
  let shown: Vec<String> = candidates
    .iter()
    .take(MAX_SHOWN)
    .map(|c| format!("`{c}`"))
    .collect();
  if candidates.len() > MAX_SHOWN {
    format!("{}, ... ({} total)", shown.join(", "), candidates.len())
  } else {
    shown.join(", ")
  }
}

fn refine_field_location(
  source: &str,
  field: &str,
  raw_line: Option<usize>,
  raw_col: Option<usize>,
  is_json: bool,
) -> (Option<usize>, Option<usize>) {
  // If reported line already contains this field as a key, keep/tighten its column.
  if let Some(l) = raw_line
    && let Some(line_str) = source.lines().nth(l.saturating_sub(1))
    && let Some(col) = find_key_column_on_line(line_str, field, is_json)
  {
    return (Some(l), Some(col));
  }

  // Search forward from `raw_line` first (YAML internally-tagged enum starts at `diagram:`),
  // then fall back to the full file (JSON internally-tagged enum often points to closing `}`).
  let start_idx = if is_json {
    0
  } else {
    raw_line.unwrap_or(1).saturating_sub(1)
  };
  for (offset, line_str) in source.lines().enumerate().skip(start_idx) {
    if let Some(col) = find_key_column_on_line(line_str, field, is_json) {
      return (Some(offset + 1), Some(col));
    }
  }
  if start_idx > 0 {
    for (idx, line_str) in source.lines().enumerate().take(start_idx) {
      if let Some(col) = find_key_column_on_line(line_str, field, is_json) {
        return (Some(idx + 1), Some(col));
      }
    }
  }

  (raw_line, raw_col)
}

fn refine_variant_location(
  source: &str,
  variant: &str,
  raw_line: Option<usize>,
  raw_col: Option<usize>,
  is_json: bool,
) -> (Option<usize>, Option<usize>) {
  if let Some(l) = raw_line
    && let Some(line_str) = source.lines().nth(l.saturating_sub(1))
    && let Some(col) = find_value_column_on_line(line_str, variant, is_json)
  {
    return (Some(l), Some(col));
  }

  let start_idx = if is_json {
    0
  } else {
    raw_line.unwrap_or(1).saturating_sub(1)
  };
  for (offset, line_str) in source.lines().enumerate().skip(start_idx) {
    if let Some(col) = find_value_column_on_line(line_str, variant, is_json) {
      return (Some(offset + 1), Some(col));
    }
  }
  if start_idx > 0 {
    for (idx, line_str) in source.lines().enumerate().take(start_idx) {
      if let Some(col) = find_value_column_on_line(line_str, variant, is_json) {
        return (Some(idx + 1), Some(col));
      }
    }
  }

  (raw_line, raw_col)
}

fn find_key_column_on_line(line: &str, field: &str, is_json: bool) -> Option<usize> {
  if is_json {
    let needle = format!("\"{field}\"");
    let mut search_from = 0;
    while let Some(pos) = line[search_from..].find(&needle) {
      let abs = search_from + pos;
      let after = &line[abs + needle.len()..];
      if after.trim_start().starts_with(':') {
        return Some(line[..abs].chars().count() + 1);
      }
      search_from = abs + needle.len();
    }
    return None;
  }

  let trimmed = line.trim_start();
  if trimmed.starts_with('#') || trimmed.is_empty() {
    return None;
  }
  let lead_bytes = line.len() - trimmed.len();
  let (body, body_offset) = if let Some(after_dash) = trimmed.strip_prefix("- ") {
    let extra = after_dash.len() - after_dash.trim_start().len();
    (after_dash.trim_start(), lead_bytes + 2 + extra)
  } else {
    (trimmed, lead_bytes)
  };

  for pat in [
    format!("{field}:"),
    format!("\"{field}\":"),
    format!("'{field}':"),
  ] {
    if let Some(rest) = body.strip_prefix(&pat)
      && (rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t'))
    {
      return Some(line[..body_offset].chars().count() + 1);
    }
  }

  // Also check inline YAML flow maps like `{ id: a, shpae: box }`.
  if let (Some(lb), Some(rb)) = (line.find('{'), line.rfind('}'))
    && rb > lb
  {
    let inner = &line[lb + 1..rb];
    for pat in [
      format!("{field}:"),
      format!("\"{field}\":"),
      format!("'{field}':"),
    ] {
      if let Some(pos) = inner.find(&pat) {
        let abs = lb + 1 + pos;
        let prev_ok = pos == 0 || matches!(inner.as_bytes()[pos - 1], b' ' | b',' | b'{');
        if prev_ok {
          return Some(line[..abs].chars().count() + 1);
        }
      }
    }
  }
  None
}

fn find_value_column_on_line(line: &str, variant: &str, is_json: bool) -> Option<usize> {
  if is_json {
    let colon = line.find(':')?;
    let after = &line[colon + 1..];
    let needle = format!("\"{variant}\"");
    let pos = after.find(&needle)?;
    return Some(line[..colon + 1 + pos].chars().count() + 1);
  }

  let trimmed = line.trim_start();
  if trimmed.starts_with('#') || trimmed.is_empty() {
    return None;
  }
  // Ignore comment suffix when matching scalar value after `:`.
  let without_comment = match line.find(" #") {
    Some(idx) => &line[..idx],
    None => line,
  };
  let colon = without_comment.find(':')?;
  let after_colon = &without_comment[colon + 1..];
  let val_trimmed = after_colon.trim();
  let unquoted = val_trimmed
    .strip_prefix('"')
    .and_then(|s| s.strip_suffix('"'))
    .or_else(|| {
      val_trimmed
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
    })
    .unwrap_or(val_trimmed);
  if unquoted == variant {
    let lead_ws = after_colon.len() - after_colon.trim_start().len();
    return Some(line[..colon + 1 + lead_ws].chars().count() + 1);
  }
  None
}

#[derive(Debug, Clone)]
enum YamlFrame {
  Key { indent: usize, name: String },
  Seq { indent: usize, index: usize },
}

fn infer_yaml_field_path(source: &str, target_line: usize) -> Option<String> {
  if target_line == 0 {
    return None;
  }
  let mut stack: Vec<YamlFrame> = Vec::new();

  for (idx, line) in source.lines().enumerate() {
    let line_no = idx + 1;
    if line_no > target_line {
      break;
    }
    let trimmed = line.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "---" || trimmed == "..." {
      continue;
    }

    let indent = count_indent(line);
    if trimmed == "-" || trimmed.starts_with("- ") {
      // Pop deeper frames; if top is already a Seq at this indent, advance index.
      while let Some(top) = stack.last() {
        let top_indent = match top {
          YamlFrame::Key { indent: i, .. } | YamlFrame::Seq { indent: i, .. } => *i,
        };
        if top_indent > indent {
          stack.pop();
        } else {
          break;
        }
      }
      if let Some(YamlFrame::Seq { indent: i, index }) = stack.last_mut()
        && *i == indent
      {
        *index += 1;
      } else {
        // Also pop a Key at the same indent ONLY if a non-seq sibling precedes it? No:
        // YAML allows `- ` at the same indent as its parent key (`nodes:\n- id: a`).
        stack.push(YamlFrame::Seq { indent, index: 0 });
      }

      if let Some(rest) = trimmed.strip_prefix("- ") {
        let rest_trim = rest.trim_start();
        if let Some(key) = extract_yaml_key_name(rest_trim) {
          let key_indent = indent + 2 + (rest.len() - rest_trim.len());
          stack.push(YamlFrame::Key {
            indent: key_indent,
            name: key.to_owned(),
          });
        }
      }
    } else if let Some(key) = extract_yaml_key_name(trimmed) {
      while let Some(top) = stack.last() {
        let should_pop = match top {
          YamlFrame::Key { indent: i, .. } => *i >= indent,
          YamlFrame::Seq { indent: i, .. } => *i >= indent,
        };
        if should_pop {
          stack.pop();
        } else {
          break;
        }
      }
      stack.push(YamlFrame::Key {
        indent,
        name: key.to_owned(),
      });
    }
  }

  format_yaml_stack(&stack)
}

fn count_indent(line: &str) -> usize {
  let mut count = 0usize;
  for ch in line.chars() {
    match ch {
      ' ' => count += 1,
      '\t' => count += 2,
      _ => break,
    }
  }
  count
}

fn extract_yaml_key_name(trimmed: &str) -> Option<&str> {
  if let Some(rest) = trimmed.strip_prefix('"') {
    let end = rest.find('"')?;
    let after = &rest[end + 1..];
    if after.starts_with(':') {
      return Some(&rest[..end]);
    }
    return None;
  }
  if let Some(rest) = trimmed.strip_prefix('\'') {
    let end = rest.find('\'')?;
    let after = &rest[end + 1..];
    if after.starts_with(':') {
      return Some(&rest[..end]);
    }
    return None;
  }
  let colon = trimmed.find(':')?;
  if colon == 0 {
    return None;
  }
  let after = &trimmed[colon + 1..];
  if !after.is_empty() && !after.starts_with(' ') && !after.starts_with('\t') {
    return None;
  }
  let key = trimmed[..colon].trim();
  if key.is_empty() || key.contains('{') || key.contains('[') {
    return None;
  }
  Some(key)
}

fn format_yaml_stack(stack: &[YamlFrame]) -> Option<String> {
  if stack.is_empty() {
    return None;
  }
  let mut out = String::new();
  for frame in stack {
    match frame {
      YamlFrame::Key { name, .. } => {
        if !out.is_empty() {
          out.push('.');
        }
        out.push_str(name);
      }
      YamlFrame::Seq { index, .. } => {
        out.push('[');
        out.push_str(&index.to_string());
        out.push(']');
      }
    }
  }
  (!out.is_empty()).then_some(out)
}

#[derive(Debug, Clone)]
enum JsonFrame {
  Object { current_key: Option<String> },
  Array { index: usize },
}

fn infer_json_field_path(source: &str, target_line: usize, target_col: usize) -> Option<String> {
  if target_line == 0 {
    return None;
  }
  let mut stack: Vec<JsonFrame> = Vec::new();
  let mut line = 1usize;
  let mut col = 1usize;
  let mut chars = source.chars().peekable();
  let mut last_string: Option<String> = None;

  while let Some(ch) = chars.next() {
    if line > target_line || (line == target_line && col > target_col) {
      break;
    }

    match ch {
      '\n' => {
        line += 1;
        col = 1;
      }
      '"' => {
        let mut s = String::new();
        let mut escaped = false;
        col += 1;
        for next in chars.by_ref() {
          col += 1;
          if escaped {
            s.push(next);
            escaped = false;
          } else if next == '\\' {
            escaped = true;
          } else if next == '"' {
            break;
          } else {
            if next == '\n' {
              line += 1;
              col = 1;
            }
            s.push(next);
          }
        }
        // Check if this string is an object key (next non-whitespace is ':').
        let mut lookahead = chars.clone();
        while let Some(&ws) = lookahead.peek() {
          if ws.is_whitespace() {
            lookahead.next();
          } else {
            break;
          }
        }
        if lookahead.peek() == Some(&':') {
          if let Some(JsonFrame::Object { current_key }) = stack.last_mut() {
            *current_key = Some(s.clone());
          }
          last_string = Some(s);
        } else {
          last_string = Some(s);
        }
      }
      '{' => {
        stack.push(JsonFrame::Object { current_key: None });
        last_string = None;
        col += 1;
      }
      '}' => {
        if line == target_line && col == target_col {
          break;
        }
        stack.pop();
        last_string = None;
        col += 1;
      }
      '[' => {
        stack.push(JsonFrame::Array { index: 0 });
        last_string = None;
        col += 1;
      }
      ']' => {
        if line == target_line && col == target_col {
          break;
        }
        stack.pop();
        last_string = None;
        col += 1;
      }
      ',' => {
        match stack.last_mut() {
          Some(JsonFrame::Object { current_key }) => *current_key = None,
          Some(JsonFrame::Array { index }) => *index += 1,
          None => {}
        }
        last_string = None;
        col += 1;
      }
      ':' => {
        if let Some(JsonFrame::Object { current_key }) = stack.last_mut()
          && current_key.is_none()
          && let Some(k) = last_string.take()
        {
          *current_key = Some(k);
        }
        col += 1;
      }
      _ => {
        col += 1;
      }
    }
  }

  let mut out = String::new();
  for frame in &stack {
    match frame {
      JsonFrame::Object {
        current_key: Some(k),
      } => {
        if !out.is_empty() {
          out.push('.');
        }
        out.push_str(k);
      }
      JsonFrame::Object { current_key: None } => {}
      JsonFrame::Array { index } => {
        out.push('[');
        out.push_str(&index.to_string());
        out.push(']');
      }
    }
  }
  (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::ir::Document;

  #[test]
  fn yaml_unknown_field_typo_reports_exact_location_path_and_did_you_mean() {
    let bad_yaml = r#"version: "0.1"
meta:
  titel: "Order Flow"
diagram:
  kind: "flowchart"
  nodes:
    - id: "start"
      label: "Start"
"#;
    let err = Document::parse(bad_yaml).expect_err("typo meta.titel must fail");
    let diag = syntax_error_diagnostic(bad_yaml, &err);
    assert_eq!(diag.code, DiagnosticCode::IrSyntaxError);
    assert_eq!(diag.line, Some(3));
    assert_eq!(diag.column, Some(3));
    assert_eq!(diag.field_path.as_deref(), Some("meta.titel"));
    assert!(
      diag.suggestion.contains("Did you mean `title`?"),
      "expected `Did you mean title`, got: {}",
      diag.suggestion
    );

    // Reverse verification: fixing `titel` -> `title` parses cleanly.
    let fixed_yaml = bad_yaml.replace("titel:", "title:");
    assert!(Document::parse(&fixed_yaml).is_ok());
  }

  #[test]
  fn yaml_nested_tagged_diagram_field_typo_pinpoints_inner_node_line_and_path() {
    let bad_yaml = r#"version: "0.1"
meta:
  title: "Checkout Flow"
diagram:
  kind: "flowchart"
  nodes:
    - id: "start"
      label: "Start"
      shape: "start"
    - id: "check"
      label: "Check Stock"
      shpae: "decision"
  edges:
    - from: "start"
      to: "check"
"#;
    let err = Document::parse(bad_yaml).expect_err("typo shpae must fail");
    let diag = syntax_error_diagnostic(bad_yaml, &err);
    assert_eq!(diag.line, Some(12));
    assert_eq!(diag.column, Some(7));
    assert_eq!(diag.field_path.as_deref(), Some("diagram.nodes[1].shpae"));
    assert!(
      diag.suggestion.contains("Did you mean `shape`?"),
      "expected `Did you mean shape`, got: {}",
      diag.suggestion
    );

    let fixed = bad_yaml.replace("shpae:", "shape:");
    assert!(Document::parse(&fixed).is_ok());
  }

  #[test]
  fn yaml_bad_indentation_and_json_trailing_comma_report_structured_hints() {
    let bad_indent = "version: \"0.1\"\nmeta:\n  title: \"Indent Test\"\ndiagram:\n  kind: \"flowchart\"\n  nodes:\n    - id: \"a\"\n     label: \"Misaligned\"\n";
    let err = Document::parse(bad_indent).expect_err("misaligned YAML must fail");
    let diag = syntax_error_diagnostic(bad_indent, &err);
    assert_eq!(diag.code, DiagnosticCode::IrSyntaxError);
    assert!(diag.line.is_some());
    assert!(
      diag.suggestion.contains("indentation") || diag.suggestion.contains("YAML"),
      "expected indentation hint, got: {}",
      diag.suggestion
    );

    let trailing_comma = "{\n  \"version\": \"0.1\",\n  \"meta\": { \"title\": \"TC\", },\n  \"diagram\": { \"kind\": \"flowchart\", \"nodes\": [] }\n}";
    let jerr = Document::parse(trailing_comma).expect_err("trailing comma must fail");
    let jdiag = syntax_error_diagnostic(trailing_comma, &jerr);
    assert_eq!(jdiag.line, Some(3));
    assert!(
      jdiag.suggestion.contains("trailing comma"),
      "expected trailing comma hint, got: {}",
      jdiag.suggestion
    );
  }

  #[test]
  fn specdraw_single_extension_payloads_roundtrip_yaml_and_json() {
    let yaml_src = include_str!("../../../../fixtures/flowchart-ecommerce.specdraw.yaml");
    let doc_yaml = Document::parse(yaml_src).expect("parse yaml");
    let json_src = doc_yaml.to_json_pretty().expect("serialize json");
    let doc_json = Document::parse(&json_src).expect("parse json");
    assert_eq!(doc_yaml, doc_json);
  }

  #[test]
  fn yaml_unknown_enum_variant_suggests_closest_or_synonym() {
    let bad_kind = r#"version: "0.1"
meta:
  title: "Bad Kind"
diagram:
  kind: "flowchrat"
  nodes: []
"#;
    let err = Document::parse(bad_kind).expect_err("typo flowchrat must fail");
    let diag = syntax_error_diagnostic(bad_kind, &err);
    assert_eq!(diag.line, Some(5));
    assert_eq!(diag.field_path.as_deref(), Some("diagram.kind"));
    assert!(
      diag.suggestion.contains("Did you mean `flowchart`?"),
      "expected `Did you mean flowchart`, got: {}",
      diag.suggestion
    );

    // Common AI synonym: `preset: "dark"` -> `editorial-dark`.
    let bad_theme = r#"version: "0.1"
meta:
  title: "Theme Alias"
theme:
  preset: "dark"
diagram:
  kind: "flowchart"
  nodes:
    - id: "a"
      label: "A"
"#;
    let err_theme = Document::parse(bad_theme).expect_err("preset dark must fail");
    let diag_theme = syntax_error_diagnostic(bad_theme, &err_theme);
    assert_eq!(diag_theme.line, Some(5));
    assert_eq!(diag_theme.field_path.as_deref(), Some("theme.preset"));
    assert!(
      diag_theme
        .suggestion
        .contains("Did you mean `editorial-dark`?"),
      "expected editorial-dark suggestion, got: {}",
      diag_theme.suggestion
    );

    let fixed = bad_theme.replace("\"dark\"", "\"editorial-dark\"");
    assert!(Document::parse(&fixed).is_ok());
  }

  #[test]
  fn yaml_tab_indentation_and_syntax_error_report_line_and_actionable_hint() {
    let tabbed =
      "version: \"0.1\"\nmeta:\n\ttitle: \"Tabs\"\ndiagram:\n  kind: \"flowchart\"\n  nodes: []\n";
    let err = Document::parse(tabbed).expect_err("tabs must fail YAML parse");
    let diag = syntax_error_diagnostic(tabbed, &err);
    assert_eq!(diag.code, DiagnosticCode::IrSyntaxError);
    assert_eq!(diag.line, Some(3));
    assert!(
      diag.suggestion.contains("Tab") || diag.suggestion.contains("2 spaces"),
      "expected tab hint, got: {}",
      diag.suggestion
    );

    let fixed = tabbed.replace('\t', "  ");
    assert!(Document::parse(&fixed).is_ok());
  }

  #[test]
  fn json_unknown_field_and_syntax_error_report_exact_line_col_and_path() {
    let bad_json = r#"{
  "version": "0.1",
  "meta": {
    "title": "JSON Typo"
  },
  "diagram": {
    "kind": "flowchart",
    "nodes": [
      {
        "id": "n1",
        "label": "Node",
        "shpae": "process"
      }
    ]
  }
}"#;
    let err = Document::parse(bad_json).expect_err("JSON typo shpae must fail");
    let diag = syntax_error_diagnostic(bad_json, &err);
    assert_eq!(diag.line, Some(12));
    assert_eq!(diag.column, Some(9));
    assert_eq!(diag.field_path.as_deref(), Some("diagram.nodes[0].shpae"));
    assert!(
      diag.suggestion.contains("Did you mean `shape`?"),
      "expected JSON Did you mean shape, got: {}",
      diag.suggestion
    );

    let fixed = bad_json.replace("\"shpae\"", "\"shape\"");
    assert!(Document::parse(&fixed).is_ok());
  }

  #[test]
  fn missing_required_field_reports_field_path_and_fix() {
    let missing_title = r#"version: "0.1"
meta:
  slug: "no-title"
diagram:
  kind: "flowchart"
  nodes:
    - id: "a"
      label: "A"
"#;
    let err = Document::parse(missing_title).expect_err("missing meta.title must fail");
    let diag = syntax_error_diagnostic(missing_title, &err);
    assert_eq!(diag.code, DiagnosticCode::IrSyntaxError);
    assert!(diag.line.is_some());
    assert!(
      diag
        .field_path
        .as_deref()
        .is_some_and(|p| p.ends_with("title")),
      "expected field_path ending in title, got: {:?}",
      diag.field_path
    );
    assert!(diag.suggestion.contains("title"));
  }

  #[test]
  fn damerau_levenshtein_and_synonym_matching_behave_accurately() {
    assert_eq!(damerau_levenshtein("shpae", "shape"), 1);
    assert_eq!(damerau_levenshtein("titel", "title"), 1);
    assert_eq!(damerau_levenshtein("flowchrat", "flowchart"), 1);
    assert_eq!(
      suggest_closest("type", &["id", "label", "shape", "tone"]),
      Some("shape")
    );
    assert_eq!(
      suggest_closest("diamond", &["process", "decision", "terminal"]),
      Some("decision")
    );
    // Unrelated gibberish returns None rather than hallucinating a suggestion.
    assert_eq!(suggest_closest("zzzzzzzz", &["id", "label", "shape"]), None);
  }
}
