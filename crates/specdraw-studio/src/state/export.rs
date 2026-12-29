//! Theme token overrides, bundle/single-file export, background export worker,
//! and clipboard payload builders.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll, Waker};
use std::thread;

use super::*;

struct BgExportCache {
  font_dir: Option<PathBuf>,
  icon_dir: Option<PathBuf>,
  engine: Engine,
}

static BG_EXPORT_ENGINE: OnceLock<Mutex<BgExportCache>> = OnceLock::new();

struct ExportJobState<T> {
  result: Option<Result<T, String>>,
  waker: Option<Waker>,
}

/// Zero-dependency, zero-polling `Future` resolved by a short-lived background export thread.
pub struct ExportJobFuture<T> {
  state: Arc<Mutex<ExportJobState<T>>>,
}

impl<T> Future for ExportJobFuture<T> {
  type Output = Result<T, String>;

  fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
    let Ok(mut guard) = self.state.lock() else {
      return Poll::Ready(Err("Export worker state lock poisoned.".to_owned()));
    };
    if let Some(res) = guard.result.take() {
      Poll::Ready(res)
    } else {
      guard.waker = Some(cx.waker().clone());
      Poll::Pending
    }
  }
}

/// Runs a heavy render / rasterization / disk-export closure off the UI thread,
/// reusing a lazily-initialized bundled [`Engine`] so repeated exports pay zero
/// font-reload cost while leaving zero idle threads alive between exports.
pub fn run_in_export_thread<T, F>(job: F) -> ExportJobFuture<T>
where
  T: Send + 'static,
  F: FnOnce(&mut Engine) -> Result<T, String> + Send + 'static,
{
  run_in_export_thread_with_font_dir(None, job)
}

/// Runs a heavy export closure off the UI thread using bundled fonts plus an optional
/// custom font directory, caching the built [`Engine`] whenever `font_dir` is unchanged.
pub fn run_in_export_thread_with_font_dir<T, F>(
  font_dir: Option<PathBuf>,
  job: F,
) -> ExportJobFuture<T>
where
  T: Send + 'static,
  F: FnOnce(&mut Engine) -> Result<T, String> + Send + 'static,
{
  run_in_export_thread_with_dirs(font_dir, None, job)
}

/// Runs a heavy export closure off the UI thread using bundled fonts plus optional
/// custom font and custom SVG icon directories, caching the built [`Engine`] whenever
/// both directories remain unchanged.
pub fn run_in_export_thread_with_dirs<T, F>(
  font_dir: Option<PathBuf>,
  icon_dir: Option<PathBuf>,
  job: F,
) -> ExportJobFuture<T>
where
  T: Send + 'static,
  F: FnOnce(&mut Engine) -> Result<T, String> + Send + 'static,
{
  let state = Arc::new(Mutex::new(ExportJobState {
    result: None,
    waker: None,
  }));
  let state_bg = Arc::clone(&state);
  let spawn_res = thread::Builder::new()
    .name("specdraw-export".to_owned())
    .spawn(move || {
      let outcome = {
        let engine_lock = BG_EXPORT_ENGINE.get_or_init(|| {
          Mutex::new(BgExportCache {
            font_dir: None,
            icon_dir: None,
            engine: Engine::bundled(),
          })
        });
        match engine_lock.lock() {
          Ok(mut cache) => {
            let font_changed = cache.font_dir != font_dir;
            let icon_changed = cache.icon_dir != icon_dir;
            if font_changed || icon_changed {
              let icons_res = if icon_changed {
                match icon_dir.as_deref() {
                  Some(dir) => specdraw_core::render::icons::CustomIconRegistry::load_dir(dir)
                    .map(Some)
                    .map_err(|e| format!("failed loading custom icon directory: {e}")),
                  None => Ok(Some(specdraw_core::render::icons::CustomIconRegistry::new())),
                }
              } else {
                Ok(None)
              };
              let rebuilt = icons_res.and_then(|maybe_icons| {
                let maybe_engine = if font_changed {
                  let engine = match font_dir.as_deref() {
                    Some(dir) => specdraw_core::text::FontBundle::bundled()
                      .with_dir(dir)
                      .map(Engine::from_bundle)
                      .map_err(|e| format!("failed loading custom font directory: {e}"))?,
                    None => Engine::bundled(),
                  };
                  Some(engine)
                } else {
                  None
                };
                Ok((maybe_engine, maybe_icons))
              });
              match rebuilt {
                Ok((maybe_engine, maybe_icons)) => {
                  if let Some(mut engine) = maybe_engine {
                    let icons = maybe_icons.unwrap_or_else(|| cache.engine.icons().clone());
                    engine.set_icons(icons);
                    cache.engine = engine;
                    cache.font_dir = font_dir;
                    cache.icon_dir = icon_dir;
                  } else if let Some(icons) = maybe_icons {
                    cache.engine.set_icons(icons);
                    cache.icon_dir = icon_dir;
                  }
                  job(&mut cache.engine)
                }
                Err(err) => Err(err),
              }
            } else {
              job(&mut cache.engine)
            }
          }
          Err(_) => Err("Background export engine lock poisoned.".to_owned()),
        }
      };
      let waker = if let Ok(mut guard) = state_bg.lock() {
        guard.result = Some(outcome);
        guard.waker.take()
      } else {
        None
      };
      if let Some(w) = waker {
        w.wake();
      }
    });
  if let Err(err) = spawn_res
    && let Ok(mut guard) = state.lock()
  {
    guard.result = Some(Err(format!("Failed to start export worker thread: {err}")));
  }
  ExportJobFuture { state }
}

