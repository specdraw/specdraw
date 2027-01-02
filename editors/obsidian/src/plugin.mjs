// Thin-shell Obsidian Community Plugin for SpecDraw (`id: "specdraw"`).
// - Renders ```specdraw, ```specdraw-yaml, and ```specdraw-json code blocks offline via WASM.
// - Auto-syncs Obsidian light/dark themes (`css-change` event + body `.theme-dark`).
// - Provides an accessible toolbar (`role="toolbar"` + `focusgroup` + roving tabindex fallback
//   + `role="status"` live region) and native Obsidian right-click `Menu` with:
//   Copy SVG, Copy 2x PNG, Export editable DrawingML `.pptx`, and Open in Playground.
// - Strictly zero raw HTML string injection, zero global `app`, zero debug logging, and `isDesktopOnly: false`.

import { MarkdownRenderChild, Menu, Notice, Plugin, PluginSettingTab, Setting } from 'obsidian';

import {
  BUNDLED_FONT_SPECS,
  SpecDrawObsidianEngine,
  resolveEffectiveTheme,
} from './engine.mjs';
import { DEFAULT_PLAYGROUND_URL, buildPlaygroundUrl } from './share.mjs';
import {
  buildFontFaceCss,
  derivePptxFilename,
  parseSafeSvgElement,
  renderSvgToPngBlob,
} from './svg.mjs';

export const DEFAULT_SETTINGS = Object.freeze({
  theme: 'auto',
  pngScale: 2,
  playgroundUrl: DEFAULT_PLAYGROUND_URL,
  showToolbar: true,
});

const SUPPORTED_FENCES = Object.freeze(['specdraw', 'specdraw-yaml', 'specdraw-json']);

let lastLiveAnnouncement = '';

function wireRovingToolbarKeyboard(toolbarEl) {
  if (typeof HTMLElement !== 'undefined' && 'focusGroup' in HTMLElement.prototype) {
    return;
  }
  const items = Array.from(toolbarEl.querySelectorAll('button'));
  if (items.length === 0) return;
  items.forEach((btn, idx) => {
    btn.tabIndex = idx === 0 ? 0 : -1;
  });
  toolbarEl.addEventListener('focusin', (evt) => {
    const idx = items.indexOf(evt.target);
    if (idx >= 0) {
      items.forEach((b, i) => {
        b.tabIndex = i === idx ? 0 : -1;
      });
    }
  });
  toolbarEl.addEventListener('keydown', (evt) => {
    const current = items.indexOf(document.activeElement);
    if (current < 0) return;
    const rtl =
      typeof getComputedStyle === 'function' && getComputedStyle(toolbarEl).direction === 'rtl';
    let next = -1;
    if (evt.key === 'ArrowRight') next = (current + (rtl ? -1 : 1) + items.length) % items.length;
    else if (evt.key === 'ArrowLeft')
      next = (current + (rtl ? 1 : -1) + items.length) % items.length;
    else if (evt.key === 'Home') next = 0;
    else if (evt.key === 'End') next = items.length - 1;
    if (next >= 0) {
      evt.preventDefault();
      items.forEach((b, i) => {
        b.tabIndex = i === next ? 0 : -1;
      });
      items[next].focus();
    }
  });
}

function createActionButton(label, title, onClick) {
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'specdraw-btn';
  btn.textContent = label;
  btn.title = title;
  btn.addEventListener('click', (evt) => {
    evt.preventDefault();
    void onClick(btn);
  });
  return btn;
}

class SpecDrawBlockChild extends MarkdownRenderChild {
  constructor(containerEl, plugin, source, sourcePath) {
    super(containerEl);
    this.plugin = plugin;
    this.source = source;
    this.sourcePath = sourcePath;
    this.lastRendered = null;
    this.statusEl = null;
    this.feedbackTimers = new WeakMap();
  }

  onload() {
    this.plugin.registerActiveBlock(this);
    void this.renderBlock();
  }

  onunload() {
    this.plugin.unregisterActiveBlock(this);
  }

