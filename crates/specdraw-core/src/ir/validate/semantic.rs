//! Document text collection, forbidden/placeholder token checks, AI semantic
//! graph quality lint, and compact topology summary synthesis.

use std::collections::{HashMap, HashSet};

use crate::diagnostics::{Diagnostic, DiagnosticCode, SummaryGroup, ValidationSummary};
use crate::ir::{
  ArchDiagram, C4Diagram, ClassDiagram, Diagram, Document, EdgeKind, ErDiagram, FlowShape,
  FlowchartDiagram, MindmapNode, SeqEvent, SequenceDiagram, StateDiagram, StateKind,
  deterministic_edge_key,
};

use super::next_pair_index;

pub(super) fn collect_document_texts(doc: &Document) -> Vec<(Option<String>, String)> {
  let mut texts: Vec<(Option<String>, String)> = vec![
    (None, doc.meta.title.clone()),
    (None, doc.effective_caption()),
    (None, doc.effective_alt()),
  ];
  if let Some(sub) = &doc.meta.subtitle {
    texts.push((None, sub.clone()));
  }
  collect_diagram_texts(&doc.diagram, &mut texts);
  texts
}

/// Collects every visible text string rendered on the canvas across `meta` and all
/// 9 diagram kinds (excluding non-rendered `<title>`/`<desc>` accessibility metadata).
pub(crate) fn collect_rendered_texts(doc: &Document) -> Vec<(Option<String>, String)> {
  let mut texts: Vec<(Option<String>, String)> = vec![(None, doc.meta.title.clone())];
  if let Some(sub) = &doc.meta.subtitle {
    texts.push((None, sub.clone()));
  }
  collect_diagram_texts(&doc.diagram, &mut texts);
  texts
}

