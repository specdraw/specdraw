// Zero-backend Pure-Rust WASM VS Code / Cursor extension for SpecDraw.
// Provides live line/column diagnostics (`wasm_validate`), JSON Schema completions,
// Markdown ```specdraw support, and a dual-theme interactive side WebView preview (`wasm_render`).

import * as crypto from 'node:crypto';
import * as fs from 'node:fs';
import * as path from 'node:path';
import * as vscode from 'vscode';

import {
  isMarkdownFilename,
  isSpecdrawIrFilename,
  mapReportDiagnostics,
} from './diagnostics';
import { extractSpecdrawFences, findFenceAtLine } from './fences';
import { readGitHeadContent } from './gitDiff';
import { locateEntityLine } from './locator';
import { buildPreviewHtml } from './previewHtml';
import {
  buildEmbeddedFontStyleCss,
  embedFontsInSvg,
  PreviewThemeMode,
  SpecDrawWasmEngine,
  ValidationReport,
} from './wasmEngine';

interface ActiveDiagramTarget {
  document: vscode.TextDocument;
  source: string;
  /** 0-based line offset in `document` where `source` begins (0 for IR files, bodyStartLine - 1 for Markdown). */
  lineOffset0: number;
  label: string;
  fenceTheme?: string;
}

interface ActiveDiffSession {
  mode: 'git-head' | 'file';
  targetDoc: vscode.TextDocument;
  baseFilePath?: string;
  baseLabel: string;
}

class SpecDrawController implements vscode.Disposable {
  private readonly diagnostics: vscode.DiagnosticCollection;
  private readonly output: vscode.OutputChannel;
  private readonly context: vscode.ExtensionContext;
  private enginePromise: Promise<SpecDrawWasmEngine> | null = null;
  private panel: vscode.WebviewPanel | null = null;
  private panelReady: Promise<void> | null = null;
  private resolvePanelReady: (() => void) | null = null;
  private previewThemeChoice: string;
  private lastSourceDoc: vscode.TextDocument | null = null;
  private activeDiff: ActiveDiffSession | null = null;
  private lastSvg = '';
  private lastWidth = 0;
  private lastHeight = 0;
  private lastSlug = 'diagram';
  private embeddedFontCssPromise: Promise<string> | null = null;
  private pngRequests = new Map<
    string,
    { resolve: (dataUrl: string) => void; reject: (err: Error) => void; timer: ReturnType<typeof setTimeout> }
  >();
  private debounceTimers = new Map<string, ReturnType<typeof setTimeout>>();

  public constructor(context: vscode.ExtensionContext) {
    this.context = context;
    this.diagnostics = vscode.languages.createDiagnosticCollection('specdraw');
    this.output = vscode.window.createOutputChannel('SpecDraw');
    this.previewThemeChoice = vscode.workspace
      .getConfiguration('specdraw')
      .get<string>('defaultTheme', 'auto');
  }

  public dispose(): void {
    for (const timer of this.debounceTimers.values()) {
      clearTimeout(timer);
    }
    this.debounceTimers.clear();
    for (const pending of this.pngRequests.values()) {
      clearTimeout(pending.timer);
      pending.reject(new Error('SpecDraw preview disposed'));
    }
    this.pngRequests.clear();
    this.diagnostics.dispose();
    this.output.dispose();
    this.panel?.dispose();
  }

  private async getEngine(): Promise<SpecDrawWasmEngine> {
    if (!this.enginePromise) {
      const mediaDir = path.join(this.context.extensionPath, 'media');
      const wasmPath = path.join(mediaDir, 'specdraw_core.wasm');
      const fontsDir = path.join(mediaDir, 'fonts');
      this.enginePromise = SpecDrawWasmEngine.loadFromMedia(wasmPath, fontsDir).catch((err) => {
        this.enginePromise = null;
        throw err;
      });
    }
    return this.enginePromise;
  }

  public isSupportedDocument(doc: vscode.TextDocument): boolean {
    return (
      isSpecdrawIrFilename(doc.fileName) ||
      isMarkdownFilename(doc.fileName) ||
      doc.languageId === 'markdown'
    );
  }

