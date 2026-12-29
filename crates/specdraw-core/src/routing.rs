//! 8px-grid A* orthogonal obstacle-avoiding router, port spreading, rounded corners,
//! line-jump bridges, and collision-free pill label placement.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

use crate::geometry::{
  GRID_STEP, Point, Rect, proper_orthogonal_crossing, segment_intersects_rect_interior,
};
use crate::ir::{Corridor, EdgeKind, Side};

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

/// Placed pill label (and/or step badge) rectangle for an edge.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedLabel {
  pub edge_key: String,
  pub rect: Rect,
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
  pub crossings: usize,
}

const GRID_MARGIN_CELLS: i32 = 4;
const PORT_STUB_PX: f64 = 16.0;
const CORNER_RADIUS: f64 = 8.0;
const JUMP_RADIUS: f64 = 5.0;
/// Maximum total cells allocated for A* obstacle grid (2M cells = 10M directional states).
const MAX_GRID_CELLS: usize = 2_000_000;
/// Maximum finite coordinate span (in SVG px) before disabling A* grid allocation safely.
const MAX_GRID_SPAN_PX: f64 = 200_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AStarState {
  f_cost: i32,
  g_cost: i32,
  gx: i32,
  gy: i32,
  dir: u8, // 0=R, 1=L, 2=D, 3=U, 4=start
}

impl Ord for AStarState {
  fn cmp(&self, other: &Self) -> Ordering {
    // Min-heap by f_cost, tie-break by smaller h_cost (larger g_cost), then coords for determinism.
    other
      .f_cost
      .cmp(&self.f_cost)
      .then_with(|| self.g_cost.cmp(&other.g_cost))
      .then_with(|| other.gx.cmp(&self.gx))
      .then_with(|| other.gy.cmp(&self.gy))
      .then_with(|| other.dir.cmp(&self.dir))
  }
}

impl PartialOrd for AStarState {
  fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
    Some(self.cmp(other))
  }
}

struct AStarScratch {
  generation: u16,
  seen_gen: Vec<u16>,
  best_g: Vec<i32>,
  came_from: Vec<u32>,
  heap: BinaryHeap<AStarState>,
}

impl AStarScratch {
  fn new() -> Self {
    Self {
      generation: 0,
      seen_gen: Vec::new(),
      best_g: Vec::new(),
      came_from: Vec::new(),
      heap: BinaryHeap::new(),
    }
  }

  /// Prepares reusable search buffers for `total_states` directional states and
  /// advances the generation counter in O(1) without per-edge heap churn.
  fn begin(&mut self, total_states: usize) -> u16 {
    if self.seen_gen.len() < total_states {
      self.seen_gen.resize(total_states, 0);
      self.best_g.resize(total_states, 0);
      self.came_from.resize(total_states, 0);
      self.generation = 0;
    }
    self.heap.clear();
    if self.generation == u16::MAX {
      self.seen_gen.fill(0);
      self.generation = 1;
    } else {
      self.generation += 1;
    }
    self.generation
  }
}

struct Grid {
  min_x: f64,
  min_y: f64,
  canvas_w: f64,
  canvas_h: f64,
  step: f64,
  cols: i32,
  rows: i32,
  disabled: bool,
  /// 0 = free, 1 = soft clearance near node, 2 = hard obstacle interior.
  base_cells: Vec<u8>,
  /// Tracks routed segment occupancy per axis to spread parallel edges & discourage crossings.
  used_h: Vec<u8>,
  used_v: Vec<u8>,
}

impl Grid {
  fn disabled() -> Self {
    Self {
      min_x: 0.0,
      min_y: 0.0,
      canvas_w: 0.0,
      canvas_h: 0.0,
      step: GRID_STEP,
      cols: 0,
      rows: 0,
      disabled: true,
      base_cells: Vec::new(),
      used_h: Vec::new(),
      used_v: Vec::new(),
    }
  }

  fn new(canvas_w: f64, canvas_h: f64, obstacles: &[Obstacle], edges: &[RouteRequest]) -> Self {
    if !canvas_w.is_finite() || !canvas_h.is_finite() || canvas_w < 0.0 || canvas_h < 0.0 {
      return Self::disabled();
    }

    let margin_px = f64::from(GRID_MARGIN_CELLS) * GRID_STEP;
    let mut min_x = -margin_px;
    let mut min_y = -margin_px;
    let mut max_x = canvas_w + margin_px;
    let mut max_y = canvas_h + margin_px;
    for req in edges {
      for wp in &req.waypoints {
        if wp.x.is_finite() && wp.y.is_finite() {
          min_x = min_x.min(wp.x - margin_px);
          min_y = min_y.min(wp.y - margin_px);
          max_x = max_x.max(wp.x + margin_px);
          max_y = max_y.max(wp.y + margin_px);
        }
      }
    }

    let span_x = max_x - min_x;
    let span_y = max_y - min_y;
    if !span_x.is_finite()
      || !span_y.is_finite()
      || span_x <= 0.0
      || span_y <= 0.0
      || span_x > MAX_GRID_SPAN_PX
      || span_y > MAX_GRID_SPAN_PX
    {
      return Self::disabled();
    }

    let mut step = GRID_STEP;
    let mut cols_u64 = (span_x / step).ceil() as u64 + 1;
    let mut rows_u64 = (span_y / step).ceil() as u64 + 1;
    let raw_cells = cols_u64.saturating_mul(rows_u64);
    if raw_cells > MAX_GRID_CELLS as u64 {
      let scale = ((raw_cells as f64) / (MAX_GRID_CELLS as f64))
        .sqrt()
        .ceil()
        .max(2.0);
      step = GRID_STEP * scale;
      cols_u64 = (span_x / step).ceil() as u64 + 1;
      rows_u64 = (span_y / step).ceil() as u64 + 1;
      while cols_u64.saturating_mul(rows_u64) > MAX_GRID_CELLS as u64 {
        step += GRID_STEP;
        cols_u64 = (span_x / step).ceil() as u64 + 1;
        rows_u64 = (span_y / step).ceil() as u64 + 1;
      }
    }

    let (Ok(cols), Ok(rows)) = (i32::try_from(cols_u64), i32::try_from(rows_u64)) else {
      return Self::disabled();
    };
    let Some(total) = (cols as usize).checked_mul(rows as usize) else {
      return Self::disabled();
    };
    if total == 0
      || total > MAX_GRID_CELLS
      || total.checked_mul(5).is_none_or(|s| s > u32::MAX as usize)
    {
      return Self::disabled();
    }

    let mut grid = Self {
      min_x,
      min_y,
      canvas_w,
      canvas_h,
      step,
      cols,
      rows,
      disabled: false,
      base_cells: vec![0; total],
      used_h: vec![0; total],
      used_v: vec![0; total],
    };

    for obs in obstacles {
      if obs.is_container {
        continue;
      }
      grid.mark_rect(obs.rect.inflate(10.0), 1);
      grid.mark_rect(obs.rect.inflate(3.0), 2);
    }

    grid
  }

  fn mark_rect(&mut self, rect: Rect, value: u8) {
    if self.disabled {
      return;
    }
    let x0 = self.to_gx(rect.x).max(0);
    let x1 = self.to_gx(rect.right()).min(self.cols - 1);
    let y0 = self.to_gy(rect.y).max(0);
    let y1 = self.to_gy(rect.bottom()).min(self.rows - 1);
    for gy in y0..=y1 {
      for gx in x0..=x1 {
        let idx = self.idx(gx, gy);
        if self.base_cells[idx] < value {
          self.base_cells[idx] = value;
        }
      }
    }
  }

  fn to_gx(&self, x: f64) -> i32 {
    if self.disabled || self.cols <= 0 {
      return 0;
    }
    ((x - self.min_x) / self.step)
      .round()
      .clamp(0.0, f64::from(self.cols - 1)) as i32
  }

  fn to_gy(&self, y: f64) -> i32 {
    if self.disabled || self.rows <= 0 {
      return 0;
    }
    ((y - self.min_y) / self.step)
      .round()
      .clamp(0.0, f64::from(self.rows - 1)) as i32
  }

  fn to_point(&self, gx: i32, gy: i32) -> Point {
    Point::new(
      self.min_x + f64::from(gx) * self.step,
      self.min_y + f64::from(gy) * self.step,
    )
  }

  fn in_bounds(&self, gx: i32, gy: i32) -> bool {
    !self.disabled && gx >= 0 && gx < self.cols && gy >= 0 && gy < self.rows
  }

  fn idx(&self, gx: i32, gy: i32) -> usize {
    (gy as usize) * (self.cols as usize) + (gx as usize)
  }

  fn record_path(&mut self, points: &[Point]) {
    if self.disabled {
      return;
    }
    for seg in points.windows(2) {
      let (a, b) = (seg[0], seg[1]);
      let gx0 = self.to_gx(a.x);
      let gy0 = self.to_gy(a.y);
      let gx1 = self.to_gx(b.x);
      let gy1 = self.to_gy(b.y);
      if (a.y - b.y).abs() < 0.5 {
        let lo = gx0.min(gx1);
        let hi = gx0.max(gx1);
        for gx in lo..=hi {
          let idx = self.idx(gx, gy0);
          self.used_h[idx] = self.used_h[idx].saturating_add(1);
        }
      } else if (a.x - b.x).abs() < 0.5 {
        let lo = gy0.min(gy1);
        let hi = gy0.max(gy1);
        for gy in lo..=hi {
          let idx = self.idx(gx0, gy);
          self.used_v[idx] = self.used_v[idx].saturating_add(1);
        }
      }
    }
  }
}

/// Minimum number of same-kind fan-out / fan-in edges required to trigger bus bundling
/// when the inter-layer channel lacks parallel track room (`(k - 1) * 16px > channel_span`).
const MIN_BUS_DEGREE: usize = 3;
/// Fan-out / fan-in degree at which hubs always bundle onto a clean shared bus trunk
/// regardless of channel width (eliminating 5+ parallel tracks & port crowding).
const ALWAYS_BUS_DEGREE: usize = 5;
/// Minimum horizontal/vertical spacing between distinct bus peer centers.
const MIN_BUS_PEER_SPREAD_PX: f64 = 24.0;
/// Minimum clear forward gap between hub port and nearest peer port (`2 * PORT_STUB_PX`).
const MIN_BUS_CHANNEL_GAP_PX: f64 = PORT_STUB_PX * 2.0;
/// Parallel Z-track pitch used to detect channel track congestion.
const PARALLEL_TRACK_PITCH_PX: f64 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum BusDirection {
  FanOut,
  FanIn,
}

#[derive(Debug, Clone)]
struct BusGroup {
  hub_id: String,
  hub_side: Side,
  direction: BusDirection,
  kind: EdgeKind,
  edge_indices: Vec<usize>,
}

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

const fn edge_priority(kind: EdgeKind) -> u8 {
  match kind {
    EdgeKind::Main => 0,
    EdgeKind::Normal => 1,
    EdgeKind::Error => 2,
    EdgeKind::Dashed => 3,
  }
}

