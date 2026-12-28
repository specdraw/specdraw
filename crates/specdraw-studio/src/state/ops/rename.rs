//! Document title editing, entity text lookup, renaming, and cascading entity deletion.

use super::super::*;
use super::*;

impl StudioWorkspace {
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
}
