//! Persistent app-level preferences for `specdraw-studio` (`preferences.json`).
//!
//! Backward-compatible with legacy Stage 10 `preferences.json` files that stored
//! only `font_preset`, `custom_font_family`, and `font_size_px` at the top level.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specdraw_core::ir::ThemePreset;

use crate::i18n::UiLocale;
use crate::state::{ExportThemeMode, FlowPreviewMode};

/// Minimum supported code editor font size in CSS pixels.
pub const MIN_CODE_FONT_SIZE_PX: u8 = 10;
/// Default code editor font size in CSS pixels.
pub const DEFAULT_CODE_FONT_SIZE_PX: u8 = 12;
/// Maximum supported code editor font size in CSS pixels.
pub const MAX_CODE_FONT_SIZE_PX: u8 = 20;

/// Minimum supported PNG export scale multiplier (`1x`).
pub const MIN_PNG_SCALE: u8 = 1;
/// Default PNG export scale multiplier (`2x` Retina).
pub const DEFAULT_PNG_SCALE: u8 = 2;
/// Maximum supported PNG export scale multiplier (`3x` Print).
pub const MAX_PNG_SCALE: u8 = 3;

/// User language preference persisted in `preferences.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LocalePreference {
  /// Follow OS language (macOS `NSLocale::preferredLanguages`, Linux/Windows `LC_ALL`/`LANG`).
  #[default]
  System,
  /// Always display Studio UI in English.
  En,
  /// Always display Studio UI in Simplified Chinese (`zh-CN`).
  ZhCn,
}

impl LocalePreference {
  /// All selectable locale options in UI display order.
  pub const ALL: [Self; 3] = [Self::System, Self::En, Self::ZhCn];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::System => "system",
      Self::En => "en",
      Self::ZhCn => "zh-cn",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Self {
    match raw.trim().to_ascii_lowercase().as_str() {
      "en" => Self::En,
      "zh-cn" | "zh_cn" | "zh" => Self::ZhCn,
      _ => Self::System,
    }
  }

  /// Resolves this preference against the current host OS locale.
  #[must_use]
  pub fn resolve(self) -> UiLocale {
    self.resolve_with(detect_system_locale())
  }

  /// Pure deterministic resolver given a pre-detected system locale.
  #[must_use]
  pub const fn resolve_with(self, system: UiLocale) -> UiLocale {
    match self {
      Self::System => system,
      Self::En => UiLocale::En,
      Self::ZhCn => UiLocale::ZhCn,
    }
  }
}

/// Studio window chrome appearance preference persisted in `preferences.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UiAppearance {
  /// Mirror the active diagram's Light/Dark preset (preserves original default).
  #[default]
  FollowDocument,
  /// Always keep Studio chrome in Light mode.
  Light,
  /// Always keep Studio chrome in Dark mode.
  Dark,
}

impl UiAppearance {
  /// All appearance options in UI display order.
  pub const ALL: [Self; 3] = [Self::FollowDocument, Self::Light, Self::Dark];

  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::FollowDocument => "follow-document",
      Self::Light => "light",
      Self::Dark => "dark",
    }
  }

  #[must_use]
  pub fn parse(raw: &str) -> Self {
    match raw.trim().to_ascii_lowercase().as_str() {
      "light" => Self::Light,
      "dark" => Self::Dark,
      _ => Self::FollowDocument,
    }
  }

  /// Resolves whether the Studio window chrome should render dark for the given document theme.
  #[must_use]
  pub const fn is_dark(self, doc_preset: ThemePreset) -> bool {
    match self {
      Self::FollowDocument => doc_preset.is_dark(),
      Self::Light => false,
      Self::Dark => true,
    }
  }
}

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

  /// Default English UI label (localized variants live in [`crate::i18n::code_font_preset_label`]).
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

