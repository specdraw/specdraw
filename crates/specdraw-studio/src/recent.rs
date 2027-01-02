//! Zero-dependency persistent Recent Files store and dropped-file classification
//! for `specdraw-studio`.

use std::fs;
use std::path::{Path, PathBuf};

use specdraw_core::import::{SourceFormat as CoreSourceFormat, detect_source_format};

/// Maximum number of recent files persisted and surfaced in `File -> Open Recent` & `⌘K`.
pub const MAX_RECENT_FILES: usize = 8;

/// Classification of a file dropped onto the Studio window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DroppedFileKind {
  /// Canonical `.specdraw.yaml` / `.specdraw.json` (or `.specdraw` / `.yaml` / `.yml` / `.json`) IR file.
  IrDocument,
  /// Mermaid source file (`.mmd` / `.mermaid`) routed through the unified importer.
  Mermaid,
  /// SQL DDL schema file (`.sql` / `.ddl`) routed through the SQL -> ER importer.
  Sql,
  /// Rust `Cargo.toml` or `cargo metadata` JSON routed through the Cargo -> Arch/C4 importer.
  Cargo,
  /// OpenAPI 3.x YAML/JSON specification routed through the OpenAPI importer.
  OpenApi,
  /// Docker Compose YAML (`docker-compose.yml` / `compose.yaml`) routed through the Compose importer.
  Compose,
  /// Prisma Schema (`*.prisma`) routed through the Prisma -> ER importer.
  Prisma,
  /// Kubernetes YAML/JSON manifest routed through the Kubernetes -> Arch/C4 importer.
  Kubernetes,
  /// Protocol Buffers schema (`.proto`) routed through the Protobuf importer.
  Protobuf,
  /// GraphQL SDL schema (`.graphql` / `.gql`) routed through the GraphQL importer.
  GraphQl,
  /// Terraform / OpenTofu configuration (`.tf` / `.tofu` / `.tf.json`) routed through the Terraform importer.
  Terraform,
  /// GitHub Actions workflow (`.github/workflows/*.yml`) routed through the GHA importer.
  GitHubActions,
  /// Any other extension not directly supported for drop-open.
  Unsupported,
}

impl DroppedFileKind {
  /// Returns the concrete external import format if this dropped file should be imported.
  #[must_use]
  pub const fn import_source_format(self) -> Option<CoreSourceFormat> {
    match self {
      Self::Mermaid => Some(CoreSourceFormat::Mermaid),
      Self::Sql => Some(CoreSourceFormat::Sql),
      Self::Cargo => Some(CoreSourceFormat::Cargo),
      Self::OpenApi => Some(CoreSourceFormat::OpenApi),
      Self::Compose => Some(CoreSourceFormat::Compose),
      Self::Prisma => Some(CoreSourceFormat::Prisma),
      Self::Kubernetes => Some(CoreSourceFormat::Kubernetes),
      Self::Protobuf => Some(CoreSourceFormat::Protobuf),
      Self::GraphQl => Some(CoreSourceFormat::GraphQl),
      Self::Terraform => Some(CoreSourceFormat::Terraform),
      Self::GitHubActions => Some(CoreSourceFormat::GitHubActions),
      Self::IrDocument | Self::Unsupported => None,
    }
  }
}

/// Classifies an OS file path dropped onto the Studio window by filename/extension (case-insensitive).
#[must_use]
pub fn classify_dropped_file(path: &Path) -> DroppedFileKind {
  if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
    let lower = name.to_ascii_lowercase();
    if lower == "cargo.toml" {
      return DroppedFileKind::Cargo;
    }
    if lower == "compose.yml"
      || lower == "compose.yaml"
      || (lower.starts_with("docker-compose.")
        && (lower.ends_with(".yml") || lower.ends_with(".yaml")))
      || lower.ends_with(".compose.yml")
      || lower.ends_with(".compose.yaml")
    {
      return DroppedFileKind::Compose;
    }
    if lower.ends_with(".tf.json") {
      return DroppedFileKind::Terraform;
    }
  }
  let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
    return DroppedFileKind::Unsupported;
  };
  match ext.to_ascii_lowercase().as_str() {
    "yaml" | "yml" | "json" | "specdraw" => DroppedFileKind::IrDocument,
    "mmd" | "mermaid" => DroppedFileKind::Mermaid,
    "sql" | "ddl" => DroppedFileKind::Sql,
    "prisma" => DroppedFileKind::Prisma,
    "proto" => DroppedFileKind::Protobuf,
    "graphql" | "gql" | "graphqls" => DroppedFileKind::GraphQl,
    "tf" | "tofu" => DroppedFileKind::Terraform,
    _ => DroppedFileKind::Unsupported,
  }
}

