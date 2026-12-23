//! One-way Mermaid (`flowchart` / `graph` and `sequenceDiagram`) importer to IR v0.1.
//!
//! Converts mainstream real-world Mermaid sources into clean, idiomatic `.darch.yaml`
//! documents without requiring any external regex or parser crates so the importer
//! stays fast, deterministic, and `wasm32-unknown-unknown` compatible.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ir::{
  CanvasConfig, Diagram, Document, EdgeKind, FlowDirection, FlowEdge, FlowGroup, FlowNode,
  FlowShape, FlowchartDiagram, MessageKind, Meta, NotePosition, Overrides, Participant,
  ParticipantKind, SeqBranch, SeqDivider, SeqEvent, SeqGroup, SeqGroupKind, SeqMessage, SeqNote,
  SequenceDiagram, ThemeConfig, ThemePreset, Tone, default_ir_version,
};

/// Recognized Mermaid diagram family supported by the importer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MermaidKind {
  Flowchart,
  Sequence,
}

/// Optional overrides applied while importing Mermaid input.
#[derive(Debug, Clone, Default)]
pub struct MermaidImportOptions {
  /// Explicit title overriding any frontmatter or `title:` directive.
  pub title: Option<String>,
  /// Explicit slug overriding the auto-generated slug.
  pub slug: Option<String>,
  /// Target theme preset for the imported document.
  pub theme: ThemePreset,
}

/// Non-fatal import diagnostic for skipped directives or degraded Mermaid constructs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportWarning {
  /// 1-based source line number where the warning originated.
  pub line: usize,
  /// Machine-readable warning code.
  pub code: String,
  /// Human-readable explanation.
  pub message: String,
}

impl ImportWarning {
  fn new(line: usize, code: impl Into<String>, message: impl Into<String>) -> Self {
    Self {
      line,
      code: code.into(),
      message: message.into(),
    }
  }
}

/// Successful output of [`import_mermaid`].
#[derive(Debug, Clone)]
pub struct MermaidImportResult {
  pub document: Document,
  pub source_kind: MermaidKind,
  pub warnings: Vec<ImportWarning>,
}

/// Fatal errors emitted when Mermaid input cannot be recognized or parsed.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ImportError {
  #[error("empty Mermaid input")]
  EmptyInput,
  #[error("unsupported or unrecognized Mermaid diagram header: '{0}'")]
  UnsupportedDiagram(String),
  #[error("Mermaid parse error at line {line}: {message}")]
  ParseError { line: usize, message: String },
}

/// Logical source line retaining its original 1-based line number.
#[derive(Debug, Clone)]
struct SourceLine {
  line_no: usize,
  text: String,
}

/// Converts a Mermaid `flowchart`/`graph` or `sequenceDiagram` string into an IR v0.1 [`Document`].
pub fn import_mermaid(
  input: &str,
  options: &MermaidImportOptions,
) -> Result<MermaidImportResult, ImportError> {
  let (frontmatter_title, lines) = preprocess_source(input);
  let Some((first_idx, first_line)) = lines.iter().enumerate().find(|(_, l)| !l.text.is_empty())
  else {
    return Err(ImportError::EmptyInput);
  };

  let header_raw = first_line.text.trim();
  let header_lower = header_raw.to_ascii_lowercase();
  let body = &lines[first_idx + 1..];

  if header_lower == "flowchart"
    || header_lower.starts_with("flowchart ")
    || header_lower == "graph"
    || header_lower.starts_with("graph ")
  {
    parse_flowchart(header_raw, body, frontmatter_title, options)
  } else if header_lower == "sequencediagram" || header_lower.starts_with("sequencediagram ") {
    parse_sequence(body, frontmatter_title, options)
  } else {
    Err(ImportError::UnsupportedDiagram(header_raw.to_owned()))
  }
}

// ============================================================================
// Preprocessing: Markdown code fences, YAML frontmatter, comments & directives
// ============================================================================

fn preprocess_source(input: &str) -> (Option<String>, Vec<SourceLine>) {
  let raw_lines: Vec<&str> = input.lines().collect();
  let mut start = 0usize;
  let mut end = raw_lines.len();

  // Strip optional leading/trailing markdown code fences (```mermaid ... ```).
  while start < end && raw_lines[start].trim().is_empty() {
    start += 1;
  }
  if start < end && raw_lines[start].trim().starts_with("```") {
    start += 1;
    while end > start && raw_lines[end - 1].trim().is_empty() {
      end -= 1;
    }
    if end > start && raw_lines[end - 1].trim() == "```" {
      end -= 1;
    }
  }

  // Extract optional Mermaid YAML frontmatter (`---\ntitle: ...\n---`).
  let mut frontmatter_title: Option<String> = None;
  while start < end && raw_lines[start].trim().is_empty() {
    start += 1;
  }
  if start < end
    && raw_lines[start].trim() == "---"
    && let Some(rel_close) = raw_lines[start + 1..end]
      .iter()
      .position(|l| l.trim() == "---")
  {
    let close_idx = start + 1 + rel_close;
    for fm_line in &raw_lines[start + 1..close_idx] {
      let trimmed = fm_line.trim();
      if let Some(rest) = strip_prefix_ci(trimmed, "title:") {
        let val = unquote_label(rest.trim());
        if !val.is_empty() {
          frontmatter_title = Some(val);
        }
      }
    }
    start = close_idx + 1;
  }

  let mut out = Vec::new();
  for (offset, raw) in raw_lines[start..end].iter().enumerate() {
    let line_no = start + offset + 1;
    let cleaned = strip_mermaid_comment(raw).trim().to_owned();
    if cleaned.is_empty() {
      continue;
    }
    out.push(SourceLine {
      line_no,
      text: cleaned,
    });
  }

  (frontmatter_title, out)
}

/// Strips `%% ...` comments outside quoted strings.
fn strip_mermaid_comment(line: &str) -> &str {
  let bytes = line.as_bytes();
  let mut in_quotes = false;
  let mut i = 0;
  while i < bytes.len() {
    let b = bytes[i];
    if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
      in_quotes = !in_quotes;
    } else if !in_quotes && b == b'%' && i + 1 < bytes.len() && bytes[i + 1] == b'%' {
      return &line[..i];
    }
    i += 1;
  }
  line
}

/// Splits a flowchart line on top-level `;` statements (ignoring semicolons inside quotes/brackets).
fn split_statements(line: &str) -> Vec<&str> {
  let mut parts = Vec::new();
  let mut start = 0usize;
  let mut in_quotes = false;
  let mut paren = 0i32;
  let mut bracket = 0i32;
  let mut brace = 0i32;

  let bytes = line.as_bytes();
  for (idx, &b) in bytes.iter().enumerate() {
    if b == b'"' && (idx == 0 || bytes[idx - 1] != b'\\') {
      in_quotes = !in_quotes;
    } else if !in_quotes {
      match b {
        b'(' => paren += 1,
        b')' => paren = (paren - 1).max(0),
        b'[' => bracket += 1,
        b']' => bracket = (bracket - 1).max(0),
        b'{' => brace += 1,
        b'}' => brace = (brace - 1).max(0),
        b';' if paren == 0 && bracket == 0 && brace == 0 => {
          let seg = line[start..idx].trim();
          if !seg.is_empty() {
            parts.push(seg);
          }
          start = idx + 1;
        }
        _ => {}
      }
    }
  }
  let tail = line[start..].trim();
  if !tail.is_empty() {
    parts.push(tail);
  }
  parts
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
  if s.len() < prefix.len() {
    return None;
  }
  let head = s.get(..prefix.len())?;
  if head.eq_ignore_ascii_case(prefix) {
    Some(&s[prefix.len()..])
  } else {
    None
  }
}

fn unquote_label(raw: &str) -> String {
  let trimmed = raw.trim();
  if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
    trimmed[1..trimmed.len() - 1]
      .replace("\\\"", "\"")
      .replace("\\n", "\n")
      .trim()
      .to_owned()
  } else if trimmed.len() >= 2 && trimmed.starts_with('\'') && trimmed.ends_with('\'') {
    trimmed[1..trimmed.len() - 1].trim().to_owned()
  } else {
    trimmed.to_owned()
  }
}

/// Converts HTML `<br>`, `<br/>`, `<br />` tags and escaped `\n` into newline-separated lines.
fn normalize_multiline_text(raw: &str) -> Vec<String> {
  let unquoted = unquote_label(raw);
  let mut normalized = String::with_capacity(unquoted.len());
  let chars: Vec<char> = unquoted.chars().collect();
  let mut i = 0;
  while i < chars.len() {
    if chars[i] == '<' {
      let rest: String = chars[i..].iter().collect();
      if let Some(close) = rest.find('>') {
        let tag = rest[1..close].trim().to_ascii_lowercase();
        if tag == "br" || tag == "br/" || tag == "br /" {
          normalized.push('\n');
          i += close + 1;
          continue;
        }
      }
    }
    normalized.push(chars[i]);
    i += 1;
  }
  normalized
    .lines()
    .map(|l| l.trim().to_owned())
    .filter(|l| !l.is_empty())
    .collect()
}

fn split_label_and_subtitle(raw: &str) -> (String, Option<String>) {
  let lines = normalize_multiline_text(raw);
  match lines.as_slice() {
    [] => (String::new(), None),
    [single] => (single.clone(), None),
    [first, rest @ ..] => (first.clone(), Some(rest.join(" · "))),
  }
}

