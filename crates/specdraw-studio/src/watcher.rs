//! Debounced filesystem watcher for live `.specdraw.yaml` / `.specdraw.json` hot-reload.
//!
//! Watches the active file's **parent directory** rather than the file inode
//! directly so atomic-save workflows (`write temp -> rename`, used by Vim,
//! VS Code, and AI coding agents) reliably emit reload events on macOS FSEvents
//! and Linux inotify.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// Events forwarded from the filesystem watcher to the Studio UI loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchEvent {
  /// The watched diagram file was created, modified, or atomically replaced.
  Changed(PathBuf),
  /// The watched diagram file was removed from disk.
  Removed(PathBuf),
  /// A non-fatal watcher error occurred.
  Error(String),
}

enum ControlMsg {
  Stop,
}

/// Active debounced file watcher; stops cleanly when dropped.
pub struct FileWatcher {
  watched_path: PathBuf,
  _watcher: RecommendedWatcher,
  control_tx: Sender<ControlMsg>,
  rx: Receiver<WatchEvent>,
  worker: Option<JoinHandle<()>>,
}

impl FileWatcher {
  /// Starts watching `file_path` with a debounce window of `debounce`.
  pub fn start(file_path: impl AsRef<Path>, debounce: Duration) -> Result<Self, String> {
    let raw_path = file_path.as_ref().to_path_buf();
    let watched_path = canonicalize_or_normalize(&raw_path);
    let parent_dir = watched_path
      .parent()
      .ok_or_else(|| {
        format!(
          "watched file has no parent directory: {}",
          raw_path.display()
        )
      })?
      .to_path_buf();
    let target_name = watched_path
      .file_name()
      .ok_or_else(|| format!("watched path has no file name: {}", raw_path.display()))?
      .to_os_string();

    let (raw_tx, raw_rx) = mpsc::channel::<notify::Result<Event>>();
    let (out_tx, out_rx) = mpsc::channel::<WatchEvent>();
    let (control_tx, control_rx) = mpsc::channel::<ControlMsg>();

    let mut watcher = notify::recommended_watcher(move |res| {
      let _ = raw_tx.send(res);
    })
    .map_err(|e| format!("failed to create file watcher: {e}"))?;

    watcher
      .watch(&parent_dir, RecursiveMode::NonRecursive)
      .map_err(|e| format!("failed to watch directory {}: {e}", parent_dir.display()))?;

    let worker_path = watched_path.clone();
    let worker = thread::Builder::new()
      .name("specdraw-file-watcher".to_owned())
      .spawn(move || {
        debounce_loop(
          &worker_path,
          &target_name,
          debounce,
          &raw_rx,
          &control_rx,
          &out_tx,
        );
      })
      .map_err(|e| format!("failed to spawn watcher thread: {e}"))?;

    Ok(Self {
      watched_path,
      _watcher: watcher,
      control_tx,
      rx: out_rx,
      worker: Some(worker),
    })
  }

  /// Returns the normalized path currently being monitored.
  #[must_use]
  pub fn watched_path(&self) -> &Path {
    &self.watched_path
  }

  /// Non-blocking poll for the next debounced watch event.
  #[must_use]
  pub fn try_recv(&self) -> Option<WatchEvent> {
    self.rx.try_recv().ok()
  }

  /// Blocking wait for the next debounced watch event up to `timeout`.
  #[must_use]
  pub fn recv_timeout(&self, timeout: Duration) -> Option<WatchEvent> {
    self.rx.recv_timeout(timeout).ok()
  }
}

impl Drop for FileWatcher {
  fn drop(&mut self) {
    let _ = self.control_tx.send(ControlMsg::Stop);
    if let Some(handle) = self.worker.take() {
      let _ = handle.join();
    }
  }
}

fn canonicalize_or_normalize(path: &Path) -> PathBuf {
  if let Ok(canon) = path.canonicalize() {
    return canon;
  }
  if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
    && let Ok(canon_parent) = parent.canonicalize()
  {
    return canon_parent.join(name);
  }
  path.to_path_buf()
}

fn event_matches_target(event: &Event, target_name: &OsString) -> bool {
  event
    .paths
    .iter()
    .any(|p| p.file_name().is_some_and(|name| name == target_name))
}

