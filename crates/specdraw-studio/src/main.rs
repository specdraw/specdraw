//! Native Desktop Studio binary entrypoint for `specdraw`.

use std::path::PathBuf;

use dioxus::desktop::tao::event::Event;
use dioxus::desktop::tao::window::Icon;
use dioxus::desktop::{Config, LogicalSize, WindowBuilder};
use dioxus::prelude::*;
use specdraw_core::render::{RgbaImage, rasterize_svg_to_rgba_at_width};
use specdraw_core::text::FontBundle;
use specdraw_studio::BuiltInSample;
use specdraw_studio::app::{StudioApp, StudioLaunchConfig};
use specdraw_studio::open_queue::{OpenFileQueue, resolve_launch_file_arg};

/// Canonical Pure-SVG brand icon (`1024x1024`, zero `<foreignObject>`, zero text).
const APP_ICON_SVG: &str = include_str!("../../../assets/brand/specdraw-icon.svg");
const WINDOW_ICON_SIZE_PX: f32 = 256.0;

fn main() {
  let config = parse_launch_config(std::env::args().skip(1));
  let open_queue = OpenFileQueue::new();
  let open_queue_for_events = open_queue.clone();
  let mut window = WindowBuilder::new()
    .with_title("SpecDraw")
    .with_inner_size(LogicalSize::new(1440.0, 920.0))
    .with_min_inner_size(LogicalSize::new(960.0, 640.0));

  if let Some(rgba) = rasterize_brand_icon_rgba(WINDOW_ICON_SIZE_PX)
    && let Ok(icon) = Icon::from_rgba(rgba.rgba, rgba.width, rgba.height)
  {
    window = window.with_window_icon(Some(icon));
  }

  let desktop_cfg = Config::new()
    .with_window(window)
    .with_custom_event_handler(move |event, _| {
      if let Event::Opened { urls } = event {
        let paths: Vec<PathBuf> = urls.iter().filter_map(|u| u.to_file_path().ok()).collect();
        open_queue_for_events.push_paths(paths);
      }
    });

  dioxus::LaunchBuilder::desktop()
    .with_cfg(desktop_cfg)
    .with_context(config)
    .with_context(open_queue)
    .launch(desktop_root);
}

fn desktop_root() -> Element {
  #[cfg(target_os = "macos")]
  use_hook(|| {
    if let Some(rgba) = rasterize_brand_icon_rgba(WINDOW_ICON_SIZE_PX) {
      apply_macos_dock_icon(&rgba);
    }
  });

  let config = try_use_context::<StudioLaunchConfig>().unwrap_or_default();
  rsx! {
    StudioApp { config }
  }
}

/// Rasterizes the embedded Pure-SVG brand mark into straight RGBA pixels via
/// `specdraw-core`'s pure-Rust `resvg` pipeline (zero `ImageIO` / C codecs).
fn rasterize_brand_icon_rgba(target_px: f32) -> Option<RgbaImage> {
  rasterize_svg_to_rgba_at_width(APP_ICON_SVG, &FontBundle::empty(), target_px).ok()
}

/// Builds a macOS `NSImage` directly from straight RGBA pixels via
/// `NSBitmapImageRep` — completely bypassing `NSImage::initWithData` / `ImageIO`
/// / `libTIFF` so Studio never hits Homebrew `LD_LIBRARY_PATH` `SIGBUS` crashes.
#[cfg(target_os = "macos")]
fn build_macos_nsimage_from_rgba(
  image: &RgbaImage,
) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
  use objc2::AnyThread;
  use objc2_app_kit::{NSBitmapFormat, NSBitmapImageRep, NSCalibratedRGBColorSpace, NSImage};
  use objc2_foundation::NSSize;

  let width = isize::try_from(image.width).ok()?;
  let height = isize::try_from(image.height).ok()?;
  let expected_len = usize::try_from(image.width)
    .ok()?
    .checked_mul(usize::try_from(image.height).ok()?)?
    .checked_mul(4)?;
  if width <= 0 || height <= 0 || image.rgba.len() != expected_len {
    return None;
  }
  let bytes_per_row = width.checked_mul(4)?;

  // SAFETY: Passing null `planes` instructs AppKit to allocate and own the
  // bitmap backing buffer of `bytes_per_row * height` bytes.
  let rep = unsafe {
    NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
      NSBitmapImageRep::alloc(),
      std::ptr::null_mut(),
      width,
      height,
      8,
      4,
      true,
      false,
      NSCalibratedRGBColorSpace,
      NSBitmapFormat::AlphaNonpremultiplied,
      bytes_per_row,
      32,
    )
  }?;

  let dst = rep.bitmapData();
  if dst.is_null() {
    return None;
  }
  // SAFETY: `dst` points to AppKit's freshly allocated buffer of exact length
  // `expected_len` (`width * height * 4`), non-overlapping with `image.rgba`.
  unsafe {
    std::ptr::copy_nonoverlapping(image.rgba.as_ptr(), dst, expected_len);
  }

  let ns_image = NSImage::initWithSize(
    NSImage::alloc(),
    NSSize::new(f64::from(image.width), f64::from(image.height)),
  );
  ns_image.addRepresentation(&rep);
  Some(ns_image)
}

