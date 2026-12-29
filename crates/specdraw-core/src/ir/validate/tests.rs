use super::*;
use crate::diagnostics::Severity;
use crate::ir::{
  Corridor, DiagramKind, EdgeOverride, NodeOverride, Overrides, Side, ViewportState,
};
#[cfg(feature = "schema")]
use crate::ir::{diagram_kind_schema, document_json_schema_pretty};

const FIXTURE_ARCH: &str = include_str!("../../../../../fixtures/arch-engine.specdraw.yaml");
const FIXTURE_MINDMAP: &str = include_str!("../../../../../fixtures/mindmap-roadmap.specdraw.yaml");
const FIXTURE_SEQUENCE: &str =
  include_str!("../../../../../fixtures/sequence-self-heal.specdraw.yaml");
const FIXTURE_FLOWCHART: &str =
  include_str!("../../../../../fixtures/flowchart-ecommerce.specdraw.yaml");
const FIXTURE_CLASS: &str =
  include_str!("../../../../../fixtures/class-order-domain.specdraw.yaml");
const FIXTURE_ER: &str = include_str!("../../../../../fixtures/er-saas-billing.specdraw.yaml");
const FIXTURE_STATE: &str =
  include_str!("../../../../../fixtures/state-order-lifecycle.specdraw.yaml");
const FIXTURE_C4: &str =
  include_str!("../../../../../fixtures/c4-ecommerce-containers.specdraw.yaml");
const FIXTURE_GANTT: &str =
  include_str!("../../../../../fixtures/gantt-release-roadmap.specdraw.yaml");

fn assert_lossless_round_trip(yaml_src: &str, expected_kind: DiagramKind) {
  let from_yaml = Document::from_yaml(yaml_src).expect("golden YAML should parse");
  assert_eq!(from_yaml.kind(), expected_kind);

  let report = from_yaml.validate();
  assert!(
    report.ok,
    "golden fixture should pass validation, got: {:?}",
    report.diagnostics
  );
  assert_eq!(report.error_count, 0);
  assert_eq!(report.warning_count, 0);

  // YAML -> Document -> JSON -> Document -> YAML -> Document lossless equality.
  let json = from_yaml.to_json_pretty().expect("serialize JSON");
  let from_json = Document::from_json(&json).expect("parse JSON");
  assert_eq!(from_yaml, from_json);

  let auto_parsed = Document::parse(&json).expect("auto parse JSON");
  assert_eq!(from_yaml, auto_parsed);

  let yaml_again = from_json.to_yaml().expect("serialize YAML");
  let reparsed_yaml = Document::from_yaml(&yaml_again).expect("reparse YAML");
  assert_eq!(from_yaml, reparsed_yaml);
}

#[test]
fn golden_fixtures_round_trip_and_validate() {
  assert_lossless_round_trip(FIXTURE_ARCH, DiagramKind::Arch);
  assert_lossless_round_trip(FIXTURE_MINDMAP, DiagramKind::Mindmap);
  assert_lossless_round_trip(FIXTURE_SEQUENCE, DiagramKind::Sequence);
  assert_lossless_round_trip(FIXTURE_FLOWCHART, DiagramKind::Flowchart);
  assert_lossless_round_trip(FIXTURE_CLASS, DiagramKind::Class);
  assert_lossless_round_trip(FIXTURE_ER, DiagramKind::Er);
  assert_lossless_round_trip(FIXTURE_STATE, DiagramKind::State);
  assert_lossless_round_trip(FIXTURE_C4, DiagramKind::C4);
  assert_lossless_round_trip(FIXTURE_GANTT, DiagramKind::Gantt);
}

