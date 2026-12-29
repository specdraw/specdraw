use super::*;
use specdraw_core::ir::{ClassRelationKind, DiagramKind, EdgeLineStyle, EdgeMarker};

use crate::preferences::{CodeFontPreset, StudioPreferences, UiAppearance};
use crate::state::{BuiltInSample, EntitySelection, StudioWorkspace};
use crate::ui::STUDIO_CSS;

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
    render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::C4,
      initial_selected: Some(EntitySelection {
        id: "api_gw".to_owned(),
        kind: EntityKind::Node,
      }),
      ..StudioLaunchConfig::default()
    }),
    render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::C4,
      initial_selected: Some(EntitySelection {
        id: "r_web_gw".to_owned(),
        kind: EntityKind::Edge,
      }),
      ..StudioLaunchConfig::default()
    }),
    render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Gantt,
      initial_selected: Some(EntitySelection {
        id: "timeline_engine".to_owned(),
        kind: EntityKind::Node,
      }),
      ..StudioLaunchConfig::default()
    }),
    render_with_config(StudioLaunchConfig {
      initial_sample: BuiltInSample::Gantt,
      initial_selected: Some(EntitySelection {
        id: "d_crit_beta".to_owned(),
        kind: EntityKind::Edge,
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
      initial_about_open: true,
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
        if tok.starts_with("data-[orientation=vertical]:") || tok.starts_with("[[") {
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
      if matches!(ch, ':' | '/' | '[' | ']' | '(' | ')' | '.' | '=') {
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
    !css.contains(r#"[role="menuitem"][aria-haspopup="menu"]"#),
    "obsolete ::after mask submenu chevron fallback must be removed after upgrading to dioxus-shadcn 0.11.0"
  );
  assert!(
    css.contains(".ms-auto { margin-inline-start: auto; }")
      && css.contains(".size-4 { width: 1rem; height: 1rem; }")
      && css.contains(".shrink-0 { flex-shrink: 0; }")
      && css.contains(".rtl\\:rotate-180:dir(rtl) { rotate: 180deg; }")
      && css.contains(
        r#".max-h-\[calc\(100dvh-16px\)\] { max-height: calc(100vh - 16px); max-height: calc(100dvh - 16px); }"#
      ),
    "studio.css must back dioxus-shadcn 0.11.0 inline SVG submenu chevron and viewport-clamped menu height utilities"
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
    outline_tree_html.contains("specdraw + MCP") && !outline_tree_html.contains("`specdraw` + MCP"),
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
    "assets/brand/specdraw-avatar.svg",
    "assets/brand/specdraw-mark-mono.svg",
    "assets/brand/specdraw-logo-light.svg",
    "assets/brand/specdraw-logo-dark.svg",
    "assets/brand/specdraw-og.svg",
    "assets/brand/specdraw-x-header.svg",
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
  let alert_slice = &alert_html[alert_pos..(alert_pos + 1800).min(alert_html.len())];
  assert!(
    alert_slice.contains(r#"data-testid="studio-unsaved-cancel""#),
    "AlertDialogCancel must forward data-testid via dioxus-shadcn 0.11.0 (FB-diagram-006), got: {alert_slice}"
  );
  assert!(
    alert_slice.contains(r#"data-testid="studio-unsaved-discard""#),
    "Destructive AlertDialogAction must forward data-testid via dioxus-shadcn 0.11.0 (FB-diagram-006), got: {alert_slice}"
  );
  assert!(
    alert_slice.contains(r#"data-testid="studio-unsaved-save""#),
    "Primary AlertDialogAction must forward data-testid via dioxus-shadcn 0.11.0 (FB-diagram-006), got: {alert_slice}"
  );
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
  let app_src = include_str!("app.rs");
  assert!(app_src.contains("ctx.handle_global_keydown(event)"));
  let actions_src = include_str!("ui/actions/events.rs");
  assert!(actions_src.contains(r#"ch.eq_ignore_ascii_case("r")"#));
  assert!(actions_src.contains("do_reload_from_disk()"));
  assert!(actions_src.contains(r#"ch == "[""#));
  assert!(actions_src.contains(r#"ch == "]""#));
  assert!(actions_src.contains(r#"ch == "\\""#));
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
  assert!(
    !html.contains("after:[mask:"),
    "MenubarSubTrigger must not emit Tailwind arbitrary after:[mask:...] class in dioxus-shadcn 0.11.0 (FB-diagram-007)"
  );
  let open_recent_pos = html.find("Open Recent").expect("Open Recent trigger");
  let open_recent_slice = &html[open_recent_pos..(open_recent_pos + 450).min(html.len())];
  assert!(
    open_recent_slice.contains("<svg")
      && open_recent_slice.contains("ms-auto size-4 shrink-0 rtl:rotate-180")
      && open_recent_slice.contains(r#"aria-hidden="true""#)
      && open_recent_slice.contains("M6 3.5l4.5 4.5-4.5 4.5"),
    "MenubarSubTrigger must render inline SVG chevron via dioxus-shadcn 0.11.0 (FB-diagram-007), got: {open_recent_slice}"
  );
  let ctx_menu_src = include_str!("ui/context_menu.rs");
  assert!(
    !ctx_menu_src.contains("ctx_opened_at"),
    "Legacy 180ms context-menu close-race workaround must stay removed after FB-diagram-008 landed in dioxus-shadcn 0.11.0"
  );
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
  let shell_tag = &font_html[shell_idx.saturating_sub(240)..(shell_idx + 240).min(font_html.len())];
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
    "导入外部源码",
    "新建图表",
    "9 套零告警起步模板",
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

#[test]
fn ssr_short_circuits_closed_dialogs_and_inactive_sidebar_tabs_until_opened() {
  // Default launch: Command Palette closed, Mermaid Dialog closed, Left tab = Outline.
  let closed_html = render_with_config(StudioLaunchConfig::default());
  // Outer dialog shells remain mounted outside workbench/transform, but heavy inner lists/highlights skip work.
  assert!(closed_html.contains(r#"data-studio-command-dialog="true""#));
  assert!(closed_html.contains(r#"data-studio-mermaid-dialog="true""#));
  assert!(
    !closed_html.contains(r#"data-testid="cmd-action-"#),
    "closed Command Palette must short-circuit command catalog & fuzzy ranking"
  );
  assert!(
    closed_html.contains(r#"<code data-testid="studio-mermaid-highlight"></code>"#),
    "closed Mermaid dialog must short-circuit highlight_mermaid_html"
  );
  assert!(
    !closed_html.contains(r#"class="hl-key""#),
    "inactive IR Source tab must short-circuit highlight_ir_html while Outline tab is active"
  );

  // Opening Command Palette, Mermaid Dialog, and IR Source tab populates every memoized view.
  let open_html = render_with_config(StudioLaunchConfig {
    initial_left_tab: Some("source".to_owned()),
    initial_command_open: true,
    initial_mermaid_open: true,
    ..StudioLaunchConfig::default()
  });
  assert!(open_html.contains(r#"data-testid="cmd-action-"#));
  assert!(
    !open_html.contains(r#"<code data-testid="studio-mermaid-highlight"></code>"#),
    "open Mermaid dialog must populate syntax-highlighted Mermaid HTML"
  );
  assert!(
    open_html.contains(r#"class="hl-key""#),
    "active IR Source tab must populate syntax-highlighted YAML HTML"
  );
}

#[test]
fn ssr_renders_non_blocking_export_progress_state_in_export_tab_and_statusbar() {
  let html = render_with_config(StudioLaunchConfig {
    initial_right_tab: Some("export".to_owned()),
    initial_export_in_progress: Some("Exporting bundle…".to_owned()),
    ..StudioLaunchConfig::default()
  });
  assert!(
    html.contains(r#"data-testid="studio-export-progress""#) && html.contains("Exporting bundle…"),
    "Export tab must display active background export banner"
  );
  assert!(
    html.contains(r#"data-testid="studio-status-exporting""#),
    "Status bar must display live background export indicator even when Export tab is closed"
  );
  assert!(
    html.contains("Exporting in Background…"),
    "Bundle export button must switch to busy label while exporting"
  );
}

#[test]
fn ssr_renders_c4_bilingual_inspectors_mermaid_preset_and_css_utilities() {
  use crate::preferences::{LocalePreference, StudioPreferences};

  let c4_node_en = render_with_config(StudioLaunchConfig {
    initial_sample: BuiltInSample::C4,
    initial_selected: Some(EntitySelection {
      id: "api_gw".to_owned(),
      kind: EntityKind::Node,
    }),
    initial_mermaid_open: true,
    ..StudioLaunchConfig::default()
  });
  assert!(
    c4_node_en.contains(r#"data-diagram-kind="c4""#)
      && c4_node_en.contains(r#"data-testid="doc-c4-level""#)
      && c4_node_en.contains(r#"data-testid="doc-c4-level-container""#)
      && c4_node_en.contains(r#"data-testid="node-c4-kind""#)
      && c4_node_en.contains(r#"data-testid="node-c4-tech""#)
      && c4_node_en.contains(r#"data-testid="node-c4-external""#)
      && c4_node_en.contains(r#"data-testid="mermaid-preset-c4""#),
    "C4 English SSR must render C4 level, element kind, technology, external switch, and C4 Mermaid preset"
  );

  let c4_edge_zh = render_with_config(StudioLaunchConfig {
    initial_sample: BuiltInSample::C4,
    initial_selected: Some(EntitySelection {
      id: "r_web_gw".to_owned(),
      kind: EntityKind::Edge,
    }),
    initial_editor_prefs: Some(StudioPreferences {
      locale: LocalePreference::ZhCn,
      ..StudioPreferences::default()
    }),
    ..StudioLaunchConfig::default()
  });
  assert!(
    c4_edge_zh.contains("C4 架构")
      && c4_edge_zh.contains("C4 抽象层级")
      && c4_edge_zh.contains("协议 / 技术栈")
      && c4_edge_zh.contains("双向箭头")
      && c4_edge_zh.contains(r#"data-testid="edge-bidirectional-switch""#),
    "C4 zh-CN SSR must localize C4 badge, level selector, protocol field, and edge controls"
  );
}

#[test]
fn ssr_renders_gantt_bilingual_inspectors_mermaid_preset_and_css_utilities() {
  use crate::preferences::{LocalePreference, StudioPreferences};

  let gantt_node_en = render_with_config(StudioLaunchConfig {
    initial_sample: BuiltInSample::Gantt,
    initial_selected: Some(EntitySelection {
      id: "timeline_engine".to_owned(),
      kind: EntityKind::Node,
    }),
    initial_mermaid_open: true,
    ..StudioLaunchConfig::default()
  });
  assert!(
    gantt_node_en.contains(r#"data-diagram-kind="gantt""#)
      && gantt_node_en.contains(r#"data-testid="doc-gantt-tick-unit""#)
      && gantt_node_en.contains(r#"data-testid="doc-gantt-today""#)
      && gantt_node_en.contains(r#"data-testid="node-gantt-status""#)
      && gantt_node_en.contains(r#"data-testid="node-gantt-progress""#)
      && gantt_node_en.contains(r#"data-testid="node-gantt-start""#)
      && gantt_node_en.contains(r#"data-testid="node-gantt-duration""#)
      && gantt_node_en.contains(r#"data-testid="mermaid-preset-gantt""#),
    "Gantt English SSR must render time axis, today baseline, task status/progress/dates, and Gantt Mermaid preset"
  );

  let gantt_edge_zh = render_with_config(StudioLaunchConfig {
    initial_sample: BuiltInSample::Gantt,
    initial_selected: Some(EntitySelection {
      id: "d_crit_beta".to_owned(),
      kind: EntityKind::Edge,
    }),
    initial_editor_prefs: Some(StudioPreferences {
      locale: LocalePreference::ZhCn,
      ..StudioPreferences::default()
    }),
    ..StudioLaunchConfig::default()
  });
  assert!(
    gantt_edge_zh.contains("甘特图")
      && gantt_edge_zh.contains("时间刻度")
      && gantt_edge_zh.contains("今日基线")
      && gantt_edge_zh.contains("依赖说明")
      && gantt_edge_zh.contains(r#"data-testid="edge-kind-main""#),
    "Gantt zh-CN SSR must localize Gantt badge, tick unit, today baseline, and dependency inspector"
  );
}

#[test]
fn ssr_renders_multi_source_import_dialog_with_code_presets_and_targets() {
  use crate::preferences::{LocalePreference, StudioPreferences};

  let en_html = render_with_config(StudioLaunchConfig {
    initial_mermaid_open: true,
    ..StudioLaunchConfig::default()
  });
  for token in [
    r#"data-testid="studio-mermaid-dialog""#,
    r#"data-testid="import-preset-sql""#,
    r#"data-testid="import-preset-prisma""#,
    r#"data-testid="import-preset-compose""#,
    r#"data-testid="import-preset-cargo""#,
    r#"data-testid="import-preset-openapi""#,
    r#"data-testid="import-target-auto""#,
    r#"data-testid="import-target-arch""#,
    r#"data-testid="import-target-c4""#,
    r#"data-testid="import-target-sequence""#,
    "Import Diagram Source",
  ] {
    assert!(
      en_html.contains(token),
      "English multi-source import dialog SSR missing `{token}`"
    );
  }

  let zh_html = render_with_config(StudioLaunchConfig {
    initial_mermaid_open: true,
    initial_editor_prefs: Some(StudioPreferences {
      locale: LocalePreference::ZhCn,
      ..StudioPreferences::default()
    }),
    ..StudioLaunchConfig::default()
  });
  assert!(
    zh_html.contains("导入外部源码") && zh_html.contains("目标:"),
    "zh-CN multi-source import dialog SSR must localize title and target label"
  );
}

#[test]
fn ssr_renders_about_dialog_with_version_and_mit_license_in_en_and_zh() {
  use crate::preferences::{LocalePreference, StudioPreferences};
  use crate::state::{StudioWorkspace, rank_command_actions};

  let en_html = render_with_config(StudioLaunchConfig {
    initial_about_open: true,
    ..StudioLaunchConfig::default()
  });
  let ver = format!("v{}", env!("CARGO_PKG_VERSION"));
  for token in [
    r#"data-testid="studio-about-dialog""#,
    r#"data-testid="studio-about-version""#,
    r#"data-testid="studio-about-license""#,
    r#"data-testid="menu-open-about""#,
    r#"data-testid="btn-copy-github-url""#,
    r#"data-testid="btn-copy-playground-url""#,
    ver.as_str(),
    "IR v1.0",
    "MIT License",
    "SIL Open Font License 1.1",
    "Maple Mono CN",
    "https://github.com/specdraw/specdraw",
    "https://specdraw.dev/playground/",
  ] {
    assert!(
      en_html.contains(token),
      "English About dialog SSR missing `{token}`"
    );
  }

  let zh_html = render_with_config(StudioLaunchConfig {
    initial_about_open: true,
    initial_editor_prefs: Some(StudioPreferences {
      locale: LocalePreference::ZhCn,
      ..StudioPreferences::default()
    }),
    ..StudioLaunchConfig::default()
  });
  for token in [
    "关于 SpecDraw",
    "开源许可协议",
    "MIT License",
    "SIL OFL 1.1",
    "THIRD_PARTY_NOTICES.md",
    "拷贝仓库地址",
    "拷贝 Playground",
  ] {
    assert!(
      zh_html.contains(token),
      "zh-CN About dialog SSR missing `{token}`"
    );
  }

  // Command palette fuzzy search must surface `cmd:about` in both EN and ZH.
  let ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("arch sample");
  let en_hits = rank_command_actions(
    ws.build_command_actions_for_locale(crate::i18n::UiLocale::En),
    "mit",
    10,
  );
  assert!(
    en_hits.iter().any(|a| a.id == "cmd:about"),
    "EN command palette query 'mit' must match cmd:about"
  );
  let zh_hits = rank_command_actions(
    ws.build_command_actions_for_locale(crate::i18n::UiLocale::ZhCn),
    "协议",
    10,
  );
  assert!(
    zh_hits.iter().any(|a| a.id == "cmd:about"),
    "ZH command palette query '协议' must match cmd:about"
  );
}

#[test]
fn s22_7_lint_auto_fix_heals_diagnostics_with_single_atomic_undo_and_bilingual_ssr() {
  use crate::preferences::{LocalePreference, StudioPreferences};
  use crate::state::{StudioWorkspace, rank_command_actions};

  // Document containing all 3 safe auto-fixable issues: orphan override, exact duplicate edge,
  // and wide horizontal aspect ratio (`lr` with 5 chained nodes).
  let broken_yaml = r#"
version: "0.1"
meta:
  slug: "autofix-demo"
  title: "Auto-Fix Demo"
diagram:
  kind: "flowchart"
  direction: "lr"
  nodes:
    - { id: "a", label: "Step A" }
    - { id: "b", label: "Step B" }
    - { id: "c", label: "Step C" }
    - { id: "d", label: "Step D" }
    - { id: "e", label: "Step E" }
  edges:
    - { from: "a", to: "b", label: "go" }
    - { from: "a", to: "b", label: "go" }
    - { from: "b", to: "c" }
    - { from: "c", to: "d" }
    - { from: "d", to: "e" }
overrides:
  nodes:
    ghost_node:
      dx: 16
"#;

  // 1. State-level single-step atomic Undo verification.
  let mut ws = StudioWorkspace::from_source_str(broken_yaml, None).expect("parse broken yaml");
  let before_doc = ws.doc.clone();
  let before_warnings = ws.effective_report().warning_count;
  assert!(before_warnings >= 2, "expected multiple fixable warnings");

  let applied = ws.auto_fix_document().expect("auto_fix_document");
  assert!(
    applied.len() >= 2,
    "expected >= 2 applied fixes, got {applied:?}"
  );
  assert!(ws.dirty);
  assert_eq!(ws.history.undo_len(), 1);
  assert!(
    ws.effective_report().warning_count < before_warnings,
    "auto-fix must strictly reduce warnings"
  );
  assert!(
    !ws.doc.overrides.nodes.contains_key("ghost_node"),
    "orphan override must be pruned"
  );

  // Re-running Auto-Fix on the healed document is a clean no-op (no duplicate undo entry).
  let second = ws.auto_fix_document().expect("idempotent second auto_fix");
  assert!(second.is_empty());
  assert_eq!(ws.history.undo_len(), 1);

  // Single ⌘Z Undo restores the exact pre-fix document atomically.
  assert!(ws.undo().expect("undo auto-fix").is_some());
  assert_eq!(ws.doc, before_doc);

  // 2. Bilingual SSR verification of Lint panel Auto-Fix button + Command Palette entry.
  let en_html = render_with_config(StudioLaunchConfig {
    initial_source: Some(broken_yaml.to_owned()),
    initial_right_tab: Some("lint".to_owned()),
    ..StudioLaunchConfig::default()
  });
  assert!(
    en_html.contains(r#"data-testid="btn-lint-auto-fix""#)
      && en_html.contains("Auto-Fix Safe Issues"),
    "English Lint panel SSR must show Auto-Fix button"
  );

  let zh_html = render_with_config(StudioLaunchConfig {
    initial_source: Some(broken_yaml.to_owned()),
    initial_right_tab: Some("lint".to_owned()),
    initial_editor_prefs: Some(StudioPreferences {
      locale: LocalePreference::ZhCn,
      ..StudioPreferences::default()
    }),
    ..StudioLaunchConfig::default()
  });
  assert!(
    zh_html.contains(r#"data-testid="btn-lint-auto-fix""#) && zh_html.contains("一键自动修复"),
    "zh-CN Lint panel SSR must localize Auto-Fix button"
  );

  let hits = rank_command_actions(
    ws.build_command_actions_for_locale(crate::i18n::UiLocale::En),
    "auto-fix",
    10,
  );
  assert!(hits.iter().any(|a| a.id == "cmd:auto-fix"));
}

#[test]
fn s23_3_studio_visual_diff_mode_renders_three_tone_svg_and_bilingual_ssr() {
  use crate::preferences::{LocalePreference, StudioPreferences};
  use crate::state::{BuiltInSample, DiffBaseSource, StudioWorkspace, rank_command_actions};

  let base_yaml = r#"version: "0.1"
meta:
  slug: "diff-ssr"
  title: "Diff SSR"
diagram:
  kind: "flowchart"
  nodes:
    - { id: "start", label: "Start", shape: "start" }
    - { id: "legacy", label: "Legacy Gate", shape: "process" }
    - { id: "done", label: "Done", shape: "end" }
  edges:
    - { from: "start", to: "legacy", kind: "main" }
    - { from: "legacy", to: "done", kind: "main" }
"#;
  let target_yaml = r#"version: "0.1"
meta:
  slug: "diff-ssr"
  title: "Diff SSR v2"
diagram:
  kind: "flowchart"
  nodes:
    - { id: "start", label: "Start", shape: "start" }
    - { id: "ai_gate", label: "AI Gate", shape: "process" }
    - { id: "done", label: "Done", shape: "end" }
  edges:
    - { from: "start", to: "ai_gate", kind: "main" }
    - { from: "ai_gate", to: "done", kind: "main" }
"#;

  // 1. English SSR renders read-only diff banner, 3-tone SVG overlay, breaking badge, and change cards.
  let en_html = render_with_config(StudioLaunchConfig {
    initial_source: Some(target_yaml.to_owned()),
    initial_diff_base: Some((
      DiffBaseSource::GitHead,
      "HEAD:flow.specdraw.yaml".to_owned(),
      base_yaml.to_owned(),
    )),
    ..StudioLaunchConfig::default()
  });
  for token in [
    r#"data-testid="studio-diff-banner""#,
    r#"data-testid="studio-diff-panel""#,
    r#"data-testid="studio-diff-item""#,
    r#"data-studio-readonly="true""#,
    "Visual Diff (Read-Only)",
    "HEAD:flow.specdraw.yaml",
    "specdraw-diff-overlay",
    "BREAKING",
    "ai_gate",
    "legacy",
  ] {
    assert!(
      en_html.contains(token),
      "English Visual Diff SSR missing `{token}`"
    );
  }
  assert!(
    !en_html.contains("<foreignObject"),
    "Studio Visual Diff SVG must never emit <foreignObject>"
  );

  // 2. zh-CN SSR localizes Diff banner, navigator panel, and Exit button cleanly.
  let zh_html = render_with_config(StudioLaunchConfig {
    initial_source: Some(target_yaml.to_owned()),
    initial_diff_base: Some((
      DiffBaseSource::Disk,
      "Disk: flow.specdraw.yaml".to_owned(),
      base_yaml.to_owned(),
    )),
    initial_editor_prefs: Some(StudioPreferences {
      locale: LocalePreference::ZhCn,
      ..StudioPreferences::default()
    }),
    ..StudioLaunchConfig::default()
  });
  for token in [
    "可视化架构对比（只读）",
    "退出对比",
    "对比磁盘文件",
    "对比 Git HEAD",
    "语义变更列表",
    "破坏性变更",
    "定位",
  ] {
    assert!(
      zh_html.contains(token),
      "zh-CN Visual Diff SSR missing `{token}`"
    );
  }

  // 3. Command palette fuzzy search surfaces Disk and Git HEAD diff actions in EN & ZH.
  let ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("arch sample");
  let en_hits = rank_command_actions(
    ws.build_command_actions_for_locale(crate::i18n::UiLocale::En),
    "git head",
    10,
  );
  assert!(
    en_hits.iter().any(|a| a.id == "cmd:diff-git-head"),
    "EN command palette must match cmd:diff-git-head"
  );
  let zh_hits = rank_command_actions(
    ws.build_command_actions_for_locale(crate::i18n::UiLocale::ZhCn),
    "对比",
    10,
  );
  assert!(
    zh_hits.iter().any(|a| a.id == "cmd:diff-disk")
      && zh_hits.iter().any(|a| a.id == "cmd:diff-git-head"),
    "ZH command palette must match cmd:diff-disk and cmd:diff-git-head"
  );
}

#[test]
fn s25_3_ssr_renders_custom_icon_dir_settings_and_picker_options_in_en_and_zh() {
  let nanos = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .expect("clock")
    .as_nanos();
  let icon_dir = std::env::temp_dir().join(format!("specdraw-studio-ssr-icons-{nanos}"));
  std::fs::create_dir_all(&icon_dir).expect("mkdir icon_dir");
  std::fs::write(
    icon_dir.join("acme-bus.svg"),
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 6 H20 V18 H4 Z" fill="none" stroke="#111"/></svg>"##,
  )
  .expect("write svg");

  let arch_ws = StudioWorkspace::from_sample(BuiltInSample::Arch).expect("arch");
  let first_node = match &arch_ws.doc.diagram {
    specdraw_core::ir::Diagram::Arch(a) => a.layers[0].nodes[0].id.clone(),
    _ => panic!("expected arch"),
  };

  let en_html = render_with_config(StudioLaunchConfig {
    initial_sample: BuiltInSample::Arch,
    initial_selected: Some(EntitySelection {
      id: first_node.clone(),
      kind: EntityKind::Node,
    }),
    initial_settings_open: true,
    initial_editor_prefs: Some(StudioPreferences {
      locale: LocalePreference::En,
      custom_icon_dir: icon_dir.to_string_lossy().into_owned(),
      ..StudioPreferences::default()
    }),
    ..StudioLaunchConfig::default()
  });
  for token in [
    r#"data-testid="input-settings-icon-dir""#,
    r#"data-testid="btn-settings-apply-icon-dir""#,
    r#"data-testid="btn-settings-clear-icon-dir""#,
    "Custom SVG Icon Directory",
    "[Custom] Acme Bus (acme_bus)",
  ] {
    assert!(
      en_html.contains(token),
      "EN SSR missing custom icon token `{token}`"
    );
  }

  let zh_html = render_with_config(StudioLaunchConfig {
    initial_sample: BuiltInSample::Arch,
    initial_selected: Some(EntitySelection {
      id: first_node,
      kind: EntityKind::Node,
    }),
    initial_settings_open: true,
    initial_editor_prefs: Some(StudioPreferences {
      locale: LocalePreference::ZhCn,
      custom_icon_dir: icon_dir.to_string_lossy().into_owned(),
      ..StudioPreferences::default()
    }),
    ..StudioLaunchConfig::default()
  });
  for token in ["自定义 SVG 图标目录", "[自定义] Acme Bus (acme_bus)"] {
    assert!(
      zh_html.contains(token),
      "ZH SSR missing custom icon token `{token}`"
    );
  }

  let _ = std::fs::remove_dir_all(&icon_dir);
}

#[test]
fn ssr_cold_launch_open_queue_loads_specdraw_file_and_auto_imports_mermaid() {
  use crate::open_queue::OpenFileQueue;

  let dir = tempfile::tempdir().expect("tempdir");
  let specdraw_path = dir.path().join("checkout-flow.specdraw");
  std::fs::write(&specdraw_path, BuiltInSample::Sequence.source()).expect("write .specdraw");

  // 1. Cold-launch OS file-open event queued before mount renders the `.specdraw`
  //    file immediately on the first frame (not the default Arch sample).
  #[component]
  fn QueueRoot(queue: OpenFileQueue) -> Element {
    use_context_provider(move || queue.clone());
    rsx! {
      StudioApp { config: StudioLaunchConfig::default() }
    }
  }

  let queue = OpenFileQueue::new();
  queue.push_path(specdraw_path.clone());
  let mut dom = VirtualDom::new_with_props(
    QueueRoot,
    QueueRootProps {
      queue: queue.clone(),
    },
  );
  dom.rebuild_in_place();
  let opened_html = dioxus_ssr::render(&dom);

  assert!(
    opened_html.contains("checkout-flow.specdraw"),
    "cold-launch OpenFileQueue should display opened .specdraw filename"
  );
  assert!(
    opened_html.contains("Sequence"),
    "cold-launch OpenFileQueue should render Sequence diagram from .specdraw file"
  );
  assert_eq!(
    queue.try_pop(),
    None,
    "cold-launch path should be drained from queue on mount"
  );

  // 2. Cold-launch external Mermaid file via `initial_file` auto-imports cleanly
  //    without attaching the `.mmd` path as a writable IR file.
  let mmd_path = dir.path().join("order-pipe.mmd");
  std::fs::write(
    &mmd_path,
    "flowchart LR\n  start([Start]) --> worker[Order Worker]\n  worker --> done([Done])\n",
  )
  .expect("write .mmd");

  let mmd_html = render_with_config(StudioLaunchConfig {
    initial_file: Some(mmd_path),
    initial_drop_overlay_open: true,
    ..StudioLaunchConfig::default()
  });
  assert!(
    mmd_html.contains("Order Worker"),
    "cold-launch .mmd file should auto-import its Mermaid nodes"
  );
  assert!(
    mmd_html.contains(".specdraw / .specdraw.yaml / .specdraw.json"),
    "drop overlay subtitle should advertise .specdraw extension"
  );

  // 3. `.specdraw` save_as + open_file round-trip preserves canonical YAML/JSON IR.
  let mut ws = StudioWorkspace::from_sample(BuiltInSample::Er).expect("er sample");
  let saved_specdraw = dir.path().join("billing.specdraw");
  ws.save_as(&saved_specdraw).expect("save .specdraw");
  let reopened = StudioWorkspace::from_file(&saved_specdraw).expect("reopen .specdraw");
  assert_eq!(reopened.doc.diagram.kind(), DiagramKind::Er);
  assert_eq!(
    reopened.file_path.as_deref(),
    Some(saved_specdraw.as_path())
  );
}