/// Pure standalone bundle exporter runnable on either the workspace engine or a background thread.
pub fn export_bundle_with_engine(
  engine: &mut Engine,
  doc: &Document,
  opts: &ExportOptions,
) -> Result<Vec<ExportArtifact>, String> {
  if !opts.svg && !opts.png && !opts.pdf && !opts.pptx {
    return Err("Select at least one output format (SVG, PNG, PDF, or PPTX).".to_owned());
  }
  if opts.png && (!opts.png_scale.is_finite() || opts.png_scale <= 0.0 || opts.png_scale > 8.0) {
    return Err(format!("Invalid PNG scale: {}", opts.png_scale));
  }

  fs::create_dir_all(&opts.output_dir).map_err(|e| {
    format!(
      "failed to create export directory {}: {e}",
      opts.output_dir.display()
    )
  })?;

  let presets: Vec<(ThemePreset, &'static str)> = match opts.themes {
    ExportThemeMode::Both => vec![
      (ThemePreset::EditorialLight, "light"),
      (ThemePreset::EditorialDark, "dark"),
    ],
    ExportThemeMode::Light => vec![(ThemePreset::EditorialLight, "light")],
    ExportThemeMode::Dark => vec![(ThemePreset::EditorialDark, "dark")],
    ExportThemeMode::Current => {
      let p = doc.theme.preset;
      vec![(p, p.file_suffix())]
    }
    ExportThemeMode::All => ThemePreset::ALL
      .iter()
      .map(|&p| (p, p.file_suffix()))
      .collect(),
  };

  let slug = sanitize_file_slug(&doc.meta.slug);
  let mut artifacts = Vec::new();
  let target = RenderTarget::from_outputs(opts.svg || opts.pptx, opts.png || opts.pdf);

  for (preset, suffix) in presets {
    let mut themed_doc = doc.clone();
    themed_doc.theme.preset = preset;
    let rendered = engine
      .render_with_target(&themed_doc, target)
      .map_err(|e| format!("render failed for {suffix} theme: {e}"))?;

    if opts.svg {
      let path = opts.output_dir.join(format!("{slug}.{suffix}.svg"));
      fs::write(&path, rendered.svg.as_bytes())
        .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
      artifacts.push(ExportArtifact {
        path,
        theme: suffix,
        format: "svg",
        bytes: rendered.svg.len(),
      });
    }

    if opts.png && opts.pdf {
      let (png_bytes, pdf_bytes) = engine
        .export_png_and_pdf(&rendered, opts.png_scale)
        .map_err(|e| format!("PNG/PDF export failed for {suffix} theme: {e}"))?;
      let png_path = opts.output_dir.join(format!("{slug}.{suffix}.png"));
      fs::write(&png_path, &png_bytes)
        .map_err(|e| format!("failed to write {}: {e}", png_path.display()))?;
      artifacts.push(ExportArtifact {
        path: png_path,
        theme: suffix,
        format: "png",
        bytes: png_bytes.len(),
      });
      let pdf_path = opts.output_dir.join(format!("{slug}.{suffix}.pdf"));
      fs::write(&pdf_path, &pdf_bytes)
        .map_err(|e| format!("failed to write {}: {e}", pdf_path.display()))?;
      artifacts.push(ExportArtifact {
        path: pdf_path,
        theme: suffix,
        format: "pdf",
        bytes: pdf_bytes.len(),
      });
    } else if opts.png {
      let png_bytes = engine
        .export_png(&rendered, opts.png_scale)
        .map_err(|e| format!("PNG export failed for {suffix} theme: {e}"))?;
      let png_path = opts.output_dir.join(format!("{slug}.{suffix}.png"));
      fs::write(&png_path, &png_bytes)
        .map_err(|e| format!("failed to write {}: {e}", png_path.display()))?;
      artifacts.push(ExportArtifact {
        path: png_path,
        theme: suffix,
        format: "png",
        bytes: png_bytes.len(),
      });
    } else if opts.pdf {
      let pdf_bytes = engine
        .export_pdf(&rendered)
        .map_err(|e| format!("PDF export failed for {suffix} theme: {e}"))?;
      let pdf_path = opts.output_dir.join(format!("{slug}.{suffix}.pdf"));
      fs::write(&pdf_path, &pdf_bytes)
        .map_err(|e| format!("failed to write {}: {e}", pdf_path.display()))?;
      artifacts.push(ExportArtifact {
        path: pdf_path,
        theme: suffix,
        format: "pdf",
        bytes: pdf_bytes.len(),
      });
    }

    if opts.pptx {
      let pptx_bytes = engine
        .export_pptx(&rendered)
        .map_err(|e| format!("PPTX export failed for {suffix} theme: {e}"))?;
      let pptx_path = opts.output_dir.join(format!("{slug}.{suffix}.pptx"));
      fs::write(&pptx_path, &pptx_bytes)
        .map_err(|e| format!("failed to write {}: {e}", pptx_path.display()))?;
      artifacts.push(ExportArtifact {
        path: pptx_path,
        theme: suffix,
        format: "pptx",
        bytes: pptx_bytes.len(),
      });
    }
  }

  Ok(artifacts)
}

