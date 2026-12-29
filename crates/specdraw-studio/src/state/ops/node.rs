//! Node authoring, auto-layout, duplication, and diagram-specific node semantics.

use super::super::*;
use super::*;

impl StudioWorkspace {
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
  pub(in crate::state) fn pin_all_node_positions(&mut self, preserve_arch_auto_widths: bool) {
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

  pub(super) fn clear_positional_overrides_in_place(&mut self) -> bool {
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
  pub(super) fn estimated_new_node_size(&self, shape_hint: Option<FlowShape>) -> (f64, f64) {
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
  pub(super) fn find_group_at_svg_point(&self, svg_x: f64, svg_y: f64) -> Option<String> {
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
  pub(super) fn find_open_node_slot(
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
  pub(super) fn insert_semantic_node(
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
  pub(super) fn push_semantic_edge(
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

  /// Sets or clears the optional pure-SVG tech-stack or custom icon on an `arch`,
  /// `flowchart`, or `c4` node with single-step Undo.
  pub fn set_node_icon(&mut self, node_id: &str, icon: Option<&str>) -> Result<bool, String> {
    self.flush_pending_history();
    let id = node_id.trim();
    let normalized = match icon.map(str::trim).filter(|s| !s.is_empty()) {
      None => None,
      Some(raw) => {
        let Some(found) = specdraw_core::render::icons::resolve_icon(raw, self.engine.icons())
        else {
          return Err(format!("Unknown icon '{raw}'."));
        };
        Some((found.id().to_owned(), found.label().to_owned()))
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
}
