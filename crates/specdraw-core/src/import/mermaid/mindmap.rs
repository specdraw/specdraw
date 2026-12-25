//! Mermaid `mindmap` importer to IR v0.1 [`MindmapDiagram`].

use std::collections::{HashMap, HashSet};

use crate::ir::{
  CanvasConfig, Diagram, Document, Meta, MindmapDiagram, MindmapLayout, MindmapNode, Overrides,
  ThemeConfig, Tone, default_ir_version,
};

use super::{
  ImportError, ImportWarning, MermaidImportOptions, MermaidImportResult, MermaidKind, SourceLine,
  infer_tone_from_class_name, parse_classdef_tones, parse_style_tones, sanitize_id, slugify,
  split_label_and_subtitle, strip_prefix_ci, unquote_label,
};

#[derive(Debug, Clone)]
struct LogicalMindLine {
  line_no: usize,
  indent: usize,
  text: String,
}

#[derive(Debug, Clone)]
struct RawMindNode {
  id: String,
  raw_id: Option<String>,
  title: String,
  note: Option<String>,
  tone: Option<Tone>,
  classes: Vec<(usize, String)>,
  children: Vec<usize>,
}

pub(super) fn parse_mindmap(
  body: &[SourceLine],
  frontmatter_title: Option<String>,
  options: &MermaidImportOptions,
) -> Result<MermaidImportResult, ImportError> {
  let merged = merge_multiline_strings(body);
  let mut warnings = Vec::new();
  let mut doc_title = frontmatter_title;

  let mut nodes: Vec<RawMindNode> = Vec::new();
  let mut stack: Vec<(usize, usize)> = Vec::new(); // (indent, node_idx)
  let mut used_ids: HashSet<String> = HashSet::new();
  let mut seq = 0usize;

  let mut class_tones: HashMap<String, Tone> = HashMap::new();
  let mut default_tone: Option<Tone> = None;
  let mut pending_class_assigns: Vec<(usize, Vec<String>, String)> = Vec::new();
  let mut pending_style_tones: Vec<(Vec<String>, Tone)> = Vec::new();

  for entry in merged {
    let trimmed = entry.text.trim();
    if trimmed.is_empty() {
      continue;
    }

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

    if let Some(rest) = strip_prefix_ci(trimmed, "classdef ") {
      let mapped = parse_classdef_tones(rest);
      if mapped.is_empty() {
        warnings.push(ImportWarning::new(
          entry.line_no,
          "DIRECTIVE_SKIPPED",
          "Skipped `classDef` directive with no parseable color properties.",
        ));
      } else {
        for (cls, tone) in mapped {
          if cls.eq_ignore_ascii_case("default") {
            default_tone = Some(tone);
          } else {
            class_tones.insert(cls, tone);
          }
        }
        warnings.push(ImportWarning::new(
          entry.line_no,
          "STYLE_DIRECTIVE_SIMPLIFIED",
          "Mermaid `classDef` styling is mapped to semantic theme tones where possible.",
        ));
      }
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
        pending_class_assigns.push((entry.line_no, targets, cls));
      }
      continue;
    }

    if let Some(rest) = strip_prefix_ci(trimmed, "style ") {
      if let Some((targets, tone)) = parse_style_tones(rest) {
        pending_style_tones.push((targets, tone));
        warnings.push(ImportWarning::new(
          entry.line_no,
          "STYLE_DIRECTIVE_SIMPLIFIED",
          format!(
            "Mermaid `style` directive mapped to semantic theme tone `{}`.",
            tone.as_str()
          ),
        ));
      } else {
        warnings.push(ImportWarning::new(
          entry.line_no,
          "DIRECTIVE_SKIPPED",
          "Skipped Mermaid `style` directive with no parseable color properties.",
        ));
      }
      continue;
    }

    // Mermaid mindmap icon metadata (`::icon(fa fa-book)`) applies to previous node.
    if strip_prefix_ci(trimmed, "::icon(").is_some() {
      warnings.push(ImportWarning::new(
        entry.line_no,
        "MINDMAP_ICON_SKIPPED",
        "Skipped Mermaid mindmap `::icon(...)` class (pure SVG omits icon fonts).",
      ));
      continue;
    }

    // Standalone class directive line (`:::urgent large`) applies to the most recent node.
    if let Some(cls_rest) = trimmed.strip_prefix(":::") {
      if let Some(&(_, last_idx)) = stack.last() {
        for tok in cls_rest.split_whitespace() {
          if !tok.is_empty() {
            nodes[last_idx]
              .classes
              .push((entry.line_no, tok.to_owned()));
          }
        }
      } else {
        warnings.push(ImportWarning::new(
          entry.line_no,
          "MINDMAP_CLASS_IGNORED",
          "Ignored standalone `:::` class directive appearing before the root node.",
        ));
      }
      continue;
    }

    let parsed = parse_mindmap_node_line(trimmed);
    if parsed.title.is_empty() {
      warnings.push(ImportWarning::new(
        entry.line_no,
        "UNPARSED_STATEMENT",
        format!("Skipped empty mindmap node line: `{trimmed}`"),
      ));
      continue;
    }

    let is_root = nodes.is_empty();
    let id = allocate_node_id(
      parsed.raw_id.as_deref(),
      &parsed.title,
      is_root,
      &mut used_ids,
      &mut seq,
    );

    let node_idx = nodes.len();
    nodes.push(RawMindNode {
      id,
      raw_id: parsed.raw_id,
      title: parsed.title,
      note: parsed.note,
      tone: None,
      classes: parsed
        .inline_classes
        .into_iter()
        .map(|cls| (entry.line_no, cls))
        .collect(),
      children: Vec::new(),
    });

    if is_root {
      stack.push((entry.indent, node_idx));
      continue;
    }

    while stack.len() > 1 && stack.last().is_some_and(|&(ind, _)| ind >= entry.indent) {
      stack.pop();
    }

    if let Some(&(root_indent, root_idx)) = stack.first() {
      if stack.len() == 1 && entry.indent <= root_indent {
        warnings.push(ImportWarning::new(
          entry.line_no,
          "MINDMAP_EXTRA_ROOT_ATTACHED",
          format!(
            "Node '{}' appeared at or left of root indentation; attached as a child of the root node.",
            nodes[node_idx].title
          ),
        ));
        nodes[root_idx].children.push(node_idx);
        stack.push((root_indent + 1, node_idx));
      } else if let Some(&(_, parent_idx)) = stack.last() {
        nodes[parent_idx].children.push(node_idx);
        stack.push((entry.indent, node_idx));
      }
    }
  }

  if nodes.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "mindmap contains no root node".into(),
    });
  }

  // Build lookup from finalized ID and raw explicit ID to arena index.
  let mut id_lookup: HashMap<String, usize> = HashMap::new();
  for (idx, node) in nodes.iter().enumerate() {
    id_lookup.insert(node.id.clone(), idx);
    if let Some(raw) = &node.raw_id {
      id_lookup.entry(raw.clone()).or_insert(idx);
    }
  }

  // Apply styling with precedence: `classDef default` < `:::` / `class` < inline `style`.
  if let Some(tone) = default_tone {
    for node in &mut nodes {
      node.tone = Some(tone);
    }
  }

  for node in &mut nodes {
    let mut matched_any = false;
    let mut unmatched_line: Option<(usize, String)> = None;
    for (line_no, cls) in &node.classes {
      if let Some(&tone) = class_tones.get(cls) {
        node.tone = Some(tone);
        matched_any = true;
      } else if let Some(tone) = infer_tone_from_class_name(cls) {
        node.tone = Some(tone);
        matched_any = true;
      } else if unmatched_line.is_none() {
        unmatched_line = Some((*line_no, cls.clone()));
      }
    }
    if !matched_any && let Some((line_no, cls)) = unmatched_line {
      warnings.push(ImportWarning::new(
        line_no,
        "MINDMAP_CLASS_IGNORED",
        format!(
          "Mindmap class `:::{cls}` has no matching `classDef` or semantic tone name; inheriting automatic branch palette."
        ),
      ));
    }
  }

  for (line_no, targets, cls) in pending_class_assigns {
    let resolved_tone = class_tones
      .get(&cls)
      .copied()
      .or_else(|| infer_tone_from_class_name(&cls));
    if let Some(tone) = resolved_tone {
      for target in targets {
        if let Some(&idx) = id_lookup.get(&target) {
          nodes[idx].tone = Some(tone);
        }
      }
    } else {
      warnings.push(ImportWarning::new(
        line_no,
        "MINDMAP_CLASS_IGNORED",
        format!("Mindmap class `{cls}` has no matching `classDef` or semantic tone name."),
      ));
    }
  }

  for (targets, tone) in pending_style_tones {
    for target in targets {
      if let Some(&idx) = id_lookup.get(&target) {
        nodes[idx].tone = Some(tone);
      }
    }
  }

  let root = build_mindmap_tree(&nodes, 0);
  let title = options
    .title
    .clone()
    .or(doc_title)
    .or_else(|| (!root.title.trim().is_empty()).then(|| root.title.clone()))
    .unwrap_or_else(|| "Imported Mermaid Mindmap".to_owned());
  let slug = options
    .slug
    .clone()
    .unwrap_or_else(|| slugify(&title, "mermaid-mindmap"));

  let document = Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some("Imported from Mermaid mindmap".to_owned()),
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
    diagram: Diagram::Mindmap(MindmapDiagram {
      layout: MindmapLayout::Balanced,
      root,
      relations: Vec::new(),
    }),
    overrides: Overrides::default(),
  };

  Ok(MermaidImportResult {
    document,
    source_kind: MermaidKind::Mindmap,
    warnings,
  })
}