fn slugify(raw: &str, fallback: &str) -> String {
  let mut out = String::new();
  let mut prev_dash = false;
  for ch in raw.chars() {
    if ch.is_ascii_alphanumeric() {
      out.push(ch.to_ascii_lowercase());
      prev_dash = false;
    } else if !prev_dash && !out.is_empty() {
      out.push('-');
      prev_dash = true;
    }
  }
  let trimmed = out.trim_matches('-').to_owned();
  if trimmed.is_empty() {
    fallback.to_owned()
  } else {
    trimmed
  }
}

fn sanitize_id(raw: &str, fallback_prefix: &str, seq: &mut usize) -> String {
  let mut out = String::new();
  for ch in raw.chars() {
    if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
      out.push(ch);
    } else if ch.is_whitespace() {
      out.push('_');
    }
  }
  let cleaned = out.trim_matches('_').to_owned();
  if cleaned.is_empty() {
    *seq += 1;
    format!("{fallback_prefix}_{seq}")
  } else {
    cleaned
  }
}

// ============================================================================
// Flowchart / Graph Importer
// ============================================================================

#[derive(Debug, Clone)]
struct ParsedNodeRef {
  id: String,
  label: Option<String>,
  subtitle: Option<String>,
  shape: Option<FlowShape>,
  /// Whether shape came from stadium `([...])` or circle `((...))` (refined post-pass).
  terminal_candidate: bool,
  class_name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawEdgeStyle {
  Normal,
  Main,
  Dashed,
  Error,
}

impl From<RawEdgeStyle> for EdgeKind {
  fn from(value: RawEdgeStyle) -> Self {
    match value {
      RawEdgeStyle::Normal => Self::Normal,
      RawEdgeStyle::Main => Self::Main,
      RawEdgeStyle::Dashed => Self::Dashed,
      RawEdgeStyle::Error => Self::Error,
    }
  }
}

#[derive(Debug, Clone)]
struct FlowEdgeToken {
  style: RawEdgeStyle,
  label: Option<String>,
  bidirectional: bool,
}

#[derive(Debug, Clone)]
struct FlowGroupBuilder {
  id: String,
  title: String,
  parent: Option<String>,
  tone: Option<Tone>,
}

const SUBGRAPH_TONES: [Tone; 5] = [
  Tone::Blue,
  Tone::Teal,
  Tone::Purple,
  Tone::Amber,
  Tone::Slate,
];

fn parse_flowchart(
  header_raw: &str,
  body: &[SourceLine],
  frontmatter_title: Option<String>,
  options: &MermaidImportOptions,
) -> Result<MermaidImportResult, ImportError> {
  let direction = parse_flowchart_direction(header_raw);
  let mut warnings = Vec::new();
  let mut doc_title = frontmatter_title;

  let mut groups: Vec<FlowGroupBuilder> = Vec::new();
  let mut group_raw_to_id: HashMap<String, String> = HashMap::new();
  let mut group_stack: Vec<String> = Vec::new();
  let mut group_seq = 0usize;

  let mut nodes: Vec<FlowNode> = Vec::new();
  let mut node_index: HashMap<String, usize> = HashMap::new();
  let mut bare_ref_only: HashSet<String> = HashSet::new();
  let mut terminal_candidates: HashSet<String> = HashSet::new();
  let mut raw_edges: Vec<(usize, String, String, Option<String>, EdgeKind)> = Vec::new();
  let mut class_tones: HashMap<String, Tone> = HashMap::new();
  let mut pending_class_assigns: Vec<(Vec<String>, String)> = Vec::new();

  for src_line in body {
    for stmt in split_statements(&src_line.text) {
      let trimmed = stmt.trim();
      if trimmed.is_empty() {
        continue;
      }

      // Accessibility title / description directives.
      if let Some(rest) = strip_prefix_ci(trimmed, "acctitle:") {
        let title = unquote_label(rest);
        if doc_title.is_none() && !title.is_empty() {
          doc_title = Some(title);
        }
        continue;
      }
      if strip_prefix_ci(trimmed, "accdescr:").is_some() {
        continue;
      }

      // Subgraph open/close.
      if let Some(rest) = strip_prefix_ci(trimmed, "subgraph")
        && (rest.is_empty() || rest.starts_with(char::is_whitespace))
      {
        let (raw_id, title) = parse_subgraph_header(rest.trim(), &mut group_seq);
        let parent = group_stack.last().cloned();
        let tone = SUBGRAPH_TONES[groups.len() % SUBGRAPH_TONES.len()];
        let unique_id = make_unique_group_id(&raw_id, &groups);
        group_raw_to_id.insert(raw_id.clone(), unique_id.clone());
        groups.push(FlowGroupBuilder {
          id: unique_id.clone(),
          title,
          parent,
          tone: Some(tone),
        });
        group_stack.push(unique_id);
        continue;
      }

      if trimmed.eq_ignore_ascii_case("end") {
        if group_stack.pop().is_none() {
          warnings.push(ImportWarning::new(
            src_line.line_no,
            "UNMATCHED_END",
            "Ignoring stray `end` with no matching `subgraph`.",
          ));
        }
        continue;
      }

      // Subgraph-scoped `direction` directive.
      if let Some(rest) = strip_prefix_ci(trimmed, "direction ") {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "SUBGRAPH_DIRECTION_IGNORED",
          format!(
            "Subgraph-level `direction {}` is not separately represented in IR v0.1; inheriting diagram direction.",
            rest.trim()
          ),
        ));
        continue;
      }

      // Styling directives: parse classDef tones best-effort and skip the rest with warnings.
      if let Some(rest) = strip_prefix_ci(trimmed, "classdef ") {
        if let Some((cls, tone)) = parse_classdef_tone(rest) {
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
          pending_class_assigns.push((targets, cls));
        }
        continue;
      }
      if strip_prefix_ci(trimmed, "style ").is_some()
        || strip_prefix_ci(trimmed, "linkstyle ").is_some()
        || strip_prefix_ci(trimmed, "click ").is_some()
      {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "DIRECTIVE_SKIPPED",
          format!(
            "Skipped visual/interactive Mermaid directive `{}` (styling is controlled by theme tokens).",
            trimmed.split_whitespace().next().unwrap_or("directive")
          ),
        ));
        continue;
      }

      // Parse node chain or standalone node declaration.
      let (groups_of_nodes, edge_tokens) = parse_flow_statement(trimmed, src_line.line_no)?;
      if groups_of_nodes.is_empty() {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "UNPARSED_STATEMENT",
          format!("Skipped unrecognized flowchart statement: `{trimmed}`"),
        ));
        continue;
      }

      let active_group = group_stack.last().cloned();
      for node_group in &groups_of_nodes {
        for nref in node_group {
          // If this bare reference names an existing subgraph and is part of an edge,
          // don't materialize a shadow node; we'll resolve subgraph edges after parsing.
          let is_known_subgraph = nref.label.is_none()
            && nref.shape.is_none()
            && !edge_tokens.is_empty()
            && group_raw_to_id.contains_key(&nref.id);
          if is_known_subgraph {
            continue;
          }

          upsert_flow_node(
            nref,
            active_group.as_deref(),
            &mut nodes,
            &mut node_index,
            &mut bare_ref_only,
            &mut terminal_candidates,
            &mut pending_class_assigns,
          );
        }
      }

      // Expand chained & ampersand-grouped edges: [A, B] --e1--> [C, D] --e2--> [E]
      for (seg_idx, edge_tok) in edge_tokens.iter().enumerate() {
        let Some(lhs) = groups_of_nodes.get(seg_idx) else {
          continue;
        };
        let Some(rhs) = groups_of_nodes.get(seg_idx + 1) else {
          continue;
        };
        if edge_tok.bidirectional {
          warnings.push(ImportWarning::new(
            src_line.line_no,
            "BIDIRECTIONAL_FLOW_EDGE",
            "Bidirectional flowchart edge mapped to a directed IR edge.",
          ));
        }
        for src_node in lhs {
          for dst_node in rhs {
            raw_edges.push((
              src_line.line_no,
              src_node.id.clone(),
              dst_node.id.clone(),
              edge_tok.label.clone(),
              edge_tok.style.into(),
            ));
          }
        }
      }
    }
  }

  if !group_stack.is_empty() {
    warnings.push(ImportWarning::new(
      body.last().map_or(1, |l| l.line_no),
      "UNCLOSED_SUBGRAPH",
      format!(
        "Auto-closed {} unclosed `subgraph` block(s) at end of input.",
        group_stack.len()
      ),
    ));
  }

  // Remove phantom nodes that were only bare forward references to a later `subgraph <id>`.
  let phantom_sg_nodes: HashSet<String> = bare_ref_only
    .iter()
    .filter(|id| group_raw_to_id.contains_key(id.as_str()))
    .cloned()
    .collect();
  if !phantom_sg_nodes.is_empty() {
    nodes.retain(|n| !phantom_sg_nodes.contains(&n.id));
    node_index.clear();
    for (idx, n) in nodes.iter().enumerate() {
      node_index.insert(n.id.clone(), idx);
    }
  }

  // Apply class tones discovered via `classDef` / `class` / `:::className`.
  for (targets, cls) in pending_class_assigns {
    if let Some(&tone) = class_tones.get(&cls) {
      for target in targets {
        if let Some(&idx) = node_index.get(&target) {
          nodes[idx].tone = Some(tone);
        }
      }
    }
  }

  // Disambiguate any group ID colliding with a node ID (`ir/validate.rs` requires distinct IDs).
  let mut group_id_remap: HashMap<String, String> = HashMap::new();
  let mut used_ids: HashSet<String> = nodes.iter().map(|n| n.id.clone()).collect();
  for g in &mut groups {
    if used_ids.contains(&g.id) {
      let mut candidate = format!("sg_{}", g.id);
      let mut suffix = 2usize;
      while used_ids.contains(&candidate) {
        candidate = format!("sg_{}_{}", g.id, suffix);
        suffix += 1;
      }
      group_id_remap.insert(g.id.clone(), candidate.clone());
      g.id = candidate;
    }
    used_ids.insert(g.id.clone());
  }
  if !group_id_remap.is_empty() {
    for g in &mut groups {
      if let Some(p) = &mut g.parent
        && let Some(new_p) = group_id_remap.get(p)
      {
        *p = new_p.clone();
      }
    }
    for n in &mut nodes {
      if let Some(gid) = &mut n.group
        && let Some(new_g) = group_id_remap.get(gid)
      {
        *gid = new_g.clone();
      }
    }
    for mapped in group_raw_to_id.values_mut() {
      if let Some(new_g) = group_id_remap.get(mapped) {
        *mapped = new_g.clone();
      }
    }
  }

  // Prune empty subgraphs (recursively retaining any group that contains nodes or non-empty child groups).
  let mut populated_groups: HashSet<String> =
    nodes.iter().filter_map(|n| n.group.clone()).collect();
  let group_parent_map: HashMap<String, Option<String>> = groups
    .iter()
    .map(|g| (g.id.clone(), g.parent.clone()))
    .collect();
  let seeds: Vec<String> = populated_groups.iter().cloned().collect();
  for gid in seeds {
    let mut curr = gid;
    while let Some(Some(parent)) = group_parent_map.get(&curr) {
      if !populated_groups.insert(parent.clone()) {
        break;
      }
      curr = parent.clone();
    }
  }

  let mut final_groups = Vec::new();
  for g in &groups {
    if populated_groups.contains(&g.id) {
      final_groups.push(FlowGroup {
        id: g.id.clone(),
        title: g.title.clone(),
        parent: g.parent.clone(),
        tone: g.tone,
      });
    } else {
      warnings.push(ImportWarning::new(
        1,
        "EMPTY_SUBGRAPH_DROPPED",
        format!("Dropped empty subgraph '{}' containing no nodes.", g.title),
      ));
    }
  }

  // Build representative entry/exit node map for subgraphs so subgraph-targeted edges still resolve.
  let mut sg_first_node: HashMap<String, String> = HashMap::new();
  let mut sg_last_node: HashMap<String, String> = HashMap::new();
  for n in &nodes {
    if let Some(mut gid) = n.group.clone() {
      loop {
        sg_first_node
          .entry(gid.clone())
          .or_insert_with(|| n.id.clone());
        sg_last_node.insert(gid.clone(), n.id.clone());
        match group_parent_map.get(&gid) {
          Some(Some(parent)) => gid = parent.clone(),
          _ => break,
        }
      }
    }
  }

  let mut edges = Vec::new();
  for (line_no, raw_from, raw_to, label, kind) in raw_edges {
    let from = resolve_flow_endpoint(
      &raw_from,
      false,
      &node_index,
      &group_raw_to_id,
      &sg_first_node,
      &sg_last_node,
      line_no,
      &mut warnings,
    );
    let to = resolve_flow_endpoint(
      &raw_to,
      true,
      &node_index,
      &group_raw_to_id,
      &sg_first_node,
      &sg_last_node,
      line_no,
      &mut warnings,
    );
    if let (Some(from_id), Some(to_id)) = (from, to) {
      edges.push(FlowEdge {
        id: None,
        from: from_id,
        to: to_id,
        label,
        kind,
        from_side: None,
        to_side: None,
        corridor: None,
      });
    }
  }

  if nodes.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "flowchart contains no nodes".into(),
    });
  }

  // Post-pass: refine stadium/circle nodes into `Start` vs `End` based on degree and keywords.
  let mut in_deg: HashMap<&str, usize> = HashMap::new();
  let mut out_deg: HashMap<&str, usize> = HashMap::new();
  for e in &edges {
    *out_deg.entry(e.from.as_str()).or_insert(0) += 1;
    *in_deg.entry(e.to.as_str()).or_insert(0) += 1;
  }
  for node in &mut nodes {
    if terminal_candidates.contains(&node.id) {
      let lower = node.label.to_ascii_lowercase();
      let looks_end = lower.contains("end")
        || lower.contains("done")
        || lower.contains("finish")
        || lower.contains("exit")
        || node.label.contains("结束")
        || node.label.contains("完成");
      let looks_start = lower.contains("start")
        || lower.contains("begin")
        || node.label.contains("开始")
        || node.label.contains("触发");
      let ind = in_deg.get(node.id.as_str()).copied().unwrap_or(0);
      let outd = out_deg.get(node.id.as_str()).copied().unwrap_or(0);
      if looks_end || (!looks_start && outd == 0 && ind > 0) {
        node.shape = FlowShape::End;
      } else {
        node.shape = FlowShape::Start;
      }
    }
  }

  let title = options
    .title
    .clone()
    .or(doc_title)
    .unwrap_or_else(|| "Imported Mermaid Flowchart".to_owned());
  let slug = options
    .slug
    .clone()
    .unwrap_or_else(|| slugify(&title, "mermaid-flowchart"));

  let document = Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some("Imported from Mermaid flowchart".to_owned()),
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
    diagram: Diagram::Flowchart(FlowchartDiagram {
      direction,
      groups: final_groups,
      nodes,
      edges,
    }),
    overrides: Overrides::default(),
  };

  Ok(MermaidImportResult {
    document,
    source_kind: MermaidKind::Flowchart,
    warnings,
  })
}

