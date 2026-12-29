//! Pure-Rust text shaping, line wrapping, and dual-mode SVG `<text>`/`<tspan>`
//! emission powered by `cosmic-text` and SIL OFL 1.1 bundled fonts.
//!
//! Never emits `<foreignObject>`. Implements the Spike 01 breakthrough:
//! splitting each laid-out line into contiguous resolved-font `<tspan>` runs so
//! `resvg`/`svg2pdf` (`UsvgExact`) match `cosmic-text` to `0.00 px` while
//! browsers and `WKWebView` (`BrowserClean`) stay within `<= 1.06 px` with clean
//! text selection and zero fallback overlap.

use std::borrow::Cow;
use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Weight, Wrap, fontdb};
#[cfg(not(target_arch = "wasm32"))]
use thiserror::Error;

/// Errors returned while loading external `.ttf` / `.otf` / `.ttc` fonts from disk.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Error)]
pub enum FontLoadError {
  #[error("failed reading font path '{path}': {source}")]
  Io {
    path: PathBuf,
    #[source]
    source: std::io::Error,
  },
  #[error("font path '{0}' is not a directory")]
  NotADirectory(PathBuf),
  #[error("no .ttf, .otf, or .ttc font files found in '{0}'")]
  NoFontsFound(PathBuf),
}

/// Bundled font family names.
pub const FONT_SANS_LATIN: &str = "Inter";
pub const FONT_SANS_CJK: &str = "Noto Sans SC";
pub const FONT_MONO: &str = "JetBrains Mono";

#[cfg(feature = "bundled-fonts")]
const INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
#[cfg(feature = "bundled-fonts")]
const INTER_BOLD: &[u8] = include_bytes!("../assets/fonts/Inter-Bold.ttf");
#[cfg(feature = "bundled-fonts")]
const JETBRAINS_MONO_REGULAR: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");
#[cfg(feature = "bundled-fonts")]
const NOTO_SANS_SC_REGULAR: &[u8] = include_bytes!("../assets/fonts/NotoSansSC-Regular.otf");
#[cfg(feature = "bundled-fonts")]
const NOTO_SANS_SC_BOLD: &[u8] = include_bytes!("../assets/fonts/NotoSansSC-Bold.otf");

/// Metadata + raw bytes for a single bundled SIL OFL 1.1 font face.
#[cfg(feature = "bundled-fonts")]
#[derive(Debug, Clone, Copy)]
pub struct BundledFontAsset {
  pub family: &'static str,
  pub weight: u16,
  pub format: &'static str,
  pub mime: &'static str,
  pub bytes: &'static [u8],
}

/// Collection of raw OpenType/TrueType font faces shared between `cosmic-text`
/// and `usvg` (`resvg` / `svg2pdf`).
///
/// Native builds use [`FontBundle::bundled`] (`bundled-fonts` feature).
/// WASM builds disable `bundled-fonts` and inject fetched font bytes via
/// [`FontBundle::empty`] + [`FontBundle::with_font`].
#[derive(Debug, Clone, Default)]
pub struct FontBundle {
  faces: Vec<Cow<'static, [u8]>>,
  primary_sans: Option<String>,
  primary_mono: Option<String>,
}

impl FontBundle {
  /// Creates an empty font bundle (useful for WASM or custom font injection).
  #[must_use]
  pub fn empty() -> Self {
    Self {
      faces: Vec::new(),
      primary_sans: None,
      primary_mono: None,
    }
  }

  /// Returns structured descriptors for all 5 bundled SIL OFL 1.1 font faces
  /// (useful for generating matching `@font-face` rules in `WKWebView` / browsers).
  #[cfg(feature = "bundled-fonts")]
  #[must_use]
  pub const fn bundled_assets() -> &'static [BundledFontAsset] {
    &[
      BundledFontAsset {
        family: FONT_SANS_LATIN,
        weight: 400,
        format: "truetype",
        mime: "font/ttf",
        bytes: INTER_REGULAR,
      },
      BundledFontAsset {
        family: FONT_SANS_LATIN,
        weight: 700,
        format: "truetype",
        mime: "font/ttf",
        bytes: INTER_BOLD,
      },
      BundledFontAsset {
        family: FONT_MONO,
        weight: 400,
        format: "truetype",
        mime: "font/ttf",
        bytes: JETBRAINS_MONO_REGULAR,
      },
      BundledFontAsset {
        family: FONT_SANS_CJK,
        weight: 400,
        format: "opentype",
        mime: "font/otf",
        bytes: NOTO_SANS_SC_REGULAR,
      },
      BundledFontAsset {
        family: FONT_SANS_CJK,
        weight: 700,
        format: "opentype",
        mime: "font/otf",
        bytes: NOTO_SANS_SC_BOLD,
      },
    ]
  }

  /// Creates the default bundled SIL OFL 1.1 Latin + CJK + Mono font set.
  #[cfg(feature = "bundled-fonts")]
  #[must_use]
  pub fn bundled() -> Self {
    Self {
      faces: Self::bundled_assets()
        .iter()
        .map(|a| Cow::Borrowed(a.bytes))
        .collect(),
      primary_sans: None,
      primary_mono: None,
    }
  }

  /// Appends a font binary (`.ttf`, `.otf`, or `.ttc`) to this bundle.
  #[must_use]
  pub fn with_font(mut self, bytes: impl Into<Cow<'static, [u8]>>) -> Self {
    self.faces.push(bytes.into());
    self
  }

  /// Sets an optional preferred primary sans-serif font family name (e.g. a brand font
  /// loaded via [`Self::with_dir`]). Falls back to `Inter` if not present in the bundle.
  #[must_use]
  pub fn with_sans_family(mut self, family: impl Into<String>) -> Self {
    let trimmed = family.into().trim().to_owned();
    self.primary_sans = if trimmed.is_empty() {
      None
    } else {
      Some(trimmed)
    };
    self
  }

  /// Sets an optional preferred primary monospace font family name.
  /// Falls back to `JetBrains Mono` if not present in the bundle.
  #[must_use]
  pub fn with_mono_family(mut self, family: impl Into<String>) -> Self {
    let trimmed = family.into().trim().to_owned();
    self.primary_mono = if trimmed.is_empty() {
      None
    } else {
      Some(trimmed)
    };
    self
  }

  /// Returns the preferred primary sans-serif font family override, if configured.
  #[must_use]
  pub fn primary_sans(&self) -> Option<&str> {
    self.primary_sans.as_deref()
  }

  /// Returns the preferred primary monospace font family override, if configured.
  #[must_use]
  pub fn primary_mono(&self) -> Option<&str> {
    self.primary_mono.as_deref()
  }

  /// Deterministically loads all `.ttf`, `.otf`, and `.ttc` font files from `dir`
  /// (walking subdirectories up to depth 4 in sorted order) into this bundle.
  ///
  /// Fails fast if `dir` does not exist, is not a directory, or contains zero
  /// supported font files.
  #[cfg(not(target_arch = "wasm32"))]
  pub fn load_dir(&mut self, dir: &Path) -> Result<usize, FontLoadError> {
    let meta = fs::metadata(dir).map_err(|source| FontLoadError::Io {
      path: dir.to_path_buf(),
      source,
    })?;
    if !meta.is_dir() {
      return Err(FontLoadError::NotADirectory(dir.to_path_buf()));
    }

    let mut font_files = Vec::new();
    collect_font_files(dir, 0, &mut font_files)?;
    font_files.sort_by(|a, b| {
      let a_key = a.to_string_lossy().to_ascii_lowercase();
      let b_key = b.to_string_lossy().to_ascii_lowercase();
      a_key.cmp(&b_key).then_with(|| a.cmp(b))
    });

    if font_files.is_empty() {
      return Err(FontLoadError::NoFontsFound(dir.to_path_buf()));
    }

    let mut loaded = 0usize;
    for file in font_files {
      let bytes = fs::read(&file).map_err(|source| FontLoadError::Io {
        path: file.clone(),
        source,
      })?;
      if !bytes.is_empty() {
        self.faces.push(Cow::Owned(bytes));
        loaded += 1;
      }
    }

    if loaded == 0 {
      return Err(FontLoadError::NoFontsFound(dir.to_path_buf()));
    }
    Ok(loaded)
  }

  /// Builder convenience wrapper around [`Self::load_dir`].
  #[cfg(not(target_arch = "wasm32"))]
  pub fn with_dir(mut self, dir: &Path) -> Result<Self, FontLoadError> {
    self.load_dir(dir)?;
    Ok(self)
  }

  /// Returns raw slices for every loaded font face.
  #[must_use]
  pub fn faces(&self) -> &[Cow<'static, [u8]>] {
    &self.faces
  }

  /// Loads all faces into a `cosmic_text::fontdb::Database`.
  pub fn load_into_fontdb(&self, db: &mut fontdb::Database) {
    for face in &self.faces {
      db.load_font_data(face.as_ref().to_vec());
    }
  }
}

