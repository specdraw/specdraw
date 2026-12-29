//! Per-diagram structural validation across all 9 SpecDraw IR v1.0 kinds
//! plus directed cycle detection for nested containers and Gantt dependencies.

use std::collections::{HashMap, HashSet};

use crate::diagnostics::{Diagnostic, DiagnosticCode};
use crate::ir::gantt_time::{CivilDate, parse_duration_days};
use crate::ir::{
  ArchDiagram, C4Diagram, ClassDiagram, ErDiagram, FlowchartDiagram, GanttDiagram, MindmapDiagram,
  MindmapNode, SeqEvent, SequenceDiagram, StateDiagram,
};
use crate::render::icons::CustomIconRegistry;

use super::{MAX_HEIGHT_WEIGHT, validate_optional_hex_color, validate_optional_icon};

pub(super) fn validate_arch(
  arch: &ArchDiagram,
  custom_icons: &CustomIconRegistry,
  out: &mut Vec<Diagnostic>,
) -> (usize, usize) {
  if arch.layers.is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::EmptyDiagram,
      None,
      "Architecture diagram must contain at least one layer",
      "Add one or more entries to `diagram.layers`.",
    ));
    return (0, arch.edges.len());
  }

  let mut layer_ids = HashSet::new();
  let mut node_ids = HashSet::new();
  let mut edge_ids = HashSet::new();
  let mut node_count = 0usize;

  for layer in &arch.layers {
    if layer.id.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        "Architecture layer `id` must not be empty",
        "Assign a unique non-empty snake_case `id` to every layer.",
      ));
    } else if !layer_ids.insert(layer.id.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(layer.id.clone()),
        format!("Duplicate layer id '{}'", layer.id),
        "Rename one of the duplicate layers so every layer id is unique.",
      ));
    }

    if !layer.height_weight.is_finite()
      || layer.height_weight <= 0.0
      || layer.height_weight > MAX_HEIGHT_WEIGHT
    {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(layer.id.clone()),
        format!(
          "Layer '{}' has invalid height_weight {} (expected (0..={MAX_HEIGHT_WEIGHT:.0}])",
          layer.id, layer.height_weight
        ),
        format!(
          "Use a finite positive `height_weight` up to {MAX_HEIGHT_WEIGHT:.0} (default 1.0)."
        ),
      ));
    }

    if layer.nodes.is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::EmptyDiagram,
        Some(layer.id.clone()),
        format!("Layer '{}' contains no nodes", layer.id),
        "Add at least one node to the layer or remove the empty layer.",
      ));
    }

    for node in &layer.nodes {
      node_count += 1;
      if node.id.trim().is_empty() {
        out.push(Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          Some(layer.id.clone()),
          "Architecture node `id` must not be empty",
          "Assign a unique non-empty `id` to every node.",
        ));
      } else if !node_ids.insert(node.id.as_str()) {
        out.push(Diagnostic::error(
          DiagnosticCode::DuplicateId,
          Some(node.id.clone()),
          format!("Duplicate node id '{}'", node.id),
          "Ensure every node id across all layers is globally unique.",
        ));
      }

      if let Some(col) = node.col
        && (!col.is_finite() || !(0.0..=12.0).contains(&col))
      {
        out.push(Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          Some(node.id.clone()),
          format!("Node '{}' has col {} outside 0.0..=12.0", node.id, col),
          "Keep `col` within the 12-column grid (0.0..=12.0).",
        ));
      }
      if let Some(span) = node.span
        && (!span.is_finite() || span <= 0.0 || span > 12.0)
      {
        out.push(Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          Some(node.id.clone()),
          format!("Node '{}' has span {} outside (0.0..=12.0]", node.id, span),
          "Keep `span` positive and at most 12.0 (recommended 1.2..=12.0).",
        ));
      }
      if let (Some(col), Some(span)) = (node.col, node.span)
        && col.is_finite()
        && span.is_finite()
        && col + span > 12.01
      {
        out.push(Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          Some(node.id.clone()),
          format!(
            "Node '{}' exceeds 12-column grid (col {} + span {} = {:.2})",
            node.id,
            col,
            span,
            col + span
          ),
          "Reduce `col` or `span` so `col + span <= 12.0`.",
        ));
      }
      validate_optional_icon(
        Some(node.id.clone()),
        &format!("diagram.layers.{}.nodes.{}.icon", layer.id, node.id),
        node.icon.as_deref(),
        custom_icons,
        out,
      );
    }
  }

  // Validate `enclose` references and detect cycles in containment.
  let mut enclose_edges: HashMap<&str, Vec<&str>> = HashMap::new();
  for layer in &arch.layers {
    for node in &layer.nodes {
      for child_id in &node.enclose {
        if child_id == &node.id {
          out.push(Diagnostic::error(
            DiagnosticCode::GroupCycle,
            Some(node.id.clone()),
            format!("Node '{}' cannot enclose itself", node.id),
            "Remove self-reference from `enclose`.",
          ));
        } else if !node_ids.contains(child_id.as_str()) {
          out.push(Diagnostic::error(
            DiagnosticCode::UnknownRef,
            Some(node.id.clone()),
            format!("Node '{}' encloses unknown node '{}'", node.id, child_id),
            "Reference an existing node id in `enclose`.",
          ));
        } else {
          enclose_edges
            .entry(node.id.as_str())
            .or_default()
            .push(child_id.as_str());
        }
      }
    }
  }
  detect_directed_cycles(&enclose_edges, "Arch `enclose` container", out);

  // Validate arch edges.
  let is_valid_endpoint = |endpoint: &str| -> bool {
    if let Some(layer_ref) = endpoint.strip_prefix("layer:") {
      layer_ids.contains(layer_ref)
    } else {
      node_ids.contains(endpoint)
    }
  };

  for edge in &arch.edges {
    if let Some(id) = edge.id.as_deref() {
      if id.trim().is_empty() {
        out.push(Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          None,
          "Edge `id` must not be empty when specified",
          "Omit `id` or provide a unique non-empty identifier.",
        ));
      } else if !edge_ids.insert(id) {
        out.push(Diagnostic::error(
          DiagnosticCode::DuplicateId,
          Some(id.to_owned()),
          format!("Duplicate edge id '{id}'"),
          "Ensure every explicit edge `id` is unique.",
        ));
      }
    }

    let edge_target = edge
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", edge.from, edge.to)));

    if !is_valid_endpoint(&edge.from) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        edge_target.clone(),
        format!("Edge `from` references unknown target '{}'", edge.from),
        "Use an existing node id or `layer:<layer_id>`.",
      ));
    }
    if !is_valid_endpoint(&edge.to) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        edge_target.clone(),
        format!("Edge `to` references unknown target '{}'", edge.to),
        "Use an existing node id or `layer:<layer_id>`.",
      ));
    }
    if let Some(via) = edge.via.as_deref()
      && !node_ids.contains(via)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        edge_target.clone(),
        format!("Edge `via` references unknown node '{via}'"),
        "Reference an existing node id in `via` or omit it.",
      ));
    }
    if let Some(step) = edge.step
      && !(1..=20).contains(&step)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        edge_target.clone(),
        format!("Edge `step` value {step} is outside supported range 1..=20"),
        "Set `step` between 1 and 20 or omit it.",
      ));
    }
    validate_optional_hex_color(edge_target, "edge.color", edge.color.as_deref(), out);
  }

  (node_count, arch.edges.len())
}

