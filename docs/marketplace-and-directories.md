# GitHub Marketplace Actions, Official MCP Registry & Open-Source Directory Playbook (`v1.2.0`)

> Single source of truth for publishing SpecDraw's 3 standalone GitHub Marketplace Actions, registering the 9-tool stdio MCP server (`specdraw mcp`) in official & community MCP directories, and maintaining consistent metadata across Rust/Dioxus ecosystems.

---

## 1. Standalone GitHub Marketplace Actions

GitHub Marketplace enforces **one Action per public repository** with `action.yml` at the **repository root** and `description` strictly **`< 125` characters**.

To guarantee zero drift between our monorepo actions (`.github/actions/{pr-diff,md-check,setup-specdraw}/action.yml` + `scripts/install.{sh,ps1}`) and their standalone Marketplace repositories, run the deterministic generator:

```bash
node scripts/render-marketplace-actions.mjs --version 1.2.0 --out-dir /tmp/specdraw-marketplace-actions
```

This materializes three self-contained repositories (with rewritten local `scripts/install.{sh,ps1}`, `LICENSE`, `THIRD_PARTY_NOTICES.md`, Marketplace-ready `README.md`, and zero `.github/workflows/`):

| Standalone Repo | Marketplace Action Name | Branding | Primary Use Case | Recommended Categories |
| :--- | :--- | :--- | :--- | :--- |
| `specdraw/pr-diff-action` | `SpecDraw PR Architecture Diff` | `git-pull-request` / `orange` | Automatic PR sticky comments with three-tone pure-SVG diffs (K8s, Terraform, GitHub Actions, Prisma, OpenAPI, SQL, Protobuf, GraphQL, IR) + `specdraw.toml` compliance rule gates | **Code review** + **Continuous integration** |
| `specdraw/md-check-action` | `SpecDraw Markdown Check` | `check-circle` / `green` | Zero-drift CI freshness & 8-gate geometric quality checks for Markdown / DioxusPress ```` ```specdraw ```` diagram blocks | **Code quality** + **Publishing** |
| `specdraw/setup-specdraw` | `Setup SpecDraw CLI` | `layers` / `blue` | Install SHA-256 verified single-binary `specdraw` CLI on Linux/macOS/Windows via Cloudflare R2 + GitHub fallback | **Utilities** + **Continuous integration** |

### One-Time Bootstrap & Marketplace Listing

```bash
VERSION=1.2.0
OUT=/tmp/specdraw-marketplace-actions
node scripts/render-marketplace-actions.mjs --version "${VERSION}" --out-dir "${OUT}"

for REPO in pr-diff-action md-check-action setup-specdraw; do
  case "${REPO}" in
    pr-diff-action) DESC="Visual PR architecture diff (K8s, Terraform, Prisma, OpenAPI, SQL, IR) with sticky comments & rule gates." ;;
    md-check-action) DESC="Validate Markdown specdraw diagram blocks and verify dual-theme SVGs and managed embeds stay fresh." ;;
    setup-specdraw) DESC="Install prebuilt single-binary SpecDraw CLI (R2 mirror + GitHub fallback) with SHA-256 verification." ;;
  esac

  gh repo create "specdraw/${REPO}" --public --description "${DESC}" --homepage "https://specdraw.dev"

  (
    cd "${OUT}/${REPO}"
    git init -b main
    git add -A
    git commit -m "chore: initial standalone GitHub Marketplace Action release v${VERSION}"
    git remote add origin "git@github.com:specdraw/${REPO}.git"
    git push -u origin main
    git tag -a "v${VERSION}" -m "SpecDraw ${REPO} v${VERSION}"
    git tag -f "v1" -m "Floating v1 tag -> v${VERSION}"
    git push origin "v${VERSION}" "v1"
  )
