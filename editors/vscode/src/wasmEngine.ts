// Zero-dependency Pure-Rust WASM bridge for VS Code / Cursor Extension Host.
// Loads `specdraw_core.wasm` + bundled SIL OFL fonts directly via WebAssembly APIs
// with zero external CLI daemon or browser runtime dependencies.

import * as fs from 'node:fs';
import * as path from 'node:path';

export interface SpecDrawDiagnostic {
  code: string;
  severity: 'error' | 'warning';
  target_id?: string;
  line?: number;
  column?: number;
  field_path?: string;
  message: string;
  suggestion: string;
}

export interface ValidationMetrics {
  node_count: number;
  edge_count: number;
  canvas_width?: number;
  canvas_height?: number;
  aspect_ratio?: number;
  crossings?: number;
}

export interface ValidationSummary {
  kind: string;
  title: string;
  groups?: Array<{ id: string; label: string; node_ids?: string[] }>;
  node_ids?: string[];
  disconnected_node_ids?: string[];
  main_path?: string[];
}

export interface ValidationReport {
  ok: boolean;
  error_count: number;
  warning_count: number;
  metrics: ValidationMetrics;
  diagnostics: SpecDrawDiagnostic[];
  summary?: ValidationSummary;
}

export interface WasmRenderResult {
  ok: boolean;
  width: number;
  height: number;
  svg: string;
  report: ValidationReport;
}

export interface WasmFormatResult {
  ok: boolean;
  format: 'yaml' | 'json';
  output: string;
  error?: string | null;
}

export interface WasmImportWarning {
  line: number;
  code: string;
  message: string;
}

export type WasmImportFormat =
  | 'auto'
  | 'mermaid'
  | 'sql'
  | 'cargo'
  | 'openapi'
  | 'compose'
  | 'prisma';

export type WasmImportTargetKind = 'auto' | 'arch' | 'c4' | 'sequence';

export interface WasmImportSourceOptions {
  format?: WasmImportFormat;
  enhance?: boolean;
  targetKind?: WasmImportTargetKind;
}

export interface WasmUnifiedImportResult {
  ok: boolean;
  source_format?: string | null;
  source_kind?: string | null;
  yaml: string;
  warnings: WasmImportWarning[];
  error?: string | null;
}

interface RawWasmExports {
  memory: WebAssembly.Memory;
  wasm_alloc(len: number): number;
  wasm_dealloc(ptr: number, len: number): void;
  wasm_load_font(ptr: number, len: number): number;
  wasm_init_engine(): number;
  wasm_validate(ptr: number, len: number): number;
  wasm_render(ptr: number, len: number, themeMode: number): number;
  wasm_convert_format(ptr: number, len: number, toJson: number): number;
  wasm_import_source(ptr: number, len: number, formatCode: number, flags: number): number;
  wasm_result_ptr(): number;
  wasm_result_len(): number;
}

export type PreviewThemeMode =
  | 'doc'
  | 'editorial-light'
  | 'editorial-dark'
  | 'blueprint'
  | 'academic'
  | 'sketch';

export function themeModeCode(mode: PreviewThemeMode): number {
  switch (mode) {
    case 'editorial-light':
      return 1;
    case 'editorial-dark':
      return 2;
    case 'blueprint':
      return 3;
    case 'academic':
      return 4;
    case 'sketch':
      return 5;
    case 'doc':
    default:
      return 0;
  }
}

const IMPORT_FORMAT_CODE: Record<WasmImportFormat, number> = {
  auto: 0,
  mermaid: 1,
  sql: 2,
  cargo: 3,
  openapi: 4,
  compose: 5,
  prisma: 6,
};

const WASM_IMPORT_FLAG_ENHANCE = 1 << 0;
const WASM_IMPORT_FLAG_AS_ARCH = 1 << 1;
const WASM_IMPORT_FLAG_AS_C4 = 1 << 2;
const WASM_IMPORT_FLAG_AS_SEQUENCE = 1 << 3;

interface BundledFontSpec {
  file: string;
  family: string;
  weight: number;
  format: 'truetype' | 'opentype';
  mime: 'font/ttf' | 'font/otf';
}

const BUNDLED_FONT_SPECS: readonly BundledFontSpec[] = [
  { file: 'Inter-Regular.ttf', family: 'Inter', weight: 400, format: 'truetype', mime: 'font/ttf' },
  { file: 'Inter-Bold.ttf', family: 'Inter', weight: 700, format: 'truetype', mime: 'font/ttf' },
  {
    file: 'JetBrainsMono-Regular.ttf',
    family: 'JetBrains Mono',
    weight: 400,
    format: 'truetype',
    mime: 'font/ttf',
  },
  {
    file: 'NotoSansSC-Regular.otf',
    family: 'Noto Sans SC',
    weight: 400,
    format: 'opentype',
    mime: 'font/otf',
  },
  {
    file: 'NotoSansSC-Bold.otf',
    family: 'Noto Sans SC',
    weight: 700,
    format: 'opentype',
    mime: 'font/otf',
  },
];

/**
 * Builds self-contained `@font-face` CSS rules from the extension's bundled SIL OFL 1.1
 * font files so SVG rasterization onto `<canvas>` matches `specdraw-core` measurements.
 */
export async function buildEmbeddedFontStyleCss(fontsDir: string): Promise<string> {
  const rules: string[] = [];
  for (const spec of BUNDLED_FONT_SPECS) {
    const filePath = path.join(fontsDir, spec.file);
    if (!fs.existsSync(filePath)) continue;
    const raw = await fs.promises.readFile(filePath);
    const b64 = raw.toString('base64');
    rules.push(
      `@font-face{font-family:'${spec.family}';font-weight:${spec.weight};src:url('data:${spec.mime};base64,${b64}') format('${spec.format}');}`,
    );
  }
  return rules.join('\n');
}

