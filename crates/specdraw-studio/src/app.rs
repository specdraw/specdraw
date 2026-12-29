//! Dioxus 0.7 + `dioxus-shadcn` 3-pane Desktop Studio root workbench shell.
//!
//! Architectural invariants enforced here:
//! - Pure standard SVG preview (zero `<foreignObject>`) with bundled SIL OFL 1.1
//!   `@font-face` rules so `WKWebView` matches CLI `resvg`/`svg2pdf` to `<= 1.06 px`.
//! - Thin WebView JS viewport controller (`assets/viewport.js`) running pan,
//!   wheel-zoom, and node-drag preview with `setPointerCapture` + `rAF` + CSS
//!   `transform: matrix(...)` and **zero per-frame Rust IPC**.
//! - Modular `#[component]` panes under `crate::ui` backed by a `Copy`
//!   `StudioCtx` so typing in dialogs, sidebars, or inspectors never re-renders
//!   unrelated panes or hidden tabs.
//! - All floating overlays (`ContextMenu`, `Dialog`/`Command`, `AlertDialog`,
//!   `SonnerViewport`) are strictly mounted **outside** `ResizablePanelGroup`
//!   (`overflow-hidden`) and outside the canvas CSS Transform container.

use std::path::PathBuf;
use std::time::Duration;

use dioxus::document::Eval;
use dioxus::prelude::*;
use dioxus_shadcn::{
  LayoutOrientation, ResizableHandle, ResizablePanel, ResizablePanelGroup, ResizablePanelState,
  SonnerClose, SonnerContent, SonnerDescription, SonnerIcon, SonnerPlacement, SonnerTitle,
  SonnerToast, SonnerViewport, ThemeController, resizable_resize_pair,
};
use specdraw_core::ir::{ErKeyKind, Visibility};

use crate::i18n::{self, UiLocale};
use crate::open_queue::OpenFileQueue;
use crate::preferences::{
  LocalePreference, StudioPreferences, default_preferences_store_path, detect_system_locale,
  load_studio_preferences_from,
};
use crate::recent::{default_recent_store_path, load_recent_files_from, record_recent_file};
use crate::state::{
  EdgeSemantics, EntityKind, ExportArtifact, NoticeLevel, ReloadOutcome, StudioNotice,
  default_expanded_outline_ids,
};
use crate::ui::canvas::StudioCanvasPane;
use crate::ui::context_menu::CanvasContextMenuOverlay;
use crate::ui::dialogs::{
  AboutDialog, CommandPaletteDialog, MermaidImportDialog, NewDiagramDialog, ShortcutsDialog,
  UnsavedGuardDialog,
};
use crate::ui::inspector::StudioRightPane;
use crate::ui::settings::SettingsDialog;
use crate::ui::sidebar::StudioSidebar;
use crate::ui::topbar::{StudioStatusBar, StudioTopbar};
#[allow(unused_imports)]
use crate::ui::widgets::*;
use crate::ui::{
  DEFAULT_VIEWPORT_H, DEFAULT_VIEWPORT_W, MERMAID_SAMPLE_FLOW, PendingReplaceAction, STAGE_ID,
  StudioCtx,
};
use crate::viewport::{
  ALIGN_SNAP_TOL, FREE_DRAG_GRID_STEP, ViewportCommand, ViewportEvent, viewport_eval_script,
};
use crate::watcher::{FileWatcher, WatchEvent};

pub use crate::ui::{CanvasContextMenuState, StudioLaunchConfig};

