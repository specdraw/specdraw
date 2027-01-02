//! Modal Studio overlays mounted outside `ResizablePanelGroup` and Transform container.
//!
//! Heavy computations (`build_command_actions_for_locale`, `rank_command_actions`,
//! and `highlight_mermaid_html`) are memoized via `use_memo` and short-circuited
//! whenever their parent dialog is closed.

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
use specdraw_core::import::ImportTargetKind;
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
  CanvasContextMenuState, IMPORT_SAMPLE_CARGO, IMPORT_SAMPLE_COMPOSE, IMPORT_SAMPLE_GHA,
  IMPORT_SAMPLE_GRAPHQL, IMPORT_SAMPLE_K8S, IMPORT_SAMPLE_OPENAPI, IMPORT_SAMPLE_PRISMA,
  IMPORT_SAMPLE_PROTO, IMPORT_SAMPLE_SQL, IMPORT_SAMPLE_TERRAFORM, MERMAID_SAMPLE_C4,
  MERMAID_SAMPLE_CLASS, MERMAID_SAMPLE_ER, MERMAID_SAMPLE_FLOW, MERMAID_SAMPLE_GANTT,
  MERMAID_SAMPLE_MINDMAP, MERMAID_SAMPLE_SEQ, MERMAID_SAMPLE_STATE, PendingReplaceAction, STAGE_ID,
  StudioCtx,
};
use crate::viewport::ViewportCommand;

