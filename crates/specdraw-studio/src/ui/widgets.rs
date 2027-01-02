//! Stateless Studio visual widgets, SVG connector icons, and pure layout/formatting helpers.

use std::path::Path;

use dioxus::prelude::*;
use dioxus_shadcn::{
  NativeSelect, NativeSelectOption, NativeSelectSize, SonnerVariant, Theme, TreeItem,
};
use specdraw_core::ir::{
  Cardinality, ClassRelationKind, Corridor, DiagramKind, EdgeKind, EdgeLineStyle, EdgeMarker,
  ErKeyKind, MessageKind, Side, ThemePreset, Visibility,
};
use specdraw_core::render::icons::{CustomIcon, PathPaint, TECH_ICONS, lookup_icon};

use crate::fonts::bundled_font_face_css;
use crate::i18n::{self, UiLocale};
use crate::preferences::UiAppearance;
use crate::recent::{DroppedFileKind, classify_dropped_file, classify_dropped_file_with_content};
use crate::state::{
  BuiltInSample, EdgeSemantics, EntitySelection, NewEdgeStyle, NodeSemantics, NoticeLevel,
  OutlineEntry, StudioWorkspace,
};
use crate::ui::{STUDIO_CSS, StudioLaunchConfig};

#[component]
pub(crate) fn OutlineTreeBranch(
  entry: OutlineEntry,
  on_context_menu: EventHandler<(f64, f64, EntitySelection)>,
) -> Element {
  let detail = entry.detail.clone();
  let display_label = strip_display_backticks(&entry.label);
  let ctx_sel = EntitySelection {
    id: entry.id.clone(),
    kind: entry.kind,
  };
  let group = if entry.children.is_empty() {
    None
  } else {
    Some(rsx! {
      for child in &entry.children {
        OutlineTreeBranch {
          entry: child.clone(),
          on_context_menu,
        }
      }
    })
  };

  rsx! {
    TreeItem {
      value: entry.id.clone(),
      group,
      div {
        class: "studio-outline-row-hit",
        oncontextmenu: move |e: MouseEvent| {
          e.prevent_default();
          e.stop_propagation();
          let coords = e.client_coordinates();
          on_context_menu.call((coords.x, coords.y, ctx_sel.clone()));
        },
        span { class: "truncate", "{display_label}" }
        if let Some(meta) = detail {
          span { class: "studio-outline-meta", "{meta}" }
        }
      }
    }
  }
}

/// Strips inline markdown backtick delimiters (`\`code\`` -> `code`) for clean
/// UI chrome display (Outline tree, Selection heading) while keeping raw IR values untouched.
pub(crate) fn strip_display_backticks(raw: &str) -> String {
  if !raw.contains('`') {
    return raw.to_owned();
  }
  let mut out = String::with_capacity(raw.len());
  let mut chars = raw.chars().peekable();
  while let Some(ch) = chars.next() {
    if ch == '`' {
      let mut inner = String::new();
      let mut closed = false;
      for next in chars.by_ref() {
        if next == '`' {
          closed = true;
          break;
        }
        inner.push(next);
      }
      if closed && !inner.is_empty() {
        out.push_str(&inner);
      } else {
        out.push('`');
        out.push_str(&inner);
        if closed {
          out.push('`');
        }
      }
    } else {
      out.push(ch);
    }
  }
  out
}

pub(crate) fn stop_arrow_key_bubble(event: &KeyboardEvent) {
  if matches!(
    event.key(),
    Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
  ) {
    event.stop_propagation();
  }
}

pub(crate) fn stop_text_input_shortcut_bubble(event: &KeyboardEvent) {
  if matches!(
    event.key(),
    Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Backspace | Key::Delete
  ) {
    event.stop_propagation();
    return;
  }
  let mods = event.modifiers();
  let accel = mods.meta() || mods.ctrl();
  if !accel {
    if matches!(event.key(), Key::Character(_)) {
      event.stop_propagation();
    }
    return;
  }
  match event.key() {
    Key::Character(ref ch)
      if ch.eq_ignore_ascii_case("a")
        || ch.eq_ignore_ascii_case("z")
        || ch.eq_ignore_ascii_case("y")
        || ch == "0"
        || ch == "="
        || ch == "+"
        || ch == "-" =>
    {
      event.stop_propagation();
    }
    _ => {}
  }
}

