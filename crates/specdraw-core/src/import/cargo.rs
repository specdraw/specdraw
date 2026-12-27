//! Zero-dependency deterministic `cargo metadata` JSON & `Cargo.toml` importer
//! producing publication-grade layered [`ArchDiagram`] (default) or [`C4Diagram`] (`--to c4`).
//!
//! - Parses `cargo metadata --format-version 1` JSON (both full and `--no-deps`)
//!   as well as lightweight workspace / single-package `Cargo.toml` manifests.
//! - Computes cycle-safe topological swimlanes for internal workspace crates,
//!   separates internal crates from external crates.io dependencies, applies
//!   transitive external-edge pruning and barycenter horizontal ordering to minimize
//!   crossings, and folds long external dependency tails into a compact summary card.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde::Deserialize;

use crate::convert::compute_editorial_slots;
use crate::ir::{
  ArchDiagram, ArchEdge, ArchLayer, ArchNode, ArchShape, C4Boundary, C4BoundaryKind, C4Diagram,
  C4Element, C4ElementKind, C4Level, C4Relation, CanvasConfig, Diagram, Document, EdgeKind,
  FlowDirection, LegendItem, Meta, Overrides, ThemeConfig, Tone, default_ir_version,
};

use super::mermaid::{sanitize_id, slugify};
use super::{
  ImportError, ImportOptions, ImportResult, ImportSourceFormat, ImportTargetKind, ImportWarning,
  derive_import_slug,
};

/// Maximum number of individual external crate cards displayed before collapsing the tail.
const MAX_EXTERNAL_CARDS: usize = 4;
/// Maximum number of internal workspace swimlanes.
const MAX_INTERNAL_LAYERS: usize = 4;

// ============================================================================
// Public Entry Point
// ============================================================================

/// Imports `cargo metadata --format-version 1` JSON or a `Cargo.toml` manifest into
/// a layered [`ArchDiagram`] (default / `--to arch`) or [`C4Diagram`] (`--to c4`).
pub fn import_cargo(input: &str, options: &ImportOptions) -> Result<ImportResult, ImportError> {
  let trimmed = input.trim();
  if trimmed.is_empty() {
    return Err(ImportError::EmptyInput);
  }

  let as_c4 = match options.target_kind {
    ImportTargetKind::Auto | ImportTargetKind::Arch => false,
    ImportTargetKind::C4 => true,
    other => {
      return Err(ImportError::ParseError {
        line: 1,
        message: format!(
          "target kind '{}' is not supported for 'cargo' input (expected 'auto', 'arch', or 'c4')",
          other.as_str()
        ),
      });
    }
  };

  let (graph, source_kind, warnings) = if trimmed.starts_with('{') {
    let (g, w) = parse_cargo_metadata_json(trimmed)?;
    (g, "cargo_metadata".to_owned(), w)
  } else {
    let (g, w) = parse_cargo_toml(trimmed, options.source_name.as_deref())?;
    (g, "cargo_toml".to_owned(), w)
  };

  let document = if as_c4 {
    build_c4_document(&graph, options)
  } else {
    build_arch_document(&graph, options)
  };

  Ok(ImportResult {
    document,
    source_format: ImportSourceFormat::Cargo,
    source_kind,
    warnings,
  })
}

// ============================================================================
// Normalized Cargo Dependency Graph
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CrateRole {
  App,
  Lib,
  ProcMacro,
  WorkspaceRoot,
}

impl CrateRole {
  const fn short_tag(self) -> &'static str {
    match self {
      Self::App => "bin",
      Self::Lib => "lib",
      Self::ProcMacro => "proc-macro",
      Self::WorkspaceRoot => "workspace",
    }
  }

  const fn arch_shape(self, is_foundational: bool) -> ArchShape {
    match self {
      Self::App => ArchShape::Card,
      Self::ProcMacro => ArchShape::Macro,
      Self::Lib => {
        if is_foundational {
          ArchShape::Kernel
        } else {
          ArchShape::Card
        }
      }
      Self::WorkspaceRoot => ArchShape::Container,
    }
  }
}

#[derive(Debug, Clone)]
struct CargoCrateNode {
  id: String,
  name: String,
  version: Option<String>,
  description: Option<String>,
  role: CrateRole,
  is_external: bool,
  dashed: bool,
}

#[derive(Debug, Clone)]
struct CargoGraph {
  workspace_title: String,
  crates: Vec<CargoCrateNode>,
  /// Directed edges `(from_idx, to_idx)` where `from` depends on `to`.
  edges: Vec<(usize, usize)>,
}

// ============================================================================
// Parser A: `cargo metadata --format-version 1` JSON
// ============================================================================

#[derive(Debug, Deserialize)]
struct CargoMetadataJson {
  #[serde(default)]
  packages: Vec<MetaPackage>,
  #[serde(default)]
  workspace_members: Vec<String>,
  #[serde(default)]
  resolve: Option<MetaResolve>,
  #[serde(default)]
  workspace_root: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MetaPackage {
  id: String,
  name: String,
  #[serde(default)]
  version: String,
  #[serde(default)]
  source: Option<String>,
  #[serde(default)]
  description: Option<String>,
  #[serde(default)]
  targets: Vec<MetaTarget>,
  #[serde(default)]
  dependencies: Vec<MetaDep>,
}

#[derive(Debug, Deserialize)]
struct MetaTarget {
  #[serde(default)]
  kind: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct MetaDep {
  name: String,
  #[serde(default)]
  kind: Option<String>,
  #[serde(default)]
  req: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MetaResolve {
  #[serde(default)]
  nodes: Vec<MetaResolveNode>,
}

#[derive(Debug, Deserialize)]
struct MetaResolveNode {
  id: String,
  #[serde(default)]
  deps: Vec<MetaResolveDep>,
}

#[derive(Debug, Deserialize)]
struct MetaResolveDep {
  pkg: String,
  #[serde(default)]
  dep_kinds: Vec<MetaDepKind>,
}

#[derive(Debug, Deserialize)]
struct MetaDepKind {
  #[serde(default)]
  kind: Option<String>,
}

fn parse_cargo_metadata_json(input: &str) -> Result<(CargoGraph, Vec<ImportWarning>), ImportError> {
  let meta: CargoMetadataJson =
    serde_json::from_str(input).map_err(|err| ImportError::ParseError {
      line: err.line().max(1),
      message: format!("failed to parse `cargo metadata` JSON: {err}"),
    })?;

  if meta.packages.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "`cargo metadata` JSON contains no packages".to_owned(),
    });
  }

  let pkg_by_id: HashMap<&str, &MetaPackage> =
    meta.packages.iter().map(|p| (p.id.as_str(), p)).collect();