/// Font weight supported by the editorial typography scale.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) enum FontWeight {
  #[default]
  Regular,
  Bold,
}

impl FontWeight {
  #[must_use]
  pub const fn as_u16(self) -> u16 {
    match self {
      Self::Regular => 400,
      Self::Bold => 700,
    }
  }
}

/// Horizontal text alignment within a target box.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) enum TextAlign {
  #[default]
  Left,
  Center,
  Right,
}

/// SVG `<tspan>` emission mode established by Spike 01.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) enum TextRenderMode {
  /// Public SVG & Desktop `WKWebView`: splits font runs into `<tspan font-family>`
  /// without hardcoded per-span `x` so browser fallback & text selection remain clean.
  #[default]
  BrowserClean,
  /// Internal SVG fed into `usvg`/`resvg`/`svg2pdf`: includes exact `cosmic-text`
  /// `x` coordinates on each font-run `<tspan>` to achieve `0.00 px` parity and
  /// preserve bold CJK weights.
  UsvgExact,
}

/// Style parameters for shaping a piece of text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TextStyle {
  pub font_size: f32,
  pub line_height: f32,
  pub weight: FontWeight,
  pub mono: bool,
  pub parse_backticks: bool,
}

impl TextStyle {
  /// Creates a sans-serif text style with inline `` `mono` `` parsing enabled.
  #[must_use]
  pub const fn sans(font_size: f32, line_height: f32, weight: FontWeight) -> Self {
    Self {
      font_size,
      line_height,
      weight,
      mono: false,
      parse_backticks: true,
    }
  }

  /// Creates a monospace text style (disables backtick splitting).
  #[must_use]
  pub const fn mono(font_size: f32, line_height: f32, weight: FontWeight) -> Self {
    Self {
      font_size,
      line_height,
      weight,
      mono: true,
      parse_backticks: false,
    }
  }
}

/// Scale factor applied to inline superscript (`^{...}`) and subscript (`_{...}`) runs.
pub(crate) const SCRIPT_FONT_SCALE: f32 = 0.72;
/// Minimum rendered font size (px) for superscript/subscript runs to preserve legibility.
pub(crate) const SCRIPT_MIN_FONT_SIZE: f32 = 7.5;
/// Vertical baseline shift ratio (fraction of parent font size) for superscripts.
pub(crate) const SUP_BASELINE_SHIFT_RATIO: f32 = -0.36;
/// Vertical baseline shift ratio (fraction of parent font size) for subscripts.
pub(crate) const SUB_BASELINE_SHIFT_RATIO: f32 = 0.22;

const META_SCRIPT_NORMAL: usize = 0;
const META_SCRIPT_SUP: usize = 1;
const META_SCRIPT_SUB: usize = 2;
const META_MONO_BIT: usize = 4;

/// Inline typographic script style for a shaped text run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) enum ScriptStyle {
  #[default]
  Normal,
  Sup,
  Sub,
}

impl ScriptStyle {
  #[must_use]
  pub const fn as_svg_attr(self) -> Option<&'static str> {
    match self {
      Self::Normal => None,
      Self::Sup => Some("sup"),
      Self::Sub => Some("sub"),
    }
  }

  #[cfg(feature = "export-pptx")]
  #[must_use]
  pub fn parse_svg_attr(raw: &str) -> Self {
    match raw.trim().to_ascii_lowercase().as_str() {
      "sup" | "super" => Self::Sup,
      "sub" => Self::Sub,
      _ => Self::Normal,
    }
  }

  const fn encode_meta(self, is_mono: bool) -> usize {
    let base = match self {
      Self::Normal => META_SCRIPT_NORMAL,
      Self::Sup => META_SCRIPT_SUP,
      Self::Sub => META_SCRIPT_SUB,
    };
    if is_mono { base | META_MONO_BIT } else { base }
  }

  const fn decode_meta(meta: usize) -> (Self, bool) {
    let is_mono = (meta & META_MONO_BIT) != 0;
    let script = match meta & 0b11 {
      META_SCRIPT_SUP => Self::Sup,
      META_SCRIPT_SUB => Self::Sub,
      _ => Self::Normal,
    };
    (script, is_mono)
  }
}

/// Computes the scaled font size for an inline superscript or subscript run.
#[must_use]
pub(crate) fn script_font_size(base_font_size: f32) -> f32 {
  (base_font_size * SCRIPT_FONT_SCALE)
    .max(SCRIPT_MIN_FONT_SIZE)
    .min(base_font_size)
}

/// A contiguous text segment within one shaped line sharing a single resolved font family
/// and inline script style.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FontRun {
  pub family: String,
  pub text: String,
  pub start_x: f32,
  pub is_mono: bool,
  pub script: ScriptStyle,
}

/// A single laid-out visual line after wrapping and shaping.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ShapedLine {
  pub text: String,
  pub runs: Vec<FontRun>,
  pub width: f32,
  pub baseline_y: f32,
  pub top_y: f32,
  pub line_height: f32,
}

/// Exact shaping result for a text block, used identically by layout, lint, and SVG renderers.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ShapedText {
  pub style: TextStyle,
  pub lines: Vec<ShapedLine>,
  pub max_line_width: f32,
  pub total_height: f32,
}

impl ShapedText {
  /// Returns `true` if every laid-out line fits inside `max_width` (with 0.5px float tolerance).
  #[cfg(test)]
  #[must_use]
  pub fn fits_width(&self, max_width: f32) -> bool {
    self.max_line_width <= max_width + 0.5
  }

  /// Returns positive horizontal overflow in pixels (`0.0` when fitting).
  #[cfg(test)]
  #[must_use]
  pub fn overflow_px(&self, max_width: f32) -> f32 {
    (self.max_line_width - max_width).max(0.0)
  }

