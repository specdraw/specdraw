import { decodeShareHash, encodeShareHash, hasShareHash } from './share.mjs';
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
import { detectInitialLocale, t } from './i18n.mjs';
import { DIFF_DEMO_NEW, DIFF_DEMO_OLD, FONT_SPECS, MERMAID_SAMPLES } from './samples.mjs';

const COLOR_SCHEME_KEY = 'specdraw-color-scheme';
const LOCALE_KEY = 'specdraw-playground-locale';
const SPLIT_KEY = 'specdraw-playground-split';
const LINE_HEIGHT_PX = 20;

const workspace = document.getElementById('workspace');
const splitter = document.getElementById('pane-splitter');
const modeTablist = document.getElementById('mode-tablist');
const tabEdit = document.getElementById('tab-edit');
const tabDiff = document.getElementById('tab-diff');
const panelEdit = document.getElementById('panel-edit');
const panelDiff = document.getElementById('panel-diff');
const editBarActions = document.getElementById('edit-bar-actions');
const diffBarActions = document.getElementById('diff-bar-actions');
const diffBadgeStrip = document.getElementById('diff-badge-strip');
const diffDemoBtn = document.getElementById('diff-demo-btn');
const diffFromCurrentBtn = document.getElementById('diff-from-current-btn');
const diffSwapBtn = document.getElementById('diff-swap-btn');
const diffOldInput = document.getElementById('diff-old-input');
const diffOldCode = document.getElementById('diff-old-code');
const diffOldPre = document.getElementById('diff-old-pre');
const diffOldGutter = document.getElementById('diff-old-gutter');
const diffNewInput = document.getElementById('diff-new-input');
const diffNewCode = document.getElementById('diff-new-code');
const diffNewPre = document.getElementById('diff-new-pre');
const diffNewGutter = document.getElementById('diff-new-gutter');
const editor = document.getElementById('ir-input');
const irCode = document.getElementById('ir-code');
const irPre = document.getElementById('ir-pre');
const irGutter = document.getElementById('ir-gutter');
const presetSelect = document.getElementById('preset-select');
const themeSelect = document.getElementById('theme-select');
const flowSelect = document.getElementById('flow-select');
const fmtYamlBtn = document.getElementById('fmt-yaml-btn');
const fmtJsonBtn = document.getElementById('fmt-json-btn');
const openFileBtn = document.getElementById('open-file-btn');
const openFileInput = document.getElementById('open-file-input');
const canvasStage = document.getElementById('canvas-stage');
const canvasTransform = document.getElementById('canvas-transform');
const svgHost = document.getElementById('svg-host');
const stageToast = document.getElementById('stage-toast');
const stageLoader = document.getElementById('stage-loader');
const stageLoaderTitle = document.getElementById('stage-loader-title');
const stageLoaderDetail = document.getElementById('stage-loader-detail');
const statusBadge = document.getElementById('status-badge');
const diagBox = document.getElementById('diag-box');
const metricsLabel = document.getElementById('metrics-label');
const latencyLabel = document.getElementById('latency-label');
const importMmdBtn = document.getElementById('import-mmd-btn');
const upgradeArchBtn = document.getElementById('upgrade-arch-btn');
const shareLinkBtn = document.getElementById('share-link-btn');
const exportBtn = document.getElementById('export-btn');
const exportPanel = document.getElementById('export-panel');
const copyIrBtn = document.getElementById('copy-ir-btn');
const copyIrMenuBtn = document.getElementById('copy-ir-menu-btn');
const copySvgBtn = document.getElementById('copy-svg-btn');
const downloadPngBtn = document.getElementById('download-png-btn');
const downloadBtn = document.getElementById('download-btn');
const langBtn = document.getElementById('lang-btn');
const uiThemeBtn = document.getElementById('ui-theme-btn');
const zoomOutBtn = document.getElementById('zoom-out-btn');
const zoomResetBtn = document.getElementById('zoom-reset-btn');
const zoomInBtn = document.getElementById('zoom-in-btn');
const fitBtn = document.getElementById('fit-btn');
const zoomReadout = document.getElementById('zoom-readout');
const dropOverlay = document.getElementById('drop-overlay');

const mermaidDialog = document.getElementById('mermaid-dialog');
const mermaidCloseX = document.getElementById('mermaid-close-x');
const mermaidInput = document.getElementById('mermaid-input');
const mmdCode = document.getElementById('mmd-code');
const mmdPre = document.getElementById('mmd-pre');
const mmdGutter = document.getElementById('mmd-gutter');
const mermaidEnhanceCb = document.getElementById('mermaid-enhance-cb');
const importTargetRadios = () =>
  document.querySelector('input[name="import-target"]:checked')?.value || 'auto';
const mermaidError = document.getElementById('mermaid-error');
const mermaidCancelBtn = document.getElementById('mermaid-cancel-btn');
const mermaidConvertBtn = document.getElementById('mermaid-convert-btn');

const enc = new TextEncoder();
const dec = new TextDecoder();
const MIN_ZOOM = 0.15;
const MAX_ZOOM = 4.0;

let locale = (() => {
  let saved = null;
  try { saved = localStorage.getItem(LOCALE_KEY); } catch {}
  return detectInitialLocale(saved, navigator.language);
})();

let wasm = null;
let loadedFonts = [];
let embeddedFontCssCache = null;
let lastSvg = '';
let lastWidth = 0;
let lastHeight = 0;
let lastElapsedMs = null;
let lastReport = null;
let lastDiff = null;
let lastDiffError = null;
let editorMode = 'edit';
let diffInitialized = false;
let diffOldSelectedRange = null;
let diffNewSelectedRange = null;
let lastImportWarnings = [];
let currentErrorLine = null;
let selectedLineRange = null;
let renderTimer = null;
let rafId = null;
let panState = null;
let hoveredNodeId = null;
let wheelGestureMode = null;
let wheelGestureTimer = null;
let splitPct = 43;
let dragDepth = 0;
const camera = { zoom: 1.0, panX: 24.0, panY: 24.0 };

// -------------------------------------------------------------------------
// Bilingual Localization (EN / ZH)
// -------------------------------------------------------------------------
function tr(key, params) {
  return t(locale, key, params);
}

function applyTranslations() {
  document.documentElement.lang = locale === 'zh' ? 'zh-CN' : 'en';
  for (const el of document.querySelectorAll('[data-i18n]')) {
    el.textContent = tr(el.dataset.i18n);
  }
  presetSelect.setAttribute('aria-label', tr('presetLabel'));
  themeSelect.setAttribute('aria-label', tr('themeLabel'));
  flowSelect.setAttribute('aria-label', tr('flowLabel'));
  importMmdBtn.title = tr('importTitle');
  upgradeArchBtn.title = tr('upgradeArchTitle');
  langBtn.textContent = tr('langButton');
  langBtn.setAttribute('aria-label', tr('toggleLang'));
  langBtn.title = tr('toggleLang');
  uiThemeBtn.setAttribute('aria-label', tr('toggleUiTheme'));
  uiThemeBtn.title = tr('toggleUiTheme');
  zoomOutBtn.setAttribute('aria-label', tr('zoomOut'));
  zoomOutBtn.title = tr('zoomOut');
  zoomResetBtn.setAttribute('aria-label', tr('zoomReset'));
  zoomResetBtn.title = tr('zoomReset');
  zoomInBtn.setAttribute('aria-label', tr('zoomIn'));
  zoomInBtn.title = tr('zoomIn');
  splitter.setAttribute('aria-label', tr('resizePanes'));
  modeTablist.setAttribute('aria-label', tr('modeSwitchLabel'));
  diffOldInput.setAttribute('aria-label', tr('diffBaseTitle'));
  diffNewInput.setAttribute('aria-label', tr('diffTargetTitle'));
  stageLoaderTitle.textContent = tr('loadingStageTitle');

  if (!wasm) {
    statusBadge.textContent = tr('loadingWasm');
    diagBox.textContent = tr('initializingCore');
    metricsLabel.textContent = tr('previewTitle');
  } else if (editorMode === 'diff') {
    refreshDiffStatusAndSummary();
  } else {
    refreshStatusAndMetrics();
    if (lastReport) renderDiagnosticsSafe(lastReport.diagnostics);
  }
}

langBtn.addEventListener('click', () => {
  locale = locale === 'zh' ? 'en' : 'zh';
  try { localStorage.setItem(LOCALE_KEY, locale); } catch {}
  applyTranslations();
});

