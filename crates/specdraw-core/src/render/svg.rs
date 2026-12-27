//! Low-level pure-SVG canvas builder shared across all diagram renderers.
//!
//! Strictly emits standard SVG 1.1/2.0 primitives (`<rect>`, `<path>`, `<line>`,
//! `<circle>`, `<polygon>`, `<ellipse>`, `<text>`, `<tspan>`) — **never**
//! `<foreignObject>`.

use std::collections::{HashMap, HashSet};

use crate::geometry::Rect;
use crate::ir::{
  DiagramKind, EdgeKind, EdgeLineStyle, EdgeMarker, LegendItem, Meta, Side, Tone,
  normalize_hex_color,
};
use crate::routing::RoutedEdge;
use crate::text::{FontWeight, TextAlign, TextEngine, TextRenderMode, TextStyle, xml_escape};
use crate::theme::{CanvasStyle, ResolvedTheme};

/// Resolved directional flow-animation state for an individual edge.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EdgeFlowState {
  /// Static by default (`data-flow="off"`), animates only when global preview is `all`.
  #[default]
  Off,
  /// Flows automatically for diagram kinds with default flow (`flowchart`, `class`).
  Auto,
  /// Explicitly enabled via IR or override (`animated: true`).
  ExplicitOn,
  /// Explicitly disabled via IR or override (`animated: false`).
  ExplicitOff,
}

impl EdgeFlowState {
  /// Computes effective flow state from override > semantic edge > diagram-kind default.
  #[must_use]
  pub const fn resolve(
    override_animated: Option<bool>,
    edge_animated: Option<bool>,
    kind_default: bool,
  ) -> Self {
    match override_animated {
      Some(true) => Self::ExplicitOn,
      Some(false) => Self::ExplicitOff,
      None => match edge_animated {
        Some(true) => Self::ExplicitOn,
        Some(false) => Self::ExplicitOff,
        None => {
          if kind_default {
            Self::Auto
          } else {
            Self::Off
          }
        }
      },
    }
  }

  /// Value emitted in `data-flow="..."`.
  #[must_use]
  pub const fn flow_attr(self) -> &'static str {
    match self {
      Self::Auto | Self::ExplicitOn => "on",
      Self::Off => "off",
      Self::ExplicitOff => "disabled",
    }
  }

  /// Value emitted in `data-flow-explicit="..."`.
  #[must_use]
  pub const fn explicit_attr(self) -> &'static str {
    match self {
      Self::ExplicitOn => "true",
      _ => "false",
    }
  }
}

/// Resolved stroke, pill, and badge colors for an edge (honoring custom tone / hex color).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedEdgePaint {
  pub stroke: String,
  pub stroke_width: f32,
  pub dash_array: Option<&'static str>,
  pub pill_bg: String,
  pub pill_border: String,
  pub pill_ink: String,
  pub badge_bg: String,
  pub badge_ink: String,
  pub is_custom_color: bool,
}

/// Resolves edge paint with precedence: custom hex `color` > semantic `tone` > `EdgeKind` default.
#[must_use]
pub fn resolve_edge_paint(
  kind: EdgeKind,
  tone: Option<Tone>,
  color: Option<&str>,
  theme: &ResolvedTheme,
) -> ResolvedEdgePaint {
  let base = theme.edge(kind);
  if let Some(hex) = color.and_then(normalize_hex_color) {
    let badge_ink = auto_contrast_ink(&hex).to_owned();
    return ResolvedEdgePaint {
      stroke: hex.clone(),
      stroke_width: base.stroke_width,
      dash_array: base.dash_array,
      pill_bg: theme.surface.clone(),
      pill_border: hex.clone(),
      pill_ink: theme.ink.clone(),
      badge_bg: hex,
      badge_ink,
      is_custom_color: true,
    };
  }
  if let Some(t) = tone {
    let pal = theme.tone(t);
    return ResolvedEdgePaint {
      stroke: pal.accent.clone(),
      stroke_width: base.stroke_width,
      dash_array: base.dash_array,
      pill_bg: pal.fill.clone(),
      pill_border: pal.border.clone(),
      pill_ink: pal.ink.clone(),
      badge_bg: pal.badge_bg.clone(),
      badge_ink: pal.badge_ink.clone(),
      is_custom_color: true,
    };
  }
  ResolvedEdgePaint {
    stroke: base.stroke.clone(),
    stroke_width: base.stroke_width,
    dash_array: base.dash_array,
    pill_bg: base.pill_bg.clone(),
    pill_border: base.pill_border.clone(),
    pill_ink: base.pill_ink.clone(),
    badge_bg: base.badge_bg.clone(),
    badge_ink: base.badge_ink.clone(),
    is_custom_color: false,
  }
}

/// Picks `#FFFFFF` or `#0F172A` to maximize WCAG contrast against a `#RRGGBB` fill.
#[must_use]
pub fn auto_contrast_ink(hex: &str) -> &'static str {
  let h = hex.trim_start_matches('#');
  if h.len() != 6 {
    return "#FFFFFF";
  }
  let Ok(r) = u8::from_str_radix(&h[0..2], 16) else {
    return "#FFFFFF";
  };
  let Ok(g) = u8::from_str_radix(&h[2..4], 16) else {
    return "#FFFFFF";
  };
  let Ok(b) = u8::from_str_radix(&h[4..6], 16) else {
    return "#FFFFFF";
  };
  let lin = |c: u8| {
    let v = f64::from(c) / 255.0;
    if v <= 0.03928 {
      v / 12.92
    } else {
      ((v + 0.055) / 1.055).powf(2.4)
    }
  };
  let lum = 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
  if lum > 0.36 { "#0F172A" } else { "#FFFFFF" }
}

