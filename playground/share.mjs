// Zero-dependency URL hash share encoder/decoder for SpecDraw WASM Playground.
// Uses standard Web APIs (CompressionStream('deflate-raw'), URLSearchParams, TextEncoder/TextDecoder)
// with bounded streaming decompression to guard against zip-bomb URLs.

export const MAX_SHARE_SOURCE_BYTES = 131_072; // 128 KiB UTF-8 limit
export const MAX_SHARE_HASH_CHARS = 32_768; // 32 KiB URL fragment limit

const VALID_THEMES = new Set(['1', '2', '3', '4', '5']);
const VALID_FLOWS = new Set(['auto', 'all', 'marked', 'off']);
const encoder = new TextEncoder();

export function bytesToBase64Url(bytes) {
  const CHUNK = 0x8000;
  let binary = '';
  for (let i = 0; i < bytes.length; i += CHUNK) {
    binary += String.fromCharCode(...bytes.subarray(i, i + CHUNK));
  }
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/g, '');
}

export function base64UrlToBytes(input) {
  if (typeof input !== 'string' || input.length === 0) {
    throw new Error('Empty base64url payload');
  }
  if (!/^[A-Za-z0-9_-]+$/.test(input)) {
    throw new Error('Malformed base64url payload');
  }
  const padLen = (4 - (input.length % 4)) % 4;
  if (padLen === 3) {
    throw new Error('Invalid base64url length');
  }
  const padded = input.replace(/-/g, '+').replace(/_/g, '/') + '='.repeat(padLen);
  const binary = atob(padded);
  const out = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    out[i] = binary.charCodeAt(i);
  }
  return out;
}

async function readStreamBounded(stream, maxBytes) {
  const reader = stream.getReader();
  const chunks = [];
  let total = 0;
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      if (!value) continue;
      total += value.byteLength;
      if (total > maxBytes) {
        await reader.cancel('Share payload exceeds maximum allowed size');
        throw new Error(`Share payload exceeds ${maxBytes} byte limit`);
      }
      chunks.push(value);
    }
  } finally {
    reader.releaseLock();
  }
  const combined = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    combined.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return combined;
}

async function compressDeflateRaw(bytes) {
  const cs = new CompressionStream('deflate-raw');
  const writer = cs.writable.getWriter();
  const writePromise = writer.write(bytes).then(() => writer.close());
  const readPromise = readStreamBounded(cs.readable, MAX_SHARE_SOURCE_BYTES + 4096);
  const [compressed] = await Promise.all([readPromise, writePromise]);
  return compressed;
}

async function decompressDeflateRaw(bytes, maxBytes) {
  const ds = new DecompressionStream('deflate-raw');
  const writer = ds.writable.getWriter();
  // Catch writer rejection if bounded reader aborts early on oversized payloads.
  const writePromise = writer
    .write(bytes)
    .then(() => writer.close())
    .catch(() => {});
  const output = await readStreamBounded(ds.readable, maxBytes);
  await writePromise;
  return output;
}

export function hasShareHash(hash) {
  if (typeof hash !== 'string' || !hash.startsWith('#') || hash.length <= 1) {
    return false;
  }
  const params = new URLSearchParams(hash.slice(1));
  return params.has('z') || params.has('u');
}

export async function encodeShareHash(
  { source, theme = '1', flow = 'auto' },
  { allowCompression = true } = {},
) {
  if (typeof source !== 'string' || source.trim().length === 0) {
    return { ok: false, error: 'Diagram source is empty' };
  }
  const rawBytes = encoder.encode(source);
  if (rawBytes.byteLength > MAX_SHARE_SOURCE_BYTES) {
    return {
      ok: false,
      error: `Diagram exceeds ${Math.round(MAX_SHARE_SOURCE_BYTES / 1024)} KiB share limit`,
    };
  }

  let payloadKey = 'u';
  let payloadValue = bytesToBase64Url(rawBytes);

  if (allowCompression && typeof CompressionStream === 'function') {
    try {
      const compressed = await compressDeflateRaw(rawBytes);
      const encodedCompressed = bytesToBase64Url(compressed);
      if (encodedCompressed.length < payloadValue.length) {
        payloadKey = 'z';
        payloadValue = encodedCompressed;
      }
    } catch {
      // Fall back cleanly to uncompressed UTF-8 base64url.
    }
  }

  const params = new URLSearchParams();
  params.set('v', '1');
  if (VALID_THEMES.has(String(theme)) && String(theme) !== '1') {
    params.set('t', String(theme));
  }
  if (VALID_FLOWS.has(String(flow)) && String(flow) !== 'auto') {
    params.set('f', String(flow));
  }
  params.set(payloadKey, payloadValue);

  const hash = `#${params.toString()}`;
  if (hash.length > MAX_SHARE_HASH_CHARS) {
    return {
      ok: false,
      error: 'Diagram is too large to fit inside a shareable URL',
    };
  }

  return {
    ok: true,
    hash,
    compressed: payloadKey === 'z',
    rawBytes: rawBytes.byteLength,
    encodedChars: hash.length,
  };
}

export async function decodeShareHash(hash) {
  if (typeof hash !== 'string' || !hash.startsWith('#') || hash.length <= 1) {
    return { ok: false, error: 'Missing share fragment' };
  }
  if (hash.length > MAX_SHARE_HASH_CHARS) {
    return { ok: false, error: 'Share link exceeds maximum URL size' };
  }

  const params = new URLSearchParams(hash.slice(1));
  const version = params.get('v') || '1';
  if (version !== '1') {
    return { ok: false, error: `Unsupported share link version '${version}'` };
  }

  const compressedParam = params.get('z');
  const rawParam = params.get('u');
  if (!compressedParam && !rawParam) {
    return { ok: false, error: 'Share link contains no diagram payload' };
  }

  let utf8Bytes;
  try {
    if (compressedParam) {
      if (typeof DecompressionStream !== 'function') {
        return { ok: false, error: 'Browser lacks DecompressionStream support' };
      }
      const compressedBytes = base64UrlToBytes(compressedParam);
      utf8Bytes = await decompressDeflateRaw(compressedBytes, MAX_SHARE_SOURCE_BYTES);
    } else {
      utf8Bytes = base64UrlToBytes(rawParam);
      if (utf8Bytes.byteLength > MAX_SHARE_SOURCE_BYTES) {
        return { ok: false, error: 'Share payload exceeds size limit' };
      }
    }
  } catch (err) {
    return { ok: false, error: err instanceof Error ? err.message : 'Failed decoding share link' };
  }

  let source;
  try {
    source = new TextDecoder('utf-8', { fatal: true }).decode(utf8Bytes);
  } catch {
    return { ok: false, error: 'Share link payload is not valid UTF-8' };
  }

  const themeRaw = params.get('t');
  const flowRaw = params.get('f');
  const theme = VALID_THEMES.has(themeRaw || '') ? themeRaw : null;
  const flow = VALID_FLOWS.has(flowRaw || '') ? flowRaw : null;

  return { ok: true, source, theme, flow };
}
