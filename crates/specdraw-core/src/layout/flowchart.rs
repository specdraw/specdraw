//! Diagram 4: Flowchart (`kind: "flowchart"`).
//!
//! Hybrid architecture locked by Spike 02 (`docs/spikes/02-flowchart-layout-eval.md`):
//! - `dagre 0.1` compound-graph Sugiyama layout handles nested subgraphs, cyclic
//!   retry edges, and crossing-minimal node positioning (`TB`/`LR`/`BT`/`RL`).
//! - `dagre`'s raw diagonal edge polylines are discarded and replaced by
//!   `specdraw-core::routing` (8px-grid A* orthogonal obstacle-avoiding router,
//!   port spreading, rounded corners, semicircular line-jump bridges, and
//!   collision-free pill labels).

use std::collections::{HashMap, HashSet};

use dagre::graph::{Graph, GraphOptions};
use dagre::{EdgeLabel, LayoutOptions, NodeLabel, RankDir, layout as dagre_layout};

use crate::geometry::{Rect, snap_to_grid};
use crate::ir::{
  Corridor, DiagramKind, Document, FlowDirection, FlowGroup, FlowNode, FlowShape, FlowchartDiagram,
  ResolvedOverrides, Tone, deterministic_edge_key,
};
use crate::layout::layered::{GroupSepBox, separate_groups_and_foreign_nodes};
use crate::lint::{LintEdge, LintGroup, LintLabel, LintNode, LintScene, TextBoxCheck};
use crate::render::RenderTarget;
use crate::render::icons;
use crate::render::svg::{
  EdgeFlowState, EdgeVisual, SvgCanvas, measure_header_height, render_cache_node_shape,
  render_cloud_node_shape, render_gateway_node_shape, render_user_node_shape,
};
use crate::routing::{Obstacle, RouteInput, RouteRequest, RoutedEdge, route_edges};
use crate::text::{
  FontWeight, ShapedText, TextAlign, TextEngine, TextRenderMode, TextStyle, xml_escape,
};
use crate::theme::ResolvedTheme;

const NODE_PAD_X: f64 = 16.0;
const NODE_PAD_Y: f64 = 10.0;
const DECISION_TIP_W: f64 = 20.0;
const IO_SKEW_W: f64 = 14.0;
const SUBGRAPH_HEADER_H: f64 = 28.0;
/// Vertical gap below the 22px header pill (`r.y + 6..r.y + 28`) to top-row member nodes.
/// `32px` keeps the `PORT_STUB_PX` (`16px`) entry channel symmetrically centered (`16px`
/// below the header pill and `16px` above the node) strictly outside the header's `+10px`
/// A* soft-clearance halo so edges never dip below the stub and backtrack upward.
const SUBGRAPH_HEADER_GAP: f64 = 32.0;

struct PlacedFlowNode<'a> {
  node: &'a FlowNode,
  tone: Tone,
  rect: Rect,
  label_shaped: ShapedText,
  sub_shaped: Option<ShapedText>,
}

struct PlacedFlowGroup<'a> {
  group: &'a FlowGroup,
  tone: Tone,
  depth: usize,
  rect: Rect,
  title_shaped: ShapedText,
  member_ids: Vec<String>,
}

