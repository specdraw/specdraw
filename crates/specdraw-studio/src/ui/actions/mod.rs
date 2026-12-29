//! Shared Studio preferences, UI sync, theme/panel toggles, and command dispatch on [`StudioCtx`].

#![allow(unused_mut)]

mod edit;
mod events;
mod export;
mod files;

use std::path::PathBuf;

use dioxus::prelude::*;
use specdraw_core::ir::{DiagramKind, ThemePreset};

use crate::fonts::build_custom_font_face_css;
use crate::highlight;
use crate::i18n::{self, UiLocale};
use crate::preferences::{StudioPreferences, save_studio_preferences_to};
use crate::state::{
  BuiltInSample, EntityKind, EntitySelection, ExportThemeMode, FlowPreviewMode, NoticeLevel,
  SingleExportFormat, StudioNotice, StudioWorkspace,
};
use crate::ui::widgets::{focus_connect_select, toggle_zen_panels};
use crate::ui::{PendingReplaceAction, StudioCtx};
use crate::viewport::{ViewportCamera, ViewportCommand};

impl StudioCtx {
  pub fn apply_editor_prefs(mut self, next: StudioPreferences) {
    let mut ctx = self;
    let mut editor_prefs = ctx.editor_prefs;
    let mut prefs_store_sig = ctx.prefs_store_sig;

    let clean = next.sanitized();
    editor_prefs.set(clean.clone());
    if let Some(store) = prefs_store_sig.peek().as_deref() {
      let _ = save_studio_preferences_to(store, &clean);
    }
  }

  pub fn apply_custom_font_dir(mut self, raw_dir: String) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut editor_prefs = ctx.editor_prefs;
    let mut custom_font_css = ctx.custom_font_css;
    let loc = ctx.cur_locale();
    let trimmed = raw_dir.trim();

    if trimmed.is_empty() {
      let res = workspace.write().set_custom_font_dir(None);
      match res {
        Ok(_) => {
          custom_font_css.set(String::new());
          let mut updated = editor_prefs.peek().clone();
          updated.custom_font_dir.clear();
          ctx.apply_editor_prefs(updated);
          ctx.push_notice(
            loc.t("Bundled Fonts Restored", "已恢复内置字体"),
            loc
              .t(
                "Diagram text rendering reverted to deterministic bundled SIL OFL fonts.",
                "图表排版已恢复为默认确定性内置 SIL OFL 字体。",
              )
              .to_owned(),
            NoticeLevel::Info,
          );
        }
        Err(err) => ctx.push_notice(
          loc.t("Font Reset Error", "恢复字体失败"),
          err,
          NoticeLevel::Error,
        ),
      }
      return;
    }

