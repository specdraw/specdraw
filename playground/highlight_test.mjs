// Automated tests for SpecDraw Playground syntax highlighting, source lookup,
// keyboard indentation, slug extraction, XSS escaping, and EN/ZH i18n parity.
// Run with: node playground/highlight_test.mjs

import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import {
  applyEnterIndent,
  applyTabIndent,
  detectHighlightFormat,
  extractDocumentSlug,
  extractErrorLine,
  highlightIrHtml,
  highlightMermaidHtml,
  locateEntityLineRange,
  renderGutterHtml,
} from './highlight.mjs';
import { LOCALES, MESSAGES, detectInitialLocale, t } from './i18n.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..');

function stripHtmlTags(html) {
  return html
    .replace(/<[^>]+>/g, '')
    .replaceAll('&lt;', '<')
    .replaceAll('&gt;', '>')
    .replaceAll('&quot;', '"')
    .replaceAll('&#39;', "'")
    .replaceAll('&amp;', '&');
}

// 1. YAML & JSON token classification + character-for-character alignment + XSS guard.
{
  const yaml = [
    '# SpecDraw header',
    'version: "0.1"',
    'meta:',
    '  slug: "xss-test"',
    '  title: "<script>alert(1)</script> & <img onerror=x>" # inline note',
    'theme:',
    '  tokens:',
    '    accent: "#2563EB"',
    'diagram:',
    '  nodes:',
    '    - { id: "n1", span: 4.5, featured: true, note: null }',
    '',
  ].join('\n');

  const html = highlightIrHtml(yaml, { format: 'yaml', errorLine: 5, selectedRange: [10, 11] });
  assert.ok(html.includes('<span class="hl-comment"># SpecDraw header</span>'));
  assert.ok(html.includes('<span class="hl-key">version</span><span class="hl-punct">:</span> <span class="hl-str">&quot;0.1&quot;</span>'));
  assert.ok(html.includes('<span class="hl-line is-err">'));
  assert.ok(html.includes('<span class="hl-line is-selected">'));
  assert.ok(html.includes('<span class="hl-str">&quot;#2563EB&quot;</span>'), 'hex color inside quotes must not become comment');
  assert.ok(html.includes('<span class="hl-num">4.5</span>'));
  assert.ok(html.includes('<span class="hl-bool">true</span>'));
  assert.ok(html.includes('<span class="hl-bool">null</span>'));
  // Reverse XSS check: raw script/img tags must never survive unescaped.
  assert.ok(!html.includes('<script>'), 'XSS <script> must be escaped');
  assert.ok(!html.includes('<img'), 'XSS <img> must be escaped');
  assert.ok(html.includes('&lt;script&gt;alert(1)&lt;/script&gt;'));
  // Character-for-character alignment invariant (trailing empty line space allowed).
  assert.equal(stripHtmlTags(html).replace(/ $/, ''), yaml);

  const json = JSON.stringify(
    {
      version: '0.1',
      meta: { slug: 'json-demo', title: 'A <B> & "C"' },
      count: -42.5,
      ok: true,
      empty: null,
    },
    null,
    2,
  );
  assert.equal(detectHighlightFormat(json), 'json');
  const jsonHtml = highlightIrHtml(json, { errorLine: 3 });
  assert.ok(jsonHtml.includes('<span class="hl-key">&quot;version&quot;</span>'));
  assert.ok(jsonHtml.includes('<span class="hl-str">&quot;0.1&quot;</span>'));
  assert.ok(jsonHtml.includes('<span class="hl-num">-42.5</span>'));
  assert.ok(jsonHtml.includes('<span class="hl-bool">true</span>'));
  assert.ok(jsonHtml.includes('<span class="hl-bool">null</span>'));
  assert.ok(jsonHtml.includes('<span class="hl-line is-err">'));
  assert.equal(stripHtmlTags(jsonHtml), json);
}

// 2. All golden YAML fixtures preserve exact character alignment and valid slugs.
{
  const fixturesDir = path.join(repoRoot, 'fixtures');
  const yamlFiles = fs
    .readdirSync(fixturesDir)
    .filter((f) => f.endsWith('.specdraw.yaml'))
    .sort();
  assert.ok(yamlFiles.length >= 10, `Expected >= 10 golden YAML fixtures, found ${yamlFiles.length}`);

  for (const file of yamlFiles) {
    const src = fs.readFileSync(path.join(fixturesDir, file), 'utf8');
    const html = highlightIrHtml(src);
    assert.equal(
      stripHtmlTags(html).replace(/ $/, ''),
      src,
      `${file}: highlighted IR text must match source character-for-character`,
    );
    const slug = extractDocumentSlug(src);
    assert.ok(slug && slug.length > 0, `${file}: must extract meta.slug`);
  }
}

