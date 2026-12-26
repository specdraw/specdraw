//! Diagram 6: Entity-Relationship Diagram (`kind: "er"`).
//!
//! Renders database entity table cards (tinted header, PK/FK/UK constraint badges,
//! zebra-striped column rows, right-aligned SQL/schema types) and Crow's-Foot
//! cardinality markers (`||`, `o|`, `|<`, `o<`) on 8px-grid A* orthogonal edges.

use std::collections::HashMap;

use crate::geometry::{Rect, snap_to_grid};
use crate::ir::{
  Cardinality, DiagramKind, Document, EdgeKind, ErColumn, ErDiagram, ErEntity, ErKeyKind,
  ErRelation, ResolvedOverrides, Tone,
};
use crate::layout::layered::{
  LayeredConfig, LayeredEdgeInput, LayeredGroupInput, LayeredLayout, LayeredNodeInput,
  build_layered_lint_scene, solve_layered_layout,
};
use crate::lint::{LintScene, TextBoxCheck};
use crate::render::RenderTarget;
use crate::render::svg::{CustomEdgeVisual, EdgeFlowState, SvgCanvas, marker_template_for_edge};
use crate::text::{
  FontWeight, ShapedText, TextAlign, TextEngine, TextRenderMode, TextStyle, xml_escape,
};
use crate::theme::ResolvedTheme;

const TABLE_PAD_X: f64 = 14.0;
const HEADER_PAD_Y: f64 = 10.0;
const ROW_H: f64 = 24.0;
const BADGE_COL_W: f64 = 32.0;
const NAME_TYPE_GAP: f64 = 18.0;

struct MeasuredErColumn<'a> {
  col: &'a ErColumn,
  name_shaped: ShapedText,
  type_shaped: ShapedText,
}

struct MeasuredEntity<'a> {
  entity: &'a ErEntity,
  tone: Tone,
  name_shaped: ShapedText,
  sub_shaped: Option<ShapedText>,
  columns: Vec<MeasuredErColumn<'a>>,
  header_h: f64,
  height: f64,
  max_row_w: f64,
}

