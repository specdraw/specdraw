//! Diagram 2: Editorial Mindmap (`kind: "mindmap"`).
//!
//! Implements a balanced bi-directional Tidy Tree with depth-scaled typography,
//! automatic branch tone inheritance, tapered organic cubic Bezier branches,
//! micro-badges, collapsed `+N` descendant badges, and collision-free cross-branch
//! association arcs.

use std::collections::HashMap;

use crate::geometry::{Point, Rect, snap_to_grid};
use crate::ir::{
  Corridor, DiagramKind, Document, MindmapDiagram, MindmapLayout, MindmapNode, MindmapSide,
  ResolvedOverrides, Side, Tone, deterministic_edge_key,
};
use crate::lint::{LintEdge, LintLabel, LintNode, LintScene, TextBoxCheck};
use crate::render::RenderTarget;
use crate::render::svg::{EdgeFlowState, EdgeVisual, SvgCanvas, measure_header_height};
use crate::routing::{Obstacle, RouteInput, RouteRequest, RoutedEdge, route_edges};
use crate::text::{
  FontWeight, ShapedText, TextAlign, TextEngine, TextRenderMode, TextStyle, xml_escape,
};
use crate::theme::ResolvedTheme;

const ROOT_PAD_X: f64 = 24.0;
const ROOT_PAD_Y: f64 = 14.0;
const BRANCH_PAD_X: f64 = 16.0;
const BRANCH_PAD_Y: f64 = 10.0;
const LEAF_PAD_X: f64 = 13.0;
const LEAF_PAD_Y: f64 = 8.0;

const H_GAP_L1: f64 = 64.0;
const H_GAP_L2: f64 = 44.0;
const H_GAP_DEEP: f64 = 36.0;

const V_GAP_L1: f64 = 28.0;
const V_GAP_L2: f64 = 12.0;
const V_GAP_DEEP: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BranchDir {
  Center,
  Left,
  Right,
}

struct MeasuredTree<'a> {
  node: &'a MindmapNode,
  depth: usize,
  dir: BranchDir,
  tone: Tone,
  width: f64,
  height: f64,
  subtree_height: f64,
  hidden_descendants: usize,
  title_shaped: ShapedText,
  note_shaped: Option<ShapedText>,
  badge_shaped: Option<ShapedText>,
  badge_w: f64,
  children: Vec<MeasuredTree<'a>>,
}

struct PlacedMindNode<'a> {
  node: &'a MindmapNode,
  depth: usize,
  dir: BranchDir,
  tone: Tone,
  rect: Rect,
  hidden_descendants: usize,
  title_shaped: ShapedText,
  note_shaped: Option<ShapedText>,
  badge_shaped: Option<ShapedText>,
  badge_w: f64,
  parent_idx: Option<usize>,
}

