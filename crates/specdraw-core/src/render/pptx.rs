//! Pure-Rust native editable DrawingML vector `.pptx` exporter (ECMA-376 PresentationML).
//!
//! Converts SpecDraw's deterministic pure-SVG output (`<rect>`, `<circle>`, `<ellipse>`,
//! `<line>`, `<polygon>`, `<path>`, `<text>`/`<tspan>`, `<g transform="...">`, and marker
//! references) into native PowerPoint / Keynote / WPS DrawingML shapes, connectors, and
//! editable multi-line text boxes on a 16:9 widescreen slide — with zero rasterization
//! and deterministic PKZIP 2.0 DEFLATE packaging.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::io::Write;

use flate2::Compression;
use flate2::write::DeflateEncoder;
use roxmltree::{Document as XmlDocument, Node as XmlNode};

use crate::render::RenderError;
use crate::text::{SCRIPT_FONT_SCALE, ScriptStyle, xml_escape};

/// Standard PowerPoint 16:9 widescreen slide width in EMU (`13.333 in × 914400`).
pub const SLIDE_WIDTH_EMU: i64 = 12_192_000;
/// Standard PowerPoint 16:9 widescreen slide height in EMU (`7.5 in × 914400`).
pub const SLIDE_HEIGHT_EMU: i64 = 6_858_000;
/// Slide outer margin in EMU (`0.30 in` on all four sides).
const SLIDE_MARGIN_EMU: i64 = 274_320;
/// CSS 96 DPI pixel to EMU conversion (`914400 / 96`).
const EMU_PER_CSS_PX: f64 = 9_525.0;
/// EMU per typographic point (`914400 / 72`).
const EMU_PER_PT: f64 = 12_700.0;

/// Converts a pure-SVG document emitted by SpecDraw into a spec-compliant,
/// editable DrawingML `.pptx` byte buffer.
pub fn svg_to_pptx(svg: &str) -> Result<Vec<u8>, RenderError> {
  svgs_to_pptx(None, &[svg])
}

/// Converts one or more pure-SVG slides emitted by SpecDraw into a spec-compliant,
/// multi-slide editable DrawingML `.pptx` byte buffer (ECMA-376 PresentationML).
///
/// Each SVG becomes an independent 16:9 widescreen slide (`slide1.xml` .. `slideN.xml`)
/// with native editable shapes, connectors, arrowheads, and text boxes.
pub fn svgs_to_pptx(title_override: Option<&str>, svgs: &[&str]) -> Result<Vec<u8>, RenderError> {
  if svgs.is_empty() {
    return Err(RenderError::Pptx(
      "cannot export empty slide list to PPTX".into(),
    ));
  }

  let mut deck_title = title_override
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToOwned::to_owned);
  let mut slides_xml = Vec::with_capacity(svgs.len());

  for svg in svgs {
    let (slide_title, slide_xml) = render_svg_to_slide_xml(svg)?;
    if deck_title.is_none() {
      deck_title = slide_title;
    }
    slides_xml.push(slide_xml);
  }

  let title = deck_title.unwrap_or_else(|| "SpecDraw Diagram".to_owned());
  build_pptx_package_multi(&title, &slides_xml)
}

fn render_svg_to_slide_xml(svg: &str) -> Result<(Option<String>, String), RenderError> {
  let doc = XmlDocument::parse(svg)
    .map_err(|e| RenderError::Pptx(format!("failed to parse SVG for PPTX export: {e}")))?;
  let root = doc.root_element();
  if root.tag_name().name() != "svg" {
    return Err(RenderError::Pptx(format!(
      "expected root <svg> element, found <{}>",
      root.tag_name().name()
    )));
  }

  let (svg_w, svg_h) = extract_svg_dimensions(&root)?;
  let slide_title = extract_svg_title(&root);
  let marker_defs = collect_marker_defs(&root);

  let usable_w = (SLIDE_WIDTH_EMU - SLIDE_MARGIN_EMU * 2) as f64;
  let usable_h = (SLIDE_HEIGHT_EMU - SLIDE_MARGIN_EMU * 2) as f64;
  let scale = (usable_w / svg_w).min(usable_h / svg_h).min(EMU_PER_CSS_PX);
  let scaled_w = svg_w * scale;
  let scaled_h = svg_h * scale;
  let offset_x = ((SLIDE_WIDTH_EMU as f64 - scaled_w) * 0.5).round();
  let offset_y = ((SLIDE_HEIGHT_EMU as f64 - scaled_h) * 0.5).round();

  let mut ctx = SlideBuilder {
    svg_w,
    svg_h,
    scale,
    offset_x,
    offset_y,
    bg_hex: "FFFFFF".to_owned(),
    backdrop_consumed: false,
    next_shape_id: 2,
    marker_defs,
    shapes_xml: String::with_capacity(64 * 1024),
  };

  ctx.walk_children(root, Transform2D::identity(), 1.0, "diagram");

  Ok((slide_title, build_slide_xml(&ctx.bg_hex, &ctx.shapes_xml)))
}

#[derive(Debug, Clone, Copy)]
struct Transform2D {
  a: f64,
  b: f64,
  c: f64,
  d: f64,
  e: f64,
  f: f64,
}

impl Transform2D {
  const fn identity() -> Self {
    Self {
      a: 1.0,
      b: 0.0,
      c: 0.0,
      d: 1.0,
      e: 0.0,
      f: 0.0,
    }
  }

  fn mul(self, rhs: Self) -> Self {
    Self {
      a: self.a * rhs.a + self.c * rhs.b,
      b: self.b * rhs.a + self.d * rhs.b,
      c: self.a * rhs.c + self.c * rhs.d,
      d: self.b * rhs.c + self.d * rhs.d,
      e: self.a * rhs.e + self.c * rhs.f + self.e,
      f: self.b * rhs.e + self.d * rhs.f + self.f,
    }
  }

  fn apply(self, x: f64, y: f64) -> (f64, f64) {
    (
      self.a * x + self.c * y + self.e,
      self.b * x + self.d * y + self.f,
    )
  }

  fn avg_scale(self) -> f64 {
    let sx = self.a.hypot(self.b);
    let sy = self.c.hypot(self.d);
    ((sx + sy) * 0.5).max(1e-6)
  }
}

#[derive(Debug, Clone)]
struct RgbColor {
  hex: String,
  alpha: f64,
}

#[derive(Debug, Clone)]
enum MarkerKind {
  NativeEnd(&'static str, &'static str, &'static str),
  UmlHollowTriangle,
  UmlHollowDiamond,
  Cross,
  ErOne,
  ErZeroOne,
  ErOneMore,
  ErZeroMore,
}

#[derive(Debug, Clone)]
struct MarkerDef {
  kind: MarkerKind,
  stroke_hex: String,
  bg_hex: String,
}

#[derive(Debug, Clone)]
struct TextRun {
  text: String,
  is_mono: bool,
  script: ScriptStyle,
}

#[derive(Debug, Clone)]
struct ParsedTextLine {
  x: f64,
  baseline_y: f64,
  font_size: f64,
  font_weight: u16,
  fill: RgbColor,
  anchor: TextAnchorKind,
  runs: Vec<TextRun>,
  name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextAnchorKind {
  Start,
  Middle,
  End,
}

#[derive(Debug, Clone)]
enum PathOp {
  MoveTo(f64, f64),
  LineTo(f64, f64),
  QuadTo(f64, f64, f64, f64),
  CubicTo(f64, f64, f64, f64, f64, f64),
  Close,
}

struct SlideBuilder {
  svg_w: f64,
  svg_h: f64,
  scale: f64,
  offset_x: f64,
  offset_y: f64,
  bg_hex: String,
  backdrop_consumed: bool,
  next_shape_id: u32,
  marker_defs: HashMap<String, MarkerDef>,
  shapes_xml: String,
}

impl SlideBuilder {
  fn alloc_id(&mut self) -> u32 {
    let id = self.next_shape_id;
    self.next_shape_id = self.next_shape_id.saturating_add(1);
    id
  }

  fn map_x(&self, svg_x: f64) -> i64 {
    (self.offset_x + svg_x * self.scale).round() as i64
  }

  fn map_y(&self, svg_y: f64) -> i64 {
    (self.offset_y + svg_y * self.scale).round() as i64
  }

  fn map_len(&self, svg_len: f64) -> i64 {
    (svg_len * self.scale).round().max(0.0) as i64
  }

  fn walk_children(
    &mut self,
    parent: XmlNode<'_, '_>,
    tx: Transform2D,
    parent_opacity: f64,
    group_name: &str,
  ) {
    let mut pending_texts: Vec<ParsedTextLine> = Vec::new();

    for child in parent.children() {
      if !child.is_element() {
        continue;
      }
      let tag = child.tag_name().name();
      if matches!(tag, "defs" | "style" | "title" | "desc" | "metadata") {
        continue;
      }

      if tag == "text" {
        if let Some(parsed) = parse_text_element(&child, tx, parent_opacity, group_name) {
          if let Some(last) = pending_texts.last()
            && !can_group_text_lines(last, &parsed)
          {
            self.flush_text_group(&pending_texts);
            pending_texts.clear();
          }
          pending_texts.push(parsed);
        }
        continue;
      }

      if !pending_texts.is_empty() {
        self.flush_text_group(&pending_texts);
        pending_texts.clear();
      }

      if should_skip_element(&child) {
        continue;
      }

      let elem_opacity = parent_opacity * parse_opacity_attr(&child, "opacity");
      let local_tx = child
        .attribute("transform")
        .map(parse_transform_attr)
        .unwrap_or_else(Transform2D::identity);
      let combined_tx = tx.mul(local_tx);
      let name = semantic_name_for_node(&child, group_name);

      match tag {
        "g" => self.walk_children(child, combined_tx, elem_opacity, &name),
        "rect" => self.emit_rect(&child, combined_tx, elem_opacity, &name),
        "circle" => self.emit_circle(&child, combined_tx, elem_opacity, &name),
        "ellipse" => self.emit_ellipse(&child, combined_tx, elem_opacity, &name),
        "line" => self.emit_line(&child, combined_tx, elem_opacity, &name),
        "polygon" => self.emit_polygon(&child, combined_tx, elem_opacity, &name),
        "polyline" => self.emit_polyline(&child, combined_tx, elem_opacity, &name),
        "path" => self.emit_path(&child, combined_tx, elem_opacity, &name),
        _ => {}
      }
    }

    if !pending_texts.is_empty() {
      self.flush_text_group(&pending_texts);
    }
  }

  fn emit_rect(&mut self, node: &XmlNode<'_, '_>, tx: Transform2D, opacity: f64, name: &str) {
    let x = parse_f64_attr(node, "x").unwrap_or(0.0);
    let y = parse_f64_attr(node, "y").unwrap_or(0.0);
    let w = parse_f64_attr(node, "width").unwrap_or(0.0);
    let h = parse_f64_attr(node, "height").unwrap_or(0.0);
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
      return;
    }

    let raw_fill = node.attribute("fill").unwrap_or("none");
    if raw_fill.trim().starts_with("url(") {
      return;
    }

    // Promote the full-canvas backdrop <rect> to native PowerPoint slide background.
    if !self.backdrop_consumed
      && x.abs() < 1.0
      && y.abs() < 1.0
      && (w - self.svg_w).abs() < 1.5
      && (h - self.svg_h).abs() < 1.5
      && node.attribute("stroke").is_none()
      && let Some(bg) = parse_color(raw_fill, 1.0)
    {
      self.bg_hex = bg.hex;
      self.backdrop_consumed = true;
      return;
    }

    let fill = parse_fill(node, opacity);
    let stroke = parse_stroke(node, opacity, tx.avg_scale());
    if fill.is_none() && stroke.is_none() {
      return;
    }

    let (x0, y0) = tx.apply(x, y);
    let (x1, y1) = tx.apply(x + w, y + h);
    let min_x = x0.min(x1);
    let min_y = y0.min(y1);
    let rw = (x1 - x0).abs();
    let rh = (y1 - y0).abs();

    let rx = parse_f64_attr(node, "rx")
      .or_else(|| parse_f64_attr(node, "ry"))
      .unwrap_or(0.0)
      * tx.avg_scale();
    let geom_xml = if rx > 0.5 && rw > 0.5 && rh > 0.5 {
      let adj = ((rx / rw.min(rh)) * 100_000.0).round().clamp(0.0, 50_000.0) as i64;
      format!(
        r#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val {adj}"/></a:avLst></a:prstGeom>"#
      )
    } else {
      r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#.to_owned()
    };

    let id = self.alloc_id();
    let off_x = self.map_x(min_x);
    let off_y = self.map_y(min_y);
    let ext_cx = self.map_len(rw).max(1);
    let ext_cy = self.map_len(rh).max(1);
    let fill_xml = format_fill_xml(fill.as_ref());
    let ln_xml = format_line_xml(stroke.as_ref(), self.scale, None, None);

