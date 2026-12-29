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

/// Canonical IR specification version emitted by this crate (`IR v1.0`).
pub const IR_VERSION: &str = "1.0";

/// All IR schema versions accepted by `specdraw-core` `1.x` without warnings.
///
/// Legacy `"0.1"` documents remain first-class throughout `1.x` for strict
/// zero-breakage backward compatibility; new documents emit [`IR_VERSION`].
pub const SUPPORTED_IR_VERSIONS: &[&str] = &[IR_VERSION, "0.1"];

/// Returns `true` when `version` is accepted by this crate (`"1.0"` or legacy `"0.1"`).
#[must_use]
pub fn is_supported_ir_version(version: &str) -> bool {
  SUPPORTED_IR_VERSIONS.contains(&version)
}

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
  fn ir_version_is_v1_0_with_v0_1_backward_compat() {
    assert_eq!(IR_VERSION, "1.0");
    assert!(is_supported_ir_version("1.0"));
    assert!(is_supported_ir_version("0.1"));
    assert!(!is_supported_ir_version("0.2"));
    assert!(!is_supported_ir_version("2.0"));
    assert!(engine_banner().contains("IR v1.0"));
  }
}
