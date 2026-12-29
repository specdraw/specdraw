//! 8px-grid A* orthogonal obstacle-avoiding router, port spreading, rounded corners,
//! line-jump bridges, and collision-free pill label placement.

mod bus;
mod grid;
mod svg_labels;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use crate::geometry::{Point, Rect};
use crate::ir::{Corridor, EdgeKind, Side};

use self::bus::{BusDirection, BusGroup, discover_valid_buses, route_bus_group};
use self::grid::{AStarScratch, Grid, route_single, route_via_waypoints};
use self::svg_labels::{
  build_svg_orthogonal_path, compute_line_jumps, place_pill_label, polyline_bbox,
};

/// Solid or container box known to the router.
#[derive(Debug, Clone)]
pub struct Obstacle {
  pub id: String,
  pub rect: Rect,
  /// Container / subgraph frames do not block edges entering or exiting them.
  pub is_container: bool,
}

/// Single edge routing request.
#[derive(Debug, Clone)]
pub struct RouteRequest {
  pub key: String,
  pub from_id: String,
  pub to_id: String,
  pub from_rect: Rect,
  pub to_rect: Rect,
  pub kind: EdgeKind,
  pub from_side: Option<Side>,
  pub to_side: Option<Side>,
  pub corridor: Option<Corridor>,
  pub via_rect: Option<Rect>,
  /// Optional explicit intermediate bend points (post-expansion canvas coordinates).
  pub waypoints: Vec<Point>,
  pub label_size: Option<(f64, f64)>,
  pub label_dx: f64,
  pub label_dy: f64,
  pub step: Option<u8>,
}

/// Full input batch to the orthogonal router.
#[derive(Debug, Clone)]
pub struct RouteInput {
  pub canvas_width: f64,
  pub canvas_height: f64,
  pub obstacles: Vec<Obstacle>,
  /// Extra rectangles (such as full-width group/composite-state header bars) that
  /// pill labels must avoid even when edges are allowed to cross them.
  pub label_avoid_rects: Vec<Rect>,
  pub edges: Vec<RouteRequest>,
}

/// Routed orthogonal path, SVG path `d` with rounded corners & jump bridges, and label placement.
#[derive(Debug, Clone)]
pub struct RoutedEdge {
  pub key: String,
  pub from_id: String,
  pub to_id: String,
  pub from_side: Side,
  pub to_side: Side,
  pub points: Vec<Point>,
  /// Explicit user waypoints echoed back in post-expansion SVG coordinates for interactive handles.
  pub user_waypoints: Vec<Point>,
  pub svg_path: String,
  pub label_rect: Option<Rect>,
  pub badge_center: Option<Point>,
  pub used_fallback: bool,
}

/// Aggregated routing output for an entire diagram.
#[derive(Debug, Clone)]
pub struct RoutingOutput {
  pub edges: Vec<RoutedEdge>,
  #[cfg_attr(not(test), allow(dead_code))]
  pub crossings: usize,
}

pub(super) const GRID_MARGIN_CELLS: i32 = 4;
pub(super) const PORT_STUB_PX: f64 = 16.0;
pub(super) const CORNER_RADIUS: f64 = 8.0;
pub(super) const JUMP_RADIUS: f64 = 5.0;
/// Maximum total cells allocated for A* obstacle grid (2M cells = 10M directional states).
pub(super) const MAX_GRID_CELLS: usize = 2_000_000;
/// Maximum finite coordinate span (in SVG px) before disabling A* grid allocation safely.
pub(super) const MAX_GRID_SPAN_PX: f64 = 200_000.0;

/// Routes all edges in `input` with port spreading, orthogonal bus/trunk bundling for
/// high-fan-out/fan-in hubs, 8px A* obstacle avoidance, rounded corners, line-jump
/// bridges, and collision-free pill labels.
#[must_use]
pub fn route_edges(input: &RouteInput) -> RoutingOutput {
  route_edges_impl(input, true)
}