#[allow(clippy::too_many_arguments)]
fn resolve_flow_endpoint(
  raw: &str,
  is_target: bool,
  node_index: &HashMap<String, usize>,
  group_raw_to_id: &HashMap<String, String>,
  sg_first_node: &HashMap<String, String>,
  sg_last_node: &HashMap<String, String>,
  line_no: usize,
  warnings: &mut Vec<ImportWarning>,
) -> Option<String> {
  if node_index.contains_key(raw) {
    return Some(raw.to_owned());
  }
  if let Some(group_id) = group_raw_to_id.get(raw) {
    let pick = if is_target {
      sg_first_node.get(group_id)
    } else {
      sg_last_node.get(group_id)
    };
    if let Some(rep) = pick {
      warnings.push(ImportWarning::new(
        line_no,
        "SUBGRAPH_EDGE_REMAPPED",
        format!("Edge referencing subgraph '{raw}' was connected to member node '{rep}'."),
      ));
      return Some(rep.clone());
    }
  }
  warnings.push(ImportWarning::new(
    line_no,
    "UNRESOLVED_EDGE_ENDPOINT",
    format!("Skipped edge referencing unknown node or empty subgraph '{raw}'."),
  ));
  None
}

fn upsert_flow_node(
  nref: &ParsedNodeRef,
  active_group: Option<&str>,
  nodes: &mut Vec<FlowNode>,
  node_index: &mut HashMap<String, usize>,
  bare_ref_only: &mut HashSet<String>,
  terminal_candidates: &mut HashSet<String>,
  pending_class_assigns: &mut Vec<(Vec<String>, String)>,
) {
  let is_bare = nref.label.is_none()
    && nref.shape.is_none()
    && nref.class_name.is_none()
    && active_group.is_none();
  if let Some(cls) = &nref.class_name {
    pending_class_assigns.push((vec![nref.id.clone()], cls.clone()));
  }
  if let Some(&idx) = node_index.get(&nref.id) {
    if !is_bare {
      bare_ref_only.remove(&nref.id);
    }
    let existing = &mut nodes[idx];
    if let Some(lbl) = &nref.label
      && !lbl.is_empty()
    {
      existing.label = lbl.clone();
    }
    if nref.subtitle.is_some() {
      existing.subtitle = nref.subtitle.clone();
    }
    if let Some(shape) = nref.shape {
      existing.shape = shape;
      if nref.terminal_candidate {
        terminal_candidates.insert(nref.id.clone());
      } else {
        terminal_candidates.remove(&nref.id);
      }
    }
    if existing.group.is_none() && active_group.is_some() {
      existing.group = active_group.map(ToOwned::to_owned);
    }
  } else {
    let label = nref
      .label
      .clone()
      .filter(|s| !s.is_empty())
      .unwrap_or_else(|| nref.id.clone());
    let shape = nref.shape.unwrap_or(FlowShape::Process);
    if nref.terminal_candidate {
      terminal_candidates.insert(nref.id.clone());
    }
    if is_bare {
      bare_ref_only.insert(nref.id.clone());
    }
    let idx = nodes.len();
    node_index.insert(nref.id.clone(), idx);
    nodes.push(FlowNode {
      id: nref.id.clone(),
      label,
      subtitle: nref.subtitle.clone(),
      shape,
      group: active_group.map(ToOwned::to_owned),
      tone: None,
    });
  }
}