// -------------------------------------------------------------------------
// Two-State Color Scheme Toggle (Modern Web Guidance `dark-mode-toggle`)
// -------------------------------------------------------------------------
const schemeMeta = document.querySelector('meta[name="color-scheme"]');
const systemDarkMql = window.matchMedia('(prefers-color-scheme: dark)');

function getStoredScheme() {
  try {
    const v = localStorage.getItem(COLOR_SCHEME_KEY);
    return v === 'light' || v === 'dark' ? v : null;
  } catch {
    return null;
  }
}

function applySchemeMeta(stored) {
  if (schemeMeta) {
    schemeMeta.content = stored === 'light' || stored === 'dark' ? stored : 'light dark';
  }
}

uiThemeBtn.addEventListener('click', () => {
  const stored = getStoredScheme();
  const systemScheme = systemDarkMql.matches ? 'dark' : 'light';
  const rendered = stored || systemScheme;
  const target = rendered === 'dark' ? 'light' : 'dark';
  if (target === systemScheme) {
    try { localStorage.removeItem(COLOR_SCHEME_KEY); } catch {}
    applySchemeMeta(null);
  } else {
    try { localStorage.setItem(COLOR_SCHEME_KEY, target); } catch {}
    applySchemeMeta(target);
  }
});

window.addEventListener('storage', (e) => {
  if (e.key === COLOR_SCHEME_KEY) {
    applySchemeMeta(e.newValue === 'light' || e.newValue === 'dark' ? e.newValue : null);
  }
});

function syncCanvasStageTheme() {
  const val = String(themeSelect.value);
  canvasStage.dataset.canvasTheme = val === '2' ? 'dark' : val === '3' ? 'blueprint' : 'light';
}

// -------------------------------------------------------------------------
// Export Popover Positioning Fallback (when CSS position-area unsupported)
// -------------------------------------------------------------------------
const hasPopoverApi = Object.hasOwn(HTMLElement.prototype, 'popover');
if (hasPopoverApi) {
  exportPanel.addEventListener('toggle', (e) => {
    if (e.newState !== 'open' || CSS.supports('position-area', 'block-end')) return;
    const tRect = exportBtn.getBoundingClientRect();
    const mRect = exportPanel.getBoundingClientRect();
    const below = tRect.bottom + 6 + mRect.height <= window.innerHeight;
    exportPanel.style.top = `${below ? tRect.bottom + 6 : Math.max(8, tRect.top - mRect.height - 6)}px`;
    exportPanel.style.left = `${Math.max(8, Math.min(tRect.right - mRect.width, window.innerWidth - mRect.width - 8))}px`;
  });
} else {
  exportBtn.addEventListener('click', (e) => {
    e.stopPropagation();
    const open = exportPanel.classList.toggle('fallback-open');
    if (open) {
      const tRect = exportBtn.getBoundingClientRect();
      exportPanel.style.top = `${tRect.bottom + 6}px`;
      exportPanel.style.left = `${Math.max(8, tRect.right - 188)}px`;
    }
  });
  document.addEventListener('click', (e) => {
    if (!exportPanel.contains(e.target) && e.target !== exportBtn) {
      exportPanel.classList.remove('fallback-open');
    }
  });
}

function closeExportPanel() {
  if (hasPopoverApi && exportPanel.matches(':popover-open')) {
    exportPanel.hidePopover();
  } else {
    exportPanel.classList.remove('fallback-open');
  }
}

// -------------------------------------------------------------------------
// Syntax Highlighting, Line Gutter & Keyboard Indentation Sync
// -------------------------------------------------------------------------
function syncFormatToggleUi() {
  const fmt = detectHighlightFormat(editor.value);
  fmtYamlBtn.setAttribute('aria-pressed', fmt === 'yaml' ? 'true' : 'false');
  fmtJsonBtn.setAttribute('aria-pressed', fmt === 'json' ? 'true' : 'false');
}

function syncIrHighlight() {
  const text = editor.value;
  const fmt = detectHighlightFormat(text);
  irCode.innerHTML = highlightIrHtml(text, {
    format: fmt,
    errorLine: currentErrorLine,
    selectedRange: selectedLineRange,
  });
  irGutter.innerHTML = renderGutterHtml(text, {
    errorLine: currentErrorLine,
    selectedRange: selectedLineRange,
  });
  irPre.scrollTop = editor.scrollTop;
  irPre.scrollLeft = editor.scrollLeft;
  irGutter.scrollTop = editor.scrollTop;
  syncFormatToggleUi();
}

function syncMermaidHighlight(errorLine = null) {
  const text = mermaidInput.value;
  const trimmed = text.trimStart();
  const looksJson = trimmed.startsWith('{');
  const looksYamlSpec =
    trimmed.startsWith('openapi:') ||
    trimmed.startsWith('services:') ||
    /^\s*(?:openapi|services)\s*:/m.test(text.slice(0, 800));
  mmdCode.innerHTML = looksJson
    ? highlightIrHtml(text, { format: 'json', errorLine })
    : looksYamlSpec
      ? highlightIrHtml(text, { format: 'yaml', errorLine })
      : highlightMermaidHtml(text, { errorLine });
  mmdGutter.innerHTML = renderGutterHtml(text, { errorLine });
  mmdPre.scrollTop = mermaidInput.scrollTop;
  mmdPre.scrollLeft = mermaidInput.scrollLeft;
  mmdGutter.scrollTop = mermaidInput.scrollTop;
}

function scrollEditorToLine(lineNo) {
  if (!lineNo || lineNo < 1) return;
  const targetTop = Math.max(0, (lineNo - 3) * LINE_HEIGHT_PX);
  editor.scrollTop = targetTop;
  irPre.scrollTop = editor.scrollTop;
  irGutter.scrollTop = editor.scrollTop;
}

function syncDiffHighlight(which) {
  const inputEl = which === 'old' ? diffOldInput : diffNewInput;
  const codeEl = which === 'old' ? diffOldCode : diffNewCode;
  const preEl = which === 'old' ? diffOldPre : diffNewPre;
  const gutterEl = which === 'old' ? diffOldGutter : diffNewGutter;
  const selectedRange = which === 'old' ? diffOldSelectedRange : diffNewSelectedRange;
  const text = inputEl.value;
  const fmt = detectHighlightFormat(text);
  codeEl.innerHTML = highlightIrHtml(text, { format: fmt, selectedRange });
  gutterEl.innerHTML = renderGutterHtml(text, { selectedRange });
  preEl.scrollTop = inputEl.scrollTop;
  preEl.scrollLeft = inputEl.scrollLeft;
  gutterEl.scrollTop = inputEl.scrollTop;
}

function scrollDiffEditorToLine(which, lineNo) {
  if (!lineNo || lineNo < 1) return;
  const inputEl = which === 'old' ? diffOldInput : diffNewInput;
  const preEl = which === 'old' ? diffOldPre : diffNewPre;
  const gutterEl = which === 'old' ? diffOldGutter : diffNewGutter;
  const targetTop = Math.max(0, (lineNo - 3) * LINE_HEIGHT_PX);
  inputEl.scrollTop = targetTop;
  preEl.scrollTop = inputEl.scrollTop;
  gutterEl.scrollTop = inputEl.scrollTop;
}

function bindCodeEditorBehavior(textareaEl, preEl, gutterEl, onChange, onSubmit) {
  textareaEl.addEventListener('scroll', () => {
    preEl.scrollTop = textareaEl.scrollTop;
    preEl.scrollLeft = textareaEl.scrollLeft;
    gutterEl.scrollTop = textareaEl.scrollTop;
  });
  textareaEl.addEventListener('keydown', (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter' && onSubmit) {
      e.preventDefault();
      onSubmit();
      return;
    }
    if (e.key === 'Tab') {
      e.preventDefault();
      const next = applyTabIndent(
        textareaEl.value,
        textareaEl.selectionStart,
        textareaEl.selectionEnd,
        e.shiftKey,
      );
      textareaEl.value = next.value;
      textareaEl.setSelectionRange(next.selectionStart, next.selectionEnd);
      onChange();
      return;
    }
    if (e.key === 'Enter' && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      const next = applyEnterIndent(
        textareaEl.value,
        textareaEl.selectionStart,
        textareaEl.selectionEnd,
      );
      textareaEl.value = next.value;
      textareaEl.setSelectionRange(next.selectionStart, next.selectionEnd);
      onChange();
    }
  });
}

bindCodeEditorBehavior(
  editor,
  irPre,
  irGutter,
  () => {
    selectedLineRange = null;
    syncIrHighlight();
    clearTimeout(renderTimer);
    renderTimer = setTimeout(() => renderNow(false), 120);
  },
  null,
);

