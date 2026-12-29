//! Shared Studio command, persistence, clipboard, export, and keyboard actions on [`StudioCtx`].

#![allow(unused_mut)]

use std::path::PathBuf;

use dioxus::html::HasFileData;
use dioxus::prelude::*;
use specdraw_core::import::{ImportFormat, ImportTargetKind};
use specdraw_core::ir::{
  C4ElementKind, DiagramKind, EdgeKind, FlowShape, GanttTaskStatus, MindmapSide, StateKind,
  ThemePreset,
};

use crate::clipboard;
use crate::fonts::build_custom_font_face_css;
use crate::highlight;
use crate::i18n::{self, UiLocale};
use crate::preferences::{StudioPreferences, save_studio_preferences_to};
use crate::recent::{
  DroppedFileKind, classify_dropped_file, classify_dropped_file_with_content, format_recent_label,
  record_recent_file, remove_recent_file,
};
#[cfg(target_os = "macos")]
use crate::state::render_clipboard_png_with_engine;
#[cfg(not(target_os = "macos"))]
use crate::state::render_clipboard_rgba_with_engine;
use crate::state::{
  BuiltInSample, EntityKind, EntitySelection, ExportOptions, ExportThemeMode, FlowPreviewMode,
  NewEdgeStyle, NodeAlignKind, NodeDistributeAxis, NoticeLevel, ReloadOutcome, SingleExportFormat,
  SourceFormat, StudioNotice, StudioWorkspace, default_expanded_outline_ids,
  export_bundle_with_engine, export_single_file_with_engine, run_in_export_thread_with_dirs,
};
use crate::ui::widgets::{focus_connect_select, focus_entity_label_input, toggle_zen_panels};
use crate::ui::{CanvasContextMenuState, PendingReplaceAction, StudioCtx};
use crate::viewport::{ViewportCamera, ViewportCommand, ViewportEvent};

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

  pub fn switch_sample(mut self, sample: BuiltInSample) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut stage_size = ctx.stage_size;
    let mut expanded_outline = ctx.expanded_outline;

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
        ctx.sync_camera_to_js(next_cam);
        ctx.sync_peers_to_js(&workspace.read());
        let loc = ctx.cur_locale();
        ctx.push_notice(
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
      Err(err) => ctx.push_notice(
        ctx.cur_locale().t("Load Failed", "加载失败"),
        err,
        NoticeLevel::Error,
      ),
    }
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

  pub fn record_recent_path(mut self, path: &std::path::Path) {
    let mut ctx = self;
    let mut recent_files = ctx.recent_files;
    let mut recent_store_sig = ctx.recent_store_sig;

    let store = recent_store_sig.peek().clone();
    let current = recent_files.peek().clone();
    let updated = record_recent_file(current, path, store.as_deref());
    recent_files.set(updated);
  }

  pub fn open_file_path(mut self, path: PathBuf) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut stage_size = ctx.stage_size;
    let mut expanded_outline = ctx.expanded_outline;
    let mut recent_files = ctx.recent_files;
    let mut recent_store_sig = ctx.recent_store_sig;
    let mut export_dir = ctx.export_dir;

    let loc = ctx.cur_locale();
    if !path.exists() {
      let store = recent_store_sig.peek().clone();
      let current = recent_files.peek().clone();
      let updated = remove_recent_file(current, &path, store.as_deref());
      recent_files.set(updated);
      ctx.push_notice(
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
        ctx.record_recent_path(&path);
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
        ctx.sync_camera_to_js(next_cam);
        ctx.sync_peers_to_js(&workspace.read());
        export_dir.set(
          workspace
            .read()
            .default_export_dir()
            .to_string_lossy()
            .into_owned(),
        );
        ctx.push_notice(
          loc.t("Opened File", "已打开文件"),
          if loc.is_zh() {
            format!("已加载 {} 并开启实时监听。", path.display())
          } else {
            format!("Loaded {} with live file watch.", path.display())
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => ctx.push_notice(loc.t("Open Failed", "打开失败"), err, NoticeLevel::Error),
    }
  }

  pub fn import_external_file_path(mut self, path: PathBuf) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut stage_size = ctx.stage_size;
    let mut expanded_outline = ctx.expanded_outline;
    let mut mermaid_open = ctx.mermaid_open;
    let mut mermaid_error = ctx.mermaid_error;

    let loc = ctx.cur_locale();
    match std::fs::read_to_string(&path) {
      Ok(src) => {
        let source_name = path.to_str().map(ToOwned::to_owned);
        let res = workspace.write().import_external_source(
          &src,
          ImportFormat::Auto,
          source_name,
          false,
          ImportTargetKind::Auto,
        );
        match res {
          Ok((src_fmt, warn_count)) => {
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
            ctx.sync_camera_to_js(next_cam);
            ctx.sync_peers_to_js(&workspace.read());
            let fmt_label = src_fmt.label();
            let notice_title = if loc.is_zh() {
              format!("已导入 {fmt_label} 文件")
            } else {
              format!("{fmt_label} File Imported")
            };
            ctx.push_notice(
              &notice_title,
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
          Err(err) => ctx.push_notice(
            loc.t("Import Failed", "文件导入失败"),
            err,
            NoticeLevel::Error,
          ),
        }
      }
      Err(err) => ctx.push_notice(
        loc.t("File Read Failed", "读取文件失败"),
        if loc.is_zh() {
          format!("无法读取 {}：{err}", path.display())
        } else {
          format!("Failed to read {}: {err}", path.display())
        },
        NoticeLevel::Error,
      ),
    }
  }

  pub fn do_save_as(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut export_dir = ctx.export_dir;

    let loc = ctx.cur_locale();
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
            ctx.record_recent_path(&target);
            export_dir.set(
              workspace
                .read()
                .default_export_dir()
                .to_string_lossy()
                .into_owned(),
            );
            ctx.push_notice(
              loc.t("Saved As", "已另存为"),
              if loc.is_zh() {
                format!("已原子写入 {}。", target.display())
              } else {
                format!("Atomically wrote {}.", target.display())
              },
              NoticeLevel::Success,
            );
          }
          Err(err) => ctx.push_notice(loc.t("Save Failed", "保存失败"), err, NoticeLevel::Error),
        }
      }
    });
  }

  pub fn do_open_file(mut self) {
    let mut ctx = self;

    let loc = ctx.cur_locale();
    spawn(async move {
      let picked = rfd::AsyncFileDialog::new()
        .set_title(loc.t("Open SpecDraw IR", "打开 SpecDraw IR 文件"))
        .add_filter("SpecDraw IR", &["yaml", "yml", "json", "specdraw"])
        .pick_file()
        .await;
      if let Some(handle) = picked {
        ctx.open_file_path(handle.path().to_path_buf());
      }
    });
  }

  pub fn do_pick_export_dir(mut self) {
    let mut ctx = self;
    let mut export_dir = ctx.export_dir;

    let loc = ctx.cur_locale();
    spawn(async move {
      if let Some(folder) = rfd::AsyncFileDialog::new()
        .set_title(loc.t("Select Export Directory", "选择导出目录"))
        .pick_folder()
        .await
      {
        export_dir.set(folder.path().to_string_lossy().into_owned());
      }
    });
  }

  pub fn do_save(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;

    if workspace.read().file_path.is_none() {
      ctx.do_save_as();
      return;
    }
    let loc = ctx.cur_locale();
    let res = workspace.write().save_to_disk();
    match res {
      Ok(path) => ctx.push_notice(
        loc.t("Saved", "已保存"),
        if loc.is_zh() {
          format!("已原子写入 {}。", path.display())
        } else {
          format!("Atomically wrote {}.", path.display())
        },
        NoticeLevel::Success,
      ),
      Err(err) => ctx.push_notice(
        loc.t("Save Skipped", "未执行保存"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_apply_editor(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut editor_draft = ctx.editor_draft;
    let mut expanded_outline = ctx.expanded_outline;

    let loc = ctx.cur_locale();
    let draft = editor_draft();
    let res = workspace.write().apply_editor_source(&draft);
    match res {
      Ok(true) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        ctx.sync_peers_to_js(&workspace.read());
        ctx.push_notice(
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
      Ok(false) => ctx.push_notice(
        loc.t("No Semantic Change", "内容无变化"),
        loc
          .t(
            "IR source matches current rendered diagram.",
            "当前 IR 源码与已渲染图表一致。",
          )
          .to_owned(),
        NoticeLevel::Info,
      ),
      Err(err) => ctx.push_notice(
        loc.t("IR Syntax Error", "IR 语法错误"),
        err,
        NoticeLevel::Error,
      ),
    }
  }

  pub fn do_switch_format(mut self, next: SourceFormat) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;

    let loc = ctx.cur_locale();
    let res = workspace.write().set_source_format(next);
    match res {
      Ok(()) => ctx.push_notice(
        loc.t("Format Switched", "已切换格式"),
        if loc.is_zh() {
          format!("已将实时 IR 视图转换为 {}。", next.label())
        } else {
          format!("Converted live IR view to {}.", next.label())
        },
        NoticeLevel::Info,
      ),
      Err(err) => ctx.push_notice(
        loc.t("Format Error", "格式转换失败"),
        err,
        NoticeLevel::Error,
      ),
    }
  }

  pub fn do_new_from_template(mut self, kind: DiagramKind) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut stage_size = ctx.stage_size;
    let mut expanded_outline = ctx.expanded_outline;
    let mut new_dialog_open = ctx.new_dialog_open;

    let loc = ctx.cur_locale();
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
        ctx.sync_camera_to_js(next_cam);
        ctx.sync_peers_to_js(&workspace.read());
        ctx.push_notice(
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
      Err(err) => ctx.push_notice(
        loc.t("New Diagram Failed", "新建图表失败"),
        err,
        NoticeLevel::Error,
      ),
    }
  }

  pub fn do_import_mermaid(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut stage_size = ctx.stage_size;
    let mut expanded_outline = ctx.expanded_outline;
    let mut mermaid_open = ctx.mermaid_open;
    let mut mermaid_draft = ctx.mermaid_draft;
    let mut mermaid_enhance = ctx.mermaid_enhance;
    let mut import_target = ctx.import_target;
    let mut mermaid_error = ctx.mermaid_error;

    let loc = ctx.cur_locale();
    let src = mermaid_draft();
    let enhance = mermaid_enhance();
    let target = import_target();
    let res =
      workspace
        .write()
        .import_external_source(&src, ImportFormat::Auto, None, enhance, target);
    match res {
      Ok((source_format, warn_count)) => {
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
        ctx.sync_camera_to_js(next_cam);
        ctx.sync_peers_to_js(&workspace.read());
        let src_label = source_format.label();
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
          format!("已将 {src_label} 源码转译为规范 IR{mode_note}{suffix}。")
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
          format!("Converted {src_label} source into canonical IR{mode_note}{suffix}.")
        };
        let title = if loc.is_zh() {
          format!("已导入 {src_label}")
        } else {
          format!("{src_label} Imported")
        };
        ctx.push_notice(&title, desc, NoticeLevel::Success);
      }
      Err(err) => mermaid_error.set(Some(err)),
    }
  }

  pub fn execute_replace_action(mut self, action: PendingReplaceAction) {
    let mut ctx = self;
    let mut mermaid_open = ctx.mermaid_open;
    let mut mermaid_error = ctx.mermaid_error;
    let mut new_dialog_open = ctx.new_dialog_open;

    match action {
      PendingReplaceAction::SwitchSample(sample) => ctx.switch_sample(sample),
      PendingReplaceAction::OpenNewDialog => new_dialog_open.set(true),
      PendingReplaceAction::OpenFileDialog => ctx.do_open_file(),
      PendingReplaceAction::OpenMermaidDialog => {
        mermaid_error.set(None);
        mermaid_open.set(true);
      }
      PendingReplaceAction::OpenPath(path) => ctx.open_file_path(path),
      PendingReplaceAction::ImportExternalPath(path) => ctx.import_external_file_path(path),
    }
  }

  pub fn request_replace_action(mut self, action: PendingReplaceAction) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut pending_replace = ctx.pending_replace;

    if workspace.read().dirty {
      pending_replace.set(Some(action));
    } else {
      ctx.execute_replace_action(action);
    }
  }

  pub fn do_save_then_replace(mut self, action: PendingReplaceAction) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut export_dir = ctx.export_dir;

    let loc = ctx.cur_locale();
    if workspace.read().file_path.is_some() {
      let res = workspace.write().save_to_disk();
      match res {
        Ok(path) => {
          ctx.push_notice(
            loc.t("Saved", "已保存"),
            if loc.is_zh() {
              format!("已原子写入 {}。", path.display())
            } else {
              format!("Atomically wrote {}.", path.display())
            },
            NoticeLevel::Success,
          );
          ctx.execute_replace_action(action);
        }
        Err(err) => ctx.push_notice(loc.t("Save Failed", "保存失败"), err, NoticeLevel::Error),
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
            ctx.record_recent_path(&target);
            export_dir.set(
              workspace
                .read()
                .default_export_dir()
                .to_string_lossy()
                .into_owned(),
            );
            ctx.push_notice(
              loc.t("Saved As", "已另存为"),
              if loc.is_zh() {
                format!("已原子写入 {}。", target.display())
              } else {
                format!("Atomically wrote {}.", target.display())
              },
              NoticeLevel::Success,
            );
            ctx.execute_replace_action(action);
          }
          Err(err) => ctx.push_notice(loc.t("Save Failed", "保存失败"), err, NoticeLevel::Error),
        }
      }
    });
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

  pub fn do_reload_from_disk(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut expanded_outline = ctx.expanded_outline;

    let loc = ctx.cur_locale();
    let outcome = workspace.write().reload_from_disk();
    match outcome {
      ReloadOutcome::Reloaded {
        preserved_overrides,
        orphan_warnings,
      } => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        ctx.sync_peers_to_js(&workspace.read());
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
        ctx.push_notice(loc.t("Reloaded", "已重载"), msg, NoticeLevel::Success);
      }
      ReloadOutcome::SkippedSelfWrite => {
        ctx.push_notice(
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
        ctx.push_notice(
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
        ctx.push_notice(loc.t("Reload Failed", "重载失败"), err, NoticeLevel::Error)
      }
    }
  }

  pub fn do_prune_orphans(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;

    let loc = ctx.cur_locale();
    let res = workspace.write().prune_orphan_overrides();
    match res {
      Ok(removed) if !removed.is_empty() => {
        ctx.sync_peers_to_js(&workspace.read());
        ctx.push_notice(
          loc.t("Pruned Orphans", "已清理孤立覆写"),
          if loc.is_zh() {
            format!("已移除 {} 条无效覆写记录。", removed.len())
          } else {
            format!("Removed {} stale override(s).", removed.len())
          },
          NoticeLevel::Success,
        );
      }
      Ok(_) => ctx.push_notice(
        loc.t("Clean", "无需清理"),
        loc
          .t("No orphan overrides found.", "未发现孤立视觉覆写条目。")
          .to_owned(),
        NoticeLevel::Info,
      ),
      Err(err) => ctx.push_notice(loc.t("Prune Failed", "清理失败"), err, NoticeLevel::Error),
    }
  }

  pub fn do_enter_diff_disk(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut right_collapsed = ctx.right_collapsed;
    let stage_size = ctx.stage_size;
    let loc = ctx.cur_locale();

    let res = workspace
      .write()
      .enter_diff_with_disk()
      .map(|d| (d.base_label.clone(), d.width, d.height, d.diff.has_changes));
    match res {
      Ok((label, dw, dh, has_changes)) => {
        right_collapsed.set(false);
        let (vw, vh) = *stage_size.peek();
        let cam = ViewportCamera::fit_stage(f64::from(dw), f64::from(dh), vw, vh);
        workspace.write().camera = cam;
        ctx.sync_camera_to_js(cam);
        ctx.push_notice(
          loc.t("Visual Diff Active", "已进入可视化对比模式"),
          if has_changes {
            if loc.is_zh() {
              format!("正在对比 {label} 与当前内存编辑态。")
            } else {
              format!("Comparing {label} against current in-memory document.")
            }
          } else {
            loc
              .t(
                "No semantic architecture changes compared to disk.",
                "与磁盘文件相比未检测到语义架构差异。",
              )
              .to_owned()
          },
          NoticeLevel::Info,
        );
      }
      Err(err) => ctx.push_notice(
        loc.t("Compare with Disk Failed", "对比磁盘文件失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_enter_diff_git_head(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut right_collapsed = ctx.right_collapsed;
    let stage_size = ctx.stage_size;
    let loc = ctx.cur_locale();

    let res = workspace
      .write()
      .enter_diff_with_git_head()
      .map(|d| (d.base_label.clone(), d.width, d.height, d.diff.has_changes));
    match res {
      Ok((label, dw, dh, has_changes)) => {
        right_collapsed.set(false);
        let (vw, vh) = *stage_size.peek();
        let cam = ViewportCamera::fit_stage(f64::from(dw), f64::from(dh), vw, vh);
        workspace.write().camera = cam;
        ctx.sync_camera_to_js(cam);
        ctx.push_notice(
          loc.t("Git HEAD Diff Active", "已进入 Git HEAD 对比模式"),
          if has_changes {
            if loc.is_zh() {
              format!("正在对比 {label} 与当前文档。")
            } else {
              format!("Comparing {label} against current document.")
            }
          } else {
            loc
              .t(
                "No semantic architecture changes compared to Git HEAD.",
                "与 Git HEAD 相比未检测到语义架构差异。",
              )
              .to_owned()
          },
          NoticeLevel::Info,
        );
      }
      Err(err) => ctx.push_notice(
        loc.t("Compare with Git HEAD Failed", "对比 Git HEAD 失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_exit_diff(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let stage_size = ctx.stage_size;
    if workspace.write().exit_diff() {
      let (vw, vh) = *stage_size.peek();
      let cam = {
        let ws = workspace.read();
        ViewportCamera::fit_stage(
          f64::from(ws.rendered.width),
          f64::from(ws.rendered.height),
          vw,
          vh,
        )
      };
      workspace.write().camera = cam;
      ctx.sync_camera_to_js(cam);
      ctx.sync_peers_to_js(&workspace.read());
    }
  }

  pub fn do_auto_fix(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut stage_size = ctx.stage_size;
    let mut editor_draft = ctx.editor_draft;
    let mut last_synced_source = ctx.last_synced_source;
    let mut expanded_outline = ctx.expanded_outline;

    let loc = ctx.cur_locale();
    let res = workspace.write().auto_fix_document();
    match res {
      Ok(fixes) if !fixes.is_empty() => {
        let (vw, vh) = *stage_size.peek();
        let (next_cam, next_raw, next_outline) = {
          let ws = workspace.read();
          let cam = ViewportCamera::fit_stage(
            f64::from(ws.rendered.width),
            f64::from(ws.rendered.height),
            vw,
            vh,
          );
          (
            cam,
            ws.raw_source.clone(),
            default_expanded_outline_ids(&ws.outline),
          )
        };
        workspace.write().camera = next_cam;
        editor_draft.set(next_raw.clone());
        last_synced_source.set(next_raw);
        expanded_outline.set(next_outline);
        ctx.sync_camera_to_js(next_cam);
        ctx.sync_peers_to_js(&workspace.read());
        let first_desc = fixes
          .first()
          .map(|f| f.description.as_str())
          .unwrap_or_default();
        ctx.push_notice(
          loc.t("Auto-Fix Applied", "自动修复已应用"),
          if loc.is_zh() {
            format!(
              "已应用 {} 项安全修复（{first_desc}）；按 ⌘Z 可一键撤销。",
              fixes.len()
            )
          } else {
            format!(
              "Applied {} safe fix(es) ({first_desc}). Press ⌘Z to undo.",
              fixes.len()
            )
          },
          NoticeLevel::Success,
        );
      }
      Ok(_) => ctx.push_notice(
        loc.t("No Auto-Fixes Needed", "无需自动修复"),
        loc
          .t(
            "No safe automatic fixes apply to the current diagnostics.",
            "当前告警暂无可自动应用的安全修复项。",
          )
          .to_owned(),
        NoticeLevel::Info,
      ),
      Err(err) => ctx.push_notice(
        loc.t("Auto-Fix Failed", "自动修复失败"),
        err,
        NoticeLevel::Error,
      ),
    }
  }

  pub fn do_convert_flowchart_to_arch(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut stage_size = ctx.stage_size;
    let mut expanded_outline = ctx.expanded_outline;

    let loc = ctx.cur_locale();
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
        ctx.sync_camera_to_js(next_cam);
        ctx.sync_peers_to_js(&workspace.read());
        ctx.push_notice(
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
        ctx.push_notice(
          loc.t("Conversion Failed", "转换失败"),
          err,
          NoticeLevel::Error,
        );
      }
    }
  }

  pub fn do_undo(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;

    let loc = ctx.cur_locale();
    let res = workspace.write().undo();
    match res {
      Ok(Some(label)) => {
        ctx.sync_peers_to_js(&workspace.read());
        ctx.push_notice(loc.t("Undone", "已撤销"), label, NoticeLevel::Info);
      }
      Ok(None) => {}
      Err(err) => ctx.push_notice(loc.t("Undo Failed", "撤销失败"), err, NoticeLevel::Error),
    }
  }

  pub fn do_add_node(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut expanded_outline = ctx.expanded_outline;

    let loc = ctx.cur_locale();
    let res = workspace.write().add_node();
    match res {
      Ok(new_id) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        ctx.sync_peers_to_js(&workspace.read());
        ctx.focus_and_sync(&new_id);
        ctx.push_notice(
          loc.t("Node Added", "已添加节点"),
          if loc.is_zh() {
            format!("已添加节点「{new_id}」（双击可重命名，⌘Z 可撤销）。")
          } else {
            format!("Added semantic node '{new_id}' (double-click to rename, ⌘Z to undo).")
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => ctx.push_notice(
        loc.t("Add Node Failed", "添加节点失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_add_node_at(
    mut self,
    svg_x: Option<f64>,
    svg_y: Option<f64>,
    shape_hint: Option<FlowShape>,
  ) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut expanded_outline = ctx.expanded_outline;

    let loc = ctx.cur_locale();
    let res = match (svg_x, svg_y) {
      (Some(x), Some(y)) => workspace.write().add_node_at(x, y, shape_hint),
      _ => workspace.write().add_node(),
    };
    match res {
      Ok(new_id) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        ctx.sync_peers_to_js(&workspace.read());
        let sel = workspace.read().selected.clone();
        ctx.sync_selection_to_js(sel.as_ref());
        ctx.push_notice(
          loc.t("Node Added", "已添加节点"),
          if loc.is_zh() {
            format!("已在光标处添加节点「{new_id}」（双击可重命名，⌘Z 可撤销）。")
          } else {
            format!("Added '{new_id}' at cursor (double-click to rename, ⌘Z to undo).")
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => ctx.push_notice(
        loc.t("Add Node Failed", "添加节点失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_add_connected_node(mut self, from_id: String) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut expanded_outline = ctx.expanded_outline;

    let loc = ctx.cur_locale();
    let res = workspace.write().add_connected_node(&from_id, None, None);
    match res {
      Ok((new_id, edge_id)) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        ctx.sync_peers_to_js(&workspace.read());
        let sel = workspace.read().selected.clone();
        ctx.sync_selection_to_js(sel.as_ref());
        ctx.push_notice(
          loc.t("Node Added & Connected", "已新建并连接节点"),
          if loc.is_zh() {
            format!("已新建节点「{new_id}」并通过 {edge_id} 连接。")
          } else {
            format!("Added '{new_id}' connected via {edge_id}.")
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => ctx.push_notice(
        loc.t("Add Connected Node Failed", "新建连线节点失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_start_connect_mode(mut self, from_id: String) {
    let mut ctx = self;
    let mut viewport_channel = ctx.viewport_channel;

    let loc = ctx.cur_locale();
    if let Some(eval) = viewport_channel.peek().as_ref() {
      let _ = eval.send(ViewportCommand::StartConnectMode {
        from_id: from_id.clone(),
        from_side: None,
      });
    }
    ctx.push_notice(
      loc.t("Connect Mode", "连线模式"),
      if loc.is_zh() {
        format!("请点击目标节点以从「{from_id}」建立连线（按 Esc 或右键取消）。")
      } else {
        format!("Click any target node to connect from '{from_id}' (Esc or right-click to cancel).")
      },
      NoticeLevel::Info,
    );
  }

  pub fn do_auto_layout(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;

    let loc = ctx.cur_locale();
    let res = workspace.write().auto_layout();
    match res {
      Ok(true) => {
        ctx.sync_peers_to_js(&workspace.read());
        ctx.push_notice(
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
      Ok(false) => ctx.push_notice(
        loc.t("Already Auto-Laid Out", "当前已是自动布局"),
        loc
          .t(
            "No pinned node positions or manual bends to clear.",
            "没有需要清理的固定节点坐标或手动拐点。",
          )
          .to_owned(),
        NoticeLevel::Info,
      ),
      Err(err) => ctx.push_notice(
        loc.t("Auto-Layout Failed", "自动重排失败"),
        err,
        NoticeLevel::Error,
      ),
    }
  }

  pub fn do_insert_node_on_edge(mut self, edge_key: String, svg_pos: Option<(f64, f64)>) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut expanded_outline = ctx.expanded_outline;

    let loc = ctx.cur_locale();
    let res = workspace.write().insert_node_on_edge(&edge_key, svg_pos);
    match res {
      Ok(new_id) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        ctx.sync_peers_to_js(&workspace.read());
        let sel = workspace.read().selected.clone();
        ctx.sync_selection_to_js(sel.as_ref());
        ctx.push_notice(
          loc.t("Inserted Node on Edge", "已在线上插入节点"),
          if loc.is_zh() {
            format!("已通过新节点「{new_id}」拆分连线 {edge_key}（⌘Z 可撤回）。")
          } else {
            format!("Split {edge_key} through new node '{new_id}' (⌘Z to undo).")
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => ctx.push_notice(
        loc.t("Insert Node Failed", "插入节点失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_reverse_edge(mut self, edge_key: String) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut expanded_outline = ctx.expanded_outline;

    let loc = ctx.cur_locale();
    let res = workspace.write().reverse_edge(&edge_key);
    match res {
      Ok(new_key) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        ctx.sync_peers_to_js(&workspace.read());
        let sel = workspace.read().selected.clone();
        ctx.sync_selection_to_js(sel.as_ref());
        ctx.push_notice(
          loc.t("Edge Reversed", "已反转连线方向"),
          if loc.is_zh() {
            format!("已反转连线 {new_key} 的方向（节点坐标保持不变）。")
          } else {
            format!("Reversed direction of {new_key} (node positions preserved).")
          },
          NoticeLevel::Info,
        );
      }
      Err(err) => ctx.push_notice(
        loc.t("Reverse Failed", "反转方向失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_disconnect_node_edges(mut self, node_id: String) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut expanded_outline = ctx.expanded_outline;

    let loc = ctx.cur_locale();
    let res = workspace.write().disconnect_node_edges(&node_id);
    match res {
      Ok(0) => ctx.push_notice(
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
        ctx.sync_peers_to_js(&workspace.read());
        let sel = workspace.read().selected.clone();
        ctx.sync_selection_to_js(sel.as_ref());
        ctx.push_notice(
          loc.t("Edges Disconnected", "已断开关联连线"),
          if loc.is_zh() {
            format!("已断开节点「{node_id}」的 {count} 条连线（节点坐标保持不变）。")
          } else {
            format!("Disconnected {count} edge(s) from '{node_id}' (node positions preserved).")
          },
          NoticeLevel::Info,
        );
      }
      Err(err) => ctx.push_notice(
        loc.t("Disconnect Failed", "断线失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_duplicate_selected(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut expanded_outline = ctx.expanded_outline;

    let loc = ctx.cur_locale();
    let res = workspace.write().duplicate_selected_node();
    match res {
      Ok(dup_id) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        ctx.sync_peers_to_js(&workspace.read());
        ctx.focus_and_sync(&dup_id);
        ctx.push_notice(
          loc.t("Node Duplicated", "已复制节点"),
          if loc.is_zh() {
            format!("已复制生成节点「{dup_id}」（⌘Z 可撤销）。")
          } else {
            format!("Duplicated node as '{dup_id}' (⌘Z to undo).")
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => ctx.push_notice(
        loc.t("Duplicate Skipped", "未执行复制"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_connect_nodes(
    mut self,
    from_id: String,
    to_id: String,
    label: Option<String>,
    style: NewEdgeStyle,
  ) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut connect_label = ctx.connect_label;
    let mut expanded_outline = ctx.expanded_outline;

    let loc = ctx.cur_locale();
    let res = workspace
      .write()
      .add_edge_styled(&from_id, &to_id, label, style, None, None);
    match res {
      Ok(edge_id) => {
        connect_label.set(String::new());
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        ctx.sync_peers_to_js(&workspace.read());
        let sel = workspace.read().selected.clone();
        ctx.sync_selection_to_js(sel.as_ref());
        ctx.push_notice(
          loc.t("Connected", "连线已创建"),
          if loc.is_zh() {
            format!("已新建连线「{edge_id}」（{from_id} → {to_id}）。")
          } else {
            format!("Created edge '{edge_id}' ({from_id} → {to_id}).")
          },
          NoticeLevel::Success,
        );
      }
      Err(err) => ctx.push_notice(
        loc.t("Connect Failed", "连线失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_commit_class_cards(mut self, edge_key: String) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut edge_from_card_draft = ctx.edge_from_card_draft;
    let mut edge_to_card_draft = ctx.edge_to_card_draft;

    let loc = ctx.cur_locale();
    let fc = edge_from_card_draft();
    let tc = edge_to_card_draft();
    let res = workspace.write().set_class_relation_cardinalities(
      &edge_key,
      (!fc.trim().is_empty()).then_some(fc.as_str()),
      (!tc.trim().is_empty()).then_some(tc.as_str()),
    );
    match res {
      Ok(true) => {
        ctx.sync_peers_to_js(&workspace.read());
        ctx.push_notice(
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
      Err(err) => ctx.push_notice(
        loc.t("Update Failed", "更新失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_commit_state_action(mut self, edge_key: String) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut edge_state_action_draft = ctx.edge_state_action_draft;

    let loc = ctx.cur_locale();
    let act = edge_state_action_draft();
    let res = workspace
      .write()
      .set_state_transition_action(&edge_key, (!act.trim().is_empty()).then_some(act.as_str()));
    match res {
      Ok(true) => {
        ctx.sync_peers_to_js(&workspace.read());
        ctx.push_notice(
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
      Err(err) => ctx.push_notice(
        loc.t("Update Failed", "更新失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_commit_state_node_actions(mut self, node_id: String, kind: StateKind) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut node_state_entry_draft = ctx.node_state_entry_draft;
    let mut node_state_exit_draft = ctx.node_state_exit_draft;

    let entry = node_state_entry_draft();
    let exit = node_state_exit_draft();
    let res = workspace.write().set_state_node_semantics(
      &node_id,
      kind,
      (!entry.trim().is_empty()).then_some(entry.as_str()),
      (!exit.trim().is_empty()).then_some(exit.as_str()),
    );
    match res {
      Ok(true) => ctx.sync_peers_to_js(&workspace.read()),
      Ok(false) => {}
      Err(err) => ctx.push_notice(
        ctx.cur_locale().t("Update Failed", "更新失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_commit_mindmap_badge(mut self, node_id: String, side: Option<MindmapSide>) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut node_mm_badge_draft = ctx.node_mm_badge_draft;

    let badge = node_mm_badge_draft();
    let res = workspace.write().set_mindmap_node_meta(
      &node_id,
      side,
      (!badge.trim().is_empty()).then_some(badge.as_str()),
    );
    match res {
      Ok(true) => ctx.sync_peers_to_js(&workspace.read()),
      Ok(false) => {}
      Err(err) => ctx.push_notice(
        ctx.cur_locale().t("Update Failed", "更新失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_commit_c4_technology(mut self, node_id: String, kind: C4ElementKind, external: bool) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let node_mm_badge_draft = ctx.node_mm_badge_draft;

    let tech = node_mm_badge_draft();
    let res = workspace.write().set_c4_element_semantics(
      &node_id,
      kind,
      (!tech.trim().is_empty()).then_some(tech.as_str()),
      external,
    );
    match res {
      Ok(true) => ctx.sync_peers_to_js(&workspace.read()),
      Ok(false) => {}
      Err(err) => ctx.push_notice(
        ctx.cur_locale().t("Update Failed", "更新失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_commit_gantt_task(
    mut self,
    node_id: String,
    status: GanttTaskStatus,
    progress: Option<u8>,
  ) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let start = (ctx.node_state_entry_draft)();
    let duration = (ctx.node_state_exit_draft)();
    let owner = (ctx.node_mm_badge_draft)();

    let res = workspace.write().set_gantt_task_semantics(
      &node_id,
      status,
      progress,
      (!start.trim().is_empty()).then_some(start.as_str()),
      (!duration.trim().is_empty()).then_some(duration.as_str()),
      (!owner.trim().is_empty()).then_some(owner.as_str()),
    );
    match res {
      Ok(true) => ctx.sync_peers_to_js(&workspace.read()),
      Ok(false) => {}
      Err(err) => ctx.push_notice(
        ctx.cur_locale().t("Update Failed", "更新失败"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_align_selected(mut self, kind: NodeAlignKind) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;

    let loc = ctx.cur_locale();
    let res = workspace.write().align_selected_nodes(kind);
    match res {
      Ok(true) => {
        ctx.sync_peers_to_js(&workspace.read());
        ctx.push_notice(
          i18n::align_label(loc, kind),
          loc
            .t("Aligned selected nodes cleanly.", "已对齐所选节点。")
            .to_owned(),
          NoticeLevel::Info,
        );
      }
      Ok(false) => {}
      Err(err) => ctx.push_notice(
        loc.t("Align Skipped", "未执行对齐"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_distribute_selected(mut self, axis: NodeDistributeAxis) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;

    let loc = ctx.cur_locale();
    let res = workspace.write().distribute_selected_nodes(axis);
    match res {
      Ok(true) => {
        ctx.sync_peers_to_js(&workspace.read());
        ctx.push_notice(
          i18n::distribute_label(loc, axis),
          loc
            .t("Evenly distributed selected nodes.", "已等距分布所选节点。")
            .to_owned(),
          NoticeLevel::Info,
        );
      }
      Ok(false) => {}
      Err(err) => ctx.push_notice(
        loc.t("Distribute Skipped", "未执行分布"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_delete_multi_selected(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut expanded_outline = ctx.expanded_outline;

    let loc = ctx.cur_locale();
    let ids = workspace.read().multi_selected_nodes.clone();
    let res = workspace.write().delete_multi_nodes(&ids);
    match res {
      Ok(count) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        ctx.sync_peers_to_js(&workspace.read());
        ctx.sync_selection_to_js(None);
        ctx.push_notice(
          loc.t("Deleted Nodes", "已批量删除节点"),
          if loc.is_zh() {
            format!("已删除 {count} 个选中节点（⌘Z 可撤销）。")
          } else {
            format!("Removed {count} selected node(s) (⌘Z to undo).")
          },
          NoticeLevel::Info,
        );
      }
      Err(err) => ctx.push_notice(
        loc.t("Delete Skipped", "未执行删除"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_select_all_nodes(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;

    let loc = ctx.cur_locale();
    let count = workspace.write().select_all_nodes();
    let sel = workspace.read().selected.clone();
    ctx.sync_selection_to_js(sel.as_ref());
    if count > 0 {
      ctx.push_notice(
        loc.t("Selected All Nodes", "已全选节点"),
        if loc.is_zh() {
          format!("已选中全部 {count} 个可移动节点，拖动任意节点即可批量平移。")
        } else {
          format!("Selected {count} movable node(s). Drag any node to move together.")
        },
        NoticeLevel::Info,
      );
    }
  }

  pub fn do_redo(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;

    let loc = ctx.cur_locale();
    let res = workspace.write().redo();
    match res {
      Ok(Some(label)) => {
        ctx.sync_peers_to_js(&workspace.read());
        ctx.push_notice(loc.t("Redone", "已重做"), label, NoticeLevel::Info);
      }
      Ok(None) => {}
      Err(err) => ctx.push_notice(loc.t("Redo Failed", "重做失败"), err, NoticeLevel::Error),
    }
  }

  pub fn apply_zoom_factor(mut self, factor: f64) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut stage_size = ctx.stage_size;

    let (vw, vh) = *stage_size.peek();
    let next = workspace
      .read()
      .camera
      .zoom_around(vw * 0.5, vh * 0.5, factor);
    workspace.write().camera = next;
    ctx.sync_camera_to_js(next);
  }

  pub fn apply_fit(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut stage_size = ctx.stage_size;

    let (vw, vh) = *stage_size.peek();
    let (cw, ch) = {
      let ws = workspace.read();
      (f64::from(ws.rendered.width), f64::from(ws.rendered.height))
    };
    let next = ViewportCamera::fit_stage(cw, ch, vw, vh);
    workspace.write().camera = next;
    ctx.sync_camera_to_js(next);
  }

  pub fn apply_zoom_100(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;

    let next = ViewportCamera::default();
    workspace.write().camera = next;
    ctx.sync_camera_to_js(next);
  }

  pub fn do_reset_overrides(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;

    let loc = ctx.cur_locale();
    let res = workspace.write().reset_all_overrides();
    match res {
      Ok(true) => {
        ctx.sync_peers_to_js(&workspace.read());
        ctx.push_notice(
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
      Ok(false) => ctx.push_notice(
        loc.t("No Overrides", "无视觉覆写"),
        loc
          .t(
            "Document already uses pure semantic layout.",
            "当前图表已处于纯语义自动布局状态。",
          )
          .to_owned(),
        NoticeLevel::Info,
      ),
      Err(err) => ctx.push_notice(loc.t("Reset Failed", "重置失败"), err, NoticeLevel::Error),
    }
  }

  pub fn do_delete_entity(mut self, sel: EntitySelection) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut expanded_outline = ctx.expanded_outline;

    let loc = ctx.cur_locale();
    let res = workspace.write().delete_entity(&sel);
    match res {
      Ok(outcome) => {
        let next_expanded = default_expanded_outline_ids(&workspace.read().outline);
        expanded_outline.set(next_expanded);
        ctx.sync_selection_to_js(None);
        ctx.sync_peers_to_js(&workspace.read());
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
        ctx.push_notice(loc.t("Deleted", "已删除"), desc, NoticeLevel::Info);
      }
      Err(err) => ctx.push_notice(
        loc.t("Delete Blocked", "无法删除"),
        err,
        NoticeLevel::Warning,
      ),
    }
  }

  pub fn do_commit_doc_title(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut doc_title_draft = ctx.doc_title_draft;

    let loc = ctx.cur_locale();
    let draft = doc_title_draft();
    let res = workspace.write().set_doc_title(&draft);
    match res {
      Ok(true) => {
        ctx.sync_peers_to_js(&workspace.read());
        ctx.push_notice(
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
        ctx.push_notice(
          loc.t("Rename Rejected", "重命名被拒绝"),
          err,
          NoticeLevel::Warning,
        );
      }
    }
  }

  pub fn do_commit_entity_rename(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut entity_label_draft = ctx.entity_label_draft;
    let mut entity_subtitle_draft = ctx.entity_subtitle_draft;

    let loc = ctx.cur_locale();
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
        ctx.sync_peers_to_js(&workspace.read());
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
        ctx.push_notice(loc.t("Renamed", "已重命名"), desc, NoticeLevel::Success);
      }
      Ok(false) => {}
      Err(err) => {
        entity_label_draft.set(fields.primary);
        entity_subtitle_draft.set(fields.secondary.unwrap_or_default());
        ctx.push_notice(
          loc.t("Rename Rejected", "重命名被拒绝"),
          err,
          NoticeLevel::Warning,
        );
      }
    }
  }

  pub fn do_copy_png(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut export_scale = ctx.export_scale;
    let mut export_in_progress = ctx.export_in_progress;

    let loc = ctx.cur_locale();
    if export_in_progress.peek().is_some() {
      ctx.push_notice(
        loc.t("Export Busy", "正在导出中"),
        loc
          .t(
            "Wait for the current background export to finish before starting another.",
            "请等待当前后台导出任务完成后再重试。",
          )
          .to_owned(),
        NoticeLevel::Info,
      );
      return;
    }
    let scale = *export_scale.peek();
    let (doc, font_dir, icon_dir) = {
      let ws = workspace.peek();
      (
        ws.effective_render_doc(),
        ws.effective_font_dir(),
        ws.effective_icon_dir(),
      )
    };
    let label = if loc.is_zh() {
      format!("正在拷贝 {scale:.0}× PNG…")
    } else {
      format!("Copying {scale:.0}× PNG…")
    };
    export_in_progress.set(Some(label));

    spawn(async move {
      #[cfg(target_os = "macos")]
      let res = run_in_export_thread_with_dirs(font_dir, icon_dir, move |engine| {
        render_clipboard_png_with_engine(engine, &doc, scale)
      })
      .await;
      #[cfg(not(target_os = "macos"))]
      let res = run_in_export_thread_with_dirs(font_dir, icon_dir, move |engine| {
        render_clipboard_rgba_with_engine(engine, &doc, scale)
      })
      .await;

      export_in_progress.set(None);
      let loc = ctx.cur_locale();
      #[cfg(target_os = "macos")]
      match res {
        Ok(png) => match clipboard::copy_png_bytes(&png.bytes) {
          Ok((w, h)) => ctx.push_notice(
            loc.t("Copied PNG", "已拷贝 PNG"),
            if loc.is_zh() {
              format!("已拷贝 {w}×{h} PNG ({scale:.0}x) 图片至系统剪贴板。")
            } else {
              format!("Copied {w}×{h} PNG ({scale:.0}x) image to system clipboard.")
            },
            NoticeLevel::Success,
          ),
          Err(err) => ctx.push_notice(
            loc.t("Clipboard Error", "剪贴板异常"),
            err,
            NoticeLevel::Error,
          ),
        },
        Err(err) => ctx.push_notice(
          loc.t("PNG Copy Failed", "PNG 拷贝失败"),
          err,
          NoticeLevel::Error,
        ),
      }
      #[cfg(not(target_os = "macos"))]
      match res {
        Ok(img) => match clipboard::copy_rgba_image(&img) {
          Ok(()) => ctx.push_notice(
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
          Err(err) => ctx.push_notice(
            loc.t("Clipboard Error", "剪贴板异常"),
            err,
            NoticeLevel::Error,
          ),
        },
        Err(err) => ctx.push_notice(
          loc.t("PNG Copy Failed", "PNG 拷贝失败"),
          err,
          NoticeLevel::Error,
        ),
      }
    });
  }

  pub fn do_copy_svg(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;

    let loc = ctx.cur_locale();
    let svg = workspace.read().clipboard_svg().to_owned();
    let kb = (svg.len() / 1024).max(1);
    match clipboard::copy_text(&svg) {
      Ok(()) => ctx.push_notice(
        loc.t("Copied SVG", "已拷贝 SVG"),
        if loc.is_zh() {
          format!("已拷贝纯标准 SVG ({kb} KB) 至系统剪贴板。")
        } else {
          format!("Copied pure standard SVG ({kb} KB) to system clipboard.")
        },
        NoticeLevel::Success,
      ),
      Err(err) => ctx.push_notice(
        loc.t("Clipboard Error", "剪贴板异常"),
        err,
        NoticeLevel::Error,
      ),
    }
  }

  pub fn do_copy_url(mut self, label_en: &str, label_zh: &str, url: &str) {
    let mut ctx = self;
    let loc = ctx.cur_locale();
    match clipboard::copy_text(url) {
      Ok(()) => {
        let title = if loc.is_zh() {
          format!("已拷贝{label_zh}")
        } else {
          format!("Copied {label_en}")
        };
        ctx.push_notice(&title, url.to_owned(), NoticeLevel::Success);
      }
      Err(err) => ctx.push_notice(
        loc.t("Clipboard Error", "剪贴板异常"),
        err,
        NoticeLevel::Error,
      ),
    }
  }

  pub fn do_copy_ir(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;

    let loc = ctx.cur_locale();
    let fmt_label = workspace.read().format.label();
    let res = workspace.read().clipboard_ir();
    match res {
      Ok(source) => match clipboard::copy_text(&source) {
        Ok(()) => ctx.push_notice(
          loc.t("Copied IR", "已拷贝 IR 源码"),
          if loc.is_zh() {
            format!("已拷贝规范 {fmt_label} 源码至系统剪贴板。")
          } else {
            format!("Copied canonical {fmt_label} source to system clipboard.")
          },
          NoticeLevel::Success,
        ),
        Err(err) => ctx.push_notice(
          loc.t("Clipboard Error", "剪贴板异常"),
          err,
          NoticeLevel::Error,
        ),
      },
      Err(err) => ctx.push_notice(
        loc.t("IR Copy Failed", "IR 拷贝失败"),
        err,
        NoticeLevel::Error,
      ),
    }
  }

  pub fn do_export_single_as(mut self, format: SingleExportFormat) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut export_scale = ctx.export_scale;
    let mut last_exports = ctx.last_exports;
    let mut export_in_progress = ctx.export_in_progress;

    let loc = ctx.cur_locale();
    if export_in_progress.peek().is_some() {
      ctx.push_notice(
        loc.t("Export Busy", "正在导出中"),
        loc
          .t(
            "Wait for the current background export to finish before starting another.",
            "请等待当前后台导出任务完成后再重试。",
          )
          .to_owned(),
        NoticeLevel::Info,
      );
      return;
    }
    let suggested = workspace.peek().suggested_single_export_filename(format);
    let scale = *export_scale.peek();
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
        let loc_now = ctx.cur_locale();
        let label = if loc_now.is_zh() {
          format!("正在导出 {}…", format.label())
        } else {
          format!("Exporting {}…", format.label())
        };
        export_in_progress.set(Some(label));
        let (doc, cached_svg, font_dir, icon_dir) = {
          let ws = workspace.peek();
          let svg = (format == SingleExportFormat::Svg).then(|| ws.rendered.svg.clone());
          (
            ws.effective_render_doc(),
            svg,
            ws.effective_font_dir(),
            ws.effective_icon_dir(),
          )
        };
        let res = run_in_export_thread_with_dirs(font_dir, icon_dir, move |engine| {
          export_single_file_with_engine(
            engine,
            &doc,
            cached_svg.as_deref(),
            &target,
            format,
            scale,
          )
        })
        .await;
        export_in_progress.set(None);
        let loc_done = ctx.cur_locale();
        match res {
          Ok(art) => {
            let kb = (art.bytes / 1024).max(1);
            let display = art.path.display().to_string();
            last_exports.set(vec![art]);
            ctx.push_notice(
              loc_done.t("Exported File", "导出成功"),
              if loc_done.is_zh() {
                format!("已将 {} ({kb} KB) 写入 {display}。", format.label())
              } else {
                format!("Wrote {} ({kb} KB) to {display}.", format.label())
              },
              NoticeLevel::Success,
            );
          }
          Err(err) => ctx.push_notice(
            loc_done.t("Export Failed", "导出失败"),
            err,
            NoticeLevel::Error,
          ),
        }
      }
    });
  }

  pub fn do_export_bundle(mut self) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut export_dir = ctx.export_dir;
    let mut export_svg = ctx.export_svg;
    let mut export_png = ctx.export_png;
    let mut export_pdf = ctx.export_pdf;
    let mut export_pptx = ctx.export_pptx;
    let mut export_scale = ctx.export_scale;
    let mut export_themes = ctx.export_themes;
    let mut last_exports = ctx.last_exports;
    let mut export_in_progress = ctx.export_in_progress;

    let loc = ctx.cur_locale();
    if export_in_progress.peek().is_some() {
      ctx.push_notice(
        loc.t("Export Busy", "正在导出中"),
        loc
          .t(
            "Wait for the current background export to finish before starting another.",
            "请等待当前后台导出任务完成后再重试。",
          )
          .to_owned(),
        NoticeLevel::Info,
      );
      return;
    }
    let opts = ExportOptions {
      output_dir: PathBuf::from(export_dir.peek().clone()),
      svg: *export_svg.peek(),
      png: *export_png.peek(),
      pdf: *export_pdf.peek(),
      pptx: *export_pptx.peek(),
      png_scale: *export_scale.peek(),
      themes: *export_themes.peek(),
    };
    let (doc, font_dir, icon_dir) = {
      let ws = workspace.peek();
      (
        ws.effective_render_doc(),
        ws.effective_font_dir(),
        ws.effective_icon_dir(),
      )
    };
    let label = loc.t("Exporting bundle…", "正在后台批量导出…").to_owned();
    export_in_progress.set(Some(label));

    spawn(async move {
      let out_dir = opts.output_dir.clone();
      let res = run_in_export_thread_with_dirs(font_dir, icon_dir, move |engine| {
        export_bundle_with_engine(engine, &doc, &opts)
      })
      .await;
      export_in_progress.set(None);
      let loc = ctx.cur_locale();
      match res {
        Ok(artifacts) => {
          let total_kb: usize = artifacts.iter().map(|a| a.bytes).sum::<usize>() / 1024;
          let count = artifacts.len();
          last_exports.set(artifacts);
          ctx.push_notice(
            loc.t("Export Complete", "批量导出完成"),
            if loc.is_zh() {
              format!(
                "已写入 {count} 个文件（共 {total_kb} KB）至 {}。",
                out_dir.display()
              )
            } else {
              format!(
                "Wrote {count} file(s) ({total_kb} KB) to {}.",
                out_dir.display()
              )
            },
            NoticeLevel::Success,
          );
        }
        Err(err) => ctx.push_notice(loc.t("Export Failed", "导出失败"), err, NoticeLevel::Error),
      }
    });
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

  pub fn handle_viewport_event(mut self, ev: ViewportEvent) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut right_tab = ctx.right_tab;
    let mut stage_size = ctx.stage_size;
    let mut has_initial_fit = ctx.has_initial_fit;
    let mut editor_draft = ctx.editor_draft;
    let mut last_synced_source = ctx.last_synced_source;
    let mut auto_apply = ctx.auto_apply;
    let mut auto_apply_seq = ctx.auto_apply_seq;
    let mut expanded_outline = ctx.expanded_outline;
    let mut context_menu = ctx.context_menu;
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
              ctx.sync_camera_to_js(next);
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
        ctx.sync_camera_to_js(next);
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
          ctx.sync_selection_to_js(sel.as_ref());
        } else {
          let next_sel = entity_id.map(|id| EntitySelection {
            id,
            kind: parsed_kind,
          });
          workspace.write().set_single_selection(next_sel.clone());
          ctx.sync_selection_to_js(next_sel.as_ref());
        }
      }
      ViewportEvent::MarqueeSelect { node_ids } => {
        context_menu.set(None);
        workspace.write().set_multi_node_selection(node_ids);
        let sel = workspace.peek().selected.clone();
        ctx.sync_selection_to_js(sel.as_ref());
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
        ctx.sync_selection_to_js(Some(&next_sel));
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
            ctx.sync_peers_to_js(&workspace.peek());
            let sel = workspace.peek().selected.clone();
            ctx.sync_selection_to_js(sel.as_ref());
            let loc = ctx.cur_locale();
            ctx.push_notice(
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
            ctx.sync_peers_to_js(&workspace.peek());
          }
          Err(err) => ctx.push_notice(
            ctx.cur_locale().t("Drag Commit Failed", "移动提交失败"),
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
            ctx.sync_peers_to_js(&workspace.peek());
            let sel = workspace.peek().selected.clone();
            ctx.sync_selection_to_js(sel.as_ref());
            let loc = ctx.cur_locale();
            ctx.push_notice(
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
            ctx.sync_peers_to_js(&workspace.peek());
          }
          Err(err) => ctx.push_notice(
            ctx.cur_locale().t("Batch Move Failed", "批量移动失败"),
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
            ctx.sync_peers_to_js(&workspace.peek());
            let loc = ctx.cur_locale();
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
            ctx.push_notice(
              loc.t("Edge Route Updated", "连线路径已更新"),
              msg,
              NoticeLevel::Info,
            );
          }
          Ok(false) => {
            ctx.sync_peers_to_js(&workspace.peek());
          }
          Err(err) => ctx.push_notice(
            ctx.cur_locale().t("Waypoint Update Failed", "拐点更新失败"),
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
            ctx.sync_peers_to_js(&ws);
            let sel = ws.selected.clone();
            drop(ws);
            ctx.sync_selection_to_js(sel.as_ref());
            let loc = ctx.cur_locale();
            ctx.push_notice(
              loc.t("Connected", "连线已创建"),
              if loc.is_zh() {
                format!("已新建连线 {edge_id}（{from_id} → {to_id}）。")
              } else {
                format!("Created edge {edge_id} ({from_id} → {to_id}).")
              },
              NoticeLevel::Success,
            );
          }
          Err(err) => ctx.push_notice(
            ctx.cur_locale().t("Connect Failed", "连线失败"),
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
        let res = workspace
          .write()
          .add_connected_node(&from_id, Some((svg_x, svg_y)), from_side);
        match res {
          Ok((new_id, edge_id)) => {
            let ws = workspace.peek();
            ctx.sync_peers_to_js(&ws);
            let sel = ws.selected.clone();
            let next_expanded = default_expanded_outline_ids(&ws.outline);
            drop(ws);
            expanded_outline.set(next_expanded);
            ctx.sync_selection_to_js(sel.as_ref());
            let loc = ctx.cur_locale();
            ctx.push_notice(
              loc.t("Node Created & Connected", "已新建并连接节点"),
              if loc.is_zh() {
                format!("已新建节点 {new_id} 并通过 {edge_id} 连接。")
              } else {
                format!("Added {new_id} connected via {edge_id}.")
              },
              NoticeLevel::Success,
            );
          }
          Err(err) => ctx.push_notice(
            ctx
              .cur_locale()
              .t("Create & Connect Failed", "新建连线失败"),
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
            ctx.sync_peers_to_js(&ws);
            let sel = ws.selected.clone();
            drop(ws);
            ctx.sync_selection_to_js(sel.as_ref());
            let loc = ctx.cur_locale();
            ctx.push_notice(
              loc.t("Edge Reconnected", "连线已改连"),
              if loc.is_zh() {
                format!("已将 {new_key} 重新连接至 {new_node_id}。")
              } else {
                format!("Rewired {new_key} to {new_node_id}.")
              },
              NoticeLevel::Info,
            );
          }
          Err(err) => ctx.push_notice(
            ctx.cur_locale().t("Reconnect Failed", "改连失败"),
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
            ctx.sync_peers_to_js(&ws);
            drop(ws);
            ctx.sync_selection_to_js(None);
            let loc = ctx.cur_locale();
            ctx.push_notice(
              loc.t("Edge Disconnected", "连线已断开"),
              if loc.is_zh() {
                format!("已移除连线 {edge_key}（节点坐标保持不变）。")
              } else {
                format!("Removed edge {edge_key} (node positions preserved).")
              },
              NoticeLevel::Info,
            );
          }
          Err(err) => ctx.push_notice(
            ctx.cur_locale().t("Disconnect Failed", "断线失败"),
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
          ctx.sync_selection_to_js(Some(sel));
        }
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
          return;
        }
        let draft = editor_draft.peek().clone();
        let res = workspace.write().apply_editor_source(&draft);
        if let Ok(changed) = res {
          last_synced_source.set(draft);
          if changed {
            let next_expanded = default_expanded_outline_ids(&workspace.peek().outline);
            expanded_outline.set(next_expanded);
            ctx.sync_peers_to_js(&workspace.peek());
          }
        }
      }
    }
  }

  pub fn handle_file_drop(mut self, event: DragEvent) {
    let mut ctx = self;
    let mut file_drop_active = ctx.file_drop_active;
    let mut file_drag_depth = ctx.file_drag_depth;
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
    let kind = match classify_dropped_file(&path) {
      DroppedFileKind::IrDocument => match std::fs::read_to_string(&path) {
        Ok(content) => classify_dropped_file_with_content(&path, &content),
        Err(_) => DroppedFileKind::IrDocument,
      },
      other => other,
    };
    match kind {
      DroppedFileKind::IrDocument => {
        ctx.request_replace_action(PendingReplaceAction::OpenPath(path));
      }
      DroppedFileKind::Mermaid
      | DroppedFileKind::Sql
      | DroppedFileKind::Cargo
      | DroppedFileKind::OpenApi
      | DroppedFileKind::Compose
      | DroppedFileKind::Prisma
      | DroppedFileKind::Kubernetes
      | DroppedFileKind::Protobuf
      | DroppedFileKind::GraphQl => {
        ctx.request_replace_action(PendingReplaceAction::ImportExternalPath(path));
      }
      DroppedFileKind::Unsupported => {
        let loc = ctx.cur_locale();
        ctx.push_notice(
          loc.t("Unsupported File", "不支持的文件类型"),
          if loc.is_zh() {
            format!(
              "请拖入 .specdraw.yaml / .json / .specdraw、.mmd、.sql、.prisma、compose.yaml、Kubernetes 清单、Cargo.toml 或 OpenAPI 文件（当前为 {}）。",
              format_recent_label(&path)
            )
          } else {
            format!(
              "Drop a .specdraw.yaml/.json/.specdraw diagram or a .mmd, .sql, .prisma, compose.yaml, Kubernetes YAML/JSON, Cargo.toml, or OpenAPI file (got {}).",
              format_recent_label(&path)
            )
          },
          NoticeLevel::Warning,
        );
      }
    }
  }

  pub fn handle_global_keydown(mut self, event: KeyboardEvent) {
    let mut ctx = self;
    let mut workspace = ctx.workspace;
    let mut minimap_open = ctx.minimap_open;
    let mut context_menu = ctx.context_menu;
    let mut command_open = ctx.command_open;
    let mut mermaid_open = ctx.mermaid_open;
    let mut new_dialog_open = ctx.new_dialog_open;
    let mut pending_replace = ctx.pending_replace;
    let mut shortcuts_open = ctx.shortcuts_open;
    let mut settings_open = ctx.settings_open;
    let mut about_open = ctx.about_open;
    let mut viewport_channel = ctx.viewport_channel;
    let mods = event.modifiers();
    if event.key() == Key::Escape {
      if let Some(eval) = viewport_channel.peek().as_ref() {
        let _ = eval.send(ViewportCommand::CancelConnectMode);
      }
      if pending_replace.read().is_some() {
        pending_replace.set(None);
      } else if about_open() {
        about_open.set(false);
      } else if settings_open() {
        settings_open.set(false);
      } else if shortcuts_open() {
        shortcuts_open.set(false);
      } else if context_menu.read().is_some() {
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
        ctx.sync_selection_to_js(None);
      }
      return;
    }
    let overlays_open = pending_replace.read().is_some()
      || about_open()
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
            ctx.do_start_connect_mode(nid);
          }
          return;
        }
        if matches!(event.key(), Key::Delete | Key::Backspace) {
          if workspace.read().multi_selected_nodes.len() >= 2 {
            event.prevent_default();
            ctx.do_delete_multi_selected();
            return;
          }
          let target_sel = workspace.read().selected.clone();
          if let Some(sel) = target_sel
            && workspace.read().can_delete_entity(&sel)
          {
            event.prevent_default();
            ctx.do_delete_entity(sel);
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
              ctx.sync_peers_to_js(&workspace.read());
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
            if workspace
              .write()
              .nudge_selected_node(dx, dy)
              .unwrap_or(false)
            {
              ctx.sync_peers_to_js(&workspace.read());
            }
          }
        }
      }
      return;
    }
    match event.key() {
      Key::Character(ref ch) if ch.eq_ignore_ascii_case("a") && !mods.shift() => {
        event.prevent_default();
        ctx.do_select_all_nodes();
      }
      Key::Character(ref ch) if ch.eq_ignore_ascii_case("k") => {
        event.prevent_default();
        command_open.set(!command_open());
      }
      Key::Character(ref ch) if ch.eq_ignore_ascii_case("n") && !mods.shift() => {
        event.prevent_default();
        ctx.request_replace_action(PendingReplaceAction::OpenNewDialog);
      }
      Key::Character(ref ch) if ch.eq_ignore_ascii_case("m") && mods.shift() => {
        event.prevent_default();
        ctx.request_replace_action(PendingReplaceAction::OpenMermaidDialog);
      }
      Key::Character(ref ch) if ch.eq_ignore_ascii_case("o") => {
        event.prevent_default();
        ctx.request_replace_action(PendingReplaceAction::OpenFileDialog);
      }
      Key::Character(ref ch) if ch.eq_ignore_ascii_case("r") && !mods.shift() => {
        event.prevent_default();
        if workspace.read().file_path.is_some() {
          ctx.do_reload_from_disk();
        }
      }
      Key::Character(ref ch) if ch == "[" => {
        event.prevent_default();
        ctx.do_toggle_left_panel();
      }
      Key::Character(ref ch) if ch == "]" => {
        event.prevent_default();
        ctx.do_toggle_right_panel();
      }
      Key::Character(ref ch) if ch == "\\" => {
        event.prevent_default();
        ctx.do_toggle_zen_mode();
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
        ctx.do_save_as();
      }
      Key::Character(ref ch) if ch.eq_ignore_ascii_case("s") => {
        event.prevent_default();
        ctx.do_save();
      }
      Key::Character(ref ch) if ch.eq_ignore_ascii_case("c") && mods.shift() => {
        event.prevent_default();
        ctx.do_copy_png();
      }
      Key::Character(ref ch) if ch.eq_ignore_ascii_case("c") && mods.alt() => {
        event.prevent_default();
        ctx.do_copy_svg();
      }
      Key::Character(ref ch) if ch.eq_ignore_ascii_case("e") && mods.shift() => {
        event.prevent_default();
        ctx.do_export_bundle();
      }
      Key::Character(ref ch) if ch.eq_ignore_ascii_case("z") && mods.shift() => {
        event.prevent_default();
        ctx.do_redo();
      }
      Key::Character(ref ch) if ch.eq_ignore_ascii_case("z") => {
        event.prevent_default();
        ctx.do_undo();
      }
      Key::Character(ref ch) if ch.eq_ignore_ascii_case("d") && !mods.shift() => {
        event.prevent_default();
        ctx.do_duplicate_selected();
      }
      Key::Character(ref ch) if ch.eq_ignore_ascii_case("y") => {
        event.prevent_default();
        ctx.do_redo();
      }
      Key::Character(ref ch) if ch == "0" => {
        event.prevent_default();
        ctx.apply_fit();
      }
      Key::Character(ref ch) if ch == "=" || ch == "+" => {
        event.prevent_default();
        ctx.apply_zoom_factor(1.2);
      }
      Key::Character(ref ch) if ch == "-" => {
        event.prevent_default();
        ctx.apply_zoom_factor(1.0 / 1.2);
      }
      _ => {}
    }
  }
}
