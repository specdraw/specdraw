//! Zero-dependency C-ABI WASM bridge for browser / edge execution (`--features wasm`).
//!
//! Compile with:
//! ```sh
//! cargo rustc -p specdraw-core --no-default-features --features wasm \
//!   --release --target wasm32-unknown-unknown --crate-type cdylib
//! ```
//!
//! Browser callers stream-instantiate `specdraw_core.wasm` (strict CSP, zero `'unsafe-eval'`),
//! pass fetched OpenType/TrueType font bytes via [`wasm_load_font`], initialize the
//! engine via [`wasm_init_engine`], and invoke [`wasm_render`] to receive a JSON payload
//! containing `{ ok, width, height, svg, report }`.

use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::convert::convert_flowchart_to_arch;
use crate::diagnostics::{Diagnostic, DiagnosticCode, ValidationMetrics, ValidationReport};
use crate::diff::{DiagramDiff, diff_documents, render_diff_svg};
use crate::import::{
  ImportOptions, ImportTargetKind, ImportWarning, MermaidImportOptions, MermaidKind, SourceFormat,
  import_any_source, import_mermaid,
};
use crate::ir::{DiagramKind, Document, ThemePreset, ThemeTokens, syntax_error_report};
use crate::render::{Engine, RenderTarget};
use crate::text::FontBundle;

#[derive(Default)]
struct WasmState {
  bundle: FontBundle,
  engine: Option<Engine>,
  last_output: Vec<u8>,
}

static STATE: OnceLock<Mutex<WasmState>> = OnceLock::new();

fn state() -> &'static Mutex<WasmState> {
  STATE.get_or_init(|| Mutex::new(WasmState::default()))
}

#[derive(Serialize)]
struct WasmRenderResult {
  ok: bool,
  width: u32,
  height: u32,
  svg: String,
  report: ValidationReport,
}

#[derive(Serialize)]
struct WasmImportResult {
  ok: bool,
  source_kind: Option<MermaidKind>,
  yaml: String,
  warnings: Vec<ImportWarning>,
  error: Option<String>,
}

#[derive(Serialize)]
struct WasmUnifiedImportResult {
  ok: bool,
  source_format: Option<SourceFormat>,
  source_kind: Option<String>,
  yaml: String,
  warnings: Vec<ImportWarning>,
  error: Option<String>,
}

#[derive(Serialize)]
struct WasmConvertResult {
  ok: bool,
  yaml: String,
  error: Option<String>,
}

#[derive(Serialize)]
struct WasmFormatResult {
  ok: bool,
  format: &'static str,
  output: String,
  error: Option<String>,
}

#[derive(Serialize)]
struct WasmDiffResult {
  ok: bool,
  width: u32,
  height: u32,
  svg: String,
  diff: Option<DiagramDiff>,
  summary_text: String,
  error: Option<String>,
}

#[derive(Default, Deserialize)]
struct WasmDiffThemeSpec {
  #[serde(default)]
  preset: Option<String>,
  #[serde(default)]
  theme: Option<String>,
  #[serde(default)]
  theme_mode: Option<u32>,
  #[serde(default)]
  tokens: Option<ThemeTokens>,
}

/// Bitflag for [`wasm_import_mermaid_opts`] and [`wasm_import_source`]: apply SpecDraw Auto-Enhance.
pub const WASM_IMPORT_FLAG_ENHANCE: u32 = 1 << 0;
/// Bitflag for [`wasm_import_mermaid_opts`] and [`wasm_import_source`]: project to `arch`.
pub const WASM_IMPORT_FLAG_AS_ARCH: u32 = 1 << 1;
/// Bitflag for [`wasm_import_source`]: project to `c4` (e.g. Cargo -> C4).
pub const WASM_IMPORT_FLAG_AS_C4: u32 = 1 << 2;
/// Bitflag for [`wasm_import_source`]: project to `sequence` (e.g. OpenAPI/Proto/GraphQL -> Sequence).
pub const WASM_IMPORT_FLAG_AS_SEQUENCE: u32 = 1 << 3;
/// Bitflag for [`wasm_import_source`]: project to `class` (e.g. Protobuf/GraphQL -> Class).
pub const WASM_IMPORT_FLAG_AS_CLASS: u32 = 1 << 4;
/// Bitflag for [`wasm_import_source`]: project to `er` (e.g. Protobuf/GraphQL/SQL -> ER).
pub const WASM_IMPORT_FLAG_AS_ER: u32 = 1 << 5;

/// Allocates `len` bytes in WASM linear memory so JavaScript can copy input buffers in.
#[unsafe(no_mangle)]
pub extern "C" fn wasm_alloc(len: usize) -> *mut u8 {
  let mut buf = Vec::<u8>::with_capacity(len.max(1));
  let ptr = buf.as_mut_ptr();
  std::mem::forget(buf);
  ptr
}

/// Frees a buffer previously allocated by [`wasm_alloc`].
///
/// # Safety
/// `ptr` and `len` must match an earlier call to [`wasm_alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_dealloc(ptr: *mut u8, len: usize) {
  if ptr.is_null() {
    return;
  }
  let cap = len.max(1);
  // SAFETY: Caller guarantees `ptr` came from `wasm_alloc(len)`.
  unsafe {
    let _ = Vec::from_raw_parts(ptr, 0, cap);
  }
}

/// Loads a raw `.ttf` / `.otf` font face into the active WASM [`FontBundle`].
/// Returns the total number of loaded font faces.
///
/// # Safety
/// `ptr` must point to `len` valid bytes in linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_load_font(ptr: *const u8, len: usize) -> usize {
  if ptr.is_null() || len == 0 {
    return 0;
  }
  // SAFETY: Caller guarantees `ptr..ptr+len` is valid readable memory.
  let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
  let Ok(mut guard) = state().lock() else {
    return 0;
  };
  let next = std::mem::take(&mut guard.bundle).with_font(slice.to_vec());
  let count = next.faces().len();
  guard.bundle = next;
  guard.engine = None;
  count
}

/// Builds (or rebuilds) the internal [`Engine`] from all loaded fonts.
/// Returns the number of loaded font faces.
#[unsafe(no_mangle)]
pub extern "C" fn wasm_init_engine() -> usize {
  let Ok(mut guard) = state().lock() else {
    return 0;
  };
  let count = guard.bundle.faces().len();
  let bundle = guard.bundle.clone();
  guard.engine = Some(Engine::from_bundle(bundle));
  count
}

/// Renders a UTF-8 `.specdraw.yaml` / `.specdraw.json` input into a JSON response buffer.
///
/// `theme_mode`: `0` = keep document preset, `1` = `editorial-light`,
/// `2` = `editorial-dark`, `3` = `blueprint`, `4` = `academic`, `5` = `sketch`.
/// Returns `1` on valid diagram (`ok == true`), `0` if syntax or lint errors occurred.
/// Read the UTF-8 JSON output via [`wasm_result_ptr`] and [`wasm_result_len`].
///
/// # Safety
/// `ptr` must point to `len` valid UTF-8 bytes in linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_render(ptr: *const u8, len: usize, theme_mode: u32) -> u32 {
  let input = if ptr.is_null() || len == 0 {
    ""
  } else {
    // SAFETY: Caller guarantees `ptr..ptr+len` is valid readable memory.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).unwrap_or("")
  };

  let Ok(mut guard) = state().lock() else {
    return 0;
  };
  if guard.engine.is_none() {
    let bundle = guard.bundle.clone();
    guard.engine = Some(Engine::from_bundle(bundle));
  }

  let (ok, payload) = match guard.engine.as_mut() {
    Some(engine) => render_json_payload(engine, input, theme_mode),
    None => (false, "{}".into()),
  };
  guard.last_output = payload.into_bytes();
  u32::from(ok)
}

