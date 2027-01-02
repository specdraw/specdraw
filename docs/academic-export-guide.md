# Academic Publishing, Typst / LaTeX Embedding & PR Diff Preview Guide

SpecDraw emits **pure standard SVG** (zero `<foreignObject>`), **vector PDF** (via `svg2pdf`), **high-DPI PNG** (via `resvg`), and **editable DrawingML PPTX** from a single deterministic IR file. This guide covers camera-ready workflows for **Typst**, **LaTeX / Overleaf / arXiv**, **DioxusPress**, and **GitHub PR Visual Diff previews**.

---

## 1. Authoring Publication-Grade Figures (`theme.preset: "academic"`)

Use the built-in `academic` preset (high-contrast monochrome ink with restrained semantic accents, WCAG-AA verified) and native pure-SVG superscript/subscript math notation (`^{sup}` / `_{sub}`):

```yaml
version: "0.1"
meta:
  slug: "fig-multihead-residual"
  title: "Multi-Head Attention Residual Block (H = 6)"
theme:
  preset: "academic"
canvas:
  width: 1200   # 880–960 for single-column, 1200–1360 for two-column spreads
diagram:
  kind: "flowchart"
  direction: "tb"
  groups:
    - { id: "g_heads", title: "Parallel Attention Heads (Q_{h} K_{h}^{T} / √d_{k})", tone: "blue" }
  nodes:
    - { id: "ln1", label: "RMSNorm(x_{l})", shape: "start" }
    - { id: "h1", label: "Head 1 (W_{1}^{Q,K,V})", group: "g_heads" }
    - { id: "h2", label: "Head 2 (W_{2}^{Q,K,V})", group: "g_heads" }
    - { id: "concat", label: "Concat & O-Proj W^{O}", shape: "subroutine" }
    - { id: "add1", label: "Residual Add x_{l} + Attn", shape: "end", tone: "amber" }
  edges:
    - { from: "ln1", to: "h1", kind: "main" }
    - { from: "ln1", to: "h2", kind: "normal" }
    - { from: "h1", to: "concat", kind: "main" }
    - { from: "h2", to: "concat", kind: "normal" }
    - { from: "concat", to: "add1", kind: "main" }
    - { from: "ln1", to: "add1", kind: "dashed", label: "Residual Skip x_{l}" }
```

Validate strictly before rendering so all 8 geometric quality gates (text overflow, node overlap, edge intrusion, crossings, aspect ratio) are guaranteed green:

```bash
specdraw validate fig-multihead-residual.specdraw.yaml --strict
```

Need extra glyphs (Traditional Chinese, Japanese, specialized Unicode math, or institutional fonts) or private research-group SVG icons? Put them in your repo and declare a `specdraw.toml` at the repository root:

```toml
font_dir = "assets/fonts"
icon_dir = "assets/icons"

[render]
themes = "academic"
formats = ["svg", "pdf", "png"]
scale = 3.0
```

---

## 2. Typst Embedding (`#image` with Pure SVG or Vector PDF)

Because SpecDraw never emits `<foreignObject>`, **Typst 0.12+** embeds SpecDraw SVGs directly with crisp vector text and curves — no Inkscape or Chromium conversion required.

```bash
specdraw render figures/src/fig1.specdraw.yaml \
  --themes academic \
  --formats svg,pdf \
  --out-dir figures/build
```

Embed in your `.typ` manuscript:

```typst
#figure(
  image("figures/build/fig-multihead-residual.academic.svg", width: 100%),
  caption: [
    Multi-head attention block with automatic outer-corridor residual skip
    connection ($Q_h K_h^T / sqrt(d_k)$).
  ],
) <fig:mha>
```

> **Tip**: If your venue requires identical font metrics independent of Typst's local system font discovery (e.g. mixed CJK + Latin labels), embed the sibling `.academic.pdf` (or compile Typst with `--font-path` pointing at your `font_dir`).

### 2.1 Zero-CLI Native Typst WASM Plugin (`@preview/specdraw`)

For **Typst 0.13+** workflows where you want to author `.specdraw.yaml` inline inside `.typ` files without running the `specdraw` CLI at all, use the pure-Rust Typst WASM plugin in [packages/typst/](../packages/typst/README.md):

```typst
#import "@preview/specdraw:0.1.0"
#show: specdraw.init.with(theme: "academic", strict: true, width: 100%)
```

- Renders all 9 diagram kinds, Mermaid/SQL/K8s/OpenAPI/Prisma/Protobuf/GraphQL imports (`specdraw.import-diagram`), three-tone visual diffs (`specdraw.diff`), and structured validation (`specdraw.validate`) completely offline inside Typst's WASM sandbox.
- Build and verify locally with `./packages/typst/build-wasm.sh` and `node packages/typst/test.mjs`; see [packages/typst/RELEASE_CHECKLIST.md](../packages/typst/RELEASE_CHECKLIST.md) for Typst Universe packaging.

---

## 3. LaTeX / Overleaf / arXiv Embedding (Vector PDF + Font Audit)

Export print-ready vector PDF (plus optional 3× PNG for slide decks and editable `.pptx` for conference talks):

