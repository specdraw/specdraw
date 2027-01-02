//! Diagram 1: Layered Architecture Diagram (`kind: "arch"`).
//!
//! Implements deterministic 12-column horizontal swimlane layout, 6 semantic node
//! shapes (`card`, `queue`, `macro`, `kernel`, `database`, `container`),
//! `featured` / `dashed` visual hierarchy, `enclose` container wrapping,
//! 8px-grid A* orthogonal routing, and exact `LintScene` reporting.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::geometry::{Rect, snap_to_grid};
use crate::ir::{
  ArchDiagram, ArchEdge, ArchLayer, ArchNode, ArchShape, DiagramKind, Document, ResolvedOverrides,
  Tone, deterministic_edge_key,
};
use crate::lint::{LintEdge, LintLabel, LintNode, LintScene, TextBoxCheck};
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

const DEFAULT_ARCH_WIDTH: u32 = 1440;
const SIDEBAR_W: f64 = 128.0;
const LANE_GAP: f64 = 24.0;
const LANE_INNER_PAD_X: f64 = 24.0;
const LANE_INNER_PAD_Y: f64 = 22.0;
const ROW_GAP: f64 = 20.0;
const NODE_PAD_X: f64 = 14.0;
const NODE_PAD_Y: f64 = 11.0;
const MIN_NODE_H: f64 = 64.0;
const LEGEND_HEIGHT: f64 = 40.0;

struct PlacedLayer<'a> {
  layer: &'a ArchLayer,
  rect: Rect,
  sidebar_rect: Rect,
  content_rect: Rect,
  sidebar_text: ShapedText,
}

struct PlacedNode<'a> {
  node: &'a ArchNode,
  tone: Tone,
  shape: ArchShape,
  rect: Rect,
  is_container: bool,
  title_shaped: ShapedText,
  subtitle_shaped: Option<ShapedText>,
}

