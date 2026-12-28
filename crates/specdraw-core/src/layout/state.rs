//! Diagram 7: UML State Machine Diagram (`kind: "state"`).
//!
//! Renders initial pseudostate dots (`●`), final bullseyes (`◉`), choice diamonds
//! (`◇`), fork/join synchronization bars (`▬`), rounded state cards with optional
//! `entry / ...` & `exit / ...` actions, composite state regions, and UML
//! `event [guard] / action` orthogonal transitions (including right-side self-loops).

use std::collections::HashMap;

use crate::geometry::{Rect, snap_to_grid};
use crate::ir::{
  DiagramKind, Document, ResolvedOverrides, StateDiagram, StateKind, StateNode, Tone,
};
use crate::layout::layered::{
  LayeredConfig, LayeredEdgeInput, LayeredGroupInput, LayeredLayout, LayeredNodeInput,
  build_layered_lint_scene, solve_layered_layout,
};
use crate::lint::{LintScene, TextBoxCheck};
use crate::render::RenderTarget;
use crate::render::svg::{EdgeFlowState, EdgeVisual, SvgCanvas};
use crate::text::{
  FontWeight, ShapedText, TextAlign, TextEngine, TextRenderMode, TextStyle, xml_escape,
};
use crate::theme::ResolvedTheme;

const STATE_PAD_X: f64 = 16.0;
const STATE_PAD_Y: f64 = 10.0;

struct MeasuredState<'a> {
  state: &'a StateNode,
  tone: Tone,
  label_shaped: ShapedText,
  entry_shaped: Option<ShapedText>,
  exit_shaped: Option<ShapedText>,
  header_h: f64,
  height: f64,
}

