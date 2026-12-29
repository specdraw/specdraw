//! Line-jump crossing arcs, rounded orthogonal SVG path emission, and
//! collision-free pill label placement.

use crate::geometry::{Point, Rect, proper_orthogonal_crossing, segment_intersects_rect_interior};

use super::{CORNER_RADIUS, JUMP_RADIUS, Obstacle};

/// Jump coordinate attached to a specific horizontal segment index of an edge.
#[derive(Debug, Clone, Copy)]
pub(super) struct SegmentJump {
  seg_idx: usize,
  x: f64,
}

pub(super) fn polyline_bbox(points: &[Point]) -> Rect {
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

pub(super) fn compute_line_jumps(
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
pub(super) fn build_svg_orthogonal_path(points: &[Point], jumps: &[SegmentJump]) -> String {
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
pub(super) fn place_pill_label(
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
