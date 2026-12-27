//! Deterministic lossless auto-fixer (`fix_document`) for safe, verifiable IR repairs.
//!
//! Only applies repairs guaranteed never to drop user intent or increase lint errors:
//! 1. Prunes stale `overrides.nodes` / `overrides.edges` (`ORPHAN_OVERRIDE`).
//! 2. Removes exact redundant duplicate parallel edges (`DUPLICATE_EDGE`).
//! 3. Balances `ASPECT_RATIO_OUT_OF_RANGE` warnings by flipping `direction` (`tb <-> lr`)
//!    or tightening overly wide default `arch` `canvas.width` — accepting a layout candidate
//!    **only** when verified by `Engine::validate` not to increase `error_count` and to move
//!    aspect ratio strictly closer to `0.45..=2.60`.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::diagnostics::{DiagnosticCode, ValidationReport};
use crate::ir::{Diagram, Document, FlowDirection, deterministic_edge_key};
use crate::render::Engine;

const RECOMMENDED_MIN_ASPECT: f64 = 0.45;
const RECOMMENDED_MAX_ASPECT: f64 = 2.60;

/// A single deterministic repair applied by [`fix_document`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FixAction {
  pub code: DiagnosticCode,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub target_id: Option<String>,
  pub description: String,
}

/// Output returned by [`fix_document`], including the repaired document, applied fix list,
/// and final post-fix [`ValidationReport`].
#[derive(Debug, Clone)]
pub struct FixResult {
  pub document: Document,
  pub changed: bool,
  pub applied_fixes: Vec<FixAction>,
  pub report: ValidationReport,
}

/// Runs deterministic, lossless safe fixes against `doc` and returns the repaired document
/// together with its final post-fix [`ValidationReport`].
#[must_use]
pub fn fix_document(engine: &mut Engine, doc: &Document) -> FixResult {
  let mut fixed = doc.clone();
  let mut applied = Vec::new();

  // 1. Prune orphan overrides (`ORPHAN_OVERRIDE`).
  for key in fixed.prune_orphan_overrides() {
    applied.push(FixAction {
      code: DiagnosticCode::OrphanOverride,
      target_id: Some(key.clone()),
      description: format!("Pruned stale override entry '{key}'."),
    });
  }

  // 2. Deduplicate exact redundant parallel edges (`DUPLICATE_EDGE`).
  deduplicate_exact_parallel_edges(&mut fixed, &mut applied);

  // 3. Validate once; if `ASPECT_RATIO_OUT_OF_RANGE` is present, test safe balancing candidates.
  let mut report = engine.validate(&fixed);
  if report
    .diagnostics
    .iter()
    .any(|d| d.code == DiagnosticCode::AspectRatioOutOfRange)
    && let Some((candidate_doc, candidate_report, action)) =
      try_fix_aspect_ratio(engine, &fixed, &report)
  {
    fixed = candidate_doc;
    report = candidate_report;
    applied.push(action);
  }

  let changed = !applied.is_empty();
  FixResult {
    document: fixed,
    changed,
    applied_fixes: applied,
    report,
  }
}

fn normalize_label(label: Option<&str>) -> String {
  label
    .map(|s| {
      s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
    })
    .unwrap_or_default()
}

fn next_occ(
  counts: &mut HashMap<(String, String), usize>,
  from: &str,
  to: &str,
  has_explicit_id: bool,
) -> usize {
  if has_explicit_id {
    return 0;
  }
  let entry = counts.entry((from.to_owned(), to.to_owned())).or_insert(0);
  let idx = *entry;
  *entry += 1;
  idx
}