fn collect_diagram_texts(diagram: &Diagram, texts: &mut Vec<(Option<String>, String)>) {
  match diagram {
    Diagram::Arch(arch) => {
      for layer in &arch.layers {
        texts.push((Some(layer.id.clone()), layer.name.clone()));
        for node in &layer.nodes {
          texts.push((Some(node.id.clone()), node.title.clone()));
          if let Some(sub) = &node.subtitle {
            texts.push((Some(node.id.clone()), sub.clone()));
          }
        }
      }
      for edge in &arch.edges {
        if let Some(label) = &edge.label {
          let tid = edge
            .id
            .clone()
            .or_else(|| Some(format!("{}->{}", edge.from, edge.to)));
          texts.push((tid, label.clone()));
        }
      }
      for item in &arch.legend {
        texts.push((None, item.label.clone()));
      }
    }
    Diagram::Mindmap(mindmap) => {
      collect_mindmap_texts(&mindmap.root, texts);
      for rel in &mindmap.relations {
        if let Some(label) = &rel.label {
          let tid = rel
            .id
            .clone()
            .or_else(|| Some(format!("{}->{}", rel.from, rel.to)));
          texts.push((tid, label.clone()));
        }
      }
    }
    Diagram::Sequence(seq) => {
      for p in &seq.participants {
        texts.push((Some(p.id.clone()), p.label.clone()));
        if let Some(sub) = &p.subtitle {
          texts.push((Some(p.id.clone()), sub.clone()));
        }
      }
      collect_seq_texts(&seq.events, texts);
    }
    Diagram::Flowchart(flow) => {
      for g in &flow.groups {
        texts.push((Some(g.id.clone()), g.title.clone()));
      }
      for n in &flow.nodes {
        texts.push((Some(n.id.clone()), n.label.clone()));
        if let Some(sub) = &n.subtitle {
          texts.push((Some(n.id.clone()), sub.clone()));
        }
      }
      for e in &flow.edges {
        if let Some(label) = &e.label {
          let tid = e
            .id
            .clone()
            .or_else(|| Some(format!("{}->{}", e.from, e.to)));
          texts.push((tid, label.clone()));
        }
      }
      for item in &flow.legend {
        texts.push((None, item.label.clone()));
      }
    }
    Diagram::Class(class) => {
      for pkg in &class.packages {
        texts.push((Some(pkg.id.clone()), pkg.title.clone()));
      }
      for c in &class.classes {
        texts.push((Some(c.id.clone()), c.name.clone()));
        for m in c.attributes.iter().chain(c.methods.iter()) {
          texts.push((Some(c.id.clone()), m.name.clone()));
        }
      }
      for r in &class.relations {
        let tid = r
          .id
          .clone()
          .or_else(|| Some(format!("{}->{}", r.from, r.to)));
        if let Some(label) = &r.label {
          texts.push((tid.clone(), label.clone()));
        }
        if let Some(card) = &r.from_cardinality {
          texts.push((tid.clone(), card.clone()));
        }
        if let Some(card) = &r.to_cardinality {
          texts.push((tid, card.clone()));
        }
      }
    }
    Diagram::Er(er) => {
      for g in &er.groups {
        texts.push((Some(g.id.clone()), g.title.clone()));
      }
      for ent in &er.entities {
        texts.push((Some(ent.id.clone()), ent.name.clone()));
        if let Some(sub) = &ent.subtitle {
          texts.push((Some(ent.id.clone()), sub.clone()));
        }
        for col in &ent.columns {
          texts.push((Some(ent.id.clone()), col.name.clone()));
          texts.push((Some(ent.id.clone()), col.data_type.clone()));
          if let Some(note) = &col.note {
            texts.push((Some(ent.id.clone()), note.clone()));
          }
        }
      }
      for r in &er.relations {
        if let Some(label) = &r.label {
          let tid = r
            .id
            .clone()
            .or_else(|| Some(format!("{}->{}", r.from, r.to)));
          texts.push((tid, label.clone()));
        }
      }
    }
    Diagram::State(state) => {
      for reg in &state.regions {
        texts.push((Some(reg.id.clone()), reg.title.clone()));
      }
      for s in &state.states {
        texts.push((Some(s.id.clone()), s.label.clone()));
        if let Some(a) = &s.entry_action {
          texts.push((Some(s.id.clone()), a.clone()));
        }
        if let Some(a) = &s.exit_action {
          texts.push((Some(s.id.clone()), a.clone()));
        }
      }
      for tr in &state.transitions {
        if let Some(lbl) = tr.formatted_label() {
          let tid = tr
            .id
            .clone()
            .or_else(|| Some(format!("{}->{}", tr.from, tr.to)));
          texts.push((tid, lbl));
        }
      }
    }
    Diagram::C4(c4) => {
      for b in &c4.boundaries {
        texts.push((Some(b.id.clone()), b.title.clone()));
      }
      for el in &c4.elements {
        texts.push((Some(el.id.clone()), el.name.clone()));
        if let Some(tech) = &el.technology {
          texts.push((Some(el.id.clone()), tech.clone()));
        }
        if let Some(desc) = &el.description {
          texts.push((Some(el.id.clone()), desc.clone()));
        }
      }
      for rel in &c4.relations {
        if let Some(lbl) = rel.formatted_label() {
          let tid = rel
            .id
            .clone()
            .or_else(|| Some(format!("{}->{}", rel.from, rel.to)));
          texts.push((tid, lbl));
        }
      }
    }
    Diagram::Gantt(gantt) => {
      for sec in &gantt.sections {
        texts.push((Some(sec.id.clone()), sec.title.clone()));
      }
      for task in &gantt.tasks {
        texts.push((Some(task.id.clone()), task.label.clone()));
        if let Some(owner) = &task.owner {
          texts.push((Some(task.id.clone()), owner.clone()));
        }
      }
      for dep in &gantt.dependencies {
        if let Some(label) = &dep.label {
          let tid = dep
            .id
            .clone()
            .or_else(|| Some(format!("{}->{}", dep.from, dep.to)));
          texts.push((tid, label.clone()));
        }
      }
    }
  }
}

pub(super) fn check_forbidden_tokens(
  doc: &Document,
  texts: &[(Option<String>, String)],
  out: &mut Vec<Diagnostic>,
) {
  let forbidden: Vec<&str> = doc
    .meta
    .forbidden
    .iter()
    .map(String::as_str)
    .filter(|t| !t.trim().is_empty())
    .collect();
  if forbidden.is_empty() {
    return;
  }

  let mut reported: HashSet<(Option<String>, &str)> = HashSet::new();
  for (target_id, text) in texts {
    for &token in &forbidden {
      if text.contains(token) && reported.insert((target_id.clone(), token)) {
        out.push(Diagnostic::error(
          DiagnosticCode::ForbiddenToken,
          target_id.clone(),
          format!("Forbidden token '{token}' found in text '{text}'"),
          format!("Remove or rephrase '{token}' to satisfy `meta.forbidden`."),
        ));
      }
    }
  }
}

