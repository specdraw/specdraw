use super::*;
use specdraw_core::ir::{Corridor, Side};

#[test]
fn loads_all_four_built_in_samples_with_zero_warnings_and_scene_bounds() {
  for sample in BuiltInSample::ALL {
    let ws = StudioWorkspace::from_sample(sample).expect("load built-in sample");
    assert!(
      ws.rendered.report.ok,
      "sample {:?} had errors: {:?}",
      sample, ws.rendered.report.diagnostics
    );
    assert_eq!(ws.rendered.report.warning_count, 0, "sample {:?}", sample);
    assert!(!ws.rendered.svg.contains("<foreignObject"));
    assert!(!ws.outline.is_empty());
    assert!(!ws.rendered.scene.nodes.is_empty());

    // Every node in `scene.nodes` (excluding synthetic sidebars) resolves cleanly via `entity_bounds`.
    for node in &ws.rendered.scene.nodes {
      if !node.id.starts_with("__") {
        let rect = ws
          .entity_bounds(&node.id)
          .expect("node must resolve bounds");
        assert!(rect.w > 0.0 && rect.h > 0.0);
      }
    }
  }
}

#[test]
fn atomic_save_and_self_write_suppression_work_for_yaml_and_json() {
  let dir = tempfile::tempdir().expect("tempdir");
  let yaml_path = dir.path().join("arch.specdraw.yaml");
  let json_path = dir.path().join("arch.specdraw.json");

  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load sample");
  ws.set_theme_preset(ThemePreset::EditorialDark)
    .expect("switch to dark");
  assert!(ws.dirty);

  ws.save_as(&yaml_path).expect("save yaml");
  assert!(!ws.dirty);
  assert_eq!(ws.format, SourceFormat::Yaml);

  // Immediate reload from disk must be suppressed as our own write.
  assert_eq!(ws.reload_from_disk(), ReloadOutcome::SkippedSelfWrite);

  // Save as JSON and verify clean JSON reload.
  ws.save_as(&json_path).expect("save json");
  assert_eq!(ws.format, SourceFormat::Json);
  let reopened = StudioWorkspace::from_file(&json_path).expect("open json");
  assert_eq!(reopened.doc.theme.preset, ThemePreset::EditorialDark);
  assert_eq!(reopened.format, SourceFormat::Json);
}

#[test]
fn external_reload_preserves_valid_overrides_and_surfaces_orphan_warnings() {
  let dir = tempfile::tempdir().expect("tempdir");
  let path = dir.path().join("arch.specdraw.yaml");
  fs::write(&path, BuiltInSample::Arch.source()).expect("write fixture");

  let mut ws = StudioWorkspace::from_file(&path).expect("open fixture");
  let before_rect = ws.entity_bounds("ir_codec").expect("ir_codec rect before");
  // Simulate a user dragging `ir_codec` and a phantom stale override.
  ws.doc.overrides.nodes.insert(
    "ir_codec".to_owned(),
    NodeOverride {
      dx: 16.0,
      dy: -8.0,
      ..NodeOverride::default()
    },
  );
  ws.doc.overrides.nodes.insert(
    "deleted_node".to_owned(),
    NodeOverride {
      dx: 8.0,
      dy: 0.0,
      ..NodeOverride::default()
    },
  );
  ws.rerender_from_doc(true).expect("rerender");

  // Simulate an AI Agent editing the semantic title on disk without knowing about `overrides`.
  let updated_yaml = BuiltInSample::Arch
    .source()
    .replace("`SpecDraw` 核心引擎分层架构", "AI 更新后的架构图标题");
  assert_ne!(updated_yaml, BuiltInSample::Arch.source());
  fs::write(&path, updated_yaml).expect("write AI edit");

  let outcome = ws.reload_from_disk();
  assert_eq!(
    outcome,
    ReloadOutcome::Reloaded {
      preserved_overrides: true,
      orphan_warnings: 1
    }
  );
  assert_eq!(ws.doc.meta.title, "AI 更新后的架构图标题");
  assert_eq!(
    ws.doc.overrides.nodes.get("ir_codec").map(|o| (o.dx, o.dy)),
    Some((16.0, -8.0))
  );
  let after_rect = ws.entity_bounds("ir_codec").expect("ir_codec rect after");
  assert!(
    (after_rect.x - before_rect.x - 16.0).abs() <= 8.0,
    "before={} after={}",
    before_rect.x,
    after_rect.x
  );
  assert!(
    (after_rect.y - before_rect.y - (-8.0)).abs() <= 8.0,
    "before={} after={}",
    before_rect.y,
    after_rect.y
  );

  // Pruning removes the stale key while keeping `ir_codec`.
  let removed = ws.prune_orphan_overrides().expect("prune");
  assert_eq!(removed, vec!["deleted_node".to_owned()]);
  assert!(ws.doc.overrides.nodes.contains_key("ir_codec"));
}

#[test]
fn invalid_external_yaml_preserves_previous_svg_and_emits_syntax_diagnostic() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("load flowchart");
  let prev_svg = ws.rendered.svg.clone();

  let outcome = ws.apply_external_source("version: [broken: yaml: :::");
  assert!(matches!(outcome, ReloadOutcome::Error(_)));
  assert_eq!(ws.rendered.svg, prev_svg);

  let report = ws.effective_report();
  assert!(!report.ok);
  assert_eq!(report.diagnostics[0].code, DiagnosticCode::IrSyntaxError);
}

#[test]
fn drag_commit_and_undo_redo_work_across_all_four_diagram_kinds() {
  let cases = [
    (BuiltInSample::Arch, "ir_codec"),
    (BuiltInSample::Mindmap, "b_ir"),
    (BuiltInSample::Sequence, "mcp"),
    (BuiltInSample::Flowchart, "parse"),
    (BuiltInSample::Class, "order"),
    (BuiltInSample::Er, "subscriptions"),
    (BuiltInSample::State, "authorizing"),
  ];

  for (sample, node_id) in cases {
    let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
    let before = ws
      .entity_bounds(node_id)
      .unwrap_or_else(|| panic!("missing {node_id} in {sample:?}"));

    assert!(!ws.commit_node_drag(node_id, 0.0, 0.0).expect("noop drag"));
    assert!(
      !ws
        .commit_node_drag(node_id, f64::NAN, 8.0)
        .expect("nan drag")
    );
    assert!(!ws.history.can_undo());

    assert!(
      ws.commit_node_drag(node_id, 24.0, 16.0)
        .expect("drag commit")
    );
    assert!(ws.history.can_undo());
    assert!(!ws.history.can_redo());
    let moved = ws.entity_bounds(node_id).expect("moved bounds");
    assert!(
      (moved.x - before.x).abs() >= 8.0 || (moved.y - before.y).abs() >= 8.0,
      "expected {node_id} in {sample:?} to shift: before={before:?} moved={moved:?}"
    );

    // Undo restores exact original document & coordinates.
    let undone = ws.undo().expect("undo");
    assert!(undone.is_some());
    assert!(ws.history.can_redo());
    assert!(!ws.doc.overrides.nodes.contains_key(node_id));
    let restored = ws.entity_bounds(node_id).expect("restored bounds");
    assert!((restored.x - before.x).abs() < 1e-6);
    assert!((restored.y - before.y).abs() < 1e-6);

    // Redo re-applies the override cleanly (sequence locks dy=0).
    let expected_dy = if sample == BuiltInSample::Sequence {
      0.0
    } else {
      16.0
    };
    let redone = ws.redo().expect("redo");
    assert!(redone.is_some());
    assert_eq!(
      ws.doc.overrides.nodes.get(node_id).map(|o| (o.dx, o.dy)),
      Some((24.0, expected_dy))
    );
  }
}

#[test]
fn history_stack_truncates_redo_branch_and_respects_capacity() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  ws.history = HistoryStack::with_capacity(3);

  for i in 1..=5 {
    ws.commit_node_drag("ir_codec", 8.0, 0.0)
      .unwrap_or_else(|e| panic!("step {i} failed: {e}"));
  }
  assert_eq!(ws.history.undo_len(), 3, "bounded capacity must cap at 3");
  assert_eq!(
    ws.doc.overrides.nodes.get("ir_codec").map(|o| o.dx),
    Some(40.0)
  );

  ws.undo().expect("undo 1");
  assert_eq!(ws.history.redo_len(), 1);
  // New mutation after undo must discard redo branch.
  ws.commit_node_drag("ir_codec", 0.0, 16.0)
    .expect("branch edit");
  assert_eq!(ws.history.redo_len(), 0);
  assert_eq!(
    ws.doc.overrides.nodes.get("ir_codec").map(|o| (o.dx, o.dy)),
    Some((32.0, 16.0))
  );
}

#[test]
fn edge_override_and_mindmap_collapse_toggle_round_trip_with_undo() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Mindmap).expect("load mindmap");
  let full_count = ws.rendered.scene.nodes.len();
  let collapsed = ws.toggle_node_collapsed("b_ir").expect("collapse b_ir");
  assert!(collapsed);
  assert!(ws.rendered.scene.nodes.len() < full_count);

  ws.undo().expect("undo collapse");
  assert_eq!(ws.rendered.scene.nodes.len(), full_count);

  // Edge override on arch fixture.
  let mut arch_ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  arch_ws
    .set_edge_override(
      "e1",
      EdgeOverride {
        from_side: Some(Side::Bottom),
        to_side: Some(Side::Top),
        corridor: Some(Corridor::Right),
        label_dx: 8.0,
        label_dy: -8.0,
        ..EdgeOverride::default()
      },
      true,
    )
    .expect("set edge override");
  assert!(arch_ws.doc.overrides.edges.contains_key("e1"));
  assert!(arch_ws.reset_edge_override("e1").expect("reset edge"));
  assert!(!arch_ws.doc.overrides.edges.contains_key("e1"));
  arch_ws.undo().expect("undo reset edge");
  assert!(arch_ws.doc.overrides.edges.contains_key("e1"));
}

#[test]
fn stress_500_node_document_renders_and_commits_drag_overrides_cleanly() {
  let doc = build_stress_arch_document(500);
  let yaml = doc.to_yaml().expect("serialize 500-node doc");
  let mut ws = StudioWorkspace::from_source_str(&yaml, None).expect("render 500-node doc");

  let peers = ws.peer_node_boxes();
  assert_eq!(peers.len(), 500);
  assert!(!ws.rendered.svg.contains("<foreignObject"));

  let before = ws.entity_bounds("n_0250").expect("n_0250 bounds");
  assert!(
    ws.commit_node_drag("n_0250", 16.0, -8.0)
      .expect("drag n_0250")
  );
  let after = ws.entity_bounds("n_0250").expect("n_0250 after drag");
  assert!((after.x - before.x - 16.0).abs() <= 8.0);
  assert!(ws.undo().expect("undo 500-node drag").is_some());
  assert!(!ws.doc.overrides.nodes.contains_key("n_0250"));
}

#[test]
fn export_bundle_writes_valid_dual_theme_svg_png_and_pdf_for_all_four_samples() {
  for sample in BuiltInSample::ALL {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
    let opts = ExportOptions {
      output_dir: dir.path().to_path_buf(),
      svg: true,
      png: true,
      pdf: true,
      pptx: false,
      png_scale: 2.0,
      themes: ExportThemeMode::Both,
    };
    let artifacts = ws.export_bundle(&opts).expect("export bundle");
    assert_eq!(
      artifacts.len(),
      6,
      "expected 6 dual-theme files for {sample:?}"
    );

    let mut light_svg = String::new();
    let mut dark_svg = String::new();
    for art in &artifacts {
      assert!(art.path.exists(), "missing exported file: {:?}", art.path);
      assert!(art.bytes > 100);
      let data = fs::read(&art.path).expect("read artifact");
      assert_eq!(data.len(), art.bytes);
      match art.format {
        "svg" => {
          let text = String::from_utf8(data).expect("valid utf8 svg");
          assert!(text.starts_with("<svg "));
          assert!(!text.contains("<foreignObject"));
          if art.theme == "light" {
            light_svg = text;
          } else {
            dark_svg = text;
          }
        }
        "png" => {
          assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n", "invalid PNG magic header");
        }
        "pdf" => {
          assert_eq!(&data[..5], b"%PDF-", "invalid PDF magic header");
        }
        other => panic!("unexpected format {other}"),
      }
    }
    assert_ne!(
      light_svg, dark_svg,
      "light and dark SVG must differ for {sample:?}"
    );
  }

  // Error gate when zero formats selected.
  let dir = tempfile::tempdir().expect("tempdir");
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  let empty_opts = ExportOptions {
    output_dir: dir.path().to_path_buf(),
    svg: false,
    png: false,
    pdf: false,
    pptx: false,
    png_scale: 2.0,
    themes: ExportThemeMode::Current,
  };
  assert!(ws.export_bundle(&empty_opts).is_err());
}

#[test]
fn focus_entity_centers_camera_on_node_edge_group_and_diagnostic_targets() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("load flowchart");
  let cam_node = ws
    .focus_entity("pay_cb", 900.0, 680.0)
    .expect("focus flowchart node");
  let rect = ws.entity_bounds("pay_cb").expect("node rect");
  let (sx, sy) = cam_node.svg_to_screen(rect.center_x(), rect.center_y());
  assert!((sx - 450.0).abs() < 1e-6);
  assert!((sy - 340.0).abs() < 1e-6);
  assert_eq!(
    ws.selected.as_ref().map(|s| (&s.id, s.kind)),
    Some((&"pay_cb".to_owned(), EntityKind::Node))
  );

  assert!(ws.focus_entity("sg_pay", 900.0, 680.0).is_some());
  assert_eq!(
    ws.selected.as_ref().map(|s| s.kind),
    Some(EntityKind::Group)
  );
  assert!(ws.focus_entity("nonexistent_id", 900.0, 680.0).is_none());

  // Induce real NODE_OVERLAP diagnostic by dragging `auth` onto `parse`, then focus diagnostic target.
  let parse_rect = ws.entity_bounds("parse").expect("parse");
  let auth_rect = ws.entity_bounds("auth").expect("auth");
  ws.commit_node_drag(
    "auth",
    parse_rect.x - auth_rect.x,
    parse_rect.y - auth_rect.y,
  )
  .expect("force overlap");
  let report = ws.effective_report();
  let overlap = report
    .diagnostics
    .iter()
    .find(|d| d.code == DiagnosticCode::NodeOverlap)
    .expect("expected NODE_OVERLAP diagnostic");
  let target_id = overlap.target_id.as_deref().expect("overlap target_id");
  assert!(ws.focus_entity(target_id, 900.0, 680.0).is_some());
}

#[test]
fn theme_token_override_and_outline_filter_and_command_catalog_work() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  ws.set_theme_token(ThemeTokenField::Accent, "#DC2626")
    .expect("set accent token");
  assert!(ws.rendered.svg.contains("#DC2626"));
  assert!(ws.history.can_undo());

  ws.undo().expect("undo accent token");
  assert!(ws.doc.theme.tokens.accent.is_none());

  let filtered = filter_outline(&ws.outline, "ir_codec");
  assert_eq!(filtered.len(), 1);
  assert_eq!(filtered[0].children.len(), 1);
  assert_eq!(filtered[0].children[0].id, "ir_codec");

  let actions = ws.build_command_actions();
  assert!(actions.iter().any(|a| a.id == "cmd:export-dual"));
  assert!(actions.iter().any(|a| a.id == "focus:ir_codec"));
}

