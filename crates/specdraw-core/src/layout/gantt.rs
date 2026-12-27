//! Diagram 9: Publication-Grade Gantt / Engineering Roadmap (`kind: "gantt"`).
//!
//! Pure-Rust deterministic timeline layout & pure-SVG renderer featuring:
//! - Exact `cosmic-text` task label & bar caption measurement (zero `<foreignObject>`),
//! - Auto-scaled dual-tier time axis (`Day` / `Week` / `Month` / `Quarter`) with weekend bands,
//! - Horizontal section swimlanes with accent rails & alternating row tints,
//! - Status-aware rounded task bars (`planned`, `active`, `done`, `critical`), WCAG-AA progress
//!   fill + bottom progress rail, and rotated `milestone` diamonds,
//! - 8px-grid A* obstacle-avoiding orthogonal dependency arrows with full inline/override styling,
//! - Vertical dashed `today` baseline with header pill, and all 5 visual themes.

use std::collections::{HashMap, HashSet};

use crate::geometry::{Point, Rect, snap_to_grid};
use crate::ir::gantt_time::{
  CivilDate, DEFAULT_GANTT_START_DATE, format_duration_compact, parse_duration_days,
};
use crate::ir::{
  DiagramKind, Document, EffectiveGanttEdge, GanttDiagram, GanttTask, GanttTaskStatus,
  GanttTickUnit, ResolvedOverrides, Side, Tone,
};
use crate::lint::{LintEdge, LintGroup, LintLabel, LintNode, LintScene, TextBoxCheck};
use crate::render::RenderTarget;
use crate::render::svg::{
  EdgeFlowState, EdgeVisual, SvgCanvas, auto_contrast_ink, measure_header_height,
};
use crate::routing::{Obstacle, RouteInput, RouteRequest, route_edges};
use crate::text::{
  FontWeight, ShapedText, TextAlign, TextEngine, TextRenderMode, TextStyle, xml_escape,
};
use crate::theme::ResolvedTheme;

const SECTION_TONE_CYCLE: [Tone; 6] = [
  Tone::Blue,
  Tone::Teal,
  Tone::Purple,
  Tone::Amber,
  Tone::Green,
  Tone::Slate,
];

const LEFT_COL_MIN_W: f64 = 180.0;
const LEFT_COL_MAX_W: f64 = 272.0;
const LEFT_PAD_X: f64 = 16.0;
const AXIS_MAJOR_H: f64 = 24.0;
const AXIS_MINOR_H: f64 = 28.0;
const AXIS_HDR_H: f64 = AXIS_MAJOR_H + AXIS_MINOR_H;
const SECTION_HDR_H: f64 = 32.0;
const MIN_ROW_H: f64 = 48.0;
const BAR_H: f64 = 26.0;
const MILESTONE_HALF: f64 = 10.0;
const PLOT_PAD_LEFT: f64 = 32.0;
const PLOT_PAD_RIGHT_BASE: f64 = 52.0;
const LEGEND_H: f64 = 34.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResolvedTickScale {
  Day,
  Week,
  Month,
  Quarter,
}

#[derive(Debug, Clone)]
struct MajorBand {
  label: String,
  start_day: f64,
  end_day: f64,
}

#[derive(Debug, Clone)]
struct MinorTick {
  label: String,
  day: f64,
  is_major_boundary: bool,
}

struct VisualSectionBand {
  id: Option<String>,
  title: Option<String>,
  tone: Tone,
  task_indices: Vec<usize>,
  y: f64,
  header_h: f64,
  height: f64,
  title_shaped: Option<ShapedText>,
}

struct PlacedTask<'a> {
  task: &'a GanttTask,
  tone: Tone,
  row_y: f64,
  row_h: f64,
  row_in_section: usize,
  rect: Rect,
  label_shaped: ShapedText,
  caption_shaped: Option<ShapedText>,
  caption_inside: bool,
  caption_rect: Option<Rect>,
}

