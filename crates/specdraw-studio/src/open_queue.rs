//! Event-driven queue for OS file-open requests (macOS Finder double-click,
//! Dock icon drop, and `file://` launch arguments) with zero polling timers.
//!
//! Architecture:
//! - `main.rs` hooks `tao::event::Event::Opened { urls }` via
//!   `Config::with_custom_event_handler` so events arriving *before* the WebView
//!   finishes mounting (macOS cold launch) are never dropped.
//! - `StudioApp` drains any cold-launch path once on mount (`try_pop`), then
//!   suspends an async task on `next_path().await` backed by a `Mutex + Waker`
//!   so warm-runtime file opens wake immediately with `0.0%` idle CPU.

use std::collections::VecDeque;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

#[derive(Default)]
struct QueueState {
  paths: VecDeque<PathBuf>,
  closed: bool,
  waker: Option<Waker>,
}

/// Thread-safe, zero-polling FIFO queue bridging native OS open-file events
/// into the Dioxus Desktop UI loop.
#[derive(Clone, Default)]
pub struct OpenFileQueue {
  inner: Arc<Mutex<QueueState>>,
}

impl PartialEq for OpenFileQueue {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.inner, &other.inner)
  }
}

impl Eq for OpenFileQueue {}

impl OpenFileQueue {
  /// Creates an empty queue.
  #[must_use]
  pub fn new() -> Self {
    Self::default()
  }

  /// Enqueues a single non-empty filesystem path and wakes any awaiting UI task.
  pub fn push_path(&self, path: PathBuf) {
    if path.as_os_str().is_empty() {
      return;
    }
    let waker = {
      let Ok(mut state) = self.inner.lock() else {
        return;
      };
      if state.closed {
        return;
      }
      state.paths.push_back(path);
      state.waker.take()
    };
    if let Some(w) = waker {
      w.wake();
    }
  }

  /// Enqueues a batch of filesystem paths in order and wakes any awaiting UI task once.
  pub fn push_paths(&self, paths: impl IntoIterator<Item = PathBuf>) {
    let waker = {
      let Ok(mut state) = self.inner.lock() else {
        return;
      };
      if state.closed {
        return;
      }
      let mut pushed = false;
      for path in paths {
        if !path.as_os_str().is_empty() {
          state.paths.push_back(path);
          pushed = true;
        }
      }
      if pushed { state.waker.take() } else { None }
    };
    if let Some(w) = waker {
      w.wake();
    }
  }

  /// Non-blocking pop used once during `StudioApp` mount to load a cold-launch
  /// OS-opened file on the very first rendered frame.
  #[must_use]
  pub fn try_pop(&self) -> Option<PathBuf> {
    let Ok(mut state) = self.inner.lock() else {
      return None;
    };
    state.paths.pop_front()
  }

  /// Closes the queue so any awaiting [`Self::next_path`] future completes with `None`.
  pub fn close(&self) {
    let waker = {
      let Ok(mut state) = self.inner.lock() else {
        return;
      };
      state.closed = true;
      state.waker.take()
    };
    if let Some(w) = waker {
      w.wake();
    }
  }

  /// Returns a future that resolves to the next queued path without polling.
  #[must_use]
  pub fn next_path(&self) -> NextOpenPath {
    NextOpenPath {
      inner: Arc::clone(&self.inner),
    }
  }
}

/// Future returned by [`OpenFileQueue::next_path`].
pub struct NextOpenPath {
  inner: Arc<Mutex<QueueState>>,
}

impl Future for NextOpenPath {
  type Output = Option<PathBuf>;

  fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
    let Ok(mut state) = self.inner.lock() else {
      return Poll::Ready(None);
    };
    if let Some(path) = state.paths.pop_front() {
      return Poll::Ready(Some(path));
    }
    if state.closed {
      return Poll::Ready(None);
    }
    state.waker = Some(cx.waker().clone());
    Poll::Pending
  }
}

/// Resolves a CLI or launcher argument into a local [`PathBuf`], decoding
/// `file://` URIs when passed by desktop launchers while preserving plain paths.
#[must_use]
pub fn resolve_launch_file_arg(raw: &str) -> Option<PathBuf> {
  if raw.is_empty() {
    return None;
  }
  if raw.len() >= 7 && raw[..7].eq_ignore_ascii_case("file://") {
    return parse_file_uri_to_path(raw);
  }
  Some(PathBuf::from(raw))
}

/// Converts a local RFC 8089 `file://` URI into a [`PathBuf`].
///
/// Rejects non-`file://` schemes, remote hosts (anything other than empty host
/// or `localhost`), invalid percent-escapes, and non-UTF-8 byte sequences.
#[must_use]
pub fn parse_file_uri_to_path(raw: &str) -> Option<PathBuf> {
  parse_file_uri_for_platform(raw, cfg!(windows))
}

fn parse_file_uri_for_platform(raw: &str, is_windows: bool) -> Option<PathBuf> {
  if raw.len() < 7 || !raw[..7].eq_ignore_ascii_case("file://") {
    return None;
  }
  let without_scheme = &raw[7..];
  let path_and_host = without_scheme
    .split(['?', '#'])
    .next()
    .unwrap_or(without_scheme);

  let encoded_path = if path_and_host.starts_with('/') {
    path_and_host
  } else {
    let slash_idx = path_and_host.find('/')?;
    let host = &path_and_host[..slash_idx];
    if !host.eq_ignore_ascii_case("localhost") {
      return None;
    }
    &path_and_host[slash_idx..]
  };

  let decoded = percent_decode_utf8(encoded_path)?;
  if decoded.is_empty() {
    return None;
  }
  let normalized = normalize_decoded_uri_path(&decoded, is_windows);
  if normalized.is_empty() {
    return None;
  }
  Some(PathBuf::from(normalized))
}