/// Layouts, routes, and renders an `arch` diagram in both `BrowserClean` and
/// `UsvgExact` SVG modes, returning `(svg_browser, svg_usvg, lint_scene)`.
pub fn render_arch(
  doc: &Document,
  arch: &ArchDiagram,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
  custom_icons: &icons::CustomIconRegistry,
  target: RenderTarget,
) -> (String, String, LintScene) {
  let padding = f64::from(doc.canvas.padding);
  let canvas_w_u32 = doc.canvas.width.unwrap_or(DEFAULT_ARCH_WIDTH);
  let canvas_w = f64::from(canvas_w_u32);

  let header_bottom = measure_header_height(&doc.meta, canvas_w_u32, padding, theme, text_engine);
  let legend_reserve = if arch.legend.is_empty() {
    0.0
  } else {
    LEGEND_HEIGHT
  };

  let lane_x = padding;
  let lane_w = (canvas_w - padding * 2.0).max(400.0);
  let content_x = lane_x + SIDEBAR_W + LANE_INNER_PAD_X;
  let content_w = (lane_x + lane_w - LANE_INNER_PAD_X - content_x).max(200.0);

  let sidebar_style = TextStyle::sans(
    theme.typography.layer_title_size,
    theme.typography.layer_title_line_height,
    FontWeight::Bold,
  );
  let title_style = TextStyle::sans(
    theme.typography.node_title_size,
    theme.typography.node_title_line_height,
    FontWeight::Bold,
  );
  let subtitle_style = TextStyle::sans(
    theme.typography.node_subtitle_size,
    theme.typography.node_subtitle_line_height,
    FontWeight::Regular,
  );

  let enclosed_set: HashSet<&str> = arch
    .layers
    .iter()
    .flat_map(|l| l.nodes.iter())
    .flat_map(|n| n.enclose.iter().map(String::as_str))
    .collect();

  // Pass 1: Measure every layer's rows and minimum required height.
  struct DraftLayer<'a> {
    layer: &'a ArchLayer,
    sidebar_text: ShapedText,
    rows: BTreeMap<u8, Vec<DraftNode<'a>>>,
    min_height: f64,
  }
  struct DraftNode<'a> {
    node: &'a ArchNode,
    col: f64,
    span: f64,
    x: f64,
    w: f64,
    min_h: f64,
    is_container: bool,
    title_shaped: ShapedText,
    subtitle_shaped: Option<ShapedText>,
  }

  let mut draft_layers: Vec<DraftLayer<'_>> = Vec::with_capacity(arch.layers.len());
  let mut total_weight = 0.0_f64;

  for layer in &arch.layers {
    total_weight += f64::from(layer.height_weight).max(0.2);
    let sidebar_text =
      text_engine.shape(&layer.name, sidebar_style, Some((SIDEBAR_W - 22.0) as f32));

    // Group non-container nodes by row. Container nodes (`!enclose.is_empty()`) are sized after children.
    let mut rows_raw: BTreeMap<u8, Vec<&ArchNode>> = BTreeMap::new();
    for node in &layer.nodes {
      rows_raw.entry(node.row).or_default().push(node);
    }

    let mut rows: BTreeMap<u8, Vec<DraftNode<'_>>> = BTreeMap::new();
    let mut rows_total_h = 0.0_f64;

    for (row_idx, row_nodes) in rows_raw {
      let regular_count = row_nodes.iter().filter(|n| n.enclose.is_empty()).count();
      let mut auto_idx = 0usize;
      let mut draft_row = Vec::with_capacity(row_nodes.len());
      let mut row_max_h = MIN_NODE_H;

      for node in row_nodes {
        let is_container = !node.enclose.is_empty();
        let (col, span) = resolve_col_span(node, auto_idx, regular_count);
        if !is_container {
          auto_idx += 1;
        }

        let ov = overrides.nodes.get(&node.id);
        let base_x = content_x + (col / 12.0) * content_w;
        let base_w = (span / 12.0) * content_w;
        let w = ov.and_then(|o| o.width).unwrap_or(base_w).max(88.0);
        let x = base_x;

        let has_icon = node
          .icon
          .as_deref()
          .and_then(|id| icons::resolve_icon(id, custom_icons))
          .is_some();
        let (extra_left, extra_right) = arch_node_text_insets(node.shape, has_icon, is_container);
        let avail_text_w = (w - NODE_PAD_X * 2.0 - extra_left - extra_right).max(48.0) as f32;
        let title_shaped = text_engine.shape_balanced(&node.title, title_style, Some(avail_text_w));
        let subtitle_shaped = node
          .subtitle
          .as_deref()
          .filter(|s| !s.trim().is_empty())
          .map(|sub| text_engine.shape_balanced(sub, subtitle_style, Some(avail_text_w)));

        let content_h = f64::from(title_shaped.total_height)
          + subtitle_shaped
            .as_ref()
            .map_or(0.0, |s| 4.0 + f64::from(s.total_height));
        let extra_shape_h = match node.shape {
          ArchShape::Database => 14.0,
          ArchShape::Kernel => 10.0,
          ArchShape::Cache => 6.0,
          ArchShape::Gateway => 4.0,
          ArchShape::Cloud | ArchShape::User => 2.0,
          _ => 0.0,
        };
        let min_h = (content_h + NODE_PAD_Y * 2.0 + extra_shape_h).max(MIN_NODE_H);
        if !is_container {
          row_max_h = row_max_h.max(min_h);
        }

        draft_row.push(DraftNode {
          node,
          col,
          span,
          x,
          w,
          min_h,
          is_container,
          title_shaped,
          subtitle_shaped,
        });
      }

      if rows_total_h > 0.0 {
        rows_total_h += ROW_GAP;
      }
      rows_total_h += row_max_h;
      rows.insert(row_idx, draft_row);
    }

    let extra_enclose = if layer.nodes.iter().any(|n| !n.enclose.is_empty()) {
      32.0
    } else {
      0.0
    };
    let min_sidebar_h = f64::from(sidebar_text.total_height) + 28.0;
    let min_height = (rows_total_h + LANE_INNER_PAD_Y * 2.0 + extra_enclose)
      .max(min_sidebar_h)
      .max(112.0);

    draft_layers.push(DraftLayer {
      layer,
      sidebar_text,
      rows,
      min_height,
    });
  }

  // Pass 2: Allocate final vertical heights for every lane (respecting canvas.height hint
  // while guaranteeing enough room so text never overflows).
  let total_gaps = LANE_GAP * (draft_layers.len().saturating_sub(1) as f64);
  let natural_lanes_h: f64 = draft_layers.iter().map(|l| l.min_height).sum();
  let min_canvas_h = header_bottom + natural_lanes_h + total_gaps + legend_reserve + padding;

  let target_canvas_h = doc
    .canvas
    .height
    .map(f64::from)
    .unwrap_or(min_canvas_h)
    .max(min_canvas_h);
  let avail_lanes_h =
    (target_canvas_h - header_bottom - total_gaps - legend_reserve - padding).max(natural_lanes_h);

  let mut lane_heights: Vec<f64> = Vec::with_capacity(draft_layers.len());
  let mut assigned_total = 0.0_f64;
  for dl in &draft_layers {
    let weighted =
      avail_lanes_h * (f64::from(dl.layer.height_weight).max(0.2) / total_weight.max(0.1));
    let h = snap_to_grid(weighted.max(dl.min_height));
    lane_heights.push(h);
    assigned_total += h;
  }

  let canvas_h_u32 =
    snap_to_grid(header_bottom + assigned_total + total_gaps + legend_reserve + padding).ceil()
      as u32;
  let canvas_h = f64::from(canvas_h_u32);

  // Pass 3: Position layers and nodes cleanly on the 8px grid.
  let mut placed_layers: Vec<PlacedLayer<'_>> = Vec::with_capacity(draft_layers.len());
  let mut placed_nodes: Vec<PlacedNode<'_>> = Vec::new();
  let mut text_checks: Vec<TextBoxCheck> = Vec::new();

  let mut cur_y = snap_to_grid(header_bottom);
  for (dl, lane_h) in draft_layers.into_iter().zip(lane_heights) {
    let lane_rect = Rect::new(lane_x, cur_y, lane_w, lane_h);
    let sidebar_rect = Rect::new(lane_x, cur_y, SIDEBAR_W, lane_h);
    let content_rect = Rect::new(lane_x + SIDEBAR_W, cur_y, lane_w - SIDEBAR_W, lane_h);

    text_checks.push(TextBoxCheck {
      target_id: dl.layer.id.clone(),
      role: "layer sidebar",
      measured_w: dl.sidebar_text.max_line_width,
      measured_h: dl.sidebar_text.total_height,
      avail_w: (SIDEBAR_W - 18.0) as f32,
      avail_h: (lane_h - 16.0) as f32,
    });

    let row_count = dl.rows.len().max(1);
    let row_heights: Vec<f64> = dl
      .rows
      .values()
      .map(|nodes| {
        nodes
          .iter()
          .filter(|n| !n.is_container)
          .map(|n| n.min_h)
          .fold(MIN_NODE_H, f64::max)
      })
      .collect();
    let total_rows_h: f64 =
      row_heights.iter().sum::<f64>() + ROW_GAP * (row_count.saturating_sub(1) as f64);
    let mut row_y = cur_y + ((lane_h - total_rows_h) * 0.5).max(LANE_INNER_PAD_Y);

    for ((_, row_nodes), row_h) in dl.rows.into_iter().zip(row_heights) {
      for dn in row_nodes {
        let ov = overrides.nodes.get(&dn.node.id);
        let h = if dn.is_container {
          dn.min_h
        } else {
          // Slightly cap single-row card height so lanes stay airy with crisp routing channels.
          row_h.min(92.0).max(dn.min_h)
        };
        let base_x = snap_to_grid(dn.x);
        let base_y = snap_to_grid(row_y + (row_h - h) * 0.5);
        let node_w = snap_to_grid(dn.w);
        let node_h = snap_to_grid(h);
        // Apply per-node absolute `(x, y)` pins and drag overrides cleanly without re-quantizing.
        let (final_x, final_y) = if let Some(o) = ov {
          (
            o.x.map_or(base_x + o.dx, |px| px + o.dx),
            o.y.map_or(base_y + o.dy, |py| py + o.dy),
          )
        } else {
          (base_x, base_y)
        };
        let rect = Rect::new(final_x, final_y, node_w, node_h);

        let resolved_shape = match dn.node.shape {
          ArchShape::Auto => {
            if dn.is_container {
              ArchShape::Container
            } else {
              ArchShape::Card
            }
          }
          other => other,
        };

        let has_icon = dn
          .node
          .icon
          .as_deref()
          .and_then(|id| icons::resolve_icon(id, custom_icons))
          .is_some();
        let (extra_left, extra_right) =
          arch_node_text_insets(resolved_shape, has_icon, dn.is_container);
        let avail_w = (rect.w - NODE_PAD_X * 2.0 - extra_left - extra_right + 4.0) as f32;
        let title_h = dn.title_shaped.total_height;
        let sub_h = dn
          .subtitle_shaped
          .as_ref()
          .map_or(0.0, |s| 4.0 + s.total_height);
        text_checks.push(TextBoxCheck {
          target_id: dn.node.id.clone(),
          role: "node title",
          measured_w: dn.title_shaped.max_line_width,
          measured_h: title_h + sub_h,
          avail_w,
          avail_h: (rect.h - 12.0) as f32,
        });
        if let Some(sub) = &dn.subtitle_shaped {
          text_checks.push(TextBoxCheck {
            target_id: dn.node.id.clone(),
            role: "node subtitle",
            measured_w: sub.max_line_width,
            measured_h: title_h + sub_h,
            avail_w,
            avail_h: (rect.h - 12.0) as f32,
          });
        }

        // Suppress unused warnings on col/span (kept for debuggability).
        let _ = (dn.col, dn.span, enclosed_set.contains(dn.node.id.as_str()));

        let node_tone = ov.and_then(|o| o.tone).unwrap_or(dl.layer.tone);

        placed_nodes.push(PlacedNode {
          node: dn.node,
          tone: node_tone,
          shape: resolved_shape,
          rect,
          is_container: dn.is_container,
          title_shaped: dn.title_shaped,
          subtitle_shaped: dn.subtitle_shaped,
        });
      }
      row_y += row_h + ROW_GAP;
    }

    placed_layers.push(PlacedLayer {
      layer: dl.layer,
      rect: lane_rect,
      sidebar_rect,
      content_rect,
      sidebar_text: dl.sidebar_text,
    });

    cur_y = snap_to_grid(cur_y + lane_h + LANE_GAP);
  }

  // Pass 4: Refit any `enclose` container nodes tightly around their enclosed children.
  let child_rects: HashMap<String, Rect> = placed_nodes
    .iter()
    .map(|n| (n.node.id.clone(), n.rect))
    .collect();
  for pn in &mut placed_nodes {
    if !pn.node.enclose.is_empty() {
      let rects: Vec<Rect> = pn
        .node
        .enclose
        .iter()
        .filter_map(|cid| child_rects.get(cid).copied())
        .collect();
      if let Some(union) = Rect::union_all(&rects) {
        pn.rect = Rect::new(
          union.x - 14.0,
          union.y - 30.0,
          union.w + 28.0,
          union.h + 44.0,
        );
      }
    }
  }

  // Pass 4b: Expand canvas uniformly in all 4 directions whenever dragged nodes
  // extend beyond the initial semantic canvas bounds (zero clipping, stable origin).
  let mut min_x = f64::INFINITY;
  let mut min_y = f64::INFINITY;
  let mut max_x = f64::NEG_INFINITY;
  let mut max_y = f64::NEG_INFINITY;
  for pl in &placed_layers {
    min_x = min_x.min(pl.rect.x);
    min_y = min_y.min(pl.rect.y);
    max_x = max_x.max(pl.rect.right());
    max_y = max_y.max(pl.rect.bottom());
  }
  for pn in &placed_nodes {
    min_x = min_x.min(pn.rect.x);
    min_y = min_y.min(pn.rect.y);
    max_x = max_x.max(pn.rect.right());
    max_y = max_y.max(pn.rect.bottom());
  }
  for ov in overrides.edges.values() {
    for wp in &ov.waypoints {
      if wp.x.is_finite() && wp.y.is_finite() {
        min_x = min_x.min(wp.x - 12.0);
        min_y = min_y.min(wp.y - 12.0);
        max_x = max_x.max(wp.x + 12.0);
        max_y = max_y.max(wp.y + 12.0);
      }
    }
  }

  let safe_left = padding;
  let safe_top = snap_to_grid(header_bottom);
  let expand_left = if min_x.is_finite() && min_x < safe_left {
    snap_to_grid((safe_left - min_x).ceil())
  } else {
    0.0
  };
  let expand_top = if min_y.is_finite() && min_y < safe_top {
    snap_to_grid((safe_top - min_y).ceil())
  } else {
    0.0
  };

  if expand_left > 0.0 || expand_top > 0.0 {
    for pl in &mut placed_layers {
      pl.rect.x += expand_left;
      pl.rect.y += expand_top;
      pl.sidebar_rect.x += expand_left;
      pl.sidebar_rect.y += expand_top;
      pl.content_rect.x += expand_left;
      pl.content_rect.y += expand_top;
    }
    for pn in &mut placed_nodes {
      pn.rect.x += expand_left;
      pn.rect.y += expand_top;
    }
  }

  let needed_w = if max_x.is_finite() {
    (max_x + expand_left + padding).max(canvas_w + expand_left)
  } else {
    canvas_w + expand_left
  };
  let needed_h = if max_y.is_finite() {
    (max_y + expand_top + legend_reserve + padding).max(canvas_h + expand_top)
  } else {
    canvas_h + expand_top
  };
  let mut canvas_w_u32 = canvas_w_u32.max(needed_w.ceil() as u32);
  let mut canvas_h_u32 = canvas_h_u32.max(needed_h.ceil() as u32);
  let mut canvas_w = f64::from(canvas_w_u32);
  let mut canvas_h = f64::from(canvas_h_u32);

  // Build endpoint lookup (`node_id` and `"layer:<layer_id>"`).
  let mut endpoint_rects: HashMap<String, Rect> = HashMap::new();
  for pn in &placed_nodes {
    endpoint_rects.insert(pn.node.id.clone(), pn.rect);
  }
  for pl in &placed_layers {
    endpoint_rects.insert(format!("layer:{}", pl.layer.id), pl.content_rect);
  }

  // Pass 5: Build obstacles and route all edges with 8px A* orthogonal router.
  let mut obstacles: Vec<Obstacle> = Vec::with_capacity(placed_nodes.len() + placed_layers.len());
  for pn in &placed_nodes {
    obstacles.push(Obstacle {
      id: pn.node.id.clone(),
      rect: pn.rect,
      is_container: pn.is_container,
    });
  }
  // Treat lane sidebars as solid obstacles so edges never slice across layer names.
  for pl in &placed_layers {
    obstacles.push(Obstacle {
      id: format!("__sidebar:{}", pl.layer.id),
      rect: pl.sidebar_rect,
      is_container: false,
    });
  }

  let label_style = TextStyle::sans(
    theme.typography.edge_label_size,
    theme.typography.edge_label_line_height,
    FontWeight::Regular,
  );
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  let mut route_requests: Vec<RouteRequest> = Vec::with_capacity(arch.edges.len());
  let mut edge_visuals: Vec<EdgeVisual<'_>> = Vec::with_capacity(arch.edges.len());

  for edge in &arch.edges {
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

    let Some(&from_rect) = endpoint_rects.get(&edge.from) else {
      continue;
    };
    let Some(&to_rect) = endpoint_rects.get(&edge.to) else {
      continue;
    };
    let via_rect = edge
      .via
      .as_deref()
      .and_then(|v| endpoint_rects.get(v).copied());

    let edge_ov = overrides.edges.get(&key);
    let label_size = edge
      .label
      .as_deref()
      .filter(|s| !s.trim().is_empty())
      .map(|lbl| {
        let (tw, th) = text_engine.measure_natural(lbl, label_style);
        let badge_extra = if edge.step.is_some() { 22.0 } else { 0.0 };
        let pw = (f64::from(tw) + 16.0 + badge_extra).max(36.0);
        let ph = (f64::from(th) + 7.0).max(20.0);
        (pw, ph)
      });

    route_requests.push(RouteRequest {
      key,
      from_id: edge.from.clone(),
      to_id: edge.to.clone(),
      from_rect,
      to_rect,
      kind: edge.kind,
      from_side: edge_ov.and_then(|o| o.from_side).or(edge.from_side),
      to_side: edge_ov.and_then(|o| o.to_side).or(edge.to_side),
      corridor: edge_ov.and_then(|o| o.corridor).or(edge.corridor),
      via_rect,
      waypoints: edge_ov
        .map(|o| {
          o.waypoints
            .iter()
            .filter(|wp| wp.x.is_finite() && wp.y.is_finite())
            .map(|wp| crate::geometry::Point::new(wp.x + expand_left, wp.y + expand_top))
            .collect()
        })
        .unwrap_or_default(),
      label_size,
      label_dx: edge_ov.map_or(0.0, |o| o.label_dx),
      label_dy: edge_ov.map_or(0.0, |o| o.label_dy),
      step: edge.step,
    });
    let tone = edge_ov.and_then(|o| o.tone).or(edge.tone);
    let color = edge_ov
      .and_then(|o| o.color.as_deref())
      .or(edge.color.as_deref());
    let flow = EdgeFlowState::resolve(
      edge_ov.and_then(|o| o.animated),
      edge.animated,
      DiagramKind::Arch.default_flow_animated(),
    );
    edge_visuals.push(EdgeVisual {
      kind: edge.kind,
      label: edge.label.as_deref().filter(|s| !s.trim().is_empty()),
      step: edge.step,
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
    label_avoid_rects: Vec::new(),
    edges: route_requests,
  });

  // Expand right/bottom if any routed edge corridor or pill label reaches past the edge.
  let mut routed_max_x = canvas_w - padding;
  let mut routed_max_y = canvas_h - padding - legend_reserve;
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
  canvas_w = f64::from(canvas_w_u32);
  canvas_h = f64::from(canvas_h_u32);
  let _ = canvas_w;

  // Pass 6: Build LintScene for deterministic 8-gate geometric verification.
  let lint_scene = build_lint_scene(
    canvas_w_u32,
    canvas_h_u32,
    expand_left,
    expand_top,
    text_checks,
    &placed_layers,
    &placed_nodes,
    &arch.edges,
    &routing.edges,
  );

  // Pass 7: Emit both `BrowserClean` and `UsvgExact` pure-SVG strings.
  let legend_y = canvas_h - padding - 28.0;
  let svg_browser = if target.wants_browser() {
    emit_arch_svg(
      doc,
      arch,
      canvas_w_u32,
      canvas_h_u32,
      padding,
      legend_y,
      &placed_layers,
      &placed_nodes,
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
    emit_arch_svg(
      doc,
      arch,
      canvas_w_u32,
      canvas_h_u32,
      padding,
      legend_y,
      &placed_layers,
      &placed_nodes,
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

fn resolve_col_span(node: &ArchNode, auto_idx: usize, row_count: usize) -> (f64, f64) {
  if let (Some(col), Some(span)) = (node.col, node.span) {
    return (f64::from(col), f64::from(span));
  }
  let count = row_count.max(1) as f64;
  let gap = 0.35_f64;
  let total_avail = 11.6_f64;
  let default_span = ((total_avail - gap * (count - 1.0)) / count).clamp(1.6, 11.6);
  let span = node.span.map_or(default_span, f64::from);
  let col = node
    .col
    .map_or(0.2 + (auto_idx as f64) * (default_span + gap), f64::from);
  (col, span)
}

#[allow(clippy::too_many_arguments)]
fn build_lint_scene(
  canvas_width: u32,
  canvas_height: u32,
  origin_shift_x: f64,
  origin_shift_y: f64,
  text_checks: Vec<TextBoxCheck>,
  layers: &[PlacedLayer<'_>],
  nodes: &[PlacedNode<'_>],
  ir_edges: &[ArchEdge],
  routed_edges: &[RoutedEdge],
) -> LintScene {
  let mut lint_nodes: Vec<LintNode> = Vec::with_capacity(nodes.len() + layers.len());
  for pn in nodes {
    lint_nodes.push(LintNode {
      id: pn.node.id.clone(),
      rect: pn.rect,
      is_container: pn.is_container,
      encloses: pn.node.enclose.clone(),
    });
  }
  for pl in layers {
    lint_nodes.push(LintNode {
      id: format!("__sidebar:{}", pl.layer.id),
      rect: pl.sidebar_rect,
      is_container: false,
      encloses: vec![],
    });
  }

  let mut lint_edges = Vec::with_capacity(routed_edges.len());
  let mut lint_labels = Vec::new();
  for (idx, re) in routed_edges.iter().enumerate() {
    let mut allow = Vec::new();
    if let Some(via) = ir_edges.get(idx).and_then(|e| e.via.as_ref()) {
      allow.push(via.clone());
    }
    lint_edges.push(LintEdge {
      key: re.key.clone(),
      from_id: re.from_id.clone(),
      to_id: re.to_id.clone(),
      points: re.points.clone(),
      used_fallback: re.used_fallback,
      allow_pass_through: allow,
    });
    if let Some(label_rect) = re.label_rect {
      lint_labels.push(LintLabel {
        target_id: re.key.clone(),
        rect: label_rect,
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
    groups: vec![],
  }
}

#[allow(clippy::too_many_arguments)]
fn emit_arch_svg(
  doc: &Document,
  arch: &ArchDiagram,
  width: u32,
  height: u32,
  padding: f64,
  legend_y: f64,
  layers: &[PlacedLayer<'_>],
  nodes: &[PlacedNode<'_>],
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
    DiagramKind::Arch,
    theme,
    mode,
  );
  let _ = canvas.render_header(&doc.meta, padding, theme, text_engine, mode);

  // 1. Horizontal swimlanes + left semantic sidebars.
  canvas.push_raw("  <g class=\"arch-layers\">\n");
  for pl in layers {
    let palette = theme.tone(pl.layer.tone);
    let r = pl.rect;
    let sb = pl.sidebar_rect;
    let layer_id_esc = xml_escape(&pl.layer.id);
    canvas.push_raw(&format!(
      r#"    <g data-group="{id}">
      <rect data-layer="{id}" x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="12" fill="{lane_bg}" stroke="{border}" stroke-width="1"/>
      <path d="M {sx:.1} {sy:.1} h {sb_w:.1} v {sh:.1} h -{sb_w:.1} a 12 12 0 0 1 -12 -12 v -{inner_h:.1} a 12 12 0 0 1 12 -12 z" fill="{hdr_bg}"/>
      <rect x="{bar_x:.1}" y="{bar_y:.1}" width="4" height="{bar_h:.1}" rx="2" fill="{accent}"/>
      <line x1="{div_x:.1}" y1="{y:.1}" x2="{div_x:.1}" y2="{bot:.1}" stroke="{border}" stroke-width="1" opacity="0.65"/>
"#,
      id = layer_id_esc,
      x = r.x,
      y = r.y,
      w = r.w,
      h = r.h,
      lane_bg = palette.lane_bg,
      border = palette.border,
      sx = sb.x + 12.0,
      sy = sb.y,
      sb_w = sb.w - 12.0,
      sh = sb.h,
      inner_h = (sb.h - 24.0).max(0.0),
      hdr_bg = palette.header_bg,
      bar_x = r.x + 2.0,
      bar_y = r.y + 12.0,
      bar_h = (r.h - 24.0).max(12.0),
      accent = palette.accent,
      div_x = sb.right(),
      bot = r.bottom(),
    ));

    let text_top = sb.y + (sb.h - f64::from(pl.sidebar_text.total_height)) * 0.5;
    canvas.push_raw(&pl.sidebar_text.render_svg_text(
      (sb.x + 10.0) as f32,
      text_top as f32,
      (sb.w - 16.0) as f32,
      TextAlign::Center,
      &palette.ink,
      mode,
    ));
    canvas.push_raw("    </g>\n");
  }
  canvas.push_raw("  </g>\n");

  // 2. Container enclosures behind regular nodes.
  canvas.push_raw("  <g class=\"arch-containers\">\n");
  for pn in nodes.iter().filter(|n| n.is_container) {
    render_arch_node(&mut canvas, pn, theme, custom_icons, mode);
  }
  canvas.push_raw("  </g>\n");

  // 3. Regular semantic nodes.
  canvas.push_raw("  <g class=\"arch-nodes\">\n");
  for pn in nodes.iter().filter(|n| !n.is_container) {
    render_arch_node(&mut canvas, pn, theme, custom_icons, mode);
  }
  canvas.push_raw("  </g>\n");

  // 4. Routed A* orthogonal edges, jump bridges, pill labels, and step badges.
  canvas.render_routed_edges(routed_edges, edge_visuals, theme, text_engine, mode);

  // 5. Optional bottom-right legend bar.
  canvas.render_legend(&arch.legend, padding, legend_y, theme, text_engine, mode);

  canvas.finish()
}

fn render_arch_node(
  canvas: &mut SvgCanvas,
  pn: &PlacedNode<'_>,
  theme: &ResolvedTheme,
  custom_icons: &icons::CustomIconRegistry,
  mode: TextRenderMode,
) {
  let palette = theme.tone(pn.tone);
  let r = pn.rect;
  let id_attr = xml_escape(&pn.node.id);
  let stroke_w = if pn.node.featured { 1.8 } else { 1.2 };
  let stroke_color = if pn.node.featured {
    &palette.accent
  } else {
    &palette.border
  };
  let fill_color = if pn.is_container {
    &palette.lane_bg
  } else if pn.node.featured {
    &theme.surface_elevated
  } else {
    &theme.surface
  };
  let dash_attr = if pn.node.dashed || pn.is_container {
    r#" stroke-dasharray="6 4""#
  } else {
    ""
  };
  let shadow_attr = if pn.node.featured && !pn.is_container {
    theme.card_shadow_attr()
  } else {
    ""
  };

  let tech_icon = pn
    .node
    .icon
    .as_deref()
    .and_then(|id| icons::resolve_icon(id, custom_icons));
  let has_icon = tech_icon.is_some();

  canvas.push_raw(&format!(r#"    <g data-node="{id_attr}">"#));
  canvas.push_raw("\n");

  match pn.shape {
    ArchShape::Container => {
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="10" fill="{fill_color}" stroke="{stroke_color}" stroke-width="1.3" stroke-dasharray="6 4" opacity="0.85"/>"#,
        r.x, r.y, r.w, r.h
      ));
      canvas.push_raw("\n");
    }
    ArchShape::Database => {
      let ry = 8.0_f64;
      let rx = r.w * 0.5;
      let cx = r.center_x();
      let top_y = r.y + ry;
      let bot_y = r.bottom() - ry;
      canvas.push_raw(&format!(
        r#"      <path d="M {x:.1} {top_y:.1} A {rx:.1} {ry:.1} 0 0 1 {rgt:.1} {top_y:.1} L {rgt:.1} {bot_y:.1} A {rx:.1} {ry:.1} 0 0 1 {x:.1} {bot_y:.1} Z" fill="{fill_color}" stroke="{stroke_color}" stroke-width="{stroke_w:.1}"{shadow_attr}/>
      <ellipse cx="{cx:.1}" cy="{top_y:.1}" rx="{rx:.1}" ry="{ry:.1}" fill="{hdr}" stroke="{stroke_color}" stroke-width="{stroke_w:.1}"/>
"#,
        x = r.x,
        rgt = r.right(),
        hdr = palette.header_bg
      ));
    }
    ArchShape::Queue => {
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="10" fill="{fill_color}" stroke="{stroke_color}" stroke-width="{stroke_w:.1}"{dash_attr}{shadow_attr}/>"#,
        r.x, r.y, r.w, r.h
      ));
      canvas.push_raw("\n");
      // Slotted buffer lines on the right side suggesting a queue/channel.
      for i in 1..=3 {
        let sx = r.right() - (i as f64) * 6.5;
        canvas.push_raw(&format!(
          r#"      <line x1="{sx:.1}" y1="{:.1}" x2="{sx:.1}" y2="{:.1}" stroke="{}" stroke-width="1.2" opacity="0.55"/>"#,
          r.y + 8.0,
          r.bottom() - 8.0,
          palette.accent
        ));
        canvas.push_raw("\n");
      }
      if pn.node.featured {
        render_featured_top_bar(canvas, r, &palette.accent);
      }
    }
    ArchShape::Kernel => {
      // Chamfered top-right technical kernel block with bottom hardware stripe.
      let cut = 12.0;
      canvas.push_raw(&format!(
        r#"      <polygon points="{x:.1},{y:.1} {x_cut:.1},{y:.1} {rgt:.1},{y_cut:.1} {rgt:.1},{bot:.1} {x:.1},{bot:.1}" fill="{hdr}" stroke="{stroke_color}" stroke-width="{stroke_w:.1}"{shadow_attr}/>
      <rect x="{x:.1}" y="{stripe_y:.1}" width="{w:.1}" height="4" fill="{accent}"/>
"#,
        x = r.x,
        y = r.y,
        x_cut = r.right() - cut,
        rgt = r.right(),
        y_cut = r.y + cut,
        bot = r.bottom(),
        w = r.w,
        hdr = palette.fill,
        stripe_y = r.bottom() - 4.0,
        accent = palette.accent,
      ));
    }
    ArchShape::Macro => {
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="8" fill="{}" stroke="{stroke_color}" stroke-width="{stroke_w:.1}" stroke-dasharray="5 3"{shadow_attr}/>"#,
        r.x, r.y, r.w, r.h, palette.fill
      ));
      canvas.push_raw("\n");
      // Corner bracket accents.
      let b = 8.0;
      canvas.push_raw(&format!(
        r#"      <path d="M {x1:.1} {y1:.1} h -{b:.1} v {b:.1} M {x2:.1} {y2:.1} h {b:.1} v -{b:.1}" fill="none" stroke="{accent}" stroke-width="2" stroke-linecap="round"/>"#,
        x1 = r.x + b + 4.0,
        y1 = r.y + 4.0,
        x2 = r.right() - b - 4.0,
        y2 = r.bottom() - 4.0,
        accent = palette.accent,
      ));
      canvas.push_raw("\n");
    }
    ArchShape::Cloud => {
      render_cloud_node_shape(
        canvas,
        r,
        &palette.fill,
        stroke_color,
        stroke_w,
        palette,
        dash_attr,
        shadow_attr,
        !has_icon,
      );
      if pn.node.featured {
        render_featured_top_bar_inset(canvas, r, &palette.accent, 16.0);
      }
    }
    ArchShape::Gateway => {
      render_gateway_node_shape(
        canvas,
        r,
        &palette.fill,
        stroke_color,
        stroke_w.max(1.5),
        palette,
        dash_attr,
        shadow_attr,
        !has_icon,
      );
    }
    ArchShape::Cache => {
      render_cache_node_shape(
        canvas,
        r,
        fill_color,
        stroke_color,
        stroke_w,
        palette,
        dash_attr,
        shadow_attr,
        !has_icon,
      );
      if pn.node.featured {
        render_featured_top_bar(canvas, r, &palette.accent);
      }
    }
    ArchShape::User => {
      render_user_node_shape(
        canvas,
        r,
        &palette.fill,
        stroke_color,
        stroke_w,
        palette,
        dash_attr,
        shadow_attr,
        !has_icon,
      );
      if pn.node.featured {
        render_featured_top_bar_inset(canvas, r, &palette.accent, 14.0);
      }
    }
    ArchShape::Auto | ArchShape::Card => {
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="10" fill="{fill_color}" stroke="{stroke_color}" stroke-width="{stroke_w:.1}"{dash_attr}{shadow_attr}/>"#,
        r.x, r.y, r.w, r.h
      ));
      canvas.push_raw("\n");
      if pn.node.featured {
        render_featured_top_bar(canvas, r, &palette.accent);
      }
    }
  }

  if let Some(icon) = tech_icon {
    if pn.is_container {
      icons::render_icon_ref_inline(
        canvas,
        icon,
        r.x + NODE_PAD_X + 8.0,
        r.y + 15.0,
        15.0,
        palette,
      );
    } else {
      let cx = r.x + 24.0;
      let cy = match pn.shape {
        ArchShape::Database => r.center_y() + 4.0,
        ArchShape::Cache => r.center_y() - 2.0,
        ArchShape::Gateway => r.center_y() + 1.0,
        _ => r.center_y(),
      };
      icons::render_icon_ref_medallion(canvas, icon, cx, cy, 26.0, 16.0, palette);
    }
  }

  // Render node title + optional subtitle vertically centered inside the card.
  let (extra_left, extra_right) = arch_node_text_insets(pn.shape, has_icon, pn.is_container);
  let left_inset = NODE_PAD_X + extra_left;
  let right_inset = NODE_PAD_X + extra_right;
  let text_x = r.x + left_inset;
  let text_w = (r.w - left_inset - right_inset).max(40.0);

  if pn.is_container {
    canvas.push_raw(&pn.title_shaped.render_svg_text(
      text_x as f32,
      (r.y + 7.0) as f32,
      text_w as f32,
      TextAlign::Left,
      &palette.ink,
      mode,
    ));
  } else {
    let title_h = f64::from(pn.title_shaped.total_height);
    let sub_h = pn
      .subtitle_shaped
      .as_ref()
      .map_or(0.0, |s| 4.0 + f64::from(s.total_height));
    let total_text_h = title_h + sub_h;
    let extra_top = match pn.shape {
      ArchShape::Database => 6.0,
      ArchShape::Cache => -2.0,
      ArchShape::Gateway => 1.5,
      _ if pn.node.featured => 2.0,
      _ => 0.0,
    };
    let start_y = r.y + (r.h - total_text_h) * 0.5 + extra_top;
    let title_ink = if pn.node.featured
      || matches!(
        pn.shape,
        ArchShape::Kernel | ArchShape::Cloud | ArchShape::Gateway | ArchShape::User
      ) {
      &palette.ink
    } else {
      &theme.ink
    };

    canvas.push_raw(&pn.title_shaped.render_svg_text(
      text_x as f32,
      start_y as f32,
      text_w as f32,
      TextAlign::Center,
      title_ink,
      mode,
    ));

    if let Some(sub) = &pn.subtitle_shaped {
      canvas.push_raw(&sub.render_svg_text(
        text_x as f32,
        (start_y + title_h + 4.0) as f32,
        text_w as f32,
        TextAlign::Center,
        &theme.ink_secondary,
        mode,
      ));
    }
  }

  canvas.push_raw("    </g>\n");
}

fn arch_shape_text_insets(shape: ArchShape) -> (f64, f64) {
  match shape {
    ArchShape::Queue => (0.0, 18.0),
    ArchShape::Cloud => (26.0, 2.0),
    ArchShape::Gateway => (26.0, 6.0),
    ArchShape::Cache => (26.0, 2.0),
    ArchShape::User => (28.0, 2.0),
    _ => (0.0, 0.0),
  }
}

fn arch_node_text_insets(shape: ArchShape, has_icon: bool, is_container: bool) -> (f64, f64) {
  if is_container {
    return if has_icon { (22.0, 0.0) } else { (0.0, 0.0) };
  }
  let (left, right) = arch_shape_text_insets(shape);
  if has_icon {
    (left.max(32.0), right)
  } else {
    (left, right)
  }
}

fn render_featured_top_bar(canvas: &mut SvgCanvas, r: Rect, accent: &str) {
  render_featured_top_bar_inset(canvas, r, accent, 12.0);
}

fn render_featured_top_bar_inset(canvas: &mut SvgCanvas, r: Rect, accent: &str, inset: f64) {
  canvas.push_raw(&format!(
    r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="3.5" rx="1.75" fill="{accent}"/>"#,
    r.x + inset,
    r.y + 0.8,
    (r.w - inset * 2.0).max(16.0)
  ));
  canvas.push_raw("\n");
}

#[cfg(all(test, feature = "bundled-fonts"))]
mod tests {
  use crate::ir::{Document, ThemePreset};
  use crate::render::Engine;

  const FIXTURE_ARCH: &str = include_str!("../../../../fixtures/arch-engine.specdraw.yaml");

  #[test]
  fn arch_golden_fixture_renders_zero_lint_errors_and_exports_svg_png_pdf() {
    let mut engine = Engine::bundled();
    let doc = Document::from_yaml(FIXTURE_ARCH).expect("parse arch golden fixture");

    let rendered = engine.render(&doc).expect("render arch light");
    assert!(
      rendered.report.ok,
      "arch golden fixture must have 0 lint errors, got: {:?}",
      rendered.report.diagnostics
    );
    assert_eq!(rendered.report.error_count, 0);
    assert!(!rendered.svg.contains("<foreignObject"));
    assert!(rendered.svg.contains("<title>"));
    assert!(rendered.svg.contains("<desc>"));
    assert!(rendered.svg.contains("JetBrains Mono"));

    // Verify Dark theme also renders cleanly.
    let mut dark_doc = doc.clone();
    dark_doc.theme.preset = ThemePreset::EditorialDark;
    let dark_rendered = engine.render(&dark_doc).expect("render arch dark");
    assert!(dark_rendered.report.ok);
    assert!(dark_rendered.svg.contains("#0B1120"));

    // Verify PNG + PDF dual export via shared usvg::Tree.
    #[cfg(all(feature = "export-raster", feature = "export-pdf"))]
    {
      let (png, pdf) = engine
        .export_png_and_pdf(&rendered, 2.0)
        .expect("export PNG and PDF");
      assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "valid PNG signature");
      assert!(png.len() > 20_000, "non-trivial PNG payload");
      assert!(pdf.starts_with(b"%PDF-"), "valid PDF signature");
      assert!(pdf.len() > 10_000, "non-trivial PDF payload");
    }
  }

  #[test]
  fn arch_cloud_native_shapes_render_zero_lint_across_all_five_themes() {
    let yaml = r#"version: "0.1"
meta:
  slug: "arch-cloud-shapes"
  title: "Cloud-Native Edge & Core Architecture"
  subtitle: "User, Gateway, Cache, Cloud, Queue & Database semantic shapes"
canvas:
  width: 1020
diagram:
  kind: "arch"
  layers:
    - id: "edge"
      name: "Edge & Access"
      tone: "blue"
      nodes:
        - id: "usr"
          title: "Web & Mobile Users"
          subtitle: "HTTPS / HTTP3"
          shape: "user"
          col: 0.4
          span: 3.4
        - id: "gw"
          title: "API Gateway"
          subtitle: "Envoy · Rate Limit & Auth"
          shape: "gateway"
          col: 4.3
          span: 3.4
          featured: true
        - id: "cdn"
          title: "Global Cloud CDN"
          subtitle: "Edge PoPs & WAF"
          shape: "cloud"
          col: 8.2
          span: 3.4
    - id: "data"
      name: "Compute & Data"
      tone: "amber"
      nodes:
        - id: "cache"
          title: "Redis Cluster"
          subtitle: "Sub-ms Hot KV Cache"
          shape: "cache"
          col: 0.4
          span: 3.4
        - id: "mq"
          title: "Event Stream"
          subtitle: "Kafka Partitioned Bus"
          shape: "queue"
          col: 4.3
          span: 3.4
        - id: "db"
          title: "Primary Store"
          subtitle: "PostgreSQL HA"
          shape: "database"
          col: 8.2
          span: 3.4
  edges:
    - from: "usr"
      to: "gw"
      kind: "main"
      label: "TLS 1.3"
    - from: "gw"
      to: "cdn"
      label: "Static Assets"
    - from: "gw"
      to: "cache"
      kind: "main"
      label: "Hot Read"
    - from: "gw"
      to: "mq"
      label: "Async Events"
    - from: "cache"
      to: "db"
      kind: "dashed"
      label: "Cache Miss"
"#;
    let mut doc = Document::from_yaml(yaml).expect("parse cloud arch");
    let mut engine = Engine::bundled();
    for preset in ThemePreset::ALL {
      doc.theme.preset = preset;
      let rendered = engine.render(&doc).expect("render cloud arch");
      assert!(
        rendered.report.ok,
        "cloud arch failed lint under {:?}: {:?}",
        preset, rendered.report.diagnostics
      );
      assert_eq!(
        rendered.report.warning_count, 0,
        "cloud arch warnings under {:?}: {:?}",
        preset, rendered.report.diagnostics
      );
      assert!(!rendered.svg.contains("<foreignObject"));
      for id in ["usr", "gw", "cdn", "cache", "mq", "db"] {
        assert!(rendered.svg.contains(&format!(r#"data-node="{id}""#)));
      }
    }
  }
}