pub(super) fn validate_mindmap(
  mindmap: &MindmapDiagram,
  out: &mut Vec<Diagnostic>,
) -> (usize, usize) {
  let mut node_ids = HashSet::new();
  let mut node_count = 0usize;

  if mindmap.root.title.trim().is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::EmptyDiagram,
      Some(mindmap.root.id.clone()),
      "Mindmap root node `title` must not be empty",
      "Provide a non-empty `title` for `diagram.root`.",
    ));
  }

  walk_mindmap_validate(&mindmap.root, &mut node_ids, &mut node_count, out);

  let mut relation_ids = HashSet::new();
  for rel in &mindmap.relations {
    if let Some(id) = rel.id.as_deref()
      && !relation_ids.insert(id)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(id.to_owned()),
        format!("Duplicate mindmap relation id '{id}'"),
        "Give each relation a unique `id` or omit `id`.",
      ));
    }
    let rel_target = rel
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", rel.from, rel.to)));
    if !node_ids.contains(rel.from.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        rel_target.clone(),
        format!("Relation `from` references unknown node '{}'", rel.from),
        "Reference an existing mindmap node id.",
      ));
    }
    if !node_ids.contains(rel.to.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        rel_target.clone(),
        format!("Relation `to` references unknown node '{}'", rel.to),
        "Reference an existing mindmap node id.",
      ));
    }
    validate_optional_hex_color(rel_target, "relation.color", rel.color.as_deref(), out);
  }

  let tree_edges = node_count.saturating_sub(1);
  (node_count, tree_edges + mindmap.relations.len())
}