/// Layouts, routes, and renders a `flowchart` diagram in both `BrowserClean` and
/// `UsvgExact` SVG modes, returning `(svg_browser, svg_usvg, lint_scene)`.
pub fn render_flowchart(
  doc: &Document,
  flow: &FlowchartDiagram,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
  custom_icons: &icons::CustomIconRegistry,
  target: RenderTarget,
) -> (String, String, LintScene) {
  let padding = f64::from(doc.canvas.padding);

  let title_style = TextStyle::sans(
    theme.typography.node_title_size - 0.5,
    theme.typography.node_title_line_height - 1.0,
    FontWeight::Bold,
  );
  let sub_style = TextStyle::sans(
    theme.typography.node_subtitle_size,
    theme.typography.node_subtitle_line_height,
    FontWeight::Regular,
  );
  let group_style = TextStyle::sans(
    theme.typography.group_title_size,
    theme.typography.group_title_line_height,
    FontWeight::Bold,
  );
  let edge_label_style = TextStyle::sans(
    theme.typography.edge_label_size,
    theme.typography.edge_label_line_height,
    FontWeight::Regular,
  );

  // Build validated acyclic parent/group lookup tables before invoking `dagre` (panic guard).
  let group_map: HashMap<&str, &FlowGroup> =
    flow.groups.iter().map(|g| (g.id.as_str(), g)).collect();
  let group_depths = compute_group_depths(&flow.groups, &group_map);
  let node_ids: HashSet<&str> = flow.nodes.iter().map(|n| n.id.as_str()).collect();

  // 1. Measure every node with `cosmic-text`.
  let mut measured_nodes: Vec<(&FlowNode, f64, f64, ShapedText, Option<ShapedText>)> =
    Vec::with_capacity(flow.nodes.len());
  for node in &flow.nodes {
    let has_icon = node
      .icon
      .as_deref()
      .and_then(|id| icons::resolve_icon(id, custom_icons))
      .is_some();
    let (base_left, base_right) = flow_node_text_insets(node.shape, has_icon);
    let base_extra_w = base_left + base_right;
    let extra_h = match node.shape {
      FlowShape::Database => 14.0,
      FlowShape::Decision => 8.0,
      FlowShape::Cache => 6.0,
      FlowShape::Gateway => 4.0,
      FlowShape::Cloud | FlowShape::User => 2.0,
      _ => 0.0,
    };
    let explicit_w = overrides.nodes.get(&node.id).and_then(|o| o.width);
    let est_pill_pad = match node.shape {
      FlowShape::Start => 8.0,
      FlowShape::End => 20.0,
      _ => 0.0,
    };
    let max_text_w = explicit_w
      .map(|w| (w - NODE_PAD_X * 2.0 - base_extra_w - est_pill_pad).max(60.0))
      .unwrap_or(200.0) as f32;

    let label_shaped = text_engine.shape_balanced(&node.label, title_style, Some(max_text_w));
    let sub_shaped = node
      .subtitle
      .as_deref()
      .filter(|s| !s.trim().is_empty())
      .map(|s| text_engine.shape_balanced(s, sub_style, Some(max_text_w)));

    let text_w = f64::from(label_shaped.max_line_width).max(
      sub_shaped
        .as_ref()
        .map_or(0.0, |s| f64::from(s.max_line_width)),
    );
    let text_h = f64::from(label_shaped.total_height)
      + sub_shaped
        .as_ref()
        .map_or(0.0, |s| 3.0 + f64::from(s.total_height));

    let h = ceil_to_grid((text_h + NODE_PAD_Y * 2.0 + extra_h).max(48.0));
    let (extra_left, extra_right) = flow_node_effective_insets(node.shape, has_icon, h, text_h);
    let extra_w = extra_left + extra_right;
    let w = match explicit_w {
      Some(ew) => snap_to_grid(ew.max(64.0)),
      None => ceil_to_grid((text_w + NODE_PAD_X * 2.0 + extra_w).max(128.0)),
    };

    measured_nodes.push((node, w, h, label_shaped, sub_shaped));
  }

  // 2. Construct compound `dagre::Graph` safely (strictly guarded against cycles / unknown refs).
  let mut g: Graph<NodeLabel, EdgeLabel> = Graph::with_options(GraphOptions {
    directed: true,
    multigraph: true,
    compound: true,
  });

  // Determine which groups actually have at least one descendant node (dagre ignores empty groups cleanly).
  let mut group_members: HashMap<&str, Vec<String>> = HashMap::new();
  for node in &flow.nodes {
    let mut cur_group = node.group.as_deref();
    let mut guard = 0usize;
    while let Some(gid) = cur_group {
      if !group_map.contains_key(gid) || guard > flow.groups.len() {
        break;
      }
      group_members.entry(gid).or_default().push(node.id.clone());
      cur_group = group_map.get(gid).and_then(|gr| gr.parent.as_deref());
      guard += 1;
    }
  }

  let mut active_groups: Vec<&FlowGroup> = flow
    .groups
    .iter()
    .filter(|gr| {
      group_members
        .get(gr.id.as_str())
        .is_some_and(|m| !m.is_empty())
    })
    .collect();
  active_groups.sort_by_key(|gr| group_depths.get(gr.id.as_str()).copied().unwrap_or(0));
  let active_group_set: HashSet<&str> = active_groups.iter().map(|gr| gr.id.as_str()).collect();

  for gr in &active_groups {
    let lbl = NodeLabel {
      padding: 32.0,
      label: Some(gr.title.clone()),
      ..NodeLabel::default()
    };
    g.set_node(&gr.id, Some(lbl));
  }
  for gr in &active_groups {
    if let Some(parent_id) = gr.parent.as_deref()
      && active_group_set.contains(parent_id)
      && parent_id != gr.id
      && group_depths.get(gr.id.as_str()) > group_depths.get(parent_id)
    {
      g.set_parent(&gr.id, Some(parent_id));
    }
  }

  for (node, w, h, _, _) in &measured_nodes {
    let lbl = NodeLabel {
      width: *w,
      height: *h,
      label: Some(node.label.clone()),
      ..NodeLabel::default()
    };
    g.set_node(&node.id, Some(lbl));
    if let Some(gid) = node.group.as_deref()
      && active_group_set.contains(gid)
    {
      g.set_parent(&node.id, Some(gid));
    }
  }

  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  let mut edge_keys: Vec<String> = Vec::with_capacity(flow.edges.len());
  let mut edge_label_sizes: Vec<Option<(f64, f64)>> = Vec::with_capacity(flow.edges.len());

  for edge in &flow.edges {
    let idx = if edge.id.is_some() {
      0
    } else {
      let entry = pair_counts
        .entry((edge.from.clone(), edge.to.clone()))
        .or_insert(0);
      let cur = *entry;
      *entry += 1;
      cur
    };
    let key = deterministic_edge_key(edge.id.as_deref(), &edge.from, &edge.to, idx);
    let label_size = edge
      .label
      .as_deref()
      .filter(|s| !s.trim().is_empty())
      .map(|lbl| {
        let (tw, th) = text_engine.measure_natural(lbl, edge_label_style);
        (
          (f64::from(tw) + 16.0).max(36.0),
          (f64::from(th) + 7.0).max(20.0),
        )
      });

    if node_ids.contains(edge.from.as_str()) && node_ids.contains(edge.to.as_str()) {
      let mut el = EdgeLabel::default();
      if let Some((lw, lh)) = label_size {
        el.width = lw;
        el.height = lh;
      }
      g.set_edge(&edge.from, &edge.to, Some(el), Some(&key));
    }

    edge_keys.push(key);
    edge_label_sizes.push(label_size);
  }

  let rankdir = match flow.direction {
    FlowDirection::Tb => RankDir::TB,
    FlowDirection::Lr => RankDir::LR,
    FlowDirection::Bt => RankDir::BT,
    FlowDirection::Rl => RankDir::RL,
  };
  let opts = LayoutOptions {
    rankdir,
    nodesep: 56.0,
    ranksep: 72.0,
    edgesep: 28.0,
    marginx: 24.0,
    marginy: 24.0,
    ..LayoutOptions::default()
  };
  dagre_layout(&mut g, Some(opts));

  // 3. Extract pure semantic node & subgraph bounds first (zero `dx`/`dy` overrides)
  //    so manual node dragging never re-centers or perturbs untouched nodes.
  let mut raw_nodes: Vec<PlacedFlowNode<'_>> = Vec::with_capacity(measured_nodes.len());
  for (node, w, h, label_shaped, sub_shaped) in measured_nodes {
    let (cx, cy) = g
      .node(&node.id)
      .map(|nl| (nl.x.unwrap_or(0.0), nl.y.unwrap_or(0.0)))
      .unwrap_or((0.0, 0.0));
    let ov = overrides.nodes.get(&node.id);
    let rect = Rect::new(snap_to_grid(cx - w * 0.5), snap_to_grid(cy - h * 0.5), w, h);
    let tone = ov
      .and_then(|o| o.tone)
      .unwrap_or_else(|| resolve_flow_node_tone(node, &group_map));
    raw_nodes.push(PlacedFlowNode {
      node,
      tone,
      rect,
      label_shaped,
      sub_shaped,
    });
  }

  // Recompute subgraph frames tightly around their semantic members + header band,
  // while preserving dagre's non-overlapping nested separation.
  let mut raw_groups: Vec<PlacedFlowGroup<'_>> = Vec::with_capacity(active_groups.len());
  for gr in &active_groups {
    let depth = group_depths.get(gr.id.as_str()).copied().unwrap_or(0);
    let title_shaped = text_engine.shape(&gr.title, group_style, None);
    let members = group_members
      .get(gr.id.as_str())
      .cloned()
      .unwrap_or_default();

    let dagre_rect = g
      .node(&gr.id)
      .map(|nl| {
        let cx = nl.x.unwrap_or(0.0);
        let cy = nl.y.unwrap_or(0.0);
        Rect::new(
          cx - nl.width * 0.5,
          cy - nl.height * 0.5,
          nl.width,
          nl.height,
        )
      })
      .unwrap_or_default();

    let member_rects: Vec<Rect> = raw_nodes
      .iter()
      .filter(|n| members.contains(&n.node.id))
      .map(|n| n.rect)
      .collect();
    let base_rect = if let Some(union) = Rect::union_all(&member_rects) {
      let pad_x = 20.0;
      let pad_top = SUBGRAPH_HEADER_H + SUBGRAPH_HEADER_GAP;
      let pad_bot = 18.0;
      let base_min_x = union.x - pad_x;
      let base_max_x = union.right() + pad_x;
      let title_min_w = f64::from(title_shaped.max_line_width) + 44.0;
      let extra_w = (title_min_w - (base_max_x - base_min_x)).max(0.0);
      let min_x = base_min_x - extra_w * 0.5;
      let max_x = base_max_x + extra_w * 0.5;
      let min_y = union.y - pad_top;
      let max_y = union.bottom() + pad_bot;
      // Blend with dagre's reserved box without overflowing past dagre's outer separation.
      Rect::new(
        dagre_rect.x.min(min_x),
        dagre_rect.y.min(min_y),
        dagre_rect.right().max(max_x) - dagre_rect.x.min(min_x),
        dagre_rect.bottom().max(max_y) - dagre_rect.y.min(min_y),
      )
    } else {
      dagre_rect
    };

    raw_groups.push(PlacedFlowGroup {
      group: gr,
      tone: gr.tone.unwrap_or(Tone::Slate),
      depth,
      rect: base_rect,
      title_shaped,
      member_ids: members,
    });
  }

  // Ensure parent subgraphs strictly enclose child subgraphs with clear nested padding,
  // then separate any sibling subgraphs or foreign nodes overlapping due to long group titles.
  enclose_nested_flow_groups(&mut raw_groups);
  if !raw_groups.is_empty() {
    let mut node_rect_map: HashMap<String, Rect> = raw_nodes
      .iter()
      .map(|n| (n.node.id.clone(), n.rect))
      .collect();
    let mut sep_boxes: Vec<GroupSepBox> = raw_groups
      .iter()
      .map(|g| GroupSepBox {
        id: g.group.id.clone(),
        parent: g.group.parent.clone(),
        depth: g.depth,
        rect: g.rect,
        member_ids: g.member_ids.clone(),
      })
      .collect();
    separate_groups_and_foreign_nodes(
      &mut sep_boxes,
      &mut node_rect_map,
      flow.direction,
      16.0,
      SUBGRAPH_HEADER_H + 10.0,
      16.0,
    );
    for n in &mut raw_nodes {
      if let Some(&r) = node_rect_map.get(&n.node.id) {
        n.rect = r;
      }
    }
    for (gr, sb) in raw_groups.iter_mut().zip(sep_boxes) {
      gr.rect = sb.rect;
    }
  }

  // 4a. Normalize pure semantic coordinates onto the base canvas.
  let mut all_rects: Vec<Rect> = raw_nodes.iter().map(|n| n.rect).collect();
  all_rects.extend(raw_groups.iter().map(|g| g.rect));
  let bounds = Rect::union_all(&all_rects).unwrap_or(Rect::new(0.0, 0.0, 600.0, 400.0));

  let auto_corridors = infer_auto_skip_corridors(flow, &edge_keys, overrides, &raw_nodes, bounds);
  let has_side_corridor = flow
    .edges
    .iter()
    .zip(&auto_corridors)
    .any(|(e, ac)| matches!(e.corridor.or(*ac), Some(Corridor::Left | Corridor::Right)))
    || flow.edges.iter().any(|e| e.corridor.is_some());
  let has_top_corridor = auto_corridors
    .iter()
    .any(|ac| matches!(ac, Some(Corridor::Top)));
  let corridor_margin = if has_side_corridor { 44.0 } else { 20.0 };
  let top_corridor_pad = if has_top_corridor { 28.0 } else { 8.0 };
  let legend_reserve = if flow.legend.is_empty() { 0.0 } else { 44.0 };
  let legend_min_w = if flow.legend.is_empty() {
    0.0
  } else {
    let mut total_w = 16.0;
    for item in &flow.legend {
      let (tw, _) = text_engine.measure_natural(&item.label, edge_label_style);
      total_w += 24.0 + 6.0 + f64::from(tw) + 18.0;
    }
    total_w + padding * 2.0
  };

  let min_canvas_w = (bounds.w + padding * 2.0 + corridor_margin * 2.0)
    .max(legend_min_w)
    .max(680.0);
  let base_canvas_w_u32 = doc
    .canvas
    .width
    .map(|w| w.max(snap_to_grid(min_canvas_w) as u32))
    .unwrap_or_else(|| snap_to_grid(min_canvas_w) as u32);
  let base_canvas_w = f64::from(base_canvas_w_u32);

  let header_bottom =
    measure_header_height(&doc.meta, base_canvas_w_u32, padding, theme, text_engine);
  let min_canvas_h = header_bottom + top_corridor_pad + bounds.h + legend_reserve + padding + 24.0;
  let base_canvas_h_u32 = doc
    .canvas
    .height
    .map(|h| h.max(snap_to_grid(min_canvas_h) as u32))
    .unwrap_or_else(|| snap_to_grid(min_canvas_h) as u32);
  let base_canvas_h = f64::from(base_canvas_h_u32);

  let shift_x = snap_to_grid((base_canvas_w - bounds.w) * 0.5 - bounds.x);
  let shift_y = snap_to_grid(header_bottom + top_corridor_pad - bounds.y);

  for n in &mut raw_nodes {
    n.rect.x += shift_x;
    n.rect.y += shift_y;
  }
  for gr in &mut raw_groups {
    gr.rect.x += shift_x;
    gr.rect.y += shift_y;
  }

  // 4b. Apply `overrides.nodes` absolute `(x, y)` pins and `dx`/`dy` offsets directly
  //     (arbitrary pixel placement, zero re-centering) and tightly refit any subgraph
  //     whose members moved or were pinned.
  let mut moved_nodes: HashSet<&str> = HashSet::new();
  let mut any_pinned = false;
  for n in &mut raw_nodes {
    if let Some(ov) = overrides.nodes.get(&n.node.id) {
      let mut changed = false;
      if let Some(px) = ov.x {
        n.rect.x = px + ov.dx;
        any_pinned = true;
        changed = true;
      } else if ov.dx.abs() > f64::EPSILON {
        n.rect.x += ov.dx;
        changed = true;
      }
      if let Some(py) = ov.y {
        n.rect.y = py + ov.dy;
        any_pinned = true;
        changed = true;
      } else if ov.dy.abs() > f64::EPSILON {
        n.rect.y += ov.dy;
        changed = true;
      }
      if changed {
        moved_nodes.insert(n.node.id.as_str());
      }
    }
  }
  if !moved_nodes.is_empty() && !raw_groups.is_empty() {
    for gr in &mut raw_groups {
      if gr
        .member_ids
        .iter()
        .any(|mid| moved_nodes.contains(mid.as_str()))
      {
        let member_rects: Vec<Rect> = raw_nodes
          .iter()
          .filter(|n| gr.member_ids.contains(&n.node.id))
          .map(|n| n.rect)
          .collect();
        if let Some(union) = Rect::union_all(&member_rects) {
          let pad_x = 20.0;
          let pad_top = SUBGRAPH_HEADER_H + SUBGRAPH_HEADER_GAP;
          let pad_bot = 18.0;
          let min_x = union.x - pad_x;
          let min_y = union.y - pad_top;
          let max_x =
            (union.right() + pad_x).max(min_x + f64::from(gr.title_shaped.max_line_width) + 36.0);
          let max_y = union.bottom() + pad_bot;
          gr.rect = Rect::new(min_x, min_y, max_x - min_x, max_y - min_y);
        }
      }
    }
    enclose_nested_flow_groups(&mut raw_groups);
  }

  // 4c. Uniform 4-direction canvas expansion when dragged/pinned nodes, groups, or
  //     waypoints extend past bounds. When nodes are pinned, derive canvas dimensions
  //     from `post_bounds` rather than discarded unpinned Dagre ranks so topology edits
  //     never bloat canvas width/height or shift header wrapping.
  let mut post_rects: Vec<Rect> = raw_nodes.iter().map(|n| n.rect).collect();
  post_rects.extend(raw_groups.iter().map(|g| g.rect));
  for ov in overrides.edges.values() {
    for wp in &ov.waypoints {
      if wp.x.is_finite() && wp.y.is_finite() {
        post_rects.push(Rect::new(wp.x - 12.0, wp.y - 12.0, 24.0, 24.0));
      }
    }
  }
  let post_bounds = Rect::union_all(&post_rects).unwrap_or(Rect::new(
    padding + corridor_margin,
    header_bottom + 8.0,
    400.0,
    300.0,
  ));

  let safe_left = padding + corridor_margin;
  let expand_left = if post_bounds.x < safe_left {
    snap_to_grid((safe_left - post_bounds.x).ceil())
  } else {
    0.0
  };
  let (mut canvas_w_u32, effective_header_bottom) = if any_pinned {
    let min_pinned_w = (post_bounds.right() + expand_left + padding + corridor_margin).max(680.0);
    let w = doc
      .canvas
      .width
      .map(|cw| cw.max(snap_to_grid(min_pinned_w) as u32))
      .unwrap_or_else(|| snap_to_grid(min_pinned_w) as u32);
    let h_bottom = measure_header_height(&doc.meta, w, padding, theme, text_engine);
    (w, h_bottom)
  } else {
    let needed_w = (post_bounds.right() + expand_left + padding + corridor_margin)
      .max(base_canvas_w + expand_left);
    (base_canvas_w_u32.max(needed_w.ceil() as u32), header_bottom)
  };
  let safe_top = effective_header_bottom + 8.0;
  let expand_top = if post_bounds.y < safe_top {
    snap_to_grid((safe_top - post_bounds.y).ceil())
  } else {
    0.0
  };

  if expand_left > 0.0 || expand_top > 0.0 {
    for n in &mut raw_nodes {
      n.rect.x += expand_left;
      n.rect.y += expand_top;
    }
    for gr in &mut raw_groups {
      gr.rect.x += expand_left;
      gr.rect.y += expand_top;
    }
  }

  let mut canvas_h_u32 = if any_pinned {
    let min_pinned_h = (post_bounds.bottom() + expand_top + legend_reserve + padding + 24.0)
      .max(effective_header_bottom + 120.0);
    doc
      .canvas
      .height
      .map(|ch| ch.max(snap_to_grid(min_pinned_h) as u32))
      .unwrap_or_else(|| snap_to_grid(min_pinned_h) as u32)
  } else {
    let needed_h = (post_bounds.bottom() + expand_top + legend_reserve + padding + 24.0)
      .max(base_canvas_h + expand_top);
    base_canvas_h_u32.max(needed_h.ceil() as u32)
  };
  let canvas_w = f64::from(canvas_w_u32);
  let canvas_h = f64::from(canvas_h_u32);

  // 5. Route all flowchart edges using our 8px A* orthogonal obstacle-avoiding router!
  let node_rect_map: HashMap<&str, Rect> = raw_nodes
    .iter()
    .map(|n| (n.node.id.as_str(), n.rect))
    .collect();
  let mut obstacles: Vec<Obstacle> = raw_nodes
    .iter()
    .map(|n| Obstacle {
      id: n.node.id.clone(),
      rect: n.rect,
      is_container: false,
    })
    .collect();
  // Register subgraph header pills as solid obstacles + label-avoid rects so pills never collide with titles.
  let mut label_avoid_rects = Vec::with_capacity(raw_groups.len());
  for gr in &raw_groups {
    let hdr_w = (f64::from(gr.title_shaped.max_line_width) + 26.0).min(gr.rect.w - 16.0);
    let hdr_rect = Rect::new(gr.rect.x + 10.0, gr.rect.y + 6.0, hdr_w, 22.0);
    obstacles.push(Obstacle {
      id: format!("__group_hdr:{}", gr.group.id),
      rect: hdr_rect,
      is_container: false,
    });
    label_avoid_rects.push(hdr_rect);
  }

  let mut route_requests = Vec::with_capacity(flow.edges.len());
  let mut edge_visuals = Vec::with_capacity(flow.edges.len());
  for (i, edge) in flow.edges.iter().enumerate() {
    let (Some(&from_rect), Some(&to_rect)) = (
      node_rect_map.get(edge.from.as_str()),
      node_rect_map.get(edge.to.as_str()),
    ) else {
      continue;
    };
    let key = edge_keys[i].clone();
    let edge_ov = overrides.edges.get(&key);

    route_requests.push(RouteRequest {
      key,
      from_id: edge.from.clone(),
      to_id: edge.to.clone(),
      from_rect,
      to_rect,
      kind: edge.kind,
      from_side: edge_ov.and_then(|o| o.from_side).or(edge.from_side),
      to_side: edge_ov.and_then(|o| o.to_side).or(edge.to_side),
      corridor: edge_ov
        .and_then(|o| o.corridor)
        .or(edge.corridor)
        .or(auto_corridors[i]),
      via_rect: None,
      waypoints: edge_ov
        .map(|o| {
          o.waypoints
            .iter()
            .filter(|wp| wp.x.is_finite() && wp.y.is_finite())
            .map(|wp| crate::geometry::Point::new(wp.x + expand_left, wp.y + expand_top))
            .collect()
        })
        .unwrap_or_default(),
      label_size: edge_label_sizes[i],
      label_dx: edge_ov.map_or(0.0, |o| o.label_dx),
      label_dy: edge_ov.map_or(0.0, |o| o.label_dy),
      step: None,
    });
    let tone = edge_ov.and_then(|o| o.tone).or(edge.tone);
    let color = edge_ov
      .and_then(|o| o.color.as_deref())
      .or(edge.color.as_deref());
    let flow = EdgeFlowState::resolve(
      edge_ov.and_then(|o| o.animated),
      edge.animated,
      DiagramKind::Flowchart.default_flow_animated(),
    );
    edge_visuals.push(EdgeVisual {
      kind: edge.kind,
      label: edge.label.as_deref().filter(|s| !s.trim().is_empty()),
      step: None,
      bidirectional: edge.bidirectional,
      tone,
      color,
      flow,
      line_style_override: edge_ov.and_then(|o| o.line_style).or(edge.line_style),
      start_marker_override: edge_ov.and_then(|o| o.start_marker).or(edge.start_marker),
      end_marker_override: edge_ov.and_then(|o| o.end_marker).or(edge.end_marker),
    });
  }

  let routing = route_edges(&RouteInput {
    canvas_width: canvas_w,
    canvas_height: canvas_h,
    obstacles,
    label_avoid_rects,
    edges: route_requests,
  });

  // Expand right/bottom if any routed edge or pill label extends past the canvas edge.
  let mut routed_max_x = f64::from(canvas_w_u32) - padding;
  let mut routed_max_y = f64::from(canvas_h_u32) - padding - legend_reserve;
  for edge in &routing.edges {
    for pt in &edge.points {
      routed_max_x = routed_max_x.max(pt.x);
      routed_max_y = routed_max_y.max(pt.y);
    }
    if let Some(lr) = edge.label_rect {
      routed_max_x = routed_max_x.max(lr.right());
      routed_max_y = routed_max_y.max(lr.bottom());
    }
  }
  canvas_w_u32 = canvas_w_u32.max((routed_max_x + padding).ceil() as u32);
  canvas_h_u32 = canvas_h_u32.max((routed_max_y + legend_reserve + padding).ceil() as u32);

  // 6. Build LintScene (including full Gate 5 subgraph boundary & foreign intrusion verification!).
  let lint_scene = build_lint_scene(
    canvas_w_u32,
    canvas_h_u32,
    expand_left,
    expand_top,
    &raw_nodes,
    &raw_groups,
    &routing.edges,
    custom_icons,
  );

  // 7. Emit requested SVG mode(s) (`BrowserClean` and/or `UsvgExact`).
  let svg_browser = if target.wants_browser() {
    emit_flowchart_svg(
      doc,
      flow,
      canvas_w_u32,
      canvas_h_u32,
      padding,
      &raw_groups,
      &raw_nodes,
      &routing.edges,
      &edge_visuals,
      theme,
      text_engine,
      custom_icons,
      TextRenderMode::BrowserClean,
    )
  } else {
    String::new()
  };
  let svg_usvg = if target.wants_usvg() {
    emit_flowchart_svg(
      doc,
      flow,
      canvas_w_u32,
      canvas_h_u32,
      padding,
      &raw_groups,
      &raw_nodes,
      &routing.edges,
      &edge_visuals,
      theme,
      text_engine,
      custom_icons,
      TextRenderMode::UsvgExact,
    )
  } else {
    String::new()
  };

  (svg_browser, svg_usvg, lint_scene)
}