    self.shapes_xml.push_str(&format!(
      r#"      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="{id}" name="{name}"/>
          <p:cNvSpPr/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="{off_x}" y="{off_y}"/><a:ext cx="{ext_cx}" cy="{ext_cy}"/></a:xfrm>
          {geom_xml}
          {fill_xml}
          {ln_xml}
        </p:spPr>
      </p:sp>
"#,
      name = xml_escape(name),
    ));
  }

  fn emit_circle(&mut self, node: &XmlNode<'_, '_>, tx: Transform2D, opacity: f64, name: &str) {
    let cx = parse_f64_attr(node, "cx").unwrap_or(0.0);
    let cy = parse_f64_attr(node, "cy").unwrap_or(0.0);
    let r = parse_f64_attr(node, "r").unwrap_or(0.0);
    if !r.is_finite() || r <= 0.0 {
      return;
    }
    self.emit_ellipse_geom(node, tx, opacity, name, cx, cy, r, r);
  }

  fn emit_ellipse(&mut self, node: &XmlNode<'_, '_>, tx: Transform2D, opacity: f64, name: &str) {
    let cx = parse_f64_attr(node, "cx").unwrap_or(0.0);
    let cy = parse_f64_attr(node, "cy").unwrap_or(0.0);
    let rx = parse_f64_attr(node, "rx").unwrap_or(0.0);
    let ry = parse_f64_attr(node, "ry").unwrap_or(0.0);
    if !rx.is_finite() || !ry.is_finite() || rx <= 0.0 || ry <= 0.0 {
      return;
    }
    self.emit_ellipse_geom(node, tx, opacity, name, cx, cy, rx, ry);
  }

  #[allow(clippy::too_many_arguments)]
  fn emit_ellipse_geom(
    &mut self,
    node: &XmlNode<'_, '_>,
    tx: Transform2D,
    opacity: f64,
    name: &str,
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
  ) {
    let fill = parse_fill(node, opacity);
    let stroke = parse_stroke(node, opacity, tx.avg_scale());
    if fill.is_none() && stroke.is_none() {
      return;
    }

    let (x0, y0) = tx.apply(cx - rx, cy - ry);
    let (x1, y1) = tx.apply(cx + rx, cy + ry);
    let min_x = x0.min(x1);
    let min_y = y0.min(y1);
    let rw = (x1 - x0).abs();
    let rh = (y1 - y0).abs();

    let id = self.alloc_id();
    let off_x = self.map_x(min_x);
    let off_y = self.map_y(min_y);
    let ext_cx = self.map_len(rw).max(1);
    let ext_cy = self.map_len(rh).max(1);
    let fill_xml = format_fill_xml(fill.as_ref());
    let ln_xml = format_line_xml(stroke.as_ref(), self.scale, None, None);

    self.shapes_xml.push_str(&format!(
      r#"      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="{id}" name="{name}"/>
          <p:cNvSpPr/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="{off_x}" y="{off_y}"/><a:ext cx="{ext_cx}" cy="{ext_cy}"/></a:xfrm>
          <a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>
          {fill_xml}
          {ln_xml}
        </p:spPr>
      </p:sp>
"#,
      name = xml_escape(name),
    ));
  }

