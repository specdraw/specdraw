//! File open/save/reload, external import, drop handling, templates, and Diff view actions.

#![allow(unused_mut)]

use std::path::PathBuf;

use dioxus::html::HasFileData;
use dioxus::prelude::*;
use specdraw_core::import::ImportTargetKind;
use specdraw_core::ir::DiagramKind;

use crate::i18n;
use crate::recent::{
  DroppedFileKind, classify_dropped_file, classify_dropped_file_with_content, format_recent_label,
  record_recent_file, remove_recent_file,
};
use crate::state::{
  BuiltInSample, NoticeLevel, ReloadOutcome, SourceFormat, default_expanded_outline_ids,
};
use crate::ui::{PendingReplaceAction, StudioCtx};
use crate::viewport::ViewportCamera;

impl StudioCtx {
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
          None,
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
          .add_filter("SpecDraw JSON", &["json", "specdraw"])
          .add_filter("SpecDraw Diagram", &["specdraw"])
          .add_filter("SpecDraw YAML", &["yaml", "yml", "specdraw"])
      } else {
        dialog
          .add_filter("SpecDraw YAML", &["yaml", "yml", "specdraw"])
          .add_filter("SpecDraw Diagram", &["specdraw"])
          .add_filter("SpecDraw JSON", &["json", "specdraw"])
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
        .add_filter("SpecDraw IR", &["specdraw", "yaml", "yml", "json"])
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
    let res = workspace
      .write()
      .import_external_source(&src, None, None, enhance, target);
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
          .add_filter("SpecDraw JSON", &["json", "specdraw"])
          .add_filter("SpecDraw Diagram", &["specdraw"])
          .add_filter("SpecDraw YAML", &["yaml", "yml", "specdraw"])
      } else {
        dialog
          .add_filter("SpecDraw YAML", &["yaml", "yml", "specdraw"])
          .add_filter("SpecDraw Diagram", &["specdraw"])
          .add_filter("SpecDraw JSON", &["json", "specdraw"])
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

  pub fn handle_external_open_path(self, path: PathBuf) {
    let mut ctx = self;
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
      | DroppedFileKind::GraphQl
      | DroppedFileKind::Terraform
      | DroppedFileKind::GitHubActions => {
        ctx.request_replace_action(PendingReplaceAction::ImportExternalPath(path));
      }
      DroppedFileKind::Unsupported => {
        let loc = ctx.cur_locale();
        ctx.push_notice(
          loc.t("Unsupported File", "不支持的文件类型"),
          if loc.is_zh() {
            format!(
              "请打开 .specdraw / .specdraw.yaml / .json，或 .mmd、.tf、.sql、.prisma、.proto、.graphql、compose.yaml、Kubernetes 清单、Cargo.toml 与 OpenAPI 文件（当前为 {}）。",
              format_recent_label(&path)
            )
          } else {
            format!(
              "Open a .specdraw / .specdraw.yaml / .json diagram or a .mmd, .tf, .sql, .prisma, .proto, .graphql, compose.yaml, Kubernetes YAML/JSON, Cargo.toml, or OpenAPI file (got {}).",
              format_recent_label(&path)
            )
          },
          NoticeLevel::Warning,
        );
      }
    }
  }

  pub fn handle_file_drop(mut self, event: DragEvent) {
    let mut file_drop_active = self.file_drop_active;
    let mut file_drag_depth = self.file_drag_depth;
    event.prevent_default();
    file_drag_depth.set(0);
    file_drop_active.set(false);
    let files = event.files();
    let Some(first) = files.first() else {
      return;
    };
    self.handle_external_open_path(first.path());
  }
}
