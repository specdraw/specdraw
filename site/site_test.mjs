// Static site assembly, CSP, accessibility, and Cloudflare/GitHub Pages workflow verification.
// Run with: node site/site_test.mjs

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { decodeShareHash } from '../playground/share.mjs';
import { DIAGRAM_KINDS, TEMPLATE_CATALOG } from './templates-catalog.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, '..');

function run(cmd, args) {
  return execFileSync(cmd, args, {
    cwd: ROOT,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  });
}

function assertNoInlineScripts(html, label) {
  const scriptTags = html.match(/<script\b[^>]*>/g) || [];
  assert.ok(scriptTags.length >= 2, `Expected external scripts in ${label}`);
  for (const tag of scriptTags) {
    assert.match(tag, /\bsrc=/, `Inline <script> forbidden for strict CSP in ${label}: ${tag}`);
  }
}

function assertRelativeAssetsExist(html, baseDir, label) {
  const relRefs = [...html.matchAll(/(?:src|href)="((?:\.\.?\/)+[^"?#]*)"/g)].map((m) => m[1]);
  for (const ref of relRefs) {
    const clean = ref.split('#')[0].split('?')[0];
    if (!clean) continue;
    const resolved = path.resolve(baseDir, clean);
    const exists =
      fs.existsSync(resolved) ||
      (clean.endsWith('/') && fs.existsSync(path.join(resolved, 'index.html')));
    assert.ok(exists, `Broken relative asset reference in ${label}: ${ref}`);
  }
  return relRefs;
}

function assertLiveCheckoutWiring(html, js) {
  const blockMatch = js.match(/const CHECKOUT_URLS = \{([\s\S]*?)\};/);
  assert.ok(blockMatch, 'Missing CHECKOUT_URLS block in landing.mjs');
  const supporterMatch = blockMatch[1].match(/\bsupporter:\s*'(https:\/\/www\.creem\.io\/product\/prod_[A-Za-z0-9]+)'/);
  const proMatch = blockMatch[1].match(/\bpro:\s*'(https:\/\/www\.creem\.io\/product\/prod_[A-Za-z0-9]+)'/);
  assert.ok(supporterMatch, 'CHECKOUT_URLS.supporter must be a live Creem product URL');
  assert.ok(proMatch, 'CHECKOUT_URLS.pro must be a live Creem product URL');
  assert.notEqual(supporterMatch[1], proMatch[1], 'Supporter and Pro Checkout URLs must be distinct');

  for (const [tier, expectedUrl] of [
    ['supporter', supporterMatch[1]],
    ['pro', proMatch[1]],
  ]) {
    const anchorRe = new RegExp(`<a\\b[^>]*data-pack-cta="${tier}"[^>]*>`, 's');
    const anchorMatch = html.match(anchorRe);
    assert.ok(anchorMatch, `Missing static anchor for data-pack-cta="${tier}"`);
    const tag = anchorMatch[0];
    assert.ok(tag.includes(`href="${expectedUrl}"`), `Static HTML href mismatch for ${tier}: expected ${expectedUrl}`);
    assert.match(tag, /\btarget="_blank"/, `Static HTML ${tier} CTA must open in a new tab`);
    assert.match(tag, /\brel="noopener noreferrer"/, `Static HTML ${tier} CTA must set rel="noopener noreferrer"`);
  }
}

function assertHeaderXLink(html, label) {
  const headerMatch = html.match(/<header\b[^>]*>([\s\S]*?)<\/header>/);
  assert.ok(headerMatch, `Missing <header> landmark in ${label}`);
  const linkMatch = headerMatch[1].match(/<a\b[^>]*href="https:\/\/x\.com\/specdraw"[^>]*>([\s\S]*?)<\/a>/);
  assert.ok(linkMatch, `Missing header X (@specdraw) link in ${label}`);
  assert.match(linkMatch[0], /\btarget="_blank"/, `Header X link in ${label} must open in a new tab`);
  assert.match(linkMatch[0], /\brel="noopener noreferrer"/, `Header X link in ${label} must set rel="noopener noreferrer"`);
  assert.match(linkMatch[0], /\baria-label="X \(@specdraw\)"/, `Header X icon link in ${label} must share accessible name "X (@specdraw)"`);
  assert.match(linkMatch[1], /<svg\b[^>]*aria-hidden="true"/, `Decorative X <svg> in ${label} must set aria-hidden="true"`);
}

function assertNoThirdPartyTrackers(html, label) {
  const forbiddenTrackers = [
    /googletagmanager\.com/i,
    /google-analytics\.com/i,
    /plausible\.io/i,
    /posthog\.com/i,
    /cdn\.segment\.com/i,
    /mixpanel\.com/i,
    /clarity\.ms/i,
    /hotjar\.com/i,
    /umami\.is/i,
  ];
  for (const re of forbiddenTrackers) {
    assert.doesNotMatch(html, re, `Third-party tracker forbidden in ${label}: ${re}`);
  }
}

function assertUniqueSectionLinkNames(sectionHtml, label) {
  const links = [...sectionHtml.matchAll(/<a\b([^>]*)>([\s\S]*?)<\/a>/g)];
  assert.ok(links.length > 0, `Expected hyperlinks inside ${label}`);
  const seenByName = new Map();
  for (const [, attrs, inner] of links) {
    const hrefMatch = attrs.match(/\bhref="([^"]+)"/);
    assert.ok(hrefMatch, `Anchor missing href in ${label}`);
    const href = hrefMatch[1];
    const ariaLabel = attrs.match(/\baria-label="([^"]+)"/)?.[1];
    const accName = (ariaLabel || inner.replace(/<[^>]+>/g, ' '))
      .replace(/&amp;/g, '&')
      .replace(/\s+/g, ' ')
      .trim();
    assert.ok(accName.length > 0, `Anchor has empty accessible name in ${label}: ${href}`);
    const prevHref = seenByName.get(accName);
    if (prevHref && prevHref !== href) {
      assert.fail(
        `Duplicate accessible link name "${accName}" points to different hrefs in ${label}: ${prevHref} vs ${href}`,
      );
    }
    seenByName.set(accName, href);
  }
}