/// Checks for AI placeholder labels (`TODO`, `TBD`, `FIXME`, `XXX`, `...`, `待补充`, etc.)
/// using strict word-boundary matching to avoid false positives.
pub(super) fn check_placeholder_texts(
  texts: &[(Option<String>, String)],
  out: &mut Vec<Diagnostic>,
) {
  let mut reported: HashSet<(Option<String>, &'static str)> = HashSet::new();
  // Skip synthesized caption/alt entries (indices 1 & 2) so a placeholder in `meta.title`
  // is reported once on `meta.title` rather than repeated across derived metadata.
  for (idx, (target_id, text)) in texts.iter().enumerate() {
    if matches!(idx, 1 | 2) {
      continue;
    }
    if let Some(token) = find_placeholder_token(text)
      && reported.insert((target_id.clone(), token))
    {
      out.push(Diagnostic::warning(
        DiagnosticCode::PlaceholderText,
        target_id.clone(),
        format!("Placeholder token '{token}' found in label '{text}'"),
        format!(
          "Replace placeholder '{token}' with concrete domain terminology before publishing."
        ),
      ));
    }
  }
}

fn find_placeholder_token(text: &str) -> Option<&'static str> {
  let trimmed = text.trim();
  if trimmed.is_empty() {
    return None;
  }
  if matches!(trimmed, "..." | "…" | "???") {
    return Some("...");
  }
  if trimmed.ends_with(": ...")
    || trimmed.ends_with("：...")
    || trimmed.ends_with(" - ...")
    || trimmed.ends_with(" ...")
  {
    return Some("...");
  }

  for zh in ["待补充", "待完善", "待定", "占位符"] {
    if trimmed.contains(zh) {
      return Some(zh);
    }
  }

  let lower = trimmed.to_ascii_lowercase();
  if lower.contains("lorem ipsum") {
    return Some("lorem ipsum");
  }
  if matches!(
    lower.as_str(),
    "placeholder" | "<placeholder>" | "[placeholder]" | "{placeholder}"
  ) {
    return Some("placeholder");
  }

  ["todo", "tbd", "fixme", "xxx"]
    .into_iter()
    .find(|&word| contains_ascii_word(&lower, word))
}

fn contains_ascii_word(haystack_lower: &str, word_lower: &str) -> bool {
  let h = haystack_lower.as_bytes();
  let w = word_lower.as_bytes();
  if w.is_empty() || h.len() < w.len() {
    return false;
  }
  let mut start = 0;
  while let Some(rel) = haystack_lower[start..].find(word_lower) {
    let abs = start + rel;
    let left_ok = abs == 0 || !is_ascii_word_byte(h[abs - 1]);
    let right_idx = abs + w.len();
    let right_ok = right_idx == h.len() || !is_ascii_word_byte(h[right_idx]);
    if left_ok && right_ok {
      return true;
    }
    start = abs + 1;
  }
  false
}

fn is_ascii_word_byte(b: u8) -> bool {
  b.is_ascii_alphanumeric() || b == b'_'
}

fn normalize_edge_label(label: Option<&str>) -> String {
  label
    .map(|s| {
      s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
    })
    .unwrap_or_default()
}

/// Runs AI semantic quality warnings (`DISCONNECTED_NODE`, `DUPLICATE_EDGE`,
/// `INCOMPLETE_DECISION`, `UNUSED_PARTICIPANT`) and returns any disconnected /
/// unused node IDs in deterministic document order for [`ValidationSummary`].
pub(super) fn check_semantic_graph_quality(
  doc: &Document,
  out: &mut Vec<Diagnostic>,
) -> Vec<String> {
  match &doc.diagram {
    Diagram::Arch(arch) => check_semantic_arch(arch, out),
    Diagram::Flowchart(flow) => check_semantic_flowchart(flow, out),
    Diagram::Class(class) => check_semantic_class(class, out),
    Diagram::Er(er) => check_semantic_er(er, out),
    Diagram::State(state) => check_semantic_state(state, out),
    Diagram::C4(c4) => check_semantic_c4(c4, out),
    Diagram::Sequence(seq) => check_semantic_sequence(seq, out),
    Diagram::Mindmap(mm) => {
      check_duplicate_edges_generic(
        mm.relations.iter().map(|r| {
          (
            r.id.as_deref(),
            r.from.as_str(),
            r.to.as_str(),
            normalize_edge_label(r.label.as_deref()),
          )
        }),
        out,
      );
      Vec::new()
    }
    Diagram::Gantt(gantt) => {
      check_duplicate_edges_generic(
        gantt.dependencies.iter().map(|d| {
          (
            d.id.as_deref(),
            d.from.as_str(),
            d.to.as_str(),
            normalize_edge_label(d.label.as_deref()),
          )
        }),
        out,
      );
      Vec::new()
    }
  }
}

