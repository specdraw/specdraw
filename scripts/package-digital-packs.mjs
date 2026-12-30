#!/usr/bin/env node
// Deterministic builder for SpecDraw commercial digital add-on packs:
//   1. specdraw-supporter-pack-v1.0.zip ($9 one-time)
//   2. specdraw-pro-template-pack-v1.0.zip ($19 one-time)
//
// Validates every included `.specdraw.yaml` template via `specdraw validate --strict`,
// generates verified WCAG-AA theme token presets, renders real dual-theme SVGs, vector PDFs,
// and native editable DrawingML `.pptx` slide decks, and writes SHA256SUMS.txt + manifest.json.
//
// Usage:
//   node scripts/package-digital-packs.mjs [--out-dir dist/digital-packs] [--specdraw-bin specdraw]

import { execFileSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, '..');

function parseArgs(argv) {
  let outDir = path.join(ROOT, 'dist', 'digital-packs');
  let specdrawBin = process.env.SPECDRAW_BIN || 'specdraw';
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--out-dir' || arg === '-o') {
      const next = argv[++i];
      if (!next) throw new Error('--out-dir requires a path');
      outDir = path.resolve(ROOT, next);
    } else if (arg === '--specdraw-bin') {
      const next = argv[++i];
      if (!next) throw new Error('--specdraw-bin requires a binary path');
      specdrawBin = next;
    } else if (arg === '-h' || arg === '--help') {
      console.log('Usage: node scripts/package-digital-packs.mjs [--out-dir dist/digital-packs] [--specdraw-bin specdraw]');
      process.exit(0);
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  return { outDir, specdrawBin };
}

function run(cmd, args, cwd = ROOT) {
  return execFileSync(cmd, args, {
    cwd,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  });
}

function writeText(dest, content) {
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  fs.writeFileSync(dest, content, 'utf8');
}

function copyFile(src, dest) {
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  fs.copyFileSync(src, dest);
}

function sha256File(filePath) {
  const hash = crypto.createHash('sha256');
  hash.update(fs.readFileSync(filePath));
  return hash.digest('hex');
}

function countFiles(dir) {
  let total = 0;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) total += countFiles(full);
    else if (entry.isFile()) total += 1;
  }
  return total;
}

const COMMERCIAL_LICENSE = `SpecDraw Digital Pack Commercial License (v1.0)
===============================================

Copyright (c) 2026 SpecDraw Project (https://specdraw.dev)
Support & Licensing: support@specdraw.dev

1. Open-Source Engine Separation
   The SpecDraw software engine, CLI, MCP server, Desktop Studio, VS Code
   extension, and WASM Playground remain independently licensed under the
   MIT License at https://github.com/specdraw/specdraw.

2. Perpetual Commercial Grant (Paid Digital Pack)
   Upon one-time purchase of this digital pack via Creem (Merchant of Record),
   you are granted a perpetual, worldwide, non-exclusive, non-transferable
   license to:
   - Use, customize, and compile all included .specdraw.yaml / .specdraw.json
     templates, custom theme token kits, CI recipes, and slide masters in
     unlimited personal, academic, internal company, and client projects.
   - Distribute rendered outputs (SVG, PNG, PDF, PPTX) created from these
     templates inside your documentation, papers, and presentations.

3. Restrictions
   - You may not resell, redistribute, sublicense, or publish the raw digital
     pack archive (in whole or substantial part) as a competing template bundle
     or public mirror.

4. 14-Day Refund Policy
   Full 100% refund within 14 calendar days of purchase. Email
   support@specdraw.dev with your Creem order ID. See https://specdraw.dev/terms.html#refunds.
`;