/// Layouts and renders a `mindmap` diagram in both `BrowserClean` and `UsvgExact`
/// SVG modes, returning `(svg_browser, svg_usvg, lint_scene)`.
pub fn render_mindmap(
  doc: &Document,
  mindmap: &MindmapDiagram,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
  target: RenderTarget,
) -> (String, String, LintScene) {
  let padding = f64::from(doc.canvas.padding);

  // 1. Assign tones & left/right branch sides for root's immediate children.
  let root_tone = overrides
    .nodes
    .get(&mindmap.root.id)
    .and_then(|o| o.tone)
    .or(mindmap.root.tone)
    .unwrap_or(Tone::Slate);
  let root_collapsed = is_node_collapsed(&mindmap.root, overrides);

  let mut left_children = Vec::new();
  let mut right_children = Vec::new();

  if !root_collapsed {
    // First pass: measure each top-level branch so balanced side assignment uses real heights.
    let mut top_branches: Vec<(Option<MindmapSide>, MeasuredTree<'_>)> =
      Vec::with_capacity(mindmap.root.children.len());

    for (idx, child) in mindmap.root.children.iter().enumerate() {
      let branch_tone = overrides
        .nodes
        .get(&child.id)
        .and_then(|o| o.tone)
        .or(child.tone)
        .unwrap_or_else(|| ResolvedTheme::auto_mindmap_tone(idx));
      let provisional_dir = match mindmap.layout {
        MindmapLayout::Left => BranchDir::Left,
        MindmapLayout::Right => BranchDir::Right,
        MindmapLayout::Balanced => match child.side {
          Some(MindmapSide::Left) => BranchDir::Left,
          _ => BranchDir::Right,
        },
      };
      let measured = measure_tree(
        child,
        1,
        provisional_dir,
        branch_tone,
        theme,
        overrides,
        text_engine,
      );
      top_branches.push((child.side, measured));
    }

    match mindmap.layout {
      MindmapLayout::Right => {
        for (_, mut b) in top_branches {
          set_tree_dir(&mut b, BranchDir::Right);
          right_children.push(b);
        }
      }
      MindmapLayout::Left => {
        for (_, mut b) in top_branches {
          set_tree_dir(&mut b, BranchDir::Left);
          left_children.push(b);
        }
      }
      MindmapLayout::Balanced => {
        let mut left_h = 0.0_f64;
        let mut right_h = 0.0_f64;
        let mut unassigned = Vec::new();

        for (explicit_side, mut branch) in top_branches {
          match explicit_side {
            Some(MindmapSide::Left) => {
              set_tree_dir(&mut branch, BranchDir::Left);
              left_h += branch.subtree_height + V_GAP_L1;
              left_children.push(branch);
            }
            Some(MindmapSide::Right) => {
              set_tree_dir(&mut branch, BranchDir::Right);
              right_h += branch.subtree_height + V_GAP_L1;
              right_children.push(branch);
            }
            None => unassigned.push(branch),
          }
        }

        for mut branch in unassigned {
          if right_h <= left_h {
            set_tree_dir(&mut branch, BranchDir::Right);
            right_h += branch.subtree_height + V_GAP_L1;
            right_children.push(branch);
          } else {
            set_tree_dir(&mut branch, BranchDir::Left);
            left_h += branch.subtree_height + V_GAP_L1;
            left_children.push(branch);
          }
        }
      }
    }
  }

  // 2. Measure root card itself.
  let root_hidden = if root_collapsed {
    count_descendants(&mindmap.root)
  } else {
    0
  };
  let (root_w, root_h, root_title, root_note, root_badge, root_badge_w) =
    measure_single_node(&mindmap.root, 0, root_hidden, theme, overrides, text_engine);

  // 3. Place pure semantic Tidy Tree first (zero `dx`/`dy` overrides) so dragging any
  //    node (including root or a parent branch) never teleports children or re-centers peers.
  let mut placed: Vec<PlacedMindNode<'_>> = Vec::new();
  let root_rect = Rect::new(-root_w * 0.5, -root_h * 0.5, root_w, root_h);
  placed.push(PlacedMindNode {
    node: &mindmap.root,
    depth: 0,
    dir: BranchDir::Center,
    tone: root_tone,
    rect: root_rect,
    hidden_descendants: root_hidden,
    title_shaped: root_title,
    note_shaped: root_note,
    badge_shaped: root_badge,
    badge_w: root_badge_w,
    parent_idx: None,
  });

  // Place right forest purely semantically.
  place_forest(
    &right_children,
    0,
    root_rect.right() + H_GAP_L1,
    root_rect.center_y(),
    BranchDir::Right,
    &mut placed,
  );

  // Place left forest purely semantically.
  place_forest(
    &left_children,
    0,
    root_rect.x - H_GAP_L1,
    root_rect.center_y(),
    BranchDir::Left,
    &mut placed,
  );

  // 4a. Compute tight semantic bounding box and normalize onto the base canvas.
  let all_rects: Vec<Rect> = placed.iter().map(|p| p.rect).collect();
  let tree_bounds = Rect::union_all(&all_rects).unwrap_or(root_rect);

  let extra_relation_pad = if mindmap.relations.is_empty() {
    0.0
  } else {
    58.0
  };
  let rel_side_pad = if mindmap.relations.is_empty() {
    12.0
  } else {
    36.0
  };
  let min_canvas_w = (tree_bounds.w + padding * 2.0 + rel_side_pad * 2.0).max(760.0);
  let base_canvas_w_u32 = doc
    .canvas
    .width
    .map(|w| w.max(snap_to_grid(min_canvas_w) as u32))
    .unwrap_or_else(|| snap_to_grid(min_canvas_w) as u32);
  let base_canvas_w = f64::from(base_canvas_w_u32);

  let header_bottom =
    measure_header_height(&doc.meta, base_canvas_w_u32, padding, theme, text_engine);
  let min_canvas_h = header_bottom + tree_bounds.h + padding + extra_relation_pad + 16.0;
  let base_canvas_h_u32 = doc
    .canvas
    .height
    .map(|h| h.max(snap_to_grid(min_canvas_h) as u32))
    .unwrap_or_else(|| snap_to_grid(min_canvas_h) as u32);
  let base_canvas_h = f64::from(base_canvas_h_u32);

  let shift_x = (base_canvas_w - tree_bounds.w) * 0.5 - tree_bounds.x;
  let body_avail_h = base_canvas_h - header_bottom - padding - extra_relation_pad;
  let shift_y = header_bottom + (body_avail_h - tree_bounds.h).max(0.0) * 0.5 - tree_bounds.y;

  for p in &mut placed {
    p.rect.x += shift_x;
    p.rect.y += shift_y;
  }

  // 4b. Apply per-node absolute `(x, y)` pins and `dx`/`dy` overrides independently
  //     (no cascading child jumps!).
  let mut any_pinned = false;
  for p in &mut placed {
    if let Some(ov) = overrides.nodes.get(&p.node.id) {
      if let Some(px) = ov.x {
        p.rect.x = px + ov.dx;
        any_pinned = true;
      } else {
        p.rect.x += ov.dx;
      }
      if let Some(py) = ov.y {
        p.rect.y = py + ov.dy;
        any_pinned = true;
      } else {
        p.rect.y += ov.dy;
      }
    }
  }

  // 4c. Uniform 4-direction canvas expansion whenever dragged/pinned nodes or relation
  //     waypoints extend beyond bounds. When nodes are pinned, derive canvas dimensions
  //     from `post_bounds` rather than unpinned `tree_bounds`.
  let mut post_rects: Vec<Rect> = placed.iter().map(|p| p.rect).collect();
  for ov in overrides.edges.values() {
    for wp in &ov.waypoints {
      if wp.x.is_finite() && wp.y.is_finite() {
        post_rects.push(Rect::new(wp.x - 12.0, wp.y - 12.0, 24.0, 24.0));
      }
    }
  }
  let post_bounds = Rect::union_all(&post_rects).unwrap_or(root_rect);

  let safe_left = padding + rel_side_pad;
  let expand_left = if post_bounds.x < safe_left {
    snap_to_grid((safe_left - post_bounds.x).ceil())
  } else {
    0.0
  };
  let (mut canvas_w_u32, effective_header_bottom) = if any_pinned {
    let min_pinned_w = (post_bounds.right() + expand_left + padding + rel_side_pad).max(760.0);
    let w = doc
      .canvas
      .width
      .map(|cw| cw.max(snap_to_grid(min_pinned_w) as u32))
      .unwrap_or_else(|| snap_to_grid(min_pinned_w) as u32);
    let h_bottom = measure_header_height(&doc.meta, w, padding, theme, text_engine);
    (w, h_bottom)
  } else {
    let needed_w =
      (post_bounds.right() + expand_left + padding + rel_side_pad).max(base_canvas_w + expand_left);
    (base_canvas_w_u32.max(needed_w.ceil() as u32), header_bottom)
  };
  let safe_top = effective_header_bottom + 8.0;
  let expand_top = if post_bounds.y < safe_top {
    snap_to_grid((safe_top - post_bounds.y).ceil())
  } else {
    0.0
  };

  if expand_left > 0.0 || expand_top > 0.0 {
    for p in &mut placed {
      p.rect.x += expand_left;
      p.rect.y += expand_top;
    }
  }

  let mut canvas_h_u32 = if any_pinned {
    let min_pinned_h = (post_bounds.bottom() + expand_top + padding + extra_relation_pad + 16.0)
      .max(effective_header_bottom + 120.0);
    doc
      .canvas
      .height
      .map(|ch| ch.max(snap_to_grid(min_pinned_h) as u32))
      .unwrap_or_else(|| snap_to_grid(min_pinned_h) as u32)
  } else {
    let needed_h = (post_bounds.bottom() + expand_top + padding + extra_relation_pad + 16.0)
      .max(base_canvas_h + expand_top);
    base_canvas_h_u32.max(needed_h.ceil() as u32)
  };
  let canvas_w = f64::from(canvas_w_u32);
  let canvas_h = f64::from(canvas_h_u32);

  // 5. Route cross-branch dashed relations via 8px A* obstacle-avoiding router
  //    so relations never cut behind or through any mindmap card.
  let (routed_relations, relation_visuals) = route_mindmap_relations(
    mindmap,
    &placed,
    canvas_w,
    canvas_h,
    expand_left,
    expand_top,
    theme,
    overrides,
    text_engine,
  );

  // Expand right/bottom if any routed relation or pill label extends past the edge.
  let mut rel_max_x = f64::from(canvas_w_u32) - padding;
  let mut rel_max_y = f64::from(canvas_h_u32) - padding;
  for rel in &routed_relations {
    for pt in &rel.points {
      rel_max_x = rel_max_x.max(pt.x);
      rel_max_y = rel_max_y.max(pt.y);
    }
    if let Some(lr) = rel.label_rect {
      rel_max_x = rel_max_x.max(lr.right());
      rel_max_y = rel_max_y.max(lr.bottom());
    }
  }
  canvas_w_u32 = canvas_w_u32.max((rel_max_x + padding).ceil() as u32);
  canvas_h_u32 = canvas_h_u32.max((rel_max_y + padding).ceil() as u32);

  // 6. Build LintScene for deterministic 8-gate geometric verification.
  let lint_scene = build_lint_scene(
    canvas_w_u32,
    canvas_h_u32,
    expand_left,
    expand_top,
    &placed,
    &routed_relations,
  );

  // 7. Emit requested SVG mode(s) (`BrowserClean` and/or `UsvgExact`).
  let svg_browser = if target.wants_browser() {
    emit_mindmap_svg(
      doc,
      canvas_w_u32,
      canvas_h_u32,
      padding,
      &placed,
      &routed_relations,
      &relation_visuals,
      theme,
      text_engine,
      TextRenderMode::BrowserClean,
    )
  } else {
    String::new()
  };
  let svg_usvg = if target.wants_usvg() {
    emit_mindmap_svg(
      doc,
      canvas_w_u32,
      canvas_h_u32,
      padding,
      &placed,
      &routed_relations,
      &relation_visuals,
      theme,
      text_engine,
      TextRenderMode::UsvgExact,
    )
  } else {
    String::new()
  };

  (svg_browser, svg_usvg, lint_scene)
}

fn is_node_collapsed(node: &MindmapNode, overrides: &ResolvedOverrides) -> bool {
  overrides
    .nodes
    .get(&node.id)
    .and_then(|o| o.collapsed)
    .unwrap_or(node.collapsed)
}

fn count_descendants(node: &MindmapNode) -> usize {
  node.children.iter().map(|c| 1 + count_descendants(c)).sum()
}

fn set_tree_dir(tree: &mut MeasuredTree<'_>, dir: BranchDir) {
  tree.dir = dir;
  for child in &mut tree.children {
    set_tree_dir(child, dir);
  }
}

fn measure_tree<'a>(
  node: &'a MindmapNode,
  depth: usize,
  dir: BranchDir,
  parent_tone: Tone,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
) -> MeasuredTree<'a> {
  let tone = overrides
    .nodes
    .get(&node.id)
    .and_then(|o| o.tone)
    .or(node.tone)
    .unwrap_or(parent_tone);
  let collapsed = is_node_collapsed(node, overrides);
  let hidden_descendants = if collapsed {
    count_descendants(node)
  } else {
    0
  };

  let (width, height, title_shaped, note_shaped, badge_shaped, badge_w) = measure_single_node(
    node,
    depth,
    hidden_descendants,
    theme,
    overrides,
    text_engine,
  );

  let mut children = Vec::new();
  if !collapsed {
    for child in &node.children {
      children.push(measure_tree(
        child,
        depth + 1,
        dir,
        tone,
        theme,
        overrides,
        text_engine,
      ));
    }
  }

  let v_gap = level_v_gap(depth + 1);
  let children_total_h = if children.is_empty() {
    0.0
  } else {
    children.iter().map(|c| c.subtree_height).sum::<f64>() + v_gap * ((children.len() - 1) as f64)
  };
  let subtree_height = height.max(children_total_h);

  MeasuredTree {
    node,
    depth,
    dir,
    tone,
    width,
    height,
    subtree_height,
    hidden_descendants,
    title_shaped,
    note_shaped,
    badge_shaped,
    badge_w,
    children,
  }
}

