#!/usr/bin/env node
// Automated end-to-end regression suite for the official Typst WASM plugin (`@preview/specdraw`).
//
// Verifies:
// 1. `specdraw_typst.wasm` binary ABI (imports strictly limited to `typst_env`, zero WASI/JS imports,
//    exports match `lib.typ`, raw size well below Typst Universe's 15 MiB ceiling).
// 2. All 5 Typst examples (`arch`, `flowchart`, `sequence`, `academic-model`, `showcase`) compile
//    cleanly to vector PDF + PNG via real `typst compile` (zero CLI, zero Chromium).
// 3. Direct SVG inspection via `specdraw.render-svg`: 0 `<foreignObject>`, preserved `^{sup}`/`_{sub}`
//    spans, CJK + Latin + monospace Typst font stacks, zero leaked synthetic font sentinels.
// 4. Custom font pack (`fonts: (read("...", encoding: none), ...)`) end-to-end via `render_svg_with_fonts`.
// 5. Red -> Green reverse verification for `strict: true` lint failure & IR syntax error reporting.
// 6. Typst Universe staged bundle hygiene (`typst.toml`, `lib.typ`, `README.md`, `LICENSE`, `.wasm`).

import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..', '..');
const wasmPath = path.join(__dirname, 'specdraw_typst.wasm');
const fontsDir = path.join(repoRoot, 'crates', 'specdraw-core', 'assets', 'fonts');

let passed = 0;
function test(name, fn) {
  try {
    fn();
    passed += 1;
    console.log(`  ok - ${name}`);
  } catch (err) {
    console.error(`  FAIL - ${name}`);
    throw err;
  }
}

function runTypst(args, opts = {}) {
  return spawnSync('typst', args, {
    cwd: repoRoot,
    encoding: 'utf8',
    ...opts,
  });
}

console.log('Running SpecDraw Typst WASM plugin tests...');

// 0. Ensure `typst` CLI is available.
const typstVer = execFileSync('typst', ['--version'], { encoding: 'utf8' }).trim();
console.log(`  host typst: ${typstVer}`);

// 1. Inspect compiled WASM ABI and Typst Universe size budget.
test('specdraw_typst.wasm obeys typst_env-only ABI and < 15 MiB budget', () => {
  assert.ok(
    fs.existsSync(wasmPath),
    `Missing ${wasmPath}. Run ./packages/typst/build-wasm.sh first.`,
  );
  const wasmBytes = fs.readFileSync(wasmPath);
  const sizeMiB = wasmBytes.length / (1024 * 1024);
  console.log(`    specdraw_typst.wasm size: ${wasmBytes.length} bytes (${sizeMiB.toFixed(2)} MiB)`);
  assert.ok(wasmBytes.length > 50_000, 'WASM binary unexpectedly tiny');
  assert.ok(
    wasmBytes.length < 15 * 1024 * 1024,
    `WASM binary ${sizeMiB.toFixed(2)} MiB exceeds Typst Universe 15 MiB cap`,
  );

  const mod = new WebAssembly.Module(wasmBytes);
  const imports = WebAssembly.Module.imports(mod);
  assert.equal(imports.length, 2, `Expected exactly 2 typst_env imports, got ${JSON.stringify(imports)}`);
  const importNames = imports.map((i) => `${i.module}.${i.name}`).sort();
  assert.deepEqual(importNames, [
    'typst_env.wasm_minimal_protocol_send_result_to_host',
    'typst_env.wasm_minimal_protocol_write_args_to_buffer',
  ]);

  const exportNames = new Set(WebAssembly.Module.exports(mod).map((e) => e.name));
  for (const required of [
    'memory',
    'render_svg',
    'render_svg_with_fonts',
    'diff_svg',
    'diff_svg_with_fonts',
    'validate_json',
  ]) {
    assert.ok(exportNames.has(required), `Missing required WASM export: ${required}`);
  }
  assert.ok(!exportNames.has('wasm_render'), 'Browser C-ABI exports must not leak into typst-wasm build');
});

const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'specdraw-typst-test-'));