  public scheduleValidation(doc: vscode.TextDocument): void {
    if (!this.isSupportedDocument(doc)) return;
    const key = doc.uri.toString();
    const prev = this.debounceTimers.get(key);
    if (prev) clearTimeout(prev);

    const delayMs = vscode.workspace
      .getConfiguration('specdraw')
      .get<number>('debounceMs', 150);

    this.debounceTimers.set(
      key,
      setTimeout(() => {
        this.debounceTimers.delete(key);
        void this.validateDocument(doc, false);
        if (this.panel && this.activeDiff && this.activeDiff.targetDoc.uri.toString() === key) {
          void this.refreshDiffPreview(false);
        } else if (this.panel && this.lastSourceDoc?.uri.toString() === key) {
          void this.refreshPreview(doc, false);
        }
      }, delayMs),
    );
  }

  public clearDiagnostics(doc: vscode.TextDocument): void {
    this.diagnostics.delete(doc.uri);
  }

  public async validateDocument(
    doc: vscode.TextDocument,
    showSummaryOutput: boolean,
  ): Promise<void> {
    if (!this.isSupportedDocument(doc)) return;

    let engine: SpecDrawWasmEngine;
    try {
      engine = await this.getEngine();
    } catch (err) {
      if (showSummaryOutput) {
        void vscode.window.showErrorMessage(
          `SpecDraw WASM engine failed to load: ${String(err)}. Run \`npm run sync-assets\` inside editors/vscode.`,
        );
      }
      return;
    }

    const text = doc.getText();
    const hostLines = text.split(/\r?\n/);
    const vsDiags: vscode.Diagnostic[] = [];
    const reports: Array<{ label: string; report: ValidationReport }> = [];

    if (isSpecdrawIrFilename(doc.fileName)) {
      const report = engine.validate(text);
      reports.push({ label: path.basename(doc.fileName), report });
      for (const mapped of mapReportDiagnostics(text, report, 0, hostLines)) {
        vsDiags.push(this.toVsDiagnostic(mapped));
      }
    } else if (isMarkdownFilename(doc.fileName) || doc.languageId === 'markdown') {
      const fences = extractSpecdrawFences(text).filter((f) => !f.skip);
      for (let i = 0; i < fences.length; i += 1) {
        const fence = fences[i];
        const report = engine.validate(fence.body);
        reports.push({ label: fence.slug ?? `fence #${i + 1}`, report });
        for (const mapped of mapReportDiagnostics(
          fence.body,
          report,
          fence.bodyStartLine - 1,
          hostLines,
        )) {
          vsDiags.push(this.toVsDiagnostic(mapped));
        }
      }
    }

    this.diagnostics.set(doc.uri, vsDiags);

    if (showSummaryOutput) {
      this.output.clear();
      for (const { label, report } of reports) {
        this.output.appendLine(`=== SpecDraw Validation: ${label} ===`);
        this.output.appendLine(
          `Status: ${report.ok ? 'PASS' : 'FAIL'} (${report.error_count} error(s), ${report.warning_count} warning(s))`,
        );
        if (report.summary) {
          this.output.appendLine(
            `Summary: kind=${report.summary.kind}, nodes=${report.summary.node_ids?.length ?? 0}, disconnected=${JSON.stringify(report.summary.disconnected_node_ids ?? [])}`,
          );
          if (report.summary.main_path && report.summary.main_path.length > 0) {
            this.output.appendLine(`Main path: ${report.summary.main_path.join(' -> ')}`);
          }
        }
        for (const d of report.diagnostics) {
          const loc = d.line ? ` (line ${d.line}${d.column ? `:${d.column}` : ''})` : '';
          this.output.appendLine(`  [${d.code}]${loc} ${d.message}`);
          if (d.suggestion) {
            this.output.appendLine(`    Fix: ${d.suggestion}`);
          }
        }
      }
      this.output.show(true);
    }
  }

  public async openPreview(editor?: vscode.TextEditor): Promise<void> {
    this.activeDiff = null;
    await this.ensurePreviewPanel(editor);
    if (this.lastSourceDoc) {
      await this.refreshPreview(this.lastSourceDoc, true);
    }
  }