fn measure_single_node(
  node: &MindmapNode,
  depth: usize,
  hidden_descendants: usize,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
) -> (
  f64,
  f64,
  ShapedText,
  Option<ShapedText>,
  Option<ShapedText>,
  f64,
) {
  let (pad_x, pad_y, default_max_w, title_style) = match depth {
    0 => (
      ROOT_PAD_X,
      ROOT_PAD_Y,
      250.0_f64,
      TextStyle::sans(17.0, 23.0, FontWeight::Bold),
    ),
    1 => (
      BRANCH_PAD_X,
      BRANCH_PAD_Y,
      220.0_f64,
      TextStyle::sans(13.5, 19.0, FontWeight::Bold),
    ),
    2 => (
      LEAF_PAD_X,
      LEAF_PAD_Y,
      240.0_f64,
      TextStyle::sans(12.5, 17.5, FontWeight::Bold),
    ),
    _ => (
      LEAF_PAD_X,
      LEAF_PAD_Y,
      220.0_f64,
      TextStyle::sans(12.0, 17.0, FontWeight::Regular),
    ),
  };

  let note_style = TextStyle::sans(
    theme.typography.node_subtitle_size - 0.5,
    theme.typography.node_subtitle_line_height - 0.5,
    FontWeight::Regular,
  );
  let badge_style = TextStyle::sans(
    theme.typography.badge_size,
    theme.typography.badge_line_height,
    FontWeight::Bold,
  );

  let badge_shaped = node
    .badge
    .as_deref()
    .filter(|s| !s.trim().is_empty())
    .map(|b| text_engine.shape(b, badge_style, None));
  let badge_w = badge_shaped
    .as_ref()
    .map_or(0.0, |b| f64::from(b.max_line_width) + 12.0);
  let badge_gap = if badge_w > 0.0 { 8.0 } else { 0.0 };

  let collapse_extra = if hidden_descendants > 0 { 28.0 } else { 0.0 };
  let explicit_w = overrides.nodes.get(&node.id).and_then(|o| o.width);
  let text_max_w = explicit_w
    .map(|w| (w - pad_x * 2.0 - badge_w - badge_gap - collapse_extra).max(60.0))
    .unwrap_or(default_max_w) as f32;

  let title_shaped = text_engine.shape(&node.title, title_style, Some(text_max_w));
  let note_shaped = node
    .note
    .as_deref()
    .filter(|s| !s.trim().is_empty())
    .map(|n| {
      text_engine.shape(
        n,
        note_style,
        Some((text_max_w + badge_w as f32).max(120.0)),
      )
    });

  let title_row_w = f64::from(title_shaped.max_line_width) + badge_gap + badge_w + collapse_extra;
  let note_w = note_shaped
    .as_ref()
    .map_or(0.0, |n| f64::from(n.max_line_width));
  let natural_w = title_row_w.max(note_w) + pad_x * 2.0;
  let width = explicit_w
    .unwrap_or(natural_w)
    .max(if depth == 0 { 160.0 } else { 96.0 });

  let title_h = f64::from(title_shaped.total_height);
  let note_h = note_shaped
    .as_ref()
    .map_or(0.0, |n| 4.0 + f64::from(n.total_height));
  let min_h = match depth {
    0 => 56.0,
    1 => 42.0,
    _ => 32.0,
  };
  let height = (title_h + note_h + pad_y * 2.0).max(min_h);

  (
    width,
    height,
    title_shaped,
    note_shaped,
    badge_shaped,
    badge_w,
  )
}

