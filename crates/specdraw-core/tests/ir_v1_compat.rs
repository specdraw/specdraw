//! Frozen IR v1.0 specification & IR v0.1 backward-compatibility regression suite.

use specdraw_core::diagnostics::DiagnosticCode;
use specdraw_core::ir::{DiagramKind, Document, IrError, migrate_document, migrate_source};
use specdraw_core::render::Engine;
use specdraw_core::templates::starter_yaml;
use specdraw_core::{IR_VERSION, SUPPORTED_IR_VERSIONS, is_supported_ir_version};

#[test]
fn frozen_diagnostic_codes_wire_names_are_stable() {
  let expected: &[(DiagnosticCode, &str)] = &[
    (DiagnosticCode::IrSyntaxError, "IR_SYNTAX_ERROR"),
    (DiagnosticCode::DuplicateId, "DUPLICATE_ID"),
    (DiagnosticCode::UnknownRef, "UNKNOWN_REF"),
    (DiagnosticCode::GroupCycle, "GROUP_CYCLE"),
    (DiagnosticCode::EmptyDiagram, "EMPTY_DIAGRAM"),
    (DiagnosticCode::TextOverflow, "TEXT_OVERFLOW"),
    (DiagnosticCode::NodeOverlap, "NODE_OVERLAP"),
    (DiagnosticCode::EdgeThroughNode, "EDGE_THROUGH_NODE"),
    (DiagnosticCode::LabelCollision, "LABEL_COLLISION"),
    (
      DiagnosticCode::SubgraphBoundaryViolation,
      "SUBGRAPH_BOUNDARY_VIOLATION",
    ),
    (DiagnosticCode::ForbiddenToken, "FORBIDDEN_TOKEN"),
    (DiagnosticCode::MissingGlyph, "MISSING_GLYPH"),
    (
      DiagnosticCode::AspectRatioOutOfRange,
      "ASPECT_RATIO_OUT_OF_RANGE",
    ),
    (DiagnosticCode::RoutingFallback, "ROUTING_FALLBACK"),
    (DiagnosticCode::OrphanOverride, "ORPHAN_OVERRIDE"),
    (DiagnosticCode::DisconnectedNode, "DISCONNECTED_NODE"),
    (DiagnosticCode::DuplicateEdge, "DUPLICATE_EDGE"),
    (DiagnosticCode::IncompleteDecision, "INCOMPLETE_DECISION"),
    (DiagnosticCode::UnusedParticipant, "UNUSED_PARTICIPANT"),
    (DiagnosticCode::PlaceholderText, "PLACEHOLDER_TEXT"),
    (DiagnosticCode::HighEdgeCrossings, "HIGH_EDGE_CROSSINGS"),
  ];

  assert_eq!(
    expected.len(),
    21,
    "IR v1.0 freezes all 21 diagnostic codes"
  );
  for &(code, wire) in expected {
    let serialized = serde_json::to_string(&code).expect("serialize DiagnosticCode");
    assert_eq!(serialized, format!("\"{wire}\""));
    let roundtrip: DiagnosticCode =
      serde_json::from_str(&serialized).expect("deserialize DiagnosticCode");
    assert_eq!(roundtrip, code);
  }
}

#[test]
fn ir_version_contract_accepts_v1_0_and_v0_1_and_rejects_unknown() {
  assert_eq!(IR_VERSION, "1.0");
  assert_eq!(SUPPORTED_IR_VERSIONS, &["1.0", "0.1"]);
  assert!(is_supported_ir_version("1.0"));
  assert!(is_supported_ir_version("0.1"));
  assert!(!is_supported_ir_version(""));
  assert!(!is_supported_ir_version("0.2"));
  assert!(!is_supported_ir_version("2.0"));

  let bad_yaml = r#"version: "2.0"
meta:
  title: "Unsupported"
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "Node" }
"#;
  let bad_doc = Document::parse(bad_yaml).expect("YAML parses");
  let report = bad_doc.validate();
  assert!(!report.ok);
  assert!(
    report
      .diagnostics
      .iter()
      .any(|d| d.code == DiagnosticCode::IrSyntaxError && d.message.contains("2.0")),
    "expected IrSyntaxError mentioning unsupported version, got {:?}",
    report.diagnostics
  );
}

