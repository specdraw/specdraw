//! Dioxus 0.7 + `dioxus-shadcn` 3-pane Desktop Studio workbench.
//!
//! Architectural invariants enforced here:
//! - Pure standard SVG preview (zero `<foreignObject>`) with bundled SIL OFL 1.1
//!   `@font-face` rules so `WKWebView` matches CLI `resvg`/`svg2pdf` to `<= 1.06 px`.
//! - Thin WebView JS viewport controller (`assets/viewport.js`) running pan,
//!   wheel-zoom, and node-drag preview with `setPointerCapture` + `rAF` + CSS
//!   `transform: matrix(...)` and **zero per-frame Rust IPC**.
//! - Live `.specdraw.yaml`/`.specdraw.json` hot-reload via `notify` parent-dir watcher
//!   with self-write suppression and `overrides` preservation.
//! - All floating overlays (`ContextMenu`, `Dialog`/`Command`, `SonnerViewport`) are
//!   strictly mounted **outside** `ResizablePanelGroup` (`overflow-hidden`) and
//!   outside the canvas CSS Transform container.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use dioxus::document::Eval;
use dioxus::html::HasFileData;
use dioxus::prelude::*;
use dioxus_shadcn::{
  AlertDialog, AlertDialogAction, AlertDialogActionVariant, AlertDialogCancel, AlertDialogContent,
  AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogOverlay,
  AlertDialogTitle, Badge, BadgeSize, BadgeStyle, BadgeVariant, Button, ButtonSize, ButtonVariant,
  ColorPicker, ColorPickerSize, ColorSwatch, Command, CommandEmpty, CommandGroup, CommandInput,
  CommandItem, CommandLabel, CommandList, CommandShortcut, ContextMenu, ContextMenuContent,
  ContextMenuItem, ContextMenuLabel, ContextMenuSeparator, Dialog, DialogContent,
  DialogDescription, DialogOverlay, DialogTitle, Input, InputSize, Kbd, KbdSize, LayoutOrientation,
  Menubar, MenubarContent, MenubarItem, MenubarMenu, MenubarSeparator, MenubarShortcut, MenubarSub,
  MenubarSubContent, MenubarSubTrigger, MenubarTrigger, NativeSelect, NativeSelectOption,
  NativeSelectSize, NumberInput, NumberInputSize, ResizableHandle, ResizablePanel,
  ResizablePanelGroup, ResizablePanelState, SonnerClose, SonnerContent, SonnerDescription,
  SonnerIcon, SonnerPlacement, SonnerTitle, SonnerToast, SonnerVariant, SonnerViewport, Switch,
  SwitchSize, Tabs, TabsContent, TabsList, TabsTrigger, TabsVariant, Theme, ThemeController,
  Toolbar, ToolbarButton, ToolbarGroup, ToolbarSeparator, ToolbarToggle, Tree, TreeItem,
  resizable_resize_pair,
};
use specdraw_core::diagnostics::{DiagnosticCode, Severity};
use specdraw_core::ir::{
  ArchShape, Cardinality, ClassMember, ClassRelationKind, ClassStereotype, Corridor, DiagramKind,
  EdgeKind, EdgeLineStyle, EdgeMarker, ErColumn, ErKeyKind, FlowDirection, FlowShape, MessageKind,
  MindmapLayout, MindmapSide, ParticipantKind, Side, StateKind, ThemeConfig, ThemePreset, Tone,
  Visibility,
};
use specdraw_core::theme::ResolvedTheme;

use crate::clipboard;
use crate::fonts::bundled_font_face_css;
use crate::highlight;
use crate::i18n::{self, UiLocale};
use crate::preferences::{
  CodeFontPreset, LocalePreference, MAX_CODE_FONT_SIZE_PX, MIN_CODE_FONT_SIZE_PX,
  StudioPreferences, UiAppearance, default_preferences_store_path, detect_system_locale,
  load_studio_preferences_from, save_studio_preferences_to,
};
use crate::recent::{
  DroppedFileKind, classify_dropped_file, clear_recent_files, default_recent_store_path,
  format_recent_label, load_recent_files_from, record_recent_file, remove_recent_file,
};
use crate::state::{
  BuiltInSample, ClassMemberSlot, CommandAction, DiagramLayoutConfig, EdgeSemantics, EntityKind,
  EntitySelection, ExportArtifact, ExportOptions, ExportThemeMode, FlowPreviewMode, NewEdgeStyle,
  NodeAlignKind, NodeDistributeAxis, NodeSemantics, NoticeLevel, OutlineEntry, ReloadOutcome,
  SingleExportFormat, SourceFormat, StudioNotice, StudioWorkspace, ThemeTokenField,
  default_expanded_outline_ids, filter_outline, find_outline_entity, rank_command_actions,
};
use crate::viewport::{
  ALIGN_SNAP_TOL, FREE_DRAG_GRID_STEP, ViewportCamera, ViewportCommand, ViewportEvent,
  viewport_eval_script,
};
use crate::watcher::{FileWatcher, WatchEvent};

const STUDIO_CSS: &str = include_str!("../assets/studio.css");
const DEFAULT_VIEWPORT_W: f64 = 840.0;
const DEFAULT_VIEWPORT_H: f64 = 680.0;
const MERMAID_SAMPLE_FLOW: &str = "flowchart TB\n  start([Start Order]) ==> auth[API Auth]\n  auth -->|OK| risk{Risk Check}\n  risk -->|Low| db[(Orders DB)]\n  risk -.->|High| rev[/Manual Review/]\n  rev --> db\n  db --> done([Complete])";
const MERMAID_SAMPLE_SEQ: &str = "sequenceDiagram\n  autonumber\n  actor User\n  participant API as Gateway\n  participant DB as Postgres\n  User->>API: POST /orders\n  activate API\n  API->>DB: INSERT order\n  DB-->>API: order_id\n  API-->>User: 201 Created\n  deactivate API";
const MERMAID_SAMPLE_MINDMAP: &str = include_str!("../../../fixtures/mermaid/specdraw-mindmap.mmd");
const MERMAID_SAMPLE_CLASS: &str = include_str!("../../../fixtures/mermaid/payment-class.mmd");
const MERMAID_SAMPLE_ER: &str = include_str!("../../../fixtures/mermaid/saas-billing-er.mmd");
const MERMAID_SAMPLE_STATE: &str = include_str!("../../../fixtures/mermaid/order-state.mmd");

/// Viewport-anchored canvas context menu state positioned outside the Transform container.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasContextMenuState {
  pub client_x: f64,
  pub client_y: f64,
  pub svg_x: Option<f64>,
  pub svg_y: Option<f64>,
  pub entity: Option<EntitySelection>,
}

/// Deferred document-replacing action waiting on the unsaved-changes confirmation dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PendingReplaceAction {
  SwitchSample(BuiltInSample),
  OpenNewDialog,
  OpenFileDialog,
  OpenMermaidDialog,
  OpenPath(PathBuf),
  ImportMermaidPath(PathBuf),
}

impl PendingReplaceAction {
  fn verb_phrase(&self, locale: UiLocale) -> String {
    match (locale, self) {
      (UiLocale::En, Self::SwitchSample(sample)) => {
        format!("switch to the {} sample", sample.label())
      }
      (UiLocale::En, Self::OpenNewDialog) => "start a new diagram".to_owned(),
      (UiLocale::En, Self::OpenFileDialog) => "open another file".to_owned(),
      (UiLocale::En, Self::OpenMermaidDialog) => "import a Mermaid diagram".to_owned(),
      (UiLocale::En, Self::OpenPath(path)) => format!("open {}", format_recent_label(path)),
      (UiLocale::En, Self::ImportMermaidPath(path)) => {
        format!("import {}", format_recent_label(path))
      }
      (UiLocale::ZhCn, Self::SwitchSample(sample)) => {
        format!("切换至「{}」示例", i18n::sample_label(locale, *sample))
      }
      (UiLocale::ZhCn, Self::OpenNewDialog) => "新建图表".to_owned(),
      (UiLocale::ZhCn, Self::OpenFileDialog) => "打开其他文件".to_owned(),
      (UiLocale::ZhCn, Self::OpenMermaidDialog) => "导入 Mermaid 图表".to_owned(),
      (UiLocale::ZhCn, Self::OpenPath(path)) => format!("打开 {}", format_recent_label(path)),
      (UiLocale::ZhCn, Self::ImportMermaidPath(path)) => {
        format!("导入 {}", format_recent_label(path))
      }
    }
  }
}

/// Launch parameters for [`StudioApp`], supporting both CLI file startup and
/// deterministic `dioxus-ssr` component tests across every workbench state.
#[derive(Debug, Clone, PartialEq)]
pub struct StudioLaunchConfig {
  pub initial_file: Option<PathBuf>,
  pub initial_source: Option<String>,
  pub initial_sample: BuiltInSample,
  pub initial_selected: Option<EntitySelection>,
  pub initial_multi_selected: Vec<String>,
  pub initial_left_tab: Option<String>,
  pub initial_right_tab: Option<String>,
  pub initial_left_collapsed: bool,
  pub initial_right_collapsed: bool,
  pub initial_minimap_open: bool,
  pub initial_context_menu: Option<CanvasContextMenuState>,
  pub initial_command_open: bool,
  pub initial_command_query: Option<String>,
  pub initial_mermaid_open: bool,
  pub initial_new_dialog_open: bool,
  pub initial_unsaved_guard_open: bool,
  pub initial_shortcuts_open: bool,
  pub initial_settings_open: bool,
  pub initial_drop_overlay_open: bool,
  pub initial_recent_files: Option<Vec<PathBuf>>,
  pub initial_editor_prefs: Option<StudioPreferences>,
}

impl Default for StudioLaunchConfig {
  fn default() -> Self {
    Self {
      initial_file: None,
      initial_source: None,
      initial_sample: BuiltInSample::Arch,
      initial_selected: None,
      initial_multi_selected: Vec::new(),
      initial_left_tab: None,
      initial_right_tab: None,
      initial_left_collapsed: false,
      initial_right_collapsed: false,
      initial_minimap_open: false,
      initial_context_menu: None,
      initial_command_open: false,
      initial_command_query: None,
      initial_mermaid_open: false,
      initial_new_dialog_open: false,
      initial_unsaved_guard_open: false,
      initial_shortcuts_open: false,
      initial_settings_open: false,
      initial_drop_overlay_open: false,
      initial_recent_files: None,
      initial_editor_prefs: None,
    }
  }
}