fn route_edges_impl(input: &RouteInput, enable_bus: bool) -> RoutingOutput {
  if input.edges.is_empty() {
    return RoutingOutput {
      edges: Vec::new(),
      crossings: 0,
    };
  }

  // 1. Resolve attachment sides for every edge.
  let sides: Vec<(Side, Side)> = input.edges.iter().map(choose_sides).collect();

  // 2. Identify obstacle-free orthogonal bus groups (fan-out / fan-in >= 3 same-kind edges)
  //    and allocate ports treating each validated bus as a single hub trunk slot.
  let buses = if enable_bus {
    discover_valid_buses(&input.edges, &sides, &input.obstacles)
  } else {
    Vec::new()
  };
  let (from_ports, to_ports) = allocate_ports_with_buses(&input.edges, &sides, &buses);

  // 3. Determine deterministic routing order: main hot-path edges first, then shorter edges.
  let mut order: Vec<usize> = (0..input.edges.len()).collect();
  order.sort_by(|&a, &b| {
    let ea = &input.edges[a];
    let eb = &input.edges[b];
    let rank_a = edge_priority(ea.kind);
    let rank_b = edge_priority(eb.kind);
    let dist_a = from_ports[a].manhattan(to_ports[a]);
    let dist_b = from_ports[b].manhattan(to_ports[b]);
    rank_a
      .cmp(&rank_b)
      .then_with(|| dist_a.total_cmp(&dist_b))
      .then_with(|| a.cmp(&b))
  });

  // 4. Route validated orthogonal buses first so their shared trunks anchor clean channels,
  //    then route all remaining edges on the 8px obstacle grid.
  let mut grid = Grid::new(
    input.canvas_width,
    input.canvas_height,
    &input.obstacles,
    &input.edges,
  );
  let mut scratch = AStarScratch::new();
  let mut routed_points: Vec<Vec<Point>> = vec![Vec::new(); input.edges.len()];
  let mut poly_bboxes: Vec<Rect> = vec![Rect::default(); input.edges.len()];
  let mut routed_bboxes: Vec<(usize, Rect)> = Vec::with_capacity(input.edges.len());
  let mut fallbacks: Vec<bool> = vec![false; input.edges.len()];
  let mut bus_routed: Vec<bool> = vec![false; input.edges.len()];

  for bus in &buses {
    if let Some(member_paths) = route_bus_group(
      bus,
      &input.edges,
      &from_ports,
      &to_ports,
      &input.obstacles,
      &routed_points,
      &routed_bboxes,
    ) {
      for (edge_idx, pts) in member_paths {
        grid.record_path(&pts);
        let bb = polyline_bbox(&pts);
        routed_points[edge_idx] = pts;
        poly_bboxes[edge_idx] = bb;
        routed_bboxes.push((edge_idx, bb));
        bus_routed[edge_idx] = true;
      }
    }
  }

  for &idx in &order {
    if bus_routed[idx] {
      continue;
    }
    let req = &input.edges[idx];
    let (fs, ts) = sides[idx];
    let p_start = from_ports[idx];
    let p_end = to_ports[idx];

    let (pts, used_fb) = if !req.waypoints.is_empty() {
      route_via_waypoints(
        &grid,
        &mut scratch,
        p_start,
        fs,
        p_end,
        ts,
        &req.waypoints,
        req.from_rect,
        req.to_rect,
        req.corridor,
        &input.obstacles,
        &routed_points,
        &routed_bboxes,
        &req.from_id,
        &req.to_id,
      )
    } else if let Some(via_rect) = req.via_rect {
      let via_in = via_rect.center();
      let (seg1, fb1) = route_single(
        &grid,
        &mut scratch,
        p_start,
        fs,
        via_in,
        opposite_side(fs),
        req.from_rect,
        via_rect,
        req.corridor,
        &input.obstacles,
        &routed_points,
        &routed_bboxes,
        &req.from_id,
        &req.to_id,
      );
      let (seg2, fb2) = route_single(
        &grid,
        &mut scratch,
        via_in,
        ts,
        p_end,
        ts,
        via_rect,
        req.to_rect,
        req.corridor,
        &input.obstacles,
        &routed_points,
        &routed_bboxes,
        &req.from_id,
        &req.to_id,
      );
      let mut merged = seg1;
      merged.extend(seg2.into_iter().skip(1));
      (simplify_polyline(&merged), fb1 || fb2)
    } else {
      route_single(
        &grid,
        &mut scratch,
        p_start,
        fs,
        p_end,
        ts,
        req.from_rect,
        req.to_rect,
        req.corridor,
        &input.obstacles,
        &routed_points,
        &routed_bboxes,
        &req.from_id,
        &req.to_id,
      )
    };

    grid.record_path(&pts);
    let bb = polyline_bbox(&pts);
    routed_points[idx] = pts;
    poly_bboxes[idx] = bb;
    routed_bboxes.push((idx, bb));
    fallbacks[idx] = used_fb;
  }

  // 5. Compute exact orthogonal crossings for jump bridges using recorded polyline bounding boxes.
  let (jumps_per_edge, crossings) = compute_line_jumps(&routed_points, &poly_bboxes);

  // 6. Place collision-free pill labels and step badges.
  let mut placed_labels: Vec<Rect> = Vec::new();
  let mut label_rects: Vec<Option<Rect>> = vec![None; input.edges.len()];
  let mut badge_centers: Vec<Option<Point>> = vec![None; input.edges.len()];

  for &idx in &order {
    let req = &input.edges[idx];
    let pts = &routed_points[idx];
    if let Some((lw, lh)) = req.label_size {
      let base = place_pill_label(
        pts,
        poly_bboxes[idx],
        lw,
        lh,
        input.canvas_width,
        input.canvas_height,
        &input.obstacles,
        &input.label_avoid_rects,
        &placed_labels,
        &routed_points,
        &poly_bboxes,
        idx,
      );
      let shifted = Rect::new(base.x + req.label_dx, base.y + req.label_dy, base.w, base.h);
      placed_labels.push(shifted);
      label_rects[idx] = Some(shifted);
      if req.step.is_some() {
        // Place step badge integrated cleanly at the left edge of the pill label.
        badge_centers[idx] = Some(Point::new(shifted.x + 11.0, shifted.center_y()));
      }
    } else if req.step.is_some() {
      let base = place_pill_label(
        pts,
        poly_bboxes[idx],
        20.0,
        20.0,
        input.canvas_width,
        input.canvas_height,
        &input.obstacles,
        &input.label_avoid_rects,
        &placed_labels,
        &routed_points,
        &poly_bboxes,
        idx,
      );
      let shifted = Rect::new(base.x + req.label_dx, base.y + req.label_dy, base.w, base.h);
      placed_labels.push(shifted);
      badge_centers[idx] = Some(shifted.center());
    }
  }

  // 7. Build final SVG paths with rounded corners and line-jump arcs.
  let mut edges = Vec::with_capacity(input.edges.len());
  for (idx, req) in input.edges.iter().enumerate() {
    let pts = &routed_points[idx];
    let svg_path = build_svg_orthogonal_path(pts, &jumps_per_edge[idx]);
    edges.push(RoutedEdge {
      key: req.key.clone(),
      from_id: req.from_id.clone(),
      to_id: req.to_id.clone(),
      from_side: sides[idx].0,
      to_side: sides[idx].1,
      points: pts.clone(),
      user_waypoints: req.waypoints.clone(),
      svg_path,
      label_rect: label_rects[idx],
      badge_center: badge_centers[idx],
      used_fallback: fallbacks[idx],
    });
  }

  RoutingOutput { edges, crossings }
}

