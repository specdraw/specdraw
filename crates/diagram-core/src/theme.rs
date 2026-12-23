//! Design-system visual theme tokens for `diagram-core`.
//!
//! Provides two built-in publication-grade themes (`editorial-light` and
//! `editorial-dark`) with WCAG-AA verified text contrast across all 8 semantic
//! `Tone` palettes, 4 `EdgeKind` styles, and whitelisted `ThemeConfig::tokens`
//! overrides.

use crate::ir::{EdgeKind, ThemeConfig, ThemePreset, Tone};

/// Default branch tone cycle assigned automatically to top-level mindmap branches
/// when `MindmapNode::tone` is omitted.
pub const MINDMAP_TONE_CYCLE: [Tone; 6] = [
  Tone::Blue,
  Tone::Purple,
  Tone::Green,
  Tone::Amber,
  Tone::Teal,
  Tone::Red,
];

/// Semantic color roles for a single `Tone` under the active theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TonePalette {
  /// Soft card / node fill.
  pub fill: String,
  /// Ultra-soft swimlane or subgraph container fill.
  pub lane_bg: String,
  /// Sidebar or subgraph header band fill.
  pub header_bg: String,
  /// Crisp card / container border stroke.
  pub border: String,
  /// Saturated strip, indicator, or mindmap branch stroke.
  pub accent: String,
  /// High-contrast semantic heading ink over `fill` and `header_bg`.
  pub ink: String,
  /// Micro-badge background fill.
  pub badge_bg: String,
  /// High-contrast micro-badge text color over `badge_bg`.
  pub badge_ink: String,
}

/// Visual stroke and pill label styling for a single `EdgeKind`.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeStyle {
  pub stroke: String,
  pub stroke_width: f32,
  pub dash_array: Option<&'static str>,
  pub pill_bg: String,
  pub pill_border: String,
  pub pill_ink: String,
  pub badge_bg: String,
  pub badge_ink: String,
}

/// Harmonious typography scale shared across all 4 diagram kinds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypographyScale {
  pub doc_title_size: f32,
  pub doc_title_line_height: f32,
  pub doc_subtitle_size: f32,
  pub doc_subtitle_line_height: f32,
  pub layer_title_size: f32,
  pub layer_title_line_height: f32,
  pub group_title_size: f32,
  pub group_title_line_height: f32,
  pub node_title_size: f32,
  pub node_title_line_height: f32,
  pub node_subtitle_size: f32,
  pub node_subtitle_line_height: f32,
  pub edge_label_size: f32,
  pub edge_label_line_height: f32,
  pub badge_size: f32,
  pub badge_line_height: f32,
}

impl Default for TypographyScale {
  fn default() -> Self {
    Self {
      doc_title_size: 22.0,
      doc_title_line_height: 30.0,
      doc_subtitle_size: 13.0,
      doc_subtitle_line_height: 19.0,
      layer_title_size: 13.0,
      layer_title_line_height: 18.0,
      group_title_size: 12.0,
      group_title_line_height: 17.0,
      node_title_size: 13.5,
      node_title_line_height: 19.0,
      node_subtitle_size: 11.5,
      node_subtitle_line_height: 16.0,
      edge_label_size: 11.0,
      edge_label_line_height: 15.0,
      badge_size: 10.5,
      badge_line_height: 14.0,
    }
  }
}

/// Complete resolved theme consumed by layout and SVG renderers.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTheme {
  pub preset: ThemePreset,
  pub is_dark: bool,
  pub bg: String,
  pub surface: String,
  pub surface_subtle: String,
  pub surface_elevated: String,
  pub border: String,
  pub border_subtle: String,
  pub ink: String,
  pub ink_secondary: String,
  pub muted: String,
  pub accent: String,
  pub shadow_color: String,
  pub shadow_opacity: f32,
  pub typography: TypographyScale,
  tones: [TonePalette; 8],
  edges: [EdgeStyle; 4],
}

