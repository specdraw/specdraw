//! Viewport camera zoom/fit, WebView pointer/drag IPC event handler, and global shortcuts.

#![allow(unused_mut)]

use dioxus::prelude::*;
use specdraw_core::ir::EdgeKind;

use crate::state::{EntityKind, EntitySelection, NoticeLevel, default_expanded_outline_ids};
use crate::ui::widgets::focus_entity_label_input;
use crate::ui::{CanvasContextMenuState, PendingReplaceAction, StudioCtx};
use crate::viewport::{ViewportCamera, ViewportCommand, ViewportEvent};

impl StudioCtx {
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
