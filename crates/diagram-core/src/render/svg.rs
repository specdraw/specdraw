//! Low-level pure-SVG canvas builder shared across all diagram renderers.
//!
//! Strictly emits standard SVG 1.1/2.0 primitives (`<rect>`, `<path>`, `<line>`,
//! `<circle>`, `<polygon>`, `<ellipse>`, `<text>`, `<tspan>`) — **never**
//! `<foreignObject>`.

use crate::geometry::Rect;
use crate::ir::{EdgeKind, LegendItem, Meta};
use crate::routing::RoutedEdge;
use crate::text::{FontWeight, TextAlign, TextEngine, TextRenderMode, TextStyle, xml_escape};
use crate::theme::{CanvasStyle, ResolvedTheme};

/// Metadata associated with a routed edge for SVG rendering.
#[derive(Debug, Clone)]
pub struct EdgeVisual<'a> {
  pub kind: EdgeKind,
  pub label: Option<&'a str>,
  pub step: Option<u8>,
  pub bidirectional: bool,
}

/// Extended edge visual supporting custom UML / ER start and end SVG marker IDs.
#[derive(Debug, Clone)]
pub struct CustomEdgeVisual<'a> {
  pub kind: EdgeKind,
  pub label: Option<&'a str>,
  pub step: Option<u8>,
  pub start_marker: Option<&'a str>,
  pub end_marker: Option<&'a str>,
  pub stroke_override: Option<&'a str>,
  pub dashed_override: Option<bool>,
}

/// Shared pure-SVG builder with pre-registered shadow filters and directional markers.
pub struct SvgCanvas {
  buf: String,
  pub width: u32,
  pub height: u32,
}

