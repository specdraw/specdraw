//! Event-driven debounced filesystem watcher for live `.specdraw.yaml` / `.specdraw.json` hot-reload.
//!
//! Watches the active file's **parent directory** rather than the file inode
//! directly so atomic-save workflows (`write temp -> rename`, used by Vim,
//! VS Code, and AI coding agents) reliably emit reload events on macOS FSEvents
//! and Linux inotify.
//!
//! Architecture:
//! - Uses a single unified channel (`WatcherMsg`) so the worker thread blocks
//!   in `recv()` with **zero wakeups/sec** while idle, and only uses
//!   `recv_timeout(remaining)` during an active debounce window.
//! - Uses a `Mutex + Condvar + Waker` queue so `FileWatcher::next_event().await`
//!   suspends the UI async task with **zero polling timers or threads**.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::task::{Context, Poll, Waker};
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

enum WatcherMsg {
  Fs(notify::Result<Event>),
  Stop,
}

#[derive(Default)]
struct WatchQueue {
  events: VecDeque<WatchEvent>,
  closed: bool,
  waker: Option<Waker>,
}

struct SharedQueue {
  state: Mutex<WatchQueue>,
  cvar: Condvar,
}

impl SharedQueue {
  fn new() -> Arc<Self> {
    Arc::new(Self {
      state: Mutex::new(WatchQueue::default()),
      cvar: Condvar::new(),
    })
  }

  fn push(&self, event: WatchEvent) {
    let waker = {
      let Ok(mut guard) = self.state.lock() else {
        return;
      };
      guard.events.push_back(event);
      guard.waker.take()
    };
    self.cvar.notify_one();
    if let Some(w) = waker {
      w.wake();
    }
  }

  fn close(&self) {
    let waker = {
      let Ok(mut guard) = self.state.lock() else {
        return;
      };
      guard.closed = true;
      guard.waker.take()
    };
    self.cvar.notify_all();
    if let Some(w) = waker {
      w.wake();
    }
  }

  fn try_pop(&self) -> Option<WatchEvent> {
    let Ok(mut guard) = self.state.lock() else {
      return None;
    };
    guard.events.pop_front()
  }

  fn pop_timeout(&self, timeout: Duration) -> Option<WatchEvent> {
    let deadline = Instant::now() + timeout;
    let Ok(mut guard) = self.state.lock() else {
      return None;
    };
    loop {
      if let Some(ev) = guard.events.pop_front() {
        return Some(ev);
      }
      if guard.closed {
        return None;
      }
      let remaining = deadline.saturating_duration_since(Instant::now());
      if remaining.is_zero() {
        return None;
      }
      match self.cvar.wait_timeout(guard, remaining) {
        Ok((next_guard, res)) => {
          guard = next_guard;
          if res.timed_out() {
            return guard.events.pop_front();
          }
        }
        Err(_) => return None,
      }
    }
  }
}

/// Future resolved when the next debounced [`WatchEvent`] arrives (or `None` on close).
pub struct NextWatchEvent<'a> {
  queue: &'a SharedQueue,
}

impl Future for NextWatchEvent<'_> {
  type Output = Option<WatchEvent>;

  fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
    let Ok(mut guard) = self.queue.state.lock() else {
      return Poll::Ready(None);
    };
    if let Some(ev) = guard.events.pop_front() {
      return Poll::Ready(Some(ev));
    }
    if guard.closed {
      return Poll::Ready(None);
    }
    guard.waker = Some(cx.waker().clone());
    Poll::Pending
  }
}

/// Active event-driven debounced file watcher; stops immediately when dropped.
pub struct FileWatcher {
  watched_path: PathBuf,
  _watcher: RecommendedWatcher,
  msg_tx: Sender<WatcherMsg>,
  queue: Arc<SharedQueue>,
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

    let (msg_tx, msg_rx) = mpsc::channel::<WatcherMsg>();
    let fs_tx = msg_tx.clone();
    let queue = SharedQueue::new();

    let mut watcher = notify::recommended_watcher(move |res| {
      let _ = fs_tx.send(WatcherMsg::Fs(res));
    })
    .map_err(|e| format!("failed to create file watcher: {e}"))?;

    watcher
      .watch(&parent_dir, RecursiveMode::NonRecursive)
      .map_err(|e| format!("failed to watch directory {}: {e}", parent_dir.display()))?;

    let worker_path = watched_path.clone();
    let worker_queue = Arc::clone(&queue);
    let worker = thread::Builder::new()
      .name("specdraw-file-watcher".to_owned())
      .spawn(move || {
        debounce_loop(&worker_path, &target_name, debounce, &msg_rx, &worker_queue);
        worker_queue.close();
      })
      .map_err(|e| format!("failed to spawn watcher thread: {e}"))?;

