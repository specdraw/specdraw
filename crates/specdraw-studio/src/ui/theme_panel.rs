//! Theme preset picker and whitelisted color token overrides tab.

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
pub(crate) fn ThemeTabBody() -> Element {
  let mut ctx = use_context::<StudioCtx>();
  if (ctx.right_collapsed)() || (ctx.right_tab)() != "theme" {
    return rsx! {};
  }
  let mut workspace = ctx.workspace;
  let locale = ctx.locale();
  let ws_read = ctx.workspace.read();
  let doc_preset = ws_read.doc.theme.preset;
  let resolved_doc_theme = ResolvedTheme::resolve(&ws_read.doc.theme);
  let has_theme_token_overrides = !ws_read.doc.theme.tokens.is_empty();
  drop(ws_read);

  rsx! {
                  div {
                    class: "studio-pane-stack",
                  div {
                    class: "studio-section",
                    div { class: "studio-section-title", {locale.t("Preset", "图表主题预设")} }
                    div {
                      class: "studio-field-grid",
                      for preset in ThemePreset::ALL {
                        {
                          let preview = ResolvedTheme::resolve(&ThemeConfig {
                            preset,
                            ..ThemeConfig::default()
                          });
                          rsx! {
                            Button {
                              key: "{preset.as_str()}",
                              variant: if doc_preset == preset {
                                ButtonVariant::Primary
                              } else {
                                ButtonVariant::Outline
                              },
                              size: ButtonSize::Sm,
                              class: "studio-theme-preset-btn",
                              onclick: move |_| ctx.toggle_doc_theme(preset),
                              span {
                                class: "studio-preset-dots",
                                "aria-hidden": "true",
                                span { class: "studio-preset-dot", style: "background: {preview.bg};" }
                                span { class: "studio-preset-dot", style: "background: {preview.accent};" }
                              }
                              span { class: "truncate", "{i18n::theme_preset_short_label(locale, preset)}" }
                            }
                          }
                        }
                      }
                    }
                  }

                  div {
                    class: "studio-section",
                    div {
                      class: "studio-field-row",
                      span { class: "studio-section-title", {locale.t("Token Overrides", "色板 Token 微调")} }
                      Button {
                        variant: ButtonVariant::Ghost,
                        size: ButtonSize::Xs,
                        disabled: !has_theme_token_overrides,
                        onclick: move |_| {
                          if workspace.write().reset_theme_tokens().unwrap_or(false) {
                            ctx.push_notice(
                              locale.t("Tokens Reset", "已重置色板"),
                              locale.t("Restored preset palette defaults.", "已恢复当前预设的默认色板。").to_owned(),
                              NoticeLevel::Info,
                            );
                          }
                        },
                        {locale.t("Reset", "重置")}
                      }
                    }
                    {
                      let token_specs = [
                        (
                          ThemeTokenField::Accent,
                          i18n::theme_token_label(locale, ThemeTokenField::Accent),
                          locale.t("Theme accent token", "主题强调色 Token"),
                          locale.t("Pick theme accent color", "选择主题强调色"),
                          "theme-token-accent",
                          resolved_doc_theme.accent.clone(),
                        ),
                        (
                          ThemeTokenField::Bg,
                          i18n::theme_token_label(locale, ThemeTokenField::Bg),
                          locale.t("Theme background token", "主题背景色 Token"),
                          locale.t("Pick theme background color", "选择主题背景色"),
                          "theme-token-bg",
                          resolved_doc_theme.bg.clone(),
                        ),
                        (
                          ThemeTokenField::Surface,
                          i18n::theme_token_label(locale, ThemeTokenField::Surface),
                          locale.t("Theme surface token", "主题表面色 Token"),
                          locale.t("Pick theme surface color", "选择主题表面色"),
                          "theme-token-surface",
                          resolved_doc_theme.surface.clone(),
                        ),
                        (
                          ThemeTokenField::Border,
                          i18n::theme_token_label(locale, ThemeTokenField::Border),
                          locale.t("Theme border token", "主题边框色 Token"),
                          locale.t("Pick theme border color", "选择主题边框色"),
                          "theme-token-border",
                          resolved_doc_theme.border.clone(),
                        ),
                        (
                          ThemeTokenField::Ink,
                          i18n::theme_token_label(locale, ThemeTokenField::Ink),
                          locale.t("Theme ink token", "主题主文字色 Token"),
                          locale.t("Pick theme ink color", "选择主题主文字色"),
                          "theme-token-ink",
                          resolved_doc_theme.ink.clone(),
                        ),
                        (
                          ThemeTokenField::Muted,
                          i18n::theme_token_label(locale, ThemeTokenField::Muted),
                          locale.t("Theme muted token", "主题次文字色 Token"),
                          locale.t("Pick theme muted color", "选择主题次文字色"),
                          "theme-token-muted",
                          resolved_doc_theme.muted.clone(),
                        ),
                      ];
                      rsx! {
                        div {
                          class: "studio-field-grid",
                          onkeydown: move |e: KeyboardEvent| stop_text_input_shortcut_bubble(&e),
                          for (field, label_text, aria_lbl, picker_lbl, test_id, current_hex) in token_specs {
                            div {
                              key: "{test_id}",
                              label { class: "studio-kv-label", "{label_text}" }
                              ColorPicker {
                                value: current_hex.clone(),
                                placeholder: current_hex,
                                size: ColorPickerSize::Sm,
                                allow_empty: true,
                                picker_label: picker_lbl.to_owned(),
                                "aria-label": aria_lbl,
                                "data-testid": test_id,
                                on_value_change: move |v: String| {
                                  let _ = workspace.write().preview_theme_token(field, &v);
                                },
                                on_value_commit: move |v: String| {
                                  let _ = workspace.write().commit_theme_token(field, &v);
                                },
                              }
                            }
                          }
                        }
                      }
                    }
                  }

                  div {
                    class: "studio-section",
                    div { class: "studio-section-title", {locale.t("Studio Preferences", "应用设置")} }
                    p {
                      class: "text-xs text-muted-foreground",
                      {locale.t("Interface language, window appearance, code editor font & size, and default export options live in Settings.", "界面语言、窗口明暗外观、代码编辑器字体/字号及默认导出项已在「设置」中集中管理。")}
                    }
                    Button {
                      variant: ButtonVariant::Outline,
                      size: ButtonSize::Sm,
                      class: "w-full justify-between",
                      "data-testid": "btn-theme-open-settings",
                      onclick: move |_| ctx.open_settings_dialog(),
                      span { {locale.t("Open Settings…", "打开设置…")} }
                      Kbd { size: KbdSize::Sm, "⌘," }
                    }
                  }

                  div {
                    class: "studio-section",
                    div { class: "studio-section-title", {locale.t("Font Parity", "字体渲染一致性")} }
                    p {
                      class: "text-xs text-muted-foreground",
                      {locale.t(
                        "6 SIL OFL 1.1 bundled faces via @font-face (Inter, JetBrains Mono, Noto Sans SC for SVG parity + Maple Mono CN 2:1 CJK monospace for code).",
                        "内置 6 套 SIL OFL 1.1 开源字体（Inter、JetBrains Mono、Noto Sans SC 保障 SVG 与 CLI 导出像素级一致；Maple Mono CN 提供中英 2:1 等宽代码排版）。",
                      )}
                    }
                  }
                  }

  }
}
