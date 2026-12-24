//! High-level rendering engine unifying layout, routing, linting, dual-mode SVG
//! generation, and headless PNG / PDF export.

pub mod export;
pub mod svg;

#[cfg(feature = "export-raster")]
pub use export::RgbaImage;

#[cfg(any(feature = "export-raster", feature = "export-pdf"))]
use std::sync::Arc;

use thiserror::Error;

use crate::diagnostics::ValidationReport;
use crate::ir::{Diagram, Document, validate_document};
use crate::layout;
use crate::lint::{LintScene, lint_scene};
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
pub struct Engine {
  bundle: FontBundle,
  text: TextEngine,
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
      #[cfg(any(feature = "export-raster", feature = "export-pdf"))]
      usvg_fontdb,
    }
  }

  /// Returns the underlying [`FontBundle`].
  #[must_use]
  pub fn font_bundle(&self) -> &FontBundle {
    &self.bundle
  }

  /// Runs IR structural validation + diagram layout + orthogonal routing + all 8 geometric lint gates.
  #[must_use]
  pub fn validate(&mut self, doc: &Document) -> ValidationReport {
    let ir_report = validate_document(doc);
    if !ir_report.ok {
      return ir_report;
    }

    match self.render(doc) {
      Ok(rendered) => rendered.report,
      Err(_) => ir_report,
    }
  }

  /// Layouts, routes, lints, and renders a [`Document`] into dual-mode pure SVG.
  pub fn render(&mut self, doc: &Document) -> Result<RenderedDiagram, RenderError> {
    let theme = ResolvedTheme::resolve(&doc.theme);
    let overrides = doc.resolve_overrides();

    let (svg, svg_usvg, scene) = match &doc.diagram {
      Diagram::Arch(arch) => {
        layout::arch::render_arch(doc, arch, &theme, &overrides, &mut self.text)
      }
      Diagram::Mindmap(mindmap) => {
        layout::mindmap::render_mindmap(doc, mindmap, &theme, &overrides, &mut self.text)
      }
      Diagram::Sequence(seq) => {
        layout::sequence::render_sequence(doc, seq, &theme, &overrides, &mut self.text)
      }
      Diagram::Flowchart(flow) => {
        layout::flowchart::render_flowchart(doc, flow, &theme, &overrides, &mut self.text)
      }
      Diagram::Class(class_diag) => {
        layout::class::render_class(doc, class_diag, &theme, &overrides, &mut self.text)
      }
      Diagram::Er(er) => layout::er::render_er(doc, er, &theme, &overrides, &mut self.text),
      Diagram::State(state_diag) => {
        layout::state::render_state(doc, state_diag, &theme, &overrides, &mut self.text)
      }
    };

    let width = scene.canvas_width;
    let height = scene.canvas_height;
    let report = lint_scene(doc, &scene);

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
    let tree = export::parse_usvg_tree(&rendered.svg_usvg, Arc::clone(&self.usvg_fontdb))?;
    export::tree_to_rgba(&tree, scale)
  }

  /// Exports a rendered diagram to a crisp vector PDF with auto-subsetted embedded fonts.
  #[cfg(feature = "export-pdf")]
  pub fn export_pdf(&self, rendered: &RenderedDiagram) -> Result<Vec<u8>, RenderError> {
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
    let tree = export::parse_usvg_tree(&rendered.svg_usvg, Arc::clone(&self.usvg_fontdb))?;
    let png = export::tree_to_png(&tree, scale)?;
    let pdf = export::tree_to_pdf(&tree)?;
    Ok((png, pdf))
  }
}

#[cfg(test)]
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
}