impl SvgCanvas {
  /// Opens a new `<svg>` canvas with accessibility metadata, defs, and background.
  #[must_use]
  pub fn new(width: u32, height: u32, title: &str, desc: &str, theme: &ResolvedTheme) -> Self {
    let mut buf = String::with_capacity(16_384);
    buf.push_str(&format!(
      r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" role="img" aria-label="{aria}">"#,
      aria = xml_escape(title)
    ));
    buf.push('\n');
    buf.push_str(&format!("  <title>{}</title>\n", xml_escape(title)));
    buf.push_str(&format!("  <desc>{}</desc>\n", xml_escape(desc)));

    // Defs: theme-appropriate card shadow, optional backdrop patterns, and directional markers.
    buf.push_str("  <defs>\n");
    match theme.canvas_style {
      CanvasStyle::SketchPaper => {
        // Crisp notebook offset shadow (zero blur for sharp vector ink look).
        buf.push_str(&format!(
          r#"    <filter id="card-shadow" x="-6%" y="-6%" width="118%" height="122%">
      <feDropShadow dx="3" dy="3" stdDeviation="0" flood-color="{}" flood-opacity="{:.2}"/>
    </filter>
    <pattern id="sketch-dots" width="20" height="20" patternUnits="userSpaceOnUse">
      <circle cx="10" cy="10" r="1.0" fill="{}" opacity="0.75"/>
    </pattern>
"#,
          theme.shadow_color, theme.shadow_opacity, theme.border_subtle
        ));
      }
      CanvasStyle::BlueprintGrid => {
        buf.push_str(&format!(
          r#"    <filter id="card-shadow" x="-8%" y="-8%" width="116%" height="122%">
      <feDropShadow dx="0" dy="2" stdDeviation="3" flood-color="{}" flood-opacity="{:.2}"/>
    </filter>
    <pattern id="bp-minor" width="24" height="24" patternUnits="userSpaceOnUse">
      <path d="M 24 0 L 0 0 0 24" fill="none" stroke="{}" stroke-width="0.6" opacity="0.45"/>
    </pattern>
    <pattern id="bp-major" width="120" height="120" patternUnits="userSpaceOnUse">
      <rect width="120" height="120" fill="url(#bp-minor)"/>
      <path d="M 120 0 L 0 0 0 120" fill="none" stroke="{}" stroke-width="1.0" opacity="0.30"/>
    </pattern>
"#,
          theme.shadow_color, theme.shadow_opacity, theme.border_subtle, theme.border
        ));
      }
      CanvasStyle::AcademicPaper => {
        // Zero-opacity shadow filter keeps `filter="url(#card-shadow)"` valid while staying razor-sharp for print.
        buf.push_str(
          r##"    <filter id="card-shadow" x="0%" y="0%" width="100%" height="100%">
      <feDropShadow dx="0" dy="0" stdDeviation="0" flood-color="#000000" flood-opacity="0"/>
    </filter>
"##,
        );
      }
      CanvasStyle::Editorial => {
        buf.push_str(&format!(
          r#"    <filter id="card-shadow" x="-8%" y="-8%" width="116%" height="122%">
      <feDropShadow dx="0" dy="2" stdDeviation="3" flood-color="{}" flood-opacity="{:.2}"/>
    </filter>
"#,
          theme.shadow_color, theme.shadow_opacity
        ));
      }
    }

    for (id, kind) in [
      ("main", EdgeKind::Main),
      ("normal", EdgeKind::Normal),
      ("dashed", EdgeKind::Dashed),
      ("error", EdgeKind::Error),
    ] {
      let color = &theme.edge(kind).stroke;
      buf.push_str(&format!(
        r#"    <marker id="arrow-{id}" viewBox="0 0 10 10" refX="8.5" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
      <path d="M 1 1.6 L 9 5 L 1 8.4 z" fill="{color}"/>
    </marker>
"#
      ));
    }

    // UML Class & ER Crow's-Foot markers.
    let uml_stroke = &theme.edge(EdgeKind::Normal).stroke;
    let uml_fill = &theme.bg;
    let accent_stroke = &theme.edge(EdgeKind::Main).stroke;
    buf.push_str(&format!(
      r#"    <marker id="uml-hollow-triangle" viewBox="0 0 12 12" refX="11" refY="6" markerWidth="10" markerHeight="10" orient="auto-start-reverse">
      <path d="M 1 1.5 L 11 6 L 1 10.5 Z" fill="{uml_fill}" stroke="{uml_stroke}" stroke-width="1.4" stroke-linejoin="round"/>
    </marker>
    <marker id="uml-filled-diamond" viewBox="0 0 14 10" refX="1" refY="5" markerWidth="12" markerHeight="9" orient="auto">
      <path d="M 1 5 L 7 1.2 L 13 5 L 7 8.8 Z" fill="{accent_stroke}" stroke="{accent_stroke}" stroke-width="1.2" stroke-linejoin="round"/>
    </marker>
    <marker id="uml-hollow-diamond" viewBox="0 0 14 10" refX="1" refY="5" markerWidth="12" markerHeight="9" orient="auto">
      <path d="M 1 5 L 7 1.2 L 13 5 L 7 8.8 Z" fill="{uml_fill}" stroke="{uml_stroke}" stroke-width="1.3" stroke-linejoin="round"/>
    </marker>
    <marker id="uml-open-arrow" viewBox="0 0 10 10" refX="8.5" refY="5" markerWidth="8" markerHeight="8" orient="auto-start-reverse">
      <path d="M 1.5 1.8 L 8.8 5 L 1.5 8.2" fill="none" stroke="{uml_stroke}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
    </marker>
    <marker id="er-one" viewBox="0 0 14 12" refX="12" refY="6" markerWidth="12" markerHeight="10" orient="auto-start-reverse">
      <line x1="6" y1="1.5" x2="6" y2="10.5" stroke="{uml_stroke}" stroke-width="1.6" stroke-linecap="round"/>
      <line x1="10" y1="1.5" x2="10" y2="10.5" stroke="{uml_stroke}" stroke-width="1.6" stroke-linecap="round"/>
    </marker>
    <marker id="er-zero-one" viewBox="0 0 16 12" refX="14" refY="6" markerWidth="14" markerHeight="10" orient="auto-start-reverse">
      <circle cx="5" cy="6" r="3.1" fill="{uml_fill}" stroke="{uml_stroke}" stroke-width="1.5"/>
      <line x1="11.5" y1="1.5" x2="11.5" y2="10.5" stroke="{uml_stroke}" stroke-width="1.6" stroke-linecap="round"/>
    </marker>
    <marker id="er-one-more" viewBox="0 0 16 12" refX="14" refY="6" markerWidth="14" markerHeight="10" orient="auto-start-reverse">
      <line x1="4" y1="1.5" x2="4" y2="10.5" stroke="{uml_stroke}" stroke-width="1.6" stroke-linecap="round"/>
      <path d="M 14 1.5 L 5.5 6 L 14 10.5 M 5.5 6 L 14 6" fill="none" stroke="{uml_stroke}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
    </marker>
    <marker id="er-zero-more" viewBox="0 0 18 12" refX="16" refY="6" markerWidth="15" markerHeight="10" orient="auto-start-reverse">
      <circle cx="4.5" cy="6" r="3.0" fill="{uml_fill}" stroke="{uml_stroke}" stroke-width="1.5"/>
      <path d="M 16 1.5 L 8 6 L 16 10.5 M 8 6 L 16 6" fill="none" stroke="{uml_stroke}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
    </marker>
"#
    ));
    buf.push_str("  </defs>\n");

    // Canvas backdrop (+ optional theme drafting pattern / technical frame).
    buf.push_str(&format!(
      r#"  <rect x="0" y="0" width="{width}" height="{height}" fill="{}"/>"#,
      theme.bg
    ));
    buf.push('\n');
    match theme.canvas_style {
      CanvasStyle::BlueprintGrid => {
        buf.push_str(&format!(
          r#"  <rect x="0" y="0" width="{width}" height="{height}" fill="url(#bp-major)"/>
  <rect x="10" y="10" width="{w1}" height="{h1}" fill="none" stroke="{bd}" stroke-width="1.4" opacity="0.7"/>
  <rect x="14" y="14" width="{w2}" height="{h2}" fill="none" stroke="{bd}" stroke-width="0.6" opacity="0.45"/>
"#,
          w1 = width.saturating_sub(20),
          h1 = height.saturating_sub(20),
          w2 = width.saturating_sub(28),
          h2 = height.saturating_sub(28),
          bd = theme.border
        ));
      }
      CanvasStyle::SketchPaper => {
        buf.push_str(&format!(
          r#"  <rect x="0" y="0" width="{width}" height="{height}" fill="url(#sketch-dots)"/>
  <rect x="12" y="12" width="{w1}" height="{h1}" rx="12" fill="none" stroke="{bd}" stroke-width="1.2" stroke-dasharray="10 4 3 4" opacity="0.35"/>
"#,
          w1 = width.saturating_sub(24),
          h1 = height.saturating_sub(24),
          bd = theme.border
        ));
      }
      CanvasStyle::AcademicPaper => {
        buf.push_str(&format!(
          r#"  <rect x="8" y="8" width="{w1}" height="{h1}" fill="none" stroke="{bd}" stroke-width="0.9"/>
"#,
          w1 = width.saturating_sub(16),
          h1 = height.saturating_sub(16),
          bd = theme.border_subtle
        ));
      }
      CanvasStyle::Editorial => {}
    }

    Self { buf, width, height }
  }

