//! Shared compound-graph layered layout + 8px A* orthogonal routing kernel.
//!
//! Reused across UML Class (`class`), Entity-Relationship (`er`), and State Machine
//! (`state`) diagrams so all three inherit cycle-safe compound `dagre` placement,
//! strict nested container enclosure, outer corridor budgeting, self-loop routing,
//! and complete [`LintScene`] population without duplicating routing mechanics.

use std::collections::{HashMap, HashSet};

use dagre::graph::{Graph, GraphOptions};
use dagre::{EdgeLabel, LayoutOptions, NodeLabel, RankDir, layout as dagre_layout};

use crate::geometry::{Point, Rect, snap_to_grid};
use crate::ir::{
  Corridor, Document, EdgeKind, FlowDirection, ResolvedOverrides, Side, Tone,
  deterministic_edge_key,
};
use crate::lint::{LintEdge, LintGroup, LintLabel, LintNode, LintScene, TextBoxCheck};
use crate::render::svg::measure_header_height;
use crate::routing::{Obstacle, RouteInput, RouteRequest, RoutedEdge, route_edges};
use crate::text::{FontWeight, ShapedText, TextEngine, TextStyle};
use crate::theme::ResolvedTheme;

/// Input descriptor for a compound container (`package`, `group`, or `region`).
pub struct LayeredGroupInput {
  pub id: String,
  pub title: String,
  pub parent: Option<String>,
  pub tone: Tone,
}

/// Input descriptor for a measured diagram node (`class`, `entity`, or `state`).
pub struct LayeredNodeInput {
  pub id: String,
  pub width: f64,
  pub height: f64,
  pub group: Option<String>,
  pub label: String,
}

/// Input descriptor for a directed edge / relation / transition.
pub struct LayeredEdgeInput {
  pub explicit_id: Option<String>,
  pub from: String,
  pub to: String,
  pub label: Option<String>,
  pub kind: EdgeKind,
  pub from_side: Option<Side>,
  pub to_side: Option<Side>,
  pub corridor: Option<Corridor>,
}

/// Placed group frame ready for SVG emission and linting.
pub struct PlacedLayeredGroup {
  pub id: String,
  pub title: String,
  pub parent: Option<String>,
  pub tone: Tone,
  pub depth: usize,
  pub rect: Rect,
  pub header_rect: Rect,
  pub title_shaped: ShapedText,
  pub member_ids: Vec<String>,
}

/// Complete laid-out and A*-routed compound graph scene.
pub struct LayeredLayout {
  pub canvas_w: u32,
  pub canvas_h: u32,
  pub origin_shift_x: f64,
  pub origin_shift_y: f64,
  pub node_rects: HashMap<String, Rect>,
  pub groups: Vec<PlacedLayeredGroup>,
  pub routed_edges: Vec<RoutedEdge>,
}

/// Spacing constants customizable per diagram family.
#[derive(Debug, Clone, Copy)]
pub struct LayeredConfig {
  pub nodesep: f64,
  pub ranksep: f64,
  pub edgesep: f64,
  pub group_header_h: f64,
  /// True when the group header spans the entire container width (e.g. UML composite state),
  /// false when rendered as a compact top-left folder/title tab (e.g. UML package / ER domain).
  pub full_width_header: bool,
}

impl Default for LayeredConfig {
  fn default() -> Self {
    Self {
      nodesep: 64.0,
      ranksep: 80.0,
      edgesep: 30.0,
      group_header_h: 28.0,
      full_width_header: false,
    }
  }
}

