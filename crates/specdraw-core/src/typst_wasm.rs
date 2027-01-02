//! Zero-dependency Typst `wasm-minimal-protocol` plugin bridge (`--features typst-wasm`).
//!
//! Compile for Typst (`plugin("specdraw_typst.wasm")`) with:
//! ```sh
//! cargo rustc -p specdraw-core --no-default-features --features typst-wasm \
//!   --profile wasm-release --target wasm32-unknown-unknown --crate-type cdylib
//! ```
//!
//! Exposes strictly pure, deterministic functions following Typst's native
//! `typst_env` wire protocol (zero external crates, zero filesystem/network access):
//! - `render_svg(source, options_json) -> svg_bytes`
//! - `render_svg_with_fonts(source, options_json, font_pack) -> svg_bytes`
//! - `diff_svg(old_source, new_source, options_json) -> svg_bytes`
//! - `validate_json(source) -> report_json`
//!
//! Because Typst's WASM sandbox cannot read host OS fonts directly and Typst Universe
//! packages have a strict bundle-size budget, this module synthesizes a compact
//! clean-room metrics-only TrueType font set (~4 KiB total, 100% MIT, covering Latin,
//! Greek, math/arrows, monospace, and 40,000+ CJK/Kana/Hangul codepoints) for
//! out-of-the-box `cosmic-text` box sizing, while also allowing callers to pass real
//! `.ttf`/`.otf` bytes via `render_svg_with_fonts` for exact custom metrics.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Mutex, OnceLock};

use serde::Deserialize;

use crate::diagnostics::{Diagnostic, Severity, ValidationReport};
use crate::diff::{diff_documents, render_diff_svg};
use crate::import::{ImportFormat, ImportOptions, ImportTargetKind, import_source};
use crate::ir::{Document, ThemePreset, ThemeTokens, syntax_error_report};
use crate::render::{Engine, RenderTarget};
use crate::text::FontBundle;

const SYNTH_SANS_FAMILY: &str = "SpecDrawSans";
const SYNTH_MONO_FAMILY: &str = "SpecDrawMono";
const SYNTH_CJK_FAMILY: &str = "SpecDrawCJK";

const DEFAULT_TYPST_SANS_STACK: &str =
  "'Inter', 'Helvetica Neue', 'Arial', 'Liberation Sans', 'DejaVu Sans', sans-serif";
const DEFAULT_TYPST_MONO_STACK: &str =
  "'JetBrains Mono', 'DejaVu Sans Mono', 'SFMono-Regular', Menlo, Consolas, monospace";
const DEFAULT_TYPST_CJK_STACK: &str = "'Noto Sans SC', 'Noto Sans CJK SC', 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', 'Source Han Sans SC', sans-serif";

/// JSON options accepted by [`render_typst_svg`] and [`diff_typst_svg`].
#[derive(Debug, Default, Clone, Deserialize)]
pub struct TypstRenderOptions {
  /// Optional theme preset override (`"doc"` / empty keeps the document's theme).
  #[serde(default)]
  pub theme: Option<String>,
  /// Optional partial theme token overrides.
  #[serde(default)]
  pub tokens: Option<ThemeTokens>,
  /// When `true`, any lint warning causes rendering to fail with diagnostics.
  #[serde(default)]
  pub strict: bool,
  /// Input format: `"specdraw"` (default), `"auto"`, `"mermaid"`, `"sql"`, `"cargo"`,
  /// `"openapi"`, `"compose"`, `"prisma"`, `"k8s"`, `"proto"`, or `"graphql"`.
  #[serde(default)]
  pub format: Option<String>,
  /// Enables SpecDraw Auto-Enhance when importing external formats.
  #[serde(default)]
  pub enhance: bool,
  /// Optional target diagram kind when importing external formats
  /// (`"auto"`, `"arch"`, `"c4"`, `"sequence"`, `"class"`, `"er"`).
  #[serde(default)]
  pub target_kind: Option<String>,
  /// Optional preferred primary sans-serif font family prepended to SVG `<tspan>` stacks.
  #[serde(default)]
  pub font: Option<String>,
  /// Optional preferred CJK font family prepended to SVG `<tspan>` stacks.
  #[serde(default)]
  pub cjk_font: Option<String>,
  /// Optional preferred monospace font family prepended to SVG `<tspan>` stacks.
  #[serde(default)]
  pub mono_font: Option<String>,
}

struct CachedEngine {
  cache_key: u64,
  engine: Engine,
}

static ENGINE_CACHE: OnceLock<Mutex<Option<CachedEngine>>> = OnceLock::new();

fn with_cached_engine<T>(
  font_pack: &[u8],
  sans_pref: Option<&str>,
  mono_pref: Option<&str>,
  f: impl FnOnce(&mut Engine) -> Result<T, String>,
) -> Result<T, String> {
  let cache_key = compute_engine_cache_key(font_pack, sans_pref, mono_pref);
  let mutex = ENGINE_CACHE.get_or_init(|| Mutex::new(None));
  let mut guard = mutex
    .lock()
    .map_err(|_| "SpecDraw Typst plugin engine lock poisoned".to_owned())?;

  let needs_rebuild = match guard.as_ref() {
    Some(entry) => entry.cache_key != cache_key,
    None => true,
  };
  if needs_rebuild {
    let bundle = build_typst_font_bundle(font_pack, sans_pref, mono_pref)?;
    *guard = Some(CachedEngine {
      cache_key,
      engine: Engine::from_bundle(bundle),
    });
  }

  match guard.as_mut() {
    Some(entry) => f(&mut entry.engine),
    None => Err("SpecDraw Typst plugin engine failed to initialize".to_owned()),
  }
}

fn compute_engine_cache_key(
  font_pack: &[u8],
  sans_pref: Option<&str>,
  mono_pref: Option<&str>,
) -> u64 {
  let mut hasher = DefaultHasher::new();
  font_pack.len().hash(&mut hasher);
  font_pack.hash(&mut hasher);
  sans_pref.hash(&mut hasher);
  mono_pref.hash(&mut hasher);
  hasher.finish()
}

