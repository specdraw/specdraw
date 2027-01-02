#!/usr/bin/env node
// Automated regression suite for the SpecDraw Obsidian Community Plugin (`editors/obsidian/`).
//
// Exercises the REAL compiled `specdraw_core.wasm` (`wasm,export-pptx`) + bundled fonts,
// the bundled CommonJS `main.js`, `playground/share.mjs` round-trip decoding, dual-theme
// light/dark live re-rendering, native editable `.pptx` export, SVG XSS sanitization,
// accessible toolbar structure, and ObsidianReviewBot manifest/code compliance.

import assert from 'node:assert/strict';
import fs from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import zlib from 'node:zlib';

import { decodeShareHash } from '../../../playground/share.mjs';
import {
  BUNDLED_FONT_SPECS,
  SpecDrawObsidianEngine,
  resolveEffectiveTheme,
} from '../src/engine.mjs';
import { buildPlaygroundUrl } from '../src/share.mjs';
import { buildFontFaceCss, derivePptxFilename, embedFontsInSvg, sanitizeSvgTree } from '../src/svg.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const pluginDir = path.resolve(__dirname, '..');
const repoRoot = path.resolve(pluginDir, '..', '..');
const wasmPath = path.join(pluginDir, 'specdraw_core.wasm');
const fontsDir = path.join(pluginDir, 'fonts');
const mainJsPath = path.join(pluginDir, 'main.js');

let passed = 0;
async function test(name, fn) {
  try {
    await fn();
    passed += 1;
    console.log(`  ok - ${name}`);
  } catch (err) {
    console.error(`  FAIL - ${name}`);
    throw err;
  }
}

console.log('Running SpecDraw Obsidian plugin tests...');

// 1. Verify WASM binary has zero host imports and exposes render + validate + export_pptx.
await test('specdraw_core.wasm has 0 host imports and exports wasm_export_pptx', async () => {
  assert.ok(fs.existsSync(wasmPath), `Missing ${wasmPath}. Run node editors/obsidian/scripts/sync-assets.mjs first.`);
  const wasmBytes = fs.readFileSync(wasmPath);
  const mod = new WebAssembly.Module(wasmBytes);
  const imports = WebAssembly.Module.imports(mod);
  assert.equal(imports.length, 0, `Expected 0 host imports, got ${JSON.stringify(imports)}`);
  const exportsSet = new Set(WebAssembly.Module.exports(mod).map((e) => e.name));
  for (const name of [
    'memory',
    'wasm_alloc',
    'wasm_dealloc',
    'wasm_load_font',
    'wasm_init_engine',
    'wasm_render',
    'wasm_validate',
    'wasm_export_pptx',
    'wasm_result_ptr',
    'wasm_result_len',
  ]) {
    assert.ok(exportsSet.has(name), `Missing WASM export: ${name}`);
  }
});

// Load real engine with bundled SIL OFL 1.1 fonts (pure Uint8Array path, matching Obsidian Vault adapter).
const wasmBytes = fs.readFileSync(wasmPath);
const fontEntries = BUNDLED_FONT_SPECS.map((spec) => ({
  ...spec,
  bytes: new Uint8Array(fs.readFileSync(path.join(fontsDir, spec.file))),
}));
const engine = await SpecDrawObsidianEngine.loadFromBytes(wasmBytes, fontEntries);