  announceStatus(message, buttonEl = null, ok = true) {
    let text = message;
    if (text === lastLiveAnnouncement) {
      text = `${text}\u00A0`;
    }
    lastLiveAnnouncement = text;
    if (this.statusEl) {
      this.statusEl.textContent = text;
    }
    if (buttonEl) {
      const prevTimer = this.feedbackTimers.get(buttonEl);
      if (prevTimer) clearTimeout(prevTimer);
      buttonEl.removeAttribute('data-copied');
      buttonEl.removeAttribute('data-failed');
      buttonEl.setAttribute(ok ? 'data-copied' : 'data-failed', '');
      this.feedbackTimers.set(
        buttonEl,
        setTimeout(() => {
          buttonEl.removeAttribute('data-copied');
          buttonEl.removeAttribute('data-failed');
          if (this.statusEl && this.statusEl.textContent === text) {
            this.statusEl.textContent = '';
          }
        }, 2000),
      );
    }
  }

  async renderBlock() {
    this.containerEl.replaceChildren();
    const wrapper = document.createElement('div');
    wrapper.className = 'specdraw-block';
    this.containerEl.appendChild(wrapper);

    let engine;
    try {
      engine = await this.plugin.ensureEngine();
    } catch (err) {
      this.renderErrorBox(
        wrapper,
        'SpecDraw WASM engine failed to load',
        [err instanceof Error ? err.message : String(err)],
      );
      return;
    }

    const theme = this.plugin.getEffectiveTheme();
    let result;
    try {
      result = engine.render(this.source, theme);
    } catch (err) {
      this.renderErrorBox(
        wrapper,
        'SpecDraw render error',
        [err instanceof Error ? err.message : String(err)],
      );
      return;
    }

    this.lastRendered = { result, theme };

    if (this.plugin.settings.showToolbar) {
      this.mountToolbar(wrapper, result.svg && result.ok);
    }

    const canvas = document.createElement('div');
    canvas.className = 'specdraw-canvas';
    wrapper.appendChild(canvas);

    if (result.svg) {
      try {
        const svgNode = parseSafeSvgElement(result.svg, document);
        canvas.appendChild(svgNode);
      } catch (err) {
        this.renderErrorBox(
          wrapper,
          'Invalid SVG output',
          [err instanceof Error ? err.message : String(err)],
        );
      }
    }

    canvas.addEventListener('contextmenu', (evt) => {
      evt.preventDefault();
      this.openContextMenu(evt);
    });

    if (!result.ok && result.report && Array.isArray(result.report.diagnostics)) {
      const messages = result.report.diagnostics.map((d) => {
        const loc = d.line ? ` (line ${d.line}${d.column ? `:${d.column}` : ''})` : '';
        const fix = d.suggestion ? ` — ${d.suggestion}` : '';
        return `[${d.code}]${loc} ${d.message}${fix}`;
      });
      this.renderErrorBox(
        wrapper,
        `SpecDraw validation failed (${result.report.error_count || messages.length} error(s))`,
        messages,
      );
    }
  }

  mountToolbar(wrapper, hasValidDiagram) {
    const header = document.createElement('div');
    header.className = 'specdraw-header';

    const toolbar = document.createElement('div');
    toolbar.className = 'specdraw-toolbar';
    toolbar.setAttribute('role', 'toolbar');
    toolbar.setAttribute('focusgroup', 'toolbar wrap');
    toolbar.setAttribute('aria-label', 'SpecDraw diagram actions');

    const copyGroup = document.createElement('div');
    copyGroup.className = 'specdraw-toolbar-group';
    copyGroup.setAttribute('role', 'group');
    copyGroup.setAttribute('aria-label', 'Copy');

    const copySvgBtn = createActionButton('Copy SVG', 'Copy pure standard SVG markup', (btn) =>
      this.handleCopySvg(btn),
    );
    const copyPngBtn = createActionButton(
      `Copy ${this.plugin.settings.pngScale}x PNG`,
      'Rasterize and copy crisp PNG image to clipboard',
      (btn) => this.handleCopyPng(btn),
    );
    copyGroup.append(copySvgBtn, copyPngBtn);

    const sep = document.createElement('span');
    sep.className = 'specdraw-toolbar-sep';
    sep.setAttribute('role', 'separator');
    sep.setAttribute('aria-orientation', 'vertical');

    const exportGroup = document.createElement('div');
    exportGroup.className = 'specdraw-toolbar-group';
    exportGroup.setAttribute('role', 'group');
    exportGroup.setAttribute('aria-label', 'Export and playground');

    const pptxBtn = createActionButton(
      'Export PPTX',
      'Export editable DrawingML .pptx slide into your vault',
      (btn) => this.handleExportPptx(btn),
    );
    const playgroundBtn = createActionButton(
      'Playground',
      'Open this diagram in the online SpecDraw Playground',
      (btn) => this.handleOpenPlayground(btn),
    );
    if (!hasValidDiagram) {
      copySvgBtn.setAttribute('aria-disabled', 'true');
      copyPngBtn.setAttribute('aria-disabled', 'true');
      pptxBtn.setAttribute('aria-disabled', 'true');
    }
    exportGroup.append(pptxBtn, playgroundBtn);

    toolbar.append(copyGroup, sep, exportGroup);
    wireRovingToolbarKeyboard(toolbar);

    const status = document.createElement('p');
    status.className = 'specdraw-status';
    status.setAttribute('role', 'status');
    this.statusEl = status;

    header.append(toolbar, status);
    wrapper.appendChild(header);
  }