  private async ensurePreviewPanel(editor?: vscode.TextEditor): Promise<void> {
    const active = editor ?? vscode.window.activeTextEditor;
    if (active && this.isSupportedDocument(active.document)) {
      this.lastSourceDoc = active.document;
    }

    if (this.panel) {
      this.panel.reveal(vscode.ViewColumn.Beside, true);
      return;
    }

    this.panel = vscode.window.createWebviewPanel(
      'specdrawPreview',
      'SpecDraw Preview',
      { viewColumn: vscode.ViewColumn.Beside, preserveFocus: true },
      {
        enableScripts: true,
        retainContextWhenHidden: true,
        localResourceRoots: [vscode.Uri.file(path.join(this.context.extensionPath, 'media'))],
      },
    );
    this.panelReady = new Promise<void>((resolve) => {
      this.resolvePanelReady = resolve;
    });
    const nonce = crypto.randomBytes(16).toString('base64');
    this.panel.webview.html = buildPreviewHtml({
      cspSource: this.panel.webview.cspSource,
      nonce,
      initialThemeChoice: this.previewThemeChoice,
    });
    this.panel.webview.onDidReceiveMessage((msg: unknown) => {
      void this.handleWebviewMessage(msg);
    });
    this.panel.onDidDispose(() => {
      this.panel = null;
      this.panelReady = null;
      this.resolvePanelReady = null;
      this.activeDiff = null;
    });
  }

  public async diffWithGitHead(): Promise<void> {
    const editor = vscode.window.activeTextEditor;
    if (!editor || editor.document.isUntitled) {
      void vscode.window.showWarningMessage(
        'Open a saved SpecDraw IR or supported source file inside a Git repository first.',
      );
      return;
    }
    const targetDoc = editor.document;
    this.lastSourceDoc = targetDoc;
    this.activeDiff = {
      mode: 'git-head',
      targetDoc,
      baseLabel: `HEAD:${path.basename(targetDoc.fileName)}`,
    };
    await this.ensurePreviewPanel(editor);
    await this.refreshDiffPreview(true);
  }

  public async diffWithFile(): Promise<void> {
    const editor = vscode.window.activeTextEditor;
    if (!editor) {
      void vscode.window.showWarningMessage(
        'Open a target SpecDraw IR or supported source file before selecting a base file to compare.',
      );
      return;
    }
    const baseDir = editor.document.isUntitled
      ? vscode.workspace.workspaceFolders?.[0]?.uri
      : vscode.Uri.file(path.dirname(editor.document.fileName));
    const picked = await vscode.window.showOpenDialog({
      canSelectMany: false,
      defaultUri: baseDir,
      openLabel: 'Compare as Base (Before)',
      title: 'Select Base File for SpecDraw Visual Diff',
      filters: {
        'SpecDraw & Architecture Sources': [
          'yaml',
          'yml',
          'json',
          'specdraw',
          'sql',
          'prisma',
          'proto',
          'graphql',
          'gql',
          'mmd',
          'mermaid',
          'tf',
          'tofu',
          'toml',
        ],
        'All Files': ['*'],
      },
    });
    if (!picked || picked.length === 0) return;
    const baseFilePath = picked[0].fsPath;
    const targetDoc = editor.document;
    this.lastSourceDoc = targetDoc;
    this.activeDiff = {
      mode: 'file',
      targetDoc,
      baseFilePath,
      baseLabel: path.basename(baseFilePath),
    };
    await this.ensurePreviewPanel(editor);
    await this.refreshDiffPreview(true);
  }

  private normalizeSourceToIr(
    engine: SpecDrawWasmEngine,
    rawContent: string,
    fileName: string,
  ): { ok: true; ir: string } | { ok: false; error: string } {
    if (isSpecdrawIrFilename(fileName)) {
      return { ok: true, ir: rawContent };
    }
    const imported = engine.importSource(rawContent, { format: 'auto', enhance: false });
    if (imported.ok && imported.yaml) {
      return { ok: true, ir: imported.yaml };
    }
    return {
      ok: false,
      error: imported.error ?? `Unable to parse or import '${path.basename(fileName)}' as SpecDraw IR.`,
    };
  }

