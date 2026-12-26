//! Persistent user preferences for `specdraw-studio` code editors
//! (IR YAML/JSON editor and Mermaid import source editor).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Minimum supported code editor font size in CSS pixels.
pub const MIN_CODE_FONT_SIZE_PX: u8 = 10;
/// Default code editor font size in CSS pixels.
pub const DEFAULT_CODE_FONT_SIZE_PX: u8 = 12;
/// Maximum supported code editor font size in CSS pixels.
pub const MAX_CODE_FONT_SIZE_PX: u8 = 20;

/// Selectable font family presets for IR & Mermaid code surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CodeFontPreset {
  /// Built-in SIL OFL 1.1 strict 2:1 CJK+Latin monospace font (`Maple Mono CN`).
  #[default]
  MapleMonoCn,
  /// Built-in SIL OFL 1.1 `JetBrains Mono` paired with bundled `Noto Sans SC`.
  JetBrainsMono,
  /// System `Monaco` (macOS favorite) with built-in CJK monospace fallback.
  Monaco,
  /// System `SF Mono` (macOS) with built-in CJK monospace fallback.
  SfMono,
  /// System `Menlo` (macOS) with built-in CJK monospace fallback.
  Menlo,
  /// OS default monospace (`ui-monospace`) with built-in CJK monospace fallback.
  SystemMono,
  /// User-entered custom font family name(s) with safe built-in fallbacks.
  Custom,
}

impl CodeFontPreset {
  /// All presets in UI display order.
  pub const ALL: &'static [Self] = &[
    Self::MapleMonoCn,
    Self::JetBrainsMono,
    Self::Monaco,
    Self::SfMono,
    Self::Menlo,
    Self::SystemMono,
    Self::Custom,
  ];

  /// Stable serialized identifier used for `<option value>` and persistence.
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::MapleMonoCn => "maple-mono-cn",
      Self::JetBrainsMono => "jetbrains-mono",
      Self::Monaco => "monaco",
      Self::SfMono => "sf-mono",
      Self::Menlo => "menlo",
      Self::SystemMono => "system-mono",
      Self::Custom => "custom",
    }
  }

  /// Parses a preset string, falling back to [`Self::MapleMonoCn`].
  #[must_use]
  pub fn parse(raw: &str) -> Self {
    match raw.trim().to_ascii_lowercase().as_str() {
      "maple-mono-cn" => Self::MapleMonoCn,
      "jetbrains-mono" => Self::JetBrainsMono,
      "monaco" => Self::Monaco,
      "sf-mono" => Self::SfMono,
      "menlo" => Self::Menlo,
      "system-mono" => Self::SystemMono,
      "custom" => Self::Custom,
      _ => Self::MapleMonoCn,
    }
  }

  /// Human-readable UI label shown in the settings selector.
  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::MapleMonoCn => "Maple Mono CN (Built-in CJK 2:1)",
      Self::JetBrainsMono => "JetBrains Mono (Built-in)",
      Self::Monaco => "Monaco (System)",
      Self::SfMono => "SF Mono (System)",
      Self::Menlo => "Menlo (System)",
      Self::SystemMono => "System Monospace",
      Self::Custom => "Custom Font Family…",
    }
  }
}

/// Persisted typography preferences for Studio's IR & Mermaid code surfaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorPreferences {
  pub font_preset: CodeFontPreset,
  pub custom_font_family: String,
  pub font_size_px: u8,
}

impl Default for EditorPreferences {
  fn default() -> Self {
    Self {
      font_preset: CodeFontPreset::MapleMonoCn,
      custom_font_family: String::new(),
      font_size_px: DEFAULT_CODE_FONT_SIZE_PX,
    }
  }
}

impl EditorPreferences {
  /// Clamps `font_size_px` and normalizes whitespace in `custom_font_family`.
  #[must_use]
  pub fn sanitized(mut self) -> Self {
    self.font_size_px = self
      .font_size_px
      .clamp(MIN_CODE_FONT_SIZE_PX, MAX_CODE_FONT_SIZE_PX);
    self.custom_font_family = sanitize_custom_font_input(&self.custom_font_family);
    self
  }

  /// Computes an integer CSS pixel line-height (`~1.55x`) so `<pre>`, `<textarea>`,
  /// and line-number `.hl-ln` rows never suffer subpixel drift.
  #[must_use]
  pub fn line_height_px(&self) -> u8 {
    let size = self
      .font_size_px
      .clamp(MIN_CODE_FONT_SIZE_PX, MAX_CODE_FONT_SIZE_PX);
    let computed = (f64::from(size) * 1.55).round();
    u8::try_from(computed as i64).unwrap_or(19).max(size + 4)
  }