bindCodeEditorBehavior(
  mermaidInput,
  mmdPre,
  mmdGutter,
  () => {
    mermaidError.textContent = '';
    syncMermaidHighlight(null);
  },
  () => mermaidConvertBtn.click(),
);

bindCodeEditorBehavior(
  diffOldInput,
  diffOldPre,
  diffOldGutter,
  () => {
    diffOldSelectedRange = null;
    syncDiffHighlight('old');
    clearTimeout(renderTimer);
    renderTimer = setTimeout(() => renderDiffNow(false), 120);
  },
  () => renderDiffNow(false),
);

bindCodeEditorBehavior(
  diffNewInput,
  diffNewPre,
  diffNewGutter,
  () => {
    diffNewSelectedRange = null;
    syncDiffHighlight('new');
    clearTimeout(renderTimer);
    renderTimer = setTimeout(() => renderDiffNow(false), 120);
  },
  () => renderDiffNow(false),
);

// -------------------------------------------------------------------------
// Resizable Split Pane
// -------------------------------------------------------------------------
function setSplitPct(pct) {
  splitPct = Math.max(22, Math.min(68, Math.round(pct * 10) / 10));
  workspace.style.setProperty('--editor-width', `${splitPct}%`);
  splitter.setAttribute('aria-valuenow', String(Math.round(splitPct)));
  try { localStorage.setItem(SPLIT_KEY, String(splitPct)); } catch {}
}

(() => {
  try {
    const saved = Number.parseFloat(localStorage.getItem(SPLIT_KEY) || '');
    if (Number.isFinite(saved) && saved >= 22 && saved <= 68) {
      splitPct = saved;
      workspace.style.setProperty('--editor-width', `${splitPct}%`);
      splitter.setAttribute('aria-valuenow', String(Math.round(splitPct)));
    }
  } catch {}
})();

let splitDrag = null;
splitter.addEventListener('pointerdown', (e) => {
  if (e.button !== 0) return;
  e.preventDefault();
  splitter.classList.add('is-dragging');
  try { splitter.setPointerCapture(e.pointerId); } catch {}
  splitDrag = { pointerId: e.pointerId };
});
splitter.addEventListener('pointermove', (e) => {
  if (!splitDrag || e.pointerId !== splitDrag.pointerId) return;
  const rect = workspace.getBoundingClientRect();
  if (rect.width <= 0) return;
  const nextPct = ((e.clientX - rect.left) / rect.width) * 100;
  setSplitPct(nextPct);
});
function endSplitDrag(e) {
  if (!splitDrag || (e.pointerId !== undefined && e.pointerId !== splitDrag.pointerId)) return;
  const pid = splitDrag.pointerId;
  splitDrag = null;
  splitter.classList.remove('is-dragging');
  try {
    if (splitter.hasPointerCapture(pid)) splitter.releasePointerCapture(pid);
  } catch {}
}
splitter.addEventListener('pointerup', endSplitDrag);
splitter.addEventListener('pointercancel', endSplitDrag);
splitter.addEventListener('dblclick', () => setSplitPct(43));
splitter.addEventListener('keydown', (e) => {
  if (e.key === 'ArrowLeft') { e.preventDefault(); setSplitPct(splitPct - 2); }
  else if (e.key === 'ArrowRight') { e.preventDefault(); setSplitPct(splitPct + 2); }
  else if (e.key === 'Home') { e.preventDefault(); setSplitPct(22); }
  else if (e.key === 'End') { e.preventDefault(); setSplitPct(68); }
});

// -------------------------------------------------------------------------
// Embedded Font CSS for Self-Contained 2x PNG Export
// -------------------------------------------------------------------------
function bytesToBase64(bytes) {
  const CHUNK = 0x8000;
  let binary = '';
  for (let i = 0; i < bytes.length; i += CHUNK) {
    binary += String.fromCharCode(...bytes.subarray(i, i + CHUNK));
  }
  return btoa(binary);
}

function getEmbeddedFontStyleCss() {
  if (embeddedFontCssCache !== null) return embeddedFontCssCache;
  embeddedFontCssCache = loadedFonts
    .map(({ spec, bytes }) => {
      const b64 = bytesToBase64(bytes);
      return `@font-face{font-family:'${spec.family}';font-weight:${spec.weight};src:url('data:${spec.mime};base64,${b64}') format('${spec.format}');}`;
    })
    .join('\n');
  return embeddedFontCssCache;
}

function embedFontsInSvg(svgMarkup) {
  const css = getEmbeddedFontStyleCss();
  if (!css) return svgMarkup;
  const openEnd = svgMarkup.indexOf('>');
  if (openEnd < 0) return svgMarkup;
  return `${svgMarkup.slice(0, openEnd + 1)}<style>${css}</style>${svgMarkup.slice(openEnd + 1)}`;
}

function getExportFilename(ext) {
  const srcText = editorMode === 'diff' ? diffNewInput.value : editor.value;
  const slug = extractDocumentSlug(srcText);
  const base = slug || presetSelect.value.replace(/\.(specdraw|darch)\.(yaml|json)$/, '');
  return editorMode === 'diff' ? `${base}-diff.${ext}` : `${base}.${ext}`;
}

// -------------------------------------------------------------------------
// Hover Dependency Focus & Camera Controls
// -------------------------------------------------------------------------
function clearHoverFocus() {
  hoveredNodeId = null;
  const svg = svgHost.querySelector('svg');
  if (!svg) return;
  for (const el of svg.querySelectorAll('.specdraw-dimmed')) el.classList.remove('specdraw-dimmed');
  for (const el of svg.querySelectorAll('.specdraw-edge-related')) el.classList.remove('specdraw-edge-related');
}

function applyHoverFocus(nodeId) {
  if (hoveredNodeId === nodeId) return;
  clearHoverFocus();
  if (!nodeId || panState) return;
  const svg = svgHost.querySelector('svg');
  if (!svg) return;
  const connected = new Set([nodeId]);
  let edgeCount = 0;
  for (const el of svg.querySelectorAll('[data-from], [data-to]')) {
    const f = el.getAttribute('data-from');
    const tAttr = el.getAttribute('data-to');
    if (f === nodeId || tAttr === nodeId) {
      if (f) connected.add(f);
      if (tAttr) connected.add(tAttr);
      edgeCount += 1;
    }
  }
  for (const el of svg.querySelectorAll('[data-branch-from], [data-branch-to]')) {
    const f = el.getAttribute('data-branch-from');
    const tAttr = el.getAttribute('data-branch-to');
    if (f === nodeId || tAttr === nodeId) {
      if (f) connected.add(f);
      if (tAttr) connected.add(tAttr);
      edgeCount += 1;
    }
  }
  if (connected.size <= 1 && edgeCount === 0) return;
  hoveredNodeId = nodeId;
  for (const el of svg.querySelectorAll('[data-node]')) {
    const raw = el.getAttribute('data-node') || '';
    const clean = raw.endsWith('_footer') ? raw.slice(0, -7) : raw;
    if (!connected.has(clean)) el.classList.add('specdraw-dimmed');
  }
  for (const el of svg.querySelectorAll('.specdraw-edge, .specdraw-pulse, [data-edge-halo], [data-edge-label], [data-seq-arrow]')) {
    const f = el.getAttribute('data-from');
    const tAttr = el.getAttribute('data-to');
    if (f === nodeId || tAttr === nodeId) el.classList.add('specdraw-edge-related');
    else el.classList.add('specdraw-dimmed');
  }
  for (const el of svg.querySelectorAll('[data-branch-from], [data-branch-to]')) {
    const f = el.getAttribute('data-branch-from');
    const tAttr = el.getAttribute('data-branch-to');
    if (f !== nodeId && tAttr !== nodeId) el.classList.add('specdraw-dimmed');
  }
}

function clamp(v, lo, hi) {
  return Math.min(Math.max(v, lo), hi);
}

function applyCamera() {
  canvasTransform.style.transform =
    `matrix(${camera.zoom.toFixed(4)}, 0, 0, ${camera.zoom.toFixed(4)}, ${camera.panX.toFixed(2)}, ${camera.panY.toFixed(2)})`;
  zoomReadout.textContent = `${Math.round(camera.zoom * 100)}%`;
}

function scheduleCameraFrame() {
  if (rafId !== null) return;
  rafId = requestAnimationFrame(() => {
    rafId = null;
    applyCamera();
  });
}