/// Pure standalone single-file exporter runnable on a background thread.
pub fn export_single_file_with_engine(
  engine: &mut Engine,
  doc: &Document,
  cached_svg: Option<&str>,
  path: &Path,
  format: SingleExportFormat,
  png_scale: f32,
) -> Result<ExportArtifact, String> {
  if format == SingleExportFormat::Png
    && (!png_scale.is_finite() || png_scale <= 0.0 || png_scale > 8.0)
  {
    return Err(format!("Invalid PNG scale: {png_scale}"));
  }
  if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
    fs::create_dir_all(parent)
      .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
  }

  let suffix = doc.theme.preset.file_suffix();
  let bytes = match format {
    SingleExportFormat::Svg => {
      if let Some(svg) = cached_svg {
        fs::write(path, svg.as_bytes())
          .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        svg.len()
      } else {
        let rendered = engine
          .render_with_target(doc, RenderTarget::BrowserOnly)
          .map_err(|e| format!("SVG render failed: {e}"))?;
        fs::write(path, rendered.svg.as_bytes())
          .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        rendered.svg.len()
      }
    }
    SingleExportFormat::Png => {
      let rendered = engine
        .render_with_target(doc, RenderTarget::UsvgOnly)
        .map_err(|e| format!("export SVG generation failed: {e}"))?;
      let png_bytes = engine
        .export_png(&rendered, png_scale)
        .map_err(|e| format!("PNG export failed: {e}"))?;
      fs::write(path, &png_bytes)
        .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
      png_bytes.len()
    }
    SingleExportFormat::Pdf => {
      let rendered = engine
        .render_with_target(doc, RenderTarget::UsvgOnly)
        .map_err(|e| format!("export SVG generation failed: {e}"))?;
      let pdf_bytes = engine
        .export_pdf(&rendered)
        .map_err(|e| format!("PDF export failed: {e}"))?;
      fs::write(path, &pdf_bytes)
        .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
      pdf_bytes.len()
    }
    SingleExportFormat::Pptx => {
      let rendered = engine
        .render_with_target(doc, RenderTarget::BrowserOnly)
        .map_err(|e| format!("export SVG generation failed: {e}"))?;
      let pptx_bytes = engine
        .export_pptx(&rendered)
        .map_err(|e| format!("PPTX export failed: {e}"))?;
      fs::write(path, &pptx_bytes)
        .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
      pptx_bytes.len()
    }
  };

  Ok(ExportArtifact {
    path: path.to_path_buf(),
    theme: suffix,
    format: format.extension(),
    bytes,
  })
}