pub(super) const fn edge_priority(kind: EdgeKind) -> u8 {
  match kind {
    EdgeKind::Main => 0,
    EdgeKind::Normal => 1,
    EdgeKind::Error => 2,
    EdgeKind::Dashed => 3,
  }
}

pub(super) const fn opposite_side(side: Side) -> Side {
  match side {
    Side::Top => Side::Bottom,
    Side::Bottom => Side::Top,
    Side::Left => Side::Right,
    Side::Right => Side::Left,
  }
}

fn side_toward_point(rect: Rect, target: Point) -> Side {
  let c = rect.center();
  let dx = target.x - c.x;
  let dy = target.y - c.y;
  let norm_x = dx.abs() / (rect.w * 0.5).max(1.0);
  let norm_y = dy.abs() / (rect.h * 0.5).max(1.0);
  if norm_y >= norm_x {
    if dy >= 0.0 { Side::Bottom } else { Side::Top }
  } else if dx >= 0.0 {
    Side::Right
  } else {
    Side::Left
  }
}

fn choose_sides(req: &RouteRequest) -> (Side, Side) {
  let (auto_from, auto_to) = if req.from_id == req.to_id {
    (Side::Right, Side::Top)
  } else if let Some(corridor) = req.corridor {
    match corridor {
      Corridor::Left => (Side::Left, Side::Left),
      Corridor::Right => (Side::Right, Side::Right),
      Corridor::Top => (Side::Top, Side::Top),
      Corridor::Bottom => (Side::Bottom, Side::Bottom),
    }
  } else if let (Some(&first_wp), Some(&last_wp)) = (req.waypoints.first(), req.waypoints.last()) {
    (
      side_toward_point(req.from_rect, first_wp),
      side_toward_point(req.to_rect, last_wp),
    )
  } else {
    let fc = req.from_rect.center();
    let tc = req.to_rect.center();
    let dx = tc.x - fc.x;
    let dy = tc.y - fc.y;
    let vert_threshold = (req.from_rect.h + req.to_rect.h) * 0.45;
    if dy.abs() >= vert_threshold {
      if dy > 0.0 {
        (Side::Bottom, Side::Top)
      } else {
        (Side::Top, Side::Bottom)
      }
    } else if dx >= 0.0 {
      (Side::Right, Side::Left)
    } else {
      (Side::Left, Side::Right)
    }
  };

  (
    req.from_side.unwrap_or(auto_from),
    req.to_side.unwrap_or(auto_to),
  )
}