/// Layouts, routes, and renders a UML `state` diagram in `BrowserClean` and `UsvgExact` modes.
pub fn render_state(
  doc: &Document,
  state_diag: &StateDiagram,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
  target: RenderTarget,
) -> (String, String, LintScene) {
  let padding = f64::from(doc.canvas.padding);
  let title_style = TextStyle::sans(
    theme.typography.node_title_size - 0.5,
    theme.typography.node_title_line_height - 1.0,
    FontWeight::Bold,
  );
  let action_style = TextStyle::mono(11.0, 15.5, FontWeight::Regular);

  let region_tones: HashMap<&str, Tone> = state_diag
    .regions
    .iter()
    .map(|r| (r.id.as_str(), r.tone.unwrap_or(Tone::Slate)))
    .collect();

  let mut measured: Vec<MeasuredState<'_>> = Vec::with_capacity(state_diag.states.len());
  let mut node_inputs: Vec<LayeredNodeInput> = Vec::with_capacity(state_diag.states.len());

  for st in &state_diag.states {
    let tone = overrides
      .nodes
      .get(&st.id)
      .and_then(|o| o.tone)
      .or(st.tone)
      .or_else(|| match st.kind {
        StateKind::Initial => Some(Tone::Green),
        StateKind::Final => Some(Tone::Slate),
        StateKind::Choice => Some(Tone::Amber),
        StateKind::ForkJoin => Some(Tone::Purple),
        StateKind::Normal => st
          .region
          .as_deref()
          .and_then(|rid| region_tones.get(rid).copied()),
      })
      .unwrap_or(Tone::Blue);

    let explicit_w = overrides.nodes.get(&st.id).and_then(|o| o.width);
    let max_text_w = explicit_w
      .map(|w| (w - STATE_PAD_X * 2.0).max(72.0))
      .unwrap_or(210.0) as f32;

    let label_shaped = text_engine.shape_balanced(&st.label, title_style, Some(max_text_w));
    let entry_shaped = st
      .entry_action
      .as_deref()
      .filter(|s| !s.trim().is_empty())
      .map(|s| {
        let formatted = if s.trim_start().starts_with("entry") {
          s.trim().to_owned()
        } else {
          format!("entry / {}", s.trim())
        };
        text_engine.shape(&formatted, action_style, Some(max_text_w))
      });
    let exit_shaped = st
      .exit_action
      .as_deref()
      .filter(|s| !s.trim().is_empty())
      .map(|s| {
        let formatted = if s.trim_start().starts_with("exit") {
          s.trim().to_owned()
        } else {
          format!("exit / {}", s.trim())
        };
        text_engine.shape(&formatted, action_style, Some(max_text_w))
      });

    let (width, height, header_h) = match st.kind {
      StateKind::Initial | StateKind::Final => (40.0, 40.0, 40.0),
      StateKind::ForkJoin => (snap_to_grid(explicit_w.unwrap_or(144.0)), 16.0, 16.0),
      StateKind::Choice => {
        let text_w = f64::from(label_shaped.max_line_width);
        let text_h = f64::from(label_shaped.total_height);
        let w = snap_to_grid(explicit_w.unwrap_or(text_w + 68.0).max(112.0));
        let h = snap_to_grid((text_h + 32.0).max(56.0));
        (w, h, h)
      }
      StateKind::Normal => {
        let mut max_w = f64::from(label_shaped.max_line_width);
        if let Some(e) = &entry_shaped {
          max_w = max_w.max(f64::from(e.max_line_width));
        }
        if let Some(x) = &exit_shaped {
          max_w = max_w.max(f64::from(x.max_line_width));
        }
        let header_h = STATE_PAD_Y * 2.0 + f64::from(label_shaped.total_height);
        let mut actions_h = 0.0;
        if let Some(e) = &entry_shaped {
          actions_h += f64::from(e.total_height);
        }
        if let Some(x) = &exit_shaped {
          if actions_h > 0.0 {
            actions_h += 4.0;
          }
          actions_h += f64::from(x.total_height);
        }
        if actions_h > 0.0 {
          actions_h += 14.0;
        }
        let w = snap_to_grid(explicit_w.unwrap_or(max_w + STATE_PAD_X * 2.0).max(136.0));
        let h = snap_to_grid((header_h + actions_h).max(48.0));
        (w, h, header_h)
      }
    };

    node_inputs.push(LayeredNodeInput {
      id: st.id.clone(),
      width,
      height,
      group: st.region.clone(),
      label: st.label.clone(),
    });
    measured.push(MeasuredState {
      state: st,
      tone,
      label_shaped,
      entry_shaped,
      exit_shaped,
      header_h,
      height,
    });
  }

  let group_inputs: Vec<LayeredGroupInput> = state_diag
    .regions
    .iter()
    .map(|r| LayeredGroupInput {
      id: r.id.clone(),
      title: r.title.clone(),
      parent: r.parent.clone(),
      tone: r.tone.unwrap_or(Tone::Slate),
    })
    .collect();

  let formatted_labels: Vec<Option<String>> = state_diag
    .transitions
    .iter()
    .map(|t| t.formatted_label())
    .collect();

  let edge_inputs: Vec<LayeredEdgeInput> = state_diag
    .transitions
    .iter()
    .enumerate()
    .map(|(i, tr)| LayeredEdgeInput {
      explicit_id: tr.id.clone(),
      from: tr.from.clone(),
      to: tr.to.clone(),
      label: formatted_labels[i].clone(),
      kind: tr.kind,
      from_side: tr.from_side,
      to_side: tr.to_side,
      corridor: tr.corridor,
    })
    .collect();

  let layout = solve_layered_layout(
    doc,
    state_diag.direction,
    &group_inputs,
    &node_inputs,
    &edge_inputs,
    LayeredConfig {
      nodesep: 68.0,
      ranksep: 80.0,
      edgesep: 30.0,
      group_header_h: 28.0,
      full_width_header: true,
    },
    theme,
    overrides,
    text_engine,
  );

  let mut text_checks = Vec::new();
  for ms in &measured {
    if matches!(
      ms.state.kind,
      StateKind::Initial | StateKind::Final | StateKind::ForkJoin
    ) {
      continue;
    }
    if let Some(&rect) = layout.node_rects.get(&ms.state.id) {
      let mut max_w = f64::from(ms.label_shaped.max_line_width);
      if let Some(e) = &ms.entry_shaped {
        max_w = max_w.max(f64::from(e.max_line_width));
      }
      if let Some(x) = &ms.exit_shaped {
        max_w = max_w.max(f64::from(x.max_line_width));
      }
      text_checks.push(TextBoxCheck {
        target_id: ms.state.id.clone(),
        role: "state card",
        measured_w: max_w as f32,
        measured_h: ms.height as f32,
        avail_w: ((rect.w - STATE_PAD_X * 2.0).max(20.0) + 4.0) as f32,
        avail_h: (rect.h + 4.0) as f32,
      });
    }
  }

  let node_order: Vec<String> = state_diag.states.iter().map(|s| s.id.clone()).collect();
  let scene = build_layered_lint_scene(&layout, &node_order, text_checks);

  let svg_browser = if target.wants_browser() {
    render_state_svg(
      doc,
      state_diag,
      &measured,
      &formatted_labels,
      &layout,
      padding,
      theme,
      overrides,
      text_engine,
      TextRenderMode::BrowserClean,
    )
  } else {
    String::new()
  };
  let svg_usvg = if target.wants_usvg() {
    render_state_svg(
      doc,
      state_diag,
      &measured,
      &formatted_labels,
      &layout,
      padding,
      theme,
      overrides,
      text_engine,
      TextRenderMode::UsvgExact,
    )
  } else {
    String::new()
  };

  (svg_browser, svg_usvg, scene)
}