  fn emit_line(&mut self, node: &XmlNode<'_, '_>, tx: Transform2D, opacity: f64, name: &str) {
    let x1 = parse_f64_attr(node, "x1").unwrap_or(0.0);
    let y1 = parse_f64_attr(node, "y1").unwrap_or(0.0);
    let x2 = parse_f64_attr(node, "x2").unwrap_or(0.0);
    let y2 = parse_f64_attr(node, "y2").unwrap_or(0.0);
    let Some(stroke) = parse_stroke(node, opacity, tx.avg_scale()) else {
      return;
    };

    let (ax, ay) = tx.apply(x1, y1);
    let (bx, by) = tx.apply(x2, y2);
    let dx = bx - ax;
    let dy = by - ay;
    let len = dx.hypot(dy);
    if !len.is_finite() || len < 0.05 {
      return;
    }

    let start_marker = extract_marker_ref(node, "marker-start").and_then(|id| {
      self
        .marker_defs
        .get(id)
        .cloned()
        .or_else(|| infer_marker_def_from_id(id, &stroke.color.hex, &self.bg_hex))
    });
    let end_marker = extract_marker_ref(node, "marker-end").and_then(|id| {
      self
        .marker_defs
        .get(id)
        .cloned()
        .or_else(|| infer_marker_def_from_id(id, &stroke.color.hex, &self.bg_hex))
    });

    let native_head = start_marker.as_ref().and_then(|m| match m.kind {
      MarkerKind::NativeEnd(t, w, l) => Some((t, w, l)),
      _ => None,
    });
    let native_tail = end_marker.as_ref().and_then(|m| match m.kind {
      MarkerKind::NativeEnd(t, w, l) => Some((t, w, l)),
      _ => None,
    });

    let min_x = ax.min(bx);
    let min_y = ay.min(by);
    let off_x = self.map_x(min_x);
    let off_y = self.map_y(min_y);
    let ext_cx = self.map_len((bx - ax).abs());
    let ext_cy = self.map_len((by - ay).abs());
    let flip_h = if bx < ax { r#" flipH="1""# } else { "" };
    let flip_v = if by < ay { r#" flipV="1""# } else { "" };

    let id = self.alloc_id();
    let ln_xml = format_line_xml(Some(&stroke), self.scale, native_head, native_tail);

    self.shapes_xml.push_str(&format!(
      r#"      <p:cxnSp>
        <p:nvCxnSpPr>
          <p:cNvPr id="{id}" name="{name}"/>
          <p:cNvCxnSpPr/>
          <p:nvPr/>
        </p:nvCxnSpPr>
        <p:spPr>
          <a:xfrm{flip_h}{flip_v}><a:off x="{off_x}" y="{off_y}"/><a:ext cx="{ext_cx}" cy="{ext_cy}"/></a:xfrm>
          <a:prstGeom prst="line"><a:avLst/></a:prstGeom>
          {ln_xml}
        </p:spPr>
      </p:cxnSp>
"#,
      name = xml_escape(name),
    ));

    let ux = dx / len;
    let uy = dy / len;
    if let Some(m) = start_marker.as_ref()
      && native_head.is_none()
    {
      self.emit_custom_marker(m, ax, ay, -ux, -uy, stroke.width, stroke.color.alpha, name);
    }
    if let Some(m) = end_marker.as_ref()
      && native_tail.is_none()
    {
      self.emit_custom_marker(m, bx, by, ux, uy, stroke.width, stroke.color.alpha, name);
    }
  }

  fn emit_polygon(&mut self, node: &XmlNode<'_, '_>, tx: Transform2D, opacity: f64, name: &str) {
    let Some(pts_raw) = node.attribute("points") else {
      return;
    };
    let pts = parse_points_list(pts_raw);
    if pts.len() < 2 {
      return;
    }
    let mut ops = Vec::with_capacity(pts.len() + 1);
    for (idx, (px, py)) in pts.into_iter().enumerate() {
      let (tx_x, tx_y) = tx.apply(px, py);
      if idx == 0 {
        ops.push(PathOp::MoveTo(tx_x, tx_y));
      } else {
        ops.push(PathOp::LineTo(tx_x, tx_y));
      }
    }
    ops.push(PathOp::Close);
    let fill = parse_fill(node, opacity);
    let stroke = parse_stroke(node, opacity, tx.avg_scale());
    self.emit_custom_path_ops(&ops, fill.as_ref(), stroke.as_ref(), None, None, name);
  }

  fn emit_polyline(&mut self, node: &XmlNode<'_, '_>, tx: Transform2D, opacity: f64, name: &str) {
    let Some(pts_raw) = node.attribute("points") else {
      return;
    };
    let pts = parse_points_list(pts_raw);
    if pts.len() < 2 {
      return;
    }
    let mut ops = Vec::with_capacity(pts.len());
    for (idx, (px, py)) in pts.into_iter().enumerate() {
      let (tx_x, tx_y) = tx.apply(px, py);
      if idx == 0 {
        ops.push(PathOp::MoveTo(tx_x, tx_y));
      } else {
        ops.push(PathOp::LineTo(tx_x, tx_y));
      }
    }
    let fill = parse_fill(node, opacity);
    let stroke = parse_stroke(node, opacity, tx.avg_scale());
    self.emit_custom_path_ops(&ops, fill.as_ref(), stroke.as_ref(), None, None, name);
  }

  fn emit_path(&mut self, node: &XmlNode<'_, '_>, tx: Transform2D, opacity: f64, name: &str) {
    let Some(d) = node.attribute("d") else {
      return;
    };
    let ops = parse_svg_path(d, tx);
    if ops.is_empty() {
      return;
    }
    let fill = parse_fill(node, opacity);
    let stroke = parse_stroke(node, opacity, tx.avg_scale());
    if fill.is_none() && stroke.is_none() {
      return;
    }

    let fallback_stroke_hex = stroke
      .as_ref()
      .map(|s| s.color.hex.as_str())
      .unwrap_or("334155");
    let start_marker = extract_marker_ref(node, "marker-start").and_then(|id| {
      self
        .marker_defs
        .get(id)
        .cloned()
        .or_else(|| infer_marker_def_from_id(id, fallback_stroke_hex, &self.bg_hex))
    });
    let end_marker = extract_marker_ref(node, "marker-end").and_then(|id| {
      self
        .marker_defs
        .get(id)
        .cloned()
        .or_else(|| infer_marker_def_from_id(id, fallback_stroke_hex, &self.bg_hex))
    });

    let native_head = start_marker.as_ref().and_then(|m| match m.kind {
      MarkerKind::NativeEnd(t, w, l) => Some((t, w, l)),
      _ => None,
    });
    let native_tail = end_marker.as_ref().and_then(|m| match m.kind {
      MarkerKind::NativeEnd(t, w, l) => Some((t, w, l)),
      _ => None,
    });

    self.emit_custom_path_ops(
      &ops,
      fill.as_ref(),
      stroke.as_ref(),
      native_head,
      native_tail,
      name,
    );

    if let Some(stroke_style) = stroke.as_ref() {
      let (start_tan, end_tan) = path_endpoint_tangents(&ops);
      if let Some(m) = start_marker.as_ref()
        && native_head.is_none()
        && let Some((sx, sy, ux, uy)) = start_tan
      {
        self.emit_custom_marker(
          m,
          sx,
          sy,
          -ux,
          -uy,
          stroke_style.width,
          stroke_style.color.alpha,
          name,
        );
      }
      if let Some(m) = end_marker.as_ref()
        && native_tail.is_none()
        && let Some((ex, ey, ux, uy)) = end_tan
      {
        self.emit_custom_marker(
          m,
          ex,
          ey,
          ux,
          uy,
          stroke_style.width,
          stroke_style.color.alpha,
          name,
        );
      }
    }
  }

  #[allow(clippy::too_many_arguments)]
  fn emit_custom_path_ops(
    &mut self,
    ops: &[PathOp],
    fill: Option<&RgbColor>,
    stroke: Option<&StrokeStyle>,
    native_head: Option<(&'static str, &'static str, &'static str)>,
    native_tail: Option<(&'static str, &'static str, &'static str)>,
    name: &str,
  ) {
    if fill.is_none() && stroke.is_none() {
      return;
    }

    let Some((min_x, min_y, max_x, max_y)) = path_ops_bounds(ops) else {
      return;
    };
    let bw = (max_x - min_x).max(0.0);
    let bh = (max_y - min_y).max(0.0);
    let off_x = self.map_x(min_x);
    let off_y = self.map_y(min_y);
    let ext_cx = self.map_len(bw).max(1);
    let ext_cy = self.map_len(bh).max(1);

    // Local integer path coordinate grid matching EMU box size (minimum 1×1 to avoid /0).
    let path_w = ext_cx;
    let path_h = ext_cy;
    let map_local_x = |x: f64| -> i64 {
      if bw < 1e-6 {
        0
      } else {
        (((x - min_x) / bw) * (path_w as f64))
          .round()
          .clamp(0.0, path_w as f64) as i64
      }
    };
    let map_local_y = |y: f64| -> i64 {
      if bh < 1e-6 {
        0
      } else {
        (((y - min_y) / bh) * (path_h as f64))
          .round()
          .clamp(0.0, path_h as f64) as i64
      }
    };

    let mut path_cmds = String::with_capacity(ops.len() * 48);
    for op in ops {
      match *op {
        PathOp::MoveTo(x, y) => {
          path_cmds.push_str(&format!(
            r#"<a:moveTo><a:pt x="{}" y="{}"/></a:moveTo>"#,
            map_local_x(x),
            map_local_y(y)
          ));
        }
        PathOp::LineTo(x, y) => {
          path_cmds.push_str(&format!(
            r#"<a:lnTo><a:pt x="{}" y="{}"/></a:lnTo>"#,
            map_local_x(x),
            map_local_y(y)
          ));
        }
        PathOp::QuadTo(cx, cy, x, y) => {
          path_cmds.push_str(&format!(
            r#"<a:quadBezTo><a:pt x="{}" y="{}"/><a:pt x="{}" y="{}"/></a:quadBezTo>"#,
            map_local_x(cx),
            map_local_y(cy),
            map_local_x(x),
            map_local_y(y)
          ));
        }
        PathOp::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
          path_cmds.push_str(&format!(
            r#"<a:cubicBezTo><a:pt x="{}" y="{}"/><a:pt x="{}" y="{}"/><a:pt x="{}" y="{}"/></a:cubicBezTo>"#,
            map_local_x(c1x),
            map_local_y(c1y),
            map_local_x(c2x),
            map_local_y(c2y),
            map_local_x(x),
            map_local_y(y)
          ));
        }
        PathOp::Close => {
          path_cmds.push_str("<a:close/>");
        }
      }
    }

    let path_fill_attr = if fill.is_none() {
      r#" fill="none""#
    } else {
      ""
    };
    let fill_xml = format_fill_xml(fill);
    let ln_xml = format_line_xml(stroke, self.scale, native_head, native_tail);
    let id = self.alloc_id();

    self.shapes_xml.push_str(&format!(
      r#"      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="{id}" name="{name}"/>
          <p:cNvSpPr/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="{off_x}" y="{off_y}"/><a:ext cx="{ext_cx}" cy="{ext_cy}"/></a:xfrm>
          <a:custGeom>
            <a:avLst/>
            <a:gdLst/>
            <a:ahLst/>
            <a:cxnLst/>
            <a:rect l="0" t="0" r="r" b="b"/>
            <a:pathLst>
              <a:path w="{path_w}" h="{path_h}"{path_fill_attr}>{path_cmds}</a:path>
            </a:pathLst>
          </a:custGeom>
          {fill_xml}
          {ln_xml}
        </p:spPr>
      </p:sp>
"#,
      name = xml_escape(name),
    ));
  }

  /// Synthesizes crisp vector markers for UML / ER arrowheads that DrawingML `<a:tailEnd>`
  /// cannot natively represent (hollow triangle, hollow diamond, cross, ER crow's-foot).
  #[allow(clippy::too_many_arguments)]
  fn emit_custom_marker(
    &mut self,
    marker: &MarkerDef,
    tip_x: f64,
    tip_y: f64,
    dir_x: f64,
    dir_y: f64,
    edge_sw: f64,
    alpha: f64,
    edge_name: &str,
  ) {
    // Perpendicular unit vector (-dir_y, dir_x).
    let px = -dir_y;
    let py = dir_x;
    // Transform local marker coordinates: `along` backward from tip (positive = back along line),
    // `perp` perpendicular to line.
    let pt = |along_back: f64, perp: f64| -> (f64, f64) {
      (
        tip_x - dir_x * along_back + px * perp,
        tip_y - dir_y * along_back + py * perp,
      )
    };
    let eff_alpha = alpha.clamp(0.0, 1.0);
    let stroke = StrokeStyle {
      color: RgbColor {
        hex: marker.stroke_hex.clone(),
        alpha: eff_alpha,
      },
      width: edge_sw.clamp(1.3, 2.0),
      dash: None,
    };
    let bg_fill = RgbColor {
      hex: marker.bg_hex.clone(),
      alpha: eff_alpha,
    };
    let mname = format!("{edge_name}:marker");

    match marker.kind {
      MarkerKind::UmlHollowTriangle => {
        let (x0, y0) = pt(0.0, 0.0);
        let (x1, y1) = pt(11.0, -5.0);
        let (x2, y2) = pt(11.0, 5.0);
        let ops = vec![
          PathOp::MoveTo(x0, y0),
          PathOp::LineTo(x1, y1),
          PathOp::LineTo(x2, y2),
          PathOp::Close,
        ];
        self.emit_custom_path_ops(&ops, Some(&bg_fill), Some(&stroke), None, None, &mname);
      }
      MarkerKind::UmlHollowDiamond => {
        let (x0, y0) = pt(0.0, 0.0);
        let (x1, y1) = pt(6.5, -4.2);
        let (x2, y2) = pt(13.0, 0.0);
        let (x3, y3) = pt(6.5, 4.2);
        let ops = vec![
          PathOp::MoveTo(x0, y0),
          PathOp::LineTo(x1, y1),
          PathOp::LineTo(x2, y2),
          PathOp::LineTo(x3, y3),
          PathOp::Close,
        ];
        self.emit_custom_path_ops(&ops, Some(&bg_fill), Some(&stroke), None, None, &mname);
      }
      MarkerKind::Cross => {
        let (a0x, a0y) = pt(2.0, -4.2);
        let (a1x, a1y) = pt(10.0, 4.2);
        let (b0x, b0y) = pt(2.0, 4.2);
        let (b1x, b1y) = pt(10.0, -4.2);
        let ops = vec![
          PathOp::MoveTo(a0x, a0y),
          PathOp::LineTo(a1x, a1y),
          PathOp::MoveTo(b0x, b0y),
          PathOp::LineTo(b1x, b1y),
        ];
        self.emit_custom_path_ops(&ops, None, Some(&stroke), None, None, &mname);
      }
      MarkerKind::ErOne => {
        let (a0x, a0y) = pt(3.0, -5.0);
        let (a1x, a1y) = pt(3.0, 5.0);
        let (b0x, b0y) = pt(7.5, -5.0);
        let (b1x, b1y) = pt(7.5, 5.0);
        let ops = vec![
          PathOp::MoveTo(a0x, a0y),
          PathOp::LineTo(a1x, a1y),
          PathOp::MoveTo(b0x, b0y),
          PathOp::LineTo(b1x, b1y),
        ];
        self.emit_custom_path_ops(&ops, None, Some(&stroke), None, None, &mname);
      }
      MarkerKind::ErZeroOne => {
        let (a0x, a0y) = pt(3.0, -5.0);
        let (a1x, a1y) = pt(3.0, 5.0);
        let ops = vec![PathOp::MoveTo(a0x, a0y), PathOp::LineTo(a1x, a1y)];
        self.emit_custom_path_ops(&ops, None, Some(&stroke), None, None, &mname);
        let (cx, cy) = pt(10.0, 0.0);
        self.emit_synthetic_circle(cx, cy, 3.3, Some(&bg_fill), Some(&stroke), &mname);
      }
      MarkerKind::ErOneMore => {
        let (f0x, f0y) = pt(0.5, -5.0);
        let (fx, fy) = pt(9.0, 0.0);
        let (f1x, f1y) = pt(0.5, 5.0);
        let (t0x, t0y) = pt(10.5, -5.0);
        let (t1x, t1y) = pt(10.5, 5.0);
        let ops = vec![
          PathOp::MoveTo(f0x, f0y),
          PathOp::LineTo(fx, fy),
          PathOp::LineTo(f1x, f1y),
          PathOp::MoveTo(t0x, t0y),
          PathOp::LineTo(t1x, t1y),
        ];
        self.emit_custom_path_ops(&ops, None, Some(&stroke), None, None, &mname);
      }
      MarkerKind::ErZeroMore => {
        let (f0x, f0y) = pt(0.5, -5.0);
        let (fx, fy) = pt(9.0, 0.0);
        let (f1x, f1y) = pt(0.5, 5.0);
        let ops = vec![
          PathOp::MoveTo(f0x, f0y),
          PathOp::LineTo(fx, fy),
          PathOp::LineTo(f1x, f1y),
        ];
        self.emit_custom_path_ops(&ops, None, Some(&stroke), None, None, &mname);
        let (cx, cy) = pt(13.0, 0.0);
        self.emit_synthetic_circle(cx, cy, 3.3, Some(&bg_fill), Some(&stroke), &mname);
      }
      MarkerKind::NativeEnd(..) => {}
    }
  }

  fn emit_synthetic_circle(
    &mut self,
    cx: f64,
    cy: f64,
    r: f64,
    fill: Option<&RgbColor>,
    stroke: Option<&StrokeStyle>,
    name: &str,
  ) {
    let id = self.alloc_id();
    let off_x = self.map_x(cx - r);
    let off_y = self.map_y(cy - r);
    let ext = self.map_len(r * 2.0).max(1);
    let fill_xml = format_fill_xml(fill);
    let ln_xml = format_line_xml(stroke, self.scale, None, None);
    self.shapes_xml.push_str(&format!(
      r#"      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="{id}" name="{name}"/>
          <p:cNvSpPr/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="{off_x}" y="{off_y}"/><a:ext cx="{ext}" cy="{ext}"/></a:xfrm>
          <a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>
          {fill_xml}
          {ln_xml}
        </p:spPr>
      </p:sp>
"#,
      name = xml_escape(name),
    ));
  }

  fn flush_text_group(&mut self, lines: &[ParsedTextLine]) {
    let Some(first) = lines.first() else {
      return;
    };
    let Some(last) = lines.last() else {
      return;
    };

    let font_size = first.font_size.max(4.0);
    let mut min_left = f64::INFINITY;
    let mut max_right = f64::NEG_INFINITY;
    let mut lefts = Vec::with_capacity(lines.len());
    let mut centers = Vec::with_capacity(lines.len());
    let mut rights = Vec::with_capacity(lines.len());

    for line in lines {
      let est_w = estimate_text_line_width(&line.runs, line.font_size, line.font_weight);
      let (l, r) = match line.anchor {
        TextAnchorKind::Start => (line.x, line.x + est_w),
        TextAnchorKind::Middle => (line.x - est_w * 0.5, line.x + est_w * 0.5),
        TextAnchorKind::End => (line.x - est_w, line.x),
      };
      min_left = min_left.min(l);
      max_right = max_right.max(r);
      lefts.push(l);
      centers.push((l + r) * 0.5);
      rights.push(r);
    }

    let spread = |vals: &[f64]| -> f64 {
      let mut lo = f64::INFINITY;
      let mut hi = f64::NEG_INFINITY;
      for &v in vals {
        lo = lo.min(v);
        hi = hi.max(v);
      }
      hi - lo
    };

    let algn = if lines.len() == 1 {
      match first.anchor {
        TextAnchorKind::Start => "l",
        TextAnchorKind::Middle => "ctr",
        TextAnchorKind::End => "r",
      }
    } else if spread(&lefts) <= 2.5 {
      "l"
    } else if spread(&centers) <= 5.0 {
      "ctr"
    } else if spread(&rights) <= 3.0 {
      "r"
    } else {
      "l"
    };

    // Provide generous horizontal breathing room so Apple Keynote / QuickLook (which wraps
    // text boxes to `ext.cx` even when `wrap="none"`) and PowerPoint never mid-word wrap
    // single-line ALL-CAPS or bold node titles.
    let raw_w = (max_right - min_left).max(font_size * 0.9);
    let cushion = (raw_w * 0.14).max(8.0);
    let (box_x, box_w) = match algn {
      "ctr" => (min_left - cushion * 0.5, raw_w + cushion),
      "r" => (min_left - cushion, raw_w + cushion),
      _ => (min_left, raw_w + cushion),
    };
    let ascender_offset = font_size * 0.88;
    let box_y = first.baseline_y - ascender_offset;
    let line_step = if lines.len() > 1 {
      ((last.baseline_y - first.baseline_y) / ((lines.len() - 1) as f64)).max(font_size * 1.1)
    } else {
      font_size * 1.25
    };
    let box_h = (last.baseline_y - first.baseline_y) + font_size * 1.32;

    let off_x = self.map_x(box_x);
    let off_y = self.map_y(box_y);
    let ext_cx = self.map_len(box_w).max(12_700);
    let ext_cy = self.map_len(box_h).max(12_700);

    let sz_hundredths = ((font_size * self.scale / EMU_PER_PT) * 100.0)
      .round()
      .clamp(400.0, 14_400.0) as u32;
    let ln_spc_hundredths = ((line_step * self.scale / EMU_PER_PT) * 100.0)
      .round()
      .clamp(500.0, 20_000.0) as u32;
    let bold_attr = if first.font_weight >= 600 {
      r#" b="1""#
    } else {
      ""
    };
    let color_fill = format_solid_fill_xml(&first.fill);

    let mut paragraphs_xml = String::with_capacity(lines.len() * 192);
    for line in lines {
      paragraphs_xml.push_str(&format!(
        r#"            <a:p><a:pPr algn="{algn}" marL="0" marR="0" indent="0"><a:lnSpc><a:spcPts val="{ln_spc_hundredths}"/></a:lnSpc><a:spcBef><a:spcPts val="0"/></a:spcBef><a:spcAft><a:spcPts val="0"/></a:spcAft></a:pPr>"#
      ));
      for run in &line.runs {
        if run.text.is_empty() {
          continue;
        }
        let has_cjk = run.text.chars().any(is_cjk_char);
        let (lang, alt_lang) = if has_cjk {
          ("zh-CN", "en-US")
        } else {
          ("en-US", "zh-CN")
        };
        let latin_font = if run.is_mono { "Courier New" } else { "Arial" };
        let ea_font = "PingFang SC";
        let baseline_attr = match run.script {
          ScriptStyle::Normal => "",
          ScriptStyle::Sup => r#" baseline="30000""#,
          ScriptStyle::Sub => r#" baseline="-25000""#,
        };
        paragraphs_xml.push_str(&format!(
          r#"<a:r><a:rPr lang="{lang}" altLang="{alt_lang}" sz="{sz_hundredths}"{bold_attr}{baseline_attr} dirty="0">{color_fill}<a:latin typeface="{latin_font}"/><a:ea typeface="{ea_font}"/><a:cs typeface="{latin_font}"/></a:rPr><a:t>{text}</a:t></a:r>"#,
          text = xml_escape(&run.text),
        ));
      }
      paragraphs_xml.push_str("</a:p>\n");
    }

    let id = self.alloc_id();
    let shape_name = format!("{}:text", first.name);
    self.shapes_xml.push_str(&format!(
      r#"      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="{id}" name="{name}"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="{off_x}" y="{off_y}"/><a:ext cx="{ext_cx}" cy="{ext_cy}"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:noFill/>
          <a:ln><a:noFill/></a:ln>
        </p:spPr>
        <p:txBody>
          <a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0" anchor="t" rtlCol="0"/>
          <a:lstStyle/>
{paragraphs_xml}        </p:txBody>
      </p:sp>
"#,
      name = xml_escape(&shape_name),
    ));
  }
}

#[derive(Debug, Clone)]
struct StrokeStyle {
  color: RgbColor,
  width: f64,
  dash: Option<&'static str>,
}

fn should_skip_element(node: &XmlNode<'_, '_>) -> bool {
  if node.attribute("data-edge-halo").is_some() {
    return true;
  }
  if let Some(cls) = node.attribute("class")
    && cls
      .split_whitespace()
      .any(|c| matches!(c, "specdraw-pulse" | "specdraw-edge-hit"))
  {
    return true;
  }
  if let Some(disp) = node.attribute("display")
    && disp.eq_ignore_ascii_case("none")
  {
    return true;
  }
  false
}

fn semantic_name_for_node(node: &XmlNode<'_, '_>, fallback: &str) -> String {
  for (attr, prefix) in [
    ("data-node", "node"),
    ("data-edge-label", "label"),
    ("data-edge", "edge"),
    ("data-group", "group"),
    ("data-layer", "layer"),
    ("data-participant", "participant"),
  ] {
    if let Some(val) = node.attribute(attr).filter(|s| !s.trim().is_empty()) {
      return format!("{prefix}:{val}");
    }
  }
  if let Some(cls) = node.attribute("class").filter(|s| !s.trim().is_empty()) {
    return cls.to_owned();
  }
  fallback.to_owned()
}

fn extract_svg_dimensions(root: &XmlNode<'_, '_>) -> Result<(f64, f64), RenderError> {
  if let Some(vb) = root.attribute("viewBox") {
    let nums = parse_number_list(vb);
    if nums.len() >= 4 && nums[2] > 0.0 && nums[3] > 0.0 {
      return Ok((nums[2], nums[3]));
    }
  }
  let w = parse_f64_attr(root, "width").unwrap_or(1200.0);
  let h = parse_f64_attr(root, "height").unwrap_or(720.0);
  if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
    return Err(RenderError::Pptx(format!(
      "invalid SVG canvas dimensions ({w}x{h})"
    )));
  }
  Ok((w, h))
}

fn extract_svg_title(root: &XmlNode<'_, '_>) -> Option<String> {
  root
    .children()
    .find(|c| c.is_element() && c.tag_name().name() == "title")
    .and_then(|n| n.text())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToOwned::to_owned)
}

fn collect_marker_defs(root: &XmlNode<'_, '_>) -> HashMap<String, MarkerDef> {
  let mut defs = HashMap::new();
  for desc in root.descendants() {
    if !desc.is_element() || desc.tag_name().name() != "marker" {
      continue;
    }
    let Some(id) = desc.attribute("id") else {
      continue;
    };
    let mut stroke_hex = "334155".to_owned();
    let mut bg_hex = "FFFFFF".to_owned();
    for child in desc.descendants() {
      if !child.is_element() {
        continue;
      }
      if let Some(st) = child.attribute("stroke").and_then(|v| parse_color(v, 1.0)) {
        stroke_hex = st.hex;
      }
      if let Some(fl) = child.attribute("fill").and_then(|v| parse_color(v, 1.0)) {
        if child.attribute("stroke").is_some() {
          bg_hex = fl.hex;
        } else {
          stroke_hex = fl.hex;
        }
      }
    }
    if let Some(mdef) = infer_marker_def_from_id(id, &stroke_hex, &bg_hex) {
      defs.insert(id.to_owned(), mdef);
    }
  }
  defs
}

fn infer_marker_def_from_id(id: &str, stroke_hex: &str, bg_hex: &str) -> Option<MarkerDef> {
  let kind = if id.starts_with("arrow-") {
    MarkerKind::NativeEnd("triangle", "med", "med")
  } else if id.starts_with("uml-open-arrow") {
    MarkerKind::NativeEnd("arrow", "med", "med")
  } else if id.starts_with("uml-filled-diamond") {
    MarkerKind::NativeEnd("diamond", "med", "med")
  } else if id.starts_with("marker-dot") {
    MarkerKind::NativeEnd("oval", "sm", "sm")
  } else if id.starts_with("uml-hollow-triangle") {
    MarkerKind::UmlHollowTriangle
  } else if id.starts_with("uml-hollow-diamond") {
    MarkerKind::UmlHollowDiamond
  } else if id.starts_with("marker-cross") {
    MarkerKind::Cross
  } else if id.starts_with("er-zero-more") {
    MarkerKind::ErZeroMore
  } else if id.starts_with("er-one-more") {
    MarkerKind::ErOneMore
  } else if id.starts_with("er-zero-one") {
    MarkerKind::ErZeroOne
  } else if id.starts_with("er-one") {
    MarkerKind::ErOne
  } else {
    return None;
  };
  Some(MarkerDef {
    kind,
    stroke_hex: stroke_hex.to_owned(),
    bg_hex: bg_hex.to_owned(),
  })
}

fn extract_marker_ref<'a>(node: &'a XmlNode<'a, 'a>, attr: &str) -> Option<&'a str> {
  let raw = node.attribute(attr)?.trim();
  let inner = raw.strip_prefix("url(#")?.strip_suffix(')')?;
  if inner.is_empty() { None } else { Some(inner) }
}

