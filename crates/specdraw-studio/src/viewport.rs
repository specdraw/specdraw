//! Pure viewport camera math, alignment-guide snapping, and typed JS↔Rust
//! IPC protocol for the thin WebView canvas controller (`assets/viewport.js`).
//!
//! All pan, wheel-zoom, and node-drag preview frames run inside `viewport.js`
//! using `setPointerCapture` + `requestAnimationFrame` + CSS `transform: matrix(...)`
//! with **zero per-frame Rust IPC**. Rust only receives discrete commit events
//! on `pointerup` / wheel settle / click / contextmenu.

use serde::{Deserialize, Serialize};
use specdraw_core::geometry::{Rect, snap_to_grid};
use specdraw_core::ir::Side;

use crate::state::{EdgeEnd, EntityKind};

/// Default Studio stage fit insets (px) leaving extra bottom clearance for the
/// floating bottom `Toolbar` (`bottom: 14px` + ~40px height + 18px breathing room).
pub const STAGE_FIT_INSET_TOP: f64 = 24.0;
pub const STAGE_FIT_INSET_RIGHT: f64 = 24.0;
pub const STAGE_FIT_INSET_BOTTOM: f64 = 72.0;
pub const STAGE_FIT_INSET_LEFT: f64 = 24.0;

/// Minimum allowed interactive zoom scale (`15%`).
pub const MIN_ZOOM: f64 = 0.15;
/// Maximum allowed interactive zoom scale (`400%`).
pub const MAX_ZOOM: f64 = 4.0;
/// Canonical layout grid snap step (`8px`, used for Shift-constrained drag & keyboard nudges).
pub const GRID_STEP: f64 = 8.0;
/// Free arbitrary canvas drag granularity (`1px`, no forced quantization on mouse drop).
pub const FREE_DRAG_GRID_STEP: f64 = 1.0;
/// Alignment guide magnetic capture tolerance in SVG pixels (crisp, non-sticky).
pub const ALIGN_SNAP_TOL: f64 = 4.5;

/// 2D affine viewport camera (`screen = svg * zoom + pan`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ViewportCamera {
  pub zoom: f64,
  pub pan_x: f64,
  pub pan_y: f64,
}

impl Default for ViewportCamera {
  fn default() -> Self {
    Self {
      zoom: 1.0,
      pan_x: 24.0,
      pan_y: 24.0,
    }
  }
}

impl ViewportCamera {
  /// Constructs a clamped, finite viewport camera.
  #[must_use]
  pub fn new(zoom: f64, pan_x: f64, pan_y: f64) -> Self {
    Self { zoom, pan_x, pan_y }.clamped()
  }

  /// Ensures zoom stays within `[MIN_ZOOM, MAX_ZOOM]` and rejects non-finite values.
  #[must_use]
  pub fn clamped(self) -> Self {
    let zoom = if self.zoom.is_finite() {
      self.zoom.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
      1.0
    };
    let pan_x = if self.pan_x.is_finite() {
      self.pan_x
    } else {
      0.0
    };
    let pan_y = if self.pan_y.is_finite() {
      self.pan_y
    } else {
      0.0
    };
    Self { zoom, pan_x, pan_y }
  }

  /// Formats the CSS `transform` value (`matrix(z, 0, 0, z, tx, ty)`).
  #[must_use]
  pub fn to_css_matrix(self) -> String {
    let c = self.clamped();
    format!(
      "matrix({:.4}, 0, 0, {:.4}, {:.2}, {:.2})",
      c.zoom, c.zoom, c.pan_x, c.pan_y
    )
  }

  /// Returns zoom as an integer percentage (`15`..=`400`).
  #[must_use]
  pub fn zoom_percent(self) -> u32 {
    (self.clamped().zoom * 100.0).round() as u32
  }

  /// Converts viewport-local screen coordinates into SVG canvas coordinates.
  #[must_use]
  pub fn screen_to_svg(self, screen_x: f64, screen_y: f64) -> (f64, f64) {
    let c = self.clamped();
    ((screen_x - c.pan_x) / c.zoom, (screen_y - c.pan_y) / c.zoom)
  }