  // Identify workspace member package IDs deterministically.
  let mut member_ids: Vec<&str> = meta
    .workspace_members
    .iter()
    .map(String::as_str)
    .filter(|id| pkg_by_id.contains_key(id))
    .collect();
  if member_ids.is_empty() {
    member_ids = meta
      .packages
      .iter()
      .filter(|p| p.source.is_none())
      .map(|p| p.id.as_str())
      .collect();
  }
  if member_ids.is_empty() {
    member_ids = meta.packages.iter().map(|p| p.id.as_str()).collect();
  }
  let member_set: HashSet<&str> = member_ids.iter().copied().collect();

  // Build normalized internal workspace nodes.
  let mut seq = 0usize;
  let mut used_ids: HashSet<String> = HashSet::new();
  let mut crates: Vec<CargoCrateNode> = Vec::new();
  let mut idx_by_pkg_id: HashMap<&str, usize> = HashMap::new();
  let mut idx_by_member_name: HashMap<String, usize> = HashMap::new();

  for pkg_id in &member_ids {
    let Some(pkg) = pkg_by_id.get(pkg_id) else {
      continue;
    };
    let node_id = unique_crate_id(&pkg.name, false, &mut used_ids, &mut seq);
    let idx = crates.len();
    crates.push(CargoCrateNode {
      id: node_id,
      name: pkg.name.clone(),
      version: (!pkg.version.is_empty()).then(|| pkg.version.clone()),
      description: pkg
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned),
      role: infer_role_from_targets(&pkg.targets),
      is_external: false,
      dashed: false,
    });
    idx_by_pkg_id.insert(pkg.id.as_str(), idx);
    idx_by_member_name.insert(pkg.name.to_ascii_lowercase(), idx);
  }

  // Extract direct normal dependencies of every workspace member.
  let mut internal_edges: HashSet<(usize, usize)> = HashSet::new();
  // Map external crate name -> (version, set of dependent internal member indices).
  let mut ext_deps: BTreeMap<String, (Option<String>, HashSet<usize>)> = BTreeMap::new();

  let resolve_by_id: HashMap<&str, &MetaResolveNode> = meta
    .resolve
    .as_ref()
    .map(|r| r.nodes.iter().map(|n| (n.id.as_str(), n)).collect())
    .unwrap_or_default();

  for pkg_id in &member_ids {
    let Some(&from_idx) = idx_by_pkg_id.get(pkg_id) else {
      continue;
    };
    if let Some(rnode) = resolve_by_id.get(pkg_id) {
      for dep in &rnode.deps {
        // Keep only normal runtime/compile dependencies (empty dep_kinds defaults to normal).
        let is_normal = dep.dep_kinds.is_empty() || dep.dep_kinds.iter().any(|k| k.kind.is_none());
        if !is_normal {
          continue;
        }
        if member_set.contains(dep.pkg.as_str()) {
          if let Some(&to_idx) = idx_by_pkg_id.get(dep.pkg.as_str())
            && to_idx != from_idx
          {
            internal_edges.insert((from_idx, to_idx));
          }
        } else if let Some(ext_pkg) = pkg_by_id.get(dep.pkg.as_str()) {
          let entry = ext_deps.entry(ext_pkg.name.clone()).or_insert_with(|| {
            (
              (!ext_pkg.version.is_empty()).then(|| ext_pkg.version.clone()),
              HashSet::new(),
            )
          });
          entry.1.insert(from_idx);
        }
      }
    } else if let Some(pkg) = pkg_by_id.get(pkg_id) {
      // `--no-deps` mode: fall back to declared `package.dependencies`.
      for dep in &pkg.dependencies {
        if dep.kind.is_some() {
          continue;
        }
        if let Some(&to_idx) = idx_by_member_name.get(&dep.name.to_ascii_lowercase()) {
          if to_idx != from_idx {
            internal_edges.insert((from_idx, to_idx));
          }
        } else {
          let ver = dep
            .req
            .as_deref()
            .map(|r| r.trim().trim_start_matches('^').to_owned())
            .filter(|s| !s.is_empty() && s != "*");
          let entry = ext_deps
            .entry(dep.name.clone())
            .or_insert_with(|| (ver, HashSet::new()));
          entry.1.insert(from_idx);
        }
      }
    }
  }

  let (crates, edges) =
    assemble_graph_with_folded_externals(crates, internal_edges, ext_deps, &mut used_ids, &mut seq);

  let workspace_title = derive_workspace_title(meta.workspace_root.as_deref(), &crates);
  Ok((
    CargoGraph {
      workspace_title,
      crates,
      edges,
    },
    Vec::new(),
  ))
}

fn infer_role_from_targets(targets: &[MetaTarget]) -> CrateRole {
  let mut has_bin = false;
  for t in targets {
    for k in &t.kind {
      match k.as_str() {
        "proc-macro" => return CrateRole::ProcMacro,
        "bin" => has_bin = true,
        _ => {}
      }
    }
  }
  if has_bin {
    CrateRole::App
  } else {
    CrateRole::Lib
  }
}

// ============================================================================
// Parser B: Lightweight Zero-Dep `Cargo.toml` Manifest Parser
// ============================================================================