  openContextMenu(evt) {
    const menu = new Menu();
    menu.addItem((item) =>
      item
        .setTitle('Copy pure SVG')
        .setIcon('copy')
        .onClick(() => {
          void this.handleCopySvg(null);
        }),
    );
    menu.addItem((item) =>
      item
        .setTitle(`Copy ${this.plugin.settings.pngScale}x PNG`)
        .setIcon('image')
        .onClick(() => {
          void this.handleCopyPng(null);
        }),
    );
    menu.addItem((item) =>
      item
        .setTitle('Export editable PPTX to vault')
        .setIcon('presentation')
        .onClick(() => {
          void this.handleExportPptx(null);
        }),
    );
    menu.addSeparator();
    menu.addItem((item) =>
      item
        .setTitle('Open in SpecDraw Playground')
        .setIcon('external-link')
        .onClick(() => {
          void this.handleOpenPlayground(null);
        }),
    );
    menu.addItem((item) =>
      item
        .setTitle('Copy diagram source')
        .setIcon('code')
        .onClick(() => {
          void this.handleCopySource();
        }),
    );
    menu.showAtMouseEvent(evt);
  }

  async handleCopySvg(btn) {
    if (btn && btn.getAttribute('aria-disabled') === 'true') return;
    const svg = this.lastRendered && this.lastRendered.result && this.lastRendered.result.svg;
    if (!svg) {
      this.announceStatus('No valid SVG to copy', btn, false);
      return;
    }
    try {
      await navigator.clipboard.writeText(svg);
      this.announceStatus('SVG copied', btn, true);
      new Notice('SpecDraw: pure SVG copied to clipboard.');
    } catch {
      this.announceStatus('Copy SVG failed', btn, false);
      new Notice('SpecDraw: clipboard write failed.');
    }
  }

  async handleCopyPng(btn) {
    if (btn && btn.getAttribute('aria-disabled') === 'true') return;
    const rendered = this.lastRendered && this.lastRendered.result;
    if (!rendered || !rendered.svg) {
      this.announceStatus('No valid diagram to rasterize', btn, false);
      return;
    }
    try {
      const scale = this.plugin.settings.pngScale || 2;
      const pngBlob = await renderSvgToPngBlob(
        rendered.svg,
        rendered.width,
        rendered.height,
        this.plugin.fontFaceCss,
        scale,
      );
      if (typeof ClipboardItem === 'function' && navigator.clipboard && navigator.clipboard.write) {
        await navigator.clipboard.write([new ClipboardItem({ 'image/png': pngBlob })]);
        this.announceStatus(`${scale}x PNG copied`, btn, true);
        new Notice(`SpecDraw: ${scale}x PNG copied to clipboard.`);
      } else {
        this.triggerBlobDownload(pngBlob, 'specdraw-diagram.png');
        this.announceStatus(`${scale}x PNG downloaded`, btn, true);
        new Notice(`SpecDraw: clipboard image unsupported; downloaded ${scale}x PNG.`);
      }
    } catch (err) {
      this.announceStatus('PNG export failed', btn, false);
      new Notice(`SpecDraw: PNG export failed (${err instanceof Error ? err.message : String(err)}).`);
    }
  }

