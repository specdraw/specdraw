//! Deterministic brand asset generator for SpecDraw.
//!
//! Renders `assets/brand/specdraw-icon.svg`, `assets/brand/specdraw-avatar.svg`,
//! `assets/brand/specdraw-og.svg`, and `assets/brand/specdraw-x-header.svg`
//! through workspace `resvg` + bundled fonts (`Inter`, `JetBrains Mono`) into:
//! - `crates/specdraw-studio/assets/icons/icon-{32,128,256,512}.png`
//! - `crates/specdraw-studio/assets/icons/app-icon.ico` (pure-Rust PNG-in-ICO)
//! - `crates/specdraw-studio/assets/icons/app-icon.icns` (macOS via `iconutil`)
//! - `assets/brand/specdraw-avatar.png` (`1024x1024` circular-safe X / social avatar)
//! - `assets/brand/specdraw-og.png` (`1280x640` GitHub / X Social Preview)
//! - `assets/brand/specdraw-x-header.png` (`1500x500` X / Twitter Profile Header)

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use specdraw_core::render::{rasterize_svg_to_png, rasterize_svg_to_png_at_width};
use specdraw_core::text::FontBundle;

fn main() -> Result<(), Box<dyn Error>> {
  let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
  let workspace_root = manifest_dir
    .parent()
    .and_then(Path::parent)
    .ok_or("failed to locate workspace root from CARGO_MANIFEST_DIR")?;

  let brand_dir = workspace_root.join("assets/brand");
  let icons_dir = manifest_dir.join("assets/icons");
  fs::create_dir_all(&icons_dir)?;

  let icon_svg = fs::read_to_string(brand_dir.join("specdraw-icon.svg"))?;
  let avatar_svg = fs::read_to_string(brand_dir.join("specdraw-avatar.svg"))?;
  let og_svg = fs::read_to_string(brand_dir.join("specdraw-og.svg"))?;
  let x_header_svg = fs::read_to_string(brand_dir.join("specdraw-x-header.svg"))?;

  let bundle = FontBundle::bundled();

  // 1. Standard PNG sizes for Studio window icon, Linux desktop entry & docs.
  for size in [32u32, 128, 256, 512] {
    let png = rasterize_svg_to_png_at_width(&icon_svg, &bundle, size as f32)?;
    let out_path = icons_dir.join(format!("icon-{size}.png"));
    fs::write(&out_path, png)?;
    println!("wrote {}", out_path.display());
  }

  // 2. Multi-resolution Windows .ico (16, 32, 48, 256px PNG-in-ICO frames).
  let mut ico_frames = Vec::new();
  for size in [16u32, 32, 48, 256] {
    let png = rasterize_svg_to_png_at_width(&icon_svg, &bundle, size as f32)?;
    ico_frames.push((size, png));
  }
  let ico_bytes = encode_png_ico(&ico_frames)?;
  let ico_path = icons_dir.join("app-icon.ico");
  fs::write(&ico_path, ico_bytes)?;
  println!("wrote {}", ico_path.display());

  // 3. macOS .icns (Apple HIG Dock padding wrapper + iconutil).
  #[cfg(target_os = "macos")]
  {
    let mac_svg = wrap_macos_dock_padding(&icon_svg);
    let iconset_dir = icons_dir.join("specdraw.iconset");
    if iconset_dir.exists() {
      fs::remove_dir_all(&iconset_dir)?;
    }
    fs::create_dir_all(&iconset_dir)?;

    let slots: [(&str, u32); 10] = [
      ("icon_16x16.png", 16),
      ("icon_16x16@2x.png", 32),
      ("icon_32x32.png", 32),
      ("icon_32x32@2x.png", 64),
      ("icon_128x128.png", 128),
      ("icon_128x128@2x.png", 256),
      ("icon_256x256.png", 256),
      ("icon_256x256@2x.png", 512),
      ("icon_512x512.png", 512),
      ("icon_512x512@2x.png", 1024),
    ];

    for (filename, size) in slots {
      let png = rasterize_svg_to_png_at_width(&mac_svg, &bundle, size as f32)?;
      fs::write(iconset_dir.join(filename), png)?;
    }

    let icns_path = icons_dir.join("app-icon.icns");
    let status = std::process::Command::new("/usr/bin/iconutil")
      .arg("-c")
      .arg("icns")
      .arg(&iconset_dir)
      .arg("-o")
      .arg(&icns_path)
      .status()?;
    let _ = fs::remove_dir_all(&iconset_dir);
    if !status.success() {
      return Err(format!("iconutil exited with status {status}").into());
    }
    println!("wrote {}", icns_path.display());
  }

  // 4. Circular-safe X / Social Profile Avatar (1024x1024).
  let avatar_png = rasterize_svg_to_png(&avatar_svg, &bundle, 1.0)?;
  let avatar_out = brand_dir.join("specdraw-avatar.png");
  fs::write(&avatar_out, avatar_png)?;
  println!("wrote {}", avatar_out.display());

  // 5. GitHub / X Social Preview OG image (1280x640).
  let og_png = rasterize_svg_to_png(&og_svg, &bundle, 1.0)?;
  let og_out = brand_dir.join("specdraw-og.png");
  fs::write(&og_out, og_png)?;
  println!("wrote {}", og_out.display());

  // 6. X / Twitter Profile Header banner (1500x500, desktop & mobile safe-zone).
  let x_header_png = rasterize_svg_to_png(&x_header_svg, &bundle, 1.0)?;
  let x_header_out = brand_dir.join("specdraw-x-header.png");
  fs::write(&x_header_out, x_header_png)?;
  println!("wrote {}", x_header_out.display());

  Ok(())
}

