use crate::geometry::{GRID_STEP, segment_intersects_rect_interior};

use super::grid::*;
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
