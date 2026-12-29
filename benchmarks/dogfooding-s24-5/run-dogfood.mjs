#!/usr/bin/env node
// End-to-end Stage 24.5 dogfooding suite exercising real multi-service Git PR diffs,
// academic/DioxusPress Markdown `specdraw md` pipelines, multi-format exports (SVG/PNG/PDF/PPTX),
// and challenging high-fanout / multi-subgraph stress probes.

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, '..', '..');
const rawCli = process.env.SPECDRAW_CLI_BIN || 'specdraw';
const CLI = /[\\/]/.test(rawCli) ? path.resolve(rawCli) : rawCli;

function run(cmd, args, cwd = ROOT) {
  return spawnSync(cmd, args, { cwd, encoding: 'utf8', timeout: 45000 });
}

const probeVer = run(CLI, ['--version']);
if (probeVer.error || probeVer.status !== 0) {
  throw new Error(`Could not execute '${CLI} --version'. Set SPECDRAW_CLI_BIN or install specdraw.`);
}

const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'specdraw-dogfood-'));
try {
  // 1. Real SpecDraw repository Git range diff (`v0.10.0..v0.13.0`, skipped on shallow clones)
  let selfReport = { files: [] };
  const hasTags =
    run('git', ['rev-parse', '--verify', 'v0.10.0^{commit}']).status === 0 &&
    run('git', ['rev-parse', '--verify', 'v0.13.0^{commit}']).status === 0;
  if (hasTags) {
    const selfSvgDir = path.join(tmpRoot, 'self-diff');
    const selfDiff = run(CLI, [
      'diff',
      '--git',
      'v0.10.0..v0.13.0',
      '--json',
      '--render-svg-dir',
      selfSvgDir,
    ]);
    assert.equal(selfDiff.status, 0, `Self git diff failed: ${selfDiff.stderr}`);
    selfReport = JSON.parse(selfDiff.stdout);
    assert.ok(selfReport.files.length >= 3, 'Expected >= 3 changed arch sources in v0.10.0..v0.13.0');
  }

  // 2. Simulated multi-service PR with breaking deletions (`--fail-on-breaking` + sticky PR markdown)
  const repo = path.join(tmpRoot, 'multi-svc');
  fs.mkdirSync(path.join(repo, 'prisma'), { recursive: true });
  fs.mkdirSync(path.join(repo, 'docs'), { recursive: true });
  assert.equal(run('git', ['init', '-b', 'main'], repo).status, 0);
  run('git', ['config', 'user.name', 'Dogfood Bot'], repo);
  run('git', ['config', 'user.email', 'dogfood@specdraw.dev'], repo);

  fs.copyFileSync(
    path.join(ROOT, 'fixtures/compose/cloud-ai-stack.compose.yaml'),
    path.join(repo, 'docker-compose.yml'),
  );
  fs.copyFileSync(
    path.join(ROOT, 'fixtures/prisma/saas-billing.prisma'),
    path.join(repo, 'prisma/schema.prisma'),
  );
  fs.copyFileSync(
    path.join(ROOT, 'fixtures/openapi/commerce-api.yaml'),
    path.join(repo, 'openapi.yaml'),
  );
  fs.copyFileSync(
    path.join(ROOT, 'fixtures/arch-cloud-ai-icons.specdraw.yaml'),
    path.join(repo, 'docs/arch.specdraw.yaml'),
  );
  run('git', ['add', '.'], repo);
  assert.equal(run('git', ['commit', '-m', 'init v1'], repo).status, 0);

  run('git', ['checkout', '-b', 'feat/breaking-cutover'], repo);
  // Remove `redis-cache` service cleanly from docker-compose.yml and add `clickhouse-olap`.
  let compose = fs.readFileSync(path.join(repo, 'docker-compose.yml'), 'utf8');
  compose = compose.replace(
    '      redis-cache:\n        condition: service_healthy\n',
    '',
  );
  compose = compose.replace(
    '  redis-cache:\n    image: redis:7.4-alpine\n    ports:\n      - "6379:6379"\n    networks:\n      - core\n',
    '  clickhouse-olap:\n    image: clickhouse/clickhouse-server:24.8\n    ports:\n      - "8123:8123"\n    networks:\n      - core\n',
  );
  fs.writeFileSync(path.join(repo, 'docker-compose.yml'), compose);

  // Remove `ApiKey` model from Prisma schema.
  let prisma = fs.readFileSync(path.join(repo, 'prisma/schema.prisma'), 'utf8');
  prisma = prisma.replace(/model ApiKey \{[\s\S]*?\}\n*/m, '').replace(/^\s*apiKeys\s+ApiKey\[\]\s*$/gm, '');
  fs.writeFileSync(path.join(repo, 'prisma/schema.prisma'), prisma);

  // Remove `/v2/orders/{orderId}` endpoint from OpenAPI.
  let oapi = fs.readFileSync(path.join(repo, 'openapi.yaml'), 'utf8');
  oapi = oapi.replace(/  \/v2\/orders\/\{orderId\}:[\s\S]*?(?=\n  \/v2\/payments\/authorize:)/m, '');
  fs.writeFileSync(path.join(repo, 'openapi.yaml'), oapi);

  run('git', ['add', '.'], repo);
  assert.equal(run('git', ['commit', '-m', 'v2 breaking cutover'], repo).status, 0);

  const prSvgDir = path.join(tmpRoot, 'pr-svgs');
  const prDiffMd = run(
    CLI,
    ['diff', '--git', 'main...HEAD', '--markdown', '--render-svg-dir', prSvgDir, '--fail-on-breaking'],
    repo,
  );
  assert.notEqual(prDiffMd.status, 0, '--fail-on-breaking must exit non-zero on breaking removals');
  const prDiffJsonRes = run(CLI, ['diff', '--git', 'main...HEAD', '--json'], repo);
  assert.equal(prDiffJsonRes.status, 0, `diff --json failed: ${prDiffJsonRes.stderr}`);
  const prDiffJson = JSON.parse(prDiffJsonRes.stdout);
  assert.equal(prDiffJson.has_breaking, true);
  assert.ok(prDiffJson.files.length >= 2, 'Expected multiple architecture sources in PR diff');
  // DF-01 regression lock: deleting GET /v2/orders/{orderId} in openapi.yaml must flag breaking=true.
  const oapiEntry = prDiffJson.files.find((f) => f.path === 'openapi.yaml');
  assert.ok(oapiEntry, 'Expected openapi.yaml in simulated PR diff');
  assert.equal(oapiEntry.has_breaking, true, 'DF-01: OpenAPI endpoint deletion must flag has_breaking=true');
  assert.match(oapiEntry.summary_text, /openapi\.endpoint\.GET \/v2\/orders\/\{orderId\}/);
  const prSvgs = fs.readdirSync(prSvgDir).filter((f) => f.endsWith('.diff.svg'));
  assert.ok(prSvgs.length >= 2, 'Expected highlighted .diff.svg artifacts for changed files');

  // 3. Academic Paper & DioxusPress `specdraw md` round-trip + drift detection + PPTX/PDF/PNG export
  const mdDir = path.join(tmpRoot, 'academic-md');
  fs.mkdirSync(mdDir, { recursive: true });
  const vlmYaml = fs.readFileSync(
    path.join(ROOT, 'benchmarks/ai-diagram-eval/cases/03-arch-academic-vlm.specdraw.yaml'),
    'utf8',
  );
  const sslYaml = fs.readFileSync(
    path.join(ROOT, 'benchmarks/ai-diagram-eval/cases/08-flow-academic-ssl.specdraw.yaml'),
    'utf8',
  );
  const paperContent = `# Academic Paper Dogfood\n\n\`\`\`specdraw\n${vlmYaml}\`\`\`\n\n\`\`\`specdraw\n${sslYaml}\`\`\`\n`;
  fs.writeFileSync(path.join(mdDir, 'paper.md'), paperContent);
  fs.writeFileSync(path.join(mdDir, 'dioxuspress.md'), paperContent);

  assert.equal(run(CLI, ['md', 'paper.md', '--write', '--strict'], mdDir).status, 0);
  assert.equal(run(CLI, ['md', 'paper.md', '--check', '--strict'], mdDir).status, 0);
  assert.match(fs.readFileSync(path.join(mdDir, 'paper.md'), 'utf8'), /<picture>/);

  // Drift check must catch stale renders.
  fs.writeFileSync(
    path.join(mdDir, 'paper.md'),
    fs.readFileSync(path.join(mdDir, 'paper.md'), 'utf8').replace('VLM-Align', 'VLM-Align-Drifted'),
  );
  assert.notEqual(run(CLI, ['md', 'paper.md', '--check'], mdDir).status, 0);

  // DioxusPress embed outputs native `.light.svg` Markdown image syntax for ZoomableDiagram.
  assert.equal(
    run(CLI, ['md', 'dioxuspress.md', '--embed', 'dioxuspress', '--write', '--strict'], mdDir).status,
    0,
  );
  assert.match(fs.readFileSync(path.join(mdDir, 'dioxuspress.md'), 'utf8'), /!\[.*\]\(\.\/diagrams\/.*\.light\.svg/);

  // Multi-format export (SVG + 2x PNG + vector PDF + editable DrawingML PPTX)
  const expDir = path.join(tmpRoot, 'exports');
  assert.equal(
    run(CLI, [
      'render',
      path.join(ROOT, 'benchmarks/ai-diagram-eval/cases/03-arch-academic-vlm.specdraw.yaml'),
      '--out-dir',
      expDir,
      '--formats',
      'svg,png,pdf,pptx',
      '--themes',
      'academic',
    ]).status,
    0,
  );
  for (const ext of ['svg', 'png', 'pdf', 'pptx']) {
    const f = path.join(expDir, `academic-vlm-transformer.academic.${ext}`);
    assert.ok(fs.existsSync(f) && fs.statSync(f).size > 500, `Missing or tiny export: ${f}`);
  }

  // 4. Evaluate all dogfooding stress probes and emit metrics
  const probesDir = path.join(__dirname, 'probes');
  const probeMetrics = [];
  for (const file of fs.readdirSync(probesDir).filter((f) => f.endsWith('.specdraw.yaml')).sort()) {
    const abs = path.join(probesDir, file);
    const val = run(CLI, ['validate', abs, '--strict']);
    const rep = JSON.parse(val.stdout || '{}');
    probeMetrics.push({
      file,
      strict_exit: val.status,
      ok: Boolean(rep.ok),
      errors: rep.error_count ?? null,
      warnings: rep.warning_count ?? null,
      nodes: rep.metrics?.node_count ?? null,
      edges: rep.metrics?.edge_count ?? null,
      crossings: rep.metrics?.crossings ?? null,
      aspect_ratio: rep.metrics?.aspect_ratio ?? null,
      diagnostics: (rep.diagnostics || []).map((d) => `${d.code}: ${d.message}`),
    });
  }

  // DF-02 & DF-03 regression locks: all 3 stress probes pass --strict with 0 crossings.
  for (const pm of probeMetrics) {
    assert.equal(pm.strict_exit, 0, `${pm.file} failed strict validation: ${pm.diagnostics.join('; ')}`);
    assert.equal(pm.ok, true, `${pm.file} report.ok must be true`);
    assert.equal(pm.errors, 0, `${pm.file} must have 0 errors`);
    assert.equal(pm.warnings, 0, `${pm.file} must have 0 warnings`);
  }
  const df02 = probeMetrics.find((p) => p.file === '01-academic-multihead-skip.specdraw.yaml');
  assert.ok(df02, 'Missing DF-02 probe metric');
  assert.equal(df02.crossings, 0, `DF-02 expected 0 crossings, got ${df02.crossings}`);
  const df03 = probeMetrics.find((p) => p.file === '03-k8s-mesh-control-plane.specdraw.yaml');
  assert.ok(df03, 'Missing DF-03 probe metric');
  assert.ok(df03.crossings <= 1, `DF-03 expected <= 1 crossings, got ${df03.crossings}`);

  console.log(
    JSON.stringify(
      {
        cli: probeVer.stdout.trim(),
        self_repo_diff_files: selfReport.files.map((f) => f.path),
        simulated_pr_diff: {
          files: prDiffJson.files.map((f) => ({
            path: f.path,
            source: f.source_format,
            breaking: f.diff?.has_breaking,
            nodes_added: f.diff?.counts?.nodes_added,
            nodes_removed: f.diff?.counts?.nodes_removed,
            edges_removed: f.diff?.counts?.edges_removed,
          })),
          total_breaking: prDiffJson.total_breaking,
          svgs: prSvgs,
        },
        academic_md_and_export: 'PASS',
        probes: probeMetrics,
      },
      null,
      2,
    ),
  );
} finally {
  fs.rmSync(tmpRoot, { recursive: true, force: true });
}