pub(crate) fn node_extra_text_tuple(sem: &NodeSemantics) -> (String, String, String) {
  match sem {
    NodeSemantics::State {
      entry_action,
      exit_action,
      ..
    } => (
      entry_action.clone().unwrap_or_default(),
      exit_action.clone().unwrap_or_default(),
      String::new(),
    ),
    NodeSemantics::Mindmap { badge, .. } => (
      String::new(),
      String::new(),
      badge.clone().unwrap_or_default(),
    ),
    NodeSemantics::C4 { technology, .. } => (
      String::new(),
      String::new(),
      technology.clone().unwrap_or_default(),
    ),
    NodeSemantics::Gantt {
      start,
      duration,
      owner,
      ..
    } => (
      start.clone().unwrap_or_default(),
      duration.clone().unwrap_or_default(),
      owner.clone().unwrap_or_default(),
    ),
    _ => (String::new(), String::new(), String::new()),
  }
}

pub(crate) const fn next_visibility(cur: Visibility) -> Visibility {
  match cur {
    Visibility::Public => Visibility::Private,
    Visibility::Private => Visibility::Protected,
    Visibility::Protected => Visibility::Package,
    Visibility::Package => Visibility::Public,
  }
}

pub(crate) const fn next_er_key(cur: Option<ErKeyKind>) -> Option<ErKeyKind> {
  match cur {
    None => Some(ErKeyKind::Pk),
    Some(ErKeyKind::Pk) => Some(ErKeyKind::Fk),
    Some(ErKeyKind::Fk) => Some(ErKeyKind::Uk),
    Some(ErKeyKind::Uk) => None,
  }
}

pub(crate) const fn class_preset_visual_tuple(
  kind: ClassRelationKind,
) -> (EdgeLineStyle, EdgeMarker, EdgeMarker) {
  match kind {
    ClassRelationKind::Inheritance => (
      EdgeLineStyle::Solid,
      EdgeMarker::None,
      EdgeMarker::HollowTriangle,
    ),
    ClassRelationKind::Realization => (
      EdgeLineStyle::Dashed,
      EdgeMarker::None,
      EdgeMarker::HollowTriangle,
    ),
    ClassRelationKind::Composition => (
      EdgeLineStyle::Solid,
      EdgeMarker::FilledDiamond,
      EdgeMarker::OpenArrow,
    ),
    ClassRelationKind::Aggregation => (
      EdgeLineStyle::Solid,
      EdgeMarker::HollowDiamond,
      EdgeMarker::OpenArrow,
    ),
    ClassRelationKind::Association => (
      EdgeLineStyle::Solid,
      EdgeMarker::None,
      EdgeMarker::OpenArrow,
    ),
    ClassRelationKind::Link => (EdgeLineStyle::Solid, EdgeMarker::None, EdgeMarker::None),
    ClassRelationKind::Dependency => (
      EdgeLineStyle::Dashed,
      EdgeMarker::None,
      EdgeMarker::OpenArrow,
    ),
  }
}

pub(crate) const fn seq_preset_visual_tuple(
  kind: MessageKind,
) -> (EdgeLineStyle, EdgeMarker, EdgeMarker) {
  match kind {
    MessageKind::Sync => (EdgeLineStyle::Solid, EdgeMarker::None, EdgeMarker::Arrow),
    MessageKind::Async => (
      EdgeLineStyle::Solid,
      EdgeMarker::None,
      EdgeMarker::OpenArrow,
    ),
    MessageKind::Return => (EdgeLineStyle::Dashed, EdgeMarker::None, EdgeMarker::Arrow),
    MessageKind::Error => (EdgeLineStyle::Dashed, EdgeMarker::None, EdgeMarker::Cross),
  }
}

pub(crate) const fn edge_kind_preset_visual_tuple(
  kind: EdgeKind,
  bidirectional: bool,
) -> (EdgeLineStyle, EdgeMarker, EdgeMarker) {
  let ls = match kind {
    EdgeKind::Main => EdgeLineStyle::Thick,
    EdgeKind::Normal => EdgeLineStyle::Solid,
    EdgeKind::Dashed | EdgeKind::Error => EdgeLineStyle::Dashed,
  };
  let start = if bidirectional {
    EdgeMarker::Arrow
  } else {
    EdgeMarker::None
  };
  (ls, start, EdgeMarker::Arrow)
}

pub(crate) const fn line_style_svg_attrs(
  style: EdgeLineStyle,
) -> (&'static str, Option<&'static str>) {
  match style {
    EdgeLineStyle::Solid => ("1.8", None),
    EdgeLineStyle::Dashed => ("1.8", Some("5 3.5")),
    EdgeLineStyle::Dotted => ("2.1", Some("1.6 3.8")),
    EdgeLineStyle::Thick => ("3.0", None),
  }
}