/// Layouts, routes, lints, and renders a `gantt` diagram in `BrowserClean` and `UsvgExact` modes.
pub fn render_gantt(
  doc: &Document,
  gantt: &GanttDiagram,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
  target: RenderTarget,
) -> (String, String, LintScene) {
  let padding = f64::from(doc.canvas.padding);

  let task_label_style = TextStyle::sans(
    theme.typography.node_subtitle_size + 0.5,
    theme.typography.node_subtitle_line_height + 1.0,
    FontWeight::Regular,
  );
  let section_style = TextStyle::sans(
    theme.typography.group_title_size,
    theme.typography.group_title_line_height,
    FontWeight::Bold,
  );
  let badge_style = TextStyle::sans(
    theme.typography.badge_size,
    theme.typography.badge_line_height,
    FontWeight::Bold,
  );
  let axis_major_style = TextStyle::sans(
    theme.typography.badge_size + 0.5,
    theme.typography.badge_line_height + 1.0,
    FontWeight::Bold,
  );
  let axis_minor_style = TextStyle::mono(
    theme.typography.badge_size - 0.5,
    theme.typography.badge_line_height,
    FontWeight::Regular,
  );
  let edge_label_style = TextStyle::sans(
    theme.typography.edge_label_size,
    theme.typography.edge_label_line_height,
    FontWeight::Regular,
  );

  // 1. Resolve deterministic task start/end epoch days.
  let intervals = resolve_task_intervals(gantt);
  let today_date = gantt.today.as_deref().and_then(CivilDate::parse_iso);
  let today_day = today_date.map(|d| d.to_epoch_days() as f64);

  let mut min_day = f64::INFINITY;
  let mut max_day = f64::NEG_INFINITY;
  for &(s, e) in &intervals {
    min_day = min_day.min(s);
    max_day = max_day.max(e);
  }
  if let Some(td) = today_day
    && min_day.is_finite()
    && max_day.is_finite()
    && td >= min_day - 90.0
    && td <= max_day + 90.0
  {
    min_day = min_day.min(td);
    max_day = max_day.max(td);
  }
  if !min_day.is_finite() || !max_day.is_finite() {
    let base = DEFAULT_GANTT_START_DATE.to_epoch_days() as f64;
    min_day = base;
    max_day = base + 14.0;
  }
  if max_day <= min_day {
    max_day = min_day + 7.0;
  }
  let raw_span_days = (max_day - min_day).max(1.0);
  let scale = resolve_tick_scale(gantt.tick_unit, raw_span_days);

  let (pad_left_days, pad_right_days) = match scale {
    ResolvedTickScale::Day => (1.0, 2.0_f64.max((raw_span_days * 0.10).ceil())),
    ResolvedTickScale::Week => (2.0, 4.0_f64.max((raw_span_days * 0.08).ceil())),
    ResolvedTickScale::Month => (4.0, 8.0_f64.max((raw_span_days * 0.08).ceil())),
    ResolvedTickScale::Quarter => (8.0, 14.0_f64.max((raw_span_days * 0.08).ceil())),
  };
  let axis_start_day = (min_day - pad_left_days).floor();
  let axis_end_day = (max_day + pad_right_days).ceil();
  let axis_span_days = (axis_end_day - axis_start_day).max(1.0);

  // 2. Group tasks into section bands and measure left-column task labels.
  let mut bands = build_section_bands(gantt, section_style, text_engine);
  let mut task_labels: Vec<ShapedText> = Vec::with_capacity(gantt.tasks.len());
  let mut max_label_w = 120.0_f64;
  let mut row_heights: Vec<f64> = Vec::with_capacity(gantt.tasks.len());

  for task in &gantt.tasks {
    let shaped = text_engine.shape(
      &task.label,
      task_label_style,
      Some((LEFT_COL_MAX_W - LEFT_PAD_X * 2.0 - 16.0) as f32),
    );
    max_label_w = max_label_w.max(f64::from(shaped.max_line_width));
    let rh = snap_to_grid((f64::from(shaped.total_height) + 24.0).max(MIN_ROW_H));
    task_labels.push(shaped);
    row_heights.push(rh);
  }
  let left_col_w =
    snap_to_grid((max_label_w + LEFT_PAD_X * 2.0 + 18.0).clamp(LEFT_COL_MIN_W, LEFT_COL_MAX_W));

  // Compute chart body height before choosing balanced canvas width.
  let mut body_h = AXIS_HDR_H;
  for band in &mut bands {
    band.header_h = if band.title.is_some() {
      SECTION_HDR_H
    } else {
      0.0
    };
    let tasks_h: f64 = if band.task_indices.is_empty() {
      MIN_ROW_H * 0.6
    } else {
      band.task_indices.iter().map(|&idx| row_heights[idx]).sum()
    };
    band.height = band.header_h + tasks_h;
    body_h += band.height;
  }

  let est_header_h = measure_header_height(&doc.meta, 1120, padding, theme, text_engine);
  let est_total_h = est_header_h + 6.0 + body_h + 14.0 + LEGEND_H + padding;

  // Estimate extra right padding needed for milestone date labels near the right edge.
  let mut plot_pad_right = PLOT_PAD_RIGHT_BASE;
  for (i, task) in gantt.tasks.iter().enumerate() {
    if task.status == GanttTaskStatus::Milestone {
      let caption = milestone_caption(task, intervals[i].0);
      let (cw, _) = text_engine.measure_natural(&caption, badge_style);
      let frac = (intervals[i].0 - axis_start_day) / axis_span_days;
      if frac > 0.78 {
        plot_pad_right = plot_pad_right.max(f64::from(cw) + 28.0);
      }
    }
  }

  // Choose balanced canvas width targeting aspect ratio ~1.72 (well inside 0.45..=2.60).
  let min_timeline_w = match scale {
    ResolvedTickScale::Day => ((axis_span_days * 34.0).clamp(480.0, 960.0)).max(480.0),
    ResolvedTickScale::Week => (((axis_span_days / 7.0) * 64.0).clamp(520.0, 980.0)).max(520.0),
    ResolvedTickScale::Month => (((axis_span_days / 30.0) * 84.0).clamp(520.0, 980.0)).max(520.0),
    ResolvedTickScale::Quarter => {
      (((axis_span_days / 90.0) * 110.0).clamp(520.0, 980.0)).max(520.0)
    }
  };
  let target_w = (est_total_h * 1.72).clamp(800.0, 1340.0);
  let natural_w = snap_to_grid(
    (left_col_w + min_timeline_w + padding * 2.0)
      .max(target_w)
      .min((est_total_h * 2.35).max(860.0)),
  );
  let base_canvas_w_u32 = doc
    .canvas
    .width
    .map(|w| w.max(snap_to_grid(left_col_w + 420.0 + padding * 2.0) as u32))
    .unwrap_or(natural_w as u32);
  let header_bottom =
    measure_header_height(&doc.meta, base_canvas_w_u32, padding, theme, text_engine);

  let mut chart_x = padding;
  let mut chart_y = snap_to_grid(header_bottom + 4.0);
  let mut chart_w = (f64::from(base_canvas_w_u32) - padding * 2.0).max(left_col_w + 420.0);
  let timeline_w = (chart_w - left_col_w).max(420.0);
  let mut plot_x0 = chart_x + left_col_w + PLOT_PAD_LEFT;
  let plot_w = (timeline_w - PLOT_PAD_LEFT - plot_pad_right).max(260.0);

  let day_to_x_base = |day: f64| -> f64 {
    ((plot_x0 + ((day - axis_start_day) / axis_span_days) * plot_w) * 2.0).round() * 0.5
  };

  // Pre-scan incident edges so milestones and narrow task bars place external captions
  // cleanly away from outgoing right-side stubs and incoming left-side arrowheads.
  let effective_deps = gantt.effective_dependencies();
  let outgoing_set: HashSet<&str> = effective_deps.iter().map(|d| d.from.as_str()).collect();
  let incoming_set: HashSet<&str> = effective_deps.iter().map(|d| d.to.as_str()).collect();

  // 3. Position every section band and task bar / milestone diamond.
  let mut cursor_y = chart_y + AXIS_HDR_H;
  let mut placed_tasks: Vec<PlacedTask<'_>> = Vec::with_capacity(gantt.tasks.len());
  let mut task_pos_map: HashMap<String, usize> = HashMap::with_capacity(gantt.tasks.len());

  for band in &mut bands {
    band.y = cursor_y;
    cursor_y += band.header_h;
    if band.task_indices.is_empty() {
      cursor_y += band.height - band.header_h;
      continue;
    }
    for (local_row, &tidx) in band.task_indices.iter().enumerate() {
      let task = &gantt.tasks[tidx];
      let (s_day, e_day) = intervals[tidx];
      let rh = row_heights[tidx];
      let row_y = cursor_y;
      let row_cy = row_y + rh * 0.5;
      cursor_y += rh;

      let tone = overrides
        .nodes
        .get(&task.id)
        .and_then(|o| o.tone)
        .or(task.tone)
        .unwrap_or_else(|| match task.status {
          GanttTaskStatus::Critical => Tone::Red,
          GanttTaskStatus::Done if band.id.is_none() => Tone::Green,
          _ => band.tone,
        });

      let ov = overrides.nodes.get(&task.id);
      let mut rect = if task.status == GanttTaskStatus::Milestone {
        let mx = day_to_x_base(s_day);
        Rect::new(
          mx - MILESTONE_HALF,
          row_cy - MILESTONE_HALF,
          MILESTONE_HALF * 2.0,
          MILESTONE_HALF * 2.0,
        )
      } else {
        let bx0 = day_to_x_base(s_day);
        let bx1 = day_to_x_base(e_day);
        let natural_bar_w = (bx1 - bx0).max(26.0);
        let bar_w = ov.and_then(|o| o.width).unwrap_or(natural_bar_w).max(20.0);
        Rect::new(bx0, row_cy - BAR_H * 0.5, bar_w, BAR_H)
      };

      if let Some(o) = ov {
        if let Some(px) = o.x {
          rect.x = px + o.dx;
        } else {
          rect.x += o.dx;
        }
        if let Some(py) = o.y {
          rect.y = py + o.dy;
        } else {
          rect.y += o.dy;
        }
      }

      // Compute concise bar / milestone caption.
      let caption_text = if task.status == GanttTaskStatus::Milestone {
        Some(milestone_caption(task, s_day))
      } else {
        task_bar_caption(task, e_day - s_day)
      };

      let caption_shaped = caption_text
        .as_deref()
        .map(|txt| text_engine.shape(txt, badge_style, None));

      let check_extra = if task.status == GanttTaskStatus::Done {
        18.0
      } else {
        0.0
      };
      let (caption_inside, caption_rect) = if let Some(cs) = &caption_shaped {
        let cw = f64::from(cs.max_line_width);
        let ch = f64::from(cs.total_height);
        if task.status != GanttTaskStatus::Milestone && rect.w >= cw + 14.0 + check_extra {
          (true, None)
        } else {
          let has_outgoing = outgoing_set.contains(task.id.as_str());
          let has_incoming = incoming_set.contains(task.id.as_str());
          let fits_left = rect.x - cw - 12.0 >= chart_x + left_col_w + 8.0;
          let prefer_left = has_outgoing
            && fits_left
            && (task.status == GanttTaskStatus::Milestone || !has_incoming);
          let cx = if prefer_left {
            rect.x - cw - 10.0
          } else if has_outgoing && task.status != GanttTaskStatus::Milestone {
            // Clear the 16px right-side dependency stub + elbow so outgoing arrows never slice text.
            rect.right() + 24.0
          } else {
            rect.right() + 10.0
          };
          let cr = Rect::new(cx, rect.center_y() - ch * 0.5 - 1.0, cw + 4.0, ch + 2.0);
          (false, Some(cr))
        }
      } else {
        (false, None)
      };

      let out_idx = placed_tasks.len();
      task_pos_map.insert(task.id.clone(), out_idx);
      placed_tasks.push(PlacedTask {
        task,
        tone,
        row_y,
        row_h: rh,
        row_in_section: local_row,
        rect,
        label_shaped: task_labels[tidx].clone(),
        caption_shaped,
        caption_inside,
        caption_rect,
      });
    }
  }

  let chart_h = (cursor_y - chart_y).max(AXIS_HDR_H + MIN_ROW_H);
  let base_canvas_h_u32 = doc
    .canvas
    .height
    .map(|h| h.max(snap_to_grid(chart_y + chart_h + 14.0 + LEGEND_H + padding) as u32))
    .unwrap_or_else(|| snap_to_grid(chart_y + chart_h + 14.0 + LEGEND_H + padding) as u32);

  // 4. Four-way canvas expansion so arbitrary dragged overrides & explicit edge waypoints
  //    never clip or perturb untouched peers.
  let mut min_x = chart_x;
  let mut min_y = padding;
  let mut max_x = chart_x + chart_w;
  let mut max_y = f64::from(base_canvas_h_u32) - padding;

  for pt in &placed_tasks {
    min_x = min_x.min(pt.rect.x);
    min_y = min_y.min(pt.rect.y);
    max_x = max_x.max(pt.rect.right());
    max_y = max_y.max(pt.rect.bottom());
    if let Some(cr) = pt.caption_rect {
      min_x = min_x.min(cr.x);
      max_x = max_x.max(cr.right());
      min_y = min_y.min(cr.y);
      max_y = max_y.max(cr.bottom());
    }
  }
  for dep in &effective_deps {
    if let Some(ov) = overrides.edges.get(&dep.key) {
      for wp in &ov.waypoints {
        min_x = min_x.min(wp.x - 16.0);
        min_y = min_y.min(wp.y - 16.0);
        max_x = max_x.max(wp.x + 16.0);
        max_y = max_y.max(wp.y + 16.0);
      }
    }
  }

  let origin_shift_x = if min_x < padding {
    snap_to_grid((padding - min_x).ceil())
  } else {
    0.0
  };
  let origin_shift_y = if min_y < padding {
    snap_to_grid((padding - min_y).ceil())
  } else {
    0.0
  };

  if origin_shift_x > 0.0 || origin_shift_y > 0.0 {
    chart_x += origin_shift_x;
    chart_y += origin_shift_y;
    plot_x0 += origin_shift_x;
    for band in &mut bands {
      band.y += origin_shift_y;
    }
    for pt in &mut placed_tasks {
      pt.row_y += origin_shift_y;
      pt.rect.x += origin_shift_x;
      pt.rect.y += origin_shift_y;
      if let Some(cr) = &mut pt.caption_rect {
        cr.x += origin_shift_x;
        cr.y += origin_shift_y;
      }
    }
  }

  let expanded_right = max_x + origin_shift_x;
  if expanded_right > chart_x + chart_w {
    chart_w = snap_to_grid(expanded_right - chart_x + 8.0);
  }

  let canvas_w_u32 = base_canvas_w_u32.max((expanded_right + padding).ceil() as u32);
  let canvas_h_u32 = base_canvas_h_u32.max((max_y + origin_shift_y + padding).ceil() as u32);
  let canvas_w = f64::from(canvas_w_u32);
  let canvas_h = f64::from(canvas_h_u32);

  // 5. Route dependency edges via the shared 8px-grid A* obstacle-avoiding router.
  let mut obstacles: Vec<Obstacle> = Vec::with_capacity(placed_tasks.len() + 1);
  // Keep dependency wires strictly out of the left task-label column without ever
  // trapping a left-entering port stub if a bar has been manually dragged leftward.
  let min_task_x = placed_tasks
    .iter()
    .map(|pt| pt.rect.x)
    .fold(f64::INFINITY, f64::min);
  let left_col_obs_w = if min_task_x.is_finite() {
    left_col_w.min((min_task_x - 24.0 - chart_x).max(0.0))
  } else {
    left_col_w
  };
  if left_col_obs_w >= 8.0 {
    obstacles.push(Obstacle {
      id: "__gantt_left_col".to_owned(),
      rect: Rect::new(chart_x, chart_y, left_col_obs_w, chart_h),
      is_container: false,
    });
  }
  for pt in &placed_tasks {
    obstacles.push(Obstacle {
      id: pt.task.id.clone(),
      rect: pt.rect,
      is_container: false,
    });
  }

  let mut label_avoid_rects: Vec<Rect> = Vec::new();
  label_avoid_rects.push(Rect::new(chart_x, chart_y, chart_w, AXIS_HDR_H));
  for band in &bands {
    if band.header_h > 0.0 {
      label_avoid_rects.push(Rect::new(chart_x, band.y, chart_w, band.header_h));
    }
  }
  for pt in &placed_tasks {
    if let Some(cr) = pt.caption_rect {
      label_avoid_rects.push(cr);
    }
  }

  let mut route_requests: Vec<RouteRequest> = Vec::with_capacity(effective_deps.len());
  let mut valid_deps: Vec<&EffectiveGanttEdge> = Vec::with_capacity(effective_deps.len());

  for dep in &effective_deps {
    let (Some(&fi), Some(&ti)) = (task_pos_map.get(&dep.from), task_pos_map.get(&dep.to)) else {
      continue;
    };
    let from_rect = placed_tasks[fi].rect;
    let to_rect = placed_tasks[ti].rect;
    let edge_ov = overrides.edges.get(&dep.key);

    let label_size = dep
      .label
      .as_deref()
      .filter(|s| !s.trim().is_empty())
      .map(|lbl| {
        let (tw, th) = text_engine.measure_natural(lbl, edge_label_style);
        (f64::from(tw) + 16.0, (f64::from(th) + 6.0).max(20.0))
      });

    let waypoints: Vec<Point> = edge_ov
      .map(|o| {
        o.waypoints
          .iter()
          .map(|wp| Point::new(wp.x + origin_shift_x, wp.y + origin_shift_y))
          .collect()
      })
      .unwrap_or_default();

    let overlap_x = from_rect.right().min(to_rect.right()) - from_rect.x.max(to_rect.x);
    let is_vertical_cross_sync = from_rect.y != to_rect.y
      && placed_tasks[ti].task.status != GanttTaskStatus::Milestone
      && to_rect.x < from_rect.right() - 12.0
      && overlap_x >= 16.0;

    let (default_from_side, default_to_side) = if is_vertical_cross_sync {
      if from_rect.center_y() < to_rect.center_y() {
        (Side::Bottom, Side::Top)
      } else {
        (Side::Top, Side::Bottom)
      }
    } else if placed_tasks[ti].task.status == GanttTaskStatus::Milestone
      && from_rect.right() >= to_rect.x - 18.0
    {
      (
        Side::Right,
        if from_rect.center_y() <= to_rect.center_y() {
          Side::Top
        } else {
          Side::Bottom
        },
      )
    } else {
      (Side::Right, Side::Left)
    };

    route_requests.push(RouteRequest {
      key: dep.key.clone(),
      from_id: dep.from.clone(),
      to_id: dep.to.clone(),
      from_rect,
      to_rect,
      kind: dep.kind,
      from_side: edge_ov
        .and_then(|o| o.from_side)
        .or(Some(default_from_side)),
      to_side: edge_ov.and_then(|o| o.to_side).or(Some(default_to_side)),
      corridor: edge_ov.and_then(|o| o.corridor),
      via_rect: None,
      waypoints,
      label_size,
      label_dx: edge_ov.map_or(0.0, |o| o.label_dx),
      label_dy: edge_ov.map_or(0.0, |o| o.label_dy),
      step: None,
    });
    valid_deps.push(dep);
  }

  // Keep routed dependency wires clear of external milestone / short-bar captions unless
  // an edge port explicitly enters/exits on the exact side occupied by that caption.
  for pt in &placed_tasks {
    let Some(cr) = pt.caption_rect else {
      continue;
    };
    let caption_on_left = cr.center_x() < pt.rect.center_x();
    let blocks_incident_port = route_requests.iter().any(|r| {
      (r.from_id == pt.task.id
        && r.from_side
          == Some(if caption_on_left {
            Side::Left
          } else {
            Side::Right
          }))
        || (r.to_id == pt.task.id
          && r.to_side
            == Some(if caption_on_left {
              Side::Left
            } else {
              Side::Right
            }))
    });
    if !blocks_incident_port {
      obstacles.push(Obstacle {
        id: format!("__gantt_cap_{}", pt.task.id),
        rect: cr,
        is_container: false,
      });
    }
  }

  let routing_out = route_edges(&RouteInput {
    canvas_width: canvas_w,
    canvas_height: canvas_h,
    obstacles,
    label_avoid_rects,
    edges: route_requests,
  });

  // 6. Generate major & minor time-axis ticks.
  let (major_bands, minor_ticks) = build_time_ticks(scale, axis_start_day, axis_end_day);

  // 7. Build deterministic LintScene covering all 8 quality gates.
  let lint_scene = build_gantt_lint_scene(
    canvas_w_u32,
    canvas_h_u32,
    origin_shift_x,
    origin_shift_y,
    chart_x,
    chart_w,
    left_col_w,
    &bands,
    &placed_tasks,
    &routing_out.edges,
  );

  // 8. Emit dual-mode pure SVG (`BrowserClean` and `UsvgExact`).
  let svg_browser = if target.wants_browser() {
    emit_gantt_svg(
      doc,
      gantt,
      canvas_w_u32,
      canvas_h_u32,
      padding,
      chart_x,
      chart_y,
      chart_w,
      chart_h,
      left_col_w,
      plot_x0,
      plot_w,
      axis_start_day,
      axis_span_days,
      scale,
      today_date,
      today_day,
      &major_bands,
      &minor_ticks,
      &bands,
      &placed_tasks,
      &valid_deps,
      &routing_out.edges,
      theme,
      overrides,
      axis_major_style,
      axis_minor_style,
      text_engine,
      TextRenderMode::BrowserClean,
    )
  } else {
    String::new()
  };

  let svg_usvg = if target.wants_usvg() {
    emit_gantt_svg(
      doc,
      gantt,
      canvas_w_u32,
      canvas_h_u32,
      padding,
      chart_x,
      chart_y,
      chart_w,
      chart_h,
      left_col_w,
      plot_x0,
      plot_w,
      axis_start_day,
      axis_span_days,
      scale,
      today_date,
      today_day,
      &major_bands,
      &minor_ticks,
      &bands,
      &placed_tasks,
      &valid_deps,
      &routing_out.edges,
      theme,
      overrides,
      axis_major_style,
      axis_minor_style,
      text_engine,
      TextRenderMode::UsvgExact,
    )
  } else {
    String::new()
  };

  (svg_browser, svg_usvg, lint_scene)
}