/// Pure standalone PNG rasterizer for native macOS PNG pasteboard transfer on a background thread.
pub fn render_clipboard_png_with_engine(
  engine: &mut Engine,
  doc: &Document,
  scale: f32,
) -> Result<ClipboardPng, String> {
  if !scale.is_finite() || scale <= 0.0 || scale > 8.0 {
    return Err(format!("Invalid clipboard PNG scale: {scale}"));
  }
  let rendered = engine
    .render_with_target(doc, RenderTarget::UsvgOnly)
    .map_err(|e| format!("export SVG generation failed: {e}"))?;
  let bytes = engine
    .export_png(&rendered, scale)
    .map_err(|e| format!("clipboard PNG export failed: {e}"))?;
  let (width, height) = crate::clipboard::validate_png_bytes(&bytes)?;
  Ok(ClipboardPng {
    width,
    height,
    bytes,
  })
}

/// Pure standalone RGBA rasterizer for non-macOS clipboard transfer on a background thread.
pub fn render_clipboard_rgba_with_engine(
  engine: &mut Engine,
  doc: &Document,
  scale: f32,
) -> Result<RgbaImage, String> {
  if !scale.is_finite() || scale <= 0.0 || scale > 8.0 {
    return Err(format!("Invalid clipboard PNG scale: {scale}"));
  }
  let rendered = engine
    .render_with_target(doc, RenderTarget::UsvgOnly)
    .map_err(|e| format!("export SVG generation failed: {e}"))?;
  engine
    .export_rgba(&rendered, scale)
    .map_err(|e| format!("clipboard PNG rasterization failed: {e}"))
}

impl StudioWorkspace {
  fn parse_theme_token_override(
    &self,
    field: ThemeTokenField,
    raw_value: &str,
  ) -> Result<Option<String>, String> {
    let trimmed = raw_value.trim();
    if trimmed.is_empty() {
      return Ok(None);
    }
    let normalized = normalize_hex_color(trimmed).ok_or_else(|| {
      format!("Invalid hex color '{trimmed}'. Expected #RGB or #RRGGBB (e.g. #2563EB).")
    })?;
    let defaults = ResolvedTheme::resolve(&ThemeConfig {
      preset: self.doc.theme.preset,
      tokens: ThemeTokens::default(),
      ..ThemeConfig::default()
    });
    let preset_default = match field {
      ThemeTokenField::Bg => defaults.bg.as_str(),
      ThemeTokenField::Surface => defaults.surface.as_str(),
      ThemeTokenField::Border => defaults.border.as_str(),
      ThemeTokenField::Ink => defaults.ink.as_str(),
      ThemeTokenField::Muted => defaults.muted.as_str(),
      ThemeTokenField::Accent => defaults.accent.as_str(),
    };
    if normalized.eq_ignore_ascii_case(preset_default) {
      Ok(None)
    } else {
      Ok(Some(normalized))
    }
  }

  fn apply_parsed_theme_token_override(
    &mut self,
    field: ThemeTokenField,
    next_val: Option<String>,
    record_history: bool,
  ) -> Result<(), String> {
    if record_history {
      self.flush_pending_history();
    }
    let before = self.doc.clone();
    let slot = match field {
      ThemeTokenField::Bg => &mut self.doc.theme.tokens.bg,
      ThemeTokenField::Surface => &mut self.doc.theme.tokens.surface,
      ThemeTokenField::Border => &mut self.doc.theme.tokens.border,
      ThemeTokenField::Ink => &mut self.doc.theme.tokens.ink,
      ThemeTokenField::Muted => &mut self.doc.theme.tokens.muted,
      ThemeTokenField::Accent => &mut self.doc.theme.tokens.accent,
    };
    if *slot == next_val {
      return Ok(());
    }
    *slot = next_val;
    self.rerender_from_doc(true)?;
    if record_history {
      self
        .history
        .push(before, format!("Theme token {:?}", field));
    }
    Ok(())
  }

