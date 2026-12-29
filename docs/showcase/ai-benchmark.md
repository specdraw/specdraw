# AI Agent Diagram Quality Benchmark: Mermaid (`mmdc`) vs `SpecDraw`

> **Reproducible Harness**: [benchmarks/ai-diagram-eval/](../../benchmarks/ai-diagram-eval/) · **Raw Empirical JSON**: [results.json](../../benchmarks/ai-diagram-eval/results.json)
>
> Measured live on `darwin-arm64` (Node `v24.24.0`) comparing **`specdraw v0.13.0`** (single ~15 MB Rust binary, zero external runtime) against **`@mermaid-js/mermaid-cli` (`mmdc 12.2.0`)** (Node.js + Puppeteer + Headless Chromium) across **15 matched engineering & academic prompts**.

---

## 1. Methodology & Fairness Rules

To ensure every metric below is objective, verifiable, and free of synthetic bias:

1. **Idiomatic Valid Inputs on Both Sides**: Every case in [benchmarks/ai-diagram-eval/cases/](../../benchmarks/ai-diagram-eval/cases/) consists of a hand-verified, idiomatic Mermaid diagram (`<id>.mmd`) paired with an equivalent semantic SpecDraw IR document (`<id>.specdraw.yaml`) using **zero hand-computed coordinates** (`overrides` omitted).
2. **100% Syntax Validity on Both Engines**: Both Mermaid (`15/15`) and SpecDraw (`15/15`) compile every prompt cleanly — we compare **geometric readability, cross-platform SVG portability, deterministic AI self-checking signals, output size, and end-to-end compile latency**, not broken inputs.
3. **One-Command Reproduction**:

```bash
# Full side-by-side benchmark (requires specdraw + mmdc on PATH)
node benchmarks/ai-diagram-eval/run-eval.mjs --json-out benchmarks/ai-diagram-eval/results.json

# Fast SpecDraw-only strict lint & pure-SVG verification (used in CI)
node benchmarks/ai-diagram-eval/eval_test.mjs
```

---

## 2. Aggregate Empirical Results (15 Engineering & Academic Prompts)

| Benchmark Metric | Mermaid (`mmdc 12.2.0`) | `SpecDraw` (`v0.13.0`) | Empirical Advantage |
| :--- | :---: | :---: | :--- |
| **Syntax-Valid Compilations** | **15 / 15** (100%) | **15 / 15** (100%) | Identical valid baseline |
| **8-Gate Geometric & AI Semantic Lint** | **0 / 15** *(no lint gates)* | **15 / 15** *(0 errors / 0 warn)* | Deterministic Agent self-healing signal |
| **Portable Pure SVG (`0 <foreignObject>`)** | **5 / 15** (33.3% · **396 `<foreignObject>`** total) | **15 / 15** (100% · **0 `<foreignObject>`**) | Guaranteed `resvg` / `svg2pdf` / Keynote / OS parity |
| **Readable Aspect Ratio (`0.45..=2.60`)** | **8 / 15** (53.3% · range `0.30`–`5.27`) | **15 / 15** (100% · range `0.57`–`2.44`) | Zero ultra-tall noodles or ultra-wide ribbons |
| **Median End-to-End SVG Latency** | **722.5 ms** | **33.9 ms** | **21.3× faster** (incl. process spawn) |
| **Median End-to-End 2× PNG Latency** | **782.2 ms** | **112.3 ms** | **7.0× faster** (zero Chromium) |
| **Median SVG Output Size** | **233.8 KB** | **40.6 KB** | **5.8× smaller** vector artifacts |
| **Mermaid → SpecDraw Auto-Import** | — | **15 / 15** (100% 0-error import) | 1-command migration of existing `.mmd` |

---

## 3. Full 15-Case Empirical Breakdown