fn walk_mindmap_validate<'a>(
  node: &'a MindmapNode,
  seen: &mut HashSet<&'a str>,
  count: &mut usize,
  out: &mut Vec<Diagnostic>,
) {
  *count += 1;
  if node.id.trim().is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      None,
      "Mindmap node `id` must not be empty",
      "Assign a unique non-empty `id` to every mindmap node.",
    ));
  } else if !seen.insert(node.id.as_str()) {
    out.push(Diagnostic::error(
      DiagnosticCode::DuplicateId,
      Some(node.id.clone()),
      format!("Duplicate mindmap node id '{}'", node.id),
      "Rename duplicate nodes so every mindmap node id is unique.",
    ));
  }
  for child in &node.children {
    walk_mindmap_validate(child, seen, count, out);
  }
}

pub(super) fn validate_sequence(
  seq: &SequenceDiagram,
  out: &mut Vec<Diagnostic>,
) -> (usize, usize) {
  if seq.participants.is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::EmptyDiagram,
      None,
      "Sequence diagram must define at least one participant",
      "Add participants to `diagram.participants`.",
    ));
  }
  if seq.events.is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::EmptyDiagram,
      None,
      "Sequence diagram must define at least one event",
      "Add at least one message, group, note, or divider to `diagram.events`.",
    ));
  }

  let mut participant_ids = HashSet::new();
  for p in &seq.participants {
    if p.id.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        "Sequence participant `id` must not be empty",
        "Assign a unique non-empty `id` to every participant.",
      ));
    } else if !participant_ids.insert(p.id.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(p.id.clone()),
        format!("Duplicate participant id '{}'", p.id),
        "Ensure every participant id is unique.",
      ));
    }
  }

  let mut event_ids = HashSet::new();
  let mut msg_count = 0usize;
  validate_seq_events(
    &seq.events,
    &participant_ids,
    &mut event_ids,
    &mut msg_count,
    out,
  );

  (seq.participants.len(), msg_count)
}

fn validate_seq_events<'a>(
  events: &'a [SeqEvent],
  participant_ids: &HashSet<&str>,
  event_ids: &mut HashSet<&'a str>,
  msg_count: &mut usize,
  out: &mut Vec<Diagnostic>,
) {
  for event in events {
    match event {
      SeqEvent::Message(msg) => {
        *msg_count += 1;
        if let Some(id) = msg.id.as_deref()
          && !event_ids.insert(id)
        {
          out.push(Diagnostic::error(
            DiagnosticCode::DuplicateId,
            Some(id.to_owned()),
            format!("Duplicate sequence event id '{id}'"),
            "Ensure every explicit event `id` is unique.",
          ));
        }
        let target = msg
          .id
          .clone()
          .or_else(|| Some(format!("{}->{}", msg.from, msg.to)));
        if !participant_ids.contains(msg.from.as_str()) {
          out.push(Diagnostic::error(
            DiagnosticCode::UnknownRef,
            target.clone(),
            format!(
              "Message `from` references unknown participant '{}'",
              msg.from
            ),
            "Add the participant to `diagram.participants` or fix the id.",
          ));
        }
        if !participant_ids.contains(msg.to.as_str()) {
          out.push(Diagnostic::error(
            DiagnosticCode::UnknownRef,
            target.clone(),
            format!("Message `to` references unknown participant '{}'", msg.to),
            "Add the participant to `diagram.participants` or fix the id.",
          ));
        }
        validate_optional_hex_color(target, "message.color", msg.color.as_deref(), out);
      }
      SeqEvent::Group(group) => {
        if let Some(id) = group.id.as_deref()
          && !event_ids.insert(id)
        {
          out.push(Diagnostic::error(
            DiagnosticCode::DuplicateId,
            Some(id.to_owned()),
            format!("Duplicate sequence group id '{id}'"),
            "Ensure every explicit event `id` is unique.",
          ));
        }
        if group.events.is_empty() && group.else_branches.is_empty() {
          out.push(Diagnostic::error(
            DiagnosticCode::EmptyDiagram,
            group.id.clone(),
            format!("Sequence group '{}' contains no events", group.label),
            "Add at least one event inside the group or remove the empty group.",
          ));
        }
        validate_seq_events(&group.events, participant_ids, event_ids, msg_count, out);
        for branch in &group.else_branches {
          validate_seq_events(&branch.events, participant_ids, event_ids, msg_count, out);
        }
      }
      SeqEvent::Note(note) => {
        if note.over.is_empty() {
          out.push(Diagnostic::error(
            DiagnosticCode::IrSyntaxError,
            None,
            "Sequence note `over` must reference at least one participant",
            "Specify one or more participant ids in `over: [...]`.",
          ));
        }
        for target_p in &note.over {
          if !participant_ids.contains(target_p.as_str()) {
            out.push(Diagnostic::error(
              DiagnosticCode::UnknownRef,
              Some(target_p.clone()),
              format!("Note `over` references unknown participant '{target_p}'"),
              "Use participant ids defined in `diagram.participants`.",
            ));
          }
        }
      }
      SeqEvent::Divider(_) => {}
    }
  }
}