fn build_mindmap_tree(arena: &[RawMindNode], idx: usize) -> MindmapNode {
  let raw = &arena[idx];
  MindmapNode {
    id: raw.id.clone(),
    title: raw.title.clone(),
    note: raw.note.clone(),
    badge: None,
    tone: raw.tone,
    side: None,
    collapsed: false,
    children: raw
      .children
      .iter()
      .map(|&child_idx| build_mindmap_tree(arena, child_idx))
      .collect(),
  }
}

/// Joins lines that contain an unclosed quoted/Markdown string (`"` ... `"`).
fn merge_multiline_strings(body: &[SourceLine]) -> Vec<LogicalMindLine> {
  let mut out: Vec<LogicalMindLine> = Vec::new();
  let mut i = 0usize;
  while i < body.len() {
    let first = &body[i];
    let mut combined = first.text.clone();
    while has_unclosed_double_quote(&combined) && i + 1 < body.len() {
      i += 1;
      combined.push('\n');
      combined.push_str(&body[i].text);
    }
    out.push(LogicalMindLine {
      line_no: first.line_no,
      indent: first.indent,
      text: combined,
    });
    i += 1;
  }
  out
}

fn has_unclosed_double_quote(s: &str) -> bool {
  let bytes = s.as_bytes();
  let mut in_quotes = false;
  for (i, &b) in bytes.iter().enumerate() {
    if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
      in_quotes = !in_quotes;
    }
  }
  in_quotes
}

