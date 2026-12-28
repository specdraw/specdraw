//! Multi-selection Inspector section (batch alignment, distribution, tone, reset, delete).

use dioxus::prelude::*;
use dioxus_shadcn::{
  Badge, BadgeSize, BadgeStyle, BadgeVariant, Button, ButtonSize, ButtonVariant, ColorSwatch,
};
use specdraw_core::ir::{DiagramKind, Tone};
use specdraw_core::theme::ResolvedTheme;

use crate::i18n;
use crate::state::{NodeAlignKind, NodeDistributeAxis, NoticeLevel};
use crate::ui::StudioCtx;

#[component]
pub(super) fn MultiSelectInspectorSection() -> Element {
  let ctx = use_context::<StudioCtx>();
  let mut workspace = ctx.workspace;
  let locale = ctx.locale();
  let ws_read = ctx.workspace.read();
  let doc_kind_enum = ws_read.doc.kind();
  let resolved_doc_theme = ResolvedTheme::resolve(&ws_read.doc.theme);
  let multi_selected_ids = ws_read.multi_selected_nodes.clone();
  drop(ws_read);
  if multi_selected_ids.len() < 2 {
    return rsx! {};
  }

  let batch_ids_tone = multi_selected_ids.clone();
  let batch_ids_clear_tone = multi_selected_ids.clone();
  let batch_ids_reset = multi_selected_ids.clone();
  let batch_count = multi_selected_ids.len();
  let can_distribute = batch_count >= 3;
  let is_seq = doc_kind_enum == DiagramKind::Sequence;

  rsx! {
                          div {
                            class: "studio-section-card",
                            "data-testid": "multi-selection-inspector",
                            div {
                              class: "studio-field-row",
                              Badge {
                                variant: BadgeVariant::Secondary,
                                style: BadgeStyle::Soft,
                                size: BadgeSize::Sm,
                                "{i18n::nodes_selected_label(locale, batch_count)}"
                              }
                              Button {
                                variant: ButtonVariant::Ghost,
                                size: ButtonSize::Xs,
                                onclick: move |_| {
                                  workspace.write().set_single_selection(None);
                                  ctx.sync_selection_to_js(None);
                                },
                                {locale.t("Clear", "取消")}
                              }
                            }
                            div { class: "studio-field-label", {locale.t("Align", "对齐")} }
                            div {
                              class: "studio-align-grid",
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                "data-testid": "align-left",
                                onclick: move |_| ctx.do_align_selected(NodeAlignKind::Left),
                                {locale.t("Left", "左对齐")}
                              }
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                "data-testid": "align-center",
                                onclick: move |_| ctx.do_align_selected(NodeAlignKind::CenterX),
                                {locale.t("Center", "水平中")}
                              }
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                "data-testid": "align-right",
                                onclick: move |_| ctx.do_align_selected(NodeAlignKind::Right),
                                {locale.t("Right", "右对齐")}
                              }
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                disabled: is_seq,
                                "data-testid": "align-top",
                                onclick: move |_| ctx.do_align_selected(NodeAlignKind::Top),
                                {locale.t("Top", "顶对齐")}
                              }
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                disabled: is_seq,
                                "data-testid": "align-middle",
                                onclick: move |_| ctx.do_align_selected(NodeAlignKind::MiddleY),
                                {locale.t("Middle", "垂直中")}
                              }
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                disabled: is_seq,
                                "data-testid": "align-bottom",
                                onclick: move |_| ctx.do_align_selected(NodeAlignKind::Bottom),
                                {locale.t("Bottom", "底对齐")}
                              }
                            }
                            div { class: "studio-field-label", {locale.t("Distribute (3+ nodes)", "等距分布（≥ 3 节点）")} }
                            div {
                              class: "studio-actions-grid",
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                disabled: !can_distribute,
                                "data-testid": "distribute-h",
                                onclick: move |_| {
                                  ctx.do_distribute_selected(NodeDistributeAxis::Horizontal);
                                },
                                {locale.t("Distribute H", "水平等距")}
                              }
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                disabled: !can_distribute || is_seq,
                                "data-testid": "distribute-v",
                                onclick: move |_| {
                                  ctx.do_distribute_selected(NodeDistributeAxis::Vertical);
                                },
                                {locale.t("Distribute V", "垂直等距")}
                              }
                            }
                            div {
                              class: "studio-field-row",
                              span { class: "studio-field-label", {locale.t("Batch Color Tone", "批量色系")} }
                              Button {
                                variant: ButtonVariant::Ghost,
                                size: ButtonSize::Xs,
                                onclick: move |_| {
                                  if workspace
                                    .write()
                                    .set_multi_node_tone(&batch_ids_clear_tone, None)
                                    .unwrap_or(false)
                                  {
                                    ctx.sync_peers_to_js(&workspace.read());
                                  }
                                },
                                {locale.t("Reset", "重置")}
                              }
                            }
                            div {
                              class: "studio-tone-grid",
                              for tone in Tone::ALL {
                                {
                                  let ids_for_tone = batch_ids_tone.clone();
                                  let swatch = resolved_doc_theme.tone(tone).accent.clone();
                                  let tlabel = i18n::tone_label(locale, tone);
                                  rsx! {
                                    button {
                                      key: "batch-tone-{tone.as_str()}",
                                      r#type: "button",
                                      class: "studio-tone-swatch",
                                      "data-testid": "batch-tone-{tone.as_str()}",
                                      onclick: move |_| {
                                        if workspace
                                          .write()
                                          .set_multi_node_tone(&ids_for_tone, Some(tone))
                                          .unwrap_or(false)
                                        {
                                          ctx.sync_peers_to_js(&workspace.read());
                                        }
                                      },
                                      ColorSwatch { color: swatch, label: tlabel.to_owned() }
                                      span { "{tlabel}" }
                                    }
                                  }
                                }
                              }
                            }
                            div {
                              class: "studio-actions-grid",
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                onclick: move |_| {
                                  if workspace
                                    .write()
                                    .reset_multi_node_overrides(&batch_ids_reset)
                                    .unwrap_or(false)
                                  {
                                    ctx.sync_peers_to_js(&workspace.read());
                                    ctx.push_notice(
                                      locale.t("Overrides Reset", "已重置覆写"),
                                      if locale.is_zh() {
                                        format!("已清空 {batch_count} 个节点的视觉覆写。")
                                      } else {
                                        format!("Cleared overrides on {batch_count} nodes.")
                                      },
                                      NoticeLevel::Info,
                                    );
                                  }
                                },
                                {locale.t("Reset Overrides", "重置覆写")}
                              }
                              Button {
                                variant: ButtonVariant::Destructive,
                                size: ButtonSize::Xs,
                                "data-testid": "batch-delete-btn",
                                onclick: move |_| ctx.do_delete_multi_selected(),
                                {format!("{} ({batch_count})", locale.t("Delete", "删除"))}
                              }
                            }
                          }
  }
}