/// Metadata associated with a routed edge for SVG rendering.
#[derive(Debug, Clone)]
pub struct EdgeVisual<'a> {
  pub kind: EdgeKind,
  pub label: Option<&'a str>,
  pub step: Option<u8>,
  pub bidirectional: bool,
  pub tone: Option<Tone>,
  pub color: Option<&'a str>,
  pub flow: EdgeFlowState,
  pub line_style_override: Option<EdgeLineStyle>,
  pub start_marker_override: Option<EdgeMarker>,
  pub end_marker_override: Option<EdgeMarker>,
}

/// Extended edge visual supporting custom UML / ER start and end SVG marker IDs.
#[derive(Debug, Clone)]
pub struct CustomEdgeVisual<'a> {
  pub kind: EdgeKind,
  pub label: Option<&'a str>,
  pub step: Option<u8>,
  pub start_marker: Option<&'a str>,
  pub end_marker: Option<&'a str>,
  pub tone: Option<Tone>,
  pub color: Option<&'a str>,
  pub dashed_override: Option<bool>,
  pub line_style_override: Option<EdgeLineStyle>,
  pub flow: EdgeFlowState,
}

/// Resolves an explicit [`EdgeMarker`] to its base SVG `<marker>` template ID,
/// preserving theme-matched `arrow-*` IDs for standard filled arrows.
#[must_use]
pub const fn marker_template_for_edge(marker: EdgeMarker, kind: EdgeKind) -> Option<&'static str> {
  match marker {
    EdgeMarker::Arrow => Some(edge_marker_id(kind)),
    other => other.svg_marker_template(),
  }
}

/// Shared pure-SVG builder with pre-registered shadow filters, on-demand colored
/// directional markers, and dual-mode browser animation CSS.
pub struct SvgCanvas {
  head_buf: String,
  extra_defs: String,
  base_marker_colors: HashMap<&'static str, String>,
  registered_markers: HashSet<String>,
  body_buf: String,
  mode: TextRenderMode,
  pub width: u32,
  pub height: u32,
}