#[test]
fn validates_class_er_state_error_cases_and_overrides() {
  // 1. Class diagram: package parent cycle, duplicate id, unknown relation endpoint, orphan override.
  let bad_class = r#"
version: "0.1"
meta:
  title: "Bad Class"
  forbidden: ["SECRET"]
diagram:
  kind: "class"
  packages:
    - { id: "p1", title: "P1", parent: "p2" }
    - { id: "p2", title: "P2", parent: "p1" }
  classes:
    - { id: "c1", name: "SECRET_Class", package: "missing_pkg" }
  relations:
    - { from: "c1", to: "ghost", kind: "inheritance" }
overrides:
  nodes:
    stale_cls: { dx: 8 }
"#;
  let doc = Document::from_yaml(bad_class).expect("parse bad class");
  let rep = doc.validate();
  assert!(!rep.ok);
  let codes: HashSet<DiagnosticCode> = rep.diagnostics.iter().map(|d| d.code).collect();
  assert!(codes.contains(&DiagnosticCode::GroupCycle));
  assert!(codes.contains(&DiagnosticCode::UnknownRef));
  assert!(codes.contains(&DiagnosticCode::ForbiddenToken));
  assert!(codes.contains(&DiagnosticCode::OrphanOverride));

  // 2. Empty ER and State diagrams must emit EMPTY_DIAGRAM.
  let empty_er = r#"
version: "0.1"
meta: { title: "Empty ER" }
diagram:
  kind: "er"
  entities: []
"#;
  let er_rep = Document::from_yaml(empty_er).expect("parse").validate();
  assert!(!er_rep.ok);
  assert!(
    er_rep
      .diagnostics
      .iter()
      .any(|d| d.code == DiagnosticCode::EmptyDiagram)
  );

  let empty_state = r#"
version: "0.1"
meta: { title: "Empty State" }
diagram:
  kind: "state"
  states: []
"#;
  let st_rep = Document::from_yaml(empty_state).expect("parse").validate();
  assert!(!st_rep.ok);
  assert!(
    st_rep
      .diagnostics
      .iter()
      .any(|d| d.code == DiagnosticCode::EmptyDiagram)
  );

  // 3. Schemas export cleanly for Class, Er, State, C4, and Gantt.
  #[cfg(feature = "schema")]
  for kind in [
    DiagramKind::Class,
    DiagramKind::Er,
    DiagramKind::State,
    DiagramKind::C4,
    DiagramKind::Gantt,
  ] {
    let s = serde_json::to_string(&diagram_kind_schema(kind)).expect("schema json");
    assert!(s.contains("properties"));
  }

  // 5. Gantt reverse validation: bad dates, end < start, progress > 100, `after` cycle,
  //    dangling section/dep ref, forbidden token, and orphan override must all be caught,
  //    then turn green once fixed.
  let bad_gantt = r#"
version: "0.1"
meta:
  title: "Bad Gantt"
  forbidden: ["DRAFT_SECRET"]
diagram:
  kind: "gantt"
  today: "2026-02-30"
  sections:
    - { id: "s1", title: "Phase 1" }
  tasks:
    - { id: "t1", label: "DRAFT_SECRET Spec", section: "missing_sec", start: "2026-03-20", end: "2026-03-10", duration: "bad", progress: 120, after: ["t2"] }
    - { id: "t2", label: "Build", section: "s1", after: ["t1"], duration: "5d" }
  dependencies:
    - { from: "t1", to: "ghost", color: "not-hex" }
overrides:
  nodes:
    stale_task: { dx: 8 }
"#;
  let bad_gantt_rep = Document::from_yaml(bad_gantt)
    .expect("parse bad gantt")
    .validate();
  assert!(!bad_gantt_rep.ok);
  let g_codes: HashSet<DiagnosticCode> = bad_gantt_rep.diagnostics.iter().map(|d| d.code).collect();
  assert!(g_codes.contains(&DiagnosticCode::IrSyntaxError));
  assert!(g_codes.contains(&DiagnosticCode::GroupCycle));
  assert!(g_codes.contains(&DiagnosticCode::UnknownRef));
  assert!(g_codes.contains(&DiagnosticCode::ForbiddenToken));
  assert!(g_codes.contains(&DiagnosticCode::OrphanOverride));

  let good_gantt = r#"
version: "0.1"
meta:
  title: "Good Gantt"
  forbidden: ["DRAFT_SECRET"]
diagram:
  kind: "gantt"
  today: "2026-03-18"
  sections:
    - { id: "s1", title: "Phase 1", tone: "blue" }
  tasks:
    - { id: "t1", label: "Architecture Spec", section: "s1", start: "2026-03-10", duration: "10d", status: "done", progress: 100 }
    - { id: "t2", label: "Core Build", section: "s1", after: ["t1"], duration: "5d", status: "active", progress: 60 }
  dependencies:
    - { from: "t1", to: "t2", kind: "main" }
"#;
  let good_gantt_doc = Document::from_yaml(good_gantt).expect("parse good gantt");
  let good_gantt_rep = good_gantt_doc.validate();
  assert!(
    good_gantt_rep.ok && good_gantt_rep.warning_count == 0,
    "expected clean gantt validation, got: {:?}",
    good_gantt_rep.diagnostics
  );
  // Explicit dependency deduplicates implicit `after` link so edge count is 1.
  assert_eq!(good_gantt_rep.metrics.edge_count, 1);

  // 4. Empty C4 and invalid C4 boundary cycle/dangling ref must be caught.
  let bad_c4 = r#"
version: "0.1"
meta:
  title: "Bad C4"
  forbidden: ["INTERNAL_SECRET"]
diagram:
  kind: "c4"
  boundaries:
    - { id: "b1", title: "B1", parent: "b2" }
    - { id: "b2", title: "B2", parent: "b1" }
  elements:
    - { id: "e1", name: "API", technology: "INTERNAL_SECRET", boundary: "missing_b" }
  relations:
    - { from: "e1", to: "ghost", label: "calls" }
overrides:
  nodes:
    stale_c4: { dx: 8 }
"#;
  let c4_rep = Document::from_yaml(bad_c4)
    .expect("parse bad c4")
    .validate();
  assert!(!c4_rep.ok);
  let c4_codes: HashSet<DiagnosticCode> = c4_rep.diagnostics.iter().map(|d| d.code).collect();
  assert!(c4_codes.contains(&DiagnosticCode::GroupCycle));
  assert!(c4_codes.contains(&DiagnosticCode::UnknownRef));
  assert!(c4_codes.contains(&DiagnosticCode::ForbiddenToken));
  assert!(c4_codes.contains(&DiagnosticCode::OrphanOverride));
}