/// Persisted application-wide preferences for `SpecDraw`.
///
/// All fields default safely via `#[serde(default)]` so legacy Stage 10 files
/// containing only `font_preset`/`custom_font_family`/`font_size_px` upgrade seamlessly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StudioPreferences {
  // General
  pub locale: LocalePreference,
  pub appearance: UiAppearance,

  // Code Editor (exact legacy top-level field names preserved)
  pub font_preset: CodeFontPreset,
  pub custom_font_family: String,
  pub font_size_px: u8,
  pub auto_apply_ir: bool,

  // Canvas & Import
  pub show_grid: bool,
  pub default_flow_mode: FlowPreviewMode,
  pub mermaid_auto_enhance: bool,
  /// Optional external `.ttf` / `.otf` / `.ttc` font directory for diagram text fallback.
  pub custom_font_dir: String,
  /// Optional external `.svg` icon directory for team/brand architecture icons.
  pub custom_icon_dir: String,

  // Export defaults
  pub default_png_scale: u8,
  pub default_export_themes: ExportThemeMode,
}

impl Default for StudioPreferences {
  fn default() -> Self {
    Self {
      locale: LocalePreference::System,
      appearance: UiAppearance::FollowDocument,
      font_preset: CodeFontPreset::MapleMonoCn,
      custom_font_family: String::new(),
      font_size_px: DEFAULT_CODE_FONT_SIZE_PX,
      auto_apply_ir: true,
      show_grid: true,
      default_flow_mode: FlowPreviewMode::Hover,
      mermaid_auto_enhance: false,
      custom_font_dir: String::new(),
      custom_icon_dir: String::new(),
      default_png_scale: DEFAULT_PNG_SCALE,
      default_export_themes: ExportThemeMode::Both,
    }
  }
}

impl StudioPreferences {
  /// Clamps numeric preferences and normalizes whitespace / CSS safety in `custom_font_family`.
  #[must_use]
  pub fn sanitized(mut self) -> Self {
    self.font_size_px = self
      .font_size_px
      .clamp(MIN_CODE_FONT_SIZE_PX, MAX_CODE_FONT_SIZE_PX);
    self.custom_font_family = sanitize_custom_font_input(&self.custom_font_family);
    self.custom_font_dir = self.custom_font_dir.trim().to_owned();
    self.custom_icon_dir = self.custom_icon_dir.trim().to_owned();
    self.default_png_scale = self.default_png_scale.clamp(MIN_PNG_SCALE, MAX_PNG_SCALE);
    self
  }

  /// Returns the trimmed custom font directory path when configured.
  #[must_use]
  pub fn custom_font_dir_path(&self) -> Option<PathBuf> {
    let trimmed = self.custom_font_dir.trim();
    if trimmed.is_empty() {
      None
    } else {
      Some(PathBuf::from(trimmed))
    }
  }

  /// Returns the trimmed custom SVG icon directory path when configured.
  #[must_use]
  pub fn custom_icon_dir_path(&self) -> Option<PathBuf> {
    let trimmed = self.custom_icon_dir.trim();
    if trimmed.is_empty() {
      None
    } else {
      Some(PathBuf::from(trimmed))
    }
  }

  /// Resolves the effective [`UiLocale`] using host OS detection when set to `System`.
  #[must_use]
  pub fn effective_locale(&self) -> UiLocale {
    self.locale.resolve()
  }