/// Parses a length-prefixed binary font pack (`[u32_le len][bytes]...`) and appends
/// SpecDraw's clean-room metrics-only TrueType fallback fonts so every Unicode script
/// (Latin, Greek, Math, Mono, CJK/Kana/Hangul) shapes cleanly without missing glyphs.
pub fn build_typst_font_bundle(
  font_pack: &[u8],
  sans_pref: Option<&str>,
  mono_pref: Option<&str>,
) -> Result<FontBundle, String> {
  let mut bundle = FontBundle::empty();
  let mut cursor = 0usize;
  let mut custom_count = 0usize;

  while cursor < font_pack.len() {
    let len_end = cursor
      .checked_add(4)
      .ok_or_else(|| "font pack offset overflow".to_owned())?;
    let len_slice = font_pack
      .get(cursor..len_end)
      .ok_or_else(|| "truncated font length header in font pack".to_owned())?;
    let len_bytes: [u8; 4] = len_slice
      .try_into()
      .map_err(|_| "invalid font length header in font pack".to_owned())?;
    let face_len = u32::from_le_bytes(len_bytes) as usize;
    cursor = len_end;

    let data_end = cursor
      .checked_add(face_len)
      .ok_or_else(|| "font entry size overflow in font pack".to_owned())?;
    let face_bytes = font_pack.get(cursor..data_end).ok_or_else(|| {
      format!(
        "truncated font payload in font pack: expected {face_len} bytes, {} remaining",
        font_pack.len().saturating_sub(cursor)
      )
    })?;
    if !face_bytes.is_empty() {
      bundle = bundle.with_font(face_bytes.to_vec());
      custom_count += 1;
    }
    cursor = data_end;
  }

  // Always append our tiny (~4 KiB) clean-room metrics-only fonts as a deterministic
  // baseline (or fallback behind caller-supplied fonts) so CJK, Greek, math, and
  // monospace shaping never collapse to 0px inside Typst's sandbox.
  bundle = bundle
    .with_font(build_synthetic_sans_ttf(false))
    .with_font(build_synthetic_sans_ttf(true))
    .with_font(build_synthetic_mono_ttf())
    .with_font(build_synthetic_cjk_ttf(false))
    .with_font(build_synthetic_cjk_ttf(true));

  if custom_count == 0 {
    bundle = bundle
      .with_sans_family(SYNTH_SANS_FAMILY)
      .with_mono_family(SYNTH_MONO_FAMILY);
  } else {
    if let Some(sans) = sans_pref.map(str::trim).filter(|s| !s.is_empty()) {
      bundle = bundle.with_sans_family(sans);
    }
    if let Some(mono) = mono_pref.map(str::trim).filter(|s| !s.is_empty()) {
      bundle = bundle.with_mono_family(mono);
    }
  }

  Ok(bundle)
}

/// Pure-Rust entrypoint behind Typst `render_svg` / `render_svg_with_fonts`.
///
/// Accepts UTF-8 SpecDraw YAML/JSON (or external Mermaid/SQL/K8s/OpenAPI/Prisma/etc.
/// when `options.format` is set), optional JSON options, and optional length-prefixed
/// font pack bytes, returning pure standard SVG bytes (`0 <foreignObject>`).
pub fn render_typst_svg(
  source: &[u8],
  options_json: &[u8],
  font_pack: &[u8],
) -> Result<Vec<u8>, String> {
  let src_str = std::str::from_utf8(source)
    .map_err(|err| format!("diagram source is not valid UTF-8: {err}"))?;
  let opts = parse_options(options_json)?;

  let mut doc = parse_or_import_document(src_str, &opts)?;
  apply_theme_options(&mut doc, opts.theme.as_deref(), opts.tokens.as_ref())?;

  let ir_report = doc.validate();
  if !ir_report.ok {
    return Err(format_report_error(
      "SpecDraw IR validation failed",
      &ir_report,
      false,
    ));
  }

  let svg = with_cached_engine(
    font_pack,
    opts.font.as_deref(),
    opts.mono_font.as_deref(),
    |engine| {
      let rendered = engine
        .render_with_target(&doc, RenderTarget::BrowserOnly)
        .map_err(|err| format!("SpecDraw render error: {err}"))?;
      if !rendered.report.ok {
        return Err(format_report_error(
          "SpecDraw geometric validation failed",
          &rendered.report,
          false,
        ));
      }
      if opts.strict && rendered.report.warning_count > 0 {
        return Err(format_report_error(
          "SpecDraw strict mode rejected lint warnings",
          &rendered.report,
          true,
        ));
      }
      Ok(rendered.svg)
    },
  )?;

  let final_svg = rewrite_typst_svg_fonts(
    &svg,
    opts.font.as_deref(),
    opts.cjk_font.as_deref(),
    opts.mono_font.as_deref(),
  );
  Ok(final_svg.into_bytes())
}

/// Pure-Rust entrypoint behind Typst `diff_svg`.
///
/// Computes a semantic topology diff between `old_source` and `new_source` and returns
/// a three-tone highlighted pure SVG (`#16A34A` added, `#D97706` modified, `#DC2626`
/// removed, zero `<foreignObject>`).
pub fn diff_typst_svg(
  old_source: &[u8],
  new_source: &[u8],
  options_json: &[u8],
  font_pack: &[u8],
) -> Result<Vec<u8>, String> {
  let old_str = std::str::from_utf8(old_source)
    .map_err(|err| format!("old diagram source is not valid UTF-8: {err}"))?;
  let new_str = std::str::from_utf8(new_source)
    .map_err(|err| format!("new diagram source is not valid UTF-8: {err}"))?;
  let opts = parse_options(options_json)?;

  let old_doc =
    parse_or_import_document(old_str, &opts).map_err(|err| format!("old diagram: {err}"))?;
  let mut new_doc =
    parse_or_import_document(new_str, &opts).map_err(|err| format!("new diagram: {err}"))?;

  let ir_report = new_doc.validate();
  if !ir_report.ok {
    return Err(format_report_error(
      "SpecDraw target IR validation failed",
      &ir_report,
      false,
    ));
  }

  let theme_override = parse_theme_override(opts.theme.as_deref())?;
  if let Some(tokens) = opts.tokens.as_ref() {
    apply_token_overrides(&mut new_doc.theme.tokens, tokens);
  }

  let diff = diff_documents(&old_doc, &new_doc);
  let svg = with_cached_engine(
    font_pack,
    opts.font.as_deref(),
    opts.mono_font.as_deref(),
    |engine| {
      let rendered = render_diff_svg(engine, &new_doc, &diff, theme_override)
        .map_err(|err| format!("SpecDraw diff render error: {err}"))?;
      Ok(rendered.svg)
    },
  )?;

  let final_svg = rewrite_typst_svg_fonts(
    &svg,
    opts.font.as_deref(),
    opts.cjk_font.as_deref(),
    opts.mono_font.as_deref(),
  );
  Ok(final_svg.into_bytes())
}

/// Pure-Rust entrypoint behind Typst `validate_json`.
///
/// Runs full IR validation, layout, A* routing, and 8-gate geometric linting using
/// `RenderTarget::LintOnly` and returns the serialized [`ValidationReport`] JSON bytes.
pub fn validate_typst_json(source: &[u8], font_pack: &[u8]) -> Result<Vec<u8>, String> {
  let src_str = std::str::from_utf8(source)
    .map_err(|err| format!("diagram source is not valid UTF-8: {err}"))?;

  let report = with_cached_engine(font_pack, None, None, |engine| {
    let report = match Document::parse(src_str) {
      Ok(doc) => engine.validate(&doc),
      Err(err) => syntax_error_report(src_str, &err),
    };
    Ok(report)
  })?;

  serde_json::to_vec(&report).map_err(|err| format!("failed serializing validation report: {err}"))
}

fn parse_options(raw: &[u8]) -> Result<TypstRenderOptions, String> {
  if raw.is_empty() {
    return Ok(TypstRenderOptions::default());
  }
  let text = std::str::from_utf8(raw)
    .map_err(|err| format!("options JSON is not valid UTF-8: {err}"))?
    .trim();
  if text.is_empty() || text == "{}" {
    return Ok(TypstRenderOptions::default());
  }
  serde_json::from_str(text).map_err(|err| format!("invalid SpecDraw Typst options JSON: {err}"))
}