fn parse_flowchart_direction(header: &str) -> FlowDirection {
  let token = header
    .split_whitespace()
    .nth(1)
    .unwrap_or("TB")
    .trim_end_matches(';')
    .to_ascii_uppercase();
  match token.as_str() {
    "LR" => FlowDirection::Lr,
    "RL" => FlowDirection::Rl,
    "BT" => FlowDirection::Bt,
    _ => FlowDirection::Tb, // TB / TD default
  }
}

fn parse_subgraph_header(rest: &str, seq: &mut usize) -> (String, String) {
  let trimmed = rest.trim();
  if trimmed.is_empty() {
    *seq += 1;
    let id = format!("sg_{seq}");
    return (id.clone(), id);
  }
  // Pattern 1: `subgraph id [Title]` or `subgraph id["Title"]`
  if !trimmed.starts_with('"')
    && let Some(bracket_pos) = trimmed.find('[')
    && trimmed.ends_with(']')
  {
    let raw_id = trimmed[..bracket_pos].trim();
    let title = unquote_label(&trimmed[bracket_pos + 1..trimmed.len() - 1]);
    if !raw_id.is_empty() {
      let id = sanitize_id(raw_id, "sg", seq);
      let final_title = if title.is_empty() { id.clone() } else { title };
      return (id, final_title);
    }
  }
  // Pattern 2: `subgraph "Title"` or `subgraph Title`
  let title = unquote_label(trimmed);
  let id = sanitize_id(&title, "sg", seq);
  (id, title)
}

fn make_unique_group_id(raw_id: &str, existing: &[FlowGroupBuilder]) -> String {
  if !existing.iter().any(|g| g.id == raw_id) {
    return raw_id.to_owned();
  }
  let mut idx = 2usize;
  loop {
    let candidate = format!("{raw_id}_{idx}");
    if !existing.iter().any(|g| g.id == candidate) {
      return candidate;
    }
    idx += 1;
  }
}

fn parse_classdef_tone(rest: &str) -> Option<(String, Tone)> {
  let mut parts = rest.trim().splitn(2, char::is_whitespace);
  let name = parts.next()?.trim().to_owned();
  let props = parts.next()?.to_ascii_lowercase();
  if name.is_empty() {
    return None;
  }
  let tone = if props.contains("red")
    || props.contains("#f8")
    || props.contains("#ef")
    || props.contains("#dc")
    || props.contains("#fee")
  {
    Tone::Red
  } else if props.contains("green")
    || props.contains("#10b")
    || props.contains("#22c")
    || props.contains("#dcf")
    || props.contains("#d1f")
  {
    Tone::Green
  } else if props.contains("amber")
    || props.contains("orange")
    || props.contains("yellow")
    || props.contains("#f59")
    || props.contains("#fef")
  {
    Tone::Amber
  } else if props.contains("purple")
    || props.contains("violet")
    || props.contains("#8b5")
    || props.contains("#ede")
  {
    Tone::Purple
  } else if props.contains("teal") || props.contains("cyan") || props.contains("#14b") {
    Tone::Teal
  } else if props.contains("blue") || props.contains("#256") || props.contains("#dbe") {
    Tone::Blue
  } else {
    Tone::Slate
  };
  Some((name, tone))
}

/// Parses one flowchart statement into alternating `&`-node-groups and edge tokens.
fn parse_flow_statement(
  stmt: &str,
  line_no: usize,
) -> Result<(Vec<Vec<ParsedNodeRef>>, Vec<FlowEdgeToken>), ImportError> {
  let mut node_groups = Vec::new();
  let mut edges = Vec::new();
  let mut pos = 0usize;
  let len = stmt.len();

  loop {
    pos = skip_ws(stmt, pos);
    if pos >= len {
      break;
    }

    // Parse one `&`-separated group of node references.
    let mut group = Vec::new();
    loop {
      pos = skip_ws(stmt, pos);
      let Some((nref, next_pos)) = parse_node_ref(stmt, pos) else {
        if node_groups.is_empty() && group.is_empty() {
          return Ok((Vec::new(), Vec::new()));
        }
        return Err(ImportError::ParseError {
          line: line_no,
          message: format!("expected node identifier near `{}`", &stmt[pos..]),
        });
      };
      group.push(nref);
      pos = skip_ws(stmt, next_pos);
      if stmt[pos..].starts_with('&') {
        pos += 1;
        continue;
      }
      break;
    }
    node_groups.push(group);

    pos = skip_ws(stmt, pos);
    if pos >= len {
      break;
    }

    // Parse an edge connector if present.
    if let Some((edge_tok, next_pos)) = parse_edge_connector(stmt, pos) {
      edges.push(edge_tok);
      pos = next_pos;
    } else {
      break;
    }
  }

  Ok((node_groups, edges))
}

fn skip_ws(s: &str, mut pos: usize) -> usize {
  let bytes = s.as_bytes();
  while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
    pos += 1;
  }
  pos
}

fn is_ident_char(b: u8) -> bool {
  b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.'
}

/// Parses a single node identifier + optional shape/label + optional `:::className`.
fn parse_node_ref(s: &str, start: usize) -> Option<(ParsedNodeRef, usize)> {
  let bytes = s.as_bytes();
  if start >= bytes.len() {
    return None;
  }

  // Node IDs start with alphanumeric or underscore (never `-` so we don't eat arrows).
  let first = bytes[start];
  if !(first.is_ascii_alphanumeric() || first == b'_') {
    return None;
  }
  let mut pos = start;
  while pos < bytes.len() {
    let b = bytes[pos];
    if !is_ident_char(b) {
      break;
    }
    // Stop before arrow operators starting with `--`, `-.`, `==`.
    if b == b'-'
      && pos + 1 < bytes.len()
      && matches!(bytes[pos + 1], b'-' | b'.' | b'>' | b'x' | b'o')
    {
      break;
    }
    pos += 1;
  }

  let id = s[start..pos].to_owned();
  if id.is_empty() {
    return None;
  }

  let mut label: Option<String> = None;
  let mut subtitle: Option<String> = None;
  let mut shape: Option<FlowShape> = None;
  let mut terminal_candidate = false;

  // Check optional shape delimiter immediately attached to the node ID.
  if let Some((parsed_shape, raw_lbl, is_term, after_shape)) = parse_node_shape(s, pos) {
    let (main_lbl, sub) = split_label_and_subtitle(&raw_lbl);
    label = Some(main_lbl);
    subtitle = sub;
    shape = Some(parsed_shape);
    terminal_candidate = is_term;
    pos = after_shape;
  }

  // Optional `:::className` suffix.
  let mut class_name = None;
  if s[pos..].starts_with(":::") {
    let cls_start = pos + 3;
    let mut cls_end = cls_start;
    while cls_end < bytes.len() && is_ident_char(bytes[cls_end]) {
      cls_end += 1;
    }
    if cls_end > cls_start {
      class_name = Some(s[cls_start..cls_end].to_owned());
      pos = cls_end;
    }
  }

  Some((
    ParsedNodeRef {
      id,
      label,
      subtitle,
      shape,
      terminal_candidate,
      class_name,
    },
    pos,
  ))
}

/// Parses Mermaid bracketed node shape & inner text starting at `pos`.
fn parse_node_shape(s: &str, pos: usize) -> Option<(FlowShape, String, bool, usize)> {
  let rest = &s[pos..];
  // Ordered longest-prefix first so `(((` beats `((` beats `(`, and `[(` beats `[`.
  let patterns: &[(&str, &str, FlowShape, bool)] = &[
    ("(((", ")))", FlowShape::End, true),
    ("((", "))", FlowShape::Start, true),
    ("([", "])", FlowShape::Start, true),
    ("[(", ")]", FlowShape::Database, false),
    ("[[", "]]", FlowShape::Subroutine, false),
    ("{{", "}}", FlowShape::Decision, false),
    ("[/", "/]", FlowShape::Io, false),
    ("[\\", "\\]", FlowShape::Io, false),
    ("[/", "\\]", FlowShape::Io, false),
    ("[\\", "/]", FlowShape::Io, false),
    ("[", "]", FlowShape::Process, false),
    ("(", ")", FlowShape::Process, false),
    ("{", "}", FlowShape::Decision, false),
    (">", "]", FlowShape::Queue, false),
  ];

  for &(open, close, shape, is_term) in patterns {
    if let Some(after_open) = rest.strip_prefix(open)
      && let Some(close_idx) = find_closing_delim(after_open, close)
    {
      let inner = after_open[..close_idx].to_owned();
      let consumed = pos + open.len() + close_idx + close.len();
      return Some((shape, inner, is_term, consumed));
    }
  }
  None
}

/// Finds `close` outside double-quoted strings.
fn find_closing_delim(s: &str, close: &str) -> Option<usize> {
  let bytes = s.as_bytes();
  let cbytes = close.as_bytes();
  let mut in_quotes = false;
  let mut i = 0;
  while i + cbytes.len() <= bytes.len() {
    let b = bytes[i];
    if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
      in_quotes = !in_quotes;
      i += 1;
      continue;
    }
    if !in_quotes && &bytes[i..i + cbytes.len()] == cbytes {
      return Some(i);
    }
    i += 1;
  }
  None
}

