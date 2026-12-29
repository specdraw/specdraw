//! Congestion-aware orthogonal bus / trunk bundling for high-fan-out and
//! high-fan-in hubs.

use std::collections::{HashMap, HashSet};

use crate::geometry::{GRID_STEP, Point, Rect};
use crate::ir::{EdgeKind, Side};

use super::grid::{count_polyline_crossings, has_collinear_overlap, is_polyline_obstacle_free};
use super::{
  Obstacle, PORT_STUB_PX, RouteRequest, allocate_ports_with_buses, edge_priority, opposite_side,
  simplify_polyline,
};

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
pub(super) enum BusDirection {
  FanOut,
  FanIn,
}

#[derive(Debug, Clone)]
pub(super) struct BusGroup {
  pub(super) hub_id: String,
  pub(super) hub_side: Side,
  pub(super) direction: BusDirection,
  pub(super) kind: EdgeKind,
  pub(super) edge_indices: Vec<usize>,
}

pub(super) fn discover_valid_buses(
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

pub(super) type BusMemberPath = (usize, Vec<Point>);

pub(super) fn route_bus_group(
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