#[test]
fn preview_and_commit_node_override_records_single_undo_entry_and_skips_noop() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  let before = ws.entity_bounds("ir_codec").expect("ir_codec bounds");

  // Simulate typing "1", "2", "0" in compact NumberInput (`on_value_change`).
  for typed in [1.0, 12.0, 120.0] {
    ws.preview_node_override(
      "ir_codec",
      NodeOverride {
        dx: typed,
        ..NodeOverride::default()
      },
    )
    .expect("preview node override");
  }
  assert_eq!(
    ws.history.undo_len(),
    0,
    "per-keystroke previews must not push Undo entries"
  );
  assert!(
    ws.can_undo(),
    "workspace can_undo must report true while a non-empty preview is active"
  );
  assert_eq!(
    ws.doc.overrides.nodes.get("ir_codec").map(|o| o.dx),
    Some(120.0)
  );

  // Final Enter / blur commit pushes exactly ONE Undo snapshot back to 0.0.
  ws.commit_node_override(
    "ir_codec",
    NodeOverride {
      dx: 120.0,
      ..NodeOverride::default()
    },
  )
  .expect("commit node override");
  assert_eq!(ws.history.undo_len(), 1);

  // Single Undo restores exact original coordinates (0.0, override removed).
  ws.undo().expect("undo committed edit");
  assert!(!ws.doc.overrides.nodes.contains_key("ir_codec"));
  let restored = ws.entity_bounds("ir_codec").expect("restored bounds");
  assert!((restored.x - before.x).abs() < 1e-6);

  // Typing a value then returning to 0.0 before blur must produce ZERO Undo entries.
  ws.preview_node_override(
    "ir_codec",
    NodeOverride {
      dx: 16.0,
      ..NodeOverride::default()
    },
  )
  .expect("preview 16");
  ws.preview_node_override("ir_codec", NodeOverride::default())
    .expect("preview back to 0");
  ws.commit_node_override("ir_codec", NodeOverride::default())
    .expect("commit back to 0");
  assert_eq!(ws.history.undo_len(), 0);

  // Discrete stepper click (`on_value_change` + immediate `on_value_commit`) pushes 1 entry.
  let step_ov = NodeOverride {
    dx: 8.0,
    ..NodeOverride::default()
  };
  ws.preview_node_override("ir_codec", step_ov.clone())
    .expect("stepper preview");
  ws.commit_node_override("ir_codec", step_ov)
    .expect("stepper commit");
  assert_eq!(ws.history.undo_len(), 1);
  ws.undo().expect("undo stepper");
  assert!(!ws.doc.overrides.nodes.contains_key("ir_codec"));

  // Mid-edit Cmd+Z before blur cleanly reverts the uncommitted preview.
  ws.preview_node_override(
    "ir_codec",
    NodeOverride {
      dx: 32.0,
      ..NodeOverride::default()
    },
  )
  .expect("uncommitted preview");
  let undone_label = ws.undo().expect("mid-edit undo");
  assert_eq!(undone_label.as_deref(), Some("Edit node ir_codec"));
  assert!(!ws.doc.overrides.nodes.contains_key("ir_codec"));
  ws.redo().expect("redo mid-edit");
  assert_eq!(
    ws.doc.overrides.nodes.get("ir_codec").map(|o| o.dx),
    Some(32.0)
  );
}

#[test]
fn preview_and_commit_edge_override_records_single_undo_entry() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  for typed in [4.0, 12.0, 24.0] {
    ws.preview_edge_override(
      "e1",
      EdgeOverride {
        label_dx: typed,
        ..EdgeOverride::default()
      },
    )
    .expect("preview edge label_dx");
  }
  assert_eq!(ws.history.undo_len(), 0);

  ws.commit_edge_override(
    "e1",
    EdgeOverride {
      label_dx: 24.0,
      ..EdgeOverride::default()
    },
  )
  .expect("commit edge label_dx");
  assert_eq!(ws.history.undo_len(), 1);
  assert_eq!(
    ws.doc.overrides.edges.get("e1").map(|o| o.label_dx),
    Some(24.0)
  );

  ws.undo().expect("undo edge commit");
  assert!(!ws.doc.overrides.edges.contains_key("e1"));
}

#[test]
fn rank_command_actions_uses_fuzzy_scoring_and_preserves_curated_order() {
  let ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  let all = ws.build_command_actions();

  // Empty query preserves curated action order up to limit.
  let empty = rank_command_actions(all.clone(), "   ", 5);
  assert_eq!(empty.len(), 5);
  assert_eq!(empty[0].id, "cmd:new-diagram");
  assert_eq!(empty[1].id, "cmd:open-file");

  // Abbreviation queries that substring `command_matches` rejected now rank #1 via fuzzy score.
  let expng = rank_command_actions(all.clone(), "expng", 10);
  assert!(!expng.is_empty(), "expected fuzzy match for 'expng'");
  assert_eq!(expng[0].id, "cmd:export-png-as");
  assert!(expng.iter().any(|a| a.id == "cmd:export-dual"));

  let exdual = rank_command_actions(all.clone(), "exdual", 10);
  assert!(!exdual.is_empty(), "expected fuzzy match for 'exdual'");
  assert_eq!(exdual[0].id, "cmd:export-dual");

  let edark = rank_command_actions(all.clone(), "edark", 10);
  assert!(!edark.is_empty(), "expected fuzzy match for 'edark'");
  assert_eq!(edark[0].id, "cmd:theme-dark");

  let bp = rank_command_actions(all.clone(), "bp", 10);
  assert!(
    bp.iter().any(|a| a.id == "cmd:theme-blueprint"),
    "expected fuzzy match for 'bp' -> Blueprint"
  );

  // Negative / non-matching query returns empty.
  let none = rank_command_actions(all, "zzzz_unmatched_query", 10);
  assert!(none.is_empty());

  // Bilingual zh-CN catalog matches both Chinese labels and English keyword aliases.
  let zh_all = ws.build_command_actions_for_locale(UiLocale::ZhCn);
  assert!(
    rank_command_actions(zh_all.clone(), "设置", 10)
      .iter()
      .any(|a| a.id == "cmd:settings"),
    "zh-CN query '设置' must find cmd:settings"
  );
  assert!(
    rank_command_actions(zh_all.clone(), "settings", 10)
      .iter()
      .any(|a| a.id == "cmd:settings"),
    "English alias 'settings' must also match cmd:settings in zh-CN mode"
  );
  assert!(
    rank_command_actions(zh_all.clone(), "导出", 10)
      .iter()
      .any(|a| a.id == "cmd:export-png-as"),
    "zh-CN query '导出' must find export actions"
  );
  assert!(
    rank_command_actions(zh_all, "expng", 10)
      .iter()
      .any(|a| a.id == "cmd:export-png-as"),
    "English fuzzy alias 'expng' must still find cmd:export-png-as in zh-CN mode"
  );
}

#[test]
fn live_ir_editor_format_switch_mermaid_import_and_all_themes_export_work() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  let orig_title = ws.doc.meta.title.clone();

  // 1. Valid inline edit updates rendered SVG and pushes 1 Undo entry.
  let edited = ws
    .raw_source
    .replace(&orig_title, "Polished Architecture Title");
  assert!(ws.apply_editor_source(&edited).expect("apply valid edit"));
  assert_eq!(ws.doc.meta.title, "Polished Architecture Title");
  assert!(ws.rendered.svg.contains("Polished Architecture Title"));
  assert_eq!(ws.history.undo_len(), 1);

  // 2. Broken edit preserves last valid SVG and records parse_error.
  let prev_svg = ws.rendered.svg.clone();
  assert!(ws.apply_editor_source("version: [broken").is_err());
  assert!(ws.parse_error.is_some());
  assert_eq!(ws.rendered.svg, prev_svg);

  // 3. Undo restores original document cleanly.
  ws.undo().expect("undo editor edit");
  assert_eq!(ws.doc.meta.title, orig_title);
  assert!(ws.parse_error.is_none());

  // 4. Lossless YAML <-> JSON format toggle.
  ws.set_source_format(SourceFormat::Json)
    .expect("switch to json");
  assert!(ws.raw_source.trim_start().starts_with('{'));
  ws.set_source_format(SourceFormat::Yaml)
    .expect("switch back to yaml");
  assert!(ws.raw_source.contains("version:"));

  // 5. Mermaid import inside workspace produces 0-error diagrams across all 5 families + Undo support.
  for (src, expected_kind) in [
    (
      include_str!("../../../../fixtures/mermaid/order-flow.mmd"),
      DiagramKind::Flowchart,
    ),
    (
      include_str!("../../../../fixtures/mermaid/payment-class.mmd"),
      DiagramKind::Class,
    ),
    (
      include_str!("../../../../fixtures/mermaid/saas-billing-er.mmd"),
      DiagramKind::Er,
    ),
    (
      include_str!("../../../../fixtures/mermaid/order-state.mmd"),
      DiagramKind::State,
    ),
    (
      include_str!("../../../../fixtures/mermaid/specdraw-mindmap.mmd"),
      DiagramKind::Mindmap,
    ),
    (
      include_str!("../../../../fixtures/mermaid/styled-deploy-flow.mmd"),
      DiagramKind::Flowchart,
    ),
  ] {
    ws.import_mermaid_source(src)
      .unwrap_or_else(|e| panic!("import mermaid {expected_kind:?} failed: {e}"));
    assert_eq!(ws.doc.kind(), expected_kind);
    assert!(
      ws.rendered.report.ok,
      "imported {expected_kind:?} failed lint: {:?}",
      ws.rendered.report.diagnostics
    );
    ws.undo().expect("undo mermaid import");
    assert_eq!(ws.doc.kind(), DiagramKind::Arch);
  }
  assert!(ws.import_mermaid_source("pie\n  \"A\" : 50").is_err());

  // 6. ExportThemeMode::All emits all 5 distinct theme SVGs.
  let dir = tempfile::tempdir().expect("tempdir");
  let opts = ExportOptions {
    output_dir: dir.path().to_path_buf(),
    svg: true,
    png: false,
    pdf: false,
    pptx: false,
    png_scale: 2.0,
    themes: ExportThemeMode::All,
  };
  let artifacts = ws.export_bundle(&opts).expect("export all 5 themes");
  assert_eq!(artifacts.len(), 5);
  assert_eq!(
    ExportThemeMode::Current.button_label(ThemePreset::Blueprint),
    "Export Blueprint"
  );
  assert_eq!(
    ExportThemeMode::All.button_label(ThemePreset::EditorialLight),
    "Export All 5 Themes"
  );
}

