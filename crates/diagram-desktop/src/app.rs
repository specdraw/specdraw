//! Dioxus 0.7 + `dioxus-shadcn` 3-pane Desktop Studio workbench.
//!
//! Architectural invariants enforced here:
//! - Pure standard SVG preview (zero `<foreignObject>`) with bundled SIL OFL 1.1
//!   `@font-face` rules so `WKWebView` matches CLI `resvg`/`svg2pdf` to `<= 1.06 px`.
//! - Live `.darch.yaml`/`.darch.json` hot-reload via `notify` parent-dir watcher
//!   with self-write suppression and override preservation.
//! - Overlays (`SonnerViewport`, and in S2.3 `ContextMenu`/`Popover`/`Dialog`)
//!   are strictly mounted **outside** `ResizablePanelGroup` (`overflow-hidden`)
//!   and outside the canvas CSS Transform container.

use std::path::PathBuf;
use std::time::Duration;

use diagram_core::diagnostics::Severity;
use diagram_core::ir::ThemePreset;
use dioxus::prelude::*;
use dioxus_shadcn::{
  Badge, BadgeSize, BadgeStyle, BadgeVariant, Button, ButtonSize, ButtonVariant, LayoutOrientation,
  Menubar, MenubarContent, MenubarItem, MenubarMenu, MenubarSeparator, MenubarShortcut,
  MenubarTrigger, ResizableHandle, ResizablePanel, ResizablePanelGroup, ResizablePanelState,
  Separator, SonnerClose, SonnerContent, SonnerDescription, SonnerIcon, SonnerPlacement,
  SonnerTitle, SonnerToast, SonnerVariant, SonnerViewport, Tabs, TabsContent, TabsList,
  TabsTrigger, TabsVariant, Theme, ThemeController, Tree, TreeItem, resizable_resize_pair,
};

use crate::fonts::bundled_font_face_css;
use crate::state::{
  BuiltInSample, EntityKind, NoticeLevel, OutlineEntry, ReloadOutcome, StudioNotice,
  StudioWorkspace, default_expanded_outline_ids, find_outline_entity, kind_badge_label,
};
use crate::watcher::{FileWatcher, WatchEvent};

const STUDIO_CSS: &str = include_str!("../assets/studio.css");

/// Launch parameters for [`StudioApp`], supporting both CLI file startup and
/// deterministic `dioxus-ssr` component tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StudioLaunchConfig {
  pub initial_file: Option<PathBuf>,
  pub initial_sample: BuiltInSample,
}

impl Default for StudioLaunchConfig {
  fn default() -> Self {
    Self {
      initial_file: None,
      initial_sample: BuiltInSample::Arch,
    }
  }
}

