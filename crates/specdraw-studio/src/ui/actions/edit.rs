//! Diagram topology authoring, inspector commit, undo/redo, auto-fix, and override actions.

#![allow(unused_mut)]

use dioxus::prelude::*;
use specdraw_core::ir::{C4ElementKind, FlowShape, GanttTaskStatus, MindmapSide, StateKind};

use crate::i18n;
use crate::state::{
  EntityKind, EntitySelection, NewEdgeStyle, NodeAlignKind, NodeDistributeAxis, NoticeLevel,
  default_expanded_outline_ids,
};
use crate::ui::StudioCtx;
use crate::viewport::{ViewportCamera, ViewportCommand};

impl StudioCtx {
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
}
