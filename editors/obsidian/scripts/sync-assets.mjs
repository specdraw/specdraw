#!/usr/bin/env node
// Syncs `specdraw_core.wasm` (built with `--no-default-features --features wasm,export-pptx`)
// and bundled SIL OFL 1.1 fonts into `editors/obsidian/` for zero-backend offline rendering
// and native editable DrawingML `.pptx` export.

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const pluginDir = path.resolve(__dirname, '..');
const repoRoot = path.resolve(pluginDir, '..', '..');

function resolveTargetDir() {
  if (process.env.CARGO_TARGET_DIR) {
    return process.env.CARGO_TARGET_DIR;
  }
  const metaJson = execFileSync(
    'cargo',
    ['metadata', '--manifest-path', path.join(repoRoot, 'Cargo.toml'), '--no-deps', '--format-version', '1'],
    { encoding: 'utf8' },
  );
  const parsed = JSON.parse(metaJson);
  return parsed.target_directory || path.join(repoRoot, 'target');
}

const targetDir = resolveTargetDir();
const rawWasm = path.join(targetDir, 'wasm32-unknown-unknown', 'wasm-release', 'specdraw_core.wasm');
const outWasm = path.join(pluginDir, 'specdraw_core.wasm');
const fontsSrc = path.join(repoRoot, 'crates', 'specdraw-core', 'assets', 'fonts');
const fontsDst = path.join(pluginDir, 'fonts');

const skipCompile = process.argv.includes('--reuse-target') && fs.existsSync(rawWasm);
if (!skipCompile) {
  console.log('Building specdraw_core.wasm (wasm + export-pptx, wasm-release)...');
  const cargoArgs = [
    'rustc',
    '--manifest-path',
    path.join(repoRoot, 'Cargo.toml'),
    '--target-dir',
    targetDir,
    '-p',
    'specdraw-core',
    '--no-default-features',
    '--features',
    'wasm,export-pptx',
    '--profile',
    'wasm-release',
    '--target',
    'wasm32-unknown-unknown',
    '--crate-type',
    'cdylib',
  ];
  if (process.env.CARGO_NET_OFFLINE === 'true') {
    cargoArgs.splice(1, 0, '--offline');
  }
  execFileSync('cargo', cargoArgs, { stdio: 'inherit' });
}

let usedWasmOpt = false;
try {
  execFileSync(
    'wasm-opt',
    [
      '-Oz',
      '--strip-debug',
      '--strip-producers',
      '--enable-bulk-memory',
      '--enable-sign-ext',
      '--enable-nontrapping-float-to-int',
      rawWasm,
      '-o',
      outWasm,
    ],
    { stdio: 'inherit' },
  );
  usedWasmOpt = true;
} catch {
  fs.copyFileSync(rawWasm, outWasm);
}

fs.mkdirSync(fontsDst, { recursive: true });
const fontFiles = fs
  .readdirSync(fontsSrc)
  .filter((name) => /\.(ttf|otf)$/i.test(name))
  .sort();
for (const file of fontFiles) {
  fs.copyFileSync(path.join(fontsSrc, file), path.join(fontsDst, file));
}

const sizeBytes = fs.statSync(outWasm).size;
console.log(
  `Synced Obsidian assets: specdraw_core.wasm (${(sizeBytes / 1048576).toFixed(2)} MiB${usedWasmOpt ? ', wasm-opt -Oz' : ''}) + ${fontFiles.length} fonts.`,
);
