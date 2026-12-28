// Zero-CLI Git object reader for VS Code / Cursor Extension Host.
// Invokes `git` via `execFile` (no shell interpolation) to fetch the committed
// `HEAD` snapshot of a workspace file for zero-backend visual architecture diffing.

import { execFile } from 'node:child_process';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);

export type GitHeadReadResult =
  | {
      ok: true;
      content: string;
      refLabel: string;
      repoRelPath: string;
    }
  | {
      ok: false;
      error: string;
    };

/**
 * Reads the committed `HEAD` contents of `filePath` from its enclosing Git repository.
 */
export async function readGitHeadContent(filePath: string): Promise<GitHeadReadResult> {
  const absPath = path.resolve(filePath);
  const cwd = path.dirname(absPath);

  let repoRoot: string;
  try {
    const { stdout } = await execFileAsync('git', ['rev-parse', '--show-toplevel'], {
      cwd,
      maxBuffer: 4 * 1024 * 1024,
    });
    repoRoot = stdout.trim();
  } catch (err) {
    const detail = err instanceof Error ? err.message : String(err);
    return {
      ok: false,
      error: `File is not inside a Git repository (or git is unavailable): ${detail}`,
    };
  }

  if (!repoRoot) {
    return { ok: false, error: 'Unable to determine Git repository root.' };
  }

  // Resolve realpath-normalized relative path (POSIX slashes for Git object specs),
  // avoiding false mismatches on macOS (/var -> /private/var) or symlinked workspaces.
  const realRoot = await fs.promises.realpath(repoRoot).catch(() => repoRoot);
  const realFile = await fs.promises.realpath(absPath).catch(() => absPath);
  const relNative = path.relative(realRoot, realFile);
  if (!relNative || relNative.startsWith('..') || path.isAbsolute(relNative)) {
    return {
      ok: false,
      error: `File '${absPath}' is outside Git repository root '${repoRoot}'.`,
    };
  }
  const repoRelPath = relNative.split(path.sep).join('/');

  try {
    const { stdout } = await execFileAsync('git', ['show', `HEAD:${repoRelPath}`], {
      cwd: repoRoot,
      maxBuffer: 16 * 1024 * 1024,
      encoding: 'utf8',
    });
    return {
      ok: true,
      content: stdout,
      refLabel: `HEAD:${repoRelPath}`,
      repoRelPath,
    };
  } catch (err) {
    const stderr =
      typeof err === 'object' && err !== null && 'stderr' in err
        ? String((err as { stderr?: unknown }).stderr ?? '').trim()
        : '';
    return {
      ok: false,
      error: stderr
        ? `Unable to read HEAD:${repoRelPath} from Git: ${stderr}`
        : `File '${repoRelPath}' does not exist in Git HEAD.`,
    };
  }
}
