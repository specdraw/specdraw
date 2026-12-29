//! Diagram 8: C4 Software Architecture Model (`kind: "c4"`).
//!
//! Renders Simon Brown's C4 Context / Container / Component diagrams with
//! semantic architectural silhouettes (Person, External System, System,
//! Container, Component, Database cylinder, Queue broker), technology tags,
//! dashed system/enterprise/container boundaries, and protocol-labeled
//! orthogonal relations on top of the shared `dagre` + 8px A* routing kernel.

use std::collections::HashMap;

use crate::geometry::{Rect, snap_to_grid};
use crate::ir::{
  C4BoundaryKind, C4Diagram, C4Element, C4ElementKind, DiagramKind, Document, ResolvedOverrides,
  Tone,
};
use crate::layout::layered::{
  LayeredConfig, LayeredEdgeInput, LayeredGroupInput, LayeredLayout, LayeredNodeInput,
  build_layered_lint_scene, solve_layered_layout,
};
use crate::lint::{LintScene, TextBoxCheck};
use crate::render::RenderTarget;
use crate::render::icons;
use crate::render::svg::{EdgeFlowState, EdgeVisual, SvgCanvas};
use crate::text::{
  FontWeight, ShapedText, TextAlign, TextEngine, TextRenderMode, TextStyle, xml_escape,
};
use crate::theme::ResolvedTheme;

const CARD_PAD_X: f64 = 16.0;
const CARD_PAD_Y: f64 = 12.0;
const MIN_CARD_W: f64 = 192.0;
const MAX_BODY_W: f64 = 224.0;
const PERSON_ICON_H: f64 = 26.0;
const C4_TECH_ICON_EXTRA_H: f64 = 34.0;
const DB_CAP_RY: f64 = 10.0;
const QUEUE_RIM_W: f64 = 14.0;

struct MeasuredElement<'a> {
  el: &'a C4Element,
  tone: Tone,
  tag_shaped: ShapedText,
  name_shaped: ShapedText,
  desc_shaped: Option<ShapedText>,
  top_inset: f64,
  bottom_inset: f64,
  right_inset: f64,
  content_h: f64,
}