/**
 * Injects `@font-face` rules into the root `<svg>` element for self-contained rasterization.
 */
export function embedFontsInSvg(svgMarkup: string, fontCss: string): string {
  if (!fontCss) return svgMarkup;
  const openEnd = svgMarkup.indexOf('>');
  if (openEnd < 0) return svgMarkup;
  return `${svgMarkup.slice(0, openEnd + 1)}<style>${fontCss}</style>${svgMarkup.slice(openEnd + 1)}`;
}

export class SpecDrawWasmEngine {
  private readonly exports: RawWasmExports;
  private readonly encoder = new TextEncoder();
  private readonly decoder = new TextDecoder('utf-8');
  public readonly loadedFontCount: number;

  private constructor(exports: RawWasmExports, loadedFontCount: number) {
    this.exports = exports;
    this.loadedFontCount = loadedFontCount;
  }

  /**
   * Instantiates `specdraw_core.wasm` and loads all `.ttf`/`.otf` fonts from `fontsDir`.
   */
  public static async loadFromMedia(
    wasmPath: string,
    fontsDir: string,
  ): Promise<SpecDrawWasmEngine> {
    const wasmBytes = await fs.promises.readFile(wasmPath);
    const instantiated = await WebAssembly.instantiate(wasmBytes, {});
    const raw = instantiated.instance.exports as unknown as RawWasmExports;

    let loadedFonts = 0;
    if (fs.existsSync(fontsDir)) {
      const entries = (await fs.promises.readdir(fontsDir))
        .filter((f) => /\.(ttf|otf)$/i.test(f))
        .sort();
      for (const file of entries) {
        const fontBytes = await fs.promises.readFile(path.join(fontsDir, file));
        const ptr = raw.wasm_alloc(fontBytes.length);
        new Uint8Array(raw.memory.buffer, ptr, fontBytes.length).set(fontBytes);
        loadedFonts = raw.wasm_load_font(ptr, fontBytes.length);
        raw.wasm_dealloc(ptr, fontBytes.length);
      }
    }
    raw.wasm_init_engine();
    return new SpecDrawWasmEngine(raw, loadedFonts);
  }

  /**
   * Fast lint-only validation (`RenderTarget::LintOnly` — skips SVG serialization).
   */
  public validate(source: string): ValidationReport {
    const bytes = this.encoder.encode(source);
    const ptr = this.writeBytes(bytes);
    try {
      this.exports.wasm_validate(ptr, bytes.length);
      return this.readResultJson<ValidationReport>();
    } finally {
      this.exports.wasm_dealloc(ptr, bytes.length);
    }
  }

  /**
   * Full layout, A* routing, linting, and pure-SVG rendering.
   */
  public render(source: string, theme: PreviewThemeMode = 'doc'): WasmRenderResult {
    const bytes = this.encoder.encode(source);
    const ptr = this.writeBytes(bytes);
    try {
      this.exports.wasm_render(ptr, bytes.length, themeModeCode(theme));
      return this.readResultJson<WasmRenderResult>();
    } finally {
      this.exports.wasm_dealloc(ptr, bytes.length);
    }
  }

  /**
   * Losslessly converts IR between canonical YAML (`toJson = false`) and pretty JSON (`toJson = true`).
   */
  public convertFormat(source: string, toJson: boolean): WasmFormatResult {
    const bytes = this.encoder.encode(source);
    const ptr = this.writeBytes(bytes);
    try {
      this.exports.wasm_convert_format(ptr, bytes.length, toJson ? 1 : 0);
      return this.readResultJson<WasmFormatResult>();
    } finally {
      this.exports.wasm_dealloc(ptr, bytes.length);
    }
  }

  /**
   * Deterministically imports Mermaid, SQL DDL, Prisma, Docker Compose, Cargo, or OpenAPI
   * source into canonical `.specdraw.yaml` IR.
   */
  public importSource(
    source: string,
    opts: WasmImportSourceOptions = {},
  ): WasmUnifiedImportResult {
    const formatCode = IMPORT_FORMAT_CODE[opts.format ?? 'auto'] ?? 0;
    let flags = 0;
    if (opts.enhance) flags |= WASM_IMPORT_FLAG_ENHANCE;
    if (opts.targetKind === 'arch') flags |= WASM_IMPORT_FLAG_AS_ARCH;
    else if (opts.targetKind === 'c4') flags |= WASM_IMPORT_FLAG_AS_C4;
    else if (opts.targetKind === 'sequence') flags |= WASM_IMPORT_FLAG_AS_SEQUENCE;

    const bytes = this.encoder.encode(source);
    const ptr = this.writeBytes(bytes);
    try {
      this.exports.wasm_import_source(ptr, bytes.length, formatCode, flags);
      return this.readResultJson<WasmUnifiedImportResult>();
    } finally {
      this.exports.wasm_dealloc(ptr, bytes.length);
    }
  }

  private writeBytes(bytes: Uint8Array): number {
    const ptr = this.exports.wasm_alloc(bytes.length);
    if (bytes.length > 0) {
      new Uint8Array(this.exports.memory.buffer, ptr, bytes.length).set(bytes);
    }
    return ptr;
  }

  private readResultJson<T>(): T {
    const outPtr = this.exports.wasm_result_ptr();
    const outLen = this.exports.wasm_result_len();
    const view = new Uint8Array(this.exports.memory.buffer, outPtr, outLen);
    return JSON.parse(this.decoder.decode(view)) as T;
  }
}
