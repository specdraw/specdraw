//! Mermaid `flowchart` / `graph` importer to IR v0.1 [`FlowchartDiagram`].

use std::collections::{HashMap, HashSet};

use crate::ir::{
  CanvasConfig, Diagram, Document, EdgeKind, EdgeLineStyle, EdgeMarker, FlowDirection, FlowEdge,
  FlowGroup, FlowNode, FlowShape, FlowchartDiagram, Meta, Overrides, ThemeConfig, Tone,
  default_ir_version,
};

use super::{
  GROUP_TONES, ImportError, ImportWarning, MermaidImportOptions, MermaidImportResult, MermaidKind,
  SourceLine, find_closing_delim, normalize_multiline_text, parse_classdef_tones,
  parse_css_color_hex, parse_direction_token, parse_style_tones, sanitize_id, skip_ws, slugify,
  split_css_declarations, split_label_and_subtitle, split_statements, strip_prefix_ci,
  unquote_label,
};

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
  line_style: Option<EdgeLineStyle>,
  start_marker: Option<EdgeMarker>,
  end_marker: Option<EdgeMarker>,
}

#[derive(Debug, Clone)]
struct RawFlowEdge {
  line_no: usize,
  from: String,
  to: String,
  label: Option<String>,
  kind: EdgeKind,
  bidirectional: bool,
  line_style: Option<EdgeLineStyle>,
  start_marker: Option<EdgeMarker>,
  end_marker: Option<EdgeMarker>,
}

#[derive(Debug, Clone, Default)]
struct ParsedLinkStyle {
  color: Option<String>,
  line_style: Option<EdgeLineStyle>,
}

impl ParsedLinkStyle {
  fn is_empty(&self) -> bool {
    self.color.is_none() && self.line_style.is_none()
  }

  fn merge_from(&mut self, other: &Self) {
    if let Some(c) = &other.color {
      self.color = Some(c.clone());
    }
    if let Some(ls) = other.line_style {
      self.line_style = Some(ls);
    }
  }
}

#[derive(Debug, Clone)]
struct FlowGroupBuilder {
  id: String,
  title: String,
  parent: Option<String>,
  tone: Option<Tone>,
}

