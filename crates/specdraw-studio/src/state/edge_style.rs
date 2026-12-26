//! Edge overrides, colors, flow animation, and visual connector styling on [`StudioWorkspace`].

use super::ops::{
  find_edge_by_key, find_edge_by_key_mut, find_seq_message, find_seq_message_mut,
  upsert_gantt_dep_mut,
};
use super::*;

impl StudioWorkspace {
  /// Live-previews an edge override change without pushing per-keystroke Undo entries.
  pub fn preview_edge_override(
    &mut self,
    edge_key: &str,
    next: EdgeOverride,
  ) -> Result<(), String> {
    self.capture_pending_history(format!("Edit edge {edge_key}"));
    self.set_edge_override(edge_key, next, false)
  }

  /// Commits an edge override edit, recording at most one Undo snapshot back to
  /// the pre-preview baseline.
  pub fn commit_edge_override(&mut self, edge_key: &str, next: EdgeOverride) -> Result<(), String> {
    let label = format!("Edit edge {edge_key}");
    let baseline = match self.pending_history_before.take() {
      Some((prev, prev_label)) if prev_label == label => prev,
      Some((prev, prev_label)) => {
        if prev != self.doc {
          self.history.push(prev, prev_label);
        }
        self.doc.clone()
      }
      None => self.doc.clone(),
    };
    self.set_edge_override(edge_key, next, false)?;
    if self.doc != baseline {
      self.history.push(baseline, label);
    }
    Ok(())
  }

  /// Replaces an edge's visual override entry (port sides, corridor, label offset) with Undo support.
  pub fn set_edge_override(
    &mut self,
    edge_key: &str,
    next: EdgeOverride,
    record_history: bool,
  ) -> Result<(), String> {
    if record_history {
      self.flush_pending_history();
    }
    let before = self.doc.clone();
    if is_empty_edge_override(&next) {
      self.doc.overrides.edges.remove(edge_key);
    } else {
      self.doc.overrides.edges.insert(edge_key.to_owned(), next);
    }
    if self.doc == before {
      return Ok(());
    }
    self.rerender_from_doc(true)?;
    if record_history {
      self.history.push(before, format!("Edit edge {edge_key}"));
    }
    Ok(())
  }

  /// Commits explicit SVG-space edge waypoints (from `viewport.js` handle drag or
  /// double-click delete) into `overrides.edges[edge_key].waypoints`, converting out of
  /// the current `origin_shift` back into pre-expansion canvas coordinates with Undo support.
  pub fn commit_edge_waypoints(
    &mut self,
    edge_key: &str,
    svg_waypoints: &[(f64, f64)],
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let ox = self.rendered.scene.origin_shift_x;
    let oy = self.rendered.scene.origin_shift_y;
    let base_waypoints: Vec<Waypoint> = svg_waypoints
      .iter()
      .filter(|(x, y)| x.is_finite() && y.is_finite())
      .map(|(x, y)| Waypoint {
        x: (x - ox).round(),
        y: (y - oy).round(),
      })
      .collect();

    let before = self.doc.clone();
    let mut ov = self
      .doc
      .overrides
      .edges
      .get(edge_key)
      .cloned()
      .unwrap_or_default();
    if ov.waypoints == base_waypoints {
      return Ok(false);
    }
    let cleared = base_waypoints.is_empty();
    ov.waypoints = base_waypoints;
    if is_empty_edge_override(&ov) {
      self.doc.overrides.edges.remove(edge_key);
    } else {
      self.doc.overrides.edges.insert(edge_key.to_owned(), ov);
    }
    self.selected = Some(EntitySelection {
      id: edge_key.to_owned(),
      kind: EntityKind::Edge,
    });
    self.rerender_from_doc(true)?;
    let label = if cleared {
      format!("Clear waypoints {edge_key}")
    } else {
      format!("Edit waypoints {edge_key}")
    };
    self.history.push(before, label);
    Ok(true)
  }

  /// Clears manual waypoints on a single edge while preserving its other overrides.
  pub fn clear_edge_waypoints(&mut self, edge_key: &str) -> Result<bool, String> {
    let has_wps = self
      .doc
      .overrides
      .edges
      .get(edge_key)
      .is_some_and(|o| !o.waypoints.is_empty());
    if !has_wps {
      return Ok(false);
    }
    self.commit_edge_waypoints(edge_key, &[])
  }

  /// Resets a single edge's routing/label override back to automatic routing.
  pub fn reset_edge_override(&mut self, edge_key: &str) -> Result<bool, String> {
    self.flush_pending_history();
    if !self.doc.overrides.edges.contains_key(edge_key) {
      return Ok(false);
    }
    let before = self.doc.clone();
    self.doc.overrides.edges.remove(edge_key);
    self.rerender_from_doc(true)?;
    self.history.push(before, format!("Reset edge {edge_key}"));
    Ok(true)
  }

  /// Sets or clears an edge's semantic tone override (clearing custom hex color so tone takes effect).
  pub fn set_edge_tone(&mut self, edge_key: &str, tone: Option<Tone>) -> Result<(), String> {
    let mut ov = self
      .doc
      .overrides
      .edges
      .get(edge_key)
      .cloned()
      .unwrap_or_default();
    ov.tone = tone;
    ov.color = None;
    self.set_edge_override(edge_key, ov, true)
  }

  fn build_edge_color_override(
    &self,
    edge_key: &str,
    raw_hex: Option<&str>,
  ) -> Result<EdgeOverride, String> {
    let normalized = match raw_hex.map(str::trim).filter(|s| !s.is_empty()) {
      Some(raw) => Some(normalize_hex_color(raw).ok_or_else(|| {
        format!("Invalid hex color '{raw}'. Expected #RGB or #RRGGBB (e.g. #2563EB).")
      })?),
      None => None,
    };
    let mut ov = self
      .doc
      .overrides
      .edges
      .get(edge_key)
      .cloned()
      .unwrap_or_default();
    ov.color = normalized;
    if ov.color.is_some() {
      ov.tone = None;
    }
    Ok(ov)
  }

