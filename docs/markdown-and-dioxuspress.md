# Markdown Fenced-Block Pipeline (`specdraw md`) & Docs Site Integration

`specdraw md` lets engineering teams author declarative SpecDraw IR directly inside Markdown documents (```` ```specdraw ```` fences) and automatically keep dual-theme `.light.svg` / `.dark.svg` diagrams validated and synchronized in Git and CI — with zero Node.js, Puppeteer, or Chromium dependencies.

---

## 1. Authoring ```` ```specdraw ```` Fenced Blocks

Embed any IR v0.1 diagram (YAML or JSON) inside a ```` ```specdraw ```` fence. Optional fence metadata attributes control output naming, theme set, output directory, and embed style:

````markdown
```specdraw slug="order-flow" theme="both"
version: "0.1"
meta:
  slug: "order-flow"
  title: "Order Service Flow"
  subtitle: "Ingress -> Validation -> Payment -> Fulfillment"
diagram:
  kind: "flowchart"
  nodes:
    - { id: "start", label: "Receive Order", shape: "start" }
    - { id: "pay", label: "Authorize Payment" }
    - { id: "done", label: "Confirm", shape: "end" }
  edges:
    - { from: "start", to: "pay", label: "HTTPS", kind: "main" }
    - { from: "pay", to: "done", label: "OK", kind: "main" }
```
````

### Supported Fence Attributes

| Attribute | Example | Meaning |
| :--- | :--- | :--- |
| `slug` | `slug="order-flow"` | Output SVG filename stem (`order-flow.light.svg` / `order-flow.dark.svg`). Defaults to `meta.slug` (when not `"diagram"`), else `<md-stem>-diagram-<N>`. |
| `theme` | `theme="both"` / `theme="blueprint"` | Overrides `--themes` for this single block (`both`, `doc`, `light`, `dark`, `blueprint`, `academic`, `sketch`, `all`). |
| `out_dir` | `out_dir="./assets"` | Per-block SVG output directory relative to the Markdown file (defaults to CLI `--out-dir` or `./diagrams`). |
| `embed` | `embed="dioxuspress"` | Per-block managed embed format (`picture` or `dioxuspress` / `markdown`). |
| `skip` / `ignore` | ` ```specdraw skip ` | Marks an illustrative documentation snippet that `specdraw md` should not render. |

> Nested ```` ```specdraw ```` examples inside a longer outer fence (e.g. ````` ````markdown `````) are automatically ignored per CommonMark fencing rules.

---

## 2. Incremental Rendering & Managed Embeds (`--write`)

`specdraw md` reuses a single `Engine::bundled()` instance across every scanned file and embeds a deterministic content hash (`<!-- specdraw-md-hash:... -->`) in each generated SVG. Unchanged blocks are skipped in milliseconds without touching file mtimes.

### GitHub Markdown / README (Default `<picture>`)

```bash
specdraw md README.md docs/ --write --strict
```

Immediately below each ```` ```specdraw ```` fence, SpecDraw writes or refreshes an idempotent managed block:

```html
<!-- specdraw:begin slug="order-flow" hash="9f3a..." -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./diagrams/order-flow.dark.svg">
  <img src="./diagrams/order-flow.light.svg" alt="..." title="...">
</picture>
<!-- specdraw:end -->
```

---

## 3. DioxusPress Integration (`--embed dioxuspress`)

[DioxusPress](https://dioxuspress.dev) natively upgrades Markdown images ending in `.light.svg` into interactive `ZoomableDiagram` components that automatically switch to the sibling `.dark.svg` in dark mode and render the Markdown image title as `<figcaption>`:

```bash
specdraw md docs/ --write --embed dioxuspress --strict
```

SpecDraw writes DioxusPress-native Markdown right inside the managed comment span:

```markdown
<!-- specdraw:begin slug="order-flow" hash="9f3a..." -->
![Order Service Flow](./diagrams/order-flow.light.svg "Order Service Flow")
<!-- specdraw:end -->
```

To place SVGs alongside each volume's `index.md` (matching DioxusPress volume conventions):

```bash
specdraw md docs/my-volume/index.md --out-dir docs/my-volume --embed dioxuspress --write --strict
```

---

## 4. mdBook / Static Site Generators

Add `specdraw md` before `mdbook build` (or run it in a pre-commit hook):

```bash
specdraw md src/ --write --strict && mdbook build
```

For standard HTML/GFM renderers (mdBook, VitePress, Docusaurus, GitHub), the default `--embed picture` switches seamlessly between light and dark SVGs via `prefers-color-scheme: dark`.

---

## 5. CI Freshness & Quality Gate (`--check`)

Run `specdraw md --check` in CI to reject any PR where a ```` ```specdraw ```` block fails strict IR / semantic / 8-gate geometric validation **or** where its rendered `.light.svg` / `.dark.svg` / managed embed block is stale:

```yaml
name: Docs Diagrams Check
on: [pull_request]
jobs:
  specdraw-md:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6
      - uses: specdraw/specdraw/.github/actions/md-check@main
        with:
          paths: "README.md docs/"
          # embed: dioxuspress   # optional for DioxusPress sites
```

`--check` never modifies files on disk; on failure it exits non-zero and prints a structured JSON report showing exact Markdown line numbers (`line`), `slug`, `stale_files`, or full `ValidationReport` diagnostics.

---

## 6. Cross-Product Ecosystem Workflows

For full end-to-end verified recipes combining **SpecDraw** with **CodeCard** (dual-engine `.pptx` injection & split-screen explainer videos), **DataOmni** (read-only database DDL → zero-crossing ER & PR diff), and **DioxusPress** volume publishing, see [docs/ecosystem-integrations.md](ecosystem-integrations.md).