#[component]
pub(crate) fn CommandPaletteDialog() -> Element {
  let mut ctx = use_context::<StudioCtx>();
  let mut command_open = ctx.command_open;
  let mut command_query = ctx.command_query;
  let locale = ctx.locale();

  let all_commands_memo = use_memo(move || {
    if !(ctx.command_open)() {
      return Vec::new();
    }
    let loc = ctx.locale();
    let mut actions = ctx.workspace.read().build_command_actions_for_locale(loc);
    let recent_snapshot = (ctx.recent_files)();
    for (idx, path) in recent_snapshot.iter().enumerate() {
      let fname = format_recent_label(path);
      let en_lbl = format!("Open Recent: {fname}");
      actions.push(CommandAction {
        id: format!("recent:{idx}"),
        group: "Recent Files",
        label: if loc.is_zh() {
          format!("最近打开：{fname}")
        } else {
          en_lbl.clone()
        },
        keywords: if loc.is_zh() { en_lbl } else { String::new() },
        shortcut: None,
      });
    }
    actions
  });

  let matching_commands_memo = use_memo(move || {
    if !(ctx.command_open)() {
      return Vec::new();
    }
    let query = (ctx.command_query)();
    rank_command_actions(all_commands_memo(), &query, 24)
  });

  let matching_commands = matching_commands_memo();

  rsx! {
    Dialog {
      open: Some(command_open()),
      on_open_change: move |next| command_open.set(next),
      DialogOverlay {}
      DialogContent {
        class: "p-0 overflow-hidden rounded-xl",
        "data-studio-command-dialog": "true",
        DialogTitle { class: "sr-only", {locale.t("SpecDraw Command Palette", "SpecDraw 命令面板")} }
        DialogDescription {
          class: "sr-only",
          {locale.t("Search entities, themes, and export actions", "搜索图元、主题与导出命令")}
        }
        Command {
          "data-testid": "studio-command-palette",
          on_select: move |action_id: String| ctx.execute_command(action_id),
          CommandInput {
            class: "border-b border-border rounded-none",
            value: command_query(),
            placeholder: locale.t(
              "Search nodes, themes, export actions...",
              "搜索节点、主题、导出或设置（支持中英文关键词）…",
            ).to_owned(),
            oninput: move |e: FormEvent| command_query.set(e.value()),
          }
          CommandList {
            if matching_commands.is_empty() {
              CommandEmpty { {locale.t("No matching commands or entities.", "未找到匹配的命令或图元。")} }
            } else {
              CommandGroup {
                CommandLabel { {locale.t("Commands & Entities", "命令与图元")} }
                for action in &matching_commands {
                  {
                    let display_cmd_label = strip_display_backticks(&action.label);
                    rsx! {
                      CommandItem {
                        id: format!("cmd-item-{}", action.id.replace(':', "-")),
                        value: Some(action.id.clone()),
                        "data-testid": format!("cmd-action-{}", action.id.replace(':', "-")),
                        span { "{display_cmd_label}" }
                        if let Some(sc) = action.shortcut {
                          CommandShortcut { "{sc}" }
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
}

#[component]
pub(crate) fn MermaidImportDialog() -> Element {
  let mut ctx = use_context::<StudioCtx>();
  let mut mermaid_open = ctx.mermaid_open;
  let mut mermaid_draft = ctx.mermaid_draft;
  let mut mermaid_enhance = ctx.mermaid_enhance;
  let mut import_target = ctx.import_target;
  let mut mermaid_error = ctx.mermaid_error;
  let locale = ctx.locale();

  let mmd_highlight = use_memo(move || {
    if !(ctx.mermaid_open)() {
      return (String::new(), String::new());
    }
    let draft = (ctx.mermaid_draft)();
    let err = (ctx.mermaid_error)();
    let err_line = highlight::extract_error_line(err.as_deref());
    let trimmed = draft.trim_start();
    let looks_json = trimmed.starts_with('{');
    let looks_yaml_spec = trimmed.starts_with("openapi:")
      || trimmed.starts_with("services:")
      || trimmed.starts_with("apiVersion:")
      || draft.lines().take(10).any(|l| {
        let s = l.trim_start();
        s.starts_with("openapi:")
          || s.starts_with("apiVersion:")
          || s == "services:"
          || s.starts_with("services:")
      });
    let html = if looks_json {
      highlight::highlight_ir_html(&draft, SourceFormat::Json, err_line, None)
    } else if looks_yaml_spec {
      highlight::highlight_ir_html(&draft, SourceFormat::Yaml, err_line, None)
    } else {
      highlight::highlight_mermaid_html(&draft, err_line)
    };
    let gutter = highlight::gutter_html(&draft, err_line, None);
    (html, gutter)
  });

  rsx! {
    Dialog {
      open: Some(mermaid_open()),
      on_open_change: move |next| {
        mermaid_open.set(next);
        if !next {
          mermaid_error.set(None);
        }
      },
      DialogOverlay {}
      DialogContent {
        class: "max-w-xl p-4 overflow-hidden rounded-xl",
        "data-studio-mermaid-dialog": "true",
        "data-testid": "studio-mermaid-dialog",
        div {
          class: "flex flex-col gap-3",
          div {
            class: "flex items-center justify-between gap-2 flex-wrap",
            DialogTitle {
              class: "text-sm font-semibold whitespace-nowrap shrink-0",
              {locale.t("Import Diagram Source", "导入外部源码")}
            }
            {
              let cur_draft = mermaid_draft();
              let presets = [
                ("flow", locale.t("Flow", "流程图"), MERMAID_SAMPLE_FLOW),
                ("seq", locale.t("Sequence", "时序图"), MERMAID_SAMPLE_SEQ),
                ("mindmap", locale.t("Mindmap", "导图"), MERMAID_SAMPLE_MINDMAP),
                ("class", locale.t("Class", "类图"), MERMAID_SAMPLE_CLASS),
                ("er", "ER", MERMAID_SAMPLE_ER),
                ("state", locale.t("State", "状态机"), MERMAID_SAMPLE_STATE),
                ("c4", "C4", MERMAID_SAMPLE_C4),
                ("gantt", locale.t("Gantt", "甘特图"), MERMAID_SAMPLE_GANTT),
              ];
              rsx! {
                div {
                  class: "studio-segmented",
                  role: "group",
                  "aria-label": locale.t("Mermaid sample presets", "Mermaid 示例模板"),
                  for (pid, label, sample_src) in presets {
                    {
                      let active = cur_draft.trim() == sample_src.trim();
                      rsx! {
                        button {
                          key: "{pid}",
                          r#type: "button",
                          class: if active { "studio-segmented-btn is-active" } else { "studio-segmented-btn" },
                          "data-testid": "mermaid-preset-{pid}",
                          onclick: move |_| {
                            mermaid_error.set(None);
                            import_target.set(ImportTargetKind::Auto);
                            mermaid_draft.set(sample_src.to_owned());
                          },
                          "{label}"
                        }
                      }
                    }
                  }
                }
              }
            }
          }
          div {
            class: "flex items-center justify-between gap-2 flex-wrap",
            {
              let cur_draft = mermaid_draft();
              let code_presets = [
                ("sql", "SQL", IMPORT_SAMPLE_SQL),
                ("prisma", "Prisma", IMPORT_SAMPLE_PRISMA),
                ("compose", "Compose", IMPORT_SAMPLE_COMPOSE),
                ("k8s", "K8s", IMPORT_SAMPLE_K8S),
                ("proto", "Proto", IMPORT_SAMPLE_PROTO),
                ("graphql", "GraphQL", IMPORT_SAMPLE_GRAPHQL),
                ("terraform", "Terraform", IMPORT_SAMPLE_TERRAFORM),
                ("gha", "Actions", IMPORT_SAMPLE_GHA),
                ("cargo", "Cargo", IMPORT_SAMPLE_CARGO),
                ("openapi", "OpenAPI", IMPORT_SAMPLE_OPENAPI),
              ];
              rsx! {
                div {
                  class: "studio-segmented",
                  role: "group",
                  "aria-label": locale.t("Code and schema presets", "代码与 Schema 示例模板"),
                  for (pid, label, sample_src) in code_presets {
                    {
                      let active = cur_draft.trim() == sample_src.trim();
                      rsx! {
                        button {
                          key: "{pid}",
                          r#type: "button",
                          class: if active { "studio-segmented-btn is-active" } else { "studio-segmented-btn" },
                          "data-testid": "import-preset-{pid}",
                          onclick: move |_| {
                            mermaid_error.set(None);
                            import_target.set(ImportTargetKind::Auto);
                            mermaid_draft.set(sample_src.to_owned());
                          },
                          "{label}"
                        }
                      }
                    }
                  }
                }
              }
            }
            {
              let cur_target = import_target();
              let targets = [
                ("auto", locale.t("Auto", "自动"), ImportTargetKind::Auto),
                ("arch", "Arch", ImportTargetKind::Arch),
                ("c4", "C4", ImportTargetKind::C4),
                ("class", locale.t("Class", "类图"), ImportTargetKind::Class),
                ("er", "ER", ImportTargetKind::Er),
                ("sequence", locale.t("Seq", "时序"), ImportTargetKind::Sequence),
              ];
              rsx! {
                div {
                  class: "flex items-center gap-1.5",
                  span {
                    class: "text-xs text-muted-foreground whitespace-nowrap",
                    {locale.t("Target:", "目标:")}
                  }
                  div {
                    class: "studio-segmented",
                    role: "group",
                    "aria-label": locale.t("Target diagram kind", "输出目标图种"),
                    for (tid, label, kind_val) in targets {
                      button {
                        key: "{tid}",
                        r#type: "button",
                        class: if cur_target == kind_val {
                          "studio-segmented-btn is-active"
                        } else {
                          "studio-segmented-btn"
                        },
                        "data-testid": "import-target-{tid}",
                        onclick: move |_| {
                          mermaid_error.set(None);
                          import_target.set(kind_val);
                        },
                        "{label}"
                      }
                    }
                  }
                }
              }
            }
          }
          DialogDescription {
            class: "text-xs text-muted-foreground",
            {locale.t(
              "Auto-detects Mermaid (8 kinds), SQL DDL, Prisma, Docker Compose, Kubernetes, Protobuf, GraphQL, Cargo.toml, or OpenAPI 3.x into canonical IR v1.0 with all 8 geometric lint gates.",
              "自动识别 Mermaid（全 8 类）、SQL、Prisma、Docker Compose、Kubernetes、Protobuf、GraphQL、Cargo.toml 或 OpenAPI 3.x，转译为规范 IR v1.0 并执行 8 项几何质检。",
            )}
          }
          {
            let mmd_draft = mermaid_draft();
            let mmd_err = mermaid_error();
            let (mmd_highlighted_html, mmd_gutter_html) = mmd_highlight();
            rsx! {
              div {
                class: if mmd_err.is_some() {
                  "studio-code-host is-mermaid has-error"
                } else {
                  "studio-code-host is-mermaid"
                },
                "data-studio-code-host": "true",
                div {
                  class: "studio-code-gutter",
                  "data-studio-code-gutter": "true",
                  "aria-hidden": "true",
                  dangerous_inner_html: "{mmd_gutter_html}",
                }
                div {
                  class: "studio-code-stack",
                  pre {
                    class: "studio-code-pre",
                    "data-studio-code-pre": "true",
                    "aria-hidden": "true",
                    code {
                      "data-testid": "studio-mermaid-highlight",
                      dangerous_inner_html: "{mmd_highlighted_html}",
                    }
                  }
                  textarea {
                    class: "studio-code-editor",
                    "data-testid": "studio-mermaid-input",
                    "aria-label": locale.t("External diagram source", "外部图表源码"),
                    placeholder: locale.t(
                      "Paste Mermaid, SQL DDL, Prisma Schema, Docker Compose, Cargo.toml, or OpenAPI 3.x...",
                      "在此粘贴 Mermaid、SQL DDL、Prisma Schema、Docker Compose、Cargo.toml 或 OpenAPI 3.x 源码…",
                    ),
                    spellcheck: "false",
                    autocomplete: "off",
                    value: "{mmd_draft}",
                    oninput: move |e: FormEvent| {
                      mermaid_error.set(None);
                      mermaid_draft.set(e.value());
                    },
                    onkeydown: move |e: KeyboardEvent| {
                      let mods = e.modifiers();
                      if (mods.meta() || mods.ctrl()) && e.key() == Key::Enter {
                        e.prevent_default();
                        e.stop_propagation();
                        ctx.do_import_mermaid();
                        return;
                      }
                      stop_text_input_shortcut_bubble(&e);
                    },
                  }
                }
              }
            }
          }
          if let Some(err) = mermaid_error() {
            div {
              class: "text-xs text-destructive",
              role: "alert",
              "{err}"
            }
          }
          div {
            class: "studio-section-card",
            "data-testid": "mermaid-enhance-card",
            div {
              class: "studio-mermaid-enhance-row",
              div {
                class: "flex flex-1 min-w-0 flex-col gap-1",
                span {
                  class: "text-xs font-semibold",
                  {locale.t("SpecDraw Auto-Enhance", "SpecDraw 自动美学强化")}
                }
                span {
                  class: "text-xs text-muted-foreground",
                  {locale.t(
                    "Assign semantic tones by shape/role and animate primary paths while keeping explicit Mermaid colors.",
                    "按节点形态/角色自动分配语义色系并高亮主链路，同时保留 Mermaid 中显式定义的配色。",
                  )}
                }
              }
              div {
                class: "shrink-0",
                Switch {
                  checked: mermaid_enhance(),
                  size: SwitchSize::Sm,
                  "aria-label": locale.t(
                    "SpecDraw Auto-Enhance imported Mermaid diagram",
                    "对导入的 Mermaid 图表启用自动美学强化",
                  ),
                  "data-testid": "mermaid-enhance-switch",
                  on_checked_change: move |v| ctx.set_mermaid_enhance_pref(v),
                }
              }
            }
          }
          div {
            class: "flex items-center justify-between gap-2",
            Button {
              variant: ButtonVariant::Ghost,
              size: ButtonSize::Sm,
              disabled: mermaid_draft().is_empty(),
              "data-testid": "btn-mermaid-clear",
              onclick: move |_| {
                mermaid_error.set(None);
                mermaid_draft.set(String::new());
              },
              {locale.t("Clear", "清空")}
            }
            div {
              class: "flex items-center gap-2",
              Button {
                variant: ButtonVariant::Ghost,
                size: ButtonSize::Sm,
                onclick: move |_| mermaid_open.set(false),
                {locale.t("Cancel", "取消")}
              }
              Button {
                variant: ButtonVariant::Primary,
                size: ButtonSize::Sm,
                "data-testid": "btn-mermaid-convert",
                onclick: move |_| ctx.do_import_mermaid(),
                {locale.t("Convert & Render ⌘↵", "转换并渲染 ⌘↵")}
              }
            }
          }
        }
      }
    }


  }
}

#[component]
pub(crate) fn NewDiagramDialog() -> Element {
  let mut ctx = use_context::<StudioCtx>();
  let mut new_dialog_open = ctx.new_dialog_open;
  let locale = ctx.locale();

  rsx! {
    Dialog {
      open: Some(new_dialog_open()),
      on_open_change: move |next| new_dialog_open.set(next),
      DialogOverlay {}
      DialogContent {
        class: "p-4 overflow-hidden rounded-xl",
        "data-studio-new-dialog": "true",
        "data-testid": "studio-new-dialog",
        div {
          class: "flex flex-col gap-3",
          div {
            class: "flex items-center justify-between gap-2",
            DialogTitle { class: "text-sm font-semibold", {locale.t("New Diagram", "新建图表")} }
            Badge {
              variant: BadgeVariant::Secondary,
              style: BadgeStyle::Soft,
              size: BadgeSize::Xs,
              {locale.t("9 zero-lint templates", "9 套零告警起步模板")}
            }
          }
          DialogDescription {
            class: "text-xs text-muted-foreground",
            {locale.t(
              "Start from a clean canonical IR v1.0 starter template. Your active theme and format are preserved, and ⌘Z restores the previous diagram.",
              "从干净的规范 IR v1.0 模板开始创作，自动保留当前主题与格式，按 ⌘Z 可一键恢复之前的图表。",
            )}
          }
          div {
            class: "studio-template-grid",
            for kind in DiagramKind::ALL {
              button {
                key: "{kind.as_str()}",
                r#type: "button",
                class: "studio-template-card",
                "data-testid": "new-template-{kind.as_str()}",
                onclick: move |_| ctx.do_new_from_template(kind),
                div {
                  class: "studio-field-row w-full",
                  span { class: "text-xs font-semibold text-foreground", "{i18n::diagram_kind_label(locale, kind)}" }
                  Badge {
                    variant: BadgeVariant::Outline,
                    size: BadgeSize::Xs,
                    "{kind.as_str()}"
                  }
                }
                span { class: "studio-template-desc", "{i18n::diagram_kind_desc(locale, kind)}" }
              }
            }
          }
          div {
            class: "flex items-center justify-end gap-2",
            Button {
              variant: ButtonVariant::Ghost,
              size: ButtonSize::Sm,
              onclick: move |_| new_dialog_open.set(false),
              {locale.t("Cancel", "取消")}
            }
          }
        }
      }
    }


  }
}

#[component]
pub(crate) fn UnsavedGuardDialog() -> Element {
  let mut ctx = use_context::<StudioCtx>();
  let mut pending_replace = ctx.pending_replace;
  let locale = ctx.locale();
  let pending_replace_snapshot = (ctx.pending_replace)();
  let unsaved_guard_open = pending_replace_snapshot.is_some();
  let display_name = if unsaved_guard_open {
    ctx.workspace.read().display_name()
  } else {
    String::new()
  };

  rsx! {
    AlertDialog {
      open: Some(unsaved_guard_open),
      on_open_change: move |next| {
        if !next {
          pending_replace.set(None);
        }
      },
      AlertDialogOverlay {}
      AlertDialogContent {
        "data-testid": "studio-unsaved-dialog",
        AlertDialogHeader {
          AlertDialogTitle { {locale.t("Unsaved Changes", "存在未保存的修改")} }
          AlertDialogDescription {
            if let Some(action) = &pending_replace_snapshot {
              {if locale.is_zh() {
                format!(
                  "当前文档「{}」尚有未保存的改动。是否在{}前先保存？",
                  i18n::file_chip_label(locale, &display_name),
                  action.verb_phrase(locale),
                )
              } else {
                format!(
                  "You have unsaved edits in \"{display_name}\". Save before you {}?",
                  action.verb_phrase(locale),
                )
              }}
            } else {
              {if locale.is_zh() {
                format!(
                  "当前文档「{}」尚有未保存的改动。是否在继续前先保存？",
                  i18n::file_chip_label(locale, &display_name),
                )
              } else {
                format!("You have unsaved edits in \"{display_name}\". Save before continuing?")
              }}
            }
          }
        }
        AlertDialogFooter {
          AlertDialogCancel {
            "data-testid": "studio-unsaved-cancel",
            onclick: move |_| pending_replace.set(None),
            {locale.t("Cancel", "取消")}
          }
          AlertDialogAction {
            variant: AlertDialogActionVariant::Destructive,
            "data-testid": "studio-unsaved-discard",
            onclick: move |_| {
              let action = pending_replace.write().take();
              if let Some(act) = action {
                ctx.execute_replace_action(act);
              }
            },
            {locale.t("Discard & Continue", "不保存并继续")}
          }
          AlertDialogAction {
            variant: AlertDialogActionVariant::Default,
            "data-testid": "studio-unsaved-save",
            onclick: move |_| {
              let action = pending_replace.write().take();
              if let Some(act) = action {
                ctx.do_save_then_replace(act);
              }
            },
            {locale.t("Save & Continue", "保存并继续")}
          }
        }
      }
    }


  }
}

#[component]
pub(crate) fn ShortcutsDialog() -> Element {
  let mut ctx = use_context::<StudioCtx>();
  let mut shortcuts_open = ctx.shortcuts_open;
  let locale = ctx.locale();

  rsx! {
    Dialog {
      open: Some(shortcuts_open()),
      on_open_change: move |next| shortcuts_open.set(next),
      DialogOverlay {}
      DialogContent {
        class: "p-4 max-w-2xl overflow-hidden rounded-xl",
        "data-testid": "studio-shortcuts-dialog",
        div {
          class: "flex flex-col gap-3",
          div {
            class: "flex items-center justify-between gap-2",
            DialogTitle { class: "text-sm font-semibold", {locale.t("Keyboard Shortcuts", "快捷键速查")} }
            Badge {
              variant: BadgeVariant::Secondary,
              style: BadgeStyle::Soft,
              size: BadgeSize::Xs,
              {locale.t("Press ? or ⌘/", "按 ? 或 ⌘/ 打开")}
            }
          }
          DialogDescription {
            class: "text-xs text-muted-foreground",
            {locale.t(
              "On Windows & Linux, replace ⌘ with Ctrl. Shortcuts automatically pause while typing in text inputs.",
              "在 Windows 与 Linux 上请将 ⌘ 替换为 Ctrl。在文本输入框编辑时快捷键自动暂停。",
            )}
          }
          div {
            class: "studio-shortcuts-grid",
            div {
              class: "studio-shortcuts-group",
              div { class: "studio-shortcuts-group-title", {locale.t("Navigation & Viewport", "导航与视口")} }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Fit diagram to stage", "画布适配视口")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, "⌘0" } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Zoom in / out", "放大 / 缩小")} }
                span {
                  class: "studio-shortcut-keys",
                  Kbd { size: KbdSize::Sm, {locale.t("Pinch / ⌘+Scroll", "捏合 / ⌘+滚轮")} }
                  Kbd { size: KbdSize::Sm, "⌘+" }
                  Kbd { size: KbdSize::Sm, "⌘−" }
                }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Pan canvas", "平移画布")} }
                span {
                  class: "studio-shortcut-keys",
                  Kbd { size: KbdSize::Sm, {locale.t("Two-finger scroll", "双指滑动")} }
                  Kbd { size: KbdSize::Sm, {locale.t("Space + Drag", "空格 + 拖拽")} }
                }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Toggle Minimap navigator", "开关缩略导览图")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, "M" } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Command Palette", "命令面板")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, "⌘K" } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Studio Settings", "应用设置")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, "⌘," } }
              }
            }

            div {
              class: "studio-shortcuts-group",
              div { class: "studio-shortcuts-group-title", {locale.t("Selection & Editing", "选中与编辑")} }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Undo / Redo", "撤销 / 重做")} }
                span {
                  class: "studio-shortcut-keys",
                  Kbd { size: KbdSize::Sm, "⌘Z" }
                  Kbd { size: KbdSize::Sm, "⇧⌘Z" }
                }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Rename node or edge", "重命名节点或连线")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, {locale.t("Double-Click", "双击")} } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Nudge node (8px / 24px)", "微调节点 (8px / 24px)")} }
                span {
                  class: "studio-shortcut-keys",
                  Kbd { size: KbdSize::Sm, "↑↓←→" }
                  Kbd { size: KbdSize::Sm, "⇧↑↓←→" }
                }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Multi-select / Marquee box", "多选 / 框选节点")} }
                span {
                  class: "studio-shortcut-keys",
                  Kbd { size: KbdSize::Sm, {locale.t("⇧ + Click", "⇧ + 点击")} }
                  Kbd { size: KbdSize::Sm, {locale.t("⇧ + Drag", "⇧ + 框选")} }
                }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Select all movable nodes", "全选可移动节点")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, "⌘A" } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Duplicate selected node", "复制选中节点")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, "⌘D" } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Delete selected", "删除选中图元")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, "⌫" } }
              }
            }

            div {
              class: "studio-shortcuts-group",
              div { class: "studio-shortcuts-group-title", {locale.t("Canvas Precision", "画布精准操作")} }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Snap drag to 8px grid", "拖拽吸附 8px 网格")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, {locale.t("⇧ + Drag", "⇧ + 拖拽")} } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Temporarily disable snap guides", "临时关闭对齐磁吸")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, {locale.t("⌥ + Drag", "⌥ + 拖拽")} } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Connect from selected node", "从选中节点开始连线")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, "C" } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Connect or create via port", "拖端口连线或新建节点")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, {locale.t("Drag Port", "拖拽端口")} } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Reconnect / disconnect edge", "改连或拖离断线")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, {locale.t("Drag Endpoint", "拖拽端点")} } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Insert / move edge waypoint", "插入或拖动连线拐点")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, {locale.t("Drag Handle", "拖拽控制点")} } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Remove edge waypoint", "删除连线拐点")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, {locale.t("Double-Click", "双击")} } }
              }
            }

            div {
              class: "studio-shortcuts-group",
              div { class: "studio-shortcuts-group-title", {locale.t("Panels & Layout", "面板与视图")} }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Toggle Left Sidebar", "切换左侧栏")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, "⌘[" } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Toggle Right Inspector", "切换右侧检查器")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, "⌘]" } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Zen Focus Mode", "专注模式")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, "⌘\\" } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Keyboard Shortcuts", "快捷键速查")} }
                span {
                  class: "studio-shortcut-keys",
                  Kbd { size: KbdSize::Sm, "?" }
                  Kbd { size: KbdSize::Sm, "⌘/" }
                }
              }
            }

            div {
              class: "studio-shortcuts-group",
              div { class: "studio-shortcuts-group-title", {locale.t("File & Export", "文件与导出")} }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("New / Open / Save / Save As", "新建 / 打开 / 保存 / 另存为")} }
                span {
                  class: "studio-shortcut-keys",
                  Kbd { size: KbdSize::Sm, "⌘N" }
                  Kbd { size: KbdSize::Sm, "⌘O" }
                  Kbd { size: KbdSize::Sm, "⌘S" }
                }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Reload from Disk", "从磁盘重载")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, "⌘R" } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Import Mermaid", "导入 Mermaid")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, "⇧⌘M" } }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Copy 2× PNG / SVG / Bundle", "拷贝 2× PNG / SVG / 批量导出")} }
                span {
                  class: "studio-shortcut-keys",
                  Kbd { size: KbdSize::Sm, "⇧⌘C" }
                  Kbd { size: KbdSize::Sm, "⌥⌘C" }
                  Kbd { size: KbdSize::Sm, "⇧⌘E" }
                }
              }
            }
          }
          div {
            class: "flex items-center justify-end gap-2",
            Button {
              variant: ButtonVariant::Outline,
              size: ButtonSize::Sm,
              onclick: move |_| shortcuts_open.set(false),
              {locale.t("Close", "关闭")}
            }
          }
        }
      }
    }


  }
}

