// Safe DOM SVG sanitization (zero raw HTML string injection), font-face embedding for 2x PNG export,
// and vault-safe PPTX filename derivation.

const FORBIDDEN_SVG_TAGS = new Set([
  'script',
  'foreignobject',
  'iframe',
  'object',
  'embed',
  'audio',
  'video',
]);

/**
 * Strips any unsafe tags (`<script>`, `<foreignObject>`, etc.) or event-handler /
 * `javascript:` attributes from an SVG DOM subtree (defense in depth).
 */
export function sanitizeSvgTree(root) {
  const toRemove = [];
  const walk = (node) => {
    if (!node || node.nodeType !== 1) return;
    const tag = (node.localName || node.tagName || '').toLowerCase();
    if (FORBIDDEN_SVG_TAGS.has(tag)) {
      toRemove.push(node);
      return;
    }
    if (node.attributes) {
      const attrs = Array.from(node.attributes);
      for (const attr of attrs) {
        const name = attr.name.toLowerCase();
        const val = (attr.value || '').trim().toLowerCase();
        if (name.startsWith('on') || val.startsWith('javascript:')) {
          node.removeAttribute(attr.name);
        }
      }
    }
    for (const child of Array.from(node.childNodes || [])) {
      walk(child);
    }
  };
  walk(root);
  for (const bad of toRemove) {
    if (bad.parentNode) bad.parentNode.removeChild(bad);
  }
  return root;
}

/**
 * Parses pure SVG markup safely via `DOMParser` (never raw HTML string injection), sanitizes the
 * resulting tree, and imports it into `targetDocument`.
 */
export function parseSafeSvgElement(svgMarkup, targetDocument = document) {
  const parser = new DOMParser();
  const parsed = parser.parseFromString(svgMarkup, 'image/svg+xml');
  const root = parsed.documentElement;
  if (!root || (root.localName || root.tagName || '').toLowerCase() !== 'svg') {
    throw new Error('SpecDraw WASM returned invalid SVG markup.');
  }
  sanitizeSvgTree(root);
  return targetDocument.importNode(root, true);
}

export function bytesToBase64(bytes) {
  const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  const CHUNK = 0x8000;
  let binary = '';
  for (let i = 0; i < view.length; i += CHUNK) {
    binary += String.fromCharCode(...view.subarray(i, i + CHUNK));
  }
  return btoa(binary);
}

/**
 * Builds self-contained `@font-face` CSS rules from loaded SIL OFL 1.1 font entries so
 * `<canvas>` 2x PNG rasterization matches `specdraw-core` measurements.
 */
export function buildFontFaceCss(fontEntries) {
  const rules = [];
  for (const entry of fontEntries) {
    if (!entry || !entry.bytes || entry.bytes.byteLength === 0) continue;
    const b64 = bytesToBase64(entry.bytes);
    rules.push(
      `@font-face{font-family:'${entry.family}';font-weight:${entry.weight};src:url('data:${entry.mime};base64,${b64}') format('${entry.format}');}`,
    );
  }
  return rules.join('\n');
}

export function embedFontsInSvg(svgMarkup, fontCss) {
  if (!fontCss) return svgMarkup;
  const openEnd = svgMarkup.indexOf('>');
  if (openEnd < 0) return svgMarkup;
  return `${svgMarkup.slice(0, openEnd + 1)}<style>${fontCss}</style>${svgMarkup.slice(openEnd + 1)}`;
}

/**
 * Rasterizes a SpecDraw pure SVG into a 2x Retina PNG `Blob` via an offscreen `<canvas>`.
 */
export async function renderSvgToPngBlob(svgMarkup, width, height, fontCss = '', scale = 2) {
  const enrichedSvg = embedFontsInSvg(svgMarkup, fontCss);
  const svgBlob = new Blob([enrichedSvg], { type: 'image/svg+xml;charset=utf-8' });
  const objectUrl = URL.createObjectURL(svgBlob);
  try {
    const img = await new Promise((resolve, reject) => {
      const image = new Image();
      image.decoding = 'async';
      image.onload = () => resolve(image);
      image.onerror = () => reject(new Error('Failed decoding SVG for PNG rasterization.'));
      image.src = objectUrl;
    });
    const outW = Math.max(1, Math.round((width || img.naturalWidth || 800) * scale));
    const outH = Math.max(1, Math.round((height || img.naturalHeight || 450) * scale));
    const canvas = document.createElement('canvas');
    canvas.width = outW;
    canvas.height = outH;
    const ctx = canvas.getContext('2d');
    if (!ctx) {
      throw new Error('2D canvas context unavailable.');
    }
    ctx.scale(scale, scale);
    ctx.drawImage(img, 0, 0, outW / scale, outH / scale);
    const pngBlob = await new Promise((resolve, reject) => {
      canvas.toBlob((blob) => {
        if (blob) resolve(blob);
        else reject(new Error('Canvas failed to encode PNG blob.'));
      }, 'image/png');
    });
    return pngBlob;
  } finally {
    URL.revokeObjectURL(objectUrl);
  }
}

/**
 * Derives a safe vault-relative `.pptx` filename from diagram metadata or active note path.
 */
export function derivePptxFilename(title, sourcePath = '') {
  const rawSlug = (title || 'specdraw-diagram')
    .toLowerCase()
    .replace(/[^a-z0-9\u4e00-\u9fff]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 64);
  const baseName = `${rawSlug || 'specdraw-diagram'}.pptx`;
  const slashIdx = sourcePath.lastIndexOf('/');
  if (slashIdx <= 0) return baseName;
  return `${sourcePath.slice(0, slashIdx)}/${baseName}`;
}