/// Root Desktop Studio Dioxus 0.7 component.
#[component]
pub fn StudioApp(#[props(default)] config: StudioLaunchConfig) -> Element {
  let initial_config = config.clone();
  let mut workspace = use_signal(move || init_workspace(&initial_config));

  // Host OS locale probed once at mount (deterministic `En` in hermetic unit/SSR tests).
  let system_locale = use_hook(|| {
    if cfg!(test) {
      UiLocale::En
    } else {
      detect_system_locale()
    }
  });

  // Persistent app-level preferences (hermetic in unit/SSR tests, OS config dir at runtime).
  let prefs_store_path: Option<PathBuf> = if cfg!(test) || config.initial_editor_prefs.is_some() {
    None
  } else {
    default_preferences_store_path()
  };
  let initial_prefs_seed = config.initial_editor_prefs.clone();
  let prefs_store_for_init = prefs_store_path.clone();
  let mut editor_prefs = use_signal(move || {
    if let Some(explicit) = initial_prefs_seed {
      explicit.sanitized()
    } else if let Some(store) = prefs_store_for_init.as_deref() {
      load_studio_preferences_from(store)
    } else if cfg!(test) {
      StudioPreferences {
        locale: LocalePreference::En,
        ..StudioPreferences::default()
      }
    } else {
      StudioPreferences::default()
    }
  });
  let prefs_store_sig = use_signal(move || prefs_store_path);
  let mut apply_editor_prefs = move |next: StudioPreferences| {
    let clean = next.sanitized();
    editor_prefs.set(clean.clone());
    if let Some(store) = prefs_store_sig.peek().as_deref() {
      let _ = save_studio_preferences_to(store, &clean);
    }
  };

  // 3-pane widths (left outline | center canvas | right inspector) summing to 100%,
  // plus native collapsible sidebar & Zen focus-mode restoration state.
  let mut left_size = use_signal(|| 22.0_f64);
  let mut center_size = use_signal(|| 52.0_f64);
  let mut right_size = use_signal(|| 26.0_f64);
  let initial_left_col = config.initial_left_collapsed;
  let initial_right_col = config.initial_right_collapsed;
  let mut left_collapsed = use_signal(move || initial_left_col);
  let mut right_collapsed = use_signal(move || initial_right_col);
  let mut zen_restore = use_signal(|| Option::<(bool, bool)>::None);

  let initial_ltab = config
    .initial_left_tab
    .clone()
    .unwrap_or_else(|| "outline".to_owned());
  let mut left_tab = use_signal(move || initial_ltab);
  let initial_rtab = config
    .initial_right_tab
    .clone()
    .unwrap_or_else(|| "inspector".to_owned());
  let mut right_tab = use_signal(move || initial_rtab);
  let mut show_grid = use_signal(move || editor_prefs.peek().show_grid);
  let initial_minimap = config.initial_minimap_open;
  let mut minimap_open = use_signal(move || initial_minimap);
  let mut flow_mode = use_signal(move || editor_prefs.peek().default_flow_mode);
  let mut outline_query = use_signal(String::new);
  let mut stage_size = use_signal(|| (DEFAULT_VIEWPORT_W, DEFAULT_VIEWPORT_H));
  let mut has_initial_fit = use_signal(|| false);

  let mut editor_draft = use_signal(move || workspace.read().raw_source.clone());
  let mut last_synced_source = use_signal(move || workspace.read().raw_source.clone());
  let mut auto_apply = use_signal(move || editor_prefs.peek().auto_apply_ir);
  let mut auto_apply_seq = use_signal(|| 0_u64);
  let mut connect_target = use_signal(String::new);
  let mut connect_label = use_signal(String::new);
  let mut connect_style = use_signal(String::new);

  // IME-safe Inspector drafts for edge-specific semantic text fields (UML multiplicity, State action).
  let (init_from_card, init_to_card, init_state_action) = {
    let ws = workspace.read();
    match ws
      .selected
      .as_ref()
      .filter(|s| s.kind == EntityKind::Edge)
      .and_then(|s| ws.edge_semantics(&s.id))
    {
      Some(EdgeSemantics::Class {
        from_cardinality,
        to_cardinality,
        ..
      }) => (
        from_cardinality.unwrap_or_default(),
        to_cardinality.unwrap_or_default(),
        String::new(),
      ),
      Some(EdgeSemantics::State { action, .. }) => {
        (String::new(), String::new(), action.unwrap_or_default())
      }
      _ => (String::new(), String::new(), String::new()),
    }
  };
  let mut edge_from_card_draft = use_signal(move || init_from_card);
  let mut edge_to_card_draft = use_signal(move || init_to_card);
  let mut edge_state_action_draft = use_signal(move || init_state_action);
  let mut last_synced_edge_extra = use_signal(|| {
    let ws = workspace.read();
    ws.selected
      .as_ref()
      .filter(|s| s.kind == EntityKind::Edge)
      .and_then(|s| {
        ws.edge_semantics(&s.id)
          .map(|sem| (s.id.clone(), edge_extra_text_tuple(&sem)))
      })
  });

  // IME-safe Inspector drafts for node-specific text fields (State entry/exit, Mindmap badge)
  // plus quick-add row drafts for UML class attributes/methods and ER table columns.
  let (init_state_entry, init_state_exit, init_mm_badge) = {
    let ws = workspace.read();
    match ws
      .selected
      .as_ref()
      .filter(|s| s.kind == EntityKind::Node)
      .and_then(|s| ws.node_semantics(&s.id))
    {
      Some(sem) => node_extra_text_tuple(&sem),
      None => (String::new(), String::new(), String::new()),
    }
  };
  let mut node_state_entry_draft = use_signal(move || init_state_entry);
  let mut node_state_exit_draft = use_signal(move || init_state_exit);
  let mut node_mm_badge_draft = use_signal(move || init_mm_badge);
  let mut last_synced_node_extra = use_signal(|| {
    let ws = workspace.read();
    ws.selected
      .as_ref()
      .filter(|s| s.kind == EntityKind::Node)
      .and_then(|s| {
        ws.node_semantics(&s.id)
          .map(|sem| (s.id.clone(), node_extra_text_tuple(&sem)))
      })
  });
  let mut new_attr_vis = use_signal(|| Visibility::Private);
  let mut new_attr_name = use_signal(String::new);
  let mut new_method_vis = use_signal(|| Visibility::Public);
  let mut new_method_name = use_signal(String::new);
  let mut new_er_col_key = use_signal(|| Option::<ErKeyKind>::None);
  let mut new_er_col_name = use_signal(String::new);
  let mut new_er_col_type = use_signal(|| "varchar".to_owned());
  let mut show_more_start_markers = use_signal(|| false);
  let mut show_more_end_markers = use_signal(|| false);

  // IME-safe Inspector rename drafts for Document Title and Selected Entity Label/Subtitle.
  let mut doc_title_draft = use_signal(move || workspace.read().doc.meta.title.clone());
  let mut last_synced_doc_title = use_signal(move || workspace.read().doc.meta.title.clone());
  let (initial_entity_label, initial_entity_subtitle) = {
    let ws = workspace.read();
    match ws.selected.as_ref().and_then(|s| ws.entity_text_fields(s)) {
      Some(f) => (f.primary, f.secondary.unwrap_or_default()),
      None => (String::new(), String::new()),
    }
  };
  let mut entity_label_draft = use_signal(move || initial_entity_label);
  let mut entity_subtitle_draft = use_signal(move || initial_entity_subtitle);
  let mut last_synced_entity_text = use_signal(|| {
    let ws = workspace.read();
    ws.selected.as_ref().and_then(|s| {
      ws.entity_text_fields(s)
        .map(|f| (s.id.clone(), s.kind, f.primary, f.secondary))
    })
  });
  let mut ime_composing = use_signal(|| false);

  let mut expanded_outline =
    use_signal(move || default_expanded_outline_ids(&workspace.read().outline));

  // Outside-Transform floating overlay states.
  let initial_ctx = config.initial_context_menu.clone();
  let mut context_menu = use_signal(move || initial_ctx);
  let mut ctx_opened_at: Signal<Option<Instant>> = use_signal(|| None);
  let initial_cmd_open = config.initial_command_open;
  let mut command_open = use_signal(move || initial_cmd_open);
  let initial_cmd_query = config.initial_command_query.clone().unwrap_or_default();
  let mut command_query = use_signal(move || initial_cmd_query);
  let initial_mmd_open = config.initial_mermaid_open;
  let mut mermaid_open = use_signal(move || initial_mmd_open);
  let mut mermaid_draft = use_signal(|| MERMAID_SAMPLE_FLOW.to_owned());
  let mut mermaid_enhance = use_signal(move || editor_prefs.peek().mermaid_auto_enhance);
  let mut mermaid_error = use_signal(|| Option::<String>::None);
  let initial_new_open = config.initial_new_dialog_open;
  let mut new_dialog_open = use_signal(move || initial_new_open);
  let initial_unsaved_open = config.initial_unsaved_guard_open;
  let mut pending_replace =
    use_signal(move || initial_unsaved_open.then_some(PendingReplaceAction::OpenNewDialog));
  let initial_shortcuts_open = config.initial_shortcuts_open;
  let mut shortcuts_open = use_signal(move || initial_shortcuts_open);
  let initial_settings_open = config.initial_settings_open;
  let mut settings_open = use_signal(move || initial_settings_open);
  let initial_drop_open = config.initial_drop_overlay_open;
  let mut file_drop_active = use_signal(move || initial_drop_open);
  let mut file_drag_depth = use_signal(|| 0_u32);

  // Persistent Recent Files list (hermetic in unit/SSR tests, OS config dir in runtime).
  let recent_store_path: Option<PathBuf> = if cfg!(test) || config.initial_recent_files.is_some() {
    None
  } else {
    default_recent_store_path()
  };
  let initial_recent_seed = config.initial_recent_files.clone();
  let initial_file_for_recent = config.initial_file.clone();
  let store_for_init = recent_store_path.clone();
  let mut recent_files = use_signal(move || {
    let mut list = if let Some(explicit) = initial_recent_seed {
      explicit
    } else if let Some(store) = store_for_init.as_deref() {
      load_recent_files_from(store)
    } else {
      Vec::new()
    };
    if let Some(ref opened) = initial_file_for_recent
      && opened.exists()
    {
      list = record_recent_file(list, opened, store_for_init.as_deref());
    }
    list
  });
  let recent_store_sig = use_signal(move || recent_store_path);

  let mut open_settings_dialog = move || {
    settings_open.set(true);
  };

  // Export panel configuration & last exported artifact summary (seeded from persisted prefs).
  let mut export_dir = use_signal(move || {
    workspace
      .read()
      .default_export_dir()
      .to_string_lossy()
      .into_owned()
  });
  let mut export_svg = use_signal(|| true);
  let mut export_png = use_signal(|| true);
  let mut export_pdf = use_signal(|| true);
  let mut export_scale = use_signal(move || f32::from(editor_prefs.peek().default_png_scale));
  let mut export_themes = use_signal(move || editor_prefs.peek().default_export_themes);
  let mut last_exports = use_signal(Vec::<ExportArtifact>::new);

  let mut set_show_grid_pref = move |next: bool| {
    show_grid.set(next);
    let mut updated = editor_prefs.peek().clone();
    updated.show_grid = next;
    apply_editor_prefs(updated);
  };
  let mut set_flow_mode_pref = move |next: FlowPreviewMode| {
    flow_mode.set(next);
    let mut updated = editor_prefs.peek().clone();
    updated.default_flow_mode = next;
    apply_editor_prefs(updated);
  };
  let mut set_auto_apply_pref = move |next: bool| {
    auto_apply.set(next);
    let mut updated = editor_prefs.peek().clone();
    updated.auto_apply_ir = next;
    apply_editor_prefs(updated);
  };
  let set_mermaid_enhance_pref = move |next: bool| {
    mermaid_enhance.set(next);
    let mut updated = editor_prefs.peek().clone();
    updated.mermaid_auto_enhance = next;
    apply_editor_prefs(updated);
  };
  let mut set_export_scale_pref = move |next: u8| {
    let clamped = next.clamp(
      crate::preferences::MIN_PNG_SCALE,
      crate::preferences::MAX_PNG_SCALE,
    );
    export_scale.set(f32::from(clamped));
    let mut updated = editor_prefs.peek().clone();
    updated.default_png_scale = clamped;
    apply_editor_prefs(updated);
  };
  let mut set_export_themes_pref = move |next: ExportThemeMode| {
    export_themes.set(next);
    let mut updated = editor_prefs.peek().clone();
    updated.default_export_themes = next;
    apply_editor_prefs(updated);
  };

  let cur_locale = move || {
    editor_prefs
      .peek()
      .effective_locale_with_system(system_locale)
  };
  let mut notice_seq = use_signal(|| 1_u64);
  let mut notices = use_signal(Vec::<StudioNotice>::new);
  let mut push_notice = move |title: &str, description: String, level: NoticeLevel| {
    let id = *notice_seq.read();
    notice_seq.set(id + 1);
    notices.with_mut(|list| {
      list.push(StudioNotice {
        id,
        title: title.to_owned(),
        description,
        level,
      });
      if list.len() > 4 {
        list.remove(0);
      }
    });
  };

  // Thin WebView JS viewport controller channel (zero per-frame Rust IPC!).
  let stage_id = use_hook(|| "studio-stage-main".to_owned());
  let mut viewport_channel: Signal<Option<Eval>> = use_signal(|| None);
  let sync_camera_to_js = move |cam: ViewportCamera| {
    if let Some(eval) = viewport_channel.peek().as_ref() {
      let _ = eval.send(ViewportCommand::SetCamera { camera: cam });
    }
  };
  let sync_peers_to_js = move |ws: &StudioWorkspace| {
    if let Some(eval) = viewport_channel.peek().as_ref() {
      let _ = eval.send(ViewportCommand::SetCamera { camera: ws.camera });
      let _ = eval.send(ViewportCommand::UpdatePeers {
        peers: ws.peer_node_boxes(),
      });
    }
  };
  let scroll_ir_to_entity = move |sel: &EntitySelection| {
    let draft = editor_draft.peek();
    let format = workspace.peek().format;
    if let Some((start_line, _)) =
      highlight::locate_entity_line_range(&draft, format, &sel.id, sel.kind)
      && let Some(eval) = viewport_channel.peek().as_ref()
    {
      let _ = eval.send(ViewportCommand::ScrollIrLine { line: start_line });
    }
  };
  let mut schedule_ir_auto_apply = move || {
    let next_seq = *auto_apply_seq.peek() + 1;
    auto_apply_seq.set(next_seq);
    if let Some(eval) = viewport_channel.peek().as_ref() {
      let _ = eval.send(ViewportCommand::ScheduleIrAutoApply {
        seq: next_seq,
        delay_ms: 300,
      });
    }
  };
  let sync_selection_to_js = move |sel: Option<&EntitySelection>| {
    if let Some(eval) = viewport_channel.peek().as_ref() {
      let selected_ids = workspace.peek().multi_selected_nodes.clone();
      let _ = eval.send(ViewportCommand::SetSelection {
        entity_id: sel.map(|s| s.id.clone()),
        entity_kind: sel.map(|s| match s.kind {
          EntityKind::Edge => "edge".to_owned(),
          EntityKind::Group => "group".to_owned(),
          EntityKind::Layer => "layer".to_owned(),
          EntityKind::Label => "label".to_owned(),
          EntityKind::Node => "node".to_owned(),
        }),
        selected_ids,
      });
    }
    if let Some(s) = sel
      && *left_tab.peek() == "source"
      && !*left_collapsed.peek()
    {
      scroll_ir_to_entity(s);
    }
  };

  {
    let sid = stage_id.clone();
    use_effect(move || {
      let mut eval = dioxus::document::eval(&viewport_eval_script());
      let init_cmd = {
        // CRITICAL: use `.peek()` (never `.read()`) so this mount effect runs ONCE
        // instead of stacking duplicate pointer listeners on every workspace mutation.
        let ws = workspace.peek();
        ViewportCommand::Init {
          stage_id: sid.clone(),
          camera: ws.camera,
          grid_step: FREE_DRAG_GRID_STEP,
          snap_tol: ALIGN_SNAP_TOL,
          peers: ws.peer_node_boxes(),
        }
      };
      let _ = eval.send(init_cmd);
      viewport_channel.set(Some(eval));

      spawn(async move {
        while let Ok(ev) = eval.recv::<ViewportEvent>().await {
          match ev {
            ViewportEvent::StageResized { width, height } => {
              if width >= 64.0 && height >= 64.0 {
                stage_size.set((width, height));
                if !*has_initial_fit.peek() {
                  has_initial_fit.set(true);
                  let should_auto_fit = workspace.peek().doc.overrides.viewport.is_none();
                  if should_auto_fit {
                    let (cw, ch) = {
                      let ws = workspace.peek();
                      (f64::from(ws.rendered.width), f64::from(ws.rendered.height))
                    };
                    let next = ViewportCamera::fit_stage(cw, ch, width, height);
                    workspace.write().camera = next;
                    sync_camera_to_js(next);
                  }
                }
              }
            }
            ViewportEvent::FitRequest => {
              let (vw, vh) = *stage_size.peek();
              let (cw, ch) = {
                let ws = workspace.peek();
                (f64::from(ws.rendered.width), f64::from(ws.rendered.height))
              };
              let next = ViewportCamera::fit_stage(cw, ch, vw, vh);
              workspace.write().camera = next;
              sync_camera_to_js(next);
            }
            ViewportEvent::ViewportCommit { zoom, pan_x, pan_y } => {
              workspace.write().commit_viewport(zoom, pan_x, pan_y);
            }
            ViewportEvent::SelectEntity {
              entity_id,
              entity_kind,
              additive,
            } => {
              context_menu.set(None);
              let parsed_kind = ViewportEvent::parse_entity_kind(entity_kind.as_deref());
              if additive
                && parsed_kind == EntityKind::Node
                && let Some(id) = entity_id
              {
                workspace.write().toggle_node_in_selection(&id);
                let sel = workspace.peek().selected.clone();
                sync_selection_to_js(sel.as_ref());
              } else {
                let next_sel = entity_id.map(|id| EntitySelection {
                  id,
                  kind: parsed_kind,
                });
                workspace.write().set_single_selection(next_sel.clone());
                sync_selection_to_js(next_sel.as_ref());
              }
            }
            ViewportEvent::MarqueeSelect { node_ids } => {
              context_menu.set(None);
              workspace.write().set_multi_node_selection(node_ids);
              let sel = workspace.peek().selected.clone();
              sync_selection_to_js(sel.as_ref());
            }
            ViewportEvent::EditEntityLabel {
              entity_id,
              entity_kind,
            } => {
              context_menu.set(None);
              let next_sel = EntitySelection {
                id: entity_id,
                kind: ViewportEvent::parse_entity_kind(entity_kind.as_deref()),
              };
              let can_rename = workspace.peek().entity_text_fields(&next_sel).is_some();
              workspace
                .write()
                .set_single_selection(Some(next_sel.clone()));
              sync_selection_to_js(Some(&next_sel));
              if can_rename {
                right_tab.set("inspector".to_owned());
                focus_entity_label_input();
              }
            }
            ViewportEvent::NodeDragCommit { node_id, dx, dy } => {
              context_menu.set(None);
              let res = workspace.write().commit_node_drag(&node_id, dx, dy);
              match res {
                Ok(true) => {
                  sync_peers_to_js(&workspace.peek());
                  let sel = workspace.peek().selected.clone();
                  sync_selection_to_js(sel.as_ref());
                  let loc = cur_locale();
                  push_notice(
                    loc.t("Node Moved", "已移动节点"),
                    if loc.is_zh() {
                      format!("已将节点 {node_id} 偏移 ({dx:+.0}, {dy:+.0}) 写入覆写。")
                    } else {
                      format!("{node_id} offset committed ({dx:+.0}, {dy:+.0}) to overrides.")
                    },
                    NoticeLevel::Info,
                  );
                }
                Ok(false) => {
                  sync_peers_to_js(&workspace.peek());
                }
                Err(err) => push_notice(
                  cur_locale().t("Drag Commit Failed", "移动提交失败"),
                  err,
                  NoticeLevel::Error,
                ),
              }
            }
            ViewportEvent::NodesMoveCommit { node_ids, dx, dy } => {
              context_menu.set(None);
              let count = node_ids.len();
              let res = workspace.write().commit_nodes_move(&node_ids, dx, dy);
              match res {
                Ok(true) => {
                  sync_peers_to_js(&workspace.peek());
                  let sel = workspace.peek().selected.clone();
                  sync_selection_to_js(sel.as_ref());
                  let loc = cur_locale();
                  push_notice(
                    loc.t("Nodes Moved", "已批量移动节点"),
                    if loc.is_zh() {
                      format!("已单步移动 {count} 个节点 ({dx:+.0}, {dy:+.0})，可一步撤回。")
                    } else {
                      format!("Moved {count} nodes ({dx:+.0}, {dy:+.0}) in a single undoable step.")
                    },
                    NoticeLevel::Info,
                  );
                }
                Ok(false) => {
                  sync_peers_to_js(&workspace.peek());
                }
                Err(err) => push_notice(
                  cur_locale().t("Batch Move Failed", "批量移动失败"),
                  err,
                  NoticeLevel::Error,
                ),
              }
            }
            ViewportEvent::EdgeWaypointsCommit {
              edge_key,
              waypoints,
            } => {
              context_menu.set(None);
              let wp_count = waypoints.len();
              let res = workspace
                .write()
                .commit_edge_waypoints(&edge_key, &waypoints);
              match res {
                Ok(true) => {
                  sync_peers_to_js(&workspace.peek());
                  let loc = cur_locale();
                  let msg = if wp_count == 0 {
                    if loc.is_zh() {
                      format!("已清空 {edge_key} 的手动拐点并恢复自动路由。")
                    } else {
                      format!("Cleared manual bends on {edge_key} (restored auto routing).")
                    }
                  } else if loc.is_zh() {
                    format!("已为 {edge_key} 保存 {wp_count} 个手动拐点。")
                  } else {
                    format!("Saved {wp_count} bend point(s) on {edge_key}.")
                  };
                  push_notice(
                    loc.t("Edge Route Updated", "连线路径已更新"),
                    msg,
                    NoticeLevel::Info,
                  );
                }
                Ok(false) => {
                  sync_peers_to_js(&workspace.peek());
                }
                Err(err) => push_notice(
                  cur_locale().t("Waypoint Update Failed", "拐点更新失败"),
                  err,
                  NoticeLevel::Error,
                ),
              }
            }
            ViewportEvent::ConnectNodesCommit {
              from_id,
              to_id,
              from_side,
              to_side,
            } => {
              context_menu.set(None);
              let res = workspace.write().add_edge_with_sides(
                &from_id,
                &to_id,
                None,
                EdgeKind::Normal,
                from_side,
                to_side,
              );
              match res {
                Ok(edge_id) => {
                  let ws = workspace.peek();
                  sync_peers_to_js(&ws);
                  let sel = ws.selected.clone();
                  drop(ws);
                  sync_selection_to_js(sel.as_ref());
                  let loc = cur_locale();
                  push_notice(
                    loc.t("Connected", "连线已创建"),
                    if loc.is_zh() {
                      format!("已新建连线 {edge_id}（{from_id} → {to_id}）。")
                    } else {
                      format!("Created edge {edge_id} ({from_id} → {to_id}).")
                    },
                    NoticeLevel::Success,
                  );
                }
                Err(err) => push_notice(
                  cur_locale().t("Connect Failed", "连线失败"),
                  err,
                  NoticeLevel::Error,
                ),
              }
            }
            ViewportEvent::ConnectToNewNodeCommit {
              from_id,
              svg_x,
              svg_y,
              from_side,
            } => {
              context_menu.set(None);
              let res =
                workspace
                  .write()
                  .add_connected_node(&from_id, Some((svg_x, svg_y)), from_side);
              match res {
                Ok((new_id, edge_id)) => {
                  let ws = workspace.peek();
                  sync_peers_to_js(&ws);
                  let sel = ws.selected.clone();
                  let next_expanded = default_expanded_outline_ids(&ws.outline);
                  drop(ws);
                  expanded_outline.set(next_expanded);
                  sync_selection_to_js(sel.as_ref());
                  let loc = cur_locale();
                  push_notice(
                    loc.t("Node Created & Connected", "已新建并连接节点"),
                    if loc.is_zh() {
                      format!("已新建节点 {new_id} 并通过 {edge_id} 连接。")
                    } else {
                      format!("Added {new_id} connected via {edge_id}.")
                    },
                    NoticeLevel::Success,
                  );
                }
                Err(err) => push_notice(
                  cur_locale().t("Create & Connect Failed", "新建连线失败"),
                  err,
                  NoticeLevel::Error,
                ),
              }
            }
            ViewportEvent::ReconnectEdgeCommit {
              edge_key,
              end,
              new_node_id,
            } => {
              context_menu.set(None);
              let res = workspace
                .write()
                .reconnect_edge(&edge_key, end, &new_node_id);
              match res {
                Ok(new_key) => {
                  let ws = workspace.peek();
                  sync_peers_to_js(&ws);
                  let sel = ws.selected.clone();
                  drop(ws);
                  sync_selection_to_js(sel.as_ref());
                  let loc = cur_locale();
                  push_notice(
                    loc.t("Edge Reconnected", "连线已改连"),
                    if loc.is_zh() {
                      format!("已将 {new_key} 重新连接至 {new_node_id}。")
                    } else {
                      format!("Rewired {new_key} to {new_node_id}.")
                    },
                    NoticeLevel::Info,
                  );
                }
                Err(err) => push_notice(
                  cur_locale().t("Reconnect Failed", "改连失败"),
                  err,
                  NoticeLevel::Error,
                ),
              }
            }
            ViewportEvent::DisconnectEdgeCommit { edge_key } => {
              context_menu.set(None);
              let sel = EntitySelection {
                id: edge_key.clone(),
                kind: EntityKind::Edge,
              };
              let res = workspace.write().delete_entity(&sel);
              match res {
                Ok(_) => {
                  let ws = workspace.peek();
                  sync_peers_to_js(&ws);
                  drop(ws);
                  sync_selection_to_js(None);
                  let loc = cur_locale();
                  push_notice(
                    loc.t("Edge Disconnected", "连线已断开"),
                    if loc.is_zh() {
                      format!("已移除连线 {edge_key}（节点坐标保持不变）。")
                    } else {
                      format!("Removed edge {edge_key} (node positions preserved).")
                    },
                    NoticeLevel::Info,
                  );
                }
                Err(err) => push_notice(
                  cur_locale().t("Disconnect Failed", "断线失败"),
                  err,
                  NoticeLevel::Error,
                ),
              }
            }
            ViewportEvent::ContextMenuRequest {
              client_x,
              client_y,
              svg_x,
              svg_y,
              entity_id,
              entity_kind,
            } => {
              let entity = entity_id.map(|id| EntitySelection {
                id,
                kind: ViewportEvent::parse_entity_kind(entity_kind.as_deref()),
              });
              if let Some(ref sel) = entity {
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
                sync_selection_to_js(Some(sel));
              }
              ctx_opened_at.set(Some(Instant::now()));
              context_menu.set(Some(CanvasContextMenuState {
                client_x,
                client_y,
                svg_x,
                svg_y,
                entity,
              }));
            }
            ViewportEvent::IrAutoApplyDue { seq } => {
              if seq != *auto_apply_seq.peek() || !*auto_apply.peek() {
                continue;
              }
              let draft = editor_draft.peek().clone();
              let res = workspace.write().apply_editor_source(&draft);
              if let Ok(changed) = res {
                last_synced_source.set(draft);
                if changed {
                  let next_expanded = default_expanded_outline_ids(&workspace.peek().outline);
                  expanded_outline.set(next_expanded);
                  sync_peers_to_js(&workspace.peek());
                }
              }
            }
          }
        }
      });
    });
  }

  // Keep inline IR editor & Inspector rename drafts synchronized whenever workspace
  // updates from canvas, inspector, theme switcher, disk reload, undo/redo, or selection change.
  use_effect(move || {
    let ws = workspace.read();
    let latest = ws.raw_source.clone();
    if latest != *last_synced_source.peek() {
      last_synced_source.set(latest.clone());
      editor_draft.set(latest);
    }

    let latest_title = ws.doc.meta.title.clone();
    if latest_title != *last_synced_doc_title.peek() {
      last_synced_doc_title.set(latest_title.clone());
      doc_title_draft.set(latest_title);
    }

    let latest_entity = ws.selected.as_ref().and_then(|s| {
      ws.entity_text_fields(s)
        .map(|f| (s.id.clone(), s.kind, f.primary, f.secondary))
    });
    if latest_entity != *last_synced_entity_text.peek() {
      if let Some((_, _, ref primary, ref secondary)) = latest_entity {
        entity_label_draft.set(primary.clone());
        entity_subtitle_draft.set(secondary.clone().unwrap_or_default());
      } else {
        entity_label_draft.set(String::new());
        entity_subtitle_draft.set(String::new());
      }
      last_synced_entity_text.set(latest_entity);
    }

    let latest_edge_extra = ws
      .selected
      .as_ref()
      .filter(|s| s.kind == EntityKind::Edge)
      .and_then(|s| {
        ws.edge_semantics(&s.id)
          .map(|sem| (s.id.clone(), edge_extra_text_tuple(&sem)))
      });
    if latest_edge_extra != *last_synced_edge_extra.peek() {
      if let Some((_, (ref fc, ref tc, ref act))) = latest_edge_extra {
        edge_from_card_draft.set(fc.clone());
        edge_to_card_draft.set(tc.clone());
        edge_state_action_draft.set(act.clone());
      } else {
        edge_from_card_draft.set(String::new());
        edge_to_card_draft.set(String::new());
        edge_state_action_draft.set(String::new());
      }
      last_synced_edge_extra.set(latest_edge_extra);
    }

    let latest_node_extra = ws
      .selected
      .as_ref()
      .filter(|s| s.kind == EntityKind::Node)
      .and_then(|s| {
        ws.node_semantics(&s.id)
          .map(|sem| (s.id.clone(), node_extra_text_tuple(&sem)))
      });
    if latest_node_extra != *last_synced_node_extra.peek() {
      if let Some((_, (ref ent, ref ext, ref badge))) = latest_node_extra {
        node_state_entry_draft.set(ent.clone());
        node_state_exit_draft.set(ext.clone());
        node_mm_badge_draft.set(badge.clone());
      } else {
        node_state_entry_draft.set(String::new());
        node_state_exit_draft.set(String::new());
        node_mm_badge_draft.set(String::new());
      }
      last_synced_node_extra.set(latest_node_extra);
    }
  });

  // Event-driven filesystem watcher (0 polling timers, cancels cleanly on file switch).
  let mut watcher_task: Signal<Option<dioxus::core::Task>> = use_signal(|| None);
  let active_file = workspace.read().file_path.clone();
  use_effect(use_reactive((&active_file,), move |(watched_file,)| {
    if let Some(prev) = watcher_task.write().take() {
      prev.cancel();
    }
    let Some(path) = watched_file else {
      return;
    };
    let Ok(watcher) = FileWatcher::start(&path, Duration::from_millis(120)) else {
      return;
    };
    let task = spawn(async move {
      let watcher = watcher;
      while let Some(ev) = watcher.next_event().await {
        match ev {
          WatchEvent::Changed(_) => {
            let outcome = workspace.write().reload_from_disk();
            match outcome {
              ReloadOutcome::Reloaded {
                preserved_overrides,
                orphan_warnings,
              } => {
                let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
                expanded_outline.set(next_expanded);
                sync_peers_to_js(&workspace.read());
                let loc = cur_locale();
                let mut desc = loc
                  .t(
                    "Reloaded updated IR from disk.",
                    "已从磁盘重新加载最新 IR。",
                  )
                  .to_owned();
                if preserved_overrides {
                  desc.push_str(loc.t(
                    " Preserved active visual overrides.",
                    " 已保留当前视觉覆写。",
                  ));
                }
                if orphan_warnings > 0 {
                  if loc.is_zh() {
                    desc.push_str(&format!(" 检测到 {orphan_warnings} 条孤立覆写警告。"));
                  } else {
                    desc.push_str(&format!(" {orphan_warnings} orphan override warning(s)."));
                  }
                }
                push_notice(
                  loc.t("Hot Reloaded", "已热重载"),
                  desc,
                  NoticeLevel::Success,
                );
              }
              ReloadOutcome::Error(err) => {
                push_notice(
                  cur_locale().t("Reload Parse Error", "重载解析失败"),
                  err,
                  NoticeLevel::Error,
                );
              }
              ReloadOutcome::SkippedSelfWrite | ReloadOutcome::NoFileAttached => {}
            }
          }
          WatchEvent::Removed(p) => {
            let loc = cur_locale();
            push_notice(
              loc.t("File Removed", "文件已移除"),
              if loc.is_zh() {
                format!("监听的文件已不存在：{}", p.display())
              } else {
                format!("Watched file no longer exists: {}", p.display())
              },
              NoticeLevel::Warning,
            );
          }
          WatchEvent::Error(err) => {
            push_notice(
              cur_locale().t("File Watcher Error", "文件监听异常"),
              err,
              NoticeLevel::Error,
            );
          }
        }
      }
    });
    watcher_task.set(Some(task));
  }));

  // Snapshot view data for this render pass.
  let ws_read = workspace.read();
  let display_name = ws_read.display_name();
  let doc_title = ws_read.doc.meta.title.clone();
  let doc_kind_enum = ws_read.doc.kind();
  let doc_preset = ws_read.doc.theme.preset;
  let resolved_doc_theme = ResolvedTheme::resolve(&ws_read.doc.theme);
  let has_theme_token_overrides = !ws_read.doc.theme.tokens.is_empty();
  let canvas_w = ws_read.rendered.width;
  let canvas_h = ws_read.rendered.height;
  let svg_markup = ws_read.rendered.svg.clone();
  let raw_source = ws_read.raw_source.clone();
  let format_enum = ws_read.format;
  let format_label = ws_read.format.label();
  let is_dirty = ws_read.dirty;
  let has_file = ws_read.file_path.is_some();
  let parse_error = ws_read.parse_error.clone();
  let active_sample = ws_read.active_sample;
  let filtered_outline = filter_outline(&ws_read.outline, &outline_query());
  let selected_entity = ws_read.selected.clone();
  let multi_selected_ids = ws_read.multi_selected_nodes.clone();
  let multi_selected_rects: Vec<(String, specdraw_core::geometry::Rect)> = multi_selected_ids
    .iter()
    .filter_map(|id| ws_read.entity_bounds(id).map(|r| (id.clone(), r)))
    .collect();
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
  let report = ws_read.effective_report();
  let error_count = report.error_count;
  let warning_count = report.warning_count;
  let has_orphan_warnings = report
    .diagnostics
    .iter()
    .any(|d| d.code == DiagnosticCode::OrphanOverride);
  let crossings = report.metrics.crossings.unwrap_or(0);
  let node_count = report.metrics.node_count;
  let edge_count = report.metrics.edge_count;
  let override_node_count = ws_read.doc.overrides.nodes.len();
  let override_edge_count = ws_read.doc.overrides.edges.len();
  let camera = ws_read.camera;
  let camera_matrix = camera.to_css_matrix();
  let zoom_pct = camera.zoom_percent();
  let can_undo = ws_read.can_undo();
  let can_redo = ws_read.history.can_redo();
  let undo_label = ws_read.history.undo_label().map(str::to_owned);
  let redo_label = ws_read.history.redo_label().map(str::to_owned);
  let reload_count = ws_read.reload_count;
  let connectable_nodes = ws_read.connectable_node_options();
  let minimap_nodes = ws_read.peer_node_boxes();
  let minimap_hint = minimap_nodes.len() >= 20;
  let is_node_selected = selected_entity
    .as_ref()
    .is_some_and(|s| s.kind == EntityKind::Node);
  let has_positional_overrides = ws_read.has_positional_overrides();
  let selected_incident_edges = selected_entity
    .as_ref()
    .filter(|s| s.kind == EntityKind::Node)
    .map(|s| ws_read.incident_edges(&s.id))
    .unwrap_or_default();
  let cur_editor_prefs = editor_prefs();
  let locale = cur_editor_prefs.effective_locale_with_system(system_locale);
  let mut all_commands = ws_read.build_command_actions_for_locale(locale);
  drop(ws_read);

  let recent_snapshot = recent_files();
  for (idx, path) in recent_snapshot.iter().enumerate() {
    let fname = format_recent_label(path);
    let en_lbl = format!("Open Recent: {fname}");
    all_commands.push(CommandAction {
      id: format!("recent:{idx}"),
      group: "Recent Files",
      label: if locale.is_zh() {
        format!("最近打开：{fname}")
      } else {
        en_lbl.clone()
      },
      keywords: if locale.is_zh() {
        en_lbl
      } else {
        String::new()
      },
      shortcut: None,
    });
  }

  let selected_id_for_tree = selected_entity
    .as_ref()
    .map(|s| s.id.clone())
    .unwrap_or_default();

  // Shared Studio actions (all Copy via Dioxus Signals!).
  let mut focus_and_sync = move |target_id: &str| {
    let (vw, vh) = *stage_size.peek();
    let maybe_cam = workspace.write().focus_entity(target_id, vw, vh);
    if let Some(cam) = maybe_cam {
      sync_camera_to_js(cam);
    }
    let sel = workspace.read().selected.clone();
    sync_selection_to_js(sel.as_ref());
  };

  let mut switch_sample = move |sample: BuiltInSample| {
    let res = workspace.write().load_sample(sample);
    match res {
      Ok(()) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        let next_cam = {
          let ws = workspace.read();
          if ws.doc.overrides.viewport.is_some() {
            ws.camera
          } else {
            let (vw, vh) = *stage_size.peek();
            ViewportCamera::fit_stage(
              f64::from(ws.rendered.width),
              f64::from(ws.rendered.height),
              vw,
              vh,
            )
          }
        };
        workspace.write().camera = next_cam;
        sync_camera_to_js(next_cam);
        sync_peers_to_js(&workspace.read());
        let loc = cur_locale();
        push_notice(
          loc.t("Sample Loaded", "已加载示例"),
          if loc.is_zh() {
            format!(
              "已切换至「{}」官方黄金示例。",
              i18n::sample_label(loc, sample)
            )
          } else {
            format!("Switched to {} golden fixture.", sample.label())
          },
          NoticeLevel::Info,
        );
      }
      Err(err) => push_notice(
        cur_locale().t("Load Failed", "加载失败"),
        err,
        NoticeLevel::Error,
      ),
    }
  };

  let mut toggle_doc_theme = move |preset: ThemePreset| {
    let res = workspace.write().set_theme_preset(preset);
    let loc = cur_locale();
    match res {
      Ok(()) => {
        push_notice(
          loc.t("Theme Updated", "主题已切换"),
          if loc.is_zh() {
            format!(
              "已应用「{}」。",
              i18n::theme_preset_short_label(loc, preset)
            )
          } else {
            format!("Applied {}.", preset.label())
          },
          NoticeLevel::Info,
        );
      }
      Err(err) => push_notice(
        loc.t("Theme Error", "主题切换失败"),
        err,
        NoticeLevel::Error,
      ),
    }
  };

  let mut record_recent_path = move |path: &std::path::Path| {
    let store = recent_store_sig.peek().clone();
    let current = recent_files.peek().clone();
    let updated = record_recent_file(current, path, store.as_deref());
    recent_files.set(updated);
  };

  let mut open_file_path = move |path: PathBuf| {
    let loc = cur_locale();
    if !path.exists() {
      let store = recent_store_sig.peek().clone();
      let current = recent_files.peek().clone();
      let updated = remove_recent_file(current, &path, store.as_deref());
      recent_files.set(updated);
      push_notice(
        loc.t("File Not Found", "文件不存在"),
        if loc.is_zh() {
          format!("{} 已不存在，已从「最近打开」移除。", path.display())
        } else {
          format!(
            "{} no longer exists and was removed from Recent Files.",
            path.display()
          )
        },
        NoticeLevel::Warning,
      );
      return;
    }
    let res = workspace.write().open_file(&path);
    match res {
      Ok(()) => {
        record_recent_path(&path);
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        let next_cam = {
          let ws = workspace.read();
          if ws.doc.overrides.viewport.is_some() {
            ws.camera
          } else {
            let (vw, vh) = *stage_size.peek();
            ViewportCamera::fit_stage(
              f64::from(ws.rendered.width),
              f64::from(ws.rendered.height),
              vw,
              vh,
            )
          }
        };
        workspace.write().camera = next_cam;
        sync_camera_to_js(next_cam);
        sync_peers_to_js(&workspace.read());
        export_dir.set(
          workspace
            .read()
            .default_export_dir()
            .to_string_lossy()
            .into_owned(),
        );
        push_notice(
          loc.t("Opened File", "已打开文件"),
          if loc.is_zh() {
            format!("已加载 {} 并开启实时监听。", path.display())
          } else {
            format!("Loaded {} with live file watch.", path.display())
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => push_notice(loc.t("Open Failed", "打开失败"), err, NoticeLevel::Error),
    }
  };

  let mut import_mermaid_file_path = move |path: PathBuf| {
    let loc = cur_locale();
    match std::fs::read_to_string(&path) {
      Ok(src) => {
        let res = workspace.write().import_mermaid_source(&src);
        match res {
          Ok(warn_count) => {
            mermaid_error.set(None);
            mermaid_open.set(false);
            let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
            expanded_outline.set(next_expanded);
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
            sync_camera_to_js(next_cam);
            sync_peers_to_js(&workspace.read());
            push_notice(
              loc.t("Mermaid File Imported", "已导入 Mermaid 文件"),
              if loc.is_zh() {
                if warn_count > 0 {
                  format!(
                    "已将 {} 转为规范 IR（含 {warn_count} 条导入提示）。",
                    format_recent_label(&path)
                  )
                } else {
                  format!("已将 {} 转为规范 IR。", format_recent_label(&path))
                }
              } else {
                let suffix = if warn_count > 0 {
                  format!(" ({warn_count} import warning(s))")
                } else {
                  String::new()
                };
                format!(
                  "Imported {} into canonical IR{suffix}.",
                  format_recent_label(&path)
                )
              },
              NoticeLevel::Success,
            );
          }
          Err(err) => push_notice(
            loc.t("Mermaid Import Failed", "Mermaid 导入失败"),
            err,
            NoticeLevel::Error,
          ),
        }
      }
      Err(err) => push_notice(
        loc.t("Mermaid Read Failed", "读取 Mermaid 文件失败"),
        if loc.is_zh() {
          format!("无法读取 {}：{err}", path.display())
        } else {
          format!("Failed to read {}: {err}", path.display())
        },
        NoticeLevel::Error,
      ),
    }
  };

  let do_save_as = move || {
    let loc = cur_locale();
    let (default_name, is_json) = {
      let ws = workspace.read();
      let ext = match ws.format {
        SourceFormat::Yaml => "specdraw.yaml",
        SourceFormat::Json => "specdraw.json",
      };
      (
        format!("{}.{ext}", ws.doc.meta.slug),
        ws.format == SourceFormat::Json,
      )
    };
    spawn(async move {
      let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(loc.t("Save SpecDraw IR As", "另存 SpecDraw IR 为"))
        .set_file_name(&default_name);
      dialog = if is_json {
        dialog
          .add_filter("SpecDraw JSON", &["json"])
          .add_filter("SpecDraw YAML", &["yaml", "yml"])
      } else {
        dialog
          .add_filter("SpecDraw YAML", &["yaml", "yml"])
          .add_filter("SpecDraw JSON", &["json"])
      };
      if let Some(handle) = dialog.save_file().await {
        let target = handle.path().to_path_buf();
        let res = workspace.write().save_as(&target);
        match res {
          Ok(()) => {
            record_recent_path(&target);
            export_dir.set(
              workspace
                .read()
                .default_export_dir()
                .to_string_lossy()
                .into_owned(),
            );
            push_notice(
              loc.t("Saved As", "已另存为"),
              if loc.is_zh() {
                format!("已原子写入 {}。", target.display())
              } else {
                format!("Atomically wrote {}.", target.display())
              },
              NoticeLevel::Success,
            );
          }
          Err(err) => push_notice(loc.t("Save Failed", "保存失败"), err, NoticeLevel::Error),
        }
      }
    });
  };

  let do_open_file = move || {
    let loc = cur_locale();
    spawn(async move {
      let picked = rfd::AsyncFileDialog::new()
        .set_title(loc.t("Open SpecDraw IR", "打开 SpecDraw IR 文件"))
        .add_filter("SpecDraw IR", &["yaml", "yml", "json"])
        .pick_file()
        .await;
      if let Some(handle) = picked {
        open_file_path(handle.path().to_path_buf());
      }
    });
  };

  let do_pick_export_dir = move || {
    let loc = cur_locale();
    spawn(async move {
      if let Some(folder) = rfd::AsyncFileDialog::new()
        .set_title(loc.t("Select Export Directory", "选择导出目录"))
        .pick_folder()
        .await
      {
        export_dir.set(folder.path().to_string_lossy().into_owned());
      }
    });
  };

  let mut do_save = move || {
    if workspace.read().file_path.is_none() {
      do_save_as();
      return;
    }
    let loc = cur_locale();
    let res = workspace.write().save_to_disk();
    match res {
      Ok(path) => push_notice(
        loc.t("Saved", "已保存"),
        if loc.is_zh() {
          format!("已原子写入 {}。", path.display())
        } else {
          format!("Atomically wrote {}.", path.display())
        },
        NoticeLevel::Success,
      ),
      Err(err) => push_notice(
        loc.t("Save Skipped", "未执行保存"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_apply_editor = move || {
    let loc = cur_locale();
    let draft = editor_draft();
    let res = workspace.write().apply_editor_source(&draft);
    match res {
      Ok(true) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        sync_peers_to_js(&workspace.read());
        push_notice(
          loc.t("IR Applied", "已应用 IR 源码"),
          loc
            .t(
              "Re-rendered diagram from inline IR source.",
              "已根据左侧 IR 源码重新渲染图表。",
            )
            .to_owned(),
          NoticeLevel::Success,
        );
      }
      Ok(false) => push_notice(
        loc.t("No Semantic Change", "内容无变化"),
        loc
          .t(
            "IR source matches current rendered diagram.",
            "当前 IR 源码与已渲染图表一致。",
          )
          .to_owned(),
        NoticeLevel::Info,
      ),
      Err(err) => push_notice(
        loc.t("IR Syntax Error", "IR 语法错误"),
        err,
        NoticeLevel::Error,
      ),
    }
  };

  let mut do_switch_format = move |next: SourceFormat| {
    let loc = cur_locale();
    let res = workspace.write().set_source_format(next);
    match res {
      Ok(()) => push_notice(
        loc.t("Format Switched", "已切换格式"),
        if loc.is_zh() {
          format!("已将实时 IR 视图转换为 {}。", next.label())
        } else {
          format!("Converted live IR view to {}.", next.label())
        },
        NoticeLevel::Info,
      ),
      Err(err) => push_notice(
        loc.t("Format Error", "格式转换失败"),
        err,
        NoticeLevel::Error,
      ),
    }
  };

  let mut do_new_from_template = move |kind: DiagramKind| {
    let loc = cur_locale();
    let res = workspace.write().new_from_template(kind);
    match res {
      Ok(()) => {
        new_dialog_open.set(false);
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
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
        sync_camera_to_js(next_cam);
        sync_peers_to_js(&workspace.read());
        push_notice(
          loc.t("New Diagram Created", "已新建图表"),
          if loc.is_zh() {
            format!(
              "已基于零告警「{}」模板创建新图表。",
              i18n::diagram_kind_label(loc, kind)
            )
          } else {
            format!("Started from clean 0-lint {} template.", kind.label())
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => push_notice(
        loc.t("New Diagram Failed", "新建图表失败"),
        err,
        NoticeLevel::Error,
      ),
    }
  };

  let mut do_import_mermaid = move || {
    let loc = cur_locale();
    let src = mermaid_draft();
    let enhance = mermaid_enhance();
    let res = workspace
      .write()
      .import_mermaid_source_with_options(&src, enhance);
    match res {
      Ok(warn_count) => {
        mermaid_error.set(None);
        mermaid_open.set(false);
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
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
        sync_camera_to_js(next_cam);
        sync_peers_to_js(&workspace.read());
        let desc = if loc.is_zh() {
          let mode_note = if enhance {
            "（已启用美学强化）"
          } else {
            ""
          };
          let suffix = if warn_count > 0 {
            format!("，含 {warn_count} 条导入提示")
          } else {
            String::new()
          };
          format!("已将 Mermaid 源码转译为规范 IR{mode_note}{suffix}。")
        } else {
          let mode_note = if enhance {
            " with SpecDraw enhance"
          } else {
            ""
          };
          let suffix = if warn_count > 0 {
            format!(" ({warn_count} import warning(s))")
          } else {
            String::new()
          };
          format!("Converted Mermaid diagram into canonical IR{mode_note}{suffix}.")
        };
        push_notice(
          loc.t("Mermaid Imported", "已导入 Mermaid"),
          desc,
          NoticeLevel::Success,
        );
      }
      Err(err) => mermaid_error.set(Some(err)),
    }
  };

  let mut execute_replace_action = move |action: PendingReplaceAction| match action {
    PendingReplaceAction::SwitchSample(sample) => switch_sample(sample),
    PendingReplaceAction::OpenNewDialog => new_dialog_open.set(true),
    PendingReplaceAction::OpenFileDialog => do_open_file(),
    PendingReplaceAction::OpenMermaidDialog => {
      mermaid_error.set(None);
      mermaid_open.set(true);
    }
    PendingReplaceAction::OpenPath(path) => open_file_path(path),
    PendingReplaceAction::ImportMermaidPath(path) => import_mermaid_file_path(path),
  };

  let mut request_replace_action = move |action: PendingReplaceAction| {
    if workspace.read().dirty {
      pending_replace.set(Some(action));
    } else {
      execute_replace_action(action);
    }
  };

  let mut do_save_then_replace = move |action: PendingReplaceAction| {
    let loc = cur_locale();
    if workspace.read().file_path.is_some() {
      let res = workspace.write().save_to_disk();
      match res {
        Ok(path) => {
          push_notice(
            loc.t("Saved", "已保存"),
            if loc.is_zh() {
              format!("已原子写入 {}。", path.display())
            } else {
              format!("Atomically wrote {}.", path.display())
            },
            NoticeLevel::Success,
          );
          execute_replace_action(action);
        }
        Err(err) => push_notice(loc.t("Save Failed", "保存失败"), err, NoticeLevel::Error),
      }
      return;
    }
    let (default_name, is_json) = {
      let ws = workspace.read();
      let ext = match ws.format {
        SourceFormat::Yaml => "specdraw.yaml",
        SourceFormat::Json => "specdraw.json",
      };
      (
        format!("{}.{ext}", ws.doc.meta.slug),
        ws.format == SourceFormat::Json,
      )
    };
    spawn(async move {
      let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(loc.t(
          "Save SpecDraw IR Before Continuing",
          "继续前先保存 SpecDraw IR",
        ))
        .set_file_name(&default_name);
      dialog = if is_json {
        dialog
          .add_filter("SpecDraw JSON", &["json"])
          .add_filter("SpecDraw YAML", &["yaml", "yml"])
      } else {
        dialog
          .add_filter("SpecDraw YAML", &["yaml", "yml"])
          .add_filter("SpecDraw JSON", &["json"])
      };
      if let Some(handle) = dialog.save_file().await {
        let target = handle.path().to_path_buf();
        let res = workspace.write().save_as(&target);
        match res {
          Ok(()) => {
            record_recent_path(&target);
            export_dir.set(
              workspace
                .read()
                .default_export_dir()
                .to_string_lossy()
                .into_owned(),
            );
            push_notice(
              loc.t("Saved As", "已另存为"),
              if loc.is_zh() {
                format!("已原子写入 {}。", target.display())
              } else {
                format!("Atomically wrote {}.", target.display())
              },
              NoticeLevel::Success,
            );
            execute_replace_action(action);
          }
          Err(err) => push_notice(loc.t("Save Failed", "保存失败"), err, NoticeLevel::Error),
        }
      }
    });
  };

  let mut do_toggle_left_panel = move || {
    zen_restore.set(None);
    left_collapsed.set(!left_collapsed());
  };

  let mut do_toggle_right_panel = move || {
    zen_restore.set(None);
    right_collapsed.set(!right_collapsed());
  };

  let mut do_toggle_zen_mode = move || {
    let (next_left, next_right, next_restore) =
      toggle_zen_panels(left_collapsed(), right_collapsed(), zen_restore());
    left_collapsed.set(next_left);
    right_collapsed.set(next_right);
    zen_restore.set(next_restore);
  };

  let mut do_reload_from_disk = move || {
    let loc = cur_locale();
    let outcome = workspace.write().reload_from_disk();
    match outcome {
      ReloadOutcome::Reloaded {
        preserved_overrides,
        orphan_warnings,
      } => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        sync_peers_to_js(&workspace.read());
        let msg = if loc.is_zh() {
          format!(
            "已从磁盘重载（保留覆写：{}，孤立告警：{orphan_warnings}）。",
            if preserved_overrides { "是" } else { "否" }
          )
        } else {
          format!(
            "Reloaded from disk (overrides preserved: {preserved_overrides}, orphan warnings: {orphan_warnings})."
          )
        };
        push_notice(loc.t("Reloaded", "已重载"), msg, NoticeLevel::Success);
      }
      ReloadOutcome::SkippedSelfWrite => {
        push_notice(
          loc.t("Up to Date", "已是最新"),
          loc
            .t(
              "Disk file matches current buffer.",
              "磁盘文件与当前缓存内容一致。",
            )
            .to_owned(),
          NoticeLevel::Info,
        );
      }
      ReloadOutcome::NoFileAttached => {
        push_notice(
          loc.t("Built-in Sample", "内置示例模式"),
          loc
            .t(
              "Open a .specdraw.yaml/.specdraw.json file via CLI argument to enable disk reload.",
              "请先打开本地 .specdraw.yaml / .specdraw.json 文件以启用磁盘重载。",
            )
            .to_owned(),
          NoticeLevel::Info,
        );
      }
      ReloadOutcome::Error(err) => {
        push_notice(loc.t("Reload Failed", "重载失败"), err, NoticeLevel::Error)
      }
    }
  };

  let mut do_prune_orphans = move || {
    let loc = cur_locale();
    let res = workspace.write().prune_orphan_overrides();
    match res {
      Ok(removed) if !removed.is_empty() => {
        sync_peers_to_js(&workspace.read());
        push_notice(
          loc.t("Pruned Orphans", "已清理孤立覆写"),
          if loc.is_zh() {
            format!("已移除 {} 条无效覆写记录。", removed.len())
          } else {
            format!("Removed {} stale override(s).", removed.len())
          },
          NoticeLevel::Success,
        );
      }
      Ok(_) => push_notice(
        loc.t("Clean", "无需清理"),
        loc
          .t("No orphan overrides found.", "未发现孤立视觉覆写条目。")
          .to_owned(),
        NoticeLevel::Info,
      ),
      Err(err) => push_notice(loc.t("Prune Failed", "清理失败"), err, NoticeLevel::Error),
    }
  };

  let mut do_convert_flowchart_to_arch = move || {
    let loc = cur_locale();
    let res = workspace.write().convert_flowchart_to_arch();
    match res {
      Ok(()) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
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
        sync_camera_to_js(next_cam);
        sync_peers_to_js(&workspace.read());
        push_notice(
          loc.t("Upgraded to Layered Architecture", "已升格为分层架构图"),
          loc
            .t(
              "Converted flowchart to 12-column swimlane arch IR. Press ⌘Z to revert.",
              "已将流程图转换为 12 列泳道架构图，按 ⌘Z 可一键撤回。",
            )
            .to_owned(),
          NoticeLevel::Success,
        );
      }
      Err(err) => {
        push_notice(
          loc.t("Conversion Failed", "转换失败"),
          err,
          NoticeLevel::Error,
        );
      }
    }
  };

  let mut do_undo = move || {
    let loc = cur_locale();
    let res = workspace.write().undo();
    match res {
      Ok(Some(label)) => {
        sync_peers_to_js(&workspace.read());
        push_notice(loc.t("Undone", "已撤销"), label, NoticeLevel::Info);
      }
      Ok(None) => {}
      Err(err) => push_notice(loc.t("Undo Failed", "撤销失败"), err, NoticeLevel::Error),
    }
  };

  let mut do_add_node = move || {
    let loc = cur_locale();
    let res = workspace.write().add_node();
    match res {
      Ok(new_id) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        sync_peers_to_js(&workspace.read());
        focus_and_sync(&new_id);
        push_notice(
          loc.t("Node Added", "已添加节点"),
          if loc.is_zh() {
            format!("已添加节点「{new_id}」（双击可重命名，⌘Z 可撤销）。")
          } else {
            format!("Added semantic node '{new_id}' (double-click to rename, ⌘Z to undo).")
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => push_notice(
        loc.t("Add Node Failed", "添加节点失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_add_node_at =
    move |svg_x: Option<f64>, svg_y: Option<f64>, shape_hint: Option<FlowShape>| {
      let loc = cur_locale();
      let res = match (svg_x, svg_y) {
        (Some(x), Some(y)) => workspace.write().add_node_at(x, y, shape_hint),
        _ => workspace.write().add_node(),
      };
      match res {
        Ok(new_id) => {
          let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
          expanded_outline.set(next_expanded);
          sync_peers_to_js(&workspace.read());
          let sel = workspace.read().selected.clone();
          sync_selection_to_js(sel.as_ref());
          push_notice(
            loc.t("Node Added", "已添加节点"),
            if loc.is_zh() {
              format!("已在光标处添加节点「{new_id}」（双击可重命名，⌘Z 可撤销）。")
            } else {
              format!("Added '{new_id}' at cursor (double-click to rename, ⌘Z to undo).")
            },
            NoticeLevel::Success,
          );
        }
        Err(err) => push_notice(
          loc.t("Add Node Failed", "添加节点失败"),
          err,
          NoticeLevel::Warning,
        ),
      }
    };

  let mut do_add_connected_node = move |from_id: String| {
    let loc = cur_locale();
    let res = workspace.write().add_connected_node(&from_id, None, None);
    match res {
      Ok((new_id, edge_id)) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        sync_peers_to_js(&workspace.read());
        let sel = workspace.read().selected.clone();
        sync_selection_to_js(sel.as_ref());
        push_notice(
          loc.t("Node Added & Connected", "已新建并连接节点"),
          if loc.is_zh() {
            format!("已新建节点「{new_id}」并通过 {edge_id} 连接。")
          } else {
            format!("Added '{new_id}' connected via {edge_id}.")
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => push_notice(
        loc.t("Add Connected Node Failed", "新建连线节点失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_start_connect_mode = move |from_id: String| {
    let loc = cur_locale();
    if let Some(eval) = viewport_channel.peek().as_ref() {
      let _ = eval.send(ViewportCommand::StartConnectMode {
        from_id: from_id.clone(),
        from_side: None,
      });
    }
    push_notice(
      loc.t("Connect Mode", "连线模式"),
      if loc.is_zh() {
        format!("请点击目标节点以从「{from_id}」建立连线（按 Esc 或右键取消）。")
      } else {
        format!("Click any target node to connect from '{from_id}' (Esc or right-click to cancel).")
      },
      NoticeLevel::Info,
    );
  };

  let mut do_auto_layout = move || {
    let loc = cur_locale();
    let res = workspace.write().auto_layout();
    match res {
      Ok(true) => {
        sync_peers_to_js(&workspace.read());
        push_notice(
          loc.t("Auto-Layout Applied", "已执行自动重排"),
          loc
            .t(
              "Cleared pinned coordinates and re-ran deterministic layout (⌘Z to undo).",
              "已清空固定坐标并重新执行确定性自动布局（⌘Z 可撤回）。",
            )
            .to_owned(),
          NoticeLevel::Info,
        );
      }
      Ok(false) => push_notice(
        loc.t("Already Auto-Laid Out", "当前已是自动布局"),
        loc
          .t(
            "No pinned node positions or manual bends to clear.",
            "没有需要清理的固定节点坐标或手动拐点。",
          )
          .to_owned(),
        NoticeLevel::Info,
      ),
      Err(err) => push_notice(
        loc.t("Auto-Layout Failed", "自动重排失败"),
        err,
        NoticeLevel::Error,
      ),
    }
  };

  let mut do_insert_node_on_edge = move |edge_key: String, svg_pos: Option<(f64, f64)>| {
    let loc = cur_locale();
    let res = workspace.write().insert_node_on_edge(&edge_key, svg_pos);
    match res {
      Ok(new_id) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        sync_peers_to_js(&workspace.read());
        let sel = workspace.read().selected.clone();
        sync_selection_to_js(sel.as_ref());
        push_notice(
          loc.t("Inserted Node on Edge", "已在线上插入节点"),
          if loc.is_zh() {
            format!("已通过新节点「{new_id}」拆分连线 {edge_key}（⌘Z 可撤回）。")
          } else {
            format!("Split {edge_key} through new node '{new_id}' (⌘Z to undo).")
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => push_notice(
        loc.t("Insert Node Failed", "插入节点失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_reverse_edge = move |edge_key: String| {
    let loc = cur_locale();
    let res = workspace.write().reverse_edge(&edge_key);
    match res {
      Ok(new_key) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        sync_peers_to_js(&workspace.read());
        let sel = workspace.read().selected.clone();
        sync_selection_to_js(sel.as_ref());
        push_notice(
          loc.t("Edge Reversed", "已反转连线方向"),
          if loc.is_zh() {
            format!("已反转连线 {new_key} 的方向（节点坐标保持不变）。")
          } else {
            format!("Reversed direction of {new_key} (node positions preserved).")
          },
          NoticeLevel::Info,
        );
      }
      Err(err) => push_notice(
        loc.t("Reverse Failed", "反转方向失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_disconnect_node_edges = move |node_id: String| {
    let loc = cur_locale();
    let res = workspace.write().disconnect_node_edges(&node_id);
    match res {
      Ok(0) => push_notice(
        loc.t("No Connected Edges", "无关联连线"),
        if loc.is_zh() {
          format!("节点「{node_id}」当前没有可断开的连线。")
        } else {
          format!("Node '{node_id}' has no edges to disconnect.")
        },
        NoticeLevel::Info,
      ),
      Ok(count) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        sync_peers_to_js(&workspace.read());
        let sel = workspace.read().selected.clone();
        sync_selection_to_js(sel.as_ref());
        push_notice(
          loc.t("Edges Disconnected", "已断开关联连线"),
          if loc.is_zh() {
            format!("已断开节点「{node_id}」的 {count} 条连线（节点坐标保持不变）。")
          } else {
            format!("Disconnected {count} edge(s) from '{node_id}' (node positions preserved).")
          },
          NoticeLevel::Info,
        );
      }
      Err(err) => push_notice(
        loc.t("Disconnect Failed", "断线失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_duplicate_selected = move || {
    let loc = cur_locale();
    let res = workspace.write().duplicate_selected_node();
    match res {
      Ok(dup_id) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        sync_peers_to_js(&workspace.read());
        focus_and_sync(&dup_id);
        push_notice(
          loc.t("Node Duplicated", "已复制节点"),
          if loc.is_zh() {
            format!("已复制生成节点「{dup_id}」（⌘Z 可撤销）。")
          } else {
            format!("Duplicated node as '{dup_id}' (⌘Z to undo).")
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => push_notice(
        loc.t("Duplicate Skipped", "未执行复制"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_connect_nodes =
    move |from_id: String, to_id: String, label: Option<String>, style: NewEdgeStyle| {
      let loc = cur_locale();
      let res = workspace
        .write()
        .add_edge_styled(&from_id, &to_id, label, style, None, None);
      match res {
        Ok(edge_id) => {
          connect_label.set(String::new());
          let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
          expanded_outline.set(next_expanded);
          sync_peers_to_js(&workspace.read());
          let sel = workspace.read().selected.clone();
          sync_selection_to_js(sel.as_ref());
          push_notice(
            loc.t("Connected", "连线已创建"),
            if loc.is_zh() {
              format!("已新建连线「{edge_id}」（{from_id} → {to_id}）。")
            } else {
              format!("Created edge '{edge_id}' ({from_id} → {to_id}).")
            },
            NoticeLevel::Success,
          );
        }
        Err(err) => push_notice(
          loc.t("Connect Failed", "连线失败"),
          err,
          NoticeLevel::Warning,
        ),
      }
    };

  let mut do_commit_class_cards = move |edge_key: String| {
    let loc = cur_locale();
    let fc = edge_from_card_draft();
    let tc = edge_to_card_draft();
    let res = workspace.write().set_class_relation_cardinalities(
      &edge_key,
      (!fc.trim().is_empty()).then_some(fc.as_str()),
      (!tc.trim().is_empty()).then_some(tc.as_str()),
    );
    match res {
      Ok(true) => {
        sync_peers_to_js(&workspace.read());
        push_notice(
          loc.t("Multiplicity Updated", "已更新多重性"),
          if loc.is_zh() {
            format!("已更新 {edge_key} 的两端多重性。")
          } else {
            format!("Updated multiplicity on {edge_key}.")
          },
          NoticeLevel::Info,
        );
      }
      Ok(false) => {}
      Err(err) => push_notice(
        loc.t("Update Failed", "更新失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_commit_state_action = move |edge_key: String| {
    let loc = cur_locale();
    let act = edge_state_action_draft();
    let res = workspace
      .write()
      .set_state_transition_action(&edge_key, (!act.trim().is_empty()).then_some(act.as_str()));
    match res {
      Ok(true) => {
        sync_peers_to_js(&workspace.read());
        push_notice(
          loc.t("Transition Updated", "已更新状态转移"),
          if loc.is_zh() {
            format!("已更新 {edge_key} 的转移动作。")
          } else {
            format!("Updated action on {edge_key}.")
          },
          NoticeLevel::Info,
        );
      }
      Ok(false) => {}
      Err(err) => push_notice(
        loc.t("Update Failed", "更新失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_commit_state_node_actions = move |node_id: String, kind: StateKind| {
    let entry = node_state_entry_draft();
    let exit = node_state_exit_draft();
    let res = workspace.write().set_state_node_semantics(
      &node_id,
      kind,
      (!entry.trim().is_empty()).then_some(entry.as_str()),
      (!exit.trim().is_empty()).then_some(exit.as_str()),
    );
    match res {
      Ok(true) => sync_peers_to_js(&workspace.read()),
      Ok(false) => {}
      Err(err) => push_notice(
        cur_locale().t("Update Failed", "更新失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_commit_mindmap_badge = move |node_id: String, side: Option<MindmapSide>| {
    let badge = node_mm_badge_draft();
    let res = workspace.write().set_mindmap_node_meta(
      &node_id,
      side,
      (!badge.trim().is_empty()).then_some(badge.as_str()),
    );
    match res {
      Ok(true) => sync_peers_to_js(&workspace.read()),
      Ok(false) => {}
      Err(err) => push_notice(
        cur_locale().t("Update Failed", "更新失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_align_selected = move |kind: NodeAlignKind| {
    let loc = cur_locale();
    let res = workspace.write().align_selected_nodes(kind);
    match res {
      Ok(true) => {
        sync_peers_to_js(&workspace.read());
        push_notice(
          i18n::align_label(loc, kind),
          loc
            .t("Aligned selected nodes cleanly.", "已对齐所选节点。")
            .to_owned(),
          NoticeLevel::Info,
        );
      }
      Ok(false) => {}
      Err(err) => push_notice(
        loc.t("Align Skipped", "未执行对齐"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_distribute_selected = move |axis: NodeDistributeAxis| {
    let loc = cur_locale();
    let res = workspace.write().distribute_selected_nodes(axis);
    match res {
      Ok(true) => {
        sync_peers_to_js(&workspace.read());
        push_notice(
          i18n::distribute_label(loc, axis),
          loc
            .t("Evenly distributed selected nodes.", "已等距分布所选节点。")
            .to_owned(),
          NoticeLevel::Info,
        );
      }
      Ok(false) => {}
      Err(err) => push_notice(
        loc.t("Distribute Skipped", "未执行分布"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_delete_multi_selected = move || {
    let loc = cur_locale();
    let ids = workspace.read().multi_selected_nodes.clone();
    let res = workspace.write().delete_multi_nodes(&ids);
    match res {
      Ok(count) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        sync_peers_to_js(&workspace.read());
        sync_selection_to_js(None);
        push_notice(
          loc.t("Deleted Nodes", "已批量删除节点"),
          if loc.is_zh() {
            format!("已删除 {count} 个选中节点（⌘Z 可撤销）。")
          } else {
            format!("Removed {count} selected node(s) (⌘Z to undo).")
          },
          NoticeLevel::Info,
        );
      }
      Err(err) => push_notice(
        loc.t("Delete Skipped", "未执行删除"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_select_all_nodes = move || {
    let loc = cur_locale();
    let count = workspace.write().select_all_nodes();
    let sel = workspace.read().selected.clone();
    sync_selection_to_js(sel.as_ref());
    if count > 0 {
      push_notice(
        loc.t("Selected All Nodes", "已全选节点"),
        if loc.is_zh() {
          format!("已选中全部 {count} 个可移动节点，拖动任意节点即可批量平移。")
        } else {
          format!("Selected {count} movable node(s). Drag any node to move together.")
        },
        NoticeLevel::Info,
      );
    }
  };

  let mut do_redo = move || {
    let loc = cur_locale();
    let res = workspace.write().redo();
    match res {
      Ok(Some(label)) => {
        sync_peers_to_js(&workspace.read());
        push_notice(loc.t("Redone", "已重做"), label, NoticeLevel::Info);
      }
      Ok(None) => {}
      Err(err) => push_notice(loc.t("Redo Failed", "重做失败"), err, NoticeLevel::Error),
    }
  };

  let mut apply_zoom_factor = move |factor: f64| {
    let (vw, vh) = *stage_size.peek();
    let next = workspace
      .read()
      .camera
      .zoom_around(vw * 0.5, vh * 0.5, factor);
    workspace.write().camera = next;
    sync_camera_to_js(next);
  };

  let mut apply_fit = move || {
    let (vw, vh) = *stage_size.peek();
    let (cw, ch) = {
      let ws = workspace.read();
      (f64::from(ws.rendered.width), f64::from(ws.rendered.height))
    };
    let next = ViewportCamera::fit_stage(cw, ch, vw, vh);
    workspace.write().camera = next;
    sync_camera_to_js(next);
  };

  let mut apply_zoom_100 = move || {
    let next = ViewportCamera::default();
    workspace.write().camera = next;
    sync_camera_to_js(next);
  };

  let mut do_reset_overrides = move || {
    let loc = cur_locale();
    let res = workspace.write().reset_all_overrides();
    match res {
      Ok(true) => {
        sync_peers_to_js(&workspace.read());
        push_notice(
          loc.t("Overrides Cleared", "已重置视觉覆写"),
          loc
            .t(
              "Reset all node/edge visual overrides.",
              "已清除全部节点与连线的视觉覆写。",
            )
            .to_owned(),
          NoticeLevel::Info,
        );
      }
      Ok(false) => push_notice(
        loc.t("No Overrides", "无视觉覆写"),
        loc
          .t(
            "Document already uses pure semantic layout.",
            "当前图表已处于纯语义自动布局状态。",
          )
          .to_owned(),
        NoticeLevel::Info,
      ),
      Err(err) => push_notice(loc.t("Reset Failed", "重置失败"), err, NoticeLevel::Error),
    }
  };

  let mut do_delete_entity = move |sel: EntitySelection| {
    let loc = cur_locale();
    let res = workspace.write().delete_entity(&sel);
    match res {
      Ok(outcome) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        sync_selection_to_js(None);
        sync_peers_to_js(&workspace.read());
        let desc = if loc.is_zh() {
          let suffix = if outcome.kind == EntityKind::Node && outcome.removed_edges > 0 {
            format!("及 {} 条关联连线", outcome.removed_edges)
          } else {
            String::new()
          };
          format!(
            "已删除{} {} {suffix}，按 ⌘Z 可撤销。",
            i18n::entity_kind_label(loc, outcome.kind),
            outcome.id
          )
        } else {
          let suffix = if outcome.kind == EntityKind::Node && outcome.removed_edges > 0 {
            format!(" and {} incident edge(s)", outcome.removed_edges)
          } else {
            String::new()
          };
          format!(
            "Removed {} {}{suffix}. Press ⌘Z to undo.",
            outcome.kind.label(),
            outcome.id
          )
        };
        push_notice(loc.t("Deleted", "已删除"), desc, NoticeLevel::Info);
      }
      Err(err) => push_notice(
        loc.t("Delete Blocked", "无法删除"),
        err,
        NoticeLevel::Warning,
      ),
    }
  };

  let mut do_commit_doc_title = move || {
    let loc = cur_locale();
    let draft = doc_title_draft();
    let res = workspace.write().set_doc_title(&draft);
    match res {
      Ok(true) => {
        sync_peers_to_js(&workspace.read());
        push_notice(
          loc.t("Title Updated", "标题已更新"),
          if loc.is_zh() {
            format!("已将图表标题修改为「{}」。", draft.trim())
          } else {
            format!("Updated diagram title to \"{}\".", draft.trim())
          },
          NoticeLevel::Success,
        );
      }
      Ok(false) => {}
      Err(err) => {
        let current = workspace.read().doc.meta.title.clone();
        doc_title_draft.set(current);
        push_notice(
          loc.t("Rename Rejected", "重命名被拒绝"),
          err,
          NoticeLevel::Warning,
        );
      }
    }
  };

  let mut do_commit_entity_rename = move || {
    let loc = cur_locale();
    let Some(sel) = workspace.read().selected.clone() else {
      return;
    };
    let Some(fields) = workspace.read().entity_text_fields(&sel) else {
      return;
    };
    let primary = entity_label_draft();
    let secondary_val = entity_subtitle_draft();
    let secondary_arg = fields.secondary_label_title.map(|_| secondary_val.as_str());
    let res = workspace
      .write()
      .rename_entity(&sel, &primary, secondary_arg);
    match res {
      Ok(true) => {
        sync_peers_to_js(&workspace.read());
        let desc = if loc.is_zh() {
          let label_preview = if primary.trim().is_empty() {
            "（已清空）".to_owned()
          } else {
            format!("「{}」", primary.trim())
          };
          format!(
            "已将{} {} 更新为 {label_preview}。",
            i18n::entity_kind_label(loc, sel.kind),
            sel.id
          )
        } else {
          let label_preview = if primary.trim().is_empty() {
            "(cleared)".to_owned()
          } else {
            format!("\"{}\"", primary.trim())
          };
          format!(
            "Updated {} {} to {label_preview}.",
            sel.kind.label(),
            sel.id
          )
        };
        push_notice(loc.t("Renamed", "已重命名"), desc, NoticeLevel::Success);
      }
      Ok(false) => {}
      Err(err) => {
        entity_label_draft.set(fields.primary);
        entity_subtitle_draft.set(fields.secondary.unwrap_or_default());
        push_notice(
          loc.t("Rename Rejected", "重命名被拒绝"),
          err,
          NoticeLevel::Warning,
        );
      }
    }
  };

  let mut do_copy_png = move || {
    let loc = cur_locale();
    let scale = export_scale();
    #[cfg(target_os = "macos")]
    {
      let res = workspace.write().render_clipboard_png(scale);
      match res {
        Ok(png) => match clipboard::copy_png_bytes(&png.bytes) {
          Ok((w, h)) => push_notice(
            loc.t("Copied PNG", "已拷贝 PNG"),
            if loc.is_zh() {
              format!("已拷贝 {w}×{h} PNG ({scale:.0}x) 图片至系统剪贴板。")
            } else {
              format!("Copied {w}×{h} PNG ({scale:.0}x) image to system clipboard.")
            },
            NoticeLevel::Success,
          ),
          Err(err) => push_notice(
            loc.t("Clipboard Error", "剪贴板异常"),
            err,
            NoticeLevel::Error,
          ),
        },
        Err(err) => push_notice(
          loc.t("PNG Copy Failed", "PNG 拷贝失败"),
          err,
          NoticeLevel::Error,
        ),
      }
    }
    #[cfg(not(target_os = "macos"))]
    {
      let res = workspace.write().render_clipboard_rgba(scale);
      match res {
        Ok(img) => match clipboard::copy_rgba_image(&img) {
          Ok(()) => push_notice(
            loc.t("Copied PNG", "已拷贝 PNG"),
            if loc.is_zh() {
              format!(
                "已拷贝 {}×{} PNG ({scale:.0}x) 图片至系统剪贴板。",
                img.width, img.height
              )
            } else {
              format!(
                "Copied {}×{} PNG ({scale:.0}x) image to system clipboard.",
                img.width, img.height
              )
            },
            NoticeLevel::Success,
          ),
          Err(err) => push_notice(
            loc.t("Clipboard Error", "剪贴板异常"),
            err,
            NoticeLevel::Error,
          ),
        },
        Err(err) => push_notice(
          loc.t("PNG Copy Failed", "PNG 拷贝失败"),
          err,
          NoticeLevel::Error,
        ),
      }
    }
  };

  let mut do_copy_svg = move || {
    let loc = cur_locale();
    let svg = workspace.read().clipboard_svg().to_owned();
    let kb = (svg.len() / 1024).max(1);
    match clipboard::copy_text(&svg) {
      Ok(()) => push_notice(
        loc.t("Copied SVG", "已拷贝 SVG"),
        if loc.is_zh() {
          format!("已拷贝纯标准 SVG ({kb} KB) 至系统剪贴板。")
        } else {
          format!("Copied pure standard SVG ({kb} KB) to system clipboard.")
        },
        NoticeLevel::Success,
      ),
      Err(err) => push_notice(
        loc.t("Clipboard Error", "剪贴板异常"),
        err,
        NoticeLevel::Error,
      ),
    }
  };

  let mut do_copy_ir = move || {
    let loc = cur_locale();
    let fmt_label = workspace.read().format.label();
    let res = workspace.read().clipboard_ir();
    match res {
      Ok(source) => match clipboard::copy_text(&source) {
        Ok(()) => push_notice(
          loc.t("Copied IR", "已拷贝 IR 源码"),
          if loc.is_zh() {
            format!("已拷贝规范 {fmt_label} 源码至系统剪贴板。")
          } else {
            format!("Copied canonical {fmt_label} source to system clipboard.")
          },
          NoticeLevel::Success,
        ),
        Err(err) => push_notice(
          loc.t("Clipboard Error", "剪贴板异常"),
          err,
          NoticeLevel::Error,
        ),
      },
      Err(err) => push_notice(
        loc.t("IR Copy Failed", "IR 拷贝失败"),
        err,
        NoticeLevel::Error,
      ),
    }
  };

  let do_export_single_as = move |format: SingleExportFormat| {
    let loc = cur_locale();
    let suggested = workspace.read().suggested_single_export_filename(format);
    let scale = export_scale();
    spawn(async move {
      let title = if loc.is_zh() {
        format!("导出 {} 为", format.label())
      } else {
        format!("Export {} As", format.label())
      };
      let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(title)
        .set_file_name(&suggested)
        .add_filter(
          i18n::single_export_filter_name(loc, format),
          &[format.extension()],
        );
      if let Some(dir) = workspace
        .peek()
        .file_path
        .as_deref()
        .and_then(|p| p.parent())
      {
        dialog = dialog.set_directory(dir);
      }
      if let Some(handle) = dialog.save_file().await {
        let mut target = handle.path().to_path_buf();
        if target.extension().is_none() {
          target.set_extension(format.extension());
        }
        let res = workspace.write().export_single_file(&target, format, scale);
        match res {
          Ok(art) => {
            let kb = (art.bytes / 1024).max(1);
            let display = art.path.display().to_string();
            last_exports.set(vec![art]);
            push_notice(
              loc.t("Exported File", "导出成功"),
              if loc.is_zh() {
                format!("已将 {} ({kb} KB) 写入 {display}。", format.label())
              } else {
                format!("Wrote {} ({kb} KB) to {display}.", format.label())
              },
              NoticeLevel::Success,
            );
          }
          Err(err) => push_notice(loc.t("Export Failed", "导出失败"), err, NoticeLevel::Error),
        }
      }
    });
  };

  let mut do_export_bundle = move || {
    let loc = cur_locale();
    let opts = ExportOptions {
      output_dir: PathBuf::from(export_dir()),
      svg: export_svg(),
      png: export_png(),
      pdf: export_pdf(),
      png_scale: export_scale(),
      themes: export_themes(),
    };
    let res = workspace.write().export_bundle(&opts);
    match res {
      Ok(artifacts) => {
        let total_kb: usize = artifacts.iter().map(|a| a.bytes).sum::<usize>() / 1024;
        let count = artifacts.len();
        last_exports.set(artifacts);
        push_notice(
          loc.t("Export Complete", "批量导出完成"),
          if loc.is_zh() {
            format!(
              "已写入 {count} 个文件（共 {total_kb} KB）至 {}。",
              opts.output_dir.display()
            )
          } else {
            format!(
              "Wrote {count} file(s) ({total_kb} KB) to {}.",
              opts.output_dir.display()
            )
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => push_notice(loc.t("Export Failed", "导出失败"), err, NoticeLevel::Error),
    }
  };

  let mut execute_command = move |action_id: String| {
    command_open.set(false);
    command_query.set(String::new());
    if let Some(kind_id) = action_id.strip_prefix("new:")
      && let Some(kind) = DiagramKind::parse(kind_id)
    {
      do_new_from_template(kind);
      return;
    }
    if let Some(recent_idx) = action_id.strip_prefix("recent:")
      && let Ok(idx) = recent_idx.parse::<usize>()
      && let Some(path) = recent_files.read().get(idx).cloned()
    {
      request_replace_action(PendingReplaceAction::OpenPath(path));
      return;
    }
    if let Some(sample_id) = action_id.strip_prefix("sample:")
      && let Some(sample) = BuiltInSample::from_id(sample_id)
    {
      request_replace_action(PendingReplaceAction::SwitchSample(sample));
      return;
    }
    if let Some(target_id) = action_id.strip_prefix("focus:") {
      focus_and_sync(target_id);
      right_collapsed.set(false);
      right_tab.set("inspector".to_owned());
      return;
    }
    match action_id.as_str() {
      "cmd:new-diagram" => request_replace_action(PendingReplaceAction::OpenNewDialog),
      "cmd:open-file" => request_replace_action(PendingReplaceAction::OpenFileDialog),
      "cmd:save-as" => do_save_as(),
      "cmd:import-mermaid" => request_replace_action(PendingReplaceAction::OpenMermaidDialog),
      "cmd:copy-png" => do_copy_png(),
      "cmd:copy-svg" => do_copy_svg(),
      "cmd:copy-ir" => do_copy_ir(),
      "cmd:export-svg-as" => do_export_single_as(SingleExportFormat::Svg),
      "cmd:export-png-as" => do_export_single_as(SingleExportFormat::Png),
      "cmd:export-pdf-as" => do_export_single_as(SingleExportFormat::Pdf),
      "cmd:export-dual" => {
        right_collapsed.set(false);
        right_tab.set("export".to_owned());
        do_export_bundle();
      }
      "cmd:export-all" => {
        export_themes.set(ExportThemeMode::All);
        right_collapsed.set(false);
        right_tab.set("export".to_owned());
        do_export_bundle();
      }
      "cmd:fit" => apply_fit(),
      "cmd:reload-disk" => do_reload_from_disk(),
      "cmd:toggle-left-panel" => do_toggle_left_panel(),
      "cmd:toggle-right-panel" => do_toggle_right_panel(),
      "cmd:toggle-zen-mode" => do_toggle_zen_mode(),
      "cmd:toggle-minimap" => minimap_open.set(!minimap_open()),
      "cmd:shortcuts" => shortcuts_open.set(true),
      "cmd:flow-hover" => set_flow_mode_pref(FlowPreviewMode::Hover),
      "cmd:flow-auto" => set_flow_mode_pref(FlowPreviewMode::Auto),
      "cmd:flow-all" => set_flow_mode_pref(FlowPreviewMode::All),
      "cmd:flow-marked" => set_flow_mode_pref(FlowPreviewMode::Marked),
      "cmd:flow-off" => set_flow_mode_pref(FlowPreviewMode::Off),
      "cmd:theme-light" => toggle_doc_theme(ThemePreset::EditorialLight),
      "cmd:theme-dark" => toggle_doc_theme(ThemePreset::EditorialDark),
      "cmd:theme-blueprint" => toggle_doc_theme(ThemePreset::Blueprint),
      "cmd:theme-academic" => toggle_doc_theme(ThemePreset::Academic),
      "cmd:theme-sketch" => toggle_doc_theme(ThemePreset::Sketch),
      "cmd:settings" | "cmd:editor-font" => open_settings_dialog(),
      "cmd:undo" => do_undo(),
      "cmd:redo" => do_redo(),
      "cmd:add-node" => do_add_node(),
      "cmd:duplicate-node" => do_duplicate_selected(),
      "cmd:connect-canvas" => {
        let sel_node = workspace
          .read()
          .selected
          .as_ref()
          .filter(|s| s.kind == EntityKind::Node)
          .map(|s| s.id.clone());
        if let Some(nid) = sel_node {
          do_start_connect_mode(nid);
        } else {
          let loc = cur_locale();
          push_notice(
            loc.t("Select a Node", "请先选中节点"),
            loc
              .t(
                "Select a source node first, then press C to connect on canvas.",
                "请先选中一个起始节点，再按 C 键在画布上连线。",
              )
              .to_owned(),
            NoticeLevel::Info,
          );
        }
      }
      "cmd:connect-node" => {
        right_collapsed.set(false);
        right_tab.set("inspector".to_owned());
        focus_connect_select();
      }
      "cmd:auto-layout" => do_auto_layout(),
      "cmd:delete-selected" => {
        if let Some(sel) = workspace.read().selected.clone() {
          do_delete_entity(sel);
        }
      }
      "cmd:prune-orphans" => do_prune_orphans(),
      "cmd:reset-overrides" => do_reset_overrides(),
      _ => {}
    }
  };

  let cmd_query_now = command_query();
  let matching_commands = rank_command_actions(all_commands, &cmd_query_now, 24);

  let stage_class = if show_grid() {
    "studio-canvas-stage has-grid"
  } else {
    "studio-canvas-stage"
  };

  // Native ContextMenu viewport anchor point (RFC 0085), mounted OUTSIDE workbench & transform!
  let ctx_snapshot = context_menu();
  let ctx_open = ctx_snapshot.is_some();
  let ctx_anchor_point = ctx_snapshot.as_ref().map(|c| (c.client_x, c.client_y));

  let window_title = i18n::window_title(locale, &display_name, is_dirty);
  let left_is_collapsed = left_collapsed();
  let right_is_collapsed = right_collapsed();
  let zen_active = left_is_collapsed && right_is_collapsed;
  let (eff_left_size, eff_center_size, eff_right_size) = compute_panel_layout(
    left_size(),
    right_size(),
    left_is_collapsed,
    right_is_collapsed,
  );
  let pending_replace_snapshot = pending_replace();
  let unsaved_guard_open = pending_replace_snapshot.is_some();
  let chrome_is_dark = cur_editor_prefs.appearance.is_dark(doc_preset);
  let active_chrome_theme = resolve_chrome_theme(cur_editor_prefs.appearance, doc_preset);
  let editor_prefs_style = cur_editor_prefs.css_var_style();
  let editor_prefs_root_css = cur_editor_prefs.root_css_rule_with_scheme(chrome_is_dark);
  let prefs_path_display = prefs_store_sig
    .peek()
    .as_ref()
    .or(default_preferences_store_path().as_ref())
    .map(|p| p.display().to_string())
    .unwrap_or_else(|| "preferences.json".to_owned());

  rsx! {
    document::Title { "{window_title}" }
    StaticStudioStyles {}
    style {
      "data-testid": "studio-editor-prefs-css",
      dangerous_inner_html: "{editor_prefs_root_css}",
    }

    ThemeController {
      theme: active_chrome_theme,
      storage_key: "specdraw-studio-theme".to_owned(),
      on_theme_change: move |_| {},
    }

    div {
      class: "studio-shell",
      lang: "{locale.html_lang()}",
      style: "{editor_prefs_style}",
      tabindex: "0",
      "data-studio-root": "true",
      "data-ui-locale": "{locale.html_lang()}",
      "data-ui-chrome": if chrome_is_dark { "dark" } else { "light" },
      ondragenter: move |event: DragEvent| {
        event.prevent_default();
        let next = file_drag_depth() + 1;
        file_drag_depth.set(next);
        file_drop_active.set(true);
      },
      ondragover: move |event: DragEvent| {
        event.prevent_default();
      },
      ondragleave: move |_event: DragEvent| {
        let next = file_drag_depth().saturating_sub(1);
        file_drag_depth.set(next);
        if next == 0 {
          file_drop_active.set(false);
        }
      },
      ondrop: move |event: DragEvent| {
        event.prevent_default();
        file_drag_depth.set(0);
        file_drop_active.set(false);
        let files = event.files();
        let Some(first) = files.first() else {
          return;
        };
        let path = first.path();
        if path.as_os_str().is_empty() {
          return;
        }
        match classify_dropped_file(&path) {
          DroppedFileKind::IrDocument => {
            request_replace_action(PendingReplaceAction::OpenPath(path));
          }
          DroppedFileKind::Mermaid => {
            request_replace_action(PendingReplaceAction::ImportMermaidPath(path));
          }
          DroppedFileKind::Unsupported => {
            let loc = cur_locale();
            push_notice(
              loc.t("Unsupported File", "不支持的文件类型"),
              if loc.is_zh() {
                format!(
                  "请拖入 .specdraw.yaml / .json 图表文件或 .mmd / .mermaid 文件（当前为 {}）。",
                  format_recent_label(&path)
                )
              } else {
                format!(
                  "Drop a .specdraw.yaml/.json diagram or a .mmd/.mermaid file (got {}).",
                  format_recent_label(&path)
                )
              },
              NoticeLevel::Warning,
            );
          }
        }
      },
      onkeydown: move |event: KeyboardEvent| {
        let mods = event.modifiers();
        if event.key() == Key::Escape {
          if let Some(eval) = viewport_channel.peek().as_ref() {
            let _ = eval.send(ViewportCommand::CancelConnectMode);
          }
          if pending_replace.read().is_some() {
            pending_replace.set(None);
          } else if settings_open() {
            settings_open.set(false);
          } else if shortcuts_open() {
            shortcuts_open.set(false);
          } else if context_menu.read().is_some() {
            ctx_opened_at.set(None);
            context_menu.set(None);
          } else if new_dialog_open() {
            new_dialog_open.set(false);
          } else if mermaid_open() {
            mermaid_open.set(false);
          } else if command_open() {
            command_open.set(false);
          } else if workspace.read().selected.is_some()
            || !workspace.read().multi_selected_nodes.is_empty()
          {
            workspace.write().set_single_selection(None);
            sync_selection_to_js(None);
          }
          return;
        }
        let overlays_open = pending_replace.read().is_some()
          || settings_open()
          || shortcuts_open()
          || context_menu.read().is_some()
          || new_dialog_open()
          || mermaid_open()
          || command_open();
        let accel = mods.meta() || mods.ctrl();
        if !accel {
          if !overlays_open {
            if matches!(event.key(), Key::Character(ref ch) if ch == "?") {
              event.prevent_default();
              shortcuts_open.set(true);
              return;
            }
            if matches!(event.key(), Key::Character(ref ch) if ch.eq_ignore_ascii_case("m")) {
              event.prevent_default();
              minimap_open.set(!minimap_open());
              return;
            }
            if matches!(event.key(), Key::Character(ref ch) if ch.eq_ignore_ascii_case("c"))
              && workspace.read().multi_selected_nodes.len() <= 1
            {
              let src_node = workspace
                .read()
                .selected
                .as_ref()
                .filter(|s| s.kind == EntityKind::Node)
                .map(|s| s.id.clone());
              if let Some(nid) = src_node {
                event.prevent_default();
                do_start_connect_mode(nid);
              }
              return;
            }
            if matches!(event.key(), Key::Delete | Key::Backspace) {
              if workspace.read().multi_selected_nodes.len() >= 2 {
                event.prevent_default();
                do_delete_multi_selected();
                return;
              }
              let target_sel = workspace.read().selected.clone();
              if let Some(sel) = target_sel
                && workspace.read().can_delete_entity(&sel)
              {
                event.prevent_default();
                do_delete_entity(sel);
              }
              return;
            }
            let step = if mods.shift() { 24.0 } else { 8.0 };
            let delta = match event.key() {
              Key::ArrowLeft => Some((-step, 0.0)),
              Key::ArrowRight => Some((step, 0.0)),
              Key::ArrowUp => Some((0.0, -step)),
              Key::ArrowDown => Some((0.0, step)),
              _ => None,
            };
            if let Some((dx, dy)) = delta {
              let multi_ids = workspace.read().multi_selected_nodes.clone();
              if multi_ids.len() >= 2 {
                event.prevent_default();
                if workspace
                  .write()
                  .commit_nodes_move(&multi_ids, dx, dy)
                  .unwrap_or(false)
                {
                  sync_peers_to_js(&workspace.read());
                }
                return;
              }
              let has_node = workspace
                .read()
                .selected
                .as_ref()
                .is_some_and(|s| s.kind == EntityKind::Node);
              if has_node {
                event.prevent_default();
                if workspace.write().nudge_selected_node(dx, dy).unwrap_or(false) {
                  sync_peers_to_js(&workspace.read());
                }
              }
            }
          }
          return;
        }
        match event.key() {
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("a") && !mods.shift() => {
            event.prevent_default();
            do_select_all_nodes();
          }
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("k") => {
            event.prevent_default();
            command_open.set(!command_open());
          }
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("n") && !mods.shift() => {
            event.prevent_default();
            request_replace_action(PendingReplaceAction::OpenNewDialog);
          }
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("m") && mods.shift() => {
            event.prevent_default();
            request_replace_action(PendingReplaceAction::OpenMermaidDialog);
          }
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("o") => {
            event.prevent_default();
            request_replace_action(PendingReplaceAction::OpenFileDialog);
          }
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("r") && !mods.shift() => {
            event.prevent_default();
            if workspace.read().file_path.is_some() {
              do_reload_from_disk();
            }
          }
          Key::Character(ref ch) if ch == "[" => {
            event.prevent_default();
            do_toggle_left_panel();
          }
          Key::Character(ref ch) if ch == "]" => {
            event.prevent_default();
            do_toggle_right_panel();
          }
          Key::Character(ref ch) if ch == "\\" => {
            event.prevent_default();
            do_toggle_zen_mode();
          }
          Key::Character(ref ch) if ch == "/" => {
            event.prevent_default();
            shortcuts_open.set(!shortcuts_open());
          }
          Key::Character(ref ch) if ch == "," => {
            event.prevent_default();
            settings_open.set(!settings_open());
          }
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("s") && mods.shift() => {
            event.prevent_default();
            do_save_as();
          }
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("s") => {
            event.prevent_default();
            do_save();
          }
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("c") && mods.shift() => {
            event.prevent_default();
            do_copy_png();
          }
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("c") && mods.alt() => {
            event.prevent_default();
            do_copy_svg();
          }
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("e") && mods.shift() => {
            event.prevent_default();
            do_export_bundle();
          }
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("z") && mods.shift() => {
            event.prevent_default();
            do_redo();
          }
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("z") => {
            event.prevent_default();
            do_undo();
          }
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("d") && !mods.shift() => {
            event.prevent_default();
            do_duplicate_selected();
          }
          Key::Character(ref ch) if ch.eq_ignore_ascii_case("y") => {
            event.prevent_default();
            do_redo();
          }
          Key::Character(ref ch) if ch == "0" => {
            event.prevent_default();
            apply_fit();
          }
          Key::Character(ref ch) if ch == "=" || ch == "+" => {
            event.prevent_default();
            apply_zoom_factor(1.2);
          }
          Key::Character(ref ch) if ch == "-" => {
            event.prevent_default();
            apply_zoom_factor(1.0 / 1.2);
          }
          _ => {}
        }
      },

      // Top application bar with dioxus-shadcn Menubar + live telemetry badges.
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
                  onclick: move |_| request_replace_action(PendingReplaceAction::OpenNewDialog),
                  {locale.t("New Diagram...", "新建图表…")}
                  MenubarShortcut { "⌘N" }
                }
                MenubarItem {
                  onclick: move |_| request_replace_action(PendingReplaceAction::OpenFileDialog),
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
                                request_replace_action(PendingReplaceAction::OpenPath(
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
                          push_notice(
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
                  onclick: move |_| do_save(),
                  {locale.t("Save", "保存")}
                  MenubarShortcut { "⌘S" }
                }
                MenubarItem {
                  onclick: move |_| do_save_as(),
                  {locale.t("Save As...", "另存为…")}
                  MenubarShortcut { "⇧⌘S" }
                }
                MenubarItem {
                  disabled: !has_file,
                  onclick: move |_| do_reload_from_disk(),
                  {locale.t("Reload from Disk", "从磁盘重载")}
                  MenubarShortcut { "⌘R" }
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| open_settings_dialog(),
                  {locale.t("Settings…", "设置…")}
                  MenubarShortcut { "⌘," }
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| request_replace_action(PendingReplaceAction::OpenMermaidDialog),
                  {locale.t("Import Mermaid...", "导入 Mermaid…")}
                  MenubarShortcut { "⇧⌘M" }
                }
                MenubarItem {
                  onclick: move |_| do_copy_png(),
                  {locale.t("Copy PNG Image", "拷贝 PNG 图片")}
                  MenubarShortcut { "⇧⌘C" }
                }
                MenubarItem {
                  onclick: move |_| do_copy_svg(),
                  {locale.t("Copy Pure SVG", "拷贝纯 SVG")}
                  MenubarShortcut { "⌥⌘C" }
                }
                MenubarItem {
                  onclick: move |_| do_copy_ir(),
                  {locale.t("Copy IR Source", "拷贝 IR 源码")}
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| do_export_single_as(SingleExportFormat::Svg),
                  {locale.t("Export SVG As...", "导出 SVG 为…")}
                }
                MenubarItem {
                  onclick: move |_| do_export_single_as(SingleExportFormat::Png),
                  {locale.t("Export PNG As...", "导出 PNG 为…")}
                }
                MenubarItem {
                  onclick: move |_| do_export_single_as(SingleExportFormat::Pdf),
                  {locale.t("Export PDF As...", "导出 PDF 为…")}
                }
                MenubarItem {
                  onclick: move |_| {
                    right_tab.set("export".to_owned());
                    do_export_bundle();
                  },
                  {locale.t("Export Bundle", "批量导出")}
                  MenubarShortcut { "⇧⌘E" }
                }
                MenubarSeparator {}
                for sample in BuiltInSample::ALL {
                  MenubarItem {
                    onclick: move |_| request_replace_action(PendingReplaceAction::SwitchSample(sample)),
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
                  onclick: move |_| do_undo(),
                  if let Some(lbl) = &undo_label {
                    {format!("{}{lbl}", locale.t("Undo: ", "撤销："))}
                  } else {
                    {locale.t("Undo", "撤销")}
                  }
                  MenubarShortcut { "⌘Z" }
                }
                MenubarItem {
                  disabled: !can_redo,
                  onclick: move |_| do_redo(),
                  if let Some(lbl) = &redo_label {
                    {format!("{}{lbl}", locale.t("Redo: ", "重做："))}
                  } else {
                    {locale.t("Redo", "重做")}
                  }
                  MenubarShortcut { "⇧⌘Z" }
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| do_add_node(),
                  {locale.t("Add Node", "添加节点")}
                }
                MenubarItem {
                  disabled: !is_node_selected,
                  onclick: move |_| do_duplicate_selected(),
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
                      do_start_connect_mode(id);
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
                  onclick: move |_| do_auto_layout(),
                  {locale.t("Auto-Layout Diagram", "自动重排图表")}
                }
                MenubarSeparator {}
                MenubarItem {
                  disabled: !can_delete_selected,
                  destructive: true,
                  onclick: move |_| {
                    if let Some(sel) = workspace.read().selected.clone() {
                      do_delete_entity(sel);
                    }
                  },
                  {locale.t("Delete Selected", "删除选中图元")}
                  MenubarShortcut { "⌫" }
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| do_prune_orphans(),
                  {locale.t("Prune Orphan Overrides", "清理孤立视觉覆写")}
                }
                MenubarItem {
                  destructive: true,
                  onclick: move |_| do_reset_overrides(),
                  {locale.t("Reset All Overrides", "重置全部视觉覆写")}
                }
              }
            }

            MenubarMenu {
              value: "view".to_owned(),
              MenubarTrigger { {locale.t("View", "视图")} }
              MenubarContent {
                MenubarItem {
                  onclick: move |_| apply_fit(),
                  {locale.t("Fit Canvas", "适配画布")}
                  MenubarShortcut { "⌘0" }
                }
                MenubarItem {
                  onclick: move |_| apply_zoom_100(),
                  {locale.t("Reset Zoom (100%)", "重置缩放 (100%)")}
                }
                MenubarItem {
                  onclick: move |_| command_open.set(true),
                  {locale.t("Command Palette", "命令面板")}
                  MenubarShortcut { "⌘K" }
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| do_toggle_left_panel(),
                  if left_is_collapsed {
                    {locale.t("Show Left Sidebar", "显示左侧栏")}
                  } else {
                    {locale.t("Hide Left Sidebar", "收起左侧栏")}
                  }
                  MenubarShortcut { "⌘[" }
                }
                MenubarItem {
                  onclick: move |_| do_toggle_right_panel(),
                  if right_is_collapsed {
                    {locale.t("Show Right Inspector", "显示右侧检查器")}
                  } else {
                    {locale.t("Hide Right Inspector", "收起右侧检查器")}
                  }
                  MenubarShortcut { "⌘]" }
                }
                MenubarItem {
                  onclick: move |_| do_toggle_zen_mode(),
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
                  onclick: move |_| set_show_grid_pref(!show_grid()),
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
                    onclick: move |_| set_flow_mode_pref(fm),
                    if flow_mode() == fm {
                      {format!("✓ {}", i18n::flow_mode_label(locale, fm))}
                    } else {
                      {i18n::flow_mode_label(locale, fm)}
                    }
                  }
                }
                MenubarSeparator {}
                MenubarItem {
                  onclick: move |_| right_tab.set("lint".to_owned()),
                  {locale.t("Focus Lint Diagnostics", "查看质检诊断")}
                }
                MenubarItem {
                  onclick: move |_| open_settings_dialog(),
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
                    onclick: move |_| toggle_doc_theme(preset),
                    "{i18n::theme_preset_label(locale, preset)}"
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
            onclick: move |_| do_toggle_left_panel(),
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
            onclick: move |_| do_toggle_right_panel(),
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
            onclick: move |_| request_replace_action(PendingReplaceAction::OpenNewDialog),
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
              "Import Mermaid flowchart, sequence, class, ER, or state diagram (⇧⌘M)",
              "导入 Mermaid 流程图、时序图、导图、类图、ER 图或状态机 (⇧⌘M)",
            ),
            "data-testid": "btn-import-mermaid",
            onclick: move |_| request_replace_action(PendingReplaceAction::OpenMermaidDialog),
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
            span { {locale.t("Import Mermaid", "导入 Mermaid")} }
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
              toggle_doc_theme(next);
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
            onclick: move |_| open_settings_dialog(),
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

      // Main 3-pane resizable workbench.
      main {
        class: "studio-body",
        ResizablePanelGroup {
          orientation: LayoutOrientation::Horizontal,
          "data-studio-workbench": "true",

          // Left Pane: Built-in samples + searchable Outline Tree / Source preview.
          ResizablePanel {
            size: eff_left_size,
            min_size: if left_is_collapsed { 0.0 } else { 14.0 },
            max_size: 36.0,
            collapsed: left_is_collapsed,
            "data-testid": "studio-left-panel",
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
                        request_replace_action(PendingReplaceAction::SwitchSample(sample));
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
                  onclick: move |_| request_replace_action(PendingReplaceAction::OpenFileDialog),
                  {locale.t("Open", "打开")}
                }
              }

              Tabs {
                value: Some(left_tab()),
                on_value_change: move |next: String| {
                  let to_source = next == "source";
                  left_tab.set(next);
                  if to_source && let Some(sel) = workspace.peek().selected.clone() {
                    scroll_ir_to_entity(&sel);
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
                          focus_and_sync(&sel.id);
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
                            sync_selection_to_js(Some(&sel));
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
                    let err_line = highlight::extract_error_line(parse_error.as_deref());
                    let selected_range = selected_entity.as_ref().and_then(|sel| {
                      highlight::locate_entity_line_range(&draft_text, format_enum, &sel.id, sel.kind)
                    });
                    let highlighted_html = highlight::highlight_ir_html(
                      &draft_text,
                      format_enum,
                      err_line,
                      selected_range,
                    );
                    let gutter_html =
                      highlight::gutter_html(&draft_text, err_line, selected_range);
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
                                onclick: move |_| do_switch_format(SourceFormat::Yaml),
                                "YAML"
                              }
                              ToolbarToggle {
                                pressed: format_enum == SourceFormat::Json,
                                "data-testid": "tb-format-json",
                                onclick: move |_| do_switch_format(SourceFormat::Json),
                                "JSON"
                              }
                            }
                            ToolbarSeparator {}
                            ToolbarGroup {
                              "aria-label": locale.t("Apply or revert source edits", "应用或还原源码改动"),
                              ToolbarButton {
                                "data-testid": "tb-ir-font-settings",
                                title: locale.t("Code Editor Font & Settings (⌘,)", "代码字体与设置 (⌘,)"),
                                onclick: move |_| open_settings_dialog(),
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
                                  set_auto_apply_pref(next);
                                  if next && *editor_draft.peek() != workspace.peek().raw_source {
                                    schedule_ir_auto_apply();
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
                                onclick: move |_| do_apply_editor(),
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
                                  schedule_ir_auto_apply();
                                }
                              },
                              onkeydown: move |e: KeyboardEvent| {
                                let mods = e.modifiers();
                                if (mods.meta() || mods.ctrl()) && e.key() == Key::Enter {
                                  e.prevent_default();
                                  e.stop_propagation();
                                  do_apply_editor();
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

          if !left_is_collapsed {
            ResizableHandle {
              orientation: LayoutOrientation::Horizontal,
              value: left_size(),
              min: 14.0,
              max: 36.0,
              step: 2.0,
              on_resize: move |delta| {
                let left_state = ResizablePanelState::new(left_size(), 14.0, 36.0);
                let center_max = if right_collapsed() { 86.0 } else { 75.0 };
                let center_state = ResizablePanelState::new(eff_center_size, 30.0, center_max);
                let (next_left, next_center) =
                  resizable_resize_pair(left_state, center_state, delta);
                left_size.set(next_left.size);
                center_size.set(next_center.size);
              },
            }
          }

          // Center Pane: Pure-SVG interactive stage.
          ResizablePanel {
            size: eff_center_size,
            min_size: 30.0,
            max_size: 100.0,
            "data-testid": "studio-center-panel",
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

              div {
                class: "studio-canvas-viewport",
                "data-studio-stage": "{stage_id}",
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
                        "data-testid": "tb-add-node",
                        title: locale.t("Append a semantic node to the current diagram", "向当前图表添加一个新节点"),
                        onclick: move |_| do_add_node(),
                        {locale.t("+ Node", "+ 节点")}
                      }
                      ToolbarButton {
                        disabled: !has_positional_overrides,
                        "data-testid": "tb-auto-layout",
                        title: locale.t(
                          "Clear pinned positions and re-run automatic layout (⌘Z to undo)",
                          "清空固定坐标并重新执行确定性自动布局 (⌘Z 可撤回)",
                        ),
                        onclick: move |_| do_auto_layout(),
                        {locale.t("Auto-Layout", "自动重排")}
                      }
                      ToolbarButton {
                        disabled: !can_undo,
                        "data-testid": "tb-undo",
                        onclick: move |_| do_undo(),
                        {locale.t("Undo", "撤销")}
                      }
                      ToolbarButton {
                        disabled: !can_redo,
                        "data-testid": "tb-redo",
                        onclick: move |_| do_redo(),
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
                        onclick: move |_| set_flow_mode_pref(flow_mode().next()),
                        "{i18n::flow_mode_label(locale, flow_mode())}"
                      }
                    }
                    ToolbarSeparator {}
                    ToolbarGroup {
                      "aria-label": locale.t("Zoom and fit", "缩放与适配"),
                      ToolbarButton {
                        "aria-label": locale.t("Zoom out", "缩小"),
                        "data-testid": "tb-zoom-out",
                        onclick: move |_| apply_zoom_factor(1.0 / 1.2),
                        "−"
                      }
                      ToolbarButton {
                        "aria-label": locale.t("Reset zoom to 100%", "重置缩放为 100%"),
                        "data-testid": "tb-zoom-reset",
                        onclick: move |_| apply_zoom_100(),
                        span { class: "studio-zoom-readout", "{zoom_pct}%" }
                      }
                      ToolbarButton {
                        "aria-label": locale.t("Zoom in", "放大"),
                        "data-testid": "tb-zoom-in",
                        onclick: move |_| apply_zoom_factor(1.2),
                        "+"
                      }
                      ToolbarButton {
                        "data-testid": "tb-fit",
                        onclick: move |_| apply_fit(),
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

          if !right_is_collapsed {
            ResizableHandle {
              orientation: LayoutOrientation::Horizontal,
              value: eff_center_size,
              min: 30.0,
              max: if left_is_collapsed { 84.0 } else { 75.0 },
              step: 2.0,
              on_resize: move |delta| {
                let center_max = if left_collapsed() { 84.0 } else { 75.0 };
                let center_state = ResizablePanelState::new(eff_center_size, 30.0, center_max);
                let right_state = ResizablePanelState::new(right_size(), 16.0, 40.0);
                let (next_center, next_right) =
                  resizable_resize_pair(center_state, right_state, delta);
                center_size.set(next_center.size);
                right_size.set(next_right.size);
              },
            }
          }

          // Right Pane: Inspector / Lint Diagnostics / Theme / Export.
          ResizablePanel {
            size: eff_right_size,
            min_size: if right_is_collapsed { 0.0 } else { 16.0 },
            max_size: 40.0,
            collapsed: right_is_collapsed,
            "data-testid": "studio-right-panel",
            div {
              class: "studio-pane",
              Tabs {
                value: Some(right_tab()),
                on_value_change: move |next| right_tab.set(next),
                variant: TabsVariant::Underline,
                class: "flex flex-1 min-h-0 flex-col",

                TabsList {
                  class: "studio-tabs-bar px-3 pt-1",
                  TabsTrigger { value: "inspector".to_owned(), {locale.t("Inspector", "检查器")} }
                  TabsTrigger {
                    value: "lint".to_owned(),
                    "{i18n::lint_tab_label(locale, error_count + warning_count)}"
                  }
                  TabsTrigger { value: "theme".to_owned(), {locale.t("Theme", "主题")} }
                  TabsTrigger { value: "export".to_owned(), {locale.t("Export", "导出")} }
                }

                // Tab 1: Property & Override Inspector.
                TabsContent {
                  value: "inspector".to_owned(),
                  class: "studio-pane-body mt-0",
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
                          onclick: move |_| do_commit_doc_title(),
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
                        onblur: move |_| do_commit_doc_title(),
                        onkeydown: move |e: KeyboardEvent| {
                          if e.key() == Key::Enter && !ime_composing() {
                            e.prevent_default();
                            e.stop_propagation();
                            do_commit_doc_title();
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
                                    sync_peers_to_js(&workspace.read());
                                  }
                                },
                                "{dir.short_label()}"
                              }
                            }
                          }
                        }
                      },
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
                                    sync_peers_to_js(&workspace.read());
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
                                sync_peers_to_js(&workspace.read());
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
                            onclick: move |_| do_convert_flowchart_to_arch(),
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
                                  sync_selection_to_js(None);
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
                                onclick: move |_| do_align_selected(NodeAlignKind::Left),
                                {locale.t("Left", "左对齐")}
                              }
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                "data-testid": "align-center",
                                onclick: move |_| do_align_selected(NodeAlignKind::CenterX),
                                {locale.t("Center", "水平中")}
                              }
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                "data-testid": "align-right",
                                onclick: move |_| do_align_selected(NodeAlignKind::Right),
                                {locale.t("Right", "右对齐")}
                              }
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                disabled: is_seq,
                                "data-testid": "align-top",
                                onclick: move |_| do_align_selected(NodeAlignKind::Top),
                                {locale.t("Top", "顶对齐")}
                              }
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                disabled: is_seq,
                                "data-testid": "align-middle",
                                onclick: move |_| do_align_selected(NodeAlignKind::MiddleY),
                                {locale.t("Middle", "垂直中")}
                              }
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                disabled: is_seq,
                                "data-testid": "align-bottom",
                                onclick: move |_| do_align_selected(NodeAlignKind::Bottom),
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
                                  do_distribute_selected(NodeDistributeAxis::Horizontal);
                                },
                                {locale.t("Distribute H", "水平等距")}
                              }
                              Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Xs,
                                disabled: !can_distribute || is_seq,
                                "data-testid": "distribute-v",
                                onclick: move |_| {
                                  do_distribute_selected(NodeDistributeAxis::Vertical);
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
                                    sync_peers_to_js(&workspace.read());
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
                                          sync_peers_to_js(&workspace.read());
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
                                    sync_peers_to_js(&workspace.read());
                                    push_notice(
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
                                onclick: move |_| do_delete_multi_selected(),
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
                                        onclick: move |_| do_commit_entity_rename(),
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
                                    onblur: move |_| do_commit_entity_rename(),
                                    onkeydown: move |e: KeyboardEvent| {
                                      if e.key() == Key::Enter && !ime_composing() {
                                        e.prevent_default();
                                        e.stop_propagation();
                                        do_commit_entity_rename();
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
                                          onblur: move |_| do_commit_entity_rename(),
                                          onkeydown: move |e: KeyboardEvent| {
                                            if e.key() == Key::Enter && !ime_composing() {
                                              e.prevent_default();
                                              e.stop_propagation();
                                              do_commit_entity_rename();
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
                                      NodeSemantics::Flowchart { shape } => {
                                        let id_sh = sel_id.clone();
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
                                                sync_peers_to_js(&workspace.read());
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
                                        }
                                      }
                                      NodeSemantics::Arch { shape, featured, dashed } => {
                                        let id_sh = sel_id.clone();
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
                                                sync_peers_to_js(&workspace.read());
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
                                                  sync_peers_to_js(&workspace.read());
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
                                                  sync_peers_to_js(&workspace.read());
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
                                                sync_peers_to_js(&workspace.read());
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
                                                  sync_peers_to_js(&workspace.read());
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
                                                  onblur: move |_| do_commit_state_node_actions(id_en_blur.clone(), kind),
                                                  onkeydown: move |e: KeyboardEvent| {
                                                    if e.key() == Key::Enter && !ime_composing() {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      do_commit_state_node_actions(id_en_enter.clone(), kind);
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
                                                  onblur: move |_| do_commit_state_node_actions(id_ex_blur.clone(), kind),
                                                  onkeydown: move |e: KeyboardEvent| {
                                                    if e.key() == Key::Enter && !ime_composing() {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      do_commit_state_node_actions(id_ex_enter.clone(), kind);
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
                                                            sync_peers_to_js(&workspace.read());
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
                                              onblur: move |_| do_commit_mindmap_badge(id_b_blur.clone(), side),
                                              onkeydown: move |e: KeyboardEvent| {
                                                if e.key() == Key::Enter && !ime_composing() {
                                                  e.prevent_default();
                                                  e.stop_propagation();
                                                  do_commit_mindmap_badge(id_b_enter.clone(), side);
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
                                                sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                        sync_peers_to_js(&workspace.read());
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
                                                    sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                        sync_peers_to_js(&workspace.read());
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
                                                    sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                        sync_peers_to_js(&workspace.read());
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
                                                    sync_peers_to_js(&workspace.read());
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
                                          sync_peers_to_js(&workspace.read());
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
                                          sync_peers_to_js(&workspace.read());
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
                                          sync_peers_to_js(&workspace.read());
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
                                          sync_peers_to_js(&workspace.read());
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
                                        sync_peers_to_js(&workspace.read());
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
                                        sync_peers_to_js(&workspace.read());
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
                                          sync_peers_to_js(&workspace.read());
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
                                              sync_peers_to_js(&workspace.read());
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
                                                  sync_peers_to_js(&workspace.read());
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
                                    onclick: move |_| focus_and_sync(&sel_id_focus),
                                    {locale.t("Focus", "聚焦")}
                                  }
                                  Button {
                                    variant: ButtonVariant::Ghost,
                                    size: ButtonSize::Xs,
                                    onclick: move |_| {
                                      if workspace.write().reset_node_override(&id_rst).unwrap_or(false) {
                                        sync_peers_to_js(&workspace.read());
                                        push_notice(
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
                                                do_connect_nodes(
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
                                        onclick: move |_| do_duplicate_selected(),
                                        {locale.t("Duplicate ⌘D", "复制 ⌘D")}
                                      }
                                      Button {
                                        variant: ButtonVariant::Outline,
                                        size: ButtonSize::Xs,
                                        "data-testid": "inspector-add-node-btn",
                                        onclick: move |_| do_add_node(),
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
                                                  onclick: move |_| do_disconnect_node_edges(disc_node_id.clone()),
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
                                                          sync_selection_to_js(Some(&next_sel));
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
                                                          onclick: move |_| do_reverse_edge(ek_rev.clone()),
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
                                                          do_delete_entity(EntitySelection {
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
                                        onclick: move |_| do_delete_entity(del_sel.clone()),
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
                                                    sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                            sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                            sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                  onblur: move |_| do_commit_class_cards(id_fc_blur.clone()),
                                                  onkeydown: move |e: KeyboardEvent| {
                                                    if e.key() == Key::Enter && !ime_composing() {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      do_commit_class_cards(id_fc_enter.clone());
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
                                                  onblur: move |_| do_commit_class_cards(id_tc_blur.clone()),
                                                  onkeydown: move |e: KeyboardEvent| {
                                                    if e.key() == Key::Enter && !ime_composing() {
                                                      e.prevent_default();
                                                      e.stop_propagation();
                                                      do_commit_class_cards(id_tc_enter.clone());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                    sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                    sync_peers_to_js(&workspace.read());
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
                                                    sync_peers_to_js(&workspace.read());
                                                  }
                                                },
                                              }
                                            }
                                          }
                                        }
                                      }
                                      EdgeSemantics::Flowchart { kind, bidirectional } => {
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                    sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                                    sync_peers_to_js(&workspace.read());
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
                                                        sync_peers_to_js(&workspace.read());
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
                                                    sync_peers_to_js(&workspace.read());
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
                                                          sync_peers_to_js(&workspace.read());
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
                                              onblur: move |_| do_commit_state_action(id_act_blur.clone()),
                                              onkeydown: move |e: KeyboardEvent| {
                                                if e.key() == Key::Enter && !ime_composing() {
                                                  e.prevent_default();
                                                  e.stop_propagation();
                                                  do_commit_state_action(id_act_enter.clone());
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
                                      EdgeSemantics::Mindmap { kind } => {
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
                                                          sync_peers_to_js(&workspace.read());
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
                                            sync_peers_to_js(&workspace.read());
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
                                              sync_peers_to_js(&workspace.read());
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
                                                  sync_peers_to_js(&workspace.read());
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
                                            sync_peers_to_js(&workspace.read());
                                          }
                                        },
                                        on_value_commit: move |val: String| {
                                          let hex_arg = (!val.trim().is_empty()).then_some(val.as_str());
                                          if workspace.write().commit_edge_color(&id_color_commit, hex_arg).is_ok() {
                                            sync_peers_to_js(&workspace.read());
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
                                                  sync_peers_to_js(&workspace.read());
                                                  push_notice(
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
                                        onclick: move |_| do_insert_node_on_edge(id_insert.clone(), None),
                                        {locale.t("+ Insert Node", "+ 插入节点")}
                                      }
                                      Button {
                                        variant: ButtonVariant::Outline,
                                        size: ButtonSize::Xs,
                                        "data-testid": "btn-reverse-edge",
                                        onclick: move |_| do_reverse_edge(id_rev.clone()),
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
                                    onclick: move |_| focus_and_sync(&sel_id_focus),
                                    {locale.t("Focus", "聚焦")}
                                  }
                                  Button {
                                    variant: ButtonVariant::Ghost,
                                    size: ButtonSize::Xs,
                                    onclick: move |_| {
                                      if workspace.write().reset_edge_override(&id_rst).unwrap_or(false) {
                                        sync_peers_to_js(&workspace.read());
                                        push_notice(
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
                                        onclick: move |_| do_delete_entity(del_sel.clone()),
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

                // Tab 2: Deterministic 8-Gate Lint Diagnostics with click-to-focus.
                TabsContent {
                  value: "lint".to_owned(),
                  class: "studio-pane-body mt-0",
                  div {
                    class: "studio-pane-stack",
                    if has_orphan_warnings {
                      Button {
                        variant: ButtonVariant::Outline,
                        size: ButtonSize::Xs,
                        onclick: move |_| do_prune_orphans(),
                        {locale.t("Prune Orphan Overrides", "清理孤立视觉覆写")}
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
                          let loc_diag = i18n::localize_diagnostic(locale, diag);
                          let sug_segments: Vec<(bool, String)> =
                            split_inline_code_segments(&loc_diag.suggestion)
                              .into_iter()
                              .map(|(is_code, s)| (is_code, s.to_owned()))
                              .collect();
                          let is_aspect_warning =
                            diag.code == DiagnosticCode::AspectRatioOutOfRange;
                          let quick_dir = if is_aspect_warning
                            && matches!(diagram_layout_cfg, DiagramLayoutConfig::Direction(_))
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
                                  if !loc_diag.title.is_empty() {
                                    span { class: "text-xs font-semibold truncate", "{loc_diag.title}" }
                                  }
                                }
                                if let Some(target) = target_opt {
                                  button {
                                    r#type: "button",
                                    class: "studio-lint-focus-btn",
                                    "data-testid": "btn-lint-focus-target",
                                    onclick: move |_| focus_and_sync(&target),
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
                                          sync_camera_to_js(next_cam);
                                          sync_peers_to_js(&workspace.read());
                                          push_notice(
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
                                      onclick: move |_| do_convert_flowchart_to_arch(),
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

                // Tab 3: Theme Preset & Whitelisted Token Inspector.
                TabsContent {
                  value: "theme".to_owned(),
                  class: "studio-pane-body mt-0",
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
                              onclick: move |_| toggle_doc_theme(preset),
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
                            push_notice(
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
                      onclick: move |_| open_settings_dialog(),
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

                // Tab 4: Clipboard, Single-File & Multi-Theme SVG / PNG / PDF Export.
                TabsContent {
                  value: "export".to_owned(),
                  class: "studio-pane-body mt-0",
                  div {
                    class: "studio-pane-stack",
                  div {
                    class: "studio-section",
                    div { class: "studio-section-title", {locale.t("Quick Clipboard", "快捷剪贴板")} }
                    div {
                      class: "studio-action-grid-3",
                      Button {
                        variant: ButtonVariant::Primary,
                        size: ButtonSize::Xs,
                        "data-testid": "btn-copy-png",
                        onclick: move |_| do_copy_png(),
                        {locale.t("Copy PNG", "拷贝 PNG")}
                      }
                      Button {
                        variant: ButtonVariant::Outline,
                        size: ButtonSize::Xs,
                        "data-testid": "btn-copy-svg",
                        onclick: move |_| do_copy_svg(),
                        {locale.t("Copy SVG", "拷贝 SVG")}
                      }
                      Button {
                        variant: ButtonVariant::Outline,
                        size: ButtonSize::Xs,
                        "data-testid": "btn-copy-ir",
                        onclick: move |_| do_copy_ir(),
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
                      class: "studio-action-grid-3",
                      Button {
                        variant: ButtonVariant::Outline,
                        size: ButtonSize::Xs,
                        "data-testid": "btn-save-svg",
                        onclick: move |_| do_export_single_as(SingleExportFormat::Svg),
                        "SVG…"
                      }
                      Button {
                        variant: ButtonVariant::Outline,
                        size: ButtonSize::Xs,
                        "data-testid": "btn-save-png",
                        onclick: move |_| do_export_single_as(SingleExportFormat::Png),
                        "PNG…"
                      }
                      Button {
                        variant: ButtonVariant::Outline,
                        size: ButtonSize::Xs,
                        "data-testid": "btn-save-pdf",
                        onclick: move |_| do_export_single_as(SingleExportFormat::Pdf),
                        "PDF…"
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
                        onclick: move |_| do_pick_export_dir(),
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
                          set_export_themes_pref(ExportThemeMode::parse(&v));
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
                      label { class: "studio-kv-label", {locale.t("PNG Scale", "PNG 倍率")} }
                      NativeSelect {
                        size: NativeSelectSize::Sm,
                        "aria-label": locale.t("Export PNG scale", "PNG 导出倍率"),
                        on_value_change: move |v: String| {
                          if let Ok(parsed) = v.parse::<u8>() {
                            set_export_scale_pref(parsed);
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
                      onclick: move |_| do_export_bundle(),
                      "{i18n::export_button_label(locale, export_themes(), doc_preset)}"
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
            }
          }
        }
      }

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
        }
        div {
          class: "studio-statusbar-group",
          span { {locale.t("Pure SVG · Zero foreignObject", "纯标准 SVG · 零 foreignObject")} }
          span { "{canvas_w}×{canvas_h}px" }
        }
      }
    }

    // =========================================================================
    // Overlays strictly mounted OUTSIDE ResizablePanelGroup (`overflow-hidden`)
    // and OUTSIDE the CSS Transform canvas container!
    // =========================================================================

    // 1. Viewport-anchored 5-context compact ContextMenu (RFC 0085 `anchor_point` + `..attributes`),
    //    strictly <= 12 items per context with scrollable overflow and secondary right-click race guard (FB-diagram-008).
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
                  do_align_selected(NodeAlignKind::Left);
                },
                "{i18n::align_label(locale, NodeAlignKind::Left)}"
              }
              ContextMenuItem {
                "data-testid": "ctx-align-center",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  do_align_selected(NodeAlignKind::CenterX);
                },
                "{i18n::align_label(locale, NodeAlignKind::CenterX)}"
              }
              ContextMenuItem {
                disabled: is_seq,
                "data-testid": "ctx-align-top",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  do_align_selected(NodeAlignKind::Top);
                },
                "{i18n::align_label(locale, NodeAlignKind::Top)}"
              }
              ContextMenuItem {
                disabled: is_seq,
                "data-testid": "ctx-align-middle",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  do_align_selected(NodeAlignKind::MiddleY);
                },
                "{i18n::align_label(locale, NodeAlignKind::MiddleY)}"
              }
              ContextMenuItem {
                disabled: !can_dist,
                "data-testid": "ctx-dist-h",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  do_distribute_selected(NodeDistributeAxis::Horizontal);
                },
                "{i18n::distribute_label(locale, NodeDistributeAxis::Horizontal)}"
              }
              ContextMenuItem {
                disabled: !can_dist || is_seq,
                "data-testid": "ctx-dist-v",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  do_distribute_selected(NodeDistributeAxis::Vertical);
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
                  do_auto_layout();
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
                    sync_peers_to_js(&workspace.read());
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
                  do_delete_multi_selected();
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
                      do_start_connect_mode(id_conn.clone());
                    },
                    {locale.t("Connect from Here… (C)", "从此处开始连线… (C)")}
                  }
                  ContextMenuItem {
                    "data-testid": "ctx-add-connected",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      do_add_connected_node(id_add_conn.clone());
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
                        do_disconnect_node_edges(id_disc_all.clone());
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
                      do_duplicate_selected();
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
                          sync_peers_to_js(&workspace.read());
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
                      focus_and_sync(&id_focus);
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
                      scroll_ir_to_entity(&sel_ir);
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
                        sync_peers_to_js(&workspace.read());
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
                        do_delete_entity(sel_del.clone());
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
                                        sync_peers_to_js(&workspace.read());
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
                                          sync_peers_to_js(&workspace.read());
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
                                    sync_peers_to_js(&workspace.read());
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
                                        sync_peers_to_js(&workspace.read());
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
                                        sync_peers_to_js(&workspace.read());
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
                      do_insert_node_on_edge(id_insert.clone(), click_svg_pos);
                    },
                    {locale.t("Insert Node on Edge", "在线上插入节点")}
                  }
                  ContextMenuItem {
                    "data-testid": "ctx-reverse-edge",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      do_reverse_edge(id_rev.clone());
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
                        sync_peers_to_js(&workspace.read());
                        let loc = cur_locale();
                        push_notice(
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
                          sync_peers_to_js(&workspace.read());
                          let loc = cur_locale();
                          push_notice(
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
                      scroll_ir_to_entity(&sel_ir);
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
                        do_delete_entity(sel_del.clone());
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
                      do_add_node_at(ctx_svg_x, ctx_svg_y, None);
                    },
                    {locale.t("Add Node Here", "在此处添加节点")}
                  }
                  ContextMenuItem {
                    "data-testid": "ctx-focus",
                    onclick: move |_| {
                      ctx_opened_at.set(None);
                      context_menu.set(None);
                      focus_and_sync(&id_focus);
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
                      scroll_ir_to_entity(&sel_ir);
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
                  do_add_node_at(ctx_svg_x, ctx_svg_y, None);
                },
                {locale.t("Add Node Here", "在此处添加节点")}
              }
              if doc_kind_enum == DiagramKind::Flowchart {
                ContextMenuItem {
                  "data-testid": "ctx-add-decision",
                  onclick: move |_| {
                    ctx_opened_at.set(None);
                    context_menu.set(None);
                    do_add_node_at(ctx_svg_x, ctx_svg_y, Some(FlowShape::Decision));
                  },
                  {locale.t("Add Decision Here", "在此处添加条件分支")}
                }
                ContextMenuItem {
                  "data-testid": "ctx-add-database",
                  onclick: move |_| {
                    ctx_opened_at.set(None);
                    context_menu.set(None);
                    do_add_node_at(ctx_svg_x, ctx_svg_y, Some(FlowShape::Database));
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
                  do_auto_layout();
                },
                {locale.t("Auto-Layout Diagram", "自动重排图表")}
              }
              ContextMenuItem {
                "data-testid": "ctx-select-all",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  do_select_all_nodes();
                },
                {locale.t("Select All Nodes (⌘A)", "全选节点 (⌘A)")}
              }
              ContextMenuItem {
                "data-testid": "ctx-fit",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  apply_fit();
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
                  do_undo();
                },
                {locale.t("Undo (⌘Z)", "撤销 (⌘Z)")}
              }
              ContextMenuItem {
                disabled: !can_redo,
                "data-testid": "ctx-redo",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  do_redo();
                },
                {locale.t("Redo (⇧⌘Z)", "重做 (⇧⌘Z)")}
              }
              ContextMenuSeparator {}
              ContextMenuItem {
                "data-testid": "ctx-copy-png",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  do_copy_png();
                },
                {locale.t("Copy PNG Image", "拷贝 PNG 图片")}
              }
              ContextMenuItem {
                "data-testid": "ctx-copy-svg",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  do_copy_svg();
                },
                {locale.t("Copy Pure SVG", "拷贝纯 SVG")}
              }
              ContextMenuItem {
                "data-testid": "ctx-export",
                onclick: move |_| {
                  ctx_opened_at.set(None);
                  context_menu.set(None);
                  right_tab.set("export".to_owned());
                  do_export_bundle();
                },
                {locale.t("Export Dual-Theme Bundle", "导出双主题资源包")}
              }
            }
          }
        }
      }
    }

    // 2. Command Palette Dialog (mounted outside workbench & Transform container).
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
          on_select: move |action_id: String| execute_command(action_id),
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

    // 3. Mermaid Import Dialog (mounted outside workbench & Transform container).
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
            class: "flex items-center justify-between gap-2",
            DialogTitle {
              class: "text-sm font-semibold whitespace-nowrap shrink-0",
              {locale.t("Import from Mermaid", "导入 Mermaid 代码")}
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
          DialogDescription {
            class: "text-xs text-muted-foreground",
            {locale.t(
              "Paste Mermaid flowchart/graph, sequenceDiagram, mindmap, classDiagram, erDiagram, or stateDiagram-v2 to convert into canonical IR v0.1 and run all 8 geometric lint gates.",
              "粘贴 Mermaid 流程图、时序图、思维导图、类图、ER 图或状态机代码，自动转译为规范 IR v0.1 并执行 8 项几何质检门禁。",
            )}
          }
          {
            let mmd_draft = mermaid_draft();
            let mmd_err = mermaid_error();
            let mmd_err_line = highlight::extract_error_line(mmd_err.as_deref());
            let mmd_highlighted_html = highlight::highlight_mermaid_html(&mmd_draft, mmd_err_line);
            let mmd_gutter_html = highlight::gutter_html(&mmd_draft, mmd_err_line, None);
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
                    "aria-label": locale.t("Mermaid diagram source", "Mermaid 图表源码"),
                    placeholder: locale.t(
                      "Paste Mermaid source here (e.g. flowchart TB, sequenceDiagram, mindmap, classDiagram, erDiagram, stateDiagram-v2)...",
                      "在此粘贴 Mermaid 源码（支持 flowchart、sequenceDiagram、mindmap、classDiagram、erDiagram、stateDiagram-v2）…",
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
                        do_import_mermaid();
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
                  on_checked_change: set_mermaid_enhance_pref,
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
                onclick: move |_| do_import_mermaid(),
                {locale.t("Convert & Render ⌘↵", "转换并渲染 ⌘↵")}
              }
            }
          }
        }
      }
    }

    // 4. New Diagram Template Picker Dialog (mounted outside workbench & Transform container).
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
              {locale.t("7 zero-lint templates", "7 套零告警起步模板")}
            }
          }
          DialogDescription {
            class: "text-xs text-muted-foreground",
            {locale.t(
              "Start from a clean canonical IR v0.1 starter template. Your active theme and format are preserved, and ⌘Z restores the previous diagram.",
              "从干净的规范 IR v0.1 模板开始创作，自动保留当前主题与格式，按 ⌘Z 可一键恢复之前的图表。",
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
                onclick: move |_| do_new_from_template(kind),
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

    // 5. Unsaved-Changes Confirmation Guard AlertDialog (mounted outside workbench & Transform container).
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
            onclick: move |_| pending_replace.set(None),
            {locale.t("Cancel", "取消")}
          }
          AlertDialogAction {
            variant: AlertDialogActionVariant::Destructive,
            onclick: move |_| {
              let action = pending_replace.write().take();
              if let Some(act) = action {
                execute_replace_action(act);
              }
            },
            {locale.t("Discard & Continue", "不保存并继续")}
          }
          AlertDialogAction {
            variant: AlertDialogActionVariant::Default,
            onclick: move |_| {
              let action = pending_replace.write().take();
              if let Some(act) = action {
                do_save_then_replace(act);
              }
            },
            {locale.t("Save & Continue", "保存并继续")}
          }
        }
      }
    }

    // 6. Keyboard Shortcuts Cheat-Sheet Dialog (mounted outside workbench & Transform container).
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
                  Kbd { size: KbdSize::Sm, "⌘+" }
                  Kbd { size: KbdSize::Sm, "⌘−" }
                }
              }
              div {
                class: "studio-shortcut-row",
                span { {locale.t("Pan canvas", "平移画布")} }
                span { class: "studio-shortcut-keys", Kbd { size: KbdSize::Sm, {locale.t("Space + Drag", "空格 + 拖拽")} } }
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

    // 7. Studio Settings Dialog (mounted outside workbench & Transform container, zero blur).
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
                      apply_editor_prefs(next);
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
                        apply_editor_prefs(next);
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
                    apply_editor_prefs(next);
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
                      apply_editor_prefs(next);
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
                      apply_editor_prefs(next);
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
                      apply_editor_prefs(next);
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
                      apply_editor_prefs(next);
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
                  on_checked_change: set_auto_apply_pref,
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
                  on_checked_change: set_show_grid_pref,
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
                      set_flow_mode_pref(FlowPreviewMode::parse(&v));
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
                  on_checked_change: set_mermaid_enhance_pref,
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
                        set_export_scale_pref(parsed);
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
                      set_export_themes_pref(ExportThemeMode::parse(&v));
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
                    push_notice(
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
                    apply_editor_prefs(defaults.clone());
                    show_grid.set(defaults.show_grid);
                    flow_mode.set(defaults.default_flow_mode);
                    auto_apply.set(defaults.auto_apply_ir);
                    mermaid_enhance.set(defaults.mermaid_auto_enhance);
                    export_scale.set(f32::from(defaults.default_png_scale));
                    export_themes.set(defaults.default_export_themes);
                    push_notice(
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

    // 8. Window File-Drop Indicator Overlay (strictly outside Transform container, zero backdrop-filter).
    if file_drop_active() {
      div {
        class: "studio-drop-overlay",
        "data-testid": "studio-file-drop-overlay",
        div {
          class: "studio-drop-card",
          div { class: "studio-drop-title", {locale.t("Drop Diagram File to Open", "拖放图表文件即可打开")} }
          div {
            class: "studio-drop-subtitle",
            {locale.t(
              "Supports .specdraw.yaml / .specdraw.json (with live file watch) and .mmd / .mermaid (auto Mermaid import).",
              "支持 .specdraw.yaml / .specdraw.json（自动开启实时热重载）与 .mmd / .mermaid（自动转译为规范 IR）。",
            )}
          }
        }
      }
    }

    // 8. Toast notification viewport (mounted outside workbench & Transform container).
    SonnerViewport {
      placement: SonnerPlacement::BottomRight,
      "data-studio-overlays": "true",
      for notice in notices() {
        {
          let nid = notice.id;
          let variant = notice_to_sonner(notice.level);
          rsx! {
            SonnerToast {
              key: "{nid}",
              variant,
              open: true,
              duration_ms: 4000,
              on_dismiss: move |_| {
                notices.with_mut(|list| list.retain(|n| n.id != nid));
              },
              SonnerIcon { variant }
              SonnerContent {
                SonnerTitle { "{notice.title}" }
                SonnerDescription { variant, "{notice.description}" }
              }
              SonnerClose {
                on_dismiss: move |_| {
                  notices.with_mut(|list| list.retain(|n| n.id != nid));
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

#[component]
fn OutlineTreeBranch(
  entry: OutlineEntry,
  on_context_menu: EventHandler<(f64, f64, EntitySelection)>,
) -> Element {
  let detail = entry.detail.clone();
  let display_label = strip_display_backticks(&entry.label);
  let ctx_sel = EntitySelection {
    id: entry.id.clone(),
    kind: entry.kind,
  };
  let group = if entry.children.is_empty() {
    None
  } else {
    Some(rsx! {
      for child in &entry.children {
        OutlineTreeBranch {
          entry: child.clone(),
          on_context_menu,
        }
      }
    })
  };

  rsx! {
    TreeItem {
      value: entry.id.clone(),
      group,
      div {
        class: "studio-outline-row-hit",
        oncontextmenu: move |e: MouseEvent| {
          e.prevent_default();
          e.stop_propagation();
          let coords = e.client_coordinates();
          on_context_menu.call((coords.x, coords.y, ctx_sel.clone()));
        },
        span { class: "truncate", "{display_label}" }
        if let Some(meta) = detail {
          span { class: "studio-outline-meta", "{meta}" }
        }
      }
    }
  }
}

/// Strips inline markdown backtick delimiters (`\`code\`` -> `code`) for clean
/// UI chrome display (Outline tree, Selection heading) while keeping raw IR values untouched.
fn strip_display_backticks(raw: &str) -> String {
  if !raw.contains('`') {
    return raw.to_owned();
  }
  let mut out = String::with_capacity(raw.len());
  let mut chars = raw.chars().peekable();
  while let Some(ch) = chars.next() {
    if ch == '`' {
      let mut inner = String::new();
      let mut closed = false;
      for next in chars.by_ref() {
        if next == '`' {
          closed = true;
          break;
        }
        inner.push(next);
      }
      if closed && !inner.is_empty() {
        out.push_str(&inner);
      } else {
        out.push('`');
        out.push_str(&inner);
        if closed {
          out.push('`');
        }
      }
    } else {
      out.push(ch);
    }
  }
  out
}

fn stop_arrow_key_bubble(event: &KeyboardEvent) {
  if matches!(
    event.key(),
    Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
  ) {
    event.stop_propagation();
  }
}

fn stop_text_input_shortcut_bubble(event: &KeyboardEvent) {
  if matches!(
    event.key(),
    Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Backspace | Key::Delete
  ) {
    event.stop_propagation();
    return;
  }
  let mods = event.modifiers();
  let accel = mods.meta() || mods.ctrl();
  if !accel {
    if matches!(event.key(), Key::Character(_)) {
      event.stop_propagation();
    }
    return;
  }
  match event.key() {
    Key::Character(ref ch)
      if ch.eq_ignore_ascii_case("a")
        || ch.eq_ignore_ascii_case("z")
        || ch.eq_ignore_ascii_case("y")
        || ch == "0"
        || ch == "="
        || ch == "+"
        || ch == "-" =>
    {
      event.stop_propagation();
    }
    _ => {}
  }
}

fn node_extra_text_tuple(sem: &NodeSemantics) -> (String, String, String) {
  match sem {
    NodeSemantics::State {
      entry_action,
      exit_action,
      ..
    } => (
      entry_action.clone().unwrap_or_default(),
      exit_action.clone().unwrap_or_default(),
      String::new(),
    ),
    NodeSemantics::Mindmap { badge, .. } => (
      String::new(),
      String::new(),
      badge.clone().unwrap_or_default(),
    ),
    _ => (String::new(), String::new(), String::new()),
  }
}

const fn next_visibility(cur: Visibility) -> Visibility {
  match cur {
    Visibility::Public => Visibility::Private,
    Visibility::Private => Visibility::Protected,
    Visibility::Protected => Visibility::Package,
    Visibility::Package => Visibility::Public,
  }
}

const fn next_er_key(cur: Option<ErKeyKind>) -> Option<ErKeyKind> {
  match cur {
    None => Some(ErKeyKind::Pk),
    Some(ErKeyKind::Pk) => Some(ErKeyKind::Fk),
    Some(ErKeyKind::Fk) => Some(ErKeyKind::Uk),
    Some(ErKeyKind::Uk) => None,
  }
}

const fn class_preset_visual_tuple(
  kind: ClassRelationKind,
) -> (EdgeLineStyle, EdgeMarker, EdgeMarker) {
  match kind {
    ClassRelationKind::Inheritance => (
      EdgeLineStyle::Solid,
      EdgeMarker::None,
      EdgeMarker::HollowTriangle,
    ),
    ClassRelationKind::Realization => (
      EdgeLineStyle::Dashed,
      EdgeMarker::None,
      EdgeMarker::HollowTriangle,
    ),
    ClassRelationKind::Composition => (
      EdgeLineStyle::Solid,
      EdgeMarker::FilledDiamond,
      EdgeMarker::OpenArrow,
    ),
    ClassRelationKind::Aggregation => (
      EdgeLineStyle::Solid,
      EdgeMarker::HollowDiamond,
      EdgeMarker::OpenArrow,
    ),
    ClassRelationKind::Association => (
      EdgeLineStyle::Solid,
      EdgeMarker::None,
      EdgeMarker::OpenArrow,
    ),
    ClassRelationKind::Link => (EdgeLineStyle::Solid, EdgeMarker::None, EdgeMarker::None),
    ClassRelationKind::Dependency => (
      EdgeLineStyle::Dashed,
      EdgeMarker::None,
      EdgeMarker::OpenArrow,
    ),
  }
}

const fn seq_preset_visual_tuple(kind: MessageKind) -> (EdgeLineStyle, EdgeMarker, EdgeMarker) {
  match kind {
    MessageKind::Sync => (EdgeLineStyle::Solid, EdgeMarker::None, EdgeMarker::Arrow),
    MessageKind::Async => (
      EdgeLineStyle::Solid,
      EdgeMarker::None,
      EdgeMarker::OpenArrow,
    ),
    MessageKind::Return => (EdgeLineStyle::Dashed, EdgeMarker::None, EdgeMarker::Arrow),
    MessageKind::Error => (EdgeLineStyle::Dashed, EdgeMarker::None, EdgeMarker::Cross),
  }
}

const fn edge_kind_preset_visual_tuple(
  kind: EdgeKind,
  bidirectional: bool,
) -> (EdgeLineStyle, EdgeMarker, EdgeMarker) {
  let ls = match kind {
    EdgeKind::Main => EdgeLineStyle::Thick,
    EdgeKind::Normal => EdgeLineStyle::Solid,
    EdgeKind::Dashed | EdgeKind::Error => EdgeLineStyle::Dashed,
  };
  let start = if bidirectional {
    EdgeMarker::Arrow
  } else {
    EdgeMarker::None
  };
  (ls, start, EdgeMarker::Arrow)
}

const fn line_style_svg_attrs(style: EdgeLineStyle) -> (&'static str, Option<&'static str>) {
  match style {
    EdgeLineStyle::Solid => ("1.8", None),
    EdgeLineStyle::Dashed => ("1.8", Some("5 3.5")),
    EdgeLineStyle::Dotted => ("2.1", Some("1.6 3.8")),
    EdgeLineStyle::Thick => ("3.0", None),
  }
}

/// Inline vector stroke icon for Line Style buttons (`Solid` / `Dashed` / `Dotted` / `Thick`).
#[component]
fn EdgeLineStyleIcon(style: EdgeLineStyle) -> Element {
  let (sw, dash) = line_style_svg_attrs(style);
  let dash_str = dash.unwrap_or("");
  rsx! {
    svg {
      width: "36",
      height: "12",
      view_box: "0 0 36 12",
      fill: "none",
      "aria-hidden": "true",
      line {
        x1: "3",
        y1: "6",
        x2: "33",
        y2: "6",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_dasharray: "{dash_str}",
        stroke_linecap: "round",
      }
    }
  }
}

/// Renders a single endpoint marker shape in right-pointing local coordinates (`x ∈ [0..16], y ∈ [0..18]`, tip at `x = 16, y = 9`).
/// Callers place it at any `(tx, ty)` and optionally mirror horizontally via `scale(-1 1)` for left/start endpoints.
#[component]
fn EndpointShapeGlyph(
  marker: EdgeMarker,
  #[props(default = EdgeLineStyle::Solid)] line_style: EdgeLineStyle,
) -> Element {
  let (sw, dash) = line_style_svg_attrs(line_style);
  let dash_str = dash.unwrap_or("");
  match marker {
    EdgeMarker::None => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "15",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_dasharray: "{dash_str}",
        stroke_linecap: "round",
      }
    },
    EdgeMarker::Arrow => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "7",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_dasharray: "{dash_str}",
        stroke_linecap: "round",
      }
      polygon {
        points: "6,3.5 16,9 6,14.5",
        fill: "currentColor",
      }
    },
    EdgeMarker::OpenArrow => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "14.2",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_dasharray: "{dash_str}",
        stroke_linecap: "round",
      }
      path {
        d: "M 6.5 3.8 L 15.2 9 L 6.5 14.2",
        fill: "none",
        stroke: "currentColor",
        stroke_width: "1.7",
        stroke_linecap: "round",
        stroke_linejoin: "round",
      }
    },
    EdgeMarker::HollowTriangle => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "5",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_dasharray: "{dash_str}",
        stroke_linecap: "round",
      }
      polygon {
        points: "5,3.2 15.5,9 5,14.8",
        fill: "var(--studio-surface-elevated)",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linejoin: "round",
      }
    },
    EdgeMarker::FilledDiamond => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "2",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_linecap: "round",
      }
      polygon {
        points: "2,9 9,3.6 16,9 9,14.4",
        fill: "currentColor",
        stroke: "currentColor",
        stroke_width: "1.2",
        stroke_linejoin: "round",
      }
    },
    EdgeMarker::HollowDiamond => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "2",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_linecap: "round",
      }
      polygon {
        points: "2,9 9,3.6 16,9 9,14.4",
        fill: "var(--studio-surface-elevated)",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linejoin: "round",
      }
    },
    EdgeMarker::Cross => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "10",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_dasharray: "{dash_str}",
        stroke_linecap: "round",
      }
      path {
        d: "M 6.5 4.2 L 15 13.8 M 15 4.2 L 6.5 13.8",
        fill: "none",
        stroke: "currentColor",
        stroke_width: "1.8",
        stroke_linecap: "round",
      }
    },
    EdgeMarker::Dot => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "9",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "{sw}",
        stroke_dasharray: "{dash_str}",
        stroke_linecap: "round",
      }
      circle {
        cx: "12",
        cy: "9",
        r: "3.8",
        fill: "currentColor",
      }
    },
    EdgeMarker::ErOne => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "15.5",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linecap: "round",
      }
      line {
        x1: "7.5",
        y1: "3.2",
        x2: "7.5",
        y2: "14.8",
        stroke: "currentColor",
        stroke_width: "1.7",
        stroke_linecap: "round",
      }
      line {
        x1: "12.5",
        y1: "3.2",
        x2: "12.5",
        y2: "14.8",
        stroke: "currentColor",
        stroke_width: "1.7",
        stroke_linecap: "round",
      }
    },
    EdgeMarker::ErZeroOne => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "15.5",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linecap: "round",
      }
      circle {
        cx: "5.2",
        cy: "9",
        r: "3.3",
        fill: "var(--studio-surface-elevated)",
        stroke: "currentColor",
        stroke_width: "1.6",
      }
      line {
        x1: "12.5",
        y1: "3.2",
        x2: "12.5",
        y2: "14.8",
        stroke: "currentColor",
        stroke_width: "1.7",
        stroke_linecap: "round",
      }
    },
    EdgeMarker::ErOneMore => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "15.5",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linecap: "round",
      }
      line {
        x1: "4",
        y1: "3.2",
        x2: "4",
        y2: "14.8",
        stroke: "currentColor",
        stroke_width: "1.7",
        stroke_linecap: "round",
      }
      path {
        d: "M 15.5 3.2 L 7.2 9 L 15.5 14.8",
        fill: "none",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linecap: "round",
        stroke_linejoin: "round",
      }
    },
    EdgeMarker::ErZeroMore => rsx! {
      line {
        x1: "0",
        y1: "9",
        x2: "15.5",
        y2: "9",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linecap: "round",
      }
      circle {
        cx: "4",
        cy: "9",
        r: "3.2",
        fill: "var(--studio-surface-elevated)",
        stroke: "currentColor",
        stroke_width: "1.6",
      }
      path {
        d: "M 15.5 3.2 L 8.2 9 L 15.5 14.8",
        fill: "none",
        stroke: "currentColor",
        stroke_width: "1.6",
        stroke_linecap: "round",
        stroke_linejoin: "round",
      }
    },
  }
}

/// Crisp vector icon showing a single Start (left-oriented) or End (right-oriented) endpoint shape.
#[component]
fn EdgeMarkerEndpointSvg(marker: EdgeMarker, at_start: bool) -> Element {
  let group_tf = if at_start {
    "translate(38 0) scale(-1 1)"
  } else {
    ""
  };
  rsx! {
    svg {
      width: "36",
      height: "18",
      view_box: "0 0 38 18",
      fill: "none",
      "aria-hidden": "true",
      g {
        transform: "{group_tf}",
        line {
          x1: "2",
          y1: "9",
          x2: "20.5",
          y2: "9",
          stroke: "currentColor",
          stroke_width: "1.7",
          stroke_linecap: "round",
        }
        g {
          transform: "translate(20 0)",
          EndpointShapeGlyph { marker }
        }
      }
    }
  }
}

/// Complete inline SVG visual preview of `[Start Marker] ──[Line Style]── [End Marker]`.
/// Used for the wide live preview strip, Inspector preset buttons, and Edge Context Menu items.
#[component]
fn EdgeConnectorMiniSvg(
  line_style: EdgeLineStyle,
  start: EdgeMarker,
  end: EdgeMarker,
  wide: bool,
  #[props(default = false)] compact_ctx: bool,
) -> Element {
  let (sw, dash) = line_style_svg_attrs(line_style);
  let dash_str = dash.unwrap_or("");
  if wide {
    let x1 = if start == EdgeMarker::None { "4" } else { "20" };
    let x2 = if end == EdgeMarker::None {
      "144"
    } else {
      "128"
    };
    // Wide 148x22 live connector preview inside the Edge Inspector preview bar.
    rsx! {
      svg {
        width: "100%",
        height: "22",
        view_box: "0 0 148 18",
        fill: "none",
        "aria-hidden": "true",
        line {
          x1: "{x1}",
          y1: "9",
          x2: "{x2}",
          y2: "9",
          stroke: "currentColor",
          stroke_width: "{sw}",
          stroke_dasharray: "{dash_str}",
          stroke_linecap: "round",
        }
        if start != EdgeMarker::None {
          g {
            transform: "translate(20 0) scale(-1 1)",
            EndpointShapeGlyph { marker: start, line_style }
          }
        }
        if end != EdgeMarker::None {
          g {
            transform: "translate(128 0)",
            EndpointShapeGlyph { marker: end, line_style }
          }
        }
      }
    }
  } else {
    let cls = if compact_ctx {
      "studio-ctx-mini-svg"
    } else {
      "studio-mini-svg"
    };
    let x1 = if start == EdgeMarker::None { "2" } else { "18" };
    let x2 = if end == EdgeMarker::None { "54" } else { "38" };
    // Compact 56x18 connector graphic scaled neatly into preset chips & context menu items.
    rsx! {
      svg {
        class: "{cls}",
        view_box: "0 0 56 18",
        fill: "none",
        "aria-hidden": "true",
        line {
          x1: "{x1}",
          y1: "9",
          x2: "{x2}",
          y2: "9",
          stroke: "currentColor",
          stroke_width: "{sw}",
          stroke_dasharray: "{dash_str}",
          stroke_linecap: "round",
        }
        if start != EdgeMarker::None {
          g {
            transform: "translate(18 0) scale(-1 1)",
            EndpointShapeGlyph { marker: start, line_style }
          }
        }
        if end != EdgeMarker::None {
          g {
            transform: "translate(38 0)",
            EndpointShapeGlyph { marker: end, line_style }
          }
        }
      }
    }
  }
}

fn edge_extra_text_tuple(sem: &EdgeSemantics) -> (String, String, String) {
  match sem {
    EdgeSemantics::Class {
      from_cardinality,
      to_cardinality,
      ..
    } => (
      from_cardinality.clone().unwrap_or_default(),
      to_cardinality.clone().unwrap_or_default(),
      String::new(),
    ),
    EdgeSemantics::State { action, .. } => (
      String::new(),
      String::new(),
      action.clone().unwrap_or_default(),
    ),
    _ => (String::new(), String::new(), String::new()),
  }
}

fn quick_connect_style_options(
  kind: DiagramKind,
  locale: UiLocale,
) -> Vec<(&'static str, &'static str)> {
  match (locale, kind) {
    (UiLocale::En, DiagramKind::Class) => vec![
      ("association", "──>  Association"),
      ("link", "───  Solid Link"),
      ("inheritance", "──▷  Inheritance"),
      ("realization", "- -▷  Realization"),
      ("composition", "◆──>  Composition"),
      ("aggregation", "◇──>  Aggregation"),
      ("dependency", "- ->  Dependency"),
    ],
    (UiLocale::ZhCn, DiagramKind::Class) => vec![
      ("association", "──>  关联 (Association)"),
      ("link", "───  无向实线 (Link)"),
      ("inheritance", "──▷  继承 (Inheritance)"),
      ("realization", "- -▷  实现 (Realization)"),
      ("composition", "◆──>  组合 (Composition)"),
      ("aggregation", "◇──>  聚合 (Aggregation)"),
      ("dependency", "- ->  依赖 (Dependency)"),
    ],
    (UiLocale::En, DiagramKind::Er) => vec![
      ("er_1_0m", "|| : o<  1 : 0..* (Solid)"),
      ("er_1_1m", "|| : |<  1 : 1..* (Solid)"),
      ("er_1_1", "|| : ||  1 : 1 (Solid)"),
      ("er_1_01", "|| : o|  1 : 0..1 (Solid)"),
      ("er_nm_dashed", "o< : o<  0..* : 0..* (Dashed)"),
    ],
    (UiLocale::ZhCn, DiagramKind::Er) => vec![
      ("er_1_0m", "|| : o<  1 : 0..*（实线）"),
      ("er_1_1m", "|| : |<  1 : 1..*（实线）"),
      ("er_1_1", "|| : ||  1 : 1（实线）"),
      ("er_1_01", "|| : o|  1 : 0..1（实线）"),
      ("er_nm_dashed", "o< : o<  0..* : 0..*（虚线）"),
    ],
    (UiLocale::En, DiagramKind::Sequence) => vec![
      ("sync", "──▶  Sync Call"),
      ("async", "──>  Async Msg"),
      ("return", "- -▶  Return"),
      ("error", "- -×  Error"),
    ],
    (UiLocale::ZhCn, DiagramKind::Sequence) => vec![
      ("sync", "──▶  同步调用"),
      ("async", "──>  异步消息"),
      ("return", "- -▶  返回"),
      ("error", "- -×  异常中断"),
    ],
    (UiLocale::En, DiagramKind::Mindmap) => vec![
      ("dashed", "- -▶  Dashed"),
      ("normal", "──▶  Normal"),
      ("main", "━━▶  Main Path"),
      ("error", "- -×  Error"),
    ],
    (UiLocale::ZhCn, DiagramKind::Mindmap) => vec![
      ("dashed", "- -▶  虚线关联"),
      ("normal", "──▶  普通连线"),
      ("main", "━━▶  主链路"),
      ("error", "- -×  异常连线"),
    ],
    (UiLocale::En, DiagramKind::Arch | DiagramKind::Flowchart | DiagramKind::State) => vec![
      ("normal", "──▶  Normal"),
      ("main", "━━▶  Main Path"),
      ("dashed", "- -▶  Dashed"),
      ("error", "- -×  Error"),
    ],
    (UiLocale::ZhCn, DiagramKind::Arch | DiagramKind::Flowchart | DiagramKind::State) => vec![
      ("normal", "──▶  普通连线"),
      ("main", "━━▶  主链路"),
      ("dashed", "- -▶  虚线"),
      ("error", "- -×  异常"),
    ],
  }
}

fn parse_quick_connect_style(kind: DiagramKind, key: &str) -> NewEdgeStyle {
  match kind {
    DiagramKind::Class => {
      NewEdgeStyle::Class(ClassRelationKind::parse(key).unwrap_or(ClassRelationKind::Association))
    }
    DiagramKind::Er => match key {
      "er_1_1" => NewEdgeStyle::Er {
        from_card: Cardinality::One,
        to_card: Cardinality::One,
        identifying: true,
      },
      "er_1_01" => NewEdgeStyle::Er {
        from_card: Cardinality::One,
        to_card: Cardinality::ZeroOrOne,
        identifying: true,
      },
      "er_1_1m" => NewEdgeStyle::Er {
        from_card: Cardinality::One,
        to_card: Cardinality::OneOrMore,
        identifying: true,
      },
      "er_nm_dashed" => NewEdgeStyle::Er {
        from_card: Cardinality::ZeroOrMore,
        to_card: Cardinality::ZeroOrMore,
        identifying: false,
      },
      _ => NewEdgeStyle::Er {
        from_card: Cardinality::One,
        to_card: Cardinality::ZeroOrMore,
        identifying: true,
      },
    },
    DiagramKind::Sequence => {
      NewEdgeStyle::Sequence(MessageKind::parse(key).unwrap_or(MessageKind::Sync))
    }
    DiagramKind::Mindmap => {
      NewEdgeStyle::EdgeKind(EdgeKind::parse(key).unwrap_or(EdgeKind::Dashed))
    }
    DiagramKind::Arch | DiagramKind::Flowchart | DiagramKind::State => {
      NewEdgeStyle::EdgeKind(EdgeKind::parse(key).unwrap_or(EdgeKind::Normal))
    }
  }
}

fn parse_side_opt(raw: &str) -> Option<Side> {
  match raw {
    "top" => Some(Side::Top),
    "bottom" => Some(Side::Bottom),
    "left" => Some(Side::Left),
    "right" => Some(Side::Right),
    _ => None,
  }
}

fn parse_corridor_opt(raw: &str) -> Option<Corridor> {
  match raw {
    "left" => Some(Corridor::Left),
    "right" => Some(Corridor::Right),
    "top" => Some(Corridor::Top),
    "bottom" => Some(Corridor::Bottom),
    _ => None,
  }
}

fn split_inline_code_segments(text: &str) -> Vec<(bool, &str)> {
  let mut segments = Vec::new();
  let mut rest = text;
  while let Some(start) = rest.find('`') {
    if start > 0 {
      segments.push((false, &rest[..start]));
    }
    let after_start = &rest[start + 1..];
    if let Some(end) = after_start.find('`') {
      if end > 0 {
        segments.push((true, &after_start[..end]));
      }
      rest = &after_start[end + 1..];
    } else {
      segments.push((false, &rest[start..]));
      return segments;
    }
  }
  if !rest.is_empty() {
    segments.push((false, rest));
  }
  segments
}

fn init_workspace(config: &StudioLaunchConfig) -> StudioWorkspace {
  let mut ws = if let Some(src) = &config.initial_source
    && let Ok(loaded) = StudioWorkspace::from_source_str(src, None)
  {
    loaded
  } else if let Some(path) = &config.initial_file
    && let Ok(loaded) = StudioWorkspace::from_file(path)
  {
    loaded
  } else {
    match StudioWorkspace::from_sample(config.initial_sample) {
      Ok(ws) => ws,
      Err(_) => match StudioWorkspace::from_source_str(BuiltInSample::Arch.source(), None) {
        Ok(ws) => ws,
        Err(err) => unreachable!("built-in golden Arch fixture failed to parse: {err}"),
      },
    }
  };
  if !config.initial_multi_selected.is_empty() {
    ws.set_multi_node_selection(config.initial_multi_selected.clone());
  } else if let Some(sel) = &config.initial_selected {
    ws.set_single_selection(Some(sel.clone()));
  }
  ws
}

const fn resolve_chrome_theme(appearance: UiAppearance, preset: ThemePreset) -> Theme {
  if appearance.is_dark(preset) {
    Theme::Dark
  } else {
    Theme::Light
  }
}

const fn notice_to_sonner(level: NoticeLevel) -> SonnerVariant {
  match level {
    NoticeLevel::Info => SonnerVariant::Info,
    NoticeLevel::Success => SonnerVariant::Success,
    NoticeLevel::Warning => SonnerVariant::Warning,
    NoticeLevel::Error => SonnerVariant::Error,
  }
}

/// Zero-prop static stylesheet + bundled SIL OFL `@font-face` wrapper so Dioxus
/// skips re-diffing multi-MB Base64 font CSS when interactive Studio signals mutate.
#[component]
fn StaticStudioStyles() -> Element {
  let font_css = bundled_font_face_css();
  rsx! {
    style { dangerous_inner_html: "{STUDIO_CSS}" }
    style { dangerous_inner_html: "{font_css}" }
  }
}

/// Focuses and selects the Inspector's entity label input after Dioxus flushes the DOM.
fn focus_entity_label_input() {
  let _ = dioxus::document::eval(
    "requestAnimationFrame(() => requestAnimationFrame(() => { const el = document.getElementById('studio-entity-label-input'); if (el) { el.focus(); if (typeof el.select === 'function') el.select(); } }));",
  );
}

/// Focuses the Inspector's Quick Connect target picker after Dioxus flushes the DOM.
fn focus_connect_select() {
  let _ = dioxus::document::eval(
    "requestAnimationFrame(() => requestAnimationFrame(() => { const el = document.getElementById('studio-connect-target-select'); if (el) { el.focus(); } }));",
  );
}

/// Computes effective `(left, center, right)` panel basis percentages summing to
/// `100%` while preserving user-dragged sidebar widths across collapse/Zen toggles.
fn compute_panel_layout(
  left_size: f64,
  right_size: f64,
  left_collapsed: bool,
  right_collapsed: bool,
) -> (f64, f64, f64) {
  let eff_left = if left_collapsed {
    0.0
  } else {
    left_size.clamp(14.0, 36.0)
  };
  let eff_right = if right_collapsed {
    0.0
  } else {
    right_size.clamp(16.0, 40.0)
  };
  let eff_center = (100.0 - eff_left - eff_right).clamp(20.0, 100.0);
  (eff_left, eff_center, eff_right)
}

/// Pure Zen-mode state transition: hides both sidebars while remembering their
/// prior visibility, and restores the remembered layout on exit.
fn toggle_zen_panels(
  left_collapsed: bool,
  right_collapsed: bool,
  restore: Option<(bool, bool)>,
) -> (bool, bool, Option<(bool, bool)>) {
  if left_collapsed && right_collapsed {
    let (prev_left, prev_right) = match restore {
      Some((true, true)) | None => (false, false),
      Some(pair) => pair,
    };
    (prev_left, prev_right, None)
  } else {
    (true, true, Some((left_collapsed, right_collapsed)))
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn render_with_config(config: StudioLaunchConfig) -> String {
    let mut dom = VirtualDom::new_with_props(StudioApp, StudioAppProps { config });
    dom.rebuild_in_place();
    dioxus_ssr::render(&dom)
  }

  #[test]
  fn ssr_renders_three_pane_workbench_across_all_four_samples() {
    for sample in BuiltInSample::ALL {
      let html = render_with_config(StudioLaunchConfig {
        initial_sample: sample,
        ..StudioLaunchConfig::default()
      });

      assert!(
        html.contains(r#"role="menubar""#),
        "missing menubar for {sample:?}"
      );
      assert_eq!(
        html.matches(r#"data-dxui-resizable-handle="#).count(),
        2,
        "expected 2 resize handles for 3 panes ({sample:?})"
      );
      assert!(
        html.contains(r#"role="tree""#),
        "missing outline tree for {sample:?}"
      );
      assert!(
        html.contains("<svg "),
        "missing pure SVG canvas for {sample:?}"
      );
      assert!(
        !html.contains("<foreignObject"),
        "forbidden <foreignObject> detected in {sample:?}"
      );
      assert!(html.contains("@font-face"));
      assert!(html.contains("font-family: 'Inter'"));
      assert!(html.contains("font-family: 'Noto Sans SC'"));
      assert!(html.contains("0 issues"));

      assert!(html.contains(r#"data-testid="btn-new-diagram""#));
      assert!(html.contains(r#"data-testid="btn-import-mermaid""#));
      assert!(html.contains(r#"data-testid="badge-kind""#));
      assert!(html.contains(r#"data-testid="badge-dimensions""#));
      assert!(html.contains(r#"data-testid="badge-lint-status""#));
      assert!(html.contains(r#"data-testid="canvas-context-menu""#));
      assert!(html.contains(r#"data-testid="studio-command-palette""#));
      assert!(html.contains(r#"data-testid="studio-new-dialog""#));

      // Overlay isolation invariant: ContextMenu, Command Dialog, Mermaid Dialog,
      // New Diagram Dialog, and SonnerViewport MUST ALL be mounted AFTER
      // ResizablePanelGroup & Transform container.
      let workbench_pos = html
        .find(r#"data-studio-workbench="true""#)
        .expect("workbench marker");
      let transform_pos = html
        .find(r#"data-studio-transform="true""#)
        .expect("transform marker");
      let ctx_pos = html
        .find(r#"data-studio-context-menu="true""#)
        .expect("context menu marker");
      let cmd_pos = html
        .find(r#"data-studio-command-dialog="true""#)
        .expect("command dialog marker");
      let mmd_pos = html
        .find(r#"data-studio-mermaid-dialog="true""#)
        .expect("mermaid dialog marker");
      let new_pos = html
        .find(r#"data-studio-new-dialog="true""#)
        .expect("new diagram dialog marker");
      let overlays_pos = html
        .find(r#"data-studio-overlays="true""#)
        .expect("overlays marker");
      assert!(
        workbench_pos < transform_pos
          && transform_pos < ctx_pos
          && ctx_pos < cmd_pos
          && cmd_pos < mmd_pos
          && mmd_pos < new_pos
          && new_pos < overlays_pos,
        "all floating overlays must be mounted outside workbench and transform container"
      );
    }
  }

  #[test]
  fn ssr_renders_node_and_edge_inspectors_export_panel_and_open_overlays() {
    // 1. Selected Mindmap node renders compact NumberInputSize::Sm, highlight ring,
    // Collapse Switch, and native ContextMenuContent anchored to viewport coordinates.
    let node_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Mindmap,
      initial_selected: Some(EntitySelection {
        id: "b_ir".to_owned(),
        kind: EntityKind::Node,
      }),
      initial_context_menu: Some(CanvasContextMenuState {
        client_x: 320.0,
        client_y: 240.0,
        svg_x: Some(320.0),
        svg_y: Some(240.0),
        entity: Some(EntitySelection {
          id: "b_ir".to_owned(),
          kind: EntityKind::Node,
        }),
      }),
      ..StudioLaunchConfig::default()
    });
    let node_dom = &node_html[node_html
      .find(r#"data-studio-root="true""#)
      .expect("studio root")..];
    assert!(node_dom.contains(r#"data-studio-highlight="true""#));
    assert!(node_dom.contains(r#"role="spinbutton""#));
    assert!(
      node_dom.contains("h-8 text-xs") && node_dom.contains("w-8"),
      "inspector NumberInput must use compact NumberInputSize::Sm (h-8 / w-8)"
    );
    assert!(
      !node_dom.contains("w-10"),
      "compact NumberInputSize::Sm must not emit legacy w-10 step buttons"
    );
    assert!(node_dom.contains(r#"aria-label="Collapse mindmap subtree""#));
    assert!(node_dom.contains(r#"role="toolbar""#));
    assert!(node_dom.contains(r#"data-testid="canvas-viewport-toolbar""#));
    assert!(node_dom.contains(r#"data-dxui-roving-group=""#));
    assert!(node_dom.contains(r#"data-testid="tb-undo""#));
    assert!(node_dom.contains(r#"data-testid="tb-flow-mode""#));
    assert!(node_dom.contains(r#"data-testid="node-tone-blue""#));
    assert!(node_dom.contains(r#"data-color=""#));
    assert!(node_dom.contains(r#"role="menu""#));
    assert!(node_dom.contains(r#"data-studio-context-menu="true""#));
    assert!(node_dom.contains(r#"data-testid="canvas-context-menu""#));
    assert!(node_dom.contains(r#"data-state="open""#));
    assert!(node_dom.contains(r#"data-testid="ctx-connect""#));
    assert!(node_dom.contains(r#"data-testid="ctx-add-connected""#));
    assert!(node_dom.contains(r#"data-testid="ctx-focus""#));
    assert!(node_dom.contains(r#"data-testid="ctx-toggle-collapse""#));
    assert!(node_dom.contains(r#"data-testid="ctx-reset-override""#));
    assert!(node_dom.contains(r#"data-testid="ctx-delete""#));
    assert!(node_dom.contains(r#"data-testid="btn-delete-entity""#));
    assert!(node_dom.contains("Delete Node"));
    assert!(node_dom.contains("Toggle Subtree Collapse"));

    // 2. Selected Arch edge renders port side & corridor NativeSelects + compact edge context menu items.
    let edge_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Arch,
      initial_selected: Some(EntitySelection {
        id: "e1".to_owned(),
        kind: EntityKind::Edge,
      }),
      initial_context_menu: Some(CanvasContextMenuState {
        client_x: 410.0,
        client_y: 190.0,
        svg_x: Some(410.0),
        svg_y: Some(190.0),
        entity: Some(EntitySelection {
          id: "e1".to_owned(),
          kind: EntityKind::Edge,
        }),
      }),
      ..StudioLaunchConfig::default()
    });
    let edge_dom = &edge_html[edge_html
      .find(r#"data-studio-root="true""#)
      .expect("studio root")..];
    assert!(edge_dom.contains(r#"aria-label="Edge source port side""#));
    assert!(edge_dom.contains(r#"aria-label="Edge outer routing corridor""#));
    assert!(edge_dom.contains(r#"aria-label="Edge flow animation""#));
    assert!(edge_dom.contains(r#"aria-label="Pick custom edge color""#));
    assert!(edge_dom.contains(r#"aria-label="Custom edge hex color""#));
    assert!(edge_dom.contains(r#"data-testid="edge-tone-blue""#));
    assert!(edge_dom.contains(r#"data-testid="edge-color-picker""#));
    assert!(edge_dom.contains(r#"type="color""#));
    assert!(edge_dom.contains(r#"data-testid="ctx-insert-node""#));
    assert!(edge_dom.contains(r#"data-testid="ctx-reverse-edge""#));
    assert!(edge_dom.contains(r#"data-testid="ctx-toggle-flow""#));
    assert!(edge_dom.contains(r#"data-testid="ctx-corridor-right""#));
    assert!(edge_dom.contains(r#"data-testid="ctx-corridor-left""#));
    assert!(edge_dom.contains(r#"data-testid="ctx-clear-waypoints""#));
    assert!(edge_dom.contains(r#"data-testid="ctx-delete""#));
    assert!(edge_dom.contains(r#"data-testid="btn-insert-node-on-edge""#));
    assert!(edge_dom.contains(r#"data-testid="btn-reverse-edge""#));
    assert!(edge_dom.contains(r#"data-testid="btn-delete-entity""#));
    assert!(edge_dom.contains("Delete Edge"));
    assert!(edge_dom.contains("Manual Bend Waypoints:"));
    assert!(
      !edge_dom.contains(r#"data-studio-highlight="true""#),
      "selected edges should use path-hugging glow rather than rectangular bounding box"
    );
    assert!(edge_dom.contains("h-8 text-xs") && edge_dom.contains("w-8"));
    assert!(!edge_dom.contains("w-10"));

    // 3. Export tab + open Command Palette, Mermaid & New Diagram Dialogs render cleanly.
    let export_cmd_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Flowchart,
      initial_left_tab: Some("source".to_owned()),
      initial_right_tab: Some("export".to_owned()),
      initial_command_open: true,
      initial_command_query: Some("expng".to_owned()),
      initial_mermaid_open: true,
      initial_new_dialog_open: true,
      ..StudioLaunchConfig::default()
    });
    assert!(export_cmd_html.contains("Export Light + Dark Bundle"));
    assert!(export_cmd_html.contains("All 5 Themes"));
    assert!(export_cmd_html.contains(r#"data-testid="btn-copy-png""#));
    assert!(export_cmd_html.contains(r#"data-testid="btn-copy-svg""#));
    assert!(export_cmd_html.contains(r#"data-testid="btn-copy-ir""#));
    assert!(export_cmd_html.contains(r#"data-testid="btn-save-svg""#));
    assert!(export_cmd_html.contains(r#"data-testid="btn-save-png""#));
    assert!(export_cmd_html.contains(r#"data-testid="btn-save-pdf""#));
    assert!(export_cmd_html.contains(r#"data-testid="studio-ir-editor""#));
    assert!(export_cmd_html.contains(r#"data-testid="studio-ir-highlight""#));
    assert!(export_cmd_html.contains(r#"data-studio-code-host="true""#));
    assert!(export_cmd_html.contains(r#"data-studio-code-gutter="true""#));
    assert!(export_cmd_html.contains(r#"class="hl-key""#));
    assert!(export_cmd_html.contains(r#"class="hl-str""#));
    assert!(export_cmd_html.contains(r#"class="hl-ln""#));
    assert!(export_cmd_html.contains(r#"data-testid="ir-editor-toolbar""#));
    assert!(export_cmd_html.contains(r#"data-testid="tb-format-yaml""#));
    assert!(export_cmd_html.contains(r#"data-testid="tb-format-json""#));
    assert!(export_cmd_html.contains(r#"data-testid="tb-ir-apply""#));
    assert!(export_cmd_html.contains(r#"data-testid="studio-mermaid-dialog""#));
    assert!(export_cmd_html.contains(r#"data-testid="studio-mermaid-input""#));
    assert!(export_cmd_html.contains(r#"data-testid="btn-mermaid-clear""#));
    assert!(export_cmd_html.contains(r#"data-testid="mermaid-preset-flow""#));
    assert!(export_cmd_html.contains(r#"data-testid="mermaid-preset-mindmap""#));
    assert!(export_cmd_html.contains(r#"data-testid="studio-new-dialog""#));
    for kind in DiagramKind::ALL {
      assert!(
        export_cmd_html.contains(&format!(r#"data-testid="new-template-{}""#, kind.as_str())),
        "New Diagram dialog missing template card for {kind:?}"
      );
    }
    assert!(export_cmd_html.contains(r#"aria-label="Export SVG""#));
    assert!(export_cmd_html.contains(r#"aria-label="Export PNG""#));
    assert!(export_cmd_html.contains(r#"aria-label="Export PDF""#));
    assert!(export_cmd_html.contains(r#"role="combobox""#));
    assert!(export_cmd_html.contains(r#"role="listbox""#));
    assert!(export_cmd_html.contains(r#"data-testid="studio-command-palette""#));
    assert!(export_cmd_html.contains(r#"data-testid="cmd-action-cmd-export-dual""#));
    assert!(export_cmd_html.contains("Export Dual-Theme SVG + PNG + PDF"));
    assert!(!export_cmd_html.contains("No matching commands or entities."));

    // 4. Reverse verification: unmatched Command Palette query shows CommandEmpty.
    let empty_cmd_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Flowchart,
      initial_command_open: true,
      initial_command_query: Some("zzzz_missing_action".to_owned()),
      ..StudioLaunchConfig::default()
    });
    assert!(empty_cmd_html.contains("No matching commands or entities."));
    assert!(!empty_cmd_html.contains(r#"data-testid="cmd-action-cmd-export-dual""#));

    // 5. Theme Inspector renders native ColorPicker controls for all 6 whitelisted tokens.
    let theme_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Arch,
      initial_right_tab: Some("theme".to_owned()),
      ..StudioLaunchConfig::default()
    });
    let theme_dom = &theme_html[theme_html
      .find(r#"data-studio-root="true""#)
      .expect("studio root")..];
    for token_id in [
      "theme-token-accent",
      "theme-token-bg",
      "theme-token-surface",
      "theme-token-border",
      "theme-token-ink",
      "theme-token-muted",
    ] {
      assert!(
        theme_dom.contains(&format!(r#"data-testid="{token_id}""#)),
        "Theme Inspector missing native ColorPicker {token_id}"
      );
    }
    assert_eq!(
      theme_dom.matches(r#"type="color""#).count(),
      6,
      "Theme Inspector should render 6 native color swatch triggers"
    );
    assert!(theme_dom.contains(r##"value="#EA580C""##));
    assert!(theme_dom.contains(r##"value="#FAFBFD""##));
  }

  #[test]
  fn ssr_loads_file_from_disk_and_enables_watch_status() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("custom.specdraw.yaml");
    std::fs::write(&path, BuiltInSample::Mindmap.source()).expect("write fixture");

    let html = render_with_config(StudioLaunchConfig {
      initial_file: Some(path),
      ..StudioLaunchConfig::default()
    });

    assert!(html.contains("custom.specdraw.yaml"));
    assert!(html.contains("Watch: active"));
    assert!(html.contains("mindmap"));
  }

  #[test]
  fn ssr_emitted_base_utility_classes_are_backed_by_studio_css() {
    use std::collections::BTreeSet;

    let samples_html = [
      render_with_config(StudioLaunchConfig {
        initial_sample: BuiltInSample::Mindmap,
        initial_selected: Some(EntitySelection {
          id: "b_ir".to_owned(),
          kind: EntityKind::Node,
        }),
        initial_context_menu: Some(CanvasContextMenuState {
          client_x: 320.0,
          client_y: 240.0,
          svg_x: Some(320.0),
          svg_y: Some(240.0),
          entity: Some(EntitySelection {
            id: "b_ir".to_owned(),
            kind: EntityKind::Node,
          }),
        }),
        ..StudioLaunchConfig::default()
      }),
      render_with_config(StudioLaunchConfig {
        initial_sample: BuiltInSample::Arch,
        initial_selected: Some(EntitySelection {
          id: "e1".to_owned(),
          kind: EntityKind::Edge,
        }),
        initial_right_tab: Some("export".to_owned()),
        initial_command_open: true,
        ..StudioLaunchConfig::default()
      }),
      render_with_config(StudioLaunchConfig {
        initial_sample: BuiltInSample::Arch,
        initial_left_tab: Some("source".to_owned()),
        initial_right_tab: Some("theme".to_owned()),
        initial_mermaid_open: true,
        ..StudioLaunchConfig::default()
      }),
      render_with_config(StudioLaunchConfig {
        initial_sample: BuiltInSample::Flowchart,
        initial_right_tab: Some("lint".to_owned()),
        initial_new_dialog_open: true,
        ..StudioLaunchConfig::default()
      }),
      render_with_config(StudioLaunchConfig {
        initial_sample: BuiltInSample::Class,
        initial_selected: Some(EntitySelection {
          id: "order".to_owned(),
          kind: EntityKind::Node,
        }),
        ..StudioLaunchConfig::default()
      }),
      render_with_config(StudioLaunchConfig {
        initial_sample: BuiltInSample::Er,
        initial_selected: Some(EntitySelection {
          id: "users".to_owned(),
          kind: EntityKind::Node,
        }),
        ..StudioLaunchConfig::default()
      }),
      {
        let cls_ws = StudioWorkspace::from_sample(BuiltInSample::Class).expect("load class");
        let cls_edge = cls_ws.rendered.scene.edges[0].key.clone();
        render_with_config(StudioLaunchConfig {
          initial_sample: BuiltInSample::Class,
          initial_selected: Some(EntitySelection {
            id: cls_edge.clone(),
            kind: EntityKind::Edge,
          }),
          initial_context_menu: Some(CanvasContextMenuState {
            client_x: 240.0,
            client_y: 220.0,
            svg_x: Some(240.0),
            svg_y: Some(220.0),
            entity: Some(EntitySelection {
              id: cls_edge,
              kind: EntityKind::Edge,
            }),
          }),
          ..StudioLaunchConfig::default()
        })
      },
      {
        let er_ws = StudioWorkspace::from_sample(BuiltInSample::Er).expect("load er");
        let er_edge = er_ws.rendered.scene.edges[0].key.clone();
        render_with_config(StudioLaunchConfig {
          initial_sample: BuiltInSample::Er,
          initial_selected: Some(EntitySelection {
            id: er_edge,
            kind: EntityKind::Edge,
          }),
          ..StudioLaunchConfig::default()
        })
      },
      render_with_config(StudioLaunchConfig {
        initial_sample: BuiltInSample::Arch,
        initial_multi_selected: vec!["ai_skill".to_owned(), "cli_mcp".to_owned()],
        ..StudioLaunchConfig::default()
      }),
      render_with_config(StudioLaunchConfig {
        initial_sample: BuiltInSample::Flowchart,
        initial_right_tab: Some("theme".to_owned()),
        initial_settings_open: true,
        initial_editor_prefs: Some(StudioPreferences {
          locale: LocalePreference::En,
          font_preset: CodeFontPreset::Custom,
          custom_font_family: "Monaco".to_owned(),
          font_size_px: 14,
          ..StudioPreferences::default()
        }),
        ..StudioLaunchConfig::default()
      }),
      render_with_config(StudioLaunchConfig {
        initial_sample: BuiltInSample::Arch,
        initial_right_tab: Some("export".to_owned()),
        initial_settings_open: true,
        initial_shortcuts_open: true,
        initial_unsaved_guard_open: true,
        initial_editor_prefs: Some(StudioPreferences {
          locale: LocalePreference::ZhCn,
          appearance: UiAppearance::Dark,
          ..StudioPreferences::default()
        }),
        ..StudioLaunchConfig::default()
      }),
      render_with_config(StudioLaunchConfig {
        initial_source: Some(
          r#"
version: "0.1"
meta:
  title: "Wide Horizontal Flow"
diagram:
  kind: "flowchart"
  direction: "lr"
  nodes:
    - { id: "n1", label: "Step 1" }
    - { id: "n2", label: "Step 2" }
    - { id: "n3", label: "Step 3" }
    - { id: "n4", label: "Step 4" }
    - { id: "n5", label: "Step 5" }
    - { id: "n6", label: "Step 6" }
  edges:
    - { from: "n1", to: "n2" }
    - { from: "n2", to: "n3" }
    - { from: "n3", to: "n4" }
    - { from: "n4", to: "n5" }
    - { from: "n5", to: "n6" }
"#
          .to_owned(),
        ),
        initial_right_tab: Some("lint".to_owned()),
        ..StudioLaunchConfig::default()
      }),
    ];

    let mut emitted = BTreeSet::new();
    for html in &samples_html {
      // Strip embedded `<svg>...</svg>` diagram markup so only Studio UI classes are checked.
      let dom = &html[html
        .find(r#"data-studio-root="true""#)
        .expect("studio root")..];
      let mut cleaned = String::with_capacity(dom.len());
      let mut cursor = dom;
      while let Some(svg_start) = cursor.find("<svg ") {
        cleaned.push_str(&cursor[..svg_start]);
        if let Some(svg_end) = cursor[svg_start..].find("</svg>") {
          cursor = &cursor[svg_start + svg_end + 6..];
        } else {
          cursor = "";
          break;
        }
      }
      cleaned.push_str(cursor);

      let mut rest = cleaned.as_str();
      while let Some(idx) = rest.find("class=\"") {
        let after = &rest[idx + 7..];
        let Some(end) = after.find('"') else { break };
        for tok in after[..end].split_whitespace() {
          // Verify BOTH Tailwind utilities AND custom `.studio-*` classes are backed by studio.css.
          // Skip only vertical-only / arbitrary-selector variants handled via attribute selectors.
          if tok.starts_with("data-[orientation=vertical]:")
            || tok.starts_with("after:[mask:")
            || tok.starts_with("[[")
          {
            continue;
          }
          emitted.insert(tok.to_owned());
        }
        rest = &after[end + 1..];
      }
    }

    let css = STUDIO_CSS;
    let has_exact_class_selector = |selector: &str| -> bool {
      let mut search = css;
      while let Some(pos) = search.find(selector) {
        let after = &search[pos + selector.len()..];
        let next = after.chars().next();
        if matches!(
          next,
          None | Some(' ' | '{' | ',' | ':' | '.' | '[' | '\n' | '\r' | '\t' | '>')
        ) {
          return true;
        }
        search = &search[pos + selector.len()..];
      }
      false
    };
    let mut missing = Vec::new();
    for cls in &emitted {
      let mut escaped = String::with_capacity(cls.len() + 6);
      escaped.push('.');
      for ch in cls.chars() {
        if matches!(ch, ':' | '/' | '[' | ']' | '.' | '=') {
          escaped.push('\\');
        }
        escaped.push(ch);
      }
      if !has_exact_class_selector(&escaped) {
        missing.push(cls.clone());
      }
    }
    assert!(
      missing.is_empty(),
      "StudioApp emitted Tailwind utility classes missing from studio.css: {missing:?}"
    );
  }

  #[test]
  fn studio_css_preflight_guards_hidden_dialogs_translate_and_native_controls() {
    let css = STUDIO_CSS;

    // 1. Cascade layers keep preflight strictly below components and utilities.
    assert!(
      css.contains("@layer preflight, components, utilities;"),
      "studio.css must declare cascade layer ordering"
    );

    // 2. HTML `hidden` attribute must beat `.grid` / `.flex` on closed dioxus-shadcn dialogs.
    assert!(
      css.contains(r#"[hidden]:where(:not([hidden="until-found"]))"#)
        && css.contains("display: none !important;"),
      "studio.css must include Tailwind Preflight [hidden] override so closed dialogs stay hidden"
    );

    // 3. Horizontal + vertical centering must compose via independent CSS `translate`, not overwrite `transform`.
    assert!(
      css.contains(r#".-translate-x-1\/2 { --tw-translate-x: -50%; translate:"#)
        && css.contains(r#".-translate-y-1\/2 { --tw-translate-y: -50%; translate:"#),
      "dialog centering utilities must compose via CSS `translate` instead of overwriting `transform`"
    );
    assert!(
      !css.contains(r#".-translate-x-1\/2 { transform:"#)
        && !css.contains(r#".-translate-y-1\/2 { transform:"#),
      "legacy conflicting `transform:` translate utilities must be removed"
    );
    assert!(
      css.contains("@property --tw-translate-x")
        && css.contains("@property --tw-translate-y")
        && css.contains("inherits: false;")
        && css.contains(
          ".translate-x-4 { --tw-translate-x: 1rem; translate: var(--tw-translate-x, 0px) 0px; }"
        ),
      "translate custom properties must be non-inheriting so Switch thumbs inside centered dialogs never drift vertically"
    );

    // 4. Form controls, code/pre elements, and list elements must be reset inside @layer preflight to prevent WKWebView bevels, Courier fallback, & bullets.
    assert!(
      css.contains("border: 0 solid var(--border);")
        && css.contains("background-color: transparent;"),
      "studio.css preflight must reset native button/input/select bevel borders and backgrounds"
    );
    assert!(
      css.contains("list-style: none;"),
      "studio.css preflight must strip native list bullets from ul/ol trees"
    );
    assert!(
      css.contains("code,\n  kbd,\n  samp,\n  pre {\n    font-family: inherit;")
        && css.contains(".studio-code-pre code {\n  font-family: var(--studio-code-font);"),
      "studio.css must reset UA `code` monospace override and bind `.studio-code-pre code` to --studio-code-font so IR YAML/JSON code matches the overlay textarea"
    );
    assert!(
      css.contains(
        r#"[role="menuitem"][aria-haspopup="menu"]:not([data-dxui-menubar-trigger])::after"#
      ),
      "submenu chevron indicator must exclude top-level [data-dxui-menubar-trigger] File/Edit/View/Theme buttons"
    );

    // 5. Reverse verification: default closed launch renders both dialogs with `hidden` attribute.
    let closed_html = render_with_config(StudioLaunchConfig::default());
    let closed_dom = &closed_html[closed_html
      .find(r#"data-studio-root="true""#)
      .expect("studio root")..];
    assert!(
      closed_dom.contains(r#"data-state="closed""#),
      "dialogs must default to closed state on launch"
    );
    assert!(
      closed_dom.contains("hidden"),
      "closed dialogs must emit the HTML hidden attribute"
    );

    // 6. Performance & visual invariants: zero backdrop-filter regressions, thin scrollbars,
    // spaced Search ⌘K trigger, and clean backtick stripping in Outline display.
    assert!(
      !css.contains("backdrop-filter"),
      "studio.css must NOT re-introduce backdrop-filter GPU/CPU overhead"
    );
    assert!(
      css.contains("scrollbar-width: thin;") && css.contains("scrollbar-color:"),
      "studio.css must use standard thin scrollbars with WebKit fallback"
    );
    assert!(
      closed_dom.contains(r#"data-testid="btn-open-command""#) && closed_dom.contains("gap-1.5"),
      "Search ⌘K button must space label and shortcut cleanly"
    );
    let tree_start = closed_dom
      .find(r#"aria-label="Diagram outline""#)
      .expect("diagram outline tree");
    let tree_end = closed_dom[tree_start..]
      .find(r#"data-testid="ir-editor-toolbar""#)
      .map(|offset| tree_start + offset)
      .expect("end of outline tree");
    let outline_tree_html = &closed_dom[tree_start..tree_end];
    assert!(
      outline_tree_html.contains("specdraw + MCP")
        && !outline_tree_html.contains("`specdraw` + MCP"),
      "Outline tree should strip inline markdown backticks for display while preserving raw IR"
    );
    assert!(
      closed_dom.contains("`specdraw` + MCP"),
      "Raw IR editor source must keep original inline backtick syntax intact"
    );
  }

  #[test]
  fn strip_display_backticks_cleans_inline_code_spans_safely() {
    assert_eq!(
      strip_display_backticks("`specdraw` + MCP"),
      "specdraw + MCP"
    );
    assert_eq!(
      strip_display_backticks("`resvg` + `svg2pdf`"),
      "resvg + svg2pdf"
    );
    assert_eq!(strip_display_backticks("Plain label"), "Plain label");
    assert_eq!(strip_display_backticks("unclosed `tick"), "unclosed `tick");
  }

  #[test]
  fn viewport_mount_effect_uses_peek_to_prevent_duplicate_listener_stacking() {
    let src = include_str!("app.rs");
    let eval_pos = src
      .find("dioxus::document::eval(&viewport_eval_script())")
      .expect("viewport eval site");
    let init_slice = &src[eval_pos..(eval_pos + 600).min(src.len())];
    assert!(
      init_slice.contains("workspace.peek()"),
      "viewport mount use_effect must use workspace.peek() so workspace writes do not re-mount listeners"
    );
    assert!(
      !init_slice.contains("workspace.read()"),
      "viewport mount use_effect must NOT call workspace.read()"
    );
  }

  #[test]
  fn ssr_renders_entity_and_document_rename_inputs_for_nodes_and_edges() {
    let node_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Flowchart,
      initial_selected: Some(EntitySelection {
        id: "start".to_owned(),
        kind: EntityKind::Node,
      }),
      initial_context_menu: Some(CanvasContextMenuState {
        client_x: 240.0,
        client_y: 180.0,
        svg_x: Some(240.0),
        svg_y: Some(180.0),
        entity: Some(EntitySelection {
          id: "start".to_owned(),
          kind: EntityKind::Node,
        }),
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(
      node_html.contains(r#"data-testid="studio-doc-title-input""#),
      "Inspector must render editable Document Title input"
    );
    assert!(
      node_html.contains(r#"data-testid="studio-entity-label-input""#),
      "Inspector must render editable Entity Label input for selected node"
    );
    assert!(
      node_html.contains(r#"data-testid="studio-entity-subtitle-input""#),
      "Inspector must render optional Subtitle input for flowchart node"
    );
    assert!(
      node_html.contains(r#"data-testid="ctx-rename""#),
      "Canvas ContextMenu must expose Rename action for renameable entity"
    );

    let edge_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Flowchart,
      initial_selected: Some(EntitySelection {
        id: "start->auth".to_owned(),
        kind: EntityKind::Edge,
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(
      edge_html.contains(r#"data-testid="studio-entity-label-input""#),
      "Inspector must render editable Edge Label input for selected edge"
    );
  }

  #[test]
  fn window_title_reflects_active_document_and_dirty_state() {
    assert_eq!(
      i18n::window_title(UiLocale::En, "arch-engine.specdraw.yaml", false),
      "arch-engine.specdraw.yaml — SpecDraw"
    );
    assert_eq!(
      i18n::window_title(UiLocale::En, "arch-engine.specdraw.yaml", true),
      "• arch-engine.specdraw.yaml — SpecDraw"
    );
    assert_eq!(
      i18n::window_title(UiLocale::ZhCn, "arch.specdraw.yaml (sample)", false),
      "arch.specdraw.yaml（示例） — SpecDraw"
    );
    assert_eq!(
      i18n::window_title(UiLocale::ZhCn, "arch.specdraw.yaml (sample)", true),
      "• arch.specdraw.yaml（示例） — SpecDraw"
    );
    assert_eq!(i18n::window_title(UiLocale::En, "", false), "SpecDraw");
    assert_eq!(i18n::window_title(UiLocale::ZhCn, "   ", true), "SpecDraw");
  }

  #[test]
  fn ssr_renders_flagship_brand_mark_and_brand_svgs_have_zero_foreign_object() {
    let html = render_with_config(StudioLaunchConfig::default());
    assert!(
      html.contains(r#"data-testid="studio-brand-mark""#),
      "Topbar must render the official SpecDraw brand mark"
    );
    assert!(
      html.contains("sd-topbar-coral"),
      "Topbar brand mark must embed the Orthogonal S-Flow flagship artwork"
    );

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .parent()
      .and_then(|p| p.parent())
      .expect("workspace root");
    for rel in [
      "assets/brand/specdraw-icon.svg",
      "assets/brand/specdraw-mark-mono.svg",
      "assets/brand/specdraw-logo-light.svg",
      "assets/brand/specdraw-logo-dark.svg",
      "assets/brand/specdraw-og.svg",
    ] {
      let path = root.join(rel);
      let svg = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
      assert!(
        !svg.to_ascii_lowercase().contains("<foreignobject"),
        "{rel} must never contain <foreignObject> elements"
      );
      assert!(
        svg.contains("<svg") && svg.contains("</svg>"),
        "{rel} must be a valid standalone SVG"
      );
    }
  }

  #[test]
  fn panel_layout_and_zen_mode_transitions_preserve_sidebar_preferences() {
    assert_eq!(
      compute_panel_layout(22.0, 26.0, false, false),
      (22.0, 52.0, 26.0)
    );
    assert_eq!(
      compute_panel_layout(22.0, 26.0, true, false),
      (0.0, 74.0, 26.0)
    );
    assert_eq!(
      compute_panel_layout(22.0, 26.0, false, true),
      (22.0, 78.0, 0.0)
    );
    assert_eq!(
      compute_panel_layout(22.0, 26.0, true, true),
      (0.0, 100.0, 0.0)
    );

    // Entering Zen from left-collapsed remembers (true, false), exiting restores (true, false).
    let (l1, r1, mem1) = toggle_zen_panels(true, false, None);
    assert_eq!((l1, r1, mem1), (true, true, Some((true, false))));
    let (l2, r2, mem2) = toggle_zen_panels(l1, r1, mem1);
    assert_eq!((l2, r2, mem2), (true, false, None));

    // Exiting Zen with no saved snapshot always opens both sidebars.
    assert_eq!(toggle_zen_panels(true, true, None), (false, false, None));
  }

  #[test]
  fn ssr_renders_collapsed_zen_panels_and_outside_workbench_unsaved_alert_dialog() {
    let zen_html = render_with_config(StudioLaunchConfig {
      initial_left_collapsed: true,
      initial_right_collapsed: true,
      ..StudioLaunchConfig::default()
    });
    assert!(
      zen_html.contains(r#"data-collapsed="true""#),
      "Collapsed sidebars must use dioxus-shadcn native ResizablePanel collapsed prop"
    );
    assert!(
      zen_html.contains("flex-basis: 100%;"),
      "Zen mode must expand center canvas ResizablePanel to 100%"
    );
    let zen_main =
      &zen_html[zen_html.find("<main").expect("<main")..zen_html.find("</main>").expect("</main>")];
    assert!(
      !zen_main.contains("data-dxui-resizable-handle"),
      "Zen mode must hide both ResizableHandles when sidebars are collapsed"
    );
    let open_html = render_with_config(StudioLaunchConfig::default());
    let open_main = &open_html
      [open_html.find("<main").expect("<main")..open_html.find("</main>").expect("</main>")];
    assert!(
      open_main.contains("data-dxui-resizable-handle"),
      "Expanded 3-pane mode must render ResizableHandles"
    );

    let alert_html = render_with_config(StudioLaunchConfig {
      initial_unsaved_guard_open: true,
      ..StudioLaunchConfig::default()
    });
    let wb_end = alert_html.find("</main>").expect("</main> boundary");
    let alert_pos = alert_html
      .find(r#"data-testid="studio-unsaved-dialog""#)
      .expect("unsaved guard AlertDialog");
    assert!(
      alert_pos > wb_end,
      "Unsaved-changes AlertDialog must be mounted strictly outside ResizablePanelGroup"
    );
    assert!(alert_html.contains(r#"role="alertdialog""#));
    let alert_slice = &alert_html[alert_pos..(alert_pos + 1600).min(alert_html.len())];
    assert!(
      alert_slice.contains("Save") && alert_slice.contains("Continue"),
      "AlertDialog must offer Save & Continue, got: {alert_slice}"
    );
    assert!(
      alert_slice.contains("Discard") && alert_slice.contains("Continue"),
      "AlertDialog must offer Discard & Continue, got: {alert_slice}"
    );
    assert!(alert_slice.contains("Cancel"));

    // Verify root onkeydown wires Cmd+R reload and panel collapse shortcuts.
    let src = include_str!("app.rs");
    assert!(src.contains(r#"ch.eq_ignore_ascii_case("r")"#));
    assert!(src.contains("do_reload_from_disk()"));
    assert!(src.contains(r#"ch == "[""#));
    assert!(src.contains(r#"ch == "]""#));
    assert!(src.contains(r#"ch == "\\""#));
  }

  #[test]
  fn ssr_renders_shortcuts_dialog_recent_files_and_drop_overlay_outside_workbench() {
    let html = render_with_config(StudioLaunchConfig {
      initial_shortcuts_open: true,
      initial_drop_overlay_open: true,
      initial_recent_files: Some(vec![
        PathBuf::from("/Users/demo/docs/payments.specdraw.yaml"),
        PathBuf::from("/Users/demo/arch/core.specdraw.json"),
      ]),
      initial_command_open: true,
      initial_command_query: Some("payments".to_owned()),
      ..StudioLaunchConfig::default()
    });
    let wb_end = html.find("</main>").expect("</main>");
    let shortcuts_pos = html
      .find(r#"data-testid="studio-shortcuts-dialog""#)
      .expect("shortcuts dialog");
    let drop_pos = html
      .find(r#"data-testid="studio-file-drop-overlay""#)
      .expect("drop overlay");
    assert!(
      shortcuts_pos > wb_end,
      "Keyboard Shortcuts dialog must be mounted strictly outside ResizablePanelGroup"
    );
    assert!(
      drop_pos > wb_end,
      "File drop overlay must be mounted strictly outside ResizablePanelGroup"
    );
    assert!(html.contains("Open Recent"));
    assert!(html.contains("docs/payments.specdraw.yaml"));
    assert!(html.contains("arch/core.specdraw.json"));
    assert!(html.contains("Clear Recent Files"));
    assert!(html.contains("Navigation"));
    assert!(html.contains("Canvas Precision"));
    assert!(html.contains("Drop Diagram File to Open"));
  }

  #[test]
  fn ssr_highlights_selected_entity_range_and_renders_auto_apply_toggle_in_ir_editor() {
    let html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Flowchart,
      initial_left_tab: Some("source".to_owned()),
      initial_selected: Some(EntitySelection {
        id: "start".to_owned(),
        kind: EntityKind::Node,
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(
      html.contains(r#"data-testid="tb-ir-auto""#),
      "IR toolbar must render toggleable Auto live-apply switch"
    );
    assert!(
      html.contains(r#"class="hl-line is-selected""#),
      "Selected canvas node must highlight its corresponding IR source lines"
    );
    assert!(
      html.contains(r#"class="hl-ln is-selected""#),
      "Selected canvas node must highlight its corresponding IR gutter line numbers"
    );
  }

  #[test]
  fn ssr_renders_semantic_add_duplicate_and_quick_connect_controls() {
    let html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Flowchart,
      initial_selected: Some(EntitySelection {
        id: "start".to_owned(),
        kind: EntityKind::Node,
      }),
      initial_context_menu: Some(CanvasContextMenuState {
        client_x: 180.0,
        client_y: 140.0,
        svg_x: Some(180.0),
        svg_y: Some(140.0),
        entity: Some(EntitySelection {
          id: "start".to_owned(),
          kind: EntityKind::Node,
        }),
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(html.contains(r#"data-testid="tb-add-node""#));
    assert!(html.contains(r#"data-testid="tb-auto-layout""#));
    assert!(html.contains(r#"data-testid="inspector-connect-target""#));
    assert!(html.contains(r#"data-testid="inspector-connect-btn""#));
    assert!(html.contains(r#"data-testid="inspector-duplicate-btn""#));
    assert!(html.contains(r#"data-testid="inspector-connected-edges""#));
    assert!(html.contains(r#"data-testid="ctx-duplicate""#));
    assert!(html.contains(r#"data-testid="ctx-connect""#));
    assert!(html.contains(r#"data-testid="ctx-add-connected""#));
    assert!(html.contains(r#"data-testid="ctx-disconnect-all""#));
  }

  #[test]
  fn ssr_renders_all_five_compact_context_menus_connected_edges_and_auto_layout() {
    let count_ctx_items = |html: &str| -> usize {
      let start = html
        .find(r#"data-testid="canvas-context-menu""#)
        .expect("context menu present");
      let end = html[start..]
        .find(r#"data-studio-command-dialog="true""#)
        .map(|off| start + off)
        .unwrap_or(html.len());
      html[start..end].matches(r#"role="menuitem""#).count()
    };

    // 1. Empty Canvas context menu (Flowchart exposes quick Decision/Database + Auto-Layout + Export).
    let empty_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Flowchart,
      initial_context_menu: Some(CanvasContextMenuState {
        client_x: 320.0,
        client_y: 260.0,
        svg_x: Some(320.0),
        svg_y: Some(260.0),
        entity: None,
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(empty_html.contains(r#"data-testid="ctx-add-node""#));
    assert!(empty_html.contains(r#"data-testid="ctx-add-decision""#));
    assert!(empty_html.contains(r#"data-testid="ctx-add-database""#));
    assert!(empty_html.contains(r#"data-testid="ctx-auto-layout""#));
    assert!(empty_html.contains(r#"data-testid="ctx-select-all""#));
    assert!(empty_html.contains(r#"data-testid="ctx-fit""#));
    assert!(empty_html.contains(r#"data-testid="ctx-copy-png""#));
    assert!(empty_html.contains(r#"data-testid="ctx-copy-svg""#));
    assert!(empty_html.contains(r#"data-testid="ctx-export""#));
    assert!(
      count_ctx_items(&empty_html) <= 12,
      "empty canvas context menu must stay compact (<= 12 items), got {}",
      count_ctx_items(&empty_html)
    );

    // 2. Single Node context menu + Inspector Connected Edges quick reverse/disconnect.
    let node_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Flowchart,
      initial_selected: Some(EntitySelection {
        id: "auth".to_owned(),
        kind: EntityKind::Node,
      }),
      initial_context_menu: Some(CanvasContextMenuState {
        client_x: 300.0,
        client_y: 200.0,
        svg_x: Some(300.0),
        svg_y: Some(200.0),
        entity: Some(EntitySelection {
          id: "auth".to_owned(),
          kind: EntityKind::Node,
        }),
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(node_html.contains(r#"data-testid="ctx-connect""#));
    assert!(node_html.contains(r#"data-testid="ctx-add-connected""#));
    assert!(node_html.contains(r#"data-testid="ctx-disconnect-all""#));
    assert!(node_html.contains(r#"data-testid="inspector-connected-edges""#));
    assert!(node_html.contains(r#"data-testid="btn-disconnect-edge-0""#));
    assert!(node_html.contains(r#"data-testid="btn-reverse-edge-0""#));
    assert!(node_html.contains(r#"data-testid="btn-disconnect-all-edges""#));
    assert!(
      count_ctx_items(&node_html) <= 12,
      "node context menu must stay compact (<= 12 items), got {}",
      count_ctx_items(&node_html)
    );

    // 3. Multi-Selected Nodes context menu.
    let multi_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Flowchart,
      initial_selected: Some(EntitySelection {
        id: "start".to_owned(),
        kind: EntityKind::Node,
      }),
      initial_multi_selected: vec!["start".to_owned(), "auth".to_owned(), "parse".to_owned()],
      initial_context_menu: Some(CanvasContextMenuState {
        client_x: 280.0,
        client_y: 220.0,
        svg_x: Some(280.0),
        svg_y: Some(220.0),
        entity: Some(EntitySelection {
          id: "auth".to_owned(),
          kind: EntityKind::Node,
        }),
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(multi_html.contains("3 Nodes Selected"));
    assert!(multi_html.contains(r#"data-testid="ctx-align-left""#));
    assert!(multi_html.contains(r#"data-testid="ctx-dist-h""#));
    assert!(multi_html.contains(r#"data-testid="ctx-auto-layout""#));
    assert!(multi_html.contains("Delete 3 Nodes"));
    assert!(
      count_ctx_items(&multi_html) <= 12,
      "multi-node context menu must stay compact (<= 12 items), got {}",
      count_ctx_items(&multi_html)
    );

    // 4. Edge context menu (compact, <= 12 items, includes Insert Node / Reverse / Disconnect).
    let edge_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Flowchart,
      initial_selected: Some(EntitySelection {
        id: "start->auth".to_owned(),
        kind: EntityKind::Edge,
      }),
      initial_context_menu: Some(CanvasContextMenuState {
        client_x: 340.0,
        client_y: 180.0,
        svg_x: Some(340.0),
        svg_y: Some(180.0),
        entity: Some(EntitySelection {
          id: "start->auth".to_owned(),
          kind: EntityKind::Edge,
        }),
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(edge_html.contains(r#"data-testid="ctx-insert-node""#));
    assert!(edge_html.contains(r#"data-testid="ctx-reverse-edge""#));
    assert!(edge_html.contains("Disconnect (Delete Edge)"));
    assert!(!edge_html.contains(r#"data-testid="ctx-color-blue""#));
    assert!(
      count_ctx_items(&edge_html) <= 12,
      "edge context menu must stay compact (<= 12 items), got {}",
      count_ctx_items(&edge_html)
    );

    // 5. Group / Layer / Outline context menu.
    let group_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Flowchart,
      initial_selected: Some(EntitySelection {
        id: "sg_pay".to_owned(),
        kind: EntityKind::Group,
      }),
      initial_context_menu: Some(CanvasContextMenuState {
        client_x: 120.0,
        client_y: 260.0,
        svg_x: None,
        svg_y: None,
        entity: Some(EntitySelection {
          id: "sg_pay".to_owned(),
          kind: EntityKind::Group,
        }),
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(group_html.contains("Group: sg_pay"));
    assert!(group_html.contains(r#"data-testid="ctx-add-node""#));
    assert!(group_html.contains(r#"data-testid="ctx-focus""#));
    assert!(group_html.contains(r#"data-testid="ctx-view-ir""#));
    assert!(
      count_ctx_items(&group_html) <= 12,
      "group context menu must stay compact (<= 12 items), got {}",
      count_ctx_items(&group_html)
    );
  }

  #[test]
  fn ssr_renders_multi_selection_inspector_and_multiple_highlight_rings() {
    let html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Flowchart,
      initial_multi_selected: vec!["start".to_owned(), "auth".to_owned(), "risk".to_owned()],
      ..StudioLaunchConfig::default()
    });
    assert!(html.contains(r#"data-testid="multi-selection-inspector""#));
    assert!(html.contains("3 nodes selected"));
    assert!(html.contains(r#"data-testid="align-left""#));
    assert!(html.contains(r#"data-testid="align-bottom""#));
    assert!(html.contains(r#"data-testid="distribute-h""#));
    assert!(html.contains(r#"data-testid="distribute-v""#));
    assert!(html.contains(r#"data-testid="batch-tone-blue""#));
    assert!(html.contains(r#"data-testid="batch-delete-btn""#));
    assert!(html.contains(r#"data-studio-highlight-id="start""#));
    assert!(html.contains(r#"data-studio-highlight-id="auth""#));
    assert!(html.contains(r#"data-studio-highlight-id="risk""#));
  }

  #[test]
  fn ssr_renders_pure_svg_minimap_when_toggled_open() {
    let closed_html = render_with_config(StudioLaunchConfig::default());
    assert!(
      closed_html.contains(r#"data-testid="tb-minimap""#),
      "bottom toolbar must render Minimap toggle"
    );
    assert!(
      !closed_html.contains(r#"data-testid="studio-minimap""#),
      "minimap must be collapsed by default"
    );

    let open_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Arch,
      initial_minimap_open: true,
      initial_selected: Some(EntitySelection {
        id: "ir_codec".to_owned(),
        kind: EntityKind::Node,
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(open_html.contains(r#"data-testid="studio-minimap""#));
    assert!(open_html.contains(r#"data-studio-minimap-svg="true""#));
    assert!(open_html.contains(r#"data-minimap-viewport="true""#));
    assert!(open_html.contains(r#"studio-minimap-node is-selected"#));
    assert!(
      !open_html.to_ascii_lowercase().contains("<foreignobject"),
      "minimap must remain pure SVG with zero foreignObject"
    );
  }

  #[test]
  fn ssr_renders_stage9_edge_and_node_semantics_members_columns_and_layout_controls() {
    // 1. UML Class: all 7 relationship chips (including `link`), multiplicity, context switcher,
    //    Quick Connect style, stereotype + attributes/methods editors, and Document Direction.
    let class_ws = StudioWorkspace::from_sample(BuiltInSample::Class).expect("load class");
    let class_edge = class_ws.rendered.scene.edges[0].key.clone();
    let class_node = class_ws.connectable_node_options()[0].0.clone();

    let class_edge_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Class,
      initial_selected: Some(EntitySelection {
        id: class_edge.clone(),
        kind: EntityKind::Edge,
      }),
      initial_context_menu: Some(CanvasContextMenuState {
        client_x: 260.0,
        client_y: 220.0,
        svg_x: Some(260.0),
        svg_y: Some(220.0),
        entity: Some(EntitySelection {
          id: class_edge,
          kind: EntityKind::Edge,
        }),
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(class_edge_html.contains(r#"data-testid="doc-layout-direction""#));
    assert!(class_edge_html.contains(r#"data-testid="doc-dir-lr""#));
    assert!(class_edge_html.contains(r#"data-testid="edge-semantics-card""#));
    for rk in ClassRelationKind::ALL {
      assert!(
        class_edge_html.contains(&format!(r#"data-testid="edge-class-kind-{}""#, rk.as_str())),
        "missing class relation chip for {}",
        rk.as_str()
      );
      assert!(
        class_edge_html.contains(&format!(r#"data-testid="ctx-edge-type-{}""#, rk.as_str())),
        "missing class relation context menu button for {}",
        rk.as_str()
      );
    }
    assert!(class_edge_html.contains(r#"data-testid="class-from-card-input""#));
    assert!(class_edge_html.contains(r#"data-testid="class-to-card-input""#));

    let class_node_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Class,
      initial_selected: Some(EntitySelection {
        id: class_node,
        kind: EntityKind::Node,
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(class_node_html.contains(r#"data-testid="node-class-stereotype""#));
    assert!(class_node_html.contains(r#"data-testid="class-attributes-editor""#));
    assert!(class_node_html.contains(r#"data-testid="class-methods-editor""#));
    assert!(class_node_html.contains(r#"data-testid="class-add-attr-input""#));
    assert!(class_node_html.contains(r#"data-testid="class-add-method-input""#));
    assert!(class_node_html.contains(r#"data-testid="inspector-connect-style""#));

    // 2. ER Schema: Crow's-Foot presets, from/to selects, identifying toggle, context switcher, and columns CRUD.
    let er_ws = StudioWorkspace::from_sample(BuiltInSample::Er).expect("load er");
    let er_edge = er_ws.rendered.scene.edges[0].key.clone();
    let er_node = er_ws.connectable_node_options()[0].0.clone();

    let er_edge_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Er,
      initial_selected: Some(EntitySelection {
        id: er_edge.clone(),
        kind: EntityKind::Edge,
      }),
      initial_context_menu: Some(CanvasContextMenuState {
        client_x: 260.0,
        client_y: 220.0,
        svg_x: Some(260.0),
        svg_y: Some(220.0),
        entity: Some(EntitySelection {
          id: er_edge,
          kind: EntityKind::Edge,
        }),
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(er_edge_html.contains(r#"data-testid="er-preset-1:1""#));
    assert!(er_edge_html.contains(r#"data-testid="er-preset-1:0..*""#));
    assert!(er_edge_html.contains(r#"data-testid="edge-visual-preview""#));
    assert!(er_edge_html.contains(r#"data-testid="edge-line-style-solid""#));
    assert!(er_edge_html.contains(r#"data-testid="edge-start-marker-er_one""#));
    assert!(er_edge_html.contains(r#"data-testid="edge-end-marker-er_zero_more""#));
    assert!(er_edge_html.contains(r#"data-testid="btn-toggle-more-start-markers""#));
    assert!(er_edge_html.contains(r#"data-testid="er-identifying-switch""#));
    assert!(er_edge_html.contains(r#"data-testid="ctx-edge-type-identifying""#));

    let er_node_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Er,
      initial_selected: Some(EntitySelection {
        id: er_node,
        kind: EntityKind::Node,
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(er_node_html.contains(r#"data-testid="er-columns-editor""#));
    assert!(er_node_html.contains(r#"data-testid="er-add-col-name""#));
    assert!(er_node_html.contains(r#"data-testid="er-add-col-type""#));

    // 3. UML Sequence: message kinds, activate/deactivate, autonumber, participant kind,
    //    AND hides inapplicable A* routing options (From Side, Outer Corridor, Waypoints).
    let seq_ws = StudioWorkspace::from_sample(BuiltInSample::Sequence).expect("load seq");
    let seq_edge = seq_ws.rendered.scene.labels[0].target_id.clone();
    let seq_node = seq_ws.connectable_node_options()[0].0.clone();

    let seq_edge_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Sequence,
      initial_selected: Some(EntitySelection {
        id: seq_edge.clone(),
        kind: EntityKind::Edge,
      }),
      initial_context_menu: Some(CanvasContextMenuState {
        client_x: 260.0,
        client_y: 220.0,
        svg_x: Some(260.0),
        svg_y: Some(220.0),
        entity: Some(EntitySelection {
          id: seq_edge,
          kind: EntityKind::Edge,
        }),
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(seq_edge_html.contains(r#"data-testid="doc-seq-autonumber""#));
    assert!(seq_edge_html.contains(r#"data-testid="edge-seq-kind-sync""#));
    assert!(seq_edge_html.contains(r#"data-testid="edge-seq-kind-async""#));
    assert!(seq_edge_html.contains(r#"data-testid="seq-activate-switch""#));
    assert!(seq_edge_html.contains(r#"data-testid="seq-deactivate-switch""#));
    assert!(!seq_edge_html.contains("Outer Corridor"));
    assert!(!seq_edge_html.contains("Manual Bend Waypoints"));
    assert!(!seq_edge_html.contains(r#"data-testid="ctx-corridor-right""#));

    let seq_node_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Sequence,
      initial_selected: Some(EntitySelection {
        id: seq_node,
        kind: EntityKind::Node,
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(seq_node_html.contains(r#"data-testid="node-seq-kind""#));

    // 4. Flowchart, Arch, State, Mindmap semantic controls spot checks.
    let flow_ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("load flow");
    let flow_edge = flow_ws.rendered.scene.edges[0].key.clone();
    let flow_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Flowchart,
      initial_selected: Some(EntitySelection {
        id: flow_edge,
        kind: EntityKind::Edge,
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(flow_html.contains(r#"data-testid="edge-kind-main""#));
    assert!(flow_html.contains(r#"data-testid="edge-bidirectional-switch""#));

    let arch_edge_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Arch,
      initial_selected: Some(EntitySelection {
        id: "e1".to_owned(),
        kind: EntityKind::Edge,
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(arch_edge_html.contains(r#"data-testid="arch-edge-step""#));

    let state_ws = StudioWorkspace::from_sample(BuiltInSample::State).expect("load state");
    let state_edge = state_ws.rendered.scene.edges[0].key.clone();
    let state_node = state_ws.connectable_node_options()[1].0.clone();
    let state_edge_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::State,
      initial_selected: Some(EntitySelection {
        id: state_edge,
        kind: EntityKind::Edge,
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(state_edge_html.contains(r#"data-testid="state-transition-action-input""#));
    let state_node_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::State,
      initial_selected: Some(EntitySelection {
        id: state_node,
        kind: EntityKind::Node,
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(state_node_html.contains(r#"data-testid="node-state-kind""#));
    assert!(state_node_html.contains(r#"data-testid="node-state-entry""#));

    let mm_node_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Mindmap,
      initial_selected: Some(EntitySelection {
        id: "b_ir".to_owned(),
        kind: EntityKind::Node,
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(mm_node_html.contains(r#"data-testid="doc-mindmap-layout""#));
    assert!(mm_node_html.contains(r#"data-testid="node-mm-side-left""#));
    assert!(mm_node_html.contains(r#"data-testid="node-mm-badge""#));
  }

  #[test]
  fn ssr_renders_visual_svg_connector_builder_and_svg_context_menu_across_all_seven_kinds() {
    let cases: Vec<(BuiltInSample, String, &[EdgeMarker], bool)> = vec![
      (
        BuiltInSample::Class,
        StudioWorkspace::from_sample(BuiltInSample::Class)
          .expect("class")
          .rendered
          .scene
          .edges[0]
          .key
          .clone(),
        &EdgeMarker::UML,
        false,
      ),
      (
        BuiltInSample::Er,
        StudioWorkspace::from_sample(BuiltInSample::Er)
          .expect("er")
          .rendered
          .scene
          .edges[0]
          .key
          .clone(),
        &EdgeMarker::ER_PRIMARY,
        true,
      ),
      (
        BuiltInSample::Sequence,
        StudioWorkspace::from_sample(BuiltInSample::Sequence)
          .expect("seq")
          .rendered
          .scene
          .labels[0]
          .target_id
          .clone(),
        &EdgeMarker::SEQUENCE_PRIMARY,
        true,
      ),
      (
        BuiltInSample::Flowchart,
        StudioWorkspace::from_sample(BuiltInSample::Flowchart)
          .expect("flow")
          .rendered
          .scene
          .edges[0]
          .key
          .clone(),
        &EdgeMarker::GENERAL,
        false,
      ),
      (
        BuiltInSample::Arch,
        "e1".to_owned(),
        &EdgeMarker::GENERAL,
        false,
      ),
      (
        BuiltInSample::State,
        StudioWorkspace::from_sample(BuiltInSample::State)
          .expect("state")
          .rendered
          .scene
          .edges[0]
          .key
          .clone(),
        &EdgeMarker::GENERAL,
        false,
      ),
      (
        BuiltInSample::Mindmap,
        {
          let ws = StudioWorkspace::from_sample(BuiltInSample::Mindmap).expect("mm");
          match &ws.doc.diagram {
            specdraw_core::ir::Diagram::Mindmap(mm) => specdraw_core::ir::deterministic_edge_key(
              mm.relations[0].id.as_deref(),
              &mm.relations[0].from,
              &mm.relations[0].to,
              0,
            ),
            _ => unreachable!(),
          }
        },
        &EdgeMarker::GENERAL,
        false,
      ),
    ];

    for (sample, edge_key, primary_markers, has_more_toggle) in cases {
      let html = render_with_config(StudioLaunchConfig {
        initial_sample: sample,
        initial_selected: Some(EntitySelection {
          id: edge_key.clone(),
          kind: EntityKind::Edge,
        }),
        initial_context_menu: Some(CanvasContextMenuState {
          client_x: 260.0,
          client_y: 220.0,
          svg_x: Some(260.0),
          svg_y: Some(220.0),
          entity: Some(EntitySelection {
            id: edge_key.clone(),
            kind: EntityKind::Edge,
          }),
        }),
        ..StudioLaunchConfig::default()
      });
      let kind_name = sample.id();
      assert!(
        html.contains(r#"data-testid="edge-visual-preview""#),
        "{kind_name}: missing live SVG connector preview"
      );
      assert!(
        html.contains(r#"data-testid="edge-visual-badge""#),
        "{kind_name}: missing semantic visual badge"
      );
      assert!(
        html.contains(r#"data-testid="btn-swap-edge-markers""#),
        "{kind_name}: missing swap start/end markers button"
      );
      for ls in EdgeLineStyle::ALL {
        assert!(
          html.contains(&format!(r#"data-testid="edge-line-style-{}""#, ls.as_str())),
          "{kind_name}: missing SVG line style button {}",
          ls.as_str()
        );
      }
      for mk in primary_markers {
        assert!(
          html.contains(&format!(
            r#"data-testid="edge-start-marker-{}""#,
            mk.as_str()
          )),
          "{kind_name}: missing start SVG marker button {}",
          mk.as_str()
        );
        assert!(
          html.contains(&format!(r#"data-testid="edge-end-marker-{}""#, mk.as_str())),
          "{kind_name}: missing end SVG marker button {}",
          mk.as_str()
        );
      }
      assert_eq!(
        html.contains(r#"data-testid="btn-toggle-more-start-markers""#),
        has_more_toggle,
        "{kind_name}: unexpected +Arrows toggle presence"
      );
      // Verify mirrored left-side SVG orientation on Start buttons & inline SVG context menu icons.
      assert!(
        html.contains(r#"class="studio-connector-group""#),
        "{kind_name}: missing grouped connector sections"
      );
      assert!(
        html.contains(r#"class="studio-step-pill""#)
          && html.contains(r#"class="studio-connector-value-pill""#)
          && html.contains(r#"class="studio-connector-ends-bar""#)
          && html.contains("At start:")
          && html.contains("At end:"),
        "{kind_name}: missing high-visibility step/value/endpoint prompts"
      );
      assert!(
        html.contains("translate(38 0) scale(-1 1)"),
        "{kind_name}: start marker icons must be horizontally mirrored to point left"
      );
      assert!(
        html.contains(r#"class="studio-ctx-mini-svg""#),
        "{kind_name}: edge context menu must render inline SVG mini connectors"
      );
      assert!(
        !html.contains(r#"class="studio-edge-glyph""#),
        "{kind_name}: edge presets/menu should no longer use text-only Unicode glyphs"
      );
      assert!(
        !html.to_ascii_lowercase().contains("<foreignobject"),
        "{kind_name}: must remain pure SVG with zero foreignObject"
      );
    }
  }

  #[test]
  fn ssr_renders_stage10_mermaid_enhance_toggle_and_flowchart_arch_upgrade_control() {
    let mmd_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Flowchart,
      initial_mermaid_open: true,
      ..StudioLaunchConfig::default()
    });
    assert!(mmd_html.contains(r#"data-testid="mermaid-enhance-card""#));
    assert!(mmd_html.contains(r#"data-testid="mermaid-enhance-switch""#));
    assert!(mmd_html.contains("SpecDraw Auto-Enhance"));
    assert!(mmd_html.contains(r#"data-testid="flowchart-upgrade-arch-card""#));
    assert!(mmd_html.contains(r#"data-testid="btn-convert-flowchart-to-arch""#));
    assert!(mmd_html.contains("Upgrade to Arch"));
    assert!(!mmd_html.to_ascii_lowercase().contains("<foreignobject"));

    // Non-flowchart diagrams must not show the Flowchart -> Arch upgrade card.
    for sample in [
      BuiltInSample::Arch,
      BuiltInSample::Sequence,
      BuiltInSample::Class,
      BuiltInSample::Er,
      BuiltInSample::State,
      BuiltInSample::Mindmap,
    ] {
      let html = render_with_config(StudioLaunchConfig {
        initial_sample: sample,
        ..StudioLaunchConfig::default()
      });
      assert!(
        !html.contains(r#"data-testid="btn-convert-flowchart-to-arch""#),
        "{:?}: non-flowchart should not render flowchart-to-arch upgrade button",
        sample
      );
    }
  }

  #[test]
  fn ssr_renders_lint_quickfixes_singular_badge_mermaid_layout_and_custom_code_font_prefs() {
    let wide_flow_yaml = r#"
version: "0.1"
meta:
  title: "Wide Horizontal Flow"
diagram:
  kind: "flowchart"
  direction: "lr"
  nodes:
    - { id: "n1", label: "Step 1" }
    - { id: "n2", label: "Step 2" }
    - { id: "n3", label: "Step 3" }
    - { id: "n4", label: "Step 4" }
    - { id: "n5", label: "Step 5" }
    - { id: "n6", label: "Step 6" }
  edges:
    - { from: "n1", to: "n2" }
    - { from: "n2", to: "n3" }
    - { from: "n3", to: "n4" }
    - { from: "n4", to: "n5" }
    - { from: "n5", to: "n6" }
"#;
    let lint_html = render_with_config(StudioLaunchConfig {
      initial_source: Some(wide_flow_yaml.to_owned()),
      initial_right_tab: Some("lint".to_owned()),
      ..StudioLaunchConfig::default()
    });
    assert!(
      lint_html.contains("1 warning") && !lint_html.contains("1 warnings"),
      "single warning badge must use singular grammar"
    );
    assert!(lint_html.contains("AspectRatioOutOfRange"));
    assert!(
      lint_html.contains(r#"class="studio-inline-code">direction</code>"#)
        && !lint_html.contains("`direction`"),
      "lint suggestion backticks must render as inline <code> pills"
    );
    assert!(
      lint_html.contains(r#"data-testid="btn-lint-quickfix-direction""#)
        && lint_html.contains("Switch to TB")
        && lint_html.contains(r#"data-testid="btn-lint-quickfix-arch""#)
        && lint_html.contains("Upgrade to Arch"),
      "AspectRatioOutOfRange on wide LR flowchart must expose Switch to TB and Upgrade to Arch quick-fixes"
    );

    let font_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Arch,
      initial_left_tab: Some("source".to_owned()),
      initial_right_tab: Some("theme".to_owned()),
      initial_mermaid_open: true,
      initial_settings_open: true,
      initial_editor_prefs: Some(StudioPreferences {
        locale: LocalePreference::En,
        font_preset: CodeFontPreset::Custom,
        custom_font_family: "Monaco".to_owned(),
        font_size_px: 14,
        ..StudioPreferences::default()
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(
      font_html.contains(r#"data-testid="studio-settings-dialog""#)
        && font_html.contains(r#"data-testid="btn-open-settings""#)
        && font_html.contains(r#"data-testid="btn-theme-open-settings""#),
      "Settings dialog, topbar gear button, and Theme quick-link must all render cleanly"
    );
    assert!(
      font_html.contains(r#"data-testid="studio-editor-prefs-css""#)
        && font_html.contains(":root { --studio-code-font: 'Monaco', 'Maple Mono CN'")
        && font_html.contains("--studio-code-size: 14px; --studio-code-line-height: 22px; }"),
      "reactive :root style tag must propagate code font and size globally to sibling dialogs (e.g. Mermaid import)"
    );
    let shell_idx = font_html
      .find(r#"data-studio-root="true""#)
      .expect("studio root");
    let shell_tag =
      &font_html[shell_idx.saturating_sub(240)..(shell_idx + 240).min(font_html.len())];
    assert!(
      font_html.contains("--studio-code-font: &#x27;Monaco&#x27;, &#x27;Maple Mono CN&#x27;")
        || font_html.contains("--studio-code-font: &#39;Monaco&#39;, &#39;Maple Mono CN&#39;")
        || font_html.contains("--studio-code-font: &apos;Monaco&apos;, &apos;Maple Mono CN&apos;")
        || font_html.contains("--studio-code-font: 'Monaco', 'Maple Mono CN'"),
      "studio root must propagate custom code font CSS variable; got: {shell_tag}"
    );
    assert!(
      font_html.contains("--studio-code-size: 14px; --studio-code-line-height: 22px;"),
      "studio root must propagate integer code size and line-height CSS variables"
    );
    assert!(font_html.contains(r#"data-testid="tb-ir-font-settings""#));
    assert!(font_html.contains(r#"data-testid="code-editor-font-section""#));
    assert!(font_html.contains(r#"data-testid="select-code-font""#));
    assert!(font_html.contains(r#"data-testid="input-custom-code-font""#));
    assert!(font_html.contains(r#"data-testid="btn-code-font-dec""#));
    assert!(font_html.contains(r#"data-testid="btn-code-font-inc""#));
    assert!(
      font_html.contains(r#"data-testid="code-font-size-value""#) && font_html.contains("14px")
    );
    assert!(font_html.contains(r#"data-testid="code-font-preview""#));
    assert!(
      font_html.contains("max-w-xl")
        && font_html.contains("whitespace-nowrap")
        && font_html.contains("studio-mermaid-enhance-row"),
      "Mermaid dialog must render widened max-w-xl layout with non-wrapping title and spacious enhance row"
    );
    assert!(
      font_html.contains(r#"class="studio-code-host is-mermaid""#)
        && font_html.contains(r#"data-testid="studio-mermaid-highlight""#)
        && font_html.contains(r#"<span class="hl-key">flowchart</span>"#)
        && font_html.contains(r#"<span class="hl-num">==&gt;</span>"#),
      "Mermaid dialog must render syntax-highlighted code layer and synchronized line gutter"
    );
  }

  #[test]
  fn ssr_renders_bilingual_zh_cn_ui_settings_modal_and_appearance_decoupling() {
    // 1. Full Simplified Chinese shell, menus, sidebar, tabs, toolbar, status bar, and all modals.
    let zh_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Arch,
      initial_settings_open: true,
      initial_mermaid_open: true,
      initial_new_dialog_open: true,
      initial_shortcuts_open: true,
      initial_unsaved_guard_open: true,
      initial_context_menu: Some(CanvasContextMenuState {
        client_x: 320.0,
        client_y: 260.0,
        svg_x: Some(320.0),
        svg_y: Some(260.0),
        entity: None,
      }),
      initial_editor_prefs: Some(StudioPreferences {
        locale: LocalePreference::ZhCn,
        appearance: UiAppearance::FollowDocument,
        ..StudioPreferences::default()
      }),
      ..StudioLaunchConfig::default()
    });

    // Accessibility lang attribute & chrome metadata.
    assert!(
      zh_html.contains(r#"lang="zh-CN""#)
        && zh_html.contains(r#"data-ui-locale="zh-CN""#)
        && zh_html.contains(r#"data-ui-chrome="light""#)
        && zh_html.contains(":root { color-scheme: light; }"),
      "zh-CN shell must expose lang=zh-CN, data-ui-locale, and follow-document light chrome"
    );

    // Topbar, menus, left/right panes, bottom toolbar, and status bar in zh-CN.
    for expected in [
      "文件",
      "编辑",
      "视图",
      "主题",
      "新建",
      "导入 Mermaid",
      "搜索",
      "架构图",
      "0 告警",
      "深色",
      "大纲",
      "检查器",
      "质检",
      "导出",
      "+ 节点",
      "自动重排",
      "撤销",
      "重做",
      "流动：悬停",
      "适配",
      "导览",
      "格式：YAML",
      "监听：示例模式",
      "纯标准 SVG · 零 foreignObject",
    ] {
      assert!(
        zh_html.contains(expected),
        "zh-CN workbench must render localized string: {expected}"
      );
    }

    // Settings dialog 4 groups in zh-CN.
    for expected in [
      r#"data-testid="studio-settings-dialog""#,
      r#"data-testid="settings-group-general""#,
      r#"data-testid="code-editor-font-section""#,
      r#"data-testid="settings-group-canvas""#,
      r#"data-testid="settings-group-export""#,
      "常规",
      "界面语言",
      "窗口外观",
      "跟随当前图表主题",
      "浅色界面",
      "深色界面",
      "代码编辑器",
      "代码字体（IR 与 Mermaid）",
      "字号大小",
      "IR 编辑自动渲染",
      "画布与导入",
      "显示画布点阵网格",
      "默认连线流动模式",
      "Mermaid 导入自动美学强化",
      "导出与数据",
      "默认 PNG 导出倍率",
      "默认导出主题包",
      "配置文件路径",
    ] {
      assert!(
        zh_html.contains(expected),
        "zh-CN Settings dialog missing expected group/control: {expected}"
      );
    }

    // All other modals & context menu in zh-CN.
    for expected in [
      "画布操作",
      "在此处添加节点",
      "自动重排图表",
      "拷贝 PNG 图片",
      "导入 Mermaid 代码",
      "新建图表",
      "7 套零告警起步模板",
      "存在未保存的修改",
      "不保存并继续",
      "保存并继续",
      "快捷键速查",
      "应用设置",
    ] {
      assert!(
        zh_html.contains(expected),
        "zh-CN overlay/dialog missing expected string: {expected}"
      );
    }

    // Structural redlines: Settings modal outside workbench & transform container, zero foreignObject, zero backdrop-filter.
    let workbench_pos = zh_html
      .find(r#"data-studio-workbench="true""#)
      .expect("workbench marker");
    let transform_pos = zh_html
      .find(r#"data-studio-transform="true""#)
      .expect("transform marker");
    let settings_pos = zh_html
      .find(r#"data-testid="studio-settings-dialog""#)
      .expect("settings dialog marker");
    assert!(
      settings_pos > workbench_pos && settings_pos > transform_pos,
      "Settings dialog must be mounted strictly outside ResizablePanelGroup and canvas Transform container"
    );
    assert!(
      !zh_html.to_ascii_lowercase().contains("<foreignobject"),
      "zh-CN render must remain pure SVG with zero foreignObject"
    );
    assert!(
      !STUDIO_CSS.contains("backdrop-filter"),
      "studio.css must not regress with high-GPU-cost backdrop-filter"
    );

    // 2. Bilingual Command Palette (`⌘K`) matches both Chinese queries and English fuzzy aliases.
    let cmd_zh_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Arch,
      initial_command_open: true,
      initial_command_query: Some("设置".to_owned()),
      initial_editor_prefs: Some(StudioPreferences {
        locale: LocalePreference::ZhCn,
        ..StudioPreferences::default()
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(
      cmd_zh_html.contains(r#"data-testid="cmd-action-cmd-settings""#)
        && cmd_zh_html.contains("打开应用设置（语言、外观与字体）…"),
      "zh-CN command palette must find Settings via Chinese query '设置'"
    );

    let cmd_alias_html = render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Arch,
      initial_command_open: true,
      initial_command_query: Some("expng".to_owned()),
      initial_editor_prefs: Some(StudioPreferences {
        locale: LocalePreference::ZhCn,
        ..StudioPreferences::default()
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(
      cmd_alias_html.contains(r#"data-testid="cmd-action-cmd-export-png-as""#),
      "zh-CN command palette must still match English fuzzy alias 'expng'"
    );

    // 3. Localized Lint diagnostics preserve original English DiagnosticCode badge alongside zh-CN guidance & quick-fixes.
    let wide_flow_yaml = r#"
version: "0.1"
meta:
  title: "Wide Horizontal Flow"
diagram:
  kind: "flowchart"
  direction: "lr"
  nodes:
    - { id: "n1", label: "Step 1" }
    - { id: "n2", label: "Step 2" }
    - { id: "n3", label: "Step 3" }
    - { id: "n4", label: "Step 4" }
    - { id: "n5", label: "Step 5" }
    - { id: "n6", label: "Step 6" }
  edges:
    - { from: "n1", to: "n2" }
    - { from: "n2", to: "n3" }
    - { from: "n3", to: "n4" }
    - { from: "n4", to: "n5" }
    - { from: "n5", to: "n6" }
"#;
    let zh_lint_html = render_with_config(StudioLaunchConfig {
      initial_source: Some(wide_flow_yaml.to_owned()),
      initial_right_tab: Some("lint".to_owned()),
      initial_editor_prefs: Some(StudioPreferences {
        locale: LocalePreference::ZhCn,
        ..StudioPreferences::default()
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(
      zh_lint_html.contains("1 条警告")
        && zh_lint_html.contains("AspectRatioOutOfRange")
        && zh_lint_html.contains("画布长宽比失衡")
        && zh_lint_html.contains(r#"class="studio-inline-code">direction</code>"#)
        && zh_lint_html.contains(r#"data-testid="btn-lint-quickfix-direction""#)
        && zh_lint_html.contains("切换为 TB")
        && zh_lint_html.contains(r#"data-testid="btn-lint-quickfix-arch""#)
        && zh_lint_html.contains("升格为架构图"),
      "zh-CN Lint tab must localize guidance and quick-fixes while preserving English DiagnosticCode badge"
    );

    // 4. Window chrome appearance decoupling: Light document + Dark chrome, and Dark document + Light chrome.
    let academic_light_yaml = r#"
version: "0.1"
meta:
  title: "Academic Light Paper"
theme:
  preset: "academic"
diagram:
  kind: "flowchart"
  direction: "tb"
  nodes:
    - { id: "a", label: "Input" }
    - { id: "b", label: "Output" }
  edges:
    - { from: "a", to: "b" }
"#;
    let light_doc_dark_chrome = render_with_config(StudioLaunchConfig {
      initial_source: Some(academic_light_yaml.to_owned()),
      initial_editor_prefs: Some(StudioPreferences {
        locale: LocalePreference::En,
        appearance: UiAppearance::Dark,
        ..StudioPreferences::default()
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(
      light_doc_dark_chrome.contains(r#"data-ui-chrome="dark""#)
        && light_doc_dark_chrome.contains(":root { color-scheme: dark; }")
        && light_doc_dark_chrome.contains(r##"fill="#FFFFFF""##),
      "UiAppearance::Dark must render dark Studio chrome while preserving the Academic light diagram canvas"
    );

    let blueprint_dark_yaml = r#"
version: "0.1"
meta:
  title: "Blueprint Dark Schematic"
theme:
  preset: "blueprint"
diagram:
  kind: "flowchart"
  direction: "tb"
  nodes:
    - { id: "a", label: "Sensor" }
    - { id: "b", label: "Actuator" }
  edges:
    - { from: "a", to: "b" }
"#;
    let dark_doc_light_chrome = render_with_config(StudioLaunchConfig {
      initial_source: Some(blueprint_dark_yaml.to_owned()),
      initial_editor_prefs: Some(StudioPreferences {
        locale: LocalePreference::ZhCn,
        appearance: UiAppearance::Light,
        ..StudioPreferences::default()
      }),
      ..StudioLaunchConfig::default()
    });
    assert!(
      dark_doc_light_chrome.contains(r#"data-ui-chrome="light""#)
        && dark_doc_light_chrome.contains(":root { color-scheme: light; }")
        && dark_doc_light_chrome.contains(r##"fill="#08203E""##),
      "UiAppearance::Light must render light Studio chrome while preserving the Blueprint dark diagram canvas"
    );
  }
}