const SPECDRAW_GITHUB_URL: &str = "https://github.com/specdraw/specdraw";
const SPECDRAW_PLAYGROUND_URL: &str = "https://specdraw.dev/playground/";

#[component]
pub(crate) fn AboutDialog() -> Element {
  let ctx = use_context::<StudioCtx>();
  let mut about_open = ctx.about_open;
  let locale = ctx.locale();
  let app_version = env!("CARGO_PKG_VERSION");

  rsx! {
    Dialog {
      open: Some(about_open()),
      on_open_change: move |next| about_open.set(next),
      DialogOverlay {}
      DialogContent {
        class: "p-4 max-w-lg overflow-hidden rounded-xl",
        "data-testid": "studio-about-dialog",
        div {
          class: "flex flex-col gap-3",
          div {
            class: "flex items-center justify-between gap-2",
            div {
              class: "flex items-center gap-2",
              span {
                class: "studio-brand-mark",
                "aria-hidden": "true",
                svg {
                  width: "24",
                  height: "24",
                  view_box: "0 0 1024 1024",
                  fill: "none",
                  rect { x: "32", y: "32", width: "960", height: "960", rx: "224", fill: "#0B1220" }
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
                    d: "M 752 224 H 344 L 272 296 V 416 L 344 488 H 652 L 556 392 H 368 V 320 H 752 Z",
                    fill: "#BAE6FD",
                  }
                  path {
                    d: "M 272 800 H 680 L 752 728 V 608 L 680 536 H 372 L 468 632 H 656 V 704 H 272 Z",
                    fill: "#F97316",
                  }
                }
              }
              DialogTitle { class: "text-sm font-semibold", {locale.t("About SpecDraw", "关于 SpecDraw")} }
            }
            div {
              class: "flex items-center gap-1.5",
              Badge {
                variant: BadgeVariant::Secondary,
                style: BadgeStyle::Soft,
                size: BadgeSize::Xs,
                "data-testid": "studio-about-version",
                "v{app_version}"
              }
              Badge {
                variant: BadgeVariant::Outline,
                size: BadgeSize::Xs,
                "IR v{specdraw_core::IR_VERSION}"
              }
            }
          }

          DialogDescription {
            class: "text-xs text-muted-foreground",
            {locale.t(
              "AI-native declarative engineering diagram workbench in pure Rust — 9 diagram kinds, 33 pure-SVG icons, 5 WCAG-AA themes, 6 deterministic importers, semantic diff, and zero-<foreignObject> SVG/PNG/PDF/PPTX export.",
              "面向 AI Agent 与工程师的纯 Rust 声明式工程图工作台——内置 9 大工程图种、33 枚纯 SVG 技术栈图标、5 套 WCAG-AA 主题、6 类确定性导入器、语义架构 Diff 及零 foreignObject SVG/PNG/PDF/PPTX 导出。",
            )}
          }

          div {
            class: "studio-section-card",
            "data-testid": "studio-about-license",
            div {
              class: "flex flex-col gap-1.5",
              div {
                class: "flex items-center justify-between gap-2",
                span {
                  class: "text-xs font-semibold",
                  {locale.t("Open-Source License", "开源许可协议")}
                }
                Badge {
                  variant: BadgeVariant::Success,
                  style: BadgeStyle::Soft,
                  size: BadgeSize::Xs,
                  "MIT License"
                }
              }
              p {
                class: "text-xs text-muted-foreground",
                {locale.t(
                  "Copyright (c) 2026 SpecDraw Contributors. All SpecDraw source code, CLI/MCP server, Desktop Studio, WASM Playground, VS Code extension, and AI Agent Skill are released under the MIT License.",
                  "Copyright (c) 2026 SpecDraw Contributors。SpecDraw 全部自研源码、CLI/MCP 服务、桌面工作台、WASM Playground、VS Code 扩展与 AI Agent Skill 均基于 MIT License 开源。",
                )}
              }
              p {
                class: "text-xs text-muted-foreground",
                {locale.t(
                  "Bundled fonts (Inter, JetBrains Mono, Noto Sans SC, Maple Mono CN) are distributed under the SIL Open Font License 1.1 (see THIRD_PARTY_NOTICES.md). Desktop UI powered by Dioxus 0.7 & dioxus-shadcn.",
                  "内置字体（Inter、JetBrains Mono、Noto Sans SC、Maple Mono CN）遵循上游 SIL OFL 1.1 协议分发（详见 THIRD_PARTY_NOTICES.md）。桌面端 UI 基于 Dioxus 0.7 与 dioxus-shadcn 构建。",
                )}
              }
            }
          }

          div {
            class: "studio-section-card",
            div {
              class: "flex flex-col gap-1.5",
              div {
                class: "flex items-center justify-between gap-2",
                span {
                  class: "text-xs text-muted-foreground truncate",
                  "{SPECDRAW_GITHUB_URL}"
                }
                Button {
                  variant: ButtonVariant::Outline,
                  size: ButtonSize::Xs,
                  "data-testid": "btn-copy-github-url",
                  onclick: move |_| ctx.do_copy_url("GitHub URL", "GitHub 仓库链接", SPECDRAW_GITHUB_URL),
                  {locale.t("Copy GitHub", "拷贝仓库地址")}
                }
              }
              div {
                class: "flex items-center justify-between gap-2",
                span {
                  class: "text-xs text-muted-foreground truncate",
                  "{SPECDRAW_PLAYGROUND_URL}"
                }
                Button {
                  variant: ButtonVariant::Outline,
                  size: ButtonSize::Xs,
                  "data-testid": "btn-copy-playground-url",
                  onclick: move |_| ctx.do_copy_url("Playground URL", "在线 Playground 链接", SPECDRAW_PLAYGROUND_URL),
                  {locale.t("Copy Playground", "拷贝 Playground")}
                }
              }
            }
          }

          div {
            class: "flex items-center justify-end gap-2",
            Button {
              variant: ButtonVariant::Outline,
              size: ButtonSize::Sm,
              onclick: move |_| about_open.set(false),
              {locale.t("Close", "关闭")}
            }
          }
        }
      }
    }
  }
}
