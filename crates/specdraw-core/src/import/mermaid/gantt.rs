//! Mermaid `gantt` parser -> canonical SpecDraw IR v0.1 `GanttDiagram`.
//!
//! Supports mainstream Mermaid `gantt` syntax:
//! - `title <text>`
//! - `dateFormat <YYYY-MM-DD | YYYY/MM/DD | YYYY.MM.DD | DD-MM-YYYY | MM/DD/YYYY>`
//! - `axisFormat <strftime>` and `tickInterval <n><day|week|month>`
//! - `todayMarker ...`, `excludes ...`, `includes ...`, `weekday ...`, `weekend ...`
//! - `section <title>`
//! - `<Task Label> : [done|active|crit|milestone|vert, ...] [taskId,] [startDate | after id1 [id2...],] [endDate | <N><d|w|m|h> | until id]`

use std::collections::HashSet;

use crate::ir::gantt_time::{CivilDate, parse_duration_days};
use crate::ir::{
  CanvasConfig, Diagram, Document, GanttDiagram, GanttSection, GanttTask, GanttTaskStatus,
  GanttTickUnit, Meta, Overrides, ThemeConfig, default_ir_version,
};

use super::{
  GROUP_TONES, ImportError, ImportWarning, MermaidImportOptions, MermaidImportResult, MermaidKind,
  SourceLine, sanitize_id, slugify, strip_prefix_ci, unquote_label,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MermaidDateFormat {
  YmdDash,
  YmdSlash,
  YmdDot,
  DmyDash,
  MdySlash,
}

impl MermaidDateFormat {
  fn parse_spec(spec: &str) -> Option<Self> {
    let norm = spec.trim().to_ascii_uppercase();
    match norm.as_str() {
      "YYYY-MM-DD" | "YYYY-M-D" => Some(Self::YmdDash),
      "YYYY/MM/DD" | "YYYY/M/D" => Some(Self::YmdSlash),
      "YYYY.MM.DD" | "YYYY.M.D" => Some(Self::YmdDot),
      "DD-MM-YYYY" | "D-M-YYYY" => Some(Self::DmyDash),
      "MM/DD/YYYY" | "M/D/YYYY" => Some(Self::MdySlash),
      _ => None,
    }
  }

  fn parse_date(self, raw: &str) -> Option<CivilDate> {
    let trimmed = raw.trim();
    if let Some(iso) = CivilDate::parse_iso(trimmed) {
      return Some(iso);
    }
    let sep = match self {
      Self::YmdDash | Self::DmyDash => '-',
      Self::YmdSlash | Self::MdySlash => '/',
      Self::YmdDot => '.',
    };
    let parts: Vec<&str> = trimmed.split(sep).collect();
    if parts.len() != 3
      || !parts
        .iter()
        .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    {
      return None;
    }
    let (y_s, m_s, d_s) = match self {
      Self::YmdDash | Self::YmdSlash | Self::YmdDot => (parts[0], parts[1], parts[2]),
      Self::DmyDash => (parts[2], parts[1], parts[0]),
      Self::MdySlash => (parts[2], parts[0], parts[1]),
    };
    let year = y_s.parse::<i32>().ok()?;
    let month = m_s.parse::<u8>().ok()?;
    let day = d_s.parse::<u8>().ok()?;
    CivilDate::new(year, month, day)
  }
}

pub(super) fn parse_gantt(
  body: &[SourceLine],
  frontmatter_title: Option<String>,
  options: &MermaidImportOptions,
) -> Result<MermaidImportResult, ImportError> {
  let mut warnings = Vec::new();
  let mut directive_title: Option<String> = None;
  let mut date_fmt = MermaidDateFormat::YmdDash;
  let mut tick_unit = GanttTickUnit::Auto;
  let mut sections: Vec<GanttSection> = Vec::new();
  let mut tasks: Vec<GanttTask> = Vec::new();
  let mut used_ids: HashSet<String> = HashSet::new();
  let mut current_section: Option<String> = None;
  let mut seq = 0usize;

  for line in body {
    let text = line.text.trim();
    if text.is_empty() {
      continue;
    }

    if let Some(rest) = strip_prefix_ci(text, "title ") {
      let t = unquote_label(rest);
      if !t.is_empty() {
        directive_title = Some(t);
      }
      continue;
    }
    if let Some(rest) = strip_prefix_ci(text, "dateformat ") {
      if let Some(parsed) = MermaidDateFormat::parse_spec(rest) {
        date_fmt = parsed;
      } else {
        warnings.push(ImportWarning::new(
          line.line_no,
          "UNSUPPORTED_DATE_FORMAT",
          format!(
            "Unrecognized Mermaid dateFormat '{}'; falling back to YYYY-MM-DD",
            rest.trim()
          ),
        ));
      }
      continue;
    }
    if let Some(rest) = strip_prefix_ci(text, "axisformat ") {
      let fmt = rest.trim();
      if fmt.contains("%d") || fmt.contains("%e") {
        tick_unit = GanttTickUnit::Auto;
      } else if fmt.contains("%W") || fmt.contains("%V") {
        tick_unit = GanttTickUnit::Week;
      } else if fmt.contains("%b") || fmt.contains("%B") || fmt.contains("%m") {
        tick_unit = GanttTickUnit::Month;
      } else if fmt.contains("%Y") {
        tick_unit = GanttTickUnit::Quarter;
      }
      continue;
    }
    if let Some(rest) = strip_prefix_ci(text, "tickinterval ") {
      let lower = rest.trim().to_ascii_lowercase();
      if lower.contains("day") {
        tick_unit = GanttTickUnit::Day;
      } else if lower.contains("week") {
        tick_unit = GanttTickUnit::Week;
      } else if lower.contains("month") {
        tick_unit = GanttTickUnit::Month;
      }
      continue;
    }
    if strip_prefix_ci(text, "todaymarker").is_some()
      || strip_prefix_ci(text, "excludes ").is_some()
      || strip_prefix_ci(text, "includes ").is_some()
      || strip_prefix_ci(text, "weekday ").is_some()
      || strip_prefix_ci(text, "weekend ").is_some()
      || strip_prefix_ci(text, "accTitle:").is_some()
      || strip_prefix_ci(text, "accDescr:").is_some()
    {
      continue;
    }
    if strip_prefix_ci(text, "click ").is_some() {
      warnings.push(ImportWarning::new(
        line.line_no,
        "SKIPPED_CLICK_DIRECTIVE",
        "Skipped interactive Mermaid `click` directive (not represented in static IR).",
      ));
      continue;
    }
    if let Some(rest) = strip_prefix_ci(text, "section ") {
      let sec_title = unquote_label(rest);
      if sec_title.is_empty() {
        continue;
      }
      let base_id = format!("sec_{}", sanitize_id(&sec_title, "section", &mut seq));
      let sec_id = make_unique_id(&base_id, &mut used_ids);
      let tone = GROUP_TONES[sections.len() % GROUP_TONES.len()];
      sections.push(GanttSection {
        id: sec_id.clone(),
        title: sec_title,
        tone: Some(tone),
      });
      current_section = Some(sec_id);
      continue;
    }

    // Parse task line: `<Label> : <comma-separated metadata>`
    if let Some((raw_label, raw_meta)) = split_task_label_and_meta(text) {
      let label = unquote_label(raw_label);
      if label.is_empty() {
        warnings.push(ImportWarning::new(
          line.line_no,
          "SKIPPED_EMPTY_TASK",
          "Skipped Gantt task with empty label.",
        ));
        continue;
      }
      let tokens: Vec<&str> = raw_meta
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

      let mut is_done = false;
      let mut is_active = false;
      let mut is_crit = false;
      let mut is_milestone = false;
      let mut explicit_id: Option<String> = None;
      let mut start: Option<String> = None;
      let mut end: Option<String> = None;
      let mut duration: Option<String> = None;
      let mut after: Vec<String> = Vec::new();

      for tok in tokens {
        let lower = tok.to_ascii_lowercase();
        match lower.as_str() {
          "done" => {
            is_done = true;
            continue;
          }
          "active" => {
            is_active = true;
            continue;
          }
          "crit" | "critical" => {
            is_crit = true;
            continue;
          }
          "milestone" | "vert" => {
            is_milestone = true;
            continue;
          }
          _ => {}
        }

        if let Some(after_rest) = strip_prefix_ci(tok, "after ") {
          for dep_raw in after_rest.split_whitespace() {
            let clean = sanitize_id(dep_raw, "task", &mut seq);
            if !clean.is_empty() && !after.contains(&clean) {
              after.push(clean);
            }
          }
          continue;
        }
        if strip_prefix_ci(tok, "until ").is_some() {
          // Mermaid `until <id>` is informational; fallback duration keeps chart clean.
          continue;
        }

        if let Some(date) = date_fmt.parse_date(tok) {
          let iso = date.format_iso();
          if start.is_none() && after.is_empty() {
            start = Some(iso);
          } else if end.is_none() {
            end = Some(iso);
          }
          continue;
        }

        if parse_duration_days(tok).is_some() {
          duration = Some(tok.to_ascii_lowercase());
          continue;
        }

        // First remaining plain identifier token is the Mermaid task ID.
        if explicit_id.is_none() && !tok.contains(' ') {
          explicit_id = Some(sanitize_id(tok, "task", &mut seq));
        }
      }

      let raw_id = explicit_id.unwrap_or_else(|| {
        seq += 1;
        format!("t{seq}")
      });
      let task_id = make_unique_id(&raw_id, &mut used_ids);

      let status = if is_milestone {
        GanttTaskStatus::Milestone
      } else if is_crit {
        GanttTaskStatus::Critical
      } else if is_done {
        GanttTaskStatus::Done
      } else if is_active {
        GanttTaskStatus::Active
      } else {
        GanttTaskStatus::Planned
      };

      let tone = if is_milestone && is_crit {
        Some(crate::ir::Tone::Red)
      } else {
        None
      };
      let progress = if is_done && !is_milestone {
        Some(100)
      } else {
        None
      };

      tasks.push(GanttTask {
        id: task_id,
        label,
        section: current_section.clone(),
        start,
        end,
        duration,
        after,
        status,
        progress,
        owner: None,
        tone,
      });
    } else {
      warnings.push(ImportWarning::new(
        line.line_no,
        "UNRECOGNIZED_GANTT_LINE",
        format!("Skipped unrecognized Mermaid gantt statement: '{text}'"),
      ));
    }
  }

  if tasks.is_empty() {
    return Err(ImportError::ParseError {
      line: body.first().map_or(1, |l| l.line_no),
      message: "no tasks or milestones found in Mermaid gantt diagram".into(),
    });
  }

  // Prune any dangling `after` references that did not resolve to a parsed task id.
  let valid_task_ids: HashSet<String> = tasks.iter().map(|t| t.id.clone()).collect();
  for task in &mut tasks {
    let orig_len = task.after.len();
    task
      .after
      .retain(|dep| dep != &task.id && valid_task_ids.contains(dep));
    if task.after.len() < orig_len {
      warnings.push(ImportWarning::new(
        1,
        "PRUNED_UNKNOWN_AFTER",
        format!(
          "Removed unknown `after` task reference(s) on Gantt task '{}'.",
          task.id
        ),
      ));
    }
  }

  let title = options
    .title
    .clone()
    .or(frontmatter_title)
    .or(directive_title)
    .unwrap_or_else(|| "Imported Gantt Roadmap".to_owned());
  let slug = options
    .slug
    .clone()
    .unwrap_or_else(|| slugify(&title, "mermaid-gantt"));

  let doc = Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some("Imported from Mermaid gantt".to_owned()),
      domain: None,
      stack: String::new(),
      caption: None,
      alt: None,
      forbidden: Vec::new(),
    },
    theme: ThemeConfig {
      preset: options.theme,
      ..ThemeConfig::default()
    },
    canvas: CanvasConfig::default(),
    diagram: Diagram::Gantt(GanttDiagram {
      today: None,
      tick_unit,
      sections,
      tasks,
      dependencies: Vec::new(),
    }),
    overrides: Overrides::default(),
  };

  Ok(MermaidImportResult {
    document: doc,
    source_kind: MermaidKind::Gantt,
    warnings,
  })
}

fn split_task_label_and_meta(line: &str) -> Option<(&str, &str)> {
  // Split at the first `:` outside quotes.
  let bytes = line.as_bytes();
  let mut in_quotes = false;
  for (i, &b) in bytes.iter().enumerate() {
    if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
      in_quotes = !in_quotes;
    } else if !in_quotes && b == b':' {
      let left = line[..i].trim();
      let right = line[i + 1..].trim();
      if !left.is_empty() {
        return Some((left, right));
      }
      return None;
    }
  }
  None
}

fn make_unique_id(base: &str, used: &mut HashSet<String>) -> String {
  if used.insert(base.to_owned()) {
    return base.to_owned();
  }
  let mut suffix = 2usize;
  loop {
    let candidate = format!("{base}_{suffix}");
    if used.insert(candidate.clone()) {
      return candidate;
    }
    suffix += 1;
  }
}
