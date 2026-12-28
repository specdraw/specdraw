//! Embedded `@font-face` stylesheet generation from `specdraw-core`'s bundled
//! SIL OFL 1.1 fonts (`Inter`, `JetBrains Mono`, `Noto Sans SC`) plus Studio's
//! bundled 2:1 CJK+Latin monospace editor font (`Maple Mono CN`).
//!
//! Injecting the exact same font binaries into `WKWebView` keeps Desktop Studio
//! preview text metrics within `<= 1.06 px` of `resvg`/`svg2pdf` CLI exports
//! with zero system-font fallback drift and zero external network requests.

use std::path::Path;
use std::sync::OnceLock;

use specdraw_core::text::{FontBundle, load_custom_font_faces};

/// Studio-only bundled CJK+Latin 2:1 monospace font (SIL OFL 1.1, WOFF 1.0).
pub const FONT_CODE_CJK_MONO: &str = "Maple Mono CN";

const MAPLE_MONO_CN_REGULAR: &[u8] = include_bytes!("../assets/fonts/MapleMonoCN-Regular.woff");

const BASE64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encodes `bytes` using standard RFC 4648 base64 without line breaks.
#[must_use]
pub fn encode_base64(bytes: &[u8]) -> String {
  if bytes.is_empty() {
    return String::new();
  }
  let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
  for chunk in bytes.chunks(3) {
    let b0 = u32::from(chunk[0]);
    let b1 = chunk.get(1).copied().map_or(0, u32::from);
    let b2 = chunk.get(2).copied().map_or(0, u32::from);
    let triple = (b0 << 16) | (b1 << 8) | b2;

    out.push(char::from(BASE64_TABLE[((triple >> 18) & 0x3F) as usize]));
    out.push(char::from(BASE64_TABLE[((triple >> 12) & 0x3F) as usize]));
    if chunk.len() > 1 {
      out.push(char::from(BASE64_TABLE[((triple >> 6) & 0x3F) as usize]));
    } else {
      out.push('=');
    }
    if chunk.len() > 2 {
      out.push(char::from(BASE64_TABLE[(triple & 0x3F) as usize]));
    } else {
      out.push('=');
    }
  }
  out
}

/// Builds `@font-face` rules for all bundled SIL OFL 1.1 font faces
/// (`specdraw-core`'s 5 diagram faces + Studio's 2:1 CJK/Latin code face).
#[must_use]
pub fn build_font_face_css() -> String {
  let assets = FontBundle::bundled_assets();
  let mut css = String::with_capacity(64 * 1024);
  for asset in assets {
    let encoded = encode_base64(asset.bytes);
    css.push_str(&format!(
      "@font-face {{\n  font-family: '{}';\n  font-style: normal;\n  font-weight: {};\n  font-display: block;\n  src: url('data:{};base64,{}') format('{}');\n}}\n",
      asset.family, asset.weight, asset.mime, encoded, asset.format
    ));
  }
  let maple_encoded = encode_base64(MAPLE_MONO_CN_REGULAR);
  css.push_str(&format!(
    "@font-face {{\n  font-family: '{}';\n  font-style: normal;\n  font-weight: 400;\n  font-display: block;\n  src: url('data:font/woff;base64,{}') format('woff');\n}}\n",
    FONT_CODE_CJK_MONO, maple_encoded
  ));
  css
}

/// Returns a process-cached `@font-face` stylesheet so repeated renders do not
/// re-encode the bundled fonts.
#[must_use]
pub fn bundled_font_face_css() -> &'static str {
  static CACHE: OnceLock<String> = OnceLock::new();
  CACHE.get_or_init(build_font_face_css).as_str()
}

