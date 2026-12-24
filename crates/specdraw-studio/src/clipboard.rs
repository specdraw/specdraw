//! Cross-platform native OS clipboard helpers for Desktop Studio.
//!
//! Uses `arboard` directly from Rust so copying pure SVG, IR source text, and
//! Retina RGBA PNG images works reliably on macOS, Windows, and Linux without
//! WebView clipboard permission or secure-context restrictions.

use std::borrow::Cow;

use arboard::{Clipboard, ImageData};
use specdraw_core::render::RgbaImage;

/// Writes UTF-8 text (e.g. pure SVG markup or canonical IR YAML/JSON) to the OS clipboard.
pub fn copy_text(text: &str) -> Result<(), String> {
  let mut clipboard =
    Clipboard::new().map_err(|e| format!("failed to open system clipboard: {e}"))?;
  clipboard
    .set_text(text.to_owned())
    .map_err(|e| format!("failed to copy text to clipboard: {e}"))
}

/// Validates and writes a straight-RGBA image directly to the OS clipboard.
pub fn copy_rgba_image(image: &RgbaImage) -> Result<(), String> {
  validate_rgba_image(image)?;
  let mut clipboard =
    Clipboard::new().map_err(|e| format!("failed to open system clipboard: {e}"))?;
  let payload = ImageData {
    width: image.width as usize,
    height: image.height as usize,
    bytes: Cow::Borrowed(image.rgba.as_slice()),
  };
  clipboard
    .set_image(payload)
    .map_err(|e| format!("failed to copy PNG image to clipboard: {e}"))
}

/// Validates RGBA dimensions and byte length before passing to the native clipboard API.
pub fn validate_rgba_image(image: &RgbaImage) -> Result<(), String> {
  if image.width == 0 || image.height == 0 {
    return Err("cannot copy empty 0x0 image to clipboard".to_owned());
  }
  let expected = (image.width as usize)
    .checked_mul(image.height as usize)
    .and_then(|px| px.checked_mul(4))
    .ok_or_else(|| "clipboard image dimensions overflowed".to_owned())?;
  if image.rgba.len() != expected {
    return Err(format!(
      "clipboard image RGBA length mismatch: got {}, expected {expected}",
      image.rgba.len()
    ));
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn validate_rgba_image_accepts_valid_buffer_and_rejects_malformed() {
    let ok = RgbaImage {
      width: 2,
      height: 3,
      rgba: vec![255; 2 * 3 * 4],
    };
    assert!(validate_rgba_image(&ok).is_ok());

    let empty = RgbaImage {
      width: 0,
      height: 2,
      rgba: Vec::new(),
    };
    assert!(validate_rgba_image(&empty).is_err());

    let short = RgbaImage {
      width: 2,
      height: 2,
      rgba: vec![0; 12],
    };
    assert!(validate_rgba_image(&short).is_err());
  }
}