fn enclose_nested_flow_groups(raw_groups: &mut [PlacedFlowGroup<'_>]) {
  let max_depth = raw_groups.iter().map(|g| g.depth).max().unwrap_or(0);
  for d in (0..=max_depth).rev() {
    let child_bounds: Vec<(String, Rect)> = raw_groups
      .iter()
      .filter(|g| g.depth == d + 1)
      .filter_map(|g| g.group.parent.clone().map(|p| (p, g.rect)))
      .collect();
    for pg in raw_groups.iter_mut().filter(|g| g.depth == d) {
      for (pid, crect) in &child_bounds {
        if pid == &pg.group.id {
          let nx = pg.rect.x.min(crect.x - 16.0);
          let ny = pg.rect.y.min(crect.y - (SUBGRAPH_HEADER_H + 10.0));
          let nr = pg.rect.right().max(crect.right() + 16.0);
          let nb = pg.rect.bottom().max(crect.bottom() + 16.0);
          pg.rect = Rect::new(nx, ny, nr - nx, nb - ny);
        }
      }
    }
  }
}

/// Detects long forward skip edges spanning `>= 2` distinct intermediate node ranks
/// (e.g., residual skip connections bypassing a parallel attention-head block + projection)
/// and assigns the nearer outer corridor automatically when the user has not pinned a
/// manual corridor, port side, or waypoint.
fn infer_auto_skip_corridors(
  flow: &FlowchartDiagram,
  edge_keys: &[String],
  overrides: &ResolvedOverrides,
  raw_nodes: &[PlacedFlowNode<'_>],
  bounds: Rect,
) -> Vec<Option<Corridor>> {
  let node_map: HashMap<&str, Rect> = raw_nodes
    .iter()
    .map(|n| (n.node.id.as_str(), n.rect))
    .collect();
  let vertical_flow = matches!(flow.direction, FlowDirection::Tb | FlowDirection::Bt);

  flow
    .edges
    .iter()
    .enumerate()
    .map(|(i, edge)| {
      if edge.from == edge.to {
        return None;
      }
      let edge_ov = overrides.edges.get(&edge_keys[i]);
      if edge_ov.and_then(|o| o.corridor).or(edge.corridor).is_some()
        || edge_ov
          .and_then(|o| o.from_side)
          .or(edge.from_side)
          .is_some()
        || edge_ov.and_then(|o| o.to_side).or(edge.to_side).is_some()
        || edge_ov.is_some_and(|o| !o.waypoints.is_empty())
      {
        return None;
      }
      let (&from_rect, &to_rect) = (
        node_map.get(edge.from.as_str())?,
        node_map.get(edge.to.as_str())?,
      );

      let (span_lo, span_hi, cross_lo, cross_hi) = match flow.direction {
        FlowDirection::Tb if to_rect.y > from_rect.bottom() + 24.0 => (
          from_rect.bottom(),
          to_rect.y,
          from_rect.center_x().min(to_rect.center_x()),
          from_rect.center_x().max(to_rect.center_x()),
        ),
        FlowDirection::Bt if from_rect.y > to_rect.bottom() + 24.0 => (
          to_rect.bottom(),
          from_rect.y,
          from_rect.center_x().min(to_rect.center_x()),
          from_rect.center_x().max(to_rect.center_x()),
        ),
        FlowDirection::Lr if to_rect.x > from_rect.right() + 24.0 => (
          from_rect.right(),
          to_rect.x,
          from_rect.center_y().min(to_rect.center_y()),
          from_rect.center_y().max(to_rect.center_y()),
        ),
        FlowDirection::Rl if from_rect.x > to_rect.right() + 24.0 => (
          to_rect.right(),
          from_rect.x,
          from_rect.center_y().min(to_rect.center_y()),
          from_rect.center_y().max(to_rect.center_y()),
        ),
        _ => return None,
      };

      // Collect all other nodes whose primary-axis center lies strictly between endpoints.
      let mut between: Vec<(f64, f64, f64, f64)> = Vec::new();
      for n in raw_nodes {
        if n.node.id == edge.from || n.node.id == edge.to {
          continue;
        }
        let (p_lo, p_hi, p_mid, c_lo, c_hi) = if vertical_flow {
          (
            n.rect.y,
            n.rect.bottom(),
            n.rect.center_y(),
            n.rect.x,
            n.rect.right(),
          )
        } else {
          (
            n.rect.x,
            n.rect.right(),
            n.rect.center_x(),
            n.rect.y,
            n.rect.bottom(),
          )
        };
        if p_mid > span_lo + 4.0 && p_mid < span_hi - 4.0 {
          between.push((p_lo, p_hi, c_lo, c_hi));
        }
      }
      if between.len() < 2 {
        return None;
      }

      // Cluster intervening nodes into distinct primary-axis ranks.
      between.sort_by(|a, b| a.0.total_cmp(&b.0));
      let mut bands: Vec<(f64, f64, usize, bool)> = Vec::new();
      for (p_lo, p_hi, c_lo, c_hi) in between {
        let overlaps_band = c_hi >= cross_lo - 16.0 && c_lo <= cross_hi + 16.0;
        if let Some(last) = bands.last_mut()
          && p_lo <= last.1 + 8.0
        {
          last.1 = last.1.max(p_hi);
          last.2 += 1;
          last.3 |= overlaps_band;
        } else {
          bands.push((p_lo, p_hi, 1, overlaps_band));
        }
      }

      let has_blocking_rank = bands
        .iter()
        .any(|&(_, _, count, overlaps)| overlaps && count >= 1);
      let has_parallel_rank = bands.iter().any(|&(_, _, count, _)| count >= 2);
      if bands.len() < 2 || (!has_blocking_rank && !has_parallel_rank) {
        return None;
      }

      if vertical_flow {
        let mid_x = (from_rect.center_x() + to_rect.center_x()) * 0.5;
        Some(if mid_x < bounds.center_x() - 1.0 {
          Corridor::Left
        } else {
          Corridor::Right
        })
      } else {
        let mid_y = (from_rect.center_y() + to_rect.center_y()) * 0.5;
        Some(if mid_y < bounds.center_y() - 1.0 {
          Corridor::Top
        } else {
          Corridor::Bottom
        })
      }
    })
    .collect()
}

fn compute_group_depths<'a>(
  groups: &'a [FlowGroup],
  map: &HashMap<&'a str, &'a FlowGroup>,
) -> HashMap<&'a str, usize> {
  let mut depths = HashMap::new();
  for g in groups {
    let mut d = 0usize;
    let mut cur = g.parent.as_deref();
    let mut visited = HashSet::new();
    visited.insert(g.id.as_str());
    while let Some(pid) = cur {
      if !visited.insert(pid) {
        break;
      }
      d += 1;
      cur = map.get(pid).and_then(|pg| pg.parent.as_deref());
    }
    depths.insert(g.id.as_str(), d);
  }
  depths
}