/// Renders a UTF-8 `.specdraw.yaml` / `.specdraw.json` input into a native editable
/// DrawingML `.pptx` byte buffer (ECMA-376 PresentationML, 16:9 widescreen slide).
///
/// `theme_mode`: `0` = keep document preset, `1` = `editorial-light`,
/// `2` = `editorial-dark`, `3` = `blueprint`, `4` = `academic`, `5` = `sketch`.
/// Returns `1` on success (`wasm_result_ptr` / `wasm_result_len` hold the raw `.pptx`
/// PKZIP bytes) or `0` on failure (result buffer holds a UTF-8 error message).
///
/// # Safety
/// `ptr` must point to `len` valid UTF-8 bytes in linear memory.
#[cfg(feature = "export-pptx")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_export_pptx(ptr: *const u8, len: usize, theme_mode: u32) -> u32 {
  let input = if ptr.is_null() || len == 0 {
    ""
  } else {
    // SAFETY: Caller guarantees `ptr..ptr+len` is valid readable memory.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).unwrap_or("")
  };

  let Ok(mut guard) = state().lock() else {
    return 0;
  };
  if guard.engine.is_none() {
    let bundle = guard.bundle.clone();
    guard.engine = Some(Engine::from_bundle(bundle));
  }

  let result = match guard.engine.as_mut() {
    Some(engine) => export_pptx_bytes(engine, input, theme_mode),
    None => Err("WASM engine failed to initialize".to_owned()),
  };
  match result {
    Ok(pptx_bytes) => {
      guard.last_output = pptx_bytes;
      1
    }
    Err(err_msg) => {
      guard.last_output = err_msg.into_bytes();
      0
    }
  }
}

/// Validates a UTF-8 `.specdraw.yaml` / `.specdraw.json` / `.specdraw` input with zero
/// SVG serialization overhead (`RenderTarget::LintOnly`), writing the full [`ValidationReport`]
/// JSON (including `line`, `column`, `field_path`, semantic warnings, and `summary`) to the
/// result buffer.
///
/// Returns `1` if `report.ok == true`, `0` otherwise.
///
/// # Safety
/// `ptr` must point to `len` valid UTF-8 bytes in linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_validate(ptr: *const u8, len: usize) -> u32 {
  let input = if ptr.is_null() || len == 0 {
    ""
  } else {
    // SAFETY: Caller guarantees `ptr..ptr+len` is valid readable memory.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).unwrap_or("")
  };

  let Ok(mut guard) = state().lock() else {
    return 0;
  };
  if guard.engine.is_none() {
    let bundle = guard.bundle.clone();
    guard.engine = Some(Engine::from_bundle(bundle));
  }

  let (ok, payload) = match guard.engine.as_mut() {
    Some(engine) => validate_json_payload(engine, input),
    None => (false, "{}".into()),
  };
  guard.last_output = payload.into_bytes();
  u32::from(ok)
}

/// Converts a Mermaid diagram (`flowchart`/`graph`, `sequenceDiagram`, `mindmap`,
/// `classDiagram`, `erDiagram`, `stateDiagram-v2`, `C4Context`/`C4Container`/`C4Component`,
/// or `gantt`) into canonical `.specdraw.yaml` JSON result.
///
/// # Safety
/// `ptr` must point to `len` valid UTF-8 bytes in linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_import_mermaid(ptr: *const u8, len: usize) -> u32 {
  // SAFETY: Forwarded directly to `wasm_import_mermaid_opts` with identical pointer contract.
  unsafe { wasm_import_mermaid_opts(ptr, len, 0) }
}

/// Converts a Mermaid diagram with optional bitflags:
/// - bit 0 (`1`): `enhance` (`MermaidImportOptions { enhance: true }`)
/// - bit 1 (`2`): `as_arch` (upgrade imported `flowchart` into layered `arch`)
///
/// # Safety
/// `ptr` must point to `len` valid UTF-8 bytes in linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_import_mermaid_opts(ptr: *const u8, len: usize, flags: u32) -> u32 {
  let input = if ptr.is_null() || len == 0 {
    ""
  } else {
    // SAFETY: Caller guarantees `ptr..ptr+len` is valid readable memory.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).unwrap_or("")
  };

  let Ok(mut guard) = state().lock() else {
    return 0;
  };
  let (ok, payload) = import_mermaid_with_options_json_payload(input, flags);
  guard.last_output = payload.into_bytes();
  u32::from(ok)
}

/// Upgrades an existing `.specdraw.yaml` / `.specdraw.json` `flowchart` document into a
/// 12-column layered `arch` diagram and writes `{ ok, yaml, error }` JSON to the result buffer.
///
/// # Safety
/// `ptr` must point to `len` valid UTF-8 bytes in linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_convert_to_arch(ptr: *const u8, len: usize) -> u32 {
  let input = if ptr.is_null() || len == 0 {
    ""
  } else {
    // SAFETY: Caller guarantees `ptr..ptr+len` is valid readable memory.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).unwrap_or("")
  };

  let Ok(mut guard) = state().lock() else {
    return 0;
  };
  let (ok, payload) = convert_to_arch_json_payload(input);
  guard.last_output = payload.into_bytes();
  u32::from(ok)
}

/// Converts a `.specdraw.yaml` or `.specdraw.json` document losslessly between canonical
/// YAML (`to_json == 0`) and pretty JSON (`to_json != 0`), writing `{ ok, format, output, error }`
/// JSON to the result buffer.
///
/// # Safety
/// `ptr` must point to `len` valid UTF-8 bytes in linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_convert_format(ptr: *const u8, len: usize, to_json: u32) -> u32 {
  let input = if ptr.is_null() || len == 0 {
    ""
  } else {
    // SAFETY: Caller guarantees `ptr..ptr+len` is valid readable memory.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).unwrap_or("")
  };

  let Ok(mut guard) = state().lock() else {
    return 0;
  };
  let (ok, payload) = convert_format_json_payload(input, to_json != 0);
  guard.last_output = payload.into_bytes();
  u32::from(ok)
}

/// Converts an external diagram/schema/code source into canonical `.specdraw.yaml` JSON.
///
/// - `format_code`: `0` = `auto`, `1` = `mermaid`, `2` = `sql`, `3` = `cargo`, `4` = `openapi`, `5` = `compose`, `6` = `prisma`, `7` = `k8s`, `8` = `proto`, `9` = `graphql`, `10` = `terraform`, `11` = `gha`.
/// - `flags`: bit 0 = `enhance`, bit 1 = `arch`, bit 2 = `c4`, bit 3 = `sequence`, bit 4 = `class`, bit 5 = `er`.
///
/// # Safety
/// `ptr` must point to `len` valid UTF-8 bytes in linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_import_source(
  ptr: *const u8,
  len: usize,
  format_code: u32,
  flags: u32,
) -> u32 {
  let input = if ptr.is_null() || len == 0 {
    ""
  } else {
    // SAFETY: Caller guarantees `ptr..ptr+len` is valid readable memory.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).unwrap_or("")
  };

  let Ok(mut guard) = state().lock() else {
    return 0;
  };
  let (ok, payload) = import_source_json_payload(input, format_code, flags);
  guard.last_output = payload.into_bytes();
  u32::from(ok)
}