fn normalize_decoded_uri_path(decoded: &str, is_windows: bool) -> String {
  if is_windows {
    let bytes = decoded.as_bytes();
    if bytes.len() >= 3
      && bytes[0] == b'/'
      && bytes[1].is_ascii_alphabetic()
      && (bytes[2] == b':' || bytes[2] == b'|')
    {
      let mut out = String::with_capacity(decoded.len() - 1);
      out.push(bytes[1] as char);
      out.push(':');
      out.push_str(&decoded[3..]);
      return out;
    }
  }
  decoded.to_owned()
}

fn percent_decode_utf8(input: &str) -> Option<String> {
  let bytes = input.as_bytes();
  let mut out = Vec::with_capacity(bytes.len());
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] == b'%' {
      if i + 2 >= bytes.len() {
        return None;
      }
      let hi = hex_nibble(bytes[i + 1])?;
      let lo = hex_nibble(bytes[i + 2])?;
      out.push((hi << 4) | lo);
      i += 3;
    } else {
      out.push(bytes[i]);
      i += 1;
    }
  }
  String::from_utf8(out).ok()
}

const fn hex_nibble(b: u8) -> Option<u8> {
  match b {
    b'0'..=b'9' => Some(b - b'0'),
    b'a'..=b'f' => Some(b - b'a' + 10),
    b'A'..=b'F' => Some(b - b'A' + 10),
    _ => None,
  }
}

#[cfg(test)]
mod tests {
  use std::sync::atomic::{AtomicUsize, Ordering};
  use std::task::Wake;

  use super::*;

  struct CountingWaker {
    wakes: AtomicUsize,
  }

  impl Wake for CountingWaker {
    fn wake(self: Arc<Self>) {
      self.wakes.fetch_add(1, Ordering::SeqCst);
    }

    fn wake_by_ref(self: &Arc<Self>) {
      self.wakes.fetch_add(1, Ordering::SeqCst);
    }
  }

  #[test]
  fn cold_launch_queue_preserves_fifo_order_and_skips_empty_paths() {
    let q = OpenFileQueue::new();
    q.push_path(PathBuf::new());
    q.push_paths([
      PathBuf::from("/tmp/first.specdraw"),
      PathBuf::new(),
      PathBuf::from("/tmp/second.specdraw.yaml"),
    ]);

    assert_eq!(q.try_pop(), Some(PathBuf::from("/tmp/first.specdraw")));
    assert_eq!(
      q.try_pop(),
      Some(PathBuf::from("/tmp/second.specdraw.yaml"))
    );
    assert_eq!(q.try_pop(), None);
  }

  #[test]
  fn warm_runtime_next_path_wakes_without_polling_and_closes_cleanly() {
    let q = OpenFileQueue::new();
    let counter = Arc::new(CountingWaker {
      wakes: AtomicUsize::new(0),
    });
    let waker = Waker::from(Arc::clone(&counter));
    let mut cx = Context::from_waker(&waker);

    let mut fut = q.next_path();
    assert_eq!(Pin::new(&mut fut).poll(&mut cx), Poll::Pending);
    assert_eq!(counter.wakes.load(Ordering::SeqCst), 0);

    q.push_path(PathBuf::from("/tmp/warm-opened.specdraw"));
    assert_eq!(counter.wakes.load(Ordering::SeqCst), 1);
    assert_eq!(
      Pin::new(&mut fut).poll(&mut cx),
      Poll::Ready(Some(PathBuf::from("/tmp/warm-opened.specdraw")))
    );

    let mut fut2 = q.next_path();
    assert_eq!(Pin::new(&mut fut2).poll(&mut cx), Poll::Pending);
    q.close();
    assert_eq!(counter.wakes.load(Ordering::SeqCst), 2);
    assert_eq!(Pin::new(&mut fut2).poll(&mut cx), Poll::Ready(None));
  }

  #[test]
  fn parses_local_file_uris_with_spaces_cjk_plus_and_windows_drives() {
    assert_eq!(
      parse_file_uri_for_platform("file:///Users/hal/My%20Docs/arch+v2.specdraw", false),
      Some(PathBuf::from("/Users/hal/My Docs/arch+v2.specdraw"))
    );
    assert_eq!(
      parse_file_uri_for_platform("FILE://localhost/tmp/%E6%9E%B6%E6%9E%84.specdraw", false),
      Some(PathBuf::from("/tmp/架构.specdraw"))
    );
    assert_eq!(
      parse_file_uri_for_platform("file:///C:/Users/hal/My%20Arch/sys.specdraw", true),
      Some(PathBuf::from("C:/Users/hal/My Arch/sys.specdraw"))
    );
    assert_eq!(
      resolve_launch_file_arg("file:///tmp/demo.specdraw"),
      Some(PathBuf::from("/tmp/demo.specdraw"))
    );
    assert_eq!(
      resolve_launch_file_arg("fixtures/arch-engine.specdraw.yaml"),
      Some(PathBuf::from("fixtures/arch-engine.specdraw.yaml"))
    );
  }

  #[test]
  fn rejects_non_file_schemes_remote_hosts_and_malformed_percent_escapes() {
    assert_eq!(
      parse_file_uri_to_path("https://specdraw.dev/arch.specdraw"),
      None
    );
    assert_eq!(
      parse_file_uri_to_path("file://remote.example/share/a.specdraw"),
      None
    );
    assert_eq!(parse_file_uri_to_path("file:///tmp/bad%ZZ.specdraw"), None);
    assert_eq!(parse_file_uri_to_path("file:///tmp/%FF%FE.specdraw"), None);
    assert_eq!(parse_file_uri_to_path("file:///tmp/trunc%2"), None);
    assert_eq!(resolve_launch_file_arg(""), None);
  }
}