/// Parses a Mermaid flowchart edge connector, supporting both `-->|label|` and `-- label -->`.
fn parse_edge_connector(s: &str, start: usize) -> Option<(FlowEdgeToken, usize)> {
  let rest = &s[start..];

  // Case 1: Inline text edge forms:
  //   `-- text -->`, `-- text ---`, `-- text --x`, `-- text --o`
  //   `-. text .->`, `-. text .-`
  //   `== text ==>`, `== text ===`
  if let Some((tok, len)) = parse_inline_labeled_edge(rest) {
    return Some((tok, start + len));
  }

  // Case 2: Bare / pipe-labeled connectors (ordered longest/most-specific first).
  let mut bidirectional = false;
  let mut cur = rest;
  let mut consumed = 0usize;

  if let Some(after) = cur.strip_prefix('<') {
    bidirectional = true;
    cur = after;
    consumed += 1;
  } else if cur.starts_with("x--") || cur.starts_with("o--") {
    bidirectional = true;
    cur = &cur[1..];
    consumed += 1;
  }

  let (style, op_len) = match_edge_operator(cur)?;
  consumed += op_len;

  // Optional `|label|` directly after operator (allow leading space).
  let mut pos = start + consumed;
  let ws_pos = skip_ws(s, pos);
  let mut label = None;
  if s[ws_pos..].starts_with('|') {
    let after_pipe = &s[ws_pos + 1..];
    if let Some(end_pipe) = find_closing_delim(after_pipe, "|") {
      let lbl_lines = normalize_multiline_text(&after_pipe[..end_pipe]);
      if !lbl_lines.is_empty() {
        label = Some(lbl_lines.join(" "));
      }
      pos = ws_pos + 1 + end_pipe + 1;
    }
  }

  Some((
    FlowEdgeToken {
      style,
      label,
      bidirectional,
    },
    pos,
  ))
}

fn parse_inline_labeled_edge(rest: &str) -> Option<(FlowEdgeToken, usize)> {
  // Dotted inline: `-. text .->` or `-. text .-`
  if let Some(after) = rest.strip_prefix("-.")
    && after.starts_with(char::is_whitespace)
  {
    for (suffix, style) in [
      (".->", RawEdgeStyle::Dashed),
      (".-x", RawEdgeStyle::Error),
      (".-", RawEdgeStyle::Dashed),
    ] {
      if let Some(end_idx) = after.find(suffix) {
        let lbl = normalize_multiline_text(&after[..end_idx]).join(" ");
        return Some((
          FlowEdgeToken {
            style,
            label: (!lbl.is_empty()).then_some(lbl),
            bidirectional: false,
          },
          2 + end_idx + suffix.len(),
        ));
      }
    }
  }

  // Thick inline: `== text ==>` or `== text ===`
  if let Some(after) = rest.strip_prefix("==")
    && after.starts_with(char::is_whitespace)
  {
    for suffix in ["===>", "==>", "==="] {
      if let Some(end_idx) = after.find(suffix) {
        let lbl = normalize_multiline_text(&after[..end_idx]).join(" ");
        return Some((
          FlowEdgeToken {
            style: RawEdgeStyle::Main,
            label: (!lbl.is_empty()).then_some(lbl),
            bidirectional: false,
          },
          2 + end_idx + suffix.len(),
        ));
      }
    }
  }

  // Solid inline: `-- text -->`, `-- text --x`, `-- text --o`, `-- text ---`
  if let Some(after) = rest.strip_prefix("--")
    && after.starts_with(char::is_whitespace)
  {
    for (suffix, style) in [
      ("---->", RawEdgeStyle::Normal),
      ("--->", RawEdgeStyle::Normal),
      ("-->", RawEdgeStyle::Normal),
      ("--x", RawEdgeStyle::Error),
      ("--o", RawEdgeStyle::Normal),
      ("---", RawEdgeStyle::Normal),
    ] {
      if let Some(end_idx) = after.find(suffix) {
        let lbl = normalize_multiline_text(&after[..end_idx]).join(" ");
        return Some((
          FlowEdgeToken {
            style,
            label: (!lbl.is_empty()).then_some(lbl),
            bidirectional: false,
          },
          2 + end_idx + suffix.len(),
        ));
      }
    }
  }

  None
}

fn match_edge_operator(cur: &str) -> Option<(RawEdgeStyle, usize)> {
  // Dotted: `-.->`, `-..->`, `-.-`, `-.-x`
  if cur.starts_with("-.") {
    let bytes = cur.as_bytes();
    let mut i = 1;
    while i < bytes.len() && (bytes[i] == b'.' || bytes[i] == b'-') {
      i += 1;
    }
    if i < bytes.len() && bytes[i] == b'>' {
      return Some((RawEdgeStyle::Dashed, i + 1));
    }
    if i < bytes.len() && bytes[i] == b'x' {
      return Some((RawEdgeStyle::Error, i + 1));
    }
    if i >= 3 {
      return Some((RawEdgeStyle::Dashed, i));
    }
  }

  // Thick: `==>`, `===>`, `===`
  if cur.starts_with("==") {
    let bytes = cur.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i] == b'=' {
      i += 1;
    }
    if i < bytes.len() && bytes[i] == b'>' {
      return Some((RawEdgeStyle::Main, i + 1));
    }
    if i >= 3 {
      return Some((RawEdgeStyle::Main, i));
    }
  }

  // Solid: `-->`, `--->`, `---`, `--x`, `--o`
  if cur.starts_with("--") {
    let bytes = cur.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i] == b'-' {
      i += 1;
    }
    if i < bytes.len() && bytes[i] == b'>' {
      return Some((RawEdgeStyle::Normal, i + 1));
    }
    if i < bytes.len() && bytes[i] == b'x' {
      return Some((RawEdgeStyle::Error, i + 1));
    }
    if i < bytes.len() && bytes[i] == b'o' {
      return Some((RawEdgeStyle::Normal, i + 1));
    }
    if i >= 3 {
      return Some((RawEdgeStyle::Normal, i));
    }
  }

  None
}

// ============================================================================
// Sequence Diagram Importer
// ============================================================================

enum SeqFrame {
  Group {
    kind: SeqGroupKind,
    label: String,
    main_events: Vec<SeqEvent>,
    else_branches: Vec<SeqBranch>,
    in_branch: bool,
  },
  /// Flattened container (`rect` or `box`) whose contents remain in the parent scope.
  Passthrough,
}

const SEQ_TONES: [Tone; 6] = [
  Tone::Slate,
  Tone::Blue,
  Tone::Purple,
  Tone::Green,
  Tone::Amber,
  Tone::Teal,
];