fn resolve_flow_node_tone(node: &FlowNode, groups: &HashMap<&str, &FlowGroup>) -> Tone {
  if let Some(tone) = node.tone {
    return tone;
  }
  match node.shape {
    FlowShape::Start => return Tone::Green,
    FlowShape::End => return Tone::Slate,
    FlowShape::Decision => return Tone::Amber,
    FlowShape::Database => return Tone::Purple,
    FlowShape::Queue => return Tone::Teal,
    FlowShape::Cloud => return Tone::Blue,
    FlowShape::Gateway => return Tone::Teal,
    FlowShape::Cache => return Tone::Amber,
    FlowShape::User => return Tone::Blue,
    _ => {}
  }
  if let Some(gid) = node.group.as_deref()
    && let Some(gr) = groups.get(gid)
    && let Some(gt) = gr.tone
  {
    return gt;
  }
  Tone::Blue
}

#[allow(clippy::too_many_arguments)]
fn build_lint_scene(
  canvas_width: u32,
  canvas_height: u32,
  origin_shift_x: f64,
  origin_shift_y: f64,
  nodes: &[PlacedFlowNode<'_>],
  groups: &[PlacedFlowGroup<'_>],
  routed_edges: &[RoutedEdge],
  custom_icons: &icons::CustomIconRegistry,
) -> LintScene {
  let mut text_checks = Vec::with_capacity(nodes.len());
  let mut lint_nodes = Vec::with_capacity(nodes.len());

  for pn in nodes {
    let has_icon = pn
      .node
      .icon
      .as_deref()
      .and_then(|id| icons::resolve_icon(id, custom_icons))
      .is_some();
    let content_h =
      pn.label_shaped.total_height + pn.sub_shaped.as_ref().map_or(0.0, |s| 3.0 + s.total_height);
    let (extra_left, extra_right) =
      flow_node_effective_insets(pn.node.shape, has_icon, pn.rect.h, f64::from(content_h));
    let extra_w = extra_left + extra_right;
    let avail_w = (pn.rect.w - NODE_PAD_X * 2.0 - extra_w) as f32;
    let measured_w = pn
      .label_shaped
      .max_line_width
      .max(pn.sub_shaped.as_ref().map_or(0.0, |s| s.max_line_width));

    text_checks.push(TextBoxCheck {
      target_id: pn.node.id.clone(),
      role: "flowchart node",
      measured_w,
      measured_h: content_h,
      avail_w,
      avail_h: (pn.rect.h - 10.0) as f32,
    });

    lint_nodes.push(LintNode {
      id: pn.node.id.clone(),
      rect: pn.rect,
      is_container: false,
      encloses: vec![],
    });
  }

  let lint_groups: Vec<LintGroup> = groups
    .iter()
    .map(|g| {
      let hdr_w = (f64::from(g.title_shaped.max_line_width) + 26.0).min(g.rect.w - 16.0);
      LintGroup {
        id: g.group.id.clone(),
        rect: g.rect,
        header_rect: Some(Rect::new(g.rect.x + 10.0, g.rect.y + 6.0, hdr_w, 22.0)),
        parent: g.group.parent.clone(),
        member_ids: g.member_ids.clone(),
      }
    })
    .collect();

  let mut lint_edges = Vec::with_capacity(routed_edges.len());
  let mut lint_labels = Vec::new();
  for re in routed_edges {
    lint_edges.push(LintEdge {
      key: re.key.clone(),
      from_id: re.from_id.clone(),
      to_id: re.to_id.clone(),
      points: re.points.clone(),
      used_fallback: re.used_fallback,
      allow_pass_through: vec![],
    });
    if let Some(lr) = re.label_rect {
      lint_labels.push(LintLabel {
        target_id: re.key.clone(),
        rect: lr,
      });
    }
  }

  LintScene {
    canvas_width,
    canvas_height,
    origin_shift_x,
    origin_shift_y,
    text_checks,
    nodes: lint_nodes,
    edges: lint_edges,
    labels: lint_labels,
    groups: lint_groups,
  }
}

#[allow(clippy::too_many_arguments)]
fn emit_flowchart_svg(
  doc: &Document,
  flow: &FlowchartDiagram,
  width: u32,
  height: u32,
  padding: f64,
  groups: &[PlacedFlowGroup<'_>],
  nodes: &[PlacedFlowNode<'_>],
  routed_edges: &[RoutedEdge],
  edge_visuals: &[EdgeVisual<'_>],
  theme: &ResolvedTheme,
  text_engine: &mut TextEngine,
  custom_icons: &icons::CustomIconRegistry,
  mode: TextRenderMode,
) -> String {
  let mut canvas = SvgCanvas::new(
    width,
    height,
    &doc.effective_caption(),
    &doc.effective_alt(),
    DiagramKind::Flowchart,
    theme,
    mode,
  );
  let _ = canvas.render_header(&doc.meta, padding, theme, text_engine, mode);

  // 1. Nested subgraph containers (outermost depth first).
  if !groups.is_empty() {
    canvas.push_raw("  <g class=\"flow-groups\">\n");
    for gr in groups {
      let pal = theme.tone(gr.tone);
      let r = gr.rect;
      let fill_opacity = if gr.depth == 0 { 0.65 } else { 0.80 };
      let hdr_w = (f64::from(gr.title_shaped.max_line_width) + 26.0).min(r.w - 16.0);
      canvas.push_raw(&format!(
        r#"    <g data-group="{id}">
      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="12" fill="{lane_bg}" fill-opacity="{fill_opacity:.2}" stroke="{border}" stroke-width="1.4" stroke-dasharray="7 4"/>
      <rect x="{hx:.1}" y="{hy:.1}" width="{hdr_w:.1}" height="22" rx="7" fill="{hdr_bg}" stroke="{border}" stroke-width="1"/>
      <circle cx="{dot_x:.1}" cy="{dot_y:.1}" r="3.5" fill="{accent}"/>
"#,
        id = xml_escape(&gr.group.id),
        x = r.x,
        y = r.y,
        w = r.w,
        h = r.h,
        lane_bg = pal.lane_bg,
        border = pal.border,
        hx = r.x + 10.0,
        hy = r.y + 6.0,
        hdr_bg = pal.header_bg,
        dot_x = r.x + 21.0,
        dot_y = r.y + 17.0,
        accent = pal.accent,
      ));
      let ty = r.y + 6.0 + (22.0 - f64::from(gr.title_shaped.total_height)) * 0.5;
      canvas.push_raw(&gr.title_shaped.render_svg_text(
        (r.x + 29.0) as f32,
        ty as f32,
        (hdr_w - 24.0).max(24.0) as f32,
        TextAlign::Left,
        &pal.ink,
        mode,
      ));
      canvas.push_raw("    </g>\n");
    }
    canvas.push_raw("  </g>\n");
  }

  // 2. Semantic flowchart nodes.
  canvas.push_raw("  <g class=\"flow-nodes\">\n");
  for pn in nodes {
    render_flow_node(&mut canvas, pn, theme, custom_icons, mode);
  }
  canvas.push_raw("  </g>\n");

  // 3. 8px A* orthogonal routed edges, jump bridges, and collision-free pill labels.
  canvas.render_routed_edges(routed_edges, edge_visuals, theme, text_engine, mode);

  // 4. Optional bottom-right legend bar.
  if !flow.legend.is_empty() {
    let legend_y = f64::from(height) - padding - 28.0;
    canvas.render_legend(&flow.legend, padding, legend_y, theme, text_engine, mode);
  }

  canvas.finish()
}

fn render_flow_node(
  canvas: &mut SvgCanvas,
  pn: &PlacedFlowNode<'_>,
  theme: &ResolvedTheme,
  custom_icons: &icons::CustomIconRegistry,
  mode: TextRenderMode,
) {
  let pal = theme.tone(pn.tone);
  let shadow = theme.card_shadow_attr();
  let r = pn.rect;
  let id_attr = xml_escape(&pn.node.id);
  let tech_icon = pn
    .node
    .icon
    .as_deref()
    .and_then(|id| icons::resolve_icon(id, custom_icons));
  let has_icon = tech_icon.is_some();
  canvas.push_raw(&format!(r#"    <g data-node="{id_attr}">"#));
  canvas.push_raw("\n");

  match pn.node.shape {
    FlowShape::Start => {
      let rx = pill_corner_radius(r.h);
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{rx:.1}" fill="{}" stroke="{}" stroke-width="1.8"{shadow}/>"#,
        r.x, r.y, r.w, r.h, pal.fill, pal.accent
      ));
      canvas.push_raw("\n");
    }
    FlowShape::End => {
      let rx = pill_corner_radius(r.h);
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{rx:.1}" fill="{}" stroke="{}" stroke-width="2.0"{shadow}/>
      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{:.1}" fill="none" stroke="{}" stroke-width="1.0" opacity="0.6"/>
"#,
        r.x,
        r.y,
        r.w,
        r.h,
        pal.fill,
        pal.accent,
        r.x + 3.5,
        r.y + 3.5,
        (r.w - 7.0).max(8.0),
        (r.h - 7.0).max(8.0),
        (rx - 3.5).max(4.0),
        pal.border,
      ));
    }
    FlowShape::Decision => {
      // Sleek diamond-tipped decision hexagon: unmistakable decision geometry with clean text headroom.
      let tip = DECISION_TIP_W;
      let cy = r.center_y();
      canvas.push_raw(&format!(
        r#"      <polygon points="{x1:.1},{y:.1} {x2:.1},{y:.1} {rgt:.1},{cy:.1} {x2:.1},{bot:.1} {x1:.1},{bot:.1} {x:.1},{cy:.1}" fill="{}" stroke="{}" stroke-width="1.7"{shadow}/>"#,
        pal.fill,
        pal.accent,
        x = r.x,
        x1 = r.x + tip,
        x2 = r.right() - tip,
        rgt = r.right(),
        y = r.y,
        bot = r.bottom(),
      ));
      canvas.push_raw("\n");
    }
    FlowShape::Io => {
      let skew = IO_SKEW_W;
      canvas.push_raw(&format!(
        r#"      <polygon points="{x1:.1},{y:.1} {rgt:.1},{y:.1} {x2:.1},{bot:.1} {x:.1},{bot:.1}" fill="{}" stroke="{}" stroke-width="1.5"{shadow}/>"#,
        pal.fill,
        pal.accent,
        x = r.x,
        x1 = r.x + skew,
        x2 = r.right() - skew,
        rgt = r.right(),
        y = r.y,
        bot = r.bottom(),
      ));
      canvas.push_raw("\n");
    }
    FlowShape::Database => {
      let ry = 7.5;
      let rx = r.w * 0.5;
      let cx = r.center_x();
      let top_y = r.y + ry;
      let bot_y = r.bottom() - ry;
      canvas.push_raw(&format!(
        r#"      <path d="M {x:.1} {top_y:.1} A {rx:.1} {ry:.1} 0 0 1 {rgt:.1} {top_y:.1} L {rgt:.1} {bot_y:.1} A {rx:.1} {ry:.1} 0 0 1 {x:.1} {bot_y:.1} Z" fill="{}" stroke="{}" stroke-width="1.6"{shadow}/>
      <ellipse cx="{cx:.1}" cy="{top_y:.1}" rx="{rx:.1}" ry="{ry:.1}" fill="{}" stroke="{}" stroke-width="1.6"/>
"#,
        pal.fill,
        pal.accent,
        pal.header_bg,
        pal.accent,
        x = r.x,
        rgt = r.right(),
      ));
    }
    FlowShape::Queue => {
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="10" fill="{}" stroke="{}" stroke-width="1.5"{shadow}/>"#,
        r.x, r.y, r.w, r.h, pal.fill, pal.accent
      ));
      canvas.push_raw("\n");
      for i in 1..=3 {
        let sx = r.right() - (i as f64) * 6.0;
        canvas.push_raw(&format!(
          r#"      <line x1="{sx:.1}" y1="{:.1}" x2="{sx:.1}" y2="{:.1}" stroke="{}" stroke-width="1.2" opacity="0.6"/>"#,
          r.y + 8.0,
          r.bottom() - 8.0,
          pal.accent
        ));
        canvas.push_raw("\n");
      }
    }
    FlowShape::Subroutine => {
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="8" fill="{}" stroke="{}" stroke-width="1.5"{shadow}/>
      <line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{}" stroke-width="1.3"/>
      <line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{}" stroke-width="1.3"/>
"#,
        r.x,
        r.y,
        r.w,
        r.h,
        theme.surface,
        pal.accent,
        r.x + 10.0,
        r.y,
        r.x + 10.0,
        r.bottom(),
        pal.accent,
        r.right() - 10.0,
        r.y,
        r.right() - 10.0,
        r.bottom(),
        pal.accent,
      ));
    }
    FlowShape::Cloud => {
      render_cloud_node_shape(
        canvas,
        r,
        &pal.fill,
        &pal.accent,
        1.5,
        pal,
        "",
        shadow,
        !has_icon,
      );
    }
    FlowShape::Gateway => {
      render_gateway_node_shape(
        canvas,
        r,
        &pal.fill,
        &pal.accent,
        1.6,
        pal,
        "",
        shadow,
        !has_icon,
      );
    }
    FlowShape::Cache => {
      render_cache_node_shape(
        canvas,
        r,
        &theme.surface,
        &pal.accent,
        1.5,
        pal,
        "",
        shadow,
        !has_icon,
      );
    }
    FlowShape::User => {
      render_user_node_shape(
        canvas,
        r,
        &pal.fill,
        &pal.accent,
        1.5,
        pal,
        "",
        shadow,
        !has_icon,
      );
    }
    FlowShape::Process => {
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="10" fill="{}" stroke="{}" stroke-width="1.4"{shadow}/>
      <rect x="{:.1}" y="{:.1}" width="3.5" height="{:.1}" rx="1.75" fill="{}"/>
"#,
        r.x,
        r.y,
        r.w,
        r.h,
        theme.surface,
        pal.border,
        r.x + 1.2,
        r.y + 8.0,
        (r.h - 16.0).max(8.0),
        pal.accent,
      ));
    }
  }

  if let Some(icon) = tech_icon {
    let cx = match pn.node.shape {
      FlowShape::Decision => r.x + DECISION_TIP_W + 14.0,
      FlowShape::Io => r.x + IO_SKEW_W + 14.0,
      FlowShape::Subroutine => r.x + 26.0,
      FlowShape::Start | FlowShape::End => r.x + 26.0,
      _ => r.x + 24.0,
    };
    let cy = match pn.node.shape {
      FlowShape::Database => r.center_y() + 4.0,
      FlowShape::Cache => r.center_y() - 2.0,
      FlowShape::Gateway => r.center_y() + 1.0,
      _ => r.center_y(),
    };
    icons::render_icon_ref_medallion(canvas, icon, cx, cy, 24.0, 15.0, pal);
  }

  let title_h = f64::from(pn.label_shaped.total_height);
  let sub_h = pn
    .sub_shaped
    .as_ref()
    .map_or(0.0, |s| 3.0 + f64::from(s.total_height));
  let (extra_left, extra_right) =
    flow_node_effective_insets(pn.node.shape, has_icon, r.h, title_h + sub_h);
  let left_pad = NODE_PAD_X + extra_left;
  let right_pad = NODE_PAD_X + extra_right;
  let text_x = r.x + left_pad;
  let text_w = (r.w - left_pad - right_pad).max(40.0);
  let extra_top = match pn.node.shape {
    FlowShape::Database => 5.0,
    FlowShape::Cache => -2.0,
    FlowShape::Gateway => 1.5,
    _ => 0.0,
  };
  let start_y = r.y + (r.h - (title_h + sub_h)) * 0.5 + extra_top;
  let title_ink = match pn.node.shape {
    FlowShape::Process | FlowShape::Subroutine | FlowShape::Cache => &theme.ink,
    _ => &pal.ink,
  };

  canvas.push_raw(&pn.label_shaped.render_svg_text(
    text_x as f32,
    start_y as f32,
    text_w as f32,
    TextAlign::Center,
    title_ink,
    mode,
  ));

  if let Some(sub) = &pn.sub_shaped {
    canvas.push_raw(&sub.render_svg_text(
      text_x as f32,
      (start_y + title_h + 3.0) as f32,
      text_w as f32,
      TextAlign::Center,
      &theme.ink_secondary,
      mode,
    ));
  }

  canvas.push_raw("    </g>\n");
}