fn place_forest<'a>(
  branches: &[MeasuredTree<'a>],
  parent_idx: usize,
  anchor_x: f64,
  center_y: f64,
  dir: BranchDir,
  out: &mut Vec<PlacedMindNode<'a>>,
) {
  if branches.is_empty() {
    return;
  }
  let depth = branches[0].depth;
  let v_gap = level_v_gap(depth);
  let total_h: f64 =
    branches.iter().map(|b| b.subtree_height).sum::<f64>() + v_gap * ((branches.len() - 1) as f64);
  let mut cursor_y = center_y - total_h * 0.5;

  for branch in branches {
    let sub_center_y = cursor_y + branch.subtree_height * 0.5;
    let base_x = match dir {
      BranchDir::Right | BranchDir::Center => anchor_x,
      BranchDir::Left => anchor_x - branch.width,
    };
    let base_y = sub_center_y - branch.height * 0.5;
    let rect = Rect::new(base_x, base_y, branch.width, branch.height);

    let my_idx = out.len();
    out.push(PlacedMindNode {
      node: branch.node,
      depth: branch.depth,
      dir,
      tone: branch.tone,
      rect,
      hidden_descendants: branch.hidden_descendants,
      title_shaped: branch.title_shaped.clone(),
      note_shaped: branch.note_shaped.clone(),
      badge_shaped: branch.badge_shaped.clone(),
      badge_w: branch.badge_w,
      parent_idx: Some(parent_idx),
    });

    if !branch.children.is_empty() {
      let h_gap = level_h_gap(branch.depth + 1);
      let child_anchor_x = match dir {
        BranchDir::Right | BranchDir::Center => rect.right() + h_gap,
        BranchDir::Left => rect.x - h_gap,
      };
      place_forest(
        &branch.children,
        my_idx,
        child_anchor_x,
        sub_center_y,
        dir,
        out,
      );
    }

    cursor_y += branch.subtree_height + v_gap;
  }
}