struct ParsedMindNode {
  raw_id: Option<String>,
  title: String,
  note: Option<String>,
  inline_classes: Vec<String>,
}

fn parse_mindmap_node_line(raw: &str) -> ParsedMindNode {
  let (core, inline_classes) = split_trailing_inline_classes(raw.trim());
  let (raw_id, label_raw) = parse_shape_and_id(core);
  let cleaned = clean_markdown_string(&label_raw);
  let (mut title, note) = split_label_and_subtitle(&cleaned);
  if title.is_empty()
    && let Some(id) = &raw_id
  {
    title = id.clone();
  }
  ParsedMindNode {
    raw_id,
    title,
    note,
    inline_classes,
  }
}

/// Strips trailing `:::classA classB` outside quotes and delimiters.
fn split_trailing_inline_classes(s: &str) -> (&str, Vec<String>) {
  let bytes = s.as_bytes();
  let mut in_quotes = false;
  let mut i = 0usize;
  while i + 3 <= bytes.len() {
    let b = bytes[i];
    if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
      in_quotes = !in_quotes;
      i += 1;
      continue;
    }
    if !in_quotes && &bytes[i..i + 3] == b":::" {
      let head = s[..i].trim_end();
      let tail = s[i + 3..].trim();
      if !head.is_empty() && !tail.is_empty() {
        let classes: Vec<String> = tail
          .split(|c: char| c.is_whitespace() || c == ',')
          .filter(|tok| !tok.is_empty())
          .map(ToOwned::to_owned)
          .collect();
        return (head, classes);
      }
    }
    i += 1;
  }
  (s, Vec::new())
}

/// Parses optional explicit node ID + Mermaid mindmap shape delimiters, guarding balanced pairs.
fn parse_shape_and_id(s: &str) -> (Option<String>, String) {
  // Ordered longest delimiter first so `(((` beats `((` beats `(` and `))` beats `)`.
  const SHAPES: &[(&str, &str)] = &[
    ("(((", ")))"),
    ("((", "))"),
    ("([", "])"),
    ("{{", "}}"),
    ("))", "(("),
    ("[", "]"),
    ("(", ")"),
    (")", "("),
  ];

  // 1. Anonymous shaped node (no ID prefix): e.g. `((Central Idea))`, `[Square]`, `)Cloud(`.
  for &(open, close) in SHAPES {
    if let Some(inner) = strip_balanced_wrapper(s, open, close) {
      return (None, inner.to_owned());
    }
  }

  // 2. Explicit identifier immediately followed by a shape delimiter: e.g. `root((SpecDraw))`.
  let bytes = s.as_bytes();
  if let Some(&first) = bytes.first()
    && (first.is_ascii_alphabetic() || first == b'_')
  {
    let mut id_end = 1usize;
    while id_end < bytes.len()
      && (bytes[id_end].is_ascii_alphanumeric() || matches!(bytes[id_end], b'_' | b'-'))
    {
      id_end += 1;
    }
    if id_end < bytes.len() {
      let candidate_id = &s[..id_end];
      let rest = &s[id_end..];
      for &(open, close) in SHAPES {
        if let Some(inner) = strip_balanced_wrapper(rest, open, close) {
          return (Some(candidate_id.to_owned()), inner.to_owned());
        }
      }
    }
  }

  // 3. Plain-text node (preserves text like `HTTP (REST)` or `(A) and (B)` verbatim).
  (None, s.to_owned())
}

