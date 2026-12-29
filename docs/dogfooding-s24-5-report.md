# Stage 24.5 End-to-End Dogfooding Report & Stage 25 Priority Backlog

> **Reproducible Suite**: [benchmarks/dogfooding-s24-5/run-dogfood.mjs](../benchmarks/dogfooding-s24-5/run-dogfood.mjs) · **Stress Probes**: [benchmarks/dogfooding-s24-5/probes/](../benchmarks/dogfooding-s24-5/probes/)
>
> Executed against **`specdraw v0.13.0`** across real Git history (`specdraw/specdraw` `v0.10.0..v0.13.0`), a simulated multi-service repository (`docker-compose.yml` + `prisma/schema.prisma` + `openapi.yaml` + `.specdraw.yaml`), academic Markdown & DioxusPress pipelines (`specdraw md`), multi-format academic exports (`svg,png,pdf,pptx`), and 3 challenging layout/routing stress probes.

---

## 1. End-to-End Workflow Verification Matrix

| Workflow Tested | Command / Harness | Outcome | Key Empirical Evidence |
| :--- | :--- | :---: | :--- |
| **Real Repo Git History Diff** | `specdraw diff --git v0.10.0..v0.13.0 --markdown --render-svg-dir ...` | **PASS** | Detected all 5 changed arch sources (`Cargo.toml` ×3, `cloud-ai-stack.compose.yaml`, `saas-billing.prisma`), emitted clean PR Markdown & 3-tone `.diff.svg` files |
| **Multi-Service Breaking PR Gate** | `specdraw diff --git main...HEAD --fail-on-breaking` (Docker Compose + Prisma + OpenAPI) | **PASS (with Finding DF-01)** | Exited non-zero (`5` breaking changes across removed `redis-cache` service/edge & `ApiKey` Prisma model + 2 FKs) and wrote 3 `.diff.svg` overlays; surfaced OpenAPI endpoint-level breaking gap (`DF-01`) |
| **Academic Markdown `specdraw md`** | `specdraw md paper.md --write --strict` & `--check` (clean + drifted) | **PASS** | Generated dual-theme SVGs with `^{sup}`/`_{sub}` pure `<tspan>` equations; `--check` passed cleanly (`0`) and failed fast (`1`) on stale edits |
| **DioxusPress Native Embed** | `specdraw md dioxuspress.md --embed dioxuspress --write --strict` | **PASS** | Wrote idempotent `![...](./diagrams/*.light.svg "...")` managed blocks matching DioxusPress `ZoomableDiagram` auto-upgrade |
| **4-Format Academic Export** | `specdraw render 03-arch-academic-vlm.specdraw.yaml --formats svg,png,pdf,pptx --themes academic` | **PASS** | All 4 formats written cleanly (`41 KB` SVG, `567 KB` 2× PNG, `44 KB` vector PDF, `10.4 KB` editable DrawingML PPTX) |
| **Zero-Backend Site & WASM Diff** | Playwright Chromium against assembled `_site/` & `/playground/?mode=diff` | **PASS (2 bugs fixed in S24.3)** | Caught & fixed pre-existing `DIFF_DEMO` `icon: "gateway"` error and root `#v=1&` `hashchange` redirect gap (`1e5d736`) |

---

## 2. Stress Probe Measurements (`benchmarks/dogfooding-s24-5/probes/`)

| Probe Fixture | Scenario | Lint (`--strict`) | Nodes / Edges | Aspect Ratio | Crossings | Stage 25 Signal |
| :--- | :--- | :---: | :---: | :---: | :---: | :--- |
| [01-academic-multihead-skip.specdraw.yaml](../benchmarks/dogfooding-s24-5/probes/01-academic-multihead-skip.specdraw.yaml) | 1→6 fan-out + 6→1 fan-in + multi-rank residual skip `ln1 -> add1` without manual `corridor` | **0 err / 0 warn** | 9 / 14 | 1.93 | **4** | **DF-02**: Auto outer-corridor bias for multi-rank skip edges |
| [02-cjk-multi-subgraph-rollback.specdraw.yaml](../benchmarks/dogfooding-s24-5/probes/02-cjk-multi-subgraph-rollback.specdraw.yaml) | 3 CJK subgraphs + cross-subgraph rollback (`amend -> kyc`) + long Chinese edge labels | **0 err / 0 warn** | 9 / 11 | 0.57 | **0** | Clean baseline — zero crossings, zero label overlap |
| [03-k8s-mesh-control-plane.specdraw.yaml](../benchmarks/dogfooding-s24-5/probes/03-k8s-mesh-control-plane.specdraw.yaml) | 4-tier K8s + AI service mesh with cross-layer control-plane & telemetry corridors | **0 err / 0 warn** | 15 / 12 | 2.13 | **3** | **DF-03**: Adjacent-layer port-order minimization |

---

## 3. Quantified Stage 25 Backlog Inputs

Every finding below includes a minimal reproducible command and an executable acceptance criterion:

| ID | Priority | Target Task | Status | Empirical Defect / Friction | Stage 25 Resolution & Verified Result |
| :---: | :---: | :---: | :---: | :--- | :--- |
| **DF-01** | **P0** | `S25.2` | **FIXED** | Deleting an HTTP endpoint (`GET /v2/orders/{orderId}`) in `openapi.yaml` only mutated the tag node's subtitle under default `arch` import, so `specdraw diff --git --fail-on-breaking` marked `openapi.yaml` as `breaking: false`. | Added contract-level `extract_openapi_contracts` + `augment_source_diff` (`cdb3a50`). `run-dogfood.mjs` now locks `has_breaking === true` with `openapi.endpoint.GET /v2/orders/{orderId}`. |
| **DF-02** | **P0** | `S25.4` | **FIXED** | In `flowchart`, a long residual skip edge spanning `>= 2` ranks across a wide parallel subgraph (`ln1 -> add1` in `01-academic-multihead-skip.specdraw.yaml`) cut through the bus channel (`crossings: 4`) without manual `corridor`. | Added automatic outer-corridor inference (`infer_auto_skip_corridors` in `flowchart.rs`) + axis-selective corridor attraction (`routing.rs`). Reduced `crossings` **`4 -> 0`**; locked in `fixtures/stress/28-flow-academic-multihead-skip.specdraw.yaml` & `run-dogfood.mjs`. |
| **DF-03** | **P1** | `S25.4` | **FIXED** | In 4-tier `arch` diagrams (`03-k8s-mesh-control-plane.specdraw.yaml`), `envoy -> otel` (`corridor: "left"`) sliced through 3 interior edges (`crossings: 3`) because corridor attraction penalized approach steps and under-weighted perpendicular crossings. | Made `corridor_penalty` axis-selective and in-canvas bounded, and increased outer-corridor perpendicular crossing avoidance (`routing.rs`). Reduced `crossings` **`3 -> 0`** (beating `<= 1` target) with exact `1440×676` canvas; locked in `fixtures/stress/29-arch-k8s-mesh-control-plane.specdraw.yaml` & `run-dogfood.mjs`. |
| **DF-04** | **P2** | `S25.4` | **FIXED** | Needed publication-grade Typst/LaTeX font-embedding verification steps and GitHub PR `.diff.svg` artifact preview recipes. | Authored [docs/academic-export-guide.md](academic-export-guide.md) covering Typst `#image`, LaTeX/Overleaf vector PDF + `pdffonts` audit, DioxusPress `specdraw md`, and PR diff artifact uploads. |

---

## 4. Re-Running This Dogfooding Suite

```bash
node benchmarks/dogfooding-s24-5/run-dogfood.mjs
```