pub(super) fn validate_flowchart(
  flow: &FlowchartDiagram,
  custom_icons: &CustomIconRegistry,
  out: &mut Vec<Diagnostic>,
) -> (usize, usize) {
  if flow.nodes.is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::EmptyDiagram,
      None,
      "Flowchart diagram must contain at least one node",
      "Add nodes to `diagram.nodes`.",
    ));
  }

  let mut group_ids = HashSet::new();
  let mut node_ids = HashSet::new();
  let mut all_entity_ids = HashSet::new();

  for group in &flow.groups {
    if group.id.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        "Flowchart group `id` must not be empty",
        "Assign a unique non-empty `id` to every group.",
      ));
    } else if !group_ids.insert(group.id.as_str()) || !all_entity_ids.insert(group.id.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(group.id.clone()),
        format!("Duplicate flowchart group id '{}'", group.id),
        "Ensure every group id is unique across all groups and nodes.",
      ));
    }
  }

  for node in &flow.nodes {
    if node.id.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        "Flowchart node `id` must not be empty",
        "Assign a unique non-empty `id` to every node.",
      ));
    } else if !all_entity_ids.insert(node.id.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(node.id.clone()),
        format!(
          "Flowchart node id '{}' conflicts with another node or group id",
          node.id
        ),
        "Use distinct ids for every flowchart node and group.",
      ));
    } else {
      node_ids.insert(node.id.as_str());
    }
    validate_optional_icon(
      Some(node.id.clone()),
      &format!("diagram.nodes.{}.icon", node.id),
      node.icon.as_deref(),
      custom_icons,
      out,
    );
  }

  // Validate group parents and detect any parent cycle (guards dagre `set_parent` panic).
  let mut parent_map: HashMap<&str, &str> = HashMap::new();
  for group in &flow.groups {
    if let Some(parent_id) = group.parent.as_deref() {
      if parent_id == group.id {
        out.push(Diagnostic::error(
          DiagnosticCode::GroupCycle,
          Some(group.id.clone()),
          format!("Flowchart group '{}' cannot be its own parent", group.id),
          "Remove `parent` or point it to an ancestor group.",
        ));
      } else if !group_ids.contains(parent_id) {
        out.push(Diagnostic::error(
          DiagnosticCode::UnknownRef,
          Some(group.id.clone()),
          format!(
            "Flowchart group '{}' references unknown parent group '{parent_id}'",
            group.id
          ),
          "Define the parent group in `diagram.groups` or fix `parent`.",
        ));
      } else {
        parent_map.insert(group.id.as_str(), parent_id);
      }
    }
  }

  let mut cycle_reported = HashSet::new();
  for group in &flow.groups {
    let mut visited = HashSet::new();
    let mut curr = group.id.as_str();
    while let Some(&next) = parent_map.get(curr) {
      if !visited.insert(curr) {
        if cycle_reported.insert(curr) {
          out.push(Diagnostic::error(
            DiagnosticCode::GroupCycle,
            Some(curr.to_owned()),
            format!("Flowchart group hierarchy forms a cycle involving '{curr}'"),
            "Break the `parent` cycle so `diagram.groups` forms an acyclic forest.",
          ));
        }
        break;
      }
      curr = next;
    }
  }

  for node in &flow.nodes {
    if let Some(group_id) = node.group.as_deref()
      && !group_ids.contains(group_id)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        Some(node.id.clone()),
        format!(
          "Flowchart node '{}' references unknown group '{group_id}'",
          node.id
        ),
        "Define the group in `diagram.groups` or remove `group`.",
      ));
    }
  }

  let mut edge_ids = HashSet::new();
  for edge in &flow.edges {
    if let Some(id) = edge.id.as_deref()
      && !edge_ids.insert(id)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(id.to_owned()),
        format!("Duplicate flowchart edge id '{id}'"),
        "Ensure every explicit edge `id` is unique.",
      ));
    }
    let target = edge
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", edge.from, edge.to)));
    if !node_ids.contains(edge.from.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        target.clone(),
        format!(
          "Flowchart edge `from` references unknown node '{}'",
          edge.from
        ),
        "Reference an existing node id in `diagram.nodes`.",
      ));
    }
    if !node_ids.contains(edge.to.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        target.clone(),
        format!("Flowchart edge `to` references unknown node '{}'", edge.to),
        "Reference an existing node id in `diagram.nodes`.",
      ));
    }
    validate_optional_hex_color(target, "edge.color", edge.color.as_deref(), out);
  }

  (flow.nodes.len(), flow.edges.len())
}

