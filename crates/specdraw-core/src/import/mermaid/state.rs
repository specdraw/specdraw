//! Mermaid `stateDiagram-v2` / `stateDiagram` importer to IR v0.1 [`StateDiagram`].

use std::collections::{HashMap, HashSet};

use crate::ir::{
  CanvasConfig, Diagram, Document, EdgeKind, FlowDirection, Meta, Overrides, StateDiagram,
  StateKind, StateNode, StateRegion, StateTransition, ThemeConfig, Tone, default_ir_version,
};

use super::{
  GROUP_TONES, ImportError, ImportWarning, MermaidImportOptions, MermaidImportResult, MermaidKind,
  SourceLine, parse_classdef_tones, parse_direction_token, sanitize_id, slugify,
  split_single_colon, strip_prefix_ci, unquote_label,
};

struct RegionBuilder {
  id: String,
  title: String,
  parent: Option<String>,
  tone: Option<Tone>,
}

struct CompositeScope {
  base_region_id: String,
  active_region_id: String,
  concurrent_count: usize,
}

struct RawTransition {
  line_no: usize,
  from_raw: String,
  to_raw: String,
  scope_region: Option<String>,
  event: Option<String>,
  guard: Option<String>,
  action: Option<String>,
}

pub(super) fn parse_state(
  body: &[SourceLine],
  frontmatter_title: Option<String>,
  options: &MermaidImportOptions,
) -> Result<MermaidImportResult, ImportError> {
  let mut direction = FlowDirection::Tb;
  let mut warnings = Vec::new();
  let mut doc_title = frontmatter_title;

  let mut regions: Vec<RegionBuilder> = Vec::new();
  let mut composite_raw_to_region: HashMap<String, String> = HashMap::new();
  let mut scopes: Vec<CompositeScope> = Vec::new();

  let mut states: Vec<StateNode> = Vec::new();
  let mut state_index: HashMap<String, usize> = HashMap::new();
  let mut bare_ref_only: HashSet<String> = HashSet::new();
  let mut raw_transitions: Vec<RawTransition> = Vec::new();
  let mut seq = 0usize;

  let mut class_tones: HashMap<String, Tone> = HashMap::new();
  let mut pending_tone_assigns: Vec<(Vec<String>, String)> = Vec::new();
  let mut in_multiline_note = false;

  for src_line in body {
    let trimmed = src_line.text.trim();
    if trimmed.is_empty() {
      continue;
    }

    // Consume multi-line `note ... end note` blocks cleanly.
    if in_multiline_note {
      if trimmed.eq_ignore_ascii_case("end note") {
        in_multiline_note = false;
      }
      continue;
    }

    // Closing `}` for composite state block.
    if trimmed == "}" {
      if scopes.pop().is_none() {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "UNMATCHED_BRACE",
          "Ignoring stray `}` with no matching composite `state` block.",
        ));
      }
      continue;
    }

    // Concurrent orthogonal region divider `--` inside composite state.
    if trimmed == "--" {
      if let Some(top) = scopes.last_mut() {
        if top.concurrent_count == 0 {
          let r1_id = make_unique_region_id(&format!("{}_r1", top.base_region_id), &regions);
          let r2_id = make_unique_region_id(&format!("{}_r2", top.base_region_id), &regions);
          let tone1 = GROUP_TONES[regions.len() % GROUP_TONES.len()];
          regions.push(RegionBuilder {
            id: r1_id.clone(),
            title: "Region 1".to_owned(),
            parent: Some(top.base_region_id.clone()),
            tone: Some(tone1),
          });
          let tone2 = GROUP_TONES[regions.len() % GROUP_TONES.len()];
          regions.push(RegionBuilder {
            id: r2_id.clone(),
            title: "Region 2".to_owned(),
            parent: Some(top.base_region_id.clone()),
            tone: Some(tone2),
          });
          for st in &mut states {
            if st.region.as_deref() == Some(top.base_region_id.as_str()) {
              st.region = Some(r1_id.clone());
            }
          }
          top.concurrent_count = 2;
          top.active_region_id = r2_id;
        } else {
          top.concurrent_count += 1;
          let rn_id = make_unique_region_id(
            &format!("{}_r{}", top.base_region_id, top.concurrent_count),
            &regions,
          );
          let tone = GROUP_TONES[regions.len() % GROUP_TONES.len()];
          regions.push(RegionBuilder {
            id: rn_id.clone(),
            title: format!("Region {}", top.concurrent_count),
            parent: Some(top.base_region_id.clone()),
            tone: Some(tone),
          });
          top.active_region_id = rn_id;
        }
      } else {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "STRAY_CONCURRENCY_DIVIDER",
          "Ignoring `--` region divider outside a composite state.",
        ));
      }
      continue;
    }

    // Title & accessibility directives.
    if let Some(rest) =
      strip_prefix_ci(trimmed, "title:").or_else(|| strip_prefix_ci(trimmed, "acctitle:"))
    {
      let val = unquote_label(rest);
      if doc_title.is_none() && !val.is_empty() {
        doc_title = Some(val);
      }
      continue;
    }
    if strip_prefix_ci(trimmed, "accdescr:").is_some() {
      continue;
    }

    // Diagram direction (`direction TB|LR|RL|BT`).
    if let Some(rest) = strip_prefix_ci(trimmed, "direction ") {
      if scopes.is_empty() {
        if let Some(dir) = parse_direction_token(rest) {
          direction = dir;
        }
      } else {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "COMPOSITE_DIRECTION_IGNORED",
          format!(
            "Composite-level `direction {}` is not separately represented in IR v0.1; inheriting diagram direction.",
            rest.trim()
          ),
        ));
      }
      continue;
    }

    // Note blocks (`note right of s1 : text` or multi-line `note right of s1 ... end note`).
    if strip_prefix_ci(trimmed, "note ").is_some() {
      warnings.push(ImportWarning::new(
        src_line.line_no,
        "NOTE_SKIPPED",
        "Mermaid state diagram `note` is not separately represented in IR v0.1 and was skipped.",
      ));
      if split_single_colon(trimmed).is_none() {
        in_multiline_note = true;
      }
      continue;
    }

    // Styling directives.
    if let Some(rest) = strip_prefix_ci(trimmed, "classdef ") {
      for (cls, tone) in parse_classdef_tones(rest) {
        class_tones.insert(cls, tone);
      }
      warnings.push(ImportWarning::new(
        src_line.line_no,
        "STYLE_DIRECTIVE_SIMPLIFIED",
        "Mermaid `classDef` styling is mapped to semantic theme tones where possible.",
      ));
      continue;
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "class ") {
      let mut parts = rest.split_whitespace().collect::<Vec<_>>();
      if parts.len() >= 2 {
        let cls = parts.pop().unwrap_or_default().to_owned();
        let targets: Vec<String> = parts
          .join(" ")
          .split(',')
          .map(|s| s.trim().to_owned())
          .filter(|s| !s.is_empty())
          .collect();
        pending_tone_assigns.push((targets, cls));
      }
      continue;
    }
    if strip_prefix_ci(trimmed, "style ").is_some() {
      warnings.push(ImportWarning::new(
        src_line.line_no,
        "DIRECTIVE_SKIPPED",
        "Skipped visual Mermaid `style` directive.",
      ));
      continue;
    }

    // `state ...` declarations (composite `{`, pseudostate `<<choice>>`/`<<fork>>`/`<<join>>`, or alias `state "Title" as id`).
    if let Some(rest) = strip_prefix_ci(trimmed, "state ") {
      let active_region = scopes.last().map(|s| s.active_region_id.clone());
      if let Some(header) = rest.trim().strip_suffix('{') {
        let (raw_id, title) = parse_state_header(header.trim(), &mut seq);
        let reg_id = make_unique_region_id(&format!("reg_{raw_id}"), &regions);
        let tone = GROUP_TONES[regions.len() % GROUP_TONES.len()];
        composite_raw_to_region.insert(raw_id, reg_id.clone());
        regions.push(RegionBuilder {
          id: reg_id.clone(),
          title,
          parent: active_region,
          tone: Some(tone),
        });
        scopes.push(CompositeScope {
          base_region_id: reg_id.clone(),
          active_region_id: reg_id,
          concurrent_count: 0,
        });
        continue;
      }

      if let Some((raw_id, kind, css)) = parse_pseudostate_decl(rest, &mut seq) {
        let idx = upsert_state(
          &raw_id,
          Some(&raw_id),
          Some(kind),
          active_region.as_deref(),
          css.as_deref(),
          false,
          &mut states,
          &mut state_index,
          &mut bare_ref_only,
          &mut pending_tone_assigns,
        );
        if kind == StateKind::Choice && states[idx].label == raw_id {
          states[idx].label = raw_id.replace('_', " ");
        }
        continue;
      }

      let (raw_id, title, css) = parse_state_alias_decl(rest, &mut seq);
      if !raw_id.is_empty() {
        upsert_state(
          &raw_id,
          Some(&title),
          None,
          active_region.as_deref(),
          css.as_deref(),
          false,
          &mut states,
          &mut state_index,
          &mut bare_ref_only,
          &mut pending_tone_assigns,
        );
      }
      continue;
    }

    // Split optional single `:` outside quotes.
    let (lhs_expr, rhs_after_colon) = match split_single_colon(trimmed) {
      Some((l, r)) => (l.trim(), Some(r.trim())),
      None => (trimmed, None),
    };

    // Transition: `A --> B` or `A -> B` (with optional `: event [guard] / action`).
    if let Some((raw_from, raw_to)) = split_state_transition_arrow(lhs_expr) {
      let active_region = scopes.last().map(|s| s.active_region_id.clone());
      let (from_token, from_css) = split_css_suffix(raw_from);
      let (to_token, to_css) = split_css_suffix(raw_to);

      let from_id = if from_token == "[*]" {
        ensure_scope_pseudostate(
          StateKind::Initial,
          active_region.as_deref(),
          &mut states,
          &mut state_index,
        )
      } else {
        let sid = sanitize_id(&unquote_label(from_token), "state", &mut seq);
        if !composite_raw_to_region.contains_key(&sid) {
          upsert_state(
            &sid,
            None,
            None,
            active_region.as_deref(),
            from_css.as_deref(),
            from_css.is_none() && active_region.is_none(),
            &mut states,
            &mut state_index,
            &mut bare_ref_only,
            &mut pending_tone_assigns,
          );
        }
        sid
      };

      let to_id = if to_token == "[*]" {
        ensure_scope_pseudostate(
          StateKind::Final,
          active_region.as_deref(),
          &mut states,
          &mut state_index,
        )
      } else {
        let sid = sanitize_id(&unquote_label(to_token), "state", &mut seq);
        if !composite_raw_to_region.contains_key(&sid) {
          upsert_state(
            &sid,
            None,
            None,
            active_region.as_deref(),
            to_css.as_deref(),
            to_css.is_none() && active_region.is_none(),
            &mut states,
            &mut state_index,
            &mut bare_ref_only,
            &mut pending_tone_assigns,
          );
        }
        sid
      };

      let (event, guard, action) = rhs_after_colon
        .map(parse_transition_label)
        .unwrap_or((None, None, None));

      raw_transitions.push(RawTransition {
        line_no: src_line.line_no,
        from_raw: from_id,
        to_raw: to_id,
        scope_region: active_region,
        event,
        guard,
        action,
      });
      continue;
    }

    // State description / entry / exit action: `s1 : Description` or `s1 : entry / lock()`.
    if let Some(desc_raw) = rhs_after_colon
      && !lhs_expr.is_empty()
      && !desc_raw.is_empty()
    {
      let active_region = scopes.last().map(|s| s.active_region_id.clone());
      let (id_part, css) = split_css_suffix(lhs_expr);
      let sid = sanitize_id(&unquote_label(id_part), "state", &mut seq);
      if !sid.is_empty() {
        let idx = upsert_state(
          &sid,
          None,
          None,
          active_region.as_deref(),
          css.as_deref(),
          false,
          &mut states,
          &mut state_index,
          &mut bare_ref_only,
          &mut pending_tone_assigns,
        );
        let desc = unquote_label(desc_raw);
        if let Some(act) = strip_action_prefix(&desc, "entry") {
          states[idx].entry_action = Some(act);
        } else if let Some(act) = strip_action_prefix(&desc, "exit") {
          states[idx].exit_action = Some(act);
        } else if !desc.is_empty() {
          states[idx].label = desc;
        }
        continue;
      }
    }

    warnings.push(ImportWarning::new(
      src_line.line_no,
      "UNPARSED_STATEMENT",
      format!("Skipped unrecognized stateDiagram statement: `{trimmed}`"),
    ));
  }

  if !scopes.is_empty() {
    warnings.push(ImportWarning::new(
      body.last().map_or(1, |l| l.line_no),
      "UNCLOSED_BLOCK",
      format!(
        "Auto-closed {} unclosed composite state block(s) at end of input.",
        scopes.len()
      ),
    ));
  }

  // Drop phantom bare state nodes that turned out to be forward references to composite states.
  let phantom_states: HashSet<String> = bare_ref_only
    .iter()
    .filter(|id| composite_raw_to_region.contains_key(id.as_str()))
    .cloned()
    .collect();
  if !phantom_states.is_empty() {
    states.retain(|s| !phantom_states.contains(&s.id));
    state_index.clear();
    for (idx, s) in states.iter().enumerate() {
      state_index.insert(s.id.clone(), idx);
    }
  }

  // Apply semantic tones from `classDef` / `class` / `:::cls`.
  for (targets, cls) in pending_tone_assigns {
    if let Some(&tone) = class_tones.get(&cls) {
      for target in targets {
        if let Some(&idx) = state_index.get(&target) {
          states[idx].tone = Some(tone);
        }
      }
    }
  }

  // Ensure region IDs never collide with state IDs.
  let mut used_ids: HashSet<String> = states.iter().map(|s| s.id.clone()).collect();
  let mut reg_remap: HashMap<String, String> = HashMap::new();
  for reg in &mut regions {
    if used_ids.contains(&reg.id) {
      let mut cand = format!("region_{}", reg.id);
      let mut n = 2usize;
      while used_ids.contains(&cand) {
        cand = format!("region_{}_{}", reg.id, n);
        n += 1;
      }
      reg_remap.insert(reg.id.clone(), cand.clone());
      reg.id = cand;
    }
    used_ids.insert(reg.id.clone());
  }
  if !reg_remap.is_empty() {
    for reg in &mut regions {
      if let Some(p) = &mut reg.parent
        && let Some(np) = reg_remap.get(p)
      {
        *p = np.clone();
      }
    }
    for st in &mut states {
      if let Some(r) = &mut st.region
        && let Some(nr) = reg_remap.get(r)
      {
        *r = nr.clone();
      }
    }
    for mapped in composite_raw_to_region.values_mut() {
      if let Some(nr) = reg_remap.get(mapped) {
        *mapped = nr.clone();
      }
    }
  }

  // Prune empty regions while preserving parent chains.
  let mut populated: HashSet<String> = states.iter().filter_map(|s| s.region.clone()).collect();
  let parent_map: HashMap<String, Option<String>> = regions
    .iter()
    .map(|r| (r.id.clone(), r.parent.clone()))
    .collect();
  let seeds: Vec<String> = populated.iter().cloned().collect();
  for rid in seeds {
    let mut curr = rid;
    while let Some(Some(parent)) = parent_map.get(&curr) {
      if !populated.insert(parent.clone()) {
        break;
      }
      curr = parent.clone();
    }
  }

  let mut final_regions = Vec::new();
  for reg in &regions {
    if populated.contains(&reg.id) {
      final_regions.push(StateRegion {
        id: reg.id.clone(),
        title: reg.title.clone(),
        parent: reg.parent.clone(),
        tone: reg.tone,
      });
    } else {
      warnings.push(ImportWarning::new(
        1,
        "EMPTY_REGION_DROPPED",
        format!(
          "Dropped empty composite state '{}' containing no child states.",
          reg.title
        ),
      ));
    }
  }

  // Build entry/exit representative states for each composite region so transitions
  // targeting composite state IDs resolve to real child states.
  let mut reg_first_normal: HashMap<String, String> = HashMap::new();
  let mut reg_last_normal: HashMap<String, String> = HashMap::new();
  let mut reg_first_any: HashMap<String, String> = HashMap::new();
  let mut reg_last_any: HashMap<String, String> = HashMap::new();

  for st in &states {
    if let Some(mut rid) = st.region.clone() {
      let is_normal = !matches!(st.kind, StateKind::Initial | StateKind::Final);
      loop {
        reg_first_any
          .entry(rid.clone())
          .or_insert_with(|| st.id.clone());
        reg_last_any.insert(rid.clone(), st.id.clone());
        if is_normal {
          reg_first_normal
            .entry(rid.clone())
            .or_insert_with(|| st.id.clone());
          reg_last_normal.insert(rid.clone(), st.id.clone());
        }
        match parent_map.get(&rid) {
          Some(Some(parent)) => rid = parent.clone(),
          _ => break,
        }
      }
    }
  }

  let mut transitions = Vec::new();
  for tr in raw_transitions {
    let _ = &tr.scope_region;
    let from = resolve_state_endpoint(
      &tr.from_raw,
      false,
      &state_index,
      &composite_raw_to_region,
      &reg_first_normal,
      &reg_last_normal,
      &reg_first_any,
      &reg_last_any,
      tr.line_no,
      &mut warnings,
    );
    let to = resolve_state_endpoint(
      &tr.to_raw,
      true,
      &state_index,
      &composite_raw_to_region,
      &reg_first_normal,
      &reg_last_normal,
      &reg_first_any,
      &reg_last_any,
      tr.line_no,
      &mut warnings,
    );
    if let (Some(from_id), Some(to_id)) = (from, to) {
      let kind = if from_id == to_id {
        EdgeKind::Dashed
      } else {
        EdgeKind::Normal
      };
      transitions.push(StateTransition {
        id: None,
        from: from_id,
        to: to_id,
        event: tr.event,
        guard: tr.guard,
        action: tr.action,
        kind,
        from_side: None,
        to_side: None,
        corridor: None,
        tone: None,
        color: None,
        animated: None,
        line_style: None,
        start_marker: None,
        end_marker: None,
      });
    }
  }

  if states.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "stateDiagram contains no states".into(),
    });
  }

  let title = options
    .title
    .clone()
    .or(doc_title)
    .unwrap_or_else(|| "Imported Mermaid State Diagram".to_owned());
  let slug = options
    .slug
    .clone()
    .unwrap_or_else(|| slugify(&title, "mermaid-state"));

  let document = Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some("Imported from Mermaid stateDiagram-v2".to_owned()),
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
    diagram: Diagram::State(StateDiagram {
      direction,
      regions: final_regions,
      states,
      transitions,
    }),
    overrides: Overrides::default(),
  };

  Ok(MermaidImportResult {
    document,
    source_kind: MermaidKind::State,
    warnings,
  })
}