/// Inline pure-SVG `<path>` vector preview for a custom or built-in tech icon.
#[component]
pub(crate) fn TechIconSvg(
  icon_id: String,
  #[props(default = 16)] size: u32,
  #[props(default)] custom_icon: Option<CustomIcon>,
) -> Element {
  if let Some(ci) = custom_icon {
    let (tx, ty, sc) = ci.normalize_transform();
    let tf = format!("translate({tx:.3} {ty:.3}) scale({sc:.5})");
    let sw_main = format!("{:.3}", 1.8 / sc.max(1e-3));
    let sw_thin = format!("{:.3}", 1.35 / sc.max(1e-3));
    let sw_soft = format!("{:.3}", 1.6 / sc.max(1e-3));
    return rsx! {
      svg {
        width: "{size}",
        height: "{size}",
        view_box: "0 0 24 24",
        fill: "none",
        "aria-hidden": "true",
        g {
          transform: "{tf}",
          for (idx, p) in ci.paths.iter().enumerate() {
            match p.paint {
              PathPaint::Stroke => rsx! {
                path {
                  key: "custom-{ci.id}-{idx}",
                  d: "{p.d}",
                  fill: "none",
                  stroke: "currentColor",
                  stroke_width: "{sw_main}",
                  stroke_linecap: "round",
                  stroke_linejoin: "round",
                }
              },
              PathPaint::StrokeThin => rsx! {
                path {
                  key: "custom-{ci.id}-{idx}",
                  d: "{p.d}",
                  fill: "none",
                  stroke: "currentColor",
                  stroke_width: "{sw_thin}",
                  stroke_linecap: "round",
                  stroke_linejoin: "round",
                }
              },
              PathPaint::Fill => rsx! {
                path {
                  key: "custom-{ci.id}-{idx}",
                  d: "{p.d}",
                  fill: "currentColor",
                }
              },
              PathPaint::SoftFillStroke => rsx! {
                path {
                  key: "custom-{ci.id}-{idx}",
                  d: "{p.d}",
                  fill: "currentColor",
                  fill_opacity: "0.14",
                  stroke: "currentColor",
                  stroke_width: "{sw_soft}",
                  stroke_linecap: "round",
                  stroke_linejoin: "round",
                }
              },
            }
          }
        }
      }
    };
  }
  let Some(icon) = lookup_icon(&icon_id) else {
    return rsx! {};
  };
  rsx! {
    svg {
      width: "{size}",
      height: "{size}",
      view_box: "0 0 24 24",
      fill: "none",
      "aria-hidden": "true",
      for (idx, p) in icon.paths.iter().enumerate() {
        match p.paint {
          PathPaint::Stroke => rsx! {
            path {
              key: "{icon.id}-{idx}",
              d: "{p.d}",
              fill: "none",
              stroke: "currentColor",
              stroke_width: "1.8",
              stroke_linecap: "round",
              stroke_linejoin: "round",
            }
          },
          PathPaint::StrokeThin => rsx! {
            path {
              key: "{icon.id}-{idx}",
              d: "{p.d}",
              fill: "none",
              stroke: "currentColor",
              stroke_width: "1.35",
              stroke_linecap: "round",
              stroke_linejoin: "round",
            }
          },
          PathPaint::Fill => rsx! {
            path {
              key: "{icon.id}-{idx}",
              d: "{p.d}",
              fill: "currentColor",
            }
          },
          PathPaint::SoftFillStroke => rsx! {
            path {
              key: "{icon.id}-{idx}",
              d: "{p.d}",
              fill: "currentColor",
              fill_opacity: "0.14",
              stroke: "currentColor",
              stroke_width: "1.6",
              stroke_linecap: "round",
              stroke_linejoin: "round",
            }
          },
        }
      }
    }
  }
}

