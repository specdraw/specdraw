//! Deterministic cross-diagram structural converters for canonical IR v0.1.
//!
//! Currently implements explicit [`convert_flowchart_to_arch`], upgrading any
//! [`FlowchartDiagram`](crate::ir::FlowchartDiagram) into a clean 12-column
//! horizontal swimlane [`ArchDiagram`] while preserving node IDs, labels,
//! shapes, inline connector styling, and zero-lint geometry.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::ir::{
  ArchDiagram, ArchEdge, ArchLayer, ArchNode, ArchShape, CanvasConfig, Diagram, Document, EdgeKind,
  FlowNode, FlowShape, LegendItem, Overrides, Tone,
};

const MAX_AUTO_LAYERS: usize = 6;
const LAYER_TONES: [Tone; 6] = [
  Tone::Blue,
  Tone::Purple,
  Tone::Teal,
  Tone::Amber,
  Tone::Green,
  Tone::Slate,
];

/// Converts a `flowchart` IR [`Document`] into a layered 12-column architecture
/// (`kind: "arch"`) [`Document`].
///
/// - Top-level `subgraph` groups are mapped to horizontal [`ArchLayer`] swimlanes
///   ordered by inter-group topological flow (nested subgroups roll into their root
///   layer with subtitle hints when empty).
/// - Flat flowcharts without groups are partitioned into up to 5 clean swimlanes by
///   cycle-safe topological rank.
/// - All node IDs, labels, subtitles, edge semantics, inline `line_style` /
///   `start_marker` / `end_marker`, colors, and animations are preserved; stale
///   flowchart pixel overrides are cleared so the 12-column A* router lays out
///   cleanly with zero lint issues.
pub fn convert_flowchart_to_arch(doc: &Document) -> Result<Document, String> {
  let Diagram::Flowchart(flow) = &doc.diagram else {
    return Err(format!(
      "Flowchart-to-architecture conversion requires a `flowchart` diagram (got `{}`).",
      doc.kind().as_str()
    ));
  };
  if flow.nodes.is_empty() {
    return Err("Cannot convert an empty flowchart with no nodes.".to_owned());
  }

  let node_decl: HashMap<&str, usize> = flow
    .nodes
    .iter()
    .enumerate()
    .map(|(i, n)| (n.id.as_str(), i))
    .collect();
  let ranks = compute_dag_ranks(flow);

  // Build parent lookup to resolve nested subgraphs to their root top-level group.
  let group_by_id: HashMap<&str, &crate::ir::FlowGroup> =
    flow.groups.iter().map(|g| (g.id.as_str(), g)).collect();

  let resolve_root_group = |start_gid: &str| -> Option<String> {
    let mut cur = start_gid;
    let mut visited = HashSet::new();
    while visited.insert(cur) {
      let grp = group_by_id.get(cur)?;
      match grp.parent.as_deref() {
        Some(parent) if group_by_id.contains_key(parent) => cur = parent,
        _ => return Some(grp.id.clone()),
      }
    }
    None
  };

  type BucketEntry<'a> = (&'a FlowNode, usize, Option<String>);

  struct LayerBucket<'a> {
    raw_id: String,
    name: String,
    tone: Tone,
    min_rank: usize,
    median_rank: usize,
    decl_order: usize,
    entries: Vec<BucketEntry<'a>>,
  }

  let mut buckets: Vec<LayerBucket<'_>> = Vec::new();
  let top_groups: Vec<&crate::ir::FlowGroup> = flow
    .groups
    .iter()
    .filter(|g| {
      g.parent
        .as_deref()
        .is_none_or(|p| !group_by_id.contains_key(p))
    })
    .collect();

  if !top_groups.is_empty() {
    let mut grouped_members: HashMap<String, Vec<BucketEntry<'_>>> = HashMap::new();
    let mut ungrouped: Vec<&FlowNode> = Vec::new();

    for node in &flow.nodes {
      let r = ranks.get(node.id.as_str()).copied().unwrap_or(0);
      if let Some(gid) = node.group.as_deref()
        && let Some(root_gid) = resolve_root_group(gid)
      {
        let nested_title = if gid != root_gid {
          group_by_id.get(gid).map(|g| g.title.clone())
        } else {
          None
        };
        grouped_members
          .entry(root_gid)
          .or_default()
          .push((node, r, nested_title));
      } else {
        ungrouped.push(node);
      }
    }

    let mut group_min_rank = usize::MAX;
    let mut group_max_rank = 0usize;

    for (gi, grp) in top_groups.iter().enumerate() {
      let Some(mut entries) = grouped_members.remove(&grp.id) else {
        continue;
      };
      if entries.is_empty() {
        continue;
      }
      entries.sort_by_key(|(n, r, _)| (*r, node_decl.get(n.id.as_str()).copied().unwrap_or(0)));
      let mut rs: Vec<usize> = entries.iter().map(|(_, r, _)| *r).collect();
      rs.sort_unstable();
      let min_r = rs[0];
      let max_r = rs[rs.len() - 1];
      let med_r = rs[rs.len() / 2];
      group_min_rank = group_min_rank.min(min_r);
      group_max_rank = group_max_rank.max(max_r);

      let tone = grp
        .tone
        .unwrap_or_else(|| LAYER_TONES[gi % LAYER_TONES.len()]);
      buckets.push(LayerBucket {
        raw_id: grp.id.clone(),
        name: grp.title.clone(),
        tone,
        min_rank: min_r,
        median_rank: med_r,
        decl_order: gi,
        entries,
      });
    }

    if !ungrouped.is_empty() {
      let mut pre = Vec::new();
      let mut mid = Vec::new();
      let mut post = Vec::new();
      for n in ungrouped {
        let r = ranks.get(n.id.as_str()).copied().unwrap_or(0);
        if buckets.is_empty() {
          mid.push((n, r, None));
        } else if r < group_min_rank {
          pre.push((n, r, None));
        } else if r > group_max_rank {
          post.push((n, r, None));
        } else {
          mid.push((n, r, None));
        }
      }

      for (raw_id, name, tone, decl, mut entries) in [
        ("layer_entry", "Ingress & Entry", Tone::Blue, 0usize, pre),
        (
          "layer_core",
          "Core Services",
          Tone::Teal,
          top_groups.len() + 1,
          mid,
        ),
        (
          "layer_output",
          "Completion & Output",
          Tone::Slate,
          top_groups.len() + 2,
          post,
        ),
      ] {
        if entries.is_empty() {
          continue;
        }
        entries.sort_by_key(|(n, r, _)| (*r, node_decl.get(n.id.as_str()).copied().unwrap_or(0)));
        let mut rs: Vec<usize> = entries.iter().map(|(_, r, _)| *r).collect();
        rs.sort_unstable();
        buckets.push(LayerBucket {
          raw_id: raw_id.to_owned(),
          name: name.to_owned(),
          tone,
          min_rank: rs[0],
          median_rank: rs[rs.len() / 2],
          decl_order: decl,
          entries,
        });
      }
    }

    buckets.sort_by_key(|b| (b.min_rank, b.median_rank, b.decl_order));
  } else {
    // Flat flowchart: group nodes by topological rank, folding into at most MAX_AUTO_LAYERS.
    let mut by_rank: BTreeMap<usize, Vec<&FlowNode>> = BTreeMap::new();
    for node in &flow.nodes {
      let r = ranks.get(node.id.as_str()).copied().unwrap_or(0);
      by_rank.entry(r).or_default().push(node);
    }

    let rank_groups: Vec<(usize, Vec<&FlowNode>)> = by_rank.into_iter().collect();
    let total_ranks = rank_groups.len();
    let layer_count = total_ranks.clamp(1, MAX_AUTO_LAYERS);
    let mut folded: Vec<Vec<BucketEntry<'_>>> = vec![Vec::new(); layer_count];

    for (ri, (r, rnodes)) in rank_groups.into_iter().enumerate() {
      let target = (ri * layer_count) / total_ranks;
      for n in rnodes {
        folded[target].push((n, r, None));
      }
    }

    for (li, mut entries) in folded.into_iter().enumerate() {
      if entries.is_empty() {
        continue;
      }
      entries.sort_by_key(|(n, r, _)| (*r, node_decl.get(n.id.as_str()).copied().unwrap_or(0)));
      let (name, tone) = infer_layer_title_and_tone(li, layer_count, &entries);
      let min_r = entries.iter().map(|(_, r, _)| *r).min().unwrap_or(li);
      let med_r = entries[entries.len() / 2].1;
      buckets.push(LayerBucket {
        raw_id: format!("layer_{}", li + 1),
        name,
        tone,
        min_rank: min_r,
        median_rank: med_r,
        decl_order: li,
        entries,
      });
    }
  }

  // Highlight focal nodes (`Start` or `Main`-path endpoints) only when selective.
  let mut main_nodes: HashSet<&str> = HashSet::new();
  for e in &flow.edges {
    if e.kind == EdgeKind::Main {
      main_nodes.insert(e.from.as_str());
      main_nodes.insert(e.to.as_str());
    }
  }
  let candidate_featured: HashSet<&str> = flow
    .nodes
    .iter()
    .filter(|n| n.shape == FlowShape::Start || main_nodes.contains(n.id.as_str()))
    .map(|n| n.id.as_str())
    .collect();
  let allow_featured =
    !candidate_featured.is_empty() && candidate_featured.len() * 5 <= flow.nodes.len().max(1) * 2;

  // Track which pairs of nodes have labeled edges so we give generous horizontal/vertical room.
  let labeled_pairs: HashSet<(&str, &str)> = flow
    .edges
    .iter()
    .filter(|e| e.label.as_deref().is_some_and(|l| !l.trim().is_empty()))
    .map(|e| (e.from.as_str(), e.to.as_str()))
    .collect();

  let mut used_layer_ids: HashSet<String> = HashSet::new();
  let mut layers: Vec<ArchLayer> = Vec::with_capacity(buckets.len());

  for (li, bucket) in buckets.into_iter().enumerate() {
    let bucket_node_ids: HashSet<&str> = bucket
      .entries
      .iter()
      .map(|(n, _, _)| n.id.as_str())
      .collect();
    let has_intra_labeled = labeled_pairs
      .iter()
      .any(|(u, v)| bucket_node_ids.contains(u) && bucket_node_ids.contains(v));
    let max_per_lane = if has_intra_labeled { 3 } else { 4 };

    // Split wide buckets into consecutive single-row swimlanes so vertical transitions
    // always cross a generous inter-lane corridor instead of cramped intra-lane row gaps.
    let chunks: Vec<&[BucketEntry<'_>]> = bucket.entries.chunks(max_per_lane).collect();
    let multi_chunk = chunks.len() > 1;

    for (ci, chunk) in chunks.into_iter().enumerate() {
      let raw_id = if multi_chunk {
        format!("{}_{}", bucket.raw_id, ci + 1)
      } else {
        bucket.raw_id.clone()
      };
      let layer_id = ensure_unique_layer_id(&raw_id, li + ci, &mut used_layer_ids);
      let name = if multi_chunk {
        format!("{} ({})", bucket.name, ci + 1)
      } else {
        bucket.name.clone()
      };

      let chunk_ids: HashSet<&str> = chunk.iter().map(|(n, _, _)| n.id.as_str()).collect();
      let chunk_has_intra_labeled = labeled_pairs
        .iter()
        .any(|(u, v)| chunk_ids.contains(u) && chunk_ids.contains(v));

      let slots = compute_editorial_slots(chunk.len());
      let mut arch_nodes: Vec<ArchNode> = Vec::with_capacity(chunk.len());

      for (idx, (node, _sub_rank, nested_title)) in chunk.iter().enumerate() {
        let (col, span) = slots[idx];
        let subtitle = node.subtitle.clone().or_else(|| nested_title.clone());
        let featured = allow_featured && candidate_featured.contains(node.id.as_str());

        arch_nodes.push(ArchNode {
          id: node.id.clone(),
          title: node.label.clone(),
          subtitle,
          shape: map_flow_shape_to_arch(node.shape),
          icon: node.icon.clone(),
          row: 0,
          col: Some(col),
          span: Some(span),
          featured,
          dashed: false,
          enclose: Vec::new(),
        });
      }

      layers.push(ArchLayer {
        id: layer_id,
        name,
        tone: bucket.tone,
        height_weight: if chunk_has_intra_labeled { 1.25 } else { 1.0 },
        nodes: arch_nodes,
      });
    }
  }

  let mut main_step: u8 = 0;
  let mut seen_kinds: HashSet<EdgeKind> = HashSet::new();
  let mut edges: Vec<ArchEdge> = Vec::with_capacity(flow.edges.len());

  for edge in &flow.edges {
    seen_kinds.insert(edge.kind);
    let step = if edge.kind == EdgeKind::Main && main_step < 20 {
      main_step += 1;
      Some(main_step)
    } else {
      None
    };
    edges.push(ArchEdge {
      id: edge.id.clone(),
      from: edge.from.clone(),
      to: edge.to.clone(),
      label: edge.label.clone(),
      kind: edge.kind,
      step,
      bidirectional: edge.bidirectional,
      via: None,
      from_side: None,
      to_side: None,
      corridor: None,
      tone: edge.tone,
      color: edge.color.clone(),
      animated: edge.animated,
      line_style: edge.line_style,
      start_marker: edge.start_marker,
      end_marker: edge.end_marker,
    });
  }

  let mut legend = flow.legend.clone();
  if legend.is_empty() && (seen_kinds.len() >= 2 || seen_kinds.contains(&EdgeKind::Main)) {
    for (kind, label) in [
      (EdgeKind::Main, "Primary Path"),
      (EdgeKind::Normal, "Standard Flow"),
      (EdgeKind::Dashed, "Async / Secondary"),
      (EdgeKind::Error, "Error / Reject"),
    ] {
      if seen_kinds.contains(&kind) {
        legend.push(LegendItem {
          kind,
          label: label.to_owned(),
        });
      }
    }
  }

  let mut meta = doc.meta.clone();
  if meta.subtitle.as_deref() == Some("Imported from Mermaid flowchart") {
    meta.subtitle = Some("Layered architecture converted from flowchart".to_owned());
  }

  Ok(Document {
    version: doc.version.clone(),
    meta,
    theme: doc.theme.clone(),
    canvas: CanvasConfig {
      width: None,
      height: None,
      padding: doc.canvas.padding,
    },
    diagram: Diagram::Arch(ArchDiagram {
      layers,
      edges,
      legend,
    }),
    overrides: Overrides::default(),
  })
}