/// Computes a deterministic semantic topology diff between `old_ptr..old_len` and
/// `new_ptr..new_len`, returning structured change counts, breaking-change alerts,
/// and a three-tone highlighted pure SVG (`#16A34A` added, `#D97706` modified,
/// `#DC2626` removed, zero `<foreignObject>`).
///
/// `theme_ptr..theme_len` accepts:
/// - empty string or `"{}"` / `"doc"` to keep the target document's theme preset,
/// - a plain preset name (`"light"`, `"editorial-light"`, `"dark"`, `"editorial-dark"`,
///   `"blueprint"`, `"academic"`, `"sketch"`),
/// - or a JSON object `{ "preset"?: string, "theme"?: string, "theme_mode"?: 0..5, "tokens"?: ThemeTokens }`.
///
/// Returns `1` on success, `0` on parse/validation/render failure.
///
/// # Safety
/// Every non-null `(ptr, len)` pair must point to `len` valid UTF-8 bytes in linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_diff(
  old_ptr: *const u8,
  old_len: usize,
  new_ptr: *const u8,
  new_len: usize,
  theme_ptr: *const u8,
  theme_len: usize,
) -> u32 {
  let old_input = if old_ptr.is_null() || old_len == 0 {
    ""
  } else {
    // SAFETY: Caller guarantees `old_ptr..old_ptr+old_len` is valid readable memory.
    let bytes = unsafe { std::slice::from_raw_parts(old_ptr, old_len) };
    std::str::from_utf8(bytes).unwrap_or("")
  };
  let new_input = if new_ptr.is_null() || new_len == 0 {
    ""
  } else {
    // SAFETY: Caller guarantees `new_ptr..new_ptr+new_len` is valid readable memory.
    let bytes = unsafe { std::slice::from_raw_parts(new_ptr, new_len) };
    std::str::from_utf8(bytes).unwrap_or("")
  };
  let theme_json = if theme_ptr.is_null() || theme_len == 0 {
    ""
  } else {
    // SAFETY: Caller guarantees `theme_ptr..theme_ptr+theme_len` is valid readable memory.
    let bytes = unsafe { std::slice::from_raw_parts(theme_ptr, theme_len) };
    std::str::from_utf8(bytes).unwrap_or("")
  };

  let Ok(mut guard) = state().lock() else {
    return 0;
  };
  if guard.engine.is_none() {
    let bundle = guard.bundle.clone();
    guard.engine = Some(Engine::from_bundle(bundle));
  }

  let (ok, payload) = match guard.engine.as_mut() {
    Some(engine) => diff_json_payload(engine, old_input, new_input, theme_json),
    None => (false, "{}".into()),
  };
  guard.last_output = payload.into_bytes();
  u32::from(ok)
}

/// Pure-Rust core behind [`wasm_import_source`].
#[must_use]
pub fn import_source_json_payload(input: &str, format_code: u32, flags: u32) -> (bool, String) {
  let from: Option<SourceFormat> = match format_code {
    0 => None,
    1 => Some(SourceFormat::Mermaid),
    2 => Some(SourceFormat::Sql),
    3 => Some(SourceFormat::Cargo),
    4 => Some(SourceFormat::OpenApi),
    5 => Some(SourceFormat::Compose),
    6 => Some(SourceFormat::Prisma),
    7 => Some(SourceFormat::Kubernetes),
    8 => Some(SourceFormat::Protobuf),
    9 => Some(SourceFormat::GraphQl),
    10 => Some(SourceFormat::Terraform),
    11 => Some(SourceFormat::GitHubActions),
    other => {
      let payload = WasmUnifiedImportResult {
        ok: false,
        source_format: None,
        source_kind: None,
        yaml: String::new(),
        warnings: Vec::new(),
        error: Some(format!("unsupported format_code {other}")),
      };
      return (false, serde_json::to_string(&payload).unwrap_or_default());
    }
  };
  let target_kind = if (flags & WASM_IMPORT_FLAG_AS_C4) != 0 {
    ImportTargetKind::C4
  } else if (flags & WASM_IMPORT_FLAG_AS_SEQUENCE) != 0 {
    ImportTargetKind::Sequence
  } else if (flags & WASM_IMPORT_FLAG_AS_CLASS) != 0 {
    ImportTargetKind::Class
  } else if (flags & WASM_IMPORT_FLAG_AS_ER) != 0 {
    ImportTargetKind::Er
  } else if (flags & WASM_IMPORT_FLAG_AS_ARCH) != 0 {
    ImportTargetKind::Arch
  } else {
    ImportTargetKind::Auto
  };
  let opts = ImportOptions {
    enhance: (flags & WASM_IMPORT_FLAG_ENHANCE) != 0,
    target_kind,
    ..ImportOptions::default()
  };

  match import_any_source(input, from, &opts) {
    Ok(res) => match res.document.to_yaml() {
      Ok(yaml) => {
        let payload = WasmUnifiedImportResult {
          ok: true,
          source_format: Some(res.source_format),
          source_kind: Some(res.source_kind),
          yaml,
          warnings: res.warnings,
          error: None,
        };
        (true, serde_json::to_string(&payload).unwrap_or_default())
      }
      Err(err) => {
        let payload = WasmUnifiedImportResult {
          ok: false,
          source_format: Some(res.source_format),
          source_kind: Some(res.source_kind),
          yaml: String::new(),
          warnings: res.warnings,
          error: Some(err.to_string()),
        };
        (false, serde_json::to_string(&payload).unwrap_or_default())
      }
    },
    Err(err) => {
      let payload = WasmUnifiedImportResult {
        ok: false,
        source_format: None,
        source_kind: None,
        yaml: String::new(),
        warnings: Vec::new(),
        error: Some(err.to_string()),
      };
      (false, serde_json::to_string(&payload).unwrap_or_default())
    }
  }
}

/// Pure-Rust core behind [`wasm_import_mermaid`].
#[must_use]
pub fn import_mermaid_json_payload(input: &str) -> (bool, String) {
  import_mermaid_with_options_json_payload(input, 0)
}

/// Pure-Rust core behind [`wasm_import_mermaid_opts`].
#[must_use]
pub fn import_mermaid_with_options_json_payload(input: &str, flags: u32) -> (bool, String) {
  let opts = MermaidImportOptions {
    enhance: (flags & WASM_IMPORT_FLAG_ENHANCE) != 0,
    ..MermaidImportOptions::default()
  };
  let as_arch = (flags & WASM_IMPORT_FLAG_AS_ARCH) != 0;
  match import_mermaid(input, &opts) {
    Ok(mut res) => {
      let mut doc = res.document;
      if as_arch && doc.kind() == DiagramKind::Flowchart {
        match convert_flowchart_to_arch(&doc) {
          Ok(arch_doc) => doc = arch_doc,
          Err(err) => {
            let payload = WasmImportResult {
              ok: false,
              source_kind: Some(res.source_kind),
              yaml: String::new(),
              warnings: res.warnings,
              error: Some(err.to_string()),
            };
            return (false, serde_json::to_string(&payload).unwrap_or_default());
          }
        }
      } else if as_arch {
        res.warnings.push(ImportWarning {
          line: 1,
          code: "IGNORED_AS_ARCH".to_owned(),
          message: format!(
            "Ignored --as-arch because imported Mermaid diagram is '{}' rather than 'flowchart'.",
            doc.kind().as_str()
          ),
        });
      }
      match doc.to_yaml() {
        Ok(yaml) => {
          let payload = WasmImportResult {
            ok: true,
            source_kind: Some(res.source_kind),
            yaml,
            warnings: res.warnings,
            error: None,
          };
          (true, serde_json::to_string(&payload).unwrap_or_default())
        }
        Err(err) => {
          let payload = WasmImportResult {
            ok: false,
            source_kind: Some(res.source_kind),
            yaml: String::new(),
            warnings: res.warnings,
            error: Some(err.to_string()),
          };
          (false, serde_json::to_string(&payload).unwrap_or_default())
        }
      }
    }
    Err(err) => {
      let payload = WasmImportResult {
        ok: false,
        source_kind: None,
        yaml: String::new(),
        warnings: Vec::new(),
        error: Some(err.to_string()),
      };
      (false, serde_json::to_string(&payload).unwrap_or_default())
    }
  }
}

