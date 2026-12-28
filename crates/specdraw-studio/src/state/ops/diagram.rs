//! Diagram-level layout/axis configuration and one-click atomic Auto-Fix (`fix_document`).

use specdraw_core::ir::{FixAction, fix_document};

use super::super::*;

impl StudioWorkspace {
  /// Changes the C4 abstraction zoom level (`Context`/`Container`/`Component`).
  pub fn set_c4_level(&mut self, level: C4Level) -> Result<bool, String> {
    self.flush_pending_history();
    let current = match &self.doc.diagram {
      Diagram::C4(c4) => c4.level,
      _ => return Err("C4 level is only supported on C4 diagrams.".to_owned()),
    };
    if current == level {
      return Ok(false);
    }
    let before = self.doc.clone();
    if let Diagram::C4(c4) = &mut self.doc.diagram {
      c4.level = level;
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("C4 Level -> {}", level.label()));
    Ok(true)
  }

  /// Changes the time-axis tick granularity (`Auto`/`Day`/`Week`/`Month`/`Quarter`) on a Gantt diagram.
  pub fn set_gantt_tick_unit(&mut self, tick_unit: GanttTickUnit) -> Result<bool, String> {
    self.flush_pending_history();
    let current = match &self.doc.diagram {
      Diagram::Gantt(gantt) => gantt.tick_unit,
      _ => return Err("Time-axis scale is only supported on Gantt diagrams.".to_owned()),
    };
    if current == tick_unit {
      return Ok(false);
    }
    let before = self.doc.clone();
    if let Diagram::Gantt(gantt) = &mut self.doc.diagram {
      gantt.tick_unit = tick_unit;
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("Gantt Axis -> {}", tick_unit.label()));
    Ok(true)
  }

  /// Sets or clears the vertical `today` baseline date (`YYYY-MM-DD`) on a Gantt diagram.
  pub fn set_gantt_today(&mut self, today: Option<&str>) -> Result<bool, String> {
    self.flush_pending_history();
    let next_today = today
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_owned);
    if let Some(d) = next_today.as_deref()
      && specdraw_core::ir::gantt_time::CivilDate::parse_iso(d).is_none()
    {
      return Err(format!("Invalid today date '{d}'; expected YYYY-MM-DD."));
    }
    let current = match &self.doc.diagram {
      Diagram::Gantt(gantt) => gantt.today.clone(),
      _ => return Err("Today marker is only supported on Gantt diagrams.".to_owned()),
    };
    if current == next_today {
      return Ok(false);
    }
    let before = self.doc.clone();
    if let Diagram::Gantt(gantt) = &mut self.doc.diagram {
      gantt.today = next_today;
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(before, "Update Gantt Today Marker");
    Ok(true)
  }

  /// Reads the document-level layout configuration for the active diagram kind.
  #[must_use]
  pub fn diagram_layout_config(&self) -> DiagramLayoutConfig {
    match &self.doc.diagram {
      Diagram::Flowchart(flow) => DiagramLayoutConfig::Direction(flow.direction),
      Diagram::Class(cd) => DiagramLayoutConfig::Direction(cd.direction),
      Diagram::Er(er) => DiagramLayoutConfig::Direction(er.direction),
      Diagram::State(sd) => DiagramLayoutConfig::Direction(sd.direction),
      Diagram::C4(c4) => DiagramLayoutConfig::C4 {
        level: c4.level,
        direction: c4.direction,
      },
      Diagram::Gantt(gantt) => DiagramLayoutConfig::Gantt {
        tick_unit: gantt.tick_unit,
        today: gantt.today.clone(),
      },
      Diagram::Mindmap(mm) => DiagramLayoutConfig::MindmapLayout(mm.layout),
      Diagram::Sequence(seq) => DiagramLayoutConfig::SequenceAutonumber(seq.autonumber),
      Diagram::Arch(_) => DiagramLayoutConfig::ArchFixed,
    }
  }