/// Applies the SpecDraw brand icon to the macOS Dock at runtime so bare
/// `cargo run` binaries display the native app icon alongside `.app` bundles.
#[cfg(target_os = "macos")]
fn apply_macos_dock_icon(rgba: &RgbaImage) {
  use objc2::MainThreadMarker;
  use objc2::rc::autoreleasepool;
  use objc2_app_kit::NSApplication;

  autoreleasepool(|_| {
    let Some(mtm) = MainThreadMarker::new() else {
      return;
    };
    let Some(image) = build_macos_nsimage_from_rgba(rgba) else {
      return;
    };
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: `image` is a valid retained `NSImage` built from raw RGBA pixels
    // and we are executing on the macOS main thread.
    unsafe {
      app.setApplicationIconImage(Some(&image));
    }
  });
}

fn parse_launch_config(args: impl Iterator<Item = String>) -> StudioLaunchConfig {
  let mut initial_file: Option<PathBuf> = None;
  let mut initial_sample = BuiltInSample::Arch;
  let mut iter = args;
  while let Some(arg) = iter.next() {
    if arg == "--sample"
      && let Some(sample_id) = iter.next()
      && let Some(sample) = BuiltInSample::from_id(&sample_id)
    {
      initial_sample = sample;
    } else if !arg.starts_with('-') && initial_file.is_none() {
      initial_file = resolve_launch_file_arg(&arg);
    }
  }
  StudioLaunchConfig {
    initial_file,
    initial_sample,
    ..StudioLaunchConfig::default()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_cli_file_and_sample_arguments() {
    let cfg = parse_launch_config(vec!["--sample".to_owned(), "sequence".to_owned()].into_iter());
    assert_eq!(cfg.initial_sample, BuiltInSample::Sequence);
    assert!(cfg.initial_file.is_none());

    let cfg2 =
      parse_launch_config(vec!["fixtures/arch-engine.specdraw.yaml".to_owned()].into_iter());
    assert_eq!(
      cfg2.initial_file,
      Some(PathBuf::from("fixtures/arch-engine.specdraw.yaml"))
    );

    // macOS LaunchServices injects `-psn_0_*` flags; ensure they are ignored
    // while both plain `.specdraw` paths and `file://` URIs are decoded.
    let cfg3 = parse_launch_config(
      vec![
        "-psn_0_123456".to_owned(),
        "file:///tmp/my%20diagram.specdraw".to_owned(),
      ]
      .into_iter(),
    );
    assert_eq!(
      cfg3.initial_file,
      Some(PathBuf::from("/tmp/my diagram.specdraw"))
    );
  }

  #[test]
  fn embedded_brand_svg_rasterizes_to_valid_window_icon() {
    let rgba = rasterize_brand_icon_rgba(WINDOW_ICON_SIZE_PX).expect("rasterized brand RGBA");
    assert_eq!(rgba.width, 256);
    assert_eq!(rgba.height, 256);
    assert_eq!(rgba.rgba.len(), 256 * 256 * 4);
    let icon = Icon::from_rgba(rgba.rgba, rgba.width, rgba.height);
    assert!(icon.is_ok(), "brand RGBA must build valid tao window Icon");
  }

  #[cfg(target_os = "macos")]
  #[test]
  fn macos_nsimage_builds_from_rgba_without_imageio() {
    use objc2::rc::autoreleasepool;

    let rgba = rasterize_brand_icon_rgba(64.0).expect("64px brand RGBA");
    autoreleasepool(|_| {
      let img = build_macos_nsimage_from_rgba(&rgba);
      assert!(
        img.is_some(),
        "NSBitmapImageRep -> NSImage must build cleanly without ImageIO"
      );
    });
  }
}