// 0. Reverse verification (red-path): confirm CSP, link, and checkout validators reject violations.
{
  assert.throws(
    () => assertNoInlineScripts('<script>alert(1)</script><script src="./a.js"></script>', 'inline-fixture'),
    /Inline <script> forbidden/,
    'CSP validator must reject inline <script> tags',
  );
  assert.throws(
    () => assertRelativeAssetsExist('<a href="./does-not-exist.html">bad</a>', ROOT, 'broken-link-fixture'),
    /Broken relative asset reference/,
    'Relative asset validator must reject broken links',
  );
  assert.throws(
    () =>
      assertLiveCheckoutWiring(
        '<a data-pack-cta="supporter" href="mailto:x@y.dev"></a>',
        "const CHECKOUT_URLS = { supporter: '', pro: '' };",
      ),
    /must be a live Creem product URL/,
    'Checkout validator must reject empty CHECKOUT_URLS',
  );
  assert.throws(
    () =>
      assertLiveCheckoutWiring(
        '<a data-pack-cta="supporter" href="https://www.creem.io/product/prod_AAA" target="_blank" rel="noopener noreferrer"></a>'
          + '<a data-pack-cta="pro" href="https://www.creem.io/product/prod_BBB" target="_blank" rel="noopener noreferrer"></a>',
        "const CHECKOUT_URLS = { supporter: 'https://www.creem.io/product/prod_AAA', pro: 'https://www.creem.io/product/prod_AAA' };",
      ),
    /must be distinct/,
    'Checkout validator must reject duplicate Creem product URLs',
  );
  assert.throws(
    () =>
      assertLiveCheckoutWiring(
        '<a data-pack-cta="supporter" href="https://www.creem.io/product/prod_WRONG" target="_blank" rel="noopener noreferrer"></a>'
          + '<a data-pack-cta="pro" href="https://www.creem.io/product/prod_BBB" target="_blank" rel="noopener noreferrer"></a>',
        "const CHECKOUT_URLS = { supporter: 'https://www.creem.io/product/prod_AAA', pro: 'https://www.creem.io/product/prod_BBB' };",
      ),
    /Static HTML href mismatch/,
    'Checkout validator must reject mismatched HTML and JS checkout URLs',
  );
  assert.throws(
    () => assertHeaderXLink('<header><a href="https://github.com/specdraw/specdraw">GitHub</a></header>', 'missing-x-fixture'),
    /Missing header X \(@specdraw\) link/,
    'Header X validator must reject headers missing X link',
  );
  assert.throws(
    () => assertHeaderXLink('<header><a href="https://x.com/specdraw" target="_blank" rel="noopener noreferrer"><svg></svg></a></header>', 'unlabeled-x-fixture'),
    /must share accessible name/,
    'Header X validator must reject icon-only X link missing aria-label',
  );
  assert.throws(
    () => assertNoThirdPartyTrackers('<script src="https://plausible.io/js/script.js"></script>', 'tracker-fixture'),
    /Third-party tracker forbidden/,
    'Tracker validator must reject third-party analytics scripts',
  );
  assert.throws(
    () =>
      assertUniqueSectionLinkNames(
        '<a href="mailto:a@b.dev?subject=One">Email Inquiry</a><a href="mailto:a@b.dev?subject=Two">Email Inquiry</a>',
        'duplicate-link-name-fixture',
      ),
    /Duplicate accessible link name/,
    'Accessible link validator must reject identical link text pointing to different hrefs',
  );
}