impl ResolvedTheme {
  /// Resolves a `ThemeConfig` (preset + optional whitelisted token overrides).
  #[must_use]
  pub fn resolve(config: &ThemeConfig) -> Self {
    let mut theme = match config.preset {
      ThemePreset::EditorialLight => Self::editorial_light(),
      ThemePreset::EditorialDark => Self::editorial_dark(),
    };

    if let Some(bg) = &config.tokens.bg {
      theme.bg = bg.clone();
    }
    if let Some(surface) = &config.tokens.surface {
      theme.surface = surface.clone();
    }
    if let Some(border) = &config.tokens.border {
      theme.border = border.clone();
    }
    if let Some(ink) = &config.tokens.ink {
      theme.ink = ink.clone();
    }
    if let Some(muted) = &config.tokens.muted {
      theme.muted = muted.clone();
    }
    if let Some(accent) = &config.tokens.accent {
      theme.accent = accent.clone();
      // Keep main edge style synchronized with custom accent override.
      theme.edges[edge_index(EdgeKind::Main)].stroke = accent.clone();
      theme.edges[edge_index(EdgeKind::Main)].pill_border = accent.clone();
      theme.edges[edge_index(EdgeKind::Main)].badge_bg = accent.clone();
    }

    theme
  }

  /// Built-in crisp editorial light theme.
  #[must_use]
  pub fn editorial_light() -> Self {
    let tones = [
      // Blue
      TonePalette {
        fill: "#EFF6FF".into(),
        lane_bg: "#F8FBFF".into(),
        header_bg: "#DBEAFE".into(),
        border: "#93C5FD".into(),
        accent: "#2563EB".into(),
        ink: "#1E3A8A".into(),
        badge_bg: "#1D4ED8".into(),
        badge_ink: "#FFFFFF".into(),
      },
      // Green
      TonePalette {
        fill: "#ECFDF5".into(),
        lane_bg: "#F6FEF9".into(),
        header_bg: "#D1FAE5".into(),
        border: "#6EE7B7".into(),
        accent: "#059669".into(),
        ink: "#065F46".into(),
        badge_bg: "#047857".into(),
        badge_ink: "#FFFFFF".into(),
      },
      // Purple
      TonePalette {
        fill: "#F5F3FF".into(),
        lane_bg: "#FAF9FF".into(),
        header_bg: "#EDE9FE".into(),
        border: "#C4B5FD".into(),
        accent: "#7C3AED".into(),
        ink: "#4C1D95".into(),
        badge_bg: "#6D28D9".into(),
        badge_ink: "#FFFFFF".into(),
      },
      // Amber
      TonePalette {
        fill: "#FFFBEB".into(),
        lane_bg: "#FFFDF5".into(),
        header_bg: "#FEF3C7".into(),
        border: "#FCD34D".into(),
        accent: "#D97706".into(),
        ink: "#78350F".into(),
        badge_bg: "#B45309".into(),
        badge_ink: "#FFFFFF".into(),
      },
      // Red
      TonePalette {
        fill: "#FEF2F2".into(),
        lane_bg: "#FFF9F9".into(),
        header_bg: "#FEE2E2".into(),
        border: "#FCA5A5".into(),
        accent: "#DC2626".into(),
        ink: "#7F1D1D".into(),
        badge_bg: "#B91C1C".into(),
        badge_ink: "#FFFFFF".into(),
      },
      // Teal
      TonePalette {
        fill: "#F0FDFA".into(),
        lane_bg: "#F7FEFD".into(),
        header_bg: "#CCFBF1".into(),
        border: "#5EEAD4".into(),
        accent: "#0D9488".into(),
        ink: "#134E4A".into(),
        badge_bg: "#0F766E".into(),
        badge_ink: "#FFFFFF".into(),
      },
      // Slate
      TonePalette {
        fill: "#F1F5F9".into(),
        lane_bg: "#F8FAFC".into(),
        header_bg: "#E2E8F0".into(),
        border: "#94A3B8".into(),
        accent: "#475569".into(),
        ink: "#1E293B".into(),
        badge_bg: "#334155".into(),
        badge_ink: "#FFFFFF".into(),
      },
      // Neutral
      TonePalette {
        fill: "#FFFFFF".into(),
        lane_bg: "#F9FAFB".into(),
        header_bg: "#F3F4F6".into(),
        border: "#CBD5E1".into(),
        accent: "#64748B".into(),
        ink: "#0F172A".into(),
        badge_bg: "#475569".into(),
        badge_ink: "#FFFFFF".into(),
      },
    ];

    let edges = [
      // Main (vivid editorial orange-vermilion hot path)
      EdgeStyle {
        stroke: "#EA580C".into(),
        stroke_width: 2.4,
        dash_array: None,
        pill_bg: "#FFF7ED".into(),
        pill_border: "#FDBA74".into(),
        pill_ink: "#9A3412".into(),
        badge_bg: "#C2410C".into(),
        badge_ink: "#FFFFFF".into(),
      },
      // Normal
      EdgeStyle {
        stroke: "#64748B".into(),
        stroke_width: 1.6,
        dash_array: None,
        pill_bg: "#FFFFFF".into(),
        pill_border: "#CBD5E1".into(),
        pill_ink: "#334155".into(),
        badge_bg: "#475569".into(),
        badge_ink: "#FFFFFF".into(),
      },
      // Dashed
      EdgeStyle {
        stroke: "#94A3B8".into(),
        stroke_width: 1.5,
        dash_array: Some("6 4"),
        pill_bg: "#F8FAFC".into(),
        pill_border: "#CBD5E1".into(),
        pill_ink: "#475569".into(),
        badge_bg: "#475569".into(),
        badge_ink: "#FFFFFF".into(),
      },
      // Error
      EdgeStyle {
        stroke: "#DC2626".into(),
        stroke_width: 1.9,
        dash_array: Some("5 3"),
        pill_bg: "#FEF2F2".into(),
        pill_border: "#FCA5A5".into(),
        pill_ink: "#991B1B".into(),
        badge_bg: "#B91C1C".into(),
        badge_ink: "#FFFFFF".into(),
      },
    ];

    Self {
      preset: ThemePreset::EditorialLight,
      is_dark: false,
      bg: "#FAFBFD".into(),
      surface: "#FFFFFF".into(),
      surface_subtle: "#F4F7FB".into(),
      surface_elevated: "#FFFFFF".into(),
      border: "#CBD5E1".into(),
      border_subtle: "#E2E8F0".into(),
      ink: "#0F172A".into(),
      ink_secondary: "#475569".into(),
      muted: "#64748B".into(),
      accent: "#EA580C".into(),
      shadow_color: "#0F172A".into(),
      shadow_opacity: 0.06,
      typography: TypographyScale::default(),
      tones,
      edges,
    }
  }

