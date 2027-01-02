//! Zero-dependency project-level configuration (`specdraw.toml`).
//!
//! Provides strongly typed repository defaults (`theme`, `[theme.tokens]`,
//! `[fonts]`, `[render]`, `[md]`, `strict`, `out_dir`) with strict TOML syntax
//! validation, exact 1-based line diagnostics, upward `.git`-bounded discovery,
//! and deterministic override precedence:
//!
//! `CLI flags > document IR > specdraw.toml > built-in defaults`

#[cfg(not(target_arch = "wasm32"))]
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ir::{Document, ThemePreset, ThemeTokens, normalize_hex_color};
#[cfg(not(target_arch = "wasm32"))]
use crate::render::icons::CustomIconRegistry;
#[cfg(all(feature = "bundled-fonts", not(target_arch = "wasm32")))]
use crate::text::FontBundle;

/// Canonical project configuration filename discovered upward from diagram files.
pub const PROJECT_CONFIG_FILE: &str = "specdraw.toml";

/// Errors returned when discovering, reading, or parsing `specdraw.toml`.
#[derive(Debug, Error)]
pub enum ConfigError {
  #[error("failed reading config '{path}': {source}")]
  Io {
    path: PathBuf,
    #[source]
    source: std::io::Error,
  },
  #[error("{path}:{line}: {message}")]
  Parse {
    path: String,
    line: usize,
    message: String,
  },
}

/// `[fonts]` section of `specdraw.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontsConfig {
  /// Optional external `.ttf` / `.otf` / `.ttc` directory (relative to `specdraw.toml`).
  pub dir: Option<PathBuf>,
  /// Optional preferred primary sans-serif font family name.
  pub sans: Option<String>,
  /// Optional preferred primary monospace font family name.
  pub mono: Option<String>,
}

/// `[render]` section of `specdraw.toml`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RenderDefaultsConfig {
  /// Default output directory (relative to `specdraw.toml`).
  pub out_dir: Option<PathBuf>,
  /// Default export formats (e.g. `["svg", "png"]`).
  pub formats: Option<Vec<String>>,
  /// Default theme batch specifier (`doc`, `light`, `dark`, `both`, `all`, ...).
  pub themes: Option<String>,
  /// Default PNG raster scale (`0.25..=8.0`).
  pub scale: Option<f32>,
}

/// `[md]` section of `specdraw.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MdDefaultsConfig {
  /// Default SVG output directory for `specdraw md`.
  pub out_dir: Option<PathBuf>,
  /// Default theme set for `specdraw md` (`both`, `light`, `dark`, ...).
  pub themes: Option<String>,
  /// Default managed embed style (`picture`, `dioxuspress`, `markdown`).
  pub embed: Option<String>,
}

/// Parsed project-level defaults from `specdraw.toml`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProjectConfig {
  /// Default document theme preset applied when a diagram omits `theme.preset`.
  pub theme: Option<ThemePreset>,
  /// Default visual theme token overrides applied when a diagram omits a given token.
  pub theme_tokens: ThemeTokens,
  /// Top-level `out_dir` fallback shared by `render` / `watch`.
  pub out_dir: Option<PathBuf>,
  /// Default strict lint mode (`true` fails on warnings).
  pub strict: Option<bool>,
  /// Custom external font directory and optional primary family overrides.
  pub fonts: FontsConfig,
  /// Optional custom local SVG icon directory (relative to `specdraw.toml`).
  pub icon_dir: Option<PathBuf>,
  /// Defaults for `specdraw render` and `specdraw watch`.
  pub render: RenderDefaultsConfig,
  /// Defaults for `specdraw md`.
  pub md: MdDefaultsConfig,
}

/// A `specdraw.toml` loaded from disk alongside its canonical source path and base directory.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedProjectConfig {
  pub path: PathBuf,
  pub base_dir: PathBuf,
  pub config: ProjectConfig,
}