/// Refines [`classify_dropped_file`] using file content so generic `.yaml`/`.yml`/`.json`
/// files containing OpenAPI 3.x specs or `cargo metadata` JSON are automatically routed
/// through the external importer instead of failing IR parsing.
#[must_use]
pub fn classify_dropped_file_with_content(path: &Path, content: &str) -> DroppedFileKind {
  let by_path = classify_dropped_file(path);
  if by_path != DroppedFileKind::IrDocument {
    return by_path;
  }
  let name_lower = path
    .file_name()
    .and_then(|n| n.to_str())
    .map(str::to_ascii_lowercase)
    .unwrap_or_default();
  if name_lower.ends_with(".specdraw")
    || name_lower.ends_with(".specdraw.yaml")
    || name_lower.ends_with(".specdraw.yml")
    || name_lower.ends_with(".specdraw.json")
  {
    return DroppedFileKind::IrDocument;
  }
  match detect_source_format(content, path.to_str()) {
    Ok(CoreSourceFormat::OpenApi) => DroppedFileKind::OpenApi,
    Ok(CoreSourceFormat::Compose) => DroppedFileKind::Compose,
    Ok(CoreSourceFormat::Prisma) => DroppedFileKind::Prisma,
    Ok(CoreSourceFormat::Kubernetes) => DroppedFileKind::Kubernetes,
    Ok(CoreSourceFormat::Protobuf) => DroppedFileKind::Protobuf,
    Ok(CoreSourceFormat::GraphQl) => DroppedFileKind::GraphQl,
    Ok(CoreSourceFormat::Terraform) => DroppedFileKind::Terraform,
    Ok(CoreSourceFormat::GitHubActions) => DroppedFileKind::GitHubActions,
    Ok(CoreSourceFormat::Cargo) => DroppedFileKind::Cargo,
    Ok(CoreSourceFormat::Sql) => DroppedFileKind::Sql,
    Ok(CoreSourceFormat::Mermaid) => DroppedFileKind::Mermaid,
    _ => DroppedFileKind::IrDocument,
  }
}

/// Formats a compact human-readable label (`parent/filename`) for menus and command lists.
#[must_use]
pub fn format_recent_label(path: &Path) -> String {
  let file_name = path
    .file_name()
    .and_then(|n| n.to_str())
    .unwrap_or_else(|| path.to_str().unwrap_or("diagram"));
  if let Some(parent_name) = path
    .parent()
    .and_then(|p| p.file_name())
    .and_then(|n| n.to_str())
    .filter(|s| !s.is_empty())
  {
    format!("{parent_name}/{file_name}")
  } else {
    file_name.to_owned()
  }
}

/// Returns the standard OS configuration path for `SpecDraw`'s `recent.json` store.
#[must_use]
pub fn default_recent_store_path() -> Option<PathBuf> {
  #[cfg(target_os = "macos")]
  {
    std::env::var_os("HOME").map(|home| {
      PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("SpecDraw")
        .join("recent.json")
    })
  }
  #[cfg(target_os = "windows")]
  {
    std::env::var_os("APPDATA")
      .map(|appdata| PathBuf::from(appdata).join("SpecDraw").join("recent.json"))
  }
  #[cfg(not(any(target_os = "macos", target_os = "windows")))]
  {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
      return Some(PathBuf::from(xdg).join("specdraw").join("recent.json"));
    }
    std::env::var_os("HOME").map(|home| {
      PathBuf::from(home)
        .join(".config")
        .join("specdraw")
        .join("recent.json")
    })
  }
}

/// Loads persisted recent file paths from `store_path`, deduplicating and capping at
/// [`MAX_RECENT_FILES`]. Missing or malformed files yield an empty list cleanly.
#[must_use]
pub fn load_recent_files_from(store_path: &Path) -> Vec<PathBuf> {
  let Ok(raw) = fs::read_to_string(store_path) else {
    return Vec::new();
  };
  let Ok(entries) = serde_json::from_str::<Vec<String>>(&raw) else {
    return Vec::new();
  };
  let mut out = Vec::new();
  for entry in entries {
    let trimmed = entry.trim();
    if trimmed.is_empty() {
      continue;
    }
    let path = PathBuf::from(trimmed);
    if !out.contains(&path) {
      out.push(path);
      if out.len() >= MAX_RECENT_FILES {
        break;
      }
    }
  }
  out
}