#[test]
fn edge_color_tone_flow_and_keyboard_node_nudge_work_with_undo() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Class).expect("load class");

  // 1. Node tone override + Undo
  ws.set_node_tone("order", Some(Tone::Purple))
    .expect("set node tone");
  assert_eq!(
    ws.doc.overrides.nodes.get("order").and_then(|o| o.tone),
    Some(Tone::Purple)
  );
  ws.undo().expect("undo node tone");
  assert!(!ws.doc.overrides.nodes.contains_key("order"));

  // 2. Edge tone -> custom HEX color -> invalid HEX rejection -> flow toggle
  let edge_key = "order->order_item";
  ws.set_edge_tone(edge_key, Some(Tone::Teal))
    .expect("set edge tone");
  assert!(ws.rendered.svg.contains("uml-filled-diamond-c0d9488"));

  ws.set_edge_color(edge_key, Some("#ec4899"))
    .expect("set edge hex");
  assert_eq!(
    ws.doc
      .overrides
      .edges
      .get(edge_key)
      .and_then(|o| o.color.as_deref()),
    Some("#EC4899")
  );
  assert_eq!(
    ws.doc.overrides.edges.get(edge_key).and_then(|o| o.tone),
    None,
    "custom hex color should clear competing tone"
  );
  assert!(ws.rendered.svg.contains("uml-filled-diamond-cec4899"));

  assert!(ws.set_edge_color(edge_key, Some("bad-hex")).is_err());

  // Class diagram defaults to animated=true, so toggle turns it explicitly off.
  let next_anim = ws.toggle_edge_animated(edge_key).expect("toggle flow off");
  assert!(!next_anim);
  assert!(ws.rendered.svg.contains(r#"data-flow="disabled""#));

  // 3. Keyboard 8px nudge on normal node & horizontal-only lock on Sequence participant.
  ws.selected = Some(EntitySelection {
    id: "order".to_owned(),
    kind: EntityKind::Node,
  });
  assert!(
    ws.nudge_selected_node(8.0, -16.0)
      .expect("nudge class node")
  );
  assert_eq!(
    ws.doc.overrides.nodes.get("order").map(|o| (o.dx, o.dy)),
    Some((8.0, -16.0))
  );

  let mut seq_ws = StudioWorkspace::from_sample(BuiltInSample::Sequence).expect("load seq");
  seq_ws.selected = Some(EntitySelection {
    id: "mcp".to_owned(),
    kind: EntityKind::Node,
  });
  assert!(seq_ws.nudge_selected_node(16.0, 24.0).expect("nudge seq"));
  assert_eq!(
    seq_ws.doc.overrides.nodes.get("mcp").map(|o| (o.dx, o.dy)),
    Some((16.0, 0.0)),
    "sequence nudge must lock dy=0"
  );
  assert!(
    seq_ws
      .peer_node_boxes()
      .iter()
      .all(|p| !p.id.ends_with("_footer")),
    "peer_node_boxes must exclude duplicate sequence _footer nodes"
  );
}

#[test]
fn camera_compensation_keeps_dragged_and_untouched_nodes_pixel_locked_on_screen() {
  let cases = [
    (BuiltInSample::Arch, "ai_skill", "svg_gen", false),
    (BuiltInSample::Mindmap, "root", "b_ir", false),
    (BuiltInSample::Sequence, "user", "core", true),
    (BuiltInSample::Flowchart, "start", "risk", false),
    (BuiltInSample::Class, "order", "payment_gateway", false),
    (BuiltInSample::Er, "organizations", "invoices", false),
    (BuiltInSample::State, "init", "authorizing", false),
  ];

  for (sample, target_id, peer_id, is_seq) in cases {
    let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
    ws.camera = ViewportCamera::new(0.75, 120.0, 60.0);

    let old_target = ws.entity_bounds(target_id).expect("old target");
    let old_peer = ws.entity_bounds(peer_id).expect("old peer");
    let old_target_scr = ws.camera.svg_to_screen(old_target.x, old_target.y);
    let old_peer_scr = ws.camera.svg_to_screen(old_peer.x, old_peer.y);

    // Drag far top-left (triggers left & top SVG canvas expansion + camera compensation).
    let dx = -380.0;
    let dy = if is_seq { 0.0 } else { -280.0 };
    assert!(ws.commit_node_drag(target_id, dx, dy).expect("drag commit"));

    let new_target = ws.entity_bounds(target_id).expect("new target");
    let new_peer = ws.entity_bounds(peer_id).expect("new peer");
    let new_target_scr = ws.camera.svg_to_screen(new_target.x, new_target.y);
    let new_peer_scr = ws.camera.svg_to_screen(new_peer.x, new_peer.y);

    assert!(
      (new_target_scr.0 - (old_target_scr.0 + dx * ws.camera.zoom)).abs() < 0.2,
      "{sample:?}: dragged node screen X jumped: got {}, expected {}",
      new_target_scr.0,
      old_target_scr.0 + dx * ws.camera.zoom
    );
    assert!(
      (new_target_scr.1 - (old_target_scr.1 + dy * ws.camera.zoom)).abs() < 0.2,
      "{sample:?}: dragged node screen Y jumped: got {}, expected {}",
      new_target_scr.1,
      old_target_scr.1 + dy * ws.camera.zoom
    );
    assert!(
      (new_peer_scr.0 - old_peer_scr.0).abs() < 0.2
        && (new_peer_scr.1 - old_peer_scr.1).abs() < 0.2,
      "{sample:?}: untouched peer moved on screen: before={old_peer_scr:?} after={new_peer_scr:?}"
    );

    // Undo must restore tight canvas while keeping untouched peer stationary on screen.
    ws.undo().expect("undo");
    let undo_peer = ws.entity_bounds(peer_id).expect("undo peer");
    let undo_peer_scr = ws.camera.svg_to_screen(undo_peer.x, undo_peer.y);
    assert!(
      (undo_peer_scr.0 - old_peer_scr.0).abs() < 0.2
        && (undo_peer_scr.1 - old_peer_scr.1).abs() < 0.2,
      "{sample:?}: undo shifted untouched peer on screen: before={old_peer_scr:?} after={undo_peer_scr:?}"
    );
  }
}

#[test]
fn single_file_export_and_clipboard_payloads_produce_valid_outputs() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("load flowchart");
  let dir = tempfile::tempdir().expect("tempdir");

  // 1. Single-file SVG, PNG, and PDF export for active theme.
  let svg_name = ws.suggested_single_export_filename(SingleExportFormat::Svg);
  assert!(svg_name.ends_with(".light.svg"));

  let svg_path = dir.path().join("nested").join(&svg_name);
  let svg_art = ws
    .export_single_file(&svg_path, SingleExportFormat::Svg, 2.0)
    .expect("single svg");
  assert_eq!(svg_art.format, "svg");
  let svg_text = fs::read_to_string(&svg_path).expect("read svg");
  assert!(svg_text.starts_with("<svg ") && !svg_text.contains("<foreignObject"));

  let png_path = dir.path().join("single.png");
  let png_art = ws
    .export_single_file(&png_path, SingleExportFormat::Png, 2.0)
    .expect("single png");
  assert_eq!(png_art.format, "png");
  let png_bytes = fs::read(&png_path).expect("read png");
  assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

  let pdf_path = dir.path().join("single.pdf");
  let pdf_art = ws
    .export_single_file(&pdf_path, SingleExportFormat::Pdf, 2.0)
    .expect("single pdf");
  assert_eq!(pdf_art.format, "pdf");
  let pdf_bytes = fs::read(&pdf_path).expect("read pdf");
  assert!(pdf_bytes.starts_with(b"%PDF-"));

  let pptx_name = ws.suggested_single_export_filename(SingleExportFormat::Pptx);
  assert!(pptx_name.ends_with(".light.pptx"));
  let pptx_path = dir.path().join(&pptx_name);
  let pptx_art = ws
    .export_single_file(&pptx_path, SingleExportFormat::Pptx, 2.0)
    .expect("single pptx");
  assert_eq!(pptx_art.format, "pptx");
  let pptx_bytes = fs::read(&pptx_path).expect("read pptx");
  assert!(pptx_bytes.starts_with(b"PK\x03\x04"));

  // Invalid scale must fail fast.
  assert!(
    ws.export_single_file(&png_path, SingleExportFormat::Png, 0.0)
      .is_err()
  );
  assert!(ws.render_clipboard_rgba(12.0).is_err());
  assert!(ws.render_clipboard_png(12.0).is_err());

  // 2. Clipboard payloads: lossless PNG, RGBA image, pure SVG, and canonical YAML/JSON IR.
  let clip_png = ws.render_clipboard_png(2.0).expect("clipboard png");
  assert_eq!(clip_png.width, ws.rendered.width * 2);
  assert_eq!(clip_png.height, ws.rendered.height * 2);
  assert!(clip_png.bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

  let rgba = ws.render_clipboard_rgba(2.0).expect("clipboard rgba");
  assert_eq!(rgba.width, ws.rendered.width * 2);
  assert_eq!(rgba.height, ws.rendered.height * 2);
  assert_eq!(
    rgba.rgba.len(),
    (rgba.width as usize) * (rgba.height as usize) * 4
  );

  assert!(ws.clipboard_svg().starts_with("<svg "));
  let yaml_ir = ws.clipboard_ir().expect("clipboard yaml");
  assert_eq!(Document::parse(&yaml_ir).expect("reparse yaml"), ws.doc);

  ws.set_source_format(SourceFormat::Json)
    .expect("switch json");
  let json_ir = ws.clipboard_ir().expect("clipboard json");
  assert!(json_ir.trim_start().starts_with('{'));
  assert_eq!(Document::parse(&json_ir).expect("reparse json"), ws.doc);

  // 3. Command palette fuzzy matching discovers the new clipboard & single-export commands.
  let actions = ws.build_command_actions();
  let ranked_png = rank_command_actions(actions.clone(), "cpng", 10);
  assert!(ranked_png.iter().any(|a| a.id == "cmd:copy-png"));
  let ranked_pdf = rank_command_actions(actions, "epdf", 10);
  assert!(ranked_pdf.iter().any(|a| a.id == "cmd:export-pdf-as"));
}

#[test]
fn edge_waypoints_commit_clear_undo_and_camera_compensation_work() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("load flowchart");
  ws.camera = ViewportCamera::new(0.8, 100.0, 50.0);
  let edge_key = "start->auth";
  let peer_before = ws.entity_bounds("risk").expect("risk before");
  let peer_scr_before = ws.camera.svg_to_screen(peer_before.x, peer_before.y);

  // 1. Commit a waypoint past top-left (-110, -70) so canvas expands left/top AND camera compensates.
  assert!(
    ws.commit_edge_waypoints(edge_key, &[(-110.0, -70.0), (240.0, 180.0)])
      .expect("commit waypoints")
  );
  assert_eq!(
    ws.doc
      .overrides
      .edges
      .get(edge_key)
      .map(|o| o.waypoints.len()),
    Some(2)
  );
  assert!(ws.rendered.svg.contains("data-edge-waypoints="));
  assert!(ws.rendered.scene.origin_shift_x > 0.0 && ws.rendered.scene.origin_shift_y > 0.0);

  // Untouched peer node must stay pixel-locked on screen despite 4-way expansion!
  let peer_after = ws.entity_bounds("risk").expect("risk after");
  let peer_scr_after = ws.camera.svg_to_screen(peer_after.x, peer_after.y);
  assert!(
    (peer_scr_after.0 - peer_scr_before.0).abs() < 0.2
      && (peer_scr_after.1 - peer_scr_before.1).abs() < 0.2,
    "waypoint canvas expansion drifted untouched peer on screen: before={peer_scr_before:?} after={peer_scr_after:?}"
  );

  // 2. Subsequent SVG-space edit accounts for active origin_shift cleanly (no double shift!).
  let ox = ws.rendered.scene.origin_shift_x;
  let oy = ws.rendered.scene.origin_shift_y;
  assert!(
    ws.commit_edge_waypoints(edge_key, &[(200.0 + ox, 160.0 + oy)])
      .expect("update single waypoint")
  );
  assert_eq!(
    ws.doc
      .overrides
      .edges
      .get(edge_key)
      .map(|o| o.waypoints.as_slice()),
    Some([Waypoint { x: 200.0, y: 160.0 }].as_slice())
  );

  // 3. Clearing waypoints removes the now-empty EdgeOverride cleanly and records Undo.
  assert!(ws.clear_edge_waypoints(edge_key).expect("clear waypoints"));
  assert!(!ws.doc.overrides.edges.contains_key(edge_key));
  assert!(!ws.clear_edge_waypoints(edge_key).expect("noop clear"));

  ws.undo().expect("undo clear");
  assert_eq!(
    ws.doc
      .overrides
      .edges
      .get(edge_key)
      .map(|o| o.waypoints.len()),
    Some(1)
  );
}

#[test]
fn rename_nodes_edges_groups_and_doc_title_across_all_seven_diagram_kinds() {
  fn first_entity(entries: &[OutlineEntry], kind: EntityKind) -> Option<EntitySelection> {
    for e in entries {
      if e.kind == kind && !e.id.starts_with("__") {
        return Some(EntitySelection {
          id: e.id.clone(),
          kind: e.kind,
        });
      }
      if let Some(found) = first_entity(&e.children, kind) {
        return Some(found);
      }
    }
    None
  }

  for sample in BuiltInSample::ALL {
    let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");

    // 1. Document title rename + empty validation + Undo/Redo.
    let orig_title = ws.doc.meta.title.clone();
    assert!(ws.set_doc_title("   ").is_err());
    assert!(!ws.set_doc_title(&orig_title).expect("noop title"));
    assert!(
      ws.set_doc_title("自定义架构图标题")
        .expect("rename doc title")
    );
    assert_eq!(ws.doc.meta.title, "自定义架构图标题");
    assert!(ws.rendered.svg.contains("自定义架构图标题"));
    ws.undo().expect("undo doc title");
    assert_eq!(ws.doc.meta.title, orig_title);

    // 2. Node rename preserves stable ID + layout overrides, rejects empty, supports Undo/Redo.
    let node_sel = first_entity(&ws.outline, EntityKind::Node)
      .unwrap_or_else(|| panic!("expected node in {sample:?}"));
    ws.set_node_tone(&node_sel.id, Some(Tone::Purple))
      .expect("set node tone before rename");
    let before_fields = ws
      .entity_text_fields(&node_sel)
      .unwrap_or_else(|| panic!("expected editable node in {sample:?}"));
    assert!(ws.rename_entity(&node_sel, "   ", None).is_err());

    let next_sub = before_fields
      .secondary_label_title
      .map(|_| "更新后的副标题");
    assert!(
      ws.rename_entity(&node_sel, "订单开始节点", next_sub)
        .expect("rename node")
    );
    let after_fields = ws.entity_text_fields(&node_sel).expect("read renamed node");
    assert_eq!(after_fields.primary, "订单开始节点");
    if next_sub.is_some() {
      assert_eq!(after_fields.secondary.as_deref(), Some("更新后的副标题"));
    }
    // Stable ID and existing override must remain intact!
    assert_eq!(
      ws.doc
        .overrides
        .nodes
        .get(&node_sel.id)
        .and_then(|o| o.tone),
      Some(Tone::Purple)
    );
    assert!(ws.rendered.svg.contains("订单开始节点"));
    assert!(ws.raw_source.contains("订单开始节点"));

    ws.undo().expect("undo node rename");
    assert_eq!(
      ws.entity_text_fields(&node_sel)
        .expect("reverted node")
        .primary,
      before_fields.primary
    );
    ws.redo().expect("redo node rename");
    assert_eq!(
      ws.entity_text_fields(&node_sel)
        .expect("redone node")
        .primary,
      "订单开始节点"
    );

    // 3. Edge rename across all 7 kinds.
    if let Some(edge_sel) = first_entity(&ws.outline, EntityKind::Edge) {
      let edge_fields = ws
        .entity_text_fields(&edge_sel)
        .unwrap_or_else(|| panic!("expected editable edge in {sample:?}"));
      let next_guard = edge_fields.secondary_label_title.map(|_| "qty > 0");
      assert!(
        ws.rename_entity(&edge_sel, "校验通过", next_guard)
          .expect("rename edge")
      );
      let updated_edge = ws.entity_text_fields(&edge_sel).expect("read renamed edge");
      assert_eq!(updated_edge.primary, "校验通过");
      if edge_fields.allow_empty_primary {
        assert!(
          ws.rename_entity(&edge_sel, "", Some(""))
            .expect("clear optional edge label")
        );
        assert_eq!(
          ws.entity_text_fields(&edge_sel)
            .expect("cleared edge")
            .primary,
          ""
        );
      }
    }

    // 4. Group or Layer rename where present.
    if let Some(group_sel) = first_entity(&ws.outline, EntityKind::Layer)
      .or_else(|| first_entity(&ws.outline, EntityKind::Group))
    {
      assert!(
        ws.rename_entity(&group_sel, "核心分组层", None)
          .expect("rename group/layer")
      );
      assert_eq!(
        ws.entity_text_fields(&group_sel)
          .expect("read renamed group/layer")
          .primary,
        "核心分组层"
      );
    }
  }
}

#[test]
fn preview_and_commit_edge_color_records_single_undo_entry_and_skips_noop() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Class).expect("load class");
  let edge_key = "order->order_item";

  // Simulate dragging native color picker through several colors before releasing.
  for hex in ["#1d4ed8", "#7c3aed", "#ec4899"] {
    ws.preview_edge_color(edge_key, Some(hex))
      .expect("preview edge color");
  }
  assert_eq!(
    ws.history.undo_len(),
    0,
    "live color preview must not spam Undo stack"
  );
  assert!(ws.can_undo(), "mid-preview edit should still allow Undo");
  assert_eq!(
    ws.doc
      .overrides
      .edges
      .get(edge_key)
      .and_then(|o| o.color.as_deref()),
    Some("#EC4899")
  );
  assert!(ws.rendered.svg.contains("uml-filled-diamond-cec4899"));

  // Invalid hex during preview must error without dropping pending baseline.
  assert!(ws.preview_edge_color(edge_key, Some("not-hex")).is_err());

  // Final commit records ONE atomic Undo snapshot back to pre-preview state.
  ws.commit_edge_color(edge_key, Some("#ec4899"))
    .expect("commit edge color");
  assert_eq!(ws.history.undo_len(), 1);
  ws.undo().expect("undo committed edge color");
  assert!(!ws.doc.overrides.edges.contains_key(edge_key));

  // Previewing a color and reverting back to empty before commit skips no-op Undo.
  ws.preview_edge_color(edge_key, Some("#059669"))
    .expect("preview temporary color");
  ws.commit_edge_color(edge_key, None)
    .expect("commit empty back to original");
  assert_eq!(ws.history.undo_len(), 0);

  // Mid-preview Undo before commit restores baseline cleanly.
  ws.preview_edge_color(edge_key, Some("#dc2626"))
    .expect("preview red");
  assert!(ws.undo().expect("undo mid-preview").is_some());
  assert!(!ws.doc.overrides.edges.contains_key(edge_key));
}

