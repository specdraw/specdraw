//! Right Studio pane wrapper (`Tabs`) and Entity / Document Inspector tab body.

#![allow(unused_imports, unused_mut)]

use dioxus::prelude::*;
use dioxus_shadcn::{
  AlertDialog, AlertDialogAction, AlertDialogActionVariant, AlertDialogCancel, AlertDialogContent,
  AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogOverlay,
  AlertDialogTitle, Badge, BadgeSize, BadgeStyle, BadgeVariant, Button, ButtonSize, ButtonVariant,
  ColorPicker, ColorPickerSize, ColorSwatch, Command, CommandEmpty, CommandGroup, CommandInput,
  CommandItem, CommandLabel, CommandList, CommandShortcut, ContextMenu, ContextMenuContent,
  ContextMenuItem, ContextMenuLabel, ContextMenuSeparator, Dialog, DialogContent,
  DialogDescription, DialogOverlay, DialogTitle, Input, InputSize, Kbd, KbdSize, Menubar,
  MenubarContent, MenubarItem, MenubarMenu, MenubarSeparator, MenubarShortcut, MenubarSub,
  MenubarSubContent, MenubarSubTrigger, MenubarTrigger, NativeSelect, NativeSelectOption,
  NativeSelectSize, NumberInput, NumberInputSize, Switch, SwitchSize, Tabs, TabsContent, TabsList,
  TabsTrigger, TabsVariant, Toolbar, ToolbarButton, ToolbarGroup, ToolbarSeparator, ToolbarToggle,
  Tree,
};
use specdraw_core::diagnostics::{DiagnosticCode, Severity};
use specdraw_core::ir::{
  ArchShape, C4ElementKind, C4Level, Cardinality, ClassMember, ClassRelationKind, ClassStereotype,
  Corridor, DiagramKind, EdgeKind, EdgeLineStyle, EdgeMarker, ErColumn, ErKeyKind, FlowDirection,
  FlowShape, GanttTaskStatus, GanttTickUnit, MessageKind, MindmapLayout, MindmapSide,
  ParticipantKind, Side, StateKind, ThemeConfig, ThemePreset, Tone, Visibility,
};
use specdraw_core::theme::ResolvedTheme;

use crate::highlight;
use crate::i18n::{self, UiLocale};
use crate::preferences::{
  CodeFontPreset, LocalePreference, MAX_CODE_FONT_SIZE_PX, MIN_CODE_FONT_SIZE_PX, UiAppearance,
  default_preferences_store_path,
};
use crate::recent::{clear_recent_files, format_recent_label};
use crate::state::{
  BuiltInSample, ClassMemberSlot, CommandAction, DiagramLayoutConfig, EdgeSemantics, EntityKind,
  EntitySelection, ExportThemeMode, FlowPreviewMode, NewEdgeStyle, NodeAlignKind,
  NodeDistributeAxis, NodeSemantics, NoticeLevel, SourceFormat, ThemeTokenField, filter_outline,
  rank_command_actions,
};
use crate::ui::widgets::*;
use crate::ui::{
  CanvasContextMenuState, MERMAID_SAMPLE_CLASS, MERMAID_SAMPLE_ER, MERMAID_SAMPLE_FLOW,
  MERMAID_SAMPLE_MINDMAP, MERMAID_SAMPLE_SEQ, MERMAID_SAMPLE_STATE, PendingReplaceAction, STAGE_ID,
  StudioCtx,
};
use crate::viewport::ViewportCommand;