const fn opposite_side(side: Side) -> Side {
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

fn port_sort_key(anchor: Point, side: Side, peer: Point) -> f64 {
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

fn discover_valid_buses(
  edges: &[RouteRequest],
  sides: &[(Side, Side)],
  obstacles: &[Obstacle],
) -> Vec<BusGroup> {
  // Count directed pairs so parallel multi-edges and bidirectional pairs stay individually separated.
  let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
  for req in edges {
    *pair_counts
      .entry((req.from_id.as_str(), req.to_id.as_str()))
      .or_insert(0) += 1;
  }

  let is_eligible = |idx: usize| -> bool {
    let req = &edges[idx];
    if req.from_id == req.to_id
      || !req.waypoints.is_empty()
      || req.via_rect.is_some()
      || req.corridor.is_some()
    {
      return false;
    }
    let (fs, ts) = sides[idx];
    if ts != opposite_side(fs) {
      return false;
    }
    let fwd = pair_counts
      .get(&(req.from_id.as_str(), req.to_id.as_str()))
      .copied()
      .unwrap_or(0);
    let rev = pair_counts
      .get(&(req.to_id.as_str(), req.from_id.as_str()))
      .copied()
      .unwrap_or(0);
    fwd == 1 && rev == 0
  };

  let mut fan_out_groups: HashMap<(&str, Side, EdgeKind), Vec<usize>> = HashMap::new();
  let mut fan_in_groups: HashMap<(&str, Side, EdgeKind), Vec<usize>> = HashMap::new();

  for (idx, req) in edges.iter().enumerate() {
    if !is_eligible(idx) {
      continue;
    }
    let (fs, ts) = sides[idx];
    fan_out_groups
      .entry((req.from_id.as_str(), fs, req.kind))
      .or_default()
      .push(idx);
    fan_in_groups
      .entry((req.to_id.as_str(), ts, req.kind))
      .or_default()
      .push(idx);
  }

  let mut candidates: Vec<BusGroup> = Vec::new();
  for ((hub, hub_side, kind), indices) in fan_out_groups {
    if indices.len() >= MIN_BUS_DEGREE {
      candidates.push(BusGroup {
        hub_id: hub.to_owned(),
        hub_side,
        direction: BusDirection::FanOut,
        kind,
        edge_indices: indices,
      });
    }
  }
  for ((hub, hub_side, kind), indices) in fan_in_groups {
    if indices.len() >= MIN_BUS_DEGREE {
      candidates.push(BusGroup {
        hub_id: hub.to_owned(),
        hub_side,
        direction: BusDirection::FanIn,
        kind,
        edge_indices: indices,
      });
    }
  }

  // Deterministic greedy claim: larger hubs first, fan-out before fan-in, then hub id & side.
  candidates.sort_by(|a, b| {
    b.edge_indices
      .len()
      .cmp(&a.edge_indices.len())
      .then_with(|| (a.direction as u8).cmp(&(b.direction as u8)))
      .then_with(|| a.hub_id.cmp(&b.hub_id))
      .then_with(|| (a.hub_side as u8).cmp(&(b.hub_side as u8)))
      .then_with(|| edge_priority(a.kind).cmp(&edge_priority(b.kind)))
  });

  // Pre-compute baseline ports for static obstacle feasibility screening.
  let (base_from, base_to) = allocate_ports_with_buses(edges, sides, &[]);

  let mut claimed: HashSet<usize> = HashSet::new();
  let mut accepted: Vec<BusGroup> = Vec::new();

  for mut cand in candidates {
    cand.edge_indices.retain(|idx| !claimed.contains(idx));
    if cand.edge_indices.len() < MIN_BUS_DEGREE {
      continue;
    }

    // Require distinct peer nodes and meaningful lateral spread across peers.
    let mut peers: HashSet<&str> = HashSet::new();
    let mut min_lat = f64::INFINITY;
    let mut max_lat = f64::NEG_INFINITY;
    for &idx in &cand.edge_indices {
      let req = &edges[idx];
      let (peer_id, peer_rect) = match cand.direction {
        BusDirection::FanOut => (req.to_id.as_str(), req.to_rect),
        BusDirection::FanIn => (req.from_id.as_str(), req.from_rect),
      };
      peers.insert(peer_id);
      let lat = match cand.hub_side {
        Side::Top | Side::Bottom => peer_rect.center_x(),
        Side::Left | Side::Right => peer_rect.center_y(),
      };
      min_lat = min_lat.min(lat);
      max_lat = max_lat.max(lat);
    }
    if peers.len() != cand.edge_indices.len() || max_lat - min_lat < MIN_BUS_PEER_SPREAD_PX {
      continue;
    }

    // Screen using a temporary single-bus port layout so we only commit buses that have a
    // clean obstacle-free orthogonal trunk + rail channel.
    let mut probe_from = base_from.clone();
    let mut probe_to = base_to.clone();
    let first_req = &edges[cand.edge_indices[0]];
    let hub_rect = match cand.direction {
      BusDirection::FanOut => first_req.from_rect,
      BusDirection::FanIn => first_req.to_rect,
    };
    let hub_center_port = hub_rect.side_point(cand.hub_side, 0.5);
    for &idx in &cand.edge_indices {
      match cand.direction {
        BusDirection::FanOut => probe_from[idx] = hub_center_port,
        BusDirection::FanIn => probe_to[idx] = hub_center_port,
      }
    }

    if route_bus_group(&cand, edges, &probe_from, &probe_to, obstacles, &[], &[]).is_some() {
      for &idx in &cand.edge_indices {
        claimed.insert(idx);
      }
      accepted.push(cand);
    }
  }

  accepted
}

type BusMemberPath = (usize, Vec<Point>);

fn route_bus_group(
  bus: &BusGroup,
  edges: &[RouteRequest],
  from_ports: &[Point],
  to_ports: &[Point],
  obstacles: &[Obstacle],
  routed_points: &[Vec<Point>],
  routed_bboxes: &[(usize, Rect)],
) -> Option<Vec<BusMemberPath>> {
  let &first_idx = bus.edge_indices.first()?;
  let hub_port = match bus.direction {
    BusDirection::FanOut => from_ports[first_idx],
    BusDirection::FanIn => to_ports[first_idx],
  };

  let peer_ports: Vec<(usize, Point)> = bus
    .edge_indices
    .iter()
    .map(|&idx| {
      let pt = match bus.direction {
        BusDirection::FanOut => to_ports[idx],
        BusDirection::FanIn => from_ports[idx],
      };
      (idx, pt)
    })
    .collect();

  // Compute safe channel range `[lo, hi]` strictly forward of `hub_port` and strictly
  // ahead of the nearest peer port (preserving `PORT_STUB_PX` on both ends).
  let (lo, hi) = match bus.hub_side {
    Side::Bottom => {
      let min_peer_y = peer_ports
        .iter()
        .map(|(_, p)| p.y)
        .fold(f64::INFINITY, f64::min);
      if min_peer_y - hub_port.y < MIN_BUS_CHANNEL_GAP_PX {
        return None;
      }
      (hub_port.y + PORT_STUB_PX, min_peer_y - PORT_STUB_PX)
    }
    Side::Top => {
      let max_peer_y = peer_ports
        .iter()
        .map(|(_, p)| p.y)
        .fold(f64::NEG_INFINITY, f64::max);
      if hub_port.y - max_peer_y < MIN_BUS_CHANNEL_GAP_PX {
        return None;
      }
      (max_peer_y + PORT_STUB_PX, hub_port.y - PORT_STUB_PX)
    }
    Side::Right => {
      let min_peer_x = peer_ports
        .iter()
        .map(|(_, p)| p.x)
        .fold(f64::INFINITY, f64::min);
      if min_peer_x - hub_port.x < MIN_BUS_CHANNEL_GAP_PX {
        return None;
      }
      (hub_port.x + PORT_STUB_PX, min_peer_x - PORT_STUB_PX)
    }
    Side::Left => {
      let max_peer_x = peer_ports
        .iter()
        .map(|(_, p)| p.x)
        .fold(f64::NEG_INFINITY, f64::max);
      if hub_port.x - max_peer_x < MIN_BUS_CHANNEL_GAP_PX {
        return None;
      }
      (max_peer_x + PORT_STUB_PX, hub_port.x - PORT_STUB_PX)
    }
  };
  if lo > hi + 0.5 {
    return None;
  }

  // Only bundle when the hub is high-degree (`>= 5`) OR the inter-layer channel is too
  // narrow to host `k` cleanly separated parallel Z-tracks (`(k - 1) * 16px > hi - lo`).
  // Spacious 3–4 edge hubs keep distinct separated ports and concentric Z-paths.
  let degree = peer_ports.len();
  let channel_span = (hi - lo).max(0.0);
  let needed_parallel_span = ((degree.saturating_sub(1)) as f64) * PARALLEL_TRACK_PITCH_PX;
  if degree < ALWAYS_BUS_DEGREE && needed_parallel_span <= channel_span + 0.5 {
    return None;
  }

  let mid = (lo + hi) * 0.5;
  let snapped_mid = ((mid / GRID_STEP).round() * GRID_STEP).clamp(lo, hi);
  let mut candidates: Vec<f64> = Vec::with_capacity(11);
  candidates.push(snapped_mid);
  for step in [8.0, -8.0, 16.0, -16.0, 24.0, -24.0, 32.0, -32.0] {
    let c = snapped_mid + step;
    if c >= lo - 0.5 && c <= hi + 0.5 {
      candidates.push(c.clamp(lo, hi));
    }
  }
  if (mid - snapped_mid).abs() >= 0.5 {
    candidates.push(mid);
  }

  let mut best: Option<(usize, f64, Vec<BusMemberPath>)> = None;

  for rail in candidates {
    let mut paths: Vec<BusMemberPath> = Vec::with_capacity(peer_ports.len());
    let mut valid = true;
    let mut total_crossings = 0usize;

    for &(idx, peer_port) in &peer_ports {
      let raw = match bus.hub_side {
        Side::Top | Side::Bottom => {
          if (hub_port.x - peer_port.x).abs() < 1.0 {
            vec![hub_port, peer_port]
          } else {
            vec![
              hub_port,
              Point::new(hub_port.x, rail),
              Point::new(peer_port.x, rail),
              peer_port,
            ]
          }
        }
        Side::Left | Side::Right => {
          if (hub_port.y - peer_port.y).abs() < 1.0 {
            vec![hub_port, peer_port]
          } else {
            vec![
              hub_port,
              Point::new(rail, hub_port.y),
              Point::new(rail, peer_port.y),
              peer_port,
            ]
          }
        }
      };
      let mut pts = simplify_polyline(&raw);
      if bus.direction == BusDirection::FanIn {
        pts.reverse();
      }
      let req = &edges[idx];
      if !is_polyline_obstacle_free(&pts, obstacles, &req.from_id, &req.to_id)
        || has_collinear_overlap(&pts, routed_points, routed_bboxes, 6.0, 12.0)
      {
        valid = false;
        break;
      }
      total_crossings += count_polyline_crossings(&pts, routed_points, routed_bboxes);
      paths.push((idx, pts));
    }

    if !valid {
      continue;
    }

    let dist_from_mid = (rail - mid).abs();
    let is_better = match &best {
      None => true,
      Some((best_c, best_d, _)) => {
        total_crossings < *best_c || (total_crossings == *best_c && dist_from_mid + 0.01 < *best_d)
      }
    };
    if is_better {
      best = Some((total_crossings, dist_from_mid, paths));
      if total_crossings == 0 && dist_from_mid < 4.5 {
        break;
      }
    }
  }

  best.map(|(_, _, paths)| paths)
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

fn stub_point(port: Point, side: Side, dist: f64) -> Point {
  match side {
    Side::Top => Point::new(port.x, port.y - dist),
    Side::Bottom => Point::new(port.x, port.y + dist),
    Side::Left => Point::new(port.x - dist, port.y),
    Side::Right => Point::new(port.x + dist, port.y),
  }
}

#[allow(clippy::too_many_arguments)]
fn route_via_waypoints(
  grid: &Grid,
  scratch: &mut AStarScratch,
  from_port: Point,
  from_side: Side,
  to_port: Point,
  to_side: Side,
  waypoints: &[Point],
  from_rect: Rect,
  to_rect: Rect,
  corridor: Option<Corridor>,
  obstacles: &[Obstacle],
  routed_points: &[Vec<Point>],
  routed_bboxes: &[(usize, Rect)],
  from_id: &str,
  to_id: &str,
) -> (Vec<Point>, bool) {
  let Some(&first_wp) = waypoints.first() else {
    return route_single(
      grid,
      scratch,
      from_port,
      from_side,
      to_port,
      to_side,
      from_rect,
      to_rect,
      corridor,
      obstacles,
      routed_points,
      routed_bboxes,
      from_id,
      to_id,
    );
  };

  let mut merged: Vec<Point> = Vec::new();
  let mut used_fallback = false;

  // Leg 0: `from_port` (exiting `from_side`) -> `first_wp`.
  let (leg0, fb0) = route_port_to_waypoint(
    grid, scratch, from_port, from_side, first_wp, from_rect, corridor, obstacles, from_id, to_id,
  );
  used_fallback |= fb0;
  merged.extend(leg0);

  // Intermediate legs: `waypoints[i]` -> `waypoints[i + 1]`.
  for pair in waypoints.windows(2) {
    let a = pair[0];
    let b = pair[1];
    let prefer_horiz = merged
      .len()
      .checked_sub(2)
      .and_then(|i| merged.get(i).zip(merged.last()))
      .is_none_or(|(p, c)| (p.y - c.y).abs() < 0.5);
    let (leg, fb) = route_waypoint_to_waypoint(
      grid,
      scratch,
      a,
      b,
      prefer_horiz,
      corridor,
      obstacles,
      from_id,
      to_id,
    );
    used_fallback |= fb;
    merged.extend(leg.into_iter().skip(1));
  }

  // Final leg: `last_wp` -> `to_port` (entering `to_side`).
  if let Some(&last_wp) = waypoints.last() {
    let (leg_end, fb_end) = route_waypoint_to_port(
      grid, scratch, last_wp, to_port, to_side, to_rect, corridor, obstacles, from_id, to_id,
    );
    used_fallback |= fb_end;
    merged.extend(leg_end.into_iter().skip(1));
  }

  (simplify_polyline(&merged), used_fallback)
}

fn is_polyline_obstacle_free(
  pts: &[Point],
  obstacles: &[Obstacle],
  from_id: &str,
  to_id: &str,
) -> bool {
  for seg in pts.windows(2) {
    for obs in obstacles {
      if obs.is_container || obs.id == from_id || obs.id == to_id {
        continue;
      }
      if segment_intersects_rect_interior(seg[0], seg[1], obs.rect.inflate(4.0), 0.5) {
        return false;
      }
    }
  }
  true
}

fn clean_port_leg_candidates(port: Point, side: Side, wp: Point) -> [Vec<Point>; 2] {
  let stub = stub_point(port, side, PORT_STUB_PX);
  match side {
    Side::Bottom => {
      let direct = if wp.y >= port.y + 4.0 {
        vec![port, Point::new(port.x, wp.y), wp]
      } else {
        vec![port, stub, Point::new(wp.x, stub.y), wp]
      };
      let alt = vec![port, stub, Point::new(wp.x, stub.y), wp];
      [simplify_polyline(&direct), simplify_polyline(&alt)]
    }
    Side::Top => {
      let direct = if wp.y <= port.y - 4.0 {
        vec![port, Point::new(port.x, wp.y), wp]
      } else {
        vec![port, stub, Point::new(wp.x, stub.y), wp]
      };
      let alt = vec![port, stub, Point::new(wp.x, stub.y), wp];
      [simplify_polyline(&direct), simplify_polyline(&alt)]
    }
    Side::Right => {
      let direct = if wp.x >= port.x + 4.0 {
        vec![port, Point::new(wp.x, port.y), wp]
      } else {
        vec![port, stub, Point::new(stub.x, wp.y), wp]
      };
      let alt = vec![port, stub, Point::new(stub.x, wp.y), wp];
      [simplify_polyline(&direct), simplify_polyline(&alt)]
    }
    Side::Left => {
      let direct = if wp.x <= port.x - 4.0 {
        vec![port, Point::new(wp.x, port.y), wp]
      } else {
        vec![port, stub, Point::new(stub.x, wp.y), wp]
      };
      let alt = vec![port, stub, Point::new(stub.x, wp.y), wp];
      [simplify_polyline(&direct), simplify_polyline(&alt)]
    }
  }
}

fn stitch_grid_to_exact_end(grid_pts: &[Point], end: Point) -> Vec<Point> {
  let mut pts = grid_pts.to_vec();
  if let Some(&last) = pts.last() {
    if (last.x - end.x).abs() >= 0.5 && (last.y - end.y).abs() >= 0.5 {
      pts.push(Point::new(end.x, last.y));
    }
    pts.push(end);
  } else {
    pts.push(end);
  }
  pts
}

#[allow(clippy::too_many_arguments)]
fn route_port_to_waypoint(
  grid: &Grid,
  scratch: &mut AStarScratch,
  from_port: Point,
  from_side: Side,
  wp: Point,
  from_rect: Rect,
  corridor: Option<Corridor>,
  obstacles: &[Obstacle],
  from_id: &str,
  to_id: &str,
) -> (Vec<Point>, bool) {
  for cand in clean_port_leg_candidates(from_port, from_side, wp) {
    if is_polyline_obstacle_free(&cand, obstacles, from_id, to_id) {
      return (cand, false);
    }
  }

  let start_stub = stub_point(from_port, from_side, PORT_STUB_PX);
  let sgx = grid.to_gx(start_stub.x);
  let sgy = grid.to_gy(start_stub.y);
  let egx = grid.to_gx(wp.x);
  let egy = grid.to_gy(wp.y);
  let wp_box = Rect::new(wp.x - 4.0, wp.y - 4.0, 8.0, 8.0);

  for relax in [false, true] {
    if let Some(grid_pts) = astar_search(
      grid,
      scratch,
      (sgx, sgy),
      (egx, egy),
      None,
      from_rect,
      wp_box,
      corridor,
      relax,
    ) {
      let mut pts = Vec::with_capacity(grid_pts.len() + 4);
      pts.push(from_port);
      if let Some(&first) = grid_pts.first() {
        match from_side {
          Side::Top | Side::Bottom => pts.push(Point::new(from_port.x, first.y)),
          Side::Left | Side::Right => pts.push(Point::new(first.x, from_port.y)),
        }
      }
      pts.extend(stitch_grid_to_exact_end(&grid_pts, wp));
      return (simplify_polyline(&pts), false);
    }
  }

  let [fallback, _] = clean_port_leg_candidates(from_port, from_side, wp);
  (fallback, true)
}

#[allow(clippy::too_many_arguments)]
fn route_waypoint_to_port(
  grid: &Grid,
  scratch: &mut AStarScratch,
  wp: Point,
  to_port: Point,
  to_side: Side,
  to_rect: Rect,
  corridor: Option<Corridor>,
  obstacles: &[Obstacle],
  from_id: &str,
  to_id: &str,
) -> (Vec<Point>, bool) {
  let (mut rev, fb) = route_port_to_waypoint(
    grid, scratch, to_port, to_side, wp, to_rect, corridor, obstacles, to_id, from_id,
  );
  rev.reverse();
  (simplify_polyline(&rev), fb)
}

#[allow(clippy::too_many_arguments)]
fn route_waypoint_to_waypoint(
  grid: &Grid,
  scratch: &mut AStarScratch,
  a: Point,
  b: Point,
  prefer_horiz: bool,
  corridor: Option<Corridor>,
  obstacles: &[Obstacle],
  from_id: &str,
  to_id: &str,
) -> (Vec<Point>, bool) {
  let hv = simplify_polyline(&[a, Point::new(b.x, a.y), b]);
  let vh = simplify_polyline(&[a, Point::new(a.x, b.y), b]);
  let ordered = if prefer_horiz { [hv, vh] } else { [vh, hv] };
  for cand in &ordered {
    if is_polyline_obstacle_free(cand, obstacles, from_id, to_id) {
      return (cand.clone(), false);
    }
  }

  let sgx = grid.to_gx(a.x);
  let sgy = grid.to_gy(a.y);
  let egx = grid.to_gx(b.x);
  let egy = grid.to_gy(b.y);
  let a_box = Rect::new(a.x - 4.0, a.y - 4.0, 8.0, 8.0);
  let b_box = Rect::new(b.x - 4.0, b.y - 4.0, 8.0, 8.0);

  for relax in [false, true] {
    if let Some(grid_pts) = astar_search(
      grid,
      scratch,
      (sgx, sgy),
      (egx, egy),
      None,
      a_box,
      b_box,
      corridor,
      relax,
    ) {
      let mut pts = Vec::with_capacity(grid_pts.len() + 4);
      pts.push(a);
      if let Some(&first) = grid_pts.first()
        && (a.x - first.x).abs() >= 0.5
        && (a.y - first.y).abs() >= 0.5
      {
        pts.push(Point::new(first.x, a.y));
      }
      pts.extend(stitch_grid_to_exact_end(&grid_pts, b));
      return (simplify_polyline(&pts), false);
    }
  }

  (ordered[0].clone(), true)
}

#[allow(clippy::too_many_arguments)]
fn route_single(
  grid: &Grid,
  scratch: &mut AStarScratch,
  from_port: Point,
  from_side: Side,
  to_port: Point,
  to_side: Side,
  from_rect: Rect,
  to_rect: Rect,
  corridor: Option<Corridor>,
  obstacles: &[Obstacle],
  routed_points: &[Vec<Point>],
  routed_bboxes: &[(usize, Rect)],
  from_id: &str,
  to_id: &str,
) -> (Vec<Point>, bool) {
  let start_stub = stub_point(from_port, from_side, PORT_STUB_PX);
  let end_stub = stub_point(to_port, to_side, PORT_STUB_PX);

  let sgx = grid.to_gx(start_stub.x);
  let sgy = grid.to_gy(start_stub.y);
  let egx = grid.to_gx(end_stub.x);
  let egy = grid.to_gy(end_stub.y);

  // Check if a clean direct aligned line (1 or 3 segments) has zero obstacle penetration,
  // zero collinear overlap with already-routed edges, and zero corridor override — avoids jagged
  // grid alignment offsets on vertically aligned hot paths while keeping crossing/parallel tracks
  // cleanly separated.
  if corridor.is_none()
    && let Some(direct) = try_clean_direct_path(
      from_port,
      from_side,
      to_port,
      to_side,
      obstacles,
      routed_points,
      routed_bboxes,
      from_id,
      to_id,
    )
  {
    return (direct, false);
  }

  // Pass 1: strict obstacle avoidance + clearance margin.
  // Pass 2: allow soft margin cells if pass 1 couldn't squeeze through a tight channel.
  for allow_soft_only in [false, true] {
    if let Some(grid_pts) = astar_search(
      grid,
      scratch,
      (sgx, sgy),
      (egx, egy),
      Some(to_side),
      from_rect,
      to_rect,
      corridor,
      allow_soft_only,
    ) {
      let stitched = stitch_port_path(from_port, from_side, to_port, to_side, &grid_pts);
      return (stitched, false);
    }
  }

  // Deterministic fallback L/Z orthogonal path (flagged so Gate 8 reports ROUTING_FALLBACK).
  let fb = fallback_orthogonal_path(from_port, from_side, to_port, to_side);
  (fb, true)
}

/// Returns `true` when any orthogonal segment of `points` overlaps collinearly with (or runs
/// closer than the required track clearance to) an already-routed same-axis segment.
///
/// For 3-segment Z-paths (`points.len() == 4`), `middle_gap_px` governs the movable channel
/// segment (`seg_idx == 1`), while `stub_gap_px` governs the fixed port-attached stubs
/// (`seg_idx == 0` / `2`) and straight 1-segment paths so dense hub ports spaced 8–15px apart
/// are not falsely kicked into A*, while sub-pixel grid-boundary overlaps are always caught.
fn has_collinear_overlap(
  points: &[Point],
  routed_points: &[Vec<Point>],
  routed_bboxes: &[(usize, Rect)],
  stub_gap_px: f64,
  middle_gap_px: f64,
) -> bool {
  if points.len() < 2 || routed_bboxes.is_empty() {
    return false;
  }
  let max_gap = stub_gap_px.max(middle_gap_px);
  let cand_bb = polyline_bbox(points).inflate(max_gap);
  let seg_count = points.len() - 1;

  for &(edge_idx, bb) in routed_bboxes {
    if !cand_bb.intersects(&bb) {
      continue;
    }
    let other = &routed_points[edge_idx];
    for (seg_idx, sa) in points.windows(2).enumerate() {
      let min_gap = if seg_count == 3 && seg_idx == 1 {
        middle_gap_px
      } else {
        stub_gap_px
      };
      let a_horiz = (sa[0].y - sa[1].y).abs() < 0.5 && (sa[0].x - sa[1].x).abs() > 2.0;
      let a_vert = (sa[0].x - sa[1].x).abs() < 0.5 && (sa[0].y - sa[1].y).abs() > 2.0;
      if !a_horiz && !a_vert {
        continue;
      }
      for sb in other.windows(2) {
        if a_horiz {
          let b_horiz = (sb[0].y - sb[1].y).abs() < 0.5 && (sb[0].x - sb[1].x).abs() > 2.0;
          if b_horiz && (sa[0].y - sb[0].y).abs() < min_gap {
            let lo = sa[0].x.min(sa[1].x).max(sb[0].x.min(sb[1].x));
            let hi = sa[0].x.max(sa[1].x).min(sb[0].x.max(sb[1].x));
            if hi - lo > 2.0 {
              return true;
            }
          }
        } else {
          let b_vert = (sb[0].x - sb[1].x).abs() < 0.5 && (sb[0].y - sb[1].y).abs() > 2.0;
          if b_vert && (sa[0].x - sb[0].x).abs() < min_gap {
            let lo = sa[0].y.min(sa[1].y).max(sb[0].y.min(sb[1].y));
            let hi = sa[0].y.max(sa[1].y).min(sb[0].y.max(sb[1].y));
            if hi - lo > 2.0 {
              return true;
            }
          }
        }
      }
    }
  }
  false
}

fn count_polyline_crossings(
  points: &[Point],
  routed_points: &[Vec<Point>],
  routed_bboxes: &[(usize, Rect)],
) -> usize {
  if points.len() < 2 || routed_bboxes.is_empty() {
    return 0;
  }
  let cand_bb = polyline_bbox(points);
  let mut crossings = 0usize;
  for &(edge_idx, bb) in routed_bboxes {
    if !cand_bb.intersects(&bb) {
      continue;
    }
    let other = &routed_points[edge_idx];
    for sa in points.windows(2) {
      for sb in other.windows(2) {
        if proper_orthogonal_crossing(sa[0], sa[1], sb[0], sb[1]).is_some() {
          crossings += 1;
        }
      }
    }
  }
  crossings
}

#[allow(clippy::too_many_arguments)]
fn try_clean_direct_path(
  from_port: Point,
  from_side: Side,
  to_port: Point,
  to_side: Side,
  obstacles: &[Obstacle],
  routed_points: &[Vec<Point>],
  routed_bboxes: &[(usize, Rect)],
  from_id: &str,
  to_id: &str,
) -> Option<Vec<Point>> {
  const STUB_GAP_PX: f64 = 4.0;
  const WIDE_OFFSETS: &[f64] = &[0.0, -16.0, 16.0, -24.0, 24.0, -32.0, 32.0];
  const TIGHT_OFFSETS: &[f64] = &[
    0.0, -8.0, 8.0, -16.0, 16.0, -24.0, 24.0, -32.0, 32.0, -40.0, 40.0,
  ];
  const PASSES: [(&[f64], f64, f64); 2] = [
    // Pass 1: spacious 16px channel separation with comfortable 12px stubs.
    (WIDE_OFFSETS, 12.0, 12.0),
    // Pass 2: compact 8px channel separation for tight (< 56px) or crowded channels.
    (TIGHT_OFFSETS, 8.0, 6.0),
  ];

  let accept = |candidate: Vec<Point>, middle_gap_px: f64| -> Option<Vec<Point>> {
    let simplified = simplify_polyline(&candidate);
    if !is_polyline_obstacle_free(&simplified, obstacles, from_id, to_id) {
      return None;
    }
    if has_collinear_overlap(
      &simplified,
      routed_points,
      routed_bboxes,
      STUB_GAP_PX,
      middle_gap_px,
    ) {
      return None;
    }
    Some(simplified)
  };

  let (is_vertical, span_lo, span_hi) = match (from_side, to_side) {
    (Side::Bottom, Side::Top) if to_port.y > from_port.y + 8.0 => (true, from_port.y, to_port.y),
    (Side::Top, Side::Bottom) if from_port.y > to_port.y + 8.0 => (true, to_port.y, from_port.y),
    (Side::Right, Side::Left) if to_port.x > from_port.x + 8.0 => (false, from_port.x, to_port.x),
    (Side::Left, Side::Right) if from_port.x > to_port.x + 8.0 => (false, to_port.x, from_port.x),
    _ => return None,
  };

  if is_vertical {
    if (from_port.x - to_port.x).abs() < 2.0 {
      let mid_x = (from_port.x + to_port.x) * 0.5;
      return accept(
        vec![Point::new(mid_x, from_port.y), Point::new(mid_x, to_port.y)],
        STUB_GAP_PX,
      );
    }
    let base_y = (from_port.y + to_port.y) * 0.5;
    let mut best: Option<(Vec<Point>, usize, f64)> = None;
    for (pass_idx, &(offsets, min_stub, middle_gap)) in PASSES.iter().enumerate() {
      if pass_idx > 0 && best.as_ref().is_some_and(|(_, cr, _)| *cr == 0) {
        break;
      }
      let min_y = span_lo + min_stub;
      let max_y = span_hi - min_stub;
      for &delta in offsets {
        let mid_y = base_y + delta;
        if delta != 0.0 && (mid_y < min_y || mid_y > max_y) {
          continue;
        }
        let cand = vec![
          from_port,
          Point::new(from_port.x, mid_y),
          Point::new(to_port.x, mid_y),
          to_port,
        ];
        if let Some(ok) = accept(cand, middle_gap) {
          let crossings = count_polyline_crossings(&ok, routed_points, routed_bboxes);
          let abs_d = delta.abs();
          let is_better = match &best {
            None => true,
            Some((_, best_cr, best_d)) => {
              if pass_idx == 0 {
                crossings < *best_cr || (crossings == *best_cr && abs_d < *best_d)
              } else {
                // Only trade spacious 16px clearance for compact 8px tracks when it strictly reduces crossings.
                crossings < *best_cr
              }
            }
          };
          if is_better {
            best = Some((ok, crossings, abs_d));
            if pass_idx == 0 && crossings == 0 && abs_d == 0.0 {
              break;
            }
          }
        }
      }
    }
    best.map(|(pts, _, _)| pts)
  } else {
    if (from_port.y - to_port.y).abs() < 2.0 {
      let mid_y = (from_port.y + to_port.y) * 0.5;
      return accept(
        vec![Point::new(from_port.x, mid_y), Point::new(to_port.x, mid_y)],
        STUB_GAP_PX,
      );
    }
    let base_x = (from_port.x + to_port.x) * 0.5;
    let mut best: Option<(Vec<Point>, usize, f64)> = None;
    for (pass_idx, &(offsets, min_stub, middle_gap)) in PASSES.iter().enumerate() {
      if pass_idx > 0 && best.as_ref().is_some_and(|(_, cr, _)| *cr == 0) {
        break;
      }
      let min_x = span_lo + min_stub;
      let max_x = span_hi - min_stub;
      for &delta in offsets {
        let mid_x = base_x + delta;
        if delta != 0.0 && (mid_x < min_x || mid_x > max_x) {
          continue;
        }
        let cand = vec![
          from_port,
          Point::new(mid_x, from_port.y),
          Point::new(mid_x, to_port.y),
          to_port,
        ];
        if let Some(ok) = accept(cand, middle_gap) {
          let crossings = count_polyline_crossings(&ok, routed_points, routed_bboxes);
          let abs_d = delta.abs();
          let is_better = match &best {
            None => true,
            Some((_, best_cr, best_d)) => {
              if pass_idx == 0 {
                crossings < *best_cr || (crossings == *best_cr && abs_d < *best_d)
              } else {
                crossings < *best_cr
              }
            }
          };
          if is_better {
            best = Some((ok, crossings, abs_d));
            if pass_idx == 0 && crossings == 0 && abs_d == 0.0 {
              break;
            }
          }
        }
      }
    }
    best.map(|(pts, _, _)| pts)
  }
}

/// `DIRS` index (`0=R, 1=L, 2=D, 3=U`) pointing outward away from `side`.
const fn side_outward_dir(side: Side) -> u8 {
  match side {
    Side::Right => 0,
    Side::Left => 1,
    Side::Bottom => 2,
    Side::Top => 3,
  }
}

#[allow(clippy::too_many_arguments)]
fn astar_search(
  grid: &Grid,
  scratch: &mut AStarScratch,
  start: (i32, i32),
  goal: (i32, i32),
  to_side: Option<Side>,
  from_rect: Rect,
  to_rect: Rect,
  corridor: Option<Corridor>,
  relax_margin: bool,
) -> Option<Vec<Point>> {
  const DIRS: [(i32, i32, u8); 4] = [(1, 0, 0), (-1, 0, 1), (0, 1, 2), (0, -1, 3)];
  if grid.disabled || !grid.in_bounds(start.0, start.1) || !grid.in_bounds(goal.0, goal.1) {
    return None;
  }
  let cols_usize = grid.cols as usize;
  let total_cells = cols_usize.checked_mul(grid.rows as usize)?;
  let total_states = total_cells.checked_mul(5)?;
  if total_cells > MAX_GRID_CELLS || total_states > u32::MAX as usize {
    return None;
  }

  let epoch = scratch.begin(total_states);

  let state_id = |gx: i32, gy: i32, dir: u8| -> usize {
    ((gy as usize) * cols_usize + (gx as usize)) * 5 + usize::from(dir)
  };

  let h = |gx: i32, gy: i32| -> i32 { ((gx - goal.0).abs() + (gy - goal.1).abs()) * 10 };

  let start_sid = state_id(start.0, start.1, 4);
  scratch.seen_gen[start_sid] = epoch;
  scratch.best_g[start_sid] = 0;
  scratch.came_from[start_sid] = u32::MAX;
  scratch.heap.push(AStarState {
    f_cost: h(start.0, start.1),
    g_cost: 0,
    gx: start.0,
    gy: start.1,
    dir: 4,
  });

  // Allow start/goal stub cells even if they graze own node's inflated border,
  // but NEVER allow entering another obstacle's hard interior.
  let own_from = from_rect.inflate(4.0);
  let own_to = to_rect.inflate(4.0);

  let edge_gx_min = grid.to_gx(0.0);
  let edge_gx_max = grid.to_gx(grid.canvas_w);
  let edge_gy_min = grid.to_gy(0.0);
  let edge_gy_max = grid.to_gy(grid.canvas_h);
  let target_gx_min = grid.to_gx(32.0);
  let target_gx_max = grid.to_gx((grid.canvas_w - 32.0).max(32.0));
  let target_gy_min = grid.to_gy(32.0);
  let target_gy_max = grid.to_gy((grid.canvas_h - 32.0).max(32.0));

  let mut goal_sid = None;
  let mut expansions = 0usize;
  let max_expansions = total_states.clamp(20_000, 400_000);

  while let Some(cur) = scratch.heap.pop() {
    let cur_sid = state_id(cur.gx, cur.gy, cur.dir);
    if scratch.seen_gen[cur_sid] != epoch || cur.g_cost > scratch.best_g[cur_sid] {
      continue;
    }
    if (cur.gx, cur.gy) == goal {
      goal_sid = Some(cur_sid);
      break;
    }
    expansions += 1;
    if expansions > max_expansions {
      break;
    }

    for (dx, dy, ndir) in DIRS {
      let nx = cur.gx + dx;
      let ny = cur.gy + dy;
      if !grid.in_bounds(nx, ny) {
        continue;
      }

      let cell_idx = grid.idx(nx, ny);
      let cell = grid.base_cells[cell_idx];
      if cell >= 2 && (nx, ny) != goal {
        // Permit exiting own start/goal margin only on immediate neighbor of start/goal.
        let pt = grid.to_point(nx, ny);
        let near_start =
          (nx - start.0).abs() + (ny - start.1).abs() <= 1 && own_from.contains_point(pt);
        let near_goal = (nx - goal.0).abs() + (ny - goal.1).abs() <= 1 && own_to.contains_point(pt);
        if !near_start && !near_goal {
          continue;
        }
      }

      let mut step_cost = 10;
      if cur.dir != 4 && cur.dir != ndir {
        step_cost += 12; // Bend penalty encourages minimal orthogonal turns.
      }
      // Discourage approaching `goal` moving outward away from the target node,
      // which forms a U-turn micro-hook right above the arrowhead when
      // `stitch_port_path` bridges off-grid ports.
      if (nx, ny) == goal && to_side.is_some_and(|s| ndir == side_outward_dir(s)) {
        step_cost += 48;
      }
      if cell == 1 && !relax_margin {
        step_cost += 16; // Clearance preference keeps wires centered in channels.
      }

      // Parallel overlap & perpendicular crossing avoidance.
      // Collinear overlap accumulates on every shared cell (`40/cell`), whereas a
      // perpendicular crossing only touches a single cell. For outer-corridor edges,
      // weight perpendicular crossings high enough (`140` per crossed track) that A*
      // routes cleanly along the outer margin instead of slicing through interior traffic.
      let is_horiz = ndir <= 1;
      let cross_unit = if corridor.is_some() { 160 } else { 16 };
      if is_horiz {
        if grid.used_h[cell_idx] > 0 {
          step_cost += 40;
        }
        if grid.used_v[cell_idx] > 0 {
          step_cost += cross_unit * i32::from(grid.used_v[cell_idx].min(4));
        }
      } else {
        if grid.used_v[cell_idx] > 0 {
          step_cost += 40;
        }
        if grid.used_h[cell_idx] > 0 {
          step_cost += cross_unit * i32::from(grid.used_h[cell_idx].min(4));
        }
      }

      // Attract travel along the corridor's main axis toward the requested in-canvas
      // outer margin without penalizing perpendicular approach/return segments or
      // pulling wires outside canvas bounds / behind layer sidebars.
      if let Some(corr) = corridor {
        step_cost += corridor_penalty(
          corr,
          nx,
          ny,
          is_horiz,
          (edge_gx_min, edge_gx_max, edge_gy_min, edge_gy_max),
          (target_gx_min, target_gx_max, target_gy_min, target_gy_max),
        );
      }

      let ng = cur.g_cost + step_cost;
      let next_sid = state_id(nx, ny, ndir);
      let prev_best = if scratch.seen_gen[next_sid] == epoch {
        scratch.best_g[next_sid]
      } else {
        i32::MAX
      };
      if ng < prev_best {
        scratch.seen_gen[next_sid] = epoch;
        scratch.best_g[next_sid] = ng;
        scratch.came_from[next_sid] = cur_sid as u32;
        scratch.heap.push(AStarState {
          f_cost: ng + h(nx, ny),
          g_cost: ng,
          gx: nx,
          gy: ny,
          dir: ndir,
        });
      }
    }
  }

  let mut sid = goal_sid?;
  let mut rev_pts = Vec::new();
  loop {
    let cell_num = sid / 5;
    let gx = (cell_num % cols_usize) as i32;
    let gy = (cell_num / cols_usize) as i32;
    rev_pts.push(grid.to_point(gx, gy));
    let prev = scratch.came_from[sid];
    if prev == u32::MAX {
      break;
    }
    sid = prev as usize;
  }
  rev_pts.reverse();
  Some(rev_pts)
}

fn corridor_penalty(
  corridor: Corridor,
  gx: i32,
  gy: i32,
  is_horiz: bool,
  canvas_edges: (i32, i32, i32, i32),
  targets: (i32, i32, i32, i32),
) -> i32 {
  let (ex_min, ex_max, ey_min, ey_max) = canvas_edges;
  let (tx_min, tx_max, ty_min, ty_max) = targets;
  let out_of_canvas = if gx < ex_min || gx > ex_max || gy < ey_min || gy > ey_max {
    32
  } else {
    0
  };
  let axis_cost = match corridor {
    Corridor::Left if !is_horiz => ((gx - tx_min).max(0) / 5).min(10),
    Corridor::Right if !is_horiz => ((tx_max - gx).max(0) / 5).min(10),
    Corridor::Top if is_horiz => ((gy - ty_min).max(0) / 5).min(10),
    Corridor::Bottom if is_horiz => ((ty_max - gy).max(0) / 5).min(10),
    _ => 0,
  };
  out_of_canvas + axis_cost
}

fn stitch_port_path(
  from_port: Point,
  from_side: Side,
  to_port: Point,
  to_side: Side,
  grid_pts: &[Point],
) -> Vec<Point> {
  let mut pts = Vec::with_capacity(grid_pts.len() + 4);
  pts.push(from_port);

  if let Some(&first) = grid_pts.first() {
    match from_side {
      Side::Top | Side::Bottom => {
        pts.push(Point::new(from_port.x, first.y));
      }
      Side::Left | Side::Right => {
        pts.push(Point::new(first.x, from_port.y));
      }
    }
  }

  pts.extend_from_slice(grid_pts);

  if let Some(&last) = grid_pts.last() {
    match to_side {
      Side::Top | Side::Bottom => {
        pts.push(Point::new(to_port.x, last.y));
      }
      Side::Left | Side::Right => {
        pts.push(Point::new(last.x, to_port.y));
      }
    }
  }

  pts.push(to_port);
  simplify_polyline(&pts)
}

fn fallback_orthogonal_path(
  from_port: Point,
  from_side: Side,
  to_port: Point,
  to_side: Side,
) -> Vec<Point> {
  let s1 = stub_point(from_port, from_side, PORT_STUB_PX);
  let s2 = stub_point(to_port, to_side, PORT_STUB_PX);
  let mid = match from_side {
    Side::Top | Side::Bottom => Point::new(s2.x, s1.y),
    Side::Left | Side::Right => Point::new(s1.x, s2.y),
  };
  simplify_polyline(&[from_port, s1, mid, s2, to_port])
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

/// Jump coordinate attached to a specific horizontal segment index of an edge.
#[derive(Debug, Clone, Copy)]
struct SegmentJump {
  seg_idx: usize,
  x: f64,
}

fn polyline_bbox(points: &[Point]) -> Rect {
  let Some(&first) = points.first() else {
    return Rect::default();
  };
  let (mut min_x, mut max_x) = (first.x, first.x);
  let (mut min_y, mut max_y) = (first.y, first.y);
  for &p in &points[1..] {
    min_x = min_x.min(p.x);
    max_x = max_x.max(p.x);
    min_y = min_y.min(p.y);
    max_y = max_y.max(p.y);
  }
  // Inflate by 1.0px so axis-aligned straight polylines still have non-zero area for `Rect::intersects`.
  Rect::new(
    min_x - 1.0,
    min_y - 1.0,
    (max_x - min_x) + 2.0,
    (max_y - min_y) + 2.0,
  )
}

fn compute_line_jumps(
  polylines: &[Vec<Point>],
  poly_bboxes: &[Rect],
) -> (Vec<Vec<SegmentJump>>, usize) {
  let mut jumps: Vec<Vec<SegmentJump>> = vec![Vec::new(); polylines.len()];
  let mut crossings = 0usize;

  for i in 0..polylines.len() {
    let bb_i = poly_bboxes[i];
    for j in (i + 1)..polylines.len() {
      if !bb_i.intersects(&poly_bboxes[j]) {
        continue;
      }
      let pi = &polylines[i];
      let pj = &polylines[j];
      for (si, seg_a) in pi.windows(2).enumerate() {
        for (sj, seg_b) in pj.windows(2).enumerate() {
          if let Some(cross) = proper_orthogonal_crossing(seg_a[0], seg_a[1], seg_b[0], seg_b[1]) {
            crossings += 1;
            let a_is_horiz = (seg_a[0].y - seg_a[1].y).abs() < 0.5;
            if a_is_horiz {
              jumps[i].push(SegmentJump {
                seg_idx: si,
                x: cross.x,
              });
            } else {
              jumps[j].push(SegmentJump {
                seg_idx: sj,
                x: cross.x,
              });
            }
          }
        }
      }
    }
  }

  (jumps, crossings)
}

/// Builds a crisp SVG path `d` string with rounded corners (`Q`) and semicircular
/// jump bridges (`A`) over vertical crossings on horizontal segments.
fn build_svg_orthogonal_path(points: &[Point], jumps: &[SegmentJump]) -> String {
  if points.len() < 2 {
    return String::new();
  }

  let mut d = format!("M {:.2} {:.2}", points[0].x, points[0].y);

  for seg_idx in 0..(points.len() - 1) {
    let a = points[seg_idx];
    let b = points[seg_idx + 1];
    let seg_len = a.distance(b);
    if seg_len < 0.5 {
      continue;
    }

    let prev_r = if seg_idx > 0 {
      let prev_len = points[seg_idx - 1].distance(a);
      CORNER_RADIUS.min(prev_len * 0.4).min(seg_len * 0.4)
    } else {
      0.0
    };
    let next_r = if seg_idx + 2 < points.len() {
      let next_len = b.distance(points[seg_idx + 2]);
      CORNER_RADIUS.min(seg_len * 0.4).min(next_len * 0.4)
    } else {
      0.0
    };

    let ux = (b.x - a.x) / seg_len;
    let uy = (b.y - a.y) / seg_len;

    let end_x = b.x - ux * next_r;
    let end_y = b.y - uy * next_r;

    // Emit semicircular upward jump arcs along horizontal segments.
    let is_horiz = (a.y - b.y).abs() < 0.5;
    if is_horiz {
      let mut seg_jumps: Vec<f64> = jumps
        .iter()
        .filter(|j| j.seg_idx == seg_idx)
        .map(|j| j.x)
        .collect();
      if !seg_jumps.is_empty() {
        let dir = if b.x >= a.x { 1.0 } else { -1.0 };
        seg_jumps.sort_by(|x1, x2| {
          if dir > 0.0 {
            x1.total_cmp(x2)
          } else {
            x2.total_cmp(x1)
          }
        });

        let safe_start = a.x + dir * (prev_r + JUMP_RADIUS + 2.0);
        let safe_end = b.x - dir * (next_r + JUMP_RADIUS + 2.0);
        let mut last_arc_end = safe_start - dir * JUMP_RADIUS;

        for jx in seg_jumps {
          let within = if dir > 0.0 {
            jx > safe_start && jx < safe_end && jx - JUMP_RADIUS > last_arc_end + 1.0
          } else {
            jx < safe_start && jx > safe_end && jx + JUMP_RADIUS < last_arc_end - 1.0
          };
          if within {
            let p1 = jx - dir * JUMP_RADIUS;
            let p2 = jx + dir * JUMP_RADIUS;
            let sweep = if dir > 0.0 { 1 } else { 0 };
            d.push_str(&format!(
              " L {p1:.2} {:.2} A {JUMP_RADIUS:.1} {JUMP_RADIUS:.1} 0 0 {sweep} {p2:.2} {:.2}",
              a.y, a.y
            ));
            last_arc_end = p2;
          }
        }
      }
    }

    d.push_str(&format!(" L {end_x:.2} {end_y:.2}"));

    if next_r > 0.5 {
      let c = points[seg_idx + 2];
      let next_len = b.distance(c);
      let nux = (c.x - b.x) / next_len;
      let nuy = (c.y - b.y) / next_len;
      let after_x = b.x + nux * next_r;
      let after_y = b.y + nuy * next_r;
      d.push_str(&format!(
        " Q {:.2} {:.2} {after_x:.2} {after_y:.2}",
        b.x, b.y
      ));
    }
  }

  d
}

#[allow(clippy::too_many_arguments)]
fn place_pill_label(
  points: &[Point],
  own_bbox: Rect,
  lw: f64,
  lh: f64,
  canvas_w: f64,
  canvas_h: f64,
  obstacles: &[Obstacle],
  label_avoid_rects: &[Rect],
  placed_labels: &[Rect],
  all_polylines: &[Vec<Point>],
  poly_bboxes: &[Rect],
  own_edge_idx: usize,
) -> Rect {
  let fallback_pt = points.first().copied().unwrap_or_default();
  let mut best_rect = Rect::new(fallback_pt.x - lw * 0.5, fallback_pt.y - lh * 0.5, lw, lh);
  let mut best_score = f64::INFINITY;

  // Pre-filter obstacles, avoid boxes, placed labels, and peer polylines to the local
  // search window around this edge so large diagrams avoid O(E * N) full-canvas rescans.
  let pad_x = lw * 0.5 + 72.0;
  let pad_y = lh * 0.5 + 96.0;
  let search_area = Rect::new(
    own_bbox.x - pad_x,
    own_bbox.y - pad_y,
    own_bbox.w + pad_x * 2.0,
    own_bbox.h + pad_y * 2.0,
  );
  let near_obstacles: Vec<Rect> = obstacles
    .iter()
    .filter(|o| !o.is_container && o.rect.intersects(&search_area))
    .map(|o| o.rect)
    .collect();
  let near_avoids: Vec<Rect> = label_avoid_rects
    .iter()
    .copied()
    .filter(|r| r.intersects(&search_area))
    .collect();
  let near_labels: Vec<Rect> = placed_labels
    .iter()
    .copied()
    .filter(|r| r.intersects(&search_area))
    .collect();
  let near_polylines: Vec<usize> = poly_bboxes
    .iter()
    .enumerate()
    .filter_map(|(ei, bb)| (ei != own_edge_idx && bb.intersects(&search_area)).then_some(ei))
    .collect();

  // Compute total polyline length and each segment's midpoint fraction for preference.
  let seg_lens: Vec<f64> = points.windows(2).map(|w| w[0].distance(w[1])).collect();
  let total_len: f64 = seg_lens.iter().sum::<f64>().max(1.0);

  let mut cum_len = 0.0;
  for (seg_idx, seg) in points.windows(2).enumerate() {
    let len = seg_lens[seg_idx];
    if len < 4.0 {
      cum_len += len;
      continue;
    }
    let is_horiz = (seg[0].y - seg[1].y).abs() < 0.5;
    let t_samples = [0.5, 0.35, 0.65, 0.25, 0.75, 0.15, 0.85];
    let base_perp_offsets: [f64; 11] = [
      0.0, -14.0, 14.0, -26.0, 26.0, -40.0, 40.0, -52.0, 52.0, -64.0, 64.0,
    ];
    let tangent_offsets: [f64; 3] = [0.0, -28.0, 28.0];

    for &t in &t_samples {
      let anchor = Point::new(
        seg[0].x + (seg[1].x - seg[0].x) * t,
        seg[0].y + (seg[1].y - seg[0].y) * t,
      );
      let path_frac = (cum_len + len * t) / total_len;
      let center_bias = (path_frac - 0.5).abs() * 20.0;
      if center_bias >= best_score {
        continue;
      }

      // On short horizontal segments (`len < lw + 12`), adjacent sibling cards pinch the pill.
      // Append exact tight clearance offsets (6px above/below the pinching cards) so the pill
      // hugs the card edge instead of overshooting to coarse ±64px steps or colliding on tall cards.
      let mut perp_buf = [0.0_f64; 13];
      perp_buf[..11].copy_from_slice(&base_perp_offsets);
      let mut perp_len = 11usize;
      if is_horiz && len < lw + 12.0 {
        let probe = Rect::new(anchor.x - lw * 0.5, anchor.y - lh * 0.5, lw, lh);
        let mut min_obs_y = f64::INFINITY;
        let mut max_obs_bot = f64::NEG_INFINITY;
        for obs_rect in &near_obstacles {
          if probe.intersects_with_gap(obs_rect, 4.0) {
            min_obs_y = min_obs_y.min(obs_rect.y);
            max_obs_bot = max_obs_bot.max(obs_rect.bottom());
          }
        }
        if min_obs_y.is_finite() {
          let tight_above = (min_obs_y - lh * 0.5 - 6.0) - anchor.y;
          let tight_below = (max_obs_bot + lh * 0.5 + 6.0) - anchor.y;
          if tight_above.abs() <= 88.0 {
            perp_buf[perp_len] = tight_above;
            perp_len += 1;
          }
          if tight_below.abs() <= 88.0 {
            perp_buf[perp_len] = tight_below;
            perp_len += 1;
          }
        }
      }

      for &off in &perp_buf[..perp_len] {
        let base_off = center_bias + off.abs() * 0.8;
        if base_off >= best_score {
          continue;
        }
        for &toff in &tangent_offsets {
          if toff != 0.0 && off.abs() < 26.0 {
            continue;
          }
          let mut score = base_off + toff.abs() * 0.5;
          if score >= best_score {
            continue;
          }
          let (cx, cy) = if is_horiz {
            (anchor.x + toff, anchor.y + off)
          } else {
            (anchor.x + off, anchor.y + toff)
          };
          let cand = Rect::new(cx - lw * 0.5, cy - lh * 0.5, lw, lh);

          // Keep pills cleanly inside the visible canvas margin.
          if cand.x < 4.0
            || cand.y < 4.0
            || cand.right() > canvas_w - 4.0
            || cand.bottom() > canvas_h - 4.0
          {
            score += 6_000.0;
            if score >= best_score {
              continue;
            }
          }

          // Strong preference for segments long enough to comfortably host the pill.
          if is_horiz && len < lw * 0.75 {
            score += 18.0;
            if score >= best_score {
              continue;
            }
          }

          // Heavy penalty for overlapping any non-container node obstacle.
          for obs_rect in &near_obstacles {
            if cand.intersects_with_gap(obs_rect, 4.0) {
              score += 10_000.0;
              if score >= best_score {
                break;
              }
            }
          }
          if score >= best_score {
            continue;
          }

          // Heavy penalty for overlapping group/composite-state header bars or tabs.
          for avoid in &near_avoids {
            if cand.intersects_with_gap(avoid, 4.0) {
              score += 10_000.0;
              if score >= best_score {
                break;
              }
            }
          }
          if score >= best_score {
            continue;
          }

          // Heavy penalty for overlapping any already-placed pill label.
          for other in &near_labels {
            if cand.intersects_with_gap(other, 4.0) {
              score += 8_000.0;
              if score >= best_score {
                break;
              }
            }
          }
          if score >= best_score {
            continue;
          }

          // Soft penalty for overlapping or crowding other edges' segments.
          let halo = Rect::new(cand.x - 10.0, cand.y - 10.0, cand.w + 20.0, cand.h + 20.0);
          'poly_scan: for &ei in &near_polylines {
            if !poly_bboxes[ei].intersects(&halo) {
              continue;
            }
            for oseg in all_polylines[ei].windows(2) {
              if segment_intersects_rect_interior(oseg[0], oseg[1], cand, 0.5) {
                score += 120.0;
                if score >= best_score {
                  break 'poly_scan;
                }
              } else if segment_intersects_rect_interior(oseg[0], oseg[1], halo, 0.5) {
                score += 8.0;
                if score >= best_score {
                  break 'poly_scan;
                }
              }
            }
          }

          if score < best_score {
            best_score = score;
            best_rect = cand;
          }
        }
      }
    }

    cum_len += len;
  }

  best_rect
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn routes_around_blocking_middle_node_without_penetration() {
    let a = Rect::new(200.0, 40.0, 160.0, 56.0);
    let blocker = Rect::new(190.0, 160.0, 180.0, 64.0);
    let b = Rect::new(200.0, 290.0, 160.0, 56.0);

    let input = RouteInput {
      canvas_width: 600.0,
      canvas_height: 420.0,
      obstacles: vec![
        Obstacle {
          id: "a".into(),
          rect: a,
          is_container: false,
        },
        Obstacle {
          id: "blocker".into(),
          rect: blocker,
          is_container: false,
        },
        Obstacle {
          id: "b".into(),
          rect: b,
          is_container: false,
        },
      ],
      label_avoid_rects: Vec::new(),
      edges: vec![RouteRequest {
        key: "a->b".into(),
        from_id: "a".into(),
        to_id: "b".into(),
        from_rect: a,
        to_rect: b,
        kind: EdgeKind::Main,
        from_side: None,
        to_side: None,
        corridor: None,
        via_rect: None,
        waypoints: Vec::new(),
        label_size: Some((84.0, 22.0)),
        label_dx: 0.0,
        label_dy: 0.0,
        step: Some(1),
      }],
    };

    let out = route_edges(&input);
    assert_eq!(out.edges.len(), 1);
    let edge = &out.edges[0];
    assert!(!edge.used_fallback);
    assert!(edge.svg_path.starts_with("M "));

    // Verify no segment passes through the blocker interior.
    for seg in edge.points.windows(2) {
      assert!(
        !segment_intersects_rect_interior(seg[0], seg[1], blocker, 1.0),
        "edge segment {:?} -> {:?} penetrated blocker",
        seg[0],
        seg[1]
      );
    }

    // Verify placed pill label does not intersect any node.
    let label = edge.label_rect.expect("pill label placed");
    for rect in [a, blocker, b] {
      assert!(
        !label.intersects(&rect),
        "pill label {label:?} overlapped node {rect:?}"
      );
    }
  }

  #[test]
  fn spreads_multiple_incoming_ports_and_emits_jump_bridge_on_crossing() {
    let n1 = Rect::new(40.0, 160.0, 120.0, 48.0);
    let n2 = Rect::new(420.0, 160.0, 120.0, 48.0);
    let top = Rect::new(230.0, 40.0, 120.0, 48.0);
    let bot = Rect::new(230.0, 280.0, 120.0, 48.0);

    // Horizontal edge n1->n2 crosses vertical edge top->bot; also add extra fan-in to bot.
    let top_l = Rect::new(60.0, 40.0, 100.0, 48.0);
    let input = RouteInput {
      canvas_width: 600.0,
      canvas_height: 380.0,
      obstacles: vec![
        Obstacle {
          id: "n1".into(),
          rect: n1,
          is_container: false,
        },
        Obstacle {
          id: "n2".into(),
          rect: n2,
          is_container: false,
        },
        Obstacle {
          id: "top".into(),
          rect: top,
          is_container: false,
        },
        Obstacle {
          id: "bot".into(),
          rect: bot,
          is_container: false,
        },
        Obstacle {
          id: "top_l".into(),
          rect: top_l,
          is_container: false,
        },
      ],
      label_avoid_rects: Vec::new(),
      edges: vec![
        RouteRequest {
          key: "h".into(),
          from_id: "n1".into(),
          to_id: "n2".into(),
          from_rect: n1,
          to_rect: n2,
          kind: EdgeKind::Main,
          from_side: Some(Side::Right),
          to_side: Some(Side::Left),
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
        RouteRequest {
          key: "v".into(),
          from_id: "top".into(),
          to_id: "bot".into(),
          from_rect: top,
          to_rect: bot,
          kind: EdgeKind::Main,
          from_side: Some(Side::Bottom),
          to_side: Some(Side::Top),
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
        RouteRequest {
          key: "fan".into(),
          from_id: "top_l".into(),
          to_id: "bot".into(),
          from_rect: top_l,
          to_rect: bot,
          kind: EdgeKind::Normal,
          from_side: Some(Side::Bottom),
          to_side: Some(Side::Top),
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
      ],
    };

    let out = route_edges(&input);
    // Ports entering `bot`'s Top side must be spread apart.
    let v_end = *out.edges[1].points.last().expect("v end");
    let fan_end = *out.edges[2].points.last().expect("fan end");
    assert!(
      (v_end.x - fan_end.x).abs() >= 16.0,
      "incoming ports on bot should be spread: v={v_end:?}, fan={fan_end:?}"
    );

    // Crossing detected and semicircular bridge arc emitted on horizontal edge `h`.
    assert!(out.crossings >= 1);
    assert!(
      out.edges[0].svg_path.contains(" A 5.0 5.0 "),
      "expected jump bridge arc in horizontal path: {}",
      out.edges[0].svg_path
    );
  }

  #[test]
  fn flags_fallback_when_target_is_completely_walled_in() {
    let a = Rect::new(40.0, 40.0, 80.0, 40.0);
    let b = Rect::new(260.0, 260.0, 80.0, 40.0);
    // Surround `b` completely with thick barrier walls.
    let wall_top = Rect::new(180.0, 180.0, 240.0, 40.0);
    let wall_bot = Rect::new(180.0, 340.0, 240.0, 40.0);
    let wall_left = Rect::new(180.0, 180.0, 40.0, 200.0);
    let wall_right = Rect::new(380.0, 180.0, 40.0, 200.0);

    let input = RouteInput {
      canvas_width: 480.0,
      canvas_height: 420.0,
      obstacles: vec![
        Obstacle {
          id: "a".into(),
          rect: a,
          is_container: false,
        },
        Obstacle {
          id: "b".into(),
          rect: b,
          is_container: false,
        },
        Obstacle {
          id: "wt".into(),
          rect: wall_top,
          is_container: false,
        },
        Obstacle {
          id: "wb".into(),
          rect: wall_bot,
          is_container: false,
        },
        Obstacle {
          id: "wl".into(),
          rect: wall_left,
          is_container: false,
        },
        Obstacle {
          id: "wr".into(),
          rect: wall_right,
          is_container: false,
        },
      ],
      label_avoid_rects: Vec::new(),
      edges: vec![RouteRequest {
        key: "a->b".into(),
        from_id: "a".into(),
        to_id: "b".into(),
        from_rect: a,
        to_rect: b,
        kind: EdgeKind::Normal,
        from_side: None,
        to_side: None,
        corridor: None,
        via_rect: None,
        waypoints: Vec::new(),
        label_size: None,
        label_dx: 0.0,
        label_dy: 0.0,
        step: None,
      }],
    };

    let out = route_edges(&input);
    assert!(out.edges[0].used_fallback);
  }

  #[test]
  fn routes_orthogonally_through_explicit_waypoints_and_avoids_obstacles() {
    let a = Rect::new(40.0, 60.0, 100.0, 48.0);
    let b = Rect::new(40.0, 320.0, 100.0, 48.0);
    let blocker = Rect::new(200.0, 170.0, 100.0, 56.0);
    let wp1 = Point::new(250.0, 110.0);
    let wp2 = Point::new(250.0, 280.0);

    let input = RouteInput {
      canvas_width: 420.0,
      canvas_height: 420.0,
      obstacles: vec![
        Obstacle {
          id: "a".into(),
          rect: a,
          is_container: false,
        },
        Obstacle {
          id: "b".into(),
          rect: b,
          is_container: false,
        },
        Obstacle {
          id: "blocker".into(),
          rect: blocker,
          is_container: false,
        },
      ],
      label_avoid_rects: Vec::new(),
      edges: vec![RouteRequest {
        key: "a->b".into(),
        from_id: "a".into(),
        to_id: "b".into(),
        from_rect: a,
        to_rect: b,
        kind: EdgeKind::Main,
        from_side: None,
        to_side: None,
        corridor: None,
        via_rect: None,
        waypoints: vec![wp1, wp2],
        label_size: None,
        label_dx: 0.0,
        label_dy: 0.0,
        step: None,
      }],
    };

    let out = route_edges(&input);
    let edge = &out.edges[0];
    assert!(!edge.used_fallback);
    assert_eq!(edge.user_waypoints, vec![wp1, wp2]);

    // Every segment must be orthogonal and never penetrate the blocker sitting between wp1 and wp2.
    for seg in edge.points.windows(2) {
      let horiz = (seg[0].y - seg[1].y).abs() < 0.5;
      let vert = (seg[0].x - seg[1].x).abs() < 0.5;
      assert!(
        horiz || vert,
        "non-orthogonal segment {:?} -> {:?}",
        seg[0],
        seg[1]
      );
      assert!(
        !segment_intersects_rect_interior(seg[0], seg[1], blocker, 1.0),
        "waypoint-routed edge penetrated blocker: {:?} -> {:?}",
        seg[0],
        seg[1]
      );
    }

    // Both user waypoints must lie directly on the routed polyline.
    for wp in [wp1, wp2] {
      let on_path = edge.points.windows(2).any(|seg| {
        let on_h = (seg[0].y - seg[1].y).abs() < 0.5
          && (wp.y - seg[0].y).abs() < 1.0
          && wp.x >= seg[0].x.min(seg[1].x) - 1.0
          && wp.x <= seg[0].x.max(seg[1].x) + 1.0;
        let on_v = (seg[0].x - seg[1].x).abs() < 0.5
          && (wp.x - seg[0].x).abs() < 1.0
          && wp.y >= seg[0].y.min(seg[1].y) - 1.0
          && wp.y <= seg[0].y.max(seg[1].y) + 1.0;
        on_h || on_v
      });
      assert!(
        on_path,
        "expected routed polyline {:?} to pass through waypoint {wp:?}",
        edge.points
      );
    }
  }

  #[test]
  fn handles_extreme_canvas_and_waypoint_spans_without_overflow_or_oom() {
    let a = Rect::new(40.0, 40.0, 100.0, 48.0);
    let blocker = Rect::new(40.0, 120.0, 100.0, 48.0);
    let b = Rect::new(40.0, 220.0, 100.0, 48.0);

    // Unvalidated extreme canvas dimensions must disable A* safely and return deterministic fallback.
    let extreme = RouteInput {
      canvas_width: 1e9,
      canvas_height: 1e9,
      obstacles: vec![
        Obstacle {
          id: "a".into(),
          rect: a,
          is_container: false,
        },
        Obstacle {
          id: "blocker".into(),
          rect: blocker,
          is_container: false,
        },
        Obstacle {
          id: "b".into(),
          rect: b,
          is_container: false,
        },
      ],
      label_avoid_rects: Vec::new(),
      edges: vec![RouteRequest {
        key: "a->b".into(),
        from_id: "a".into(),
        to_id: "b".into(),
        from_rect: a,
        to_rect: b,
        kind: EdgeKind::Normal,
        from_side: None,
        to_side: None,
        corridor: None,
        via_rect: None,
        waypoints: Vec::new(),
        label_size: None,
        label_dx: 0.0,
        label_dy: 0.0,
        step: None,
      }],
    };
    let out = route_edges(&extreme);
    assert_eq!(out.edges.len(), 1);
    assert!(out.edges[0].used_fallback);

    // Coarse-step adaptive scaling when cell count exceeds MAX_GRID_CELLS but span is bounded.
    let grid = Grid::new(20_000.0, 20_000.0, &[], &[]);
    assert!(!grid.disabled);
    assert!(grid.step > GRID_STEP);
    assert!((grid.cols as usize) * (grid.rows as usize) <= MAX_GRID_CELLS);
  }

  #[test]
  fn astar_scratch_generation_wrap_remains_exact() {
    let mut scratch = AStarScratch::new();
    let initial = scratch.begin(10);
    assert_eq!(initial, 1);
    scratch.generation = u16::MAX - 1;
    let g1 = scratch.begin(10);
    assert_eq!(g1, u16::MAX);
    scratch.seen_gen[3] = g1;
    let g2 = scratch.begin(10);
    assert_eq!(g2, 1);
    assert_eq!(scratch.seen_gen[3], 0);
  }

  fn edges_have_collinear_overlap(a: &[Point], b: &[Point]) -> bool {
    for sa in a.windows(2) {
      let a_horiz = (sa[0].y - sa[1].y).abs() < 0.5 && (sa[0].x - sa[1].x).abs() > 2.0;
      let a_vert = (sa[0].x - sa[1].x).abs() < 0.5 && (sa[0].y - sa[1].y).abs() > 2.0;
      for sb in b.windows(2) {
        let b_horiz = (sb[0].y - sb[1].y).abs() < 0.5 && (sb[0].x - sb[1].x).abs() > 2.0;
        let b_vert = (sb[0].x - sb[1].x).abs() < 0.5 && (sb[0].y - sb[1].y).abs() > 2.0;
        if a_horiz && b_horiz && (sa[0].y - sb[0].y).abs() < 2.0 {
          let lo = sa[0].x.min(sa[1].x).max(sb[0].x.min(sb[1].x));
          let hi = sa[0].x.max(sa[1].x).min(sb[0].x.max(sb[1].x));
          if hi - lo > 2.0 {
            return true;
          }
        }
        if a_vert && b_vert && (sa[0].x - sb[0].x).abs() < 2.0 {
          let lo = sa[0].y.min(sa[1].y).max(sb[0].y.min(sb[1].y));
          let hi = sa[0].y.max(sa[1].y).min(sb[0].y.max(sb[1].y));
          if hi - lo > 2.0 {
            return true;
          }
        }
      }
    }
    false
  }

  #[test]
  fn direct_parallel_edges_between_same_nodes_do_not_collinearly_overlap() {
    let top_right = Rect::new(420.0, 40.0, 220.0, 64.0);
    let bot_left = Rect::new(60.0, 200.0, 220.0, 64.0);
    let input = RouteInput {
      canvas_width: 720.0,
      canvas_height: 320.0,
      obstacles: vec![
        Obstacle {
          id: "tr".into(),
          rect: top_right,
          is_container: false,
        },
        Obstacle {
          id: "bl".into(),
          rect: bot_left,
          is_container: false,
        },
      ],
      label_avoid_rects: Vec::new(),
      edges: vec![
        RouteRequest {
          key: "tr->bl#1".into(),
          from_id: "tr".into(),
          to_id: "bl".into(),
          from_rect: top_right,
          to_rect: bot_left,
          kind: EdgeKind::Main,
          from_side: None,
          to_side: None,
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: Some(1),
        },
        RouteRequest {
          key: "tr->bl#2".into(),
          from_id: "tr".into(),
          to_id: "bl".into(),
          from_rect: top_right,
          to_rect: bot_left,
          kind: EdgeKind::Dashed,
          from_side: None,
          to_side: None,
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
      ],
    };

    let out = route_edges(&input);
    assert!(!out.edges[0].used_fallback);
    assert!(!out.edges[1].used_fallback);
    assert!(
      !edges_have_collinear_overlap(&out.edges[0].points, &out.edges[1].points),
      "parallel adjacent-layer edges must not collinearly overlap: e0={:?}, e1={:?}",
      out.edges[0].points,
      out.edges[1].points
    );
  }

  #[test]
  fn direct_crossing_edges_between_adjacent_layers_do_not_collinearly_overlap() {
    let top_l = Rect::new(60.0, 40.0, 220.0, 64.0);
    let top_r = Rect::new(420.0, 40.0, 220.0, 64.0);
    let bot_l = Rect::new(60.0, 200.0, 220.0, 64.0);
    let bot_r = Rect::new(420.0, 200.0, 220.0, 64.0);
    let input = RouteInput {
      canvas_width: 720.0,
      canvas_height: 320.0,
      obstacles: vec![
        Obstacle {
          id: "tl".into(),
          rect: top_l,
          is_container: false,
        },
        Obstacle {
          id: "tr".into(),
          rect: top_r,
          is_container: false,
        },
        Obstacle {
          id: "bl".into(),
          rect: bot_l,
          is_container: false,
        },
        Obstacle {
          id: "br".into(),
          rect: bot_r,
          is_container: false,
        },
      ],
      label_avoid_rects: Vec::new(),
      edges: vec![
        RouteRequest {
          key: "tl->br".into(),
          from_id: "tl".into(),
          to_id: "br".into(),
          from_rect: top_l,
          to_rect: bot_r,
          kind: EdgeKind::Main,
          from_side: None,
          to_side: None,
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: Some(1),
        },
        RouteRequest {
          key: "tr->bl".into(),
          from_id: "tr".into(),
          to_id: "bl".into(),
          from_rect: top_r,
          to_rect: bot_l,
          kind: EdgeKind::Normal,
          from_side: None,
          to_side: None,
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
      ],
    };

    let out = route_edges(&input);
    assert!(!out.edges[0].used_fallback);
    assert!(!out.edges[1].used_fallback);
    assert!(
      !edges_have_collinear_overlap(&out.edges[0].points, &out.edges[1].points),
      "crossing adjacent-layer edges must not collinearly overlap: e0={:?}, e1={:?}",
      out.edges[0].points,
      out.edges[1].points
    );
  }

  #[test]
  fn dense_hub_fanout_keeps_clean_direct_z_paths_without_astar_jogs() {
    // 48px-tall hub with 4 Right->Left outgoing edges spreads ports ~10.24px apart (1 grid cell
    // for adjacent pairs). Fixed port stubs must NOT be falsely rejected by middle-channel gap.
    let hub = Rect::new(40.0, 140.0, 120.0, 48.0);
    let targets = [
      ("t0", Rect::new(280.0, 20.0, 120.0, 48.0)),
      ("t1", Rect::new(280.0, 96.0, 120.0, 48.0)),
      ("t2", Rect::new(280.0, 176.0, 120.0, 48.0)),
      ("t3", Rect::new(280.0, 256.0, 120.0, 48.0)),
    ];
    let mut obstacles = vec![Obstacle {
      id: "h".into(),
      rect: hub,
      is_container: false,
    }];
    let mut edges = Vec::new();
    for (id, rect) in targets {
      obstacles.push(Obstacle {
        id: id.into(),
        rect,
        is_container: false,
      });
      edges.push(RouteRequest {
        key: format!("h->{id}"),
        from_id: "h".into(),
        to_id: id.into(),
        from_rect: hub,
        to_rect: rect,
        kind: EdgeKind::Normal,
        from_side: Some(Side::Right),
        to_side: Some(Side::Left),
        corridor: None,
        via_rect: None,
        waypoints: Vec::new(),
        label_size: None,
        label_dx: 0.0,
        label_dy: 0.0,
        step: None,
      });
    }

    let out = route_edges(&RouteInput {
      canvas_width: 480.0,
      canvas_height: 360.0,
      obstacles,
      label_avoid_rects: Vec::new(),
      edges,
    });
    for e in &out.edges {
      assert!(!e.used_fallback);
      assert_eq!(
        e.points.len(),
        4,
        "hub edge {} should stay a clean 3-segment direct Z-path without A* jogs: {:?}",
        e.key,
        e.points
      );
    }
    for i in 0..out.edges.len() {
      for j in (i + 1)..out.edges.len() {
        assert!(
          !edges_have_collinear_overlap(&out.edges[i].points, &out.edges[j].points),
          "hub edges {} and {} must not collinearly overlap",
          out.edges[i].key,
          out.edges[j].key
        );
      }
    }
  }

  #[test]
  fn tight_channel_parallel_edges_stay_direct_without_collinear_overlap() {
    // 40px vertical channel (y=96..136) is narrower than the 56px minimum needed for ±16px
    // offsets with 12px stubs; tight-channel Pass 2 (±8px) keeps both edges clean 4-point Z-paths.
    let top_right = Rect::new(360.0, 40.0, 200.0, 56.0);
    let bot_left = Rect::new(60.0, 136.0, 200.0, 56.0);
    let out = route_edges(&RouteInput {
      canvas_width: 640.0,
      canvas_height: 240.0,
      obstacles: vec![
        Obstacle {
          id: "tr".into(),
          rect: top_right,
          is_container: false,
        },
        Obstacle {
          id: "bl".into(),
          rect: bot_left,
          is_container: false,
        },
      ],
      label_avoid_rects: Vec::new(),
      edges: vec![
        RouteRequest {
          key: "tr->bl#1".into(),
          from_id: "tr".into(),
          to_id: "bl".into(),
          from_rect: top_right,
          to_rect: bot_left,
          kind: EdgeKind::Main,
          from_side: None,
          to_side: None,
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
        RouteRequest {
          key: "tr->bl#2".into(),
          from_id: "tr".into(),
          to_id: "bl".into(),
          from_rect: top_right,
          to_rect: bot_left,
          kind: EdgeKind::Normal,
          from_side: None,
          to_side: None,
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
      ],
    });
    assert!(!out.edges[0].used_fallback && !out.edges[1].used_fallback);
    assert_eq!(out.edges[0].points.len(), 4);
    assert_eq!(out.edges[1].points.len(), 4);
    assert!(
      !edges_have_collinear_overlap(&out.edges[0].points, &out.edges[1].points),
      "tight-channel parallel edges must not overlap: e0={:?}, e1={:?}",
      out.edges[0].points,
      out.edges[1].points
    );
  }

  #[test]
  fn direct_straight_path_detects_subpixel_grid_boundary_collinear_overlap() {
    // Horizontal Z-segment at y=148.1 (rounds to gy=23) vs straight horizontal line at y=147.9
    // (rounds to gy=22) are only 0.2px apart across an 8px grid cell boundary.
    let l1 = Rect::new(40.0, 123.9, 80.0, 48.0);
    let r1 = Rect::new(500.0, 123.9, 80.0, 48.0);
    let t2 = Rect::new(160.0, 40.0, 100.0, 48.0);
    let b2 = Rect::new(340.0, 208.2, 100.0, 48.0);
    let out = route_edges(&RouteInput {
      canvas_width: 640.0,
      canvas_height: 300.0,
      obstacles: vec![
        Obstacle {
          id: "l1".into(),
          rect: l1,
          is_container: false,
        },
        Obstacle {
          id: "r1".into(),
          rect: r1,
          is_container: false,
        },
        Obstacle {
          id: "t2".into(),
          rect: t2,
          is_container: false,
        },
        Obstacle {
          id: "b2".into(),
          rect: b2,
          is_container: false,
        },
      ],
      label_avoid_rects: Vec::new(),
      edges: vec![
        RouteRequest {
          key: "t2->b2".into(),
          from_id: "t2".into(),
          to_id: "b2".into(),
          from_rect: t2,
          to_rect: b2,
          kind: EdgeKind::Main,
          from_side: Some(Side::Bottom),
          to_side: Some(Side::Top),
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
        RouteRequest {
          key: "l1->r1".into(),
          from_id: "l1".into(),
          to_id: "r1".into(),
          from_rect: l1,
          to_rect: r1,
          kind: EdgeKind::Normal,
          from_side: Some(Side::Right),
          to_side: Some(Side::Left),
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
      ],
    });
    assert!(!out.edges[0].used_fallback && !out.edges[1].used_fallback);
    assert!(
      !edges_have_collinear_overlap(&out.edges[0].points, &out.edges[1].points),
      "0.2px grid-boundary near-overlap must be avoided: e0={:?}, e1={:?}",
      out.edges[0].points,
      out.edges[1].points
    );
  }

  #[test]
  fn planar_radial_port_ordering_eliminates_same_column_fan_in_crossings() {
    // Three vertically stacked nodes in column 0 all fan into the Left side of a target
    // in column 1 (whose top sits above the lower two sources). Planar radial sorting
    // orders ports top-to-bottom so the right-angle paths nest concentrically with 0 crossings.
    let s0 = Rect::new(40.0, 200.0, 140.0, 64.0);
    let s1 = Rect::new(40.0, 320.0, 140.0, 64.0);
    let s2 = Rect::new(40.0, 440.0, 140.0, 64.0);
    let dst = Rect::new(340.0, 60.0, 180.0, 96.0);
    let out = route_edges(&RouteInput {
      canvas_width: 600.0,
      canvas_height: 560.0,
      obstacles: vec![
        Obstacle {
          id: "s0".into(),
          rect: s0,
          is_container: false,
        },
        Obstacle {
          id: "s1".into(),
          rect: s1,
          is_container: false,
        },
        Obstacle {
          id: "s2".into(),
          rect: s2,
          is_container: false,
        },
        Obstacle {
          id: "dst".into(),
          rect: dst,
          is_container: false,
        },
      ],
      label_avoid_rects: Vec::new(),
      edges: vec![
        RouteRequest {
          key: "s2->dst".into(),
          from_id: "s2".into(),
          to_id: "dst".into(),
          from_rect: s2,
          to_rect: dst,
          kind: EdgeKind::Normal,
          from_side: Some(Side::Right),
          to_side: Some(Side::Left),
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
        RouteRequest {
          key: "s0->dst".into(),
          from_id: "s0".into(),
          to_id: "dst".into(),
          from_rect: s0,
          to_rect: dst,
          kind: EdgeKind::Normal,
          from_side: Some(Side::Right),
          to_side: Some(Side::Left),
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
        RouteRequest {
          key: "s1->dst".into(),
          from_id: "s1".into(),
          to_id: "dst".into(),
          from_rect: s1,
          to_rect: dst,
          kind: EdgeKind::Normal,
          from_side: Some(Side::Right),
          to_side: Some(Side::Left),
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
      ],
    });

    assert_eq!(
      out.crossings,
      0,
      "same-column radial fan-in should produce 0 crossings, got {}: {:?}",
      out.crossings,
      out
        .edges
        .iter()
        .map(|e| (&e.key, &e.points))
        .collect::<Vec<_>>()
    );
    let dst_y = |key: &str| {
      out
        .edges
        .iter()
        .find(|e| e.key == key)
        .and_then(|e| e.points.last())
        .map(|p| p.y)
        .expect("target port")
    };
    assert!(
      dst_y("s0->dst") < dst_y("s1->dst") && dst_y("s1->dst") < dst_y("s2->dst"),
      "target Left ports must be ordered top-to-bottom matching s0 < s1 < s2"
    );
  }

  #[test]
  fn direct_z_channel_minimizes_crossings_across_candidate_offsets() {
    // Two parallel downward ranks where diagonal + vertical edges share the inter-rank gap.
    // Crossing-aware offset selection keeps the vertical edge off the diagonal's crossbar
    // whenever a zero-crossing horizontal slot exists in the channel.
    let a = Rect::new(60.0, 40.0, 120.0, 56.0);
    let b = Rect::new(260.0, 40.0, 120.0, 56.0);
    let c = Rect::new(460.0, 40.0, 120.0, 56.0);
    let x = Rect::new(60.0, 220.0, 120.0, 56.0);
    let y = Rect::new(260.0, 220.0, 120.0, 56.0);
    let z = Rect::new(460.0, 220.0, 120.0, 56.0);
    let out = route_edges(&RouteInput {
      canvas_width: 660.0,
      canvas_height: 320.0,
      obstacles: vec![
        Obstacle {
          id: "a".into(),
          rect: a,
          is_container: false,
        },
        Obstacle {
          id: "b".into(),
          rect: b,
          is_container: false,
        },
        Obstacle {
          id: "c".into(),
          rect: c,
          is_container: false,
        },
        Obstacle {
          id: "x".into(),
          rect: x,
          is_container: false,
        },
        Obstacle {
          id: "y".into(),
          rect: y,
          is_container: false,
        },
        Obstacle {
          id: "z".into(),
          rect: z,
          is_container: false,
        },
      ],
      label_avoid_rects: Vec::new(),
      edges: vec![
        RouteRequest {
          key: "a->y".into(),
          from_id: "a".into(),
          to_id: "y".into(),
          from_rect: a,
          to_rect: y,
          kind: EdgeKind::Normal,
          from_side: Some(Side::Bottom),
          to_side: Some(Side::Top),
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
        RouteRequest {
          key: "b->z".into(),
          from_id: "b".into(),
          to_id: "z".into(),
          from_rect: b,
          to_rect: z,
          kind: EdgeKind::Normal,
          from_side: Some(Side::Bottom),
          to_side: Some(Side::Top),
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
        RouteRequest {
          key: "a->x".into(),
          from_id: "a".into(),
          to_id: "x".into(),
          from_rect: a,
          to_rect: x,
          kind: EdgeKind::Main,
          from_side: Some(Side::Bottom),
          to_side: Some(Side::Top),
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
        RouteRequest {
          key: "c->z".into(),
          from_id: "c".into(),
          to_id: "z".into(),
          from_rect: c,
          to_rect: z,
          kind: EdgeKind::Main,
          from_side: Some(Side::Bottom),
          to_side: Some(Side::Top),
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
      ],
    });

    assert_eq!(
      out.crossings, 0,
      "crossing-aware Z-channel search should route all 4 planar rank edges with 0 crossings"
    );
    for i in 0..out.edges.len() {
      assert!(!out.edges[i].used_fallback);
      for j in (i + 1)..out.edges.len() {
        assert!(!edges_have_collinear_overlap(
          &out.edges[i].points,
          &out.edges[j].points
        ));
      }
    }
  }

  #[test]
  fn short_horizontal_edge_pill_hugs_tall_nodes_tightly_and_avoids_crowded_side() {
    // Two tall sibling cards (h=104) separated by a 40px horizontal gap: fixed ±64px offsets
    // would collide (`52 + 11 + 4 = 67 > 64`), whereas tight clearance places the pill cleanly
    // 6px from the card border AND prefers the uncrowded bottom side when a peer edge passes above.
    let left = Rect::new(100.0, 160.0, 180.0, 104.0);
    let right = Rect::new(320.0, 160.0, 180.0, 104.0);
    // Upper lane sits 48px above `left`/`right` (typical arch inter-layer gap), so the
    // cross-layer edge routes right across the corridor above `left`/`right`.
    let top_src = Rect::new(120.0, 64.0, 120.0, 48.0);
    let top_dst = Rect::new(360.0, 64.0, 120.0, 48.0);

    let out = route_edges(&RouteInput {
      canvas_width: 640.0,
      canvas_height: 400.0,
      obstacles: vec![
        Obstacle {
          id: "left".into(),
          rect: left,
          is_container: false,
        },
        Obstacle {
          id: "right".into(),
          rect: right,
          is_container: false,
        },
        Obstacle {
          id: "top_src".into(),
          rect: top_src,
          is_container: false,
        },
        Obstacle {
          id: "top_dst".into(),
          rect: top_dst,
          is_container: false,
        },
      ],
      label_avoid_rects: Vec::new(),
      edges: vec![
        // Upper cross-layer edge crowding the space right above `left`/`right`.
        RouteRequest {
          key: "upper".into(),
          from_id: "top_src".into(),
          to_id: "right".into(),
          from_rect: top_src,
          to_rect: right,
          kind: EdgeKind::Normal,
          from_side: Some(Side::Bottom),
          to_side: Some(Side::Top),
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
        RouteRequest {
          key: "short_h".into(),
          from_id: "left".into(),
          to_id: "right".into(),
          from_rect: left,
          to_rect: right,
          kind: EdgeKind::Main,
          from_side: Some(Side::Right),
          to_side: Some(Side::Left),
          corridor: None,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: Some((88.0, 22.0)),
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        },
      ],
    });

    let short_edge = out
      .edges
      .iter()
      .find(|e| e.key == "short_h")
      .expect("short_h edge");
    let lr = short_edge.label_rect.expect("short_h label rect");

    // Zero collision with either sibling card (4px lint gap).
    assert!(
      !lr.intersects_with_gap(&left, 4.0) && !lr.intersects_with_gap(&right, 4.0),
      "pill must not collide with tall sibling cards: {lr:?}"
    );
    // Must pick the uncrowded bottom side tightly hugging the card bottom (gap ~6px).
    assert!(
      lr.y >= left.bottom() + 4.0 && lr.y <= left.bottom() + 10.0,
      "expected pill tightly below sibling cards (y in {}..={}), got {lr:?}",
      left.bottom() + 4.0,
      left.bottom() + 10.0
    );
  }

  #[test]
  fn astar_avoids_port_stub_uturn_micro_jog_when_approaching_off_grid_port() {
    // Reproduces an edge routing around a wide top obstacle (e.g. a subgraph header)
    // into a non-grid-aligned Top port `(244, 408)` whose `end_stub` sits at `(244, 392)`
    // right on the obstacle's +10px soft-clearance edge (`382 + 10 = 392`).
    // Without port-entry direction awareness, A* walks along `y = 400` and steps UP
    // into `(248, 392)` before stitching LEFT to `(244, 392)` and DOWN to `(244, 408)`,
    // forming an ugly 8px `∩` micro-hook right above the arrowhead.
    let src = Rect::new(304.0, 96.0, 216.0, 48.0);
    let hdr = Rect::new(70.8, 360.0, 380.4, 22.0);
    let dst = Rect::new(168.0, 408.0, 152.0, 48.0);

    let out = route_edges(&RouteInput {
      canvas_width: 600.0,
      canvas_height: 520.0,
      obstacles: vec![
        Obstacle {
          id: "src".into(),
          rect: src,
          is_container: false,
        },
        Obstacle {
          id: "hdr".into(),
          rect: hdr,
          is_container: false,
        },
        Obstacle {
          id: "dst".into(),
          rect: dst,
          is_container: false,
        },
      ],
      label_avoid_rects: Vec::new(),
      edges: vec![RouteRequest {
        key: "src->dst".into(),
        from_id: "src".into(),
        to_id: "dst".into(),
        from_rect: src,
        to_rect: dst,
        kind: EdgeKind::Normal,
        from_side: Some(Side::Bottom),
        to_side: Some(Side::Top),
        corridor: None,
        via_rect: None,
        waypoints: Vec::new(),
        label_size: None,
        label_dx: 0.0,
        label_dy: 0.0,
        step: None,
      }],
    });

    let edge = &out.edges[0];
    assert!(!edge.used_fallback);
    // Final entry into Top port must not be preceded by an upward U-turn micro-jog
    // (i.e. going UP at `goal` right before stepping horizontally 4px and DOWN into `dst`).
    let has_top_uturn_hook = edge.points.windows(4).any(|w| {
      let up_into_stub = (w[0].x - w[1].x).abs() < 0.5 && w[1].y < w[0].y - 1.0;
      let tiny_horiz = (w[1].y - w[2].y).abs() < 0.5 && (w[1].x - w[2].x).abs() <= 8.0;
      let down_into_port = (w[2].x - w[3].x).abs() < 0.5 && w[3].y > w[2].y + 1.0;
      up_into_stub && tiny_horiz && down_into_port
    });
    assert!(
      !has_top_uturn_hook,
      "edge entering Top port must not form a U-turn micro-hook: {:?}",
      edge.points
    );
  }

  #[test]
  fn orthogonal_bus_bundles_congested_fanout_and_fanin_with_fewer_tracks_and_bends() {
    let total_bends = |out: &RoutingOutput| -> usize {
      out
        .edges
        .iter()
        .map(|e| e.points.len().saturating_sub(2))
        .sum()
    };
    let distinct_horiz_rails = |out: &RoutingOutput| -> usize {
      let mut ys: Vec<i64> = Vec::new();
      for e in &out.edges {
        for seg in e.points.windows(2) {
          if (seg[0].y - seg[1].y).abs() < 0.5 && (seg[0].x - seg[1].x).abs() > 4.0 {
            let yq = (seg[0].y * 10.0).round() as i64;
            if !ys.contains(&yq) {
              ys.push(yq);
            }
          }
        }
      }
      ys.len()
    };

    // 1. High-fan-out hub (1 -> 5) in an inter-layer channel (gap = 72px):
    //    Without bus: 5 distinct staggered rails / A* detours; with bus: 1 shared trunk & 1 rail.
    let hub = Rect::new(360.0, 40.0, 160.0, 56.0);
    let peers = [
      ("s0", Rect::new(40.0, 168.0, 120.0, 56.0)),
      ("s1", Rect::new(200.0, 168.0, 120.0, 56.0)),
      ("s2", Rect::new(380.0, 168.0, 120.0, 56.0)),
      ("s3", Rect::new(560.0, 168.0, 120.0, 56.0)),
      ("s4", Rect::new(720.0, 168.0, 120.0, 56.0)),
    ];
    let mut obstacles = vec![Obstacle {
      id: "hub".into(),
      rect: hub,
      is_container: false,
    }];
    let mut fanout_edges = Vec::new();
    for (id, rect) in peers {
      obstacles.push(Obstacle {
        id: id.into(),
        rect,
        is_container: false,
      });
      fanout_edges.push(RouteRequest {
        key: format!("hub->{id}"),
        from_id: "hub".into(),
        to_id: id.into(),
        from_rect: hub,
        to_rect: rect,
        kind: EdgeKind::Normal,
        from_side: Some(Side::Bottom),
        to_side: Some(Side::Top),
        corridor: None,
        via_rect: None,
        waypoints: Vec::new(),
        label_size: None,
        label_dx: 0.0,
        label_dy: 0.0,
        step: None,
      });
    }
    let fanout_input = RouteInput {
      canvas_width: 900.0,
      canvas_height: 280.0,
      obstacles: obstacles.clone(),
      label_avoid_rects: Vec::new(),
      edges: fanout_edges,
    };

    let without_bus = route_edges_impl(&fanout_input, false);
    let with_bus = route_edges(&fanout_input);
    assert_eq!(with_bus.crossings, 0);
    assert!(with_bus.edges.iter().all(|e| !e.used_fallback));
    assert_eq!(
      distinct_horiz_rails(&with_bus),
      1,
      "all 5 fan-out edges must merge onto a single shared horizontal bus rail"
    );
    assert!(
      distinct_horiz_rails(&without_bus) >= 2,
      "baseline without bus should stagger onto >= 2 rails, got {}",
      distinct_horiz_rails(&without_bus)
    );
    assert!(
      total_bends(&with_bus) <= total_bends(&without_bus),
      "bus bends ({}) must not exceed non-bus bends ({})",
      total_bends(&with_bus),
      total_bends(&without_bus)
    );
    // All 5 edges share the exact same hub exit port at hub center (vs 5 spread ports without bus).
    let first_start = with_bus.edges[0].points[0];
    assert!((first_start.x - hub.center_x()).abs() < 0.5);
    assert!(
      with_bus
        .edges
        .iter()
        .all(|e| (e.points[0].x - first_start.x).abs() < 0.1)
    );

    // 1b. Asymmetric narrow-channel fan-out (48px vertical gap, hub on left fanning to 5 peers):
    //     Without bus: channel cannot hold 5 staggered rails so outer edges spill to multi-bend A* detours;
    //     With bus: collapses onto 1 clean shared rail with strictly fewer bends and 0 crossings.
    let tight_hub = Rect::new(40.0, 40.0, 140.0, 56.0);
    let tight_peers = [
      ("p0", Rect::new(40.0, 144.0, 140.0, 56.0)),
      ("p1", Rect::new(220.0, 144.0, 120.0, 56.0)),
      ("p2", Rect::new(380.0, 144.0, 120.0, 56.0)),
      ("p3", Rect::new(540.0, 144.0, 120.0, 56.0)),
      ("p4", Rect::new(700.0, 144.0, 120.0, 56.0)),
    ];
    let mut tight_obs = vec![Obstacle {
      id: "th".into(),
      rect: tight_hub,
      is_container: false,
    }];
    let mut tight_edges = Vec::new();
    for (id, rect) in tight_peers {
      tight_obs.push(Obstacle {
        id: id.into(),
        rect,
        is_container: false,
      });
      tight_edges.push(RouteRequest {
        key: format!("th->{id}"),
        from_id: "th".into(),
        to_id: id.into(),
        from_rect: tight_hub,
        to_rect: rect,
        kind: EdgeKind::Normal,
        from_side: Some(Side::Bottom),
        to_side: Some(Side::Top),
        corridor: None,
        via_rect: None,
        waypoints: Vec::new(),
        label_size: None,
        label_dx: 0.0,
        label_dy: 0.0,
        step: None,
      });
    }
    let tight_input = RouteInput {
      canvas_width: 860.0,
      canvas_height: 260.0,
      obstacles: tight_obs,
      label_avoid_rects: Vec::new(),
      edges: tight_edges,
    };
    let tight_no_bus = route_edges_impl(&tight_input, false);
    let tight_with_bus = route_edges(&tight_input);
    assert_eq!(tight_with_bus.crossings, 0);
    assert_eq!(distinct_horiz_rails(&tight_with_bus), 1);
    assert!(
      distinct_horiz_rails(&tight_no_bus) >= 3,
      "tight asymmetric fan-out without bus uses >= 3 staggered tracks, got {}",
      distinct_horiz_rails(&tight_no_bus)
    );
    assert!(
      total_bends(&tight_with_bus) < total_bends(&tight_no_bus),
      "tight bus bends ({}) must strictly beat non-bus A* detours ({})",
      total_bends(&tight_with_bus),
      total_bends(&tight_no_bus)
    );

    // 2. High-fan-in hub (5 -> 1) merges onto a single shared incoming rail & single center port.
    let sink = Rect::new(360.0, 296.0, 160.0, 56.0);
    let mut fanin_obs = obstacles.clone();
    fanin_obs.push(Obstacle {
      id: "sink".into(),
      rect: sink,
      is_container: false,
    });
    let fanin_edges: Vec<RouteRequest> = peers
      .iter()
      .map(|(id, rect)| RouteRequest {
        key: format!("{id}->sink"),
        from_id: (*id).into(),
        to_id: "sink".into(),
        from_rect: *rect,
        to_rect: sink,
        kind: EdgeKind::Normal,
        from_side: Some(Side::Bottom),
        to_side: Some(Side::Top),
        corridor: None,
        via_rect: None,
        waypoints: Vec::new(),
        label_size: None,
        label_dx: 0.0,
        label_dy: 0.0,
        step: None,
      })
      .collect();
    let fanin_out = route_edges(&RouteInput {
      canvas_width: 900.0,
      canvas_height: 400.0,
      obstacles: fanin_obs,
      label_avoid_rects: Vec::new(),
      edges: fanin_edges,
    });
    assert_eq!(fanin_out.crossings, 0);
    assert!(fanin_out.edges.iter().all(|e| !e.used_fallback));
    assert_eq!(distinct_horiz_rails(&fanin_out), 1);
    let sink_port = *fanin_out.edges[0].points.last().expect("sink port");
    assert!((sink_port.x - sink.center_x()).abs() < 0.5);
    assert!(
      fanin_out
        .edges
        .iter()
        .all(|e| (e.points.last().expect("end").x - sink_port.x).abs() < 0.1)
    );

    // 3. Guard: mixed EdgeKinds (Main + Dashed + Error) must NOT merge onto a single rail.
    let mut mixed_input = fanout_input.clone();
    mixed_input.edges[0].kind = EdgeKind::Main;
    mixed_input.edges[1].kind = EdgeKind::Main;
    mixed_input.edges[2].kind = EdgeKind::Dashed;
    mixed_input.edges[3].kind = EdgeKind::Error;
    mixed_input.edges[4].kind = EdgeKind::Error;
    let mixed_out = route_edges(&mixed_input);
    assert!(
      distinct_horiz_rails(&mixed_out) >= 2,
      "mixed edge kinds must stay visually separated"
    );

    // 4. Guard: obstacle blocking the bus rail atomically rejects bus and falls back to obstacle-free A*.
    let mut blocked_input = fanout_input;
    for obs in &mut blocked_input.obstacles {
      if obs.id != "hub" {
        obs.rect.y += 40.0;
      }
    }
    for e in &mut blocked_input.edges {
      e.to_rect.y += 40.0;
    }
    blocked_input.canvas_height = 340.0;
    let blocker_rect = Rect::new(280.0, 132.0, 320.0, 40.0);
    blocked_input.obstacles.push(Obstacle {
      id: "blocker".into(),
      rect: blocker_rect,
      is_container: false,
    });
    let blocked_out = route_edges(&blocked_input);
    for e in &blocked_out.edges {
      assert!(!e.used_fallback);
      for seg in e.points.windows(2) {
        assert!(
          !segment_intersects_rect_interior(seg[0], seg[1], blocker_rect, 0.5),
          "blocked bus must fall back cleanly without penetrating blocker: {:?}",
          e.points
        );
      }
    }
  }

  #[test]
  fn outer_corridor_edge_routes_around_interior_traffic_with_zero_crossings() {
    // Models DF-03: an upper-center node (`envoy`) linking to a bottom-wide node (`otel`)
    // via `corridor: Left` while 3 interior edges run between the middle layers.
    let sidebar = Rect::new(32.0, 120.0, 128.0, 500.0);
    let cf = Rect::new(224.0, 136.0, 336.0, 64.0);
    let envoy = Rect::new(616.0, 136.0, 336.0, 64.0);
    let api = Rect::new(224.0, 272.0, 336.0, 72.0);
    let agent = Rect::new(616.0, 272.0, 336.0, 72.0);
    let pg = Rect::new(504.0, 408.0, 288.0, 72.0);
    let otel = Rect::new(336.0, 552.0, 896.0, 64.0);

    let obstacles = vec![
      Obstacle {
        id: "__sidebar".into(),
        rect: sidebar,
        is_container: false,
      },
      Obstacle {
        id: "cf".into(),
        rect: cf,
        is_container: false,
      },
      Obstacle {
        id: "envoy".into(),
        rect: envoy,
        is_container: false,
      },
      Obstacle {
        id: "api".into(),
        rect: api,
        is_container: false,
      },
      Obstacle {
        id: "agent".into(),
        rect: agent,
        is_container: false,
      },
      Obstacle {
        id: "pg".into(),
        rect: pg,
        is_container: false,
      },
      Obstacle {
        id: "otel".into(),
        rect: otel,
        is_container: false,
      },
    ];
    let mk_edge =
      |from: &str, to: &str, fr: Rect, tr: Rect, kind: EdgeKind, corridor: Option<Corridor>| {
        RouteRequest {
          key: format!("{from}->{to}"),
          from_id: from.into(),
          to_id: to.into(),
          from_rect: fr,
          to_rect: tr,
          kind,
          from_side: None,
          to_side: None,
          corridor,
          via_rect: None,
          waypoints: Vec::new(),
          label_size: None,
          label_dx: 0.0,
          label_dy: 0.0,
          step: None,
        }
      };

    let input = RouteInput {
      canvas_width: 1440.0,
      canvas_height: 676.0,
      obstacles,
      label_avoid_rects: Vec::new(),
      edges: vec![
        mk_edge("envoy", "api", envoy, api, EdgeKind::Main, None),
        mk_edge("api", "agent", api, agent, EdgeKind::Main, None),
        mk_edge("api", "pg", api, pg, EdgeKind::Normal, None),
        mk_edge(
          "envoy",
          "otel",
          envoy,
          otel,
          EdgeKind::Dashed,
          Some(Corridor::Left),
        ),
      ],
    };

    let out = route_edges(&input);
    assert_eq!(
      out.crossings, 0,
      "corridor: Left edge must detour through the clear left lane instead of slicing interior edges"
    );
    let corr_edge = out
      .edges
      .iter()
      .find(|e| e.key == "envoy->otel")
      .expect("envoy->otel edge");
    assert!(!corr_edge.used_fallback);
    assert!(
      corr_edge
        .points
        .iter()
        .all(|p| p.x >= sidebar.right() && p.x <= 1440.0),
      "corridor edge must stay inside canvas and right of layer sidebar: {:?}",
      corr_edge.points
    );
  }
}