fn parse_or_import_document(src: &str, opts: &TypstRenderOptions) -> Result<Document, String> {
  let fmt = opts
    .format
    .as_deref()
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or("specdraw");

  if fmt.eq_ignore_ascii_case("specdraw")
    || fmt.eq_ignore_ascii_case("yaml")
    || fmt.eq_ignore_ascii_case("json")
  {
    return Document::parse(src).map_err(|err| {
      let report = syntax_error_report(src, &err);
      format_report_error("SpecDraw IR syntax error", &report, false)
    });
  }

  let import_fmt = match fmt.to_ascii_lowercase().as_str() {
    "auto" => ImportFormat::Auto,
    "mermaid" | "mmd" => ImportFormat::Mermaid,
    "sql" | "ddl" => ImportFormat::Sql,
    "cargo" | "cargo-toml" => ImportFormat::Cargo,
    "openapi" | "swagger" => ImportFormat::OpenApi,
    "compose" | "docker-compose" => ImportFormat::Compose,
    "prisma" => ImportFormat::Prisma,
    "k8s" | "kubernetes" => ImportFormat::Kubernetes,
    "proto" | "protobuf" => ImportFormat::Protobuf,
    "graphql" | "gql" => ImportFormat::GraphQl,
    other => {
      return Err(format!(
        "unsupported format '{other}'; expected one of: specdraw, auto, mermaid, sql, cargo, openapi, compose, prisma, k8s, proto, graphql"
      ));
    }
  };

  let target_kind = match opts
    .target_kind
    .as_deref()
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or("auto")
    .to_ascii_lowercase()
    .as_str()
  {
    "auto" => ImportTargetKind::Auto,
    "arch" => ImportTargetKind::Arch,
    "c4" => ImportTargetKind::C4,
    "sequence" => ImportTargetKind::Sequence,
    "class" => ImportTargetKind::Class,
    "er" => ImportTargetKind::Er,
    other => {
      return Err(format!(
        "unsupported as-kind / target_kind '{other}'; expected one of: auto, arch, c4, sequence, class, er"
      ));
    }
  };

  let import_opts = ImportOptions {
    from: import_fmt,
    enhance: opts.enhance,
    target_kind,
    ..ImportOptions::default()
  };

  import_source(src, &import_opts)
    .map(|res| res.document)
    .map_err(|err| format!("SpecDraw import ({fmt}) error: {err}"))
}

fn parse_theme_override(raw: Option<&str>) -> Result<Option<ThemePreset>, String> {
  let Some(name) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
    return Ok(None);
  };
  if name.eq_ignore_ascii_case("doc") || name.eq_ignore_ascii_case("auto") {
    return Ok(None);
  }
  ThemePreset::parse(name)
    .map(Some)
    .ok_or_else(|| {
      format!(
        "unsupported theme '{name}'; expected one of: auto, editorial-light, light, editorial-dark, dark, blueprint, academic, sketch"
      )
    })
}

fn apply_theme_options(
  doc: &mut Document,
  theme: Option<&str>,
  tokens: Option<&ThemeTokens>,
) -> Result<(), String> {
  if let Some(preset) = parse_theme_override(theme)? {
    doc.theme.preset = preset;
  }
  if let Some(tok) = tokens {
    apply_token_overrides(&mut doc.theme.tokens, tok);
  }
  Ok(())
}

fn apply_token_overrides(dst: &mut ThemeTokens, src: &ThemeTokens) {
  if src.bg.is_some() {
    dst.bg.clone_from(&src.bg);
  }
  if src.surface.is_some() {
    dst.surface.clone_from(&src.surface);
  }
  if src.ink.is_some() {
    dst.ink.clone_from(&src.ink);
  }
  if src.muted.is_some() {
    dst.muted.clone_from(&src.muted);
  }
  if src.border.is_some() {
    dst.border.clone_from(&src.border);
  }
  if src.accent.is_some() {
    dst.accent.clone_from(&src.accent);
  }
}

fn format_report_error(header: &str, report: &ValidationReport, include_warnings: bool) -> String {
  let mut lines = vec![format!(
    "{header} ({} error(s), {} warning(s)):",
    report.error_count, report.warning_count
  )];
  for diag in report
    .diagnostics
    .iter()
    .filter(|d| include_warnings || matches!(d.severity, Severity::Error))
  {
    lines.push(format_single_diagnostic(diag));
  }
  lines.join("\n")
}

fn format_single_diagnostic(diag: &Diagnostic) -> String {
  let loc = match (diag.line, diag.column) {
    (Some(l), Some(c)) => format!(" (line {l}, col {c})"),
    (Some(l), None) => format!(" (line {l})"),
    _ => String::new(),
  };
  let field = diag
    .field_path
    .as_deref()
    .map(|p| format!(" [{p}]"))
    .unwrap_or_default();
  let mut out = format!("- {:?}{loc}{field}: {}", diag.code, diag.message);
  if !diag.suggestion.trim().is_empty() {
    out.push_str(" | Fix: ");
    out.push_str(diag.suggestion.trim());
  }
  out
}

fn sanitize_font_family(raw: Option<&str>) -> Option<String> {
  let trimmed = raw?.trim();
  if trimmed.is_empty() {
    return None;
  }
  let cleaned: String = trimmed
    .chars()
    .filter(|&c| !matches!(c, '"' | '\'' | '<' | '>' | '&' | ';' | '\n' | '\r'))
    .collect();
  let cleaned = cleaned.trim();
  if cleaned.is_empty() {
    None
  } else {
    Some(cleaned.to_owned())
  }
}

fn build_typst_stack(custom: Option<&str>, base: &str) -> String {
  match sanitize_font_family(custom) {
    Some(name) => format!("'{name}', {base}"),
    None => base.to_owned(),
  }
}