/// Pure-Rust core behind [`wasm_convert_to_arch`].
#[must_use]
pub fn convert_to_arch_json_payload(input: &str) -> (bool, String) {
  let doc = match Document::parse(input) {
    Ok(d) => d,
    Err(err) => {
      let payload = WasmConvertResult {
        ok: false,
        yaml: String::new(),
        error: Some(err.to_string()),
      };
      return (false, serde_json::to_string(&payload).unwrap_or_default());
    }
  };
  match convert_flowchart_to_arch(&doc).and_then(|arch| arch.to_yaml().map_err(|e| e.to_string())) {
    Ok(yaml) => {
      let payload = WasmConvertResult {
        ok: true,
        yaml,
        error: None,
      };
      (true, serde_json::to_string(&payload).unwrap_or_default())
    }
    Err(err) => {
      let payload = WasmConvertResult {
        ok: false,
        yaml: String::new(),
        error: Some(err.to_string()),
      };
      (false, serde_json::to_string(&payload).unwrap_or_default())
    }
  }
}

/// Pure-Rust core behind [`wasm_convert_format`].
#[must_use]
pub fn convert_format_json_payload(input: &str, to_json: bool) -> (bool, String) {
  let format = if to_json { "json" } else { "yaml" };
  let doc = match Document::parse(input) {
    Ok(d) => d,
    Err(err) => {
      let payload = WasmFormatResult {
        ok: false,
        format,
        output: String::new(),
        error: Some(err.to_string()),
      };
      return (false, serde_json::to_string(&payload).unwrap_or_default());
    }
  };
  let serialized = if to_json {
    doc.to_json_pretty()
  } else {
    doc.to_yaml()
  };
  match serialized {
    Ok(output) => {
      let payload = WasmFormatResult {
        ok: true,
        format,
        output,
        error: None,
      };
      (true, serde_json::to_string(&payload).unwrap_or_default())
    }
    Err(err) => {
      let payload = WasmFormatResult {
        ok: false,
        format,
        output: String::new(),
        error: Some(err.to_string()),
      };
      (false, serde_json::to_string(&payload).unwrap_or_default())
    }
  }
}

/// Pointer to the UTF-8 JSON result written by the latest [`wasm_render`] call.
#[unsafe(no_mangle)]
pub extern "C" fn wasm_result_ptr() -> *const u8 {
  let Ok(guard) = state().lock() else {
    return std::ptr::null();
  };
  guard.last_output.as_ptr()
}

/// Byte length of the UTF-8 JSON result written by the latest [`wasm_render`] call.
#[unsafe(no_mangle)]
pub extern "C" fn wasm_result_len() -> usize {
  let Ok(guard) = state().lock() else {
    return 0;
  };
  guard.last_output.len()
}

/// Pure-Rust core behind [`wasm_validate`] (also unit-testable on native targets).
///
/// Runs IR parsing, structural/semantic checks, layout, A* routing, and geometric lint
/// using `RenderTarget::LintOnly` (skipping SVG serialization) and returns the JSON
/// [`ValidationReport`] including `line`/`column`/`field_path` and compact `summary`.
#[must_use]
pub fn validate_json_payload(engine: &mut Engine, input: &str) -> (bool, String) {
  let report = match Document::parse(input) {
    Ok(doc) => engine.validate(&doc),
    Err(err) => syntax_error_report(input, &err),
  };
  let ok = report.ok;
  (ok, serde_json::to_string(&report).unwrap_or_default())
}

/// Pure-Rust core behind [`wasm_export_pptx`] (also unit-testable on native targets).
///
/// Parses and validates `input`, applies optional `theme_mode` (`0..=5`), renders
/// `RenderTarget::BrowserOnly`, and converts the pure SVG into a spec-compliant editable
/// DrawingML `.pptx` archive (`PK\x03\x04`).
#[cfg(feature = "export-pptx")]
pub fn export_pptx_bytes(
  engine: &mut Engine,
  input: &str,
  theme_mode: u32,
) -> Result<Vec<u8>, String> {
  let mut doc = Document::parse(input).map_err(|err| format!("IR parse error: {err}"))?;
  if let Some(preset) = theme_preset_from_mode(theme_mode) {
    doc.theme.preset = preset;
  }
  let ir_report = doc.validate();
  if !ir_report.ok {
    let first_msg = ir_report
      .diagnostics
      .first()
      .map(|d| format!("[{:?}] {}", d.code, d.message))
      .unwrap_or_else(|| "diagram failed structural validation".to_owned());
    return Err(format!("IR validation error: {first_msg}"));
  }
  let rendered = engine
    .render_with_target(&doc, RenderTarget::BrowserOnly)
    .map_err(|err| format!("render error: {err}"))?;
  if !rendered.report.ok {
    let first_msg = rendered
      .report
      .diagnostics
      .first()
      .map(|d| format!("[{:?}] {}", d.code, d.message))
      .unwrap_or_else(|| "diagram failed geometric lint".to_owned());
    return Err(format!("geometric validation error: {first_msg}"));
  }
  engine
    .export_pptx(&rendered)
    .map_err(|err| format!("PPTX export error: {err}"))
}

/// Pure-Rust core behind [`wasm_render`] (also unit-testable on native targets).
#[must_use]
pub fn render_json_payload(engine: &mut Engine, input: &str, theme_mode: u32) -> (bool, String) {
  let mut doc = match Document::parse(input) {
    Ok(d) => d,
    Err(err) => {
      let report = syntax_error_report(input, &err);
      let res = WasmRenderResult {
        ok: false,
        width: 0,
        height: 0,
        svg: String::new(),
        report,
      };
      return (false, serde_json::to_string(&res).unwrap_or_default());
    }
  };

  match theme_mode {
    1 => doc.theme.preset = ThemePreset::EditorialLight,
    2 => doc.theme.preset = ThemePreset::EditorialDark,
    3 => doc.theme.preset = ThemePreset::Blueprint,
    4 => doc.theme.preset = ThemePreset::Academic,
    5 => doc.theme.preset = ThemePreset::Sketch,
    _ => {}
  }

  let ir_report = doc.validate();
  if !ir_report.ok {
    let res = WasmRenderResult {
      ok: false,
      width: 0,
      height: 0,
      svg: String::new(),
      report: ir_report,
    };
    return (false, serde_json::to_string(&res).unwrap_or_default());
  }

  match engine.render_with_target(&doc, RenderTarget::BrowserOnly) {
    Ok(rendered) => {
      let ok = rendered.report.ok;
      let res = WasmRenderResult {
        ok,
        width: rendered.width,
        height: rendered.height,
        svg: rendered.svg,
        report: rendered.report,
      };
      (ok, serde_json::to_string(&res).unwrap_or_default())
    }
    Err(err) => {
      let report = ValidationReport::from_parts(
        vec![Diagnostic::error(
          DiagnosticCode::IrSyntaxError,
          None,
          err.to_string(),
          "Inspect diagram payload.",
        )],
        ValidationMetrics::default(),
      );
      let res = WasmRenderResult {
        ok: false,
        width: 0,
        height: 0,
        svg: String::new(),
        report,
      };
      (false, serde_json::to_string(&res).unwrap_or_default())
    }
  }
}