// 2. Offline rendering across multiple kinds + zero <foreignObject> + dual-theme sync.
await test('offline rendering emits pure SVG (0 foreignObject) and switches light/dark cleanly', async () => {
  assert.equal(engine.loadedFontCount, 5);
  assert.equal(engine.hasPptxExport(), true);
  assert.equal(resolveEffectiveTheme('auto', false), 'editorial-light');
  assert.equal(resolveEffectiveTheme('auto', true), 'editorial-dark');
  assert.equal(resolveEffectiveTheme('academic', true), 'academic');

  const sampleYaml = fs.readFileSync(path.join(repoRoot, 'fixtures', 'arch-engine.specdraw.yaml'), 'utf8');
  const lightRes = engine.render(sampleYaml, resolveEffectiveTheme('auto', false));
  const darkRes = engine.render(sampleYaml, resolveEffectiveTheme('auto', true));

  assert.equal(lightRes.ok, true);
  assert.equal(darkRes.ok, true);
  assert.ok(lightRes.svg.startsWith('<svg '));
  assert.ok(darkRes.svg.startsWith('<svg '));
  assert.ok(!lightRes.svg.includes('<foreignObject'), 'Light SVG must not contain <foreignObject>');
  assert.ok(!darkRes.svg.includes('<foreignObject'), 'Dark SVG must not contain <foreignObject>');
  assert.ok(darkRes.svg.includes('#0B1120'), 'Dark mode must use editorial-dark background');
  assert.notEqual(lightRes.svg, darkRes.svg, 'Light and dark SVGs must differ');

  // Verify bilingual CJK + sup/sub + mono renders with zero MISSING_GLYPH.
  const cjkYaml = `
version: "1.0"
meta:
  title: "知识库架构图 O(n^{2})"
diagram:
  kind: flowchart
  direction: tb
  nodes:
    - id: note
      label: "Obsidian 笔记"
      subtitle: "\`specdraw\` + x_{i}"
    - id: wasm
      label: "离线 WASM 渲染"
      subtitle: "零后端 · 纯矢量"
  edges:
    - from: note
      to: wasm
      kind: main
`;
  const cjkRes = engine.render(cjkYaml, 'editorial-light');
  assert.equal(cjkRes.ok, true);
  assert.ok(cjkRes.svg.includes('data-script="sup"'));
  assert.ok(cjkRes.svg.includes('data-script="sub"'));
  assert.ok(!cjkRes.svg.includes('<foreignObject'));
  assert.equal(
    cjkRes.report.diagnostics.some((d) => d.code === 'MISSING_GLYPH'),
    false,
    'Bundled fonts must cover CJK + Latin with 0 MISSING_GLYPH',
  );
});

// 3. Editable DrawingML `.pptx` export via WASM (PKZIP + OOXML slide XML verification).
await test('exportPptx produces valid editable DrawingML .pptx archive and rejects invalid IR', async () => {
  const sampleYaml = fs.readFileSync(path.join(repoRoot, 'fixtures', 'flowchart-ecommerce.specdraw.yaml'), 'utf8');
  const exported = engine.exportPptx(sampleYaml, 'editorial-light');
  assert.equal(exported.ok, true, `PPTX export failed: ${exported.error}`);
  assert.ok(exported.bytes instanceof Uint8Array);
  assert.equal(exported.bytes[0], 0x50);
  assert.equal(exported.bytes[1], 0x4b);
  assert.equal(exported.bytes[2], 0x03);
  assert.equal(exported.bytes[3], 0x04);

  // Inspect ZIP local headers to verify OOXML entries and inflate slide1.xml.
  const rawBuf = Buffer.from(exported.bytes);
  const rawLatin1 = rawBuf.toString('latin1');
  assert.ok(rawLatin1.includes('[Content_Types].xml'));
  assert.ok(rawLatin1.includes('ppt/presentation.xml'));
  assert.ok(rawLatin1.includes('ppt/slides/slide1.xml'));

  // Extract slide1.xml from local file header and verify DrawingML editable text `<a:t>` exists.
  let offset = 0;
  let slideXml = '';
  while (offset + 30 <= rawBuf.length && rawBuf.readUInt32LE(offset) === 0x04034b50) {
    const method = rawBuf.readUInt16LE(offset + 8);
    const compSize = rawBuf.readUInt32LE(offset + 18);
    const nameLen = rawBuf.readUInt16LE(offset + 26);
    const extraLen = rawBuf.readUInt16LE(offset + 28);
    const name = rawBuf.subarray(offset + 30, offset + 30 + nameLen).toString('utf8');
    const dataStart = offset + 30 + nameLen + extraLen;
    const data = rawBuf.subarray(dataStart, dataStart + compSize);
    if (name === 'ppt/slides/slide1.xml') {
      slideXml = (method === 8 ? zlib.inflateRawSync(data) : data).toString('utf8');
      break;
    }
    offset = dataStart + compSize;
  }
  assert.ok(slideXml.includes('<p:sld'), 'slide1.xml missing PresentationML root');
  assert.ok(slideXml.includes('<a:t>'), 'slide1.xml missing editable DrawingML text runs');

  // Red test: invalid IR must fail gracefully without throwing.
  const bad = engine.exportPptx('invalid: [yaml', 'editorial-light');
  assert.equal(bad.ok, false);
  assert.ok(bad.error.includes('IR parse error'));
});

// 4. Playground URL share round-trip matches `playground/share.mjs` verbatim.
await test('buildPlaygroundUrl round-trips losslessly with playground/share.mjs decodeShareHash', async () => {
  const sampleYaml = fs.readFileSync(path.join(repoRoot, 'fixtures', 'sequence-self-heal.specdraw.yaml'), 'utf8');
  const encoded = await buildPlaygroundUrl(sampleYaml, 'editorial-dark');
  assert.equal(encoded.ok, true);
  assert.ok(encoded.url.startsWith('https://specdraw.dev/playground/#v=1'));
  assert.ok(encoded.hash.includes('t=2'), 'Dark theme should encode t=2');
  const decoded = await decodeShareHash(encoded.hash);
  assert.equal(decoded.ok, true, `Playground decode failed: ${decoded.error}`);
  assert.equal(decoded.source, sampleYaml);
  assert.equal(decoded.theme, '2');

  const emptyRes = await buildPlaygroundUrl('   ', 'editorial-light');
  assert.equal(emptyRes.ok, false);
});