  /// Emits pure standard SVG `<text>`/`<tspan>` markup (never `<foreignObject>`).
  ///
  /// Each line is positioned at `(line_x, top_y + line.baseline_y)` using
  /// `text-anchor="start"` with alignment pre-computed from `box_width` and
  /// `line.width`, guaranteeing exact consistency across `BrowserClean` and `UsvgExact`.
  #[must_use]
  pub fn render_svg_text(
    &self,
    x: f32,
    top_y: f32,
    box_width: f32,
    align: TextAlign,
    fill: &str,
    mode: TextRenderMode,
  ) -> String {
    let mut out = String::new();
    let weight = self.style.weight.as_u16();
    let size = self.style.font_size;

    for line in &self.lines {
      if line.runs.is_empty() {
        continue;
      }
      let line_x = match align {
        TextAlign::Left => x,
        TextAlign::Center => x + (box_width - line.width) * 0.5,
        TextAlign::Right => x + (box_width - line.width),
      };
      let baseline_y = top_y + line.baseline_y;

      out.push_str(&format!(
        r#"<text x="{line_x:.2}" y="{baseline_y:.2}" font-size="{size:.1}" font-weight="{weight}" fill="{fill}" text-anchor="start" xml:space="preserve">"#,
      ));

      let has_scripts = line.runs.iter().any(|r| r.script != ScriptStyle::Normal);
      let sub_size = script_font_size(size);

      for run in &line.runs {
        let family_stack = font_family_stack(&run.family, run.is_mono, mode);
        let escaped = xml_escape(&run.text);
        if !has_scripts {
          match mode {
            TextRenderMode::BrowserClean => {
              out.push_str(&format!(
                r#"<tspan font-family="{family_stack}">{escaped}</tspan>"#,
              ));
            }
            TextRenderMode::UsvgExact => {
              let run_x = line_x + run.start_x;
              out.push_str(&format!(
                r#"<tspan x="{run_x:.2}" font-family="{family_stack}">{escaped}</tspan>"#,
              ));
            }
          }
          continue;
        }

        let run_y = match run.script {
          ScriptStyle::Normal => baseline_y,
          ScriptStyle::Sup => baseline_y + size * SUP_BASELINE_SHIFT_RATIO,
          ScriptStyle::Sub => baseline_y + size * SUB_BASELINE_SHIFT_RATIO,
        };
        let x_attr = match mode {
          TextRenderMode::BrowserClean => String::new(),
          TextRenderMode::UsvgExact => format!(r#" x="{:.2}""#, line_x + run.start_x),
        };
        match run.script.as_svg_attr() {
          Some(script_attr) => {
            out.push_str(&format!(
              r#"<tspan{x_attr} y="{run_y:.2}" font-size="{sub_size:.1}" data-script="{script_attr}" font-family="{family_stack}">{escaped}</tspan>"#,
            ));
          }
          None => {
            out.push_str(&format!(
              r#"<tspan{x_attr} y="{run_y:.2}" font-family="{family_stack}">{escaped}</tspan>"#,
            ));
          }
        }
      }

      out.push_str("</text>\n");
    }

    out
  }
}

/// Stateful `cosmic-text` text measurement and shaping engine.
pub(crate) struct TextEngine {
  font_system: FontSystem,
  face_family_map: HashMap<fontdb::ID, String>,
  sans_latin_family: String,
  mono_family: String,
  glyph_cache: HashMap<(bool, char), bool>,
}

impl TextEngine {
  /// Builds a deterministic `TextEngine` from the provided [`FontBundle`].
  ///
  /// Does not scan host OS fonts, ensuring deterministic pixel metrics across
  /// macOS, Linux, Windows, and `wasm32`.
  #[must_use]
  pub fn from_bundle(bundle: &FontBundle) -> Self {
    let mut db = fontdb::Database::new();
    bundle.load_into_fontdb(&mut db);

    let mut face_family_map = HashMap::new();
    let mut sans_latin_family = String::new();
    let mut mono_family = String::new();
    let mut first_family = String::new();

    for face in db.faces() {
      let primary = face
        .families
        .first()
        .map(|(name, _)| name.clone())
        .unwrap_or_default();
      if first_family.is_empty() && !primary.is_empty() {
        first_family = primary.clone();
      }
      face_family_map.insert(face.id, primary.clone());

      if let Some(pref_sans) = bundle.primary_sans()
        && primary.eq_ignore_ascii_case(pref_sans)
      {
        sans_latin_family = primary.clone();
      } else if primary == FONT_SANS_LATIN && sans_latin_family.is_empty() {
        sans_latin_family = primary.clone();
      }

      if let Some(pref_mono) = bundle.primary_mono()
        && primary.eq_ignore_ascii_case(pref_mono)
      {
        mono_family = primary;
      } else if primary.contains(FONT_MONO) && mono_family.is_empty() {
        mono_family = primary;
      }
    }

    if sans_latin_family.is_empty() {
      sans_latin_family = if first_family.is_empty() {
        FONT_SANS_LATIN.to_owned()
      } else {
        first_family
      };
    }
    if mono_family.is_empty() {
      mono_family = FONT_MONO.to_owned();
    }

    let font_system = FontSystem::new_with_locale_and_db("zh-CN".to_owned(), db);
    Self {
      font_system,
      face_family_map,
      sans_latin_family,
      mono_family,
      glyph_cache: HashMap::new(),
    }
  }

  /// Builds a `TextEngine` preloaded with the bundled SIL OFL 1.1 fonts.
  #[cfg(all(test, feature = "bundled-fonts"))]
  #[must_use]
  pub fn bundled() -> Self {
    Self::from_bundle(&FontBundle::bundled())
  }