function fitCanvas() {
  const rect = canvasStage.getBoundingClientRect();
  if (!lastWidth || !lastHeight || rect.width < 32 || rect.height < 32) return;
  const pad = 28;
  const availW = Math.max(64, rect.width - pad * 2);
  const availH = Math.max(64, rect.height - pad * 2 - 44);
  const nextZoom = clamp(Math.min(availW / lastWidth, availH / lastHeight), MIN_ZOOM, 1.25);
  camera.zoom = nextZoom;
  camera.panX = (rect.width - lastWidth * nextZoom) * 0.5;
  camera.panY = Math.max(16, (rect.height - 40 - lastHeight * nextZoom) * 0.5);
  applyCamera();
}

function zoomAround(cx, cy, factor) {
  const svgX = (cx - camera.panX) / camera.zoom;
  const svgY = (cy - camera.panY) / camera.zoom;
  const nextZoom = clamp(camera.zoom * factor, MIN_ZOOM, MAX_ZOOM);
  camera.zoom = nextZoom;
  camera.panX = cx - svgX * nextZoom;
  camera.panY = cy - svgY * nextZoom;
  scheduleCameraFrame();
}

// -------------------------------------------------------------------------
// WASM Bridge & Render Loop
// -------------------------------------------------------------------------
function writeBytes(bytes) {
  const ptr = wasm.wasm_alloc(bytes.length);
  new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
  return ptr;
}

function readWasmJsonResult() {
  const outPtr = wasm.wasm_result_ptr();
  const outLen = wasm.wasm_result_len();
  return JSON.parse(dec.decode(new Uint8Array(wasm.memory.buffer, outPtr, outLen)));
}

function refreshStatusAndMetrics() {
  if (lastElapsedMs !== null) {
    latencyLabel.textContent = tr('wasmLatency', { ms: lastElapsedMs.toFixed(1) });
  }
  if (!lastReport) return;
  if (lastReport.error_count > 0 || !lastReport.ok) {
    statusBadge.className = 'badge err';
    statusBadge.textContent = tr('errBadge', {
      err: lastReport.error_count ?? 1,
      warn: lastReport.warning_count ?? 0,
    });
  } else if ((lastReport.warning_count ?? 0) > 0) {
    statusBadge.className = 'badge warn';
    statusBadge.textContent = tr('warnBadge', { warn: lastReport.warning_count });
  } else {
    statusBadge.className = 'badge ok';
    statusBadge.textContent = tr('passBadge', { warn: 0 });
  }
  const m = lastReport.metrics || {};
  metricsLabel.textContent = tr('metricsSummary', {
    w: lastWidth || 0,
    h: lastHeight || 0,
    nodes: m.node_count ?? 0,
    edges: m.edge_count ?? 0,
    crossings: m.crossings ?? 0,
  });
}

function renderDiagnosticsSafe(diagnostics) {
  diagBox.replaceChildren();
  const frag = document.createDocumentFragment();

  if (lastImportWarnings.length > 0) {
    const noteRow = document.createElement('div');
    noteRow.className = 'diag-row';
    const code = document.createElement('span');
    code.className = 'diag-code is-info';
    code.textContent = `[IMPORT]`;
    const msg = document.createTextNode(
      tr('mermaidWarningsTitle', { count: lastImportWarnings.length }) +
      lastImportWarnings.map((w) => w.message || w.code).join(' · '),
    );
    noteRow.append(code, msg);
    frag.appendChild(noteRow);
  }

  if (!diagnostics || diagnostics.length === 0) {
    const okRow = document.createElement('div');
    okRow.className = 'diag-row';
    okRow.textContent = tr('allGatesPassed');
    frag.appendChild(okRow);
    diagBox.appendChild(frag);
    return;
  }

  for (const d of diagnostics) {
    const diagLine = Number.isInteger(d.line) && d.line > 0 ? d.line : extractErrorLine(d.message || '');
    const entityId = d.target_id || d.entity_id || '';
    const entityRange = entityId ? locateEntityLineRange(editor.value, entityId) : null;
    const targetRange = diagLine ? [diagLine, diagLine] : entityRange;

    const row = document.createElement(targetRange ? 'button' : 'div');
    if (targetRange) row.type = 'button';
    row.className = targetRange ? 'diag-row is-clickable' : 'diag-row';

    const code = document.createElement('span');
    const sev = String(d.severity || '').toLowerCase();
    code.className = `diag-code ${sev === 'error' ? 'is-err' : sev === 'warning' ? 'is-warn' : 'is-info'}`;
    const locParts = [];
    if (diagLine) {
      locParts.push(Number.isInteger(d.column) && d.column > 0 ? `L${diagLine}:${d.column}` : `L${diagLine}`);
    }
    if (d.field_path) locParts.push(d.field_path);
    const locSuffix = locParts.length > 0 ? ` ${locParts.join(' ')}` : '';
    code.textContent = `[${d.code || 'LINT'}${locSuffix}]`;

    const msg = document.createTextNode(`${d.message || ''}${d.suggestion ? ' — ' : ''}`);
    const sug = document.createElement('span');
    sug.className = 'diag-sug';
    sug.textContent = d.suggestion || '';
    row.append(code, msg, sug);

    if (targetRange) {
      row.addEventListener('click', () => {
        selectedLineRange = targetRange;
        syncIrHighlight();
        scrollEditorToLine(targetRange[0]);
      });
    }
    frag.appendChild(row);
  }
  diagBox.appendChild(frag);
}

function renderNow(shouldFit = false) {
  if (!wasm) return;
  syncCanvasStageTheme();
  const srcBytes = enc.encode(editor.value);
  const ptr = writeBytes(srcBytes);
  const themeMode = Number(themeSelect.value);
  const t0 = performance.now();
  wasm.wasm_render(ptr, srcBytes.length, themeMode);
  const elapsed = performance.now() - t0;
  wasm.wasm_dealloc(ptr, srcBytes.length);

  const payload = readWasmJsonResult();
  lastElapsedMs = elapsed;
  lastReport = payload.report;

  const rep = payload.report || { ok: false, error_count: 1, warning_count: 0, diagnostics: [] };
  const errDiags = (rep.diagnostics || []).filter((d) => String(d.severity || '').toLowerCase() === 'error');
  const directLine = errDiags.find((d) => Number.isInteger(d.line) && d.line > 0)?.line || null;
  currentErrorLine = directLine || extractErrorLine(errDiags);
  syncIrHighlight();

  if (payload.svg) {
    lastSvg = payload.svg;
    lastWidth = Number(payload.width) || 0;
    lastHeight = Number(payload.height) || 0;
    svgHost.innerHTML = payload.svg;
    const renderedSvg = svgHost.querySelector('svg');
    const isFlowchart = renderedSvg && renderedSvg.getAttribute('data-diagram-kind') === 'flowchart';
    upgradeArchBtn.hidden = !isFlowchart;
    if (shouldFit) {
      fitCanvas();
    }
  }

  refreshStatusAndMetrics();
  renderDiagnosticsSafe(rep.diagnostics);
}