/// Rewrites internal `BrowserClean` sentinel stacks into Typst `usvg`-friendly
/// cross-platform font stacks (so macOS/Linux/Windows Typst installations resolve crisp
/// sans-serif, monospace, and CJK fonts rather than falling back to serif).
fn rewrite_typst_svg_fonts(
  svg: &str,
  custom_sans: Option<&str>,
  custom_cjk: Option<&str>,
  custom_mono: Option<&str>,
) -> String {
  let sans_stack = build_typst_stack(custom_sans, DEFAULT_TYPST_SANS_STACK);
  let mono_stack = build_typst_stack(custom_mono, DEFAULT_TYPST_MONO_STACK);
  let cjk_stack = build_typst_stack(custom_cjk, DEFAULT_TYPST_CJK_STACK);

  let mut out = svg.to_owned();
  // Replace synthetic metrics family sentinels emitted when no custom font bytes were passed.
  out = out.replace(
    "font-family=\"'SpecDrawSans', -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif\"",
    &format!("font-family=\"{sans_stack}\""),
  );
  out = out.replace(
    "font-family=\"'SpecDrawCJK', -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif\"",
    &format!("font-family=\"{cjk_stack}\""),
  );
  out = out.replace(
    "font-family=\"'SpecDrawMono', 'SFMono-Regular', Menlo, Consolas, monospace\"",
    &format!("font-family=\"{mono_stack}\""),
  );
  // Also normalize standard Inter/Noto/JetBrains browser stacks (used when real font bytes
  // were passed via `fonts: (...)`) so Typst's `usvg` still gets cross-OS sans fallbacks.
  out = out.replace(
    "font-family=\"'Inter', -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif\"",
    &format!("font-family=\"{sans_stack}\""),
  );
  out = out.replace(
    "font-family=\"'Noto Sans SC', 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif\"",
    &format!("font-family=\"{cjk_stack}\""),
  );
  out = out.replace(
    "font-family=\"'JetBrains Mono', 'SFMono-Regular', Menlo, Consolas, monospace\"",
    &format!("font-family=\"{mono_stack}\""),
  );
  // Normalize static diff legend / badge stacks emitted by `diff.rs`.
  out = out.replace(
    "font-family=\"'Inter', 'Noto Sans SC', sans-serif\"",
    &format!("font-family=\"{sans_stack}\""),
  );
  out = out.replace(
    "font-family=\"'Inter', 'Noto Sans SC', 'PingFang SC', 'Microsoft YaHei', sans-serif\"",
    &format!("font-family=\"{sans_stack}\""),
  );
  out = out.replace(
    "font-family=\"'JetBrains Mono', 'Inter', monospace\"",
    &format!("font-family=\"{mono_stack}\""),
  );
  out
}

// -----------------------------------------------------------------------------
// Clean-room MIT metrics-only TrueType font builder (~4 KiB total for all 5 faces)
// -----------------------------------------------------------------------------

/// Returns approximate proportional advance width (in 1000-unit em space) for a printable
/// ASCII character in a neutral geometric sans-serif typeface.
fn ascii_sans_advance(ch: char) -> u16 {
  match ch {
    ' ' => 280,
    '!' | '|' | 'i' | 'l' | '.' | ',' | ':' | ';' | '\'' => 270,
    'I' | 'j' | 'f' | 'r' | 't' | '(' | ')' | '[' | ']' | '{' | '}' | '/' | '\\' => 360,
    '"' | '`' | '-' | '^' | '*' => 400,
    '1' | 's' | 'z' | 'c' | 'k' | 'v' | 'x' | 'y' | '?' => 510,
    'a'
    | 'b'
    | 'd'
    | 'e'
    | 'g'
    | 'h'
    | 'n'
    | 'o'
    | 'p'
    | 'q'
    | 'u'
    | '0'
    | '2'..='9'
    | '$'
    | '+'
    | '='
    | '<'
    | '>'
    | '~'
    | '_'
    | '#' => 580,
    'F' | 'J' | 'L' | 'P' | 'S' | 'T' | 'Z' | '&' => 620,
    'A' | 'B' | 'C' | 'D' | 'E' | 'G' | 'H' | 'K' | 'N' | 'O' | 'Q' | 'R' | 'U' | 'V' | 'X'
    | 'Y' => 700,
    'w' => 780,
    'm' | 'M' | '%' => 860,
    'W' | '@' => 940,
    _ => 580,
  }
}

struct CmapRange {
  start: u32,
  end: u32,
  glyph_id: u16,
}

fn build_synthetic_sans_ttf(bold: bool) -> Vec<u8> {
  // 0: .notdef, 1..=95: ASCII 0x20..=0x7E, 96: medium Latin/Greek, 97: narrow punct,
  // 98: math/arrow/symbol, 99: wide dash/em-symbol.
  let scale_num: u32 = if bold { 106 } else { 100 };
  let scale = |w: u16| -> u16 { ((u32::from(w) * scale_num) / 100) as u16 };

  let mut widths = Vec::with_capacity(100);
  widths.push(scale(580)); // gid 0 (.notdef)
  for code in 0x20u32..=0x7Eu32 {
    let ch = char::from_u32(code).unwrap_or(' ');
    widths.push(scale(ascii_sans_advance(ch)));
  }
  widths.push(scale(590)); // gid 96: Latin-1 / Extended / Greek
  widths.push(scale(300)); // gid 97: middle dot / narrow punctuation
  widths.push(scale(740)); // gid 98: arrows / math operators / technical symbols
  widths.push(scale(920)); // gid 99: em-dash / wide symbols

  let mut ranges = Vec::new();
  for code in 0x20u32..=0x7Eu32 {
    ranges.push(CmapRange {
      start: code,
      end: code,
      glyph_id: (code - 0x20 + 1) as u16,
    });
  }
  // Latin-1 Supplement (split around U+00B7 middle dot `·`)
  ranges.push(CmapRange {
    start: 0x00A0,
    end: 0x00B6,
    glyph_id: 96,
  });
  ranges.push(CmapRange {
    start: 0x00B7,
    end: 0x00B7,
    glyph_id: 97,
  });
  ranges.push(CmapRange {
    start: 0x00B8,
    end: 0x024F,
    glyph_id: 96,
  });
  // Greek and Coptic
  ranges.push(CmapRange {
    start: 0x0370,
    end: 0x03FF,
    glyph_id: 96,
  });
  // General Punctuation (en/em dashes, quotes, ellipsis, bullets)
  ranges.push(CmapRange {
    start: 0x2000,
    end: 0x2012,
    glyph_id: 97,
  });
  ranges.push(CmapRange {
    start: 0x2013,
    end: 0x2015,
    glyph_id: 99,
  });
  ranges.push(CmapRange {
    start: 0x2016,
    end: 0x206F,
    glyph_id: 97,
  });
  // Superscripts, Subscripts, Currency, Letterlike, Arrows, Math, Box, Geometric, Dingbats
  ranges.push(CmapRange {
    start: 0x2070,
    end: 0x27BF,
    glyph_id: 98,
  });

  assemble_metrics_ttf(SYNTH_SANS_FAMILY, bold, false, 900, -240, &widths, &ranges)
}

fn build_synthetic_mono_ttf() -> Vec<u8> {
  let widths = [600u16, 600u16];
  let ranges = [
    CmapRange {
      start: 0x0020,
      end: 0x007E,
      glyph_id: 1,
    },
    CmapRange {
      start: 0x00A0,
      end: 0x024F,
      glyph_id: 1,
    },
    CmapRange {
      start: 0x0370,
      end: 0x03FF,
      glyph_id: 1,
    },
    CmapRange {
      start: 0x2000,
      end: 0x27BF,
      glyph_id: 1,
    },
  ];
  assemble_metrics_ttf(SYNTH_MONO_FAMILY, false, true, 900, -240, &widths, &ranges)
}