  /// Converts SVG canvas coordinates into viewport-local screen coordinates.
  #[must_use]
  pub fn svg_to_screen(self, svg_x: f64, svg_y: f64) -> (f64, f64) {
    let c = self.clamped();
    (svg_x * c.zoom + c.pan_x, svg_y * c.zoom + c.pan_y)
  }

  /// Zooms by `factor` while keeping the SVG point under `(cursor_x, cursor_y)` stationary.
  #[must_use]
  pub fn zoom_around(self, cursor_x: f64, cursor_y: f64, factor: f64) -> Self {
    let cur = self.clamped();
    if !factor.is_finite() || factor <= 0.0 {
      return cur;
    }
    let (svg_x, svg_y) = cur.screen_to_svg(cursor_x, cursor_y);
    let next_zoom = (cur.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    Self {
      zoom: next_zoom,
      pan_x: cursor_x - svg_x * next_zoom,
      pan_y: cursor_y - svg_y * next_zoom,
    }
  }

  /// Computes a centered camera that fits `(canvas_w, canvas_h)` inside
  /// `(viewport_w, viewport_h)` with symmetric `margin` on all four sides.
  #[must_use]
  pub fn fit_canvas(
    canvas_w: f64,
    canvas_h: f64,
    viewport_w: f64,
    viewport_h: f64,
    margin: f64,
  ) -> Self {
    Self::fit_canvas_insets(
      canvas_w, canvas_h, viewport_w, viewport_h, margin, margin, margin, margin,
    )
  }

  /// Computes a camera that fits `(canvas_w, canvas_h)` inside the inset safe
  /// box `(top, right, bottom, left)` of `(viewport_w, viewport_h)`.
  #[must_use]
  #[allow(clippy::too_many_arguments)]
  pub fn fit_canvas_insets(
    canvas_w: f64,
    canvas_h: f64,
    viewport_w: f64,
    viewport_h: f64,
    top: f64,
    right: f64,
    bottom: f64,
    left: f64,
  ) -> Self {
    if canvas_w <= 0.0 || canvas_h <= 0.0 || viewport_w <= 0.0 || viewport_h <= 0.0 {
      return Self::default();
    }
    let avail_w = (viewport_w - left - right).max(64.0);
    let avail_h = (viewport_h - top - bottom).max(64.0);
    let raw_zoom = (avail_w / canvas_w).min(avail_h / canvas_h);
    let zoom = raw_zoom.clamp(MIN_ZOOM, 1.25);
    let pan_x = left + (avail_w - canvas_w * zoom) * 0.5;
    let pan_y = top + (avail_h - canvas_h * zoom) * 0.5;
    Self::new(zoom, pan_x, pan_y)
  }

  /// Fits a diagram inside the Studio canvas stage while reserving bottom
  /// clearance above the floating viewport `Toolbar`.
  #[must_use]
  pub fn fit_stage(canvas_w: f64, canvas_h: f64, viewport_w: f64, viewport_h: f64) -> Self {
    Self::fit_canvas_insets(
      canvas_w,
      canvas_h,
      viewport_w,
      viewport_h,
      STAGE_FIT_INSET_TOP,
      STAGE_FIT_INSET_RIGHT,
      STAGE_FIT_INSET_BOTTOM,
      STAGE_FIT_INSET_LEFT,
    )
  }

  /// Centers a target SVG bounding box (`rect`) inside `(viewport_w, viewport_h)`,
  /// zooming in gently when the current zoom is too far out to read the entity.
  #[must_use]
  pub fn focus_rect(self, rect: Rect, viewport_w: f64, viewport_h: f64) -> Self {
    if viewport_w <= 0.0 || viewport_h <= 0.0 {
      return self.clamped();
    }
    let cur = self.clamped();
    let fit_w = (viewport_w * 0.55) / rect.w.max(32.0);
    let fit_h = (viewport_h * 0.55) / rect.h.max(32.0);
    let target_zoom = cur.zoom.max(0.9).min(fit_w.min(fit_h).clamp(0.5, 1.8));
    let zoom = target_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    let pan_x = viewport_w * 0.5 - rect.center_x() * zoom;
    let pan_y = viewport_h * 0.5 - rect.center_y() * zoom;
    Self::new(zoom, pan_x, pan_y)
  }
}

/// Orientation of an interactive alignment reference guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuideOrientation {
  Vertical,
  Horizontal,
}