function refreshDiffStatusAndSummary() {
  if (lastElapsedMs !== null) {
    latencyLabel.textContent = tr('wasmLatency', { ms: lastElapsedMs.toFixed(1) });
  }
  diffBadgeStrip.replaceChildren();
  diagBox.replaceChildren();

  if (lastDiffError || !lastDiff) {
    statusBadge.className = 'badge err';
    statusBadge.textContent = tr('diffStatusError');
    const errRow = document.createElement('div');
    errRow.className = 'diag-row';
    const code = document.createElement('span');
    code.className = 'diag-code is-err';
    code.textContent = '[DIFF_ERROR]';
    errRow.append(code, document.createTextNode(lastDiffError || 'Failed to compute diff.'));
    diagBox.appendChild(errRow);
    return;
  }

  const c = lastDiff.counts || {};
  const add = (c.groups_added || 0) + (c.nodes_added || 0) + (c.edges_added || 0);
  const mod = (c.groups_modified || 0) + (c.nodes_modified || 0) + (c.edges_modified || 0);
  const rem = (c.groups_removed || 0) + (c.nodes_removed || 0) + (c.edges_removed || 0);
  const brk = c.breaking_changes || 0;

  if (lastDiff.has_breaking) {
    statusBadge.className = 'badge err';
    statusBadge.textContent = tr('diffStatusBreaking', { brk, add, mod, rem });
  } else if (lastDiff.has_changes) {
    statusBadge.className = 'badge warn';
    statusBadge.textContent = tr('diffStatusChanged', { add, mod, rem });
  } else {
    statusBadge.className = 'badge ok';
    statusBadge.textContent = tr('diffStatusUnchanged');
  }

  metricsLabel.textContent = tr('diffMetricsSummary', {
    w: lastWidth || 0,
    h: lastHeight || 0,
    add,
    mod,
    rem,
  });

  const mkBadge = (cls, text) => {
    const sp = document.createElement('span');
    sp.className = `badge ${cls}`;
    sp.textContent = text;
    return sp;
  };
  diffBadgeStrip.append(
    mkBadge('add', `+${add}`),
    mkBadge('mod', `~${mod}`),
    mkBadge('rem', `-${rem}`),
  );
  if (lastDiff.has_breaking) {
    diffBadgeStrip.append(mkBadge('brk', `${tr('diffBreakingTag')} (${brk})`));
  }

  const entries = [];
  const pushSet = (kindLabel, set) => {
    if (!set) return;
    for (const e of set.added || []) {
      entries.push({ cls: 'is-add', tag: `+ ${kindLabel}`, id: e.id, label: e.label, detail: e.detail || '', side: 'new' });
    }
    for (const m of set.modified || []) {
      const fields = (m.changes || []).map((ch) => `${ch.field}${ch.breaking ? ' [BREAKING]' : ''}`).join(', ');
      entries.push({ cls: 'is-mod', tag: `~ ${kindLabel}`, id: m.id, label: m.label, detail: fields, side: 'new' });
    }
    for (const e of set.removed || []) {
      entries.push({ cls: 'is-rem', tag: `- ${kindLabel}`, id: e.id, label: e.label, detail: `${e.detail ? `${e.detail} ` : ''}[BREAKING]`, side: 'old' });
    }
  };
  pushSet('GROUP', lastDiff.groups);
  pushSet('NODE', lastDiff.nodes);
  pushSet('EDGE', lastDiff.edges);

  if (entries.length === 0) {
    const okRow = document.createElement('div');
    okRow.className = 'diag-row';
    okRow.textContent = tr('diffNoChanges');
    diagBox.appendChild(okRow);
    return;
  }

  const frag = document.createDocumentFragment();
  for (const item of entries) {
    const srcText = item.side === 'old' ? diffOldInput.value : diffNewInput.value;
    const range = locateEntityLineRange(srcText, item.id);
    const row = document.createElement(range ? 'button' : 'div');
    if (range) row.type = 'button';
    row.className = range ? 'diag-row is-clickable' : 'diag-row';

    const code = document.createElement('span');
    code.className = `diag-code ${item.cls}`;
    code.textContent = `[${item.tag}]`;
    const msg = document.createTextNode(`${item.id} (${item.label})${item.detail ? ' — ' : ''}`);
    const sug = document.createElement('span');
    sug.className = 'diag-sug';
    sug.textContent = item.detail || '';
    row.append(code, msg, sug);

    if (range) {
      row.addEventListener('click', () => {
        if (item.side === 'old') {
          diffOldSelectedRange = range;
          diffNewSelectedRange = null;
          syncDiffHighlight('old');
          syncDiffHighlight('new');
          scrollDiffEditorToLine('old', range[0]);
        } else {
          diffNewSelectedRange = range;
          diffOldSelectedRange = null;
          syncDiffHighlight('new');
          syncDiffHighlight('old');
          scrollDiffEditorToLine('new', range[0]);
        }
      });
    }
    frag.appendChild(row);
  }
  diagBox.appendChild(frag);
}

function renderDiffNow(shouldFit = false) {
  if (!wasm || !wasm.wasm_diff) return;
  syncCanvasStageTheme();
  const oldBytes = enc.encode(diffOldInput.value);
  const newBytes = enc.encode(diffNewInput.value);
  const themeBytes = enc.encode(JSON.stringify({ theme_mode: Number(themeSelect.value) }));
  const oldPtr = writeBytes(oldBytes);
  const newPtr = writeBytes(newBytes);
  const themePtr = writeBytes(themeBytes);
  let payload = null;
  let elapsed = 0;
  try {
    const t0 = performance.now();
    wasm.wasm_diff(oldPtr, oldBytes.length, newPtr, newBytes.length, themePtr, themeBytes.length);
    elapsed = performance.now() - t0;
    payload = readWasmJsonResult();
  } finally {
    wasm.wasm_dealloc(themePtr, themeBytes.length);
    wasm.wasm_dealloc(newPtr, newBytes.length);
    wasm.wasm_dealloc(oldPtr, oldBytes.length);
  }

  lastElapsedMs = elapsed;
  if (payload && payload.ok && payload.svg) {
    lastDiff = payload.diff || null;
    lastDiffError = null;
    lastSvg = payload.svg;
    lastWidth = Number(payload.width) || 0;
    lastHeight = Number(payload.height) || 0;
    svgHost.innerHTML = payload.svg;
    if (shouldFit) fitCanvas();
  } else {
    lastDiff = null;
    lastDiffError = (payload && payload.error) || 'Failed to compute diff.';
  }
  refreshDiffStatusAndSummary();
}

function setEditorMode(mode, { focusTab = false } = {}) {
  const next = mode === 'diff' ? 'diff' : 'edit';
  editorMode = next;
  const isDiff = next === 'diff';
  tabEdit.setAttribute('aria-selected', String(!isDiff));
  tabEdit.tabIndex = isDiff ? -1 : 0;
  tabDiff.setAttribute('aria-selected', String(isDiff));
  tabDiff.tabIndex = isDiff ? 0 : -1;
  if (focusTab) (isDiff ? tabDiff : tabEdit).focus();

  panelEdit.hidden = isDiff;
  panelDiff.hidden = !isDiff;
  editBarActions.hidden = isDiff;
  diffBarActions.hidden = !isDiff;

  if (isDiff) {
    if (!diffInitialized) {
      diffInitialized = true;
      diffOldInput.value = DIFF_DEMO_OLD;
      diffNewInput.value = DIFF_DEMO_NEW;
    }
    syncDiffHighlight('old');
    syncDiffHighlight('new');
    renderDiffNow(true);
  } else {
    syncIrHighlight();
    renderNow(true);
  }
}

tabEdit.addEventListener('click', () => setEditorMode('edit'));
tabDiff.addEventListener('click', () => setEditorMode('diff'));
modeTablist.addEventListener('keydown', (e) => {
  if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
    e.preventDefault();
    setEditorMode(editorMode === 'edit' ? 'diff' : 'edit', { focusTab: true });
  } else if (e.key === 'Home') {
    e.preventDefault();
    setEditorMode('edit', { focusTab: true });
  } else if (e.key === 'End') {
    e.preventDefault();
    setEditorMode('diff', { focusTab: true });
  }
});

diffDemoBtn.addEventListener('click', () => {
  diffOldSelectedRange = null;
  diffNewSelectedRange = null;
  diffOldInput.value = DIFF_DEMO_OLD;
  diffNewInput.value = DIFF_DEMO_NEW;
  syncDiffHighlight('old');
  syncDiffHighlight('new');
  renderDiffNow(true);
  reportActionStatus(tr('diffDemoLoaded'), true);
});

diffFromCurrentBtn.addEventListener('click', () => {
  diffOldSelectedRange = null;
  diffNewSelectedRange = null;
  diffOldInput.value = editor.value;
  if (!diffNewInput.value.trim()) diffNewInput.value = editor.value;
  syncDiffHighlight('old');
  syncDiffHighlight('new');
  renderDiffNow(true);
  reportActionStatus(tr('diffCopiedBase'), true);
});

diffSwapBtn.addEventListener('click', () => {
  const prevOld = diffOldInput.value;
  diffOldInput.value = diffNewInput.value;
  diffNewInput.value = prevOld;
  diffOldSelectedRange = null;
  diffNewSelectedRange = null;
  syncDiffHighlight('old');
  syncDiffHighlight('new');
  renderDiffNow(false);
  reportActionStatus(tr('diffSwapped'), true);
});

diffOldInput.addEventListener('input', () => {
  diffOldSelectedRange = null;
  syncDiffHighlight('old');
  clearTimeout(renderTimer);
  renderTimer = setTimeout(() => renderDiffNow(false), 120);
});

diffNewInput.addEventListener('input', () => {
  diffNewSelectedRange = null;
  syncDiffHighlight('new');
  clearTimeout(renderTimer);
  renderTimer = setTimeout(() => renderDiffNow(false), 120);
});

function setIrSource(text, { shouldFit = true, clearImportNotes = true } = {}) {
  if (clearImportNotes) lastImportWarnings = [];
  selectedLineRange = null;
  currentErrorLine = null;
  editor.value = text;
  syncIrHighlight();
  renderNow(shouldFit);
}

async function loadPreset(filename, { clearHash = false } = {}) {
  if (clearHash && hasShareHash(window.location.hash)) {
    history.replaceState(null, '', window.location.pathname + window.location.search);
  }
  const res = await fetch(`./dist/examples/${filename}`);
  const text = await res.text();
  setIrSource(text, { shouldFit: true });
}

