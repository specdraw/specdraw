// Zero-dependency entity-to-line locator for YAML & JSON SpecDraw IR documents.
// Powers click-node-in-preview -> jump-to-source-line inside VS Code & Cursor.

function lineIndent(line: string): number {
  let i = 0;
  while (i < line.length && (line[i] === ' ' || line[i] === '\t')) i += 1;
  return i;
}

function unquote(raw: string): string {
  const trimmed = raw.trim();
  if (
    trimmed.length >= 2 &&
    ((trimmed.startsWith('"') && trimmed.endsWith('"')) ||
      (trimmed.startsWith("'") && trimmed.endsWith("'")))
  ) {
    return trimmed.slice(1, -1);
  }
  return trimmed;
}

function parseYamlKv(trimmed: string): [string, string] | null {
  const body = trimmed.startsWith('- ') ? trimmed.slice(2).trimStart() : trimmed;
  if (!body || body.startsWith('#') || body.startsWith('{') || body.startsWith('[')) return null;
  const colon = body.indexOf(':');
  if (colon <= 0) return null;
  const after = body.slice(colon + 1);
  if (after.length > 0 && after[0] !== ' ' && after[0] !== '\t') return null;
  const key = unquote(body.slice(0, colon));
  const valPart = after.split(/\s+#/)[0] ?? '';
  return [key, unquote(valPart)];
}

function extractFlowField(line: string, field: string): string | null {
  const lb = line.indexOf('{');
  const rb = line.lastIndexOf('}');
  if (lb < 0 || rb <= lb) return null;
  const inner = line.slice(lb + 1, rb);
  for (const part of inner.split(',')) {
    const kv = parseYamlKv(part.trim());
    if (kv && kv[0] === field) return kv[1];
  }
  return null;
}

function extractJsonStringField(line: string, key: string): string | null {
  const needle = `"${key}"`;
  const idx = line.indexOf(needle);
  if (idx < 0) return null;
  const after = line.slice(idx + needle.length).trimStart();
  if (!after.startsWith(':')) return null;
  const val = after.slice(1).trimStart();
  const match = /^"((?:\\.|[^"\\])*)"/.exec(val);
  return match ? match[1] : null;
}

/**
 * Locates the 1-based line number defining `entityId` inside `source` (YAML or JSON),
 * preferring definitions outside `overrides`.
 */
export function locateEntityLine(source: string, entityId: string): number | null {
  const id = entityId.trim();
  if (!id || !source.trim()) return null;

  const isJson = source.trimStart().startsWith('{');
  const lines = source.split(/\r?\n/);

  if (isJson) {
    let depth = 0;
    let inOverrides = false;
    let overridesDepth = 0;
    let fallback: number | null = null;
    for (let i = 0; i < lines.length; i += 1) {
      const trimmed = lines[i].trim();
      if (depth === 1 && trimmed.startsWith('"overrides"')) {
        inOverrides = true;
        overridesDepth = depth;
      }
      if (extractJsonStringField(trimmed, 'id') === id) {
        if (!inOverrides) return i + 1;
        if (fallback === null) fallback = i + 1;
      }
      for (const ch of lines[i]) {
        if (ch === '{') depth += 1;
        else if (ch === '}') {
          depth -= 1;
          if (inOverrides && depth <= overridesDepth) inOverrides = false;
        }
      }
    }
    return fallback;
  }

  let section = '';
  let fallback: number | null = null;
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith('#')) continue;
    if (lineIndent(line) === 0) {
      const kv = parseYamlKv(trimmed);
      if (kv) section = kv[0];
    }
    const kv = parseYamlKv(trimmed);
    const idVal = kv && kv[0] === 'id' ? kv[1] : extractFlowField(trimmed, 'id');
    if (idVal === id) {
      if (section !== 'overrides') return i + 1;
      if (fallback === null) fallback = i + 1;
    }
  }

  // Fallback for synthetic `from->to` edge keys.
  const arrow = id.indexOf('->');
  if (arrow > 0) {
    const fromId = id.slice(0, arrow);
    const toPart = id.slice(arrow + 2);
    const hashIdx = toPart.lastIndexOf('#');
    const toId = hashIdx > 0 ? toPart.slice(0, hashIdx) : toPart;
    const wantOcc = hashIdx > 0 ? Number.parseInt(toPart.slice(hashIdx + 1), 10) || 0 : 0;
    let seen = 0;
    for (let i = 0; i < lines.length; i += 1) {
      const trimmed = lines[i].trim();
      if (extractFlowField(trimmed, 'from') === fromId && extractFlowField(trimmed, 'to') === toId) {
        if (seen === wantOcc) return i + 1;
        seen += 1;
      }
    }
  }

  return fallback;
}