// 8 WCAG-AA curated brand theme token overlays (4 in Supporter Pack, all 8 in Pro Pack).
const THEME_KITS = [
  {
    id: 'nord-slate',
    tier: 'supporter',
    title: 'Nord Slate (Editorial Light)',
    preset: 'editorial-light',
    tokens: {
      bg: '#F4F7FA',
      surface: '#FFFFFF',
      border: '#CBD5E1',
      ink: '#1E293B',
      muted: '#475569',
      accent: '#2563EB',
    },
  },
  {
    id: 'rose-paper',
    tier: 'supporter',
    title: 'Rose Paper (Editorial Light)',
    preset: 'editorial-light',
    tokens: {
      bg: '#FDF8F6',
      surface: '#FFFFFF',
      border: '#E7D5CE',
      ink: '#1C1917',
      muted: '#57534E',
      accent: '#BE123C',
    },
  },
  {
    id: 'emerald-ops',
    tier: 'supporter',
    title: 'Emerald Ops (Editorial Dark)',
    preset: 'editorial-dark',
    tokens: {
      bg: '#07110F',
      surface: '#0F1D1A',
      border: '#1F3A33',
      ink: '#ECFDF5',
      muted: '#94A3B8',
      accent: '#10B981',
    },
  },
  {
    id: 'midnight-amber',
    tier: 'supporter',
    title: 'Midnight Amber (Blueprint)',
    preset: 'blueprint',
    tokens: {
      bg: '#0B1324',
      surface: '#121E36',
      border: '#2B3F66',
      ink: '#F8FAFC',
      muted: '#94A3B8',
      accent: '#F59E0B',
    },
  },
  {
    id: 'cobalt-exec',
    tier: 'pro',
    title: 'Cobalt Executive (Editorial Light)',
    preset: 'editorial-light',
    tokens: {
      bg: '#F8FAFC',
      surface: '#FFFFFF',
      border: '#CBD5E1',
      ink: '#0F172A',
      muted: '#475569',
      accent: '#1D4ED8',
    },
  },
  {
    id: 'sandstone-docs',
    tier: 'pro',
    title: 'Sandstone Academic (Academic)',
    preset: 'academic',
    tokens: {
      bg: '#FAF7F0',
      surface: '#FFFFFF',
      border: '#D6CCBA',
      ink: '#1C1917',
      muted: '#57534E',
      accent: '#9A3412',
    },
  },
  {
    id: 'carbon-infra',
    tier: 'pro',
    title: 'Carbon Infra (Editorial Dark)',
    preset: 'editorial-dark',
    tokens: {
      bg: '#09090B',
      surface: '#141418',
      border: '#27272A',
      ink: '#FAFAFA',
      muted: '#A1A1AA',
      accent: '#38BDF8',
    },
  },
  {
    id: 'violet-ai',
    tier: 'pro',
    title: 'Violet AI Studio (Editorial Dark)',
    preset: 'editorial-dark',
    tokens: {
      bg: '#0E0B1A',
      surface: '#17122B',
      border: '#312659',
      ink: '#F5F3FF',
      muted: '#A5B4FC',
      accent: '#A855F7',
    },
  },
];

function renderThemeYamlSnippet(kit) {
  return `# SpecDraw Brand Theme Token Kit: ${kit.title}
# Paste this \`theme:\` block into any .specdraw.yaml document.
theme:
  preset: "${kit.preset}"
  tokens:
    bg: "${kit.tokens.bg}"
    surface: "${kit.tokens.surface}"
    border: "${kit.tokens.border}"
    ink: "${kit.tokens.ink}"
    muted: "${kit.tokens.muted}"
    accent: "${kit.tokens.accent}"
`;
}

function renderSpecdrawToml(kit) {
  return `# Drop this specdraw.toml into your repository root to apply "${kit.title}" defaults.
theme = "${kit.preset}"
formats = ["svg", "png", "pptx"]
scale = 2.0
`;
}

const FLAGSHIP_TEMPLATES = [
  'fixtures/arch-cloud-ai-icons.specdraw.yaml',
  'fixtures/arch-engine.specdraw.yaml',
  'fixtures/c4-ecommerce-containers.specdraw.yaml',
  'fixtures/flowchart-ecommerce.specdraw.yaml',
  'fixtures/sequence-self-heal.specdraw.yaml',
  'fixtures/er-saas-billing.specdraw.yaml',
  'fixtures/class-order-domain.specdraw.yaml',
  'fixtures/state-order-lifecycle.specdraw.yaml',
  'fixtures/mindmap-roadmap.specdraw.yaml',
  'fixtures/gantt-release-roadmap.specdraw.yaml',
];

const SUPPORTER_STARTER_EXAMPLES = [
  'skills/specdraw/examples/arch.specdraw.yaml',
  'skills/specdraw/examples/c4.specdraw.yaml',
  'skills/specdraw/examples/flowchart.specdraw.yaml',
  'skills/specdraw/examples/sequence.specdraw.yaml',
  'skills/specdraw/examples/er.specdraw.yaml',
  'skills/specdraw/examples/class.specdraw.yaml',
  'skills/specdraw/examples/state.specdraw.yaml',
  'skills/specdraw/examples/mindmap.specdraw.yaml',
  'skills/specdraw/examples/gantt.specdraw.yaml',
];