  /// Live-previews a custom HEX stroke color on an edge without pushing per-event
  /// Undo entries (paired with `ColorPicker::on_value_change`).
  pub fn preview_edge_color(
    &mut self,
    edge_key: &str,
    raw_hex: Option<&str>,
  ) -> Result<(), String> {
    let ov = self.build_edge_color_override(edge_key, raw_hex)?;
    self.preview_edge_override(edge_key, ov)
  }

  /// Commits a custom HEX stroke color on an edge (paired with `ColorPicker::on_value_commit`),
  /// recording at most one Undo snapshot back to the pre-preview baseline.
  pub fn commit_edge_color(&mut self, edge_key: &str, raw_hex: Option<&str>) -> Result<(), String> {
    let ov = self.build_edge_color_override(edge_key, raw_hex)?;
    self.commit_edge_override(edge_key, ov)
  }

  /// Sets or clears an edge's custom HEX stroke color (`#RGB` / `#RRGGBB`), validating before commit.
  pub fn set_edge_color(&mut self, edge_key: &str, raw_hex: Option<&str>) -> Result<(), String> {
    let ov = self.build_edge_color_override(edge_key, raw_hex)?;
    self.set_edge_override(edge_key, ov, true)
  }

  /// Sets or clears an edge's flow animation override (`None` = inherit diagram default).
  pub fn set_edge_animated(
    &mut self,
    edge_key: &str,
    animated: Option<bool>,
  ) -> Result<(), String> {
    let mut ov = self
      .doc
      .overrides
      .edges
      .get(edge_key)
      .cloned()
      .unwrap_or_default();
    ov.animated = animated;
    self.set_edge_override(edge_key, ov, true)
  }

  /// Toggles an edge's effective flow animation state, returning the new active boolean.
  pub fn toggle_edge_animated(&mut self, edge_key: &str) -> Result<bool, String> {
    let cur_ov = self
      .doc
      .overrides
      .edges
      .get(edge_key)
      .and_then(|o| o.animated);
    let effective = cur_ov.unwrap_or_else(|| self.doc.kind().default_flow_animated());
    let next = !effective;
    self.set_edge_animated(edge_key, Some(next))?;
    Ok(next)
  }

  /// Reads the diagram-specific semantic fields of an edge across all 7 diagram kinds.
  #[must_use]
  pub fn edge_semantics(&self, edge_key: &str) -> Option<EdgeSemantics> {
    let key = edge_key.trim();
    match &self.doc.diagram {
      Diagram::Arch(arch) => find_edge_by_key(&arch.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| EdgeSemantics::Arch {
        kind: e.kind,
        bidirectional: e.bidirectional,
        step: e.step,
      }),
      Diagram::Mindmap(mm) => find_edge_by_key(&mm.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| EdgeSemantics::Mindmap { kind: r.kind }),
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
        find_seq_message(&seq.events, key, &mut pair_counts).map(|m| EdgeSemantics::Sequence {
          kind: m.kind,
          activate: m.activate,
          deactivate: m.deactivate,
        })
      }
      Diagram::Flowchart(flow) => find_edge_by_key(&flow.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| EdgeSemantics::Flowchart {
        kind: e.kind,
        bidirectional: e.bidirectional,
      }),
      Diagram::Class(cd) => find_edge_by_key(&cd.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| EdgeSemantics::Class {
        kind: r.kind,
        from_cardinality: r.from_cardinality.clone(),
        to_cardinality: r.to_cardinality.clone(),
      }),
      Diagram::Er(er) => find_edge_by_key(&er.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| EdgeSemantics::Er {
        from_card: r.from_card,
        to_card: r.to_card,
        identifying: r.identifying,
      }),
      Diagram::State(sd) => find_edge_by_key(&sd.transitions, key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .map(|t| EdgeSemantics::State {
        kind: t.kind,
        action: t.action.clone(),
      }),
      Diagram::C4(c4) => find_edge_by_key(&c4.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| EdgeSemantics::C4 {
        kind: r.kind,
        bidirectional: r.bidirectional,
      }),
      Diagram::Gantt(gantt) => gantt
        .effective_dependencies()
        .into_iter()
        .find(|d| d.key == key)
        .map(|d| EdgeSemantics::Gantt { kind: d.kind }),
    }
  }

  fn inline_edge_visual_fields(
    &self,
    key: &str,
  ) -> Option<(
    Option<EdgeLineStyle>,
    Option<EdgeMarker>,
    Option<EdgeMarker>,
  )> {
    match &self.doc.diagram {
      Diagram::Arch(arch) => find_edge_by_key(&arch.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| (e.line_style, e.start_marker, e.end_marker)),
      Diagram::Mindmap(mm) => find_edge_by_key(&mm.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| (r.line_style, r.start_marker, r.end_marker)),
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
        find_seq_message(&seq.events, key, &mut pair_counts)
          .map(|m| (m.line_style, m.start_marker, m.end_marker))
      }
      Diagram::Flowchart(flow) => find_edge_by_key(&flow.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| (e.line_style, e.start_marker, e.end_marker)),
      Diagram::Class(cd) => find_edge_by_key(&cd.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| (r.line_style, r.start_marker, r.end_marker)),
      Diagram::Er(er) => find_edge_by_key(&er.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| (r.line_style, r.start_marker, r.end_marker)),
      Diagram::State(sd) => find_edge_by_key(&sd.transitions, key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .map(|t| (t.line_style, t.start_marker, t.end_marker)),
      Diagram::C4(c4) => find_edge_by_key(&c4.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| (r.line_style, r.start_marker, r.end_marker)),
      Diagram::Gantt(gantt) => gantt
        .effective_dependencies()
        .into_iter()
        .find(|d| d.key == key)
        .map(|d| (d.line_style, d.start_marker, d.end_marker)),
    }
  }