pub(super) fn port_sort_key(anchor: Point, side: Side, peer: Point) -> f64 {
  let dx = peer.x - anchor.x;
  let dy = peer.y - anchor.y;
  let (tangent, outward) = match side {
    Side::Bottom => (dx, dy),
    Side::Top => (dx, -dy),
    Side::Right => (dy, dx),
    Side::Left => (dy, -dx),
  };
  if outward > 0.5 {
    // Forward half-plane (-PI/2..+PI/2): exact planar radial sweep around the side's outward normal.
    tangent.atan2(outward)
  } else if tangent < -0.5 {
    // Wrap-around on the negative corner: closer peers hug the outer corner to avoid nested crossings.
    -std::f64::consts::FRAC_PI_2 - 1.0 / (1.0 + tangent.abs() + outward.abs())
  } else if tangent > 0.5 {
    // Wrap-around on the positive corner: closer peers hug the outer corner last.
    std::f64::consts::FRAC_PI_2 + 1.0 / (1.0 + tangent.abs() + outward.abs())
  } else {
    0.0
  }
}

#[derive(Debug, Clone)]
struct PortSlotItem {
  /// Edge indices sharing this single logical port slot (`len == 1` for regular edges,
  /// `len >= 3` for a merged orthogonal bus hub trunk).
  edge_indices: Vec<usize>,
  is_from: bool,
  sort_coord: f64,
}

