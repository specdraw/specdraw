//! Clipboard copy (PNG / SVG / IR / URL) and background file/bundle export actions.

#![allow(unused_mut)]

use std::path::PathBuf;

use dioxus::prelude::*;

use crate::clipboard;
use crate::i18n;
#[cfg(target_os = "macos")]
use crate::state::render_clipboard_png_with_engine;
#[cfg(not(target_os = "macos"))]
use crate::state::render_clipboard_rgba_with_engine;
use crate::state::{
  ExportOptions, NoticeLevel, SingleExportFormat, export_bundle_with_engine,
  export_single_file_with_engine, run_in_export_thread_with_dirs,
};
use crate::ui::StudioCtx;

impl StudioCtx {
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
}
