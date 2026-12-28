//! Top application Menubar, file telemetry pill, quick actions, and bottom status bar.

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
  ArchShape, Cardinality, ClassMember, ClassRelationKind, ClassStereotype, Corridor, DiagramKind,
  EdgeKind, EdgeLineStyle, EdgeMarker, ErColumn, ErKeyKind, FlowDirection, FlowShape, MessageKind,
  MindmapLayout, MindmapSide, ParticipantKind, Side, StateKind, ThemeConfig, ThemePreset, Tone,
  Visibility,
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
  NodeDistributeAxis, NodeSemantics, NoticeLevel, SingleExportFormat, SourceFormat,
  ThemeTokenField, filter_outline, rank_command_actions,
};
use crate::ui::widgets::*;
use crate::ui::{
  CanvasContextMenuState, MERMAID_SAMPLE_CLASS, MERMAID_SAMPLE_ER, MERMAID_SAMPLE_FLOW,
  MERMAID_SAMPLE_MINDMAP, MERMAID_SAMPLE_SEQ, MERMAID_SAMPLE_STATE, PendingReplaceAction, STAGE_ID,
  StudioCtx,
};
use crate::viewport::ViewportCommand;

#[component]
pub(crate) fn StudioTopbar() -> Element {
  let mut ctx = use_context::<StudioCtx>();
  let mut workspace = ctx.workspace;
  let mut right_collapsed = ctx.right_collapsed;
  let mut right_tab = ctx.right_tab;
  let mut show_grid = ctx.show_grid;
  let mut minimap_open = ctx.minimap_open;
  let mut flow_mode = ctx.flow_mode;
  let mut command_open = ctx.command_open;
  let mut shortcuts_open = ctx.shortcuts_open;
  let mut about_open = ctx.about_open;
  let mut recent_files = ctx.recent_files;
  let mut recent_store_sig = ctx.recent_store_sig;
  let locale = ctx.locale();
  let ws_read = ctx.workspace.read();
  let display_name = ws_read.display_name();
  let doc_kind_enum = ws_read.doc.kind();
  let doc_preset = ws_read.doc.theme.preset;
  let canvas_w = ws_read.rendered.width;
  let canvas_h = ws_read.rendered.height;
  let is_dirty = ws_read.dirty;
  let has_file = ws_read.file_path.is_some();
  let selected_entity = ws_read.selected.clone();
  let can_delete_selected = selected_entity
    .as_ref()
    .is_some_and(|sel| ws_read.can_delete_entity(sel));
  let report = ws_read.effective_report();
  let error_count = report.error_count;
  let warning_count = report.warning_count;
  let can_undo = ws_read.can_undo();
  let can_redo = ws_read.history.can_redo();
  let undo_label = ws_read.history.undo_label().map(str::to_owned);
  let redo_label = ws_read.history.redo_label().map(str::to_owned);
  let is_node_selected = selected_entity
    .as_ref()
    .is_some_and(|s| s.kind == EntityKind::Node);
  let has_positional_overrides = ws_read.has_positional_overrides();
  let is_diff_mode = ws_read.is_diff_mode();
  drop(ws_read);

  let recent_snapshot = (ctx.recent_files)();
  let left_is_collapsed = (ctx.left_collapsed)();
  let right_is_collapsed = (ctx.right_collapsed)();
  let zen_active = left_is_collapsed && right_is_collapsed;

  rsx! {
      header {
        class: "studio-topbar",
        div {
          class: "studio-topbar-left",
          div {
            class: "studio-brand-wrap",
            span {
              class: "studio-brand-mark",
              "aria-hidden": "true",
              "data-testid": "studio-brand-mark",
              svg {
                width: "22",
                height: "22",
                view_box: "0 0 1024 1024",
                fill: "none",
                defs {
                  linearGradient {
                    id: "sd-topbar-bg",
                    x1: "120",
                    y1: "48",
                    x2: "904",
                    y2: "976",
                    gradient_units: "userSpaceOnUse",
                    stop { offset: "0%", stop_color: "#1E293B" }
                    stop { offset: "48%", stop_color: "#0F172A" }
                    stop { offset: "100%", stop_color: "#080D1A" }
                  }
                  linearGradient {
                    id: "sd-topbar-sky",
                    x1: "440",
                    y1: "196",
                    x2: "840",
                    y2: "372",
                    gradient_units: "userSpaceOnUse",
                    stop { offset: "0%", stop_color: "#38BDF8" }
                    stop { offset: "100%", stop_color: "#0284C7" }
                  }
                  linearGradient {
                    id: "sd-topbar-coral",
                    x1: "240",
                    y1: "284",
                    x2: "784",
                    y2: "740",
                    gradient_units: "userSpaceOnUse",
                    stop { offset: "0%", stop_color: "#FB923C" }
                    stop { offset: "100%", stop_color: "#EA580C" }
                  }
                }
                rect { x: "32", y: "32", width: "960", height: "960", rx: "224", fill: "url(#sd-topbar-bg)" }
                rect {
                  x: "40",
                  y: "40",
                  width: "944",
                  height: "944",
                  rx: "216",
                  fill: "none",
                  stroke: "#64748B",
                  stroke_width: "22",
                  stroke_opacity: "0.45",
                }
                path {
                  d: "M 440 284 H 304 A 64 64 0 0 0 240 348 V 448 A 64 64 0 0 0 304 512 H 720 A 64 64 0 0 1 784 576 V 676 A 64 64 0 0 1 720 740 H 672",
                  fill: "none",
                  stroke: "url(#sd-topbar-coral)",
                  stroke_width: "76",
                  stroke_linecap: "butt",
                  stroke_linejoin: "round",
                }
                polygon { points: "598,740 676,684 676,796", fill: "#EA580C" }
                rect { x: "440", y: "196", width: "400", height: "176", rx: "44", fill: "url(#sd-topbar-sky)" }
                rect { x: "502", y: "254", width: "204", height: "28", rx: "14", fill: "#F0F9FF" }
                rect { x: "502", y: "302", width: "128", height: "20", rx: "10", fill: "#BAE6FD", opacity: "0.8" }
                circle { cx: "440", cy: "284", r: "28", fill: "#0F172A", stroke: "#FB923C", stroke_width: "14" }
                rect { x: "184", y: "652", width: "400", height: "176", rx: "44", fill: "#F8FAFC" }
                rect { x: "242", y: "710", width: "196", height: "28", rx: "14", fill: "#0F172A" }
                rect { x: "242", y: "758", width: "132", height: "20", rx: "10", fill: "#64748B", opacity: "0.72" }
                circle { cx: "516", cy: "724", r: "18", fill: "#0EA5E9" }
              }
            }
            span { class: "studio-brand", "SpecDraw" }
          }
          Menubar {
            class: "h-7 border-none bg-transparent p-0 gap-0.5",
            "aria-label": locale.t("SpecDraw application menu", "SpecDraw 应用菜单"),

            MenubarMenu {
              value: "file".to_owned(),
              MenubarTrigger { {locale.t("File", "文件")} }
              MenubarContent {
                MenubarItem {
                  onclick: move |_| ctx.request_replace_action(PendingReplaceAction::OpenNewDialog),
                  {locale.t("New Diagram...", "新建图表…")}
                  MenubarShortcut { "⌘N" }
                }
                MenubarItem {
                  onclick: move |_| ctx.request_replace_action(PendingReplaceAction::OpenFileDialog),
                  {locale.t("Open File...", "打开文件…")}
                  MenubarShortcut { "⌘O" }
                }
                MenubarSub {
                  MenubarSubTrigger { {locale.t("Open Recent", "最近打开")} }
                  MenubarSubContent {
                    if recent_snapshot.is_empty() {
                      MenubarItem {
                        disabled: true,
                        {locale.t("No Recent Files", "暂无最近文件")}
                      }
                    } else {
                      for path in recent_snapshot.iter() {
                        {
                          let target_path = path.clone();
                          let label = format_recent_label(path);
                          let full_path = path.display().to_string();
                          rsx! {
                            MenubarItem {
                              key: "{full_path}",
                              onclick: move |_| {
                                ctx.request_replace_action(PendingReplaceAction::OpenPath(
                                  target_path.clone(),
                                ));
                              },
                              span {
                                class: "truncate",
                                title: "{full_path}",
                                "{label}"
                              }
                            }
                          }
                        }
                      }
                      MenubarSeparator {}
                      MenubarItem {
                        destructive: true,
                        onclick: move |_| {
                          let store = recent_store_sig.peek().clone();
                          let _ = clear_recent_files(store.as_deref());
                          recent_files.set(Vec::new());
                          ctx.push_notice(
                            locale.t("Recent Files Cleared", "已清空最近打开记录"),
                            locale
                              .t(
                                "Removed all entries from Open Recent.",
                                "已移除「最近打开」中的全部历史路径。",
                              )
                              .to_owned(),
                            NoticeLevel::Info,
                          );
                        },
                        {locale.t("Clear Recent Files", "清空最近文件")}
                      }
                    }
                  }
                }
                MenubarItem {
                  onclick: move |_| ctx.do_save(),
                  {locale.t("Save", "保存")}
                  MenubarShortcut { "⌘S" }
                }
                MenubarItem {
                  onclick: move |_| ctx.do_save_as(),
                  {locale.t("Save As...", "另存为…")}
                  MenubarShortcut { "⇧⌘S" }
                }
                MenubarItem {
                  disabled: !has_file,
                  onclick: move |_| ctx.do_reload_from_disk(),
                  {locale.t("Reload from Disk", "从磁盘重载")}
                  MenubarShortcut { "⌘R" }
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| ctx.open_settings_dialog(),
                  {locale.t("Settings…", "设置…")}
                  MenubarShortcut { "⌘," }
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| ctx.request_replace_action(PendingReplaceAction::OpenMermaidDialog),
                  {locale.t("Import Source...", "导入外部源码…")}
                  MenubarShortcut { "⇧⌘M" }
                }
                MenubarItem {
                  onclick: move |_| ctx.do_copy_png(),
                  {locale.t("Copy PNG Image", "拷贝 PNG 图片")}
                  MenubarShortcut { "⇧⌘C" }
                }
                MenubarItem {
                  onclick: move |_| ctx.do_copy_svg(),
                  {locale.t("Copy Pure SVG", "拷贝纯 SVG")}
                  MenubarShortcut { "⌥⌘C" }
                }
                MenubarItem {
                  onclick: move |_| ctx.do_copy_ir(),
                  {locale.t("Copy IR Source", "拷贝 IR 源码")}
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| ctx.do_export_single_as(SingleExportFormat::Svg),
                  {locale.t("Export SVG As...", "导出 SVG 为…")}
                }
                MenubarItem {
                  onclick: move |_| ctx.do_export_single_as(SingleExportFormat::Png),
                  {locale.t("Export PNG As...", "导出 PNG 为…")}
                }
                MenubarItem {
                  onclick: move |_| ctx.do_export_single_as(SingleExportFormat::Pdf),
                  {locale.t("Export PDF As...", "导出 PDF 为…")}
                }
                MenubarItem {
                  onclick: move |_| ctx.do_export_single_as(SingleExportFormat::Pptx),
                  {locale.t("Export Editable PPTX As...", "导出可编辑 PPTX 为…")}
                }
                MenubarItem {
                  onclick: move |_| {
                    right_tab.set("export".to_owned());
                    ctx.do_export_bundle();
                  },
                  {locale.t("Export Bundle", "批量导出")}
                  MenubarShortcut { "⇧⌘E" }
                }
                MenubarSeparator {}
                for sample in BuiltInSample::ALL {
                  MenubarItem {
                    onclick: move |_| ctx.request_replace_action(PendingReplaceAction::SwitchSample(sample)),
                    {format!("{}{}", locale.t("Open Sample: ", "打开示例："), i18n::sample_label(locale, sample))}
                  }
                }
              }
            }

            MenubarMenu {
              value: "edit".to_owned(),
              MenubarTrigger { {locale.t("Edit", "编辑")} }
              MenubarContent {
                MenubarItem {
                  disabled: !can_undo,
                  onclick: move |_| ctx.do_undo(),
                  if let Some(lbl) = &undo_label {
                    {format!("{}{lbl}", locale.t("Undo: ", "撤销："))}
                  } else {
                    {locale.t("Undo", "撤销")}
                  }
                  MenubarShortcut { "⌘Z" }
                }
                MenubarItem {
                  disabled: !can_redo,
                  onclick: move |_| ctx.do_redo(),
                  if let Some(lbl) = &redo_label {
                    {format!("{}{lbl}", locale.t("Redo: ", "重做："))}
                  } else {
                    {locale.t("Redo", "重做")}
                  }
                  MenubarShortcut { "⇧⌘Z" }
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| ctx.do_add_node(),
                  {locale.t("Add Node", "添加节点")}
                }
                MenubarItem {
                  disabled: !is_node_selected,
                  onclick: move |_| ctx.do_duplicate_selected(),
                  {locale.t("Duplicate Selected", "复制选中节点")}
                  MenubarShortcut { "⌘D" }
                }
                MenubarItem {
                  disabled: !is_node_selected,
                  onclick: move |_| {
                    let nid = workspace
                      .read()
                      .selected
                      .as_ref()
                      .filter(|s| s.kind == EntityKind::Node)
                      .map(|s| s.id.clone());
                    if let Some(id) = nid {
                      ctx.do_start_connect_mode(id);
                    }
                  },
                  {locale.t("Connect from Selected", "从选中节点开始连线")}
                  MenubarShortcut { "C" }
                }
                MenubarItem {
                  disabled: !is_node_selected,
                  onclick: move |_| {
                    right_collapsed.set(false);
                    right_tab.set("inspector".to_owned());
                    focus_connect_select();
                  },
                  {locale.t("Connect Selected to…", "将选中节点连至…")}
                }
                MenubarItem {
                  disabled: !has_positional_overrides,
                  onclick: move |_| ctx.do_auto_layout(),
                  {locale.t("Auto-Layout Diagram", "自动重排图表")}
                }
                MenubarSeparator {}
                MenubarItem {
                  disabled: !can_delete_selected,
                  destructive: true,
                  onclick: move |_| {
                    if let Some(sel) = workspace.read().selected.clone() {
                      ctx.do_delete_entity(sel);
                    }
                  },
                  {locale.t("Delete Selected", "删除选中图元")}
                  MenubarShortcut { "⌫" }
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| ctx.do_prune_orphans(),
                  {locale.t("Prune Orphan Overrides", "清理孤立视觉覆写")}
                }
                MenubarItem {
                  destructive: true,
                  onclick: move |_| ctx.do_reset_overrides(),
                  {locale.t("Reset All Overrides", "重置全部视觉覆写")}
                }
              }
            }

            MenubarMenu {
              value: "view".to_owned(),
              MenubarTrigger { {locale.t("View", "视图")} }
              MenubarContent {
                MenubarItem {
                  onclick: move |_| ctx.apply_fit(),
                  {locale.t("Fit Canvas", "适配画布")}
                  MenubarShortcut { "⌘0" }
                }
                MenubarItem {
                  onclick: move |_| ctx.apply_zoom_100(),
                  {locale.t("Reset Zoom (100%)", "重置缩放 (100%)")}
                }
                MenubarItem {
                  onclick: move |_| command_open.set(true),
                  {locale.t("Command Palette", "命令面板")}
                  MenubarShortcut { "⌘K" }
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| ctx.do_toggle_left_panel(),
                  if left_is_collapsed {
                    {locale.t("Show Left Sidebar", "显示左侧栏")}
                  } else {
                    {locale.t("Hide Left Sidebar", "收起左侧栏")}
                  }
                  MenubarShortcut { "⌘[" }
                }
                MenubarItem {
                  onclick: move |_| ctx.do_toggle_right_panel(),
                  if right_is_collapsed {
                    {locale.t("Show Right Inspector", "显示右侧检查器")}
                  } else {
                    {locale.t("Hide Right Inspector", "收起右侧检查器")}
                  }
                  MenubarShortcut { "⌘]" }
                }
                MenubarItem {
                  onclick: move |_| ctx.do_toggle_zen_mode(),
                  if zen_active {
                    {locale.t("Exit Zen Focus Mode", "退出专注模式")}
                  } else {
                    {locale.t("Zen Focus Mode", "专注模式")}
                  }
                  MenubarShortcut { "⌘\\" }
                }
                MenubarItem {
                  onclick: move |_| shortcuts_open.set(true),
                  {locale.t("Keyboard Shortcuts", "快捷键速查")}
                  MenubarShortcut { "?" }
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| ctx.set_show_grid_pref(!show_grid()),
                  if show_grid() {
                    {locale.t("Hide Dot Grid", "隐藏点阵网格")}
                  } else {
                    {locale.t("Show Dot Grid", "显示点阵网格")}
                  }
                }
                MenubarItem {
                  onclick: move |_| minimap_open.set(!minimap_open()),
                  if minimap_open() {
                    {locale.t("Hide Minimap", "隐藏缩略图")}
                  } else {
                    {locale.t("Show Minimap", "显示缩略图")}
                  }
                  MenubarShortcut { "M" }
                }
                MenubarSeparator {}
                for fm in FlowPreviewMode::ALL {
                  MenubarItem {
                    key: "{fm.as_str()}",
                    onclick: move |_| ctx.set_flow_mode_pref(fm),
                    if flow_mode() == fm {
                      {format!("✓ {}", i18n::flow_mode_label(locale, fm))}
                    } else {
                      {i18n::flow_mode_label(locale, fm)}
                    }
                  }
                }
                MenubarSeparator {}
                MenubarItem {
                  disabled: !has_file,
                  onclick: move |_| ctx.do_enter_diff_disk(),
                  span {
                    "data-testid": "menu-diff-disk",
                    {locale.t("Compare with Disk (Visual Diff)", "对比磁盘文件（架构 Diff）")}
                  }
                }
                MenubarItem {
                  disabled: !has_file,
                  onclick: move |_| ctx.do_enter_diff_git_head(),
                  span {
                    "data-testid": "menu-diff-git-head",
                    {locale.t("Compare with Git HEAD (Visual Diff)", "对比 Git HEAD（架构 Diff）")}
                  }
                }
                if is_diff_mode {
                  MenubarItem {
                    onclick: move |_| ctx.do_exit_diff(),
                    {locale.t("Exit Visual Diff Mode", "退出可视化对比模式")}
                  }
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| right_tab.set("lint".to_owned()),
                  {locale.t("Focus Lint Diagnostics", "查看质检诊断")}
                }
                MenubarItem {
                  onclick: move |_| ctx.open_settings_dialog(),
                  {locale.t("Settings…", "设置…")}
                  MenubarShortcut { "⌘," }
                }
              }
            }

            MenubarMenu {
              value: "theme".to_owned(),
              MenubarTrigger { {locale.t("Theme", "主题")} }
              MenubarContent {
                for preset in ThemePreset::ALL {
                  MenubarItem {
                    key: "{preset.as_str()}",
                    onclick: move |_| ctx.toggle_doc_theme(preset),
                    "{i18n::theme_preset_label(locale, preset)}"
                  }
                }
              }
            }

            MenubarMenu {
              value: "help".to_owned(),
              MenubarTrigger { {locale.t("Help", "帮助")} }
              MenubarContent {
                MenubarItem {
                  onclick: move |_| shortcuts_open.set(true),
                  {locale.t("Keyboard Shortcuts", "快捷键速查")}
                  MenubarShortcut { "?" }
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| about_open.set(true),
                  span {
                    "data-testid": "menu-open-about",
                    {locale.t("About SpecDraw", "关于 SpecDraw")}
                  }
                }
              }
            }
          }

          span { class: "studio-topbar-divider", "aria-hidden": "true" }

          span {
            class: "studio-file-chip",
            title: "{i18n::file_chip_label(locale, &display_name)}",
            span {
              class: if is_dirty { "studio-status-dot is-dirty" } else { "studio-status-dot" },
              "aria-hidden": "true",
            }
            span {
              class: "studio-file-chip-name",
              "{i18n::file_chip_label(locale, &display_name)}"
            }
          }
        }

        div {
          class: "studio-topbar-right",
          Button {
            variant: if left_is_collapsed { ButtonVariant::Soft } else { ButtonVariant::Ghost },
            size: ButtonSize::Xs,
            title: if left_is_collapsed {
              locale.t("Show Left Sidebar (⌘[)", "显示左侧栏 (⌘[)")
            } else {
              locale.t("Hide Left Sidebar (⌘[)", "收起左侧栏 (⌘[)")
            },
            "aria-label": locale.t("Toggle Left Sidebar", "切换左侧栏"),
            "aria-pressed": (!left_is_collapsed).to_string(),
            "data-testid": "btn-toggle-left-panel",
            onclick: move |_| ctx.do_toggle_left_panel(),
            svg {
              class: "size-3.5 shrink-0",
              width: "14",
              height: "14",
              "aria-hidden": "true",
              view_box: "0 0 24 24",
              fill: "none",
              stroke: "currentColor",
              stroke_width: "2",
              stroke_linecap: "round",
              stroke_linejoin: "round",
              rect { x: "3", y: "3", width: "18", height: "18", rx: "2" }
              path { d: "M9 3v18" }
            }
          }
          Button {
            variant: if right_is_collapsed { ButtonVariant::Soft } else { ButtonVariant::Ghost },
            size: ButtonSize::Xs,
            title: if right_is_collapsed {
              locale.t("Show Right Inspector (⌘])", "显示右侧检查器 (⌘])")
            } else {
              locale.t("Hide Right Inspector (⌘])", "收起右侧检查器 (⌘])")
            },
            "aria-label": locale.t("Toggle Right Inspector", "切换右侧检查器"),
            "aria-pressed": (!right_is_collapsed).to_string(),
            "data-testid": "btn-toggle-right-panel",
            onclick: move |_| ctx.do_toggle_right_panel(),
            svg {
              class: "size-3.5 shrink-0",
              width: "14",
              height: "14",
              "aria-hidden": "true",
              view_box: "0 0 24 24",
              fill: "none",
              stroke: "currentColor",
              stroke_width: "2",
              stroke_linecap: "round",
              stroke_linejoin: "round",
              rect { x: "3", y: "3", width: "18", height: "18", rx: "2" }
              path { d: "M15 3v18" }
            }
          }
          Button {
            variant: ButtonVariant::Outline,
            size: ButtonSize::Xs,
            class: "gap-1",
            title: locale.t("Create new diagram from starter template (⌘N)", "从标准模板新建图表 (⌘N)"),
            "data-testid": "btn-new-diagram",
            onclick: move |_| ctx.request_replace_action(PendingReplaceAction::OpenNewDialog),
            svg {
              class: "size-3 shrink-0",
              "aria-hidden": "true",
              view_box: "0 0 24 24",
              fill: "none",
              stroke: "currentColor",
              stroke_width: "2.2",
              stroke_linecap: "round",
              stroke_linejoin: "round",
              path { d: "M12 5v14" }
              path { d: "M5 12h14" }
            }
            span { {locale.t("New", "新建")} }
          }
          Button {
            variant: ButtonVariant::Soft,
            size: ButtonSize::Xs,
            class: "gap-1.5",
            title: locale.t(
              "Import Mermaid, SQL, Prisma, Docker Compose, Cargo, or OpenAPI source (⇧⌘M)",
              "导入 Mermaid、SQL、Prisma、Docker Compose、Cargo 或 OpenAPI 源码 (⇧⌘M)",
            ),
            "data-testid": "btn-import-mermaid",
            onclick: move |_| ctx.request_replace_action(PendingReplaceAction::OpenMermaidDialog),
            svg {
              class: "size-3 shrink-0",
              "aria-hidden": "true",
              view_box: "0 0 24 24",
              fill: "none",
              stroke: "currentColor",
              stroke_width: "2",
              stroke_linecap: "round",
              stroke_linejoin: "round",
              path { d: "M12 3v12" }
              path { d: "m8 11 4 4 4-4" }
              path { d: "M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2" }
            }
            span { {locale.t("Import", "导入")} }
          }
          Button {
            variant: ButtonVariant::Outline,
            size: ButtonSize::Xs,
            class: "gap-1.5",
            "data-testid": "btn-open-command",
            onclick: move |_| command_open.set(true),
            svg {
              class: "size-3 text-muted-foreground shrink-0",
              "aria-hidden": "true",
              view_box: "0 0 24 24",
              fill: "none",
              stroke: "currentColor",
              stroke_width: "2",
              stroke_linecap: "round",
              stroke_linejoin: "round",
              circle { cx: "11", cy: "11", r: "8" }
              path { d: "m21 21-4.3-4.3" }
            }
            span { {locale.t("Search", "搜索")} }
            Kbd { size: KbdSize::Sm, "⌘K" }
          }
          Badge {
            variant: BadgeVariant::Secondary,
            style: BadgeStyle::Soft,
            size: BadgeSize::Sm,
            "data-testid": "badge-kind",
            "{i18n::kind_short_badge(locale, doc_kind_enum)}"
          }
          Badge {
            variant: BadgeVariant::Outline,
            size: BadgeSize::Sm,
            "data-testid": "badge-dimensions",
            "{canvas_w}×{canvas_h}"
          }
          button {
            r#type: "button",
            class: "studio-status-badge-btn",
            title: locale.t("Open Lint Diagnostics", "打开质检诊断面板"),
            onclick: move |_| right_tab.set("lint".to_owned()),
            if error_count > 0 {
              Badge {
                variant: BadgeVariant::Destructive,
                size: BadgeSize::Sm,
                "data-testid": "badge-lint-status",
                "{i18n::warnings_badge(locale, error_count, warning_count)}"
              }
            } else if warning_count > 0 {
              Badge {
                variant: BadgeVariant::Warning,
                size: BadgeSize::Sm,
                "data-testid": "badge-lint-status",
                "{i18n::warnings_badge(locale, error_count, warning_count)}"
              }
            } else {
              Badge {
                variant: BadgeVariant::Success,
                style: BadgeStyle::Soft,
                size: BadgeSize::Sm,
                "data-testid": "badge-lint-status",
                "{i18n::warnings_badge(locale, error_count, warning_count)}"
              }
            }
          }
          Button {
            variant: ButtonVariant::Outline,
            size: ButtonSize::Xs,
            class: "gap-1.5",
            title: locale.t("Toggle diagram Light / Dark theme", "切换当前图表浅色 / 深色主题"),
            "data-testid": "btn-toggle-theme",
            onclick: move |_| {
              let next = if doc_preset.is_dark() {
                ThemePreset::EditorialLight
              } else {
                ThemePreset::EditorialDark
              };
              ctx.toggle_doc_theme(next);
            },
            if doc_preset.is_dark() {
              svg {
                class: "size-3 shrink-0",
                "aria-hidden": "true",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "2",
                stroke_linecap: "round",
                stroke_linejoin: "round",
                circle { cx: "12", cy: "12", r: "4" }
                path { d: "M12 2v2" }
                path { d: "M12 20v2" }
                path { d: "m4.93 4.93 1.41 1.41" }
                path { d: "m17.66 17.66 1.41 1.41" }
                path { d: "M2 12h2" }
                path { d: "M20 12h2" }
                path { d: "m6.34 17.66-1.41 1.41" }
                path { d: "m19.07 4.93-1.41 1.41" }
              }
              span { {locale.t("Light", "浅色")} }
            } else {
              svg {
                class: "size-3 shrink-0",
                "aria-hidden": "true",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "2",
                stroke_linecap: "round",
                stroke_linejoin: "round",
                path { d: "M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z" }
              }
              span { {locale.t("Dark", "深色")} }
            }
          }
          Button {
            variant: ButtonVariant::Ghost,
            size: ButtonSize::Xs,
            title: locale.t("Settings (⌘,)", "设置 (⌘,)"),
            "aria-label": locale.t("Settings", "设置"),
            "data-testid": "btn-open-settings",
            onclick: move |_| ctx.open_settings_dialog(),
            svg {
              class: "size-3.5 shrink-0",
              width: "14",
              height: "14",
              "aria-hidden": "true",
              view_box: "0 0 24 24",
              fill: "none",
              stroke: "currentColor",
              stroke_width: "2",
              stroke_linecap: "round",
              stroke_linejoin: "round",
              circle { cx: "12", cy: "12", r: "3" }
              path { d: "M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.604.852.997 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" }
            }
          }
        }
      }


  }
}