| # | Case ID | Kind | SpecDraw Lint | SpecDraw Crossings | SpecDraw SVG / 2× PNG | Mermaid SVG / 2× PNG | SpecDraw AR (`W/H`) | Mermaid AR (`W/H`) | SpecDraw Size (`FO`) | Mermaid Size (`FO`) |
| :---: | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| 1 | `01-arch-cloud-ai` | `arch` | 0 err / 0 warn | 0 | 34.8 / 74.7 ms | 722.2 / 812.3 ms | **2.28** | 0.53 | 52 KB (`0`) | 219 KB (`25`) |
| 2 | `02-arch-cjk-microservices` | `arch` | 0 err / 0 warn | 1 | 32.4 / 96.0 ms | 782.5 / 902.0 ms | **1.60** | `0.35` ⚠ | 72 KB (`0`) | 234 KB (`38`) |
| 3 | `03-arch-academic-vlm` | `arch` | 0 err / 0 warn | 1 | 33.6 / 86.8 ms | 729.9 / 798.3 ms | **1.86** | `0.37` ⚠ | 41 KB (`0`) | 209 KB (`22`) |
| 4 | `04-c4-ecommerce-containers` | `c4` | 0 err / 0 warn | 0 | 32.4 / 126.2 ms | 538.9 / 604.6 ms | **0.85** | 0.61 | 33 KB (`0`) | 387 KB (`0`) |
| 5 | `05-c4-banking-boundary` | `c4` | 0 err / 0 warn | 0 | 33.9 / 112.3 ms | 487.5 / 548.7 ms | **0.93** | 0.72 | 28 KB (`0`) | 385 KB (`0`) |
| 6 | `06-flow-order-retry-saga` | `flowchart` | 0 err / 0 warn | 2 | 44.4 / 106.8 ms | 764.3 / 833.9 ms | **0.75** | `0.36` ⚠ | 41 KB (`0`) | 301 KB (`23`) |
| 7 | `07-flow-ci-cd-canary` | `flowchart` | 0 err / 0 warn | 3 | 40.3 / 117.1 ms | 731.9 / 776.5 ms | **2.44** | `5.27` ⚠ | 51 KB (`0`) | 301 KB (`22`) |
| 8 | `08-flow-academic-ssl` | `flowchart` | 0 err / 0 warn | 0 | 36.8 / 91.2 ms | 722.5 / 782.2 ms | **0.64** | `0.30` ⚠ | 36 KB (`0`) | 291 KB (`18`) |
| 9 | `09-seq-oauth2-pkce` | `sequence` | 0 err / 0 warn | 0 | 33.5 / 89.5 ms | 535.4 / 595.7 ms | **0.99** | 1.13 | 41 KB (`0`) | 201 KB (`0`) |
| 10 | `10-seq-cjk-payment-clearing` | `sequence` | 0 err / 0 warn | 0 | 32.4 / 128.6 ms | 540.7 / 621.6 ms | **1.12** | 1.37 | 57 KB (`0`) | 208 KB (`0`) |
| 11 | `11-er-saas-billing` | `er` | 0 err / 0 warn | 0 | 32.5 / 113.0 ms | 729.5 / 784.5 ms | **0.57** | 0.47 | 37 KB (`0`) | 251 KB (`93`) |
| 12 | `12-er-analytics-star` | `er` | 0 err / 0 warn | 0 | 34.3 / 116.2 ms | 709.2 / 762.6 ms | **1.44** | 1.41 | 37 KB (`0`) | 254 KB (`91`) |
| 13 | `13-class-ddd-order` | `class` | 0 err / 0 warn | 0 | 33.1 / 126.2 ms | 791.7 / 899.8 ms | **1.32** | `0.38` ⚠ | 34 KB (`0`) | 210 KB (`46`) |
| 14 | `14-state-order-lifecycle` | `state` | 0 err / 0 warn | 0 | 34.0 / 80.3 ms | 759.4 / 815.7 ms | **0.76** | 0.65 | 32 KB (`0`) | 213 KB (`18`) |
| 15 | `15-gantt-platform-migration` | `gantt` | 0 err / 0 warn | 1 | 34.6 / 338.4 ms | 461.1 / 514.6 ms | **1.73** | `3.21` ⚠ | 45 KB (`0`) | 13 KB (`0`) |

> `FO` = count of `<foreignObject>` HTML islands embedded inside the SVG. `AR` = canvas aspect ratio (`width / height`); values outside `0.45..=2.60` (marked `⚠`) degrade readability in slides, papers, and documentation pages.

---

## 4. Academic Paper Diagrams with Native `^{sup}` / `_{sub}` Pure-SVG Typography

Unlike Mermaid flowcharts (which emit plain ASCII `X_img` / `Q K^T` inside HTML `<foreignObject>`), SpecDraw shapes inline superscripts and subscripts natively with `cosmic-text` into pure `<tspan>` SVG baselines (and native DrawingML scripts in `.pptx`), keeping academic model diagrams publication-ready with zero `<foreignObject>`:

| Multimodal VLM Transformer (`03-arch-academic-vlm`) | Self-Supervised I-JEPA Pipeline (`08-flow-academic-ssl`) |
| :---: | :---: |
| ![Academic VLM Transformer](svg/academic-vlm-transformer.academic.svg) | ![Academic I-JEPA Pipeline](svg/academic-jepa-ssl.academic.svg) |

---

## 5. Key Engineering Takeaways & Honest Trade-Offs

- **Why `<foreignObject>` matters in real pipelines**: 10 of 15 Mermaid SVGs embed **396 `<foreignObject>` HTML fragments** (93 in a single 5-table ER diagram). Any non-browser SVG pipeline (`resvg`, `svg2pdf`, LaTeX/Typst, Keynote, Inkscape) either drops `<foreignObject>` text entirely or clips CJK labels when host fonts differ. SpecDraw emits **0 `<foreignObject>` across all 15 diagrams**.
- **Why aspect-ratio & lint gates matter for AI Agents**: 7 of 15 valid Mermaid graphs collapsed into unreadable proportions (e.g., `2456×466` `AR=5.27` on `07-flow-ci-cd-canary` or `849×2449` `AR=0.35` on `02-arch-cjk-microservices`) with exit code `0` and zero warnings. SpecDraw's 8 geometric gates flag aspect ratio, overlap, text clipping, and crossing issues deterministically so Agents self-heal before returning a figure.
- **When Mermaid is still a pragmatic choice**: If you only need a quick 4-node scratch flowchart rendered natively by GitHub's Markdown viewer without committing SVGs or installing any CLI, Mermaid works out of the box. When you need **publication-grade layouts, cross-OS PDF/PNG/editable PPTX parity, AI Agent self-healing, Git-native visual diffs, or human desktop refinement without losing semantic code**, SpecDraw delivers a step-change improvement — and imports all 15 benchmark `.mmd` files cleanly with `specdraw import`.
