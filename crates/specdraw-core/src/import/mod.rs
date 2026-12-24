//! One-way importers converting external diagram formats into canonical IR v0.1.

pub mod mermaid;

pub use mermaid::{
  ImportError, ImportWarning, MermaidImportOptions, MermaidImportResult, MermaidKind,
  import_mermaid,
};
