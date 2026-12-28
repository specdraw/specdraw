// Strict-CSP, zero-'unsafe-eval' VS Code WebView preview template.
// Follows Modern Web Guidance (`<meta name="color-scheme" content="light dark">`,
// nonce-gated scripts, explicit host theme messaging, and DOM-safe textContent sinks).

export interface PreviewHtmlOptions {
  cspSource: string;
  nonce: string;
  initialThemeChoice: string;
}

export function buildPreviewHtml(opts: PreviewHtmlOptions): string {
  const { cspSource, nonce, initialThemeChoice } = opts;
  const csp = [
    "default-src 'none'",
    `style-src ${cspSource} 'unsafe-inline'`,
    `script-src 'nonce-${nonce}'`,
    `img-src ${cspSource} data:`,
    `font-src ${cspSource}`,
    "object-src 'none'",
    "base-uri 'none'",
  ].join('; ');

  const safeTheme = ['auto', 'doc', 'editorial-light', 'editorial-dark', 'blueprint', 'academic', 'sketch'].includes(
    initialThemeChoice,
  )
    ? initialThemeChoice
    : 'auto';

  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <meta name="color-scheme" content="light dark" />
  <meta http-equiv="Content-Security-Policy" content="${csp}" />
  <title>SpecDraw Preview</title>
  <style>
    :root {
      color-scheme: light dark;
      --bg: var(--vscode-editor-background, #ffffff);
      --fg: var(--vscode-editor-foreground, #1e293b);
      --border: var(--vscode-panel-border, rgba(148, 163, 184, 0.3));
      --surface: var(--vscode-sideBar-background, rgba(148, 163, 184, 0.08));
      --btn-bg: var(--vscode-button-secondaryBackground, rgba(148, 163, 184, 0.16));
      --btn-fg: var(--vscode-button-secondaryForeground, inherit);
      --btn-hover: var(--vscode-button-secondaryHoverBackground, rgba(148, 163, 184, 0.28));
      --accent: var(--vscode-focusBorder, #2563eb);
      --ok: #16a34a;
      --warn: #d97706;
      --err: #dc2626;
    }

    * { box-sizing: border-box; }
    html, body {
      margin: 0;
      padding: 0;
      width: 100%;
      height: 100%;
      overflow: hidden;
      background: var(--bg);
      color: var(--fg);
      font-family: var(--vscode-font-family, system-ui, -apple-system, sans-serif);
      font-size: 12px;
      display: flex;
      flex-direction: column;
    }

    .toolbar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      border-block-end: 1px solid var(--border);
      background: var(--surface);
      flex-shrink: 0;
      flex-wrap: wrap;
    }

    .toolbar-group {
      display: flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    .badge {
      display: inline-flex;
      align-items: center;
      padding: 2px 7px;
      border-radius: 999px;
      font-weight: 600;
      font-size: 11px;
      white-space: nowrap;
    }
    .badge.ok { background: color-mix(in srgb, var(--ok) 18%, transparent); color: var(--ok); }
    .badge.warn { background: color-mix(in srgb, var(--warn) 20%, transparent); color: var(--warn); }
    .badge.err { background: color-mix(in srgb, var(--err) 20%, transparent); color: var(--err); }
    .badge.added { background: color-mix(in srgb, #16a34a 18%, transparent); color: #16a34a; }
    .badge.modified { background: color-mix(in srgb, #d97706 20%, transparent); color: #d97706; }
    .badge.removed { background: color-mix(in srgb, #dc2626 20%, transparent); color: #dc2626; }
    .badge.breaking { background: #991b1b; color: #ffffff; }
    .diff-badges { display: inline-flex; align-items: center; gap: 4px; flex-wrap: wrap; }
    .diff-badges[hidden] { display: none; }
    #exit-diff-btn[hidden] { display: none; }

    .meta {
      opacity: 0.78;
      font-size: 11px;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }

    select, button {
      font: inherit;
      font-size: 11px;
      color: var(--btn-fg);
      background: var(--btn-bg);
      border: 1px solid var(--border);
      border-radius: 5px;
      padding: 3px 8px;
      cursor: pointer;
    }
    button:hover, select:hover { background: var(--btn-hover); }
    button:focus-visible, select:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }

    .stage {
      position: relative;
      flex: 1;
      overflow: hidden;
      cursor: grab;
      user-select: none;
      background-color: var(--bg);
      background-image: radial-gradient(color-mix(in srgb, var(--fg) 14%, transparent) 1px, transparent 1px);
      background-size: 20px 20px;
    }
    .stage:active { cursor: grabbing; }
    .stage[data-canvas-theme="light"] { background-color: #f8fafc; }
    .stage[data-canvas-theme="dark"] { background-color: #090e1a; }

    .transform-layer {
      position: absolute;
      inset-block-start: 0;
      inset-inline-start: 0;
      transform-origin: 0 0;
      will-change: transform;
    }

    #svg-host svg {
      display: block;
      filter: drop-shadow(0 6px 24px rgba(15, 23, 42, 0.14));
    }
    #svg-host [data-node] { cursor: pointer; }

    .zoom-bar {
      position: absolute;
      inset-block-end: 12px;
      inset-inline-end: 12px;
      display: flex;
      gap: 4px;
      padding: 4px;
      border-radius: 8px;
      background: color-mix(in srgb, var(--bg) 90%, transparent);
      border: 1px solid var(--border);
      backdrop-filter: blur(8px);
    }

    .diag-bar {
      max-height: 120px;
      overflow-y: auto;
      border-block-start: 1px solid var(--border);
      background: var(--surface);
      padding: 6px 10px;
      display: flex;
      flex-direction: column;
      gap: 4px;
      flex-shrink: 0;
    }
    .diag-bar[hidden] { display: none; }

    .diag-row {
      display: flex;
      align-items: baseline;
      gap: 6px;
      text-align: start;
      background: transparent;
      border: none;
      padding: 2px 4px;
      border-radius: 4px;
      color: var(--fg);
      width: 100%;
    }
    .diag-row.is-clickable:hover { background: var(--btn-bg); }
    .diag-code { font-family: var(--vscode-editor-font-family, monospace); font-weight: 600; font-size: 11px; flex-shrink: 0; }
    .diag-code.is-err { color: var(--err); }
    .diag-code.is-warn { color: var(--warn); }
    .diag-code.is-add { color: #16a34a; }
    .diag-code.is-mod { color: #d97706; }
    .diag-code.is-rem { color: #dc2626; }
    .diag-sug { opacity: 0.75; }

    .empty-state {
      position: absolute;
      inset: 0;
      display: flex;
      align-items: center;
      justify-content: center;
      text-align: center;
      padding: 24px;
      opacity: 0.72;
      pointer-events: none;
    }
    .empty-state[hidden] { display: none; }
  </style>
</head>
<body>
  <header class="toolbar">
    <div class="toolbar-group">
      <span id="status-badge" class="badge ok">SpecDraw Ready</span>
      <span id="diff-badges" class="diff-badges" hidden></span>
      <span id="meta-label" class="meta">Zero-backend WASM preview</span>
    </div>
    <div class="toolbar-group">
      <button id="exit-diff-btn" type="button" hidden>Live Preview</button>
      <select id="theme-select" aria-label="Diagram theme">
        <option value="auto"${safeTheme === 'auto' ? ' selected' : ''}>Theme: Auto (VS Code)</option>
        <option value="doc"${safeTheme === 'doc' ? ' selected' : ''}>Theme: Document</option>
        <option value="editorial-light"${safeTheme === 'editorial-light' ? ' selected' : ''}>Editorial Light</option>
        <option value="editorial-dark"${safeTheme === 'editorial-dark' ? ' selected' : ''}>Editorial Dark</option>
        <option value="blueprint"${safeTheme === 'blueprint' ? ' selected' : ''}>Blueprint</option>
        <option value="academic"${safeTheme === 'academic' ? ' selected' : ''}>Academic</option>
        <option value="sketch"${safeTheme === 'sketch' ? ' selected' : ''}>Sketch</option>
      </select>
      <button id="fit-btn" type="button">Fit</button>
      <button id="export-svg-btn" type="button">Export SVG</button>
      <button id="export-png-btn" type="button">Export PNG (2×)</button>
    </div>
  </header>

  <main id="stage" class="stage" data-canvas-theme="light">
    <div id="empty-state" class="empty-state">Open a .specdraw.yaml, .specdraw.json, .specdraw, or Markdown file with a \`\`\`specdraw block.</div>
    <div id="transform-layer" class="transform-layer">
      <div id="svg-host" data-flow-mode="auto"></div>
    </div>
    <div class="zoom-bar" data-no-pan="true">
      <button id="zoom-out-btn" type="button" aria-label="Zoom out">-</button>
      <button id="zoom-reset-btn" type="button" aria-label="Reset zoom"><span id="zoom-readout">100%</span></button>
      <button id="zoom-in-btn" type="button" aria-label="Zoom in">+</button>
    </div>
  </main>

  <section id="diag-bar" class="diag-bar" hidden aria-live="polite"></section>

  <script nonce="${nonce}">
    (function () {
      const vscode = acquireVsCodeApi();
      const stage = document.getElementById('stage');
      const transformLayer = document.getElementById('transform-layer');
      const svgHost = document.getElementById('svg-host');
      const emptyState = document.getElementById('empty-state');
      const statusBadge = document.getElementById('status-badge');
      const diffBadges = document.getElementById('diff-badges');
      const exitDiffBtn = document.getElementById('exit-diff-btn');
      const metaLabel = document.getElementById('meta-label');
      const themeSelect = document.getElementById('theme-select');
      const diagBar = document.getElementById('diag-bar');
      const zoomReadout = document.getElementById('zoom-readout');

      const MIN_ZOOM = 0.12;
      const MAX_ZOOM = 6.0;
      const camera = { zoom: 1.0, panX: 24, panY: 24 };
      let diagramWidth = 0;
      let diagramHeight = 0;
      let hasFittedOnce = false;
      let rafId = null;
      let panState = null;

      function clamp(v, lo, hi) {
        return Math.min(Math.max(v, lo), hi);
      }

      function applyCamera() {
        transformLayer.style.transform =
          'matrix(' + camera.zoom.toFixed(4) + ', 0, 0, ' + camera.zoom.toFixed(4) + ', ' +
          camera.panX.toFixed(2) + ', ' + camera.panY.toFixed(2) + ')';
        zoomReadout.textContent = Math.round(camera.zoom * 100) + '%';
      }

      function scheduleCamera() {
        if (rafId !== null) return;
        rafId = requestAnimationFrame(function () {
          rafId = null;
          applyCamera();
        });
      }

      function fitCanvas() {
        const rect = stage.getBoundingClientRect();
        if (!diagramWidth || !diagramHeight || rect.width < 32 || rect.height < 32) return;
        const pad = 24;
        const availW = Math.max(64, rect.width - pad * 2);
        const availH = Math.max(64, rect.height - pad * 2 - 40);
        camera.zoom = clamp(Math.min(availW / diagramWidth, availH / diagramHeight), MIN_ZOOM, 1.4);
        camera.panX = (rect.width - diagramWidth * camera.zoom) * 0.5;
        camera.panY = Math.max(16, (rect.height - 36 - diagramHeight * camera.zoom) * 0.5);
        applyCamera();
      }

      function zoomAround(cx, cy, factor) {
        const svgX = (cx - camera.panX) / camera.zoom;
        const svgY = (cy - camera.panY) / camera.zoom;
        camera.zoom = clamp(camera.zoom * factor, MIN_ZOOM, MAX_ZOOM);
        camera.panX = cx - svgX * camera.zoom;
        camera.panY = cy - svgY * camera.zoom;
        scheduleCamera();
      }

      stage.addEventListener('pointerdown', function (e) {
        if (e.button !== 0 && e.button !== 1) return;
        if (e.target && e.target.closest && e.target.closest('[data-no-pan]')) return;
        e.preventDefault();
        try { stage.setPointerCapture(e.pointerId); } catch (_) {}
        const nodeEl = e.target && e.target.closest ? e.target.closest('[data-node]') : null;
        const rawNode = nodeEl && svgHost.contains(nodeEl) ? (nodeEl.getAttribute('data-node') || '') : '';
        const nodeId = rawNode.endsWith('_footer') ? rawNode.slice(0, -7) : rawNode;
        panState = {
          pointerId: e.pointerId,
          startX: e.clientX,
          startY: e.clientY,
          panX: camera.panX,
          panY: camera.panY,
          moved: false,
          nodeId: nodeId || null,
        };
      });

      stage.addEventListener('pointermove', function (e) {
        if (!panState || e.pointerId !== panState.pointerId) return;
        const dx = e.clientX - panState.startX;
        const dy = e.clientY - panState.startY;
        if (Math.hypot(dx, dy) > 4) panState.moved = true;
        camera.panX = panState.panX + dx;
        camera.panY = panState.panY + dy;
        scheduleCamera();
      });

      function endPan(e, isUp) {
        if (!panState || (e.pointerId !== undefined && e.pointerId !== panState.pointerId)) return;
        const finished = panState;
        panState = null;
        try {
          if (stage.hasPointerCapture(finished.pointerId)) {
            stage.releasePointerCapture(finished.pointerId);
          }
        } catch (_) {}
        if (isUp && !finished.moved && finished.nodeId) {
          vscode.postMessage({ type: 'jumpToNode', nodeId: finished.nodeId });
        }
      }
      stage.addEventListener('pointerup', function (e) { endPan(e, true); });
      stage.addEventListener('pointercancel', function (e) { endPan(e, false); });
      stage.addEventListener('lostpointercapture', function (e) { endPan(e, false); });

      stage.addEventListener('wheel', function (e) {
        e.preventDefault();
        const rect = stage.getBoundingClientRect();
        if (e.ctrlKey || e.metaKey || e.deltaMode !== 0) {
          const factor = Math.exp(-clamp(e.deltaY, -240, 240) * (e.ctrlKey ? 0.008 : 0.002));
          zoomAround(e.clientX - rect.left, e.clientY - rect.top, factor);
        } else {
          camera.panX -= e.deltaX;
          camera.panY -= e.deltaY;
          scheduleCamera();
        }
      }, { passive: false });

      stage.addEventListener('dblclick', function (e) {
        if (!e.target || !e.target.closest || !e.target.closest('[data-no-pan]')) fitCanvas();
      });

      document.getElementById('fit-btn').addEventListener('click', fitCanvas);
      document.getElementById('zoom-in-btn').addEventListener('click', function () {
        const r = stage.getBoundingClientRect();
        zoomAround(r.width * 0.5, r.height * 0.5, 1.2);
      });
      document.getElementById('zoom-out-btn').addEventListener('click', function () {
        const r = stage.getBoundingClientRect();
        zoomAround(r.width * 0.5, r.height * 0.5, 1 / 1.2);
      });
      document.getElementById('zoom-reset-btn').addEventListener('click', function () {
        camera.zoom = 1.0;
        camera.panX = 24;
        camera.panY = 24;
        applyCamera();
      });
      themeSelect.addEventListener('change', function () {
        vscode.postMessage({ type: 'setTheme', theme: themeSelect.value });
      });
      document.getElementById('export-svg-btn').addEventListener('click', function () {
        vscode.postMessage({ type: 'exportSvg' });
      });
      document.getElementById('export-png-btn').addEventListener('click', function () {
        vscode.postMessage({ type: 'exportPng' });
      });
      exitDiffBtn.addEventListener('click', function () {
        vscode.postMessage({ type: 'exitDiff' });
      });

      function encodeUtf8Base64(text) {
        const bytes = new TextEncoder().encode(text);
        const chunk = 0x8000;
        let binary = '';
        for (let i = 0; i < bytes.length; i += chunk) {
          binary += String.fromCharCode.apply(null, bytes.subarray(i, i + chunk));
        }
        return btoa(binary);
      }

      async function rasterizeSvgToPngDataUrl(svgMarkup, width, height, scale) {
        const w = Math.max(1, Number(width) || 0);
        const h = Math.max(1, Number(height) || 0);
        const s = Math.max(1, Number(scale) || 2);
        const dataUri = 'data:image/svg+xml;base64,' + encodeUtf8Base64(svgMarkup);
        const img = new Image();
        img.decoding = 'async';
        await new Promise(function (resolve, reject) {
          img.onload = resolve;
          img.onerror = function () { reject(new Error('SVG rasterization failed')); };
          img.src = dataUri;
        });
        const canvas = document.createElement('canvas');
        canvas.width = Math.max(1, Math.round(w * s));
        canvas.height = Math.max(1, Math.round(h * s));
        const ctx = canvas.getContext('2d');
        if (!ctx) throw new Error('Canvas 2D context unavailable');
        ctx.scale(s, s);
        ctx.drawImage(img, 0, 0, w, h);
        return canvas.toDataURL('image/png');
      }

      function renderDiagnostics(diags) {
        diagBar.replaceChildren();
        if (!Array.isArray(diags) || diags.length === 0) {
          diagBar.hidden = true;
          return;
        }
        diagBar.hidden = false;
        const frag = document.createDocumentFragment();
        for (const d of diags) {
          const hasTarget = (typeof d.line === 'number' && d.line > 0) || Boolean(d.target_id);
          const row = document.createElement(hasTarget ? 'button' : 'div');
          if (hasTarget) row.type = 'button';
          row.className = hasTarget ? 'diag-row is-clickable' : 'diag-row';

          const code = document.createElement('span');
          code.className = 'diag-code ' + (d.severity === 'error' ? 'is-err' : 'is-warn');
          const loc = typeof d.line === 'number' && d.line > 0
            ? ' L' + d.line + (d.column ? ':' + d.column : '')
            : '';
          code.textContent = '[' + d.code + loc + ']';

          const msg = document.createElement('span');
          msg.textContent = d.message || '';

          const sug = document.createElement('span');
          sug.className = 'diag-sug';
          sug.textContent = d.suggestion ? ' — ' + d.suggestion : '';

          row.append(code, msg, sug);
          if (hasTarget) {
            row.addEventListener('click', function () {
              vscode.postMessage({
                type: 'jumpToDiagnostic',
                line: d.line || null,
                targetId: d.target_id || null,
              });
            });
          }
          frag.appendChild(row);
        }
        diagBar.appendChild(frag);
      }

      function renderDiffChanges(diff) {
        diagBar.replaceChildren();
        diffBadges.replaceChildren();
        if (!diff) {
          diffBadges.hidden = true;
          diagBar.hidden = true;
          return;
        }
        const c = diff.counts || {};
        const addedTotal = (c.groups_added || 0) + (c.nodes_added || 0) + (c.edges_added || 0);
        const modTotal = (c.groups_modified || 0) + (c.nodes_modified || 0) + (c.edges_modified || 0);
        const remTotal = (c.groups_removed || 0) + (c.nodes_removed || 0) + (c.edges_removed || 0);

        const mkPill = function (cls, text) {
          const sp = document.createElement('span');
          sp.className = 'badge ' + cls;
          sp.textContent = text;
          return sp;
        };
        diffBadges.append(
          mkPill('added', '+' + addedTotal),
          mkPill('modified', '~' + modTotal),
          mkPill('removed', '-' + remTotal),
        );
        if (diff.has_breaking) {
          diffBadges.append(mkPill('breaking', 'BREAKING (' + (c.breaking_changes || 1) + ')'));
        }
        diffBadges.hidden = false;

        const entries = [];
        const collect = function (kindLabel, set) {
          if (!set) return;
          for (const e of set.added || []) {
            entries.push({ cls: 'is-add', tag: '+ ' + kindLabel, id: e.id, text: e.label, detail: e.detail || '', clickable: true });
          }
          for (const m of set.modified || []) {
            const fields = (m.changes || []).map(function (ch) { return ch.field + (ch.breaking ? ' [BREAKING]' : ''); }).join(', ');
            entries.push({ cls: 'is-mod', tag: '~ ' + kindLabel, id: m.id, text: m.label, detail: fields, clickable: true });
          }
          for (const e of set.removed || []) {
            entries.push({ cls: 'is-rem', tag: '- ' + kindLabel, id: e.id, text: e.label, detail: (e.detail ? e.detail + ' ' : '') + '[BREAKING]', clickable: false });
          }
        };
        collect('GROUP', diff.groups);
        collect('NODE', diff.nodes);
        collect('EDGE', diff.edges);

        if (entries.length === 0) {
          diagBar.hidden = true;
          return;
        }
        diagBar.hidden = false;
        const frag = document.createDocumentFragment();
        for (const item of entries) {
          const row = document.createElement(item.clickable ? 'button' : 'div');
          if (item.clickable) row.type = 'button';
          row.className = item.clickable ? 'diag-row is-clickable' : 'diag-row';

          const code = document.createElement('span');
          code.className = 'diag-code ' + item.cls;
          code.textContent = '[' + item.tag + ']';

          const lbl = document.createElement('span');
          lbl.textContent = item.id + ' (' + item.text + ')';

          const sug = document.createElement('span');
          sug.className = 'diag-sug';
          sug.textContent = item.detail ? ' — ' + item.detail : '';

          row.append(code, lbl, sug);
          if (item.clickable) {
            row.addEventListener('click', function () {
              vscode.postMessage({ type: 'jumpToNode', nodeId: item.id });
            });
          }
          frag.appendChild(row);
        }
        diagBar.appendChild(frag);
      }

      window.addEventListener('message', function (event) {
        const msg = event.data;
        if (!msg || typeof msg !== 'object') return;
        if (msg.type === 'empty') {
          svgHost.replaceChildren();
          emptyState.textContent = msg.message || 'No SpecDraw diagram in active editor.';
          emptyState.hidden = false;
          statusBadge.className = 'badge ok';
          statusBadge.textContent = 'Idle';
          diffBadges.hidden = true;
          exitDiffBtn.hidden = true;
          metaLabel.textContent = '';
          renderDiagnostics([]);
          return;
        }
        if (msg.type === 'rasterizePng') {
          rasterizeSvgToPngDataUrl(msg.svg || '', msg.width, msg.height, msg.scale || 2)
            .then(function (dataUrl) {
              vscode.postMessage({
                type: 'pngRendered',
                requestId: msg.requestId,
                dataUrl: dataUrl,
              });
            })
            .catch(function (err) {
              vscode.postMessage({
                type: 'pngError',
                requestId: msg.requestId,
                error: String(err),
              });
            });
          return;
        }
        if (msg.type === 'diff') {
          stage.dataset.canvasTheme = msg.isDarkCanvas ? 'dark' : 'light';
          exitDiffBtn.hidden = false;
          if (msg.svg) {
            emptyState.hidden = true;
            svgHost.innerHTML = msg.svg;
            const changedDims = diagramWidth !== msg.width || diagramHeight !== msg.height;
            diagramWidth = Number(msg.width) || 0;
            diagramHeight = Number(msg.height) || 0;
            if (!hasFittedOnce || (msg.fitOnChange && changedDims)) {
              hasFittedOnce = true;
              fitCanvas();
            }
          } else {
            emptyState.textContent = msg.error || 'Visual diff failed.';
            emptyState.hidden = false;
          }

          const diff = msg.diff || null;
          if (!diff) {
            statusBadge.className = 'badge err';
            statusBadge.textContent = 'DIFF ERROR';
          } else if (diff.has_breaking) {
            statusBadge.className = 'badge err';
            statusBadge.textContent = 'DIFF · BREAKING';
          } else if (diff.has_changes) {
            statusBadge.className = 'badge warn';
            statusBadge.textContent = 'DIFF · CHANGED';
          } else {
            statusBadge.className = 'badge ok';
            statusBadge.textContent = 'DIFF · UNCHANGED';
          }

          const parts = [];
          if (msg.baseLabel) parts.push(msg.baseLabel + ' -> ' + (msg.title || 'working tree'));
          if (diagramWidth && diagramHeight) parts.push(diagramWidth + '×' + diagramHeight);
          if (typeof msg.elapsedMs === 'number') parts.push(msg.elapsedMs.toFixed(1) + 'ms');
          metaLabel.textContent = parts.join(' · ');

          renderDiffChanges(diff);
          return;
        }
        if (msg.type === 'render') {
          stage.dataset.canvasTheme = msg.isDarkCanvas ? 'dark' : 'light';
          diffBadges.hidden = true;
          exitDiffBtn.hidden = true;
          if (msg.svg) {
            emptyState.hidden = true;
            svgHost.innerHTML = msg.svg;
            const changedDims = diagramWidth !== msg.width || diagramHeight !== msg.height;
            diagramWidth = Number(msg.width) || 0;
            diagramHeight = Number(msg.height) || 0;
            if (!hasFittedOnce || (msg.fitOnChange && changedDims)) {
              hasFittedOnce = true;
              fitCanvas();
            }
          } else {
            emptyState.textContent = 'Fix syntax or structural errors below to render preview.';
            emptyState.hidden = false;
          }

          const rep = msg.report || { ok: false, error_count: 1, warning_count: 0, metrics: {}, diagnostics: [] };
          if (!rep.ok || rep.error_count > 0) {
            statusBadge.className = 'badge err';
            statusBadge.textContent = rep.error_count + ' error(s) · ' + rep.warning_count + ' warn';
          } else if (rep.warning_count > 0) {
            statusBadge.className = 'badge warn';
            statusBadge.textContent = 'PASS · ' + rep.warning_count + ' warn';
          } else {
            statusBadge.className = 'badge ok';
            statusBadge.textContent = 'PASS · 0 issues';
          }

          const m = rep.metrics || {};
          const parts = [];
          if (msg.title) parts.push(msg.title);
          if (diagramWidth && diagramHeight) parts.push(diagramWidth + '×' + diagramHeight);
          if (typeof m.node_count === 'number') parts.push('nodes=' + m.node_count);
          if (typeof m.edge_count === 'number') parts.push('edges=' + m.edge_count);
          if (typeof m.crossings === 'number') parts.push('crossings=' + m.crossings);
          if (typeof msg.elapsedMs === 'number') parts.push(msg.elapsedMs.toFixed(1) + 'ms');
          metaLabel.textContent = parts.join(' · ');

          renderDiagnostics(rep.diagnostics || []);
        }
      });

      vscode.postMessage({ type: 'ready' });
    })();
  </script>
</body>
</html>`;
}
