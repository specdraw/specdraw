//! Left Studio sidebar: sample picker, searchable Outline Tree, and live IR editor.
//!
//! Uses `use_memo` and active-tab short-circuiting so `filter_outline` never runs
//! on the Source tab and `highlight_ir_html` / `gutter_html` never run on the
//! Outline tab or while the sidebar is collapsed.

#![allow(unused_imports, unused_mut)]

use std::time::Instant;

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
  find_outline_entity, rank_command_actions,
};
use crate::ui::widgets::*;
use crate::ui::{
  CanvasContextMenuState, MERMAID_SAMPLE_CLASS, MERMAID_SAMPLE_ER, MERMAID_SAMPLE_FLOW,
  MERMAID_SAMPLE_MINDMAP, MERMAID_SAMPLE_SEQ, MERMAID_SAMPLE_STATE, PendingReplaceAction, STAGE_ID,
  StudioCtx,
};
use crate::viewport::ViewportCommand;

#[component]
pub(crate) fn StudioSidebar() -> Element {
  let mut ctx = use_context::<StudioCtx>();
  let mut workspace = ctx.workspace;
  let mut left_tab = ctx.left_tab;
  let mut outline_query = ctx.outline_query;
  let mut editor_draft = ctx.editor_draft;
  let mut auto_apply = ctx.auto_apply;
  let mut expanded_outline = ctx.expanded_outline;
  let mut context_menu = ctx.context_menu;
  let mut ctx_opened_at = ctx.ctx_opened_at;
  let locale = ctx.locale();
  let left_is_collapsed = (ctx.left_collapsed)();

  let filtered_outline_memo = use_memo(move || {
    if (ctx.left_collapsed)() || (ctx.left_tab)() != "outline" {
      return Vec::new();
    }
    let ws = ctx.workspace.read();
    let q = (ctx.outline_query)();
    filter_outline(&ws.outline, &q)
  });

  let source_highlight = use_memo(move || {
    if (ctx.left_collapsed)() || (ctx.left_tab)() != "source" {
      return (String::new(), String::new(), Option::<usize>::None);
    }
    let draft_text = (ctx.editor_draft)();
    let ws = ctx.workspace.read();
    let format_enum = ws.format;
    let err_line = highlight::extract_error_line(ws.parse_error.as_deref());
    let selected_range = ws.selected.as_ref().and_then(|sel| {
      highlight::locate_entity_line_range(&draft_text, format_enum, &sel.id, sel.kind)
    });
    drop(ws);
    let highlighted_html =
      highlight::highlight_ir_html(&draft_text, format_enum, err_line, selected_range);
    let gutter_html = highlight::gutter_html(&draft_text, err_line, selected_range);
    (highlighted_html, gutter_html, err_line)
  });

  if left_is_collapsed {
    return rsx! {};
  }

  let ws_read = ctx.workspace.read();
  let display_name = ws_read.display_name();
  let raw_source = ws_read.raw_source.clone();
  let format_enum = ws_read.format;
  let format_label = ws_read.format.label();
  let parse_error = ws_read.parse_error.clone();
  let active_sample = ws_read.active_sample;
  let selected_id_for_tree = ws_read
    .selected
    .as_ref()
    .map(|s| s.id.clone())
    .unwrap_or_default();
  drop(ws_read);
  let filtered_outline = filtered_outline_memo();

  rsx! {
            div {
              class: "studio-pane",
              div {
                class: "studio-sample-row",
                div {
                  class: "flex-1 min-w-0",
                  NativeSelect {
                    size: NativeSelectSize::Sm,
                    "aria-label": locale.t("Select built-in diagram sample", "选择内置示例图表"),
                    on_value_change: move |v: String| {
                      if let Some(sample) = BuiltInSample::from_id(&v) {
                        ctx.request_replace_action(PendingReplaceAction::SwitchSample(sample));
                      }
                    },
                    if active_sample.is_none() {
                      NativeSelectOption {
                        value: "__custom".to_owned(),
                        selected: true,
                        disabled: true,
                        "{i18n::file_chip_label(locale, &display_name)}"
                      }
                    }
                    for sample in BuiltInSample::ALL {
                      NativeSelectOption {
                        key: "{sample.id()}",
                        value: sample.id().to_owned(),
                        selected: active_sample == Some(sample),
                        "{i18n::sample_label(locale, sample)}"
                      }
                    }
                  }
                }
                Button {
                  variant: ButtonVariant::Outline,
                  size: ButtonSize::Xs,
                  onclick: move |_| ctx.request_replace_action(PendingReplaceAction::OpenFileDialog),
                  {locale.t("Open", "打开")}
                }
              }

              Tabs {
                value: Some(left_tab()),
                on_value_change: move |next: String| {
                  let to_source = next == "source";
                  left_tab.set(next);
                  if to_source && let Some(sel) = workspace.peek().selected.clone() {
                    ctx.scroll_ir_to_entity(&sel);
                  }
                },
                variant: TabsVariant::Underline,
                class: "flex flex-1 min-h-0 flex-col",

                TabsList {
                  class: "studio-tabs-bar px-3 pt-1",
                  TabsTrigger { value: "outline".to_owned(), {locale.t("Outline", "大纲")} }
                  TabsTrigger { value: "source".to_owned(), "IR ({format_label})" }
                }

                TabsContent {
                  value: "outline".to_owned(),
                  class: "studio-pane-body mt-0",
                  div {
                    class: "mb-2",
                    onkeydown: move |e: KeyboardEvent| stop_text_input_shortcut_bubble(&e),
                    Input {
                      value: outline_query(),
                      placeholder: locale.t("Filter outline...", "筛选大纲图元…").to_owned(),
                      size: InputSize::Sm,
                      on_value_change: move |q| outline_query.set(q),
                      "aria-label": locale.t("Filter outline", "筛选大纲"),
                    }
                  }
                  if filtered_outline.is_empty() {
                    div {
                      class: "studio-empty-card",
                      span { {locale.t("No matching elements", "无匹配图元")} }
                      if !outline_query().is_empty() {
                        Button {
                          variant: ButtonVariant::Outline,
                          size: ButtonSize::Xs,
                          onclick: move |_| outline_query.set(String::new()),
                          {locale.t("Clear Filter", "清除筛选")}
                        }
                      }
                    }
                  } else {
                    Tree {
                      expanded: Some(expanded_outline()),
                      on_expanded_change: move |next| expanded_outline.set(next),
                      selected: Some(selected_id_for_tree.clone()),
                      on_selected_change: move |id: String| {
                        let found = find_outline_entity(&workspace.read().outline, &id);
                        if let Some(sel) = found {
                          ctx.focus_and_sync(&sel.id);
                        }
                      },
                      toggle_on_select: false,
                      "aria-label": locale.t("Diagram outline", "图表大纲"),
                      for entry in &filtered_outline {
                        OutlineTreeBranch {
                          entry: entry.clone(),
                          on_context_menu: move |(cx, cy, sel): (f64, f64, EntitySelection)| {
                            let keep_multi = sel.kind == EntityKind::Node
                              && workspace.peek().multi_selected_nodes.len() >= 2
                              && workspace
                                .peek()
                                .multi_selected_nodes
                                .iter()
                                .any(|id| id == &sel.id);
                            if keep_multi {
                              workspace.write().selected = Some(sel.clone());
                            } else {
                              workspace.write().set_single_selection(Some(sel.clone()));
                            }
                            ctx.sync_selection_to_js(Some(&sel));
                            ctx_opened_at.set(Some(Instant::now()));
                            context_menu.set(Some(CanvasContextMenuState {
                              client_x: cx,
                              client_y: cy,
                              svg_x: None,
                              svg_y: None,
                              entity: Some(sel),
                            }));
                          },
                        }
                      }
                    }
                  }
                }

                TabsContent {
                  value: "source".to_owned(),
                  class: "studio-pane-body mt-0",
                  {
                    let draft_text = editor_draft();
                    let draft_modified = draft_text != raw_source;
                    let raw_revert = raw_source.clone();
                    let (highlighted_html, gutter_html, err_line) = source_highlight();
                    let auto_on = auto_apply();
                    rsx! {
                      div {
                        class: "studio-editor-wrap",
                        div {
                          class: "shrink-0",
                          onkeydown: move |e: KeyboardEvent| stop_arrow_key_bubble(&e),
                          Toolbar {
                            class: "w-full justify-between",
                            "aria-label": locale.t("IR source editor actions", "IR 源码编辑操作"),
                            "data-testid": "ir-editor-toolbar",
                            ToolbarGroup {
                              "aria-label": locale.t("IR serialization format", "IR 序列化格式"),
                              ToolbarToggle {
                                pressed: format_enum == SourceFormat::Yaml,
                                "data-testid": "tb-format-yaml",
                                onclick: move |_| ctx.do_switch_format(SourceFormat::Yaml),
                                "YAML"
                              }
                              ToolbarToggle {
                                pressed: format_enum == SourceFormat::Json,
                                "data-testid": "tb-format-json",
                                onclick: move |_| ctx.do_switch_format(SourceFormat::Json),
                                "JSON"
                              }
                            }
                            ToolbarSeparator {}
                            ToolbarGroup {
                              "aria-label": locale.t("Apply or revert source edits", "应用或还原源码改动"),
                              ToolbarButton {
                                "data-testid": "tb-ir-font-settings",
                                title: locale.t("Code Editor Font & Settings (⌘,)", "代码字体与设置 (⌘,)"),
                                onclick: move |_| ctx.open_settings_dialog(),
                                "Aa"
                              }
                              ToolbarToggle {
                                pressed: auto_on,
                                "data-testid": "tb-ir-auto",
                                title: locale.t(
                                  "Automatically re-render 300ms after typing stops",
                                  "停止输入 300ms 后自动重新渲染",
                                ),
                                onclick: move |_| {
                                  let next = !auto_apply();
                                  ctx.set_auto_apply_pref(next);
                                  if next && *editor_draft.peek() != workspace.peek().raw_source {
                                    ctx.schedule_ir_auto_apply();
                                  }
                                },
                                {locale.t("Auto", "自动")}
                              }
                              if draft_modified {
                                ToolbarButton {
                                  "data-testid": "tb-ir-revert",
                                  onclick: move |_| editor_draft.set(raw_revert.clone()),
                                  {locale.t("Revert", "还原")}
                                }
                              }
                              ToolbarButton {
                                disabled: !draft_modified && parse_error.is_none(),
                                "data-testid": "tb-ir-apply",
                                class: if draft_modified || parse_error.is_some() {
                                  "bg-primary text-primary-foreground hover:bg-primary/90"
                                } else {
                                  ""
                                },
                                onclick: move |_| ctx.do_apply_editor(),
                                {locale.t("Apply ⌘↵", "应用 ⌘↵")}
                              }
                            }
                          }
                        }
                        div {
                          class: if parse_error.is_some() {
                            "studio-code-host has-error"
                          } else {
                            "studio-code-host"
                          },
                          "data-studio-code-host": "true",
                          div {
                            class: "studio-code-gutter",
                            "data-studio-code-gutter": "true",
                            "aria-hidden": "true",
                            dangerous_inner_html: "{gutter_html}",
                          }
                          div {
                            class: "studio-code-stack",
                            pre {
                              class: "studio-code-pre",
                              "data-studio-code-pre": "true",
                              "aria-hidden": "true",
                              code {
                                "data-testid": "studio-ir-highlight",
                                dangerous_inner_html: "{highlighted_html}",
                              }
                            }
                            textarea {
                              class: "studio-code-editor",
                              "data-testid": "studio-ir-editor",
                              "aria-label": locale.t("Live IR source editor", "实时 IR 源码编辑器"),
                              spellcheck: "false",
                              autocomplete: "off",
                              value: "{draft_text}",
                              oninput: move |e: FormEvent| {
                                editor_draft.set(e.value());
                                if auto_apply() {
                                  ctx.schedule_ir_auto_apply();
                                }
                              },
                              onkeydown: move |e: KeyboardEvent| {
                                let mods = e.modifiers();
                                if (mods.meta() || mods.ctrl()) && e.key() == Key::Enter {
                                  e.prevent_default();
                                  e.stop_propagation();
                                  ctx.do_apply_editor();
                                  return;
                                }
                                stop_text_input_shortcut_bubble(&e);
                              },
                            }
                          }
                        }
                        if let Some(err) = &parse_error {
                          div {
                            class: "studio-code-error-hint",
                            role: "alert",
                            if let Some(ln) = err_line {
                              span { class: "font-mono font-semibold shrink-0", "L{ln}" }
                            }
                            span { class: "truncate", title: "{err}", "{err}" }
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