fn parse_sequence(
  body: &[SourceLine],
  frontmatter_title: Option<String>,
  options: &MermaidImportOptions,
) -> Result<MermaidImportResult, ImportError> {
  let mut warnings = Vec::new();
  let mut doc_title = frontmatter_title;
  let mut autonumber = false;

  let mut participants: Vec<Participant> = Vec::new();
  let mut participant_idx: HashMap<String, usize> = HashMap::new();
  let mut root_events: Vec<SeqEvent> = Vec::new();
  let mut stack: Vec<SeqFrame> = Vec::new();

  for src_line in body {
    let trimmed = src_line.text.trim();
    if trimmed.is_empty() {
      continue;
    }

    if trimmed.eq_ignore_ascii_case("autonumber") {
      autonumber = true;
      continue;
    }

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

    // Divider `== Phase ==`
    if trimmed.starts_with("==") && trimmed.ends_with("==") && trimmed.len() > 4 {
      let label = trimmed[2..trimmed.len() - 2].trim().to_owned();
      if !label.is_empty() {
        push_seq_event(
          &mut root_events,
          &mut stack,
          SeqEvent::Divider(SeqDivider { label }),
        );
      }
      continue;
    }

    // Box wrapper (`box Purple Backend ... end`) — unwrap participants gracefully.
    if strip_prefix_ci(trimmed, "box ").is_some() || trimmed.eq_ignore_ascii_case("box") {
      warnings.push(ImportWarning::new(
        src_line.line_no,
        "SEQUENCE_BOX_UNWRAPPED",
        "Mermaid `box` grouping is unwrapped; participants are preserved in order.",
      ));
      stack.push(SeqFrame::Passthrough);
      continue;
    }

    // Rect highlight wrapper (`rect rgb(...) ... end`) — flatten events gracefully.
    if strip_prefix_ci(trimmed, "rect ").is_some() || trimmed.eq_ignore_ascii_case("rect") {
      warnings.push(ImportWarning::new(
        src_line.line_no,
        "SEQUENCE_RECT_FLATTENED",
        "Mermaid `rect` background highlight is flattened; nested events are preserved.",
      ));
      stack.push(SeqFrame::Passthrough);
      continue;
    }

    // Participant / Actor declarations (including `create participant ...`).
    let decl_line = strip_prefix_ci(trimmed, "create ").map_or(trimmed, str::trim);
    if let Some(rest) = strip_prefix_ci(decl_line, "participant ") {
      register_declared_participant(
        rest,
        ParticipantKind::Service,
        &mut participants,
        &mut participant_idx,
      );
      continue;
    }
    if let Some(rest) = strip_prefix_ci(decl_line, "actor ") {
      register_declared_participant(
        rest,
        ParticipantKind::Actor,
        &mut participants,
        &mut participant_idx,
      );
      continue;
    }
    if strip_prefix_ci(trimmed, "destroy ").is_some()
      || strip_prefix_ci(trimmed, "link ").is_some()
      || strip_prefix_ci(trimmed, "links ").is_some()
      || strip_prefix_ci(trimmed, "properties ").is_some()
    {
      warnings.push(ImportWarning::new(
        src_line.line_no,
        "SEQUENCE_DIRECTIVE_SKIPPED",
        format!(
          "Skipped unsupported sequence directive `{}`.",
          trimmed.split_whitespace().next().unwrap_or("directive")
        ),
      ));
      continue;
    }

    // Standalone `activate X` / `deactivate X` lines.
    if let Some(rest) = strip_prefix_ci(trimmed, "activate ") {
      let target = rest.trim();
      ensure_participant(target, &mut participants, &mut participant_idx);
      if !attach_activation_flag(&mut root_events, &mut stack, target, true) {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "ORPHAN_ACTIVATE",
          format!("`activate {target}` had no immediately preceding message to attach to."),
        ));
      }
      continue;
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "deactivate ") {
      let target = rest.trim();
      ensure_participant(target, &mut participants, &mut participant_idx);
      if !attach_activation_flag(&mut root_events, &mut stack, target, false) {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "ORPHAN_DEACTIVATE",
          format!("`deactivate {target}` had no immediately preceding message to attach to."),
        ));
      }
      continue;
    }

    // Combined fragment opening keywords.
    if let Some((kind, label)) = parse_seq_group_open(trimmed) {
      stack.push(SeqFrame::Group {
        kind,
        label,
        main_events: Vec::new(),
        else_branches: Vec::new(),
        in_branch: false,
      });
      continue;
    }

    // Branch separators (`else`, `and`, `option`).
    if let Some(branch_label) = parse_seq_branch(trimmed) {
      if let Some(SeqFrame::Group {
        else_branches,
        in_branch,
        ..
      }) = stack.last_mut()
      {
        else_branches.push(SeqBranch {
          label: branch_label,
          events: Vec::new(),
        });
        *in_branch = true;
      } else {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "UNMATCHED_BRANCH",
          format!("Ignoring `{trimmed}` outside a combined fragment."),
        ));
      }
      continue;
    }

    // Closing `end`.
    if trimmed.eq_ignore_ascii_case("end") {
      match stack.pop() {
        Some(SeqFrame::Group {
          kind,
          label,
          main_events,
          else_branches,
          ..
        }) => {
          let non_empty_branches: Vec<SeqBranch> = else_branches
            .into_iter()
            .filter(|b| !b.events.is_empty())
            .collect();
          if main_events.is_empty() && non_empty_branches.is_empty() {
            warnings.push(ImportWarning::new(
              src_line.line_no,
              "EMPTY_GROUP_DROPPED",
              format!("Dropped empty sequence fragment '{label}'."),
            ));
          } else {
            push_seq_event(
              &mut root_events,
              &mut stack,
              SeqEvent::Group(SeqGroup {
                id: None,
                kind,
                label,
                events: main_events,
                else_branches: non_empty_branches,
              }),
            );
          }
        }
        Some(SeqFrame::Passthrough) => {}
        None => {
          warnings.push(ImportWarning::new(
            src_line.line_no,
            "UNMATCHED_END",
            "Ignoring stray `end` with no matching sequence block.",
          ));
        }
      }
      continue;
    }

    // Notes: `Note over A,B: text`, `Note left of A: text`, `Note right of A: text`.
    if let Some(note) = parse_seq_note(trimmed) {
      for p in &note.over {
        ensure_participant(p, &mut participants, &mut participant_idx);
      }
      push_seq_event(&mut root_events, &mut stack, SeqEvent::Note(note));
      continue;
    }

    // Sequence message `A->>+B: label`.
    if let Some((msg, bidir)) = parse_seq_message(trimmed) {
      if bidir {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "BIDIRECTIONAL_SEQ_ARROW",
          "Bidirectional sequence arrow mapped to a directed message.",
        ));
      }
      ensure_participant(&msg.from, &mut participants, &mut participant_idx);
      ensure_participant(&msg.to, &mut participants, &mut participant_idx);
      push_seq_event(&mut root_events, &mut stack, SeqEvent::Message(msg));
      continue;
    }

    warnings.push(ImportWarning::new(
      src_line.line_no,
      "UNPARSED_STATEMENT",
      format!("Skipped unrecognized sequence statement: `{trimmed}`"),
    ));
  }

  // Auto-close any unclosed fragments cleanly.
  while let Some(frame) = stack.pop() {
    if let SeqFrame::Group {
      kind,
      label,
      main_events,
      else_branches,
      ..
    } = frame
    {
      warnings.push(ImportWarning::new(
        body.last().map_or(1, |l| l.line_no),
        "UNCLOSED_GROUP",
        format!("Auto-closed unclosed sequence fragment '{label}'."),
      ));
      let non_empty_branches: Vec<SeqBranch> = else_branches
        .into_iter()
        .filter(|b| !b.events.is_empty())
        .collect();
      if !main_events.is_empty() || !non_empty_branches.is_empty() {
        push_seq_event(
          &mut root_events,
          &mut stack,
          SeqEvent::Group(SeqGroup {
            id: None,
            kind,
            label,
            events: main_events,
            else_branches: non_empty_branches,
          }),
        );
      }
    }
  }

  if participants.is_empty() || root_events.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "sequenceDiagram must contain at least one participant and one event".into(),
    });
  }

  // Assign cohesive tones across participants.
  for (i, p) in participants.iter_mut().enumerate() {
    if p.tone.is_none() {
      p.tone = Some(SEQ_TONES[i % SEQ_TONES.len()]);
    }
  }

  let title = options
    .title
    .clone()
    .or(doc_title)
    .unwrap_or_else(|| "Imported Mermaid Sequence Diagram".to_owned());
  let slug = options
    .slug
    .clone()
    .unwrap_or_else(|| slugify(&title, "mermaid-sequence"));

  let document = Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some("Imported from Mermaid sequenceDiagram".to_owned()),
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
    diagram: Diagram::Sequence(SequenceDiagram {
      autonumber,
      participants,
      events: root_events,
    }),
    overrides: Overrides::default(),
  };

  Ok(MermaidImportResult {
    document,
    source_kind: MermaidKind::Sequence,
    warnings,
  })
}

fn register_declared_participant(
  rest: &str,
  default_kind: ParticipantKind,
  participants: &mut Vec<Participant>,
  participant_idx: &mut HashMap<String, usize>,
) {
  // Handle optional Mermaid v11 `@{ "type": "database" }` suffix.
  let mut kind = default_kind;
  let core = if let Some(meta_pos) = rest.find("@{") {
    let meta_str = rest[meta_pos..].to_ascii_lowercase();
    if meta_str.contains("database") || meta_str.contains("db") {
      kind = ParticipantKind::Database;
    } else if meta_str.contains("queue") {
      kind = ParticipantKind::Queue;
    } else if meta_str.contains("actor") {
      kind = ParticipantKind::Actor;
    } else if meta_str.contains("boundary") || meta_str.contains("client") {
      kind = ParticipantKind::Client;
    }
    rest[..meta_pos].trim()
  } else {
    rest.trim()
  };

  let (id, raw_label) = split_participant_as(core);
  if id.is_empty() {
    return;
  }
  let (label, subtitle) = split_label_and_subtitle(&raw_label);
  let final_label = if label.is_empty() { id.clone() } else { label };

  if let Some(&idx) = participant_idx.get(&id) {
    participants[idx].label = final_label;
    if subtitle.is_some() {
      participants[idx].subtitle = subtitle;
    }
    participants[idx].kind = kind;
  } else {
    let idx = participants.len();
    participant_idx.insert(id.clone(), idx);
    participants.push(Participant {
      id,
      label: final_label,
      subtitle,
      kind,
      tone: None,
    });
  }
}

fn split_participant_as(s: &str) -> (String, String) {
  // Find case-insensitive ` as ` separator.
  let lower = s.to_ascii_lowercase();
  if let Some(pos) = lower.find(" as ") {
    let id = unquote_label(&s[..pos]);
    let alias = s[pos + 4..].trim().to_owned();
    (id, alias)
  } else {
    let id = unquote_label(s);
    (id.clone(), id)
  }
}

fn ensure_participant(
  id: &str,
  participants: &mut Vec<Participant>,
  participant_idx: &mut HashMap<String, usize>,
) {
  let clean = id.trim();
  if clean.is_empty() || participant_idx.contains_key(clean) {
    return;
  }
  let idx = participants.len();
  participant_idx.insert(clean.to_owned(), idx);
  participants.push(Participant {
    id: clean.to_owned(),
    label: clean.to_owned(),
    subtitle: None,
    kind: ParticipantKind::Service,
    tone: None,
  });
}

fn current_seq_events_mut<'a>(
  root_events: &'a mut Vec<SeqEvent>,
  stack: &'a mut [SeqFrame],
) -> &'a mut Vec<SeqEvent> {
  for frame in stack.iter_mut().rev() {
    if let SeqFrame::Group {
      main_events,
      else_branches,
      in_branch,
      ..
    } = frame
    {
      if *in_branch && let Some(last_branch) = else_branches.last_mut() {
        return &mut last_branch.events;
      }
      return main_events;
    }
  }
  root_events
}