pub(super) fn parse_flowchart(
  header_raw: &str,
  body: &[SourceLine],
  frontmatter_title: Option<String>,
  options: &MermaidImportOptions,
) -> Result<MermaidImportResult, ImportError> {
  let direction = header_raw
    .split_whitespace()
    .nth(1)
    .and_then(parse_direction_token)
    .unwrap_or(FlowDirection::Tb);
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
  let mut raw_edges: Vec<RawFlowEdge> = Vec::new();
  let mut class_tones: HashMap<String, Tone> = HashMap::new();
  let mut default_node_tone: Option<Tone> = None;
  let mut pending_class_assigns: Vec<(Vec<String>, String)> = Vec::new();
  let mut pending_style_tones: Vec<(Vec<String>, Tone)> = Vec::new();
  let mut default_link_style = ParsedLinkStyle::default();
  let mut link_styles: HashMap<usize, ParsedLinkStyle> = HashMap::new();

  for src_line in body {
    for stmt in split_statements(&src_line.text) {
      let trimmed = stmt.trim();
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

      if let Some(rest) = strip_prefix_ci(trimmed, "subgraph")
        && (rest.is_empty() || rest.starts_with(char::is_whitespace))
      {
        let (raw_id, title) = parse_subgraph_header(rest.trim(), &mut group_seq);
        let parent = group_stack.last().cloned();
        let tone = GROUP_TONES[groups.len() % GROUP_TONES.len()];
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

      if let Some(rest) = strip_prefix_ci(trimmed, "classdef ") {
        let mapped = parse_classdef_tones(rest);
        if mapped.is_empty() {
          warnings.push(ImportWarning::new(
            src_line.line_no,
            "DIRECTIVE_SKIPPED",
            "Skipped `classDef` directive with no parseable color properties.",
          ));
        } else {
          for (cls, tone) in mapped {
            if cls.eq_ignore_ascii_case("default") {
              default_node_tone = Some(tone);
            } else {
              class_tones.insert(cls, tone);
            }
          }
          warnings.push(ImportWarning::new(
            src_line.line_no,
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
          pending_class_assigns.push((targets, cls));
        }
        continue;
      }
      if let Some(rest) = strip_prefix_ci(trimmed, "linkstyle ") {
        if let Some((targets, style)) = parse_link_style(rest) {
          match targets {
            LinkStyleTargets::Default => default_link_style.merge_from(&style),
            LinkStyleTargets::Indices(indices) => {
              for idx in indices {
                link_styles.entry(idx).or_default().merge_from(&style);
              }
            }
          }
        } else {
          warnings.push(ImportWarning::new(
            src_line.line_no,
            "DIRECTIVE_SKIPPED",
            "Skipped `linkStyle` directive with no parseable `stroke`, `stroke-dasharray`, or `stroke-width` property.",
          ));
        }
        continue;
      }
      if let Some(rest) = strip_prefix_ci(trimmed, "style ") {
        if let Some((targets, tone)) = parse_style_tones(rest) {
          pending_style_tones.push((targets, tone));
          warnings.push(ImportWarning::new(
            src_line.line_no,
            "STYLE_DIRECTIVE_SIMPLIFIED",
            format!(
              "Mermaid `style` directive mapped to semantic theme tone `{}`.",
              tone.as_str()
            ),
          ));
        } else {
          warnings.push(ImportWarning::new(
            src_line.line_no,
            "DIRECTIVE_SKIPPED",
            "Skipped Mermaid `style` directive with no parseable color properties.",
          ));
        }
        continue;
      }
      if strip_prefix_ci(trimmed, "click ").is_some() {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "DIRECTIVE_SKIPPED",
          "Skipped interactive Mermaid directive `click`.",
        ));
        continue;
      }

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

      for (seg_idx, edge_tok) in edge_tokens.iter().enumerate() {
        let Some(lhs) = groups_of_nodes.get(seg_idx) else {
          continue;
        };
        let Some(rhs) = groups_of_nodes.get(seg_idx + 1) else {
          continue;
        };
        for src_node in lhs {
          for dst_node in rhs {
            raw_edges.push(RawFlowEdge {
              line_no: src_line.line_no,
              from: src_node.id.clone(),
              to: dst_node.id.clone(),
              label: edge_tok.label.clone(),
              kind: edge_tok.style.into(),
              bidirectional: edge_tok.bidirectional,
              line_style: edge_tok.line_style,
              start_marker: edge_tok.start_marker,
              end_marker: edge_tok.end_marker,
            });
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

  // Style precedence: `classDef default` < `class` / `:::` < inline `style` (applies to nodes & subgraphs).
  if let Some(default_tone) = default_node_tone {
    for node in &mut nodes {
      if node.tone.is_none() {
        node.tone = Some(default_tone);
      }
    }
  }
  for (targets, cls) in pending_class_assigns {
    if let Some(&tone) = class_tones.get(&cls) {
      apply_flow_tone(
        &targets,
        tone,
        &node_index,
        &group_raw_to_id,
        &mut nodes,
        &mut groups,
      );
    }
  }
  for (targets, tone) in pending_style_tones {
    apply_flow_tone(
      &targets,
      tone,
      &node_index,
      &group_raw_to_id,
      &mut nodes,
      &mut groups,
    );
  }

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
  for (edge_idx, raw) in raw_edges.into_iter().enumerate() {
    let from = resolve_flow_endpoint(
      &raw.from,
      false,
      &node_index,
      &group_raw_to_id,
      &sg_first_node,
      &sg_last_node,
      raw.line_no,
      &mut warnings,
    );
    let to = resolve_flow_endpoint(
      &raw.to,
      true,
      &node_index,
      &group_raw_to_id,
      &sg_first_node,
      &sg_last_node,
      raw.line_no,
      &mut warnings,
    );
    if let (Some(from_id), Some(to_id)) = (from, to) {
      let specific_style = link_styles.get(&edge_idx);
      let color = specific_style
        .and_then(|s| s.color.clone())
        .or_else(|| default_link_style.color.clone());
      let default_kind_ls = match raw.kind {
        EdgeKind::Normal => EdgeLineStyle::Solid,
        EdgeKind::Main => EdgeLineStyle::Thick,
        EdgeKind::Dashed | EdgeKind::Error => EdgeLineStyle::Dashed,
      };
      let line_style = specific_style
        .and_then(|s| s.line_style)
        .or(default_link_style.line_style)
        .or(raw.line_style)
        .filter(|&ls| ls != default_kind_ls);
      edges.push(FlowEdge {
        id: None,
        from: from_id,
        to: to_id,
        label: raw.label,
        kind: raw.kind,
        bidirectional: raw.bidirectional,
        from_side: None,
        to_side: None,
        corridor: None,
        tone: None,
        color,
        animated: None,
        line_style,
        start_marker: raw.start_marker,
        end_marker: raw.end_marker,
      });
    }
  }

  if nodes.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "flowchart contains no nodes".into(),
    });
  }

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
      legend: Vec::new(),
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
      icon: None,
      group: active_group.map(ToOwned::to_owned),
      tone: None,
    });
  }
}

