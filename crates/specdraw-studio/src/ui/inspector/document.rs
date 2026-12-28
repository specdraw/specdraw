//! Document-level Inspector section (title, kind, direction/axis, auto-layout, metrics).

use dioxus::prelude::*;
use dioxus_shadcn::{Button, ButtonSize, ButtonVariant, Input, InputSize, Switch, SwitchSize};
use specdraw_core::ir::{C4Level, DiagramKind, FlowDirection, GanttTickUnit, MindmapLayout};

use crate::i18n;
use crate::state::{DiagramLayoutConfig, NoticeLevel};
use crate::ui::StudioCtx;
use crate::ui::widgets::*;

#[component]
pub(super) fn DocumentInspectorSection() -> Element {
  let ctx = use_context::<StudioCtx>();
  let mut gantt_today_draft = use_signal(String::new);
  let mut last_synced_gantt_today = use_signal(|| Option::<String>::None);
  let mut workspace = ctx.workspace;
  let mut doc_title_draft = ctx.doc_title_draft;
  let mut ime_composing = ctx.ime_composing;
  let locale = ctx.locale();
  let ws_read = ctx.workspace.read();
  let doc_title = ws_read.doc.meta.title.clone();
  let doc_kind_enum = ws_read.doc.kind();
  let diagram_layout_cfg = ws_read.diagram_layout_config();
  if let DiagramLayoutConfig::Gantt { ref today, .. } = diagram_layout_cfg {
    let cur = today.clone().unwrap_or_default();
    if last_synced_gantt_today.peek().as_deref() != Some(cur.as_str()) {
      gantt_today_draft.set(cur.clone());
      last_synced_gantt_today.set(Some(cur));
    }
  }
  let report = ws_read.effective_report();
  let crossings = report.metrics.crossings.unwrap_or(0);
  let node_count = report.metrics.node_count;
  let edge_count = report.metrics.edge_count;
  let override_node_count = ws_read.doc.overrides.nodes.len();
  let override_edge_count = ws_read.doc.overrides.edges.len();
  drop(ws_read);

  rsx! {
                  div {
                    class: "studio-section",
                    div {
                      class: "studio-field-row",
                      span { class: "studio-section-title", {locale.t("Document", "文档")} }
                      if doc_title_draft().trim() != doc_title.as_str() {
                        Button {
                          variant: ButtonVariant::Primary,
                          size: ButtonSize::Xs,
                          onclick: move |_| ctx.do_commit_doc_title(),
                          {locale.t("Apply", "应用")}
                        }
                      }
                    }
                    div {
                      class: "studio-rename-box",
                      label {
                        class: "studio-kv-label",
                        r#for: "studio-doc-title-input",
                        {locale.t("Diagram Title", "图表标题")}
                      }
                      Input {
                        id: "studio-doc-title-input",
                        "data-testid": "studio-doc-title-input",
                        value: doc_title_draft(),
                        placeholder: locale.t("Diagram title...", "输入图表标题…").to_owned(),
                        size: InputSize::Sm,
                        "aria-label": locale.t("Diagram title", "图表标题"),
                        on_value_change: move |v: String| doc_title_draft.set(v),
                        oncompositionstart: move |_| ime_composing.set(true),
                        oncompositionend: move |_| ime_composing.set(false),
                        onblur: move |_| ctx.do_commit_doc_title(),
                        onkeydown: move |e: KeyboardEvent| {
                          if e.key() == Key::Enter && !ime_composing() {
                            e.prevent_default();
                            e.stop_propagation();
                            ctx.do_commit_doc_title();
                            return;
                          }
                          if e.key() == Key::Escape {
                            e.prevent_default();
                            e.stop_propagation();
                            let current = workspace.read().doc.meta.title.clone();
                            doc_title_draft.set(current);
                            return;
                          }
                          stop_text_input_shortcut_bubble(&e);
                        },
                      }
                    }
                    match diagram_layout_cfg {
                      DiagramLayoutConfig::Direction(cur_dir) => rsx! {
                        div {
                          class: "studio-field-row",
                          "data-testid": "doc-layout-direction",
                          span { class: "studio-kv-label", {locale.t("Layout Direction", "布局方向")} }
                          div {
                            class: "studio-segmented",
                            role: "group",
                            "aria-label": locale.t("Diagram layout direction", "图表布局方向"),
                            for dir in FlowDirection::ALL {
                              button {
                                key: "doc-dir-{dir.as_str()}",
                                r#type: "button",
                                class: if cur_dir == dir {
                                  "studio-segmented-btn is-active"
                                } else {
                                  "studio-segmented-btn"
                                },
                                "aria-pressed": (cur_dir == dir).to_string(),
                                "data-testid": "doc-dir-{dir.as_str()}",
                                title: "{i18n::flow_direction_label(locale, dir)}",
                                onclick: move |_| {
                                  if workspace.write().set_diagram_direction(dir).unwrap_or(false) {
                                    ctx.sync_peers_to_js(&workspace.read());
                                  }
                                },
                                "{dir.short_label()}"
                              }
                            }
                          }
                        }
                      },
                      DiagramLayoutConfig::C4 { level: cur_level, direction: cur_dir } => rsx! {
                        div {
                          class: "studio-field-row",
                          "data-testid": "doc-c4-level",
                          span { class: "studio-kv-label", {locale.t("C4 Level", "C4 抽象层级")} }
                          div {
                            class: "studio-segmented",
                            role: "group",
                            "aria-label": locale.t("C4 abstraction level", "C4 抽象层级"),
                            for lvl in C4Level::ALL {
                              button {
                                key: "doc-c4-{lvl.as_str()}",
                                r#type: "button",
                                class: if cur_level == lvl {
                                  "studio-segmented-btn is-active"
                                } else {
                                  "studio-segmented-btn"
                                },
                                "aria-pressed": (cur_level == lvl).to_string(),
                                "data-testid": "doc-c4-level-{lvl.as_str()}",
                                onclick: move |_| {
                                  if workspace.write().set_c4_level(lvl).unwrap_or(false) {
                                    ctx.sync_peers_to_js(&workspace.read());
                                  }
                                },
                                "{i18n::c4_level_label(locale, lvl)}"
                              }
                            }
                          }
                        }
                        div {
                          class: "studio-field-row",
                          "data-testid": "doc-layout-direction",
                          span { class: "studio-kv-label", {locale.t("Layout Direction", "布局方向")} }
                          div {
                            class: "studio-segmented",
                            role: "group",
                            "aria-label": locale.t("Diagram layout direction", "图表布局方向"),
                            for dir in FlowDirection::ALL {
                              button {
                                key: "doc-dir-{dir.as_str()}",
                                r#type: "button",
                                class: if cur_dir == dir {
                                  "studio-segmented-btn is-active"
                                } else {
                                  "studio-segmented-btn"
                                },
                                "aria-pressed": (cur_dir == dir).to_string(),
                                "data-testid": "doc-dir-{dir.as_str()}",
                                title: "{i18n::flow_direction_label(locale, dir)}",
                                onclick: move |_| {
                                  if workspace.write().set_diagram_direction(dir).unwrap_or(false) {
                                    ctx.sync_peers_to_js(&workspace.read());
                                  }
                                },
                                "{dir.short_label()}"
                              }
                            }
                          }
                        }
                      },
                      DiagramLayoutConfig::Gantt { tick_unit: cur_unit, today: cur_today } => {
                        let orig_today = cur_today.clone().unwrap_or_default();
                        let orig_today_esc = orig_today.clone();
                        rsx! {
                          div {
                            class: "studio-field-row",
                            "data-testid": "doc-gantt-tick-unit",
                            span { class: "studio-kv-label", {locale.t("Time Axis", "时间刻度")} }
                            div {
                              class: "studio-segmented",
                              role: "group",
                              "aria-label": locale.t("Gantt time axis scale", "甘特图时间轴刻度"),
                              for unit in GanttTickUnit::ALL {
                                button {
                                  key: "doc-gantt-{unit.as_str()}",
                                  r#type: "button",
                                  class: if cur_unit == unit {
                                    "studio-segmented-btn is-active"
                                  } else {
                                    "studio-segmented-btn"
                                  },
                                  "aria-pressed": (cur_unit == unit).to_string(),
                                  "data-testid": "doc-gantt-tick-{unit.as_str()}",
                                  onclick: move |_| {
                                    if workspace.write().set_gantt_tick_unit(unit).unwrap_or(false) {
                                      ctx.sync_peers_to_js(&workspace.read());
                                    }
                                  },
                                  "{i18n::gantt_tick_unit_label(locale, unit)}"
                                }
                              }
                            }
                          }
                          div {
                            class: "flex flex-col gap-1",
                            div {
                              class: "flex items-center justify-between gap-2",
                              label { class: "studio-kv-label", {locale.t("Today Baseline (YYYY-MM-DD)", "今日基线 (YYYY-MM-DD)")} }
                              if cur_today.is_some() {
                                button {
                                  r#type: "button",
                                  class: "text-xs text-muted-foreground hover:text-foreground",
                                  "data-testid": "doc-gantt-today-clear",
                                  onclick: move |_| {
                                    if workspace.write().set_gantt_today(None).unwrap_or(false) {
                                      gantt_today_draft.set(String::new());
                                      ctx.sync_peers_to_js(&workspace.read());
                                    }
                                  },
                                  {locale.t("Clear", "清除")}
                                }
                              }
                            }
                            Input {
                              value: gantt_today_draft(),
                              placeholder: "2026-03-18".to_owned(),
                              size: InputSize::Sm,
                              "aria-label": locale.t("Gantt today baseline date", "甘特图今日基线日期"),
                              "data-testid": "doc-gantt-today",
                              on_value_change: move |v| gantt_today_draft.set(v),
                              oncompositionstart: move |_| ime_composing.set(true),
                              oncompositionend: move |_| ime_composing.set(false),
                              onblur: move |_| {
                                let v = gantt_today_draft();
                                let res = workspace
                                  .write()
                                  .set_gantt_today((!v.trim().is_empty()).then_some(v.as_str()));
                                match res {
                                  Ok(true) => ctx.sync_peers_to_js(&workspace.read()),
                                  Ok(false) => {}
                                  Err(err) => ctx.push_notice(
                                    locale.t("Invalid Date", "日期格式无效"),
                                    err,
                                    NoticeLevel::Warning,
                                  ),
                                }
                              },
                              onkeydown: move |e: KeyboardEvent| {
                                if e.key() == Key::Enter && !ime_composing() {
                                  e.prevent_default();
                                  e.stop_propagation();
                                  let v = gantt_today_draft();
                                  let res = workspace
                                    .write()
                                    .set_gantt_today((!v.trim().is_empty()).then_some(v.as_str()));
                                  match res {
                                    Ok(true) => ctx.sync_peers_to_js(&workspace.read()),
                                    Ok(false) => {}
                                    Err(err) => ctx.push_notice(
                                      locale.t("Invalid Date", "日期格式无效"),
                                      err,
                                      NoticeLevel::Warning,
                                    ),
                                  }
                                  return;
                                }
                                if e.key() == Key::Escape {
                                  e.prevent_default();
                                  e.stop_propagation();
                                  gantt_today_draft.set(orig_today_esc.clone());
                                  return;
                                }
                                stop_text_input_shortcut_bubble(&e);
                              },
                            }
                          }
                        }
                      }
                      DiagramLayoutConfig::MindmapLayout(cur_layout) => rsx! {
                        div {
                          class: "studio-field-row",
                          "data-testid": "doc-mindmap-layout",
                          span { class: "studio-kv-label", {locale.t("Tree Layout", "导图布局")} }
                          div {
                            class: "studio-segmented",
                            role: "group",
                            "aria-label": locale.t("Mindmap growth layout", "思维导图展开方向"),
                            for lay in MindmapLayout::ALL {
                              button {
                                key: "doc-mm-{lay.as_str()}",
                                r#type: "button",
                                class: if cur_layout == lay {
                                  "studio-segmented-btn is-active"
                                } else {
                                  "studio-segmented-btn"
                                },
                                "aria-pressed": (cur_layout == lay).to_string(),
                                "data-testid": "doc-mm-layout-{lay.as_str()}",
                                onclick: move |_| {
                                  if workspace.write().set_mindmap_layout(lay).unwrap_or(false) {
                                    ctx.sync_peers_to_js(&workspace.read());
                                  }
                                },
                                "{i18n::mindmap_layout_label(locale, lay)}"
                              }
                            }
                          }
                        }
                      },
                      DiagramLayoutConfig::SequenceAutonumber(auto_on) => rsx! {
                        div {
                          class: "studio-field-row",
                          "data-testid": "doc-seq-autonumber-row",
                          span { class: "text-xs", {locale.t("Autonumber Messages", "消息自动编号")} }
                          Switch {
                            checked: auto_on,
                            size: SwitchSize::Sm,
                            "aria-label": locale.t("Autonumber sequence messages", "时序消息自动编号"),
                            "data-testid": "doc-seq-autonumber",
                            on_checked_change: move |next| {
                              if workspace.write().set_sequence_autonumber(next).unwrap_or(false) {
                                ctx.sync_peers_to_js(&workspace.read());
                              }
                            },
                          }
                        }
                      },
                      DiagramLayoutConfig::ArchFixed => rsx! {},
                    }
                    if doc_kind_enum == DiagramKind::Flowchart {
                      div {
                        class: "studio-section-card",
                        "data-testid": "flowchart-upgrade-arch-card",
                        div {
                          class: "studio-field-row",
                          div {
                            class: "flex flex-1 min-w-0 flex-col gap-1",
                            span { class: "text-xs font-semibold", {locale.t("Layered Architecture", "分层架构图")} }
                            span {
                              class: "text-xs text-muted-foreground",
                              {locale.t(
                                "Upgrade into a 12-column swimlane arch diagram (⌘Z to undo).",
                                "升格为 12 列泳道分层架构图（⌘Z 可撤回）。",
                              )}
                            }
                          }
                          Button {
                            variant: ButtonVariant::Outline,
                            size: ButtonSize::Xs,
                            "data-testid": "btn-convert-flowchart-to-arch",
                            title: locale.t(
                              "Convert this flowchart into a 12-column layered architecture diagram (Undoable with ⌘Z)",
                              "将当前流程图转换为 12 列泳道分层架构图（可用 ⌘Z 撤销）",
                            ),
                            onclick: move |_| ctx.do_convert_flowchart_to_arch(),
                            {locale.t("Upgrade to Arch", "升格为架构图")}
                          }
                        }
                      }
                    }
                    div {
                      class: "studio-field-grid",
                      div {
                        class: "studio-kv",
                        span { class: "studio-kv-label", {locale.t("Nodes", "节点")} }
                        span { class: "studio-kv-val", "{node_count}" }
                      }
                      div {
                        class: "studio-kv",
                        span { class: "studio-kv-label", {locale.t("Edges", "连线")} }
                        span { class: "studio-kv-val", "{edge_count}" }
                      }
                      div {
                        class: "studio-kv",
                        span { class: "studio-kv-label", {locale.t("Crossings", "交叉")} }
                        span { class: "studio-kv-val", "{crossings}" }
                      }
                      div {
                        class: "studio-kv",
                        span { class: "studio-kv-label", {locale.t("Overrides", "覆写")} }
                        span { class: "studio-kv-val", "{override_node_count}N / {override_edge_count}E" }
                      }
                    }
                  }
  }
}