try {
  // 2. Compile all 5 official examples to vector PDF and PNG.
  for (const ex of ['arch', 'flowchart', 'sequence', 'academic-model', 'showcase']) {
    test(`example '${ex}.typ' compiles to crisp vector PDF & PNG via typst compile`, () => {
      const typPath = path.join(__dirname, 'examples', `${ex}.typ`);
      const pdfPath = path.join(tmpDir, `${ex}.pdf`);
      const pngPattern = path.join(tmpDir, `${ex}-{p}.png`);

      const pdfRes = runTypst(['compile', '--root', repoRoot, typPath, pdfPath]);
      assert.equal(
        pdfRes.status,
        0,
        `typst compile PDF failed for ${ex}:\nSTDOUT:\n${pdfRes.stdout}\nSTDERR:\n${pdfRes.stderr}`,
      );
      const pdfBytes = fs.readFileSync(pdfPath);
      assert.ok(pdfBytes.subarray(0, 5).toString('ascii') === '%PDF-', `${ex}.pdf missing %PDF- header`);
      assert.ok(pdfBytes.length > 4096, `${ex}.pdf unexpectedly small (${pdfBytes.length} bytes)`);

      const pngRes = runTypst([
        'compile',
        '--root',
        repoRoot,
        '--ppi',
        '144',
        '--ignore-system-fonts',
        '--font-path',
        fontsDir,
        typPath,
        pngPattern,
      ]);
      assert.equal(
        pngRes.status,
        0,
        `typst compile bundled-font PNG failed for ${ex}:\nSTDERR:\n${pngRes.stderr}`,
      );
      const firstPng = path.join(tmpDir, `${ex}-1.png`);
      assert.ok(fs.existsSync(firstPng), `Expected PNG page ${firstPng}`);
      const pngHeader = fs.readFileSync(firstPng).subarray(0, 8);
      assert.deepEqual(
        Array.from(pngHeader),
        [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a],
        `${ex}-1.png invalid PNG signature`,
      );
    });
  }

  // 3. Direct SVG invariants via `typst query` + `specdraw.render-svg` + `specdraw.validate`.
  test('render-svg emits 0 foreignObject, sup/sub tspans, Typst CJK/Sans/Mono stacks, and clean validate()', () => {
    const probeTyp = path.join(tmpDir, 'probe.typ');
    const libRel = path.relative(tmpDir, path.join(__dirname, 'lib.typ')).split(path.sep).join('/');
    // Place probe inside packages/typst/dist-probe or use --root /
    const probeInRepo = path.join(__dirname, '.tmp-probe.typ');
    const body = `
#import "lib.typ" as specdraw

#let src = \`\`\`yaml
version: "1.0"
meta:
  title: "注意力机制 O(n^{2}·d)"
  subtitle: "纯矢量 \`softmax(QK^{T}/d_{k})V\`"
theme:
  preset: academic
diagram:
  kind: flowchart
  direction: tb
  nodes:
    - id: qkv
      label: "线性投影 Q, K, V"
      subtitle: "x_{i} -> R^{d}"
    - id: attn
      label: "Scaled Dot-Product"
      subtitle: "score_{i,j} = q_{i}·k_{j}^{T}"
  edges:
    - from: qkv
      to: attn
      label: "H_{head} 通道"
      kind: main
\`\`\`

#let svg-str = str(specdraw.render-svg(src, font: "New Computer Modern"))
#let report = specdraw.validate(src)
#metadata((svg: svg-str, report: report)) <probe>
`;
    fs.writeFileSync(probeInRepo, body, 'utf8');
    try {
      const qRes = runTypst(['query', '--root', repoRoot, probeInRepo, '<probe>', '--field', 'value', '--one']);
      assert.equal(qRes.status, 0, `typst query failed:\n${qRes.stderr}`);
      const parsed = JSON.parse(qRes.stdout);
      const svg = parsed.svg;
      assert.ok(svg.includes('<svg'), 'missing <svg root');
      assert.ok(!svg.includes('<foreignObject'), 'SVG must never contain <foreignObject>');
      assert.ok(svg.includes('data-script="sup"'), 'SVG missing superscript tspan');
      assert.ok(svg.includes('data-script="sub"'), 'SVG missing subscript tspan');
      assert.ok(svg.includes("'New Computer Modern', 'Inter'"), 'SVG missing custom font stack');
      assert.ok(svg.includes("'Noto Sans SC', 'Noto Sans CJK SC'"), 'SVG missing CJK font stack');
      assert.ok(svg.includes("'JetBrains Mono', 'DejaVu Sans Mono'"), 'SVG missing Mono font stack');
      assert.ok(!svg.includes('SpecDrawSans'), 'synthetic sentinel SpecDrawSans leaked into SVG');
      assert.ok(!svg.includes('SpecDrawCJK'), 'synthetic sentinel SpecDrawCJK leaked into SVG');
      assert.ok(!svg.includes('SpecDrawMono'), 'synthetic sentinel SpecDrawMono leaked into SVG');
      assert.equal(parsed.report.ok, true, `validate() failed: ${JSON.stringify(parsed.report)}`);
      assert.equal(parsed.report.error_count, 0);
      const hasMissingGlyph = parsed.report.diagnostics.some((d) => d.code === 'MISSING_GLYPH');
      assert.equal(hasMissingGlyph, false, 'synthetic metrics must yield 0 MISSING_GLYPH');
    } finally {
      fs.rmSync(probeInRepo, { force: true });
    }
    void probeTyp;
    void libRel;
  });

  // 4. Custom binary font pack (`fonts: (read(..., encoding: none), ...)`) end-to-end.
  test('render_svg_with_fonts accepts real bundled TTF/OTF bytes passed from Typst', () => {
    const fontProbe = path.join(__dirname, '.tmp-font-pack.typ');
    const outPdf = path.join(tmpDir, 'font-pack.pdf');
    fs.writeFileSync(
      fontProbe,
      `
#import "lib.typ" as specdraw

#let custom-fonts = (
  read("../../crates/specdraw-core/assets/fonts/Inter-Regular.ttf", encoding: none),
  read("../../crates/specdraw-core/assets/fonts/Inter-Bold.ttf", encoding: none),
  read("../../crates/specdraw-core/assets/fonts/JetBrainsMono-Regular.ttf", encoding: none),
)

#specdraw.render(
  \`\`\`yaml
  version: "1.0"
  meta:
    title: "Exact Bundled Inter Metrics"
  diagram:
    kind: flowchart
    direction: tb
    nodes:
      - id: a
        label: "Exact Inter Shaping"
        subtitle: "\`Inter-Regular.ttf\` + \`JetBrainsMono\`"
      - id: b
        label: "Pure Vector Output"
    edges:
      - from: a
        to: b
        kind: main
  \`\`\`
  ,
  fonts: custom-fonts,
  strict: true,
  width: 90%,
)
`,
      'utf8',
    );
    try {
      const res = runTypst(['compile', '--root', repoRoot, fontProbe, outPdf]);
      assert.equal(res.status, 0, `custom font pack compile failed:\n${res.stderr}`);
      assert.ok(fs.readFileSync(outPdf).length > 3000);
    } finally {
      fs.rmSync(fontProbe, { force: true });
    }
  });

  // 5. Red -> Green reverse verification: strict warning rejection & IR syntax diagnostics.
  test('strict: true rejects lint warnings (red) and passes once fixed (green)', () => {
    const strictProbe = path.join(__dirname, '.tmp-strict.typ');
    const outPdf = path.join(tmpDir, 'strict.pdf');

    const wideDoc = `
#import "lib.typ" as specdraw
#specdraw.render(
  \`\`\`yaml
  version: "1.0"
  meta:
    title: "Wide Chain"
  diagram:
    kind: flowchart
    direction: lr
    nodes:
      - id: a
        label: "Alpha"
      - id: b
        label: "Beta"
      - id: c
        label: "Gamma"
    edges:
      - from: a
        to: b
        kind: main
      - from: b
        to: c
        kind: main
  \`\`\`,
  strict: true,
)
`;
    fs.writeFileSync(strictProbe, wideDoc, 'utf8');
    try {
      const red = runTypst(['compile', '--root', repoRoot, strictProbe, outPdf]);
      assert.notEqual(red.status, 0, 'strict: true MUST fail on ASPECT_RATIO_OUT_OF_RANGE warning');
      assert.ok(
        red.stderr.includes('strict mode') || red.stderr.includes('AspectRatioOutOfRange'),
        `expected strict mode diagnostic in stderr, got:\n${red.stderr}`,
      );

      // Fix direction: lr -> tb => turns green!
      fs.writeFileSync(strictProbe, wideDoc.replace('direction: lr', 'direction: tb'), 'utf8');
      const green = runTypst(['compile', '--root', repoRoot, strictProbe, outPdf]);
      assert.equal(green.status, 0, `fixed diagram MUST pass strict mode:\n${green.stderr}`);
    } finally {
      fs.rmSync(strictProbe, { force: true });
    }
  });

  test('invalid IR syntax fails typst compile with structured line/column error', () => {
    const badProbe = path.join(__dirname, '.tmp-bad-ir.typ');
    const outPdf = path.join(tmpDir, 'bad.pdf');
    fs.writeFileSync(
      badProbe,
      `
#import "lib.typ" as specdraw
#specdraw.render("version: \\"1.0\\"\\ndiagram:\\n  kind: unknown_kind\\n")
`,
      'utf8',
    );
    try {
      const res = runTypst(['compile', '--root', repoRoot, badProbe, outPdf]);
      assert.notEqual(res.status, 0, 'invalid IR must fail compilation');
      assert.ok(
        res.stderr.includes('SpecDraw IR') || res.stderr.includes('unknown_kind'),
        `expected actionable SpecDraw IR error, got:\n${res.stderr}`,
      );
    } finally {
      fs.rmSync(badProbe, { force: true });
    }
  });

  // 6. Verify typst.toml manifest & staged bundle hygiene (when staged dir exists).
  test('typst.toml manifest declares required Typst Universe fields', () => {
    const toml = fs.readFileSync(path.join(__dirname, 'typst.toml'), 'utf8');
    for (const needle of [
      'name = "specdraw"',
      'entrypoint = "lib.typ"',
      'license = "MIT"',
      'categories = ["visualization", "integration"]',
      'compiler = "0.13.0"',
      'exclude = [',
    ]) {
      assert.ok(toml.includes(needle), `typst.toml missing required field: ${needle}`);
    }
    const stagedDir = path.join(__dirname, 'dist', 'specdraw-0.1.0');
    if (fs.existsSync(stagedDir)) {
      const entries = fs.readdirSync(stagedDir).sort();
      assert.deepEqual(entries, [
        'LICENSE',
        'README.md',
        'lib.typ',
        'specdraw_typst.wasm',
        'typst.toml',
      ]);
    }
  });
} finally {
  fs.rmSync(tmpDir, { recursive: true, force: true });
}

console.log(`All ${passed} SpecDraw Typst WASM plugin tests passed.`);
