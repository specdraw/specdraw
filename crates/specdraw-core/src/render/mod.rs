//! High-level rendering engine unifying layout, routing, linting, dual-mode SVG
//! generation, and headless PNG / PDF / PPTX export.

pub(crate) mod export;
pub mod icons;
#[cfg(feature = "export-pptx")]
pub(crate) mod pptx;
pub(crate) mod svg;

#[cfg(feature = "export-raster")]
pub use export::{
  RgbaImage, rasterize_svg_to_png, rasterize_svg_to_png_at_width, rasterize_svg_to_rgba,
  rasterize_svg_to_rgba_at_width,
};

#[cfg(any(feature = "export-raster", feature = "export-pdf"))]
use std::sync::Arc;

use thiserror::Error;

use crate::diagnostics::ValidationReport;
use crate::ir::{Diagram, Document, validate_document_with_icons};
use crate::layout;
use crate::lint::{LintScene, check_missing_glyphs, lint_scene_with_extra_and_icons};
use crate::render::icons::CustomIconRegistry;
use crate::text::{FontBundle, TextEngine};
use crate::theme::ResolvedTheme;

/// Errors returned while rendering or exporting a diagram.
#[derive(Debug, Error)]
pub enum RenderError {
  #[error("SVG parse error during export: {0}")]
  SvgParse(String),
  #[error("PNG rasterization error: {0}")]
  Raster(String),
  #[error("PDF export error: {0}")]
  Pdf(String),
  #[error("PPTX export error: {0}")]
  Pptx(String),
}

/// Selects which SVG outputs [`Engine::render_with_target`] emits after layout and routing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RenderTarget {
  /// Skip SVG serialization completely (only runs layout, routing, and 8-gate geometric lint).
  LintOnly,
  /// Emit only `BrowserClean` SVG (`svg_usvg` is left empty).
  BrowserOnly,
  /// Emit only `UsvgExact` SVG (`svg` is left empty) for headless PNG / RGBA / PDF export.
  UsvgOnly,
  /// Emit both `BrowserClean` and `UsvgExact` SVGs in one layout pass.
  #[default]
  Dual,
}

impl RenderTarget {
  /// Chooses the minimal [`RenderTarget`] satisfying the requested browser and usvg outputs.
  #[must_use]
  pub const fn from_outputs(want_browser: bool, want_usvg: bool) -> Self {
    match (want_browser, want_usvg) {
      (false, false) => Self::LintOnly,
      (true, false) => Self::BrowserOnly,
      (false, true) => Self::UsvgOnly,
      (true, true) => Self::Dual,
    }
  }

  /// Returns `true` when `BrowserClean` SVG output should be emitted.
  #[must_use]
  pub const fn wants_browser(self) -> bool {
    matches!(self, Self::BrowserOnly | Self::Dual)
  }

  /// Returns `true` when `UsvgExact` SVG output should be emitted.
  #[must_use]
  pub const fn wants_usvg(self) -> bool {
    matches!(self, Self::UsvgOnly | Self::Dual)
  }
}

/// Complete rendered output for a declarative diagram document.
#[derive(Debug, Clone)]
pub struct RenderedDiagram {
  /// Public standard SVG (`BrowserClean` mode — ideal for docs, browsers, Desktop Studio).
  pub svg: String,
  /// Internal exact-coordinate SVG (`UsvgExact` mode — fed to `resvg`/`svg2pdf` for 0.00px parity).
  pub svg_usvg: String,
  pub width: u32,
  pub height: u32,
  /// Laid-out entity geometry (nodes, edges, labels, groups) used for deterministic linting
  /// and Desktop Studio hit-testing / focus-panning.
  pub scene: LintScene,
  /// Full IR validation + 8-gate geometric lint report.
  pub report: ValidationReport,
}

/// Reusable pure-Rust diagram validation and rendering engine.
///
/// Constructing an [`Engine`] once and reusing it across multiple diagrams avoids
/// reloading font databases on every render call.
///
/// # Example
///
/// ```
/// # #[cfg(feature = "bundled-fonts")]
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// use specdraw_core::ir::{DiagramKind, Document};
/// use specdraw_core::render::{Engine, RenderTarget};
/// use specdraw_core::templates::starter_yaml;
///
/// let doc = Document::parse(&starter_yaml(DiagramKind::Flowchart, "demo"))?;
/// let mut engine = Engine::bundled();
///
/// // Fast validation without SVG serialization:
/// let report = engine.validate(&doc);
/// assert!(report.ok);
///
/// // Render browser-clean pure SVG:
/// let rendered = engine.render_with_target(&doc, RenderTarget::BrowserOnly)?;
/// assert!(rendered.width > 0 && rendered.height > 0);
/// # Ok(())
/// # }
/// # #[cfg(not(feature = "bundled-fonts"))]
/// # fn main() {}
/// ```
pub struct Engine {
  bundle: FontBundle,
  text: TextEngine,
  icons: CustomIconRegistry,
  #[cfg(any(feature = "export-raster", feature = "export-pdf"))]
  usvg_fontdb: Arc<resvg::usvg::fontdb::Database>,
}

impl Engine {
  /// Builds an engine preloaded with the bundled SIL OFL 1.1 fonts.
  #[cfg(feature = "bundled-fonts")]
  #[must_use]
  pub fn bundled() -> Self {
    Self::from_bundle(FontBundle::bundled())
  }

  /// Builds an engine from a caller-supplied [`FontBundle`] (e.g. on `wasm32`).
  #[must_use]
  pub fn from_bundle(bundle: FontBundle) -> Self {
    let text = TextEngine::from_bundle(&bundle);
    #[cfg(any(feature = "export-raster", feature = "export-pdf"))]
    let usvg_fontdb = export::build_usvg_fontdb(&bundle);
    Self {
      bundle,
      text,
      icons: CustomIconRegistry::default(),
      #[cfg(any(feature = "export-raster", feature = "export-pdf"))]
      usvg_fontdb,
    }
  }

  /// Attaches a sanitized [`CustomIconRegistry`] to this engine.
  #[must_use]
  pub fn with_icons(mut self, icons: CustomIconRegistry) -> Self {
    self.icons = icons;
    self
  }

  /// Replaces the active [`CustomIconRegistry`] in place.
  pub fn set_icons(&mut self, icons: CustomIconRegistry) {
    self.icons = icons;
  }

  /// Loads sanitized custom `.svg` icons from `dir` into this engine.
  #[cfg(not(target_arch = "wasm32"))]
  pub fn with_icon_dir(mut self, dir: &std::path::Path) -> Result<Self, String> {
    self.icons = CustomIconRegistry::load_dir(dir)?;
    Ok(self)
  }

  /// Returns the active [`CustomIconRegistry`].
  #[must_use]
  pub fn icons(&self) -> &CustomIconRegistry {
    &self.icons
  }

  /// Returns the underlying [`FontBundle`].
  #[must_use]
  pub fn font_bundle(&self) -> &FontBundle {
    &self.bundle
  }

  /// Returns a mutable handle to the internal `TextEngine` for exact glyph shaping.
  pub(crate) fn text_engine_mut(&mut self) -> &mut TextEngine {
    &mut self.text
  }

  /// Runs IR structural validation + diagram layout + orthogonal routing + all 8 geometric lint gates.
  ///
  /// Skips SVG serialization (`RenderTarget::LintOnly`) for minimal latency.
  #[must_use]
  pub fn validate(&mut self, doc: &Document) -> ValidationReport {
    let mut ir_report = validate_document_with_icons(doc, &self.icons);
    if !ir_report.ok {
      let missing = check_missing_glyphs(doc, &mut self.text);
      if !missing.is_empty() {
        let summary = ir_report.summary.take();
        let mut diagnostics = ir_report.diagnostics;
        diagnostics.extend(missing);
        ir_report = ValidationReport::from_parts(diagnostics, ir_report.metrics);
        if let Some(s) = summary {
          ir_report = ir_report.with_summary(s);
        }
      }
      return ir_report;
    }

    match self.render_with_target(doc, RenderTarget::LintOnly) {
      Ok(rendered) => rendered.report,
      Err(_) => ir_report,
    }
  }

  /// Layouts, routes, lints, and renders a [`Document`] into dual-mode pure SVG.
  pub fn render(&mut self, doc: &Document) -> Result<RenderedDiagram, RenderError> {
    self.render_with_target(doc, RenderTarget::Dual)
  }

  /// Layouts, routes, lints, and emits only the requested [`RenderTarget`] SVG output(s).
  pub fn render_with_target(
    &mut self,
    doc: &Document,
    target: RenderTarget,
  ) -> Result<RenderedDiagram, RenderError> {
    let theme = ResolvedTheme::resolve(&doc.theme);
    let overrides = doc.resolve_overrides();

    let (svg, svg_usvg, scene) = match &doc.diagram {
      Diagram::Arch(arch) => layout::arch::render_arch(
        doc,
        arch,
        &theme,
        &overrides,
        &mut self.text,
        &self.icons,
        target,
      ),
      Diagram::Mindmap(mindmap) => {
        layout::mindmap::render_mindmap(doc, mindmap, &theme, &overrides, &mut self.text, target)
      }
      Diagram::Sequence(seq) => {
        layout::sequence::render_sequence(doc, seq, &theme, &overrides, &mut self.text, target)
      }
      Diagram::Flowchart(flow) => layout::flowchart::render_flowchart(
        doc,
        flow,
        &theme,
        &overrides,
        &mut self.text,
        &self.icons,
        target,
      ),
      Diagram::Class(class_diag) => {
        layout::class::render_class(doc, class_diag, &theme, &overrides, &mut self.text, target)
      }
      Diagram::Er(er) => layout::er::render_er(doc, er, &theme, &overrides, &mut self.text, target),
      Diagram::State(state_diag) => {
        layout::state::render_state(doc, state_diag, &theme, &overrides, &mut self.text, target)
      }
      Diagram::C4(c4_diag) => layout::c4::render_c4(
        doc,
        c4_diag,
        &theme,
        &overrides,
        &mut self.text,
        &self.icons,
        target,
      ),
      Diagram::Gantt(gantt_diag) => {
        layout::gantt::render_gantt(doc, gantt_diag, &theme, &overrides, &mut self.text, target)
      }
    };

    let width = scene.canvas_width;
    let height = scene.canvas_height;
    let missing_glyphs = check_missing_glyphs(doc, &mut self.text);
    let report = lint_scene_with_extra_and_icons(doc, &scene, missing_glyphs, &self.icons);

    Ok(RenderedDiagram {
      svg,
      svg_usvg,
      width,
      height,
      scene,
      report,
    })
  }

  /// Exports a rendered diagram to an RGBA PNG at `scale` (e.g. `2.0` for Retina).
  #[cfg(feature = "export-raster")]
  pub fn export_png(&self, rendered: &RenderedDiagram, scale: f32) -> Result<Vec<u8>, RenderError> {
    if rendered.svg_usvg.is_empty() {
      return Err(RenderError::SvgParse(
        "rendered diagram lacks UsvgExact SVG (render with RenderTarget::Dual or UsvgOnly)".into(),
      ));
    }
    let tree = export::parse_usvg_tree(&rendered.svg_usvg, Arc::clone(&self.usvg_fontdb))?;
    export::tree_to_png(&tree, scale)
  }

  /// Exports a rendered diagram to straight un-premultiplied RGBA pixels at `scale`.
  #[cfg(feature = "export-raster")]
  pub fn export_rgba(
    &self,
    rendered: &RenderedDiagram,
    scale: f32,
  ) -> Result<RgbaImage, RenderError> {
    if rendered.svg_usvg.is_empty() {
      return Err(RenderError::SvgParse(
        "rendered diagram lacks UsvgExact SVG (render with RenderTarget::Dual or UsvgOnly)".into(),
      ));
    }
    let tree = export::parse_usvg_tree(&rendered.svg_usvg, Arc::clone(&self.usvg_fontdb))?;
    export::tree_to_rgba(&tree, scale)
  }

