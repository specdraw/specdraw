//! Interactive editing operations on [`StudioWorkspace`], split along real change boundaries:
//! - `selection`: selection, multi-select, drag/move, alignment, distribution & node overrides
//! - `rename`: title/entity text lookup, renaming, and cascading deletion
//! - `node`: node authoring, auto-layout, duplication, and diagram-specific node semantics
//! - `edge`: edge authoring, connecting, inserting on edge, reconnecting, reversing & disconnecting
//! - `diagram`: diagram-level layout/axis settings and one-click atomic Auto-Fix

mod diagram;
mod edge;
mod node;
mod rename;
mod selection;

use super::*;
pub(super) use crate::state::edge_style::is_empty_edge_override;

pub(super) fn normalize_entity_target(sel: &EntitySelection) -> (&str, EntityKind) {
  if let Some(layer_id) = sel.id.strip_prefix("__sidebar:") {
    return (layer_id, EntityKind::Layer);
  }
  let clean = sel.id.strip_suffix("_footer").unwrap_or(sel.id.as_str());
  (clean, sel.kind)
}

pub(super) fn find_mindmap_node<'a>(node: &'a MindmapNode, id: &str) -> Option<&'a MindmapNode> {
  if node.id == id {
    return Some(node);
  }
  for child in &node.children {
    if let Some(found) = find_mindmap_node(child, id) {
      return Some(found);
    }
  }
  None
}

pub(super) fn find_mindmap_node_mut<'a>(
  node: &'a mut MindmapNode,
  id: &str,
) -> Option<&'a mut MindmapNode> {
  if node.id == id {
    return Some(node);
  }
  for child in &mut node.children {
    if let Some(found) = find_mindmap_node_mut(child, id) {
      return Some(found);
    }
  }
  None
}

pub(super) fn collect_mindmap_ids(node: &MindmapNode, out: &mut HashSet<String>) {
  out.insert(node.id.clone());
  for child in &node.children {
    collect_mindmap_ids(child, out);
  }
}

pub(super) fn remove_mindmap_subtree(
  parent: &mut MindmapNode,
  target_id: &str,
  removed_ids: &mut HashSet<String>,
) -> bool {
  if let Some(pos) = parent.children.iter().position(|c| c.id == target_id) {
    let removed = parent.children.remove(pos);
    collect_mindmap_ids(&removed, removed_ids);
    return true;
  }
  for child in &mut parent.children {
    if remove_mindmap_subtree(child, target_id, removed_ids) {
      return true;
    }
  }
  false
}

pub(super) fn find_edge_index_by_key<T>(
  items: &[T],
  target_key: &str,
  extract: impl Fn(&T) -> (Option<&str>, &str, &str),
) -> Option<usize> {
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  for (idx, item) in items.iter().enumerate() {
    let (id, from, to) = extract(item);
    let occ = if id.is_some() {
      0
    } else {
      let count = pair_counts
        .entry((from.to_owned(), to.to_owned()))
        .or_insert(0);
      let cur = *count;
      *count += 1;
      cur
    };
    if deterministic_edge_key(id, from, to, occ) == target_key {
      return Some(idx);
    }
  }
  None
}

pub(super) fn compute_edge_key_at<T>(
  items: &[T],
  target_idx: usize,
  extract: impl Fn(&T) -> (Option<&str>, &str, &str),
) -> String {
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  for (idx, item) in items.iter().enumerate() {
    let (id, from, to) = extract(item);
    let occ = if id.is_some() {
      0
    } else {
      let count = pair_counts
        .entry((from.to_owned(), to.to_owned()))
        .or_insert(0);
      let cur = *count;
      *count += 1;
      cur
    };
    if idx == target_idx {
      return deterministic_edge_key(id, from, to, occ);
    }
  }
  String::new()
}

pub(super) fn opposite_side(side: Side) -> Side {
  match side {
    Side::Top => Side::Bottom,
    Side::Bottom => Side::Top,
    Side::Left => Side::Right,
    Side::Right => Side::Left,
  }
}

