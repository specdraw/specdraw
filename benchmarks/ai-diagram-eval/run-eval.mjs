#!/usr/bin/env node
// Reproducible 15-case engineering & academic diagram benchmark comparing
// idiomatic Mermaid (`mmdc`) against SpecDraw declarative IR + 8-gate geometric lint.
//
// Usage:
//   node benchmarks/ai-diagram-eval/run-eval.mjs [--skip-mmdc] [--json-out results.json] [--specdraw-bin specdraw]

import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const CASES_DIR = path.join(__dirname, 'cases');
const PROMPTS_PATH = path.join(__dirname, 'prompts.json');

function parseArgs(argv) {
  let skipMmdc = false;
  let jsonOut = '';
  let specdrawBin = process.env.SPECDRAW_CLI_BIN || 'specdraw';
  let mmdcBin = process.env.MMDC_BIN || 'mmdc';
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--skip-mmdc') {
      skipMmdc = true;
    } else if (arg === '--json-out') {
      jsonOut = argv[++i] || '';
    } else if (arg === '--specdraw-bin') {
      specdrawBin = argv[++i] || 'specdraw';
    } else if (arg === '--mmdc-bin') {
      mmdcBin = argv[++i] || 'mmdc';
    } else if (arg === '-h' || arg === '--help') {
      console.log(
        'Usage: node benchmarks/ai-diagram-eval/run-eval.mjs [--skip-mmdc] [--json-out PATH] [--specdraw-bin BIN]',
      );
      process.exit(0);
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  return { skipMmdc, jsonOut, specdrawBin, mmdcBin };
}

function cmdVersion(bin, args = ['--version']) {
  const res = spawnSync(bin, args, { encoding: 'utf8', timeout: 10000 });
  if (res.error || res.status !== 0) return null;
  return (res.stdout || res.stderr || '').trim().split('\n')[0];
}

function inspectSvg(svgPath) {
  const svg = fs.readFileSync(svgPath, 'utf8');
  const foreignObjectCount = (svg.match(/<foreignObject\b/gi) || []).length;
  const viewBoxMatch = svg.match(/viewBox="([^"]+)"/i);
  let width = null;
  let height = null;
  if (viewBoxMatch) {
    const parts = viewBoxMatch[1].trim().split(/[\s,]+/).map(Number);
    if (parts.length === 4 && parts.every(Number.isFinite)) {
      width = Math.round(parts[2]);
      height = Math.round(parts[3]);
    }
  }
  const aspectRatio = width && height ? Number((width / height).toFixed(2)) : null;
  return {
    bytes: Buffer.byteLength(svg, 'utf8'),
    foreign_object_count: foreignObjectCount,
    portable_pure_svg: foreignObjectCount === 0,
    width,
    height,
    aspect_ratio: aspectRatio,
  };
}