  /// Resolves a safe CSS `font-family` stack ending with built-in CJK+Latin fallbacks.
  #[must_use]
  pub fn resolved_css_font_family(&self) -> String {
    const BUILTIN_FALLBACK: &str =
      "'Maple Mono CN', 'JetBrains Mono', 'Noto Sans SC', ui-monospace, monospace";
    match self.font_preset {
      CodeFontPreset::MapleMonoCn => BUILTIN_FALLBACK.to_owned(),
      CodeFontPreset::JetBrainsMono => {
        "'JetBrains Mono', 'Maple Mono CN', 'Noto Sans SC', ui-monospace, monospace".to_owned()
      }
      CodeFontPreset::Monaco => format!("'Monaco', {BUILTIN_FALLBACK}"),
      CodeFontPreset::SfMono => format!("'SF Mono', 'SFNS Mono', {BUILTIN_FALLBACK}"),
      CodeFontPreset::Menlo => format!("'Menlo', {BUILTIN_FALLBACK}"),
      CodeFontPreset::SystemMono => {
        format!("ui-monospace, 'Cascadia Mono', 'Consolas', {BUILTIN_FALLBACK}")
      }
      CodeFontPreset::Custom => {
        let families = parse_sanitized_custom_families(&self.custom_font_family);
        if families.is_empty() {
          BUILTIN_FALLBACK.to_owned()
        } else {
          let quoted = families
            .into_iter()
            .map(|f| format!("'{f}'"))
            .collect::<Vec<_>>()
            .join(", ");
          format!("{quoted}, {BUILTIN_FALLBACK}")
        }
      }
    }
  }

  /// Builds inline CSS custom property declarations for `.studio-shell`.
  #[must_use]
  pub fn css_var_style(&self) -> String {
    let size = self
      .font_size_px
      .clamp(MIN_CODE_FONT_SIZE_PX, MAX_CODE_FONT_SIZE_PX);
    let lh = self.line_height_px();
    let family = self.resolved_css_font_family();
    format!(
      "--studio-code-font: {family}; --studio-code-size: {size}px; --studio-code-line-height: {lh}px;"
    )
  }

  /// Builds a `:root` CSS rule declaring Studio's code typography custom
  /// properties so both `.studio-shell` and sibling overlays (such as the
  /// Mermaid import dialog) inherit the active font family and size.
  #[must_use]
  pub fn root_css_rule(&self) -> String {
    format!(":root {{ {} }}", self.css_var_style())
  }

  /// Returns `true` when all values match [`Self::default`].
  #[must_use]
  pub fn is_default(&self) -> bool {
    let d = Self::default();
    self.font_preset == d.font_preset
      && self.font_size_px == d.font_size_px
      && self.custom_font_family.trim().is_empty()
  }
}

/// Strips CSS-breaking characters (`;`, `{`, `}`, quotes, backslashes, control chars)
/// while keeping letters, digits, spaces, hyphens, underscores, commas, and CJK names.
#[must_use]
pub fn sanitize_custom_font_input(raw: &str) -> String {
  let cleaned: String = raw
    .chars()
    .filter(|&c| {
      !c.is_control()
        && !matches!(
          c,
          ';' | '{' | '}' | '"' | '\'' | '\\' | '<' | '>' | '(' | ')' | ':'
        )
    })
    .take(120)
    .collect();
  cleaned.trim().to_owned()
}

fn parse_sanitized_custom_families(raw: &str) -> Vec<String> {
  sanitize_custom_font_input(raw)
    .split(',')
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(str::to_owned)
    .collect()
}

/// Returns the standard OS configuration path for `SpecDraw`'s `preferences.json`.
#[must_use]
pub fn default_preferences_store_path() -> Option<PathBuf> {
  #[cfg(target_os = "macos")]
  {
    std::env::var_os("HOME").map(|home| {
      PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("SpecDraw")
        .join("preferences.json")
    })
  }
  #[cfg(target_os = "windows")]
  {
    std::env::var_os("APPDATA").map(|appdata| {
      PathBuf::from(appdata)
        .join("SpecDraw")
        .join("preferences.json")
    })
  }
  #[cfg(not(any(target_os = "macos", target_os = "windows")))]
  {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
      return Some(PathBuf::from(xdg).join("specdraw").join("preferences.json"));
    }
    std::env::var_os("HOME").map(|home| {
      PathBuf::from(home)
        .join(".config")
        .join("specdraw")
        .join("preferences.json")
    })
  }
}

/// Loads [`EditorPreferences`] from `store_path`, returning sanitized defaults if
/// missing or malformed.
#[must_use]
pub fn load_editor_preferences_from(store_path: &Path) -> EditorPreferences {
  let Ok(raw) = fs::read_to_string(store_path) else {
    return EditorPreferences::default();
  };
  serde_json::from_str::<EditorPreferences>(&raw)
    .unwrap_or_default()
    .sanitized()
}