// 3. All 8 Mermaid fixtures highlight cleanly with character-exact alignment & dialect tokens.
{
  const mmdDir = path.join(repoRoot, 'fixtures', 'mermaid');
  const mmdFiles = fs
    .readdirSync(mmdDir)
    .filter((f) => f.endsWith('.mmd'))
    .sort();
  assert.ok(mmdFiles.length >= 7, `Expected >= 7 Mermaid fixtures, found ${mmdFiles.length}`);

  for (const file of mmdFiles) {
    const src = fs.readFileSync(path.join(mmdDir, file), 'utf8');
    const html = highlightMermaidHtml(src, { errorLine: 2 });
    assert.ok(html.includes('<span class="hl-line is-err">'), `${file}: must mark error line`);
    assert.equal(
      stripHtmlTags(html).replace(/ $/, ''),
      src,
      `${file}: highlighted Mermaid text must match source character-for-character`,
    );
  }

  const flowHtml = highlightMermaidHtml('flowchart TB\n  %% note\n  a([Start <X>]) ==>|OK| b[End]\n  style a fill:#dcfce7,stroke-width:2px');
  assert.ok(flowHtml.includes('<span class="hl-key">flowchart</span>'));
  assert.ok(flowHtml.includes('<span class="hl-bool">TB</span>'));
  assert.ok(flowHtml.includes('<span class="hl-comment">%% note</span>'));
  assert.ok(flowHtml.includes('<span class="hl-num">==&gt;</span>'));
  assert.ok(flowHtml.includes('<span class="hl-str">#dcfce7</span>'));
  assert.ok(!flowHtml.includes('<X>'), 'Mermaid XSS/angle brackets must be escaped');

  const erHtml = highlightMermaidHtml('erDiagram\n  USERS {\n    uuid id PK\n  }\n  USERS ||--o{ ORDERS : places');
  assert.ok(erHtml.includes('<span class="hl-key">uuid</span>'));
  assert.ok(erHtml.includes('<span class="hl-bool">PK</span>'));
  assert.ok(erHtml.includes('<span class="hl-num">||--o{</span>'));
  assert.ok(erHtml.includes('<span class="hl-str">places</span>'));

  const ganttHtml = highlightMermaidHtml('gantt\n  section Core\n  Build :crit, active, b1, after a1, 10d');
  assert.ok(ganttHtml.includes('<span class="hl-key">gantt</span>'));
  assert.ok(ganttHtml.includes('<span class="hl-key">section</span>'));
  assert.ok(ganttHtml.includes('<span class="hl-bool">crit</span>'));
  assert.ok(ganttHtml.includes('<span class="hl-key">after</span>'));
  assert.equal(highlightMermaidHtml(''), '');
}

// 4. Gutter HTML, error line extraction, entity locator, and slug sanitization.
{
  const gutter = renderGutterHtml('a\nb\nc', { errorLine: 2, selectedRange: [2, 3] });
  assert.ok(gutter.includes('<div class="hl-ln">1</div>'));
  assert.ok(gutter.includes('<div class="hl-ln is-err">2</div>'));
  assert.ok(gutter.includes('<div class="hl-ln is-selected">3</div>'));

  assert.equal(extractErrorLine('YAML parse error: invalid type at line 18, column 5'), 18);
  assert.equal(extractErrorLine([{ message: 'JSON parse error at line 7 column 12' }]), 7);
  assert.equal(extractErrorLine('no line here'), null);

  const sampleYaml = [
    'version: "0.1"',
    'meta:',
    '  slug: " ../unsafe/slug name! "',
    '  title: Demo',
    'diagram:',
    '  kind: flowchart',
    '  nodes:',
    '    - id: start',
    '      label: Start',
    '    - id: auth',
    '      label: Auth',
    '  edges:',
    '    - from: start',
    '      to: auth',
    '      label: OK',
    'overrides:',
    '  nodes:',
    '    start:',
    '      dx: 16',
  ].join('\n');

  assert.equal(extractDocumentSlug(sampleYaml), 'unsafe-slug-name');
  assert.deepEqual(locateEntityLineRange(sampleYaml, 'start', 'node'), [8, 9]);
  assert.deepEqual(locateEntityLineRange(sampleYaml, 'start->auth', 'edge'), [13, 15]);

  const sampleJson = JSON.stringify(
    {
      version: '0.1',
      meta: { slug: 'billing-er' },
      diagram: {
        kind: 'er',
        entities: [{ id: 'orders', label: 'Orders' }],
      },
      overrides: { nodes: { orders: { dx: 12 } } },
    },
    null,
    2,
  );
  assert.equal(extractDocumentSlug(sampleJson), 'billing-er');
  const jsonRange = locateEntityLineRange(sampleJson, 'orders', 'node');
  assert.ok(jsonRange && jsonRange[0] < sampleJson.split('\n').findIndex((l) => l.includes('"overrides"')) + 1);
}

// 5. Keyboard indentation helpers (Tab, Shift+Tab, Enter auto-indent).
{
  const single = applyTabIndent('nodes:', 0, 0, false);
  assert.equal(single.value, '  nodes:');
  assert.equal(single.selectionStart, 2);

  const multi = applyTabIndent('a: 1\nb: 2\nc: 3', 0, 9, false);
  assert.equal(multi.value, '  a: 1\n  b: 2\nc: 3');

  const dedent = applyTabIndent('  a: 1\n  b: 2\nc: 3', 2, 11, true);
  assert.equal(dedent.value, 'a: 1\nb: 2\nc: 3');

  const enterColon = applyEnterIndent('  meta:', 7, 7);
  assert.equal(enterColon.value, '  meta:\n    ');
  assert.equal(enterColon.selectionStart, 12);

  const enterPlain = applyEnterIndent('  slug: demo', 12, 12);
  assert.equal(enterPlain.value, '  slug: demo\n  ');
}

