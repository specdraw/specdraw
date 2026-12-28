//! Deterministic 8-gate geometric lint diagnostics tab with click-to-focus & quick fixes.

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
use crate::viewport::{ViewportCamera, ViewportCommand};

#[component]
pub(crate) fn LintTabBody() -> Element {
  let mut ctx = use_context::<StudioCtx>();
  if (ctx.right_collapsed)() || (ctx.right_tab)() != "lint" {
    return rsx! {};
  }
  let mut workspace = ctx.workspace;
  let mut stage_size = ctx.stage_size;
  let locale = ctx.locale();
  let ws_read = ctx.workspace.read();
  let doc_kind_enum = ws_read.doc.kind();
  let canvas_w = ws_read.rendered.width;
  let canvas_h = ws_read.rendered.height;
  let diagram_layout_cfg = ws_read.diagram_layout_config();
  let report = ws_read.effective_report();
  let has_orphan_warnings = report
    .diagnostics
    .iter()
    .any(|d| d.code == DiagnosticCode::OrphanOverride);
  let has_auto_fixable = report.diagnostics.iter().any(|d| {
    matches!(
      d.code,
      DiagnosticCode::OrphanOverride
        | DiagnosticCode::DuplicateEdge
        | DiagnosticCode::AspectRatioOutOfRange
    )
  });
  let crossings = report.metrics.crossings.unwrap_or(0);
  drop(ws_read);

  rsx! {
                  div {
                    class: "studio-pane-stack",
                    if has_auto_fixable || has_orphan_warnings {
                      div {
                        class: "flex items-center gap-1.5 flex-wrap",
                        if has_auto_fixable {
                          Button {
                            variant: ButtonVariant::Primary,
                            size: ButtonSize::Xs,
                            "data-testid": "btn-lint-auto-fix",
                            onclick: move |_| ctx.do_auto_fix(),
                            {locale.t("Auto-Fix Safe Issues", "一键自动修复")}
                          }
                        }
                        if has_orphan_warnings {
                          Button {
                            variant: ButtonVariant::Outline,
                            size: ButtonSize::Xs,
                            onclick: move |_| ctx.do_prune_orphans(),
                            {locale.t("Prune Orphan Overrides", "清理孤立视觉覆写")}
                          }
                        }
                      }
                    }
                    if report.diagnostics.is_empty() {
                      div {
                        class: "studio-lint-ok-card",
                        span {
                          class: "studio-lint-ok-icon",
                          "aria-hidden": "true",
                          svg {
                            class: "size-3",
                            view_box: "0 0 24 24",
                            fill: "none",
                            stroke: "currentColor",
                            stroke_width: "2.5",
                            stroke_linecap: "round",
                            stroke_linejoin: "round",
                            path { d: "M20 6 9 17l-5-5" }
                          }
                        }
                        div {
                          class: "flex flex-col gap-0.5",
                          span {
                            class: "text-xs font-semibold text-foreground",
                            {locale.t("All 8 geometric quality gates passed.", "全部 8 项几何质量门禁已通过。")}
                          }
                          span {
                            class: "studio-kv-label",
                            {if locale.is_zh() {
                              format!("0 错误 · 0 警告 · {crossings} 处交叉")
                            } else {
                              format!("0 errors · 0 warnings · {crossings} crossings")
                            }}
                          }
                        }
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
                          let loc_tag = match (diag.line, diag.column) {
                            (Some(l), Some(c)) => Some(format!("L{l}:{c}")),
                            (Some(l), None) => Some(format!("L{l}")),
                            _ => None,
                          };
                          let field_path_tag = diag.field_path.clone();
                          let loc_diag = i18n::localize_diagnostic(locale, diag);
                          let sug_segments: Vec<(bool, String)> =
                            split_inline_code_segments(&loc_diag.suggestion)
                              .into_iter()
                              .map(|(is_code, s)| (is_code, s.to_owned()))
                              .collect();
                          let is_aspect_warning =
                            diag.code == DiagnosticCode::AspectRatioOutOfRange;
                          let quick_dir = if is_aspect_warning
                            && matches!(
                              diagram_layout_cfg,
                              DiagramLayoutConfig::Direction(_) | DiagramLayoutConfig::C4 { .. }
                            )
                          {
                            Some(if canvas_w >= canvas_h {
                              FlowDirection::Tb
                            } else {
                              FlowDirection::Lr
                            })
                          } else {
                            None
                          };
                          let can_upgrade_arch =
                            is_aspect_warning && doc_kind_enum == DiagramKind::Flowchart;
                          rsx! {
                            div {
                              class: "studio-lint-card",
                              div {
                                class: "studio-field-row",
                                div {
                                  class: "flex items-center gap-1.5 min-w-0",
                                  Badge { variant: badge_variant, size: BadgeSize::Xs, "{code_str}" }
                                  if let Some(loc_label) = loc_tag {
                                    code { class: "studio-inline-code", "{loc_label}" }
                                  }
                                  if let Some(fp) = field_path_tag {
                                    code { class: "studio-inline-code truncate", "{fp}" }
                                  }
                                  if !loc_diag.title.is_empty() {
                                    span { class: "text-xs font-semibold truncate", "{loc_diag.title}" }
                                  }
                                }
                                if let Some(target) = target_opt {
                                  button {
                                    r#type: "button",
                                    class: "studio-lint-focus-btn",
                                    "data-testid": "btn-lint-focus-target",
                                    onclick: move |_| ctx.focus_and_sync(&target),
                                    {format!("{}{target}", locale.t("Focus → ", "定位 → "))}
                                  }
                                }
                              }
                              div { class: "text-xs", "{loc_diag.message}" }
                              div {
                                class: "studio-kv-label",
                                for (idx, (is_code, seg)) in sug_segments.iter().enumerate() {
                                  if *is_code {
                                    code { key: "seg-{idx}", class: "studio-inline-code", "{seg}" }
                                  } else {
                                    span { key: "seg-{idx}", "{seg}" }
                                  }
                                }
                              }
                              if quick_dir.is_some() || can_upgrade_arch {
                                div {
                                  class: "studio-lint-card-actions",
                                  if let Some(dir) = quick_dir {
                                    Button {
                                      variant: ButtonVariant::Outline,
                                      size: ButtonSize::Xs,
                                      "data-testid": "btn-lint-quickfix-direction",
                                      onclick: move |_| {
                                        if workspace.write().set_diagram_direction(dir).unwrap_or(false) {
                                          let (vw, vh) = *stage_size.peek();
                                          let next_cam = {
                                            let ws = workspace.read();
                                            ViewportCamera::fit_stage(
                                              f64::from(ws.rendered.width),
                                              f64::from(ws.rendered.height),
                                              vw,
                                              vh,
                                            )
                                          };
                                          workspace.write().camera = next_cam;
                                          ctx.sync_camera_to_js(next_cam);
                                          ctx.sync_peers_to_js(&workspace.read());
                                          ctx.push_notice(
                                            locale.t("Layout Direction Updated", "布局方向已切换"),
                                            if locale.is_zh() {
                                              format!("已切换为 {} 布局方向。", dir.short_label())
                                            } else {
                                              format!("Switched layout direction to {}.", dir.short_label())
                                            },
                                            NoticeLevel::Success,
                                          );
                                        }
                                      },
                                      {if locale.is_zh() {
                                        format!("切换为 {}", dir.short_label())
                                      } else {
                                        format!("Switch to {}", dir.short_label())
                                      }}
                                    }
                                  }
                                  if can_upgrade_arch {
                                    Button {
                                      variant: ButtonVariant::Outline,
                                      size: ButtonSize::Xs,
                                      "data-testid": "btn-lint-quickfix-arch",
                                      onclick: move |_| ctx.do_convert_flowchart_to_arch(),
                                      {locale.t("Upgrade to Arch", "升格为架构图")}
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