fn ceil_to_grid(v: f64) -> f64 {
  (v / 8.0).ceil() * 8.0
}

fn pill_corner_radius(h: f64) -> f64 {
  (h * 0.5).min(28.0)
}

/// Exact horizontal inset required on each side of a `Start` / `End` capsule so the
/// top and bottom text lines clear the rounded corner arc (and `End`'s 3.5px inner border).
fn pill_horizontal_inset(shape: FlowShape, h: f64, text_h: f64) -> f64 {
  let border_inset = match shape {
    FlowShape::Start => 0.0,
    FlowShape::End => 4.0,
    _ => return 0.0,
  };
  let rx = (pill_corner_radius(h) - border_inset).max(4.0);
  let top_clear = ((h - text_h) * 0.5 - border_inset).max(0.0);
  let chord_inset = if top_clear >= rx {
    0.0
  } else {
    let dy = rx - top_clear;
    rx - (rx * rx - dy * dy).max(0.0).sqrt()
  };
  border_inset + chord_inset
}

fn flow_node_effective_insets(shape: FlowShape, has_icon: bool, h: f64, text_h: f64) -> (f64, f64) {
  let (base_l, base_r) = flow_node_text_insets(shape, has_icon);
  let pill = pill_horizontal_inset(shape, h, text_h);
  if pill > 0.0 {
    let left = if has_icon {
      base_l + pill * 0.5
    } else {
      base_l + pill
    };
    (left, base_r + pill)
  } else {
    (base_l, base_r)
  }
}