/// Compact Inspector selector for choosing or clearing a custom or built-in pure-SVG icon.
#[component]
pub(crate) fn TechIconPicker(
  locale: UiLocale,
  current: Option<String>,
  #[props(default)] custom_icons: Vec<CustomIcon>,
  on_change: EventHandler<Option<String>>,
) -> Element {
  let current_val = current.clone().unwrap_or_default();
  let has_icon = !current_val.is_empty();
  let active_custom = current
    .as_deref()
    .and_then(|id| custom_icons.iter().find(|c| c.id == id).cloned());
  rsx! {
    div {
      class: "flex flex-col gap-1",
      div {
        class: "flex items-center justify-between gap-2",
        label { class: "studio-kv-label", {locale.t("Tech Icon", "技术栈图标")} }
        if has_icon {
          button {
            r#type: "button",
            class: "text-xs text-muted-foreground hover:text-foreground",
            "data-testid": "node-icon-clear",
            onclick: move |_| on_change.call(None),
            {locale.t("Clear", "清除")}
          }
        }
      }
      div {
        class: "flex items-center gap-2",
        div {
          class: "flex h-7 w-7 shrink-0 items-center justify-center rounded-md border border-border bg-muted/40 text-foreground",
          "data-testid": "node-icon-preview",
          if let Some(ref icon_id) = current {
            TechIconSvg {
              icon_id: icon_id.clone(),
              size: 16,
              custom_icon: active_custom,
            }
          } else {
            span { class: "text-[11px] text-muted-foreground", "—" }
          }
        }
        div {
          class: "flex-1 min-w-0",
          NativeSelect {
            size: NativeSelectSize::Sm,
            "aria-label": locale.t("Node tech-stack icon", "节点技术栈图标"),
            "data-testid": "node-tech-icon",
            on_value_change: move |v: String| {
              let next = (!v.trim().is_empty()).then_some(v);
              on_change.call(next);
            },
            NativeSelectOption {
              value: String::new(),
              selected: current_val.is_empty(),
              {locale.t("None (Default)", "无图标（默认）")}
            }
            for icon in &custom_icons {
              NativeSelectOption {
                key: "custom-icon-{icon.id}",
                value: icon.id.clone(),
                selected: current_val == icon.id,
                "[{locale.t(\"Custom\", \"自定义\")}] {icon.label} ({icon.id})"
              }
            }
            for icon in TECH_ICONS {
              NativeSelectOption {
                key: "icon-{icon.id}",
                value: icon.id.to_owned(),
                selected: current_val == icon.id,
                "[{i18n::icon_category_label(locale, icon.category)}] {icon.label} ({icon.id})"
              }
            }
          }
        }
      }
    }
  }
}

/// Inline vector stroke icon for Line Style buttons (`Solid` / `Dashed` / `Dotted` / `Thick`).
#[component]
pub(crate) fn EdgeLineStyleIcon(style: EdgeLineStyle) -> Element {
  let (sw, dash) = line_style_svg_attrs(style);
  let dash_str = dash.unwrap_or("");
  rsx! {
    svg {
      width: "36",
      height: "12",
      view_box: "0 0 36 12",
      fill: "none",
      "aria-hidden": "true",
      line {
        x1: "3",
        y1: "6",
        x2: "33",
        y2: "6",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_dasharray: "{dash_str}",
        stroke_linecap: "round",
      }
    }
  }
}

/// Renders a single endpoint marker shape in right-pointing local coordinates (`x ∈ [0..16], y ∈ [0..18]`, tip at `x = 16, y = 9`).
/// Callers place it at any `(tx, ty)` and optionally mirror horizontally via `scale(-1 1)` for left/start endpoints.
#[component]
pub(crate) fn EndpointShapeGlyph(
  marker: EdgeMarker,
  #[props(default = EdgeLineStyle::Solid)] line_style: EdgeLineStyle,
) -> Element {
  let (sw, dash) = line_style_svg_attrs(line_style);
  let dash_str = dash.unwrap_or("");
  match marker {
    EdgeMarker::None => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "15",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_dasharray: "{dash_str}",
        stroke_linecap: "round",
      }
    },
    EdgeMarker::Arrow => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "7",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_dasharray: "{dash_str}",
        stroke_linecap: "round",
      }
      polygon {
        points: "6,3.5 16,9 6,14.5",
        fill: "currentColor",
      }
    },
    EdgeMarker::OpenArrow => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "14.2",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_dasharray: "{dash_str}",
        stroke_linecap: "round",
      }
      path {
        d: "M 6.5 3.8 L 15.2 9 L 6.5 14.2",
        fill: "none",
        stroke: "currentColor",
        stroke_width: "1.7",
        stroke_linecap: "round",
        stroke_linejoin: "round",
      }
    },
    EdgeMarker::HollowTriangle => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "5",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_dasharray: "{dash_str}",
        stroke_linecap: "round",
      }
      polygon {
        points: "5,3.2 15.5,9 5,14.8",
        fill: "var(--studio-surface-elevated)",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linejoin: "round",
      }
    },
    EdgeMarker::FilledDiamond => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "2",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_linecap: "round",
      }
      polygon {
        points: "2,9 9,3.6 16,9 9,14.4",
        fill: "currentColor",
        stroke: "currentColor",
        stroke_width: "1.2",
        stroke_linejoin: "round",
      }
    },
    EdgeMarker::HollowDiamond => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "2",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_linecap: "round",
      }
      polygon {
        points: "2,9 9,3.6 16,9 9,14.4",
        fill: "var(--studio-surface-elevated)",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linejoin: "round",
      }
    },
    EdgeMarker::Cross => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "10",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_dasharray: "{dash_str}",
        stroke_linecap: "round",
      }
      path {
        d: "M 6.5 4.2 L 15 13.8 M 15 4.2 L 6.5 13.8",
        fill: "none",
        stroke: "currentColor",
        stroke_width: "1.8",
        stroke_linecap: "round",
      }
    },
    EdgeMarker::Dot => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "9",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_dasharray: "{dash_str}",
        stroke_linecap: "round",
      }
      circle {
        cx: "12",
        cy: "9",
        r: "3.8",
        fill: "currentColor",
      }
    },
    EdgeMarker::ErOne => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "15.5",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linecap: "round",
      }
      line {
        x1: "7.5",
        y1: "3.2",
        x2: "7.5",
        y2: "14.8",
        stroke: "currentColor",
        stroke_width: "1.7",
        stroke_linecap: "round",
      }
      line {
        x1: "12.5",
        y1: "3.2",
        x2: "12.5",
        y2: "14.8",
        stroke: "currentColor",
        stroke_width: "1.7",
        stroke_linecap: "round",
      }
    },
    EdgeMarker::ErZeroOne => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "15.5",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linecap: "round",
      }
      circle {
        cx: "5.2",
        cy: "9",
        r: "3.3",
        fill: "var(--studio-surface-elevated)",
        stroke: "currentColor",
        stroke_width: "1.6",
      }
      line {
        x1: "12.5",
        y1: "3.2",
        x2: "12.5",
        y2: "14.8",
        stroke: "currentColor",
        stroke_width: "1.7",
        stroke_linecap: "round",
      }
    },
    EdgeMarker::ErOneMore => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "15.5",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linecap: "round",
      }
      line {
        x1: "4",
        y1: "3.2",
        x2: "4",
        y2: "14.8",
        stroke: "currentColor",
        stroke_width: "1.7",
        stroke_linecap: "round",
      }
      path {
        d: "M 15.5 3.2 L 7.2 9 L 15.5 14.8",
        fill: "none",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linecap: "round",
        stroke_linejoin: "round",
      }
    },
    EdgeMarker::ErZeroMore => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "15.5",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linecap: "round",
      }
      circle {
        cx: "4",
        cy: "9",
        r: "3.2",
        fill: "var(--studio-surface-elevated)",
        stroke: "currentColor",
        stroke_width: "1.6",
      }
      path {
        d: "M 15.5 3.2 L 8.2 9 L 15.5 14.8",
        fill: "none",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linecap: "round",
        stroke_linejoin: "round",
      }
    },
  }
}