fn theme_preset_from_mode(mode: u32) -> Option<ThemePreset> {
  match mode {
    1 => Some(ThemePreset::EditorialLight),
    2 => Some(ThemePreset::EditorialDark),
    3 => Some(ThemePreset::Blueprint),
    4 => Some(ThemePreset::Academic),
    5 => Some(ThemePreset::Sketch),
    _ => None,
  }
}

fn parse_diff_theme_json(raw: &str) -> Result<(Option<ThemePreset>, Option<ThemeTokens>), String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() || trimmed == "{}" || trimmed.eq_ignore_ascii_case("doc") {
    return Ok((None, None));
  }
  if let Some(preset) = ThemePreset::parse(trimmed) {
    return Ok((Some(preset), None));
  }
  if trimmed.starts_with('"') {
    let parsed_str: String =
      serde_json::from_str(trimmed).map_err(|e| format!("invalid theme_json string: {e}"))?;
    let inner = parsed_str.trim();
    if inner.is_empty() || inner.eq_ignore_ascii_case("doc") {
      return Ok((None, None));
    }
    let preset = ThemePreset::parse(inner)
      .ok_or_else(|| format!("unsupported theme preset '{inner}' in theme_json"))?;
    return Ok((Some(preset), None));
  }
  let spec: WasmDiffThemeSpec =
    serde_json::from_str(trimmed).map_err(|e| format!("invalid theme_json object: {e}"))?;
  let preset = if let Some(name) = spec.preset.as_deref().or(spec.theme.as_deref()) {
    let inner = name.trim();
    if inner.is_empty() || inner.eq_ignore_ascii_case("doc") {
      None
    } else {
      Some(
        ThemePreset::parse(inner)
          .ok_or_else(|| format!("unsupported theme preset '{inner}' in theme_json"))?,
      )
    }
  } else {
    spec.theme_mode.and_then(theme_preset_from_mode)
  };
  Ok((preset, spec.tokens))
}

fn apply_token_overrides(dst: &mut ThemeTokens, src: &ThemeTokens) {
  if src.bg.is_some() {
    dst.bg.clone_from(&src.bg);
  }
  if src.surface.is_some() {
    dst.surface.clone_from(&src.surface);
  }
  if src.ink.is_some() {
    dst.ink.clone_from(&src.ink);
  }
  if src.muted.is_some() {
    dst.muted.clone_from(&src.muted);
  }
  if src.border.is_some() {
    dst.border.clone_from(&src.border);
  }
  if src.accent.is_some() {
    dst.accent.clone_from(&src.accent);
  }
}

fn diff_error_payload(msg: String) -> (bool, String) {
  let payload = WasmDiffResult {
    ok: false,
    width: 0,
    height: 0,
    svg: String::new(),
    diff: None,
    summary_text: String::new(),
    error: Some(msg),
  };
  (false, serde_json::to_string(&payload).unwrap_or_default())
}

/// Pure-Rust core behind [`wasm_diff`] (also unit-testable on native targets).
///
/// Parses `old_input` and `new_input` as canonical SpecDraw IR v0.1, computes a
/// deterministic [`DiagramDiff`], validates `new_doc`, and renders a three-tone
/// visual diff SVG (`#16A34A` added, `#D97706` modified, `#DC2626` removed) with
/// zero `<foreignObject>` elements.
#[must_use]
pub fn diff_json_payload(
  engine: &mut Engine,
  old_input: &str,
  new_input: &str,
  theme_json: &str,
) -> (bool, String) {
  let (theme_override, token_override) = match parse_diff_theme_json(theme_json) {
    Ok(v) => v,
    Err(err) => return diff_error_payload(err),
  };
  let old_doc = match Document::parse(old_input) {
    Ok(d) => d,
    Err(err) => return diff_error_payload(format!("old IR parse error: {err}")),
  };
  let mut new_doc = match Document::parse(new_input) {
    Ok(d) => d,
    Err(err) => return diff_error_payload(format!("new IR parse error: {err}")),
  };
  let ir_report = new_doc.validate();
  if !ir_report.ok {
    let first_msg = ir_report
      .diagnostics
      .first()
      .map(|d| format!("[{:?}] {}", d.code, d.message))
      .unwrap_or_else(|| "target IR failed structural validation".to_owned());
    return diff_error_payload(format!("new IR validation error: {first_msg}"));
  }
  if let Some(tokens) = token_override {
    apply_token_overrides(&mut new_doc.theme.tokens, &tokens);
  }

  let diff = diff_documents(&old_doc, &new_doc);
  let summary_text = diff.format_text();
  match render_diff_svg(engine, &new_doc, &diff, theme_override) {
    Ok(rendered) => {
      let payload = WasmDiffResult {
        ok: true,
        width: rendered.width,
        height: rendered.height,
        svg: rendered.svg,
        diff: Some(diff),
        summary_text,
        error: None,
      };
      (true, serde_json::to_string(&payload).unwrap_or_default())
    }
    Err(err) => diff_error_payload(format!("failed rendering diff SVG: {err}")),
  }
}

#[cfg(all(test, feature = "bundled-fonts"))]
mod tests {
  use super::*;