fn flow_shape_text_insets(shape: FlowShape) -> (f64, f64) {
  match shape {
    FlowShape::Decision => (DECISION_TIP_W, DECISION_TIP_W),
    FlowShape::Io => (IO_SKEW_W, IO_SKEW_W),
    FlowShape::Subroutine => (10.0, 10.0),
    FlowShape::Queue => (0.0, 18.0),
    FlowShape::Cloud => (26.0, 2.0),
    FlowShape::Gateway => (26.0, 6.0),
    FlowShape::Cache => (26.0, 2.0),
    FlowShape::User => (28.0, 2.0),
    _ => (0.0, 0.0),
  }
}

fn flow_node_text_insets(shape: FlowShape, has_icon: bool) -> (f64, f64) {
  let (left, right) = flow_shape_text_insets(shape);
  if !has_icon {
    return (left, right);
  }
  match shape {
    FlowShape::Decision => (DECISION_TIP_W + 26.0, right),
    FlowShape::Io => (IO_SKEW_W + 24.0, right),
    FlowShape::Subroutine => (32.0, right),
    FlowShape::Start | FlowShape::End => (30.0, right),
    _ => (left.max(30.0), right),
  }
}

#[cfg(all(test, feature = "bundled-fonts"))]
mod tests {
  use crate::ir::{Diagram, Document, FlowDirection, ThemePreset};
  use crate::render::Engine;