#[test]
fn spec_section_6_minimal_json_parses_and_validates() {
  let json = r#"{
      "version": "0.1",
      "meta": { "slug": "minimal-mindmap", "title": "极简思维导图" },
      "theme": { "preset": "editorial-dark" },
      "diagram": {
        "kind": "mindmap",
        "layout": "balanced",
        "root": {
          "id": "root",
          "title": "核心主题",
          "children": [
            { "id": "c1", "title": "分支 A", "tone": "blue" },
            { "id": "c2", "title": "分支 B", "tone": "green" }
          ]
        }
      }
    }"#;
  let doc = Document::parse(json).expect("minimal JSON should parse");
  assert!(doc.validate().ok);
  let yaml = doc.to_yaml().expect("convert to YAML");
  assert_eq!(doc, Document::from_yaml(&yaml).expect("reparse YAML"));
}

#[test]
fn deny_unknown_fields_rejects_hallucinated_keys_in_yaml_and_json() {
  let bad_yaml = r#"
version: "0.1"
meta:
  title: "Bad"
  hallucinated_key: true
diagram:
  kind: "mindmap"
  root: { id: "r", title: "Root" }
"#;
  assert!(Document::from_yaml(bad_yaml).is_err());

  let bad_diagram_yaml = r#"
version: "0.1"
meta:
  title: "Bad"
diagram:
  kind: "flowchart"
  bogus_field: 123
  nodes:
    - { id: "a", label: "A" }
"#;
  assert!(Document::from_yaml(bad_diagram_yaml).is_err());

  let bad_json = r#"{
      "version": "0.1",
      "meta": { "title": "Bad" },
      "diagram": {
        "kind": "flowchart",
        "nodes": [{ "id": "a", "label": "A", "unknown_prop": 1 }]
      }
    }"#;
  assert!(Document::from_json(bad_json).is_err());
}

#[cfg(feature = "schema")]
#[test]
fn schemars_exports_valid_document_and_kind_schemas() {
  let schema_json = document_json_schema_pretty().expect("schema json");
  let parsed: serde_json::Value = serde_json::from_str(&schema_json).expect("valid JSON");
  assert!(parsed.get("$schema").is_some());
  assert!(parsed.get("properties").is_some());

  for kind in [
    DiagramKind::Arch,
    DiagramKind::C4,
    DiagramKind::Gantt,
    DiagramKind::Mindmap,
    DiagramKind::Sequence,
    DiagramKind::Flowchart,
    DiagramKind::Class,
    DiagramKind::Er,
    DiagramKind::State,
  ] {
    let s = diagram_kind_schema(kind);
    let txt = serde_json::to_string(&s).expect("serialize kind schema");
    assert!(txt.contains("properties"));
  }
}