function evalSpecdrawCase(specdrawBin, caseId, yamlPath, mmdPath, tmpDir) {
  const outDir = path.join(tmpDir, 'specdraw', caseId);
  fs.mkdirSync(outDir, { recursive: true });

  const tVal0 = performance.now();
  const valRes = spawnSync(specdrawBin, ['validate', yamlPath, '--strict'], {
    encoding: 'utf8',
    timeout: 30000,
  });
  const validateMs = Number((performance.now() - tVal0).toFixed(1));
  let report = null;
  try {
    report = JSON.parse(valRes.stdout || '{}');
  } catch {
    report = null;
  }

  const tSvg0 = performance.now();
  const svgRes = spawnSync(
    specdrawBin,
    ['render', yamlPath, '--out-dir', outDir, '--stem', caseId, '--formats', 'svg', '--themes', 'light'],
    { encoding: 'utf8', timeout: 30000 },
  );
  const svgMs = Number((performance.now() - tSvg0).toFixed(1));

  const tPng0 = performance.now();
  const pngRes = spawnSync(
    specdrawBin,
    ['render', yamlPath, '--out-dir', outDir, '--stem', caseId, '--formats', 'png', '--themes', 'light'],
    { encoding: 'utf8', timeout: 30000 },
  );
  const pngMs = Number((performance.now() - tPng0).toFixed(1));

  const svgPath = path.join(outDir, `${caseId}.light.svg`);
  const pngPath = path.join(outDir, `${caseId}.light.png`);
  const svgInfo = fs.existsSync(svgPath) ? inspectSvg(svgPath) : null;
  const pngBytes = fs.existsSync(pngPath) ? fs.statSync(pngPath).size : 0;

  // Also test deterministic Mermaid -> SpecDraw import self-check.
  const importedPath = path.join(outDir, `${caseId}.imported.specdraw.yaml`);
  const impRes = spawnSync(
    specdrawBin,
    ['import', mmdPath, '--from', 'mermaid', '--enhance', '--out', importedPath],
    { encoding: 'utf8', timeout: 30000 },
  );
  let importOk = impRes.status === 0;
  let importErrors = null;
  if (importOk && fs.existsSync(importedPath)) {
    const impVal = spawnSync(specdrawBin, ['validate', importedPath], {
      encoding: 'utf8',
      timeout: 30000,
    });
    try {
      const impRep = JSON.parse(impVal.stdout || '{}');
      importErrors = impRep.error_count ?? 0;
      importOk = Boolean(impRep.ok);
    } catch {
      importOk = false;
    }
  }

  return {
    valid: valRes.status === 0 && Boolean(report?.ok),
    strict_pass: valRes.status === 0 && (report?.error_count ?? 1) === 0 && (report?.warning_count ?? 1) === 0,
    error_count: report?.error_count ?? null,
    warning_count: report?.warning_count ?? null,
    nodes: report?.metrics?.node_count ?? null,
    edges: report?.metrics?.edge_count ?? null,
    crossings: report?.metrics?.crossings ?? null,
    validate_ms: validateMs,
    svg_ms: svgRes.status === 0 ? svgMs : null,
    png_ms: pngRes.status === 0 ? pngMs : null,
    svg: svgInfo,
    png_bytes: pngBytes,
    mermaid_import_ok: importOk,
    mermaid_import_errors: importErrors,
  };
}

function evalMmdcCase(mmdcBin, caseId, mmdPath, tmpDir) {
  const outDir = path.join(tmpDir, 'mmdc', caseId);
  fs.mkdirSync(outDir, { recursive: true });
  const svgPath = path.join(outDir, `${caseId}.svg`);
  const pngPath = path.join(outDir, `${caseId}.png`);

  const tSvg0 = performance.now();
  const svgRes = spawnSync(mmdcBin, ['-i', mmdPath, '-o', svgPath, '-q'], {
    encoding: 'utf8',
    timeout: 45000,
  });
  const svgMs = Number((performance.now() - tSvg0).toFixed(1));

  const tPng0 = performance.now();
  const pngRes = spawnSync(mmdcBin, ['-i', mmdPath, '-o', pngPath, '-s', '2', '-q'], {
    encoding: 'utf8',
    timeout: 45000,
  });
  const pngMs = Number((performance.now() - tPng0).toFixed(1));

  const svgInfo = svgRes.status === 0 && fs.existsSync(svgPath) ? inspectSvg(svgPath) : null;
  const pngBytes = pngRes.status === 0 && fs.existsSync(pngPath) ? fs.statSync(pngPath).size : 0;

  return {
    valid: svgRes.status === 0 && Boolean(svgInfo),
    svg_ms: svgRes.status === 0 ? svgMs : null,
    png_ms: pngRes.status === 0 ? pngMs : null,
    svg: svgInfo,
    png_bytes: pngBytes,
    geometric_lint_gates: 0,
    stderr_summary:
      svgRes.status !== 0 ? String(svgRes.stderr || svgRes.stdout || '').trim().slice(0, 240) : '',
  };
}

function median(values) {
  const sorted = values.filter((v) => typeof v === 'number' && Number.isFinite(v)).sort((a, b) => a - b);
  if (sorted.length === 0) return null;
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 0
    ? Number(((sorted[mid - 1] + sorted[mid]) / 2).toFixed(1))
    : Number(sorted[mid].toFixed(1));
}