pub(super) fn split_seq_message_by_key(
  events: &mut Vec<SeqEvent>,
  target_key: &str,
  mid_participant: &str,
  id1: &str,
  id2: &str,
  pair_counts: &mut HashMap<(String, String), usize>,
) -> bool {
  let mut replaced = false;
  let mut next = Vec::with_capacity(events.len() + 1);
  for ev in events.drain(..) {
    match ev {
      SeqEvent::Message(m) if !replaced => {
        let occ = if m.id.is_some() {
          0
        } else {
          let count = pair_counts
            .entry((m.from.clone(), m.to.clone()))
            .or_insert(0);
          let cur = *count;
          *count += 1;
          cur
        };
        if deterministic_edge_key(m.id.as_deref(), &m.from, &m.to, occ) == target_key {
          let first = SeqMessage {
            id: Some(id1.to_owned()),
            from: m.from,
            to: mid_participant.to_owned(),
            label: m.label,
            kind: m.kind,
            activate: m.activate,
            deactivate: false,
            tone: m.tone,
            color: m.color.clone(),
            animated: m.animated,
            line_style: m.line_style,
            start_marker: m.start_marker,
            end_marker: None,
          };
          let second = SeqMessage {
            id: Some(id2.to_owned()),
            from: mid_participant.to_owned(),
            to: m.to,
            label: "forward()".to_owned(),
            kind: m.kind,
            activate: false,
            deactivate: m.deactivate,
            tone: m.tone,
            color: m.color,
            animated: m.animated,
            line_style: m.line_style,
            start_marker: None,
            end_marker: m.end_marker,
          };
          next.push(SeqEvent::Message(first));
          next.push(SeqEvent::Message(second));
          replaced = true;
        } else {
          next.push(SeqEvent::Message(m));
        }
      }
      SeqEvent::Group(mut g) if !replaced => {
        if split_seq_message_by_key(
          &mut g.events,
          target_key,
          mid_participant,
          id1,
          id2,
          pair_counts,
        ) {
          replaced = true;
        }
        for b in &mut g.else_branches {
          if !replaced
            && split_seq_message_by_key(
              &mut b.events,
              target_key,
              mid_participant,
              id1,
              id2,
              pair_counts,
            )
          {
            replaced = true;
          }
        }
        next.push(SeqEvent::Group(g));
      }
      other => next.push(other),
    }
  }
  *events = next;
  replaced
}