#[allow(clippy::too_many_arguments)]
fn resolve_state_endpoint(
  raw: &str,
  is_target: bool,
  state_index: &HashMap<String, usize>,
  composite_raw_to_region: &HashMap<String, String>,
  reg_first_normal: &HashMap<String, String>,
  reg_last_normal: &HashMap<String, String>,
  reg_first_any: &HashMap<String, String>,
  reg_last_any: &HashMap<String, String>,
  line_no: usize,
  warnings: &mut Vec<ImportWarning>,
) -> Option<String> {
  if state_index.contains_key(raw) {
    return Some(raw.to_owned());
  }
  if let Some(reg_id) = composite_raw_to_region.get(raw) {
    let pick = if is_target {
      reg_first_normal
        .get(reg_id)
        .or_else(|| reg_first_any.get(reg_id))
    } else {
      reg_last_normal
        .get(reg_id)
        .or_else(|| reg_last_any.get(reg_id))
    };
    if let Some(rep) = pick {
      warnings.push(ImportWarning::new(
        line_no,
        "COMPOSITE_STATE_EDGE_REMAPPED",
        format!(
          "Transition referencing composite state '{raw}' was connected to child state '{rep}'."
        ),
      ));
      return Some(rep.clone());
    }
  }
  warnings.push(ImportWarning::new(
    line_no,
    "UNRESOLVED_STATE_ENDPOINT",
    format!("Skipped transition referencing unknown or empty composite state '{raw}'."),
  ));
  None
}