fn parse_text_element(
  node: &XmlNode<'_, '_>,
  tx: Transform2D,
  parent_opacity: f64,
  group_name: &str,
) -> Option<ParsedTextLine> {
  let raw_x = parse_f64_attr(node, "x").unwrap_or(0.0);
  let raw_y = parse_f64_attr(node, "y").unwrap_or(0.0);
  let (x, baseline_y) = tx.apply(raw_x, raw_y);
  let font_size = parse_f64_attr(node, "font-size").unwrap_or(13.0) * tx.avg_scale();
  let font_weight = node
    .attribute("font-weight")
    .map(|w| {
      if w.eq_ignore_ascii_case("bold") {
        700
      } else {
        w.parse::<u16>().unwrap_or(400)
      }
    })
    .unwrap_or(400);
  let opacity =
    parent_opacity * parse_opacity_attr(node, "opacity") * parse_opacity_attr(node, "fill-opacity");
  let fill = parse_color(node.attribute("fill").unwrap_or("#0F172A"), opacity)?;
  let anchor = match node.attribute("text-anchor").unwrap_or("start") {
    "middle" => TextAnchorKind::Middle,
    "end" => TextAnchorKind::End,
    _ => TextAnchorKind::Start,
  };
  let parent_mono = node
    .attribute("font-family")
    .is_some_and(is_mono_font_family);

  let mut runs: Vec<TextRun> = Vec::new();
  for child in node.children() {
    if child.is_text() {
      if let Some(txt) = child.text()
        && !txt.is_empty()
      {
        push_or_merge_run(&mut runs, txt, parent_mono, ScriptStyle::Normal);
      }
    } else if child.is_element() && child.tag_name().name() == "tspan" {
      let is_mono = child
        .attribute("font-family")
        .map(is_mono_font_family)
        .unwrap_or(parent_mono);
      let script = child
        .attribute("data-script")
        .map(ScriptStyle::parse_svg_attr)
        .unwrap_or_else(|| infer_tspan_script(&child, raw_y, font_size / tx.avg_scale()));
      for gc in child.children() {
        if let Some(txt) = gc.text()
          && !txt.is_empty()
        {
          push_or_merge_run(&mut runs, txt, is_mono, script);
        }
      }
    }
  }
  if runs.iter().all(|r| r.text.trim().is_empty()) {
    return None;
  }
  Some(ParsedTextLine {
    x,
    baseline_y,
    font_size,
    font_weight,
    fill,
    anchor,
    runs,
    name: semantic_name_for_node(node, group_name),
  })
}

fn infer_tspan_script(
  tspan: &XmlNode<'_, '_>,
  parent_raw_y: f64,
  parent_font_size: f64,
) -> ScriptStyle {
  let Some(tspan_y) = parse_f64_attr(tspan, "y") else {
    return ScriptStyle::Normal;
  };
  let smaller = parse_f64_attr(tspan, "font-size").is_some_and(|fs| fs < parent_font_size * 0.9);
  if !smaller {
    return ScriptStyle::Normal;
  }
  let dy = tspan_y - parent_raw_y;
  if dy < -parent_font_size * 0.15 {
    ScriptStyle::Sup
  } else if dy > parent_font_size * 0.10 {
    ScriptStyle::Sub
  } else {
    ScriptStyle::Normal
  }
}

fn push_or_merge_run(runs: &mut Vec<TextRun>, txt: &str, is_mono: bool, script: ScriptStyle) {
  if let Some(last) = runs.last_mut()
    && last.is_mono == is_mono
    && last.script == script
  {
    last.text.push_str(txt);
    return;
  }
  runs.push(TextRun {
    text: txt.to_owned(),
    is_mono,
    script,
  });
}

fn is_mono_font_family(raw: &str) -> bool {
  let lower = raw.to_ascii_lowercase();
  lower.contains("mono") || lower.contains("consolas") || lower.contains("menlo")
}

fn can_group_text_lines(prev: &ParsedTextLine, next: &ParsedTextLine) -> bool {
  let dy = next.baseline_y - prev.baseline_y;
  let same_bold = (prev.font_weight >= 600) == (next.font_weight >= 600);
  dy > 0.5
    && dy <= prev.font_size * 1.9
    && (prev.font_size - next.font_size).abs() <= 0.2
    && same_bold
    && prev.anchor == next.anchor
    && prev.fill.hex == next.fill.hex
    && (prev.fill.alpha - next.fill.alpha).abs() <= 0.02
    && (prev.x - next.x).abs() <= 180.0
}

fn is_cjk_char(ch: char) -> bool {
  matches!(
    ch as u32,
    0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x2FA1F
  )
}

fn estimate_text_line_width(runs: &[TextRun], font_size: f64, font_weight: u16) -> f64 {
  let bold_mul = if font_weight >= 600 { 1.09 } else { 1.0 };
  let mut w = 0.0;
  for run in runs {
    let script_mul = if run.script == ScriptStyle::Normal {
      1.0
    } else {
      f64::from(SCRIPT_FONT_SCALE)
    };
    for ch in run.text.chars() {
      let factor = if run.is_mono {
        if ch.is_ascii() { 0.65 } else { 1.06 }
      } else if !ch.is_ascii() {
        1.06
      } else if ch.is_ascii_uppercase() {
        0.74
      } else if ch.is_ascii_digit() || ch == '_' || ch == '-' {
        0.60
      } else if matches!(ch, 'i' | 'l' | 'I' | '!' | '.' | ',' | ':' | ';' | ' ') {
        0.34
      } else if matches!(ch, 'm' | 'w' | 'M' | 'W') {
        0.84
      } else {
        0.58
      };
      w += font_size * script_mul * factor * bold_mul;
    }
  }
  w
}

fn parse_f64_attr(node: &XmlNode<'_, '_>, name: &str) -> Option<f64> {
  let raw = node.attribute(name)?.trim();
  let stripped = raw.trim_end_matches("px");
  stripped.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn parse_opacity_attr(node: &XmlNode<'_, '_>, name: &str) -> f64 {
  parse_f64_attr(node, name)
    .map(|v| v.clamp(0.0, 1.0))
    .unwrap_or(1.0)
}

fn parse_fill(node: &XmlNode<'_, '_>, parent_opacity: f64) -> Option<RgbColor> {
  let raw = node.attribute("fill")?;
  let op = parent_opacity * parse_opacity_attr(node, "fill-opacity");
  parse_color(raw, op)
}

fn parse_stroke(node: &XmlNode<'_, '_>, parent_opacity: f64, tx_scale: f64) -> Option<StrokeStyle> {
  let raw = node.attribute("stroke")?;
  let op = parent_opacity * parse_opacity_attr(node, "stroke-opacity");
  let color = parse_color(raw, op)?;
  let width = parse_f64_attr(node, "stroke-width").unwrap_or(1.0) * tx_scale;
  if !width.is_finite() || width <= 0.0 {
    return None;
  }
  let dash = node
    .attribute("stroke-dasharray")
    .and_then(classify_dash_preset);
  Some(StrokeStyle { color, width, dash })
}

fn classify_dash_preset(raw: &str) -> Option<&'static str> {
  let nums = parse_number_list(raw);
  if nums.is_empty() {
    return None;
  }
  if nums.len() >= 4 {
    return Some("dashDot");
  }
  if nums[0] <= 2.6 {
    Some("sysDot")
  } else {
    Some("sysDash")
  }
}

