#!/usr/bin/env node
// Deterministic generator for standalone GitHub Marketplace Action repositories:
//   - specdraw/pr-diff-action
//   - specdraw/md-check-action
//   - specdraw/setup-specdraw
//
// Reads the single source of truth in `.github/actions/*/action.yml` plus
// `scripts/install.{sh,ps1}`, rewrites relative script paths to bundle-local
// `scripts/install.{sh,ps1}`, and emits clean root-level Marketplace packages
// with tailored READMEs and MIT notices.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, "..");

const ACTIONS = [
  {
    id: "pr-diff",
    repo: "specdraw/pr-diff-action",
    dirName: "pr-diff-action",
    sourceRel: ".github/actions/pr-diff/action.yml",
    buildReadme: (version) => `# SpecDraw PR Architecture Diff (\`specdraw/pr-diff-action\`)

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![SpecDraw](https://img.shields.io/badge/SpecDraw-v${version}-ea580c.svg)](https://specdraw.dev)

Automatically run \`specdraw diff --git\` on Pull Requests, render three-tone (\`+ NEW\` / \`~ MOD\` / \`- Removed\`) pure-SVG architecture diff diagrams, enforce declarative \`specdraw.toml\` topology compliance rules, and idempotently update a single sticky PR comment.

Works across **\`.specdraw.{yaml,json}\` IR** and **11 deterministic code / schema / infrastructure sources**:
Kubernetes manifests, Terraform / OpenTofu (\`.tf\`), GitHub Actions workflows, Prisma schemas, SQL DDL, OpenAPI 3.x, Docker Compose, Protobuf, GraphQL SDL, Cargo manifests, and Mermaid.

## Quick Start

\`\`\`yaml
name: Architecture PR Diff

on:
  pull_request:

permissions:
  contents: read
  pull-requests: write

jobs:
  arch-diff:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6
        with:
          fetch-depth: 0

      - name: SpecDraw PR Architecture Diff & Rules Gate
        id: arch_diff
        uses: specdraw/pr-diff-action@v1
        with:
          theme: light
          comment-pr: "true"
          fail-on-breaking: "true"
          check-rules: "true"
          fail-on-rule-violations: "true"

      - name: Upload three-tone diff SVGs
        if: steps.arch_diff.outputs.has-changes == 'true'
        uses: actions/upload-artifact@v7
        with:
          name: specdraw-diff-svgs
          path: \${{ steps.arch_diff.outputs.svg-dir }}
\`\`\`

## Key Inputs

| Input | Default | Description |
| :--- | :--- | :--- |
| \`range\` | PR \`base...head\` | Explicit Git revision range |
| \`paths\` | \`""\` | Optional space/newline-separated path filters |
| \`theme\` | \`light\` | \`light\`, \`dark\`, \`blueprint\`, \`academic\`, or \`sketch\` |
| \`render-svg-dir\` | \`specdraw-diff-svgs\` | Output directory for highlighted diff SVGs |
| \`comment-pr\` | \`"true"\` | Post/update a single sticky PR comment (silently skipped when zero changes) |
| \`fail-on-breaking\` | \`"false"\` | Fail CI on breaking changes (deleted tables, RPCs, endpoints, K8s ports, stateful Terraform resources, public \`0.0.0.0/0\` rules, dropped CI gates) |
| \`check-rules\` | \`"false"\` | Evaluate declarative \`specdraw.toml\` topology rules (\`forbid_edge\`, \`forbid_cycles\`, \`require_group\`, \`max_fan_out\`, \`max_fan_in\`) |
| \`fail-on-rule-violations\` | \`"false"\` | Fail CI when \`specdraw.toml\` rules report violations |
| \`version\` | \`latest\` | SpecDraw CLI release tag (e.g. \`v${version}\` or \`latest\`) |
| \`verify-checksum\` | \`"true"\` | Verify SHA-256 against release \`SHA256SUMS.txt\` |

## Outputs

- \`has-changes\` (\`"true"\` / \`"false"\`)
- \`has-breaking\` (\`"true"\` / \`"false"\`)
- \`has-rule-violations\` (\`"true"\` / \`"false"\`)
- \`report-json-path\`, \`report-md-path\`, \`svg-dir\`

## Links

- Homepage & Zero-Backend WASM Playground: [specdraw.dev](https://specdraw.dev)
- Monorepo & Full Documentation: [github.com/specdraw/specdraw](https://github.com/specdraw/specdraw)
- License: [MIT](LICENSE)
`,
  },
  {
    id: "md-check",
    repo: "specdraw/md-check-action",
    dirName: "md-check-action",
    sourceRel: ".github/actions/md-check/action.yml",
    buildReadme: (version) => `# SpecDraw Markdown Check (\`specdraw/md-check-action\`)

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![SpecDraw](https://img.shields.io/badge/SpecDraw-v${version}-ea580c.svg)](https://specdraw.dev)

CI freshness and 8-gate geometric quality guard for \`\`\`specdraw\`\`\` fenced diagram blocks inside Markdown, README, mdBook, and DioxusPress documentation.

Runs \`specdraw md --check --strict\` across Linux, macOS, and Windows runners with zero Node.js or Chromium dependencies.

## Quick Start

\`\`\`yaml
name: Docs Diagrams Check

on:
  pull_request:
    paths:
      - "README*.md"
      - "docs/**/*.md"

jobs:
  md-check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6

      - name: Verify Markdown specdraw blocks & dual-theme SVGs
        uses: specdraw/md-check-action@v1
        with:
          paths: "README.md docs/"
          strict: "true"
          themes: both
          embed: picture
\`\`\`

## Key Inputs

| Input | Default | Description |
| :--- | :--- | :--- |
| \`paths\` | \`"."\` | Space- or newline-separated Markdown files or directories |
| \`strict\` | \`"true"\` | Fail on geometric lint warnings in addition to errors |
| \`themes\` | \`both\` | \`both\`, \`doc\`, \`light\`, \`dark\`, \`blueprint\`, \`academic\`, \`sketch\`, or \`all\` |
| \`embed\` | \`picture\` | Managed embed format: \`picture\` or \`dioxuspress\` |
| \`out-dir\` | \`""\` | Optional SVG output directory override |
| \`version\` | \`latest\` | SpecDraw CLI release tag (e.g. \`v${version}\` or \`latest\`) |
| \`skip-setup\` | \`"false"\` | Reuse an existing \`specdraw\` binary on \`PATH\` |
| \`verify-checksum\` | \`"true"\` | Verify SHA-256 against release \`SHA256SUMS.txt\` |

## Outputs

- \`report-path\` — Path to the structured JSON report emitted by \`specdraw md --check\`

## Links

- Homepage & Zero-Backend WASM Playground: [specdraw.dev](https://specdraw.dev)
- Monorepo & Markdown Pipeline Docs: [github.com/specdraw/specdraw](https://github.com/specdraw/specdraw)
- License: [MIT](LICENSE)
`,
  },
  {
    id: "setup-specdraw",
    repo: "specdraw/setup-specdraw",
    dirName: "setup-specdraw",
    sourceRel: ".github/actions/setup-specdraw/action.yml",
    buildReadme: (version) => `# Setup SpecDraw CLI (\`specdraw/setup-specdraw\`)

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![SpecDraw](https://img.shields.io/badge/SpecDraw-v${version}-ea580c.svg)](https://specdraw.dev)

Install the prebuilt single-binary **SpecDraw CLI** (pure Rust, ~15 MB, zero Node.js/Chromium dependencies, bundled SIL OFL Latin/CJK fonts) on Linux (\`x86_64\` / \`arm64\`), macOS (\`arm64\` / \`x86_64\`), and Windows (\`x86_64\`) runners with SHA-256 checksum verification via \`dl.specdraw.dev\` (automatic GitHub Releases fallback).

## Quick Start

\`\`\`yaml
name: Validate & Render Diagrams

on:
  pull_request:

jobs:
  diagrams:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6

      - name: Install SpecDraw CLI
        uses: specdraw/setup-specdraw@v1
        with:
          version: v${version}

      - name: Strict IR & Architecture Rules Check
        run: |
          specdraw validate diagrams/*.specdraw.yaml --strict
          specdraw check-rules diagrams/*.specdraw.yaml
\`\`\`

## Inputs

| Input | Default | Description |
| :--- | :--- | :--- |
| \`version\` | \`latest\` | Release tag to install (e.g. \`v${version}\`, \`${version}\`, or \`latest\`) |
| \`install-dir\` | \`""\` | Optional target install directory (defaults to \`RUNNER_TEMP/specdraw-bin\`) |
| \`verify-checksum\` | \`"true"\` | Verify SHA-256 against release \`SHA256SUMS.txt\` |
| \`repo\` | \`specdraw/specdraw\` | GitHub repository providing SpecDraw release archives |

## Outputs

- \`bin-path\` — Absolute path to the installed \`specdraw\` binary
- \`version\` — Reported \`specdraw --version\` string

## Links

- Homepage & Zero-Backend WASM Playground: [specdraw.dev](https://specdraw.dev)
- Monorepo & Full CLI Reference: [github.com/specdraw/specdraw](https://github.com/specdraw/specdraw)
- License: [MIT](LICENSE)
`,
  },
];

