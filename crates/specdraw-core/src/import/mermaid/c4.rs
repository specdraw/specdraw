//! Mermaid `C4Context` / `C4Container` / `C4Component` importer to IR v0.1 [`C4Diagram`].
//!
//! Supports standard Mermaid C4 macros (`Person`, `Person_Ext`, `System`, `System_Ext`,
//! `SystemDb`, `SystemQueue`, `Container`, `ContainerDb`, `ContainerQueue`, `Component`,
//! `ComponentDb`, `ComponentQueue`, `*_Ext` variants), nested boundary scopes
//! (`Enterprise_Boundary`, `System_Boundary`, `Container_Boundary`, `Boundary`,
//! `Deployment_Node`/`Node`), relationships (`Rel`, `Rel_D`/`U`/`L`/`R`, `Rel_Back`,
//! `BiRel`, `RelIndex`), named `$techn`/`$descr`/`$label` arguments, and
//! `UpdateElementStyle` / `UpdateRelStyle` visual mapping.

use std::collections::{HashMap, HashSet};

use crate::ir::{
  C4Boundary, C4BoundaryKind, C4Diagram, C4Element, C4ElementKind, C4Level, C4Relation,
  CanvasConfig, Diagram, Document, EdgeKind, FlowDirection, Meta, Overrides, ThemeConfig,
  default_ir_version,
};

use super::{
  GROUP_TONES, ImportError, ImportWarning, MermaidImportOptions, MermaidImportResult, MermaidKind,
  SourceLine, infer_tone_from_css_props, normalize_multiline_text, parse_css_color_hex,
  sanitize_id, slugify, strip_prefix_ci, unquote_label,
};

#[derive(Debug, Clone)]
struct CallArgs {
  positional: Vec<String>,
  named: HashMap<String, String>,
}

impl CallArgs {
  fn get(&self, idx: usize, names: &[&str]) -> Option<String> {
    for &name in names {
      if let Some(val) = self.named.get(name) {
        let cleaned = clean_c4_text(val);
        if !cleaned.is_empty() {
          return Some(cleaned);
        }
      }
    }
    self
      .positional
      .get(idx)
      .map(|s| clean_c4_text(s))
      .filter(|s| !s.is_empty())
  }
}