/// Shared validator for compound-graph diagrams (`class`, `er`, `state`) guaranteeing
/// unique non-empty IDs, acyclic parent hierarchies, and valid edge endpoints.
#[allow(clippy::too_many_arguments)]
fn validate_compound_graph<'a>(
  kind_label: &str,
  group_label: &str,
  node_label: &str,
  edge_label: &str,
  groups: &[(&'a str, Option<&'a str>)],
  nodes: &[(&'a str, Option<&'a str>)],
  edges: &[(Option<&'a str>, &'a str, &'a str)],
  out: &mut Vec<Diagnostic>,
) -> (usize, usize) {
  if nodes.is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::EmptyDiagram,
      None,
      format!("{kind_label} diagram must contain at least one {node_label}"),
      format!("Add at least one entry to `diagram.{node_label}s`."),
    ));
  }

  let mut group_ids: HashSet<&str> = HashSet::new();
  let mut node_ids: HashSet<&str> = HashSet::new();
  let mut all_ids: HashSet<&str> = HashSet::new();

  for &(gid, _) in groups {
    if gid.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        format!("{kind_label} {group_label} `id` must not be empty"),
        format!("Assign a unique non-empty `id` to every {group_label}."),
      ));
    } else if !group_ids.insert(gid) || !all_ids.insert(gid) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(gid.to_owned()),
        format!("Duplicate {kind_label} {group_label} id '{gid}'"),
        format!("Ensure every {group_label} and {node_label} id is unique."),
      ));
    }
  }

  for &(nid, _) in nodes {
    if nid.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        format!("{kind_label} {node_label} `id` must not be empty"),
        format!("Assign a unique non-empty `id` to every {node_label}."),
      ));
    } else if !all_ids.insert(nid) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(nid.to_owned()),
        format!("{kind_label} {node_label} id '{nid}' conflicts with another id"),
        format!("Use distinct ids for every {node_label} and {group_label}."),
      ));
    } else {
      node_ids.insert(nid);
    }
  }

  let mut parent_map: HashMap<&str, &str> = HashMap::new();
  for &(gid, parent) in groups {
    if let Some(pid) = parent {
      if pid == gid {
        out.push(Diagnostic::error(
          DiagnosticCode::GroupCycle,
          Some(gid.to_owned()),
          format!("{kind_label} {group_label} '{gid}' cannot be its own parent"),
          "Remove `parent` or point it to an ancestor.",
        ));
      } else if !group_ids.contains(pid) {
        out.push(Diagnostic::error(
          DiagnosticCode::UnknownRef,
          Some(gid.to_owned()),
          format!("{kind_label} {group_label} '{gid}' references unknown parent '{pid}'"),
          "Define the parent container or fix `parent`.",
        ));
      } else {
        parent_map.insert(gid, pid);
      }
    }
  }

  let mut cycle_reported = HashSet::new();
  for &(gid, _) in groups {
    let mut visited = HashSet::new();
    let mut curr = gid;
    while let Some(&next) = parent_map.get(curr) {
      if !visited.insert(curr) {
        if cycle_reported.insert(curr) {
          out.push(Diagnostic::error(
            DiagnosticCode::GroupCycle,
            Some(curr.to_owned()),
            format!("{kind_label} {group_label} hierarchy forms a cycle involving '{curr}'"),
            "Break the `parent` cycle so containers form an acyclic forest.",
          ));
        }
        break;
      }
      curr = next;
    }
  }

  for &(nid, group_ref) in nodes {
    if let Some(gid) = group_ref
      && !group_ids.contains(gid)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        Some(nid.to_owned()),
        format!("{kind_label} {node_label} '{nid}' references unknown {group_label} '{gid}'"),
        format!("Define '{gid}' or remove its container reference."),
      ));
    }
  }

  let mut edge_ids: HashSet<&str> = HashSet::new();
  for &(eid, from, to) in edges {
    if let Some(id) = eid
      && !edge_ids.insert(id)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(id.to_owned()),
        format!("Duplicate {kind_label} {edge_label} id '{id}'"),
        "Ensure every explicit relationship id is unique.",
      ));
    }
    let target = eid
      .map(ToOwned::to_owned)
      .or_else(|| Some(format!("{from}->{to}")));
    if !node_ids.contains(from) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        target.clone(),
        format!("{kind_label} {edge_label} `from` references unknown {node_label} '{from}'"),
        format!("Reference an existing {node_label} id."),
      ));
    }
    if !node_ids.contains(to) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        target,
        format!("{kind_label} {edge_label} `to` references unknown {node_label} '{to}'"),
        format!("Reference an existing {node_label} id."),
      ));
    }
  }

  (nodes.len(), edges.len())
}

