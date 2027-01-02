// End-to-end Node test suite for the SpecDraw VS Code / Cursor extension.
// Verifies the real compiled `specdraw_core.wasm` bridge (`wasm_validate` & `wasm_render`),
// Markdown ```specdraw fence parsing, YAML/JSON entity-to-line locating, 0-based diagnostic
// range mapping, strict WebView CSP, and extension manifest / JSON Schema integrity.

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import * as fs from 'node:fs';
import { createRequire } from 'node:module';
import * as os from 'node:os';
import * as path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const __dirname = path.dirname(fileURLToPath(import.meta.url));
const extDir = path.resolve(__dirname, '..');
const repoRoot = path.resolve(extDir, '..', '..');

const {
  SpecDrawWasmEngine,
  buildEmbeddedFontStyleCss,
  embedFontsInSvg,
} = require(path.join(extDir, 'out', 'wasmEngine.js'));
const { readGitHeadContent } = require(path.join(extDir, 'out', 'gitDiff.js'));
const { extractSpecdrawFences, findFenceAtLine } = require(path.join(extDir, 'out', 'fences.js'));
const { locateEntityLine } = require(path.join(extDir, 'out', 'locator.js'));
const { mapReportDiagnostics, isSpecdrawIrFilename, isMarkdownFilename } = require(
  path.join(extDir, 'out', 'diagnostics.js'),
);
const { buildPreviewHtml } = require(path.join(extDir, 'out', 'previewHtml.js'));

const wasmPath = path.join(extDir, 'media', 'specdraw_core.wasm');
const fontsDir = path.join(extDir, 'media', 'fonts');
const schemaPath = path.join(extDir, 'media', 'specdraw.schema.json');