  /// Resolves the effective WYSIWYG visual connector style (`line_style`, `start_marker`,
  /// `end_marker`, endpoint node titles, and semantic badge) for any edge across all 7 kinds.
  ///
  /// Visual precedence matches `specdraw-core` renderers:
  /// `overrides.edges.<key> > inline edge fields > semantic defaults`.
  #[must_use]
  pub fn edge_visual_style(&self, edge_key: &str) -> Option<EdgeVisualStyle> {
    let key = edge_key.trim();
    let sem = self.edge_semantics(key)?;
    let (from_id, to_id) = self.find_edge_endpoints(key)?;
    let label_map: HashMap<String, String> = self.connectable_node_options().into_iter().collect();
    let from_label = label_map
      .get(&from_id)
      .cloned()
      .unwrap_or_else(|| from_id.clone());
    let to_label = label_map
      .get(&to_id)
      .cloned()
      .unwrap_or_else(|| to_id.clone());

    let (def_line, def_start, def_end) = semantic_edge_visual_defaults(&sem);
    let (in_line, in_start, in_end) = self
      .inline_edge_visual_fields(key)
      .unwrap_or((None, None, None));
    let ov = self.doc.overrides.edges.get(key);
    let line_style = ov
      .and_then(|o| o.line_style)
      .or(in_line)
      .unwrap_or(def_line);
    let start_marker = ov
      .and_then(|o| o.start_marker)
      .or(in_start)
      .unwrap_or(def_start);
    let end_marker = ov.and_then(|o| o.end_marker).or(in_end).unwrap_or(def_end);
    let has_visual_override = ov.is_some_and(|o| {
      o.line_style.is_some() || o.start_marker.is_some() || o.end_marker.is_some()
    }) || in_line.is_some()
      || in_start.is_some()
      || in_end.is_some();
    let semantic_badge = describe_edge_visual_badge(
      &sem,
      line_style,
      start_marker,
      end_marker,
      has_visual_override,
    );

    Some(EdgeVisualStyle {
      from_id,
      to_id,
      from_label,
      to_label,
      line_style,
      start_marker,
      end_marker,
      semantic_badge,
      has_visual_override,
    })
  }