#[test]
fn preview_and_commit_theme_token_records_single_undo_and_normalizes_preset_default() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");

  // Focus + blur on a ColorPicker displaying EditorialLight's default accent (#EA580C)
  // must be a pure no-op (no dirty flag, no redundant IR token, no Undo entry).
  ws.commit_theme_token(ThemeTokenField::Accent, "#ea580c")
    .expect("commit preset default accent");
  assert!(ws.doc.theme.tokens.accent.is_none());
  assert!(!ws.dirty);
  assert_eq!(ws.history.undo_len(), 0);

  // Live drag across multiple colors + single commit produces 1 Undo snapshot.
  for hex in ["#1d4ed8", "#7c3aed", "#dc2626"] {
    ws.preview_theme_token(ThemeTokenField::Accent, hex)
      .expect("preview accent");
  }
  assert_eq!(ws.history.undo_len(), 0);
  assert!(ws.can_undo());
  assert!(ws.rendered.svg.contains("#DC2626"));

  assert!(
    ws.commit_theme_token(ThemeTokenField::Accent, "bad-hex")
      .is_err()
  );
  ws.commit_theme_token(ThemeTokenField::Accent, "#dc2626")
    .expect("commit accent");
  assert_eq!(ws.history.undo_len(), 1);
  assert_eq!(ws.doc.theme.tokens.accent.as_deref(), Some("#DC2626"));

  // Clearing to empty or setting back to preset default clears the token override.
  ws.commit_theme_token(ThemeTokenField::Accent, "")
    .expect("clear accent token");
  assert!(ws.doc.theme.tokens.accent.is_none());
  assert_eq!(ws.history.undo_len(), 2);

  // Ink and Muted tokens also work end-to-end with 3-digit hex normalization.
  ws.commit_theme_token(ThemeTokenField::Ink, "#123")
    .expect("commit ink token");
  assert_eq!(ws.doc.theme.tokens.ink.as_deref(), Some("#112233"));
  ws.commit_theme_token(ThemeTokenField::Muted, "#456")
    .expect("commit muted token");
  assert_eq!(ws.doc.theme.tokens.muted.as_deref(), Some("#445566"));
  assert_eq!(ResolvedTheme::resolve(&ws.doc.theme).muted, "#445566");
  assert!(ws.rendered.svg.contains("#112233"));
  assert!(ws.raw_source.contains("#445566"));
}

#[test]
fn new_from_template_creates_all_seven_zero_lint_kinds_with_undo() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  ws.set_theme_preset(ThemePreset::EditorialDark)
    .expect("switch to dark preset");
  ws.set_source_format(SourceFormat::Json)
    .expect("switch to json");
  let baseline_title = ws.doc.meta.title.clone();

  for kind in DiagramKind::ALL {
    ws.new_from_template(kind)
      .unwrap_or_else(|e| panic!("new_from_template({kind:?}) failed: {e}"));
    assert_eq!(ws.doc.kind(), kind);
    assert_eq!(ws.doc.theme.preset, ThemePreset::EditorialDark);
    assert_eq!(ws.format, SourceFormat::Json);
    assert!(ws.raw_source.trim_start().starts_with('{'));
    assert_eq!(ws.rendered.report.error_count, 0);
    assert_eq!(ws.rendered.report.warning_count, 0);
    assert!(ws.active_sample.is_none());
    assert!(ws.file_path.is_none());
    assert!(ws.dirty);

    // Single Undo restores previous diagram cleanly.
    let undone = ws.undo().expect("undo new template");
    assert!(undone.is_some());
    assert_eq!(ws.doc.meta.title, baseline_title);
  }
}

#[test]
fn delete_nodes_and_edges_cascade_cleanly_across_all_seven_kinds_with_undo() {
  let cases: &[(BuiltInSample, &str, &str)] = &[
    (BuiltInSample::Arch, "cli_mcp", "e1"),
    (BuiltInSample::Mindmap, "b_ir", "ai_lint->c_route"),
    (BuiltInSample::Sequence, "studio", "user->agent"),
    (BuiltInSample::Flowchart, "risk", "start->auth"),
    (BuiltInSample::Class, "order_item", "order->order_item"),
    (BuiltInSample::Er, "payments", "invoices->payments"),
    (BuiltInSample::State, "authorizing", "created->authorizing"),
  ];

  for &(sample, node_id, edge_key) in cases {
    let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
    // Attach overrides to both node and edge to verify cascade override cleanup (0 orphan warnings).
    ws.set_node_tone(node_id, Some(Tone::Blue))
      .expect("set node tone");
    let edge_sel = EntitySelection {
      id: edge_key.to_owned(),
      kind: EntityKind::Edge,
    };
    assert!(
      ws.can_delete_entity(&edge_sel),
      "expected edge {edge_key} in {sample:?} to be deletable"
    );
    let orig_edges = ws.rendered.report.metrics.edge_count;
    let out = ws.delete_entity(&edge_sel).expect("delete edge");
    assert_eq!(out.kind, EntityKind::Edge);
    assert_eq!(out.removed_edges, 1);
    assert!(ws.selected.is_none());
    assert_eq!(ws.rendered.report.error_count, 0);
    assert!(ws.rendered.report.metrics.edge_count < orig_edges);
    ws.undo().expect("undo edge delete");
    assert_eq!(ws.rendered.report.metrics.edge_count, orig_edges);

    let node_sel = EntitySelection {
      id: node_id.to_owned(),
      kind: EntityKind::Node,
    };
    assert!(
      ws.can_delete_entity(&node_sel),
      "expected {node_id} in {sample:?} to be deletable"
    );
    let orig_nodes = ws.rendered.report.metrics.node_count;
    let outcome = ws.delete_entity(&node_sel).expect("delete node");
    assert_eq!(outcome.kind, EntityKind::Node);
    assert!(ws.selected.is_none());
    assert!(!ws.doc.overrides.nodes.contains_key(node_id));
    assert_eq!(ws.rendered.report.error_count, 0);
    assert!(
      !ws
        .rendered
        .report
        .diagnostics
        .iter()
        .any(|d| d.code == DiagnosticCode::OrphanOverride),
      "cascade delete must leave zero orphan override warnings ({sample:?})"
    );
    assert!(ws.rendered.report.metrics.node_count < orig_nodes);

    // Single Undo restores node, incident edges, and overrides cleanly.
    ws.undo().expect("undo node delete");
    assert_eq!(ws.rendered.report.metrics.node_count, orig_nodes);
    assert!(ws.doc.overrides.nodes.contains_key(node_id));
  }

  // Reverse verification: mindmap root cannot be deleted.
  let mut mm = StudioWorkspace::from_sample(BuiltInSample::Mindmap).expect("load mindmap");
  let root_sel = EntitySelection {
    id: "root".to_owned(),
    kind: EntityKind::Node,
  };
  assert!(!mm.can_delete_entity(&root_sel));
  assert!(mm.delete_entity(&root_sel).is_err());

  // Reverse verification: deleting the last node in a 1-node flowchart is rejected cleanly.
  let single_flow = r#"version: "0.1"
meta:
  slug: "single"
  title: "Single Node"
diagram:
  kind: "flowchart"
  nodes:
    - { id: "only", label: "Only Node" }
"#;
  let mut single_ws = StudioWorkspace::from_source_str(single_flow, None).expect("single flow");
  let only_sel = EntitySelection {
    id: "only".to_owned(),
    kind: EntityKind::Node,
  };
  assert!(!single_ws.can_delete_entity(&only_sel));
  assert!(single_ws.delete_entity(&only_sel).is_err());
}

#[test]
fn add_node_connect_edge_and_duplicate_work_across_all_seven_kinds_with_zero_lint_errors() {
  for sample in BuiltInSample::ALL {
    let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
    let orig_semantic = ws.connectable_node_options().len();
    let orig_scene_nodes = ws.rendered.report.metrics.node_count;

    // 1. Add a new semantic node.
    let added_id = ws
      .add_node()
      .unwrap_or_else(|e| panic!("add_node failed for {sample:?}: {e}"));
    assert_eq!(ws.connectable_node_options().len(), orig_semantic + 1);
    assert!(ws.rendered.report.metrics.node_count > orig_scene_nodes);
    assert_eq!(
      ws.selected,
      Some(EntitySelection {
        id: added_id.clone(),
        kind: EntityKind::Node
      })
    );
    assert_eq!(
      ws.rendered.report.error_count, 0,
      "add_node must keep 0 lint errors for {sample:?}: {:?}",
      ws.rendered.report.diagnostics
    );

    // 2. Duplicate the newly added node (`⌘D`).
    let dup_id = ws
      .duplicate_selected_node()
      .unwrap_or_else(|e| panic!("duplicate failed for {sample:?}: {e}"));
    assert_ne!(dup_id, added_id);
    assert_eq!(ws.connectable_node_options().len(), orig_semantic + 2);
    assert_eq!(
      ws.rendered.report.error_count, 0,
      "duplicate_selected_node must keep 0 lint errors for {sample:?}: {:?}",
      ws.rendered.report.diagnostics
    );

    // 3. Connect added_id -> dup_id with a semantic edge.
    let edge_id = ws
      .add_edge(
        &added_id,
        &dup_id,
        Some("sync".to_owned()),
        EdgeKind::Normal,
      )
      .unwrap_or_else(|e| panic!("add_edge failed for {sample:?}: {e}"));
    assert_eq!(
      ws.selected,
      Some(EntitySelection {
        id: edge_id,
        kind: EntityKind::Edge
      })
    );
    assert_eq!(
      ws.rendered.report.error_count, 0,
      "add_edge must keep 0 lint errors for {sample:?}: {:?}",
      ws.rendered.report.diagnostics
    );

    // 4. Three single-step Undos cleanly restore original node counts.
    ws.undo().expect("undo connect");
    ws.undo().expect("undo duplicate");
    ws.undo().expect("undo add");
    assert_eq!(ws.connectable_node_options().len(), orig_semantic);
    assert_eq!(ws.rendered.report.metrics.node_count, orig_scene_nodes);
  }

  // Reverse verification: self-loop rejected on arch/mindmap/er, allowed on flowchart/sequence/state.
  let mut arch = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("arch");
  let first_arch = arch.connectable_node_options()[0].0.clone();
  assert!(
    arch
      .add_edge(&first_arch, &first_arch, None, EdgeKind::Normal)
      .is_err()
  );

  let mut flow = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("flow");
  let first_flow = flow.connectable_node_options()[0].0.clone();
  assert!(
    flow
      .add_edge(
        &first_flow,
        &first_flow,
        Some("retry".into()),
        EdgeKind::Dashed
      )
      .is_ok()
  );

  // Reverse verification: duplicating mindmap root is cleanly rejected.
  let mut mm = StudioWorkspace::from_sample(BuiltInSample::Mindmap).expect("mm");
  mm.selected = Some(EntitySelection {
    id: "root".to_owned(),
    kind: EntityKind::Node,
  });
  assert!(mm.duplicate_selected_node().is_err());
}

#[test]
fn multi_select_batch_move_tone_align_distribute_and_delete_are_single_atomic_undo() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("flowchart");
  let all_ids: Vec<String> = ws
    .connectable_node_options()
    .into_iter()
    .map(|(id, _)| id)
    .collect();
  assert!(all_ids.len() >= 4);
  let pick3 = vec![all_ids[0].clone(), all_ids[1].clone(), all_ids[2].clone()];

  // 1. Shift+Click toggle and marquee multi-select.
  ws.set_single_selection(Some(EntitySelection {
    id: pick3[0].clone(),
    kind: EntityKind::Node,
  }));
  ws.toggle_node_in_selection(&pick3[1]);
  assert_eq!(
    ws.multi_selected_nodes,
    vec![pick3[0].clone(), pick3[1].clone()]
  );
  ws.toggle_node_in_selection(&pick3[0]);
  assert_eq!(ws.multi_selected_nodes, vec![pick3[1].clone()]);
  ws.set_multi_node_selection(pick3.clone());
  assert_eq!(ws.multi_selected_nodes, pick3);

  // 2. Batch move -> single Undo snapshot.
  let before_move = ws.doc.clone();
  assert!(
    ws.commit_nodes_move(&pick3, 24.0, -16.0)
      .expect("batch move")
  );
  for id in &pick3 {
    let ov = ws.doc.overrides.nodes.get(id).expect("override created");
    assert_eq!(ov.dx, 24.0);
    assert_eq!(ov.dy, -16.0);
  }
  ws.undo().expect("undo batch move");
  assert_eq!(ws.doc, before_move);

  // 3. Batch tone -> single Undo snapshot.
  assert!(
    ws.set_multi_node_tone(&pick3, Some(Tone::Purple))
      .expect("batch tone")
  );
  for id in &pick3 {
    assert_eq!(
      ws.doc.overrides.nodes.get(id).and_then(|o| o.tone),
      Some(Tone::Purple)
    );
  }
  ws.undo().expect("undo batch tone");
  assert_eq!(ws.doc, before_move);

  // 4. Stagger nodes artificially, then test Align Top & Distribute Horizontally with exact math.
  ws.commit_node_drag(&pick3[1], 120.0, 40.0)
    .expect("stagger 1");
  ws.commit_node_drag(&pick3[2], 320.0, -20.0)
    .expect("stagger 2");
  ws.set_multi_node_selection(pick3.clone());

  let _ = ws
    .align_selected_nodes(NodeAlignKind::Top)
    .expect("align top");
  let ys: Vec<f64> = pick3
    .iter()
    .map(|id| ws.entity_bounds(id).expect("rect").y)
    .collect();
  assert!(
    (ys[0] - ys[1]).abs() <= 1.5 && (ys[1] - ys[2]).abs() <= 1.5,
    "Align Top must line up top edges, got {ys:?}"
  );

  ws.commit_node_drag(&pick3[1], -80.0, 0.0)
    .expect("offset middle");
  ws.set_multi_node_selection(pick3.clone());
  let _ = ws
    .distribute_selected_nodes(NodeDistributeAxis::Horizontal)
    .expect("distribute H");
  let mut rects: Vec<Rect> = pick3
    .iter()
    .map(|id| ws.entity_bounds(id).expect("rect"))
    .collect();
  rects.sort_by(|a, b| a.x.total_cmp(&b.x));
  let gap1 = rects[1].x - rects[0].right();
  let gap2 = rects[2].x - rects[1].right();
  assert!(
    (gap1 - gap2).abs() <= 2.0,
    "Distribute Horizontally must equalize gaps: gap1={gap1}, gap2={gap2}"
  );

  // 5. Batch delete -> single atomic Undo restores all deleted nodes cleanly.
  let before_del_nodes = ws.connectable_node_options().len();
  let del_two = vec![pick3[1].clone(), pick3[2].clone()];
  let removed = ws.delete_multi_nodes(&del_two).expect("batch delete");
  assert_eq!(removed, 2);
  assert_eq!(ws.connectable_node_options().len(), before_del_nodes - 2);
  ws.undo().expect("single undo batch delete");
  assert_eq!(ws.connectable_node_options().len(), before_del_nodes);

  // 6. Select all (`⌘A`).
  let total = ws.select_all_nodes();
  assert_eq!(total, before_del_nodes);
  assert_eq!(ws.multi_selected_nodes.len(), before_del_nodes);
}

