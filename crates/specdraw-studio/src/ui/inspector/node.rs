//! Selected Node Inspector section (semantics across 9 kinds, icons, tone, overrides, quick-connect).

use dioxus::prelude::*;
use dioxus_shadcn::{
  Button, ButtonSize, ButtonVariant, ColorSwatch, Input, InputSize, NativeSelect,
  NativeSelectOption, NativeSelectSize, NumberInput, NumberInputSize, Switch, SwitchSize,
};
use specdraw_core::ir::{
  ArchShape, C4ElementKind, ClassMember, ClassStereotype, DiagramKind, ErColumn, ErKeyKind,
  FlowShape, GanttTaskStatus, MindmapSide, ParticipantKind, StateKind, Tone,
};
use specdraw_core::theme::ResolvedTheme;

use crate::i18n;
use crate::state::{ClassMemberSlot, EntityKind, EntitySelection, NodeSemantics, NoticeLevel};
use crate::ui::StudioCtx;
use crate::ui::widgets::*;

#[component]
pub(super) fn NodeInspectorSection() -> Element {
  let ctx = use_context::<StudioCtx>();
  let mut workspace = ctx.workspace;
  let mut ime_composing = ctx.ime_composing;
  let mut connect_target = ctx.connect_target;
  let mut connect_label = ctx.connect_label;
  let mut connect_style = ctx.connect_style;
  let mut node_state_entry_draft = ctx.node_state_entry_draft;
  let mut node_state_exit_draft = ctx.node_state_exit_draft;
  let mut node_mm_badge_draft = ctx.node_mm_badge_draft;
  let mut new_attr_vis = ctx.new_attr_vis;
  let mut new_attr_name = ctx.new_attr_name;
  let mut new_method_vis = ctx.new_method_vis;
  let mut new_method_name = ctx.new_method_name;
  let mut new_er_col_key = ctx.new_er_col_key;
  let mut new_er_col_name = ctx.new_er_col_name;
  let mut new_er_col_type = ctx.new_er_col_type;
  let locale = ctx.locale();
  let ws_read = ctx.workspace.read();
  let Some(sel) = ws_read
    .selected
    .clone()
    .filter(|s| s.kind == EntityKind::Node)
  else {
    return rsx! {};
  };
  let sel_id = sel.id.clone();
  let sel_id_focus = sel_id.clone();
  let doc_kind_enum = ws_read.doc.kind();
  let resolved_doc_theme = ResolvedTheme::resolve(&ws_read.doc.theme);
  let can_delete_selected = ws_read.can_delete_entity(&sel);
  let selected_bounds = ws_read.entity_bounds(&sel.id);
  let node_ov = ws_read
    .doc
    .overrides
    .nodes
    .get(&sel.id)
    .cloned()
    .unwrap_or_default();
  let selected_node_semantics = ws_read.node_semantics(&sel.id);
  let custom_icons: Vec<specdraw_core::render::icons::CustomIcon> =
    ws_read.icon_registry().iter().cloned().collect();
  let connectable_nodes = ws_read.connectable_node_options();
  let selected_incident_edges = ws_read.incident_edges(&sel.id);
  drop(ws_read);

  let id_dx_change = sel_id.clone();
  let id_dx_commit = sel_id.clone();
  let id_dy_change = sel_id.clone();
  let id_dy_commit = sel_id.clone();
  let id_w_change = sel_id.clone();
  let id_w_commit = sel_id.clone();
  let id_col = sel_id.clone();
  let id_rst = sel_id.clone();
  let cur_w = node_ov
    .width
    .unwrap_or_else(|| selected_bounds.map_or(160.0, |r| r.w));
  let is_collapsed = node_ov.collapsed.unwrap_or(false);
  let node_sem_snapshot = selected_node_semantics.clone();
  let node_ov = &node_ov;
  let sel = &sel;

  rsx! {
                                if let Some(nsem) = node_sem_snapshot {
                                  div {
                                    class: "studio-section-card",
                                    "data-testid": "node-semantics-card",
                                    match nsem {
                                      NodeSemantics::Flowchart { shape, icon } => {
                                        let id_sh = sel_id.clone();
                                        let id_icon = sel_id.clone();
                                        rsx! {
                                          label { class: "studio-kv-label", {locale.t("Node Shape", "节点形态")} }
                                          NativeSelect {
                                            size: NativeSelectSize::Sm,
                                            "aria-label": locale.t("Flowchart node shape", "流程图节点形态"),
                                            "data-testid": "node-flow-shape",
                                            on_value_change: move |v: String| {
                                              if let Some(next_sh) = FlowShape::parse(&v)
                                                && workspace
                                                  .write()
                                                  .set_flow_node_shape(&id_sh, next_sh)
                                                  .unwrap_or(false)
                                              {
                                                ctx.sync_peers_to_js(&workspace.read());
                                              }
                                            },
                                            for sh in FlowShape::ALL {
                                              NativeSelectOption {
                                                key: "fl-sh-{sh.as_str()}",
                                                value: sh.as_str().to_owned(),
                                                selected: shape == sh,
                                                "{i18n::flow_shape_label(locale, sh)}"
                                              }
                                            }
                                          }
                                          TechIconPicker {
                                            locale,
                                            current: icon,
                                            custom_icons: custom_icons.clone(),
                                            on_change: move |next_icon: Option<String>| {
                                              if workspace
                                                .write()
                                                .set_node_icon(&id_icon, next_icon.as_deref())
                                                .unwrap_or(false)
                                              {
                                                ctx.sync_peers_to_js(&workspace.read());
                                              }
                                            },
                                          }
                                        }
                                      }
                                      NodeSemantics::Arch { shape, featured, dashed, icon } => {
                                        let id_sh = sel_id.clone();
                                        let id_icon = sel_id.clone();
                                        let id_feat = sel_id.clone();
                                        let id_dash = sel_id.clone();
                                        rsx! {
                                          label { class: "studio-kv-label", {locale.t("Component Shape", "组件形态")} }
                                          NativeSelect {
                                            size: NativeSelectSize::Sm,
                                            "aria-label": locale.t("Architecture component shape", "架构组件形态"),
                                            "data-testid": "node-arch-shape",
                                            on_value_change: move |v: String| {
                                              if let Some(next_sh) = ArchShape::parse(&v)
                                                && workspace
                                                  .write()
                                                  .set_arch_node_style(&id_sh, next_sh, featured, dashed)
                                                  .unwrap_or(false)
                                              {
                                                ctx.sync_peers_to_js(&workspace.read());
                                              }
                                            },
                                            for sh in ArchShape::ALL {
                                              NativeSelectOption {
                                                key: "ar-sh-{sh.as_str()}",
                                                value: sh.as_str().to_owned(),
                                                selected: shape == sh,
                                                "{i18n::arch_shape_label(locale, sh)}"
                                              }
                                            }
                                          }
                                          TechIconPicker {
                                            locale,
                                            current: icon,
                                            custom_icons: custom_icons.clone(),
                                            on_change: move |next_icon: Option<String>| {
                                              if workspace
                                                .write()
                                                .set_node_icon(&id_icon, next_icon.as_deref())
                                                .unwrap_or(false)
                                              {
                                                ctx.sync_peers_to_js(&workspace.read());
                                              }
                                            },
                                          }
                                          div {
                                            class: "studio-field-row",
                                            span { class: "text-xs", {locale.t("Featured Highlight", "核心主推高亮")} }
                                            Switch {
                                              checked: featured,
                                              size: SwitchSize::Sm,
                                              "aria-label": locale.t("Featured architecture node", "架构节点高亮"),
                                              "data-testid": "node-arch-featured",
                                              on_checked_change: move |next| {
                                                if workspace
                                                  .write()
                                                  .set_arch_node_style(&id_feat, shape, next, dashed)
                                                  .unwrap_or(false)
                                                {
                                                  ctx.sync_peers_to_js(&workspace.read());
                                                }
                                              },
                                            }
                                          }
                                          div {
                                            class: "studio-field-row",
                                            span { class: "text-xs", {locale.t("Dashed Outline", "虚线边框")} }
                                            Switch {
                                              checked: dashed,
                                              size: SwitchSize::Sm,
                                              "aria-label": locale.t("Dashed architecture node border", "架构节点虚线边框"),
                                              "data-testid": "node-arch-dashed",
                                              on_checked_change: move |next| {
                                                if workspace
                                                  .write()
                                                  .set_arch_node_style(&id_dash, shape, featured, next)
                                                  .unwrap_or(false)
                                                {
                                                  ctx.sync_peers_to_js(&workspace.read());
                                                }
                                              },
                                            }
                                          }
                                        }
                                      }
                                      NodeSemantics::Sequence { kind } => {
                                        let id_pk = sel_id.clone();
                                        rsx! {
                                          label { class: "studio-kv-label", {locale.t("Participant Role", "参与者角色")} }
                                          NativeSelect {
                                            size: NativeSelectSize::Sm,
                                            "aria-label": locale.t("Sequence participant role", "时序参与者角色"),
                                            "data-testid": "node-seq-kind",
                                            on_value_change: move |v: String| {
                                              if let Some(next_k) = ParticipantKind::parse(&v)
                                                && workspace
                                                  .write()
                                                  .set_participant_kind(&id_pk, next_k)
                                                  .unwrap_or(false)
                                              {
                                                ctx.sync_peers_to_js(&workspace.read());
                                              }
                                            },
                                            for pk in ParticipantKind::ALL {
                                              NativeSelectOption {
                                                key: "seq-pk-{pk.as_str()}",
                                                value: pk.as_str().to_owned(),
                                                selected: kind == pk,
                                                "{i18n::participant_kind_label(locale, pk)}"
                                              }
                                            }
                                          }
                                        }
                                      }
                                      NodeSemantics::State { kind, entry_action, exit_action } => {
                                        let id_sk = sel_id.clone();
                                        let id_en_blur = sel_id.clone();
                                        let id_en_enter = sel_id.clone();
                                        let id_ex_blur = sel_id.clone();
                                        let id_ex_enter = sel_id.clone();
                                        let orig_entry = entry_action.unwrap_or_default();
                                        let orig_exit = exit_action.unwrap_or_default();
                                        let orig_entry_esc = orig_entry.clone();
                                        let orig_exit_esc = orig_exit.clone();
                                        let orig_entry_esc2 = orig_entry.clone();
                                        let orig_exit_esc2 = orig_exit.clone();
                                        rsx! {
                                          label { class: "studio-kv-label", {locale.t("State Kind", "状态类型")} }
                                          NativeSelect {
                                            size: NativeSelectSize::Sm,
                                            "aria-label": locale.t("UML state node kind", "UML 状态节点类型"),
                                            "data-testid": "node-state-kind",
                                            on_value_change: move |v: String| {
                                              if let Some(next_k) = StateKind::parse(&v) {
                                                let en = node_state_entry_draft();
                                                let ex = node_state_exit_draft();
                                                if workspace
                                                  .write()
                                                  .set_state_node_semantics(
                                                    &id_sk,
                                                    next_k,
                                                    (!en.trim().is_empty()).then_some(en.as_str()),
                                                    (!ex.trim().is_empty()).then_some(ex.as_str()),
                                                  )
                                                  .unwrap_or(false)
                                                {
                                                  ctx.sync_peers_to_js(&workspace.read());
                                                }
                                              }
                                            },
                                            for sk in StateKind::ALL {
                                              NativeSelectOption {
                                                key: "st-k-{sk.as_str()}",
                                                value: sk.as_str().to_owned(),
                                                selected: kind == sk,
                                                "{i18n::state_kind_label(locale, sk)}"
                                              }
                                            }
                                          }
                                          if kind == StateKind::Normal {
                                            div {
                                              class: "studio-field-grid",
                                              div {
                                                label { class: "studio-kv-label", {locale.t("Entry Action", "进入动作")} }
                                                Input {
                                                  value: node_state_entry_draft(),
                                                  placeholder: "entry / ...".to_owned(),
                                                  size: InputSize::Sm,
                                                  "aria-label": locale.t("State entry action", "状态进入动作"),
                                                  "data-testid": "node-state-entry",
                                                  on_value_change: move |v| node_state_entry_draft.set(v),
                                                  oncompositionstart: move |_| ime_composing.set(true),
                                                  oncompositionend: move |_| ime_composing.set(false),
                                                  onblur: move |_| ctx.do_commit_state_node_actions(id_en_blur.clone(), kind),
                                                  onkeydown: move |e: KeyboardEvent| {
                                                    if e.key() == Key::Enter && !ime_composing() {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      ctx.do_commit_state_node_actions(id_en_enter.clone(), kind);
                                                      return;
                                                    }
                                                    if e.key() == Key::Escape {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      node_state_entry_draft.set(orig_entry_esc.clone());
                                                      node_state_exit_draft.set(orig_exit_esc.clone());
                                                      return;
                                                    }
                                                    stop_text_input_shortcut_bubble(&e);
                                                  },
                                                }
                                              }
                                              div {
                                                label { class: "studio-kv-label", {locale.t("Exit Action", "退出动作")} }
                                                Input {
                                                  value: node_state_exit_draft(),
                                                  placeholder: "exit / ...".to_owned(),
                                                  size: InputSize::Sm,
                                                  "aria-label": locale.t("State exit action", "状态退出动作"),
                                                  "data-testid": "node-state-exit",
                                                  on_value_change: move |v| node_state_exit_draft.set(v),
                                                  oncompositionstart: move |_| ime_composing.set(true),
                                                  oncompositionend: move |_| ime_composing.set(false),
                                                  onblur: move |_| ctx.do_commit_state_node_actions(id_ex_blur.clone(), kind),
                                                  onkeydown: move |e: KeyboardEvent| {
                                                    if e.key() == Key::Enter && !ime_composing() {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      ctx.do_commit_state_node_actions(id_ex_enter.clone(), kind);
                                                      return;
                                                    }
                                                    if e.key() == Key::Escape {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      node_state_entry_draft.set(orig_entry_esc2.clone());
                                                      node_state_exit_draft.set(orig_exit_esc2.clone());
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
                                      NodeSemantics::C4 { kind, technology, external, icon } => {
                                        let id_ck = sel_id.clone();
                                        let id_icon = sel_id.clone();
                                        let id_ext = sel_id.clone();
                                        let id_tech_blur = sel_id.clone();
                                        let id_tech_enter = sel_id.clone();
                                        let orig_tech = technology.unwrap_or_default();
                                        let is_ext_effective = external || kind.is_external_kind();
                                        rsx! {
                                          label { class: "studio-kv-label", {locale.t("C4 Element Kind", "C4 元素类型")} }
                                          NativeSelect {
                                            size: NativeSelectSize::Sm,
                                            "aria-label": locale.t("C4 element kind", "C4 元素类型"),
                                            "data-testid": "node-c4-kind",
                                            on_value_change: move |v: String| {
                                              if let Some(next_k) = C4ElementKind::parse(&v) {
                                                let tech = node_mm_badge_draft();
                                                if workspace
                                                  .write()
                                                  .set_c4_element_semantics(
                                                    &id_ck,
                                                    next_k,
                                                    (!tech.trim().is_empty()).then_some(tech.as_str()),
                                                    external,
                                                  )
                                                  .unwrap_or(false)
                                                {
                                                  ctx.sync_peers_to_js(&workspace.read());
                                                }
                                              }
                                            },
                                            for ck in C4ElementKind::ALL {
                                              NativeSelectOption {
                                                key: "c4-k-{ck.as_str()}",
                                                value: ck.as_str().to_owned(),
                                                selected: kind == ck,
                                                "{i18n::c4_element_kind_label(locale, ck)}"
                                              }
                                            }
                                          }
                                          TechIconPicker {
                                            locale,
                                            current: icon,
                                            custom_icons: custom_icons.clone(),
                                            on_change: move |next_icon: Option<String>| {
                                              if workspace
                                                .write()
                                                .set_node_icon(&id_icon, next_icon.as_deref())
                                                .unwrap_or(false)
                                              {
                                                ctx.sync_peers_to_js(&workspace.read());
                                              }
                                            },
                                          }
                                          div {
                                            label { class: "studio-kv-label", {locale.t("Technology Stack", "技术栈标签")} }
                                            Input {
                                              value: node_mm_badge_draft(),
                                              placeholder: locale.t("e.g. Rust / Axum, PostgreSQL 16...", "如 Rust / Axum、PostgreSQL 16…").to_owned(),
                                              size: InputSize::Sm,
                                              "aria-label": locale.t("C4 element technology", "C4 元素技术栈"),
                                              "data-testid": "node-c4-tech",
                                              on_value_change: move |v| node_mm_badge_draft.set(v),
                                              oncompositionstart: move |_| ime_composing.set(true),
                                              oncompositionend: move |_| ime_composing.set(false),
                                              onblur: move |_| ctx.do_commit_c4_technology(id_tech_blur.clone(), kind, external),
                                              onkeydown: move |e: KeyboardEvent| {
                                                if e.key() == Key::Enter && !ime_composing() {
                                                  e.prevent_default();
                                                  e.stop_propagation();
                                                  ctx.do_commit_c4_technology(id_tech_enter.clone(), kind, external);
                                                  return;
                                                }
                                                if e.key() == Key::Escape {
                                                  e.prevent_default();
                                                  e.stop_propagation();
                                                  node_mm_badge_draft.set(orig_tech.clone());
                                                  return;
                                                }
                                                stop_text_input_shortcut_bubble(&e);
                                              },
                                            }
                                          }
                                          if !kind.is_external_kind() {
                                            div {
                                              class: "studio-field-row",
                                              span { class: "text-xs font-medium", {locale.t("External Dependency", "外部依赖（虚线边框）")} }
                                              Switch {
                                                checked: is_ext_effective,
                                                size: SwitchSize::Sm,
                                                "aria-label": locale.t("External C4 element", "标记为外部 C4 元素"),
                                                "data-testid": "node-c4-external",
                                                on_checked_change: move |next| {
                                                  let tech = node_mm_badge_draft();
                                                  if workspace
                                                    .write()
                                                    .set_c4_element_semantics(
                                                      &id_ext,
                                                      kind,
                                                      (!tech.trim().is_empty()).then_some(tech.as_str()),
                                                      next,
                                                    )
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
                                      NodeSemantics::Gantt { status, progress, start, duration, owner } => {
                                        let id_st = sel_id.clone();
                                        let id_prog = sel_id.clone();
                                        let id_s_blur = sel_id.clone();
                                        let id_s_enter = sel_id.clone();
                                        let id_d_blur = sel_id.clone();
                                        let id_d_enter = sel_id.clone();
                                        let orig_start = start.unwrap_or_default();
                                        let orig_dur = duration.unwrap_or_default();
                                        let _orig_owner = owner;
                                        let cur_prog = f64::from(progress.unwrap_or(match status {
                                          GanttTaskStatus::Done => 100,
                                          _ => 0,
                                        }));
                                        rsx! {
                                          label { class: "studio-kv-label", {locale.t("Task Status", "任务状态")} }
                                          NativeSelect {
                                            size: NativeSelectSize::Sm,
                                            "aria-label": locale.t("Gantt task status", "甘特图任务状态"),
                                            "data-testid": "node-gantt-status",
                                            on_value_change: move |v: String| {
                                              if let Some(next_st) = GanttTaskStatus::parse(&v) {
                                                let next_prog = match next_st {
                                                  GanttTaskStatus::Milestone => None,
                                                  GanttTaskStatus::Done => Some(100),
                                                  _ => progress,
                                                };
                                                ctx.do_commit_gantt_task(id_st.clone(), next_st, next_prog);
                                              }
                                            },
                                            for gs in GanttTaskStatus::ALL {
                                              NativeSelectOption {
                                                key: "gantt-st-{gs.as_str()}",
                                                value: gs.as_str().to_owned(),
                                                selected: status == gs,
                                                "{i18n::gantt_task_status_label(locale, gs)}"
                                              }
                                            }
                                          }
                                          if status != GanttTaskStatus::Milestone {
                                            div {
                                              class: "studio-field-row",
                                              span { class: "studio-kv-label", {locale.t("Progress (%)", "完成进度 (%)")} }
                                              NumberInput {
                                                value: cur_prog,
                                                min: Some(0.0),
                                                max: Some(100.0),
                                                step: 5.0,
                                                size: NumberInputSize::Sm,
                                                "data-testid": "node-gantt-progress",
                                                on_value_change: move |v: f64| {
                                                  let pct = v.round().clamp(0.0, 100.0) as u8;
                                                  ctx.do_commit_gantt_task(id_prog.clone(), status, Some(pct));
                                                },
                                              }
                                            }
                                          }
                                          div {
                                            class: "studio-field-grid",
                                            div {
                                              label { class: "studio-kv-label", {locale.t("Start Date", "开始日期")} }
                                              Input {
                                                value: node_state_entry_draft(),
                                                placeholder: "2026-03-01".to_owned(),
                                                size: InputSize::Sm,
                                                "aria-label": locale.t("Gantt task start date", "任务开始日期"),
                                                "data-testid": "node-gantt-start",
                                                on_value_change: move |v| node_state_entry_draft.set(v),
                                                oncompositionstart: move |_| ime_composing.set(true),
                                                oncompositionend: move |_| ime_composing.set(false),
                                                onblur: move |_| ctx.do_commit_gantt_task(id_s_blur.clone(), status, progress),
                                                onkeydown: move |e: KeyboardEvent| {
                                                  if e.key() == Key::Enter && !ime_composing() {
                                                    e.prevent_default();
                                                    e.stop_propagation();
                                                    ctx.do_commit_gantt_task(id_s_enter.clone(), status, progress);
                                                    return;
                                                  }
                                                  if e.key() == Key::Escape {
                                                    e.prevent_default();
                                                    e.stop_propagation();
                                                    node_state_entry_draft.set(orig_start.clone());
                                                    return;
                                                  }
                                                  stop_text_input_shortcut_bubble(&e);
                                                },
                                              }
                                            }
                                            div {
                                              label { class: "studio-kv-label", {locale.t("Duration", "持续时长")} }
                                              Input {
                                                value: node_state_exit_draft(),
                                                placeholder: "14d / 2w".to_owned(),
                                                size: InputSize::Sm,
                                                "aria-label": locale.t("Gantt task duration", "任务持续时长"),
                                                "data-testid": "node-gantt-duration",
                                                on_value_change: move |v| node_state_exit_draft.set(v),
                                                oncompositionstart: move |_| ime_composing.set(true),
                                                oncompositionend: move |_| ime_composing.set(false),
                                                onblur: move |_| ctx.do_commit_gantt_task(id_d_blur.clone(), status, progress),
                                                onkeydown: move |e: KeyboardEvent| {
                                                  if e.key() == Key::Enter && !ime_composing() {
                                                    e.prevent_default();
                                                    e.stop_propagation();
                                                    ctx.do_commit_gantt_task(id_d_enter.clone(), status, progress);
                                                    return;
                                                  }
                                                  if e.key() == Key::Escape {
                                                    e.prevent_default();
                                                    e.stop_propagation();
                                                    node_state_exit_draft.set(orig_dur.clone());
                                                    return;
                                                  }
                                                  stop_text_input_shortcut_bubble(&e);
                                                },
                                              }
                                            }
                                          }
                                        }
                                      }
                                      NodeSemantics::Mindmap { is_top_level, side, badge } => {
                                        let id_b_blur = sel_id.clone();
                                        let id_b_enter = sel_id.clone();
                                        let orig_badge = badge.unwrap_or_default();
                                        rsx! {
                                          if is_top_level {
                                            div {
                                              class: "studio-field-row",
                                              span { class: "studio-kv-label", {locale.t("Branch Side", "分支方向")} }
                                              div {
                                                class: "studio-segmented",
                                                role: "group",
                                                "aria-label": locale.t("Mindmap branch side", "思维导图分支方向"),
                                                for (s_key, s_label, s_val) in [
                                                  ("auto", locale.t("Auto", "自动"), None),
                                                  ("left", locale.t("Left", "左侧"), Some(MindmapSide::Left)),
                                                  ("right", locale.t("Right", "右侧"), Some(MindmapSide::Right)),
                                                ] {
                                                  {
                                                    let id_s = sel_id.clone();
                                                    let active = side == s_val;
                                                    rsx! {
                                                      button {
                                                        key: "mm-side-{s_key}",
                                                        r#type: "button",
                                                        class: if active {
                                                          "studio-segmented-btn is-active"
                                                        } else {
                                                          "studio-segmented-btn"
                                                        },
                                                        "data-testid": "node-mm-side-{s_key}",
                                                        onclick: move |_| {
                                                          let b = node_mm_badge_draft();
                                                          if workspace
                                                            .write()
                                                            .set_mindmap_node_meta(
                                                              &id_s,
                                                              s_val,
                                                              (!b.trim().is_empty()).then_some(b.as_str()),
                                                            )
                                                            .unwrap_or(false)
                                                          {
                                                            ctx.sync_peers_to_js(&workspace.read());
                                                          }
                                                        },
                                                        "{s_label}"
                                                      }
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                          }
                                          div {
                                            label { class: "studio-kv-label", {locale.t("Micro Badge", "角标徽章")} }
                                            Input {
                                              value: node_mm_badge_draft(),
                                              placeholder: locale.t("Optional badge (e.g. P0, v1)", "可选角标（如 P0、v1）").to_owned(),
                                              size: InputSize::Sm,
                                              "aria-label": locale.t("Mindmap node micro badge", "导图节点角标"),
                                              "data-testid": "node-mm-badge",
                                              on_value_change: move |v| node_mm_badge_draft.set(v),
                                              oncompositionstart: move |_| ime_composing.set(true),
                                              oncompositionend: move |_| ime_composing.set(false),
                                              onblur: move |_| ctx.do_commit_mindmap_badge(id_b_blur.clone(), side),
                                              onkeydown: move |e: KeyboardEvent| {
                                                if e.key() == Key::Enter && !ime_composing() {
                                                  e.prevent_default();
                                                  e.stop_propagation();
                                                  ctx.do_commit_mindmap_badge(id_b_enter.clone(), side);
                                                  return;
                                                }
                                                if e.key() == Key::Escape {
                                                  e.prevent_default();
                                                  e.stop_propagation();
                                                  node_mm_badge_draft.set(orig_badge.clone());
                                                  return;
                                                }
                                                stop_text_input_shortcut_bubble(&e);
                                              },
                                            }
                                          }
                                        }
                                      }
                                      NodeSemantics::Class { stereotype, attributes, methods } => {
                                        let id_st = sel_id.clone();
                                        let id_add_attr = sel_id.clone();
                                        let id_add_attr_enter = sel_id.clone();
                                        let id_add_meth = sel_id.clone();
                                        let id_add_meth_enter = sel_id.clone();
                                        rsx! {
                                          label { class: "studio-kv-label", {locale.t("UML Stereotype", "UML 构造型")} }
                                          NativeSelect {
                                            size: NativeSelectSize::Sm,
                                            "aria-label": locale.t("UML class stereotype", "UML 类构造型"),
                                            "data-testid": "node-class-stereotype",
                                            on_value_change: move |v: String| {
                                              if let Some(next_st) = ClassStereotype::parse(&v)
                                                && workspace
                                                  .write()
                                                  .set_class_stereotype(&id_st, next_st)
                                                  .unwrap_or(false)
                                              {
                                                ctx.sync_peers_to_js(&workspace.read());
                                              }
                                            },
                                            for st in ClassStereotype::ALL {
                                              NativeSelectOption {
                                                key: "cls-st-{st.as_str()}",
                                                value: st.as_str().to_owned(),
                                                selected: stereotype == st,
                                                "{i18n::class_stereotype_label(locale, st)}"
                                              }
                                            }
                                          }
                                          div {
                                            class: "studio-member-list mt-1",
                                            "data-testid": "class-attributes-editor",
                                            div {
                                              class: "studio-field-label",
                                              {format!("{} ({})", locale.t("Attributes", "属性"), attributes.len())}
                                            }
                                            for (idx, attr) in attributes.iter().enumerate() {
                                              {
                                                let id_vis = sel_id.clone();
                                                let id_edit = sel_id.clone();
                                                let id_stat = sel_id.clone();
                                                let id_del = sel_id.clone();
                                                let attr_vis = attr.clone();
                                                let attr_edit = attr.clone();
                                                let attr_stat = attr.clone();
                                                rsx! {
                                                  div {
                                                    key: "cls-attr-{idx}-{attr.name}",
                                                    class: "studio-member-row",
                                                    button {
                                                      r#type: "button",
                                                      class: "studio-member-badge-btn",
                                                      title: "Cycle visibility (+ public / - private / # protected / ~ package)",
                                                      onclick: move |_| {
                                                        let mut next = attr_vis.clone();
                                                        next.visibility = next_visibility(next.visibility);
                                                        if workspace
                                                          .write()
                                                          .update_class_member(&id_vis, ClassMemberSlot::Attribute, idx, next)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      "{attr.visibility.symbol()}"
                                                    }
                                                    input {
                                                      class: "studio-inline-edit",
                                                      value: "{attr.name}",
                                                      "aria-label": "Attribute {idx}",
                                                      onkeydown: move |e: KeyboardEvent| stop_text_input_shortcut_bubble(&e),
                                                      onchange: move |e: FormEvent| {
                                                        let mut next = attr_edit.clone();
                                                        next.name = e.value();
                                                        if workspace
                                                          .write()
                                                          .update_class_member(&id_edit, ClassMemberSlot::Attribute, idx, next)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                    }
                                                    button {
                                                      r#type: "button",
                                                      class: if attr.is_static {
                                                        "studio-member-badge-btn is-active"
                                                      } else {
                                                        "studio-member-badge-btn"
                                                      },
                                                      title: "Toggle static underline",
                                                      onclick: move |_| {
                                                        let mut next = attr_stat.clone();
                                                        next.is_static = !next.is_static;
                                                        if workspace
                                                          .write()
                                                          .update_class_member(&id_stat, ClassMemberSlot::Attribute, idx, next)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      "S"
                                                    }
                                                    button {
                                                      r#type: "button",
                                                      class: "studio-incident-icon-btn is-danger",
                                                      title: "Remove attribute",
                                                      "aria-label": "Remove attribute {idx}",
                                                      onclick: move |_| {
                                                        if workspace
                                                          .write()
                                                          .remove_class_member(&id_del, ClassMemberSlot::Attribute, idx)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      "×"
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                            div {
                                              class: "studio-member-add-row",
                                              button {
                                                r#type: "button",
                                                class: "studio-member-badge-btn",
                                                title: "New attribute visibility",
                                                onclick: move |_| new_attr_vis.set(next_visibility(new_attr_vis())),
                                                "{new_attr_vis().symbol()}"
                                              }
                                              div {
                                                class: "flex-1 min-w-0",
                                                Input {
                                                  value: new_attr_name(),
                                                  placeholder: "field: Type".to_owned(),
                                                  size: InputSize::Sm,
                                                  "aria-label": "New attribute signature",
                                                  "data-testid": "class-add-attr-input",
                                                  on_value_change: move |v| new_attr_name.set(v),
                                                  oncompositionstart: move |_| ime_composing.set(true),
                                                  oncompositionend: move |_| ime_composing.set(false),
                                                  onkeydown: move |e: KeyboardEvent| {
                                                    if e.key() == Key::Enter && !ime_composing() {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      let name = new_attr_name();
                                                      if workspace
                                                        .write()
                                                        .add_class_member(
                                                          &id_add_attr_enter,
                                                          ClassMemberSlot::Attribute,
                                                          ClassMember {
                                                            visibility: new_attr_vis(),
                                                            name,
                                                            is_static: false,
                                                          },
                                                        )
                                                        .unwrap_or(false)
                                                      {
                                                        new_attr_name.set(String::new());
                                                        ctx.sync_peers_to_js(&workspace.read());
                                                      }
                                                      return;
                                                    }
                                                    stop_text_input_shortcut_bubble(&e);
                                                  },
                                                }
                                              }
                                              Button {
                                                variant: ButtonVariant::Outline,
                                                size: ButtonSize::Xs,
                                                "data-testid": "class-add-attr-btn",
                                                onclick: move |_| {
                                                  let name = new_attr_name();
                                                  if workspace
                                                    .write()
                                                    .add_class_member(
                                                      &id_add_attr,
                                                      ClassMemberSlot::Attribute,
                                                      ClassMember {
                                                        visibility: new_attr_vis(),
                                                        name,
                                                        is_static: false,
                                                      },
                                                    )
                                                    .unwrap_or(false)
                                                  {
                                                    new_attr_name.set(String::new());
                                                    ctx.sync_peers_to_js(&workspace.read());
                                                  }
                                                },
                                                "+"
                                              }
                                            }
                                          }
                                          div {
                                            class: "studio-member-list mt-1",
                                            "data-testid": "class-methods-editor",
                                            div {
                                              class: "studio-field-label",
                                              {format!("{} ({})", locale.t("Methods", "方法"), methods.len())}
                                            }
                                            for (idx, meth) in methods.iter().enumerate() {
                                              {
                                                let id_vis = sel_id.clone();
                                                let id_edit = sel_id.clone();
                                                let id_stat = sel_id.clone();
                                                let id_del = sel_id.clone();
                                                let meth_vis = meth.clone();
                                                let meth_edit = meth.clone();
                                                let meth_stat = meth.clone();
                                                rsx! {
                                                  div {
                                                    key: "cls-meth-{idx}-{meth.name}",
                                                    class: "studio-member-row",
                                                    button {
                                                      r#type: "button",
                                                      class: "studio-member-badge-btn",
                                                      title: "Cycle visibility (+ public / - private / # protected / ~ package)",
                                                      onclick: move |_| {
                                                        let mut next = meth_vis.clone();
                                                        next.visibility = next_visibility(next.visibility);
                                                        if workspace
                                                          .write()
                                                          .update_class_member(&id_vis, ClassMemberSlot::Method, idx, next)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      "{meth.visibility.symbol()}"
                                                    }
                                                    input {
                                                      class: "studio-inline-edit",
                                                      value: "{meth.name}",
                                                      "aria-label": "Method {idx}",
                                                      onkeydown: move |e: KeyboardEvent| stop_text_input_shortcut_bubble(&e),
                                                      onchange: move |e: FormEvent| {
                                                        let mut next = meth_edit.clone();
                                                        next.name = e.value();
                                                        if workspace
                                                          .write()
                                                          .update_class_member(&id_edit, ClassMemberSlot::Method, idx, next)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                    }
                                                    button {
                                                      r#type: "button",
                                                      class: if meth.is_static {
                                                        "studio-member-badge-btn is-active"
                                                      } else {
                                                        "studio-member-badge-btn"
                                                      },
                                                      title: "Toggle static underline",
                                                      onclick: move |_| {
                                                        let mut next = meth_stat.clone();
                                                        next.is_static = !next.is_static;
                                                        if workspace
                                                          .write()
                                                          .update_class_member(&id_stat, ClassMemberSlot::Method, idx, next)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      "S"
                                                    }
                                                    button {
                                                      r#type: "button",
                                                      class: "studio-incident-icon-btn is-danger",
                                                      title: "Remove method",
                                                      "aria-label": "Remove method {idx}",
                                                      onclick: move |_| {
                                                        if workspace
                                                          .write()
                                                          .remove_class_member(&id_del, ClassMemberSlot::Method, idx)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      "×"
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                            div {
                                              class: "studio-member-add-row",
                                              button {
                                                r#type: "button",
                                                class: "studio-member-badge-btn",
                                                title: "New method visibility",
                                                onclick: move |_| new_method_vis.set(next_visibility(new_method_vis())),
                                                "{new_method_vis().symbol()}"
                                              }
                                              div {
                                                class: "flex-1 min-w-0",
                                                Input {
                                                  value: new_method_name(),
                                                  placeholder: "method() Ret".to_owned(),
                                                  size: InputSize::Sm,
                                                  "aria-label": "New method signature",
                                                  "data-testid": "class-add-method-input",
                                                  on_value_change: move |v| new_method_name.set(v),
                                                  oncompositionstart: move |_| ime_composing.set(true),
                                                  oncompositionend: move |_| ime_composing.set(false),
                                                  onkeydown: move |e: KeyboardEvent| {
                                                    if e.key() == Key::Enter && !ime_composing() {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      let name = new_method_name();
                                                      if workspace
                                                        .write()
                                                        .add_class_member(
                                                          &id_add_meth_enter,
                                                          ClassMemberSlot::Method,
                                                          ClassMember {
                                                            visibility: new_method_vis(),
                                                            name,
                                                            is_static: false,
                                                          },
                                                        )
                                                        .unwrap_or(false)
                                                      {
                                                        new_method_name.set(String::new());
                                                        ctx.sync_peers_to_js(&workspace.read());
                                                      }
                                                      return;
                                                    }
                                                    stop_text_input_shortcut_bubble(&e);
                                                  },
                                                }
                                              }
                                              Button {
                                                variant: ButtonVariant::Outline,
                                                size: ButtonSize::Xs,
                                                "data-testid": "class-add-method-btn",
                                                onclick: move |_| {
                                                  let name = new_method_name();
                                                  if workspace
                                                    .write()
                                                    .add_class_member(
                                                      &id_add_meth,
                                                      ClassMemberSlot::Method,
                                                      ClassMember {
                                                        visibility: new_method_vis(),
                                                        name,
                                                        is_static: false,
                                                      },
                                                    )
                                                    .unwrap_or(false)
                                                  {
                                                    new_method_name.set(String::new());
                                                    ctx.sync_peers_to_js(&workspace.read());
                                                  }
                                                },
                                                "+"
                                              }
                                            }
                                          }
                                        }
                                      }
                                      NodeSemantics::Er { columns } => {
                                        let id_add_col = sel_id.clone();
                                        let id_add_col_enter = sel_id.clone();
                                        rsx! {
                                          div {
                                            class: "studio-member-list",
                                            "data-testid": "er-columns-editor",
                                            div {
                                              class: "studio-field-label",
                                              {format!("{} ({})", locale.t("Table Columns", "数据表字段"), columns.len())}
                                            }
                                            for (idx, col) in columns.iter().enumerate() {
                                              {
                                                let id_key = sel_id.clone();
                                                let id_name = sel_id.clone();
                                                let id_type = sel_id.clone();
                                                let id_null = sel_id.clone();
                                                let id_del = sel_id.clone();
                                                let col_key = col.clone();
                                                let col_name = col.clone();
                                                let col_type = col.clone();
                                                let col_null = col.clone();
                                                let key_lbl = col.key.map_or("·", ErKeyKind::badge);
                                                rsx! {
                                                  div {
                                                    key: "er-col-{idx}-{col.name}",
                                                    class: "studio-member-row",
                                                    button {
                                                      r#type: "button",
                                                      class: if col.key.is_some() {
                                                        "studio-member-badge-btn is-active"
                                                      } else {
                                                        "studio-member-badge-btn"
                                                      },
                                                      title: "Cycle key constraint (None / PK / FK / UK)",
                                                      onclick: move |_| {
                                                        let mut next = col_key.clone();
                                                        next.key = next_er_key(next.key);
                                                        if workspace
                                                          .write()
                                                          .update_er_column(&id_key, idx, next)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      "{key_lbl}"
                                                    }
                                                    input {
                                                      class: "studio-inline-edit",
                                                      value: "{col.name}",
                                                      "aria-label": "Column {idx} name",
                                                      onkeydown: move |e: KeyboardEvent| stop_text_input_shortcut_bubble(&e),
                                                      onchange: move |e: FormEvent| {
                                                        let mut next = col_name.clone();
                                                        next.name = e.value();
                                                        if workspace
                                                          .write()
                                                          .update_er_column(&id_name, idx, next)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                    }
                                                    input {
                                                      class: "studio-inline-edit is-type",
                                                      value: "{col.data_type}",
                                                      "aria-label": "Column {idx} data type",
                                                      onkeydown: move |e: KeyboardEvent| stop_text_input_shortcut_bubble(&e),
                                                      onchange: move |e: FormEvent| {
                                                        let mut next = col_type.clone();
                                                        next.data_type = e.value();
                                                        if workspace
                                                          .write()
                                                          .update_er_column(&id_type, idx, next)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                    }
                                                    button {
                                                      r#type: "button",
                                                      class: if col.nullable {
                                                        "studio-member-badge-btn is-active"
                                                      } else {
                                                        "studio-member-badge-btn"
                                                      },
                                                      title: "Toggle nullable (?)",
                                                      onclick: move |_| {
                                                        let mut next = col_null.clone();
                                                        next.nullable = !next.nullable;
                                                        if workspace
                                                          .write()
                                                          .update_er_column(&id_null, idx, next)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      "?"
                                                    }
                                                    button {
                                                      r#type: "button",
                                                      class: "studio-incident-icon-btn is-danger",
                                                      title: "Remove column",
                                                      "aria-label": "Remove column {idx}",
                                                      onclick: move |_| {
                                                        if workspace
                                                          .write()
                                                          .remove_er_column(&id_del, idx)
                                                          .unwrap_or(false)
                                                        {
                                                          ctx.sync_peers_to_js(&workspace.read());
                                                        }
                                                      },
                                                      "×"
                                                    }
                                                  }
                                                }
                                              }
                                            }
                                            div {
                                              class: "studio-member-add-row",
                                              button {
                                                r#type: "button",
                                                class: if new_er_col_key().is_some() {
                                                  "studio-member-badge-btn is-active"
                                                } else {
                                                  "studio-member-badge-btn"
                                                },
                                                title: "New column key constraint",
                                                onclick: move |_| new_er_col_key.set(next_er_key(new_er_col_key())),
                                                "{new_er_col_key().map_or(\"·\", ErKeyKind::badge)}"
                                              }
                                              div {
                                                class: "flex-1 min-w-0",
                                                Input {
                                                  value: new_er_col_name(),
                                                  placeholder: "column".to_owned(),
                                                  size: InputSize::Sm,
                                                  "aria-label": "New column name",
                                                  "data-testid": "er-add-col-name",
                                                  on_value_change: move |v| new_er_col_name.set(v),
                                                  oncompositionstart: move |_| ime_composing.set(true),
                                                  oncompositionend: move |_| ime_composing.set(false),
                                                  onkeydown: move |e: KeyboardEvent| {
                                                    if e.key() == Key::Enter && !ime_composing() {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      let cname = new_er_col_name();
                                                      let ctype = new_er_col_type();
                                                      if workspace
                                                        .write()
                                                        .add_er_column(
                                                          &id_add_col_enter,
                                                          ErColumn {
                                                            name: cname,
                                                            data_type: ctype,
                                                            key: new_er_col_key(),
                                                            nullable: false,
                                                            note: None,
                                                          },
                                                        )
                                                        .unwrap_or(false)
                                                      {
                                                        new_er_col_name.set(String::new());
                                                        ctx.sync_peers_to_js(&workspace.read());
                                                      }
                                                      return;
                                                    }
                                                    stop_text_input_shortcut_bubble(&e);
                                                  },
                                                }
                                              }
                                              div {
                                                class: "flex-1 min-w-0",
                                                Input {
                                                  value: new_er_col_type(),
                                                  placeholder: "type".to_owned(),
                                                  size: InputSize::Sm,
                                                  "aria-label": "New column data type",
                                                  "data-testid": "er-add-col-type",
                                                  on_value_change: move |v| new_er_col_type.set(v),
                                                  onkeydown: move |e: KeyboardEvent| stop_text_input_shortcut_bubble(&e),
                                                }
                                              }
                                              Button {
                                                variant: ButtonVariant::Outline,
                                                size: ButtonSize::Xs,
                                                "data-testid": "er-add-col-btn",
                                                onclick: move |_| {
                                                  let cname = new_er_col_name();
                                                  let ctype = new_er_col_type();
                                                  if workspace
                                                    .write()
                                                    .add_er_column(
                                                      &id_add_col,
                                                      ErColumn {
                                                        name: cname,
                                                        data_type: ctype,
                                                        key: new_er_col_key(),
                                                        nullable: false,
                                                        note: None,
                                                      },
                                                    )
                                                    .unwrap_or(false)
                                                  {
                                                    new_er_col_name.set(String::new());
                                                    ctx.sync_peers_to_js(&workspace.read());
                                                  }
                                                },
                                                "+"
                                              }
                                            }
                                          }
                                        }
                                      }
                                    }
                                  }
                                }
                                div {
                                  class: "studio-field-grid",
                                  onkeydown: move |e: KeyboardEvent| stop_text_input_shortcut_bubble(&e),
                                  div {
                                    label { class: "studio-kv-label", {locale.t("Offset X (px)", "X 偏移 (px)")} }
                                    NumberInput {
                                      value: node_ov.dx,
                                      step: 8.0,
                                      size: NumberInputSize::Sm,
                                      "aria-label": locale.t("Node offset X", "节点 X 偏移"),
                                      on_value_change: move |next_dx| {
                                        let mut updated = {
                                          workspace
                                            .read()
                                            .doc
                                            .overrides
                                            .nodes
                                            .get(&id_dx_change)
                                            .cloned()
                                            .unwrap_or_default()
                                        };
                                        updated.dx = next_dx;
                                        if workspace.write().preview_node_override(&id_dx_change, updated).is_ok() {
                                          ctx.sync_peers_to_js(&workspace.read());
                                        }
                                      },
                                      on_value_commit: move |next_dx| {
                                        let mut updated = {
                                          workspace
                                            .read()
                                            .doc
                                            .overrides
                                            .nodes
                                            .get(&id_dx_commit)
                                            .cloned()
                                            .unwrap_or_default()
                                        };
                                        updated.dx = next_dx;
                                        if workspace.write().commit_node_override(&id_dx_commit, updated).is_ok() {
                                          ctx.sync_peers_to_js(&workspace.read());
                                        }
                                      },
                                    }
                                  }
                                  div {
                                    label { class: "studio-kv-label", {locale.t("Offset Y (px)", "Y 偏移 (px)")} }
                                    NumberInput {
                                      value: node_ov.dy,
                                      step: 8.0,
                                      size: NumberInputSize::Sm,
                                      "aria-label": locale.t("Node offset Y", "节点 Y 偏移"),
                                      on_value_change: move |next_dy| {
                                        let mut updated = {
                                          workspace
                                            .read()
                                            .doc
                                            .overrides
                                            .nodes
                                            .get(&id_dy_change)
                                            .cloned()
                                            .unwrap_or_default()
                                        };
                                        updated.dy = next_dy;
                                        if workspace.write().preview_node_override(&id_dy_change, updated).is_ok() {
                                          ctx.sync_peers_to_js(&workspace.read());
                                        }
                                      },
                                      on_value_commit: move |next_dy| {
                                        let mut updated = {
                                          workspace
                                            .read()
                                            .doc
                                            .overrides
                                            .nodes
                                            .get(&id_dy_commit)
                                            .cloned()
                                            .unwrap_or_default()
                                        };
                                        updated.dy = next_dy;
                                        if workspace.write().commit_node_override(&id_dy_commit, updated).is_ok() {
                                          ctx.sync_peers_to_js(&workspace.read());
                                        }
                                      },
                                    }
                                  }
                                }
                                div {
                                  onkeydown: move |e: KeyboardEvent| stop_text_input_shortcut_bubble(&e),
                                  label { class: "studio-kv-label", {locale.t("Override Width (px)", "覆盖宽度 (px)")} }
                                  NumberInput {
                                    value: cur_w,
                                    min: Some(88.0),
                                    max: Some(640.0),
                                    step: 8.0,
                                    size: NumberInputSize::Sm,
                                    "aria-label": locale.t("Node width override", "节点覆盖宽度"),
                                    on_value_change: move |next_w| {
                                      let mut updated = {
                                        workspace
                                          .read()
                                          .doc
                                          .overrides
                                          .nodes
                                          .get(&id_w_change)
                                          .cloned()
                                          .unwrap_or_default()
                                      };
                                      updated.width = Some(next_w);
                                      if workspace.write().preview_node_override(&id_w_change, updated).is_ok() {
                                        ctx.sync_peers_to_js(&workspace.read());
                                      }
                                    },
                                    on_value_commit: move |next_w| {
                                      let mut updated = {
                                        workspace
                                          .read()
                                          .doc
                                          .overrides
                                          .nodes
                                          .get(&id_w_commit)
                                          .cloned()
                                          .unwrap_or_default()
                                      };
                                      updated.width = Some(next_w);
                                      if workspace.write().commit_node_override(&id_w_commit, updated).is_ok() {
                                        ctx.sync_peers_to_js(&workspace.read());
                                      }
                                    },
                                  }
                                }
                                if doc_kind_enum == DiagramKind::Mindmap {
                                  div {
                                    class: "studio-field-row",
                                    span { class: "text-xs", {locale.t("Collapse Subtree", "折叠子树")} }
                                    Switch {
                                      checked: is_collapsed,
                                      size: SwitchSize::Sm,
                                      "aria-label": locale.t("Collapse mindmap subtree", "折叠思维导图子树"),
                                      on_checked_change: move |_| {
                                        if workspace.write().toggle_node_collapsed(&id_col).is_ok() {
                                          ctx.sync_peers_to_js(&workspace.read());
                                        }
                                      },
                                    }
                                  }
                                }
                                {
                                  let id_tone_reset = sel_id.clone();
                                  let active_node_tone = node_ov.tone;
                                  rsx! {
                                    div {
                                      class: "studio-field-row",
                                      span { class: "studio-kv-label", {locale.t("Node Color Tone", "节点色系")} }
                                      if active_node_tone.is_some() {
                                        Button {
                                          variant: ButtonVariant::Ghost,
                                          size: ButtonSize::Xs,
                                          onclick: move |_| {
                                            if workspace.write().set_node_tone(&id_tone_reset, None).is_ok() {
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
                                      "aria-label": locale.t("Node color tone", "节点色系"),
                                      for tone in Tone::ALL {
                                        {
                                          let id_t = sel_id.clone();
                                          let dot_color = resolved_doc_theme.tone(tone).accent.clone();
                                          let is_active = active_node_tone == Some(tone);
                                          let tlabel = i18n::tone_label(locale, tone);
                                          rsx! {
                                            ColorSwatch {
                                              key: "node-tone-{tone.as_str()}",
                                              color: dot_color,
                                              label: Some(tlabel.to_owned()),
                                              selected: is_active,
                                              class: "justify-center px-1.5 py-0.5 gap-1 text-[11px]",
                                              title: format!("{}{tlabel}", locale.t("Set node color to ", "设置节点色系为：")),
                                              "aria-label": format!("{}{tlabel}", locale.t("Set node color to ", "设置节点色系为：")),
                                              "data-testid": "node-tone-{tone.as_str()}",
                                              onclick: move |_| {
                                                let next = if is_active { None } else { Some(tone) };
                                                if workspace.write().set_node_tone(&id_t, next).is_ok() {
                                                  ctx.sync_peers_to_js(&workspace.read());
                                                }
                                              },
                                            }
                                          }
                                        }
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
                                      if workspace.write().reset_node_override(&id_rst).unwrap_or(false) {
                                        ctx.sync_peers_to_js(&workspace.read());
                                        ctx.push_notice(
                                          locale.t("Node Reset", "已重置节点"),
                                          if locale.is_zh() {
                                            format!("已清除节点 {id_rst} 的视觉覆写。")
                                          } else {
                                            format!("Cleared override for {id_rst}.")
                                          },
                                          NoticeLevel::Info,
                                        );
                                      }
                                    },
                                    {locale.t("Reset Node", "重置节点")}
                                  }
                                }
                                {
                                  let from_node = sel.id.clone();
                                  let allow_self = matches!(
                                    doc_kind_enum,
                                    DiagramKind::Sequence
                                      | DiagramKind::Flowchart
                                      | DiagramKind::Class
                                      | DiagramKind::State
                                      | DiagramKind::C4
                                  );
                                  let target_options: Vec<(String, String)> = connectable_nodes
                                    .iter()
                                    .filter(|(nid, _)| allow_self || nid != &from_node)
                                    .cloned()
                                    .collect();
                                  let cur_target = connect_target();
                                  let resolved_target = if target_options
                                    .iter()
                                    .any(|(nid, _)| nid == &cur_target)
                                  {
                                    cur_target
                                  } else {
                                    target_options
                                      .first()
                                      .map(|(nid, _)| nid.clone())
                                      .unwrap_or_default()
                                  };
                                  let connect_to_now = resolved_target.clone();
                                  let connect_from_now = from_node.clone();
                                  let style_options = quick_connect_style_options(doc_kind_enum, locale);
                                  let cur_style = connect_style();
                                  let resolved_style_key = if style_options
                                    .iter()
                                    .any(|(k, _)| *k == cur_style.as_str())
                                  {
                                    cur_style
                                  } else {
                                    style_options
                                      .first()
                                      .map(|(k, _)| (*k).to_owned())
                                      .unwrap_or_default()
                                  };
                                  let resolved_style_for_btn = resolved_style_key.clone();
                                  rsx! {
                                    div {
                                      class: "studio-section-card mt-1",
                                      div { class: "studio-field-label", {locale.t("Quick Connect", "快速连线")} }
                                      if target_options.is_empty() {
                                        div {
                                          class: "text-xs text-muted-foreground",
                                          {locale.t("Add another node to connect.", "请先添加其他节点后再连线。")}
                                        }
                                      } else {
                                        div {
                                          class: "flex flex-col gap-1.5",
                                          NativeSelect {
                                            id: "studio-connect-target-select".to_owned(),
                                            size: NativeSelectSize::Sm,
                                            "aria-label": locale.t("Connect target node", "目标连接节点"),
                                            "data-testid": "inspector-connect-target",
                                            on_value_change: move |v: String| connect_target.set(v),
                                            for (tid, tlabel) in &target_options {
                                              NativeSelectOption {
                                                key: "{tid}",
                                                value: tid.clone(),
                                                selected: resolved_target == *tid,
                                                "{tlabel} ({tid})"
                                              }
                                            }
                                          }
                                          NativeSelect {
                                            size: NativeSelectSize::Sm,
                                            "aria-label": locale.t("New connection line type", "新建连线类型"),
                                            "data-testid": "inspector-connect-style",
                                            on_value_change: move |v: String| connect_style.set(v),
                                            for (skey, slabel) in &style_options {
                                              NativeSelectOption {
                                                key: "{skey}",
                                                value: (*skey).to_owned(),
                                                selected: resolved_style_key == *skey,
                                                "{slabel}"
                                              }
                                            }
                                          }
                                          div {
                                            class: "flex items-center gap-1.5",
                                            div {
                                              class: "flex-1 min-w-0",
                                              onkeydown: move |e: KeyboardEvent| {
                                                stop_text_input_shortcut_bubble(&e);
                                              },
                                              Input {
                                                value: connect_label(),
                                                placeholder: locale.t("Optional label...", "可选连线标签…").to_owned(),
                                                size: InputSize::Sm,
                                                "aria-label": locale.t("New edge label", "新建连线标签"),
                                                "data-testid": "inspector-connect-label",
                                                on_value_change: move |v| connect_label.set(v),
                                              }
                                            }
                                            Button {
                                              variant: ButtonVariant::Outline,
                                              size: ButtonSize::Xs,
                                              "data-testid": "inspector-connect-btn",
                                              onclick: move |_| {
                                                let lbl = connect_label();
                                                let lbl_opt = (!lbl.trim().is_empty()).then_some(lbl);
                                                let edge_style = parse_quick_connect_style(
                                                  doc_kind_enum,
                                                  &resolved_style_for_btn,
                                                );
                                                ctx.do_connect_nodes(
                                                  connect_from_now.clone(),
                                                  connect_to_now.clone(),
                                                  lbl_opt,
                                                  edge_style,
                                                );
                                              },
                                              {locale.t("Connect", "连线")}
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
                                        "data-testid": "inspector-duplicate-btn",
                                        onclick: move |_| ctx.do_duplicate_selected(),
                                        {locale.t("Duplicate ⌘D", "复制 ⌘D")}
                                      }
                                      Button {
                                        variant: ButtonVariant::Outline,
                                        size: ButtonSize::Xs,
                                        "data-testid": "inspector-add-node-btn",
                                        onclick: move |_| ctx.do_add_node(),
                                        {locale.t("+ Add Node", "+ 添加节点")}
                                      }
                                    }
                                    if !selected_incident_edges.is_empty() {
                                      {
                                        let disc_node_id = sel.id.clone();
                                        let inc_count = selected_incident_edges.len();
                                        rsx! {
                                          div {
                                            class: "studio-section-card mt-1",
                                            "data-testid": "inspector-connected-edges",
                                            div {
                                              class: "studio-field-row",
                                              span {
                                                class: "studio-field-label",
                                                {format!("{} ({inc_count})", locale.t("Connected Edges", "关联连线"))}
                                              }
                                              if inc_count >= 2 {
                                                Button {
                                                  variant: ButtonVariant::Ghost,
                                                  size: ButtonSize::Xs,
                                                  "data-testid": "btn-disconnect-all-edges",
                                                  onclick: move |_| ctx.do_disconnect_node_edges(disc_node_id.clone()),
                                                  {locale.t("Disconnect All", "全部断开")}
                                                }
                                              }
                                            }
                                            div {
                                              class: "studio-incident-list",
                                              for (idx, edge_info) in selected_incident_edges.iter().enumerate() {
                                                {
                                                  let ek_sel = edge_info.key.clone();
                                                  let ek_rev = edge_info.key.clone();
                                                  let ek_del = edge_info.key.clone();
                                                  let dir_glyph = if edge_info.outgoing { "→" } else { "←" };
                                                  let peer_display = strip_display_backticks(&edge_info.other_label);
                                                  let lbl_suffix = edge_info
                                                    .label
                                                    .as_deref()
                                                    .map(|l| format!(" · {}", strip_display_backticks(l)))
                                                    .unwrap_or_default();
                                                  let row_title = format!("{}: {} {} {}", edge_info.key, edge_info.from_id, dir_glyph, edge_info.to_id);
                                                  rsx! {
                                                    div {
                                                      key: "inc-{idx}-{edge_info.key}",
                                                      class: "studio-incident-row",
                                                      button {
                                                        r#type: "button",
                                                        class: "studio-incident-link",
                                                        title: "{row_title}",
                                                        onclick: move |_| {
                                                          let next_sel = EntitySelection {
                                                            id: ek_sel.clone(),
                                                            kind: EntityKind::Edge,
                                                          };
                                                          workspace.write().set_single_selection(Some(next_sel.clone()));
                                                          ctx.sync_selection_to_js(Some(&next_sel));
                                                        },
                                                        span { class: "studio-incident-dir", "{dir_glyph}" }
                                                        span { class: "truncate", "{peer_display}{lbl_suffix}" }
                                                      }
                                                      if edge_info.from_id != edge_info.to_id {
                                                        button {
                                                          r#type: "button",
                                                          class: "studio-incident-icon-btn",
                                                          title: locale.t("Reverse edge direction", "反转连线方向"),
                                                          "aria-label": format!("{} {}", locale.t("Reverse edge", "反转连线"), edge_info.key),
                                                          "data-testid": "btn-reverse-edge-{idx}",
                                                          onclick: move |_| ctx.do_reverse_edge(ek_rev.clone()),
                                                          "⇄"
                                                        }
                                                      }
                                                      button {
                                                        r#type: "button",
                                                        class: "studio-incident-icon-btn is-danger",
                                                        title: locale.t(
                                                          "Disconnect (delete edge without moving nodes)",
                                                          "断开连线（删除连线且保持节点不动）",
                                                        ),
                                                        "aria-label": format!("{} {}", locale.t("Disconnect edge", "断开连线"), edge_info.key),
                                                        "data-testid": "btn-disconnect-edge-{idx}",
                                                        onclick: move |_| {
                                                          ctx.do_delete_entity(EntitySelection {
                                                            id: ek_del.clone(),
                                                            kind: EntityKind::Edge,
                                                          });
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
                                      }
                                    }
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
                                        {locale.t("Delete Node", "删除节点")}
                                      }
                                    }
                                  }
                                }
  }
}
