//! Idempotent IR version migration (`0.1` -> `1.0`).
//!
//! Because IR v1.0 is strictly backward-compatible with IR v0.1 across all 9
//! diagram kinds, upgrading a valid `0.1` document preserves every semantic field
//! and `overrides` entry verbatim while updating `version` to [`crate::IR_VERSION`].

use serde::{Deserialize, Serialize};

use crate::IR_VERSION;
use crate::ir::{Document, IrError};

/// Outcome of migrating a SpecDraw IR document or source string.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MigrateResult {
  /// Original `version` field observed before migration.
  pub from_version: String,
  /// Resulting `version` field after migration (always [`crate::IR_VERSION`] on success).
  pub to_version: String,
  /// `true` when at least one change was applied; `false` when already up to date.
  pub changed: bool,
  /// Human-readable list of migration steps performed.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub notes: Vec<String>,
}

/// Migrates a parsed [`Document`] in place to [`crate::IR_VERSION`] (`"1.0"`).
///
/// This operation is strictly idempotent: calling it on an already-migrated
/// `"1.0"` document returns `changed: false` and leaves the document untouched.
pub fn migrate_document(doc: &mut Document) -> Result<MigrateResult, IrError> {
  let from_version = doc.version.clone();
  match from_version.as_str() {
    v if v == IR_VERSION => Ok(MigrateResult {
      from_version,
      to_version: IR_VERSION.to_owned(),
      changed: false,
      notes: Vec::new(),
    }),
    "0.1" => {
      doc.version = IR_VERSION.to_owned();
      Ok(MigrateResult {
        from_version,
        to_version: IR_VERSION.to_owned(),
        changed: true,
        notes: vec![format!(
          "Upgraded IR version from \"0.1\" to \"{IR_VERSION}\"."
        )],
      })
    }
    other => Err(IrError::UnsupportedVersion(other.to_owned())),
  }
}

/// Migrates raw YAML or JSON IR source text to [`crate::IR_VERSION`] (`"1.0"`).
///
/// - Validates syntactic well-formedness via [`Document::parse`].
/// - Leaves already-migrated `"1.0"` sources byte-for-byte unchanged (`changed: false`).
/// - When upgrading `"0.1"` -> `"1.0"`, rewrites only the top-level `version`
///   value so human YAML comments, blank lines, and key ordering stay intact,
///   then re-parses to prove semantic equivalence with [`migrate_document`].
pub fn migrate_source(raw: &str) -> Result<(String, MigrateResult), IrError> {
  let mut doc = Document::parse(raw)?;
  let result = migrate_document(&mut doc)?;
  if !result.changed {
    return Ok((raw.to_owned(), result));
  }

  let is_json = raw.trim_start().starts_with('{');
  if let Some(rewritten) =
    rewrite_top_level_version(raw, is_json, &result.from_version, &result.to_version)
    && Document::parse(&rewritten).ok().as_ref() == Some(&doc)
  {
    return Ok((rewritten, result));
  }

  // Fallback for exotic flow-style YAML or escaped JSON keys: emit canonical form.
  let canonical = if is_json {
    let mut s = doc.to_json_pretty()?;
    if !s.ends_with('\n') {
      s.push('\n');
    }
    s
  } else {
    doc.to_yaml()?
  };
  Ok((canonical, result))
}

fn rewrite_top_level_version(
  raw: &str,
  is_json: bool,
  from_ver: &str,
  to_ver: &str,
) -> Option<String> {
  if is_json {
    rewrite_json_version_field(raw, from_ver, to_ver)
  } else {
    rewrite_yaml_top_level_version(raw, from_ver, to_ver)
  }
}

fn rewrite_yaml_top_level_version(raw: &str, from_ver: &str, to_ver: &str) -> Option<String> {
  let mut out = String::with_capacity(raw.len() + 8);
  let mut replaced = false;

  for chunk in raw.split_inclusive('\n') {
    if !replaced {
      let (line, ending) = if let Some(stripped) = chunk.strip_suffix("\r\n") {
        (stripped, "\r\n")
      } else if let Some(stripped) = chunk.strip_suffix('\n') {
        (stripped, "\n")
      } else {
        (chunk, "")
      };

      // Top-level YAML key starts at column 0 (no leading indentation).
      if let Some(after_key) = line.strip_prefix("version:") {
        let ws_len = after_key.len() - after_key.trim_start_matches([' ', '\t']).len();
        let ws = &after_key[..ws_len];
        let rest = &after_key[ws_len..];
        if let Some(rewritten_rest) = replace_yaml_scalar_prefix(rest, from_ver, to_ver) {
          out.push_str("version:");
          out.push_str(ws);
          out.push_str(&rewritten_rest);
          out.push_str(ending);
          replaced = true;
          continue;
        }
      }
    }
    out.push_str(chunk);
  }

  replaced.then_some(out)
}