// 5. Font-face CSS embedding, safe filename derivation, and SVG XSS sanitization (red -> green).
await test('SVG sanitizer strips script/foreignObject/event handlers and font embedding works', async () => {
  const css = buildFontFaceCss(fontEntries);
  assert.ok(css.includes("@font-face{font-family:'Inter'"));
  assert.ok(css.includes("@font-face{font-family:'Noto Sans SC'"));
  const embedded = embedFontsInSvg('<svg viewBox="0 0 10 10"><rect/></svg>', css);
  assert.ok(embedded.includes('<style>@font-face'));

  assert.equal(derivePptxFilename('Cloud AI Platform!', 'notes/arch.md'), 'notes/cloud-ai-platform.pptx');
  assert.equal(derivePptxFilename('系统架构图', 'README.md'), '系统架构图.pptx');

  // Construct synthetic DOM tree containing forbidden nodes & attributes to prove sanitizer removes them.
  function makeNode(tag, attrs = {}, children = []) {
    const attrMap = new Map(Object.entries(attrs));
    const node = {
      nodeType: 1,
      localName: tag,
      tagName: tag,
      parentNode: null,
      childNodes: [],
      get attributes() {
        return Array.from(attrMap.entries()).map(([name, value]) => ({ name, value }));
      },
      removeAttribute(name) {
        attrMap.delete(name);
      },
      removeChild(child) {
        this.childNodes = this.childNodes.filter((c) => c !== child);
        child.parentNode = null;
      },
    };
    for (const c of children) {
      c.parentNode = node;
      node.childNodes.push(c);
    }
    return node;
  }

  const badTree = makeNode('svg', { onload: 'alert(1)' }, [
    makeNode('script', {}, []),
    makeNode('foreignObject', {}, []),
    makeNode('a', { href: 'javascript:alert(2)', onclick: 'evil()', fill: '#000' }, []),
    makeNode('rect', { width: '10', height: '10' }, []),
  ]);
  sanitizeSvgTree(badTree);
  assert.equal(badTree.attributes.length, 0, 'onload must be stripped from <svg>');
  assert.deepEqual(
    badTree.childNodes.map((c) => c.localName),
    ['a', 'rect'],
    '<script> and <foreignObject> must be stripped',
  );
  assert.deepEqual(
    badTree.childNodes[0].attributes.map((a) => a.name),
    ['fill'],
    'javascript: href and onclick must be stripped',
  );
});