fn level_h_gap(depth: usize) -> f64 {
  match depth {
    0 | 1 => H_GAP_L1,
    2 => H_GAP_L2,
    _ => H_GAP_DEEP,
  }
}

fn level_v_gap(depth: usize) -> f64 {
  match depth {
    0 | 1 => V_GAP_L1,
    2 => V_GAP_L2,
    _ => V_GAP_DEEP,
  }
}

#[allow(clippy::too_many_arguments)]
fn route_mindmap_relations<'a>(
  mindmap: &'a MindmapDiagram,
  placed: &[PlacedMindNode<'a>],
  canvas_w: f64,
  canvas_h: f64,
  expand_left: f64,
  expand_top: f64,
  theme: &ResolvedTheme,
  overrides: &'a ResolvedOverrides,
  text_engine: &mut TextEngine,
) -> (Vec<RoutedEdge>, Vec<EdgeVisual<'a>>) {
  if mindmap.relations.is_empty() {
    return (Vec::new(), Vec::new());
  }

  let node_map: HashMap<&str, (Rect, BranchDir, bool)> = placed
    .iter()
    .map(|p| {
      let is_leaf = p.node.children.is_empty() || p.hidden_descendants > 0;
      (p.node.id.as_str(), (p.rect, p.dir, is_leaf))
    })
    .collect();
  let obstacles: Vec<Obstacle> = placed
    .iter()
    .map(|p| Obstacle {
      id: p.node.id.clone(),
      rect: p.rect,
      is_container: false,
    })
    .collect();

  let label_style = TextStyle::sans(
    theme.typography.edge_label_size,
    theme.typography.edge_label_line_height,
    FontWeight::Regular,
  );
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  let mut requests = Vec::with_capacity(mindmap.relations.len());
  let mut visuals = Vec::with_capacity(mindmap.relations.len());

  for rel in &mindmap.relations {
    let (Some(&(from_rect, from_dir, from_leaf)), Some(&(to_rect, to_dir, to_leaf))) = (
      node_map.get(rel.from.as_str()),
      node_map.get(rel.to.as_str()),
    ) else {
      continue;
    };

    let idx = if rel.id.is_some() {
      0
    } else {
      let entry = pair_counts
        .entry((rel.from.clone(), rel.to.clone()))
        .or_insert(0);
      let cur = *entry;
      *entry += 1;
      cur
    };
    let key = deterministic_edge_key(rel.id.as_deref(), &rel.from, &rel.to, idx);
    let edge_ov = overrides.edges.get(&key);

    let pick_side = |dir: BranchDir, is_leaf: bool| match (dir, is_leaf) {
      (BranchDir::Left, true) => Side::Left,
      (BranchDir::Right, true) => Side::Right,
      _ => Side::Bottom,
    };
    let default_from_side = pick_side(from_dir, from_leaf);
    let default_to_side = pick_side(to_dir, to_leaf);
    let label_size = rel
      .label
      .as_deref()
      .filter(|s| !s.trim().is_empty())
      .map(|lbl| {
        let (tw, th) = text_engine.measure_natural(lbl, label_style);
        (
          (f64::from(tw) + 16.0).max(36.0),
          (f64::from(th) + 7.0).max(20.0),
        )
      });

    requests.push(RouteRequest {
      key,
      from_id: rel.from.clone(),
      to_id: rel.to.clone(),
      from_rect,
      to_rect,
      kind: rel.kind,
      from_side: edge_ov
        .and_then(|o| o.from_side)
        .or(Some(default_from_side)),
      to_side: edge_ov.and_then(|o| o.to_side).or(Some(default_to_side)),
      corridor: edge_ov.and_then(|o| o.corridor).or(Some(Corridor::Bottom)),
      via_rect: None,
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
      step: None,
    });
    let tone = edge_ov.and_then(|o| o.tone).or(rel.tone);
    let color = edge_ov
      .and_then(|o| o.color.as_deref())
      .or(rel.color.as_deref());
    let flow = EdgeFlowState::resolve(
      edge_ov.and_then(|o| o.animated),
      rel.animated,
      DiagramKind::Mindmap.default_flow_animated(),
    );
    visuals.push(EdgeVisual {
      kind: rel.kind,
      label: rel.label.as_deref().filter(|s| !s.trim().is_empty()),
      step: None,
      bidirectional: false,
      tone,
      color,
      flow,
      line_style_override: edge_ov.and_then(|o| o.line_style).or(rel.line_style),
      start_marker_override: edge_ov.and_then(|o| o.start_marker).or(rel.start_marker),
      end_marker_override: edge_ov.and_then(|o| o.end_marker).or(rel.end_marker),
    });
  }

  let routed = route_edges(&RouteInput {
    canvas_width: canvas_w,
    canvas_height: canvas_h,
    obstacles,
    label_avoid_rects: Vec::new(),
    edges: requests,
  });
  (routed.edges, visuals)
}