pub(super) fn collect_seq_incident_edges(
  events: &[SeqEvent],
  node_id: &str,
  label_map: &HashMap<String, String>,
  pair_counts: &mut HashMap<(String, String), usize>,
  out: &mut Vec<IncidentEdgeInfo>,
) {
  for ev in events {
    match ev {
      SeqEvent::Message(m) => {
        let occ = if m.id.is_some() {
          0
        } else {
          let count = pair_counts
            .entry((m.from.clone(), m.to.clone()))
            .or_insert(0);
          let cur = *count;
          *count += 1;
          cur
        };
        let key = deterministic_edge_key(m.id.as_deref(), &m.from, &m.to, occ);
        if m.from == node_id || m.to == node_id {
          let outgoing = m.from == node_id;
          let other_id = if outgoing { &m.to } else { &m.from }.clone();
          let other_label = label_map
            .get(&other_id)
            .cloned()
            .unwrap_or_else(|| other_id.clone());
          out.push(IncidentEdgeInfo {
            key,
            from_id: m.from.clone(),
            to_id: m.to.clone(),
            other_id,
            other_label,
            outgoing,
            label: (!m.label.trim().is_empty()).then(|| m.label.clone()),
          });
        }
      }
      SeqEvent::Group(g) => {
        collect_seq_incident_edges(&g.events, node_id, label_map, pair_counts, out);
        for b in &g.else_branches {
          collect_seq_incident_edges(&b.events, node_id, label_map, pair_counts, out);
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
}

pub(super) fn prune_seq_messages_for_participant(
  events: &mut Vec<SeqEvent>,
  participant_id: &str,
) -> usize {
  let mut removed = 0usize;
  let mut kept = Vec::with_capacity(events.len());
  for ev in events.drain(..) {
    match ev {
      SeqEvent::Message(m) => {
        if m.from == participant_id || m.to == participant_id {
          removed += 1;
        } else {
          kept.push(SeqEvent::Message(m));
        }
      }
      SeqEvent::Group(mut g) => {
        removed += prune_seq_messages_for_participant(&mut g.events, participant_id);
        for b in &mut g.else_branches {
          removed += prune_seq_messages_for_participant(&mut b.events, participant_id);
        }
        g.else_branches.retain(|b| !b.events.is_empty());
        if !g.events.is_empty() || !g.else_branches.is_empty() {
          kept.push(SeqEvent::Group(g));
        }
      }
      other => kept.push(other),
    }
  }
  *events = kept;
  removed
}

pub(super) fn remove_edge_by_key<T>(
  items: &mut Vec<T>,
  target_key: &str,
  extract: impl Fn(&T) -> (Option<&str>, &str, &str),
) -> bool {
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  let mut target_idx = None;
  for (idx, item) in items.iter().enumerate() {
    let (id, from, to) = extract(item);
    let occ = {
      let count = pair_counts
        .entry((from.to_owned(), to.to_owned()))
        .or_insert(0);
      let cur = *count;
      *count += 1;
      cur
    };
    if deterministic_edge_key(id, from, to, occ) == target_key {
      target_idx = Some(idx);
      break;
    }
  }
  if let Some(idx) = target_idx {
    items.remove(idx);
    true
  } else {
    false
  }
}

pub(super) fn prune_seq_events_for_participant(
  events: &mut Vec<SeqEvent>,
  participant_id: &str,
) -> usize {
  let mut removed_msgs = 0usize;
  let mut kept = Vec::with_capacity(events.len());
  for ev in events.drain(..) {
    match ev {
      SeqEvent::Message(m) => {
        if m.from == participant_id || m.to == participant_id {
          removed_msgs += 1;
        } else {
          kept.push(SeqEvent::Message(m));
        }
      }
      SeqEvent::Note(mut n) => {
        n.over.retain(|p| p != participant_id);
        if !n.over.is_empty() {
          kept.push(SeqEvent::Note(n));
        }
      }
      SeqEvent::Group(mut g) => {
        removed_msgs += prune_seq_events_for_participant(&mut g.events, participant_id);
        for b in &mut g.else_branches {
          removed_msgs += prune_seq_events_for_participant(&mut b.events, participant_id);
        }
        g.else_branches.retain(|b| !b.events.is_empty());
        if !g.events.is_empty() || !g.else_branches.is_empty() {
          kept.push(SeqEvent::Group(g));
        }
      }
      SeqEvent::Divider(d) => kept.push(SeqEvent::Divider(d)),
    }
  }
  *events = kept;
  removed_msgs
}

pub(super) fn remove_seq_message_by_key(
  events: &mut Vec<SeqEvent>,
  target_key: &str,
  pair_counts: &mut HashMap<(String, String), usize>,
) -> bool {
  let mut removed = false;
  let mut kept = Vec::with_capacity(events.len());
  for ev in events.drain(..) {
    match ev {
      SeqEvent::Message(m) => {
        if !removed {
          let occ = if m.id.is_some() {
            0
          } else {
            let count = pair_counts
              .entry((m.from.clone(), m.to.clone()))
              .or_insert(0);
            let cur = *count;
            *count += 1;
            cur
          };
          if deterministic_edge_key(m.id.as_deref(), &m.from, &m.to, occ) == target_key {
            removed = true;
            continue;
          }
        }
        kept.push(SeqEvent::Message(m));
      }
      SeqEvent::Group(mut g) => {
        if !removed && remove_seq_message_by_key(&mut g.events, target_key, pair_counts) {
          removed = true;
        }
        for b in &mut g.else_branches {
          if !removed && remove_seq_message_by_key(&mut b.events, target_key, pair_counts) {
            removed = true;
          }
        }
        g.else_branches.retain(|b| !b.events.is_empty());
        if !g.events.is_empty() || !g.else_branches.is_empty() {
          kept.push(SeqEvent::Group(g));
        }
      }
      other => kept.push(other),
    }
  }
  *events = kept;
  removed
}

pub(super) fn find_edge_by_key<'a, T>(
  items: &'a [T],
  target_key: &str,
  extract: impl Fn(&T) -> (Option<&str>, &str, &str),
) -> Option<&'a T> {
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  for item in items {
    let (id, from, to) = extract(item);
    let occ = {
      let count = pair_counts
        .entry((from.to_owned(), to.to_owned()))
        .or_insert(0);
      let cur = *count;
      *count += 1;
      cur
    };
    if deterministic_edge_key(id, from, to, occ) == target_key {
      return Some(item);
    }
  }
  None
}

pub(super) fn find_edge_by_key_mut<'a, T>(
  items: &'a mut [T],
  target_key: &str,
  extract: impl Fn(&T) -> (Option<&str>, &str, &str),
) -> Option<&'a mut T> {
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  for item in items {
    let key = {
      let (id, from, to) = extract(item);
      let occ = {
        let count = pair_counts
          .entry((from.to_owned(), to.to_owned()))
          .or_insert(0);
        let cur = *count;
        *count += 1;
        cur
      };
      deterministic_edge_key(id, from, to, occ)
    };
    if key == target_key {
      return Some(item);
    }
  }
  None
}

