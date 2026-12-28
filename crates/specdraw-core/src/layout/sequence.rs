//! Diagram 3: UML Sequence Diagram (`kind: "sequence"`).
//!
//! Renders semantic participant headers & footers (`actor`, `client`, `service`,
//! `database`, `queue`, `external`), vertical dashed lifelines, nested activation
//! bars, `sync`/`async`/`return`/`error` messages, self-calls, autonumber badges,
//! recursively nested `alt`/`opt`/`loop`/`par`/`critical`/`break` combined
//! fragments, folded-corner notes, and full-width phase dividers.

use std::collections::HashMap;

use crate::geometry::{Rect, snap_to_grid};
use crate::ir::{
  DiagramKind, Document, EdgeKind, EdgeLineStyle, EdgeMarker, MessageKind, NotePosition,
  Participant, ParticipantKind, ResolvedOverrides, SeqEvent, SeqGroup, SeqGroupKind,
  SequenceDiagram, Tone, deterministic_edge_key,
};
use crate::lint::{LintLabel, LintNode, LintScene, TextBoxCheck};
use crate::render::RenderTarget;
use crate::render::svg::{
  EdgeFlowState, SvgCanvas, marker_template_for_edge, measure_header_height, resolve_edge_paint,
};
use crate::text::{
  FontWeight, ShapedText, TextAlign, TextEngine, TextRenderMode, TextStyle, xml_escape,
};
use crate::theme::ResolvedTheme;

const MIN_PARTICIPANT_W: f64 = 148.0;
const PARTICIPANT_PAD_X: f64 = 16.0;
const PARTICIPANT_PAD_Y: f64 = 10.0;
const MIN_COL_GAP: f64 = 48.0;
const ACTIVATION_W: f64 = 12.0;
const MSG_ROW_H: f64 = 46.0;
const SELF_MSG_ROW_H: f64 = 64.0;
const SELF_LOOP_W: f64 = 46.0;
const SELF_LOOP_H: f64 = 26.0;
const GROUP_HEADER_H: f64 = 32.0;
const GROUP_ELSE_H: f64 = 28.0;
const GROUP_PAD_BOTTOM: f64 = 14.0;
const DIVIDER_H: f64 = 40.0;
const NOTE_PAD_X: f64 = 14.0;
const NOTE_PAD_Y: f64 = 9.0;

struct PlacedParticipant<'a> {
  participant: &'a Participant,
  tone: Tone,
  center_x: f64,
  top_rect: Rect,
  bot_rect: Rect,
  title_shaped: ShapedText,
  sub_shaped: Option<ShapedText>,
}

struct ActivationBar {
  participant_idx: usize,
  depth: usize,
  tone: Tone,
  y_start: f64,
  y_end: f64,
}

struct PlacedMessage {
  key: String,
  from_id: String,
  to_id: String,
  from_idx: usize,
  to_idx: usize,
  kind: MessageKind,
  y: f64,
  x_start: f64,
  x_end: f64,
  number: Option<usize>,
  label_shaped: ShapedText,
  label_rect: Rect,
  is_self: bool,
  tone: Option<Tone>,
  color: Option<String>,
  flow: EdgeFlowState,
  line_style_override: Option<EdgeLineStyle>,
  start_marker_override: Option<EdgeMarker>,
  end_marker_override: Option<EdgeMarker>,
}

struct PlacedGroup {
  kind: SeqGroupKind,
  tone: Tone,
  rect: Rect,
  depth: usize,
  min_lifeline_x: f64,
  tab_text: &'static str,
  tab_w: f64,
  label_shaped: ShapedText,
  /// Horizontal `else` divider Y coordinates and shaped branch labels.
  else_dividers: Vec<(f64, ShapedText)>,
}

struct PlacedNote {
  rect: Rect,
  text_shaped: ShapedText,
}

struct PlacedDivider {
  y: f64,
  pill_rect: Rect,
  label_shaped: ShapedText,
}

struct LayoutAcc {
  cursor_y: f64,
  next_msg_num: usize,
  pair_counts: HashMap<(String, String), usize>,
  active_stacks: Vec<Vec<f64>>,
  activations: Vec<ActivationBar>,
  messages: Vec<PlacedMessage>,
  groups: Vec<PlacedGroup>,
  notes: Vec<PlacedNote>,
  dividers: Vec<PlacedDivider>,
  text_checks: Vec<TextBoxCheck>,
}

