//! Viewport-anchored 5-context canvas ContextMenu (mounted outside workbench & Transform).

#![allow(unused_imports, unused_mut)]

use std::time::Duration;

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
pub(crate) fn CanvasContextMenuOverlay() -> Element {
  let mut ctx = use_context::<StudioCtx>();
  let mut workspace = ctx.workspace;
  let mut left_collapsed = ctx.left_collapsed;
  let mut right_collapsed = ctx.right_collapsed;
  let mut left_tab = ctx.left_tab;
  let mut right_tab = ctx.right_tab;
  let mut context_menu = ctx.context_menu;
  let mut ctx_opened_at = ctx.ctx_opened_at;
  let locale = ctx.locale();
  let ctx_snapshot = (ctx.context_menu)();
  let ctx_open = ctx_snapshot.is_some();
  let ctx_anchor_point = ctx_snapshot.as_ref().map(|c| (c.client_x, c.client_y));

  // Only inspect workspace telemetry when the context menu is actually open.
  let (doc_kind_enum, multi_selected_ids, can_undo, can_redo, has_positional_overrides) =
    if ctx_open {
      let ws = ctx.workspace.read();
      (
        ws.doc.kind(),
        ws.multi_selected_nodes.clone(),
        ws.can_undo(),
        ws.history.can_redo(),
        ws.has_positional_overrides(),
      )
    } else {
      (DiagramKind::Arch, Vec::new(), false, false, false)
    };

  rsx! {
    ContextMenu {
      open: Some(ctx_open),
      on_open_change: move |next: bool| {
        if !next {
          let recently_opened = ctx_opened_at
            .peek()
            .is_some_and(|opened| opened.elapsed() < Duration::from_millis(180));
          if !recently_opened {
            ctx_opened_at.set(None);
            context_menu.set(None);
          }
        }
      },
      ContextMenuContent {
        anchor_point: ctx_anchor_point,
        class: "w-56 max-h-80 overflow-y-auto",
        "data-studio-context-menu": "true",
        "data-testid": "canvas-context-menu",
        {
          let ctx_svg_x = ctx_snapshot.as_ref().and_then(|c| c.svg_x);
          let ctx_svg_y = ctx_snapshot.as_ref().and_then(|c| c.svg_y);
          let ctx_entity = ctx_snapshot.as_ref().and_then(|c| c.entity.clone());
          let is_multi_ctx = ctx_entity
            .as_ref()
            .is_some_and(|sel| {
              sel.kind == EntityKind::Node
                && multi_selected_ids.len() >= 2
                && multi_selected_ids.iter().any(|id| id == &sel.id)
            });

          if is_multi_ctx {
            let batch_count = multi_selected_ids.len();
            let batch_reset_ids = multi_selected_ids.clone();
            let is_seq = doc_kind_enum == DiagramKind::Sequence;
            let can_dist = batch_count >= 3;
            rsx! {
              ContextMenuLabel {
                {if locale.is_zh() {
                  format!("已选中 {batch_count} 个节点")
                } else {
                  format!("{batch_count} Nodes Selected")
                }}
              }
              ContextMenuItem {
                "data-testid": "ctx-align-left",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_align_selected(NodeAlignKind::Left);
                },
                "{i18n::align_label(locale, NodeAlignKind::Left)}"
              }
              ContextMenuItem {
                "data-testid": "ctx-align-center",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_align_selected(NodeAlignKind::CenterX);
                },
                "{i18n::align_label(locale, NodeAlignKind::CenterX)}"
              }
              ContextMenuItem {
                disabled: is_seq,
                "data-testid": "ctx-align-top",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_align_selected(NodeAlignKind::Top);
                },
                "{i18n::align_label(locale, NodeAlignKind::Top)}"
              }
              ContextMenuItem {
                disabled: is_seq,
                "data-testid": "ctx-align-middle",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_align_selected(NodeAlignKind::MiddleY);
                },
                "{i18n::align_label(locale, NodeAlignKind::MiddleY)}"
              }
              ContextMenuItem {
                disabled: !can_dist,
                "data-testid": "ctx-dist-h",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_distribute_selected(NodeDistributeAxis::Horizontal);
                },
                "{i18n::distribute_label(locale, NodeDistributeAxis::Horizontal)}"
              }
              ContextMenuItem {
                disabled: !can_dist || is_seq,
                "data-testid": "ctx-dist-v",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_distribute_selected(NodeDistributeAxis::Vertical);
                },
                "{i18n::distribute_label(locale, NodeDistributeAxis::Vertical)}"
              }
              ContextMenuSeparator {}
              ContextMenuItem {
                disabled: !has_positional_overrides,
                "data-testid": "ctx-auto-layout",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_auto_layout();
                },
                {locale.t("Auto-Layout Diagram", "自动重排图表")}
              }
              ContextMenuItem {
                destructive: true,
                "data-testid": "ctx-reset-override",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  if workspace
                    .write()
                    .reset_multi_node_overrides(&batch_reset_ids)
                    .unwrap_or(false)
                  {
                    ctx.sync_peers_to_js(&workspace.read());
                  }
                },
                {format!("{} ({batch_count})", locale.t("Reset Overrides", "重置覆写"))}
              }
              ContextMenuItem {
                destructive: true,
                "data-testid": "ctx-delete",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_delete_multi_selected();
                },
                {if locale.is_zh() {
                  format!("删除 {batch_count} 个节点")
                } else {
                  format!("Delete {batch_count} Nodes")
                }}
              }
            }
          } else if let Some(sel) = ctx_entity {
            let sel_kind = sel.kind;
            let sel_id = sel.id.clone();
            let sel_renameable = workspace.read().entity_text_fields(&sel).is_some();
            let sel_deletable = workspace.read().can_delete_entity(&sel);
            match sel_kind {
              EntityKind::Node => {
                let inc_count = workspace.read().incident_edges(&sel_id).len();
                let id_conn = sel_id.clone();
                let id_add_conn = sel_id.clone();
                let id_disc_all = sel_id.clone();
                let id_focus = sel_id.clone();
                let id_col = sel_id.clone();
                let id_rst = sel_id.clone();
                let sel_ir = sel.clone();
                let sel_del = sel.clone();
                rsx! {
                  ContextMenuLabel { {format!("{}{sel_id}", locale.t("Node: ", "节点："))} }
                  ContextMenuItem {
                    "data-testid": "ctx-connect",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      ctx.do_start_connect_mode(id_conn.clone());
                    },
                    {locale.t("Connect from Here… (C)", "从此处开始连线… (C)")}
                  }
                  ContextMenuItem {
                    "data-testid": "ctx-add-connected",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      ctx.do_add_connected_node(id_add_conn.clone());
                    },
                    {locale.t("Add Connected Node →", "新建并连接节点 →")}
                  }
                  if inc_count > 0 {
                    ContextMenuItem {
                      destructive: true,
                      "data-testid": "ctx-disconnect-all",
                      onclick: move |_| {
                        ctx_opened_at.set(None);
                        context_menu.set(None);
                        ctx.do_disconnect_node_edges(id_disc_all.clone());
                      },
                      {format!("{} ({inc_count})", locale.t("Disconnect All Edges", "断开全部连线"))}
                    }
                  }
                  ContextMenuSeparator {}
                  if sel_renameable {
                    ContextMenuItem {
                      "data-testid": "ctx-rename",
                      onclick: move |_| {
                        ctx_opened_at.set(None);
                        context_menu.set(None);
                        right_collapsed.set(false);
                        right_tab.set("inspector".to_owned());
                        focus_entity_label_input();
                      },
                      {locale.t("Rename…", "重命名…")}
                    }
                  }
                  ContextMenuItem {
                    "data-testid": "ctx-duplicate",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      ctx.do_duplicate_selected();
                    },
                    {locale.t("Duplicate Node (⌘D)", "复制节点 (⌘D)")}
                  }
                  if doc_kind_enum == DiagramKind::Mindmap {
                    ContextMenuItem {
                      "data-testid": "ctx-toggle-collapse",
                      onclick: move |_| {
                        ctx_opened_at.set(None);
                        context_menu.set(None);
                        if workspace.write().toggle_node_collapsed(&id_col).is_ok() {
                          ctx.sync_peers_to_js(&workspace.read());
                        }
                      },
                      {locale.t("Toggle Subtree Collapse", "折叠/展开子树")}
                    }
                  }
                  ContextMenuItem {
                    "data-testid": "ctx-focus",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      ctx.focus_and_sync(&id_focus);
                    },
                    {locale.t("Focus & Center", "聚焦居中")}
                  }
                  ContextMenuItem {
                    "data-testid": "ctx-view-ir",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      left_collapsed.set(false);
                      left_tab.set("source".to_owned());
                      ctx.scroll_ir_to_entity(&sel_ir);
                    },
                    {locale.t("View in IR Source", "在 IR 源码中定位")}
                  }
                  ContextMenuSeparator {}
                  ContextMenuItem {
                    destructive: true,
                    "data-testid": "ctx-reset-override",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      if workspace.write().reset_node_override(&id_rst).unwrap_or(false) {
                        ctx.sync_peers_to_js(&workspace.read());
                      }
                    },
                    {locale.t("Reset Override", "重置节点覆写")}
                  }
                  if sel_deletable {
                    ContextMenuItem {
                      destructive: true,
                      "data-testid": "ctx-delete",
                      onclick: move |_| {
                        ctx_opened_at.set(None);
                        context_menu.set(None);
                        ctx.do_delete_entity(sel_del.clone());
                      },
                      {locale.t("Delete Node", "删除节点")}
                    }
                  }
                }
              }
              EntityKind::Edge => {
                let id_insert = sel_id.clone();
                let id_rev = sel_id.clone();
                let id_flow = sel_id.clone();
                let id_cor_r = sel_id.clone();
                let id_cor_l = sel_id.clone();
                let id_wp_clr = sel_id.clone();
                let id_rst = sel_id.clone();
                let sel_ir = sel.clone();
                let sel_del = sel.clone();
                let has_wps = workspace
                  .read()
                  .doc
                  .overrides
                  .edges
                  .get(&sel_id)
                  .is_some_and(|o| !o.waypoints.is_empty());
                let ctx_edge_sem = workspace.read().edge_semantics(&sel_id);
                let is_seq_ctx = doc_kind_enum == DiagramKind::Sequence;
                let click_svg_pos = ctx_svg_x.zip(ctx_svg_y);
                rsx! {
                  ContextMenuLabel { {format!("{}{sel_id}", locale.t("Edge: ", "连线："))} }
                  if let Some(sem) = ctx_edge_sem {
                    div {
                      class: "studio-ctx-type-wrap",
                      "data-testid": "ctx-edge-type-switcher",
                      match sem {
                        EdgeSemantics::Class { kind, .. } => rsx! {
                          div {
                            class: "studio-ctx-type-grid",
                            for rk in ClassRelationKind::ALL {
                              {
                                let id_k = sel_id.clone();
                                let active = kind == rk;
                                let (pls, pstart, pend) = class_preset_visual_tuple(rk);
                                rsx! {
                                  button {
                                    key: "ctx-cls-{rk.as_str()}",
                                    r#type: "button",
                                    class: if active {
                                      "studio-ctx-type-btn is-active"
                                    } else {
                                      "studio-ctx-type-btn"
                                    },
                                    "data-testid": "ctx-edge-type-{rk.as_str()}",
                                    onclick: move |_| {
                                      ctx_opened_at.set(None);
                                      context_menu.set(None);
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
                                      compact_ctx: true,
                                    }
                                    span { class: "truncate", "{i18n::class_relation_label(locale, rk)}" }
                                  }
                                }
                              }
                            }
                          }
                        },
                        EdgeSemantics::Er { from_card, to_card, identifying } => {
                          let id_ident = sel_id.clone();
                          let er_ctx_presets = [
                            ("1:1", Cardinality::One, Cardinality::One),
                            ("1:0..1", Cardinality::One, Cardinality::ZeroOrOne),
                            ("1:1..*", Cardinality::One, Cardinality::OneOrMore),
                            ("1:0..*", Cardinality::One, Cardinality::ZeroOrMore),
                            ("N:M", Cardinality::ZeroOrMore, Cardinality::ZeroOrMore),
                          ];
                          let cur_ls = if identifying {
                            EdgeLineStyle::Solid
                          } else {
                            EdgeLineStyle::Dashed
                          };
                          rsx! {
                            div {
                              class: "studio-ctx-type-grid",
                              for (plabel, fc, tc) in er_ctx_presets {
                                {
                                  let id_p = sel_id.clone();
                                  let active = from_card == fc && to_card == tc;
                                  rsx! {
                                    button {
                                      key: "ctx-er-{plabel}",
                                      r#type: "button",
                                      class: if active {
                                        "studio-ctx-type-btn is-active"
                                      } else {
                                        "studio-ctx-type-btn"
                                      },
                                      "data-testid": "ctx-edge-type-{plabel}",
                                      onclick: move |_| {
                                        ctx_opened_at.set(None);
                                        context_menu.set(None);
                                        if workspace
                                          .write()
                                          .set_er_relation_cardinalities(&id_p, fc, tc)
                                          .unwrap_or(false)
                                        {
                                          ctx.sync_peers_to_js(&workspace.read());
                                        }
                                      },
                                      EdgeConnectorMiniSvg {
                                        line_style: cur_ls,
                                        start: EdgeMarker::from_cardinality(fc),
                                        end: EdgeMarker::from_cardinality(tc),
                                        wide: false,
                                        compact_ctx: true,
                                      }
                                      span { class: "truncate", "{plabel}" }
                                    }
                                  }
                                }
                              }
                              button {
                                r#type: "button",
                                class: if identifying {
                                  "studio-ctx-type-btn is-active"
                                } else {
                                  "studio-ctx-type-btn"
                                },
                                "data-testid": "ctx-edge-type-identifying",
                                onclick: move |_| {
                                  ctx_opened_at.set(None);
                                  context_menu.set(None);
                                  if workspace
                                    .write()
                                    .set_er_relation_identifying(&id_ident, !identifying)
                                    .unwrap_or(false)
                                  {
                                    ctx.sync_peers_to_js(&workspace.read());
                                  }
                                },
                                EdgeConnectorMiniSvg {
                                  line_style: cur_ls,
                                  start: EdgeMarker::None,
                                  end: EdgeMarker::None,
                                  wide: false,
                                  compact_ctx: true,
                                }
                                span {
                                  class: "truncate",
                                  if identifying {
                                    {locale.t("Solid", "实线")}
                                  } else {
                                    {locale.t("Dashed", "虚线")}
                                  }
                                }
                              }
                            }
                          }
                        }
                        EdgeSemantics::Sequence { kind, .. } => rsx! {
                          div {
                            class: "studio-ctx-type-grid",
                            for mk in MessageKind::ALL {
                              {
                                let id_m = sel_id.clone();
                                let active = kind == mk;
                                let (pls, pstart, pend) = seq_preset_visual_tuple(mk);
                                rsx! {
                                  button {
                                    key: "ctx-seq-{mk.as_str()}",
                                    r#type: "button",
                                    class: if active {
                                      "studio-ctx-type-btn is-active"
                                    } else {
                                      "studio-ctx-type-btn"
                                    },
                                    "data-testid": "ctx-edge-type-{mk.as_str()}",
                                    onclick: move |_| {
                                      ctx_opened_at.set(None);
                                      context_menu.set(None);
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
                                      compact_ctx: true,
                                    }
                                    span { class: "truncate", "{i18n::message_kind_label(locale, mk)}" }
                                  }
                                }
                              }
                            }
                          }
                        },
                        EdgeSemantics::Flowchart { kind, .. }
                        | EdgeSemantics::Arch { kind, .. }
                        | EdgeSemantics::State { kind, .. }
                        | EdgeSemantics::Mindmap { kind } => rsx! {
                          div {
                            class: "studio-ctx-type-grid",
                            for ek in EdgeKind::ALL {
                              {
                                let id_k = sel_id.clone();
                                let active = kind == ek;
                                let (pls, pstart, pend) = edge_kind_preset_visual_tuple(ek, false);
                                rsx! {
                                  button {
                                    key: "ctx-ek-{ek.as_str()}",
                                    r#type: "button",
                                    class: if active {
                                      "studio-ctx-type-btn is-active"
                                    } else {
                                      "studio-ctx-type-btn"
                                    },
                                    "data-testid": "ctx-edge-type-{ek.as_str()}",
                                    onclick: move |_| {
                                      ctx_opened_at.set(None);
                                      context_menu.set(None);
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
                                      compact_ctx: true,
                                    }
                                    span { class: "truncate", "{i18n::edge_kind_label(locale, ek)}" }
                                  }
                                }
                              }
                            }
                          }
                        },
                      }
                    }
                    ContextMenuSeparator {}
                  }
                  ContextMenuItem {
                    "data-testid": "ctx-insert-node",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      ctx.do_insert_node_on_edge(id_insert.clone(), click_svg_pos);
                    },
                    {locale.t("Insert Node on Edge", "在线上插入节点")}
                  }
                  ContextMenuItem {
                    "data-testid": "ctx-reverse-edge",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      ctx.do_reverse_edge(id_rev.clone());
                    },
                    {locale.t("Reverse Direction ⇄", "反转连线方向 ⇄")}
                  }
                  if sel_renameable {
                    ContextMenuItem {
                      "data-testid": "ctx-rename",
                      onclick: move |_| {
                        ctx_opened_at.set(None);
                        context_menu.set(None);
                        right_collapsed.set(false);
                        right_tab.set("inspector".to_owned());
                        focus_entity_label_input();
                      },
                      {locale.t("Rename…", "重命名…")}
                    }
                  }
                  ContextMenuSeparator {}
                  ContextMenuItem {
                    "data-testid": "ctx-toggle-flow",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      let res = workspace.write().toggle_edge_animated(&id_flow);
                      if let Ok(active) = res {
                        ctx.sync_peers_to_js(&workspace.read());
                        let loc = ctx.cur_locale();
                        ctx.push_notice(
                          loc.t("Edge Flow", "连线流动"),
                          if loc.is_zh() {
                            format!("{id_flow}：{}", if active { "已开启流动" } else { "已静止" })
                          } else {
                            format!("{id_flow}: {}", if active { "flowing" } else { "static" })
                          },
                          NoticeLevel::Info,
                        );
                      }
                    },
                    {locale.t("Toggle Flow Animation", "切换流动动画")}
                  }
                  if !is_seq_ctx {
                    ContextMenuItem {
                      "data-testid": "ctx-corridor-right",
                      onclick: move |_| {
                        ctx_opened_at.set(None);
                        context_menu.set(None);
                        let mut ov = {
                          workspace
                            .read()
                            .doc
                            .overrides
                            .edges
                            .get(&id_cor_r)
                            .cloned()
                            .unwrap_or_default()
                        };
                        ov.corridor = Some(Corridor::Right);
                        let _ = workspace.write().set_edge_override(&id_cor_r, ov, true);
                      },
                      {locale.t("Route via Right Corridor", "经右侧外走廊绕行")}
                    }
                    ContextMenuItem {
                      "data-testid": "ctx-corridor-left",
                      onclick: move |_| {
                        ctx_opened_at.set(None);
                        context_menu.set(None);
                        let mut ov = {
                          workspace
                            .read()
                            .doc
                            .overrides
                            .edges
                            .get(&id_cor_l)
                            .cloned()
                            .unwrap_or_default()
                        };
                        ov.corridor = Some(Corridor::Left);
                        let _ = workspace.write().set_edge_override(&id_cor_l, ov, true);
                      },
                      {locale.t("Route via Left Corridor", "经左侧外走廊绕行")}
                    }
                    ContextMenuItem {
                      disabled: !has_wps,
                      "data-testid": "ctx-clear-waypoints",
                      onclick: move |_| {
                        ctx_opened_at.set(None);
                        context_menu.set(None);
                        if workspace.write().clear_edge_waypoints(&id_wp_clr).unwrap_or(false) {
                          ctx.sync_peers_to_js(&workspace.read());
                          let loc = ctx.cur_locale();
                          ctx.push_notice(
                            loc.t("Waypoints Cleared", "已清空拐点"),
                            if loc.is_zh() {
                              format!("已恢复连线 {id_wp_clr} 的自动路由。")
                            } else {
                              format!("Restored auto routing for {id_wp_clr}.")
                            },
                            NoticeLevel::Info,
                          );
                        }
                      },
                      {locale.t("Clear Manual Waypoints", "清空手动拐点")}
                    }
                  }
                  ContextMenuItem {
                    "data-testid": "ctx-view-ir",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      left_collapsed.set(false);
                      left_tab.set("source".to_owned());
                      ctx.scroll_ir_to_entity(&sel_ir);
                    },
                    {locale.t("View in IR Source", "在 IR 源码中定位")}
                  }
                  ContextMenuSeparator {}
                  ContextMenuItem {
                    destructive: true,
                    "data-testid": "ctx-reset-override",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      let _ = workspace.write().reset_edge_override(&id_rst);
                    },
                    {locale.t("Reset Override", "重置连线覆写")}
                  }
                  if sel_deletable {
                    ContextMenuItem {
                      destructive: true,
                      "data-testid": "ctx-delete",
                      onclick: move |_| {
                        ctx_opened_at.set(None);
                        context_menu.set(None);
                        ctx.do_delete_entity(sel_del.clone());
                      },
                      {locale.t("Disconnect (Delete Edge)", "断开连线（删除）")}
                    }
                  }
                }
              }
              EntityKind::Group | EntityKind::Layer | EntityKind::Label => {
                let id_focus = sel_id.clone();
                let sel_ir = sel.clone();
                rsx! {
                  ContextMenuLabel { {format!("{}: {sel_id}", i18n::entity_kind_label(locale, sel_kind))} }
                  if sel_renameable {
                    ContextMenuItem {
                      "data-testid": "ctx-rename",
                      onclick: move |_| {
                        ctx_opened_at.set(None);
                        context_menu.set(None);
                        right_collapsed.set(false);
                        right_tab.set("inspector".to_owned());
                        focus_entity_label_input();
                      },
                      {locale.t("Rename…", "重命名…")}
                    }
                  }
                  ContextMenuItem {
                    "data-testid": "ctx-add-node",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      ctx.do_add_node_at(ctx_svg_x, ctx_svg_y, None);
                    },
                    {locale.t("Add Node Here", "在此处添加节点")}
                  }
                  ContextMenuItem {
                    "data-testid": "ctx-focus",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      ctx.focus_and_sync(&id_focus);
                    },
                    {locale.t("Focus & Center", "聚焦居中")}
                  }
                  ContextMenuItem {
                    "data-testid": "ctx-view-ir",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      left_collapsed.set(false);
                      left_tab.set("source".to_owned());
                      ctx.scroll_ir_to_entity(&sel_ir);
                    },
                    {locale.t("View in IR Source", "在 IR 源码中定位")}
                  }
                }
              }
            }
          } else {
            rsx! {
              ContextMenuLabel { {locale.t("Canvas Actions", "画布操作")} }
              ContextMenuItem {
                "data-testid": "ctx-add-node",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_add_node_at(ctx_svg_x, ctx_svg_y, None);
                },
                {locale.t("Add Node Here", "在此处添加节点")}
              }
              if doc_kind_enum == DiagramKind::Flowchart {
                ContextMenuItem {
                  "data-testid": "ctx-add-decision",
                  onclick: move |_| {
                    ctx_opened_at.set(None);
                    context_menu.set(None);
                    ctx.do_add_node_at(ctx_svg_x, ctx_svg_y, Some(FlowShape::Decision));
                  },
                  {locale.t("Add Decision Here", "在此处添加条件分支")}
                }
                ContextMenuItem {
                  "data-testid": "ctx-add-database",
                  onclick: move |_| {
                    ctx_opened_at.set(None);
                    context_menu.set(None);
                    ctx.do_add_node_at(ctx_svg_x, ctx_svg_y, Some(FlowShape::Database));
                  },
                  {locale.t("Add Database Here", "在此处添加数据库节点")}
                }
              }
              ContextMenuItem {
                disabled: !has_positional_overrides,
                "data-testid": "ctx-auto-layout",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_auto_layout();
                },
                {locale.t("Auto-Layout Diagram", "自动重排图表")}
              }
              ContextMenuItem {
                "data-testid": "ctx-select-all",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_select_all_nodes();
                },
                {locale.t("Select All Nodes (⌘A)", "全选节点 (⌘A)")}
              }
              ContextMenuItem {
                "data-testid": "ctx-fit",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.apply_fit();
                },
                {locale.t("Fit Canvas", "适配画布")}
              }
              ContextMenuSeparator {}
              ContextMenuItem {
                disabled: !can_undo,
                "data-testid": "ctx-undo",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_undo();
                },
                {locale.t("Undo (⌘Z)", "撤销 (⌘Z)")}
              }
              ContextMenuItem {
                disabled: !can_redo,
                "data-testid": "ctx-redo",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_redo();
                },
                {locale.t("Redo (⇧⌘Z)", "重做 (⇧⌘Z)")}
              }
              ContextMenuSeparator {}
              ContextMenuItem {
                "data-testid": "ctx-copy-png",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_copy_png();
                },
                {locale.t("Copy PNG Image", "拷贝 PNG 图片")}
              }
              ContextMenuItem {
                "data-testid": "ctx-copy-svg",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  ctx.do_copy_svg();
                },
                {locale.t("Copy Pure SVG", "拷贝纯 SVG")}
              }
              ContextMenuItem {
                "data-testid": "ctx-export",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  right_tab.set("export".to_owned());
                  ctx.do_export_bundle();
                },
                {locale.t("Export Dual-Theme Bundle", "导出双主题资源包")}
              }
            }
          }
        }
      }
    }

  }
}