/// Atomically persists `paths` (up to [`MAX_RECENT_FILES`]) as JSON to `store_path`.
pub fn save_recent_files_to(store_path: &Path, paths: &[PathBuf]) -> Result<(), String> {
  if let Some(parent) = store_path.parent()
    && !parent.as_os_str().is_empty()
  {
    fs::create_dir_all(parent).map_err(|e| {
      format!(
        "failed to create recent-files directory {}: {e}",
        parent.display()
      )
    })?;
  }
  let serialized: Vec<String> = paths
    .iter()
    .take(MAX_RECENT_FILES)
    .map(|p| p.to_string_lossy().into_owned())
    .collect();
  let json = serde_json::to_string_pretty(&serialized)
    .map_err(|e| format!("failed to serialize recent files: {e}"))?;

  let file_name = store_path
    .file_name()
    .and_then(|n| n.to_str())
    .unwrap_or("recent.json");
  let tmp_name = format!(".{file_name}.{}.tmp", std::process::id());
  let tmp_path = store_path.with_file_name(tmp_name);
  fs::write(&tmp_path, json).map_err(|e| {
    format!(
      "failed to write temp recent-files store {}: {e}",
      tmp_path.display()
    )
  })?;
  if let Err(err) = fs::rename(&tmp_path, store_path) {
    let _ = fs::remove_file(&tmp_path);
    return Err(format!(
      "failed to commit recent-files store {}: {err}",
      store_path.display()
    ));
  }
  Ok(())
}

/// Records `path` at the front of `list` (deduplicated and capped at [`MAX_RECENT_FILES`])
/// and atomically persists to `store_path` when supplied.
#[must_use]
pub fn record_recent_file(
  mut list: Vec<PathBuf>,
  path: &Path,
  store_path: Option<&Path>,
) -> Vec<PathBuf> {
  let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
  list.retain(|existing| existing != &canonical && existing != path);
  list.insert(0, canonical);
  list.truncate(MAX_RECENT_FILES);
  if let Some(store) = store_path {
    let _ = save_recent_files_to(store, &list);
  }
  list
}

/// Removes `path` from `list` (e.g. after detecting it no longer exists on disk)
/// and persists the pruned list to `store_path` when supplied.
#[must_use]
pub fn remove_recent_file(
  mut list: Vec<PathBuf>,
  path: &Path,
  store_path: Option<&Path>,
) -> Vec<PathBuf> {
  list.retain(|existing| existing != path);
  if let Some(store) = store_path {
    let _ = save_recent_files_to(store, &list);
  }
  list
}