pub(super) fn parse_c4(
  header_raw: &str,
  lines: &[SourceLine],
  frontmatter_title: Option<String>,
  options: &MermaidImportOptions,
) -> Result<MermaidImportResult, ImportError> {
  let header_token = header_raw
    .split_whitespace()
    .next()
    .unwrap_or(header_raw)
    .to_ascii_lowercase();
  let level = match header_token.as_str() {
    "c4context" => C4Level::Context,
    "c4component" => C4Level::Component,
    _ => C4Level::Container,
  };

  let mut explicit_title = frontmatter_title;
  let mut direction = FlowDirection::Tb;
  let mut boundaries: Vec<C4Boundary> = Vec::new();
  let mut boundary_ids: HashSet<String> = HashSet::new();
  let mut boundary_stack: Vec<String> = Vec::new();
  let mut pending_boundary: Option<String> = None;

  let mut elements: Vec<C4Element> = Vec::new();
  let mut element_idx: HashMap<String, usize> = HashMap::new();
  let mut relations: Vec<C4Relation> = Vec::new();
  let mut warnings: Vec<ImportWarning> = Vec::new();
  let mut id_seq = 0usize;

  for line in lines {
    let trimmed = line.text.trim();
    if trimmed.is_empty() {
      continue;
    }

    if trimmed == "{" {
      if let Some(bid) = pending_boundary.take() {
        boundary_stack.push(bid);
      }
      continue;
    }
    if trimmed == "}" {
      pending_boundary = None;
      boundary_stack.pop();
      continue;
    }

    // Handle trailing `}` attached to a statement.
    let (stmt, trailing_closes) = strip_trailing_braces(trimmed);
    let stmt = stmt.trim();
    if stmt.is_empty() {
      for _ in 0..trailing_closes {
        boundary_stack.pop();
      }
      continue;
    }

    if let Some(rest) = strip_prefix_ci(stmt, "title ") {
      let cleaned = unquote_label(rest.trim());
      if !cleaned.is_empty() {
        explicit_title = Some(cleaned);
      }
      for _ in 0..trailing_closes {
        boundary_stack.pop();
      }
      continue;
    }

    if let Some(rest) = strip_prefix_ci(stmt, "direction ") {
      if let Some(dir) = super::parse_direction_token(rest) {
        direction = dir;
      }
      for _ in 0..trailing_closes {
        boundary_stack.pop();
      }
      continue;
    }

    // Detect opening `{` at end of boundary statement.
    let (call_text, opens_scope) = match stmt.strip_suffix('{') {
      Some(before) => (before.trim(), true),
      None => (stmt, false),
    };

    let Some((macro_name, raw_args)) = parse_macro_call(call_text) else {
      warnings.push(ImportWarning::new(
        line.line_no,
        "UNSUPPORTED_C4_STATEMENT",
        format!("Skipped unrecognized C4 statement: `{stmt}`"),
      ));
      for _ in 0..trailing_closes {
        boundary_stack.pop();
      }
      continue;
    };

    let args = parse_call_args(raw_args);
    let macro_lower = macro_name.to_ascii_lowercase();

    match macro_lower.as_str() {
      // Boundaries / Deployment scopes
      "enterprise_boundary"
      | "system_boundary"
      | "container_boundary"
      | "boundary"
      | "deployment_node"
      | "deployment_node_l"
      | "deployment_node_r"
      | "node"
      | "node_l"
      | "node_r" => {
        let raw_alias = args.get(0, &["alias"]).unwrap_or_default();
        let bid = sanitize_id(&raw_alias, "boundary", &mut id_seq);
        let title = args
          .get(1, &["label", "title"])
          .unwrap_or_else(|| bid.clone());
        let bkind = match macro_lower.as_str() {
          "enterprise_boundary" => C4BoundaryKind::Enterprise,
          "system_boundary" => C4BoundaryKind::System,
          "container_boundary" => C4BoundaryKind::Container,
          _ => args
            .get(2, &["type"])
            .and_then(|t| C4BoundaryKind::parse(&t))
            .unwrap_or(C4BoundaryKind::Boundary),
        };
        let parent = boundary_stack.last().cloned();
        if boundary_ids.insert(bid.clone()) {
          let tone = GROUP_TONES[boundaries.len() % GROUP_TONES.len()];
          boundaries.push(C4Boundary {
            id: bid.clone(),
            title,
            kind: bkind,
            parent,
            tone: Some(tone),
          });
        }
        if opens_scope {
          boundary_stack.push(bid);
        } else {
          pending_boundary = Some(bid);
        }
      }

      // Context-level elements: (alias, label, ?descr)
      "person" | "person_ext" | "system" | "system_ext" | "systemdb" | "systemdb_ext"
      | "systemqueue" | "systemqueue_ext" => {
        let (kind, external) = match macro_lower.as_str() {
          "person" => (C4ElementKind::Person, false),
          "person_ext" => (C4ElementKind::ExternalPerson, true),
          "system" => (C4ElementKind::System, false),
          "system_ext" => (C4ElementKind::ExternalSystem, true),
          "systemdb" => (C4ElementKind::Database, false),
          "systemdb_ext" => (C4ElementKind::Database, true),
          "systemqueue" => (C4ElementKind::Queue, false),
          _ => (C4ElementKind::Queue, true),
        };
        let raw_alias = args.get(0, &["alias"]).unwrap_or_default();
        let id = sanitize_id(&raw_alias, "el", &mut id_seq);
        let name = args.get(1, &["label"]).unwrap_or_else(|| id.clone());
        let (technology, description) = if args.positional.len() >= 4 {
          (
            args.get(2, &["techn", "technology"]),
            args.get(3, &["descr", "description"]),
          )
        } else {
          (
            args
              .named
              .get("techn")
              .or_else(|| args.named.get("technology"))
              .map(|s| clean_c4_text(s))
              .filter(|s| !s.is_empty()),
            args.get(2, &["descr", "description"]),
          )
        };
        upsert_c4_element(
          &mut elements,
          &mut element_idx,
          C4Element {
            id,
            name,
            kind,
            icon: None,
            technology,
            description,
            boundary: boundary_stack.last().cloned(),
            tone: None,
            external: external && !kind.is_external_kind(),
          },
        );
      }

      // Container / Component elements: (alias, label, ?techn, ?descr)
      "container" | "container_ext" | "containerdb" | "containerdb_ext" | "containerqueue"
      | "containerqueue_ext" | "component" | "component_ext" | "componentdb"
      | "componentdb_ext" | "componentqueue" | "componentqueue_ext" => {
        let external = macro_lower.ends_with("_ext");
        let kind = if macro_lower.contains("db") {
          C4ElementKind::Database
        } else if macro_lower.contains("queue") {
          C4ElementKind::Queue
        } else if macro_lower.starts_with("component") {
          C4ElementKind::Component
        } else {
          C4ElementKind::Container
        };
        let raw_alias = args.get(0, &["alias"]).unwrap_or_default();
        let id = sanitize_id(&raw_alias, "el", &mut id_seq);
        let name = args.get(1, &["label"]).unwrap_or_else(|| id.clone());
        let technology = args.get(2, &["techn", "technology"]);
        let description = args.get(3, &["descr", "description"]);
        upsert_c4_element(
          &mut elements,
          &mut element_idx,
          C4Element {
            id,
            name,
            kind,
            icon: None,
            technology,
            description,
            boundary: boundary_stack.last().cloned(),
            tone: None,
            external,
          },
        );
      }

      // Relationships
      "rel" | "rel_d" | "rel_down" | "rel_u" | "rel_up" | "rel_l" | "rel_left" | "rel_r"
      | "rel_right" | "rel_back" | "birel" | "birel_d" | "birel_down" | "birel_u" | "birel_up"
      | "birel_l" | "birel_left" | "birel_r" | "birel_right" | "relindex" => {
        let is_index = macro_lower == "relindex";
        let offset = usize::from(is_index);
        let raw_from = args.get(offset, &["from"]).unwrap_or_default();
        let raw_to = args.get(offset + 1, &["to"]).unwrap_or_default();
        if raw_from.is_empty() || raw_to.is_empty() {
          warnings.push(ImportWarning::new(
            line.line_no,
            "MALFORMED_C4_RELATION",
            format!("Skipped incomplete C4 relation: `{stmt}`"),
          ));
        } else {
          let mut from = sanitize_id(&raw_from, "el", &mut id_seq);
          let mut to = sanitize_id(&raw_to, "el", &mut id_seq);
          if macro_lower == "rel_back" {
            std::mem::swap(&mut from, &mut to);
          }
          if boundary_ids.contains(&from) || boundary_ids.contains(&to) {
            warnings.push(ImportWarning::new(
              line.line_no,
              "BOUNDARY_REL_SKIPPED",
              format!("Skipped C4 relation targeting boundary container: `{from} -> {to}`"),
            ));
          } else {
            ensure_c4_element(&mut elements, &mut element_idx, &from);
            ensure_c4_element(&mut elements, &mut element_idx, &to);
            let raw_label = args.get(offset + 2, &["label"]);
            let label = if is_index {
              let idx_str = args.get(0, &["index"]).unwrap_or_default();
              match (idx_str.is_empty(), raw_label) {
                (false, Some(l)) => Some(format!("{idx_str}. {l}")),
                (false, None) => Some(idx_str),
                (true, other) => other,
              }
            } else {
              raw_label
            };
            let technology = args.get(offset + 3, &["techn", "technology"]);
            let bidirectional = macro_lower.starts_with("birel");
            let kind = infer_relation_kind(label.as_deref(), technology.as_deref());
            relations.push(C4Relation {
              id: None,
              from,
              to,
              label,
              technology,
              kind,
              bidirectional,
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

      // Styling hooks
      "updateelementstyle" => {
        if let Some(raw_alias) = args.get(0, &["elementname", "alias"]) {
          let id = sanitize_id(&raw_alias, "el", &mut id_seq);
          let mut css_parts = Vec::new();
          if let Some(bg) = args.named.get("bgcolor").or_else(|| args.named.get("bg")) {
            css_parts.push(format!("fill:{bg}"));
          }
          if let Some(bd) = args
            .named
            .get("bordercolor")
            .or_else(|| args.named.get("border"))
          {
            css_parts.push(format!("stroke:{bd}"));
          }
          if let Some(fc) = args.named.get("fontcolor") {
            css_parts.push(format!("color:{fc}"));
          }
          if let Some(tone) = infer_tone_from_css_props(&css_parts.join(","))
            && let Some(&idx) = element_idx.get(&id)
          {
            elements[idx].tone = Some(tone);
          }
        }
      }

      "updaterelstyle" => {
        if let (Some(raw_from), Some(raw_to)) = (args.get(0, &["from"]), args.get(1, &["to"])) {
          let from = sanitize_id(&raw_from, "el", &mut id_seq);
          let to = sanitize_id(&raw_to, "el", &mut id_seq);
          let line_color = args
            .named
            .get("linecolor")
            .and_then(|c| parse_css_color_hex(c));
          if let Some(hex) = line_color {
            for rel in &mut relations {
              if rel.from == from && rel.to == to {
                rel.color = Some(hex.clone());
              }
            }
          }
        }
      }

      // Layout / legend directives handled automatically by SpecDraw's deterministic engine
      "updatelayoutconfig"
      | "show_legend"
      | "show_floating_legend"
      | "addelementtag"
      | "addreltag"
      | "addboundarytag" => {}

      _ => {
        warnings.push(ImportWarning::new(
          line.line_no,
          "UNSUPPORTED_C4_MACRO",
          format!("Skipped unsupported C4 macro `{macro_name}`"),
        ));
      }
    }

    for _ in 0..trailing_closes {
      boundary_stack.pop();
    }
  }

  if elements.is_empty() {
    return Err(ImportError::ParseError {
      line: lines.first().map_or(1, |l| l.line_no),
      message: "C4 diagram contains no elements".into(),
    });
  }

  // Drop empty boundaries that contain no elements or non-empty child boundaries.
  let used_boundaries = collect_used_boundaries(&boundaries, &elements);
  boundaries.retain(|b| used_boundaries.contains(&b.id));

  let default_title = match level {
    C4Level::Context => "C4 System Context Diagram",
    C4Level::Container => "C4 Container Diagram",
    C4Level::Component => "C4 Component Diagram",
  };
  let title = options
    .title
    .clone()
    .or(explicit_title)
    .unwrap_or_else(|| default_title.to_owned());
  let slug = options
    .slug
    .clone()
    .unwrap_or_else(|| slugify(&title, "mermaid-c4"));

  let doc = Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(format!("Imported from Mermaid {header_raw}")),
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
    diagram: Diagram::C4(C4Diagram {
      level,
      direction,
      boundaries,
      elements,
      relations,
    }),
    overrides: Overrides::default(),
  };

  Ok(MermaidImportResult {
    document: doc,
    source_kind: MermaidKind::C4,
    warnings,
  })
}

fn upsert_c4_element(
  elements: &mut Vec<C4Element>,
  index: &mut HashMap<String, usize>,
  el: C4Element,
) {
  if let Some(&idx) = index.get(&el.id) {
    elements[idx] = el;
  } else {
    let idx = elements.len();
    index.insert(el.id.clone(), idx);
    elements.push(el);
  }
}

fn ensure_c4_element(elements: &mut Vec<C4Element>, index: &mut HashMap<String, usize>, id: &str) {
  if !index.contains_key(id) {
    let idx = elements.len();
    index.insert(id.to_owned(), idx);
    elements.push(C4Element {
      id: id.to_owned(),
      name: id.to_owned(),
      kind: C4ElementKind::System,
      icon: None,
      technology: None,
      description: None,
      boundary: None,
      tone: None,
      external: false,
    });
  }
}

fn collect_used_boundaries(boundaries: &[C4Boundary], elements: &[C4Element]) -> HashSet<String> {
  let parent_map: HashMap<&str, Option<&str>> = boundaries
    .iter()
    .map(|b| (b.id.as_str(), b.parent.as_deref()))
    .collect();
  let mut used = HashSet::new();
  for el in elements {
    let mut cur = el.boundary.as_deref();
    let mut guard = 0usize;
    while let Some(bid) = cur {
      if guard > boundaries.len() {
        break;
      }
      used.insert(bid.to_owned());
      cur = parent_map.get(bid).copied().flatten();
      guard += 1;
    }
  }
  used
}

fn infer_relation_kind(label: Option<&str>, tech: Option<&str>) -> EdgeKind {
  let combined = format!(
    "{} {}",
    label.unwrap_or_default().to_ascii_lowercase(),
    tech.unwrap_or_default().to_ascii_lowercase()
  );
  if combined.contains("async")
    || combined.contains("event")
    || combined.contains("kafka")
    || combined.contains("amqp")
    || combined.contains("mq")
    || combined.contains("webhook")
    || combined.contains("pubsub")
    || combined.contains("pub/sub")
  {
    EdgeKind::Dashed
  } else {
    EdgeKind::Normal
  }
}

fn strip_trailing_braces(s: &str) -> (&str, usize) {
  let mut cur = s.trim_end();
  let mut closes = 0usize;
  while let Some(rest) = cur.strip_suffix('}') {
    closes += 1;
    cur = rest.trim_end();
  }
  (cur, closes)
}

fn parse_macro_call(stmt: &str) -> Option<(&str, &str)> {
  let open = stmt.find('(')?;
  let close = stmt.rfind(')')?;
  if close <= open {
    return None;
  }
  let name = stmt[..open].trim();
  if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
    return None;
  }
  Some((name, &stmt[open + 1..close]))
}

fn parse_call_args(raw: &str) -> CallArgs {
  let mut positional = Vec::new();
  let mut named = HashMap::new();

  for token in split_c4_args(raw) {
    let t = token.trim();
    if t.is_empty() {
      continue;
    }
    if let Some(rest) = t.strip_prefix('$')
      && let Some((k, v)) = rest.split_once('=')
    {
      let key = k.trim().to_ascii_lowercase();
      let val = unquote_label(v.trim());
      if !key.is_empty() {
        named.insert(key, val);
        continue;
      }
    }
    positional.push(unquote_label(t));
  }

  CallArgs { positional, named }
}

fn split_c4_args(raw: &str) -> Vec<&str> {
  let mut out = Vec::new();
  let mut start = 0usize;
  let mut in_double = false;
  let mut in_single = false;
  let bytes = raw.as_bytes();
  for (i, &b) in bytes.iter().enumerate() {
    if b == b'"' && !in_single && (i == 0 || bytes[i - 1] != b'\\') {
      in_double = !in_double;
    } else if b == b'\'' && !in_double && (i == 0 || bytes[i - 1] != b'\\') {
      in_single = !in_single;
    } else if b == b',' && !in_double && !in_single {
      out.push(&raw[start..i]);
      start = i + 1;
    }
  }
  out.push(&raw[start..]);
  out
}

fn clean_c4_text(raw: &str) -> String {
  let lines = normalize_multiline_text(raw);
  lines.join(" ")
}