#[allow(clippy::too_many_arguments)]
fn render_state_svg(
  doc: &Document,
  state_diag: &StateDiagram,
  measured: &[MeasuredState<'_>],
  formatted_labels: &[Option<String>],
  layout: &LayeredLayout,
  padding: f64,
  theme: &ResolvedTheme,
  overrides: &ResolvedOverrides,
  text_engine: &mut TextEngine,
  mode: TextRenderMode,
) -> String {
  let mut canvas = SvgCanvas::new(
    layout.canvas_w,
    layout.canvas_h,
    &doc.meta.title,
    &doc.effective_alt(),
    DiagramKind::State,
    theme,
    mode,
  );
  let _ = canvas.render_header(&doc.meta, padding, theme, text_engine, mode);

  // 1. Composite state regions.
  if !layout.groups.is_empty() {
    canvas.push_raw("  <g class=\"state-regions\">\n");
    for gr in &layout.groups {
      let pal = theme.tone(gr.tone);
      canvas.push_raw(&format!(
        r#"    <g data-group="{id}">
      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="16" fill="{lbg}" stroke="{bd}" stroke-width="1.4"/>
      <path d="M {x:.1} {hy:.1} L {x:.1} {ry:.1} Q {x:.1} {y:.1} {rx:.1} {y:.1} L {rx2:.1} {y:.1} Q {r:.1} {y:.1} {r:.1} {ry:.1} L {r:.1} {hy:.1} Z" fill="{hbg}"/>
      <line x1="{x:.1}" y1="{hy:.1}" x2="{r:.1}" y2="{hy:.1}" stroke="{bd}" stroke-width="1"/>
"#,
        id = xml_escape(&gr.id),
        x = gr.rect.x,
        y = gr.rect.y,
        w = gr.rect.w,
        h = gr.rect.h,
        r = gr.rect.right(),
        rx = gr.rect.x + 16.0,
        rx2 = gr.rect.right() - 16.0,
        ry = gr.rect.y + 16.0,
        hy = gr.rect.y + 28.0,
        lbg = pal.lane_bg,
        bd = pal.border,
        hbg = pal.header_bg,
      ));
      let ty = gr.rect.y + (28.0 - f64::from(gr.title_shaped.total_height)) * 0.5;
      canvas.push_raw(&gr.title_shaped.render_svg_text(
        (gr.rect.x + 14.0) as f32,
        ty as f32,
        (gr.rect.w - 28.0) as f32,
        TextAlign::Left,
        &pal.ink,
        mode,
      ));
      canvas.push_raw("    </g>\n");
    }
    canvas.push_raw("  </g>\n");
  }

  // 2. States and pseudostates.
  canvas.push_raw("  <g class=\"states\">\n");
  for ms in measured {
    let Some(&rect) = layout.node_rects.get(&ms.state.id) else {
      continue;
    };
    let pal = theme.tone(ms.tone);
    render_state_node(&mut canvas, ms, rect, pal, theme, mode);
  }
  canvas.push_raw("  </g>\n");

  // 3. State transitions.
  let visuals: Vec<EdgeVisual<'_>> = state_diag
    .transitions
    .iter()
    .enumerate()
    .map(|(i, tr)| {
      let edge_ov = layout
        .routed_edges
        .get(i)
        .and_then(|re| overrides.edges.get(&re.key));
      let tone = edge_ov.and_then(|o| o.tone).or(tr.tone);
      let color = edge_ov
        .and_then(|o| o.color.as_deref())
        .or(tr.color.as_deref());
      let flow = EdgeFlowState::resolve(
        edge_ov.and_then(|o| o.animated),
        tr.animated,
        DiagramKind::State.default_flow_animated(),
      );
      EdgeVisual {
        kind: tr.kind,
        label: formatted_labels[i].as_deref(),
        step: None,
        bidirectional: false,
        tone,
        color,
        flow,
        line_style_override: edge_ov.and_then(|o| o.line_style).or(tr.line_style),
        start_marker_override: edge_ov.and_then(|o| o.start_marker).or(tr.start_marker),
        end_marker_override: edge_ov.and_then(|o| o.end_marker).or(tr.end_marker),
      }
    })
    .collect();

  canvas.render_routed_edges(&layout.routed_edges, &visuals, theme, text_engine, mode);
  canvas.finish()
}

fn render_state_node(
  canvas: &mut SvgCanvas,
  ms: &MeasuredState<'_>,
  rect: Rect,
  pal: &crate::theme::TonePalette,
  theme: &ResolvedTheme,
  mode: TextRenderMode,
) {
  let id_esc = xml_escape(&ms.state.id);
  let cx = rect.center_x();
  let cy = rect.center_y();

  match ms.state.kind {
    StateKind::Initial => {
      canvas.push_raw(&format!(
        r#"    <g data-node="{id_esc}">
      <circle cx="{cx:.1}" cy="{cy:.1}" r="16" fill="{fill}" stroke="{bd}" stroke-width="1.2"/>
      <circle cx="{cx:.1}" cy="{cy:.1}" r="9.5" fill="{acc}"/>
    </g>
"#,
        fill = pal.fill,
        bd = pal.border,
        acc = pal.accent,
      ));
    }
    StateKind::Final => {
      canvas.push_raw(&format!(
        r#"    <g data-node="{id_esc}">
      <circle cx="{cx:.1}" cy="{cy:.1}" r="16" fill="{surface}" stroke="{ink}" stroke-width="2.2"/>
      <circle cx="{cx:.1}" cy="{cy:.1}" r="9" fill="{ink}"/>
    </g>
"#,
        surface = theme.surface,
        ink = theme.ink,
      ));
    }
    StateKind::ForkJoin => {
      canvas.push_raw(&format!(
        r#"    <g data-node="{id_esc}">
      <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="6" fill="{}"/>
    </g>
"#,
        rect.x, rect.y, rect.w, rect.h, theme.ink
      ));
    }
    StateKind::Choice => {
      let pts = format!(
        "{cx:.1},{:.1} {:.1},{cy:.1} {cx:.1},{:.1} {:.1},{cy:.1}",
        rect.y,
        rect.right(),
        rect.bottom(),
        rect.x
      );
      let shadow = theme.card_shadow_attr();
      canvas.push_raw(&format!(
        r#"    <g data-node="{id_esc}"{shadow}>
      <polygon points="{pts}" fill="{}" stroke="{}" stroke-width="1.5" stroke-linejoin="round"/>
"#,
        pal.fill, pal.border
      ));
      let ty = cy - f64::from(ms.label_shaped.total_height) * 0.5;
      canvas.push_raw(&ms.label_shaped.render_svg_text(
        (rect.x + 18.0) as f32,
        ty as f32,
        (rect.w - 36.0) as f32,
        TextAlign::Center,
        &pal.ink,
        mode,
      ));
      canvas.push_raw("    </g>\n");
    }
    StateKind::Normal => {
      let has_actions = ms.entry_shaped.is_some() || ms.exit_shaped.is_some();
      let shadow = theme.card_shadow_attr();
      canvas.push_raw(&format!(
        r#"    <g data-node="{id_esc}"{shadow}>
      <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="14" fill="{fill}" stroke="{bd}" stroke-width="1.5"/>
"#,
        x = rect.x,
        y = rect.y,
        w = rect.w,
        h = rect.h,
        fill = if has_actions { &theme.surface } else { &pal.fill },
        bd = pal.border,
      ));

      if has_actions {
        let hy = (rect.y + ms.header_h).min(rect.bottom());
        canvas.push_raw(&format!(
          r#"      <path d="M {x:.1} {hy:.1} L {x:.1} {ry:.1} Q {x:.1} {y:.1} {rx:.1} {y:.1} L {rx2:.1} {y:.1} Q {r:.1} {y:.1} {r:.1} {ry:.1} L {r:.1} {hy:.1} Z" fill="{hbg}"/>
      <line x1="{x:.1}" y1="{hy:.1}" x2="{r:.1}" y2="{hy:.1}" stroke="{bd}" stroke-width="1"/>
"#,
          x = rect.x,
          y = rect.y,
          r = rect.right(),
          rx = rect.x + 14.0,
          rx2 = rect.right() - 14.0,
          ry = rect.y + 14.0,
          hbg = pal.header_bg,
          bd = pal.border,
        ));
        let ly = rect.y + (ms.header_h - f64::from(ms.label_shaped.total_height)) * 0.5;
        canvas.push_raw(&ms.label_shaped.render_svg_text(
          (rect.x + STATE_PAD_X) as f32,
          ly as f32,
          (rect.w - STATE_PAD_X * 2.0) as f32,
          TextAlign::Center,
          &pal.ink,
          mode,
        ));
        let mut ay = hy + 7.0;
        if let Some(entry) = &ms.entry_shaped {
          canvas.push_raw(&entry.render_svg_text(
            (rect.x + STATE_PAD_X) as f32,
            ay as f32,
            (rect.w - STATE_PAD_X * 2.0) as f32,
            TextAlign::Left,
            &theme.ink_secondary,
            mode,
          ));
          ay += f64::from(entry.total_height) + 4.0;
        }
        if let Some(exit) = &ms.exit_shaped {
          canvas.push_raw(&exit.render_svg_text(
            (rect.x + STATE_PAD_X) as f32,
            ay as f32,
            (rect.w - STATE_PAD_X * 2.0) as f32,
            TextAlign::Left,
            &theme.ink_secondary,
            mode,
          ));
        }
      } else {
        let ly = rect.y + (rect.h - f64::from(ms.label_shaped.total_height)) * 0.5;
        canvas.push_raw(&ms.label_shaped.render_svg_text(
          (rect.x + STATE_PAD_X) as f32,
          ly as f32,
          (rect.w - STATE_PAD_X * 2.0) as f32,
          TextAlign::Center,
          &pal.ink,
          mode,
        ));
      }

      canvas.push_raw("    </g>\n");
    }
  }
}

#[cfg(all(test, feature = "bundled-fonts"))]
mod tests {
  use crate::ir::{Document, ThemePreset};
  use crate::render::Engine;

  const FIXTURE_STATE: &str =
    include_str!("../../../../fixtures/state-order-lifecycle.specdraw.yaml");

  #[test]
  fn state_golden_fixture_renders_zero_lint_errors_in_light_and_dark() {
    let mut doc = Document::from_yaml(FIXTURE_STATE).expect("parse state fixture");
    let mut engine = Engine::bundled();

    for preset in [ThemePreset::EditorialLight, ThemePreset::EditorialDark] {
      doc.theme.preset = preset;
      let rendered = engine.render(&doc).expect("render state");
      assert!(
        rendered.report.ok,
        "state fixture lint errors under {:?}: {:?}",
        preset, rendered.report.diagnostics
      );
      assert_eq!(rendered.report.warning_count, 0);
      assert!(rendered.svg.contains("state-regions"));
      assert!(rendered.svg.contains("<circle"));
      assert!(!rendered.svg.contains("<foreignObject"));
    }
  }

  #[test]
  fn lr_state_machine_orients_self_loops_perpendicular_with_zero_crossings() {
    let raw =
      include_str!("../../../../fixtures/stress/23-state-lr-tcp-connection-fsm.specdraw.yaml");
    let doc = Document::from_yaml(raw).expect("parse stress lr state fixture");
    let mut engine = Engine::bundled();
    let rendered = engine.render(&doc).expect("render stress lr state");

    assert!(
      rendered.report.ok && rendered.report.warning_count == 0,
      "LR TCP/QUIC state machine must pass --strict cleanly: {:?}",
      rendered.report.diagnostics
    );
    assert_eq!(
      rendered.report.metrics.crossings,
      Some(0),
      "LR state machine with perpendicular self-loop and Right<->Left defaults should have 0 crossings"
    );

    let est_node = rendered
      .scene
      .nodes
      .iter()
      .find(|n| n.id == "est")
      .expect("est node");
    let self_loop = rendered
      .scene
      .edges
      .iter()
      .find(|e| e.from_id == "est" && e.to_id == "est")
      .expect("est->est self-loop");
    assert!(
      self_loop.points.iter().any(|p| p.y < est_node.rect.y - 8.0),
      "LR self-loop must arch perpendicularly above (Top) est node instead of colliding on Right: node={:?}, pts={:?}",
      est_node.rect,
      self_loop.points
    );
  }
}