/// Strips `open` and `close` only when `open` at byte 0 matches `close` at the very end.
fn strip_balanced_wrapper<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
  if s.len() < open.len() + close.len() || !s.starts_with(open) || !s.ends_with(close) {
    return None;
  }
  let inner = &s[open.len()..s.len() - close.len()];

  // Inverted delimiters (`)`...`(` and `))`...`((`) are unique to Mermaid cloud/bang shapes.
  if open == ")" || open == "))" {
    return Some(inner);
  }

  // For standard bracket pairs, ensure the opener does not close prematurely in the middle
  // (e.g. `(A) and (B)` must NOT be stripped to `A) and (B`).
  let (open_ch, close_ch) = match open.as_bytes()[0] {
    b'(' => (b'(', b')'),
    b'[' => (b'[', b']'),
    b'{' => (b'{', b'}'),
    _ => return Some(inner),
  };

  let mut depth = open.bytes().filter(|&b| b == open_ch).count() as i32;
  let mut in_quotes = false;
  let bytes = s.as_bytes();
  let stop_before = bytes.len() - close.len();
  let mut i = open.len();
  while i < stop_before {
    let b = bytes[i];
    if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
      in_quotes = !in_quotes;
    } else if !in_quotes {
      if b == open_ch {
        depth += 1;
      } else if b == close_ch {
        depth -= 1;
        if depth <= 0 {
          return None;
        }
      }
    }
    i += 1;
  }
  Some(inner)
}

/// Cleans Mermaid Markdown strings (`` "`...`" ``) and strips `**bold**` while keeping `` `code` ``.
fn clean_markdown_string(raw: &str) -> String {
  let trimmed = raw.trim();
  let unwrapped = if trimmed.len() >= 4 && trimmed.starts_with("\"`") && trimmed.ends_with("`\"") {
    trimmed[2..trimmed.len() - 2].trim().to_owned()
  } else {
    unquote_label(trimmed)
  };
  strip_emphasis_markers(&unwrapped)
}

/// Removes paired `**...**` and `__...__` Markdown emphasis while preserving inline `` `code` ``.
fn strip_emphasis_markers(s: &str) -> String {
  let mut out = String::with_capacity(s.len());
  let chars: Vec<char> = s.chars().collect();
  let mut in_code = false;
  let mut i = 0usize;
  while i < chars.len() {
    if chars[i] == '`' {
      in_code = !in_code;
      out.push('`');
      i += 1;
      continue;
    }
    if !in_code
      && i + 1 < chars.len()
      && ((chars[i] == '*' && chars[i + 1] == '*') || (chars[i] == '_' && chars[i + 1] == '_'))
    {
      i += 2;
      continue;
    }
    out.push(chars[i]);
    i += 1;
  }
  out
}

fn allocate_node_id(
  raw_id: Option<&str>,
  title: &str,
  is_root: bool,
  used_ids: &mut HashSet<String>,
  seq: &mut usize,
) -> String {
  let base = if let Some(explicit) = raw_id {
    sanitize_id(explicit, "node", seq)
  } else if is_root {
    "root".to_owned()
  } else {
    let slug = slugify(title, "");
    if slug.is_empty() {
      *seq += 1;
      format!("n_{seq}")
    } else {
      let truncated: String = slug.chars().take(32).collect();
      truncated.trim_end_matches('-').replace('-', "_")
    }
  };

  let base = if base.is_empty() {
    *seq += 1;
    format!("n_{seq}")
  } else {
    base
  };

  if used_ids.insert(base.clone()) {
    return base;
  }
  let mut suffix = 2usize;
  loop {
    let candidate = format!("{base}_{suffix}");
    if used_ids.insert(candidate.clone()) {
      return candidate;
    }
    suffix += 1;
  }
}
