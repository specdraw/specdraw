#!/usr/bin/env node
// Deterministic static site assembler for https://specdraw.dev (Cloudflare Pages + GitHub Pages mirror).
// Assembles root landing page (`site/`), showcase SVGs (`docs/showcase/svg/`), brand assets,
// and the zero-backend WASM Playground (`playground/`) under `/playground/`.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, '..');

function parseOutDir(argv) {
  let outDir = path.join(ROOT, '_site');
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === '--out' || argv[i] === '-o') {
      const next = argv[++i];
      if (!next) throw new Error('--out requires a directory path');
      outDir = path.resolve(ROOT, next);
    } else if (argv[i] === '-h' || argv[i] === '--help') {
      console.log('Usage: node site/build-site.mjs [--out _site]');
      process.exit(0);
    } else {
      throw new Error(`Unknown argument: ${argv[i]}`);
    }
  }
  return outDir;
}

function copyFile(src, dest) {
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  fs.copyFileSync(src, dest);
}

function copyDir(srcDir, destDir) {
  fs.mkdirSync(destDir, { recursive: true });
  for (const entry of fs.readdirSync(srcDir, { withFileTypes: true })) {
    const srcPath = path.join(srcDir, entry.name);
    const destPath = path.join(destDir, entry.name);
    if (entry.isDirectory()) {
      copyDir(srcPath, destPath);
    } else if (entry.isFile()) {
      fs.copyFileSync(srcPath, destPath);
    }
  }
}

const outDir = parseOutDir(process.argv.slice(2));
const playgroundDist = path.join(ROOT, 'playground', 'dist');
if (!fs.existsSync(path.join(playgroundDist, 'specdraw_core.wasm'))) {
  throw new Error(
    `Missing ${path.join(playgroundDist, 'specdraw_core.wasm')}. Run ./playground/build-wasm.sh first.`,
  );
}

fs.rmSync(outDir, { recursive: true, force: true });
fs.mkdirSync(outDir, { recursive: true });

// 1. Root landing page & legal compliance assets (`https://specdraw.dev/`)
for (const file of ['index.html', 'terms.html', 'privacy.html', 'landing.css', 'landing.mjs', 'hash-redirect.js']) {
  copyFile(path.join(ROOT, 'site', file), path.join(outDir, file));
}
copyFile(path.join(ROOT, 'playground', 'theme-init.js'), path.join(outDir, 'theme-init.js'));

// 2. Brand assets
for (const file of ['specdraw-og.png', 'specdraw-icon.svg', 'specdraw-logo-light.svg', 'specdraw-logo-dark.svg']) {
  copyFile(path.join(ROOT, 'assets', 'brand', file), path.join(outDir, file));
}

// 3. Pre-rendered pure-SVG showcase diagrams
copyDir(path.join(ROOT, 'docs', 'showcase', 'svg'), path.join(outDir, 'showcase'));

// 4. Zero-backend WASM Playground mounted at `/playground/`
const playgroundOut = path.join(outDir, 'playground');
fs.mkdirSync(playgroundOut, { recursive: true });
for (const file of [
  'index.html',
  'playground.css',
  'theme-init.js',
  'app.mjs',
  'samples.mjs',
  'share.mjs',
  'highlight.mjs',
  'i18n.mjs',
]) {
  copyFile(path.join(ROOT, 'playground', file), path.join(playgroundOut, file));
}
copyFile(path.join(ROOT, 'assets', 'brand', 'specdraw-og.png'), path.join(playgroundOut, 'specdraw-og.png'));
copyDir(playgroundDist, path.join(playgroundOut, 'dist'));

// 5. Static hosting metadata (GitHub Pages `.nojekyll` + Cloudflare Pages `_headers` strict CSP)
fs.writeFileSync(path.join(outDir, '.nojekyll'), '');
fs.writeFileSync(
  path.join(outDir, '_headers'),
  `/*
  X-Content-Type-Options: nosniff
  Referrer-Policy: strict-origin-when-cross-origin
  X-Frame-Options: DENY
  Content-Security-Policy: default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'self'; frame-ancestors 'none'

/playground/dist/fonts/*
  Cache-Control: public, max-age=31536000, immutable

/playground/dist/specdraw_core.wasm
  Content-Type: application/wasm
  Cache-Control: public, max-age=86400
`,
  'utf8',
);

const showcaseCount = fs.readdirSync(path.join(outDir, 'showcase')).filter((f) => f.endsWith('.svg')).length;
console.log(`Built SpecDraw static site at ${outDir} (${showcaseCount} showcase SVGs + /playground/ WASM bundle)`);