  private async refreshDiffPreview(fitOnChange: boolean): Promise<void> {
    if (!this.panel || !this.activeDiff) return;
    const session = this.activeDiff;
    const targetDoc = session.targetDoc;

    let engine: SpecDrawWasmEngine;
    try {
      engine = await this.getEngine();
    } catch (err) {
      void vscode.window.showErrorMessage(`SpecDraw WASM engine failed to load: ${String(err)}`);
      return;
    }

    let oldRaw = '';
    let baseLabel = session.baseLabel;
    let baseNameForDetect = targetDoc.fileName;

    if (session.mode === 'git-head') {
      const head = await readGitHeadContent(targetDoc.fileName);
      if (!head.ok) {
        void vscode.window.showWarningMessage(head.error);
        void this.panel.webview.postMessage({
          type: 'diff',
          svg: '',
          width: 0,
          height: 0,
          diff: null,
          error: head.error,
          baseLabel: 'HEAD',
          title: path.basename(targetDoc.fileName),
          isDarkCanvas: this.resolveThemeMode().isDark,
          fitOnChange,
        });
        return;
      }
      oldRaw = head.content;
      baseLabel = head.refLabel;
    } else if (session.baseFilePath) {
      try {
        oldRaw = await fs.promises.readFile(session.baseFilePath, 'utf-8');
        baseNameForDetect = session.baseFilePath;
      } catch (err) {
        const msg = `Failed reading base file '${session.baseFilePath}': ${String(err)}`;
        void vscode.window.showErrorMessage(msg);
        return;
      }
    }

    const oldIr = this.normalizeSourceToIr(engine, oldRaw, baseNameForDetect);
    if (!oldIr.ok) {
      void vscode.window.showErrorMessage(`Base IR error: ${oldIr.error}`);
      return;
    }
    const newIr = this.normalizeSourceToIr(engine, targetDoc.getText(), targetDoc.fileName);
    if (!newIr.ok) {
      void vscode.window.showErrorMessage(`Target IR error: ${newIr.error}`);
      return;
    }

    const { mode, isDark } = this.resolveThemeMode();
    const t0 = performance.now();
    const res = engine.diff(oldIr.ir, newIr.ir, mode);
    const elapsedMs = performance.now() - t0;

    const baseSlug =
      path.basename(targetDoc.fileName).replace(/\.(specdraw(\.(ya?ml|json))?|sql|prisma|mmd|mermaid|tf|tofu|ya?ml|json|toml)$/i, '') ||
      'diagram';
    if (res.ok && res.svg) {
      this.lastSvg = res.svg;
      this.lastWidth = res.width;
      this.lastHeight = res.height;
      this.lastSlug = `${baseSlug}-diff`;
    }

    this.panel.title = `SpecDraw Diff: ${path.basename(targetDoc.fileName)}`;
    void this.panel.webview.postMessage({
      type: 'diff',
      svg: res.svg,
      width: res.width,
      height: res.height,
      diff: res.diff ?? null,
      summaryText: res.summary_text,
      error: res.error ?? null,
      baseLabel,
      title: path.basename(targetDoc.fileName),
      isDarkCanvas: isDark,
      elapsedMs,
      fitOnChange,
    });
  }

  public onActiveEditorChanged(editor?: vscode.TextEditor): void {
    if (!editor || !this.isSupportedDocument(editor.document)) return;
    this.lastSourceDoc = editor.document;
    void this.validateDocument(editor.document, false);
    if (this.panel) {
      void this.refreshPreview(editor.document, true);
    }
  }

  public onSelectionChanged(event: vscode.TextEditorSelectionChangeEvent): void {
    const doc = event.textEditor.document;
    if (!this.panel) return;
    if (!isMarkdownFilename(doc.fileName) && doc.languageId !== 'markdown') return;
    if (this.lastSourceDoc?.uri.toString() !== doc.uri.toString()) return;
    void this.refreshPreview(doc, false, event.selections[0]?.active.line);
  }

  public onColorThemeChanged(): void {
    if (!this.panel || this.previewThemeChoice !== 'auto') return;
    if (this.activeDiff) {
      void this.refreshDiffPreview(false);
    } else if (this.lastSourceDoc) {
      void this.refreshPreview(this.lastSourceDoc, false);
    }
  }

  private getEmbeddedFontCss(): Promise<string> {
    if (!this.embeddedFontCssPromise) {
      const fontsDir = path.join(this.context.extensionPath, 'media', 'fonts');
      this.embeddedFontCssPromise = buildEmbeddedFontStyleCss(fontsDir).catch((err) => {
        this.embeddedFontCssPromise = null;
        throw err;
      });
    }
    return this.embeddedFontCssPromise;
  }