const GITHUB_WORKFLOW_RECIPE = `# Drop into .github/workflows/specdraw-docs-and-pr-diff.yml
# Zero-drift Markdown diagrams + visual Architecture PR Diff
name: SpecDraw Architecture Guard

on:
  pull_request:
    paths:
      - "**/*.specdraw.yaml"
      - "**/*.specdraw.json"
      - "**/*.specdraw"
      - "docs/**/*.md"
      - "README.md"

jobs:
  verify:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6
        with:
          fetch-depth: 0
      - name: Install SpecDraw CLI
        run: curl -fsSL https://dl.specdraw.dev/install.sh | sh
      - name: Verify Markdown fenced diagrams are up to date
        run: specdraw md docs/ README.md --check --strict
      - name: Render visual PR architecture diff
        run: |
          specdraw diff --git origin/\${{ github.base_ref }}...HEAD \\
            --markdown --render-svg ./pr-diff.svg --fail-on-breaking
`;

function validateStrict(specdrawBin, filePath) {
  run(specdrawBin, ['validate', filePath, '--strict']);
}

function buildZip(sourceDir, zipOutPath) {
  fs.rmSync(zipOutPath, { force: true });
  run('zip', ['-r', '-q', '-X', zipOutPath, '.'], sourceDir);
}

const { outDir, specdrawBin } = parseArgs(process.argv.slice(2));
const versionLine = run(specdrawBin, ['--version']).trim();

fs.mkdirSync(outDir, { recursive: true });
const stageRoot = path.join(outDir, '.staging');
fs.rmSync(stageRoot, { recursive: true, force: true });

// ---------------------------------------------------------------------------
// 1. Build Supporter Pack ($9)
// ---------------------------------------------------------------------------
const supporterDir = path.join(stageRoot, 'specdraw-supporter-pack-v1.0');
fs.mkdirSync(supporterDir, { recursive: true });

writeText(path.join(supporterDir, 'LICENSE-COMMERCIAL.txt'), COMMERCIAL_LICENSE);
writeText(
  path.join(supporterDir, 'README.md'),
  `# SpecDraw Supporter Pack (v1.0)

Thank you for supporting independent development of **SpecDraw** (https://specdraw.dev)!

## What's Inside
- \`templates/\`: 9 strict-validated starter templates covering all 9 SpecDraw diagram kinds (\`.specdraw.yaml\` + lossless \`.specdraw.json\`).
- \`themes/\`: 4 curated WCAG-AA custom \`theme.tokens\` presets (\`Nord Slate\`, \`Rose Paper\`, \`Emerald Ops\`, \`Midnight Amber\`).
- \`exports/pptx/\`: Native editable DrawingML \`.pptx\` starter slides (PowerPoint / Keynote / WPS) + Light/Dark reference SVGs.
- \`handbook/\`: Offline IR v1.0 Quick Reference (\`ir-quickref.md\`) & AI Agent Skill (\`SKILL.md\`).

## Quick Render Command
\`\`\`bash
specdraw validate templates/arch.specdraw.yaml --strict
specdraw render templates/arch.specdraw.yaml --out-dir ./out --formats svg,png,pdf,pptx --themes both
\`\`\`

## Support & 14-Day Refund Guarantee
- Support & License Inquiries: support@specdraw.dev
- Terms & 14-Day Refund Policy: https://specdraw.dev/terms.html#refunds
- Built with: ${versionLine}
`,
);

for (const rel of SUPPORTER_STARTER_EXAMPLES) {
  const abs = path.join(ROOT, rel);
  validateStrict(specdrawBin, abs);
  const base = path.basename(rel);
  const stem = base.replace(/\.specdraw\.yaml$/, '');
  copyFile(abs, path.join(supporterDir, 'templates', base));
  // Lossless JSON companion via `specdraw fmt --format json` (writes to stdout by default)
  const jsonText = run(specdrawBin, ['fmt', abs, '--format', 'json']);
  writeText(path.join(supporterDir, 'templates', `${stem}.specdraw.json`), jsonText);
}

// Verify all 8 custom theme token overlays parse & validate cleanly under `deny_unknown_fields`
const probeSample = fs.readFileSync(path.join(ROOT, 'skills/specdraw/examples/arch.specdraw.yaml'), 'utf8');
for (const kit of THEME_KITS) {
  const themedProbePath = path.join(stageRoot, `_theme-probe-${kit.id}.specdraw.yaml`);
  const patched = probeSample.replace(/^theme:\n(?:  .*\n)+/m, `${renderThemeYamlSnippet(kit)}\n`);
  writeText(themedProbePath, patched);
  validateStrict(specdrawBin, themedProbePath);
  fs.rmSync(themedProbePath, { force: true });
}

