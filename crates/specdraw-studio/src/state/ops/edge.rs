//! Edge authoring, connected insertion, reconnecting, reversing, and node disconnection.

use super::super::*;
use super::*;

impl StudioWorkspace {
  /// Creates a semantic connection (edge / message / relation / transition / link)
  /// from `from_id` to `to_id` across all 7 diagram kinds while freezing node positions
  /// (0px jump) and supporting single-step Undo.
  pub fn add_edge(
    &mut self,
    from_id: &str,
    to_id: &str,
    label: Option<String>,
    kind: EdgeKind,
  ) -> Result<String, String> {
    self.add_edge_with_sides(from_id, to_id, label, kind, None, None)
  }

  /// Creates a semantic connection with optional explicit `from_side` / `to_side` port
  /// hints (used by canvas port-drag direct connection), freezing node positions at 0px.
  pub fn add_edge_with_sides(
    &mut self,
    from_id: &str,
    to_id: &str,
    label: Option<String>,
    kind: EdgeKind,
    from_side: Option<Side>,
    to_side: Option<Side>,
  ) -> Result<String, String> {
    self.add_edge_styled(
      from_id,
      to_id,
      label,
      NewEdgeStyle::EdgeKind(kind),
      from_side,
      to_side,
    )
  }

  /// Creates a semantic connection using a diagram-specific [`NewEdgeStyle`] preset
  /// (e.g. UML relation kind, ER crow's-foot pair, or Sequence message kind), freezing
  /// all existing nodes at 0px delta with single-step Undo.
  pub fn add_edge_styled(
    &mut self,
    from_id: &str,
    to_id: &str,
    label: Option<String>,
    style: NewEdgeStyle,
    from_side: Option<Side>,
    to_side: Option<Side>,
  ) -> Result<String, String> {
    self.flush_pending_history();
    let from = from_id.trim();
    let to = to_id.trim();
    if from.is_empty() || to.is_empty() {
      return Err("Both source and target nodes must be selected.".to_owned());
    }
    let clean_label = label.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());

    let self_loop = from == to;
    if self_loop
      && matches!(
        self.doc.diagram,
        Diagram::Arch(_) | Diagram::Mindmap(_) | Diagram::Er(_)
      )
    {
      return Err(
        "Self-loop connections are only supported in sequence, flowchart, class, and state diagrams."
          .to_owned(),
      );
    }

    let valid_ids: HashSet<String> = self
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();
    if !valid_ids.contains(from) || !valid_ids.contains(to) {
      return Err(format!(
        "Cannot connect '{from}' -> '{to}': node does not exist."
      ));
    }

    let before = self.doc.clone();
    self.pin_all_node_positions(false);
    let fallback_kind = match style {
      NewEdgeStyle::EdgeKind(k) => k,
      _ => EdgeKind::Normal,
    };
    let edge_id = self.push_semantic_edge(from, to, clean_label, fallback_kind, from_side, to_side);