  /// Resolves the effective [`UiLocale`] against an explicit system locale (deterministic in tests).
  #[must_use]
  pub const fn effective_locale_with_system(&self, system: UiLocale) -> UiLocale {
    self.locale.resolve_with(system)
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
  /// properties so both `.studio-shell` and sibling overlays inherit the active font.
  #[must_use]
  pub fn root_css_rule(&self) -> String {
    format!(":root {{ {} }}", self.css_var_style())
  }

  /// Builds a `:root` CSS rule combining code typography custom properties and
  /// `color-scheme` so native WebView scrollbars & controls match the active chrome theme.
  #[must_use]
  pub fn root_css_rule_with_scheme(&self, chrome_is_dark: bool) -> String {
    let scheme = if chrome_is_dark { "dark" } else { "light" };
    format!(
      "{} :root {{ color-scheme: {scheme}; }}",
      self.root_css_rule()
    )
  }

  /// Returns `true` when code editor typography matches [`Self::default`].
  #[must_use]
  pub fn is_code_editor_default(&self) -> bool {
    let d = Self::default();
    self.font_preset == d.font_preset
      && self.font_size_px == d.font_size_px
      && self.custom_font_family.trim().is_empty()
  }

  /// Resets only code typography fields while preserving language, appearance, and workflow defaults.
  pub fn reset_code_editor(&mut self) {
    let d = Self::default();
    self.font_preset = d.font_preset;
    self.custom_font_family = d.custom_font_family;
    self.font_size_px = d.font_size_px;
  }

  /// Returns `true` when every preference matches [`Self::default`].
  #[must_use]
  pub fn is_default(&self) -> bool {
    self.clone().sanitized() == Self::default()
  }
}

/// Parses a BCP-47 or POSIX locale tag (e.g. `zh-Hans-CN`, `zh_CN.UTF-8`, `en-US`) into [`UiLocale`].
#[must_use]
pub fn parse_locale_tag(tag: &str) -> UiLocale {
  let normalized = tag.trim().to_ascii_lowercase();
  if normalized == "zh"
    || normalized.starts_with("zh-")
    || normalized.starts_with("zh_")
    || normalized.starts_with("zh.")
  {
    UiLocale::ZhCn
  } else {
    UiLocale::En
  }
}

/// Pure helper resolving POSIX locale environment variables in standard priority order
/// (`LC_ALL` > `LC_MESSAGES` > `LANG`), skipping empty / `C` / `POSIX` placeholders.
#[must_use]
pub fn detect_locale_from_env_vars(
  lc_all: Option<&str>,
  lc_messages: Option<&str>,
  lang: Option<&str>,
) -> UiLocale {
  for candidate in [lc_all, lc_messages, lang].into_iter().flatten() {
    let trimmed = candidate.trim();
    if trimmed.is_empty()
      || trimmed.eq_ignore_ascii_case("c")
      || trimmed.eq_ignore_ascii_case("posix")
      || trimmed.to_ascii_lowercase().starts_with("c.")
    {
      continue;
    }
    return parse_locale_tag(trimmed);
  }
  UiLocale::En
}

fn detect_locale_from_env() -> UiLocale {
  let lc_all = std::env::var("LC_ALL").ok();
  let lc_messages = std::env::var("LC_MESSAGES").ok();
  let lang = std::env::var("LANG").ok();
  detect_locale_from_env_vars(lc_all.as_deref(), lc_messages.as_deref(), lang.as_deref())
}

/// Detects the current host OS UI language (`NSLocale::preferredLanguages` on macOS,
/// POSIX `LC_ALL`/`LC_MESSAGES`/`LANG` fallback elsewhere).
#[must_use]
pub fn detect_system_locale() -> UiLocale {
  #[cfg(target_os = "macos")]
  {
    use objc2::rc::autoreleasepool;
    use objc2_foundation::NSLocale;

    if let Some(detected) = autoreleasepool(|_| {
      let languages = NSLocale::preferredLanguages();
      languages
        .iter()
        .next()
        .map(|first| parse_locale_tag(&first.to_string()))
    }) {
      return detected;
    }
  }
  detect_locale_from_env()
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

/// Loads [`StudioPreferences`] from `store_path`, returning sanitized defaults if
/// missing or malformed.
#[must_use]
pub fn load_studio_preferences_from(store_path: &Path) -> StudioPreferences {
  let Ok(raw) = fs::read_to_string(store_path) else {
    return StudioPreferences::default();
  };
  serde_json::from_str::<StudioPreferences>(&raw)
    .unwrap_or_default()
    .sanitized()
}

/// Atomically persists sanitized [`StudioPreferences`] to `store_path`.
pub fn save_studio_preferences_to(
  store_path: &Path,
  prefs: &StudioPreferences,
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
    let prefs = StudioPreferences::default();
    assert_eq!(prefs.locale, LocalePreference::System);
    assert_eq!(prefs.appearance, UiAppearance::FollowDocument);
    assert_eq!(prefs.font_preset, CodeFontPreset::MapleMonoCn);
    assert_eq!(prefs.font_size_px, 12);
    assert_eq!(prefs.line_height_px(), 19);
    assert!(prefs.auto_apply_ir);
    assert!(prefs.show_grid);
    assert_eq!(prefs.default_flow_mode, FlowPreviewMode::Hover);
    assert!(!prefs.mermaid_auto_enhance);
    assert_eq!(prefs.default_png_scale, 2);
    assert_eq!(prefs.default_export_themes, ExportThemeMode::Both);
    assert!(prefs.is_default());
    assert!(prefs.is_code_editor_default());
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
    assert!(
      prefs
        .root_css_rule_with_scheme(true)
        .ends_with("color-scheme: dark; }")
    );
    assert!(
      prefs
        .root_css_rule_with_scheme(false)
        .ends_with("color-scheme: light; }")
    );
  }

  #[test]
  fn custom_font_sanitizes_css_injection_and_preserves_multi_family_and_cjk_names() {
    let prefs = StudioPreferences {
      font_preset: CodeFontPreset::Custom,
      custom_font_family: "Monaco; background: red;, 'Sarasa Mono SC', 霞鹜文楷等宽".to_owned(),
      font_size_px: 99,
      default_png_scale: 9,
      ..StudioPreferences::default()
    }
    .sanitized();
    assert_eq!(prefs.font_size_px, MAX_CODE_FONT_SIZE_PX);
    assert_eq!(prefs.default_png_scale, MAX_PNG_SCALE);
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
    let empty_custom = StudioPreferences {
      font_preset: CodeFontPreset::Custom,
      custom_font_family: " ;;; ".to_owned(),
      font_size_px: 5,
      default_png_scale: 0,
      ..StudioPreferences::default()
    }
    .sanitized();
    assert_eq!(empty_custom.font_size_px, MIN_CODE_FONT_SIZE_PX);
    assert_eq!(empty_custom.default_png_scale, MIN_PNG_SCALE);
    assert!(
      empty_custom
        .resolved_css_font_family()
        .starts_with("'Maple Mono CN'")
    );
  }

  #[test]
  fn legacy_stage10_preferences_json_upgrades_with_safe_defaults() {
    let dir = tempdir().expect("tempdir");
    let store = dir.path().join("preferences.json");
    fs::write(
      &store,
      r#"{
        "font_preset": "monaco",
        "custom_font_family": "",
        "font_size_px": 14
      }"#,
    )
    .expect("write legacy json");

    let loaded = load_studio_preferences_from(&store);
    assert_eq!(loaded.font_preset, CodeFontPreset::Monaco);
    assert_eq!(loaded.font_size_px, 14);
    assert_eq!(loaded.locale, LocalePreference::System);
    assert_eq!(loaded.appearance, UiAppearance::FollowDocument);
    assert!(loaded.auto_apply_ir);
    assert!(loaded.show_grid);
    assert_eq!(loaded.default_flow_mode, FlowPreviewMode::Hover);
    assert!(!loaded.mermaid_auto_enhance);
    assert_eq!(loaded.default_png_scale, 2);
    assert_eq!(loaded.default_export_themes, ExportThemeMode::Both);
  }