  /// Sets the complete WYSIWYG `(line_style, start_marker, end_marker)` of an edge
  /// across all 7 diagram kinds while keeping `from`/`to` unchanged and nodes at 0px delta.
  ///
  /// When the chosen tuple matches a canonical semantic form for the active diagram kind,
  /// writes directly to canonical semantic `diagram.*` fields and clears custom inline visual
  /// fields; otherwise writes exact `line_style` / `start_marker` / `end_marker` inline on the
  /// semantic edge (Option A) and clears redundant visual entries in `overrides.edges.<key>`.
  pub fn set_edge_visual_style(
    &mut self,
    edge_key: &str,
    line_style: EdgeLineStyle,
    start_marker: EdgeMarker,
    end_marker: EdgeMarker,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let cur = self
      .edge_visual_style(key)
      .ok_or_else(|| format!("Edge '{key}' was not found."))?;
    if cur.line_style == line_style
      && cur.start_marker == start_marker
      && cur.end_marker == end_marker
    {
      return Ok(false);
    }

    let before = self.doc.clone();
    let mut in_line: Option<EdgeLineStyle> = None;
    let mut in_start: Option<EdgeMarker> = None;
    let mut in_end: Option<EdgeMarker> = None;

    match &mut self.doc.diagram {
      Diagram::Class(cd) => {
        let Some(r) = find_edge_by_key_mut(&mut cd.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) else {
          return Err(format!("Relation '{key}' was not found."));
        };
        if let Some(matched) = match_canonical_class_relation(line_style, start_marker, end_marker)
        {
          r.kind = matched;
        } else {
          let (def_l, def_s, def_e) = class_relation_visual_defaults(r.kind);
          in_line = (line_style != def_l).then_some(line_style);
          in_start = (start_marker != def_s).then_some(start_marker);
          in_end = (end_marker != def_e).then_some(end_marker);
        }
        r.line_style = in_line;
        r.start_marker = in_start;
        r.end_marker = in_end;
      }
      Diagram::Er(er) => {
        let next_fc = start_marker.to_cardinality();
        let next_tc = end_marker.to_cardinality();
        let card_will_change = find_edge_by_key(&er.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        })
        .is_some_and(|r| {
          next_fc.is_some_and(|fc| fc != r.from_card) || next_tc.is_some_and(|tc| tc != r.to_card)
        });
        if card_will_change {
          self.pin_all_node_positions(false);
        }
        let Diagram::Er(er) = &mut self.doc.diagram else {
          unreachable!("diagram kind verified as Er");
        };
        let Some(r) = find_edge_by_key_mut(&mut er.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) else {
          return Err(format!("ER relation '{key}' was not found."));
        };
        if let Some(fc) = next_fc {
          r.from_card = fc;
        } else {
          in_start = Some(start_marker);
        }
        if let Some(tc) = next_tc {
          r.to_card = tc;
        } else {
          in_end = Some(end_marker);
        }
        match line_style {
          EdgeLineStyle::Solid => r.identifying = true,
          EdgeLineStyle::Dashed => r.identifying = false,
          EdgeLineStyle::Dotted | EdgeLineStyle::Thick => {
            in_line = Some(line_style);
          }
        }
        r.line_style = in_line;
        r.start_marker = in_start;
        r.end_marker = in_end;
      }
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        let Some(m) = find_seq_message_mut(&mut seq.events, key, &mut pair_counts) else {
          return Err(format!("Sequence message '{key}' was not found."));
        };
        if let Some(matched) = match_canonical_seq_message(line_style, start_marker, end_marker) {
          m.kind = matched;
        } else {
          let (def_l, def_s, def_e) = seq_message_visual_defaults(m.kind);
          in_line = (line_style != def_l).then_some(line_style);
          in_start = (start_marker != def_s).then_some(start_marker);
          in_end = (end_marker != def_e).then_some(end_marker);
        }
        m.line_style = in_line;
        m.start_marker = in_start;
        m.end_marker = in_end;
      }
      Diagram::Flowchart(flow) => {
        let Some(e) = find_edge_by_key_mut(&mut flow.edges, key, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        }) else {
          return Err(format!("Flowchart edge '{key}' was not found."));
        };
        apply_generic_edge_visual(
          &mut e.kind,
          Some(&mut e.bidirectional),
          line_style,
          start_marker,
          end_marker,
          &mut in_line,
          &mut in_start,
          &mut in_end,
        );
        e.line_style = in_line;
        e.start_marker = in_start;
        e.end_marker = in_end;
      }
      Diagram::Arch(arch) => {
        let Some(e) = find_edge_by_key_mut(&mut arch.edges, key, |e| {
          (e.id.as_deref(), e.from.as_str(), e.to.as_str())
        }) else {
          return Err(format!("Architecture edge '{key}' was not found."));
        };
        apply_generic_edge_visual(
          &mut e.kind,
          Some(&mut e.bidirectional),
          line_style,
          start_marker,
          end_marker,
          &mut in_line,
          &mut in_start,
          &mut in_end,
        );
        e.line_style = in_line;
        e.start_marker = in_start;
        e.end_marker = in_end;
      }
      Diagram::State(sd) => {
        let Some(t) = find_edge_by_key_mut(&mut sd.transitions, key, |t| {
          (t.id.as_deref(), t.from.as_str(), t.to.as_str())
        }) else {
          return Err(format!("State transition '{key}' was not found."));
        };
        apply_generic_edge_visual(
          &mut t.kind,
          None,
          line_style,
          start_marker,
          end_marker,
          &mut in_line,
          &mut in_start,
          &mut in_end,
        );
        t.line_style = in_line;
        t.start_marker = in_start;
        t.end_marker = in_end;
      }
      Diagram::Mindmap(mm) => {
        let Some(r) = find_edge_by_key_mut(&mut mm.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) else {
          return Err(format!("Mindmap relation '{key}' was not found."));
        };
        apply_generic_edge_visual(
          &mut r.kind,
          None,
          line_style,
          start_marker,
          end_marker,
          &mut in_line,
          &mut in_start,
          &mut in_end,
        );
        r.line_style = in_line;
        r.start_marker = in_start;
        r.end_marker = in_end;
      }
      Diagram::C4(c4) => {
        let Some(r) = find_edge_by_key_mut(&mut c4.relations, key, |r| {
          (r.id.as_deref(), r.from.as_str(), r.to.as_str())
        }) else {
          return Err(format!("C4 relation '{key}' was not found."));
        };
        apply_generic_edge_visual(
          &mut r.kind,
          Some(&mut r.bidirectional),
          line_style,
          start_marker,
          end_marker,
          &mut in_line,
          &mut in_start,
          &mut in_end,
        );
        r.line_style = in_line;
        r.start_marker = in_start;
        r.end_marker = in_end;
      }
      Diagram::Gantt(gantt) => {
        let Some(d) = upsert_gantt_dep_mut(gantt, key) else {
          return Err(format!("Gantt dependency '{key}' was not found."));
        };
        apply_generic_edge_visual(
          &mut d.kind,
          None,
          line_style,
          start_marker,
          end_marker,
          &mut in_line,
          &mut in_start,
          &mut in_end,
        );
        d.line_style = in_line;
        d.start_marker = in_start;
        d.end_marker = in_end;
      }
    }

    // Clear legacy visual entries in `overrides.edges.<key>` so inline edge fields stay single source of truth.
    self.update_edge_visual_override_fields(key, Some(None), Some(None), Some(None));

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(before, format!("Style Connector {key}"));
    Ok(true)
  }

  /// Updates only the line style (`Solid`/`Dashed`/`Dotted`/`Thick`) of an edge while
  /// preserving its current start and end markers.
  pub fn set_edge_line_style(
    &mut self,
    edge_key: &str,
    line_style: EdgeLineStyle,
  ) -> Result<bool, String> {
    let cur = self
      .edge_visual_style(edge_key)
      .ok_or_else(|| format!("Edge '{edge_key}' was not found."))?;
    self.set_edge_visual_style(edge_key, line_style, cur.start_marker, cur.end_marker)
  }

  /// Updates only the start endpoint marker of an edge while keeping `from`/`to`,
  /// line style, and end marker unchanged.
  pub fn set_edge_start_marker(
    &mut self,
    edge_key: &str,
    start_marker: EdgeMarker,
  ) -> Result<bool, String> {
    let cur = self
      .edge_visual_style(edge_key)
      .ok_or_else(|| format!("Edge '{edge_key}' was not found."))?;
    self.set_edge_visual_style(edge_key, cur.line_style, start_marker, cur.end_marker)
  }

  /// Updates only the end endpoint marker of an edge while keeping `from`/`to`,
  /// line style, and start marker unchanged.
  pub fn set_edge_end_marker(
    &mut self,
    edge_key: &str,
    end_marker: EdgeMarker,
  ) -> Result<bool, String> {
    let cur = self
      .edge_visual_style(edge_key)
      .ok_or_else(|| format!("Edge '{edge_key}' was not found."))?;
    self.set_edge_visual_style(edge_key, cur.line_style, cur.start_marker, end_marker)
  }

  /// Swaps the start and end endpoint markers in place without modifying `from`/`to`.
  pub fn swap_edge_markers(&mut self, edge_key: &str) -> Result<bool, String> {
    let cur = self
      .edge_visual_style(edge_key)
      .ok_or_else(|| format!("Edge '{edge_key}' was not found."))?;
    if cur.start_marker == cur.end_marker {
      return Ok(false);
    }
    self.set_edge_visual_style(edge_key, cur.line_style, cur.end_marker, cur.start_marker)
  }

  fn update_edge_visual_override_fields(
    &mut self,
    edge_key: &str,
    line_style: Option<Option<EdgeLineStyle>>,
    start_marker: Option<Option<EdgeMarker>>,
    end_marker: Option<Option<EdgeMarker>>,
  ) {
    let mut ov = self
      .doc
      .overrides
      .edges
      .get(edge_key)
      .cloned()
      .unwrap_or_default();
    if let Some(ls) = line_style {
      ov.line_style = ls;
    }
    if let Some(sm) = start_marker {
      ov.start_marker = sm;
    }
    if let Some(em) = end_marker {
      ov.end_marker = em;
    }
    if is_empty_edge_override(&ov) {
      self.doc.overrides.edges.remove(edge_key);
    } else {
      self.doc.overrides.edges.insert(edge_key.to_owned(), ov);
    }
  }

  /// Updates `kind: EdgeKind` on `arch`, `flowchart`, `state`, or `mindmap` edges with single-step Undo.
  pub fn set_edge_kind(&mut self, edge_key: &str, kind: EdgeKind) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let before = self.doc.clone();
    let had_line_ov = self
      .doc
      .overrides
      .edges
      .get(key)
      .is_some_and(|o| o.line_style.is_some());
    let updated = match &mut self.doc.diagram {
      Diagram::Arch(arch) => find_edge_by_key_mut(&mut arch.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| {
        let changed = e.kind != kind || e.line_style.is_some() || had_line_ov;
        e.kind = kind;
        e.line_style = None;
        changed
      }),
      Diagram::Flowchart(flow) => find_edge_by_key_mut(&mut flow.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| {
        let changed = e.kind != kind || e.line_style.is_some() || had_line_ov;
        e.kind = kind;
        e.line_style = None;
        changed
      }),
      Diagram::State(sd) => find_edge_by_key_mut(&mut sd.transitions, key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .map(|t| {
        let changed = t.kind != kind || t.line_style.is_some() || had_line_ov;
        t.kind = kind;
        t.line_style = None;
        changed
      }),
      Diagram::Mindmap(mm) => find_edge_by_key_mut(&mut mm.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| {
        let changed = r.kind != kind || r.line_style.is_some() || had_line_ov;
        r.kind = kind;
        r.line_style = None;
        changed
      }),
      Diagram::C4(c4) => find_edge_by_key_mut(&mut c4.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| {
        let changed = r.kind != kind || r.line_style.is_some() || had_line_ov;
        r.kind = kind;
        r.line_style = None;
        changed
      }),
      Diagram::Gantt(gantt) => upsert_gantt_dep_mut(gantt, key).map(|d| {
        let changed = d.kind != kind || d.line_style.is_some() || had_line_ov;
        d.kind = kind;
        d.line_style = None;
        changed
      }),
      _ => return Err("EdgeKind is not used on this diagram kind.".to_owned()),
    };

    match updated {
      None => Err(format!("Edge '{key}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        self.update_edge_visual_override_fields(key, Some(None), None, None);
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self
          .history
          .push(before, format!("Edge {key} -> {}", kind.label()));
        Ok(true)
      }
    }
  }

  /// Toggles `bidirectional` on `arch` or `flowchart` edges with single-step Undo.
  pub fn set_edge_bidirectional(
    &mut self,
    edge_key: &str,
    bidirectional: bool,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let before = self.doc.clone();
    let had_marker_ov = self
      .doc
      .overrides
      .edges
      .get(key)
      .is_some_and(|o| o.start_marker.is_some() || o.end_marker.is_some());
    let updated = match &mut self.doc.diagram {
      Diagram::Arch(arch) => find_edge_by_key_mut(&mut arch.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| {
        let changed = e.bidirectional != bidirectional
          || e.start_marker.is_some()
          || e.end_marker.is_some()
          || had_marker_ov;
        e.bidirectional = bidirectional;
        e.start_marker = None;
        e.end_marker = None;
        changed
      }),
      Diagram::Flowchart(flow) => find_edge_by_key_mut(&mut flow.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| {
        let changed = e.bidirectional != bidirectional
          || e.start_marker.is_some()
          || e.end_marker.is_some()
          || had_marker_ov;
        e.bidirectional = bidirectional;
        e.start_marker = None;
        e.end_marker = None;
        changed
      }),
      Diagram::C4(c4) => find_edge_by_key_mut(&mut c4.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| {
        let changed = r.bidirectional != bidirectional
          || r.start_marker.is_some()
          || r.end_marker.is_some()
          || had_marker_ov;
        r.bidirectional = bidirectional;
        r.start_marker = None;
        r.end_marker = None;
        changed
      }),
      _ => {
        return Err(
          "Bidirectional toggle is only supported on arch, flowchart, and C4.".to_owned(),
        );
      }
    };

    match updated {
      None => Err(format!("Edge '{key}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        self.update_edge_visual_override_fields(key, None, Some(None), Some(None));
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(
          before,
          format!(
            "Edge {key} {}",
            if bidirectional {
              "Bidirectional"
            } else {
              "Directed"
            }
          ),
        );
        Ok(true)
      }
    }
  }

  /// Sets or clears the numbered step badge (`1..=20`) on an `arch` edge with single-step Undo.
  pub fn set_arch_edge_step(&mut self, edge_key: &str, step: Option<u8>) -> Result<bool, String> {
    self.flush_pending_history();
    if let Some(s) = step
      && !(1..=20).contains(&s)
    {
      return Err("Architecture edge step badge must be between 1 and 20.".to_owned());
    }
    let key = edge_key.trim();
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Arch(arch) => find_edge_by_key_mut(&mut arch.edges, key, |e| {
        (e.id.as_deref(), e.from.as_str(), e.to.as_str())
      })
      .map(|e| {
        let changed = e.step != step;
        e.step = step;
        changed
      }),
      _ => return Err("Step badges are only supported on architecture diagrams.".to_owned()),
    };

    match updated {
      None => Err(format!("Edge '{key}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(before, format!("Set Step Badge {key}"));
        Ok(true)
      }
    }
  }

  /// Updates the UML relationship type (`ClassRelationKind`) on a `class` edge
  /// and clears any custom line/marker overrides so the preset takes effect cleanly.
  pub fn set_class_relation_kind(
    &mut self,
    edge_key: &str,
    kind: ClassRelationKind,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let before = self.doc.clone();
    let had_vis_ov = self.doc.overrides.edges.get(key).is_some_and(|o| {
      o.line_style.is_some() || o.start_marker.is_some() || o.end_marker.is_some()
    });
    let updated = match &mut self.doc.diagram {
      Diagram::Class(cd) => find_edge_by_key_mut(&mut cd.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| {
        let changed = r.kind != kind
          || r.line_style.is_some()
          || r.start_marker.is_some()
          || r.end_marker.is_some()
          || had_vis_ov;
        r.kind = kind;
        r.line_style = None;
        r.start_marker = None;
        r.end_marker = None;
        changed
      }),
      _ => return Err("ClassRelationKind is only supported on UML class diagrams.".to_owned()),
    };

    match updated {
      None => Err(format!("Relation '{key}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        self.update_edge_visual_override_fields(key, Some(None), Some(None), Some(None));
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self
          .history
          .push(before, format!("UML Relation {key} -> {}", kind.label()));
        Ok(true)
      }
    }
  }

  /// Updates `from_cardinality` and `to_cardinality` on a UML `class` relation while
  /// freezing node positions so pill width changes never shift class boxes.
  pub fn set_class_relation_cardinalities(
    &mut self,
    edge_key: &str,
    from_card: Option<&str>,
    to_card: Option<&str>,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let next_from = from_card
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    let next_to = to_card
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);

    let unchanged = match &self.doc.diagram {
      Diagram::Class(cd) => find_edge_by_key(&cd.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .ok_or_else(|| format!("Relation '{key}' was not found."))
      .map(|r| r.from_cardinality == next_from && r.to_cardinality == next_to)?,
      _ => return Err("Multiplicity is only supported on UML class diagrams.".to_owned()),
    };
    if unchanged {
      return Ok(false);
    }

    let before = self.doc.clone();
    self.pin_all_node_positions(false);
    if let Diagram::Class(cd) = &mut self.doc.diagram
      && let Some(r) = find_edge_by_key_mut(&mut cd.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
    {
      r.from_cardinality = next_from;
      r.to_cardinality = next_to;
    }

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("Edit Multiplicity {key}"));
    Ok(true)
  }

  /// Updates Crow's-Foot `(from_card, to_card)` on an ER relationship while freezing
  /// entity positions at 0px delta and clearing any custom endpoint overrides.
  pub fn set_er_relation_cardinalities(
    &mut self,
    edge_key: &str,
    from_card: Cardinality,
    to_card: Cardinality,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let had_marker_ov = self
      .doc
      .overrides
      .edges
      .get(key)
      .is_some_and(|o| o.start_marker.is_some() || o.end_marker.is_some());
    let unchanged = match &self.doc.diagram {
      Diagram::Er(er) => find_edge_by_key(&er.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .ok_or_else(|| format!("ER relation '{key}' was not found."))
      .map(|r| {
        r.from_card == from_card
          && r.to_card == to_card
          && r.start_marker.is_none()
          && r.end_marker.is_none()
          && !had_marker_ov
      })?,
      _ => return Err("Crow's-Foot cardinality is only supported on ER diagrams.".to_owned()),
    };
    if unchanged {
      return Ok(false);
    }

    let before = self.doc.clone();
    self.pin_all_node_positions(false);
    if let Diagram::Er(er) = &mut self.doc.diagram
      && let Some(r) = find_edge_by_key_mut(&mut er.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
    {
      r.from_card = from_card;
      r.to_card = to_card;
      r.start_marker = None;
      r.end_marker = None;
    }
    self.update_edge_visual_override_fields(key, None, Some(None), Some(None));

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(
      before,
      format!(
        "ER Cardinality {key} ({}:{})",
        from_card.label(),
        to_card.label()
      ),
    );
    Ok(true)
  }

  /// Toggles solid (`identifying: true`) vs dashed (`identifying: false`) on an ER relation
  /// and clears any custom `line_style` override.
  pub fn set_er_relation_identifying(
    &mut self,
    edge_key: &str,
    identifying: bool,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let before = self.doc.clone();
    let had_line_ov = self
      .doc
      .overrides
      .edges
      .get(key)
      .is_some_and(|o| o.line_style.is_some());
    let updated = match &mut self.doc.diagram {
      Diagram::Er(er) => find_edge_by_key_mut(&mut er.relations, key, |r| {
        (r.id.as_deref(), r.from.as_str(), r.to.as_str())
      })
      .map(|r| {
        let changed = r.identifying != identifying || r.line_style.is_some() || had_line_ov;
        r.identifying = identifying;
        r.line_style = None;
        changed
      }),
      _ => return Err("Identifying toggle is only supported on ER diagrams.".to_owned()),
    };

    match updated {
      None => Err(format!("ER relation '{key}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        self.update_edge_visual_override_fields(key, Some(None), None, None);
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self.history.push(
          before,
          format!(
            "ER Relation {key} -> {}",
            if identifying {
              "Identifying"
            } else {
              "Non-Identifying"
            }
          ),
        );
        Ok(true)
      }
    }
  }

  /// Updates `MessageKind` (`sync`/`async`/`return`/`error`) on a UML `sequence` message
  /// and clears any custom visual overrides so the preset takes effect cleanly.
  pub fn set_seq_message_kind(
    &mut self,
    edge_key: &str,
    kind: MessageKind,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let before = self.doc.clone();
    let had_vis_ov = self.doc.overrides.edges.get(key).is_some_and(|o| {
      o.line_style.is_some() || o.start_marker.is_some() || o.end_marker.is_some()
    });
    let updated = match &mut self.doc.diagram {
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        find_seq_message_mut(&mut seq.events, key, &mut pair_counts).map(|m| {
          let changed = m.kind != kind
            || m.line_style.is_some()
            || m.start_marker.is_some()
            || m.end_marker.is_some()
            || had_vis_ov;
          m.kind = kind;
          m.line_style = None;
          m.start_marker = None;
          m.end_marker = None;
          changed
        })
      }
      _ => return Err("MessageKind is only supported on sequence diagrams.".to_owned()),
    };

    match updated {
      None => Err(format!("Sequence message '{key}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        self.update_edge_visual_override_fields(key, Some(None), Some(None), Some(None));
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self
          .history
          .push(before, format!("Message {key} -> {}", kind.label()));
        Ok(true)
      }
    }
  }

  /// Updates `activate` / `deactivate` lifeline activation flags on a UML `sequence` message.
  pub fn set_seq_message_activation(
    &mut self,
    edge_key: &str,
    activate: bool,
    deactivate: bool,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let before = self.doc.clone();
    let updated = match &mut self.doc.diagram {
      Diagram::Sequence(seq) => {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        find_seq_message_mut(&mut seq.events, key, &mut pair_counts).map(|m| {
          let changed = m.activate != activate || m.deactivate != deactivate;
          m.activate = activate;
          m.deactivate = deactivate;
          changed
        })
      }
      _ => return Err("Activation flags are only supported on sequence diagrams.".to_owned()),
    };

    match updated {
      None => Err(format!("Sequence message '{key}' was not found.")),
      Some(false) => Ok(false),
      Some(true) => {
        if let Err(err) = self.rerender_from_doc(true) {
          self.doc = before;
          return Err(err);
        }
        self
          .history
          .push(before, format!("Toggle Activation on {key}"));
        Ok(true)
      }
    }
  }

  /// Updates the `/ action` field on a UML `state` transition while keeping states at 0px delta.
  pub fn set_state_transition_action(
    &mut self,
    edge_key: &str,
    action: Option<&str>,
  ) -> Result<bool, String> {
    self.flush_pending_history();
    let key = edge_key.trim();
    let next_action = action
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);

    let unchanged = match &self.doc.diagram {
      Diagram::State(sd) => find_edge_by_key(&sd.transitions, key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
      .ok_or_else(|| format!("State transition '{key}' was not found."))
      .map(|t| t.action == next_action)?,
      _ => return Err("Transition action is only supported on state diagrams.".to_owned()),
    };
    if unchanged {
      return Ok(false);
    }

    let before = self.doc.clone();
    self.pin_all_node_positions(false);
    if let Diagram::State(sd) = &mut self.doc.diagram
      && let Some(t) = find_edge_by_key_mut(&mut sd.transitions, key, |t| {
        (t.id.as_deref(), t.from.as_str(), t.to.as_str())
      })
    {
      t.action = next_action;
    }

    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("Edit Transition Action {key}"));
    Ok(true)
  }
}

pub(super) fn is_empty_edge_override(ov: &EdgeOverride) -> bool {
  ov.from_side.is_none()
    && ov.to_side.is_none()
    && ov.corridor.is_none()
    && ov.label_dx == 0.0
    && ov.label_dy == 0.0
    && ov.tone.is_none()
    && ov.color.is_none()
    && ov.animated.is_none()
    && ov.line_style.is_none()
    && ov.start_marker.is_none()
    && ov.end_marker.is_none()
    && ov.waypoints.is_empty()
}

fn class_relation_visual_defaults(
  kind: ClassRelationKind,
) -> (EdgeLineStyle, EdgeMarker, EdgeMarker) {
  match kind {
    ClassRelationKind::Inheritance => (
      EdgeLineStyle::Solid,
      EdgeMarker::None,
      EdgeMarker::HollowTriangle,
    ),
    ClassRelationKind::Realization => (
      EdgeLineStyle::Dashed,
      EdgeMarker::None,
      EdgeMarker::HollowTriangle,
    ),
    ClassRelationKind::Composition => (
      EdgeLineStyle::Solid,
      EdgeMarker::FilledDiamond,
      EdgeMarker::OpenArrow,
    ),
    ClassRelationKind::Aggregation => (
      EdgeLineStyle::Solid,
      EdgeMarker::HollowDiamond,
      EdgeMarker::OpenArrow,
    ),
    ClassRelationKind::Association => (
      EdgeLineStyle::Solid,
      EdgeMarker::None,
      EdgeMarker::OpenArrow,
    ),
    ClassRelationKind::Link => (EdgeLineStyle::Solid, EdgeMarker::None, EdgeMarker::None),
    ClassRelationKind::Dependency => (
      EdgeLineStyle::Dashed,
      EdgeMarker::None,
      EdgeMarker::OpenArrow,
    ),
  }
}

fn match_canonical_class_relation(
  line_style: EdgeLineStyle,
  start_marker: EdgeMarker,
  end_marker: EdgeMarker,
) -> Option<ClassRelationKind> {
  ClassRelationKind::ALL
    .into_iter()
    .find(|&k| class_relation_visual_defaults(k) == (line_style, start_marker, end_marker))
}

fn seq_message_visual_defaults(kind: MessageKind) -> (EdgeLineStyle, EdgeMarker, EdgeMarker) {
  match kind {
    MessageKind::Sync => (EdgeLineStyle::Solid, EdgeMarker::None, EdgeMarker::Arrow),
    MessageKind::Async => (
      EdgeLineStyle::Solid,
      EdgeMarker::None,
      EdgeMarker::OpenArrow,
    ),
    MessageKind::Return => (EdgeLineStyle::Dashed, EdgeMarker::None, EdgeMarker::Arrow),
    MessageKind::Error => (EdgeLineStyle::Dashed, EdgeMarker::None, EdgeMarker::Cross),
  }
}

fn match_canonical_seq_message(
  line_style: EdgeLineStyle,
  start_marker: EdgeMarker,
  end_marker: EdgeMarker,
) -> Option<MessageKind> {
  MessageKind::ALL
    .into_iter()
    .find(|&k| seq_message_visual_defaults(k) == (line_style, start_marker, end_marker))
}

fn generic_edge_visual_defaults(
  kind: EdgeKind,
  bidirectional: bool,
) -> (EdgeLineStyle, EdgeMarker, EdgeMarker) {
  let ls = match kind {
    EdgeKind::Main => EdgeLineStyle::Thick,
    EdgeKind::Normal => EdgeLineStyle::Solid,
    EdgeKind::Dashed | EdgeKind::Error => EdgeLineStyle::Dashed,
  };
  let start = if bidirectional {
    EdgeMarker::Arrow
  } else {
    EdgeMarker::None
  };
  (ls, start, EdgeMarker::Arrow)
}

#[allow(clippy::too_many_arguments)]
fn apply_generic_edge_visual(
  kind: &mut EdgeKind,
  bidirectional: Option<&mut bool>,
  line_style: EdgeLineStyle,
  start_marker: EdgeMarker,
  end_marker: EdgeMarker,
  ov_line: &mut Option<EdgeLineStyle>,
  ov_start: &mut Option<EdgeMarker>,
  ov_end: &mut Option<EdgeMarker>,
) {
  let supports_bidir = bidirectional.is_some();
  let canonical_markers = end_marker == EdgeMarker::Arrow
    && (start_marker == EdgeMarker::None || (supports_bidir && start_marker == EdgeMarker::Arrow));
  let canonical_line = matches!(
    line_style,
    EdgeLineStyle::Solid | EdgeLineStyle::Dashed | EdgeLineStyle::Thick
  );

  if canonical_markers && canonical_line {
    if let Some(bidir) = bidirectional {
      *bidir = start_marker == EdgeMarker::Arrow;
    }
    match line_style {
      EdgeLineStyle::Thick => *kind = EdgeKind::Main,
      EdgeLineStyle::Solid => *kind = EdgeKind::Normal,
      EdgeLineStyle::Dashed => {
        if *kind != EdgeKind::Error {
          *kind = EdgeKind::Dashed;
        }
      }
      EdgeLineStyle::Dotted => {}
    }
    return;
  }

  let cur_bidir = bidirectional.as_deref().copied().unwrap_or(false);
  let (def_l, def_s, def_e) = generic_edge_visual_defaults(*kind, cur_bidir);
  *ov_line = (line_style != def_l).then_some(line_style);
  *ov_start = (start_marker != def_s).then_some(start_marker);
  *ov_end = (end_marker != def_e).then_some(end_marker);
}

fn semantic_edge_visual_defaults(sem: &EdgeSemantics) -> (EdgeLineStyle, EdgeMarker, EdgeMarker) {
  match sem {
    EdgeSemantics::Class { kind, .. } => class_relation_visual_defaults(*kind),
    EdgeSemantics::Er {
      from_card,
      to_card,
      identifying,
    } => (
      if *identifying {
        EdgeLineStyle::Solid
      } else {
        EdgeLineStyle::Dashed
      },
      EdgeMarker::from_cardinality(*from_card),
      EdgeMarker::from_cardinality(*to_card),
    ),
    EdgeSemantics::Sequence { kind, .. } => seq_message_visual_defaults(*kind),
    EdgeSemantics::Flowchart {
      kind,
      bidirectional,
    }
    | EdgeSemantics::Arch {
      kind,
      bidirectional,
      ..
    }
    | EdgeSemantics::C4 {
      kind,
      bidirectional,
    } => generic_edge_visual_defaults(*kind, *bidirectional),
    EdgeSemantics::State { kind, .. }
    | EdgeSemantics::Mindmap { kind }
    | EdgeSemantics::Gantt { kind } => generic_edge_visual_defaults(*kind, false),
  }
}

fn describe_edge_visual_badge(
  sem: &EdgeSemantics,
  line_style: EdgeLineStyle,
  start_marker: EdgeMarker,
  end_marker: EdgeMarker,
  has_visual_override: bool,
) -> String {
  match sem {
    EdgeSemantics::Class { kind, .. } => {
      if !has_visual_override {
        format!("UML · {}", kind.label())
      } else if let Some(rev) = match_canonical_class_relation(line_style, end_marker, start_marker)
      {
        format!("UML · {} (Reversed)", rev.label())
      } else {
        "UML · Custom".to_owned()
      }
    }
    EdgeSemantics::Er {
      from_card,
      to_card,
      identifying,
    } => {
      if !has_visual_override {
        format!(
          "ER · {}:{} · {}",
          from_card.label(),
          to_card.label(),
          if *identifying { "Solid" } else { "Dashed" }
        )
      } else {
        "ER · Custom".to_owned()
      }
    }
    EdgeSemantics::Sequence { kind, .. } => {
      if !has_visual_override {
        format!("Sequence · {}", kind.label())
      } else {
        "Sequence · Custom".to_owned()
      }
    }
    EdgeSemantics::Flowchart {
      kind,
      bidirectional,
    }
    | EdgeSemantics::Arch {
      kind,
      bidirectional,
      ..
    }
    | EdgeSemantics::C4 {
      kind,
      bidirectional,
    } => {
      if !has_visual_override {
        if *bidirectional {
          format!("{} · Bidirectional", kind.label())
        } else {
          kind.label().to_owned()
        }
      } else {
        format!("{} · Custom", line_style.label())
      }
    }
    EdgeSemantics::State { kind, .. }
    | EdgeSemantics::Mindmap { kind }
    | EdgeSemantics::Gantt { kind } => {
      if !has_visual_override {
        kind.label().to_owned()
      } else {
        format!("{} · Custom", line_style.label())
      }
    }
  }
}