fn parse_cargo_toml(
  input: &str,
  source_name: Option<&str>,
) -> Result<(CargoGraph, Vec<ImportWarning>), ImportError> {
  let mut warnings = Vec::new();
  let mut section = String::new();
  let mut package_name: Option<String> = None;
  let mut package_version: Option<String> = None;
  let mut package_desc: Option<String> = None;
  let mut workspace_version: Option<String> = None;
  let mut workspace_members: Vec<String> = Vec::new();

  // Direct dependencies: `(name, version_opt, is_path_dep)`
  let mut deps: Vec<(String, Option<String>, bool)> = Vec::new();
  let mut ws_deps: Vec<(String, Option<String>, bool)> = Vec::new();

  let logical_lines = collect_toml_logical_lines(input);
  for (line_no, line) in logical_lines {
    if line.starts_with('[') && line.ends_with(']') {
      section = line
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim()
        .to_owned();
      continue;
    }
    let Some((raw_key, raw_val)) = line.split_once('=') else {
      continue;
    };
    let key = raw_key.trim().trim_matches(|c| c == '"' || c == '\'');
    let val = raw_val.trim();

    match section.as_str() {
      "package" => match key {
        "name" => package_name = parse_toml_string(val),
        "version" => package_version = parse_toml_string(val),
        "description" => package_desc = parse_toml_string(val),
        _ => {}
      },
      "workspace.package" => {
        if key == "version" {
          workspace_version = parse_toml_string(val);
        }
      }
      "workspace" => {
        if key == "members" {
          for member in parse_toml_string_array(val) {
            if member.contains('*') || member.contains('?') {
              warnings.push(ImportWarning::new(
                line_no,
                "CARGO_GLOB_MEMBER",
                format!(
                  "Glob workspace member '{member}' cannot be expanded from Cargo.toml alone; pipe `cargo metadata --format-version 1` for full crate discovery."
                ),
              ));
            } else {
              workspace_members.push(member);
            }
          }
        }
      }
      "dependencies" => {
        if let Some((ver, is_path)) = parse_toml_dep_spec(val) {
          deps.push((key.to_owned(), ver, is_path));
        }
      }
      "workspace.dependencies" => {
        if let Some((ver, is_path)) = parse_toml_dep_spec(val) {
          ws_deps.push((key.to_owned(), ver, is_path));
        }
      }
      s if s.starts_with("dependencies.") => {
        let dep_name = s.trim_start_matches("dependencies.").trim();
        if !dep_name.is_empty() && key == "version" {
          deps.push((dep_name.to_owned(), parse_toml_string(val), false));
        } else if !dep_name.is_empty() && key == "path" {
          deps.push((dep_name.to_owned(), None, true));
        }
      }
      s if s.starts_with("target.") && s.ends_with(".dependencies") => {
        if let Some((ver, is_path)) = parse_toml_dep_spec(val) {
          deps.push((key.to_owned(), ver, is_path));
        }
      }
      _ => {}
    }
  }

  let mut seq = 0usize;
  let mut used_ids: HashSet<String> = HashSet::new();
  let mut crates: Vec<CargoCrateNode> = Vec::new();
  let mut internal_edges: HashSet<(usize, usize)> = HashSet::new();
  let mut ext_deps: BTreeMap<String, (Option<String>, HashSet<usize>)> = BTreeMap::new();

  if let Some(pkg_name) = package_name {
    // Single package (or root package + workspace).
    let root_id = unique_crate_id(&pkg_name, false, &mut used_ids, &mut seq);
    crates.push(CargoCrateNode {
      id: root_id,
      name: pkg_name.clone(),
      version: package_version.or_else(|| workspace_version.clone()),
      description: package_desc,
      role: CrateRole::App,
      is_external: false,
      dashed: false,
    });

    let mut path_idx_by_name: HashMap<String, usize> = HashMap::new();
    for (dep_name, ver, is_path) in deps {
      if is_path {
        let target_idx = if let Some(&existing) = path_idx_by_name.get(&dep_name) {
          existing
        } else {
          let idx = crates.len();
          let nid = unique_crate_id(&dep_name, false, &mut used_ids, &mut seq);
          crates.push(CargoCrateNode {
            id: nid,
            name: dep_name.clone(),
            version: ver,
            description: None,
            role: CrateRole::Lib,
            is_external: false,
            dashed: false,
          });
          path_idx_by_name.insert(dep_name, idx);
          idx
        };
        internal_edges.insert((0, target_idx));
      } else {
        let entry = ext_deps
          .entry(dep_name)
          .or_insert_with(|| (ver, HashSet::new()));
        entry.1.insert(0);
      }
    }

    let (crates, edges) = assemble_graph_with_folded_externals(
      crates,
      internal_edges,
      ext_deps,
      &mut used_ids,
      &mut seq,
    );
    return Ok((
      CargoGraph {
        workspace_title: format!("{pkg_name} Crate Architecture"),
        crates,
        edges,
      },
      warnings,
    ));
  }

  // Virtual workspace `Cargo.toml` (`[workspace]`).
  if workspace_members.is_empty() && ws_deps.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "Cargo.toml contains neither [package] nor [workspace] members/dependencies"
        .to_owned(),
    });
  }

  let mut path_member_names: HashSet<String> = HashSet::new();
  for (name, _, is_path) in &ws_deps {
    if *is_path {
      path_member_names.insert(name.to_ascii_lowercase());
    }
  }

  let mut member_indices: Vec<usize> = Vec::new();
  let mut member_idx_by_name: HashMap<String, usize> = HashMap::new();
  for member_path in &workspace_members {
    let crate_name = Path::new(member_path)
      .file_name()
      .and_then(|n| n.to_str())
      .unwrap_or(member_path.as_str())
      .to_owned();
    let lower = crate_name.to_ascii_lowercase();
    let role = if lower.ends_with("-cli")
      || lower.ends_with("-app")
      || lower.ends_with("-studio")
      || lower.ends_with("-server")
      || lower.ends_with("-bin")
    {
      CrateRole::App
    } else if lower.contains("macro") || lower.contains("derive") {
      CrateRole::ProcMacro
    } else {
      CrateRole::Lib
    };
    let idx = crates.len();
    let nid = unique_crate_id(&crate_name, false, &mut used_ids, &mut seq);
    crates.push(CargoCrateNode {
      id: nid,
      name: crate_name,
      version: workspace_version.clone(),
      description: None,
      role,
      is_external: false,
      dashed: false,
    });
    member_indices.push(idx);
    member_idx_by_name.insert(lower, idx);
  }

  // If no explicit members were resolved (e.g., glob-only `[workspace]`), add a root node.
  if member_indices.is_empty() {
    let root_name = source_name
      .and_then(|p| Path::new(p).parent()?.file_name()?.to_str())
      .filter(|s| !s.is_empty())
      .unwrap_or("workspace")
      .to_owned();
    let nid = unique_crate_id(&root_name, false, &mut used_ids, &mut seq);
    crates.push(CargoCrateNode {
      id: nid,
      name: root_name,
      version: workspace_version.clone(),
      description: Some("Cargo workspace".to_owned()),
      role: CrateRole::WorkspaceRoot,
      is_external: false,
      dashed: false,
    });
    member_indices.push(0);
  }

  // Connect non-core workspace members to path-declared internal workspace libs when present.
  let mut shared_core_indices: Vec<usize> = Vec::new();
  for name in &path_member_names {
    if let Some(&idx) = member_idx_by_name.get(name) {
      shared_core_indices.push(idx);
    }
  }
  shared_core_indices.sort_unstable();

  if !shared_core_indices.is_empty() {
    for &m_idx in &member_indices {
      if !shared_core_indices.contains(&m_idx) {
        for &core_idx in &shared_core_indices {
          internal_edges.insert((m_idx, core_idx));
        }
      }
    }
  }

  // Wire `[workspace.dependencies]` external crates to core crates (or all members if flat).
  let dep_owners: Vec<usize> = if !shared_core_indices.is_empty() {
    shared_core_indices
  } else {
    member_indices.clone()
  };
  for (dep_name, ver, is_path) in ws_deps {
    if is_path {
      continue;
    }
    let entry = ext_deps
      .entry(dep_name)
      .or_insert_with(|| (ver, HashSet::new()));
    for &owner in &dep_owners {
      entry.1.insert(owner);
    }
  }

  // If workspace had multiple members and zero edges at all, add a Workspace Root node so
  // the diagram forms a clean connected hierarchy instead of disconnected cards.
  if internal_edges.is_empty() && ext_deps.is_empty() && crates.len() > 1 {
    let root_idx = crates.len();
    let nid = unique_crate_id("workspace_root", false, &mut used_ids, &mut seq);
    crates.push(CargoCrateNode {
      id: nid,
      name: "Cargo Workspace".to_owned(),
      version: workspace_version,
      description: None,
      role: CrateRole::WorkspaceRoot,
      is_external: false,
      dashed: false,
    });
    for m_idx in 0..root_idx {
      internal_edges.insert((root_idx, m_idx));
    }
  }

  let (crates, edges) =
    assemble_graph_with_folded_externals(crates, internal_edges, ext_deps, &mut used_ids, &mut seq);
  let ws_title = source_name
    .and_then(|p| Path::new(p).parent()?.file_name()?.to_str())
    .filter(|s| !s.is_empty())
    .map(|name| format!("{name} Workspace Architecture"))
    .unwrap_or_else(|| "Rust Workspace Architecture".to_owned());

  Ok((
    CargoGraph {
      workspace_title: ws_title,
      crates,
      edges,
    },
    warnings,
  ))
}

