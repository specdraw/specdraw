// Static site assembly, CSP, accessibility, and Cloudflare/GitHub Pages workflow verification.
// Run with: node site/site_test.mjs

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, '..');

function run(cmd, args) {
  return execFileSync(cmd, args, {
    cwd: ROOT,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  });
}

// 1. Verify site HTML/CSS/JS invariants (zero inline JS, zero unsafe-eval, accessible tabs, dark-mode-toggle).
{
  const html = fs.readFileSync(path.join(ROOT, 'site', 'index.html'), 'utf8');
  const css = fs.readFileSync(path.join(ROOT, 'site', 'landing.css'), 'utf8');
  const js = fs.readFileSync(path.join(ROOT, 'site', 'landing.mjs'), 'utf8');
  const redirectJs = fs.readFileSync(path.join(ROOT, 'site', 'hash-redirect.js'), 'utf8');

  // Strict CSP: zero inline <script> blocks (every <script> tag must have a src= attribute).
  const scriptTags = html.match(/<script\b[^>]*>/g) || [];
  assert.ok(scriptTags.length >= 3, 'Expected external theme-init, hash-redirect, and landing.mjs scripts');
  for (const tag of scriptTags) {
    assert.match(tag, /\bsrc=/, `Inline <script> forbidden for strict CSP: ${tag}`);
  }
  assert.ok(!js.includes('eval(') && !js.includes('new Function('), 'zero unsafe-eval in landing.mjs');
  assert.match(redirectJs, /#v=1&/, 'hash-redirect.js must preserve legacy #v=1& share links');
  assert.match(redirectJs, /\.\/playground\//, 'hash-redirect.js must forward to ./playground/');

  // Modern Web Guidance checks: dark-mode-toggle + accessible tabs + content-visibility.
  assert.match(html, /<meta name="color-scheme" content="light dark"/);
  assert.match(css, /:root:has\(> head > meta\[name="color-scheme"\]\[content="dark"\]\)/);
  assert.match(css, /content-visibility:\s*auto/);
  assert.match(css, /contain-intrinsic-size:/);
  assert.match(html, /hidden="until-found"/);
  assert.match(js, /beforematch/);

  // All 9 diagram kinds exposed in gallery tabs & linked into ./playground/.
  for (const tabId of [
    'g-tab-arch',
    'g-tab-c4',
    'g-tab-flow',
    'g-tab-seq',
    'g-tab-er',
    'g-tab-class',
    'g-tab-state',
    'g-tab-mindmap',
    'g-tab-gantt',
  ]) {
    assert.ok(html.includes(`id="${tabId}"`), `Missing gallery tab ${tabId}`);
    assert.ok(html.includes(`aria-labelledby="${tabId}"`), `Missing gallery panel for ${tabId}`);
  }
  assert.match(html, /https:\/\/dl\.specdraw\.dev\/install\.sh/);
  assert.match(html, /https:\/\/dl\.specdraw\.dev\/install\.ps1/);
  assert.match(html, /brew install specdraw\/tap\/specdraw/);
  assert.match(html, /https:\/\/dl\.specdraw\.dev\/releases\/latest\/SpecDraw-aarch64-apple-darwin\.dmg/);
  assert.match(html, /https:\/\/x\.com\/specdraw/);
  assert.match(html, /<meta name="twitter:site" content="@specdraw"/);
  assert.match(html, /<meta property="og:image" content="https:\/\/specdraw\.dev\/specdraw-og\.png"/);
  assert.match(html, /<meta name="twitter:image" content="https:\/\/specdraw\.dev\/specdraw-og\.png"/);
}

// 2. Assemble static site into temp dir and verify every referenced relative asset resolves.
{
  const tmpSite = fs.mkdtempSync(path.join(os.tmpdir(), 'specdraw-site-test-'));
  try {
    run('node', ['site/build-site.mjs', '--out', tmpSite]);

    const requiredFiles = [
      'index.html',
      'landing.css',
      'landing.mjs',
      'theme-init.js',
      'hash-redirect.js',
      'specdraw-og.png',
      'specdraw-icon.svg',
      '.nojekyll',
      '_headers',
      'playground/index.html',
      'playground/playground.css',
      'playground/theme-init.js',
      'playground/app.mjs',
      'playground/samples.mjs',
      'playground/share.mjs',
      'playground/highlight.mjs',
      'playground/i18n.mjs',
      'playground/dist/specdraw_core.wasm',
    ];
    for (const rel of requiredFiles) {
      assert.ok(fs.existsSync(path.join(tmpSite, rel)), `Assembled site missing ${rel}`);
    }

    const headers = fs.readFileSync(path.join(tmpSite, '_headers'), 'utf8');
    assert.match(headers, /Content-Security-Policy:/);
    assert.doesNotMatch(headers, /'unsafe-eval'/);
    assert.match(headers, /'wasm-unsafe-eval'/);

    // Every relative ./showcase/* and ./playground/* src/href in site/index.html must exist in _site.
    const builtHtml = fs.readFileSync(path.join(tmpSite, 'index.html'), 'utf8');
    const relRefs = [...builtHtml.matchAll(/(?:src|href)="(\.\/[^"?#]+)"/g)].map((m) => m[1]);
    assert.ok(relRefs.length >= 16, `Expected >= 16 relative asset links, got ${relRefs.length}`);
    for (const ref of relRefs) {
      const target = path.join(tmpSite, ref.replace(/^\.\//, ''));
      assert.ok(fs.existsSync(target), `Broken relative asset reference in site/index.html: ${ref}`);
    }

    // Playground HTML also must have zero inline <script> blocks and absolute OG/Twitter metadata.
    const pgHtml = fs.readFileSync(path.join(tmpSite, 'playground', 'index.html'), 'utf8');
    for (const tag of pgHtml.match(/<script\b[^>]*>/g) || []) {
      assert.match(tag, /\bsrc=/, `Inline <script> forbidden in playground/index.html: ${tag}`);
    }
    assert.match(pgHtml, /<meta name="twitter:site" content="@specdraw"/);
    assert.match(pgHtml, /<meta property="og:image" content="https:\/\/specdraw\.dev\/specdraw-og\.png"/);
  } finally {
    fs.rmSync(tmpSite, { recursive: true, force: true });
  }
}

// 3. Validate .github/workflows/pages.yml YAML & Cloudflare Pages + GitHub Pages dual deployment.
{
  const pagesYmlPath = path.join(ROOT, '.github', 'workflows', 'pages.yml');
  const pagesYml = fs.readFileSync(pagesYmlPath, 'utf8');
  assert.match(pagesYml, /node site\/build-site\.mjs/);
  assert.match(pagesYml, /node site\/site_test\.mjs/);
  assert.match(pagesYml, /deploy-cloudflare-pages:/);
  assert.match(pagesYml, /CLOUDFLARE_ACCOUNT_ID/);
  assert.match(pagesYml, /CLOUDFLARE_API_TOKEN/);
  assert.match(pagesYml, /wrangler@latest pages deploy _site/);
  assert.match(pagesYml, /deploy-pages@v5/);
  try {
    run('ruby', ['--disable-gems', '-ryaml', '-e', 'YAML.load_file(ARGV[0])', pagesYmlPath]);
  } catch (err) {
    if (err.code !== 'ENOENT') {
      throw new Error(`YAML parse failed for pages.yml: ${err.stderr || err.message}`);
    }
  }
}

console.log('PASS: site/build-site.mjs, strict CSP headers, 9-kind gallery, and pages.yml checks passed!');
