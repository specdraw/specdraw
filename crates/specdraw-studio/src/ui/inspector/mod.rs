//! Right Studio pane wrapper (`Tabs`) and modular Inspector sections:
//! - `document`: document title, diagram layout/axis controls & summary metrics
//! - `multi_select`: multi-node alignment, distribution, tone & batch delete
//! - `node`: per-node semantics across all 9 kinds, icons, overrides & quick-connect
//! - `edge`: per-edge visual connector builder, markers, corridors, waypoints & reconnect

mod document;
mod edge;
mod multi_select;
mod node;

use dioxus::prelude::*;
use dioxus_shadcn::{
  Badge, BadgeSize, BadgeVariant, Button, ButtonSize, ButtonVariant, Input, InputSize, Tabs,
  TabsContent, TabsList, TabsTrigger, TabsVariant,
};

use crate::i18n;
use crate::state::EntityKind;
use crate::ui::StudioCtx;
use crate::ui::widgets::*;

use crate::ui::diff_panel::DiffPanelBody;
use crate::ui::export_panel::ExportTabBody;
use crate::ui::inspector::document::DocumentInspectorSection;
use crate::ui::inspector::edge::EdgeInspectorSection;
use crate::ui::inspector::multi_select::MultiSelectInspectorSection;
use crate::ui::inspector::node::NodeInspectorSection;
use crate::ui::lint_panel::LintTabBody;
use crate::ui::theme_panel::ThemeTabBody;

#[component]
pub(crate) fn StudioRightPane() -> Element {
  let mut ctx = use_context::<StudioCtx>();
  let locale = ctx.locale();
  let issue_count = use_memo(move || {
    let report = ctx.workspace.read().effective_report();
    report.error_count + report.warning_count
  });
  let is_diff_mode = ctx.workspace.read().is_diff_mode();

  if (ctx.right_collapsed)() {
    return rsx! {};
  }

  if is_diff_mode {
    return rsx! {
      div {
        class: "studio-pane",
        div {
          class: "studio-pane-body mt-0",
          DiffPanelBody {}
        }
      }
    };
  }

  rsx! {
    div {
      class: "studio-pane",
      Tabs {
        value: Some((ctx.right_tab)()),
        on_value_change: move |next| ctx.right_tab.set(next),
        variant: TabsVariant::Underline,
        class: "flex flex-1 min-h-0 flex-col",

        TabsList {
          class: "studio-tabs-bar px-3 pt-1",
          TabsTrigger { value: "inspector".to_owned(), {locale.t("Inspector", "检查器")} }
          TabsTrigger {
            value: "lint".to_owned(),
            "{i18n::lint_tab_label(locale, issue_count())}"
          }
          TabsTrigger { value: "theme".to_owned(), {locale.t("Theme", "主题")} }
          TabsTrigger { value: "export".to_owned(), {locale.t("Export", "导出")} }
        }

        TabsContent {
          value: "inspector".to_owned(),
          class: "studio-pane-body mt-0",
          InspectorTabBody {}
        }
        TabsContent {
          value: "lint".to_owned(),
          class: "studio-pane-body mt-0",
          LintTabBody {}
        }
        TabsContent {
          value: "theme".to_owned(),
          class: "studio-pane-body mt-0",
          ThemeTabBody {}
        }
        TabsContent {
          value: "export".to_owned(),
          class: "studio-pane-body mt-0",
          ExportTabBody {}
        }
      }
    }
  }
}