impl LoadedProjectConfig {
  /// Resolves a relative path from `specdraw.toml` against `self.base_dir`.
  #[must_use]
  pub fn resolve_path(&self, raw: &Path) -> PathBuf {
    if raw.is_absolute() {
      raw.to_path_buf()
    } else {
      self.base_dir.join(raw)
    }
  }

  /// Returns the resolved custom font directory if configured in `specdraw.toml`.
  #[must_use]
  pub fn resolved_font_dir(&self) -> Option<PathBuf> {
    self
      .config
      .fonts
      .dir
      .as_deref()
      .map(|p| self.resolve_path(p))
  }

  /// Returns the resolved custom SVG icon directory if configured in `specdraw.toml`.
  #[must_use]
  pub fn resolved_icon_dir(&self) -> Option<PathBuf> {
    self
      .config
      .icon_dir
      .as_deref()
      .map(|p| self.resolve_path(p))
  }

  /// Builds a [`CustomIconRegistry`] honoring `CLI --icon-dir > specdraw.toml icon_dir`.
  #[cfg(not(target_arch = "wasm32"))]
  pub fn build_icon_registry(
    &self,
    cli_icon_dir: Option<&Path>,
  ) -> Result<CustomIconRegistry, String> {
    if let Some(dir) = cli_icon_dir {
      CustomIconRegistry::load_dir(dir).map_err(|e| format!("failed loading --icon-dir: {e}"))
    } else if let Some(dir) = self.resolved_icon_dir() {
      CustomIconRegistry::load_dir(&dir).map_err(|e| {
        format!(
          "failed loading icon_dir from '{}': {e}",
          self.path.display()
        )
      })
    } else {
      Ok(CustomIconRegistry::default())
    }
  }

  /// Returns the resolved render/watch output directory if configured.
  #[must_use]
  pub fn resolved_out_dir(&self) -> Option<PathBuf> {
    self
      .config
      .render
      .out_dir
      .as_deref()
      .or(self.config.out_dir.as_deref())
      .map(|p| self.resolve_path(p))
  }

  /// Returns the resolved `md` output directory if configured.
  #[must_use]
  pub fn resolved_md_out_dir(&self) -> Option<PathBuf> {
    self
      .config
      .md
      .out_dir
      .as_deref()
      .map(|p| self.resolve_path(p))
  }

  /// Builds a [`FontBundle`] starting from bundled SIL OFL fonts and layering
  /// `specdraw.toml` font directory and preferred family overrides.
  #[cfg(all(feature = "bundled-fonts", not(target_arch = "wasm32")))]
  pub fn build_font_bundle(&self, cli_font_dir: Option<&Path>) -> Result<FontBundle, String> {
    let mut bundle = FontBundle::bundled();
    if let Some(dir) = cli_font_dir {
      bundle
        .load_dir(dir)
        .map_err(|e| format!("failed loading --font-dir: {e}"))?;
    } else if let Some(dir) = self.resolved_font_dir() {
      bundle.load_dir(&dir).map_err(|e| {
        format!(
          "failed loading font_dir from '{}': {e}",
          self.path.display()
        )
      })?;
    }
    if let Some(sans) = self.config.fonts.sans.as_deref() {
      bundle = bundle.with_sans_family(sans);
    }
    if let Some(mono) = self.config.fonts.mono.as_deref() {
      bundle = bundle.with_mono_family(mono);
    }
    Ok(bundle)
  }
}