/// Crisp vector icon showing a single Start (left-oriented) or End (right-oriented) endpoint shape.
#[component]
pub(crate) fn EdgeMarkerEndpointSvg(marker: EdgeMarker, at_start: bool) -> Element {
  let group_tf = if at_start {
    "translate(38 0) scale(-1 1)"
  } else {
    ""
  };
  rsx! {
    svg {
      width: "36",
      height: "18",
      view_box: "0 0 38 18",
      fill: "none",
      "aria-hidden": "true",
      g {
        transform: "{group_tf}",
        line {
          x1: "2",
          y1: "9",
          x2: "20.5",
          y2: "9",
          stroke: "currentColor",
          stroke_width: "1.7",
          stroke_linecap: "round",
        }
        g {
          transform: "translate(20 0)",
          EndpointShapeGlyph { marker }
        }
      }
    }
  }
}

/// Complete inline SVG visual preview of `[Start Marker] ──[Line Style]── [End Marker]`.
/// Used for the wide live preview strip, Inspector preset buttons, and Edge Context Menu items.
#[component]
pub(crate) fn EdgeConnectorMiniSvg(
  line_style: EdgeLineStyle,
  start: EdgeMarker,
  end: EdgeMarker,
  wide: bool,
  #[props(default = false)] compact_ctx: bool,
) -> Element {
  let (sw, dash) = line_style_svg_attrs(line_style);
  let dash_str = dash.unwrap_or("");
  if wide {
    let x1 = if start == EdgeMarker::None { "4" } else { "20" };
    let x2 = if end == EdgeMarker::None {
      "144"
    } else {
      "128"
    };
    // Wide 148x22 live connector preview inside the Edge Inspector preview bar.
    rsx! {
      svg {
        width: "100%",
        height: "22",
        view_box: "0 0 148 18",
        fill: "none",
        "aria-hidden": "true",
        line {
          x1: "{x1}",
          y1: "9",
          x2: "{x2}",
          y2: "9",
          stroke: "currentColor",
          stroke_width: "{sw}",
          stroke_dasharray: "{dash_str}",
          stroke_linecap: "round",
        }
        if start != EdgeMarker::None {
          g {
            transform: "translate(20 0) scale(-1 1)",
            EndpointShapeGlyph { marker: start, line_style }
          }
        }
        if end != EdgeMarker::None {
          g {
            transform: "translate(128 0)",
            EndpointShapeGlyph { marker: end, line_style }
          }
        }
      }
    }
  } else {
    let cls = if compact_ctx {
      "studio-ctx-mini-svg"
    } else {
      "studio-mini-svg"
    };
    let x1 = if start == EdgeMarker::None { "2" } else { "18" };
    let x2 = if end == EdgeMarker::None { "54" } else { "38" };
    // Compact 56x18 connector graphic scaled neatly into preset chips & context menu items.
    rsx! {
      svg {
        class: "{cls}",
        view_box: "0 0 56 18",
        fill: "none",
        "aria-hidden": "true",
        line {
          x1: "{x1}",
          y1: "9",
          x2: "{x2}",
          y2: "9",
          stroke: "currentColor",
          stroke_width: "{sw}",
          stroke_dasharray: "{dash_str}",
          stroke_linecap: "round",
        }
        if start != EdgeMarker::None {
          g {
            transform: "translate(18 0) scale(-1 1)",
            EndpointShapeGlyph { marker: start, line_style }
          }
        }
        if end != EdgeMarker::None {
          g {
            transform: "translate(38 0)",
            EndpointShapeGlyph { marker: end, line_style }
          }
        }
      }
    }
  }
}

