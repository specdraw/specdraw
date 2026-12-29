//! 8px-grid occupancy representation, A* directional search, direct-path
//! heuristics, and waypoint-guided single-edge routing.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::geometry::{
  GRID_STEP, Point, Rect, proper_orthogonal_crossing, segment_intersects_rect_interior,
};
use crate::ir::{Corridor, Side};

use super::svg_labels::polyline_bbox;
use super::{
  GRID_MARGIN_CELLS, MAX_GRID_CELLS, MAX_GRID_SPAN_PX, Obstacle, PORT_STUB_PX, RouteRequest,
  simplify_polyline, stub_point,
};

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

pub(super) struct AStarScratch {
  pub(super) generation: u16,
  pub(super) seen_gen: Vec<u16>,
  best_g: Vec<i32>,
  came_from: Vec<u32>,
  heap: BinaryHeap<AStarState>,
}

impl AStarScratch {
  pub(super) fn new() -> Self {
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
  pub(super) fn begin(&mut self, total_states: usize) -> u16 {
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

pub(super) struct Grid {
  min_x: f64,
  min_y: f64,
  canvas_w: f64,
  canvas_h: f64,
  pub(super) step: f64,
  pub(super) cols: i32,
  pub(super) rows: i32,
  pub(super) disabled: bool,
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

  pub(super) fn new(
    canvas_w: f64,
    canvas_h: f64,
    obstacles: &[Obstacle],
    edges: &[RouteRequest],
  ) -> Self {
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

  pub(super) fn in_bounds(&self, gx: i32, gy: i32) -> bool {
    !self.disabled && gx >= 0 && gx < self.cols && gy >= 0 && gy < self.rows
  }

  fn idx(&self, gx: i32, gy: i32) -> usize {
    (gy as usize) * (self.cols as usize) + (gx as usize)
  }

  pub(super) fn record_path(&mut self, points: &[Point]) {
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

#[allow(clippy::too_many_arguments)]
pub(super) fn route_via_waypoints(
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

pub(super) fn is_polyline_obstacle_free(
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
pub(super) fn route_single(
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
pub(super) fn has_collinear_overlap(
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

pub(super) fn count_polyline_crossings(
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
pub(super) fn try_clean_direct_path(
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
pub(super) fn astar_search(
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