fn parse_color(raw: &str, alpha_mul: f64) -> Option<RgbColor> {
  let s = raw.trim();
  if s.is_empty()
    || s.eq_ignore_ascii_case("none")
    || s.eq_ignore_ascii_case("transparent")
    || s.starts_with("url(")
  {
    return None;
  }
  if let Some(hex) = s.strip_prefix('#') {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
      return None;
    }
    match hex.len() {
      3 => {
        let mut out = String::with_capacity(6);
        for ch in hex.chars() {
          let up = ch.to_ascii_uppercase();
          out.push(up);
          out.push(up);
        }
        return Some(RgbColor {
          hex: out,
          alpha: alpha_mul.clamp(0.0, 1.0),
        });
      }
      6 => {
        return Some(RgbColor {
          hex: hex.to_ascii_uppercase(),
          alpha: alpha_mul.clamp(0.0, 1.0),
        });
      }
      8 => {
        let a_byte = u8::from_str_radix(&hex[6..8], 16).ok()?;
        return Some(RgbColor {
          hex: hex[0..6].to_ascii_uppercase(),
          alpha: (f64::from(a_byte) / 255.0 * alpha_mul).clamp(0.0, 1.0),
        });
      }
      _ => return None,
    }
  }
  let lower = s.to_ascii_lowercase();
  if lower == "white" {
    return Some(RgbColor {
      hex: "FFFFFF".to_owned(),
      alpha: alpha_mul.clamp(0.0, 1.0),
    });
  }
  if lower == "black" {
    return Some(RgbColor {
      hex: "000000".to_owned(),
      alpha: alpha_mul.clamp(0.0, 1.0),
    });
  }
  if let Some(inner) = lower
    .strip_prefix("rgba(")
    .or_else(|| lower.strip_prefix("rgb("))
    .and_then(|t| t.strip_suffix(')'))
  {
    let nums = parse_number_list(inner);
    if nums.len() >= 3 {
      let r = nums[0].round().clamp(0.0, 255.0) as u8;
      let g = nums[1].round().clamp(0.0, 255.0) as u8;
      let b = nums[2].round().clamp(0.0, 255.0) as u8;
      let a = nums.get(3).copied().unwrap_or(1.0);
      return Some(RgbColor {
        hex: format!("{r:02X}{g:02X}{b:02X}"),
        alpha: (a * alpha_mul).clamp(0.0, 1.0),
      });
    }
  }
  None
}

fn format_solid_fill_xml(color: &RgbColor) -> String {
  let alpha_val = (color.alpha * 100_000.0).round().clamp(0.0, 100_000.0) as u32;
  if alpha_val < 99_950 {
    format!(
      r#"<a:solidFill><a:srgbClr val="{}"><a:alpha val="{alpha_val}"/></a:srgbClr></a:solidFill>"#,
      color.hex
    )
  } else {
    format!(
      r#"<a:solidFill><a:srgbClr val="{}"/></a:solidFill>"#,
      color.hex
    )
  }
}

fn format_fill_xml(fill: Option<&RgbColor>) -> String {
  match fill {
    Some(c) => format_solid_fill_xml(c),
    None => "<a:noFill/>".to_owned(),
  }
}

fn format_line_xml(
  stroke: Option<&StrokeStyle>,
  scale: f64,
  head_end: Option<(&'static str, &'static str, &'static str)>,
  tail_end: Option<(&'static str, &'static str, &'static str)>,
) -> String {
  let Some(st) = stroke else {
    return "<a:ln><a:noFill/></a:ln>".to_owned();
  };
  let w_emu = (st.width * scale).round().max(6_350.0) as i64;
  let fill_xml = format_solid_fill_xml(&st.color);
  let dash_xml = st
    .dash
    .map(|d| format!(r#"<a:prstDash val="{d}"/>"#))
    .unwrap_or_default();
  let head_xml = head_end
    .map(|(t, w, l)| format!(r#"<a:headEnd type="{t}" w="{w}" len="{l}"/>"#))
    .unwrap_or_default();
  let tail_xml = tail_end
    .map(|(t, w, l)| format!(r#"<a:tailEnd type="{t}" w="{w}" len="{l}"/>"#))
    .unwrap_or_default();
  format!(
    r#"<a:ln w="{w_emu}" cap="rnd">{fill_xml}{dash_xml}<a:round/>{head_xml}{tail_xml}</a:ln>"#
  )
}

fn parse_transform_attr(raw: &str) -> Transform2D {
  let mut out = Transform2D::identity();
  let mut rest = raw;
  while let Some(open) = rest.find('(') {
    let cmd = rest[..open].trim().trim_start_matches(',').trim();
    let after_open = &rest[open + 1..];
    let Some(close) = after_open.find(')') else {
      break;
    };
    let args = parse_number_list(&after_open[..close]);
    let step = match cmd {
      "translate" => {
        let tx = args.first().copied().unwrap_or(0.0);
        let ty = args.get(1).copied().unwrap_or(0.0);
        Transform2D {
          a: 1.0,
          b: 0.0,
          c: 0.0,
          d: 1.0,
          e: tx,
          f: ty,
        }
      }
      "scale" => {
        let sx = args.first().copied().unwrap_or(1.0);
        let sy = args.get(1).copied().unwrap_or(sx);
        Transform2D {
          a: sx,
          b: 0.0,
          c: 0.0,
          d: sy,
          e: 0.0,
          f: 0.0,
        }
      }
      "rotate" => {
        let deg = args.first().copied().unwrap_or(0.0);
        let rad = deg.to_radians();
        let (sin_r, cos_r) = rad.sin_cos();
        let rot = Transform2D {
          a: cos_r,
          b: sin_r,
          c: -sin_r,
          d: cos_r,
          e: 0.0,
          f: 0.0,
        };
        if args.len() >= 3 {
          let cx = args[1];
          let cy = args[2];
          let t1 = Transform2D {
            e: cx,
            f: cy,
            ..Transform2D::identity()
          };
          let t2 = Transform2D {
            e: -cx,
            f: -cy,
            ..Transform2D::identity()
          };
          t1.mul(rot).mul(t2)
        } else {
          rot
        }
      }
      "matrix" if args.len() >= 6 => Transform2D {
        a: args[0],
        b: args[1],
        c: args[2],
        d: args[3],
        e: args[4],
        f: args[5],
      },
      _ => Transform2D::identity(),
    };
    out = out.mul(step);
    rest = &after_open[close + 1..];
  }
  out
}

fn parse_number_list(s: &str) -> Vec<f64> {
  let mut cursor = PathCursor::new(s);
  let mut out = Vec::new();
  while let Some(v) = cursor.next_number() {
    out.push(v);
  }
  out
}

fn parse_points_list(s: &str) -> Vec<(f64, f64)> {
  let nums = parse_number_list(s);
  let (pairs, _) = nums.as_chunks::<2>();
  pairs.iter().map(|&[x, y]| (x, y)).collect()
}

struct PathCursor<'a> {
  bytes: &'a [u8],
  pos: usize,
}

impl<'a> PathCursor<'a> {
  fn new(s: &'a str) -> Self {
    Self {
      bytes: s.as_bytes(),
      pos: 0,
    }
  }

  fn skip_sep(&mut self) {
    while self.pos < self.bytes.len() {
      let b = self.bytes[self.pos];
      if b.is_ascii_whitespace() || b == b',' {
        self.pos += 1;
      } else {
        break;
      }
    }
  }

  fn peek_command(&mut self) -> Option<u8> {
    self.skip_sep();
    let &b = self.bytes.get(self.pos)?;
    if b.is_ascii_alphabetic() {
      Some(b)
    } else {
      None
    }
  }

  fn next_command(&mut self) -> Option<u8> {
    let b = self.peek_command()?;
    self.pos += 1;
    Some(b)
  }

  fn has_number_next(&mut self) -> bool {
    self.skip_sep();
    let Some(&b) = self.bytes.get(self.pos) else {
      return false;
    };
    b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.')
  }

  fn next_flag(&mut self) -> Option<bool> {
    self.skip_sep();
    let &b = self.bytes.get(self.pos)?;
    if b == b'0' {
      self.pos += 1;
      Some(false)
    } else if b == b'1' {
      self.pos += 1;
      Some(true)
    } else {
      None
    }
  }

  fn next_number(&mut self) -> Option<f64> {
    self.skip_sep();
    let start = self.pos;
    if self.pos >= self.bytes.len() {
      return None;
    }
    if matches!(self.bytes[self.pos], b'+' | b'-') {
      self.pos += 1;
    }
    let mut saw_digit = false;
    while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
      saw_digit = true;
      self.pos += 1;
    }
    if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
      self.pos += 1;
      while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
        saw_digit = true;
        self.pos += 1;
      }
    }
    if !saw_digit {
      self.pos = start;
      return None;
    }
    if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'e' | b'E') {
      let exp_start = self.pos;
      self.pos += 1;
      if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
        self.pos += 1;
      }
      let mut exp_digits = false;
      while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
        exp_digits = true;
        self.pos += 1;
      }
      if !exp_digits {
        self.pos = exp_start;
      }
    }
    let slice = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
    slice.parse::<f64>().ok().filter(|v| v.is_finite())
  }
}

fn parse_svg_path(d: &str, tx: Transform2D) -> Vec<PathOp> {
  let mut cursor = PathCursor::new(d);
  let mut ops = Vec::new();
  let mut cmd: u8 = 0;
  let mut cur = (0.0_f64, 0.0_f64);
  let mut subpath_start = (0.0_f64, 0.0_f64);
  let mut last_cubic_ctrl: Option<(f64, f64)> = None;
  let mut last_quad_ctrl: Option<(f64, f64)> = None;

  loop {
    if let Some(next_cmd) = cursor.next_command() {
      cmd = next_cmd;
    } else if cmd == 0 || !cursor.has_number_next() {
      break;
    }

    match cmd {
      b'M' | b'm' => {
        let (Some(x), Some(y)) = (cursor.next_number(), cursor.next_number()) else {
          break;
        };
        let target = if cmd == b'm' {
          (cur.0 + x, cur.1 + y)
        } else {
          (x, y)
        };
        cur = target;
        subpath_start = target;
        let (tx_x, tx_y) = tx.apply(cur.0, cur.1);
        ops.push(PathOp::MoveTo(tx_x, tx_y));
        last_cubic_ctrl = None;
        last_quad_ctrl = None;
        // Per SVG spec, implicit subsequent coordinate pairs after M/m are L/l.
        cmd = if cmd == b'm' { b'l' } else { b'L' };
      }
      b'L' | b'l' => {
        let (Some(x), Some(y)) = (cursor.next_number(), cursor.next_number()) else {
          break;
        };
        cur = if cmd == b'l' {
          (cur.0 + x, cur.1 + y)
        } else {
          (x, y)
        };
        let (tx_x, tx_y) = tx.apply(cur.0, cur.1);
        ops.push(PathOp::LineTo(tx_x, tx_y));
        last_cubic_ctrl = None;
        last_quad_ctrl = None;
      }
      b'H' | b'h' => {
        let Some(x) = cursor.next_number() else {
          break;
        };
        cur.0 = if cmd == b'h' { cur.0 + x } else { x };
        let (tx_x, tx_y) = tx.apply(cur.0, cur.1);
        ops.push(PathOp::LineTo(tx_x, tx_y));
        last_cubic_ctrl = None;
        last_quad_ctrl = None;
      }
      b'V' | b'v' => {
        let Some(y) = cursor.next_number() else {
          break;
        };
        cur.1 = if cmd == b'v' { cur.1 + y } else { y };
        let (tx_x, tx_y) = tx.apply(cur.0, cur.1);
        ops.push(PathOp::LineTo(tx_x, tx_y));
        last_cubic_ctrl = None;
        last_quad_ctrl = None;
      }
      b'Q' | b'q' => {
        let (Some(cx), Some(cy), Some(x), Some(y)) = (
          cursor.next_number(),
          cursor.next_number(),
          cursor.next_number(),
          cursor.next_number(),
        ) else {
          break;
        };
        let (c_pt, end_pt) = if cmd == b'q' {
          ((cur.0 + cx, cur.1 + cy), (cur.0 + x, cur.1 + y))
        } else {
          ((cx, cy), (x, y))
        };
        let (tcx, tcy) = tx.apply(c_pt.0, c_pt.1);
        let (tx_x, tx_y) = tx.apply(end_pt.0, end_pt.1);
        ops.push(PathOp::QuadTo(tcx, tcy, tx_x, tx_y));
        cur = end_pt;
        last_quad_ctrl = Some(c_pt);
        last_cubic_ctrl = None;
      }
      b'T' | b't' => {
        let (Some(x), Some(y)) = (cursor.next_number(), cursor.next_number()) else {
          break;
        };
        let c_pt = match last_quad_ctrl {
          Some((px, py)) => (2.0 * cur.0 - px, 2.0 * cur.1 - py),
          None => cur,
        };
        let end_pt = if cmd == b't' {
          (cur.0 + x, cur.1 + y)
        } else {
          (x, y)
        };
        let (tcx, tcy) = tx.apply(c_pt.0, c_pt.1);
        let (tx_x, tx_y) = tx.apply(end_pt.0, end_pt.1);
        ops.push(PathOp::QuadTo(tcx, tcy, tx_x, tx_y));
        cur = end_pt;
        last_quad_ctrl = Some(c_pt);
        last_cubic_ctrl = None;
      }
      b'C' | b'c' => {
        let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
          cursor.next_number(),
          cursor.next_number(),
          cursor.next_number(),
          cursor.next_number(),
          cursor.next_number(),
          cursor.next_number(),
        ) else {
          break;
        };
        let (c1, c2, end_pt) = if cmd == b'c' {
          (
            (cur.0 + x1, cur.1 + y1),
            (cur.0 + x2, cur.1 + y2),
            (cur.0 + x, cur.1 + y),
          )
        } else {
          ((x1, y1), (x2, y2), (x, y))
        };
        let (tc1x, tc1y) = tx.apply(c1.0, c1.1);
        let (tc2x, tc2y) = tx.apply(c2.0, c2.1);
        let (tx_x, tx_y) = tx.apply(end_pt.0, end_pt.1);
        ops.push(PathOp::CubicTo(tc1x, tc1y, tc2x, tc2y, tx_x, tx_y));
        cur = end_pt;
        last_cubic_ctrl = Some(c2);
        last_quad_ctrl = None;
      }
      b'S' | b's' => {
        let (Some(x2), Some(y2), Some(x), Some(y)) = (
          cursor.next_number(),
          cursor.next_number(),
          cursor.next_number(),
          cursor.next_number(),
        ) else {
          break;
        };
        let c1 = match last_cubic_ctrl {
          Some((px, py)) => (2.0 * cur.0 - px, 2.0 * cur.1 - py),
          None => cur,
        };
        let (c2, end_pt) = if cmd == b's' {
          ((cur.0 + x2, cur.1 + y2), (cur.0 + x, cur.1 + y))
        } else {
          ((x2, y2), (x, y))
        };
        let (tc1x, tc1y) = tx.apply(c1.0, c1.1);
        let (tc2x, tc2y) = tx.apply(c2.0, c2.1);
        let (tx_x, tx_y) = tx.apply(end_pt.0, end_pt.1);
        ops.push(PathOp::CubicTo(tc1x, tc1y, tc2x, tc2y, tx_x, tx_y));
        cur = end_pt;
        last_cubic_ctrl = Some(c2);
        last_quad_ctrl = None;
      }
      b'A' | b'a' => {
        let (Some(rx), Some(ry), Some(x_rot_deg), Some(large_arc), Some(sweep), Some(x), Some(y)) = (
          cursor.next_number(),
          cursor.next_number(),
          cursor.next_number(),
          cursor.next_flag(),
          cursor.next_flag(),
          cursor.next_number(),
          cursor.next_number(),
        ) else {
          break;
        };
        let end_pt = if cmd == b'a' {
          (cur.0 + x, cur.1 + y)
        } else {
          (x, y)
        };
        arc_to_cubics(
          cur, end_pt, rx, ry, x_rot_deg, large_arc, sweep, tx, &mut ops,
        );
        cur = end_pt;
        last_cubic_ctrl = None;
        last_quad_ctrl = None;
      }
      b'Z' | b'z' => {
        ops.push(PathOp::Close);
        cur = subpath_start;
        last_cubic_ctrl = None;
        last_quad_ctrl = None;
        cmd = 0;
      }
      _ => break,
    }
  }
  ops
}