/// Wraps a `1024x1024` full-bleed squircle icon with subtle Apple HIG Dock inset
/// (~8.5% outer margin) so the bundled `.icns` aligns optically with native macOS icons.
#[cfg(target_os = "macos")]
fn wrap_macos_dock_padding(icon_svg: &str) -> String {
  let inner = icon_svg
    .split_once('>')
    .map(|(_, rest)| rest)
    .unwrap_or(icon_svg)
    .trim_end()
    .strip_suffix("</svg>")
    .unwrap_or(icon_svg);
  format!(
    "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1024 1024\" width=\"1024\" height=\"1024\">\
      <g transform=\"translate(72, 72) scale(0.859375)\">{inner}</g>\
    </svg>"
  )
}

/// Encodes one or more `(dimension_px, png_bytes)` frames into a standard
/// Windows `.ico` container (Vista+ PNG-compressed ICONDIR/ICONDIRENTRY format).
fn encode_png_ico(frames: &[(u32, Vec<u8>)]) -> Result<Vec<u8>, Box<dyn Error>> {
  let count = u16::try_from(frames.len())?;
  let header_bytes = 6usize + usize::from(count) * 16usize;
  let total_payload: usize = frames.iter().map(|(_, png)| png.len()).sum();
  let mut out = Vec::with_capacity(header_bytes + total_payload);

  // ICONDIR header: reserved(0), type(1 = ICO), count
  out.extend_from_slice(&0u16.to_le_bytes());
  out.extend_from_slice(&1u16.to_le_bytes());
  out.extend_from_slice(&count.to_le_bytes());

  let mut offset = u32::try_from(header_bytes)?;
  for (dim, png) in frames {
    let dim_byte: u8 = if *dim >= 256 { 0 } else { u8::try_from(*dim)? };
    let size = u32::try_from(png.len())?;
    out.push(dim_byte); // width (0 denotes 256px)
    out.push(dim_byte); // height (0 denotes 256px)
    out.push(0); // color palette count
    out.push(0); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // color planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    offset = offset
      .checked_add(size)
      .ok_or("ICO payload offset overflow")?;
  }

  for (_, png) in frames {
    out.extend_from_slice(png);
  }
  Ok(out)
}
