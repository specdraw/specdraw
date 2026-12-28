//! Center pure-SVG interactive stage, highlight rings, minimap, and floating toolbar.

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

#[component]
pub(crate) fn StudioCanvasPane() -> Element {
  let mut ctx = use_context::<StudioCtx>();
  let mut minimap_open = ctx.minimap_open;
  let mut flow_mode = ctx.flow_mode;
  let mut stage_size = ctx.stage_size;
  let locale = ctx.locale();
  let stage_id = STAGE_ID;
  let stage_class = if (ctx.show_grid)() {
    "studio-canvas-stage has-grid"
  } else {
    "studio-canvas-stage"
  };

  let ws_read = ctx.workspace.read();
  let active_diff_info = ws_read.active_diff.as_ref().map(|d| {
    (
      d.base_label.clone(),
      d.diff.counts.total_added(),
      d.diff.counts.total_modified(),
      d.diff.counts.total_removed(),
      d.diff.has_breaking,
      d.diff.counts.breaking_changes,
      d.width,
      d.height,
      d.svg.clone(),
    )
  });
  let is_diff_mode = active_diff_info.is_some();
  let (canvas_w, canvas_h, svg_markup) = match &active_diff_info {
    Some((_, _, _, _, _, _, dw, dh, dsvg)) => (*dw, *dh, dsvg.clone()),
    None => (
      ws_read.rendered.width,
      ws_read.rendered.height,
      ws_read.rendered.svg.clone(),
    ),
  };
  let parse_error = ws_read.parse_error.clone();
  let selected_entity = ws_read.selected.clone();
  let multi_selected_ids = ws_read.multi_selected_nodes.clone();
  let multi_selected_rects: Vec<(String, specdraw_core::geometry::Rect)> = multi_selected_ids
    .iter()
    .filter_map(|id| ws_read.entity_bounds(id).map(|r| (id.clone(), r)))
    .collect();
  let selected_bounds = selected_entity
    .as_ref()
    .and_then(|sel| ws_read.entity_bounds(&sel.id));
  let camera = ws_read.camera;
  let camera_matrix = camera.to_css_matrix();
  let zoom_pct = camera.zoom_percent();
  let can_undo = ws_read.can_undo();
  let can_redo = ws_read.history.can_redo();
  let minimap_nodes = ws_read.peer_node_boxes();
  let minimap_hint = minimap_nodes.len() >= 20;
  let has_positional_overrides = ws_read.has_positional_overrides();
  let selected_id_for_tree = selected_entity
    .as_ref()
    .map(|s| s.id.clone())
    .unwrap_or_default();
  drop(ws_read);

  rsx! {
            div {
              class: "{stage_class}",
              "data-studio-canvas-stage": "true",

              if let Some(err) = &parse_error {
                div {
                  class: "studio-error-banner",
                  role: "alert",
                  strong {
                    {locale.t("IR Parse Error (showing last valid render): ", "IR 语法错误（保持上次合法渲染）：")}
                  }
                  span { "{err}" }
                }
              }

              if let Some((base_label, add_n, mod_n, rem_n, has_brk, brk_n, _, _, _)) = &active_diff_info {
                div {
                  class: "studio-diff-banner",
                  "data-testid": "studio-diff-banner",
                  role: "status",
                  div {
                    class: "studio-diff-banner-left",
                    strong {
                      {locale.t("Visual Diff (Read-Only): ", "可视化架构对比（只读）：")}
                    }
                    span { class: "studio-id-chip", "{base_label}" }
                    span { class: "studio-diff-pill is-add", "+{add_n}" }
                    span { class: "studio-diff-pill is-mod", "~{mod_n}" }
                    span { class: "studio-diff-pill is-rem", "-{rem_n}" }
                    if *has_brk {
                      Badge {
                        variant: BadgeVariant::Destructive,
                        size: BadgeSize::Xs,
                        {format!("{} ({brk_n})", locale.t("BREAKING", "破坏性变更"))}
                      }
                    }
                  }
                  Button {
                    variant: ButtonVariant::Outline,
                    size: ButtonSize::Xs,
                    "data-testid": "btn-exit-diff",
                    onclick: move |_| ctx.do_exit_diff(),
                    {locale.t("Exit Diff", "退出对比")}
                  }
                }
              }

              div {
                class: "studio-canvas-viewport",
                "data-studio-stage": "{stage_id}",
                "data-studio-readonly": if is_diff_mode { "true" } else { "false" },
                div {
                  class: "studio-canvas-transform",
                  "data-studio-transform": "true",
                  style: "transform: {camera_matrix};",
                  div {
                    class: "studio-canvas-svg-host",
                    "data-flow-mode": "{flow_mode().as_str()}",
                    dangerous_inner_html: "{svg_markup}",
                  }
                  if multi_selected_rects.len() >= 2 {
                    for (nid, rect) in &multi_selected_rects {
                      div {
                        key: "multi-ring-{nid}",
                        class: "studio-highlight-ring",
                        "data-studio-highlight": "true",
                        "data-studio-highlight-id": "{nid}",
                        style: "left: {rect.x - 4.0:.1}px; top: {rect.y - 4.0:.1}px; width: {rect.w + 8.0:.1}px; height: {rect.h + 8.0:.1}px;",
                      }
                    }
                  } else if let Some(rect) = selected_bounds
                    && selected_entity.as_ref().is_some_and(|s| s.kind != EntityKind::Edge)
                  {
                    div {
                      class: "studio-highlight-ring",
                      "data-studio-highlight": "true",
                      "data-studio-highlight-id": "{selected_id_for_tree}",
                      style: "left: {rect.x - 4.0:.1}px; top: {rect.y - 4.0:.1}px; width: {rect.w + 8.0:.1}px; height: {rect.h + 8.0:.1}px;",
                    }
                  }
                }

                if minimap_open() {
                  {
                    let (stage_w_now, stage_h_now) = stage_size();
                    let mm_zoom = camera.zoom.max(0.15);
                    let mm_vp_x = -camera.pan_x / mm_zoom;
                    let mm_vp_y = -camera.pan_y / mm_zoom;
                    let mm_vp_w = (stage_w_now / mm_zoom).max(8.0);
                    let mm_vp_h = (stage_h_now / mm_zoom).max(8.0);
                    rsx! {
                      div {
                        class: "studio-minimap-card",
                        "data-studio-no-pan": "true",
                        "data-testid": "studio-minimap",
                        div {
                          class: "studio-minimap-header",
                          span {
                            {format!("{} · {}", locale.t("Minimap", "缩略图"), minimap_nodes.len())}
                          }
                          span { "{zoom_pct}%" }
                        }
                        svg {
                          class: "studio-minimap-svg",
                          "data-studio-minimap-svg": "true",
                          "data-canvas-w": "{canvas_w}",
                          "data-canvas-h": "{canvas_h}",
                          view_box: "0 0 {canvas_w} {canvas_h}",
                          preserve_aspect_ratio: "xMidYMid meet",
                          role: "img",
                          "aria-label": locale.t("Canvas minimap navigator", "画布缩略导览图"),
                          rect {
                            class: "studio-minimap-canvas",
                            x: "0",
                            y: "0",
                            width: "{canvas_w}",
                            height: "{canvas_h}",
                            rx: "8",
                          }
                          for node_box in &minimap_nodes {
                            {
                              let is_sel = multi_selected_ids.iter().any(|id| id == &node_box.id)
                                || selected_entity
                                  .as_ref()
                                  .is_some_and(|s| s.kind == EntityKind::Node && s.id == node_box.id);
                              let cls = if is_sel {
                                "studio-minimap-node is-selected"
                              } else {
                                "studio-minimap-node"
                              };
                              rsx! {
                                rect {
                                  key: "mm-{node_box.id}",
                                  class: "{cls}",
                                  x: "{node_box.x:.1}",
                                  y: "{node_box.y:.1}",
                                  width: "{node_box.w:.1}",
                                  height: "{node_box.h:.1}",
                                  rx: "4",
                                }
                              }
                            }
                          }
                          rect {
                            class: "studio-minimap-viewport",
                            "data-minimap-viewport": "true",
                            x: "{mm_vp_x:.1}",
                            y: "{mm_vp_y:.1}",
                            width: "{mm_vp_w:.1}",
                            height: "{mm_vp_h:.1}",
                            rx: "4",
                          }
                        }
                      }
                    }
                  }
                }

                // Floating viewport control toolbar (`data-studio-no-pan` prevents canvas pan capture).
                div {
                  class: "studio-floating-controls-host",
                  "data-studio-no-pan": "true",
                  onkeydown: move |e: KeyboardEvent| stop_arrow_key_bubble(&e),
                  Toolbar {
                    class: "studio-floating-controls flex-nowrap",
                    "aria-label": locale.t("Canvas viewport controls", "画布视口工具栏"),
                    "data-testid": "canvas-viewport-toolbar",
                    ToolbarGroup {
                      "aria-label": locale.t("Create and history", "新增与历史操作"),
                      ToolbarButton {
                        disabled: is_diff_mode,
                        "data-testid": "tb-add-node",
                        title: locale.t("Append a semantic node to the current diagram", "向当前图表添加一个新节点"),
                        onclick: move |_| ctx.do_add_node(),
                        {locale.t("+ Node", "+ 节点")}
                      }
                      ToolbarButton {
                        disabled: is_diff_mode || !has_positional_overrides,
                        "data-testid": "tb-auto-layout",
                        title: locale.t(
                          "Clear pinned positions and re-run automatic layout (⌘Z to undo)",
                          "清空固定坐标并重新执行确定性自动布局 (⌘Z 可撤回)",
                        ),
                        onclick: move |_| ctx.do_auto_layout(),
                        {locale.t("Auto-Layout", "自动重排")}
                      }
                      ToolbarButton {
                        disabled: !can_undo,
                        "data-testid": "tb-undo",
                        onclick: move |_| ctx.do_undo(),
                        {locale.t("Undo", "撤销")}
                      }
                      ToolbarButton {
                        disabled: !can_redo,
                        "data-testid": "tb-redo",
                        onclick: move |_| ctx.do_redo(),
                        {locale.t("Redo", "重做")}
                      }
                    }
                    ToolbarSeparator {}
                    ToolbarGroup {
                      "aria-label": locale.t("Flow preview", "连线流动预览"),
                      ToolbarToggle {
                        pressed: flow_mode() != FlowPreviewMode::Off,
                        "data-testid": "tb-flow-mode",
                        title: locale.t(
                          "Cycle flow animation mode (Hover / Auto / All / Marked / Off)",
                          "循环切换连线流动模式（悬停 / 自动 / 全部 / 仅标记 / 关闭）",
                        ),
                        onclick: move |_| ctx.set_flow_mode_pref(flow_mode().next()),
                        "{i18n::flow_mode_label(locale, flow_mode())}"
                      }
                    }
                    ToolbarSeparator {}
                    ToolbarGroup {
                      "aria-label": locale.t("Zoom and fit", "缩放与适配"),
                      ToolbarButton {
                        "aria-label": locale.t("Zoom out", "缩小"),
                        "data-testid": "tb-zoom-out",
                        onclick: move |_| ctx.apply_zoom_factor(1.0 / 1.2),
                        "−"
                      }
                      ToolbarButton {
                        "aria-label": locale.t("Reset zoom to 100%", "重置缩放为 100%"),
                        "data-testid": "tb-zoom-reset",
                        onclick: move |_| ctx.apply_zoom_100(),
                        span { class: "studio-zoom-readout", "{zoom_pct}%" }
                      }
                      ToolbarButton {
                        "aria-label": locale.t("Zoom in", "放大"),
                        "data-testid": "tb-zoom-in",
                        onclick: move |_| ctx.apply_zoom_factor(1.2),
                        "+"
                      }
                      ToolbarButton {
                        "data-testid": "tb-fit",
                        onclick: move |_| ctx.apply_fit(),
                        {locale.t("Fit", "适配")}
                      }
                      ToolbarToggle {
                        pressed: minimap_open(),
                        "data-testid": "tb-minimap",
                        title: if minimap_hint {
                          locale.t(
                            "Toggle pure-SVG Minimap navigator (M) — recommended for large diagrams",
                            "切换纯 SVG 缩略导览图 (M) — 大图推荐开启",
                          )
                        } else {
                          locale.t("Toggle pure-SVG Minimap navigator (M)", "切换纯 SVG 缩略导览图 (M)")
                        },
                        onclick: move |_| minimap_open.set(!minimap_open()),
                        {locale.t("Map", "导览")}
                        if !minimap_open() && minimap_hint {
                          span {
                            class: "studio-minimap-hint-dot",
                            "aria-hidden": "true",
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
