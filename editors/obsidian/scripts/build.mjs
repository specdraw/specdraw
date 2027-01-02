#!/usr/bin/env node
// Zero-dependency deterministic CommonJS bundler for `editors/obsidian/main.js`.
// Concatenates our four pure ES modules (`engine`, `share`, `svg`, `plugin`) in strict
// topological order into a clean Obsidian-compatible CommonJS entry (`require('obsidian')`),
// and optionally stages a ready-to-release folder (`--stage <dir>`).

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const pluginDir = path.resolve(__dirname, '..');
const srcDir = path.join(pluginDir, 'src');

const MODULE_ORDER = ['engine.mjs', 'share.mjs', 'svg.mjs', 'plugin.mjs'];

function stripModuleSyntax(code, filename) {
  let out = code;
  // Remove local relative imports (`import ... from './*.mjs';`) and obsidian import (hoisted at top).
  out = out.replace(/^import\s+[\s\S]*?from\s+['"](?:\.\/[^'"]+|obsidian)['"];?\s*$/gm, '');
  // Convert `export default class Foo` -> `class Foo`
  out = out.replace(/^export\s+default\s+/gm, '');
  // Convert `export const|function|async function|class` -> declaration
  out = out.replace(/^export\s+(?=(?:async\s+function|function|const|let|class)\b)/gm, '');
  return `// --- ${filename} ---\n${out.trim()}\n`;
}

const chunks = MODULE_ORDER.map((file) => {
  const raw = fs.readFileSync(path.join(srcDir, file), 'utf8');
  return stripModuleSyntax(raw, file);
});

const bundle = `/* SpecDraw Obsidian Plugin — generated deterministically by scripts/build.mjs */
'use strict';

const {
  MarkdownRenderChild,
  Menu,
  Notice,
  Plugin,
  PluginSettingTab,
  Setting,
} = require('obsidian');

${chunks.join('\n')}
module.exports = SpecDrawPlugin;
module.exports.default = SpecDrawPlugin;
module.exports.SpecDrawObsidianEngine = SpecDrawObsidianEngine;
module.exports.buildPlaygroundUrl = buildPlaygroundUrl;
module.exports.resolveEffectiveTheme = resolveEffectiveTheme;
module.exports.sanitizeSvgTree = sanitizeSvgTree;
module.exports.derivePptxFilename = derivePptxFilename;
`;

const mainOut = path.join(pluginDir, 'main.js');
fs.writeFileSync(mainOut, bundle, 'utf8');
console.log(`Built ${mainOut} (${bundle.length} bytes).`);

const stageIdx = process.argv.indexOf('--stage');
if (stageIdx >= 0) {
  const stageDir = path.resolve(pluginDir, process.argv[stageIdx + 1] || 'dist/specdraw');
  fs.rmSync(stageDir, { recursive: true, force: true });
  fs.mkdirSync(stageDir, { recursive: true });
  for (const file of ['main.js', 'manifest.json', 'versions.json', 'styles.css', 'LICENSE', 'README.md']) {
    fs.copyFileSync(path.join(pluginDir, file), path.join(stageDir, file));
  }
  const wasmPath = path.join(pluginDir, 'specdraw_core.wasm');
  if (fs.existsSync(wasmPath)) {
    fs.copyFileSync(wasmPath, path.join(stageDir, 'specdraw_core.wasm'));
  }
  const fontsDir = path.join(pluginDir, 'fonts');
  if (fs.existsSync(fontsDir)) {
    fs.cpSync(fontsDir, path.join(stageDir, 'fonts'), { recursive: true });
  }
  console.log(`Staged Obsidian plugin bundle in ${stageDir}`);
}