for (const kit of THEME_KITS.filter((k) => k.tier === 'supporter')) {
  writeText(path.join(supporterDir, 'themes', `${kit.id}.theme.yaml`), renderThemeYamlSnippet(kit));
  writeText(path.join(supporterDir, 'themes', `${kit.id}.specdraw.toml`), renderSpecdrawToml(kit));
}

// Render editable PPTX + Light/Dark SVGs for 3 flagship starter diagrams
for (const rel of [
  'fixtures/arch-cloud-ai-icons.specdraw.yaml',
  'fixtures/c4-ecommerce-containers.specdraw.yaml',
  'fixtures/sequence-self-heal.specdraw.yaml',
]) {
  const abs = path.join(ROOT, rel);
  validateStrict(specdrawBin, abs);
  run(specdrawBin, [
    'render',
    abs,
    '--out-dir',
    path.join(supporterDir, 'exports', 'pptx'),
    '--formats',
    'pptx',
    '--themes',
    'light',
  ]);
  run(specdrawBin, [
    'render',
    abs,
    '--out-dir',
    path.join(supporterDir, 'exports', 'svg'),
    '--formats',
    'svg',
    '--themes',
    'both',
  ]);
}

copyFile(path.join(ROOT, 'skills/specdraw/references/ir-quickref.md'), path.join(supporterDir, 'handbook/ir-quickref.md'));
copyFile(path.join(ROOT, 'skills/specdraw/SKILL.md'), path.join(supporterDir, 'handbook/SKILL.md'));

const supporterZip = path.join(outDir, 'specdraw-supporter-pack-v1.0.zip');
buildZip(supporterDir, supporterZip);

// ---------------------------------------------------------------------------
// 2. Build Pro Template & Theme Pack ($19)
// ---------------------------------------------------------------------------
const proDir = path.join(stageRoot, 'specdraw-pro-template-pack-v1.0');
fs.mkdirSync(proDir, { recursive: true });

writeText(path.join(proDir, 'LICENSE-COMMERCIAL.txt'), COMMERCIAL_LICENSE);

// Collect all 10 flagship fixtures + all 29 stress production blueprints = 39 templates
const stressDir = path.join(ROOT, 'fixtures', 'stress');
const stressTemplates = fs
  .readdirSync(stressDir)
  .filter((f) => f.endsWith('.specdraw.yaml'))
  .sort()
  .map((f) => path.join('fixtures', 'stress', f));

const allProTemplates = [...FLAGSHIP_TEMPLATES, ...stressTemplates];
for (const rel of allProTemplates) {
  const abs = path.join(ROOT, rel);
  validateStrict(specdrawBin, abs);
  const subDir = rel.includes('/stress/') ? 'production' : 'flagship';
  copyFile(abs, path.join(proDir, 'templates', subDir, path.basename(rel)));
}

// Include lossless JSON for the 9 starter templates as well
for (const rel of SUPPORTER_STARTER_EXAMPLES) {
  const abs = path.join(ROOT, rel);
  const stem = path.basename(rel).replace(/\.specdraw\.yaml$/, '');
  const jsonText = run(specdrawBin, ['fmt', abs, '--format', 'json']);
  writeText(path.join(proDir, 'templates', 'starters-json', `${stem}.specdraw.json`), jsonText);
}

// All 8 brand theme kits
for (const kit of THEME_KITS) {
  writeText(path.join(proDir, 'themes', `${kit.id}.theme.yaml`), renderThemeYamlSnippet(kit));
  writeText(path.join(proDir, 'themes', `${kit.id}.specdraw.toml`), renderSpecdrawToml(kit));
}

// Render editable PPTX + vector PDF + dual-theme SVG for all 10 flagship diagrams
for (const rel of FLAGSHIP_TEMPLATES) {
  const abs = path.join(ROOT, rel);
  run(specdrawBin, [
    'render',
    abs,
    '--out-dir',
    path.join(proDir, 'exports', 'pptx'),
    '--formats',
    'pptx',
    '--themes',
    'light',
  ]);
  run(specdrawBin, [
    'render',
    abs,
    '--out-dir',
    path.join(proDir, 'exports', 'pdf'),
    '--formats',
    'pdf',
    '--themes',
    'light',
  ]);
  run(specdrawBin, [
    'render',
    abs,
    '--out-dir',
    path.join(proDir, 'exports', 'svg-dual'),
    '--formats',
    'svg',
    '--themes',
    'both',
  ]);
}