fn ensure_scope_pseudostate(
  kind: StateKind,
  scope_region: Option<&str>,
  states: &mut Vec<StateNode>,
  state_index: &mut HashMap<String, usize>,
) -> String {
  let (suffix, label) = match kind {
    StateKind::Initial => ("init", "Start"),
    _ => ("final", "End"),
  };
  let base = match scope_region {
    Some(reg) => format!("{reg}_{suffix}"),
    None => {
      if kind == StateKind::Initial {
        "init".to_owned()
      } else {
        "final_state".to_owned()
      }
    }
  };

  if let Some(&idx) = state_index.get(&base)
    && states[idx].kind == kind
    && states[idx].region.as_deref() == scope_region
  {
    return base;
  }

  let mut candidate = base.clone();
  let mut n = 2usize;
  while state_index.contains_key(&candidate) {
    candidate = format!("{base}_{n}");
    n += 1;
  }

  let idx = states.len();
  state_index.insert(candidate.clone(), idx);
  states.push(StateNode {
    id: candidate.clone(),
    label: label.to_owned(),
    kind,
    region: scope_region.map(ToOwned::to_owned),
    tone: None,
    entry_action: None,
    exit_action: None,
  });
  candidate
}

#[allow(clippy::too_many_arguments)]
fn upsert_state(
  id: &str,
  explicit_label: Option<&str>,
  explicit_kind: Option<StateKind>,
  active_region: Option<&str>,
  css_class: Option<&str>,
  is_bare: bool,
  states: &mut Vec<StateNode>,
  state_index: &mut HashMap<String, usize>,
  bare_ref_only: &mut HashSet<String>,
  pending_tone_assigns: &mut Vec<(Vec<String>, String)>,
) -> usize {
  if let Some(css) = css_class {
    pending_tone_assigns.push((vec![id.to_owned()], css.to_owned()));
  }
  if let Some(&idx) = state_index.get(id) {
    if !is_bare {
      bare_ref_only.remove(id);
    }
    if let Some(lbl) = explicit_label
      && !lbl.is_empty()
    {
      states[idx].label = lbl.to_owned();
    }
    if let Some(k) = explicit_kind {
      states[idx].kind = k;
    }
    if states[idx].region.is_none() && active_region.is_some() {
      states[idx].region = active_region.map(ToOwned::to_owned);
    }
    idx
  } else {
    let idx = states.len();
    if is_bare {
      bare_ref_only.insert(id.to_owned());
    }
    state_index.insert(id.to_owned(), idx);
    states.push(StateNode {
      id: id.to_owned(),
      label: explicit_label
        .filter(|s| !s.is_empty())
        .unwrap_or(id)
        .to_owned(),
      kind: explicit_kind.unwrap_or(StateKind::Normal),
      region: active_region.map(ToOwned::to_owned),
      tone: None,
      entry_action: None,
      exit_action: None,
    });
    idx
  }
}

