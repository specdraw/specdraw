//! Headless PNG (`resvg 0.45`) and vector PDF (`svg2pdf 0.13`) export sharing a
//! single parsed `usvg 0.45` tree and the exact same [`FontBundle`] as `cosmic-text`.

#[cfg(any(feature = "export-raster", feature = "export-pdf"))]
use std::sync::Arc;

#[cfg(any(feature = "export-raster", feature = "export-pdf"))]
use resvg::usvg;

#[cfg(any(feature = "export-raster", feature = "export-pdf"))]
use crate::render::RenderError;
#[cfg(any(feature = "export-raster", feature = "export-pdf"))]
use crate::text::{FONT_MONO, FONT_SANS_LATIN, FontBundle};

/// Builds a reusable `usvg::fontdb::Database` from the supplied [`FontBundle`].
#[cfg(any(feature = "export-raster", feature = "export-pdf"))]
#[must_use]
pub fn build_usvg_fontdb(bundle: &FontBundle) -> Arc<usvg::fontdb::Database> {
  let mut fontdb = usvg::fontdb::Database::new();
  for face in bundle.faces() {
    fontdb.load_font_data(face.as_ref().to_vec());
  }
  fontdb.set_sans_serif_family(FONT_SANS_LATIN);
  fontdb.set_monospace_family(FONT_MONO);
  Arc::new(fontdb)
}

/// Builds a `usvg::Tree` from a `TextRenderMode::UsvgExact` SVG string using a
/// cached `usvg::fontdb::Database` (deterministic across platforms).
#[cfg(any(feature = "export-raster", feature = "export-pdf"))]
pub fn parse_usvg_tree(
  svg_usvg: &str,
  fontdb: Arc<usvg::fontdb::Database>,
) -> Result<usvg::Tree, RenderError> {
  let options = usvg::Options {
    font_family: FONT_SANS_LATIN.to_owned(),
    fontdb,
    ..usvg::Options::default()
  };

  usvg::Tree::from_str(svg_usvg, &options).map_err(|e| RenderError::SvgParse(e.to_string()))
}

/// Rasterizes a parsed `usvg::Tree` to an RGBA PNG buffer at `scale` (e.g. `2.0` for Retina).
#[cfg(feature = "export-raster")]
pub fn tree_to_png(tree: &usvg::Tree, scale: f32) -> Result<Vec<u8>, RenderError> {
  let scale = if scale.is_finite() && scale > 0.0 {
    scale
  } else {
    2.0
  };
  let size = tree.size();
  let px_w = ((size.width() * scale).ceil() as u32).max(1);
  let px_h = ((size.height() * scale).ceil() as u32).max(1);

  let mut pixmap = resvg::tiny_skia::Pixmap::new(px_w, px_h).ok_or_else(|| {
    RenderError::Raster(format!(
      "failed to allocate {px_w}x{px_h} pixmap for PNG export"
    ))
  })?;

  let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
  resvg::render(tree, transform, &mut pixmap.as_mut());

  pixmap
    .encode_png()
    .map_err(|e| RenderError::Raster(e.to_string()))
}

/// Converts a parsed `usvg::Tree` to a crisp vector PDF with auto-subsetted embedded fonts.
#[cfg(feature = "export-pdf")]
pub fn tree_to_pdf(tree: &usvg::Tree) -> Result<Vec<u8>, RenderError> {
  svg2pdf::to_pdf(
    tree,
    svg2pdf::ConversionOptions::default(),
    svg2pdf::PageOptions::default(),
  )
  .map_err(|e| RenderError::Pdf(format!("{e:?}")))
}