const BROWSER_FLOW_STYLE: &str = r#"    <style>
      @keyframes specdraw-dash-flow {
        from { stroke-dashoffset: var(--specdraw-period, 20); }
        to { stroke-dashoffset: 0; }
      }
      @keyframes specdraw-pulse-flow {
        from { stroke-dashoffset: 56; }
        to { stroke-dashoffset: 0; }
      }
      .specdraw-pulse { opacity: 0; pointer-events: none; }
      .specdraw-edge-hit { cursor: pointer; }
      [data-edge-label] { cursor: pointer; }
      @media (prefers-reduced-motion: no-preference) {
        .specdraw-edge[data-flow="on"][data-dashed="true"] { animation: specdraw-dash-flow 1.35s linear infinite; }
        .specdraw-edge[data-flow="on"][data-dashed="false"] { stroke-opacity: 0.44; }
        .specdraw-pulse[data-flow="on"] { opacity: 0.96; animation: specdraw-pulse-flow 1.85s linear infinite; }
        [data-flow-mode="hover"] .specdraw-edge,
        [data-flow-mode="hover"] .specdraw-edge[data-flow][data-dashed] { animation: none; stroke-opacity: 1; }
        [data-flow-mode="hover"] .specdraw-pulse,
        [data-flow-mode="hover"] .specdraw-pulse[data-flow] { opacity: 0; animation: none; }
        [data-flow-mode="hover"] .specdraw-edge.specdraw-edge-related[data-dashed="true"] { animation: specdraw-dash-flow 1.35s linear infinite; }
        [data-flow-mode="hover"] .specdraw-edge.specdraw-edge-related[data-dashed="false"] { stroke-opacity: 0.44; }
        [data-flow-mode="hover"] .specdraw-pulse.specdraw-edge-related { opacity: 0.96; animation: specdraw-pulse-flow 1.85s linear infinite; }
        [data-flow-mode="all"] .specdraw-edge[data-dashed="true"] { animation: specdraw-dash-flow 1.35s linear infinite; }
        [data-flow-mode="all"] .specdraw-edge[data-dashed="false"] { stroke-opacity: 0.44; }
        [data-flow-mode="all"] .specdraw-pulse { opacity: 0.96; animation: specdraw-pulse-flow 1.85s linear infinite; }
        [data-flow-mode="marked"] .specdraw-edge,
        [data-flow-mode="marked"] .specdraw-edge[data-flow][data-dashed] { animation: none; stroke-opacity: 1; }
        [data-flow-mode="marked"] .specdraw-pulse,
        [data-flow-mode="marked"] .specdraw-pulse[data-flow] { opacity: 0; animation: none; }
        [data-flow-mode="marked"] .specdraw-edge[data-flow-explicit="true"][data-dashed="true"] { animation: specdraw-dash-flow 1.35s linear infinite; }
        [data-flow-mode="marked"] .specdraw-edge[data-flow-explicit="true"][data-dashed="false"] { stroke-opacity: 0.44; }
        [data-flow-mode="marked"] .specdraw-pulse[data-flow-explicit="true"] { opacity: 0.96; animation: specdraw-pulse-flow 1.85s linear infinite; }
        [data-flow-mode="off"] .specdraw-edge,
        [data-flow-mode="off"] .specdraw-edge[data-flow][data-dashed] { animation: none; stroke-opacity: 1; }
        [data-flow-mode="off"] .specdraw-pulse,
        [data-flow-mode="off"] .specdraw-pulse[data-flow] { opacity: 0; animation: none; }
        [data-studio-paused="true"] .specdraw-edge,
        [data-studio-paused="true"] .specdraw-pulse { animation-play-state: paused !important; }
      }
      .specdraw-dimmed { opacity: 0.22; transition: opacity 140ms ease; }
      .specdraw-edge-selected { stroke-width: 3.1px !important; stroke-opacity: 1 !important; filter: drop-shadow(0 0 3px rgba(37, 99, 235, 0.72)); }
      .specdraw-label-selected rect { stroke: #2563eb !important; stroke-width: 1.8 !important; }
      .specdraw-edge-related { stroke-opacity: 1; }
    </style>
"#;

impl SvgCanvas {
  /// Opens a new `<svg>` canvas with accessibility metadata, defs, and background.
  #[must_use]
  pub fn new(
    width: u32,
    height: u32,
    title: &str,
    desc: &str,
    kind: DiagramKind,
    theme: &ResolvedTheme,
    mode: TextRenderMode,
  ) -> Self {
    let mut head_buf = String::with_capacity(4_096);
    head_buf.push_str(&format!(
      r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" role="img" aria-label="{aria}" data-diagram-kind="{kind_str}">"#,
      aria = xml_escape(title),
      kind_str = kind.as_str(),
    ));
    head_buf.push('\n');
    head_buf.push_str(&format!("  <title>{}</title>\n", xml_escape(title)));
    head_buf.push_str(&format!("  <desc>{}</desc>\n", xml_escape(desc)));

    // Defs: optional browser CSS, theme card shadow, backdrop patterns, and base markers.
    head_buf.push_str("  <defs>\n");
    if mode == TextRenderMode::BrowserClean {
      head_buf.push_str(BROWSER_FLOW_STYLE);
    }

    match theme.canvas_style {
      CanvasStyle::SketchPaper => {
        head_buf.push_str(&format!(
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
        head_buf.push_str(&format!(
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
        // Print-ready flat academic cards intentionally omit `#card-shadow` to avoid
        // unnecessary offscreen filter rasterization in `resvg`, `svg2pdf`, and browsers.
      }
      CanvasStyle::Editorial => {
        head_buf.push_str(&format!(
          r#"    <filter id="card-shadow" x="-8%" y="-8%" width="116%" height="122%">
      <feDropShadow dx="0" dy="2" stdDeviation="3" flood-color="{}" flood-opacity="{:.2}"/>
    </filter>
"#,
          theme.shadow_color, theme.shadow_opacity
        ));
      }
    }

    let mut base_marker_colors: HashMap<&'static str, String> = HashMap::new();

    for (id, edge_kind) in [
      ("arrow-main", EdgeKind::Main),
      ("arrow-normal", EdgeKind::Normal),
      ("arrow-dashed", EdgeKind::Dashed),
      ("arrow-error", EdgeKind::Error),
    ] {
      let color = &theme.edge(edge_kind).stroke;
      base_marker_colors.insert(id, color.clone());
      head_buf.push_str(&format_marker_def(id, id, color, &theme.bg));
    }

    let uml_stroke = &theme.edge(EdgeKind::Normal).stroke;
    let uml_fill = &theme.bg;
    let accent_stroke = &theme.edge(EdgeKind::Main).stroke;
    for (id, color) in [
      ("uml-hollow-triangle", uml_stroke.as_str()),
      ("uml-filled-diamond", accent_stroke.as_str()),
      ("uml-hollow-diamond", uml_stroke.as_str()),
      ("uml-open-arrow", uml_stroke.as_str()),
      ("marker-cross", uml_stroke.as_str()),
      ("marker-dot", uml_stroke.as_str()),
      ("er-one", uml_stroke.as_str()),
      ("er-zero-one", uml_stroke.as_str()),
      ("er-one-more", uml_stroke.as_str()),
      ("er-zero-more", uml_stroke.as_str()),
    ] {
      base_marker_colors.insert(id, color.to_owned());
      head_buf.push_str(&format_marker_def(id, id, color, uml_fill));
    }

    // Canvas backdrop (+ optional theme drafting pattern / technical frame).
    let mut body_buf = String::with_capacity(16_384);
    body_buf.push_str(&format!(
      r#"  <rect x="0" y="0" width="{width}" height="{height}" fill="{}"/>"#,
      theme.bg
    ));
    body_buf.push('\n');
    match theme.canvas_style {
      CanvasStyle::BlueprintGrid => {
        body_buf.push_str(&format!(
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
        body_buf.push_str(&format!(
          r#"  <rect x="0" y="0" width="{width}" height="{height}" fill="url(#sketch-dots)"/>
  <rect x="12" y="12" width="{w1}" height="{h1}" rx="12" fill="none" stroke="{bd}" stroke-width="1.2" stroke-dasharray="10 4 3 4" opacity="0.35"/>
"#,
          w1 = width.saturating_sub(24),
          h1 = height.saturating_sub(24),
          bd = theme.border
        ));
      }
      CanvasStyle::AcademicPaper => {
        body_buf.push_str(&format!(
          r#"  <rect x="8" y="8" width="{w1}" height="{h1}" fill="none" stroke="{bd}" stroke-width="0.9"/>
"#,
          w1 = width.saturating_sub(16),
          h1 = height.saturating_sub(16),
          bd = theme.border_subtle
        ));
      }
      CanvasStyle::Editorial => {}
    }

    Self {
      head_buf,
      extra_defs: String::new(),
      base_marker_colors,
      registered_markers: HashSet::new(),
      body_buf,
      mode,
      width,
      height,
    }
  }

  /// Ensures a colored variant of `base_marker` exists in `<defs>` and returns its ID.
  ///
  /// Explicitly instantiates per-color `<marker>` definitions whenever the edge uses
  /// a custom color or its resolved stroke differs from the base marker's default
  /// theme color — avoiding SVG 2 `context-stroke` and guaranteeing 100% identical
  /// markers across browsers, `WKWebView`, `resvg` PNG, and `svg2pdf` PDF exports.
  pub fn ensure_colored_marker(
    &mut self,
    base_marker: &str,
    color: &str,
    bg_fill: &str,
    is_custom_color: bool,
  ) -> String {
    if !is_custom_color
      && self
        .base_marker_colors
        .get(base_marker)
        .is_some_and(|base| base.eq_ignore_ascii_case(color))
    {
      return base_marker.to_owned();
    }
    let suffix = sanitize_color_suffix(color);
    let custom_id = format!("{base_marker}-c{suffix}");
    if self.registered_markers.insert(custom_id.clone()) {
      self
        .extra_defs
        .push_str(&format_marker_def(&custom_id, base_marker, color, bg_fill));
    }
    custom_id
  }

  /// Appends raw SVG markup inside the document body.
  pub fn push_raw(&mut self, fragment: &str) {
    self.body_buf.push_str(fragment);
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
    self.body_buf.push_str("  <g class=\"doc-header\">\n");
    self.body_buf.push_str(&shaped_title.render_svg_text(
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
      self.body_buf.push_str(&shaped_sub.render_svg_text(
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
    self.body_buf.push_str(&format!(
      r#"    <line x1="{padding:.1}" y1="{rule_y:.1}" x2="{:.1}" y2="{rule_y:.1}" stroke="{}" stroke-width="1"/>"#,
      f64::from(self.width) - padding,
      theme.border_subtle
    ));
    buf_nl(&mut self.body_buf);
    self.body_buf.push_str(&format!(
      r#"    <rect x="{padding:.1}" y="{:.1}" width="56" height="3" rx="1.5" fill="{}"/>"#,
      rule_y - 1.5,
      theme.accent
    ));
    buf_nl(&mut self.body_buf);
    self.body_buf.push_str("  </g>\n");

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
        let default_marker = edge_marker_id(v.kind);
        let start_marker = match v.start_marker_override {
          Some(m) => marker_template_for_edge(m, v.kind),
          None => v.bidirectional.then_some(default_marker),
        };
        let end_marker = match v.end_marker_override {
          Some(m) => marker_template_for_edge(m, v.kind),
          None => Some(default_marker),
        };
        CustomEdgeVisual {
          kind: v.kind,
          label: v.label,
          step: v.step,
          start_marker,
          end_marker,
          tone: v.tone,
          color: v.color,
          dashed_override: None,
          line_style_override: v.line_style_override,
          flow: v.flow,
        }
      })
      .collect();
    self.render_routed_edges_custom(routed, &custom, theme, text_engine, mode);
  }

  /// Renders routed orthogonal edges with custom SVG start/end markers (e.g. UML & Crow's-Foot),
  /// per-edge semantic tones or hex colors, flow-pulse overlays, and wide browser hit targets.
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

    let paints: Vec<Option<ResolvedEdgePaint>> = (0..routed.len())
      .map(|i| {
        visuals
          .get(i)
          .map(|vis| resolve_edge_paint(vis.kind, vis.tone, vis.color, theme))
      })
      .collect();

    self.body_buf.push_str("  <g class=\"edges\">\n");
    for &i in &order {
      let edge = &routed[i];
      let (Some(vis), Some(paint)) = (visuals.get(i), paints.get(i).and_then(|p| p.as_ref()))
      else {
        continue;
      };
      let stroke = paint.stroke.as_str();
      let (stroke_width, dash_opt, draw_halo) = match vis.line_style_override {
        Some(EdgeLineStyle::Solid) => (theme.edge(EdgeKind::Normal).stroke_width, None, false),
        Some(EdgeLineStyle::Dashed) => (
          theme.edge(EdgeKind::Normal).stroke_width,
          Some("6 4"),
          false,
        ),
        Some(EdgeLineStyle::Dotted) => (1.9, Some("2 4"), false),
        Some(EdgeLineStyle::Thick) => (theme.edge(EdgeKind::Main).stroke_width, None, true),
        None => {
          let dash = match vis.dashed_override {
            Some(true) => Some("6 4"),
            Some(false) => None,
            None => paint.dash_array,
          };
          (paint.stroke_width, dash, vis.kind == EdgeKind::Main)
        }
      };
      let is_dashed = dash_opt.is_some();
      let dash_attr = dash_opt
        .map(|d| format!(r#" stroke-dasharray="{d}""#))
        .unwrap_or_default();
      let period_style = dash_opt
        .and_then(dash_period_px)
        .filter(|&p| p != 20)
        .map(|p| format!(r#" style="--specdraw-period:{p}""#))
        .unwrap_or_default();

      let start_marker_id = vis
        .start_marker
        .map(|m| self.ensure_colored_marker(m, stroke, &theme.bg, paint.is_custom_color));
      let end_marker_id = vis
        .end_marker
        .map(|m| self.ensure_colored_marker(m, stroke, &theme.bg, paint.is_custom_color));

      let start_marker = start_marker_id
        .as_deref()
        .map(|m| format!(r#" marker-start="url(#{m})""#))
        .unwrap_or_default();
      let end_marker = end_marker_id
        .as_deref()
        .map(|m| format!(r#" marker-end="url(#{m})""#))
        .unwrap_or_default();

      let key_esc = xml_escape(&edge.key);
      let from_esc = xml_escape(&edge.from_id);
      let to_esc = xml_escape(&edge.to_id);
      let from_side_str = side_str(edge.from_side);
      let to_side_str = side_str(edge.to_side);
      let flow_attr = vis.flow.flow_attr();
      let explicit_attr = vis.flow.explicit_attr();
      let points_attr = if self.mode == TextRenderMode::BrowserClean && edge.from_id != edge.to_id {
        let mut s = format!(r#" data-edge-points="{}""#, encode_point_list(&edge.points));
        if !edge.user_waypoints.is_empty() {
          s.push_str(&format!(
            r#" data-edge-waypoints="{}""#,
            encode_point_list(&edge.user_waypoints)
          ));
        }
        s
      } else {
        String::new()
      };

      // Subtle halo behind main/thick edges so crossings read unmistakably cleanly.
      if draw_halo {
        self.body_buf.push_str(&format!(
          r#"    <path data-edge-halo="{key_esc}" data-from="{from_esc}" data-to="{to_esc}" d="{}" fill="none" stroke="{}" stroke-width="{:.1}" stroke-linecap="round" stroke-linejoin="round" opacity="0.85"/>"#,
          edge.svg_path,
          theme.bg,
          stroke_width + 3.0
        ));
        buf_nl(&mut self.body_buf);
      }

      self.body_buf.push_str(&format!(
        r#"    <path class="specdraw-edge" data-edge="{key_esc}" data-from="{from_esc}" data-to="{to_esc}" data-from-side="{from_side_str}" data-to-side="{to_side_str}" data-dashed="{is_dashed}" data-flow="{flow_attr}" data-flow-explicit="{explicit_attr}"{points_attr} d="{}" fill="none" stroke="{stroke}" stroke-width="{:.1}" stroke-linecap="round" stroke-linejoin="round"{dash_attr}{period_style}{start_marker}{end_marker}/>"#,
        edge.svg_path,
        stroke_width
      ));
      buf_nl(&mut self.body_buf);

      // BrowserClean-only flowing pulse overlay for solid edges + 12px invisible click hit target.
      if self.mode == TextRenderMode::BrowserClean {
        if !is_dashed {
          self.body_buf.push_str(&format!(
            r#"    <path class="specdraw-pulse" data-edge-pulse="{key_esc}" data-from="{from_esc}" data-to="{to_esc}" data-flow="{flow_attr}" data-flow-explicit="{explicit_attr}" d="{}" fill="none" stroke="{stroke}" stroke-width="{:.1}" stroke-linecap="round" stroke-linejoin="round" stroke-dasharray="14 42"/>"#,
            edge.svg_path,
            stroke_width + 0.85
          ));
          buf_nl(&mut self.body_buf);
        }

        self.body_buf.push_str(&format!(
          r#"    <path class="specdraw-edge-hit" data-edge="{key_esc}" data-from="{from_esc}" data-to="{to_esc}" d="{}" fill="none" stroke="transparent" stroke-width="12" pointer-events="stroke"/>"#,
          edge.svg_path,
        ));
        buf_nl(&mut self.body_buf);
      }
    }
    self.body_buf.push_str("  </g>\n");

    // Draw pill labels & step badges on top of all wires.
    self.body_buf.push_str("  <g class=\"edge-labels\">\n");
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
      let (Some(vis), Some(paint)) = (visuals.get(i), paints.get(i).and_then(|p| p.as_ref()))
      else {
        continue;
      };
      let key_esc = xml_escape(&edge.key);
      let from_esc = xml_escape(&edge.from_id);
      let to_esc = xml_escape(&edge.to_id);

      if let Some(rect) = edge.label_rect
        && let Some(label_text) = vis.label
      {
        self.body_buf.push_str(&format!(
          r#"    <g data-edge-label="{key_esc}" data-edge="{key_esc}" data-from="{from_esc}" data-to="{to_esc}" data-label-cx="{:.1}" data-label-cy="{:.1}">"#,
          rect.center_x(),
          rect.center_y(),
        ));
        buf_nl(&mut self.body_buf);

        let rx = (rect.h * 0.5).min(11.0);
        self.body_buf.push_str(&format!(
          r#"      <rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{rx:.1}" fill="{}" stroke="{}" stroke-width="1"/>"#,
          rect.x, rect.y, rect.w, rect.h, paint.pill_bg, paint.pill_border
        ));
        buf_nl(&mut self.body_buf);

        let text_offset_x = if let Some(step_num) = vis.step {
          let cx = rect.x + 11.0;
          let cy = rect.center_y();
          self.render_step_badge(
            cx,
            cy,
            step_num,
            paint.badge_bg.as_str(),
            paint.badge_ink.as_str(),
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
        self.body_buf.push_str(&shaped.render_svg_text(
          text_area_x as f32,
          text_top as f32,
          text_area_w as f32,
          TextAlign::Center,
          &paint.pill_ink,
          mode,
        ));
        self.body_buf.push_str("    </g>\n");
      } else if let (Some(step_num), Some(center)) = (vis.step, edge.badge_center) {
        self.body_buf.push_str(&format!(
          r#"    <g data-edge-label="{key_esc}" data-edge="{key_esc}" data-from="{from_esc}" data-to="{to_esc}" data-label-cx="{:.1}" data-label-cy="{:.1}">"#,
          center.x, center.y
        ));
        buf_nl(&mut self.body_buf);
        self.render_step_badge(
          center.x,
          center.y,
          step_num,
          paint.badge_bg.as_str(),
          paint.badge_ink.as_str(),
          badge_style,
          text_engine,
          mode,
        );
        self.body_buf.push_str("    </g>\n");
      }
    }
    self.body_buf.push_str("  </g>\n");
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
    self.body_buf.push_str(&format!(
      r#"      <circle cx="{cx:.2}" cy="{cy:.2}" r="8.0" fill="{bg}"/>"#
    ));
    buf_nl(&mut self.body_buf);
    let num_str = step_num.to_string();
    let shaped = text_engine.shape(&num_str, badge_style, None);
    let top_y = cy - f64::from(shaped.total_height) * 0.5;
    self.body_buf.push_str(&shaped.render_svg_text(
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

    self.body_buf.push_str("  <g class=\"legend\">\n");
    self.body_buf.push_str(&format!(
      r#"    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="8" fill="{}" stroke="{}" stroke-width="1"/>"#,
      bar_rect.x, bar_rect.y, bar_rect.w, bar_rect.h, theme.surface, theme.border_subtle
    ));
    buf_nl(&mut self.body_buf);

    let mut cur_x = bar_rect.x + 14.0;
    let mid_y = bar_rect.center_y();
    for (item, item_w) in measured {
      let es = theme.edge(item.kind);
      let dash_attr = es
        .dash_array
        .map(|d| format!(r#" stroke-dasharray="{d}""#))
        .unwrap_or_default();
      self.body_buf.push_str(&format!(
        r#"    <line x1="{cur_x:.1}" y1="{mid_y:.1}" x2="{:.1}" y2="{mid_y:.1}" stroke="{}" stroke-width="{:.1}" stroke-linecap="round"{dash_attr}/>"#,
        cur_x + 22.0,
        es.stroke,
        es.stroke_width
      ));
      buf_nl(&mut self.body_buf);

      let shaped = text_engine.shape(&item.label, style, None);
      let text_top = bar_rect.y + (bar_h - f64::from(shaped.total_height)) * 0.5;
      self.body_buf.push_str(&shaped.render_svg_text(
        (cur_x + 28.0) as f32,
        text_top as f32,
        200.0,
        TextAlign::Left,
        &theme.ink_secondary,
        mode,
      ));
      cur_x += item_w;
    }

    self.body_buf.push_str("  </g>\n");
  }

  /// Finishes and returns the complete SVG document string.
  #[must_use]
  pub fn finish(self) -> String {
    let total_cap = self.head_buf.len() + self.extra_defs.len() + self.body_buf.len() + 24;
    let mut out = String::with_capacity(total_cap);
    out.push_str(&self.head_buf);
    out.push_str(&self.extra_defs);
    out.push_str("  </defs>\n");
    out.push_str(&self.body_buf);
    out.push_str("</svg>\n");
    out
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

fn format_marker_def(id: &str, template: &str, color: &str, bg_fill: &str) -> String {
  match template {
    "arrow-main" | "arrow-normal" | "arrow-dashed" | "arrow-error" => format!(
      r#"    <marker id="{id}" viewBox="0 0 10 10" refX="8.5" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
      <path d="M 1 1.6 L 9 5 L 1 8.4 z" fill="{color}"/>
    </marker>
"#
    ),
    "uml-hollow-triangle" => format!(
      r#"    <marker id="{id}" viewBox="0 0 12 12" refX="11" refY="6" markerWidth="10" markerHeight="10" orient="auto-start-reverse">
      <path d="M 1 1.5 L 11 6 L 1 10.5 Z" fill="{bg_fill}" stroke="{color}" stroke-width="1.4" stroke-linejoin="round"/>
    </marker>
"#
    ),
    "uml-filled-diamond" => format!(
      r#"    <marker id="{id}" viewBox="0 0 14 10" refX="13" refY="5" markerWidth="12" markerHeight="9" orient="auto-start-reverse">
      <path d="M 1 5 L 7 1.2 L 13 5 L 7 8.8 Z" fill="{color}" stroke="{color}" stroke-width="1.2" stroke-linejoin="round"/>
    </marker>
"#
    ),
    "uml-hollow-diamond" => format!(
      r#"    <marker id="{id}" viewBox="0 0 14 10" refX="13" refY="5" markerWidth="12" markerHeight="9" orient="auto-start-reverse">
      <path d="M 1 5 L 7 1.2 L 13 5 L 7 8.8 Z" fill="{bg_fill}" stroke="{color}" stroke-width="1.3" stroke-linejoin="round"/>
    </marker>
"#
    ),
    "uml-open-arrow" => format!(
      r#"    <marker id="{id}" viewBox="0 0 10 10" refX="8.5" refY="5" markerWidth="8" markerHeight="8" orient="auto-start-reverse">
      <path d="M 1.5 1.8 L 8.8 5 L 1.5 8.2" fill="none" stroke="{color}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
    </marker>
"#
    ),
    "marker-cross" => format!(
      r#"    <marker id="{id}" viewBox="0 0 12 12" refX="10" refY="6" markerWidth="9" markerHeight="9" orient="auto-start-reverse">
      <path d="M 2.5 2.5 L 9.5 9.5 M 9.5 2.5 L 2.5 9.5" fill="none" stroke="{color}" stroke-width="1.7" stroke-linecap="round"/>
    </marker>
"#
    ),
    "marker-dot" => format!(
      r#"    <marker id="{id}" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
      <circle cx="5" cy="5" r="3.2" fill="{color}"/>
    </marker>
"#
    ),
    "er-one" => format!(
      r#"    <marker id="{id}" viewBox="0 0 14 12" refX="12" refY="6" markerWidth="12" markerHeight="10" orient="auto-start-reverse">
      <line x1="6" y1="1.5" x2="6" y2="10.5" stroke="{color}" stroke-width="1.6" stroke-linecap="round"/>
      <line x1="10" y1="1.5" x2="10" y2="10.5" stroke="{color}" stroke-width="1.6" stroke-linecap="round"/>
    </marker>
"#
    ),
    "er-zero-one" => format!(
      r#"    <marker id="{id}" viewBox="0 0 16 12" refX="14" refY="6" markerWidth="14" markerHeight="10" orient="auto-start-reverse">
      <circle cx="5" cy="6" r="3.1" fill="{bg_fill}" stroke="{color}" stroke-width="1.5"/>
      <line x1="11.5" y1="1.5" x2="11.5" y2="10.5" stroke="{color}" stroke-width="1.6" stroke-linecap="round"/>
    </marker>
"#
    ),
    "er-one-more" => format!(
      r#"    <marker id="{id}" viewBox="0 0 16 12" refX="14" refY="6" markerWidth="14" markerHeight="10" orient="auto-start-reverse">
      <line x1="4" y1="1.5" x2="4" y2="10.5" stroke="{color}" stroke-width="1.6" stroke-linecap="round"/>
      <path d="M 14 1.5 L 5.5 6 L 14 10.5 M 5.5 6 L 14 6" fill="none" stroke="{color}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
    </marker>
"#
    ),
    "er-zero-more" => format!(
      r#"    <marker id="{id}" viewBox="0 0 18 12" refX="16" refY="6" markerWidth="15" markerHeight="10" orient="auto-start-reverse">
      <circle cx="4.5" cy="6" r="3.0" fill="{bg_fill}" stroke="{color}" stroke-width="1.5"/>
      <path d="M 16 1.5 L 8 6 L 16 10.5 M 8 6 L 16 6" fill="none" stroke="{color}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
    </marker>
"#
    ),
    _ => format!(
      r#"    <marker id="{id}" viewBox="0 0 10 10" refX="8.5" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
      <path d="M 1 1.6 L 9 5 L 1 8.4 z" fill="{color}"/>
    </marker>
"#
    ),
  }
}

fn sanitize_color_suffix(color: &str) -> String {
  color
    .chars()
    .filter(char::is_ascii_alphanumeric)
    .map(|c| c.to_ascii_lowercase())
    .collect()
}

fn dash_period_px(dash_array: &str) -> Option<u32> {
  let sum: u32 = dash_array
    .split_whitespace()
    .filter_map(|tok| tok.parse::<u32>().ok())
    .sum();
  if sum == 0 { None } else { Some(sum * 2) }
}

const fn side_str(side: Side) -> &'static str {
  match side {
    Side::Top => "top",
    Side::Bottom => "bottom",
    Side::Left => "left",
    Side::Right => "right",
  }
}

fn encode_point_list(points: &[crate::geometry::Point]) -> String {
  let mut out = String::with_capacity(points.len() * 12);
  for (i, pt) in points.iter().enumerate() {
    if i > 0 {
      out.push(';');
    }
    out.push_str(&format!("{:.1},{:.1}", pt.x, pt.y));
  }
  out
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

/// Renders a pure-SVG cloud-native `cloud` card strictly inside `r` with a dashed inner
/// cloud-rim and a left-anchored 3-lobe cloud vector emblem (shared by `arch` and `flowchart`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_cloud_node_shape(
  canvas: &mut SvgCanvas,
  r: Rect,
  fill: &str,
  stroke: &str,
  stroke_w: f64,
  pal: &crate::theme::TonePalette,
  dash_attr: &str,
  shadow_attr: &str,
  draw_default_emblem: bool,
) {
  let rx = 16.0_f64.min(r.h * 0.42);
  let inner_w = (r.w - 7.0).max(8.0);
  let inner_h = (r.h - 7.0).max(8.0);
  let inner_rx = (rx - 3.0).max(4.0);
  canvas.push_raw(&format!(
    r#"      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="{rx:.1}" fill="{fill}" stroke="{stroke}" stroke-width="{stroke_w:.1}"{dash_attr}{shadow_attr}/>
      <rect x="{ix:.1}" y="{iy:.1}" width="{iw:.1}" height="{ih:.1}" rx="{irx:.1}" fill="none" stroke="{bd}" stroke-width="0.9" stroke-dasharray="4 3" opacity="0.55"/>
"#,
    x = r.x,
    y = r.y,
    w = r.w,
    h = r.h,
    ix = r.x + 3.5,
    iy = r.y + 3.5,
    iw = inner_w,
    ih = inner_h,
    irx = inner_rx,
    bd = pal.border,
  ));
  if draw_default_emblem {
    let ex = r.x + 22.0;
    let ey = r.center_y() + 0.8;
    canvas.push_raw(&format!(
      r#"      <path d="M {c0:.1} {cb:.1} H {c1:.1} C {c2:.1} {cb:.1} {c2:.1} {cm:.1} {c3:.1} {cm:.1} C {c3:.1} {ct:.1} {c4:.1} {ct2:.1} {c5:.1} {cl:.1} C {c6:.1} {cl2:.1} {c7:.1} {cb:.1} {c0:.1} {cb:.1} Z" fill="{hbg}" stroke="{acc}" stroke-width="1.45" stroke-linejoin="round"/>
"#,
      hbg = pal.header_bg,
      acc = pal.accent,
      c0 = ex - 6.4,
      c1 = ex + 6.6,
      c2 = ex + 10.6,
      c3 = ex + 6.0,
      c4 = ex - 2.0,
      c5 = ex - 4.0,
      c6 = ex - 9.0,
      c7 = ex - 10.6,
      cb = ey + 5.2,
      cm = ey - 0.8,
      ct = ey - 6.6,
      ct2 = ey - 7.4,
      cl = ey - 2.1,
      cl2 = ey - 2.5,
    ));
  }
}

/// Renders a pure-SVG octagonal `gateway` card strictly inside `r` with chamfered ingress/egress
/// corners, a top accent rail, and an optional left-anchored bidirectional routing emblem.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_gateway_node_shape(
  canvas: &mut SvgCanvas,
  r: Rect,
  fill: &str,
  stroke: &str,
  stroke_w: f64,
  pal: &crate::theme::TonePalette,
  dash_attr: &str,
  shadow_attr: &str,
  draw_default_emblem: bool,
) {
  let cut = 9.0_f64.min(r.h * 0.24);
  canvas.push_raw(&format!(
    r#"      <polygon points="{x1:.1},{y:.1} {x2:.1},{y:.1} {rgt:.1},{y1:.1} {rgt:.1},{y2:.1} {x2:.1},{bot:.1} {x1:.1},{bot:.1} {x:.1},{y2:.1} {x:.1},{y1:.1}" fill="{fill}" stroke="{stroke}" stroke-width="{stroke_w:.1}"{dash_attr}{shadow_attr}/>
      <line x1="{tx1:.1}" y1="{ty:.1}" x2="{tx2:.1}" y2="{ty:.1}" stroke="{acc}" stroke-width="2.6" stroke-linecap="round"/>
"#,
    x = r.x,
    x1 = r.x + cut,
    x2 = r.right() - cut,
    rgt = r.right(),
    y = r.y,
    y1 = r.y + cut,
    y2 = r.bottom() - cut,
    bot = r.bottom(),
    tx1 = r.x + cut + 4.0,
    tx2 = (r.right() - cut - 4.0).max(r.x + cut + 12.0),
    ty = r.y + 2.6,
    acc = pal.accent,
  ));
  if draw_default_emblem {
    let ex = r.x + 21.0;
    let ey = r.center_y();
    canvas.push_raw(&format!(
      r#"      <rect x="{bx:.1}" y="{by:.1}" width="20" height="20" rx="5" fill="{hbg}" stroke="{bd}" stroke-width="0.9"/>
      <path d="M {al:.1} {au:.1} H {ar:.1} M {ah1:.1} {au1:.1} L {ar:.1} {au:.1} L {ah1:.1} {au2:.1} M {ar:.1} {ad:.1} H {al:.1} M {ah2:.1} {ad1:.1} L {al:.1} {ad:.1} L {ah2:.1} {ad2:.1}" fill="none" stroke="{acc}" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round"/>
"#,
      bx = ex - 10.0,
      by = ey - 10.0,
      al = ex - 5.8,
      ar = ex + 5.8,
      ah1 = ex + 2.4,
      ah2 = ex - 2.4,
      au = ey - 3.2,
      au1 = ey - 6.0,
      au2 = ey - 0.4,
      ad = ey + 3.2,
      ad1 = ey + 0.4,
      ad2 = ey + 6.0,
      hbg = pal.header_bg,
      bd = pal.border,
      acc = pal.accent,
    ));
  }
}

/// Renders a pure-SVG twin-layer in-memory `cache` card strictly inside `r` with a bottom depth
/// plate and an optional left-anchored lightning-bolt halo emblem.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_cache_node_shape(
  canvas: &mut SvgCanvas,
  r: Rect,
  fill: &str,
  stroke: &str,
  stroke_w: f64,
  pal: &crate::theme::TonePalette,
  dash_attr: &str,
  shadow_attr: &str,
  draw_default_emblem: bool,
) {
  let plate_offset = 4.0;
  let front_h = (r.h - plate_offset).max(24.0);
  canvas.push_raw(&format!(
    r#"      <rect x="{px:.1}" y="{py:.1}" width="{pw:.1}" height="{ph:.1}" rx="9" fill="{hbg}" stroke="{bd}" stroke-width="1.2"/>
      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{fh:.1}" rx="9" fill="{fill}" stroke="{stroke}" stroke-width="{stroke_w:.1}"{dash_attr}{shadow_attr}/>
"#,
    px = r.x + 4.0,
    py = r.y + plate_offset,
    pw = (r.w - 8.0).max(16.0),
    ph = front_h,
    x = r.x,
    y = r.y,
    w = r.w,
    fh = front_h,
    hbg = pal.header_bg,
    bd = pal.border,
  ));
  if draw_default_emblem {
    let ex = r.x + 21.0;
    let ey = r.y + front_h * 0.5;
    canvas.push_raw(&format!(
      r#"      <circle cx="{ex:.1}" cy="{ey:.1}" r="10.5" fill="{hbg}" stroke="{bd}" stroke-width="0.9"/>
      <polygon points="{b0x:.1},{b0y:.1} {b1x:.1},{b1y:.1} {b2x:.1},{b2y:.1} {b3x:.1},{b3y:.1} {b4x:.1},{b4y:.1} {b5x:.1},{b5y:.1}" fill="{acc}"/>
"#,
      hbg = pal.header_bg,
      bd = pal.border,
      acc = pal.accent,
      b0x = ex + 1.2,
      b0y = ey - 6.8,
      b1x = ex - 4.6,
      b1y = ey + 0.8,
      b2x = ex - 0.3,
      b2y = ey + 0.8,
      b3x = ex - 1.6,
      b3y = ey + 6.8,
      b4x = ex + 4.8,
      b4y = ey - 0.9,
      b5x = ex + 0.4,
      b5y = ey - 0.9,
    ));
  }
}

/// Renders a pure-SVG persona `user` card strictly inside `r` with an optional left-anchored
/// circular avatar medallion matching the C4 Person visual language.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_user_node_shape(
  canvas: &mut SvgCanvas,
  r: Rect,
  fill: &str,
  stroke: &str,
  stroke_w: f64,
  pal: &crate::theme::TonePalette,
  dash_attr: &str,
  shadow_attr: &str,
  draw_default_emblem: bool,
) {
  canvas.push_raw(&format!(
    r#"      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="14" fill="{fill}" stroke="{stroke}" stroke-width="{stroke_w:.1}"{dash_attr}{shadow_attr}/>
"#,
    x = r.x,
    y = r.y,
    w = r.w,
    h = r.h,
  ));
  if draw_default_emblem {
    let ex = r.x + 22.0;
    let ey = r.center_y();
    canvas.push_raw(&format!(
      r#"      <circle cx="{ex:.1}" cy="{ey:.1}" r="11.5" fill="{hbg}" stroke="{acc}" stroke-width="1.35"/>
      <circle cx="{ex:.1}" cy="{hy:.1}" r="3.4" fill="{acc}"/>
      <path d="M {sl:.1} {sb:.1} C {sl:.1} {sc:.1} {sr:.1} {sc:.1} {sr:.1} {sb:.1} Z" fill="{acc}"/>
"#,
      hbg = pal.header_bg,
      acc = pal.accent,
      hy = ey - 3.2,
      sl = ex - 6.2,
      sr = ex + 6.2,
      sb = ey + 6.6,
      sc = ey + 1.2,
    ));
  }
}