  /// Built-in crisp editorial dark theme.
  #[must_use]
  pub fn editorial_dark() -> Self {
    let tones = [
      // Blue
      TonePalette {
        fill: "#172554".into(),
        lane_bg: "#0F172A".into(),
        header_bg: "#1E3A8A".into(),
        border: "#3B82F6".into(),
        accent: "#60A5FA".into(),
        ink: "#DBEAFE".into(),
        badge_bg: "#93C5FD".into(),
        badge_ink: "#0F172A".into(),
      },
      // Green
      TonePalette {
        fill: "#064E3B".into(),
        lane_bg: "#0B1F1B".into(),
        header_bg: "#065F46".into(),
        border: "#10B981".into(),
        accent: "#34D399".into(),
        ink: "#D1FAE5".into(),
        badge_bg: "#6EE7B7".into(),
        badge_ink: "#022C22".into(),
      },
      // Purple
      TonePalette {
        fill: "#2E1065".into(),
        lane_bg: "#17112B".into(),
        header_bg: "#4C1D95".into(),
        border: "#8B5CF6".into(),
        accent: "#A78BFA".into(),
        ink: "#EDE9FE".into(),
        badge_bg: "#C4B5FD".into(),
        badge_ink: "#1E1B4B".into(),
      },
      // Amber
      TonePalette {
        fill: "#451A03".into(),
        lane_bg: "#1F160B".into(),
        header_bg: "#78350F".into(),
        border: "#F59E0B".into(),
        accent: "#FBBF24".into(),
        ink: "#FEF3C7".into(),
        badge_bg: "#FCD34D".into(),
        badge_ink: "#451A03".into(),
      },
      // Red
      TonePalette {
        fill: "#450A0A".into(),
        lane_bg: "#211014".into(),
        header_bg: "#7F1D1D".into(),
        border: "#EF4444".into(),
        accent: "#F87171".into(),
        ink: "#FEE2E2".into(),
        badge_bg: "#FCA5A5".into(),
        badge_ink: "#450A0A".into(),
      },
      // Teal
      TonePalette {
        fill: "#134E4A".into(),
        lane_bg: "#0C1E21".into(),
        header_bg: "#115E59".into(),
        border: "#14B8A6".into(),
        accent: "#2DD4BF".into(),
        ink: "#CCFBF1".into(),
        badge_bg: "#5EEAD4".into(),
        badge_ink: "#042F2E".into(),
      },
      // Slate
      TonePalette {
        fill: "#1E293B".into(),
        lane_bg: "#131C2E".into(),
        header_bg: "#334155".into(),
        border: "#64748B".into(),
        accent: "#94A3B8".into(),
        ink: "#E2E8F0".into(),
        badge_bg: "#CBD5E1".into(),
        badge_ink: "#0F172A".into(),
      },
      // Neutral
      TonePalette {
        fill: "#111827".into(),
        lane_bg: "#0F172A".into(),
        header_bg: "#1F2937".into(),
        border: "#475569".into(),
        accent: "#94A3B8".into(),
        ink: "#F1F5F9".into(),
        badge_bg: "#CBD5E1".into(),
        badge_ink: "#0F172A".into(),
      },
    ];

    let edges = [
      // Main
      EdgeStyle {
        stroke: "#FB923C".into(),
        stroke_width: 2.4,
        dash_array: None,
        pill_bg: "#431407".into(),
        pill_border: "#EA580C".into(),
        pill_ink: "#FFEDD5".into(),
        badge_bg: "#FB923C".into(),
        badge_ink: "#1C1917".into(),
      },
      // Normal
      EdgeStyle {
        stroke: "#94A3B8".into(),
        stroke_width: 1.6,
        dash_array: None,
        pill_bg: "#1E293B".into(),
        pill_border: "#475569".into(),
        pill_ink: "#E2E8F0".into(),
        badge_bg: "#CBD5E1".into(),
        badge_ink: "#0F172A".into(),
      },
      // Dashed
      EdgeStyle {
        stroke: "#64748B".into(),
        stroke_width: 1.5,
        dash_array: Some("6 4"),
        pill_bg: "#162032".into(),
        pill_border: "#334155".into(),
        pill_ink: "#CBD5E1".into(),
        badge_bg: "#94A3B8".into(),
        badge_ink: "#0F172A".into(),
      },
      // Error
      EdgeStyle {
        stroke: "#F87171".into(),
        stroke_width: 1.9,
        dash_array: Some("5 3"),
        pill_bg: "#450A0A".into(),
        pill_border: "#DC2626".into(),
        pill_ink: "#FEE2E2".into(),
        badge_bg: "#FCA5A5".into(),
        badge_ink: "#450A0A".into(),
      },
    ];

    Self {
      preset: ThemePreset::EditorialDark,
      is_dark: true,
      bg: "#0B1120".into(),
      surface: "#111827".into(),
      surface_subtle: "#162032".into(),
      surface_elevated: "#1E293B".into(),
      border: "#334155".into(),
      border_subtle: "#1E293B".into(),
      ink: "#F1F5F9".into(),
      ink_secondary: "#94A3B8".into(),
      muted: "#94A3B8".into(),
      accent: "#FB923C".into(),
      shadow_color: "#000000".into(),
      shadow_opacity: 0.36,
      typography: TypographyScale::default(),
      tones,
      edges,
    }
  }