#[test]
fn detects_duplicate_ids_unknown_refs_and_group_cycles() {
  let broken = r#"
version: "0.1"
meta:
  title: "Broken Flowchart"
diagram:
  kind: "flowchart"
  groups:
    - { id: "g1", title: "G1", parent: "g2" }
    - { id: "g2", title: "G2", parent: "g1" }
    - { id: "g3", title: "G3", parent: "missing_parent" }
  nodes:
    - { id: "n1", label: "N1", group: "missing_group" }
    - { id: "g1", label: "Collides With Group" }
  edges:
    - { from: "n1", to: "ghost" }
"#;
  let doc = Document::from_yaml(broken).expect("syntactically valid YAML");
  let report = doc.validate();
  assert!(!report.ok);

  let codes: HashSet<DiagnosticCode> = report.diagnostics.iter().map(|d| d.code).collect();
  assert!(codes.contains(&DiagnosticCode::DuplicateId));
  assert!(codes.contains(&DiagnosticCode::UnknownRef));
  assert!(codes.contains(&DiagnosticCode::GroupCycle));
}

#[test]
fn detects_empty_diagram_version_mismatch_and_forbidden_token() {
  let broken = r#"
version: "9.9"
meta:
  title: "包含示意图的架构"
  forbidden: ["示意图"]
diagram:
  kind: "arch"
  layers: []
"#;
  let doc = Document::from_yaml(broken).expect("parse");
  let report = doc.validate();
  assert!(!report.ok);

  let codes: HashSet<DiagnosticCode> = report.diagnostics.iter().map(|d| d.code).collect();
  assert!(codes.contains(&DiagnosticCode::IrSyntaxError));
  assert!(codes.contains(&DiagnosticCode::EmptyDiagram));
  assert!(codes.contains(&DiagnosticCode::ForbiddenToken));
}

#[test]
fn overrides_merge_resolve_and_warn_on_orphans_without_failing() {
  let mut doc = Document::from_yaml(FIXTURE_FLOWCHART).expect("parse flowchart");

  let mut incoming = Overrides {
    viewport: Some(ViewportState {
      zoom: 1.25,
      pan_x: 40.0,
      pan_y: -16.0,
    }),
    ..Overrides::default()
  };
  incoming.nodes.insert(
    "pay_req".to_owned(),
    NodeOverride {
      dx: 16.0,
      dy: -8.0,
      width: Some(240.0),
      ..NodeOverride::default()
    },
  );
  incoming.nodes.insert(
    "deleted_node".to_owned(),
    NodeOverride {
      dx: 8.0,
      ..NodeOverride::default()
    },
  );
  // Explicit edge id override
  incoming.edges.insert(
    "e_pay_retry".to_owned(),
    EdgeOverride {
      from_side: Some(Side::Right),
      to_side: Some(Side::Right),
      corridor: Some(Corridor::Right),
      label_dx: 8.0,
      label_dy: -12.0,
      tone: Some(crate::ir::Tone::Purple),
      color: Some("#7C3AED".to_owned()),
      animated: Some(true),
      waypoints: vec![crate::ir::Waypoint { x: 320.0, y: 180.0 }],
      ..EdgeOverride::default()
    },
  );
  // Implicit deterministic edge key override (`from->to`)
  incoming.edges.insert(
    "start->auth".to_owned(),
    EdgeOverride {
      label_dx: 4.0,
      ..EdgeOverride::default()
    },
  );
  // Stale edge override
  incoming.edges.insert(
    "old_a->old_b".to_owned(),
    EdgeOverride {
      label_dy: 8.0,
      ..EdgeOverride::default()
    },
  );

  let warnings = doc.merge_overrides(incoming);
  assert_eq!(warnings.len(), 2);
  assert!(
    warnings
      .iter()
      .all(|w| { w.code == DiagnosticCode::OrphanOverride && w.severity == Severity::Warning })
  );

  // Document remains valid (`ok: true`) with 2 warnings.
  let report = doc.validate();
  assert!(report.ok);
  assert_eq!(report.error_count, 0);
  assert_eq!(report.warning_count, 2);

  // Second incremental drag accumulates deltas on the same node.
  let mut second = Overrides::default();
  second.nodes.insert(
    "pay_req".to_owned(),
    NodeOverride {
      dx: 8.0,
      dy: 16.0,
      ..NodeOverride::default()
    },
  );
  let _ = doc.merge_overrides(second);

  let resolved = doc.resolve_overrides();
  let pay_ov = resolved.nodes.get("pay_req").expect("active node override");
  assert_eq!(pay_ov.dx, 24.0);
  assert_eq!(pay_ov.dy, 8.0);
  assert_eq!(pay_ov.width, Some(240.0));
  assert!(resolved.edges.contains_key("e_pay_retry"));
  assert!(resolved.edges.contains_key("start->auth"));
  assert!(!resolved.nodes.contains_key("deleted_node"));

  // Prune removes stale overrides cleanly.
  let pruned = doc.prune_orphan_overrides();
  assert_eq!(pruned.len(), 2);
  let clean_report = doc.validate();
  assert!(clean_report.ok);
  assert_eq!(clean_report.warning_count, 0);
}