/// Atomically persists sanitized [`EditorPreferences`] to `store_path`.
pub fn save_editor_preferences_to(
  store_path: &Path,
  prefs: &EditorPreferences,
) -> Result<(), String> {
  if let Some(parent) = store_path.parent()
    && !parent.as_os_str().is_empty()
  {
    fs::create_dir_all(parent).map_err(|e| {
      format!(
        "failed to create preferences directory {}: {e}",
        parent.display()
      )
    })?;
  }
  let clean = prefs.clone().sanitized();
  let json = serde_json::to_string_pretty(&clean)
    .map_err(|e| format!("failed to serialize preferences: {e}"))?;
  let file_name = store_path
    .file_name()
    .and_then(|n| n.to_str())
    .unwrap_or("preferences.json");
  let tmp_path = store_path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
  fs::write(&tmp_path, json).map_err(|e| {
    format!(
      "failed to write temp preferences file {}: {e}",
      tmp_path.display()
    )
  })?;
  if let Err(err) = fs::rename(&tmp_path, store_path) {
    let _ = fs::remove_file(&tmp_path);
    return Err(format!(
      "failed to commit preferences file {}: {err}",
      store_path.display()
    ));
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;
  use tempfile::tempdir;

  #[test]
  fn default_preferences_use_maple_mono_cn_and_integer_line_height() {
    let prefs = EditorPreferences::default();
    assert_eq!(prefs.font_preset, CodeFontPreset::MapleMonoCn);
    assert_eq!(prefs.font_size_px, 12);
    assert_eq!(prefs.line_height_px(), 19);
    assert!(prefs.is_default());
    assert!(
      prefs
        .resolved_css_font_family()
        .starts_with("'Maple Mono CN'")
    );
    let style = prefs.css_var_style();
    assert!(style.contains("--studio-code-size: 12px;"));
    assert!(style.contains("--studio-code-line-height: 19px;"));
    let root_rule = prefs.root_css_rule();
    assert!(root_rule.starts_with(":root { --studio-code-font: 'Maple Mono CN'"));
    assert!(root_rule.ends_with("--studio-code-line-height: 19px; }"));
  }

  #[test]
  fn custom_font_sanitizes_css_injection_and_preserves_multi_family_and_cjk_names() {
    let prefs = EditorPreferences {
      font_preset: CodeFontPreset::Custom,
      custom_font_family: "Monaco; background: red;, 'Sarasa Mono SC', 霞鹜文楷等宽".to_owned(),
      font_size_px: 99,
    }
    .sanitized();
    assert_eq!(prefs.font_size_px, MAX_CODE_FONT_SIZE_PX);
    assert_eq!(prefs.line_height_px(), 31);
    let family = prefs.resolved_css_font_family();
    assert!(!family.contains(';'));
    assert!(!family.contains('{'));
    assert!(!family.contains(':'));
    assert!(family.contains("'Sarasa Mono SC'"));
    assert!(family.contains("'霞鹜文楷等宽'"));
    assert!(
      family
        .ends_with("'Maple Mono CN', 'JetBrains Mono', 'Noto Sans SC', ui-monospace, monospace")
    );

    // Empty custom input falls back cleanly to built-in Maple Mono CN.
    let empty_custom = EditorPreferences {
      font_preset: CodeFontPreset::Custom,
      custom_font_family: " ;;; ".to_owned(),
      font_size_px: 5,
    }
    .sanitized();
    assert_eq!(empty_custom.font_size_px, MIN_CODE_FONT_SIZE_PX);
    assert!(
      empty_custom
        .resolved_css_font_family()
        .starts_with("'Maple Mono CN'")
    );
  }

  #[test]
  fn preferences_roundtrip_atomically_and_recover_from_corrupt_json() {
    let dir = tempdir().expect("tempdir");
    let store = dir.path().join("preferences.json");

    // Missing file returns defaults.
    assert_eq!(
      load_editor_preferences_from(&store),
      EditorPreferences::default()
    );

    let custom = EditorPreferences {
      font_preset: CodeFontPreset::Monaco,
      custom_font_family: String::new(),
      font_size_px: 14,
    };
    save_editor_preferences_to(&store, &custom).expect("save prefs");
    let loaded = load_editor_preferences_from(&store);
    assert_eq!(loaded, custom);
    assert!(loaded.resolved_css_font_family().starts_with("'Monaco',"));

    // Corrupt JSON recovers safely to defaults.
    fs::write(&store, "{broken json").expect("write corrupt");
    assert_eq!(
      load_editor_preferences_from(&store),
      EditorPreferences::default()
    );
  }
}