  /// Shapes and wraps `text` within an optional `max_width` (in px).
  ///
  /// Pass `max_width: None` to measure natural single-line width (honoring explicit `\n`).
  pub fn shape(&mut self, text: &str, style: TextStyle, max_width: Option<f32>) -> ShapedText {
    if text.is_empty() {
      return ShapedText {
        style,
        lines: Vec::new(),
        max_line_width: 0.0,
        total_height: 0.0,
      };
    }

    let mut buffer = Buffer::new(
      &mut self.font_system,
      Metrics::new(style.font_size, style.line_height),
    );
    buffer.set_wrap(if max_width.is_some() {
      Wrap::WordOrGlyph
    } else {
      Wrap::None
    });
    buffer.set_size(max_width, None);

    let default_family = if style.mono {
      Family::Name(&self.mono_family)
    } else {
      Family::Name(&self.sans_latin_family)
    };
    let default_attrs = Attrs::new()
      .family(default_family)
      .weight(Weight(style.weight.as_u16()))
      .metadata(ScriptStyle::Normal.encode_meta(style.mono));

    let has_inline_markup = !style.mono
      && style.parse_backticks
      && (text.contains('`') || text.contains("^{") || text.contains("_{"));

    if has_inline_markup {
      let segments = parse_inline_spans(text);
      let mono_attrs = Attrs::new()
        .family(Family::Name(&self.mono_family))
        .weight(Weight(FontWeight::Regular.as_u16()))
        .metadata(ScriptStyle::Normal.encode_meta(true));
      let script_metrics = Metrics::new(script_font_size(style.font_size), style.line_height);
      let sup_attrs = Attrs::new()
        .family(default_family)
        .weight(Weight(style.weight.as_u16()))
        .metrics(script_metrics)
        .metadata(ScriptStyle::Sup.encode_meta(false));
      let sub_attrs = Attrs::new()
        .family(default_family)
        .weight(Weight(style.weight.as_u16()))
        .metrics(script_metrics)
        .metadata(ScriptStyle::Sub.encode_meta(false));

      let rich_spans: Vec<(&str, Attrs<'_>)> = segments
        .iter()
        .map(|seg| {
          let attrs = if seg.is_mono {
            mono_attrs.clone()
          } else {
            match seg.script {
              ScriptStyle::Normal => default_attrs.clone(),
              ScriptStyle::Sup => sup_attrs.clone(),
              ScriptStyle::Sub => sub_attrs.clone(),
            }
          };
          (seg.text.as_ref(), attrs)
        })
        .collect();
      buffer.set_rich_text(rich_spans, &default_attrs, Shaping::Advanced, None);
    } else {
      buffer.set_text(text, &default_attrs, Shaping::Advanced, None);
    }

    buffer.shape_until_scroll(&mut self.font_system, false);

    let mut lines = Vec::new();
    let mut max_line_width = 0.0_f32;
    let mut total_height = 0.0_f32;

    for run in buffer.layout_runs() {
      let mut runs: Vec<FontRun> = Vec::new();
      let mut cur_fam: Option<String> = None;
      let mut cur_script = ScriptStyle::Normal;
      let mut cur_is_mono = style.mono;
      let mut cur_start: usize = 0;
      let mut cur_end: usize = 0;
      let mut cur_x: f32 = 0.0;

      for g in run.glyphs.iter() {
        let g_fam = self
          .face_family_map
          .get(&g.font_id)
          .cloned()
          .unwrap_or_else(|| self.sans_latin_family.clone());
        let (g_script, g_meta_mono) = ScriptStyle::decode_meta(g.metadata);
        let g_is_mono = g_meta_mono || g_fam == self.mono_family || g_fam.contains("Mono");

        match &cur_fam {
          Some(f)
            if *f == g_fam
              && cur_script == g_script
              && cur_is_mono == g_is_mono
              && g.start >= cur_start =>
          {
            cur_end = cur_end.max(g.end);
          }
          Some(f) => {
            push_font_run(
              &mut runs,
              run.text,
              f,
              cur_start,
              cur_end,
              cur_x,
              cur_is_mono,
              cur_script,
            );
            cur_fam = Some(g_fam);
            cur_script = g_script;
            cur_is_mono = g_is_mono;
            cur_start = g.start;
            cur_end = g.end;
            cur_x = g.x;
          }
          None => {
            cur_fam = Some(g_fam);
            cur_script = g_script;
            cur_is_mono = g_is_mono;
            cur_start = g.start;
            cur_end = g.end;
            cur_x = g.x;
          }
        }
      }

      if let Some(f) = cur_fam {
        push_font_run(
          &mut runs,
          run.text,
          &f,
          cur_start,
          cur_end,
          cur_x,
          cur_is_mono,
          cur_script,
        );
      }

      let full_text: String = runs.iter().map(|r| r.text.as_str()).collect();
      max_line_width = max_line_width.max(run.line_w);
      total_height = total_height.max(run.line_top + run.line_height);
      lines.push(ShapedLine {
        text: full_text,
        runs,
        width: run.line_w,
        baseline_y: run.line_y,
        top_y: run.line_top,
        line_height: run.line_height,
      });
    }

    ShapedText {
      style,
      lines,
      max_line_width,
      total_height,
    }
  }

  /// Shapes and wraps `text` like [`Self::shape`], then balances multi-line
  /// paragraphs with short orphan last lines (e.g. CJK widow breaks like
  /// `"15/16 骨\n干提点"`) without increasing line count or breaking explicit `\n`.
  ///
  /// Intended for centered titles/subtitles inside diagram cards and pills.
  pub fn shape_balanced(
    &mut self,
    text: &str,
    style: TextStyle,
    max_width: Option<f32>,
  ) -> ShapedText {
    let Some(limit) = max_width else {
      return self.shape(text, style, None);
    };
    if text.is_empty() || limit <= 1.0 {
      return self.shape(text, style, Some(limit));
    }

    // Balance each explicit `\n` paragraph independently so one short paragraph
    // never distorts wrapping in another paragraph.
    if text.contains('\n') {
      let mut all_lines: Vec<ShapedLine> = Vec::new();
      let mut max_line_width = 0.0_f32;
      let mut y_offset = 0.0_f32;

      for para in text.split('\n') {
        if para.is_empty() {
          y_offset += style.line_height;
          continue;
        }
        let shaped = self.shape_balanced_paragraph(para, style, limit);
        max_line_width = max_line_width.max(shaped.max_line_width);
        let para_h = shaped.total_height;
        for mut line in shaped.lines {
          line.baseline_y += y_offset;
          line.top_y += y_offset;
          all_lines.push(line);
        }
        y_offset += para_h;
      }

      return ShapedText {
        style,
        lines: all_lines,
        max_line_width,
        total_height: y_offset,
      };
    }

    self.shape_balanced_paragraph(text, style, limit)
  }

  fn shape_balanced_paragraph(
    &mut self,
    para: &str,
    style: TextStyle,
    max_width: f32,
  ) -> ShapedText {
    let base = self.shape(para, style, Some(max_width));
    let base_n = base.lines.len();
    if base_n <= 1 || base.max_line_width <= 1.0 {
      return base;
    }

    let last_w = base.lines.last().map_or(0.0, |l| l.width);
    // Only rebalance when the final line is noticeably short (< 55% of widest line)
    // or starts with a leading punctuation mark.
    if last_w >= base.max_line_width * 0.55 && !has_leading_forbidden_punct(&base) {
      return base;
    }

    let sum_w: f32 = base.lines.iter().map(|l| l.width).sum();
    let mut lo = (sum_w / (base_n as f32) * 0.88).max(base.max_line_width * 0.42);
    let mut hi = base.max_line_width;
    let mut best = base;
    let mut best_score = balance_score(&best);

    for _ in 0..5 {
      if hi - lo < 4.0 {
        break;
      }
      let mid = (lo + hi) * 0.5;
      let cand = self.shape(para, style, Some(mid));
      if cand.lines.len() == base_n && cand.max_line_width <= max_width + 0.1 {
        let score = balance_score(&cand);
        if score < best_score {
          best = cand;
          best_score = score;
        }
        hi = mid;
      } else {
        lo = mid;
      }
    }

    best
  }

  /// Convenience helper measuring single-line natural width & height (`max_width = None`).
  pub fn measure_natural(&mut self, text: &str, style: TextStyle) -> (f32, f32) {
    let shaped = self.shape(text, style, None);
    (shaped.max_line_width, shaped.total_height)
  }

  /// Returns distinct visible characters in `text` that resolve to `.notdef`
  /// (`glyph_id == 0`) across the loaded [`FontBundle`], preserving first-seen order.
  ///
  /// Splits inline `` `code` `` spans identically to [`Self::shape`] and caches
  /// per-`(is_mono, char)` support so repeated checks across large diagrams are O(n).
  pub fn find_missing_glyphs(&mut self, text: &str) -> Vec<char> {
    if text.is_empty() || self.face_family_map.is_empty() {
      return Vec::new();
    }

    let spans = if text.contains('`') || text.contains("^{") || text.contains("_{") {
      parse_inline_spans(text)
    } else {
      vec![StyledSpan {
        text: Cow::Borrowed(text),
        is_mono: false,
        script: ScriptStyle::Normal,
      }]
    };

    let mut unknown_sans: Vec<char> = Vec::new();
    let mut unknown_mono: Vec<char> = Vec::new();

    for span in &spans {
      for ch in span.text.chars() {
        if is_ignorable_glyph_char(ch) {
          continue;
        }
        if !self.glyph_cache.contains_key(&(span.is_mono, ch)) {
          let bucket = if span.is_mono {
            &mut unknown_mono
          } else {
            &mut unknown_sans
          };
          if !bucket.contains(&ch) {
            bucket.push(ch);
          }
        }
      }
    }

    if !unknown_sans.is_empty() {
      self.probe_glyph_support(&unknown_sans, false);
    }
    if !unknown_mono.is_empty() {
      self.probe_glyph_support(&unknown_mono, true);
    }

    let mut missing = Vec::new();
    for span in &spans {
      for ch in span.text.chars() {
        if is_ignorable_glyph_char(ch) {
          continue;
        }
        if self.glyph_cache.get(&(span.is_mono, ch)) == Some(&false) && !missing.contains(&ch) {
          missing.push(ch);
        }
      }
    }
    missing
  }

  fn probe_glyph_support(&mut self, chars: &[char], is_mono: bool) {
    let mut probe = String::with_capacity(chars.len() * 5);
    for (idx, &ch) in chars.iter().enumerate() {
      if idx > 0 {
        probe.push(' ');
      }
      probe.push(ch);
    }

    let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(14.0, 20.0));
    buffer.set_wrap(Wrap::None);
    buffer.set_size(None, None);

    let family = if is_mono {
      Family::Name(&self.mono_family)
    } else {
      Family::Name(&self.sans_latin_family)
    };
    let attrs = Attrs::new()
      .family(family)
      .weight(Weight(FontWeight::Regular.as_u16()));
    buffer.set_text(&probe, &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(&mut self.font_system, false);

    // Default every probed character to unsupported until a non-zero glyph is observed.
    for &ch in chars {
      self.glyph_cache.insert((is_mono, ch), false);
    }

    for run in buffer.layout_runs() {
      for g in run.glyphs.iter() {
        if g.glyph_id == 0 {
          continue;
        }
        if let Some(slice) = run.text.get(g.start..g.end) {
          for ch in slice.chars() {
            if !is_ignorable_glyph_char(ch) {
              self.glyph_cache.insert((is_mono, ch), true);
            }
          }
        }
      }
    }
  }
}

fn has_leading_forbidden_punct(shaped: &ShapedText) -> bool {
  shaped.lines.iter().skip(1).any(|line| {
    line.text.trim_start().starts_with([
      '·', '，', '。', '、', '；', '：', '）', '】', '》', '」', '』', '！', '？', ')', ']', ',',
      '.', ';', ':',
    ])
  })
}

/// Lower score is better: strongly avoids leading forbidden punctuation on wrapped lines,
/// then minimizes width spread (`max_line_width - min_line_width`) across lines.
fn balance_score(shaped: &ShapedText) -> (u8, i32) {
  let punct_penalty = u8::from(has_leading_forbidden_punct(shaped));
  let min_w = shaped
    .lines
    .iter()
    .map(|l| l.width)
    .fold(f32::INFINITY, f32::min);
  let spread = if min_w.is_finite() {
    ((shaped.max_line_width - min_w).max(0.0) * 10.0).round() as i32
  } else {
    0
  };
  (punct_penalty, spread)
}

fn is_ignorable_glyph_char(ch: char) -> bool {
  ch.is_control()
    || ch.is_whitespace()
    || matches!(
      ch,
      '\u{00AD}'
        | '\u{200B}'
        | '\u{200C}'
        | '\u{200D}'
        | '\u{2060}'
        | '\u{FE0E}'
        | '\u{FE0F}'
        | '\u{FEFF}'
    )
}

#[allow(clippy::too_many_arguments)]
fn push_font_run(
  out: &mut Vec<FontRun>,
  line_text: &str,
  family: &str,
  start: usize,
  end: usize,
  start_x: f32,
  is_mono: bool,
  script: ScriptStyle,
) {
  let Some(slice) = line_text.get(start..end) else {
    return;
  };
  let trimmed = slice.trim_end_matches(['\r', '\n']);
  if trimmed.is_empty() {
    return;
  }
  out.push(FontRun {
    family: family.to_owned(),
    text: trimmed.to_owned(),
    start_x,
    is_mono,
    script,
  });
}

/// Inline text span supporting backtick monospace (`` `code` ``) and
/// curly-braced superscript/subscript (`^{sup}` / `_{sub}`) formatting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StyledSpan<'a> {
  pub text: Cow<'a, str>,
  pub is_mono: bool,
  pub script: ScriptStyle,
}

fn push_plain_styled<'a>(out: &mut Vec<StyledSpan<'a>>, slice: &'a str) {
  if slice.is_empty() {
    return;
  }
  if let Some(last) = out.last_mut()
    && !last.is_mono
    && last.script == ScriptStyle::Normal
  {
    last.text.to_mut().push_str(slice);
    return;
  }
  out.push(StyledSpan {
    text: Cow::Borrowed(slice),
    is_mono: false,
    script: ScriptStyle::Normal,
  });
}