/// Layouts, routes, and renders an `er` diagram in `BrowserClean` and `UsvgExact` modes.
pub fn render_er(
  doc: &Document,
  er: &ErDiagram,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
  target: RenderTarget,
) -> (String, String, LintScene) {
  let padding = f64::from(doc.canvas.padding);
  let title_style = TextStyle::sans(
    theme.typography.node_title_size,
    theme.typography.node_title_line_height,
    FontWeight::Bold,
  );
  let sub_style = TextStyle::sans(
    theme.typography.badge_size,
    theme.typography.badge_line_height,
    FontWeight::Regular,
  );
  let col_style = TextStyle::mono(11.5, 16.0, FontWeight::Regular);

  let group_tones: HashMap<&str, Tone> = er
    .groups
    .iter()
    .map(|g| (g.id.as_str(), g.tone.unwrap_or(Tone::Slate)))
    .collect();

  let mut measured: Vec<MeasuredEntity<'_>> = Vec::with_capacity(er.entities.len());
  let mut node_inputs: Vec<LayeredNodeInput> = Vec::with_capacity(er.entities.len());

  for ent in &er.entities {
    let tone = overrides
      .nodes
      .get(&ent.id)
      .and_then(|o| o.tone)
      .or(ent.tone)
      .or_else(|| {
        ent
          .group
          .as_deref()
          .and_then(|gid| group_tones.get(gid).copied())
      })
      .unwrap_or(Tone::Blue);

    let explicit_w = overrides.nodes.get(&ent.id).and_then(|o| o.width);
    let name_shaped = text_engine.shape(&ent.name, title_style, None);
    let sub_shaped = ent
      .subtitle
      .as_deref()
      .filter(|s| !s.trim().is_empty())
      .map(|s| text_engine.shape(s, sub_style, None));

    let mut max_row_w = f64::from(name_shaped.max_line_width) + 24.0;
    if let Some(sub) = &sub_shaped {
      max_row_w = max_row_w.max(f64::from(sub.max_line_width) + 12.0);
    }

    let mut cols = Vec::with_capacity(ent.columns.len());
    for col in &ent.columns {
      let display_name = if col.nullable {
        format!("{}?", col.name)
      } else {
        col.name.clone()
      };
      let name_s = text_engine.shape(&display_name, col_style, None);
      let type_s = text_engine.shape(&col.data_type, col_style, None);
      let row_w = BADGE_COL_W
        + f64::from(name_s.max_line_width)
        + NAME_TYPE_GAP
        + f64::from(type_s.max_line_width);
      max_row_w = max_row_w.max(row_w);
      cols.push(MeasuredErColumn {
        col,
        name_shaped: name_s,
        type_shaped: type_s,
      });
    }

    let header_h = HEADER_PAD_Y * 2.0
      + f64::from(name_shaped.total_height)
      + sub_shaped
        .as_ref()
        .map_or(0.0, |s| f64::from(s.total_height) + 2.0);

    let body_h = (cols.len() as f64) * ROW_H + if cols.is_empty() { 0.0 } else { 6.0 };
    let width = snap_to_grid(
      explicit_w
        .unwrap_or(max_row_w + TABLE_PAD_X * 2.0)
        .max(200.0),
    );
    let height = snap_to_grid((header_h + body_h).max(56.0));

    node_inputs.push(LayeredNodeInput {
      id: ent.id.clone(),
      width,
      height,
      group: ent.group.clone(),
      label: ent.name.clone(),
    });
    measured.push(MeasuredEntity {
      entity: ent,
      tone,
      name_shaped,
      sub_shaped,
      columns: cols,
      header_h,
      height,
      max_row_w,
    });
  }

  let group_inputs: Vec<LayeredGroupInput> = er
    .groups
    .iter()
    .map(|g| LayeredGroupInput {
      id: g.id.clone(),
      title: g.title.clone(),
      parent: g.parent.clone(),
      tone: g.tone.unwrap_or(Tone::Slate),
    })
    .collect();

  let formatted_labels: Vec<Option<String>> =
    er.relations.iter().map(format_er_relation_label).collect();

  let edge_inputs: Vec<LayeredEdgeInput> = er
    .relations
    .iter()
    .enumerate()
    .map(|(i, rel)| LayeredEdgeInput {
      explicit_id: rel.id.clone(),
      from: rel.from.clone(),
      to: rel.to.clone(),
      label: formatted_labels[i].clone(),
      kind: if rel.identifying {
        EdgeKind::Normal
      } else {
        EdgeKind::Dashed
      },
      from_side: rel.from_side,
      to_side: rel.to_side,
      corridor: rel.corridor,
    })
    .collect();

  let layout = solve_layered_layout(
    doc,
    er.direction,
    &group_inputs,
    &node_inputs,
    &edge_inputs,
    LayeredConfig {
      nodesep: 72.0,
      ranksep: 88.0,
      edgesep: 32.0,
      group_header_h: 28.0,
      full_width_header: false,
    },
    theme,
    overrides,
    text_engine,
  );

  let mut text_checks = Vec::new();
  for me in &measured {
    if let Some(&rect) = layout.node_rects.get(&me.entity.id) {
      text_checks.push(TextBoxCheck {
        target_id: me.entity.id.clone(),
        role: "er entity",
        measured_w: me.max_row_w as f32,
        measured_h: me.height as f32,
        avail_w: ((rect.w - TABLE_PAD_X * 2.0).max(20.0) + 4.0) as f32,
        avail_h: (rect.h + 4.0) as f32,
      });
    }
  }

  let node_order: Vec<String> = er.entities.iter().map(|e| e.id.clone()).collect();
  let scene = build_layered_lint_scene(&layout, &node_order, text_checks);

  let svg_browser = if target.wants_browser() {
    render_er_svg(
      doc,
      er,
      &measured,
      &formatted_labels,
      &layout,
      padding,
      theme,
      overrides,
      text_engine,
      TextRenderMode::BrowserClean,
    )
  } else {
    String::new()
  };
  let svg_usvg = if target.wants_usvg() {
    render_er_svg(
      doc,
      er,
      &measured,
      &formatted_labels,
      &layout,
      padding,
      theme,
      overrides,
      text_engine,
      TextRenderMode::UsvgExact,
    )
  } else {
    String::new()
  };

  (svg_browser, svg_usvg, scene)
}