fn parse_subgraph_header(rest: &str, seq: &mut usize) -> (String, String) {
  let trimmed = rest.trim();
  if trimmed.is_empty() {
    *seq += 1;
    let id = format!("sg_{seq}");
    return (id.clone(), id);
  }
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

    if let Some((edge_tok, next_pos)) = parse_edge_connector(stmt, pos) {
      edges.push(edge_tok);
      pos = next_pos;
    } else {
      break;
    }
  }

  Ok((node_groups, edges))
}

fn is_ident_char(b: u8) -> bool {
  b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.'
}

fn parse_node_ref(s: &str, start: usize) -> Option<(ParsedNodeRef, usize)> {
  let bytes = s.as_bytes();
  if start >= bytes.len() {
    return None;
  }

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

  if let Some((parsed_shape, raw_lbl, is_term, after_shape)) = parse_node_shape(s, pos) {
    let (main_lbl, sub) = split_label_and_subtitle(&raw_lbl);
    label = Some(main_lbl);
    subtitle = sub;
    shape = Some(parsed_shape);
    terminal_candidate = is_term;
    pos = after_shape;
  }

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

fn parse_node_shape(s: &str, pos: usize) -> Option<(FlowShape, String, bool, usize)> {
  let rest = &s[pos..];

  // Mermaid v11 expanded shape syntax: `id@{ shape: cloud, label: "Cloud CDN" }`.
  if let Some(after_at) = rest.strip_prefix("@{")
    && let Some(close_idx) = find_closing_delim(after_at, "}")
  {
    let inner = &after_at[..close_idx];
    let (shape, label) = parse_mermaid_v11_shape_attrs(inner);
    let consumed = pos + 2 + close_idx + 1;
    let is_term = matches!(shape, FlowShape::Start | FlowShape::End);
    return Some((shape, label, is_term, consumed));
  }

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

/// Parses Mermaid v11 `@{ shape: ..., label: "..." }` node attributes into a [`FlowShape`]
/// and display label, supporting SpecDraw's cloud-native shapes (`cloud`, `gateway`, `cache`,
/// `user`) alongside standard Mermaid v11 shape aliases.
fn parse_mermaid_v11_shape_attrs(inner: &str) -> (FlowShape, String) {
  let mut shape = FlowShape::Process;
  let mut label = String::new();

  // Split comma-separated key: value pairs while respecting quoted strings.
  let mut parts = Vec::new();
  let mut start = 0usize;
  let mut quote: Option<char> = None;
  for (idx, ch) in inner.char_indices() {
    match quote {
      Some(q) if ch == q => quote = None,
      None if ch == '"' || ch == '\'' => quote = Some(ch),
      None if ch == ',' => {
        parts.push(&inner[start..idx]);
        start = idx + 1;
      }
      _ => {}
    }
  }
  parts.push(&inner[start..]);

  for part in parts {
    let Some((k, v)) = part.split_once(':') else {
      continue;
    };
    let key = k.trim().to_ascii_lowercase();
    let val = super::unquote_label(v.trim());
    match key.as_str() {
      "shape" => {
        shape = match val.trim().to_ascii_lowercase().as_str() {
          "cloud" | "aws-cloud" | "saas" => FlowShape::Cloud,
          "gateway" | "api-gateway" | "lb" | "router" | "hex" | "hexagon" => FlowShape::Gateway,
          "cache" | "redis" | "kv" | "bolt" | "lin-cyl" => FlowShape::Cache,
          "user" | "actor" | "person" | "client" => FlowShape::User,
          "cyl" | "cylinder" | "db" | "database" => FlowShape::Database,
          "h-cyl" | "das" | "queue" | "flag" => FlowShape::Queue,
          "diam" | "diamond" | "decision" => FlowShape::Decision,
          "subproc" | "subprocess" | "subroutine" | "fr-rect" => FlowShape::Subroutine,
          "lean-r" | "lean-l" | "io" | "trap-t" | "trap-b" => FlowShape::Io,
          "stadium" | "circ" | "circle" | "start" => FlowShape::Start,
          "dbl-circ" | "framed-circle" | "stop" | "end" => FlowShape::End,
          _ => FlowShape::Process,
        };
      }
      "label" => {
        label = val;
      }
      _ => {}
    }
  }

  (shape, label)
}

fn parse_edge_connector(s: &str, start: usize) -> Option<(FlowEdgeToken, usize)> {
  let rest = &s[start..];

  if let Some((tok, len)) = parse_inline_labeled_edge(rest) {
    return Some((tok, start + len));
  }

  let mut prefix_marker: Option<EdgeMarker> = None;
  let mut cur = rest;
  let mut consumed = 0usize;

  if let Some(after) = cur.strip_prefix('<') {
    prefix_marker = Some(EdgeMarker::Arrow);
    cur = after;
    consumed += 1;
  } else if cur.starts_with("x--") || cur.starts_with("x-.") || cur.starts_with("x==") {
    prefix_marker = Some(EdgeMarker::Cross);
    cur = &cur[1..];
    consumed += 1;
  } else if cur.starts_with("o--") || cur.starts_with("o-.") || cur.starts_with("o==") {
    prefix_marker = Some(EdgeMarker::Dot);
    cur = &cur[1..];
    consumed += 1;
  }

  let (mut style, suffix_marker, mut line_style, op_len) = match_edge_operator(cur)?;
  consumed += op_len;

  if prefix_marker == Some(EdgeMarker::Cross) && style != RawEdgeStyle::Error {
    line_style = match style {
      RawEdgeStyle::Normal => Some(EdgeLineStyle::Solid),
      RawEdgeStyle::Main => Some(EdgeLineStyle::Thick),
      RawEdgeStyle::Dashed | RawEdgeStyle::Error => None,
    };
    style = RawEdgeStyle::Error;
  }

  let (bidirectional, start_marker, end_marker) =
    if prefix_marker == Some(EdgeMarker::Arrow) && suffix_marker == EdgeMarker::Arrow {
      (true, None, None)
    } else {
      let em = (suffix_marker != EdgeMarker::Arrow).then_some(suffix_marker);
      (false, prefix_marker, em)
    };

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
      line_style,
      start_marker,
      end_marker,
    },
    pos,
  ))
}