fn debounce_loop(
  watched_path: &Path,
  target_name: &OsString,
  debounce: Duration,
  raw_rx: &Receiver<notify::Result<Event>>,
  control_rx: &Receiver<ControlMsg>,
  out_tx: &Sender<WatchEvent>,
) {
  let poll_step = Duration::from_millis(25);
  let mut pending_since: Option<Instant> = None;

  loop {
    if matches!(control_rx.try_recv(), Ok(ControlMsg::Stop)) {
      break;
    }

    let wait = pending_since.map_or(poll_step, |deadline| {
      deadline
        .saturating_duration_since(Instant::now())
        .min(poll_step)
    });

    match raw_rx.recv_timeout(wait) {
      Ok(Ok(event)) => {
        if !event_matches_target(&event, target_name) {
          continue;
        }
        match event.kind {
          EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) | EventKind::Any => {
            pending_since = Some(Instant::now() + debounce);
          }
          EventKind::Access(_) | EventKind::Other => {}
        }
      }
      Ok(Err(err)) => {
        let _ = out_tx.send(WatchEvent::Error(err.to_string()));
      }
      Err(RecvTimeoutError::Timeout) => {}
      Err(RecvTimeoutError::Disconnected) => break,
    }

    if let Some(deadline) = pending_since
      && Instant::now() >= deadline
    {
      pending_since = None;
      let msg = if watched_path.exists() {
        WatchEvent::Changed(watched_path.to_path_buf())
      } else {
        WatchEvent::Removed(watched_path.to_path_buf())
      };
      if out_tx.send(msg).is_err() {
        break;
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::fs;

  #[test]
  fn detects_direct_modification_and_ignores_sibling_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("arch.specdraw.yaml");
    let sibling = dir.path().join("other.specdraw.yaml");
    fs::write(&target, "version: \"0.1\"\n").expect("write target");

    let watcher = FileWatcher::start(&target, Duration::from_millis(60)).expect("start watcher");
    // Allow OS watcher registration to settle.
    thread::sleep(Duration::from_millis(80));
    while watcher.try_recv().is_some() {}

    // Modifying a sibling file must not emit an event for target.
    fs::write(&sibling, "unrelated").expect("write sibling");
    assert_eq!(watcher.recv_timeout(Duration::from_millis(220)), None);

    // Direct write to target must emit Changed.
    fs::write(&target, "version: \"0.1\"\n# updated\n").expect("update target");
    let ev = watcher.recv_timeout(Duration::from_secs(3));
    assert!(matches!(ev, Some(WatchEvent::Changed(_))), "got: {ev:?}");
  }

  #[test]
  fn detects_atomic_write_rename_and_coalesces_bursts() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("flow.specdraw.yaml");
    let tmp = dir.path().join(".flow.specdraw.yaml.tmp");
    fs::write(&target, "initial").expect("write initial");

    let watcher = FileWatcher::start(&target, Duration::from_millis(120)).expect("start watcher");
    thread::sleep(Duration::from_millis(80));
    while watcher.try_recv().is_some() {}

    // Burst of 3 rapid atomic saves should coalesce into a single debounced Changed event.
    for i in 0..3 {
      fs::write(&tmp, format!("revision-{i}")).expect("write tmp");
      fs::rename(&tmp, &target).expect("rename tmp");
      thread::sleep(Duration::from_millis(15));
    }

    let first = watcher.recv_timeout(Duration::from_secs(3));
    assert!(
      matches!(first, Some(WatchEvent::Changed(_))),
      "expected Changed, got {first:?}"
    );
    // No duplicate burst event immediately after.
    assert_eq!(watcher.recv_timeout(Duration::from_millis(220)), None);
  }

  #[test]
  fn detects_removal_of_watched_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("seq.specdraw.yaml");
    fs::write(&target, "initial").expect("write initial");

    let watcher = FileWatcher::start(&target, Duration::from_millis(60)).expect("start watcher");
    thread::sleep(Duration::from_millis(80));
    while watcher.try_recv().is_some() {}

    fs::remove_file(&target).expect("remove target");
    let ev = watcher.recv_timeout(Duration::from_secs(3));
    assert!(
      matches!(ev, Some(WatchEvent::Removed(_))),
      "expected Removed, got {ev:?}"
    );
  }
}