  async handleExportPptx(btn) {
    if (btn && btn.getAttribute('aria-disabled') === 'true') return;
    try {
      const engine = await this.plugin.ensureEngine();
      const theme = this.plugin.getEffectiveTheme();
      const exported = engine.exportPptx(this.source, theme);
      if (!exported.ok) {
        this.announceStatus('PPTX export failed', btn, false);
        new Notice(`SpecDraw: PPTX export failed — ${exported.error}`);
        return;
      }
      const title =
        this.lastRendered &&
        this.lastRendered.result &&
        this.lastRendered.result.report &&
        this.lastRendered.result.report.summary &&
        this.lastRendered.result.report.summary.title;
      const targetPath = await this.plugin.saveBinaryToVault(
        derivePptxFilename(title, this.sourcePath),
        exported.bytes,
      );
      this.announceStatus(`Saved ${targetPath}`, btn, true);
      new Notice(`SpecDraw: exported editable PPTX to ${targetPath}`);
    } catch (err) {
      this.announceStatus('PPTX export failed', btn, false);
      new Notice(`SpecDraw: PPTX export failed (${err instanceof Error ? err.message : String(err)}).`);
    }
  }

  async handleOpenPlayground(btn) {
    const theme = this.plugin.getEffectiveTheme();
    const res = await buildPlaygroundUrl(
      this.source,
      theme,
      this.plugin.settings.playgroundUrl || DEFAULT_PLAYGROUND_URL,
    );
    if (!res.ok) {
      this.announceStatus('Playground link failed', btn, false);
      new Notice(`SpecDraw: ${res.error}`);
      return;
    }
    window.open(res.url, '_blank', 'noopener,noreferrer');
    this.announceStatus('Opened Playground', btn, true);
  }

  async handleCopySource() {
    try {
      await navigator.clipboard.writeText(this.source);
      new Notice('SpecDraw: diagram source copied.');
    } catch {
      new Notice('SpecDraw: failed copying diagram source.');
    }
  }

  triggerBlobDownload(blob, filename) {
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  renderErrorBox(wrapper, heading, lines) {
    const box = document.createElement('div');
    box.className = 'specdraw-diagnostics';

    const titleEl = document.createElement('p');
    titleEl.className = 'specdraw-diagnostics-title';
    titleEl.textContent = heading;
    box.appendChild(titleEl);

    if (lines.length > 0) {
      const list = document.createElement('ul');
      list.className = 'specdraw-diagnostics-list';
      for (const line of lines) {
        const li = document.createElement('li');
        li.textContent = line;
        list.appendChild(li);
      }
      box.appendChild(list);
    }
    wrapper.appendChild(box);
  }
}

class SpecDrawSettingTab extends PluginSettingTab {
  constructor(app, plugin) {
    super(app, plugin);
    this.plugin = plugin;
  }

  display() {
    const { containerEl } = this;
    containerEl.replaceChildren();

    new Setting(containerEl)
      .setName('Diagram theme')
      .setDesc('Auto follows Obsidian light/dark mode; other values override diagram presets.')
      .addDropdown((dd) =>
        dd
          .addOption('auto', 'Auto (match Obsidian light/dark)')
          .addOption('doc', 'Document preset')
          .addOption('editorial-light', 'Editorial Light')
          .addOption('editorial-dark', 'Editorial Dark')
          .addOption('blueprint', 'Blueprint')
          .addOption('academic', 'Academic')
          .addOption('sketch', 'Sketch')
          .setValue(this.plugin.settings.theme)
          .onChange(async (value) => {
            this.plugin.settings.theme = value;
            await this.plugin.saveSettings();
            this.plugin.rerenderActiveBlocks();
          }),
      );

    new Setting(containerEl)
      .setName('Show diagram toolbar')
      .setDesc('Show quick Copy SVG, Copy PNG, Export PPTX, and Playground buttons above diagrams.')
      .addToggle((toggle) =>
        toggle.setValue(this.plugin.settings.showToolbar).onChange(async (value) => {
          this.plugin.settings.showToolbar = value;
          await this.plugin.saveSettings();
          this.plugin.rerenderActiveBlocks();
        }),
      );

    new Setting(containerEl)
      .setName('PNG export scale')
      .setDesc('Retina pixel ratio used by Copy PNG (2x recommended).')
      .addDropdown((dd) =>
        dd
          .addOption('1', '1x')
          .addOption('2', '2x (Retina)')
          .addOption('3', '3x (Print)')
          .setValue(String(this.plugin.settings.pngScale))
          .onChange(async (value) => {
            this.plugin.settings.pngScale = Number(value) || 2;
            await this.plugin.saveSettings();
            this.plugin.rerenderActiveBlocks();
          }),
      );

    new Setting(containerEl)
      .setName('Playground base URL')
      .setDesc('Target URL used by Open in Playground.')
      .addText((text) =>
        text
          .setPlaceholder(DEFAULT_PLAYGROUND_URL)
          .setValue(this.plugin.settings.playgroundUrl)
          .onChange(async (value) => {
            this.plugin.settings.playgroundUrl = value.trim() || DEFAULT_PLAYGROUND_URL;
            await this.plugin.saveSettings();
          }),
      );
  }
}

export default class SpecDrawPlugin extends Plugin {
  constructor(app, manifest) {
    super(app, manifest);
    this.settings = { ...DEFAULT_SETTINGS };
    this.enginePromise = null;
    this.fontFaceCss = '';
    this.activeBlocks = new Set();
  }