use crate::ui::export_panel::ExportTabBody;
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

  if (ctx.right_collapsed)() {
    return rsx! {};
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
  let mut ctx = use_context::<StudioCtx>();
  let mut gantt_today_draft = use_signal(String::new);
  let mut last_synced_gantt_today = use_signal(|| Option::<String>::None);
  if (ctx.right_collapsed)() || (ctx.right_tab)() != "inspector" {
    return rsx! {};
  }
  let mut workspace = ctx.workspace;
  let mut connect_target = ctx.connect_target;
  let mut connect_label = ctx.connect_label;
  let mut connect_style = ctx.connect_style;
  let mut edge_from_card_draft = ctx.edge_from_card_draft;
  let mut edge_to_card_draft = ctx.edge_to_card_draft;
  let mut edge_state_action_draft = ctx.edge_state_action_draft;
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
  let mut show_more_start_markers = ctx.show_more_start_markers;
  let mut show_more_end_markers = ctx.show_more_end_markers;
  let mut doc_title_draft = ctx.doc_title_draft;
  let mut entity_label_draft = ctx.entity_label_draft;
  let mut entity_subtitle_draft = ctx.entity_subtitle_draft;
  let mut ime_composing = ctx.ime_composing;
  let locale = ctx.locale();
  let ws_read = ctx.workspace.read();
  let doc_title = ws_read.doc.meta.title.clone();
  let doc_kind_enum = ws_read.doc.kind();
  let resolved_doc_theme = ResolvedTheme::resolve(&ws_read.doc.theme);
  let selected_entity = ws_read.selected.clone();
  let multi_selected_ids = ws_read.multi_selected_nodes.clone();
  let can_delete_selected = selected_entity
    .as_ref()
    .is_some_and(|sel| ws_read.can_delete_entity(sel));
  let selected_text_fields = selected_entity
    .as_ref()
    .and_then(|sel| ws_read.entity_text_fields(sel));
  let selected_bounds = selected_entity
    .as_ref()
    .and_then(|sel| ws_read.entity_bounds(&sel.id));
  let selected_node_ov = selected_entity
    .as_ref()
    .filter(|s| s.kind == EntityKind::Node)
    .map(|s| {
      ws_read
        .doc
        .overrides
        .nodes
        .get(&s.id)
        .cloned()
        .unwrap_or_default()
    });
  let selected_edge_ov = selected_entity
    .as_ref()
    .filter(|s| s.kind == EntityKind::Edge)
    .map(|s| {
      ws_read
        .doc
        .overrides
        .edges
        .get(&s.id)
        .cloned()
        .unwrap_or_default()
    });
  let selected_edge_semantics = selected_entity
    .as_ref()
    .filter(|s| s.kind == EntityKind::Edge)
    .and_then(|s| ws_read.edge_semantics(&s.id));
  let selected_edge_visual = selected_entity
    .as_ref()
    .filter(|s| s.kind == EntityKind::Edge)
    .and_then(|s| ws_read.edge_visual_style(&s.id));
  let selected_node_semantics = selected_entity
    .as_ref()
    .filter(|s| s.kind == EntityKind::Node)
    .and_then(|s| ws_read.node_semantics(&s.id));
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
  let connectable_nodes = ws_read.connectable_node_options();
  let selected_incident_edges = selected_entity
    .as_ref()
    .filter(|s| s.kind == EntityKind::Node)
    .map(|s| ws_read.incident_edges(&s.id))
    .unwrap_or_default();
  drop(ws_read);

  rsx! {
                  div {
                    class: "studio-pane-stack",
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

                  div {
                    class: "studio-section",
                    div { class: "studio-section-title", {locale.t("Selection", "当前选中")} }
                    if multi_selected_ids.len() >= 2 {
                      {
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
                    } else if let Some(sel) = &selected_entity {
                      {
                        let sel_id = sel.id.clone();
                        let sel_id_focus = sel_id.clone();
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

                          if let Some(node_ov) = &selected_node_ov {
                            {
                              let id_dx_change = sel_id.clone();
                              let id_dx_commit = sel_id.clone();
                              let id_dy_change = sel_id.clone();
                              let id_dy_commit = sel_id.clone();
                              let id_w_change = sel_id.clone();
                              let id_w_commit = sel_id.clone();
                              let id_col = sel_id.clone();
                              let id_rst = sel_id.clone();
                              let cur_w = node_ov.width.unwrap_or_else(|| {
                                selected_bounds.map_or(160.0, |r| r.w)
                              });
                              let is_collapsed = node_ov.collapsed.unwrap_or(false);
                              let node_sem_snapshot = selected_node_semantics.clone();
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
                          } else if let Some(edge_ov) = &selected_edge_ov {
                            {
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
