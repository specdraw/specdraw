//! Node, edge, group, and layout authoring operations on [`StudioWorkspace`].

use super::edge_style::is_empty_edge_override;
use super::*;

impl StudioWorkspace {
  /// Commits a discrete node drag delta (from `pointerup`) into `overrides.nodes[node_id]`
  /// (locking `dy = 0` for `sequence` participants) and records an Undo snapshot.
  pub fn commit_node_drag(&mut self, node_id: &str, dx: f64, dy: f64) -> Result<bool, String> {
    self.flush_pending_history();
    if !dx.is_finite() || !dy.is_finite() {
      return Ok(false);
    }
    let clean_dx = dx.round();
    let clean_dy = if self.doc.kind() == DiagramKind::Sequence {
      0.0
    } else {
      dy.round()
    };
    if clean_dx == 0.0 && clean_dy == 0.0 {
      return Ok(false);
    }
    let before = self.doc.clone();
    let is_seq = self.doc.kind() == DiagramKind::Sequence;
    let entry = self
      .doc
      .overrides
      .nodes
      .entry(node_id.to_owned())
      .or_default();
    apply_node_delta(entry, clean_dx, clean_dy, is_seq);
    if is_empty_node_override(entry) {
      self.doc.overrides.nodes.remove(node_id);
    }
    self.selected = Some(EntitySelection {
      id: node_id.to_owned(),
      kind: EntityKind::Node,
    });
    self.multi_selected_nodes = vec![node_id.to_owned()];
    self.rerender_from_doc(true)?;
    self.history.push(
      before,
      format!("Move {node_id} ({clean_dx:+.0}, {clean_dy:+.0})"),
    );
    Ok(true)
  }

  /// Replaces the active selection with a single entity (syncing `multi_selected_nodes`).
  pub fn set_single_selection(&mut self, sel: Option<EntitySelection>) {
    self.multi_selected_nodes = match &sel {
      Some(s) if s.kind == EntityKind::Node => vec![s.id.clone()],
      _ => Vec::new(),
    };
    self.selected = sel;
  }

  /// Toggles `node_id` in or out of `multi_selected_nodes` (`Shift+Click`).
  pub fn toggle_node_in_selection(&mut self, node_id: &str) {
    if self.multi_selected_nodes.is_empty()
      && let Some(ref cur) = self.selected
      && cur.kind == EntityKind::Node
    {
      self.multi_selected_nodes.push(cur.id.clone());
    }
    if let Some(pos) = self
      .multi_selected_nodes
      .iter()
      .position(|id| id == node_id)
    {
      self.multi_selected_nodes.remove(pos);
      self.selected = self.multi_selected_nodes.last().map(|id| EntitySelection {
        id: id.clone(),
        kind: EntityKind::Node,
      });
    } else {
      self.multi_selected_nodes.push(node_id.to_owned());
      self.selected = Some(EntitySelection {
        id: node_id.to_owned(),
        kind: EntityKind::Node,
      });
    }
  }

  /// Sets `multi_selected_nodes` from a marquee box or `⌘A` selection (deduplicated & validated).
  pub fn set_multi_node_selection(&mut self, ids: Vec<String>) {
    let valid: HashSet<String> = self
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();
    let mut clean = Vec::new();
    for id in ids {
      if valid.contains(&id) && !clean.contains(&id) {
        clean.push(id);
      }
    }
    self.selected = clean.first().map(|id| EntitySelection {
      id: id.clone(),
      kind: EntityKind::Node,
    });
    self.multi_selected_nodes = clean;
  }

  /// Selects all movable semantic nodes in the active diagram (`⌘A`).
  pub fn select_all_nodes(&mut self) -> usize {
    let ids: Vec<String> = self
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();
    let count = ids.len();
    self.set_multi_node_selection(ids);
    count
  }

  /// Commits a batch `(dx, dy)` drag across multiple nodes in ONE atomic Undo entry.
  pub fn commit_nodes_move(
    &mut self,
    node_ids: &[String],
    dx: f64,
    dy: f64,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    if !dx.is_finite() || !dy.is_finite() || node_ids.is_empty() {
      return Ok(false);
    }
    let clean_dx = dx.round();
    let clean_dy = if self.doc.kind() == DiagramKind::Sequence {
      0.0
    } else {
      dy.round()
    };
    if clean_dx == 0.0 && clean_dy == 0.0 {
      return Ok(false);
    }
    let mut unique = Vec::new();
    for id in node_ids {
      if !unique.contains(id) {
        unique.push(id.clone());
      }
    }
    let before = self.doc.clone();
    let is_seq = self.doc.kind() == DiagramKind::Sequence;
    for id in &unique {
      let entry = self.doc.overrides.nodes.entry(id.clone()).or_default();
      apply_node_delta(entry, clean_dx, clean_dy, is_seq);
      if is_empty_node_override(entry) {
        self.doc.overrides.nodes.remove(id);
      }
    }
    self.set_multi_node_selection(unique.clone());
    self.rerender_from_doc(true)?;
    self.history.push(
      before,
      format!(
        "Move {} nodes ({clean_dx:+.0}, {clean_dy:+.0})",
        unique.len()
      ),
    );
    Ok(true)
  }

  /// Batch-applies or clears a semantic color tone across `node_ids` in ONE atomic Undo entry.
  pub fn set_multi_node_tone(
    &mut self,
    node_ids: &[String],
    tone: Option<Tone>,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    if node_ids.is_empty() {
      return Ok(false);
    }
    let before = self.doc.clone();
    for id in node_ids {
      let entry = self.doc.overrides.nodes.entry(id.clone()).or_default();
      entry.tone = tone;
      if is_empty_node_override(entry) {
        self.doc.overrides.nodes.remove(id);
      }
    }
    if self.doc == before {
      return Ok(false);
    }
    self.rerender_from_doc(true)?;
    self
      .history
      .push(before, format!("Set Tone on {} nodes", node_ids.len()));
    Ok(true)
  }

  /// Batch-clears node overrides for all `node_ids` in ONE atomic Undo entry.
  pub fn reset_multi_node_overrides(&mut self, node_ids: &[String]) -> Result<bool, String> {
    self.flush_pending_history();
    let before = self.doc.clone();
    let mut removed = false;
    for id in node_ids {
      if self.doc.overrides.nodes.remove(id).is_some() {
        removed = true;
      }
    }
    if !removed {
      return Ok(false);
    }
    self.rerender_from_doc(true)?;
    self.history.push(
      before,
      format!("Reset Overrides ({} nodes)", node_ids.len()),
    );
    Ok(true)
  }

  /// Aligns `multi_selected_nodes` (`>= 2`) along one of 6 geometric axes in ONE atomic Undo entry.
  pub fn align_selected_nodes(&mut self, kind: NodeAlignKind) -> Result<bool, String> {
    self.flush_pending_history();
    if self.doc.kind() == DiagramKind::Sequence
      && matches!(
        kind,
        NodeAlignKind::Top | NodeAlignKind::MiddleY | NodeAlignKind::Bottom
      )
    {
      return Err(
        "Sequence participants align horizontally only (lifeline Y is fixed).".to_owned(),
      );
    }

    let items: Vec<(String, Rect)> = self
      .multi_selected_nodes
      .iter()
      .filter_map(|id| self.entity_bounds(id).map(|r| (id.clone(), r)))
      .collect();
    if items.len() < 2 {
      return Err("Select at least 2 nodes to align.".to_owned());
    }

    let min_x = items.iter().map(|(_, r)| r.x).fold(f64::INFINITY, f64::min);
    let max_r = items
      .iter()
      .map(|(_, r)| r.right())
      .fold(f64::NEG_INFINITY, f64::max);
    let min_y = items.iter().map(|(_, r)| r.y).fold(f64::INFINITY, f64::min);
    let max_b = items
      .iter()
      .map(|(_, r)| r.bottom())
      .fold(f64::NEG_INFINITY, f64::max);
    let center_x = (min_x + max_r) * 0.5;
    let middle_y = (min_y + max_b) * 0.5;

    let before = self.doc.clone();
    let is_seq = self.doc.kind() == DiagramKind::Sequence;
    let mut changed = false;
    for (id, rect) in &items {
      let (dx, dy) = match kind {
        NodeAlignKind::Left => ((min_x - rect.x).round(), 0.0),
        NodeAlignKind::CenterX => ((center_x - rect.center_x()).round(), 0.0),
        NodeAlignKind::Right => ((max_r - rect.right()).round(), 0.0),
        NodeAlignKind::Top => (0.0, (min_y - rect.y).round()),
        NodeAlignKind::MiddleY => (0.0, (middle_y - rect.center_y()).round()),
        NodeAlignKind::Bottom => (0.0, (max_b - rect.bottom()).round()),
      };
      if dx != 0.0 || dy != 0.0 {
        let entry = self.doc.overrides.nodes.entry(id.clone()).or_default();
        apply_node_delta(entry, dx, dy, is_seq);
        if is_empty_node_override(entry) {
          self.doc.overrides.nodes.remove(id);
        }
        changed = true;
      }
    }

    if !changed {
      return Ok(false);
    }
    self.rerender_from_doc(true)?;
    self
      .history
      .push(before, format!("{} ({} nodes)", kind.label(), items.len()));
    Ok(true)
  }

  /// Distributes `multi_selected_nodes` (`>= 3`) with equal spacing between outer
  /// endpoints along `axis` in ONE atomic Undo entry.
  pub fn distribute_selected_nodes(&mut self, axis: NodeDistributeAxis) -> Result<bool, String> {
    self.flush_pending_history();
    if self.doc.kind() == DiagramKind::Sequence && axis == NodeDistributeAxis::Vertical {
      return Err(
        "Sequence participants can only be distributed horizontally (lifeline Y is fixed)."
          .to_owned(),
      );
    }

    let mut items: Vec<(String, Rect)> = self
      .multi_selected_nodes
      .iter()
      .filter_map(|id| self.entity_bounds(id).map(|r| (id.clone(), r)))
      .collect();
    if items.len() < 3 {
      return Err("Select at least 3 nodes to distribute.".to_owned());
    }

    match axis {
      NodeDistributeAxis::Horizontal => {
        items.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
      }
      NodeDistributeAxis::Vertical => {
        items.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
      }
    }

    let n = items.len();
    let before = self.doc.clone();
    let mut changed = false;

    match axis {
      NodeDistributeAxis::Horizontal => {
        let first_x = items[0].1.x;
        let last_right = items[n - 1].1.right();
        let total_w: f64 = items.iter().map(|(_, r)| r.w).sum();
        let gap = ((last_right - first_x) - total_w) / ((n - 1) as f64);
        let mut cursor = first_x;
        let is_seq = self.doc.kind() == DiagramKind::Sequence;
        for (id, rect) in &items {
          let dx = (cursor - rect.x).round();
          if dx != 0.0 {
            let entry = self.doc.overrides.nodes.entry(id.clone()).or_default();
            apply_node_delta(entry, dx, 0.0, is_seq);
            if is_empty_node_override(entry) {
              self.doc.overrides.nodes.remove(id);
            }
            changed = true;
          }
          cursor += rect.w + gap;
        }
      }
      NodeDistributeAxis::Vertical => {
        let first_y = items[0].1.y;
        let last_bottom = items[n - 1].1.bottom();
        let total_h: f64 = items.iter().map(|(_, r)| r.h).sum();
        let gap = ((last_bottom - first_y) - total_h) / ((n - 1) as f64);
        let mut cursor = first_y;
        for (id, rect) in &items {
          let dy = (cursor - rect.y).round();
          if dy != 0.0 {
            let entry = self.doc.overrides.nodes.entry(id.clone()).or_default();
            apply_node_delta(entry, 0.0, dy, false);
            if is_empty_node_override(entry) {
              self.doc.overrides.nodes.remove(id);
            }
            changed = true;
          }
          cursor += rect.h + gap;
        }
      }
    }

    if !changed {
      return Ok(false);
    }
    self.rerender_from_doc(true)?;
    self
      .history
      .push(before, format!("{} ({n} nodes)", axis.label()));
    Ok(true)
  }

  /// Safely batch-deletes selected nodes in ONE atomic Undo snapshot while enforcing
  /// per-kind minimum structure invariants and pruning incident edges/overrides.
  pub fn delete_multi_nodes(&mut self, node_ids: &[String]) -> Result<usize, String> {
    self.flush_pending_history();
    if node_ids.is_empty() {
      return Err("No nodes selected to delete.".to_owned());
    }
    let before = self.doc.clone();
    self.pin_all_node_positions(true);
    let targets: Vec<String> = node_ids.to_vec();
    let mut deleted_count = 0usize;
    let saved_history_len = self.history.undo_len();

    for id in &targets {
      let sel = EntitySelection {
        id: id.clone(),
        kind: EntityKind::Node,
      };
      if self.can_delete_entity(&sel) && self.delete_entity(&sel).is_ok() {
        deleted_count += 1;
      }
    }

    if deleted_count == 0 {
      self.doc = before;
      return Err(
        "Selected nodes cannot be deleted without violating diagram minimums.".to_owned(),
      );
    }

    self.history.truncate_undo_to(saved_history_len);
    self
      .history
      .push(before, format!("Delete {deleted_count} nodes"));
    self.selected = None;
    self.multi_selected_nodes.clear();
    Ok(deleted_count)
  }