/// Joins multi-line `[...]` and `{...}` TOML assignments into logical lines with starting line numbers.
fn collect_toml_logical_lines(input: &str) -> Vec<(usize, String)> {
  let mut out = Vec::new();
  let mut buf = String::new();
  let mut start_line = 1usize;
  let mut bracket_depth = 0i32;
  let mut brace_depth = 0i32;

  for (idx, raw) in input.lines().enumerate() {
    let line_no = idx + 1;
    let stripped = strip_toml_comment(raw).trim();
    if stripped.is_empty() {
      continue;
    }
    if buf.is_empty() {
      start_line = line_no;
    } else {
      buf.push(' ');
    }
    buf.push_str(stripped);
    update_toml_nesting(stripped, &mut bracket_depth, &mut brace_depth);
    if bracket_depth <= 0 && brace_depth <= 0 {
      out.push((start_line, std::mem::take(&mut buf)));
      bracket_depth = 0;
      brace_depth = 0;
    }
  }
  if !buf.is_empty() {
    out.push((start_line, buf));
  }
  out
}

fn strip_toml_comment(line: &str) -> &str {
  let bytes = line.as_bytes();
  let mut in_double = false;
  let mut in_single = false;
  let mut i = 0usize;
  while i < bytes.len() {
    let b = bytes[i];
    if in_double {
      if b == b'\\' {
        i += 2;
        continue;
      }
      if b == b'"' {
        in_double = false;
      }
    } else if in_single {
      if b == b'\'' {
        in_single = false;
      }
    } else if b == b'"' {
      in_double = true;
    } else if b == b'\'' {
      in_single = true;
    } else if b == b'#' {
      return &line[..i];
    }
    i += 1;
  }
  line
}

fn update_toml_nesting(line: &str, bracket: &mut i32, brace: &mut i32) {
  let bytes = line.as_bytes();
  let mut in_double = false;
  let mut in_single = false;
  let mut i = 0usize;
  while i < bytes.len() {
    let b = bytes[i];
    if in_double {
      if b == b'\\' {
        i += 2;
        continue;
      }
      if b == b'"' {
        in_double = false;
      }
    } else if in_single {
      if b == b'\'' {
        in_single = false;
      }
    } else {
      match b {
        b'"' => in_double = true,
        b'\'' => in_single = true,
        b'[' => *bracket += 1,
        b']' => *bracket -= 1,
        b'{' => *brace += 1,
        b'}' => *brace -= 1,
        _ => {}
      }
    }
    i += 1;
  }
}

fn parse_toml_string(raw: &str) -> Option<String> {
  let t = raw.trim();
  if t.len() >= 2
    && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
  {
    Some(t[1..t.len() - 1].to_owned())
  } else {
    None
  }
}

fn parse_toml_string_array(raw: &str) -> Vec<String> {
  let t = raw.trim();
  let inner = t
    .strip_prefix('[')
    .and_then(|s| s.strip_suffix(']'))
    .unwrap_or(t);
  let mut out = Vec::new();
  for item in inner.split(',') {
    if let Some(s) = parse_toml_string(item)
      && !s.is_empty()
    {
      out.push(s);
    }
  }
  out
}

fn parse_toml_dep_spec(raw: &str) -> Option<(Option<String>, bool)> {
  let t = raw.trim();
  if let Some(ver) = parse_toml_string(t) {
    return Some((Some(ver), false));
  }
  if t.starts_with('{') && t.ends_with('}') {
    let inner = &t[1..t.len() - 1];
    let mut version = None;
    let mut is_path = false;
    for part in split_toml_inline_table(inner) {
      if let Some((k, v)) = part.split_once('=') {
        let key = k.trim();
        if key == "version" {
          version = parse_toml_string(v);
        } else if key == "path" {
          is_path = true;
        }
      }
    }
    return Some((version, is_path));
  }
  None
}

fn split_toml_inline_table(inner: &str) -> Vec<&str> {
  let mut parts = Vec::new();
  let mut start = 0usize;
  let mut depth = 0i32;
  let mut in_quote = false;
  for (idx, b) in inner.bytes().enumerate() {
    if b == b'"' && (idx == 0 || inner.as_bytes()[idx - 1] != b'\\') {
      in_quote = !in_quote;
    } else if !in_quote {
      match b {
        b'[' | b'{' => depth += 1,
        b']' | b'}' => depth = (depth - 1).max(0),
        b',' if depth == 0 => {
          parts.push(inner[start..idx].trim());
          start = idx + 1;
        }
        _ => {}
      }
    }
  }
  let tail = inner[start..].trim();
  if !tail.is_empty() {
    parts.push(tail);
  }
  parts
}

// ============================================================================
// External Dependency Reduction, Folding & Graph Assembly
// ============================================================================