fn parse_inline_labeled_edge(rest: &str) -> Option<(FlowEdgeToken, usize)> {
  if let Some(after) = rest.strip_prefix("-.")
    && after.starts_with(char::is_whitespace)
  {
    for (suffix, style, line_style, end_marker) in [
      (".->", RawEdgeStyle::Dashed, None, None),
      (".-x", RawEdgeStyle::Error, None, Some(EdgeMarker::Cross)),
      (".-o", RawEdgeStyle::Dashed, None, Some(EdgeMarker::Dot)),
      (".-", RawEdgeStyle::Dashed, None, Some(EdgeMarker::None)),
    ] {
      if let Some(end_idx) = after.find(suffix) {
        let lbl = normalize_multiline_text(&after[..end_idx]).join(" ");
        return Some((
          FlowEdgeToken {
            style,
            label: (!lbl.is_empty()).then_some(lbl),
            bidirectional: false,
            line_style,
            start_marker: None,
            end_marker,
          },
          2 + end_idx + suffix.len(),
        ));
      }
    }
  }

  if let Some(after) = rest.strip_prefix("==")
    && after.starts_with(char::is_whitespace)
  {
    for (suffix, end_marker) in [
      ("===>", None),
      ("==>", None),
      ("===", Some(EdgeMarker::None)),
    ] {
      if let Some(end_idx) = after.find(suffix) {
        let lbl = normalize_multiline_text(&after[..end_idx]).join(" ");
        return Some((
          FlowEdgeToken {
            style: RawEdgeStyle::Main,
            label: (!lbl.is_empty()).then_some(lbl),
            bidirectional: false,
            line_style: None,
            start_marker: None,
            end_marker,
          },
          2 + end_idx + suffix.len(),
        ));
      }
    }
  }

  if let Some(after) = rest.strip_prefix("--")
    && after.starts_with(char::is_whitespace)
  {
    for (suffix, style, line_style, end_marker) in [
      ("---->", RawEdgeStyle::Normal, None, None),
      ("--->", RawEdgeStyle::Normal, None, None),
      ("-->", RawEdgeStyle::Normal, None, None),
      (
        "--x",
        RawEdgeStyle::Error,
        Some(EdgeLineStyle::Solid),
        Some(EdgeMarker::Cross),
      ),
      ("--o", RawEdgeStyle::Normal, None, Some(EdgeMarker::Dot)),
      ("---", RawEdgeStyle::Normal, None, Some(EdgeMarker::None)),
    ] {
      if let Some(end_idx) = after.find(suffix) {
        let lbl = normalize_multiline_text(&after[..end_idx]).join(" ");
        return Some((
          FlowEdgeToken {
            style,
            label: (!lbl.is_empty()).then_some(lbl),
            bidirectional: false,
            line_style,
            start_marker: None,
            end_marker,
          },
          2 + end_idx + suffix.len(),
        ));
      }
    }
  }

  None
}