  /// Live-previews a node override change (e.g. while typing in a `NumberInput`)
  /// without pushing per-keystroke Undo entries. Captures the pre-edit baseline
  /// once so [`commit_node_override`](Self::commit_node_override) records a single
  /// atomic Undo snapshot.
  pub fn preview_node_override(&mut self, node_id: &str, next: NodeOverride) -> Result<(), String> {
    self.capture_pending_history(format!("Edit node {node_id}"));
    self.set_node_override(node_id, next, false)
  }

  /// Commits a node override edit (e.g. from `NumberInput::on_value_commit`),
  /// recording at most one Undo snapshot back to the pre-preview baseline.
  pub fn commit_node_override(&mut self, node_id: &str, next: NodeOverride) -> Result<(), String> {
    let label = format!("Edit node {node_id}");
    let baseline = match self.pending_history_before.take() {
      Some((prev, prev_label)) if prev_label == label => prev,
      Some((prev, prev_label)) => {
        if prev != self.doc {
          self.history.push(prev, prev_label);
        }
        self.doc.clone()
      }
      None => self.doc.clone(),
    };
    self.set_node_override(node_id, next, false)?;
    if self.doc != baseline {
      self.history.push(baseline, label);
    }
    Ok(())
  }

  /// Replaces a node's visual override entry (used by the Inspector controls) with Undo support.
  pub fn set_node_override(
    &mut self,
    node_id: &str,
    next: NodeOverride,
    record_history: bool,
  ) -> Result<(), String> {
    if record_history {
      self.flush_pending_history();
    }
    let before = self.doc.clone();
    if is_empty_node_override(&next) {
      self.doc.overrides.nodes.remove(node_id);
    } else {
      self.doc.overrides.nodes.insert(node_id.to_owned(), next);
    }
    if self.doc == before {
      return Ok(());
    }
    self.rerender_from_doc(true)?;
    if record_history {
      self.history.push(before, format!("Edit node {node_id}"));
    }
    Ok(())
  }

  /// Resets a single node's override back to pure semantic layout.
  pub fn reset_node_override(&mut self, node_id: &str) -> Result<bool, String> {
    self.flush_pending_history();
    if !self.doc.overrides.nodes.contains_key(node_id) {
      return Ok(false);
    }
    let before = self.doc.clone();
    self.doc.overrides.nodes.remove(node_id);
    self.rerender_from_doc(true)?;
    self.history.push(before, format!("Reset node {node_id}"));
    Ok(true)
  }

  /// Toggles `overrides.nodes[node_id].collapsed` (for mindmap subtrees) with Undo support.
  pub fn toggle_node_collapsed(&mut self, node_id: &str) -> Result<bool, String> {
    let current = self
      .doc
      .overrides
      .nodes
      .get(node_id)
      .and_then(|o| o.collapsed)
      .unwrap_or(false);
    let next_collapsed = !current;
    let mut ov = self
      .doc
      .overrides
      .nodes
      .get(node_id)
      .cloned()
      .unwrap_or_default();
    ov.collapsed = if next_collapsed { Some(true) } else { None };
    self.set_node_override(node_id, ov, true)?;
    Ok(next_collapsed)
  }

  /// Updates the document title (`meta.title`) with atomic Undo/Redo history.
  pub fn set_doc_title(&mut self, next_title: &str) -> Result<bool, String> {
    self.flush_pending_history();
    let trimmed = next_title.trim();
    if trimmed.is_empty() {
      return Err("Document title cannot be empty.".to_owned());
    }
    if self.doc.meta.title == trimmed {
      return Ok(false);
    }
    let before = self.doc.clone();
    self.doc.meta.title = trimmed.to_owned();
    self.rerender_from_doc(true)?;
    self.history.push(before, "Rename document title");
    Ok(true)
  }

  /// Reads the editable display text fields for any selected node, edge, group, or layer
  /// across all 7 diagram kinds.
  #[must_use]
  pub fn entity_text_fields(&self, sel: &EntitySelection) -> Option<EntityTextFields> {
    let (clean_id, eff_kind) = normalize_entity_target(sel);
    match (&self.doc.diagram, eff_kind) {
      (Diagram::Arch(arch), EntityKind::Node) => {
        for layer in &arch.layers {
          if let Some(n) = layer.nodes.iter().find(|n| n.id == clean_id) {
            return Some(EntityTextFields {
              primary_label_title: "Node Title",
              primary: n.title.clone(),
              allow_empty_primary: false,
              secondary_label_title: Some("Subtitle"),
              secondary: n.subtitle.clone(),
            });
          }
        }
        None
      }
      (Diagram::Arch(arch), EntityKind::Layer) => arch
        .layers
        .iter()
        .find(|l| l.id == clean_id)
        .map(|l| EntityTextFields {
          primary_label_title: "Layer Name",
          primary: l.name.clone(),
          allow_empty_primary: false,
          secondary_label_title: None,
          secondary: None,
        }),
      (Diagram::Arch(arch), EntityKind::Edge) => find_edge_by_key(&arch.edges, clean_id, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| EntityTextFields {
        primary_label_title: "Edge Label",
        primary: e.label.clone().unwrap_or_default(),
        allow_empty_primary: true,
        secondary_label_title: None,
        secondary: None,
      }),
      (Diagram::Mindmap(mm), EntityKind::Node) => {
        find_mindmap_node(&mm.root, clean_id).map(|n| EntityTextFields {
          primary_label_title: "Node Title",
          primary: n.title.clone(),
          allow_empty_primary: false,
          secondary_label_title: Some("Note"),
          secondary: n.note.clone(),
        })
      }
      (Diagram::Mindmap(mm), EntityKind::Edge) => find_edge_by_key(&mm.relations, clean_id, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| EntityTextFields {
        primary_label_title: "Relation Label",
        primary: r.label.clone().unwrap_or_default(),
        allow_empty_primary: true,
        secondary_label_title: None,
        secondary: None,
      }),
      (Diagram::Sequence(seq), EntityKind::Node) => seq
        .participants
        .iter()
        .find(|p| p.id == clean_id)
        .map(|p| EntityTextFields {
          primary_label_title: "Participant Label",
          primary: p.label.clone(),
          allow_empty_primary: false,
          secondary_label_title: Some("Subtitle"),
          secondary: p.subtitle.clone(),
        }),
      (Diagram::Sequence(seq), EntityKind::Edge) => {
        let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
        find_seq_message(&seq.events, clean_id, &mut pair_counts).map(|m| EntityTextFields {
          primary_label_title: "Message Label",
          primary: m.label.clone(),
          allow_empty_primary: false,
          secondary_label_title: None,
          secondary: None,
        })
      }
      (Diagram::Flowchart(flow), EntityKind::Node) => flow
        .nodes
        .iter()
        .find(|n| n.id == clean_id)
        .map(|n| EntityTextFields {
          primary_label_title: "Node Label",
          primary: n.label.clone(),
          allow_empty_primary: false,
          secondary_label_title: Some("Subtitle"),
          secondary: n.subtitle.clone(),
        }),
      (Diagram::Flowchart(flow), EntityKind::Group) => flow
        .groups
        .iter()
        .find(|g| g.id == clean_id)
        .map(|g| EntityTextFields {
          primary_label_title: "Group Title",
          primary: g.title.clone(),
          allow_empty_primary: false,
          secondary_label_title: None,
          secondary: None,
        }),
      (Diagram::Flowchart(flow), EntityKind::Edge) => {
        find_edge_by_key(&flow.edges, clean_id, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        })
        .map(|e| EntityTextFields {
          primary_label_title: "Edge Label",
          primary: e.label.clone().unwrap_or_default(),
          allow_empty_primary: true,
          secondary_label_title: None,
          secondary: None,
        })
      }
      (Diagram::Class(cd), EntityKind::Node) => {
        cd.classes
          .iter()
          .find(|c| c.id == clean_id)
          .map(|c| EntityTextFields {
            primary_label_title: "Class Name",
            primary: c.name.clone(),
            allow_empty_primary: false,
            secondary_label_title: None,
            secondary: None,
          })
      }
      (Diagram::Class(cd), EntityKind::Group) => {
        cd.packages
          .iter()
          .find(|p| p.id == clean_id)
          .map(|p| EntityTextFields {
            primary_label_title: "Package Title",
            primary: p.title.clone(),
            allow_empty_primary: false,
            secondary_label_title: None,
            secondary: None,
          })
      }
      (Diagram::Class(cd), EntityKind::Edge) => find_edge_by_key(&cd.relations, clean_id, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| EntityTextFields {
        primary_label_title: "Relation Label",
        primary: r.label.clone().unwrap_or_default(),
        allow_empty_primary: true,
        secondary_label_title: None,
        secondary: None,
      }),
      (Diagram::Er(er), EntityKind::Node) => {
        er.entities
          .iter()
          .find(|e| e.id == clean_id)
          .map(|e| EntityTextFields {
            primary_label_title: "Entity Name",
            primary: e.name.clone(),
            allow_empty_primary: false,
            secondary_label_title: Some("Subtitle"),
            secondary: e.subtitle.clone(),
          })
      }
      (Diagram::Er(er), EntityKind::Group) => {
        er.groups
          .iter()
          .find(|g| g.id == clean_id)
          .map(|g| EntityTextFields {
            primary_label_title: "Group Title",
            primary: g.title.clone(),
            allow_empty_primary: false,
            secondary_label_title: None,
            secondary: None,
          })
      }
      (Diagram::Er(er), EntityKind::Edge) => find_edge_by_key(&er.relations, clean_id, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| EntityTextFields {
        primary_label_title: "Relation Label",
        primary: r.label.clone().unwrap_or_default(),
        allow_empty_primary: true,
        secondary_label_title: None,
        secondary: None,
      }),
      (Diagram::State(sd), EntityKind::Node) => {
        sd.states
          .iter()
          .find(|s| s.id == clean_id)
          .map(|s| EntityTextFields {
            primary_label_title: "State Label",
            primary: s.label.clone(),
            allow_empty_primary: false,
            secondary_label_title: None,
            secondary: None,
          })
      }
      (Diagram::State(sd), EntityKind::Group) => {
        sd.regions
          .iter()
          .find(|r| r.id == clean_id)
          .map(|r| EntityTextFields {
            primary_label_title: "Region Title",
            primary: r.title.clone(),
            allow_empty_primary: false,
            secondary_label_title: None,
            secondary: None,
          })
      }
      (Diagram::State(sd), EntityKind::Edge) => find_edge_by_key(&sd.transitions, clean_id, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .map(|t| EntityTextFields {
        primary_label_title: "Transition Event",
        primary: t.event.clone().unwrap_or_default(),
        allow_empty_primary: true,
        secondary_label_title: Some("Guard"),
        secondary: t.guard.clone(),
      }),
      (Diagram::C4(c4), EntityKind::Node) => {
        c4.elements
          .iter()
          .find(|e| e.id == clean_id)
          .map(|e| EntityTextFields {
            primary_label_title: "Element Name",
            primary: e.name.clone(),
            allow_empty_primary: false,
            secondary_label_title: Some("Description"),
            secondary: e.description.clone(),
          })
      }
      (Diagram::C4(c4), EntityKind::Group) => {
        c4.boundaries
          .iter()
          .find(|b| b.id == clean_id)
          .map(|b| EntityTextFields {
            primary_label_title: "Boundary Title",
            primary: b.title.clone(),
            allow_empty_primary: false,
            secondary_label_title: None,
            secondary: None,
          })
      }
      (Diagram::C4(c4), EntityKind::Edge) => find_edge_by_key(&c4.relations, clean_id, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| EntityTextFields {
        primary_label_title: "Relation Label",
        primary: r.label.clone().unwrap_or_default(),
        allow_empty_primary: true,
        secondary_label_title: Some("Protocol / Technology"),
        secondary: r.technology.clone(),
      }),
      (Diagram::Gantt(gantt), EntityKind::Node) => gantt
        .tasks
        .iter()
        .find(|t| t.id == clean_id)
        .map(|t| EntityTextFields {
          primary_label_title: "Task Label",
          primary: t.label.clone(),
          allow_empty_primary: false,
          secondary_label_title: Some("Owner / Tag"),
          secondary: t.owner.clone(),
        }),
      (Diagram::Gantt(gantt), EntityKind::Group) => gantt
        .sections
        .iter()
        .find(|s| s.id == clean_id)
        .map(|s| EntityTextFields {
          primary_label_title: "Section Title",
          primary: s.title.clone(),
          allow_empty_primary: false,
          secondary_label_title: None,
          secondary: None,
        }),
      (Diagram::Gantt(gantt), EntityKind::Edge) => gantt
        .effective_dependencies()
        .into_iter()
        .find(|d| d.key == clean_id)
        .map(|d| EntityTextFields {
          primary_label_title: "Dependency Label",
          primary: d.label.unwrap_or_default(),
          allow_empty_primary: true,
          secondary_label_title: None,
          secondary: None,
        }),
      _ => None,
    }
  }