fn make_unique_region_id(raw_id: &str, existing: &[RegionBuilder]) -> String {
  if !existing.iter().any(|r| r.id == raw_id) {
    return raw_id.to_owned();
  }
  let mut idx = 2usize;
  loop {
    let cand = format!("{raw_id}_{idx}");
    if !existing.iter().any(|r| r.id == cand) {
      return cand;
    }
    idx += 1;
  }
}

/// Parses composite state header: `Payment`, `"Payment Phase" as Payment`, or `Payment["Payment Phase"]`.
fn parse_state_header(header: &str, seq: &mut usize) -> (String, String) {
  let trimmed = header.trim();
  let lower = trimmed.to_ascii_lowercase();
  if let Some(as_pos) = lower.rfind(" as ") {
    let title = unquote_label(&trimmed[..as_pos]);
    let raw_id = sanitize_id(&unquote_label(&trimmed[as_pos + 4..]), "region", seq);
    let final_title = if title.is_empty() {
      raw_id.clone()
    } else {
      title
    };
    return (raw_id, final_title);
  }
  if !trimmed.starts_with('"')
    && let Some(open) = trimmed.find('[')
    && trimmed.ends_with(']')
  {
    let raw_id = sanitize_id(trimmed[..open].trim(), "region", seq);
    let title = unquote_label(&trimmed[open + 1..trimmed.len() - 1]);
    let final_title = if title.is_empty() {
      raw_id.clone()
    } else {
      title
    };
    return (raw_id, final_title);
  }
  let title = unquote_label(trimmed);
  let raw_id = sanitize_id(&title, "region", seq);
  (raw_id, title)
}

