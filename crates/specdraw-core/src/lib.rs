//! Pure-Rust core engine for `specdraw`.
//!
//! Designed with zero GUI/Dioxus dependencies so the exact same layout, routing,
//! linting, and SVG rendering pipeline runs in CLI, Desktop Studio, and `wasm32`.

pub mod config;
pub mod convert;
pub mod diagnostics;
pub mod diff;
pub mod geometry;
pub mod import;
pub mod ir;
pub mod layout;
pub mod lint;
pub mod render;
pub mod routing;
pub mod templates;
pub mod text;
pub mod theme;
#[cfg(feature = "wasm")]
pub mod wasm;

pub use convert::convert_flowchart_to_arch;
pub use diff::{DiagramDiff, DiffSvgOutput, augment_source_diff, diff_documents, render_diff_svg};

/// Canonical IR specification version supported by this crate.
pub const IR_VERSION: &str = "0.1";

/// Returns a brief engine capability summary string.
#[must_use]
pub fn engine_banner() -> String {
  format!(
    "specdraw-core v{} (IR v{})",
    env!("CARGO_PKG_VERSION"),
    IR_VERSION
  )
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn ir_version_is_v0_1() {
    assert_eq!(IR_VERSION, "0.1");
    assert!(engine_banner().contains("IR v0.1"));
  }
}