fn build_synthetic_cjk_ttf(bold: bool) -> Vec<u8> {
  // CJK glyphs are full-width (1000 em) across Regular and Bold weights; half-width
  // Katakana uses 500 em.
  let widths = [1000u16, 1000u16, 500u16];
  let ranges = [
    // CJK Radicals, Kangxi, Symbols & Punctuation (`，。、《》「」【】`)
    CmapRange {
      start: 0x2E80,
      end: 0x303F,
      glyph_id: 1,
    },
    // Hiragana & Katakana
    CmapRange {
      start: 0x3040,
      end: 0x30FF,
      glyph_id: 1,
    },
    // CJK Unified Ideographs Extension A
    CmapRange {
      start: 0x3400,
      end: 0x4DBF,
      glyph_id: 1,
    },
    // CJK Unified Ideographs (all 20,992 Hanzi)
    CmapRange {
      start: 0x4E00,
      end: 0x9FFF,
      glyph_id: 1,
    },
    // Hangul Syllables
    CmapRange {
      start: 0xAC00,
      end: 0xD7AF,
      glyph_id: 1,
    },
    // CJK Compatibility Ideographs
    CmapRange {
      start: 0xF900,
      end: 0xFAFF,
      glyph_id: 1,
    },
    // CJK Compatibility Forms
    CmapRange {
      start: 0xFE30,
      end: 0xFE6F,
      glyph_id: 1,
    },
    // Fullwidth ASCII & Punctuation (`：；！？（）`)
    CmapRange {
      start: 0xFF01,
      end: 0xFF60,
      glyph_id: 1,
    },
    // Halfwidth Katakana
    CmapRange {
      start: 0xFF61,
      end: 0xFF9F,
      glyph_id: 2,
    },
  ];
  assemble_metrics_ttf(SYNTH_CJK_FAMILY, bold, false, 880, -120, &widths, &ranges)
}

fn assemble_metrics_ttf(
  family: &str,
  bold: bool,
  is_mono: bool,
  ascender: i16,
  descender: i16,
  widths: &[u16],
  ranges: &[CmapRange],
) -> Vec<u8> {
  let num_glyphs = widths.len() as u16;
  let max_advance = widths.iter().copied().max().unwrap_or(600);
  let avg_advance = if widths.is_empty() {
    600
  } else {
    let sum: u32 = widths.iter().map(|&w| u32::from(w)).sum();
    (sum / widths.len() as u32) as i16
  };

  let os2 = build_os2_table(bold, ascender, descender, avg_advance);
  let cmap = build_cmap_format13_table(ranges);
  let glyf = vec![0u8; 4];
  let head = build_head_table(bold);
  let hhea = build_hhea_table(ascender, descender, max_advance, num_glyphs);
  let hmtx = build_hmtx_table(widths);
  let loca = vec![0u8; (usize::from(num_glyphs) + 1) * 2];
  let maxp = build_maxp_table(num_glyphs);
  let name = build_name_table(family, bold);
  let post = build_post_table(is_mono);

  // Tables MUST be ordered strictly ascending by 4-byte ASCII tag.
  let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![
    (*b"OS/2", os2),
    (*b"cmap", cmap),
    (*b"glyf", glyf),
    (*b"head", head),
    (*b"hhea", hhea),
    (*b"hmtx", hmtx),
    (*b"loca", loca),
    (*b"maxp", maxp),
    (*b"name", name),
    (*b"post", post),
  ];
  tables.sort_by_key(|(tag, _)| *tag);

  let num_tables = tables.len() as u16;
  let max_pow2 = largest_power_of_two_le(num_tables);
  let search_range = max_pow2 * 16;
  let entry_selector = max_pow2.trailing_zeros() as u16;
  let range_shift = num_tables * 16 - search_range;

  let header_len = 12 + usize::from(num_tables) * 16;
  let mut out = Vec::with_capacity(header_len + 2048);
  push_u32(&mut out, 0x0001_0000); // TrueType sfnt version
  push_u16(&mut out, num_tables);
  push_u16(&mut out, search_range);
  push_u16(&mut out, entry_selector);
  push_u16(&mut out, range_shift);

  let mut cur_offset = header_len;
  let mut head_offset = 0usize;
  for (tag, data) in &tables {
    if tag == b"head" {
      head_offset = cur_offset;
    }
    let checksum = sfnt_checksum(data);
    out.extend_from_slice(tag);
    push_u32(&mut out, checksum);
    push_u32(&mut out, cur_offset as u32);
    push_u32(&mut out, data.len() as u32);
    cur_offset += (data.len() + 3) & !3;
  }

  for (_, data) in &tables {
    out.extend_from_slice(data);
    while out.len() % 4 != 0 {
      out.push(0);
    }
  }

  // Patch `head.checkSumAdjustment` at head_offset + 8.
  let whole_sum = sfnt_checksum(&out);
  let adj = 0xB1B0_AFBA_u32.wrapping_sub(whole_sum);
  if let Some(slot) = out.get_mut(head_offset + 8..head_offset + 12) {
    slot.copy_from_slice(&adj.to_be_bytes());
  }
  out
}

fn build_head_table(bold: bool) -> Vec<u8> {
  let mut b = Vec::with_capacity(54);
  push_u16(&mut b, 1); // majorVersion
  push_u16(&mut b, 0); // minorVersion
  push_u32(&mut b, 0x0001_0000); // fontRevision
  push_u32(&mut b, 0); // checkSumAdjustment (patched after assembly)
  push_u32(&mut b, 0x5F0F_3CF5); // magicNumber
  push_u16(&mut b, 0x000B); // flags
  push_u16(&mut b, 1000); // unitsPerEm
  b.extend_from_slice(&[0u8; 16]); // created + modified
  push_i16(&mut b, 0); // xMin
  push_i16(&mut b, -240); // yMin
  push_i16(&mut b, 1000); // xMax
  push_i16(&mut b, 900); // yMax
  push_u16(&mut b, u16::from(bold)); // macStyle (bit 0 = Bold)
  push_u16(&mut b, 8); // lowestRecPPEM
  push_i16(&mut b, 2); // fontDirectionHint
  push_i16(&mut b, 0); // indexToLocFormat (0 = short 16-bit offsets)
  push_i16(&mut b, 0); // glyphDataFormat
  b
}

fn build_hhea_table(ascender: i16, descender: i16, max_advance: u16, num_glyphs: u16) -> Vec<u8> {
  let mut b = Vec::with_capacity(36);
  push_u16(&mut b, 1); // majorVersion
  push_u16(&mut b, 0); // minorVersion
  push_i16(&mut b, ascender);
  push_i16(&mut b, descender);
  push_i16(&mut b, 0); // lineGap
  push_u16(&mut b, max_advance);
  push_i16(&mut b, 0); // minLeftSideBearing
  push_i16(&mut b, 0); // minRightSideBearing
  push_i16(&mut b, max_advance as i16); // xMaxExtent
  push_i16(&mut b, 1); // caretSlopeRise
  push_i16(&mut b, 0); // caretSlopeRun
  push_i16(&mut b, 0); // caretOffset
  b.extend_from_slice(&[0u8; 8]); // reserved
  push_i16(&mut b, 0); // metricDataFormat
  push_u16(&mut b, num_glyphs); // numberOfHMetrics
  b
}

fn build_maxp_table(num_glyphs: u16) -> Vec<u8> {
  let mut b = Vec::with_capacity(32);
  push_u32(&mut b, 0x0001_0000); // version 1.0 (TrueType)
  push_u16(&mut b, num_glyphs);
  b.extend_from_slice(&[0u8; 26]);
  b
}