  public async exportActivePng(): Promise<void> {
    const active = vscode.window.activeTextEditor;
    if (!this.panel) {
      await this.openPreview(active);
    }
    if (!this.lastSvg && this.lastSourceDoc) {
      await this.refreshPreview(this.lastSourceDoc, false);
    }
    if (!this.panel || !this.lastSvg || !this.lastWidth || !this.lastHeight) {
      void vscode.window.showWarningMessage('No valid rendered SpecDraw diagram available to export as PNG.');
      return;
    }

    let dataUrl: string;
    try {
      if (this.panelReady) {
        await this.panelReady;
      }
      const fontCss = await this.getEmbeddedFontCss();
      const selfContainedSvg = embedFontsInSvg(this.lastSvg, fontCss);
      const requestId = crypto.randomBytes(8).toString('hex');
      dataUrl = await new Promise<string>((resolve, reject) => {
        const timer = setTimeout(() => {
          this.pngRequests.delete(requestId);
          reject(new Error('Timed out waiting for WebView 2x PNG rasterization'));
        }, 15_000);
        this.pngRequests.set(requestId, { resolve, reject, timer });
        void this.panel?.webview.postMessage({
          type: 'rasterizePng',
          requestId,
          svg: selfContainedSvg,
          width: this.lastWidth,
          height: this.lastHeight,
          scale: 2,
        });
      });
    } catch (err) {
      void vscode.window.showErrorMessage(`Failed to render 2x PNG: ${String(err)}`);
      return;
    }

    const prefix = 'data:image/png;base64,';
    if (!dataUrl.startsWith(prefix)) {
      void vscode.window.showErrorMessage('WebView returned invalid PNG payload.');
      return;
    }
    const pngBytes = Buffer.from(dataUrl.slice(prefix.length), 'base64');

    const baseDir = this.lastSourceDoc
      ? path.dirname(this.lastSourceDoc.fileName)
      : vscode.workspace.workspaceFolders?.[0]?.uri.fsPath ?? process.cwd();
    const defaultUri = vscode.Uri.file(path.join(baseDir, `${this.lastSlug}.png`));
    const target = await vscode.window.showSaveDialog({
      defaultUri,
      filters: { 'PNG Image': ['png'] },
      title: 'Export SpecDraw PNG (2x)',
    });
    if (!target) return;
    await fs.promises.writeFile(target.fsPath, pngBytes);
    void vscode.window.showInformationMessage(`Exported 2x PNG to ${path.basename(target.fsPath)}`);
  }

  public async convertActiveFormat(): Promise<void> {
    const editor = vscode.window.activeTextEditor;
    if (!editor || !this.isSupportedDocument(editor.document)) {
      void vscode.window.showWarningMessage(
        'Open a .specdraw.yaml, .specdraw.json, .specdraw, or Markdown ```specdraw file first.',
      );
      return;
    }
    const doc = editor.document;
    const target = this.resolveTarget(doc, editor.selection.active.line);
    if (!target) {
      void vscode.window.showWarningMessage('Place the cursor inside a ```specdraw code block first.');
      return;
    }

    let engine: SpecDrawWasmEngine;
    try {
      engine = await this.getEngine();
    } catch (err) {
      void vscode.window.showErrorMessage(`SpecDraw WASM engine failed to load: ${String(err)}`);
      return;
    }

    const toJson = !target.source.trimStart().startsWith('{');
    const converted = engine.convertFormat(target.source, toJson);
    if (!converted.ok || !converted.output) {
      void vscode.window.showErrorMessage(
        `Format conversion failed: ${converted.error ?? 'invalid SpecDraw IR'}`,
      );
      return;
    }

    const edit = new vscode.WorkspaceEdit();
    if (isSpecdrawIrFilename(doc.fileName)) {
      const fullRange = new vscode.Range(
        doc.positionAt(0),
        doc.positionAt(doc.getText().length),
      );
      edit.replace(doc.uri, fullRange, converted.output);
    } else {
      const fences = extractSpecdrawFences(doc.getText());
      const fence = findFenceAtLine(fences, editor.selection.active.line + 1);
      if (!fence) return;
      const bodyLineCount = fence.body.split(/\r?\n/).length;
      const startLine0 = Math.max(0, fence.bodyStartLine - 1);
      const endLine0 = Math.min(doc.lineCount - 1, startLine0 + Math.max(0, bodyLineCount - 1));
      const range = new vscode.Range(
        new vscode.Position(startLine0, 0),
        doc.lineAt(endLine0).range.end,
      );
      edit.replace(doc.uri, range, converted.output.trimEnd());
    }

    await vscode.workspace.applyEdit(edit);
    void vscode.window.showInformationMessage(
      `Converted SpecDraw IR to ${converted.format.toUpperCase()}.`,
    );
  }