function readWorkspaceVersion() {
  const cargoToml = fs.readFileSync(path.join(ROOT, "Cargo.toml"), "utf8");
  const match = cargoToml.match(/^\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"/m);
  if (!match) {
    throw new Error("Failed to read [workspace.package].version from Cargo.toml");
  }
  return match[1];
}

function parseArgs(argv) {
  let outDir = "";
  let version = "";
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--out-dir") {
      outDir = (argv[++i] || "").trim();
    } else if (arg === "--version") {
      version = (argv[++i] || "").replace(/^v/, "").trim();
    } else if (arg === "-h" || arg === "--help") {
      console.log(
        "Usage: node scripts/render-marketplace-actions.mjs --out-dir <DIR> [--version <SEMVER>]",
      );
      process.exit(0);
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  if (!outDir) {
    throw new Error("--out-dir <DIR> is required");
  }
  if (!version) {
    version = readWorkspaceVersion();
  }
  if (!/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(version)) {
    throw new Error(`Invalid --version '${version}'; expected semver like 1.2.0`);
  }
  return { outDir: path.resolve(ROOT, outDir), version };
}

function rewriteActionManifest(raw, sourceRel) {
  const unixNeedle = '"${ACTION_PATH}/../../../scripts/install.sh"';
  const unixReplacement = '"${ACTION_PATH}/scripts/install.sh"';
  const winNeedle = "Join-Path $env:ACTION_PATH '..\\..\\..\\scripts\\install.ps1'";
  const winReplacement = "Join-Path $env:ACTION_PATH 'scripts\\install.ps1'";

  if (!raw.includes(unixNeedle)) {
    throw new Error(`${sourceRel} missing expected Unix installer path '${unixNeedle}'`);
  }
  if (!raw.includes(winNeedle)) {
    throw new Error(`${sourceRel} missing expected Windows installer path '${winNeedle}'`);
  }

  const rewritten = raw
    .replaceAll(unixNeedle, unixReplacement)
    .replaceAll(winNeedle, winReplacement);

  if (rewritten.includes("../../../scripts") || rewritten.includes("..\\..\\..\\scripts")) {
    throw new Error(`${sourceRel} still contains monorepo-relative script references after rewrite`);
  }

  const descMatch = rewritten.match(/^description:\s*(.+)$/m);
  if (!descMatch) {
    throw new Error(`${sourceRel} missing top-level description`);
  }
  const descLen = descMatch[1].trim().replace(/^['"]|['"]$/g, "").length;
  if (descLen >= 125) {
    throw new Error(
      `${sourceRel} description is ${descLen} chars; GitHub Marketplace requires < 125 chars`,
    );
  }
  return rewritten;
}

function main() {
  const { outDir, version } = parseArgs(process.argv.slice(2));
  const installShPath = path.join(ROOT, "scripts", "install.sh");
  const installPs1Path = path.join(ROOT, "scripts", "install.ps1");
  const licensePath = path.join(ROOT, "LICENSE");
  const noticesPath = path.join(ROOT, "THIRD_PARTY_NOTICES.md");

  fs.mkdirSync(outDir, { recursive: true });

  for (const action of ACTIONS) {
    const targetDir = path.join(outDir, action.dirName);
    fs.rmSync(targetDir, { recursive: true, force: true });
    fs.mkdirSync(path.join(targetDir, "scripts"), { recursive: true });

    const sourceManifest = fs.readFileSync(path.join(ROOT, action.sourceRel), "utf8");
    const standaloneManifest = rewriteActionManifest(sourceManifest, action.sourceRel);

    fs.writeFileSync(path.join(targetDir, "action.yml"), standaloneManifest, "utf8");
    fs.copyFileSync(installShPath, path.join(targetDir, "scripts", "install.sh"));
    fs.chmodSync(path.join(targetDir, "scripts", "install.sh"), 0o755);
    fs.copyFileSync(installPs1Path, path.join(targetDir, "scripts", "install.ps1"));
    fs.copyFileSync(licensePath, path.join(targetDir, "LICENSE"));
    fs.copyFileSync(noticesPath, path.join(targetDir, "THIRD_PARTY_NOTICES.md"));
    fs.writeFileSync(path.join(targetDir, "README.md"), action.buildReadme(version), "utf8");

    console.log(`Rendered standalone Marketplace Action (${action.repo}): ${targetDir}`);
  }
}

try {
  main();
} catch (err) {
  console.error(`error: ${err.message}`);
  process.exit(1);
}
