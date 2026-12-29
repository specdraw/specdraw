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
pub(crate) fn build_usvg_fontdb(bundle: &FontBundle) -> Arc<usvg::fontdb::Database> {
  let mut fontdb = usvg::fontdb::Database::new();
  for face in bundle.faces() {
    fontdb.load_font_data(face.as_ref().to_vec());
  }
  fontdb.set_sans_serif_family(bundle.primary_sans().unwrap_or(FONT_SANS_LATIN));
  fontdb.set_monospace_family(bundle.primary_mono().unwrap_or(FONT_MONO));
  Arc::new(fontdb)
}

/// Builds a `usvg::Tree` from a `TextRenderMode::UsvgExact` SVG string using a
/// cached `usvg::fontdb::Database` (deterministic across platforms).
#[cfg(any(feature = "export-raster", feature = "export-pdf"))]
pub(crate) fn parse_usvg_tree(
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

/// Straight (un-premultiplied) RGBA pixel buffer produced by headless rasterization.
///
/// Suitable for direct OS clipboard image transfer (e.g. `arboard::ImageData`) or
/// custom post-processing without re-decoding PNG bytes.
#[cfg(feature = "export-raster")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
  pub width: u32,
  pub height: u32,
  pub rgba: Vec<u8>,
}

/// Rasterizes a parsed `usvg::Tree` into a premultiplied `tiny_skia::Pixmap` at `scale`.
#[cfg(feature = "export-raster")]
fn tree_to_pixmap(tree: &usvg::Tree, scale: f32) -> Result<resvg::tiny_skia::Pixmap, RenderError> {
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
      "failed to allocate {px_w}x{px_h} pixmap for raster export"
    ))
  })?;

  let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
  resvg::render(tree, transform, &mut pixmap.as_mut());
  Ok(pixmap)
}

/// Converts a premultiplied RGBA buffer (as produced by `tiny_skia::Pixmap`) into
/// straight un-premultiplied RGBA bytes.
#[cfg(feature = "export-raster")]
#[must_use]
pub(crate) fn unpremultiply_rgba(premul: &[u8]) -> Vec<u8> {
  let mut out = Vec::with_capacity(premul.len());
  let (pixels, _) = premul.as_chunks::<4>();
  for &[r, g, b, a] in pixels {
    if a == 255 {
      out.extend_from_slice(&[r, g, b, 255]);
    } else if a == 0 {
      out.extend_from_slice(&[0, 0, 0, 0]);
    } else {
      let alpha = u16::from(a);
      let half = alpha / 2;
      let ur = ((u16::from(r) * 255 + half) / alpha).min(255) as u8;
      let ug = ((u16::from(g) * 255 + half) / alpha).min(255) as u8;
      let ub = ((u16::from(b) * 255 + half) / alpha).min(255) as u8;
      out.extend_from_slice(&[ur, ug, ub, a]);
    }
  }
  out
}

/// Rasterizes a parsed `usvg::Tree` to an RGBA PNG buffer at `scale` (e.g. `2.0` for Retina).
#[cfg(feature = "export-raster")]
pub(crate) fn tree_to_png(tree: &usvg::Tree, scale: f32) -> Result<Vec<u8>, RenderError> {
  let pixmap = tree_to_pixmap(tree, scale)?;
  pixmap
    .encode_png()
    .map_err(|e| RenderError::Raster(e.to_string()))
}

/// Rasterizes a parsed `usvg::Tree` to straight un-premultiplied RGBA pixels at `scale`.
#[cfg(feature = "export-raster")]
pub(crate) fn tree_to_rgba(tree: &usvg::Tree, scale: f32) -> Result<RgbaImage, RenderError> {
  let pixmap = tree_to_pixmap(tree, scale)?;
  let width = pixmap.width();
  let height = pixmap.height();
  let rgba = unpremultiply_rgba(pixmap.data());
  Ok(RgbaImage {
    width,
    height,
    rgba,
  })
}

/// Converts a parsed `usvg::Tree` to a crisp vector PDF with auto-subsetted embedded fonts.
#[cfg(feature = "export-pdf")]
pub(crate) fn tree_to_pdf(tree: &usvg::Tree) -> Result<Vec<u8>, RenderError> {
  svg2pdf::to_pdf(
    tree,
    svg2pdf::ConversionOptions::default(),
    svg2pdf::PageOptions::default(),
  )
  .map_err(|e| RenderError::Pdf(format!("{e:?}")))
}

/// Rasterizes an arbitrary standalone SVG string into an RGBA PNG buffer at `scale`.
///
/// Useful for rasterizing brand marks, icons, or previously generated SVGs without
/// exposing internal `usvg` types in the public API.
#[cfg(feature = "export-raster")]
pub fn rasterize_svg_to_png(
  svg: &str,
  bundle: &FontBundle,
  scale: f32,
) -> Result<Vec<u8>, RenderError> {
  let fontdb = build_usvg_fontdb(bundle);
  let tree = parse_usvg_tree(svg, fontdb)?;
  tree_to_png(&tree, scale)
}

/// Rasterizes an arbitrary standalone SVG string into an RGBA PNG scaled to `target_width_px`.
#[cfg(feature = "export-raster")]
pub fn rasterize_svg_to_png_at_width(
  svg: &str,
  bundle: &FontBundle,
  target_width_px: f32,
) -> Result<Vec<u8>, RenderError> {
  if !target_width_px.is_finite() || target_width_px <= 0.0 {
    return Err(RenderError::Raster(format!(
      "invalid target width {target_width_px}; expected a finite positive value"
    )));
  }
  let fontdb = build_usvg_fontdb(bundle);
  let tree = parse_usvg_tree(svg, fontdb)?;
  let width = tree.size().width();
  if !width.is_finite() || width <= 0.0 {
    return Err(RenderError::SvgParse(
      "SVG has non-positive width and cannot be scaled to target width".into(),
    ));
  }
  tree_to_png(&tree, target_width_px / width)
}

/// Rasterizes an arbitrary standalone SVG string into straight un-premultiplied RGBA pixels at `scale`.
#[cfg(feature = "export-raster")]
pub fn rasterize_svg_to_rgba(
  svg: &str,
  bundle: &FontBundle,
  scale: f32,
) -> Result<RgbaImage, RenderError> {
  let fontdb = build_usvg_fontdb(bundle);
  let tree = parse_usvg_tree(svg, fontdb)?;
  tree_to_rgba(&tree, scale)
}

/// Rasterizes an arbitrary standalone SVG string into straight un-premultiplied RGBA pixels
/// scaled to `target_width_px`.
#[cfg(feature = "export-raster")]
pub fn rasterize_svg_to_rgba_at_width(
  svg: &str,
  bundle: &FontBundle,
  target_width_px: f32,
) -> Result<RgbaImage, RenderError> {
  if !target_width_px.is_finite() || target_width_px <= 0.0 {
    return Err(RenderError::Raster(format!(
      "invalid target width {target_width_px}; expected a finite positive value"
    )));
  }
  let fontdb = build_usvg_fontdb(bundle);
  let tree = parse_usvg_tree(svg, fontdb)?;
  let width = tree.size().width();
  if !width.is_finite() || width <= 0.0 {
    return Err(RenderError::SvgParse(
      "SVG has non-positive width and cannot be scaled to target width".into(),
    ));
  }
  tree_to_rgba(&tree, target_width_px / width)
}