impl ProjectConfig {
  /// Parses a `specdraw.toml` string with exact 1-based line diagnostics.
  pub fn parse_toml(input: &str, source_label: &str) -> Result<Self, ConfigError> {
    let mut cfg = Self::default();
    let mut section = String::new();

    for (idx, raw_line) in input.lines().enumerate() {
      let line_no = idx + 1;
      let stripped = strip_toml_comment(raw_line, source_label, line_no)?;
      let line = stripped.trim();
      if line.is_empty() {
        continue;
      }

      if line.starts_with("[[") {
        if !line.ends_with("]]") {
          return Err(ConfigError::Parse {
            path: source_label.to_owned(),
            line: line_no,
            message: "unclosed TOML array-of-tables header (expected `]]`)".to_owned(),
          });
        }
        let header = line[2..line.len() - 2].trim();
        if !matches!(
          header,
          "rules.forbid_edge"
            | "rules.allow_only_edges"
            | "rules.max_fan_out_rule"
            | "rules.max_fan_out"
            | "rules.require_group_rule"
            | "rules.require_group"
        ) {
          return Err(ConfigError::Parse {
            path: source_label.to_owned(),
            line: line_no,
            message: format!(
              "unknown array table `[[{header}]]`; expected `[[rules.forbid_edge]]`, `[[rules.allow_only_edges]]`, `[[rules.max_fan_out_rule]]`, or `[[rules.require_group_rule]]`"
            ),
          });
        }
        section = "rules".to_owned();
        continue;
      }

      if line.starts_with('[') {
        if !line.ends_with(']') {
          return Err(ConfigError::Parse {
            path: source_label.to_owned(),
            line: line_no,
            message: "unclosed TOML section header (expected `]`)".to_owned(),
          });
        }
        let header = line[1..line.len() - 1].trim();
        if !matches!(
          header,
          "theme" | "theme.tokens" | "fonts" | "icons" | "render" | "md" | "lint" | "rules"
        ) {
          return Err(ConfigError::Parse {
            path: source_label.to_owned(),
            line: line_no,
            message: format!(
              "unknown section `[{header}]`; expected one of `[theme]`, `[theme.tokens]`, `[fonts]`, `[icons]`, `[render]`, `[md]`, `[lint]`, `[rules]`"
            ),
          });
        }
        section = header.to_owned();
        continue;
      }

      if section == "rules" {
        // Validated strictly by `RulesConfig::parse_toml` right after the loop.
        continue;
      }

      let Some((raw_key, raw_val)) = line.split_once('=') else {
        return Err(ConfigError::Parse {
          path: source_label.to_owned(),
          line: line_no,
          message: "expected `key = value` assignment or `[section]` header".to_owned(),
        });
      };
      let key = raw_key.trim();
      let val = raw_val.trim();
      if key.is_empty() || val.is_empty() {
        return Err(ConfigError::Parse {
          path: source_label.to_owned(),
          line: line_no,
          message: "both key and value must be non-empty in `key = value`".to_owned(),
        });
      }

      apply_kv(&mut cfg, &section, key, val, source_label, line_no)?;
    }

    // Also validate any `[rules]` / `[[rules.*]]` blocks in `specdraw.toml` strictly.
    let _ = crate::rules::parse_rules_toml(input, source_label)?;

    Ok(cfg)
  }

  /// Loads and parses a `specdraw.toml` file from an explicit path.
  #[cfg(not(target_arch = "wasm32"))]
  pub fn from_file(path: &Path) -> Result<LoadedProjectConfig, ConfigError> {
    let raw = fs::read_to_string(path).map_err(|source| ConfigError::Io {
      path: path.to_path_buf(),
      source,
    })?;
    let label = path.display().to_string();
    let config = Self::parse_toml(&raw, &label)?;
    let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let base_dir = abs
      .parent()
      .map(Path::to_path_buf)
      .unwrap_or_else(|| PathBuf::from("."));
    Ok(LoadedProjectConfig {
      path: abs,
      base_dir,
      config,
    })
  }

