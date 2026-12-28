//! Right-pane Read-Only Visual Architecture Diff Navigator.
//!
//! Displays summary counters (`+added`, `~modified`, `-removed`, `BREAKING`),
//! quick baseline switchers (`Disk` / `Git HEAD`), and clickable entity rows that
//! focus the target node/group/edge on the canvas and scroll the IR editor.

use dioxus::prelude::*;
use dioxus_shadcn::{Badge, BadgeSize, BadgeVariant, Button, ButtonSize, ButtonVariant};

use crate::state::DiffBaseSource;
use crate::ui::StudioCtx;

#[derive(Clone)]
struct DiffNavRow {
  tag: &'static str,
  cls: &'static str,
  id: String,
  label: String,
  detail: String,
  can_locate: bool,
}

#[component]
pub(crate) fn DiffPanelBody() -> Element {
  let ctx = use_context::<StudioCtx>();
  let locale = ctx.locale();
  let ws_read = ctx.workspace.read();
  let has_file = ws_read.file_path.is_some();
  let Some(diff_state) = ws_read.active_diff.clone() else {
    return rsx! {};
  };
  drop(ws_read);

  let d = &diff_state.diff;
  let add_n = d.counts.total_added();
  let mod_n = d.counts.total_modified();
  let rem_n = d.counts.total_removed();
  let brk_n = d.counts.breaking_changes;

  let mut rows: Vec<DiffNavRow> = Vec::new();
  for g in &d.groups.added {
    rows.push(DiffNavRow {
      tag: "+ GROUP",
      cls: "is-add",
      id: g.id.clone(),
      label: g.label.clone(),
      detail: g.detail.clone().unwrap_or_default(),
      can_locate: true,
    });
  }
  for g in &d.groups.modified {
    let fields = g
      .changes
      .iter()
      .map(|c| c.field.as_str())
      .collect::<Vec<_>>()
      .join(", ");
    rows.push(DiffNavRow {
      tag: "~ GROUP",
      cls: "is-mod",
      id: g.id.clone(),
      label: g.label.clone(),
      detail: fields,
      can_locate: true,
    });
  }
  for g in &d.groups.removed {
    rows.push(DiffNavRow {
      tag: "- GROUP",
      cls: "is-rem",
      id: g.id.clone(),
      label: g.label.clone(),
      detail: locale.t("Removed", "已删除").to_owned(),
      can_locate: false,
    });
  }

  for n in &d.nodes.added {
    rows.push(DiffNavRow {
      tag: "+ NODE",
      cls: "is-add",
      id: n.id.clone(),
      label: n.label.clone(),
      detail: n.detail.clone().unwrap_or_default(),
      can_locate: true,
    });
  }
  for n in &d.nodes.modified {
    let fields = n
      .changes
      .iter()
      .map(|c| {
        if c.breaking {
          format!("{} [BREAKING]", c.field)
        } else {
          c.field.clone()
        }
      })
      .collect::<Vec<_>>()
      .join(", ");
    rows.push(DiffNavRow {
      tag: "~ NODE",
      cls: "is-mod",
      id: n.id.clone(),
      label: n.label.clone(),
      detail: fields,
      can_locate: true,
    });
  }
  for n in &d.nodes.removed {
    rows.push(DiffNavRow {
      tag: "- NODE",
      cls: "is-rem",
      id: n.id.clone(),
      label: n.label.clone(),
      detail: n
        .detail
        .as_deref()
        .map(|s| format!("{s} · [BREAKING]"))
        .unwrap_or_else(|| "[BREAKING]".to_owned()),
      can_locate: false,
    });
  }

  for e in &d.edges.added {
    rows.push(DiffNavRow {
      tag: "+ EDGE",
      cls: "is-add",
      id: e.id.clone(),
      label: e.label.clone(),
      detail: e.detail.clone().unwrap_or_default(),
      can_locate: true,
    });
  }
  for e in &d.edges.modified {
    let fields = e
      .changes
      .iter()
      .map(|c| c.field.as_str())
      .collect::<Vec<_>>()
      .join(", ");
    rows.push(DiffNavRow {
      tag: "~ EDGE",
      cls: "is-mod",
      id: e.id.clone(),
      label: e.label.clone(),
      detail: fields,
      can_locate: true,
    });
  }
  for e in &d.edges.removed {
    rows.push(DiffNavRow {
      tag: "- EDGE",
      cls: "is-rem",
      id: e.id.clone(),
      label: e.label.clone(),
      detail: "[BREAKING]".to_owned(),
      can_locate: false,
    });
  }

  rsx! {
    div {
      class: "studio-pane-stack",
      "data-testid": "studio-diff-panel",

      div {
        class: "studio-section",
        div {
          class: "studio-field-row",
          span { class: "studio-section-title", {locale.t("Visual Diff (Read-Only)", "可视化架构对比（只读）")} }
          Button {
            variant: ButtonVariant::Outline,
            size: ButtonSize::Xs,
            "data-testid": "btn-diff-panel-exit",
            onclick: move |_| ctx.do_exit_diff(),
            {locale.t("Exit Diff", "退出对比")}
          }
        }
        div {
          class: "studio-field-row",
          span { class: "studio-kv-label", {locale.t("Baseline", "对比基线")} }
          span { class: "studio-id-chip", title: "{diff_state.base_label}", "{diff_state.base_label}" }
        }
        div {
          class: "studio-diff-pills",
          span { class: "studio-diff-pill is-add", "+{add_n}" }
          span { class: "studio-diff-pill is-mod", "~{mod_n}" }
          span { class: "studio-diff-pill is-rem", "-{rem_n}" }
          if d.has_breaking {
            Badge {
              variant: BadgeVariant::Destructive,
              size: BadgeSize::Xs,
              {format!("{} ({brk_n})", locale.t("BREAKING", "破坏性变更"))}
            }
          }
        }
        div {
          class: "studio-diff-source-row",
          Button {
            variant: if diff_state.source == DiffBaseSource::Disk {
              ButtonVariant::Primary
            } else {
              ButtonVariant::Outline
            },
            size: ButtonSize::Xs,
            disabled: !has_file,
            "data-testid": "btn-diff-disk",
            onclick: move |_| ctx.do_enter_diff_disk(),
            {locale.t("Compare with Disk", "对比磁盘文件")}
          }
          Button {
            variant: if diff_state.source == DiffBaseSource::GitHead {
              ButtonVariant::Primary
            } else {
              ButtonVariant::Outline
            },
            size: ButtonSize::Xs,
            disabled: !has_file,
            "data-testid": "btn-diff-git-head",
            onclick: move |_| ctx.do_enter_diff_git_head(),
            {locale.t("Compare with Git HEAD", "对比 Git HEAD")}
          }
        }
      }

      div {
        class: "studio-section",
        div {
          class: "studio-section-title",
          {format!("{} ({})", locale.t("Semantic Changes", "语义变更列表"), rows.len())}
        }
        if rows.is_empty() {
          div {
            class: "studio-empty-card",
            span { class: "font-medium text-foreground", {locale.t("No Semantic Changes", "无语义变更")} }
            span {
              {locale.t(
                "Only whitespace or visual overrides changed compared to baseline.",
                "与基线相比未检测到语义架构差异（已忽略空白与排版微调）。",
              )}
            }
          }
        } else {
          div {
            class: "studio-diff-list",
            for (idx, row) in rows.into_iter().enumerate() {
              {
                let item_id = row.id.clone();
                let can_locate = row.can_locate;
                let tag_cls = format!("studio-diff-tag {}", row.cls);
                rsx! {
                  div {
                    key: "diff-row-{idx}-{row.id}",
                    class: "studio-diff-card",
                    "data-testid": "studio-diff-item",
                    div {
                      class: "studio-field-row",
                      span { class: "{tag_cls}", "{row.tag}" }
                      if can_locate {
                        button {
                          r#type: "button",
                          class: "studio-lint-focus-btn",
                          onclick: move |_| ctx.focus_and_sync(&item_id),
                          {locale.t("Locate", "定位")}
                        }
                      }
                    }
                    div {
                      class: "studio-diff-item-title",
                      "{row.label}"
                      span { class: "studio-id-chip", "{row.id}" }
                    }
                    if !row.detail.is_empty() {
                      div { class: "studio-diff-item-detail", "{row.detail}" }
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