// 1. Verify site HTML/CSS/JS invariants (zero inline JS, zero unsafe-eval, accessible tabs, dark-mode-toggle, legal pages).
{
  const html = fs.readFileSync(path.join(ROOT, 'site', 'index.html'), 'utf8');
  const termsHtml = fs.readFileSync(path.join(ROOT, 'site', 'terms.html'), 'utf8');
  const privacyHtml = fs.readFileSync(path.join(ROOT, 'site', 'privacy.html'), 'utf8');
  const css = fs.readFileSync(path.join(ROOT, 'site', 'landing.css'), 'utf8');
  const js = fs.readFileSync(path.join(ROOT, 'site', 'landing.mjs'), 'utf8');
  const redirectJs = fs.readFileSync(path.join(ROOT, 'site', 'hash-redirect.js'), 'utf8');

  // Strict CSP & zero-tracking invariants across landing & legal pages.
  assertNoInlineScripts(html, 'site/index.html');
  assertNoInlineScripts(termsHtml, 'site/terms.html');
  assertNoInlineScripts(privacyHtml, 'site/privacy.html');
  assertNoThirdPartyTrackers(html, 'site/index.html');
  assertNoThirdPartyTrackers(termsHtml, 'site/terms.html');
  assertNoThirdPartyTrackers(privacyHtml, 'site/privacy.html');
  assert.ok(!js.includes('eval(') && !js.includes('new Function('), 'zero unsafe-eval in landing.mjs');
  assert.match(redirectJs, /#v=1&/, 'hash-redirect.js must preserve legacy #v=1& share links');
  assert.match(redirectJs, /\.\/playground\//, 'hash-redirect.js must forward to ./playground/');

  // Zero-tracking Enterprise & Integrations intake section invariants.
  const entSectionMatch = html.match(/<section id="enterprise"[\s\S]*?<\/section>/);
  assert.ok(entSectionMatch, 'index.html must expose zero-tracking #enterprise intake section');
  const entSection = entSectionMatch[0];
  assert.doesNotMatch(entSection, /<form\b[^>]*action="http/i, '#enterprise must not post to external tracking backends');
  assert.match(entSection, /Confluence Cloud Forge Macro/);
  assert.match(entSection, /SpecDraw Slides/);
  assert.match(entSection, /SpecDraw Cloud/);
  assert.match(entSection, /Custom Brand Themes &amp; Private Icon Kits/);
  assert.match(entSection, /template=integration_request\.yml/);
  assert.match(entSection, /mailto:support@specdraw\.dev\?subject=/);
  assert.match(entSection, /docs\/open-core-and-dsl-assessment\.md/);
  assert.match(entSection, /docs\/ecosystem-integrations\.md/);
  assertUniqueSectionLinkNames(entSection, 'site/index.html#enterprise');
  assert.match(html, /href="#enterprise"/, 'index.html footer must link to #enterprise');
  assert.match(css, /\.enterprise-card\s*\{[\s\S]*?grid-template-rows:\s*subgrid/, 'landing.css must align enterprise cards via subgrid');
  assert.match(css, /\.visually-hidden:where\(:not\(:focus-within, :active\)\)/, 'landing.css must provide accessible visually-hidden utility');

  // Compliance invariants: support email, terms + 14-day refund policy, privacy policy, public USD pricing, EN/ZH support.
  assert.match(html, /href="#pricing"/, 'index.html must link to #pricing');
  assert.match(html, /id="pricing"/, 'index.html must expose public non-login #pricing section');
  assert.match(html, /\$0/, 'index.html pricing must show $0 MIT Open-Source Core');
  assert.match(html, /\$9/, 'index.html pricing must show $9 Supporter Pack');
  assert.match(html, /\$19/, 'index.html pricing must show $19 Pro Template & Theme Pack');
  assert.match(html, /data-pack-cta="supporter"/);
  assert.match(html, /data-pack-cta="pro"/);
  assertLiveCheckoutWiring(html, js);
  assert.match(html, /<dialog id="pack-dialog"/, 'index.html must include native <dialog> for pack manifest');
  assert.match(html, /<details name="pricing-faq">/, 'index.html must include native <details> pricing FAQ');
  assert.match(css, /grid-template-rows:\s*subgrid/, 'landing.css must align pricing card tracks with subgrid');
  assert.match(html, /href="\.\/terms\.html"/, 'index.html footer must link to ./terms.html');
  assert.match(html, /href="\.\/privacy\.html"/, 'index.html footer must link to ./privacy.html');
  assert.match(html, /href="mailto:support@specdraw\.dev"/, 'index.html footer must expose support@specdraw.dev');
  assert.match(termsHtml, /href="\.\/#pricing"/, 'terms.html must link back to ./#pricing');
  assert.match(privacyHtml, /href="\.\/#pricing"/, 'privacy.html must link back to ./#pricing');
  assert.match(termsHtml, /id="refunds"/, 'terms.html must expose #refunds anchor');
  assert.match(termsHtml, /14 calendar days/, 'terms.html must state 14-day refund window');
  assert.match(termsHtml, /MIT License/, 'terms.html must clarify MIT core vs paid digital packs');
  assert.match(termsHtml, /Creem/, 'terms.html must disclose Creem Merchant of Record');
  assert.match(termsHtml, /mailto:support@specdraw\.dev/, 'terms.html must expose support@specdraw.dev');
  assert.match(termsHtml, /data-lang="en"/);
  assert.match(termsHtml, /data-lang="zh"/);
  assert.match(privacyHtml, /zero telemetry/i, 'privacy.html must state local-first zero telemetry');
  assert.match(privacyHtml, /Creem/, 'privacy.html must disclose Creem payment processing');
  assert.match(privacyHtml, /mailto:support@specdraw\.dev/, 'privacy.html must expose support@specdraw.dev');
  assert.match(privacyHtml, /data-lang="en"/);
  assert.match(privacyHtml, /data-lang="zh"/);

  // Zero unfinished placeholder wording across landing & legal pages (Creem underwriting hygiene).
  for (const [name, text] of [
    ['site/index.html', html],
    ['site/terms.html', termsHtml],
    ['site/privacy.html', privacyHtml],
    ['site/landing.mjs', js],
  ]) {
    assert.doesNotMatch(text, /\bcoming soon\b/i, `Unfinished placeholder forbidden in ${name}`);
    assert.doesNotMatch(text, /\bunder construction\b/i, `Unfinished placeholder forbidden in ${name}`);
  }

  // Verify every `data-i18n` key across landing & legal pages exists in both EN and ZH dictionaries.
  const messagesMatch = js.match(/const MESSAGES = \{([\s\S]*?)\n\};/);
  assert.ok(messagesMatch, 'Could not locate MESSAGES object in landing.mjs');
  const enBlock = messagesMatch[1].match(/\n  en:\s*\{([\s\S]*?)\n  \},\n  zh:\s*\{/);
  const zhBlock = messagesMatch[1].match(/\n  zh:\s*\{([\s\S]*?)\n  \},/);
  assert.ok(enBlock && zhBlock, 'Could not locate EN/ZH blocks inside MESSAGES');
  function assertI18nKeysPresent(doc, name) {
    const keys = [
      ...new Set([
        ...[...doc.matchAll(/data-i18n="([^"]+)"/g)].map((m) => m[1]),
        ...[...doc.matchAll(/data-i18n-placeholder="([^"]+)"/g)].map((m) => m[1]),
      ]),
    ];
    assert.ok(keys.length > 0, `Expected data-i18n keys in ${name}`);
    for (const key of keys) {
      const keyRe = new RegExp(`\\b${key}\\s*:`);
      assert.match(enBlock[1], keyRe, `Missing EN i18n key '${key}' referenced by ${name}`);
      assert.match(zhBlock[1], keyRe, `Missing ZH i18n key '${key}' referenced by ${name}`);
    }
  }
  for (const [name, doc] of [
    ['site/index.html', html],
    ['site/terms.html', termsHtml],
    ['site/privacy.html', privacyHtml],
  ]) {
    assertI18nKeysPresent(doc, name);
  }

  // Verify digital pack builder script syntax & existence.
  run('node', ['--check', path.join(ROOT, 'scripts', 'package-digital-packs.mjs')]);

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
  assertHeaderXLink(html, 'site/index.html');
  assertHeaderXLink(termsHtml, 'site/terms.html');
  assertHeaderXLink(privacyHtml, 'site/privacy.html');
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
      'terms.html',
      'privacy.html',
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

    // Every relative ./* src/href in index.html, terms.html, and privacy.html must resolve in _site.
    const builtHtml = fs.readFileSync(path.join(tmpSite, 'index.html'), 'utf8');
    const relRefs = assertRelativeAssetsExist(builtHtml, tmpSite, 'site/index.html');
    assert.ok(relRefs.length >= 18, `Expected >= 18 relative asset links, got ${relRefs.length}`);
    assertRelativeAssetsExist(fs.readFileSync(path.join(tmpSite, 'terms.html'), 'utf8'), tmpSite, 'site/terms.html');
    assertRelativeAssetsExist(fs.readFileSync(path.join(tmpSite, 'privacy.html'), 'utf8'), tmpSite, 'site/privacy.html');

    // Playground HTML also must have zero inline <script> blocks and absolute OG/Twitter metadata.
    const pgHtml = fs.readFileSync(path.join(tmpSite, 'playground', 'index.html'), 'utf8');
    for (const tag of pgHtml.match(/<script\b[^>]*>/g) || []) {
      assert.match(tag, /\bsrc=/, `Inline <script> forbidden in playground/index.html: ${tag}`);
    }
    assert.match(pgHtml, /<meta name="twitter:site" content="@specdraw"/);
    assertHeaderXLink(pgHtml, 'playground/index.html');
    assert.match(pgHtml, /<meta property="og:image" content="https:\/\/specdraw\.dev\/specdraw-og\.png"/);

    // Templates SEO gallery (`/templates/` + 24 detail pages + sitemap.xml + robots.txt).
    assert.ok(TEMPLATE_CATALOG.length >= 20 && TEMPLATE_CATALOG.length <= 30, `Expected 20-30 templates, got ${TEMPLATE_CATALOG.length}`);
    for (const kind of DIAGRAM_KINDS) {
      assert.ok(
        TEMPLATE_CATALOG.some((t) => t.kind === kind.id),
        `Template catalog must cover diagram kind '${kind.id}'`,
      );
    }

    const tplDir = path.join(tmpSite, 'templates');
    const tplIndexHtml = fs.readFileSync(path.join(tplDir, 'index.html'), 'utf8');
    assertNoInlineScripts(tplIndexHtml, 'templates/index.html');
    assertHeaderXLink(tplIndexHtml, 'templates/index.html');
    assertRelativeAssetsExist(tplIndexHtml, tplDir, 'templates/index.html');
    assert.match(tplIndexHtml, /<link rel="canonical" href="https:\/\/specdraw\.dev\/templates\/"/);
    assert.match(tplIndexHtml, /id="tpl-search"/);
    assert.match(tplIndexHtml, /data-tpl-filter="all"/);

    const jsSrc = fs.readFileSync(path.join(ROOT, 'site', 'landing.mjs'), 'utf8');
    const msgMatch = jsSrc.match(/const MESSAGES = \{([\s\S]*?)\n\};/);
    const enDict = msgMatch[1].match(/\n  en:\s*\{([\s\S]*?)\n  \},\n  zh:\s*\{/)[1];
    const zhDict = msgMatch[1].match(/\n  zh:\s*\{([\s\S]*?)\n  \},/)[1];
    const checkDocI18n = (doc, label) => {
      const keys = [
        ...new Set([
          ...[...doc.matchAll(/data-i18n="([^"]+)"/g)].map((m) => m[1]),
          ...[...doc.matchAll(/data-i18n-placeholder="([^"]+)"/g)].map((m) => m[1]),
        ]),
      ];
      for (const k of keys) {
        const re = new RegExp(`\\b${k}\\s*:`);
        assert.match(enDict, re, `Missing EN i18n key '${k}' in ${label}`);
        assert.match(zhDict, re, `Missing ZH i18n key '${k}' in ${label}`);
      }
    };
    checkDocI18n(tplIndexHtml, 'templates/index.html');

    const sitemapXml = fs.readFileSync(path.join(tmpSite, 'sitemap.xml'), 'utf8');
    const robotsTxt = fs.readFileSync(path.join(tmpSite, 'robots.txt'), 'utf8');
    assert.match(robotsTxt, /Sitemap: https:\/\/specdraw\.dev\/sitemap\.xml/);
    assert.ok(sitemapXml.includes('<loc>https://specdraw.dev/templates/</loc>'));

    for (const entry of TEMPLATE_CATALOG) {
      const slugDir = path.join(tplDir, entry.slug);
      const detailHtml = fs.readFileSync(path.join(slugDir, 'index.html'), 'utf8');
      const lightSvg = fs.readFileSync(path.join(slugDir, 'preview-light.svg'), 'utf8');
      const darkSvg = fs.readFileSync(path.join(slugDir, 'preview-dark.svg'), 'utf8');
      const yamlOut = fs.readFileSync(path.join(slugDir, 'template.specdraw.yaml'), 'utf8');

      assertNoInlineScripts(detailHtml, `templates/${entry.slug}/index.html`);
      assertHeaderXLink(detailHtml, `templates/${entry.slug}/index.html`);
      assertRelativeAssetsExist(detailHtml, slugDir, `templates/${entry.slug}/index.html`);
      checkDocI18n(detailHtml, `templates/${entry.slug}/index.html`);
      assert.ok(detailHtml.includes(`https://specdraw.dev/templates/${entry.slug}/`), `Missing canonical URL for ${entry.slug}`);
      assert.ok(sitemapXml.includes(`<loc>https://specdraw.dev/templates/${entry.slug}/</loc>`), `Missing sitemap entry for ${entry.slug}`);

      assert.ok(lightSvg.startsWith('<svg '), `Invalid light SVG for ${entry.slug}`);
      assert.ok(darkSvg.startsWith('<svg '), `Invalid dark SVG for ${entry.slug}`);
      assert.ok(!lightSvg.includes('<foreignObject'), `Light SVG contains <foreignObject> for ${entry.slug}`);
      assert.ok(!darkSvg.includes('<foreignObject'), `Dark SVG contains <foreignObject> for ${entry.slug}`);

      // Verify pre-encoded Playground share link decodes losslessly back to exact YAML.
      const playMatch = detailHtml.match(/href="\.\.\/\.\.\/playground\/(#v=1&[^"]+)"/);
      assert.ok(playMatch, `Missing Playground share hash link for ${entry.slug}`);
      const decoded = await decodeShareHash(playMatch[1].replace(/&amp;/g, '&'));
      assert.equal(decoded.ok, true, `Playground hash failed decoding for ${entry.slug}: ${decoded.error}`);
      assert.equal(decoded.source, yamlOut, `Decoded Playground source mismatch for ${entry.slug}`);
    }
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

  // Validate .github/FUNDING.yml points to the transparent #pricing page.
  const fundingYmlPath = path.join(ROOT, '.github', 'FUNDING.yml');
  const fundingYml = fs.readFileSync(fundingYmlPath, 'utf8');
  assert.match(fundingYml, /https:\/\/specdraw\.dev\/#pricing/);
  try {
    run('ruby', ['--disable-gems', '-ryaml', '-e', 'YAML.load_file(ARGV[0])', fundingYmlPath]);
  } catch (err) {
    if (err.code !== 'ENOENT') {
      throw new Error(`YAML parse failed for FUNDING.yml: ${err.stderr || err.message}`);
    }
  }

  // Validate .github/ISSUE_TEMPLATE/integration_request.yml and config.yml YAML & required tracks.
  const intakeTplPath = path.join(ROOT, '.github', 'ISSUE_TEMPLATE', 'integration_request.yml');
  const intakeTpl = fs.readFileSync(intakeTplPath, 'utf8');
  assert.match(intakeTpl, /labels:\s*\["integration-request"\]/);
  assert.match(intakeTpl, /Confluence Cloud Forge Macro/);
  assert.match(intakeTpl, /SpecDraw Slides/);
  assert.match(intakeTpl, /SpecDraw Cloud/);
  assert.match(intakeTpl, /Custom Brand Themes & Private SVG Icon Kits/);
  const issueConfigPath = path.join(ROOT, '.github', 'ISSUE_TEMPLATE', 'config.yml');
  const issueConfig = fs.readFileSync(issueConfigPath, 'utf8');
  assert.match(issueConfig, /https:\/\/specdraw\.dev\/#enterprise/);
  for (const ymlPath of [intakeTplPath, issueConfigPath]) {
    try {
      run('ruby', ['--disable-gems', '-ryaml', '-e', 'YAML.load_file(ARGV[0])', ymlPath]);
    } catch (err) {
      if (err.code !== 'ENOENT') {
        throw new Error(`YAML parse failed for ${ymlPath}: ${err.stderr || err.message}`);
      }
    }
  }
}

console.log('PASS: site/build-site.mjs, strict CSP headers, 9-kind gallery, and pages.yml checks passed!');