// 6. CommonJS bundle `main.js` loads cleanly against mocked Obsidian API and handles css-change + vault save.
await test('compiled CommonJS main.js integrates with mocked Obsidian lifecycle, css-change, and vault PPTX save', async () => {
  assert.ok(fs.existsSync(mainJsPath), 'Missing main.js; run node editors/obsidian/scripts/build.mjs');
  const mainSrc = fs.readFileSync(mainJsPath, 'utf8');

  // ObsidianReviewBot static hygiene assertions:
  assert.ok(!mainSrc.includes('innerHTML'), 'main.js must NEVER use innerHTML');
  assert.ok(!mainSrc.includes('console.log('), 'main.js must not ship console.log statements');
  assert.ok(!mainSrc.includes('window.app'), 'main.js must not access global window.app');
  assert.ok(!mainSrc.includes("require('fs')") && !mainSrc.includes("require('node:fs')"), 'isDesktopOnly=false plugin must not import Node fs');
  assert.ok(mainSrc.includes('role') && mainSrc.includes('toolbar'), 'toolbar ARIA role missing');
  assert.ok(mainSrc.includes('focusgroup'), 'toolbar focusgroup attribute missing');
  assert.ok(mainSrc.includes('css-change'), 'Obsidian css-change theme listener missing');

  // Load main.js in a sandboxed require with a minimal `obsidian` mock.
  const registeredFences = [];
  const workspaceHandlers = new Map();
  const createdBinaries = new Map();
  const notices = [];

  class MockPlugin {
    constructor(app, manifest) {
      this.app = app;
      this.manifest = manifest;
    }
    registerMarkdownCodeBlockProcessor(lang, handler) {
      registeredFences.push({ lang, handler });
    }
    registerEvent(ev) {
      return ev;
    }
    addSettingTab() {}
    async loadData() {
      return { theme: 'auto', pngScale: 2 };
    }
    async saveData() {}
  }

  const mockObsidian = {
    Plugin: MockPlugin,
    MarkdownRenderChild: class {
      constructor(el) {
        this.containerEl = el;
      }
    },
    PluginSettingTab: class {
      constructor(app, plugin) {
        this.app = app;
        this.plugin = plugin;
      }
    },
    Setting: class {},
    Menu: class {},
    Notice: class {
      constructor(msg) {
        notices.push(msg);
      }
    },
  };

  const requireFn = (id) => {
    if (id === 'obsidian') return mockObsidian;
    throw new Error(`Unexpected runtime require('${id}') in Obsidian main.js`);
  };
  const modObj = { exports: {} };
  const loader = new Function('require', 'module', 'exports', mainSrc);
  loader(requireFn, modObj, modObj.exports);

  const SpecDrawPlugin = modObj.exports;
  const mockApp = {
    vault: {
      configDir: '.obsidian',
      adapter: {
        async exists(p) {
          if (p.endsWith('specdraw_core.wasm')) return true;
          if (p.includes('/fonts/')) return fs.existsSync(path.join(fontsDir, path.basename(p)));
          return createdBinaries.has(p);
        },
        async readBinary(p) {
          if (p.endsWith('specdraw_core.wasm')) return wasmBytes.buffer.slice(wasmBytes.byteOffset, wasmBytes.byteOffset + wasmBytes.byteLength);
          const buf = fs.readFileSync(path.join(fontsDir, path.basename(p)));
          return buf.buffer.slice(buf.byteOffset, buf.byteOffset + buf.byteLength);
        },
      },
      async createBinary(p, arrayBuf) {
        createdBinaries.set(p, new Uint8Array(arrayBuf));
      },
    },
    workspace: {
      on(eventName, cb) {
        workspaceHandlers.set(eventName, cb);
        return { eventName, cb };
      },
    },
  };

  const manifest = JSON.parse(fs.readFileSync(path.join(pluginDir, 'manifest.json'), 'utf8'));
  const plugin = new SpecDrawPlugin(mockApp, manifest);
  await plugin.onload();

  assert.deepEqual(
    registeredFences.map((f) => f.lang),
    ['specdraw', 'specdraw-yaml', 'specdraw-json'],
  );
  assert.ok(workspaceHandlers.has('css-change'), 'must subscribe to workspace css-change');

  // Verify WASM engine loads through Vault adapter & saves deduplicated PPTX files.
  const loadedEngine = await plugin.ensureEngine();
  assert.equal(loadedEngine.loadedFontCount, 5);
  const saved1 = await plugin.saveBinaryToVault('notes/demo.pptx', new Uint8Array([0x50, 0x4b, 0x03, 0x04]));
  const saved2 = await plugin.saveBinaryToVault('notes/demo.pptx', new Uint8Array([0x50, 0x4b, 0x03, 0x04]));
  assert.equal(saved1, 'notes/demo.pptx');
  assert.equal(saved2, 'notes/demo-1.pptx');
  assert.equal(createdBinaries.size, 2);

  // Verify css-change triggers active block re-render.
  let rerendered = 0;
  plugin.registerActiveBlock({
    renderBlock() {
      rerendered += 1;
    },
  });
  workspaceHandlers.get('css-change')();
  assert.equal(rerendered, 1, 'css-change in auto mode must re-render active blocks');
  void notices;
});

// 7. Obsidian Community Plugin manifest.json + versions.json compliance.
await test('manifest.json and versions.json satisfy Obsidian Community Plugin rules', async () => {
  const manifest = JSON.parse(fs.readFileSync(path.join(pluginDir, 'manifest.json'), 'utf8'));
  const versions = JSON.parse(fs.readFileSync(path.join(pluginDir, 'versions.json'), 'utf8'));

  assert.match(manifest.id, /^[a-z0-9-]+$/);
  assert.ok(!manifest.id.includes('obsidian'), 'manifest.id must not contain "obsidian"');
  assert.ok(!manifest.id.endsWith('plugin'), 'manifest.id must not end with "plugin"');
  assert.match(manifest.name, /^[A-Za-z0-9 ]+$/, 'manifest.name must be Basic Latin');
  assert.ok(manifest.description.length <= 250);
  assert.ok(manifest.description.endsWith('.'), 'manifest.description must end with a period');
  assert.equal(manifest.isDesktopOnly, false);
  assert.equal(versions[manifest.version], manifest.minAppVersion);
});

void createRequire;
console.log(`All ${passed} SpecDraw Obsidian plugin tests passed.`);