#[cfg(feature = "bundled-fonts")]
#[test]
fn all_nine_diagram_kinds_v0_1_and_v1_0_pass_strict_with_identical_svg() {
  let mut engine = Engine::bundled();
  let all_kinds = [
    DiagramKind::Arch,
    DiagramKind::C4,
    DiagramKind::Gantt,
    DiagramKind::Mindmap,
    DiagramKind::Sequence,
    DiagramKind::Flowchart,
    DiagramKind::Class,
    DiagramKind::Er,
    DiagramKind::State,
  ];

  for kind in all_kinds {
    let v1_yaml = starter_yaml(kind, "compat-check");
    assert!(
      v1_yaml.starts_with("version: \"1.0\""),
      "starter template for {kind:?} must emit IR v1.0"
    );

    let v0_yaml = v1_yaml.replacen("version: \"1.0\"", "version: \"0.1\"", 1);
    let v0_doc = Document::parse(&v0_yaml).expect("parse v0.1");
    let v1_doc = Document::parse(&v1_yaml).expect("parse v1.0");

    let r0 = engine.render(&v0_doc).expect("render v0.1");
    let r1 = engine.render(&v1_doc).expect("render v1.0");

    assert!(
      r0.report.ok && r0.report.warning_count == 0,
      "{kind:?} v0.1 must pass --strict with 0 errors/warnings: {:?}",
      r0.report.diagnostics
    );
    assert!(
      r1.report.ok && r1.report.warning_count == 0,
      "{kind:?} v1.0 must pass --strict with 0 errors/warnings: {:?}",
      r1.report.diagnostics
    );
    assert_eq!(
      r0.svg, r1.svg,
      "{kind:?} SVG output must be byte-identical between IR v0.1 and IR v1.0"
    );

    // Lossless JSON round-trip and idempotent migration on v0.1 document.
    let v0_json = v0_doc.to_json_pretty().expect("serialize v0.1 JSON");
    let (migrated_json, m1) = migrate_source(&v0_json).expect("migrate v0.1 JSON");
    assert!(m1.changed);
    assert_eq!(m1.from_version, "0.1");
    assert_eq!(m1.to_version, "1.0");
    let migrated_doc = Document::parse(&migrated_json).expect("parse migrated JSON");
    assert_eq!(migrated_doc, v1_doc);

    let (migrated_json_2, m2) = migrate_source(&migrated_json).expect("idempotent second migrate");
    assert!(!m2.changed);
    assert_eq!(migrated_json_2, migrated_json);
  }
}

#[cfg(feature = "bundled-fonts")]
#[test]
fn frozen_compat_fixtures_validate_strict_and_migrate_cleanly() {
  let fixtures: &[(&str, &str)] = &[
    (
      "v0.1-arch.specdraw.yaml",
      include_str!("../../../fixtures/compat/v0.1-arch.specdraw.yaml"),
    ),
    (
      "v0.1-flowchart.specdraw.yaml",
      include_str!("../../../fixtures/compat/v0.1-flowchart.specdraw.yaml"),
    ),
    (
      "v0.1-er.specdraw.json",
      include_str!("../../../fixtures/compat/v0.1-er.specdraw.json"),
    ),
  ];

  let mut engine = Engine::bundled();
  for &(name, raw) in fixtures {
    let mut doc = Document::parse(raw).unwrap_or_else(|e| panic!("parse {name}: {e}"));
    assert_eq!(doc.version, "0.1", "{name} must stay frozen at 0.1");

    let rendered_v0 = engine
      .render(&doc)
      .unwrap_or_else(|e| panic!("render {name}: {e}"));
    assert!(
      rendered_v0.report.ok && rendered_v0.report.warning_count == 0,
      "{name} failed strict validation: {:?}",
      rendered_v0.report.diagnostics
    );

    let (migrated_src, res) =
      migrate_source(raw).unwrap_or_else(|e| panic!("migrate_source {name}: {e}"));
    assert!(res.changed, "{name} should migrate 0.1 -> 1.0");
    if name.ends_with(".yaml") {
      assert!(
        migrated_src.starts_with("# Frozen IR v0.1"),
        "{name} migration must preserve leading YAML comments"
      );
    }

    let mig_res = migrate_document(&mut doc).expect("migrate_document");
    assert!(mig_res.changed);
    assert_eq!(doc.version, "1.0");
    assert_eq!(Document::parse(&migrated_src).expect("reparse"), doc);

    let rendered_v1 = engine.render(&doc).expect("render migrated");
    assert_eq!(rendered_v0.svg, rendered_v1.svg);

    let (migrated_src_2, res2) = migrate_source(&migrated_src).expect("idempotent migrate");
    assert!(!res2.changed);
    assert_eq!(migrated_src_2, migrated_src);
  }
}

#[test]
fn migrate_document_rejects_unknown_version_error() {
  let mut doc = Document::parse(&starter_yaml(DiagramKind::Arch, "x")).expect("parse");
  doc.version = "9.9".to_owned();
  let err = migrate_document(&mut doc).expect_err("unknown version must error");
  assert!(matches!(err, IrError::UnsupportedVersion(v) if v == "9.9"));
}

#[cfg(feature = "schema")]
#[test]
fn draft_2020_12_json_schema_freezes_all_nine_kinds_and_core_fields() {
  let schema_str = specdraw_core::ir::document_json_schema_pretty().expect("schema json");
  let val: serde_json::Value = serde_json::from_str(&schema_str).expect("valid JSON schema");
  assert_eq!(
    val["$schema"],
    "https://json-schema.org/draft/2020-12/schema"
  );
  for token in [
    "\"version\"",
    "\"meta\"",
    "\"theme\"",
    "\"canvas\"",
    "\"diagram\"",
    "\"overrides\"",
    "\"arch\"",
    "\"c4\"",
    "\"gantt\"",
    "\"mindmap\"",
    "\"sequence\"",
    "\"flowchart\"",
    "\"class\"",
    "\"er\"",
    "\"state\"",
    "\"icon\"",
    "\"legend\"",
  ] {
    assert!(
      schema_str.contains(token),
      "frozen IR v1.0 JSON Schema missing expected token {token}"
    );
  }
}