#[test]
fn deterministic_edge_keys_disambiguate_parallel_edges() {
  assert_eq!(deterministic_edge_key(Some("e1"), "a", "b", 0), "e1");
  assert_eq!(deterministic_edge_key(None, "a", "b", 0), "a->b");
  assert_eq!(deterministic_edge_key(None, "a", "b", 1), "a->b#1");
  assert_eq!(deterministic_edge_key(None, "a", "b", 2), "a->b#2");
}

#[test]
fn arch_validates_layer_refs_grid_bounds_step_and_enclose_cycles() {
  let yaml = r#"
version: "0.1"
meta:
  title: "Arch Edge Cases"
diagram:
  kind: "arch"
  layers:
    - id: "l1"
      name: "Layer 1"
      tone: "blue"
      nodes:
        - { id: "a", title: "A", col: 10.0, span: 3.5, enclose: ["b"] }
        - { id: "b", title: "B", enclose: ["a"] }
  edges:
    - { from: "a", to: "layer:l1", step: 1 }
    - { from: "a", to: "layer:missing", step: 0 }
"#;
  let doc = Document::from_yaml(yaml).expect("parse arch");
  let report = doc.validate();
  assert!(!report.ok);
  let codes: HashSet<DiagnosticCode> = report.diagnostics.iter().map(|d| d.code).collect();
  assert!(codes.contains(&DiagnosticCode::IrSyntaxError));
  assert!(codes.contains(&DiagnosticCode::GroupCycle));
  assert!(codes.contains(&DiagnosticCode::UnknownRef));
  // Valid `layer:l1` endpoint should NOT be flagged as UNKNOWN_REF.
  assert!(
    !report
      .diagnostics
      .iter()
      .any(|d| d.message.contains("layer:l1"))
  );
}

#[test]
fn sequence_and_mindmap_validate_nested_refs_and_duplicates() {
  let seq_yaml = r#"
version: "0.1"
meta:
  title: "Broken Sequence"
diagram:
  kind: "sequence"
  participants:
    - { id: "a", label: "A" }
    - { id: "b", label: "B" }
  events:
    - type: "group"
      id: "g1"
      kind: "alt"
      label: "Branch"
      events:
        - { type: "message", id: "g1", from: "a", to: "b", label: "Dup ID" }
      else_branches:
        - label: "Else"
          events:
            - { type: "message", from: "a", to: "ghost", label: "Unknown" }
    - { type: "note", over: [], text: "Empty target" }
"#;
  let seq_doc = Document::from_yaml(seq_yaml).expect("parse seq");
  let seq_rep = seq_doc.validate();
  assert!(!seq_rep.ok);
  let seq_codes: HashSet<DiagnosticCode> = seq_rep.diagnostics.iter().map(|d| d.code).collect();
  assert!(seq_codes.contains(&DiagnosticCode::DuplicateId));
  assert!(seq_codes.contains(&DiagnosticCode::UnknownRef));
  assert!(seq_codes.contains(&DiagnosticCode::IrSyntaxError));

  let mm_yaml = r#"
version: "0.1"
meta:
  title: "Broken Mindmap"
diagram:
  kind: "mindmap"
  root:
    id: "r"
    title: "Root"
    children:
      - id: "c1"
        title: "C1"
        children:
          - { id: "r", title: "Dup root id" }
  relations:
    - { from: "c1", to: "nope" }
"#;
  let mm_doc = Document::from_yaml(mm_yaml).expect("parse mindmap");
  let mm_rep = mm_doc.validate();
  assert!(!mm_rep.ok);
  let mm_codes: HashSet<DiagnosticCode> = mm_rep.diagnostics.iter().map(|d| d.code).collect();
  assert!(mm_codes.contains(&DiagnosticCode::DuplicateId));
  assert!(mm_codes.contains(&DiagnosticCode::UnknownRef));
}

#[test]
fn rejects_out_of_range_canvas_and_override_numerics_and_accepts_fixed_doc() {
  let extreme_yaml = r#"
version: "0.1"
meta:
  title: "Extreme Bounds Reverse Validation"
canvas:
  width: 999999
  height: 40
  padding: 2048
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "A" }
    - { id: "b", label: "B" }
  edges:
    - { from: "a", to: "b", label: "go" }