/// Layouts, routes, and renders a C4 diagram in `BrowserClean` and `UsvgExact` modes.
pub fn render_c4(
  doc: &Document,
  c4: &C4Diagram,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
  custom_icons: &icons::CustomIconRegistry,
  target: RenderTarget,
) -> (String, String, LintScene) {
  let padding = f64::from(doc.canvas.padding);

  let name_style = TextStyle::sans(
    theme.typography.node_title_size,
    theme.typography.node_title_line_height,
    FontWeight::Bold,
  );
  let tag_style = TextStyle::mono(
    theme.typography.badge_size,
    theme.typography.badge_line_height,
    FontWeight::Regular,
  );
  let desc_style = TextStyle::sans(
    theme.typography.node_subtitle_size,
    theme.typography.node_subtitle_line_height,
    FontWeight::Regular,
  );

  let boundary_tones: HashMap<&str, Tone> = c4
    .boundaries
    .iter()
    .map(|b| (b.id.as_str(), b.tone.unwrap_or(Tone::Slate)))
    .collect();

  // 1. Measure every C4 element card with `cosmic-text`.
  let mut measured: Vec<MeasuredElement<'_>> = Vec::with_capacity(c4.elements.len());
  let mut node_inputs: Vec<LayeredNodeInput> = Vec::with_capacity(c4.elements.len());

  for el in &c4.elements {
    let tone = overrides
      .nodes
      .get(&el.id)
      .and_then(|o| o.tone)
      .or(el.tone)
      .or_else(|| element_default_tone(el))
      .or_else(|| {
        el.boundary
          .as_deref()
          .and_then(|bid| boundary_tones.get(bid).copied())
      })
      .unwrap_or(Tone::Blue);

    let right_inset = if el.kind == C4ElementKind::Queue {
      QUEUE_RIM_W
    } else {
      0.0
    };
    let has_icon = el
      .icon
      .as_deref()
      .and_then(|id| icons::resolve_icon(id, custom_icons))
      .is_some();
    let icon_extra = if has_icon { C4_TECH_ICON_EXTRA_H } else { 0.0 };
    let top_inset = match el.kind {
      C4ElementKind::Person | C4ElementKind::ExternalPerson => CARD_PAD_Y + PERSON_ICON_H + 4.0,
      C4ElementKind::Database => DB_CAP_RY * 2.0 + 10.0 + icon_extra,
      C4ElementKind::System | C4ElementKind::ExternalSystem => CARD_PAD_Y + 4.0 + icon_extra,
      C4ElementKind::Container | C4ElementKind::Component | C4ElementKind::Queue => {
        CARD_PAD_Y + 2.0 + icon_extra
      }
    };
    let bottom_inset = match el.kind {
      C4ElementKind::Database => DB_CAP_RY + 10.0,
      _ => CARD_PAD_Y,
    };

    let explicit_w = overrides.nodes.get(&el.id).and_then(|o| o.width);
    let max_text_w = explicit_w
      .map(|w| (w - CARD_PAD_X * 2.0 - right_inset).max(112.0))
      .unwrap_or(MAX_BODY_W) as f32;

    let name_shaped = text_engine.shape_balanced(&el.name, name_style, Some(max_text_w));
    let tag_text = el.formatted_tag();
    let tag_shaped = text_engine.shape(&tag_text, tag_style, Some(max_text_w));
    let desc_shaped = el
      .description
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(|d| text_engine.shape_balanced(d, desc_style, Some(max_text_w)));

    let mut max_line_w =
      f64::from(name_shaped.max_line_width).max(f64::from(tag_shaped.max_line_width));
    if let Some(desc) = &desc_shaped {
      max_line_w = max_line_w.max(f64::from(desc.max_line_width));
    }

    let mut content_h =
      f64::from(name_shaped.total_height) + 3.0 + f64::from(tag_shaped.total_height);
    if let Some(desc) = &desc_shaped {
      content_h += 8.0 + f64::from(desc.total_height);
    }

    let width = snap_to_grid(
      explicit_w
        .unwrap_or(max_line_w + CARD_PAD_X * 2.0 + right_inset)
        .max(MIN_CARD_W),
    );
    let height = snap_to_grid((top_inset + content_h + bottom_inset).max(72.0));

    node_inputs.push(LayeredNodeInput {
      id: el.id.clone(),
      width,
      height,
      group: el.boundary.clone(),
      label: el.name.clone(),
    });
    measured.push(MeasuredElement {
      el,
      tone,
      tag_shaped,
      name_shaped,
      desc_shaped,
      top_inset,
      bottom_inset,
      right_inset,
      content_h,
    });
  }

  let group_inputs: Vec<LayeredGroupInput> = c4
    .boundaries
    .iter()
    .map(|b| LayeredGroupInput {
      id: b.id.clone(),
      title: format_boundary_title(&b.title, b.kind),
      parent: b.parent.clone(),
      tone: b.tone.unwrap_or(Tone::Slate),
    })
    .collect();

  let formatted_labels: Vec<Option<String>> =
    c4.relations.iter().map(|r| r.formatted_label()).collect();

  let edge_inputs: Vec<LayeredEdgeInput> = c4
    .relations
    .iter()
    .enumerate()
    .map(|(i, rel)| LayeredEdgeInput {
      explicit_id: rel.id.clone(),
      from: rel.from.clone(),
      to: rel.to.clone(),
      label: formatted_labels[i].clone(),
      kind: rel.kind,
      from_side: rel.from_side,
      to_side: rel.to_side,
      corridor: rel.corridor,
    })
    .collect();

  let layout = solve_layered_layout(
    doc,
    c4.direction,
    &group_inputs,
    &node_inputs,
    &edge_inputs,
    LayeredConfig {
      nodesep: 72.0,
      ranksep: 88.0,
      edgesep: 32.0,
      group_header_h: 32.0,
      full_width_header: false,
    },
    theme,
    overrides,
    text_engine,
  );

  // Build text-overflow checks for Lint Gate 1.
  let mut text_checks = Vec::with_capacity(measured.len());
  for me in &measured {
    if let Some(&rect) = layout.node_rects.get(&me.el.id) {
      let avail_w = (rect.w - CARD_PAD_X * 2.0 - me.right_inset).max(20.0);
      let avail_h = (rect.h - me.top_inset - me.bottom_inset).max(20.0);
      let mut max_line =
        f64::from(me.name_shaped.max_line_width).max(f64::from(me.tag_shaped.max_line_width));
      if let Some(desc) = &me.desc_shaped {
        max_line = max_line.max(f64::from(desc.max_line_width));
      }
      text_checks.push(TextBoxCheck {
        target_id: me.el.id.clone(),
        role: "c4 element",
        measured_w: max_line as f32,
        measured_h: me.content_h as f32,
        avail_w: (avail_w + 4.0) as f32,
        avail_h: (avail_h + 4.0) as f32,
      });
    }
  }

  let node_order: Vec<String> = c4.elements.iter().map(|e| e.id.clone()).collect();
  let scene = build_layered_lint_scene(&layout, &node_order, text_checks);

  let svg_browser = if target.wants_browser() {
    render_c4_svg(
      doc,
      c4,
      &measured,
      &formatted_labels,
      &layout,
      padding,
      theme,
      overrides,
      text_engine,
      custom_icons,
      TextRenderMode::BrowserClean,
    )
  } else {
    String::new()
  };
  let svg_usvg = if target.wants_usvg() {
    render_c4_svg(
      doc,
      c4,
      &measured,
      &formatted_labels,
      &layout,
      padding,
      theme,
      overrides,
      text_engine,
      custom_icons,
      TextRenderMode::UsvgExact,
    )
  } else {
    String::new()
  };

  (svg_browser, svg_usvg, scene)
}