/// Visual alignment guide line emitted when a dragged node snaps to a peer edge/center.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AlignmentGuide {
  pub orientation: GuideOrientation,
  /// X coordinate for `Vertical` guides, or Y coordinate for `Horizontal` guides.
  pub position: f64,
  pub span_start: f64,
  pub span_end: f64,
}

/// Lightweight peer bounding box synced to `viewport.js` for zero-IPC magnetic snap guides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeerNodeBox {
  pub id: String,
  pub x: f64,
  pub y: f64,
  pub w: f64,
  pub h: f64,
}

impl PeerNodeBox {
  #[must_use]
  pub fn from_rect(id: impl Into<String>, rect: Rect) -> Self {
    Self {
      id: id.into(),
      x: rect.x,
      y: rect.y,
      w: rect.w,
      h: rect.h,
    }
  }

  #[must_use]
  pub fn rect(&self) -> Rect {
    Rect::new(self.x, self.y, self.w, self.h)
  }
}

/// Result of snapping a raw drag delta against peer alignment lines and the 8px grid.
#[derive(Debug, Clone, PartialEq)]
pub struct SnappedDragResult {
  pub dx: f64,
  pub dy: f64,
  pub guides: Vec<AlignmentGuide>,
}

/// Snaps `(raw_dx, raw_dy)` for `target` against `peers` within `snap_tol` pixels
/// (checking left/center/right and top/middle/bottom alignment), falling back to
/// `grid_step` snapping along any axis that did not magnetically snap to a peer.
#[must_use]
pub fn snap_drag_delta(
  target: Rect,
  raw_dx: f64,
  raw_dy: f64,
  peers: &[Rect],
  grid_step: f64,
  snap_tol: f64,
) -> SnappedDragResult {
  let cand_x = target.x + raw_dx;
  let cand_y = target.y + raw_dy;

  let target_xs = [cand_x, cand_x + target.w * 0.5, cand_x + target.w];
  let target_ys = [cand_y, cand_y + target.h * 0.5, cand_y + target.h];

  let mut best_x: Option<(f64, f64, f64, f64)> = None; // (abs_err, correction, guide_x, peer_span_min..max)
  let mut best_y: Option<(f64, f64, f64, f64)> = None;

  for peer in peers {
    // Only snap matching edge/center pairs (left↔left, center↔center, right↔right;
    // top↔top, middle↔middle, bottom↔bottom) so guides never pull nodes into 0px edge collisions.
    let peer_xs = [peer.x, peer.center_x(), peer.right()];
    for (&tx, &px) in target_xs.iter().zip(peer_xs.iter()) {
      let diff = px - tx;
      let err = diff.abs();
      if err <= snap_tol && best_x.is_none_or(|(best_err, _, _, _)| err < best_err) {
        let span_min = peer.y.min(cand_y);
        let span_max = peer.bottom().max(cand_y + target.h);
        best_x = Some((err, diff, px, span_max - span_min));
      }
    }

    let peer_ys = [peer.y, peer.center_y(), peer.bottom()];
    for (&ty, &py) in target_ys.iter().zip(peer_ys.iter()) {
      let diff = py - ty;
      let err = diff.abs();
      if err <= snap_tol && best_y.is_none_or(|(best_err, _, _, _)| err < best_err) {
        let span_min = peer.x.min(cand_x);
        let span_max = peer.right().max(cand_x + target.w);
        best_y = Some((err, diff, py, span_max - span_min));
      }
    }
  }

  let mut guides = Vec::new();
  let dx = if let Some((_, correction, guide_x, _)) = best_x {
    let snapped_dx = (raw_dx + correction).round();
    let final_y = target.y + raw_dy;
    let mut min_y = final_y;
    let mut max_y = final_y + target.h;
    for peer in peers {
      if (peer.x - guide_x).abs() <= 0.5
        || (peer.center_x() - guide_x).abs() <= 0.5
        || (peer.right() - guide_x).abs() <= 0.5
      {
        min_y = min_y.min(peer.y);
        max_y = max_y.max(peer.bottom());
      }
    }
    guides.push(AlignmentGuide {
      orientation: GuideOrientation::Vertical,
      position: guide_x,
      span_start: min_y - 12.0,
      span_end: max_y + 12.0,
    });
    snapped_dx
  } else {
    snap_axis(raw_dx, grid_step)
  };

  let dy = if let Some((_, correction, guide_y, _)) = best_y {
    let snapped_dy = (raw_dy + correction).round();
    let final_x = target.x + dx;
    let mut min_x = final_x;
    let mut max_x = final_x + target.w;
    for peer in peers {
      if (peer.y - guide_y).abs() <= 0.5
        || (peer.center_y() - guide_y).abs() <= 0.5
        || (peer.bottom() - guide_y).abs() <= 0.5
      {
        min_x = min_x.min(peer.x);
        max_x = max_x.max(peer.right());
      }
    }
    guides.push(AlignmentGuide {
      orientation: GuideOrientation::Horizontal,
      position: guide_y,
      span_start: min_x - 12.0,
      span_end: max_x + 12.0,
    });
    snapped_dy
  } else {
    snap_axis(raw_dy, grid_step)
  };

  SnappedDragResult { dx, dy, guides }
}

