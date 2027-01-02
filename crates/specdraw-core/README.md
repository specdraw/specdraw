# `specdraw-core`

Pure-Rust declarative engineering diagram engine for **[SpecDraw](https://github.com/specdraw/specdraw)**.

Compile a single semantic IR (`.specdraw.yaml` / `.specdraw.json`) into publication-grade **SVG, 2× PNG, RGBA, vector PDF, and native editable DrawingML PPTX** diagrams across **9 engineering diagram kinds**, **33 built-in pure-SVG tech-stack vector icons**, and **5 WCAG-AA verified themes**, backed by **`cosmic-text`** typography, an **8px-grid A\* orthogonal obstacle-avoiding router**, and **8 deterministic geometric lint gates**.

Designed with **zero GUI / Dioxus dependencies** and full `wasm32-unknown-unknown` compatibility (zero host imports, zero `'unsafe-eval'`).

## Installation

```toml
[dependencies]
specdraw-core = "1.2"
```

For minimal WASM or custom-font builds without PNG/PDF exporters, JSON Schema, or bundled fonts:

```toml
[dependencies]
specdraw-core = { version = "1.2", default-features = false }
```

## Quick Example

```rust
use specdraw_core::import::{MermaidImportOptions, import_mermaid};
use specdraw_core::ir::{Document, ThemePreset};
use specdraw_core::render::Engine;

fn main() -> Result<(), Box<dyn std::error::Error>> {
  let imported = import_mermaid(
    "flowchart LR\n  A([Client]) --> B[API Gateway]\n  B --> C[(Orders DB)]\n",
    &MermaidImportOptions::default(),
  )?;

  let mut doc: Document = imported.document;
  doc.theme.preset = ThemePreset::EditorialLight;

  let mut engine = Engine::bundled();
  let rendered = engine.render(&doc)?;
  assert!(rendered.report.ok, "lint diagnostics: {:?}", rendered.report.diagnostics);

  let svg: &str = &rendered.svg;
  let png_2x: Vec<u8> = engine.export_png(&rendered, 2.0)?;
  let pdf: Vec<u8> = engine.export_pdf(&rendered)?;
  println!("Rendered {}x{} ({}B SVG, {}B PNG, {}B PDF)", rendered.width, rendered.height, svg.len(), png_2x.len(), pdf.len());
  Ok(())
}
```

## Cargo Features

| Feature | Default | Description |
| :--- | :---: | :--- |
| `bundled-fonts` | Yes | Embeds 5 SIL OFL 1.1 fonts (`Inter`, `JetBrains Mono`, GB2312-subset `Noto Sans SC`) for zero-setup cross-platform text parity (`<= 1.06px`). |
| `export-raster` | Yes | Enables `resvg` 2× PNG and RGBA rasterization (`Engine::export_png`, `Engine::export_rgba`). |
| `export-pdf` | Yes | Enables `svg2pdf` vector PDF export (`Engine::export_pdf`, `Engine::export_png_and_pdf`). |
| `export-pptx` | Yes | Enables pure-Rust native editable DrawingML `.pptx` slide export (`Engine::export_pptx`, zero rasterization; excluded from `wasm`). |
| `schema` | Yes | Enables Draft 2020-12 JSON Schema export via `schemars` (disable for lean WASM builds). |
| `wasm` | No | Exposes the zero-host-import `extern "C"` WASM ABI (`wasm_render`, `wasm_validate`, `wasm_diff`, `wasm_export_pptx`, `wasm_import_source`, etc.) for browser playgrounds, VS Code, and Obsidian plugins. |
| `typst-wasm` | No | Exposes the `wasm-minimal-protocol` native Typst WASM plugin bridge with compact font-metrics synthesis for zero-CLI Typst PDF compilation. |

## Key Capabilities

- **9 Diagram Kinds**: `arch`, `c4`, `gantt`, `mindmap`, `sequence`, `flowchart`, `class`, `er`, `state`
- **33 Built-In Pure-SVG Tech-Stack Icons (`icon`) + Sanitized Custom SVG Icon Directories (`CustomIconRegistry`)**: 24×24 zero-`<foreignObject>` `<path>` emblems across 7 categories (`rust`, `python`, `typescript`, `postgres`, `redis`, `kafka`, `kubernetes`, `docker`, `aws`, `envoy`, `llm`, `gpu`, `observability`, etc.) plus optional local `.svg` icon directory loading (`CustomIconRegistry::load_dir`, hard-rejecting `<script>`/`<foreignObject>`/external links with zero WASM bloat) for `arch`, `flowchart`, and `c4` with `Did you mean` validation
- **Native Editable DrawingML `.pptx` Export (`export-pptx`)**: Maps pure-SVG shapes, connectors, native PowerPoint arrowheads / synthesized UML & Crow's-Foot markers, tech-stack icons, and grouped editable multi-line text boxes to 16:9 widescreen OOXML slides with deterministic PKZIP 2.0 packaging
- **Cloud-Native Semantic Shapes**: Built-in `cloud`, `gateway`, `cache`, and `user` pure-SVG shapes across `arch` (10 explicit shapes) and `flowchart` (12 shapes), preserved 1:1 during `flowchart → arch` conversion
- **5 WCAG-AA Themes**: `editorial-light`, `editorial-dark`, `blueprint`, `academic`, `sketch`
- **Unified Edge Visual Styling**: Inline `line_style` (`solid` / `dashed` / `dotted` / `thick`), symmetric `start_marker` / `end_marker` (12 markers including UML & Crow's-Foot), custom `tone` / `#RRGGBB` `color`, and `override > inline > semantic default` resolution across connector-based kinds
- **Spatial Stability & Conversion**: Backward-compatible absolute node pinning (`overrides.nodes.<id>.{x, y}`), deterministic Flowchart → Layered Architecture upgrade (`convert::convert_flowchart_to_arch`), and bounded IR numerics with cross-edge A\* scratch reuse
- **On-Demand Rendering Targets**: `Engine::render_with_target` (`RenderTarget::{LintOnly, BrowserOnly, UsvgOnly, Dual}`) skips unused SVG serialization during `validate` and live interactive previews
- **Deterministic 11-Source Importers (`import::import_any_source`, `SourceFormat`)**: Auto-detects (`--from auto`) and imports **Mermaid** (all 8 diagram kinds with `classDef`/`style`/`linkStyle`/v11 cloud shapes & `enhance`), **Terraform / OpenTofu** (`.tf` / `.tf.json` → `arch` / `c4` with VPC/module grouping & cloud icons), **GitHub Actions Workflows** (`.github/workflows/*.yml` → `flowchart` with transitive reduction & matrix/environment metadata), **Kubernetes manifests** (multi-doc YAML/JSON/`List` → `arch` / `c4` grouped by namespace with auto icons), **Protobuf** (`.proto` → `class` / `er` / `sequence`), **GraphQL SDL** (`.graphql`/`.gql` → `class` / `er` / `sequence`), **Docker Compose** (`docker-compose.yml` / `compose.yaml` → `arch` / `c4` with automatic tech-stack icon matching), **Prisma Schema** (`schema.prisma` → `er` with Crow's-Foot cardinality & implicit M:N tables), **SQL DDL** (PostgreSQL / MySQL / SQLite → `er` with Crow's-Foot cardinality & join-table inference), **Cargo** (`cargo metadata` JSON & `Cargo.toml` → `arch` / `c4` with external tail folding), and **OpenAPI 3.x** (YAML/JSON → `arch` / `sequence`)
- **Semantic & Contract-Level Architecture Diff (`diff::diff_documents`, `diff::augment_any_source_diff`, `diff::render_diff_svg`)**: Compares any two IR documents or external specs ignoring formatting whitespace and visual `overrides`, flags structural, infrastructure, CI/CD, and contract-level breaking changes (deleted stateful Terraform resources or newly exposed `0.0.0.0/0` ports, removed GitHub Actions triggers/`needs:`/`environment:` approvals, removed K8s services/ports, OpenAPI endpoints, Protobuf RPCs/fields/tags, GraphQL fields/required inputs), and renders three-tone (`+ NEW` emerald / `~ MOD` amber / `- Removed` crimson) highlighted pure-SVG diff diagrams with exact CJK `TextEngine` pill sizing
- **Progressive Presentation Mode (`progressive` & multi-slide `svgs_to_pptx`)**: Renders stepped pure-SVG frames and multi-slide editable DrawingML `.pptx` decks with locked static geometry, pure-SVG opacity dimming, and `cosmic-text` progress banners from automatic stages (`step`, `main` hot-path, layers/groups, phases, branches, critical path, topological waves) or explicit stage specs
- **Declarative Architecture Compliance Rules (`rules::check_document_rules`)**: Evaluates `forbid_edge` (direct & transitive), `allow_only_edges`, `forbid_cycles` (Tarjan SCC with minimal cycle witness), `require_group`, `max_fan_out`, and `max_fan_in` rules from `specdraw.toml` against `.specdraw` IR and all 11 external code/schema/IaC/CI sources
- **IR v1.0 Stable Contract & Idempotent Migration (`ir::migrate_document`, `ir::migrate_source`)**: Freezes all 9 diagram kinds and 21 `DiagnosticCode` wire names under `IR_VERSION = "1.0"`, preserves 100% zero-warning backward compatibility for legacy `0.1` documents throughout `1.x`, and keeps internal layout/routing/`usvg` details private (`pub(crate)`) for clean `1.x` SemVer guarantees
- **IR Validator 2.0 & Safe Auto-Fix**: Structured syntax diagnostics with exact `line`/`column`, `field_path`, and Damerau-Levenshtein `Did you mean` hints (`ir::syntax_error_diagnostic`), 6 AI semantic quality warnings (`DISCONNECTED_NODE`, `DUPLICATE_EDGE`, `INCOMPLETE_DECISION`, `UNUSED_PARTICIPANT`, `PLACEHOLDER_TEXT`, `HIGH_EDGE_CROSSINGS`), compact topology `ValidationSummary`, and deterministic lossless `ir::fix_document`
- **Inline Superscript / Subscript Typography (`^{sup}` / `_{sub}`)**: Zero-dependency inline script parsing rendered via exact `cosmic-text` scaled metrics and pure-SVG `<tspan>` baseline offsets (plus PowerPoint DrawingML `baseline="30000"` / `"-25000"`), with zero `<foreignObject>` and preserved backtick literals / `\^{` escapes
- **Custom Font/Icon Directories & Project Config (`FontBundle::load_dir`, `CustomIconRegistry::load_dir`, `config::ProjectConfig`)**: Deterministically load external `.ttf`/`.otf`/`.ttc` fonts and sanitized `.svg` team icons, and discover `.git`-bounded `specdraw.toml` defaults (`font_dir`, `icon_dir`, theme/render/md/rules policy) with `CLI > IR > specdraw.toml > built-in defaults` precedence
- **Congestion-Aware Orthogonal Bus / Trunk & Outer-Corridor Routing**: High-fan-out (`>= 5`) and narrow-channel congested hubs automatically merge onto centered trunk rails, long multi-rank flowchart skip edges auto-select outer corridors, and axis-selective corridor attraction routes around interior traffic, backed by deterministic geometric baseline locks across 29 stress fixtures
- **WASM Bridge (`--features wasm` / `--features typst-wasm`)**: Exposes `wasm_validate` (`RenderTarget::LintOnly`), `wasm_render`, `wasm_diff` (three-tone semantic diff SVG + JSON), `wasm_export_pptx` (editable DrawingML `.pptx` bytes), `wasm_convert_format` (YAML ↔ JSON), `wasm_import_source` (auto-detect all 11 formats), `wasm_import_mermaid`, `wasm_import_mermaid_opts` (`enhance` / `as_arch`), and `wasm_convert_to_arch` with zero host imports and zero `'unsafe-eval'`

## Bundled Fonts & License

- Crate source code is released under the [MIT License](LICENSE).
- Optional bundled fonts (`Inter`, `JetBrains Mono`, `Noto Sans SC` GB2312 subset) are distributed under the SIL Open Font License 1.1 (see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and `assets/fonts/README.md`).

Full documentation, frozen IR v1.0 specification, AI Agent Skill, and Desktop Studio live at [github.com/specdraw/specdraw](https://github.com/specdraw/specdraw).