  /// Discovers the nearest `specdraw.toml` walking upward from `start_dir`,
  /// stopping after checking any directory that contains a `.git` repo boundary
  /// so unrelated parent directories outside the repository are never loaded.
  #[cfg(not(target_arch = "wasm32"))]
  pub fn discover(start_dir: &Path) -> Result<Option<LoadedProjectConfig>, ConfigError> {
    let mut cur = if start_dir.is_file() {
      start_dir
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
    } else {
      start_dir.to_path_buf()
    };

    loop {
      let candidate = cur.join(PROJECT_CONFIG_FILE);
      if candidate.is_file() {
        return Self::from_file(&candidate).map(Some);
      }
      if cur.join(".git").exists() {
        break;
      }
      let Some(parent) = cur.parent() else {
        break;
      };
      if parent == cur {
        break;
      }
      cur = parent.to_path_buf();
    }
    Ok(None)
  }

  /// Applies repository defaults from `self` onto `doc` while strictly honoring
  /// precedence: `document IR > specdraw.toml > built-in defaults`.
  ///
  /// When `raw_source` is supplied, checks whether the source IR explicitly set
  /// `theme.preset`; if so, the document's explicit preset (even `editorial-light`)
  /// is preserved untouched.
  pub fn apply_to_document(&self, doc: &mut Document, raw_source: Option<&str>) {
    if let Some(default_preset) = self.theme {
      let doc_has_explicit_preset = raw_source.is_some_and(source_has_explicit_theme_preset);
      if !doc_has_explicit_preset {
        doc.theme.preset = default_preset;
      }
    }

    if doc.theme.tokens.bg.is_none() {
      doc.theme.tokens.bg = self.theme_tokens.bg.clone();
    }
    if doc.theme.tokens.surface.is_none() {
      doc.theme.tokens.surface = self.theme_tokens.surface.clone();
    }
    if doc.theme.tokens.border.is_none() {
      doc.theme.tokens.border = self.theme_tokens.border.clone();
    }
    if doc.theme.tokens.ink.is_none() {
      doc.theme.tokens.ink = self.theme_tokens.ink.clone();
    }
    if doc.theme.tokens.muted.is_none() {
      doc.theme.tokens.muted = self.theme_tokens.muted.clone();
    }
    if doc.theme.tokens.accent.is_none() {
      doc.theme.tokens.accent = self.theme_tokens.accent.clone();
    }
  }

  /// Returns configured `render.formats` joined as comma-separated CLI string.
  #[must_use]
  pub fn render_formats_csv(&self) -> Option<String> {
    self
      .render
      .formats
      .as_ref()
      .filter(|v| !v.is_empty())
      .map(|v| v.join(","))
  }
}

/// Returns `true` when raw YAML or JSON IR text explicitly specifies `theme.preset`.
#[must_use]
pub fn source_has_explicit_theme_preset(raw: &str) -> bool {
  let parsed: Option<serde_json::Value> = if raw.trim_start().starts_with('{') {
    serde_json::from_str(raw).ok()
  } else {
    serde_saphyr::from_str(raw).ok()
  };
  parsed
    .as_ref()
    .and_then(|v| v.get("theme"))
    .and_then(|t| t.get("preset"))
    .is_some_and(|p| !p.is_null())
}