/// Root Desktop Studio Dioxus 0.7 component.
#[component]
pub fn StudioApp(#[props(default)] config: StudioLaunchConfig) -> Element {
  let initial_config = config.clone();
  let mut workspace = use_signal(move || init_workspace(&initial_config));
  let mut ui_theme = use_signal(move || theme_from_preset(workspace.read().doc.theme.preset));

  // 3-pane widths (left outline | center canvas | right inspector) summing to 100%.
  let mut left_size = use_signal(|| 22.0_f64);
  let mut center_size = use_signal(|| 54.0_f64);
  let mut right_size = use_signal(|| 24.0_f64);

  let mut left_tab = use_signal(|| "outline".to_owned());
  let mut right_tab = use_signal(|| "inspector".to_owned());
  let mut show_grid = use_signal(|| true);

  let mut expanded_outline =
    use_signal(move || default_expanded_outline_ids(&workspace.read().outline));

  let mut notice_seq = use_signal(|| 1_u64);
  let mut notices = use_signal(Vec::<StudioNotice>::new);
  let mut push_notice = move |title: &str, description: String, level: NoticeLevel| {
    let id = *notice_seq.read();
    notice_seq.set(id + 1);
    notices.with_mut(|list| {
      list.push(StudioNotice {
        id,
        title: title.to_owned(),
        description,
        level,
      });
      if list.len() > 4 {
        list.remove(0);
      }
    });
  };

  // Live filesystem watcher polling loop: whenever `file_path` is attached,
  // monitors its parent directory and hot-reloads external edits automatically.
  let active_file = workspace.read().file_path.clone();
  use_effect(use_reactive((&active_file,), move |(watched_file,)| {
    let Some(path) = watched_file else {
      return;
    };
    let Ok(watcher) = FileWatcher::start(&path, Duration::from_millis(120)) else {
      return;
    };
    spawn(async move {
      let _keep_alive = watcher;
      loop {
        if let Some(ev) = _keep_alive.try_recv() {
          match ev {
            WatchEvent::Changed(_) => {
              let outcome = workspace.write().reload_from_disk();
              match outcome {
                ReloadOutcome::Reloaded {
                  preserved_overrides,
                  orphan_warnings,
                } => {
                  let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
                  expanded_outline.set(next_expanded);
                  let mut desc = String::from("Reloaded updated IR from disk.");
                  if preserved_overrides {
                    desc.push_str(" Preserved active visual overrides.");
                  }
                  if orphan_warnings > 0 {
                    desc.push_str(&format!(" {orphan_warnings} orphan override warning(s)."));
                  }
                  push_notice("Hot Reloaded", desc, NoticeLevel::Success);
                }
                ReloadOutcome::Error(err) => {
                  push_notice("Reload Parse Error", err, NoticeLevel::Error);
                }
                ReloadOutcome::SkippedSelfWrite | ReloadOutcome::NoFileAttached => {}
              }
            }
            WatchEvent::Removed(p) => {
              push_notice(
                "File Removed",
                format!("Watched file no longer exists: {}", p.display()),
                NoticeLevel::Warning,
              );
            }
            WatchEvent::Error(err) => {
              push_notice("File Watcher Error", err, NoticeLevel::Error);
            }
          }
        }
        async_sleep_ms(120).await;
      }
    });
  }));

  // Snapshot view data for this render pass.
  let ws_read = workspace.read();
  let display_name = ws_read.display_name();
  let doc_title = ws_read.doc.meta.title.clone();
  let doc_kind = kind_badge_label(ws_read.doc.kind());
  let doc_preset = ws_read.doc.theme.preset;
  let canvas_w = ws_read.rendered.width;
  let canvas_h = ws_read.rendered.height;
  let svg_markup = ws_read.rendered.svg.clone();
  let raw_source = ws_read.raw_source.clone();
  let format_label = ws_read.format.label();
  let is_dirty = ws_read.dirty;
  let has_file = ws_read.file_path.is_some();
  let parse_error = ws_read.parse_error.clone();
  let active_sample = ws_read.active_sample;
  let outline_entries = ws_read.outline.clone();
  let selected_entity = ws_read.selected.clone();
  let selected_bounds = selected_entity
    .as_ref()
    .and_then(|sel| ws_read.entity_bounds(&sel.id));
  let report = ws_read.effective_report();
  let error_count = report.error_count;
  let warning_count = report.warning_count;
  let crossings = report.metrics.crossings.unwrap_or(0);
  let node_count = report.metrics.node_count;
  let edge_count = report.metrics.edge_count;
  let override_node_count = ws_read.doc.overrides.nodes.len();
  let override_edge_count = ws_read.doc.overrides.edges.len();
  let reload_count = ws_read.reload_count;
  drop(ws_read);

  let selected_id_for_tree = selected_entity
    .as_ref()
    .map(|s| s.id.clone())
    .unwrap_or_default();

  let mut switch_sample = move |sample: BuiltInSample| {
    let res = workspace.write().load_sample(sample);
    match res {
      Ok(()) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        ui_theme.set(theme_from_preset(workspace.read().doc.theme.preset));
        push_notice(
          "Sample Loaded",
          format!("Switched to {} golden fixture.", sample.label()),
          NoticeLevel::Info,
        );
      }
      Err(err) => push_notice("Load Failed", err, NoticeLevel::Error),
    }
  };

  let mut toggle_doc_theme = move |preset: ThemePreset| {
    let res = workspace.write().set_theme_preset(preset);
    match res {
      Ok(()) => {
        ui_theme.set(theme_from_preset(preset));
        let name = match preset {
          ThemePreset::EditorialLight => "Editorial Light",
          ThemePreset::EditorialDark => "Editorial Dark",
        };
        push_notice(
          "Theme Updated",
          format!("Applied {name}."),
          NoticeLevel::Info,
        );
      }
      Err(err) => push_notice("Theme Error", err, NoticeLevel::Error),
    }
  };

  let on_save = move |_| {
    let res = workspace.write().save_to_disk();
    match res {
      Ok(path) => push_notice(
        "Saved",
        format!("Atomically wrote {}.", path.display()),
        NoticeLevel::Success,
      ),
      Err(err) => push_notice("Save Skipped", err, NoticeLevel::Warning),
    }
  };

  let on_reload = move |_| {
    let outcome = workspace.write().reload_from_disk();
    match outcome {
      ReloadOutcome::Reloaded {
        preserved_overrides,
        orphan_warnings,
      } => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        let msg = format!(
          "Reloaded from disk (overrides preserved: {preserved_overrides}, orphan warnings: {orphan_warnings})."
        );
        push_notice("Reloaded", msg, NoticeLevel::Success);
      }
      ReloadOutcome::SkippedSelfWrite => {
        push_notice(
          "Up to Date",
          "Disk file matches current buffer.".to_owned(),
          NoticeLevel::Info,
        );
      }
      ReloadOutcome::NoFileAttached => {
        push_notice(
          "Built-in Sample",
          "Open a .darch.yaml/.darch.json file via CLI argument to enable disk reload.".to_owned(),
          NoticeLevel::Info,
        );
      }
      ReloadOutcome::Error(err) => push_notice("Reload Failed", err, NoticeLevel::Error),
    }
  };

  let on_prune_orphans = move |_| match workspace.write().prune_orphan_overrides() {
    Ok(removed) if !removed.is_empty() => {
      push_notice(
        "Pruned Orphans",
        format!("Removed {} stale override(s).", removed.len()),
        NoticeLevel::Success,
      );
    }
    Ok(_) => push_notice(
      "Clean",
      "No orphan overrides found.".to_owned(),
      NoticeLevel::Info,
    ),
    Err(err) => push_notice("Prune Failed", err, NoticeLevel::Error),
  };

  let on_reset_overrides = move |_| match workspace.write().reset_all_overrides() {
    Ok(true) => push_notice(
      "Overrides Cleared",
      "Reset all node/edge visual overrides.".to_owned(),
      NoticeLevel::Info,
    ),
    Ok(false) => push_notice(
      "No Overrides",
      "Document already uses pure semantic layout.".to_owned(),
      NoticeLevel::Info,
    ),
    Err(err) => push_notice("Reset Failed", err, NoticeLevel::Error),
  };

  let font_css = bundled_font_face_css();
  let stage_class = if show_grid() {
    "studio-canvas-stage has-grid"
  } else {
    "studio-canvas-stage"
  };

  rsx! {
    style { dangerous_inner_html: "{STUDIO_CSS}" }
    style { dangerous_inner_html: "{font_css}" }

    ThemeController {
      theme: ui_theme(),
      storage_key: "diagram-arch-studio-theme".to_owned(),
      on_theme_change: move |next: Theme| ui_theme.set(next),
    }

    div {
      class: "studio-shell",
      "data-studio-root": "true",

      // Top application bar with dioxus-shadcn Menubar + live document badges.
      header {
        class: "studio-topbar",
        div {
          class: "studio-topbar-left",
          span { class: "studio-brand", "diagram-arch Studio" }
          Menubar {
            class: "h-8 border-none bg-transparent p-0",
            "aria-label": "Studio application menu",

            MenubarMenu {
              value: "file".to_owned(),
              MenubarTrigger { "File" }
              MenubarContent {
                MenubarItem {
                  disabled: !has_file,
                  onclick: on_save,
                  "Save"
                  MenubarShortcut { "⌘S" }
                }
                MenubarItem {
                  disabled: !has_file,
                  onclick: on_reload,
                  "Reload from Disk"
                  MenubarShortcut { "⌘R" }
                }
                MenubarSeparator {}
                for sample in BuiltInSample::ALL {
                  MenubarItem {
                    onclick: move |_| switch_sample(sample),
                    "Open Sample: {sample.label()}"
                  }
                }
              }
            }

            MenubarMenu {
              value: "edit".to_owned(),
              MenubarTrigger { "Edit" }
              MenubarContent {
                MenubarItem {
                  onclick: on_prune_orphans,
                  "Prune Orphan Overrides"
                }
                MenubarItem {
                  destructive: true,
                  onclick: on_reset_overrides,
                  "Reset All Overrides"
                }
              }
            }

            MenubarMenu {
              value: "view".to_owned(),
              MenubarTrigger { "View" }
              MenubarContent {
                MenubarItem {
                  onclick: move |_| show_grid.set(!show_grid()),
                  if show_grid() { "Hide Dot Grid" } else { "Show Dot Grid" }
                }
                MenubarItem {
                  onclick: move |_| right_tab.set("lint".to_owned()),
                  "Focus Lint Diagnostics"
                }
              }
            }

            MenubarMenu {
              value: "theme".to_owned(),
              MenubarTrigger { "Theme" }
              MenubarContent {
                MenubarItem {
                  onclick: move |_| toggle_doc_theme(ThemePreset::EditorialLight),
                  "Editorial Light"
                }
                MenubarItem {
                  onclick: move |_| toggle_doc_theme(ThemePreset::EditorialDark),
                  "Editorial Dark"
                }
              }
            }
          }

          span {
            class: "studio-file-chip",
            title: "{display_name}",
            if is_dirty { "• {display_name}" } else { "{display_name}" }
          }
        }

        div {
          class: "studio-topbar-right",
          Badge { variant: BadgeVariant::Secondary, style: BadgeStyle::Soft, size: BadgeSize::Sm, "{doc_kind}" }
          Badge { variant: BadgeVariant::Outline, size: BadgeSize::Sm, "{canvas_w}×{canvas_h}" }
          if error_count > 0 {
            Badge { variant: BadgeVariant::Destructive, size: BadgeSize::Sm, "{error_count} errors" }
          } else if warning_count > 0 {
            Badge { variant: BadgeVariant::Warning, size: BadgeSize::Sm, "{warning_count} warnings" }
          } else {
            Badge { variant: BadgeVariant::Success, style: BadgeStyle::Soft, size: BadgeSize::Sm, "0 issues" }
          }
          Button {
            variant: ButtonVariant::Outline,
            size: ButtonSize::Xs,
            onclick: move |_| {
              let next = match doc_preset {
                ThemePreset::EditorialLight => ThemePreset::EditorialDark,
                ThemePreset::EditorialDark => ThemePreset::EditorialLight,
              };
              toggle_doc_theme(next);
            },
            match doc_preset {
              ThemePreset::EditorialLight => "Dark",
              ThemePreset::EditorialDark => "Light",
            }
          }
        }
      }

      // Main 3-pane resizable workbench.
      main {
        class: "studio-body",
        ResizablePanelGroup {
          orientation: LayoutOrientation::Horizontal,
          "data-studio-workbench": "true",

          // Left Pane: Built-in sample switcher + Outline Tree / Source preview.
          ResizablePanel {
            size: left_size(),
            min_size: 14.0,
            max_size: 36.0,
            div {
              class: "studio-pane",
              div {
                class: "studio-sample-bar",
                for sample in BuiltInSample::ALL {
                  Button {
                    variant: if active_sample == Some(sample) {
                      ButtonVariant::Primary
                    } else {
                      ButtonVariant::Ghost
                    },
                    size: ButtonSize::Xs,
                    onclick: move |_| switch_sample(sample),
                    "{sample.label()}"
                  }
                }
              }

              Tabs {
                value: Some(left_tab()),
                on_value_change: move |next| left_tab.set(next),
                variant: TabsVariant::Underline,
                class: "flex flex-1 min-h-0 flex-col",

                TabsList {
                  class: "px-3 pt-1",
                  TabsTrigger { value: "outline".to_owned(), "Outline" }
                  TabsTrigger { value: "source".to_owned(), "IR ({format_label})" }
                }

                TabsContent {
                  value: "outline".to_owned(),
                  class: "studio-pane-body mt-0",
                  Tree {
                    expanded: Some(expanded_outline()),
                    on_expanded_change: move |next| expanded_outline.set(next),
                    selected: Some(selected_id_for_tree.clone()),
                    on_selected_change: move |id: String| {
                      let found = find_outline_entity(&workspace.read().outline, &id);
                      workspace.write().selected = found;
                    },
                    toggle_on_select: false,
                    "aria-label": "Diagram outline",
                    for entry in &outline_entries {
                      OutlineTreeBranch { entry: entry.clone() }
                    }
                  }
                }

                TabsContent {
                  value: "source".to_owned(),
                  class: "studio-pane-body mt-0",
                  pre {
                    class: "studio-source-pre",
                    "{raw_source}"
                  }
                }
              }
            }
          }

          ResizableHandle {
            orientation: LayoutOrientation::Horizontal,
            value: left_size(),
            min: 14.0,
            max: 36.0,
            step: 2.0,
            on_resize: move |delta| {
              let left_state = ResizablePanelState::new(left_size(), 14.0, 36.0);
              let center_state = ResizablePanelState::new(center_size(), 30.0, 75.0);
              let (next_left, next_center) = resizable_resize_pair(left_state, center_state, delta);
              left_size.set(next_left.size);
              center_size.set(next_center.size);
            },
          }

          // Center Pane: Pure-SVG interactive stage.
          ResizablePanel {
            size: center_size(),
            min_size: 30.0,
            max_size: 75.0,
            div {
              class: "{stage_class}",
              "data-studio-canvas-stage": "true",

              if let Some(err) = &parse_error {
                div {
                  class: "studio-error-banner",
                  role: "alert",
                  strong { "IR Parse Error (showing last valid render): " }
                  span { "{err}" }
                }
              }

              div {
                class: "studio-canvas-viewport",
                div {
                  class: "studio-canvas-transform",
                  "data-studio-transform": "true",
                  style: "transform: matrix(1, 0, 0, 1, 24, 24);",
                  div {
                    class: "studio-canvas-svg-host",
                    dangerous_inner_html: "{svg_markup}",
                  }
                  if let Some(rect) = selected_bounds {
                    div {
                      class: "studio-highlight-ring",
                      "data-studio-highlight": "true",
                      style: "left: {rect.x - 4.0:.1}px; top: {rect.y - 4.0:.1}px; width: {rect.w + 8.0:.1}px; height: {rect.h + 8.0:.1}px;",
                    }
                  }
                }
              }
            }
          }

          ResizableHandle {
            orientation: LayoutOrientation::Horizontal,
            value: center_size(),
            min: 30.0,
            max: 75.0,
            step: 2.0,
            on_resize: move |delta| {
              let center_state = ResizablePanelState::new(center_size(), 30.0, 75.0);
              let right_state = ResizablePanelState::new(right_size(), 16.0, 40.0);
              let (next_center, next_right) =
                resizable_resize_pair(center_state, right_state, delta);
              center_size.set(next_center.size);
              right_size.set(next_right.size);
            },
          }

          // Right Pane: Inspector / Lint Diagnostics / Theme summary.
          ResizablePanel {
            size: right_size(),
            min_size: 16.0,
            max_size: 40.0,
            div {
              class: "studio-pane",
              Tabs {
                value: Some(right_tab()),
                on_value_change: move |next| right_tab.set(next),
                variant: TabsVariant::Underline,
                class: "flex flex-1 min-h-0 flex-col",

                TabsList {
                  class: "px-3 pt-1",
                  TabsTrigger { value: "inspector".to_owned(), "Inspector" }
                  TabsTrigger {
                    value: "lint".to_owned(),
                    "Lint ({error_count + warning_count})"
                  }
                  TabsTrigger { value: "theme".to_owned(), "Theme" }
                }

                TabsContent {
                  value: "inspector".to_owned(),
                  class: "studio-pane-body mt-0",
                  div {
                    class: "studio-section",
                    div { class: "studio-section-title", "Document" }
                    div { class: "text-sm font-medium", "{doc_title}" }
                    div {
                      class: "studio-field-grid",
                      div {
                        class: "studio-kv",
                        span { class: "studio-kv-label", "Nodes" }
                        span { class: "studio-kv-val", "{node_count}" }
                      }
                      div {
                        class: "studio-kv",
                        span { class: "studio-kv-label", "Edges" }
                        span { class: "studio-kv-val", "{edge_count}" }
                      }
                      div {
                        class: "studio-kv",
                        span { class: "studio-kv-label", "Crossings" }
                        span { class: "studio-kv-val", "{crossings}" }
                      }
                      div {
                        class: "studio-kv",
                        span { class: "studio-kv-label", "Overrides" }
                        span { class: "studio-kv-val", "{override_node_count}N / {override_edge_count}E" }
                      }
                    }
                  }

                  div {
                    class: "studio-section",
                    div { class: "studio-section-title", "Selection" }
                    if let Some(sel) = &selected_entity {
                      div {
                        class: "studio-field-row",
                        span { class: "font-medium", "{sel.id}" }
                        Badge { variant: BadgeVariant::Secondary, size: BadgeSize::Xs, "{sel.kind.label()}" }
                      }
                      if let Some(rect) = selected_bounds {
                        div {
                          class: "studio-field-grid",
                          div {
                            class: "studio-kv",
                            span { class: "studio-kv-label", "Position" }
                            span { class: "studio-kv-val", "{rect.x:.0}, {rect.y:.0}" }
                          }
                          div {
                            class: "studio-kv",
                            span { class: "studio-kv-label", "Size" }
                            span { class: "studio-kv-val", "{rect.w:.0} × {rect.h:.0}" }
                          }
                        }
                      }
                    } else {
                      p {
                        class: "text-xs text-muted-foreground",
                        "Select any node, edge, or group in the outline to inspect its laid-out geometry."
                      }
                    }
                  }
                }

                TabsContent {
                  value: "lint".to_owned(),
                  class: "studio-pane-body mt-0",
                  div {
                    class: "flex flex-col gap-2",
                    if report.diagnostics.is_empty() {
                      div {
                        class: "studio-kv",
                        span { class: "studio-kv-val", "All 8 geometric quality gates passed." }
                        span { class: "studio-kv-label", "0 errors · 0 warnings · {crossings} crossings" }
                      }
                    } else {
                      for diag in &report.diagnostics {
                        {
                          let target_opt = diag.target_id.clone();
                          let badge_variant = match diag.severity {
                            Severity::Error => BadgeVariant::Destructive,
                            Severity::Warning => BadgeVariant::Warning,
                          };
                          let code_str = format!("{:?}", diag.code);
                          let msg = diag.message.clone();
                          let sug = diag.suggestion.clone();
                          rsx! {
                            button {
                              r#type: "button",
                              class: "studio-lint-card",
                              onclick: move |_| {
                                if let Some(target_id) = target_opt.clone() {
                                  workspace.write().selected = Some(crate::state::EntitySelection {
                                    id: target_id,
                                    kind: EntityKind::Node,
                                  });
                                }
                              },
                              div {
                                class: "studio-field-row",
                                Badge { variant: badge_variant, size: BadgeSize::Xs, "{code_str}" }
                                if let Some(target) = &diag.target_id {
                                  span { class: "studio-kv-label", "{target}" }
                                }
                              }
                              div { class: "text-xs", "{msg}" }
                              div { class: "studio-kv-label", "{sug}" }
                            }
                          }
                        }
                      }
                    }
                  }
                }

                TabsContent {
                  value: "theme".to_owned(),
                  class: "studio-pane-body mt-0",
                  div {
                    class: "studio-section",
                    div { class: "studio-section-title", "Preset" }
                    div {
                      class: "studio-field-grid",
                      Button {
                        variant: if doc_preset == ThemePreset::EditorialLight {
                          ButtonVariant::Primary
                        } else {
                          ButtonVariant::Outline
                        },
                        size: ButtonSize::Sm,
                        onclick: move |_| toggle_doc_theme(ThemePreset::EditorialLight),
                        "Editorial Light"
                      }
                      Button {
                        variant: if doc_preset == ThemePreset::EditorialDark {
                          ButtonVariant::Primary
                        } else {
                          ButtonVariant::Outline
                        },
                        size: ButtonSize::Sm,
                        onclick: move |_| toggle_doc_theme(ThemePreset::EditorialDark),
                        "Editorial Dark"
                      }
                    }
                  }
                  Separator {}
                  div {
                    class: "studio-section",
                    div { class: "studio-section-title", "Font Parity" }
                    p {
                      class: "text-xs text-muted-foreground",
                      "5 SIL OFL 1.1 bundled font faces embedded via @font-face (Inter, JetBrains Mono, Noto Sans SC)."
                    }
                  }
                }
              }
            }
          }
        }
      }

      // Bottom telemetry status bar.
      footer {
        class: "studio-statusbar",
        div {
          class: "studio-statusbar-group",
          span { "IR v{diagram_core::IR_VERSION}" }
          span { "Format: {format_label}" }
          if has_file {
            span { "Watch: active (reloads: {reload_count})" }
          } else {
            span { "Watch: sample mode" }
          }
        }
        div {
          class: "studio-statusbar-group",
          span { "Pure SVG · Zero foreignObject" }
          span { "{canvas_w}×{canvas_h}px" }
        }
      }
    }

    // Overlays strictly mounted OUTSIDE ResizablePanelGroup (`overflow-hidden`) and Transform container.
    SonnerViewport {
      placement: SonnerPlacement::BottomRight,
      "data-studio-overlays": "true",
      for notice in notices() {
        {
          let nid = notice.id;
          let variant = notice_to_sonner(notice.level);
          rsx! {
            SonnerToast {
              key: "{nid}",
              variant,
              open: true,
              duration_ms: 4000,
              on_dismiss: move |_| {
                notices.with_mut(|list| list.retain(|n| n.id != nid));
              },
              SonnerIcon { variant }
              SonnerContent {
                SonnerTitle { "{notice.title}" }
                SonnerDescription { variant, "{notice.description}" }
              }
              SonnerClose {
                on_dismiss: move |_| {
                  notices.with_mut(|list| list.retain(|n| n.id != nid));
                },
                "×"
              }
            }
          }
        }
      }
    }
  }
}