fn deduplicate_vec<T, F>(items: &mut Vec<T>, mut key_fn: F, applied: &mut Vec<FixAction>)
where
  F: FnMut(&T) -> (Option<&str>, &str, &str, String),
{
  let mut seen: HashSet<(String, String, String)> = HashSet::new();
  let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
  let mut kept = Vec::with_capacity(items.len());

  for item in items.drain(..) {
    let (explicit_id, from, to, sig) = key_fn(&item);
    let occ = next_occ(&mut pair_counts, from, to, explicit_id.is_some());
    let edge_key = deterministic_edge_key(explicit_id, from, to, occ);
    let dedup_tuple = (from.to_owned(), to.to_owned(), sig);
    if seen.insert(dedup_tuple) {
      kept.push(item);
    } else {
      applied.push(FixAction {
        code: DiagnosticCode::DuplicateEdge,
        target_id: Some(edge_key.clone()),
        description: format!("Removed exact duplicate parallel edge '{edge_key}'."),
      });
    }
  }
  *items = kept;
}

fn deduplicate_exact_parallel_edges(doc: &mut Document, applied: &mut Vec<FixAction>) {
  match &mut doc.diagram {
    Diagram::Arch(arch) => deduplicate_vec(
      &mut arch.edges,
      |e| {
        (
          e.id.as_deref(),
          e.from.as_str(),
          e.to.as_str(),
          normalize_label(e.label.as_deref()),
        )
      },
      applied,
    ),
    Diagram::Flowchart(flow) => deduplicate_vec(
      &mut flow.edges,
      |e| {
        (
          e.id.as_deref(),
          e.from.as_str(),
          e.to.as_str(),
          normalize_label(e.label.as_deref()),
        )
      },
      applied,
    ),
    Diagram::Class(class) => deduplicate_vec(
      &mut class.relations,
      |r| {
        (
          r.id.as_deref(),
          r.from.as_str(),
          r.to.as_str(),
          format!("{:?}:{}", r.kind, normalize_label(r.label.as_deref())),
        )
      },
      applied,
    ),
    Diagram::Er(er) => deduplicate_vec(
      &mut er.relations,
      |r| {
        (
          r.id.as_deref(),
          r.from.as_str(),
          r.to.as_str(),
          format!(
            "{:?}:{:?}:{}",
            r.from_card,
            r.to_card,
            normalize_label(r.label.as_deref())
          ),
        )
      },
      applied,
    ),
    Diagram::State(state) => deduplicate_vec(
      &mut state.transitions,
      |t| {
        (
          t.id.as_deref(),
          t.from.as_str(),
          t.to.as_str(),
          normalize_label(t.formatted_label().as_deref()),
        )
      },
      applied,
    ),
    Diagram::C4(c4) => deduplicate_vec(
      &mut c4.relations,
      |r| {
        (
          r.id.as_deref(),
          r.from.as_str(),
          r.to.as_str(),
          normalize_label(r.formatted_label().as_deref()),
        )
      },
      applied,
    ),
    Diagram::Mindmap(mm) => deduplicate_vec(
      &mut mm.relations,
      |r| {
        (
          r.id.as_deref(),
          r.from.as_str(),
          r.to.as_str(),
          normalize_label(r.label.as_deref()),
        )
      },
      applied,
    ),
    Diagram::Gantt(gantt) => deduplicate_vec(
      &mut gantt.dependencies,
      |d| {
        (
          d.id.as_deref(),
          d.from.as_str(),
          d.to.as_str(),
          normalize_label(d.label.as_deref()),
        )
      },
      applied,
    ),
    Diagram::Sequence(_) => {}
  }
}

fn aspect_distance_to_recommended(ratio: f64) -> f64 {
  if ratio < RECOMMENDED_MIN_ASPECT {
    RECOMMENDED_MIN_ASPECT / ratio.max(1e-6) - 1.0
  } else if ratio > RECOMMENDED_MAX_ASPECT {
    ratio / RECOMMENDED_MAX_ASPECT - 1.0
  } else {
    0.0
  }
}

fn flipped_direction(dir: FlowDirection) -> FlowDirection {
  match dir {
    FlowDirection::Tb | FlowDirection::Bt => FlowDirection::Lr,
    FlowDirection::Lr | FlowDirection::Rl => FlowDirection::Tb,
  }
}