async function applyShareHash(hash) {
  const decoded = await decodeShareHash(hash);
  if (!decoded.ok) {
    reportActionStatus(decoded.error || tr('statusInvalidShare'), false);
    return false;
  }
  if (decoded.theme) {
    themeSelect.value = decoded.theme;
    syncCanvasStageTheme();
  }
  if (decoded.flow) {
    flowSelect.value = decoded.flow;
    svgHost.dataset.flowMode = decoded.flow;
  }
  setIrSource(decoded.source, { shouldFit: true });
  reportActionStatus(tr('statusSharedLoaded'), true);
  return true;
}

async function instantiateWasmStreaming(url) {
  const res = await fetch(url);
  if (typeof WebAssembly.instantiateStreaming === 'function') {
    const ct = (res.headers.get('content-type') || '').toLowerCase();
    if (ct.includes('application/wasm')) {
      try {
        const { instance } = await WebAssembly.instantiateStreaming(res.clone(), {});
        return instance;
      } catch {
        // Fall through to arrayBuffer instantiation on non-streaming hosts.
      }
    }
  }
  const { instance } = await WebAssembly.instantiate(await res.arrayBuffer(), {});
  return instance;
}

function applyInitialQueryParams() {
  const params = new URLSearchParams(window.location.search);
  const preset = params.get('preset');
  if (preset && Array.from(presetSelect.options).some((opt) => opt.value === preset)) {
    presetSelect.value = preset;
  }
  const theme = params.get('theme');
  if (theme && ['1', '2', '3', '4', '5'].includes(theme)) {
    themeSelect.value = theme;
  }
  const flow = params.get('flow');
  if (flow && ['auto', 'all', 'marked', 'off'].includes(flow)) {
    flowSelect.value = flow;
    svgHost.dataset.flowMode = flow;
  }
  return {
    initialMode: params.get('mode') === 'diff' ? 'diff' : 'edit',
  };
}

async function boot() {
  const { initialMode } = applyInitialQueryParams();
  applyTranslations();
  syncCanvasStageTheme();
  mermaidInput.value = MERMAID_SAMPLES.flow;
  syncMermaidHighlight(null);

  const hasInitialShare = hasShareHash(window.location.hash);
  const totalAssets = 1 + FONT_SPECS.length + (hasInitialShare ? 0 : 1);
  let loadedCount = 0;
  const markAssetDone = () => {
    loadedCount += 1;
    stageLoaderDetail.textContent = tr('loadingStageDetail', { done: loadedCount, total: totalAssets });
  };
  stageLoaderDetail.textContent = tr('loadingStageDetail', { done: 0, total: totalAssets });

  // Parallel cold-start fetch: WASM streaming + all 5 fonts + initial preset concurrently.
  const wasmPromise = instantiateWasmStreaming('./dist/specdraw_core.wasm').then((inst) => {
    markAssetDone();
    return inst;
  });
  const fontPromises = FONT_SPECS.map((spec) =>
    fetch(spec.url)
      .then((r) => r.arrayBuffer())
      .then((buf) => {
        markAssetDone();
        return { spec, bytes: new Uint8Array(buf) };
      }),
  );
  const presetPromise = hasInitialShare
    ? Promise.resolve(null)
    : fetch(`./dist/examples/${presetSelect.value}`)
        .then((r) => r.text())
        .then((txt) => {
          markAssetDone();
          return txt;
        });

  const [instance, fonts, initialPresetText] = await Promise.all([
    wasmPromise,
    Promise.all(fontPromises),
    presetPromise,
  ]);

  wasm = instance.exports;
  loadedFonts = fonts;
  for (const { bytes } of loadedFonts) {
    const ptr = writeBytes(bytes);
    wasm.wasm_load_font(ptr, bytes.length);
    wasm.wasm_dealloc(ptr, bytes.length);
  }
  wasm.wasm_init_engine();

  if (hasInitialShare) {
    const restored = await applyShareHash(window.location.hash);
    if (!restored) {
      await loadPreset(presetSelect.value);
    }
  } else if (initialMode === 'diff') {
    if (initialPresetText !== null) editor.value = initialPresetText;
    setEditorMode('diff');
  } else if (initialPresetText !== null) {
    setIrSource(initialPresetText, { shouldFit: true });
  }
  stageLoader.hidden = true;
}

// -------------------------------------------------------------------------
// Canvas Pan / Zoom / Hover Focus / Click-to-Locate IR Source
// -------------------------------------------------------------------------
canvasStage.addEventListener('pointerdown', (e) => {
  if (e.button !== 0 && e.button !== 1) return;
  if (e.target.closest('[data-no-pan]')) return;
  clearHoverFocus();
  e.preventDefault();
  try { canvasStage.setPointerCapture(e.pointerId); } catch {}
  const nodeEl = e.target && typeof e.target.closest === 'function' ? e.target.closest('[data-node]') : null;
  const rawNode = nodeEl && svgHost.contains(nodeEl) ? nodeEl.getAttribute('data-node') || '' : '';
  const clickedNodeId = rawNode.endsWith('_footer') ? rawNode.slice(0, -7) : rawNode;
  panState = {
    pointerId: e.pointerId,
    startX: e.clientX,
    startY: e.clientY,
    panX: camera.panX,
    panY: camera.panY,
    moved: false,
    clickedNodeId: clickedNodeId || null,
  };
});

canvasStage.addEventListener('pointermove', (e) => {
  if (!panState) {
    const nodeEl = e.target && typeof e.target.closest === 'function' ? e.target.closest('[data-node]') : null;
    if (nodeEl && svgHost.contains(nodeEl)) {
      const raw = nodeEl.getAttribute('data-node') || '';
      applyHoverFocus(raw.endsWith('_footer') ? raw.slice(0, -7) : raw);
    } else if (hoveredNodeId !== null) {
      clearHoverFocus();
    }
    return;
  }
  if (e.pointerId !== panState.pointerId) return;
  const dx = e.clientX - panState.startX;
  const dy = e.clientY - panState.startY;
  if (Math.hypot(dx, dy) > 4) panState.moved = true;
  camera.panX = panState.panX + dx;
  camera.panY = panState.panY + dy;
  scheduleCameraFrame();
});

function endPan(e, isUp) {
  if (!panState || (e.pointerId !== undefined && e.pointerId !== panState.pointerId)) return;
  const finished = panState;
  panState = null;
  try {
    if (canvasStage.hasPointerCapture(finished.pointerId)) {
      canvasStage.releasePointerCapture(finished.pointerId);
    }
  } catch {}
  if (isUp && !finished.moved) {
    if (finished.clickedNodeId) {
      const range = locateEntityLineRange(editor.value, finished.clickedNodeId, 'node');
      if (range) {
        selectedLineRange = range;
        syncIrHighlight();
        scrollEditorToLine(range[0]);
      }
    } else if (selectedLineRange !== null) {
      selectedLineRange = null;
      syncIrHighlight();
    }
  }
}
canvasStage.addEventListener('pointerup', (e) => endPan(e, true));
canvasStage.addEventListener('pointercancel', (e) => endPan(e, false));
canvasStage.addEventListener('lostpointercapture', (e) => endPan(e, false));
canvasStage.addEventListener('pointerleave', () => {
  if (!panState) clearHoverFocus();
});

canvasStage.addEventListener('wheel', (e) => {
  e.preventDefault();
  const dx = Number(e.deltaX) || 0;
  const dy = Number(e.deltaY) || 0;
  const mode = Number(e.deltaMode) || 0;
  let gesture = 'pan';
  if (e.ctrlKey || e.metaKey) {
    gesture = 'zoom';
  } else if (dx !== 0) {
    wheelGestureMode = 'pan';
    gesture = 'pan';
  } else if (wheelGestureMode !== null) {
    gesture = wheelGestureMode;
  } else {
    const isDiscreteMouse = mode !== 0 || (Math.abs(dy) >= 100 && Number.isInteger(dy));
    wheelGestureMode = isDiscreteMouse ? 'zoom' : 'pan';
    gesture = wheelGestureMode;
  }
  if (gesture === 'pan') {
    camera.panX -= e.shiftKey && dx === 0 ? dy : dx;
    camera.panY -= e.shiftKey && dx === 0 ? 0 : dy;
    scheduleCameraFrame();
  } else {
    const rect = canvasStage.getBoundingClientRect();
    const rawDy = mode === 1 ? dy * 16 : mode === 2 ? dy * 240 : dy;
    const isPinch = Boolean(e.ctrlKey) && mode === 0 && Math.abs(rawDy) < 50;
    const factor = Math.exp(-clamp(rawDy, -240, 240) * (isPinch ? 0.009 : 0.0018));
    zoomAround(e.clientX - rect.left, e.clientY - rect.top, factor);
  }
  clearTimeout(wheelGestureTimer);
  wheelGestureTimer = setTimeout(() => { wheelGestureMode = null; }, 180);
}, { passive: false });