overrides:
  viewport: { zoom: 128.0, pan_x: 250000.0, pan_y: 0.0 }
  nodes:
    a: { x: 1000000.0, y: 120.0, dx: 40000.0, dy: 0.0, width: 20000.0 }
  edges:
    "a->b":
      label_dx: -50000.0
      waypoints:
        - { x: 100.0, y: 9999999.0 }
"#;
  let bad_doc = Document::from_yaml(extreme_yaml).expect("parse extreme yaml");
  let bad_rep = bad_doc.validate();
  assert!(!bad_rep.ok, "extreme numeric bounds must fail validation");
  let ir_errors: Vec<&str> = bad_rep
    .diagnostics
    .iter()
    .filter(|d| d.code == DiagnosticCode::IrSyntaxError)
    .map(|d| d.message.as_str())
    .collect();
  assert!(ir_errors.iter().any(|m| m.contains("canvas.width")));
  assert!(ir_errors.iter().any(|m| m.contains("canvas.height")));
  assert!(ir_errors.iter().any(|m| m.contains("canvas.padding")));
  assert!(
    ir_errors
      .iter()
      .any(|m| m.contains("overrides.nodes.a x/y"))
  );
  assert!(
    ir_errors
      .iter()
      .any(|m| m.contains("overrides.nodes.a dx/dy"))
  );
  assert!(
    ir_errors
      .iter()
      .any(|m| m.contains("overrides.nodes.a.width"))
  );
  assert!(ir_errors.iter().any(|m| m.contains("label_dx/label_dy")));
  assert!(ir_errors.iter().any(|m| m.contains("waypoints[0]")));
  assert!(ir_errors.iter().any(|m| m.contains("overrides.viewport")));

  // Reverse check: bringing every field inside bounds turns validation green.
  let fixed_yaml = r#"
version: "0.1"
meta:
  title: "Extreme Bounds Reverse Validation"
canvas:
  width: 1440
  height: 880
  padding: 36
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "A" }
    - { id: "b", label: "B" }
  edges:
    - { from: "a", to: "b", label: "go" }
overrides:
  viewport: { zoom: 1.5, pan_x: 120.0, pan_y: -40.0 }
  nodes:
    a: { x: 8000.0, y: 120.0, dx: 16.0, dy: 0.0, width: 240.0 }
  edges:
    "a->b":
      label_dx: -12.0
      waypoints:
        - { x: 400.0, y: 240.0 }
"#;
  let good_doc = Document::from_yaml(fixed_yaml).expect("parse fixed yaml");
  let good_rep = good_doc.validate();
  assert!(
    good_rep.ok && good_rep.error_count == 0,
    "valid bounded document should pass, got: {:?}",
    good_rep.diagnostics
  );
}

#[test]
fn semantic_lint_reverse_verification_all_five_ir_rules_and_topology_summary() {
  // 1. DISCONNECTED_NODE: RED -> GREEN
  let disconnected_yaml = r#"
version: "0.1"
meta: { title: "Disconnected Node Check" }
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "Start", shape: "start" }
    - { id: "b", label: "Process" }
    - { id: "orphan", label: "Forgotten Service" }
  edges:
    - { from: "a", to: "b", kind: "main" }
"#;
  let red = Document::from_yaml(disconnected_yaml)
    .expect("parse")
    .validate();
  assert!(red.ok, "semantic rules emit warnings, not hard errors");
  assert!(red.diagnostics.iter().any(|d| {
    d.code == DiagnosticCode::DisconnectedNode
      && d.severity == Severity::Warning
      && d.target_id.as_deref() == Some("orphan")
  }));
  let sum = red.summary.as_ref().expect("summary populated");
  assert_eq!(sum.kind, "flowchart");
  assert_eq!(sum.node_ids, vec!["a", "b", "orphan"]);
  assert_eq!(sum.disconnected_node_ids, vec!["orphan"]);
  assert_eq!(sum.main_path, vec!["a", "b"]);

  let connected_yaml =
    format!("{disconnected_yaml}    - {{ from: \"b\", to: \"orphan\", kind: \"main\" }}\n");
  let green = Document::from_yaml(&connected_yaml)
    .expect("parse")
    .validate();
  assert_eq!(green.warning_count, 0);
  assert!(
    green
      .summary
      .as_ref()
      .expect("summary")
      .disconnected_node_ids
      .is_empty()
  );
  assert_eq!(
    green.summary.as_ref().expect("summary").main_path,
    vec!["a", "b", "orphan"]
  );

  // 2. DUPLICATE_EDGE: RED -> GREEN (distinct labels allowed, identical parallel edge warned)
  let dup_yaml = r#"