pub(crate) fn compute_editorial_slots(count: usize) -> Vec<(f32, f32)> {
  match count {
    0 => Vec::new(),
    1 => vec![(3.8, 4.4)],
    2 => vec![(1.0, 3.6), (7.4, 3.6)],
    3 => vec![(0.3, 2.8), (4.6, 2.8), (8.9, 2.8)],
    4 => vec![(0.2, 2.2), (3.3, 2.2), (6.4, 2.2), (9.5, 2.2)],
    n => {
      let nf = n as f32;
      let gap = 0.5_f32;
      let span = ((11.6 - gap * (nf - 1.0)) / nf).clamp(1.6, 3.2);
      let total_w = span * nf + gap * (nf - 1.0);
      let start = ((12.0 - total_w) * 0.5).max(0.2);
      (0..n)
        .map(|i| (start + (i as f32) * (span + gap), span))
        .collect()
    }
  }
}

fn map_flow_shape_to_arch(shape: FlowShape) -> ArchShape {
  match shape {
    FlowShape::Database => ArchShape::Database,
    FlowShape::Queue => ArchShape::Queue,
    FlowShape::Decision => ArchShape::Kernel,
    FlowShape::Subroutine => ArchShape::Macro,
    FlowShape::Cloud => ArchShape::Cloud,
    FlowShape::Gateway => ArchShape::Gateway,
    FlowShape::Cache => ArchShape::Cache,
    FlowShape::User => ArchShape::User,
    FlowShape::Start | FlowShape::End | FlowShape::Process | FlowShape::Io => ArchShape::Card,
  }
}