canvasStage.addEventListener('dblclick', (e) => {
  if (!e.target.closest('[data-no-pan]')) fitCanvas();
});

zoomOutBtn.addEventListener('click', () => {
  const rect = canvasStage.getBoundingClientRect();
  zoomAround(rect.width * 0.5, rect.height * 0.5, 1 / 1.2);
});
zoomInBtn.addEventListener('click', () => {
  const rect = canvasStage.getBoundingClientRect();
  zoomAround(rect.width * 0.5, rect.height * 0.5, 1.2);
});
zoomResetBtn.addEventListener('click', () => {
  camera.zoom = 1.0;
  camera.panX = 24.0;
  camera.panY = 24.0;
  applyCamera();
});
fitBtn.addEventListener('click', fitCanvas);

// -------------------------------------------------------------------------
// Editor Input, YAML/JSON Switch, Presets & Hash Restoration
// -------------------------------------------------------------------------
editor.addEventListener('input', () => {
  selectedLineRange = null;
  syncIrHighlight();
  clearTimeout(renderTimer);
  renderTimer = setTimeout(() => renderNow(false), 120);
});

function convertIrFormat(toJson) {
  if (!wasm || !wasm.wasm_convert_format) return;
  const currentFmt = detectHighlightFormat(editor.value);
  if ((toJson && currentFmt === 'json') || (!toJson && currentFmt === 'yaml')) return;
  const srcBytes = enc.encode(editor.value);
  const ptr = writeBytes(srcBytes);
  wasm.wasm_convert_format(ptr, srcBytes.length, toJson ? 1 : 0);
  wasm.wasm_dealloc(ptr, srcBytes.length);
  const payload = readWasmJsonResult();
  if (payload.ok && payload.output) {
    setIrSource(payload.output, { shouldFit: false, clearImportNotes: false });
    reportActionStatus(tr('statusConvertedFormat', { fmt: toJson ? 'JSON' : 'YAML' }), true);
  } else {
    reportActionStatus(tr('statusConvertFormatFailed'), false);
  }
}

fmtYamlBtn.addEventListener('click', () => convertIrFormat(false));
fmtJsonBtn.addEventListener('click', () => convertIrFormat(true));

presetSelect.addEventListener('change', () => {
  if (editorMode === 'diff') setEditorMode('edit');
  loadPreset(presetSelect.value, { clearHash: true });
});
window.addEventListener('hashchange', () => {
  if (wasm && hasShareHash(window.location.hash)) {
    applyShareHash(window.location.hash);
  }
});
themeSelect.addEventListener('change', () => {
  if (editorMode === 'diff') renderDiffNow(false);
  else renderNow(false);
});
flowSelect.addEventListener('change', () => {
  svgHost.dataset.flowMode = flowSelect.value;
});

// -------------------------------------------------------------------------
// Local File Open & Drag-and-Drop (.specdraw.yaml / .specdraw.json / .mmd)
// -------------------------------------------------------------------------
function importMermaidSource(
  source,
  { enhance = true, targetKind = 'auto', formatCode = 0, closeDialog = false } = {},
) {
  if (!wasm || (!wasm.wasm_import_source && !wasm.wasm_import_mermaid_opts && !wasm.wasm_import_mermaid)) return false;
  const srcBytes = enc.encode(source);
  const ptr = writeBytes(srcBytes);
  const targetFlag =
    targetKind === 'arch' ? 2 : targetKind === 'c4' ? 4 : targetKind === 'sequence' ? 8 : 0;
  const flags = (enhance ? 1 : 0) | targetFlag;
  if (wasm.wasm_import_source) {
    wasm.wasm_import_source(ptr, srcBytes.length, formatCode, flags);
  } else if (wasm.wasm_import_mermaid_opts) {
    wasm.wasm_import_mermaid_opts(ptr, srcBytes.length, flags);
  } else {
    wasm.wasm_import_mermaid(ptr, srcBytes.length);
  }
  wasm.wasm_dealloc(ptr, srcBytes.length);
  const payload = readWasmJsonResult();
  if (payload.ok && payload.yaml) {
    mermaidError.textContent = '';
    if (closeDialog) mermaidDialog.close();
    lastImportWarnings = Array.isArray(payload.warnings) ? payload.warnings : [];
    setIrSource(payload.yaml, { shouldFit: true, clearImportNotes: false });
    const statusKey =
      payload.source_format === 'sql'
        ? 'statusSqlImported'
        : payload.source_format === 'prisma'
          ? 'statusPrismaImported'
          : payload.source_format === 'compose'
            ? 'statusComposeImported'
            : payload.source_format === 'cargo'
              ? 'statusCargoImported'
              : payload.source_format === 'openapi'
                ? 'statusOpenApiImported'
                : payload.source_format === 'terraform'
                  ? 'statusTerraformImported'
                  : payload.source_format === 'gha'
                    ? 'statusGhaImported'
                    : targetKind === 'arch'
                      ? 'statusMermaidImportedArch'
                      : 'statusMermaidImported';
    reportActionStatus(tr(statusKey), true);
    return true;
  }
  const errMsg = `${tr('mermaidErrorPrefix')}${payload.error || 'unknown'}`;
  if (closeDialog) {
    mermaidError.textContent = errMsg;
    syncMermaidHighlight(extractErrorLine(payload.error || ''));
  } else {
    reportActionStatus(errMsg, false);
  }
  return false;
}