    Ok(Self {
      watched_path,
      _watcher: watcher,
      msg_tx,
      queue,
      worker: Some(worker),
    })
  }

  /// Returns the normalized path currently being monitored.
  #[must_use]
  pub fn watched_path(&self) -> &Path {
    &self.watched_path
  }

  /// Event-driven async wait for the next debounced watch event (zero polling/timers).
  pub fn next_event(&self) -> NextWatchEvent<'_> {
    NextWatchEvent { queue: &self.queue }
  }

  /// Non-blocking poll for the next debounced watch event.
  #[must_use]
  pub fn try_recv(&self) -> Option<WatchEvent> {
    self.queue.try_pop()
  }

  /// Blocking wait for the next debounced watch event up to `timeout`.
  #[must_use]
  pub fn recv_timeout(&self, timeout: Duration) -> Option<WatchEvent> {
    self.queue.pop_timeout(timeout)
  }
}

impl Drop for FileWatcher {
  fn drop(&mut self) {
    let _ = self.msg_tx.send(WatcherMsg::Stop);
    self.queue.close();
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
  msg_rx: &Receiver<WatcherMsg>,
  queue: &SharedQueue,
) {
  let mut pending_deadline: Option<Instant> = None;

  loop {
    let incoming = match pending_deadline {
      // Idle: block indefinitely until a real filesystem event or Stop arrives (0 wakeups/sec).
      None => match msg_rx.recv() {
        Ok(msg) => Some(msg),
        Err(_) => break,
      },
      // Active debounce window: sleep only until the exact deadline (or earlier Stop/Fs event).
      Some(deadline) => {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
          None
        } else {
          match msg_rx.recv_timeout(remaining) {
            Ok(msg) => Some(msg),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
          }
        }
      }
    };

    if let Some(msg) = incoming {
      match msg {
        WatcherMsg::Stop => break,
        WatcherMsg::Fs(Ok(event)) => {
          if event_matches_target(&event, target_name) {
            match event.kind {
              EventKind::Create(_)
              | EventKind::Modify(_)
              | EventKind::Remove(_)
              | EventKind::Any => {
                pending_deadline = Some(Instant::now() + debounce);
              }
              EventKind::Access(_) | EventKind::Other => {}
            }
          }
        }
        WatcherMsg::Fs(Err(err)) => {
          queue.push(WatchEvent::Error(err.to_string()));
        }
      }
    }

    if let Some(deadline) = pending_deadline
      && Instant::now() >= deadline
    {
      pending_deadline = None;
      let ev = if watched_path.exists() {
        WatchEvent::Changed(watched_path.to_path_buf())
      } else {
        WatchEvent::Removed(watched_path.to_path_buf())
      };
      queue.push(ev);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::fs;
  use std::sync::atomic::{AtomicBool, Ordering};
  use std::task::Wake;

  struct TestWaker {
    woken: AtomicBool,
    cvar: Condvar,
    lock: Mutex<bool>,
  }

  impl TestWaker {
    fn new() -> Arc<Self> {
      Arc::new(Self {
        woken: AtomicBool::new(false),
        cvar: Condvar::new(),
        lock: Mutex::new(false),
      })
    }

    fn wait_woken(&self, timeout: Duration) -> bool {
      let Ok(guard) = self.lock.lock() else {
        return false;
      };
      if self.woken.load(Ordering::SeqCst) {
        return true;
      }
      let _ = self
        .cvar
        .wait_timeout_while(guard, timeout, |_| !self.woken.load(Ordering::SeqCst));
      self.woken.load(Ordering::SeqCst)
    }
  }

  impl Wake for TestWaker {
    fn wake(self: Arc<Self>) {
      self.woken.store(true, Ordering::SeqCst);
      if let Ok(mut g) = self.lock.lock() {
        *g = true;
      }
      self.cvar.notify_all();
    }
  }

  /// Drains any asynchronous OS watcher startup events (notably macOS `fseventsd`
  /// delivering pre-start initial-write events after `FileWatcher::start` returns)
  /// until the watcher stays quiet for a full `debounce + 250ms` window.
  fn drain_startup_events(watcher: &FileWatcher, debounce: Duration) {
    let quiet_window = debounce + Duration::from_millis(250);
    while watcher.recv_timeout(quiet_window).is_some() {}
  }

  #[test]
  fn debounce_loop_coalesces_rapid_burst_into_single_event() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("burst.specdraw.yaml");
    fs::write(&target, "initial").expect("write initial");
    let target = canonicalize_or_normalize(&target);
    let target_name = target.file_name().expect("target file name").to_os_string();

    let (msg_tx, msg_rx) = mpsc::channel::<WatcherMsg>();
    let queue = SharedQueue::new();
    let worker_path = target.clone();
    let worker_queue = Arc::clone(&queue);
    // Generous debounce window + zero-sleep pre-queued burst eliminates OS thread-scheduler
    // oversleep flakes on CPU-saturated CI VMs while exercising the exact coalescing loop.
    let debounce = Duration::from_millis(300);

    for _ in 0..5 {
      let ev = Event {
        kind: EventKind::Modify(notify::event::ModifyKind::Any),
        paths: vec![target.clone()],
        attrs: Default::default(),
      };
      msg_tx.send(WatcherMsg::Fs(Ok(ev))).expect("send fs event");
    }

    let worker = thread::spawn(move || {
      debounce_loop(&worker_path, &target_name, debounce, &msg_rx, &worker_queue);
      worker_queue.close();
    });

    let first = queue.pop_timeout(Duration::from_secs(2));
    assert_eq!(first, Some(WatchEvent::Changed(target)));
    // Must emit strictly one coalesced event for the entire burst.
    assert_eq!(queue.pop_timeout(Duration::from_millis(450)), None);

    msg_tx.send(WatcherMsg::Stop).expect("send stop");
    worker.join().expect("join debounce worker");
  }

  #[test]
  fn detects_direct_modification_and_ignores_sibling_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("arch.specdraw.yaml");
    let sibling = dir.path().join("other.specdraw.yaml");
    fs::write(&target, "version: \"0.1\"\n").expect("write target");

    let debounce = Duration::from_millis(60);
    let watcher = FileWatcher::start(&target, debounce).expect("start watcher");
    drain_startup_events(&watcher, debounce);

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

    let debounce = Duration::from_millis(300);
    let watcher = FileWatcher::start(&target, debounce).expect("start watcher");
    drain_startup_events(&watcher, debounce);

    // Burst of 3 rapid atomic saves (6 raw write/rename ops) must track the replaced inode
    // and coalesce beneath the raw burst count even on busy CI runners.
    for i in 0..3 {
      fs::write(&tmp, format!("revision-{i}")).expect("write tmp");
      fs::rename(&tmp, &target).expect("rename tmp");
      thread::sleep(Duration::from_millis(10));
    }

    let first = watcher.recv_timeout(Duration::from_secs(5));
    assert!(
      matches!(first, Some(WatchEvent::Changed(_))),
      "expected Changed, got {first:?}"
    );
    assert_eq!(
      fs::read_to_string(&target).expect("read final revision"),
      "revision-2"
    );

    let mut total_events = 1usize;
    while let Some(ev) = watcher.recv_timeout(Duration::from_millis(400)) {
      assert!(
        matches!(ev, WatchEvent::Changed(_)),
        "expected only Changed events, got {ev:?}"
      );
      total_events += 1;
    }
    assert!(
      total_events < 3,
      "expected atomic-save burst to coalesce (< 3 events), got {total_events}"
    );
  }