pub(super) fn validate_class(class: &ClassDiagram, out: &mut Vec<Diagnostic>) -> (usize, usize) {
  let groups: Vec<(&str, Option<&str>)> = class
    .packages
    .iter()
    .map(|p| (p.id.as_str(), p.parent.as_deref()))
    .collect();
  let nodes: Vec<(&str, Option<&str>)> = class
    .classes
    .iter()
    .map(|c| (c.id.as_str(), c.package.as_deref()))
    .collect();
  let edges: Vec<(Option<&str>, &str, &str)> = class
    .relations
    .iter()
    .map(|r| (r.id.as_deref(), r.from.as_str(), r.to.as_str()))
    .collect();
  for rel in &class.relations {
    let target = rel
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", rel.from, rel.to)));
    validate_optional_hex_color(target, "relation.color", rel.color.as_deref(), out);
  }
  validate_compound_graph(
    "Class", "package", "class", "relation", &groups, &nodes, &edges, out,
  )
}

pub(super) fn validate_er(er: &ErDiagram, out: &mut Vec<Diagnostic>) -> (usize, usize) {
  let groups: Vec<(&str, Option<&str>)> = er
    .groups
    .iter()
    .map(|g| (g.id.as_str(), g.parent.as_deref()))
    .collect();
  let nodes: Vec<(&str, Option<&str>)> = er
    .entities
    .iter()
    .map(|e| (e.id.as_str(), e.group.as_deref()))
    .collect();
  let edges: Vec<(Option<&str>, &str, &str)> = er
    .relations
    .iter()
    .map(|r| (r.id.as_deref(), r.from.as_str(), r.to.as_str()))
    .collect();
  for rel in &er.relations {
    let target = rel
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", rel.from, rel.to)));
    validate_optional_hex_color(target, "relation.color", rel.color.as_deref(), out);
  }
  validate_compound_graph(
    "ER", "group", "entity", "relation", &groups, &nodes, &edges, out,
  )
}

pub(super) fn validate_state(state: &StateDiagram, out: &mut Vec<Diagnostic>) -> (usize, usize) {
  let groups: Vec<(&str, Option<&str>)> = state
    .regions
    .iter()
    .map(|r| (r.id.as_str(), r.parent.as_deref()))
    .collect();
  let nodes: Vec<(&str, Option<&str>)> = state
    .states
    .iter()
    .map(|s| (s.id.as_str(), s.region.as_deref()))
    .collect();
  let edges: Vec<(Option<&str>, &str, &str)> = state
    .transitions
    .iter()
    .map(|t| (t.id.as_deref(), t.from.as_str(), t.to.as_str()))
    .collect();
  for tr in &state.transitions {
    let target = tr
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", tr.from, tr.to)));
    validate_optional_hex_color(target, "transition.color", tr.color.as_deref(), out);
  }
  validate_compound_graph(
    "State",
    "region",
    "state",
    "transition",
    &groups,
    &nodes,
    &edges,
    out,
  )
}

pub(super) fn validate_c4(
  c4: &C4Diagram,
  custom_icons: &CustomIconRegistry,
  out: &mut Vec<Diagnostic>,
) -> (usize, usize) {
  let groups: Vec<(&str, Option<&str>)> = c4
    .boundaries
    .iter()
    .map(|b| (b.id.as_str(), b.parent.as_deref()))
    .collect();
  let nodes: Vec<(&str, Option<&str>)> = c4
    .elements
    .iter()
    .map(|e| (e.id.as_str(), e.boundary.as_deref()))
    .collect();
  let edges: Vec<(Option<&str>, &str, &str)> = c4
    .relations
    .iter()
    .map(|r| (r.id.as_deref(), r.from.as_str(), r.to.as_str()))
    .collect();
  for el in &c4.elements {
    validate_optional_icon(
      Some(el.id.clone()),
      &format!("diagram.elements.{}.icon", el.id),
      el.icon.as_deref(),
      custom_icons,
      out,
    );
  }
  for rel in &c4.relations {
    let target = rel
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", rel.from, rel.to)));
    validate_optional_hex_color(target, "relation.color", rel.color.as_deref(), out);
  }
  validate_compound_graph(
    "C4", "boundary", "element", "relation", &groups, &nodes, &edges, out,
  )
}

