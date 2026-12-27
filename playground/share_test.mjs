import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import {
  MAX_SHARE_HASH_CHARS,
  MAX_SHARE_SOURCE_BYTES,
  bytesToBase64Url,
  decodeShareHash,
  encodeShareHash,
  hasShareHash,
} from './share.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(__dirname, '../fixtures');

// 1. Round-trip all 9 real golden fixtures (including Chinese UTF-8 & theme/flow metadata).
const fixtureFiles = fs
  .readdirSync(fixturesDir)
  .filter((f) => f.endsWith('.specdraw.yaml'))
  .sort();
assert.equal(fixtureFiles.length, 9, `expected 9 golden fixtures, got ${fixtureFiles.length}`);

for (const [idx, file] of fixtureFiles.entries()) {
  const source = fs.readFileSync(path.join(fixturesDir, file), 'utf8');
  const theme = String((idx % 5) + 1);
  const flows = ['auto', 'all', 'marked', 'off'];
  const flow = flows[idx % flows.length];

  const encoded = await encodeShareHash({ source, theme, flow });
  assert.equal(encoded.ok, true, `encode failed for ${file}: ${encoded.error}`);
  assert.equal(encoded.compressed, true, `expected deflate-raw compression for ${file}`);
  assert.equal(hasShareHash(encoded.hash), true);
  assert.ok(
    encoded.encodedChars < source.length,
    `expected compressed hash (${encoded.encodedChars}) to be shorter than raw source (${source.length}) for ${file}`,
  );

  const decoded = await decodeShareHash(encoded.hash);
  assert.equal(decoded.ok, true, `decode failed for ${file}: ${decoded.error}`);
  assert.equal(decoded.source, source, `round-trip mismatch for ${file}`);
  assert.equal(decoded.theme, theme === '1' ? null : theme);
  assert.equal(decoded.flow, flow === 'auto' ? null : flow);
}

// 2. Fallback uncompressed `u=` path when CompressionStream is disabled.
const cjkSnippet = 'version: "0.1"\nmeta:\n  title: "中文分享链接校验 🚀"\n';
const fallbackEncoded = await encodeShareHash(
  { source: cjkSnippet, theme: '2', flow: 'off' },
  { allowCompression: false },
);
assert.equal(fallbackEncoded.ok, true);
assert.equal(fallbackEncoded.compressed, false);
assert.ok(fallbackEncoded.hash.includes('u='));
const fallbackDecoded = await decodeShareHash(fallbackEncoded.hash);
assert.deepEqual(fallbackDecoded, {
  ok: true,
  source: cjkSnippet,
  theme: '2',
  flow: 'off',
});

// 3. Reverse security & boundary tests.
assert.equal(hasShareHash(''), false);
assert.equal(hasShareHash('#section-1'), false);

const emptyRes = await encodeShareHash({ source: '   ' });
assert.equal(emptyRes.ok, false);

const tooLargeSource = 'a'.repeat(MAX_SHARE_SOURCE_BYTES + 1);
const largeEnc = await encodeShareHash({ source: tooLargeSource });
assert.equal(largeEnc.ok, false);

const tooLongHash = `#v=1&u=${'A'.repeat(MAX_SHARE_HASH_CHARS)}`;
const largeDec = await decodeShareHash(tooLongHash);
assert.equal(largeDec.ok, false);

// Synthetic deflate zip-bomb: 256 KiB of repeated zeroes compresses to ~260 bytes,
// well under MAX_SHARE_HASH_CHARS, and MUST be rejected by the bounded stream reader.
{
  const bombPlain = new Uint8Array(MAX_SHARE_SOURCE_BYTES * 2);
  bombPlain.fill(0x61); // 'a'
  const cs = new CompressionStream('deflate-raw');
  const writer = cs.writable.getWriter();
  const wp = writer.write(bombPlain).then(() => writer.close());
  const reader = cs.readable.getReader();
  const parts = [];
  let len = 0;
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    parts.push(value);
    len += value.byteLength;
  }
  await wp;
  const compressedBomb = new Uint8Array(len);
  let off = 0;
  for (const p of parts) {
    compressedBomb.set(p, off);
    off += p.byteLength;
  }
  const bombHash = `#v=1&z=${bytesToBase64Url(compressedBomb)}`;
  assert.ok(bombHash.length < 1024, 'expected bomb hash to be tiny');
  const bombRes = await decodeShareHash(bombHash);
  assert.equal(bombRes.ok, false, 'zip-bomb hash MUST be rejected');
}

// Malformed base64url, truncated deflate, invalid UTF-8, unsupported version.
for (const badHash of [
  '#v=1&z=!!!not-base64!!!',
  '#v=1&z=AAAA',
  `#v=1&u=${bytesToBase64Url(new Uint8Array([0xff, 0xfe, 0xfd]))}`,
  '#v=99&u=YWJj',
  '#v=1&t=2',
]) {
  const res = await decodeShareHash(badHash);
  assert.equal(res.ok, false, `expected invalid hash to fail: ${badHash}`);
}

// Unknown theme/flow values are safely ignored (null) without rejecting a valid diagram.
{
  const validPayload = bytesToBase64Url(new TextEncoder().encode(cjkSnippet));
  const res = await decodeShareHash(`#v=1&t=99&f=bogus&u=${validPayload}`);
  assert.equal(res.ok, true);
  assert.equal(res.source, cjkSnippet);
  assert.equal(res.theme, null);
  assert.equal(res.flow, null);
}

console.log(
  `PASS: playground/share.mjs verified (${fixtureFiles.length}/9 golden fixtures compressed round-trip, CJK fallback, zip-bomb & malformed-hash guards).`,
);