  #[test]
  fn detects_removal_of_watched_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("seq.specdraw.yaml");
    fs::write(&target, "initial").expect("write initial");

    let debounce = Duration::from_millis(60);
    let watcher = FileWatcher::start(&target, debounce).expect("start watcher");
    drain_startup_events(&watcher, debounce);

    fs::remove_file(&target).expect("remove target");
    let ev = watcher.recv_timeout(Duration::from_secs(3));
    assert!(
      matches!(ev, Some(WatchEvent::Removed(_))),
      "expected Removed, got {ev:?}"
    );
  }

  #[test]
  fn async_next_event_wakes_without_polling_and_stops_cleanly_on_drop() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("async.specdraw.yaml");
    fs::write(&target, "initial").expect("write initial");

    let debounce = Duration::from_millis(50);
    let watcher = FileWatcher::start(&target, debounce).expect("start watcher");
    drain_startup_events(&watcher, debounce);

    let test_waker = TestWaker::new();
    let waker = Waker::from(Arc::clone(&test_waker));
    let mut cx = Context::from_waker(&waker);
    let mut fut = watcher.next_event();

    // While idle, future must stay Pending without busy-waking.
    assert_eq!(Pin::new(&mut fut).poll(&mut cx), Poll::Pending);

    // Writing to disk must wake the registered Waker and resolve Changed.
    fs::write(&target, "updated").expect("write update");
    assert!(
      test_waker.wait_woken(Duration::from_secs(3)),
      "waker was not notified on file modification"
    );
    let ready = Pin::new(&mut fut).poll(&mut cx);
    assert!(
      matches!(ready, Poll::Ready(Some(WatchEvent::Changed(_)))),
      "expected Ready(Some(Changed)), got {ready:?}"
    );

    // Dropping watcher must join worker cleanly and promptly without hanging.
    let started = Instant::now();
    drop(watcher);
    assert!(
      started.elapsed() < Duration::from_secs(1),
      "drop took too long: {:?}",
      started.elapsed()
    );
  }
}