/// Converts an SVG elliptical arc segment into 1..=4 cubic Bézier curves
/// following W3C SVG 1.1 Appendix F.6.5–F.6.6 for universal DrawingML compatibility.
#[allow(clippy::too_many_arguments)]
fn arc_to_cubics(
  start: (f64, f64),
  end: (f64, f64),
  rx_in: f64,
  ry_in: f64,
  x_rot_deg: f64,
  large_arc: bool,
  sweep: bool,
  tx: Transform2D,
  out: &mut Vec<PathOp>,
) {
  let dx = (start.0 - end.0) * 0.5;
  let dy = (start.1 - end.1) * 0.5;
  if dx.hypot(dy) < 1e-6 {
    return;
  }
  let mut rx = rx_in.abs();
  let mut ry = ry_in.abs();
  if rx < 1e-6 || ry < 1e-6 {
    let (ex, ey) = tx.apply(end.0, end.1);
    out.push(PathOp::LineTo(ex, ey));
    return;
  }

  let phi = x_rot_deg.to_radians();
  let (sin_p, cos_p) = phi.sin_cos();
  let x1p = cos_p * dx + sin_p * dy;
  let y1p = -sin_p * dx + cos_p * dy;

  let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
  if lambda > 1.0 {
    let scale = lambda.sqrt();
    rx *= scale;
    ry *= scale;
  }

  let rx2 = rx * rx;
  let ry2 = ry * ry;
  let x1p2 = x1p * x1p;
  let y1p2 = y1p * y1p;
  let num = (rx2 * ry2 - rx2 * y1p2 - ry2 * x1p2).max(0.0);
  let den = (rx2 * y1p2 + ry2 * x1p2).max(1e-12);
  let sign = if large_arc == sweep { -1.0 } else { 1.0 };
  let coef = sign * (num / den).sqrt();
  let cxp = coef * (rx * y1p / ry);
  let cyp = coef * -(ry * x1p / rx);

  let cx = cos_p * cxp - sin_p * cyp + (start.0 + end.0) * 0.5;
  let cy = sin_p * cxp + cos_p * cyp + (start.1 + end.1) * 0.5;

  let ux = (x1p - cxp) / rx;
  let uy = (y1p - cyp) / ry;
  let vx = (-x1p - cxp) / rx;
  let vy = (-y1p - cyp) / ry;

  let theta1 = vec_angle(1.0, 0.0, ux, uy);
  let mut dtheta = vec_angle(ux, uy, vx, vy);
  if !sweep && dtheta > 0.0 {
    dtheta -= TAU;
  } else if sweep && dtheta < 0.0 {
    dtheta += TAU;
  }

  let segs = (dtheta.abs() / FRAC_PI_2).ceil().clamp(1.0, 8.0) as usize;
  let delta = dtheta / (segs as f64);
  let alpha = (4.0 / 3.0) * (delta * 0.25).tan();

  let map_ellipse = |angle: f64| -> (f64, f64) {
    let (s, c) = angle.sin_cos();
    (
      cx + cos_p * rx * c - sin_p * ry * s,
      cy + sin_p * rx * c + cos_p * ry * s,
    )
  };
  let map_deriv = |angle: f64| -> (f64, f64) {
    let (s, c) = angle.sin_cos();
    (
      -cos_p * rx * s - sin_p * ry * c,
      -sin_p * rx * s + cos_p * ry * c,
    )
  };

  for i in 0..segs {
    let a0 = theta1 + delta * (i as f64);
    let a1 = a0 + delta;
    let p0 = map_ellipse(a0);
    let p1 = map_ellipse(a1);
    let d0 = map_deriv(a0);
    let d1 = map_deriv(a1);
    let c1 = (p0.0 + alpha * d0.0, p0.1 + alpha * d0.1);
    let c2 = (p1.0 - alpha * d1.0, p1.1 - alpha * d1.1);
    let (tc1x, tc1y) = tx.apply(c1.0, c1.1);
    let (tc2x, tc2y) = tx.apply(c2.0, c2.1);
    let (tx_x, tx_y) = tx.apply(p1.0, p1.1);
    out.push(PathOp::CubicTo(tc1x, tc1y, tc2x, tc2y, tx_x, tx_y));
  }
}

fn vec_angle(ux: f64, uy: f64, vx: f64, vy: f64) -> f64 {
  let dot = ux * vx + uy * vy;
  let len = (ux.hypot(uy) * vx.hypot(vy)).max(1e-12);
  let cos_a = (dot / len).clamp(-1.0, 1.0);
  let sign = if ux * vy - uy * vx < 0.0 { -1.0 } else { 1.0 };
  let ang = cos_a.acos();
  if ang.is_finite() { sign * ang } else { PI }
}

fn path_ops_bounds(ops: &[PathOp]) -> Option<(f64, f64, f64, f64)> {
  let mut min_x = f64::INFINITY;
  let mut min_y = f64::INFINITY;
  let mut max_x = f64::NEG_INFINITY;
  let mut max_y = f64::NEG_INFINITY;
  let mut include = |x: f64, y: f64| {
    if x.is_finite() && y.is_finite() {
      min_x = min_x.min(x);
      min_y = min_y.min(y);
      max_x = max_x.max(x);
      max_y = max_y.max(y);
    }
  };
  for op in ops {
    match *op {
      PathOp::MoveTo(x, y) | PathOp::LineTo(x, y) => include(x, y),
      PathOp::QuadTo(cx, cy, x, y) => {
        include(cx, cy);
        include(x, y);
      }
      PathOp::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
        include(c1x, c1y);
        include(c2x, c2y);
        include(x, y);
      }
      PathOp::Close => {}
    }
  }
  if min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite() {
    Some((min_x, min_y, max_x, max_y))
  } else {
    None
  }
}

type EndpointTangent = (f64, f64, f64, f64);

fn path_endpoint_tangents(ops: &[PathOp]) -> (Option<EndpointTangent>, Option<EndpointTangent>) {
  let mut start_tan: Option<EndpointTangent> = None;
  let mut end_tan: Option<EndpointTangent> = None;
  let mut cur: Option<(f64, f64)> = None;

  let unit_dir = |ax: f64, ay: f64, bx: f64, by: f64| -> Option<(f64, f64)> {
    let dx = bx - ax;
    let dy = by - ay;
    let len = dx.hypot(dy);
    if len > 1e-4 {
      Some((dx / len, dy / len))
    } else {
      None
    }
  };

  for op in ops {
    match *op {
      PathOp::MoveTo(x, y) => {
        cur = Some((x, y));
      }
      PathOp::LineTo(x, y) => {
        if let Some((px, py)) = cur
          && let Some((ux, uy)) = unit_dir(px, py, x, y)
        {
          if start_tan.is_none() {
            start_tan = Some((px, py, ux, uy));
          }
          end_tan = Some((x, y, ux, uy));
        }
        cur = Some((x, y));
      }
      PathOp::QuadTo(cx, cy, x, y) => {
        if let Some((px, py)) = cur {
          if start_tan.is_none()
            && let Some((ux, uy)) = unit_dir(px, py, cx, cy).or_else(|| unit_dir(px, py, x, y))
          {
            start_tan = Some((px, py, ux, uy));
          }
          if let Some((ux, uy)) = unit_dir(cx, cy, x, y).or_else(|| unit_dir(px, py, x, y)) {
            end_tan = Some((x, y, ux, uy));
          }
        }
        cur = Some((x, y));
      }
      PathOp::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
        if let Some((px, py)) = cur {
          if start_tan.is_none()
            && let Some((ux, uy)) = unit_dir(px, py, c1x, c1y).or_else(|| unit_dir(px, py, x, y))
          {
            start_tan = Some((px, py, ux, uy));
          }
          if let Some((ux, uy)) = unit_dir(c2x, c2y, x, y).or_else(|| unit_dir(px, py, x, y)) {
            end_tan = Some((x, y, ux, uy));
          }
        }
        cur = Some((x, y));
      }
      PathOp::Close => {}
    }
  }
  (start_tan, end_tan)
}

fn build_slide_xml(bg_hex: &str, shapes_xml: &str) -> String {
  format!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:bg>
      <p:bgPr>
        <a:solidFill><a:srgbClr val="{bg_hex}"/></a:solidFill>
        <a:effectLst/>
      </p:bgPr>
    </p:bg>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr>
        <a:xfrm>
          <a:off x="0" y="0"/>
          <a:ext cx="0" cy="0"/>
          <a:chOff x="0" y="0"/>
          <a:chExt cx="0" cy="0"/>
        </a:xfrm>
      </p:grpSpPr>
{shapes_xml}    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"#
  )
}

fn build_pptx_package_multi(title: &str, slides_xml: &[String]) -> Result<Vec<u8>, RenderError> {
  let slide_count = slides_xml.len();
  let core_xml = format!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
  <dc:title>{}</dc:title>
  <dc:creator>SpecDraw</dc:creator>
</cp:coreProperties>
"#,
    xml_escape(title)
  );

  let mut slide_content_types = String::with_capacity(slide_count * 128);
  let mut slide_id_lst = String::with_capacity(slide_count * 64);
  let mut slide_rels_lst = String::with_capacity(slide_count * 140);
  for idx in 1..=slide_count {
    slide_content_types.push_str(&format!(
      "  <Override PartName=\"/ppt/slides/slide{idx}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/>\n"
    ));
    let sld_id = 255usize.saturating_add(idx);
    let rel_id = idx.saturating_add(1);
    slide_id_lst.push_str(&format!(
      "    <p:sldId id=\"{sld_id}\" r:id=\"rId{rel_id}\"/>\n"
    ));
    slide_rels_lst.push_str(&format!(
      "  <Relationship Id=\"rId{rel_id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide{idx}.xml\"/>\n"
    ));
  }

  let content_types_xml = format!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
{slide_content_types}  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
  <Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>
  <Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/>
