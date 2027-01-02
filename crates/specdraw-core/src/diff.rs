//! Deterministic semantic topology diff and visual highlight SVG generator
//! (`specdraw-core::diff`).
//!
//! Compares two canonical IR v0.1 [`Document`]s across all 9 engineering diagram
//! kinds while ignoring formatting whitespace, key ordering, and visual `overrides`.
//! Produces:
//! - A machine-readable [`DiagramDiff`] classifying added, removed, and modified
//!   groups, nodes, and edges (including ER column-level & UML member-level deltas)
//!   with deterministic breaking-change detection.
//! - A pure-SVG visual diff overlay ([`render_diff_svg`], zero `<foreignObject>`)
//!   annotating added (emerald `#16A34A`), modified (amber `#D97706`), and removed
//!   (crimson `#DC2626`) entities directly over the rendered target diagram.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::import::{ImportSourceFormat, SourceFormat};
use crate::ir::{
  Diagram, DiagramKind, Document, MindmapNode, SeqEvent, ThemePreset, deterministic_edge_key,
};
use crate::render::{Engine, RenderError, RenderTarget};
use crate::text::{
  FontWeight, ShapedText, TextAlign, TextEngine, TextRenderMode, TextStyle, xml_escape,
};
use crate::theme::ResolvedTheme;

// ============================================================================
// Public Diff Data Model
// ============================================================================

/// Single attribute delta on a modified document, group, node, or edge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldChange {
  pub field: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub before: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub after: Option<String>,
  pub breaking: bool,
}

/// Summary of an added or removed entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityEntry {
  pub id: String,
  pub label: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub detail: Option<String>,
}

/// Summary of a modified entity with exact field-level deltas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModifiedEntity {
  pub id: String,
  pub label: String,
  pub changes: Vec<FieldChange>,
  pub breaking: bool,
}

/// Added / removed / modified partition for a single entity category.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityDiffSet {
  pub added: Vec<EntityEntry>,
  pub removed: Vec<EntityEntry>,
  pub modified: Vec<ModifiedEntity>,
}

impl EntityDiffSet {
  /// Returns `true` when there are zero added, removed, or modified entries.
  #[must_use]
  pub fn is_empty(&self) -> bool {
    self.added.is_empty() && self.removed.is_empty() && self.modified.is_empty()
  }
}

/// Compact summary counters for CI, PR comments, and MCP responses.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffCounts {
  pub groups_added: usize,
  pub groups_removed: usize,
  pub groups_modified: usize,
  pub nodes_added: usize,
  pub nodes_removed: usize,
  pub nodes_modified: usize,
  pub edges_added: usize,
  pub edges_removed: usize,
  pub edges_modified: usize,
  pub breaking_changes: usize,
}

impl DiffCounts {
  /// Total added entities across groups, nodes, and edges.
  #[must_use]
  pub const fn total_added(&self) -> usize {
    self.groups_added + self.nodes_added + self.edges_added
  }

  /// Total removed entities across groups, nodes, and edges.
  #[must_use]
  pub const fn total_removed(&self) -> usize {
    self.groups_removed + self.nodes_removed + self.edges_removed
  }

  /// Total modified entities across groups, nodes, and edges.
  #[must_use]
  pub const fn total_modified(&self) -> usize {
    self.groups_modified + self.nodes_modified + self.edges_modified
  }
}

/// Complete deterministic semantic diff between two SpecDraw IR documents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagramDiff {
  pub has_changes: bool,
  pub has_breaking: bool,
  pub old_kind: DiagramKind,
  pub new_kind: DiagramKind,
  pub kind_changed: bool,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub meta_changes: Vec<FieldChange>,
  pub groups: EntityDiffSet,
  pub nodes: EntityDiffSet,
  pub edges: EntityDiffSet,
  pub counts: DiffCounts,
}

impl DiagramDiff {
  /// Formats a concise human-readable terminal / PR markdown summary.
  #[must_use]
  pub fn format_text(&self) -> String {
    let mut out = String::new();
    if !self.has_changes {
      let _ = writeln!(
        out,
        "No semantic architecture changes ({}).",
        self.new_kind.as_str()
      );
      return out;
    }

    let breaking_tag = if self.has_breaking {
      format!(" [BREAKING: {}]", self.counts.breaking_changes)
    } else {
      String::new()
    };
    let kind_hdr = if self.kind_changed {
      format!("{} -> {}", self.old_kind.as_str(), self.new_kind.as_str())
    } else {
      self.new_kind.as_str().to_owned()
    };
    let _ = writeln!(
      out,
      "SpecDraw Semantic Diff ({kind_hdr}): +{} added, ~{} modified, -{} removed{breaking_tag}",
      self.counts.total_added(),
      self.counts.total_modified(),
      self.counts.total_removed()
    );

    if !self.meta_changes.is_empty() {
      out.push_str("\nMetadata:\n");
      for c in &self.meta_changes {
        let _ = writeln!(
          out,
          "  ~ {}: {} -> {}",
          c.field,
          c.before.as_deref().unwrap_or("<none>"),
          c.after.as_deref().unwrap_or("<none>")
        );
      }
    }

    write_section(&mut out, "Groups / Layers", &self.groups);
    write_section(&mut out, "Nodes / Entities", &self.nodes);
    write_section(&mut out, "Edges / Relations", &self.edges);
    out
  }
}

fn write_section(out: &mut String, heading: &str, set: &EntityDiffSet) {
  if set.is_empty() {
    return;
  }
  let _ = writeln!(out, "\n{heading}:");
  for e in &set.added {
    if let Some(detail) = &e.detail {
      let _ = writeln!(out, "  + {} ({}) — {}", e.id, e.label, detail);
    } else {
      let _ = writeln!(out, "  + {} ({})", e.id, e.label);
    }
  }
  for e in &set.removed {
    if let Some(detail) = &e.detail {
      let _ = writeln!(out, "  - {} ({}) — {} [breaking]", e.id, e.label, detail);
    } else {
      let _ = writeln!(out, "  - {} ({}) [breaking]", e.id, e.label);
    }
  }
  for m in &set.modified {
    let btag = if m.breaking { " [breaking]" } else { "" };
    let _ = writeln!(out, "  ~ {} ({}){btag}", m.id, m.label);
    for c in &m.changes {
      let cb = if c.breaking { " [breaking]" } else { "" };
      let _ = writeln!(
        out,
        "      {}: {} -> {}{cb}",
        c.field,
        c.before.as_deref().unwrap_or("<none>"),
        c.after.as_deref().unwrap_or("<none>")
      );
    }
  }
}

/// Output produced by [`render_diff_svg`].
#[derive(Debug, Clone)]
pub struct DiffSvgOutput {
  pub svg: String,
  pub width: u32,
  pub height: u32,
}

// ============================================================================
// Normalized Semantic Snapshot (All 9 Diagram Kinds)
// ============================================================================

