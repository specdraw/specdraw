//! Read-only Visual Architecture Diff state for Desktop Studio ("Compare with Disk" / "Git HEAD").
//!
//! Computes semantic topology diffs via [`specdraw_core::diff::diff_documents`] and renders
//! a pure-SVG three-tone highlight overlay without mutating `self.doc`, `self.dirty`, or
//! `self.history`.

use std::fs;
use std::path::Path;
use std::process::Command;

use specdraw_core::diff::{DiagramDiff, diff_documents, render_diff_svg};
use specdraw_core::ir::Document;

use super::StudioWorkspace;

/// Baseline source compared against the active in-memory Studio document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffBaseSource {
  /// Saved file currently on disk (`self.file_path`).
  Disk,
  /// Committed `HEAD` blob from the enclosing Git repository.
  GitHead,
}

impl DiffBaseSource {
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Disk => "disk",
      Self::GitHead => "git-head",
    }
  }
}

/// Active read-only three-tone visual diff snapshot displayed over the Studio canvas.
#[derive(Debug, Clone)]
pub struct StudioDiffState {
  pub source: DiffBaseSource,
  pub base_label: String,
  pub diff: DiagramDiff,
  pub svg: String,
  pub width: u32,
  pub height: u32,
}

fn read_git_head_for_file(file_path: &Path) -> Result<(String, String), String> {
  let abs = fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());
  let parent = abs
    .parent()
    .ok_or_else(|| format!("cannot determine parent directory for '{}'", abs.display()))?;

  let root_out = Command::new("git")
    .arg("-C")
    .arg(parent)
    .args(["rev-parse", "--show-toplevel"])
    .output()
    .map_err(|e| format!("failed executing `git`: {e}"))?;
  if !root_out.status.success() {
    let stderr = String::from_utf8_lossy(&root_out.stderr).trim().to_owned();
    return Err(if stderr.is_empty() {
      "Active file is not inside a Git repository.".to_owned()
    } else {
      format!("Active file is not inside a Git repository: {stderr}")
    });
  }

  let root_raw = String::from_utf8_lossy(&root_out.stdout).trim().to_owned();
  let repo_root =
    fs::canonicalize(&root_raw).unwrap_or_else(|_| Path::new(&root_raw).to_path_buf());
  let rel = abs.strip_prefix(&repo_root).map_err(|_| {
    format!(
      "File '{}' is outside Git root '{}'.",
      abs.display(),
      repo_root.display()
    )
  })?;
  let rel_posix = rel
    .components()
    .map(|c| c.as_os_str().to_string_lossy())
    .collect::<Vec<_>>()
    .join("/");

  let spec = format!("HEAD:{rel_posix}");
  let blob_out = Command::new("git")
    .arg("-C")
    .arg(&repo_root)
    .args(["show", &spec])
    .output()
    .map_err(|e| format!("failed executing `git show`: {e}"))?;
  if !blob_out.status.success() {
    let stderr = String::from_utf8_lossy(&blob_out.stderr).trim().to_owned();
    return Err(if stderr.is_empty() {
      format!("File '{rel_posix}' does not exist in Git HEAD.")
    } else {
      format!("Unable to read {spec} from Git: {stderr}")
    });
  }

  let content = String::from_utf8(blob_out.stdout)
    .map_err(|e| format!("Git HEAD blob '{spec}' is not valid UTF-8: {e}"))?;
  Ok((spec, content))
}

impl StudioWorkspace {
  /// Returns `true` when Studio is currently displaying a read-only visual diff overlay.
  #[must_use]
  pub fn is_diff_mode(&self) -> bool {
    self.active_diff.is_some()
  }

  /// Enters read-only visual diff mode comparing an explicit baseline IR string against `self.doc`.
  ///
  /// Never modifies `self.doc`, `self.raw_source`, `self.dirty`, or `self.history`.
  pub fn enter_diff_with_source(
    &mut self,
    source: DiffBaseSource,
    base_label: String,
    old_raw: &str,
  ) -> Result<&StudioDiffState, String> {
    let old_doc = Document::parse(old_raw)
      .map_err(|e| format!("failed parsing baseline IR ({base_label}): {e}"))?;
    let target_doc = self.effective_render_doc();
    let diff = diff_documents(&old_doc, &target_doc);
    let rendered = render_diff_svg(&mut self.engine, &target_doc, &diff, None)
      .map_err(|e| format!("failed rendering diff SVG: {e}"))?;
    self.active_diff = Some(StudioDiffState {
      source,
      base_label,
      diff,
      svg: rendered.svg,
      width: rendered.width,
      height: rendered.height,
    });
    self
      .active_diff
      .as_ref()
      .ok_or_else(|| "failed activating visual diff state".to_owned())
  }

  /// Compares the active in-memory diagram against the saved version currently on disk.
  pub fn enter_diff_with_disk(&mut self) -> Result<&StudioDiffState, String> {
    let path = self
      .file_path
      .clone()
      .ok_or_else(|| "Open or save a file on disk before comparing with Disk.".to_owned())?;
    let disk_raw = fs::read_to_string(&path)
      .map_err(|e| format!("failed reading '{}' from disk: {e}", path.display()))?;
    let label = path
      .file_name()
      .map(|n| format!("Disk: {}", n.to_string_lossy()))
      .unwrap_or_else(|| "Disk".to_owned());
    self.enter_diff_with_source(DiffBaseSource::Disk, label, &disk_raw)
  }