</Types>
"#
  );

  let app_props_xml = format!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes">
  <Application>SpecDraw</Application>
  <PresentationFormat>Widescreen</PresentationFormat>
  <Slides>{slide_count}</Slides>
</Properties>
"#
  );

  let presentation_xml = format!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldMasterIdLst>
    <p:sldMasterId id="2147483648" r:id="rId1"/>
  </p:sldMasterIdLst>
  <p:sldIdLst>
{slide_id_lst}  </p:sldIdLst>
  <p:sldSz cx="{SLIDE_WIDTH_EMU}" cy="{SLIDE_HEIGHT_EMU}"/>
  <p:notesSz cx="{SLIDE_HEIGHT_EMU}" cy="9144000"/>
</p:presentation>
"#
  );

  let presentation_rels_xml = format!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>
{slide_rels_lst}</Relationships>
"#
  );

  let mut zip = ZipWriter::new();
  zip.add_entry("[Content_Types].xml", content_types_xml.as_bytes())?;
  zip.add_entry("_rels/.rels", ROOT_RELS_XML.as_bytes())?;
  zip.add_entry("docProps/core.xml", core_xml.as_bytes())?;
  zip.add_entry("docProps/app.xml", app_props_xml.as_bytes())?;
  zip.add_entry("ppt/presentation.xml", presentation_xml.as_bytes())?;
  zip.add_entry(
    "ppt/_rels/presentation.xml.rels",
    presentation_rels_xml.as_bytes(),
  )?;
  zip.add_entry(
    "ppt/slideMasters/slideMaster1.xml",
    SLIDE_MASTER_XML.as_bytes(),
  )?;
  zip.add_entry(
    "ppt/slideMasters/_rels/slideMaster1.xml.rels",
    SLIDE_MASTER_RELS_XML.as_bytes(),
  )?;
  zip.add_entry(
    "ppt/slideLayouts/slideLayout1.xml",
    SLIDE_LAYOUT_XML.as_bytes(),
  )?;
  zip.add_entry(
    "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
    SLIDE_LAYOUT_RELS_XML.as_bytes(),
  )?;
  zip.add_entry("ppt/theme/theme1.xml", THEME_XML.as_bytes())?;
  for (idx, slide_xml) in slides_xml.iter().enumerate() {
    let slide_num = idx + 1;
    zip.add_entry(
      &format!("ppt/slides/slide{slide_num}.xml"),
      slide_xml.as_bytes(),
    )?;
    zip.add_entry(
      &format!("ppt/slides/_rels/slide{slide_num}.xml.rels"),
      SLIDE_RELS_XML.as_bytes(),
    )?;
  }
  zip.finish()
}

// ============================================================================
// Deterministic pure-Rust PKZIP 2.0 DEFLATE writer
// ============================================================================

struct ZipEntryMeta {
  name: Vec<u8>,
  crc32: u32,
  compressed_size: u32,
  uncompressed_size: u32,
  local_header_offset: u32,
}

struct ZipWriter {
  buf: Vec<u8>,
  entries: Vec<ZipEntryMeta>,
}

impl ZipWriter {
  fn new() -> Self {
    Self {
      buf: Vec::with_capacity(32 * 1024),
      entries: Vec::with_capacity(16),
    }
  }

  fn add_entry(&mut self, name: &str, data: &[u8]) -> Result<(), RenderError> {
    let name_bytes = name.as_bytes();
    let name_len = u16::try_from(name_bytes.len())
      .map_err(|_| RenderError::Pptx(format!("ZIP entry name too long: {name}")))?;
    let uncompressed_size = u32::try_from(data.len())
      .map_err(|_| RenderError::Pptx(format!("ZIP entry too large: {name}")))?;
    let crc32 = crc32fast::hash(data);

    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder
      .write_all(data)
      .map_err(|e| RenderError::Pptx(format!("DEFLATE write failed for {name}: {e}")))?;
    let compressed = encoder
      .finish()
      .map_err(|e| RenderError::Pptx(format!("DEFLATE finish failed for {name}: {e}")))?;
    let compressed_size = u32::try_from(compressed.len())
      .map_err(|_| RenderError::Pptx(format!("compressed ZIP entry too large: {name}")))?;
    let local_header_offset = u32::try_from(self.buf.len())
      .map_err(|_| RenderError::Pptx("PPTX archive exceeds 4 GiB PKZIP 2.0 limit".into()))?;

    // Local File Header (30 bytes + name + compressed payload).
    self.buf.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    self.buf.extend_from_slice(&20u16.to_le_bytes()); // version needed: 2.0
    self.buf.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 filename flag
    self.buf.extend_from_slice(&8u16.to_le_bytes()); // DEFLATE
    self.buf.extend_from_slice(&0u16.to_le_bytes()); // fixed DOS time 00:00:00
    self.buf.extend_from_slice(&0x0021u16.to_le_bytes()); // fixed DOS date 1980-01-01
    self.buf.extend_from_slice(&crc32.to_le_bytes());
    self.buf.extend_from_slice(&compressed_size.to_le_bytes());
    self.buf.extend_from_slice(&uncompressed_size.to_le_bytes());
    self.buf.extend_from_slice(&name_len.to_le_bytes());
    self.buf.extend_from_slice(&0u16.to_le_bytes()); // extra len
    self.buf.extend_from_slice(name_bytes);
    self.buf.extend_from_slice(&compressed);

    self.entries.push(ZipEntryMeta {
      name: name_bytes.to_vec(),
      crc32,
      compressed_size,
      uncompressed_size,
      local_header_offset,
    });
    Ok(())
  }

  fn finish(mut self) -> Result<Vec<u8>, RenderError> {
    let cd_offset = u32::try_from(self.buf.len())
      .map_err(|_| RenderError::Pptx("PPTX archive central directory offset overflow".into()))?;
    let entry_count = u16::try_from(self.entries.len())
      .map_err(|_| RenderError::Pptx("too many entries in PPTX archive".into()))?;

    for entry in &self.entries {
      let name_len = u16::try_from(entry.name.len())
        .map_err(|_| RenderError::Pptx("ZIP entry name length overflow".into()))?;
      // Central Directory File Header (46 bytes + name).
      self.buf.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
      self.buf.extend_from_slice(&20u16.to_le_bytes()); // version made by
      self.buf.extend_from_slice(&20u16.to_le_bytes()); // version needed
      self.buf.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
      self.buf.extend_from_slice(&8u16.to_le_bytes()); // DEFLATE
      self.buf.extend_from_slice(&0u16.to_le_bytes()); // time
      self.buf.extend_from_slice(&0x0021u16.to_le_bytes()); // date
      self.buf.extend_from_slice(&entry.crc32.to_le_bytes());
      self
        .buf
        .extend_from_slice(&entry.compressed_size.to_le_bytes());
      self
        .buf
        .extend_from_slice(&entry.uncompressed_size.to_le_bytes());
      self.buf.extend_from_slice(&name_len.to_le_bytes());
      self.buf.extend_from_slice(&0u16.to_le_bytes()); // extra len
      self.buf.extend_from_slice(&0u16.to_le_bytes()); // comment len
      self.buf.extend_from_slice(&0u16.to_le_bytes()); // disk start
      self.buf.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
      self.buf.extend_from_slice(&0u32.to_le_bytes()); // external attrs
      self
        .buf
        .extend_from_slice(&entry.local_header_offset.to_le_bytes());
      self.buf.extend_from_slice(&entry.name);
    }

    let cd_size = u32::try_from(self.buf.len().saturating_sub(cd_offset as usize))
      .map_err(|_| RenderError::Pptx("PPTX central directory size overflow".into()))?;

    // End of Central Directory Record (22 bytes).
    self.buf.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    self.buf.extend_from_slice(&0u16.to_le_bytes()); // disk num
    self.buf.extend_from_slice(&0u16.to_le_bytes()); // cd disk
    self.buf.extend_from_slice(&entry_count.to_le_bytes());
    self.buf.extend_from_slice(&entry_count.to_le_bytes());
    self.buf.extend_from_slice(&cd_size.to_le_bytes());
    self.buf.extend_from_slice(&cd_offset.to_le_bytes());
    self.buf.extend_from_slice(&0u16.to_le_bytes()); // comment len

    Ok(self.buf)
  }
}

// ============================================================================
// Minimal ECMA-376 PresentationML Static Boilerplate Parts
// ============================================================================

const ROOT_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/>
</Relationships>
"#;

const SLIDE_MASTER_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:bg>
      <p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef>
    </p:bg>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm>
      </p:grpSpPr>
    </p:spTree>
  </p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
  <p:sldLayoutIdLst>
    <p:sldLayoutId id="2147483649" r:id="rId1"/>
  </p:sldLayoutIdLst>
</p:sldMaster>
"#;

const SLIDE_MASTER_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>
"#;

const SLIDE_LAYOUT_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" type="blank" preserve="1">
  <p:cSld name="Blank">
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm>
      </p:grpSpPr>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sldLayout>
"#;

const SLIDE_LAYOUT_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>
"#;

const SLIDE_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>
"#;

const THEME_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="SpecDraw">
  <a:themeElements>
    <a:clrScheme name="SpecDraw">
      <a:dk1><a:srgbClr val="0F172A"/></a:dk1>
      <a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="334155"/></a:dk2>
      <a:lt2><a:srgbClr val="F8FAFC"/></a:lt2>
      <a:accent1><a:srgbClr val="2563EB"/></a:accent1>
      <a:accent2><a:srgbClr val="0D9488"/></a:accent2>
      <a:accent3><a:srgbClr val="EA580C"/></a:accent3>
      <a:accent4><a:srgbClr val="7C3AED"/></a:accent4>
      <a:accent5><a:srgbClr val="16A34A"/></a:accent5>
      <a:accent6><a:srgbClr val="DC2626"/></a:accent6>
      <a:hlink><a:srgbClr val="2563EB"/></a:hlink>
      <a:folHlink><a:srgbClr val="7C3AED"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="SpecDraw">
      <a:majorFont>
        <a:latin typeface="Arial"/>
        <a:ea typeface="PingFang SC"/>
        <a:cs typeface="Arial"/>
        <a:font script="Hans" typeface="Microsoft YaHei"/>
      </a:majorFont>
      <a:minorFont>
        <a:latin typeface="Arial"/>
        <a:ea typeface="PingFang SC"/>
        <a:cs typeface="Arial"/>
        <a:font script="Hans" typeface="Microsoft YaHei"/>
      </a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="SpecDraw">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:fillStyleLst>
      <a:lnStyleLst>
        <a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
        <a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
        <a:ln w="28575"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
      </a:lnStyleLst>
      <a:effectStyleLst>
        <a:effectStyle><a:effectLst/></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
      </a:effectStyleLst>
      <a:bgFillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:bgFillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>
"#;

#[cfg(all(test, feature = "bundled-fonts"))]
#[allow(clippy::expect_used)]
mod tests {
  use std::collections::{HashMap, HashSet};
  use std::io::Read;

  use flate2::read::DeflateDecoder;

  use super::*;
  use crate::ir::{Document, ThemePreset};
  use crate::render::{Engine, RenderTarget};

