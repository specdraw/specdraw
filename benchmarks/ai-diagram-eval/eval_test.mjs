// Fast deterministic integrity check for benchmarks/ai-diagram-eval/.
// Verifies all 15 prompt entries, paired .mmd / .specdraw.yaml files, and runs
// `run-eval.mjs --skip-mmdc` when a compiled `specdraw` CLI is available.

import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const PROMPTS = JSON.parse(fs.readFileSync(path.join(__dirname, 'prompts.json'), 'utf8'));

assert.equal(PROMPTS.cases.length, 15, 'Benchmark must define exactly 15 engineering & academic cases');
const kinds = new Set();
for (const c of PROMPTS.cases) {
  assert.ok(c.id && c.prompt && c.kind, `Incomplete prompt entry: ${JSON.stringify(c)}`);
  kinds.add(c.kind);
  const yamlPath = path.join(__dirname, 'cases', `${c.id}.specdraw.yaml`);
  const mmdPath = path.join(__dirname, 'cases', `${c.id}.mmd`);
  assert.ok(fs.existsSync(yamlPath), `Missing SpecDraw case ${yamlPath}`);
  assert.ok(fs.existsSync(mmdPath), `Missing Mermaid case ${mmdPath}`);
  assert.ok(fs.statSync(yamlPath).size > 200, `SpecDraw case too small: ${yamlPath}`);
  assert.ok(fs.statSync(mmdPath).size > 100, `Mermaid case too small: ${mmdPath}`);
}
assert.ok(kinds.size >= 8, `Benchmark must cover >= 8 diagram kinds, got ${kinds.size}`);

// Run the real SpecDraw CLI evaluator if installed or provided via SPECDRAW_CLI_BIN.
const rawCliBin = process.env.SPECDRAW_CLI_BIN || 'specdraw';
const cliBin = /[\\/]/.test(rawCliBin) ? path.resolve(rawCliBin) : rawCliBin;
const probe = spawnSync(cliBin, ['--version'], { encoding: 'utf8' });
if (!probe.error && probe.status === 0) {
  const out = execFileSync(
    'node',
    [path.join(__dirname, 'run-eval.mjs'), '--skip-mmdc', '--specdraw-bin', cliBin],
    { encoding: 'utf8' },
  );
  const totals = JSON.parse(out);
  assert.equal(totals.cases, 15);
  assert.equal(totals.specdraw_strict_zero_warn, 15);
  assert.equal(totals.specdraw_pure_svg, 15);
  console.log(`PASS: benchmarks/ai-diagram-eval verified (15/15 strict zero-warning, 15/15 pure SVG, median ${totals.specdraw_median_svg_ms} ms)`);
} else {
  console.log('PASS: benchmarks/ai-diagram-eval manifest & 15 paired cases verified (specdraw binary not on PATH)');
}