/// Layouts and renders a `sequence` diagram in both `BrowserClean` and `UsvgExact`
/// SVG modes, returning `(svg_browser, svg_usvg, lint_scene)`.
pub fn render_sequence(
  doc: &Document,
  seq: &SequenceDiagram,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
  target: RenderTarget,
) -> (String, String, LintScene) {
  let padding = f64::from(doc.canvas.padding);
  let p_count = seq.participants.len();
  let p_index: HashMap<&str, usize> = seq
    .participants
    .iter()
    .enumerate()
    .map(|(i, p)| (p.id.as_str(), i))
    .collect();

  let title_style = TextStyle::sans(
    theme.typography.node_title_size,
    theme.typography.node_title_line_height,
    FontWeight::Bold,
  );
  let sub_style = TextStyle::sans(
    theme.typography.node_subtitle_size,
    theme.typography.node_subtitle_line_height,
    FontWeight::Regular,
  );
  let msg_style = TextStyle::sans(
    theme.typography.edge_label_size + 0.5,
    theme.typography.edge_label_line_height + 1.0,
    FontWeight::Regular,
  );
  let note_style = TextStyle::sans(
    theme.typography.node_subtitle_size,
    theme.typography.node_subtitle_line_height,
    FontWeight::Regular,
  );

  // 1. Measure participant header boxes.
  let mut p_widths = Vec::with_capacity(p_count);
  let mut p_titles = Vec::with_capacity(p_count);
  let mut p_subs = Vec::with_capacity(p_count);
  let mut header_box_h = 52.0_f64;

  for p in &seq.participants {
    let ts = text_engine.shape_balanced(&p.label, title_style, Some(220.0));
    let ss = p
      .subtitle
      .as_deref()
      .filter(|s| !s.trim().is_empty())
      .map(|s| text_engine.shape_balanced(s, sub_style, Some(220.0)));
    let w = f64::from(ts.max_line_width)
      .max(ss.as_ref().map_or(0.0, |s| f64::from(s.max_line_width)))
      + PARTICIPANT_PAD_X * 2.0
      + if p.kind == ParticipantKind::Actor {
        20.0
      } else {
        0.0
      };
    let ov_w = overrides.nodes.get(&p.id).and_then(|o| o.width);
    let final_w = ov_w.unwrap_or(w).max(MIN_PARTICIPANT_W);

    let h = f64::from(ts.total_height)
      + ss.as_ref().map_or(0.0, |s| 3.0 + f64::from(s.total_height))
      + PARTICIPANT_PAD_Y * 2.0
      + if p.kind == ParticipantKind::Database {
        10.0
      } else {
        0.0
      };
    header_box_h = header_box_h.max(h);

    p_widths.push(final_w);
    p_titles.push(ts);
    p_subs.push(ss);
  }
  header_box_h = snap_to_grid(header_box_h);

  // 2. Compute lifeline column spacing wide enough to fit every message label & note cleanly.
  let mut col_gaps = vec![0.0_f64; p_count.saturating_sub(1)];
  for i in 0..col_gaps.len() {
    col_gaps[i] = (p_widths[i] + p_widths[i + 1]) * 0.5 + MIN_COL_GAP;
  }

  let mut right_margin_extra = 28.0_f64;
  let mut left_margin_extra = 28.0_f64;
  collect_spacing_requirements(
    &seq.events,
    &p_index,
    seq.autonumber,
    msg_style,
    note_style,
    text_engine,
    &mut col_gaps,
    &mut left_margin_extra,
    &mut right_margin_extra,
  );

  // Compute pure semantic participant lifeline center X positions first (zero `dx` overrides)
  // so dragging one participant never re-centers or perturbs untouched participants.
  let first_half = p_widths.first().copied().unwrap_or(MIN_PARTICIPANT_W) * 0.5;
  let last_half = p_widths.last().copied().unwrap_or(MIN_PARTICIPANT_W) * 0.5;
  let mut center_xs = Vec::with_capacity(p_count);
  let mut cx = padding + left_margin_extra + first_half;
  for i in 0..p_count {
    center_xs.push(snap_to_grid(cx));
    if i < col_gaps.len() {
      cx += col_gaps[i];
    }
  }

  let base_min_canvas_w =
    center_xs.last().copied().unwrap_or(padding + 200.0) + last_half + right_margin_extra + padding;
  let base_canvas_w_u32 = doc
    .canvas
    .width
    .map(|w| w.max(snap_to_grid(base_min_canvas_w) as u32))
    .unwrap_or_else(|| snap_to_grid(base_min_canvas_w.max(760.0)) as u32);
  let base_canvas_w = f64::from(base_canvas_w_u32);

  // Center lifelines horizontally if explicit canvas.width is wider than natural width.
  if let (Some(&first_x), Some(&last_x)) = (center_xs.first(), center_xs.last()) {
    let content_left = first_x - first_half;
    let content_right = last_x + last_half;
    let content_w = content_right - content_left;
    let ideal_left = (base_canvas_w - content_w) * 0.5;
    let delta = ideal_left - content_left;
    if delta > 8.0 {
      for x in &mut center_xs {
        *x = snap_to_grid(*x + delta);
      }
    }
  }

  // Apply participant horizontal absolute `x` pins and `dx` overrides independently
  // (arbitrary X; Y stays locked to the sequence timeline).
  let mut any_pinned = false;
  for i in 0..p_count {
    if let Some(ov) = overrides.nodes.get(&seq.participants[i].id) {
      if let Some(px) = ov.x {
        center_xs[i] = px + p_widths[i] * 0.5 + ov.dx;
        any_pinned = true;
      } else {
        center_xs[i] += ov.dx;
      }
    }
  }

  // Expand canvas horizontally (left and right) to enclose ALL participants regardless of drag order.
  let mut min_left = f64::INFINITY;
  let mut max_right = f64::NEG_INFINITY;
  for i in 0..p_count {
    let half = p_widths[i] * 0.5;
    min_left = min_left.min(center_xs[i] - half);
    max_right = max_right.max(center_xs[i] + half);
  }
  let safe_left = padding + left_margin_extra;
  let expand_left = if min_left.is_finite() && min_left < safe_left {
    snap_to_grid((safe_left - min_left).ceil())
  } else {
    0.0
  };
  if expand_left > 0.0 {
    for x in &mut center_xs {
      *x += expand_left;
    }
  }

  let (mut canvas_w_u32, header_bottom) = if any_pinned {
    let min_pinned_w = if max_right.is_finite() {
      (max_right + expand_left + right_margin_extra + padding).max(760.0)
    } else {
      760.0
    };
    let w = doc
      .canvas
      .width
      .map(|cw| cw.max(snap_to_grid(min_pinned_w) as u32))
      .unwrap_or_else(|| snap_to_grid(min_pinned_w) as u32);
    let h = measure_header_height(&doc.meta, w, padding, theme, text_engine);
    (w, h)
  } else {
    let needed_w = if max_right.is_finite() {
      (max_right + expand_left + right_margin_extra + padding).max(base_canvas_w + expand_left)
    } else {
      base_canvas_w + expand_left
    };
    let w = base_canvas_w_u32.max(needed_w.ceil() as u32);
    let h = measure_header_height(&doc.meta, base_canvas_w_u32, padding, theme, text_engine);
    (w, h)
  };
  let canvas_w = f64::from(canvas_w_u32);

  let top_box_y = snap_to_grid(header_bottom + 4.0);
  let lifeline_start_y = top_box_y + header_box_h;

  // 3. Lay out all sequence events top-to-bottom recursively.
  let mut acc = LayoutAcc {
    cursor_y: lifeline_start_y + 24.0,
    next_msg_num: 1,
    pair_counts: HashMap::new(),
    active_stacks: vec![Vec::new(); p_count],
    activations: Vec::new(),
    messages: Vec::new(),
    groups: Vec::new(),
    notes: Vec::new(),
    dividers: Vec::new(),
    text_checks: Vec::new(),
  };

  let p_tones: Vec<Tone> = seq
    .participants
    .iter()
    .map(|p| {
      overrides
        .nodes
        .get(&p.id)
        .and_then(|o| o.tone)
        .or(p.tone)
        .unwrap_or(Tone::Slate)
    })
    .collect();

  layout_events(
    &seq.events,
    0,
    seq.autonumber,
    &p_index,
    &center_xs,
    &p_tones,
    canvas_w,
    padding,
    theme,
    overrides,
    text_engine,
    &mut acc,
  );

  // Close any activations still open at the bottom of the diagram.
  let lifeline_end_y = snap_to_grid(acc.cursor_y + 18.0);
  for (pidx, stack) in acc.active_stacks.iter_mut().enumerate() {
    while let Some(y_start) = stack.pop() {
      acc.activations.push(ActivationBar {
        participant_idx: pidx,
        depth: stack.len(),
        tone: p_tones[pidx],
        y_start,
        y_end: lifeline_end_y - 8.0,
      });
    }
  }

  let bot_box_h = (header_box_h - 8.0).max(40.0);
  let bot_box_y = lifeline_end_y;
  let natural_h = bot_box_y + bot_box_h + padding;
  let canvas_h_u32 = doc
    .canvas
    .height
    .map(|h| h.max(snap_to_grid(natural_h) as u32))
    .unwrap_or_else(|| snap_to_grid(natural_h) as u32);

  // Assemble PlacedParticipants.
  let mut placed_participants = Vec::with_capacity(p_count);
  for i in 0..p_count {
    let w = p_widths[i];
    let cx_i = center_xs[i];
    let top_rect = Rect::new(cx_i - w * 0.5, top_box_y, w, header_box_h);
    let bot_rect = Rect::new(cx_i - w * 0.5, bot_box_y, w, bot_box_h);

    acc.text_checks.push(TextBoxCheck {
      target_id: seq.participants[i].id.clone(),
      role: "participant header",
      measured_w: p_titles[i].max_line_width,
      measured_h: p_titles[i].total_height
        + p_subs[i].as_ref().map_or(0.0, |s| 3.0 + s.total_height),
      avail_w: (w - PARTICIPANT_PAD_X * 2.0 + 4.0) as f32,
      avail_h: (header_box_h - 10.0) as f32,
    });

    placed_participants.push(PlacedParticipant {
      participant: &seq.participants[i],
      tone: p_tones[i],
      center_x: cx_i,
      top_rect,
      bot_rect,
      title_shaped: p_titles[i].clone(),
      sub_shaped: p_subs[i].clone(),
    });
  }

  // Expand canvas right edge if any self-call label, group frame, or note extends beyond canvas_w.
  let mut content_max_x = f64::from(canvas_w_u32) - padding;
  for m in &acc.messages {
    content_max_x = content_max_x.max(m.label_rect.right());
  }
  for g in &acc.groups {
    content_max_x = content_max_x.max(g.rect.right());
  }
  for n in &acc.notes {
    content_max_x = content_max_x.max(n.rect.right());
  }
  canvas_w_u32 = canvas_w_u32.max((content_max_x + padding).ceil() as u32);

  // 4. Build LintScene.
  let lint_scene = build_lint_scene(
    canvas_w_u32,
    canvas_h_u32,
    expand_left,
    0.0,
    &placed_participants,
    &acc,
  );

  // 5. Emit dual-mode pure SVG (`BrowserClean` and `UsvgExact`).
  let svg_browser = if target.wants_browser() {
    emit_sequence_svg(
      doc,
      canvas_w_u32,
      canvas_h_u32,
      padding,
      lifeline_start_y,
      lifeline_end_y,
      &placed_participants,
      &acc,
      theme,
      text_engine,
      TextRenderMode::BrowserClean,
    )
  } else {
    String::new()
  };
  let svg_usvg = if target.wants_usvg() {
    emit_sequence_svg(
      doc,
      canvas_w_u32,
      canvas_h_u32,
      padding,
      lifeline_start_y,
      lifeline_end_y,
      &placed_participants,
      &acc,
      theme,
      text_engine,
      TextRenderMode::UsvgExact,
    )
  } else {
    String::new()
  };

  (svg_browser, svg_usvg, lint_scene)
}