  const FIXTURE_FLOWCHART: &str =
    include_str!("../../../../fixtures/flowchart-ecommerce.specdraw.yaml");

  #[test]
  fn flowchart_golden_fixture_renders_zero_errors_in_light_dark_and_lr() {
    let mut engine = Engine::bundled();
    let doc = Document::from_yaml(FIXTURE_FLOWCHART).expect("parse flowchart golden fixture");

    let rendered = engine.render(&doc).expect("render flowchart TB light");
    assert!(
      rendered.report.ok,
      "flowchart golden fixture must pass all 8 lint gates, got: {:?}",
      rendered.report.diagnostics
    );
    assert_eq!(rendered.report.error_count, 0);
    assert!(!rendered.svg.contains("<foreignObject"));
    assert!(rendered.svg.contains("flow-groups"));
    assert!(rendered.svg.contains("flow-nodes"));

    let mut dark = doc.clone();
    dark.theme.preset = ThemePreset::EditorialDark;
    let dark_rendered = engine.render(&dark).expect("render flowchart dark");
    assert!(dark_rendered.report.ok);

    // Also verify LR direction renders cleanly.
    let mut lr = doc.clone();
    if let Diagram::Flowchart(ref mut fc) = lr.diagram {
      fc.direction = FlowDirection::Lr;
    }
    let lr_rendered = engine.render(&lr).expect("render flowchart LR");
    assert!(
      lr_rendered.report.ok,
      "flowchart LR failed lint: {:?}",
      lr_rendered.report.diagnostics
    );
  }

