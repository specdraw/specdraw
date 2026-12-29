#!/usr/bin/env node
// Deterministic Homebrew Formula (`Formula/specdraw.rb`) & Cask (`Casks/specdraw.rb`)
// renderer for SpecDraw GitHub Releases. Validates all 6 SHA-256 digests before writing.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, "..");

const REQUIRED_ASSETS = {
  SHA_DARWIN_ARM64: "specdraw-cli-aarch64-apple-darwin.tar.gz",
  SHA_DARWIN_X64: "specdraw-cli-x86_64-apple-darwin.tar.gz",
  SHA_LINUX_ARM64: "specdraw-cli-aarch64-unknown-linux-gnu.tar.gz",
  SHA_LINUX_X64: "specdraw-cli-x86_64-unknown-linux-gnu.tar.gz",
  SHA_CASK_ARM64: "SpecDraw-aarch64-apple-darwin.dmg",
  SHA_CASK_X64: "SpecDraw-x86_64-apple-darwin.dmg",
};

function parseArgs(argv) {
  let version = "";
  let checksumsPath = "";
  let outDir = "";
  let downloadBaseUrl = "";

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--version") {
      version = (argv[++i] || "").replace(/^v/, "").trim();
    } else if (arg === "--checksums") {
      checksumsPath = (argv[++i] || "").trim();
    } else if (arg === "--out-dir") {
      outDir = (argv[++i] || "").trim();
    } else if (arg === "--download-base-url") {
      downloadBaseUrl = (argv[++i] || "").replace(/\/+$/, "").trim();
    } else if (arg === "-h" || arg === "--help") {
      console.log(
        "Usage: node scripts/render-homebrew.mjs --version <SEMVER> --checksums <SHA256SUMS.txt> --out-dir <DIR> [--download-base-url <URL>]",
      );
      process.exit(0);
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }

  if (!/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(version)) {
    throw new Error(`Invalid --version '${version}'; expected semver like 0.13.0`);
  }
  if (!checksumsPath) {
    throw new Error("--checksums <SHA256SUMS.txt> is required");
  }
  if (!outDir) {
    throw new Error("--out-dir <DIR> is required");
  }
  if (!downloadBaseUrl) {
    downloadBaseUrl = `https://dl.specdraw.dev/releases/v${version}`;
  }
  if (!/^https:\/\//.test(downloadBaseUrl)) {
    throw new Error(`Invalid --download-base-url '${downloadBaseUrl}'; expected https:// URL`);
  }
  return { version, checksumsPath, outDir, downloadBaseUrl };
}

function parseChecksums(content) {
  const map = new Map();
  for (const rawLine of content.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) continue;
    const match = line.match(/^([0-9a-fA-F]{64})\s+\*?(.+)$/);
    if (!match) continue;
    const digest = match[1].toLowerCase();
    const filename = path.basename(match[2].trim());
    map.set(filename, digest);
  }
  return map;
}

function renderTemplate(templatePath, replacements) {
  let out = fs.readFileSync(templatePath, "utf8");
  for (const [key, value] of Object.entries(replacements)) {
    out = out.replaceAll(`{{${key}}}`, value);
  }
  const leftover = out.match(/\{\{[A-Z0-9_]+\}\}/);
  if (leftover) {
    throw new Error(`Unreplaced placeholder ${leftover[0]} in ${templatePath}`);
  }
  return out;
}

function main() {
  const { version, checksumsPath, outDir, downloadBaseUrl } = parseArgs(process.argv.slice(2));
  const checksumText = fs.readFileSync(checksumsPath, "utf8");
  const digests = parseChecksums(checksumText);

  const replacements = {
    VERSION: version,
    DOWNLOAD_BASE_URL: downloadBaseUrl,
  };
  for (const [token, assetName] of Object.entries(REQUIRED_ASSETS)) {
    const digest = digests.get(assetName);
    if (!digest) {
      throw new Error(`Missing SHA-256 entry for '${assetName}' in ${checksumsPath}`);
    }
    replacements[token] = digest;
  }

  const formulaDir = path.join(outDir, "Formula");
  const caskDir = path.join(outDir, "Casks");
  fs.mkdirSync(formulaDir, { recursive: true });
  fs.mkdirSync(caskDir, { recursive: true });

  const formulaOut = path.join(formulaDir, "specdraw.rb");
  const caskOut = path.join(caskDir, "specdraw.rb");

  fs.writeFileSync(
    formulaOut,
    renderTemplate(path.join(ROOT, "packaging", "homebrew", "specdraw.rb.tmpl"), replacements),
    "utf8",
  );
  fs.writeFileSync(
    caskOut,
    renderTemplate(path.join(ROOT, "packaging", "homebrew", "specdraw-studio.rb.tmpl"), replacements),
    "utf8",
  );

  console.log(`Rendered Homebrew Formula: ${formulaOut}`);
  console.log(`Rendered Homebrew Cask:    ${caskOut}`);
}

try {
  main();
} catch (err) {
  console.error(`error: ${err.message}`);
  process.exit(1);
}