  /// Exports a rendered diagram to a crisp vector PDF with auto-subsetted embedded fonts.
  #[cfg(feature = "export-pdf")]
  pub fn export_pdf(&self, rendered: &RenderedDiagram) -> Result<Vec<u8>, RenderError> {
    if rendered.svg_usvg.is_empty() {
      return Err(RenderError::SvgParse(
        "rendered diagram lacks UsvgExact SVG (render with RenderTarget::Dual or UsvgOnly)".into(),
      ));
    }
    let tree = export::parse_usvg_tree(&rendered.svg_usvg, Arc::clone(&self.usvg_fontdb))?;
    export::tree_to_pdf(&tree)
  }

  /// Exports both PNG and PDF while parsing the `usvg::Tree` only once.
  #[cfg(all(feature = "export-raster", feature = "export-pdf"))]
  pub fn export_png_and_pdf(
    &self,
    rendered: &RenderedDiagram,
    scale: f32,
  ) -> Result<(Vec<u8>, Vec<u8>), RenderError> {
    if rendered.svg_usvg.is_empty() {
      return Err(RenderError::SvgParse(
        "rendered diagram lacks UsvgExact SVG (render with RenderTarget::Dual or UsvgOnly)".into(),
      ));
    }
    let tree = export::parse_usvg_tree(&rendered.svg_usvg, Arc::clone(&self.usvg_fontdb))?;
    let png = export::tree_to_png(&tree, scale)?;
    let pdf = export::tree_to_pdf(&tree)?;
    Ok((png, pdf))
  }

  /// Exports a rendered diagram to a native editable DrawingML `.pptx` slide deck.
  ///
  /// Maps pure-SVG shapes, orthogonal connectors, arrowheads/UML/ER markers, tech-stack
  /// vector icons, and grouped text boxes into native PowerPoint/Keynote/WPS DrawingML
  /// vector objects on a 16:9 widescreen slide (zero rasterization).
  #[cfg(feature = "export-pptx")]
  pub fn export_pptx(&self, rendered: &RenderedDiagram) -> Result<Vec<u8>, RenderError> {
    let svg_src = if !rendered.svg.is_empty() {
      &rendered.svg
    } else if !rendered.svg_usvg.is_empty() {
      &rendered.svg_usvg
    } else {
      return Err(RenderError::Pptx(
        "rendered diagram has no SVG payload (render with RenderTarget::BrowserOnly, UsvgOnly, or Dual)"
          .into(),
      ));
    };
    pptx::svg_to_pptx(svg_src)
  }

  /// Layouts a [`Document`] once and renders a progressive sequence of stepped pure-SVG
  /// frames (Slide 1 overview + Slides 2..N spotlighting active flows/layers/steps).
  pub fn render_progressive(
    &mut self,
    doc: &Document,
    opts: &crate::progressive::ProgressiveOptions,
  ) -> Result<crate::progressive::ProgressiveRender, RenderError> {
    self.render_progressive_with_target(doc, opts, RenderTarget::Dual)
  }

  /// Layouts a [`Document`] once and renders progressive stepped pure-SVG frames for the
  /// requested [`RenderTarget`].
  pub fn render_progressive_with_target(
    &mut self,
    doc: &Document,
    opts: &crate::progressive::ProgressiveOptions,
    target: RenderTarget,
  ) -> Result<crate::progressive::ProgressiveRender, RenderError> {
    crate::progressive::render_progressive_with_target(self, doc, opts, target)
  }

  /// Exports a [`crate::progressive::ProgressiveRender`] into a single multi-slide
  /// native editable DrawingML `.pptx` deck (`slide1.xml` .. `slideN.xml`).
  #[cfg(feature = "export-pptx")]
  pub fn export_progressive_pptx(
    &self,
    progressive: &crate::progressive::ProgressiveRender,
  ) -> Result<Vec<u8>, RenderError> {
    crate::progressive::export_progressive_pptx(progressive)
  }

  /// Exports a single [`crate::progressive::ProgressiveFrame`] to an RGBA PNG at `scale`.
  #[cfg(feature = "export-raster")]
  pub fn export_progressive_frame_png(
    &self,
    frame: &crate::progressive::ProgressiveFrame,
    scale: f32,
  ) -> Result<Vec<u8>, RenderError> {
    if frame.svg_usvg.is_empty() {
      return Err(RenderError::SvgParse(
        "progressive frame lacks UsvgExact SVG (render with RenderTarget::Dual or UsvgOnly)".into(),
      ));
    }
    let tree = export::parse_usvg_tree(&frame.svg_usvg, Arc::clone(&self.usvg_fontdb))?;
    export::tree_to_png(&tree, scale)
  }

  /// Exports a single [`crate::progressive::ProgressiveFrame`] to a crisp vector PDF.
  #[cfg(feature = "export-pdf")]
  pub fn export_progressive_frame_pdf(
    &self,
    frame: &crate::progressive::ProgressiveFrame,
  ) -> Result<Vec<u8>, RenderError> {
    if frame.svg_usvg.is_empty() {
      return Err(RenderError::SvgParse(
        "progressive frame lacks UsvgExact SVG (render with RenderTarget::Dual or UsvgOnly)".into(),
      ));
    }
    let tree = export::parse_usvg_tree(&frame.svg_usvg, Arc::clone(&self.usvg_fontdb))?;
    export::tree_to_pdf(&tree)
  }
}

