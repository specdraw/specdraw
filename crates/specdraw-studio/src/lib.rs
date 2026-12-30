//! Dioxus 0.7 + `dioxus-shadcn` Desktop Studio library for `specdraw`.

pub mod app;
pub mod clipboard;
pub mod fonts;
pub mod highlight;
pub mod i18n;
pub mod open_queue;
pub mod preferences;
pub mod recent;
pub mod state;
pub(crate) mod ui;
pub mod viewport;
pub mod watcher;

pub use app::{StudioApp, StudioLaunchConfig};
pub use open_queue::OpenFileQueue;
pub use state::{BuiltInSample, HistoryStack, StudioWorkspace};
pub use viewport::{ViewportCamera, ViewportCommand, ViewportEvent};