fn build_os2_table(bold: bool, ascender: i16, descender: i16, avg_advance: i16) -> Vec<u8> {
  let mut b = Vec::with_capacity(86);
  push_u16(&mut b, 1); // version 1
  push_i16(&mut b, avg_advance);
  push_u16(&mut b, if bold { 700 } else { 400 }); // usWeightClass
  push_u16(&mut b, 5); // usWidthClass (Medium)
  push_u16(&mut b, 0); // fsType
  push_i16(&mut b, 650); // ySubscriptXSize
  push_i16(&mut b, 600); // ySubscriptYSize
  push_i16(&mut b, 0); // ySubscriptXOffset
  push_i16(&mut b, 75); // ySubscriptYOffset
  push_i16(&mut b, 650); // ySuperscriptXSize
  push_i16(&mut b, 600); // ySuperscriptYSize
  push_i16(&mut b, 0); // ySuperscriptXOffset
  push_i16(&mut b, 350); // ySuperscriptYOffset
  push_i16(&mut b, 50); // yStrikeoutSize
  push_i16(&mut b, 300); // yStrikeoutPosition
  push_i16(&mut b, 0); // sFamilyClass
  b.extend_from_slice(&[0u8; 10]); // panose
  push_u32(&mut b, 1); // ulUnicodeRange1
  push_u32(&mut b, 0);
  push_u32(&mut b, 0);
  push_u32(&mut b, 0);
  b.extend_from_slice(b"SPDR"); // achVendID
  push_u16(&mut b, if bold { 0x0020 } else { 0x0040 }); // fsSelection (BOLD | REGULAR)
  push_u16(&mut b, 0x0020); // usFirstCharIndex
  push_u16(&mut b, 0xFFFF); // usLastCharIndex
  push_i16(&mut b, ascender); // sTypoAscender
  push_i16(&mut b, descender); // sTypoDescender
  push_i16(&mut b, 0); // sTypoLineGap
  push_u16(&mut b, ascender.max(0) as u16); // usWinAscent
  push_u16(&mut b, (-descender).max(0) as u16); // usWinDescent
  push_u32(&mut b, 1); // ulCodePageRange1
  push_u32(&mut b, 0); // ulCodePageRange2
  b
}

fn build_hmtx_table(widths: &[u16]) -> Vec<u8> {
  let mut b = Vec::with_capacity(widths.len() * 4);
  for &w in widths {
    push_u16(&mut b, w);
    push_i16(&mut b, 0);
  }
  b
}

fn build_post_table(is_mono: bool) -> Vec<u8> {
  let mut b = Vec::with_capacity(32);
  push_u32(&mut b, 0x0003_0000); // version 3.0 (no glyph name table)
  push_u32(&mut b, 0); // italicAngle
  push_i16(&mut b, -100); // underlinePosition
  push_i16(&mut b, 50); // underlineThickness
  push_u32(&mut b, u32::from(is_mono)); // isFixedPitch
  b.extend_from_slice(&[0u8; 16]);
  b
}

fn build_name_table(family: &str, bold: bool) -> Vec<u8> {
  let subfamily = if bold { "Bold" } else { "Regular" };
  let full = format!("{family} {subfamily}");
  let ps = format!("{family}-{subfamily}");
  let entries: [(u16, &str); 4] = [(1, family), (2, subfamily), (4, &full), (6, &ps)];

  let mut strings = Vec::new();
  let mut records = Vec::new();
  for (name_id, text) in entries {
    let offset = strings.len() as u16;
    for unit in text.encode_utf16() {
      push_u16(&mut strings, unit);
    }
    let length = (strings.len() as u16) - offset;
    records.push((name_id, length, offset));
  }

  let count = records.len() as u16;
  let storage_offset = 6 + count * 12;
  let mut b = Vec::with_capacity(usize::from(storage_offset) + strings.len());
  push_u16(&mut b, 0); // format 0
  push_u16(&mut b, count);
  push_u16(&mut b, storage_offset);
  for (name_id, length, offset) in records {
    push_u16(&mut b, 3); // platformID: Windows
    push_u16(&mut b, 1); // encodingID: Unicode BMP
    push_u16(&mut b, 0x0409); // languageID: en-US
    push_u16(&mut b, name_id);
    push_u16(&mut b, length);
    push_u16(&mut b, offset);
  }
  b.extend_from_slice(&strings);
  b
}

/// Encodes an OpenType `cmap` Format 13 (many-to-one constant-glyph range) subtable
/// shared across Unicode (0, 4) and Windows Full Repertoire (3, 10) encodings.
fn build_cmap_format13_table(ranges: &[CmapRange]) -> Vec<u8> {
  let subtable_len = 16 + ranges.len() * 12;
  let subtable_offset = 4 + 2 * 8;
  let mut b = Vec::with_capacity(subtable_offset + subtable_len);
  push_u16(&mut b, 0); // version
  push_u16(&mut b, 2); // numTables: (0, 4) and (3, 10)

  // Encoding record 0: Unicode full repertoire (0, 4)
  push_u16(&mut b, 0);
  push_u16(&mut b, 4);
  push_u32(&mut b, subtable_offset as u32);

  // Encoding record 1: Windows Unicode full repertoire (3, 10)
  push_u16(&mut b, 3);
  push_u16(&mut b, 10);
  push_u32(&mut b, subtable_offset as u32);

  // Format 13 subtable
  push_u16(&mut b, 13); // format
  push_u16(&mut b, 0); // reserved
  push_u32(&mut b, subtable_len as u32);
  push_u32(&mut b, 0); // language
  push_u32(&mut b, ranges.len() as u32);
  for r in ranges {
    push_u32(&mut b, r.start);
    push_u32(&mut b, r.end);
    push_u32(&mut b, u32::from(r.glyph_id));
  }
  b
}

fn largest_power_of_two_le(n: u16) -> u16 {
  let mut p = 1u16;
  while (p << 1) <= n {
    p <<= 1;
  }
  p
}

fn sfnt_checksum(data: &[u8]) -> u32 {
  let mut sum = 0u32;
  let (chunks, rem) = data.as_chunks::<4>();
  for &c in chunks {
    sum = sum.wrapping_add(u32::from_be_bytes(c));
  }
  if !rem.is_empty() {
    let mut pad = [0u8; 4];
    pad[..rem.len()].copy_from_slice(rem);
    sum = sum.wrapping_add(u32::from_be_bytes(pad));
  }
  sum
}

fn push_u16(out: &mut Vec<u8>, v: u16) {
  out.extend_from_slice(&v.to_be_bytes());
}

fn push_i16(out: &mut Vec<u8>, v: i16) {
  out.extend_from_slice(&v.to_be_bytes());
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
  out.extend_from_slice(&v.to_be_bytes());
}

// -----------------------------------------------------------------------------
// Typst `wasm-minimal-protocol` host ABI exports (`target_arch = "wasm32"`)
// -----------------------------------------------------------------------------