fn check_duplicate_edges_generic<'a, I>(edges: I, out: &mut Vec<Diagnostic>)
where
  I: Iterator<Item = (Option<&'a str>, &'a str, &'a str, String)>,
{
  let mut seen: HashSet<(&'a str, &'a str, String)> = HashSet::new();
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  for (explicit_id, from, to, sig) in edges {
    let occ = next_pair_index(&mut pair_counts, from, to, explicit_id.is_some());
    let key = deterministic_edge_key(explicit_id, from, to, occ);
    if !seen.insert((from, to, sig.clone())) {
      let label_note = if sig.is_empty() {
        String::new()
      } else {
        format!(" with identical label/signature '{sig}'")
      };
      out.push(Diagnostic::warning(
        DiagnosticCode::DuplicateEdge,
        Some(key),
        format!("Duplicate parallel edge from '{from}' to '{to}'{label_note}"),
        "Merge redundant parallel edges or differentiate their labels/semantics.",
      ));
    }
  }
}

fn emit_disconnected_warnings(
  all_nodes: &[&str],
  connected: &HashSet<&str>,
  out: &mut Vec<Diagnostic>,
) -> Vec<String> {
  if all_nodes.len() < 2 {
    return Vec::new();
  }
  let mut disconnected = Vec::new();
  for &nid in all_nodes {
    if !nid.trim().is_empty() && !connected.contains(nid) {
      disconnected.push(nid.to_owned());
      out.push(Diagnostic::warning(
        DiagnosticCode::DisconnectedNode,
        Some(nid.to_owned()),
        format!("Node '{nid}' is disconnected (has no incoming or outgoing edges)"),
        format!("Connect '{nid}' to the main flow with an edge, or remove it if unused."),
      ));
    }
  }
  disconnected
}

fn check_semantic_arch(arch: &ArchDiagram, out: &mut Vec<Diagnostic>) -> Vec<String> {
  check_duplicate_edges_generic(
    arch.edges.iter().map(|e| {
      (
        e.id.as_deref(),
        e.from.as_str(),
        e.to.as_str(),
        normalize_edge_label(e.label.as_deref()),
      )
    }),
    out,
  );

  let mut all_nodes: Vec<&str> = Vec::new();
  let mut layer_members: HashMap<&str, Vec<&str>> = HashMap::new();
  let mut enclosed_by: HashMap<&str, Vec<&str>> = HashMap::new();
  let mut containers: HashSet<&str> = HashSet::new();

  for layer in &arch.layers {
    let members = layer_members.entry(layer.id.as_str()).or_default();
    for node in &layer.nodes {
      all_nodes.push(node.id.as_str());
      members.push(node.id.as_str());
      if !node.enclose.is_empty() {
        containers.insert(node.id.as_str());
        for child in &node.enclose {
          enclosed_by
            .entry(node.id.as_str())
            .or_default()
            .push(child.as_str());
        }
      }
    }
  }

  let mut connected: HashSet<&str> = HashSet::new();
  // Container nodes participate via containment.
  for &cid in &containers {
    connected.insert(cid);
  }
  for edge in &arch.edges {
    for ep in [edge.from.as_str(), edge.to.as_str()] {
      if let Some(lid) = ep.strip_prefix("layer:") {
        if let Some(members) = layer_members.get(lid) {
          for &m in members {
            connected.insert(m);
          }
        }
      } else {
        connected.insert(ep);
        if let Some(children) = enclosed_by.get(ep) {
          for &child in children {
            connected.insert(child);
          }
        }
      }
    }
    if let Some(via) = edge.via.as_deref() {
      connected.insert(via);
    }
  }

  emit_disconnected_warnings(&all_nodes, &connected, out)
}

fn check_semantic_flowchart(flow: &FlowchartDiagram, out: &mut Vec<Diagnostic>) -> Vec<String> {
  check_duplicate_edges_generic(
    flow.edges.iter().map(|e| {
      (
        e.id.as_deref(),
        e.from.as_str(),
        e.to.as_str(),
        normalize_edge_label(e.label.as_deref()),
      )
    }),
    out,
  );

  let mut connected: HashSet<&str> = HashSet::new();
  let mut out_degree: HashMap<&str, usize> = HashMap::new();
  for edge in &flow.edges {
    connected.insert(edge.from.as_str());
    connected.insert(edge.to.as_str());
    *out_degree.entry(edge.from.as_str()).or_insert(0) += 1;
  }

  for node in &flow.nodes {
    if node.shape == FlowShape::Decision {
      let deg = out_degree.get(node.id.as_str()).copied().unwrap_or(0);
      if deg < 2 {
        out.push(Diagnostic::warning(
          DiagnosticCode::IncompleteDecision,
          Some(node.id.clone()),
          format!(
            "Decision node '{}' has only {deg} outgoing branch(es) (expected >= 2)",
            node.id
          ),
          "Add at least 2 labeled outgoing branches (e.g. Yes / No) or change `shape` to `process`.",
        ));
      }
    }
  }

  let all_nodes: Vec<&str> = flow.nodes.iter().map(|n| n.id.as_str()).collect();
  emit_disconnected_warnings(&all_nodes, &connected, out)
}

fn check_semantic_class(class: &ClassDiagram, out: &mut Vec<Diagnostic>) -> Vec<String> {
  check_duplicate_edges_generic(
    class.relations.iter().map(|r| {
      (
        r.id.as_deref(),
        r.from.as_str(),
        r.to.as_str(),
        format!("{:?}:{}", r.kind, normalize_edge_label(r.label.as_deref())),
      )
    }),
    out,
  );
  let mut connected: HashSet<&str> = HashSet::new();
  for rel in &class.relations {
    connected.insert(rel.from.as_str());
    connected.insert(rel.to.as_str());
  }
  let all_nodes: Vec<&str> = class.classes.iter().map(|c| c.id.as_str()).collect();
  emit_disconnected_warnings(&all_nodes, &connected, out)
}

fn check_semantic_er(er: &ErDiagram, out: &mut Vec<Diagnostic>) -> Vec<String> {
  check_duplicate_edges_generic(
    er.relations.iter().map(|r| {
      (
        r.id.as_deref(),
        r.from.as_str(),
        r.to.as_str(),
        format!(
          "{:?}:{:?}:{}",
          r.from_card,
          r.to_card,
          normalize_edge_label(r.label.as_deref())
        ),
      )
    }),
    out,
  );
  let mut connected: HashSet<&str> = HashSet::new();
  for rel in &er.relations {
    connected.insert(rel.from.as_str());
    connected.insert(rel.to.as_str());
  }
  let all_nodes: Vec<&str> = er.entities.iter().map(|e| e.id.as_str()).collect();
  emit_disconnected_warnings(&all_nodes, &connected, out)
}

fn check_semantic_state(state: &StateDiagram, out: &mut Vec<Diagnostic>) -> Vec<String> {
  check_duplicate_edges_generic(
    state.transitions.iter().map(|t| {
      (
        t.id.as_deref(),
        t.from.as_str(),
        t.to.as_str(),
        normalize_edge_label(t.formatted_label().as_deref()),
      )
    }),
    out,
  );
  let mut connected: HashSet<&str> = HashSet::new();
  let mut out_degree: HashMap<&str, usize> = HashMap::new();
  for tr in &state.transitions {
    connected.insert(tr.from.as_str());
    connected.insert(tr.to.as_str());
    *out_degree.entry(tr.from.as_str()).or_insert(0) += 1;
  }
  for s in &state.states {
    if s.kind == StateKind::Choice {
      let deg = out_degree.get(s.id.as_str()).copied().unwrap_or(0);
      if deg < 2 {
        out.push(Diagnostic::warning(
          DiagnosticCode::IncompleteDecision,
          Some(s.id.clone()),
          format!(
            "Choice state '{}' has only {deg} outgoing transition(s) (expected >= 2)",
            s.id
          ),
          "Add at least 2 guarded outgoing transitions from this choice state, or change `kind` to `normal`.",
        ));
      }
    }
  }
  let all_nodes: Vec<&str> = state.states.iter().map(|s| s.id.as_str()).collect();
  emit_disconnected_warnings(&all_nodes, &connected, out)
}

fn check_semantic_c4(c4: &C4Diagram, out: &mut Vec<Diagnostic>) -> Vec<String> {
  check_duplicate_edges_generic(
    c4.relations.iter().map(|r| {
      (
        r.id.as_deref(),
        r.from.as_str(),
        r.to.as_str(),
        normalize_edge_label(r.formatted_label().as_deref()),
      )
    }),
    out,
  );
  let mut connected: HashSet<&str> = HashSet::new();
  for rel in &c4.relations {
    connected.insert(rel.from.as_str());
    connected.insert(rel.to.as_str());
  }
  let all_nodes: Vec<&str> = c4.elements.iter().map(|e| e.id.as_str()).collect();
  emit_disconnected_warnings(&all_nodes, &connected, out)
}

fn check_semantic_sequence(seq: &SequenceDiagram, out: &mut Vec<Diagnostic>) -> Vec<String> {
  let mut active: HashSet<&str> = HashSet::new();
  collect_seq_message_participants(&seq.events, &mut active);

  let mut unused = Vec::new();
  for p in &seq.participants {
    if !p.id.trim().is_empty() && !active.contains(p.id.as_str()) {
      unused.push(p.id.clone());
      out.push(Diagnostic::warning(
        DiagnosticCode::UnusedParticipant,
        Some(p.id.clone()),
        format!(
          "Sequence participant '{}' does not send or receive any messages",
          p.id
        ),
        format!(
          "Add message(s) involving '{}' in `diagram.events` or remove the unused participant.",
          p.id
        ),
      ));
    }
  }
  unused
}

fn collect_seq_message_participants<'a>(events: &'a [SeqEvent], active: &mut HashSet<&'a str>) {
  for event in events {
    match event {
      SeqEvent::Message(msg) => {
        active.insert(msg.from.as_str());
        active.insert(msg.to.as_str());
      }
      SeqEvent::Group(group) => {
        collect_seq_message_participants(&group.events, active);
        for branch in &group.else_branches {
          collect_seq_message_participants(&branch.events, active);
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
}

/// Builds a compact deterministic topology summary for AI self-verification.
pub(super) fn build_validation_summary(
  doc: &Document,
  disconnected_ids: &[String],
) -> ValidationSummary {
  let mut groups: Vec<SummaryGroup> = Vec::new();
  let mut node_ids: Vec<String> = Vec::new();

  let main_path: Vec<String> = match &doc.diagram {
    Diagram::Arch(arch) => {
      for layer in &arch.layers {
        let ids: Vec<String> = layer.nodes.iter().map(|n| n.id.clone()).collect();
        node_ids.extend(ids.iter().cloned());
        groups.push(SummaryGroup {
          id: layer.id.clone(),
          label: layer.name.replace('\n', " "),
          node_ids: ids,
        });
      }
      let mut main_edges: Vec<(Option<u8>, usize, &str, &str)> = arch
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| e.kind == EdgeKind::Main || e.step.is_some())
        .map(|(i, e)| (e.step, i, e.from.as_str(), e.to.as_str()))
        .collect();
      main_edges.sort_by_key(|&(step, idx, _, _)| (step.unwrap_or(u8::MAX), idx));
      let all_edges: Vec<(&str, &str)> = arch
        .edges
        .iter()
        .map(|e| (e.from.as_str(), e.to.as_str()))
        .collect();
      let preferred: Vec<(&str, &str)> =
        main_edges.into_iter().map(|(_, _, f, t)| (f, t)).collect();
      derive_graph_main_path(&node_ids, &preferred, &all_edges)
    }
    Diagram::Flowchart(flow) => {
      for n in &flow.nodes {
        node_ids.push(n.id.clone());
      }
      for g in &flow.groups {
        let ids: Vec<String> = flow
          .nodes
          .iter()
          .filter(|n| n.group.as_deref() == Some(g.id.as_str()))
          .map(|n| n.id.clone())
          .collect();
        groups.push(SummaryGroup {
          id: g.id.clone(),
          label: g.title.clone(),
          node_ids: ids,
        });
      }
      let preferred: Vec<(&str, &str)> = flow
        .edges
        .iter()
        .filter(|e| e.kind == EdgeKind::Main)
        .map(|e| (e.from.as_str(), e.to.as_str()))
        .collect();
      let all_edges: Vec<(&str, &str)> = flow
        .edges
        .iter()
        .map(|e| (e.from.as_str(), e.to.as_str()))
        .collect();
      derive_graph_main_path(&node_ids, &preferred, &all_edges)
    }
    Diagram::Class(class) => {
      for c in &class.classes {
        node_ids.push(c.id.clone());
      }
      for p in &class.packages {
        let ids: Vec<String> = class
          .classes
          .iter()
          .filter(|c| c.package.as_deref() == Some(p.id.as_str()))
          .map(|c| c.id.clone())
          .collect();
        groups.push(SummaryGroup {
          id: p.id.clone(),
          label: p.title.clone(),
          node_ids: ids,
        });
      }
      let all_edges: Vec<(&str, &str)> = class
        .relations
        .iter()
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
      derive_graph_main_path(&node_ids, &[], &all_edges)
    }
    Diagram::Er(er) => {
      for e in &er.entities {
        node_ids.push(e.id.clone());
      }
      for g in &er.groups {
        let ids: Vec<String> = er
          .entities
          .iter()
          .filter(|e| e.group.as_deref() == Some(g.id.as_str()))
          .map(|e| e.id.clone())
          .collect();
        groups.push(SummaryGroup {
          id: g.id.clone(),
          label: g.title.clone(),
          node_ids: ids,
        });
      }
      let all_edges: Vec<(&str, &str)> = er
        .relations
        .iter()
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
      derive_graph_main_path(&node_ids, &[], &all_edges)
    }
    Diagram::State(state) => {
      for s in &state.states {
        node_ids.push(s.id.clone());
      }
      for r in &state.regions {
        let ids: Vec<String> = state
          .states
          .iter()
          .filter(|s| s.region.as_deref() == Some(r.id.as_str()))
          .map(|s| s.id.clone())
          .collect();
        groups.push(SummaryGroup {
          id: r.id.clone(),
          label: r.title.clone(),
          node_ids: ids,
        });
      }
      let preferred: Vec<(&str, &str)> = state
        .transitions
        .iter()
        .filter(|t| t.kind == EdgeKind::Main)
        .map(|t| (t.from.as_str(), t.to.as_str()))
        .collect();
      let all_edges: Vec<(&str, &str)> = state
        .transitions
        .iter()
        .map(|t| (t.from.as_str(), t.to.as_str()))
        .collect();
      derive_graph_main_path(&node_ids, &preferred, &all_edges)
    }
    Diagram::C4(c4) => {
      for el in &c4.elements {
        node_ids.push(el.id.clone());
      }
      for b in &c4.boundaries {
        let ids: Vec<String> = c4
          .elements
          .iter()
          .filter(|el| el.boundary.as_deref() == Some(b.id.as_str()))
          .map(|el| el.id.clone())
          .collect();
        groups.push(SummaryGroup {
          id: b.id.clone(),
          label: b.title.clone(),
          node_ids: ids,
        });
      }
      let preferred: Vec<(&str, &str)> = c4
        .relations
        .iter()
        .filter(|r| r.kind == EdgeKind::Main)
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
      let all_edges: Vec<(&str, &str)> = c4
        .relations
        .iter()
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
      derive_graph_main_path(&node_ids, &preferred, &all_edges)
    }
    Diagram::Sequence(seq) => {
      for p in &seq.participants {
        node_ids.push(p.id.clone());
      }
      let mut seq_chain = Vec::new();
      collect_seq_flow_chain(&seq.events, &mut seq_chain, 32);
      seq_chain
    }
    Diagram::Mindmap(mm) => {
      collect_mindmap_ordered_ids(&mm.root, &mut node_ids);
      let mut path = vec![mm.root.id.clone()];
      for branch in &mm.root.children {
        let mut branch_ids = Vec::new();
        collect_mindmap_ordered_ids(branch, &mut branch_ids);
        groups.push(SummaryGroup {
          id: branch.id.clone(),
          label: branch.title.clone(),
          node_ids: branch_ids,
        });
        path.push(branch.id.clone());
      }
      path
    }
    Diagram::Gantt(gantt) => {
      for t in &gantt.tasks {
        node_ids.push(t.id.clone());
      }
      for sec in &gantt.sections {
        let ids: Vec<String> = gantt
          .tasks
          .iter()
          .filter(|t| t.section.as_deref() == Some(sec.id.as_str()))
          .map(|t| t.id.clone())
          .collect();
        groups.push(SummaryGroup {
          id: sec.id.clone(),
          label: sec.title.clone(),
          node_ids: ids,
        });
      }
      let deps = gantt.effective_dependencies();
      let all_edges: Vec<(&str, &str)> = deps
        .iter()
        .map(|d| (d.from.as_str(), d.to.as_str()))
        .collect();
      derive_graph_main_path(&node_ids, &[], &all_edges)
    }
  };

  ValidationSummary {
    kind: doc.kind().as_str().to_owned(),
    title: doc.meta.title.clone(),
    groups,
    node_ids,
    disconnected_node_ids: disconnected_ids.to_vec(),
    main_path,
  }
}

fn collect_mindmap_ordered_ids(node: &MindmapNode, out: &mut Vec<String>) {
  out.push(node.id.clone());
  for child in &node.children {
    collect_mindmap_ordered_ids(child, out);
  }
}

fn collect_seq_flow_chain(events: &[SeqEvent], out: &mut Vec<String>, limit: usize) {
  for event in events {
    if out.len() >= limit {
      return;
    }
    match event {
      SeqEvent::Message(msg) => {
        if out.last().map(String::as_str) != Some(msg.from.as_str()) {
          out.push(msg.from.clone());
        }
        if out.len() < limit && out.last().map(String::as_str) != Some(msg.to.as_str()) {
          out.push(msg.to.clone());
        }
      }
      SeqEvent::Group(group) => {
        collect_seq_flow_chain(&group.events, out, limit);
        for branch in &group.else_branches {
          collect_seq_flow_chain(&branch.events, out, limit);
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
}

/// Computes a bounded deterministic primary path (preferring `main`-marked edges when present,
/// falling back to the longest simple path from source nodes).
fn derive_graph_main_path(
  node_ids: &[String],
  preferred_edges: &[(&str, &str)],
  all_edges: &[(&str, &str)],
) -> Vec<String> {
  let edges = if !preferred_edges.is_empty() {
    preferred_edges
  } else {
    all_edges
  };
  if edges.is_empty() {
    return Vec::new();
  }

  let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
  let mut in_deg: HashMap<&str, usize> = HashMap::new();
  let mut endpoints_order: Vec<&str> = Vec::new();
  let mut seen_ep: HashSet<&str> = HashSet::new();

  for &(from, to) in edges {
    if from == to {
      continue;
    }
    if seen_ep.insert(from) {
      endpoints_order.push(from);
    }
    if seen_ep.insert(to) {
      endpoints_order.push(to);
    }
    let list = adj.entry(from).or_default();
    if !list.contains(&to) {
      list.push(to);
      *in_deg.entry(to).or_insert(0) += 1;
    }
  }

  if endpoints_order.is_empty() {
    return Vec::new();
  }

  let mut roots: Vec<&str> = node_ids
    .iter()
    .map(String::as_str)
    .filter(|id| adj.contains_key(id) && in_deg.get(id).copied().unwrap_or(0) == 0)
    .collect();
  if roots.is_empty() {
    roots.extend(
      endpoints_order
        .iter()
        .copied()
        .filter(|id| in_deg.get(id).copied().unwrap_or(0) == 0),
    );
  }
  if roots.is_empty() {
    roots.push(endpoints_order[0]);
  }

  const MAX_DEPTH: usize = 32;
  const MAX_VISITS: usize = 2048;

  let mut best: Vec<&str> = Vec::new();
  let mut cur: Vec<&str> = Vec::new();
  let mut in_path: HashSet<&str> = HashSet::new();
  let mut visits = 0usize;

  for &root in roots.iter().take(16) {
    if visits >= MAX_VISITS {
      break;
    }
    cur.clear();
    in_path.clear();
    dfs_longest_path(
      root,
      &adj,
      &mut cur,
      &mut in_path,
      &mut best,
      &mut visits,
      MAX_DEPTH,
      MAX_VISITS,
    );
  }

  best.into_iter().map(ToOwned::to_owned).collect()
}

#[allow(clippy::too_many_arguments)]
fn dfs_longest_path<'a>(
  node: &'a str,
  adj: &HashMap<&'a str, Vec<&'a str>>,
  cur: &mut Vec<&'a str>,
  in_path: &mut HashSet<&'a str>,
  best: &mut Vec<&'a str>,
  visits: &mut usize,
  max_depth: usize,
  max_visits: usize,
) {
  if *visits >= max_visits || cur.len() >= max_depth {
    return;
  }
  *visits += 1;
  cur.push(node);
  in_path.insert(node);
  if cur.len() > best.len() {
    best.clone_from(cur);
  }
  if let Some(neighbors) = adj.get(node) {
    for &next in neighbors {
      if *visits >= max_visits {
        break;
      }
      if !in_path.contains(next) {
        dfs_longest_path(next, adj, cur, in_path, best, visits, max_depth, max_visits);
      }
    }
  }
  in_path.remove(node);
  cur.pop();
}

fn collect_mindmap_texts(node: &MindmapNode, out: &mut Vec<(Option<String>, String)>) {
  out.push((Some(node.id.clone()), node.title.clone()));
  if let Some(note) = &node.note {
    out.push((Some(node.id.clone()), note.clone()));
  }
  if let Some(badge) = &node.badge {
    out.push((Some(node.id.clone()), badge.clone()));
  }
  for child in &node.children {
    collect_mindmap_texts(child, out);
  }
}

fn collect_seq_texts(events: &[SeqEvent], out: &mut Vec<(Option<String>, String)>) {
  for event in events {
    match event {
      SeqEvent::Message(msg) => {
        let tid = msg
          .id
          .clone()
          .or_else(|| Some(format!("{}->{}", msg.from, msg.to)));
        out.push((tid, msg.label.clone()));
      }
      SeqEvent::Group(g) => {
        out.push((g.id.clone(), g.label.clone()));
        collect_seq_texts(&g.events, out);
        for b in &g.else_branches {
          out.push((g.id.clone(), b.label.clone()));
          collect_seq_texts(&b.events, out);
        }
      }
      SeqEvent::Note(n) => {
        out.push((n.over.first().cloned(), n.text.clone()));
      }
      SeqEvent::Divider(d) => {
        out.push((None, d.label.clone()));
      }
    }
  }
}