#[allow(clippy::too_many_arguments)]
fn collect_spacing_requirements(
  events: &[SeqEvent],
  p_index: &HashMap<&str, usize>,
  autonumber: bool,
  msg_style: TextStyle,
  note_style: TextStyle,
  text_engine: &mut TextEngine,
  col_gaps: &mut [f64],
  left_extra: &mut f64,
  right_extra: &mut f64,
) {
  let num_extra = if autonumber { 24.0 } else { 0.0 };

  for event in events {
    match event {
      SeqEvent::Message(msg) => {
        let (Some(&fi), Some(&ti)) = (p_index.get(msg.from.as_str()), p_index.get(msg.to.as_str()))
        else {
          continue;
        };
        let (tw, _) = text_engine.measure_natural(&msg.label, msg_style);
        let needed = f64::from(tw) + num_extra + 52.0;

        if fi == ti {
          // Self-call extends to the right of participant `fi`.
          let self_reach = SELF_LOOP_W + f64::from(tw) + num_extra + 30.0;
          if fi < col_gaps.len() {
            col_gaps[fi] = col_gaps[fi].max(self_reach);
          } else {
            *right_extra = right_extra.max(self_reach);
          }
        } else {
          let lo = fi.min(ti);
          let hi = fi.max(ti);
          let current_span: f64 = col_gaps[lo..hi].iter().sum();
          if needed > current_span {
            let add_each = (needed - current_span) / ((hi - lo) as f64);
            for g in &mut col_gaps[lo..hi] {
              *g += add_each;
            }
          }
        }
      }
      SeqEvent::Group(group) => {
        // Reserve slight extra outer margin for nested group frame tabs.
        *left_extra = left_extra.max(44.0);
        *right_extra = right_extra.max(44.0);
        collect_spacing_requirements(
          &group.events,
          p_index,
          autonumber,
          msg_style,
          note_style,
          text_engine,
          col_gaps,
          left_extra,
          right_extra,
        );
        for b in &group.else_branches {
          collect_spacing_requirements(
            &b.events,
            p_index,
            autonumber,
            msg_style,
            note_style,
            text_engine,
            col_gaps,
            left_extra,
            right_extra,
          );
        }
      }
      SeqEvent::Note(note) => {
        let shaped = text_engine.shape(&note.text, note_style, Some(240.0));
        let note_w = f64::from(shaped.max_line_width) + NOTE_PAD_X * 2.0 + 10.0;
        let indices: Vec<usize> = note
          .over
          .iter()
          .filter_map(|id| p_index.get(id.as_str()).copied())
          .collect();
        if let (Some(&lo), Some(&hi)) = (indices.iter().min(), indices.iter().max()) {
          match note.position {
            NotePosition::Over if lo == hi => {
              let half = note_w * 0.5 + 14.0;
              if lo == 0 {
                *left_extra = left_extra.max(half);
              }
              if hi == col_gaps.len() {
                *right_extra = right_extra.max(half);
              }
            }
            NotePosition::Left => {
              if lo == 0 {
                *left_extra = left_extra.max(note_w + 24.0);
              } else {
                col_gaps[lo - 1] = col_gaps[lo - 1].max(note_w + 36.0);
              }
            }
            NotePosition::Right => {
              if hi == col_gaps.len() {
                *right_extra = right_extra.max(note_w + 24.0);
              } else {
                col_gaps[hi] = col_gaps[hi].max(note_w + 36.0);
              }
            }
            NotePosition::Over => {}
          }
        }
      }
      SeqEvent::Divider(_) => {}
    }
  }
}