// 6. Bilingual EN / ZH i18n parity check.
{
  const enKeys = Object.keys(MESSAGES.en).sort();
  const zhKeys = Object.keys(MESSAGES.zh).sort();
  assert.deepEqual(zhKeys, enKeys, 'EN and ZH message tables must have identical keys');
  for (const locale of LOCALES) {
    for (const key of enKeys) {
      assert.ok(
        typeof MESSAGES[locale][key] === 'string' && MESSAGES[locale][key].length > 0,
        `Missing or empty i18n string: ${locale}.${key}`,
      );
    }
  }
  assert.equal(detectInitialLocale('zh', 'en-US'), 'zh');
  assert.equal(detectInitialLocale(null, 'zh-CN'), 'zh');
  assert.equal(detectInitialLocale(null, 'en-US'), 'en');
  assert.equal(t('zh', 'wasmLatency', { ms: '4.2' }), 'WASM 4.2 ms');
  assert.equal(t('en', 'passBadge', { warn: 0 }), 'PASS · 0 errors (0 warn)');
}

// 7. Modularized Playground HTML, CSS, and JS modules maintain CSP and feature contracts.
{
  const html = fs.readFileSync(path.join(repoRoot, 'playground', 'index.html'), 'utf8');
  const css = fs.readFileSync(path.join(repoRoot, 'playground', 'playground.css'), 'utf8');
  const appJs = fs.readFileSync(path.join(repoRoot, 'playground', 'app.mjs'), 'utf8');
  const samplesJs = fs.readFileSync(path.join(repoRoot, 'playground', 'samples.mjs'), 'utf8');
  assert.ok(
    html.split('\n').length < 400,
    'playground/index.html must stay modularized (< 400 lines)',
  );
  assert.ok(html.includes('href="./playground.css"'), 'HTML must link external playground.css');
  assert.ok(html.includes('src="./theme-init.js"'), 'HTML must load external theme-init.js');
  assert.ok(html.includes('src="./app.mjs"'), 'HTML must load external ES module app.mjs');
  assert.ok(!html.includes('<style>'), 'HTML must not inline monolithic CSS');
  assert.ok(!appJs.includes('eval(') && !appJs.includes('new Function('), 'zero unsafe-eval');
  assert.ok(
    html.includes('value="arch-cloud-ai-icons.specdraw.yaml"'),
    'Playground preset selector must expose arch-cloud-ai-icons.specdraw.yaml',
  );
  assert.ok(html.includes('id="mmd-sample-sql"'), 'Import dialog must include SQL DDL preset');
  assert.ok(html.includes('id="mmd-sample-prisma"'), 'Import dialog must include Prisma preset');
  assert.ok(html.includes('id="mmd-sample-compose"'), 'Import dialog must include Compose preset');
  assert.ok(html.includes('id="mmd-sample-cargo"'), 'Import dialog must include Cargo.toml preset');
  assert.ok(html.includes('id="mmd-sample-terraform"'), 'Import dialog must include Terraform preset');
  assert.ok(html.includes('id="mmd-sample-gha"'), 'Import dialog must include GitHub Actions preset');
  assert.ok(html.includes('id="mmd-sample-openapi"'), 'Import dialog must include OpenAPI preset');
  assert.ok(html.includes('id="import-target-c4"'), 'Import dialog must expose C4 target radio');
  assert.ok(
    html.includes('id="import-target-sequence"'),
    'Import dialog must expose Sequence target radio',
  );
  assert.ok(
    css.includes('overscroll-behavior: contain'),
    'Modal dialog CSS must include overscroll containment',
  );
  assert.ok(html.includes('id="tab-diff"'), 'Playground must expose accessible Diff mode tab');
  assert.ok(html.includes('id="panel-diff"'), 'Playground must expose Diff tabpanel');
  assert.ok(html.includes('id="diff-old-input"'), 'Playground Diff mode must include Base IR editor');
  assert.ok(html.includes('id="diff-new-input"'), 'Playground Diff mode must include Target IR editor');
  assert.ok(appJs.includes('wasm.wasm_diff('), 'Playground Diff mode must call zero-backend wasm_diff');
  assert.ok(appJs.includes('applyInitialQueryParams'), 'Playground must support ?preset/&mode deep links');
  assert.ok(samplesJs.includes('export const DIFF_DEMO_OLD'), 'samples.mjs must export DIFF_DEMO_OLD');
  assert.ok(
    html.includes('aria-selected="true"'),
    'Playground mode tabs must declare initial aria-selected state in HTML',
  );
}

console.log('highlight_test.mjs: all syntax highlight, locator, indent, XSS, and i18n tests passed!');