fn push_seq_event(root_events: &mut Vec<SeqEvent>, stack: &mut [SeqFrame], ev: SeqEvent) {
  current_seq_events_mut(root_events, stack).push(ev);
}

fn attach_activation_flag(
  root_events: &mut Vec<SeqEvent>,
  stack: &mut [SeqFrame],
  target: &str,
  activate: bool,
) -> bool {
  let events = current_seq_events_mut(root_events, stack);
  for ev in events.iter_mut().rev() {
    if let SeqEvent::Message(msg) = ev {
      if activate && msg.to == target {
        msg.activate = true;
        return true;
      }
      if !activate && (msg.from == target || msg.to == target) {
        msg.deactivate = true;
        return true;
      }
      break;
    }
  }
  false
}

fn parse_seq_group_open(line: &str) -> Option<(SeqGroupKind, String)> {
  let keywords: &[(&str, SeqGroupKind)] = &[
    ("alt", SeqGroupKind::Alt),
    ("opt", SeqGroupKind::Opt),
    ("loop", SeqGroupKind::Loop),
    ("par", SeqGroupKind::Par),
    ("critical", SeqGroupKind::Critical),
    ("break", SeqGroupKind::Break),
  ];
  for &(kw, kind) in keywords {
    if let Some(rest) = strip_prefix_ci(line, kw)
      && (rest.is_empty() || rest.starts_with(char::is_whitespace))
    {
      let lbl = rest.trim();
      let label = if lbl.is_empty() {
        kw.to_owned()
      } else {
        lbl.to_owned()
      };
      return Some((kind, label));
    }
  }
  None
}

fn parse_seq_branch(line: &str) -> Option<String> {
  for kw in ["else", "and", "option"] {
    if let Some(rest) = strip_prefix_ci(line, kw)
      && (rest.is_empty() || rest.starts_with(char::is_whitespace))
    {
      let lbl = rest.trim();
      let label = if lbl.is_empty() {
        kw.to_owned()
      } else {
        lbl.to_owned()
      };
      return Some(label);
    }
  }
  None
}

fn parse_seq_note(line: &str) -> Option<SeqNote> {
  let rest = strip_prefix_ci(line, "note ")?.trim();
  let (position, after_pos) = if let Some(r) = strip_prefix_ci(rest, "over ") {
    (NotePosition::Over, r)
  } else if let Some(r) = strip_prefix_ci(rest, "left of ") {
    (NotePosition::Left, r)
  } else {
    let r = strip_prefix_ci(rest, "right of ")?;
    (NotePosition::Right, r)
  };

  let (targets_raw, text_raw) = after_pos.split_once(':')?;
  let over: Vec<String> = targets_raw
    .split(',')
    .map(|s| s.trim().to_owned())
    .filter(|s| !s.is_empty())
    .collect();
  if over.is_empty() {
    return None;
  }
  let lines = normalize_multiline_text(text_raw);
  let text = if lines.is_empty() {
    text_raw.trim().to_owned()
  } else {
    lines.join("\n")
  };
  Some(SeqNote {
    over,
    position,
    text,
  })
}

fn parse_seq_message(line: &str) -> Option<(SeqMessage, bool)> {
  // Split optional `: label` first (messages may also omit `: label` in rare cases,
  // though standard Mermaid always includes `:`).
  let (arrow_part, label_part) = match line.split_once(':') {
    Some((lhs, rhs)) => (lhs.trim(), rhs.trim()),
    None => (line.trim(), ""),
  };

  // Ordered longest/most-specific arrow tokens first.
  let arrows: &[(&str, MessageKind, bool)] = &[
    ("<<-->>", MessageKind::Return, true),
    ("<<->>", MessageKind::Sync, true),
    ("-->>", MessageKind::Return, false),
    ("->>", MessageKind::Sync, false),
    ("--)", MessageKind::Async, false),
    ("-)", MessageKind::Async, false),
    ("--x", MessageKind::Error, false),
    ("-x", MessageKind::Error, false),
    ("-->", MessageKind::Return, false),
    ("->", MessageKind::Sync, false),
  ];

  // Match the earliest arrow occurrence in `arrow_part`.
  let mut best: Option<(usize, &str, MessageKind, bool)> = None;
  for &(tok, kind, bidir) in arrows {
    if let Some(pos) = arrow_part.find(tok) {
      let better = match best {
        None => true,
        Some((best_pos, best_tok, _, _)) => {
          pos < best_pos || (pos == best_pos && tok.len() > best_tok.len())
        }
      };
      if better {
        best = Some((pos, tok, kind, bidir));
      }
    }
  }

  let (pos, tok, kind, bidir) = best?;
  let from = arrow_part[..pos].trim().to_owned();
  let mut rhs = arrow_part[pos + tok.len()..].trim();
  let mut activate = false;
  let mut deactivate = false;
  if let Some(stripped) = rhs.strip_prefix('+') {
    activate = true;
    rhs = stripped.trim();
  } else if let Some(stripped) = rhs.strip_prefix('-') {
    deactivate = true;
    rhs = stripped.trim();
  }
  let to = rhs.to_owned();
  if from.is_empty() || to.is_empty() {
    return None;
  }

  let lines = normalize_multiline_text(label_part);
  let label = if lines.is_empty() {
    String::new()
  } else {
    lines.join(" / ")
  };

  Some((
    SeqMessage {
      id: None,
      from,
      to,
      label,
      kind,
      activate,
      deactivate,
    },
    bidir,
  ))
}

/// Helper summarizing warning counts by code (useful for structured CLI/MCP telemetry).
#[must_use]
pub fn warning_code_histogram(warnings: &[ImportWarning]) -> BTreeMap<String, usize> {
  let mut map = BTreeMap::new();
  for w in warnings {
    *map.entry(w.code.clone()).or_insert(0) += 1;
  }
  map
}

#[cfg(test)]
mod tests {
  use super::*;
  #[cfg(feature = "bundled-fonts")]
  use crate::render::Engine;

