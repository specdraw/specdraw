//! One-way Mermaid importer to canonical IR v0.1.
//!
//! Converts mainstream real-world Mermaid sources (`flowchart` / `graph`,
//! `sequenceDiagram`, `mindmap`, `classDiagram`, `erDiagram`, `stateDiagram-v2`,
//! `C4Context` / `C4Container` / `C4Component`, and `gantt`) into clean, idiomatic
//! `.specdraw.yaml` documents without external regex or parser crates so the
//! importer stays fast, deterministic, and `wasm32-unknown-unknown` compatible.

mod c4;
mod class;
mod er;
mod flowchart;
mod gantt;
mod mindmap;
mod sequence;
mod state;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{ImportError, ImportWarning};
use crate::ir::{
  C4ElementKind, ClassStereotype, Diagram, Document, EdgeKind, ErKeyKind, FlowDirection, FlowShape,
  GanttTaskStatus, ParticipantKind, StateKind, ThemePreset, Tone,
};

/// Recognized Mermaid diagram family supported by the importer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MermaidKind {
  Flowchart,
  Sequence,
  Mindmap,
  Class,
  Er,
  State,
  C4,
  Gantt,
}

impl MermaidKind {
  /// Canonical snake_case identifier matching serde serialization.
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Flowchart => "flowchart",
      Self::Sequence => "sequence",
      Self::Mindmap => "mindmap",
      Self::Class => "class",
      Self::Er => "er",
      Self::State => "state",
      Self::C4 => "c4",
      Self::Gantt => "gantt",
    }
  }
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
  /// Opt-in SpecDraw visual polish: fills missing semantic node tones by shape/role
  /// and enables animated flow highlights on primary (`main`) paths without overriding
  /// explicit Mermaid `classDef`/`style`/`linkStyle` colors or altering topology.
  pub enhance: bool,
}

/// Successful output of [`import_mermaid`].
#[derive(Debug, Clone)]
pub struct MermaidImportResult {
  pub document: Document,
  pub source_kind: MermaidKind,
  pub warnings: Vec<ImportWarning>,
}

/// Returns `true` if the preprocessed input begins with a supported Mermaid diagram header.
#[must_use]
pub(super) fn looks_like_mermaid(input: &str) -> bool {
  let (_, lines) = preprocess_source(input);
  let Some(first) = lines.iter().find(|l| !l.text.is_empty()) else {
    return false;
  };
  let h = first.text.trim().to_ascii_lowercase();
  matches!(
    h.as_str(),
    "flowchart"
      | "graph"
      | "sequencediagram"
      | "mindmap"
      | "classdiagram"
      | "classdiagram-v2"
      | "erdiagram"
      | "statediagram"
      | "statediagram-v2"
      | "c4context"
      | "c4container"
      | "c4component"
      | "c4dynamic"
      | "c4deployment"
      | "gantt"
  ) || h.starts_with("flowchart ")
    || h.starts_with("graph ")
    || h.starts_with("sequencediagram ")
    || h.starts_with("mindmap ")
    || h.starts_with("classdiagram ")
    || h.starts_with("classdiagram-v2 ")
    || h.starts_with("erdiagram ")
    || h.starts_with("statediagram ")
    || h.starts_with("statediagram-v2 ")
    || h.starts_with("c4context ")
    || h.starts_with("c4container ")
    || h.starts_with("c4component ")
    || h.starts_with("c4dynamic ")
    || h.starts_with("c4deployment ")
    || h.starts_with("gantt ")
}

/// Logical source line retaining its original 1-based line number and leading indent.
#[derive(Debug, Clone)]
pub(super) struct SourceLine {
  pub(super) line_no: usize,
  pub(super) indent: usize,
  pub(super) text: String,
}

pub(super) const GROUP_TONES: [Tone; 5] = [
  Tone::Blue,
  Tone::Teal,
  Tone::Purple,
  Tone::Amber,
  Tone::Slate,
];

/// Converts a supported Mermaid diagram string into an IR v0.1 [`Document`].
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

  let mut result = if header_lower == "flowchart"
    || header_lower.starts_with("flowchart ")
    || header_lower == "graph"
    || header_lower.starts_with("graph ")
  {
    flowchart::parse_flowchart(header_raw, body, frontmatter_title, options)
  } else if header_lower == "sequencediagram" || header_lower.starts_with("sequencediagram ") {
    sequence::parse_sequence(body, frontmatter_title, options)
  } else if header_lower == "mindmap" || header_lower.starts_with("mindmap ") {
    mindmap::parse_mindmap(body, frontmatter_title, options)
  } else if header_lower == "classdiagram"
    || header_lower.starts_with("classdiagram ")
    || header_lower == "classdiagram-v2"
    || header_lower.starts_with("classdiagram-v2 ")
  {
    class::parse_class(body, frontmatter_title, options)
  } else if header_lower == "erdiagram" || header_lower.starts_with("erdiagram ") {
    er::parse_er(body, frontmatter_title, options)
  } else if header_lower == "statediagram-v2"
    || header_lower.starts_with("statediagram-v2 ")
    || header_lower == "statediagram"
    || header_lower.starts_with("statediagram ")
  {
    state::parse_state(body, frontmatter_title, options)
  } else if header_lower == "c4context"
    || header_lower.starts_with("c4context ")
    || header_lower == "c4container"
    || header_lower.starts_with("c4container ")
    || header_lower == "c4component"
    || header_lower.starts_with("c4component ")
    || header_lower == "c4dynamic"
    || header_lower.starts_with("c4dynamic ")
    || header_lower == "c4deployment"
    || header_lower.starts_with("c4deployment ")
  {
    c4::parse_c4(header_raw, body, frontmatter_title, options)
  } else if header_lower == "gantt" || header_lower.starts_with("gantt ") {
    gantt::parse_gantt(body, frontmatter_title, options)
  } else {
    Err(ImportError::UnsupportedDiagram(header_raw.to_owned()))
  }?;

  if options.enhance {
    apply_specdraw_enhancement(&mut result.document);
  }
  Ok(result)
}

/// Applies deterministic, opt-in SpecDraw visual polish to an imported IR document:
/// - Assigns WCAG-AA semantic `tone` by node shape, stereotype, participant role, or FK/PK structure
///   only when no explicit tone came from Mermaid `classDef`/`style`.
/// - Enables subtle `animated: true` on primary (`EdgeKind::Main`) flow/state edges unless already set.
/// - Preserves graph topology, labels, connectors, and all explicit Mermaid colors verbatim.
pub(crate) fn apply_specdraw_enhancement(doc: &mut Document) {
  match &mut doc.diagram {
    Diagram::Flowchart(flow) => {
      for node in &mut flow.nodes {
        if node.tone.is_some() {
          continue;
        }
        node.tone = match node.shape {
          FlowShape::Start => Some(Tone::Green),
          FlowShape::End => Some(Tone::Slate),
          FlowShape::Decision => Some(Tone::Amber),
          FlowShape::Database => Some(Tone::Purple),
          FlowShape::Queue => Some(Tone::Teal),
          FlowShape::Subroutine => Some(Tone::Purple),
          FlowShape::Io => Some(Tone::Blue),
          FlowShape::Cloud => Some(Tone::Blue),
          FlowShape::Gateway => Some(Tone::Teal),
          FlowShape::Cache => Some(Tone::Amber),
          FlowShape::User => Some(Tone::Blue),
          FlowShape::Process => node.group.is_none().then_some(Tone::Blue),
        };
      }
      for edge in &mut flow.edges {
        if edge.kind == EdgeKind::Main && edge.animated.is_none() {
          edge.animated = Some(true);
        }
      }
    }
    Diagram::Class(cd) => {
      for cls in &mut cd.classes {
        if cls.tone.is_some() {
          continue;
        }
        cls.tone = match cls.stereotype {
          ClassStereotype::Interface | ClassStereotype::Trait => Some(Tone::Teal),
          ClassStereotype::Abstract => Some(Tone::Purple),
          ClassStereotype::Enum => Some(Tone::Amber),
          ClassStereotype::Service => Some(Tone::Green),
          ClassStereotype::Struct => Some(Tone::Slate),
          ClassStereotype::Class => cls.package.is_none().then_some(Tone::Blue),
        };
      }
    }
    Diagram::Er(er) => {
      for entity in &mut er.entities {
        if entity.tone.is_some() {
          continue;
        }
        let fk_count = entity
          .columns
          .iter()
          .filter(|c| c.key == Some(ErKeyKind::Fk))
          .count();
        entity.tone = Some(if fk_count >= 2 {
          Tone::Amber
        } else if fk_count == 1 {
          Tone::Teal
        } else {
          Tone::Blue
        });
      }
    }
    Diagram::State(sd) => {
      for st in &mut sd.states {
        if st.tone.is_some() {
          continue;
        }
        st.tone = match st.kind {
          StateKind::Initial => Some(Tone::Green),
          StateKind::Final => Some(Tone::Slate),
          StateKind::Choice => Some(Tone::Amber),
          StateKind::ForkJoin => Some(Tone::Purple),
          StateKind::Normal => st.region.is_none().then_some(Tone::Blue),
        };
      }
      for tr in &mut sd.transitions {
        if tr.kind == EdgeKind::Main && tr.animated.is_none() {
          tr.animated = Some(true);
        }
      }
    }
    Diagram::Sequence(seq) => {
      const SERVICE_TONES: [Tone; 3] = [Tone::Blue, Tone::Green, Tone::Slate];
      let mut svc_idx = 0usize;
      for p in &mut seq.participants {
        if p.tone.is_some() {
          continue;
        }
        p.tone = Some(match p.kind {
          ParticipantKind::Actor => Tone::Amber,
          ParticipantKind::Client => Tone::Green,
          ParticipantKind::Database => Tone::Purple,
          ParticipantKind::Queue => Tone::Teal,
          ParticipantKind::External => Tone::Slate,
          ParticipantKind::Service => {
            let t = SERVICE_TONES[svc_idx % SERVICE_TONES.len()];
            svc_idx += 1;
            t
          }
        });
      }
    }
    Diagram::Mindmap(mm) => {
      const BRANCH_TONES: [Tone; 6] = [
        Tone::Blue,
        Tone::Teal,
        Tone::Purple,
        Tone::Amber,
        Tone::Green,
        Tone::Slate,
      ];
      for (i, child) in mm.root.children.iter_mut().enumerate() {
        if child.tone.is_none() {
          child.tone = Some(BRANCH_TONES[i % BRANCH_TONES.len()]);
        }
      }
    }
    Diagram::C4(c4) => {
      for el in &mut c4.elements {
        if el.tone.is_some() {
          continue;
        }
        el.tone = Some(if el.is_external() {
          Tone::Slate
        } else {
          match el.kind {
            C4ElementKind::Person => Tone::Blue,
            C4ElementKind::ExternalPerson | C4ElementKind::ExternalSystem => Tone::Slate,
            C4ElementKind::System => Tone::Blue,
            C4ElementKind::Container => Tone::Green,
            C4ElementKind::Component => Tone::Teal,
            C4ElementKind::Database => Tone::Purple,
            C4ElementKind::Queue => Tone::Amber,
          }
        });
      }
      for rel in &mut c4.relations {
        if rel.kind == EdgeKind::Main && rel.animated.is_none() {
          rel.animated = Some(true);
        }
      }
    }
    Diagram::Gantt(gantt) => {
      for (i, sec) in gantt.sections.iter_mut().enumerate() {
        if sec.tone.is_none() {
          sec.tone = Some(GROUP_TONES[i % GROUP_TONES.len()]);
        }
      }
      for task in &mut gantt.tasks {
        if task.status == GanttTaskStatus::Done && task.progress.is_none() {
          task.progress = Some(100);
        } else if task.status == GanttTaskStatus::Active && task.progress.is_none() {
          task.progress = Some(50);
        } else if task.status == GanttTaskStatus::Critical && task.tone.is_none() {
          task.tone = Some(Tone::Red);
        }
      }
      for dep in &mut gantt.dependencies {
        if dep.kind == EdgeKind::Main && dep.animated.is_none() {
          dep.animated = Some(true);
        }
      }
    }
    Diagram::Arch(arch) => {
      for edge in &mut arch.edges {
        if edge.kind == EdgeKind::Main && edge.animated.is_none() {
          edge.animated = Some(true);
        }
      }
    }
  }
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

// ============================================================================
// Shared Preprocessing & Lexing Helpers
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
    let no_comment = strip_mermaid_comment(raw);
    let indent = compute_leading_indent(no_comment);
    let cleaned = no_comment.trim().to_owned();
    if cleaned.is_empty() {
      continue;
    }
    out.push(SourceLine {
      line_no,
      indent,
      text: cleaned,
    });
  }

  (frontmatter_title, out)
}