  public async importActiveSource(): Promise<void> {
    const editor = vscode.window.activeTextEditor;
    if (!editor) {
      void vscode.window.showWarningMessage(
        'Open a Mermaid, SQL, Prisma, Docker Compose, Cargo.toml, or OpenAPI file to import.',
      );
      return;
    }

    let engine: SpecDrawWasmEngine;
    try {
      engine = await this.getEngine();
    } catch (err) {
      void vscode.window.showErrorMessage(`SpecDraw WASM engine failed to load: ${String(err)}`);
      return;
    }

    const imported = engine.importSource(editor.document.getText(), {
      format: 'auto',
      enhance: true,
    });
    if (!imported.ok || !imported.yaml) {
      void vscode.window.showErrorMessage(
        `SpecDraw import failed: ${imported.error ?? 'unrecognized source format'}`,
      );
      return;
    }

    const newDoc = await vscode.workspace.openTextDocument({
      language: 'yaml',
      content: imported.yaml,
    });
    const shown = await vscode.window.showTextDocument(newDoc, {
      viewColumn: vscode.ViewColumn.Beside,
      preview: false,
    });
    this.lastSourceDoc = shown.document;
    await this.validateDocument(shown.document, false);
    if (this.panel) {
      await this.refreshPreview(shown.document, true);
    }

    const formatLabel = imported.source_format ?? 'external';
    const kindLabel = imported.source_kind ? ` (${imported.source_kind})` : '';
    const warnSuffix =
      imported.warnings.length > 0 ? ` · ${imported.warnings.length} warning(s)` : '';
    void vscode.window.showInformationMessage(
      `Imported ${formatLabel}${kindLabel} to SpecDraw YAML${warnSuffix}.`,
    );
  }

  public async exportActiveSvg(): Promise<void> {
    if (!this.lastSvg && vscode.window.activeTextEditor) {
      await this.refreshPreview(vscode.window.activeTextEditor.document, false);
    }
    if (!this.lastSvg) {
      void vscode.window.showWarningMessage('No valid rendered SpecDraw SVG available to export.');
      return;
    }

    const baseDir = this.lastSourceDoc
      ? path.dirname(this.lastSourceDoc.fileName)
      : vscode.workspace.workspaceFolders?.[0]?.uri.fsPath ?? process.cwd();
    const defaultUri = vscode.Uri.file(path.join(baseDir, `${this.lastSlug}.svg`));
    const target = await vscode.window.showSaveDialog({
      defaultUri,
      filters: { 'Scalable Vector Graphics': ['svg'] },
      title: 'Export SpecDraw SVG',
    });
    if (!target) return;
    await fs.promises.writeFile(target.fsPath, this.lastSvg, 'utf-8');
    void vscode.window.showInformationMessage(`Exported SVG to ${path.basename(target.fsPath)}`);
  }

  private resolveTarget(
    doc: vscode.TextDocument,
    cursorLine0?: number,
  ): ActiveDiagramTarget | null {
    const text = doc.getText();
    if (isSpecdrawIrFilename(doc.fileName)) {
      return {
        document: doc,
        source: text,
        lineOffset0: 0,
        label: path.basename(doc.fileName),
      };
    }
    if (isMarkdownFilename(doc.fileName) || doc.languageId === 'markdown') {
      const fences = extractSpecdrawFences(text);
      const editorLine0 =
        cursorLine0 ??
        vscode.window.visibleTextEditors.find(
          (e) => e.document.uri.toString() === doc.uri.toString(),
        )?.selection.active.line ??
        0;
      const fence = findFenceAtLine(fences, editorLine0 + 1);
      if (!fence) return null;
      return {
        document: doc,
        source: fence.body,
        lineOffset0: fence.bodyStartLine - 1,
        label: fence.slug ? `${path.basename(doc.fileName)} · ${fence.slug}` : path.basename(doc.fileName),
        fenceTheme: fence.theme,
      };
    }
    return null;
  }

