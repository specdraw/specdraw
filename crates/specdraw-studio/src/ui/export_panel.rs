//! Clipboard copy, single-file Save As, and multi-theme SVG / PNG / PDF bundle export tab.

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
pub(crate) fn ExportTabBody() -> Element {
  let mut ctx = use_context::<StudioCtx>();
  if (ctx.right_collapsed)() || (ctx.right_tab)() != "export" {
    return rsx! {};
  }
  let mut export_dir = ctx.export_dir;
  let mut export_svg = ctx.export_svg;
  let mut export_png = ctx.export_png;
  let mut export_pdf = ctx.export_pdf;
  let mut export_pptx = ctx.export_pptx;
  let mut export_scale = ctx.export_scale;
  let mut export_themes = ctx.export_themes;
  let mut last_exports = ctx.last_exports;
  let export_busy = (ctx.export_in_progress)();
  let is_exporting = export_busy.is_some();
  let locale = ctx.locale();
  let doc_preset = ctx.workspace.read().doc.theme.preset;

  rsx! {
                  div {
                    class: "studio-pane-stack",
                  if let Some(status_text) = export_busy {
                    div {
                      class: "studio-export-progress",
                      "data-testid": "studio-export-progress",
                      role: "status",
                      "aria-live": "polite",
                      span { class: "studio-export-progress-dot", "aria-hidden": "true" }
                      span { "{status_text}" }
                    }
                  }
                  div {
                    class: "studio-section",
                    div { class: "studio-section-title", {locale.t("Quick Clipboard", "快捷剪贴板")} }
                    div {
                      class: "studio-action-grid-3",
                      Button {
                        variant: ButtonVariant::Primary,
                        size: ButtonSize::Xs,
                        disabled: is_exporting,
                        "data-testid": "btn-copy-png",
                        onclick: move |_| ctx.do_copy_png(),
                        {if is_exporting {
                          locale.t("Exporting…", "导出中…")
                        } else {
                          locale.t("Copy PNG", "拷贝 PNG")
                        }}
                      }
                      Button {
                        variant: ButtonVariant::Outline,
                        size: ButtonSize::Xs,
                        "data-testid": "btn-copy-svg",
                        onclick: move |_| ctx.do_copy_svg(),
                        {locale.t("Copy SVG", "拷贝 SVG")}
                      }
                      Button {
                        variant: ButtonVariant::Outline,
                        size: ButtonSize::Xs,
                        "data-testid": "btn-copy-ir",
                        onclick: move |_| ctx.do_copy_ir(),
                        {locale.t("Copy IR", "拷贝 IR")}
                      }
                    }
                    div {
                      class: "studio-section-title",
                      {if locale.is_zh() {
                        format!("单文件另存为（{}）", i18n::theme_preset_short_label(locale, doc_preset))
                      } else {
                        format!("Single File Save As ({})", doc_preset.label())
                      }}
                    }
                    div {
                      class: "studio-actions-grid",
                      Button {
                        variant: ButtonVariant::Outline,
                        size: ButtonSize::Xs,
                        disabled: is_exporting,
                        "data-testid": "btn-save-svg",
                        onclick: move |_| ctx.do_export_single_as(SingleExportFormat::Svg),
                        "SVG…"
                      }
                      Button {
                        variant: ButtonVariant::Outline,
                        size: ButtonSize::Xs,
                        disabled: is_exporting,
                        "data-testid": "btn-save-png",
                        onclick: move |_| ctx.do_export_single_as(SingleExportFormat::Png),
                        "PNG…"
                      }
                      Button {
                        variant: ButtonVariant::Outline,
                        size: ButtonSize::Xs,
                        disabled: is_exporting,
                        "data-testid": "btn-save-pdf",
                        onclick: move |_| ctx.do_export_single_as(SingleExportFormat::Pdf),
                        "PDF…"
                      }
                      Button {
                        variant: ButtonVariant::Outline,
                        size: ButtonSize::Xs,
                        disabled: is_exporting,
                        "data-testid": "btn-save-pptx",
                        onclick: move |_| ctx.do_export_single_as(SingleExportFormat::Pptx),
                        "PPTX…"
                      }
                    }
                  }

                  div {
                    class: "studio-section",
                    div { class: "studio-section-title", {locale.t("Batch Bundle Directory", "批量导出目录")} }
                    div {
                      class: "flex items-center gap-1.5",
                      onkeydown: move |e: KeyboardEvent| stop_text_input_shortcut_bubble(&e),
                      div {
                        class: "flex-1 min-w-0",
                        Input {
                          value: export_dir(),
                          placeholder: "exports".to_owned(),
                          size: InputSize::Sm,
                          "aria-label": locale.t("Export output directory", "导出输出目录"),
                          on_value_change: move |v| export_dir.set(v),
                        }
                      }
                      Button {
                        variant: ButtonVariant::Outline,
                        size: ButtonSize::Xs,
                        onclick: move |_| ctx.do_pick_export_dir(),
                        {locale.t("Browse", "浏览")}
                      }
                    }
                  }

                  div {
                    class: "studio-section",
                    div { class: "studio-section-title", {locale.t("Themes & Formats", "主题与导出格式")} }
                    div {
                      label { class: "studio-kv-label", {locale.t("Theme Bundle", "主题范围")} }
                      NativeSelect {
                        size: NativeSelectSize::Sm,
                        "aria-label": locale.t("Export theme mode", "导出主题范围"),
                        on_value_change: move |v: String| {
                          ctx.set_export_themes_pref(ExportThemeMode::parse(&v));
                        },
                        NativeSelectOption {
                          value: "both".to_owned(),
                          selected: export_themes() == ExportThemeMode::Both,
                          {locale.t("Both (Light + Dark)", "双主题（浅色 + 深色）")}
                        }
                        NativeSelectOption {
                          value: "all".to_owned(),
                          selected: export_themes() == ExportThemeMode::All,
                          {locale.t("All 5 Themes", "全部 5 套主题")}
                        }
                        NativeSelectOption {
                          value: "current".to_owned(),
                          selected: export_themes() == ExportThemeMode::Current,
                          {if locale.is_zh() {
                            format!("仅当前主题（{}）", i18n::theme_preset_short_label(locale, doc_preset))
                          } else {
                            format!("Active Theme ({})", doc_preset.label())
                          }}
                        }
                        NativeSelectOption {
                          value: "light".to_owned(),
                          selected: export_themes() == ExportThemeMode::Light,
                          {locale.t("Editorial Light only", "仅浅色主题")}
                        }
                        NativeSelectOption {
                          value: "dark".to_owned(),
                          selected: export_themes() == ExportThemeMode::Dark,
                          {locale.t("Editorial Dark only", "仅深色主题")}
                        }
                      }
                    }
                    div {
                      class: "studio-field-row",
                      span { class: "text-xs", {locale.t("Standard SVG (zero foreignObject)", "标准纯 SVG（零 foreignObject）")} }
                      Switch {
                        checked: export_svg(),
                        size: SwitchSize::Sm,
                        "aria-label": locale.t("Export SVG", "导出 SVG"),
                        on_checked_change: move |v| export_svg.set(v),
                      }
                    }
                    div {
                      class: "studio-field-row",
                      span { class: "text-xs", {locale.t("Raster PNG (resvg)", "位图 PNG（resvg）")} }
                      Switch {
                        checked: export_png(),
                        size: SwitchSize::Sm,
                        "aria-label": locale.t("Export PNG", "导出 PNG"),
                        on_checked_change: move |v| export_png.set(v),
                      }
                    }
                    div {
                      class: "studio-field-row",
                      span { class: "text-xs", {locale.t("Vector PDF (svg2pdf)", "矢量 PDF（svg2pdf）")} }
                      Switch {
                        checked: export_pdf(),
                        size: SwitchSize::Sm,
                        "aria-label": locale.t("Export PDF", "导出 PDF"),
                        on_checked_change: move |v| export_pdf.set(v),
                      }
                    }
                    div {
                      class: "studio-field-row",
                      span { class: "text-xs", {locale.t("Editable PPTX (DrawingML)", "可编辑矢量 PPTX（DrawingML）")} }
                      Switch {
                        checked: export_pptx(),
                        size: SwitchSize::Sm,
                        "aria-label": locale.t("Export PPTX", "导出 PPTX"),
                        on_checked_change: move |v| export_pptx.set(v),
                      }
                    }
                    div {
                      label { class: "studio-kv-label", {locale.t("PNG Scale", "PNG 倍率")} }
                      NativeSelect {
                        size: NativeSelectSize::Sm,
                        "aria-label": locale.t("Export PNG scale", "PNG 导出倍率"),
                        on_value_change: move |v: String| {
                          if let Ok(parsed) = v.parse::<u8>() {
                            ctx.set_export_scale_pref(parsed);
                          }
                        },
                        NativeSelectOption { value: "1".to_owned(), selected: (export_scale() - 1.0).abs() < 0.01, "{i18n::png_scale_label(locale, 1)}" }
                        NativeSelectOption { value: "2".to_owned(), selected: (export_scale() - 2.0).abs() < 0.01, "{i18n::png_scale_label(locale, 2)}" }
                        NativeSelectOption { value: "3".to_owned(), selected: (export_scale() - 3.0).abs() < 0.01, "{i18n::png_scale_label(locale, 3)}" }
                      }
                    }
                    Button {
                      variant: ButtonVariant::Primary,
                      size: ButtonSize::Sm,
                      class: "w-full",
                      disabled: is_exporting,
                      "data-testid": "btn-export-bundle",
                      onclick: move |_| ctx.do_export_bundle(),
                      {if is_exporting {
                        locale.t("Exporting in Background…", "正在后台导出…").to_owned()
                      } else {
                        i18n::export_button_label(locale, export_themes(), doc_preset)
                      }}
                    }
                  }

                  if !last_exports().is_empty() {
                    div {
                      class: "studio-section",
                      div { class: "studio-section-title", {locale.t("Last Exported", "最近导出产物")} }
                      for art in last_exports() {
                        {
                          let path_str = art.path.display().to_string();
                          let kb = (art.bytes / 1024).max(1);
                          rsx! {
                            div {
                              class: "studio-kv",
                              span { class: "studio-kv-val", "{art.format.to_uppercase()} · {art.theme}" }
                              span { class: "studio-kv-label", "{path_str} ({kb} KB)" }
                            }
                          }
                        }
                      }
                    }
                  }
                  }

  }
}