pub(super) fn find_seq_message<'a>(
  events: &'a [SeqEvent],
  target_key: &str,
  pair_counts: &mut HashMap<(&'a str, &'a str), usize>,
) -> Option<&'a specdraw_core::ir::SeqMessage> {
  for ev in events {
    match ev {
      SeqEvent::Message(m) => {
        let occ = if m.id.is_some() {
          0
        } else {
          let count = pair_counts
            .entry((m.from.as_str(), m.to.as_str()))
            .or_insert(0);
          let cur = *count;
          *count += 1;
          cur
        };
        if deterministic_edge_key(m.id.as_deref(), &m.from, &m.to, occ) == target_key {
          return Some(m);
        }
      }
      SeqEvent::Group(g) => {
        if let Some(found) = find_seq_message(&g.events, target_key, pair_counts) {
          return Some(found);
        }
        for b in &g.else_branches {
          if let Some(found) = find_seq_message(&b.events, target_key, pair_counts) {
            return Some(found);
          }
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
  None
}

pub(super) fn find_seq_message_mut<'a>(
  events: &'a mut [SeqEvent],
  target_key: &str,
  pair_counts: &mut HashMap<(String, String), usize>,
) -> Option<&'a mut specdraw_core::ir::SeqMessage> {
  for ev in events {
    match ev {
      SeqEvent::Message(m) => {
        let occ = if m.id.is_some() {
          0
        } else {
          let count = pair_counts
            .entry((m.from.clone(), m.to.clone()))
            .or_insert(0);
          let cur = *count;
          *count += 1;
          cur
        };
        if deterministic_edge_key(m.id.as_deref(), &m.from, &m.to, occ) == target_key {
          return Some(m);
        }
      }
      SeqEvent::Group(g) => {
        if let Some(found) = find_seq_message_mut(&mut g.events, target_key, pair_counts) {
          return Some(found);
        }
        for b in &mut g.else_branches {
          if let Some(found) = find_seq_message_mut(&mut b.events, target_key, pair_counts) {
            return Some(found);
          }
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
  None
}

pub(super) fn is_empty_node_override(ov: &NodeOverride) -> bool {
  ov.x.is_none()
    && ov.y.is_none()
    && ov.dx == 0.0
    && ov.dy == 0.0
    && ov.width.is_none()
    && ov.collapsed.is_none()
    && ov.tone.is_none()
}

pub(super) fn apply_node_delta(entry: &mut NodeOverride, dx: f64, dy: f64, is_sequence: bool) {
  if let Some(px) = entry.x {
    entry.x = Some((px + dx).round());
    entry.dx = 0.0;
  } else {
    entry.dx += dx;
  }
  if !is_sequence {
    if let Some(py) = entry.y {
      entry.y = Some((py + dy).round());
      entry.dy = 0.0;
    } else {
      entry.dy += dy;
    }
  }
}

pub(super) fn collect_all_doc_ids(doc: &Document) -> HashSet<String> {
  let mut ids = HashSet::new();
  match &doc.diagram {
    Diagram::Arch(arch) => {
      for l in &arch.layers {
        ids.insert(l.id.clone());
        for n in &l.nodes {
          ids.insert(n.id.clone());
        }
      }
      for e in &arch.edges {
        if let Some(id) = &e.id {
          ids.insert(id.clone());
        }
      }
    }
    Diagram::Mindmap(mm) => {
      collect_mindmap_ids(&mm.root, &mut ids);
      for r in &mm.relations {
        if let Some(id) = &r.id {
          ids.insert(id.clone());
        }
      }
    }
    Diagram::Sequence(seq) => {
      for p in &seq.participants {
        ids.insert(p.id.clone());
      }
      collect_seq_event_ids(&seq.events, &mut ids);
    }
    Diagram::Flowchart(flow) => {
      for g in &flow.groups {
        ids.insert(g.id.clone());
      }
      for n in &flow.nodes {
        ids.insert(n.id.clone());
      }
      for e in &flow.edges {
        if let Some(id) = &e.id {
          ids.insert(id.clone());
        }
      }
    }
    Diagram::Class(cd) => {
      for p in &cd.packages {
        ids.insert(p.id.clone());
      }
      for c in &cd.classes {
        ids.insert(c.id.clone());
      }
      for r in &cd.relations {
        if let Some(id) = &r.id {
          ids.insert(id.clone());
        }
      }
    }
    Diagram::Er(er) => {
      for g in &er.groups {
        ids.insert(g.id.clone());
      }
      for e in &er.entities {
        ids.insert(e.id.clone());
      }
      for r in &er.relations {
        if let Some(id) = &r.id {
          ids.insert(id.clone());
        }
      }
    }
    Diagram::State(sd) => {
      for r in &sd.regions {
        ids.insert(r.id.clone());
      }
      for s in &sd.states {
        ids.insert(s.id.clone());
      }
      for t in &sd.transitions {
        if let Some(id) = &t.id {
          ids.insert(id.clone());
        }
      }
    }
    Diagram::C4(c4) => {
      for b in &c4.boundaries {
        ids.insert(b.id.clone());
      }
      for el in &c4.elements {
        ids.insert(el.id.clone());
      }
      for r in &c4.relations {
        if let Some(id) = &r.id {
          ids.insert(id.clone());
        }
      }
    }
    Diagram::Gantt(gantt) => {
      for s in &gantt.sections {
        ids.insert(s.id.clone());
      }
      for t in &gantt.tasks {
        ids.insert(t.id.clone());
      }
      for d in &gantt.dependencies {
        if let Some(id) = &d.id {
          ids.insert(id.clone());
        }
      }
    }
  }
  ids
}

/// Finds a mutable explicit `GanttDependency` matching `key`, promoting an implicit
/// `task.after` link into an explicit `GanttDependency` with identical deterministic key.
pub(super) fn upsert_gantt_dep_mut<'a>(
  gantt: &'a mut specdraw_core::ir::GanttDiagram,
  key: &str,
) -> Option<&'a mut GanttDependency> {
  let eff = gantt
    .effective_dependencies()
    .into_iter()
    .find(|d| d.key == key)?;
  let idx = match eff.explicit_index {
    Some(i) => i,
    None => {
      gantt.dependencies.push(GanttDependency {
        id: None,
        from: eff.from,
        to: eff.to,
        label: eff.label,
        kind: eff.kind,
        tone: eff.tone,
        color: eff.color,
        animated: eff.animated,
        line_style: eff.line_style,
        start_marker: eff.start_marker,
        end_marker: eff.end_marker,
      });
      gantt.dependencies.len() - 1
    }
  };
  gantt.dependencies.get_mut(idx)
}

pub(super) fn collect_mindmap_node_options(node: &MindmapNode, out: &mut Vec<(String, String)>) {
  out.push((node.id.clone(), node.title.clone()));
  for c in &node.children {
    collect_mindmap_node_options(c, out);
  }
}

pub(super) fn collect_seq_event_ids(events: &[SeqEvent], out: &mut HashSet<String>) {
  for ev in events {
    match ev {
      SeqEvent::Message(m) => {
        if let Some(id) = &m.id {
          out.insert(id.clone());
        }
      }
      SeqEvent::Group(g) => {
        if let Some(id) = &g.id {
          out.insert(id.clone());
        }
        collect_seq_event_ids(&g.events, out);
        for br in &g.else_branches {
          collect_seq_event_ids(&br.events, out);
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
}

pub(super) fn next_unique_id(doc: &Document, prefix: &str) -> (String, usize) {
  let existing = collect_all_doc_ids(doc);
  let mut idx = 1usize;
  loop {
    let candidate = format!("{prefix}_{idx}");
    if !existing.contains(&candidate) {
      return (candidate, idx);
    }
    idx += 1;
  }
}

pub(super) fn next_arch_slot(layer: &ArchLayer) -> (u8, Option<f32>, Option<f32>) {
  let max_row = layer.nodes.iter().map(|n| n.row).max().unwrap_or(0);
  let row_nodes: Vec<&ArchNode> = layer.nodes.iter().filter(|n| n.row == max_row).collect();
  if row_nodes.is_empty() {
    return (0, None, None);
  }
  let any_explicit = row_nodes
    .iter()
    .any(|n| n.col.is_some() || n.span.is_some());
  if any_explicit {
    let rightmost = row_nodes
      .iter()
      .map(|n| n.col.unwrap_or(0.0) + n.span.unwrap_or(3.0))
      .fold(0.0_f32, f32::max);
    if rightmost <= 8.0 {
      (max_row, Some(rightmost), Some((12.0 - rightmost).min(4.0)))
    } else {
      (max_row.saturating_add(1), None, None)
    }
  } else if row_nodes.len() < 3 {
    (max_row, None, None)
  } else {
    (max_row.saturating_add(1), None, None)
  }
}

pub(super) fn append_mindmap_child(
  node: &mut MindmapNode,
  target_id: &str,
  child: MindmapNode,
) -> bool {
  if node.id == target_id {
    node.collapsed = false;
    node.children.push(child);
    return true;
  }
  for c in &mut node.children {
    if append_mindmap_child(c, target_id, child.clone()) {
      return true;
    }
  }
  false
}

pub(super) fn duplicate_mindmap_sibling(
  parent: &mut MindmapNode,
  target_id: &str,
  new_id: &str,
) -> bool {
  if let Some(idx) = parent.children.iter().position(|c| c.id == target_id) {
    let orig = &parent.children[idx];
    let copy = MindmapNode {
      id: new_id.to_owned(),
      title: format!("{} Copy", orig.title),
      note: orig.note.clone(),
      badge: orig.badge.clone(),
      tone: orig.tone,
      side: orig.side,
      collapsed: false,
      children: Vec::new(),
    };
    parent.children.insert(idx + 1, copy);
    return true;
  }
  for c in &mut parent.children {
    if duplicate_mindmap_sibling(c, target_id, new_id) {
      return true;
    }
  }
  false
}