fn match_edge_operator(
  cur: &str,
) -> Option<(RawEdgeStyle, EdgeMarker, Option<EdgeLineStyle>, usize)> {
  if cur.starts_with("-.") {
    let bytes = cur.as_bytes();
    let mut i = 1;
    while i < bytes.len() && (bytes[i] == b'.' || bytes[i] == b'-') {
      i += 1;
    }
    if i < bytes.len() && bytes[i] == b'>' {
      return Some((RawEdgeStyle::Dashed, EdgeMarker::Arrow, None, i + 1));
    }
    if i < bytes.len() && bytes[i] == b'x' {
      return Some((RawEdgeStyle::Error, EdgeMarker::Cross, None, i + 1));
    }
    if i < bytes.len() && bytes[i] == b'o' {
      return Some((RawEdgeStyle::Dashed, EdgeMarker::Dot, None, i + 1));
    }
    if i >= 3 {
      return Some((RawEdgeStyle::Dashed, EdgeMarker::None, None, i));
    }
  }

  if cur.starts_with("==") {
    let bytes = cur.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i] == b'=' {
      i += 1;
    }
    if i < bytes.len() && bytes[i] == b'>' {
      return Some((RawEdgeStyle::Main, EdgeMarker::Arrow, None, i + 1));
    }
    if i < bytes.len() && bytes[i] == b'x' {
      return Some((
        RawEdgeStyle::Error,
        EdgeMarker::Cross,
        Some(EdgeLineStyle::Thick),
        i + 1,
      ));
    }
    if i < bytes.len() && bytes[i] == b'o' {
      return Some((RawEdgeStyle::Main, EdgeMarker::Dot, None, i + 1));
    }
    if i >= 3 {
      return Some((RawEdgeStyle::Main, EdgeMarker::None, None, i));
    }
  }

  if cur.starts_with("--") {
    let bytes = cur.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i] == b'-' {
      i += 1;
    }
    if i < bytes.len() && bytes[i] == b'>' {
      return Some((RawEdgeStyle::Normal, EdgeMarker::Arrow, None, i + 1));
    }
    if i < bytes.len() && bytes[i] == b'x' {
      return Some((
        RawEdgeStyle::Error,
        EdgeMarker::Cross,
        Some(EdgeLineStyle::Solid),
        i + 1,
      ));
    }
    if i < bytes.len() && bytes[i] == b'o' {
      return Some((RawEdgeStyle::Normal, EdgeMarker::Dot, None, i + 1));
    }
    if i >= 3 {
      return Some((RawEdgeStyle::Normal, EdgeMarker::None, None, i));
    }
  }

  None
}