fn snap_axis(delta: f64, grid_step: f64) -> f64 {
  if !delta.is_finite() {
    return 0.0;
  }
  if grid_step <= 0.0 {
    return delta.round();
  }
  if (grid_step - GRID_STEP).abs() <= f64::EPSILON {
    snap_to_grid(delta)
  } else {
    (delta / grid_step).round() * grid_step
  }
}

/// Commands pushed from Rust to `viewport.js` over the Dioxus eval channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ViewportCommand {
  Init {
    stage_id: String,
    camera: ViewportCamera,
    grid_step: f64,
    snap_tol: f64,
    peers: Vec<PeerNodeBox>,
  },
  SetCamera {
    camera: ViewportCamera,
  },
  UpdatePeers {
    peers: Vec<PeerNodeBox>,
  },
  SetSelection {
    entity_id: Option<String>,
    entity_kind: Option<String>,
    #[serde(default)]
    selected_ids: Vec<String>,
  },
  ScrollIrLine {
    line: usize,
  },
  ScheduleIrAutoApply {
    seq: u64,
    delay_ms: u32,
  },
  StartConnectMode {
    from_id: String,
    #[serde(default)]
    from_side: Option<Side>,
  },
  CancelConnectMode,
}

/// Discrete semantic events sent from `viewport.js` back to Rust.
///
/// Never sent during `pointermove` or `wheel` frames — ONLY on gesture commit,
/// click selection, or context-menu request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ViewportEvent {
  StageResized {
    width: f64,
    height: f64,
  },
  FitRequest,
  ViewportCommit {
    zoom: f64,
    pan_x: f64,
    pan_y: f64,
  },
  SelectEntity {
    entity_id: Option<String>,
    entity_kind: Option<String>,
    #[serde(default)]
    additive: bool,
  },
  MarqueeSelect {
    node_ids: Vec<String>,
  },
  EditEntityLabel {
    entity_id: String,
    entity_kind: Option<String>,
  },
  NodeDragCommit {
    node_id: String,
    dx: f64,
    dy: f64,
  },
  NodesMoveCommit {
    node_ids: Vec<String>,
    dx: f64,
    dy: f64,
  },
  IrAutoApplyDue {
    seq: u64,
  },
  EdgeWaypointsCommit {
    edge_key: String,
    waypoints: Vec<(f64, f64)>,
  },
  ConnectNodesCommit {
    from_id: String,
    to_id: String,
    #[serde(default)]
    from_side: Option<Side>,
    #[serde(default)]
    to_side: Option<Side>,
  },
  ConnectToNewNodeCommit {
    from_id: String,
    svg_x: f64,
    svg_y: f64,
    #[serde(default)]
    from_side: Option<Side>,
  },
  ReconnectEdgeCommit {
    edge_key: String,
    end: EdgeEnd,
    new_node_id: String,
  },
  DisconnectEdgeCommit {
    edge_key: String,
  },
  ContextMenuRequest {
    client_x: f64,
    client_y: f64,
    #[serde(default)]
    svg_x: Option<f64>,
    #[serde(default)]
    svg_y: Option<f64>,
    entity_id: Option<String>,
    entity_kind: Option<String>,
  },
}