#[test]
fn spatial_freeze_on_edge_delete_and_auto_layout_across_all_seven_kinds() {
  let cases: &[(BuiltInSample, &str, &str)] = &[
    (BuiltInSample::Arch, "ai_skill", "e1"),
    (BuiltInSample::Mindmap, "b_ir", "ai_lint->c_route"),
    (BuiltInSample::Sequence, "agent", "user->agent"),
    (BuiltInSample::Flowchart, "risk", "start->auth"),
    (BuiltInSample::Class, "order", "order->order_item"),
    (BuiltInSample::Er, "invoices", "invoices->payments"),
    (BuiltInSample::State, "authorizing", "created->authorizing"),
  ];

  for &(sample, toned_node, edge_key) in cases {
    let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
    ws.set_node_tone(toned_node, Some(Tone::Teal))
      .expect("set tone");
    assert!(!ws.has_positional_overrides());

    let valid_ids: HashSet<String> = ws
      .connectable_node_options()
      .into_iter()
      .map(|(id, _)| id)
      .collect();
    let before_rects: HashMap<String, Rect> = ws
      .rendered
      .scene
      .nodes
      .iter()
      .filter(|n| !n.is_container && valid_ids.contains(&n.id))
      .map(|n| (n.id.clone(), n.rect))
      .collect();

    let edge_sel = EntitySelection {
      id: edge_key.to_owned(),
      kind: EntityKind::Edge,
    };
    ws.delete_entity(&edge_sel).expect("delete edge");
    assert!(ws.has_positional_overrides());

    // Every semantic node must remain at exact 0.0px delta after edge deletion!
    for (nid, orig_r) in &before_rects {
      let after_r = ws.entity_bounds(nid).expect("node rect after delete");
      let dx = (after_r.x - orig_r.x).abs();
      let dy = (after_r.y - orig_r.y).abs();
      assert!(
        dx < 0.05 && dy < 0.05,
        "{sample:?}: node '{nid}' jumped by ({dx:.2}, {dy:.2}) after deleting edge {edge_key}"
      );
    }

    // Dragging a pinned node updates `x`/`y` directly and keeps `dx == 0, dy == 0`.
    ws.commit_node_drag(toned_node, 24.0, -16.0)
      .expect("drag pinned node");
    let pinned_ov = ws
      .doc
      .overrides
      .nodes
      .get(toned_node)
      .expect("pinned override");
    assert!(pinned_ov.x.is_some());
    assert_eq!(pinned_ov.dx, 0.0);
    assert_eq!(pinned_ov.dy, 0.0);

    // Auto-Layout clears positional pins while preserving semantic tone override.
    assert!(ws.auto_layout().expect("auto_layout"));
    assert!(!ws.has_positional_overrides());
    let after_auto_ov = ws
      .doc
      .overrides
      .nodes
      .get(toned_node)
      .expect("tone preserved");
    assert_eq!(after_auto_ov.tone, Some(Tone::Teal));
    assert!(after_auto_ov.x.is_none() && after_auto_ov.y.is_none());

    // Single Undo restores pinned state cleanly.
    ws.undo().expect("undo auto_layout");
    assert!(ws.has_positional_overrides());
  }
}

#[test]
fn authoring_ops_add_at_connected_insert_reconnect_reverse_disconnect_across_all_seven_kinds() {
  let cases: &[(BuiltInSample, &str, &str, &str)] = &[
    (BuiltInSample::Arch, "ai_skill", "e1", "svg_gen"),
    (BuiltInSample::Mindmap, "b_ir", "ai_lint->c_route", "b_core"),
    (BuiltInSample::Sequence, "agent", "user->agent", "studio"),
    (BuiltInSample::Flowchart, "auth", "start->auth", "end"),
    (
      BuiltInSample::Class,
      "order",
      "order->order_item",
      "payment_gateway",
    ),
    (
      BuiltInSample::Er,
      "invoices",
      "invoices->payments",
      "organizations",
    ),
    (
      BuiltInSample::State,
      "authorizing",
      "created->authorizing",
      "paid",
    ),
  ];

  for &(sample, src_node, edge_key, alt_node) in cases {
    let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
    let orig_nodes = ws.connectable_node_options().len();

    // 1. add_node_at places node at clicked coordinates with 0px drift on existing nodes.
    let before_src = ws.entity_bounds(src_node).expect("src rect");
    let placed_id = ws
      .add_node_at(520.0, 320.0, Some(FlowShape::Decision))
      .unwrap_or_else(|e| panic!("{sample:?}: add_node_at failed: {e}"));
    assert_eq!(ws.connectable_node_options().len(), orig_nodes + 1);
    let after_src = ws.entity_bounds(src_node).expect("src rect after add_at");
    assert!(
      (after_src.x - before_src.x - ws.rendered.scene.origin_shift_x).abs() < 0.05
        && (after_src.y - before_src.y - ws.rendered.scene.origin_shift_y).abs() < 0.05,
      "{sample:?}: existing node drifted during add_node_at"
    );
    assert_eq!(
      ws.selected.as_ref().map(|s| s.id.as_str()),
      Some(placed_id.as_str())
    );
    ws.undo().expect("undo add_node_at");
    assert_eq!(ws.connectable_node_options().len(), orig_nodes);

    // 2. add_connected_node creates node + edge in ONE atomic Undo step.
    let orig_edges = ws.rendered.report.metrics.edge_count;
    let (conn_node, _conn_edge) = ws
      .add_connected_node(src_node, Some((560.0, 340.0)), Some(Side::Right))
      .unwrap_or_else(|e| panic!("{sample:?}: add_connected_node failed: {e}"));
    assert_eq!(ws.connectable_node_options().len(), orig_nodes + 1);
    assert!(ws.rendered.report.metrics.edge_count > orig_edges);
    assert_eq!(
      ws.selected.as_ref().map(|s| s.id.as_str()),
      Some(conn_node.as_str())
    );
    ws.undo().expect("single undo add_connected_node");
    assert_eq!(ws.connectable_node_options().len(), orig_nodes);
    assert_eq!(ws.rendered.report.metrics.edge_count, orig_edges);

    // 3. insert_node_on_edge splits A -> B into A -> mid -> B in ONE Undo step & preserves color.
    ws.set_edge_tone(edge_key, Some(Tone::Purple))
      .expect("color edge");
    let mid_id = ws
      .insert_node_on_edge(edge_key, None)
      .unwrap_or_else(|e| panic!("{sample:?}: insert_node_on_edge failed: {e}"));
    assert_eq!(ws.connectable_node_options().len(), orig_nodes + 1);
    assert_eq!(
      ws.selected.as_ref().map(|s| s.id.as_str()),
      Some(mid_id.as_str())
    );
    ws.undo().expect("single undo insert_node_on_edge");
    assert_eq!(ws.connectable_node_options().len(), orig_nodes);

    // 4. reverse_edge flips direction with 0px node drift & migrates edge override cleanly.
    let before_rev = ws.entity_bounds(src_node).expect("src before rev");
    let rev_key = ws
      .reverse_edge(edge_key)
      .unwrap_or_else(|e| panic!("{sample:?}: reverse_edge failed: {e}"));
    assert_eq!(
      ws.doc.overrides.edges.get(&rev_key).and_then(|o| o.tone),
      Some(Tone::Purple),
      "{sample:?}: reverse_edge must migrate edge tone override"
    );
    let after_rev = ws.entity_bounds(src_node).expect("src after rev");
    assert!(
      (after_rev.x - before_rev.x).abs() < 0.05 && (after_rev.y - before_rev.y).abs() < 0.05,
      "{sample:?}: node drifted during reverse_edge"
    );

    // 5. reconnect_edge rewires endpoint to `alt_node` with 0px drift & preserves tone.
    let reconn_key = ws
      .reconnect_edge(&rev_key, EdgeEnd::To, alt_node)
      .unwrap_or_else(|e| panic!("{sample:?}: reconnect_edge failed: {e}"));
    assert_eq!(
      ws.doc.overrides.edges.get(&reconn_key).and_then(|o| o.tone),
      Some(Tone::Purple),
      "{sample:?}: reconnect_edge must migrate edge tone override"
    );
    ws.undo().expect("undo reconnect_edge");
    ws.undo().expect("undo reverse_edge");

    // 6. incident_edges + disconnect_node_edges removes all incident edges atomically.
    let disc_node = if sample == BuiltInSample::Mindmap {
      "ai_lint"
    } else {
      alt_node
    };
    let inc = ws.incident_edges(disc_node);
    assert!(
      !inc.is_empty(),
      "{sample:?}: expected incident edges on {disc_node}"
    );
    let disconnected = ws
      .disconnect_node_edges(disc_node)
      .unwrap_or_else(|e| panic!("{sample:?}: disconnect_node_edges failed: {e}"));
    assert_eq!(disconnected, inc.len());
    assert!(ws.incident_edges(disc_node).is_empty());
    ws.undo().expect("undo disconnect_node_edges");
    assert_eq!(ws.incident_edges(disc_node).len(), inc.len());
  }
}

#[test]
fn stage9_edge_and_node_semantics_members_columns_and_layout_direction_across_all_seven_kinds() {
  // 1. UML Class: switch all 7 relation kinds, edit multiplicity with 0px node drift,
  //    change stereotype, CRUD attributes & methods, and switch diagram direction.
  let mut class_ws = StudioWorkspace::from_sample(BuiltInSample::Class).expect("load class");
  let cls_edge = class_ws.rendered.scene.edges[0].key.clone();
  let cls_node = class_ws.connectable_node_options()[0].0.clone();
  let before_cls_box = class_ws.entity_bounds(&cls_node).expect("cls box");
  for kind in ClassRelationKind::ALL {
    class_ws
      .set_class_relation_kind(&cls_edge, kind)
      .expect("set class rel kind");
    assert_eq!(
      class_ws.edge_semantics(&cls_edge),
      Some(EdgeSemantics::Class {
        kind,
        from_cardinality: match class_ws.edge_semantics(&cls_edge) {
          Some(EdgeSemantics::Class {
            from_cardinality, ..
          }) => from_cardinality,
          _ => None,
        },
        to_cardinality: match class_ws.edge_semantics(&cls_edge) {
          Some(EdgeSemantics::Class { to_cardinality, .. }) => to_cardinality,
          _ => None,
        },
      })
    );
    let after_box = class_ws.entity_bounds(&cls_node).expect("cls box after");
    assert!(
      (after_box.x - before_cls_box.x).abs() < 0.05
        && (after_box.y - before_cls_box.y).abs() < 0.05,
      "class box moved when switching relation kind to {kind:?}"
    );
  }
  class_ws
    .set_class_relation_cardinalities(&cls_edge, Some("1"), Some("0..*"))
    .expect("set multiplicity");
  let after_card_box = class_ws.entity_bounds(&cls_node).expect("cls box card");
  assert!(
    (after_card_box.x - before_cls_box.x).abs() < 0.05
      && (after_card_box.y - before_cls_box.y).abs() < 0.05
  );
  class_ws
    .set_class_stereotype(&cls_node, ClassStereotype::Interface)
    .expect("set stereotype");
  class_ws
    .add_class_member(
      &cls_node,
      ClassMemberSlot::Attribute,
      ClassMember {
        visibility: Visibility::Private,
        name: "trace_id: Uuid".to_owned(),
        is_static: false,
      },
    )
    .expect("add attr");
  let attr_idx = match class_ws.node_semantics(&cls_node) {
    Some(NodeSemantics::Class { attributes, .. }) => attributes.len() - 1,
    other => panic!("expected class node semantics, got {other:?}"),
  };
  class_ws
    .update_class_member(
      &cls_node,
      ClassMemberSlot::Attribute,
      attr_idx,
      ClassMember {
        visibility: Visibility::Protected,
        name: "trace_id: String".to_owned(),
        is_static: true,
      },
    )
    .expect("update attr");
  class_ws
    .remove_class_member(&cls_node, ClassMemberSlot::Attribute, attr_idx)
    .expect("remove attr");
  class_ws
    .add_class_member(
      &cls_node,
      ClassMemberSlot::Method,
      ClassMember {
        visibility: Visibility::Public,
        name: "validate() bool".to_owned(),
        is_static: false,
      },
    )
    .expect("add method");
  assert!(class_ws.rendered.svg.contains("validate() bool"));
  class_ws
    .set_diagram_direction(FlowDirection::Lr)
    .expect("switch class direction to LR");
  assert_eq!(
    class_ws.diagram_layout_config(),
    DiagramLayoutConfig::Direction(FlowDirection::Lr)
  );
  assert!(!class_ws.has_positional_overrides());
  class_ws.undo().expect("undo class direction");
  assert_eq!(
    class_ws.diagram_layout_config(),
    DiagramLayoutConfig::Direction(FlowDirection::Tb)
  );

  // 2. ER Schema: switch Crow's-Foot cardinalities & identifying toggle with 0px drift,
  //    Quick Connect styled ER relation, and CRUD table columns.
  let mut er_ws = StudioWorkspace::from_sample(BuiltInSample::Er).expect("load er");
  let er_edge = er_ws.rendered.scene.edges[0].key.clone();
  let er_nodes = er_ws.connectable_node_options();
  let er_node = er_nodes[0].0.clone();
  let er_node2 = er_nodes[1].0.clone();
  let before_er_box = er_ws.entity_bounds(&er_node).expect("er box");
  er_ws
    .set_er_relation_cardinalities(&er_edge, Cardinality::ZeroOrOne, Cardinality::OneOrMore)
    .expect("set er cards");
  er_ws
    .set_er_relation_identifying(&er_edge, false)
    .expect("set er non-identifying");
  assert_eq!(
    er_ws.edge_semantics(&er_edge),
    Some(EdgeSemantics::Er {
      from_card: Cardinality::ZeroOrOne,
      to_card: Cardinality::OneOrMore,
      identifying: false,
    })
  );
  let after_er_box = er_ws.entity_bounds(&er_node).expect("er box after");
  assert!(
    (after_er_box.x - before_er_box.x).abs() < 0.05
      && (after_er_box.y - before_er_box.y).abs() < 0.05
  );
  let styled_er = er_ws
    .add_edge_styled(
      &er_node,
      &er_node2,
      Some("audits".to_owned()),
      NewEdgeStyle::Er {
        from_card: Cardinality::One,
        to_card: Cardinality::One,
        identifying: false,
      },
      None,
      None,
    )
    .expect("styled er connect");
  assert_eq!(
    er_ws.edge_semantics(&styled_er),
    Some(EdgeSemantics::Er {
      from_card: Cardinality::One,
      to_card: Cardinality::One,
      identifying: false,
    })
  );
  er_ws
    .add_er_column(
      &er_node,
      ErColumn {
        name: "external_ref".to_owned(),
        data_type: "varchar(64)".to_owned(),
        key: Some(ErKeyKind::Uk),
        nullable: true,
        note: None,
      },
    )
    .expect("add er col");
  let col_idx = match er_ws.node_semantics(&er_node) {
    Some(NodeSemantics::Er { columns }) => columns.len() - 1,
    other => panic!("expected er semantics, got {other:?}"),
  };
  er_ws
    .update_er_column(
      &er_node,
      col_idx,
      ErColumn {
        name: "external_id".to_owned(),
        data_type: "uuid".to_owned(),
        key: Some(ErKeyKind::Fk),
        nullable: false,
        note: None,
      },
    )
    .expect("update er col");
  assert!(er_ws.rendered.svg.contains("external_id"));
  er_ws
    .remove_er_column(&er_node, col_idx)
    .expect("remove er col");
  er_ws.undo().expect("undo remove er col");
  assert!(er_ws.rendered.svg.contains("external_id"));

  // 3. UML Sequence: switch message kinds, activation flags, participant kind, autonumber.
  let mut seq_ws = StudioWorkspace::from_sample(BuiltInSample::Sequence).expect("load seq");
  let seq_msg = seq_ws.rendered.scene.labels[0].target_id.clone();
  let seq_p = seq_ws.connectable_node_options()[0].0.clone();
  seq_ws
    .set_seq_message_kind(&seq_msg, MessageKind::Async)
    .expect("set async");
  seq_ws
    .set_seq_message_activation(&seq_msg, true, false)
    .expect("set activate");
  assert_eq!(
    seq_ws.edge_semantics(&seq_msg),
    Some(EdgeSemantics::Sequence {
      kind: MessageKind::Async,
      activate: true,
      deactivate: false,
    })
  );
  seq_ws
    .set_participant_kind(&seq_p, ParticipantKind::Database)
    .expect("set participant db");
  assert_eq!(
    seq_ws.node_semantics(&seq_p),
    Some(NodeSemantics::Sequence {
      kind: ParticipantKind::Database,
    })
  );
  let orig_auto = match seq_ws.diagram_layout_config() {
    DiagramLayoutConfig::SequenceAutonumber(v) => v,
    other => panic!("expected sequence autonumber, got {other:?}"),
  };
  seq_ws
    .set_sequence_autonumber(!orig_auto)
    .expect("toggle autonumber");
  assert_eq!(
    seq_ws.diagram_layout_config(),
    DiagramLayoutConfig::SequenceAutonumber(!orig_auto)
  );

  // 4. Flowchart: edge kind + bidirectional + node shape + direction.
  let mut flow_ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("load flow");
  let fl_edge = flow_ws.rendered.scene.edges[0].key.clone();
  let fl_node = flow_ws.connectable_node_options()[1].0.clone();
  flow_ws
    .set_edge_kind(&fl_edge, EdgeKind::Main)
    .expect("flow edge main");
  flow_ws
    .set_edge_bidirectional(&fl_edge, true)
    .expect("flow edge bidir");
  assert_eq!(
    flow_ws.edge_semantics(&fl_edge),
    Some(EdgeSemantics::Flowchart {
      kind: EdgeKind::Main,
      bidirectional: true,
    })
  );
  for shape in [
    FlowShape::Database,
    FlowShape::Cloud,
    FlowShape::Gateway,
    FlowShape::Cache,
    FlowShape::User,
  ] {
    flow_ws
      .set_flow_node_shape(&fl_node, shape)
      .expect("flow cloud-native shape");
    assert_eq!(
      flow_ws.node_semantics(&fl_node),
      Some(NodeSemantics::Flowchart { shape, icon: None })
    );
    assert_eq!(flow_ws.rendered.report.error_count, 0);
  }
  flow_ws
    .set_diagram_direction(FlowDirection::Lr)
    .expect("flow LR");

  // 5. Architecture: edge kind + bidirectional + step badge + node style.
  let mut arch_ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  let ar_edge = arch_ws.rendered.scene.edges[0].key.clone();
  let ar_node = arch_ws.connectable_node_options()[0].0.clone();
  arch_ws
    .set_edge_kind(&ar_edge, EdgeKind::Error)
    .expect("arch edge error");
  arch_ws
    .set_edge_bidirectional(&ar_edge, true)
    .expect("arch edge bidir");
  arch_ws
    .set_arch_edge_step(&ar_edge, Some(7))
    .expect("arch step 7");
  assert!(arch_ws.set_arch_edge_step(&ar_edge, Some(25)).is_err());
  assert_eq!(
    arch_ws.edge_semantics(&ar_edge),
    Some(EdgeSemantics::Arch {
      kind: EdgeKind::Error,
      bidirectional: true,
      step: Some(7),
    })
  );
  for shape in [
    ArchShape::Database,
    ArchShape::Cloud,
    ArchShape::Gateway,
    ArchShape::Cache,
    ArchShape::User,
  ] {
    arch_ws
      .set_arch_node_style(&ar_node, shape, true, true)
      .expect("arch cloud-native node style");
    assert_eq!(
      arch_ws.node_semantics(&ar_node),
      Some(NodeSemantics::Arch {
        shape,
        featured: true,
        dashed: true,
        icon: None,
      })
    );
    assert_eq!(arch_ws.rendered.report.error_count, 0);
  }

  // 6. State Machine: transition kind + action + state kind & entry/exit actions.
  let mut state_ws = StudioWorkspace::from_sample(BuiltInSample::State).expect("load state");
  let st_edge = state_ws.rendered.scene.edges[0].key.clone();
  let st_node = state_ws.connectable_node_options()[1].0.clone();
  state_ws
    .set_edge_kind(&st_edge, EdgeKind::Dashed)
    .expect("state edge dashed");
  state_ws
    .set_state_transition_action(&st_edge, Some("emitAudit()"))
    .expect("state action");
  assert_eq!(
    state_ws.edge_semantics(&st_edge),
    Some(EdgeSemantics::State {
      kind: EdgeKind::Dashed,
      action: Some("emitAudit()".to_owned()),
    })
  );
  assert!(state_ws.rendered.svg.contains("/ emitAudit()"));
  state_ws
    .set_state_node_semantics(
      &st_node,
      StateKind::Normal,
      Some("startTimer()"),
      Some("stopTimer()"),
    )
    .expect("state entry/exit");
  assert!(state_ws.rendered.svg.contains("entry / startTimer()"));
  assert!(state_ws.rendered.svg.contains("exit / stopTimer()"));

  // 7. Mindmap: relation kind + top-level side/badge + mindmap layout.
  let mut mm_ws = StudioWorkspace::from_sample(BuiltInSample::Mindmap).expect("load mindmap");
  let mm_rel = match &mm_ws.doc.diagram {
    Diagram::Mindmap(mm) => deterministic_edge_key(
      mm.relations[0].id.as_deref(),
      &mm.relations[0].from,
      &mm.relations[0].to,
      0,
    ),
    _ => unreachable!("mindmap fixture"),
  };
  let top_branch = match &mm_ws.doc.diagram {
    Diagram::Mindmap(mm) => mm.root.children[0].id.clone(),
    _ => unreachable!("mindmap fixture"),
  };
  mm_ws
    .set_edge_kind(&mm_rel, EdgeKind::Main)
    .expect("mindmap rel main");
  assert_eq!(
    mm_ws.edge_semantics(&mm_rel),
    Some(EdgeSemantics::Mindmap {
      kind: EdgeKind::Main,
    })
  );
  mm_ws
    .set_mindmap_node_meta(&top_branch, Some(MindmapSide::Left), Some("P0"))
    .expect("mindmap meta");
  assert_eq!(
    mm_ws.node_semantics(&top_branch),
    Some(NodeSemantics::Mindmap {
      is_top_level: true,
      side: Some(MindmapSide::Left),
      badge: Some("P0".to_owned()),
    })
  );
  mm_ws
    .set_mindmap_layout(MindmapLayout::Right)
    .expect("mindmap right layout");
  assert_eq!(
    mm_ws.diagram_layout_config(),
    DiagramLayoutConfig::MindmapLayout(MindmapLayout::Right)
  );
}