pub(super) fn validate_gantt(gantt: &GanttDiagram, out: &mut Vec<Diagnostic>) -> (usize, usize) {
  if gantt.tasks.is_empty() {
    out.push(Diagnostic::error(
      DiagnosticCode::EmptyDiagram,
      None,
      "Gantt diagram must contain at least one task or milestone",
      "Add at least one entry to `diagram.tasks`.",
    ));
  }

  if let Some(today_raw) = gantt.today.as_deref()
    && CivilDate::parse_iso(today_raw).is_none()
  {
    out.push(Diagnostic::error(
      DiagnosticCode::IrSyntaxError,
      None,
      format!("Gantt `today` date '{today_raw}' is not a valid YYYY-MM-DD civil date"),
      "Use ISO `YYYY-MM-DD` format for `diagram.today` (e.g. \"2026-03-15\").",
    ));
  }

  let mut section_ids: HashSet<&str> = HashSet::new();
  let mut task_ids: HashSet<&str> = HashSet::new();
  let mut all_ids: HashSet<&str> = HashSet::new();

  for sec in &gantt.sections {
    if sec.id.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        "Gantt section `id` must not be empty",
        "Assign a unique non-empty `id` to every section.",
      ));
    } else if !section_ids.insert(sec.id.as_str()) || !all_ids.insert(sec.id.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(sec.id.clone()),
        format!("Duplicate Gantt section id '{}'", sec.id),
        "Ensure every Gantt section and task id is unique.",
      ));
    }
  }

  for task in &gantt.tasks {
    if task.id.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        None,
        "Gantt task `id` must not be empty",
        "Assign a unique non-empty `id` to every task.",
      ));
    } else if !all_ids.insert(task.id.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::DuplicateId,
        Some(task.id.clone()),
        format!(
          "Gantt task id '{}' conflicts with another task or section id",
          task.id
        ),
        "Use distinct ids for every Gantt section and task.",
      ));
    } else {
      task_ids.insert(task.id.as_str());
    }
  }

  let mut after_adj: HashMap<&str, Vec<&str>> = HashMap::new();
  for task in &gantt.tasks {
    if task.label.trim().is_empty() {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(task.id.clone()),
        format!("Gantt task '{}' `label` must not be empty", task.id),
        "Provide a concise non-empty `label` for every Gantt task.",
      ));
    }
    if let Some(sec_id) = task.section.as_deref()
      && !section_ids.contains(sec_id)
    {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        Some(task.id.clone()),
        format!(
          "Gantt task '{}' references unknown section '{sec_id}'",
          task.id
        ),
        "Define the section in `diagram.sections` or remove `section`.",
      ));
    }

    let parsed_start = match task.start.as_deref() {
      Some(s) => match CivilDate::parse_iso(s) {
        Some(d) => Some(d),
        None => {
          out.push(Diagnostic::error(
            DiagnosticCode::IrSyntaxError,
            Some(task.id.clone()),
            format!(
              "Gantt task '{}' has invalid start date '{s}' (expected YYYY-MM-DD)",
              task.id
            ),
            "Use ISO `YYYY-MM-DD` format for `start`.",
          ));
          None
        }
      },
      None => None,
    };

    let parsed_end = match task.end.as_deref() {
      Some(e) => match CivilDate::parse_iso(e) {
        Some(d) => Some(d),
        None => {
          out.push(Diagnostic::error(
            DiagnosticCode::IrSyntaxError,
            Some(task.id.clone()),
            format!(
              "Gantt task '{}' has invalid end date '{e}' (expected YYYY-MM-DD)",
              task.id
            ),
            "Use ISO `YYYY-MM-DD` format for `end`.",
          ));
          None
        }
      },
      None => None,
    };

    if let (Some(sd), Some(ed)) = (parsed_start, parsed_end)
      && ed < sd
    {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(task.id.clone()),
        format!(
          "Gantt task '{}' end date '{}' precedes start date '{}'",
          task.id,
          ed.format_iso(),
          sd.format_iso()
        ),
        "Ensure `end` is on or after `start`, or replace `end` with a positive `duration`.",
      ));
    }

    if let Some(dur) = task.duration.as_deref()
      && parse_duration_days(dur).is_none()
    {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(task.id.clone()),
        format!(
          "Gantt task '{}' has invalid duration '{dur}' (expected e.g. '5d', '2w', '1m', '12h')",
          task.id
        ),
        "Use a non-negative duration with unit `d`, `w`, `m`, or `h` (<= 3650d).",
      ));
    }

    if let Some(pct) = task.progress
      && pct > 100
    {
      out.push(Diagnostic::error(
        DiagnosticCode::IrSyntaxError,
        Some(task.id.clone()),
        format!("Gantt task '{}' progress {pct} exceeds 100%", task.id),
        "Set `progress` between 0 and 100.",
      ));
    }

    for pred in &task.after {
      if pred == &task.id {
        out.push(Diagnostic::error(
          DiagnosticCode::GroupCycle,
          Some(task.id.clone()),
          format!(
            "Gantt task '{}' cannot depend on itself in `after`",
            task.id
          ),
          "Remove self-reference from `after`.",
        ));
      } else if !task_ids.contains(pred.as_str()) {
        out.push(Diagnostic::error(
          DiagnosticCode::UnknownRef,
          Some(task.id.clone()),
          format!(
            "Gantt task '{}' `after` references unknown task '{pred}'",
            task.id
          ),
          "Reference an existing task id in `diagram.tasks`.",
        ));
      } else {
        after_adj
          .entry(pred.as_str())
          .or_default()
          .push(task.id.as_str());
      }
    }
  }
  detect_directed_cycles(&after_adj, "Gantt `after` dependency", out);

  let mut dep_ids: HashSet<&str> = HashSet::new();
  for dep in &gantt.dependencies {
    if let Some(id) = dep.id.as_deref() {
      if id.trim().is_empty() {
        out.push(Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          None,
          "Gantt dependency `id` must not be empty when specified",
          "Omit `id` or provide a unique non-empty identifier.",
        ));
      } else if !dep_ids.insert(id) {
        out.push(Diagnostic::error(
          DiagnosticCode::DuplicateId,
          Some(id.to_owned()),
          format!("Duplicate Gantt dependency id '{id}'"),
          "Ensure every explicit dependency `id` is unique.",
        ));
      }
    }
    let target = dep
      .id
      .clone()
      .or_else(|| Some(format!("{}->{}", dep.from, dep.to)));
    if !task_ids.contains(dep.from.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        target.clone(),
        format!(
          "Gantt dependency `from` references unknown task '{}'",
          dep.from
        ),
        "Reference an existing task id in `diagram.tasks`.",
      ));
    }
    if !task_ids.contains(dep.to.as_str()) {
      out.push(Diagnostic::error(
        DiagnosticCode::UnknownRef,
        target.clone(),
        format!("Gantt dependency `to` references unknown task '{}'", dep.to),
        "Reference an existing task id in `diagram.tasks`.",
      ));
    }
    validate_optional_hex_color(target, "dependency.color", dep.color.as_deref(), out);
  }

  let edge_count = gantt.effective_dependencies().len();
  (gantt.tasks.len(), edge_count)
}