async function loadLocalFile(file) {
  if (!file) return;
  try {
    const text = await file.text();
    const lower = file.name.toLowerCase();
    if (lower.endsWith('.mmd') || lower.endsWith('.mermaid')) {
      importMermaidSource(text, { enhance: true, targetKind: 'auto', formatCode: 1, closeDialog: false });
    } else if (lower.endsWith('.sql') || lower.endsWith('.ddl')) {
      importMermaidSource(text, { enhance: true, targetKind: 'auto', formatCode: 2, closeDialog: false });
    } else if (lower.endsWith('.prisma')) {
      importMermaidSource(text, { enhance: true, targetKind: 'auto', formatCode: 6, closeDialog: false });
    } else if (lower.endsWith('.proto')) {
      importMermaidSource(text, { enhance: true, targetKind: 'auto', formatCode: 8, closeDialog: false });
    } else if (lower.endsWith('.graphql') || lower.endsWith('.gql') || lower.endsWith('.graphqls')) {
      importMermaidSource(text, { enhance: true, targetKind: 'auto', formatCode: 9, closeDialog: false });
    } else if (lower.endsWith('.tf') || lower.endsWith('.tofu') || lower.endsWith('.tf.json')) {
      importMermaidSource(text, { enhance: true, targetKind: 'auto', formatCode: 10, closeDialog: false });
    } else if (lower === 'cargo.toml' || lower.endsWith('/cargo.toml')) {
      importMermaidSource(text, { enhance: true, targetKind: 'auto', formatCode: 3, closeDialog: false });
    } else if (
      lower === 'compose.yml' ||
      lower === 'compose.yaml' ||
      lower.includes('docker-compose.') ||
      lower.endsWith('.compose.yml') ||
      lower.endsWith('.compose.yaml')
    ) {
      importMermaidSource(text, { enhance: true, targetKind: 'auto', formatCode: 5, closeDialog: false });
    } else if (
      !lower.includes('.specdraw') &&
      (/^\s*(?:openapi|services|apiVersion|jobs)\s*:/m.test(text) ||
        /^\s*\{\s*"(?:openapi|packages|apiVersion|jobs)"\s*:/.test(text))
    ) {
      importMermaidSource(text, { enhance: true, targetKind: 'auto', formatCode: 0, closeDialog: false });
    } else {
      setIrSource(text, { shouldFit: true });
      reportActionStatus(tr('statusFileLoaded', { name: file.name }), true);
    }
  } catch {
    reportActionStatus(tr('statusFileFailed'), false);
  }
}

openFileBtn.addEventListener('click', () => openFileInput.click());
openFileInput.addEventListener('change', () => {
  const file = openFileInput.files && openFileInput.files[0];
  openFileInput.value = '';
  if (file) loadLocalFile(file);
});

window.addEventListener('dragenter', (e) => {
  if (!e.dataTransfer || !Array.from(e.dataTransfer.types || []).includes('Files')) return;
  e.preventDefault();
  dragDepth += 1;
  dropOverlay.hidden = false;
});
window.addEventListener('dragover', (e) => {
  if (!e.dataTransfer || !Array.from(e.dataTransfer.types || []).includes('Files')) return;
  e.preventDefault();
  e.dataTransfer.dropEffect = 'copy';
});
window.addEventListener('dragleave', () => {
  dragDepth = Math.max(0, dragDepth - 1);
  if (dragDepth === 0) dropOverlay.hidden = true;
});
window.addEventListener('drop', (e) => {
  e.preventDefault();
  dragDepth = 0;
  dropOverlay.hidden = true;
  const file = e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files[0];
  if (file) loadLocalFile(file);
});

// -------------------------------------------------------------------------
// Native <dialog closedby="any"> Mermaid Importer with Syntax Highlighting
// -------------------------------------------------------------------------
importMmdBtn.addEventListener('click', () => {
  mermaidError.textContent = '';
  if (!mermaidInput.value.trim()) mermaidInput.value = MERMAID_SAMPLES.flow;
  syncMermaidHighlight(null);
  mermaidDialog.showModal();
});
mermaidCancelBtn.addEventListener('click', () => mermaidDialog.close());
mermaidCloseX.addEventListener('click', () => mermaidDialog.close());

if (!('closedBy' in HTMLDialogElement.prototype)) {
  const outside = (e, dialog) => {
    const r = dialog.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  };
  let pressedOutside = false;
  mermaidDialog.addEventListener('pointerdown', (e) => {
    pressedOutside = outside(e, mermaidDialog);
  });
  mermaidDialog.addEventListener('pointerup', (e) => {
    if (pressedOutside && outside(e, mermaidDialog)) mermaidDialog.close();
  });
}

mermaidInput.addEventListener('input', () => {
  mermaidError.textContent = '';
  syncMermaidHighlight(null);
});

const sampleBindings = [
  ['mmd-sample-flow', 'flow'],
  ['mmd-sample-seq', 'seq'],
  ['mmd-sample-mindmap', 'mindmap'],
  ['mmd-sample-class', 'class'],
  ['mmd-sample-er', 'er'],
  ['mmd-sample-state', 'state'],
  ['mmd-sample-c4', 'c4'],
  ['mmd-sample-gantt', 'gantt'],
  ['mmd-sample-sql', 'sql'],
  ['mmd-sample-prisma', 'prisma'],
  ['mmd-sample-compose', 'compose'],
  ['mmd-sample-k8s', 'k8s'],
  ['mmd-sample-proto', 'proto'],
  ['mmd-sample-graphql', 'graphql'],
  ['mmd-sample-terraform', 'terraform'],
  ['mmd-sample-gha', 'gha'],
  ['mmd-sample-cargo', 'cargo'],
  ['mmd-sample-openapi', 'openapi'],
];
for (const [btnId, sampleKey] of sampleBindings) {
  const btn = document.getElementById(btnId);
  if (btn) {
    btn.addEventListener('click', () => {
      mermaidError.textContent = '';
      mermaidInput.value = MERMAID_SAMPLES[sampleKey];
      mermaidInput.scrollTop = 0;
      const autoRadio = document.getElementById('import-target-auto');
      if (autoRadio) autoRadio.checked = true;
      syncMermaidHighlight(null);
    });
  }
}

mermaidConvertBtn.addEventListener('click', () => {
  importMermaidSource(mermaidInput.value, {
    enhance: mermaidEnhanceCb.checked,
    targetKind: importTargetRadios(),
    closeDialog: true,
  });
});

upgradeArchBtn.addEventListener('click', () => {
  if (!wasm || !wasm.wasm_convert_to_arch) return;
  const srcBytes = enc.encode(editor.value);
  const ptr = writeBytes(srcBytes);
  wasm.wasm_convert_to_arch(ptr, srcBytes.length);
  wasm.wasm_dealloc(ptr, srcBytes.length);
  const payload = readWasmJsonResult();
  if (payload.ok && payload.yaml) {
    setIrSource(payload.yaml, { shouldFit: true });
    reportActionStatus(tr('statusUpgradedArch'), true);
  } else {
    reportActionStatus(payload.error || tr('statusUpgradeFailed'), false);
  }
});

// -------------------------------------------------------------------------
// Live Toast Status, Share Link, Clipboard & Export Actions
// -------------------------------------------------------------------------
let statusTimer = null;
let lastStatusAnnouncement = '';
function reportActionStatus(message, ok = true) {
  clearTimeout(statusTimer);
  stageToast.removeAttribute('data-visible');
  stageToast.removeAttribute('data-failed');
  let announced = message;
  if (announced === lastStatusAnnouncement) announced += '\u00A0';
  lastStatusAnnouncement = announced;
  stageToast.textContent = '';
  if (!ok) stageToast.setAttribute('data-failed', '');
  stageToast.setAttribute('data-visible', '');
  requestAnimationFrame(() => { stageToast.textContent = announced; });
  statusTimer = setTimeout(() => {
    stageToast.removeAttribute('data-visible');
    stageToast.removeAttribute('data-failed');
    stageToast.textContent = '';
  }, 2400);
}

async function writeTextClipboard(text, labelKey) {
  if (!text) return;
  const label = tr(labelKey);
  try {
    await navigator.clipboard.writeText(text);
    reportActionStatus(tr('statusCopied', { label }), true);
  } catch {
    reportActionStatus(tr('statusCopyFailed', { label }), false);
  }
}

shareLinkBtn.addEventListener('click', async () => {
  const encoded = await encodeShareHash({
    source: editor.value,
    theme: themeSelect.value,
    flow: flowSelect.value,
  });
  if (!encoded.ok) {
    reportActionStatus(encoded.error || tr('statusShareFailed'), false);
    return;
  }
  history.replaceState(null, '', encoded.hash);
  await writeTextClipboard(window.location.href, 'labelShareLink');
});

copyIrBtn.addEventListener('click', () => writeTextClipboard(editor.value, 'labelIr'));
copyIrMenuBtn.addEventListener('click', () => {
  closeExportPanel();
  writeTextClipboard(editor.value, 'labelIr');
});
copySvgBtn.addEventListener('click', () => {
  closeExportPanel();
  writeTextClipboard(lastSvg, 'labelSvg');
});

downloadPngBtn.addEventListener('click', async () => {
  closeExportPanel();
  if (!lastSvg || !lastWidth || !lastHeight) return;
  downloadPngBtn.disabled = true;
  const selfContainedSvg = embedFontsInSvg(lastSvg);
  const svgBlob = new Blob([selfContainedSvg], { type: 'image/svg+xml;charset=utf-8' });
  const svgUrl = URL.createObjectURL(svgBlob);
  try {
    if (document.fonts && document.fonts.ready) {
      await document.fonts.ready;
    }
    const img = new Image();
    img.decoding = 'async';
    await new Promise((resolve, reject) => {
      img.onload = resolve;
      img.onerror = () => reject(new Error('SVG rasterization failed'));
      img.src = svgUrl;
    });
    const scale = 2;
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(1, Math.round(lastWidth * scale));
    canvas.height = Math.max(1, Math.round(lastHeight * scale));
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('Canvas 2D unavailable');
    ctx.scale(scale, scale);
    ctx.drawImage(img, 0, 0, lastWidth, lastHeight);
    const pngBlob = await new Promise((resolve) => canvas.toBlob(resolve, 'image/png'));
    if (!pngBlob) throw new Error('PNG encoding failed');
    const pngUrl = URL.createObjectURL(pngBlob);
    try {
      const a = document.createElement('a');
      a.href = pngUrl;
      a.download = getExportFilename('png');
      a.click();
      reportActionStatus(tr('statusPngDownloaded'), true);
    } finally {
      URL.revokeObjectURL(pngUrl);
    }
  } catch {
    reportActionStatus(tr('statusPngFailed'), false);
  } finally {
    URL.revokeObjectURL(svgUrl);
    downloadPngBtn.disabled = false;
  }
});

downloadBtn.addEventListener('click', () => {
  closeExportPanel();
  if (!lastSvg) return;
  const blob = new Blob([lastSvg], { type: 'image/svg+xml;charset=utf-8' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = getExportFilename('svg');
  a.click();
  URL.revokeObjectURL(url);
  reportActionStatus(tr('statusSvgDownloaded'), true);
});

boot().catch((err) => {
  stageLoader.hidden = true;
  statusBadge.className = 'badge err';
  statusBadge.textContent = tr('bootError');
  diagBox.textContent = String(err);
});