  /// Live-previews a whitelisted theme token edit without pushing per-event
  /// Undo entries (paired with `ColorPicker::on_value_change`).
  pub fn preview_theme_token(
    &mut self,
    field: ThemeTokenField,
    raw_value: &str,
  ) -> Result<(), String> {
    let next_val = self.parse_theme_token_override(field, raw_value)?;
    self.capture_pending_history(format!("Theme token {:?}", field));
    self.apply_parsed_theme_token_override(field, next_val, false)
  }

  /// Commits a whitelisted theme token edit (paired with `ColorPicker::on_value_commit`),
  /// recording at most one Undo snapshot back to the pre-preview baseline.
  pub fn commit_theme_token(
    &mut self,
    field: ThemeTokenField,
    raw_value: &str,
  ) -> Result<(), String> {
    let next_val = self.parse_theme_token_override(field, raw_value)?;
    let label = format!("Theme token {:?}", field);
    let baseline = match self.pending_history_before.take() {
      Some((prev, prev_label)) if prev_label == label => prev,
      Some((prev, prev_label)) => {
        if prev != self.doc {
          self.history.push(prev, prev_label);
        }
        self.doc.clone()
      }
      None => self.doc.clone(),
    };
    self.apply_parsed_theme_token_override(field, next_val, false)?;
    if self.doc != baseline {
      self.history.push(baseline, label);
    }
    Ok(())
  }

  /// Updates a single whitelisted theme token (`bg`/`surface`/`border`/`ink`/`muted`/`accent`)
  /// and records an Undo snapshot.
  pub fn set_theme_token(&mut self, field: ThemeTokenField, raw_value: &str) -> Result<(), String> {
    let next_val = self.parse_theme_token_override(field, raw_value)?;
    self.apply_parsed_theme_token_override(field, next_val, true)
  }

  /// Clears all custom theme token overrides back to preset defaults.
  pub fn reset_theme_tokens(&mut self) -> Result<bool, String> {
    self.flush_pending_history();
    if self.doc.theme.tokens.is_empty() {
      return Ok(false);
    }
    let before = self.doc.clone();
    self.doc.theme.tokens = ThemeTokens::default();
    self.rerender_from_doc(true)?;
    self.history.push(before, "Reset theme tokens");
    Ok(true)
  }

  /// Exports Light / Dark SVG, PNG, and/or vector PDF artifacts into `opts.output_dir`.
  pub fn export_bundle(&mut self, opts: &ExportOptions) -> Result<Vec<ExportArtifact>, String> {
    export_bundle_with_engine(&mut self.engine, &self.doc, opts)
  }

  /// Suggests a default filename (`<slug>.<theme>.<ext>`) for single-file "Export As...".
  #[must_use]
  pub fn suggested_single_export_filename(&self, format: SingleExportFormat) -> String {
    let slug = sanitize_file_slug(&self.doc.meta.slug);
    let suffix = self.doc.theme.preset.file_suffix();
    format!("{slug}.{suffix}.{}", format.extension())
  }

