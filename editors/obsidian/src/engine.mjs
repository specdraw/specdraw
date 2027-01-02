// Zero-dependency Pure-Rust WASM engine wrapper for Obsidian (`isDesktopOnly: false`).
// Instantiates `specdraw_core.wasm` strictly from binary buffers (no Node.js `fs` calls)
// so the exact same code runs on Obsidian Desktop, Mobile, and Node.js tests.

export const BUNDLED_FONT_SPECS = Object.freeze([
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
]);

export function themeModeCode(mode) {
  switch (mode) {
    case 'editorial-light':
    case 'light':
      return 1;
    case 'editorial-dark':
    case 'dark':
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

/**
 * Resolves the concrete SpecDraw theme preset from plugin preference and Obsidian's
 * active color scheme (`isDark`).
 */
export function resolveEffectiveTheme(preferredTheme, isDark) {
  if (!preferredTheme || preferredTheme === 'auto') {
    return isDark ? 'editorial-dark' : 'editorial-light';
  }
  return preferredTheme;
}

export class SpecDrawObsidianEngine {
  constructor(exportsObj, loadedFontCount) {
    this.exports = exportsObj;
    this.loadedFontCount = loadedFontCount;
    this.encoder = new TextEncoder();
    this.decoder = new TextDecoder('utf-8');
  }

  /**
   * Instantiates `specdraw_core.wasm` from binary bytes and loads optional font byte buffers.
   * @param {ArrayBuffer | Uint8Array} wasmBytes
   * @param {Array<{ bytes: ArrayBuffer | Uint8Array }>} [fontEntries]
   */
  static async loadFromBytes(wasmBytes, fontEntries = []) {
    const view = wasmBytes instanceof Uint8Array ? wasmBytes : new Uint8Array(wasmBytes);
    const instantiated = await WebAssembly.instantiate(view, {});
    const raw = instantiated.instance.exports;

    let loadedFonts = 0;
    for (const entry of fontEntries) {
      if (!entry || !entry.bytes) continue;
      const bytes = entry.bytes instanceof Uint8Array ? entry.bytes : new Uint8Array(entry.bytes);
      if (bytes.byteLength === 0) continue;
      const ptr = raw.wasm_alloc(bytes.byteLength);
      try {
        new Uint8Array(raw.memory.buffer, ptr, bytes.byteLength).set(bytes);
        loadedFonts = raw.wasm_load_font(ptr, bytes.byteLength);
      } finally {
        raw.wasm_dealloc(ptr, bytes.byteLength);
      }
    }
    raw.wasm_init_engine();
    return new SpecDrawObsidianEngine(raw, loadedFonts);
  }

  hasPptxExport() {
    return typeof this.exports.wasm_export_pptx === 'function';
  }

  validate(source) {
    const bytes = this.encoder.encode(source);
    const ptr = this._writeBytes(bytes);
    try {
      this.exports.wasm_validate(ptr, bytes.byteLength);
      return this._readResultJson();
    } finally {
      this.exports.wasm_dealloc(ptr, bytes.byteLength);
    }
  }

  render(source, theme = 'doc') {
    const bytes = this.encoder.encode(source);
    const ptr = this._writeBytes(bytes);
    try {
      this.exports.wasm_render(ptr, bytes.byteLength, themeModeCode(theme));
      return this._readResultJson();
    } finally {
      this.exports.wasm_dealloc(ptr, bytes.byteLength);
    }
  }

  /**
   * Renders `source` to a native editable DrawingML `.pptx` byte array (`Uint8Array`).
   * Returns `{ ok: true, bytes }` or `{ ok: false, error }`.
   */
  exportPptx(source, theme = 'doc') {
    if (!this.hasPptxExport()) {
      return {
        ok: false,
        error: 'Loaded specdraw_core.wasm was built without the export-pptx feature.',
      };
    }
    const bytes = this.encoder.encode(source);
    const ptr = this._writeBytes(bytes);
    try {
      const status = this.exports.wasm_export_pptx(ptr, bytes.byteLength, themeModeCode(theme));
      const payload = this._readResultBytes();
      if (status === 1) {
        return { ok: true, bytes: payload };
      }
      return { ok: false, error: this.decoder.decode(payload) || 'PPTX export failed' };
    } finally {
      this.exports.wasm_dealloc(ptr, bytes.byteLength);
    }
  }

  _writeBytes(bytes) {
    const ptr = this.exports.wasm_alloc(bytes.byteLength);
    if (bytes.byteLength > 0) {
      new Uint8Array(this.exports.memory.buffer, ptr, bytes.byteLength).set(bytes);
    }
    return ptr;
  }

  _readResultBytes() {
    const ptr = this.exports.wasm_result_ptr();
    const len = this.exports.wasm_result_len();
    if (!ptr || len === 0) return new Uint8Array(0);
    return new Uint8Array(this.exports.memory.buffer.slice(ptr, ptr + len));
  }

  _readResultJson() {
    const rawBytes = this._readResultBytes();
    if (rawBytes.byteLength === 0) {
      throw new Error('Empty JSON response from specdraw_core.wasm');
    }
    return JSON.parse(this.decoder.decode(rawBytes));
  }
}