#[allow(clippy::too_many_arguments)]
fn render_er_svg(
  doc: &Document,
  er: &ErDiagram,
  measured: &[MeasuredEntity<'_>],
  formatted_labels: &[Option<String>],
  layout: &LayeredLayout,
  padding: f64,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
  mode: TextRenderMode,
) -> String {
  let mut canvas = SvgCanvas::new(
    layout.canvas_w,
    layout.canvas_h,
    &doc.meta.title,
    &doc.effective_alt(),
    DiagramKind::Er,
    theme,
    mode,
  );
  let _ = canvas.render_header(&doc.meta, padding, theme, text_engine, mode);

  // 1. Domain schema groups.
  if !layout.groups.is_empty() {
    canvas.push_raw("  <g class=\"er-groups\">\n");
    for gr in &layout.groups {
      let pal = theme.tone(gr.tone);
      canvas.push_raw(&format!(
        r#"    <g data-group="{id}">
      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="12" fill="{lbg}" stroke="{bd}" stroke-width="1.2" stroke-dasharray="6 4"/>
      <rect x="{x:.1}" y="{y:.1}" width="{tw:.1}" height="24" rx="8" fill="{hbg}"/>
"#,
        id = xml_escape(&gr.id),
        x = gr.rect.x,
        y = gr.rect.y,
        w = gr.rect.w,
        h = gr.rect.h,
        tw = (f64::from(gr.title_shaped.max_line_width) + 24.0).min(gr.rect.w),
        lbg = pal.lane_bg,
        bd = pal.border,
        hbg = pal.header_bg,
      ));
      let ty = gr.rect.y + (24.0 - f64::from(gr.title_shaped.total_height)) * 0.5;
      canvas.push_raw(&gr.title_shaped.render_svg_text(
        (gr.rect.x + 12.0) as f32,
        ty as f32,
        (gr.rect.w - 24.0) as f32,
        TextAlign::Left,
        &pal.ink,
        mode,
      ));
      canvas.push_raw("    </g>\n");
    }
    canvas.push_raw("  </g>\n");
  }

  // 2. Entity tables.
  canvas.push_raw("  <g class=\"er-entities\">\n");
  let badge_style = TextStyle::mono(9.5, 13.0, FontWeight::Bold);
  for me in measured {
    let Some(&rect) = layout.node_rects.get(&me.entity.id) else {
      continue;
    };
    let pal = theme.tone(me.tone);
    render_er_entity_card(
      &mut canvas,
      me,
      rect,
      pal,
      badge_style,
      theme,
      text_engine,
      mode,
    );
  }
  canvas.push_raw("  </g>\n");

  // 3. Crow's-Foot Relationships.
  let visuals: Vec<CustomEdgeVisual<'_>> = er
    .relations
    .iter()
    .enumerate()
    .map(|(i, rel)| {
      let edge_ov = layout
        .routed_edges
        .get(i)
        .and_then(|re| overrides.edges.get(&re.key));
      let tone = edge_ov.and_then(|o| o.tone).or(rel.tone);
      let color = edge_ov
        .and_then(|o| o.color.as_deref())
        .or(rel.color.as_deref());
      let flow = EdgeFlowState::resolve(
        edge_ov.and_then(|o| o.animated),
        rel.animated,
        DiagramKind::Er.default_flow_animated(),
      );
      let edge_kind = if rel.identifying {
        EdgeKind::Normal
      } else {
        EdgeKind::Dashed
      };
      let start_marker = match edge_ov.and_then(|o| o.start_marker).or(rel.start_marker) {
        Some(m) => marker_template_for_edge(m, edge_kind),
        None => Some(cardinality_marker(rel.from_card)),
      };
      let end_marker = match edge_ov.and_then(|o| o.end_marker).or(rel.end_marker) {
        Some(m) => marker_template_for_edge(m, edge_kind),
        None => Some(cardinality_marker(rel.to_card)),
      };
      CustomEdgeVisual {
        kind: edge_kind,
        label: formatted_labels[i].as_deref(),
        step: None,
        start_marker,
        end_marker,
        tone,
        color,
        dashed_override: Some(!rel.identifying),
        line_style_override: edge_ov.and_then(|o| o.line_style).or(rel.line_style),
        flow,
      }
    })
    .collect();

  canvas.render_routed_edges_custom(&layout.routed_edges, &visuals, theme, text_engine, mode);
  canvas.finish()
}

#[allow(clippy::too_many_arguments)]
fn render_er_entity_card(
  canvas: &mut SvgCanvas,
  me: &MeasuredEntity<'_>,
  rect: Rect,
  pal: &crate::theme::TonePalette,
  badge_style: TextStyle,
  theme: &ResolvedTheme,
  text_engine: &mut TextEngine,
  mode: TextRenderMode,
) {
  let id_esc = xml_escape(&me.entity.id);
  let shadow = theme.card_shadow_attr();
  canvas.push_raw(&format!(
    r#"    <g data-node="{id_esc}"{shadow}>
      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="10" fill="{surface}" stroke="{bd}" stroke-width="1.4"/>
      <path d="M {x:.1} {hy:.1} L {x:.1} {ry:.1} Q {x:.1} {y:.1} {rx:.1} {y:.1} L {rx2:.1} {y:.1} Q {r:.1} {y:.1} {r:.1} {ry:.1} L {r:.1} {hy:.1} Z" fill="{hbg}"/>
      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="3.5" rx="1.75" fill="{acc}"/>
"#,
    x = rect.x,
    y = rect.y,
    w = rect.w,
    h = rect.h,
    r = rect.right(),
    rx = rect.x + 10.0,
    rx2 = rect.right() - 10.0,
    ry = rect.y + 10.0,
    hy = (rect.y + me.header_h).min(rect.bottom()),
    surface = theme.surface,
    bd = pal.border,
    hbg = pal.header_bg,
    acc = pal.accent,
  ));

  // Header table glyph + name + optional subtitle.
  let mut cur_y = rect.y + HEADER_PAD_Y;
  canvas.push_raw(&me.name_shaped.render_svg_text(
    (rect.x + TABLE_PAD_X) as f32,
    cur_y as f32,
    (rect.w - TABLE_PAD_X * 2.0) as f32,
    TextAlign::Left,
    &pal.ink,
    mode,
  ));
  cur_y += f64::from(me.name_shaped.total_height);
  if let Some(sub) = &me.sub_shaped {
    cur_y += 2.0;
    canvas.push_raw(&sub.render_svg_text(
      (rect.x + TABLE_PAD_X) as f32,
      cur_y as f32,
      (rect.w - TABLE_PAD_X * 2.0) as f32,
      TextAlign::Left,
      &theme.ink_secondary,
      mode,
    ));
  }

  let mut row_y = rect.y + me.header_h;
  if !me.columns.is_empty() {
    canvas.push_raw(&format!(
      r#"      <line x1="{:.1}" y1="{row_y:.1}" x2="{:.1}" y2="{row_y:.1}" stroke="{}" stroke-width="1"/>"#,
      rect.x,
      rect.right(),
      pal.border
    ));
    canvas.push_raw("\n");
  }

  for (idx, col) in me.columns.iter().enumerate() {
    if idx % 2 == 1 {
      canvas.push_raw(&format!(
        r#"      <rect x="{:.1}" y="{row_y:.1}" width="{:.1}" height="{ROW_H:.1}" fill="{}"/>"#,
        rect.x + 1.0,
        (rect.w - 2.0).max(1.0),
        theme.surface_subtle
      ));
      canvas.push_raw("\n");
    }

    if let Some(key_kind) = col.col.key {
      let key_tone = match key_kind {
        ErKeyKind::Pk => Tone::Amber,
        ErKeyKind::Fk => Tone::Purple,
        ErKeyKind::Uk => Tone::Teal,
      };
      let kp = theme.tone(key_tone);
      let bx = rect.x + TABLE_PAD_X;
      let by = row_y + (ROW_H - 16.0) * 0.5;
      canvas.push_raw(&format!(
        r#"      <rect x="{bx:.1}" y="{by:.1}" width="24" height="16" rx="4" fill="{}" stroke="{}" stroke-width="0.8"/>"#,
        kp.fill, kp.border
      ));
      canvas.push_raw("\n");
      let bs = text_engine.shape(key_kind.badge(), badge_style, None);
      let bty = by + (16.0 - f64::from(bs.total_height)) * 0.5;
      canvas.push_raw(&bs.render_svg_text(
        bx as f32,
        bty as f32,
        24.0,
        TextAlign::Center,
        &kp.ink,
        mode,
      ));
    } else {
      let cx = rect.x + TABLE_PAD_X + 12.0;
      let cy = row_y + ROW_H * 0.5;
      canvas.push_raw(&format!(
        r#"      <circle cx="{cx:.1}" cy="{cy:.1}" r="2.2" fill="{}"/>"#,
        theme.border
      ));
      canvas.push_raw("\n");
    }

    let name_x = rect.x + TABLE_PAD_X + BADGE_COL_W;
    let text_y = row_y + (ROW_H - f64::from(col.name_shaped.total_height)) * 0.5;
    let avail_inner = (rect.w - TABLE_PAD_X * 2.0 - BADGE_COL_W).max(40.0);
    canvas.push_raw(&col.name_shaped.render_svg_text(
      name_x as f32,
      text_y as f32,
      avail_inner as f32,
      TextAlign::Left,
      &theme.ink,
      mode,
    ));

    let type_y = row_y + (ROW_H - f64::from(col.type_shaped.total_height)) * 0.5;
    canvas.push_raw(&col.type_shaped.render_svg_text(
      name_x as f32,
      type_y as f32,
      avail_inner as f32,
      TextAlign::Right,
      &theme.muted,
      mode,
    ));

    row_y += ROW_H;
  }

  canvas.push_raw("    </g>\n");
}

const fn cardinality_marker(card: Cardinality) -> &'static str {
  match card {
    Cardinality::One => "er-one",
    Cardinality::ZeroOrOne => "er-zero-one",
    Cardinality::OneOrMore => "er-one-more",
    Cardinality::ZeroOrMore => "er-zero-more",
  }
}