fn diagram_direction_mut(diagram: &mut Diagram) -> Option<&mut FlowDirection> {
  match diagram {
    Diagram::Flowchart(f) => Some(&mut f.direction),
    Diagram::Class(c) => Some(&mut c.direction),
    Diagram::Er(e) => Some(&mut e.direction),
    Diagram::State(s) => Some(&mut s.direction),
    Diagram::C4(c) => Some(&mut c.direction),
    Diagram::Arch(_) | Diagram::Mindmap(_) | Diagram::Sequence(_) | Diagram::Gantt(_) => None,
  }
}

fn try_fix_aspect_ratio(
  engine: &mut Engine,
  doc: &Document,
  before: &ValidationReport,
) -> Option<(Document, ValidationReport, FixAction)> {
  let before_ratio = before.metrics.aspect_ratio?;
  let before_dist = aspect_distance_to_recommended(before_ratio);
  if before_dist <= 0.0 {
    return None;
  }

  // Case A: Directed graph diagrams — try flipping `tb <-> lr`.
  if matches!(
    doc.diagram,
    Diagram::Flowchart(_) | Diagram::Class(_) | Diagram::Er(_) | Diagram::State(_) | Diagram::C4(_)
  ) {
    let mut candidate = doc.clone();
    let (old_dir, new_dir) = {
      let dir_slot = diagram_direction_mut(&mut candidate.diagram)?;
      let old = *dir_slot;
      let next = flipped_direction(old);
      *dir_slot = next;
      (old, next)
    };
    let cand_report = engine.validate(&candidate);
    if cand_report.error_count <= before.error_count
      && let Some(cand_ratio) = cand_report.metrics.aspect_ratio
    {
      let cand_dist = aspect_distance_to_recommended(cand_ratio);
      if cand_dist < before_dist {
        return Some((
          candidate,
          cand_report,
          FixAction {
            code: DiagnosticCode::AspectRatioOutOfRange,
            target_id: None,
            description: format!(
              "Flipped diagram.direction from '{}' to '{}' (aspect ratio {:.2} -> {:.2}).",
              old_dir.as_str(),
              new_dir.as_str(),
              before_ratio,
              cand_ratio
            ),
          },
        ));
      }
    }
    return None;
  }

  // Case B: Overly wide `arch` diagram — safely tighten default/wide `canvas.width`
  // only if no `TEXT_OVERFLOW` or other errors are introduced.
  if matches!(doc.diagram, Diagram::Arch(_)) && before_ratio > RECOMMENDED_MAX_ASPECT {
    let cur_w = doc
      .canvas
      .width
      .or(before.metrics.canvas_width)
      .unwrap_or(1440);
    let mut best: Option<(Document, ValidationReport, u32, f64, f64)> = None;
    for target_w in [1160_u32, 1080, 960] {
      if target_w >= cur_w {
        continue;
      }
      let mut candidate = doc.clone();
      candidate.canvas.width = Some(target_w);
      let cand_report = engine.validate(&candidate);
      if cand_report.error_count > before.error_count {
        continue;
      }
      if let Some(cand_ratio) = cand_report.metrics.aspect_ratio {
        let cand_dist = aspect_distance_to_recommended(cand_ratio);
        if cand_dist < before_dist {
          let better = match &best {
            None => true,
            Some((_, _, _, best_dist, _)) => cand_dist < *best_dist,
          };
          if better {
            best = Some((candidate, cand_report, target_w, cand_dist, cand_ratio));
            if cand_dist == 0.0 {
              break;
            }
          }
        }
      }
    }
    if let Some((candidate, cand_report, target_w, _, cand_ratio)) = best {
      return Some((
        candidate,
        cand_report,
        FixAction {
          code: DiagnosticCode::AspectRatioOutOfRange,
          target_id: None,
          description: format!(
            "Tightened canvas.width from {cur_w}px to {target_w}px (aspect ratio {:.2} -> {:.2}).",
            before_ratio, cand_ratio
          ),
        },
      ));
    }
  }

  None
}

#[cfg(all(test, feature = "bundled-fonts"))]
mod tests {
  use super::*;
  use crate::ir::Document;