  #[test]
  fn preferences_roundtrip_atomically_and_recover_from_corrupt_json() {
    let dir = tempdir().expect("tempdir");
    let store = dir.path().join("preferences.json");

    // Missing file returns defaults.
    assert_eq!(
      load_studio_preferences_from(&store),
      StudioPreferences::default()
    );

    let custom = StudioPreferences {
      locale: LocalePreference::ZhCn,
      appearance: UiAppearance::Dark,
      font_preset: CodeFontPreset::Monaco,
      custom_font_family: String::new(),
      font_size_px: 14,
      auto_apply_ir: false,
      show_grid: false,
      default_flow_mode: FlowPreviewMode::Auto,
      mermaid_auto_enhance: true,
      custom_font_dir: "/opt/fonts".to_owned(),
      custom_icon_dir: "/opt/icons".to_owned(),
      default_png_scale: 3,
      default_export_themes: ExportThemeMode::All,
    };
    save_studio_preferences_to(&store, &custom).expect("save prefs");
    let loaded = load_studio_preferences_from(&store);
    assert_eq!(loaded, custom);
    assert!(loaded.resolved_css_font_family().starts_with("'Monaco',"));

    let mut reset_code = loaded.clone();
    reset_code.reset_code_editor();
    assert!(reset_code.is_code_editor_default());
    assert_eq!(reset_code.locale, LocalePreference::ZhCn);
    assert_eq!(reset_code.appearance, UiAppearance::Dark);
    assert_eq!(reset_code.default_png_scale, 3);

    // Corrupt JSON recovers safely to defaults.
    fs::write(&store, "{broken json").expect("write corrupt");
    assert_eq!(
      load_studio_preferences_from(&store),
      StudioPreferences::default()
    );
  }