test('manifest, TextMate grammar, and exported JSON Schema are valid and aligned', () => {
  const pkg = JSON.parse(fs.readFileSync(path.join(extDir, 'package.json'), 'utf-8'));
  assert.equal(pkg.name, 'specdraw');
  assert.equal(pkg.license, 'MIT');
  assert.equal(pkg.homepage, 'https://specdraw.dev');
  assert.equal(pkg.main, './out/extension.js');
  assert.equal(pkg.icon, 'media/icon.png');
  assert.ok(fs.existsSync(path.join(extDir, 'LICENSE')), 'editors/vscode/LICENSE must exist');
  assert.equal(
    fs.readFileSync(path.join(extDir, 'LICENSE'), 'utf-8'),
    fs.readFileSync(path.join(repoRoot, 'LICENSE'), 'utf-8'),
  );
  assert.ok(
    fs.existsSync(path.join(extDir, 'THIRD_PARTY_NOTICES.md')),
    'editors/vscode/THIRD_PARTY_NOTICES.md must exist',
  );
  const commandIds = pkg.contributes.commands.map((c) => c.command);
  for (const id of [
    'specdraw.openPreview',
    'specdraw.validateDocument',
    'specdraw.convertFormat',
    'specdraw.importSource',
    'specdraw.diffWithGitHead',
    'specdraw.diffWithFile',
    'specdraw.exportSvg',
    'specdraw.exportPng',
  ]) {
    assert.ok(commandIds.includes(id), `missing command ${id}`);
  }
  const iconBytes = fs.readFileSync(path.join(extDir, pkg.icon));
  assert.deepEqual([...iconBytes.subarray(0, 8)], [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  assert.ok(pkg.contributes.jsonValidation.some((v) => v.fileMatch === '*.specdraw.json'));
  assert.ok(
    pkg.contributes.yamlValidation.some(
      (v) => Array.isArray(v.fileMatch) && v.fileMatch.includes('*.specdraw'),
    ),
  );

  const grammar = JSON.parse(
    fs.readFileSync(path.join(extDir, 'syntaxes', 'specdraw-markdown.tmLanguage.json'), 'utf-8'),
  );
  assert.equal(grammar.scopeName, 'markdown.specdraw.codeblock');

  assert.ok(fs.existsSync(schemaPath), 'media/specdraw.schema.json must exist');
  const schema = JSON.parse(fs.readFileSync(schemaPath, 'utf-8'));
  assert.equal(schema.title, 'Document');
  assert.ok(schema.properties && schema.properties.diagram);

  assert.equal(isSpecdrawIrFilename('arch.specdraw.yaml'), true);
  assert.equal(isSpecdrawIrFilename('arch.specdraw.json'), true);
  assert.equal(isSpecdrawIrFilename('arch.specdraw'), true);
  assert.equal(isSpecdrawIrFilename('notes.txt'), false);
  assert.equal(isMarkdownFilename('README.md'), true);
  assert.equal(isMarkdownFilename('guide.mdx'), true);
});

test('real WASM engine validates syntax typos, semantic lint, summary, and renders dual themes', async () => {
  assert.ok(fs.existsSync(wasmPath), 'media/specdraw_core.wasm must be synced before running tests');
  const engine = await SpecDrawWasmEngine.loadFromMedia(wasmPath, fontsDir);
  assert.ok(engine.loadedFontCount >= 5, `expected >= 5 bundled fonts, got ${engine.loadedFontCount}`);

  // 1. Golden fixture validates with 0 errors, 0 warnings, and compact topology summary.
  const archYaml = fs.readFileSync(
    path.join(repoRoot, 'fixtures', 'arch-engine.specdraw.yaml'),
    'utf-8',
  );
  const validRep = engine.validate(archYaml);
  assert.equal(validRep.ok, true);
  assert.equal(validRep.error_count, 0);
  assert.equal(validRep.warning_count, 0);
  assert.equal(validRep.summary.kind, 'arch');
  assert.ok(validRep.summary.node_ids.length >= 10);

  // 2. Syntax typo produces exact line, column, field_path, and Did you mean hint.
  const typoYaml = [
    'version: "0.1"',
    'meta:',
    '  titel: "Typo Title"',
    'diagram:',
    '  kind: "flowchart"',
    '  nodes:',
    '    - { id: "a", label: "Start", shape: "start" }',
  ].join('\n');
  const typoRep = engine.validate(typoYaml);
  assert.equal(typoRep.ok, false);
  assert.equal(typoRep.diagnostics[0].code, 'IR_SYNTAX_ERROR');
  assert.equal(typoRep.diagnostics[0].line, 3);
  assert.equal(typoRep.diagnostics[0].field_path, 'meta.titel');
  assert.match(typoRep.diagnostics[0].suggestion, /Did you mean `title`\?/);

  const mappedTypo = mapReportDiagnostics(typoYaml, typoRep, 0);
  assert.equal(mappedTypo[0].line, 2); // 0-based line 2 == 1-based line 3
  assert.equal(mappedTypo[0].severity, 'error');

  // 3. Semantic warning (DISCONNECTED_NODE + PLACEHOLDER_TEXT) maps directly to node line.
  const semYaml = [
    'version: "0.1"',
    'meta:',
    '  title: "Auth Flow"',
    'diagram:',
    '  kind: "flowchart"',
    '  nodes:',
    '    - { id: "a", label: "Start", shape: "start" }',
    '    - { id: "b", label: "Done", shape: "end" }',
    '    - { id: "ghost", label: "TODO: wire me" }',
    '  edges:',
    '    - { from: "a", to: "b", kind: "main" }',
  ].join('\n');
  const semRep = engine.validate(semYaml);
  assert.equal(semRep.ok, true);
  assert.ok(semRep.diagnostics.some((d) => d.code === 'DISCONNECTED_NODE'));
  assert.ok(semRep.diagnostics.some((d) => d.code === 'PLACEHOLDER_TEXT'));
  const mappedSem = mapReportDiagnostics(semYaml, semRep, 0);
  const ghostDiag = mappedSem.find((d) => d.code === 'DISCONNECTED_NODE');
  assert.equal(ghostDiag.line, 8); // 0-based line 8 == line 9 (`ghost`)

  // 4. Dual-theme render produces pure SVG with zero <foreignObject>.
  const light = engine.render(archYaml, 'editorial-light');
  const dark = engine.render(archYaml, 'editorial-dark');
  assert.equal(light.ok, true);
  assert.equal(dark.ok, true);
  assert.ok(light.svg.startsWith('<svg '));
  assert.ok(dark.svg.includes('#0B1120'));
  assert.equal(light.svg.includes('<foreignObject'), false);
  assert.equal(dark.svg.includes('<foreignObject'), false);
});

test('Markdown fence extraction, line-offset diagnostics, and entity locator work cleanly', async () => {
  const md = [
    '# System Design',
    '',
    '````markdown',
    '```specdraw slug="nested-ignore"',
    'not: valid: [',
    '```',
    '````',
    '',
    '```specdraw slug="checkout" theme="both"',
    'version: "0.1"',
    'meta:',
    '  titel: "Checkout"',
    'diagram:',
    '  kind: "flowchart"',
    '  nodes:',
    '    - { id: "pay", label: "Pay" }',
    '```',
    '',
    '```specdraw skip',
    'ignored: true',
    '```',
  ].join('\n');

  const fences = extractSpecdrawFences(md);
  assert.equal(fences.length, 2);
  assert.equal(fences[0].slug, 'checkout');
  assert.equal(fences[0].fenceLine, 9);
  assert.equal(fences[0].bodyStartLine, 10);
  assert.equal(fences[1].skip, true);

  const active = findFenceAtLine(fences, 14);
  assert.equal(active.slug, 'checkout');

  const engine = await SpecDrawWasmEngine.loadFromMedia(wasmPath, fontsDir);
  const rep = engine.validate(fences[0].body);
  const mapped = mapReportDiagnostics(
    fences[0].body,
    rep,
    fences[0].bodyStartLine - 1,
    md.split('\n'),
  );
  // `titel:` is body line 3 -> Markdown line 12 (0-based 11).
  assert.equal(mapped[0].line, 11);

  // Entity locator finds YAML and JSON node definitions accurately.
  assert.equal(locateEntityLine(fences[0].body, 'pay'), 7);
  const jsonDoc = JSON.stringify(
    {
      version: '0.1',
      meta: { title: 'JSON' },
      diagram: { kind: 'flowchart', nodes: [{ id: 'api_gw', label: 'Gateway' }] },
    },
    null,
    2,
  );
  const apiLine = locateEntityLine(jsonDoc, 'api_gw');
  assert.ok(apiLine !== null && jsonDoc.split('\n')[apiLine - 1].includes('"api_gw"'));
});

test('preview WebView HTML enforces strict nonce CSP, color-scheme, and zero unsafe-eval', () => {
  const html = buildPreviewHtml({
    cspSource: 'vscode-webview://test',
    nonce: 'test-nonce-123',
    initialThemeChoice: 'auto',
  });
  assert.ok(html.includes('<meta name="color-scheme" content="light dark" />'));
  assert.ok(html.includes("script-src 'nonce-test-nonce-123'"));
  assert.ok(html.includes('<script nonce="test-nonce-123">'));
  assert.equal(html.includes('unsafe-eval'), false);
  assert.equal(html.includes('blob:'), false);
  assert.ok(html.includes('jumpToNode'));
  assert.ok(html.includes('exportSvg'));
  assert.ok(html.includes('exportPng'));
  assert.ok(html.includes('rasterizePng'));
  assert.ok(html.includes('pngRendered'));
  assert.ok(html.includes("msg.type === 'diff'"));
  assert.ok(html.includes('exitDiff'));
});

test('real WASM bridge supports YAML<->JSON conversion, 9-source import, and embedded-font SVG', async () => {
  const engine = await SpecDrawWasmEngine.loadFromMedia(wasmPath, fontsDir);
  const archYaml = fs.readFileSync(
    path.join(repoRoot, 'fixtures', 'arch-engine.specdraw.yaml'),
    'utf-8',
  );

  // 1. Lossless YAML -> JSON -> YAML round-trip + invalid syntax rejection.
  const asJson = engine.convertFormat(archYaml, true);
  assert.equal(asJson.ok, true);
  assert.equal(asJson.format, 'json');
  const parsed = JSON.parse(asJson.output);
  assert.equal(parsed.diagram.kind, 'arch');

  const backYaml = engine.convertFormat(asJson.output, false);
  assert.equal(backYaml.ok, true);
  assert.equal(backYaml.format, 'yaml');
  assert.equal(engine.validate(backYaml.output).ok, true);

  const badFmt = engine.convertFormat('not: valid: [', true);
  assert.equal(badFmt.ok, false);
  assert.ok(badFmt.error);

  // 2. Auto-detect all 11 external source formats and verify rendered SVG.
  const importCases = [
    ['mermaid', fs.readFileSync(path.join(repoRoot, 'fixtures', 'mermaid', 'order-flow.mmd'), 'utf-8')],
    ['sql', fs.readFileSync(path.join(repoRoot, 'fixtures', 'sql', 'postgres-saas.sql'), 'utf-8')],
    ['prisma', fs.readFileSync(path.join(repoRoot, 'fixtures', 'prisma', 'saas-billing.prisma'), 'utf-8')],
    [
      'compose',
      fs.readFileSync(path.join(repoRoot, 'fixtures', 'compose', 'cloud-ai-stack.compose.yaml'), 'utf-8'),
    ],
    ['cargo', fs.readFileSync(path.join(repoRoot, 'Cargo.toml'), 'utf-8')],
    ['openapi', fs.readFileSync(path.join(repoRoot, 'fixtures', 'openapi', 'commerce-api.yaml'), 'utf-8')],
    [
      'k8s',
      fs.readFileSync(path.join(repoRoot, 'fixtures', 'k8s', 'cloud-ai-platform.k8s.yaml'), 'utf-8'),
    ],
    ['proto', fs.readFileSync(path.join(repoRoot, 'fixtures', 'proto', 'orders.proto'), 'utf-8')],
    [
      'graphql',
      fs.readFileSync(path.join(repoRoot, 'fixtures', 'graphql', 'commerce.graphql'), 'utf-8'),
    ],
    [
      'terraform',
      fs.readFileSync(path.join(repoRoot, 'fixtures', 'terraform', 'aws-cloud-stack.tf'), 'utf-8'),
    ],
    [
      'gha',
      fs.readFileSync(path.join(repoRoot, 'fixtures', 'gha', 'ci-cd-release.yml'), 'utf-8'),
    ],
  ];
  for (const [expectedFmt, src] of importCases) {
    const res = engine.importSource(src, { format: 'auto', enhance: true });
    assert.equal(res.ok, true, `import failed for ${expectedFmt}: ${res.error}`);
    assert.equal(res.source_format, expectedFmt);
    const rendered = engine.render(res.yaml, 'editorial-light');
    assert.equal(rendered.ok, true, `render failed for imported ${expectedFmt}`);
    assert.ok(rendered.svg.startsWith('<svg '));
  }

  // 3. Embedded SIL OFL font CSS injects cleanly for self-contained 2x PNG rasterization.
  const fontCss = await buildEmbeddedFontStyleCss(fontsDir);
  assert.ok(fontCss.includes("font-family:'Inter'"));
  assert.ok(fontCss.includes("font-family:'JetBrains Mono'"));
  assert.ok(fontCss.includes("font-family:'Noto Sans SC'"));
  const lightSvg = engine.render(archYaml, 'editorial-light').svg;
  const selfContained = embedFontsInSvg(lightSvg, fontCss);
  assert.ok(selfContained.includes('<style>@font-face'));
  assert.equal(selfContained.includes('<foreignObject'), false);
});

test('real WASM bridge computes three-tone visual diff and Git HEAD snapshot reader works end-to-end', async () => {
  const engine = await SpecDrawWasmEngine.loadFromMedia(wasmPath, fontsDir);
  const baseYaml = fs.readFileSync(
    path.join(repoRoot, 'fixtures', 'er-saas-billing.specdraw.yaml'),
    'utf-8',
  );

  // 1. Identical IR reports zero semantic changes and pure SVG without <foreignObject>.
  const unchanged = engine.diff(baseYaml, baseYaml, 'editorial-light');
  assert.equal(unchanged.ok, true);
  assert.equal(unchanged.diff.has_changes, false);
  assert.equal(unchanged.diff.has_breaking, false);
  assert.ok(unchanged.svg.startsWith('<svg '));
  assert.equal(unchanged.svg.includes('<foreignObject'), false);

  // 2. Modified IR (added table + removed column -> breaking) yields three-tone SVG + breaking flag.
  const asJson = JSON.parse(engine.convertFormat(baseYaml, true).output);
  asJson.diagram.entities[0].columns.pop();
  const removedEnt = asJson.diagram.entities.pop();
  asJson.diagram.relations = asJson.diagram.relations.filter(
    (r) => r.from !== removedEnt.id && r.to !== removedEnt.id,
  );
  asJson.diagram.entities.push({
    id: 'audit_events',
    name: 'audit_events',
    columns: [{ name: 'id', data_type: 'uuid', key: 'pk', nullable: false }],
  });
  const nextYaml = engine.convertFormat(JSON.stringify(asJson), false).output;

  const changed = engine.diff(baseYaml, nextYaml, 'editorial-dark');
  assert.equal(changed.ok, true);
  assert.equal(changed.diff.has_changes, true);
  assert.equal(changed.diff.has_breaking, true);
  assert.equal(changed.diff.counts.nodes_added, 1);
  assert.equal(changed.diff.counts.nodes_removed, 1);
  assert.equal(changed.diff.counts.nodes_modified, 1);
  assert.ok(changed.svg.includes('#0B1120'));
  assert.ok(changed.svg.includes('#16A34A'));
  assert.ok(changed.svg.includes('#D97706'));
  assert.ok(changed.svg.includes('#DC2626'));
  assert.equal(changed.svg.includes('<foreignObject'), false);

  // 3. Invalid IR fails cleanly with ok=false and descriptive error.
  const invalid = engine.diff('not: valid: [', nextYaml, 'doc');
  assert.equal(invalid.ok, false);
  assert.match(invalid.error, /old IR parse error/);

  // 4. readGitHeadContent reads committed HEAD from a real temporary Git repository.
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'specdraw-vscode-git-'));
  try {
    const git = (...args) =>
      execFileSync('git', args, { cwd: tmpDir, encoding: 'utf-8', stdio: ['ignore', 'pipe', 'pipe'] });
    git('init', '-b', 'main');
    git('config', 'user.email', 'test@specdraw.dev');
    git('config', 'user.name', 'SpecDraw Test');

    const diagramPath = path.join(tmpDir, 'docs', 'schema.specdraw.yaml');
    fs.mkdirSync(path.dirname(diagramPath), { recursive: true });
    fs.writeFileSync(diagramPath, baseYaml, 'utf-8');
    git('add', 'docs/schema.specdraw.yaml');
    git('commit', '-m', 'Initial schema');

    // Modify working tree without committing.
    fs.writeFileSync(diagramPath, nextYaml, 'utf-8');
    const head = await readGitHeadContent(diagramPath);
    assert.equal(head.ok, true);
    assert.equal(head.refLabel, 'HEAD:docs/schema.specdraw.yaml');
    assert.equal(head.content, baseYaml);

    const gitDiffRes = engine.diff(head.content, fs.readFileSync(diagramPath, 'utf-8'), 'editorial-light');
    assert.equal(gitDiffRes.ok, true);
    assert.equal(gitDiffRes.diff.has_breaking, true);

    // Untracked file fails cleanly.
    const untrackedPath = path.join(tmpDir, 'docs', 'new.specdraw.yaml');
    fs.writeFileSync(untrackedPath, nextYaml, 'utf-8');
    const untracked = await readGitHeadContent(untrackedPath);
    assert.equal(untracked.ok, false);
    assert.ok(untracked.error.length > 0);
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});