/// Splits text into inline monospace (`` `...` ``), superscript (`^{...}`),
/// subscript (`_{...}`), and plain segments.
///
/// Design invariants:
/// - Backtick spans keep `^{...}` / `_{...}` strictly literal (code mode).
/// - Bare `^` / `_` without `{...}` (e.g. `order_svc`, `v1^2`) stay literal.
/// - `\^{` and `\_{` escape literal `^{` / `_{`; other backslashes remain untouched.
/// - Empty `^{}` / `_{}`, unclosed braces, or braces crossing `\n` / `` ` `` stay literal.
#[must_use]
pub(crate) fn parse_inline_spans(input: &str) -> Vec<StyledSpan<'_>> {
  let mut spans = Vec::new();
  let bytes = input.as_bytes();
  let len = bytes.len();
  let mut i = 0usize;
  let mut plain_start = 0usize;

  while i < len {
    // Escaped literal `\^{` or `\_{` (preserves all other backslashes such as `\d` or `C:\`).
    if bytes[i] == b'\\'
      && i + 2 < len
      && (bytes[i + 1] == b'^' || bytes[i + 1] == b'_')
      && bytes[i + 2] == b'{'
    {
      push_plain_styled(&mut spans, &input[plain_start..i]);
      push_plain_styled(&mut spans, &input[i + 1..i + 3]);
      i += 3;
      plain_start = i;
      continue;
    }

    // Inline monospace `` `code` `` (contents stay literal).
    if bytes[i] == b'`' {
      let after = &input[i + 1..];
      if let Some(close_rel) = after.find('`') {
        if close_rel == 0 {
          // Empty ``: keep literal inside plain text.
          i += 2;
          continue;
        }
        push_plain_styled(&mut spans, &input[plain_start..i]);
        spans.push(StyledSpan {
          text: Cow::Borrowed(&after[..close_rel]),
          is_mono: true,
          script: ScriptStyle::Normal,
        });
        i = i + 1 + close_rel + 1;
        plain_start = i;
        continue;
      }
      // Unclosed backtick: keep remainder literal.
      i += 1;
      continue;
    }

    // Curly-braced superscript `^{...}` or subscript `_{...}`.
    if (bytes[i] == b'^' || bytes[i] == b'_') && i + 1 < len && bytes[i + 1] == b'{' {
      let script = if bytes[i] == b'^' {
        ScriptStyle::Sup
      } else {
        ScriptStyle::Sub
      };
      let mut j = i + 2;
      while j < len && bytes[j] != b'}' && bytes[j] != b'\n' && bytes[j] != b'`' {
        j += 1;
      }
      if j < len && bytes[j] == b'}' && j > i + 2 {
        push_plain_styled(&mut spans, &input[plain_start..i]);
        spans.push(StyledSpan {
          text: Cow::Borrowed(&input[i + 2..j]),
          is_mono: false,
          script,
        });
        i = j + 1;
        plain_start = i;
        continue;
      }
      i += 2;
      continue;
    }

    i += 1;
  }

  push_plain_styled(&mut spans, &input[plain_start..]);
  spans
}

/// Inline text span parsed from markdown-style backticks (`` `code` ``).
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InlineSpan<'a> {
  pub text: &'a str,
  pub is_mono: bool,
}

/// Splits text into alternating plain and inline-monospace segments delimited by `` `...` ``.
///
/// Unmatched stray backticks or empty `` `` `` pairs are kept as plain text.
#[cfg(test)]
#[must_use]
pub(crate) fn parse_inline_code_spans(input: &str) -> Vec<InlineSpan<'_>> {
  let mut spans = Vec::new();
  let mut rest = input;

  while let Some(open_idx) = rest.find('`') {
    let after_open = &rest[open_idx + 1..];
    if let Some(close_rel) = after_open.find('`') {
      if close_rel == 0 {
        // Empty ``: emit literally as plain text.
        if open_idx + 2 > 0 {
          spans.push(InlineSpan {
            text: &rest[..open_idx + 2],
            is_mono: false,
          });
        }
        rest = &rest[open_idx + 2..];
        continue;
      }
      if open_idx > 0 {
        spans.push(InlineSpan {
          text: &rest[..open_idx],
          is_mono: false,
        });
      }
      spans.push(InlineSpan {
        text: &after_open[..close_rel],
        is_mono: true,
      });
      rest = &after_open[close_rel + 1..];
    } else {
      // Unclosed backtick: keep remaining slice literal.
      spans.push(InlineSpan {
        text: rest,
        is_mono: false,
      });
      rest = "";
      break;
    }
  }

  if !rest.is_empty() {
    spans.push(InlineSpan {
      text: rest,
      is_mono: false,
    });
  }

  spans
}

fn font_family_stack(family: &str, is_mono: bool, mode: TextRenderMode) -> String {
  match mode {
    TextRenderMode::UsvgExact => format!("'{family}'"),
    TextRenderMode::BrowserClean => {
      if is_mono {
        format!("'{family}', 'SFMono-Regular', Menlo, Consolas, monospace")
      } else if family.contains("Noto Sans") {
        format!("'{family}', 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif")
      } else {
        format!("'{family}', -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif")
      }
    }
  }
}

/// Metadata + raw bytes for a dynamically loaded external font file (used by Studio
/// `@font-face` synchronization so WebView matches `cosmic-text` / `resvg`).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub struct CustomFontFace {
  pub family: String,
  pub weight: u16,
  pub format: &'static str,
  pub mime: &'static str,
  pub bytes: Vec<u8>,
}

/// Inspects all `.ttf` and `.otf` font files under `dir` and extracts their resolved
/// family name, weight, CSS format/MIME metadata, and raw bytes.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_custom_font_faces(dir: &Path) -> Result<Vec<CustomFontFace>, FontLoadError> {
  let meta = fs::metadata(dir).map_err(|source| FontLoadError::Io {
    path: dir.to_path_buf(),
    source,
  })?;
  if !meta.is_dir() {
    return Err(FontLoadError::NotADirectory(dir.to_path_buf()));
  }

  let mut font_files = Vec::new();
  collect_font_files(dir, 0, &mut font_files)?;
  font_files.sort_by(|a, b| {
    let a_key = a.to_string_lossy().to_ascii_lowercase();
    let b_key = b.to_string_lossy().to_ascii_lowercase();
    a_key.cmp(&b_key).then_with(|| a.cmp(b))
  });

  if font_files.is_empty() {
    return Err(FontLoadError::NoFontsFound(dir.to_path_buf()));
  }

  let mut faces = Vec::new();
  for file in font_files {
    let ext = file
      .extension()
      .and_then(|e| e.to_str())
      .map(str::to_ascii_lowercase);
    let Some((format, mime)) = (match ext.as_deref() {
      Some("ttf") => Some(("truetype", "font/ttf")),
      Some("otf") => Some(("opentype", "font/otf")),
      _ => None,
    }) else {
      continue;
    };
    let bytes = fs::read(&file).map_err(|source| FontLoadError::Io {
      path: file.clone(),
      source,
    })?;
    if bytes.is_empty() {
      continue;
    }
    let mut probe = fontdb::Database::new();
    probe.load_font_data(bytes.clone());
    if let Some(info) = probe.faces().next() {
      let family = info
        .families
        .first()
        .map(|(name, _)| name.clone())
        .unwrap_or_default();
      if !family.is_empty() {
        faces.push(CustomFontFace {
          family,
          weight: info.weight.0,
          format,
          mime,
          bytes,
        });
      }
    }
  }
  Ok(faces)
}