    match (&mut self.doc.diagram, style) {
      (Diagram::Class(cd), NewEdgeStyle::Class(rel_kind)) => {
        if let Some(rel) = cd.relations.last_mut() {
          rel.kind = rel_kind;
        }
      }
      (
        Diagram::Er(er),
        NewEdgeStyle::Er {
          from_card,
          to_card,
          identifying,
        },
      ) => {
        if let Some(rel) = er.relations.last_mut() {
          rel.from_card = from_card;
          rel.to_card = to_card;
          rel.identifying = identifying;
        }
      }
      (Diagram::Sequence(seq), NewEdgeStyle::Sequence(msg_kind)) => {
        if let Some(SeqEvent::Message(msg)) = seq.events.last_mut() {
          msg.kind = msg_kind;
        }
      }
      (Diagram::Mindmap(mm), NewEdgeStyle::EdgeKind(k)) => {
        if let Some(rel) = mm.relations.last_mut() {
          rel.kind = k;
        }
      }
      _ => {}
    }

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: edge_id.clone(),
      kind: EntityKind::Edge,
    }));
    self.history.push(before, format!("Connect {from} -> {to}"));
    Ok(edge_id)
  }

  /// Creates a new semantic node AND wires `from_id -> new_node` in ONE atomic Undo
  /// step while freezing all existing nodes at 0px delta.
  ///
  /// When `svg_pos` is `Some((x, y))` (port drag-to-empty-canvas), places the new node
  /// centered there; otherwise picks an adjacent collision-free open slot.
  pub fn add_connected_node(
    &mut self,
    from_id: &str,
    svg_pos: Option<(f64, f64)>,
    from_side: Option<Side>,
  ) -> Result<(String, String), String> {
    self.flush_pending_history();
    let from = from_id.trim();
    let valid_ids: HashSet<String> = self
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();
    if !valid_ids.contains(from) {
      return Err(format!("Source node '{from}' does not exist."));
    }

    let before = self.doc.clone();
    let ox = self.rendered.scene.origin_shift_x;
    let oy = self.rendered.scene.origin_shift_y;
    let (est_w, est_h) = self.estimated_new_node_size(None);
    let from_rect = self.entity_bounds(from);

    let (slot_x, slot_y, target_group) = match svg_pos {
      Some((sx, sy)) if sx.is_finite() && sy.is_finite() => (
        snap_to_grid((sx - ox) - est_w * 0.5),
        snap_to_grid(((sy - oy) - est_h * 0.5).max(88.0)),
        self.find_group_at_svg_point(sx, sy),
      ),
      _ => {
        let prefer_left = from_side == Some(Side::Left);
        let (x, y) = self.find_open_node_slot(from_rect, est_w, est_h, None, prefer_left);
        (x, y, None)
      }
    };

    self.pin_all_node_positions(true);
    let new_id =
      match self.insert_semantic_node(Some(from), Some(EntityKind::Node), target_group, None) {
        Ok(id) => id,
        Err(err) => {
          self.doc = before;
          return Err(err);
        }
      };

    let is_seq = self.doc.kind() == DiagramKind::Sequence;
    self.doc.overrides.nodes.insert(
      new_id.clone(),
      NodeOverride {
        x: Some(slot_x),
        y: if is_seq { None } else { Some(slot_y) },
        ..NodeOverride::default()
      },
    );

    // Mindmap parent->child tree branch already connects `from -> new_id`; other kinds add an explicit edge.
    let edge_id = if self.doc.kind() == DiagramKind::Mindmap {
      format!("{from}->{new_id}")
    } else {
      let to_side = from_side.map(opposite_side);
      self.push_semantic_edge(from, &new_id, None, EdgeKind::Normal, from_side, to_side)
    };

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: new_id.clone(),
      kind: EntityKind::Node,
    }));
    self
      .history
      .push(before, format!("Add Connected Node {new_id}"));
    Ok((new_id, edge_id))
  }

  /// Splits an existing edge `A -> B` into `A -> new_node -> B` in ONE atomic Undo step
  /// while keeping all existing nodes at exact 0px delta.
  pub fn insert_node_on_edge(
    &mut self,
    edge_key: &str,
    svg_pos: Option<(f64, f64)>,
  ) -> Result<String, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    if key.is_empty() {
      return Err("No edge selected to insert a node on.".to_owned());
    }

    // Locate midpoint of the edge from the rendered scene before mutating.
    let edge_midpoint = self
      .rendered
      .scene
      .edges
      .iter()
      .find(|e| e.key == key)
      .and_then(|e| {
        if e.points.is_empty() {
          None
        } else {
          let mid = &e.points[e.points.len() / 2];
          Some((mid.x, mid.y))
        }
      });

    let before = self.doc.clone();
    let ox = self.rendered.scene.origin_shift_x;
    let oy = self.rendered.scene.origin_shift_y;
    let (est_w, est_h) = self.estimated_new_node_size(None);

    // Inspect endpoints first so we know where to place the inserted node cleanly.
    let endpoints = self
      .find_edge_endpoints(key)
      .ok_or_else(|| format!("Edge '{key}' was not found in the active diagram."))?;
    let (from_id, to_id) = endpoints;

    let (mid_svg_x, mid_svg_y) = svg_pos
      .filter(|(x, y)| x.is_finite() && y.is_finite())
      .or(edge_midpoint)
      .or_else(|| {
        let a = self.entity_bounds(&from_id)?;
        let b = self.entity_bounds(&to_id)?;
        Some((
          (a.center_x() + b.center_x()) * 0.5,
          (a.center_y() + b.center_y()) * 0.5,
        ))
      })
      .unwrap_or((320.0, 220.0));

    let target_group = self.find_group_at_svg_point(mid_svg_x, mid_svg_y);
    let pre_x = snap_to_grid((mid_svg_x - ox) - est_w * 0.5);
    let pre_y = snap_to_grid(((mid_svg_y - oy) - est_h * 0.5).max(88.0));

    self.pin_all_node_positions(true);
    let new_id =
      match self.insert_semantic_node(Some(&from_id), Some(EntityKind::Node), target_group, None) {
        Ok(id) => id,
        Err(err) => {
          self.doc = before;
          return Err(err);
        }
      };

    let is_seq = self.doc.kind() == DiagramKind::Sequence;
    self.doc.overrides.nodes.insert(
      new_id.clone(),
      NodeOverride {
        x: Some(pre_x),
        y: if is_seq { None } else { Some(pre_y) },
        ..NodeOverride::default()
      },
    );

    let old_edge_ov = self.doc.overrides.edges.remove(key);
    let edge_prefix = match &self.doc.diagram {
      Diagram::Sequence(_) => "msg",
      Diagram::State(_) => "tr",
      Diagram::Mindmap(_) => "rel",
      _ => "e",
    };
    let (id1, _) = next_unique_id(&self.doc, edge_prefix);
    let mut temp_ids = collect_all_doc_ids(&self.doc);
    temp_ids.insert(id1.clone());
    let mut id2_idx = 1usize;
    let id2 = loop {
      let cand = format!("{edge_prefix}_{id2_idx}");
      if !temp_ids.contains(&cand) {
        break cand;
      }
      id2_idx += 1;
    };

    let split_ok = match &mut self.doc.diagram {
      Diagram::Arch(arch) => {
        if let Some(idx) = find_edge_index_by_key(&arch.edges, key, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        }) {
          let orig = arch.edges.remove(idx);
          let first = ArchEdge {
            id: Some(id1.clone()),
            from: orig.from,
            to: new_id.clone(),
            label: orig.label,
            kind: orig.kind,
            step: orig.step,
            bidirectional: orig.bidirectional,
            via: None,
            from_side: orig.from_side,
            to_side: None,
            corridor: None,
            tone: orig.tone,
            color: orig.color.clone(),
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: orig.start_marker,
            end_marker: None,
          };
          let second = ArchEdge {
            id: Some(id2.clone()),
            from: new_id.clone(),
            to: orig.to,
            label: None,
            kind: orig.kind,
            step: None,
            bidirectional: orig.bidirectional,
            via: None,
            from_side: None,
            to_side: orig.to_side,
            corridor: None,
            tone: orig.tone,
            color: orig.color,
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: None,
            end_marker: orig.end_marker,
          };
          arch.edges.insert(idx, second);
          arch.edges.insert(idx, first);
          true
        } else {
          false
        }
      }
      Diagram::Mindmap(mm) => {
        if let Some(idx) = find_edge_index_by_key(&mm.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) {
          // `new_id` was already attached as child of `from_id`, so rewire relation to `new_id -> to`.
          mm.relations[idx].id = Some(id1.clone());
          mm.relations[idx].from = new_id.clone();
          true
        } else {
          false
        }
      }
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        split_seq_message_by_key(&mut seq.events, key, &new_id, &id1, &id2, &mut pair_counts)
      }
      Diagram::Flowchart(flow) => {
        if let Some(idx) = find_edge_index_by_key(&flow.edges, key, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        }) {
          let orig = flow.edges.remove(idx);
          let first = FlowEdge {
            id: Some(id1.clone()),
            from: orig.from,
            to: new_id.clone(),
            label: orig.label,
            kind: orig.kind,
            bidirectional: orig.bidirectional,
            from_side: orig.from_side,
            to_side: None,
            corridor: None,
            tone: orig.tone,
            color: orig.color.clone(),
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: orig.start_marker,
            end_marker: None,
          };
          let second = FlowEdge {
            id: Some(id2.clone()),
            from: new_id.clone(),
            to: orig.to,
            label: None,
            kind: orig.kind,
            bidirectional: orig.bidirectional,
            from_side: None,
            to_side: orig.to_side,
            corridor: None,
            tone: orig.tone,
            color: orig.color,
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: None,
            end_marker: orig.end_marker,
          };
          flow.edges.insert(idx, second);
          flow.edges.insert(idx, first);
          true
        } else {
          false
        }
      }
      Diagram::Class(cd) => {
        if let Some(idx) = find_edge_index_by_key(&cd.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) {
          let orig = cd.relations.remove(idx);
          let first = ClassRelation {
            id: Some(id1.clone()),
            from: orig.from,
            to: new_id.clone(),
            kind: orig.kind,
            label: orig.label,
            from_cardinality: orig.from_cardinality,
            to_cardinality: None,
            from_side: orig.from_side,
            to_side: None,
            corridor: None,
            tone: orig.tone,
            color: orig.color.clone(),
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: orig.start_marker,
            end_marker: None,
          };
          let second = ClassRelation {
            id: Some(id2.clone()),
            from: new_id.clone(),
            to: orig.to,
            kind: orig.kind,
            label: None,
            from_cardinality: None,
            to_cardinality: orig.to_cardinality,
            from_side: None,
            to_side: orig.to_side,
            corridor: None,
            tone: orig.tone,
            color: orig.color,
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: None,
            end_marker: orig.end_marker,
          };
          cd.relations.insert(idx, second);
          cd.relations.insert(idx, first);
          true
        } else {
          false
        }
      }
      Diagram::Er(er) => {
        if let Some(idx) = find_edge_index_by_key(&er.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) {
          let orig = er.relations.remove(idx);
          let first = ErRelation {
            id: Some(id1.clone()),
            from: orig.from,
            to: new_id.clone(),
            from_card: orig.from_card,
            to_card: orig.to_card,
            label: orig.label,
            identifying: orig.identifying,
            from_side: orig.from_side,
            to_side: None,
            corridor: None,
            tone: orig.tone,
            color: orig.color.clone(),
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: orig.start_marker,
            end_marker: None,
          };
          let second = ErRelation {
            id: Some(id2.clone()),
            from: new_id.clone(),
            to: orig.to,
            from_card: orig.from_card,
            to_card: orig.to_card,
            label: None,
            identifying: orig.identifying,
            from_side: None,
            to_side: orig.to_side,
            corridor: None,
            tone: orig.tone,
            color: orig.color,
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: None,
            end_marker: orig.end_marker,
          };
          er.relations.insert(idx, second);
          er.relations.insert(idx, first);
          true
        } else {
          false
        }
      }
      Diagram::State(sd) => {
        if let Some(idx) = find_edge_index_by_key(&sd.transitions, key, |t| {
          (t.id.as_deref(), t.from.as_str(), t.to.as_str())
        }) {
          let orig = sd.transitions.remove(idx);
          let first = StateTransition {
            id: Some(id1.clone()),
            from: orig.from,
            to: new_id.clone(),
            event: orig.event,
            guard: orig.guard,
            action: orig.action,
            kind: orig.kind,
            from_side: orig.from_side,
            to_side: None,
            corridor: None,
            tone: orig.tone,
            color: orig.color.clone(),
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: orig.start_marker,
            end_marker: None,
          };
          let second = StateTransition {
            id: Some(id2.clone()),
            from: new_id.clone(),
            to: orig.to,
            event: Some("next".to_owned()),
            guard: None,
            action: None,
            kind: orig.kind,
            from_side: None,
            to_side: orig.to_side,
            corridor: None,
            tone: orig.tone,
            color: orig.color,
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: None,
            end_marker: orig.end_marker,
          };
          sd.transitions.insert(idx, second);
          sd.transitions.insert(idx, first);
          true
        } else {
          false
        }
      }
      Diagram::C4(c4) => {
        if let Some(idx) = find_edge_index_by_key(&c4.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) {
          let orig = c4.relations.remove(idx);
          let first = C4Relation {
            id: Some(id1.clone()),
            from: orig.from,
            to: new_id.clone(),
            label: orig.label,
            technology: orig.technology.clone(),
            kind: orig.kind,
            bidirectional: orig.bidirectional,
            from_side: orig.from_side,
            to_side: None,
            corridor: None,
            tone: orig.tone,
            color: orig.color.clone(),
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: orig.start_marker,
            end_marker: None,
          };
          let second = C4Relation {
            id: Some(id2.clone()),
            from: new_id.clone(),
            to: orig.to,
            label: Some("Uses".to_owned()),
            technology: orig.technology,
            kind: orig.kind,
            bidirectional: orig.bidirectional,
            from_side: None,
            to_side: orig.to_side,
            corridor: None,
            tone: orig.tone,
            color: orig.color,
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: None,
            end_marker: orig.end_marker,
          };
          c4.relations.insert(idx, second);
          c4.relations.insert(idx, first);
          true
        } else {
          false
        }
      }
      Diagram::Gantt(gantt) => {
        if let Some(orig) = gantt
          .effective_dependencies()
          .into_iter()
          .find(|d| d.key == key)
        {
          if let Some(idx) = orig.explicit_index {
            gantt.dependencies.remove(idx);
          }
          if let Some(to_t) = gantt.tasks.iter_mut().find(|t| t.id == orig.to) {
            to_t.after.retain(|p| p != &orig.from);
          }
          gantt.dependencies.push(GanttDependency {
            id: Some(id1.clone()),
            from: orig.from,
            to: new_id.clone(),
            label: orig.label,
            kind: orig.kind,
            tone: orig.tone,
            color: orig.color.clone(),
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: orig.start_marker,
            end_marker: None,
          });
          gantt.dependencies.push(GanttDependency {
            id: Some(id2.clone()),
            from: new_id.clone(),
            to: orig.to,
            label: None,
            kind: orig.kind,
            tone: orig.tone,
            color: orig.color,
            animated: orig.animated,
            line_style: orig.line_style,
            start_marker: None,
            end_marker: orig.end_marker,
          });
          true
        } else {
          false
        }
      }
    };

    if !split_ok {
      self.doc = before;
      return Err(format!("Edge '{key}' could not be split."));
    }

    // Carry visual style overrides (`tone`/`color`/`animated`/`line_style`/endpoints) onto split edges.
    if let Some(ov) = old_edge_ov {
      let first_style = EdgeOverride {
        tone: ov.tone,
        color: ov.color.clone(),
        animated: ov.animated,
        line_style: ov.line_style,
        start_marker: ov.start_marker,
        ..EdgeOverride::default()
      };
      if !is_empty_edge_override(&first_style) {
        self.doc.overrides.edges.insert(id1, first_style);
      }
      if self.doc.kind() != DiagramKind::Mindmap {
        let second_style = EdgeOverride {
          tone: ov.tone,
          color: ov.color,
          animated: ov.animated,
          line_style: ov.line_style,
          end_marker: ov.end_marker,
          ..EdgeOverride::default()
        };
        if !is_empty_edge_override(&second_style) {
          self.doc.overrides.edges.insert(id2, second_style);
        }
      }
    }

    let _ = self.doc.prune_orphan_overrides();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: new_id.clone(),
      kind: EntityKind::Node,
    }));
    self
      .history
      .push(before, format!("Insert Node on Edge {key}"));
    Ok(new_id)
  }

  /// Rewires one endpoint (`From` or `To`) of an existing edge to `new_node_id` across
  /// all 7 diagram kinds with 0px node movement, migrating edge overrides cleanly.
  pub fn reconnect_edge(
    &mut self,
    edge_key: &str,
    end: EdgeEnd,
    new_node_id: &str,
  ) -> Result<String, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let target = new_node_id.trim();
    let valid_ids: HashSet<String> = self
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();
    if !valid_ids.contains(target) {
      return Err(format!("Target node '{target}' does not exist."));
    }

    let (old_from, old_to) = self
      .find_edge_endpoints(key)
      .ok_or_else(|| format!("Edge '{key}' was not found."))?;
    let (next_from, next_to) = match end {
      EdgeEnd::From => (target, old_to.as_str()),
      EdgeEnd::To => (old_from.as_str(), target),
    };
    if next_from == old_from && next_to == old_to {
      return Ok(key.to_owned());
    }
    if next_from == next_to
      && matches!(
        self.doc.diagram,
        Diagram::Arch(_) | Diagram::Mindmap(_) | Diagram::Er(_)
      )
    {
      return Err(
        "Self-loop connections are only supported in sequence, flowchart, class, and state diagrams."
          .to_owned(),
      );
    }

    let before = self.doc.clone();
    self.pin_all_node_positions(false);

    let new_key_opt = match &mut self.doc.diagram {
      Diagram::Arch(arch) => find_edge_index_by_key(&arch.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|idx| {
        match end {
          EdgeEnd::From => {
            arch.edges[idx].from = target.to_owned();
            arch.edges[idx].from_side = None;
          }
          EdgeEnd::To => {
            arch.edges[idx].to = target.to_owned();
            arch.edges[idx].to_side = None;
          }
        }
        compute_edge_key_at(&arch.edges, idx, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        })
      }),
      Diagram::Mindmap(mm) => find_edge_index_by_key(&mm.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|idx| {
        match end {
          EdgeEnd::From => mm.relations[idx].from = target.to_owned(),
          EdgeEnd::To => mm.relations[idx].to = target.to_owned(),
        }
        compute_edge_key_at(&mm.relations, idx, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        })
      }),
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        if let Some(msg) = find_seq_message_mut(&mut seq.events, key, &mut pair_counts) {
          match end {
            EdgeEnd::From => msg.from = target.to_owned(),
            EdgeEnd::To => msg.to = target.to_owned(),
          }
          let explicit = msg.id.clone();
          let new_from = msg.from.clone();
          let new_to = msg.to.clone();
          Some(explicit.unwrap_or_else(|| format!("{new_from}->{new_to}")))
        } else {
          None
        }
      }
      Diagram::Flowchart(flow) => find_edge_index_by_key(&flow.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|idx| {
        match end {
          EdgeEnd::From => {
            flow.edges[idx].from = target.to_owned();
            flow.edges[idx].from_side = None;
          }
          EdgeEnd::To => {
            flow.edges[idx].to = target.to_owned();
            flow.edges[idx].to_side = None;
          }
        }
        compute_edge_key_at(&flow.edges, idx, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        })
      }),
      Diagram::Class(cd) => find_edge_index_by_key(&cd.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|idx| {
        match end {
          EdgeEnd::From => {
            cd.relations[idx].from = target.to_owned();
            cd.relations[idx].from_side = None;
          }
          EdgeEnd::To => {
            cd.relations[idx].to = target.to_owned();
            cd.relations[idx].to_side = None;
          }
        }
        compute_edge_key_at(&cd.relations, idx, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        })
      }),
      Diagram::Er(er) => find_edge_index_by_key(&er.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|idx| {
        match end {
          EdgeEnd::From => {
            er.relations[idx].from = target.to_owned();
            er.relations[idx].from_side = None;
          }
          EdgeEnd::To => {
            er.relations[idx].to = target.to_owned();
            er.relations[idx].to_side = None;
          }
        }
        compute_edge_key_at(&er.relations, idx, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        })
      }),
      Diagram::State(sd) => find_edge_index_by_key(&sd.transitions, key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .map(|idx| {
        match end {
          EdgeEnd::From => {
            sd.transitions[idx].from = target.to_owned();
            sd.transitions[idx].from_side = None;
          }
          EdgeEnd::To => {
            sd.transitions[idx].to = target.to_owned();
            sd.transitions[idx].to_side = None;
          }
        }
        compute_edge_key_at(&sd.transitions, idx, |t| {
          (t.id.as_deref(), t.from.as_str(), t.to.as_str())
        })
      }),
      Diagram::C4(c4) => find_edge_index_by_key(&c4.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|idx| {
        match end {
          EdgeEnd::From => {
            c4.relations[idx].from = target.to_owned();
            c4.relations[idx].from_side = None;
          }
          EdgeEnd::To => {
            c4.relations[idx].to = target.to_owned();
            c4.relations[idx].to_side = None;
          }
        }
        compute_edge_key_at(&c4.relations, idx, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        })
      }),
      Diagram::Gantt(gantt) => {
        if let Some(orig) = gantt
          .effective_dependencies()
          .into_iter()
          .find(|d| d.key == key)
        {
          if let Some(to_t) = gantt.tasks.iter_mut().find(|t| t.id == orig.to) {
            to_t.after.retain(|p| p != &orig.from);
          }
          let idx = match orig.explicit_index {
            Some(i) => i,
            None => {
              gantt.dependencies.push(GanttDependency {
                id: None,
                from: orig.from.clone(),
                to: orig.to.clone(),
                label: orig.label.clone(),
                kind: orig.kind,
                tone: orig.tone,
                color: orig.color.clone(),
                animated: orig.animated,
                line_style: orig.line_style,
                start_marker: orig.start_marker,
                end_marker: orig.end_marker,
              });
              gantt.dependencies.len() - 1
            }
          };
          match end {
            EdgeEnd::From => gantt.dependencies[idx].from = target.to_owned(),
            EdgeEnd::To => gantt.dependencies[idx].to = target.to_owned(),
          }
          Some(compute_edge_key_at(&gantt.dependencies, idx, |d| {
            (d.id.as_deref(), d.from.as_str(), d.to.as_str())
          }))
        } else {
          None
        }
      }
    };

    let Some(new_key) = new_key_opt else {
      self.doc = before;
      return Err(format!("Edge '{key}' could not be reconnected."));
    };

    self.migrate_edge_override(
      key,
      &new_key,
      true,
      end == EdgeEnd::From,
      end == EdgeEnd::To,
      false,
    );
    let _ = self.doc.prune_orphan_overrides();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: new_key.clone(),
      kind: EntityKind::Edge,
    }));
    self
      .history
      .push(before, format!("Reconnect Edge {key} -> {target}"));
    Ok(new_key)
  }

  /// Reverses the direction (`from` <-> `to`) of an edge across all 7 diagram kinds
  /// while keeping all nodes at 0px delta and migrating edge overrides/waypoints cleanly.
  pub fn reverse_edge(&mut self, edge_key: &str) -> Result<String, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let (old_from, old_to) = self
      .find_edge_endpoints(key)
      .ok_or_else(|| format!("Edge '{key}' was not found."))?;
    if old_from == old_to {
      return Err("Cannot reverse a self-loop edge.".to_owned());
    }

    let before = self.doc.clone();
    self.pin_all_node_positions(false);

    let new_key_opt = match &mut self.doc.diagram {
      Diagram::Arch(arch) => find_edge_index_by_key(&arch.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|idx| {
        let e = &mut arch.edges[idx];
        std::mem::swap(&mut e.from, &mut e.to);
        std::mem::swap(&mut e.from_side, &mut e.to_side);
        std::mem::swap(&mut e.start_marker, &mut e.end_marker);
        compute_edge_key_at(&arch.edges, idx, |item| {
          (item.id.as_deref(), item.from.as_str(), item.to.as_str())
        })
      }),
      Diagram::Mindmap(mm) => find_edge_index_by_key(&mm.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|idx| {
        let r = &mut mm.relations[idx];
        std::mem::swap(&mut r.from, &mut r.to);
        std::mem::swap(&mut r.start_marker, &mut r.end_marker);
        compute_edge_key_at(&mm.relations, idx, |item| {
          (item.id.as_deref(), item.from.as_str(), item.to.as_str())
        })
      }),
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        if let Some(msg) = find_seq_message_mut(&mut seq.events, key, &mut pair_counts) {
          std::mem::swap(&mut msg.from, &mut msg.to);
          std::mem::swap(&mut msg.start_marker, &mut msg.end_marker);
          let explicit = msg.id.clone();
          let nf = msg.from.clone();
          let nt = msg.to.clone();
          Some(explicit.unwrap_or_else(|| format!("{nf}->{nt}")))
        } else {
          None
        }
      }
      Diagram::Flowchart(flow) => find_edge_index_by_key(&flow.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|idx| {
        let e = &mut flow.edges[idx];
        std::mem::swap(&mut e.from, &mut e.to);
        std::mem::swap(&mut e.from_side, &mut e.to_side);
        std::mem::swap(&mut e.start_marker, &mut e.end_marker);
        compute_edge_key_at(&flow.edges, idx, |item| {
          (item.id.as_deref(), item.from.as_str(), item.to.as_str())
        })
      }),
      Diagram::Class(cd) => find_edge_index_by_key(&cd.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|idx| {
        let r = &mut cd.relations[idx];
        std::mem::swap(&mut r.from, &mut r.to);
        std::mem::swap(&mut r.from_side, &mut r.to_side);
        std::mem::swap(&mut r.from_cardinality, &mut r.to_cardinality);
        std::mem::swap(&mut r.start_marker, &mut r.end_marker);
        compute_edge_key_at(&cd.relations, idx, |item| {
          (item.id.as_deref(), item.from.as_str(), item.to.as_str())
        })
      }),
      Diagram::Er(er) => find_edge_index_by_key(&er.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|idx| {
        let r = &mut er.relations[idx];
        std::mem::swap(&mut r.from, &mut r.to);
        std::mem::swap(&mut r.from_side, &mut r.to_side);
        std::mem::swap(&mut r.from_card, &mut r.to_card);
        std::mem::swap(&mut r.start_marker, &mut r.end_marker);
        compute_edge_key_at(&er.relations, idx, |item| {
          (item.id.as_deref(), item.from.as_str(), item.to.as_str())
        })
      }),
      Diagram::State(sd) => find_edge_index_by_key(&sd.transitions, key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .map(|idx| {
        let t = &mut sd.transitions[idx];
        std::mem::swap(&mut t.from, &mut t.to);
        std::mem::swap(&mut t.from_side, &mut t.to_side);
        std::mem::swap(&mut t.start_marker, &mut t.end_marker);
        compute_edge_key_at(&sd.transitions, idx, |item| {
          (item.id.as_deref(), item.from.as_str(), item.to.as_str())
        })
      }),
      Diagram::C4(c4) => find_edge_index_by_key(&c4.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|idx| {
        let r = &mut c4.relations[idx];
        std::mem::swap(&mut r.from, &mut r.to);
        std::mem::swap(&mut r.from_side, &mut r.to_side);
        std::mem::swap(&mut r.start_marker, &mut r.end_marker);
        compute_edge_key_at(&c4.relations, idx, |item| {
          (item.id.as_deref(), item.from.as_str(), item.to.as_str())
        })
      }),
      Diagram::Gantt(gantt) => {
        if let Some(orig) = gantt
          .effective_dependencies()
          .into_iter()
          .find(|d| d.key == key)
        {
          if let Some(to_t) = gantt.tasks.iter_mut().find(|t| t.id == orig.to) {
            to_t.after.retain(|p| p != &orig.from);
          }
          let idx = match orig.explicit_index {
            Some(i) => i,
            None => {
              gantt.dependencies.push(GanttDependency {
                id: None,
                from: orig.from.clone(),
                to: orig.to.clone(),
                label: orig.label.clone(),
                kind: orig.kind,
                tone: orig.tone,
                color: orig.color.clone(),
                animated: orig.animated,
                line_style: orig.line_style,
                start_marker: orig.start_marker,
                end_marker: orig.end_marker,
              });
              gantt.dependencies.len() - 1
            }
          };
          let d = &mut gantt.dependencies[idx];
          std::mem::swap(&mut d.from, &mut d.to);
          std::mem::swap(&mut d.start_marker, &mut d.end_marker);
          Some(compute_edge_key_at(&gantt.dependencies, idx, |item| {
            (item.id.as_deref(), item.from.as_str(), item.to.as_str())
          }))
        } else {
          None
        }
      }
    };

    let Some(new_key) = new_key_opt else {
      self.doc = before;
      return Err(format!("Edge '{key}' could not be reversed."));
    };

    self.migrate_edge_override(key, &new_key, false, false, false, true);
    let _ = self.doc.prune_orphan_overrides();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: new_key.clone(),
      kind: EntityKind::Edge,
    }));
    self.history.push(before, format!("Reverse Edge {key}"));
    Ok(new_key)
  }

  /// Returns all semantic edges/messages/relations/transitions incident to `node_id`.
  #[must_use]
  pub fn incident_edges(&self, node_id: &str) -> Vec<IncidentEdgeInfo> {
    let label_map: HashMap<String, String> = self.connectable_node_options().into_iter().collect();
    let mut out = Vec::new();
    let mut push_item = |key: String, from: &str, to: &str, label: Option<String>| {
      if from != node_id && to != node_id {
        return;
      }
      let outgoing = from == node_id;
      let other_id = if outgoing { to } else { from }.to_owned();
      let other_label = label_map
        .get(&other_id)
        .cloned()
        .unwrap_or_else(|| other_id.clone());
      out.push(IncidentEdgeInfo {
        key,
        from_id: from.to_owned(),
        to_id: to.to_owned(),
        other_id,
        other_label,
        outgoing,
        label: label.filter(|s| !s.trim().is_empty()),
      });
    };

    let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
    let mut next_key = |id: Option<&str>, from: &str, to: &str| {
      let occ = if id.is_some() {
        0
      } else {
        let entry = pair_counts
          .entry((from.to_owned(), to.to_owned()))
          .or_insert(0);
        let c = *entry;
        *entry += 1;
        c
      };
      deterministic_edge_key(id, from, to, occ)
    };

    match &self.doc.diagram {
      Diagram::Arch(arch) => {
        for e in &arch.edges {
          let k = next_key(e.id.as_deref(), &e.from, &e.to);
          push_item(k, &e.from, &e.to, e.label.clone());
        }
      }
      Diagram::Mindmap(mm) => {
        for r in &mm.relations {
          let k = next_key(r.id.as_deref(), &r.from, &r.to);
          push_item(k, &r.from, &r.to, r.label.clone());
        }
      }
      Diagram::Sequence(seq) => {
        collect_seq_incident_edges(&seq.events, node_id, &label_map, &mut pair_counts, &mut out);
      }
      Diagram::Flowchart(flow) => {
        for e in &flow.edges {
          let k = next_key(e.id.as_deref(), &e.from, &e.to);
          push_item(k, &e.from, &e.to, e.label.clone());
        }
      }
      Diagram::Class(cd) => {
        for r in &cd.relations {
          let k = next_key(r.id.as_deref(), &r.from, &r.to);
          push_item(k, &r.from, &r.to, r.label.clone());
        }
      }
      Diagram::Er(er) => {
        for r in &er.relations {
          let k = next_key(r.id.as_deref(), &r.from, &r.to);
          push_item(k, &r.from, &r.to, r.label.clone());
        }
      }
      Diagram::State(sd) => {
        for t in &sd.transitions {
          let k = next_key(t.id.as_deref(), &t.from, &t.to);
          push_item(k, &t.from, &t.to, t.formatted_label());
        }
      }
      Diagram::C4(c4) => {
        for r in &c4.relations {
          let k = next_key(r.id.as_deref(), &r.from, &r.to);
          push_item(k, &r.from, &r.to, r.formatted_label());
        }
      }
      Diagram::Gantt(gantt) => {
        for d in gantt.effective_dependencies() {
          push_item(d.key, &d.from, &d.to, d.label);
        }
      }
    }

    out
  }

  /// Disconnects (deletes) all edges/messages/relations incident to `node_id` in ONE
  /// atomic Undo step while keeping every node at exact 0px delta.
  pub fn disconnect_node_edges(&mut self, node_id: &str) -> Result<usize, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let before = self.doc.clone();
    self.pin_all_node_positions(false);

    let removed = match &mut self.doc.diagram {
      Diagram::Arch(arch) => {
        let prev = arch.edges.len();
        arch
          .edges
          .retain(|e| e.from != id && e.to != id && e.via.as_deref() != Some(id));
        prev - arch.edges.len()
      }
      Diagram::Mindmap(mm) => {
        let prev = mm.relations.len();
        mm.relations.retain(|r| r.from != id && r.to != id);
        prev - mm.relations.len()
      }
      Diagram::Sequence(seq) => {
        let count = prune_seq_messages_for_participant(&mut seq.events, id);
        if seq.events.is_empty() {
          self.doc = before;
          return Err(
            "Cannot disconnect all messages from this participant because no sequence events would remain."
              .to_owned(),
          );
        }
        count
      }
      Diagram::Flowchart(flow) => {
        let prev = flow.edges.len();
        flow.edges.retain(|e| e.from != id && e.to != id);
        prev - flow.edges.len()
      }
      Diagram::Class(cd) => {
        let prev = cd.relations.len();
        cd.relations.retain(|r| r.from != id && r.to != id);
        prev - cd.relations.len()
      }
      Diagram::Er(er) => {
        let prev = er.relations.len();
        er.relations.retain(|r| r.from != id && r.to != id);
        prev - er.relations.len()
      }
      Diagram::State(sd) => {
        let prev = sd.transitions.len();
        sd.transitions.retain(|t| t.from != id && t.to != id);
        prev - sd.transitions.len()
      }
      Diagram::C4(c4) => {
        let prev = c4.relations.len();
        c4.relations.retain(|r| r.from != id && r.to != id);
        prev - c4.relations.len()
      }
      Diagram::Gantt(gantt) => {
        let prev = gantt.effective_dependencies().len();
        gantt.dependencies.retain(|d| d.from != id && d.to != id);
        for t in &mut gantt.tasks {
          if t.id == id {
            t.after.clear();
          } else {
            t.after.retain(|p| p != id);
          }
        }
        prev.saturating_sub(gantt.effective_dependencies().len())
      }
    };

    if removed == 0 {
      self.doc = before;
      return Ok(0);
    }

    let _ = self.doc.prune_orphan_overrides();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: id.to_owned(),
      kind: EntityKind::Node,
    }));
    self
      .history
      .push(before, format!("Disconnect {removed} edge(s) from {id}"));
    Ok(removed)
  }

  /// Resolves `(from_id, to_id)` for a semantic edge key across all 7 diagram kinds.
  pub(in crate::state) fn find_edge_endpoints(&self, edge_key: &str) -> Option<(String, String)> {
    match &self.doc.diagram {
      Diagram::Arch(arch) => find_edge_by_key(&arch.edges, edge_key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| (e.from.clone(), e.to.clone())),
      Diagram::Mindmap(mm) => find_edge_by_key(&mm.relations, edge_key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| (r.from.clone(), r.to.clone())),
      Diagram::Sequence(seq) => {
        let mut pair_counts = HashMap::new();
        find_seq_message(&seq.events, edge_key, &mut pair_counts)
          .map(|m| (m.from.clone(), m.to.clone()))
      }
      Diagram::Flowchart(flow) => find_edge_by_key(&flow.edges, edge_key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| (e.from.clone(), e.to.clone())),
      Diagram::Class(cd) => find_edge_by_key(&cd.relations, edge_key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| (r.from.clone(), r.to.clone())),
      Diagram::Er(er) => find_edge_by_key(&er.relations, edge_key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| (r.from.clone(), r.to.clone())),
      Diagram::State(sd) => find_edge_by_key(&sd.transitions, edge_key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .map(|t| (t.from.clone(), t.to.clone())),
      Diagram::C4(c4) => find_edge_by_key(&c4.relations, edge_key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| (r.from.clone(), r.to.clone())),
      Diagram::Gantt(gantt) => gantt
        .effective_dependencies()
        .into_iter()
        .find(|d| d.key == edge_key)
        .map(|d| (d.from, d.to)),
    }
  }

  /// Migrates an `EdgeOverride` when an edge is reconnected or reversed.
  fn migrate_edge_override(
    &mut self,
    old_key: &str,
    new_key: &str,
    clear_waypoints: bool,
    clear_from_side: bool,
    clear_to_side: bool,
    reverse: bool,
  ) {
    if let Some(mut ov) = self.doc.overrides.edges.remove(old_key) {
      if reverse {
        std::mem::swap(&mut ov.from_side, &mut ov.to_side);
        std::mem::swap(&mut ov.start_marker, &mut ov.end_marker);
        ov.waypoints.reverse();
      }
      if clear_waypoints {
        ov.waypoints.clear();
      }
      if clear_from_side {
        ov.from_side = None;
      }
      if clear_to_side {
        ov.to_side = None;
      }
      if !is_empty_edge_override(&ov) {
        self.doc.overrides.edges.insert(new_key.to_owned(), ov);
      }
    }
  }
}