  /// Changes the primary growth direction (`TB`/`LR`/`BT`/`RL`) on layered diagrams
  /// (`flowchart`, `class`, `er`, `state`, `c4`), clearing stale positional pins in the same
  /// atomic Undo snapshot so the new direction takes effect immediately.
  pub fn set_diagram_direction(&mut self, dir: FlowDirection) -> Result<bool, String> {
    self.flush_pending_history();
    let current = match &self.doc.diagram {
      Diagram::Flowchart(flow) => flow.direction,
      Diagram::Class(cd) => cd.direction,
      Diagram::Er(er) => er.direction,
      Diagram::State(sd) => sd.direction,
      Diagram::C4(c4) => c4.direction,
      _ => {
        return Err(
          "Direction switching is only supported on flowchart, class, ER, state, and C4 diagrams."
            .to_owned(),
        );
      }
    };
    if current == dir {
      return Ok(false);
    }
    let before = self.doc.clone();
    match &mut self.doc.diagram {
      Diagram::Flowchart(flow) => flow.direction = dir,
      Diagram::Class(cd) => cd.direction = dir,
      Diagram::Er(er) => er.direction = dir,
      Diagram::State(sd) => sd.direction = dir,
      Diagram::C4(c4) => c4.direction = dir,
      _ => {}
    }
    self.clear_positional_overrides_in_place();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("Layout Direction -> {}", dir.short_label()));
    Ok(true)
  }

  /// Changes the growth layout (`Balanced`/`Right`/`Left`) of a `mindmap` diagram,
  /// clearing stale positional pins in the same atomic Undo snapshot.
  pub fn set_mindmap_layout(&mut self, layout: MindmapLayout) -> Result<bool, String> {
    self.flush_pending_history();
    let current = match &self.doc.diagram {
      Diagram::Mindmap(mm) => mm.layout,
      _ => return Err("Mindmap layout is only supported on mindmaps.".to_owned()),
    };
    if current == layout {
      return Ok(false);
    }
    let before = self.doc.clone();
    if let Diagram::Mindmap(mm) = &mut self.doc.diagram {
      mm.layout = layout;
    }
    self.clear_positional_overrides_in_place();
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("Mindmap Layout -> {}", layout.label()));
    Ok(true)
  }

  /// Toggles automatic message numbering (`autonumber`) on a UML `sequence` diagram.
  pub fn set_sequence_autonumber(&mut self, autonumber: bool) -> Result<bool, String> {
    self.flush_pending_history();
    let current = match &self.doc.diagram {
      Diagram::Sequence(seq) => seq.autonumber,
      _ => return Err("Autonumber is only supported on sequence diagrams.".to_owned()),
    };
    if current == autonumber {
      return Ok(false);
    }
    let before = self.doc.clone();
    if let Diagram::Sequence(seq) = &mut self.doc.diagram {
      seq.autonumber = autonumber;
    }
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self.history.push(
      before,
      format!(
        "Sequence Autonumber {}",
        if autonumber { "On" } else { "Off" }
      ),
    );
    Ok(true)
  }

  /// Applies deterministic lossless safe fixes (`ORPHAN_OVERRIDE`, `DUPLICATE_EDGE`,
  /// `ASPECT_RATIO_OUT_OF_RANGE`) via [`specdraw_core::ir::fix_document`] as a single
  /// atomic Undo step.
  pub fn auto_fix_document(&mut self) -> Result<Vec<FixAction>, String> {
    self.flush_pending_history();
    let result = fix_document(&mut self.engine, &self.doc);
    if !result.changed {
      return Ok(Vec::new());
    }
    let before = self.doc.clone();
    self.doc = result.document;
    if let Err(err) = self.rerender_from_doc(true) {
      self.doc = before;
      return Err(err);
    }
    self
      .history
      .push(before, format!("Auto-Fix ({})", result.applied_fixes.len()));
    Ok(result.applied_fixes)
  }
}