#[cfg(not(target_arch = "wasm32"))]
const MAX_FONT_DIR_DEPTH: usize = 4;

#[cfg(not(target_arch = "wasm32"))]
fn collect_font_files(
  dir: &Path,
  depth: usize,
  out: &mut Vec<PathBuf>,
) -> Result<(), FontLoadError> {
  if depth > MAX_FONT_DIR_DEPTH {
    return Ok(());
  }
  let entries = fs::read_dir(dir).map_err(|source| FontLoadError::Io {
    path: dir.to_path_buf(),
    source,
  })?;
  for entry_res in entries {
    let entry = entry_res.map_err(|source| FontLoadError::Io {
      path: dir.to_path_buf(),
      source,
    })?;
    let path = entry.path();
    let is_hidden = path
      .file_name()
      .and_then(|n| n.to_str())
      .is_some_and(|n| n.starts_with('.'));
    if is_hidden {
      continue;
    }
    let meta = fs::metadata(&path).map_err(|source| FontLoadError::Io {
      path: path.clone(),
      source,
    })?;
    if meta.is_dir() {
      collect_font_files(&path, depth + 1, out)?;
    } else if meta.is_file() && is_supported_font_file(&path) {
      out.push(path);
    }
  }
  Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn is_supported_font_file(path: &Path) -> bool {
  path
    .extension()
    .and_then(|ext| ext.to_str())
    .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc"))
}

/// Escapes XML special characters for safe SVG text and attribute interpolation.
#[must_use]
pub(crate) fn xml_escape(s: &str) -> String {
  let mut out = String::with_capacity(s.len());
  for ch in s.chars() {
    match ch {
      '&' => out.push_str("&amp;"),
      '<' => out.push_str("&lt;"),
      '>' => out.push_str("&gt;"),
      '"' => out.push_str("&quot;"),
      '\'' => out.push_str("&#39;"),
      _ => out.push(ch),
    }
  }
  out
}

#[cfg(all(test, feature = "bundled-fonts"))]
mod tests {
  use super::*;

  #[test]
  fn inline_code_span_parser_handles_paired_and_unmatched_backticks() {
    let spans = parse_inline_code_spans("`specdraw` + MCP `validate`");
    assert_eq!(
      spans,
      vec![
        InlineSpan {
          text: "specdraw",
          is_mono: true
        },
        InlineSpan {
          text: " + MCP ",
          is_mono: false
        },
        InlineSpan {
          text: "validate",
          is_mono: true
        },
      ]
    );

    let unclosed = parse_inline_code_spans("plain `unclosed");
    assert_eq!(
      unclosed,
      vec![InlineSpan {
        text: "plain `unclosed",
        is_mono: false
      }]
    );
  }

  #[test]
  fn shapes_mixed_cjk_latin_and_inline_mono_into_separate_font_runs() {
    let mut engine = TextEngine::bundled();
    let style = TextStyle::sans(14.0, 20.0, FontWeight::Bold);
    let shaped = engine.shape("`specdraw` 核心引擎 (v0.1)", style, Some(400.0));

    assert_eq!(shaped.lines.len(), 1);
    let line = &shaped.lines[0];
    assert!(line.width > 120.0 && line.width < 320.0);

    let families: Vec<&str> = line.runs.iter().map(|r| r.family.as_str()).collect();
    assert!(
      families.iter().any(|f| f.contains("JetBrains Mono")),
      "expected JetBrains Mono run, got {families:?}"
    );
    assert!(
      families.iter().any(|f| f.contains("Noto Sans SC")),
      "expected Noto Sans SC run, got {families:?}"
    );
    assert!(
      families.contains(&"Inter"),
      "expected Inter run, got {families:?}"
    );

    let browser_svg = shaped.render_svg_text(
      16.0,
      24.0,
      300.0,
      TextAlign::Center,
      "#0F172A",
      TextRenderMode::BrowserClean,
    );
    assert!(!browser_svg.contains("foreignObject"));
    assert!(browser_svg.contains("xml:space=\"preserve\""));
    assert!(browser_svg.contains("JetBrains Mono"));
    assert!(!browser_svg.contains("<tspan x="));

    let usvg_svg = shaped.render_svg_text(
      16.0,
      24.0,
      300.0,
      TextAlign::Center,
      "#0F172A",
      TextRenderMode::UsvgExact,
    );
    assert!(usvg_svg.contains("<tspan x="));
    assert!(usvg_svg.contains("font-family=\"'Noto Sans SC'\""));
  }

  #[test]
  fn wraps_multiline_cjk_and_detects_overflow() {
    let mut engine = TextEngine::bundled();
    let style = TextStyle::sans(13.0, 19.0, FontWeight::Regular);
    let text = "基于 Dioxus 0.7 的 Desktop 工作台，支持 500+ 节点流畅缩放与 YAML 双向同步";

    let wrapped = engine.shape(text, style, Some(200.0));
    assert!(
      wrapped.lines.len() >= 2,
      "expected multiline wrap, got {} lines",
      wrapped.lines.len()
    );
    assert!(wrapped.fits_width(200.0));
    assert_eq!(wrapped.overflow_px(200.0), 0.0);

    // Unwrapped natural measurement overflows a narrow box.
    let natural = engine.shape(text, style, None);
    assert_eq!(natural.lines.len(), 1);
    assert!(!natural.fits_width(200.0));
    assert!(natural.overflow_px(200.0) > 100.0);
  }

  #[test]
  fn xml_escapes_special_characters_safely() {
    let mut engine = TextEngine::bundled();
    let style = TextStyle::sans(12.0, 17.0, FontWeight::Regular);
    let shaped = engine.shape("P99 < 45ms & QPS > 10k", style, None);
    let svg = shaped.render_svg_text(
      0.0,
      0.0,
      200.0,
      TextAlign::Left,
      "#000000",
      TextRenderMode::BrowserClean,
    );
    assert!(svg.contains("&lt;"));
    assert!(svg.contains("&amp;"));
    assert!(svg.contains("&gt;"));
  }

  #[test]
  fn find_missing_glyphs_detects_tofu_and_probes_academic_symbols() {
    let mut engine = TextEngine::bundled();

    // U+1D40 ('ᵀ') is absent from bundled Inter / Noto Sans SC / JetBrains Mono.
    let missing = engine.find_missing_glyphs("3D 方向 `zᵀ` 损失");
    assert_eq!(missing, vec!['\u{1D40}']);

    // ASCII '^T' and common bundled Greek/math/CJK glyphs are fully supported.
    assert!(
      engine
        .find_missing_glyphs(
          "360°-JEPA `z^T` ± × ÷ ≤ ≥ ≈ ≠ → ↔ α β γ θ λ μ π σ φ ω Δ Σ Ω 中文 100%"
        )
        .is_empty()
    );

    // Probe bundled-font coverage across common academic math & Greek symbols.
    let verified_supported = [
      '°', '±', '×', '÷', '·', '≤', '≥', '≈', '≠', '∞', '√', '∑', '∏', '∫', '∂', '∇', '∈', '∉',
      '⊂', '⊆', '∪', '∩', '∀', '∃', '⊗', '⊕', '⊙', '→', '←', '↔', '⇒', '⇔', '↑', '↓', '¹', '²',
      '³', '⁰', '⁴', 'ⁿ', 'ⁱ', '₀', '₁', '₂', 'ℓ', 'ℝ', '𝔼', 'α', 'β', 'γ', 'δ', 'ε', 'θ', 'λ',
      'μ', 'π', 'ρ', 'σ', 'τ', 'φ', 'ψ', 'ω', 'Δ', 'Θ', 'Λ', 'Π', 'Σ', 'Φ', 'Ψ', 'Ω', '—', '…',
      '•', '✓', '✗',
    ];
    for ch in verified_supported {
      let plain = ch.to_string();
      assert!(
        engine.find_missing_glyphs(&plain).is_empty(),
        "expected bundled fonts to cover '{ch}' (U+{:04X})",
        ch as u32
      );
      let backticked = format!("`{ch}`");
      assert!(
        engine.find_missing_glyphs(&backticked).is_empty(),
        "expected bundled fonts to cover backticked '{ch}' (U+{:04X})",
        ch as u32
      );
    }
    for ch in ['\u{1D40}', '\u{2112}'] {
      let s = ch.to_string();
      assert_eq!(engine.find_missing_glyphs(&s), vec![ch]);
    }
  }

  #[test]
  fn shape_balanced_eliminates_cjk_orphan_widows_and_preserves_explicit_newlines() {
    let mut engine = TextEngine::bundled();
    let style = TextStyle::sans(11.0, 15.0, FontWeight::Regular);
    let subtitle =
      "恒定 335.81 GFLOPs 零增量 · 15/16 骨干提点\n旋转 mIoU +17.81 · 极区语义保持 >10×";

    let raw = engine.shape(subtitle, style, Some(200.0));
    let balanced = engine.shape_balanced(subtitle, style, Some(200.0));

    // Must preserve exact total line count and stay within max_width.
    assert_eq!(balanced.lines.len(), raw.lines.len());
    assert!(balanced.fits_width(200.0));
    assert!(balanced.max_line_width <= raw.max_line_width + 0.5);

    // Every wrapped orphan line should be substantially fuller than the raw widow break.
    let raw_min_w = raw
      .lines
      .iter()
      .map(|l| l.width)
      .fold(f32::INFINITY, f32::min);
    let bal_min_w = balanced
      .lines
      .iter()
      .map(|l| l.width)
      .fold(f32::INFINITY, f32::min);
    assert!(
      bal_min_w > raw_min_w * 1.8,
      "expected balanced min line width ({bal_min_w:.1}px) to substantially beat raw orphan ({raw_min_w:.1}px); lines={:?}",
      balanced.lines.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
    // Must not split "骨干提点" into "骨" / "干提点".
    assert!(
      !balanced.lines.iter().any(|l| l.text.trim() == "干提点"),
      "must not leave orphan '干提点': {:?}",
      balanced.lines.iter().map(|l| &l.text).collect::<Vec<_>>()
    );

    // Single-line text is untouched by shape_balanced.
    let single = "短标题";
    assert_eq!(
      engine.shape_balanced(single, style, Some(200.0)),
      engine.shape(single, style, Some(200.0))
    );
  }

  #[test]
  fn inline_span_parser_handles_sup_sub_backticks_escapes_and_snake_case() {
    let spans = parse_inline_spans("Attention(Q,K,V) = softmax(QK^{T}/√d_{k})V");
    assert_eq!(
      spans,
      vec![
        StyledSpan {
          text: Cow::Borrowed("Attention(Q,K,V) = softmax(QK"),
          is_mono: false,
          script: ScriptStyle::Normal,
        },
        StyledSpan {
          text: Cow::Borrowed("T"),
          is_mono: false,
          script: ScriptStyle::Sup,
        },
        StyledSpan {
          text: Cow::Borrowed("/√d"),
          is_mono: false,
          script: ScriptStyle::Normal,
        },
        StyledSpan {
          text: Cow::Borrowed("k"),
          is_mono: false,
          script: ScriptStyle::Sub,
        },
        StyledSpan {
          text: Cow::Borrowed(")V"),
          is_mono: false,
          script: ScriptStyle::Normal,
        },
      ]
    );

    // Backtick code spans keep ^{...} / _{...} strictly literal, while prose outside parses scripts.
    let mixed = parse_inline_spans("fn `x^{2}_a` + y_{i,j}^{2}");
    assert_eq!(
      mixed,
      vec![
        StyledSpan {
          text: Cow::Borrowed("fn "),
          is_mono: false,
          script: ScriptStyle::Normal,
        },
        StyledSpan {
          text: Cow::Borrowed("x^{2}_a"),
          is_mono: true,
          script: ScriptStyle::Normal,
        },
        StyledSpan {
          text: Cow::Borrowed(" + y"),
          is_mono: false,
          script: ScriptStyle::Normal,
        },
        StyledSpan {
          text: Cow::Borrowed("i,j"),
          is_mono: false,
          script: ScriptStyle::Sub,
        },
        StyledSpan {
          text: Cow::Borrowed("2"),
          is_mono: false,
          script: ScriptStyle::Sup,
        },
      ]
    );

    // Escapes `\^{` / `\_{` emit literal syntax; unrelated backslashes stay untouched.
    let escaped = parse_inline_spans(r"\^{T} + \_{k} + C:\Users\app + \d+");
    assert_eq!(
      escaped,
      vec![StyledSpan {
        text: Cow::Owned(r"^{T} + _{k} + C:\Users\app + \d+".to_owned()),
        is_mono: false,
        script: ScriptStyle::Normal,
      }]
    );

    // Snake_case identifiers, bare carets, empty scripts, unclosed, and cross-line stay literal.
    for literal in [
      "order_svc_v1 -> api_gw",
      "v1^2 / a_b",
      "empty ^{} and _{}",
      "unclosed ^{abc",
      "cross ^{a\nb}",
    ] {
      let out = parse_inline_spans(literal);
      assert_eq!(
        out,
        vec![StyledSpan {
          text: Cow::Borrowed(literal),
          is_mono: false,
          script: ScriptStyle::Normal,
        }],
        "expected literal preservation for {literal:?}"
      );
    }

    // CJK multi-byte boundaries inside superscript and subscript.
    let cjk = parse_inline_spans("模型^{增强}与_{基础}");
    assert_eq!(cjk.len(), 4);
    assert_eq!(cjk[1].text, "增强");
    assert_eq!(cjk[1].script, ScriptStyle::Sup);
    assert_eq!(cjk[3].text, "基础");
    assert_eq!(cjk[3].script, ScriptStyle::Sub);
  }

  #[test]
  fn shapes_inline_sup_and_sub_with_scaled_metrics_and_pure_svg_tspans() {
    let mut engine = TextEngine::bundled();
    let style = TextStyle::sans(14.0, 20.0, FontWeight::Bold);
    let formula = "QK^{T} / √d_{k}";
    let plain_equiv = "QKT / √dk";

    let shaped = engine.shape(formula, style, Some(400.0));
    let plain = engine.shape(plain_equiv, style, Some(400.0));

    assert_eq!(shaped.lines.len(), 1);
    let line = &shaped.lines[0];
    assert!(
      line.width < plain.lines[0].width,
      "scaled sup/sub width ({:.2}) must be narrower than full-size plain ({:.2})",
      line.width,
      plain.lines[0].width
    );
    assert!(
      line
        .runs
        .iter()
        .any(|r| r.script == ScriptStyle::Sup && r.text == "T"),
      "expected superscript run 'T', got {:?}",
      line.runs
    );
    assert!(
      line
        .runs
        .iter()
        .any(|r| r.script == ScriptStyle::Sub && r.text == "k"),
      "expected subscript run 'k', got {:?}",
      line.runs
    );

    let browser_svg = shaped.render_svg_text(
      20.0,
      30.0,
      300.0,
      TextAlign::Left,
      "#0F172A",
      TextRenderMode::BrowserClean,
    );
    assert!(!browser_svg.contains("foreignObject"));
    assert!(browser_svg.contains(r#"data-script="sup""#));
    assert!(browser_svg.contains(r#"data-script="sub""#));
    assert!(browser_svg.contains(r#"font-size="10.1""#));
    assert!(!browser_svg.contains("<tspan x="));

    let usvg_svg = shaped.render_svg_text(
      20.0,
      30.0,
      300.0,
      TextAlign::Left,
      "#0F172A",
      TextRenderMode::UsvgExact,
    );
    assert!(usvg_svg.contains("<tspan x="));
    assert!(usvg_svg.contains(r#"data-script="sup""#));
    assert!(usvg_svg.contains(r#"data-script="sub""#));

    // Monospace style keeps ^{...} / _{...} strictly literal (code/schema identifiers).
    let mono_shaped = engine.shape(
      "x^{2} + y_{i}",
      TextStyle::mono(12.0, 17.0, FontWeight::Regular),
      None,
    );
    assert!(
      mono_shaped.lines[0]
        .runs
        .iter()
        .all(|r| r.script == ScriptStyle::Normal)
    );
    assert_eq!(mono_shaped.lines[0].text, "x^{2} + y_{i}");
  }

  #[cfg(feature = "export-raster")]
  #[test]
  fn resvg_renders_superscript_above_and_subscript_below_baseline_without_overlap() {
    use std::sync::Arc;

    let bundle = FontBundle::bundled();
    let mut engine = TextEngine::from_bundle(&bundle);
    let style = TextStyle::sans(24.0, 34.0, FontWeight::Bold);

    let mut fontdb = resvg::usvg::fontdb::Database::new();
    for face in bundle.faces() {
      fontdb.load_font_data(face.as_ref().to_vec());
    }
    let fontdb = Arc::new(fontdb);

    let mut measure_run_centroids = |text: &str, mode: TextRenderMode| -> (f64, f64, usize) {
      let shaped = engine.shape(text, style, None);
      assert_eq!(shaped.lines.len(), 1);
      assert_eq!(shaped.lines[0].runs.len(), 2);
      let split_x = (20.0 + shaped.lines[0].runs[1].start_x).floor() as usize;

      let text_svg = shaped.render_svg_text(20.0, 30.0, 200.0, TextAlign::Left, "#000000", mode);
      let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="100" viewBox="0 0 160 100"><rect width="160" height="100" fill="#FFFFFF"/>{text_svg}</svg>"##
      );
      let opts = resvg::usvg::Options {
        fontdb: Arc::clone(&fontdb),
        ..Default::default()
      };
      let tree = resvg::usvg::Tree::from_str(&svg, &opts).expect("parse svg");
      let mut pixmap = resvg::tiny_skia::Pixmap::new(160, 100).expect("pixmap");
      resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
      );

      let data = pixmap.data();
      let mut last_ink = 0usize;
      for x in 0..160usize {
        for y in 0..100usize {
          let idx = (y * 160 + x) * 4;
          if data[idx] < 200 {
            last_ink = last_ink.max(x);
          }
        }
      }

      let centroid_y = |x_range: std::ops::Range<usize>| -> f64 {
        let mut sum_y = 0.0;
        let mut count = 0.0;
        for x in x_range {
          for y in 0..100usize {
            let idx = (y * 160 + x) * 4;
            let darkness = (255.0 - f64::from(data[idx])) / 255.0;
            if darkness > 0.1 {
              sum_y += (y as f64) * darkness;
              count += darkness;
            }
          }
        }
        assert!(
          count > 0.0,
          "expected visible ink pixels for {text:?} ({mode:?})"
        );
        sum_y / count
      };

      (centroid_y(0..split_x), centroid_y(split_x..160), last_ink)
    };

    let (usvg_sup_base, usvg_sup_y, usvg_sup_right) =
      measure_run_centroids("X^{T}", TextRenderMode::UsvgExact);
    let (browser_sup_base, browser_sup_y, browser_sup_right) =
      measure_run_centroids("X^{T}", TextRenderMode::BrowserClean);
    assert!(
      usvg_sup_y < usvg_sup_base - 4.0 && browser_sup_y < browser_sup_base - 4.0,
      "superscript 'T' must sit strictly above 'X': usvg=({usvg_sup_base:.2},{usvg_sup_y:.2}), browser=({browser_sup_base:.2},{browser_sup_y:.2})"
    );
    assert!(
      usvg_sup_right.abs_diff(browser_sup_right) <= 2,
      "UsvgExact ({usvg_sup_right}) and BrowserClean ({browser_sup_right}) right edges must match within 2px"
    );

    let (usvg_sub_base, usvg_sub_y, usvg_sub_right) =
      measure_run_centroids("X_{2}", TextRenderMode::UsvgExact);
    let (browser_sub_base, browser_sub_y, browser_sub_right) =
      measure_run_centroids("X_{2}", TextRenderMode::BrowserClean);
    assert!(
      usvg_sub_y > usvg_sub_base + 3.0 && browser_sub_y > browser_sub_base + 3.0,
      "subscript '2' must sit strictly below 'X': usvg=({usvg_sub_base:.2},{usvg_sub_y:.2}), browser=({browser_sub_base:.2},{browser_sub_y:.2})"
    );
    assert!(
      usvg_sub_right.abs_diff(browser_sub_right) <= 2,
      "UsvgExact ({usvg_sub_right}) and BrowserClean ({browser_sub_right}) right edges must match within 2px"
    );
  }

  #[cfg(not(target_arch = "wasm32"))]
  #[test]
  fn font_bundle_load_dir_resolves_missing_glyphs_red_to_green_and_fails_fast_on_bad_dirs() {
    let unique = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map(|d| d.as_nanos())
      .unwrap_or(0);
    let tmp_root = std::env::temp_dir().join(format!("specdraw-fontdir-{unique}"));
    let nested_dir = tmp_root.join("cjk");
    let empty_dir = tmp_root.join("empty");
    fs::create_dir_all(&nested_dir).expect("create temp font dirs");
    fs::create_dir_all(&empty_dir).expect("create empty dir");

    // 1. Fail-fast checks: non-existent path, non-directory file, and empty directory.
    let missing_path = tmp_root.join("does-not-exist");
    assert!(matches!(
      FontBundle::empty().with_dir(&missing_path),
      Err(FontLoadError::Io { .. })
    ));

    let dummy_file = tmp_root.join("notes.txt");
    fs::write(&dummy_file, b"not a font").expect("write dummy file");
    assert!(matches!(
      FontBundle::empty().with_dir(&dummy_file),
      Err(FontLoadError::NotADirectory(_))
    ));
    assert!(matches!(
      FontBundle::empty().with_dir(&empty_dir),
      Err(FontLoadError::NoFontsFound(_))
    ));

    // 2. Red -> Green MISSING_GLYPH verification:
    // Start with Latin-only Inter (no CJK), confirm CJK triggers missing glyphs (RED).
    let latin_only = FontBundle::empty().with_font(INTER_REGULAR);
    let mut red_engine = TextEngine::from_bundle(&latin_only);
    let missing_before = red_engine.find_missing_glyphs("架构图");
    assert_eq!(
      missing_before,
      vec!['架', '构', '图'],
      "Latin-only bundle must flag CJK characters as missing"
    );

    // Load Noto Sans SC from nested directory via FontBundle::with_dir, confirm GREEN!
    fs::write(
      nested_dir.join("NotoSansSC-Regular.otf"),
      NOTO_SANS_SC_REGULAR,
    )
    .expect("write CJK font");
    fs::write(
      tmp_root.join("JetBrainsMono-Regular.ttf"),
      JETBRAINS_MONO_REGULAR,
    )
    .expect("write mono font");
    // Hidden files and non-font files must be ignored cleanly.
    fs::write(tmp_root.join(".hidden.ttf"), b"ignored").expect("write hidden");

    let mut with_custom = FontBundle::empty().with_font(INTER_REGULAR);
    let loaded_count = with_custom.load_dir(&tmp_root).expect("load_dir succeeds");
    assert_eq!(loaded_count, 2);

    let mut green_engine = TextEngine::from_bundle(&with_custom);
    assert!(
      green_engine
        .find_missing_glyphs("架构图 `specdraw`")
        .is_empty(),
      "loading CJK + mono fonts via load_dir must eliminate missing glyphs"
    );
    let shaped = green_engine.shape(
      "架构图",
      TextStyle::sans(14.0, 20.0, FontWeight::Regular),
      None,
    );
    assert!(
      shaped.lines[0]
        .runs
        .iter()
        .any(|r| r.family.contains("Noto Sans SC")),
      "shaped run should resolve to dynamically loaded Noto Sans SC family"
    );

    // 3. Preferred primary sans family override works deterministically.
    let branded = FontBundle::bundled().with_sans_family("JetBrains Mono");
    let mut branded_engine = TextEngine::from_bundle(&branded);
    let shaped_brand = branded_engine.shape(
      "Hello",
      TextStyle::sans(14.0, 20.0, FontWeight::Regular),
      None,
    );
    assert_eq!(shaped_brand.lines[0].runs[0].family, "JetBrains Mono");

    let _ = fs::remove_dir_all(&tmp_root);
  }
}
