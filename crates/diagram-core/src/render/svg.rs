//! Low-level pure-SVG canvas builder shared across all diagram renderers.
//!
//! Strictly emits standard SVG 1.1/2.0 primitives (`<rect>`, `<path>`, `<line>`,
//! `<circle>`, `<polygon>`, `<ellipse>`, `<text>`, `<tspan>`) — **never**
//! `<foreignObject>`.

use crate::geometry::Rect;
use crate::ir::{EdgeKind, LegendItem, Meta};
use crate::routing::RoutedEdge;
use crate::text::{FontWeight, TextAlign, TextEngine, TextRenderMode, TextStyle, xml_escape};
use crate::theme::ResolvedTheme;

/// Metadata associated with a routed edge for SVG rendering.
#[derive(Debug, Clone)]
pub struct EdgeVisual<'a> {
  pub kind: EdgeKind,
  pub label: Option<&'a str>,
  pub step: Option<u8>,
  pub bidirectional: bool,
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

    // Defs: subtle card shadow + crisp arrowhead markers for all 4 EdgeKinds.
    buf.push_str("  <defs>\n");
    buf.push_str(&format!(
      r#"    <filter id="card-shadow" x="-8%" y="-8%" width="116%" height="122%">
      <feDropShadow dx="0" dy="2" stdDeviation="3" flood-color="{}" flood-opacity="{:.2}"/>
    </filter>
"#,
      theme.shadow_color, theme.shadow_opacity
    ));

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
    buf.push_str("  </defs>\n");

    // Canvas backdrop.
    buf.push_str(&format!(
      r#"  <rect x="0" y="0" width="{width}" height="{height}" fill="{}"/>"#,
      theme.bg
    ));
    buf.push('\n');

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
      let marker_name = edge_marker_id(vis.kind);
      let dash_attr = style
        .dash_array
        .map(|d| format!(r#" stroke-dasharray="{d}""#))
        .unwrap_or_default();
      let start_marker = if vis.bidirectional {
        format!(r#" marker-start="url(#arrow-{marker_name})""#)
      } else {
        String::new()
      };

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
        r#"    <path data-edge="{}" d="{}" fill="none" stroke="{}" stroke-width="{:.1}" stroke-linecap="round" stroke-linejoin="round"{dash_attr}{start_marker} marker-end="url(#arrow-{marker_name})"/>"#,
        xml_escape(&edge.key),
        edge.svg_path,
        style.stroke,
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
    EdgeKind::Main => "main",
    EdgeKind::Normal => "normal",
    EdgeKind::Dashed => "dashed",
    EdgeKind::Error => "error",
  }
}

fn buf_nl(buf: &mut String) {
  buf.push('\n');
}