pub(crate) fn edge_extra_text_tuple(sem: &EdgeSemantics) -> (String, String, String) {
  match sem {
    EdgeSemantics::Class {
      from_cardinality,
      to_cardinality,
      ..
    } => (
      from_cardinality.clone().unwrap_or_default(),
      to_cardinality.clone().unwrap_or_default(),
      String::new(),
    ),
    EdgeSemantics::State { action, .. } => (
      String::new(),
      String::new(),
      action.clone().unwrap_or_default(),
    ),
    _ => (String::new(), String::new(), String::new()),
  }
}

pub(crate) fn quick_connect_style_options(
  kind: DiagramKind,
  locale: UiLocale,
) -> Vec<(&'static str, &'static str)> {
  match (locale, kind) {
    (UiLocale::En, DiagramKind::Class) => vec![
      ("association", "──>  Association"),
      ("link", "───  Solid Link"),
      ("inheritance", "──▷  Inheritance"),
      ("realization", "- -▷  Realization"),
      ("composition", "◆──>  Composition"),
      ("aggregation", "◇──>  Aggregation"),
      ("dependency", "- ->  Dependency"),
    ],
    (UiLocale::ZhCn, DiagramKind::Class) => vec![
      ("association", "──>  关联 (Association)"),
      ("link", "───  无向实线 (Link)"),
      ("inheritance", "──▷  继承 (Inheritance)"),
      ("realization", "- -▷  实现 (Realization)"),
      ("composition", "◆──>  组合 (Composition)"),
      ("aggregation", "◇──>  聚合 (Aggregation)"),
      ("dependency", "- ->  依赖 (Dependency)"),
    ],
    (UiLocale::En, DiagramKind::Er) => vec![
      ("er_1_0m", "|| : o<  1 : 0..* (Solid)"),
      ("er_1_1m", "|| : |<  1 : 1..* (Solid)"),
      ("er_1_1", "|| : ||  1 : 1 (Solid)"),
      ("er_1_01", "|| : o|  1 : 0..1 (Solid)"),
      ("er_nm_dashed", "o< : o<  0..* : 0..* (Dashed)"),
    ],
    (UiLocale::ZhCn, DiagramKind::Er) => vec![
      ("er_1_0m", "|| : o<  1 : 0..*（实线）"),
      ("er_1_1m", "|| : |<  1 : 1..*（实线）"),
      ("er_1_1", "|| : ||  1 : 1（实线）"),
      ("er_1_01", "|| : o|  1 : 0..1（实线）"),
      ("er_nm_dashed", "o< : o<  0..* : 0..*（虚线）"),
    ],
    (UiLocale::En, DiagramKind::Sequence) => vec![
      ("sync", "──▶  Sync Call"),
      ("async", "──>  Async Msg"),
      ("return", "- -▶  Return"),
      ("error", "- -×  Error"),
    ],
    (UiLocale::ZhCn, DiagramKind::Sequence) => vec![
      ("sync", "──▶  同步调用"),
      ("async", "──>  异步消息"),
      ("return", "- -▶  返回"),
      ("error", "- -×  异常中断"),
    ],
    (UiLocale::En, DiagramKind::Mindmap) => vec![
      ("dashed", "- -▶  Dashed"),
      ("normal", "──▶  Normal"),
      ("main", "━━▶  Main Path"),
      ("error", "- -×  Error"),
    ],
    (UiLocale::ZhCn, DiagramKind::Mindmap) => vec![
      ("dashed", "- -▶  虚线关联"),
      ("normal", "──▶  普通连线"),
      ("main", "━━▶  主链路"),
      ("error", "- -×  异常连线"),
    ],
    (
      UiLocale::En,
      DiagramKind::Arch
      | DiagramKind::Flowchart
      | DiagramKind::State
      | DiagramKind::C4
      | DiagramKind::Gantt,
    ) => vec![
      ("normal", "──▶  Normal"),
      ("main", "━━▶  Main Path"),
      ("dashed", "- -▶  Dashed"),
      ("error", "- -×  Error"),
    ],
    (
      UiLocale::ZhCn,
      DiagramKind::Arch
      | DiagramKind::Flowchart
      | DiagramKind::State
      | DiagramKind::C4
      | DiagramKind::Gantt,
    ) => vec![
      ("normal", "──▶  普通连线"),
      ("main", "━━▶  主链路"),
      ("dashed", "- -▶  虚线"),
      ("error", "- -×  异常"),
    ],
  }
}