fn parse_pseudostate_decl(
  rest: &str,
  seq: &mut usize,
) -> Option<(String, StateKind, Option<String>)> {
  let (core, css) = split_css_suffix(rest.trim());
  let lower = core.to_ascii_lowercase();
  let (id_raw, kind) = if let Some(pos) = lower
    .find("<<choice>>")
    .or_else(|| lower.find("[[choice]]"))
  {
    (core[..pos].trim(), StateKind::Choice)
  } else {
    let pos = lower
      .find("<<fork>>")
      .or_else(|| lower.find("[[fork]]"))
      .or_else(|| lower.find("<<join>>"))
      .or_else(|| lower.find("[[join]]"))?;
    (core[..pos].trim(), StateKind::ForkJoin)
  };
  let id = sanitize_id(&unquote_label(id_raw), "pseudo", seq);
  if id.is_empty() {
    None
  } else {
    Some((id, kind, css))
  }
}

fn parse_state_alias_decl(rest: &str, seq: &mut usize) -> (String, String, Option<String>) {
  let (core, css) = split_css_suffix(rest.trim());
  let lower = core.to_ascii_lowercase();
  if let Some(as_pos) = lower.rfind(" as ") {
    let title = unquote_label(&core[..as_pos]);
    let id = sanitize_id(&unquote_label(&core[as_pos + 4..]), "state", seq);
    let final_title = if title.is_empty() { id.clone() } else { title };
    (id, final_title, css)
  } else {
    let label = unquote_label(core);
    let id = sanitize_id(&label, "state", seq);
    (id, label, css)
  }
}