fn assemble_graph_with_folded_externals(
  mut crates: Vec<CargoCrateNode>,
  internal_edges: HashSet<(usize, usize)>,
  ext_deps: BTreeMap<String, (Option<String>, HashSet<usize>)>,
  used_ids: &mut HashSet<String>,
  seq: &mut usize,
) -> (Vec<CargoCrateNode>, Vec<(usize, usize)>) {
  let internal_count = crates.len();

  // Compute reachability among internal workspace crates so we can suppress redundant
  // skip-layer external edges when a workspace crate's dependency already depends on
  // the exact same external crate (prevents spaghetti lines crossing intermediate layers).
  let mut adj: Vec<Vec<usize>> = vec![Vec::new(); internal_count];
  for &(u, v) in &internal_edges {
    if u < internal_count && v < internal_count {
      adj[u].push(v);
    }
  }
  let mut reachable: Vec<HashSet<usize>> = vec![HashSet::new(); internal_count];
  for start in 0..internal_count {
    let mut stack = adj[start].clone();
    while let Some(cur) = stack.pop() {
      if cur != start && reachable[start].insert(cur) {
        for &next in &adj[cur] {
          stack.push(next);
        }
      }
    }
  }

  // Prune transitively redundant external edges and collect ranked external crates.
  let mut pruned_exts: Vec<(String, Option<String>, Vec<usize>, usize)> = Vec::new();
  for (name, (ver, raw_owners)) in ext_deps {
    let raw_count = raw_owners.len();
    let mut kept_owners: Vec<usize> = raw_owners
      .iter()
      .copied()
      .filter(|&owner| {
        !reachable[owner]
          .iter()
          .any(|desc| raw_owners.contains(desc))
      })
      .collect();
    if kept_owners.is_empty() {
      kept_owners = raw_owners.into_iter().collect();
    }
    kept_owners.sort_unstable();
    pruned_exts.push((name, ver, kept_owners, raw_count));
  }

  // Rank external crates: shared across multiple workspace crates first, then foundational
  // ecosystem crates, then deterministic alphabetical order.
  pruned_exts.sort_by(|a, b| {
    b.3
      .cmp(&a.3)
      .then_with(|| b.2.len().cmp(&a.2.len()))
      .then_with(|| a.0.cmp(&b.0))
  });

  let mut edges: Vec<(usize, usize)> = internal_edges.into_iter().collect();
  edges.sort_unstable();

  if pruned_exts.len() <= MAX_EXTERNAL_CARDS {
    for (name, ver, owners, _) in pruned_exts {
      let ext_idx = crates.len();
      let nid = unique_crate_id(&name, true, used_ids, seq);
      crates.push(CargoCrateNode {
        id: nid,
        name,
        version: ver,
        description: None,
        role: CrateRole::Lib,
        is_external: true,
        dashed: false,
      });
      for owner in owners {
        edges.push((owner, ext_idx));
      }
    }
  } else {
    let individual_cap = MAX_EXTERNAL_CARDS.saturating_sub(1);
    let (head, tail) = pruned_exts.split_at(individual_cap);

    for (name, ver, owners, _) in head {
      let ext_idx = crates.len();
      let nid = unique_crate_id(name, true, used_ids, seq);
      crates.push(CargoCrateNode {
        id: nid,
        name: name.clone(),
        version: ver.clone(),
        description: None,
        role: CrateRole::Lib,
        is_external: true,
        dashed: false,
      });
      for &owner in owners {
        edges.push((owner, ext_idx));
      }
    }

    // Fold remaining `tail` external crates into a single compact summary card.
    let folded_idx = crates.len();
    let folded_id = unique_crate_id("ext_more", true, used_ids, seq);
    let preview_names: Vec<&str> = tail.iter().take(3).map(|(n, ..)| n.as_str()).collect();
    let subtitle = if tail.len() > 3 {
      format!("{}…", preview_names.join(", "))
    } else {
      preview_names.join(", ")
    };
    let mut folded_owners: HashSet<usize> = HashSet::new();
    for (_, _, owners, _) in tail {
      for &owner in owners {
        folded_owners.insert(owner);
      }
    }
    // Prune transitive owners for the folded summary card as well to keep routing clean.
    let mut kept_folded: Vec<usize> = folded_owners
      .iter()
      .copied()
      .filter(|&owner| {
        !reachable[owner]
          .iter()
          .any(|desc| folded_owners.contains(desc))
      })
      .collect();
    if kept_folded.is_empty() {
      kept_folded = folded_owners.into_iter().collect();
    }
    kept_folded.sort_unstable();

    crates.push(CargoCrateNode {
      id: folded_id,
      name: format!("+{} External Crates", tail.len()),
      version: None,
      description: Some(subtitle),
      role: CrateRole::Lib,
      is_external: true,
      dashed: true,
    });
    for owner in kept_folded {
      edges.push((owner, folded_idx));
    }
  }

  edges.sort_unstable();
  edges.dedup();
  (crates, edges)
}

fn unique_crate_id(
  name: &str,
  is_external: bool,
  used_ids: &mut HashSet<String>,
  seq: &mut usize,
) -> String {
  let base_raw = if is_external {
    format!("ext_{name}")
  } else {
    name.to_owned()
  };
  let mut id = sanitize_id(&base_raw, "crate", seq)
    .replace('-', "_")
    .to_ascii_lowercase();
  while !used_ids.insert(id.clone()) {
    *seq += 1;
    id = format!("{id}_{seq}");
  }
  id
}

fn derive_workspace_title(workspace_root: Option<&str>, crates: &[CargoCrateNode]) -> String {
  if let Some(root) = workspace_root
    && let Some(dir_name) = Path::new(root).file_name().and_then(|n| n.to_str())
    && !dir_name.is_empty()
  {
    return format!("{dir_name} — Cargo Workspace Architecture");
  }
  if let Some(first) = crates.iter().find(|c| !c.is_external) {
    return format!("{} — Cargo Crate Architecture", first.name);
  }
  "Cargo Workspace Architecture".to_owned()
}

// ============================================================================
// Projection 1: Layered 12-Column `ArchDiagram`
// ============================================================================