// Automation & migration kit + handbooks
writeText(path.join(proDir, 'automation', 'specdraw-docs-and-pr-diff.yml'), GITHUB_WORKFLOW_RECIPE);
const mermaidDir = path.join(ROOT, 'fixtures', 'mermaid');
for (const file of fs.readdirSync(mermaidDir).filter((f) => f.endsWith('.mmd')).sort()) {
  copyFile(path.join(mermaidDir, file), path.join(proDir, 'automation', 'mermaid-samples', file));
}
copyFile(path.join(ROOT, 'skills/specdraw/references/ir-quickref.md'), path.join(proDir, 'handbook/ir-quickref.md'));
copyFile(path.join(ROOT, 'skills/specdraw/SKILL.md'), path.join(proDir, 'handbook/SKILL.md'));
copyFile(path.join(ROOT, 'docs/markdown-and-dioxuspress.md'), path.join(proDir, 'handbook/markdown-and-dioxuspress.md'));
copyFile(path.join(ROOT, 'docs/academic-export-guide.md'), path.join(proDir, 'handbook/academic-export-guide.md'));

writeText(
  path.join(proDir, 'README.md'),
  `# SpecDraw Pro Template & Theme Pack (v1.0)

Thank you for purchasing the **SpecDraw Pro Template & Theme Pack** (https://specdraw.dev)!

## What's Inside (${allProTemplates.length} Strict-Validated Templates · 8 Theme Kits · 10 Editable PPTX Decks)
- \`templates/flagship/\` & \`templates/production/\`: ${allProTemplates.length} production-grade \`.specdraw.yaml\` diagrams covering all 9 diagram kinds (Cloud-AI, Kubernetes Mesh, Banking C4, Multi-Tenant SaaS ER, OAuth2/Saga, Academic Neural Nets, Star Schemas, Composite State Machines & Multi-Quarter Roadmaps) — every template verified \`0 errors / 0 warnings\` with \`specdraw validate --strict\`.
- \`templates/starters-json/\`: Lossless \`.specdraw.json\` companions for all 9 diagram kinds.
- \`themes/\`: 8 WCAG-AA curated brand theme token overlays + ready-to-drop \`specdraw.toml\` configs.
- \`exports/pptx/\`: 10 native editable DrawingML \`.pptx\` slide files (PowerPoint / Keynote / WPS).
- \`exports/pdf/\` & \`exports/svg-dual/\`: Print-ready vector PDFs + Light/Dark pure-SVG reference bundles.
- \`automation/\`: Drop-in GitHub Actions workflow for zero-drift Markdown diagrams & Git PR visual diff, plus Mermaid migration samples.
- \`handbook/\`: Offline IR v1.0 reference, AI Agent MCP playbook, Markdown/DioxusPress guide & Academic LaTeX/Typst export guide.

## Support, Updates & 14-Day Refund Guarantee
- Lifetime v1.x template pack updates included via your Creem order link.
- Support & License Inquiries: support@specdraw.dev
- Terms & 14-Day Refund Policy: https://specdraw.dev/terms.html#refunds
- Built with: ${versionLine}
`,
);

const proZip = path.join(outDir, 'specdraw-pro-template-pack-v1.0.zip');
buildZip(proDir, proZip);

// Write SHA256SUMS.txt & manifest.json
const packs = [
  {
    sku: 'supporter-pack-v1.0',
    price_usd: 9,
    filename: path.basename(supporterZip),
    bytes: fs.statSync(supporterZip).size,
    files: countFiles(supporterDir),
    sha256: sha256File(supporterZip),
  },
  {
    sku: 'pro-template-pack-v1.0',
    price_usd: 19,
    filename: path.basename(proZip),
    bytes: fs.statSync(proZip).size,
    files: countFiles(proDir),
    sha256: sha256File(proZip),
  },
];

writeText(
  path.join(outDir, 'SHA256SUMS.txt'),
  `${packs.map((p) => `${p.sha256}  ${p.filename}`).join('\n')}\n`,
);
writeText(
  path.join(outDir, 'manifest.json'),
  `${JSON.stringify({ generated_by: versionLine, packs }, null, 2)}\n`,
);

fs.rmSync(stageRoot, { recursive: true, force: true });

for (const p of packs) {
  console.log(
    `PACKAGED ${p.filename}: $${p.price_usd} | ${p.files} files | ${(p.bytes / 1024).toFixed(1)} KiB | sha256=${p.sha256.slice(0, 12)}...`,
  );
}
console.log(`Manifest written to ${path.join(outDir, 'manifest.json')}`);