fn split_css_suffix(raw: &str) -> (&str, Option<String>) {
  let trimmed = raw.trim();
  if let Some(pos) = trimmed.rfind(":::") {
    let cls = trimmed[pos + 3..].trim();
    if !cls.is_empty() && !cls.contains(char::is_whitespace) {
      return (trimmed[..pos].trim(), Some(cls.to_owned()));
    }
  }
  (trimmed, None)
}

fn split_state_transition_arrow(lhs: &str) -> Option<(&str, &str)> {
  for op in ["-->", "->"] {
    if let Some(pos) = lhs.find(op) {
      let from = lhs[..pos].trim();
      let to = lhs[pos + op.len()..].trim();
      if !from.is_empty() && !to.is_empty() {
        return Some((from, to));
      }
    }
  }
  None
}

fn strip_action_prefix(desc: &str, keyword: &str) -> Option<String> {
  let rest = strip_prefix_ci(desc.trim(), keyword)?.trim_start();
  let body = rest.strip_prefix('/')?.trim();
  (!body.is_empty()).then(|| body.to_owned())
}

/// Parses UML `event [guard] / action` transition labels into structured IR fields.
fn parse_transition_label(raw: &str) -> (Option<String>, Option<String>, Option<String>) {
  let cleaned = unquote_label(raw);
  let trimmed = cleaned.trim();
  if trimmed.is_empty() {
    return (None, None, None);
  }

  // Locate top-level `/` outside `[...]` brackets to separate `/ action`.
  let mut bracket_depth = 0i32;
  let mut slash_pos = None;
  for (idx, ch) in trimmed.char_indices() {
    match ch {
      '[' => bracket_depth += 1,
      ']' => bracket_depth = (bracket_depth - 1).max(0),
      '/' if bracket_depth == 0 => {
        slash_pos = Some(idx);
        break;
      }
      _ => {}
    }
  }

  let (before_slash, action) = match slash_pos {
    Some(pos) => {
      let act = trimmed[pos + 1..].trim();
      (
        trimmed[..pos].trim(),
        (!act.is_empty()).then(|| act.to_owned()),
      )
    }
    None => (trimmed, None),
  };

  let (event, guard) = if let Some(open) = before_slash.find('[')
    && let Some(rel_close) = before_slash[open + 1..].rfind(']')
  {
    let g = before_slash[open + 1..open + 1 + rel_close].trim();
    let ev = before_slash[..open].trim();
    (
      (!ev.is_empty()).then(|| ev.to_owned()),
      (!g.is_empty()).then(|| g.to_owned()),
    )
  } else {
    (
      (!before_slash.is_empty()).then(|| before_slash.to_owned()),
      None,
    )
  };

  (event, guard, action)
}