  private resolveThemeMode(fenceTheme?: string): { mode: PreviewThemeMode; isDark: boolean } {
    const isVsCodeDark =
      vscode.window.activeColorTheme.kind === vscode.ColorThemeKind.Dark ||
      vscode.window.activeColorTheme.kind === vscode.ColorThemeKind.HighContrast;

    if (this.previewThemeChoice === 'auto') {
      if (fenceTheme && fenceTheme !== 'both') {
        const mapped = this.parseThemeMode(fenceTheme);
        if (mapped) {
          return {
            mode: mapped,
            isDark: mapped === 'editorial-dark' || mapped === 'blueprint',
          };
        }
      }
      return isVsCodeDark
        ? { mode: 'editorial-dark', isDark: true }
        : { mode: 'editorial-light', isDark: false };
    }

    const explicit = this.parseThemeMode(this.previewThemeChoice) ?? 'doc';
    const isDark =
      explicit === 'editorial-dark' ||
      explicit === 'blueprint' ||
      (explicit === 'doc' && isVsCodeDark);
    return { mode: explicit, isDark };
  }

  private parseThemeMode(raw: string): PreviewThemeMode | null {
    switch (raw.trim().toLowerCase()) {
      case 'doc':
        return 'doc';
      case 'light':
      case 'editorial-light':
        return 'editorial-light';
      case 'dark':
      case 'editorial-dark':
        return 'editorial-dark';
      case 'blueprint':
        return 'blueprint';
      case 'academic':
        return 'academic';
      case 'sketch':
        return 'sketch';
      default:
        return null;
    }
  }

  private async refreshPreview(
    doc: vscode.TextDocument,
    fitOnChange: boolean,
    cursorLine0?: number,
  ): Promise<void> {
    if (!this.panel) return;
    const target = this.resolveTarget(doc, cursorLine0);
    if (!target) {
      void this.panel.webview.postMessage({
        type: 'empty',
        message: 'No ```specdraw block found in this Markdown file.',
      });
      return;
    }

    let engine: SpecDrawWasmEngine;
    try {
      engine = await this.getEngine();
    } catch (err) {
      void this.panel.webview.postMessage({
        type: 'empty',
        message: `WASM engine error: ${String(err)}`,
      });
      return;
    }

    const { mode, isDark } = this.resolveThemeMode(target.fenceTheme);
    const t0 = performance.now();
    const res = engine.render(target.source, mode);
    const elapsedMs = performance.now() - t0;

    if (res.svg) {
      this.lastSvg = res.svg;
      this.lastWidth = res.width;
      this.lastHeight = res.height;
      this.lastSlug =
        res.report.summary?.kind
          ? path.basename(doc.fileName).replace(/\.(specdraw(\.(ya?ml|json))?|md|mdx)$/i, '') || 'diagram'
          : 'diagram';
    }

    this.panel.title = `SpecDraw: ${target.label}`;
    void this.panel.webview.postMessage({
      type: 'render',
      svg: res.svg,
      width: res.width,
      height: res.height,
      report: res.report,
      title: target.label,
      isDarkCanvas: isDark,
      elapsedMs,
      fitOnChange,
    });
  }

  private async handleWebviewMessage(raw: unknown): Promise<void> {
    if (!raw || typeof raw !== 'object') return;
    const msg = raw as Record<string, unknown>;
    switch (msg.type) {
      case 'ready':
        this.resolvePanelReady?.();
        this.resolvePanelReady = null;
        if (this.activeDiff) {
          await this.refreshDiffPreview(true);
        } else if (this.lastSourceDoc) {
          await this.refreshPreview(this.lastSourceDoc, true);
        }
        break;
      case 'exitDiff':
        this.activeDiff = null;
        if (this.lastSourceDoc) {
          await this.refreshPreview(this.lastSourceDoc, true);
        }
        break;
      case 'setTheme':
        if (typeof msg.theme === 'string') {
          this.previewThemeChoice = msg.theme;
          if (this.activeDiff) {
            await this.refreshDiffPreview(false);
          } else if (this.lastSourceDoc) {
            await this.refreshPreview(this.lastSourceDoc, false);
          }
        }
        break;
      case 'exportSvg':
        await this.exportActiveSvg();
        break;
      case 'exportPng':
        await this.exportActivePng();
        break;
      case 'pngRendered': {
        const reqId = typeof msg.requestId === 'string' ? msg.requestId : '';
        const pending = this.pngRequests.get(reqId);
        if (pending && typeof msg.dataUrl === 'string') {
          clearTimeout(pending.timer);
          this.pngRequests.delete(reqId);
          pending.resolve(msg.dataUrl);
        }
        break;
      }
      case 'pngError': {
        const reqId = typeof msg.requestId === 'string' ? msg.requestId : '';
        const pending = this.pngRequests.get(reqId);
        if (pending) {
          clearTimeout(pending.timer);
          this.pngRequests.delete(reqId);
          pending.reject(new Error(typeof msg.error === 'string' ? msg.error : 'PNG export error'));
        }
        break;
      }
      case 'jumpToNode':
        if (typeof msg.nodeId === 'string') {
          await this.jumpToSource(null, msg.nodeId);
        }
        break;
      case 'jumpToDiagnostic':
        await this.jumpToSource(
          typeof msg.line === 'number' ? msg.line : null,
          typeof msg.targetId === 'string' ? msg.targetId : null,
        );
        break;
      default:
        break;
    }
  }

