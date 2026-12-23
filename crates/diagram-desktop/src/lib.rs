//! Dioxus 0.7 + `dioxus-shadcn` Desktop Studio library for `diagram-arch`.

pub mod app;
pub mod fonts;
pub mod state;
pub mod watcher;

pub use app::{StudioApp, StudioLaunchConfig};
pub use state::{BuiltInSample, StudioWorkspace};
