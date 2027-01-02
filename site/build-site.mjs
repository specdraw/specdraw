#!/usr/bin/env node
// Deterministic static site assembler for https://specdraw.dev (Cloudflare Pages + GitHub Pages mirror).
// Assembles root landing page (`site/`), showcase SVGs (`docs/showcase/svg/`), brand assets,
// the zero-backend WASM Playground (`/playground/`), and the 24-template static SEO gallery
// (`/templates/` + `/templates/<slug>/` + `sitemap.xml` + `robots.txt`).

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { encodeShareHash } from '../playground/share.mjs';
import { DIAGRAM_KINDS, TEMPLATE_CATALOG } from './templates-catalog.mjs';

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

function escapeHtml(str) {
  return String(str)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

function themeModeCode(preset) {
  switch (preset) {
    case 'editorial-light':
      return 1;
    case 'editorial-dark':
      return 2;
    case 'blueprint':
      return 3;
    case 'academic':
      return 4;
    case 'sketch':
      return 5;
    default:
      return 1;
  }
}

async function createWasmRenderer(playgroundDist) {
  const wasmBytes = fs.readFileSync(path.join(playgroundDist, 'specdraw_core.wasm'));
  const instantiated = await WebAssembly.instantiate(wasmBytes, {});
  const raw = instantiated.instance.exports;
  const encoder = new TextEncoder();
  const decoder = new TextDecoder('utf-8');

  const fontsDir = path.join(playgroundDist, 'fonts');
  const fontFiles = fs
    .readdirSync(fontsDir)
    .filter((f) => /\.(ttf|otf)$/i.test(f))
    .sort();
  for (const file of fontFiles) {
    const bytes = fs.readFileSync(path.join(fontsDir, file));
    const ptr = raw.wasm_alloc(bytes.length);
    new Uint8Array(raw.memory.buffer, ptr, bytes.length).set(bytes);
    raw.wasm_load_font(ptr, bytes.length);
    raw.wasm_dealloc(ptr, bytes.length);
  }
  raw.wasm_init_engine();

  return {
    render(source, preset) {
      const bytes = encoder.encode(source);
      const ptr = raw.wasm_alloc(bytes.length);
      new Uint8Array(raw.memory.buffer, ptr, bytes.length).set(bytes);
      try {
        raw.wasm_render(ptr, bytes.length, themeModeCode(preset));
        const resPtr = raw.wasm_result_ptr();
        const resLen = raw.wasm_result_len();
        const jsonStr = decoder.decode(new Uint8Array(raw.memory.buffer, resPtr, resLen));
        return JSON.parse(jsonStr);
      } finally {
        raw.wasm_dealloc(ptr, bytes.length);
      }
    },
  };
}

function renderSiteHeader(prefix) {
  return `  <header class="site-header">
    <div class="container header-inner">
      <a class="brand-link" href="${prefix}">
        <img class="brand-mark" src="${prefix}specdraw-icon.svg" width="30" height="30" alt="" aria-hidden="true" />
        <span>Spec<span class="accent">Draw</span></span>
      </a>

      <nav class="site-nav" aria-label="Primary">
        <a href="${prefix}#gallery" data-i18n="navGallery">Gallery</a>
        <a href="${prefix}templates/" data-i18n="navTemplates">Templates</a>
        <a href="${prefix}#compare" data-i18n="navCompare">Why SpecDraw</a>
        <a href="${prefix}#install" data-i18n="navInstall">Install</a>
        <a href="${prefix}#pricing" data-i18n="navPricing">Pricing</a>
      </nav>

      <div class="header-actions">
        <button id="lang-btn" class="btn btn-ghost" type="button" aria-label="Switch language">中文</button>
        <button id="theme-btn" class="btn btn-ghost btn-icon" type="button" aria-label="Toggle color theme" title="Toggle color theme">
          <svg class="icon-sun" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/>
          </svg>
          <svg class="icon-moon" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/>
          </svg>
        </button>
        <a class="btn btn-ghost" href="https://github.com/specdraw/specdraw" target="_blank" rel="noopener noreferrer">GitHub</a>
        <a class="btn btn-ghost btn-icon" href="https://x.com/specdraw" target="_blank" rel="noopener noreferrer" aria-label="X (@specdraw)" title="X (@specdraw)">
          <svg width="15" height="15" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
            <path d="M18.244 2.25h3.308l-7.227 8.26 8.502 11.24H16.17l-5.214-6.817L4.99 21.75H1.68l7.73-8.835L1.254 2.25H8.08l4.713 6.231zm-1.161 17.52h1.833L7.084 4.126H5.117z"/>
          </svg>
        </a>
        <a class="btn btn-primary" href="${prefix}playground/" data-i18n="navPlayground">Open Playground →</a>
      </div>
    </div>
  </header>`;
}

function renderSiteFooter(prefix) {
  return `  <footer class="site-footer">
    <div class="container footer-inner">
      <div data-i18n="footerNote">MIT License · Bundled SIL OFL 1.1 Fonts · Zero Telemetry · Zero Backend</div>
      <div class="footer-links">
        <a href="${prefix}playground/">Playground</a>
        <a href="${prefix}templates/" data-i18n="navTemplates">Templates</a>
        <a href="${prefix}#pricing" data-i18n="navPricing">Pricing</a>
        <a href="${prefix}terms.html" data-i18n="footerTerms">Terms &amp; Refunds</a>
        <a href="${prefix}privacy.html" data-i18n="footerPrivacy">Privacy</a>
        <a href="mailto:support@specdraw.dev">support@specdraw.dev</a>
        <a href="https://x.com/specdraw" target="_blank" rel="noopener noreferrer">X (@specdraw)</a>
        <a href="https://github.com/specdraw/specdraw" target="_blank" rel="noopener noreferrer">GitHub</a>
      </div>
    </div>
  </footer>`;
}

function renderTemplateIndexHtml(items) {
  const filterButtons = [
    `<button class="tpl-filter-btn" type="button" data-tpl-filter="all" aria-pressed="true" data-i18n="tplFilterAll">All (${items.length})</button>`,
    ...DIAGRAM_KINDS.map((k) => {
      const count = items.filter((it) => it.kind === k.id).length;
      return `<button class="tpl-filter-btn" type="button" data-tpl-filter="${k.id}" aria-pressed="false"><span data-lang="en">${escapeHtml(k.en)} (${count})</span><span data-lang="zh" hidden>${escapeHtml(k.zh)} (${count})</span></button>`;
    }),
  ].join('\n          ');

  const cardsHtml = items
    .map((item) => {
      const searchHay = escapeHtml(
        [item.slug, item.kind, item.titleEn, item.titleZh, item.descEn, item.descZh, ...item.tags]
          .join(' ')
          .toLowerCase(),
      );
      const metrics = item.metrics;
      const metricsSummary = `${metrics.node_count} nodes · ${metrics.edge_count} edges · 0 err`;
      return `        <article class="tpl-card" data-tpl-card data-tpl-kind="${escapeHtml(item.kind)}" data-tpl-search="${searchHay}">
          <a class="tpl-card-thumb" href="./${encodeURIComponent(item.slug)}/" aria-label="${escapeHtml(item.titleEn)}">
            <img class="hero-diagram-light" src="./${encodeURIComponent(item.slug)}/preview-light.svg" alt="${escapeHtml(item.titleEn)} (Light theme)" loading="lazy" />
            <img class="hero-diagram-dark" src="./${encodeURIComponent(item.slug)}/preview-dark.svg" alt="${escapeHtml(item.titleEn)} (Dark theme)" loading="lazy" />
          </a>
          <div class="tpl-card-body">
            <div class="tpl-card-meta">
              <span class="tpl-kind-badge">${escapeHtml(item.kind)}</span>
              <span class="tpl-metrics-pill">${escapeHtml(metricsSummary)}</span>
            </div>
            <h2 class="tpl-card-title">
              <a href="./${encodeURIComponent(item.slug)}/">
                <span data-lang="en">${escapeHtml(item.titleEn)}</span>
                <span data-lang="zh" hidden>${escapeHtml(item.titleZh)}</span>
              </a>
            </h2>
            <p class="tpl-card-desc">
              <span data-lang="en">${escapeHtml(item.descEn)}</span>
              <span data-lang="zh" hidden>${escapeHtml(item.descZh)}</span>
            </p>
            <div class="tpl-card-actions">
              <a class="btn btn-primary" href="../playground/${escapeHtml(item.playHash)}" data-i18n="tplOpenPlayground">Open in Playground →</a>
              <a class="btn btn-ghost" href="./${encodeURIComponent(item.slug)}/" data-i18n="tplDetailsBtn">Inspect &amp; Copy YAML</a>
            </div>
          </div>
        </article>`;
    })
    .join('\n');

  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <meta name="color-scheme" content="light dark" />
  <script src="../theme-init.js"></script>
  <link rel="canonical" href="https://specdraw.dev/templates/" />
  <meta name="description" content="Browse 24 free MIT engineering diagram templates across all 9 SpecDraw kinds (Architecture, C4, Flowchart, Sequence, ER, Class, State, Mindmap, Gantt) — pre-rendered pure SVG and 1-click WASM Playground launch." />
  <meta property="og:title" content="Engineering Diagram Templates — SpecDraw" />
  <meta property="og:description" content="24 strict-validated MIT diagram templates (K8s, Cloud AI, RAG, OAuth2, Multi-Tenant ER, Saga, Academic Transformer, Gantt) with zero <foreignObject> and instant Playground editing." />
  <meta property="og:image" content="https://specdraw.dev/specdraw-og.png" />
  <meta property="og:url" content="https://specdraw.dev/templates/" />
  <meta name="twitter:card" content="summary_large_image" />
  <meta name="twitter:site" content="@specdraw" />
  <meta name="twitter:image" content="https://specdraw.dev/specdraw-og.png" />
  <title>Engineering Diagram Templates (24 MIT Starters) — SpecDraw</title>
  <link rel="icon" type="image/svg+xml" href="../specdraw-icon.svg" />
  <link rel="stylesheet" href="../landing.css" />
</head>
<body>
  <a class="skip-link" href="#main-content">Skip to main content</a>
${renderSiteHeader('../')}

  <main id="main-content" class="container">
    <section class="tpl-hero">
      <div class="section-eyebrow" data-i18n="tplEyebrow">Free MIT Engineering Diagram Templates</div>
      <h1 data-i18n="tplHeroTitle">24 Production Engineering Diagram Templates — Ready for WASM Playground &amp; Git.</h1>
      <p class="tpl-lead" data-i18n="tplHeroLead">
        Every template below is strict-validated with 0 errors and 0 &lt;foreignObject&gt;, pre-rendered in Light and Dark pure SVG, and opens directly inside the zero-backend WASM Playground with one click.
      </p>

      <div class="tpl-controls">
        <div class="tpl-filter-bar" role="group" aria-label="Filter by diagram kind">
          ${filterButtons}
        </div>
        <div class="tpl-search-wrap">
          <label class="skip-link" for="tpl-search" data-i18n="tplSearchLabel">Search templates</label>
          <input
            id="tpl-search"
            class="tpl-search-input"
            type="search"
            placeholder="Search K8s, RAG, OAuth2, ER, Saga, Gantt..."
            data-i18n-placeholder="tplSearchPlaceholder"
            aria-label="Search templates"
          />
        </div>
      </div>
      <p id="tpl-count-status" class="tpl-count-status" role="status" aria-live="polite">
        Showing ${items.length} of ${items.length} free MIT engineering templates
      </p>
    </section>

    <section aria-label="Template catalog">
      <div class="tpl-grid">
${cardsHtml}
      </div>
    </section>

    <section class="tpl-upsell" aria-label="Pro Template Pack">
      <div>
        <h2 data-i18n="tplProTitle">Need 38+ Production Blueprints, 8 Brand Theme Kits &amp; Editable .pptx Decks?</h2>
        <p data-i18n="tplProDesc">
          All core SpecDraw tools and these 24 starter templates are MIT free forever. Upgrade optionally to the one-time $19 Pro Template &amp; Theme Pack for instant ZIP delivery.
        </p>
      </div>
      <a class="btn btn-primary btn-lg" href="../#pricing" data-i18n="tplProCta">View Pro Pack ($19) →</a>
    </section>
  </main>

${renderSiteFooter('../')}
  <div id="live-toast" class="live-toast" role="status" aria-live="polite"></div>
  <script type="module" src="../landing.mjs"></script>
</body>
</html>
`;
}

function renderTemplateDetailHtml(item, allItems) {
  const kindInfo = DIAGRAM_KINDS.find((k) => k.id === item.kind) || {
    id: item.kind,
    en: item.kind,
    zh: item.kind,
  };
  const sameKind = allItems.filter((other) => other.slug !== item.slug && other.kind === item.kind);
  const adjacent = allItems.filter((other) => other.slug !== item.slug && other.kind !== item.kind);
  const related = [...sameKind, ...adjacent].slice(0, 3);
  const canonicalUrl = `https://specdraw.dev/templates/${item.slug}/`;
  const tagsHtml = item.tags.map((t) => `<span class="tpl-tag">#${escapeHtml(t)}</span>`).join('');

  const relatedCardsHtml = related
    .map(
      (rel) => `        <article class="tpl-card">
          <a class="tpl-card-thumb" href="../${encodeURIComponent(rel.slug)}/" aria-label="${escapeHtml(rel.titleEn)}">
            <img class="hero-diagram-light" src="../${encodeURIComponent(rel.slug)}/preview-light.svg" alt="${escapeHtml(rel.titleEn)} (Light theme)" loading="lazy" />
            <img class="hero-diagram-dark" src="../${encodeURIComponent(rel.slug)}/preview-dark.svg" alt="${escapeHtml(rel.titleEn)} (Dark theme)" loading="lazy" />
          </a>
          <div class="tpl-card-body">
            <div class="tpl-card-meta">
              <span class="tpl-kind-badge">${escapeHtml(rel.kind)}</span>
              <span class="tpl-metrics-pill">${rel.metrics.node_count} nodes · 0 err</span>
            </div>
            <h3 class="tpl-card-title">
              <a href="../${encodeURIComponent(rel.slug)}/">
                <span data-lang="en">${escapeHtml(rel.titleEn)}</span>
                <span data-lang="zh" hidden>${escapeHtml(rel.titleZh)}</span>
              </a>
            </h3>
          </div>
        </article>`,
    )
    .join('\n');

  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <meta name="color-scheme" content="light dark" />
  <script src="../../theme-init.js"></script>
  <link rel="canonical" href="${canonicalUrl}" />
  <meta name="description" content="${escapeHtml(item.descEn)}" />
  <meta property="og:title" content="${escapeHtml(item.titleEn)} — SpecDraw Template" />
  <meta property="og:description" content="${escapeHtml(item.descEn)}" />
  <meta property="og:image" content="https://specdraw.dev/specdraw-og.png" />
  <meta property="og:url" content="${canonicalUrl}" />
  <meta name="twitter:card" content="summary_large_image" />
  <meta name="twitter:site" content="@specdraw" />
  <meta name="twitter:image" content="https://specdraw.dev/specdraw-og.png" />
  <title>${escapeHtml(item.titleEn)} — SpecDraw Template</title>
  <link rel="icon" type="image/svg+xml" href="../../specdraw-icon.svg" />
  <link rel="stylesheet" href="../../landing.css" />
</head>
<body>
  <a class="skip-link" href="#main-content">Skip to main content</a>
${renderSiteHeader('../../')}

  <main id="main-content" class="container">
    <nav class="tpl-breadcrumb" aria-label="Breadcrumb">
      <a href="../../">SpecDraw</a>
      <span aria-hidden="true">/</span>
      <a href="../" data-i18n="navTemplates">Templates</a>
      <span aria-hidden="true">/</span>
      <span data-lang="en">${escapeHtml(kindInfo.en)}</span>
      <span data-lang="zh" hidden>${escapeHtml(kindInfo.zh)}</span>
    </nav>

    <div class="tpl-detail-head">
      <div>
        <div class="tpl-card-meta" style="justify-content:flex-start;margin-bottom:10px">
          <span class="tpl-kind-badge">${escapeHtml(item.kind)}</span>
          <span class="tpl-metrics-pill">PASS · ${item.metrics.node_count} nodes · ${item.metrics.edge_count} edges · 0 &lt;foreignObject&gt;</span>
        </div>
        <h1 style="margin:0 0 10px;font-size:clamp(1.65rem,2.8vw,2.25rem);line-height:1.18">
          <span data-lang="en">${escapeHtml(item.titleEn)}</span>
          <span data-lang="zh" hidden>${escapeHtml(item.titleZh)}</span>
        </h1>
        <p class="tpl-lead">
          <span data-lang="en">${escapeHtml(item.descEn)}</span>
          <span data-lang="zh" hidden>${escapeHtml(item.descZh)}</span>
        </p>
        <div class="tpl-tags">${tagsHtml}</div>
      </div>

      <div class="tpl-detail-actions">
        <a class="btn btn-primary btn-lg" href="../../playground/${escapeHtml(item.playHash)}" data-i18n="tplOpenPlayground">Open in Playground →</a>
        <button class="btn btn-lg" type="button" data-copy-target="tpl-yaml-code" data-i18n="tplCopyYaml">Copy .specdraw.yaml</button>
        <a class="btn" href="./template.specdraw.yaml" download="${escapeHtml(item.slug)}.specdraw.yaml" data-i18n="tplDownloadYaml">Download .yaml</a>
        <a class="btn" href="./preview-light.svg" download="${escapeHtml(item.slug)}.svg" data-i18n="tplDownloadSvg">Download SVG</a>
      </div>
    </div>

    <figure class="tpl-stage" style="margin-inline:0">
      <div class="hero-stage-bar">
        <span>${escapeHtml(item.slug)}.specdraw.yaml</span>
        <span class="stage-status">Pure SVG · ${item.width} × ${item.height}px · Auto Light/Dark</span>
      </div>
      <div class="tpl-stage-body">
        <img
          class="hero-diagram-light"
          src="./preview-light.svg"
          width="${item.width}"
          height="${item.height}"
          alt="${escapeHtml(item.titleEn)} (Light theme)"
          fetchpriority="high"
        />
        <img
          class="hero-diagram-dark"
          src="./preview-dark.svg"
          width="${item.width}"
          height="${item.height}"
          alt="${escapeHtml(item.titleEn)} (Dark theme)"
          fetchpriority="high"
        />
      </div>
    </figure>

    <section class="tpl-source-box" aria-label="Template YAML source">
      <div class="tpl-source-head">
        <span data-i18n="tplSourceLabel">Canonical Declarative Source (.specdraw.yaml)</span>
        <button class="btn btn-ghost" type="button" data-copy-target="tpl-yaml-code" data-i18n="copyBtn">Copy</button>
      </div>
      <pre class="tpl-source-pre"><code id="tpl-yaml-code">${escapeHtml(item.yaml)}</code></pre>
    </section>

    <section style="margin-block:32px 12px" aria-label="Related templates">
      <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;margin-bottom:16px">
        <h2 style="margin:0;font-size:20px" data-i18n="tplRelatedTitle">Related Engineering Templates</h2>
        <a class="btn btn-ghost" href="../" data-i18n="tplBackAll">← All 24 Templates</a>
      </div>
      <div class="tpl-grid">
${relatedCardsHtml}
      </div>
    </section>

    <section class="tpl-upsell" aria-label="Pro Template Pack">
      <div>
        <h2 data-i18n="tplProTitle">Need 38+ Production Blueprints, 8 Brand Theme Kits &amp; Editable .pptx Decks?</h2>
        <p data-i18n="tplProDesc">
          All core SpecDraw tools and these 24 starter templates are MIT free forever. Upgrade optionally to the one-time $19 Pro Template &amp; Theme Pack for instant ZIP delivery.
        </p>
      </div>
      <a class="btn btn-primary btn-lg" href="../../#pricing" data-i18n="tplProCta">View Pro Pack ($19) →</a>
    </section>
  </main>

${renderSiteFooter('../../')}
  <div id="live-toast" class="live-toast" role="status" aria-live="polite"></div>
  <script type="module" src="../../landing.mjs"></script>
</body>
</html>
`;
}

async function buildTemplatesGallery(outDir, playgroundDist) {
  const renderer = await createWasmRenderer(playgroundDist);
  const templatesOut = path.join(outDir, 'templates');
  fs.mkdirSync(templatesOut, { recursive: true });

  const builtItems = [];
  for (const entry of TEMPLATE_CATALOG) {
    const srcPath = path.join(ROOT, entry.file);
    if (!fs.existsSync(srcPath)) {
      throw new Error(`Missing template source file: ${entry.file}`);
    }
    const yaml = fs.readFileSync(srcPath, 'utf8');
    const lightRes = renderer.render(yaml, entry.lightTheme || 'editorial-light');
    const darkRes = renderer.render(yaml, 'editorial-dark');

    if (!lightRes.ok || !lightRes.svg) {
      throw new Error(`Template '${entry.slug}' failed light render: ${JSON.stringify(lightRes.report)}`);
    }
    if (!darkRes.ok || !darkRes.svg) {
      throw new Error(`Template '${entry.slug}' failed dark render: ${JSON.stringify(darkRes.report)}`);
    }
    if (lightRes.svg.includes('<foreignObject') || darkRes.svg.includes('<foreignObject')) {
      throw new Error(`Template '${entry.slug}' unexpectedly emitted <foreignObject>`);
    }

    const playThemeCode = String(themeModeCode(entry.lightTheme || 'editorial-light'));
    const encoded = await encodeShareHash({ source: yaml, theme: playThemeCode });
    if (!encoded.ok) {
      throw new Error(`Template '${entry.slug}' failed Playground share hash encoding: ${encoded.error}`);
    }

    const slugDir = path.join(templatesOut, entry.slug);
    fs.mkdirSync(slugDir, { recursive: true });
    fs.writeFileSync(path.join(slugDir, 'template.specdraw.yaml'), yaml, 'utf8');
    fs.writeFileSync(path.join(slugDir, 'preview-light.svg'), lightRes.svg, 'utf8');
    fs.writeFileSync(path.join(slugDir, 'preview-dark.svg'), darkRes.svg, 'utf8');

    builtItems.push({
      ...entry,
      yaml,
      width: lightRes.width,
      height: lightRes.height,
      metrics: lightRes.report.metrics,
      playHash: encoded.hash,
    });
  }

  for (const item of builtItems) {
    const detailHtml = renderTemplateDetailHtml(item, builtItems);
    fs.writeFileSync(path.join(templatesOut, item.slug, 'index.html'), detailHtml, 'utf8');
  }
  fs.writeFileSync(path.join(templatesOut, 'index.html'), renderTemplateIndexHtml(builtItems), 'utf8');

  return builtItems;
}

function writeSitemapAndRobots(outDir, templates) {
  const urls = [
    'https://specdraw.dev/',
    'https://specdraw.dev/playground/',
    'https://specdraw.dev/templates/',
    ...templates.map((t) => `https://specdraw.dev/templates/${t.slug}/`),
    'https://specdraw.dev/terms.html',
    'https://specdraw.dev/privacy.html',
  ];
  const xml = `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${urls.map((u) => `  <url><loc>${u}</loc></url>`).join('\n')}
</urlset>
`;
  fs.writeFileSync(path.join(outDir, 'sitemap.xml'), xml, 'utf8');
  fs.writeFileSync(
    path.join(outDir, 'robots.txt'),
    `User-agent: *\nAllow: /\nSitemap: https://specdraw.dev/sitemap.xml\n`,
    'utf8',
  );
}

async function main() {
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

  // 5. Static SEO Template Gallery (`/templates/` + 24 detail pages + sitemap.xml + robots.txt)
  const templates = await buildTemplatesGallery(outDir, playgroundDist);
  writeSitemapAndRobots(outDir, templates);

  // 6. Static hosting metadata (GitHub Pages `.nojekyll` + Cloudflare Pages `_headers` strict CSP)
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
  console.log(
    `Built SpecDraw static site at ${outDir} (${showcaseCount} showcase SVGs + ${templates.length} SEO template pages + /playground/ WASM bundle)`,
  );
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