#[allow(clippy::too_many_arguments)]
fn layout_events(
  events: &[SeqEvent],
  depth: usize,
  autonumber: bool,
  p_index: &HashMap<&str, usize>,
  center_xs: &[f64],
  p_tones: &[Tone],
  canvas_w: f64,
  padding: f64,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
  acc: &mut LayoutAcc,
) {
  let msg_style = TextStyle::sans(
    theme.typography.edge_label_size + 0.5,
    theme.typography.edge_label_line_height + 1.0,
    FontWeight::Regular,
  );
  let note_style = TextStyle::sans(
    theme.typography.node_subtitle_size,
    theme.typography.node_subtitle_line_height,
    FontWeight::Regular,
  );
  let group_style = TextStyle::sans(
    theme.typography.group_title_size,
    theme.typography.group_title_line_height,
    FontWeight::Bold,
  );
  let divider_style = TextStyle::sans(
    theme.typography.group_title_size,
    theme.typography.group_title_line_height,
    FontWeight::Bold,
  );

  for event in events {
    match event {
      SeqEvent::Message(msg) => {
        let (Some(&fi), Some(&ti)) = (p_index.get(msg.from.as_str()), p_index.get(msg.to.as_str()))
        else {
          continue;
        };

        let num = if autonumber {
          let n = acc.next_msg_num;
          acc.next_msg_num += 1;
          Some(n)
        } else {
          None
        };

        let y = acc.cursor_y + 18.0;
        let is_self = fi == ti;
        let label_shaped = text_engine.shape(&msg.label, msg_style, None);
        let badge_w = if num.is_some() { 22.0 } else { 0.0 };
        let lw = f64::from(label_shaped.max_line_width) + badge_w + 14.0;
        let lh = (f64::from(label_shaped.total_height) + 6.0).max(20.0);

        let from_depth = acc.active_stacks[fi].len();
        let to_depth = acc.active_stacks[ti].len();

        let (x_start, x_end, label_rect) = if is_self {
          let bar_edge = center_xs[fi]
            + if from_depth > 0 {
              ACTIVATION_W * 0.5 + ((from_depth - 1) as f64) * 4.0
            } else {
              0.0
            };
          let lr = Rect::new(
            bar_edge + SELF_LOOP_W + 8.0,
            y + SELF_LOOP_H * 0.5 - lh * 0.5,
            lw,
            lh,
          );
          (bar_edge, bar_edge, lr)
        } else {
          let going_right = center_xs[ti] >= center_xs[fi];
          let x_start = activation_edge_x(center_xs[fi], from_depth, going_right);
          let target_depth_after = if msg.activate { to_depth + 1 } else { to_depth };
          let x_end = activation_edge_x(center_xs[ti], target_depth_after, !going_right);
          let mid_x = (x_start + x_end) * 0.5;
          let lr = Rect::new(mid_x - lw * 0.5, y - lh - 4.0, lw, lh);
          (x_start, x_end, lr)
        };

        if msg.activate {
          acc.active_stacks[ti].push(y);
        }
        if msg.deactivate
          && let Some(y_start) = acc.active_stacks[fi].pop()
        {
          let stack_depth = acc.active_stacks[fi].len();
          acc.activations.push(ActivationBar {
            participant_idx: fi,
            depth: stack_depth,
            tone: p_tones[fi],
            y_start,
            y_end: if is_self { y + SELF_LOOP_H } else { y },
          });
        }

        let occ = if msg.id.is_some() {
          0
        } else {
          let entry = acc
            .pair_counts
            .entry((msg.from.clone(), msg.to.clone()))
            .or_insert(0);
          let cur = *entry;
          *entry += 1;
          cur
        };
        let key = deterministic_edge_key(msg.id.as_deref(), &msg.from, &msg.to, occ);
        let edge_ov = overrides.edges.get(&key);
        let label_rect = Rect::new(
          label_rect.x + edge_ov.map_or(0.0, |o| o.label_dx),
          label_rect.y + edge_ov.map_or(0.0, |o| o.label_dy),
          label_rect.w,
          label_rect.h,
        );
        let tone = edge_ov.and_then(|o| o.tone).or(msg.tone);
        let color = edge_ov
          .and_then(|o| o.color.clone())
          .or_else(|| msg.color.clone());
        let flow = EdgeFlowState::resolve(
          edge_ov.and_then(|o| o.animated),
          msg.animated,
          DiagramKind::Sequence.default_flow_animated(),
        );
        acc.messages.push(PlacedMessage {
          key,
          from_id: msg.from.clone(),
          to_id: msg.to.clone(),
          from_idx: fi,
          to_idx: ti,
          kind: msg.kind,
          y,
          x_start,
          x_end,
          number: num,
          label_shaped,
          label_rect,
          is_self,
          tone,
          color,
          flow,
          line_style_override: edge_ov.and_then(|o| o.line_style).or(msg.line_style),
          start_marker_override: edge_ov.and_then(|o| o.start_marker).or(msg.start_marker),
          end_marker_override: edge_ov.and_then(|o| o.end_marker).or(msg.end_marker),
        });

        acc.cursor_y += if is_self { SELF_MSG_ROW_H } else { MSG_ROW_H };
      }

      SeqEvent::Group(group) => {
        let group_top = acc.cursor_y + 4.0;
        let (min_cx, max_cx) = group_participant_x_span(group, p_index, center_xs);
        let inset_extra = ((2usize.saturating_sub(depth)) as f64) * 14.0 + 44.0;
        let gx0 = (min_cx - inset_extra).max(padding + (depth as f64) * 12.0);
        let base_gx1 = (max_cx + inset_extra).min(canvas_w - padding - (depth as f64) * 12.0);
        let msg_start_idx = acc.messages.len();

        acc.cursor_y = group_top + GROUP_HEADER_H + 8.0;

        layout_events(
          &group.events,
          depth + 1,
          autonumber,
          p_index,
          center_xs,
          p_tones,
          canvas_w,
          padding,
          theme,
          overrides,
          text_engine,
          acc,
        );

        let mut else_dividers = Vec::new();
        for branch in &group.else_branches {
          let div_y = acc.cursor_y + 6.0;
          let b_shaped = text_engine.shape(&format!("[{}]", branch.label), group_style, None);
          else_dividers.push((div_y, b_shaped));
          acc.cursor_y = div_y + GROUP_ELSE_H + 4.0;
          layout_events(
            &branch.events,
            depth + 1,
            autonumber,
            p_index,
            center_xs,
            p_tones,
            canvas_w,
            padding,
            theme,
            overrides,
            text_engine,
            acc,
          );
        }

        // Expand right boundary cleanly around any inner self-call pill labels.
        let inner_max_right = acc.messages[msg_start_idx..]
          .iter()
          .map(|m| m.label_rect.right() + 18.0 + ((2usize.saturating_sub(depth)) as f64) * 8.0)
          .fold(base_gx1, f64::max);
        let gx1 = inner_max_right.min(canvas_w - padding - (depth as f64) * 10.0);

        let group_bot = acc.cursor_y + GROUP_PAD_BOTTOM;
        acc.cursor_y = group_bot + 12.0;

        let tab_text = group_kind_tag(group.kind);
        let tab_w = (tab_text.len() as f64) * 8.0 + 24.0;
        let label_shaped = text_engine.shape(&format!("[{}]", group.label), group_style, None);
        let tone = group_kind_tone(group.kind);

        acc.groups.push(PlacedGroup {
          kind: group.kind,
          tone,
          rect: Rect::new(
            gx0,
            group_top,
            (gx1 - gx0).max(160.0),
            group_bot - group_top,
          ),
          depth,
          min_lifeline_x: min_cx,
          tab_text,
          tab_w,
          label_shaped,
          else_dividers,
        });
      }

      SeqEvent::Note(note) => {
        let xs: Vec<f64> = note
          .over
          .iter()
          .filter_map(|id| p_index.get(id.as_str()).and_then(|&idx| center_xs.get(idx)))
          .copied()
          .collect();
        if xs.is_empty() {
          continue;
        }
        let min_x = xs.iter().copied().fold(f64::INFINITY, f64::min);
        let max_x = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);

        let text_shaped = text_engine.shape(&note.text, note_style, Some(240.0));
        let natural_w = f64::from(text_shaped.max_line_width) + NOTE_PAD_X * 2.0 + 8.0;
        let note_h = (f64::from(text_shaped.total_height) + NOTE_PAD_Y * 2.0).max(34.0);
        let y = acc.cursor_y + 6.0;

        let rect = match note.position {
          NotePosition::Over => {
            if (max_x - min_x).abs() < 1.0 {
              Rect::new(min_x - natural_w * 0.5, y, natural_w, note_h)
            } else {
              let span_w = (max_x - min_x + 100.0).max(natural_w);
              let mid = (min_x + max_x) * 0.5;
              Rect::new(mid - span_w * 0.5, y, span_w, note_h)
            }
          }
          NotePosition::Left => Rect::new(min_x - natural_w - 16.0, y, natural_w, note_h),
          NotePosition::Right => Rect::new(max_x + 16.0, y, natural_w, note_h),
        };

        acc.text_checks.push(TextBoxCheck {
          target_id: format!("note-{}", acc.notes.len() + 1),
          role: "sequence note",
          measured_w: text_shaped.max_line_width,
          measured_h: text_shaped.total_height,
          avail_w: (rect.w - NOTE_PAD_X * 2.0 + 4.0) as f32,
          avail_h: (rect.h - NOTE_PAD_Y * 2.0 + 4.0) as f32,
        });

        acc.notes.push(PlacedNote { rect, text_shaped });
        acc.cursor_y = y + note_h + 14.0;
      }

      SeqEvent::Divider(div) => {
        let y = acc.cursor_y + DIVIDER_H * 0.5;
        let label_shaped = text_engine.shape(&div.label, divider_style, None);
        let pw = f64::from(label_shaped.max_line_width) + 28.0;
        let ph = (f64::from(label_shaped.total_height) + 8.0).max(24.0);
        let mid_x = if center_xs.is_empty() {
          canvas_w * 0.5
        } else {
          let lo = center_xs.iter().copied().fold(f64::INFINITY, f64::min);
          let hi = center_xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
          (lo + hi) * 0.5
        };
        let pill_rect = Rect::new(mid_x - pw * 0.5, y - ph * 0.5, pw, ph);
        acc.dividers.push(PlacedDivider {
          y,
          pill_rect,
          label_shaped,
        });
        acc.cursor_y += DIVIDER_H + 8.0;
      }
    }
  }
}