  /// Compares the active in-memory diagram against the committed `Git HEAD` snapshot.
  pub fn enter_diff_with_git_head(&mut self) -> Result<&StudioDiffState, String> {
    let path = self.file_path.clone().ok_or_else(|| {
      "Open a file inside a Git repository before comparing with Git HEAD.".to_owned()
    })?;
    let (label, head_raw) = read_git_head_for_file(&path)?;
    self.enter_diff_with_source(DiffBaseSource::GitHead, label, &head_raw)
  }

  /// Exits read-only visual diff mode without disturbing the live editing state.
  pub fn exit_diff(&mut self) -> bool {
    self.active_diff.take().is_some()
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::time::{SystemTime, UNIX_EPOCH};

  fn temp_git_dir(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .map(|d| d.as_nanos())
      .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
      "specdraw-studio-diff-{tag}-{}-{nanos}",
      std::process::id()
    ));
    fs::create_dir_all(&dir).expect("mkdir temp git dir");
    dir
  }

  #[test]
  fn studio_diff_mode_compares_disk_and_git_head_without_mutating_edit_state() {
    let dir = temp_git_dir("git-disk");
    let run_git = |args: &[&str]| {
      let out = Command::new("git")
        .arg("-C")
        .arg(&dir)
        .args(args)
        .output()
        .expect("run git");
      assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
      );
    };

    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.email", "test@specdraw.dev"]);
    run_git(&["config", "user.name", "SpecDraw Test"]);

    let v1 = r#"version: "0.1"
meta:
  slug: "studio-diff"
  title: "Studio Diff"
diagram:
  kind: "flowchart"
  nodes:
    - { id: "start", label: "Start", shape: "start" }
    - { id: "legacy", label: "Legacy Step", shape: "process" }
    - { id: "done", label: "Done", shape: "end" }
  edges:
    - { from: "start", to: "legacy", kind: "main" }
    - { from: "legacy", to: "done", kind: "main" }
"#;
    let file_path = dir.join("flow.specdraw.yaml");
    fs::write(&file_path, v1).expect("write v1");
    run_git(&["add", "flow.specdraw.yaml"]);
    run_git(&["commit", "-m", "Initial flow"]);

    let mut ws = StudioWorkspace::from_file(&file_path).expect("open workspace");
    assert!(!ws.is_diff_mode());

    // Edit in-memory (remove `legacy`, add `modern`) without saving to disk.
    let v2 = r#"version: "0.1"
meta:
  slug: "studio-diff"
  title: "Studio Diff v2"
diagram:
  kind: "flowchart"
  nodes:
    - { id: "start", label: "Start", shape: "start" }
    - { id: "modern", label: "Modern Step", shape: "process" }
    - { id: "done", label: "Done", shape: "end" }
  edges:
    - { from: "start", to: "modern", kind: "main" }
    - { from: "modern", to: "done", kind: "main" }
"#;
    ws.apply_editor_source(v2).expect("apply in-memory edit");
    let doc_before_diff = ws.doc.clone();
    let dirty_before_diff = ws.dirty;
    let undo_before_diff = ws.history.undo_len();

    // 1. Compare with Disk detects added/removed/breaking changes & pure SVG.
    {
      let disk_state = ws.enter_diff_with_disk().expect("diff with disk");
      assert_eq!(disk_state.source, DiffBaseSource::Disk);
      assert!(disk_state.diff.has_changes);
      assert!(disk_state.diff.has_breaking);
      assert!(disk_state.svg.contains("specdraw-diff-overlay"));
      assert!(!disk_state.svg.contains("<foreignObject"));
    }
    assert!(ws.is_diff_mode());

    // 2. Compare with Git HEAD resolves HEAD:flow.specdraw.yaml accurately (even on macOS /var symlink).
    {
      let git_state = ws.enter_diff_with_git_head().expect("diff with git head");
      assert_eq!(git_state.source, DiffBaseSource::GitHead);
      assert_eq!(git_state.base_label, "HEAD:flow.specdraw.yaml");
      assert!(git_state.diff.has_changes);
      assert!(git_state.diff.has_breaking);
      assert!(git_state.svg.contains("#16A34A"));
      assert!(git_state.svg.contains("#DC2626"));
    }

    // 3. Exiting Diff mode leaves editing state, dirty flag, and Undo history 100% untouched.
    assert!(ws.exit_diff());
    assert!(!ws.is_diff_mode());
    assert_eq!(ws.doc, doc_before_diff);
    assert_eq!(ws.dirty, dirty_before_diff);
    assert_eq!(ws.history.undo_len(), undo_before_diff);

    // 4. Unsaved in-memory sample fails fast with helpful error on Disk / Git HEAD diff.
    let mut sample_ws =
      StudioWorkspace::from_sample(super::super::BuiltInSample::Arch).expect("arch sample");
    assert!(sample_ws.enter_diff_with_disk().is_err());
    assert!(sample_ws.enter_diff_with_git_head().is_err());

    let _ = fs::remove_dir_all(&dir);
  }
}
