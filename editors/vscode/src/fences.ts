// CommonMark-compliant Markdown ```specdraw fenced-block scanner for VS Code diagnostics
// and cursor-following live preview.

export interface MarkdownSpecdrawFence {
  /** 1-based Markdown line of the opening fence (` ```specdraw `). */
  fenceLine: number;
  /** 1-based Markdown line of the first line inside the fence body. */
  bodyStartLine: number;
  /** 1-based Markdown line of the closing fence (` ``` `). */
  endLine: number;
  /** Optional `slug=...` meta attribute on the opening fence line. */
  slug?: string;
  /** Optional `theme=...` meta attribute on the opening fence line. */
  theme?: string;
  /** True when marked `skip` or `ignore` for documentation snippets. */
  skip: boolean;
  /** Raw YAML/JSON IR body text. */
  body: string;
}

function parseOpeningFence(line: string): { char: string; len: number; info: string } | null {
  let lead = 0;
  while (lead < line.length && line[lead] === ' ') lead += 1;
  if (lead > 3 || lead >= line.length) return null;
  const ch = line[lead];
  if (ch !== '`' && ch !== '~') return null;
  let run = 0;
  while (lead + run < line.length && line[lead + run] === ch) run += 1;
  if (run < 3) return null;
  const info = line.slice(lead + run);
  if (ch === '`' && info.includes('`')) return null;
  return { char: ch, len: run, info };
}

function isClosingFence(line: string, fenceChar: string, minLen: number): boolean {
  let lead = 0;
  while (lead < line.length && line[lead] === ' ') lead += 1;
  if (lead > 3 || lead >= line.length) return false;
  let run = 0;
  while (lead + run < line.length && line[lead + run] === fenceChar) run += 1;
  return run >= minLen && line.slice(lead + run).trim().length === 0;
}

function parseFenceMeta(raw: string): { slug?: string; theme?: string; skip: boolean } {
  const out: { slug?: string; theme?: string; skip: boolean } = { skip: false };
  const tokenRe = /([A-Za-z_][A-Za-z0-9_-]*)(?:=(?:"([^"]*)"|'([^']*)'|(\S+)))?/g;
  let match: RegExpExecArray | null;
  while ((match = tokenRe.exec(raw)) !== null) {
    const key = match[1].toLowerCase();
    const val = match[2] ?? match[3] ?? match[4];
    if (key === 'skip' || key === 'ignore') {
      out.skip = val === undefined || /^(true|1|yes)$/i.test(val);
    } else if (key === 'slug' && val) {
      out.slug = val;
    } else if ((key === 'theme' || key === 'themes') && val) {
      out.theme = val;
    }
  }
  return out;
}

/**
 * Extracts all non-nested ```` ```specdraw ```` fenced blocks from a Markdown document.
 * Respects outer longer fences (e.g., ````` ````markdown `````) so docs examples are ignored.
 */
export function extractSpecdrawFences(markdown: string): MarkdownSpecdrawFence[] {
  const lines = markdown.split(/\r?\n/);
  const fences: MarkdownSpecdrawFence[] = [];

  let outerFence: { char: string; len: number } | null = null;
  let activeSpec: {
    char: string;
    len: number;
    fenceLine: number;
    bodyStartLine: number;
    meta: { slug?: string; theme?: string; skip: boolean };
    bodyLines: string[];
  } | null = null;

  for (let i = 0; i < lines.length; i += 1) {
    const lineNo = i + 1;
    const line = lines[i];

    if (activeSpec) {
      if (isClosingFence(line, activeSpec.char, activeSpec.len)) {
        fences.push({
          fenceLine: activeSpec.fenceLine,
          bodyStartLine: activeSpec.bodyStartLine,
          endLine: lineNo,
          slug: activeSpec.meta.slug,
          theme: activeSpec.meta.theme,
          skip: activeSpec.meta.skip,
          body: activeSpec.bodyLines.join('\n') + (activeSpec.bodyLines.length > 0 ? '\n' : ''),
        });
        activeSpec = null;
      } else {
        activeSpec.bodyLines.push(line);
      }
      continue;
    }

    if (outerFence) {
      if (isClosingFence(line, outerFence.char, outerFence.len)) {
        outerFence = null;
      }
      continue;
    }

    const opened = parseOpeningFence(line);
    if (!opened) continue;

    const trimmedInfo = opened.info.trim();
    const firstSpace = trimmedInfo.search(/\s/);
    const lang = firstSpace === -1 ? trimmedInfo : trimmedInfo.slice(0, firstSpace);
    if (lang.toLowerCase() === 'specdraw') {
      const rest = firstSpace === -1 ? '' : trimmedInfo.slice(firstSpace + 1).trim();
      activeSpec = {
        char: opened.char,
        len: opened.len,
        fenceLine: lineNo,
        bodyStartLine: lineNo + 1,
        meta: parseFenceMeta(rest),
        bodyLines: [],
      };
    } else {
      outerFence = { char: opened.char, len: opened.len };
    }
  }

  return fences;
}

/**
 * Finds the active ```` ```specdraw ```` fence containing `cursorLine1Based`, or falls back
 * to the first non-skipped fence in the Markdown document.
 */
export function findFenceAtLine(
  fences: MarkdownSpecdrawFence[],
  cursorLine1Based: number,
): MarkdownSpecdrawFence | null {
  const usable = fences.filter((f) => !f.skip);
  if (usable.length === 0) return null;
  for (const fence of usable) {
    if (cursorLine1Based >= fence.fenceLine && cursorLine1Based <= fence.endLine) {
      return fence;
    }
  }
  return usable[0];
}