fn resolve_task_intervals(gantt: &GanttDiagram) -> Vec<(f64, f64)> {
  let n = gantt.tasks.len();
  if n == 0 {
    return Vec::new();
  }

  // Pick earliest explicit start date (or `today` or fallback 2026-01-01).
  let anchor_day = gantt
    .tasks
    .iter()
    .filter_map(|t| t.start.as_deref().and_then(CivilDate::parse_iso))
    .map(|d| d.to_epoch_days() as f64)
    .fold(f64::INFINITY, f64::min);
  let anchor_day = if anchor_day.is_finite() {
    anchor_day
  } else {
    gantt
      .today
      .as_deref()
      .and_then(CivilDate::parse_iso)
      .unwrap_or(DEFAULT_GANTT_START_DATE)
      .to_epoch_days() as f64
  };

  let id_to_idx: HashMap<&str, usize> = gantt
    .tasks
    .iter()
    .enumerate()
    .map(|(i, t)| (t.id.as_str(), i))
    .collect();

  let mut resolved: Vec<Option<(f64, f64)>> = vec![None; n];
  let mut visiting: Vec<bool> = vec![false; n];

  fn resolve_one(
    idx: usize,
    gantt: &GanttDiagram,
    id_to_idx: &HashMap<&str, usize>,
    anchor_day: f64,
    resolved: &mut [Option<(f64, f64)>],
    visiting: &mut [bool],
  ) -> (f64, f64) {
    if let Some(iv) = resolved[idx] {
      return iv;
    }
    if visiting[idx] {
      return (anchor_day, anchor_day + 5.0);
    }
    visiting[idx] = true;

    let task = &gantt.tasks[idx];
    let start_day = if let Some(sd) = task.start.as_deref().and_then(CivilDate::parse_iso) {
      sd.to_epoch_days() as f64
    } else if !task.after.is_empty() {
      let mut latest_pred_end = f64::NEG_INFINITY;
      for pred_id in &task.after {
        if let Some(&pidx) = id_to_idx.get(pred_id.as_str()) {
          let (_, pe) = resolve_one(pidx, gantt, id_to_idx, anchor_day, resolved, visiting);
          latest_pred_end = latest_pred_end.max(pe);
        }
      }
      if latest_pred_end.is_finite() {
        latest_pred_end
      } else {
        anchor_day
      }
    } else if let Some(prev_idx) = (0..idx)
      .rev()
      .find(|&pi| gantt.tasks[pi].section == task.section)
    {
      let (_, pe) = resolve_one(prev_idx, gantt, id_to_idx, anchor_day, resolved, visiting);
      pe
    } else {
      anchor_day
    };

    let end_day =
      if task.status == GanttTaskStatus::Milestone && task.end.is_none() && task.duration.is_none()
      {
        start_day
      } else if let Some(ed) = task.end.as_deref().and_then(CivilDate::parse_iso) {
        let raw_end = ed.to_epoch_days() as f64;
        if task.status == GanttTaskStatus::Milestone {
          raw_end.max(start_day)
        } else if raw_end <= start_day {
          start_day + 1.0
        } else {
          raw_end
        }
      } else if let Some(dur) = task.duration.as_deref().and_then(parse_duration_days) {
        if task.status == GanttTaskStatus::Milestone {
          start_day + dur.max(0.0)
        } else {
          start_day + dur.max(0.5)
        }
      } else if task.status == GanttTaskStatus::Milestone {
        start_day
      } else {
        start_day + 5.0
      };

    visiting[idx] = false;
    let iv = (start_day, end_day);
    resolved[idx] = Some(iv);
    iv
  }

  for i in 0..n {
    resolve_one(
      i,
      gantt,
      &id_to_idx,
      anchor_day,
      &mut resolved,
      &mut visiting,
    );
  }

  resolved
    .into_iter()
    .map(|opt| opt.unwrap_or((anchor_day, anchor_day + 5.0)))
    .collect()
}