fn activation_edge_x(center_x: f64, depth: usize, right_edge: bool) -> f64 {
  if depth == 0 {
    return center_x;
  }
  let shift = ((depth - 1) as f64) * 4.0;
  let bar_cx = center_x + shift;
  if right_edge {
    bar_cx + ACTIVATION_W * 0.5
  } else {
    bar_cx - ACTIVATION_W * 0.5
  }
}

fn group_participant_x_span(
  group: &SeqGroup,
  p_index: &HashMap<&str, usize>,
  center_xs: &[f64],
) -> (f64, f64) {
  let mut min_x = f64::INFINITY;
  let mut max_x = f64::NEG_INFINITY;

  fn walk(
    events: &[SeqEvent],
    p_index: &HashMap<&str, usize>,
    center_xs: &[f64],
    min_x: &mut f64,
    max_x: &mut f64,
  ) {
    for ev in events {
      match ev {
        SeqEvent::Message(m) => {
          if let Some(&i) = p_index.get(m.from.as_str())
            && let Some(&x) = center_xs.get(i)
          {
            *min_x = min_x.min(x);
            *max_x = max_x.max(x);
          }
          if let Some(&i) = p_index.get(m.to.as_str())
            && let Some(&x) = center_xs.get(i)
          {
            *min_x = min_x.min(x);
            *max_x = max_x.max(x);
          }
        }
        SeqEvent::Group(g) => {
          walk(&g.events, p_index, center_xs, min_x, max_x);
          for b in &g.else_branches {
            walk(&b.events, p_index, center_xs, min_x, max_x);
          }
        }
        SeqEvent::Note(n) => {
          for id in &n.over {
            if let Some(&i) = p_index.get(id.as_str())
              && let Some(&x) = center_xs.get(i)
            {
              *min_x = min_x.min(x);
              *max_x = max_x.max(x);
            }
          }
        }
        SeqEvent::Divider(_) => {}
      }
    }
  }

  walk(&group.events, p_index, center_xs, &mut min_x, &mut max_x);
  for b in &group.else_branches {
    walk(&b.events, p_index, center_xs, &mut min_x, &mut max_x);
  }

  if !min_x.is_finite() {
    let lo = center_xs.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = center_xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if lo.is_finite() { (lo, hi) } else { (0.0, 0.0) }
  } else {
    (min_x, max_x)
  }
}

const fn group_kind_tag(kind: SeqGroupKind) -> &'static str {
  match kind {
    SeqGroupKind::Alt => "alt",
    SeqGroupKind::Opt => "opt",
    SeqGroupKind::Loop => "loop",
    SeqGroupKind::Par => "par",
    SeqGroupKind::Critical => "critical",
    SeqGroupKind::Break => "break",
  }
}

const fn group_kind_tone(kind: SeqGroupKind) -> Tone {
  match kind {
    SeqGroupKind::Loop => Tone::Blue,
    SeqGroupKind::Alt => Tone::Purple,
    SeqGroupKind::Opt => Tone::Teal,
    SeqGroupKind::Par => Tone::Green,
    SeqGroupKind::Critical => Tone::Amber,
    SeqGroupKind::Break => Tone::Red,
  }
}