function main() {
  const { skipMmdc, jsonOut, specdrawBin, mmdcBin } = parseArgs(process.argv.slice(2));
  const spec = JSON.parse(fs.readFileSync(PROMPTS_PATH, 'utf8'));
  const specdrawVer = cmdVersion(specdrawBin);
  if (!specdrawVer) {
    throw new Error(`Could not execute '${specdrawBin} --version'. Pass --specdraw-bin <PATH>.`);
  }
  const mmdcVer = skipMmdc ? null : cmdVersion(mmdcBin);
  const runMmdc = !skipMmdc && Boolean(mmdcVer);

  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'specdraw-eval-'));
  try {
    const results = [];
    for (const item of spec.cases) {
      const yamlPath = path.join(CASES_DIR, `${item.id}.specdraw.yaml`);
      const mmdPath = path.join(CASES_DIR, `${item.id}.mmd`);
      if (!fs.existsSync(yamlPath)) throw new Error(`Missing SpecDraw case: ${yamlPath}`);
      if (!fs.existsSync(mmdPath)) throw new Error(`Missing Mermaid case: ${mmdPath}`);

      const sd = evalSpecdrawCase(specdrawBin, item.id, yamlPath, mmdPath, tmpDir);
      const mm = runMmdc ? evalMmdcCase(mmdcBin, item.id, mmdPath, tmpDir) : null;
      results.push({ ...item, specdraw: sd, mermaid: mm });
    }

    const total = results.length;
    const summary = {
      generated_at: new Date().toISOString(),
      environment: {
        platform: `${process.platform}-${process.arch}`,
        node: process.version,
        specdraw: specdrawVer,
        mmdc: mmdcVer || (skipMmdc ? 'skipped' : 'not-installed'),
      },
      totals: {
        cases: total,
        specdraw_valid: results.filter((r) => r.specdraw.valid).length,
        specdraw_strict_zero_warn: results.filter((r) => r.specdraw.strict_pass).length,
        specdraw_pure_svg: results.filter((r) => r.specdraw.svg?.portable_pure_svg).length,
        specdraw_aspect_in_band: results.filter(
          (r) => r.specdraw.svg?.aspect_ratio >= 0.45 && r.specdraw.svg?.aspect_ratio <= 2.6,
        ).length,
        specdraw_zero_crossings: results.filter((r) => r.specdraw.crossings === 0).length,
        specdraw_mermaid_import_ok: results.filter((r) => r.specdraw.mermaid_import_ok).length,
        specdraw_median_svg_ms: median(results.map((r) => r.specdraw.svg_ms)),
        specdraw_median_png_ms: median(results.map((r) => r.specdraw.png_ms)),
        specdraw_median_svg_kb: median(
          results.map((r) => (r.specdraw.svg ? r.specdraw.svg.bytes / 1024 : null)),
        ),
        mermaid_valid: runMmdc ? results.filter((r) => r.mermaid?.valid).length : null,
        mermaid_pure_svg: runMmdc
          ? results.filter((r) => r.mermaid?.svg?.portable_pure_svg).length
          : null,
        mermaid_aspect_in_band: runMmdc
          ? results.filter(
              (r) => r.mermaid?.svg?.aspect_ratio >= 0.45 && r.mermaid?.svg?.aspect_ratio <= 2.6,
            ).length
          : null,
        mermaid_total_foreign_objects: runMmdc
          ? results.reduce((acc, r) => acc + (r.mermaid?.svg?.foreign_object_count || 0), 0)
          : null,
        mermaid_median_svg_ms: runMmdc ? median(results.map((r) => r.mermaid?.svg_ms)) : null,
        mermaid_median_png_ms: runMmdc ? median(results.map((r) => r.mermaid?.png_ms)) : null,
        mermaid_median_svg_kb: runMmdc
          ? median(results.map((r) => (r.mermaid?.svg ? r.mermaid.svg.bytes / 1024 : null)))
          : null,
      },
      results,
    };

    if (jsonOut) {
      fs.mkdirSync(path.dirname(path.resolve(jsonOut)), { recursive: true });
      fs.writeFileSync(jsonOut, JSON.stringify(summary, null, 2) + '\n', 'utf8');
    }

    console.log(JSON.stringify(summary.totals, null, 2));
    if (summary.totals.specdraw_strict_zero_warn !== total) {
      const failing = results
        .filter((r) => !r.specdraw.strict_pass)
        .map((r) => `${r.id} (err=${r.specdraw.error_count}, warn=${r.specdraw.warning_count})`);
      throw new Error(`SpecDraw strict lint failed on: ${failing.join(', ')}`);
    }
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

try {
  main();
} catch (err) {
  console.error(`error: ${err.message}`);
  process.exit(1);
}