version: "0.1"
meta: { title: "Duplicate Edge Check" }
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "API" }
    - { id: "b", label: "DB" }
  edges:
    - { from: "a", to: "b", label: "Query" }
    - { from: "a", to: "b", label: "  query  " }
"#;
  let dup_red = Document::from_yaml(dup_yaml).expect("parse").validate();
  assert!(
    dup_red
      .diagnostics
      .iter()
      .any(|d| d.code == DiagnosticCode::DuplicateEdge && d.severity == Severity::Warning)
  );
  let dup_green = Document::from_yaml(&dup_yaml.replace("  query  ", "Mutate"))
    .expect("parse")
    .validate();
  assert_eq!(dup_green.warning_count, 0);

  // 3. INCOMPLETE_DECISION: RED -> GREEN
  let dec_red_yaml = r#"
version: "0.1"
meta: { title: "Incomplete Decision Check" }
diagram:
  kind: "flowchart"
  nodes:
    - { id: "start", label: "Start", shape: "start" }
    - { id: "gate", label: "Valid?", shape: "decision" }
    - { id: "ok", label: "Proceed" }
  edges:
    - { from: "start", to: "gate" }
    - { from: "gate", to: "ok", label: "Yes" }
"#;
  let dec_red = Document::from_yaml(dec_red_yaml).expect("parse").validate();
  assert!(dec_red.diagnostics.iter().any(|d| {
    d.code == DiagnosticCode::IncompleteDecision && d.target_id.as_deref() == Some("gate")
  }));
  let dec_green_yaml = r#"
version: "0.1"
meta: { title: "Complete Decision Check" }
diagram:
  kind: "flowchart"
  nodes:
    - { id: "start", label: "Start", shape: "start" }
    - { id: "gate", label: "Valid?", shape: "decision" }
    - { id: "ok", label: "Proceed" }
    - { id: "fail", label: "Reject" }
  edges:
    - { from: "start", to: "gate" }
    - { from: "gate", to: "ok", label: "Yes" }
    - { from: "gate", to: "fail", label: "No" }
"#;
  let dec_green = Document::from_yaml(dec_green_yaml)
    .expect("parse")
    .validate();
  assert_eq!(dec_green.warning_count, 0);

  // 4. UNUSED_PARTICIPANT: RED -> GREEN
  let seq_red_yaml = r#"
version: "0.1"
meta: { title: "Unused Participant Check" }
diagram:
  kind: "sequence"
  participants:
    - { id: "client", label: "Client" }
    - { id: "api", label: "API" }
    - { id: "ghost", label: "Unused Cache" }
  events:
    - { type: "message", from: "client", to: "api", label: "GET /items" }
"#;
  let seq_red = Document::from_yaml(seq_red_yaml).expect("parse").validate();
  assert!(seq_red.diagnostics.iter().any(|d| {
    d.code == DiagnosticCode::UnusedParticipant && d.target_id.as_deref() == Some("ghost")
  }));
  assert_eq!(
    seq_red
      .summary
      .as_ref()
      .expect("seq summary")
      .disconnected_node_ids,
    vec!["ghost"]
  );
  let seq_green_yaml = format!(
    "{seq_red_yaml}    - {{ type: \"message\", from: \"api\", to: \"ghost\", label: \"GET cache\" }}\n"
  );
  let seq_green = Document::from_yaml(&seq_green_yaml)
    .expect("parse")
    .validate();
  assert_eq!(seq_green.warning_count, 0);
  assert_eq!(
    seq_green.summary.as_ref().expect("seq summary").main_path,
    vec!["client", "api", "ghost"]
  );

  // 5. PLACEHOLDER_TEXT: RED -> GREEN (and no false positive on words like "Methodology")
  let ph_red_yaml = r#"
version: "0.1"
meta: { title: "Auth Flow Check" }
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "TODO: add auth step" }
    - { id: "b", label: "Methodology Engine" }
  edges:
    - { from: "a", to: "b", label: "..." }