  /// Appends raw SVG markup inside the document.
  pub fn push_raw(&mut self, fragment: &str) {
    self.buf.push_str(fragment);
  }

  /// Renders the editorial document header (`meta.title` + optional `meta.subtitle`)
  /// and returns the Y coordinate where the main diagram body should begin.
  pub fn render_header(
    &mut self,
    meta: &Meta,
    padding: f64,
    theme: &ResolvedTheme,
    text_engine: &mut TextEngine,
    mode: TextRenderMode,
  ) -> f64 {
    let inner_w = (f64::from(self.width) - padding * 2.0).max(200.0) as f32;
    let title_style = TextStyle::sans(
      theme.typography.doc_title_size,
      theme.typography.doc_title_line_height,
      FontWeight::Bold,
    );
    let shaped_title = text_engine.shape(&meta.title, title_style, Some(inner_w));
    let title_top = padding - 4.0;
    self.buf.push_str("  <g class=\"doc-header\">\n");
    self.buf.push_str(&shaped_title.render_svg_text(
      padding as f32,
      title_top as f32,
      inner_w,
      TextAlign::Left,
      &theme.ink,
      mode,
    ));

    let mut cur_y = title_top + f64::from(shaped_title.total_height);

    if let Some(sub) = meta.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
      let sub_style = TextStyle::sans(
        theme.typography.doc_subtitle_size,
        theme.typography.doc_subtitle_line_height,
        FontWeight::Regular,
      );
      let shaped_sub = text_engine.shape(sub, sub_style, Some(inner_w));
      cur_y += 2.0;
      self.buf.push_str(&shaped_sub.render_svg_text(
        padding as f32,
        cur_y as f32,
        inner_w,
        TextAlign::Left,
        &theme.ink_secondary,
        mode,
      ));
      cur_y += f64::from(shaped_sub.total_height);
    }

