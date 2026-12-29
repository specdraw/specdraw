//! Studio Settings modal dialog (⌘,) mounted outside workbench & Transform container.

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
  CodeFontPreset, LocalePreference, MAX_CODE_FONT_SIZE_PX, MIN_CODE_FONT_SIZE_PX,
  StudioPreferences, UiAppearance, default_preferences_store_path,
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
pub(crate) fn SettingsDialog() -> Element {
  let mut ctx = use_context::<StudioCtx>();
  let mut editor_prefs = ctx.editor_prefs;
  let mut show_grid = ctx.show_grid;
  let mut flow_mode = ctx.flow_mode;
  let mut auto_apply = ctx.auto_apply;
  let mut mermaid_enhance = ctx.mermaid_enhance;
  let mut settings_open = ctx.settings_open;
  let mut recent_files = ctx.recent_files;
  let mut recent_store_sig = ctx.recent_store_sig;
  let mut export_scale = ctx.export_scale;
  let mut export_themes = ctx.export_themes;
  let cur_editor_prefs = (ctx.editor_prefs)();
  let initial_font_dir = cur_editor_prefs.custom_font_dir.clone();
  let mut font_dir_draft = use_signal(move || initial_font_dir);
  let initial_icon_dir = cur_editor_prefs.custom_icon_dir.clone();
  let mut icon_dir_draft = use_signal(move || initial_icon_dir);
  let locale = cur_editor_prefs.effective_locale_with_system(ctx.system_locale);
  let recent_snapshot = (ctx.recent_files)();
  let prefs_path_display = ctx
    .prefs_store_sig
    .peek()
    .as_ref()
    .or(default_preferences_store_path().as_ref())
    .map(|p| p.display().to_string())
    .unwrap_or_else(|| "preferences.json".to_owned());

  rsx! {
    Dialog {
      open: Some(settings_open()),
      on_open_change: move |next| settings_open.set(next),
      DialogOverlay {}
      DialogContent {
        class: "p-4 max-w-xl overflow-hidden rounded-xl",
        "data-testid": "studio-settings-dialog",
        div {
          class: "flex flex-col gap-3",
          div {
            class: "flex items-center justify-between gap-2",
            DialogTitle {
              class: "text-sm font-semibold",
              {locale.t("Settings", "设置")}
            }
            Kbd { size: KbdSize::Sm, "⌘," }
          }
          DialogDescription {
            class: "text-xs text-muted-foreground",
            {locale.t("Application preferences apply immediately and persist across launches. Diagram-specific themes remain inside each .specdraw.yaml file.", "应用级偏好立即生效并自动持久化保存；具体图表的配色与主题仍独立保存在各自的 .specdraw.yaml 文件中。")}
          }
          div {
            class: "studio-settings-body",
            // Group 1: General (Language & Window Appearance)
            div {
              class: "studio-settings-group",
              "data-testid": "settings-group-general",
              div {
                class: "studio-section-title",
                {locale.t("General", "常规")}
              }
              div {
                class: "studio-settings-row",
                div {
                  class: "studio-settings-row-info",
                  label {
                    class: "studio-settings-row-title",
                    r#for: "settings-locale-select",
                    {locale.t("Interface Language", "界面语言")}
                  }
                  span {
                    class: "studio-settings-row-desc",
                    {locale.t("Switches menus, inspector, lint guidance, and command palette live.", "实时切换菜单、检查器、质检建议与命令面板语言，不影响底层 IR 与 CLI。")}
                  }
                }
                div {
                  class: "studio-settings-control",
                  NativeSelect {
                    id: "settings-locale-select",
                    size: NativeSelectSize::Sm,
                    "data-testid": "select-settings-locale",
                    "aria-label": locale.t("Interface Language", "界面语言"),
                    on_value_change: move |v: String| {
                      let mut next = editor_prefs.peek().clone();
                      next.locale = LocalePreference::parse(&v);
                      ctx.apply_editor_prefs(next);
                    },
                    for pref in LocalePreference::ALL {
                      NativeSelectOption {
                        key: "{pref.as_str()}",
                        value: pref.as_str().to_owned(),
                        selected: cur_editor_prefs.locale == pref,
                        "{i18n::locale_preference_label(locale, pref)}"
                      }
                    }
                  }
                }
              }
              div {
                class: "flex flex-col gap-1.5",
                span {
                  class: "studio-settings-row-title",
                  {locale.t("Window Appearance", "窗口外观")}
                }
                div {
                  class: "studio-appearance-grid",
                  role: "group",
                  "aria-label": locale.t("Window Appearance", "窗口外观"),
                  for app_mode in UiAppearance::ALL {
                    button {
                      key: "{app_mode.as_str()}",
                      r#type: "button",
                      class: if cur_editor_prefs.appearance == app_mode {
                        "studio-appearance-btn is-active"
                      } else {
                        "studio-appearance-btn"
                      },
                      "aria-pressed": (cur_editor_prefs.appearance == app_mode).to_string(),
                      "data-testid": "btn-appearance-{app_mode.as_str()}",
                      onclick: move |_| {
                        let mut next = editor_prefs.peek().clone();
                        next.appearance = app_mode;
                        ctx.apply_editor_prefs(next);
                      },
                      "{i18n::ui_appearance_label(locale, app_mode)}"
                    }
                  }
                }
                span {
                  class: "studio-settings-row-desc",
                  "{i18n::ui_appearance_desc(locale, cur_editor_prefs.appearance)}"
                }
              }
            }

            // Group 2: Code Editor (IR & Mermaid typography + Auto-Apply)
            div {
              class: "studio-settings-group",
              "data-testid": "code-editor-font-section",
              div {
                class: "studio-field-row",
                span {
                  class: "studio-section-title",
                  {locale.t("Code Editor", "代码编辑器")}
                }
                Button {
                  variant: ButtonVariant::Ghost,
                  size: ButtonSize::Xs,
                  disabled: cur_editor_prefs.is_code_editor_default(),
                  "data-testid": "btn-code-font-reset",
                  onclick: move |_| {
                    let mut next = editor_prefs.peek().clone();
                    next.reset_code_editor();
                    ctx.apply_editor_prefs(next);
                  },
                  {locale.t("Reset Font", "恢复默认字体")}
                }
              }
              div {
                class: "studio-settings-row",
                div {
                  class: "studio-settings-row-info",
                  label {
                    class: "studio-settings-row-title",
                    r#for: "studio-code-font-select",
                    {locale.t("Code Font (IR & Mermaid)", "代码字体（IR 与 Mermaid）")}
                  }
                  span {
                    class: "studio-settings-row-desc",
                    {locale.t("Built-in Maple Mono CN aligns CJK & Latin 2:1 cleanly.", "内置 Maple Mono CN 严格保持中英 2:1 等宽对齐，亦可切换系统或自定义字体。")}
                  }
                }
                div {
                  class: "studio-settings-control",
                  NativeSelect {
                    id: "studio-code-font-select",
                    size: NativeSelectSize::Sm,
                    "data-testid": "select-code-font",
                    "aria-label": locale.t("Code editor font family", "代码编辑器字体"),
                    on_value_change: move |v: String| {
                      let mut next = editor_prefs.peek().clone();
                      next.font_preset = CodeFontPreset::parse(&v);
                      ctx.apply_editor_prefs(next);
                    },
                    for preset in CodeFontPreset::ALL {
                      NativeSelectOption {
                        key: "{preset.as_str()}",
                        value: preset.as_str().to_owned(),
                        selected: cur_editor_prefs.font_preset == *preset,
                        "{i18n::code_font_preset_label(locale, *preset)}"
                      }
                    }
                  }
                }
              }
              if cur_editor_prefs.font_preset == CodeFontPreset::Custom {
                div {
                  class: "flex flex-col gap-1",
                  onkeydown: move |e: KeyboardEvent| stop_text_input_shortcut_bubble(&e),
                  label {
                    class: "studio-kv-label",
                    r#for: "studio-custom-font-input",
                    {locale.t("Custom Font Family", "自定义字体名称")}
                  }
                  Input {
                    id: "studio-custom-font-input",
                    value: cur_editor_prefs.custom_font_family.clone(),
                    placeholder: locale.t(
                      "e.g. Monaco, Fira Code, Sarasa Mono SC",
                      "例如：Monaco, Fira Code, Sarasa Mono SC",
                    ).to_owned(),
                    size: InputSize::Sm,
                    "data-testid": "input-custom-code-font",
                    "aria-label": locale.t("Custom code editor font family", "自定义代码编辑器字体"),
                    on_value_change: move |v: String| {
                      let mut next = editor_prefs.peek().clone();
                      next.custom_font_family = v;
                      ctx.apply_editor_prefs(next);
                    },
                  }
                }
              }
              div {
                class: "studio-settings-row",
                div {
                  class: "studio-settings-row-info",
                  span {
                    class: "studio-settings-row-title",
                    {locale.t("Font Size", "字号大小")}
                  }
                  span {
                    class: "studio-settings-row-desc",
                    {locale.t("Synced across line-number gutter, highlight layer, and input caret.", "同步控制行号槽、高亮层与编辑光标的整数行高。")}
                  }
                }
                div {
                  class: "studio-font-size-stepper",
                  Button {
                    variant: ButtonVariant::Outline,
                    size: ButtonSize::Xs,
                    disabled: cur_editor_prefs.font_size_px <= MIN_CODE_FONT_SIZE_PX,
                    "data-testid": "btn-code-font-dec",
                    "aria-label": locale.t("Decrease code editor font size", "减小代码字号"),
                    onclick: move |_| {
                      let mut next = editor_prefs.peek().clone();
                      next.font_size_px = next.font_size_px.saturating_sub(1);
                      ctx.apply_editor_prefs(next);
                    },
                    "−"
                  }
                  span {
                    class: "studio-font-size-readout",
                    "data-testid": "code-font-size-value",
                    "{cur_editor_prefs.font_size_px}px"
                  }
                  Button {
                    variant: ButtonVariant::Outline,
                    size: ButtonSize::Xs,
                    disabled: cur_editor_prefs.font_size_px >= MAX_CODE_FONT_SIZE_PX,
                    "data-testid": "btn-code-font-inc",
                    "aria-label": locale.t("Increase code editor font size", "增大代码字号"),
                    onclick: move |_| {
                      let mut next = editor_prefs.peek().clone();
                      next.font_size_px = next.font_size_px.saturating_add(1);
                      ctx.apply_editor_prefs(next);
                    },
                    "+"
                  }
                }
              }
              div {
                class: "studio-code-preview",
                "data-testid": "code-font-preview",
                "id: order_flow  # 订单履约 0O 1lI -> ==>"
              }
              div {
                class: "studio-settings-row",
                div {
                  class: "studio-settings-row-info",
                  span {
                    class: "studio-settings-row-title",
                    {locale.t("Auto-Apply IR Edits", "IR 编辑自动渲染")}
                  }
                  span {
                    class: "studio-settings-row-desc",
                    {locale.t("Re-render canvas 300ms after typing stops without losing camera position.", "停止输入 300ms 后自动重新渲染画布，并保持当前视口位置。")}
                  }
                }
                Switch {
                  checked: auto_apply(),
                  size: SwitchSize::Sm,
                  "data-testid": "switch-settings-auto-apply",
                  "aria-label": locale.t("Auto-Apply IR Edits", "IR 编辑自动渲染"),
                  on_checked_change: move |v| ctx.set_auto_apply_pref(v),
                }
              }
            }

            // Group 3: Canvas & Import
            div {
              class: "studio-settings-group",
              "data-testid": "settings-group-canvas",
              div {
                class: "studio-section-title",
                {locale.t("Canvas & Import", "画布与导入")}
              }
              div {
                class: "studio-settings-row",
                div {
                  class: "studio-settings-row-info",
                  span {
                    class: "studio-settings-row-title",
                    {locale.t("Show Canvas Dot Grid", "显示画布点阵网格")}
                  }
                  span {
                    class: "studio-settings-row-desc",
                    {locale.t("Subtle dot matrix backdrop for visual alignment on the stage.", "在画布背景显示低干扰对齐点阵网格。")}
                  }
                }
                Switch {
                  checked: show_grid(),
                  size: SwitchSize::Sm,
                  "data-testid": "switch-settings-grid",
                  "aria-label": locale.t("Show Canvas Dot Grid", "显示画布点阵网格"),
                  on_checked_change: move |v| ctx.set_show_grid_pref(v),
                }
              }
              div {
                class: "studio-settings-row",
                div {
                  class: "studio-settings-row-info",
                  label {
                    class: "studio-settings-row-title",
                    r#for: "settings-flow-mode-select",
                    {locale.t("Default Flow Animation", "默认连线流动模式")}
                  }
                  span {
                    class: "studio-settings-row-desc",
                    {locale.t("On Hover keeps idle CPU/GPU at 0% while highlighting dependencies on hover.", "「悬停流动」可在空闲时保持 0% CPU/GPU 占用，悬停节点时动态展示依赖流向。")}
                  }
                }
                div {
                  class: "studio-settings-control",
                  NativeSelect {
                    id: "settings-flow-mode-select",
                    size: NativeSelectSize::Sm,
                    "data-testid": "select-settings-flow-mode",
                    "aria-label": locale.t("Default Flow Animation", "默认连线流动模式"),
                    on_value_change: move |v: String| {
                      ctx.set_flow_mode_pref(FlowPreviewMode::parse(&v));
                    },
                    for fm in FlowPreviewMode::ALL {
                      NativeSelectOption {
                        key: "{fm.as_str()}",
                        value: fm.as_str().to_owned(),
                        selected: flow_mode() == fm,
                        "{i18n::flow_mode_option_label(locale, fm)}"
                      }
                    }
                  }
                }
              }
              div {
                class: "studio-settings-row",
                div {
                  class: "studio-settings-row-info",
                  span {
                    class: "studio-settings-row-title",
                    {locale.t("Mermaid Auto-Enhance", "Mermaid 导入自动美学强化")}
                  }
                  span {
                    class: "studio-settings-row-desc",
                    {locale.t("Assign semantic tones and animate primary paths when importing Mermaid.", "导入 Mermaid 时按节点角色自动补色并高亮主链路（保留已有显式样式）。")}
                  }
                }
                Switch {
                  checked: mermaid_enhance(),
                  size: SwitchSize::Sm,
                  "data-testid": "switch-settings-mermaid-enhance",
                  "aria-label": locale.t("Mermaid Auto-Enhance", "Mermaid 导入自动美学强化"),
                  on_checked_change: move |v| ctx.set_mermaid_enhance_pref(v),
                }
              }
              div {
                class: "flex flex-col gap-1.5 pt-1",
                label {
                  class: "studio-settings-row-title",
                  r#for: "settings-custom-font-dir-input",
                  {locale.t("Custom Diagram Font Directory", "图表自定义字体目录")}
                }
                span {
                  class: "studio-settings-row-desc",
                  {locale.t("Optional folder containing .ttf/.otf/.ttc fonts (Traditional Chinese, Japanese, math, or brand fonts). Leave empty for deterministic bundled fonts.", "可选填写包含 .ttf/.otf/.ttc 字体的本地目录（按需扩展繁体中文、日文、生僻字或品牌字体）；留空则仅使用内置 SIL OFL 确定性字体。")}
                }
                div {
                  class: "flex items-center gap-1.5",
                  Input {
                    id: "settings-custom-font-dir-input",
                    value: font_dir_draft(),
                    placeholder: locale.t("/path/to/fonts", "/path/to/fonts").to_owned(),
                    size: InputSize::Sm,
                    "data-testid": "input-settings-font-dir",
                    "aria-label": locale.t("Custom Diagram Font Directory", "图表自定义字体目录"),
                    on_value_change: move |v: String| font_dir_draft.set(v),
                  }
                  Button {
                    variant: ButtonVariant::Outline,
                    size: ButtonSize::Xs,
                    "data-testid": "btn-settings-apply-font-dir",
                    onclick: move |_| {
                      let next_dir = font_dir_draft.peek().clone();
                      ctx.apply_custom_font_dir(next_dir);
                    },
                    {locale.t("Apply", "应用")}
                  }
                  if !cur_editor_prefs.custom_font_dir.is_empty() {
                    Button {
                      variant: ButtonVariant::Ghost,
                      size: ButtonSize::Xs,
                      "data-testid": "btn-settings-clear-font-dir",
                      onclick: move |_| {
                        font_dir_draft.set(String::new());
                        ctx.apply_custom_font_dir(String::new());
                      },
                      {locale.t("Clear", "清空")}
                    }
                  }
                }
              }
              div {
                class: "flex flex-col gap-1.5 pt-1",
                label {
                  class: "studio-settings-row-title",
                  r#for: "settings-custom-icon-dir-input",
                  {locale.t("Custom SVG Icon Directory", "自定义 SVG 图标目录")}
                }
                span {
                  class: "studio-settings-row-desc",
                  {locale.t("Optional folder containing sanitized .svg team/brand icons (normalized to 24×24 and theme-colored across all 5 themes; scripts/external links rejected).", "可选填写包含私有 .svg 图标的本地目录（自动安全清洗、归一化至 24×24 并适配全 5 套主题配色；拒绝脚本与外链）。")}
                }
                div {
                  class: "flex items-center gap-1.5",
                  Input {
                    id: "settings-custom-icon-dir-input",
                    value: icon_dir_draft(),
                    placeholder: locale.t("/path/to/icons", "/path/to/icons").to_owned(),
                    size: InputSize::Sm,
                    "data-testid": "input-settings-icon-dir",
                    "aria-label": locale.t("Custom SVG Icon Directory", "自定义 SVG 图标目录"),
                    on_value_change: move |v: String| icon_dir_draft.set(v),
                  }
                  Button {
                    variant: ButtonVariant::Outline,
                    size: ButtonSize::Xs,
                    "data-testid": "btn-settings-apply-icon-dir",
                    onclick: move |_| {
                      let next_dir = icon_dir_draft.peek().clone();
                      ctx.apply_custom_icon_dir(next_dir);
                    },
                    {locale.t("Apply", "应用")}
                  }
                  if !cur_editor_prefs.custom_icon_dir.is_empty() {
                    Button {
                      variant: ButtonVariant::Ghost,
                      size: ButtonSize::Xs,
                      "data-testid": "btn-settings-clear-icon-dir",
                      onclick: move |_| {
                        icon_dir_draft.set(String::new());
                        ctx.apply_custom_icon_dir(String::new());
                      },
                      {locale.t("Clear", "清空")}
                    }
                  }
                }
              }
            }

            // Group 4: Export & Data
            div {
              class: "studio-settings-group",
              "data-testid": "settings-group-export",
              div {
                class: "studio-section-title",
                {locale.t("Export & Data", "导出与数据")}
              }
              div {
                class: "studio-settings-row",
                div {
                  class: "studio-settings-row-info",
                  label {
                    class: "studio-settings-row-title",
                    r#for: "settings-png-scale-select",
                    {locale.t("Default PNG Scale", "默认 PNG 导出倍率")}
                  }
                  span {
                    class: "studio-settings-row-desc",
                    {locale.t("Used for single-file PNG export, batch bundles, and Copy PNG.", "用于单文件 PNG 导出、批量导出包与剪贴板拷贝 PNG。")}
                  }
                }
                div {
                  class: "studio-settings-control",
                  NativeSelect {
                    id: "settings-png-scale-select",
                    size: NativeSelectSize::Sm,
                    "data-testid": "select-settings-png-scale",
                    "aria-label": locale.t("Default PNG Scale", "默认 PNG 导出倍率"),
                    on_value_change: move |v: String| {
                      if let Ok(parsed) = v.parse::<u8>() {
                        ctx.set_export_scale_pref(parsed);
                      }
                    },
                    for scale in [1_u8, 2, 3] {
                      NativeSelectOption {
                        key: "scale-{scale}",
                        value: scale.to_string(),
                        selected: cur_editor_prefs.default_png_scale == scale,
                        "{i18n::png_scale_label(locale, scale)}"
                      }
                    }
                  }
                }
              }
              div {
                class: "studio-settings-row",
                div {
                  class: "studio-settings-row-info",
                  label {
                    class: "studio-settings-row-title",
                    r#for: "settings-export-themes-select",
                    {locale.t("Default Export Theme Bundle", "默认导出主题包")}
                  }
                  span {
                    class: "studio-settings-row-desc",
                    {locale.t("Pre-selected theme set in the Export tab.", "右侧「导出」面板默认选中的主题范围。")}
                  }
                }
                div {
                  class: "studio-settings-control",
                  NativeSelect {
                    id: "settings-export-themes-select",
                    size: NativeSelectSize::Sm,
                    "data-testid": "select-settings-export-themes",
                    "aria-label": locale.t("Default Export Theme Bundle", "默认导出主题包"),
                    on_value_change: move |v: String| {
                      ctx.set_export_themes_pref(ExportThemeMode::parse(&v));
                    },
                    for mode in [
                      ExportThemeMode::Both,
                      ExportThemeMode::All,
                      ExportThemeMode::Current,
                      ExportThemeMode::Light,
                      ExportThemeMode::Dark,
                    ] {
                      NativeSelectOption {
                        key: "{mode.as_str()}",
                        value: mode.as_str().to_owned(),
                        selected: export_themes() == mode,
                        "{i18n::export_theme_mode_label(locale, mode)}"
                      }
                    }
                  }
                }
              }
              div {
                class: "flex flex-col gap-1",
                span {
                  class: "studio-kv-label",
                  {locale.t("Preferences File", "配置文件路径")}
                }
                div {
                  class: "studio-settings-path",
                  title: "{prefs_path_display}",
                  "data-testid": "settings-prefs-path",
                  "{prefs_path_display}"
                }
              }
              div {
                class: "flex items-center justify-between gap-2 pt-1",
                Button {
                  variant: ButtonVariant::Outline,
                  size: ButtonSize::Xs,
                  disabled: recent_snapshot.is_empty(),
                  "data-testid": "btn-settings-clear-recent",
                  onclick: move |_| {
                    let store = recent_store_sig.peek().clone();
                    let _ = clear_recent_files(store.as_deref());
                    recent_files.set(Vec::new());
                    ctx.push_notice(
                      locale.t("Recent Files Cleared", "已清空最近打开记录"),
                      locale.t(
                        "Removed all entries from Open Recent.",
                        "已移除「最近打开」中的全部历史路径。",
                      ).to_owned(),
                      NoticeLevel::Info,
                    );
                  },
                  {format!("{} ({})", locale.t("Clear Recent Files", "清空最近文件"), recent_snapshot.len())}
                }
                Button {
                  variant: ButtonVariant::Ghost,
                  size: ButtonSize::Xs,
                  disabled: cur_editor_prefs.is_default(),
                  "data-testid": "btn-settings-reset-all",
                  onclick: move |_| {
                    let defaults = StudioPreferences::default();
                    if !cur_editor_prefs.custom_font_dir.is_empty() {
                      font_dir_draft.set(String::new());
                      ctx.apply_custom_font_dir(String::new());
                    }
                    if !cur_editor_prefs.custom_icon_dir.is_empty() {
                      icon_dir_draft.set(String::new());
                      ctx.apply_custom_icon_dir(String::new());
                    }
                    ctx.apply_editor_prefs(defaults.clone());
                    show_grid.set(defaults.show_grid);
                    flow_mode.set(defaults.default_flow_mode);
                    auto_apply.set(defaults.auto_apply_ir);
                    mermaid_enhance.set(defaults.mermaid_auto_enhance);
                    export_scale.set(f32::from(defaults.default_png_scale));
                    export_themes.set(defaults.default_export_themes);
                    ctx.push_notice(
                      locale.t("Settings Reset", "已恢复默认设置"),
                      locale.t(
                        "All application preferences restored to defaults.",
                        "已将全部应用级偏好恢复为出厂默认值。",
                      ).to_owned(),
                      NoticeLevel::Info,
                    );
                  },
                  {locale.t("Reset All Settings", "恢复全部默认设置")}
                }
              }
            }
          }
          div {
            class: "flex items-center justify-end gap-2",
            Button {
              variant: ButtonVariant::Primary,
              size: ButtonSize::Sm,
              "data-testid": "btn-settings-done",
              onclick: move |_| settings_open.set(false),
              {locale.t("Done", "完成")}
            }
          }
        }
      }
    }
  }
}