/// Computes visual leading indentation (spaces = 1, tabs = 4) for indentation-sensitive diagrams.
fn compute_leading_indent(line: &str) -> usize {
  let mut indent = 0usize;
  for b in line.bytes() {
    match b {
      b' ' => indent += 1,
      b'\t' => indent += 4,
      _ => break,
    }
  }
  indent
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

/// Splits a statement line on top-level `;` delimiters (ignoring semicolons inside quotes/brackets).
pub(super) fn split_statements(line: &str) -> Vec<&str> {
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

pub(super) fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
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

pub(super) fn unquote_label(raw: &str) -> String {
  let trimmed = raw.trim();
  if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
    trimmed[1..trimmed.len() - 1]
      .replace("\\\"", "\"")
      .replace("\\n", "\n")
      .trim()
      .to_owned()
  } else if trimmed.len() >= 2
    && ((trimmed.starts_with('\'') && trimmed.ends_with('\''))
      || (trimmed.starts_with('`') && trimmed.ends_with('`')))
  {
    trimmed[1..trimmed.len() - 1].trim().to_owned()
  } else {
    trimmed.to_owned()
  }
}

/// Converts HTML `<br>`, `<br/>`, `<br />` tags and escaped `\n` into newline-separated lines.
pub(super) fn normalize_multiline_text(raw: &str) -> Vec<String> {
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

pub(super) fn split_label_and_subtitle(raw: &str) -> (String, Option<String>) {
  let lines = normalize_multiline_text(raw);
  match lines.as_slice() {
    [] => (String::new(), None),
    [single] => (single.clone(), None),
    [first, rest @ ..] => (first.clone(), Some(rest.join(" · "))),
  }
}

pub(crate) fn slugify(raw: &str, fallback: &str) -> String {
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

pub(crate) fn sanitize_id(raw: &str, fallback_prefix: &str, seq: &mut usize) -> String {
  let mut out = String::new();
  for ch in raw.chars() {
    if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
      out.push(ch);
    } else if (ch.is_whitespace() || ch == '.' || ch == ':')
      && !out.ends_with('_')
      && !out.is_empty()
    {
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

pub(super) fn parse_direction_token(raw: &str) -> Option<FlowDirection> {
  match raw
    .trim()
    .trim_end_matches(';')
    .to_ascii_uppercase()
    .as_str()
  {
    "TB" | "TD" => Some(FlowDirection::Tb),
    "LR" => Some(FlowDirection::Lr),
    "RL" => Some(FlowDirection::Rl),
    "BT" => Some(FlowDirection::Bt),
    _ => None,
  }
}

/// Splits a directive remainder `<targets> <css-props>` right before the first CSS declaration token.
fn split_targets_and_css_props(rest: &str) -> Option<(&str, &str)> {
  let trimmed = rest.trim();
  if trimmed.is_empty() {
    return None;
  }
  let mut in_paren = 0i32;
  let mut token_start: Option<usize> = None;
  for (idx, ch) in trimmed.char_indices() {
    match ch {
      '(' => {
        if token_start.is_none() {
          token_start = Some(idx);
        }
        in_paren += 1;
      }
      ')' => {
        in_paren = (in_paren - 1).max(0);
      }
      c if c.is_whitespace() && in_paren == 0 => {
        token_start = None;
      }
      ':' if in_paren == 0 => {
        let prop_start = token_start.unwrap_or(idx);
        let head = trimmed[..prop_start].trim();
        let props = trimmed[prop_start..].trim();
        if !head.is_empty() && !props.is_empty() {
          return Some((head, props));
        }
        return None;
      }
      _ => {
        if token_start.is_none() {
          token_start = Some(idx);
        }
      }
    }
  }
  None
}

/// Parses Mermaid `classDef <name[,name...]> <css-props>` into `(class_name, Tone)` pairs.
pub(super) fn parse_classdef_tones(rest: &str) -> Vec<(String, Tone)> {
  let Some((names_part, props)) = split_targets_and_css_props(rest) else {
    return Vec::new();
  };
  let Some(tone) = infer_tone_from_css_props(props) else {
    return Vec::new();
  };
  names_part
    .split(',')
    .map(str::trim)
    .filter(|name| !name.is_empty())
    .map(|name| (name.to_owned(), tone))
    .collect()
}

/// Parses Mermaid `style <target[,target...]> <css-props>` into `(targets, Tone)`.
pub(super) fn parse_style_tones(rest: &str) -> Option<(Vec<String>, Tone)> {
  let (targets_part, props) = split_targets_and_css_props(rest)?;
  let tone = infer_tone_from_css_props(props)?;
  let targets: Vec<String> = targets_part
    .split(',')
    .map(str::trim)
    .filter(|t| !t.is_empty())
    .map(ToOwned::to_owned)
    .collect();
  if targets.is_empty() {
    None
  } else {
    Some((targets, tone))
  }
}

/// Maps a semantic CSS class name (e.g. `blue`, `urgent`, `success`) to a built-in [`Tone`].
pub(super) fn infer_tone_from_class_name(raw: &str) -> Option<Tone> {
  match raw.trim().to_ascii_lowercase().as_str() {
    "blue" | "info" | "primary" | "sky" | "navy" | "indigo" => Some(Tone::Blue),
    "green" | "success" | "ok" | "done" | "valid" | "emerald" | "lime" => Some(Tone::Green),
    "purple" | "violet" | "magenta" | "pink" | "accent" => Some(Tone::Purple),
    "amber" | "warn" | "warning" | "orange" | "yellow" | "gold" => Some(Tone::Amber),
    "red" | "danger" | "error" | "err" | "urgent" | "critical" | "alert" | "crimson" | "rose" => {
      Some(Tone::Red)
    }
    "teal" | "cyan" | "aqua" | "turquoise" => Some(Tone::Teal),
    "slate" | "muted" | "secondary" | "dark" | "gray" | "grey" => Some(Tone::Slate),
    "neutral" | "light" | "plain" | "white" => Some(Tone::Neutral),
    _ => None,
  }
}

/// Splits CSS declarations on top-level `,` or `;` while keeping `rgb(...)`/`hsl(...)` intact.
pub(super) fn split_css_declarations(props: &str) -> Vec<&str> {
  let mut parts = Vec::new();
  let mut start = 0usize;
  let mut paren = 0i32;
  for (idx, b) in props.bytes().enumerate() {
    match b {
      b'(' => paren += 1,
      b')' => paren = (paren - 1).max(0),
      b',' | b';' if paren == 0 => {
        let seg = props[start..idx].trim();
        if !seg.is_empty() {
          parts.push(seg);
        }
        start = idx + 1;
      }
      _ => {}
    }
  }
  let tail = props[start..].trim();
  if !tail.is_empty() {
    parts.push(tail);
  }
  parts
}

/// Infers the closest semantic [`Tone`] from a Mermaid CSS declaration list (`fill`, `stroke`, `color`).
///
/// Chromatic colors take precedence over near-achromatic fills (for example,
/// `fill:#ffffff,stroke:#ef4444` resolves to [`Tone::Red`], while
/// `fill:#fee2e2,stroke:#333333` also resolves to [`Tone::Red`]). Returns `None`
/// when no parseable color properties exist (e.g. `stroke-width:3px`).
pub(super) fn infer_tone_from_css_props(props: &str) -> Option<Tone> {
  let mut fill_rgb: Option<(u8, u8, u8)> = None;
  let mut stroke_rgb: Option<(u8, u8, u8)> = None;
  let mut text_rgb: Option<(u8, u8, u8)> = None;

  for decl in split_css_declarations(props) {
    let Some((raw_key, raw_val)) = decl.split_once(':') else {
      continue;
    };
    let key = raw_key.trim().to_ascii_lowercase();
    let val = raw_val
      .trim()
      .strip_suffix("!important")
      .map_or(raw_val.trim(), str::trim);
    let Some(rgb) = parse_css_color_rgb(val) else {
      continue;
    };
    match key.as_str() {
      "fill" | "background" | "background-color" => fill_rgb = Some(rgb),
      "stroke" | "border-color" => stroke_rgb = Some(rgb),
      "color" => text_rgb = Some(rgb),
      _ => {}
    }
  }

  // Prefer the first clearly chromatic color across fill -> stroke -> text color.
  for rgb in [fill_rgb, stroke_rgb, text_rgb].into_iter().flatten() {
    if let (tone, true) = classify_rgb_to_tone(rgb) {
      return Some(tone);
    }
  }

  // Otherwise fall back to achromatic fill/stroke (preferring Slate when stroke provides contrast
  // on a white/near-white fill, e.g. `fill:#f8fafc,stroke:#475569`).
  let mut fallback: Option<Tone> = None;
  for rgb in [fill_rgb, stroke_rgb].into_iter().flatten() {
    let (tone, _) = classify_rgb_to_tone(rgb);
    if tone == Tone::Slate {
      return Some(Tone::Slate);
    }
    fallback.get_or_insert(tone);
  }

  fallback
}

/// Parses a CSS color value (`#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`, `rgb(...)`, `hsl(...)`,
/// or common CSS named colors) into an `(r, g, b)` tuple. Returns `None` for transparent/`none`.
pub(super) fn parse_css_color_rgb(raw: &str) -> Option<(u8, u8, u8)> {
  let trimmed = raw.trim().trim_matches(|c| c == '"' || c == '\'');
  if trimmed.is_empty()
    || trimmed.eq_ignore_ascii_case("none")
    || trimmed.eq_ignore_ascii_case("transparent")
  {
    return None;
  }

  if let Some(hex) = trimmed.strip_prefix('#') {
    return parse_hex_rgb(hex);
  }

  let lower = trimmed.to_ascii_lowercase();
  if let Some(inner) = lower
    .strip_prefix("rgb(")
    .or_else(|| lower.strip_prefix("rgba("))
    .and_then(|s| s.strip_suffix(')'))
  {
    return parse_rgb_fn(inner);
  }
  if let Some(inner) = lower
    .strip_prefix("hsl(")
    .or_else(|| lower.strip_prefix("hsla("))
    .and_then(|s| s.strip_suffix(')'))
  {
    return parse_hsl_fn(inner);
  }

  parse_named_css_color(&lower)
}

/// Converts a CSS color string into canonical `#RRGGBB` hex (for edge `linkStyle` stroke colors).
pub(super) fn parse_css_color_hex(raw: &str) -> Option<String> {
  let (r, g, b) = parse_css_color_rgb(raw)?;
  Some(format!("#{r:02X}{g:02X}{b:02X}"))
}

fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
  if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
    return None;
  }
  let expand_nibble = |ch: u8| -> Option<u8> {
    let v = (ch as char).to_digit(16)? as u8;
    Some(v * 17)
  };
  let bytes = hex.as_bytes();
  match bytes.len() {
    3 => Some((
      expand_nibble(bytes[0])?,
      expand_nibble(bytes[1])?,
      expand_nibble(bytes[2])?,
    )),
    4 => {
      if expand_nibble(bytes[3])? == 0 {
        return None;
      }
      Some((
        expand_nibble(bytes[0])?,
        expand_nibble(bytes[1])?,
        expand_nibble(bytes[2])?,
      ))
    }
    6 => Some((
      u8::from_str_radix(&hex[0..2], 16).ok()?,
      u8::from_str_radix(&hex[2..4], 16).ok()?,
      u8::from_str_radix(&hex[4..6], 16).ok()?,
    )),
    8 => {
      let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
      if a == 0 {
        return None;
      }
      Some((
        u8::from_str_radix(&hex[0..2], 16).ok()?,
        u8::from_str_radix(&hex[2..4], 16).ok()?,
        u8::from_str_radix(&hex[4..6], 16).ok()?,
      ))
    }
    _ => None,
  }
}

fn parse_rgb_fn(inner: &str) -> Option<(u8, u8, u8)> {
  let (channels_part, alpha_part) = match inner.split_once('/') {
    Some((lhs, rhs)) => (lhs, Some(rhs.trim())),
    None => (inner, None),
  };
  let tokens: Vec<&str> = channels_part
    .split(|c: char| c == ',' || c.is_whitespace())
    .filter(|t| !t.is_empty())
    .collect();
  if tokens.len() < 3 {
    return None;
  }
  if let Some(a_tok) = alpha_part.or_else(|| tokens.get(3).copied())
    && parse_css_alpha(a_tok) == Some(0.0)
  {
    return None;
  }
  let parse_chan = |tok: &str| -> Option<u8> {
    if let Some(pct) = tok.strip_suffix('%') {
      let p = pct.trim().parse::<f64>().ok()?;
      Some((p.clamp(0.0, 100.0) * 2.55).round() as u8)
    } else {
      let v = tok.parse::<f64>().ok()?;
      Some(v.clamp(0.0, 255.0).round() as u8)
    }
  };
  Some((
    parse_chan(tokens[0])?,
    parse_chan(tokens[1])?,
    parse_chan(tokens[2])?,
  ))
}

fn parse_hsl_fn(inner: &str) -> Option<(u8, u8, u8)> {
  let (channels_part, alpha_part) = match inner.split_once('/') {
    Some((lhs, rhs)) => (lhs, Some(rhs.trim())),
    None => (inner, None),
  };
  let tokens: Vec<&str> = channels_part
    .split(|c: char| c == ',' || c.is_whitespace())
    .filter(|t| !t.is_empty())
    .collect();
  if tokens.len() < 3 {
    return None;
  }
  if let Some(a_tok) = alpha_part.or_else(|| tokens.get(3).copied())
    && parse_css_alpha(a_tok) == Some(0.0)
  {
    return None;
  }
  let h_str = tokens[0].trim_end_matches("deg");
  let h = h_str.parse::<f64>().ok()?.rem_euclid(360.0);
  let s = tokens[1]
    .strip_suffix('%')?
    .parse::<f64>()
    .ok()?
    .clamp(0.0, 100.0)
    / 100.0;
  let l = tokens[2]
    .strip_suffix('%')?
    .parse::<f64>()
    .ok()?
    .clamp(0.0, 100.0)
    / 100.0;
  Some(hsl_to_rgb(h, s, l))
}

fn parse_css_alpha(tok: &str) -> Option<f64> {
  if let Some(pct) = tok.strip_suffix('%') {
    Some(pct.trim().parse::<f64>().ok()?.clamp(0.0, 100.0) / 100.0)
  } else {
    Some(tok.trim().parse::<f64>().ok()?.clamp(0.0, 1.0))
  }
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
  let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
  let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
  let m = l - c * 0.5;
  let (r1, g1, b1) = match h {
    h if h < 60.0 => (c, x, 0.0),
    h if h < 120.0 => (x, c, 0.0),
    h if h < 180.0 => (0.0, c, x),
    h if h < 240.0 => (0.0, x, c),
    h if h < 300.0 => (x, 0.0, c),
    _ => (c, 0.0, x),
  };
  (
    ((r1 + m).clamp(0.0, 1.0) * 255.0).round() as u8,
    ((g1 + m).clamp(0.0, 1.0) * 255.0).round() as u8,
    ((b1 + m).clamp(0.0, 1.0) * 255.0).round() as u8,
  )
}

fn parse_named_css_color(name: &str) -> Option<(u8, u8, u8)> {
  match name {
    "red" => Some((220, 38, 38)),
    "crimson" => Some((220, 20, 60)),
    "darkred" => Some((139, 0, 0)),
    "firebrick" => Some((178, 34, 34)),
    "indianred" => Some((205, 92, 92)),
    "lightcoral" => Some((240, 128, 128)),
    "salmon" => Some((250, 128, 114)),
    "tomato" => Some((255, 99, 71)),
    "coral" => Some((255, 127, 80)),
    "rose" => Some((244, 63, 94)),
    "orange" => Some((249, 115, 22)),
    "darkorange" => Some((255, 140, 0)),
    "amber" => Some((245, 158, 11)),
    "gold" => Some((255, 215, 0)),
    "yellow" => Some((234, 179, 8)),
    "lightyellow" => Some((254, 249, 195)),
    "khaki" => Some((240, 230, 140)),
    "wheat" => Some((245, 222, 179)),
    "peachpuff" => Some((255, 218, 185)),
    "green" => Some((22, 163, 74)),
    "darkgreen" => Some((0, 100, 0)),
    "forestgreen" => Some((34, 139, 34)),
    "seagreen" => Some((46, 139, 87)),
    "limegreen" => Some((50, 205, 50)),
    "lime" => Some((132, 204, 22)),
    "lightgreen" => Some((144, 238, 144)),
    "palegreen" => Some((152, 251, 152)),
    "emerald" => Some((16, 185, 129)),
    "olive" => Some((128, 128, 0)),
    "teal" => Some((13, 148, 136)),
    "cyan" | "aqua" => Some((6, 182, 212)),
    "darkcyan" => Some((0, 139, 139)),
    "lightcyan" => Some((204, 251, 241)),
    "turquoise" => Some((64, 224, 208)),
    "aquamarine" => Some((127, 255, 212)),
    "blue" => Some((37, 99, 235)),
    "royalblue" => Some((65, 105, 225)),
    "dodgerblue" => Some((30, 144, 255)),
    "steelblue" => Some((70, 130, 180)),
    "skyblue" => Some((135, 206, 235)),
    "lightblue" => Some((173, 216, 230)),
    "aliceblue" => Some((219, 234, 254)),
    "darkblue" => Some((0, 0, 139)),
    "navy" => Some((0, 0, 128)),
    "indigo" => Some((99, 102, 241)),
    "purple" => Some((147, 51, 234)),
    "rebeccapurple" => Some((102, 51, 153)),
    "violet" => Some((139, 92, 246)),
    "blueviolet" => Some((138, 43, 226)),
    "mediumpurple" => Some((147, 112, 219)),
    "lavender" => Some((237, 233, 254)),
    "plum" => Some((221, 160, 221)),
    "orchid" => Some((218, 112, 214)),
    "magenta" | "fuchsia" => Some((217, 70, 239)),
    "pink" | "hotpink" | "deeppink" => Some((236, 72, 153)),
    "slate" | "slategray" | "slategrey" | "lightslategray" | "darkslategray" => {
      Some((100, 116, 139))
    }
    "gray" | "grey" | "darkgray" | "darkgrey" | "dimgray" | "dimgrey" => Some((107, 114, 128)),
    "silver" | "lightgray" | "lightgrey" => Some((203, 213, 225)),
    "black" => Some((15, 23, 42)),
    "white" | "ivory" | "snow" | "whitesmoke" | "beige" => Some((248, 250, 252)),
    _ => None,
  }
}

/// Classifies an `(r, g, b)` color into `(Tone, is_chromatic)` using HSL hue & chroma.
fn classify_rgb_to_tone((r_u8, g_u8, b_u8): (u8, u8, u8)) -> (Tone, bool) {
  let r = f64::from(r_u8) / 255.0;
  let g = f64::from(g_u8) / 255.0;
  let b = f64::from(b_u8) / 255.0;

  let max = r.max(g).max(b);
  let min = r.min(g).min(b);
  let chroma = max - min;
  let l = (max + min) * 0.5;
  let s = if chroma <= 1e-6 {
    0.0
  } else {
    chroma / (1.0 - (2.0 * l - 1.0).abs())
  };

  let is_chromatic = chroma >= 0.042 && if l > 0.85 { s >= 0.55 } else { s >= 0.28 };
  if !is_chromatic {
    let tone = if l > 0.80 { Tone::Neutral } else { Tone::Slate };
    return (tone, false);
  }

  let h = if (max - r).abs() <= f64::EPSILON {
    60.0 * (((g - b) / chroma).rem_euclid(6.0))
  } else if (max - g).abs() <= f64::EPSILON {
    60.0 * (((b - r) / chroma) + 2.0)
  } else {
    60.0 * (((r - g) / chroma) + 4.0)
  };

  let tone = if !(18.0..335.0).contains(&h) {
    Tone::Red
  } else if h < 68.0 {
    Tone::Amber
  } else if h < 164.0 {
    Tone::Green
  } else if h < 198.0 {
    Tone::Teal
  } else if h < 245.0 {
    Tone::Blue
  } else {
    Tone::Purple
  };
  (tone, true)
}

pub(super) fn skip_ws(s: &str, mut pos: usize) -> usize {
  let bytes = s.as_bytes();
  while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
    pos += 1;
  }
  pos
}

/// Finds `close` outside double-quoted strings.
pub(super) fn find_closing_delim(s: &str, close: &str) -> Option<usize> {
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

/// Splits a line at the first standalone `:` outside quotes (ignoring `::` and `:::`).
pub(super) fn split_single_colon(s: &str) -> Option<(&str, &str)> {
  let bytes = s.as_bytes();
  let mut in_quotes = false;
  for (i, &b) in bytes.iter().enumerate() {
    if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
      in_quotes = !in_quotes;
      continue;
    }
    if !in_quotes && b == b':' {
      let prev_colon = i > 0 && bytes[i - 1] == b':';
      let next_colon = i + 1 < bytes.len() && bytes[i + 1] == b':';
      if !prev_colon && !next_colon {
        return Some((&s[..i], &s[i + 1..]));
      }
    }
  }
  None
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::ir::{
    Cardinality, ClassRelationKind, ClassStereotype, Diagram, EdgeKind, EdgeLineStyle, EdgeMarker,
    ErKeyKind, FlowShape, MessageKind, NotePosition, ParticipantKind, SeqEvent, SeqGroupKind,
    StateKind, Visibility,
  };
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
  click start "https://specdraw.dev"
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
    assert_eq!(find_node("start").tone, Some(Tone::Green));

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
    assert!(flow.groups.iter().any(|g| g.id == "sg_A"));
    assert!(!flow.groups.iter().any(|g| g.title == "Empty Group"));
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "EMPTY_SUBGRAPH_DROPPED")
    );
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
    assert_eq!(seq.participants.len(), 5);
    assert_eq!(seq.participants[0].kind, ParticipantKind::Actor);
    assert_eq!(seq.participants[1].subtitle.as_deref(), Some("SPA Client"));
    assert_eq!(seq.participants[3].kind, ParticipantKind::Database);
    assert_eq!(seq.participants[4].id, "Audit");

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
      import_mermaid("pie\n  \"Rust\" : 80", &MermaidImportOptions::default()),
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
    assert!(matches!(
      import_mermaid(
        "classDiagram\n  %% empty class diagram",
        &MermaidImportOptions::default()
      ),
      Err(ImportError::ParseError { .. })
    ));
    assert!(matches!(
      import_mermaid(
        "erDiagram\n  %% empty er diagram",
        &MermaidImportOptions::default()
      ),
      Err(ImportError::ParseError { .. })
    ));
    assert!(matches!(
      import_mermaid(
        "stateDiagram-v2\n  %% empty state diagram",
        &MermaidImportOptions::default()
      ),
      Err(ImportError::ParseError { .. })
    ));
    assert!(matches!(
      import_mermaid(
        "mindmap\n  %% empty mindmap",
        &MermaidImportOptions::default()
      ),
      Err(ImportError::ParseError { .. })
    ));
  }

  #[test]
  fn imports_rich_mermaid_class_diagram_with_namespaces_generics_stereotypes_and_all_relations() {
    let mmd = r#"
classDiagram
  direction LR
  title: Payment Domain Class Model
  namespace domain.core {
    class Repository~T~ {
      <<interface>>
      +findById(id: UUID) T
      +save(entity: T)$ bool
    }
    class Order["Order Aggregate"]:::accent {
      -List~OrderItem~ items
      #int version
      ~String internalTag
      +addItem(OrderItem item)* void
    }
  }
  namespace empty.pkg {
  }
  <<abstract>> BaseEntity
  OrderItem : +String sku
  OrderItem : +int qty
  BaseEntity <|-- Order : extends
  Repository <|.. OrderRepo : implements
  Order "1" *-- "1..*" OrderItem : owns
  OrderItem "1..*" --o "1" Catalog : belongs to
  OrderRepo ..> Order : persists
  Catalog <-- Order : looks up
  classDef accent fill:#dbeafe,stroke:#2563eb
  note for Order "Aggregate root"
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import class ok");
    assert_eq!(res.source_kind, MermaidKind::Class);
    assert_eq!(res.document.meta.title, "Payment Domain Class Model");
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "EMPTY_PACKAGE_DROPPED")
    );
    assert!(res.warnings.iter().any(|w| w.code == "NOTE_SKIPPED"));

    let Diagram::Class(cls) = &res.document.diagram else {
      panic!("expected class diagram");
    };
    assert_eq!(cls.direction, FlowDirection::Lr);
    assert_eq!(cls.packages.len(), 1);
    assert_eq!(cls.packages[0].title, "domain.core");

    let find_cls = |id: &str| {
      cls
        .classes
        .iter()
        .find(|c| c.id == id)
        .unwrap_or_else(|| panic!("missing class {id}"))
    };
    let repo = find_cls("Repository");
    assert_eq!(repo.name, "Repository<T>");
    assert_eq!(repo.stereotype, ClassStereotype::Interface);
    assert_eq!(repo.methods.len(), 2);
    assert!(repo.methods[1].is_static);

    let order = find_cls("Order");
    assert_eq!(order.name, "Order Aggregate");
    assert_eq!(order.tone, Some(Tone::Blue));
    assert_eq!(order.attributes[0].visibility, Visibility::Private);
    assert_eq!(order.attributes[0].name, "List<OrderItem> items");
    assert_eq!(order.attributes[1].visibility, Visibility::Protected);
    assert_eq!(order.attributes[2].visibility, Visibility::Package);
    assert_eq!(order.methods[0].name, "addItem(OrderItem item) void");

    assert_eq!(find_cls("BaseEntity").stereotype, ClassStereotype::Abstract);
    assert_eq!(find_cls("OrderItem").attributes.len(), 2);

    // Verify UML relation endpoint orientation matches `layout/class.rs` marker sides!
    // `BaseEntity <|-- Order`: triangle on BaseEntity -> from: Order, to: BaseEntity
    assert!(cls.relations.iter().any(|r| {
      r.from == "Order"
        && r.to == "BaseEntity"
        && r.kind == ClassRelationKind::Inheritance
        && r.label.as_deref() == Some("extends")
    }));
    // `Repository <|.. OrderRepo`: hollow triangle on Repository -> from: OrderRepo, to: Repository
    assert!(cls.relations.iter().any(|r| {
      r.from == "OrderRepo" && r.to == "Repository" && r.kind == ClassRelationKind::Realization
    }));
    // `Order "1" *-- "1..*" OrderItem`: filled diamond on Order -> from: Order, to: OrderItem
    assert!(cls.relations.iter().any(|r| {
      r.from == "Order"
        && r.to == "OrderItem"
        && r.kind == ClassRelationKind::Composition
        && r.from_cardinality.as_deref() == Some("1")
        && r.to_cardinality.as_deref() == Some("1..*")
    }));
    // `OrderItem "1..*" --o "1" Catalog`: hollow diamond on Catalog -> swapped from: Catalog, to: OrderItem
    assert!(cls.relations.iter().any(|r| {
      r.from == "Catalog"
        && r.to == "OrderItem"
        && r.kind == ClassRelationKind::Aggregation
        && r.from_cardinality.as_deref() == Some("1")
        && r.to_cardinality.as_deref() == Some("1..*")
    }));
    // `Catalog <-- Order`: swapped from: Order, to: Catalog
    assert!(cls.relations.iter().any(|r| {
      r.from == "Order" && r.to == "Catalog" && r.kind == ClassRelationKind::Association
    }));

    assert!(res.document.validate().ok);
    let yaml = res.document.to_yaml().expect("to yaml");
    assert_eq!(Document::from_yaml(&yaml).expect("reparse"), res.document);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered = engine.render(&res.document).expect("render imported class");
      assert!(
        rendered.report.ok,
        "imported class diagram failed lint: {:?}",
        rendered.report.diagnostics
      );
      assert!(rendered.svg.contains("uml-hollow-triangle"));
      assert!(rendered.svg.contains("uml-filled-diamond"));
    }
  }

  #[test]
  fn imports_rich_mermaid_er_diagram_with_crows_foot_english_aliases_keys_and_nullable() {
    let mmd = r#"
erDiagram
  direction LR
  CUSTOMER["Customer Account"] {
    uuid id PK "primary identifier"
    varchar(64) email UK
    decimal(10, 2) balance
    timestamp deleted_at? "soft delete"
  }
  "ORDER-ITEM" {
    uuid order_id PK,FK
    uuid sku_id PK,FK
    int qty
    varchar(32) memo "nullable note"
  }
  CUSTOMER ||--o{ ORDER : places
  ORDER }|..|{ "ORDER-ITEM" : "contains lines"
  CUSTOMER only one optionally to one or more AUDIT_LOG : emits
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import er ok");
    assert_eq!(res.source_kind, MermaidKind::Er);

    let Diagram::Er(er) = &res.document.diagram else {
      panic!("expected er diagram");
    };
    assert_eq!(er.direction, FlowDirection::Lr);
    assert_eq!(er.entities.len(), 4);

    let cust = er
      .entities
      .iter()
      .find(|e| e.id == "CUSTOMER")
      .expect("customer");
    assert_eq!(cust.subtitle.as_deref(), Some("Customer Account"));
    assert_eq!(cust.columns.len(), 4);
    assert_eq!(cust.columns[0].key, Some(ErKeyKind::Pk));
    assert_eq!(cust.columns[1].key, Some(ErKeyKind::Uk));
    assert_eq!(cust.columns[2].data_type, "decimal(10, 2)");
    assert!(cust.columns[3].nullable);
    assert_eq!(cust.columns[3].name, "deleted_at");

    let item = er
      .entities
      .iter()
      .find(|e| e.id == "ORDER-ITEM")
      .expect("order item");
    assert_eq!(item.columns[0].key, Some(ErKeyKind::Pk));
    assert!(
      item.columns[0]
        .note
        .as_deref()
        .is_some_and(|n| n.contains("FK"))
    );
    assert!(item.columns[3].nullable);

    assert_eq!(er.relations.len(), 3);
    assert_eq!(er.relations[0].from_card, Cardinality::One);
    assert_eq!(er.relations[0].to_card, Cardinality::ZeroOrMore);
    assert!(er.relations[0].identifying);

    assert_eq!(er.relations[1].from_card, Cardinality::OneOrMore);
    assert_eq!(er.relations[1].to_card, Cardinality::OneOrMore);
    assert!(!er.relations[1].identifying);

    assert_eq!(er.relations[2].from_card, Cardinality::One);
    assert_eq!(er.relations[2].to_card, Cardinality::OneOrMore);
    assert!(!er.relations[2].identifying);

    assert!(res.document.validate().ok);
    let yaml = res.document.to_yaml().expect("to yaml");
    assert_eq!(Document::from_yaml(&yaml).expect("reparse"), res.document);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered = engine.render(&res.document).expect("render imported er");
      assert!(
        rendered.report.ok,
        "imported er diagram failed lint: {:?}",
        rendered.report.diagnostics
      );
      assert!(rendered.svg.contains("er-one"));
      assert!(rendered.svg.contains("er-zero-more"));
    }
  }

  #[test]
  fn imports_rich_mermaid_state_diagram_with_composites_concurrency_pseudostates_and_guards() {
    let mmd = r#"
stateDiagram-v2
  direction TB
  [*] --> Draft
  state "Draft Order" as Draft
  Draft : entry / reserveStock()
  Draft : exit / auditDraft()

  state Active {
    [*] --> Processing
    Processing --> Processing : retry [attempts < 3] / backoff()
    state RiskGate <<choice>>
    Processing --> RiskGate : evaluated
    RiskGate --> Approved : [score >= 80] / emitApproved()
    --
    [*] --> Watching
    Watching --> Alerted : anomaly
  }

  state SyncBar <<fork>>
  Draft --> Active : submit
  Active --> SyncBar : complete
  SyncBar --> [*]

  note right of Draft
    Multi-line note
    should be skipped cleanly
  end note
  note left of Approved : Inline note skipped
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import state ok");
    assert_eq!(res.source_kind, MermaidKind::State);
    assert_eq!(
      warning_code_histogram(&res.warnings).get("NOTE_SKIPPED"),
      Some(&2)
    );
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "COMPOSITE_STATE_EDGE_REMAPPED")
    );

    let Diagram::State(st) = &res.document.diagram else {
      panic!("expected state diagram");
    };
    // Base composite region `reg_Active` + 2 concurrent child regions (`_r1`, `_r2`).
    assert_eq!(st.regions.len(), 3);
    assert!(st.regions.iter().any(|r| r.id == "reg_Active"));
    assert!(
      st.regions
        .iter()
        .any(|r| r.parent.as_deref() == Some("reg_Active"))
    );

    let draft = st.states.iter().find(|s| s.id == "Draft").expect("draft");
    assert_eq!(draft.label, "Draft Order");
    assert_eq!(draft.entry_action.as_deref(), Some("reserveStock()"));
    assert_eq!(draft.exit_action.as_deref(), Some("auditDraft()"));

    assert_eq!(
      st.states
        .iter()
        .find(|s| s.id == "RiskGate")
        .expect("choice")
        .kind,
      StateKind::Choice
    );
    assert_eq!(
      st.states
        .iter()
        .find(|s| s.id == "SyncBar")
        .expect("fork")
        .kind,
      StateKind::ForkJoin
    );

    // Self-loop retry parses structured event + guard + action and renders dashed.
    let retry_tr = st
      .transitions
      .iter()
      .find(|t| t.from == "Processing" && t.to == "Processing")
      .expect("self loop");
    assert_eq!(retry_tr.event.as_deref(), Some("retry"));
    assert_eq!(retry_tr.guard.as_deref(), Some("attempts < 3"));
    assert_eq!(retry_tr.action.as_deref(), Some("backoff()"));
    assert_eq!(retry_tr.kind, EdgeKind::Dashed);

    // Composite edge remapping: `Draft --> Active` remaps into `Processing`.
    assert!(
      st.transitions
        .iter()
        .any(|t| t.from == "Draft" && t.to == "Processing" && t.event.as_deref() == Some("submit"))
    );

    let ir_rep = res.document.validate();
    assert!(ir_rep.ok, "IR validation failed: {:?}", ir_rep.diagnostics);
    let yaml = res.document.to_yaml().expect("to yaml");
    assert_eq!(Document::from_yaml(&yaml).expect("reparse"), res.document);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered = engine.render(&res.document).expect("render imported state");
      assert!(
        rendered.report.ok,
        "imported state diagram failed lint: {:?}",
        rendered.report.diagnostics
      );
      assert!(rendered.svg.contains("state-regions"));
    }
  }

  #[test]
  fn imports_golden_mermaid_corpus_files_with_zero_lint_errors() {
    let samples = [
      (
        include_str!("../../../../../fixtures/mermaid/order-flow.mmd"),
        MermaidKind::Flowchart,
      ),
      (
        include_str!("../../../../../fixtures/mermaid/oauth-sequence.mmd"),
        MermaidKind::Sequence,
      ),
      (
        include_str!("../../../../../fixtures/mermaid/payment-class.mmd"),
        MermaidKind::Class,
      ),
      (
        include_str!("../../../../../fixtures/mermaid/saas-billing-er.mmd"),
        MermaidKind::Er,
      ),
      (
        include_str!("../../../../../fixtures/mermaid/order-state.mmd"),
        MermaidKind::State,
      ),
      (
        include_str!("../../../../../fixtures/mermaid/specdraw-mindmap.mmd"),
        MermaidKind::Mindmap,
      ),
      (
        include_str!("../../../../../fixtures/mermaid/styled-deploy-flow.mmd"),
        MermaidKind::Flowchart,
      ),
      (
        include_str!("../../../../../fixtures/mermaid/c4-containers.mmd"),
        MermaidKind::C4,
      ),
      (
        include_str!("../../../../../fixtures/mermaid/release-gantt.mmd"),
        MermaidKind::Gantt,
      ),
    ];

    #[cfg(feature = "bundled-fonts")]
    let mut engine = Engine::bundled();

    for (src, expected_kind) in samples {
      let res = import_mermaid(src, &MermaidImportOptions::default()).expect("import corpus");
      assert_eq!(res.source_kind, expected_kind);
      let ir_rep = res.document.validate();
      assert!(ir_rep.ok, "IR validation failed: {:?}", ir_rep.diagnostics);

      // Assert non-trivial topology was actually extracted (prevent silent relation drop).
      match &res.document.diagram {
        Diagram::Flowchart(f) => {
          assert!(f.nodes.len() >= 5 && f.edges.len() >= 5);
        }
        Diagram::Sequence(s) => {
          assert!(s.participants.len() >= 3 && !s.events.is_empty());
        }
        Diagram::Class(c) => {
          assert_eq!(c.packages.len(), 2);
          assert_eq!(c.classes.len(), 6);
          assert_eq!(c.relations.len(), 5);
        }
        Diagram::Er(e) => {
          assert_eq!(e.entities.len(), 5);
          assert_eq!(e.relations.len(), 4);
        }
        Diagram::State(st) => {
          assert_eq!(st.regions.len(), 1);
          assert_eq!(st.states.len(), 8);
          assert_eq!(st.transitions.len(), 10);
        }
        Diagram::Mindmap(mm) => {
          assert_eq!(mm.root.id, "root");
          assert_eq!(mm.root.children.len(), 4);
        }
        Diagram::C4(c4) => {
          assert_eq!(c4.boundaries.len(), 1);
          assert_eq!(c4.elements.len(), 7);
          assert_eq!(c4.relations.len(), 6);
        }
        Diagram::Gantt(gantt) => {
          assert_eq!(gantt.sections.len(), 2);
          assert_eq!(gantt.tasks.len(), 6);
          assert!(gantt.effective_dependencies().len() >= 5);
        }
        other => panic!("unexpected diagram variant: {other:?}"),
      }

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

  #[test]
  fn handles_class_v2_er_inline_and_legacy_state_edge_cases() {
    // 1. classDiagram-v2, inline `{ ... }`, cssClass, bidirectional relation, and package/class name collision.
    let cls_mmd = r#"
classDiagram-v2
  namespace Order {
    class Order { +UUID id; +total() i64 }
  }
  class Payment { +pay() }
  Order <--> Payment : sync
  classDef hl fill:#dcfce7
  cssClass "Order,Payment" hl
"#;
    let cls_res = import_mermaid(cls_mmd, &MermaidImportOptions::default()).expect("class v2 ok");
    assert_eq!(cls_res.source_kind, MermaidKind::Class);
    assert!(
      !cls_res
        .warnings
        .iter()
        .any(|w| w.code == "BIDIRECTIONAL_CLASS_RELATION"),
      "bidirectional class relation should now import losslessly with zero degradation warning"
    );
    assert!(cls_res.document.validate().ok);
    let Diagram::Class(cd) = &cls_res.document.diagram else {
      panic!("expected class");
    };
    assert_eq!(cd.classes[0].tone, Some(Tone::Green));
    assert_eq!(cd.classes[0].attributes.len(), 1);
    assert_eq!(cd.classes[0].methods.len(), 1);
    assert_eq!(cd.relations[0].kind, ClassRelationKind::Association);
    assert_eq!(cd.relations[0].start_marker, Some(EdgeMarker::OpenArrow));
    assert_eq!(cd.relations[0].end_marker, None);

    // 2. erDiagram inline entity block + alias inside relationship + classDef tone.
    let er_mmd = r#"
erDiagram
  TAG { int id PK; varchar(32) label UK }
  p["Person"] ||--o{ a["Address"] : lives_at
  TAG }o--o{ p : labels
  classDef hot fill:#fee2e2
  class TAG hot
"#;
    let er_res = import_mermaid(er_mmd, &MermaidImportOptions::default()).expect("er edge ok");
    assert_eq!(er_res.source_kind, MermaidKind::Er);
    assert!(er_res.document.validate().ok);
    let Diagram::Er(ed) = &er_res.document.diagram else {
      panic!("expected er");
    };
    assert_eq!(ed.entities[0].columns.len(), 2);
    assert_eq!(ed.entities[0].tone, Some(Tone::Red));
    assert!(
      ed.entities
        .iter()
        .any(|e| e.id == "p" && e.subtitle.as_deref() == Some("Person"))
    );

    // 3. Legacy `stateDiagram` header + `->` arrow + nested scopes each with `[*]`.
    let st_mmd = r#"
stateDiagram
  [*] -> Boot
  state PhaseA {
    [*] -> A1
    A1 -> [*]
  }
  state PhaseB {
    [*] -> B1
    B1 -> [*]
  }
  Boot -> PhaseA : start
  PhaseA -> PhaseB : next
  PhaseB -> [*]
"#;
    let st_res = import_mermaid(st_mmd, &MermaidImportOptions::default()).expect("legacy state ok");
    assert_eq!(st_res.source_kind, MermaidKind::State);
    let st_rep = st_res.document.validate();
    assert!(
      st_rep.ok,
      "legacy state IR invalid: {:?}",
      st_rep.diagnostics
    );
    let Diagram::State(sd) = &st_res.document.diagram else {
      panic!("expected state");
    };
    let init_count = sd
      .states
      .iter()
      .filter(|s| s.kind == StateKind::Initial)
      .count();
    let final_count = sd
      .states
      .iter()
      .filter(|s| s.kind == StateKind::Final)
      .count();
    assert_eq!(init_count, 3);
    assert_eq!(final_count, 3);
  }

  #[test]
  fn import_flowchart_maps_linkstyle_stroke_colors_to_edges() {
    let mmd = r#"
flowchart LR
  A[Input] --> B[Validate]
  B --> C[Store]
  C --> D[Notify]
  linkStyle default stroke:#2563eb
  linkStyle 0,2 stroke:#ec4899,stroke-width:3px
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import linkStyle");
    let Diagram::Flowchart(fc) = &res.document.diagram else {
      panic!("expected flowchart");
    };
    assert_eq!(fc.edges.len(), 3);
    assert_eq!(fc.edges[0].color.as_deref(), Some("#EC4899"));
    assert_eq!(fc.edges[0].line_style, Some(EdgeLineStyle::Thick));
    assert_eq!(fc.edges[1].color.as_deref(), Some("#2563EB"));
    assert_eq!(fc.edges[1].line_style, None);
    assert_eq!(fc.edges[2].color.as_deref(), Some("#EC4899"));
    assert_eq!(fc.edges[2].line_style, Some(EdgeLineStyle::Thick));
    assert!(res.document.validate().ok);
  }

  #[test]
  fn imports_flowchart_classdef_and_style_color_mapping_with_precedence() {
    let mmd = r#"
flowchart TB
  a[White Fill Red Stroke]:::white_red --> b[RGB Amber]:::warm
  b --> c[HSL Teal]:::cool
  c --> d[Named Purple]
  d --> e[Inline Override]:::warm
  e --> f[Default Fallback]

  subgraph sg_zone["Styled Subgraph"]
    c
    d
  end

  classDef default fill:#f8fafc,stroke:#475569
  classDef white_red fill:#ffffff,stroke:#ef4444
  classDef warm,caution fill:rgb(255, 237, 213),stroke:darkorange
  classDef cool fill:hsl(174, 72%, 45%)
  classDef no_color stroke-width:4px
  class d no_color
  class sg_zone caution
  style d fill:lavender,stroke:#7c3aed
  style e fill:hsl(142, 70%, 90%),stroke:#16a34a
  style sg_zone fill:#dbeafe,stroke:#2563eb
  style f stroke-width:3px
  linkStyle 0 stroke:crimson
  linkStyle 1 stroke:rgb(37, 99, 235)
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import styled flow");
    let Diagram::Flowchart(fc) = &res.document.diagram else {
      panic!("expected flowchart");
    };
    let find_node = |id: &str| {
      fc.nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap_or_else(|| panic!("missing node {id}"))
    };

    // White fill with chromatic red stroke resolves to Red (not Neutral).
    assert_eq!(find_node("a").tone, Some(Tone::Red));
    // RGB peach/orange resolves to Amber via comma-separated classDef `warm,caution`.
    assert_eq!(find_node("b").tone, Some(Tone::Amber));
    // HSL teal resolves to Teal.
    assert_eq!(find_node("c").tone, Some(Tone::Teal));
    // Named lavender + violet stroke resolves to Purple; `no_color` classDef was safely skipped.
    assert_eq!(find_node("d").tone, Some(Tone::Purple));
    // Inline `style e` overrides `:::warm` class assignment (Green beats Amber).
    assert_eq!(find_node("e").tone, Some(Tone::Green));
    // `classDef default` applies Slate fallback to `f`, untouched by non-color `style f stroke-width:3px`.
    assert_eq!(find_node("f").tone, Some(Tone::Slate));
    // Inline `style sg_zone` overrides `class sg_zone caution` on subgraph (Blue beats Amber).
    assert_eq!(fc.groups[0].tone, Some(Tone::Blue));
    // `linkStyle` also accepts CSS named and `rgb(...)` stroke colors.
    assert_eq!(fc.edges[0].color.as_deref(), Some("#DC143C"));
    assert_eq!(fc.edges[1].color.as_deref(), Some("#2563EB"));
    assert!(res.warnings.iter().any(|w| w.code == "DIRECTIVE_SKIPPED"));
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "STYLE_DIRECTIVE_SIMPLIFIED")
    );
    assert!(res.document.validate().ok);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered = engine.render(&res.document).expect("render styled flow");
      assert!(
        rendered.report.ok,
        "styled flowchart failed lint: {:?}",
        rendered.report.diagnostics
      );
    }
  }

  #[test]
  fn imports_rich_mermaid_mindmap_shapes_markdown_icons_classes_and_tabs() {
    let mmd = "mindmap\n\
\troot((Engineering Roadmap))\n\
\t\tcore[Core Engine]:::blue\n\
\t\t\t::icon(fa fa-cogs)\n\
\t\t\tmd_node[\"`**Typographic** Layout\n\
\t\t\twith `cosmic-text` precision`\"]\n\
\t\t\tHTTP (REST)\n\
\t\t\t(A) and (B)\n\
\t\tcloud_branch)Cloud Sync(\n\
\t\t\t:::urgent\n\
\t\t\tbang_leaf))Zero Downtime((\n\
\t\t\thex_leaf{{Multi-Region}}\n\
\t\t\tdup[Same ID]\n\
\t\t\tdup[Same ID Again]\n\
\t\tstyle_target(Styled Leaf)\n\
\t\t\t:::unknown_custom_css\n\
\tclassDef custom_teal fill:#ccfbf1,stroke:#0d9488\n\
\tstyle style_target fill:#ede9fe,stroke:#7c3aed\n";

    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import mindmap ok");
    assert_eq!(res.source_kind, MermaidKind::Mindmap);
    assert_eq!(res.document.meta.title, "Engineering Roadmap");
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "MINDMAP_ICON_SKIPPED")
    );
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "MINDMAP_CLASS_IGNORED")
    );

    let Diagram::Mindmap(mm) = &res.document.diagram else {
      panic!("expected mindmap");
    };
    assert_eq!(mm.root.id, "root");
    assert_eq!(mm.root.title, "Engineering Roadmap");
    assert_eq!(mm.root.children.len(), 3);

    let core = &mm.root.children[0];
    assert_eq!(core.id, "core");
    assert_eq!(core.title, "Core Engine");
    assert_eq!(core.tone, Some(Tone::Blue));
    assert_eq!(core.children.len(), 3);
    assert_eq!(core.children[0].id, "md_node");
    assert_eq!(core.children[0].title, "Typographic Layout");
    assert_eq!(
      core.children[0].note.as_deref(),
      Some("with `cosmic-text` precision")
    );
    // Balanced-paren guard preserves plain text with parens intact.
    assert_eq!(core.children[1].title, "HTTP (REST)");
    assert_eq!(core.children[2].title, "(A) and (B)");

    let cloud = &mm.root.children[1];
    assert_eq!(cloud.id, "cloud_branch");
    assert_eq!(cloud.title, "Cloud Sync");
    assert_eq!(cloud.tone, Some(Tone::Red));
    assert_eq!(cloud.children[0].title, "Zero Downtime");
    assert_eq!(cloud.children[1].title, "Multi-Region");
    // Duplicate explicit IDs are deduplicated cleanly (`dup`, `dup_2`).
    assert_eq!(cloud.children[2].id, "dup");
    assert_eq!(cloud.children[3].id, "dup_2");

    let styled = &mm.root.children[2];
    assert_eq!(styled.id, "style_target");
    assert_eq!(styled.tone, Some(Tone::Purple));

    assert!(res.document.validate().ok);
    let yaml = res.document.to_yaml().expect("mindmap yaml");
    assert_eq!(Document::from_yaml(&yaml).expect("reparse"), res.document);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered = engine
        .render(&res.document)
        .expect("render imported mindmap");
      assert!(
        rendered.report.ok,
        "imported mindmap failed lint: {:?}",
        rendered.report.diagnostics
      );
      assert!(rendered.svg.starts_with("<svg "));
    }
  }

  #[test]
  fn mindmap_handles_single_root_and_extra_peer_root_gracefully() {
    let single = import_mermaid("mindmap\n  ((Solo Idea))", &MermaidImportOptions::default())
      .expect("single root ok");
    assert!(single.document.validate().ok);
    let Diagram::Mindmap(mm_single) = &single.document.diagram else {
      panic!("expected mindmap");
    };
    assert_eq!(mm_single.root.title, "Solo Idea");
    assert!(mm_single.root.children.is_empty());

    let extra_root = import_mermaid(
      "mindmap\n  Root\n  PeerAtRootIndent\n    Sub",
      &MermaidImportOptions::default(),
    )
    .expect("extra root recovered");
    assert!(
      extra_root
        .warnings
        .iter()
        .any(|w| w.code == "MINDMAP_EXTRA_ROOT_ATTACHED")
    );
    let Diagram::Mindmap(mm_extra) = &extra_root.document.diagram else {
      panic!("expected mindmap");
    };
    assert_eq!(mm_extra.root.children.len(), 1);
    assert_eq!(mm_extra.root.children[0].title, "PeerAtRootIndent");
    assert_eq!(mm_extra.root.children[0].children.len(), 1);
    assert!(extra_root.document.validate().ok);
  }

  #[test]
  fn imports_lossless_connectors_markers_and_linkstyle_line_styles_across_flow_class_and_seq() {
    // 1. Flowchart lossless undirected, dot, cross, inline-labeled & linkStyle dash/width.
    let flow_mmd = r#"
flowchart TB
  A[API] --- B[Cache]
  B === C[Worker]
  C -.- D[Audit]
  A --o E[Metrics]
  E o--o F[Collector]
  C --x|denied| G[DeadLetter]
  G x--x H[Quarantine]
  D -.-x I[Alert]
  A -- sync --- J[Peer]
  B -. drop .-x K[Drop]
  A --> L[DottedByLinkStyle]
  L --> M[DashedByLinkStyle]
  linkStyle 10 stroke-dasharray: 2 3
  linkStyle 11 stroke-dasharray: 6 4,stroke:#0f766e
"#;
    let flow_res = import_mermaid(flow_mmd, &MermaidImportOptions::default()).expect("flow ok");
    assert!(flow_res.document.validate().ok);
    let Diagram::Flowchart(fc) = &flow_res.document.diagram else {
      panic!("expected flowchart");
    };
    let find_e = |f: &str, t: &str| {
      fc.edges
        .iter()
        .find(|e| e.from == f && e.to == t)
        .unwrap_or_else(|| panic!("missing edge {f}->{t}"))
    };
    assert_eq!(find_e("A", "B").end_marker, Some(EdgeMarker::None));
    assert_eq!(find_e("A", "B").line_style, None);
    assert_eq!(find_e("B", "C").kind, EdgeKind::Main);
    assert_eq!(find_e("B", "C").end_marker, Some(EdgeMarker::None));
    assert_eq!(find_e("C", "D").kind, EdgeKind::Dashed);
    assert_eq!(find_e("C", "D").end_marker, Some(EdgeMarker::None));
    assert_eq!(find_e("A", "E").end_marker, Some(EdgeMarker::Dot));
    assert_eq!(find_e("E", "F").start_marker, Some(EdgeMarker::Dot));
    assert_eq!(find_e("E", "F").end_marker, Some(EdgeMarker::Dot));
    assert!(!find_e("E", "F").bidirectional);
    assert_eq!(find_e("C", "G").kind, EdgeKind::Error);
    assert_eq!(find_e("C", "G").line_style, Some(EdgeLineStyle::Solid));
    assert_eq!(find_e("C", "G").end_marker, Some(EdgeMarker::Cross));
    assert_eq!(find_e("G", "H").kind, EdgeKind::Error);
    assert_eq!(find_e("G", "H").line_style, Some(EdgeLineStyle::Solid));
    assert_eq!(find_e("G", "H").start_marker, Some(EdgeMarker::Cross));
    assert_eq!(find_e("G", "H").end_marker, Some(EdgeMarker::Cross));
    assert_eq!(find_e("D", "I").kind, EdgeKind::Error);
    assert_eq!(find_e("D", "I").line_style, None); // Error already defaults to dashed
    assert_eq!(find_e("D", "I").end_marker, Some(EdgeMarker::Cross));
    assert_eq!(find_e("A", "J").label.as_deref(), Some("sync"));
    assert_eq!(find_e("A", "J").end_marker, Some(EdgeMarker::None));
    assert_eq!(find_e("B", "K").label.as_deref(), Some("drop"));
    assert_eq!(find_e("B", "K").kind, EdgeKind::Error);
    assert_eq!(find_e("B", "K").end_marker, Some(EdgeMarker::Cross));
    assert_eq!(find_e("A", "L").line_style, Some(EdgeLineStyle::Dotted));
    assert_eq!(find_e("L", "M").line_style, Some(EdgeLineStyle::Dashed));
    assert_eq!(find_e("L", "M").color.as_deref(), Some("#0F766E"));

    // 2. Class diagram lossless bidirectional & plain dashed link (`A .. B`) with zero warnings.
    let cls_mmd = r#"
classDiagram
  A <--> B : assoc
  B <..> C : dep
  C *--* D : comp
  D o--o E : aggr
  E .. F : dashed_link
"#;
    let cls_res = import_mermaid(cls_mmd, &MermaidImportOptions::default()).expect("class ok");
    assert!(
      cls_res.warnings.is_empty(),
      "expected zero warnings, got {:?}",
      cls_res.warnings
    );
    let Diagram::Class(cd) = &cls_res.document.diagram else {
      panic!("expected class");
    };
    assert_eq!(cd.relations[0].kind, ClassRelationKind::Association);
    assert_eq!(cd.relations[0].start_marker, Some(EdgeMarker::OpenArrow));
    assert_eq!(cd.relations[1].kind, ClassRelationKind::Dependency);
    assert_eq!(cd.relations[1].start_marker, Some(EdgeMarker::OpenArrow));
    assert_eq!(cd.relations[2].kind, ClassRelationKind::Composition);
    assert_eq!(cd.relations[2].end_marker, Some(EdgeMarker::FilledDiamond));
    assert_eq!(cd.relations[3].kind, ClassRelationKind::Aggregation);
    assert_eq!(cd.relations[3].end_marker, Some(EdgeMarker::HollowDiamond));
    assert_eq!(cd.relations[4].kind, ClassRelationKind::Link);
    assert_eq!(cd.relations[4].line_style, Some(EdgeLineStyle::Dashed));
    assert_eq!(cd.relations[4].start_marker, None);
    assert_eq!(cd.relations[4].end_marker, None);

    // 3. Sequence diagram lossless `<<->>` and `<<-->>` with zero warnings.
    let seq_mmd = r#"
sequenceDiagram
  Client <<->> Server : Sync handshake
  Server <<-->> Worker : Async ack
"#;
    let seq_res = import_mermaid(seq_mmd, &MermaidImportOptions::default()).expect("seq ok");
    assert!(
      seq_res.warnings.is_empty(),
      "expected zero sequence warnings, got {:?}",
      seq_res.warnings
    );
    let Diagram::Sequence(seq) = &seq_res.document.diagram else {
      panic!("expected sequence");
    };
    let SeqEvent::Message(m0) = &seq.events[0] else {
      panic!("expected message 0");
    };
    let SeqEvent::Message(m1) = &seq.events[1] else {
      panic!("expected message 1");
    };
    assert_eq!(m0.kind, MessageKind::Sync);
    assert_eq!(m0.start_marker, Some(EdgeMarker::Arrow));
    assert_eq!(m1.kind, MessageKind::Return);
    assert_eq!(m1.start_marker, Some(EdgeMarker::Arrow));

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered_flow = engine.render(&flow_res.document).expect("render flow");
      assert!(rendered_flow.svg.contains("marker-dot"));
      assert!(rendered_flow.svg.contains("marker-cross"));
      assert!(rendered_flow.svg.contains(r#"stroke-dasharray="2 4""#));

      let rendered_cls = engine.render(&cls_res.document).expect("render class");
      assert!(
        rendered_cls.report.ok,
        "class lint: {:?}",
        rendered_cls.report.diagnostics
      );
      assert!(
        rendered_cls
          .svg
          .contains("marker-end=\"url(#uml-filled-diamond")
      );
      assert!(
        rendered_cls
          .svg
          .contains("marker-end=\"url(#uml-hollow-diamond")
      );

      let rendered_seq = engine.render(&seq_res.document).expect("render seq");
      assert!(
        rendered_seq.report.ok,
        "seq lint: {:?}",
        rendered_seq.report.diagnostics
      );
      assert!(rendered_seq.svg.contains("marker-start=\"url(#arrow-"));
    }
  }

  #[test]
  fn enhance_option_polishes_tones_and_main_paths_without_clobbering_explicit_mermaid_colors() {
    let flow_mmd = r#"
flowchart TB
  start([Start]) ==> check{Risk Check}
  check -->|Low| db[(Orders DB)]
  check -.->|High| q>Dead Letter]
  db --> done([Finish])
  style db fill:#fee2e2,stroke:#dc2626
"#;
    // Default (`enhance: false`) keeps unstyled nodes tone=None and animated=None.
    let plain = import_mermaid(flow_mmd, &MermaidImportOptions::default()).expect("plain ok");
    let Diagram::Flowchart(pfc) = &plain.document.diagram else {
      panic!("expected flowchart");
    };
    assert_eq!(
      pfc.nodes.iter().find(|n| n.id == "start").unwrap().tone,
      None
    );
    assert_eq!(
      pfc.nodes.iter().find(|n| n.id == "db").unwrap().tone,
      Some(Tone::Red)
    );
    assert_eq!(pfc.edges[0].animated, None);

    // Enhanced (`enhance: true`) assigns semantic tones by shape, animates `Main`, and preserves explicit `db` Red!
    let enhanced = import_mermaid(
      flow_mmd,
      &MermaidImportOptions {
        enhance: true,
        ..MermaidImportOptions::default()
      },
    )
    .expect("enhanced ok");
    let Diagram::Flowchart(efc) = &enhanced.document.diagram else {
      panic!("expected flowchart");
    };
    let tone_of = |id: &str| efc.nodes.iter().find(|n| n.id == id).unwrap().tone;
    assert_eq!(tone_of("start"), Some(Tone::Green));
    assert_eq!(tone_of("check"), Some(Tone::Amber));
    assert_eq!(tone_of("db"), Some(Tone::Red)); // Explicit Mermaid style preserved!
    assert_eq!(tone_of("q"), Some(Tone::Teal));
    assert_eq!(tone_of("done"), Some(Tone::Slate));
    assert_eq!(efc.edges[0].animated, Some(true)); // `==>` Main edge animated!
    assert_eq!(efc.edges[1].animated, None); // Normal edge untouched.

    // Sequence + ER + Class + Mindmap enhancement checks.
    let er_mmd = r#"
erDiagram
  USER { int id PK }
  ORDER { int id PK; int user_id FK }
  ORDER_ITEM { int order_id FK; int product_id FK }
  USER ||--o{ ORDER : places
  ORDER ||--|{ ORDER_ITEM : contains
"#;
    let er_enh = import_mermaid(
      er_mmd,
      &MermaidImportOptions {
        enhance: true,
        ..MermaidImportOptions::default()
      },
    )
    .expect("er enhanced ok");
    let Diagram::Er(ed) = &er_enh.document.diagram else {
      panic!("expected er");
    };
    assert_eq!(
      ed.entities.iter().find(|e| e.id == "USER").unwrap().tone,
      Some(Tone::Blue)
    );
    assert_eq!(
      ed.entities.iter().find(|e| e.id == "ORDER").unwrap().tone,
      Some(Tone::Teal)
    );
    assert_eq!(
      ed.entities
        .iter()
        .find(|e| e.id == "ORDER_ITEM")
        .unwrap()
        .tone,
      Some(Tone::Amber)
    );

    let seq_mmd = r#"
sequenceDiagram
  actor User
  participant API
  database DB
  User ->> API : request
  API ->> DB : query
"#;
    let seq_enh = import_mermaid(
      seq_mmd,
      &MermaidImportOptions {
        enhance: true,
        ..MermaidImportOptions::default()
      },
    )
    .expect("seq enhanced ok");
    let Diagram::Sequence(seq) = &seq_enh.document.diagram else {
      panic!("expected seq");
    };
    assert_eq!(seq.participants[0].tone, Some(Tone::Amber));
    assert_eq!(seq.participants[1].tone, Some(Tone::Blue));
    assert_eq!(seq.participants[2].tone, Some(Tone::Purple));
  }

  #[test]
  fn imports_c4_context_and_component_with_styles_birel_rel_back_and_enhance() {
    use crate::ir::{C4BoundaryKind, C4ElementKind, C4Level};

    let ctx_mmd = r##"
C4Context
  title Platform System Context
  Enterprise_Boundary(b_ent, "Acme Corp") {
    Person(dev, "Developer", "Builds and deploys services")
    System(core, "SpecDraw Engine", "Deterministic diagram compiler")
    SystemQueue(bus, "Event Mesh", "Async domain events")
  }
  Person_Ext(partner, "Partner User", "External API consumer")
  System_Ext(idp, "Identity Provider", "OIDC / SAML SSO")

  Rel(dev, core, "Submits specs", "HTTPS / JSON")
  BiRel(core, idp, "Validates tokens", "OIDC")
  Rel_Back(bus, core, "Publishes audit events", "Kafka Async")
  Rel(partner, core, "Reads diagrams", $techn="HTTPS")
  UpdateElementStyle(core, $bgColor="#10b981", $borderColor="#047857")
  UpdateRelStyle(dev, core, $lineColor="#2563eb")
  UpdateLayoutConfig($c4ShapeInRow="3")
"##;
    let res = import_mermaid(
      ctx_mmd,
      &MermaidImportOptions {
        enhance: true,
        ..MermaidImportOptions::default()
      },
    )
    .expect("import C4Context");
    assert_eq!(res.source_kind, MermaidKind::C4);
    assert!(res.warnings.is_empty(), "warnings: {:?}", res.warnings);
    assert_eq!(res.document.meta.title, "Platform System Context");
    let Diagram::C4(c4) = &res.document.diagram else {
      panic!("expected C4 diagram");
    };
    assert_eq!(c4.level, C4Level::Context);
    assert_eq!(c4.boundaries.len(), 1);
    assert_eq!(c4.boundaries[0].kind, C4BoundaryKind::Enterprise);
    assert_eq!(c4.elements.len(), 5);
    assert_eq!(
      c4.elements.iter().find(|e| e.id == "core").unwrap().tone,
      Some(Tone::Green),
      "UpdateElementStyle color must not be overwritten by enhance"
    );
    assert_eq!(
      c4.elements.iter().find(|e| e.id == "idp").unwrap().kind,
      C4ElementKind::ExternalSystem
    );
    assert_eq!(
      c4.elements.iter().find(|e| e.id == "idp").unwrap().tone,
      Some(Tone::Slate)
    );
    assert_eq!(
      c4.elements.iter().find(|e| e.id == "partner").unwrap().kind,
      C4ElementKind::ExternalPerson
    );
    assert!(
      c4.relations
        .iter()
        .any(|r| r.from == "dev" && r.to == "core" && r.color.as_deref() == Some("#2563EB"))
    );
    assert!(
      c4.relations
        .iter()
        .any(|r| r.from == "core" && r.to == "idp" && r.bidirectional)
    );
    // Rel_Back(bus, core, ...) swaps direction to core -> bus and infers dashed from Kafka Async.
    assert!(
      c4.relations
        .iter()
        .any(|r| r.from == "core" && r.to == "bus" && r.kind == EdgeKind::Dashed)
    );
    assert!(res.document.validate().ok);

    // Component level with Container_Boundary and ComponentDb / ComponentQueue.
    let comp_mmd = r#"
C4Component
  title API Container Components
  Container_Boundary(api_b, "Order API Container") {
    Component(ctrl, "Order Controller", "Axum Router", "Validates HTTP requests")
    Component(svc, "Order Service", "Rust Domain", "Orchestrates order lifecycle")
    ComponentDb(cache, "Idempotency Store", "Redis", "Deduplicates retries")
    ComponentQueue(outbox, "Outbox Relay", "Kafka Producer", "Publishes committed events")
  }
  Rel(ctrl, svc, "Delegates command", "in-process")
  Rel(svc, cache, "Checks token", "RESP")
  Rel(svc, outbox, "Enqueues event", "async")
"#;
    let comp_res = import_mermaid(comp_mmd, &MermaidImportOptions::default()).expect("C4Component");
    let Diagram::C4(comp) = &comp_res.document.diagram else {
      panic!("expected C4");
    };
    assert_eq!(comp.level, C4Level::Component);
    assert_eq!(comp.boundaries[0].kind, C4BoundaryKind::Container);
    assert_eq!(comp.elements[0].kind, C4ElementKind::Component);
    assert_eq!(comp.elements[2].kind, C4ElementKind::Database);
    assert_eq!(comp.elements[3].kind, C4ElementKind::Queue);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      for doc in [&res.document, &comp_res.document] {
        let rendered = engine.render(doc).expect("render imported c4");
        assert!(
          rendered.report.ok,
          "imported C4 lint errors: {:?}",
          rendered.report.diagnostics
        );
      }
    }

    // Empty C4 returns ParseError.
    assert!(matches!(
      import_mermaid("C4Context\n  %% empty", &MermaidImportOptions::default()),
      Err(ImportError::ParseError { .. })
    ));
  }

  #[test]
  fn imports_mermaid_gantt_with_custom_date_format_multi_after_statuses_and_enhance() {
    let mmd = r#"
gantt
  title Q3 Storage Rewrite
  dateFormat YYYY/MM/DD
  axisFormat %b %d
  section Architecture
  RFC Design        :done, rfc, 2026/07/01, 2026/07/12
  WAL Engine        :active, wal, after rfc, 2w
  Replication Core  :crit, repl, after rfc, 18d
  section Release
  Cutover Gate      :crit, milestone, gate, after wal repl, 0d
"#;
    let res = import_mermaid(
      mmd,
      &MermaidImportOptions {
        enhance: true,
        ..MermaidImportOptions::default()
      },
    )
    .expect("import gantt");
    assert_eq!(res.source_kind, MermaidKind::Gantt);
    assert!(res.warnings.is_empty(), "warnings: {:?}", res.warnings);
    assert_eq!(res.document.meta.title, "Q3 Storage Rewrite");
    let Diagram::Gantt(gantt) = &res.document.diagram else {
      panic!("expected gantt diagram");
    };
    assert_eq!(gantt.sections.len(), 2);
    assert_eq!(gantt.tasks.len(), 4);
    assert_eq!(gantt.tasks[0].start.as_deref(), Some("2026-07-01"));
    assert_eq!(gantt.tasks[0].end.as_deref(), Some("2026-07-12"));
    assert_eq!(gantt.tasks[0].status, GanttTaskStatus::Done);
    assert_eq!(gantt.tasks[0].progress, Some(100));
    assert_eq!(gantt.tasks[1].status, GanttTaskStatus::Active);
    assert_eq!(gantt.tasks[1].progress, Some(50));
    assert_eq!(gantt.tasks[2].status, GanttTaskStatus::Critical);
    assert_eq!(gantt.tasks[2].tone, Some(Tone::Red));
    assert_eq!(gantt.tasks[3].status, GanttTaskStatus::Milestone);
    assert_eq!(gantt.tasks[3].after, vec!["wal", "repl"]);
    assert_eq!(gantt.tasks[3].tone, Some(Tone::Red));
    assert!(res.document.validate().ok);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered = engine.render(&res.document).expect("render imported gantt");
      assert!(
        rendered.report.ok,
        "imported gantt lint errors: {:?}",
        rendered.report.diagnostics
      );
    }

    // Empty gantt returns ParseError.
    assert!(matches!(
      import_mermaid("gantt\n  %% empty", &MermaidImportOptions::default()),
      Err(ImportError::ParseError { .. })
    ));
  }

  #[test]
  fn imports_mermaid_v11_cloud_native_shapes_with_enhance() {
    let mmd = r#"flowchart LR
  u@{ shape: user, label: "Browser Client" } --> gw@{ shape: gateway, label: "Edge API Gateway" }
  gw --> rc@{ shape: cache, label: "Redis Cluster" }
  gw --> cdn@{ shape: cloud, label: "Multi-Region CDN" }
  rc --> db@{ shape: cyl, label: "PostgreSQL" }
"#;
    let res = import_mermaid(
      mmd,
      &MermaidImportOptions {
        enhance: true,
        ..MermaidImportOptions::default()
      },
    )
    .expect("import mermaid v11 cloud-native shapes");
    let Diagram::Flowchart(flow) = &res.document.diagram else {
      panic!("expected flowchart");
    };
    let find = |id: &str| flow.nodes.iter().find(|n| n.id == id).expect("node");
    assert_eq!(find("u").shape, FlowShape::User);
    assert_eq!(find("u").label, "Browser Client");
    assert_eq!(find("u").tone, Some(Tone::Blue));
    assert_eq!(find("gw").shape, FlowShape::Gateway);
    assert_eq!(find("gw").tone, Some(Tone::Teal));
    assert_eq!(find("rc").shape, FlowShape::Cache);
    assert_eq!(find("rc").tone, Some(Tone::Amber));
    assert_eq!(find("cdn").shape, FlowShape::Cloud);
    assert_eq!(find("cdn").tone, Some(Tone::Blue));
    assert_eq!(find("db").shape, FlowShape::Database);
    assert!(res.document.validate().ok);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered = engine.render(&res.document).expect("render v11 flow");
      assert!(
        rendered.report.ok,
        "v11 cloud-native flow lint errors: {:?}",
        rendered.report.diagnostics
      );
    }
  }
}