fn build_arch_document(graph: &CargoGraph, options: &ImportOptions) -> Document {
  let internal_indices: Vec<usize> = graph
    .crates
    .iter()
    .enumerate()
    .filter(|(_, c)| !c.is_external)
    .map(|(i, _)| i)
    .collect();
  let external_indices: Vec<usize> = graph
    .crates
    .iter()
    .enumerate()
    .filter(|(_, c)| c.is_external)
    .map(|(i, _)| i)
    .collect();

  // Compute incoming count among internal crates to highlight foundational core libs.
  let mut internal_in_deg: HashMap<usize, usize> = HashMap::new();
  for &(u, v) in &graph.edges {
    if !graph.crates[u].is_external && !graph.crates[v].is_external {
      *internal_in_deg.entry(v).or_insert(0) += 1;
    }
  }

  let ranks = compute_internal_ranks(&internal_indices, &graph.edges);
  let mut by_rank: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
  for &idx in &internal_indices {
    let r = ranks.get(&idx).copied().unwrap_or(0);
    by_rank.entry(r).or_default().push(idx);
  }

  // Fold internal topological ranks into at most MAX_INTERNAL_LAYERS swimlanes.
  let rank_groups: Vec<Vec<usize>> = by_rank.into_values().collect();
  let total_ranks = rank_groups.len().max(1);
  let internal_layer_count = total_ranks.clamp(1, MAX_INTERNAL_LAYERS);
  let mut folded_internal: Vec<Vec<usize>> = vec![Vec::new(); internal_layer_count];
  for (ri, group) in rank_groups.into_iter().enumerate() {
    let target = (ri * internal_layer_count) / total_ranks;
    folded_internal[target].extend(group);
  }

  let mut layers: Vec<ArchLayer> = Vec::new();
  let mut node_col_center: HashMap<usize, f32> = HashMap::new();
  let internal_tones = [Tone::Blue, Tone::Teal, Tone::Purple, Tone::Green];

  for (li, mut members) in folded_internal.into_iter().enumerate() {
    if members.is_empty() {
      continue;
    }
    members.sort_by(|&a, &b| graph.crates[a].name.cmp(&graph.crates[b].name));
    let layer_name = infer_cargo_layer_name(li, internal_layer_count, &members, &graph.crates);
    let tone = internal_tones[li % internal_tones.len()];

    let chunks: Vec<&[usize]> = members.chunks(4).collect();
    let multi = chunks.len() > 1;
    for (ci, chunk) in chunks.into_iter().enumerate() {
      let slots = compute_editorial_slots(chunk.len());
      let mut nodes = Vec::with_capacity(chunk.len());
      for (pos, &crate_idx) in chunk.iter().enumerate() {
        let c = &graph.crates[crate_idx];
        let (col, span) = slots[pos];
        node_col_center.insert(crate_idx, col + span * 0.5);
        let in_deg = internal_in_deg.get(&crate_idx).copied().unwrap_or(0);
        let is_foundational = in_deg >= 2 || (in_deg >= 1 && c.role == CrateRole::Lib);
        let subtitle = format_crate_subtitle(c);
        nodes.push(ArchNode {
          id: c.id.clone(),
          title: c.name.clone(),
          subtitle,
          shape: c.role.arch_shape(is_foundational),
          icon: None,
          row: 0,
          col: Some(col),
          span: Some(span),
          featured: is_foundational && internal_indices.len() >= 3,
          dashed: c.dashed,
          enclose: Vec::new(),
        });
      }
      layers.push(ArchLayer {
        id: if multi {
          format!("layer_ws_{}_{}", li + 1, ci + 1)
        } else {
          format!("layer_ws_{}", li + 1)
        },
        name: if multi {
          format!("{layer_name} ({})", ci + 1)
        } else {
          layer_name.clone()
        },
        tone,
        height_weight: 1.0,
        nodes,
      });
    }
  }

  // Add bottom External Dependencies swimlane ordered by parent barycenter to minimize crossings.
  if !external_indices.is_empty() {
    let mut ordered_ext = external_indices;
    ordered_ext.sort_by(|&a, &b| {
      let ba = external_barycenter(a, &graph.edges, &node_col_center);
      let bb = external_barycenter(b, &graph.edges, &node_col_center);
      ba.total_cmp(&bb)
        .then_with(|| graph.crates[a].dashed.cmp(&graph.crates[b].dashed))
        .then_with(|| graph.crates[a].name.cmp(&graph.crates[b].name))
    });

    let slots = compute_editorial_slots(ordered_ext.len());
    let mut ext_nodes = Vec::with_capacity(ordered_ext.len());
    for (pos, &crate_idx) in ordered_ext.iter().enumerate() {
      let c = &graph.crates[crate_idx];
      let (col, span) = slots[pos];
      ext_nodes.push(ArchNode {
        id: c.id.clone(),
        title: c.name.clone(),
        subtitle: format_crate_subtitle(c),
        shape: ArchShape::Card,
        icon: None,
        row: 0,
        col: Some(col),
        span: Some(span),
        featured: false,
        dashed: c.dashed,
        enclose: Vec::new(),
      });
    }
    layers.push(ArchLayer {
      id: "layer_external".to_owned(),
      name: "External Crates".to_owned(),
      tone: Tone::Slate,
      height_weight: 1.0,
      nodes: ext_nodes,
    });
  }

  // Build orthogonal ArchEdges (`Main` for internal workspace deps, `Dashed` for external crates).
  let mut has_internal_edge = false;
  let mut has_external_edge = false;
  let mut edges: Vec<ArchEdge> = Vec::with_capacity(graph.edges.len());

  for &(u, v) in &graph.edges {
    let to_external = graph.crates[v].is_external;
    if to_external {
      has_external_edge = true;
    } else {
      has_internal_edge = true;
    }
    edges.push(ArchEdge {
      id: None,
      from: graph.crates[u].id.clone(),
      to: graph.crates[v].id.clone(),
      label: None,
      kind: if to_external {
        EdgeKind::Dashed
      } else {
        EdgeKind::Main
      },
      step: None,
      bidirectional: false,
      via: None,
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

  let mut legend = Vec::new();
  if has_internal_edge {
    legend.push(LegendItem {
      kind: EdgeKind::Main,
      label: "Workspace Dependency".to_owned(),
    });
  }
  if has_external_edge {
    legend.push(LegendItem {
      kind: EdgeKind::Dashed,
      label: "External Crate".to_owned(),
    });
  }

  // When a Cargo diagram has only 2 layers, cap canvas width cleanly so aspect ratio stays <= 2.60.
  let canvas = if layers.len() <= 2 {
    CanvasConfig {
      width: Some(860),
      height: None,
      padding: 36,
    }
  } else {
    CanvasConfig::default()
  };

  let title = options
    .title
    .clone()
    .unwrap_or_else(|| graph.workspace_title.clone());
  let slug = derive_import_slug(options, &slugify(&title, "cargo-workspace"));

  Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(format!(
        "Rust Cargo dependency topology ({} internal, {} external nodes)",
        internal_indices.len(),
        graph.crates.len().saturating_sub(internal_indices.len())
      )),
      domain: Some("Rust Workspace".to_owned()),
      stack: "Rust / Cargo".to_owned(),
      caption: None,
      alt: None,
      forbidden: Vec::new(),
    },
    theme: ThemeConfig {
      preset: options.theme,
      ..ThemeConfig::default()
    },
    canvas,
    diagram: Diagram::Arch(ArchDiagram {
      layers,
      edges,
      legend,
    }),
    overrides: Overrides::default(),
  }
}

// ============================================================================
// Projection 2: `C4Diagram` (`--to c4`)
// ============================================================================

fn build_c4_document(graph: &CargoGraph, options: &ImportOptions) -> Document {
  let internal_count = graph.crates.iter().filter(|c| !c.is_external).count();
  let boundary_id = "workspace_boundary".to_owned();
  let boundaries = vec![C4Boundary {
    id: boundary_id.clone(),
    title: graph
      .workspace_title
      .split(" — ")
      .next()
      .unwrap_or("Cargo Workspace")
      .to_owned(),
    kind: C4BoundaryKind::System,
    parent: None,
    tone: Some(Tone::Blue),
  }];

  let mut elements: Vec<C4Element> = Vec::with_capacity(graph.crates.len());
  for c in &graph.crates {
    if c.is_external {
      let tech = match &c.version {
        Some(v) => Some(format!("crates.io v{v}")),
        None => Some("crates.io".to_owned()),
      };
      elements.push(C4Element {
        id: c.id.clone(),
        name: c.name.clone(),
        kind: C4ElementKind::ExternalSystem,
        icon: None,
        technology: tech,
        description: c.description.as_deref().map(|d| truncate_text(d, 44)),
        boundary: None,
        tone: Some(Tone::Slate),
        external: true,
      });
    } else {
      let kind = match c.role {
        CrateRole::App | CrateRole::WorkspaceRoot => C4ElementKind::Container,
        CrateRole::Lib | CrateRole::ProcMacro => C4ElementKind::Component,
      };
      let tone = match c.role {
        CrateRole::App => Some(Tone::Blue),
        CrateRole::ProcMacro => Some(Tone::Purple),
        CrateRole::Lib => Some(Tone::Teal),
        CrateRole::WorkspaceRoot => Some(Tone::Green),
      };
      let tech = match &c.version {
        Some(v) => Some(format!("Rust {} v{v}", c.role.short_tag())),
        None => Some(format!("Rust {}", c.role.short_tag())),
      };
      elements.push(C4Element {
        id: c.id.clone(),
        name: c.name.clone(),
        kind,
        icon: None,
        technology: tech,
        description: c.description.as_deref().map(|d| truncate_text(d, 56)),
        boundary: Some(boundary_id.clone()),
        tone,
        external: false,
      });
    }
  }

  let mut relations: Vec<C4Relation> = Vec::with_capacity(graph.edges.len());
  for &(u, v) in &graph.edges {
    let to_external = graph.crates[v].is_external;
    relations.push(C4Relation {
      id: None,
      from: graph.crates[u].id.clone(),
      to: graph.crates[v].id.clone(),
      label: Some(if to_external { "uses" } else { "depends on" }.to_owned()),
      technology: Some(if to_external { "crate" } else { "workspace" }.to_owned()),
      kind: if to_external {
        EdgeKind::Dashed
      } else {
        EdgeKind::Main
      },
      bidirectional: false,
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

  let title = options
    .title
    .clone()
    .unwrap_or_else(|| graph.workspace_title.clone());
  let slug = derive_import_slug(options, &slugify(&title, "cargo-c4"));

  Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(format!(
        "C4 Container view of Rust Cargo workspace ({internal_count} workspace crates)"
      )),
      domain: Some("Rust Workspace".to_owned()),
      stack: "Rust / Cargo".to_owned(),
      caption: None,
      alt: None,
      forbidden: Vec::new(),
    },
    theme: ThemeConfig {
      preset: options.theme,
      ..ThemeConfig::default()
    },
    canvas: CanvasConfig::default(),
    diagram: Diagram::C4(C4Diagram {
      level: C4Level::Container,
      direction: FlowDirection::Tb,
      boundaries,
      elements,
      relations,
    }),
    overrides: Overrides::default(),
  }
}

// ============================================================================
// Topological Ranking & Formatting Helpers
// ============================================================================

fn compute_internal_ranks(
  internal_indices: &[usize],
  edges: &[(usize, usize)],
) -> HashMap<usize, usize> {
  let internal_set: HashSet<usize> = internal_indices.iter().copied().collect();
  let mut adj: HashMap<usize, Vec<usize>> =
    internal_indices.iter().map(|&i| (i, Vec::new())).collect();
  let mut indeg: HashMap<usize, usize> = internal_indices.iter().map(|&i| (i, 0)).collect();

  for &(u, v) in edges {
    if internal_set.contains(&u) && internal_set.contains(&v) && u != v {
      adj.entry(u).or_default().push(v);
      *indeg.entry(v).or_insert(0) += 1;
    }
  }

  let mut ranks: HashMap<usize, usize> = internal_indices.iter().map(|&i| (i, 0)).collect();
  let mut queue: Vec<usize> = internal_indices
    .iter()
    .copied()
    .filter(|i| indeg.get(i).copied().unwrap_or(0) == 0)
    .collect();
  queue.sort_unstable();

  let mut cursor = 0usize;
  while cursor < queue.len() {
    let u = queue[cursor];
    cursor += 1;
    let ru = ranks.get(&u).copied().unwrap_or(0);
    if let Some(neighbors) = adj.get(&u) {
      for &v in neighbors {
        let entry = ranks.entry(v).or_insert(0);
        *entry = (*entry).max(ru + 1);
        if let Some(d) = indeg.get_mut(&v) {
          *d = d.saturating_sub(1);
          if *d == 0 {
            queue.push(v);
          }
        }
      }
    }
  }

  ranks
}

fn external_barycenter(
  ext_idx: usize,
  edges: &[(usize, usize)],
  node_col_center: &HashMap<usize, f32>,
) -> f32 {
  let mut sum = 0.0_f32;
  let mut count = 0usize;
  for &(u, v) in edges {
    if v == ext_idx
      && let Some(&col) = node_col_center.get(&u)
    {
      sum += col;
      count += 1;
    }
  }
  if count == 0 {
    6.0
  } else {
    sum / (count as f32)
  }
}

fn infer_cargo_layer_name(
  layer_idx: usize,
  total_layers: usize,
  members: &[usize],
  crates: &[CargoCrateNode],
) -> String {
  let all_apps = members.iter().all(|&i| crates[i].role == CrateRole::App);
  let all_macros = members
    .iter()
    .all(|&i| crates[i].role == CrateRole::ProcMacro);
  if all_apps {
    return "Applications & Binaries".to_owned();
  }
  if all_macros {
    return "Proc Macros".to_owned();
  }
  if total_layers == 1 {
    return "Workspace Crates".to_owned();
  }
  if layer_idx == 0 {
    "Entry & Application Layer".to_owned()
  } else if layer_idx + 1 == total_layers {
    "Core Libraries".to_owned()
  } else {
    format!("Workspace Layer {}", layer_idx + 1)
  }
}

fn format_crate_subtitle(c: &CargoCrateNode) -> Option<String> {
  if c.dashed {
    return c.description.as_deref().map(|d| truncate_text(d, 30));
  }
  if c.is_external {
    return c.version.as_deref().map(|v| format!("v{v}"));
  }
  match &c.version {
    Some(v) => Some(format!("{} · v{v}", c.role.short_tag())),
    None => Some(c.role.short_tag().to_owned()),
  }
}

fn truncate_text(raw: &str, max_chars: usize) -> String {
  let clean = raw.split_whitespace().collect::<Vec<_>>().join(" ");
  if clean.chars().count() <= max_chars {
    clean
  } else {
    let prefix: String = clean.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{}…", prefix.trim_end())
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::import::{ImportFormat, import_source};
  use crate::render::Engine;

  const SAMPLE_CARGO_METADATA: &str = r#"{
    "packages": [
      {
        "id": "path+file:///repo/crates/app-cli#0.9.0",
        "name": "app-cli",
        "version": "0.9.0",
        "source": null,
        "description": "Command-line entrypoint",
        "targets": [{"kind": ["bin"]}],
        "dependencies": []
      },
      {
        "id": "path+file:///repo/crates/app-studio#0.9.0",
        "name": "app-studio",
        "version": "0.9.0",
        "source": null,
        "description": "Desktop workbench UI",
        "targets": [{"kind": ["bin"]}, {"kind": ["lib"]}],
        "dependencies": []
      },
      {
        "id": "path+file:///repo/crates/app-core#0.9.0",
        "name": "app-core",
        "version": "0.9.0",
        "source": null,
        "description": "Pure-Rust core engine",
        "targets": [{"kind": ["lib"]}],
        "dependencies": []
      },
      {
        "id": "registry+crates.io#serde@1.0.219",
        "name": "serde",
        "version": "1.0.219",
        "source": "registry+https://github.com/rust-lang/crates.io-index",
        "targets": [{"kind": ["lib"]}]
      },
      {
        "id": "registry+crates.io#notify@8.0.0",
        "name": "notify",
        "version": "8.0.0",
        "source": "registry+https://github.com/rust-lang/crates.io-index",
        "targets": [{"kind": ["lib"]}]
      },
      {
        "id": "registry+crates.io#dioxus@0.7.0",
        "name": "dioxus",
        "version": "0.7.0",
        "source": "registry+https://github.com/rust-lang/crates.io-index",
        "targets": [{"kind": ["lib"]}]
      },
      {
        "id": "registry+crates.io#resvg@0.45.0",
        "name": "resvg",
        "version": "0.45.0",
        "source": "registry+https://github.com/rust-lang/crates.io-index",
        "targets": [{"kind": ["lib"]}]
      },
      {
        "id": "registry+crates.io#dagre@0.1.2",
        "name": "dagre",
        "version": "0.1.2",
        "source": "registry+https://github.com/rust-lang/crates.io-index",
        "targets": [{"kind": ["lib"]}]
      },
      {
        "id": "registry+crates.io#thiserror@2.0.12",
        "name": "thiserror",
        "version": "2.0.12",
        "source": "registry+https://github.com/rust-lang/crates.io-index",
        "targets": [{"kind": ["lib"]}]
      }
    ],
    "workspace_members": [
      "path+file:///repo/crates/app-cli#0.9.0",
      "path+file:///repo/crates/app-studio#0.9.0",
      "path+file:///repo/crates/app-core#0.9.0"
    ],
    "resolve": {
      "nodes": [
        {
          "id": "path+file:///repo/crates/app-cli#0.9.0",
          "deps": [
            {"pkg": "path+file:///repo/crates/app-core#0.9.0", "dep_kinds": [{"kind": null}]},
            {"pkg": "registry+crates.io#serde@1.0.219", "dep_kinds": [{"kind": null}]},
            {"pkg": "registry+crates.io#notify@8.0.0", "dep_kinds": [{"kind": null}]}
          ]
        },
        {
          "id": "path+file:///repo/crates/app-studio#0.9.0",
          "deps": [
            {"pkg": "path+file:///repo/crates/app-core#0.9.0", "dep_kinds": [{"kind": null}]},
            {"pkg": "registry+crates.io#serde@1.0.219", "dep_kinds": [{"kind": null}]},
            {"pkg": "registry+crates.io#notify@8.0.0", "dep_kinds": [{"kind": null}]},
            {"pkg": "registry+crates.io#dioxus@0.7.0", "dep_kinds": [{"kind": null}]}
          ]
        },
        {
          "id": "path+file:///repo/crates/app-core#0.9.0",
          "deps": [
            {"pkg": "registry+crates.io#serde@1.0.219", "dep_kinds": [{"kind": null}]},
            {"pkg": "registry+crates.io#resvg@0.45.0", "dep_kinds": [{"kind": null}]},
            {"pkg": "registry+crates.io#dagre@0.1.2", "dep_kinds": [{"kind": null}]},
            {"pkg": "registry+crates.io#thiserror@2.0.12", "dep_kinds": [{"kind": null}]}
          ]
        }
      ]
    },
    "workspace_root": "/repo/demo-platform",
    "version": 1
  }"#;

  #[test]
  fn imports_cargo_metadata_json_into_zero_lint_arch_and_c4_with_external_folding() {
    let mut engine = Engine::bundled();

    // 1. Default projection -> 12-column layered Arch diagram.
    let arch_res = import_source(
      SAMPLE_CARGO_METADATA,
      &ImportOptions {
        from: ImportFormat::Auto,
        ..ImportOptions::default()
      },
    )
    .expect("import cargo metadata as arch");
    assert_eq!(arch_res.source_format, ImportSourceFormat::Cargo);
    assert_eq!(arch_res.source_kind, "cargo_metadata");
    let Diagram::Arch(arch) = &arch_res.document.diagram else {
      panic!("expected ArchDiagram");
    };
    assert_eq!(arch.layers.len(), 3);
    // External layer folds 6 external crates into 3 individual + 1 dashed summary card = 4.
    let ext_layer = arch.layers.last().expect("ext layer");
    assert_eq!(ext_layer.nodes.len(), MAX_EXTERNAL_CARDS);
    assert!(
      ext_layer
        .nodes
        .iter()
        .any(|n| n.dashed && n.title.starts_with("+3"))
    );

    let arch_rep = engine.validate(&arch_res.document);
    assert!(
      arch_rep.ok && arch_rep.warning_count == 0,
      "Cargo Arch failed strict lint: {:?}",
      arch_rep.diagnostics
    );

    // 2. `--to c4` projection -> C4 Container diagram with dashed workspace boundary.
    let c4_res = import_source(
      SAMPLE_CARGO_METADATA,
      &ImportOptions {
        from: ImportFormat::Auto,
        target_kind: ImportTargetKind::C4,
        ..ImportOptions::default()
      },
    )
    .expect("import cargo metadata as c4");
    assert_eq!(c4_res.document.kind(), crate::ir::DiagramKind::C4);
    let Diagram::C4(c4) = &c4_res.document.diagram else {
      panic!("expected C4Diagram");
    };
    assert_eq!(c4.boundaries.len(), 1);
    assert!(c4.elements.iter().any(|e| e.external));
    let c4_rep = engine.validate(&c4_res.document);
    assert!(
      c4_rep.ok && c4_rep.warning_count == 0,
      "Cargo C4 failed strict lint: {:?}",
      c4_rep.diagnostics
    );
  }

  #[test]
  fn imports_workspace_root_cargo_toml_with_zero_lint_errors() {
    let root_toml = include_str!("../../../../Cargo.toml");
    let res = import_source(
      root_toml,
      &ImportOptions {
        from: ImportFormat::Auto,
        source_name: Some("Cargo.toml".to_owned()),
        ..ImportOptions::default()
      },
    )
    .expect("import workspace Cargo.toml");
    assert_eq!(res.source_format, ImportSourceFormat::Cargo);
    assert_eq!(res.source_kind, "cargo_toml");

    let mut engine = Engine::bundled();
    let rep = engine.validate(&res.document);
    assert!(
      rep.ok && rep.warning_count == 0,
      "Workspace Cargo.toml failed strict lint: {:?}",
      rep.diagnostics
    );
  }

  #[test]
  fn rejects_incompatible_target_and_empty_metadata() {
    assert!(
      import_cargo(
        SAMPLE_CARGO_METADATA,
        &ImportOptions {
          target_kind: ImportTargetKind::Er,
          ..ImportOptions::default()
        }
      )
      .is_err()
    );
    assert!(import_cargo(r#"{"packages": []}"#, &ImportOptions::default()).is_err());
  }
}