/// Builds `@font-face` rules for custom `.ttf` / `.otf` fonts loaded from `dir`
/// so `WKWebView` previews match `cosmic-text` and `resvg` metrics identically.
pub fn build_custom_font_face_css(dir: &Path) -> Result<(String, usize), String> {
  let faces = load_custom_font_faces(dir).map_err(|e| e.to_string())?;
  let mut css = String::with_capacity(faces.len() * 16 * 1024);
  for face in &faces {
    let safe_family = face.family.replace(['\'', '\\', '\n', '\r'], "");
    if safe_family.is_empty() {
      continue;
    }
    let encoded = encode_base64(&face.bytes);
    css.push_str(&format!(
      "@font-face {{\n  font-family: '{}';\n  font-style: normal;\n  font-weight: {};\n  font-display: block;\n  src: url('data:{};base64,{}') format('{}');\n}}\n",
      safe_family, face.weight, face.mime, encoded, face.format
    ));
  }
  Ok((css, faces.len()))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn rfc4648_base64_vectors() {
    assert_eq!(encode_base64(b""), "");
    assert_eq!(encode_base64(b"f"), "Zg==");
    assert_eq!(encode_base64(b"fo"), "Zm8=");
    assert_eq!(encode_base64(b"foo"), "Zm9v");
    assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
    assert_eq!(encode_base64(b"fooba"), "Zm9vYmE=");
    assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    assert_eq!(encode_base64(&[0x00, 0xFF, 0x80, 0x7F]), "AP+Afw==");
  }

  #[test]
  fn bundled_font_face_css_contains_all_six_faces() {
    let css = bundled_font_face_css();
    assert_eq!(css.matches("@font-face").count(), 6);
    assert!(css.contains("font-family: 'Inter';"));
    assert!(css.contains("font-family: 'JetBrains Mono';"));
    assert!(css.contains("font-family: 'Noto Sans SC';"));
    assert!(css.contains("font-family: 'Maple Mono CN';"));
    assert!(css.contains("font-weight: 400;"));
    assert!(css.contains("font-weight: 700;"));
    assert!(css.contains("data:font/ttf;base64,"));
    assert!(css.contains("data:font/otf;base64,"));
    assert!(css.contains("data:font/woff;base64,"));
    assert!(css.contains("font-display: block;"));
    // Cached pointer stability check.
    assert!(std::ptr::eq(css, bundled_font_face_css()));
  }

  #[test]
  fn custom_font_face_css_loads_external_dir_and_rejects_invalid_paths() {
    let unique = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map(|d| d.as_nanos())
      .unwrap_or(0);
    let tmp = std::env::temp_dir().join(format!("specdraw-studio-fonts-{unique}"));
    std::fs::create_dir_all(&tmp).expect("create temp dir");

    // Empty dir fails fast.
    assert!(build_custom_font_face_css(&tmp).is_err());

    // Copy one bundled OTF into temp dir and verify valid @font-face output.
    let asset = FontBundle::bundled_assets()
      .iter()
      .find(|a| a.family == "Inter" && a.weight == 400)
      .expect("bundled Inter asset");
    std::fs::write(tmp.join("Inter-Regular.ttf"), asset.bytes).expect("write font");

    let (css, count) = build_custom_font_face_css(&tmp).expect("build custom font css");
    assert_eq!(count, 1);
    assert!(css.contains("font-family: 'Inter';"));
    assert!(css.contains("data:font/ttf;base64,"));

    // StudioWorkspace::set_custom_font_dir applies valid dir, fails fast without corrupting state
    // on invalid dir, and restores bundled defaults cleanly on None.
    let mut ws = crate::state::StudioWorkspace::from_sample(crate::state::BuiltInSample::Arch)
      .expect("init workspace");
    assert_eq!(
      ws.set_custom_font_dir(Some(&tmp)).expect("apply font dir"),
      1
    );
    assert_eq!(ws.custom_font_dir.as_deref(), Some(tmp.as_path()));
    assert!(ws.set_custom_font_dir(Some(&tmp.join("missing"))).is_err());
    assert_eq!(ws.custom_font_dir.as_deref(), Some(tmp.as_path()));
    assert_eq!(ws.set_custom_font_dir(None).expect("reset font dir"), 0);
    assert!(ws.custom_font_dir.is_none());

    // StudioWorkspace::from_file auto-discovers specdraw.toml and applies project defaults
    // non-destructively (raw_source untouched while rendered SVG inherits accent token).
    let repo = tmp.join("repo");
    let sub = repo.join("docs");
    std::fs::create_dir_all(&sub).expect("mkdir repo/docs");
    std::fs::create_dir_all(repo.join(".git")).expect("mkdir .git");
    std::fs::write(
      repo.join("specdraw.toml"),
      "theme = \"blueprint\"\n[theme.tokens]\naccent = \"#F59E0B\"\n",
    )
    .expect("write specdraw.toml");
    let diag_path = sub.join("proj.specdraw.yaml");
    std::fs::write(
      &diag_path,
      "version: \"0.1\"\nmeta:\n  title: \"Proj\"\ndiagram:\n  kind: \"flowchart\"\n  nodes:\n    - { id: \"a\", label: \"A\" }\n  edges: []\n",
    )
    .expect("write diagram");

    let ws_proj = crate::state::StudioWorkspace::from_file(&diag_path).expect("open with toml");
    assert!(ws_proj.project_config.is_some());
    assert!(!ws_proj.dirty);
    assert!(ws_proj.rendered.svg.contains("#F59E0B"));
    assert!(!ws_proj.raw_source.contains("#F59E0B"));

    let _ = std::fs::remove_dir_all(&tmp);
  }
}
