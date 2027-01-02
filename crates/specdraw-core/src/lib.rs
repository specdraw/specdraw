//! Pure-Rust AI-native declarative engineering diagram engine (`specdraw-core`).
//!
//! `specdraw-core` provides a single declarative IR (`IR v1.0`, 100% backward-compatible
//! with `IR v0.1`) across 9 engineering diagram kinds (`arch`, `c4`, `gantt`, `mindmap`,
//! `sequence`, `flowchart`, `class`, `er`, `state`), deterministic text shaping
//! (`cosmic-text`), obstacle-avoiding orthogonal A* routing, 21 structured geometric &
//! semantic diagnostics, semantic architecture diffs, multi-source importers, and
//! pure-SVG / PNG / PDF / editable PPTX rendering with zero GUI/Dioxus dependencies.
//!
//! # Quick Start
//!
//! Parse, validate, and render a declarative YAML or JSON diagram into pure SVG
//! (zero `<foreignObject>`):
//!
//! ```
//! # #[cfg(feature = "bundled-fonts")]
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! use specdraw_core::{DiagramKind, Document, Engine};
//! use specdraw_core::templates::starter_yaml;
//!
//! let yaml = starter_yaml(DiagramKind::Arch, "quickstart");
//! let doc = Document::parse(&yaml)?;
//!
//! let mut engine = Engine::bundled();
//! let rendered = engine.render(&doc)?;
//! assert!(rendered.report.ok);
//! assert!(rendered.svg.contains("<svg"));
//! assert!(!rendered.svg.contains("<foreignObject"));
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "bundled-fonts"))]
//! # fn main() {}
//! ```
//!
//! # Semantic Diff & Multi-Source Import
//!
//! ```
//! use specdraw_core::diff::diff_documents;
//! use specdraw_core::import::{ImportFormat, ImportOptions, import_source};
//!
//! let v1 = "CREATE TABLE users (id UUID PRIMARY KEY, email TEXT UNIQUE NOT NULL);";
//! let v2 = "CREATE TABLE users (id UUID PRIMARY KEY);";
//! let opts = ImportOptions {
//!   from: ImportFormat::Sql,
//!   ..ImportOptions::default()
//! };
//!
//! let doc1 = import_source(v1, &opts).expect("import v1").document;
//! let doc2 = import_source(v2, &opts).expect("import v2").document;
//! let diff = diff_documents(&doc1, &doc2);
//! assert!(diff.has_changes);
//! assert!(diff.has_breaking);
//! ```
//!
//! # Cargo Feature Flags
//!
//! | Feature | Default | Purpose |
//! | :--- | :---: | :--- |
//! | `bundled-fonts` | Yes | Embeds SIL OFL 1.1 `Inter`, `JetBrains Mono`, `Noto Sans SC` (GB2312 subset), and `Maple Mono CN` for cross-platform deterministic layout |
//! | `export-raster` | Yes | Headless PNG & straight RGBA rasterization via `resvg` (`Engine::export_png`, `Engine::export_rgba`, `render::rasterize_svg_to_*`) |
//! | `export-pdf` | Yes | Crisp vector PDF export with subsetted embedded fonts via `svg2pdf` (`Engine::export_pdf`) |
//! | `export-pptx` | Yes | Native editable DrawingML `.pptx` slide deck export (`Engine::export_pptx`) |
//! | `schema` | Yes | Draft 2020-12 JSON Schema derivation via `schemars` (`ir::document_json_schema*`, `ir::diagram_kind_schema*`) |
//! | `wasm` | No | Zero-host-import `wasm32-unknown-unknown` C-ABI JSON bridge for browser Playground & VS Code extension |
//!
//! For minimal browser WASM builds, compile with `--no-default-features --features wasm`.
//!
//! # SemVer Stability (`1.x`)
//!
//! Internal layout engines, the A* orthogonal router, and raw `usvg`/`svg` serialization
//! internals are intentionally private (`pub(crate)`), allowing layout and routing
//! improvements throughout `1.x` without breaking SemVer for external Rust callers.

pub mod config;
pub mod convert;
pub mod diagnostics;
pub mod diff;
pub mod geometry;
pub mod import;
pub mod ir;
pub(crate) mod layout;
pub mod lint;
pub mod progressive;
pub mod render;
pub(crate) mod routing;
pub mod rules;
pub mod templates;
pub mod text;
pub mod theme;
#[cfg(feature = "typst-wasm")]
pub mod typst_wasm;
#[cfg(feature = "wasm")]
pub mod wasm;

pub use convert::convert_flowchart_to_arch;
pub use diff::{
  DiagramDiff, DiffSvgOutput, augment_any_source_diff, augment_source_diff, diff_documents,
  render_diff_svg,
};
pub use ir::{DiagramKind, Document, IrError, MigrateResult, migrate_document, migrate_source};
pub use render::{Engine, RenderError, RenderTarget, RenderedDiagram};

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