  private async jumpToSource(localLine1Based: number | null, entityId: string | null): Promise<void> {
    const doc = this.lastSourceDoc;
    if (!doc) return;
    const target = this.resolveTarget(doc);
    if (!target) return;

    let resolvedLocal = localLine1Based;
    if (resolvedLocal === null && entityId) {
      resolvedLocal = locateEntityLine(target.source, entityId);
    }
    if (resolvedLocal === null) return;

    const hostLine0 = Math.max(
      0,
      Math.min(target.lineOffset0 + resolvedLocal - 1, Math.max(0, doc.lineCount - 1)),
    );
    const editor = await vscode.window.showTextDocument(doc, {
      viewColumn: vscode.ViewColumn.One,
      preserveFocus: false,
    });
    const pos = new vscode.Position(hostLine0, 0);
    editor.selection = new vscode.Selection(pos, pos);
    editor.revealRange(new vscode.Range(pos, pos), vscode.TextEditorRevealType.InCenter);
  }

  private toVsDiagnostic(mapped: {
    line: number;
    startCol: number;
    endCol: number;
    severity: 'error' | 'warning';
    code: string;
    message: string;
  }): vscode.Diagnostic {
    const range = new vscode.Range(mapped.line, mapped.startCol, mapped.line, mapped.endCol);
    const severity =
      mapped.severity === 'error'
        ? vscode.DiagnosticSeverity.Error
        : vscode.DiagnosticSeverity.Warning;
    const diag = new vscode.Diagnostic(range, mapped.message, severity);
    diag.source = 'SpecDraw';
    diag.code = mapped.code;
    return diag;
  }
}

export function activate(context: vscode.ExtensionContext): void {
  const controller = new SpecDrawController(context);
  context.subscriptions.push(
    controller,
    vscode.commands.registerCommand('specdraw.openPreview', () => controller.openPreview()),
    vscode.commands.registerCommand('specdraw.validateDocument', () => {
      const editor = vscode.window.activeTextEditor;
      if (editor) {
        return controller.validateDocument(editor.document, true);
      }
      return undefined;
    }),
    vscode.commands.registerCommand('specdraw.exportSvg', () => controller.exportActiveSvg()),
    vscode.commands.registerCommand('specdraw.exportPng', () => controller.exportActivePng()),
    vscode.commands.registerCommand('specdraw.convertFormat', () => controller.convertActiveFormat()),
    vscode.commands.registerCommand('specdraw.importSource', () => controller.importActiveSource()),
    vscode.commands.registerCommand('specdraw.diffWithGitHead', () => controller.diffWithGitHead()),
    vscode.commands.registerCommand('specdraw.diffWithFile', () => controller.diffWithFile()),
    vscode.workspace.onDidOpenTextDocument((doc) => controller.scheduleValidation(doc)),
    vscode.workspace.onDidChangeTextDocument((ev) => controller.scheduleValidation(ev.document)),
    vscode.workspace.onDidSaveTextDocument((doc) => controller.scheduleValidation(doc)),
    vscode.workspace.onDidCloseTextDocument((doc) => controller.clearDiagnostics(doc)),
    vscode.window.onDidChangeActiveTextEditor((ed) => controller.onActiveEditorChanged(ed)),
    vscode.window.onDidChangeTextEditorSelection((ev) => controller.onSelectionChanged(ev)),
    vscode.window.onDidChangeActiveColorTheme(() => controller.onColorThemeChanged()),
  );

  for (const doc of vscode.workspace.textDocuments) {
    controller.scheduleValidation(doc);
  }
}

export function deactivate(): void {
  // All disposables are registered on `context.subscriptions`.
}