  #[test]
  fn locale_tag_and_env_detection_cover_bcp47_and_posix_variants() {
    assert_eq!(parse_locale_tag("zh"), UiLocale::ZhCn);
    assert_eq!(parse_locale_tag("zh-CN"), UiLocale::ZhCn);
    assert_eq!(parse_locale_tag("zh-Hans-CN"), UiLocale::ZhCn);
    assert_eq!(parse_locale_tag("zh_CN.UTF-8"), UiLocale::ZhCn);
    assert_eq!(parse_locale_tag("zh-TW"), UiLocale::ZhCn);
    assert_eq!(parse_locale_tag("en-US"), UiLocale::En);
    assert_eq!(parse_locale_tag("ja-JP"), UiLocale::En);
    assert_eq!(parse_locale_tag("C"), UiLocale::En);
    assert_eq!(parse_locale_tag(""), UiLocale::En);

    // LC_ALL > LC_MESSAGES > LANG, skipping C/POSIX/empty.
    assert_eq!(
      detect_locale_from_env_vars(Some("zh_CN.UTF-8"), Some("en_US.UTF-8"), Some("en_US")),
      UiLocale::ZhCn
    );
    assert_eq!(
      detect_locale_from_env_vars(Some("C"), Some("zh-CN"), Some("en_US")),
      UiLocale::ZhCn
    );
    assert_eq!(
      detect_locale_from_env_vars(Some("POSIX"), Some(""), Some("zh_SG.UTF-8")),
      UiLocale::ZhCn
    );
    assert_eq!(
      detect_locale_from_env_vars(Some("en_US.UTF-8"), Some("zh_CN.UTF-8"), None),
      UiLocale::En
    );
    assert_eq!(detect_locale_from_env_vars(None, None, None), UiLocale::En);

    assert_eq!(
      LocalePreference::System.resolve_with(UiLocale::ZhCn),
      UiLocale::ZhCn
    );
    assert_eq!(
      LocalePreference::En.resolve_with(UiLocale::ZhCn),
      UiLocale::En
    );
    assert_eq!(
      LocalePreference::ZhCn.resolve_with(UiLocale::En),
      UiLocale::ZhCn
    );

    // Live OS probe never panics.
    let _ = detect_system_locale();
  }

  #[test]
  fn ui_appearance_decouples_chrome_from_document_theme() {
    assert!(!UiAppearance::FollowDocument.is_dark(ThemePreset::EditorialLight));
    assert!(UiAppearance::FollowDocument.is_dark(ThemePreset::EditorialDark));
    assert!(UiAppearance::FollowDocument.is_dark(ThemePreset::Blueprint));
    assert!(!UiAppearance::FollowDocument.is_dark(ThemePreset::Academic));
    assert!(!UiAppearance::FollowDocument.is_dark(ThemePreset::Sketch));

    assert!(!UiAppearance::Light.is_dark(ThemePreset::EditorialDark));
    assert!(!UiAppearance::Light.is_dark(ThemePreset::Blueprint));
    assert!(UiAppearance::Dark.is_dark(ThemePreset::EditorialLight));
    assert!(UiAppearance::Dark.is_dark(ThemePreset::Academic));
  }
}