fn detect_directed_cycles<'a>(
  adj: &HashMap<&'a str, Vec<&'a str>>,
  label: &str,
  out: &mut Vec<Diagnostic>,
) {
  let mut state: HashMap<&'a str, u8> = HashMap::new(); // 0=unvisited, 1=visiting, 2=done
  for &start in adj.keys() {
    if state.get(start).copied().unwrap_or(0) != 0 {
      continue;
    }
    dfs_cycle(start, adj, &mut state, label, out);
  }
}

fn dfs_cycle<'a>(
  node: &'a str,
  adj: &HashMap<&'a str, Vec<&'a str>>,
  state: &mut HashMap<&'a str, u8>,
  label: &str,
  out: &mut Vec<Diagnostic>,
) {
  state.insert(node, 1);
  if let Some(neighbors) = adj.get(node) {
    for &next in neighbors {
      match state.get(next).copied().unwrap_or(0) {
        1 => {
          out.push(Diagnostic::error(
            DiagnosticCode::GroupCycle,
            Some(node.to_owned()),
            format!("{label} cycle detected between '{node}' and '{next}'"),
            "Ensure containment relationships form an acyclic hierarchy.",
          ));
        }
        0 => dfs_cycle(next, adj, state, label, out),
        _ => {}
      }
    }
  }
  state.insert(node, 2);
}