fn apply_kv(
  cfg: &mut ProjectConfig,
  section: &str,
  key: &str,
  raw_val: &str,
  path: &str,
  line: usize,
) -> Result<(), ConfigError> {
  let err = |msg: String| ConfigError::Parse {
    path: path.to_owned(),
    line,
    message: msg,
  };

  match (section, key) {
    ("", "theme") | ("theme", "preset") => {
      let s = parse_toml_string(raw_val, path, line)?;
      let preset = ThemePreset::parse(&s).ok_or_else(|| {
        err(format!(
          "invalid theme preset '{s}'; expected light, dark, blueprint, academic, or sketch"
        ))
      })?;
      cfg.theme = Some(preset);
    }
    ("", "out_dir") => {
      let s = parse_toml_string(raw_val, path, line)?;
      cfg.out_dir = Some(PathBuf::from(s));
    }
    ("", "font_dir") | ("fonts", "dir") => {
      let s = parse_toml_string(raw_val, path, line)?;
      if !s.trim().is_empty() {
        cfg.fonts.dir = Some(PathBuf::from(s));
      }
    }
    ("", "icon_dir") | ("icons", "dir") => {
      let s = parse_toml_string(raw_val, path, line)?;
      if !s.trim().is_empty() {
        cfg.icon_dir = Some(PathBuf::from(s));
      }
    }
    ("fonts", "sans") => {
      let s = parse_toml_string(raw_val, path, line)?;
      if !s.trim().is_empty() {
        cfg.fonts.sans = Some(s);
      }
    }
    ("fonts", "mono") => {
      let s = parse_toml_string(raw_val, path, line)?;
      if !s.trim().is_empty() {
        cfg.fonts.mono = Some(s);
      }
    }
    ("", "strict") | ("lint", "strict") => {
      cfg.strict = Some(parse_toml_bool(raw_val, path, line)?);
    }
    ("theme.tokens", token_key @ ("bg" | "surface" | "border" | "ink" | "muted" | "accent")) => {
      let s = parse_toml_string(raw_val, path, line)?;
      let hex = normalize_hex_color(&s).ok_or_else(|| {
        err(format!(
          "invalid hex color '{s}' for theme.tokens.{token_key}; expected #RRGGBB"
        ))
      })?;
      match token_key {
        "bg" => cfg.theme_tokens.bg = Some(hex),
        "surface" => cfg.theme_tokens.surface = Some(hex),
        "border" => cfg.theme_tokens.border = Some(hex),
        "ink" => cfg.theme_tokens.ink = Some(hex),
        "muted" => cfg.theme_tokens.muted = Some(hex),
        "accent" => cfg.theme_tokens.accent = Some(hex),
        _ => {}
      }
    }
    ("render", "out_dir") => {
      let s = parse_toml_string(raw_val, path, line)?;
      cfg.render.out_dir = Some(PathBuf::from(s));
    }
    ("render", "themes") => {
      let s = parse_toml_string(raw_val, path, line)?;
      validate_themes_value(&s).map_err(err)?;
      cfg.render.themes = Some(s);
    }
    ("render", "formats") => {
      let items = if raw_val.starts_with('[') {
        parse_toml_string_array(raw_val, path, line)?
      } else {
        parse_toml_string(raw_val, path, line)?
          .split(',')
          .map(|s| s.trim().to_owned())
          .filter(|s| !s.is_empty())
          .collect()
      };
      if items.is_empty() {
        return Err(err(
          "render.formats must contain at least one format".to_owned(),
        ));
      }
      for fmt in &items {
        if !matches!(
          fmt.to_ascii_lowercase().as_str(),
          "svg" | "png" | "pdf" | "pptx"
        ) {
          return Err(err(format!(
            "unsupported render format '{fmt}'; expected svg, png, pdf, or pptx"
          )));
        }
      }
      cfg.render.formats = Some(items);
    }
    ("render", "scale") => {
      let scale = parse_toml_f32(raw_val, path, line)?;
      if !scale.is_finite() || !(0.25..=8.0).contains(&scale) {
        return Err(err(format!(
          "invalid render.scale {scale}; expected a finite number in 0.25..=8.0"
        )));
      }
      cfg.render.scale = Some(scale);
    }
    ("md", "out_dir") => {
      let s = parse_toml_string(raw_val, path, line)?;
      cfg.md.out_dir = Some(PathBuf::from(s));
    }
    ("md", "themes") => {
      let s = parse_toml_string(raw_val, path, line)?;
      validate_themes_value(&s).map_err(err)?;
      cfg.md.themes = Some(s);
    }
    ("md", "embed") => {
      let s = parse_toml_string(raw_val, path, line)?;
      if !matches!(
        s.trim().to_ascii_lowercase().as_str(),
        "picture" | "html" | "dioxuspress" | "markdown" | "md"
      ) {
        return Err(err(format!(
          "invalid md.embed '{s}'; expected picture, dioxuspress, or markdown"
        )));
      }
      cfg.md.embed = Some(s);
    }
    _ => {
      let full_key = if section.is_empty() {
        key.to_owned()
      } else {
        format!("{section}.{key}")
      };
      return Err(err(format!("unknown config key `{full_key}`")));
    }
  }
  Ok(())
}