  /// Minimal pure-Rust PKZIP 2.0 extractor used by tests to verify every archive entry's
  /// CRC-32, DEFLATE stream integrity, and XML well-formedness.
  fn read_zip_entries(bytes: &[u8]) -> HashMap<String, String> {
    assert!(bytes.len() >= 22, "ZIP buffer shorter than EOCD");
    let eocd_pos = bytes
      .windows(4)
      .rposition(|w| w == 0x0605_4b50u32.to_le_bytes())
      .expect("missing ZIP EOCD signature");
    let total_entries = u16::from_le_bytes([bytes[eocd_pos + 10], bytes[eocd_pos + 11]]) as usize;
    let cd_offset = u32::from_le_bytes([
      bytes[eocd_pos + 16],
      bytes[eocd_pos + 17],
      bytes[eocd_pos + 18],
      bytes[eocd_pos + 19],
    ]) as usize;

    let mut pos = cd_offset;
    let mut out = HashMap::new();
    for _ in 0..total_entries {
      assert_eq!(
        &bytes[pos..pos + 4],
        &0x0201_4b50u32.to_le_bytes(),
        "invalid central directory signature"
      );
      let method = u16::from_le_bytes([bytes[pos + 10], bytes[pos + 11]]);
      assert_eq!(method, 8, "expected DEFLATE compression");
      let expected_crc = u32::from_le_bytes([
        bytes[pos + 16],
        bytes[pos + 17],
        bytes[pos + 18],
        bytes[pos + 19],
      ]);
      let comp_size = u32::from_le_bytes([
        bytes[pos + 20],
        bytes[pos + 21],
        bytes[pos + 22],
        bytes[pos + 23],
      ]) as usize;
      let uncomp_size = u32::from_le_bytes([
        bytes[pos + 24],
        bytes[pos + 25],
        bytes[pos + 26],
        bytes[pos + 27],
      ]) as usize;
      let name_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
      let extra_len = u16::from_le_bytes([bytes[pos + 30], bytes[pos + 31]]) as usize;
      let comment_len = u16::from_le_bytes([bytes[pos + 32], bytes[pos + 33]]) as usize;
      let local_off = u32::from_le_bytes([
        bytes[pos + 42],
        bytes[pos + 43],
        bytes[pos + 44],
        bytes[pos + 45],
      ]) as usize;
      let name = String::from_utf8(bytes[pos + 46..pos + 46 + name_len].to_vec()).expect("utf8");

      assert_eq!(
        &bytes[local_off..local_off + 4],
        &0x0403_4b50u32.to_le_bytes(),
        "invalid local header signature for {name}"
      );
      let l_name_len = u16::from_le_bytes([bytes[local_off + 26], bytes[local_off + 27]]) as usize;
      let l_extra_len = u16::from_le_bytes([bytes[local_off + 28], bytes[local_off + 29]]) as usize;
      let data_start = local_off + 30 + l_name_len + l_extra_len;
      let comp_slice = &bytes[data_start..data_start + comp_size];

      let mut decoder = DeflateDecoder::new(comp_slice);
      let mut raw = Vec::with_capacity(uncomp_size);
      decoder.read_to_end(&mut raw).expect("inflate entry");
      assert_eq!(raw.len(), uncomp_size, "size mismatch for {name}");
      assert_eq!(
        crc32fast::hash(&raw),
        expected_crc,
        "CRC mismatch for {name}"
      );
      let text = String::from_utf8(raw).expect("valid utf8 xml");
      out.insert(name, text);
      pos += 46 + name_len + extra_len + comment_len;
    }
    out
  }

  fn assert_valid_ooxml_pptx(pptx_bytes: &[u8], expected_texts: &[&str], label: &str) {
    assert!(
      pptx_bytes.starts_with(b"PK\x03\x04"),
      "{label}: missing PKZIP magic"
    );
    let entries = read_zip_entries(pptx_bytes);
    let required_parts = [
      "[Content_Types].xml",
      "_rels/.rels",
      "docProps/core.xml",
      "docProps/app.xml",
      "ppt/presentation.xml",
      "ppt/_rels/presentation.xml.rels",
      "ppt/slideMasters/slideMaster1.xml",
      "ppt/slideMasters/_rels/slideMaster1.xml.rels",
      "ppt/slideLayouts/slideLayout1.xml",
      "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
      "ppt/theme/theme1.xml",
      "ppt/slides/slide1.xml",
      "ppt/slides/_rels/slide1.xml.rels",
    ];
    for part in required_parts {
      let xml = entries
        .get(part)
        .unwrap_or_else(|| panic!("{label}: missing required OOXML part {part}"));
      assert!(
        !xml.contains("=\"NaN\"") && !xml.contains("=\"inf\"") && !xml.contains("=\"-inf\""),
        "{label}: non-finite numeric attribute found in {part}"
      );
      XmlDocument::parse(xml).unwrap_or_else(|e| panic!("{label}: malformed XML in {part}: {e}"));
    }

    let slide_xml = entries.get("ppt/slides/slide1.xml").expect("slide1.xml");
    let slide_doc = XmlDocument::parse(slide_xml).expect("parse slide1.xml");

    // Verify strictly unique positive shape IDs and valid non-zero path coordinates.
    let mut ids = HashSet::new();
    let mut sp_count = 0usize;
    let mut text_box_count = 0usize;
    let mut collected_text = String::new();
    for node in slide_doc.descendants() {
      if !node.is_element() {
        continue;
      }
      match node.tag_name().name() {
        "cNvPr" => {
          let id: u32 = node
            .attribute("id")
            .expect("cNvPr id")
            .parse()
            .expect("numeric id");
          assert!(id >= 1, "{label}: cNvPr id must be >= 1");
          assert!(ids.insert(id), "{label}: duplicate cNvPr id {id}");
        }
        "sp" | "cxnSp" => sp_count += 1,
        "txBody" => text_box_count += 1,
        "t" => {
          if let Some(txt) = node.text() {
            collected_text.push_str(txt);
            collected_text.push('\n');
          }
        }
        "path" => {
          let w: i64 = node.attribute("w").expect("path w").parse().expect("w");
          let h: i64 = node.attribute("h").expect("path h").parse().expect("h");
          assert!(
            w >= 1 && h >= 1,
            "{label}: DrawingML path must have w,h >= 1"
          );
        }
        "srgbClr" => {
          let val = node.attribute("val").expect("srgbClr val");
          assert!(
            val.len() == 6 && val.bytes().all(|b| b.is_ascii_hexdigit()),
            "{label}: invalid srgbClr val '{val}'"
          );
        }
        _ => {}
      }
    }

    assert!(
      sp_count >= 5,
      "{label}: expected >= 5 shapes, got {sp_count}"
    );
    assert!(
      text_box_count >= 2,
      "{label}: expected >= 2 editable text boxes, got {text_box_count}"
    );
    for needle in expected_texts {
      assert!(
        collected_text.contains(needle),
        "{label}: expected editable PPTX text '{needle}' not found in slide text"
      );
    }
  }

  #[test]
  fn pptx_exports_all_nine_golden_diagram_kinds_plus_icons_and_five_themes() {
    let cases: [(&str, &str, &[&str]); 10] = [
      (
        "arch",
        include_str!("../../../../fixtures/arch-engine.specdraw.yaml"),
        &["SpecDraw", "Dioxus 0.7 Studio"],
      ),
      (
        "arch-icons",
        include_str!("../../../../fixtures/arch-cloud-ai-icons.specdraw.yaml"),
        &["Cloudflare WAF", "PostgreSQL"],
      ),
      (
        "c4",
        include_str!("../../../../fixtures/c4-ecommerce-containers.specdraw.yaml"),
        &["电商履约平台", "API"],
      ),
      (
        "flowchart",
        include_str!("../../../../fixtures/flowchart-ecommerce.specdraw.yaml"),
        &["订单", "风控"],
      ),
      (
        "sequence",
        include_str!("../../../../fixtures/sequence-self-heal.specdraw.yaml"),
        &["AI Agent", "Desktop Studio"],
      ),
      (
        "mindmap",
        include_str!("../../../../fixtures/mindmap-roadmap.specdraw.yaml"),
        &["SpecDraw"],
      ),
      (
        "class",
        include_str!("../../../../fixtures/class-order-domain.specdraw.yaml"),
        &["Order", "PaymentGateway"],
      ),
      (
        "er",
        include_str!("../../../../fixtures/er-saas-billing.specdraw.yaml"),
        &["organizations", "invoices"],
      ),
      (
        "state",
        include_str!("../../../../fixtures/state-order-lifecycle.specdraw.yaml"),
        &["Created", "Paid"],
      ),
      (
        "gantt",
        include_str!("../../../../fixtures/gantt-release-roadmap.specdraw.yaml"),
        &["SpecDraw"],
      ),
    ];

    let mut engine = Engine::bundled();
    for (name, yaml, needles) in cases {
      let doc = Document::from_yaml(yaml).expect("parse golden fixture");
      let rendered = engine
        .render_with_target(&doc, RenderTarget::BrowserOnly)
        .expect("render browser svg");
      let pptx = engine.export_pptx(&rendered).expect("export pptx");
      assert_valid_ooxml_pptx(&pptx, needles, name);

      // Deterministic byte-for-byte reproducibility check.
      let pptx2 = engine.export_pptx(&rendered).expect("export pptx 2");
      assert_eq!(pptx, pptx2, "{name}: PPTX output must be deterministic");
    }

    // Verify all 5 themes promote the right slide background color and stay valid.
    let mut doc = Document::from_yaml(include_str!(
      "../../../../fixtures/arch-engine.specdraw.yaml"
    ))
    .expect("parse arch");
    for preset in ThemePreset::ALL {
      doc.theme.preset = preset;
      let rendered = engine
        .render_with_target(&doc, RenderTarget::UsvgOnly)
        .expect("render usvg");
      let pptx = engine.export_pptx(&rendered).expect("export themed pptx");
      assert_valid_ooxml_pptx(&pptx, &["SpecDraw"], preset.as_str());
    }

    // Reverse check: LintOnly (no SVG) must return a descriptive Pptx error.
    let lint_only = engine
      .render_with_target(&doc, RenderTarget::LintOnly)
      .expect("lint only");
    assert!(engine.export_pptx(&lint_only).is_err());

    // Reverse check: malformed XML or non-SVG root must return Err.
    assert!(svg_to_pptx("<not-closed").is_err());
    assert!(svg_to_pptx("<html></html>").is_err());
  }

  #[test]
  fn pptx_preserves_native_arrowheads_inline_mono_fonts_and_custom_er_markers() {
    let mut engine = Engine::bundled();

    // Arch fixture uses inline code (`SpecDraw`, `specdraw`) + native triangle arrowheads.
    let arch_doc = Document::from_yaml(include_str!(
      "../../../../fixtures/arch-engine.specdraw.yaml"
    ))
    .expect("parse arch");
    let arch_rendered = engine
      .render_with_target(&arch_doc, RenderTarget::BrowserOnly)
      .expect("render arch");
    let arch_pptx = engine
      .export_pptx(&arch_rendered)
      .expect("export arch pptx");
    let arch_entries = read_zip_entries(&arch_pptx);
    let arch_slide = arch_entries.get("ppt/slides/slide1.xml").expect("slide1");
    assert!(
      arch_slide.contains(r#"<a:tailEnd type="triangle""#),
      "standard arrows must map to native DrawingML <a:tailEnd type=\"triangle\"/>"
    );
    assert!(
      arch_slide.contains(r#"typeface="Courier New""#),
      "inline code runs must preserve monospace typeface in DrawingML"
    );
    assert!(
      arch_slide.contains(r#"typeface="Arial""#)
        && arch_slide.contains(r#"typeface="PingFang SC""#),
      "prose runs must specify universal sans-serif Latin + CJK typefaces"
    );

    // ER fixture must synthesize custom crow's-foot marker shapes cleanly.
    let er_doc = Document::from_yaml(include_str!(
      "../../../../fixtures/er-saas-billing.specdraw.yaml"
    ))
    .expect("parse er");
    let er_rendered = engine
      .render_with_target(&er_doc, RenderTarget::BrowserOnly)
      .expect("render er");
    let er_pptx = engine.export_pptx(&er_rendered).expect("export er pptx");
    let er_entries = read_zip_entries(&er_pptx);
    let er_slide = er_entries.get("ppt/slides/slide1.xml").expect("er slide1");
    assert!(
      er_slide.contains(":marker\""),
      "ER crow's-foot relationships must emit synthesized vector marker shapes"
    );
  }

  #[test]
  fn pptx_preserves_inline_superscript_and_subscript_drawingml_baselines() {
    let mut engine = Engine::bundled();
    let doc = Document::from_yaml(
      r#"
version: "0.1"
meta:
  slug: "academic-sup-sub"
  title: "Scaled Dot-Product Attention (QK^{T} / √d_{k})"
  subtitle: "Loss L_{total} = L_{rec} + λ_{1}L_{align}"
diagram:
  kind: "flowchart"
  direction: "tb"
  nodes:
    - { id: "qk", label: "MatMul QK^{T}", subtitle: "Scale by 1 / √d_{k}" }
    - { id: "loss", label: "Loss L_{total}", subtitle: "O(N^{2}) -> O(N)" }
  edges:
    - { from: "qk", to: "loss", label: "z_{i}^{T}", kind: "main" }
"#,
    )
    .expect("parse academic doc");

    let rendered = engine
      .render_with_target(&doc, RenderTarget::BrowserOnly)
      .expect("render academic svg");
    assert!(
      rendered.report.ok && rendered.report.warning_count == 0,
      "expected 0 errors/0 warnings: {:?}",
      rendered.report.diagnostics
    );
    let svg = rendered.svg.as_str();
    assert!(!svg.contains("foreignObject"));
    assert!(svg.contains(r#"data-script="sup""#));
    assert!(svg.contains(r#"data-script="sub""#));

    let pptx = engine.export_pptx(&rendered).expect("export pptx");
    let entries = read_zip_entries(&pptx);
    let slide = entries.get("ppt/slides/slide1.xml").expect("slide1");
    assert!(
      slide.contains(r#"baseline="30000""#),
      "superscript runs must emit OOXML DrawingML baseline=\"30000\""
    );
    assert!(
      slide.contains(r#"baseline="-25000""#),
      "subscript runs must emit OOXML DrawingML baseline=\"-25000\""
    );
    assert!(slide.contains("<a:t>T</a:t>"));
    assert!(slide.contains("<a:t>total</a:t>"));
    assert!(slide.contains("<a:t>k</a:t>"));
  }
}
