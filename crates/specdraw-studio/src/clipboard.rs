//! Cross-platform native OS clipboard helpers for Desktop Studio.
//!
//! Uses direct macOS `NSPasteboardTypePNG` writes on macOS (bypassing AppKit's
//! `NSImage` -> `ImageIO` -> `libTIFF` TIFF re-encoding path, which crashes
//! with `SIGBUS` when `LD_LIBRARY_PATH` loads Homebrew's `libtiff.6.dylib`)
//! and `arboard` for UTF-8 text and non-macOS RGBA clipboard transfers.

use std::borrow::Cow;

use arboard::{Clipboard, ImageData};
use specdraw_core::render::RgbaImage;

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Writes UTF-8 text (e.g. pure SVG markup or canonical IR YAML/JSON) to the OS clipboard.
pub fn copy_text(text: &str) -> Result<(), String> {
  let mut clipboard =
    Clipboard::new().map_err(|e| format!("failed to open system clipboard: {e}"))?;
  clipboard
    .set_text(text.to_owned())
    .map_err(|e| format!("failed to copy text to clipboard: {e}"))
}

/// Validates PNG header + IHDR chunk and returns `(width, height)` in pixels.
pub fn validate_png_bytes(png: &[u8]) -> Result<(u32, u32), String> {
  if png.len() < 24 || &png[..8] != PNG_SIGNATURE {
    return Err("clipboard payload is not a valid PNG image".to_owned());
  }
  if &png[12..16] != b"IHDR" {
    return Err("clipboard PNG is missing an IHDR header chunk".to_owned());
  }
  let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
  let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
  if width == 0 || height == 0 {
    return Err("cannot copy empty 0x0 PNG image to clipboard".to_owned());
  }
  Ok((width, height))
}

/// Validates and writes lossless PNG bytes directly to the macOS pasteboard as
/// `NSPasteboardTypePNG` (`public.png`), without touching `NSImage` or `ImageIO`.
#[cfg(target_os = "macos")]
pub fn copy_png_bytes(png: &[u8]) -> Result<(u32, u32), String> {
  use objc2::rc::{Retained, autoreleasepool};
  use objc2::{ClassType, msg_send};
  use objc2_app_kit::NSPasteboard;

  let dims = validate_png_bytes(png)?;
  autoreleasepool(|_| {
    // Match arboard's defensive check: under headless launchd modes,
    // `generalPasteboard` may return nil instead of an NSPasteboard instance.
    let pasteboard: Option<Retained<NSPasteboard>> =
      unsafe { msg_send![NSPasteboard::class(), generalPasteboard] };
    let pasteboard =
      pasteboard.ok_or_else(|| "system clipboard (NSPasteboard) is unavailable".to_owned())?;
    write_png_to_pasteboard(&pasteboard, png)?;
    Ok(dims)
  })
}

#[cfg(target_os = "macos")]
fn write_png_to_pasteboard(
  pasteboard: &objc2_app_kit::NSPasteboard,
  png: &[u8],
) -> Result<(), String> {
  use objc2_app_kit::NSPasteboardTypePNG;
  use objc2_foundation::NSData;

  pasteboard.clearContents();
  let data = NSData::with_bytes(png);
  let png_type = unsafe { NSPasteboardTypePNG };
  if pasteboard.setData_forType(Some(&data), png_type) {
    Ok(())
  } else {
    Err("failed to write PNG bytes to macOS pasteboard (NSPasteboardTypePNG)".to_owned())
  }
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

  #[test]
  fn validate_png_bytes_checks_magic_ihdr_and_dimensions() {
    let mut valid_header = Vec::from(*PNG_SIGNATURE);
    valid_header.extend_from_slice(&13u32.to_be_bytes());
    valid_header.extend_from_slice(b"IHDR");
    valid_header.extend_from_slice(&320u32.to_be_bytes());
    valid_header.extend_from_slice(&180u32.to_be_bytes());
    assert_eq!(validate_png_bytes(&valid_header), Ok((320, 180)));

    assert!(validate_png_bytes(b"").is_err());
    assert!(validate_png_bytes(b"not a png payload at all!!").is_err());

    let mut zero_dim = valid_header.clone();
    zero_dim[16..20].copy_from_slice(&0u32.to_be_bytes());
    assert!(validate_png_bytes(&zero_dim).is_err());
  }

  #[cfg(target_os = "macos")]
  #[test]
  fn macos_private_pasteboard_roundtrips_real_png_without_imageio() {
    use objc2::rc::{Retained, autoreleasepool};
    use objc2::{ClassType, msg_send};
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypePNG};

    let mut ws = crate::state::StudioWorkspace::from_sample(crate::state::BuiltInSample::Flowchart)
      .expect("load flowchart sample");
    let png = ws.render_clipboard_png(1.0).expect("render clipboard png");
    let dims = validate_png_bytes(&png.bytes).expect("valid rendered png");
    assert_eq!(dims, (png.width, png.height));

    // Use a private ephemeral pasteboard so unit tests never overwrite the user's clipboard,
    // while exercising the exact NSPasteboardTypePNG code path (including under LD_LIBRARY_PATH).
    // Under restricted sandboxes or headless daemons without pboard access, nil is handled gracefully.
    autoreleasepool(|_| {
      let pb: Option<Retained<NSPasteboard>> =
        unsafe { msg_send![NSPasteboard::class(), pasteboardWithUniqueName] };
      let Some(pb) = pb else {
        return;
      };
      write_png_to_pasteboard(&pb, &png.bytes).expect("write png to private pasteboard");
      let png_type = unsafe { NSPasteboardTypePNG };
      let read_back = pb
        .dataForType(png_type)
        .expect("read back NSPasteboardTypePNG");
      assert_eq!(read_back.to_vec(), png.bytes);
    });
  }
}