  /// Returns the resolved semantic palette for a `Tone`.
  #[must_use]
  pub fn tone(&self, tone: Tone) -> &TonePalette {
    &self.tones[tone_index(tone)]
  }

  /// Returns the resolved connector style for an `EdgeKind`.
  #[must_use]
  pub fn edge(&self, kind: EdgeKind) -> &EdgeStyle {
    &self.edges[edge_index(kind)]
  }

  /// Picks a deterministic tone for the `index`-th top-level mindmap branch.
  #[must_use]
  pub fn auto_mindmap_tone(index: usize) -> Tone {
    MINDMAP_TONE_CYCLE[index % MINDMAP_TONE_CYCLE.len()]
  }
}

const fn tone_index(tone: Tone) -> usize {
  match tone {
    Tone::Blue => 0,
    Tone::Green => 1,
    Tone::Purple => 2,
    Tone::Amber => 3,
    Tone::Red => 4,
    Tone::Teal => 5,
    Tone::Slate => 6,
    Tone::Neutral => 7,
  }
}

const fn edge_index(kind: EdgeKind) -> usize {
  match kind {
    EdgeKind::Main => 0,
    EdgeKind::Normal => 1,
    EdgeKind::Dashed => 2,
    EdgeKind::Error => 3,
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::ir::ThemeTokens;

  fn parse_hex_rgb(hex: &str) -> (f64, f64, f64) {
    let h = hex.trim_start_matches('#');
    assert_eq!(h.len(), 6, "expected 6-digit hex color, got {hex}");
    let r = u8::from_str_radix(&h[0..2], 16).expect("red") as f64 / 255.0;
    let g = u8::from_str_radix(&h[2..4], 16).expect("green") as f64 / 255.0;
    let b = u8::from_str_radix(&h[4..6], 16).expect("blue") as f64 / 255.0;
    (r, g, b)
  }

  fn relative_luminance(hex: &str) -> f64 {
    let (r, g, b) = parse_hex_rgb(hex);
    let lin = |c: f64| {
      if c <= 0.03928 {
        c / 12.92
      } else {
        ((c + 0.055) / 1.055).powf(2.4)
      }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
  }

  fn wcag_contrast(fg: &str, bg: &str) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
  }

  #[test]
  fn all_tones_and_edges_satisfy_wcag_aa_contrast_in_both_themes() {
    let all_tones = [
      Tone::Blue,
      Tone::Green,
      Tone::Purple,
      Tone::Amber,
      Tone::Red,
      Tone::Teal,
      Tone::Slate,
      Tone::Neutral,
    ];
    let all_edges = [
      EdgeKind::Main,
      EdgeKind::Normal,
      EdgeKind::Dashed,
      EdgeKind::Error,
    ];

    for theme in [
      ResolvedTheme::editorial_light(),
      ResolvedTheme::editorial_dark(),
    ] {
      assert!(
        wcag_contrast(&theme.ink, &theme.bg) >= 7.0,
        "{:?} primary ink contrast too low",
        theme.preset
      );
      assert!(
        wcag_contrast(&theme.ink, &theme.surface) >= 7.0,
        "{:?} surface ink contrast too low",
        theme.preset
      );
      assert!(
        wcag_contrast(&theme.ink_secondary, &theme.bg) >= 4.5,
        "{:?} secondary ink contrast too low",
        theme.preset
      );

      for tone in all_tones {
        let p = theme.tone(tone);
        let fill_ratio = wcag_contrast(&p.ink, &p.fill);
        assert!(
          fill_ratio >= 4.5,
          "{:?} {:?} ink/fill contrast {fill_ratio:.2} < 4.5",
          theme.preset,
          tone
        );
        let header_ratio = wcag_contrast(&p.ink, &p.header_bg);
        assert!(
          header_ratio >= 4.5,
          "{:?} {:?} ink/header_bg contrast {header_ratio:.2} < 4.5",
          theme.preset,
          tone
        );
        let badge_ratio = wcag_contrast(&p.badge_ink, &p.badge_bg);
        assert!(
          badge_ratio >= 4.5,
          "{:?} {:?} badge contrast {badge_ratio:.2} < 4.5",
          theme.preset,
          tone
        );
      }

      for kind in all_edges {
        let e = theme.edge(kind);
        let pill_ratio = wcag_contrast(&e.pill_ink, &e.pill_bg);
        assert!(
          pill_ratio >= 4.5,
          "{:?} {:?} pill contrast {pill_ratio:.2} < 4.5",
          theme.preset,
          kind
        );
        let badge_ratio = wcag_contrast(&e.badge_ink, &e.badge_bg);
        assert!(
          badge_ratio >= 4.5,
          "{:?} {:?} edge badge contrast {badge_ratio:.2} < 4.5",
          theme.preset,
          kind
        );
      }
    }
  }

  #[test]
  fn theme_token_overrides_apply_cleanly() {
    let cfg = ThemeConfig {
      preset: ThemePreset::EditorialDark,
      palette: "default".into(),
      tokens: ThemeTokens {
        bg: Some("#000000".into()),
        accent: Some("#38BDF8".into()),
        ..ThemeTokens::default()
      },
    };
    let resolved = ResolvedTheme::resolve(&cfg);
    assert!(resolved.is_dark);
    assert_eq!(resolved.bg, "#000000");
    assert_eq!(resolved.accent, "#38BDF8");
    assert_eq!(resolved.edge(EdgeKind::Main).stroke, "#38BDF8");
  }
}