done
```

Then publish each listing in GitHub UI (GitHub Marketplace requires accepting terms & checking the Marketplace box on the first release):
1. Open `https://github.com/specdraw/<repo>/releases/new` for each of the 3 repos.
2. Select tag `v1.2.0` → check **"Publish this Action to the GitHub Marketplace"** → choose the Primary & Secondary categories from the table above → **Publish release**.
3. *(Optional automatic future sync)* Create a fine-grained PAT with `Contents: Read and write` scoped strictly to `specdraw/{pr-diff-action,md-check-action,setup-specdraw}` and save it as `MARKETPLACE_ACTIONS_TOKEN` in `specdraw/specdraw` Actions Secrets — `.github/workflows/release.yml` (`sync-marketplace-actions`) will keep all 3 repos and their floating `v1` tag automatically updated on every future tag push.

---

## 2. Official MCP Registry & AI Agent Directories

> **Important upstream change**: [`modelcontextprotocol/servers`](https://github.com/modelcontextprotocol/servers) no longer accepts third-party/community server PRs in its README; all community servers must register via the **Official MCP Registry** (`registry.modelcontextprotocol.io`), which downstream directories (including **PulseMCP**) automatically ingest.

### 2.1 Official MCP Registry (`server.json` + `mcp-publisher`)

Repository-root [server.json](../server.json) strictly conforms to `https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json`:
- **Server Name**: `io.github.specdraw/specdraw`
- **Package**: Cargo (`crates.io` / `specdraw-cli`), `stdio` transport, positional `mcp` subcommand + optional `--font-dir`, `--icon-dir`, `--config` flags
- **Ownership Verification Token**: [crates/specdraw-cli/README.md](../crates/specdraw-cli/README.md) contains the required visible Markdown line `` - Official MCP Registry: `mcp-name: io.github.specdraw/specdraw` `` (because `crates.io` strips HTML comments).
  - **Note for `1.2.0` vs next crates.io publish**: Because `crates.io` validates the README rendered for the exact published crate version, if `specdraw-cli 1.2.0` was published before the visible `mcp-name:` line landed, publish the next patch (`1.2.1` or `1.3.0`) first so `crates.io` displays `mcp-name: io.github.specdraw/specdraw`, then run:

```bash
# Install official publisher CLI (https://github.com/modelcontextprotocol/registry)
brew install mcp-publisher   # or download release binary from modelcontextprotocol/registry

# Authenticate via GitHub OAuth (grants io.github.specdraw/* namespace)
mcp-publisher login github

# Validate & publish root server.json
mcp-publisher publish
```

### 2.2 Glama (`glama.json`)

Repository-root [glama.json](../glama.json) declares GitHub maintainer ownership for the `specdraw/specdraw` org repository.
1. Visit `https://glama.ai/mcp/servers` → **Submit Server** → enter `https://github.com/specdraw/specdraw`.
2. After indexing, click **Claim Ownership** — Glama verifies `glama.json` (`maintainers: ["yuxuetr"]`).
3. Suggested summary copy:
   - **Title**: `SpecDraw`
   - **Category**: Developer Tools / Architecture & Diagrams
   - **Transport**: `stdio` (`specdraw mcp`) · 9 tools (`specdraw_schema`, `specdraw_init`, `specdraw_import`, `specdraw_validate`, `specdraw_check_rules`, `specdraw_diff`, `specdraw_render`, `specdraw_convert`, `specdraw_format`)
   - **License**: MIT · Pure Rust single binary (zero Node.js / Chromium)

### 2.3 Smithery (`smithery.yaml`)

Repository-root [smithery.yaml](../smithery.yaml) defines the stdio launch contract (`specdraw mcp` with optional `fontDir`, `iconDir`, `configPath`).
1. Visit `https://smithery.ai` → **Publish / Add Server** → connect `https://github.com/specdraw/specdraw`.
2. Homepage: `https://specdraw.dev` · Command: `specdraw mcp` · License: MIT.

### 2.4 PulseMCP

PulseMCP ingests entries from the Official MCP Registry automatically; you can also expedite listing via `https://www.pulsemcp.com/servers` (**Submit a Server**):
- **URL**: `https://github.com/specdraw/specdraw`
- **Homepage**: `https://specdraw.dev`
- **Description**: Pure-Rust AI-native engineering diagram engine & 9-tool stdio MCP server (`specdraw mcp`): 9 diagram kinds, 11 deterministic code/IaC importers (K8s, Terraform, GHA, Prisma, SQL, OpenAPI, Protobuf, GraphQL, Compose, Cargo, Mermaid), 8 geometric lint gates, semantic Git diff, and pure SVG / 2× PNG / vector PDF / editable PPTX export.

### 2.5 `punkpeye/awesome-mcp-servers` (Community Directory PR)

Open a PR to `https://github.com/punkpeye/awesome-mcp-servers` under **Art & Culture** or **Developer Tools** (alphabetical order):

```markdown
- [specdraw/specdraw](https://github.com/specdraw/specdraw) 🦀 🏠 🍎 🪟 🐧 - Pure-Rust AI-native engineering diagram engine & 9-tool stdio MCP server (`specdraw mcp`) with 9 diagram kinds, 11 code/IaC importers, 8 deterministic geometric lint gates, semantic Git visual diff, architecture compliance rules, and pure SVG/PNG/PDF/editable PPTX export.
```

---

## 3. Open-Source Rust & Dioxus Showcase Directories

### 3.1 `DioxusLabs/awesome-dioxus` (`awesome.json` PR)

`DioxusLabs/awesome-dioxus` is data-driven via root `awesome.json` (`"type": "MadeWith"` entries use `"category": "App"`). Append the following object in PR to `https://github.com/DioxusLabs/awesome-dioxus`:

```json
{
  "name": "SpecDraw Studio",
  "description": "AI-native Pure-Rust declarative engineering diagram studio built with Dioxus 0.7 and dioxus-shadcn (9 diagram kinds, 11 code/IaC importers, 8px A* routing, 60fps JS viewport matrix, 0.0% idle CPU, notarized macOS .dmg).",
  "type": "MadeWith",
  "category": "App",
  "github": {
    "username": "specdraw",
    "repo": "specdraw"
  },
  "link": "https://specdraw.dev"
}
```

Also share a 1-paragraph showcase post + `assets/social/v1.0/06-blueprint-rust-engine.png` in the Dioxus Discord `#showcase` channel.

### 3.2 `rust-unofficial/awesome-rust` (Threshold-Gated PR)

`rust-unofficial/awesome-rust` enforces an explicit popularity threshold before accepting PRs: **`>= 50` GitHub stars OR `>= 2,000` crates.io downloads**.

Check readiness with this executable command before opening a PR:

```bash
STARS=$(gh api repos/specdraw/specdraw --jq '.stargazers_count')
DL=$(curl -fsSL -H 'User-Agent: specdraw-check' https://crates.io/api/v1/crates/specdraw-cli | python3 -c 'import json,sys; print(json.load(sys.stdin)["crate"]["downloads"])')
echo "stars=${STARS} downloads=${DL}"
test "${STARS}" -ge 50 -o "${DL}" -ge 2000 && echo "READY for awesome-rust PR" || echo "WAIT until stars >= 50 or downloads >= 2000"
```

Once the gate returns `READY`, open a PR to `https://github.com/rust-unofficial/awesome-rust` under **Applications → Graphics** (or **Development tools**, strictly alphabetical):

```markdown
* [specdraw/specdraw](https://github.com/specdraw/specdraw) [[specdraw-cli](https://crates.io/crates/specdraw-cli)] - AI-native declarative engineering diagram engine (9 kinds, 11 code/IaC importers, 8 geometric lint gates, semantic Git diff, CLI/MCP, WASM Playground & Dioxus 0.7 desktop studio) [![CI](https://github.com/specdraw/specdraw/actions/workflows/ci.yml/badge.svg)](https://github.com/specdraw/specdraw/actions/workflows/ci.yml)
```

---

## 4. GitHub Repository About & Topics Metadata Sync

Keep the main repository description & topics synchronized with `v1.2.0` (11 importers, 9 MCP tools, Typst & Obsidian plugins):

```bash
gh repo edit specdraw/specdraw \
  --description "AI-native declarative engineering diagram engine in pure Rust — 9 kinds, 11 importers, 33 icons, 5 themes, 9-tool MCP, semantic Git diff, rules gate, PPTX/PDF/PNG/SVG, WASM & Dioxus Desktop." \
  --homepage "https://specdraw.dev" \
  --add-topic terraform --add-topic github-actions --add-topic typst --add-topic obsidian
```