fn infer_layer_title_and_tone(
  idx: usize,
  total: usize,
  entries: &[(&FlowNode, usize, Option<String>)],
) -> (String, Tone) {
  let explicit_tone = entries.iter().find_map(|(n, _, _)| n.tone);
  let has_start = entries.iter().any(|(n, _, _)| n.shape == FlowShape::Start);
  let has_end = entries.iter().any(|(n, _, _)| n.shape == FlowShape::End);
  let has_decision = entries
    .iter()
    .any(|(n, _, _)| n.shape == FlowShape::Decision);
  let data_count = entries
    .iter()
    .filter(|(n, _, _)| {
      matches!(
        n.shape,
        FlowShape::Database | FlowShape::Queue | FlowShape::Cache
      )
    })
    .count();

  if idx == 0 && has_start {
    return (
      "Ingress & Entry".to_owned(),
      explicit_tone.unwrap_or(Tone::Blue),
    );
  }
  if idx + 1 == total && has_end {
    return (
      "Completion & Output".to_owned(),
      explicit_tone.unwrap_or(Tone::Slate),
    );
  }
  if data_count > 0 && data_count * 2 >= entries.len() {
    return (
      "Data & Messaging".to_owned(),
      explicit_tone.unwrap_or(Tone::Purple),
    );
  }
  if has_decision {
    return (
      "Routing & Decision".to_owned(),
      explicit_tone.unwrap_or(Tone::Amber),
    );
  }
  (
    format!("Layer {}", idx + 1),
    explicit_tone.unwrap_or_else(|| LAYER_TONES[idx % LAYER_TONES.len()]),
  )
}