enum LinkStyleTargets {
  Default,
  Indices(Vec<usize>),
}

/// Parses Mermaid `linkStyle <idx[,idx...]|default> stroke:...,stroke-dasharray:...,stroke-width:...`.
fn parse_link_style(rest: &str) -> Option<(LinkStyleTargets, ParsedLinkStyle)> {
  let trimmed = rest.trim();
  let mut parts = trimmed.splitn(2, char::is_whitespace);
  let target_tok = parts.next()?.trim();
  let props = parts.next()?.trim();

  let targets = if target_tok.eq_ignore_ascii_case("default") {
    LinkStyleTargets::Default
  } else {
    let mut indices = Vec::new();
    for piece in target_tok.split(',') {
      let idx = piece.trim().parse::<usize>().ok()?;
      indices.push(idx);
    }
    if indices.is_empty() {
      return None;
    }
    LinkStyleTargets::Indices(indices)
  };

  let mut color: Option<String> = None;
  let mut dash_style: Option<EdgeLineStyle> = None;
  let mut width_style: Option<EdgeLineStyle> = None;

  for prop in split_css_declarations(props) {
    let Some((k, v)) = prop.split_once(':') else {
      continue;
    };
    let key = k.trim();
    let val = v.trim();
    if key.eq_ignore_ascii_case("stroke") {
      if let Some(hex) = parse_css_color_hex(val) {
        color = Some(hex);
      }
    } else if key.eq_ignore_ascii_case("stroke-dasharray") {
      dash_style = parse_css_dasharray_style(val);
    } else if key.eq_ignore_ascii_case("stroke-width")
      && let Some(w) = parse_css_length_px(val)
    {
      if w >= 3.0 {
        width_style = Some(EdgeLineStyle::Thick);
      } else if w > 0.0 {
        width_style = Some(EdgeLineStyle::Solid);
      }
    }
  }

  let parsed = ParsedLinkStyle {
    color,
    line_style: dash_style.or(width_style),
  };
  (!parsed.is_empty()).then_some((targets, parsed))
}

fn parse_css_dasharray_style(raw: &str) -> Option<EdgeLineStyle> {
  let trimmed = raw.trim();
  if trimmed.eq_ignore_ascii_case("none") || trimmed == "0" {
    return Some(EdgeLineStyle::Solid);
  }
  let first_num = trimmed
    .split(|c: char| c.is_whitespace() || c == ',')
    .find(|tok| !tok.is_empty())
    .and_then(parse_css_length_px)?;
  if first_num <= 0.0 {
    Some(EdgeLineStyle::Solid)
  } else if first_num <= 3.0 {
    Some(EdgeLineStyle::Dotted)
  } else {
    Some(EdgeLineStyle::Dashed)
  }
}

fn parse_css_length_px(raw: &str) -> Option<f64> {
  let trimmed = raw.trim().to_ascii_lowercase();
  let num_str = trimmed
    .strip_suffix("px")
    .or_else(|| trimmed.strip_suffix("pt"))
    .unwrap_or(&trimmed)
    .trim();
  num_str.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn apply_flow_tone(
  targets: &[String],
  tone: Tone,
  node_index: &HashMap<String, usize>,
  group_raw_to_id: &HashMap<String, String>,
  nodes: &mut [FlowNode],
  groups: &mut [FlowGroupBuilder],
) {
  for target in targets {
    if let Some(&idx) = node_index.get(target) {
      nodes[idx].tone = Some(tone);
    } else if let Some(group_id) = group_raw_to_id.get(target)
      && let Some(group) = groups.iter_mut().find(|g| &g.id == group_id)
    {
      group.tone = Some(tone);
    }
  }
}