fn format_er_relation_label(rel: &ErRelation) -> Option<String> {
  let card = format!("{}:{}", rel.from_card.label(), rel.to_card.label());
  match rel
    .label
    .as_deref()
    .map(str::trim)
    .filter(|s| !s.is_empty())
  {
    Some(lbl) => Some(format!("{lbl} ({card})")),
    None => Some(card),
  }
}

#[cfg(all(test, feature = "bundled-fonts"))]
mod tests {
  use crate::ir::{Document, ThemePreset};
  use crate::render::Engine;

  const FIXTURE_ER: &str = include_str!("../../../../fixtures/er-saas-billing.specdraw.yaml");

  #[test]
  fn er_golden_fixture_renders_zero_lint_errors_in_light_and_dark() {
    let mut doc = Document::from_yaml(FIXTURE_ER).expect("parse er fixture");
    let mut engine = Engine::bundled();

    for preset in [ThemePreset::EditorialLight, ThemePreset::EditorialDark] {
      doc.theme.preset = preset;
      let rendered = engine.render(&doc).expect("render er");
      assert!(
        rendered.report.ok,
        "er fixture lint errors under {:?}: {:?}",
        preset, rendered.report.diagnostics
      );
      assert_eq!(rendered.report.warning_count, 0);
      assert!(rendered.svg.contains("er-one"));
      assert!(rendered.svg.contains("er-zero-more"));
      assert!(!rendered.svg.contains("<foreignObject"));
    }
  }
}