fn allocate_ports_with_buses(
  edges: &[RouteRequest],
  sides: &[(Side, Side)],
  buses: &[BusGroup],
) -> (Vec<Point>, Vec<Point>) {
  // Map `(edge_idx, is_from)` -> bus index for edges whose hub-side attachment merges into one trunk slot.
  let mut hub_bus_of: HashMap<(usize, bool), usize> = HashMap::new();
  for (bus_idx, bus) in buses.iter().enumerate() {
    let hub_is_from = bus.direction == BusDirection::FanOut;
    for &edge_idx in &bus.edge_indices {
      hub_bus_of.insert((edge_idx, hub_is_from), bus_idx);
    }
  }

  let mut slots: HashMap<(&str, Side), Vec<PortSlotItem>> = HashMap::new();
  let mut bus_sort_keys: HashMap<usize, Vec<f64>> = HashMap::new();

  for (idx, req) in edges.iter().enumerate() {
    let (fs, ts) = sides[idx];
    let from_target = req
      .waypoints
      .first()
      .copied()
      .unwrap_or_else(|| req.to_rect.center());
    let to_target = req
      .waypoints
      .last()
      .copied()
      .unwrap_or_else(|| req.from_rect.center());

    let from_anchor = req.from_rect.side_point(fs, 0.5);
    let to_anchor = req.to_rect.side_point(ts, 0.5);
    let from_sort = port_sort_key(from_anchor, fs, from_target);
    let to_sort = port_sort_key(to_anchor, ts, to_target);

    if let Some(&bus_idx) = hub_bus_of.get(&(idx, true)) {
      bus_sort_keys.entry(bus_idx).or_default().push(from_sort);
    } else {
      slots
        .entry((&req.from_id, fs))
        .or_default()
        .push(PortSlotItem {
          edge_indices: vec![idx],
          is_from: true,
          sort_coord: from_sort,
        });
    }

    if let Some(&bus_idx) = hub_bus_of.get(&(idx, false)) {
      bus_sort_keys.entry(bus_idx).or_default().push(to_sort);
    } else {
      slots
        .entry((&req.to_id, ts))
        .or_default()
        .push(PortSlotItem {
          edge_indices: vec![idx],
          is_from: false,
          sort_coord: to_sort,
        });
    }
  }

  // Insert one consolidated trunk slot per validated bus using the median peer sort coordinate.
  for (bus_idx, bus) in buses.iter().enumerate() {
    let Some(&first_idx) = bus.edge_indices.first() else {
      continue;
    };
    let mut keys = bus_sort_keys.remove(&bus_idx).unwrap_or_default();
    keys.sort_by(f64::total_cmp);
    let median_key = if keys.is_empty() {
      0.0
    } else {
      keys[keys.len() / 2]
    };
    let hub_is_from = bus.direction == BusDirection::FanOut;
    let hub_id_ref = if hub_is_from {
      edges[first_idx].from_id.as_str()
    } else {
      edges[first_idx].to_id.as_str()
    };
    slots
      .entry((hub_id_ref, bus.hub_side))
      .or_default()
      .push(PortSlotItem {
        edge_indices: bus.edge_indices.clone(),
        is_from: hub_is_from,
        sort_coord: median_key,
      });
  }

  let mut from_ports = vec![Point::default(); edges.len()];
  let mut to_ports = vec![Point::default(); edges.len()];

  for ((_, side), mut items) in slots {
    items.sort_by(|a, b| {
      a.sort_coord
        .total_cmp(&b.sort_coord)
        .then_with(|| a.edge_indices.first().cmp(&b.edge_indices.first()))
        .then_with(|| a.is_from.cmp(&b.is_from))
    });

    let count = items.len();
    for (rank, item) in items.iter().enumerate() {
      let t = if count == 1 {
        0.5
      } else {
        0.18 + (rank as f64) * 0.64 / ((count - 1) as f64)
      };
      let Some(&first_idx) = item.edge_indices.first() else {
        continue;
      };
      let req = &edges[first_idx];
      let rect = if item.is_from {
        req.from_rect
      } else {
        req.to_rect
      };
      let pt = rect.side_point(side, t);
      for &edge_idx in &item.edge_indices {
        if item.is_from {
          from_ports[edge_idx] = pt;
        } else {
          to_ports[edge_idx] = pt;
        }
      }
    }
  }

  (from_ports, to_ports)
}

pub(super) fn stub_point(port: Point, side: Side, dist: f64) -> Point {
  match side {
    Side::Top => Point::new(port.x, port.y - dist),
    Side::Bottom => Point::new(port.x, port.y + dist),
    Side::Left => Point::new(port.x - dist, port.y),
    Side::Right => Point::new(port.x + dist, port.y),
  }
}

/// Removes duplicate and collinear intermediate points from an orthogonal polyline.
#[must_use]
pub fn simplify_polyline(points: &[Point]) -> Vec<Point> {
  let mut dedup: Vec<Point> = Vec::with_capacity(points.len());
  for &p in points {
    if let Some(&last) = dedup.last()
      && last.distance(p) < 0.25
    {
      continue;
    }
    dedup.push(p);
  }
  if dedup.len() <= 2 {
    return dedup;
  }

  let mut out = Vec::with_capacity(dedup.len());
  out.push(dedup[0]);
  for i in 1..dedup.len() - 1 {
    let prev = out[out.len() - 1];
    let curr = dedup[i];
    let next = dedup[i + 1];
    let same_x = (prev.x - curr.x).abs() < 0.5 && (curr.x - next.x).abs() < 0.5;
    let same_y = (prev.y - curr.y).abs() < 0.5 && (curr.y - next.y).abs() < 0.5;
    if !(same_x || same_y) {
      out.push(curr);
    }
  }
  if let Some(&last) = dedup.last() {
    out.push(last);
  }
  out
}