fn build_lint_scene(
  canvas_width: u32,
  canvas_height: u32,
  origin_shift_x: f64,
  origin_shift_y: f64,
  participants: &[PlacedParticipant<'_>],
  acc: &LayoutAcc,
) -> LintScene {
  let mut nodes = Vec::new();
  for p in participants {
    nodes.push(LintNode {
      id: p.participant.id.clone(),
      rect: p.top_rect,
      is_container: false,
      encloses: vec![],
    });
    nodes.push(LintNode {
      id: format!("{}_footer", p.participant.id),
      rect: p.bot_rect,
      is_container: false,
      encloses: vec![],
    });
  }
  for (i, n) in acc.notes.iter().enumerate() {
    nodes.push(LintNode {
      id: format!("note_{}", i + 1),
      rect: n.rect,
      is_container: false,
      encloses: vec![],
    });
  }

  let labels: Vec<LintLabel> = acc
    .messages
    .iter()
    .map(|m| LintLabel {
      target_id: m.key.clone(),
      rect: m.label_rect,
    })
    .collect();

  LintScene {
    canvas_width,
    canvas_height,
    origin_shift_x,
    origin_shift_y,
    text_checks: acc.text_checks.clone(),
    nodes,
    edges: vec![],
    labels,
    groups: vec![],
  }
}

#[allow(clippy::too_many_arguments)]
fn emit_sequence_svg(
  doc: &Document,
  width: u32,
  height: u32,
  padding: f64,
  lifeline_start_y: f64,
  lifeline_end_y: f64,
  participants: &[PlacedParticipant<'_>],
  acc: &LayoutAcc,
  theme: &ResolvedTheme,
  text_engine: &mut TextEngine,
  mode: TextRenderMode,
) -> String {
  let mut canvas = SvgCanvas::new(
    width,
    height,
    &doc.effective_caption(),
    &doc.effective_alt(),
    DiagramKind::Sequence,
    theme,
    mode,
  );
  let _ = canvas.render_header(&doc.meta, padding, theme, text_engine, mode);

  // 1. Combined fragment frames (outermost depth first so nested groups layer cleanly).
  let mut group_order: Vec<usize> = (0..acc.groups.len()).collect();
  group_order.sort_by_key(|&i| acc.groups[i].depth);
  let tab_style = TextStyle::sans(
    theme.typography.badge_size + 0.5,
    theme.typography.badge_line_height,
    FontWeight::Bold,
  );

  canvas.push_raw("  <g class=\"seq-groups\">\n");
  for &gi in &group_order {
    let g = &acc.groups[gi];
    let pal = theme.tone(g.tone);
    let r = g.rect;
    let tab_h = 22.0;
    let tab_cut = 8.0;
    let bg_opacity = if g.depth == 0 { 0.48 } else { 0.62 };

    canvas.push_raw(&format!(
      r#"    <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="8" fill="{lane_bg}" fill-opacity="{bg_opacity:.2}" stroke="{border}" stroke-width="1.3"/>
    <polygon points="{x:.1},{y:.1} {tx1:.1},{y:.1} {tx1:.1},{ty_cut:.1} {tx_cut:.1},{ty1:.1} {x:.1},{ty1:.1}" fill="{badge_bg}"/>
"#,
      x = r.x,
      y = r.y,
      w = r.w,
      h = r.h,
      lane_bg = pal.lane_bg,
      border = pal.border,
      tx1 = r.x + g.tab_w,
      ty_cut = r.y + tab_h - tab_cut,
      tx_cut = r.x + g.tab_w - tab_cut,
      ty1 = r.y + tab_h,
      badge_bg = pal.badge_bg,
    ));

    let tab_shaped = text_engine.shape(g.tab_text, tab_style, None);
    let tab_ty = r.y + (tab_h - f64::from(tab_shaped.total_height)) * 0.5;
    canvas.push_raw(&tab_shaped.render_svg_text(
      (r.x + 2.0) as f32,
      tab_ty as f32,
      (g.tab_w - 6.0) as f32,
      TextAlign::Center,
      &pal.badge_ink,
      mode,
    ));

    // Start guard & else branch labels to the right of the leftmost lifeline + activation bar
    // so vertical activation bars never slice through fragment condition text.
    let guard_x = (r.x + g.tab_w + 10.0).max(g.min_lifeline_x + 16.0);
    let lbl_y = r.y + (tab_h - f64::from(g.label_shaped.total_height)) * 0.5 + 1.0;
    canvas.push_raw(&g.label_shaped.render_svg_text(
      guard_x as f32,
      lbl_y as f32,
      (r.right() - guard_x - 10.0).max(40.0) as f32,
      TextAlign::Left,
      &pal.ink,
      mode,
    ));

    for (div_y, b_shaped) in &g.else_dividers {
      canvas.push_raw(&format!(
        r#"    <line x1="{:.1}" y1="{div_y:.1}" x2="{:.1}" y2="{div_y:.1}" stroke="{}" stroke-width="1.2" stroke-dasharray="6 4"/>"#,
        r.x + 1.0,
        r.right() - 1.0,
        pal.border
      ));
      canvas.push_raw("\n");
      let else_x = (r.x + 12.0).max(g.min_lifeline_x + 16.0);
      canvas.push_raw(&b_shaped.render_svg_text(
        else_x as f32,
        (*div_y + 5.0) as f32,
        (r.right() - else_x - 10.0).max(40.0) as f32,
        TextAlign::Left,
        &pal.ink,
        mode,
      ));
    }
    let _ = g.kind;
  }
  canvas.push_raw("  </g>\n");

  // 2. Vertical dashed lifelines.
  canvas.push_raw("  <g class=\"seq-lifelines\">\n");
  for p in participants {
    let pid_esc = xml_escape(&p.participant.id);
    canvas.push_raw(&format!(
      r#"    <line data-seq-lifeline="{pid_esc}" x1="{:.1}" y1="{lifeline_start_y:.1}" x2="{:.1}" y2="{lifeline_end_y:.1}" stroke="{}" stroke-width="1.5" stroke-dasharray="5 5"/>"#,
      p.center_x, p.center_x, theme.border
    ));
    canvas.push_raw("\n");
  }
  canvas.push_raw("  </g>\n");

  // 3. Activation bars (sorted by nesting depth).
  let mut act_order: Vec<usize> = (0..acc.activations.len()).collect();
  act_order.sort_by_key(|&i| acc.activations[i].depth);
  canvas.push_raw("  <g class=\"seq-activations\">\n");
  for &ai in &act_order {
    let act = &acc.activations[ai];
    let pal = theme.tone(act.tone);
    let pid_esc = xml_escape(&participants[act.participant_idx].participant.id);
    let cx = participants[act.participant_idx].center_x + (act.depth as f64) * 4.0;
    let h = (act.y_end - act.y_start).max(16.0);
    canvas.push_raw(&format!(
      r#"    <rect data-seq-activation="{pid_esc}" x="{:.1}" y="{:.1}" width="{ACTIVATION_W:.1}" height="{h:.1}" rx="3" fill="{}" stroke="{}" stroke-width="1.3"/>"#,
      cx - ACTIVATION_W * 0.5,
      act.y_start,
      pal.fill,
      pal.accent
    ));
    canvas.push_raw("\n");
  }
  canvas.push_raw("  </g>\n");

  // 4. Phase dividers.
  if !acc.dividers.is_empty() {
    let x_left = padding;
    let x_right = f64::from(width) - padding;
    canvas.push_raw("  <g class=\"seq-dividers\">\n");
    for d in &acc.dividers {
      canvas.push_raw(&format!(
        r#"    <line x1="{x_left:.1}" y1="{:.1}" x2="{x_right:.1}" y2="{:.1}" stroke="{}" stroke-width="1"/>
    <line x1="{x_left:.1}" y1="{:.1}" x2="{x_right:.1}" y2="{:.1}" stroke="{}" stroke-width="1"/>
    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="12" fill="{}" stroke="{}" stroke-width="1.2"/>
"#,
        d.y - 2.0,
        d.y - 2.0,
        theme.border,
        d.y + 2.0,
        d.y + 2.0,
        theme.border_subtle,
        d.pill_rect.x,
        d.pill_rect.y,
        d.pill_rect.w,
        d.pill_rect.h,
        theme.surface_elevated,
        theme.border,
      ));
      let ty = d.pill_rect.y + (d.pill_rect.h - f64::from(d.label_shaped.total_height)) * 0.5;
      canvas.push_raw(&d.label_shaped.render_svg_text(
        d.pill_rect.x as f32,
        ty as f32,
        d.pill_rect.w as f32,
        TextAlign::Center,
        &theme.ink,
        mode,
      ));
    }
    canvas.push_raw("  </g>\n");
  }

  // 5. Messages, arrowheads, autonumber badges, and pill labels.
  let badge_style = TextStyle::sans(
    theme.typography.badge_size,
    theme.typography.badge_line_height,
    FontWeight::Bold,
  );
  canvas.push_raw("  <g class=\"seq-messages\">\n");
  for msg in &acc.messages {
    let base_kind = match msg.kind {
      MessageKind::Sync => EdgeKind::Normal,
      MessageKind::Async => EdgeKind::Normal,
      MessageKind::Return => EdgeKind::Dashed,
      MessageKind::Error => EdgeKind::Error,
    };
    let custom_paint = if msg.tone.is_some() || msg.color.is_some() {
      Some(resolve_edge_paint(
        base_kind,
        msg.tone,
        msg.color.as_deref(),
        theme,
      ))
    } else {
      None
    };

    let (stroke, pill_bg, pill_border, pill_ink, badge_bg, badge_ink) =
      if let Some(cp) = &custom_paint {
        (
          cp.stroke.as_str(),
          cp.pill_bg.as_str(),
          cp.pill_border.as_str(),
          cp.pill_ink.as_str(),
          cp.badge_bg.as_str(),
          cp.badge_ink.as_str(),
        )
      } else {
        match msg.kind {
          MessageKind::Sync => {
            let p = theme.tone(Tone::Blue);
            (
              p.accent.as_str(),
              theme.surface.as_str(),
              theme.border_subtle.as_str(),
              theme.ink.as_str(),
              p.badge_bg.as_str(),
              p.badge_ink.as_str(),
            )
          }
          MessageKind::Async => {
            let p = theme.tone(Tone::Teal);
            (
              p.accent.as_str(),
              theme.surface.as_str(),
              p.border.as_str(),
              theme.ink.as_str(),
              p.badge_bg.as_str(),
              p.badge_ink.as_str(),
            )
          }
          MessageKind::Return => {
            let es = theme.edge(EdgeKind::Dashed);
            (
              es.stroke.as_str(),
              es.pill_bg.as_str(),
              es.pill_border.as_str(),
              es.pill_ink.as_str(),
              es.badge_bg.as_str(),
              es.badge_ink.as_str(),
            )
          }
          MessageKind::Error => {
            let es = theme.edge(EdgeKind::Error);
            (
              es.stroke.as_str(),
              es.pill_bg.as_str(),
              es.pill_border.as_str(),
              es.pill_ink.as_str(),
              es.badge_bg.as_str(),
              es.badge_ink.as_str(),
            )
          }
        }
      };

    let (stroke_width, dash_opt) = match msg.line_style_override {
      Some(EdgeLineStyle::Solid) => (1.8_f32, None),
      Some(EdgeLineStyle::Dashed) => (1.8_f32, Some("6 4")),
      Some(EdgeLineStyle::Dotted) => (2.0_f32, Some("2 4")),
      Some(EdgeLineStyle::Thick) => (2.8_f32, None),
      None => match msg.kind {
        MessageKind::Return => (1.8_f32, Some("6 4")),
        MessageKind::Error => (1.8_f32, Some("5 3")),
        MessageKind::Sync | MessageKind::Async => (1.8_f32, None),
      },
    };
    let is_dashed = dash_opt.is_some();
    let dash = dash_opt
      .map(|d| format!(r#" stroke-dasharray="{d}""#))
      .unwrap_or_default();

    let default_end = match msg.kind {
      MessageKind::Sync | MessageKind::Return => EdgeMarker::Arrow,
      MessageKind::Async => EdgeMarker::OpenArrow,
      MessageKind::Error => EdgeMarker::Cross,
    };
    let eff_start = msg.start_marker_override.unwrap_or(EdgeMarker::None);
    let eff_end = msg.end_marker_override.unwrap_or(default_end);
    let start_marker_attr = marker_template_for_edge(eff_start, base_kind)
      .map(|tmpl| canvas.ensure_colored_marker(tmpl, stroke, &theme.bg, custom_paint.is_some()))
      .map(|id| format!(r#" marker-start="url(#{id})""#))
      .unwrap_or_default();
    let end_marker_attr = marker_template_for_edge(eff_end, base_kind)
      .map(|tmpl| canvas.ensure_colored_marker(tmpl, stroke, &theme.bg, custom_paint.is_some()))
      .map(|id| format!(r#" marker-end="url(#{id})""#))
      .unwrap_or_default();

    let key_esc = xml_escape(&msg.key);
    let from_esc = xml_escape(&msg.from_id);
    let to_esc = xml_escape(&msg.to_id);
    let flow_attr = msg.flow.flow_attr();
    let explicit_attr = msg.flow.explicit_attr();

    if msg.is_self {
      let x0 = msg.x_start;
      let y0 = msg.y;
      let x_out = x0 + SELF_LOOP_W;
      let y1 = y0 + SELF_LOOP_H;
      let r = 6.0;
      let d = format!(
        "M {x0:.1} {y0:.1} L {:.1} {y0:.1} Q {x_out:.1} {y0:.1} {x_out:.1} {:.1} L {x_out:.1} {:.1} Q {x_out:.1} {y1:.1} {:.1} {y1:.1} L {x0:.1} {y1:.1}",
        x_out - r,
        y0 + r,
        y1 - r,
        x_out - r,
      );
      canvas.push_raw(&format!(
        r#"    <path class="specdraw-edge" data-edge="{key_esc}" data-from="{from_esc}" data-to="{to_esc}" data-dashed="{is_dashed}" data-flow="{flow_attr}" data-flow-explicit="{explicit_attr}" d="{d}" fill="none" stroke="{stroke}" stroke-width="{stroke_width:.1}" stroke-linecap="round"{dash}{start_marker_attr}{end_marker_attr}/>"#
      ));
      canvas.push_raw("\n");
      if mode == TextRenderMode::BrowserClean {
        if !is_dashed {
          canvas.push_raw(&format!(
            r#"    <path class="specdraw-pulse" data-edge-pulse="{key_esc}" data-from="{from_esc}" data-to="{to_esc}" data-flow="{flow_attr}" data-flow-explicit="{explicit_attr}" d="{d}" fill="none" stroke="{stroke}" stroke-width="{:.1}" stroke-linecap="round" stroke-dasharray="14 42"/>"#,
            stroke_width + 0.8
          ));
          canvas.push_raw("\n");
        }
        canvas.push_raw(&format!(
          r#"    <path class="specdraw-edge-hit" data-edge="{key_esc}" data-from="{from_esc}" data-to="{to_esc}" d="{d}" fill="none" stroke="transparent" stroke-width="12" pointer-events="stroke"/>"#
        ));
        canvas.push_raw("\n");
      }
    } else {
      let d = format!(
        "M {:.1} {:.1} L {:.1} {:.1}",
        msg.x_start, msg.y, msg.x_end, msg.y
      );
      canvas.push_raw(&format!(
        r#"    <path class="specdraw-edge" data-edge="{key_esc}" data-seq-msg="true" data-from="{from_esc}" data-to="{to_esc}" data-dashed="{is_dashed}" data-flow="{flow_attr}" data-flow-explicit="{explicit_attr}" d="{d}" fill="none" stroke="{stroke}" stroke-width="{stroke_width:.1}" stroke-linecap="round"{dash}{start_marker_attr}{end_marker_attr}/>"#
      ));
      canvas.push_raw("\n");
      if mode == TextRenderMode::BrowserClean {
        if !is_dashed {
          canvas.push_raw(&format!(
            r#"    <path class="specdraw-pulse" data-edge-pulse="{key_esc}" data-seq-msg="true" data-from="{from_esc}" data-to="{to_esc}" data-flow="{flow_attr}" data-flow-explicit="{explicit_attr}" d="{d}" fill="none" stroke="{stroke}" stroke-width="{:.1}" stroke-linecap="round" stroke-dasharray="14 42"/>"#,
            stroke_width + 0.8
          ));
          canvas.push_raw("\n");
        }
        canvas.push_raw(&format!(
          r#"    <path class="specdraw-edge-hit" data-edge="{key_esc}" data-seq-msg="true" data-from="{from_esc}" data-to="{to_esc}" d="{d}" fill="none" stroke="transparent" stroke-width="12" pointer-events="stroke"/>"#
        ));
        canvas.push_raw("\n");
      }
    }

    // Crisp message pill label with optional autonumber badge.
    let lr = msg.label_rect;
    let rx = (lr.h * 0.5).min(10.0);
    canvas.push_raw(&format!(
      r#"    <g data-edge-label="{key_esc}" data-edge="{key_esc}" data-from="{from_esc}" data-to="{to_esc}" data-label-cx="{:.1}" data-label-cy="{:.1}">"#,
      lr.center_x(),
      lr.center_y(),
    ));
    canvas.push_raw("\n");
    canvas.push_raw(&format!(
      r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{rx:.1}" fill="{pill_bg}" stroke="{pill_border}" stroke-width="1"/>"#,
      lr.x, lr.y, lr.w, lr.h
    ));
    canvas.push_raw("\n");

    let text_shift = if let Some(n) = msg.number {
      let cx = lr.x + 11.0;
      let cy = lr.center_y();
      canvas.push_raw(&format!(
        r#"      <circle cx="{cx:.1}" cy="{cy:.1}" r="8.0" fill="{badge_bg}"/>"#
      ));
      canvas.push_raw("\n");
      let n_str = n.to_string();
      let n_shaped = text_engine.shape(&n_str, badge_style, None);
      let n_top = cy - f64::from(n_shaped.total_height) * 0.5;
      canvas.push_raw(&n_shaped.render_svg_text(
        (cx - 8.0) as f32,
        n_top as f32,
        16.0,
        TextAlign::Center,
        badge_ink,
        mode,
      ));
      22.0
    } else {
      0.0
    };

    let ty = lr.y + (lr.h - f64::from(msg.label_shaped.total_height)) * 0.5;
    canvas.push_raw(&msg.label_shaped.render_svg_text(
      (lr.x + text_shift) as f32,
      ty as f32,
      (lr.w - text_shift).max(16.0) as f32,
      TextAlign::Center,
      pill_ink,
      mode,
    ));
    canvas.push_raw("    </g>\n");
    let _ = (msg.from_idx, msg.to_idx);
  }
  canvas.push_raw("  </g>\n");

  // 6. Folded-corner editorial notes.
  if !acc.notes.is_empty() {
    let note_pal = theme.tone(Tone::Amber);
    let note_shadow = theme.card_shadow_attr();
    canvas.push_raw("  <g class=\"seq-notes\">\n");
    for note in &acc.notes {
      let r = note.rect;
      let fold = 11.0;
      canvas.push_raw(&format!(
        r#"    <polygon points="{x:.1},{y:.1} {fx:.1},{y:.1} {rgt:.1},{fy:.1} {rgt:.1},{bot:.1} {x:.1},{bot:.1}" fill="{fill}" stroke="{border}" stroke-width="1.2"{note_shadow}/>
    <polyline points="{fx:.1},{y:.1} {fx:.1},{fy:.1} {rgt:.1},{fy:.1}" fill="{hdr}" stroke="{border}" stroke-width="1.1"/>
"#,
        x = r.x,
        y = r.y,
        fx = r.right() - fold,
        rgt = r.right(),
        fy = r.y + fold,
        bot = r.bottom(),
        fill = note_pal.fill,
        hdr = note_pal.header_bg,
        border = note_pal.border,
      ));
      let ty = r.y + (r.h - f64::from(note.text_shaped.total_height)) * 0.5;
      canvas.push_raw(&note.text_shaped.render_svg_text(
        (r.x + NOTE_PAD_X) as f32,
        ty as f32,
        (r.w - NOTE_PAD_X * 2.0 - 4.0).max(20.0) as f32,
        TextAlign::Center,
        &note_pal.ink,
        mode,
      ));
    }
    canvas.push_raw("  </g>\n");
  }

  // 7. Participant header & footer cards.
  canvas.push_raw("  <g class=\"seq-participants\">\n");
  for p in participants {
    render_participant_box(&mut canvas, p, p.top_rect, false, theme, mode);
    render_participant_box(&mut canvas, p, p.bot_rect, true, theme, mode);
  }
  canvas.push_raw("  </g>\n");

  canvas.finish()
}

fn render_participant_box(
  canvas: &mut SvgCanvas,
  p: &PlacedParticipant<'_>,
  r: Rect,
  is_footer: bool,
  theme: &ResolvedTheme,
  mode: TextRenderMode,
) {
  let pal = theme.tone(p.tone);
  let id_attr = xml_escape(&p.participant.id);
  let dash_attr = if p.participant.kind == ParticipantKind::External {
    r#" stroke-dasharray="6 4""#
  } else {
    ""
  };
  let shadow = if is_footer {
    ""
  } else {
    theme.card_shadow_attr()
  };

  canvas.push_raw(&format!(
    r#"    <g data-node="{id_attr}{}">"#,
    if is_footer { "_footer" } else { "" }
  ));
  canvas.push_raw("\n");

  match p.participant.kind {
    ParticipantKind::Database => {
      let ry = 6.0;
      let rx = r.w * 0.5;
      let cx = r.center_x();
      let top_y = r.y + ry;
      let bot_y = r.bottom() - ry;
      canvas.push_raw(&format!(
        r#"      <path d="M {x:.1} {top_y:.1} A {rx:.1} {ry:.1} 0 0 1 {rgt:.1} {top_y:.1} L {rgt:.1} {bot_y:.1} A {rx:.1} {ry:.1} 0 0 1 {x:.1} {bot_y:.1} Z" fill="{}" stroke="{}" stroke-width="1.5"{shadow}/>
      <ellipse cx="{cx:.1}" cy="{top_y:.1}" rx="{rx:.1}" ry="{ry:.1}" fill="{}" stroke="{}" stroke-width="1.5"/>
"#,
        pal.fill,
        pal.accent,
        pal.header_bg,
        pal.accent,
        x = r.x,
        rgt = r.right(),
      ));
    }
    _ => {
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="10" fill="{}" stroke="{}" stroke-width="1.5"{dash_attr}{shadow}/>"#,
        r.x, r.y, r.w, r.h, pal.fill, pal.accent
      ));
      canvas.push_raw("\n");
      if !is_footer {
        canvas.push_raw(&format!(
          r#"      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="3.5" rx="1.75" fill="{}"/>"#,
          r.x + 12.0,
          r.y + 0.8,
          (r.w - 24.0).max(16.0),
          pal.accent
        ));
        canvas.push_raw("\n");
      }
      if p.participant.kind == ParticipantKind::Actor && !is_footer {
        // Minimal editorial user silhouette badge on the left.
        let ax = r.x + 18.0;
        let ay = r.center_y();
        canvas.push_raw(&format!(
          r#"      <circle cx="{ax:.1}" cy="{:.1}" r="4.2" fill="none" stroke="{}" stroke-width="1.6"/>
      <path d="M {:.1} {:.1} a 6.5 5.5 0 0 1 13.0 0" fill="none" stroke="{}" stroke-width="1.6" stroke-linecap="round"/>
"#,
          ay - 4.5,
          pal.accent,
          ax - 6.5,
          ay + 7.5,
          pal.accent,
        ));
      }
      if p.participant.kind == ParticipantKind::Queue {
        for i in 1..=2 {
          let sx = r.right() - (i as f64) * 6.5;
          canvas.push_raw(&format!(
            r#"      <line x1="{sx:.1}" y1="{:.1}" x2="{sx:.1}" y2="{:.1}" stroke="{}" stroke-width="1.2" opacity="0.55"/>"#,
            r.y + 8.0,
            r.bottom() - 8.0,
            pal.accent
          ));
          canvas.push_raw("\n");
        }
      }
    }
  }

  let left_pad = if p.participant.kind == ParticipantKind::Actor && !is_footer {
    24.0
  } else {
    PARTICIPANT_PAD_X
  };
  let text_x = r.x + left_pad;
  let text_w = (r.w - left_pad - PARTICIPANT_PAD_X).max(40.0);
  let title_h = f64::from(p.title_shaped.total_height);

  if is_footer || p.sub_shaped.is_none() {
    let start_y = r.y + (r.h - title_h) * 0.5;
    canvas.push_raw(&p.title_shaped.render_svg_text(
      text_x as f32,
      start_y as f32,
      text_w as f32,
      TextAlign::Center,
      &pal.ink,
      mode,
    ));
  } else {
    let sub_h = p
      .sub_shaped
      .as_ref()
      .map_or(0.0, |s| 3.0 + f64::from(s.total_height));
    let start_y = r.y + (r.h - (title_h + sub_h)) * 0.5 + 2.0;
    canvas.push_raw(&p.title_shaped.render_svg_text(
      text_x as f32,
      start_y as f32,
      text_w as f32,
      TextAlign::Center,
      &pal.ink,
      mode,
    ));
    if let Some(sub) = &p.sub_shaped {
      canvas.push_raw(&sub.render_svg_text(
        text_x as f32,
        (start_y + title_h + 3.0) as f32,
        text_w as f32,
        TextAlign::Center,
        &theme.ink_secondary,
        mode,
      ));
    }
  }

  canvas.push_raw("    </g>\n");
}

#[cfg(all(test, feature = "bundled-fonts"))]
mod tests {
  use crate::ir::{Document, ThemePreset};
  use crate::render::Engine;

  const FIXTURE_SEQUENCE: &str =
    include_str!("../../../../fixtures/sequence-self-heal.specdraw.yaml");

  #[test]
  fn sequence_golden_fixture_renders_cleanly_in_light_and_dark() {
    let mut engine = Engine::bundled();
    let doc = Document::from_yaml(FIXTURE_SEQUENCE).expect("parse sequence golden fixture");

    let rendered = engine.render(&doc).expect("render sequence light");
    assert!(
      rendered.report.ok,
      "sequence golden fixture must pass all lint gates, got: {:?}",
      rendered.report.diagnostics
    );
    assert_eq!(rendered.report.error_count, 0);
    assert!(!rendered.svg.contains("<foreignObject"));
    assert!(rendered.svg.contains("seq-groups"));
    assert!(rendered.svg.contains("seq-activations"));
    assert!(rendered.svg.contains("seq-notes"));
    assert!(rendered.svg.contains("seq-dividers"));

    let mut dark = doc.clone();
    dark.theme.preset = ThemePreset::EditorialDark;
    let dark_rendered = engine.render(&dark).expect("render sequence dark");
    assert!(dark_rendered.report.ok);
  }
}