  #[test]
  fn wasm_json_bridge_renders_valid_and_reports_invalid_cleanly() {
    let mut engine = Engine::bundled();
    let yaml = include_str!("../../../fixtures/mindmap-roadmap.specdraw.yaml");
    let (ok, json) = render_json_payload(&mut engine, yaml, 2);
    assert!(ok);
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid json");
    assert_eq!(parsed["ok"], true);
    assert!(parsed["svg"].as_str().expect("svg").contains("#0B1120"));

    let (bad_ok, bad_json) = render_json_payload(&mut engine, "not: valid: [", 0);
    assert!(!bad_ok);
    assert!(bad_json.contains("IR_SYNTAX_ERROR"));

    let (imp_ok, imp_json) = import_mermaid_json_payload("flowchart LR\n  A[Start] --> B[End]");
    assert!(imp_ok);
    let imp_val: serde_json::Value = serde_json::from_str(&imp_json).expect("valid import json");
    assert_eq!(imp_val["ok"], true);
    assert_eq!(imp_val["source_kind"], "flowchart");
    assert!(
      imp_val["yaml"]
        .as_str()
        .expect("yaml")
        .contains("flowchart")
    );

    for (src, expected_kind) in [
      (
        include_str!("../../../fixtures/mermaid/payment-class.mmd"),
        "class",
      ),
      (
        include_str!("../../../fixtures/mermaid/saas-billing-er.mmd"),
        "er",
      ),
      (
        include_str!("../../../fixtures/mermaid/order-state.mmd"),
        "state",
      ),
      (
        include_str!("../../../fixtures/mermaid/specdraw-mindmap.mmd"),
        "mindmap",
      ),
      (
        include_str!("../../../fixtures/mermaid/styled-deploy-flow.mmd"),
        "flowchart",
      ),
      (
        include_str!("../../../fixtures/mermaid/c4-containers.mmd"),
        "c4",
      ),
      (
        include_str!("../../../fixtures/mermaid/release-gantt.mmd"),
        "gantt",
      ),
    ] {
      let (ok_mmd, mmd_json) = import_mermaid_json_payload(src);
      assert!(ok_mmd, "WASM import failed for {expected_kind}");
      let val: serde_json::Value = serde_json::from_str(&mmd_json).expect("valid json");
      assert_eq!(val["ok"], true);
      assert_eq!(val["source_kind"], expected_kind);
      let yaml_str = val["yaml"].as_str().expect("yaml");
      let (ren_ok, _) = render_json_payload(&mut engine, yaml_str, 1);
      assert!(ren_ok, "WASM render failed for imported {expected_kind}");
    }

    // Verify S12.7 `wasm_import_mermaid_opts` (enhance + as_arch) and `wasm_convert_to_arch`.
    let flow_src = "flowchart TB\n  start([Start]) ==> api[Gateway]\n  api --> db[(Database)]\n";
    let (enh_ok, enh_json) =
      import_mermaid_with_options_json_payload(flow_src, WASM_IMPORT_FLAG_ENHANCE);
    assert!(enh_ok);
    let enh_val: serde_json::Value = serde_json::from_str(&enh_json).expect("valid enhance json");
    let enh_yaml = enh_val["yaml"].as_str().expect("yaml");
    assert!(enh_yaml.contains("tone: green"));
    assert!(enh_yaml.contains("animated: true"));

    let (arch_ok, arch_json) = import_mermaid_with_options_json_payload(
      flow_src,
      WASM_IMPORT_FLAG_ENHANCE | WASM_IMPORT_FLAG_AS_ARCH,
    );
    assert!(arch_ok);
    let arch_val: serde_json::Value = serde_json::from_str(&arch_json).expect("valid arch json");
    let arch_yaml = arch_val["yaml"].as_str().expect("yaml");
    assert!(arch_yaml.contains("kind: arch"));
    let (ren_arch_ok, _) = render_json_payload(&mut engine, arch_yaml, 1);
    assert!(ren_arch_ok, "upgraded arch diagram must render cleanly");

    let (conv_ok, conv_json) = convert_to_arch_json_payload(enh_yaml);
    assert!(conv_ok);
    let conv_val: serde_json::Value = serde_json::from_str(&conv_json).expect("valid convert json");
    assert_eq!(conv_val["ok"], true);
    assert!(
      conv_val["yaml"]
        .as_str()
        .expect("yaml")
        .contains("kind: arch")
    );

    let (non_flow_ok, non_flow_json) = convert_to_arch_json_payload(yaml);
    assert!(!non_flow_ok);
    let non_flow_val: serde_json::Value =
      serde_json::from_str(&non_flow_json).expect("valid error json");
    assert_eq!(non_flow_val["ok"], false);
    assert!(non_flow_val["error"].as_str().is_some());

    // Verify S15.1 `wasm_convert_format` lossless YAML <-> JSON round-trip and error handling.
    let (to_json_ok, to_json_payload) = convert_format_json_payload(yaml, true);
    assert!(to_json_ok);
    let to_json_val: serde_json::Value =
      serde_json::from_str(&to_json_payload).expect("valid format json");
    assert_eq!(to_json_val["ok"], true);
    assert_eq!(to_json_val["format"], "json");
    let json_doc_str = to_json_val["output"].as_str().expect("json output");
    let parsed_doc: serde_json::Value =
      serde_json::from_str(json_doc_str).expect("valid serialized IR json");
    assert_eq!(parsed_doc["version"], "0.1");
    assert_eq!(parsed_doc["diagram"]["kind"], "mindmap");

    // Imported Mermaid documents emit canonical IR v1.0, and legacy v0.1 stays 0-warning.
    assert!(
      enh_yaml.contains("version: \"1.0\"")
        || enh_yaml.contains("version: '1.0'")
        || enh_yaml.contains("version: 1.0"),
      "imported IR must emit canonical version 1.0: {enh_yaml}"
    );
    let (legacy_val_ok, legacy_val_json) = validate_json_payload(&mut engine, yaml);
    assert!(
      legacy_val_ok,
      "legacy v0.1 IR must validate cleanly: {legacy_val_json}"
    );
    let legacy_rep: serde_json::Value =
      serde_json::from_str(&legacy_val_json).expect("valid legacy validate json");
    assert_eq!(legacy_rep["warning_count"], 0);

    let (to_yaml_ok, to_yaml_payload) = convert_format_json_payload(json_doc_str, false);
    assert!(to_yaml_ok);
    let to_yaml_val: serde_json::Value =
      serde_json::from_str(&to_yaml_payload).expect("valid format yaml");
    assert_eq!(to_yaml_val["ok"], true);
    assert_eq!(to_yaml_val["format"], "yaml");
    let yaml_roundtrip = to_yaml_val["output"].as_str().expect("yaml output");
    let (rt_render_ok, _) = render_json_payload(&mut engine, yaml_roundtrip, 1);
    assert!(
      rt_render_ok,
      "JSON->YAML round-tripped IR must render cleanly"
    );

    let (bad_fmt_ok, bad_fmt_payload) = convert_format_json_payload("not: valid: [", true);
    assert!(!bad_fmt_ok);
    let bad_fmt_val: serde_json::Value =
      serde_json::from_str(&bad_fmt_payload).expect("valid bad format json");
    assert_eq!(bad_fmt_val["ok"], false);
    assert!(bad_fmt_val["error"].as_str().is_some());

    // Verify S16.3 `wasm_validate` (`RenderTarget::LintOnly`) returns summary, syntax line/col, and semantic warnings.
    let (val_ok, val_json) = validate_json_payload(&mut engine, yaml);
    assert!(val_ok);
    let val_rep: serde_json::Value = serde_json::from_str(&val_json).expect("valid validate json");
    assert_eq!(val_rep["ok"], true);
    assert_eq!(val_rep["summary"]["kind"], "mindmap");

    let typo_yaml =
      "version: \"0.1\"\nmeta:\n  titel: \"Typo\"\ndiagram:\n  kind: \"flowchart\"\n  nodes: []\n";
    let (typo_ok, typo_json) = validate_json_payload(&mut engine, typo_yaml);
    assert!(!typo_ok);
    let typo_rep: serde_json::Value = serde_json::from_str(&typo_json).expect("typo json");
    assert_eq!(typo_rep["diagnostics"][0]["line"], 3);
    assert_eq!(typo_rep["diagnostics"][0]["field_path"], "meta.titel");
    assert!(
      typo_rep["diagnostics"][0]["suggestion"]
        .as_str()
        .unwrap_or("")
        .contains("Did you mean `title`?")
    );

    // Verify S17.2 `wasm_import_source` auto-detects SQL DDL -> ER and renders cleanly.
    let sql = include_str!("../../../fixtures/sql/postgres-saas.sql");
    let (sql_ok, sql_json) = import_source_json_payload(sql, 0, WASM_IMPORT_FLAG_ENHANCE);
    assert!(sql_ok, "WASM SQL import failed: {sql_json}");
    let sql_val: serde_json::Value = serde_json::from_str(&sql_json).expect("valid sql json");
    assert_eq!(sql_val["source_format"], "sql");
    assert_eq!(sql_val["source_kind"], "sql_ddl");
    let sql_yaml = sql_val["yaml"].as_str().expect("sql yaml");
    let (sql_ren_ok, _) = render_json_payload(&mut engine, sql_yaml, 1);
    assert!(sql_ren_ok, "WASM SQL ER diagram must render cleanly");

    // Verify S17.3 `wasm_import_source` auto-detects Cargo.toml -> Arch and C4 cleanly.
    let cargo_toml = include_str!("../../../Cargo.toml");
    let (cargo_ok, cargo_json) = import_source_json_payload(cargo_toml, 0, WASM_IMPORT_FLAG_AS_C4);
    assert!(cargo_ok, "WASM Cargo C4 import failed: {cargo_json}");
    let cargo_val: serde_json::Value = serde_json::from_str(&cargo_json).expect("valid cargo json");
    assert_eq!(cargo_val["source_format"], "cargo");
    let cargo_yaml = cargo_val["yaml"].as_str().expect("cargo yaml");
    let (cargo_ren_ok, _) = render_json_payload(&mut engine, cargo_yaml, 1);
    assert!(cargo_ren_ok, "WASM Cargo C4 diagram must render cleanly");

    // Verify S17.4 `wasm_import_source` auto-detects OpenAPI 3.x YAML -> Arch and Sequence cleanly.
    let oas_yaml = include_str!("../../../fixtures/openapi/commerce-api.yaml");
    let (oas_ok, oas_json) = import_source_json_payload(oas_yaml, 0, WASM_IMPORT_FLAG_AS_SEQUENCE);
    assert!(oas_ok, "WASM OpenAPI sequence import failed: {oas_json}");
    let oas_val: serde_json::Value = serde_json::from_str(&oas_json).expect("valid oas json");
    assert_eq!(oas_val["source_format"], "openapi");
    assert_eq!(oas_val["source_kind"], "openapi_3");

    // Verify S19.3 `wasm_import_source` auto-detects Docker Compose -> Arch/C4 and Prisma -> ER.
    let compose_src = include_str!("../../../fixtures/compose/cloud-ai-stack.compose.yaml");
    let (cmp_ok, cmp_json) = import_source_json_payload(
      compose_src,
      0,
      WASM_IMPORT_FLAG_ENHANCE | WASM_IMPORT_FLAG_AS_C4,
    );
    assert!(cmp_ok, "WASM Compose C4 import failed: {cmp_json}");
    let cmp_val: serde_json::Value = serde_json::from_str(&cmp_json).expect("valid compose json");
    assert_eq!(cmp_val["source_format"], "compose");
    let cmp_yaml = cmp_val["yaml"].as_str().expect("compose yaml");
    let (cmp_ren_ok, _) = render_json_payload(&mut engine, cmp_yaml, 1);
    assert!(cmp_ren_ok, "WASM Compose C4 diagram must render cleanly");

    let prisma_src = include_str!("../../../fixtures/prisma/saas-billing.prisma");
    let (pri_ok, pri_json) = import_source_json_payload(prisma_src, 0, 0);
    assert!(pri_ok, "WASM Prisma import failed: {pri_json}");
    let pri_val: serde_json::Value = serde_json::from_str(&pri_json).expect("valid prisma json");
    assert_eq!(pri_val["source_format"], "prisma");
    let pri_yaml = pri_val["yaml"].as_str().expect("prisma yaml");
    let (pri_ren_ok, _) = render_json_payload(&mut engine, pri_yaml, 1);
    assert!(pri_ren_ok, "WASM Prisma ER diagram must render cleanly");
    let oas_ir = oas_val["yaml"].as_str().expect("oas yaml");
    let (oas_ren_ok, _) = render_json_payload(&mut engine, oas_ir, 1);
    assert!(
      oas_ren_ok,
      "WASM OpenAPI sequence diagram must render cleanly"
    );
  }