  /// Renames a node, edge, group, or layer's display text (and optional secondary text)
  /// across all 7 diagram kinds while keeping its stable `id`, edges, and `overrides` intact.
  pub fn rename_entity(
    &mut self,
    sel: &EntitySelection,
    primary: &str,
    secondary: Option<&str>,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let current = self
      .entity_text_fields(sel)
      .ok_or_else(|| format!("Selected entity '{}' is not directly renameable.", sel.id))?;
    let next_primary = primary.trim();
    if !current.allow_empty_primary && next_primary.is_empty() {
      return Err(format!("{} cannot be empty.", current.primary_label_title));
    }
    let next_secondary = secondary
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    let primary_changed = current.primary != next_primary;
    let secondary_changed = current.secondary_label_title.is_some()
      && secondary.is_some()
      && current.secondary != next_secondary;
    if !primary_changed && !secondary_changed {
      return Ok(false);
    }

    let before = self.doc.clone();
    let (clean_id, eff_kind) = normalize_entity_target(sel);
    let opt_primary = (!next_primary.is_empty()).then(|| next_primary.to_owned());

    let updated = match (&mut self.doc.diagram, eff_kind) {
      (Diagram::Arch(arch), EntityKind::Node) => {
        let mut found = false;
        for layer in &mut arch.layers {
          if let Some(n) = layer.nodes.iter_mut().find(|n| n.id == clean_id) {
            n.title = next_primary.to_owned();
            if secondary.is_some() {
              n.subtitle = next_secondary.clone();
            }
            found = true;
            break;
          }
        }
        found
      }
      (Diagram::Arch(arch), EntityKind::Layer) => {
        if let Some(l) = arch.layers.iter_mut().find(|l| l.id == clean_id) {
          l.name = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::Arch(arch), EntityKind::Edge) => {
        if let Some(e) = find_edge_by_key_mut(&mut arch.edges, clean_id, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        }) {
          e.label = opt_primary;
          true
        } else {
          false
        }
      }
      (Diagram::Mindmap(mm), EntityKind::Node) => {
        if let Some(n) = find_mindmap_node_mut(&mut mm.root, clean_id) {
          n.title = next_primary.to_owned();
          if secondary.is_some() {
            n.note = next_secondary.clone();
          }
          true
        } else {
          false
        }
      }
      (Diagram::Mindmap(mm), EntityKind::Edge) => {
        if let Some(r) = find_edge_by_key_mut(&mut mm.relations, clean_id, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) {
          r.label = opt_primary;
          true
        } else {
          false
        }
      }
      (Diagram::Sequence(seq), EntityKind::Node) => {
        if let Some(p) = seq.participants.iter_mut().find(|p| p.id == clean_id) {
          p.label = next_primary.to_owned();
          if secondary.is_some() {
            p.subtitle = next_secondary.clone();
          }
          true
        } else {
          false
        }
      }
      (Diagram::Sequence(seq), EntityKind::Edge) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        if let Some(m) = find_seq_message_mut(&mut seq.events, clean_id, &mut pair_counts) {
          m.label = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::Flowchart(flow), EntityKind::Node) => {
        if let Some(n) = flow.nodes.iter_mut().find(|n| n.id == clean_id) {
          n.label = next_primary.to_owned();
          if secondary.is_some() {
            n.subtitle = next_secondary.clone();
          }
          true
        } else {
          false
        }
      }
      (Diagram::Flowchart(flow), EntityKind::Group) => {
        if let Some(g) = flow.groups.iter_mut().find(|g| g.id == clean_id) {
          g.title = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::Flowchart(flow), EntityKind::Edge) => {
        if let Some(e) = find_edge_by_key_mut(&mut flow.edges, clean_id, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        }) {
          e.label = opt_primary;
          true
        } else {
          false
        }
      }
      (Diagram::Class(cd), EntityKind::Node) => {
        if let Some(c) = cd.classes.iter_mut().find(|c| c.id == clean_id) {
          c.name = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::Class(cd), EntityKind::Group) => {
        if let Some(p) = cd.packages.iter_mut().find(|p| p.id == clean_id) {
          p.title = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::Class(cd), EntityKind::Edge) => {
        if let Some(r) = find_edge_by_key_mut(&mut cd.relations, clean_id, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) {
          r.label = opt_primary;
          true
        } else {
          false
        }
      }
      (Diagram::Er(er), EntityKind::Node) => {
        if let Some(e) = er.entities.iter_mut().find(|e| e.id == clean_id) {
          e.name = next_primary.to_owned();
          if secondary.is_some() {
            e.subtitle = next_secondary.clone();
          }
          true
        } else {
          false
        }
      }
      (Diagram::Er(er), EntityKind::Group) => {
        if let Some(g) = er.groups.iter_mut().find(|g| g.id == clean_id) {
          g.title = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::Er(er), EntityKind::Edge) => {
        if let Some(r) = find_edge_by_key_mut(&mut er.relations, clean_id, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) {
          r.label = opt_primary;
          true
        } else {
          false
        }
      }
      (Diagram::State(sd), EntityKind::Node) => {
        if let Some(s) = sd.states.iter_mut().find(|s| s.id == clean_id) {
          s.label = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::State(sd), EntityKind::Group) => {
        if let Some(r) = sd.regions.iter_mut().find(|r| r.id == clean_id) {
          r.title = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::State(sd), EntityKind::Edge) => {
        if let Some(t) = find_edge_by_key_mut(&mut sd.transitions, clean_id, |t| {
          (t.id.as_deref(), t.from.as_str(), t.to.as_str())
        }) {
          t.event = opt_primary;
          if secondary.is_some() {
            t.guard = next_secondary.clone();
          }
          true
        } else {
          false
        }
      }
      (Diagram::C4(c4), EntityKind::Node) => {
        if let Some(el) = c4.elements.iter_mut().find(|e| e.id == clean_id) {
          el.name = next_primary.to_owned();
          if secondary.is_some() {
            el.description = next_secondary.clone();
          }
          true
        } else {
          false
        }
      }
      (Diagram::C4(c4), EntityKind::Group) => {
        if let Some(b) = c4.boundaries.iter_mut().find(|b| b.id == clean_id) {
          b.title = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::C4(c4), EntityKind::Edge) => {
        if let Some(r) = find_edge_by_key_mut(&mut c4.relations, clean_id, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) {
          r.label = opt_primary;
          if secondary.is_some() {
            r.technology = next_secondary.clone();
          }
          true
        } else {
          false
        }
      }
      (Diagram::Gantt(gantt), EntityKind::Node) => {
        if let Some(t) = gantt.tasks.iter_mut().find(|t| t.id == clean_id) {
          t.label = next_primary.to_owned();
          if secondary.is_some() {
            t.owner = next_secondary.clone();
          }
          true
        } else {
          false
        }
      }
      (Diagram::Gantt(gantt), EntityKind::Group) => {
        if let Some(s) = gantt.sections.iter_mut().find(|s| s.id == clean_id) {
          s.title = next_primary.to_owned();
          true
        } else {
          false
        }
      }
      (Diagram::Gantt(gantt), EntityKind::Edge) => {
        if let Some(dep) = upsert_gantt_dep_mut(gantt, clean_id) {
          dep.label = opt_primary;
          true
        } else {
          false
        }
      }
      _ => false,
    };

    if !updated {
      self.doc = before;
      return Err(format!("Could not find entity '{}' to rename.", sel.id));
    }

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(before, format!("Rename {}", sel.id));
    Ok(true)
  }

  /// Returns `true` when `sel` refers to a node or edge that can be safely deleted
  /// without violating diagram-level minimum invariants (e.g. mindmap root, last node).
  #[must_use]
  pub fn can_delete_entity(&self, sel: &EntitySelection) -> bool {
    let (clean_id, eff_kind) = normalize_entity_target(sel);
    match (&self.doc.diagram, eff_kind) {
      (Diagram::Arch(arch), EntityKind::Node) => {
        let total: usize = arch.layers.iter().map(|l| l.nodes.len()).sum();
        total > 1
          && arch
            .layers
            .iter()
            .any(|l| l.nodes.iter().any(|n| n.id == clean_id))
      }
      (Diagram::Arch(arch), EntityKind::Edge) => find_edge_by_key(&arch.edges, clean_id, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .is_some(),
      (Diagram::Mindmap(mm), EntityKind::Node) => {
        clean_id != mm.root.id && find_mindmap_node(&mm.root, clean_id).is_some()
      }
      (Diagram::Mindmap(mm), EntityKind::Edge) => find_edge_by_key(&mm.relations, clean_id, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .is_some(),
      (Diagram::Sequence(seq), EntityKind::Node) => {
        seq.participants.len() > 1 && seq.participants.iter().any(|p| p.id == clean_id)
      }
      (Diagram::Sequence(seq), EntityKind::Edge) => {
        let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
        find_seq_message(&seq.events, clean_id, &mut pair_counts).is_some()
      }
      (Diagram::Flowchart(flow), EntityKind::Node) => {
        flow.nodes.len() > 1 && flow.nodes.iter().any(|n| n.id == clean_id)
      }
      (Diagram::Flowchart(flow), EntityKind::Edge) => {
        find_edge_by_key(&flow.edges, clean_id, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        })
        .is_some()
      }
      (Diagram::Class(cd), EntityKind::Node) => {
        cd.classes.len() > 1 && cd.classes.iter().any(|c| c.id == clean_id)
      }
      (Diagram::Class(cd), EntityKind::Edge) => find_edge_by_key(&cd.relations, clean_id, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .is_some(),
      (Diagram::Er(er), EntityKind::Node) => {
        er.entities.len() > 1 && er.entities.iter().any(|e| e.id == clean_id)
      }
      (Diagram::Er(er), EntityKind::Edge) => find_edge_by_key(&er.relations, clean_id, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .is_some(),
      (Diagram::State(sd), EntityKind::Node) => {
        sd.states.len() > 1 && sd.states.iter().any(|s| s.id == clean_id)
      }
      (Diagram::State(sd), EntityKind::Edge) => find_edge_by_key(&sd.transitions, clean_id, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .is_some(),
      (Diagram::C4(c4), EntityKind::Node) => {
        c4.elements.len() > 1 && c4.elements.iter().any(|e| e.id == clean_id)
      }
      (Diagram::C4(c4), EntityKind::Edge) => find_edge_by_key(&c4.relations, clean_id, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .is_some(),
      (Diagram::Gantt(gantt), EntityKind::Node) => {
        gantt.tasks.len() > 1 && gantt.tasks.iter().any(|t| t.id == clean_id)
      }
      (Diagram::Gantt(gantt), EntityKind::Edge) => gantt
        .effective_dependencies()
        .iter()
        .any(|d| d.key == clean_id),
      _ => false,
    }
  }

  /// Safely deletes a selected node or edge across all 7 diagram kinds, cascade-removing
  /// incident edges/relations and stale `overrides`, with atomic rollback on constraint
  /// violation and single-step `HistoryStack` Undo support.
  pub fn delete_entity(&mut self, sel: &EntitySelection) -> Result<DeleteOutcome, String> {
    self.flush_pending_history();
    let (clean_id_ref, eff_kind) = normalize_entity_target(sel);
    let clean_id = clean_id_ref.to_owned();
    let before = self.doc.clone();
    self.pin_all_node_positions(eff_kind == EntityKind::Node);
    let mut removed_edges = 0usize;

    let deleted = match (&mut self.doc.diagram, eff_kind) {
      (Diagram::Arch(arch), EntityKind::Node) => {
        let total: usize = arch.layers.iter().map(|l| l.nodes.len()).sum();
        if total <= 1 {
          self.doc = before;
          return Err("Cannot delete the last remaining node in the diagram.".to_owned());
        }
        let mut found = false;
        let mut emptied_layers: HashSet<String> = HashSet::new();
        for layer in &mut arch.layers {
          let before_len = layer.nodes.len();
          layer.nodes.retain(|n| n.id != clean_id);
          if layer.nodes.len() < before_len {
            found = true;
          }
          for n in &mut layer.nodes {
            n.enclose.retain(|enc| enc != &clean_id);
          }
          if layer.nodes.is_empty() {
            emptied_layers.insert(format!("layer:{}", layer.id));
          }
        }
        if found {
          arch.layers.retain(|l| !l.nodes.is_empty());
          let prev_edges = arch.edges.len();
          arch.edges.retain(|e| {
            e.from != clean_id
              && e.to != clean_id
              && e.via.as_deref() != Some(clean_id.as_str())
              && !emptied_layers.contains(&e.from)
              && !emptied_layers.contains(&e.to)
          });
          removed_edges = prev_edges - arch.edges.len();
        }
        found
      }
      (Diagram::Arch(arch), EntityKind::Edge) => {
        let removed = remove_edge_by_key(&mut arch.edges, &clean_id, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        });
        if removed {
          removed_edges = 1;
        }
        removed
      }
      (Diagram::Mindmap(mm), EntityKind::Node) => {
        if clean_id == mm.root.id {
          self.doc = before;
          return Err("Cannot delete the root node of a mindmap.".to_owned());
        }
        let mut removed_ids = HashSet::new();
        let found = remove_mindmap_subtree(&mut mm.root, &clean_id, &mut removed_ids);
        if found {
          let prev_rels = mm.relations.len();
          mm.relations
            .retain(|r| !removed_ids.contains(&r.from) && !removed_ids.contains(&r.to));
          removed_edges = prev_rels - mm.relations.len();
        }
        found
      }
      (Diagram::Mindmap(mm), EntityKind::Edge) => {
        let removed = remove_edge_by_key(&mut mm.relations, &clean_id, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        });
        if removed {
          removed_edges = 1;
        }
        removed
      }
      (Diagram::Sequence(seq), EntityKind::Node) => {
        if seq.participants.len() <= 1 {
          self.doc = before;
          return Err("Cannot delete the last remaining participant.".to_owned());
        }
        let before_len = seq.participants.len();
        seq.participants.retain(|p| p.id != clean_id);
        let found = seq.participants.len() < before_len;
        if found {
          removed_edges = prune_seq_events_for_participant(&mut seq.events, &clean_id);
          if seq.events.is_empty() {
            self.doc = before;
            return Err(
              "Cannot delete this participant because no sequence events would remain.".to_owned(),
            );
          }
        }
        found
      }
      (Diagram::Sequence(seq), EntityKind::Edge) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        let removed = remove_seq_message_by_key(&mut seq.events, &clean_id, &mut pair_counts);
        if removed {
          if seq.events.is_empty() {
            self.doc = before;
            return Err("Cannot delete the last remaining event in a sequence diagram.".to_owned());
          }
          removed_edges = 1;
        }
        removed
      }
      (Diagram::Flowchart(flow), EntityKind::Node) => {
        if flow.nodes.len() <= 1 {
          self.doc = before;
          return Err("Cannot delete the last remaining node in the flowchart.".to_owned());
        }
        let before_len = flow.nodes.len();
        flow.nodes.retain(|n| n.id != clean_id);
        let found = flow.nodes.len() < before_len;
        if found {
          let prev_edges = flow.edges.len();
          flow
            .edges
            .retain(|e| e.from != clean_id && e.to != clean_id);
          removed_edges = prev_edges - flow.edges.len();
        }
        found
      }
      (Diagram::Flowchart(flow), EntityKind::Edge) => {
        let removed = remove_edge_by_key(&mut flow.edges, &clean_id, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        });
        if removed {
          removed_edges = 1;
        }
        removed
      }
      (Diagram::Class(cd), EntityKind::Node) => {
        if cd.classes.len() <= 1 {
          self.doc = before;
          return Err("Cannot delete the last remaining class in the diagram.".to_owned());
        }
        let before_len = cd.classes.len();
        cd.classes.retain(|c| c.id != clean_id);
        let found = cd.classes.len() < before_len;
        if found {
          let prev_rels = cd.relations.len();
          cd.relations
            .retain(|r| r.from != clean_id && r.to != clean_id);
          removed_edges = prev_rels - cd.relations.len();
        }
        found
      }
      (Diagram::Class(cd), EntityKind::Edge) => {
        let removed = remove_edge_by_key(&mut cd.relations, &clean_id, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        });
        if removed {
          removed_edges = 1;
        }
        removed
      }
      (Diagram::Er(er), EntityKind::Node) => {
        if er.entities.len() <= 1 {
          self.doc = before;
          return Err("Cannot delete the last remaining entity in the ER diagram.".to_owned());
        }
        let before_len = er.entities.len();
        er.entities.retain(|e| e.id != clean_id);
        let found = er.entities.len() < before_len;
        if found {
          let prev_rels = er.relations.len();
          er.relations
            .retain(|r| r.from != clean_id && r.to != clean_id);
          removed_edges = prev_rels - er.relations.len();
        }
        found
      }
      (Diagram::Er(er), EntityKind::Edge) => {
        let removed = remove_edge_by_key(&mut er.relations, &clean_id, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        });
        if removed {
          removed_edges = 1;
        }
        removed
      }
      (Diagram::State(sd), EntityKind::Node) => {
        if sd.states.len() <= 1 {
          self.doc = before;
          return Err("Cannot delete the last remaining state in the diagram.".to_owned());
        }
        let before_len = sd.states.len();
        sd.states.retain(|s| s.id != clean_id);
        let found = sd.states.len() < before_len;
        if found {
          let prev_tr = sd.transitions.len();
          sd.transitions
            .retain(|t| t.from != clean_id && t.to != clean_id);
          removed_edges = prev_tr - sd.transitions.len();
        }
        found
      }
      (Diagram::State(sd), EntityKind::Edge) => {
        let removed = remove_edge_by_key(&mut sd.transitions, &clean_id, |t| {
          (t.id.as_deref(), t.from.as_str(), t.to.as_str())
        });
        if removed {
          removed_edges = 1;
        }
        removed
      }
      (Diagram::C4(c4), EntityKind::Node) => {
        if c4.elements.len() <= 1 {
          self.doc = before;
          return Err("Cannot delete the last remaining element in the C4 diagram.".to_owned());
        }
        let before_len = c4.elements.len();
        c4.elements.retain(|e| e.id != clean_id);
        let found = c4.elements.len() < before_len;
        if found {
          let prev_rels = c4.relations.len();
          c4.relations
            .retain(|r| r.from != clean_id && r.to != clean_id);
          removed_edges = prev_rels - c4.relations.len();
        }
        found
      }
      (Diagram::C4(c4), EntityKind::Edge) => {
        let removed = remove_edge_by_key(&mut c4.relations, &clean_id, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        });
        if removed {
          removed_edges = 1;
        }
        removed
      }
      (Diagram::Gantt(gantt), EntityKind::Node) => {
        if gantt.tasks.len() <= 1 {
          self.doc = before;
          return Err("Cannot delete the last remaining task in the Gantt diagram.".to_owned());
        }
        let prev_eff = gantt.effective_dependencies().len();
        let before_len = gantt.tasks.len();
        gantt.tasks.retain(|t| t.id != clean_id);
        let found = gantt.tasks.len() < before_len;
        if found {
          for t in &mut gantt.tasks {
            t.after.retain(|p| p != &clean_id);
          }
          gantt
            .dependencies
            .retain(|d| d.from != clean_id && d.to != clean_id);
          let next_eff = gantt.effective_dependencies().len();
          removed_edges = prev_eff.saturating_sub(next_eff);
        }
        found
      }
      (Diagram::Gantt(gantt), EntityKind::Edge) => {
        if let Some(target_dep) = gantt
          .effective_dependencies()
          .into_iter()
          .find(|d| d.key == clean_id)
        {
          if let Some(idx) = target_dep.explicit_index {
            gantt.dependencies.remove(idx);
          }
          if let Some(to_task) = gantt.tasks.iter_mut().find(|t| t.id == target_dep.to) {
            to_task.after.retain(|p| p != &target_dep.from);
          }
          removed_edges = 1;
          true
        } else {
          false
        }
      }
      _ => false,
    };

    if !deleted {
      self.doc = before;
      return Err(format!("Selected entity '{}' cannot be deleted.", sel.id));
    }

    // Cascade-clean overrides for the deleted node and any removed edges so zero orphan warnings linger.
    let _ = self.doc.prune_orphan_overrides();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.selected = None;
    self.multi_selected_nodes.clear();
    self
      .history
      .push(before, format!("Delete {} {}", eff_kind.label(), clean_id));
    Ok(DeleteOutcome {
      id: clean_id,
      kind: eff_kind,
      removed_edges,
    })
  }

  /// Returns `(id, label)` pairs for all connectable nodes / participants / classes /
  /// entities / states in the active diagram, used by the Studio "Connect to…" UI.
  #[must_use]
  pub fn connectable_node_options(&self) -> Vec<(String, String)> {
    let mut out = Vec::new();
    match &self.doc.diagram {
      Diagram::Arch(arch) => {
        for layer in &arch.layers {
          for node in &layer.nodes {
            out.push((node.id.clone(), node.title.clone()));
          }
        }
      }
      Diagram::Mindmap(mm) => {
        collect_mindmap_node_options(&mm.root, &mut out);
      }
      Diagram::Sequence(seq) => {
        for p in &seq.participants {
          out.push((p.id.clone(), p.label.clone()));
        }
      }
      Diagram::Flowchart(flow) => {
        for n in &flow.nodes {
          out.push((n.id.clone(), n.label.clone()));
        }
      }
      Diagram::Class(cd) => {
        for c in &cd.classes {
          out.push((c.id.clone(), c.name.clone()));
        }
      }
      Diagram::Er(er) => {
        for e in &er.entities {
          out.push((e.id.clone(), e.name.clone()));
        }
      }
      Diagram::State(sd) => {
        for s in &sd.states {
          out.push((s.id.clone(), s.label.clone()));
        }
      }
      Diagram::C4(c4) => {
        for el in &c4.elements {
          out.push((el.id.clone(), el.name.clone()));
        }
      }
      Diagram::Gantt(gantt) => {
        for t in &gantt.tasks {
          out.push((t.id.clone(), t.label.clone()));
        }
      }
    }
    out
  }

  /// Snapshots every semantic node's current pre-expansion top-left canvas coordinate
  /// into `doc.overrides.nodes` so topology edits (deleting/adding/rewiring edges or
  /// adding/deleting nodes) leave all untouched nodes at exact 0.0px delta.
  pub(super) fn pin_all_node_positions(&mut self, preserve_arch_auto_widths: bool) {
    let valid_ids: HashSet<String> = self
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();
    let is_seq = self.doc.kind() == DiagramKind::Sequence;
    let ox = self.rendered.scene.origin_shift_x;
    let oy = self.rendered.scene.origin_shift_y;
    let mut arch_auto_span_ids: HashSet<String> = HashSet::new();
    if preserve_arch_auto_widths && let Diagram::Arch(arch) = &self.doc.diagram {
      for layer in &arch.layers {
        for n in &layer.nodes {
          if n.span.is_none() && n.enclose.is_empty() {
            arch_auto_span_ids.insert(n.id.clone());
          }
        }
      }
    }
    for node in &self.rendered.scene.nodes {
      if node.is_container || !valid_ids.contains(&node.id) {
        continue;
      }
      let entry = self.doc.overrides.nodes.entry(node.id.clone()).or_default();
      entry.x = Some(node.rect.x - ox);
      entry.dx = 0.0;
      if !is_seq {
        entry.y = Some(node.rect.y - oy);
        entry.dy = 0.0;
      }
      if arch_auto_span_ids.contains(&node.id) && entry.width.is_none() {
        entry.width = Some(node.rect.w);
      }
    }
  }

  /// Returns `true` if any node has pinned `(x, y)` coordinates or non-zero `(dx, dy)`
  /// drag offsets, or any edge has manual waypoints (enables `Auto-Layout`).
  #[must_use]
  pub fn has_positional_overrides(&self) -> bool {
    self.doc.overrides.nodes.values().any(|ov| {
      ov.x.is_some() || ov.y.is_some() || ov.dx.abs() > f64::EPSILON || ov.dy.abs() > f64::EPSILON
    }) || self
      .doc
      .overrides
      .edges
      .values()
      .any(|ov| !ov.waypoints.is_empty())
  }

  fn clear_positional_overrides_in_place(&mut self) -> bool {
    let mut changed = false;

    let mut empty_nodes = Vec::new();
    for (id, ov) in &mut self.doc.overrides.nodes {
      if ov.x.is_some()
        || ov.y.is_some()
        || ov.dx.abs() > f64::EPSILON
        || ov.dy.abs() > f64::EPSILON
      {
        ov.x = None;
        ov.y = None;
        ov.dx = 0.0;
        ov.dy = 0.0;
        changed = true;
      }
      if is_empty_node_override(ov) {
        empty_nodes.push(id.clone());
      }
    }
    for id in empty_nodes {
      self.doc.overrides.nodes.remove(&id);
    }

    let mut empty_edges = Vec::new();
    for (key, ov) in &mut self.doc.overrides.edges {
      if !ov.waypoints.is_empty() {
        ov.waypoints.clear();
        changed = true;
      }
      if is_empty_edge_override(ov) {
        empty_edges.push(key.clone());
      }
    }
    for key in empty_edges {
      self.doc.overrides.edges.remove(&key);
    }

    changed
  }

  /// Clears all positional overrides (`x`, `y`, `dx`, `dy`, and manual edge waypoints)
  /// to re-run deterministic auto-layout while preserving semantic tones, widths,
  /// collapsed states, and edge visual styling (single-step Undo).
  pub fn auto_layout(&mut self) -> Result<bool, String> {
    self.flush_pending_history();
    let before = self.doc.clone();
    if !self.clear_positional_overrides_in_place() {
      return Ok(false);
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(before, "Auto-Layout Diagram");
    Ok(true)
  }

  /// Estimated rendered `(width, height)` for a newly inserted semantic node.
  #[must_use]
  fn estimated_new_node_size(&self, shape_hint: Option<FlowShape>) -> (f64, f64) {
    match self.doc.kind() {
      DiagramKind::Arch => (208.0, 64.0),
      DiagramKind::Mindmap => (136.0, 44.0),
      DiagramKind::Sequence => (152.0, 56.0),
      DiagramKind::Flowchart => match shape_hint.unwrap_or(FlowShape::Process) {
        FlowShape::Decision => (168.0, 56.0),
        FlowShape::Database => (152.0, 64.0),
        FlowShape::Cloud | FlowShape::Gateway | FlowShape::Cache | FlowShape::User => (168.0, 52.0),
        _ => (144.0, 48.0),
      },
      DiagramKind::Class => (184.0, 108.0),
      DiagramKind::Er => (196.0, 92.0),
      DiagramKind::State => (144.0, 48.0),
      DiagramKind::C4 => (208.0, 88.0),
      DiagramKind::Gantt => (180.0, 26.0),
    }
  }

  /// Finds the deepest group/package/region containing `(svg_x, svg_y)` in rendered coordinates.
  fn find_group_at_svg_point(&self, svg_x: f64, svg_y: f64) -> Option<String> {
    self
      .rendered
      .scene
      .groups
      .iter()
      .filter(|g| {
        svg_x >= g.rect.x
          && svg_x <= g.rect.right()
          && svg_y >= g.rect.y
          && svg_y <= g.rect.bottom()
      })
      .min_by(|a, b| (a.rect.w * a.rect.h).total_cmp(&(b.rect.w * b.rect.h)))
      .map(|g| g.id.clone())
  }

  /// Finds the best non-overlapping pre-expansion top-left `(x, y)` slot for a new node,
  /// preferring positions adjacent to `anchor` and avoiding solid nodes and foreign groups.
  fn find_open_node_slot(
    &self,
    anchor: Option<Rect>,
    est_w: f64,
    est_h: f64,
    target_group: Option<&str>,
    prefer_left: bool,
  ) -> (f64, f64) {
    let ox = self.rendered.scene.origin_shift_x;
    let oy = self.rendered.scene.origin_shift_y;
    let valid_ids: HashSet<String> = self
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();

    let node_rects: Vec<(String, Rect)> = self
      .rendered
      .scene
      .nodes
      .iter()
      .filter(|n| !n.is_container && valid_ids.contains(&n.id))
      .map(|n| {
        (
          n.id.clone(),
          Rect::new(n.rect.x - ox, n.rect.y - oy, n.rect.w, n.rect.h),
        )
      })
      .collect();
    let group_rects: Vec<(&str, Rect)> = self
      .rendered
      .scene
      .groups
      .iter()
      .map(|g| {
        (
          g.id.as_str(),
          Rect::new(g.rect.x - ox, g.rect.y - oy, g.rect.w, g.rect.h),
        )
      })
      .collect();

    let safe_left = f64::from(self.doc.canvas.padding) + 44.0;
    let min_node_y = node_rects
      .iter()
      .map(|(_, r)| r.y)
      .fold(f64::INFINITY, f64::min);
    let safe_top = snap_to_grid(if min_node_y.is_finite() {
      min_node_y.clamp(88.0, 112.0)
    } else {
      112.0
    });

    if self.doc.kind() == DiagramKind::Sequence {
      let max_right = node_rects
        .iter()
        .map(|(_, r)| r.right())
        .fold(safe_left, f64::max);
      return (snap_to_grid(max_right + 64.0), safe_top);
    }

    let gantt_plot_left = if self.doc.kind() == DiagramKind::Gantt {
      let min_bar_x = node_rects
        .iter()
        .map(|(_, r)| r.x)
        .fold(f64::INFINITY, f64::min);
      if min_bar_x.is_finite() {
        min_bar_x.max(safe_left)
      } else {
        f64::from(self.doc.canvas.padding) + 240.0
      }
    } else {
      safe_left
    };

    let min_x = node_rects
      .iter()
      .map(|(_, r)| r.x)
      .fold(safe_left, f64::min)
      .max(gantt_plot_left);
    let max_x = node_rects
      .iter()
      .map(|(_, r)| r.right())
      .fold(gantt_plot_left + 160.0, f64::max);
    let max_y = node_rects
      .iter()
      .map(|(_, r)| r.bottom())
      .chain(group_rects.iter().map(|(_, r)| r.bottom()))
      .fold(safe_top + 120.0, f64::max);

    let pad = 20.0;
    let is_free = |cand: Rect| -> bool {
      if cand.x < gantt_plot_left - 0.5 || cand.y < safe_top - 0.5 {
        return false;
      }
      let padded = Rect::new(
        cand.x - pad,
        cand.y - pad,
        cand.w + pad * 2.0,
        cand.h + pad * 2.0,
      );
      if node_rects.iter().any(|(_, r)| padded.intersects(r)) {
        return false;
      }
      for &(gid, gr) in &group_rects {
        if target_group != Some(gid) && padded.intersects(&gr) {
          return false;
        }
      }
      // For `arch`, avoid overlapping lane sidebar labels (`x < padding + 152`).
      !(self.doc.kind() == DiagramKind::Arch && cand.x < f64::from(self.doc.canvas.padding) + 152.0)
    };

    let gap_x = 56.0;
    let gap_y = 64.0;
    let mut candidates: Vec<(f64, f64)> = Vec::new();
    if let Some(a_post) = anchor {
      let a = Rect::new(a_post.x - ox, a_post.y - oy, a_post.w, a_post.h);
      if prefer_left {
        candidates.extend([
          (a.x - est_w - gap_x, a.y),
          (a.x - est_w - gap_x, a.bottom() + gap_y * 0.5),
          (a.x - est_w - gap_x, a.y - est_h - gap_y * 0.5),
          (a.x, a.bottom() + gap_y),
          (a.right() + gap_x, a.y),
          (a.x, a.y - est_h - gap_y),
        ]);
      } else {
        candidates.extend([
          (a.right() + gap_x, a.y),
          (a.x, a.bottom() + gap_y),
          (a.right() + gap_x, a.bottom() + gap_y * 0.5),
          (a.x - est_w - gap_x, a.y),
          (a.x, a.y - est_h - gap_y),
          (a.right() + gap_x * 2.0 + est_w, a.y),
          (a.x, a.bottom() + gap_y * 2.0 + est_h),
        ]);
      }
    }

    // Systematic open-row sweep below the diagram and open column to the right.
    let base_row_y = snap_to_grid(max_y + 56.0);
    for col in 0..8 {
      candidates.push((min_x + (col as f64) * (est_w + 48.0), base_row_y));
    }
    let base_col_x = snap_to_grid(max_x + 56.0);
    for row in 0..8 {
      candidates.push((base_col_x, safe_top + (row as f64) * (est_h + 48.0)));
    }

    for (cx, cy) in candidates {
      let sx = snap_to_grid(cx);
      let sy = snap_to_grid(cy);
      let cand = Rect::new(sx, sy, est_w, est_h);
      if is_free(cand) {
        return (sx, sy);
      }
    }

    (snap_to_grid(min_x), snap_to_grid(max_y + 64.0))
  }

  /// Inserts a new semantic node into `self.doc.diagram`, returning `(new_id, effective_group)`.
  fn insert_semantic_node(
    &mut self,
    parent_hint_id: Option<&str>,
    parent_hint_kind: Option<EntityKind>,
    explicit_group: Option<String>,
    shape_hint: Option<FlowShape>,
  ) -> Result<String, String> {
    let prefix = match &self.doc.diagram {
      Diagram::Arch(_) => "svc",
      Diagram::Mindmap(_) => "node",
      Diagram::Sequence(_) => "p",
      Diagram::Flowchart(_) => "step",
      Diagram::Class(_) => "cls",
      Diagram::Er(_) => "tbl",
      Diagram::State(_) => "st",
      Diagram::C4(_) => "el",
      Diagram::Gantt(_) => "task",
    };
    let (new_id, ordinal) = next_unique_id(&self.doc, prefix);

    match &mut self.doc.diagram {
      Diagram::Arch(arch) => {
        let target_idx = parent_hint_id
          .and_then(|sid| {
            if parent_hint_kind == Some(EntityKind::Layer) {
              let clean = sid.strip_prefix("layer:").unwrap_or(sid);
              arch.layers.iter().position(|l| l.id == clean)
            } else {
              arch
                .layers
                .iter()
                .position(|l| l.nodes.iter().any(|n| n.id == sid))
            }
          })
          .unwrap_or_else(|| arch.layers.len().saturating_sub(1));
        let Some(layer) = arch.layers.get_mut(target_idx) else {
          return Err("Architecture diagram has no layers.".to_owned());
        };
        let (row, col, span) = next_arch_slot(layer);
        layer.nodes.push(ArchNode {
          id: new_id.clone(),
          title: format!("Service {ordinal}"),
          subtitle: Some("New component".to_owned()),
          shape: ArchShape::Card,
          icon: None,
          row,
          col,
          span,
          featured: false,
          dashed: false,
          enclose: Vec::new(),
        });
      }
      Diagram::Mindmap(mm) => {
        let child = MindmapNode {
          id: new_id.clone(),
          title: format!("Topic {ordinal}"),
          note: None,
          badge: None,
          tone: None,
          side: None,
          collapsed: false,
          children: Vec::new(),
        };
        let inserted =
          parent_hint_id.is_some_and(|sid| append_mindmap_child(&mut mm.root, sid, child.clone()));
        if !inserted {
          mm.root.collapsed = false;
          mm.root.children.push(child);
        }
      }
      Diagram::Sequence(seq) => {
        seq.participants.push(Participant {
          id: new_id.clone(),
          label: format!("Service {ordinal}"),
          subtitle: None,
          kind: ParticipantKind::Service,
          tone: None,
        });
      }
      Diagram::Flowchart(flow) => {
        let shape = shape_hint.unwrap_or(FlowShape::Process);
        let label = match shape {
          FlowShape::Decision => format!("Decision {ordinal}?"),
          FlowShape::Database => format!("Store {ordinal}"),
          FlowShape::Start => format!("Start {ordinal}"),
          FlowShape::End => format!("End {ordinal}"),
          FlowShape::Io => format!("Data {ordinal}"),
          FlowShape::Cloud => format!("Cloud {ordinal}"),
          FlowShape::Gateway => format!("Gateway {ordinal}"),
          FlowShape::Cache => format!("Cache {ordinal}"),
          FlowShape::User => format!("User {ordinal}"),
          _ => format!("Step {ordinal}"),
        };
        flow.nodes.push(FlowNode {
          id: new_id.clone(),
          label,
          subtitle: None,
          shape,
          icon: None,
          group: explicit_group,
          tone: None,
        });
      }
      Diagram::Class(cd) => {
        cd.classes.push(ClassNode {
          id: new_id.clone(),
          name: format!("Class{ordinal}"),
          stereotype: ClassStereotype::Class,
          package: explicit_group,
          tone: None,
          attributes: vec![ClassMember {
            visibility: Visibility::Private,
            name: "id: String".to_owned(),
            is_static: false,
          }],
          methods: vec![ClassMember {
            visibility: Visibility::Public,
            name: "run()".to_owned(),
            is_static: false,
          }],
        });
      }
      Diagram::Er(er) => {
        er.entities.push(ErEntity {
          id: new_id.clone(),
          name: format!("table_{ordinal}"),
          subtitle: None,
          group: explicit_group,
          tone: None,
          columns: vec![ErColumn {
            name: "id".to_owned(),
            data_type: "uuid".to_owned(),
            key: Some(ErKeyKind::Pk),
            nullable: false,
            note: None,
          }],
        });
      }
      Diagram::State(sd) => {
        sd.states.push(StateNode {
          id: new_id.clone(),
          label: format!("State {ordinal}"),
          kind: StateKind::Normal,
          region: explicit_group,
          tone: None,
          entry_action: None,
          exit_action: None,
        });
      }
      Diagram::C4(c4) => {
        let default_kind = match c4.level {
          C4Level::Context => C4ElementKind::System,
          C4Level::Container => C4ElementKind::Container,
          C4Level::Component => C4ElementKind::Component,
        };
        c4.elements.push(C4Element {
          id: new_id.clone(),
          name: format!("Container {ordinal}"),
          kind: default_kind,
          icon: None,
          technology: Some("Service".to_owned()),
          description: Some("Core responsibility".to_owned()),
          boundary: explicit_group,
          tone: None,
          external: false,
        });
      }
      Diagram::Gantt(gantt) => {
        let sec = explicit_group.or_else(|| {
          parent_hint_id
            .and_then(|sid| {
              gantt
                .tasks
                .iter()
                .find(|t| t.id == sid)
                .and_then(|t| t.section.clone())
            })
            .or_else(|| gantt.sections.last().map(|s| s.id.clone()))
        });
        gantt.tasks.push(GanttTask {
          id: new_id.clone(),
          label: format!("Task {ordinal}"),
          section: sec,
          start: None,
          end: None,
          duration: Some("10d".to_owned()),
          after: Vec::new(),
          status: GanttTaskStatus::Planned,
          progress: None,
          owner: None,
          tone: None,
        });
      }
    }

    Ok(new_id)
  }

  /// Pushes a semantic edge/message/relation/transition into `self.doc.diagram`.
  fn push_semantic_edge(
    &mut self,
    from: &str,
    to: &str,
    clean_label: Option<String>,
    kind: EdgeKind,
    from_side: Option<Side>,
    to_side: Option<Side>,
  ) -> String {
    let edge_prefix = match &self.doc.diagram {
      Diagram::Sequence(_) => "msg",
      Diagram::State(_) => "tr",
      Diagram::Mindmap(_) => "rel",
      _ => "e",
    };
    let (edge_id, _) = next_unique_id(&self.doc, edge_prefix);

    match &mut self.doc.diagram {
      Diagram::Arch(arch) => {
        arch.edges.push(ArchEdge {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          label: clean_label,
          kind,
          step: None,
          bidirectional: false,
          via: None,
          from_side,
          to_side,
          corridor: None,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
      Diagram::Mindmap(mm) => {
        mm.relations.push(MindmapRelation {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          label: clean_label,
          kind: EdgeKind::Dashed,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
      Diagram::Sequence(seq) => {
        let msg_kind = match kind {
          EdgeKind::Dashed => MessageKind::Return,
          EdgeKind::Error => MessageKind::Error,
          EdgeKind::Main | EdgeKind::Normal => MessageKind::Sync,
        };
        seq.events.push(SeqEvent::Message(SeqMessage {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          label: clean_label.unwrap_or_else(|| "request()".to_owned()),
          kind: msg_kind,
          activate: false,
          deactivate: false,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        }));
      }
      Diagram::Flowchart(flow) => {
        flow.edges.push(FlowEdge {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          label: clean_label,
          kind,
          bidirectional: false,
          from_side,
          to_side,
          corridor: None,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
      Diagram::Class(cd) => {
        let rel_kind = match kind {
          EdgeKind::Dashed => ClassRelationKind::Dependency,
          EdgeKind::Main => ClassRelationKind::Composition,
          EdgeKind::Normal | EdgeKind::Error => ClassRelationKind::Association,
        };
        cd.relations.push(ClassRelation {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          kind: rel_kind,
          label: clean_label,
          from_cardinality: None,
          to_cardinality: None,
          from_side,
          to_side,
          corridor: None,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
      Diagram::Er(er) => {
        er.relations.push(ErRelation {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          from_card: Cardinality::One,
          to_card: Cardinality::ZeroOrMore,
          label: clean_label,
          identifying: kind != EdgeKind::Dashed,
          from_side,
          to_side,
          corridor: None,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
      Diagram::State(sd) => {
        sd.transitions.push(StateTransition {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          event: clean_label.or_else(|| Some("next".to_owned())),
          guard: None,
          action: None,
          kind,
          from_side,
          to_side,
          corridor: None,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
      Diagram::C4(c4) => {
        c4.relations.push(C4Relation {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          label: clean_label.or_else(|| Some("Uses".to_owned())),
          technology: Some("HTTPS".to_owned()),
          kind,
          bidirectional: false,
          from_side,
          to_side,
          corridor: None,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
      Diagram::Gantt(gantt) => {
        gantt.dependencies.push(GanttDependency {
          id: Some(edge_id.clone()),
          from: from.to_owned(),
          to: to.to_owned(),
          label: clean_label,
          kind,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
    }

    edge_id
  }

  /// Appends a clean, lint-safe semantic node across all 7 diagram kinds in a
  /// collision-free open slot while freezing existing node positions (0px jump),
  /// selects the new node, and pushes a single atomic `HistoryStack` snapshot.
  pub fn add_node(&mut self) -> Result<String, String> {
    self.flush_pending_history();
    let before = self.doc.clone();
    let selected_id = self.selected.as_ref().map(|s| s.id.clone());
    let selected_kind = self.selected.as_ref().map(|s| s.kind);
    let anchor = selected_id
      .as_deref()
      .filter(|_| selected_kind == Some(EntityKind::Node))
      .and_then(|id| self.entity_bounds(id));
    let freeze_tree = !matches!(self.doc.kind(), DiagramKind::Mindmap | DiagramKind::Gantt)
      || self.has_positional_overrides();
    let slot = if freeze_tree {
      let (est_w, est_h) = self.estimated_new_node_size(None);
      let prefer_left = self.doc.kind() == DiagramKind::Mindmap
        && anchor.is_some_and(|a| {
          self
            .entity_bounds(match &self.doc.diagram {
              Diagram::Mindmap(mm) => mm.root.id.as_str(),
              _ => "",
            })
            .is_some_and(|root_r| a.center_x() < root_r.center_x() - 4.0)
        });
      // Place standalone new nodes outside foreign subgraphs so adding a node never
      // triggers Gate 5 foreign intrusion when existing nodes are spatially frozen.
      let pos = self.find_open_node_slot(anchor, est_w, est_h, None, prefer_left);
      self.pin_all_node_positions(true);
      Some(pos)
    } else {
      None
    };

    let new_id = match self.insert_semantic_node(selected_id.as_deref(), selected_kind, None, None)
    {
      Ok(id) => id,
      Err(err) => {
        self.doc = before;
        return Err(err);
      }
    };

    if let Some((slot_x, slot_y)) = slot {
      let is_seq = self.doc.kind() == DiagramKind::Sequence;
      self.doc.overrides.nodes.insert(
        new_id.clone(),
        NodeOverride {
          x: Some(slot_x),
          y: if is_seq { None } else { Some(slot_y) },
          ..NodeOverride::default()
        },
      );
    }

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: new_id.clone(),
      kind: EntityKind::Node,
    }));
    self.history.push(before, format!("Add Node {new_id}"));
    Ok(new_id)
  }

  /// Creates a new semantic node centered at explicit rendered canvas coordinates
  /// `(svg_x, svg_y)` (e.g. right-click empty canvas -> "Add Node Here"), freezing
  /// all existing nodes at 0px delta with single-step Undo.
  pub fn add_node_at(
    &mut self,
    svg_x: f64,
    svg_y: f64,
    shape_hint: Option<FlowShape>,
  ) -> Result<String, String> {
    if !svg_x.is_finite() || !svg_y.is_finite() {
      return self.add_node();
    }
    self.flush_pending_history();
    let before = self.doc.clone();
    let ox = self.rendered.scene.origin_shift_x;
    let oy = self.rendered.scene.origin_shift_y;
    let (est_w, est_h) = self.estimated_new_node_size(shape_hint);
    let target_group = self.find_group_at_svg_point(svg_x, svg_y);
    let selected_id = self.selected.as_ref().map(|s| s.id.clone());
    let selected_kind = self.selected.as_ref().map(|s| s.kind);

    let pre_x = snap_to_grid((svg_x - ox) - est_w * 0.5);
    let pre_y = snap_to_grid(((svg_y - oy) - est_h * 0.5).max(88.0));

    self.pin_all_node_positions(true);
    let new_id = match self.insert_semantic_node(
      selected_id.as_deref(),
      selected_kind,
      target_group,
      shape_hint,
    ) {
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

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }

    self.set_single_selection(Some(EntitySelection {
      id: new_id.clone(),
      kind: EntityKind::Node,
    }));
    self.history.push(before, format!("Add Node {new_id}"));
    Ok(new_id)
  }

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
  pub(super) fn find_edge_endpoints(&self, edge_key: &str) -> Option<(String, String)> {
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

  /// Deep-clones the currently selected node with a collision-free ID and `"Copy"`
  /// label suffix in an adjacent non-overlapping slot while freezing existing nodes
  /// at 0px delta, preserving single-step Undo.
  pub fn duplicate_selected_node(&mut self) -> Result<String, String> {
    self.flush_pending_history();
    let Some(sel) = self.selected.clone() else {
      return Err("Select a node to duplicate.".to_owned());
    };
    if sel.kind != EntityKind::Node {
      return Err("Only semantic nodes can be duplicated.".to_owned());
    }

    let before = self.doc.clone();
    let orig_bounds = self.entity_bounds(&sel.id);
    let freeze_tree = !matches!(self.doc.kind(), DiagramKind::Mindmap | DiagramKind::Gantt)
      || self.has_positional_overrides();
    let slot = if freeze_tree {
      let (est_w, est_h) = orig_bounds
        .map(|r| (r.w, r.h))
        .unwrap_or_else(|| self.estimated_new_node_size(None));
      let prefer_left = self.doc.kind() == DiagramKind::Mindmap
        && orig_bounds.is_some_and(|a| {
          self
            .entity_bounds(match &self.doc.diagram {
              Diagram::Mindmap(mm) => mm.root.id.as_str(),
              _ => "",
            })
            .is_some_and(|root_r| a.center_x() < root_r.center_x() - 4.0)
        });
      let pos = self.find_open_node_slot(orig_bounds, est_w, est_h, None, prefer_left);
      self.pin_all_node_positions(true);
      Some(pos)
    } else {
      None
    };

    let copy_prefix = format!("{}_copy", sel.id);
    let (new_id, _) = next_unique_id(&self.doc, &copy_prefix);

    let duplicated = match &mut self.doc.diagram {
      Diagram::Arch(arch) => {
        let mut found = false;
        for layer in &mut arch.layers {
          if let Some(orig) = layer.nodes.iter().find(|n| n.id == sel.id).cloned() {
            let (row, col, span) = next_arch_slot(layer);
            let mut copy = orig;
            copy.id = new_id.clone();
            copy.title = format!("{} Copy", copy.title);
            copy.row = row;
            copy.col = col;
            copy.span = span;
            copy.enclose.clear();
            layer.nodes.push(copy);
            found = true;
            break;
          }
        }
        found
      }
      Diagram::Mindmap(mm) => {
        if sel.id == mm.root.id {
          self.doc = before;
          return Err(
            "Cannot duplicate the mindmap root node; use Add Node to append a branch.".to_owned(),
          );
        }
        duplicate_mindmap_sibling(&mut mm.root, &sel.id, &new_id)
      }
      Diagram::Sequence(seq) => {
        if let Some(idx) = seq.participants.iter().position(|p| p.id == sel.id) {
          let mut copy = seq.participants[idx].clone();
          copy.id = new_id.clone();
          copy.label = format!("{} Copy", copy.label);
          seq.participants.insert(idx + 1, copy);
          true
        } else {
          false
        }
      }
      Diagram::Flowchart(flow) => {
        if let Some(idx) = flow.nodes.iter().position(|n| n.id == sel.id) {
          let mut copy = flow.nodes[idx].clone();
          copy.id = new_id.clone();
          copy.label = format!("{} Copy", copy.label);
          copy.group = None;
          flow.nodes.insert(idx + 1, copy);
          true
        } else {
          false
        }
      }
      Diagram::Class(cd) => {
        if let Some(idx) = cd.classes.iter().position(|c| c.id == sel.id) {
          let mut copy = cd.classes[idx].clone();
          copy.id = new_id.clone();
          copy.name = format!("{}Copy", copy.name);
          copy.package = None;
          cd.classes.insert(idx + 1, copy);
          true
        } else {
          false
        }
      }
      Diagram::Er(er) => {
        if let Some(idx) = er.entities.iter().position(|e| e.id == sel.id) {
          let mut copy = er.entities[idx].clone();
          copy.id = new_id.clone();
          copy.name = format!("{}_copy", copy.name);
          copy.group = None;
          er.entities.insert(idx + 1, copy);
          true
        } else {
          false
        }
      }
      Diagram::State(sd) => {
        if let Some(idx) = sd.states.iter().position(|s| s.id == sel.id) {
          let mut copy = sd.states[idx].clone();
          copy.id = new_id.clone();
          copy.label = format!("{} Copy", copy.label);
          copy.region = None;
          if matches!(copy.kind, StateKind::Initial | StateKind::Final) {
            copy.kind = StateKind::Normal;
          }
          sd.states.insert(idx + 1, copy);
          true
        } else {
          false
        }
      }
      Diagram::C4(c4) => {
        if let Some(idx) = c4.elements.iter().position(|e| e.id == sel.id) {
          let mut copy = c4.elements[idx].clone();
          copy.id = new_id.clone();
          copy.name = format!("{} Copy", copy.name);
          copy.boundary = None;
          c4.elements.insert(idx + 1, copy);
          true
        } else {
          false
        }
      }
      Diagram::Gantt(gantt) => {
        if let Some(idx) = gantt.tasks.iter().position(|t| t.id == sel.id) {
          let mut copy = gantt.tasks[idx].clone();
          copy.id = new_id.clone();
          copy.label = format!("{} Copy", copy.label);
          copy.after.clear();
          gantt.tasks.insert(idx + 1, copy);
          true
        } else {
          false
        }
      }
    };

    if !duplicated {
      self.doc = before;
      return Err(format!(
        "Selected node '{}' could not be duplicated.",
        sel.id
      ));
    }

    if let Some((slot_x, slot_y)) = slot {
      let is_seq = self.doc.kind() == DiagramKind::Sequence;
      self.doc.overrides.nodes.insert(
        new_id.clone(),
        NodeOverride {
          x: Some(slot_x),
          y: if is_seq { None } else { Some(slot_y) },
          ..NodeOverride::default()
        },
      );
    }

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
      .push(before, format!("Duplicate Node {}", sel.id));
    Ok(new_id)
  }

  /// Sets or clears a node's semantic tone override (`overrides.nodes[id].tone`) with Undo support.
  pub fn set_node_tone(&mut self, node_id: &str, tone: Option<Tone>) -> Result<(), String> {
    let mut ov = self
      .doc
      .overrides
      .nodes
      .get(node_id)
      .cloned()
      .unwrap_or_default();
    ov.tone = tone;
    self.set_node_override(node_id, ov, true)
  }

  /// Nudges the currently selected node by `(dx, dy)` pixels (locking `dy = 0` for `sequence`).
  pub fn nudge_selected_node(&mut self, dx: f64, dy: f64) -> Result<bool, String> {
    let Some(sel) = self.selected.clone() else {
      return Ok(false);
    };
    if sel.kind != EntityKind::Node {
      return Ok(false);
    }
    let eff_dy = if self.doc.kind() == DiagramKind::Sequence {
      0.0
    } else {
      dy
    };
    self.commit_node_drag(&sel.id, dx, eff_dy)
  }

  /// Selects `target_id` and centers the viewport camera on its laid-out bounding box.
  pub fn focus_entity(
    &mut self,
    target_id: &str,
    viewport_w: f64,
    viewport_h: f64,
  ) -> Option<ViewportCamera> {
    let rect = self.entity_bounds(target_id)?;
    let kind = find_outline_entity(&self.outline, target_id)
      .map(|s| s.kind)
      .unwrap_or_else(|| self.infer_entity_kind(target_id));
    self.selected = Some(EntitySelection {
      id: target_id.to_owned(),
      kind,
    });
    let next_cam = self.camera.focus_rect(rect, viewport_w, viewport_h);
    self.camera = next_cam;
    Some(next_cam)
  }

  fn infer_entity_kind(&self, target_id: &str) -> EntityKind {
    let scene = &self.rendered.scene;
    if scene.edges.iter().any(|e| e.key == target_id) {
      EntityKind::Edge
    } else if scene.groups.iter().any(|g| g.id == target_id) {
      EntityKind::Group
    } else if scene.labels.iter().any(|l| l.target_id == target_id) {
      EntityKind::Label
    } else {
      EntityKind::Node
    }
  }

  /// Reads the diagram-specific semantic fields of a node across all 7 diagram kinds.
  #[must_use]
  pub fn node_semantics(&self, node_id: &str) -> Option<NodeSemantics> {
    let id = node_id.trim();
    match &self.doc.diagram {
      Diagram::Arch(arch) => {
        for layer in &arch.layers {
          if let Some(n) = layer.nodes.iter().find(|n| n.id == id) {
            return Some(NodeSemantics::Arch {
              shape: n.shape,
              featured: n.featured,
              dashed: n.dashed,
              icon: n.icon.clone(),
            });
          }
        }
        None
      }
      Diagram::Mindmap(mm) => find_mindmap_node(&mm.root, id).map(|n| {
        let is_top_level = mm.root.children.iter().any(|c| c.id == id);
        NodeSemantics::Mindmap {
          is_top_level,
          side: n.side,
          badge: n.badge.clone(),
        }
      }),
      Diagram::Sequence(seq) => seq
        .participants
        .iter()
        .find(|p| p.id == id)
        .map(|p| NodeSemantics::Sequence { kind: p.kind }),
      Diagram::Flowchart(flow) => {
        flow
          .nodes
          .iter()
          .find(|n| n.id == id)
          .map(|n| NodeSemantics::Flowchart {
            shape: n.shape,
            icon: n.icon.clone(),
          })
      }
      Diagram::Class(cd) => cd
        .classes
        .iter()
        .find(|c| c.id == id)
        .map(|c| NodeSemantics::Class {
          stereotype: c.stereotype,
          attributes: c.attributes.clone(),
          methods: c.methods.clone(),
        }),
      Diagram::Er(er) => er
        .entities
        .iter()
        .find(|e| e.id == id)
        .map(|e| NodeSemantics::Er {
          columns: e.columns.clone(),
        }),
      Diagram::State(sd) => sd
        .states
        .iter()
        .find(|s| s.id == id)
        .map(|s| NodeSemantics::State {
          kind: s.kind,
          entry_action: s.entry_action.clone(),
          exit_action: s.exit_action.clone(),
        }),
      Diagram::C4(c4) => c4
        .elements
        .iter()
        .find(|e| e.id == id)
        .map(|e| NodeSemantics::C4 {
          kind: e.kind,
          technology: e.technology.clone(),
          external: e.external,
          icon: e.icon.clone(),
        }),
      Diagram::Gantt(gantt) => {
        gantt
          .tasks
          .iter()
          .find(|t| t.id == id)
          .map(|t| NodeSemantics::Gantt {
            status: t.status,
            progress: t.progress,
            start: t.start.clone(),
            duration: t.duration.clone(),
            owner: t.owner.clone(),
          })
      }
    }
  }

  /// Changes the semantic [`FlowShape`] of a flowchart node with single-step Undo.
  pub fn set_flow_node_shape(&mut self, node_id: &str, shape: FlowShape) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Flowchart(flow) => flow.nodes.iter_mut().find(|n| n.id == id).map(|n| {
        let changed = n.shape != shape;
        n.shape = shape;
        changed
      }),
      _ => return Err("FlowShape is only supported on flowcharts.".to_owned()),
    };
    match updated {
      None => Err(format!("Node '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self
          .history
          .push(before, format!("Shape {id} -> {}", shape.label()));
        Ok(true)
      }
    }
  }

  /// Updates `shape`, `featured`, and `dashed` on an `arch` node with single-step Undo.
  pub fn set_arch_node_style(
    &mut self,
    node_id: &str,
    shape: ArchShape,
    featured: bool,
    dashed: bool,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let before = self.doc.clone();
    let mut found = None;
    if let Diagram::Arch(arch) = &mut self.doc.diagram {
      for layer in &mut arch.layers {
        if let Some(n) = layer.nodes.iter_mut().find(|n| n.id == id) {
          let changed = n.shape != shape || n.featured != featured || n.dashed != dashed;
          n.shape = shape;
          n.featured = featured;
          n.dashed = dashed;
          found = Some(changed);
          break;
        }
      }
    } else {
      return Err("ArchShape is only supported on architecture diagrams.".to_owned());
    }
    match found {
      None => Err(format!("Node '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(before, format!("Style Arch Node {id}"));
        Ok(true)
      }
    }
  }

  /// Changes the [`ClassStereotype`] on a UML class card with single-step Undo.
  pub fn set_class_stereotype(
    &mut self,
    node_id: &str,
    stereotype: ClassStereotype,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Class(cd) => cd.classes.iter_mut().find(|c| c.id == id).map(|c| {
        let changed = c.stereotype != stereotype;
        c.stereotype = stereotype;
        changed
      }),
      _ => return Err("ClassStereotype is only supported on UML class diagrams.".to_owned()),
    };
    match updated {
      None => Err(format!("Class '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self
          .history
          .push(before, format!("Stereotype {id} -> {}", stereotype.label()));
        Ok(true)
      }
    }
  }

  /// Appends an attribute or method to a UML class card with single-step Undo.
  pub fn add_class_member(
    &mut self,
    node_id: &str,
    slot: ClassMemberSlot,
    member: ClassMember,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let clean_name = member.name.trim().to_owned();
    if clean_name.is_empty() {
      return Err("Member name cannot be empty.".to_owned());
    }
    let id = node_id.trim();
    let before = self.doc.clone();
    let entry = ClassMember {
      visibility: member.visibility,
      name: clean_name,
      is_static: member.is_static,
    };
    let ok = match &mut self.doc.diagram {
      Diagram::Class(cd) => {
        if let Some(c) = cd.classes.iter_mut().find(|c| c.id == id) {
          match slot {
            ClassMemberSlot::Attribute => c.attributes.push(entry),
            ClassMemberSlot::Method => c.methods.push(entry),
          }
          true
        } else {
          false
        }
      }
      _ => return Err("Class members are only supported on UML class diagrams.".to_owned()),
    };
    if !ok {
      return Err(format!("Class '{id}' was not found."));
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    let kind_lbl = match slot {
      ClassMemberSlot::Attribute => "Attribute",
      ClassMemberSlot::Method => "Method",
    };
    self.history.push(before, format!("Add {kind_lbl} to {id}"));
    Ok(true)
  }

  /// Updates an existing UML class attribute or method at `index` with single-step Undo.
  pub fn update_class_member(
    &mut self,
    node_id: &str,
    slot: ClassMemberSlot,
    index: usize,
    member: ClassMember,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let clean_name = member.name.trim().to_owned();
    if clean_name.is_empty() {
      return Err("Member name cannot be empty.".to_owned());
    }
    let id = node_id.trim();
    let next = ClassMember {
      visibility: member.visibility,
      name: clean_name,
      is_static: member.is_static,
    };
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Class(cd) => cd.classes.iter_mut().find(|c| c.id == id).and_then(|c| {
        let list = match slot {
          ClassMemberSlot::Attribute => &mut c.attributes,
          ClassMemberSlot::Method => &mut c.methods,
        };
        list.get_mut(index).map(|cur| {
          let changed = *cur != next;
          *cur = next;
          changed
        })
      }),
      _ => return Err("Class members are only supported on UML class diagrams.".to_owned()),
    };
    match updated {
      None => Err(format!("Member #{index} on class '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(before, format!("Edit Member on {id}"));
        Ok(true)
      }
    }
  }

  /// Removes a UML class attribute or method at `index` with single-step Undo.
  pub fn remove_class_member(
    &mut self,
    node_id: &str,
    slot: ClassMemberSlot,
    index: usize,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let before = self.doc.clone();
    let removed = match &mut self.doc.diagram {
      Diagram::Class(cd) => {
        if let Some(c) = cd.classes.iter_mut().find(|c| c.id == id) {
          let list = match slot {
            ClassMemberSlot::Attribute => &mut c.attributes,
            ClassMemberSlot::Method => &mut c.methods,
          };
          if index < list.len() {
            list.remove(index);
            true
          } else {
            false
          }
        } else {
          false
        }
      }
      _ => return Err("Class members are only supported on UML class diagrams.".to_owned()),
    };
    if !removed {
      return Err(format!("Member #{index} on class '{id}' was not found."));
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(before, format!("Remove Member on {id}"));
    Ok(true)
  }

  /// Appends a column to an ER entity table with single-step Undo.
  pub fn add_er_column(&mut self, node_id: &str, col: ErColumn) -> Result<bool, String> {
    self.flush_pending_history();
    let clean_name = col.name.trim().to_owned();
    let clean_type = col.data_type.trim().to_owned();
    if clean_name.is_empty() || clean_type.is_empty() {
      return Err("Column name and data type cannot be empty.".to_owned());
    }
    let id = node_id.trim();
    let before = self.doc.clone();
    let entry = ErColumn {
      name: clean_name,
      data_type: clean_type,
      key: col.key,
      nullable: col.nullable,
      note: col
        .note
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty()),
    };
    let ok = match &mut self.doc.diagram {
      Diagram::Er(er) => {
        if let Some(ent) = er.entities.iter_mut().find(|e| e.id == id) {
          ent.columns.push(entry);
          true
        } else {
          false
        }
      }
      _ => return Err("ER columns are only supported on ER diagrams.".to_owned()),
    };
    if !ok {
      return Err(format!("Entity '{id}' was not found."));
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(before, format!("Add Column to {id}"));
    Ok(true)
  }

  /// Updates an existing ER column at `index` with single-step Undo.
  pub fn update_er_column(
    &mut self,
    node_id: &str,
    index: usize,
    col: ErColumn,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let clean_name = col.name.trim().to_owned();
    let clean_type = col.data_type.trim().to_owned();
    if clean_name.is_empty() || clean_type.is_empty() {
      return Err("Column name and data type cannot be empty.".to_owned());
    }
    let id = node_id.trim();
    let next = ErColumn {
      name: clean_name,
      data_type: clean_type,
      key: col.key,
      nullable: col.nullable,
      note: col
        .note
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty()),
    };
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Er(er) => er
        .entities
        .iter_mut()
        .find(|e| e.id == id)
        .and_then(|ent| ent.columns.get_mut(index))
        .map(|cur| {
          let changed = *cur != next;
          *cur = next;
          changed
        }),
      _ => return Err("ER columns are only supported on ER diagrams.".to_owned()),
    };
    match updated {
      None => Err(format!("Column #{index} on entity '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(before, format!("Edit Column on {id}"));
        Ok(true)
      }
    }
  }

  /// Removes an ER column at `index` with single-step Undo.
  pub fn remove_er_column(&mut self, node_id: &str, index: usize) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let before = self.doc.clone();
    let removed = match &mut self.doc.diagram {
      Diagram::Er(er) => {
        if let Some(ent) = er.entities.iter_mut().find(|e| e.id == id)
          && index < ent.columns.len()
        {
          ent.columns.remove(index);
          true
        } else {
          false
        }
      }
      _ => return Err("ER columns are only supported on ER diagrams.".to_owned()),
    };
    if !removed {
      return Err(format!("Column #{index} on entity '{id}' was not found."));
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(before, format!("Remove Column on {id}"));
    Ok(true)
  }

  /// Changes the [`ParticipantKind`] role icon of a UML sequence participant.
  pub fn set_participant_kind(
    &mut self,
    node_id: &str,
    kind: ParticipantKind,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Sequence(seq) => seq.participants.iter_mut().find(|p| p.id == id).map(|p| {
        let changed = p.kind != kind;
        p.kind = kind;
        changed
      }),
      _ => return Err("ParticipantKind is only supported on sequence diagrams.".to_owned()),
    };
    match updated {
      None => Err(format!("Participant '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self
          .history
          .push(before, format!("Participant {id} -> {}", kind.label()));
        Ok(true)
      }
    }
  }

  /// Updates `StateKind` and optional `entry_action`/`exit_action` on a UML state node.
  pub fn set_state_node_semantics(
    &mut self,
    node_id: &str,
    kind: StateKind,
    entry_action: Option<&str>,
    exit_action: Option<&str>,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let next_entry = entry_action
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    let next_exit = exit_action
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::State(sd) => sd.states.iter_mut().find(|s| s.id == id).map(|s| {
        let changed = s.kind != kind || s.entry_action != next_entry || s.exit_action != next_exit;
        s.kind = kind;
        s.entry_action = next_entry;
        s.exit_action = next_exit;
        changed
      }),
      _ => return Err("StateKind is only supported on state machine diagrams.".to_owned()),
    };
    match updated {
      None => Err(format!("State '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(before, format!("Update State {id}"));
        Ok(true)
      }
    }
  }

  /// Updates top-level branch `side` and optional micro `badge` on a mindmap node.
  pub fn set_mindmap_node_meta(
    &mut self,
    node_id: &str,
    side: Option<MindmapSide>,
    badge: Option<&str>,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let next_badge = badge
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Mindmap(mm) => {
        let is_top_level = mm.root.children.iter().any(|c| c.id == id);
        find_mindmap_node_mut(&mut mm.root, id).map(|n| {
          let next_side = if is_top_level { side } else { n.side };
          let changed = n.side != next_side || n.badge != next_badge;
          n.side = next_side;
          n.badge = next_badge;
          changed
        })
      }
      _ => return Err("Mindmap metadata is only supported on mindmaps.".to_owned()),
    };
    match updated {
      None => Err(format!("Mindmap node '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(before, format!("Edit Mindmap Node {id}"));
        Ok(true)
      }
    }
  }

  /// Updates `C4ElementKind`, optional `technology`, and `external` flag on a C4 element.
  pub fn set_c4_element_semantics(
    &mut self,
    node_id: &str,
    kind: C4ElementKind,
    technology: Option<&str>,
    external: bool,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let next_tech = technology
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    let next_ext = external && !kind.is_external_kind();
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::C4(c4) => c4.elements.iter_mut().find(|e| e.id == id).map(|e| {
        let changed = e.kind != kind || e.technology != next_tech || e.external != next_ext;
        e.kind = kind;
        e.technology = next_tech;
        e.external = next_ext;
        changed
      }),
      _ => return Err("C4 element semantics are only supported on C4 diagrams.".to_owned()),
    };
    match updated {
      None => Err(format!("C4 element '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(before, format!("Update C4 Element {id}"));
        Ok(true)
      }
    }
  }

  /// Sets or clears the optional built-in pure-SVG tech-stack icon on an `arch`,
  /// `flowchart`, or `c4` node with single-step Undo.
  pub fn set_node_icon(&mut self, node_id: &str, icon: Option<&str>) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let normalized = match icon.map(str::trim).filter(|s| !s.is_empty()) {
      None => None,
      Some(raw) => {
        let Some(found) = specdraw_core::render::icons::lookup_icon(raw) else {
          return Err(format!("Unknown built-in icon '{raw}'."));
        };
        Some((found.id.to_owned(), found.label))
      }
    };
    let next_icon = normalized.as_ref().map(|(k, _)| k.clone());
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Arch(arch) => {
        let mut found = None;
        for layer in &mut arch.layers {
          if let Some(n) = layer.nodes.iter_mut().find(|n| n.id == id) {
            let changed = n.icon != next_icon;
            n.icon = next_icon.clone();
            found = Some(changed);
            break;
          }
        }
        found
      }
      Diagram::Flowchart(flow) => flow.nodes.iter_mut().find(|n| n.id == id).map(|n| {
        let changed = n.icon != next_icon;
        n.icon = next_icon.clone();
        changed
      }),
      Diagram::C4(c4) => c4.elements.iter_mut().find(|e| e.id == id).map(|e| {
        let changed = e.icon != next_icon;
        e.icon = next_icon.clone();
        changed
      }),
      _ => {
        return Err(
          "Tech-stack icons are supported on arch, flowchart, and c4 diagrams.".to_owned(),
        );
      }
    };
    match updated {
      None => Err(format!("Node '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        let label = match normalized {
          Some((_, name)) => format!("Icon {id} -> {name}"),
          None => format!("Clear Icon {id}"),
        };
        self.history.push(before, label);
        Ok(true)
      }
    }
  }

  /// Changes the C4 abstraction zoom level (`Context`/`Container`/`Component`).
  pub fn set_c4_level(&mut self, level: C4Level) -> Result<bool, String> {
    self.flush_pending_history();
    let current = match &self.doc.diagram {
      Diagram::C4(c4) => c4.level,
      _ => return Err("C4 level is only supported on C4 diagrams.".to_owned()),
    };
    if current == level {
      return Ok(false);
    }
    let before = self.doc.clone();
    if let Diagram::C4(c4) = &mut self.doc.diagram {
      c4.level = level;
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("C4 Level -> {}", level.label()));
    Ok(true)
  }

  /// Updates semantic fields on a Gantt task (`status`, `progress`, `start`, `duration`, `owner`)
  /// with validation and single-step atomic Undo.
  pub fn set_gantt_task_semantics(
    &mut self,
    node_id: &str,
    status: GanttTaskStatus,
    progress: Option<u8>,
    start: Option<&str>,
    duration: Option<&str>,
    owner: Option<&str>,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let next_start = start
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    if let Some(s) = next_start.as_deref()
      && specdraw_core::ir::gantt_time::CivilDate::parse_iso(s).is_none()
    {
      return Err(format!("Invalid start date '{s}'; expected YYYY-MM-DD."));
    }
    let next_dur = duration
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    if let Some(d) = next_dur.as_deref()
      && specdraw_core::ir::gantt_time::parse_duration_days(d).is_none()
    {
      return Err(format!(
        "Invalid duration '{d}'; expected e.g. 14d, 2w, 1m, or 12h."
      ));
    }
    let next_owner = owner
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    let next_progress = if status == GanttTaskStatus::Milestone {
      None
    } else {
      progress.map(|p| p.min(100))
    };

    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Gantt(gantt) => gantt.tasks.iter_mut().find(|t| t.id == id).map(|t| {
        let changed = t.status != status
          || t.progress != next_progress
          || t.start != next_start
          || t.duration != next_dur
          || t.owner != next_owner;
        t.status = status;
        t.progress = next_progress;
        t.start = next_start;
        t.duration = next_dur;
        t.owner = next_owner;
        changed
      }),
      _ => return Err("Gantt task semantics are only supported on Gantt diagrams.".to_owned()),
    };
    match updated {
      None => Err(format!("Gantt task '{id}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(before, format!("Update Gantt Task {id}"));
        Ok(true)
      }
    }
  }

  /// Changes the time-axis tick granularity (`Auto`/`Day`/`Week`/`Month`/`Quarter`) on a Gantt diagram.
  pub fn set_gantt_tick_unit(&mut self, tick_unit: GanttTickUnit) -> Result<bool, String> {
    self.flush_pending_history();
    let current = match &self.doc.diagram {
      Diagram::Gantt(gantt) => gantt.tick_unit,
      _ => return Err("Time-axis scale is only supported on Gantt diagrams.".to_owned()),
    };
    if current == tick_unit {
      return Ok(false);
    }
    let before = self.doc.clone();
    if let Diagram::Gantt(gantt) = &mut self.doc.diagram {
      gantt.tick_unit = tick_unit;
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("Gantt Axis -> {}", tick_unit.label()));
    Ok(true)
  }

  /// Sets or clears the vertical `today` baseline date (`YYYY-MM-DD`) on a Gantt diagram.
  pub fn set_gantt_today(&mut self, today: Option<&str>) -> Result<bool, String> {
    self.flush_pending_history();
    let next_today = today
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    if let Some(d) = next_today.as_deref()
      && specdraw_core::ir::gantt_time::CivilDate::parse_iso(d).is_none()
    {
      return Err(format!("Invalid today date '{d}'; expected YYYY-MM-DD."));
    }
    let current = match &self.doc.diagram {
      Diagram::Gantt(gantt) => gantt.today.clone(),
      _ => return Err("Today marker is only supported on Gantt diagrams.".to_owned()),
    };
    if current == next_today {
      return Ok(false);
    }
    let before = self.doc.clone();
    if let Diagram::Gantt(gantt) = &mut self.doc.diagram {
      gantt.today = next_today;
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(before, "Update Gantt Today Marker");
    Ok(true)
  }

  /// Reads the document-level layout configuration for the active diagram kind.
  #[must_use]
  pub fn diagram_layout_config(&self) -> DiagramLayoutConfig {
    match &self.doc.diagram {
      Diagram::Flowchart(flow) => DiagramLayoutConfig::Direction(flow.direction),
      Diagram::Class(cd) => DiagramLayoutConfig::Direction(cd.direction),
      Diagram::Er(er) => DiagramLayoutConfig::Direction(er.direction),
      Diagram::State(sd) => DiagramLayoutConfig::Direction(sd.direction),
      Diagram::C4(c4) => DiagramLayoutConfig::C4 {
        level: c4.level,
        direction: c4.direction,
      },
      Diagram::Gantt(gantt) => DiagramLayoutConfig::Gantt {
        tick_unit: gantt.tick_unit,
        today: gantt.today.clone(),
      },
      Diagram::Mindmap(mm) => DiagramLayoutConfig::MindmapLayout(mm.layout),
      Diagram::Sequence(seq) => DiagramLayoutConfig::SequenceAutonumber(seq.autonumber),
      Diagram::Arch(_) => DiagramLayoutConfig::ArchFixed,
    }
  }

  /// Changes the primary growth direction (`TB`/`LR`/`BT`/`RL`) on layered diagrams
  /// (`flowchart`, `class`, `er`, `state`, `c4`), clearing stale positional pins in the same
  /// atomic Undo snapshot so the new direction takes effect immediately.
  pub fn set_diagram_direction(&mut self, dir: FlowDirection) -> Result<bool, String> {
    self.flush_pending_history();
    let current = match &self.doc.diagram {
      Diagram::Flowchart(flow) => flow.direction,
      Diagram::Class(cd) => cd.direction,
      Diagram::Er(er) => er.direction,
      Diagram::State(sd) => sd.direction,
      Diagram::C4(c4) => c4.direction,
      _ => {
        return Err(
          "Direction switching is only supported on flowchart, class, ER, state, and C4 diagrams."
            .to_owned(),
        );
      }
    };
    if current == dir {
      return Ok(false);
    }
    let before = self.doc.clone();
    match &mut self.doc.diagram {
      Diagram::Flowchart(flow) => flow.direction = dir,
      Diagram::Class(cd) => cd.direction = dir,
      Diagram::Er(er) => er.direction = dir,
      Diagram::State(sd) => sd.direction = dir,
      Diagram::C4(c4) => c4.direction = dir,
      _ => {}
    }
    self.clear_positional_overrides_in_place();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("Layout Direction -> {}", dir.short_label()));
    Ok(true)
  }

  /// Changes the growth layout (`Balanced`/`Right`/`Left`) of a `mindmap` diagram,
  /// clearing stale positional pins in the same atomic Undo snapshot.
  pub fn set_mindmap_layout(&mut self, layout: MindmapLayout) -> Result<bool, String> {
    self.flush_pending_history();
    let current = match &self.doc.diagram {
      Diagram::Mindmap(mm) => mm.layout,
      _ => return Err("Mindmap layout is only supported on mindmaps.".to_owned()),
    };
    if current == layout {
      return Ok(false);
    }
    let before = self.doc.clone();
    if let Diagram::Mindmap(mm) = &mut self.doc.diagram {
      mm.layout = layout;
    }
    self.clear_positional_overrides_in_place();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("Mindmap Layout -> {}", layout.label()));
    Ok(true)
  }

  /// Toggles automatic message numbering (`autonumber`) on a UML `sequence` diagram.
  pub fn set_sequence_autonumber(&mut self, autonumber: bool) -> Result<bool, String> {
    self.flush_pending_history();
    let current = match &self.doc.diagram {
      Diagram::Sequence(seq) => seq.autonumber,
      _ => return Err("Autonumber is only supported on sequence diagrams.".to_owned()),
    };
    if current == autonumber {
      return Ok(false);
    }
    let before = self.doc.clone();
    if let Diagram::Sequence(seq) = &mut self.doc.diagram {
      seq.autonumber = autonumber;
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(
      before,
      format!(
        "Sequence Autonumber {}",
        if autonumber { "On" } else { "Off" }
      ),
    );
    Ok(true)
  }
}

fn normalize_entity_target(sel: &EntitySelection) -> (&str, EntityKind) {
  if let Some(layer_id) = sel.id.strip_prefix("__sidebar:") {
    return (layer_id, EntityKind::Layer);
  }
  let clean = sel.id.strip_suffix("_footer").unwrap_or(sel.id.as_str());
  (clean, sel.kind)
}

fn find_mindmap_node<'a>(node: &'a MindmapNode, id: &str) -> Option<&'a MindmapNode> {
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

fn find_mindmap_node_mut<'a>(node: &'a mut MindmapNode, id: &str) -> Option<&'a mut MindmapNode> {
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

fn collect_mindmap_ids(node: &MindmapNode, out: &mut HashSet<String>) {
  out.insert(node.id.clone());
  for child in &node.children {
    collect_mindmap_ids(child, out);
  }
}

fn remove_mindmap_subtree(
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

fn opposite_side(side: Side) -> Side {
  match side {
    Side::Top => Side::Bottom,
    Side::Bottom => Side::Top,
    Side::Left => Side::Right,
    Side::Right => Side::Left,
  }
}

fn split_seq_message_by_key(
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

fn collect_seq_incident_edges(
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

fn prune_seq_messages_for_participant(events: &mut Vec<SeqEvent>, participant_id: &str) -> usize {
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

fn remove_edge_by_key<T>(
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

fn prune_seq_events_for_participant(events: &mut Vec<SeqEvent>, participant_id: &str) -> usize {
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

fn remove_seq_message_by_key(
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

fn is_empty_node_override(ov: &NodeOverride) -> bool {
  ov.x.is_none()
    && ov.y.is_none()
    && ov.dx == 0.0
    && ov.dy == 0.0
    && ov.width.is_none()
    && ov.collapsed.is_none()
    && ov.tone.is_none()
}

fn apply_node_delta(entry: &mut NodeOverride, dx: f64, dy: f64, is_sequence: bool) {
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

fn collect_all_doc_ids(doc: &Document) -> HashSet<String> {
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

fn collect_mindmap_node_options(node: &MindmapNode, out: &mut Vec<(String, String)>) {
  out.push((node.id.clone(), node.title.clone()));
  for c in &node.children {
    collect_mindmap_node_options(c, out);
  }
}

fn collect_seq_event_ids(events: &[SeqEvent], out: &mut HashSet<String>) {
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

fn next_unique_id(doc: &Document, prefix: &str) -> (String, usize) {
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

fn next_arch_slot(layer: &ArchLayer) -> (u8, Option<f32>, Option<f32>) {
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

fn append_mindmap_child(node: &mut MindmapNode, target_id: &str, child: MindmapNode) -> bool {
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

fn duplicate_mindmap_sibling(parent: &mut MindmapNode, target_id: &str, new_id: &str) -> bool {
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