#[allow(clippy::too_many_arguments)]
fn render_c4_svg(
  doc: &Document,
  c4: &C4Diagram,
  measured: &[MeasuredElement<'_>],
  formatted_labels: &[Option<String>],
  layout: &LayeredLayout,
  padding: f64,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
  custom_icons: &icons::CustomIconRegistry,
  mode: TextRenderMode,
) -> String {
  let mut canvas = SvgCanvas::new(
    layout.canvas_w,
    layout.canvas_h,
    &doc.meta.title,
    &doc.effective_alt(),
    DiagramKind::C4,
    theme,
    mode,
  );
  let _ = canvas.render_header(&doc.meta, padding, theme, text_engine, mode);

  // 1. Dashed C4 system / enterprise / container boundaries.
  if !layout.groups.is_empty() {
    canvas.push_raw("  <g class=\"c4-boundaries\">\n");
    for gr in &layout.groups {
      let pal = theme.tone(gr.tone);
      let badge_w = (f64::from(gr.title_shaped.max_line_width) + 24.0)
        .max(108.0)
        .min((gr.rect.w - 24.0).max(60.0));
      let badge_h = 24.0;
      let bx = gr.rect.x + 12.0;
      let by = gr.rect.y + 6.0;
      canvas.push_raw(&format!(
        r#"    <g data-group="{id}">
      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="12" fill="{lbg}" stroke="{bd}" stroke-width="1.4" stroke-dasharray="7 4"/>
      <rect x="{bx:.1}" y="{by:.1}" width="{bw:.1}" height="{bh:.1}" rx="6" fill="{hbg}" stroke="{bd}" stroke-width="1.0"/>
"#,
        id = xml_escape(&gr.id),
        x = gr.rect.x,
        y = gr.rect.y,
        w = gr.rect.w,
        h = gr.rect.h,
        bx = bx,
        by = by,
        bw = badge_w,
        bh = badge_h,
        lbg = pal.lane_bg,
        hbg = pal.header_bg,
        bd = pal.border,
      ));
      let ty = by + (badge_h - f64::from(gr.title_shaped.total_height)) * 0.5;
      canvas.push_raw(&gr.title_shaped.render_svg_text(
        (bx + 12.0) as f32,
        ty as f32,
        (badge_w - 20.0) as f32,
        TextAlign::Left,
        &pal.ink,
        mode,
      ));
      canvas.push_raw("    </g>\n");
    }
    canvas.push_raw("  </g>\n");
  }

  // 2. C4 architectural element cards & silhouettes.
  canvas.push_raw("  <g class=\"c4-elements\">\n");
  for me in measured {
    let Some(&rect) = layout.node_rects.get(&me.el.id) else {
      continue;
    };
    let pal = theme.tone(me.tone);
    render_c4_element(&mut canvas, me, rect, pal, theme, custom_icons, mode);
  }
  canvas.push_raw("  </g>\n");

  // 3. Protocol-labeled C4 relationships via unified orthogonal edge renderer.
  let visuals: Vec<EdgeVisual<'_>> = c4
    .relations
    .iter()
    .enumerate()
    .map(|(i, rel)| {
      let edge_ov = layout
        .routed_edges
        .get(i)
        .and_then(|re| overrides.edges.get(&re.key));
      EdgeVisual {
        kind: rel.kind,
        label: formatted_labels[i].as_deref(),
        step: None,
        bidirectional: rel.bidirectional,
        tone: edge_ov.and_then(|o| o.tone).or(rel.tone),
        color: edge_ov
          .and_then(|o| o.color.as_deref())
          .or(rel.color.as_deref()),
        flow: EdgeFlowState::resolve(
          edge_ov.and_then(|o| o.animated),
          rel.animated,
          DiagramKind::C4.default_flow_animated(),
        ),
        line_style_override: edge_ov.and_then(|o| o.line_style).or(rel.line_style),
        start_marker_override: edge_ov.and_then(|o| o.start_marker).or(rel.start_marker),
        end_marker_override: edge_ov.and_then(|o| o.end_marker).or(rel.end_marker),
      }
    })
    .collect();

  canvas.render_routed_edges(&layout.routed_edges, &visuals, theme, text_engine, mode);
  canvas.finish()
}

fn render_c4_element(
  canvas: &mut SvgCanvas,
  me: &MeasuredElement<'_>,
  rect: Rect,
  pal: &crate::theme::TonePalette,
  theme: &ResolvedTheme,
  custom_icons: &icons::CustomIconRegistry,
  mode: TextRenderMode,
) {
  let id_esc = xml_escape(&me.el.id);
  let shadow = theme.card_shadow_attr();
  let is_ext = me.el.is_external();
  let dash = if is_ext {
    r#" stroke-dasharray="6 3""#
  } else {
    ""
  };
  let fill = if is_ext { &pal.lane_bg } else { &theme.surface };
  let tech_icon = me
    .el
    .icon
    .as_deref()
    .and_then(|id| icons::resolve_icon(id, custom_icons));

  canvas.push_raw(&format!(r#"    <g data-node="{id_esc}"{shadow}>"#));
  canvas.push_raw("\n");

  match me.el.kind {
    C4ElementKind::Person | C4ElementKind::ExternalPerson => {
      canvas.push_raw(&format!(
        r#"      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="14" fill="{fill}" stroke="{bd}" stroke-width="1.5"{dash}/>
"#,
        x = rect.x,
        y = rect.y,
        w = rect.w,
        h = rect.h,
        fill = fill,
        bd = pal.border,
        dash = dash,
      ));
      if tech_icon.is_none() {
        let cx = rect.x + rect.w * 0.5;
        let head_cy = rect.y + 18.0;
        let shoulder_y = rect.y + 34.0;
        canvas.push_raw(&format!(
          r#"      <circle cx="{cx:.1}" cy="{hcy:.1}" r="6.2" fill="{hbg}" stroke="{acc}" stroke-width="1.5"/>
      <path d="M {sx1:.1} {sy:.1} C {sx1:.1} {scy:.1} {sx2:.1} {scy:.1} {sx2:.1} {sy:.1} Z" fill="{hbg}" stroke="{acc}" stroke-width="1.4" stroke-linejoin="round"/>
"#,
          cx = cx,
          hcy = head_cy,
          sx1 = cx - 11.5,
          sx2 = cx + 11.5,
          sy = shoulder_y,
          scy = shoulder_y - 10.0,
          hbg = pal.header_bg,
          acc = pal.accent,
        ));
      }
    }
    C4ElementKind::Database => {
      let rx = rect.w * 0.5;
      let ry = DB_CAP_RY;
      let top_cy = rect.y + ry;
      let bot_cy = rect.bottom() - ry;
      canvas.push_raw(&format!(
        r#"      <path d="M {x:.1} {tcy:.1} L {x:.1} {bcy:.1} A {rx:.1} {ry:.1} 0 0 0 {r:.1} {bcy:.1} L {r:.1} {tcy:.1} Z" fill="{fill}" stroke="{bd}" stroke-width="1.5"{dash}/>
      <ellipse cx="{cx:.1}" cy="{tcy:.1}" rx="{rx:.1}" ry="{ry:.1}" fill="{hbg}" stroke="{bd}" stroke-width="1.5"{dash}/>
"#,
        x = rect.x,
        r = rect.right(),
        cx = rect.x + rect.w * 0.5,
        rx = rx,
        ry = ry,
        tcy = top_cy,
        bcy = bot_cy,
        fill = fill,
        hbg = pal.header_bg,
        bd = pal.border,
        dash = dash,
      ));
    }
    C4ElementKind::Queue => {
      let rx = QUEUE_RIM_W * 0.5;
      let ry = (rect.h * 0.5).max(8.0);
      let left_cx = rect.x + rx;
      let right_cx = rect.right() - rx;
      canvas.push_raw(&format!(
        r#"      <path d="M {lcx:.1} {y:.1} L {rcx:.1} {y:.1} A {rx:.1} {ry:.1} 0 0 1 {rcx:.1} {b:.1} L {lcx:.1} {b:.1} A {rx:.1} {ry:.1} 0 0 1 {lcx:.1} {y:.1} Z" fill="{fill}" stroke="{bd}" stroke-width="1.5"{dash}/>
      <ellipse cx="{rcx:.1}" cy="{cy:.1}" rx="{rx:.1}" ry="{ry:.1}" fill="{hbg}" stroke="{bd}" stroke-width="1.5"{dash}/>
      <line x1="{bar_x:.1}" y1="{by1:.1}" x2="{bar_x:.1}" y2="{by2:.1}" stroke="{acc}" stroke-width="2.2" stroke-linecap="round"/>
"#,
        lcx = left_cx,
        rcx = right_cx,
        y = rect.y,
        b = rect.bottom(),
        cy = rect.y + rect.h * 0.5,
        rx = rx,
        ry = ry,
        bar_x = left_cx + 3.0,
        by1 = rect.y + 14.0,
        by2 = rect.bottom() - 14.0,
        fill = fill,
        hbg = pal.header_bg,
        bd = pal.border,
        acc = pal.accent,
        dash = dash,
      ));
    }
    C4ElementKind::Component => {
      let ix = rect.right() - 20.0;
      let iy = rect.y + 8.0;
      canvas.push_raw(&format!(
        r#"      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="8" fill="{fill}"/>
      <path d="M {x8:.1} {y:.1} Q {x:.1} {y:.1} {x:.1} {y8:.1} L {x:.1} {b8:.1} Q {x:.1} {b:.1} {x8:.1} {b:.1} L {x4:.1} {b:.1} L {x4:.1} {y:.1} Z" fill="{acc}"/>
      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="8" fill="none" stroke="{bd}" stroke-width="1.4"{dash}/>
      <rect x="{ix:.1}" y="{iy:.1}" width="10" height="10" rx="1.5" fill="{hbg}" stroke="{acc}" stroke-width="1.1"/>
      <rect x="{t1x:.1}" y="{t1y:.1}" width="4" height="2.4" rx="0.6" fill="{acc}"/>
      <rect x="{t1x:.1}" y="{t2y:.1}" width="4" height="2.4" rx="0.6" fill="{acc}"/>
"#,
        x = rect.x,
        x4 = rect.x + 4.5,
        x8 = rect.x + 8.0,
        y = rect.y,
        y8 = rect.y + 8.0,
        b = rect.bottom(),
        b8 = rect.bottom() - 8.0,
        w = rect.w,
        h = rect.h,
        fill = fill,
        bd = pal.border,
        acc = pal.accent,
        hbg = pal.header_bg,
        ix = ix,
        iy = iy,
        t1x = ix - 2.2,
        t1y = iy + 1.8,
        t2y = iy + 5.8,
        dash = dash,
      ));
    }
    C4ElementKind::System | C4ElementKind::ExternalSystem | C4ElementKind::Container => {
      let bar_h = match me.el.kind {
        C4ElementKind::System | C4ElementKind::ExternalSystem => 4.5,
        _ => 3.5,
      };
      let band_h = (me.top_inset
        + f64::from(me.name_shaped.total_height)
        + 4.0
        + f64::from(me.tag_shaped.total_height)
        + 4.0)
        .min(rect.h - 4.0);
      canvas.push_raw(&format!(
        r#"      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="10" fill="{fill}"/>
      <path d="M {x:.1} {hy:.1} L {x:.1} {ry:.1} Q {x:.1} {y:.1} {rx:.1} {y:.1} L {rx2:.1} {y:.1} Q {r:.1} {y:.1} {r:.1} {ry:.1} L {r:.1} {hy:.1} Z" fill="{hbg}" opacity="0.55"/>
      <rect x="{bx:.1}" y="{by:.1}" width="{bw:.1}" height="{bh:.1}" rx="1.75" fill="{acc}"/>
      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="10" fill="none" stroke="{bd}" stroke-width="1.5"{dash}/>
"#,
        x = rect.x,
        y = rect.y,
        w = rect.w,
        h = rect.h,
        r = rect.right(),
        rx = rect.x + 10.0,
        rx2 = rect.right() - 10.0,
        ry = rect.y + 10.0,
        hy = rect.y + band_h,
        bx = rect.x + 12.0,
        by = rect.y + 1.0,
        bw = (rect.w - 24.0).max(24.0),
        bh = bar_h,
        fill = fill,
        bd = pal.border,
        hbg = pal.header_bg,
        acc = pal.accent,
        dash = dash,
      ));
    }
  }

  if let Some(icon) = tech_icon {
    let icon_cx = if me.el.kind == C4ElementKind::Queue {
      rect.x + (rect.w - QUEUE_RIM_W) * 0.5
    } else {
      rect.center_x()
    };
    let icon_cy = match me.el.kind {
      C4ElementKind::Person | C4ElementKind::ExternalPerson => rect.y + 23.0,
      C4ElementKind::Database => rect.y + DB_CAP_RY * 2.0 + 21.0,
      C4ElementKind::Queue => rect.y + 24.0,
      _ => rect.y + 25.0,
    };
    icons::render_icon_ref_medallion(canvas, icon, icon_cx, icon_cy, 28.0, 17.0, pal);
  }

  // Render centered text stack: Name -> [Kind: Tech] -> optional Description.
  let text_x = rect.x + CARD_PAD_X;
  let text_w = (rect.w - CARD_PAD_X * 2.0 - me.right_inset).max(40.0);
  let avail_h = (rect.h - me.top_inset - me.bottom_inset).max(me.content_h);
  let mut cur_y = rect.y + me.top_inset + (avail_h - me.content_h) * 0.5;

  canvas.push_raw(&me.name_shaped.render_svg_text(
    text_x as f32,
    cur_y as f32,
    text_w as f32,
    TextAlign::Center,
    &pal.ink,
    mode,
  ));
  cur_y += f64::from(me.name_shaped.total_height) + 3.0;

  canvas.push_raw(&me.tag_shaped.render_svg_text(
    text_x as f32,
    cur_y as f32,
    text_w as f32,
    TextAlign::Center,
    &pal.accent,
    mode,
  ));

  if let Some(desc) = &me.desc_shaped {
    cur_y += f64::from(me.tag_shaped.total_height) + 8.0;
    canvas.push_raw(&desc.render_svg_text(
      text_x as f32,
      cur_y as f32,
      text_w as f32,
      TextAlign::Center,
      &theme.muted,
      mode,
    ));
  }

  canvas.push_raw("    </g>\n");
}

fn format_boundary_title(title: &str, kind: C4BoundaryKind) -> String {
  let trimmed = title.trim();
  if trimmed.ends_with(']') {
    trimmed.to_owned()
  } else {
    format!("{trimmed} [{}]", kind.label())
  }
}

fn element_default_tone(el: &C4Element) -> Option<Tone> {
  if el.is_external() {
    return Some(Tone::Slate);
  }
  match el.kind {
    C4ElementKind::Person => Some(Tone::Blue),
    C4ElementKind::ExternalPerson | C4ElementKind::ExternalSystem => Some(Tone::Slate),
    C4ElementKind::System => Some(Tone::Blue),
    C4ElementKind::Container => Some(Tone::Green),
    C4ElementKind::Component => Some(Tone::Teal),
    C4ElementKind::Database => Some(Tone::Purple),
    C4ElementKind::Queue => Some(Tone::Amber),
  }
}

#[cfg(all(test, feature = "bundled-fonts"))]
mod tests {
  use crate::ir::{Document, ThemePreset};
  use crate::render::Engine;

  const FIXTURE_C4: &str =
    include_str!("../../../../fixtures/c4-ecommerce-containers.specdraw.yaml");

  #[test]
  fn c4_golden_fixture_renders_zero_lint_errors_across_all_five_themes() {
    let mut doc = Document::from_yaml(FIXTURE_C4).expect("parse c4 fixture");
    let mut engine = Engine::bundled();

    for preset in ThemePreset::ALL {
      doc.theme.preset = preset;
      let rendered = engine.render(&doc).expect("render c4");
      assert!(
        rendered.report.ok,
        "c4 fixture lint errors under {:?}: {:?}",
        preset, rendered.report.diagnostics
      );
      assert_eq!(
        rendered.report.warning_count, 0,
        "c4 fixture warnings under {:?}: {:?}",
        preset, rendered.report.diagnostics
      );
      assert!(rendered.svg.contains(r#"data-diagram-kind="c4""#));
      assert!(rendered.svg.contains("c4-boundaries"));
      assert!(rendered.svg.contains("c4-elements"));
      assert!(rendered.svg.contains("[Container: Rust / Axum]"));
      assert!(rendered.svg.contains("HTTPS / JSON"));
      assert!(!rendered.svg.contains("<foreignObject"));
    }
  }
}