impl ViewportEvent {
  /// Maps the JS `entity_kind` string tag to a typed [`EntityKind`].
  #[must_use]
  pub fn parse_entity_kind(raw: Option<&str>) -> EntityKind {
    match raw {
      Some("edge") => EntityKind::Edge,
      Some("group") => EntityKind::Group,
      Some("layer") => EntityKind::Layer,
      Some("label") => EntityKind::Label,
      _ => EntityKind::Node,
    }
  }
}

/// Embedded thin JS viewport controller source (`assets/viewport.js`).
pub const VIEWPORT_JS: &str = include_str!("../assets/viewport.js");

/// Wraps `VIEWPORT_JS` for `dioxus::document::eval` execution on Desktop.
#[must_use]
pub fn viewport_eval_script() -> String {
  let trimmed = VIEWPORT_JS.trim_start();
  let body = trimmed.strip_prefix("export ").unwrap_or(trimmed);
  format!("{body}\nreturn await run(dioxus);")
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn screen_and_svg_coordinate_transforms_round_trip_accurately() {
    let cameras = [
      ViewportCamera::new(1.0, 0.0, 0.0),
      ViewportCamera::new(0.25, -320.5, 140.25),
      ViewportCamera::new(2.5, 480.0, -210.0),
      ViewportCamera::new(4.0, 12.0, 12.0),
    ];
    let points = [(0.0, 0.0), (144.0, 288.0), (1200.5, 760.25), (-40.0, 99.0)];
    for cam in cameras {
      for (sx, sy) in points {
        let (vx, vy) = cam.screen_to_svg(sx, sy);
        let (rx, ry) = cam.svg_to_screen(vx, vy);
        assert!((rx - sx).abs() < 1e-9, "x mismatch: {rx} vs {sx}");
        assert!((ry - sy).abs() < 1e-9, "y mismatch: {ry} vs {sy}");
      }
    }
  }

  #[test]
  fn zoom_around_keeps_svg_point_under_cursor_stationary() {
    let cam = ViewportCamera::new(0.85, 64.0, -32.0);
    let cursor = (512.0, 384.0);
    let before = cam.screen_to_svg(cursor.0, cursor.1);

    let zoomed_in = cam.zoom_around(cursor.0, cursor.1, 1.35);
    let after_in = zoomed_in.screen_to_svg(cursor.0, cursor.1);
    assert!((before.0 - after_in.0).abs() < 1e-9);
    assert!((before.1 - after_in.1).abs() < 1e-9);

    let zoomed_out = zoomed_in.zoom_around(cursor.0, cursor.1, 0.4);
    let after_out = zoomed_out.screen_to_svg(cursor.0, cursor.1);
    assert!((before.0 - after_out.0).abs() < 1e-9);
    assert!((before.1 - after_out.1).abs() < 1e-9);
  }

  #[test]
  fn camera_clamps_zoom_bounds_and_rejects_non_finite_values() {
    let low = ViewportCamera::new(0.01, f64::NAN, f64::INFINITY);
    assert_eq!(low.zoom, MIN_ZOOM);
    assert_eq!(low.pan_x, 0.0);
    assert_eq!(low.pan_y, 0.0);

    let high = ViewportCamera::new(99.0, 10.0, 20.0);
    assert_eq!(high.zoom, MAX_ZOOM);
    assert!(
      high
        .to_css_matrix()
        .starts_with("matrix(4.0000, 0, 0, 4.0000")
    );
  }

  #[test]
  fn fit_canvas_and_focus_rect_center_targets_inside_viewport() {
    let fit = ViewportCamera::fit_canvas(1440.0, 900.0, 960.0, 720.0, 32.0);
    assert!(fit.zoom >= MIN_ZOOM && fit.zoom <= 1.25);
    let (left, top) = fit.svg_to_screen(0.0, 0.0);
    let (right, bottom) = fit.svg_to_screen(1440.0, 900.0);
    assert!(left >= 31.0 && right <= 929.0);
    assert!(top >= 31.0 && bottom <= 689.0);

    let target = Rect::new(800.0, 500.0, 160.0, 72.0);
    let focused = fit.focus_rect(target, 960.0, 720.0);
    let (cx, cy) = focused.svg_to_screen(target.center_x(), target.center_y());
    assert!((cx - 480.0).abs() < 1e-6);
    assert!((cy - 360.0).abs() < 1e-6);

    // Tall portrait diagram fitted to the Studio stage must clear the 72px bottom toolbar zone.
    let tall = ViewportCamera::fit_stage(680.0, 1280.0, 840.0, 680.0);
    let (tall_left, tall_top) = tall.svg_to_screen(0.0, 0.0);
    let (tall_right, tall_bottom) = tall.svg_to_screen(680.0, 1280.0);
    assert!(tall_left >= STAGE_FIT_INSET_LEFT - 0.5);
    assert!(tall_right <= 840.0 - STAGE_FIT_INSET_RIGHT + 0.5);
    assert!(tall_top >= STAGE_FIT_INSET_TOP - 0.5);
    assert!(
      tall_bottom <= 680.0 - STAGE_FIT_INSET_BOTTOM + 0.5,
      "fit_stage bottom ({tall_bottom}) must clear bottom toolbar ({})",
      680.0 - STAGE_FIT_INSET_BOTTOM
    );
  }

  #[test]
  fn snap_drag_delta_prefers_peer_alignment_and_falls_back_to_8px_grid() {
    let dragged = Rect::new(100.0, 100.0, 120.0, 60.0);
    let peer = Rect::new(300.0, 150.0, 120.0, 60.0);

    // Dragged down by +47px -> cand_y=147, within 6px of peer.y=150 -> magnetically snaps to +50px & emits horizontal guide.
    let snapped = snap_drag_delta(dragged, 21.0, 47.0, &[peer], GRID_STEP, ALIGN_SNAP_TOL);
    assert_eq!(snapped.dx, 24.0); // 21 snapped to 8px grid
    assert_eq!(snapped.dy, 50.0); // magnetically aligned to peer top y=150
    assert_eq!(snapped.guides.len(), 1);
    assert_eq!(snapped.guides[0].orientation, GuideOrientation::Horizontal);
    assert!((snapped.guides[0].position - 150.0).abs() < 1e-6);

    // Far from any peer -> pure 8px grid snap on both axes and zero guides.
    let grid_only = snap_drag_delta(dragged, -19.0, 13.0, &[peer], GRID_STEP, ALIGN_SNAP_TOL);
    assert_eq!(grid_only.dx, -16.0);
    assert_eq!(grid_only.dy, 16.0);
    assert!(grid_only.guides.is_empty());

    // Free drag (grid_step = 1.0) places at exact arbitrary pixel when not near a matching edge.
    let free = snap_drag_delta(
      dragged,
      23.0,
      -17.0,
      &[peer],
      FREE_DRAG_GRID_STEP,
      ALIGN_SNAP_TOL,
    );
    assert_eq!(free.dx, 23.0);
    assert_eq!(free.dy, -17.0);
    assert!(free.guides.is_empty());

    // Reverse verification: dragged.right() (100+120+78=298) within 2px of peer.left() (300)
    // must NOT magnetically pull cards into a 0px edge collision!
    let no_kiss = snap_drag_delta(
      dragged,
      78.0,
      11.0,
      &[peer],
      FREE_DRAG_GRID_STEP,
      ALIGN_SNAP_TOL,
    );
    assert_eq!(no_kiss.dx, 78.0);
    assert!(
      no_kiss.guides.is_empty(),
      "cross-edge left↔right proximity must not emit collision-inducing snap guides"
    );
  }

  #[test]
  fn protocol_messages_serialize_and_deserialize_losslessly() {
    let cmd = ViewportCommand::Init {
      stage_id: "stage-1".to_owned(),
      camera: ViewportCamera::new(1.25, 40.0, -16.0),
      grid_step: 8.0,
      snap_tol: 6.0,
      peers: vec![PeerNodeBox::from_rect(
        "n1",
        Rect::new(10.0, 20.0, 100.0, 50.0),
      )],
    };
    let json = serde_json::to_string(&cmd).expect("serialize cmd");
    let back: ViewportCommand = serde_json::from_str(&json).expect("deserialize cmd");
    assert_eq!(cmd, back);

    let ev_json = r#"{"type":"node_drag_commit","node_id":"ir_codec","dx":16.0,"dy":-8.0}"#;
    let ev: ViewportEvent = serde_json::from_str(ev_json).expect("parse drag commit");
    assert_eq!(
      ev,
      ViewportEvent::NodeDragCommit {
        node_id: "ir_codec".to_owned(),
        dx: 16.0,
        dy: -8.0
      }
    );

    let ev_resize: ViewportEvent =
      serde_json::from_str(r#"{"type":"stage_resized","width":912.5,"height":684.0}"#)
        .expect("parse stage resized");
    assert_eq!(
      ev_resize,
      ViewportEvent::StageResized {
        width: 912.5,
        height: 684.0,
      }
    );

    let sel_cmd = ViewportCommand::SetSelection {
      entity_id: Some("e1".to_owned()),
      entity_kind: Some("edge".to_owned()),
      selected_ids: vec!["n1".to_owned(), "n2".to_owned()],
    };
    let sel_json = serde_json::to_string(&sel_cmd).expect("serialize sel");
    let sel_back: ViewportCommand = serde_json::from_str(&sel_json).expect("deserialize sel");
    assert_eq!(sel_cmd, sel_back);

    let ev_marquee: ViewportEvent =
      serde_json::from_str(r#"{"type":"marquee_select","node_ids":["a","b"]}"#)
        .expect("parse marquee");
    assert_eq!(
      ev_marquee,
      ViewportEvent::MarqueeSelect {
        node_ids: vec!["a".to_owned(), "b".to_owned()],
      }
    );

    let ev_multi_move: ViewportEvent = serde_json::from_str(
      r#"{"type":"nodes_move_commit","node_ids":["a","b"],"dx":16.0,"dy":-8.0}"#,
    )
    .expect("parse batch move");
    assert_eq!(
      ev_multi_move,
      ViewportEvent::NodesMoveCommit {
        node_ids: vec!["a".to_owned(), "b".to_owned()],
        dx: 16.0,
        dy: -8.0,
      }
    );

    let ev_fit: ViewportEvent =
      serde_json::from_str(r#"{"type":"fit_request"}"#).expect("parse fit request");
    assert_eq!(ev_fit, ViewportEvent::FitRequest);

    let ev_edit: ViewportEvent = serde_json::from_str(
      r#"{"type":"edit_entity_label","entity_id":"start","entity_kind":"node"}"#,
    )
    .expect("parse edit entity label");
    assert_eq!(
      ev_edit,
      ViewportEvent::EditEntityLabel {
        entity_id: "start".to_owned(),
        entity_kind: Some("node".to_owned()),
      }
    );

    let ev_wp: ViewportEvent = serde_json::from_str(
      r#"{"type":"edge_waypoints_commit","edge_key":"e1","waypoints":[[120.0,240.0],[260.0,240.0]]}"#,
    )
    .expect("parse edge waypoints commit");
    assert_eq!(
      ev_wp,
      ViewportEvent::EdgeWaypointsCommit {
        edge_key: "e1".to_owned(),
        waypoints: vec![(120.0, 240.0), (260.0, 240.0)],
      }
    );

    let start_conn = ViewportCommand::StartConnectMode {
      from_id: "start".to_owned(),
      from_side: Some(Side::Right),
    };
    let start_conn_json = serde_json::to_string(&start_conn).expect("serialize start connect");
    assert_eq!(
      serde_json::from_str::<ViewportCommand>(&start_conn_json).expect("parse start connect"),
      start_conn
    );

    let ev_conn: ViewportEvent = serde_json::from_str(
      r#"{"type":"connect_nodes_commit","from_id":"a","to_id":"b","from_side":"right","to_side":"left"}"#,
    )
    .expect("parse connect nodes");
    assert_eq!(
      ev_conn,
      ViewportEvent::ConnectNodesCommit {
        from_id: "a".to_owned(),
        to_id: "b".to_owned(),
        from_side: Some(Side::Right),
        to_side: Some(Side::Left),
      }
    );

    let ev_conn_new: ViewportEvent = serde_json::from_str(
      r#"{"type":"connect_to_new_node_commit","from_id":"a","svg_x":420.0,"svg_y":280.0,"from_side":"bottom"}"#,
    )
    .expect("parse connect new node");
    assert_eq!(
      ev_conn_new,
      ViewportEvent::ConnectToNewNodeCommit {
        from_id: "a".to_owned(),
        svg_x: 420.0,
        svg_y: 280.0,
        from_side: Some(Side::Bottom),
      }
    );

    let ev_reconn: ViewportEvent = serde_json::from_str(
      r#"{"type":"reconnect_edge_commit","edge_key":"e1","end":"to","new_node_id":"c"}"#,
    )
    .expect("parse reconnect edge");
    assert_eq!(
      ev_reconn,
      ViewportEvent::ReconnectEdgeCommit {
        edge_key: "e1".to_owned(),
        end: EdgeEnd::To,
        new_node_id: "c".to_owned(),
      }
    );

    let ev_disc: ViewportEvent =
      serde_json::from_str(r#"{"type":"disconnect_edge_commit","edge_key":"e1"}"#)
        .expect("parse disconnect edge");
    assert_eq!(
      ev_disc,
      ViewportEvent::DisconnectEdgeCommit {
        edge_key: "e1".to_owned(),
      }
    );

    let ev_ctx: ViewportEvent = serde_json::from_str(
      r#"{"type":"context_menu_request","client_x":200.0,"client_y":150.0,"svg_x":120.0,"svg_y":90.0,"entity_id":null,"entity_kind":null}"#,
    )
    .expect("parse context menu with svg coords");
    assert_eq!(
      ev_ctx,
      ViewportEvent::ContextMenuRequest {
        client_x: 200.0,
        client_y: 150.0,
        svg_x: Some(120.0),
        svg_y: Some(90.0),
        entity_id: None,
        entity_kind: None,
      }
    );
  }

  #[test]
  fn viewport_js_contains_zero_eval_and_exports_run() {
    assert!(
      VIEWPORT_JS
        .trim_start()
        .starts_with("export async function run(dioxus)")
    );
    assert!(!VIEWPORT_JS.contains("eval("));
    assert!(!VIEWPORT_JS.contains("new Function"));
    assert!(VIEWPORT_JS.contains("setPointerCapture"));
    assert!(VIEWPORT_JS.contains("requestAnimationFrame"));
    assert!(VIEWPORT_JS.contains("matrix("));
  }
}
