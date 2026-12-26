//! Diagram 5: UML Class Diagram (`kind: "class"`).
//!
//! Renders compartmentalized UML class cards (stereotype header, visibility-prefixed
//! attributes & methods), tabbed package frames, and UML structural relationship
//! markers (inheritance, realization, composition, aggregation, association,
//! dependency) on top of the shared `dagre` + 8px A* orthogonal routing kernel.

use std::collections::HashMap;

use crate::geometry::{Rect, snap_to_grid};
use crate::ir::{
  ClassDiagram, ClassMember, ClassNode, ClassRelation, ClassRelationKind, ClassStereotype,
  DiagramKind, Document, EdgeKind, ResolvedOverrides, Tone, Visibility,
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

const CARD_PAD_X: f64 = 16.0;
const HEADER_PAD_Y: f64 = 10.0;
const SECTION_PAD_Y: f64 = 8.0;
const MEMBER_ROW_GAP: f64 = 4.0;
const VIS_COL_W: f64 = 14.0;

struct MeasuredClass<'a> {
  node: &'a ClassNode,
  tone: Tone,
  stereotype_shaped: Option<ShapedText>,
  name_shaped: ShapedText,
  attrs: Vec<(&'a ClassMember, ShapedText)>,
  methods: Vec<(&'a ClassMember, ShapedText)>,
  header_h: f64,
  attrs_h: f64,
  methods_h: f64,
}

/// Layouts, routes, and renders a UML `class` diagram in `BrowserClean` and `UsvgExact` modes.
pub fn render_class(
  doc: &Document,
  class_diag: &ClassDiagram,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
  target: RenderTarget,
) -> (String, String, LintScene) {
  let padding = f64::from(doc.canvas.padding);

  let stereo_style = TextStyle::mono(
    theme.typography.badge_size,
    theme.typography.badge_line_height,
    FontWeight::Regular,
  );
  let name_style = TextStyle::sans(
    theme.typography.node_title_size,
    theme.typography.node_title_line_height,
    FontWeight::Bold,
  );
  let member_style = TextStyle::mono(11.5, 16.0, FontWeight::Regular);

  let pkg_tones: HashMap<&str, Tone> = class_diag
    .packages
    .iter()
    .map(|p| (p.id.as_str(), p.tone.unwrap_or(Tone::Slate)))
    .collect();

  // 1. Measure every UML class card precisely with `cosmic-text`.
  let mut measured: Vec<MeasuredClass<'_>> = Vec::with_capacity(class_diag.classes.len());
  let mut node_inputs: Vec<LayeredNodeInput> = Vec::with_capacity(class_diag.classes.len());

  for cls in &class_diag.classes {
    let tone = overrides
      .nodes
      .get(&cls.id)
      .and_then(|o| o.tone)
      .or(cls.tone)
      .or_else(|| stereotype_default_tone(cls.stereotype))
      .or_else(|| {
        cls
          .package
          .as_deref()
          .and_then(|pid| pkg_tones.get(pid).copied())
      })
      .unwrap_or(Tone::Blue);

    let explicit_w = overrides.nodes.get(&cls.id).and_then(|o| o.width);
    let max_member_w = explicit_w
      .map(|w| (w - CARD_PAD_X * 2.0 - VIS_COL_W).max(120.0))
      .unwrap_or(280.0) as f32;

    let stereo_text = stereotype_badge(cls.stereotype);
    let stereotype_shaped = stereo_text.map(|s| text_engine.shape(s, stereo_style, None));
    let name_shaped =
      text_engine.shape(&cls.name, name_style, Some(max_member_w + VIS_COL_W as f32));

    let mut max_w = f64::from(name_shaped.max_line_width) + CARD_PAD_X * 2.0;
    if let Some(st) = &stereotype_shaped {
      max_w = max_w.max(f64::from(st.max_line_width) + CARD_PAD_X * 2.0);
    }

    let mut attrs = Vec::with_capacity(cls.attributes.len());
    let mut attrs_h = 0.0;
    for m in &cls.attributes {
      let shaped = text_engine.shape(&m.name, member_style, Some(max_member_w));
      max_w = max_w.max(f64::from(shaped.max_line_width) + VIS_COL_W + CARD_PAD_X * 2.0);
      if !attrs.is_empty() {
        attrs_h += MEMBER_ROW_GAP;
      }
      attrs_h += f64::from(shaped.total_height);
      attrs.push((m, shaped));
    }
    if !attrs.is_empty() {
      attrs_h += SECTION_PAD_Y * 2.0;
    }

    let mut methods = Vec::with_capacity(cls.methods.len());
    let mut methods_h = 0.0;
    for m in &cls.methods {
      let shaped = text_engine.shape(&m.name, member_style, Some(max_member_w));
      max_w = max_w.max(f64::from(shaped.max_line_width) + VIS_COL_W + CARD_PAD_X * 2.0);
      if !methods.is_empty() {
        methods_h += MEMBER_ROW_GAP;
      }
      methods_h += f64::from(shaped.total_height);
      methods.push((m, shaped));
    }
    if !methods.is_empty() {
      methods_h += SECTION_PAD_Y * 2.0;
    }

    let header_h = HEADER_PAD_Y * 2.0
      + stereotype_shaped
        .as_ref()
        .map_or(0.0, |s| f64::from(s.total_height) + 2.0)
      + f64::from(name_shaped.total_height);

    let width = snap_to_grid(explicit_w.unwrap_or(max_w).max(176.0));
    let height = snap_to_grid((header_h + attrs_h + methods_h).max(56.0));

    node_inputs.push(LayeredNodeInput {
      id: cls.id.clone(),
      width,
      height,
      group: cls.package.clone(),
      label: cls.name.clone(),
    });
    measured.push(MeasuredClass {
      node: cls,
      tone,
      stereotype_shaped,
      name_shaped,
      attrs,
      methods,
      header_h,
      attrs_h,
      methods_h,
    });
  }

  let group_inputs: Vec<LayeredGroupInput> = class_diag
    .packages
    .iter()
    .map(|p| LayeredGroupInput {
      id: p.id.clone(),
      title: p.title.clone(),
      parent: p.parent.clone(),
      tone: p.tone.unwrap_or(Tone::Slate),
    })
    .collect();

  let formatted_labels: Vec<Option<String>> = class_diag
    .relations
    .iter()
    .map(format_class_relation_label)
    .collect();

  let edge_inputs: Vec<LayeredEdgeInput> = class_diag
    .relations
    .iter()
    .enumerate()
    .map(|(i, rel)| LayeredEdgeInput {
      explicit_id: rel.id.clone(),
      from: rel.from.clone(),
      to: rel.to.clone(),
      label: formatted_labels[i].clone(),
      kind: relation_edge_kind(rel.kind),
      from_side: rel.from_side,
      to_side: rel.to_side,
      corridor: rel.corridor,
    })
    .collect();

  let layout = solve_layered_layout(
    doc,
    class_diag.direction,
    &group_inputs,
    &node_inputs,
    &edge_inputs,
    LayeredConfig {
      nodesep: 68.0,
      ranksep: 84.0,
      edgesep: 30.0,
      group_header_h: 30.0,
      full_width_header: false,
    },
    theme,
    overrides,
    text_engine,
  );

  // Build text-overflow checks for Lint Gate 1.
  let mut text_checks = Vec::new();
  for mc in &measured {
    if let Some(&rect) = layout.node_rects.get(&mc.node.id) {
      let avail_w = (rect.w - CARD_PAD_X * 2.0).max(20.0);
      let mut max_line = f64::from(mc.name_shaped.max_line_width);
      for (_, s) in mc.attrs.iter().chain(mc.methods.iter()) {
        max_line = max_line.max(f64::from(s.max_line_width) + VIS_COL_W);
      }
      text_checks.push(TextBoxCheck {
        target_id: mc.node.id.clone(),
        role: "class card",
        measured_w: max_line as f32,
        measured_h: (mc.header_h + mc.attrs_h + mc.methods_h) as f32,
        avail_w: (avail_w + 4.0) as f32,
        avail_h: (rect.h + 4.0) as f32,
      });
    }
  }

  let node_order: Vec<String> = class_diag.classes.iter().map(|c| c.id.clone()).collect();
  let scene = build_layered_lint_scene(&layout, &node_order, text_checks);

  let svg_browser = if target.wants_browser() {
    render_class_svg(
      doc,
      class_diag,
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
    render_class_svg(
      doc,
      class_diag,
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
fn render_class_svg(
  doc: &Document,
  class_diag: &ClassDiagram,
  measured: &[MeasuredClass<'_>],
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
    DiagramKind::Class,
    theme,
    mode,
  );
  let _ = canvas.render_header(&doc.meta, padding, theme, text_engine, mode);

  // 1. UML Package containers (tabbed folder style).
  if !layout.groups.is_empty() {
    canvas.push_raw("  <g class=\"packages\">\n");
    for gr in &layout.groups {
      let pal = theme.tone(gr.tone);
      let tab_w = (f64::from(gr.title_shaped.max_line_width) + 28.0)
        .max(96.0)
        .min(gr.rect.w - 16.0);
      let tab_h = 24.0;
      canvas.push_raw(&format!(
        r#"    <g data-group="{id}">
      <rect x="{x:.1}" y="{y:.1}" width="{tw:.1}" height="{th:.1}" rx="6" fill="{hbg}" stroke="{bd}" stroke-width="1.2"/>
      <rect x="{x:.1}" y="{by:.1}" width="{w:.1}" height="{bh:.1}" rx="10" fill="{lbg}" stroke="{bd}" stroke-width="1.2" stroke-dasharray="5 3"/>
"#,
        id = xml_escape(&gr.id),
        x = gr.rect.x,
        y = gr.rect.y,
        tw = tab_w,
        th = tab_h,
        by = gr.rect.y + tab_h - 4.0,
        w = gr.rect.w,
        bh = (gr.rect.h - tab_h + 4.0).max(32.0),
        hbg = pal.header_bg,
        lbg = pal.lane_bg,
        bd = pal.border,
      ));
      let ty = gr.rect.y + (tab_h - f64::from(gr.title_shaped.total_height)) * 0.5;
      canvas.push_raw(&gr.title_shaped.render_svg_text(
        (gr.rect.x + 12.0) as f32,
        ty as f32,
        (tab_w - 20.0) as f32,
        TextAlign::Left,
        &pal.ink,
        mode,
      ));
      canvas.push_raw("    </g>\n");
    }
    canvas.push_raw("  </g>\n");
  }

  // 2. UML Class cards.
  canvas.push_raw("  <g class=\"classes\">\n");
  let vis_style = TextStyle::mono(11.5, 16.0, FontWeight::Bold);
  for mc in measured {
    let Some(&rect) = layout.node_rects.get(&mc.node.id) else {
      continue;
    };
    let pal = theme.tone(mc.tone);
    render_class_card(
      &mut canvas,
      mc,
      rect,
      pal,
      vis_style,
      theme,
      text_engine,
      mode,
    );
  }
  canvas.push_raw("  </g>\n");

  // 3. UML Relationships with authentic UML markers.
  let visuals: Vec<CustomEdgeVisual<'_>> = class_diag
    .relations
    .iter()
    .enumerate()
    .map(|(i, rel)| {
      let (default_start, default_end, dashed) = match rel.kind {
        ClassRelationKind::Inheritance => (None, Some("uml-hollow-triangle"), false),
        ClassRelationKind::Realization => (None, Some("uml-hollow-triangle"), true),
        ClassRelationKind::Composition => {
          (Some("uml-filled-diamond"), Some("uml-open-arrow"), false)
        }
        ClassRelationKind::Aggregation => {
          (Some("uml-hollow-diamond"), Some("uml-open-arrow"), false)
        }
        ClassRelationKind::Association => (None, Some("uml-open-arrow"), false),
        ClassRelationKind::Link => (None, None, false),
        ClassRelationKind::Dependency => (None, Some("uml-open-arrow"), true),
      };
      let edge_ov = layout
        .routed_edges
        .get(i)
        .and_then(|re| overrides.edges.get(&re.key));
      let edge_kind = relation_edge_kind(rel.kind);
      let start_marker = match edge_ov.and_then(|o| o.start_marker).or(rel.start_marker) {
        Some(m) => marker_template_for_edge(m, edge_kind),
        None => default_start,
      };
      let end_marker = match edge_ov.and_then(|o| o.end_marker).or(rel.end_marker) {
        Some(m) => marker_template_for_edge(m, edge_kind),
        None => default_end,
      };
      let tone = edge_ov.and_then(|o| o.tone).or(rel.tone);
      let color = edge_ov
        .and_then(|o| o.color.as_deref())
        .or(rel.color.as_deref());
      let flow = EdgeFlowState::resolve(
        edge_ov.and_then(|o| o.animated),
        rel.animated,
        DiagramKind::Class.default_flow_animated(),
      );
      CustomEdgeVisual {
        kind: edge_kind,
        label: formatted_labels[i].as_deref(),
        step: None,
        start_marker,
        end_marker,
        tone,
        color,
        dashed_override: Some(dashed),
        line_style_override: edge_ov.and_then(|o| o.line_style).or(rel.line_style),
        flow,
      }
    })
    .collect();

  canvas.render_routed_edges_custom(&layout.routed_edges, &visuals, theme, text_engine, mode);
  canvas.finish()
}

#[allow(clippy::too_many_arguments)]
fn render_class_card(
  canvas: &mut SvgCanvas,
  mc: &MeasuredClass<'_>,
  rect: Rect,
  pal: &crate::theme::TonePalette,
  vis_style: TextStyle,
  theme: &ResolvedTheme,
  text_engine: &mut TextEngine,
  mode: TextRenderMode,
) {
  let id_esc = xml_escape(&mc.node.id);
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
    hy = (rect.y + mc.header_h).min(rect.bottom()),
    surface = theme.surface,
    bd = pal.border,
    hbg = pal.header_bg,
    acc = pal.accent,
  ));

  // Header text: optional stereotype + bold class name.
  let mut cur_y = rect.y + HEADER_PAD_Y;
  if let Some(st) = &mc.stereotype_shaped {
    canvas.push_raw(&st.render_svg_text(
      (rect.x + CARD_PAD_X) as f32,
      cur_y as f32,
      (rect.w - CARD_PAD_X * 2.0) as f32,
      TextAlign::Center,
      &pal.accent,
      mode,
    ));
    cur_y += f64::from(st.total_height) + 2.0;
  }
  canvas.push_raw(&mc.name_shaped.render_svg_text(
    (rect.x + CARD_PAD_X) as f32,
    cur_y as f32,
    (rect.w - CARD_PAD_X * 2.0) as f32,
    TextAlign::Center,
    &pal.ink,
    mode,
  ));

  let mut div_y = rect.y + mc.header_h;

  // Attributes compartment.
  if !mc.attrs.is_empty() {
    canvas.push_raw(&format!(
      r#"      <line x1="{:.1}" y1="{div_y:.1}" x2="{:.1}" y2="{div_y:.1}" stroke="{}" stroke-width="1"/>"#,
      rect.x,
      rect.right(),
      pal.border
    ));
    canvas.push_raw("\n");
    render_member_rows(
      canvas,
      &mc.attrs,
      rect,
      div_y + SECTION_PAD_Y,
      vis_style,
      theme,
      text_engine,
      mode,
    );
    div_y += mc.attrs_h;
  }

  // Methods compartment.
  if !mc.methods.is_empty() {
    canvas.push_raw(&format!(
      r#"      <line x1="{:.1}" y1="{div_y:.1}" x2="{:.1}" y2="{div_y:.1}" stroke="{}" stroke-width="1"/>"#,
      rect.x,
      rect.right(),
      pal.border
    ));
    canvas.push_raw("\n");
    render_member_rows(
      canvas,
      &mc.methods,
      rect,
      div_y + SECTION_PAD_Y,
      vis_style,
      theme,
      text_engine,
      mode,
    );
  }

  canvas.push_raw("    </g>\n");
}

#[allow(clippy::too_many_arguments)]
fn render_member_rows(
  canvas: &mut SvgCanvas,
  members: &[(&ClassMember, ShapedText)],
  rect: Rect,
  start_y: f64,
  vis_style: TextStyle,
  theme: &ResolvedTheme,
  text_engine: &mut TextEngine,
  mode: TextRenderMode,
) {
  let mut y = start_y;
  let text_x = rect.x + CARD_PAD_X + VIS_COL_W;
  let text_w = (rect.w - CARD_PAD_X * 2.0 - VIS_COL_W).max(40.0);

  for (member, shaped) in members {
    let vis_color = match member.visibility {
      Visibility::Public => &theme.tone(Tone::Green).accent,
      Visibility::Private => &theme.tone(Tone::Red).accent,
      Visibility::Protected => &theme.tone(Tone::Amber).accent,
      Visibility::Package => &theme.tone(Tone::Purple).accent,
    };
    let vis_shaped = text_engine.shape(member.visibility.symbol(), vis_style, None);
    canvas.push_raw(&vis_shaped.render_svg_text(
      (rect.x + CARD_PAD_X) as f32,
      y as f32,
      VIS_COL_W as f32,
      TextAlign::Left,
      vis_color,
      mode,
    ));
    canvas.push_raw(&shaped.render_svg_text(
      text_x as f32,
      y as f32,
      text_w as f32,
      TextAlign::Left,
      &theme.ink,
      mode,
    ));
    if member.is_static {
      let uy = y + f64::from(shaped.total_height) - 1.5;
      canvas.push_raw(&format!(
        r#"      <line x1="{text_x:.1}" y1="{uy:.1}" x2="{:.1}" y2="{uy:.1}" stroke="{}" stroke-width="0.9"/>"#,
        text_x + f64::from(shaped.max_line_width),
        theme.muted
      ));
      canvas.push_raw("\n");
    }
    y += f64::from(shaped.total_height) + MEMBER_ROW_GAP;
  }
}

fn stereotype_badge(stereo: ClassStereotype) -> Option<&'static str> {
  match stereo {
    ClassStereotype::Class => None,
    ClassStereotype::Interface => Some("«interface»"),
    ClassStereotype::Abstract => Some("«abstract»"),
    ClassStereotype::Enum => Some("«enum»"),
    ClassStereotype::Struct => Some("«struct»"),
    ClassStereotype::Trait => Some("«trait»"),
    ClassStereotype::Service => Some("«service»"),
  }
}

fn stereotype_default_tone(stereo: ClassStereotype) -> Option<Tone> {
  match stereo {
    ClassStereotype::Interface | ClassStereotype::Trait => Some(Tone::Purple),
    ClassStereotype::Abstract => Some(Tone::Teal),
    ClassStereotype::Enum => Some(Tone::Amber),
    ClassStereotype::Service => Some(Tone::Green),
    ClassStereotype::Struct => Some(Tone::Blue),
    ClassStereotype::Class => None,
  }
}

fn relation_edge_kind(kind: ClassRelationKind) -> EdgeKind {
  match kind {
    ClassRelationKind::Composition => EdgeKind::Main,
    ClassRelationKind::Realization | ClassRelationKind::Dependency => EdgeKind::Dashed,
    ClassRelationKind::Inheritance
    | ClassRelationKind::Aggregation
    | ClassRelationKind::Association
    | ClassRelationKind::Link => EdgeKind::Normal,
  }
}

fn format_class_relation_label(rel: &ClassRelation) -> Option<String> {
  let lbl = rel
    .label
    .as_deref()
    .map(str::trim)
    .filter(|s| !s.is_empty());
  let fc = rel
    .from_cardinality
    .as_deref()
    .map(str::trim)
    .filter(|s| !s.is_empty());
  let tc = rel
    .to_cardinality
    .as_deref()
    .map(str::trim)
    .filter(|s| !s.is_empty());

  match (fc, lbl, tc) {
    (Some(f), Some(l), Some(t)) => Some(format!("{f} · {l} · {t}")),
    (Some(f), None, Some(t)) => Some(format!("{f} → {t}")),
    (Some(f), Some(l), None) => Some(format!("{f} · {l}")),
    (None, Some(l), Some(t)) => Some(format!("{l} · {t}")),
    (None, Some(l), None) => Some(l.to_owned()),
    (Some(f), None, None) => Some(f.to_owned()),
    (None, None, Some(t)) => Some(t.to_owned()),
    (None, None, None) => None,
  }
}

#[cfg(all(test, feature = "bundled-fonts"))]
mod tests {
  use crate::ir::{Document, ThemePreset};
  use crate::render::Engine;

  const FIXTURE_CLASS: &str = include_str!("../../../../fixtures/class-order-domain.specdraw.yaml");

  #[test]
  fn class_golden_fixture_renders_zero_lint_errors_in_light_and_dark() {
    let mut doc = Document::from_yaml(FIXTURE_CLASS).expect("parse class fixture");
    let mut engine = Engine::bundled();

    for preset in [ThemePreset::EditorialLight, ThemePreset::EditorialDark] {
      doc.theme.preset = preset;
      let rendered = engine.render(&doc).expect("render class");
      assert!(
        rendered.report.ok,
        "class fixture lint errors under {:?}: {:?}",
        preset, rendered.report.diagnostics
      );
      assert_eq!(rendered.report.warning_count, 0);
      assert!(rendered.svg.contains("uml-hollow-triangle"));
      assert!(rendered.svg.contains("uml-filled-diamond"));
      assert!(!rendered.svg.contains("<foreignObject"));
    }
  }
}