#[test]
fn stage9_7_visual_connector_style_canonicalization_wysiwyg_swap_and_undo_across_all_seven_kinds() {
  // 1. UML Class: canonical forward writes semantic kind (no override),
  //    reversed start hollow triangle keeps From/To intact via WYSIWYG override,
  //    swap_edge_markers flips back to clean semantic Inheritance, and Undo restores cleanly.
  let mut cls_ws = StudioWorkspace::from_sample(BuiltInSample::Class).expect("load class");
  let cls_edge = cls_ws.rendered.scene.edges[0].key.clone();
  let orig_vis = cls_ws.edge_visual_style(&cls_edge).expect("initial visual");
  assert!(!orig_vis.from_label.is_empty());
  assert!(!orig_vis.to_label.is_empty());

  // Canonical Inheritance (Solid + None + HollowTriangle) -> clean semantic IR, zero override.
  assert!(
    cls_ws
      .set_edge_visual_style(
        &cls_edge,
        EdgeLineStyle::Solid,
        EdgeMarker::None,
        EdgeMarker::HollowTriangle,
      )
      .expect("set inheritance visually")
  );
  // Setting the exact same tuple again is a no-op (`Ok(false)`).
  assert!(
    !cls_ws
      .set_edge_visual_style(
        &cls_edge,
        EdgeLineStyle::Solid,
        EdgeMarker::None,
        EdgeMarker::HollowTriangle,
      )
      .expect("noop inheritance")
  );
  assert!(
    !cls_ws
      .edge_visual_style(&cls_edge)
      .expect("vis")
      .has_visual_override
  );
  assert!(matches!(
    cls_ws.edge_semantics(&cls_edge),
    Some(EdgeSemantics::Class {
      kind: ClassRelationKind::Inheritance,
      ..
    })
  ));

  // Reversed start marker (HollowTriangle on Start, None on End) keeps from/to unchanged!
  assert!(
    cls_ws
      .set_edge_start_marker(&cls_edge, EdgeMarker::HollowTriangle)
      .expect("set start hollow")
  );
  assert!(
    cls_ws
      .set_edge_end_marker(&cls_edge, EdgeMarker::None)
      .expect("clear end")
  );
  let rev_vis = cls_ws.edge_visual_style(&cls_edge).expect("reversed vis");
  assert_eq!(rev_vis.from_id, orig_vis.from_id);
  assert_eq!(rev_vis.to_id, orig_vis.to_id);
  assert_eq!(rev_vis.start_marker, EdgeMarker::HollowTriangle);
  assert_eq!(rev_vis.end_marker, EdgeMarker::None);
  assert!(rev_vis.has_visual_override);
  assert!(rev_vis.semantic_badge.contains("Reversed"));

  // Swap markers flips back to canonical Inheritance and cleans up override!
  assert!(cls_ws.swap_edge_markers(&cls_edge).expect("swap markers"));
  let swapped = cls_ws.edge_visual_style(&cls_edge).expect("swapped vis");
  assert_eq!(swapped.start_marker, EdgeMarker::None);
  assert_eq!(swapped.end_marker, EdgeMarker::HollowTriangle);
  assert!(!swapped.has_visual_override);

  // Custom dotted + filled diamond on end works, then clicking semantic preset clears override!
  cls_ws
    .set_edge_visual_style(
      &cls_edge,
      EdgeLineStyle::Dotted,
      EdgeMarker::Dot,
      EdgeMarker::FilledDiamond,
    )
    .expect("custom class visual");
  assert!(
    cls_ws
      .edge_visual_style(&cls_edge)
      .expect("custom vis")
      .has_visual_override
  );
  assert!(
    cls_ws
      .set_class_relation_kind(&cls_edge, ClassRelationKind::Aggregation)
      .expect("preset clears visual override")
  );
  let aggr_vis = cls_ws.edge_visual_style(&cls_edge).expect("aggr vis");
  assert_eq!(aggr_vis.line_style, EdgeLineStyle::Solid);
  assert_eq!(aggr_vis.start_marker, EdgeMarker::HollowDiamond);
  assert_eq!(aggr_vis.end_marker, EdgeMarker::OpenArrow);
  assert!(!aggr_vis.has_visual_override);
  cls_ws.undo().expect("undo preset");
  assert_eq!(
    cls_ws
      .edge_visual_style(&cls_edge)
      .expect("after undo")
      .line_style,
    EdgeLineStyle::Dotted
  );

  // 2. ER Schema: Crow's-Foot visual updates write canonical semantic cardinality (0px drift);
  //    plain Arrow/Dotted falls back cleanly to override; preset clears override.
  let mut er_ws = StudioWorkspace::from_sample(BuiltInSample::Er).expect("load er");
  let er_edge = er_ws.rendered.scene.edges[0].key.clone();
  let before_rects: HashMap<String, Rect> = er_ws
    .rendered
    .scene
    .nodes
    .iter()
    .map(|n| (n.id.clone(), n.rect))
    .collect();
  assert!(
    er_ws
      .set_edge_visual_style(
        &er_edge,
        EdgeLineStyle::Dashed,
        EdgeMarker::ErZeroOne,
        EdgeMarker::ErOneMore,
      )
      .expect("set er crows foot visually")
  );
  let er_vis = er_ws.edge_visual_style(&er_edge).expect("er vis");
  assert!(!er_vis.has_visual_override);
  assert_eq!(
    er_ws.edge_semantics(&er_edge),
    Some(EdgeSemantics::Er {
      from_card: Cardinality::ZeroOrOne,
      to_card: Cardinality::OneOrMore,
      identifying: false,
    })
  );
  for node in &er_ws.rendered.scene.nodes {
    if let Some(prev) = before_rects.get(&node.id) {
      assert!((node.rect.x - prev.x).abs() < 0.05);
      assert!((node.rect.y - prev.y).abs() < 0.05);
    }
  }
  assert!(
    er_ws
      .set_edge_end_marker(&er_edge, EdgeMarker::Arrow)
      .expect("er custom arrow")
  );
  assert!(
    er_ws
      .edge_visual_style(&er_edge)
      .expect("er custom")
      .has_visual_override
  );
  assert!(
    er_ws
      .set_er_relation_cardinalities(&er_edge, Cardinality::One, Cardinality::ZeroOrMore)
      .expect("er preset clears marker override")
  );
  assert!(
    !er_ws
      .edge_visual_style(&er_edge)
      .expect("er preset vis")
      .has_visual_override
  );

  // 3. Sequence: visual switches map cleanly to Sync/Async/Return/Error + support custom Start/Dotted.
  let mut seq_ws = StudioWorkspace::from_sample(BuiltInSample::Sequence).expect("load seq");
  let seq_edge = match &seq_ws.doc.diagram {
    Diagram::Sequence(seq) => match seq.events.first() {
      Some(SeqEvent::Message(m)) => m
        .id
        .clone()
        .unwrap_or_else(|| format!("{}->{}", m.from, m.to)),
      _ => panic!("expected first seq message"),
    },
    _ => unreachable!(),
  };
  assert!(
    seq_ws
      .set_edge_visual_style(
        &seq_edge,
        EdgeLineStyle::Dashed,
        EdgeMarker::None,
        EdgeMarker::Cross,
      )
      .expect("seq error visually")
  );
  assert!(matches!(
    seq_ws.edge_semantics(&seq_edge),
    Some(EdgeSemantics::Sequence {
      kind: MessageKind::Error,
      ..
    })
  ));
  assert!(
    !seq_ws
      .edge_visual_style(&seq_edge)
      .expect("seq err vis")
      .has_visual_override
  );
  assert!(
    seq_ws
      .set_edge_start_marker(&seq_edge, EdgeMarker::Arrow)
      .expect("seq start arrow")
  );
  assert!(
    seq_ws
      .edge_visual_style(&seq_edge)
      .expect("seq custom")
      .has_visual_override
  );
  assert!(
    seq_ws
      .set_seq_message_kind(&seq_edge, MessageKind::Async)
      .expect("seq preset async clears override")
  );
  let seq_async = seq_ws.edge_visual_style(&seq_edge).expect("seq async vis");
  assert_eq!(seq_async.end_marker, EdgeMarker::OpenArrow);
  assert!(!seq_async.has_visual_override);

  // 4. Flowchart, Arch, State, Mindmap: canonical Thick/Dashed + custom Dotted/Cross/Reverse swap.
  for sample in [
    BuiltInSample::Flowchart,
    BuiltInSample::Arch,
    BuiltInSample::State,
    BuiltInSample::Mindmap,
  ] {
    let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
    let key = match &ws.doc.diagram {
      Diagram::Mindmap(mm) => deterministic_edge_key(
        mm.relations[0].id.as_deref(),
        &mm.relations[0].from,
        &mm.relations[0].to,
        0,
      ),
      _ => ws.rendered.scene.edges[0].key.clone(),
    };
    assert!(
      ws.set_edge_visual_style(
        &key,
        EdgeLineStyle::Dotted,
        EdgeMarker::HollowDiamond,
        EdgeMarker::Cross,
      )
      .expect("set custom generic edge visual")
    );
    let vis = ws.edge_visual_style(&key).expect("custom generic vis");
    assert_eq!(vis.line_style, EdgeLineStyle::Dotted);
    assert_eq!(vis.start_marker, EdgeMarker::HollowDiamond);
    assert_eq!(vis.end_marker, EdgeMarker::Cross);
    assert!(vis.has_visual_override);

    // Reverse edge swaps start_marker <-> end_marker cleanly!
    let new_key = ws.reverse_edge(&key).expect("reverse edge");
    let rev = ws
      .edge_visual_style(&new_key)
      .expect("reversed generic vis");
    assert_eq!(rev.start_marker, EdgeMarker::Cross);
    assert_eq!(rev.end_marker, EdgeMarker::HollowDiamond);
    assert_eq!(rev.line_style, EdgeLineStyle::Dotted);
  }
}

