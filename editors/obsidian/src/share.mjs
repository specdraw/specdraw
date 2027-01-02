// Zero-dependency URL hash share encoder compatible with `playground/share.mjs` (`v=1`).
// Produces direct `https://specdraw.dev/playground/#v=1&t=<mode>&z=<deflate-raw-b64url>` links.

import { themeModeCode } from './engine.mjs';

export const DEFAULT_PLAYGROUND_URL = 'https://specdraw.dev/playground/';
export const MAX_SHARE_SOURCE_BYTES = 131_072;
export const MAX_SHARE_HASH_CHARS = 32_768;

const encoder = new TextEncoder();

export function bytesToBase64Url(bytes) {
  const CHUNK = 0x8000;
  let binary = '';
  for (let i = 0; i < bytes.length; i += CHUNK) {
    binary += String.fromCharCode(...bytes.subarray(i, i + CHUNK));
  }
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/g, '');
}

async function compressDeflateRaw(bytes) {
  const cs = new CompressionStream('deflate-raw');
  const writer = cs.writable.getWriter();
  const writePromise = writer.write(bytes).then(() => writer.close());
  const reader = cs.readable.getReader();
  const chunks = [];
  let total = 0;
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      if (!value) continue;
      total += value.byteLength;
      chunks.push(value);
    }
  } finally {
    reader.releaseLock();
  }
  await writePromise;
  const combined = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    combined.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return combined;
}

/**
 * Encodes a SpecDraw source + active theme into a shareable Playground URL.
 * Returns `{ ok: true, url, hash, compressed }` or `{ ok: false, error }`.
 */
export async function buildPlaygroundUrl(
  source,
  theme = 'editorial-light',
  baseUrl = DEFAULT_PLAYGROUND_URL,
) {
  if (typeof source !== 'string' || source.trim().length === 0) {
    return { ok: false, error: 'Diagram source is empty.' };
  }
  const rawBytes = encoder.encode(source);
  if (rawBytes.byteLength > MAX_SHARE_SOURCE_BYTES) {
    return { ok: false, error: 'Diagram exceeds 128 KiB Playground share limit.' };
  }

  let key = 'u';
  let value = bytesToBase64Url(rawBytes);
  if (typeof CompressionStream === 'function') {
    try {
      const compressed = await compressDeflateRaw(rawBytes);
      const encoded = bytesToBase64Url(compressed);
      if (encoded.length < value.length) {
        key = 'z';
        value = encoded;
      }
    } catch {
      // Fall back cleanly to uncompressed UTF-8 base64url.
    }
  }

  const params = new URLSearchParams();
  params.set('v', '1');
  const code = themeModeCode(theme);
  if (code >= 2 && code <= 5) {
    params.set('t', String(code));
  }
  params.set(key, value);

  const hash = `#${params.toString()}`;
  if (hash.length > MAX_SHARE_HASH_CHARS) {
    return { ok: false, error: 'Diagram is too large to fit in a shareable Playground URL.' };
  }

  const normalizedBase = baseUrl.endsWith('/') ? baseUrl : `${baseUrl}/`;
  return {
    ok: true,
    url: `${normalizedBase}${hash}`,
    hash,
    compressed: key === 'z',
  };
}