#[component]
pub(crate) fn InspectorTabBody() -> Element {
  let ctx = use_context::<StudioCtx>();
  if (ctx.right_collapsed)() || (ctx.right_tab)() != "inspector" {
    return rsx! {};
  }
  let mut entity_label_draft = ctx.entity_label_draft;
  let mut entity_subtitle_draft = ctx.entity_subtitle_draft;
  let mut ime_composing = ctx.ime_composing;
  let locale = ctx.locale();
  let ws_read = ctx.workspace.read();
  let selected_entity = ws_read.selected.clone();
  let multi_selected_count = ws_read.multi_selected_nodes.len();
  let selected_text_fields = selected_entity
    .as_ref()
    .and_then(|sel| ws_read.entity_text_fields(sel));
  let selected_bounds = selected_entity
    .as_ref()
    .and_then(|sel| ws_read.entity_bounds(&sel.id));
  drop(ws_read);

  rsx! {
    div {
      class: "studio-pane-stack",
      DocumentInspectorSection {}

      div {
        class: "studio-section",
        div { class: "studio-section-title", {locale.t("Selection", "当前选中")} }
        if multi_selected_count >= 2 {
          MultiSelectInspectorSection {}
        } else if let Some(sel) = &selected_entity {
          {
            let display_heading = selected_text_fields
              .as_ref()
              .filter(|f| !f.primary.trim().is_empty())
              .map(|f| strip_display_backticks(&f.primary.replace('\n', " ")))
              .unwrap_or_else(|| sel.id.clone());
            rsx! {
                          div {
                            class: "studio-field-row",
                            span { class: "font-medium", "{display_heading}" }
                            Badge { variant: BadgeVariant::Secondary, size: BadgeSize::Xs, "{i18n::entity_kind_label(locale, sel.kind)}" }
                          }
                          div {
                            class: "studio-field-row",
                            span { class: "studio-kv-label", {locale.t("Stable ID", "稳定 ID")} }
                            span { class: "studio-id-chip", title: "{sel.id}", "{sel.id}" }
                          }
                          if let Some(fields) = &selected_text_fields {
                            {
                              let orig_primary = fields.primary.clone();
                              let orig_secondary = fields.secondary.clone().unwrap_or_default();
                              let primary_modified = entity_label_draft().trim() != orig_primary.as_str();
                              let secondary_modified = fields.secondary_label_title.is_some()
                                && entity_subtitle_draft().trim() != orig_secondary.as_str();
                              let rename_dirty = primary_modified || secondary_modified;
                              let primary_title = i18n::entity_field_title(locale, fields.primary_label_title);
                              let primary_placeholder = if fields.allow_empty_primary {
                                locale.t("Optional label (empty to clear)", "可选标签（留空清除）").to_owned()
                              } else if locale.is_zh() {
                                format!("输入{primary_title}…")
                              } else {
                                format!("Enter {}...", fields.primary_label_title.to_lowercase())
                              };
                              let orig_p_esc = orig_primary.clone();
                              let orig_s_esc = orig_secondary.clone();
                              let orig_p_esc2 = orig_primary.clone();
                              let orig_s_esc2 = orig_secondary.clone();
                              rsx! {
                                div {
                                  class: "studio-rename-box",
                                  div {
                                    class: "studio-field-row",
                                    label {
                                      class: "studio-kv-label",
                                      r#for: "studio-entity-label-input",
                                      "{primary_title}"
                                    }
                                    if rename_dirty {
                                      Button {
                                        variant: ButtonVariant::Primary,
                                        size: ButtonSize::Xs,
                                        "data-testid": "btn-apply-entity-rename",
                                        onclick: move |_| ctx.do_commit_entity_rename(),
                                        {locale.t("Apply", "应用")}
                                      }
                                    }
                                  }
                                  Input {
                                    id: "studio-entity-label-input",
                                    "data-testid": "studio-entity-label-input",
                                    value: entity_label_draft(),
                                    placeholder: primary_placeholder,
                                    size: InputSize::Sm,
                                    "aria-label": "{primary_title}",
                                    on_value_change: move |v: String| entity_label_draft.set(v),
                                    oncompositionstart: move |_| ime_composing.set(true),
                                    oncompositionend: move |_| ime_composing.set(false),
                                    onblur: move |_| ctx.do_commit_entity_rename(),
                                    onkeydown: move |e: KeyboardEvent| {
                                      if e.key() == Key::Enter && !ime_composing() {
                                        e.prevent_default();
                                        e.stop_propagation();
                                        ctx.do_commit_entity_rename();
                                        return;
                                      }
                                      if e.key() == Key::Escape {
                                        e.prevent_default();
                                        e.stop_propagation();
                                        entity_label_draft.set(orig_p_esc.clone());
                                        entity_subtitle_draft.set(orig_s_esc.clone());
                                        return;
                                      }
                                      stop_text_input_shortcut_bubble(&e);
                                    },
                                  }
                                  if let Some(sub_title_raw) = fields.secondary_label_title {
                                    {
                                      let sub_title = i18n::entity_field_title(locale, sub_title_raw);
                                      let sub_ph = if locale.is_zh() {
                                        format!("可选{sub_title}…")
                                      } else {
                                        format!("Optional {}...", sub_title_raw.to_lowercase())
                                      };
                                      rsx! {
                                        label {
                                          class: "studio-kv-label",
                                          r#for: "studio-entity-subtitle-input",
                                          "{sub_title}"
                                        }
                                        Input {
                                          id: "studio-entity-subtitle-input",
                                          "data-testid": "studio-entity-subtitle-input",
                                          value: entity_subtitle_draft(),
                                          placeholder: sub_ph,
                                          size: InputSize::Sm,
                                          "aria-label": "{sub_title}",
                                          on_value_change: move |v: String| entity_subtitle_draft.set(v),
                                          oncompositionstart: move |_| ime_composing.set(true),
                                          oncompositionend: move |_| ime_composing.set(false),
                                          onblur: move |_| ctx.do_commit_entity_rename(),
                                          onkeydown: move |e: KeyboardEvent| {
                                            if e.key() == Key::Enter && !ime_composing() {
                                              e.prevent_default();
                                              e.stop_propagation();
                                              ctx.do_commit_entity_rename();
                                              return;
                                            }
                                            if e.key() == Key::Escape {
                                              e.prevent_default();
                                              e.stop_propagation();
                                              entity_label_draft.set(orig_p_esc2.clone());
                                              entity_subtitle_draft.set(orig_s_esc2.clone());
                                              return;
                                            }
                                            stop_text_input_shortcut_bubble(&e);
                                          },
                                        }
                                      }
                                    }
                                  }
                                  span {
                                    class: "studio-rename-hint",
                                    {locale.t(
                                      "Enter or blur to apply · Esc to revert · Double-click on canvas to rename (ID & overrides stay intact).",
                                      "回车或失焦生效 · Esc 还原 · 画布双击亦可重命名（稳定 ID 与覆写保持不变）。",
                                    )}
                                  }
                                }
                              }
                            }
                          }
                          if let Some(rect) = selected_bounds {
                            div {
                              class: "studio-field-grid",
                              div {
                                class: "studio-kv",
                                span { class: "studio-kv-label", {locale.t("Position", "位置")} }
                                span { class: "studio-kv-val", "{rect.x:.0}, {rect.y:.0}" }
                              }
                              div {
                                class: "studio-kv",
                                span { class: "studio-kv-label", {locale.t("Size", "尺寸")} }
                                span { class: "studio-kv-val", "{rect.w:.0} × {rect.h:.0}" }
                              }
                            }
                          }

              if sel.kind == EntityKind::Node {
                NodeInspectorSection {}
              } else if sel.kind == EntityKind::Edge {
                EdgeInspectorSection {}
              }
            }
          }
        } else {
          div {
            class: "studio-empty-card",
            span { class: "font-medium text-foreground", {locale.t("No Selection", "未选中图元")} }
            span {
              {locale.t(
                "Click any node, edge, or group on the canvas or outline to inspect, rename, recolor, or fine-tune layout.",
                "在画布或大纲树中点击任意节点、连线或分组，即可重命名、配色、调整连线样式或微调坐标。",
              )}
            }
          }
        }
      }
    }
  }
}