  #[test]
  fn fix_document_prunes_orphans_deduplicates_edges_and_balances_aspect_ratio() {
    let mut engine = Engine::bundled();

    // Linear 6-node LR flowchart triggers ASPECT_RATIO_OUT_OF_RANGE, plus duplicate edge & orphan override.
    let broken_yaml = r#"
version: "0.1"
meta:
  slug: "autofix-demo"
  title: "Wide Pipeline"
diagram:
  kind: "flowchart"
  direction: "lr"
  nodes:
    - { id: "n1", label: "Ingest", shape: "start" }
    - { id: "n2", label: "Parse" }
    - { id: "n3", label: "Validate" }
    - { id: "n4", label: "Enrich" }
    - { id: "n5", label: "Persist", shape: "database" }
    - { id: "n6", label: "Complete", shape: "end" }
  edges:
    - { from: "n1", to: "n2", label: "raw", kind: "main" }
    - { from: "n1", to: "n2", label: "  RAW  " }
    - { from: "n2", to: "n3", kind: "main" }
    - { from: "n3", to: "n4", kind: "main" }
    - { from: "n4", to: "n5", kind: "main" }
    - { from: "n5", to: "n6", kind: "main" }
overrides:
  nodes:
    deleted_ghost: { dx: 16 }
"#;
    let doc = Document::from_yaml(broken_yaml).expect("parse broken");
    let before = engine.validate(&doc);
    assert!(
      before
        .diagnostics
        .iter()
        .any(|d| d.code == DiagnosticCode::OrphanOverride)
    );
    assert!(
      before
        .diagnostics
        .iter()
        .any(|d| d.code == DiagnosticCode::DuplicateEdge)
    );
    assert!(
      before
        .diagnostics
        .iter()
        .any(|d| d.code == DiagnosticCode::AspectRatioOutOfRange)
    );

    let res = fix_document(&mut engine, &doc);
    assert!(res.changed);
    assert!(
      res
        .applied_fixes
        .iter()
        .any(|a| a.code == DiagnosticCode::OrphanOverride)
    );
    assert!(
      res
        .applied_fixes
        .iter()
        .any(|a| a.code == DiagnosticCode::DuplicateEdge)
    );
    assert!(
      res
        .applied_fixes
        .iter()
        .any(|a| a.code == DiagnosticCode::AspectRatioOutOfRange)
    );
    assert!(
      res.report.ok,
      "post-fix errors: {:?}",
      res.report.diagnostics
    );
    assert_eq!(
      res.report.warning_count, 0,
      "post-fix warnings should be 0, got: {:?}",
      res.report.diagnostics
    );

    // Running `fix_document` a second time is strictly idempotent (`changed == false`).
    let second = fix_document(&mut engine, &res.document);
    assert!(!second.changed);
    assert!(second.applied_fixes.is_empty());
  }

  #[test]
  fn fix_document_tightens_wide_two_layer_arch_without_introducing_text_overflow() {
    let mut engine = Engine::bundled();
    let wide_arch = r#"
version: "0.1"
meta:
  slug: "wide-arch"
  title: "Compact Two-Tier Stack"
canvas:
  width: 1600
diagram:
  kind: "arch"
  layers:
    - id: "top"
      name: "Edge"
      tone: "blue"
      nodes:
        - { id: "gw", title: "API Gateway", col: 3.0, span: 6.0 }
    - id: "bot"
      name: "Data"
      tone: "green"
      nodes:
        - { id: "db", title: "Primary DB", shape: "database", col: 3.0, span: 6.0 }
  edges:
    - { from: "gw", to: "db", label: "SQL", kind: "main" }
"#;
    let doc = Document::from_yaml(wide_arch).expect("parse wide arch");
    let before = engine.validate(&doc);
    assert!(
      before
        .diagnostics
        .iter()
        .any(|d| d.code == DiagnosticCode::AspectRatioOutOfRange),
      "expected aspect warning before fix, metrics: {:?}",
      before.metrics
    );

    let res = fix_document(&mut engine, &doc);
    assert!(res.changed);
    assert!(res.report.ok);
    assert!(res.document.canvas.width.is_some_and(|w| w < 1600));
    assert!(
      res.report.metrics.aspect_ratio.unwrap_or(9.9) < before.metrics.aspect_ratio.unwrap_or(0.0)
    );
  }
}