#[component]
pub(crate) fn StudioStatusBar() -> Element {
  let ctx = use_context::<StudioCtx>();
  let locale = ctx.locale();
  let export_busy = (ctx.export_in_progress)();
  let ws_read = ctx.workspace.read();
  let format_label = ws_read.format.label();
  let has_file = ws_read.file_path.is_some();
  let reload_count = ws_read.reload_count;
  let canvas_w = ws_read.rendered.width;
  let canvas_h = ws_read.rendered.height;
  drop(ws_read);

  rsx! {
      // Bottom telemetry status bar.
      footer {
        class: "studio-statusbar",
        div {
          class: "studio-statusbar-group",
          span { "IR v{specdraw_core::IR_VERSION}" }
          span { {format!("{}{format_label}", locale.t("Format: ", "格式："))} }
          if has_file {
            span {
              {if locale.is_zh() {
                format!("监听：已开启（重载 {reload_count} 次）")
              } else {
                format!("Watch: active (reloads: {reload_count})")
              }}
            }
          } else {
            span { {locale.t("Watch: sample mode", "监听：示例模式")} }
          }
          if let Some(status_text) = export_busy {
            span {
              class: "studio-statusbar-busy",
              "data-testid": "studio-status-exporting",
              role: "status",
              "{status_text}"
            }
          }
        }
        div {
          class: "studio-statusbar-group",
          span { {locale.t("Pure SVG · Zero foreignObject", "纯标准 SVG · 零 foreignObject")} }
          span { "{canvas_w}×{canvas_h}px" }
        }
      }
  }
}