fn build_lint_scene(
  canvas_width: u32,
  canvas_height: u32,
  origin_shift_x: f64,
  origin_shift_y: f64,
  placed: &[PlacedMindNode<'_>],
  relations: &[RoutedEdge],
) -> LintScene {
  let mut text_checks = Vec::new();
  let mut nodes = Vec::with_capacity(placed.len());
  let mut edges = Vec::new();
  let mut labels = Vec::new();

  for p in placed {
    let pad_x = match p.depth {
      0 => ROOT_PAD_X,
      1 => BRANCH_PAD_X,
      _ => LEAF_PAD_X,
    };
    let avail_w = (p.rect.w - pad_x * 2.0 + 4.0) as f32;
    let avail_h = (p.rect.h - 10.0) as f32;
    let content_h =
      p.title_shaped.total_height + p.note_shaped.as_ref().map_or(0.0, |n| 4.0 + n.total_height);

    text_checks.push(TextBoxCheck {
      target_id: p.node.id.clone(),
      role: "mindmap node",
      measured_w: p.title_shaped.max_line_width,
      measured_h: content_h,
      avail_w,
      avail_h,
    });

    nodes.push(LintNode {
      id: p.node.id.clone(),
      rect: p.rect,
      is_container: false,
      encloses: vec![],
    });

    if let Some(pidx) = p.parent_idx {
      let parent = &placed[pidx];
      let (p0, p1) = branch_endpoints(parent, p);
      edges.push(LintEdge {
        key: format!("{}->{}", parent.node.id, p.node.id),
        from_id: parent.node.id.clone(),
        to_id: p.node.id.clone(),
        points: vec![p0, p1],
        used_fallback: false,
        allow_pass_through: vec![],
      });
    }
  }

  for rel in relations {
    edges.push(LintEdge {
      key: rel.key.clone(),
      from_id: rel.from_id.clone(),
      to_id: rel.to_id.clone(),
      points: rel.points.clone(),
      used_fallback: rel.used_fallback,
      allow_pass_through: vec![],
    });
    if let Some(lr) = rel.label_rect {
      labels.push(LintLabel {
        target_id: rel.key.clone(),
        rect: lr,
      });
    }
  }

  LintScene {
    canvas_width,
    canvas_height,
    origin_shift_x,
    origin_shift_y,
    text_checks,
    nodes,
    edges,
    labels,
    groups: vec![],
  }
}

fn effective_branch_dir(parent: &PlacedMindNode<'_>, child: &PlacedMindNode<'_>) -> BranchDir {
  if child.rect.x >= parent.rect.right() - 4.0 {
    BranchDir::Right
  } else if child.rect.right() <= parent.rect.x + 4.0 {
    BranchDir::Left
  } else if child.rect.center_x() >= parent.rect.center_x() {
    BranchDir::Right
  } else {
    BranchDir::Left
  }
}

fn branch_endpoints(parent: &PlacedMindNode<'_>, child: &PlacedMindNode<'_>) -> (Point, Point) {
  match effective_branch_dir(parent, child) {
    BranchDir::Right | BranchDir::Center => (
      Point::new(parent.rect.right(), parent.rect.center_y()),
      Point::new(child.rect.x, child.rect.center_y()),
    ),
    BranchDir::Left => (
      Point::new(parent.rect.x, parent.rect.center_y()),
      Point::new(child.rect.right(), child.rect.center_y()),
    ),
  }
}

#[allow(clippy::too_many_arguments)]
fn emit_mindmap_svg(
  doc: &Document,
  width: u32,
  height: u32,
  padding: f64,
  placed: &[PlacedMindNode<'_>],
  relations: &[RoutedEdge],
  relation_visuals: &[EdgeVisual<'_>],
  theme: &ResolvedTheme,
  text_engine: &mut TextEngine,
  mode: TextRenderMode,
) -> String {
  let mut canvas = SvgCanvas::new(
    width,
    height,
    &doc.effective_caption(),
    &doc.effective_alt(),
    DiagramKind::Mindmap,
    theme,
    mode,
  );
  let _ = canvas.render_header(&doc.meta, padding, theme, text_engine, mode);

  // 1. Tapered organic cubic Bezier branches (drawn behind nodes).
  canvas.push_raw("  <g class=\"mindmap-branches\">\n");
  for child in placed {
    let Some(pidx) = child.parent_idx else {
      continue;
    };
    let parent = &placed[pidx];
    let palette = theme.tone(child.tone);
    let (p0, p1) = branch_endpoints(parent, child);
    let dx = p1.x - p0.x;
    let cx1 = p0.x + dx * 0.48;
    let cx2 = p0.x + dx * 0.56;
    let from_esc = xml_escape(&parent.node.id);
    let to_esc = xml_escape(&child.node.id);
    let dir_str = match effective_branch_dir(parent, child) {
      BranchDir::Left => "left",
      BranchDir::Right | BranchDir::Center => "right",
    };

    if child.depth == 1 {
      // Tapered organic filled cubic Bezier ribbon from root (6.4px) to Depth-1 branch (2.4px).
      let half_start = 3.2;
      let half_end = 1.2;
      canvas.push_raw(&format!(
        r#"    <path data-branch-from="{from_esc}" data-branch-to="{to_esc}" data-branch-depth="1" data-branch-dir="{dir_str}" d="M {x0:.1} {y0a:.1} C {cx1:.1} {y0a:.1}, {cx2:.1} {y1a:.1}, {x1:.1} {y1a:.1} L {x1:.1} {y1b:.1} C {cx2:.1} {y1b:.1}, {cx1:.1} {y0b:.1}, {x0:.1} {y0b:.1} Z" fill="{accent}" opacity="0.9"/>"#,
        x0 = p0.x,
        y0a = p0.y - half_start,
        y0b = p0.y + half_start,
        x1 = p1.x,
        y1a = p1.y - half_end,
        y1b = p1.y + half_end,
        accent = palette.accent,
      ));
      canvas.push_raw("\n");
    } else {
      let (stroke_w, opacity) = if child.depth == 2 {
        (2.1, 0.88)
      } else {
        (1.5, 0.72)
      };
      canvas.push_raw(&format!(
        r#"    <path data-branch-from="{from_esc}" data-branch-to="{to_esc}" data-branch-depth="{}" data-branch-dir="{dir_str}" d="M {:.1} {:.1} C {cx1:.1} {:.1}, {cx2:.1} {:.1}, {:.1} {:.1}" fill="none" stroke="{}" stroke-width="{stroke_w:.1}" stroke-linecap="round" opacity="{opacity:.2}"/>"#,
        child.depth, p0.x, p0.y, p0.y, p1.y, p1.x, p1.y, palette.accent
      ));
      canvas.push_raw("\n");
    }
  }
  canvas.push_raw("  </g>\n");

  // 2. Mindmap node cards with depth-appropriate craft styling.
  canvas.push_raw("  <g class=\"mindmap-nodes\">\n");
  for p in placed {
    render_mindmap_node(&mut canvas, p, theme, text_engine, mode);
  }
  canvas.push_raw("  </g>\n");

  // 3. Cross-branch obstacle-avoiding dashed relations + pill labels on top.
  if !relations.is_empty() {
    canvas.push_raw("  <g class=\"mindmap-relations\">\n");
    canvas.render_routed_edges(relations, relation_visuals, theme, text_engine, mode);
    canvas.push_raw("  </g>\n");
  }

  canvas.finish()
}

fn render_mindmap_node(
  canvas: &mut SvgCanvas,
  p: &PlacedMindNode<'_>,
  theme: &ResolvedTheme,
  text_engine: &mut TextEngine,
  mode: TextRenderMode,
) {
  let palette = theme.tone(p.tone);
  let r = p.rect;
  let id_attr = xml_escape(&p.node.id);
  canvas.push_raw(&format!(r#"    <g data-node="{id_attr}">"#));
  canvas.push_raw("\n");

  let shadow = theme.card_shadow_attr();
  let (pad_x, title_ink, note_ink) = match p.depth {
    0 => {
      // Hero central root card.
      let root_fill = if theme.is_dark { "#1E293B" } else { "#0F172A" };
      let root_ink = "#F8FAFC";
      let root_sub = "#CBD5E1";
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="16" fill="{root_fill}" stroke="{}" stroke-width="2.2"{shadow}/>"#,
        r.x, r.y, r.w, r.h, theme.accent
      ));
      canvas.push_raw("\n");
      (ROOT_PAD_X, root_ink, root_sub)
    }
    1 => {
      // Primary branch pill card with vivid tone accent.
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="12" fill="{}" stroke="{}" stroke-width="1.8"{shadow}/>"#,
        r.x, r.y, r.w, r.h, palette.fill, palette.accent
      ));
      canvas.push_raw("\n");
      let strip_x = match p.dir {
        BranchDir::Left => r.right() - 5.0,
        _ => r.x + 1.5,
      };
      canvas.push_raw(&format!(
        r#"      <rect x="{strip_x:.1}" y="{:.1}" width="3.5" height="{:.1}" rx="1.75" fill="{}"/>"#,
        r.y + 8.0,
        (r.h - 16.0).max(8.0),
        palette.accent
      ));
      canvas.push_raw("\n");
      (
        BRANCH_PAD_X,
        palette.ink.as_str(),
        theme.ink_secondary.as_str(),
      )
    }
    2 => {
      // Secondary topic card with subtle surface + semantic side stripe.
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="9" fill="{}" stroke="{}" stroke-width="1.2"/>"#,
        r.x, r.y, r.w, r.h, theme.surface, palette.border
      ));
      canvas.push_raw("\n");
      let strip_x = match p.dir {
        BranchDir::Left => r.right() - 4.0,
        _ => r.x + 1.0,
      };
      canvas.push_raw(&format!(
        r#"      <rect x="{strip_x:.1}" y="{:.1}" width="3" height="{:.1}" rx="1.5" fill="{}"/>"#,
        r.y + 6.0,
        (r.h - 12.0).max(8.0),
        palette.accent
      ));
      canvas.push_raw("\n");
      (LEAF_PAD_X, theme.ink.as_str(), theme.ink_secondary.as_str())
    }
    _ => {
      // Compact deep leaf tag card.
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="7" fill="{}" stroke="{}" stroke-width="1"/>"#,
        r.x, r.y, r.w, r.h, palette.lane_bg, palette.border
      ));
      canvas.push_raw("\n");
      (LEAF_PAD_X, theme.ink.as_str(), theme.ink_secondary.as_str())
    }
  };

  let title_h = f64::from(p.title_shaped.total_height);
  let note_h = p
    .note_shaped
    .as_ref()
    .map_or(0.0, |n| 4.0 + f64::from(n.total_height));
  let total_h = title_h + note_h;
  let start_y = r.y + (r.h - total_h) * 0.5;
  let align = if p.depth == 0 {
    TextAlign::Center
  } else {
    TextAlign::Left
  };
  let text_x = r.x + pad_x;
  let text_w = (r.w - pad_x * 2.0).max(40.0);

  canvas.push_raw(&p.title_shaped.render_svg_text(
    text_x as f32,
    start_y as f32,
    text_w as f32,
    align,
    title_ink,
    mode,
  ));

  // Optional micro-badge pill (e.g. "v0.1") placed right beside the title.
  if let Some(badge) = &p.badge_shaped {
    let bx = text_x + f64::from(p.title_shaped.max_line_width) + 8.0;
    let bh = 18.0;
    let by = start_y + (title_h - bh) * 0.5;
    canvas.push_raw(&format!(
      r#"      <rect x="{bx:.1}" y="{by:.1}" width="{:.1}" height="{bh:.1}" rx="9" fill="{}"/>"#,
      p.badge_w, palette.badge_bg
    ));
    canvas.push_raw("\n");
    let bt_y = by + (bh - f64::from(badge.total_height)) * 0.5;
    canvas.push_raw(&badge.render_svg_text(
      bx as f32,
      bt_y as f32,
      p.badge_w as f32,
      TextAlign::Center,
      &palette.badge_ink,
      mode,
    ));
  }

  // Optional collapsed `+N` descendant count badge.
  if p.hidden_descendants > 0 {
    let badge_text = format!("+{}", p.hidden_descendants);
    let bstyle = TextStyle::sans(
      theme.typography.badge_size,
      theme.typography.badge_line_height,
      FontWeight::Bold,
    );
    let bshaped = text_engine.shape(&badge_text, bstyle, None);
    let bw = (f64::from(bshaped.max_line_width) + 10.0).max(22.0);
    let bh = 18.0;
    let bx = r.right() - pad_x - bw + 6.0;
    let by = r.center_y() - bh * 0.5;
    canvas.push_raw(&format!(
      r#"      <rect x="{bx:.1}" y="{by:.1}" width="{bw:.1}" height="{bh:.1}" rx="9" fill="{}" stroke="{}" stroke-width="1"/>"#,
      palette.badge_bg, theme.bg
    ));
    canvas.push_raw("\n");
    let bt_y = by + (bh - f64::from(bshaped.total_height)) * 0.5;
    canvas.push_raw(&bshaped.render_svg_text(
      bx as f32,
      bt_y as f32,
      bw as f32,
      TextAlign::Center,
      &palette.badge_ink,
      mode,
    ));
  }

  if let Some(note) = &p.note_shaped {
    canvas.push_raw(&note.render_svg_text(
      text_x as f32,
      (start_y + title_h + 4.0) as f32,
      text_w as f32,
      align,
      note_ink,
      mode,
    ));
  }

  canvas.push_raw("    </g>\n");
}