/// Root Desktop Studio Dioxus 0.7 component.
#[component]
pub fn StudioApp(#[props(default)] config: StudioLaunchConfig) -> Element {
  let open_queue = try_use_context::<OpenFileQueue>();
  let open_queue_for_cold_start = open_queue.clone();
  let cfg_for_hook = config.clone();
  let initial_config = use_hook(move || {
    let mut cfg = cfg_for_hook;
    if cfg.initial_file.is_none()
      && cfg.initial_source.is_none()
      && let Some(queued_path) = open_queue_for_cold_start
        .as_ref()
        .and_then(OpenFileQueue::try_pop)
    {
      cfg.initial_file = Some(queued_path);
    }
    cfg
  });
  let init_cfg_for_ws = initial_config.clone();
  let mut workspace = use_signal(move || init_workspace(&init_cfg_for_ws));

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
  let editor_prefs = use_signal(move || {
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
  let custom_font_css = use_signal(move || {
    if let Some(icon_dir) = editor_prefs.peek().custom_icon_dir_path() {
      let _ = workspace.write().set_custom_icon_dir(Some(&icon_dir));
    }
    if let Some(font_dir) = editor_prefs.peek().custom_font_dir_path()
      && workspace
        .write()
        .set_custom_font_dir(Some(&font_dir))
        .is_ok()
      && let Ok((css, _)) = crate::fonts::build_custom_font_face_css(&font_dir)
    {
      return css;
    }
    String::new()
  });

  let mut left_size = use_signal(|| 22.0_f64);
  let mut center_size = use_signal(|| 52.0_f64);
  let mut right_size = use_signal(|| 26.0_f64);
  let initial_left_col = config.initial_left_collapsed;
  let initial_right_col = config.initial_right_collapsed;
  let left_collapsed = use_signal(move || initial_left_col);
  let right_collapsed = use_signal(move || initial_right_col);
  let zen_restore = use_signal(|| Option::<(bool, bool)>::None);

  let initial_ltab = config
    .initial_left_tab
    .clone()
    .unwrap_or_else(|| "outline".to_owned());
  let left_tab = use_signal(move || initial_ltab);
  let initial_rtab = config
    .initial_right_tab
    .clone()
    .unwrap_or_else(|| "inspector".to_owned());
  let right_tab = use_signal(move || initial_rtab);
  let show_grid = use_signal(move || editor_prefs.peek().show_grid);
  let initial_minimap = config.initial_minimap_open;
  let minimap_open = use_signal(move || initial_minimap);
  let flow_mode = use_signal(move || editor_prefs.peek().default_flow_mode);
  let outline_query = use_signal(String::new);
  let stage_size = use_signal(|| (DEFAULT_VIEWPORT_W, DEFAULT_VIEWPORT_H));
  let has_initial_fit = use_signal(|| false);

  let editor_draft = use_signal(move || workspace.peek().raw_source.clone());
  let last_synced_source = use_signal(move || workspace.peek().raw_source.clone());
  let auto_apply = use_signal(move || editor_prefs.peek().auto_apply_ir);
  let auto_apply_seq = use_signal(|| 0_u64);
  let connect_target = use_signal(String::new);
  let connect_label = use_signal(String::new);
  let connect_style = use_signal(String::new);

  let (init_from_card, init_to_card, init_state_action) = {
    let ws = workspace.peek();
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
  let edge_from_card_draft = use_signal(move || init_from_card);
  let edge_to_card_draft = use_signal(move || init_to_card);
  let edge_state_action_draft = use_signal(move || init_state_action);
  let last_synced_edge_extra = use_signal(|| {
    let ws = workspace.peek();
    ws.selected
      .as_ref()
      .filter(|s| s.kind == EntityKind::Edge)
      .and_then(|s| {
        ws.edge_semantics(&s.id)
          .map(|sem| (s.id.clone(), edge_extra_text_tuple(&sem)))
      })
  });

  let (init_state_entry, init_state_exit, init_mm_badge) = {
    let ws = workspace.peek();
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
  let node_state_entry_draft = use_signal(move || init_state_entry);
  let node_state_exit_draft = use_signal(move || init_state_exit);
  let node_mm_badge_draft = use_signal(move || init_mm_badge);
  let last_synced_node_extra = use_signal(|| {
    let ws = workspace.peek();
    ws.selected
      .as_ref()
      .filter(|s| s.kind == EntityKind::Node)
      .and_then(|s| {
        ws.node_semantics(&s.id)
          .map(|sem| (s.id.clone(), node_extra_text_tuple(&sem)))
      })
  });
  let new_attr_vis = use_signal(|| Visibility::Private);
  let new_attr_name = use_signal(String::new);
  let new_method_vis = use_signal(|| Visibility::Public);
  let new_method_name = use_signal(String::new);
  let new_er_col_key = use_signal(|| Option::<ErKeyKind>::None);
  let new_er_col_name = use_signal(String::new);
  let new_er_col_type = use_signal(|| "varchar".to_owned());
  let show_more_start_markers = use_signal(|| false);
  let show_more_end_markers = use_signal(|| false);

  let doc_title_draft = use_signal(move || workspace.peek().doc.meta.title.clone());
  let last_synced_doc_title = use_signal(move || workspace.peek().doc.meta.title.clone());
  let (initial_entity_label, initial_entity_subtitle) = {
    let ws = workspace.peek();
    match ws.selected.as_ref().and_then(|s| ws.entity_text_fields(s)) {
      Some(f) => (f.primary, f.secondary.unwrap_or_default()),
      None => (String::new(), String::new()),
    }
  };
  let entity_label_draft = use_signal(move || initial_entity_label);
  let entity_subtitle_draft = use_signal(move || initial_entity_subtitle);
  let last_synced_entity_text = use_signal(|| {
    let ws = workspace.peek();
    ws.selected.as_ref().and_then(|s| {
      ws.entity_text_fields(s)
        .map(|f| (s.id.clone(), s.kind, f.primary, f.secondary))
    })
  });
  let ime_composing = use_signal(|| false);
  let expanded_outline =
    use_signal(move || default_expanded_outline_ids(&workspace.peek().outline));

  let initial_ctx = config.initial_context_menu.clone();
  let context_menu = use_signal(move || initial_ctx);
  let initial_cmd_open = config.initial_command_open;
  let command_open = use_signal(move || initial_cmd_open);
  let initial_cmd_query = config.initial_command_query.clone().unwrap_or_default();
  let command_query = use_signal(move || initial_cmd_query);
  let initial_mmd_open = config.initial_mermaid_open;
  let mermaid_open = use_signal(move || initial_mmd_open);
  let mermaid_draft = use_signal(|| MERMAID_SAMPLE_FLOW.to_owned());
  let mermaid_enhance = use_signal(move || editor_prefs.peek().mermaid_auto_enhance);
  let import_target = use_signal(|| specdraw_core::import::ImportTargetKind::Auto);
  let mermaid_error = use_signal(|| Option::<String>::None);
  let initial_new_open = config.initial_new_dialog_open;
  let new_dialog_open = use_signal(move || initial_new_open);
  let initial_unsaved_open = config.initial_unsaved_guard_open;
  let pending_replace =
    use_signal(move || initial_unsaved_open.then_some(PendingReplaceAction::OpenNewDialog));
  let initial_shortcuts_open = config.initial_shortcuts_open;
  let shortcuts_open = use_signal(move || initial_shortcuts_open);
  let initial_settings_open = config.initial_settings_open;
  let settings_open = use_signal(move || initial_settings_open);
  let initial_about_open = config.initial_about_open;
  let about_open = use_signal(move || initial_about_open);
  let initial_drop_open = config.initial_drop_overlay_open;
  let mut file_drop_active = use_signal(move || initial_drop_open);
  let mut file_drag_depth = use_signal(|| 0_u32);

  let recent_store_path: Option<PathBuf> = if cfg!(test) || config.initial_recent_files.is_some() {
    None
  } else {
    default_recent_store_path()
  };
  let initial_recent_seed = initial_config.initial_recent_files.clone();
  let initial_file_for_recent = workspace.peek().file_path.clone();
  let store_for_init = recent_store_path.clone();
  let recent_files = use_signal(move || {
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

  let export_dir = use_signal(move || {
    workspace
      .peek()
      .default_export_dir()
      .to_string_lossy()
      .into_owned()
  });
  let export_svg = use_signal(|| true);
  let export_png = use_signal(|| true);
  let export_pdf = use_signal(|| true);
  let export_pptx = use_signal(|| false);
  let export_scale = use_signal(move || f32::from(editor_prefs.peek().default_png_scale));
  let export_themes = use_signal(move || editor_prefs.peek().default_export_themes);
  let last_exports = use_signal(Vec::<ExportArtifact>::new);
  let initial_export_busy = config.initial_export_in_progress.clone();
  let export_in_progress = use_signal(move || initial_export_busy);
  let notice_seq = use_signal(|| 1_u64);
  let mut notices = use_signal(Vec::<StudioNotice>::new);
  let viewport_channel: Signal<Option<Eval>> = use_signal(|| None);

  let mut ctx = use_context_provider(move || StudioCtx {
    workspace,
    system_locale,
    editor_prefs,
    prefs_store_sig,
    custom_font_css,
    left_collapsed,
    right_collapsed,
    zen_restore,
    left_tab,
    right_tab,
    show_grid,
    minimap_open,
    flow_mode,
    outline_query,
    stage_size,
    has_initial_fit,
    editor_draft,
    last_synced_source,
    auto_apply,
    auto_apply_seq,
    connect_target,
    connect_label,
    connect_style,
    edge_from_card_draft,
    edge_to_card_draft,
    edge_state_action_draft,
    last_synced_edge_extra,
    node_state_entry_draft,
    node_state_exit_draft,
    node_mm_badge_draft,
    last_synced_node_extra,
    new_attr_vis,
    new_attr_name,
    new_method_vis,
    new_method_name,
    new_er_col_key,
    new_er_col_name,
    new_er_col_type,
    show_more_start_markers,
    show_more_end_markers,
    doc_title_draft,
    last_synced_doc_title,
    entity_label_draft,
    entity_subtitle_draft,
    last_synced_entity_text,
    ime_composing,
    expanded_outline,
    context_menu,
    command_open,
    command_query,
    mermaid_open,
    mermaid_draft,
    mermaid_enhance,
    import_target,
    mermaid_error,
    new_dialog_open,
    pending_replace,
    shortcuts_open,
    settings_open,
    about_open,
    file_drop_active,
    file_drag_depth,
    recent_files,
    recent_store_sig,
    export_dir,
    export_svg,
    export_png,
    export_pdf,
    export_pptx,
    export_scale,
    export_themes,
    last_exports,
    export_in_progress,
    notice_seq,
    notices,
    viewport_channel,
  });

  // Mount thin WebView JS viewport controller once (uses `.peek()` so it never re-stacks).
  use_effect(move || {
    let mut eval = dioxus::document::eval(&viewport_eval_script());
    let init_cmd = {
      let ws = ctx.workspace.peek();
      ViewportCommand::Init {
        stage_id: STAGE_ID.to_owned(),
        camera: ws.camera,
        grid_step: FREE_DRAG_GRID_STEP,
        snap_tol: ALIGN_SNAP_TOL,
        peers: ws.peer_node_boxes(),
      }
    };
    let _ = eval.send(init_cmd);
    ctx.viewport_channel.set(Some(eval));

    spawn(async move {
      while let Ok(ev) = eval.recv::<ViewportEvent>().await {
        ctx.handle_viewport_event(ev);
      }
    });
  });

  // Keep inline IR editor & Inspector rename drafts synchronized whenever workspace updates.
  use_effect(move || {
    let ws = ctx.workspace.read();
    let latest = ws.raw_source.clone();
    if latest != *ctx.last_synced_source.peek() {
      ctx.last_synced_source.set(latest.clone());
      ctx.editor_draft.set(latest);
    }

    let latest_title = ws.doc.meta.title.clone();
    if latest_title != *ctx.last_synced_doc_title.peek() {
      ctx.last_synced_doc_title.set(latest_title.clone());
      ctx.doc_title_draft.set(latest_title);
    }

    let latest_entity = ws.selected.as_ref().and_then(|s| {
      ws.entity_text_fields(s)
        .map(|f| (s.id.clone(), s.kind, f.primary, f.secondary))
    });
    if latest_entity != *ctx.last_synced_entity_text.peek() {
      if let Some((_, _, ref primary, ref secondary)) = latest_entity {
        ctx.entity_label_draft.set(primary.clone());
        ctx
          .entity_subtitle_draft
          .set(secondary.clone().unwrap_or_default());
      } else {
        ctx.entity_label_draft.set(String::new());
        ctx.entity_subtitle_draft.set(String::new());
      }
      ctx.last_synced_entity_text.set(latest_entity);
    }

    let latest_edge_extra = ws
      .selected
      .as_ref()
      .filter(|s| s.kind == EntityKind::Edge)
      .and_then(|s| {
        ws.edge_semantics(&s.id)
          .map(|sem| (s.id.clone(), edge_extra_text_tuple(&sem)))
      });
    if latest_edge_extra != *ctx.last_synced_edge_extra.peek() {
      if let Some((_, (ref fc, ref tc, ref act))) = latest_edge_extra {
        ctx.edge_from_card_draft.set(fc.clone());
        ctx.edge_to_card_draft.set(tc.clone());
        ctx.edge_state_action_draft.set(act.clone());
      } else {
        ctx.edge_from_card_draft.set(String::new());
        ctx.edge_to_card_draft.set(String::new());
        ctx.edge_state_action_draft.set(String::new());
      }
      ctx.last_synced_edge_extra.set(latest_edge_extra);
    }

    let latest_node_extra = ws
      .selected
      .as_ref()
      .filter(|s| s.kind == EntityKind::Node)
      .and_then(|s| {
        ws.node_semantics(&s.id)
          .map(|sem| (s.id.clone(), node_extra_text_tuple(&sem)))
      });
    if latest_node_extra != *ctx.last_synced_node_extra.peek() {
      if let Some((_, (ref ent, ref ext, ref badge))) = latest_node_extra {
        ctx.node_state_entry_draft.set(ent.clone());
        ctx.node_state_exit_draft.set(ext.clone());
        ctx.node_mm_badge_draft.set(badge.clone());
      } else {
        ctx.node_state_entry_draft.set(String::new());
        ctx.node_state_exit_draft.set(String::new());
        ctx.node_mm_badge_draft.set(String::new());
      }
      ctx.last_synced_node_extra.set(latest_node_extra);
    }
  });

  // Event-driven filesystem watcher (0 polling timers, cancels cleanly on file switch).
  let mut watcher_task: Signal<Option<dioxus::core::Task>> = use_signal(|| None);
  let active_file = use_memo(move || ctx.workspace.read().file_path.clone());
  use_effect(move || {
    if let Some(prev) = watcher_task.write().take() {
      prev.cancel();
    }
    let Some(path) = active_file() else {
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
            let outcome = ctx.workspace.write().reload_from_disk();
            match outcome {
              ReloadOutcome::Reloaded {
                preserved_overrides,
                orphan_warnings,
              } => {
                let next_expanded = default_expanded_outline_ids(&ctx.workspace.read().outline);
                ctx.expanded_outline.set(next_expanded);
                ctx.sync_peers_to_js(&ctx.workspace.read());
                let loc = ctx.cur_locale();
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
                ctx.push_notice(
                  loc.t("Hot Reloaded", "已热重载"),
                  desc,
                  NoticeLevel::Success,
                );
              }
              ReloadOutcome::Error(err) => {
                ctx.push_notice(
                  ctx.cur_locale().t("Reload Parse Error", "重载解析失败"),
                  err,
                  NoticeLevel::Error,
                );
              }
              ReloadOutcome::SkippedSelfWrite | ReloadOutcome::NoFileAttached => {}
            }
          }
          WatchEvent::Removed(p) => {
            let loc = ctx.cur_locale();
            ctx.push_notice(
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
            ctx.push_notice(
              ctx.cur_locale().t("File Watcher Error", "文件监听异常"),
              err,
              NoticeLevel::Error,
            );
          }
        }
      }
    });
    watcher_task.set(Some(task));
  });

  // Event-driven OS file-open listener (macOS Finder double-click / Dock drop via
  // `tao::event::Event::Opened`; zero polling timers, 0.0% idle CPU).
  let open_queue_for_effect = open_queue.clone();
  use_effect(move || {
    let Some(queue) = open_queue_for_effect.clone() else {
      return;
    };
    spawn(async move {
      while let Some(path) = queue.next_path().await {
        ctx.handle_external_open_path(path);
      }
    });
  });

  // Memoized minimal root shell metadata so unrelated workspace edits don't re-render the shell.
  let shell_meta = use_memo(move || {
    let ws = ctx.workspace.read();
    (ws.display_name(), ws.dirty, ws.doc.theme.preset)
  });
  let (display_name, is_dirty, doc_preset) = shell_meta();

  let cur_editor_prefs = editor_prefs();
  let locale = cur_editor_prefs.effective_locale_with_system(system_locale);
  let window_title = i18n::window_title(locale, &display_name, is_dirty);
  let left_is_collapsed = left_collapsed();
  let right_is_collapsed = right_collapsed();
  let (eff_left_size, eff_center_size, eff_right_size) = compute_panel_layout(
    left_size(),
    right_size(),
    left_is_collapsed,
    right_is_collapsed,
  );
  let chrome_is_dark = cur_editor_prefs.appearance.is_dark(doc_preset);
  let active_chrome_theme = resolve_chrome_theme(cur_editor_prefs.appearance, doc_preset);
  let editor_prefs_style = cur_editor_prefs.css_var_style();
  let editor_prefs_root_css = cur_editor_prefs.root_css_rule_with_scheme(chrome_is_dark);
  let extra_font_css = custom_font_css();

  rsx! {
    document::Title { "{window_title}" }
    StaticStudioStyles {}
    if !extra_font_css.is_empty() {
      style {
        "data-testid": "studio-custom-fonts-css",
        dangerous_inner_html: "{extra_font_css}",
      }
    }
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
      ondrop: move |event: DragEvent| ctx.handle_file_drop(event),
      onkeydown: move |event: KeyboardEvent| ctx.handle_global_keydown(event),

      StudioTopbar {}

      main {
        class: "studio-body",
        ResizablePanelGroup {
          orientation: LayoutOrientation::Horizontal,
          "data-studio-workbench": "true",

          ResizablePanel {
            size: eff_left_size,
            min_size: if left_is_collapsed { 0.0 } else { 14.0 },
            max_size: 36.0,
            collapsed: left_is_collapsed,
            "data-testid": "studio-left-panel",
            StudioSidebar {}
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

          ResizablePanel {
            size: eff_center_size,
            min_size: 30.0,
            max_size: 100.0,
            "data-testid": "studio-center-panel",
            StudioCanvasPane {}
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

          ResizablePanel {
            size: eff_right_size,
            min_size: if right_is_collapsed { 0.0 } else { 16.0 },
            max_size: 40.0,
            collapsed: right_is_collapsed,
            "data-testid": "studio-right-panel",
            StudioRightPane {}
          }
        }
      }

      StudioStatusBar {}
    }

    // Overlays strictly mounted OUTSIDE ResizablePanelGroup (`overflow-hidden`)
    // and OUTSIDE the CSS Transform canvas container!
    CanvasContextMenuOverlay {}
    CommandPaletteDialog {}
    MermaidImportDialog {}
    NewDiagramDialog {}
    UnsavedGuardDialog {}
    ShortcutsDialog {}
    SettingsDialog {}
    AboutDialog {}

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
              "Supports .specdraw / .specdraw.yaml / .specdraw.json (with live file watch) and Mermaid, SQL, Prisma, Compose, K8s, Protobuf, GraphQL, Cargo & OpenAPI (auto import).",
              "支持 .specdraw / .specdraw.yaml / .specdraw.json（自动开启实时热重载），以及 Mermaid、SQL、Prisma、Compose、K8s、Protobuf、GraphQL、Cargo 与 OpenAPI 文件自动导入。",
            )}
          }
        }
      }
    }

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

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