#[component]
fn OutlineTreeBranch(entry: OutlineEntry) -> Element {
  let detail = entry.detail.clone();
  let group = if entry.children.is_empty() {
    None
  } else {
    Some(rsx! {
      for child in &entry.children {
        OutlineTreeBranch { entry: child.clone() }
      }
    })
  };

  rsx! {
    TreeItem {
      value: entry.id.clone(),
      group,
      span { class: "truncate", "{entry.label}" }
      if let Some(meta) = detail {
        span { class: "ml-auto text-xs text-muted-foreground", "{meta}" }
      }
    }
  }
}

fn init_workspace(config: &StudioLaunchConfig) -> StudioWorkspace {
  if let Some(path) = &config.initial_file
    && let Ok(ws) = StudioWorkspace::from_file(path)
  {
    return ws;
  }
  match StudioWorkspace::from_sample(config.initial_sample) {
    Ok(ws) => ws,
    Err(_) => {
      // Fallback: minimal valid empty-safe architecture document.
      let fallback = BuiltInSample::Arch.source();
      match StudioWorkspace::from_source_str(fallback, None) {
        Ok(ws) => ws,
        Err(err) => {
          unreachable!("built-in golden Arch fixture failed to parse: {err}")
        }
      }
    }
  }
}

const fn theme_from_preset(preset: ThemePreset) -> Theme {
  match preset {
    ThemePreset::EditorialLight => Theme::Light,
    ThemePreset::EditorialDark => Theme::Dark,
  }
}