fn validate_themes_value(raw: &str) -> Result<(), String> {
  match raw.trim().to_ascii_lowercase().as_str() {
    "doc" | "light" | "editorial-light" | "dark" | "editorial-dark" | "both" | "blueprint"
    | "academic" | "sketch" | "all" => Ok(()),
    other => Err(format!(
      "invalid themes value '{other}'; expected doc, light, dark, both, blueprint, academic, sketch, or all"
    )),
  }
}

fn strip_toml_comment<'a>(
  line: &'a str,
  path: &str,
  line_no: usize,
) -> Result<&'a str, ConfigError> {
  let mut in_double = false;
  let mut in_single = false;
  let mut escaped = false;
  for (byte_idx, ch) in line.char_indices() {
    if in_double {
      if escaped {
        escaped = false;
      } else if ch == '\\' {
        escaped = true;
      } else if ch == '"' {
        in_double = false;
      }
    } else if in_single {
      if ch == '\'' {
        in_single = false;
      }
    } else {
      match ch {
        '"' => in_double = true,
        '\'' => in_single = true,
        '#' => return Ok(&line[..byte_idx]),
        _ => {}
      }
    }
  }
  if in_double || in_single {
    return Err(ConfigError::Parse {
      path: path.to_owned(),
      line: line_no,
      message: "unterminated string literal".to_owned(),
    });
  }
  Ok(line)
}

fn parse_toml_string(raw: &str, path: &str, line: usize) -> Result<String, ConfigError> {
  let trimmed = raw.trim();
  if let Some(inner) = trimmed
    .strip_prefix('\'')
    .and_then(|s| s.strip_suffix('\''))
  {
    return Ok(inner.to_owned());
  }
  let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
    return Err(ConfigError::Parse {
      path: path.to_owned(),
      line,
      message: format!("expected quoted string, found `{trimmed}`"),
    });
  };
  let mut out = String::with_capacity(inner.len());
  let mut chars = inner.chars();
  while let Some(ch) = chars.next() {
    if ch == '\\' {
      let Some(esc) = chars.next() else {
        return Err(ConfigError::Parse {
          path: path.to_owned(),
          line,
          message: "trailing backslash in string literal".to_owned(),
        });
      };
      match esc {
        '"' => out.push('"'),
        '\\' => out.push('\\'),
        'n' => out.push('\n'),
        't' => out.push('\t'),
        'r' => out.push('\r'),
        other => {
          return Err(ConfigError::Parse {
            path: path.to_owned(),
            line,
            message: format!("unsupported escape sequence `\\{other}`"),
          });
        }
      }
    } else {
      out.push(ch);
    }
  }
  Ok(out)
}

fn parse_toml_bool(raw: &str, path: &str, line: usize) -> Result<bool, ConfigError> {
  match raw.trim() {
    "true" => Ok(true),
    "false" => Ok(false),
    other => Err(ConfigError::Parse {
      path: path.to_owned(),
      line,
      message: format!("expected boolean (`true` or `false`), found `{other}`"),
    }),
  }
}

fn parse_toml_f32(raw: &str, path: &str, line: usize) -> Result<f32, ConfigError> {
  raw.trim().parse::<f32>().map_err(|_| ConfigError::Parse {
    path: path.to_owned(),
    line,
    message: format!("expected number, found `{}`", raw.trim()),
  })
}