fn resolve_tick_scale(hint: GanttTickUnit, span_days: f64) -> ResolvedTickScale {
  match hint {
    GanttTickUnit::Day => ResolvedTickScale::Day,
    GanttTickUnit::Week => ResolvedTickScale::Week,
    GanttTickUnit::Month => ResolvedTickScale::Month,
    GanttTickUnit::Quarter => ResolvedTickScale::Quarter,
    GanttTickUnit::Auto => {
      if span_days <= 24.0 {
        ResolvedTickScale::Day
      } else if span_days <= 115.0 {
        ResolvedTickScale::Week
      } else if span_days <= 420.0 {
        ResolvedTickScale::Month
      } else {
        ResolvedTickScale::Quarter
      }
    }
  }
}

fn build_section_bands(
  gantt: &GanttDiagram,
  section_style: TextStyle,
  text_engine: &mut TextEngine,
) -> Vec<VisualSectionBand> {
  let mut bands = Vec::new();
  let ungrouped: Vec<usize> = gantt
    .tasks
    .iter()
    .enumerate()
    .filter(|(_, t)| t.section.is_none())
    .map(|(i, _)| i)
    .collect();
  if !ungrouped.is_empty() {
    bands.push(VisualSectionBand {
      id: None,
      title: None,
      tone: Tone::Blue,
      task_indices: ungrouped,
      y: 0.0,
      header_h: 0.0,
      height: 0.0,
      title_shaped: None,
    });
  }

  for (idx, sec) in gantt.sections.iter().enumerate() {
    let tone = sec
      .tone
      .unwrap_or(SECTION_TONE_CYCLE[idx % SECTION_TONE_CYCLE.len()]);
    let task_indices: Vec<usize> = gantt
      .tasks
      .iter()
      .enumerate()
      .filter(|(_, t)| t.section.as_deref() == Some(sec.id.as_str()))
      .map(|(i, _)| i)
      .collect();
    let title_shaped = text_engine.shape(&sec.title, section_style, None);
    bands.push(VisualSectionBand {
      id: Some(sec.id.clone()),
      title: Some(sec.title.clone()),
      tone,
      task_indices,
      y: 0.0,
      header_h: SECTION_HDR_H,
      height: 0.0,
      title_shaped: Some(title_shaped),
    });
  }
  bands
}

fn build_time_ticks(
  scale: ResolvedTickScale,
  axis_start_day: f64,
  axis_end_day: f64,
) -> (Vec<MajorBand>, Vec<MinorTick>) {
  let start_i = axis_start_day.floor() as i64;
  let end_i = axis_end_day.ceil() as i64;
  let start_date = CivilDate::from_epoch_days(start_i);

  let mut major_bands = Vec::new();
  let mut minor_ticks = Vec::new();

  match scale {
    ResolvedTickScale::Day | ResolvedTickScale::Week => {
      // Major bands: calendar months ("Jan 2026").
      let mut cur_month = CivilDate {
        year: start_date.year,
        month: start_date.month,
        day: 1,
      };
      while cur_month.to_epoch_days() < end_i {
        let next_month = cur_month.next_month_start();
        let b_start = (cur_month.to_epoch_days() as f64).max(axis_start_day);
        let b_end = (next_month.to_epoch_days() as f64).min(axis_end_day);
        if b_end > b_start {
          major_bands.push(MajorBand {
            label: format!("{} {}", cur_month.month_short(), cur_month.year),
            start_day: b_start,
            end_day: b_end,
          });
        }
        cur_month = next_month;
      }

      if scale == ResolvedTickScale::Day {
        let mut d = start_i;
        while d <= end_i {
          let cd = CivilDate::from_epoch_days(d);
          minor_ticks.push(MinorTick {
            label: format!("{:02}", cd.day),
            day: d as f64,
            is_major_boundary: cd.day == 1,
          });
          d += 1;
        }
      } else {
        // Weekly ticks aligned to Mondays.
        let dow = start_date.weekday_mon0() as i64;
        let first_mon = if dow == 0 {
          start_i
        } else {
          start_i + (7 - dow)
        };
        let mut d = first_mon;
        while d <= end_i {
          let cd = CivilDate::from_epoch_days(d);
          minor_ticks.push(MinorTick {
            label: format!("{} {:02}", cd.month_short(), cd.day),
            day: d as f64,
            is_major_boundary: cd.day <= 7,
          });
          d += 7;
        }
      }
    }
    ResolvedTickScale::Month | ResolvedTickScale::Quarter => {
      // Major bands: calendar years ("2026").
      let end_date = CivilDate::from_epoch_days(end_i);
      for year in start_date.year..=end_date.year {
        let y_start = CivilDate {
          year,
          month: 1,
          day: 1,
        }
        .to_epoch_days() as f64;
        let y_end = CivilDate {
          year: year + 1,
          month: 1,
          day: 1,
        }
        .to_epoch_days() as f64;
        let b_start = y_start.max(axis_start_day);
        let b_end = y_end.min(axis_end_day);
        if b_end > b_start {
          major_bands.push(MajorBand {
            label: year.to_string(),
            start_day: b_start,
            end_day: b_end,
          });
        }
      }

      if scale == ResolvedTickScale::Month {
        let mut cur = CivilDate {
          year: start_date.year,
          month: start_date.month,
          day: 1,
        };
        while cur.to_epoch_days() <= end_i {
          let td = cur.to_epoch_days() as f64;
          if td >= axis_start_day {
            minor_ticks.push(MinorTick {
              label: cur.month_short().to_owned(),
              day: td,
              is_major_boundary: cur.month == 1,
            });
          }
          cur = cur.next_month_start();
        }
      } else {
        let q_month = ((start_date.month.saturating_sub(1) / 3) * 3) + 1;
        let mut cur = CivilDate {
          year: start_date.year,
          month: q_month,
          day: 1,
        };
        while cur.to_epoch_days() <= end_i {
          let td = cur.to_epoch_days() as f64;
          if td >= axis_start_day {
            minor_ticks.push(MinorTick {
              label: format!("Q{}", cur.quarter()),
              day: td,
              is_major_boundary: cur.month == 1,
            });
          }
          cur = cur.next_quarter_start();
        }
      }
    }
  }

  (major_bands, minor_ticks)
}

