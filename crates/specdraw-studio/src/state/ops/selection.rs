//! Selection, multi-select batch transforms, drag overrides, tone & focus operations.

use super::super::*;
use super::*;

impl StudioWorkspace {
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
}
