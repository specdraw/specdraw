#!/usr/bin/env node
// Syncs `specdraw_core.wasm`, bundled SIL OFL fonts, and canonical `specdraw.schema.json`
// into `editors/vscode/media/` so the VS Code / Cursor extension stays 100% zero-backend.

import { execFileSync } from 'node:child_process';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const extDir = path.resolve(__dirname, '..');
const repoRoot = path.resolve(extDir, '..', '..');
const mediaDir = path.join(extDir, 'media');
const mediaFontsDir = path.join(mediaDir, 'fonts');

fs.mkdirSync(mediaFontsDir, { recursive: true });

// 1. Copy compiled `specdraw_core.wasm` (build it if not yet present in `playground/dist/`).
const playgroundWasm = path.join(repoRoot, 'playground', 'dist', 'specdraw_core.wasm');
if (!fs.existsSync(playgroundWasm)) {
  console.log('playground/dist/specdraw_core.wasm missing; running playground/build-wasm.sh...');
  execFileSync('bash', [path.join(repoRoot, 'playground', 'build-wasm.sh')], {
    cwd: repoRoot,
    stdio: 'inherit',
  });
}
const destWasm = path.join(mediaDir, 'specdraw_core.wasm');
fs.copyFileSync(playgroundWasm, destWasm);

// 2. Copy all bundled fonts from `crates/specdraw-core/assets/fonts/` and extension icon.
const srcFontsDir = path.join(repoRoot, 'crates', 'specdraw-core', 'assets', 'fonts');
let fontCount = 0;
for (const file of fs.readdirSync(srcFontsDir).sort()) {
  if (/\.(ttf|otf)$/i.test(file)) {
    fs.copyFileSync(path.join(srcFontsDir, file), path.join(mediaFontsDir, file));
    fontCount += 1;
  }
}

const srcIcon = path.join(repoRoot, 'crates', 'specdraw-studio', 'assets', 'icons', 'icon-128.png');
const destIcon = path.join(mediaDir, 'icon.png');
fs.copyFileSync(srcIcon, destIcon);

// 2b. Keep root MIT LICENSE and SIL OFL 1.1 THIRD_PARTY_NOTICES.md synchronized in extension root.
fs.copyFileSync(path.join(repoRoot, 'LICENSE'), path.join(extDir, 'LICENSE'));
fs.copyFileSync(
  path.join(repoRoot, 'THIRD_PARTY_NOTICES.md'),
  path.join(extDir, 'THIRD_PARTY_NOTICES.md'),
);

// 3. Export canonical JSON Schema via `specdraw` CLI (reuse `SPECDRAW_CLI_BIN` if supplied).
const schemaPath = path.join(mediaDir, 'specdraw.schema.json');
if (process.env.SKIP_SCHEMA !== '1' || !fs.existsSync(schemaPath)) {
  const cliBin = process.env.SPECDRAW_CLI_BIN;
  if (cliBin && fs.existsSync(cliBin)) {
    execFileSync(cliBin, ['schema', '--out', schemaPath], {
      cwd: repoRoot,
      stdio: 'inherit',
    });
  } else {
    execFileSync('cargo', ['run', '-q', '-p', 'specdraw-cli', '--', 'schema', '--out', schemaPath], {
      cwd: repoRoot,
      stdio: 'inherit',
    });
  }
}

const wasmSize = fs.statSync(destWasm).size;
const schemaSize = fs.statSync(schemaPath).size;
console.log(
  `Synced VS Code extension media: wasm=${(wasmSize / (1024 * 1024)).toFixed(2)} MiB, fonts=${fontCount}, icon=128px, schema=${(schemaSize / 1024).toFixed(1)} KiB`,
);