pub(crate) fn parse_quick_connect_style(kind: DiagramKind, key: &str) -> NewEdgeStyle {
  match kind {
    DiagramKind::Class => {
      NewEdgeStyle::Class(ClassRelationKind::parse(key).unwrap_or(ClassRelationKind::Association))
    }
    DiagramKind::Er => match key {
      "er_1_1" => NewEdgeStyle::Er {
        from_card: Cardinality::One,
        to_card: Cardinality::One,
        identifying: true,
      },
      "er_1_01" => NewEdgeStyle::Er {
        from_card: Cardinality::One,
        to_card: Cardinality::ZeroOrOne,
        identifying: true,
      },
      "er_1_1m" => NewEdgeStyle::Er {
        from_card: Cardinality::One,
        to_card: Cardinality::OneOrMore,
        identifying: true,
      },
      "er_nm_dashed" => NewEdgeStyle::Er {
        from_card: Cardinality::ZeroOrMore,
        to_card: Cardinality::ZeroOrMore,
        identifying: false,
      },
      _ => NewEdgeStyle::Er {
        from_card: Cardinality::One,
        to_card: Cardinality::ZeroOrMore,
        identifying: true,
      },
    },
    DiagramKind::Sequence => {
      NewEdgeStyle::Sequence(MessageKind::parse(key).unwrap_or(MessageKind::Sync))
    }
    DiagramKind::Mindmap => {
      NewEdgeStyle::EdgeKind(EdgeKind::parse(key).unwrap_or(EdgeKind::Dashed))
    }
    DiagramKind::Arch
    | DiagramKind::Flowchart
    | DiagramKind::State
    | DiagramKind::C4
    | DiagramKind::Gantt => {
      NewEdgeStyle::EdgeKind(EdgeKind::parse(key).unwrap_or(EdgeKind::Normal))
    }
  }
}

pub(crate) fn parse_side_opt(raw: &str) -> Option<Side> {
  match raw {
    "top" => Some(Side::Top),
    "bottom" => Some(Side::Bottom),
    "left" => Some(Side::Left),
    "right" => Some(Side::Right),
    _ => None,
  }
}

pub(crate) fn parse_corridor_opt(raw: &str) -> Option<Corridor> {
  match raw {
    "left" => Some(Corridor::Left),
    "right" => Some(Corridor::Right),
    "top" => Some(Corridor::Top),
    "bottom" => Some(Corridor::Bottom),
    _ => None,
  }
}

pub(crate) fn split_inline_code_segments(text: &str) -> Vec<(bool, &str)> {
  let mut segments = Vec::new();
  let mut rest = text;
  while let Some(start) = rest.find('`') {
    if start > 0 {
      segments.push((false, &rest[..start]));
    }
    let after_start = &rest[start + 1..];
    if let Some(end) = after_start.find('`') {
      if end > 0 {
        segments.push((true, &after_start[..end]));
      }
      rest = &after_start[end + 1..];
    } else {
      segments.push((false, &rest[start..]));
      return segments;
    }
  }
  if !rest.is_empty() {
    segments.push((false, rest));
  }
  segments
}

fn load_initial_file_workspace(path: &Path) -> Option<StudioWorkspace> {
  let kind = match classify_dropped_file(path) {
    DroppedFileKind::IrDocument => match std::fs::read_to_string(path) {
      Ok(content) => classify_dropped_file_with_content(path, &content),
      Err(_) => DroppedFileKind::IrDocument,
    },
    other => other,
  };
  match kind {
    DroppedFileKind::IrDocument => StudioWorkspace::from_file(path).ok(),
    DroppedFileKind::Mermaid
    | DroppedFileKind::Sql
    | DroppedFileKind::Cargo
    | DroppedFileKind::OpenApi
    | DroppedFileKind::Compose
    | DroppedFileKind::Prisma
    | DroppedFileKind::Kubernetes
    | DroppedFileKind::Protobuf
    | DroppedFileKind::GraphQl
    | DroppedFileKind::Terraform
    | DroppedFileKind::GitHubActions => StudioWorkspace::from_external_file(path).ok(),
    DroppedFileKind::Unsupported => None,
  }
}