const fn notice_to_sonner(level: NoticeLevel) -> SonnerVariant {
  match level {
    NoticeLevel::Info => SonnerVariant::Info,
    NoticeLevel::Success => SonnerVariant::Success,
    NoticeLevel::Warning => SonnerVariant::Warning,
    NoticeLevel::Error => SonnerVariant::Error,
  }
}

async fn async_sleep_ms(ms: u64) {
  use std::future::Future;
  use std::pin::Pin;
  use std::sync::{Arc, Mutex};
  use std::task::{Context, Poll, Waker};

  struct SleepState {
    done: bool,
    waker: Option<Waker>,
  }

  struct SleepFuture {
    state: Arc<Mutex<SleepState>>,
  }

  impl Future for SleepFuture {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
      let Ok(mut guard) = self.state.lock() else {
        return Poll::Ready(());
      };
      if guard.done {
        Poll::Ready(())
      } else {
        guard.waker = Some(cx.waker().clone());
        Poll::Pending
      }
    }
  }

  let state = Arc::new(Mutex::new(SleepState {
    done: false,
    waker: None,
  }));
  let state_bg = Arc::clone(&state);
  let _ = std::thread::Builder::new()
    .name("studio-watch-tick".to_owned())
    .spawn(move || {
      std::thread::sleep(Duration::from_millis(ms));
      if let Ok(mut guard) = state_bg.lock() {
        guard.done = true;
        if let Some(waker) = guard.waker.take() {
          waker.wake();
        }
      }
    });
  SleepFuture { state }.await;
}