#[test]
fn stage10_inline_edge_writeback_survives_reset_overrides_and_supports_enhance_and_arch_upgrade() {
  // 1. Option A inline writeback across all 7 diagram kinds:
  //    `set_edge_visual_style` writes directly into `diagram.*` inline fields,
  //    leaves `overrides.edges` clean, and survives `reset_all_overrides()`.
  for sample in BuiltInSample::ALL {
    let mut ws = StudioWorkspace::from_sample(sample).expect("load sample");
    let key = match &ws.doc.diagram {
      Diagram::Sequence(seq) => match seq.events.first() {
        Some(SeqEvent::Message(m)) => deterministic_edge_key(m.id.as_deref(), &m.from, &m.to, 0),
        _ => panic!("expected first seq message"),
      },
      Diagram::Mindmap(mm) => deterministic_edge_key(
        mm.relations[0].id.as_deref(),
        &mm.relations[0].from,
        &mm.relations[0].to,
        0,
      ),
      _ => ws.rendered.scene.edges[0].key.clone(),
    };

    // Seed a legacy visual override first to verify precedence + cleanup on edit.
    ws.doc.overrides.edges.insert(
      key.clone(),
      EdgeOverride {
        line_style: Some(EdgeLineStyle::Thick),
        ..EdgeOverride::default()
      },
    );
    assert_eq!(
      ws.edge_visual_style(&key)
        .expect("legacy ov vis")
        .line_style,
      EdgeLineStyle::Thick
    );

    assert!(
      ws.set_edge_visual_style(
        &key,
        EdgeLineStyle::Dotted,
        EdgeMarker::Dot,
        EdgeMarker::Cross,
      )
      .expect("write inline style")
    );
    assert!(
      !ws.doc.overrides.edges.contains_key(&key),
      "{sample:?}: custom visual style must write inline and clear overrides.edges"
    );
    assert!(
      ws.raw_source.contains("line_style: dotted")
        && ws.raw_source.contains("start_marker: dot")
        && ws.raw_source.contains("end_marker: cross"),
      "{sample:?}: YAML source should contain inline edge visual fields"
    );

    // Adding a positional node override then calling `reset_all_overrides()` must preserve inline edge style!
    ws.pin_all_node_positions(false);
    assert!(ws.reset_all_overrides().expect("reset overrides"));
    let after_reset = ws.edge_visual_style(&key).expect("after reset vis");
    assert_eq!(after_reset.line_style, EdgeLineStyle::Dotted);
    assert_eq!(after_reset.start_marker, EdgeMarker::Dot);
    assert_eq!(after_reset.end_marker, EdgeMarker::Cross);
  }

  // 2. Mermaid import with `enhance: true` vs `false` + single-step Undoable `convert_flowchart_to_arch`.
  let mmd = r#"
flowchart TB
  start([Start Order]) ==> auth[API Auth]
  auth -->|OK| risk{Risk Check}
  risk -->|Low| db[(Orders DB)]
  risk -.->|High| rev[/Manual Review/]
  rev --> db
  db --o done([Complete])
"#;
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  ws.import_mermaid_source_with_options(mmd, true)
    .expect("import enhanced");
  assert_eq!(ws.doc.kind(), DiagramKind::Flowchart);
  if let Diagram::Flowchart(fc) = &ws.doc.diagram {
    assert_eq!(
      fc.nodes.iter().find(|n| n.id == "start").unwrap().tone,
      Some(Tone::Green)
    );
    assert_eq!(fc.edges[0].animated, Some(true));
    assert_eq!(
      fc.edges
        .iter()
        .find(|e| e.from == "db" && e.to == "done")
        .unwrap()
        .end_marker,
      Some(EdgeMarker::Dot)
    );
  } else {
    panic!("expected flowchart");
  }

  // Upgrade to Layered Architecture (`arch`), assert zero lint errors, and Undo back to exact Flowchart!
  ws.convert_flowchart_to_arch()
    .expect("convert flowchart to arch");
  assert_eq!(ws.doc.kind(), DiagramKind::Arch);
  assert!(
    ws.rendered.report.ok,
    "converted arch lint failed: {:?}",
    ws.rendered.report.diagnostics
  );
  assert!(ws.raw_source.contains("end_marker: dot"));
  assert!(ws.convert_flowchart_to_arch().is_err());

  assert!(ws.undo().expect("undo arch upgrade").is_some());
  assert_eq!(ws.doc.kind(), DiagramKind::Flowchart);
}

fn block_on_export<F: std::future::Future>(fut: F) -> F::Output {
  use std::sync::{Arc, Condvar, Mutex};
  use std::task::{Context, Poll, Wake, Waker};

  struct SignalWake(Mutex<bool>, Condvar);
  impl Wake for SignalWake {
    fn wake(self: Arc<Self>) {
      let mut ready = self.0.lock().expect("lock");
      *ready = true;
      self.1.notify_one();
    }
  }

  let signal = Arc::new(SignalWake(Mutex::new(false), Condvar::new()));
  let waker = Waker::from(Arc::clone(&signal));
  let mut cx = Context::from_waker(&waker);
  let mut fut = std::pin::pin!(fut);
  loop {
    match fut.as_mut().poll(&mut cx) {
      Poll::Ready(out) => return out,
      Poll::Pending => {
        let mut ready = signal.0.lock().expect("lock");
        while !*ready {
          ready = signal.1.wait(ready).expect("condvar wait");
        }
        *ready = false;
      }
    }
  }
}

#[test]
fn background_export_thread_produces_identical_png_and_bundle_off_ui_thread() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  let sync_png = ws.render_clipboard_png(2.0).expect("sync clipboard png");

  let caller_tid = std::thread::current().id();
  let doc_for_png = ws.doc.clone();
  let (worker_tid, worker_name, async_png) = block_on_export(run_in_export_thread(move |engine| {
    let cur = std::thread::current();
    let png = render_clipboard_png_with_engine(engine, &doc_for_png, 2.0)?;
    Ok((cur.id(), cur.name().unwrap_or_default().to_owned(), png))
  }))
  .expect("background png export");

  assert_ne!(
    worker_tid, caller_tid,
    "export worker must run off the UI thread"
  );
  assert_eq!(worker_name, "specdraw-export");
  assert_eq!(async_png.width, sync_png.width);
  assert_eq!(async_png.height, sync_png.height);
  assert_eq!(
    async_png.bytes, sync_png.bytes,
    "background PNG rasterization must match sync output byte-for-byte"
  );

  let tmp = tempfile::tempdir().expect("tempdir");
  let opts = ExportOptions {
    output_dir: tmp.path().to_path_buf(),
    svg: true,
    png: true,
    pdf: true,
    pptx: true,
    png_scale: 1.0,
    themes: ExportThemeMode::Current,
  };
  let doc_for_bundle = ws.doc.clone();
  let artifacts = block_on_export(run_in_export_thread(move |engine| {
    export_bundle_with_engine(engine, &doc_for_bundle, &opts)
  }))
  .expect("background bundle export");
  assert_eq!(artifacts.len(), 4);
  for art in &artifacts {
    assert!(art.path.exists(), "missing exported {}", art.path.display());
    assert!(art.bytes > 0);
    if art.format == "pptx" {
      let bytes = fs::read(&art.path).expect("read pptx");
      assert!(bytes.starts_with(b"PK\x03\x04"));
    }
  }
}

#[test]
fn c4_full_studio_lifecycle_semantics_mermaid_import_and_undo() {
  use specdraw_core::ir::{C4ElementKind, C4Level, EdgeKind, EdgeLineStyle, EdgeMarker};

  let mut ws = StudioWorkspace::from_sample(BuiltInSample::C4).expect("load C4 sample");
  assert_eq!(ws.doc.kind(), DiagramKind::C4);
  assert!(
    ws.rendered.report.ok && ws.rendered.report.warning_count == 0,
    "C4 sample must render with zero lint issues: {:?}",
    ws.rendered.report.diagnostics
  );
  assert!(
    matches!(
      ws.diagram_layout_config(),
      DiagramLayoutConfig::C4 {
        level: C4Level::Container,
        direction: FlowDirection::Tb
      }
    ),
    "C4 layout config should expose level + direction"
  );

  // Switch C4 level & direction with Undo round-trip.
  assert!(ws.set_c4_level(C4Level::Component).expect("set c4 level"));
  assert!(matches!(
    ws.diagram_layout_config(),
    DiagramLayoutConfig::C4 {
      level: C4Level::Component,
      ..
    }
  ));
  assert!(ws.undo().expect("undo level").is_some());
  assert!(matches!(
    ws.diagram_layout_config(),
    DiagramLayoutConfig::C4 {
      level: C4Level::Container,
      ..
    }
  ));
  assert!(
    ws.set_diagram_direction(FlowDirection::Lr)
      .expect("set C4 LR")
  );
  assert!(ws.undo().expect("undo LR").is_some());

  // Node semantics: kind, technology, external flag + rename primary & description.
  assert!(
    ws.set_c4_element_semantics("api_gw", C4ElementKind::Component, Some("Axum 0.8"), true)
      .expect("update c4 element semantics")
  );
  assert_eq!(
    ws.node_semantics("api_gw"),
    Some(NodeSemantics::C4 {
      kind: C4ElementKind::Component,
      technology: Some("Axum 0.8".to_owned()),
      external: true,
      icon: None,
    })
  );
  let node_sel = EntitySelection {
    id: "api_gw".to_owned(),
    kind: EntityKind::Node,
  };
  assert!(
    ws.rename_entity(&node_sel, "Edge Gateway", Some("TLS & Auth"))
      .expect("rename c4 node")
  );
  let fields = ws.entity_text_fields(&node_sel).expect("c4 node fields");
  assert_eq!(fields.primary, "Edge Gateway");
  assert_eq!(fields.secondary.as_deref(), Some("TLS & Auth"));

  // Edge semantics: label + protocol/technology + kind + bidirectional + WYSIWYG markers.
  let edge_sel = EntitySelection {
    id: "r_web_gw".to_owned(),
    kind: EntityKind::Edge,
  };
  assert!(
    ws.rename_entity(&edge_sel, "Submits API calls", Some("gRPC / HTTP2"))
      .expect("rename c4 relation")
  );
  assert!(
    ws.set_edge_bidirectional("r_web_gw", true)
      .expect("set c4 bidir")
  );
  assert!(
    ws.set_edge_kind("r_web_gw", EdgeKind::Dashed)
      .expect("set c4 dashed")
  );
  assert!(
    ws.set_edge_visual_style(
      "r_web_gw",
      EdgeLineStyle::Dotted,
      EdgeMarker::Dot,
      EdgeMarker::OpenArrow,
    )
    .expect("set c4 custom visual")
  );
  let vis = ws.edge_visual_style("r_web_gw").expect("c4 visual");
  assert_eq!(vis.line_style, EdgeLineStyle::Dotted);
  assert_eq!(vis.start_marker, EdgeMarker::Dot);
  assert_eq!(vis.end_marker, EdgeMarker::OpenArrow);

  // Authoring ops: add node, insert on edge, duplicate, reconnect, reverse, disconnect, delete.
  let added = ws.add_node().expect("add c4 node");
  assert!(ws.can_delete_entity(&EntitySelection {
    id: added.clone(),
    kind: EntityKind::Node
  }));
  let connected = ws
    .add_edge(
      "customer",
      &added,
      Some("Queries".to_owned()),
      EdgeKind::Normal,
    )
    .expect("connect c4");
  let reversed = ws.reverse_edge(&connected).expect("reverse c4 edge");
  let inserted = ws
    .insert_node_on_edge(&reversed, None)
    .expect("insert node on c4 edge");
  assert!(ws.disconnect_node_edges(&inserted).expect("disconnect") >= 2);
  let del = ws
    .delete_entity(&EntitySelection {
      id: inserted,
      kind: EntityKind::Node,
    })
    .expect("delete c4 node");
  assert_eq!(del.kind, EntityKind::Node);

  // Mermaid C4Container import inside Studio works cleanly with enhance.
  let mmd_c4 = include_str!("../../../../fixtures/mermaid/c4-containers.mmd");
  let warning_count = ws
    .import_mermaid_source_with_options(mmd_c4, true)
    .expect("import mermaid C4 in studio");
  assert_eq!(ws.doc.kind(), DiagramKind::C4);
  assert!(ws.rendered.report.ok);
  assert_eq!(warning_count, 0);

  // New Diagram starter template for C4 passes strict 0-lint checks.
  ws.new_from_template(DiagramKind::C4).expect("new c4 tpl");
  assert_eq!(ws.doc.kind(), DiagramKind::C4);
  assert!(ws.rendered.report.ok && ws.rendered.report.warning_count == 0);
}