fn ensure_unique_layer_id(raw: &str, idx: usize, used: &mut HashSet<String>) -> String {
  let base: String = raw
    .trim()
    .chars()
    .map(|c| {
      if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
        c
      } else {
        '_'
      }
    })
    .collect();
  let clean = if base.is_empty() {
    format!("layer_{}", idx + 1)
  } else {
    base
  };
  if used.insert(clean.clone()) {
    return clean;
  }
  let mut suffix = 2usize;
  loop {
    let cand = format!("{clean}_{suffix}");
    if used.insert(cand.clone()) {
      return cand;
    }
    suffix += 1;
  }
}

/// Computes cycle-safe longest-path topological ranks (`0..`) for all flowchart nodes.
fn compute_dag_ranks(flow: &crate::ir::FlowchartDiagram) -> HashMap<&str, usize> {
  let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
  for n in &flow.nodes {
    adj.entry(n.id.as_str()).or_default();
  }
  for e in &flow.edges {
    if e.from != e.to && adj.contains_key(e.from.as_str()) && adj.contains_key(e.to.as_str()) {
      adj.entry(e.from.as_str()).or_default().push(e.to.as_str());
    }
  }

  // DFS to detect back-edges so cyclic flowcharts rank cleanly without infinite loops.
  let mut visited: HashSet<&str> = HashSet::new();
  let mut on_stack: HashSet<&str> = HashSet::new();
  let mut back_edges: HashSet<(&str, &str)> = HashSet::new();

  fn dfs<'a>(
    u: &'a str,
    adj: &HashMap<&'a str, Vec<&'a str>>,
    visited: &mut HashSet<&'a str>,
    on_stack: &mut HashSet<&'a str>,
    back_edges: &mut HashSet<(&'a str, &'a str)>,
  ) {
    visited.insert(u);
    on_stack.insert(u);
    if let Some(neighbors) = adj.get(u) {
      for &v in neighbors {
        if on_stack.contains(v) {
          back_edges.insert((u, v));
        } else if !visited.contains(v) {
          dfs(v, adj, visited, on_stack, back_edges);
        }
      }
    }
    on_stack.remove(u);
  }

  for n in &flow.nodes {
    if !visited.contains(n.id.as_str()) {
      dfs(
        n.id.as_str(),
        &adj,
        &mut visited,
        &mut on_stack,
        &mut back_edges,
      );
    }
  }

  // Longest-path DP on the acyclic subgraph via Kahn topological order.
  let mut in_deg: HashMap<&str, usize> = flow.nodes.iter().map(|n| (n.id.as_str(), 0)).collect();
  let mut dag_adj: HashMap<&str, Vec<&str>> = HashMap::new();
  for (&u, neighbors) in &adj {
    for &v in neighbors {
      if !back_edges.contains(&(u, v)) {
        dag_adj.entry(u).or_default().push(v);
        *in_deg.entry(v).or_insert(0) += 1;
      }
    }
  }

  let mut queue: Vec<&str> = flow
    .nodes
    .iter()
    .filter(|n| in_deg.get(n.id.as_str()).copied().unwrap_or(0) == 0)
    .map(|n| n.id.as_str())
    .collect();
  let mut ranks: HashMap<&str, usize> = flow.nodes.iter().map(|n| (n.id.as_str(), 0)).collect();

  let mut head = 0usize;
  while head < queue.len() {
    let u = queue[head];
    head += 1;
    let u_rank = ranks.get(u).copied().unwrap_or(0);
    if let Some(neighbors) = dag_adj.get(u) {
      for &v in neighbors {
        let entry = ranks.entry(v).or_insert(0);
        if u_rank + 1 > *entry {
          *entry = u_rank + 1;
        }
        if let Some(deg) = in_deg.get_mut(v) {
          *deg = deg.saturating_sub(1);
          if *deg == 0 {
            queue.push(v);
          }
        }
      }
    }
  }

  ranks
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::import::{MermaidImportOptions, import_mermaid};
  use crate::ir::{DiagramKind, EdgeLineStyle, EdgeMarker};
  #[cfg(feature = "bundled-fonts")]
  use crate::render::Engine;

  #[test]
  fn converts_flat_and_grouped_flowcharts_to_zero_lint_layered_arch() {
    // 1. Flat Mermaid flowchart with inline edge markers & main path.
    let flat_mmd = r#"
flowchart TB
  start([Start Order]) ==> auth[API Auth]
  auth -->|OK| risk{Risk Check}
  risk -->|Low| db[(Orders DB)]
  risk -.->|High| rev[/Manual Review/]
  rev --> db
  db --o done([Complete])
"#;
    let imported_flat = import_mermaid(
      flat_mmd,
      &MermaidImportOptions {
        enhance: true,
        ..MermaidImportOptions::default()
      },
    )
    .expect("import flat");
    let arch_flat = convert_flowchart_to_arch(&imported_flat.document).expect("convert flat");
    assert_eq!(arch_flat.kind(), DiagramKind::Arch);
    assert!(arch_flat.validate().ok);
    let Diagram::Arch(af) = &arch_flat.diagram else {
      panic!("expected arch");
    };
    assert!(af.layers.len() >= 3);
    // Main edge gets step badge and keeps animated=true; `--o` keeps inline dot marker.
    assert_eq!(af.edges[0].step, Some(1));
    assert_eq!(af.edges[0].animated, Some(true));
    assert_eq!(
      af.edges
        .iter()
        .find(|e| e.from == "db" && e.to == "done")
        .unwrap()
        .end_marker,
      Some(EdgeMarker::Dot)
    );
    // Database shape preserved.
    let db_node = af
      .layers
      .iter()
      .flat_map(|l| l.nodes.iter())
      .find(|n| n.id == "db")
      .expect("db node");
    assert_eq!(db_node.shape, ArchShape::Database);

    // 2. Golden subgraph + cycle + styled flowchart fixtures convert cleanly.
    let grouped_yaml = include_str!("../../../fixtures/flowchart-ecommerce.specdraw.yaml");
    let grouped_doc = Document::from_yaml(grouped_yaml).expect("parse fixture");
    let arch_grouped = convert_flowchart_to_arch(&grouped_doc).expect("convert grouped");
    assert!(arch_grouped.validate().ok);

    #[cfg(feature = "bundled-fonts")]
    {
      let mmd_corpus = [
        include_str!("../../../fixtures/mermaid/order-flow.mmd"),
        include_str!("../../../fixtures/mermaid/styled-deploy-flow.mmd"),
      ];
      let mut engine = Engine::bundled();
      for (name, doc) in [("flat", &arch_flat), ("grouped", &arch_grouped)] {
        let rendered = engine.render(doc).expect("render converted arch");
        assert!(
          rendered.report.ok,
          "{name}: converted arch failed lint: {:?}",
          rendered.report.diagnostics
        );
      }
      for (idx, src) in mmd_corpus.iter().enumerate() {
        let imp = import_mermaid(src, &MermaidImportOptions::default()).expect("import corpus");
        let conv = convert_flowchart_to_arch(&imp.document).expect("convert corpus");
        let rendered = engine.render(&conv).expect("render corpus arch");
        assert!(
          rendered.report.ok,
          "corpus[{idx}] converted arch failed lint: {:?}",
          rendered.report.diagnostics
        );
      }
    }

    // 3. Rejects non-flowchart diagrams cleanly.
    let seq_yaml = include_str!("../../../fixtures/sequence-self-heal.specdraw.yaml");
    let seq_doc = Document::from_yaml(seq_yaml).expect("parse seq");
    assert!(convert_flowchart_to_arch(&seq_doc).is_err());

    // 4. Inline line_style/markers on FlowEdge are carried verbatim onto ArchEdge.
    let mut custom_flow = imported_flat.document;
    if let Diagram::Flowchart(ref mut fc) = custom_flow.diagram {
      fc.edges[1].line_style = Some(EdgeLineStyle::Dotted);
      fc.edges[1].start_marker = Some(EdgeMarker::HollowDiamond);
    }
    let custom_arch = convert_flowchart_to_arch(&custom_flow).expect("convert custom");
    let Diagram::Arch(ca) = &custom_arch.diagram else {
      panic!("expected arch");
    };
    assert_eq!(ca.edges[1].line_style, Some(EdgeLineStyle::Dotted));
    assert_eq!(ca.edges[1].start_marker, Some(EdgeMarker::HollowDiamond));

    // 5. Cloud-native semantic shapes (`cloud`, `gateway`, `cache`, `user`) map 1:1 into `arch`.
    let cloud_yaml = r#"version: "0.1"
meta:
  title: "Cloud Native Flow"
diagram:
  kind: "flowchart"
  nodes:
    - id: "u"
      label: "Web Client"
      shape: "user"
    - id: "gw"
      label: "Edge Gateway"
      shape: "gateway"
    - id: "rc"
      label: "Redis Cache"
      shape: "cache"
    - id: "cdn"
      label: "Cloud CDN"
      shape: "cloud"
  edges:
    - from: "u"
      to: "gw"
    - from: "gw"
      to: "rc"
    - from: "gw"
      to: "cdn"
"#;
    let cloud_doc = Document::from_yaml(cloud_yaml).expect("parse cloud flow");
    let cloud_arch = convert_flowchart_to_arch(&cloud_doc).expect("convert cloud flow");
    let Diagram::Arch(ca_cloud) = &cloud_arch.diagram else {
      panic!("expected arch");
    };
    let find_shape = |id: &str| {
      ca_cloud
        .layers
        .iter()
        .flat_map(|l| l.nodes.iter())
        .find(|n| n.id == id)
        .map(|n| n.shape)
    };
    assert_eq!(find_shape("u"), Some(ArchShape::User));
    assert_eq!(find_shape("gw"), Some(ArchShape::Gateway));
    assert_eq!(find_shape("rc"), Some(ArchShape::Cache));
    assert_eq!(find_shape("cdn"), Some(ArchShape::Cloud));
  }
}