pub(crate) fn init_workspace(config: &StudioLaunchConfig) -> StudioWorkspace {
  let mut ws = if let Some(src) = &config.initial_source
    && let Ok(loaded) = StudioWorkspace::from_source_str(src, None)
  {
    loaded
  } else if let Some(path) = &config.initial_file
    && let Some(loaded) = load_initial_file_workspace(path)
  {
    loaded
  } else {
    match StudioWorkspace::from_sample(config.initial_sample) {
      Ok(ws) => ws,
      Err(_) => match StudioWorkspace::from_source_str(BuiltInSample::Arch.source(), None) {
        Ok(ws) => ws,
        Err(err) => unreachable!("built-in golden Arch fixture failed to parse: {err}"),
      },
    }
  };
  if !config.initial_multi_selected.is_empty() {
    ws.set_multi_node_selection(config.initial_multi_selected.clone());
  } else if let Some(sel) = &config.initial_selected {
    ws.set_single_selection(Some(sel.clone()));
  }
  if let Some((source, label, old_raw)) = &config.initial_diff_base {
    let _ = ws.enter_diff_with_source(*source, label.clone(), old_raw);
  }
  ws
}

pub(crate) const fn resolve_chrome_theme(appearance: UiAppearance, preset: ThemePreset) -> Theme {
  if appearance.is_dark(preset) {
    Theme::Dark
  } else {
    Theme::Light
  }
}

pub(crate) const fn notice_to_sonner(level: NoticeLevel) -> SonnerVariant {
  match level {
    NoticeLevel::Info => SonnerVariant::Info,
    NoticeLevel::Success => SonnerVariant::Success,
    NoticeLevel::Warning => SonnerVariant::Warning,
    NoticeLevel::Error => SonnerVariant::Error,
  }
}

/// Zero-prop static stylesheet + bundled SIL OFL `@font-face` wrapper so Dioxus
/// skips re-diffing multi-MB Base64 font CSS when interactive Studio signals mutate.
#[component]
pub(crate) fn StaticStudioStyles() -> Element {
  let font_css = bundled_font_face_css();
  rsx! {
    style { dangerous_inner_html: "{STUDIO_CSS}" }
    style { dangerous_inner_html: "{font_css}" }
  }
}

/// Focuses and selects the Inspector's entity label input after Dioxus flushes the DOM.
pub(crate) fn focus_entity_label_input() {
  let _ = dioxus::document::eval(
    "requestAnimationFrame(() => requestAnimationFrame(() => { const el = document.getElementById('studio-entity-label-input'); if (el) { el.focus(); if (typeof el.select === 'function') el.select(); } }));",
  );
}

/// Focuses the Inspector's Quick Connect target picker after Dioxus flushes the DOM.
pub(crate) fn focus_connect_select() {
  let _ = dioxus::document::eval(
    "requestAnimationFrame(() => requestAnimationFrame(() => { const el = document.getElementById('studio-connect-target-select'); if (el) { el.focus(); } }));",
  );
}

/// Computes effective `(left, center, right)` panel basis percentages summing to
/// `100%` while preserving user-dragged sidebar widths across collapse/Zen toggles.
pub(crate) fn compute_panel_layout(
  left_size: f64,
  right_size: f64,
  left_collapsed: bool,
  right_collapsed: bool,
) -> (f64, f64, f64) {
  let eff_left = if left_collapsed {
    0.0
  } else {
    left_size.clamp(14.0, 36.0)
  };
  let eff_right = if right_collapsed {
    0.0
  } else {
    right_size.clamp(16.0, 40.0)
  };
  let eff_center = (100.0 - eff_left - eff_right).clamp(20.0, 100.0);
  (eff_left, eff_center, eff_right)
}

/// Pure Zen-mode state transition: hides both sidebars while remembering their
/// prior visibility, and restores the remembered layout on exit.
pub(crate) fn toggle_zen_panels(
  left_collapsed: bool,
  right_collapsed: bool,
  restore: Option<(bool, bool)>,
) -> (bool, bool, Option<(bool, bool)>) {
  if left_collapsed && right_collapsed {
    let (prev_left, prev_right) = match restore {
      Some((true, true)) | None => (false, false),
      Some(pair) => pair,
    };
    (prev_left, prev_right, None)
  } else {
    (true, true, Some((left_collapsed, right_collapsed)))
  }
}