#[cfg(target_arch = "wasm32")]
mod typst_abi {
  use super::{diff_typst_svg, render_typst_svg, validate_typst_json};

  #[link(wasm_import_module = "typst_env")]
  unsafe extern "C" {
    fn wasm_minimal_protocol_write_args_to_buffer(ptr: *mut u8);
    fn wasm_minimal_protocol_send_result_to_host(ptr: *const u8, len: usize);
  }

  fn read_args(total_len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; total_len];
    if total_len > 0 {
      // SAFETY: `buf` is freshly allocated with `total_len` writable bytes matching the
      // sum of argument lengths supplied by the Typst host runtime.
      unsafe {
        wasm_minimal_protocol_write_args_to_buffer(buf.as_mut_ptr());
      }
    }
    buf
  }

  fn send_result(res: Result<Vec<u8>, String>) -> i32 {
    match res {
      Ok(bytes) => {
        // SAFETY: `bytes` stays alive for the duration of the host copy call.
        unsafe {
          wasm_minimal_protocol_send_result_to_host(bytes.as_ptr(), bytes.len());
        }
        0
      }
      Err(msg) => {
        let err_bytes = msg.as_bytes();
        // SAFETY: `err_bytes` stays alive for the duration of the host copy call.
        unsafe {
          wasm_minimal_protocol_send_result_to_host(err_bytes.as_ptr(), err_bytes.len());
        }
        1
      }
    }
  }

  /// Typst plugin export: `render_svg(source_bytes, options_json_bytes) -> svg_bytes`.
  #[unsafe(no_mangle)]
  pub extern "C" fn render_svg(src_len: usize, opts_len: usize) -> i32 {
    let Some(total) = src_len.checked_add(opts_len) else {
      return send_result(Err("argument length overflow".to_owned()));
    };
    let buf = read_args(total);
    let src = buf.get(..src_len).unwrap_or(&[]);
    let opts = buf.get(src_len..).unwrap_or(&[]);
    send_result(render_typst_svg(src, opts, &[]))
  }

  /// Typst plugin export: `render_svg_with_fonts(source_bytes, options_json_bytes, font_pack_bytes) -> svg_bytes`.
  #[unsafe(no_mangle)]
  pub extern "C" fn render_svg_with_fonts(
    src_len: usize,
    opts_len: usize,
    fonts_len: usize,
  ) -> i32 {
    let Some(mid) = src_len.checked_add(opts_len) else {
      return send_result(Err("argument length overflow".to_owned()));
    };
    let Some(total) = mid.checked_add(fonts_len) else {
      return send_result(Err("argument length overflow".to_owned()));
    };
    let buf = read_args(total);
    let src = buf.get(..src_len).unwrap_or(&[]);
    let opts = buf.get(src_len..mid).unwrap_or(&[]);
    let fonts = buf.get(mid..).unwrap_or(&[]);
    send_result(render_typst_svg(src, opts, fonts))
  }

  /// Typst plugin export: `diff_svg(old_bytes, new_bytes, options_json_bytes) -> svg_bytes`.
  #[unsafe(no_mangle)]
  pub extern "C" fn diff_svg(old_len: usize, new_len: usize, opts_len: usize) -> i32 {
    let Some(mid) = old_len.checked_add(new_len) else {
      return send_result(Err("argument length overflow".to_owned()));
    };
    let Some(total) = mid.checked_add(opts_len) else {
      return send_result(Err("argument length overflow".to_owned()));
    };
    let buf = read_args(total);
    let old = buf.get(..old_len).unwrap_or(&[]);
    let new = buf.get(old_len..mid).unwrap_or(&[]);
    let opts = buf.get(mid..).unwrap_or(&[]);
    send_result(diff_typst_svg(old, new, opts, &[]))
  }

  /// Typst plugin export: `diff_svg_with_fonts(old_bytes, new_bytes, options_json_bytes, font_pack_bytes) -> svg_bytes`.
  #[unsafe(no_mangle)]
  pub extern "C" fn diff_svg_with_fonts(
    old_len: usize,
    new_len: usize,
    opts_len: usize,
    fonts_len: usize,
  ) -> i32 {
    let Some(m1) = old_len.checked_add(new_len) else {
      return send_result(Err("argument length overflow".to_owned()));
    };
    let Some(m2) = m1.checked_add(opts_len) else {
      return send_result(Err("argument length overflow".to_owned()));
    };
    let Some(total) = m2.checked_add(fonts_len) else {
      return send_result(Err("argument length overflow".to_owned()));
    };
    let buf = read_args(total);
    let old = buf.get(..old_len).unwrap_or(&[]);
    let new = buf.get(old_len..m1).unwrap_or(&[]);
    let opts = buf.get(m1..m2).unwrap_or(&[]);
    let fonts = buf.get(m2..).unwrap_or(&[]);
    send_result(diff_typst_svg(old, new, opts, fonts))
  }

  /// Typst plugin export: `validate_json(source_bytes) -> report_json_bytes`.
  #[unsafe(no_mangle)]
  pub extern "C" fn validate_json(src_len: usize) -> i32 {
    let buf = read_args(src_len);
    send_result(validate_typst_json(&buf, &[]))
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn synthetic_metrics_fonts_shape_latin_cjk_mono_and_scripts_with_zero_missing_glyphs() {
    let yaml = r#"
version: "1.0"
meta:
  title: "Transformer 注意力与复杂度 O(n^{2}·d)"
  subtitle: "纯矢量 Typst 混排 (`softmax(QK^{T}/d_{k})V`)"
theme:
  preset: academic
diagram:
  kind: flowchart
  direction: lr
  nodes:
    - id: qkv
      label: "线性投影 Q, K, V"
      subtitle: "x_{i} -> R^{d}"
    - id: attn
      label: "Scaled Dot-Product"
      subtitle: "score_{i,j} = q_{i}·k_{j}^{T}"
    - id: ffn
      label: "前馈网络 FFN"
      subtitle: "`GeLU(xW1)W2` · O(n·d^{2})"
  edges:
    - from: qkv
      to: attn
      label: "H_{head} 通道"
      kind: main
    - from: attn
      to: ffn
      label: "Residual + LN"
      kind: main
"#;

    let svg_bytes = render_typst_svg(yaml.as_bytes(), b"{}", &[]).expect("render academic diagram");
    let svg = String::from_utf8(svg_bytes).expect("utf8 svg");
    assert!(svg.contains("<svg"), "must emit valid SVG root");
    assert!(
      !svg.contains("<foreignObject"),
      "must emit zero foreignObject"
    );
    assert!(
      svg.contains("data-script=\"sup\""),
      "must preserve superscript spans"
    );
    assert!(
      svg.contains("data-script=\"sub\""),
      "must preserve subscript spans"
    );
    assert!(
      svg.contains("'Inter', 'Helvetica Neue'"),
      "must emit Typst sans stack"
    );
    assert!(
      svg.contains("'Noto Sans SC', 'Noto Sans CJK SC'"),
      "must emit Typst CJK stack"
    );
    assert!(
      svg.contains("'JetBrains Mono', 'DejaVu Sans Mono'"),
      "must emit Typst mono stack"
    );
    assert!(
      !svg.contains("SpecDrawSans"),
      "synthetic sentinel must be rewritten"
    );
    assert!(
      !svg.contains("SpecDrawCJK"),
      "synthetic CJK sentinel must be rewritten"
    );
    assert!(
      !svg.contains("SpecDrawMono"),
      "synthetic Mono sentinel must be rewritten"
    );

    // Verify validate_typst_json reports ok=true and zero MISSING_GLYPH warnings.
    let report_bytes = validate_typst_json(yaml.as_bytes(), &[]).expect("validate json");
    let report: serde_json::Value = serde_json::from_slice(&report_bytes).expect("valid json");
    assert_eq!(report["ok"], true);
    let diags = report["diagnostics"].as_array().expect("diagnostics array");
    assert!(
      !diags.iter().any(|d| d["code"] == "MISSING_GLYPH"),
      "synthetic metrics fonts must cover Latin + CJK + math with zero MISSING_GLYPH: {diags:?}"
    );
  }

  #[test]
  fn custom_font_override_and_strict_mode_red_green() {
    // Aspect ratio 3.54 triggers ASPECT_RATIO_OUT_OF_RANGE warning -> strict mode must reject!
    let wide_yaml = r#"
version: "1.0"
meta:
  title: "Wide Chain"
diagram:
  kind: flowchart
  direction: lr
  nodes:
    - id: a
      label: "Node A"
    - id: b
      label: "Node B"
    - id: c
      label: "Node C"
  edges:
    - from: a
      to: b
      kind: main
    - from: b
      to: c
      kind: main
"#;

    // Non-strict succeeds and prepends user custom font.
    let ok_svg = render_typst_svg(
      wide_yaml.as_bytes(),
      br#"{"theme":"academic","font":"New Computer Modern","strict":false}"#,
      &[],
    )
    .expect("non-strict render succeeds");
    let ok_text = String::from_utf8(ok_svg).expect("utf8");
    assert!(ok_text.contains("'New Computer Modern', 'Inter'"));

    // Strict mode MUST fail red on the warning.
    let err = render_typst_svg(wide_yaml.as_bytes(), br#"{"strict":true}"#, &[])
      .expect_err("strict mode must reject warning");
    assert!(
      err.contains("strict mode"),
      "error must explain strict rejection: {err}"
    );

    // Switching to tb fixes aspect ratio -> strict mode turns green!
    let balanced_yaml = wide_yaml.replace("direction: lr", "direction: tb");
    let green_svg = render_typst_svg(balanced_yaml.as_bytes(), br#"{"strict":true}"#, &[])
      .expect("balanced diagram must pass strict mode");
    assert!(String::from_utf8(green_svg).expect("utf8").contains("<svg"));
  }

  #[test]
  fn import_and_diff_entrypoints_work_with_mermaid_and_ir() {
    let mermaid =
      "flowchart LR\n  Client[Web Client] ==> API[API Gateway]\n  API --> DB[(PostgreSQL)]\n";
    let imported = render_typst_svg(
      mermaid.as_bytes(),
      br#"{"format":"mermaid","enhance":true,"theme":"editorial-light"}"#,
      &[],
    )
    .expect("mermaid import render");
    let imported_svg = String::from_utf8(imported).expect("utf8");
    assert!(imported_svg.contains("API Gateway"));
    assert!(!imported_svg.contains("<foreignObject"));

    let old_yaml = include_str!("../../../fixtures/arch-engine.specdraw.yaml");
    let new_yaml = old_yaml.replace("Pure-Rust", "Pure-Rust v1.1");
    let diffed = diff_typst_svg(
      old_yaml.as_bytes(),
      new_yaml.as_bytes(),
      br#"{"theme":"editorial-light"}"#,
      &[],
    )
    .expect("diff svg");
    let diff_svg = String::from_utf8(diffed).expect("utf8");
    assert!(diff_svg.contains("<svg"));
    assert!(!diff_svg.contains("<foreignObject"));
  }

  #[test]
  fn synthetic_ttf_sizes_are_under_8_kib_total() {
    let total = build_synthetic_sans_ttf(false).len()
      + build_synthetic_sans_ttf(true).len()
      + build_synthetic_mono_ttf().len()
      + build_synthetic_cjk_ttf(false).len()
      + build_synthetic_cjk_ttf(true).len();
    assert!(
      total < 8192,
      "synthetic metrics-only TTF set should stay compact (<8 KiB), got {total} bytes"
    );
  }

  #[test]
  fn custom_font_pack_and_all_nine_diagram_kinds_render_cleanly() {
    #[cfg(feature = "bundled-fonts")]
    {
      let mut pack = Vec::new();
      for asset in crate::text::FontBundle::bundled_assets() {
        pack.extend_from_slice(&(asset.bytes.len() as u32).to_le_bytes());
        pack.extend_from_slice(asset.bytes);
      }
      let yaml = include_str!("../../../fixtures/arch-engine.specdraw.yaml");
      let svg_bytes =
        render_typst_svg(yaml.as_bytes(), b"{}", &pack).expect("render with bundled font pack");
      let svg = String::from_utf8(svg_bytes).expect("utf8");
      assert!(svg.contains("<svg"));
      assert!(!svg.contains("<foreignObject"));
    }

    // Truncated font pack must fail cleanly without panicking.
    let err = build_typst_font_bundle(&[10, 0, 0, 0, 1, 2], None, None)
      .expect_err("truncated font pack must return error");
    assert!(
      err.contains("truncated font payload"),
      "unexpected error: {err}"
    );

    for (name, yaml) in [
      (
        "arch",
        include_str!("../../../fixtures/arch-engine.specdraw.yaml"),
      ),
      (
        "c4",
        include_str!("../../../fixtures/c4-ecommerce-containers.specdraw.yaml"),
      ),
      (
        "gantt",
        include_str!("../../../fixtures/gantt-release-roadmap.specdraw.yaml"),
      ),
      (
        "mindmap",
        include_str!("../../../fixtures/mindmap-roadmap.specdraw.yaml"),
      ),
      (
        "sequence",
        include_str!("../../../fixtures/sequence-self-heal.specdraw.yaml"),
      ),
      (
        "flowchart",
        include_str!("../../../fixtures/flowchart-ecommerce.specdraw.yaml"),
      ),
      (
        "class",
        include_str!("../../../fixtures/class-order-domain.specdraw.yaml"),
      ),
      (
        "er",
        include_str!("../../../fixtures/er-saas-billing.specdraw.yaml"),
      ),
      (
        "state",
        include_str!("../../../fixtures/state-order-lifecycle.specdraw.yaml"),
      ),
    ] {
      let svg_bytes = render_typst_svg(yaml.as_bytes(), b"{}", &[])
        .unwrap_or_else(|e| panic!("typst render failed for {name}: {e}"));
      let svg = String::from_utf8(svg_bytes).expect("utf8 svg");
      assert!(svg.contains("<svg"), "{name} missing <svg");
      assert!(
        !svg.contains("<foreignObject"),
        "{name} contains <foreignObject"
      );
    }
  }
}