  async onload() {
    await this.loadSettings();

    for (const fence of SUPPORTED_FENCES) {
      this.registerMarkdownCodeBlockProcessor(fence, (source, el, ctx) => {
        const child = new SpecDrawBlockChild(el, this, source, ctx.sourcePath || '');
        ctx.addChild(child);
      });
    }

    this.registerEvent(
      this.app.workspace.on('css-change', () => {
        if (this.settings.theme === 'auto') {
          this.rerenderActiveBlocks();
        }
      }),
    );

    this.addSettingTab(new SpecDrawSettingTab(this.app, this));
  }

  onunload() {
    this.activeBlocks.clear();
  }

  registerActiveBlock(child) {
    this.activeBlocks.add(child);
  }

  unregisterActiveBlock(child) {
    this.activeBlocks.delete(child);
  }

  rerenderActiveBlocks() {
    for (const child of this.activeBlocks) {
      void child.renderBlock();
    }
  }

  isObsidianDarkMode() {
    return (
      typeof document !== 'undefined' &&
      document.body != null &&
      document.body.classList.contains('theme-dark')
    );
  }

  getEffectiveTheme() {
    return resolveEffectiveTheme(this.settings.theme, this.isObsidianDarkMode());
  }

  pluginDirPath() {
    const configDir = this.app.vault.configDir || '.obsidian';
    const id = (this.manifest && this.manifest.id) || 'specdraw';
    return `${configDir}/plugins/${id}`;
  }

  async ensureEngine() {
    if (!this.enginePromise) {
      this.enginePromise = this._loadWasmEngine().catch((err) => {
        this.enginePromise = null;
        throw err;
      });
    }
    return this.enginePromise;
  }

  async _loadWasmEngine() {
    const baseDir = this.pluginDirPath();
    const adapter = this.app.vault.adapter;
    const wasmPath = `${baseDir}/specdraw_core.wasm`;
    const wasmBytes = await adapter.readBinary(wasmPath);

    const fontEntries = [];
    for (const spec of BUNDLED_FONT_SPECS) {
      const fontPath = `${baseDir}/fonts/${spec.file}`;
      try {
        if (await adapter.exists(fontPath)) {
          const buf = await adapter.readBinary(fontPath);
          fontEntries.push({ ...spec, bytes: new Uint8Array(buf) });
        }
      } catch {
        // Optional font face missing; continue with remaining faces.
      }
    }
    this.fontFaceCss = buildFontFaceCss(fontEntries);
    return SpecDrawObsidianEngine.loadFromBytes(wasmBytes, fontEntries);
  }

  async saveBinaryToVault(desiredPath, bytes) {
    const adapter = this.app.vault.adapter;
    let candidate = desiredPath;
    let suffix = 1;
    while (await adapter.exists(candidate)) {
      const dot = desiredPath.lastIndexOf('.');
      if (dot > 0) {
        candidate = `${desiredPath.slice(0, dot)}-${suffix}${desiredPath.slice(dot)}`;
      } else {
        candidate = `${desiredPath}-${suffix}`;
      }
      suffix += 1;
    }
    const arrayBuf = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
    await this.app.vault.createBinary(candidate, arrayBuf);
    return candidate;
  }

  async loadSettings() {
    const saved = await this.loadData();
    this.settings = Object.assign({}, DEFAULT_SETTINGS, saved || {});
  }

  async saveSettings() {
    await this.saveData(this.settings);
  }
}