/// Runs compound `dagre` placement, bottom-up nested enclosure, canvas normalization,
/// and 8px-grid A* orthogonal routing (including clean right-side orthogonal self-loops).
#[allow(clippy::too_many_arguments)]
pub fn solve_layered_layout(
  doc: &Document,
  direction: FlowDirection,
  groups_in: &[LayeredGroupInput],
  nodes_in: &[LayeredNodeInput],
  edges_in: &[LayeredEdgeInput],
  config: LayeredConfig,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
) -> LayeredLayout {
  let padding = f64::from(doc.canvas.padding);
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

  let group_map: HashMap<&str, &LayeredGroupInput> =
    groups_in.iter().map(|g| (g.id.as_str(), g)).collect();
  let group_depths = compute_group_depths(groups_in, &group_map);
  let node_ids: HashSet<&str> = nodes_in.iter().map(|n| n.id.as_str()).collect();

  // Compute transitive members per group.
  let mut group_members: HashMap<&str, Vec<String>> = HashMap::new();
  for node in nodes_in {
    let mut cur = node.group.as_deref();
    let mut guard = 0usize;
    while let Some(gid) = cur {
      if !group_map.contains_key(gid) || guard > groups_in.len() {
        break;
      }
      group_members.entry(gid).or_default().push(node.id.clone());
      cur = group_map.get(gid).and_then(|g| g.parent.as_deref());
      guard += 1;
    }
  }

  let mut active_groups: Vec<&LayeredGroupInput> = groups_in
    .iter()
    .filter(|gr| {
      group_members
        .get(gr.id.as_str())
        .is_some_and(|m| !m.is_empty())
    })
    .collect();
  active_groups.sort_by_key(|gr| group_depths.get(gr.id.as_str()).copied().unwrap_or(0));
  let active_group_set: HashSet<&str> = active_groups.iter().map(|g| g.id.as_str()).collect();

  // 1. Populate compound `dagre::Graph`.
  let mut g: Graph<NodeLabel, EdgeLabel> = Graph::with_options(GraphOptions {
    directed: true,
    multigraph: true,
    compound: true,
  });

  for gr in &active_groups {
    g.set_node(
      &gr.id,
      Some(NodeLabel {
        padding: 32.0,
        label: Some(gr.title.clone()),
        ..NodeLabel::default()
      }),
    );
  }
  for gr in &active_groups {
    if let Some(pid) = gr.parent.as_deref()
      && active_group_set.contains(pid)
      && pid != gr.id
      && group_depths.get(gr.id.as_str()) > group_depths.get(pid)
    {
      g.set_parent(&gr.id, Some(pid));
    }
  }
  for node in nodes_in {
    g.set_node(
      &node.id,
      Some(NodeLabel {
        width: node.width,
        height: node.height,
        label: Some(node.label.clone()),
        ..NodeLabel::default()
      }),
    );
    if let Some(gid) = node.group.as_deref()
      && active_group_set.contains(gid)
    {
      g.set_parent(&node.id, Some(gid));
    }
  }

  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  let mut edge_keys = Vec::with_capacity(edges_in.len());
  let mut edge_label_sizes: Vec<Option<(f64, f64)>> = Vec::with_capacity(edges_in.len());

  for edge in edges_in {
    let occ = if edge.explicit_id.is_some() {
      0
    } else {
      let entry = pair_counts
        .entry((edge.from.clone(), edge.to.clone()))
        .or_insert(0);
      let c = *entry;
      *entry += 1;
      c
    };
    let key = deterministic_edge_key(edge.explicit_id.as_deref(), &edge.from, &edge.to, occ);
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

    // Skip self-loops in dagre ranking (handled cleanly by dedicated orthogonal self-loop router).
    if edge.from != edge.to
      && node_ids.contains(edge.from.as_str())
      && node_ids.contains(edge.to.as_str())
    {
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

  let rankdir = match direction {
    FlowDirection::Tb => RankDir::TB,
    FlowDirection::Lr => RankDir::LR,
    FlowDirection::Bt => RankDir::BT,
    FlowDirection::Rl => RankDir::RL,
  };
  dagre_layout(
    &mut g,
    Some(LayoutOptions {
      rankdir,
      nodesep: config.nodesep,
      ranksep: config.ranksep,
      edgesep: config.edgesep,
      marginx: 24.0,
      marginy: 24.0,
      ..LayoutOptions::default()
    }),
  );

  // 2. Extract pure semantic node positions first (zero `dx`/`dy`) so manual dragging
  //    never re-centers or shifts untouched nodes.
  let mut raw_rects: HashMap<String, Rect> = HashMap::with_capacity(nodes_in.len());
  for node in nodes_in {
    let (cx, cy) = g
      .node(&node.id)
      .map(|nl| (nl.x.unwrap_or(0.0), nl.y.unwrap_or(0.0)))
      .unwrap_or((0.0, 0.0));
    let rect = Rect::new(
      snap_to_grid(cx - node.width * 0.5),
      snap_to_grid(cy - node.height * 0.5),
      node.width,
      node.height,
    );
    raw_rects.insert(node.id.clone(), rect);
  }

  // 3. Recompute tight group boxes + bottom-up nested enclosure on pure semantic rects.
  let mut raw_groups: Vec<PlacedLayeredGroup> = Vec::with_capacity(active_groups.len());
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

    let member_rects: Vec<Rect> = members
      .iter()
      .filter_map(|mid| raw_rects.get(mid).copied())
      .collect();
    let base_rect = if let Some(union) = Rect::union_all(&member_rects) {
      let pad_x = 24.0;
      let pad_top = config.group_header_h + 28.0;
      let pad_bot = 20.0;
      let base_min_x = union.x - pad_x;
      let base_max_x = union.right() + pad_x;
      let title_min_w = f64::from(title_shaped.max_line_width) + 44.0;
      let extra_w = (title_min_w - (base_max_x - base_min_x)).max(0.0);
      let min_x = base_min_x - extra_w * 0.5;
      let max_x = base_max_x + extra_w * 0.5;
      let min_y = union.y - pad_top;
      let max_y = union.bottom() + pad_bot;
      Rect::new(
        dagre_rect.x.min(min_x),
        dagre_rect.y.min(min_y),
        dagre_rect.right().max(max_x) - dagre_rect.x.min(min_x),
        dagre_rect.bottom().max(max_y) - dagre_rect.y.min(min_y),
      )
    } else {
      dagre_rect
    };

    raw_groups.push(PlacedLayeredGroup {
      id: gr.id.clone(),
      title: gr.title.clone(),
      parent: gr.parent.clone(),
      tone: gr.tone,
      depth,
      rect: base_rect,
      header_rect: Rect::default(),
      title_shaped,
      member_ids: members,
    });
  }

  enclose_nested_layered_groups(&mut raw_groups, &group_map, config.group_header_h);
  if !raw_groups.is_empty() {
    let mut sep_boxes: Vec<GroupSepBox> = raw_groups
      .iter()
      .map(|g| GroupSepBox {
        id: g.id.clone(),
        parent: g.parent.clone(),
        depth: g.depth,
        rect: g.rect,
        member_ids: g.member_ids.clone(),
      })
      .collect();
    separate_groups_and_foreign_nodes(
      &mut sep_boxes,
      &mut raw_rects,
      direction,
      18.0,
      config.group_header_h + 24.0,
      18.0,
    );
    for (gr, sb) in raw_groups.iter_mut().zip(sep_boxes) {
      gr.rect = sb.rect;
    }
  }

  // 4a. Normalize pure semantic coordinates onto the base canvas.
  let has_self_loop = edges_in.iter().any(|e| e.from == e.to);
  let horizontal_flow = matches!(direction, FlowDirection::Lr | FlowDirection::Rl);
  let extra_right = if has_self_loop && !horizontal_flow {
    148.0
  } else {
    44.0
  };
  let corridor_margin = 44.0;

  let mut all_boxes: Vec<Rect> = raw_rects.values().copied().collect();
  all_boxes.extend(raw_groups.iter().map(|gr| gr.rect));
  let content_bounds =
    Rect::union_all(&all_boxes).unwrap_or_else(|| Rect::new(0.0, 0.0, 600.0, 360.0));

  let est_width = (content_bounds.w + padding * 2.0 + corridor_margin + extra_right)
    .max(760.0)
    .ceil() as u32;
  let base_canvas_w = doc.canvas.width.unwrap_or(est_width).max(est_width);
  let header_h = measure_header_height(&doc.meta, base_canvas_w, padding, theme, text_engine);
  let body_top = header_h
    + if has_self_loop && horizontal_flow {
      56.0
    } else {
      8.0
    };

  let shift_x = snap_to_grid(
    ((f64::from(base_canvas_w) - content_bounds.w - (extra_right - corridor_margin) * 0.5) * 0.5
      - content_bounds.x)
      .max(padding + corridor_margin - content_bounds.x),
  );
  let shift_y = snap_to_grid(body_top - content_bounds.y + 8.0);

  for rect in raw_rects.values_mut() {
    rect.x += shift_x;
    rect.y += shift_y;
  }
  for gr in &mut raw_groups {
    gr.rect.x += shift_x;
    gr.rect.y += shift_y;
  }

  // 4b. Apply `overrides.nodes` absolute `(x, y)` pins and `dx`/`dy` offsets directly
  //     (exact arbitrary placement) and tightly refit any group whose member(s) moved or were pinned.
  let mut moved_nodes: HashSet<String> = HashSet::new();
  let mut any_pinned = false;
  for (id, rect) in &mut raw_rects {
    if let Some(ov) = overrides.nodes.get(id) {
      let mut changed = false;
      if let Some(px) = ov.x {
        rect.x = px + ov.dx;
        any_pinned = true;
        changed = true;
      } else if ov.dx.abs() > f64::EPSILON {
        rect.x += ov.dx;
        changed = true;
      }
      if let Some(py) = ov.y {
        rect.y = py + ov.dy;
        any_pinned = true;
        changed = true;
      } else if ov.dy.abs() > f64::EPSILON {
        rect.y += ov.dy;
        changed = true;
      }
      if changed {
        moved_nodes.insert(id.clone());
      }
    }
  }
  if !moved_nodes.is_empty() && !raw_groups.is_empty() {
    for gr in &mut raw_groups {
      if gr.member_ids.iter().any(|mid| moved_nodes.contains(mid)) {
        let member_rects: Vec<Rect> = gr
          .member_ids
          .iter()
          .filter_map(|mid| raw_rects.get(mid).copied())
          .collect();
        if let Some(union) = Rect::union_all(&member_rects) {
          let pad_x = 24.0;
          let pad_top = config.group_header_h + 28.0;
          let pad_bot = 20.0;
          let min_x = union.x - pad_x;
          let min_y = union.y - pad_top;
          let max_x =
            (union.right() + pad_x).max(min_x + f64::from(gr.title_shaped.max_line_width) + 36.0);
          let max_y = union.bottom() + pad_bot;
          gr.rect = Rect::new(min_x, min_y, max_x - min_x, max_y - min_y);
        }
      }
    }
    enclose_nested_layered_groups(&mut raw_groups, &group_map, config.group_header_h);
  }

  // 4c. Uniform 4-direction canvas expansion when dragged/pinned nodes, groups, or
  //     waypoints extend beyond bounds. When nodes are pinned, derive canvas dimensions
  //     from `post_boxes` rather than discarded unpinned Dagre ranks.
  let mut post_boxes: Vec<Rect> = raw_rects.values().copied().collect();
  post_boxes.extend(raw_groups.iter().map(|gr| gr.rect));
  for ov in overrides.edges.values() {
    for wp in &ov.waypoints {
      if wp.x.is_finite() && wp.y.is_finite() {
        post_boxes.push(Rect::new(wp.x - 12.0, wp.y - 12.0, 24.0, 24.0));
      }
    }
  }
  let post_bounds = Rect::union_all(&post_boxes)
    .unwrap_or_else(|| Rect::new(padding + corridor_margin, body_top + 8.0, 400.0, 300.0));

  let safe_left = padding + corridor_margin;
  let expand_left = if post_bounds.x < safe_left {
    snap_to_grid((safe_left - post_bounds.x).ceil())
  } else {
    0.0
  };
  let (canvas_w, body_top) = if any_pinned {
    let min_pinned_w = (post_bounds.right() + expand_left + padding + extra_right).max(760.0);
    let w = doc
      .canvas
      .width
      .map(|cw| cw.max(min_pinned_w.ceil() as u32))
      .unwrap_or_else(|| min_pinned_w.ceil() as u32);
    let h = measure_header_height(&doc.meta, w, padding, theme, text_engine);
    (w, h + 8.0)
  } else {
    let needed_w = (post_bounds.right() + expand_left + padding + extra_right)
      .max(f64::from(base_canvas_w) + expand_left);
    (base_canvas_w.max(needed_w.ceil() as u32), body_top)
  };
  let safe_top = body_top + 8.0;
  let expand_top = if post_bounds.y < safe_top {
    snap_to_grid((safe_top - post_bounds.y).ceil())
  } else {
    0.0
  };

  if expand_left > 0.0 || expand_top > 0.0 {
    for rect in raw_rects.values_mut() {
      rect.x += expand_left;
      rect.y += expand_top;
    }
    for gr in &mut raw_groups {
      gr.rect.x += expand_left;
      gr.rect.y += expand_top;
    }
  }

  for gr in &mut raw_groups {
    gr.header_rect = if config.full_width_header {
      Rect::new(gr.rect.x, gr.rect.y, gr.rect.w, config.group_header_h)
    } else {
      let tab_w = (f64::from(gr.title_shaped.max_line_width) + 28.0)
        .max(96.0)
        .min(gr.rect.w);
      Rect::new(gr.rect.x, gr.rect.y, tab_w, 24.0)
    };
  }

  // 5. Route non-self edges via 8px A* orthogonal router, and self-loops via clean right loop.
  let mut obstacles: Vec<Obstacle> = nodes_in
    .iter()
    .filter_map(|n| {
      raw_rects.get(&n.id).map(|&rect| Obstacle {
        id: n.id.clone(),
        rect,
        is_container: false,
      })
    })
    .collect();
  let mut label_avoid_rects: Vec<Rect> = Vec::with_capacity(raw_groups.len());
  for gr in &raw_groups {
    let hdr_w = (f64::from(gr.title_shaped.max_line_width) + 24.0).min(gr.rect.w);
    obstacles.push(Obstacle {
      id: format!("__group_hdr:{}", gr.id),
      rect: Rect::new(gr.rect.x + 8.0, gr.rect.y + 4.0, hdr_w, 20.0),
      is_container: false,
    });
    label_avoid_rects.push(gr.header_rect);
  }

  let mut non_self_indices: Vec<usize> = Vec::new();
  let mut route_requests: Vec<RouteRequest> = Vec::new();

  for (i, edge) in edges_in.iter().enumerate() {
    if edge.from == edge.to {
      continue;
    }
    let Some(&from_rect) = raw_rects.get(&edge.from) else {
      continue;
    };
    let Some(&to_rect) = raw_rects.get(&edge.to) else {
      continue;
    };
    let key = &edge_keys[i];
    let ov = overrides.edges.get(key);
    let explicit_from_side = ov.and_then(|o| o.from_side).or(edge.from_side);
    let explicit_to_side = ov.and_then(|o| o.to_side).or(edge.to_side);
    let corridor = ov.and_then(|o| o.corridor).or(edge.corridor);
    let waypoints: Vec<Point> = ov
      .map(|o| {
        o.waypoints
          .iter()
          .filter(|wp| wp.x.is_finite() && wp.y.is_finite())
          .map(|wp| Point::new(wp.x + expand_left, wp.y + expand_top))
          .collect()
      })
      .unwrap_or_default();

    // In LR/RL layered layouts, the vertical gap between rank columns is the primary
    // inter-rank channel (the geometric dual of TB/BT's horizontal inter-rank channel).
    // Defaulting cross-column edges to Right<->Left keeps horizontal transitions off
    // Top/Bottom (where same-rank vertical hops and perpendicular self-loops live).
    let (from_side, to_side) = if horizontal_flow
      && explicit_from_side.is_none()
      && explicit_to_side.is_none()
      && corridor.is_none()
      && waypoints.is_empty()
    {
      if to_rect.x >= from_rect.right() + 8.0 {
        (Some(Side::Right), Some(Side::Left))
      } else if from_rect.x >= to_rect.right() + 8.0 {
        (Some(Side::Left), Some(Side::Right))
      } else {
        (None, None)
      }
    } else {
      (explicit_from_side, explicit_to_side)
    };

    non_self_indices.push(i);
    route_requests.push(RouteRequest {
      key: key.clone(),
      from_id: edge.from.clone(),
      to_id: edge.to.clone(),
      from_rect,
      to_rect,
      kind: edge.kind,
      from_side,
      to_side,
      corridor,
      via_rect: None,
      waypoints,
      label_size: edge_label_sizes[i],
      label_dx: ov.map_or(0.0, |o| o.label_dx),
      label_dy: ov.map_or(0.0, |o| o.label_dy),
      step: None,
    });
  }

  // Pre-compute self-loop geometry and labels BEFORE routing regular edges so:
  // 1) LR/RL flows arch self-loops cleanly perpendicular (Top/Bottom) instead of colliding
  //    with horizontal outgoing edges on Side::Right, and
  // 2) every self-loop label & loop box is registered in `label_avoid_rects` so regular edge
  //    pill labels never collide with self-loop pills.
  let mut routed_by_idx: HashMap<usize, RoutedEdge> = HashMap::with_capacity(edges_in.len());
  let mut self_loop_counts: HashMap<&str, usize> = HashMap::new();
  for (i, edge) in edges_in.iter().enumerate() {
    if edge.from != edge.to {
      continue;
    }
    let Some(&rect) = raw_rects.get(&edge.from) else {
      continue;
    };
    let count_entry = self_loop_counts.entry(edge.from.as_str()).or_insert(0);
    let idx = *count_entry;
    *count_entry += 1;

    let key = edge_keys[i].clone();
    let ov = overrides.edges.get(&key);
    let loop_out = 28.0 + (idx as f64) * 20.0;
    let label_dx = ov.map_or(0.0, |o| o.label_dx);
    let label_dy = ov.map_or(0.0, |o| o.label_dy);

    let collides_other = |probe: Rect| -> bool {
      raw_rects
        .iter()
        .any(|(nid, r)| nid != &edge.from && r.intersects_with_gap(&probe, 4.0))
        || label_avoid_rects
          .iter()
          .any(|ar| ar.intersects_with_gap(&probe, 4.0))
    };

    let (loop_side, pts, svg_path, label_rect) = if horizontal_flow {
      // Prefer Top arch (perpendicular to LR/RL); flip to Bottom if Top collides with header or peer.
      let x1 = snap_to_grid(rect.x + rect.w * 0.30);
      let x2 = snap_to_grid(rect.x + rect.w * 0.72);
      let top_y_out = snap_to_grid(rect.y - loop_out);
      let top_probe = edge_label_sizes[i].map_or(
        Rect::new(x1, top_y_out, (x2 - x1).max(16.0), rect.y - top_y_out),
        |(lw, lh)| {
          Rect::new(
            (x1 + x2) * 0.5 - lw * 0.5,
            top_y_out - lh - 6.0,
            lw,
            lh + 6.0 + (rect.y - top_y_out),
          )
        },
      );
      let use_top = top_probe.y >= header_h + 4.0 && !collides_other(top_probe);
      if use_top {
        let y_out = top_y_out;
        let pts = vec![
          Point::new(x1, rect.y),
          Point::new(x1, y_out),
          Point::new(x2, y_out),
          Point::new(x2, rect.y),
        ];
        let svg_path = format!(
          "M {:.1} {:.1} L {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} L {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} L {:.1} {:.1}",
          pts[0].x,
          pts[0].y,
          x1,
          y_out + 6.0,
          x1,
          y_out,
          x1 + 6.0,
          y_out,
          x2 - 6.0,
          y_out,
          x2,
          y_out,
          x2,
          y_out + 6.0,
          pts[3].x,
          pts[3].y,
        );
        let label_rect = edge_label_sizes[i].map(|(lw, lh)| {
          Rect::new(
            (x1 + x2) * 0.5 - lw * 0.5 + label_dx,
            y_out - lh - 6.0 + label_dy,
            lw,
            lh,
          )
        });
        (Side::Top, pts, svg_path, label_rect)
      } else {
        let y_out = snap_to_grid(rect.bottom() + loop_out);
        let pts = vec![
          Point::new(x1, rect.bottom()),
          Point::new(x1, y_out),
          Point::new(x2, y_out),
          Point::new(x2, rect.bottom()),
        ];
        let svg_path = format!(
          "M {:.1} {:.1} L {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} L {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} L {:.1} {:.1}",
          pts[0].x,
          pts[0].y,
          x1,
          y_out - 6.0,
          x1,
          y_out,
          x1 + 6.0,
          y_out,
          x2 - 6.0,
          y_out,
          x2,
          y_out,
          x2,
          y_out - 6.0,
          pts[3].x,
          pts[3].y,
        );
        let label_rect = edge_label_sizes[i].map(|(lw, lh)| {
          Rect::new(
            (x1 + x2) * 0.5 - lw * 0.5 + label_dx,
            y_out + 6.0 + label_dy,
            lw,
            lh,
          )
        });
        (Side::Bottom, pts, svg_path, label_rect)
      }
    } else {
      // TB/BT: prefer Right arch; flip to Left if Right collides with another node.
      let y1 = snap_to_grid(rect.y + rect.h * 0.30);
      let y2 = snap_to_grid(rect.y + rect.h * 0.72);
      let right_x_out = snap_to_grid(rect.right() + loop_out);
      let right_probe = edge_label_sizes[i].map_or(
        Rect::new(
          rect.right(),
          y1,
          right_x_out - rect.right(),
          (y2 - y1).max(16.0),
        ),
        |(lw, lh)| {
          Rect::new(
            rect.right(),
            ((y1 + y2) * 0.5 - lh * 0.5).min(y1),
            (right_x_out - rect.right()) + 8.0 + lw,
            lh.max(y2 - y1),
          )
        },
      );
      let use_right = !collides_other(right_probe);
      if use_right {
        let x_out = right_x_out;
        let pts = vec![
          Point::new(rect.right(), y1),
          Point::new(x_out, y1),
          Point::new(x_out, y2),
          Point::new(rect.right(), y2),
        ];
        let svg_path = format!(
          "M {:.1} {:.1} L {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} L {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} L {:.1} {:.1}",
          pts[0].x,
          pts[0].y,
          x_out - 6.0,
          y1,
          x_out,
          y1,
          x_out,
          y1 + 6.0,
          x_out,
          y2 - 6.0,
          x_out,
          y2,
          x_out - 6.0,
          y2,
          pts[3].x,
          pts[3].y,
        );
        let label_rect = edge_label_sizes[i].map(|(lw, lh)| {
          Rect::new(
            x_out + 8.0 + label_dx,
            (y1 + y2) * 0.5 - lh * 0.5 + label_dy,
            lw,
            lh,
          )
        });
        (Side::Right, pts, svg_path, label_rect)
      } else {
        let x_out = snap_to_grid(rect.x - loop_out);
        let pts = vec![
          Point::new(rect.x, y1),
          Point::new(x_out, y1),
          Point::new(x_out, y2),
          Point::new(rect.x, y2),
        ];
        let svg_path = format!(
          "M {:.1} {:.1} L {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} L {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} L {:.1} {:.1}",
          pts[0].x,
          pts[0].y,
          x_out + 6.0,
          y1,
          x_out,
          y1,
          x_out,
          y1 + 6.0,
          x_out,
          y2 - 6.0,
          x_out,
          y2,
          x_out + 6.0,
          y2,
          pts[3].x,
          pts[3].y,
        );
        let label_rect = edge_label_sizes[i].map(|(lw, lh)| {
          Rect::new(
            x_out - 8.0 - lw + label_dx,
            (y1 + y2) * 0.5 - lh * 0.5 + label_dy,
            lw,
            lh,
          )
        });
        (Side::Left, pts, svg_path, label_rect)
      }
    };

    if let Some(lr) = label_rect {
      label_avoid_rects.push(lr);
    }
    routed_by_idx.insert(
      i,
      RoutedEdge {
        key,
        from_id: edge.from.clone(),
        to_id: edge.to.clone(),
        from_side: loop_side,
        to_side: loop_side,
        points: pts,
        user_waypoints: Vec::new(),
        svg_path,
        label_rect,
        badge_center: None,
        used_fallback: false,
      },
    );
  }

  let est_h = if any_pinned {
    (post_bounds.bottom() + expand_top + padding + 40.0).ceil() as u32
  } else {
    (post_bounds.bottom() + expand_top + padding + 40.0)
      .max(content_bounds.h + body_top + padding + 40.0 + expand_top)
      .ceil() as u32
  };
  let canvas_h_hint = doc.canvas.height.unwrap_or(est_h).max(est_h);

  let routed_non_self = route_edges(&RouteInput {
    canvas_width: f64::from(canvas_w),
    canvas_height: f64::from(canvas_h_hint),
    obstacles,
    label_avoid_rects,
    edges: route_requests,
  });

  // Merge non-self routed edges and pre-computed self-loop edges back into original edge order.
  for (pos, routed) in routed_non_self.edges.into_iter().enumerate() {
    routed_by_idx.insert(non_self_indices[pos], routed);
  }

  let mut routed_edges = Vec::with_capacity(edges_in.len());
  for i in 0..edges_in.len() {
    if let Some(edge) = routed_by_idx.remove(&i) {
      routed_edges.push(edge);
    }
  }

  // Expand canvas bounds if any routed edge / self-loop pill extends rightward or downward.
  let mut max_x = f64::from(canvas_w) - padding;
  let mut max_y = body_top + 120.0;
  for r in raw_rects.values() {
    max_x = max_x.max(r.right());
    max_y = max_y.max(r.bottom());
  }
  for gr in &raw_groups {
    max_x = max_x.max(gr.rect.right());
    max_y = max_y.max(gr.rect.bottom());
  }
  for edge in &routed_edges {
    for pt in &edge.points {
      max_x = max_x.max(pt.x);
      max_y = max_y.max(pt.y);
    }
    if let Some(lr) = edge.label_rect {
      max_x = max_x.max(lr.right());
      max_y = max_y.max(lr.bottom());
    }
  }

  let final_w = doc
    .canvas
    .width
    .unwrap_or_else(|| (max_x + padding).ceil() as u32)
    .max((max_x + padding).ceil() as u32);
  let final_h = doc
    .canvas
    .height
    .unwrap_or_else(|| (max_y + padding).ceil() as u32)
    .max((max_y + padding).ceil() as u32);

  LayeredLayout {
    canvas_w: final_w,
    canvas_h: final_h,
    origin_shift_x: expand_left,
    origin_shift_y: expand_top,
    node_rects: raw_rects,
    groups: raw_groups,
    routed_edges,
  }
}

fn enclose_nested_layered_groups(
  raw_groups: &mut [PlacedLayeredGroup],
  group_map: &HashMap<&str, &LayeredGroupInput>,
  group_header_h: f64,
) {
  let max_depth = raw_groups.iter().map(|g| g.depth).max().unwrap_or(0);
  for d in (0..=max_depth).rev() {
    for i in 0..raw_groups.len() {
      if raw_groups[i].depth != d {
        continue;
      }
      let parent_id = raw_groups[i].id.clone();
      let mut child_boxes: Vec<Rect> = Vec::new();
      for other in raw_groups.iter() {
        if group_map
          .get(other.id.as_str())
          .and_then(|gr| gr.parent.as_deref())
          == Some(parent_id.as_str())
        {
          child_boxes.push(other.rect);
        }
      }
      if let Some(child_union) = Rect::union_all(&child_boxes) {
        let cur = raw_groups[i].rect;
        let min_x = cur.x.min(child_union.x - 18.0);
        let min_y = cur.y.min(child_union.y - (group_header_h + 24.0));
        let max_x = cur.right().max(child_union.right() + 18.0);
        let max_y = cur.bottom().max(child_union.bottom() + 18.0);
        raw_groups[i].rect = Rect::new(min_x, min_y, max_x - min_x, max_y - min_y);
      }
    }
  }
}

/// Lightweight group geometry snapshot shared by `flowchart` and `layered` (`class`/`er`/`state`/`c4`)
/// for post-Dagre sibling-subgraph and foreign-node separation.
pub(crate) struct GroupSepBox {
  pub id: String,
  pub parent: Option<String>,
  pub depth: usize,
  pub rect: Rect,
  pub member_ids: Vec<String>,
}

/// Bounded iterative pass that eliminates sibling-subgraph overlaps and foreign-node
/// intrusions caused by post-Dagre title width expansion or tight compound packing.
///
/// Well-separated layouts (`>= 12px` between sibling groups and `>= 8px` from foreign
/// nodes) exit on iteration 0 with zero perturbation.
pub(crate) fn separate_groups_and_foreign_nodes(
  groups: &mut [GroupSepBox],
  node_rects: &mut HashMap<String, Rect>,
  direction: FlowDirection,
  nested_pad_x: f64,
  nested_pad_top: f64,
  nested_pad_bot: f64,
) {
  if groups.is_empty() {
    return;
  }

  const GROUP_TRIGGER_GAP: f64 = 12.0;
  const GROUP_TARGET_GAP: f64 = 24.0;
  const FOREIGN_TRIGGER_GAP: f64 = 8.0;
  const FOREIGN_TARGET_GAP: f64 = 20.0;
  const PEER_NODE_TRIGGER_GAP: f64 = 12.0;
  const PEER_NODE_TARGET_GAP: f64 = 20.0;

  let horizontal_flow = matches!(direction, FlowDirection::Lr | FlowDirection::Rl);

  // Precompute descendant group indices for each group so moving a group translates
  // its entire nested subtree atomically.
  let n_groups = groups.len();
  let mut descendants: Vec<Vec<usize>> = vec![Vec::new(); n_groups];
  for (cand_idx, cand) in groups.iter().enumerate() {
    let mut cur_parent = cand.parent.as_deref();
    let mut steps = 0usize;
    while let Some(pid) = cur_parent {
      if steps > n_groups {
        break;
      }
      if let Some(p_idx) = groups.iter().position(|g| g.id == pid) {
        descendants[p_idx].push(cand_idx);
        cur_parent = groups[p_idx].parent.as_deref();
      } else {
        break;
      }
      steps += 1;
    }
  }

  let mut sorted_node_ids: Vec<String> = node_rects.keys().cloned().collect();
  sorted_node_ids.sort();

  // Order group indices deepest-first so inner siblings separate before outer parents re-enclose.
  let mut depth_order: Vec<usize> = (0..n_groups).collect();
  depth_order.sort_by(|&a, &b| {
    groups[b]
      .depth
      .cmp(&groups[a].depth)
      .then_with(|| groups[a].id.cmp(&groups[b].id))
  });

  for _iter in 0..16 {
    let mut changed = false;

    // Pass 1: Separate overlapping or cramped sibling / unrelated subgraphs.
    for pos_a in 0..depth_order.len() {
      let i = depth_order[pos_a];
      for &j in &depth_order[(pos_a + 1)..] {
        if descendants[i].contains(&j) || descendants[j].contains(&i) {
          continue;
        }
        let a = groups[i].rect;
        let b = groups[j].rect;
        if !a.intersects_with_gap(&b, GROUP_TRIGGER_GAP) {
          continue;
        }

        let overlap_x = a.right().min(b.right()) - a.x.max(b.x);
        let overlap_y = a.bottom().min(b.bottom()) - a.y.max(b.y);
        let vert_aligned = (a.center_y() - b.center_y()).abs() < a.h.min(b.h) * 0.55;
        let horiz_aligned = (a.center_x() - b.center_x()).abs() < a.w.min(b.w) * 0.55;

        let separate_x = if !horizontal_flow && vert_aligned {
          true
        } else if horizontal_flow && horiz_aligned {
          false
        } else {
          overlap_x < overlap_y || ((overlap_x - overlap_y).abs() < 1.0 && !horizontal_flow)
        };

        if separate_x {
          let a_first = (a.center_x(), a.x, groups[i].id.as_str())
            <= (b.center_x(), b.x, groups[j].id.as_str());
          let (left_idx, right_idx) = if a_first { (i, j) } else { (j, i) };
          let raw_dx = groups[left_idx].rect.right() + GROUP_TARGET_GAP - groups[right_idx].rect.x;
          let dx = snap_to_grid(raw_dx.ceil()).max(8.0);
          shift_group_subtree(groups, &descendants, node_rects, right_idx, dx, 0.0);
        } else {
          let a_first = (a.center_y(), a.y, groups[i].id.as_str())
            <= (b.center_y(), b.y, groups[j].id.as_str());
          let (top_idx, bot_idx) = if a_first { (i, j) } else { (j, i) };
          let raw_dy = groups[top_idx].rect.bottom() + GROUP_TARGET_GAP - groups[bot_idx].rect.y;
          let dy = snap_to_grid(raw_dy.ceil()).max(8.0);
          shift_group_subtree(groups, &descendants, node_rects, bot_idx, 0.0, dy);
        }

        enclose_sep_groups(
          groups,
          node_rects,
          nested_pad_x,
          nested_pad_top,
          nested_pad_bot,
        );
        changed = true;
      }
    }

    // Pass 2: Push foreign nodes (not belonging to the group) out of any intruded group box.
    let mut moved_foreign: Vec<String> = Vec::new();
    for &g_idx in &depth_order {
      let g_rect = groups[g_idx].rect;
      for nid in &sorted_node_ids {
        if groups[g_idx].member_ids.iter().any(|m| m == nid) {
          continue;
        }
        let Some(&n_rect) = node_rects.get(nid) else {
          continue;
        };
        if !g_rect.intersects_with_gap(&n_rect, FOREIGN_TRIGGER_GAP) {
          continue;
        }

        // Choose the shortest cardinal escape vector out of the intruded group.
        let left_dx = (g_rect.x - FOREIGN_TARGET_GAP) - n_rect.right();
        let right_dx = (g_rect.right() + FOREIGN_TARGET_GAP) - n_rect.x;
        let up_dy = (g_rect.y - FOREIGN_TARGET_GAP) - n_rect.bottom();
        let down_dy = (g_rect.bottom() + FOREIGN_TARGET_GAP) - n_rect.y;

        let candidates = [
          (snap_outward(left_dx), 0.0),
          (snap_outward(right_dx), 0.0),
          (0.0, snap_outward(up_dy)),
          (0.0, snap_outward(down_dy)),
        ];
        let (dx, dy) = candidates
          .into_iter()
          .min_by(|a, b| {
            let ma = a.0.abs() + a.1.abs();
            let mb = b.0.abs() + b.1.abs();
            ma.total_cmp(&mb)
          })
          .unwrap_or((0.0, 8.0));

        if let Some(r) = node_rects.get_mut(nid) {
          r.x += dx;
          r.y += dy;
          moved_foreign.push(nid.clone());
          changed = true;
        }
      }
    }

    // Pass 3: Ensure any foreign node nudged in Pass 2 does not collide with another node.
    for moved_id in &moved_foreign {
      for other_id in &sorted_node_ids {
        if moved_id == other_id {
          continue;
        }
        let (Some(&mr), Some(&or)) = (node_rects.get(moved_id), node_rects.get(other_id)) else {
          continue;
        };
        if !mr.intersects_with_gap(&or, PEER_NODE_TRIGGER_GAP) {
          continue;
        }
        let left_dx = (or.x - PEER_NODE_TARGET_GAP) - mr.right();
        let right_dx = (or.right() + PEER_NODE_TARGET_GAP) - mr.x;
        let up_dy = (or.y - PEER_NODE_TARGET_GAP) - mr.bottom();
        let down_dy = (or.bottom() + PEER_NODE_TARGET_GAP) - mr.y;
        let (dx, dy) = [
          (snap_outward(left_dx), 0.0),
          (snap_outward(right_dx), 0.0),
          (0.0, snap_outward(up_dy)),
          (0.0, snap_outward(down_dy)),
        ]
        .into_iter()
        .min_by(|a, b| (a.0.abs() + a.1.abs()).total_cmp(&(b.0.abs() + b.1.abs())))
        .unwrap_or((0.0, 8.0));

        if let Some(r) = node_rects.get_mut(moved_id) {
          r.x += dx;
          r.y += dy;
          changed = true;
        }
      }
    }

    if !moved_foreign.is_empty() {
      enclose_sep_groups(
        groups,
        node_rects,
        nested_pad_x,
        nested_pad_top,
        nested_pad_bot,
      );
    }

    if !changed {
      break;
    }
  }
}

fn snap_outward(delta: f64) -> f64 {
  if delta >= 0.0 {
    snap_to_grid(delta.ceil()).max(8.0)
  } else {
    -snap_to_grid((-delta).ceil()).max(8.0)
  }
}

fn shift_group_subtree(
  groups: &mut [GroupSepBox],
  descendants: &[Vec<usize>],
  node_rects: &mut HashMap<String, Rect>,
  root_idx: usize,
  dx: f64,
  dy: f64,
) {
  groups[root_idx].rect.x += dx;
  groups[root_idx].rect.y += dy;
  for &child_idx in &descendants[root_idx] {
    groups[child_idx].rect.x += dx;
    groups[child_idx].rect.y += dy;
  }
  for mid in &groups[root_idx].member_ids {
    if let Some(r) = node_rects.get_mut(mid) {
      r.x += dx;
      r.y += dy;
    }
  }
}

fn enclose_sep_groups(
  groups: &mut [GroupSepBox],
  node_rects: &HashMap<String, Rect>,
  pad_x: f64,
  pad_top: f64,
  pad_bot: f64,
) {
  let max_depth = groups.iter().map(|g| g.depth).max().unwrap_or(0);
  for d in (0..=max_depth).rev() {
    let child_bounds: Vec<(String, Rect)> = groups
      .iter()
      .filter(|g| g.depth == d + 1)
      .filter_map(|g| g.parent.clone().map(|p| (p, g.rect)))
      .collect();
    for pg in groups.iter_mut().filter(|g| g.depth == d) {
      for mid in &pg.member_ids {
        if let Some(&mr) = node_rects.get(mid) {
          let nx = pg.rect.x.min(mr.x - pad_x);
          let ny = pg.rect.y.min(mr.y - pad_top);
          let nr = pg.rect.right().max(mr.right() + pad_x);
          let nb = pg.rect.bottom().max(mr.bottom() + pad_bot);
          pg.rect = Rect::new(nx, ny, nr - nx, nb - ny);
        }
      }
      for (pid, crect) in &child_bounds {
        if pid == &pg.id {
          let nx = pg.rect.x.min(crect.x - pad_x);
          let ny = pg.rect.y.min(crect.y - pad_top);
          let nr = pg.rect.right().max(crect.right() + pad_x);
          let nb = pg.rect.bottom().max(crect.bottom() + pad_bot);
          pg.rect = Rect::new(nx, ny, nr - nx, nb - ny);
        }
      }
    }
  }
}

/// Assembles a standard [`LintScene`] from a [`LayeredLayout`] and renderer-measured text checks.
#[must_use]
pub fn build_layered_lint_scene(
  layout: &LayeredLayout,
  node_ids_in_order: &[String],
  text_checks: Vec<TextBoxCheck>,
) -> LintScene {
  let mut nodes = Vec::with_capacity(node_ids_in_order.len());
  for id in node_ids_in_order {
    if let Some(&rect) = layout.node_rects.get(id) {
      nodes.push(LintNode {
        id: id.clone(),
        rect,
        is_container: false,
        encloses: Vec::new(),
      });
    }
  }

  let groups = layout
    .groups
    .iter()
    .map(|gr| LintGroup {
      id: gr.id.clone(),
      rect: gr.rect,
      header_rect: Some(gr.header_rect),
      parent: gr.parent.clone(),
      member_ids: gr.member_ids.clone(),
    })
    .collect();

  let mut edges = Vec::with_capacity(layout.routed_edges.len());
  let mut labels = Vec::new();
  for re in &layout.routed_edges {
    edges.push(LintEdge {
      key: re.key.clone(),
      from_id: re.from_id.clone(),
      to_id: re.to_id.clone(),
      points: re.points.clone(),
      used_fallback: re.used_fallback,
      allow_pass_through: Vec::new(),
    });
    if let Some(lr) = re.label_rect {
      labels.push(LintLabel {
        target_id: re.key.clone(),
        rect: lr,
      });
    }
  }

  LintScene {
    canvas_width: layout.canvas_w,
    canvas_height: layout.canvas_h,
    origin_shift_x: layout.origin_shift_x,
    origin_shift_y: layout.origin_shift_y,
    nodes,
    groups,
    edges,
    labels,
    text_checks,
  }
}

fn compute_group_depths<'a>(
  groups: &'a [LayeredGroupInput],
  map: &HashMap<&'a str, &'a LayeredGroupInput>,
) -> HashMap<&'a str, usize> {
  let mut depths = HashMap::new();
  for gr in groups {
    let mut depth = 0usize;
    let mut cur = gr.parent.as_deref();
    let mut visited = HashSet::new();
    visited.insert(gr.id.as_str());
    while let Some(pid) = cur {
      if !visited.insert(pid) {
        break;
      }
      depth += 1;
      cur = map.get(pid).and_then(|p| p.parent.as_deref());
    }
    depths.insert(gr.id.as_str(), depth);
  }
  depths
}