#[cfg(all(test, feature = "bundled-fonts"))]
mod tests {
  use super::*;

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn rendered_diagram_exposes_scene_geometry_for_all_golden_fixtures() {
    let fixtures = [
      include_str!("../../../../fixtures/arch-engine.specdraw.yaml"),
      include_str!("../../../../fixtures/mindmap-roadmap.specdraw.yaml"),
      include_str!("../../../../fixtures/sequence-self-heal.specdraw.yaml"),
      include_str!("../../../../fixtures/flowchart-ecommerce.specdraw.yaml"),
      include_str!("../../../../fixtures/class-order-domain.specdraw.yaml"),
      include_str!("../../../../fixtures/er-saas-billing.specdraw.yaml"),
      include_str!("../../../../fixtures/state-order-lifecycle.specdraw.yaml"),
      include_str!("../../../../fixtures/c4-ecommerce-containers.specdraw.yaml"),
      include_str!("../../../../fixtures/gantt-release-roadmap.specdraw.yaml"),
    ];
    let mut engine = Engine::bundled();
    for raw in fixtures {
      let doc = Document::parse(raw).expect("parse fixture");
      let rendered = engine.render(&doc).expect("render fixture");
      assert_eq!(rendered.scene.canvas_width, rendered.width);
      assert_eq!(rendered.scene.canvas_height, rendered.height);
      assert!(!rendered.scene.nodes.is_empty());
      assert!(rendered.report.ok);
    }
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn all_five_theme_presets_render_zero_errors_and_distinct_backdrops_across_all_seven_kinds() {
    use crate::ir::ThemePreset;

    let fixtures = [
      include_str!("../../../../fixtures/arch-engine.specdraw.yaml"),
      include_str!("../../../../fixtures/mindmap-roadmap.specdraw.yaml"),
      include_str!("../../../../fixtures/sequence-self-heal.specdraw.yaml"),
      include_str!("../../../../fixtures/flowchart-ecommerce.specdraw.yaml"),
      include_str!("../../../../fixtures/class-order-domain.specdraw.yaml"),
      include_str!("../../../../fixtures/er-saas-billing.specdraw.yaml"),
      include_str!("../../../../fixtures/state-order-lifecycle.specdraw.yaml"),
      include_str!("../../../../fixtures/c4-ecommerce-containers.specdraw.yaml"),
      include_str!("../../../../fixtures/gantt-release-roadmap.specdraw.yaml"),
    ];
    let mut engine = Engine::bundled();

    for raw in fixtures {
      let mut doc = Document::parse(raw).expect("parse fixture");
      for preset in ThemePreset::ALL {
        doc.theme.preset = preset;
        let rendered = engine.render(&doc).expect("render themed diagram");
        assert!(
          rendered.report.ok,
          "{:?} under {:?} failed lint: {:?}",
          doc.kind(),
          preset,
          rendered.report.diagnostics
        );
        assert!(!rendered.svg.contains("<foreignObject"));
        match preset {
          ThemePreset::Blueprint => assert!(rendered.svg.contains("url(#bp-major)")),
          ThemePreset::Sketch => assert!(rendered.svg.contains("url(#sketch-dots)")),
          ThemePreset::Academic => assert!(rendered.svg.contains("#FFFFFF")),
          ThemePreset::EditorialLight => assert!(rendered.svg.contains("#FAFBFD")),
          ThemePreset::EditorialDark => assert!(rendered.svg.contains("#0B1120")),
        }
      }
    }

    // Also verify PNG + PDF export succeeds for Blueprint, Academic, and Sketch.
    #[cfg(all(feature = "export-raster", feature = "export-pdf"))]
    {
      let mut doc = Document::parse(include_str!(
        "../../../../fixtures/arch-engine.specdraw.yaml"
      ))
      .expect("arch");
      for preset in [
        ThemePreset::Blueprint,
        ThemePreset::Academic,
        ThemePreset::Sketch,
      ] {
        doc.theme.preset = preset;
        let rendered = engine.render(&doc).expect("render arch");
        let (png, pdf) = engine
          .export_png_and_pdf(&rendered, 1.5)
          .expect("export png+pdf");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(pdf.starts_with(b"%PDF-"));
      }
    }
  }

  #[cfg(all(feature = "bundled-fonts", feature = "export-raster"))]
  #[test]
  fn export_rgba_produces_expected_scaled_dimensions_and_unpremultiplies_alpha() {
    let mut engine = Engine::bundled();
    let doc = Document::parse(include_str!(
      "../../../../fixtures/arch-engine.specdraw.yaml"
    ))
    .expect("arch");
    let rendered = engine.render(&doc).expect("render arch");
    let img = engine.export_rgba(&rendered, 2.0).expect("export rgba");
    assert_eq!(img.width, rendered.width * 2);
    assert_eq!(img.height, rendered.height * 2);
    assert_eq!(
      img.rgba.len(),
      (img.width as usize) * (img.height as usize) * 4
    );
    // Top-left canvas background pixel must be opaque.
    assert_eq!(img.rgba[3], 255);

    // Direct unit check for premultiplied -> straight RGBA conversion.
    let straight = export::unpremultiply_rgba(&[
      128, 64, 0, 128, // 50% alpha -> ~255, 128, 0, 128
      0, 0, 0, 0, // fully transparent
      10, 20, 30, 255, // fully opaque passthrough
    ]);
    assert_eq!(
      straight,
      vec![255, 128, 0, 128, 0, 0, 0, 0, 10, 20, 30, 255]
    );
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn bundled_font_assets_match_font_bundle_faces() {
    let assets = FontBundle::bundled_assets();
    let bundle = FontBundle::bundled();
    assert_eq!(assets.len(), 5);
    assert_eq!(bundle.faces().len(), 5);
    for asset in assets {
      assert!(asset.bytes.len() > 10_000);
      assert!(asset.weight == 400 || asset.weight == 700);
    }
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn custom_edge_colors_tones_markers_and_flow_animation_render_and_export_cleanly() {
    use crate::ir::{EdgeOverride, NodeOverride, Tone};

    let mut engine = Engine::bundled();

    // 1. Flowchart & Class default to `data-flow="on"`, while Arch defaults to `data-flow="off"`.
    let flow_doc = Document::from_yaml(include_str!(
      "../../../../fixtures/flowchart-ecommerce.specdraw.yaml"
    ))
    .expect("parse flowchart");
    let flow_rendered = engine.render(&flow_doc).expect("render flowchart");
    assert!(flow_rendered.report.ok);
    assert!(
      flow_rendered
        .svg
        .contains(r#"data-diagram-kind="flowchart""#)
    );
    assert!(flow_rendered.svg.contains(r#"data-flow="on""#));
    assert!(flow_rendered.svg.contains("specdraw-pulse"));
    assert!(flow_rendered.svg.contains("specdraw-edge-hit"));
    assert!(flow_rendered.svg.contains("data-from="));
    assert!(flow_rendered.svg.contains("data-to="));
    // UsvgExact must stay strictly static without browser CSS, pulse overlays, or hit targets.
    assert!(!flow_rendered.svg_usvg.contains("<style>"));
    assert!(!flow_rendered.svg_usvg.contains("specdraw-pulse"));
    assert!(!flow_rendered.svg_usvg.contains("specdraw-edge-hit"));

    // 2. UML Class diagram with custom hex color, semantic tone, node tone override, and explicit animated=false.
    let mut class_doc = Document::from_yaml(include_str!(
      "../../../../fixtures/class-order-domain.specdraw.yaml"
    ))
    .expect("parse class");
    class_doc.overrides.nodes.insert(
      "order".into(),
      NodeOverride {
        tone: Some(Tone::Purple),
        ..NodeOverride::default()
      },
    );
    class_doc.overrides.edges.insert(
      "order->order_item".into(),
      EdgeOverride {
        color: Some("#ec4899".into()),
        animated: Some(false),
        ..EdgeOverride::default()
      },
    );
    class_doc.overrides.edges.insert(
      "stripe_adapter->payment_gateway".into(),
      EdgeOverride {
        tone: Some(Tone::Teal),
        animated: Some(true),
        ..EdgeOverride::default()
      },
    );
    assert!(class_doc.validate().ok);
    let class_rendered = engine.render(&class_doc).expect("render colored class");
    assert!(class_rendered.report.ok);
    assert!(class_rendered.svg.contains("#EC4899"));
    assert!(class_rendered.svg.contains("uml-filled-diamond-cec4899"));
    assert!(class_rendered.svg.contains("uml-hollow-triangle-c0d9488"));
    assert!(class_rendered.svg.contains(r#"data-flow="disabled""#));
    assert!(class_rendered.svg.contains(r#"data-flow-explicit="true""#));

    // Verify colored markers export cleanly through resvg PNG and svg2pdf PDF!
    #[cfg(all(feature = "export-raster", feature = "export-pdf"))]
    {
      let (png, pdf) = engine
        .export_png_and_pdf(&class_rendered, 1.5)
        .expect("export colored class png+pdf");
      assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
      assert!(pdf.starts_with(b"%PDF-"));
    }

    // 3. Invalid edge hex color must fail structural validation cleanly.
    let mut bad_doc = flow_doc;
    bad_doc.overrides.edges.insert(
      "start->auth".into(),
      EdgeOverride {
        color: Some("not-a-hex".into()),
        ..EdgeOverride::default()
      },
    );
    let bad_report = bad_doc.validate();
    assert!(!bad_report.ok);
    assert!(
      bad_report
        .diagnostics
        .iter()
        .any(|d| d.message.contains("invalid hex color"))
    );
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn all_seven_kinds_support_arbitrary_free_drag_without_clipping_or_peer_drift() {
    use crate::ir::NodeOverride;

    let mut engine = Engine::bundled();
    // (fixture_name, yaml, target_node_id, untouched_peer_id, is_sequence)
    let cases = [
      (
        "arch",
        include_str!("../../../../fixtures/arch-engine.specdraw.yaml"),
        "ai_skill",
        "svg_gen",
        false,
      ),
      (
        "mindmap_root",
        include_str!("../../../../fixtures/mindmap-roadmap.specdraw.yaml"),
        "root",
        "b_ir",
        false,
      ),
      (
        "mindmap_branch",
        include_str!("../../../../fixtures/mindmap-roadmap.specdraw.yaml"),
        "b_ir",
        "ir_dual",
        false,
      ),
      (
        "sequence",
        include_str!("../../../../fixtures/sequence-self-heal.specdraw.yaml"),
        "agent",
        "core",
        true,
      ),
      (
        "flowchart",
        include_str!("../../../../fixtures/flowchart-ecommerce.specdraw.yaml"),
        "start",
        "risk",
        false,
      ),
      (
        "class",
        include_str!("../../../../fixtures/class-order-domain.specdraw.yaml"),
        "order",
        "payment_gateway",
        false,
      ),
      (
        "er",
        include_str!("../../../../fixtures/er-saas-billing.specdraw.yaml"),
        "organizations",
        "invoices",
        false,
      ),
      (
        "state",
        include_str!("../../../../fixtures/state-order-lifecycle.specdraw.yaml"),
        "init",
        "authorizing",
        false,
      ),
      (
        "c4",
        include_str!("../../../../fixtures/c4-ecommerce-containers.specdraw.yaml"),
        "customer",
        "order_svc",
        false,
      ),
      (
        "gantt",
        include_str!("../../../../fixtures/gantt-release-roadmap.specdraw.yaml"),
        "ir_spec",
        "studio_inspector",
        false,
      ),
    ];

    let drags: [(f64, f64); 5] = [
      (37.0, -19.0), // arbitrary non-8px pixel placement
      (-420.0, 0.0), // far-left expansion
      (480.0, 0.0),  // far-right expansion
      (0.0, -320.0), // far-top expansion
      (0.0, 360.0),  // far-bottom expansion
    ];

    for (name, yaml, target_id, peer_id, is_seq) in cases {
      let base_doc = Document::from_yaml(yaml).expect("parse fixture");
      let base_res = engine.render(&base_doc).expect("render base");
      let base_target = base_res
        .scene
        .nodes
        .iter()
        .find(|n| n.id == target_id)
        .unwrap_or_else(|| panic!("{name}: missing base target {target_id}"))
        .rect;
      let base_peer = base_res
        .scene
        .nodes
        .iter()
        .find(|n| n.id == peer_id)
        .unwrap_or_else(|| panic!("{name}: missing base peer {peer_id}"))
        .rect;

      for (dx, dy) in drags {
        let eff_dy = if is_seq { 0.0 } else { dy };
        let mut doc = base_doc.clone();
        doc.overrides.nodes.insert(
          target_id.to_owned(),
          NodeOverride {
            dx,
            dy: eff_dy,
            ..NodeOverride::default()
          },
        );
        let moved = engine.render(&doc).expect("render dragged");
        let moved_target = moved
          .scene
          .nodes
          .iter()
          .find(|n| n.id == target_id)
          .unwrap_or_else(|| panic!("{name}: missing moved target {target_id}"))
          .rect;
        let moved_peer = moved
          .scene
          .nodes
          .iter()
          .find(|n| n.id == peer_id)
          .unwrap_or_else(|| panic!("{name}: missing moved peer {peer_id}"))
          .rect;

        // 1. Untouched peer shift must equal exact `origin_shift` (zero re-centering or child jump!).
        assert!(
          ((moved_peer.x - base_peer.x) - moved.scene.origin_shift_x).abs() < 0.05,
          "{name} ({dx},{eff_dy}): peer X drifted: peer_dx={} origin_shift_x={}",
          moved_peer.x - base_peer.x,
          moved.scene.origin_shift_x
        );
        assert!(
          ((moved_peer.y - base_peer.y) - moved.scene.origin_shift_y).abs() < 0.05,
          "{name} ({dx},{eff_dy}): peer Y drifted: peer_dy={} origin_shift_y={}",
          moved_peer.y - base_peer.y,
          moved.scene.origin_shift_y
        );

        // 2. Relative displacement of dragged node vs untouched peer must match exact (dx, eff_dy)!
        let rel_dx = (moved_target.x - moved_peer.x) - (base_target.x - base_peer.x);
        let rel_dy = (moved_target.y - moved_peer.y) - (base_target.y - base_peer.y);
        assert!(
          (rel_dx - dx).abs() < 0.05,
          "{name} ({dx},{eff_dy}): target X moved by {rel_dx}, expected {dx}"
        );
        assert!(
          (rel_dy - eff_dy).abs() < 0.05,
          "{name} ({dx},{eff_dy}): target Y moved by {rel_dy}, expected {eff_dy}"
        );

        // 3. ZERO out-of-bounds clipping: every solid node and group stays strictly inside SVG canvas!
        let cw = f64::from(moved.scene.canvas_width);
        let ch = f64::from(moved.scene.canvas_height);
        for node in &moved.scene.nodes {
          assert!(
            node.rect.x >= -0.5
              && node.rect.y >= -0.5
              && node.rect.right() <= cw + 0.5
              && node.rect.bottom() <= ch + 0.5,
            "{name} ({dx},{eff_dy}): node '{}' clipped outside {cw}x{ch}: {:?}",
            node.id,
            node.rect
          );
        }
        for group in &moved.scene.groups {
          assert!(
            group.rect.x >= -0.5
              && group.rect.y >= -0.5
              && group.rect.right() <= cw + 0.5
              && group.rect.bottom() <= ch + 0.5,
            "{name} ({dx},{eff_dy}): group '{}' clipped outside {cw}x{ch}: {:?}",
            group.id,
            group.rect
          );
        }
      }
    }
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn edge_waypoints_round_trip_expand_canvas_four_ways_and_stay_browser_clean_only() {
    use crate::ir::{EdgeOverride, Waypoint};

    let fixtures = [
      (
        "arch",
        include_str!("../../../../fixtures/arch-engine.specdraw.yaml"),
        "e1",
        "svg_gen",
      ),
      (
        "flowchart",
        include_str!("../../../../fixtures/flowchart-ecommerce.specdraw.yaml"),
        "start->auth",
        "risk",
      ),
      (
        "class",
        include_str!("../../../../fixtures/class-order-domain.specdraw.yaml"),
        "stripe_adapter->payment_gateway",
        "order",
      ),
      (
        "er",
        include_str!("../../../../fixtures/er-saas-billing.specdraw.yaml"),
        "organizations->subscriptions",
        "invoices",
      ),
      (
        "state",
        include_str!("../../../../fixtures/state-order-lifecycle.specdraw.yaml"),
        "init->created",
        "authorizing",
      ),
      (
        "c4",
        include_str!("../../../../fixtures/c4-ecommerce-containers.specdraw.yaml"),
        "r_user_web",
        "order_svc",
      ),
      (
        "gantt",
        include_str!("../../../../fixtures/gantt-release-roadmap.specdraw.yaml"),
        "d_crit_beta",
        "studio_inspector",
      ),
    ];

    let mut engine = Engine::bundled();
    for (name, raw, edge_key, peer_id) in fixtures {
      let mut doc = Document::parse(raw).expect("parse fixture");
      let base = engine.render(&doc).expect("render base");
      let base_peer = base
        .scene
        .nodes
        .iter()
        .find(|n| n.id == peer_id)
        .expect("base peer")
        .rect;

      // Waypoints extending past left/top (-90, -60) AND far right/bottom (+160 beyond base).
      let wps = vec![
        Waypoint { x: -90.0, y: -60.0 },
        Waypoint {
          x: f64::from(base.width) + 160.0,
          y: f64::from(base.height) + 120.0,
        },
      ];
      doc.overrides.edges.insert(
        edge_key.to_owned(),
        EdgeOverride {
          waypoints: wps.clone(),
          ..EdgeOverride::default()
        },
      );

      // YAML + JSON lossless round-trip & validation pass.
      let yaml = doc.to_yaml().expect("to_yaml");
      assert_eq!(Document::from_yaml(&yaml).expect("from_yaml"), doc);
      let json = doc.to_json_pretty().expect("to_json");
      assert_eq!(Document::from_json(&json).expect("from_json"), doc);
      assert!(doc.validate().ok, "{name}: waypoint doc failed validation");

      let moved = engine.render(&doc).expect("render waypoints");
      assert!(
        moved.scene.origin_shift_x > 0.0 && moved.scene.origin_shift_y > 0.0,
        "{name}: negative waypoint must expand canvas left & top"
      );
      assert!(
        moved.width > base.width && moved.height > base.height,
        "{name}: far waypoint must expand canvas right & bottom"
      );
      let moved_peer = moved
        .scene
        .nodes
        .iter()
        .find(|n| n.id == peer_id)
        .expect("moved peer")
        .rect;
      assert!(
        ((moved_peer.x - base_peer.x) - moved.scene.origin_shift_x).abs() < 0.05
          && ((moved_peer.y - base_peer.y) - moved.scene.origin_shift_y).abs() < 0.05,
        "{name}: untouched peer drifted beyond origin_shift"
      );

      // BrowserClean emits interactive point metadata; UsvgExact keeps static export clean.
      assert!(moved.svg.contains("data-edge-points="));
      assert!(moved.svg.contains("data-edge-waypoints="));
      assert!(!moved.svg_usvg.contains("data-edge-points="));
      assert!(!moved.svg_usvg.contains("data-edge-waypoints="));
    }

    // Reverse validation: non-finite waypoint coordinates must fail IR validation.
    let mut bad_doc = Document::parse(include_str!(
      "../../../../fixtures/arch-engine.specdraw.yaml"
    ))
    .expect("arch");
    bad_doc.overrides.edges.insert(
      "e1".to_owned(),
      EdgeOverride {
        waypoints: vec![Waypoint {
          x: f64::NAN,
          y: 120.0,
        }],
        ..EdgeOverride::default()
      },
    );
    assert!(!bad_doc.validate().ok);
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn absolute_node_position_pinning_eliminates_layout_jump_across_all_seven_kinds() {
    use crate::ir::{Diagram, NodeOverride, Overrides};

    let mut engine = Engine::bundled();

    // 1. Reverse verification: WITHOUT pinning, deleting edges in Dagre-backed kinds
    //    scrambles node coordinates.
    let unpinned_flow_base = Document::from_yaml(include_str!(
      "../../../../fixtures/flowchart-ecommerce.specdraw.yaml"
    ))
    .expect("parse flowchart");
    let unpinned_base_res = engine.render(&unpinned_flow_base).expect("render base");
    let mut unpinned_flow_deleted = unpinned_flow_base.clone();
    if let Diagram::Flowchart(ref mut flow) = unpinned_flow_deleted.diagram {
      flow.edges.truncate(flow.edges.len().saturating_sub(4));
    }
    let unpinned_after_res = engine
      .render(&unpinned_flow_deleted)
      .expect("render unpinned deleted");
    let unpinned_max_delta = unpinned_base_res
      .scene
      .nodes
      .iter()
      .filter_map(|bn| {
        unpinned_after_res
          .scene
          .nodes
          .iter()
          .find(|an| an.id == bn.id)
          .map(|an| {
            (an.rect.x - bn.rect.x)
              .abs()
              .max((an.rect.y - bn.rect.y).abs())
          })
      })
      .fold(0.0_f64, f64::max);
    assert!(
      unpinned_max_delta > 16.0,
      "reverse check: deleting edges without pinning should shift Dagre nodes, got {unpinned_max_delta}"
    );

    // 2. WITH pinning, deleting edges keeps every remaining node at exact 0.0px delta
    //    across all 7 diagram kinds and prevents discarded Dagre bounds from bloating canvas.
    let fixtures: [(&str, &str); 9] = [
      (
        "arch",
        include_str!("../../../../fixtures/arch-engine.specdraw.yaml"),
      ),
      (
        "mindmap",
        include_str!("../../../../fixtures/mindmap-roadmap.specdraw.yaml"),
      ),
      (
        "sequence",
        include_str!("../../../../fixtures/sequence-self-heal.specdraw.yaml"),
      ),
      (
        "flowchart",
        include_str!("../../../../fixtures/flowchart-ecommerce.specdraw.yaml"),
      ),
      (
        "class",
        include_str!("../../../../fixtures/class-order-domain.specdraw.yaml"),
      ),
      (
        "er",
        include_str!("../../../../fixtures/er-saas-billing.specdraw.yaml"),
      ),
      (
        "state",
        include_str!("../../../../fixtures/state-order-lifecycle.specdraw.yaml"),
      ),
      (
        "c4",
        include_str!("../../../../fixtures/c4-ecommerce-containers.specdraw.yaml"),
      ),
      (
        "gantt",
        include_str!("../../../../fixtures/gantt-release-roadmap.specdraw.yaml"),
      ),
    ];

    for (name, yaml) in fixtures {
      let mut doc = Document::from_yaml(yaml).expect("parse fixture");
      let base = engine.render(&doc).expect("render base");
      let is_seq = matches!(doc.diagram, Diagram::Sequence(_));

      // Pin every real semantic node to its pre-expansion top-left canvas coordinate
      // (sequence scenes also emit synthetic `*_footer` and `note_*` boxes in LintScene).
      let valid_seq_ids: std::collections::HashSet<String> = match &doc.diagram {
        Diagram::Sequence(seq) => seq.participants.iter().map(|p| p.id.clone()).collect(),
        _ => std::collections::HashSet::new(),
      };
      for node in &base.scene.nodes {
        if is_seq && !valid_seq_ids.contains(&node.id) {
          continue;
        }
        let entry = doc.overrides.nodes.entry(node.id.clone()).or_default();
        entry.x = Some(node.rect.x - base.scene.origin_shift_x);
        if !is_seq {
          entry.y = Some(node.rect.y - base.scene.origin_shift_y);
        }
        entry.dx = 0.0;
        entry.dy = 0.0;
      }

      // Delete edges / relations / transitions (leaving valid diagram structure).
      match &mut doc.diagram {
        Diagram::Arch(arch) => arch.edges.truncate(arch.edges.len().saturating_sub(3)),
        Diagram::Mindmap(mm) => mm.relations.clear(),
        Diagram::Sequence(seq) => seq.events.truncate(1),
        Diagram::Flowchart(flow) => flow.edges.clear(),
        Diagram::Class(class) => class.relations.clear(),
        Diagram::Er(er) => er.relations.clear(),
        Diagram::State(state) => state.transitions.clear(),
        Diagram::C4(c4) => c4.relations.clear(),
        Diagram::Gantt(gantt) => {
          gantt.dependencies.clear();
          for task in &mut gantt.tasks {
            task.after.clear();
          }
        }
      }
      doc.prune_orphan_overrides();
      assert!(
        doc.validate().ok,
        "{name}: pinned doc must validate cleanly"
      );

      // YAML + JSON lossless round-trip with x/y pins.
      let serialized_yaml = doc.to_yaml().expect("to_yaml");
      assert_eq!(
        Document::from_yaml(&serialized_yaml).expect("from_yaml"),
        doc,
        "{name}: YAML round-trip mismatch"
      );
      let serialized_json = doc.to_json_pretty().expect("to_json");
      assert_eq!(
        Document::from_json(&serialized_json).expect("from_json"),
        doc,
        "{name}: JSON round-trip mismatch"
      );

      let after = engine
        .render(&doc)
        .expect("render pinned after edge delete");
      for base_node in &base.scene.nodes {
        if is_seq && !valid_seq_ids.contains(&base_node.id) && !base_node.id.ends_with("_footer") {
          continue;
        }
        let after_node = after
          .scene
          .nodes
          .iter()
          .find(|n| n.id == base_node.id)
          .unwrap_or_else(|| panic!("{name}: missing node {}", base_node.id));
        let dx = (after_node.rect.x - base_node.rect.x).abs();
        let dy = (after_node.rect.y - base_node.rect.y).abs();
        if is_seq && base_node.id.ends_with("_footer") {
          assert!(
            dx < 0.05,
            "{name}: pinned sequence footer '{}' drifted in X by {dx:.2}",
            base_node.id
          );
        } else {
          assert!(
            dx < 0.05 && dy < 0.05,
            "{name}: pinned node '{}' drifted by ({dx:.2}, {dy:.2}) after deleting edges",
            base_node.id
          );
        }
      }

      // Discarded unpinned layout must not bloat canvas width beyond original base width.
      assert!(
        after.width <= base.width + 8,
        "{name}: pinned canvas width bloated from {} to {}",
        base.width,
        after.width
      );
    }

    // 3. Pin + dx/dy composition & merge_overrides + YAML skip_serializing_if backward compat.
    let mut flow_doc = unpinned_flow_base;
    let base_flow = engine.render(&flow_doc).expect("render base flow");
    let start_rect = base_flow
      .scene
      .nodes
      .iter()
      .find(|n| n.id == "start")
      .expect("start node")
      .rect;
    let mut incoming = Overrides::default();
    incoming.nodes.insert(
      "start".to_owned(),
      NodeOverride {
        x: Some(start_rect.x - base_flow.scene.origin_shift_x),
        y: Some(start_rect.y - base_flow.scene.origin_shift_y),
        dx: 24.0,
        dy: -16.0,
        ..NodeOverride::default()
      },
    );
    let warnings = flow_doc.merge_overrides(incoming);
    assert!(warnings.is_empty());
    let composed = engine.render(&flow_doc).expect("render composed pin+delta");
    let composed_start = composed
      .scene
      .nodes
      .iter()
      .find(|n| n.id == "start")
      .expect("composed start")
      .rect;
    assert!(
      ((composed_start.x - composed.scene.origin_shift_x)
        - (start_rect.x - base_flow.scene.origin_shift_x + 24.0))
        .abs()
        < 0.05
    );
    assert!(
      ((composed_start.y - composed.scene.origin_shift_y)
        - (start_rect.y - base_flow.scene.origin_shift_y - 16.0))
        .abs()
        < 0.05
    );

    // Backward compatibility: omitting x/y must not emit x/y fields in YAML.
    flow_doc.overrides.nodes.clear();
    flow_doc.overrides.nodes.insert(
      "start".to_owned(),
      NodeOverride {
        dx: 8.0,
        ..NodeOverride::default()
      },
    );
    let compat_yaml = flow_doc.to_yaml().expect("compat yaml");
    let ov_section = compat_yaml
      .split("overrides:")
      .nth(1)
      .expect("overrides block");
    assert!(
      !ov_section
        .lines()
        .any(|line| line.trim_start().starts_with("x:") || line.trim_start().starts_with("y:"))
    );

    // 4. Reverse validation: non-finite x/y must fail validation cleanly.
    flow_doc.overrides.nodes.insert(
      "start".to_owned(),
      NodeOverride {
        x: Some(f64::NAN),
        y: Some(f64::INFINITY),
        ..NodeOverride::default()
      },
    );
    let bad = flow_doc.validate();
    assert!(!bad.ok);
    assert!(
      bad
        .diagnostics
        .iter()
        .any(|d| d.message.contains("non-finite x/y position"))
    );
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn stage9_edge_semantics_link_bidirectional_mindmap_kind_and_mermaid_parity() {
    use crate::import::{MermaidImportOptions, import_mermaid};
    use crate::ir::{
      ArchShape, Cardinality, ClassRelationKind, ClassStereotype, Diagram, Document, EdgeKind,
      ErKeyKind, FlowDirection, FlowShape, MessageKind, MindmapLayout, ParticipantKind, StateKind,
      Visibility,
    };

    // 1. Verify single-source-of-truth enum metadata round-trips.
    for v in EdgeKind::ALL {
      assert_eq!(EdgeKind::parse(v.as_str()), Some(v));
      assert!(!v.label().is_empty() && !v.symbol().is_empty());
    }
    for v in ClassRelationKind::ALL {
      assert_eq!(ClassRelationKind::parse(v.as_str()), Some(v));
      assert!(!v.label().is_empty() && !v.symbol().is_empty());
    }
    for v in Cardinality::ALL {
      assert_eq!(Cardinality::parse(v.as_str()), Some(v));
      assert!(!v.crow_symbol().is_empty());
    }
    for v in MessageKind::ALL {
      assert_eq!(MessageKind::parse(v.as_str()), Some(v));
    }
    for v in FlowDirection::ALL {
      assert_eq!(FlowDirection::parse(v.as_str()), Some(v));
    }
    for v in MindmapLayout::ALL {
      assert_eq!(MindmapLayout::parse(v.as_str()), Some(v));
    }
    for v in ArchShape::ALL {
      assert_eq!(ArchShape::parse(v.as_str()), Some(v));
    }
    for v in FlowShape::ALL {
      assert_eq!(FlowShape::parse(v.as_str()), Some(v));
    }
    for v in ClassStereotype::ALL {
      assert_eq!(ClassStereotype::parse(v.as_str()), Some(v));
    }
    for v in Visibility::ALL {
      assert_eq!(Visibility::parse(v.as_str()), Some(v));
    }
    for v in ErKeyKind::ALL {
      assert_eq!(ErKeyKind::parse(v.as_str()), Some(v));
    }
    for v in ParticipantKind::ALL {
      assert_eq!(ParticipantKind::parse(v.as_str()), Some(v));
    }
    for v in StateKind::ALL {
      assert_eq!(StateKind::parse(v.as_str()), Some(v));
    }

    let mut engine = Engine::bundled();

    // 2. UML Class `link` renders solid undirected edge (no markers, not dashed) and round-trips YAML.
    let mut class_doc = Document::from_yaml(include_str!(
      "../../../../fixtures/class-order-domain.specdraw.yaml"
    ))
    .expect("parse class fixture");
    if let Diagram::Class(ref mut cd) = class_doc.diagram {
      cd.relations[0].kind = ClassRelationKind::Link;
    }
    let class_yaml = class_doc.to_yaml().expect("class to yaml");
    assert!(class_yaml.contains("kind: link"));
    assert_eq!(
      Document::from_yaml(&class_yaml).expect("class reparse"),
      class_doc
    );
    let class_rendered = engine.render(&class_doc).expect("render class with link");
    assert!(class_rendered.report.ok);
    let first_edge_line = class_rendered
      .svg
      .lines()
      .find(|line| line.contains(r#"class="specdraw-edge""#))
      .expect("class edge path");
    assert!(first_edge_line.contains(r#"data-dashed="false""#));
    assert!(!first_edge_line.contains("marker-start="));
    assert!(!first_edge_line.contains("marker-end="));

    // 3. Flowchart `bidirectional: true` renders start & end markers; `false` omits field in YAML.
    let mut flow_doc = Document::from_yaml(include_str!(
      "../../../../fixtures/flowchart-ecommerce.specdraw.yaml"
    ))
    .expect("parse flow fixture");
    let default_flow_yaml = flow_doc.to_yaml().expect("default flow yaml");
    assert!(!default_flow_yaml.contains("bidirectional:"));
    if let Diagram::Flowchart(ref mut flow) = flow_doc.diagram {
      flow.edges[0].bidirectional = true;
    }
    let bidir_yaml = flow_doc.to_yaml().expect("bidir flow yaml");
    assert!(bidir_yaml.contains("bidirectional: true"));
    let flow_rendered = engine.render(&flow_doc).expect("render bidir flow");
    assert!(flow_rendered.report.ok);
    assert!(
      flow_rendered
        .svg
        .lines()
        .any(|line| line.contains(r#"class="specdraw-edge""#)
          && line.contains("marker-start=")
          && line.contains("marker-end="))
    );

    // 4. MindmapRelation `kind` defaults to `dashed` (omitted in YAML) and supports `main` / `normal` / `error`.
    let mut mm_doc = Document::from_yaml(include_str!(
      "../../../../fixtures/mindmap-roadmap.specdraw.yaml"
    ))
    .expect("parse mindmap fixture");
    let default_mm_yaml = mm_doc.to_yaml().expect("default mm yaml");
    assert!(!default_mm_yaml.contains("kind: dashed"));
    if let Diagram::Mindmap(ref mut mm) = mm_doc.diagram {
      assert!(!mm.relations.is_empty());
      assert_eq!(mm.relations[0].kind, EdgeKind::Dashed);
      mm.relations[0].kind = EdgeKind::Main;
    }
    let main_mm_yaml = mm_doc.to_yaml().expect("main mm yaml");
    assert!(main_mm_yaml.contains("kind: main"));
    let mm_rendered = engine.render(&mm_doc).expect("render main mm relation");
    assert!(mm_rendered.report.ok);
    assert!(mm_rendered.svg.contains("url(#arrow-main)"));

    // 5. Mermaid parity: flowchart `<-->` sets `bidirectional: true` without warning; class `--` sets `Link`.
    let mmd_flow = import_mermaid(
      "flowchart LR\n  A[Client] <--> B[Server]",
      &MermaidImportOptions::default(),
    )
    .expect("import bidir mermaid flow");
    assert!(
      !mmd_flow
        .warnings
        .iter()
        .any(|w| w.code == "BIDIRECTIONAL_FLOW_EDGE")
    );
    match &mmd_flow.document.diagram {
      Diagram::Flowchart(flow) => assert!(flow.edges[0].bidirectional),
      other => panic!("expected flowchart, got {other:?}"),
    }

    let mmd_class = import_mermaid(
      "classDiagram\n  User -- Profile : owns",
      &MermaidImportOptions::default(),
    )
    .expect("import solid link mermaid class");
    match &mmd_class.document.diagram {
      Diagram::Class(cd) => assert_eq!(cd.relations[0].kind, ClassRelationKind::Link),
      other => panic!("expected class diagram, got {other:?}"),
    }
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn stage9_6_unified_edge_line_style_and_symmetric_markers_across_all_seven_kinds() {
    use crate::ir::{
      Cardinality, EdgeLineStyle, EdgeMarker, EdgeOverride, MessageKind, Overrides, SeqEvent,
    };

    // 1. Metadata round-trips for EdgeLineStyle & EdgeMarker.
    for ls in EdgeLineStyle::ALL {
      assert_eq!(EdgeLineStyle::parse(ls.as_str()), Some(ls));
      assert!(!ls.label().is_empty());
    }
    for mk in EdgeMarker::ALL {
      assert_eq!(EdgeMarker::parse(mk.as_str()), Some(mk));
      assert!(!mk.label().is_empty());
      assert!(!mk.short_label().is_empty());
    }
    for card in Cardinality::ALL {
      let mk = EdgeMarker::from_cardinality(card);
      assert_eq!(mk.to_cardinality(), Some(card));
    }

    let mut engine = Engine::bundled();

    // 2. UML Class: symmetric reversed hollow triangle on start, filled diamond on end, dotted stroke.
    let mut class_doc = Document::from_yaml(include_str!(
      "../../../../fixtures/class-order-domain.specdraw.yaml"
    ))
    .expect("parse class fixture");
    let first_class_key = {
      let base = engine.render(&class_doc).expect("render base class");
      assert!(base.svg.contains(r#"id="uml-filled-diamond""#));
      assert!(
        base
          .svg
          .contains(r#"id="uml-filled-diamond" viewBox="0 0 14 10" refX="13" refY="5" markerWidth="12" markerHeight="9" orient="auto-start-reverse""#),
        "filled diamond must use symmetric auto-start-reverse"
      );
      assert!(
        base
          .svg
          .contains(r#"id="uml-hollow-diamond" viewBox="0 0 14 10" refX="13" refY="5" markerWidth="12" markerHeight="9" orient="auto-start-reverse""#),
        "hollow diamond must use symmetric auto-start-reverse"
      );
      base.scene.edges[0].key.clone()
    };
    let mut incoming = Overrides::default();
    incoming.edges.insert(
      first_class_key.clone(),
      EdgeOverride {
        line_style: Some(EdgeLineStyle::Dotted),
        start_marker: Some(EdgeMarker::HollowTriangle),
        end_marker: Some(EdgeMarker::FilledDiamond),
        ..EdgeOverride::default()
      },
    );
    assert!(class_doc.merge_overrides(incoming).is_empty());
    let yaml_round = class_doc.to_yaml().expect("class override yaml");
    assert!(yaml_round.contains("line_style: dotted"));
    assert!(yaml_round.contains("start_marker: hollow_triangle"));
    assert!(yaml_round.contains("end_marker: filled_diamond"));
    assert_eq!(
      Document::from_yaml(&yaml_round).expect("class override reparse"),
      class_doc
    );
    let class_rendered = engine.render(&class_doc).expect("render class override");
    let first_class_key_esc = crate::text::xml_escape(&first_class_key);
    let class_line = class_rendered
      .svg
      .lines()
      .find(|l| {
        l.contains(&format!(r#"data-edge="{first_class_key_esc}""#)) && l.contains("specdraw-edge")
      })
      .expect("overridden class edge");
    assert!(class_line.contains(r#"stroke-dasharray="2 4""#));
    assert!(class_line.contains("marker-start=\"url(#uml-hollow-triangle"));
    assert!(class_line.contains("marker-end=\"url(#uml-filled-diamond"));

    // 3. Sequence diagram: uses unified SVG markers, Error defaults to Cross, and custom start/end markers work.
    let mut seq_doc = Document::from_yaml(include_str!(
      "../../../../fixtures/sequence-self-heal.specdraw.yaml"
    ))
    .expect("parse seq fixture");
    if let Diagram::Sequence(ref mut seq) = seq_doc.diagram
      && let Some(SeqEvent::Message(first_msg)) = seq.events.first_mut()
    {
      first_msg.kind = MessageKind::Error;
    }
    let seq_err_rendered = engine.render(&seq_doc).expect("render seq error");
    assert!(
      seq_err_rendered.svg.contains("marker-cross"),
      "sequence MessageKind::Error should render a cross marker"
    );
    let first_seq_key = match &seq_doc.diagram {
      Diagram::Sequence(seq) => match seq.events.first() {
        Some(SeqEvent::Message(m)) => m
          .id
          .clone()
          .unwrap_or_else(|| format!("{}->{}", m.from, m.to)),
        _ => panic!("expected message"),
      },
      _ => unreachable!(),
    };
    seq_doc.overrides.edges.insert(
      first_seq_key.clone(),
      EdgeOverride {
        line_style: Some(EdgeLineStyle::Thick),
        start_marker: Some(EdgeMarker::Dot),
        end_marker: Some(EdgeMarker::HollowTriangle),
        ..EdgeOverride::default()
      },
    );
    let seq_custom = engine.render(&seq_doc).expect("render seq custom");
    let first_seq_key_esc = crate::text::xml_escape(&first_seq_key);
    let seq_line = seq_custom
      .svg
      .lines()
      .find(|l| {
        l.contains(&format!(r#"data-edge="{first_seq_key_esc}""#)) && l.contains("specdraw-edge")
      })
      .expect("overridden seq msg");
    assert!(seq_line.contains(r#"stroke-width="2.8""#));
    assert!(seq_line.contains("marker-start=\"url(#marker-dot"));
    assert!(seq_line.contains("marker-end=\"url(#uml-hollow-triangle"));
    // Verify resvg rasterizes unified markers cleanly to PNG.
    let png = engine
      .export_png(&seq_custom, 1.0)
      .expect("rasterize sequence with custom markers to PNG");
    assert!(!png.is_empty());

    // 4. ER, Flowchart, Arch, State, Mindmap, C4, and Gantt all honor line_style / start_marker / end_marker overrides.
    let others: [(&str, &str); 7] = [
      (
        "er",
        include_str!("../../../../fixtures/er-saas-billing.specdraw.yaml"),
      ),
      (
        "flowchart",
        include_str!("../../../../fixtures/flowchart-ecommerce.specdraw.yaml"),
      ),
      (
        "arch",
        include_str!("../../../../fixtures/arch-engine.specdraw.yaml"),
      ),
      (
        "state",
        include_str!("../../../../fixtures/state-order-lifecycle.specdraw.yaml"),
      ),
      (
        "mindmap",
        include_str!("../../../../fixtures/mindmap-roadmap.specdraw.yaml"),
      ),
      (
        "c4",
        include_str!("../../../../fixtures/c4-ecommerce-containers.specdraw.yaml"),
      ),
      (
        "gantt",
        include_str!("../../../../fixtures/gantt-release-roadmap.specdraw.yaml"),
      ),
    ];
    for (name, yaml) in others {
      let mut doc = Document::from_yaml(yaml).expect("parse fixture");
      let key = {
        let base = engine.render(&doc).expect("render base");
        base
          .scene
          .edges
          .iter()
          .find(|e| {
            let esc = crate::text::xml_escape(&e.key);
            base.svg.contains(&format!(r#"data-edge="{esc}""#))
          })
          .unwrap_or_else(|| panic!("{name}: expected routed edge"))
          .key
          .clone()
      };
      doc.overrides.edges.insert(
        key.clone(),
        EdgeOverride {
          line_style: Some(EdgeLineStyle::Dotted),
          start_marker: Some(EdgeMarker::Dot),
          end_marker: Some(EdgeMarker::Cross),
          ..EdgeOverride::default()
        },
      );
      let rendered = engine.render(&doc).expect("render with custom markers");
      let key_esc = crate::text::xml_escape(&key);
      let edge_line = rendered
        .svg
        .lines()
        .find(|l| l.contains(&format!(r#"data-edge="{key_esc}""#)) && l.contains("specdraw-edge"))
        .unwrap_or_else(|| panic!("{name}: missing edge path for {key}"));
      assert!(
        edge_line.contains(r#"stroke-dasharray="2 4""#),
        "{name}: expected dotted dasharray"
      );
      assert!(
        edge_line.contains("marker-start=\"url(#marker-dot"),
        "{name}: expected dot start marker"
      );
      assert!(
        edge_line.contains("marker-end=\"url(#marker-cross"),
        "{name}: expected cross end marker"
      );
    }
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn inline_edge_visual_fields_roundtrip_and_respect_override_precedence_across_all_7_kinds() {
    use crate::ir::{EdgeLineStyle, EdgeMarker, EdgeOverride, SeqEvent};

    let mut engine = Engine::bundled();
    let fixtures: [(&str, &str); 9] = [
      (
        "arch",
        include_str!("../../../../fixtures/arch-engine.specdraw.yaml"),
      ),
      (
        "flowchart",
        include_str!("../../../../fixtures/flowchart-ecommerce.specdraw.yaml"),
      ),
      (
        "class",
        include_str!("../../../../fixtures/class-order-domain.specdraw.yaml"),
      ),
      (
        "er",
        include_str!("../../../../fixtures/er-saas-billing.specdraw.yaml"),
      ),
      (
        "state",
        include_str!("../../../../fixtures/state-order-lifecycle.specdraw.yaml"),
      ),
      (
        "mindmap",
        include_str!("../../../../fixtures/mindmap-roadmap.specdraw.yaml"),
      ),
      (
        "sequence",
        include_str!("../../../../fixtures/sequence-self-heal.specdraw.yaml"),
      ),
      (
        "c4",
        include_str!("../../../../fixtures/c4-ecommerce-containers.specdraw.yaml"),
      ),
      (
        "gantt",
        include_str!("../../../../fixtures/gantt-release-roadmap.specdraw.yaml"),
      ),
    ];

    for (name, yaml) in fixtures {
      let mut doc = Document::from_yaml(yaml).expect("parse fixture");
      // Default serialization omits all three optional inline fields.
      let base_yaml = doc.to_yaml().expect("serialize base");
      assert!(
        !base_yaml.contains("line_style:")
          && !base_yaml.contains("start_marker:")
          && !base_yaml.contains("end_marker:"),
        "{name}: default YAML should omit None inline visual fields"
      );

      // Apply inline style to the first edge in each diagram kind and record its exact key.
      let key = match &mut doc.diagram {
        Diagram::Arch(a) => {
          a.edges[0].line_style = Some(EdgeLineStyle::Dotted);
          a.edges[0].start_marker = Some(EdgeMarker::Dot);
          a.edges[0].end_marker = Some(EdgeMarker::Cross);
          crate::ir::deterministic_edge_key(
            a.edges[0].id.as_deref(),
            &a.edges[0].from,
            &a.edges[0].to,
            0,
          )
        }
        Diagram::Flowchart(f) => {
          f.edges[0].line_style = Some(EdgeLineStyle::Dotted);
          f.edges[0].start_marker = Some(EdgeMarker::Dot);
          f.edges[0].end_marker = Some(EdgeMarker::Cross);
          crate::ir::deterministic_edge_key(
            f.edges[0].id.as_deref(),
            &f.edges[0].from,
            &f.edges[0].to,
            0,
          )
        }
        Diagram::Class(c) => {
          c.relations[0].line_style = Some(EdgeLineStyle::Dotted);
          c.relations[0].start_marker = Some(EdgeMarker::Dot);
          c.relations[0].end_marker = Some(EdgeMarker::Cross);
          crate::ir::deterministic_edge_key(
            c.relations[0].id.as_deref(),
            &c.relations[0].from,
            &c.relations[0].to,
            0,
          )
        }
        Diagram::Er(e) => {
          e.relations[0].line_style = Some(EdgeLineStyle::Dotted);
          e.relations[0].start_marker = Some(EdgeMarker::Dot);
          e.relations[0].end_marker = Some(EdgeMarker::Cross);
          crate::ir::deterministic_edge_key(
            e.relations[0].id.as_deref(),
            &e.relations[0].from,
            &e.relations[0].to,
            0,
          )
        }
        Diagram::State(s) => {
          s.transitions[0].line_style = Some(EdgeLineStyle::Dotted);
          s.transitions[0].start_marker = Some(EdgeMarker::Dot);
          s.transitions[0].end_marker = Some(EdgeMarker::Cross);
          crate::ir::deterministic_edge_key(
            s.transitions[0].id.as_deref(),
            &s.transitions[0].from,
            &s.transitions[0].to,
            0,
          )
        }
        Diagram::C4(c4) => {
          c4.relations[0].line_style = Some(EdgeLineStyle::Dotted);
          c4.relations[0].start_marker = Some(EdgeMarker::Dot);
          c4.relations[0].end_marker = Some(EdgeMarker::Cross);
          crate::ir::deterministic_edge_key(
            c4.relations[0].id.as_deref(),
            &c4.relations[0].from,
            &c4.relations[0].to,
            0,
          )
        }
        Diagram::Gantt(gantt) => {
          gantt.dependencies[0].line_style = Some(EdgeLineStyle::Dotted);
          gantt.dependencies[0].start_marker = Some(EdgeMarker::Dot);
          gantt.dependencies[0].end_marker = Some(EdgeMarker::Cross);
          crate::ir::deterministic_edge_key(
            gantt.dependencies[0].id.as_deref(),
            &gantt.dependencies[0].from,
            &gantt.dependencies[0].to,
            0,
          )
        }
        Diagram::Mindmap(m) => {
          m.relations[0].line_style = Some(EdgeLineStyle::Dotted);
          m.relations[0].start_marker = Some(EdgeMarker::Dot);
          m.relations[0].end_marker = Some(EdgeMarker::Cross);
          crate::ir::deterministic_edge_key(
            m.relations[0].id.as_deref(),
            &m.relations[0].from,
            &m.relations[0].to,
            0,
          )
        }
        Diagram::Sequence(seq) => {
          let mut found = None;
          for ev in &mut seq.events {
            if let SeqEvent::Message(msg) = ev {
              msg.line_style = Some(EdgeLineStyle::Dotted);
              msg.start_marker = Some(EdgeMarker::Dot);
              msg.end_marker = Some(EdgeMarker::Cross);
              found = Some(crate::ir::deterministic_edge_key(
                msg.id.as_deref(),
                &msg.from,
                &msg.to,
                0,
              ));
              break;
            }
          }
          found.expect("sequence fixture should have at least one message")
        }
      };

      // YAML + JSON lossless roundtrip preserves all three inline fields.
      let rt_yaml = doc.to_yaml().expect("serialize inline yaml");
      assert!(
        rt_yaml.contains("line_style: dotted"),
        "{name}: yaml line_style"
      );
      assert!(
        rt_yaml.contains("start_marker: dot"),
        "{name}: yaml start_marker"
      );
      assert!(
        rt_yaml.contains("end_marker: cross"),
        "{name}: yaml end_marker"
      );
      let from_yaml = Document::from_yaml(&rt_yaml).expect("parse roundtrip yaml");
      let rt_json = from_yaml.to_json_pretty().expect("serialize inline json");
      let from_json = Document::from_json(&rt_json).expect("parse roundtrip json");
      assert_eq!(doc, from_json, "{name}: YAML/JSON roundtrip mismatch");

      // Rendering inline fields produces dotted + dot + cross with zero overrides.
      assert!(from_json.overrides.edges.is_empty());
      let rendered_inline = engine.render(&from_json).expect("render inline");
      let key_esc = crate::text::xml_escape(&key);
      let line_inline = rendered_inline
        .svg
        .lines()
        .find(|l| l.contains(&format!(r#"data-edge="{key_esc}""#)) && l.contains("specdraw-edge"))
        .unwrap_or_else(|| panic!("{name}: missing inline edge path for {key}"));
      assert!(
        line_inline.contains(r#"stroke-dasharray="2 4""#),
        "{name}: inline dotted dasharray missing in {line_inline}"
      );
      assert!(
        line_inline.contains("marker-start=\"url(#marker-dot"),
        "{name}: inline start dot missing in {line_inline}"
      );
      assert!(
        line_inline.contains("marker-end=\"url(#marker-cross"),
        "{name}: inline end cross missing in {line_inline}"
      );

      // Precedence check: overrides.edges.<key> overrides inline edge fields.
      let mut doc_ov = from_json;
      doc_ov.overrides.edges.insert(
        key.clone(),
        EdgeOverride {
          line_style: Some(EdgeLineStyle::Thick),
          start_marker: Some(EdgeMarker::HollowDiamond),
          end_marker: Some(EdgeMarker::HollowTriangle),
          ..EdgeOverride::default()
        },
      );
      let rendered_ov = engine.render(&doc_ov).expect("render override precedence");
      let line_ov = rendered_ov
        .svg
        .lines()
        .find(|l| l.contains(&format!(r#"data-edge="{key_esc}""#)) && l.contains("specdraw-edge"))
        .unwrap_or_else(|| panic!("{name}: missing overridden edge path for {key}"));
      assert!(
        !line_ov.contains("stroke-dasharray="),
        "{name}: thick override should clear inline dotted dasharray"
      );
      assert!(
        line_ov.contains("marker-start=\"url(#uml-hollow-diamond"),
        "{name}: override start marker should win over inline dot"
      );
      assert!(
        line_ov.contains("marker-end=\"url(#uml-hollow-triangle"),
        "{name}: override end marker should win over inline cross"
      );
    }

    // `#[serde(deny_unknown_fields)]` still rejects unknown edge visual keys.
    let bad_yaml = r#"version: "0.1"
meta:
  slug: bad-edge
  title: Bad Edge
diagram:
  kind: flowchart
  nodes:
    - id: a
      label: A
    - id: b
      label: B
  edges:
    - from: a
      to: b
      end_arrow: dot
"#;
    assert!(
      Document::from_yaml(bad_yaml).is_err(),
      "deny_unknown_fields must reject unknown inline edge key"
    );
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn render_target_modes_preserve_exact_lint_and_export_parity_and_academic_omits_noop_filter() {
    use crate::ir::ThemePreset;

    let fixtures = [
      include_str!("../../../../fixtures/arch-engine.specdraw.yaml"),
      include_str!("../../../../fixtures/mindmap-roadmap.specdraw.yaml"),
      include_str!("../../../../fixtures/sequence-self-heal.specdraw.yaml"),
      include_str!("../../../../fixtures/flowchart-ecommerce.specdraw.yaml"),
      include_str!("../../../../fixtures/class-order-domain.specdraw.yaml"),
      include_str!("../../../../fixtures/er-saas-billing.specdraw.yaml"),
      include_str!("../../../../fixtures/state-order-lifecycle.specdraw.yaml"),
      include_str!("../../../../fixtures/c4-ecommerce-containers.specdraw.yaml"),
      include_str!("../../../../fixtures/gantt-release-roadmap.specdraw.yaml"),
    ];
    let mut engine = Engine::bundled();

    for raw in fixtures {
      let doc = Document::parse(raw).expect("parse fixture");
      let dual = engine
        .render_with_target(&doc, RenderTarget::Dual)
        .expect("render dual");
      let lint_only = engine
        .render_with_target(&doc, RenderTarget::LintOnly)
        .expect("render lint only");
      let browser_only = engine
        .render_with_target(&doc, RenderTarget::BrowserOnly)
        .expect("render browser only");
      let usvg_only = engine
        .render_with_target(&doc, RenderTarget::UsvgOnly)
        .expect("render usvg only");
      let validated = engine.validate(&doc);

      assert!(lint_only.svg.is_empty() && lint_only.svg_usvg.is_empty());
      assert_eq!(browser_only.svg, dual.svg);
      assert!(browser_only.svg_usvg.is_empty());
      assert!(usvg_only.svg.is_empty());
      assert_eq!(usvg_only.svg_usvg, dual.svg_usvg);
      assert_eq!(lint_only.report, dual.report);
      assert_eq!(browser_only.report, dual.report);
      assert_eq!(usvg_only.report, dual.report);
      assert_eq!(validated, dual.report);

      // Academic theme must never emit the no-op `card-shadow` filter or reference it.
      let mut academic = doc.clone();
      academic.theme.preset = ThemePreset::Academic;
      let acad_rendered = engine.render(&academic).expect("render academic");
      assert!(acad_rendered.report.ok);
      assert!(
        !acad_rendered.svg.contains("card-shadow"),
        "{:?} academic browser SVG must omit card-shadow filter",
        doc.kind()
      );
      assert!(
        !acad_rendered.svg_usvg.contains("card-shadow"),
        "{:?} academic usvg SVG must omit card-shadow filter",
        doc.kind()
      );
      // Non-academic editorial preset retains drop-shadow definition.
      assert!(dual.svg.contains(r#"id="card-shadow""#));
    }

    // Export parity: UsvgOnly vs Dual yield byte-identical PNG & PDF, and BrowserOnly fails fast.
    #[cfg(all(feature = "export-raster", feature = "export-pdf"))]
    {
      let mut doc = Document::parse(include_str!(
        "../../../../fixtures/arch-engine.specdraw.yaml"
      ))
      .expect("parse arch");
      let dual = engine
        .render_with_target(&doc, RenderTarget::Dual)
        .expect("dual");
      let usvg_only = engine
        .render_with_target(&doc, RenderTarget::UsvgOnly)
        .expect("usvg_only");
      let browser_only = engine
        .render_with_target(&doc, RenderTarget::BrowserOnly)
        .expect("browser_only");

      assert!(engine.export_png(&browser_only, 2.0).is_err());
      assert!(engine.export_rgba(&browser_only, 2.0).is_err());
      assert!(engine.export_pdf(&browser_only).is_err());
      assert!(engine.export_png_and_pdf(&browser_only, 2.0).is_err());

      let (png_dual, pdf_dual) = engine
        .export_png_and_pdf(&dual, 2.0)
        .expect("export dual png+pdf");
      let (png_usvg, pdf_usvg) = engine
        .export_png_and_pdf(&usvg_only, 2.0)
        .expect("export usvg_only png+pdf");
      assert_eq!(png_dual, png_usvg, "PNG bytes must be identical");
      assert!(pdf_dual.starts_with(b"%PDF-") && pdf_usvg.starts_with(b"%PDF-"));
      assert_eq!(
        pdf_dual.len(),
        pdf_usvg.len(),
        "PDF output size must match for identical UsvgExact input"
      );

      // Academic PNG + PDF export also succeeds cleanly without card-shadow filter.
      doc.theme.preset = ThemePreset::Academic;
      let acad = engine
        .render_with_target(&doc, RenderTarget::UsvgOnly)
        .expect("render academic usvg");
      let (acad_png, acad_pdf) = engine
        .export_png_and_pdf(&acad, 2.0)
        .expect("export academic png+pdf");
      assert!(acad_png.starts_with(b"\x89PNG\r\n\x1a\n"));
      assert!(acad_pdf.starts_with(b"%PDF-"));
    }
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn s18_2_stress_corpus_covers_all_9_kinds_and_passes_strict_zero_warnings() {
    use crate::ir::DiagramKind;
    use std::collections::HashMap;
    use std::path::Path;

    let stress_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/stress");
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&stress_dir)
      .expect("read fixtures/stress directory")
      .filter_map(|e| e.ok().map(|entry| entry.path()))
      .filter(|p| {
        p.file_name()
          .and_then(|s| s.to_str())
          .is_some_and(|n| n.ends_with(".specdraw.yaml") || n.ends_with(".specdraw.json"))
      })
      .collect();
    files.sort();
    assert!(
      files.len() >= 25,
      "stress corpus must contain at least 25 complex fixtures, found {}",
      files.len()
    );

    let mut engine = Engine::bundled();
    let mut per_kind: HashMap<DiagramKind, usize> = HashMap::new();

    for path in &files {
      let raw = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("read stress fixture {}: {e}", path.display()));
      let doc = Document::parse(&raw)
        .unwrap_or_else(|e| panic!("parse stress fixture {}: {e}", path.display()));
      *per_kind.entry(doc.kind()).or_insert(0) += 1;

      let rendered = engine
        .render_with_target(&doc, RenderTarget::BrowserOnly)
        .unwrap_or_else(|e| panic!("render stress fixture {}: {e}", path.display()));
      assert!(
        rendered.report.ok
          && rendered.report.error_count == 0
          && rendered.report.warning_count == 0,
        "stress fixture {} failed --strict ({}E/{}W): {:?}",
        path.display(),
        rendered.report.error_count,
        rendered.report.warning_count,
        rendered.report.diagnostics
      );
      assert!(
        !rendered.svg.contains("<foreignObject"),
        "stress fixture {} emitted forbidden <foreignObject>",
        path.display()
      );
      assert!(rendered.width > 0 && rendered.height > 0);
    }

    for kind in [
      DiagramKind::Arch,
      DiagramKind::Flowchart,
      DiagramKind::Sequence,
      DiagramKind::Mindmap,
      DiagramKind::Class,
      DiagramKind::Er,
      DiagramKind::State,
      DiagramKind::C4,
      DiagramKind::Gantt,
    ] {
      let count = per_kind.get(&kind).copied().unwrap_or(0);
      assert!(
        count >= 3,
        "stress corpus must include >= 3 fixtures for {:?}, found {}",
        kind,
        count
      );
    }
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn s22_6_stress_corpus_geometric_baseline_lock() {
    use std::collections::HashMap;
    use std::path::Path;

    // Deterministic geometric quality ceilings across all 27 stress fixtures:
    // `(filename, max_crossings, max_bends, max_edge_length_px, max_canvas_area_px2)`.
    // Any future layout/routing change that worsens crossings, bends, edge length (>2%),
    // or canvas area (>2%) fails CI immediately.
    const STRESS_BASELINES: &[(&str, usize, usize, u64, u64)] = &[
      (
        "01-arch-cjk-dense-microservices.specdraw.yaml",
        1,
        30,
        5_544,
        1_322_048,
      ),
      (
        "02-arch-multi-corridor-mesh.specdraw.yaml",
        4,
        20,
        3_232,
        734_400,
      ),
      (
        "03-arch-hybrid-cloud-ai-stack.specdraw.yaml",
        1,
        14,
        2_160,
        1_071_840,
      ),
      (
        "04-c4-nested-enterprise-banking.specdraw.yaml",
        0,
        12,
        3_558,
        2_668_500,
      ),
      (
        "05-c4-lr-platform-topology.specdraw.yaml",
        0,
        10,
        2_504,
        1_590_096,
      ),
      (
        "06-c4-component-deep-pipeline.specdraw.yaml",
        0,
        18,
        2_052,
        1_693_440,
      ),
      (
        "07-flow-nested-subgraphs-3level.specdraw.yaml",
        1,
        18,
        2_616,
        1_783_340,
      ),
      (
        "08-flow-lr-ci-cd-multi-retry.specdraw.yaml",
        3,
        40,
        6_078,
        1_940_992,
      ),
      (
        "09-flow-dense-order-saga.specdraw.yaml",
        0,
        20,
        2_582,
        1_005_280,
      ),
      (
        "10-seq-nested-fragments-oauth.specdraw.yaml",
        0,
        0,
        0,
        2_705_184,
      ),
      (
        "11-seq-long-cjk-payment-clearing.specdraw.yaml",
        0,
        0,
        0,
        2_884_752,
      ),
      (
        "12-seq-distributed-2pc-recovery.specdraw.yaml",
        0,
        0,
        0,
        1_862_208,
      ),
      (
        "13-mindmap-deep-4level-balanced.specdraw.yaml",
        3,
        13,
        4_297,
        1_147_999,
      ),
      (
        "14-mindmap-right-collapsed-rfc.specdraw.yaml",
        0,
        12,
        1_709,
        711_392,
      ),
      (
        "15-mindmap-left-knowledge-graph.specdraw.yaml",
        1,
        8,
        1_862,
        662_640,
      ),
      ("16-class-nested-ddd.specdraw.yaml", 0, 12, 2_472, 1_938_200),
      (
        "17-class-lr-plugin-architecture.specdraw.yaml",
        0,
        10,
        2_372,
        1_526_517,
      ),
      (
        "18-class-dense-inheritance-diamond.specdraw.yaml",
        3,
        16,
        2_479,
        744_192,
      ),
      (
        "19-er-multi-domain-ecommerce.specdraw.yaml",
        1,
        14,
        3_067,
        2_056_080,
      ),
      (
        "20-er-lr-analytics-star-schema.specdraw.yaml",
        0,
        10,
        1_595,
        1_066_400,
      ),
      (
        "21-er-self-ref-and-polymorphic.specdraw.yaml",
        0,
        8,
        844,
        816_352,
      ),
      (
        "22-state-nested-composite-regions.specdraw.yaml",
        0,
        20,
        2_896,
        1_541_772,
      ),
      (
        "23-state-lr-tcp-connection-fsm.specdraw.yaml",
        0,
        34,
        8_495,
        1_402_632,
      ),
      (
        "24-state-cjk-workflow-approval.specdraw.yaml",
        0,
        20,
        2_364,
        1_056_528,
      ),
      (
        "25-gantt-multi-quarter-platform.specdraw.yaml",
        4,
        61,
        3_810,
        1_516_032,
      ),
      (
        "26-gantt-weekly-sprint-critical.specdraw.yaml",
        4,
        43,
        1_392,
        920_192,
      ),
      (
        "27-gantt-daily-incident-migration.specdraw.yaml",
        1,
        33,
        1_266,
        799_680,
      ),
      (
        "28-flow-academic-multihead-skip.specdraw.yaml",
        0,
        28,
        6_395,
        935_712,
      ),
      (
        "29-arch-k8s-mesh-control-plane.specdraw.yaml",
        0,
        24,
        4_500,
        973_440,
      ),
    ];

    let check_budget = |name: &str,
                        crossings: usize,
                        bends: usize,
                        edge_len: u64,
                        area: u64,
                        (max_c, max_b, max_len, max_area): (usize, usize, u64, u64)|
     -> Result<(), String> {
      if crossings > max_c {
        return Err(format!("{name}: crossings regressed {crossings} > {max_c}"));
      }
      if bends > max_b {
        return Err(format!("{name}: bends regressed {bends} > {max_b}"));
      }
      let len_cap = max_len.saturating_add(max_len / 50).saturating_add(8);
      if edge_len > len_cap {
        return Err(format!(
          "{name}: total edge length regressed {edge_len}px > {len_cap}px (baseline {max_len}px)"
        ));
      }
      let area_cap = max_area.saturating_add(max_area / 50);
      if area > area_cap {
        return Err(format!(
          "{name}: canvas area regressed {area}px² > {area_cap}px² (baseline {max_area}px²)"
        ));
      }
      Ok(())
    };

    // Reverse-verify the regression gate itself turns RED on any metric regression.
    assert!(check_budget("synthetic", 2, 10, 1000, 100_000, (1, 10, 1000, 100_000)).is_err());
    assert!(check_budget("synthetic", 1, 11, 1000, 100_000, (1, 10, 1000, 100_000)).is_err());
    assert!(check_budget("synthetic", 1, 10, 1100, 100_000, (1, 10, 1000, 100_000)).is_err());
    assert!(check_budget("synthetic", 1, 10, 1000, 110_000, (1, 10, 1000, 100_000)).is_err());
    assert!(check_budget("synthetic", 1, 10, 1000, 100_000, (1, 10, 1000, 100_000)).is_ok());

    let baseline_map: HashMap<&str, (usize, usize, u64, u64)> = STRESS_BASELINES
      .iter()
      .map(|&(name, c, b, l, a)| (name, (c, b, l, a)))
      .collect();

    let stress_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/stress");
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&stress_dir)
      .expect("read fixtures/stress directory")
      .filter_map(|e| e.ok().map(|entry| entry.path()))
      .filter(|p| {
        p.file_name()
          .and_then(|s| s.to_str())
          .is_some_and(|n| n.ends_with(".specdraw.yaml") || n.ends_with(".specdraw.json"))
      })
      .collect();
    files.sort();
    assert_eq!(
      files.len(),
      STRESS_BASELINES.len(),
      "every stress fixture must be tracked in STRESS_BASELINES"
    );

    let mut engine = Engine::bundled();
    for path in &files {
      let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .expect("utf8 filename");
      let budget = *baseline_map
        .get(name)
        .unwrap_or_else(|| panic!("missing stress baseline entry for {name}"));
      let raw = std::fs::read_to_string(path).expect("read stress fixture");
      let doc = Document::parse(&raw).expect("parse stress fixture");
      let rendered = engine
        .render_with_target(&doc, RenderTarget::LintOnly)
        .expect("render stress fixture");
      assert!(
        rendered.report.ok
          && rendered.report.error_count == 0
          && rendered.report.warning_count == 0,
        "{name} failed strict lint: {:?}",
        rendered.report.diagnostics
      );
      let crossings = rendered.report.metrics.crossings.unwrap_or(0);
      let bends: usize = rendered
        .scene
        .edges
        .iter()
        .map(|e| e.points.len().saturating_sub(2))
        .sum();
      let edge_len = rendered
        .scene
        .edges
        .iter()
        .flat_map(|e| e.points.windows(2))
        .map(|w| w[0].distance(w[1]))
        .sum::<f64>()
        .max(0.0)
        .ceil() as u64;
      let area = u64::from(rendered.width) * u64::from(rendered.height);

      if let Err(msg) = check_budget(name, crossings, bends, edge_len, area, budget) {
        panic!("stress geometric baseline regression: {msg}");
      }
    }
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn s18_2_large_200_node_arch_performance_regression_lock() {
    use crate::ir::{
      ArchDiagram, ArchEdge, ArchLayer, ArchNode, ArchShape, CanvasConfig, Diagram, EdgeKind, Meta,
      ThemeConfig, Tone,
    };
    use std::time::Instant;

    // Deterministic 200-node (25 layers × 8 nodes/layer), 216-edge layered architecture stress test.
    let mut layers = Vec::with_capacity(25);
    let mut edges = Vec::with_capacity(216);
    let tones = [
      Tone::Blue,
      Tone::Teal,
      Tone::Green,
      Tone::Purple,
      Tone::Amber,
    ];
    for l in 0..25usize {
      let mut nodes = Vec::with_capacity(8);
      for i in 0..8usize {
        let idx = l * 8 + i;
        nodes.push(ArchNode {
          id: format!("n_{idx:03}"),
          title: format!("Svc {idx:03}"),
          subtitle: Some(format!("L{l}·S{i}")),
          shape: ArchShape::Card,
          icon: None,
          row: 0,
          col: None,
          span: None,
          featured: false,
          dashed: false,
          enclose: Vec::new(),
        });
        if l > 0 {
          let prev = (l - 1) * 8 + i;
          edges.push(ArchEdge {
            id: Some(format!("e_{prev:03}_{idx:03}")),
            from: format!("n_{prev:03}"),
            to: format!("n_{idx:03}"),
            label: None,
            kind: if i == 0 {
              EdgeKind::Main
            } else {
              EdgeKind::Normal
            },
            step: None,
            bidirectional: false,
            via: None,
            from_side: None,
            to_side: None,
            corridor: None,
            tone: None,
            color: None,
            animated: None,
            line_style: None,
            start_marker: None,
            end_marker: None,
          });
        }
      }
      if l > 0 {
        // Cross-lane fan-out edge per layer to exercise multi-port A* routing.
        let src = (l - 1) * 8 + (l % 6);
        let dst = l * 8 + ((l + 2) % 8);
        edges.push(ArchEdge {
          id: Some(format!("x_{l:02}")),
          from: format!("n_{src:03}"),
          to: format!("n_{dst:03}"),
          label: Some(format!("sync-{l}")),
          kind: EdgeKind::Dashed,
          step: None,
          bidirectional: false,
          via: None,
          from_side: None,
          to_side: None,
          corridor: None,
          tone: None,
          color: None,
          animated: None,
          line_style: None,
          start_marker: None,
          end_marker: None,
        });
      }
      layers.push(ArchLayer {
        id: format!("layer_{l:02}"),
        name: format!("Tier {l:02}"),
        tone: tones[l % tones.len()],
        height_weight: 1.0,
        nodes,
      });
    }

    let doc = Document {
      version: "0.1".to_owned(),
      meta: Meta {
        slug: "perf-200n-arch".to_owned(),
        title: "200-Node Multi-Tier Architecture Performance Lock".to_owned(),
        subtitle: Some("25 tiers × 8 nodes · 216 orthogonal routed edges".to_owned()),
        domain: None,
        stack: String::new(),
        caption: None,
        alt: None,
        forbidden: Vec::new(),
      },
      theme: ThemeConfig::default(),
      canvas: CanvasConfig {
        width: Some(2000),
        height: None,
        padding: 32,
      },
      diagram: Diagram::Arch(ArchDiagram {
        layers,
        edges,
        legend: Vec::new(),
      }),
      overrides: crate::ir::Overrides::default(),
    };

    let mut engine = Engine::bundled();
    // Warm up fontdb/glyph cache once before timing so the lock measures layout+routing+SVG emit.
    let warmup = engine
      .render_with_target(&doc, RenderTarget::BrowserOnly)
      .expect("warmup 200N render");
    assert!(
      warmup.report.ok && warmup.report.error_count == 0,
      "200N arch stress diagram must render with 0 errors: {:?}",
      warmup.report.diagnostics
    );

    let t0 = Instant::now();
    let rendered = engine
      .render_with_target(&doc, RenderTarget::BrowserOnly)
      .expect("timed 200N render");
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    assert!(rendered.report.ok && rendered.report.error_count == 0);
    assert!(!rendered.svg.contains("<foreignObject"));
    assert_eq!(rendered.report.metrics.edge_count, 216);
    // Regression budget: Release < 600ms, Debug < 8000ms.
    let budget_ms = if cfg!(debug_assertions) {
      8_000.0
    } else {
      600.0
    };
    assert!(
      elapsed_ms < budget_ms,
      "200N/216E arch render exceeded budget: {elapsed_ms:.1}ms >= {budget_ms:.1}ms"
    );
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn inline_sup_sub_renders_cleanly_across_all_nine_diagram_kinds() {
    let fixtures = [
      (
        "arch",
        include_str!("../../../../fixtures/arch-engine.specdraw.yaml"),
      ),
      (
        "c4",
        include_str!("../../../../fixtures/c4-ecommerce-containers.specdraw.yaml"),
      ),
      (
        "gantt",
        include_str!("../../../../fixtures/gantt-release-roadmap.specdraw.yaml"),
      ),
      (
        "mindmap",
        include_str!("../../../../fixtures/mindmap-roadmap.specdraw.yaml"),
      ),
      (
        "sequence",
        include_str!("../../../../fixtures/sequence-self-heal.specdraw.yaml"),
      ),
      (
        "flowchart",
        include_str!("../../../../fixtures/flowchart-ecommerce.specdraw.yaml"),
      ),
      (
        "class",
        include_str!("../../../../fixtures/class-order-domain.specdraw.yaml"),
      ),
      (
        "er",
        include_str!("../../../../fixtures/er-saas-billing.specdraw.yaml"),
      ),
      (
        "state",
        include_str!("../../../../fixtures/state-order-lifecycle.specdraw.yaml"),
      ),
    ];

    let mut engine = Engine::bundled();
    for (name, yaml) in fixtures {
      let mut doc = Document::from_yaml(yaml).expect("parse golden fixture");
      doc.meta.title = format!("{} (QK^{{T}} / √d_{{k}})", doc.meta.title);
      doc.meta.subtitle = Some("L_{total} = O(N^{2})".to_owned());

      let rendered = engine.render(&doc).expect("render diagram with sup/sub");
      assert!(
        rendered.report.ok && rendered.report.error_count == 0,
        "{name}: inline sup/sub failed lint: {:?}",
        rendered.report.diagnostics
      );
      assert!(!rendered.svg.contains("<foreignObject"));
      assert!(
        rendered.svg.contains(r#"data-script="sup""#)
          && rendered.svg.contains(r#"data-script="sub""#),
        "{name}: browser SVG must emit sup & sub tspans"
      );
      assert!(
        rendered.svg_usvg.contains(r#"data-script="sup""#)
          && rendered.svg_usvg.contains(r#"data-script="sub""#),
        "{name}: usvg SVG must emit sup & sub tspans"
      );
    }
  }
}
