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
import { locateEntityLine } from './locator';
import { buildPreviewHtml } from './previewHtml';
import { PreviewThemeMode, SpecDrawWasmEngine, ValidationReport } from './wasmEngine';

interface ActiveDiagramTarget {
  document: vscode.TextDocument;
  source: string;
  /** 0-based line offset in `document` where `source` begins (0 for IR files, bodyStartLine - 1 for Markdown). */
  lineOffset0: number;
  label: string;
  fenceTheme?: string;
}

class SpecDrawController implements vscode.Disposable {
  private readonly diagnostics: vscode.DiagnosticCollection;
  private readonly output: vscode.OutputChannel;
  private readonly context: vscode.ExtensionContext;
  private enginePromise: Promise<SpecDrawWasmEngine> | null = null;
  private panel: vscode.WebviewPanel | null = null;
  private previewThemeChoice: string;
  private lastSourceDoc: vscode.TextDocument | null = null;
  private lastSvg = '';
  private lastSlug = 'diagram';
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
        if (this.panel && this.lastSourceDoc?.uri.toString() === key) {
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
    const active = editor ?? vscode.window.activeTextEditor;
    if (active && this.isSupportedDocument(active.document)) {
      this.lastSourceDoc = active.document;
    }

    if (this.panel) {
      this.panel.reveal(vscode.ViewColumn.Beside, true);
    } else {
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
      });
    }

    if (this.lastSourceDoc) {
      await this.refreshPreview(this.lastSourceDoc, true);
    }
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
    if (this.panel && this.lastSourceDoc && this.previewThemeChoice === 'auto') {
      void this.refreshPreview(this.lastSourceDoc, false);
    }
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
        if (this.lastSourceDoc) {
          await this.refreshPreview(this.lastSourceDoc, true);
        }
        break;
      case 'setTheme':
        if (typeof msg.theme === 'string') {
          this.previewThemeChoice = msg.theme;
          if (this.lastSourceDoc) {
            await this.refreshPreview(this.lastSourceDoc, false);
          }
        }
        break;
      case 'exportSvg':
        await this.exportActiveSvg();
        break;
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