  #[test]
  fn imports_rich_mermaid_flowchart_with_subgraphs_shapes_chains_and_cycles() {
    let mmd = r#"
```mermaid
---
title: 订单聚合支付流程图
---
%% Example real-world Mermaid flowchart
flowchart TB
  start([开始：用户提交订单]) ==> auth[网关鉴权与限流]
  auth -->|通过| risk{实时风控评分}
  auth --x|鉴权拒绝| finish([结束：返回结果])
  subgraph sg_pay["风控与支付子系统"]
    direction LR
    risk -->|低风险| pay_req[[聚合支付编排]]
    risk -.->|高风险| manual[/人工复核工单/]
    manual --> pay_req
    pay_req --> pay_cb{三方回调校验}
    pay_cb -- 超时/失败 --> retry[幂等重试]
    retry -. 重试 <= 3 次 .-> pay_req
  end
  subgraph sg_store [事务存储与通知]
    pay_cb ==>|支付成功| db[(订单主库 PG<br/>主从同步)]
    db --> mq>OrderPaid 队列]
    mq --> wh[仓储拣货] & notify[履约通知]
  end
  wh & notify --> finish
  classDef danger fill:#fee,stroke:#ef4444
  class retry danger
  style start fill:#dcfce7
```
"#;

    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import ok");
    assert_eq!(res.source_kind, MermaidKind::Flowchart);
    assert_eq!(res.document.meta.title, "订单聚合支付流程图");
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "SUBGRAPH_DIRECTION_IGNORED")
    );
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "STYLE_DIRECTIVE_SIMPLIFIED")
    );
    assert!(res.warnings.iter().any(|w| w.code == "DIRECTIVE_SKIPPED"));

    let Diagram::Flowchart(flow) = &res.document.diagram else {
      panic!("expected flowchart");
    };
    assert_eq!(flow.direction, FlowDirection::Tb);
    assert_eq!(flow.groups.len(), 2);

    let find_node = |id: &str| {
      flow
        .nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap_or_else(|| panic!("missing node {id}"))
    };
    assert_eq!(find_node("start").shape, FlowShape::Start);
    assert_eq!(find_node("finish").shape, FlowShape::End);
    assert_eq!(find_node("risk").shape, FlowShape::Decision);
    assert_eq!(find_node("pay_req").shape, FlowShape::Subroutine);
    assert_eq!(find_node("manual").shape, FlowShape::Io);
    assert_eq!(find_node("db").shape, FlowShape::Database);
    assert_eq!(find_node("db").subtitle.as_deref(), Some("主从同步"));
    assert_eq!(find_node("mq").shape, FlowShape::Queue);
    assert_eq!(find_node("retry").tone, Some(Tone::Red));

    // Verify `&` fan-out / fan-in expansion produced edges for both wh and notify.
    assert!(flow.edges.iter().any(|e| e.from == "mq" && e.to == "wh"));
    assert!(
      flow
        .edges
        .iter()
        .any(|e| e.from == "mq" && e.to == "notify")
    );
    assert!(
      flow
        .edges
        .iter()
        .any(|e| e.from == "wh" && e.to == "finish")
    );
    assert!(
      flow
        .edges
        .iter()
        .any(|e| e.from == "notify" && e.to == "finish")
    );
    assert!(
      flow
        .edges
        .iter()
        .any(|e| e.from == "auth" && e.to == "finish" && e.kind == EdgeKind::Error)
    );
    assert!(
      flow
        .edges
        .iter()
        .any(|e| e.from == "retry" && e.to == "pay_req" && e.kind == EdgeKind::Dashed)
    );

    // Lossless YAML & JSON roundtrip.
    let yaml = res.document.to_yaml().expect("to yaml");
    let reparsed = Document::from_yaml(&yaml).expect("reparse yaml");
    assert_eq!(reparsed, res.document);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered = engine.render(&res.document).expect("render imported flow");
      assert!(
        rendered.report.ok,
        "imported flowchart should pass all 8 lint gates, got: {:?}",
        rendered.report.diagnostics
      );
      assert!(rendered.svg.starts_with("<svg "));
    }
  }

  #[test]
  fn imports_flowchart_directions_chains_subgraph_edges_and_id_collisions() {
    let mmd = r#"
graph LR
  A[Start] --> B[Middle] --> C[Done]; C -.-> A
  subgraph A["Collision Group"]
    X[Inside]
  end
  subgraph EmptyGrp["Empty Group"]
  end
  B --> A
  X --> C
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import ok");
    let Diagram::Flowchart(flow) = &res.document.diagram else {
      panic!("expected flowchart");
    };
    assert_eq!(flow.direction, FlowDirection::Lr);
    // Group colliding with node ID `A` must be disambiguated to `sg_A`.
    assert!(flow.groups.iter().any(|g| g.id == "sg_A"));
    // Empty subgraph must be pruned with a warning.
    assert!(!flow.groups.iter().any(|g| g.title == "Empty Group"));
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "EMPTY_SUBGRAPH_DROPPED")
    );
    // Structural validation must pass cleanly with zero duplicate IDs or unknown refs.
    let ir_rep = res.document.validate();
    assert!(
      ir_rep.ok,
      "expected valid IR, got: {:?}",
      ir_rep.diagnostics
    );
  }

  #[test]
  fn imports_subgraph_targeted_edges_cleanly() {
    let mmd = r#"
flowchart TB
  entry[Gateway] --> sg_backend
  subgraph sg_backend["Backend Cluster"]
    svc[API Service] --> db[(Primary DB)]
  end
  sg_backend --> audit[Audit Log]
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import ok");
    let Diagram::Flowchart(flow) = &res.document.diagram else {
      panic!("expected flowchart");
    };
    assert!(
      flow
        .edges
        .iter()
        .any(|e| e.from == "entry" && e.to == "svc")
    );
    assert!(flow.edges.iter().any(|e| e.from == "db" && e.to == "audit"));
    assert_eq!(
      warning_code_histogram(&res.warnings).get("SUBGRAPH_EDGE_REMAPPED"),
      Some(&2)
    );
    assert!(res.document.validate().ok);
  }

  #[test]
  fn imports_rich_mermaid_sequence_with_nested_fragments_activations_and_notes() {
    let mmd = r#"
sequenceDiagram
  autonumber
  title: OAuth2 PKCE 授权交换时序图
  actor U as 用户终端
  participant App as Web 应用<br/>SPA Client
  box LightBlue Auth Core
    participant Auth as 认证服务
    participant DB as 用户数据库 @{ "type": "database" }
  end
  U->>+App: 点击登录按钮
  App->>Auth: GET /authorize (PKCE challenge)
  Auth-->>App: 302 重定向至登录页
  loop 最多 3 次凭据校验
    U->>+Auth: 提交账号与动态口令
    Auth->>DB: 查询用户与 MFA 状态
    alt 校验成功
      DB-->>Auth: 返回用户档案
      Auth->>Auth: 签发一次性 Authorization Code
      Auth-->>-App: 302 callback?code=...
    else 凭据错误
      DB--xAuth: 校验失败计数 +1
      Auth--xU: 401 提示重试
    end
  end
  == Token 兑换阶段 ==
  App->>+Auth: POST /oauth/token (code + verifier)
  Note over App,Auth: 校验 SHA256(verifier) == challenge
  Auth--)Audit: 异步写入登录审计事件
  Auth-->>-App: 200 Access Token + Refresh Token
  deactivate App
  Note right of U: 会话建立完成<br/>跳转控制台首页
"#;

    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import ok");
    assert_eq!(res.source_kind, MermaidKind::Sequence);
    assert_eq!(res.document.meta.title, "OAuth2 PKCE 授权交换时序图");
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "SEQUENCE_BOX_UNWRAPPED")
    );

    let Diagram::Sequence(seq) = &res.document.diagram else {
      panic!("expected sequence");
    };
    assert!(seq.autonumber);
    // 4 declared + 1 implicit `Audit` participant.
    assert_eq!(seq.participants.len(), 5);
    assert_eq!(seq.participants[0].kind, ParticipantKind::Actor);
    assert_eq!(seq.participants[1].subtitle.as_deref(), Some("SPA Client"));
    assert_eq!(seq.participants[3].kind, ParticipantKind::Database);
    assert_eq!(seq.participants[4].id, "Audit");

    // Verify nested loop -> alt + else_branches, divider, notes, async/error/return arrows.
    assert!(seq.events.iter().any(|e| matches!(
      e,
      SeqEvent::Group(g) if g.kind == SeqGroupKind::Loop
        && g.events.iter().any(|inner| matches!(inner, SeqEvent::Group(alt) if alt.kind == SeqGroupKind::Alt && alt.else_branches.len() == 1))
    )));
    assert!(
      seq
        .events
        .iter()
        .any(|e| matches!(e, SeqEvent::Divider(d) if d.label.contains("Token")))
    );
    assert!(seq.events.iter().any(|e| matches!(
      e,
      SeqEvent::Message(m) if m.to == "Audit" && m.kind == MessageKind::Async
    )));
    assert!(seq.events.iter().any(|e| matches!(
      e,
      SeqEvent::Note(n) if n.position == NotePosition::Over && n.over == vec!["App", "Auth"]
    )));

    let yaml = res.document.to_yaml().expect("to yaml");
    let reparsed = Document::from_yaml(&yaml).expect("reparse yaml");
    assert_eq!(reparsed, res.document);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered = engine.render(&res.document).expect("render imported seq");
      assert!(
        rendered.report.ok,
        "imported sequence should pass all 8 lint gates, got: {:?}",
        rendered.report.diagnostics
      );
      assert!(rendered.svg.starts_with("<svg "));
    }
  }

  #[test]
  fn imports_sequence_par_critical_opt_break_and_rect_flattening() {
    let mmd = r#"
sequenceDiagram
  participant API
  participant Cache
  participant DB
  opt 缓存预热开关开启
    rect rgb(240, 248, 255)
      API->>Cache: GET key
    end
  end
  par 并行查询
    API->>Cache: 读取热点数据
  and 异步降级
    API->>DB: 读取主库快照
  end
  critical 分布式锁段
    API->>DB: UPDATE balance
  option 锁超时
    API--xDB: 回滚事务
  end
  break 熔断触发
    API--xAPI: 快速失败
  end
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import ok");
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "SEQUENCE_RECT_FLATTENED")
    );
    let Diagram::Sequence(seq) = &res.document.diagram else {
      panic!("expected sequence");
    };
    assert_eq!(seq.events.len(), 4);
    assert!(res.document.validate().ok);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let report = engine.validate(&res.document);
      assert!(
        report.ok,
        "unexpected lint errors: {:?}",
        report.diagnostics
      );
    }
  }

  #[test]
  fn rejects_empty_and_unsupported_mermaid_inputs_cleanly() {
    assert_eq!(
      import_mermaid("   \n%% comment only\n", &MermaidImportOptions::default()).unwrap_err(),
      ImportError::EmptyInput
    );
    assert!(matches!(
      import_mermaid("gantt\n  title Schedule", &MermaidImportOptions::default()),
      Err(ImportError::UnsupportedDiagram(_))
    ));
    assert!(matches!(
      import_mermaid(
        "flowchart TB\n  %% no nodes",
        &MermaidImportOptions::default()
      ),
      Err(ImportError::ParseError { .. })
    ));
    assert!(matches!(
      import_mermaid(
        "sequenceDiagram\n  participant A",
        &MermaidImportOptions::default()
      ),
      Err(ImportError::ParseError { .. })
    ));
  }

  #[test]
  fn imports_golden_mermaid_corpus_files_with_zero_lint_errors() {
    let samples = [
      (
        include_str!("../../../../fixtures/mermaid/order-flow.mmd"),
        MermaidKind::Flowchart,
      ),
      (
        include_str!("../../../../fixtures/mermaid/oauth-sequence.mmd"),
        MermaidKind::Sequence,
      ),
    ];

    #[cfg(feature = "bundled-fonts")]
    let mut engine = Engine::bundled();

    for (src, expected_kind) in samples {
      let res = import_mermaid(src, &MermaidImportOptions::default()).expect("import corpus");
      assert_eq!(res.source_kind, expected_kind);
      let ir_rep = res.document.validate();
      assert!(ir_rep.ok, "IR validation failed: {:?}", ir_rep.diagnostics);

      #[cfg(feature = "bundled-fonts")]
      {
        let rendered = engine.render(&res.document).expect("render corpus");
        assert!(
          rendered.report.ok,
          "8-gate lint failed on {:?}: {:?}",
          expected_kind, rendered.report.diagnostics
        );
      }
    }
  }
}