#[derive(Debug, Clone)]
struct GroupSnap {
  label: String,
  attrs: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
struct NodeSnap {
  label: String,
  detail: Option<String>,
  attrs: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
struct EdgeSnap {
  label: String,
  detail: Option<String>,
  attrs: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
struct SemanticSnapshot {
  groups: BTreeMap<String, GroupSnap>,
  nodes: BTreeMap<String, NodeSnap>,
  edges: BTreeMap<String, EdgeSnap>,
}

fn insert_opt(attrs: &mut BTreeMap<String, String>, key: &str, val: Option<&str>) {
  if let Some(v) = val.map(str::trim).filter(|s| !s.is_empty()) {
    attrs.insert(key.to_owned(), v.to_owned());
  }
}

fn alloc_edge_key(
  explicit_id: Option<&str>,
  from: &str,
  to: &str,
  pair_counts: &mut HashMap<(String, String), usize>,
) -> String {
  let occ = if explicit_id.is_some() {
    0
  } else {
    let entry = pair_counts
      .entry((from.to_owned(), to.to_owned()))
      .or_insert(0);
    let cur = *entry;
    *entry += 1;
    cur
  };
  deterministic_edge_key(explicit_id, from, to, occ)
}

fn extract_snapshot(doc: &Document) -> SemanticSnapshot {
  let mut snap = SemanticSnapshot::default();
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();

  match &doc.diagram {
    Diagram::Arch(arch) => {
      for layer in &arch.layers {
        let mut gattrs = BTreeMap::new();
        gattrs.insert("name".to_owned(), layer.name.clone());
        gattrs.insert("tone".to_owned(), layer.tone.as_str().to_owned());
        snap.groups.insert(
          layer.id.clone(),
          GroupSnap {
            label: layer.name.clone(),
            attrs: gattrs,
          },
        );
        for node in &layer.nodes {
          let mut nattrs = BTreeMap::new();
          nattrs.insert("title".to_owned(), node.title.clone());
          nattrs.insert("layer".to_owned(), layer.id.clone());
          nattrs.insert("shape".to_owned(), format!("{:?}", node.shape));
          insert_opt(&mut nattrs, "subtitle", node.subtitle.as_deref());
          insert_opt(&mut nattrs, "icon", node.icon.as_deref());
          if node.featured {
            nattrs.insert("featured".to_owned(), "true".to_owned());
          }
          if node.dashed {
            nattrs.insert("dashed".to_owned(), "true".to_owned());
          }
          snap.nodes.insert(
            node.id.clone(),
            NodeSnap {
              label: node.title.clone(),
              detail: Some(format!("layer: {}", layer.name)),
              attrs: nattrs,
            },
          );
        }
      }
      for edge in &arch.edges {
        let key = alloc_edge_key(edge.id.as_deref(), &edge.from, &edge.to, &mut pair_counts);
        let mut eattrs = BTreeMap::new();
        eattrs.insert("from".to_owned(), edge.from.clone());
        eattrs.insert("to".to_owned(), edge.to.clone());
        eattrs.insert("kind".to_owned(), format!("{:?}", edge.kind));
        insert_opt(&mut eattrs, "label", edge.label.as_deref());
        if edge.bidirectional {
          eattrs.insert("bidirectional".to_owned(), "true".to_owned());
        }
        snap.edges.insert(
          key,
          EdgeSnap {
            label: format!("{} -> {}", edge.from, edge.to),
            detail: edge.label.clone(),
            attrs: eattrs,
          },
        );
      }
    }
    Diagram::Flowchart(flow) => {
      for grp in &flow.groups {
        let mut gattrs = BTreeMap::new();
        gattrs.insert("title".to_owned(), grp.title.clone());
        insert_opt(&mut gattrs, "parent", grp.parent.as_deref());
        snap.groups.insert(
          grp.id.clone(),
          GroupSnap {
            label: grp.title.clone(),
            attrs: gattrs,
          },
        );
      }
      for node in &flow.nodes {
        let mut nattrs = BTreeMap::new();
        nattrs.insert("label".to_owned(), node.label.clone());
        nattrs.insert("shape".to_owned(), format!("{:?}", node.shape));
        insert_opt(&mut nattrs, "subtitle", node.subtitle.as_deref());
        insert_opt(&mut nattrs, "icon", node.icon.as_deref());
        insert_opt(&mut nattrs, "group", node.group.as_deref());
        snap.nodes.insert(
          node.id.clone(),
          NodeSnap {
            label: node.label.clone(),
            detail: node.group.as_ref().map(|g| format!("group: {g}")),
            attrs: nattrs,
          },
        );
      }
      for edge in &flow.edges {
        let key = alloc_edge_key(edge.id.as_deref(), &edge.from, &edge.to, &mut pair_counts);
        let mut eattrs = BTreeMap::new();
        eattrs.insert("from".to_owned(), edge.from.clone());
        eattrs.insert("to".to_owned(), edge.to.clone());
        eattrs.insert("kind".to_owned(), format!("{:?}", edge.kind));
        insert_opt(&mut eattrs, "label", edge.label.as_deref());
        if edge.bidirectional {
          eattrs.insert("bidirectional".to_owned(), "true".to_owned());
        }
        snap.edges.insert(
          key,
          EdgeSnap {
            label: format!("{} -> {}", edge.from, edge.to),
            detail: edge.label.clone(),
            attrs: eattrs,
          },
        );
      }
    }
    Diagram::C4(c4) => {
      for b in &c4.boundaries {
        let mut gattrs = BTreeMap::new();
        gattrs.insert("title".to_owned(), b.title.clone());
        gattrs.insert("kind".to_owned(), format!("{:?}", b.kind));
        insert_opt(&mut gattrs, "parent", b.parent.as_deref());
        snap.groups.insert(
          b.id.clone(),
          GroupSnap {
            label: b.title.clone(),
            attrs: gattrs,
          },
        );
      }
      for el in &c4.elements {
        let mut nattrs = BTreeMap::new();
        nattrs.insert("name".to_owned(), el.name.clone());
        nattrs.insert("kind".to_owned(), format!("{:?}", el.kind));
        insert_opt(&mut nattrs, "technology", el.technology.as_deref());
        insert_opt(&mut nattrs, "description", el.description.as_deref());
        insert_opt(&mut nattrs, "icon", el.icon.as_deref());
        insert_opt(&mut nattrs, "boundary", el.boundary.as_deref());
        if el.external {
          nattrs.insert("external".to_owned(), "true".to_owned());
        }
        snap.nodes.insert(
          el.id.clone(),
          NodeSnap {
            label: el.name.clone(),
            detail: el.technology.clone(),
            attrs: nattrs,
          },
        );
      }
      for rel in &c4.relations {
        let key = alloc_edge_key(rel.id.as_deref(), &rel.from, &rel.to, &mut pair_counts);
        let mut eattrs = BTreeMap::new();
        eattrs.insert("from".to_owned(), rel.from.clone());
        eattrs.insert("to".to_owned(), rel.to.clone());
        eattrs.insert("kind".to_owned(), format!("{:?}", rel.kind));
        insert_opt(&mut eattrs, "label", rel.label.as_deref());
        insert_opt(&mut eattrs, "technology", rel.technology.as_deref());
        snap.edges.insert(
          key,
          EdgeSnap {
            label: format!("{} -> {}", rel.from, rel.to),
            detail: rel.label.clone().or_else(|| rel.technology.clone()),
            attrs: eattrs,
          },
        );
      }
    }
    Diagram::Mindmap(mm) => {
      collect_mindmap_node(&mm.root, None, &mut snap, &mut pair_counts);
      for rel in &mm.relations {
        let key = alloc_edge_key(rel.id.as_deref(), &rel.from, &rel.to, &mut pair_counts);
        let mut eattrs = BTreeMap::new();
        eattrs.insert("from".to_owned(), rel.from.clone());
        eattrs.insert("to".to_owned(), rel.to.clone());
        eattrs.insert("kind".to_owned(), format!("{:?}", rel.kind));
        insert_opt(&mut eattrs, "label", rel.label.as_deref());
        snap.edges.insert(
          key,
          EdgeSnap {
            label: format!("{} -> {}", rel.from, rel.to),
            detail: rel.label.clone(),
            attrs: eattrs,
          },
        );
      }
    }
    Diagram::Sequence(seq) => {
      for p in &seq.participants {
        let mut nattrs = BTreeMap::new();
        nattrs.insert("label".to_owned(), p.label.clone());
        nattrs.insert("kind".to_owned(), p.kind.as_str().to_owned());
        insert_opt(&mut nattrs, "subtitle", p.subtitle.as_deref());
        snap.nodes.insert(
          p.id.clone(),
          NodeSnap {
            label: p.label.clone(),
            detail: Some(p.kind.as_str().to_owned()),
            attrs: nattrs,
          },
        );
      }
      collect_seq_events(&seq.events, None, &mut snap, &mut pair_counts);
    }
    Diagram::Class(cls) => {
      for pkg in &cls.packages {
        let mut gattrs = BTreeMap::new();
        gattrs.insert("title".to_owned(), pkg.title.clone());
        insert_opt(&mut gattrs, "parent", pkg.parent.as_deref());
        snap.groups.insert(
          pkg.id.clone(),
          GroupSnap {
            label: pkg.title.clone(),
            attrs: gattrs,
          },
        );
      }
      for c in &cls.classes {
        let mut nattrs = BTreeMap::new();
        nattrs.insert("name".to_owned(), c.name.clone());
        nattrs.insert("stereotype".to_owned(), c.stereotype.as_str().to_owned());
        insert_opt(&mut nattrs, "package", c.package.as_deref());
        for attr in &c.attributes {
          let sig = format!(
            "{}{}{}",
            attr.visibility.symbol(),
            if attr.is_static { "static " } else { "" },
            attr.name
          );
          nattrs.insert(format!("attribute.{}", attr.name), sig);
        }
        for method in &c.methods {
          let sig = format!(
            "{}{}{}",
            method.visibility.symbol(),
            if method.is_static { "static " } else { "" },
            method.name
          );
          nattrs.insert(format!("method.{}", method.name), sig);
        }
        snap.nodes.insert(
          c.id.clone(),
          NodeSnap {
            label: c.name.clone(),
            detail: Some(c.stereotype.as_str().to_owned()),
            attrs: nattrs,
          },
        );
      }
      for rel in &cls.relations {
        let key = alloc_edge_key(rel.id.as_deref(), &rel.from, &rel.to, &mut pair_counts);
        let mut eattrs = BTreeMap::new();
        eattrs.insert("from".to_owned(), rel.from.clone());
        eattrs.insert("to".to_owned(), rel.to.clone());
        eattrs.insert("kind".to_owned(), format!("{:?}", rel.kind));
        insert_opt(&mut eattrs, "label", rel.label.as_deref());
        insert_opt(&mut eattrs, "from_card", rel.from_cardinality.as_deref());
        insert_opt(&mut eattrs, "to_card", rel.to_cardinality.as_deref());
        snap.edges.insert(
          key,
          EdgeSnap {
            label: format!("{} -> {}", rel.from, rel.to),
            detail: rel.label.clone(),
            attrs: eattrs,
          },
        );
      }
    }
    Diagram::Er(er) => {
      for grp in &er.groups {
        let mut gattrs = BTreeMap::new();
        gattrs.insert("title".to_owned(), grp.title.clone());
        insert_opt(&mut gattrs, "parent", grp.parent.as_deref());
        snap.groups.insert(
          grp.id.clone(),
          GroupSnap {
            label: grp.title.clone(),
            attrs: gattrs,
          },
        );
      }
      for ent in &er.entities {
        let mut nattrs = BTreeMap::new();
        nattrs.insert("name".to_owned(), ent.name.clone());
        insert_opt(&mut nattrs, "subtitle", ent.subtitle.as_deref());
        insert_opt(&mut nattrs, "group", ent.group.as_deref());
        for col in &ent.columns {
          let key_str = match col.key {
            Some(k) => format!(" {k:?}"),
            None => String::new(),
          };
          let null_str = if col.nullable { " NULL" } else { " NOT NULL" };
          nattrs.insert(
            format!("column.{}", col.name),
            format!("{}{key_str}{null_str}", col.data_type),
          );
        }
        snap.nodes.insert(
          ent.id.clone(),
          NodeSnap {
            label: ent.name.clone(),
            detail: Some(format!("{} columns", ent.columns.len())),
            attrs: nattrs,
          },
        );
      }
      for rel in &er.relations {
        let key = alloc_edge_key(rel.id.as_deref(), &rel.from, &rel.to, &mut pair_counts);
        let mut eattrs = BTreeMap::new();
        eattrs.insert("from".to_owned(), rel.from.clone());
        eattrs.insert("to".to_owned(), rel.to.clone());
        eattrs.insert("from_card".to_owned(), format!("{:?}", rel.from_card));
        eattrs.insert("to_card".to_owned(), format!("{:?}", rel.to_card));
        eattrs.insert("identifying".to_owned(), rel.identifying.to_string());
        insert_opt(&mut eattrs, "label", rel.label.as_deref());
        snap.edges.insert(
          key,
          EdgeSnap {
            label: format!("{} -> {}", rel.from, rel.to),
            detail: rel.label.clone(),
            attrs: eattrs,
          },
        );
      }
    }
    Diagram::State(st) => {
      for reg in &st.regions {
        let mut gattrs = BTreeMap::new();
        gattrs.insert("title".to_owned(), reg.title.clone());
        insert_opt(&mut gattrs, "parent", reg.parent.as_deref());
        snap.groups.insert(
          reg.id.clone(),
          GroupSnap {
            label: reg.title.clone(),
            attrs: gattrs,
          },
        );
      }
      for node in &st.states {
        let mut nattrs = BTreeMap::new();
        nattrs.insert("label".to_owned(), node.label.clone());
        nattrs.insert("kind".to_owned(), node.kind.as_str().to_owned());
        insert_opt(&mut nattrs, "region", node.region.as_deref());
        insert_opt(&mut nattrs, "entry_action", node.entry_action.as_deref());
        insert_opt(&mut nattrs, "exit_action", node.exit_action.as_deref());
        snap.nodes.insert(
          node.id.clone(),
          NodeSnap {
            label: node.label.clone(),
            detail: Some(node.kind.as_str().to_owned()),
            attrs: nattrs,
          },
        );
      }
      for tr in &st.transitions {
        let key = alloc_edge_key(tr.id.as_deref(), &tr.from, &tr.to, &mut pair_counts);
        let mut eattrs = BTreeMap::new();
        eattrs.insert("from".to_owned(), tr.from.clone());
        eattrs.insert("to".to_owned(), tr.to.clone());
        eattrs.insert("kind".to_owned(), format!("{:?}", tr.kind));
        insert_opt(&mut eattrs, "event", tr.event.as_deref());
        insert_opt(&mut eattrs, "guard", tr.guard.as_deref());
        insert_opt(&mut eattrs, "action", tr.action.as_deref());
        snap.edges.insert(
          key,
          EdgeSnap {
            label: format!("{} -> {}", tr.from, tr.to),
            detail: tr.event.clone(),
            attrs: eattrs,
          },
        );
      }
    }
    Diagram::Gantt(gantt) => {
      for sec in &gantt.sections {
        let mut gattrs = BTreeMap::new();
        gattrs.insert("title".to_owned(), sec.title.clone());
        snap.groups.insert(
          sec.id.clone(),
          GroupSnap {
            label: sec.title.clone(),
            attrs: gattrs,
          },
        );
      }
      for task in &gantt.tasks {
        let mut nattrs = BTreeMap::new();
        nattrs.insert("label".to_owned(), task.label.clone());
        insert_opt(&mut nattrs, "section", task.section.as_deref());
        insert_opt(&mut nattrs, "start", task.start.as_deref());
        insert_opt(&mut nattrs, "end", task.end.as_deref());
        insert_opt(&mut nattrs, "duration", task.duration.as_deref());
        nattrs.insert("status".to_owned(), format!("{:?}", task.status));
        if let Some(p) = task.progress {
          nattrs.insert("progress".to_owned(), format!("{p}%"));
        }
        insert_opt(&mut nattrs, "owner", task.owner.as_deref());
        snap.nodes.insert(
          task.id.clone(),
          NodeSnap {
            label: task.label.clone(),
            detail: task.section.as_ref().map(|s| format!("section: {s}")),
            attrs: nattrs,
          },
        );
      }
      for dep in gantt.effective_dependencies() {
        let mut eattrs = BTreeMap::new();
        eattrs.insert("from".to_owned(), dep.from.clone());
        eattrs.insert("to".to_owned(), dep.to.clone());
        eattrs.insert("kind".to_owned(), format!("{:?}", dep.kind));
        insert_opt(&mut eattrs, "label", dep.label.as_deref());
        snap.edges.insert(
          dep.key,
          EdgeSnap {
            label: format!("{} -> {}", dep.from, dep.to),
            detail: dep.label,
            attrs: eattrs,
          },
        );
      }
    }
  }

  snap
}

fn collect_mindmap_node(
  node: &MindmapNode,
  parent_id: Option<&str>,
  snap: &mut SemanticSnapshot,
  pair_counts: &mut HashMap<(String, String), usize>,
) {
  let mut nattrs = BTreeMap::new();
  nattrs.insert("title".to_owned(), node.title.clone());
  insert_opt(&mut nattrs, "note", node.note.as_deref());
  insert_opt(&mut nattrs, "badge", node.badge.as_deref());
  insert_opt(&mut nattrs, "parent", parent_id);
  if node.collapsed {
    nattrs.insert("collapsed".to_owned(), "true".to_owned());
  }
  snap.nodes.insert(
    node.id.clone(),
    NodeSnap {
      label: node.title.clone(),
      detail: parent_id.map(|p| format!("parent: {p}")),
      attrs: nattrs,
    },
  );
  if let Some(pid) = parent_id {
    let key = alloc_edge_key(None, pid, &node.id, pair_counts);
    let mut eattrs = BTreeMap::new();
    eattrs.insert("from".to_owned(), pid.to_owned());
    eattrs.insert("to".to_owned(), node.id.clone());
    eattrs.insert("kind".to_owned(), "Branch".to_owned());
    snap.edges.insert(
      key,
      EdgeSnap {
        label: format!("{pid} -> {}", node.id),
        detail: None,
        attrs: eattrs,
      },
    );
  }
  for child in &node.children {
    collect_mindmap_node(child, Some(&node.id), snap, pair_counts);
  }
}

fn collect_seq_events(
  events: &[SeqEvent],
  fragment_ctx: Option<&str>,
  snap: &mut SemanticSnapshot,
  pair_counts: &mut HashMap<(String, String), usize>,
) {
  for ev in events {
    match ev {
      SeqEvent::Message(msg) => {
        let key = alloc_edge_key(msg.id.as_deref(), &msg.from, &msg.to, pair_counts);
        let mut eattrs = BTreeMap::new();
        eattrs.insert("from".to_owned(), msg.from.clone());
        eattrs.insert("to".to_owned(), msg.to.clone());
        eattrs.insert("label".to_owned(), msg.label.clone());
        eattrs.insert("kind".to_owned(), msg.kind.as_str().to_owned());
        insert_opt(&mut eattrs, "fragment", fragment_ctx);
        snap.edges.insert(
          key,
          EdgeSnap {
            label: format!("{} -> {}", msg.from, msg.to),
            detail: Some(msg.label.clone()),
            attrs: eattrs,
          },
        );
      }
      SeqEvent::Group(grp) => {
        let ctx_label = format!("{:?}: {}", grp.kind, grp.label);
        collect_seq_events(&grp.events, Some(&ctx_label), snap, pair_counts);
        for br in &grp.else_branches {
          let br_ctx = format!("{ctx_label} / {}", br.label);
          collect_seq_events(&br.events, Some(&br_ctx), snap, pair_counts);
        }
      }
      SeqEvent::Note(_) | SeqEvent::Divider(_) => {}
    }
  }
}

// ============================================================================
// Core Semantic Diff Algorithm
// ============================================================================

/// Computes a deterministic semantic topology diff between `old_doc` and `new_doc`.
///
/// Whitespace formatting, YAML vs JSON serialization differences, and visual
/// `overrides` (drag offsets, waypoints, viewport tweaks) are ignored.
#[must_use]
pub fn diff_documents(old_doc: &Document, new_doc: &Document) -> DiagramDiff {
  let old_kind = old_doc.kind();
  let new_kind = new_doc.kind();
  let kind_changed = old_kind != new_kind;

  let mut meta_changes = Vec::new();
  push_meta_change(
    &mut meta_changes,
    "title",
    Some(old_doc.meta.title.as_str()),
    Some(new_doc.meta.title.as_str()),
  );
  push_meta_change(
    &mut meta_changes,
    "subtitle",
    old_doc.meta.subtitle.as_deref(),
    new_doc.meta.subtitle.as_deref(),
  );
  push_meta_change(
    &mut meta_changes,
    "domain",
    old_doc.meta.domain.as_deref(),
    new_doc.meta.domain.as_deref(),
  );
  let old_stack = (!old_doc.meta.stack.is_empty()).then_some(old_doc.meta.stack.as_str());
  let new_stack = (!new_doc.meta.stack.is_empty()).then_some(new_doc.meta.stack.as_str());
  push_meta_change(&mut meta_changes, "stack", old_stack, new_stack);

  let old_snap = extract_snapshot(old_doc);
  let new_snap = extract_snapshot(new_doc);

  let groups = diff_groups(&old_snap.groups, &new_snap.groups);
  let nodes = diff_nodes(&old_snap.nodes, &new_snap.nodes, new_kind);
  let edges = diff_edges(&old_snap.edges, &new_snap.edges);

  let mut breaking_changes = 0usize;
  if kind_changed {
    breaking_changes += 1;
  }
  breaking_changes += nodes.removed.len();
  breaking_changes += edges.removed.len();
  breaking_changes += nodes.modified.iter().filter(|m| m.breaking).count();
  breaking_changes += edges.modified.iter().filter(|m| m.breaking).count();

  let counts = DiffCounts {
    groups_added: groups.added.len(),
    groups_removed: groups.removed.len(),
    groups_modified: groups.modified.len(),
    nodes_added: nodes.added.len(),
    nodes_removed: nodes.removed.len(),
    nodes_modified: nodes.modified.len(),
    edges_added: edges.added.len(),
    edges_removed: edges.removed.len(),
    edges_modified: edges.modified.len(),
    breaking_changes,
  };

  let has_changes = kind_changed
    || !meta_changes.is_empty()
    || !groups.is_empty()
    || !nodes.is_empty()
    || !edges.is_empty();

  DiagramDiff {
    has_changes,
    has_breaking: breaking_changes > 0,
    old_kind,
    new_kind,
    kind_changed,
    meta_changes,
    groups,
    nodes,
    edges,
    counts,
  }
}

/// Builds a [`DiagramDiff`] representing a newly introduced architecture document
/// where every group, node, and edge in `new_doc` is classified as added.
#[must_use]
pub fn diff_added_document(new_doc: &Document) -> DiagramDiff {
  let kind = new_doc.kind();
  let empty = SemanticSnapshot::default();
  let new_snap = extract_snapshot(new_doc);
  let groups = diff_groups(&empty.groups, &new_snap.groups);
  let nodes = diff_nodes(&empty.nodes, &new_snap.nodes, kind);
  let edges = diff_edges(&empty.edges, &new_snap.edges);
  let counts = DiffCounts {
    groups_added: groups.added.len(),
    nodes_added: nodes.added.len(),
    edges_added: edges.added.len(),
    ..DiffCounts::default()
  };
  let has_changes = !groups.is_empty() || !nodes.is_empty() || !edges.is_empty();
  DiagramDiff {
    has_changes,
    has_breaking: false,
    old_kind: kind,
    new_kind: kind,
    kind_changed: false,
    meta_changes: Vec::new(),
    groups,
    nodes,
    edges,
    counts,
  }
}

/// Builds a [`DiagramDiff`] representing a deleted architecture document where
/// every group, node, and edge in `old_doc` is classified as removed (breaking).
#[must_use]
pub fn diff_removed_document(old_doc: &Document) -> DiagramDiff {
  let kind = old_doc.kind();
  let old_snap = extract_snapshot(old_doc);
  let empty = SemanticSnapshot::default();
  let groups = diff_groups(&old_snap.groups, &empty.groups);
  let nodes = diff_nodes(&old_snap.nodes, &empty.nodes, kind);
  let edges = diff_edges(&old_snap.edges, &empty.edges);
  let breaking_changes = (nodes.removed.len() + edges.removed.len()).max(1);
  let counts = DiffCounts {
    groups_removed: groups.removed.len(),
    nodes_removed: nodes.removed.len(),
    edges_removed: edges.removed.len(),
    breaking_changes,
    ..DiffCounts::default()
  };
  DiagramDiff {
    has_changes: true,
    has_breaking: true,
    old_kind: kind,
    new_kind: kind,
    kind_changed: false,
    meta_changes: Vec::new(),
    groups,
    nodes,
    edges,
    counts,
  }
}

/// Augments a topology [`DiagramDiff`] with source-level breaking-contract deltas
/// across all `v1.0` and `v1.x` external source formats (including Terraform /
/// OpenTofu deleted stateful resources, exposed public security-group / firewall
/// ports, and destructive stateful attribute replacements).
pub fn augment_any_source_diff(
  source_format: SourceFormat,
  old_raw: &str,
  new_raw: &str,
  diff: &mut DiagramDiff,
) {
  if let Ok(legacy) = ImportSourceFormat::try_from(source_format) {
    augment_source_diff(legacy, old_raw, new_raw, diff);
    return;
  }
  if source_format == SourceFormat::Terraform {
    augment_terraform_source_diff(old_raw, new_raw, diff);
  } else if source_format == SourceFormat::GitHubActions {
    augment_gha_source_diff(old_raw, new_raw, diff);
  }
}

/// Augments a topology [`DiagramDiff`] with source-level breaking-contract deltas
/// that may be folded inside compact visual summaries (Kubernetes `Service` port
/// changes, OpenAPI endpoint removals, Protobuf RPC/field/tag mutations, and
/// GraphQL field/type/input-contract mutations).
pub fn augment_source_diff(
  source_format: ImportSourceFormat,
  old_raw: &str,
  new_raw: &str,
  diff: &mut DiagramDiff,
) {
  match source_format {
    ImportSourceFormat::Kubernetes => augment_k8s_source_diff(old_raw, new_raw, diff),
    ImportSourceFormat::OpenApi => augment_openapi_source_diff(old_raw, new_raw, diff),
    ImportSourceFormat::Protobuf => augment_proto_source_diff(old_raw, new_raw, diff),
    ImportSourceFormat::GraphQl => augment_graphql_source_diff(old_raw, new_raw, diff),
    _ => {}
  }
}

fn augment_terraform_source_diff(old_raw: &str, new_raw: &str, diff: &mut DiagramDiff) {
  let Ok(old_map) = crate::import::terraform::extract_terraform_contracts(old_raw) else {
    return;
  };
  let Ok(new_map) = crate::import::terraform::extract_terraform_contracts(new_raw) else {
    return;
  };

  let mut any_changed = false;

  // 1. Deleted stateful resources: attach explicit data-loss warning detail on `nodes.removed`
  //    (and ensure breaking status even if removed node was folded).
  for (node_id, old_res) in &old_map {
    if !new_map.contains_key(node_id) && old_res.stateful {
      let warning_detail = format!(
        "stateful resource deleted ({}) — potential data loss",
        old_res.resource_type
      );
      if let Some(entry) = diff.nodes.removed.iter_mut().find(|n| n.id == *node_id) {
        entry.detail = Some(warning_detail);
        any_changed = true;
      } else {
        upsert_node_field_changes(
          diff,
          node_id,
          &old_res.label,
          vec![FieldChange {
            field: "terraform.stateful.removed".to_owned(),
            before: Some(old_res.resource_type.clone()),
            after: None,
            breaking: true,
          }],
        );
        any_changed = true;
      }
    }
  }

  // 2. Modified existing resources:
  //    (a) newly added or widened public security-group / firewall ingress rules (`0.0.0.0/0`, `::/0`, `*`),
  //    (b) destructive force-replacement attributes or dropped `lifecycle.prevent_destroy` on stateful resources.
  for (node_id, old_res) in &old_map {
    let Some(new_res) = new_map.get(node_id) else {
      continue;
    };
    let mut extra_changes: Vec<FieldChange> = Vec::new();

    let mut rule_keys: BTreeSet<&str> = BTreeSet::new();
    for k in old_res.public_ingress_rules.keys() {
      rule_keys.insert(k.as_str());
    }
    for k in new_res.public_ingress_rules.keys() {
      rule_keys.insert(k.as_str());
    }
    for key in rule_keys {
      let before = old_res.public_ingress_rules.get(key).map(String::as_str);
      let after = new_res.public_ingress_rules.get(key).map(String::as_str);
      if before != after {
        // Exposing a new public ingress rule (or changing an existing public exposure) is breaking;
        // removing/restricting a previously public CIDR is a safe security hardening change.
        let breaking = after.is_some();
        extra_changes.push(FieldChange {
          field: format!("terraform.security.public_ingress.{key}"),
          before: before.map(ToOwned::to_owned),
          after: after.map(ToOwned::to_owned),
          breaking,
        });
      }
    }

    if old_res.stateful {
      if old_res.prevent_destroy && !new_res.prevent_destroy {
        extra_changes.push(FieldChange {
          field: "terraform.lifecycle.prevent_destroy".to_owned(),
          before: Some("true".to_owned()),
          after: Some("false".to_owned()),
          breaking: true,
        });
      }
      let mut attr_keys: BTreeSet<&str> = BTreeSet::new();
      for k in old_res.force_new_attrs.keys() {
        attr_keys.insert(k.as_str());
      }
      for k in new_res.force_new_attrs.keys() {
        attr_keys.insert(k.as_str());
      }
      for attr in attr_keys {
        let before = old_res.force_new_attrs.get(attr).map(String::as_str);
        let after = new_res.force_new_attrs.get(attr).map(String::as_str);
        if before.is_some() && before != after {
          extra_changes.push(FieldChange {
            field: format!("terraform.stateful.force_replace.{attr}"),
            before: before.map(ToOwned::to_owned),
            after: after.map(ToOwned::to_owned),
            breaking: true,
          });
        }
      }
    }

    if !extra_changes.is_empty() {
      any_changed = true;
      upsert_node_field_changes(diff, node_id, &new_res.label, extra_changes);
    }
  }

  // 3. Newly added standalone security-group / firewall rule exposing sensitive ports publicly
  //    (SSH 22, RDP 3389, DB 5432/3306/6379/27017/1433/9200, or wildcard `all`).
  for (node_id, new_res) in &new_map {
    if old_map.contains_key(node_id) || new_res.public_ingress_rules.is_empty() {
      continue;
    }
    let mut extra_changes = Vec::new();
    for (rule_key, cidr) in &new_res.public_ingress_rules {
      if is_sensitive_public_port_rule(rule_key) {
        extra_changes.push(FieldChange {
          field: format!("terraform.security.public_ingress.{rule_key}"),
          before: None,
          after: Some(cidr.clone()),
          breaking: true,
        });
      }
    }
    if !extra_changes.is_empty() {
      any_changed = true;
      upsert_node_field_changes(diff, node_id, &new_res.label, extra_changes);
    }
  }

  if any_changed {
    recompute_diff_summary(diff);
  }
}

fn is_sensitive_public_port_rule(rule_key: &str) -> bool {
  let port_part = rule_key.split(':').nth(1).unwrap_or(rule_key);
  if port_part == "all" || port_part == "0-65535" {
    return true;
  }
  const SENSITIVE: &[u16] = &[
    22, 23, 3389, 5432, 3306, 6379, 27017, 1433, 9200, 9300, 2379,
  ];
  if let Some((start_s, end_s)) = port_part.split_once('-') {
    if let (Ok(s), Ok(e)) = (start_s.parse::<u16>(), end_s.parse::<u16>()) {
      return SENSITIVE.iter().any(|&p| p >= s && p <= e);
    }
    return false;
  }
  port_part
    .parse::<u16>()
    .is_ok_and(|p| SENSITIVE.contains(&p))
}

fn augment_gha_source_diff(old_raw: &str, new_raw: &str, diff: &mut DiagramDiff) {
  let Ok(old_wf) = crate::import::gha::extract_gha_contracts(old_raw) else {
    return;
  };
  let Ok(new_wf) = crate::import::gha::extract_gha_contracts(new_raw) else {
    return;
  };

  let mut any_changed = false;

  // 1. Removed workflow triggers (`on:` events) are breaking.
  let mut trigger_changes = Vec::new();
  for ev in &old_wf.triggers {
    if !new_wf.triggers.contains(ev) {
      trigger_changes.push(FieldChange {
        field: format!("gha.trigger.{ev}"),
        before: Some(ev.clone()),
        after: None,
        breaking: true,
      });
    }
  }
  if !trigger_changes.is_empty() {
    any_changed = true;
    upsert_node_field_changes(diff, "trigger", "Workflow Triggers", trigger_changes);
  }

  // 2. Removed `needs:` safety gates or dropped `environment:` approval protection on existing jobs.
  for (node_id, old_job) in &old_wf.jobs {
    let Some(new_job) = new_wf.jobs.get(node_id) else {
      continue;
    };
    let mut extra_changes = Vec::new();

    for req_need in &old_job.needs {
      if !new_job.needs.contains(req_need) {
        extra_changes.push(FieldChange {
          field: format!("gha.job.needs.{req_need}"),
          before: Some(req_need.clone()),
          after: None,
          breaking: true,
        });
      }
    }

    if let Some(old_env) = &old_job.environment
      && new_job.environment.as_deref() != Some(old_env.as_str())
    {
      extra_changes.push(FieldChange {
        field: "gha.job.environment".to_owned(),
        before: Some(old_env.clone()),
        after: new_job.environment.clone(),
        breaking: new_job.environment.is_none(),
      });
    }

    if !extra_changes.is_empty() {
      any_changed = true;
      upsert_node_field_changes(diff, node_id, &new_job.label, extra_changes);
    }
  }

  if any_changed {
    recompute_diff_summary(diff);
  }
}

fn augment_openapi_source_diff(old_raw: &str, new_raw: &str, diff: &mut DiagramDiff) {
  let Ok(old_tags) = crate::import::openapi::extract_openapi_contracts(old_raw) else {
    return;
  };
  let Ok(new_tags) = crate::import::openapi::extract_openapi_contracts(new_raw) else {
    return;
  };

  let mut any_added = false;
  let mut tag_ids: BTreeSet<&str> = BTreeSet::new();
  for id in old_tags.keys() {
    tag_ids.insert(id.as_str());
  }
  for id in new_tags.keys() {
    tag_ids.insert(id.as_str());
  }

  for tag_id in tag_ids {
    let old_tag = old_tags.get(tag_id);
    let new_tag = new_tags.get(tag_id);
    match (old_tag, new_tag) {
      (Some(old_t), Some(new_t)) => {
        let mut extra_changes = Vec::new();
        let mut ep_keys: BTreeSet<&str> = BTreeSet::new();
        for k in old_t.endpoints.keys() {
          ep_keys.insert(k.as_str());
        }
        for k in new_t.endpoints.keys() {
          ep_keys.insert(k.as_str());
        }
        for ep in ep_keys {
          let before = old_t.endpoints.get(ep).map(String::as_str);
          let after = new_t.endpoints.get(ep).map(String::as_str);
          if before != after {
            // Removing an existing `(METHOD, path)` endpoint is always breaking (DF-01).
            let breaking = before.is_some() && after.is_none();
            extra_changes.push(FieldChange {
              field: format!("openapi.endpoint.{ep}"),
              before: before.map(ToOwned::to_owned),
              after: after.map(ToOwned::to_owned),
              breaking,
            });
          }
        }
        if !extra_changes.is_empty() {
          any_added = true;
          upsert_node_field_changes(diff, tag_id, &new_t.label, extra_changes);
        }
      }
      (Some(old_t), None) => {
        // Entire tag domain deleted: already breaking in `nodes.removed` for `arch`,
        // but under `--to sequence` the tag node might not exist; record explicit endpoint removals
        // when the tag node isn't already in `nodes.removed`.
        if !diff.nodes.removed.iter().any(|n| n.id == tag_id) && !old_t.endpoints.is_empty() {
          let extra_changes: Vec<FieldChange> = old_t
            .endpoints
            .iter()
            .map(|(ep, val)| FieldChange {
              field: format!("openapi.endpoint.{ep}"),
              before: Some(val.clone()),
              after: None,
              breaking: true,
            })
            .collect();
          any_added = true;
          upsert_node_field_changes(diff, tag_id, &old_t.label, extra_changes);
        }
      }
      (None, Some(_)) | (None, None) => {}
    }
  }

  if any_added {
    recompute_diff_summary(diff);
  }
}

fn augment_proto_source_diff(old_raw: &str, new_raw: &str, diff: &mut DiagramDiff) {
  let Ok(old_map) = crate::import::proto::extract_proto_contracts(old_raw) else {
    return;
  };
  let Ok(new_map) = crate::import::proto::extract_proto_contracts(new_raw) else {
    return;
  };

  let mut any_added = false;
  for (node_id, old_ent) in &old_map {
    let Some(new_ent) = new_map.get(node_id) else {
      continue;
    };
    let mut extra_changes = Vec::new();
    let mut keys: BTreeSet<&str> = BTreeSet::new();
    for k in old_ent.members.keys() {
      keys.insert(k.as_str());
    }
    for k in new_ent.members.keys() {
      keys.insert(k.as_str());
    }
    for key in keys {
      let before = old_ent.members.get(key).map(String::as_str);
      let after = new_ent.members.get(key).map(String::as_str);
      if before != after {
        // Removing or changing any existing RPC, field type/tag, or enum value is breaking.
        let breaking = before.is_some();
        extra_changes.push(FieldChange {
          field: format!("proto.{}.{key}", old_ent.kind),
          before: before.map(ToOwned::to_owned),
          after: after.map(ToOwned::to_owned),
          breaking,
        });
      }
    }
    if !extra_changes.is_empty() {
      any_added = true;
      upsert_node_field_changes(diff, node_id, &new_ent.label, extra_changes);
    }
  }

  if any_added {
    recompute_diff_summary(diff);
  }
}

fn augment_graphql_source_diff(old_raw: &str, new_raw: &str, diff: &mut DiagramDiff) {
  let Ok(old_map) = crate::import::graphql::extract_graphql_contracts(old_raw) else {
    return;
  };
  let Ok(new_map) = crate::import::graphql::extract_graphql_contracts(new_raw) else {
    return;
  };

  let mut any_added = false;
  for (node_id, old_ent) in &old_map {
    let Some(new_ent) = new_map.get(node_id) else {
      continue;
    };
    let mut extra_changes = Vec::new();
    let mut keys: BTreeSet<&str> = BTreeSet::new();
    for k in old_ent.members.keys() {
      keys.insert(k.as_str());
    }
    for k in new_ent.members.keys() {
      keys.insert(k.as_str());
    }
    for key in keys {
      let before = old_ent.members.get(key);
      let after = new_ent.members.get(key);
      if before.map(|(s, _)| s.as_str()) != after.map(|(s, _)| s.as_str()) {
        // Removing/changing any existing field, enum value, or union member is breaking;
        // adding a new required (non-null without default) field on an `input` is also breaking.
        let breaking = before.is_some() || (new_ent.is_input && after.is_some_and(|(_, req)| *req));
        extra_changes.push(FieldChange {
          field: format!("graphql.{}.{key}", old_ent.kind),
          before: before.map(|(s, _)| s.clone()),
          after: after.map(|(s, _)| s.clone()),
          breaking,
        });
      }
    }
    if !extra_changes.is_empty() {
      any_added = true;
      upsert_node_field_changes(diff, node_id, &new_ent.label, extra_changes);
    }
  }

  if any_added {
    recompute_diff_summary(diff);
  }
}

fn augment_k8s_source_diff(old_raw: &str, new_raw: &str, diff: &mut DiagramDiff) {
  let Ok(old_contracts) = crate::import::k8s::extract_k8s_service_contracts(old_raw) else {
    return;
  };
  let Ok(new_contracts) = crate::import::k8s::extract_k8s_service_contracts(new_raw) else {
    return;
  };

  let mut any_added = false;
  for (node_id, old_svc) in &old_contracts {
    let Some(new_svc) = new_contracts.get(node_id) else {
      // Removed services are already counted as breaking in `diff.nodes.removed`.
      continue;
    };

    let mut extra_changes: Vec<FieldChange> = Vec::new();
    if old_svc.service_type != new_svc.service_type {
      extra_changes.push(FieldChange {
        field: "k8s.service.type".to_owned(),
        before: Some(old_svc.service_type.clone()),
        after: Some(new_svc.service_type.clone()),
        breaking: true,
      });
    }

    let mut port_keys: BTreeSet<&str> = BTreeSet::new();
    for k in old_svc.ports.keys() {
      port_keys.insert(k.as_str());
    }
    for k in new_svc.ports.keys() {
      port_keys.insert(k.as_str());
    }
    for key in port_keys {
      let before = old_svc.ports.get(key).map(String::as_str);
      let after = new_svc.ports.get(key).map(String::as_str);
      if before != after {
        // Removing or changing any existing service port is breaking; purely adding a new port is not.
        let breaking = before.is_some();
        extra_changes.push(FieldChange {
          field: format!("k8s.port.{key}"),
          before: before.map(ToOwned::to_owned),
          after: after.map(ToOwned::to_owned),
          breaking,
        });
      }
    }

    if !extra_changes.is_empty() {
      any_added = true;
      upsert_node_field_changes(diff, node_id, &new_svc.label, extra_changes);
    }
  }

  if any_added {
    recompute_diff_summary(diff);
  }
}

fn upsert_node_field_changes(
  diff: &mut DiagramDiff,
  node_id: &str,
  label: &str,
  extra: Vec<FieldChange>,
) {
  if let Some(existing) = diff.nodes.modified.iter_mut().find(|m| m.id == node_id) {
    for ch in extra {
      if !existing.changes.iter().any(|c| c.field == ch.field) {
        existing.breaking |= ch.breaking;
        existing.changes.push(ch);
      }
    }
  } else {
    let breaking = extra.iter().any(|c| c.breaking);
    diff.nodes.modified.push(ModifiedEntity {
      id: node_id.to_owned(),
      label: label.to_owned(),
      changes: extra,
      breaking,
    });
    diff.nodes.modified.sort_by(|a, b| a.id.cmp(&b.id));
  }
}

fn recompute_diff_summary(diff: &mut DiagramDiff) {
  let mut breaking_changes = 0usize;
  if diff.kind_changed {
    breaking_changes += 1;
  }
  breaking_changes += diff.nodes.removed.len();
  breaking_changes += diff.edges.removed.len();
  breaking_changes += diff.nodes.modified.iter().filter(|m| m.breaking).count();
  breaking_changes += diff.edges.modified.iter().filter(|m| m.breaking).count();

  diff.counts.groups_added = diff.groups.added.len();
  diff.counts.groups_removed = diff.groups.removed.len();
  diff.counts.groups_modified = diff.groups.modified.len();
  diff.counts.nodes_added = diff.nodes.added.len();
  diff.counts.nodes_removed = diff.nodes.removed.len();
  diff.counts.nodes_modified = diff.nodes.modified.len();
  diff.counts.edges_added = diff.edges.added.len();
  diff.counts.edges_removed = diff.edges.removed.len();
  diff.counts.edges_modified = diff.edges.modified.len();
  diff.counts.breaking_changes = breaking_changes;

  diff.has_breaking = breaking_changes > 0;
  diff.has_changes = diff.kind_changed
    || !diff.meta_changes.is_empty()
    || !diff.groups.is_empty()
    || !diff.nodes.is_empty()
    || !diff.edges.is_empty();
}

fn push_meta_change(
  out: &mut Vec<FieldChange>,
  field: &str,
  before: Option<&str>,
  after: Option<&str>,
) {
  let b = before.map(str::trim).filter(|s| !s.is_empty());
  let a = after.map(str::trim).filter(|s| !s.is_empty());
  if b != a {
    out.push(FieldChange {
      field: field.to_owned(),
      before: b.map(ToOwned::to_owned),
      after: a.map(ToOwned::to_owned),
      breaking: false,
    });
  }
}

fn diff_attr_maps(
  old_attrs: &BTreeMap<String, String>,
  new_attrs: &BTreeMap<String, String>,
  is_breaking_field: impl Fn(&str, Option<&str>, Option<&str>) -> bool,
) -> Vec<FieldChange> {
  let mut keys: BTreeSet<&str> = BTreeSet::new();
  for k in old_attrs.keys() {
    keys.insert(k.as_str());
  }
  for k in new_attrs.keys() {
    keys.insert(k.as_str());
  }
  let mut changes = Vec::new();
  for k in keys {
    let before = old_attrs.get(k).map(String::as_str);
    let after = new_attrs.get(k).map(String::as_str);
    if before != after {
      let breaking = is_breaking_field(k, before, after);
      changes.push(FieldChange {
        field: k.to_owned(),
        before: before.map(ToOwned::to_owned),
        after: after.map(ToOwned::to_owned),
        breaking,
      });
    }
  }
  changes
}

fn diff_groups(
  old_map: &BTreeMap<String, GroupSnap>,
  new_map: &BTreeMap<String, GroupSnap>,
) -> EntityDiffSet {
  let mut set = EntityDiffSet::default();
  for (id, g) in new_map {
    if !old_map.contains_key(id) {
      set.added.push(EntityEntry {
        id: id.clone(),
        label: g.label.clone(),
        detail: None,
      });
    }
  }
  for (id, g) in old_map {
    if !new_map.contains_key(id) {
      set.removed.push(EntityEntry {
        id: id.clone(),
        label: g.label.clone(),
        detail: None,
      });
    }
  }
  for (id, new_g) in new_map {
    if let Some(old_g) = old_map.get(id) {
      let changes = diff_attr_maps(&old_g.attrs, &new_g.attrs, |_, _, _| false);
      if !changes.is_empty() {
        set.modified.push(ModifiedEntity {
          id: id.clone(),
          label: new_g.label.clone(),
          changes,
          breaking: false,
        });
      }
    }
  }
  set
}

fn diff_nodes(
  old_map: &BTreeMap<String, NodeSnap>,
  new_map: &BTreeMap<String, NodeSnap>,
  kind: DiagramKind,
) -> EntityDiffSet {
  let mut set = EntityDiffSet::default();
  for (id, n) in new_map {
    if !old_map.contains_key(id) {
      set.added.push(EntityEntry {
        id: id.clone(),
        label: n.label.clone(),
        detail: n.detail.clone(),
      });
    }
  }
  for (id, n) in old_map {
    if !new_map.contains_key(id) {
      set.removed.push(EntityEntry {
        id: id.clone(),
        label: n.label.clone(),
        detail: n.detail.clone(),
      });
    }
  }
  for (id, new_n) in new_map {
    if let Some(old_n) = old_map.get(id) {
      let changes = diff_attr_maps(&old_n.attrs, &new_n.attrs, |field, before, after| {
        is_breaking_node_field_change(kind, field, before, after)
      });
      if !changes.is_empty() {
        let breaking = changes.iter().any(|c| c.breaking);
        set.modified.push(ModifiedEntity {
          id: id.clone(),
          label: new_n.label.clone(),
          changes,
          breaking,
        });
      }
    }
  }
  set
}

fn is_breaking_node_field_change(
  kind: DiagramKind,
  field: &str,
  before: Option<&str>,
  after: Option<&str>,
) -> bool {
  match kind {
    DiagramKind::Er if field.starts_with("column.") => {
      // Removing a column or tightening a column from NULL -> NOT NULL is breaking.
      if before.is_some() && after.is_none() {
        return true;
      }
      if let (Some(b), Some(a)) = (before, after)
        && b.ends_with(" NULL")
        && !b.ends_with(" NOT NULL")
        && a.ends_with(" NOT NULL")
      {
        return true;
      }
      false
    }
    DiagramKind::Class if field.starts_with("method.") || field.starts_with("attribute.") => {
      // Removing a public member (`+...`) is breaking.
      before.is_some_and(|b| b.starts_with('+')) && after.is_none()
    }
    _ => false,
  }
}

fn diff_edges(
  old_map: &BTreeMap<String, EdgeSnap>,
  new_map: &BTreeMap<String, EdgeSnap>,
) -> EntityDiffSet {
  let mut set = EntityDiffSet::default();
  for (id, e) in new_map {
    if !old_map.contains_key(id) {
      set.added.push(EntityEntry {
        id: id.clone(),
        label: e.label.clone(),
        detail: e.detail.clone(),
      });
    }
  }
  for (id, e) in old_map {
    if !new_map.contains_key(id) {
      set.removed.push(EntityEntry {
        id: id.clone(),
        label: e.label.clone(),
        detail: e.detail.clone(),
      });
    }
  }
  for (id, new_e) in new_map {
    if let Some(old_e) = old_map.get(id) {
      let changes = diff_attr_maps(&old_e.attrs, &new_e.attrs, |field, _, _| {
        field == "from" || field == "to"
      });
      if !changes.is_empty() {
        let breaking = changes.iter().any(|c| c.breaking);
        set.modified.push(ModifiedEntity {
          id: id.clone(),
          label: new_e.label.clone(),
          changes,
          breaking,
        });
      }
    }
  }
  set
}

// ============================================================================
// Pure-SVG Three-Tone Visual Diff Overlay (Zero <foreignObject>)
// ============================================================================

const COLOR_ADDED: &str = "#16A34A";
const COLOR_MODIFIED: &str = "#D97706";
const COLOR_REMOVED: &str = "#DC2626";

/// Renders `new_doc` with pure-SVG diff annotations highlighting added (emerald),
/// modified (amber), and removed (crimson summary strip) groups, nodes, and edges.
///
/// Reuses the full 9-kind layout engine and all 5 theme presets with zero
/// `<foreignObject>` elements so the output displays identically in GitHub PR
/// comments, browsers, `resvg` PNG, and `svg2pdf` PDF.
pub fn render_diff_svg(
  engine: &mut Engine,
  new_doc: &Document,
  diff: &DiagramDiff,
  theme_override: Option<ThemePreset>,
) -> Result<DiffSvgOutput, RenderError> {
  let mut doc = new_doc.clone();
  if let Some(preset) = theme_override {
    doc.theme.preset = preset;
  }
  let theme = ResolvedTheme::resolve(&doc.theme);
  let rendered = engine.render_with_target(&doc, RenderTarget::BrowserOnly)?;

  let added_nodes: HashSet<&str> = diff.nodes.added.iter().map(|e| e.id.as_str()).collect();
  let modified_nodes: HashSet<&str> = diff.nodes.modified.iter().map(|e| e.id.as_str()).collect();
  let added_edges: HashSet<&str> = diff.edges.added.iter().map(|e| e.id.as_str()).collect();
  let modified_edges: HashSet<&str> = diff.edges.modified.iter().map(|e| e.id.as_str()).collect();
  let added_groups: HashSet<&str> = diff.groups.added.iter().map(|e| e.id.as_str()).collect();
  let modified_groups: HashSet<&str> = diff.groups.modified.iter().map(|e| e.id.as_str()).collect();

  // Build bottom removed-items chip list (capped cleanly to avoid unbounded growth).
  let mut removed_chips: Vec<String> = Vec::new();
  for g in &diff.groups.removed {
    removed_chips.push(format!("- [group] {}", g.label));
  }
  for n in &diff.nodes.removed {
    removed_chips.push(format!("- {}", n.label));
  }
  for e in &diff.edges.removed {
    removed_chips.push(format!("- {}", e.label));
  }

  let has_removed_strip = !removed_chips.is_empty();
  let footer_extra_h: u32 = if has_removed_strip { 92 } else { 54 };
  let base_w = rendered.width;
  let base_h = rendered.height;
  let final_h = base_h.saturating_add(footer_extra_h);

  // Update root `<svg ... height="..." viewBox="0 0 W H">` height cleanly.
  let old_dims = format!(r#"width="{base_w}" height="{base_h}" viewBox="0 0 {base_w} {base_h}""#);
  let new_dims = format!(r#"width="{base_w}" height="{final_h}" viewBox="0 0 {base_w} {final_h}""#);
  let mut svg = rendered.svg.replacen(&old_dims, &new_dims, 1);

  let mut overlay = String::with_capacity(4_096);
  overlay.push_str("  <g class=\"specdraw-diff-overlay\">\n");

  // 1. Highlight added/modified groups with dashed outlines.
  for grp in &rendered.scene.groups {
    let color = if added_groups.contains(grp.id.as_str()) {
      Some((COLOR_ADDED, "+ GROUP"))
    } else if modified_groups.contains(grp.id.as_str()) {
      Some((COLOR_MODIFIED, "~ GROUP"))
    } else {
      None
    };
    if let Some((stroke, badge)) = color {
      let r = grp.rect.inflate(2.0);
      let _ = writeln!(
        overlay,
        r#"    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="10" fill="{stroke}" fill-opacity="0.06" stroke="{stroke}" stroke-width="2" stroke-dasharray="6,4" pointer-events="none"/>"#,
        r.x, r.y, r.w, r.h
      );
      write_corner_badge(
        &mut overlay,
        r.right() - 62.0,
        r.y - 9.0,
        58.0,
        stroke,
        badge,
      );
    }
  }

  // 2. Highlight added/modified edge polylines with translucent glow halos.
  for edge in &rendered.scene.edges {
    let color = if added_edges.contains(edge.key.as_str()) {
      Some(COLOR_ADDED)
    } else if modified_edges.contains(edge.key.as_str()) {
      Some(COLOR_MODIFIED)
    } else {
      None
    };
    if let Some(stroke) = color
      && edge.points.len() >= 2
    {
      let pts = edge
        .points
        .iter()
        .map(|p| format!("{:.1},{:.1}", p.x, p.y))
        .collect::<Vec<_>>()
        .join(" ");
      let _ = writeln!(
        overlay,
        r#"    <polyline points="{pts}" fill="none" stroke="{stroke}" stroke-width="7" stroke-opacity="0.34" stroke-linecap="round" stroke-linejoin="round" pointer-events="none"/>"#
      );
    }
  }

  // 3. Highlight added/modified nodes with crisp rings and corner badges.
  for node in &rendered.scene.nodes {
    if node.is_container {
      continue;
    }
    let badge_spec = if added_nodes.contains(node.id.as_str()) {
      Some((COLOR_ADDED, "+ NEW"))
    } else if modified_nodes.contains(node.id.as_str()) {
      Some((COLOR_MODIFIED, "~ MOD"))
    } else {
      None
    };
    if let Some((stroke, badge)) = badge_spec {
      let r = node.rect.inflate(3.0);
      let _ = writeln!(
        overlay,
        r#"    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="10" fill="{stroke}" fill-opacity="0.10" stroke="{stroke}" stroke-width="2.4" pointer-events="none"/>"#,
        r.x, r.y, r.w, r.h
      );
      let bx = (r.right() - 50.0).max(r.x + 2.0);
      let by = (r.y - 9.0).max(4.0);
      write_corner_badge(&mut overlay, bx, by, 48.0, stroke, badge);
    }
  }

  // 4. Seamless bottom Diff Summary & Removed-Items bar.
  let bar_y = f64::from(base_h);
  let pad_x = 24.0_f64;
  let _ = writeln!(
    overlay,
    r#"    <rect x="0" y="{bar_y:.1}" width="{base_w}" height="{footer_extra_h}" fill="{bg}"/>"#,
    bg = theme.bg
  );
  let _ = writeln!(
    overlay,
    r#"    <line x1="{pad_x:.1}" y1="{y:.1}" x2="{x2:.1}" y2="{y:.1}" stroke="{bd}" stroke-width="1"/>"#,
    y = bar_y + 1.0,
    x2 = f64::from(base_w) - pad_x,
    bd = theme.border
  );

  let row1_y = bar_y + 15.0;
  let mut cursor_x = pad_x;
  let _ = writeln!(
    overlay,
    r#"    <text x="{cursor_x:.1}" y="{ty:.1}" font-family="'Inter', 'Noto Sans SC', sans-serif" font-size="12" font-weight="700" fill="{ink}">DIFF SUMMARY</text>"#,
    ty = row1_y + 16.0,
    ink = theme.ink
  );
  cursor_x += 108.0;

  let text_engine = engine.text_engine_mut();
  let added_lbl = format!("+{} added", diff.counts.total_added());
  cursor_x = write_summary_pill(
    &mut overlay,
    text_engine,
    cursor_x,
    row1_y,
    COLOR_ADDED,
    &added_lbl,
  ) + 8.0;
  let mod_lbl = format!("~{} modified", diff.counts.total_modified());
  cursor_x = write_summary_pill(
    &mut overlay,
    text_engine,
    cursor_x,
    row1_y,
    COLOR_MODIFIED,
    &mod_lbl,
  ) + 8.0;
  let rem_lbl = format!("-{} removed", diff.counts.total_removed());
  cursor_x = write_summary_pill(
    &mut overlay,
    text_engine,
    cursor_x,
    row1_y,
    COLOR_REMOVED,
    &rem_lbl,
  ) + 10.0;

  if diff.has_breaking {
    let brk_lbl = format!("BREAKING ({})", diff.counts.breaking_changes);
    let _ = write_summary_pill(
      &mut overlay,
      text_engine,
      cursor_x,
      row1_y,
      "#991B1B",
      &brk_lbl,
    );
  } else if !diff.has_changes {
    let _ = writeln!(
      overlay,
      r#"    <text x="{cursor_x:.1}" y="{ty:.1}" font-family="'Inter', 'Noto Sans SC', sans-serif" font-size="11.5" fill="{muted}">No semantic changes</text>"#,
      ty = row1_y + 16.0,
      muted = theme.muted
    );
  }

  if has_removed_strip {
    let row2_y = bar_y + 52.0;
    let max_x = f64::from(base_w) - pad_x;
    let mut rx = pad_x;
    let _ = writeln!(
      overlay,
      r#"    <text x="{rx:.1}" y="{ty:.1}" font-family="'Inter', 'Noto Sans SC', sans-serif" font-size="11.5" font-weight="600" fill="{COLOR_REMOVED}">Removed:</text>"#,
      ty = row2_y + 15.0
    );
    let removed_label_style = TextStyle {
      font_size: 11.5,
      line_height: 15.0,
      weight: FontWeight::Bold,
      mono: false,
      parse_backticks: false,
    };
    let (_, removed_label_w) = shape_single_line(text_engine, "Removed:", removed_label_style);
    rx += (removed_label_w + 10.0).max(66.0);

    let chip_style = diff_chip_style();
    let total = removed_chips.len();
    for (idx, chip) in removed_chips.iter().enumerate() {
      let remaining = total.saturating_sub(idx);
      let avail_w = max_x - rx;
      if avail_w < CHIP_MIN_W {
        break;
      }

      if remaining == 1 {
        let max_text_w = (avail_w - CHIP_PAD_X).min(CHIP_MAX_TEXT_W);
        if let Some((shown, shaped, text_w)) =
          fit_chip_text(text_engine, chip, chip_style, max_text_w)
        {
          let _ = write_outline_chip(
            &mut overlay,
            rx,
            row2_y,
            COLOR_REMOVED,
            &shown,
            &shaped,
            text_w,
          );
        } else {
          let more_lbl = "+1 more";
          let (more_shaped, more_text_w) = shape_single_line(text_engine, more_lbl, chip_style);
          if rx + chip_box_width(more_text_w) <= max_x {
            let _ = write_outline_chip(
              &mut overlay,
              rx,
              row2_y,
              COLOR_REMOVED,
              more_lbl,
              &more_shaped,
              more_text_w,
            );
          }
        }
        break;
      }

      let next_more_lbl = format!("+{} more", remaining.saturating_sub(1));
      let (_, next_more_text_w) = shape_single_line(text_engine, &next_more_lbl, chip_style);
      let next_more_w = chip_box_width(next_more_text_w);

      // Reserve room for `+(remaining-1) more` after this chip unless it fits natively.
      let budget_with_more = avail_w - CHIP_GAP - next_more_w;
      let fitted = fit_chip_text(text_engine, chip, chip_style, CHIP_MAX_TEXT_W);
      let chosen = match fitted {
        Some((shown, shaped, text_w)) if chip_box_width(text_w) <= budget_with_more => {
          Some((shown, shaped, text_w))
        }
        _ if idx == 0 && budget_with_more - CHIP_PAD_X >= 36.0 => fit_chip_text(
          text_engine,
          chip,
          chip_style,
          (budget_with_more - CHIP_PAD_X).min(CHIP_MAX_TEXT_W),
        ),
        _ => None,
      };

      if let Some((shown, shaped, text_w)) = chosen {
        rx = write_outline_chip(
          &mut overlay,
          rx,
          row2_y,
          COLOR_REMOVED,
          &shown,
          &shaped,
          text_w,
        ) + CHIP_GAP;
      } else {
        let more_lbl = format!("+{remaining} more");
        let (more_shaped, more_text_w) = shape_single_line(text_engine, &more_lbl, chip_style);
        if rx + chip_box_width(more_text_w) <= max_x {
          let _ = write_outline_chip(
            &mut overlay,
            rx,
            row2_y,
            COLOR_REMOVED,
            &more_lbl,
            &more_shaped,
            more_text_w,
          );
        }
        break;
      }
    }
  }

  overlay.push_str("  </g>\n");

  if let Some(end_pos) = svg.rfind("</svg>") {
    svg.insert_str(end_pos, &overlay);
  } else {
    svg.push_str(&overlay);
  }

  Ok(DiffSvgOutput {
    svg,
    width: base_w,
    height: final_h,
  })
}

const CHIP_PAD_X: f64 = 16.0;
const CHIP_MIN_W: f64 = 52.0;
const CHIP_HEIGHT: f64 = 22.0;
const CHIP_MAX_TEXT_W: f64 = 200.0;
const CHIP_GAP: f64 = 6.0;
const PILL_PAD_X: f64 = 18.0;
const PILL_MIN_W: f64 = 66.0;
const PILL_HEIGHT: f64 = 24.0;

const fn diff_pill_style() -> TextStyle {
  TextStyle {
    font_size: 11.0,
    line_height: 15.0,
    weight: FontWeight::Bold,
    mono: false,
    parse_backticks: false,
  }
}

const fn diff_chip_style() -> TextStyle {
  TextStyle {
    font_size: 10.5,
    line_height: 14.0,
    weight: FontWeight::Bold,
    mono: false,
    parse_backticks: false,
  }
}

fn chip_box_width(text_w: f64) -> f64 {
  (text_w + CHIP_PAD_X).max(CHIP_MIN_W)
}

fn sanitize_chip_label(raw: &str) -> String {
  raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_wide_glyph(ch: char) -> bool {
  matches!(
    ch as u32,
    0x1100..=0x115F
      | 0x2E80..=0x303F
      | 0x3040..=0x33FF
      | 0x3400..=0x4DBF
      | 0x4E00..=0x9FFF
      | 0xAC00..=0xD7AF
      | 0xF900..=0xFAFF
      | 0xFE10..=0xFE6F
      | 0xFF01..=0xFF60
      | 0xFFE0..=0xFFE6
      | 0x1F300..=0x1FAFF
      | 0x20000..=0x2FA1F
  )
}

fn wide_floor_width(text: &str, font_size: f32) -> f64 {
  let fs = f64::from(font_size);
  text.chars().fold(0.0, |acc, ch| {
    acc + if is_wide_glyph(ch) { fs } else { fs * 0.42 }
  })
}

fn shape_single_line(
  text_engine: &mut TextEngine,
  text: &str,
  style: TextStyle,
) -> (ShapedText, f64) {
  let shaped = text_engine.shape(text, style, None);
  let measured = f64::from(shaped.max_line_width);
  let floor = wide_floor_width(text, style.font_size);
  (shaped, measured.max(floor))
}

fn fit_chip_text(
  text_engine: &mut TextEngine,
  raw: &str,
  style: TextStyle,
  max_text_w: f64,
) -> Option<(String, ShapedText, f64)> {
  if max_text_w <= 0.0 {
    return None;
  }
  let clean = sanitize_chip_label(raw);
  if clean.is_empty() {
    return None;
  }
  let (shaped, w) = shape_single_line(text_engine, &clean, style);
  if w <= max_text_w {
    return Some((clean, shaped, w));
  }

  let char_ends: Vec<usize> = clean
    .char_indices()
    .map(|(idx, ch)| idx + ch.len_utf8())
    .collect();
  let mut lo = 0_usize;
  let mut hi = char_ends.len();
  let mut best: Option<(String, ShapedText, f64)> = None;

  while lo < hi {
    let mid = lo + (hi - lo).div_ceil(2);
    let prefix = clean[..char_ends[mid - 1]].trim_end();
    if prefix.is_empty() {
      lo = mid;
      continue;
    }
    let candidate = format!("{prefix}...");
    let (cand_shaped, cand_w) = shape_single_line(text_engine, &candidate, style);
    if cand_w <= max_text_w {
      best = Some((candidate, cand_shaped, cand_w));
      lo = mid;
    } else {
      hi = mid - 1;
    }
  }

  best
}

fn write_corner_badge(out: &mut String, x: f64, y: f64, width: f64, fill: &str, label: &str) {
  let _ = writeln!(
    out,
    r#"    <rect x="{x:.1}" y="{y:.1}" width="{width:.1}" height="17" rx="8.5" fill="{fill}" pointer-events="none"/>"#
  );
  let _ = writeln!(
    out,
    r##"    <text x="{tx:.1}" y="{ty:.1}" text-anchor="middle" font-family="'JetBrains Mono', 'Inter', monospace" font-size="9.5" font-weight="700" fill="#FFFFFF" pointer-events="none">{lbl}</text>"##,
    tx = x + width / 2.0,
    ty = y + 11.8,
    lbl = xml_escape(label)
  );
}

fn write_summary_pill(
  out: &mut String,
  text_engine: &mut TextEngine,
  x: f64,
  y: f64,
  fill: &str,
  label: &str,
) -> f64 {
  let style = diff_pill_style();
  let (shaped, text_w) = shape_single_line(text_engine, label, style);
  let w = (text_w + PILL_PAD_X).max(PILL_MIN_W);
  let _ = writeln!(
    out,
    r#"    <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{PILL_HEIGHT:.0}" rx="12" fill="{fill}"/>"#
  );
  write_centered_box_text(
    out,
    x,
    y,
    w,
    PILL_HEIGHT,
    "#FFFFFF",
    label,
    &shaped,
    text_w,
    style,
  );
  x + w
}

#[allow(clippy::too_many_arguments)]
fn write_outline_chip(
  out: &mut String,
  x: f64,
  y: f64,
  stroke: &str,
  label: &str,
  shaped: &ShapedText,
  text_w: f64,
) -> f64 {
  let w = chip_box_width(text_w);
  let _ = writeln!(
    out,
    r#"    <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{CHIP_HEIGHT:.0}" rx="6" fill="{stroke}" fill-opacity="0.10" stroke="{stroke}" stroke-width="1.2"/>"#
  );
  write_centered_box_text(
    out,
    x,
    y,
    w,
    CHIP_HEIGHT,
    stroke,
    label,
    shaped,
    text_w,
    diff_chip_style(),
  );
  x + w
}

#[allow(clippy::too_many_arguments)]
fn write_centered_box_text(
  out: &mut String,
  x: f64,
  y: f64,
  w: f64,
  h: f64,
  fill: &str,
  label: &str,
  shaped: &ShapedText,
  text_w: f64,
  style: TextStyle,
) {
  let shaped_w = f64::from(shaped.max_line_width);
  // Use cosmic-text shaped `<tspan>` runs whenever the loaded fonts covered the glyphs;
  // fall back to centered multi-script `<text>` when a Latin-only bundle hit the wide floor.
  if !shaped.lines.is_empty() && shaped_w + 1.5 >= text_w {
    let text_top = y + (h - f64::from(shaped.total_height)) * 0.5;
    let rendered = shaped.render_svg_text(
      x as f32,
      text_top as f32,
      w as f32,
      TextAlign::Center,
      fill,
      TextRenderMode::BrowserClean,
    );
    out.push_str("    ");
    out.push_str(&rendered);
    if !rendered.ends_with('\n') {
      out.push('\n');
    }
  } else {
    let _ = writeln!(
      out,
      r#"    <text x="{tx:.1}" y="{ty:.1}" text-anchor="middle" font-family="'Inter', 'Noto Sans SC', 'PingFang SC', 'Microsoft YaHei', sans-serif" font-size="{fs:.1}" font-weight="{wt}" fill="{fill}">{lbl}</text>"#,
      tx = x + w / 2.0,
      ty = y + h * 0.66,
      fs = style.font_size,
      wt = style.weight.as_u16(),
      lbl = xml_escape(label)
    );
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::ir::{ErColumn, ErKeyKind, NodeOverride};

  #[test]
  fn identical_documents_and_override_only_tweaks_produce_empty_diff() {
    let yaml = include_str!("../../../fixtures/arch-cloud-ai-icons.specdraw.yaml");
    let old_doc = Document::from_yaml(yaml).expect("parse old");
    let mut new_doc = old_doc.clone();
    new_doc.overrides.nodes.insert(
      "gateway".to_owned(),
      NodeOverride {
        dx: 24.0,
        dy: -16.0,
        ..NodeOverride::default()
      },
    );

    let diff = diff_documents(&old_doc, &new_doc);
    assert!(
      !diff.has_changes,
      "visual overrides must not trigger semantic diff"
    );
    assert!(!diff.has_breaking);
    assert!(
      diff
        .format_text()
        .contains("No semantic architecture changes")
    );
  }

  #[test]
  fn detects_added_removed_modified_entities_and_breaking_er_column_changes() {
    let er_yaml = include_str!("../../../fixtures/er-saas-billing.specdraw.yaml");
    let old_doc = Document::from_yaml(er_yaml).expect("parse er");
    let mut new_doc = old_doc.clone();

    let Diagram::Er(er) = &mut new_doc.diagram else {
      panic!("expected Er diagram");
    };
    // 1. Modify first entity: remove one column (breaking) and add one new column (non-breaking).
    let removed_col = er.entities[0].columns.pop().expect("pop column");
    er.entities[0].columns.push(ErColumn {
      name: "audit_tag".to_owned(),
      data_type: "varchar(32)".to_owned(),
      key: None,
      nullable: true,
      note: None,
    });
    // 2. Remove the last entity and any edges touching it (breaking).
    let removed_entity = er.entities.pop().expect("pop entity");
    er.relations
      .retain(|r| r.from != removed_entity.id && r.to != removed_entity.id);
    // 3. Add a brand-new entity and connect it.
    let anchor_id = er.entities[0].id.clone();
    er.entities.push(crate::ir::ErEntity {
      id: "webhooks".to_owned(),
      name: "webhooks".to_owned(),
      subtitle: None,
      group: None,
      tone: None,
      columns: vec![ErColumn {
        name: "id".to_owned(),
        data_type: "uuid".to_owned(),
        key: Some(ErKeyKind::Pk),
        nullable: false,
        note: None,
      }],
    });
    er.relations.push(crate::ir::ErRelation {
      id: Some("rel_webhooks".to_owned()),
      from: anchor_id,
      to: "webhooks".to_owned(),
      from_card: crate::ir::Cardinality::One,
      to_card: crate::ir::Cardinality::ZeroOrMore,
      label: Some("triggers".to_owned()),
      identifying: false,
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

    let diff = diff_documents(&old_doc, &new_doc);
    assert!(diff.has_changes);
    assert!(diff.has_breaking);
    assert_eq!(diff.counts.nodes_added, 1);
    assert_eq!(diff.counts.nodes_removed, 1);
    assert_eq!(diff.counts.nodes_modified, 1);
    assert_eq!(diff.counts.edges_added, 1);
    assert!(
      diff.nodes.modified[0]
        .changes
        .iter()
        .any(|c| c.field == format!("column.{}", removed_col.name) && c.breaking),
      "dropped ER column must be flagged breaking"
    );

    let text = diff.format_text();
    assert!(text.contains("BREAKING"));
    assert!(text.contains("+ webhooks"));
    assert!(text.contains(&format!("- {}", removed_entity.id)));

    // Visual diff SVG renders cleanly with zero <foreignObject> and all 3 semantic colors.
    let mut engine = Engine::bundled();
    let out = render_diff_svg(
      &mut engine,
      &new_doc,
      &diff,
      Some(ThemePreset::EditorialDark),
    )
    .expect("render diff svg");
    assert!(out.svg.starts_with("<svg "));
    assert!(!out.svg.contains("<foreignObject"));
    assert!(out.svg.contains("specdraw-diff-overlay"));
    assert!(out.svg.contains(COLOR_ADDED));
    assert!(out.svg.contains(COLOR_MODIFIED));
    assert!(out.svg.contains(COLOR_REMOVED));
    assert!(out.svg.contains("+ NEW"));
    assert!(out.svg.contains("~ MOD"));
    assert!(out.svg.contains("Removed:"));
  }

  #[test]
  fn diffs_all_nine_golden_diagram_kinds_cleanly() {
    let fixtures = [
      include_str!("../../../fixtures/arch-engine.specdraw.yaml"),
      include_str!("../../../fixtures/c4-ecommerce-containers.specdraw.yaml"),
      include_str!("../../../fixtures/gantt-release-roadmap.specdraw.yaml"),
      include_str!("../../../fixtures/mindmap-roadmap.specdraw.yaml"),
      include_str!("../../../fixtures/sequence-self-heal.specdraw.yaml"),
      include_str!("../../../fixtures/flowchart-ecommerce.specdraw.yaml"),
      include_str!("../../../fixtures/class-order-domain.specdraw.yaml"),
      include_str!("../../../fixtures/er-saas-billing.specdraw.yaml"),
      include_str!("../../../fixtures/state-order-lifecycle.specdraw.yaml"),
    ];
    let mut engine = Engine::bundled();
    for raw in fixtures {
      let doc = Document::from_yaml(raw).expect("parse fixture");
      let diff = diff_documents(&doc, &doc);
      assert!(!diff.has_changes);
      let rendered = render_diff_svg(&mut engine, &doc, &diff, None).expect("render diff svg");
      assert!(!rendered.svg.contains("<foreignObject"));
      assert!(rendered.svg.contains("DIFF SUMMARY"));
    }
  }

  fn extract_removed_chip_rects(svg: &str) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let needle = r##"height="22" rx="6" fill="#DC2626" fill-opacity="0.10""##;
    for line in svg.lines() {
      if !line.contains(needle) {
        continue;
      }
      let x = extract_svg_attr_f64(line, r#"x=""#).expect("chip rect x");
      let w = extract_svg_attr_f64(line, r#"width=""#).expect("chip rect width");
      out.push((x, w));
    }
    out
  }

  fn extract_svg_attr_f64(line: &str, key: &str) -> Option<f64> {
    let start = line.find(key)? + key.len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    rest[..end].parse::<f64>().ok()
  }

  #[test]
  fn removed_cjk_chips_size_pills_to_shaped_text_and_never_collide() {
    let old_yaml = r#"version: "1.0"
meta:
  slug: "cjk-diff-old"
  title: "结算系统演进"
diagram:
  kind: arch
  layers:
    - id: core
      name: "核心层"
      tone: blue
      nodes:
        - id: orders
          title: "订单核心服务"
          col: 0.4
          span: 3.4
        - id: legacy_billing
          title: "旧版同步计费服务"
          col: 4.3
          span: 3.4
        - id: legacy_recon
          title: "遗留对账批处理节点"
          col: 8.2
          span: 3.4
  edges:
    - from: orders
      to: legacy_billing
      label: "同步扣款"
"#;
    let new_yaml = r#"version: "1.0"
meta:
  slug: "cjk-diff-new"
  title: "结算系统演进"
diagram:
  kind: arch
  layers:
    - id: core
      name: "核心层"
      tone: blue
      nodes:
        - id: orders
          title: "订单核心服务"
          col: 0.4
          span: 11.2
"#;
    let old_doc = Document::from_yaml(old_yaml).expect("parse old");
    let new_doc = Document::from_yaml(new_yaml).expect("parse new");
    let diff = diff_documents(&old_doc, &new_doc);
    assert_eq!(diff.counts.nodes_removed, 2);

    let mut engine = Engine::bundled();
    let out = render_diff_svg(&mut engine, &new_doc, &diff, None).expect("render diff svg");
    assert!(!out.svg.contains("<foreignObject"));

    let rects = extract_removed_chip_rects(&out.svg);
    assert!(
      rects.len() >= 2,
      "expected at least 2 removed CJK chips, got {}",
      rects.len()
    );

    // Measure true cosmic-text width of the first removed CJK node chip.
    let style = crate::text::TextStyle {
      font_size: 10.5,
      line_height: 14.0,
      weight: crate::text::FontWeight::Bold,
      mono: false,
      parse_backticks: false,
    };
    let mut text_engine = crate::text::TextEngine::bundled();
    let first_label = "- 旧版同步计费服务";
    let first_text_w = f64::from(text_engine.shape(first_label, style, None).max_line_width);
    let second_label = "- 遗留对账批处理节点";
    let second_text_w = f64::from(text_engine.shape(second_label, style, None).max_line_width);

    assert!(
      rects[0].1 >= first_text_w + 12.0,
      "first CJK chip width {:.1} is narrower than shaped text {:.1} + 12px padding",
      rects[0].1,
      first_text_w
    );
    assert!(
      rects[1].1 >= second_text_w + 12.0,
      "second CJK chip width {:.1} is narrower than shaped text {:.1} + 12px padding",
      rects[1].1,
      second_text_w
    );

    let max_x = f64::from(out.width) - 24.0;
    for pair in rects.windows(2) {
      let (x0, w0) = pair[0];
      let (x1, _) = pair[1];
      assert!(
        x0 + w0 + 4.0 <= x1,
        "removed chips overlap or crowd: [{x0:.1}..{:.1}] vs next {x1:.1}",
        x0 + w0
      );
    }
    for (x, w) in &rects {
      assert!(
        x + w <= max_x + 0.1,
        "removed chip [{x:.1}..{:.1}] overflows right margin {max_x:.1}",
        x + w
      );
    }

    // Removed chip markup must include Noto Sans SC so resvg/browsers render CJK crisply.
    let removed_idx = out.svg.find("Removed:").expect("Removed: section");
    let removed_section = &out.svg[removed_idx..];
    assert!(
      removed_section.contains("Noto Sans SC"),
      "removed CJK chip markup must reference Noto Sans SC:\n{removed_section}"
    );
  }

  #[test]
  fn removed_multiline_and_overlong_cjk_chips_sanitize_and_respect_right_edge() {
    let old_yaml = r#"version: "1.0"
meta:
  slug: "cjk-overflow-old"
  title: "窄画布溢出测试"
canvas:
  width: 640
diagram:
  kind: arch
  layers:
    - id: l1
      name: "服务层"
      tone: blue
      nodes:
        - id: keep
          title: "保留节点"
          col: 0.4
          span: 1.5
        - id: n1
          title: "旧版同步\n计费服务"
          col: 2.0
          span: 1.5
        - id: n2
          title: "旧版同步计费与风控清结算中心核心处理服务模块网关"
          col: 3.6
          span: 1.5
        - id: n3
          title: "历史渠道路由适配引擎"
          col: 5.2
          span: 1.5
        - id: n4
          title: "旧版离线报表聚合调度器"
          col: 6.8
          span: 1.5
        - id: n5
          title: "遗留短信通知推送通道"
          col: 8.4
          span: 1.5
        - id: n6
          title: "旧版分布式锁协调节点"
          col: 10.0
          span: 1.5
"#;
    let new_yaml = r#"version: "1.0"
meta:
  slug: "cjk-overflow-new"
  title: "窄画布溢出测试"
canvas:
  width: 640
diagram:
  kind: arch
  layers:
    - id: l1
      name: "服务层"
      tone: blue
      nodes:
        - id: keep
          title: "保留节点"
          col: 0.4
          span: 11.2
"#;
    let old_doc = Document::from_yaml(old_yaml).expect("parse old");
    let new_doc = Document::from_yaml(new_yaml).expect("parse new");
    let diff = diff_documents(&old_doc, &new_doc);
    assert_eq!(diff.counts.nodes_removed, 6);

    let mut engine = Engine::bundled();
    let out = render_diff_svg(&mut engine, &new_doc, &diff, None).expect("render diff svg");
    let rects = extract_removed_chip_rects(&out.svg);
    assert!(!rects.is_empty());

    let max_x = f64::from(out.width) - 24.0;
    for pair in rects.windows(2) {
      assert!(
        pair[0].0 + pair[0].1 + 4.0 <= pair[1].0,
        "overflowing CJK chips collided: {:?} vs {:?}",
        pair[0],
        pair[1]
      );
    }
    for (x, w) in &rects {
      assert!(
        x + w <= max_x + 0.1,
        "chip [{x:.1}..{:.1}] exceeded right margin {max_x:.1}",
        x + w
      );
    }

    let removed_idx = out.svg.find("Removed:").expect("Removed: section");
    let removed_section = &out.svg[removed_idx..];
    assert!(
      removed_section.contains("旧版同步") && removed_section.contains("计费服务"),
      "sanitized multiline label should appear in removed strip"
    );
    assert!(
      !removed_section.contains("旧版同步\n计费服务"),
      "raw newline must not survive inside a single-line removed chip"
    );
    assert!(
      removed_section.contains("more"),
      "overflowing removed chips must collapse tail into +N more badge"
    );
  }

  #[test]
  fn removed_cjk_chip_fallback_works_with_latin_only_font_bundle() {
    let old_yaml = r#"version: "1.0"
meta:
  slug: "fallback-old"
  title: "Fallback"
diagram:
  kind: arch
  layers:
    - id: l1
      name: "Core"
      tone: blue
      nodes:
        - id: keep
          title: "Keep"
          col: 0.4
          span: 5.4
        - id: old_cn
          title: "旧版同步计费服务"
          col: 6.2
          span: 5.4
"#;
    let new_yaml = r#"version: "1.0"
meta:
  slug: "fallback-new"
  title: "Fallback"
diagram:
  kind: arch
  layers:
    - id: l1
      name: "Core"
      tone: blue
      nodes:
        - id: keep
          title: "Keep"
          col: 0.4
          span: 11.2
"#;
    let old_doc = Document::from_yaml(old_yaml).expect("parse old");
    let new_doc = Document::from_yaml(new_yaml).expect("parse new");
    let diff = diff_documents(&old_doc, &new_doc);

    let mut latin_only = crate::text::FontBundle::empty();
    for face in crate::text::FontBundle::bundled_assets() {
      if face.family == crate::text::FONT_SANS_LATIN {
        latin_only = latin_only.with_font(face.bytes);
      }
    }
    let mut engine = Engine::from_bundle(latin_only);
    let out = render_diff_svg(&mut engine, &new_doc, &diff, None).expect("render diff svg");
    let rects = extract_removed_chip_rects(&out.svg);
    assert_eq!(rects.len(), 1);
    assert!(
      rects[0].1 >= 100.0,
      "latin-only fallback must still reserve wide CJK glyph width, got {:.1}",
      rects[0].1
    );
    let removed_idx = out.svg.find("Removed:").expect("Removed: section");
    assert!(
      out.svg[removed_idx..].contains("Noto Sans SC"),
      "latin-only fallback chip text must still declare Noto Sans SC fallback stack"
    );
  }
}
