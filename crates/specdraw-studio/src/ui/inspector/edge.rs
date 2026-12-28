//! Selected Edge Inspector section (line style, markers, colors, flow, corridors, waypoints, reconnect).

use dioxus::prelude::*;
use dioxus_shadcn::{
  Button, ButtonSize, ButtonVariant, ColorPicker, ColorPickerSize, ColorSwatch, Input, InputSize,
  NativeSelect, NativeSelectOption, NativeSelectSize, NumberInput, NumberInputSize, Switch,
  SwitchSize,
};
use specdraw_core::ir::{
  Cardinality, ClassRelationKind, Corridor, DiagramKind, EdgeKind, EdgeLineStyle, EdgeMarker,
  MessageKind, Side, Tone,
};
use specdraw_core::theme::ResolvedTheme;

use crate::i18n;
use crate::state::{EdgeSemantics, EntityKind, NoticeLevel};
use crate::ui::StudioCtx;
use crate::ui::widgets::*;

#[component]
pub(super) fn EdgeInspectorSection() -> Element {
  let ctx = use_context::<StudioCtx>();
  let mut workspace = ctx.workspace;
  let mut ime_composing = ctx.ime_composing;
  let mut edge_from_card_draft = ctx.edge_from_card_draft;
  let mut edge_to_card_draft = ctx.edge_to_card_draft;
  let mut edge_state_action_draft = ctx.edge_state_action_draft;
  let mut show_more_start_markers = ctx.show_more_start_markers;
  let mut show_more_end_markers = ctx.show_more_end_markers;
  let locale = ctx.locale();
  let ws_read = ctx.workspace.read();
  let Some(sel) = ws_read
    .selected
    .clone()
    .filter(|s| s.kind == EntityKind::Edge)
  else {
    return rsx! {};
  };
  let sel_id = sel.id.clone();
  let sel_id_focus = sel_id.clone();
  let doc_kind_enum = ws_read.doc.kind();
  let resolved_doc_theme = ResolvedTheme::resolve(&ws_read.doc.theme);
  let can_delete_selected = ws_read.can_delete_entity(&sel);
  let edge_ov = ws_read
    .doc
    .overrides
    .edges
    .get(&sel.id)
    .cloned()
    .unwrap_or_default();
  let selected_edge_semantics = ws_read.edge_semantics(&sel.id);
  let selected_edge_visual = ws_read.edge_visual_style(&sel.id);
  drop(ws_read);

  let id_from = sel_id.clone();
  let id_to = sel_id.clone();
  let id_cor = sel_id.clone();
  let id_ldx_change = sel_id.clone();
  let id_ldx_commit = sel_id.clone();
  let id_ldy_change = sel_id.clone();
  let id_ldy_commit = sel_id.clone();
  let id_rst = sel_id.clone();
  let ov_from = edge_ov.clone();
  let ov_to = edge_ov.clone();
  let ov_cor = edge_ov.clone();
  let sem_snapshot = selected_edge_semantics.clone();
  let vis_snapshot = selected_edge_visual.clone();
  let is_seq_edge = doc_kind_enum == DiagramKind::Sequence;
  let edge_ov = &edge_ov;
  let sel = &sel;

  rsx! {
                                if let Some(sem) = sem_snapshot {
                                  div {
                                    class: "studio-section-card",
                                    "data-testid": "edge-semantics-card",
                                    if let Some(vis) = vis_snapshot {
                                      {
                                        let from_display = strip_display_backticks(&vis.from_label);
                                        let to_display = strip_display_backticks(&vis.to_label);
                                        let id_swap = sel_id.clone();
                                        let can_swap = vis.start_marker != vis.end_marker;
                                        let (primary_markers, extra_markers): (&[EdgeMarker], &[EdgeMarker]) =
                                          match doc_kind_enum {
                                            DiagramKind::Er => (&EdgeMarker::ER_PRIMARY, &EdgeMarker::ER_EXTRA),
                                            DiagramKind::Class => (&EdgeMarker::UML, &[]),
                                            DiagramKind::Sequence => {
                                              (&EdgeMarker::SEQUENCE_PRIMARY, &EdgeMarker::SEQUENCE_EXTRA)
                                            }
                                            _ => (&EdgeMarker::GENERAL, &[]),
                                          };
                                        let start_in_extra = extra_markers.contains(&vis.start_marker);
                                        let end_in_extra = extra_markers.contains(&vis.end_marker);
                                        let show_start_extra =
                                          !extra_markers.is_empty() && (show_more_start_markers() || start_in_extra);
                                        let show_end_extra =
                                          !extra_markers.is_empty() && (show_more_end_markers() || end_in_extra);
                                        let primary_grid_class = if primary_markers.len() == 5 {
                                          "studio-marker-grid is-er-5"
                                        } else {
                                          "studio-marker-grid"
                                        };
                                        rsx! {
                                          div {
                                            class: "studio-connector-preview",
                                            "data-testid": "edge-visual-preview",
                                            div {
                                              class: "studio-connector-endpoints",
                                              span {
                                                class: "studio-section-title",
                                                {locale.t("Connector Preview", "连线预览")}
                                              }
                                              span {
                                                class: "studio-connector-badge",
                                                "data-testid": "edge-visual-badge",
                                                "{i18n::localize_edge_visual_badge(locale, &vis.semantic_badge)}"
                                              }
                                            }
                                            div {
                                              class: "studio-connector-ends-bar",
                                              div {
                                                class: "studio-connector-end-chip",
                                                title: format!("{}{from_display}", locale.t("Start (From): ", "起点：")),
                                                span { class: "studio-connector-dir-tag", {locale.t("Start", "起点")} }
                                                span { class: "studio-connector-node-name", "{from_display}" }
                                              }
                                              div {
                                                class: "studio-connector-end-chip is-end",
                                                title: format!("{}{to_display}", locale.t("End (To): ", "终点：")),
                                                span { class: "studio-connector-node-name", "{to_display}" }
                                                span { class: "studio-connector-dir-tag", {locale.t("End", "终点")} }
                                              }
                                            }
                                            div {
                                              class: "studio-connector-stage",
                                              div {
                                                class: "studio-connector-svg-box",
                                                EdgeConnectorMiniSvg {
                                                  line_style: vis.line_style,
                                                  start: vis.start_marker,
                                                  end: vis.end_marker,
                                                  wide: true,
                                                }
                                              }
                                              button {
                                                r#type: "button",
                                                class: "studio-swap-btn",
                                                disabled: !can_swap,
                                                title: locale.t(
                                                  "Swap Start and End arrows (keeps From/To unchanged)",
                                                  "互换开始与结束箭头（保持起止节点不变）",
                                                ),
                                                "aria-label": locale.t("Swap start and end arrows", "互换开始与结束箭头"),
                                                "data-testid": "btn-swap-edge-markers",
                                                onclick: move |_| {
                                                  if workspace
                                                    .write()
                                                    .swap_edge_markers(&id_swap)
                                                    .unwrap_or(false)
                                                  {
                                                    ctx.sync_peers_to_js(&workspace.read());
                                                  }
                                                },
                                                "⇄"
                                              }
                                            }
                                          }

                                          div {
                                            class: "studio-connector-group",
                                            div {
                                              class: "studio-connector-group-head",
                                              div {
                                                class: "studio-connector-group-lead",
                                                span { class: "studio-step-pill", "aria-hidden": "true", "1" }
                                                span { class: "studio-connector-group-title", {locale.t("Line Style", "线型")} }
                                              }
                                              span {
                                                class: "studio-connector-value-pill",
                                                "{i18n::edge_line_style_label(locale, vis.line_style)}"
                                              }
                                            }
                                            div {
                                              class: "studio-line-style-grid",
                                              role: "group",
                                              "aria-label": locale.t("Connector line style", "连线线型"),
                                              "data-testid": "edge-line-style-grid",
                                              for ls in EdgeLineStyle::ALL {
                                                {
                                                  let id_ls = sel_id.clone();
                                                  let active = vis.line_style == ls;
                                                  let ls_lbl = i18n::edge_line_style_label(locale, ls);
                                                  rsx! {
                                                    button {
                                                      key: "ls-{ls.as_str()}",
                                                      r#type: "button",
                                                      class: if active {
                                                        "studio-line-style-btn is-active"
                                                      } else {
                                                        "studio-line-style-btn"
                                                      },
                                                      "aria-pressed": active.to_string(),
                                                      "data-testid": "edge-line-style-{ls.as_str()}",
                                                      title: "{ls_lbl}",
                                                      onclick: move |_| {
                                                        if workspace
                                                          .write()
                                                          .set_edge_line_style(&id_ls, ls)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      EdgeLineStyleIcon { style: ls }
                                                      span { "{ls_lbl}" }
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                          }

                                          div {
                                            class: "studio-connector-group",
                                            div {
                                              class: "studio-connector-group-head",
                                              div {
                                                class: "studio-connector-group-lead",
                                                span { class: "studio-step-pill", "aria-hidden": "true", "2" }
                                                span { class: "studio-connector-group-title", {locale.t("Start Arrow", "开始箭头")} }
                                                span { class: "studio-connector-dir-tag", {locale.t("← From", "← 起点")} }
                                              }
                                              span {
                                                class: "studio-connector-value-pill",
                                                title: format!("{}{}", locale.t("Start arrow: ", "开始箭头："), i18n::edge_marker_label(locale, vis.start_marker)),
                                                "{i18n::edge_marker_label(locale, vis.start_marker)}"
                                              }
                                            }
                                            div {
                                              class: "studio-connector-group-sub",
                                              span {
                                                class: "studio-connector-hint",
                                                title: format!("{}{from_display}", locale.t("Endpoint at source: ", "起点侧节点：")),
                                                {format!("{}{from_display}", locale.t("At start: ", "起点侧："))}
                                              }
                                              if !extra_markers.is_empty() {
                                                button {
                                                  r#type: "button",
                                                  class: "studio-marker-more-btn",
                                                  "data-testid": "btn-toggle-more-start-markers",
                                                  onclick: move |_| {
                                                    show_more_start_markers.set(!show_more_start_markers());
                                                  },
                                                  if show_start_extra {
                                                    {locale.t("Less", "收起")}
                                                  } else {
                                                    {locale.t("+ Arrows", "+ 更多箭头")}
                                                  }
                                                }
                                              }
                                            }
                                            div {
                                              class: "{primary_grid_class}",
                                              role: "group",
                                              "aria-label": locale.t("Start endpoint arrow", "开始端头箭头"),
                                              "data-testid": "edge-start-marker-grid",
                                              for mk in primary_markers.iter().copied() {
                                                {
                                                  let id_sm = sel_id.clone();
                                                  let active = vis.start_marker == mk;
                                                  rsx! {
                                                    button {
                                                      key: "sm-{mk.as_str()}",
                                                      r#type: "button",
                                                      class: if active {
                                                        "studio-marker-btn is-active"
                                                      } else {
                                                        "studio-marker-btn"
                                                      },
                                                      "aria-pressed": active.to_string(),
                                                      "data-testid": "edge-start-marker-{mk.as_str()}",
                                                      title: format!("{}{}", locale.t("Start: ", "起点："), i18n::edge_marker_label(locale, mk)),
                                                      onclick: move |_| {
                                                        if workspace
                                                          .write()
                                                          .set_edge_start_marker(&id_sm, mk)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      EdgeMarkerEndpointSvg { marker: mk, at_start: true }
                                                      span { class: "studio-marker-btn-label", "{i18n::edge_marker_short_label(locale, mk)}" }
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                            if show_start_extra {
                                              div {
                                                class: "studio-marker-grid",
                                                role: "group",
                                                "aria-label": locale.t("More start endpoint arrows", "更多开始端头箭头"),
                                                for mk in extra_markers.iter().copied() {
                                                  {
                                                    let id_sm = sel_id.clone();
                                                    let active = vis.start_marker == mk;
                                                    rsx! {
                                                      button {
                                                        key: "sm-ex-{mk.as_str()}",
                                                        r#type: "button",
                                                        class: if active {
                                                          "studio-marker-btn is-active"
                                                        } else {
                                                          "studio-marker-btn"
                                                        },
                                                        "aria-pressed": active.to_string(),
                                                        "data-testid": "edge-start-marker-{mk.as_str()}",
                                                        title: format!("{}{}", locale.t("Start: ", "起点："), i18n::edge_marker_label(locale, mk)),
                                                        onclick: move |_| {
                                                          if workspace
                                                            .write()
                                                            .set_edge_start_marker(&id_sm, mk)
                                                            .unwrap_or(false)
                                                          {
                                                            ctx.sync_peers_to_js(&workspace.read());
                                                          }
                                                        },
                                                        EdgeMarkerEndpointSvg { marker: mk, at_start: true }
                                                        span { class: "studio-marker-btn-label", "{i18n::edge_marker_short_label(locale, mk)}" }
                                                      }
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                          }

                                          div {
                                            class: "studio-connector-group",
                                            div {
                                              class: "studio-connector-group-head",
                                              div {
                                                class: "studio-connector-group-lead",
                                                span { class: "studio-step-pill", "aria-hidden": "true", "3" }
                                                span { class: "studio-connector-group-title", {locale.t("End Arrow", "结束箭头")} }
                                                span { class: "studio-connector-dir-tag", {locale.t("To →", "终点 →")} }
                                              }
                                              span {
                                                class: "studio-connector-value-pill",
                                                title: format!("{}{}", locale.t("End arrow: ", "结束箭头："), i18n::edge_marker_label(locale, vis.end_marker)),
                                                "{i18n::edge_marker_label(locale, vis.end_marker)}"
                                              }
                                            }
                                            div {
                                              class: "studio-connector-group-sub",
                                              span {
                                                class: "studio-connector-hint",
                                                title: format!("{}{to_display}", locale.t("Endpoint at target: ", "终点侧节点：")),
                                                {format!("{}{to_display}", locale.t("At end: ", "终点侧："))}
                                              }
                                              if !extra_markers.is_empty() {
                                                button {
                                                  r#type: "button",
                                                  class: "studio-marker-more-btn",
                                                  "data-testid": "btn-toggle-more-end-markers",
                                                  onclick: move |_| {
                                                    show_more_end_markers.set(!show_more_end_markers());
                                                  },
                                                  if show_end_extra {
                                                    {locale.t("Less", "收起")}
                                                  } else {
                                                    {locale.t("+ Arrows", "+ 更多箭头")}
                                                  }
                                                }
                                              }
                                            }
                                            div {
                                              class: "{primary_grid_class}",
                                              role: "group",
                                              "aria-label": locale.t("End endpoint arrow", "结束端头箭头"),
                                              "data-testid": "edge-end-marker-grid",
                                              for mk in primary_markers.iter().copied() {
                                                {
                                                  let id_em = sel_id.clone();
                                                  let active = vis.end_marker == mk;
                                                  rsx! {
                                                    button {
                                                      key: "em-{mk.as_str()}",
                                                      r#type: "button",
                                                      class: if active {
                                                        "studio-marker-btn is-active"
                                                      } else {
                                                        "studio-marker-btn"
                                                      },
                                                      "aria-pressed": active.to_string(),
                                                      "data-testid": "edge-end-marker-{mk.as_str()}",
                                                      title: format!("{}{}", locale.t("End: ", "终点："), i18n::edge_marker_label(locale, mk)),
                                                      onclick: move |_| {
                                                        if workspace
                                                          .write()
                                                          .set_edge_end_marker(&id_em, mk)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      EdgeMarkerEndpointSvg { marker: mk, at_start: false }
                                                      span { class: "studio-marker-btn-label", "{i18n::edge_marker_short_label(locale, mk)}" }
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                            if show_end_extra {
                                              div {
                                                class: "studio-marker-grid",
                                                role: "group",
                                                "aria-label": locale.t("More end endpoint arrows", "更多结束端头箭头"),
                                                for mk in extra_markers.iter().copied() {
                                                  {
                                                    let id_em = sel_id.clone();
                                                    let active = vis.end_marker == mk;
                                                    rsx! {
                                                      button {
                                                        key: "em-ex-{mk.as_str()}",
                                                        r#type: "button",
                                                        class: if active {
                                                          "studio-marker-btn is-active"
                                                        } else {
                                                          "studio-marker-btn"
                                                        },
                                                        "aria-pressed": active.to_string(),
                                                        "data-testid": "edge-end-marker-{mk.as_str()}",
                                                        title: format!("{}{}", locale.t("End: ", "终点："), i18n::edge_marker_label(locale, mk)),
                                                        onclick: move |_| {
                                                          if workspace
                                                            .write()
                                                            .set_edge_end_marker(&id_em, mk)
                                                            .unwrap_or(false)
                                                          {
                                                            ctx.sync_peers_to_js(&workspace.read());
                                                          }
                                                        },
                                                        EdgeMarkerEndpointSvg { marker: mk, at_start: false }
                                                        span { class: "studio-marker-btn-label", "{i18n::edge_marker_short_label(locale, mk)}" }
                                                      }
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                          }
                                        }
                                      }
                                    }
                                    match sem {
                                      EdgeSemantics::Class { kind, from_cardinality, to_cardinality } => {
                                        let id_fc_blur = sel_id.clone();
                                        let id_fc_enter = sel_id.clone();
                                        let id_tc_blur = sel_id.clone();
                                        let id_tc_enter = sel_id.clone();
                                        let orig_fc = from_cardinality.unwrap_or_default();
                                        let orig_tc = to_cardinality.unwrap_or_default();
                                        let orig_fc_esc = orig_fc.clone();
                                        let orig_tc_esc = orig_tc.clone();
                                        let orig_fc_esc2 = orig_fc.clone();
                                        let orig_tc_esc2 = orig_tc.clone();
                                        let class_mult_presets = [
                                          ("1:1", Some("1"), Some("1")),
                                          ("1:0..1", Some("1"), Some("0..1")),
                                          ("1:1..*", Some("1"), Some("1..*")),
                                          ("1:0..*", Some("1"), Some("0..*")),
                                          ("*:*", Some("*"), Some("*")),
                                          (locale.t("Clear", "清除"), None, None),
                                        ];
                                        let has_ov = selected_edge_visual
                                          .as_ref()
                                          .is_some_and(|v| v.has_visual_override);
                                        rsx! {
                                          div {
                                            class: "studio-connector-group",
                                            div {
                                              class: "studio-connector-group-head",
                                              span { class: "studio-connector-group-title", {locale.t("UML Quick Presets", "UML 常用关系预设")} }
                                              span { class: "studio-connector-hint", {locale.t("1-click style", "一键套用")} }
                                            }
                                            div {
                                              class: "studio-edge-type-grid",
                                              role: "group",
                                              "aria-label": locale.t("UML class relationship presets", "UML 类关系预设"),
                                              for rk in ClassRelationKind::ALL {
                                                {
                                                  let id_k = sel_id.clone();
                                                  let active = kind == rk && !has_ov;
                                                  let (pls, pstart, pend) = class_preset_visual_tuple(rk);
                                                  let rlabel = i18n::class_relation_label(locale, rk);
                                                  rsx! {
                                                    button {
                                                      key: "cls-rel-{rk.as_str()}",
                                                      r#type: "button",
                                                      class: if active {
                                                        "studio-edge-type-chip is-active"
                                                      } else {
                                                        "studio-edge-type-chip"
                                                      },
                                                      "aria-pressed": active.to_string(),
                                                      "data-testid": "edge-class-kind-{rk.as_str()}",
                                                      title: "{rlabel}",
                                                      onclick: move |_| {
                                                        if workspace
                                                          .write()
                                                          .set_class_relation_kind(&id_k, rk)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      EdgeConnectorMiniSvg {
                                                        line_style: pls,
                                                        start: pstart,
                                                        end: pend,
                                                        wide: false,
                                                      }
                                                      span { class: "truncate", "{rlabel}" }
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                          }
                                          div {
                                            class: "studio-connector-group",
                                            div { class: "studio-connector-group-title", {locale.t("Multiplicity", "多重性")} }
                                            div {
                                              class: "studio-preset-strip",
                                              for (plabel, pfrom, pto) in class_mult_presets {
                                                {
                                                  let id_p = sel_id.clone();
                                                  let active = pfrom.is_some()
                                                    && orig_fc.as_str() == pfrom.unwrap_or("")
                                                    && orig_tc.as_str() == pto.unwrap_or("");
                                                  rsx! {
                                                    button {
                                                      key: "cls-mult-{plabel}",
                                                      r#type: "button",
                                                      class: if active {
                                                        "studio-preset-chip is-active"
                                                      } else {
                                                        "studio-preset-chip"
                                                      },
                                                      onclick: move |_| {
                                                        if workspace
                                                          .write()
                                                          .set_class_relation_cardinalities(&id_p, pfrom, pto)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      "{plabel}"
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                            div {
                                              class: "studio-field-grid",
                                              div {
                                                label { class: "studio-kv-label", {locale.t("From Mult.", "起点多重性")} }
                                                Input {
                                                  value: edge_from_card_draft(),
                                                  placeholder: locale.t("e.g. 1", "如 1").to_owned(),
                                                  size: InputSize::Sm,
                                                  "aria-label": locale.t("From multiplicity", "起点多重性"),
                                                  "data-testid": "class-from-card-input",
                                                  on_value_change: move |v| edge_from_card_draft.set(v),
                                                  oncompositionstart: move |_| ime_composing.set(true),
                                                  oncompositionend: move |_| ime_composing.set(false),
                                                  onblur: move |_| ctx.do_commit_class_cards(id_fc_blur.clone()),
                                                  onkeydown: move |e: KeyboardEvent| {
                                                    if e.key() == Key::Enter && !ime_composing() {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      ctx.do_commit_class_cards(id_fc_enter.clone());
                                                      return;
                                                    }
                                                    if e.key() == Key::Escape {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      edge_from_card_draft.set(orig_fc_esc.clone());
                                                      edge_to_card_draft.set(orig_tc_esc.clone());
                                                      return;
                                                    }
                                                    stop_text_input_shortcut_bubble(&e);
                                                  },
                                                }
                                              }
                                              div {
                                                label { class: "studio-kv-label", {locale.t("To Mult.", "终点多重性")} }
                                                Input {
                                                  value: edge_to_card_draft(),
                                                  placeholder: locale.t("e.g. 0..*", "如 0..*").to_owned(),
                                                  size: InputSize::Sm,
                                                  "aria-label": locale.t("To multiplicity", "终点多重性"),
                                                  "data-testid": "class-to-card-input",
                                                  on_value_change: move |v| edge_to_card_draft.set(v),
                                                  oncompositionstart: move |_| ime_composing.set(true),
                                                  oncompositionend: move |_| ime_composing.set(false),
                                                  onblur: move |_| ctx.do_commit_class_cards(id_tc_blur.clone()),
                                                  onkeydown: move |e: KeyboardEvent| {
                                                    if e.key() == Key::Enter && !ime_composing() {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      ctx.do_commit_class_cards(id_tc_enter.clone());
                                                      return;
                                                    }
                                                    if e.key() == Key::Escape {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      edge_from_card_draft.set(orig_fc_esc2.clone());
                                                      edge_to_card_draft.set(orig_tc_esc2.clone());
                                                      return;
                                                    }
                                                    stop_text_input_shortcut_bubble(&e);
                                                  },
                                                }
                                              }
                                            }
                                          }
                                        }
                                      }
                                      EdgeSemantics::Er { from_card, to_card, identifying } => {
                                        let id_ident = sel_id.clone();
                                        let er_presets = [
                                          ("1:1", Cardinality::One, Cardinality::One),
                                          ("1:0..1", Cardinality::One, Cardinality::ZeroOrOne),
                                          ("1:1..*", Cardinality::One, Cardinality::OneOrMore),
                                          ("1:0..*", Cardinality::One, Cardinality::ZeroOrMore),
                                          ("N:M", Cardinality::ZeroOrMore, Cardinality::ZeroOrMore),
                                        ];
                                        let has_ov = selected_edge_visual
                                          .as_ref()
                                          .is_some_and(|v| v.has_visual_override);
                                        rsx! {
                                          div {
                                            class: "studio-connector-group",
                                            div {
                                              class: "studio-connector-group-head",
                                              span { class: "studio-connector-group-title", {locale.t("ER Cardinality Presets", "ER 基数预设")} }
                                              span { class: "studio-connector-hint", {locale.t("1-click style", "一键套用")} }
                                            }
                                            div {
                                              class: "studio-edge-type-grid",
                                              for (plabel, fc, tc) in er_presets {
                                                {
                                                  let id_p = sel_id.clone();
                                                  let active = from_card == fc && to_card == tc && !has_ov;
                                                  let line_style = if identifying {
                                                    EdgeLineStyle::Solid
                                                  } else {
                                                    EdgeLineStyle::Dashed
                                                  };
                                                  rsx! {
                                                    button {
                                                      key: "er-preset-{plabel}",
                                                      r#type: "button",
                                                      class: if active {
                                                        "studio-edge-type-chip is-active"
                                                      } else {
                                                        "studio-edge-type-chip"
                                                      },
                                                      "aria-pressed": active.to_string(),
                                                      "data-testid": "er-preset-{plabel}",
                                                      onclick: move |_| {
                                                        if workspace
                                                          .write()
                                                          .set_er_relation_cardinalities(&id_p, fc, tc)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      EdgeConnectorMiniSvg {
                                                        line_style,
                                                        start: EdgeMarker::from_cardinality(fc),
                                                        end: EdgeMarker::from_cardinality(tc),
                                                        wide: false,
                                                      }
                                                      span { class: "truncate", "{plabel}" }
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                          }
                                          div {
                                            class: "studio-connector-group",
                                            div {
                                              class: "studio-field-row",
                                              span { class: "text-xs font-medium", {locale.t("Identifying (Solid Line)", "强关联（实线）")} }
                                              Switch {
                                                checked: identifying,
                                                size: SwitchSize::Sm,
                                                "aria-label": locale.t("Identifying solid ER relationship", "ER 强关联实线"),
                                                "data-testid": "er-identifying-switch",
                                                on_checked_change: move |next| {
                                                  if workspace
                                                    .write()
                                                    .set_er_relation_identifying(&id_ident, next)
                                                    .unwrap_or(false)
                                                  {
                                                    ctx.sync_peers_to_js(&workspace.read());
                                                  }
                                                },
                                              }
                                            }
                                          }
                                        }
                                      }
                                      EdgeSemantics::Sequence { kind, activate, deactivate } => {
                                        let id_act = sel_id.clone();
                                        let id_deact = sel_id.clone();
                                        let has_ov = selected_edge_visual
                                          .as_ref()
                                          .is_some_and(|v| v.has_visual_override);
                                        rsx! {
                                          div {
                                            class: "studio-connector-group",
                                            div {
                                              class: "studio-connector-group-head",
                                              span { class: "studio-connector-group-title", {locale.t("Sequence Message Presets", "时序消息类型")} }
                                              span { class: "studio-connector-hint", {locale.t("1-click style", "一键套用")} }
                                            }
                                            div {
                                              class: "studio-edge-type-grid",
                                              role: "group",
                                              "aria-label": locale.t("Sequence message arrow presets", "时序消息箭头预设"),
                                              for mk in MessageKind::ALL {
                                                {
                                                  let id_m = sel_id.clone();
                                                  let active = kind == mk && !has_ov;
                                                  let (pls, pstart, pend) = seq_preset_visual_tuple(mk);
                                                  rsx! {
                                                    button {
                                                      key: "seq-msg-{mk.as_str()}",
                                                      r#type: "button",
                                                      class: if active {
                                                        "studio-edge-type-chip is-active"
                                                      } else {
                                                        "studio-edge-type-chip"
                                                      },
                                                      "aria-pressed": active.to_string(),
                                                      "data-testid": "edge-seq-kind-{mk.as_str()}",
                                                      onclick: move |_| {
                                                        if workspace
                                                          .write()
                                                          .set_seq_message_kind(&id_m, mk)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      EdgeConnectorMiniSvg {
                                                        line_style: pls,
                                                        start: pstart,
                                                        end: pend,
                                                        wide: false,
                                                      }
                                                      span { class: "truncate", "{i18n::message_kind_label(locale, mk)}" }
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                          }
                                          div {
                                            class: "studio-connector-group",
                                            div {
                                              class: "studio-field-row",
                                              span { class: "text-xs font-medium", {locale.t("Activate Target", "激活目标生命线")} }
                                              Switch {
                                                checked: activate,
                                                size: SwitchSize::Sm,
                                                "aria-label": locale.t("Activate target lifeline", "激活目标生命线"),
                                                "data-testid": "seq-activate-switch",
                                                on_checked_change: move |next| {
                                                  if workspace
                                                    .write()
                                                    .set_seq_message_activation(&id_act, next, deactivate)
                                                    .unwrap_or(false)
                                                  {
                                                    ctx.sync_peers_to_js(&workspace.read());
                                                  }
                                                },
                                              }
                                            }
                                            div {
                                              class: "studio-field-row",
                                              span { class: "text-xs font-medium", {locale.t("Deactivate Source", "停用源生命线")} }
                                              Switch {
                                                checked: deactivate,
                                                size: SwitchSize::Sm,
                                                "aria-label": locale.t("Deactivate source lifeline", "停用源生命线"),
                                                "data-testid": "seq-deactivate-switch",
                                                on_checked_change: move |next| {
                                                  if workspace
                                                    .write()
                                                    .set_seq_message_activation(&id_deact, activate, next)
                                                    .unwrap_or(false)
                                                  {
                                                    ctx.sync_peers_to_js(&workspace.read());
                                                  }
                                                },
                                              }
                                            }
                                          }
                                        }
                                      }
                                      EdgeSemantics::Flowchart { kind, bidirectional }
                                      | EdgeSemantics::C4 { kind, bidirectional } => {
                                        let id_bi = sel_id.clone();
                                        let has_ov = selected_edge_visual
                                          .as_ref()
                                          .is_some_and(|v| v.has_visual_override);
                                        rsx! {
                                          div {
                                            class: "studio-connector-group",
                                            div {
                                              class: "studio-connector-group-head",
                                              span { class: "studio-connector-group-title", {locale.t("Semantic Presets", "语义预设")} }
                                              span { class: "studio-connector-hint", {locale.t("1-click style", "一键套用")} }
                                            }
                                            div {
                                              class: "studio-edge-type-grid",
                                              role: "group",
                                              "aria-label": locale.t("Flowchart edge presets", "流程图连线预设"),
                                              for ek in EdgeKind::ALL {
                                                {
                                                  let id_k = sel_id.clone();
                                                  let active = kind == ek && !has_ov;
                                                  let (pls, pstart, pend) = edge_kind_preset_visual_tuple(ek, bidirectional);
                                                  rsx! {
                                                    button {
                                                      key: "flow-ek-{ek.as_str()}",
                                                      r#type: "button",
                                                      class: if active {
                                                        "studio-edge-type-chip is-active"
                                                      } else {
                                                        "studio-edge-type-chip"
                                                      },
                                                      "aria-pressed": active.to_string(),
                                                      "data-testid": "edge-kind-{ek.as_str()}",
                                                      onclick: move |_| {
                                                        if workspace
                                                          .write()
                                                          .set_edge_kind(&id_k, ek)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      EdgeConnectorMiniSvg {
                                                        line_style: pls,
                                                        start: pstart,
                                                        end: pend,
                                                        wide: false,
                                                      }
                                                      span { class: "truncate", "{i18n::edge_kind_label(locale, ek)}" }
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                          }
                                          div {
                                            class: "studio-connector-group",
                                            div {
                                              class: "studio-field-row",
                                              span { class: "text-xs font-medium", {locale.t("Bidirectional", "双向箭头")} }
                                              Switch {
                                                checked: bidirectional,
                                                size: SwitchSize::Sm,
                                                "aria-label": locale.t("Bidirectional arrows", "双向箭头"),
                                                "data-testid": "edge-bidirectional-switch",
                                                on_checked_change: move |next| {
                                                  if workspace
                                                    .write()
                                                    .set_edge_bidirectional(&id_bi, next)
                                                    .unwrap_or(false)
                                                  {
                                                    ctx.sync_peers_to_js(&workspace.read());
                                                  }
                                                },
                                              }
                                            }
                                          }
                                        }
                                      }
                                      EdgeSemantics::Arch { kind, bidirectional, step } => {
                                        let id_bi = sel_id.clone();
                                        let id_step_commit = sel_id.clone();
                                        let id_step_clear = sel_id.clone();
                                        let has_ov = selected_edge_visual
                                          .as_ref()
                                          .is_some_and(|v| v.has_visual_override);
                                        rsx! {
                                          div {
                                            class: "studio-connector-group",
                                            div {
                                              class: "studio-connector-group-head",
                                              span { class: "studio-connector-group-title", {locale.t("Semantic Presets", "语义预设")} }
                                              span { class: "studio-connector-hint", {locale.t("1-click style", "一键套用")} }
                                            }
                                            div {
                                              class: "studio-edge-type-grid",
                                              role: "group",
                                              "aria-label": locale.t("Architecture edge presets", "架构连线预设"),
                                              for ek in EdgeKind::ALL {
                                                {
                                                  let id_k = sel_id.clone();
                                                  let active = kind == ek && !has_ov;
                                                  let (pls, pstart, pend) = edge_kind_preset_visual_tuple(ek, bidirectional);
                                                  rsx! {
                                                    button {
                                                      key: "arch-ek-{ek.as_str()}",
                                                      r#type: "button",
                                                      class: if active {
                                                        "studio-edge-type-chip is-active"
                                                      } else {
                                                        "studio-edge-type-chip"
                                                      },
                                                      "aria-pressed": active.to_string(),
                                                      "data-testid": "edge-kind-{ek.as_str()}",
                                                      onclick: move |_| {
                                                        if workspace
                                                          .write()
                                                          .set_edge_kind(&id_k, ek)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      EdgeConnectorMiniSvg {
                                                        line_style: pls,
                                                        start: pstart,
                                                        end: pend,
                                                        wide: false,
                                                      }
                                                      span { class: "truncate", "{i18n::edge_kind_label(locale, ek)}" }
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                          }
                                          div {
                                            class: "studio-connector-group",
                                            div {
                                              class: "studio-field-row",
                                              span { class: "text-xs font-medium", {locale.t("Bidirectional", "双向箭头")} }
                                              Switch {
                                                checked: bidirectional,
                                                size: SwitchSize::Sm,
                                                "aria-label": locale.t("Bidirectional arrows", "双向箭头"),
                                                "data-testid": "edge-bidirectional-switch",
                                                on_checked_change: move |next| {
                                                  if workspace
                                                    .write()
                                                    .set_edge_bidirectional(&id_bi, next)
                                                    .unwrap_or(false)
                                                  {
                                                    ctx.sync_peers_to_js(&workspace.read());
                                                  }
                                                },
                                              }
                                            }
                                            div {
                                              class: "flex flex-col gap-1.5",
                                              onkeydown: move |e: KeyboardEvent| stop_text_input_shortcut_bubble(&e),
                                              div {
                                                class: "studio-field-row",
                                                span {
                                                  class: "studio-field-label",
                                                  {locale.t("Step Badge (0 = Off, 1–20)", "步骤编号（0=关，1–20）")}
                                                }
                                                if step.is_some() {
                                                  Button {
                                                    variant: ButtonVariant::Ghost,
                                                    size: ButtonSize::Xs,
                                                    onclick: move |_| {
                                                      if workspace
                                                        .write()
                                                        .set_arch_edge_step(&id_step_clear, None)
                                                        .unwrap_or(false)
                                                      {
                                                        ctx.sync_peers_to_js(&workspace.read());
                                                      }
                                                    },
                                                    {locale.t("Clear", "清除")}
                                                  }
                                                }
                                              }
                                              NumberInput {
                                                value: f64::from(step.unwrap_or(0)),
                                                min: Some(0.0),
                                                max: Some(20.0),
                                                step: 1.0,
                                                size: NumberInputSize::Sm,
                                                "aria-label": "Architecture edge step badge",
                                                "data-testid": "arch-edge-step",
                                                on_value_commit: move |v: f64| {
                                                  let rounded = v.round().clamp(0.0, 20.0) as u8;
                                                  let next = (rounded > 0).then_some(rounded);
                                                  if workspace
                                                    .write()
                                                    .set_arch_edge_step(&id_step_commit, next)
                                                    .unwrap_or(false)
                                                  {
                                                    ctx.sync_peers_to_js(&workspace.read());
                                                  }
                                                },
                                              }
                                            }
                                          }
                                        }
                                      }
                                      EdgeSemantics::State { kind, action } => {
                                        let id_act_blur = sel_id.clone();
                                        let id_act_enter = sel_id.clone();
                                        let orig_act = action.unwrap_or_default();
                                        let has_ov = selected_edge_visual
                                          .as_ref()
                                          .is_some_and(|v| v.has_visual_override);
                                        rsx! {
                                          div {
                                            class: "studio-connector-group",
                                            div {
                                              class: "studio-connector-group-head",
                                              span { class: "studio-connector-group-title", {locale.t("Semantic Presets", "语义预设")} }
                                              span { class: "studio-connector-hint", {locale.t("1-click style", "一键套用")} }
                                            }
                                            div {
                                              class: "studio-edge-type-grid",
                                              role: "group",
                                              "aria-label": locale.t("State transition presets", "状态转移预设"),
                                              for ek in EdgeKind::ALL {
                                                {
                                                  let id_k = sel_id.clone();
                                                  let active = kind == ek && !has_ov;
                                                  let (pls, pstart, pend) = edge_kind_preset_visual_tuple(ek, false);
                                                  rsx! {
                                                    button {
                                                      key: "state-ek-{ek.as_str()}",
                                                      r#type: "button",
                                                      class: if active {
                                                        "studio-edge-type-chip is-active"
                                                      } else {
                                                        "studio-edge-type-chip"
                                                      },
                                                      "aria-pressed": active.to_string(),
                                                      "data-testid": "edge-kind-{ek.as_str()}",
                                                      onclick: move |_| {
                                                        if workspace
                                                          .write()
                                                          .set_edge_kind(&id_k, ek)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      EdgeConnectorMiniSvg {
                                                        line_style: pls,
                                                        start: pstart,
                                                        end: pend,
                                                        wide: false,
                                                      }
                                                      span { class: "truncate", "{i18n::edge_kind_label(locale, ek)}" }
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                          }
                                          div {
                                            class: "studio-connector-group",
                                            label { class: "studio-field-label", {locale.t("Action (/ ...)", "转移动作 (/ ...)")} }
                                            Input {
                                              value: edge_state_action_draft(),
                                              placeholder: locale.t("Optional transition action...", "可选转移动作…").to_owned(),
                                              size: InputSize::Sm,
                                              "aria-label": locale.t("State transition action", "状态转移动作"),
                                              "data-testid": "state-transition-action-input",
                                              on_value_change: move |v| edge_state_action_draft.set(v),
                                              oncompositionstart: move |_| ime_composing.set(true),
                                              oncompositionend: move |_| ime_composing.set(false),
                                              onblur: move |_| ctx.do_commit_state_action(id_act_blur.clone()),
                                              onkeydown: move |e: KeyboardEvent| {
                                                if e.key() == Key::Enter && !ime_composing() {
                                                  e.prevent_default();
                                                  e.stop_propagation();
                                                  ctx.do_commit_state_action(id_act_enter.clone());
                                                  return;
                                                }
                                                if e.key() == Key::Escape {
                                                  e.prevent_default();
                                                  e.stop_propagation();
                                                  edge_state_action_draft.set(orig_act.clone());
                                                  return;
                                                }
                                                stop_text_input_shortcut_bubble(&e);
                                              },
                                            }
                                          }
                                        }
                                      }
                                      EdgeSemantics::Mindmap { kind }
                                      | EdgeSemantics::Gantt { kind } => {
                                        let has_ov = selected_edge_visual
                                          .as_ref()
                                          .is_some_and(|v| v.has_visual_override);
                                        rsx! {
                                          div {
                                            class: "studio-connector-group",
                                            div {
                                              class: "studio-connector-group-head",
                                              span { class: "studio-connector-group-title", {locale.t("Semantic Presets", "语义预设")} }
                                              span { class: "studio-connector-hint", {locale.t("1-click style", "一键套用")} }
                                            }
                                            div {
                                              class: "studio-edge-type-grid",
                                              role: "group",
                                              "aria-label": locale.t("Mindmap relation presets", "导图关联预设"),
                                              for ek in EdgeKind::ALL {
                                                {
                                                  let id_k = sel_id.clone();
                                                  let active = kind == ek && !has_ov;
                                                  let (pls, pstart, pend) = edge_kind_preset_visual_tuple(ek, false);
                                                  rsx! {
                                                    button {
                                                      key: "mm-ek-{ek.as_str()}",
                                                      r#type: "button",
                                                      class: if active {
                                                        "studio-edge-type-chip is-active"
                                                      } else {
                                                        "studio-edge-type-chip"
                                                      },
                                                      "aria-pressed": active.to_string(),
                                                      "data-testid": "edge-kind-{ek.as_str()}",
                                                      onclick: move |_| {
                                                        if workspace
                                                          .write()
                                                          .set_edge_kind(&id_k, ek)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      EdgeConnectorMiniSvg {
                                                        line_style: pls,
                                                        start: pstart,
                                                        end: pend,
                                                        wide: false,
                                                      }
                                                      span { class: "truncate", "{i18n::edge_kind_label(locale, ek)}" }
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                          }
                                        }
                                      }
                                    }
                                  }
                                }
                                if !is_seq_edge {
                                  div {
                                    class: "studio-field-grid",
                                    div {
                                      label { class: "studio-kv-label", {locale.t("From Side", "起点端口")} }
                                      NativeSelect {
                                        size: NativeSelectSize::Sm,
                                        "aria-label": locale.t("Edge source port side", "连线起点端口"),
                                        on_value_change: move |v: String| {
                                          let mut updated = ov_from.clone();
                                          updated.from_side = parse_side_opt(&v);
                                          let _ = workspace.write().set_edge_override(&id_from, updated, true);
                                        },
                                        NativeSelectOption { value: "auto".to_owned(), selected: edge_ov.from_side.is_none(), {locale.t("Auto", "自动")} }
                                        NativeSelectOption { value: "top".to_owned(), selected: edge_ov.from_side == Some(Side::Top), "{i18n::side_label(locale, Side::Top)}" }
                                        NativeSelectOption { value: "bottom".to_owned(), selected: edge_ov.from_side == Some(Side::Bottom), "{i18n::side_label(locale, Side::Bottom)}" }
                                        NativeSelectOption { value: "left".to_owned(), selected: edge_ov.from_side == Some(Side::Left), "{i18n::side_label(locale, Side::Left)}" }
                                        NativeSelectOption { value: "right".to_owned(), selected: edge_ov.from_side == Some(Side::Right), "{i18n::side_label(locale, Side::Right)}" }
                                      }
                                    }
                                    div {
                                      label { class: "studio-kv-label", {locale.t("To Side", "终点端口")} }
                                      NativeSelect {
                                        size: NativeSelectSize::Sm,
                                        "aria-label": locale.t("Edge target port side", "连线终点端口"),
                                        on_value_change: move |v: String| {
                                          let mut updated = ov_to.clone();
                                          updated.to_side = parse_side_opt(&v);
                                          let _ = workspace.write().set_edge_override(&id_to, updated, true);
                                        },
                                        NativeSelectOption { value: "auto".to_owned(), selected: edge_ov.to_side.is_none(), {locale.t("Auto", "自动")} }
                                        NativeSelectOption { value: "top".to_owned(), selected: edge_ov.to_side == Some(Side::Top), "{i18n::side_label(locale, Side::Top)}" }
                                        NativeSelectOption { value: "bottom".to_owned(), selected: edge_ov.to_side == Some(Side::Bottom), "{i18n::side_label(locale, Side::Bottom)}" }
                                        NativeSelectOption { value: "left".to_owned(), selected: edge_ov.to_side == Some(Side::Left), "{i18n::side_label(locale, Side::Left)}" }
                                        NativeSelectOption { value: "right".to_owned(), selected: edge_ov.to_side == Some(Side::Right), "{i18n::side_label(locale, Side::Right)}" }
                                      }
                                    }
                                  }
                                  div {
                                    label { class: "studio-kv-label", {locale.t("Outer Corridor", "外走廊路由")} }
                                    NativeSelect {
                                      size: NativeSelectSize::Sm,
                                      "aria-label": locale.t("Edge outer routing corridor", "连线外走廊路由"),
                                      on_value_change: move |v: String| {
                                        let mut updated = ov_cor.clone();
                                        updated.corridor = parse_corridor_opt(&v);
                                        let _ = workspace.write().set_edge_override(&id_cor, updated, true);
                                      },
                                      NativeSelectOption { value: "auto".to_owned(), selected: edge_ov.corridor.is_none(), {locale.t("Auto", "自动")} }
                                      NativeSelectOption { value: "left".to_owned(), selected: edge_ov.corridor == Some(Corridor::Left), "{i18n::corridor_label(locale, Corridor::Left)}" }
                                      NativeSelectOption { value: "right".to_owned(), selected: edge_ov.corridor == Some(Corridor::Right), "{i18n::corridor_label(locale, Corridor::Right)}" }
                                      NativeSelectOption { value: "top".to_owned(), selected: edge_ov.corridor == Some(Corridor::Top), "{i18n::corridor_label(locale, Corridor::Top)}" }
                                      NativeSelectOption { value: "bottom".to_owned(), selected: edge_ov.corridor == Some(Corridor::Bottom), "{i18n::corridor_label(locale, Corridor::Bottom)}" }
                                    }
                                  }
                                }
                                div {
                                  class: "studio-field-grid",
                                  onkeydown: move |e: KeyboardEvent| stop_text_input_shortcut_bubble(&e),
                                  div {
                                    label { class: "studio-kv-label", {locale.t("Label dX", "标签 X 偏移")} }
                                    NumberInput {
                                      value: edge_ov.label_dx,
                                      step: 4.0,
                                      size: NumberInputSize::Sm,
                                      "aria-label": "Edge label offset X",
                                      on_value_change: move |v| {
                                        let mut updated = {
                                          workspace
                                            .read()
                                            .doc
                                            .overrides
                                            .edges
                                            .get(&id_ldx_change)
                                            .cloned()
                                            .unwrap_or_default()
                                        };
                                        updated.label_dx = v;
                                        let _ = workspace.write().preview_edge_override(&id_ldx_change, updated);
                                      },
                                      on_value_commit: move |v| {
                                        let mut updated = {
                                          workspace
                                            .read()
                                            .doc
                                            .overrides
                                            .edges
                                            .get(&id_ldx_commit)
                                            .cloned()
                                            .unwrap_or_default()
                                        };
                                        updated.label_dx = v;
                                        let _ = workspace.write().commit_edge_override(&id_ldx_commit, updated);
                                      },
                                    }
                                  }
                                  div {
                                    label { class: "studio-kv-label", {locale.t("Label dY", "标签 Y 偏移")} }
                                    NumberInput {
                                      value: edge_ov.label_dy,
                                      step: 4.0,
                                      size: NumberInputSize::Sm,
                                      "aria-label": "Edge label offset Y",
                                      on_value_change: move |v| {
                                        let mut updated = {
                                          workspace
                                            .read()
                                            .doc
                                            .overrides
                                            .edges
                                            .get(&id_ldy_change)
                                            .cloned()
                                            .unwrap_or_default()
                                        };
                                        updated.label_dy = v;
                                        let _ = workspace.write().preview_edge_override(&id_ldy_change, updated);
                                      },
                                      on_value_commit: move |v| {
                                        let mut updated = {
                                          workspace
                                            .read()
                                            .doc
                                            .overrides
                                            .edges
                                            .get(&id_ldy_commit)
                                            .cloned()
                                            .unwrap_or_default()
                                        };
                                        updated.label_dy = v;
                                        let _ = workspace.write().commit_edge_override(&id_ldy_commit, updated);
                                      },
                                    }
                                  }
                                }
                                {
                                  let id_anim = sel_id.clone();
                                  let id_color_clear = sel_id.clone();
                                  let id_color_preview = sel_id.clone();
                                  let id_color_commit = sel_id.clone();
                                  let active_edge_tone = edge_ov.tone;
                                  let active_edge_hex = edge_ov.color.clone().unwrap_or_default();
                                  let anim_val = match edge_ov.animated {
                                    Some(true) => "on",
                                    Some(false) => "off",
                                    None => "auto",
                                  };
                                  rsx! {
                                    div {
                                      label { class: "studio-kv-label", {locale.t("Flow Animation", "连线流动动画")} }
                                      NativeSelect {
                                        size: NativeSelectSize::Sm,
                                        "aria-label": locale.t("Edge flow animation", "连线流动动画"),
                                        on_value_change: move |v: String| {
                                          let next = match v.as_str() {
                                            "on" => Some(true),
                                            "off" => Some(false),
                                            _ => None,
                                          };
                                          if workspace.write().set_edge_animated(&id_anim, next).is_ok() {
                                            ctx.sync_peers_to_js(&workspace.read());
                                          }
                                        },
                                        NativeSelectOption { value: "auto".to_owned(), selected: anim_val == "auto", {locale.t("Auto (Diagram Default)", "自动（遵循图表默认）")} }
                                        NativeSelectOption { value: "on".to_owned(), selected: anim_val == "on", {locale.t("Flow On (Animated)", "开启流动")} }
                                        NativeSelectOption { value: "off".to_owned(), selected: anim_val == "off", {locale.t("Static Off", "静止关闭")} }
                                      }
                                    }
                                    div {
                                      class: "studio-field-row",
                                      span { class: "studio-kv-label", {locale.t("Line Color", "线条颜色")} }
                                      if active_edge_tone.is_some() || !active_edge_hex.is_empty() {
                                        Button {
                                          variant: ButtonVariant::Ghost,
                                          size: ButtonSize::Xs,
                                          onclick: move |_| {
                                            if workspace.write().set_edge_tone(&id_color_clear, None).is_ok() {
                                              ctx.sync_peers_to_js(&workspace.read());
                                            }
                                          },
                                          {locale.t("Auto", "自动")}
                                        }
                                      }
                                    }
                                    div {
                                      class: "studio-swatch-grid",
                                      role: "group",
                                      "aria-label": locale.t("Edge color tone", "连线色系"),
                                      for tone in Tone::ALL {
                                        {
                                          let id_t = sel_id.clone();
                                          let dot_color = resolved_doc_theme.tone(tone).accent.clone();
                                          let is_active = active_edge_hex.is_empty() && active_edge_tone == Some(tone);
                                          let tlabel = i18n::tone_label(locale, tone);
                                          rsx! {
                                            ColorSwatch {
                                              key: "edge-tone-{tone.as_str()}",
                                              color: dot_color,
                                              label: Some(tlabel.to_owned()),
                                              selected: is_active,
                                              class: "justify-center px-1.5 py-0.5 gap-1 text-[11px]",
                                              title: format!("{}{tlabel}", locale.t("Set edge color to ", "设置线条色系为：")),
                                              "aria-label": format!("{}{tlabel}", locale.t("Set edge color to ", "设置线条色系为：")),
                                              "data-testid": "edge-tone-{tone.as_str()}",
                                              onclick: move |_| {
                                                let next = if is_active { None } else { Some(tone) };
                                                if workspace.write().set_edge_tone(&id_t, next).is_ok() {
                                                  ctx.sync_peers_to_js(&workspace.read());
                                                }
                                              },
                                            }
                                          }
                                        }
                                      }
                                    }
                                    div {
                                      onkeydown: move |e: KeyboardEvent| stop_text_input_shortcut_bubble(&e),
                                      ColorPicker {
                                        value: active_edge_hex.clone(),
                                        placeholder: locale.t("#2563EB (custom hex)", "#2563EB（自定义色值）").to_owned(),
                                        size: ColorPickerSize::Sm,
                                        allow_empty: true,
                                        picker_label: locale.t("Pick custom edge color", "选取自定义线条颜色").to_owned(),
                                        "aria-label": locale.t("Custom edge hex color", "自定义线条色值"),
                                        "data-testid": "edge-color-picker",
                                        on_value_change: move |val: String| {
                                          let hex_arg = (!val.trim().is_empty()).then_some(val.as_str());
                                          if workspace.write().preview_edge_color(&id_color_preview, hex_arg).is_ok() {
                                            ctx.sync_peers_to_js(&workspace.read());
                                          }
                                        },
                                        on_value_commit: move |val: String| {
                                          let hex_arg = (!val.trim().is_empty()).then_some(val.as_str());
                                          if workspace.write().commit_edge_color(&id_color_commit, hex_arg).is_ok() {
                                            ctx.sync_peers_to_js(&workspace.read());
                                          }
                                        },
                                      }
                                    }
                                  }
                                }
                                if !is_seq_edge {
                                  {
                                    let id_wp_clear = sel_id.clone();
                                    let wp_count = edge_ov.waypoints.len();
                                    rsx! {
                                      div {
                                        class: "studio-kv",
                                        div {
                                          class: "studio-field-row",
                                          span {
                                            class: "studio-kv-label",
                                            {format!("{}{wp_count}", locale.t("Manual Bend Waypoints: ", "手动拐点数："))}
                                          }
                                          if wp_count > 0 {
                                            Button {
                                              variant: ButtonVariant::Ghost,
                                              size: ButtonSize::Xs,
                                              "data-testid": "btn-clear-waypoints",
                                              onclick: move |_| {
                                                if workspace.write().clear_edge_waypoints(&id_wp_clear).unwrap_or(false) {
                                                  ctx.sync_peers_to_js(&workspace.read());
                                                  ctx.push_notice(
                                                    locale.t("Waypoints Cleared", "已清空拐点"),
                                                    if locale.is_zh() {
                                                      format!("已恢复连线 {id_wp_clear} 的自动路由。")
                                                    } else {
                                                      format!("Restored automatic routing for {id_wp_clear}.")
                                                    },
                                                    NoticeLevel::Info,
                                                  );
                                                }
                                              },
                                              {locale.t("Clear", "清空")}
                                            }
                                          }
                                        }
                                        span {
                                          class: "studio-kv-label",
                                          {locale.t(
                                            "Drag any dashed segment midpoint on canvas to bend; double-click a solid handle to delete.",
                                            "在画布拖动虚线中点可新增拐点，双击实心控制点可删除拐点。",
                                          )}
                                        }
                                      }
                                    }
                                  }
                                }
                                {
                                  let id_insert = sel_id.clone();
                                  let id_rev = sel_id.clone();
                                  rsx! {
                                    div {
                                      class: "studio-field-grid",
                                      Button {
                                        variant: ButtonVariant::Outline,
                                        size: ButtonSize::Xs,
                                        "data-testid": "btn-insert-node-on-edge",
                                        onclick: move |_| ctx.do_insert_node_on_edge(id_insert.clone(), None),
                                        {locale.t("+ Insert Node", "+ 插入节点")}
                                      }
                                      Button {
                                        variant: ButtonVariant::Outline,
                                        size: ButtonSize::Xs,
                                        "data-testid": "btn-reverse-edge",
                                        onclick: move |_| ctx.do_reverse_edge(id_rev.clone()),
                                        {locale.t("Reverse ⇄", "反向 ⇄")}
                                      }
                                    }
                                  }
                                }
                                div {
                                  class: "studio-field-grid",
                                  Button {
                                    variant: ButtonVariant::Outline,
                                    size: ButtonSize::Xs,
                                    onclick: move |_| ctx.focus_and_sync(&sel_id_focus),
                                    {locale.t("Focus", "聚焦")}
                                  }
                                  Button {
                                    variant: ButtonVariant::Ghost,
                                    size: ButtonSize::Xs,
                                    onclick: move |_| {
                                      if workspace.write().reset_edge_override(&id_rst).unwrap_or(false) {
                                        ctx.sync_peers_to_js(&workspace.read());
                                        ctx.push_notice(
                                          locale.t("Edge Reset", "已重置连线"),
                                          if locale.is_zh() {
                                            format!("已清除连线 {id_rst} 的视觉覆写。")
                                          } else {
                                            format!("Cleared override for {id_rst}.")
                                          },
                                          NoticeLevel::Info,
                                        );
                                      }
                                    },
                                    {locale.t("Reset Edge", "重置连线")}
                                  }
                                }
                                if can_delete_selected {
                                  {
                                    let del_sel = sel.clone();
                                    rsx! {
                                      Button {
                                        variant: ButtonVariant::Destructive,
                                        size: ButtonSize::Xs,
                                        class: "w-full",
                                        "data-testid": "btn-delete-entity",
                                        onclick: move |_| ctx.do_delete_entity(del_sel.clone()),
                                        {locale.t("Disconnect (Delete Edge)", "断开连线（删除）")}
                                      }
                                    }
                                  }
                                }
  }
}