    // Subtle hairline separator + accent bar below header.
    let rule_y = cur_y + 10.0;
    self.buf.push_str(&format!(
      r#"    <line x1="{padding:.1}" y1="{rule_y:.1}" x2="{:.1}" y2="{rule_y:.1}" stroke="{}" stroke-width="1"/>"#,
      f64::from(self.width) - padding,
      theme.border_subtle
    ));
    buf_nl(&mut self.buf);
    self.buf.push_str(&format!(
      r#"    <rect x="{padding:.1}" y="{:.1}" width="56" height="3" rx="1.5" fill="{}"/>"#,
      rule_y - 1.5,
      theme.accent
    ));
    buf_nl(&mut self.buf);
    self.buf.push_str("  </g>\n");

    rule_y + 18.0
  }

  /// Renders routed orthogonal edges, arrowheads, collision-free pill labels, and step badges.
  pub fn render_routed_edges(
    &mut self,
    routed: &[RoutedEdge],
    visuals: &[EdgeVisual<'_>],
    theme: &ResolvedTheme,
    text_engine: &mut TextEngine,
    mode: TextRenderMode,
  ) {
    let custom: Vec<CustomEdgeVisual<'_>> = visuals
      .iter()
      .map(|v| {
        let marker = edge_marker_id(v.kind);
        CustomEdgeVisual {
          kind: v.kind,
          label: v.label,
          step: v.step,
          start_marker: v.bidirectional.then_some(marker),
          end_marker: Some(marker),
          stroke_override: None,
          dashed_override: None,
        }
      })
      .collect();
    self.render_routed_edges_custom(routed, &custom, theme, text_engine, mode);
  }

  /// Renders routed orthogonal edges with custom SVG start/end markers (e.g. UML & Crow's-Foot).
  pub fn render_routed_edges_custom(
    &mut self,
    routed: &[RoutedEdge],
    visuals: &[CustomEdgeVisual<'_>],
    theme: &ResolvedTheme,
    text_engine: &mut TextEngine,
    mode: TextRenderMode,
  ) {
    // Draw non-main edges first so `main` hot-path wires always sit crisp on top.
    let mut order: Vec<usize> = (0..routed.len()).collect();
    order.sort_by_key(|&i| match visuals.get(i).map(|v| v.kind) {
      Some(EdgeKind::Main) => 2u8,
      Some(EdgeKind::Error) => 1u8,
      _ => 0u8,
    });

    self.buf.push_str("  <g class=\"edges\">\n");
    for &i in &order {
      let edge = &routed[i];
      let Some(vis) = visuals.get(i) else {
        continue;
      };
      let style = theme.edge(vis.kind);
      let stroke = vis.stroke_override.unwrap_or(style.stroke.as_str());
      let dash_opt = match vis.dashed_override {
        Some(true) => Some("6 4"),
        Some(false) => None,
        None => style.dash_array,
      };
      let dash_attr = dash_opt
        .map(|d| format!(r#" stroke-dasharray="{d}""#))
        .unwrap_or_default();
      let start_marker = vis
        .start_marker
        .map(|m| format!(r#" marker-start="url(#{m})""#))
        .unwrap_or_default();
      let end_marker = vis
        .end_marker
        .map(|m| format!(r#" marker-end="url(#{m})""#))
        .unwrap_or_default();

      // Subtle halo behind main edges so crossings read unmistakably cleanly.
      if vis.kind == EdgeKind::Main {
        self.buf.push_str(&format!(
          r#"    <path d="{}" fill="none" stroke="{}" stroke-width="{:.1}" stroke-linecap="round" stroke-linejoin="round" opacity="0.85"/>"#,
          edge.svg_path,
          theme.bg,
          style.stroke_width + 3.0
        ));
        buf_nl(&mut self.buf);
      }

      self.buf.push_str(&format!(
        r#"    <path data-edge="{}" d="{}" fill="none" stroke="{stroke}" stroke-width="{:.1}" stroke-linecap="round" stroke-linejoin="round"{dash_attr}{start_marker}{end_marker}/>"#,
        xml_escape(&edge.key),
        edge.svg_path,
        style.stroke_width
      ));
      buf_nl(&mut self.buf);
    }
    self.buf.push_str("  </g>\n");

    // Draw pill labels & step badges on top of all wires.
    self.buf.push_str("  <g class=\"edge-labels\">\n");
    let label_style = TextStyle::sans(
      theme.typography.edge_label_size,
      theme.typography.edge_label_line_height,
      FontWeight::Regular,
    );
    let badge_style = TextStyle::sans(
      theme.typography.badge_size,
      theme.typography.badge_line_height,
      FontWeight::Bold,
    );

    for &i in &order {
      let edge = &routed[i];
      let Some(vis) = visuals.get(i) else {
        continue;
      };
      let style = theme.edge(vis.kind);

      if let Some(rect) = edge.label_rect
        && let Some(label_text) = vis.label
      {
        let rx = (rect.h * 0.5).min(11.0);
        self.buf.push_str(&format!(
          r#"    <rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{rx:.1}" fill="{}" stroke="{}" stroke-width="1"/>"#,
          rect.x, rect.y, rect.w, rect.h, style.pill_bg, style.pill_border
        ));
        buf_nl(&mut self.buf);

        let text_offset_x = if let Some(step_num) = vis.step {
          let cx = rect.x + 11.0;
          let cy = rect.center_y();
          self.render_step_badge(
            cx,
            cy,
            step_num,
            style.badge_bg.as_str(),
            style.badge_ink.as_str(),
            badge_style,
            text_engine,
            mode,
          );
          22.0
        } else {
          0.0
        };

        let shaped = text_engine.shape(label_text, label_style, None);
        let text_area_x = rect.x + text_offset_x;
        let text_area_w = (rect.w - text_offset_x).max(1.0);
        let text_top = rect.y + (rect.h - f64::from(shaped.total_height)) * 0.5;
        self.buf.push_str(&shaped.render_svg_text(
          text_area_x as f32,
          text_top as f32,
          text_area_w as f32,
          TextAlign::Center,
          &style.pill_ink,
          mode,
        ));
      } else if let (Some(step_num), Some(center)) = (vis.step, edge.badge_center) {
        self.render_step_badge(
          center.x,
          center.y,
          step_num,
          style.badge_bg.as_str(),
          style.badge_ink.as_str(),
          badge_style,
          text_engine,
          mode,
        );
      }
    }
    self.buf.push_str("  </g>\n");
  }

  #[allow(clippy::too_many_arguments)]
  fn render_step_badge(
    &mut self,
    cx: f64,
    cy: f64,
    step_num: u8,
    bg: &str,
    ink: &str,
    badge_style: TextStyle,
    text_engine: &mut TextEngine,
    mode: TextRenderMode,
  ) {
    self.buf.push_str(&format!(
      r#"    <circle cx="{cx:.2}" cy="{cy:.2}" r="8.0" fill="{bg}"/>"#
    ));
    buf_nl(&mut self.buf);
    let num_str = step_num.to_string();
    let shaped = text_engine.shape(&num_str, badge_style, None);
    let top_y = cy - f64::from(shaped.total_height) * 0.5;
    self.buf.push_str(&shaped.render_svg_text(
      (cx - 8.0) as f32,
      top_y as f32,
      16.0,
      TextAlign::Center,
      ink,
      mode,
    ));
  }

  /// Renders a compact bottom-right legend bar.
  pub fn render_legend(
    &mut self,
    items: &[LegendItem],
    padding: f64,
    y: f64,
    theme: &ResolvedTheme,
    text_engine: &mut TextEngine,
    mode: TextRenderMode,
  ) {
    if items.is_empty() {
      return;
    }

    let style = TextStyle::sans(
      theme.typography.edge_label_size,
      theme.typography.edge_label_line_height,
      FontWeight::Regular,
    );

    let mut measured: Vec<(&LegendItem, f64)> = Vec::with_capacity(items.len());
    let mut total_w = 16.0;
    for item in items {
      let (tw, _) = text_engine.measure_natural(&item.label, style);
      let item_w = 24.0 + 6.0 + f64::from(tw) + 18.0;
      total_w += item_w;
      measured.push((item, item_w));
    }

    let bar_h = 28.0;
    let bar_x = (f64::from(self.width) - padding - total_w).max(padding);
    let bar_rect = Rect::new(bar_x, y, total_w, bar_h);

    self.buf.push_str("  <g class=\"legend\">\n");
    self.buf.push_str(&format!(
      r#"    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="8" fill="{}" stroke="{}" stroke-width="1"/>"#,
      bar_rect.x, bar_rect.y, bar_rect.w, bar_rect.h, theme.surface, theme.border_subtle
    ));
    buf_nl(&mut self.buf);

    let mut cur_x = bar_rect.x + 14.0;
    let mid_y = bar_rect.center_y();
    for (item, item_w) in measured {
      let es = theme.edge(item.kind);
      let dash_attr = es
        .dash_array
        .map(|d| format!(r#" stroke-dasharray="{d}""#))
        .unwrap_or_default();
      self.buf.push_str(&format!(
        r#"    <line x1="{cur_x:.1}" y1="{mid_y:.1}" x2="{:.1}" y2="{mid_y:.1}" stroke="{}" stroke-width="{:.1}" stroke-linecap="round"{dash_attr}/>"#,
        cur_x + 22.0,
        es.stroke,
        es.stroke_width
      ));
      buf_nl(&mut self.buf);

      let shaped = text_engine.shape(&item.label, style, None);
      let text_top = bar_rect.y + (bar_h - f64::from(shaped.total_height)) * 0.5;
      self.buf.push_str(&shaped.render_svg_text(
        (cur_x + 28.0) as f32,
        text_top as f32,
        200.0,
        TextAlign::Left,
        &theme.ink_secondary,
        mode,
      ));
      cur_x += item_w;
    }

    self.buf.push_str("  </g>\n");
  }

  /// Finishes and returns the complete SVG document string.
  #[must_use]
  pub fn finish(mut self) -> String {
    self.buf.push_str("</svg>\n");
    self.buf
  }
}

/// Measures a document header's height without emitting SVG, for layout budgeting.
pub fn measure_header_height(
  meta: &Meta,
  canvas_width: u32,
  padding: f64,
  theme: &ResolvedTheme,
  text_engine: &mut TextEngine,
) -> f64 {
  let inner_w = (f64::from(canvas_width) - padding * 2.0).max(200.0) as f32;
  let title_style = TextStyle::sans(
    theme.typography.doc_title_size,
    theme.typography.doc_title_line_height,
    FontWeight::Bold,
  );
  let shaped_title = text_engine.shape(&meta.title, title_style, Some(inner_w));
  let mut cur_y = padding - 4.0 + f64::from(shaped_title.total_height);

  if let Some(sub) = meta.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
    let sub_style = TextStyle::sans(
      theme.typography.doc_subtitle_size,
      theme.typography.doc_subtitle_line_height,
      FontWeight::Regular,
    );
    let shaped_sub = text_engine.shape(sub, sub_style, Some(inner_w));
    cur_y += 2.0 + f64::from(shaped_sub.total_height);
  }

  cur_y + 10.0 + 18.0
}

const fn edge_marker_id(kind: EdgeKind) -> &'static str {
  match kind {
    EdgeKind::Main => "arrow-main",
    EdgeKind::Normal => "arrow-normal",
    EdgeKind::Dashed => "arrow-dashed",
    EdgeKind::Error => "arrow-error",
  }
}

fn buf_nl(buf: &mut String) {
  buf.push('\n');
}