fn milestone_caption(task: &GanttTask, day: f64) -> String {
  let d = CivilDate::from_epoch_days(day.round() as i64);
  let date_str = format!("{} {:02}", d.month_short(), d.day);
  match task
    .owner
    .as_deref()
    .map(str::trim)
    .filter(|s| !s.is_empty())
  {
    Some(tag) => format!("{date_str} · {tag}"),
    None => date_str,
  }
}

fn task_bar_caption(task: &GanttTask, dur_days: f64) -> Option<String> {
  let owner = task
    .owner
    .as_deref()
    .map(str::trim)
    .filter(|s| !s.is_empty());
  let pct = task.progress.or(match task.status {
    GanttTaskStatus::Done => Some(100),
    _ => None,
  });
  match (pct, owner) {
    (Some(p), Some(o)) => Some(format!("{p}% · {o}")),
    (Some(p), None) => Some(format!("{p}%")),
    (None, Some(o)) => Some(o.to_owned()),
    (None, None) if dur_days >= 1.0 => Some(format_duration_compact(dur_days)),
    (None, None) => None,
  }
}

#[allow(clippy::too_many_arguments)]
fn build_gantt_lint_scene(
  canvas_width: u32,
  canvas_height: u32,
  origin_shift_x: f64,
  origin_shift_y: f64,
  chart_x: f64,
  chart_w: f64,
  left_col_w: f64,
  bands: &[VisualSectionBand],
  placed_tasks: &[PlacedTask<'_>],
  routed_edges: &[crate::routing::RoutedEdge],
) -> LintScene {
  let mut text_checks = Vec::with_capacity(placed_tasks.len() * 2);
  let mut nodes = Vec::with_capacity(placed_tasks.len());

  for pt in placed_tasks {
    text_checks.push(TextBoxCheck {
      target_id: pt.task.id.clone(),
      role: "gantt task label",
      measured_w: pt.label_shaped.max_line_width,
      measured_h: pt.label_shaped.total_height,
      avail_w: (left_col_w - LEFT_PAD_X * 2.0 - 12.0) as f32,
      avail_h: (pt.row_h - 8.0) as f32,
    });
    if pt.caption_inside
      && let Some(cs) = &pt.caption_shaped
    {
      text_checks.push(TextBoxCheck {
        target_id: pt.task.id.clone(),
        role: "gantt bar caption",
        measured_w: cs.max_line_width,
        measured_h: cs.total_height,
        avail_w: (pt.rect.w - 8.0).max(1.0) as f32,
        avail_h: (pt.rect.h - 4.0).max(1.0) as f32,
      });
    }
    nodes.push(LintNode {
      id: pt.task.id.clone(),
      rect: pt.rect,
      is_container: false,
      encloses: Vec::new(),
    });
  }

  let edges: Vec<LintEdge> = routed_edges
    .iter()
    .map(|e| LintEdge {
      key: e.key.clone(),
      from_id: e.from_id.clone(),
      to_id: e.to_id.clone(),
      points: e.points.clone(),
      used_fallback: e.used_fallback,
      allow_pass_through: Vec::new(),
    })
    .collect();

  let labels: Vec<LintLabel> = routed_edges
    .iter()
    .filter_map(|e| {
      e.label_rect.map(|rect| LintLabel {
        target_id: e.key.clone(),
        rect,
      })
    })
    .collect();

  let groups: Vec<LintGroup> = bands
    .iter()
    .filter_map(|band| {
      let id = band.id.as_ref()?;
      let mut min_x = chart_x;
      let mut max_x = chart_x + chart_w;
      let mut min_y = band.y;
      let mut max_y = band.y + band.height;
      let mut member_ids = Vec::with_capacity(band.task_indices.len());
      for pt in placed_tasks {
        if pt.task.section.as_deref() == Some(id.as_str()) {
          member_ids.push(pt.task.id.clone());
          min_x = min_x.min(pt.rect.x - 2.0);
          max_x = max_x.max(pt.rect.right() + 2.0);
          min_y = min_y.min(pt.rect.y - 2.0);
          max_y = max_y.max(pt.rect.bottom() + 2.0);
        }
      }
      Some(LintGroup {
        id: id.clone(),
        rect: Rect::new(min_x, min_y, max_x - min_x, max_y - min_y),
        header_rect: (band.header_h > 0.0)
          .then(|| Rect::new(chart_x, band.y, chart_w, band.header_h)),
        parent: None,
        member_ids,
      })
    })
    .collect();

  LintScene {
    canvas_width,
    canvas_height,
    origin_shift_x,
    origin_shift_y,
    text_checks,
    nodes,
    edges,
    labels,
    groups,
  }
}

#[allow(clippy::too_many_arguments)]
fn emit_gantt_svg(
  doc: &Document,
  gantt: &GanttDiagram,
  canvas_w: u32,
  canvas_h: u32,
  padding: f64,
  chart_x: f64,
  chart_y: f64,
  chart_w: f64,
  chart_h: f64,
  left_col_w: f64,
  plot_x0: f64,
  plot_w: f64,
  axis_start_day: f64,
  axis_span_days: f64,
  scale: ResolvedTickScale,
  today_date: Option<CivilDate>,
  today_day: Option<f64>,
  major_bands: &[MajorBand],
  minor_ticks: &[MinorTick],
  bands: &[VisualSectionBand],
  placed_tasks: &[PlacedTask<'_>],
  valid_deps: &[&EffectiveGanttEdge],
  routed_edges: &[crate::routing::RoutedEdge],
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  axis_major_style: TextStyle,
  axis_minor_style: TextStyle,
  text_engine: &mut TextEngine,
  mode: TextRenderMode,
) -> String {
  let mut canvas = SvgCanvas::new(
    canvas_w,
    canvas_h,
    &doc.meta.title,
    &doc.effective_alt(),
    DiagramKind::Gantt,
    theme,
    mode,
  );
  let _ = canvas.render_header(&doc.meta, padding, theme, text_engine, mode);

  let timeline_x0 = chart_x + left_col_w;
  let timeline_x1 = chart_x + chart_w;
  let chart_bot = chart_y + chart_h;
  let day_to_x = |day: f64| -> f64 { plot_x0 + ((day - axis_start_day) / axis_span_days) * plot_w };

  // 1. Chart surface card & header frame.
  canvas.push_raw(&format!(
    r#"  <g class="gantt-frame">
    <rect x="{cx:.1}" y="{cy:.1}" width="{cw:.1}" height="{ch:.1}" rx="10" fill="{surf}" stroke="{bd}" stroke-width="1.2"{shadow}/>
    <path d="M {cx:.1} {axb:.1} L {cx:.1} {cy10:.1} Q {cx:.1} {cy:.1} {cx10:.1} {cy:.1} L {cxr10:.1} {cy:.1} Q {cxr:.1} {cy:.1} {cxr:.1} {cy10:.1} L {cxr:.1} {axb:.1} Z" fill="{sub}"/>
    <line x1="{cx:.1}" y1="{axb:.1}" x2="{cxr:.1}" y2="{axb:.1}" stroke="{bd}" stroke-width="1.1"/>
    <line x1="{tx0:.1}" y1="{axm:.1}" x2="{cxr:.1}" y2="{axm:.1}" stroke="{bds}" stroke-width="0.8"/>
"#,
    cx = chart_x,
    cy = chart_y,
    cw = chart_w,
    ch = chart_h,
    cx10 = chart_x + 10.0,
    cy10 = chart_y + 10.0,
    cxr = timeline_x1,
    cxr10 = timeline_x1 - 10.0,
    axm = chart_y + AXIS_MAJOR_H,
    axb = chart_y + AXIS_HDR_H,
    tx0 = timeline_x0,
    surf = theme.surface,
    sub = theme.surface_subtle,
    bd = theme.border,
    bds = theme.border_subtle,
    shadow = theme.card_shadow_attr(),
  ));

  // Left column header title ("Task / Milestone").
  let col_hdr_shaped = text_engine.shape("Task / Milestone", axis_major_style, None);
  let col_hdr_y = chart_y + (AXIS_HDR_H - f64::from(col_hdr_shaped.total_height)) * 0.5;
  canvas.push_raw(&col_hdr_shaped.render_svg_text(
    (chart_x + LEFT_PAD_X) as f32,
    col_hdr_y as f32,
    (left_col_w - LEFT_PAD_X * 2.0) as f32,
    TextAlign::Left,
    &theme.ink_secondary,
    mode,
  ));
  canvas.push_raw("  </g>\n");

  // 2. Subtle weekend column shading (Day scale only) + vertical gridlines + axis ticks.
  canvas.push_raw("  <g class=\"gantt-grid\">\n");
  if scale == ResolvedTickScale::Day {
    let start_i = axis_start_day.floor() as i64;
    let end_i = (axis_start_day + axis_span_days).ceil() as i64;
    let day_px = plot_w / axis_span_days;
    for d in start_i..end_i {
      if CivilDate::from_epoch_days(d).is_weekend() {
        let wx = day_to_x(d as f64).max(timeline_x0);
        let wx2 = day_to_x((d + 1) as f64).min(timeline_x1);
        if wx2 > wx {
          canvas.push_raw(&format!(
            r#"    <rect x="{wx:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" fill="{fill}" opacity="0.45"/>"#,
            y = chart_y + AXIS_HDR_H,
            w = (wx2 - wx).max(day_px.min(wx2 - wx)),
            h = chart_h - AXIS_HDR_H,
            fill = theme.surface_subtle,
          ));
          canvas.push_raw("\n");
        }
      }
    }
  }

  // Row zebra striping & horizontal dividers (drawn before vertical gridlines).
  for pt in placed_tasks {
    if pt.row_in_section % 2 == 1 {
      canvas.push_raw(&format!(
        r#"    <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" fill="{sub}" opacity="0.52"/>"#,
        x = chart_x + 4.0,
        y = pt.row_y,
        w = chart_w - 5.0,
        h = pt.row_h,
        sub = theme.surface_subtle,
      ));
      canvas.push_raw("\n");
    }
    canvas.push_raw(&format!(
      r#"    <line x1="{x:.1}" y1="{yb:.1}" x2="{xr:.1}" y2="{yb:.1}" stroke="{bds}" stroke-width="0.7" opacity="0.75"/>"#,
      x = chart_x + 4.0,
      xr = timeline_x1,
      yb = pt.row_y + pt.row_h,
      bds = theme.border_subtle,
    ));
    canvas.push_raw("\n");
  }

  // Precompute optional `today` pill bounds so minor tick labels never peek from behind it.
  let today_pill_info: Option<(f64, f64, f64, f64, ShapedText)> = today_day.and_then(|td| {
    let today_x = day_to_x(td);
    if today_x < timeline_x0 + 4.0 || today_x > timeline_x1 - 4.0 {
      return None;
    }
    let today_label =
      text_engine.shape("Today", TextStyle::sans(9.5, 13.0, FontWeight::Bold), None);
    let bw = (f64::from(today_label.max_line_width) + 12.0).max(40.0);
    let bh = 17.0;
    let bx = (today_x - bw * 0.5).clamp(timeline_x0 + 2.0, timeline_x1 - bw - 2.0);
    Some((today_x, bx, bw, bh, today_label))
  });

  // Major axis bands & dividers.
  for band in major_bands {
    let x0 = day_to_x(band.start_day).max(timeline_x0);
    let x1 = day_to_x(band.end_day).min(timeline_x1);
    if x1 <= x0 + 2.0 {
      continue;
    }
    if x0 > timeline_x0 + 2.0 {
      canvas.push_raw(&format!(
        r#"    <line x1="{x0:.1}" y1="{y0:.1}" x2="{x0:.1}" y2="{y1:.1}" stroke="{bd}" stroke-width="0.9" opacity="0.7"/>"#,
        y0 = chart_y,
        y1 = chart_y + AXIS_MAJOR_H,
        bd = theme.border,
      ));
      canvas.push_raw("\n");
    }
    let bw = x1 - x0;
    let shaped = text_engine.shape(&band.label, axis_major_style, None);
    if f64::from(shaped.max_line_width) + 8.0 <= bw {
      let ty = chart_y + (AXIS_MAJOR_H - f64::from(shaped.total_height)) * 0.5;
      canvas.push_raw(&shaped.render_svg_text(
        (x0 + 4.0) as f32,
        ty as f32,
        (bw - 8.0) as f32,
        TextAlign::Center,
        &theme.ink,
        mode,
      ));
    }
  }

  // Minor axis ticks & vertical gridlines (thinned dynamically so tick labels never overlap
  // each other or the `Today` header pill).
  let mut last_label_right = timeline_x0 - 10.0;
  for tick in minor_ticks {
    let tx = day_to_x(tick.day);
    if tx < timeline_x0 + 2.0 || tx > timeline_x1 - 2.0 {
      continue;
    }
    let stroke = if tick.is_major_boundary {
      theme.border.as_str()
    } else {
      theme.border_subtle.as_str()
    };
    let opacity = if tick.is_major_boundary { 0.85 } else { 0.72 };
    let dash = if tick.is_major_boundary {
      ""
    } else {
      r#" stroke-dasharray="3 3""#
    };
    canvas.push_raw(&format!(
      r#"    <line x1="{tx:.1}" y1="{y0:.1}" x2="{tx:.1}" y2="{y1:.1}" stroke="{stroke}" stroke-width="0.9" opacity="{opacity:.2}"{dash}/>"#,
      y0 = chart_y + AXIS_HDR_H,
      y1 = chart_bot,
    ));
    canvas.push_raw("\n");

    let shaped = text_engine.shape(&tick.label, axis_minor_style, None);
    let tw = f64::from(shaped.max_line_width);
    let lx = tx - tw * 0.5;
    let collides_today_pill = today_pill_info
      .as_ref()
      .is_some_and(|&(_, bx, bw, _, _)| lx + tw + 4.0 > bx && lx - 4.0 < bx + bw);
    if !collides_today_pill && lx >= last_label_right + 10.0 && lx + tw <= timeline_x1 - 4.0 {
      let ty = chart_y + AXIS_MAJOR_H + (AXIS_MINOR_H - f64::from(shaped.total_height)) * 0.5;
      canvas.push_raw(&shaped.render_svg_text(
        lx as f32,
        ty as f32,
        (tw + 4.0) as f32,
        TextAlign::Center,
        &theme.muted,
        mode,
      ));
      last_label_right = lx + tw;
    }
  }

  // Vertical divider between left task column and timeline grid.
  canvas.push_raw(&format!(
    r#"    <line x1="{tx0:.1}" y1="{cy:.1}" x2="{tx0:.1}" y2="{cb:.1}" stroke="{bd}" stroke-width="1.1"/>"#,
    tx0 = timeline_x0,
    cy = chart_y,
    cb = chart_bot,
    bd = theme.border,
  ));
  canvas.push_raw("\n");

  // Section swimlane headers & left accent rails (drawn after vertical gridlines and the
  // column divider so full-width section titles sit cleanly above without line intersections).
  for band in bands {
    let pal = theme.tone(band.tone);
    if let Some(sec_id) = band.id.as_deref() {
      canvas.push_raw(&format!(
        r#"    <g data-group="{id}">
      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{hh:.1}" fill="{hbg}"/>
      <rect x="{x:.1}" y="{y:.1}" width="4" height="{bh:.1}" fill="{acc}"/>
      <line x1="{x:.1}" y1="{y:.1}" x2="{xr:.1}" y2="{y:.1}" stroke="{bds}" stroke-width="0.9"/>
      <line x1="{x:.1}" y1="{y2:.1}" x2="{xr:.1}" y2="{y2:.1}" stroke="{bds}" stroke-width="0.8"/>
"#,
        id = xml_escape(sec_id),
        x = chart_x,
        xr = timeline_x1,
        y = band.y,
        y2 = band.y + band.header_h,
        w = chart_w,
        hh = band.header_h,
        bh = band.height,
        hbg = pal.lane_bg,
        acc = pal.accent,
        bds = theme.border_subtle,
      ));
      if let Some(ts) = &band.title_shaped {
        let ty = band.y + (band.header_h - f64::from(ts.total_height)) * 0.5;
        canvas.push_raw(&ts.render_svg_text(
          (chart_x + LEFT_PAD_X) as f32,
          ty as f32,
          (chart_w - LEFT_PAD_X * 2.0) as f32,
          TextAlign::Left,
          &pal.ink,
          mode,
        ));
      }
      canvas.push_raw("    </g>\n");
    }
  }
  canvas.push_raw("  </g>\n");

  // 3. Vertical `today` baseline (behind task bars so text stays razor-sharp).
  if let Some((today_x, bx, bw, bh, today_label)) = today_pill_info {
    let badge_ink = auto_contrast_ink(&theme.accent);
    let by = chart_y + AXIS_HDR_H - bh - 2.0;

    canvas.push_raw(&format!(
      r#"  <g class="gantt-today">
    <line x1="{tx:.1}" y1="{y0:.1}" x2="{tx:.1}" y2="{y1:.1}" stroke="{acc}" stroke-width="1.6" stroke-dasharray="5 3" opacity="0.88"/>
    <rect x="{bx:.1}" y="{by:.1}" width="{bw:.1}" height="{bh:.1}" rx="8.5" fill="{acc}"/>
"#,
      tx = today_x,
      y0 = chart_y + AXIS_HDR_H,
      y1 = chart_bot,
      acc = theme.accent,
    ));
    let ty = by + (bh - f64::from(today_label.total_height)) * 0.5;
    canvas.push_raw(&today_label.render_svg_text(
      bx as f32,
      ty as f32,
      bw as f32,
      TextAlign::Center,
      badge_ink,
      mode,
    ));
    canvas.push_raw("  </g>\n");
  }

  // 4. Left-column task labels + status indicator dots.
  canvas.push_raw("  <g class=\"gantt-row-labels\">\n");
  for pt in placed_tasks {
    let pal = theme.tone(pt.tone);
    let dot_x = chart_x + LEFT_PAD_X + 3.0;
    let dot_y = pt.row_y + pt.row_h * 0.5;
    if pt.task.status == GanttTaskStatus::Milestone {
      canvas.push_raw(&format!(
        r#"    <polygon points="{dx:.1},{dy_t:.1} {dx_r:.1},{dy:.1} {dx:.1},{dy_b:.1} {dx_l:.1},{dy:.1}" fill="{acc}"/>"#,
        dx = dot_x,
        dx_r = dot_x + 4.0,
        dx_l = dot_x - 4.0,
        dy = dot_y,
        dy_t = dot_y - 4.0,
        dy_b = dot_y + 4.0,
        acc = pal.accent,
      ));
      canvas.push_raw("\n");
    } else {
      let dot_fill = match pt.task.status {
        GanttTaskStatus::Planned => theme.surface.as_str(),
        _ => pal.accent.as_str(),
      };
      canvas.push_raw(&format!(
        r#"    <circle cx="{dot_x:.1}" cy="{dot_y:.1}" r="3.2" fill="{dot_fill}" stroke="{acc}" stroke-width="1.4"/>"#,
        acc = pal.accent,
      ));
      canvas.push_raw("\n");
    }

    let text_x = chart_x + LEFT_PAD_X + 14.0;
    let text_w = (left_col_w - LEFT_PAD_X * 2.0 - 14.0).max(60.0);
    let text_y = pt.row_y + (pt.row_h - f64::from(pt.label_shaped.total_height)) * 0.5;
    let label_ink = if pt.task.status == GanttTaskStatus::Done {
      &theme.ink_secondary
    } else {
      &theme.ink
    };
    canvas.push_raw(&pt.label_shaped.render_svg_text(
      text_x as f32,
      text_y as f32,
      text_w as f32,
      TextAlign::Left,
      label_ink,
      mode,
    ));
  }
  canvas.push_raw("  </g>\n");

  // 5. Dependency arrows (routed cleanly around every task bar).
  let edge_visuals: Vec<EdgeVisual<'_>> = valid_deps
    .iter()
    .enumerate()
    .map(|(i, dep)| {
      let edge_ov = routed_edges
        .get(i)
        .and_then(|re| overrides.edges.get(&re.key));
      EdgeVisual {
        kind: dep.kind,
        label: dep.label.as_deref(),
        step: None,
        bidirectional: false,
        tone: edge_ov.and_then(|o| o.tone).or(dep.tone),
        color: edge_ov
          .and_then(|o| o.color.as_deref())
          .or(dep.color.as_deref()),
        flow: EdgeFlowState::resolve(
          edge_ov.and_then(|o| o.animated),
          dep.animated,
          DiagramKind::Gantt.default_flow_animated(),
        ),
        line_style_override: edge_ov.and_then(|o| o.line_style).or(dep.line_style),
        start_marker_override: edge_ov.and_then(|o| o.start_marker).or(dep.start_marker),
        end_marker_override: edge_ov.and_then(|o| o.end_marker).or(dep.end_marker),
      }
    })
    .collect();
  canvas.render_routed_edges(routed_edges, &edge_visuals, theme, text_engine, mode);

  // 6. Task bars & milestone diamonds (drawn on top of gridlines & arrows).
  canvas.push_raw("  <g class=\"gantt-tasks\">\n");
  for pt in placed_tasks {
    let pal = theme.tone(pt.tone);
    let r = pt.rect;
    let id_esc = xml_escape(&pt.task.id);

    canvas.push_raw(&format!(
      r#"    <g data-node="{id_esc}" data-gantt-status="{st}">"#,
      st = pt.task.status.as_str(),
    ));
    canvas.push_raw("\n");

    if pt.task.status == GanttTaskStatus::Milestone {
      let cx = r.center_x();
      let cy = r.center_y();
      let hw = r.w * 0.5;
      let hh = r.h * 0.5;
      canvas.push_raw(&format!(
        r#"      <polygon points="{cx:.1},{yt:.1} {xr:.1},{cy:.1} {cx:.1},{yb:.1} {xl:.1},{cy:.1}" fill="{acc}" stroke="{surf}" stroke-width="2.0"{shadow}/>
      <polygon points="{cx:.1},{yt:.1} {xr:.1},{cy:.1} {cx:.1},{yb:.1} {xl:.1},{cy:.1}" fill="none" stroke="{bd}" stroke-width="1.0"/>"#,
        yt = cy - hh,
        yb = cy + hh,
        xl = cx - hw,
        xr = cx + hw,
        acc = pal.accent,
        surf = theme.surface,
        bd = pal.border,
        shadow = theme.card_shadow_attr(),
      ));
      canvas.push_raw("\n");
    } else {
      let pct = pt.task.progress.unwrap_or(match pt.task.status {
        GanttTaskStatus::Done => 100,
        _ => 0,
      });
      let border_stroke = match pt.task.status {
        GanttTaskStatus::Critical => pal.accent.as_str(),
        GanttTaskStatus::Active => pal.accent.as_str(),
        _ => pal.border.as_str(),
      };
      let stroke_w = match pt.task.status {
        GanttTaskStatus::Critical | GanttTaskStatus::Active => 1.6,
        _ => 1.2,
      };
      let dash_attr = if pt.task.status == GanttTaskStatus::Planned {
        r#" stroke-dasharray="4 2""#
      } else {
        ""
      };

      // Base task bar fill.
      canvas.push_raw(&format!(
        r#"      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="6" fill="{fill}"{shadow}/>"#,
        x = r.x,
        y = r.y,
        w = r.w,
        h = r.h,
        fill = pal.fill,
        shadow = theme.card_shadow_attr(),
      ));
      canvas.push_raw("\n");

      // WCAG-AA progress fill body (`header_bg`) + crisp saturated bottom progress rail (`accent`).
      if pct > 0 {
        let prog_w = (r.w * (f64::from(pct.min(100)) / 100.0)).max(6.0).min(r.w);
        canvas.push_raw(&format!(
          r#"      <rect x="{x:.1}" y="{y:.1}" width="{pw:.1}" height="{h:.1}" rx="6" fill="{hbg}"/>"#,
          x = r.x,
          y = r.y,
          pw = prog_w,
          h = r.h,
          hbg = pal.header_bg,
        ));
        canvas.push_raw("\n");
        let rail_x = r.x + 3.0;
        let rail_w = (prog_w - 6.0).max(2.0).min((r.w - 6.0).max(2.0));
        canvas.push_raw(&format!(
          r#"      <rect x="{rail_x:.1}" y="{ry:.1}" width="{rail_w:.1}" height="3.2" rx="1.6" fill="{acc}"/>"#,
          ry = r.bottom() - 4.2,
          acc = pal.accent,
        ));
        canvas.push_raw("\n");
      }

      // Critical / Active crisp left accent bar inset cleanly inside border.
      if matches!(
        pt.task.status,
        GanttTaskStatus::Critical | GanttTaskStatus::Active
      ) {
        canvas.push_raw(&format!(
          r#"      <rect x="{lx:.1}" y="{ly:.1}" width="3.5" height="{lh:.1}" rx="1.75" fill="{acc}"/>"#,
          lx = r.x + 2.0,
          ly = r.y + 4.0,
          lh = (r.h - 8.0).max(4.0),
          acc = pal.accent,
        ));
        canvas.push_raw("\n");
      }

      // Outer border drawn last so inner progress tint never bleeds past rounded corners.
      canvas.push_raw(&format!(
        r#"      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="6" fill="none" stroke="{border_stroke}" stroke-width="{stroke_w:.1}"{dash_attr}/>"#,
        x = r.x,
        y = r.y,
        w = r.w,
        h = r.h,
      ));
      canvas.push_raw("\n");

      // Done checkmark glyph inside bar when space permits.
      if pt.task.status == GanttTaskStatus::Done && r.w >= 26.0 {
        let cx = r.x + 11.0;
        let cy = r.center_y();
        canvas.push_raw(&format!(
          r#"      <path d="M {x1:.1} {y1:.1} L {x2:.1} {y2:.1} L {x3:.1} {y3:.1}" fill="none" stroke="{acc}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
          x1 = cx - 3.5,
          y1 = cy + 0.2,
          x2 = cx - 1.0,
          y2 = cy + 2.8,
          x3 = cx + 3.8,
          y3 = cy - 2.6,
          acc = pal.accent,
        ));
        canvas.push_raw("\n");
      }
    }

    // Bar or Milestone caption text.
    if let Some(cs) = &pt.caption_shaped {
      if pt.caption_inside {
        let left_pad = if pt.task.status == GanttTaskStatus::Done {
          18.0
        } else {
          6.0
        };
        let tx = r.x + left_pad;
        let tw = (r.w - left_pad - 6.0).max(12.0);
        let ty = r.y + (r.h - 2.0 - f64::from(cs.total_height)) * 0.5;
        canvas.push_raw(&cs.render_svg_text(
          tx as f32,
          ty as f32,
          tw as f32,
          TextAlign::Center,
          &pal.ink,
          mode,
        ));
      } else if let Some(cr) = pt.caption_rect {
        let ty = cr.y + (cr.h - f64::from(cs.total_height)) * 0.5;
        canvas.push_raw(&cs.render_svg_text(
          cr.x as f32,
          ty as f32,
          cr.w as f32,
          TextAlign::Left,
          &theme.ink_secondary,
          mode,
        ));
      }
    }

    canvas.push_raw("    </g>\n");
  }
  canvas.push_raw("  </g>\n");

  // 7. Crisp bottom status legend.
  emit_gantt_legend(
    &mut canvas,
    chart_x,
    chart_bot + 14.0,
    chart_w,
    gantt,
    today_date,
    theme,
    text_engine,
    mode,
  );

  // Re-assert crisp outer frame border around chart table.
  canvas.push_raw(&format!(
    r#"  <rect x="{chart_x:.1}" y="{chart_y:.1}" width="{chart_w:.1}" height="{chart_h:.1}" rx="10" fill="none" stroke="{bd}" stroke-width="1.2"/>"#,
    bd = theme.border,
  ));
  canvas.push_raw("\n");

  canvas.finish()
}

#[allow(clippy::too_many_arguments)]
fn emit_gantt_legend(
  canvas: &mut SvgCanvas,
  x: f64,
  y: f64,
  w: f64,
  gantt: &GanttDiagram,
  today_date: Option<CivilDate>,
  theme: &ResolvedTheme,
  text_engine: &mut TextEngine,
  mode: TextRenderMode,
) {
  let style = TextStyle::sans(
    theme.typography.badge_size,
    theme.typography.badge_line_height,
    FontWeight::Regular,
  );

  // Collect statuses present (always show at least Active/Done/Planned or Milestone).
  let has_done = gantt
    .tasks
    .iter()
    .any(|t| t.status == GanttTaskStatus::Done);
  let has_active = gantt
    .tasks
    .iter()
    .any(|t| t.status == GanttTaskStatus::Active);
  let has_planned = gantt
    .tasks
    .iter()
    .any(|t| t.status == GanttTaskStatus::Planned);
  let has_crit = gantt
    .tasks
    .iter()
    .any(|t| t.status == GanttTaskStatus::Critical);
  let has_ms = gantt
    .tasks
    .iter()
    .any(|t| t.status == GanttTaskStatus::Milestone);

  enum SwatchKind {
    Bar(Tone, bool),
    Diamond(Tone),
    TodayLine,
  }

  let mut items: Vec<(SwatchKind, String)> = Vec::new();
  if has_done {
    items.push((SwatchKind::Bar(Tone::Green, false), "Done".to_owned()));
  }
  if has_active {
    items.push((SwatchKind::Bar(Tone::Blue, false), "Active".to_owned()));
  }
  if has_planned {
    items.push((SwatchKind::Bar(Tone::Slate, true), "Planned".to_owned()));
  }
  if has_crit {
    items.push((SwatchKind::Bar(Tone::Red, false), "Critical".to_owned()));
  }
  if has_ms {
    items.push((SwatchKind::Diamond(Tone::Purple), "Milestone".to_owned()));
  }
  if let Some(td) = today_date {
    items.push((
      SwatchKind::TodayLine,
      format!("Today ({})", td.format_iso()),
    ));
  }
  if items.is_empty() {
    return;
  }

  let mut measured: Vec<(SwatchKind, ShapedText, f64)> = Vec::with_capacity(items.len());
  let mut total_w = 0.0;
  for (kind, label) in items {
    let shaped = text_engine.shape(&label, style, None);
    let item_w = 18.0 + f64::from(shaped.max_line_width) + 20.0;
    total_w += item_w;
    measured.push((kind, shaped, item_w));
  }
  let pill_w = (total_w + 16.0).min(w);
  let pill_x = x + (w - pill_w).max(0.0);
  let pill_h = 26.0;
  let cy = y + pill_h * 0.5;

  canvas.push_raw(&format!(
    r#"  <g class="gantt-legend">
    <rect x="{pill_x:.1}" y="{y:.1}" width="{pill_w:.1}" height="{pill_h:.1}" rx="13" fill="{surf}" stroke="{bds}" stroke-width="1"/>
"#,
    surf = theme.surface,
    bds = theme.border_subtle,
  ));

  let mut cur_x = pill_x + 14.0;
  for (kind, shaped, item_w) in measured {
    if cur_x + item_w > pill_x + pill_w + 4.0 {
      break;
    }
    match kind {
      SwatchKind::Bar(tone, dashed) => {
        let pal = theme.tone(tone);
        let dash = if dashed {
          r#" stroke-dasharray="3 1.5""#
        } else {
          ""
        };
        canvas.push_raw(&format!(
          r#"    <rect x="{cur_x:.1}" y="{sy:.1}" width="12" height="8" rx="2.5" fill="{fill}" stroke="{acc}" stroke-width="1.3"{dash}/>"#,
          sy = cy - 4.0,
          fill = pal.header_bg,
          acc = pal.accent,
        ));
        canvas.push_raw("\n");
      }
      SwatchKind::Diamond(tone) => {
        let pal = theme.tone(tone);
        let dx = cur_x + 6.0;
        canvas.push_raw(&format!(
          r#"    <polygon points="{dx:.1},{yt:.1} {xr:.1},{cy:.1} {dx:.1},{yb:.1} {xl:.1},{cy:.1}" fill="{acc}"/>"#,
          yt = cy - 5.0,
          yb = cy + 5.0,
          xl = dx - 5.0,
          xr = dx + 5.0,
          acc = pal.accent,
        ));
        canvas.push_raw("\n");
      }
      SwatchKind::TodayLine => {
        let lx = cur_x + 6.0;
        canvas.push_raw(&format!(
          r#"    <line x1="{lx:.1}" y1="{y1:.1}" x2="{lx:.1}" y2="{y2:.1}" stroke="{acc}" stroke-width="1.8" stroke-dasharray="3 2"/>"#,
          y1 = cy - 6.0,
          y2 = cy + 6.0,
          acc = theme.accent,
        ));
        canvas.push_raw("\n");
      }
    }

    let ty = y + (pill_h - f64::from(shaped.total_height)) * 0.5;
    canvas.push_raw(&shaped.render_svg_text(
      (cur_x + 17.0) as f32,
      ty as f32,
      (f64::from(shaped.max_line_width) + 6.0) as f32,
      TextAlign::Left,
      &theme.ink_secondary,
      mode,
    ));
    cur_x += item_w;
  }

  canvas.push_raw("  </g>\n");
}

#[cfg(all(test, feature = "bundled-fonts"))]
mod tests {
  use crate::ir::{Document, ThemePreset};
  use crate::render::Engine;

  const GANTT_GOLDEN: &str =
    include_str!("../../../../fixtures/gantt-release-roadmap.specdraw.yaml");

  #[test]
  fn gantt_golden_fixture_passes_all_8_lint_gates_across_all_5_themes() {
    let mut doc = Document::from_yaml(GANTT_GOLDEN).expect("parse gantt golden fixture");
    let mut engine = Engine::bundled();

    for preset in ThemePreset::ALL {
      doc.theme.preset = preset;
      let rendered = engine.render(&doc).expect("render gantt");
      assert!(
        rendered.report.ok,
        "gantt under {:?} failed lint: {:?}",
        preset, rendered.report.diagnostics
      );
      assert_eq!(
        rendered.report.warning_count, 0,
        "gantt under {:?} emitted warnings: {:?}",
        preset, rendered.report.diagnostics
      );
      assert!(!rendered.svg.contains("<foreignObject"));
      assert!(rendered.svg.contains(r#"data-diagram-kind="gantt""#));
      assert!(rendered.svg.contains("gantt-today"));
      assert!(rendered.svg.contains("gantt-legend"));
      assert!(rendered.svg.contains(r#"data-node="ir_spec""#));
      assert!(rendered.svg.contains(r#"data-node="m_beta""#));
    }
  }

  #[test]
  fn gantt_overlapping_cross_swimlane_deps_route_vertically_and_clear_narrow_captions() {
    let raw =
      include_str!("../../../../fixtures/stress/25-gantt-multi-quarter-platform.specdraw.yaml");
    let doc = Document::from_yaml(raw).expect("parse gantt stress fixture");
    let mut engine = Engine::bundled();
    let rendered = engine.render(&doc).expect("render gantt stress fixture");

    assert!(
      rendered.report.ok && rendered.report.warning_count == 0,
      "stress gantt must pass --strict with 0 warnings: {:?}",
      rendered.report.diagnostics
    );

    // Overlapping cross-swimlane dependency `t_icons -> t_play` (both overlap in June 2026)
    // must exit vertically from Bottom of `t_icons` and enter Top of `t_play`.
    let t_icons = rendered
      .scene
      .nodes
      .iter()
      .find(|n| n.id == "t_icons")
      .expect("t_icons bar");
    let t_play = rendered
      .scene
      .nodes
      .iter()
      .find(|n| n.id == "t_play")
      .expect("t_play bar");
    let dep = rendered
      .scene
      .edges
      .iter()
      .find(|e| e.from_id == "t_icons" && e.to_id == "t_play")
      .expect("t_icons->t_play dep");
    let start = dep.points.first().expect("start pt");
    let end = dep.points.last().expect("end pt");
    assert!(
      (start.y - t_icons.rect.bottom()).abs() < 1.5 && (end.y - t_play.rect.y).abs() < 1.5,
      "overlapping cross-swimlane dep should route Bottom->Top: src={:?}, dst={:?}, pts={:?}",
      t_icons.rect,
      t_play.rect,
      dep.points
    );
  }
}