```bash
specdraw render figures/src/fig1.specdraw.yaml \
  --themes academic \
  --formats pdf,png,pptx \
  --scale 3 \
  --out-dir figures/build
```

Include in LaTeX (`pdflatex`, `xelatex`, or `lualatex`):

```latex
% Single-column figure (recommended canvas.width: 880–960)
\begin{figure}[t]
  \centering
  \includegraphics[width=\linewidth]{figures/build/fig-multihead-residual.academic.pdf}
  \caption{Multi-head attention block rendered deterministically with SpecDraw.}
  \label{fig:mha}
\end{figure}

% Full-width two-column IEEE/ACM/NeurIPS figure (recommended canvas.width: 1200–1360)
\begin{figure*}[t]
  \centering
  \includegraphics[width=\textwidth]{figures/build/fig-multihead-residual.academic.pdf}
  \caption{End-to-end architecture overview.}
  \label{fig:arch}
\end{figure*}
```

### Camera-Ready Font Embedding & PDF Check (IEEE PDF eXpress / ACM TAPS / arXiv)

SpecDraw renders vector PDFs via `svg2pdf` against its bundled SIL OFL 1.1 fonts (converting text shapes deterministically so external viewers never substitute missing system fonts). Verify before camera-ready submission:

```bash
# 1. Confirm zero unembedded fonts and zero Type 3 bitmap fonts
pdffonts figures/build/fig-multihead-residual.academic.pdf

# 2. Check exact vector page dimensions (in PDF points)
pdfinfo figures/build/fig-multihead-residual.academic.pdf | grep -E 'Page size|PDF version'
```

**Expected clean output** (actual output from `specdraw` on `01-academic-multihead-skip.specdraw.yaml`):

```text
name                                 type              encoding         emb sub uni object ID
------------------------------------ ----------------- ---------------- --- --- --- ---------
PCQZVT+Inter-Bold                    CID TrueType      Identity-H       yes yes yes      1  0
CSAQTJ+Inter-Regular                 CID TrueType      Identity-H       yes yes yes      2  0
```

- Every font row is `CID TrueType` with **`emb: yes`**, **`sub: yes`**, **`uni: yes`** (searchable, copyable vector text — zero `Type 3` bitmap fonts and zero unembedded `emb: no` dependencies).
- Re-running `specdraw render` on Linux, macOS, and CI produces matching geometry without needing Chromium or TeX Live plugins.

---

## 4. DioxusPress & Dual-Theme Technical Blogs

For online companion pages, RFCs, or DioxusPress documentation sites, author diagrams directly inside ```` ```specdraw ```` Markdown fences and run:

```bash
specdraw md docs/ --embed dioxuspress --write --strict
```

SpecDraw writes idempotent managed `![Title](./diagrams/slug.light.svg "Title")` blocks that DioxusPress automatically upgrades into interactive `ZoomableDiagram` widgets with Light/Dark theme switching. See [docs/markdown-and-dioxuspress.md](markdown-and-dioxuspress.md) for fence attributes and CI freshness gates (`--check`).

---

## 5. GitHub PR Visual Diff & `.diff.svg` Artifact Preview Workflow

`specdraw diff --git` compares `.specdraw.{yaml,json}` files **and** external architecture sources (`Dockerfile`/`docker-compose.yml`, Kubernetes manifests, OpenAPI, Protobuf, GraphQL, SQL DDL, Prisma, `Cargo.toml`) across a PR range, emitting a structured Markdown summary plus three-tone highlighted `.diff.svg` diagrams (green = added, amber = modified, red = removed).

Because GitHub PR comments cannot reference local runner file paths directly, pair `.github/actions/pr-diff` with `actions/upload-artifact` so reviewers get an instant sticky summary comment **plus** downloadable `.diff.svg` visual artifacts on every PR:

```yaml
name: Architecture Diff & Breaking Gate
on:
  pull_request:

permissions:
  contents: read
  pull-requests: write

jobs:
  arch-diff:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
        with:
          fetch-depth: 0

      - name: Run SpecDraw PR Architecture Diff
        id: arch
        uses: specdraw/specdraw/.github/actions/pr-diff@main
        with:
          theme: light
          render-svg-dir: specdraw-diff-svgs
          fail-on-breaking: "true"   # Blocks PR on removed tables/services/endpoints/RPCs

      - name: Upload Highlighted Diff SVGs
        if: always() && steps.arch.outputs.has-changes == 'true'
        uses: actions/upload-artifact@v4
        with:
          name: specdraw-pr-diff-svgs
          path: ${{ steps.arch.outputs.svg-dir }}/*.diff.svg
          retention-days: 14
```

### Reviewing Diffs Locally (Zero CI Wait)

- **CLI**:
  ```bash
  specdraw diff --git main...HEAD --markdown --render-svg-dir /tmp/specdraw-diff
  ```
- **VS Code / Cursor**: Open any diagram or supported schema file and run **`SpecDraw: Visual Diff with Git HEAD`** for live zero-backend WASM three-tone visual inspection.
- **Desktop Studio**: Click **`Diff → Compare with Git HEAD`** (or **`Compare with Disk`**) to pan, zoom, and jump directly to each added, modified, or breaking element.
