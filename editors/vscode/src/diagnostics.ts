// Maps SpecDraw ValidationReport diagnostics into editor-ready 0-based ranges and messages.

import { locateEntityLine } from './locator';
import type { SpecDrawDiagnostic, ValidationReport } from './wasmEngine';

export interface MappedDiagnostic {
  /** 0-based start line in the host editor document. */
  line: number;
  /** 0-based start column in the host editor document. */
  startCol: number;
  /** 0-based end column in the host editor document. */
  endCol: number;
  severity: 'error' | 'warning';
  code: string;
  message: string;
}

/**
 * Converts a SpecDraw [`ValidationReport`] into 0-based editor diagnostic entries.
 *
 * When validating an embedded Markdown ```` ```specdraw ```` fence, pass `lineOffset0Based`
 * equal to `fence.bodyStartLine - 1` so squiggles highlight the exact Markdown line.
 */
export function mapReportDiagnostics(
  source: string,
  report: ValidationReport,
  lineOffset0Based = 0,
  hostLines?: string[],
): MappedDiagnostic[] {
  const sourceLines = source.split(/\r?\n/);
  const effectiveLines = hostLines ?? sourceLines;
  const out: MappedDiagnostic[] = [];

  for (const diag of report.diagnostics) {
    out.push(mapSingleDiagnostic(diag, source, sourceLines, effectiveLines, lineOffset0Based));
  }
  return out;
}

function mapSingleDiagnostic(
  diag: SpecDrawDiagnostic,
  source: string,
  sourceLines: string[],
  hostLines: string[],
  lineOffset0Based: number,
): MappedDiagnostic {
  let localLine1Based =
    typeof diag.line === 'number' && diag.line > 0 ? diag.line : null;
  if (localLine1Based === null && diag.target_id) {
    localLine1Based = locateEntityLine(source, diag.target_id);
  }
  const clampedLocal =
    localLine1Based !== null
      ? Math.max(1, Math.min(localLine1Based, Math.max(1, sourceLines.length)))
      : 1;
  const hostLine0 = Math.max(
    0,
    Math.min(lineOffset0Based + clampedLocal - 1, Math.max(0, hostLines.length - 1)),
  );
  const lineText = hostLines[hostLine0] ?? '';

  const startCol =
    typeof diag.column === 'number' && diag.column > 0
      ? Math.min(diag.column - 1, Math.max(0, lineText.length))
      : Math.max(0, lineText.search(/\S|$/));
  const endCol = Math.max(startCol + 1, lineText.trimEnd().length);

  const pathPrefix = diag.field_path ? `[${diag.field_path}] ` : '';
  const suggestionSuffix = diag.suggestion ? `\nFix: ${diag.suggestion}` : '';

  return {
    line: hostLine0,
    startCol,
    endCol,
    severity: diag.severity,
    code: diag.code,
    message: `${pathPrefix}${diag.message}${suggestionSuffix}`,
  };
}

/**
 * Checks whether a filename is a standalone SpecDraw IR file.
 */
export function isSpecdrawIrFilename(fileName: string): boolean {
  return /\.(specdraw\.ya?ml|specdraw\.json|specdraw)$/i.test(fileName);
}

/**
 * Checks whether a filename is a Markdown document that may host ```` ```specdraw ```` blocks.
 */
export function isMarkdownFilename(fileName: string): boolean {
  return /\.(md|mdx|markdown)$/i.test(fileName);
}