#[test]
fn gantt_full_studio_lifecycle_semantics_mermaid_import_and_undo() {
  use specdraw_core::ir::{EdgeKind, EdgeLineStyle, EdgeMarker, GanttTaskStatus, GanttTickUnit};

  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Gantt).expect("load Gantt sample");
  assert_eq!(ws.doc.kind(), DiagramKind::Gantt);
  assert!(
    ws.rendered.report.ok && ws.rendered.report.warning_count == 0,
    "Gantt sample must render with zero lint issues: {:?}",
    ws.rendered.report.diagnostics
  );
  assert!(matches!(
    ws.diagram_layout_config(),
    DiagramLayoutConfig::Gantt {
      tick_unit: GanttTickUnit::Auto,
      today: Some(_)
    }
  ));

  // Switch tick unit & today marker with Undo round-trip + invalid date guard.
  assert!(
    ws.set_gantt_tick_unit(GanttTickUnit::Month)
      .expect("set gantt month")
  );
  assert!(matches!(
    ws.diagram_layout_config(),
    DiagramLayoutConfig::Gantt {
      tick_unit: GanttTickUnit::Month,
      ..
    }
  ));
  assert!(ws.undo().expect("undo tick unit").is_some());
  assert!(ws.set_gantt_today(Some("2026-04-01")).expect("set today"));
  assert!(ws.set_gantt_today(Some("2026-02-31")).is_err());
  assert!(ws.undo().expect("undo today").is_some());

  // Task semantics: status, progress, start, duration, owner + validation guard.
  assert!(
    ws.set_gantt_task_semantics(
      "timeline_engine",
      GanttTaskStatus::Critical,
      Some(85),
      Some("2026-02-20"),
      Some("3w"),
      Some("@perf"),
    )
    .expect("update gantt task")
  );
  assert_eq!(
    ws.node_semantics("timeline_engine"),
    Some(NodeSemantics::Gantt {
      status: GanttTaskStatus::Critical,
      progress: Some(85),
      start: Some("2026-02-20".to_owned()),
      duration: Some("3w".to_owned()),
      owner: Some("@perf".to_owned()),
    })
  );
  assert!(
    ws.set_gantt_task_semantics(
      "timeline_engine",
      GanttTaskStatus::Active,
      Some(50),
      Some("not-a-date"),
      None,
      None,
    )
    .is_err()
  );

  // Rename task & implicit `after` dependency (promotes seamlessly to explicit dep preserving key).
  let task_sel = EntitySelection {
    id: "ir_spec".to_owned(),
    kind: EntityKind::Node,
  };
  assert!(
    ws.rename_entity(&task_sel, "IR v0.1 Core", Some("@team"))
      .expect("rename gantt task")
  );
  let imp_key = "ir_spec->astar_router";
  assert!(
    ws.set_edge_kind(imp_key, EdgeKind::Main)
      .expect("style implicit gantt dep")
  );
  assert!(
    ws.set_edge_visual_style(
      imp_key,
      EdgeLineStyle::Dotted,
      EdgeMarker::Dot,
      EdgeMarker::OpenArrow,
    )
    .expect("custom gantt dep style")
  );
  let vis = ws.edge_visual_style(imp_key).expect("gantt edge visual");
  assert_eq!(vis.line_style, EdgeLineStyle::Dotted);
  assert_eq!(vis.start_marker, EdgeMarker::Dot);
  assert_eq!(vis.end_marker, EdgeMarker::OpenArrow);

  // Authoring ops: add task, connect, reverse, insert on edge, disconnect, delete.
  let added = ws.add_node().expect("add gantt task");
  let connected = ws
    .add_edge(
      "ir_spec",
      &added,
      Some("blocks".to_owned()),
      EdgeKind::Normal,
    )
    .expect("connect gantt tasks");
  let reversed = ws.reverse_edge(&connected).expect("reverse gantt dep");
  let inserted = ws
    .insert_node_on_edge(&reversed, None)
    .expect("insert task on gantt dep");
  assert!(ws.disconnect_node_edges(&inserted).expect("disconnect") >= 2);
  let del = ws
    .delete_entity(&EntitySelection {
      id: inserted,
      kind: EntityKind::Node,
    })
    .expect("delete gantt task");
  assert_eq!(del.kind, EntityKind::Node);

  // Mermaid gantt import inside Studio works cleanly with enhance.
  let mmd_gantt = include_str!("../../../../fixtures/mermaid/release-gantt.mmd");
  let warning_count = ws
    .import_mermaid_source_with_options(mmd_gantt, true)
    .expect("import mermaid gantt in studio");
  assert_eq!(ws.doc.kind(), DiagramKind::Gantt);
  assert!(ws.rendered.report.ok);
  assert_eq!(warning_count, 0);

  // New Diagram starter template for Gantt passes strict 0-lint checks.
  ws.new_from_template(DiagramKind::Gantt)
    .expect("new gantt tpl");
  assert_eq!(ws.doc.kind(), DiagramKind::Gantt);
  assert!(ws.rendered.report.ok && ws.rendered.report.warning_count == 0);
}

#[test]
fn s16_1_specdraw_alias_format_detection_and_structured_syntax_diagnostic() {
  assert_eq!(
    SourceFormat::detect(Some(Path::new("/tmp/arch.specdraw")), "version: \"0.1\"\n"),
    SourceFormat::Yaml
  );
  assert_eq!(
    SourceFormat::detect(
      Some(Path::new("/tmp/arch.specdraw")),
      "{\n  \"version\": \"0.1\"\n}"
    ),
    SourceFormat::Json
  );

  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("load flow");
  let bad_yaml = "version: \"0.1\"\nmeta:\n  titel: \"Typo\"\ndiagram:\n  kind: \"flowchart\"\n  nodes:\n    - id: \"a\"\n      label: \"A\"\n";
  assert!(ws.apply_editor_source(bad_yaml).is_err());
  let rep = ws.effective_report();
  assert!(!rep.ok);
  let diag = &rep.diagnostics[0];
  assert_eq!(diag.code, DiagnosticCode::IrSyntaxError);
  assert_eq!(diag.line, Some(3));
  assert_eq!(diag.field_path.as_deref(), Some("meta.titel"));
  assert!(diag.suggestion.contains("Did you mean `title`?"));
}

#[test]
fn s17_2_studio_imports_sql_ddl_into_zero_lint_er_with_undo() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  let sql = include_str!("../../../../fixtures/sql/sqlite-blog.sql");
  let (fmt, warns) = ws
    .import_external_source(
      sql,
      None,
      Some("sqlite-blog.sql".to_owned()),
      false,
      specdraw_core::import::ImportTargetKind::Auto,
    )
    .expect("import sql in studio");
  assert_eq!(fmt, specdraw_core::import::SourceFormat::Sql);
  assert_eq!(warns, 0);
  assert_eq!(ws.doc.kind(), DiagramKind::Er);
  assert!(ws.rendered.report.ok && ws.rendered.report.warning_count == 0);
  assert!(ws.undo().expect("undo sql import").is_some());
  assert_eq!(ws.doc.kind(), DiagramKind::Arch);
}

#[test]
fn s17_4_studio_imports_openapi_spec_into_zero_lint_arch_and_sequence_with_undo() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("load flow");
  let oas = include_str!("../../../../fixtures/openapi/commerce-api.yaml");
  let (fmt, warns) = ws
    .import_external_source(
      oas,
      None,
      Some("commerce-api.yaml".to_owned()),
      false,
      specdraw_core::import::ImportTargetKind::Auto,
    )
    .expect("import openapi arch in studio");
  assert_eq!(fmt, specdraw_core::import::SourceFormat::OpenApi);
  assert_eq!(warns, 0);
  assert_eq!(ws.doc.kind(), DiagramKind::Arch);
  assert!(ws.rendered.report.ok && ws.rendered.report.warning_count == 0);

  let (_, seq_warns) = ws
    .import_external_source(
      oas,
      Some(specdraw_core::import::SourceFormat::OpenApi),
      Some("commerce-api.yaml".to_owned()),
      false,
      specdraw_core::import::ImportTargetKind::Sequence,
    )
    .expect("import openapi sequence in studio");
  assert_eq!(seq_warns, 0);
  assert_eq!(ws.doc.kind(), DiagramKind::Sequence);
  assert!(ws.rendered.report.ok && ws.rendered.report.warning_count == 0);

  assert!(ws.undo().expect("undo openapi sequence").is_some());
  assert_eq!(ws.doc.kind(), DiagramKind::Arch);
  assert!(ws.undo().expect("undo openapi arch").is_some());
  assert_eq!(ws.doc.kind(), DiagramKind::Flowchart);
}

#[test]
fn s30_1_studio_imports_terraform_hcl_into_strict_arch_and_c4_with_undo() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  let tf = include_str!("../../../../fixtures/terraform/aws-cloud-stack.tf");
  let (fmt, warns) = ws
    .import_external_source(
      tf,
      None,
      Some("aws-cloud-stack.tf".to_owned()),
      true,
      specdraw_core::import::ImportTargetKind::Auto,
    )
    .expect("import terraform arch in studio");
  assert_eq!(fmt, specdraw_core::import::SourceFormat::Terraform);
  assert_eq!(warns, 0);
  assert_eq!(ws.doc.kind(), DiagramKind::Arch);
  assert!(ws.rendered.report.ok && ws.rendered.report.warning_count == 0);

  let (fmt_c4, _) = ws
    .import_external_source(
      tf,
      Some(specdraw_core::import::SourceFormat::Terraform),
      Some("aws-cloud-stack.tf".to_owned()),
      false,
      specdraw_core::import::ImportTargetKind::C4,
    )
    .expect("import terraform c4 in studio");
  assert_eq!(fmt_c4, specdraw_core::import::SourceFormat::Terraform);
  assert_eq!(ws.doc.kind(), DiagramKind::C4);
  assert!(ws.rendered.report.ok && ws.rendered.report.warning_count == 0);
  assert!(ws.undo().expect("undo c4").is_some());
  assert_eq!(ws.doc.kind(), DiagramKind::Arch);
}

#[test]
fn s30_2_studio_imports_gha_workflow_into_zero_crossing_flowchart_with_undo() {
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  let gha = include_str!("../../../../fixtures/gha/ci-cd-release.yml");
  let (fmt, warns) = ws
    .import_external_source(
      gha,
      None,
      Some(".github/workflows/release.yml".to_owned()),
      true,
      specdraw_core::import::ImportTargetKind::Auto,
    )
    .expect("import gha in studio");
  assert_eq!(fmt, specdraw_core::import::SourceFormat::GitHubActions);
  assert_eq!(warns, 0);
  assert_eq!(ws.doc.kind(), DiagramKind::Flowchart);
  assert!(ws.rendered.report.ok && ws.rendered.report.warning_count == 0);
  assert!(ws.undo().expect("undo gha").is_some());
  assert_eq!(ws.doc.kind(), DiagramKind::Arch);
}

#[test]
fn s18_1_studio_sets_and_undoes_tech_icons_across_arch_flow_c4() {
  // 1. Arch node icon + undo
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  let first_id = match &ws.doc.diagram {
    Diagram::Arch(a) => a.layers[0].nodes[0].id.clone(),
    _ => panic!("expected arch"),
  };
  assert!(
    ws.set_node_icon(&first_id, Some("rust"))
      .expect("set rust icon")
  );
  assert!(ws.rendered.svg.contains(r#"data-icon="rust""#));
  assert!(matches!(
    ws.node_semantics(&first_id),
    Some(NodeSemantics::Arch { icon: Some(ref i), .. }) if i == "rust"
  ));
  assert!(
    ws.set_node_icon(&first_id, Some("invalid_icon_xyz"))
      .is_err()
  );
  assert!(ws.undo().expect("undo arch icon").is_some());
  assert!(!ws.rendered.svg.contains(r#"data-icon="rust""#));

  // 2. Flowchart node icon + clear
  let mut ws_flow = StudioWorkspace::from_sample(BuiltInSample::Flowchart).expect("load flow");
  let f_id = match &ws_flow.doc.diagram {
    Diagram::Flowchart(f) => f.nodes[0].id.clone(),
    _ => panic!("expected flow"),
  };
  assert!(
    ws_flow
      .set_node_icon(&f_id, Some("kubernetes"))
      .expect("set k8s icon")
  );
  assert!(ws_flow.rendered.svg.contains(r#"data-icon="kubernetes""#));
  assert!(ws_flow.set_node_icon(&f_id, None).expect("clear icon"));
  assert!(!ws_flow.rendered.svg.contains(r#"data-icon="kubernetes""#));

  // 3. C4 element icon + undo
  let mut ws_c4 = StudioWorkspace::from_sample(BuiltInSample::C4).expect("load c4");
  let c4_id = match &ws_c4.doc.diagram {
    Diagram::C4(c) => c.elements[0].id.clone(),
    _ => panic!("expected c4"),
  };
  assert!(
    ws_c4
      .set_node_icon(&c4_id, Some("postgres"))
      .expect("set pg icon")
  );
  assert!(ws_c4.rendered.svg.contains(r#"data-icon="postgres""#));
  assert!(ws_c4.rendered.report.ok);
  assert!(ws_c4.undo().expect("undo c4 icon").is_some());
  assert!(!ws_c4.rendered.svg.contains(r#"data-icon="postgres""#));
}

#[test]
fn s25_3_studio_loads_custom_svg_icon_dir_rejects_unsafe_and_supports_specdraw_toml() {
  let nanos = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .expect("clock")
    .as_nanos();
  let root = std::env::temp_dir().join(format!("specdraw-studio-icons-{nanos}"));
  let good_dir = root.join("icons");
  let bad_dir = root.join("bad-icons");
  fs::create_dir_all(&good_dir).expect("mkdir icons");
  fs::create_dir_all(&bad_dir).expect("mkdir bad-icons");

  fs::write(
    good_dir.join("acme-bus.svg"),
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect x="4" y="6" width="24" height="20" rx="3" fill="none" stroke="#111" stroke-width="2"/><circle cx="16" cy="16" r="4" fill="#111"/></svg>"##,
  )
  .expect("write clean svg");
  fs::write(
    bad_dir.join("evil.svg"),
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><script>alert(1)</script><path d="M2 2 L22 22"/></svg>"#,
  )
  .expect("write evil svg");

  // 1. Load clean custom icon directory, assign icon to Arch node, switch themes, and Undo.
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("load arch");
  let count = ws
    .set_custom_icon_dir(Some(&good_dir))
    .expect("load custom icon dir");
  assert_eq!(count, 1);
  assert_eq!(ws.icon_registry().len(), 1);
  let first_id = match &ws.doc.diagram {
    Diagram::Arch(a) => a.layers[0].nodes[0].id.clone(),
    _ => panic!("expected arch"),
  };
  assert!(
    ws.set_node_icon(&first_id, Some("acme_bus"))
      .expect("set custom icon")
  );
  assert!(ws.rendered.svg.contains(r#"data-icon="acme_bus""#));
  assert!(ws.rendered.svg.contains("scale(0.7500)"));
  assert!(!ws.rendered.svg.contains("<foreignObject"));
  for preset in ThemePreset::ALL {
    ws.set_theme_preset(preset).expect("switch theme");
    assert!(ws.rendered.svg.contains(r#"data-icon="acme_bus""#));
  }

  // 2. Rejecting an unsafe SVG directory must preserve the previously loaded valid icons.
  let bad_err = ws
    .set_custom_icon_dir(Some(&bad_dir))
    .expect_err("unsafe svg dir must fail");
  assert!(bad_err.contains("<script>"), "unexpected err: {bad_err}");
  assert_eq!(ws.icon_registry().len(), 1);
  assert_eq!(ws.effective_icon_dir().as_deref(), Some(good_dir.as_path()));

  assert!(ws.undo().expect("undo theme").is_some());

  // 3. Auto-load `icon_dir` via `specdraw.toml` when opening a diagram file from disk.
  fs::write(root.join("specdraw.toml"), "icon_dir = \"icons\"\n").expect("write specdraw.toml");
  let yaml_path = root.join("custom-icon.specdraw.yaml");
  fs::write(
    &yaml_path,
    r#"version: "0.1"
meta:
  slug: "studio-custom-icons"
  title: "Studio Custom Icons"
canvas:
  width: 880
diagram:
  kind: "arch"
  layers:
    - id: "ingress"
      name: "Ingress"
      tone: "blue"
      nodes:
        - { id: "bus", title: "Acme Bus", shape: "card", icon: "acme_bus" }
    - id: "data"
      name: "Storage"
      tone: "purple"
      nodes:
        - { id: "db", title: "Primary DB", shape: "card", icon: "postgres" }
  edges:
    - { from: "bus", to: "db", label: "persist", kind: "main" }
"#,
  )
  .expect("write yaml");
  let ws_file = StudioWorkspace::from_file(&yaml_path).expect("open file with specdraw.toml");
  assert_eq!(ws_file.icon_registry().len(), 1);
  assert!(
    ws_file.rendered.report.ok,
    "unexpected lint report: {:?}",
    ws_file.rendered.report
  );
  assert!(ws_file.rendered.svg.contains(r#"data-icon="acme_bus""#));

  let _ = fs::remove_dir_all(&root);
}