  #[test]
  fn flowchart_cloud_native_shapes_render_zero_lint_across_all_five_themes() {
    let yaml = r#"version: "0.1"
meta:
  slug: "flow-cloud-shapes"
  title: "Cloud Request Lifecycle"
  subtitle: "User, Gateway, Cache & Cloud semantic flowchart shapes"
diagram:
  kind: "flowchart"
  direction: "tb"
  nodes:
    - id: "u"
      label: "Client App"
      subtitle: "iOS / Web"
      shape: "user"
    - id: "gw"
      label: "API Gateway"
      subtitle: "Auth & Throttle"
      shape: "gateway"
    - id: "hit"
      label: "Cache Hit?"
      shape: "decision"
    - id: "cache"
      label: "Redis Cache"
      subtitle: "TTL 60s"
      shape: "cache"
    - id: "cloud"
      label: "Partner Cloud API"
      subtitle: "SaaS Webhook"
      shape: "cloud"
    - id: "db"
      label: "Primary DB"
      subtitle: "PostgreSQL"
      shape: "database"
  edges:
    - from: "u"
      to: "gw"
      kind: "main"
      label: "HTTPS"
    - from: "gw"
      to: "hit"
      kind: "main"
    - from: "hit"
      to: "cache"
      kind: "main"
      label: "Hit"
    - from: "hit"
      to: "db"
      label: "Miss"
    - from: "db"
      to: "cloud"
      kind: "dashed"
      label: "Notify"
"#;
    let mut doc = Document::from_yaml(yaml).expect("parse cloud flowchart");
    let mut engine = Engine::bundled();
    for preset in ThemePreset::ALL {
      doc.theme.preset = preset;
      let rendered = engine.render(&doc).expect("render cloud flowchart");
      assert!(
        rendered.report.ok,
        "cloud flowchart failed lint under {:?}: {:?}",
        preset, rendered.report.diagnostics
      );
      assert_eq!(
        rendered.report.warning_count, 0,
        "cloud flowchart warnings under {:?}: {:?}",
        preset, rendered.report.diagnostics
      );
      assert!(!rendered.svg.contains("<foreignObject"));
      for id in ["u", "gw", "hit", "cache", "cloud", "db"] {
        assert!(rendered.svg.contains(&format!(r#"data-node="{id}""#)));
      }
    }
  }

  #[test]
  fn long_title_sibling_subgraphs_separate_cleanly_in_tb_and_lr_without_boundary_violations() {
    let yaml = r#"version: "0.1"
meta:
  slug: "dual-branch-long-titles"
  title: "`360°-JEPA` Dual-Branch Long-Title Subgraph Regression"
diagram:
  kind: "flowchart"
  direction: "tb"
  groups:
    - id: "sg_student"
      title: "Student 可训练分支（旋转掩码 256×512 ERP）"
      tone: "blue"
    - id: "sg_teacher"
      title: "Teacher EMA 动量分支（直立完整 384×768 ERP · Stop-Grad）"
      tone: "purple"
  nodes:
    - id: "pano_in"
      label: "无标注 360° 全景图 I: S² → R³"
      shape: "start"
    - id: "ctx_view"
      label: "随机 SO(3) 旋转 + 50% 掩码"
      group: "sg_student"
    - id: "student_enc"
      label: "未修改预训练 ViT 编码器 f_θ"
      group: "sg_student"
    - id: "tgt_view"
      label: "规范直立完整全景图"
      group: "sg_teacher"
    - id: "teacher_enc"
      label: "EMA 动量教师编码器 f_ξ"
      group: "sg_teacher"
    - id: "ray_align"
      label: "u_i^T = R_T⁻¹ R_S u_i"
      shape: "subroutine"
    - id: "frozen_deploy"
      label: "丢弃 Teacher 与 Predictor，冻结导出原 ViT"
      subtitle: "恒定 335.81 GFLOPs 零增量 · 15/16 骨干提点\n旋转 mIoU +17.81 · 极区语义保持 >10×"
      shape: "end"
  edges:
    - { from: "pano_in", to: "ctx_view", kind: "main" }
    - { from: "pano_in", to: "tgt_view" }
    - { from: "ctx_view", to: "student_enc", kind: "main" }
    - { from: "tgt_view", to: "teacher_enc" }
    - { from: "student_enc", to: "teacher_enc", label: "EMA m=0.996", kind: "dashed" }
    - { from: "teacher_enc", to: "ray_align" }
    - { from: "student_enc", to: "frozen_deploy", kind: "main" }
    - { from: "ray_align", to: "frozen_deploy" }
"#;
    let mut engine = Engine::bundled();
    for dir in [FlowDirection::Tb, FlowDirection::Lr] {
      let mut doc = Document::from_yaml(yaml).expect("parse dual-branch flowchart");
      if let Diagram::Flowchart(ref mut fc) = doc.diagram {
        fc.direction = dir;
      }
      let rendered = engine.render(&doc).expect("render dual-branch flowchart");
      assert!(
        rendered.report.ok,
        "direction {dir:?} failed lint: {:?}",
        rendered.report.diagnostics
      );
      assert_eq!(
        rendered.report.error_count, 0,
        "direction {dir:?} had errors: {:?}",
        rendered.report.diagnostics
      );
      assert_eq!(rendered.scene.groups.len(), 2);
      assert!(
        !rendered.scene.groups[0]
          .rect
          .intersects_with_gap(&rendered.scene.groups[1].rect, 12.0),
        "sibling subgraphs must maintain >= 12px gap under {dir:?}: {:?} vs {:?}",
        rendered.scene.groups[0].rect,
        rendered.scene.groups[1].rect
      );
      if dir == FlowDirection::Tb {
        let edge = rendered
          .scene
          .edges
          .iter()
          .find(|e| e.from_id == "pano_in" && e.to_id == "tgt_view")
          .expect("pano_in->tgt_view edge");
        assert!(
          edge.points.windows(2).all(|seg| seg[1].y >= seg[0].y - 0.5),
          "downward pano_in->tgt_view edge must not backtrack upward below sg_teacher header: {:?}",
          edge.points
        );
      }
    }
  }

  #[test]
  fn layered_long_title_sibling_packages_separate_cleanly_without_overlap() {
    let yaml = r#"version: "0.1"
meta:
  slug: "class-long-pkg-titles"
  title: "Long-Title Sibling Packages Regression"
diagram:
  kind: "class"
  direction: "tb"
  packages:
    - id: "pkg_a"
      title: "Student Trainable Domain Package (High-Throughput Write Path · v2)"
      tone: "blue"
    - id: "pkg_b"
      title: "Teacher Momentum Read-Model Package (Async Snapshot Materializer · Stop-Write)"
      tone: "purple"
  classes:
    - id: "c_in"
      name: "Gateway"
    - id: "c_a"
      name: "Command"
      package: "pkg_a"
    - id: "c_b"
      name: "Projection"
      package: "pkg_b"
  relations:
    - { from: "c_in", to: "c_a", kind: "dependency" }
    - { from: "c_in", to: "c_b", kind: "dependency" }
    - { from: "c_a", to: "c_b", kind: "association", label: "sync" }
"#;
    let doc = Document::from_yaml(yaml).expect("parse class long-pkg");
    let mut engine = Engine::bundled();
    let rendered = engine.render(&doc).expect("render class long-pkg");
    assert!(
      rendered.report.ok,
      "layered long-title sibling packages failed lint: {:?}",
      rendered.report.diagnostics
    );
    assert_eq!(rendered.scene.groups.len(), 2);
    assert!(
      !rendered.scene.groups[0]
        .rect
        .intersects_with_gap(&rendered.scene.groups[1].rect, 12.0)
    );
  }

  #[test]
  fn pill_capsule_caps_corner_radius_and_reverse_verifies_subtitle_text_overflow() {
    use crate::diagnostics::DiagnosticCode;
    use crate::ir::NodeOverride;

    let yaml = r#"version: "0.1"
meta:
  slug: "pill-overflow-repro"
  title: "Pill Capsule Multiline & Subtitle Overflow Check"
diagram:
  kind: "flowchart"
  direction: "tb"
  nodes:
    - id: "start_node"
      label: "开始"
      shape: "start"
    - id: "end_node"
      label: "冻结导出"
      subtitle: "恒定 335.81 GFLOPs 零增量 · 15/16 骨干提点\n旋转 mIoU +17.81 · 极区语义保持 >10×"
      shape: "end"
  edges:
    - { from: "start_node", to: "end_node", kind: "main" }
"#;
    let mut engine = Engine::bundled();

    // 1. Default auto-sized multi-line End capsule caps rx at 28px and clears inner border cleanly.
    let doc = Document::from_yaml(yaml).expect("parse pill repro");
    let green = engine.render(&doc).expect("render auto pill");
    assert!(
      green.report.ok,
      "auto-sized multiline end pill must pass lint: {:?}",
      green.report.diagnostics
    );
    let end_rect = green
      .scene
      .nodes
      .iter()
      .find(|n| n.id == "end_node")
      .expect("end_node rect")
      .rect;
    assert!(
      end_rect.h >= 88.0,
      "expected tall multiline pill, got h={}",
      end_rect.h
    );
    assert!(
      green.svg.contains(r#"rx="28.0""#),
      "tall multiline end pill must cap corner radius at 28.0px"
    );
    assert!(
      !green.svg.contains(r#"rx="56.0""#),
      "tall multiline end pill must not render giant h/2 egg corner radius"
    );

    // 2. Reverse verification: keep `label` short ("结束" ~26px) while `subtitle` wraps
    //    wider (~56px) than the capsule's curved chord interior (`avail_w ~38px` at width=88).
    //    Previously missed because `build_lint_scene` ignored `sub_shaped.max_line_width`
    //    and returned (0, 0) insets for `Start`/`End` pills.
    let mut narrow_doc = doc;
    if let Diagram::Flowchart(ref mut fc) = narrow_doc.diagram {
      fc.nodes[1].label = "结束".into();
      fc.nodes[1].subtitle = Some("恒定 335.81 GFLOPs 零增量 · 15/16 骨干提点".into());
    }
    narrow_doc.overrides.nodes.insert(
      "end_node".into(),
      NodeOverride {
        width: Some(88.0),
        ..NodeOverride::default()
      },
    );
    let red = engine.render(&narrow_doc).expect("render cramped pill");
    assert!(
      !red.report.ok,
      "cramped end pill subtitle must trigger TEXT_OVERFLOW"
    );
    assert!(
      red.report.diagnostics.iter().any(|d| {
        d.code == DiagnosticCode::TextOverflow && d.target_id.as_deref() == Some("end_node")
      }),
      "expected TEXT_OVERFLOW on end_node, got: {:?}",
      red.report.diagnostics
    );

    // 3. Removing the cramped width override resolves TEXT_OVERFLOW -> GREEN.
    narrow_doc.overrides.nodes.clear();
    let fixed = engine.render(&narrow_doc).expect("render widened pill");
    assert!(
      fixed.report.ok,
      "widened end pill must pass TEXT_OVERFLOW: {:?}",
      fixed.report.diagnostics
    );
  }

  #[test]
  fn flowchart_optional_legend_renders_round_trips_and_audits_glyphs() {
    use crate::diagnostics::DiagnosticCode;

    let yaml = r#"version: "0.1"
meta:
  slug: "flowchart-legend"
  title: "Flowchart With Optional Legend"
diagram:
  kind: "flowchart"
  direction: "tb"
  nodes:
    - { id: "a", label: "Input", shape: "start" }
    - { id: "b", label: "Train", shape: "process" }
    - { id: "c", label: "Deploy", shape: "end" }
  edges:
    - { from: "a", to: "b", kind: "main" }
    - { from: "b", to: "c", kind: "main" }
    - { from: "b", to: "a", kind: "dashed", label: "EMA" }
  legend:
    - { kind: "main", label: "Gradient Path" }
    - { kind: "dashed", label: "EMA Stop-Grad" }
"#;
    let doc = Document::from_yaml(yaml).expect("parse flowchart legend");
    // YAML round-trip preserves legend cleanly.
    let re_yaml = doc.to_yaml().expect("serialize");
    assert_eq!(Document::from_yaml(&re_yaml).expect("reparse"), doc);

    let mut engine = Engine::bundled();
    let rendered = engine.render(&doc).expect("render flowchart legend");
    assert!(
      rendered.report.ok,
      "flowchart with legend failed lint: {:?}",
      rendered.report.diagnostics
    );
    assert!(rendered.svg.contains(r#"<g class="legend">"#));
    assert!(rendered.svg.contains("Gradient Path"));
    assert!(rendered.svg.contains("EMA Stop-Grad"));

    // Legend labels are also audited by MISSING_GLYPH.
    let mut bad_doc = doc;
    if let Diagram::Flowchart(ref mut fc) = bad_doc.diagram {
      fc.legend[0].label = "Transpose uᵀ".into();
    }
    let bad_report = engine.validate(&bad_doc);
    assert!(!bad_report.ok);
    assert!(
      bad_report
        .diagnostics
        .iter()
        .any(|d| d.code == DiagnosticCode::MissingGlyph)
    );
  }

  #[test]
  fn multi_rank_skip_edge_auto_selects_outer_corridor_with_zero_crossings() {
    use crate::ir::Side;

    let yaml = include_str!(
      "../../../../benchmarks/dogfooding-s24-5/probes/01-academic-multihead-skip.specdraw.yaml"
    );
    let doc = Document::from_yaml(yaml).expect("parse multihead skip probe");
    let mut engine = Engine::bundled();

    // 1. Default auto outer-corridor routes residual skip outside the 6-head block with 0 crossings.
    let rendered = engine.render(&doc).expect("render auto-corridor skip");
    assert!(
      rendered.report.ok && rendered.report.warning_count == 0,
      "auto-corridor residual skip failed strict lint: {:?}",
      rendered.report.diagnostics
    );
    assert_eq!(
      rendered.report.metrics.crossings,
      Some(0),
      "expected 0 crossings with auto outer-corridor"
    );

    // 2. Reverse-verify: pinning manual bottom->top ports bypasses auto-corridor and reproduces crossings.
    let mut forced = doc;
    if let Diagram::Flowchart(ref mut fc) = forced.diagram
      && let Some(skip) = fc
        .edges
        .iter_mut()
        .find(|e| e.from == "ln1" && e.to == "add1")
    {
      skip.from_side = Some(Side::Bottom);
      skip.to_side = Some(Side::Top);
    }
    let forced_rendered = engine.render(&forced).expect("render forced interior skip");
    assert!(
      forced_rendered.report.metrics.crossings.unwrap_or(0) >= 2,
      "expected forced bottom->top skip to cross interior bus tracks, got {:?}",
      forced_rendered.report.metrics.crossings
    );
  }
}