    let path = PathBuf::from(trimmed);
    let css_res = build_custom_font_face_css(&path);
    let ws_res = workspace.write().set_custom_font_dir(Some(&path));
    match (ws_res, css_res) {
      (Ok(loaded_count), Ok((css, _))) => {
        custom_font_css.set(css);
        let mut updated = editor_prefs.peek().clone();
        updated.custom_font_dir = trimmed.to_owned();
        ctx.apply_editor_prefs(updated);
        ctx.push_notice(
          loc.t("Custom Fonts Loaded", "已加载自定义字体"),
          if loc.is_zh() {
            format!(
              "已从 {} 加载 {loaded_count} 个字体文件并刷新画布。",
              path.display()
            )
          } else {
            format!(
              "Loaded {loaded_count} font file(s) from {} and refreshed preview.",
              path.display()
            )
          },
          NoticeLevel::Success,
        );
      }
      (Err(err), _) | (_, Err(err)) => ctx.push_notice(
        loc.t("Custom Font Directory Error", "自定义字体目录无效"),
        err,
        NoticeLevel::Error,
      ),
    }
  }

  pub fn apply_custom_icon_dir(mut self, raw_dir: String) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut editor_prefs = ctx.editor_prefs;
    let loc = ctx.cur_locale();
    let trimmed = raw_dir.trim();

    if trimmed.is_empty() {
      match workspace.write().set_custom_icon_dir(None) {
        Ok(_) => {
          let mut updated = editor_prefs.peek().clone();
          updated.custom_icon_dir.clear();
          ctx.apply_editor_prefs(updated);
          ctx.push_notice(
            loc.t("Custom Icons Cleared", "已清空自定义图标"),
            loc
              .t(
                "Diagram icon lookup reverted to built-in tech-stack icons.",
                "图表图标已恢复为内置技术栈图标库。",
              )
              .to_owned(),
            NoticeLevel::Info,
          );
        }
        Err(err) => ctx.push_notice(
          loc.t("Icon Reset Error", "恢复图标失败"),
          err,
          NoticeLevel::Error,
        ),
      }
      return;
    }

    let path = PathBuf::from(trimmed);
    match workspace.write().set_custom_icon_dir(Some(&path)) {
      Ok(loaded_count) => {
        let mut updated = editor_prefs.peek().clone();
        updated.custom_icon_dir = trimmed.to_owned();
        ctx.apply_editor_prefs(updated);
        ctx.push_notice(
          loc.t("Custom Icons Loaded", "已加载自定义图标"),
          if loc.is_zh() {
            format!(
              "已从 {} 安全加载 {loaded_count} 个自定义 SVG 图标并刷新画布。",
              path.display()
            )
          } else {
            format!(
              "Sanitized and loaded {loaded_count} custom SVG icon(s) from {} and refreshed preview.",
              path.display()
            )
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => ctx.push_notice(
        loc.t("Custom Icon Directory Error", "自定义图标目录无效"),
        err,
        NoticeLevel::Error,
      ),
    }
  }

  pub fn open_settings_dialog(mut self) {
    let mut ctx = self;
    let mut settings_open = ctx.settings_open;

    settings_open.set(true);
  }

  pub fn set_show_grid_pref(mut self, next: bool) {
    let mut ctx = self;
    let mut editor_prefs = ctx.editor_prefs;
    let mut show_grid = ctx.show_grid;

    show_grid.set(next);
    let mut updated = editor_prefs.peek().clone();
    updated.show_grid = next;
    ctx.apply_editor_prefs(updated);
  }

  pub fn set_flow_mode_pref(mut self, next: FlowPreviewMode) {
    let mut ctx = self;
    let mut editor_prefs = ctx.editor_prefs;
    let mut flow_mode = ctx.flow_mode;

    flow_mode.set(next);
    let mut updated = editor_prefs.peek().clone();
    updated.default_flow_mode = next;
    ctx.apply_editor_prefs(updated);
  }

  pub fn set_auto_apply_pref(mut self, next: bool) {
    let mut ctx = self;
    let mut editor_prefs = ctx.editor_prefs;
    let mut auto_apply = ctx.auto_apply;

    auto_apply.set(next);
    let mut updated = editor_prefs.peek().clone();
    updated.auto_apply_ir = next;
    ctx.apply_editor_prefs(updated);
  }

  pub fn set_mermaid_enhance_pref(mut self, next: bool) {
    let mut ctx = self;
    let mut editor_prefs = ctx.editor_prefs;
    let mut mermaid_enhance = ctx.mermaid_enhance;

    mermaid_enhance.set(next);
    let mut updated = editor_prefs.peek().clone();
    updated.mermaid_auto_enhance = next;
    ctx.apply_editor_prefs(updated);
  }

  pub fn set_export_scale_pref(mut self, next: u8) {
    let mut ctx = self;
    let mut editor_prefs = ctx.editor_prefs;
    let mut export_scale = ctx.export_scale;

    let clamped = next.clamp(
      crate::preferences::MIN_PNG_SCALE,
      crate::preferences::MAX_PNG_SCALE,
    );
    export_scale.set(f32::from(clamped));
    let mut updated = editor_prefs.peek().clone();
    updated.default_png_scale = clamped;
    ctx.apply_editor_prefs(updated);
  }

  pub fn set_export_themes_pref(mut self, next: ExportThemeMode) {
    let mut ctx = self;
    let mut editor_prefs = ctx.editor_prefs;
    let mut export_themes = ctx.export_themes;

    export_themes.set(next);
    let mut updated = editor_prefs.peek().clone();
    updated.default_export_themes = next;
    ctx.apply_editor_prefs(updated);
  }

  pub fn cur_locale(mut self) -> UiLocale {
    let mut ctx = self;
    let mut editor_prefs = ctx.editor_prefs;

    editor_prefs
      .peek()
      .effective_locale_with_system(ctx.system_locale)
  }

  pub fn push_notice(mut self, title: &str, description: String, level: NoticeLevel) {
    let mut ctx = self;
    let mut notice_seq = ctx.notice_seq;
    let mut notices = ctx.notices;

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
  }

  pub fn sync_camera_to_js(mut self, cam: ViewportCamera) {
    let mut ctx = self;
    let mut viewport_channel = ctx.viewport_channel;

    if let Some(eval) = viewport_channel.peek().as_ref() {
      let _ = eval.send(ViewportCommand::SetCamera { camera: cam });
    }
  }

  pub fn sync_peers_to_js(mut self, ws: &StudioWorkspace) {
    let mut ctx = self;
    let mut viewport_channel = ctx.viewport_channel;

    if let Some(eval) = viewport_channel.peek().as_ref() {
      let _ = eval.send(ViewportCommand::SetCamera { camera: ws.camera });
      let _ = eval.send(ViewportCommand::UpdatePeers {
        peers: ws.peer_node_boxes(),
      });
    }
  }

  pub fn scroll_ir_to_entity(mut self, sel: &EntitySelection) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut editor_draft = ctx.editor_draft;
    let mut viewport_channel = ctx.viewport_channel;

    let draft = editor_draft.peek();
    let format = workspace.peek().format;
    if let Some((start_line, _)) =
      highlight::locate_entity_line_range(&draft, format, &sel.id, sel.kind)
      && let Some(eval) = viewport_channel.peek().as_ref()
    {
      let _ = eval.send(ViewportCommand::ScrollIrLine { line: start_line });
    }
  }

  pub fn schedule_ir_auto_apply(mut self) {
    let mut ctx = self;
    let mut auto_apply_seq = ctx.auto_apply_seq;
    let mut viewport_channel = ctx.viewport_channel;

    let next_seq = *auto_apply_seq.peek() + 1;
    auto_apply_seq.set(next_seq);
    if let Some(eval) = viewport_channel.peek().as_ref() {
      let _ = eval.send(ViewportCommand::ScheduleIrAutoApply {
        seq: next_seq,
        delay_ms: 300,
      });
    }
  }

  pub fn sync_selection_to_js(mut self, sel: Option<&EntitySelection>) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut left_collapsed = ctx.left_collapsed;
    let mut left_tab = ctx.left_tab;
    let mut viewport_channel = ctx.viewport_channel;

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
      ctx.scroll_ir_to_entity(s);
    }
  }

  pub fn focus_and_sync(mut self, target_id: &str) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut stage_size = ctx.stage_size;

    let (vw, vh) = *stage_size.peek();
    let maybe_cam = workspace.write().focus_entity(target_id, vw, vh);
    if let Some(cam) = maybe_cam {
      ctx.sync_camera_to_js(cam);
    }
    let sel = workspace.read().selected.clone();
    ctx.sync_selection_to_js(sel.as_ref());
  }

  pub fn toggle_doc_theme(mut self, preset: ThemePreset) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;

    let res = workspace.write().set_theme_preset(preset);
    let loc = ctx.cur_locale();
    match res {
      Ok(()) => {
        ctx.push_notice(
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
      Err(err) => ctx.push_notice(
        loc.t("Theme Error", "主题切换失败"),
        err,
        NoticeLevel::Error,
      ),
    }
  }

  pub fn do_toggle_left_panel(mut self) {
    let mut ctx = self;
    let mut left_collapsed = ctx.left_collapsed;
    let mut zen_restore = ctx.zen_restore;

    zen_restore.set(None);
    left_collapsed.set(!left_collapsed());
  }

  pub fn do_toggle_right_panel(mut self) {
    let mut ctx = self;
    let mut right_collapsed = ctx.right_collapsed;
    let mut zen_restore = ctx.zen_restore;

    zen_restore.set(None);
    right_collapsed.set(!right_collapsed());
  }

  pub fn do_toggle_zen_mode(mut self) {
    let mut ctx = self;
    let mut left_collapsed = ctx.left_collapsed;
    let mut right_collapsed = ctx.right_collapsed;
    let mut zen_restore = ctx.zen_restore;

    let (next_left, next_right, next_restore) =
      toggle_zen_panels(left_collapsed(), right_collapsed(), zen_restore());
    left_collapsed.set(next_left);
    right_collapsed.set(next_right);
    zen_restore.set(next_restore);
  }

  pub fn execute_command(mut self, action_id: String) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut right_collapsed = ctx.right_collapsed;
    let mut right_tab = ctx.right_tab;
    let mut minimap_open = ctx.minimap_open;
    let mut command_open = ctx.command_open;
    let mut command_query = ctx.command_query;
    let mut shortcuts_open = ctx.shortcuts_open;
    let mut about_open = ctx.about_open;
    let mut recent_files = ctx.recent_files;
    let mut export_themes = ctx.export_themes;

    command_open.set(false);
    command_query.set(String::new());
    if let Some(kind_id) = action_id.strip_prefix("new:")
      && let Some(kind) = DiagramKind::parse(kind_id)
    {
      ctx.do_new_from_template(kind);
      return;
    }
    if let Some(recent_idx) = action_id.strip_prefix("recent:")
      && let Ok(idx) = recent_idx.parse::<usize>()
      && let Some(path) = recent_files.read().get(idx).cloned()
    {
      ctx.request_replace_action(PendingReplaceAction::OpenPath(path));
      return;
    }
    if let Some(sample_id) = action_id.strip_prefix("sample:")
      && let Some(sample) = BuiltInSample::from_id(sample_id)
    {
      ctx.request_replace_action(PendingReplaceAction::SwitchSample(sample));
      return;
    }
    if let Some(target_id) = action_id.strip_prefix("focus:") {
      ctx.focus_and_sync(target_id);
      right_collapsed.set(false);
      right_tab.set("inspector".to_owned());
      return;
    }
    match action_id.as_str() {
      "cmd:new-diagram" => ctx.request_replace_action(PendingReplaceAction::OpenNewDialog),
      "cmd:open-file" => ctx.request_replace_action(PendingReplaceAction::OpenFileDialog),
      "cmd:save-as" => ctx.do_save_as(),
      "cmd:import-mermaid" => ctx.request_replace_action(PendingReplaceAction::OpenMermaidDialog),
      "cmd:copy-png" => ctx.do_copy_png(),
      "cmd:copy-svg" => ctx.do_copy_svg(),
      "cmd:copy-ir" => ctx.do_copy_ir(),
      "cmd:export-svg-as" => ctx.do_export_single_as(SingleExportFormat::Svg),
      "cmd:export-png-as" => ctx.do_export_single_as(SingleExportFormat::Png),
      "cmd:export-pdf-as" => ctx.do_export_single_as(SingleExportFormat::Pdf),
      "cmd:export-pptx-as" => ctx.do_export_single_as(SingleExportFormat::Pptx),
      "cmd:export-dual" => {
        right_collapsed.set(false);
        right_tab.set("export".to_owned());
        ctx.do_export_bundle();
      }
      "cmd:export-all" => {
        export_themes.set(ExportThemeMode::All);
        right_collapsed.set(false);
        right_tab.set("export".to_owned());
        ctx.do_export_bundle();
      }
      "cmd:fit" => ctx.apply_fit(),
      "cmd:reload-disk" => ctx.do_reload_from_disk(),
      "cmd:toggle-left-panel" => ctx.do_toggle_left_panel(),
      "cmd:toggle-right-panel" => ctx.do_toggle_right_panel(),
      "cmd:toggle-zen-mode" => ctx.do_toggle_zen_mode(),
      "cmd:toggle-minimap" => minimap_open.set(!minimap_open()),
      "cmd:shortcuts" => shortcuts_open.set(true),
      "cmd:about" => about_open.set(true),
      "cmd:flow-hover" => ctx.set_flow_mode_pref(FlowPreviewMode::Hover),
      "cmd:flow-auto" => ctx.set_flow_mode_pref(FlowPreviewMode::Auto),
      "cmd:flow-all" => ctx.set_flow_mode_pref(FlowPreviewMode::All),
      "cmd:flow-marked" => ctx.set_flow_mode_pref(FlowPreviewMode::Marked),
      "cmd:flow-off" => ctx.set_flow_mode_pref(FlowPreviewMode::Off),
      "cmd:theme-light" => ctx.toggle_doc_theme(ThemePreset::EditorialLight),
      "cmd:theme-dark" => ctx.toggle_doc_theme(ThemePreset::EditorialDark),
      "cmd:theme-blueprint" => ctx.toggle_doc_theme(ThemePreset::Blueprint),
      "cmd:theme-academic" => ctx.toggle_doc_theme(ThemePreset::Academic),
      "cmd:theme-sketch" => ctx.toggle_doc_theme(ThemePreset::Sketch),
      "cmd:settings" | "cmd:editor-font" => ctx.open_settings_dialog(),
      "cmd:undo" => ctx.do_undo(),
      "cmd:redo" => ctx.do_redo(),
      "cmd:add-node" => ctx.do_add_node(),
      "cmd:duplicate-node" => ctx.do_duplicate_selected(),
      "cmd:connect-canvas" => {
        let sel_node = workspace
          .read()
          .selected
          .as_ref()
          .filter(|s| s.kind == EntityKind::Node)
          .map(|s| s.id.clone());
        if let Some(nid) = sel_node {
          ctx.do_start_connect_mode(nid);
        } else {
          let loc = ctx.cur_locale();
          ctx.push_notice(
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
      "cmd:auto-layout" => ctx.do_auto_layout(),
      "cmd:delete-selected" => {
        if let Some(sel) = workspace.read().selected.clone() {
          ctx.do_delete_entity(sel);
        }
      }
      "cmd:auto-fix" => ctx.do_auto_fix(),
      "cmd:diff-disk" => ctx.do_enter_diff_disk(),
      "cmd:diff-git-head" => ctx.do_enter_diff_git_head(),
      "cmd:exit-diff" => ctx.do_exit_diff(),
      "cmd:prune-orphans" => ctx.do_prune_orphans(),
      "cmd:reset-overrides" => ctx.do_reset_overrides(),
      _ => {}
    }
  }
}