  /// Exports the active diagram in its current theme to a single explicit target `path`.
  pub fn export_single_file(
    &mut self,
    path: &Path,
    format: SingleExportFormat,
    png_scale: f32,
  ) -> Result<ExportArtifact, String> {
    if format == SingleExportFormat::Png
      && (!png_scale.is_finite() || png_scale <= 0.0 || png_scale > 8.0)
    {
      return Err(format!("Invalid PNG scale: {png_scale}"));
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
      fs::create_dir_all(parent)
        .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
    }

    let suffix = self.doc.theme.preset.file_suffix();
    let bytes = match format {
      SingleExportFormat::Svg => {
        let data = self.rendered.svg.as_bytes();
        fs::write(path, data).map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        data.len()
      }
      SingleExportFormat::Png => {
        self.ensure_usvg_ready()?;
        let png_bytes = self
          .engine
          .export_png(&self.rendered, png_scale)
          .map_err(|e| format!("PNG export failed: {e}"))?;
        fs::write(path, &png_bytes)
          .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        png_bytes.len()
      }
      SingleExportFormat::Pdf => {
        self.ensure_usvg_ready()?;
        let pdf_bytes = self
          .engine
          .export_pdf(&self.rendered)
          .map_err(|e| format!("PDF export failed: {e}"))?;
        fs::write(path, &pdf_bytes)
          .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        pdf_bytes.len()
      }
      SingleExportFormat::Pptx => {
        let pptx_bytes = self
          .engine
          .export_pptx(&self.rendered)
          .map_err(|e| format!("PPTX export failed: {e}"))?;
        fs::write(path, &pptx_bytes)
          .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        pptx_bytes.len()
      }
    };

    Ok(ExportArtifact {
      path: path.to_path_buf(),
      theme: suffix,
      format: format.extension(),
      bytes,
    })
  }

  /// Lazily populates `self.rendered.svg_usvg` on demand before PNG / RGBA / PDF export
  /// so interactive previews stay on `RenderTarget::BrowserOnly`.
  fn ensure_usvg_ready(&mut self) -> Result<(), String> {
    if self.rendered.svg_usvg.is_empty() {
      let usvg_rendered = self
        .engine
        .render_with_target(&self.doc, RenderTarget::UsvgOnly)
        .map_err(|e| format!("export SVG generation failed: {e}"))?;
      self.rendered.svg_usvg = usvg_rendered.svg_usvg;
    }
    Ok(())
  }

  /// Rasterizes the active diagram into straight RGBA pixels ready for OS clipboard transfer.
  pub fn render_clipboard_rgba(&mut self, scale: f32) -> Result<RgbaImage, String> {
    if !scale.is_finite() || scale <= 0.0 || scale > 8.0 {
      return Err(format!("Invalid clipboard PNG scale: {scale}"));
    }
    self.ensure_usvg_ready()?;
    self
      .engine
      .export_rgba(&self.rendered, scale)
      .map_err(|e| format!("clipboard PNG rasterization failed: {e}"))
  }

  /// Encodes the active diagram directly to lossless PNG bytes with exact pixel dimensions
  /// for native OS PNG pasteboard writes (bypassing macOS `NSImage`/`ImageIO` TIFF transcoding).
  pub fn render_clipboard_png(&mut self, scale: f32) -> Result<ClipboardPng, String> {
    if !scale.is_finite() || scale <= 0.0 || scale > 8.0 {
      return Err(format!("Invalid clipboard PNG scale: {scale}"));
    }
    self.ensure_usvg_ready()?;
    let bytes = self
      .engine
      .export_png(&self.rendered, scale)
      .map_err(|e| format!("clipboard PNG export failed: {e}"))?;
    let (width, height) = crate::clipboard::validate_png_bytes(&bytes)?;
    Ok(ClipboardPng {
      width,
      height,
      bytes,
    })
  }

  /// Returns the current pure standard SVG markup for clipboard copy.
  #[must_use]
  pub fn clipboard_svg(&self) -> &str {
    &self.rendered.svg
  }

  /// Serializes the active document (including live overrides) in the current IR format
  /// (`YAML` or `JSON`) for clipboard copy.
  pub fn clipboard_ir(&self) -> Result<String, String> {
    serialize_doc(&self.doc, self.format)
  }

  /// Suggests a sensible default export directory next to the open file or `./exports`.
  #[must_use]
  pub fn default_export_dir(&self) -> PathBuf {
    if let Some(parent) = self.file_path.as_deref().and_then(Path::parent) {
      return parent.join("exports");
    }
    PathBuf::from("exports")
  }
}

fn sanitize_file_slug(raw: &str) -> String {
  let clean: String = raw
    .chars()
    .map(|c| {
      if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
        c
      } else {
        '-'
      }
    })
    .collect();
  let trimmed = clean.trim_matches('-');
  if trimmed.is_empty() {
    "diagram".to_owned()
  } else {
    trimmed.to_owned()
  }
}