fn parse_toml_string_array(raw: &str, path: &str, line: usize) -> Result<Vec<String>, ConfigError> {
  let trimmed = raw.trim();
  let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
    return Err(ConfigError::Parse {
      path: path.to_owned(),
      line,
      message: "unclosed TOML array (expected `]`)".to_owned(),
    });
  };
  let mut items = Vec::new();
  let mut start = 0usize;
  let mut in_double = false;
  let mut in_single = false;
  let mut escaped = false;
  for (byte_idx, ch) in inner.char_indices() {
    if in_double {
      if escaped {
        escaped = false;
      } else if ch == '\\' {
        escaped = true;
      } else if ch == '"' {
        in_double = false;
      }
    } else if in_single {
      if ch == '\'' {
        in_single = false;
      }
    } else {
      match ch {
        '"' => in_double = true,
        '\'' => in_single = true,
        ',' => {
          let part = inner[start..byte_idx].trim();
          if !part.is_empty() {
            items.push(parse_toml_string(part, path, line)?);
          }
          start = byte_idx + 1;
        }
        _ => {}
      }
    }
  }
  let tail = inner[start..].trim();
  if !tail.is_empty() {
    items.push(parse_toml_string(tail, path, line)?);
  }
  Ok(items)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_full_specdraw_toml_and_reports_exact_line_on_errors() {
    let raw = r##"
# Repository defaults
theme = "academic"
out_dir = "docs/out"
font_dir = "assets/fonts"
icon_dir = "assets/icons"
strict = true

[theme.tokens]
accent = "#2563eb"
bg = "#FFFFFF"

[fonts]
sans = "Inter"
mono = "JetBrains Mono"

[render]
formats = ["svg", "png", "pdf"]
themes = "both"
scale = 3.0

[md]
embed = "dioxuspress"
themes = "both"
out_dir = "./diagrams"

[rules]
forbid_cycles = true
max_fan_out = 6

[[rules.forbid_edge]]
id = "no-frontend-to-db"
from = "group:clients"
to = "group:data"
"##;
    let cfg = ProjectConfig::parse_toml(raw, "specdraw.toml").expect("parse valid toml");
    assert_eq!(cfg.theme, Some(ThemePreset::Academic));
    assert_eq!(cfg.out_dir, Some(PathBuf::from("docs/out")));
    assert_eq!(cfg.fonts.dir, Some(PathBuf::from("assets/fonts")));
    assert_eq!(cfg.icon_dir, Some(PathBuf::from("assets/icons")));
    assert_eq!(cfg.fonts.sans.as_deref(), Some("Inter"));
    assert_eq!(cfg.fonts.mono.as_deref(), Some("JetBrains Mono"));
    assert_eq!(cfg.strict, Some(true));
    assert_eq!(cfg.theme_tokens.accent.as_deref(), Some("#2563EB"));
    assert_eq!(cfg.theme_tokens.bg.as_deref(), Some("#FFFFFF"));
    assert_eq!(cfg.render_formats_csv().as_deref(), Some("svg,png,pdf"));
    assert_eq!(cfg.render.scale, Some(3.0));
    assert_eq!(cfg.md.embed.as_deref(), Some("dioxuspress"));

    // Exact line number reported on unknown key.
    let bad_key = "theme = \"dark\"\nunknown_flag = true\n";
    let err = ProjectConfig::parse_toml(bad_key, "specdraw.toml").expect_err("reject unknown key");
    let msg = err.to_string();
    assert!(msg.contains("specdraw.toml:2:"), "got: {msg}");
    assert!(msg.contains("unknown_flag"), "got: {msg}");

    // Exact line number on invalid hex color.
    let bad_hex = "[theme.tokens]\naccent = \"blue\"\n";
    let err_hex = ProjectConfig::parse_toml(bad_hex, "specdraw.toml").expect_err("reject hex");
    assert!(err_hex.to_string().contains("specdraw.toml:2:"));

    // Exact line number on unterminated string.
    let bad_str = "theme = \"dark\n";
    let err_str = ProjectConfig::parse_toml(bad_str, "specdraw.toml").expect_err("reject string");
    assert!(err_str.to_string().contains("specdraw.toml:1:"));
  }

  #[test]
  fn apply_to_document_enforces_ir_over_project_config_precedence() {
    let cfg = ProjectConfig::parse_toml(
      "theme = \"blueprint\"\n[theme.tokens]\naccent = \"#2563EB\"\nbg = \"#0B1220\"\n",
      "specdraw.toml",
    )
    .expect("parse cfg");

    // 1. Document omitting `theme.preset` inherits `specdraw.toml` theme + tokens.
    let raw_minimal = r#"
version: "0.1"
meta:
  title: "Minimal"
diagram:
  kind: "flowchart"
  nodes: [{ id: "a", label: "A" }]
  edges: []
"#;
    let mut doc_min = Document::parse(raw_minimal).expect("parse minimal");
    cfg.apply_to_document(&mut doc_min, Some(raw_minimal));
    assert_eq!(doc_min.theme.preset, ThemePreset::Blueprint);
    assert_eq!(doc_min.theme.tokens.accent.as_deref(), Some("#2563EB"));
    assert_eq!(doc_min.theme.tokens.bg.as_deref(), Some("#0B1220"));

    // 2. Document explicitly setting `theme.preset: editorial-light` + `accent` keeps IR values,
    // while still inheriting omitted `bg` token from `specdraw.toml`.
    let raw_explicit = r##"
version: "0.1"
meta:
  title: "Explicit"
theme:
  preset: "editorial-light"
  tokens:
    accent: "#DC2626"
diagram:
  kind: "flowchart"
  nodes: [{ id: "a", label: "A" }]
  edges: []
"##;
    let mut doc_exp = Document::parse(raw_explicit).expect("parse explicit");
    cfg.apply_to_document(&mut doc_exp, Some(raw_explicit));
    assert_eq!(doc_exp.theme.preset, ThemePreset::EditorialLight);
    assert_eq!(doc_exp.theme.tokens.accent.as_deref(), Some("#DC2626"));
    assert_eq!(doc_exp.theme.tokens.bg.as_deref(), Some("#0B1220"));
  }

  #[cfg(not(target_arch = "wasm32"))]
  #[test]
  fn discover_walks_upward_and_respects_git_repo_isolation_boundary() {
    let unique = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map(|d| d.as_nanos())
      .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("specdraw-cfg-discover-{unique}"));
    let outer_cfg = root.join("specdraw.toml");
    let repo_a = root.join("repo-a");
    let repo_a_nested = repo_a.join("docs/sub");
    let repo_b = root.join("repo-b");
    let repo_b_nested = repo_b.join("docs");

    fs::create_dir_all(&repo_a_nested).expect("mkdir repo_a");
    fs::create_dir_all(repo_a.join(".git")).expect("mkdir repo_a .git");
    fs::create_dir_all(&repo_b_nested).expect("mkdir repo_b");
    fs::create_dir_all(repo_b.join(".git")).expect("mkdir repo_b .git");

    // Outer config outside both git repos must NOT leak across `.git` boundary into repo_b.
    fs::write(&outer_cfg, "theme = \"sketch\"\n").expect("write outer cfg");
    fs::write(
      repo_a.join("specdraw.toml"),
      "theme = \"academic\"\nout_dir = \"build/diagrams\"\n",
    )
    .expect("write repo_a cfg");

    let found_a = ProjectConfig::discover(&repo_a_nested)
      .expect("discover repo_a")
      .expect("must find repo_a/specdraw.toml");
    assert_eq!(found_a.config.theme, Some(ThemePreset::Academic));
    assert!(
      found_a
        .resolved_out_dir()
        .expect("out_dir")
        .ends_with("repo-a/build/diagrams")
    );

    // repo_b has `.git` and no `specdraw.toml` -> must NOT cross `.git` into outer `sketch` config!
    let found_b = ProjectConfig::discover(&repo_b_nested).expect("discover repo_b");
    assert!(
      found_b.is_none(),
      "discovery must stop at .git boundary and never leak parent config"
    );

    let _ = fs::remove_dir_all(&root);
  }
}