#[cfg(test)]
mod tests {
  use super::*;

  fn render_with_config(config: StudioLaunchConfig) -> String {
    let mut dom = VirtualDom::new_with_props(StudioApp, StudioAppProps { config });
    dom.rebuild_in_place();
    dioxus_ssr::render(&dom)
  }

  #[test]
  fn ssr_renders_three_pane_workbench_across_all_four_samples() {
    for sample in BuiltInSample::ALL {
      let html = render_with_config(StudioLaunchConfig {
        initial_file: None,
        initial_sample: sample,
      });

      // Menubar + 2 Resizable handles (3 panes) + Outline Tree + Pure SVG + Embedded @font-face.
      assert!(
        html.contains(r#"role="menubar""#),
        "missing menubar for {sample:?}"
      );
      assert_eq!(
        html.matches(r#"data-dxui-resizable-handle="#).count(),
        2,
        "expected 2 resize handles for 3 panes ({sample:?})"
      );
      assert!(
        html.contains(r#"role="tree""#),
        "missing outline tree for {sample:?}"
      );
      assert!(
        html.contains("<svg "),
        "missing pure SVG canvas for {sample:?}"
      );
      assert!(
        !html.contains("<foreignObject"),
        "forbidden <foreignObject> detected in {sample:?}"
      );
      assert!(
        html.contains("@font-face"),
        "missing bundled @font-face rules for WKWebView font parity ({sample:?})"
      );
      assert!(html.contains("font-family: 'Inter'"));
      assert!(html.contains("font-family: 'Noto Sans SC'"));
      assert!(
        html.contains("0 issues"),
        "expected 0 issues badge for {sample:?}"
      );

      // Overlay isolation invariant: SonnerViewport must appear AFTER the studio-shell
      // (strictly outside ResizablePanelGroup's overflow-hidden and Transform container).
      let workbench_pos = html
        .find(r#"data-studio-workbench="true""#)
        .expect("workbench marker");
      let transform_pos = html
        .find(r#"data-studio-transform="true""#)
        .expect("transform marker");
      let overlays_pos = html
        .find(r#"data-studio-overlays="true""#)
        .expect("overlays marker");
      assert!(
        workbench_pos < transform_pos && transform_pos < overlays_pos,
        "overlays must be mounted outside workbench and transform container"
      );
    }
  }

  #[test]
  fn ssr_loads_file_from_disk_and_enables_watch_status() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("custom.darch.yaml");
    std::fs::write(&path, BuiltInSample::Mindmap.source()).expect("write fixture");

    let html = render_with_config(StudioLaunchConfig {
      initial_file: Some(path),
      initial_sample: BuiltInSample::Arch,
    });

    assert!(html.contains("custom.darch.yaml"));
    assert!(html.contains("Watch: active"));
    assert!(html.contains("mindmap"));
  }
}