/// Clears all entries in `store_path` (persisting an empty array).
pub fn clear_recent_files(store_path: Option<&Path>) -> Result<(), String> {
  if let Some(store) = store_path {
    save_recent_files_to(store, &[])?;
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;
  use tempfile::tempdir;

  #[test]
  fn classifies_dropped_files_by_extension_case_insensitively() {
    assert_eq!(
      classify_dropped_file(Path::new("/tmp/arch.specdraw.yaml")),
      DroppedFileKind::IrDocument
    );
    assert_eq!(
      classify_dropped_file(Path::new("/tmp/flow.YML")),
      DroppedFileKind::IrDocument
    );
    assert_eq!(
      classify_dropped_file(Path::new("/tmp/er.specdraw.JSON")),
      DroppedFileKind::IrDocument
    );
    assert_eq!(
      classify_dropped_file(Path::new("/tmp/service.specdraw")),
      DroppedFileKind::IrDocument
    );
    assert_eq!(
      classify_dropped_file(Path::new("/tmp/SERVICE.SPECDRAW")),
      DroppedFileKind::IrDocument
    );
    assert_eq!(
      classify_dropped_file(Path::new("/tmp/order.mmd")),
      DroppedFileKind::Mermaid
    );
    assert_eq!(
      classify_dropped_file(Path::new("/tmp/seq.MERMAID")),
      DroppedFileKind::Mermaid
    );
    assert_eq!(
      classify_dropped_file(Path::new("/tmp/schema.sql")),
      DroppedFileKind::Sql
    );
    assert_eq!(
      classify_dropped_file(Path::new("/tmp/MIGRATION.DDL")),
      DroppedFileKind::Sql
    );
    assert_eq!(
      classify_dropped_file(Path::new("/repo/Cargo.toml")),
      DroppedFileKind::Cargo
    );
    assert_eq!(
      classify_dropped_file(Path::new("/repo/docker-compose.yml")),
      DroppedFileKind::Compose
    );
    assert_eq!(
      classify_dropped_file(Path::new("/repo/prisma/schema.prisma")),
      DroppedFileKind::Prisma
    );
    assert_eq!(
      classify_dropped_file(Path::new("/repo/api/orders.proto")),
      DroppedFileKind::Protobuf
    );
    assert_eq!(
      classify_dropped_file(Path::new("/repo/api/schema.graphql")),
      DroppedFileKind::GraphQl
    );
    assert_eq!(
      classify_dropped_file(Path::new("/tmp/diagram.png")),
      DroppedFileKind::Unsupported
    );
    assert_eq!(
      classify_dropped_file(Path::new("/tmp/README")),
      DroppedFileKind::Unsupported
    );

    assert_eq!(
      classify_dropped_file_with_content(
        Path::new("/tmp/openapi.yaml"),
        "openapi: 3.1.0\ninfo:\n  title: Demo\n  version: 1.0\npaths: {}\n"
      ),
      DroppedFileKind::OpenApi
    );
    assert_eq!(
      classify_dropped_file_with_content(
        Path::new("/tmp/meta.json"),
        r#"{"packages":[],"workspace_members":[],"version":1}"#
      ),
      DroppedFileKind::Cargo
    );
    assert_eq!(
      classify_dropped_file_with_content(
        Path::new("/tmp/deploy.yaml"),
        "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: api\n"
      ),
      DroppedFileKind::Kubernetes
    );
    assert_eq!(
      classify_dropped_file(Path::new("/tmp/main.tf")),
      DroppedFileKind::Terraform
    );
    assert_eq!(
      classify_dropped_file(Path::new("/tmp/stack.tofu")),
      DroppedFileKind::Terraform
    );
    assert_eq!(
      classify_dropped_file(Path::new("/tmp/infra.tf.json")),
      DroppedFileKind::Terraform
    );
    assert_eq!(
      classify_dropped_file_with_content(
        Path::new("/tmp/.github/workflows/ci.yml"),
        "name: CI\non: push\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - run: cargo test\n"
      ),
      DroppedFileKind::GitHubActions
    );
    assert_eq!(
      classify_dropped_file_with_content(
        Path::new("/tmp/arch.specdraw.yaml"),
        "version: \"0.1\"\nmeta:\n  title: Demo\ndiagram:\n  kind: arch\n"
      ),
      DroppedFileKind::IrDocument
    );
  }

  #[test]
  fn recent_files_dedup_cap_persist_remove_and_clear_atomically() {
    let dir = tempdir().expect("tempdir");
    let store = dir.path().join("nested").join("recent.json");

    // Missing store returns empty list without error.
    assert!(load_recent_files_from(&store).is_empty());

    let mut list = Vec::new();
    for i in 0..10 {
      let f = dir.path().join(format!("diagram-{i}.specdraw.yaml"));
      fs::write(&f, "meta: {}").expect("seed file");
      list = record_recent_file(list, &f, Some(&store));
    }
    assert_eq!(list.len(), MAX_RECENT_FILES);
    assert!(list[0].ends_with("diagram-9.specdraw.yaml"));
    assert!(list[7].ends_with("diagram-2.specdraw.yaml"));

    // Re-recording an existing entry promotes it to index 0 without duplicating.
    let promoted = list[4].clone();
    list = record_recent_file(list, &promoted, Some(&store));
    assert_eq!(list.len(), MAX_RECENT_FILES);
    assert_eq!(list[0], promoted);

    // Reload from disk matches exactly.
    let reloaded = load_recent_files_from(&store);
    assert_eq!(reloaded, list);

    // Removing an entry persists immediately.
    let removed = remove_recent_file(reloaded, &promoted, Some(&store));
    assert_eq!(removed.len(), MAX_RECENT_FILES - 1);
    assert!(!removed.contains(&promoted));
    assert_eq!(load_recent_files_from(&store), removed);

    // Clear resets store to empty.
    clear_recent_files(Some(&store)).expect("clear");
    assert!(load_recent_files_from(&store).is_empty());

    // Malformed JSON recovers gracefully to empty list.
    fs::write(&store, "{not-valid-json").expect("corrupt store");
    assert!(load_recent_files_from(&store).is_empty());
  }

  #[test]
  fn formats_compact_parent_and_filename_labels() {
    assert_eq!(
      format_recent_label(Path::new("/Users/hal/docs/arch.specdraw.yaml")),
      "docs/arch.specdraw.yaml"
    );
    assert_eq!(
      format_recent_label(Path::new("solo.specdraw.json")),
      "solo.specdraw.json"
    );
  }
}
