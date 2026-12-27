// Zero-dependency YAML, JSON & Mermaid syntax highlighter, source locator,
// slug extractor, and keyboard indentation helpers for SpecDraw WASM Playground.
//
// Produces character-for-character aligned HTML inside `<pre><code>` layered
// beneath a transparent `<textarea>` (matching Studio's `highlight.rs` tokens)
// with strict HTML escaping, zero `'unsafe-eval'`, and zero external dependencies.

const ESC_MAP = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&#39;',
};

export function escapeHtml(text) {
  return String(text).replace(/[&<>"']/g, (ch) => ESC_MAP[ch]);
}

function span(cls, text) {
  if (!text) return '';
  return `<span class="${cls}">${escapeHtml(text)}</span>`;
}

export function detectHighlightFormat(source, fallback = 'yaml') {
  const trimmed = String(source || '').trimStart();
  if (trimmed.startsWith('{') || trimmed.startsWith('[')) return 'json';
  if (trimmed.length === 0) return fallback === 'json' ? 'json' : 'yaml';
  return 'yaml';
}

export function extractErrorLine(input) {
  if (!input) return null;
  const messages = [];
  if (typeof input === 'string') {
    messages.push(input);
  } else if (Array.isArray(input)) {
    for (const item of input) {
      if (!item) continue;
      if (typeof item === 'string') messages.push(item);
      else if (typeof item.message === 'string') messages.push(item.message);
    }
  } else if (typeof input.message === 'string') {
    messages.push(input.message);
  }
  for (const msg of messages) {
    const m = /\bline\s+(\d+)\b/i.exec(msg);
    if (m) {
      const n = Number.parseInt(m[1], 10);
      if (Number.isFinite(n) && n > 0) return n;
    }
  }
  return null;
}

function isAsciiWs(ch) {
  return ch === ' ' || ch === '\t' || ch === '\r' || ch === '\n';
}

function isAsciiDigit(ch) {
  return ch >= '0' && ch <= '9';
}

function isAsciiHex(ch) {
  return (ch >= '0' && ch <= '9') || (ch >= 'a' && ch <= 'f') || (ch >= 'A' && ch <= 'F');
}

function isAsciiAlpha(ch) {
  return (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z');
}

function isAsciiAlnum(ch) {
  return isAsciiAlpha(ch) || isAsciiDigit(ch);
}

function lineIndent(line) {
  let i = 0;
  while (i < line.length && (line[i] === ' ' || line[i] === '\t')) i += 1;
  return i;
}

function scanDoubleQuoted(str, start) {
  let i = start + 1;
  while (i < str.length) {
    if (str[i] === '\\' && i + 1 < str.length) {
      i += 2;
      continue;
    }
    if (str[i] === '"') return i + 1;
    i += 1;
  }
  return str.length;
}

function scanSingleQuoted(str, start) {
  let i = start + 1;
  while (i < str.length) {
    if (str[i] === "'") {
      if (i + 1 < str.length && str[i + 1] === "'") {
        i += 2;
        continue;
      }
      return i + 1;
    }
    i += 1;
  }
  return str.length;
}

function scanNumber(str, start) {
  const len = str.length;
  let i = start;
  if (i < len && str[i] === '-') i += 1;
  const digitStart = i;
  while (i < len && isAsciiDigit(str[i])) i += 1;
  if (i === digitStart) return -1;
  if (i < len && str[i] === '.') {
    let j = i + 1;
    while (j < len && isAsciiDigit(str[j])) j += 1;
    if (j > i + 1) i = j;
  }
  if (i < len && (str[i] === 'e' || str[i] === 'E')) {
    let j = i + 1;
    if (j < len && (str[j] === '+' || str[j] === '-')) j += 1;
    const expStart = j;
    while (j < len && isAsciiDigit(str[j])) j += 1;
    if (j > expStart) i = j;
  }
  if (i < len && !isAsciiWs(str[i]) && str[i] !== ',' && str[i] !== '}' && str[i] !== ']') {
    return -1;
  }
  return i;
}

function isYamlNumber(token) {
  return token.length > 0 && scanNumber(token, 0) === token.length;
}

function matchKeyword(str, start, keywords) {
  for (const kw of keywords) {
    const end = start + kw.length;
    if (
      end <= str.length &&
      str.slice(start, end) === kw &&
      (end === str.length || isAsciiWs(str[end]) || str[end] === ',' || str[end] === '}' || str[end] === ']')
    ) {
      return end;
    }
  }
  return -1;
}

function highlightJsonLine(line) {
  const len = line.length;
  let i = 0;
  let out = '';

  while (i < len) {
    const ch = line[i];
    if (isAsciiWs(ch)) {
      const start = i;
      while (i < len && isAsciiWs(line[i])) i += 1;
      out += escapeHtml(line.slice(start, i));
      continue;
    }

    if (ch === '"') {
      const end = scanDoubleQuoted(line, i);
      let look = end;
      while (look < len && isAsciiWs(line[look])) look += 1;
      const cls = look < len && line[look] === ':' ? 'hl-key' : 'hl-str';
      out += span(cls, line.slice(i, end));
      i = end;
      continue;
    }

    if (ch === '{' || ch === '}' || ch === '[' || ch === ']' || ch === ':' || ch === ',') {
      out += span('hl-punct', ch);
      i += 1;
      continue;
    }

    if (ch === '-' || isAsciiDigit(ch)) {
      const end = scanNumber(line, i);
      if (end > i) {
        out += span('hl-num', line.slice(i, end));
        i = end;
        continue;
      }
    }

    const kwEnd = matchKeyword(line, i, ['true', 'false', 'null']);
    if (kwEnd > i) {
      out += span('hl-bool', line.slice(i, kwEnd));
      i = kwEnd;
      continue;
    }

    out += escapeHtml(ch);
    i += 1;
  }

  return out;
}

function findYamlMappingColon(segment) {
  const len = segment.length;
  if (len === 0) return -1;
  if (segment[0] === '"') {
    const end = scanDoubleQuoted(segment, 0);
    if (end < len && segment[end] === ':' && (end + 1 === len || isAsciiWs(segment[end + 1]))) {
      return end;
    }
    return -1;
  }
  if (segment[0] === "'") {
    const end = scanSingleQuoted(segment, 0);
    if (end < len && segment[end] === ':' && (end + 1 === len || isAsciiWs(segment[end + 1]))) {
      return end;
    }
    return -1;
  }

  for (let i = 0; i < len; i += 1) {
    const ch = segment[i];
    if (ch === '{' || ch === '}' || ch === '[' || ch === ']' || ch === '#') {
      return -1;
    }
    if (ch === ':' && (i + 1 === len || segment[i + 1] === ' ' || segment[i + 1] === '\t')) {
      return i > 0 ? i : -1;
    }
  }
  return -1;
}

function splitYamlInlineComment(rest) {
  const len = rest.length;
  let inDouble = false;
  let inSingle = false;
  for (let i = 0; i < len; i += 1) {
    const ch = rest[i];
    if (inDouble) {
      if (ch === '\\' && i + 1 < len) {
        i += 1;
        continue;
      }
      if (ch === '"') inDouble = false;
      continue;
    }
    if (inSingle) {
      if (ch === "'") {
        if (i + 1 < len && rest[i + 1] === "'") {
          i += 1;
          continue;
        }
        inSingle = false;
      }
      continue;
    }
    if (ch === '"') {
      inDouble = true;
    } else if (ch === "'") {
      inSingle = true;
    } else if (ch === '#' && i > 0 && (rest[i - 1] === ' ' || rest[i - 1] === '\t')) {
      return [rest.slice(0, i), rest.slice(i)];
    }
  }
  return [rest, null];
}

function highlightYamlScalar(scalar) {
  if (!scalar) return '';
  if (scalar.startsWith('"') || scalar.startsWith("'")) {
    return span('hl-str', scalar);
  }
  if (scalar === 'true' || scalar === 'false' || scalar === 'null' || scalar === '~') {
    return span('hl-bool', scalar);
  }
  if (isYamlNumber(scalar)) {
    return span('hl-num', scalar);
  }
  if (scalar === '|' || scalar === '|-' || scalar === '|+' || scalar === '>' || scalar === '>-' || scalar === '>+') {
    return span('hl-punct', scalar);
  }
  if (scalar.startsWith('&') || scalar.startsWith('*')) {
    return span('hl-key', scalar);
  }
  return span('hl-str', scalar);
}

function highlightYamlFlow(flow) {
  const len = flow.length;
  let i = 0;
  let out = '';

  while (i < len) {
    const ch = flow[i];
    if (isAsciiWs(ch)) {
      const start = i;
      while (i < len && isAsciiWs(flow[i])) i += 1;
      out += escapeHtml(flow.slice(start, i));
      continue;
    }
    if (ch === '#' && (i === 0 || isAsciiWs(flow[i - 1]))) {
      out += span('hl-comment', flow.slice(i));
      break;
    }
    if (ch === '"') {
      const end = scanDoubleQuoted(flow, i);
      let look = end;
      while (look < len && isAsciiWs(flow[look])) look += 1;
      const cls = look < len && flow[look] === ':' ? 'hl-key' : 'hl-str';
      out += span(cls, flow.slice(i, end));
      i = end;
      continue;
    }
    if (ch === "'") {
      const end = scanSingleQuoted(flow, i);
      let look = end;
      while (look < len && isAsciiWs(flow[look])) look += 1;
      const cls = look < len && flow[look] === ':' ? 'hl-key' : 'hl-str';
      out += span(cls, flow.slice(i, end));
      i = end;
      continue;
    }
    if (ch === '{' || ch === '}' || ch === '[' || ch === ']' || ch === ':' || ch === ',') {
      out += span('hl-punct', ch);
      i += 1;
      continue;
    }

    const start = i;
    while (
      i < len &&
      !isAsciiWs(flow[i]) &&
      flow[i] !== '{' &&
      flow[i] !== '}' &&
      flow[i] !== '[' &&
      flow[i] !== ']' &&
      flow[i] !== ':' &&
      flow[i] !== ','
    ) {
      i += 1;
    }
    const token = flow.slice(start, i);
    let look = i;
    while (look < len && isAsciiWs(flow[look])) look += 1;
    if (look < len && flow[look] === ':') {
      out += span('hl-key', token);
    } else if (token === 'true' || token === 'false' || token === 'null' || token === '~') {
      out += span('hl-bool', token);
    } else if (isYamlNumber(token)) {
      out += span('hl-num', token);
    } else {
      out += span('hl-str', token);
    }
  }

  return out;
}

function highlightYamlValue(raw) {
  if (!raw) return '';
  let wsEnd = 0;
  while (wsEnd < raw.length && (raw[wsEnd] === ' ' || raw[wsEnd] === '\t')) wsEnd += 1;
  let out = wsEnd > 0 ? escapeHtml(raw.slice(0, wsEnd)) : '';
  const rest = raw.slice(wsEnd);
  if (!rest) return out;
  if (rest.startsWith('#')) return out + span('hl-comment', rest);
  if (rest.startsWith('{') || rest.startsWith('[')) return out + highlightYamlFlow(rest);

  const [valPart, commentPart] = splitYamlInlineComment(rest);
  let trimmedLen = valPart.length;
  while (trimmedLen > 0 && (valPart[trimmedLen - 1] === ' ' || valPart[trimmedLen - 1] === '\t')) {
    trimmedLen -= 1;
  }
  const trimmedEnd = valPart.slice(0, trimmedLen);
  const trailingWs = valPart.slice(trimmedLen);

  out += highlightYamlScalar(trimmedEnd);
  if (trailingWs) out += escapeHtml(trailingWs);
  if (commentPart) out += span('hl-comment', commentPart);
  return out;
}

function highlightYamlSegment(segment) {
  if (segment.startsWith('{') || segment.startsWith('[')) {
    return highlightYamlFlow(segment);
  }
  const colonIdx = findYamlMappingColon(segment);
  if (colonIdx >= 0) {
    return (
      span('hl-key', segment.slice(0, colonIdx)) +
      span('hl-punct', ':') +
      highlightYamlValue(segment.slice(colonIdx + 1))
    );
  }
  return highlightYamlValue(segment);
}

function highlightYamlLine(line) {
  const ind = lineIndent(line);
  let out = ind > 0 ? escapeHtml(line.slice(0, ind)) : '';
  if (ind >= line.length) return out;

  const rest = line.slice(ind);
  if (rest.startsWith('#')) {
    return out + span('hl-comment', rest);
  }
  if (
    ind === 0 &&
    (rest === '---' || rest === '...' || rest.startsWith('--- ') || rest.startsWith('... '))
  ) {
    return out + span('hl-punct', rest.slice(0, 3)) + highlightYamlValue(rest.slice(3));
  }
  if (rest.startsWith('-') && (rest.length === 1 || rest[1] === ' ' || rest[1] === '\t')) {
    const afterDash = rest.slice(1);
    let wsEnd = 0;
    while (wsEnd < afterDash.length && (afterDash[wsEnd] === ' ' || afterDash[wsEnd] === '\t')) {
      wsEnd += 1;
    }
    const tail = afterDash.slice(wsEnd);
    out += span('hl-punct', '-') + escapeHtml(afterDash.slice(0, wsEnd));
    if (!tail) return out;
    if (tail.startsWith('#')) return out + span('hl-comment', tail);
    return out + highlightYamlSegment(tail);
  }
  return out + highlightYamlSegment(rest);
}

export function highlightIrHtml(source, options = {}) {
  const text = String(source ?? '');
  const format = detectHighlightFormat(text, options.format || 'yaml');
  const errorLine = options.errorLine ?? null;
  const selectedRange = options.selectedRange ?? null;
  const lines = text.split('\n');
  const parts = new Array(lines.length);

  for (let idx = 0; idx < lines.length; idx += 1) {
    const line = lines[idx];
    const lineNo = idx + 1;
    const isLast = idx === lines.length - 1;
    const isSelected = selectedRange && lineNo >= selectedRange[0] && lineNo <= selectedRange[1];
    const cls = errorLine === lineNo ? 'hl-line is-err' : isSelected ? 'hl-line is-selected' : 'hl-line';
    let body = format === 'json' ? highlightJsonLine(line) : highlightYamlLine(line);
    if (isLast && line.length === 0) body += ' ';
    parts[idx] = `<span class="${cls}">${body}</span>`;
  }

  return parts.join('\n');
}

// ---------------------------------------------------------------------------
// Mermaid syntax highlighter (all 8 dialects + YAML frontmatter + %% comments)
// ---------------------------------------------------------------------------

const MERMAID_KEYWORDS = new Set([
  'flowchart', 'graph', 'sequenceDiagram', 'mindmap', 'classDiagram', 'classDiagram-v2',
  'erDiagram', 'stateDiagram', 'stateDiagram-v2',
  'C4Context', 'C4Container', 'C4Component', 'C4Dynamic', 'C4Deployment',
  'gantt', 'dateFormat', 'axisFormat', 'tickInterval', 'todayMarker', 'excludes',
  'includes', 'weekday', 'weekend', 'section', 'after', 'until',
  'Person', 'Person_Ext', 'System', 'System_Ext', 'SystemDb', 'SystemDb_Ext',
  'SystemQueue', 'SystemQueue_Ext', 'Container', 'Container_Ext', 'ContainerDb',
  'ContainerDb_Ext', 'ContainerQueue', 'ContainerQueue_Ext', 'Component',
  'Component_Ext', 'ComponentDb', 'ComponentDb_Ext', 'ComponentQueue',
  'ComponentQueue_Ext', 'Enterprise_Boundary', 'System_Boundary',
  'Container_Boundary', 'Boundary', 'Rel', 'Rel_D', 'Rel_U', 'Rel_L', 'Rel_R',
  'Rel_Back', 'BiRel', 'RelIndex', 'UpdateElementStyle', 'UpdateRelStyle',
  'UpdateLayoutConfig', 'title', 'direction', 'subgraph', 'end', 'participant',
  'actor', 'autonumber', 'activate', 'deactivate', 'loop', 'alt', 'else', 'opt',
  'par', 'and', 'critical', 'option', 'break', 'rect', 'Note', 'note', 'over',
  'box', 'create', 'destroy', 'namespace', 'class', 'state', 'as', 'style',
  'classDef', 'linkStyle', 'click', 'accTitle', 'accDescr',
]);

const MERMAID_STYLE_KEYS = new Set([
  'fill', 'stroke', 'color', 'stroke-width', 'stroke-dasharray',
  'font-size', 'font-weight', 'rx', 'ry',
]);

const MERMAID_CONSTANTS = new Set([
  'TB', 'TD', 'LR', 'RL', 'BT', 'PK', 'FK', 'UK',
  'entry', 'exit', 'true', 'false', 'done', 'active', 'crit', 'milestone', 'vert',
]);

const ER_COLUMN_TYPES = new Set([
  'uuid', 'varchar', 'char', 'text', 'string', 'int', 'integer', 'bigint',
  'smallint', 'float', 'double', 'decimal', 'numeric', 'bool', 'boolean',
  'date', 'time', 'timestamp', 'timestamptz', 'json', 'jsonb', 'bytea',
]);

const ER_CARD_PAIRS = new Set(['||', '|o', 'o|', '}|', '|{', '}o', 'o{']);

const MERMAID_LONG_ARROWS = [
  '<<-->>', '<<->>', '<-.->', '-.->', '-.-x', '-.-o', '<==>', '<-->', '<..>',
  '<|--', '<|..', '--|>', '..|>', '*--*', 'o--o', 'x--x', '-->>', '->>',
  '==>', '===', '-->', '<--', '---', '-.-', '--x', '--o', 'x--', 'o--',
  '*--', '--*', '..>', '<..', '--)',
];

const MINDMAP_SHAPES = [
  ['((', '))'], ['))', '(('], ['([', '])'], ['{{', '}}'], ['[', ']'], ['(', ')'], [')', '('],
];

const FLOWCHART_SHAPES = [
  ['([', '])'], ['[(', ')]'], ['((', '))'], ['{{', '}}'], ['[/', '/]'],
  ['[\\', '\\]'], ['[[', ']]'], ['[', ']'], ['{', '}'], ['(', ')'],
];

function hasClosedYamlFrontmatter(source) {
  const lines = source.split('\n');
  if (lines.length < 2 || lines[0].trim() !== '---') return false;
  for (let i = 1; i < lines.length; i += 1) {
    if (lines[i].trim() === '---') return true;
  }
  return false;
}

function detectMermaidDialect(trimmed) {
  const first = trimmed.split(/\s+/)[0] || '';
  if (first === 'flowchart' || first === 'graph') return 'flowchart';
  if (first === 'sequenceDiagram') return 'sequence';
  if (first === 'mindmap') return 'mindmap';
  if (first === 'classDiagram' || first === 'classDiagram-v2') return 'class';
  if (first === 'erDiagram') return 'er';
  if (first === 'stateDiagram' || first === 'stateDiagram-v2') return 'state';
  if (
    first === 'C4Context' ||
    first === 'C4Container' ||
    first === 'C4Component' ||
    first === 'C4Dynamic' ||
    first === 'C4Deployment'
  ) {
    return 'c4';
  }
  if (first === 'gantt') return 'gantt';
  return 'unknown';
}

function splitMermaidInlineComment(rest) {
  let inDouble = false;
  for (let i = 0; i < rest.length; i += 1) {
    const ch = rest[i];
    if (inDouble) {
      if (ch === '\\' && i + 1 < rest.length) {
        i += 1;
        continue;
      }
      if (ch === '"') inDouble = false;
      continue;
    }
    if (ch === '"') {
      inDouble = true;
    } else if (ch === '%' && i + 1 < rest.length && rest[i + 1] === '%') {
      return [rest.slice(0, i), rest.slice(i)];
    }
  }
  return [rest, null];
}

function scanErConnector(tail) {
  if (tail.length < 6) return 0;
  const left = tail.slice(0, 2);
  const mid = tail.slice(2, 4);
  const right = tail.slice(4, 6);
  if (ER_CARD_PAIRS.has(left) && (mid === '--' || mid === '..') && ER_CARD_PAIRS.has(right)) {
    return 6;
  }
  return 0;
}

function scanMermaidArrow(tail, prevCh, dialect) {
  for (const op of MERMAID_LONG_ARROWS) {
    if (!tail.startsWith(op)) continue;
    const after = tail.slice(op.length);
    if ((op[0] === 'o' || op[0] === 'x') && prevCh && (isAsciiAlnum(prevCh) || prevCh === '_')) {
      continue;
    }
    const lastCh = op[op.length - 1];
    if ((lastCh === 'o' || lastCh === 'x') && after.length > 0 && (isAsciiAlnum(after[0]) || after[0] === '_')) {
      continue;
    }
    return op.length;
  }
  if (dialect === 'sequence') {
    for (const op of ['->', '-x', '-)']) {
      if (tail.startsWith(op)) return op.length;
    }
  }
  if (prevCh && isAsciiWs(prevCh)) {
    for (const op of ['--', '..']) {
      if (tail.startsWith(op) && (tail.length === 2 || isAsciiWs(tail[2]))) {
        return 2;
      }
    }
  }
  return 0;
}

function scanMermaidStereotype(tail) {
  if (!tail.startsWith('<<')) return 0;
  const close = tail.indexOf('>>', 2);
  if (close <= 2) return 0;
  const inner = tail.slice(2, close);
  if (/^[A-Za-z0-9_\- ]+$/.test(inner)) return close + 2;
  return 0;
}

function scanHexColor(str, start) {
  let i = start + 1;
  while (i < str.length && isAsciiHex(str[i])) i += 1;
  const digits = i - (start + 1);
  if ((digits === 3 || digits === 6 || digits === 8) && (i === str.length || (!isAsciiAlnum(str[i]) && str[i] !== '_'))) {
    return 1 + digits;
  }
  return 0;
}

function scanMermaidNumber(str, start) {
  let i = start;
  while (i < str.length && isAsciiDigit(str[i])) i += 1;
  if (i === start) return -1;
  if (i + 1 < str.length && str[i] === '.' && isAsciiDigit(str[i + 1])) {
    i += 1;
    while (i < str.length && isAsciiDigit(str[i])) i += 1;
  }
  if (str.slice(i, i + 2) === 'px') i += 2;
  if (i < str.length && (isAsciiAlnum(str[i]) || str[i] === '_')) return -1;
  return i;
}

function scanMermaidShapeLabel(tail, prevCh, dialect) {
  if (dialect === 'flowchart' && (!prevCh || (!isAsciiAlnum(prevCh) && prevCh !== '_'))) {
    return null;
  }
  const pairs = dialect === 'mindmap' ? MINDMAP_SHAPES : FLOWCHART_SHAPES;
  for (const [open, close] of pairs) {
    if (!tail.startsWith(open)) continue;
    const afterOpen = tail.slice(open.length);
    let inDouble = false;
    for (let j = 0; j + close.length <= afterOpen.length; j += 1) {
      const ch = afterOpen[j];
      if (inDouble) {
        if (ch === '\\' && j + 1 < afterOpen.length) {
          j += 1;
          continue;
        }
        if (ch === '"') inDouble = false;
        continue;
      }
      if (ch === '"') {
        inDouble = true;
        continue;
      }
      if (afterOpen.startsWith(close, j)) {
        return [open.length, j, close.length];
      }
    }
  }
  return null;
}

function isIdentifierHyphen(code, idx) {
  const next = code[idx + 1];
  if (!next || !isAsciiAlnum(next)) return false;
  if (next === 'x' && (idx + 2 >= code.length || isAsciiWs(code[idx + 2]))) return false;
  return true;
}

function highlightMermaidLine(line, dialect) {
  const ind = lineIndent(line);
  let out = ind > 0 ? escapeHtml(line.slice(0, ind)) : '';
  const rest = line.slice(ind);
  if (!rest) return out;
  if (rest.startsWith('%%{')) return out + span('hl-bool', rest);
  if (rest.startsWith('%%')) return out + span('hl-comment', rest);

  const [code, comment] = splitMermaidInlineComment(rest);
  const len = code.length;
  let i = 0;
  let isFirstToken = true;
  let seenArrow = false;

  while (i < len) {
    const ch = code[i];
    if (isAsciiWs(ch)) {
      const start = i;
      while (i < len && isAsciiWs(code[i])) i += 1;
      out += escapeHtml(code.slice(start, i));
      continue;
    }

    if (
      seenArrow &&
      ch === ':' &&
      (dialect === 'sequence' || dialect === 'class' || dialect === 'er' || dialect === 'state')
    ) {
      out += span('hl-punct', ':');
      i += 1;
      const wsStart = i;
      while (i < len && isAsciiWs(code[i])) i += 1;
      if (i > wsStart) out += escapeHtml(code.slice(wsStart, i));
      if (i < len) {
        const tail = code.slice(i);
        const trimmed = tail.replace(/[ \t]+$/, '');
        if (trimmed) out += span('hl-str', trimmed);
        if (trimmed.length < tail.length) out += escapeHtml(tail.slice(trimmed.length));
      }
      break;
    }

    if (ch === '"') {
      const end = scanDoubleQuoted(code, i);
      out += span('hl-str', code.slice(i, end));
      i = end;
      isFirstToken = false;
      continue;
    }

    const tail = code.slice(i);

    if (tail.startsWith(':::')) {
      let idLen = 0;
      while (3 + idLen < tail.length && /[A-Za-z0-9_-]/.test(tail[3 + idLen])) idLen += 1;
      const end = i + 3 + idLen;
      out += span('hl-bool', code.slice(i, end));
      i = end;
      isFirstToken = false;
      continue;
    }
    if (tail.startsWith('::icon(')) {
      const close = tail.indexOf(')', 7);
      if (close >= 7) {
        const end = i + close + 1;
        out += span('hl-bool', code.slice(i, end));
        i = end;
        isFirstToken = false;
        continue;
      }
    }

    if (tail.startsWith('[*]')) {
      out += span('hl-bool', '[*]');
      i += 3;
      isFirstToken = false;
      continue;
    }

    if (dialect === 'er') {
      const erLen = scanErConnector(tail);
      if (erLen > 0) {
        out += span('hl-num', code.slice(i, i + erLen));
        i += erLen;
        seenArrow = true;
        isFirstToken = false;
        continue;
      }
    }

    const prevCh = i > 0 ? code[i - 1] : '';
    const arrowLen = scanMermaidArrow(tail, prevCh, dialect);
    if (arrowLen > 0) {
      out += span('hl-num', code.slice(i, i + arrowLen));
      i += arrowLen;
      seenArrow = true;
      isFirstToken = false;
      continue;
    }

    const stereoLen = scanMermaidStereotype(tail);
    if (stereoLen > 0) {
      out += span('hl-bool', code.slice(i, i + stereoLen));
      i += stereoLen;
      isFirstToken = false;
      continue;
    }

    if (ch === '#') {
      const hexLen = scanHexColor(code, i);
      if (hexLen > 0) {
        out += span('hl-str', code.slice(i, i + hexLen));
        i += hexLen;
        isFirstToken = false;
        continue;
      }
    }

    if (ch === '|' && (dialect === 'flowchart' || seenArrow)) {
      const close = tail.indexOf('|', 1);
      if (close >= 1) {
        out += span('hl-punct', '|');
        const inner = tail.slice(1, close);
        if (inner) out += span('hl-str', inner);
        out += span('hl-punct', '|');
        i += close + 1;
        isFirstToken = false;
        continue;
      }
    }

    if (dialect === 'flowchart' || dialect === 'mindmap') {
      const shape = scanMermaidShapeLabel(tail, prevCh, dialect);
      if (shape) {
        const [openLen, innerLen, closeLen] = shape;
        const openEnd = i + openLen;
        const innerEnd = openEnd + innerLen;
        const closeEnd = innerEnd + closeLen;
        out += span('hl-punct', code.slice(i, openEnd));
        if (innerLen > 0) out += span('hl-str', code.slice(openEnd, innerEnd));
        out += span('hl-punct', code.slice(innerEnd, closeEnd));
        i = closeEnd;
        isFirstToken = false;
        continue;
      }
    }

    if (
      dialect === 'class' &&
      isFirstToken &&
      (ch === '+' || ch === '-' || ch === '#' || ch === '~') &&
      i + 1 < len &&
      (isAsciiAlpha(code[i + 1]) || code[i + 1] === '_')
    ) {
      out += span('hl-bool', ch);
      i += 1;
      isFirstToken = false;
      continue;
    }

    if (isAsciiDigit(ch) && (!prevCh || (!isAsciiAlnum(prevCh) && prevCh !== '_'))) {
      const numEnd = scanMermaidNumber(code, i);
      if (numEnd > i) {
        out += span('hl-num', code.slice(i, numEnd));
        i = numEnd;
        isFirstToken = false;
        continue;
      }
    }

    if (isAsciiAlpha(ch) || ch === '_') {
      const start = i;
      i += 1;
      while (
        i < len &&
        (isAsciiAlnum(code[i]) || code[i] === '_' || (code[i] === '-' && isIdentifierHyphen(code, i)))
      ) {
        i += 1;
      }
      const word = code.slice(start, i);
      const followedByColon = i < len && code[i] === ':';
      if (
        MERMAID_KEYWORDS.has(word) ||
        (followedByColon && MERMAID_STYLE_KEYS.has(word)) ||
        (dialect === 'er' && isFirstToken && ind > 0 && ER_COLUMN_TYPES.has(word.toLowerCase()))
      ) {
        out += span('hl-key', word);
      } else if (MERMAID_CONSTANTS.has(word)) {
        out += span('hl-bool', word);
      } else {
        out += escapeHtml(word);
      }
      isFirstToken = false;
      continue;
    }

    if ('{}[]():,;/~|'.includes(ch)) {
      out += span('hl-punct', ch);
      i += 1;
      isFirstToken = false;
      continue;
    }

    out += escapeHtml(ch);
    i += 1;
    isFirstToken = false;
  }

  if (comment) {
    out += span(comment.startsWith('%%{') ? 'hl-bool' : 'hl-comment', comment);
  }
  return out;
}

export function highlightMermaidHtml(source, options = {}) {
  const text = String(source ?? '');
  if (!text) return '';
  const errorLine = options.errorLine ?? null;
  let frontmatterState = hasClosedYamlFrontmatter(text) ? 1 : 0;
  let dialect = 'unknown';
  const lines = text.split('\n');
  const parts = new Array(lines.length);

  for (let idx = 0; idx < lines.length; idx += 1) {
    const line = lines[idx];
    const lineNo = idx + 1;
    const isLast = idx === lines.length - 1;
    const cls = errorLine === lineNo ? 'hl-line is-err' : 'hl-line';
    const trimmed = line.trim();
    let body = '';

    if (frontmatterState === 1) {
      const ind = lineIndent(line);
      body = escapeHtml(line.slice(0, ind)) + span('hl-punct', '---') + escapeHtml(line.slice(ind + 3));
      frontmatterState = 2;
    } else if (frontmatterState === 2) {
      if (trimmed === '---') {
        const ind = lineIndent(line);
        body = escapeHtml(line.slice(0, ind)) + span('hl-punct', '---') + escapeHtml(line.slice(ind + 3));
        frontmatterState = 0;
      } else {
        body = highlightYamlLine(line);
      }
    } else {
      if (dialect === 'unknown' && trimmed && !trimmed.startsWith('%%')) {
        dialect = detectMermaidDialect(trimmed);
      }
      body = highlightMermaidLine(line, dialect);
    }

    if (isLast && line.length === 0) body += ' ';
    parts[idx] = `<span class="${cls}">${body}</span>`;
  }

  return parts.join('\n');
}

export function renderGutterHtml(source, options = {}) {
  const text = String(source ?? '');
  const count = Math.max(1, text.split('\n').length);
  const errorLine = options.errorLine ?? null;
  const selectedRange = options.selectedRange ?? null;
  const out = new Array(count);
  for (let lineNo = 1; lineNo <= count; lineNo += 1) {
    const isSelected = selectedRange && lineNo >= selectedRange[0] && lineNo <= selectedRange[1];
    const cls = errorLine === lineNo ? 'hl-ln is-err' : isSelected ? 'hl-ln is-selected' : 'hl-ln';
    out[lineNo - 1] = `<div class="${cls}">${lineNo}</div>`;
  }
  return out.join('');
}

// ---------------------------------------------------------------------------
// Entity source locator & `meta.slug` extractor
// ---------------------------------------------------------------------------

function unquoteScalar(raw) {
  const [valPart] = splitYamlInlineComment(String(raw || '').trim());
  const val = valPart.trim();
  if (
    val.length >= 2 &&
    ((val.startsWith('"') && val.endsWith('"')) || (val.startsWith("'") && val.endsWith("'")))
  ) {
    return val.slice(1, -1);
  }
  return val;
}

function parseYamlKv(trimmed) {
  const body = trimmed.startsWith('- ') ? trimmed.slice(2).trimStart() : trimmed;
  const colon = findYamlMappingColon(body);
  if (colon < 0) return null;
  return [unquoteScalar(body.slice(0, colon)), unquoteScalar(body.slice(colon + 1))];
}

function extractFlowField(line, field) {
  const start = line.indexOf('{');
  const end = line.lastIndexOf('}');
  if (start < 0 || end <= start) return null;
  const inner = line.slice(start + 1, end);
  for (const part of inner.split(',')) {
    const kv = parseYamlKv(part.trim());
    if (kv && kv[0] === field) return kv[1];
  }
  return null;
}

const NESTED_COLLECTION_KEYS = new Set([
  'children', 'nodes', 'subgraphs', 'states', 'items', 'fragments',
]);

function yamlBlockRange(lines, matchIdx, kind) {
  const matched = lines[matchIdx];
  const matchedIndent = lineIndent(matched);
  const matchedTrimmed = matched.trimStart();

  let startIdx = matchIdx;
  let stopIndent = matchedIndent;
  let isListItem = false;

  if (matchedTrimmed.startsWith('- ')) {
    isListItem = true;
  } else {
    stopIndent = Math.max(0, matchedIndent - 1);
    for (let i = matchIdx - 1; i >= 0; i -= 1) {
      const prev = lines[i];
      const pt = prev.trim();
      if (!pt || pt.startsWith('#')) continue;
      const pi = lineIndent(prev);
      if (pi < matchedIndent) {
        if (prev.trimStart().startsWith('- ')) {
          startIdx = i;
          stopIndent = pi;
          isListItem = true;
        }
        break;
      }
      if (pi === matchedIndent) {
        if (prev.trimStart().startsWith('- ')) {
          startIdx = i;
          stopIndent = pi;
          isListItem = true;
          break;
        }
        startIdx = i;
      }
    }
  }

  let endIdx = matchIdx;
  for (let i = startIdx + 1; i < lines.length; i += 1) {
    const raw = lines[i];
    const t = raw.trim();
    if (!t || t.startsWith('#')) continue;
    const ind = lineIndent(raw);
    if (isListItem) {
      if (ind <= stopIndent) break;
    } else if (ind <= stopIndent || (ind === matchedIndent && raw.trimStart().startsWith('- '))) {
      break;
    }
    if (kind !== 'edge') {
      const kv = parseYamlKv(raw.trimStart());
      if (kv && kv[1] === '' && NESTED_COLLECTION_KEYS.has(kv[0])) break;
    }
    endIdx = i;
  }

  return [startIdx + 1, endIdx + 1];
}

function parseSyntheticEdgeKey(entityId) {
  const idx = entityId.indexOf('->');
  if (idx <= 0) return null;
  const from = entityId.slice(0, idx);
  const rest = entityId.slice(idx + 2);
  if (!rest) return null;
  const hashIdx = rest.lastIndexOf('#');
  if (hashIdx > 0) {
    const occ = Number.parseInt(rest.slice(hashIdx + 1), 10);
    if (Number.isFinite(occ) && occ >= 0) {
      return [from, rest.slice(0, hashIdx), occ];
    }
  }
  return [from, rest, 0];
}

function extractJsonKv(line, key) {
  const needle = `"${key}"`;
  const pos = line.indexOf(needle);
  if (pos < 0) return null;
  const afterKey = line.slice(pos + needle.length).trimStart();
  if (!afterKey.startsWith(':')) return null;
  const afterColon = afterKey.slice(1).trimStart();
  if (!afterColon.startsWith('"')) return null;
  const end = scanDoubleQuoted(afterColon, 0);
  if (end <= 1) return null;
  return afterColon.slice(1, end - 1);
}

function jsonEnclosingObjectRange(lines, matchIdx, kind) {
  let startIdx = matchIdx;
  let depth = 0;
  for (let i = matchIdx; i >= 0; i -= 1) {
    let found = false;
    for (let j = lines[i].length - 1; j >= 0; j -= 1) {
      const ch = lines[i][j];
      if (ch === '}') depth += 1;
      else if (ch === '{') {
        if (depth === 0) {
          startIdx = i;
          found = true;
          break;
        }
        depth -= 1;
      }
    }
    if (found) break;
  }

  let endIdx = matchIdx;
  let fwdDepth = 0;
  for (let i = startIdx; i < lines.length; i += 1) {
    const line = lines[i];
    if (i > matchIdx && kind !== 'edge' && fwdDepth === 1) {
      const t = line.trimStart();
      if (
        t.startsWith('"children"') ||
        t.startsWith('"nodes"') ||
        t.startsWith('"subgraphs"') ||
        t.startsWith('"states"') ||
        t.startsWith('"items"')
      ) {
        return [startIdx + 1, Math.max(matchIdx, i - 1) + 1];
      }
    }
    for (let j = 0; j < line.length; j += 1) {
      if (line[j] === '{') fwdDepth += 1;
      else if (line[j] === '}') {
        fwdDepth -= 1;
        if (fwdDepth <= 0) {
          endIdx = i;
          return [startIdx + 1, endIdx + 1];
        }
      }
    }
    endIdx = i;
  }

  return [startIdx + 1, endIdx + 1];
}

export function locateEntityLineRange(source, entityId, kind = 'node') {
  const id = String(entityId || '').trim();
  const text = String(source || '');
  if (!id || !text.trim()) return null;

  const format = detectHighlightFormat(text);
  const lines = text.split('\n');

  if (format === 'json') {
    let inOverrides = false;
    let overridesDepth = 0;
    let depth = 0;
    let fallback = null;
    for (let i = 0; i < lines.length; i += 1) {
      const trimmed = lines[i].trim();
      if (depth === 1 && trimmed.startsWith('"overrides"')) {
        inOverrides = true;
        overridesDepth = depth;
      }
      if (extractJsonKv(trimmed, 'id') === id) {
        const range = jsonEnclosingObjectRange(lines, i, kind);
        if (!inOverrides) return range;
        if (!fallback) fallback = range;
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
  let fallback = null;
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
      const range = yamlBlockRange(lines, i, kind);
      if (section !== 'overrides') return range;
      if (!fallback) fallback = range;
    }
  }

  const synthetic = parseSyntheticEdgeKey(id);
  if (synthetic) {
    const [wantFrom, wantTo, wantOcc] = synthetic;
    let sec = '';
    let seen = 0;
    let i = 0;
    while (i < lines.length) {
      const line = lines[i];
      const trimmed = line.trim();
      if (!trimmed || trimmed.startsWith('#')) {
        i += 1;
        continue;
      }
      if (lineIndent(line) === 0) {
        const kv = parseYamlKv(trimmed);
        if (kv) sec = kv[0];
      }
      if (sec !== 'overrides' && trimmed.startsWith('- ')) {
        const [startLine, endLine] = yamlBlockRange(lines, i, 'edge');
        let fromVal = null;
        let toVal = null;
        for (let k = startLine - 1; k < endLine; k += 1) {
          const bt = lines[k].trim();
          const kv = parseYamlKv(bt);
          if (kv) {
            if (kv[0] === 'from') fromVal = kv[1];
            else if (kv[0] === 'to') toVal = kv[1];
          }
          if (!fromVal) fromVal = extractFlowField(bt, 'from');
          if (!toVal) toVal = extractFlowField(bt, 'to');
        }
        if (fromVal === wantFrom && toVal === wantTo) {
          if (seen === wantOcc) return [startLine, endLine];
          seen += 1;
        }
        i = endLine;
        continue;
      }
      i += 1;
    }
  }

  return fallback;
}

export function extractDocumentSlug(source) {
  const text = String(source || '');
  if (!text.trim()) return null;
  let rawSlug = null;

  if (detectHighlightFormat(text) === 'json') {
    try {
      const parsed = JSON.parse(text);
      if (parsed && parsed.meta && typeof parsed.meta.slug === 'string') {
        rawSlug = parsed.meta.slug;
      }
    } catch {
      const m = /"slug"\s*:\s*"([^"]+)"/.exec(text);
      if (m) rawSlug = m[1];
    }
  } else {
    const lines = text.split('\n');
    let section = '';
    for (const line of lines) {
      const trimmed = line.trim();
      if (!trimmed || trimmed.startsWith('#')) continue;
      if (lineIndent(line) === 0) {
        const kv = parseYamlKv(trimmed);
        if (kv) section = kv[0];
        continue;
      }
      if (section === 'meta') {
        const kv = parseYamlKv(trimmed);
        if (kv && kv[0] === 'slug' && kv[1]) {
          rawSlug = kv[1];
          break;
        }
      }
    }
  }

  if (!rawSlug) return null;
  const sanitized = rawSlug
    .trim()
    .replace(/[^A-Za-z0-9._-]+/g, '-')
    .replace(/\.{2,}/g, '-')
    .replace(/^[.-]+|[.-]+$/g, '')
    .slice(0, 80);
  return sanitized || null;
}

// ---------------------------------------------------------------------------
// Keyboard indentation helpers (Tab / Shift+Tab / Enter auto-indent)
// ---------------------------------------------------------------------------

export function applyTabIndent(value, selectionStart, selectionEnd, shiftKey = false) {
  const text = String(value ?? '');
  const start = Math.max(0, Math.min(selectionStart, text.length));
  const end = Math.max(start, Math.min(selectionEnd, text.length));
  const lineStart = text.lastIndexOf('\n', start - 1) + 1;
  const hasNewline = text.slice(start, end).includes('\n');

  if (!shiftKey && start === end) {
    return {
      value: text.slice(0, start) + '  ' + text.slice(end),
      selectionStart: start + 2,
      selectionEnd: start + 2,
    };
  }

  const blockEndLineBreak = text.indexOf('\n', end);
  const blockEnd = hasNewline && end > lineStart && text[end - 1] === '\n'
    ? end - 1
    : blockEndLineBreak === -1
      ? text.length
      : blockEndLineBreak;
  const block = text.slice(lineStart, blockEnd);
  const lines = block.split('\n');

  let firstDelta = 0;
  let totalDelta = 0;
  const nextLines = lines.map((line, idx) => {
    if (!shiftKey) {
      const delta = 2;
      if (idx === 0) firstDelta = delta;
      totalDelta += delta;
      return '  ' + line;
    }
    let removed = 0;
    if (line.startsWith('  ')) removed = 2;
    else if (line.startsWith(' ') || line.startsWith('\t')) removed = 1;
    if (idx === 0) firstDelta = -removed;
    totalDelta -= removed;
    return line.slice(removed);
  });

  const nextValue = text.slice(0, lineStart) + nextLines.join('\n') + text.slice(blockEnd);
  const nextStart = Math.max(lineStart, start + firstDelta);
  const nextEnd = Math.max(nextStart, end + totalDelta);
  return {
    value: nextValue,
    selectionStart: nextStart,
    selectionEnd: nextEnd,
  };
}

export function applyEnterIndent(value, selectionStart, selectionEnd) {
  const text = String(value ?? '');
  const start = Math.max(0, Math.min(selectionStart, text.length));
  const end = Math.max(start, Math.min(selectionEnd, text.length));
  const lineStart = text.lastIndexOf('\n', start - 1) + 1;
  const beforeCaret = text.slice(lineStart, start);
  const baseIndent = beforeCaret.slice(0, lineIndent(beforeCaret));
  const trimmedBefore = beforeCaret.trimEnd();
  const extra =
    trimmedBefore.endsWith(':') || trimmedBefore.endsWith('{') || trimmedBefore.endsWith('[')
      ? '  '
      : '';
  const insert = `\n${baseIndent}${extra}`;
  const nextPos = start + insert.length;
  return {
    value: text.slice(0, start) + insert + text.slice(end),
    selectionStart: nextPos,
    selectionEnd: nextPos,
  };
}