#[cfg(all(test, feature = "bundled-fonts"))]
mod tests {
  use crate::ir::{Diagram, Document, MindmapLayout, NodeOverride, ThemePreset};
  use crate::render::Engine;

  const FIXTURE_MINDMAP: &str = include_str!("../../../../fixtures/mindmap-roadmap.specdraw.yaml");

  #[test]
  fn mindmap_golden_fixture_renders_cleanly_in_light_and_dark() {
    let mut engine = Engine::bundled();
    let doc = Document::from_yaml(FIXTURE_MINDMAP).expect("parse mindmap fixture");

    let rendered = engine.render(&doc).expect("render mindmap light");
    assert!(
      rendered.report.ok,
      "mindmap golden fixture must pass all lint gates, got: {:?}",
      rendered.report.diagnostics
    );
    assert_eq!(rendered.report.error_count, 0);
    assert!(!rendered.svg.contains("<foreignObject"));
    assert!(rendered.svg.contains("mindmap-branches"));
    assert!(rendered.svg.contains("mindmap-relations"));

    let mut dark = doc.clone();
    dark.theme.preset = ThemePreset::EditorialDark;
    let dark_rendered = engine.render(&dark).expect("render mindmap dark");
    assert!(dark_rendered.report.ok);
  }

  #[test]
  fn mindmap_supports_collapsed_count_badge_and_unidirectional_layouts() {
    let mut engine = Engine::bundled();
    let mut doc = Document::from_yaml(FIXTURE_MINDMAP).expect("parse mindmap");
    doc.overrides.nodes.insert(
      "b_ir".into(),
      NodeOverride {
        collapsed: Some(true),
        ..NodeOverride::default()
      },
    );
    let collapsed = engine.render(&doc).expect("render collapsed");
    assert!(collapsed.report.ok);
    // `b_ir` has 3 direct children + 4 grandchildren = 7 hidden descendants.
    assert!(collapsed.svg.contains("+7"));
    assert!(!collapsed.svg.contains("data-node=\"k_arch\""));

    // Right-only layout
    if let Diagram::Mindmap(ref mut mm) = doc.diagram {
      mm.layout = MindmapLayout::Right;
    }
    let right_only = engine.render(&doc).expect("render right-only");
    assert!(right_only.report.ok);
  }
}