fn replace_yaml_scalar_prefix(rest: &str, from_ver: &str, to_ver: &str) -> Option<String> {
  let double_quoted = format!("\"{from_ver}\"");
  if let Some(tail) = rest.strip_prefix(&double_quoted)
    && is_yaml_value_boundary(tail)
  {
    return Some(format!("\"{to_ver}\"{tail}"));
  }
  let single_quoted = format!("'{from_ver}'");
  if let Some(tail) = rest.strip_prefix(&single_quoted)
    && is_yaml_value_boundary(tail)
  {
    return Some(format!("'{to_ver}'{tail}"));
  }
  if let Some(tail) = rest.strip_prefix(from_ver)
    && is_yaml_value_boundary(tail)
  {
    return Some(format!("\"{to_ver}\"{tail}"));
  }
  None
}

fn is_yaml_value_boundary(tail: &str) -> bool {
  let trimmed = tail.trim_start_matches([' ', '\t']);
  trimmed.is_empty() || trimmed.starts_with('#')
}

fn rewrite_json_version_field(raw: &str, from_ver: &str, to_ver: &str) -> Option<String> {
  let bytes = raw.as_bytes();
  let mut depth: usize = 0;
  let mut in_string = false;
  let mut escaped = false;
  let mut i = 0;

  while i < bytes.len() {
    let b = bytes[i];
    if in_string {
      if escaped {
        escaped = false;
      } else if b == b'\\' {
        escaped = true;
      } else if b == b'"' {
        in_string = false;
      }
      i += 1;
      continue;
    }

    match b {
      b'{' => {
        depth += 1;
        i += 1;
      }
      b'}' => {
        depth = depth.saturating_sub(1);
        i += 1;
      }
      b'"' => {
        if depth == 1 && raw[i..].starts_with("\"version\"") {
          let after_key_idx = i + "\"version\"".len();
          let mut j = after_key_idx;
          while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
          }
          if j < bytes.len() && bytes[j] == b':' {
            j += 1;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
              j += 1;
            }
            let expected = format!("\"{from_ver}\"");
            if raw[j..].starts_with(&expected) {
              let mut out = String::with_capacity(raw.len() + 4);
              out.push_str(&raw[..j]);
              out.push('"');
              out.push_str(to_ver);
              out.push('"');
              out.push_str(&raw[j + expected.len()..]);
              return Some(out);
            }
          }
        }
        in_string = true;
        i += 1;
      }
      _ => i += 1,
    }
  }
  None
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn migrate_yaml_v0_1_preserves_comments_and_is_idempotent() {
    let v0_yaml = r#"# Team architecture diagram
version: "0.1" # legacy header
meta:
  title: "Demo"
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "Start", shape: "start" }
    - { id: "b", label: "Done", shape: "end" }
  edges:
    - { from: "a", to: "b" }
"#;

    let (migrated, res1) = migrate_source(v0_yaml).expect("migrate succeeds");
    assert!(res1.changed);
    assert_eq!(res1.from_version, "0.1");
    assert_eq!(res1.to_version, "1.0");
    assert!(migrated.contains("# Team architecture diagram"));
    assert!(migrated.contains("version: \"1.0\" # legacy header"));

    let doc = Document::parse(&migrated).expect("migrated parses cleanly");
    assert_eq!(doc.version, "1.0");
    let report = doc.validate();
    assert!(report.ok, "unexpected errors: {:?}", report.diagnostics);

    // Second migration is strictly idempotent (byte-for-byte identical).
    let (migrated2, res2) = migrate_source(&migrated).expect("idempotent migrate");
    assert!(!res2.changed);
    assert_eq!(res2.from_version, "1.0");
    assert_eq!(res2.to_version, "1.0");
    assert!(res2.notes.is_empty());
    assert_eq!(migrated2, migrated);
  }

  #[test]
  fn migrate_json_v0_1_preserves_layout_and_is_idempotent() {
    let v0_json = "{\n  \"version\": \"0.1\",\n  \"meta\": { \"title\": \"JSON Demo\" },\n  \"diagram\": {\n    \"kind\": \"flowchart\",\n    \"nodes\": [{ \"id\": \"a\", \"label\": \"One\" }]\n  }\n}\n";

    let (migrated, res1) = migrate_source(v0_json).expect("migrate json succeeds");
    assert!(res1.changed);
    assert!(migrated.contains("\"version\": \"1.0\""));

    let (migrated2, res2) = migrate_source(&migrated).expect("second migrate");
    assert!(!res2.changed);
    assert_eq!(migrated2, migrated);
  }

  #[test]
  fn migrate_rejects_unsupported_version() {
    let bad_yaml = r#"version: "2.0"
meta:
  title: "Future"
diagram:
  kind: "flowchart"
  nodes:
    - { id: "a", label: "A" }
"#;
    let err = migrate_source(bad_yaml).expect_err("unsupported version must fail");
    assert!(matches!(err, IrError::UnsupportedVersion(ref v) if v == "2.0"));
  }
}