  #[test]
  fn wasm_diff_bridge_detects_semantic_and_breaking_changes_across_themes() {
    let mut engine = Engine::bundled();
    let old_yaml = include_str!("../../../fixtures/er-saas-billing.specdraw.yaml");

    // 1. Identical documents yield has_changes == false and pure SVG with zero <foreignObject>.
    let (same_ok, same_json) = diff_json_payload(&mut engine, old_yaml, old_yaml, "");
    assert!(same_ok, "identical diff failed: {same_json}");
    let same_val: serde_json::Value = serde_json::from_str(&same_json).expect("valid diff json");
    assert_eq!(same_val["ok"], true);
    assert_eq!(same_val["diff"]["has_changes"], false);
    assert_eq!(same_val["diff"]["has_breaking"], false);
    let same_svg = same_val["svg"].as_str().expect("svg");
    assert!(same_svg.starts_with("<svg "));
    assert!(!same_svg.contains("<foreignObject"));
    assert!(same_svg.contains("DIFF SUMMARY"));

    // 2. Construct modified ER document: drop a column (breaking), remove an entity (breaking),
    //    and add a new entity + relation.
    let mut modified_doc = Document::from_yaml(old_yaml).expect("parse er");
    if let crate::ir::Diagram::Er(er) = &mut modified_doc.diagram {
      er.entities[0].columns.pop();
      let removed = er.entities.pop().expect("pop entity");
      er.relations
        .retain(|r| r.from != removed.id && r.to != removed.id);
      let anchor = er.entities[0].id.clone();
      er.entities.push(crate::ir::ErEntity {
        id: "audit_logs".to_owned(),
        name: "audit_logs".to_owned(),
        subtitle: None,
        group: None,
        tone: None,
        columns: vec![crate::ir::ErColumn {
          name: "id".to_owned(),
          data_type: "uuid".to_owned(),
          key: Some(crate::ir::ErKeyKind::Pk),
          nullable: false,
          note: None,
        }],
      });
      er.relations.push(crate::ir::ErRelation {
        id: Some("rel_audit".to_owned()),
        from: anchor,
        to: "audit_logs".to_owned(),
        from_card: crate::ir::Cardinality::One,
        to_card: crate::ir::Cardinality::ZeroOrMore,
        label: Some("logs".to_owned()),
        identifying: false,
        from_side: None,
        to_side: None,
        corridor: None,
        tone: None,
        color: None,
        animated: None,
        line_style: None,
        start_marker: None,
        end_marker: None,
      });
    }
    let new_yaml = modified_doc.to_yaml().expect("serialize modified");

    // 3. Verify theme_json object with dark preset and custom token override.
    let (diff_ok, diff_json) = diff_json_payload(
      &mut engine,
      old_yaml,
      &new_yaml,
      r##"{"preset":"editorial-dark","tokens":{"accent":"#38BDF8"}}"##,
    );
    assert!(diff_ok, "breaking diff failed: {diff_json}");
    let val: serde_json::Value = serde_json::from_str(&diff_json).expect("valid diff json");
    assert_eq!(val["ok"], true);
    assert_eq!(val["diff"]["has_changes"], true);
    assert_eq!(val["diff"]["has_breaking"], true);
    assert_eq!(val["diff"]["counts"]["nodes_added"], 1);
    assert_eq!(val["diff"]["counts"]["nodes_removed"], 1);
    assert_eq!(val["diff"]["counts"]["nodes_modified"], 1);
    assert!(
      val["summary_text"]
        .as_str()
        .unwrap_or("")
        .contains("BREAKING")
    );
    let diff_svg = val["svg"].as_str().expect("diff svg");
    assert!(
      diff_svg.contains("#0B1120"),
      "dark theme background expected"
    );
    assert!(diff_svg.contains("#16A34A"), "added emerald expected");
    assert!(diff_svg.contains("#D97706"), "modified amber expected");
    assert!(diff_svg.contains("#DC2626"), "removed crimson expected");
    assert!(!diff_svg.contains("<foreignObject"));

    // 4. Plain preset string and theme_mode integer forms work cleanly.
    let (bp_ok, bp_json) = diff_json_payload(&mut engine, old_yaml, &new_yaml, "blueprint");
    assert!(bp_ok, "plain blueprint theme failed: {bp_json}");
    let (mode_ok, mode_json) =
      diff_json_payload(&mut engine, old_yaml, &new_yaml, r#"{"theme_mode":2}"#);
    assert!(mode_ok, "theme_mode json failed: {mode_json}");

    // 5. Invalid old IR, invalid new IR, and invalid theme_json fail fast with descriptive errors.
    let (bad_old_ok, bad_old_json) = diff_json_payload(&mut engine, "not: valid: [", &new_yaml, "");
    assert!(!bad_old_ok);
    assert!(bad_old_json.contains("old IR parse error"));

    let (bad_new_ok, bad_new_json) = diff_json_payload(&mut engine, old_yaml, "not: valid: [", "");
    assert!(!bad_new_ok);
    assert!(bad_new_json.contains("new IR parse error"));

    let (bad_theme_ok, bad_theme_json) = diff_json_payload(
      &mut engine,
      old_yaml,
      &new_yaml,
      r#"{"preset":"neon-vapor"}"#,
    );
    assert!(!bad_theme_ok);
    assert!(bad_theme_json.contains("unsupported theme preset"));
  }

  #[test]
  fn wasm_import_source_supports_k8s_format_code_and_auto() {
    let k8s_yaml = include_str!("../../../fixtures/k8s/cloud-ai-platform.k8s.yaml");
    for fmt_code in [0u32, 7u32] {
      let (ok, payload) = import_source_json_payload(k8s_yaml, fmt_code, WASM_IMPORT_FLAG_ENHANCE);
      assert!(ok, "k8s wasm import failed (code {fmt_code}): {payload}");
      let val: serde_json::Value = serde_json::from_str(&payload).expect("valid json");
      assert_eq!(val["source_format"], "k8s");
      assert!(
        val["yaml"]
          .as_str()
          .is_some_and(|y| y.contains("Namespace: app"))
      );
    }
    let (ok_c4, payload_c4) = import_source_json_payload(k8s_yaml, 7, WASM_IMPORT_FLAG_AS_C4);
    assert!(ok_c4, "k8s c4 wasm import failed: {payload_c4}");
    let val_c4: serde_json::Value = serde_json::from_str(&payload_c4).expect("valid c4 json");
    assert!(
      val_c4["yaml"]
        .as_str()
        .is_some_and(|y| y.contains("kind: c4"))
    );

    let proto_src = include_str!("../../../fixtures/proto/orders.proto");
    let (ok_p, payload_p) = import_source_json_payload(proto_src, 8, WASM_IMPORT_FLAG_AS_CLASS);
    assert!(ok_p, "proto wasm import failed: {payload_p}");
    let val_p: serde_json::Value = serde_json::from_str(&payload_p).expect("valid proto json");
    assert_eq!(val_p["source_format"], "proto");
    assert!(
      val_p["yaml"]
        .as_str()
        .is_some_and(|y| y.contains("kind: class"))
    );

    let gql_src = include_str!("../../../fixtures/graphql/commerce.graphql");
    let (ok_g, payload_g) = import_source_json_payload(gql_src, 9, WASM_IMPORT_FLAG_AS_ER);
    assert!(ok_g, "graphql wasm import failed: {payload_g}");
    let val_g: serde_json::Value = serde_json::from_str(&payload_g).expect("valid gql json");
    assert_eq!(val_g["source_format"], "graphql");
    assert!(
      val_g["yaml"]
        .as_str()
        .is_some_and(|y| y.contains("kind: er"))
    );

    let tf_src = include_str!("../../../fixtures/terraform/aws-cloud-stack.tf");
    for fmt_code in [0u32, 10u32] {
      let (ok_tf, payload_tf) =
        import_source_json_payload(tf_src, fmt_code, WASM_IMPORT_FLAG_ENHANCE);
      assert!(
        ok_tf,
        "terraform wasm import failed (code {fmt_code}): {payload_tf}"
      );
      let val_tf: serde_json::Value = serde_json::from_str(&payload_tf).expect("valid tf json");
      assert_eq!(val_tf["source_format"], "terraform");
      assert!(
        val_tf["yaml"]
          .as_str()
          .is_some_and(|y| y.contains("aws_db_instance_primary"))
      );
    }
    let (ok_tf_c4, payload_tf_c4) = import_source_json_payload(tf_src, 10, WASM_IMPORT_FLAG_AS_C4);
    assert!(ok_tf_c4, "terraform c4 wasm import failed: {payload_tf_c4}");
    let val_tf_c4: serde_json::Value =
      serde_json::from_str(&payload_tf_c4).expect("valid tf c4 json");
    assert!(
      val_tf_c4["yaml"]
        .as_str()
        .is_some_and(|y| y.contains("kind: c4"))
    );

    let gha_src = include_str!("../../../fixtures/gha/ci-cd-release.yml");
    for fmt_code in [0u32, 11u32] {
      let (ok_gha, payload_gha) =
        import_source_json_payload(gha_src, fmt_code, WASM_IMPORT_FLAG_ENHANCE);
      assert!(
        ok_gha,
        "gha wasm import failed (code {fmt_code}): {payload_gha}"
      );
      let val_gha: serde_json::Value = serde_json::from_str(&payload_gha).expect("valid gha json");
      assert_eq!(val_gha["source_format"], "gha");
      assert!(
        val_gha["yaml"]
          .as_str()
          .is_some_and(|y| y.contains("kind: flowchart"))
      );
    }
  }

  #[cfg(feature = "export-pptx")]
  #[test]
  fn wasm_export_pptx_produces_valid_ooxml_archive_and_rejects_invalid_ir() {
    let mut engine = Engine::bundled();
    let yaml = include_str!("../../../fixtures/arch-engine.specdraw.yaml");
    let pptx = export_pptx_bytes(&mut engine, yaml, 2).expect("export dark pptx");
    assert!(
      pptx.starts_with(&[0x50, 0x4B, 0x03, 0x04]),
      "PPTX must start with PKZIP signature"
    );
    assert!(pptx.len() > 2048, "PPTX archive unexpectedly small");
    let raw_str = String::from_utf8_lossy(&pptx);
    assert!(
      raw_str.contains("ppt/slides/slide1.xml"),
      "PPTX archive must contain slide1.xml entry"
    );

    let err = export_pptx_bytes(&mut engine, "not: valid: [", 1)
      .expect_err("invalid IR must fail PPTX export");
    assert!(err.contains("IR parse error"));
  }
}
