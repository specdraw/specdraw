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

interface RawWasmExports {
  memory: WebAssembly.Memory;
  wasm_alloc(len: number): number;
  wasm_dealloc(ptr: number, len: number): void;
  wasm_load_font(ptr: number, len: number): number;
  wasm_init_engine(): number;
  wasm_validate(ptr: number, len: number): number;
  wasm_render(ptr: number, len: number, themeMode: number): number;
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