"#;
  let ph_red = Document::from_yaml(ph_red_yaml).expect("parse").validate();
  assert!(
    ph_red.diagnostics.iter().any(|d| {
      d.code == DiagnosticCode::PlaceholderText && d.target_id.as_deref() == Some("a")
    })
  );
  assert!(ph_red.diagnostics.iter().any(|d| {
    d.code == DiagnosticCode::PlaceholderText && d.target_id.as_deref() == Some("a->b")
  }));
  assert!(
    !ph_red
      .diagnostics
      .iter()
      .any(|d| d.code == DiagnosticCode::PlaceholderText && d.target_id.as_deref() == Some("b")),
    "'Methodology' must not falsely trigger 'todo' placeholder warning"
  );
  let ph_green_yaml = ph_red_yaml
    .replace("TODO: add auth step", "JWT Auth Verification")
    .replace("label: \"...\"", "label: \"verified\"");
  let ph_green = Document::from_yaml(&ph_green_yaml)
    .expect("parse")
    .validate();
  assert_eq!(ph_green.warning_count, 0);
}

#[test]
fn tech_icon_validation_red_to_green_with_did_you_mean_across_arch_flow_c4() {
  // 1. RED: unknown aliases & typos across Arch, Flowchart, and C4.
  let arch_bad = r#"
version: "0.1"
meta: { title: "Icon Check Arch" }
diagram:
  kind: "arch"
  layers:
    - id: "core"
      name: "Core"
      tone: "blue"
      nodes:
        - { id: "api", title: "API", icon: "rost" }
        - { id: "db", title: "DB", icon: "postgresql" }
  edges:
    - { from: "api", to: "db" }
"#;
  let rep_arch = Document::from_yaml(arch_bad).expect("parse").validate();
  assert!(!rep_arch.ok);
  assert_eq!(rep_arch.error_count, 2);
  assert!(rep_arch.diagnostics.iter().any(|d| {
    d.code == DiagnosticCode::IrSyntaxError
      && d.target_id.as_deref() == Some("api")
      && d.suggestion.contains("Did you mean \"rust\"")
  }));
  assert!(rep_arch.diagnostics.iter().any(|d| {
    d.code == DiagnosticCode::IrSyntaxError
      && d.target_id.as_deref() == Some("db")
      && d.suggestion.contains("Did you mean \"postgres\"")
  }));

  // GREEN after fixing to canonical names.
  let arch_good = arch_bad
    .replace("\"rost\"", "\"rust\"")
    .replace("\"postgresql\"", "\"postgres\"");
  let rep_arch_ok = Document::from_yaml(&arch_good).expect("parse").validate();
  assert!(
    rep_arch_ok.ok,
    "unexpected errors: {:?}",
    rep_arch_ok.diagnostics
  );

  // 2. RED -> GREEN on Flowchart (`k8s` -> `kubernetes` and empty string rejected).
  let flow_bad = r#"
version: "0.1"
meta: { title: "Icon Check Flow" }
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "Deploy", icon: "k8s" }
    - { id: "b", label: "Observe", icon: "   " }
  edges:
    - { from: "a", to: "b" }
"#;
  let rep_flow = Document::from_yaml(flow_bad).expect("parse").validate();
  assert!(!rep_flow.ok);
  assert_eq!(rep_flow.error_count, 2);
  assert!(rep_flow.diagnostics.iter().any(|d| {
    d.target_id.as_deref() == Some("a") && d.suggestion.contains("Did you mean \"kubernetes\"")
  }));
  assert!(
    rep_flow
      .diagnostics
      .iter()
      .any(|d| { d.target_id.as_deref() == Some("b") && d.message.contains("must not be empty") })
  );
  let flow_good = flow_bad
    .replace("\"k8s\"", "\"kubernetes\"")
    .replace("\"   \"", "\"observability\"");
  assert!(
    Document::from_yaml(&flow_good)
      .expect("parse")
      .validate()
      .ok
  );

  // 3. RED -> GREEN on C4 (`openai` -> `llm`).
  let c4_bad = r#"
version: "0.1"
meta: { title: "Icon Check C4" }
diagram:
  kind: "c4"
  elements:
    - { id: "u", name: "User", kind: "person", icon: "browser" }
    - { id: "ai", name: "Model", kind: "container", icon: "openai" }
  relations:
    - { from: "u", to: "ai", label: "Prompt" }
"#;
  let rep_c4 = Document::from_yaml(c4_bad).expect("parse").validate();
  assert!(!rep_c4.ok);
  assert!(rep_c4.diagnostics.iter().any(|d| {
    d.target_id.as_deref() == Some("ai") && d.suggestion.contains("Did you mean \"llm\"")
  }));
  let c4_good = c4_bad.replace("\"openai\"", "\"llm\"");
  assert!(Document::from_yaml(&c4_good).expect("parse").validate().ok);
}
