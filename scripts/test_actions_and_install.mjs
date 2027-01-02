import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, "..");

function run(cmd, args, opts = {}) {
  return execFileSync(cmd, args, {
    cwd: ROOT,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
    ...opts,
  });
}

function testShellSyntax() {
  run("bash", ["-n", "scripts/install-local.sh"]);
  run("bash", ["-n", "scripts/package-studio-macos.sh"]);
  run("bash", ["-n", "scripts/package-studio-linux.sh"]);
  run("bash", ["-n", "scripts/publish-open-vsx.sh"]);
  run("sh", ["-n", "scripts/install.sh"]);
}

function testActionManifests() {
  const actions = [
    {
      rel: ".github/actions/setup-specdraw/action.yml",
      requiredInputs: ["version", "install-dir", "verify-checksum", "repo"],
      requiredOutputs: ["bin-path", "version"],
    },
    {
      rel: ".github/actions/md-check/action.yml",
      requiredInputs: [
        "paths",
        "version",
        "skip-setup",
        "strict",
        "themes",
        "embed",
        "out-dir",
      ],
      requiredOutputs: ["report-path"],
    },
    {
      rel: ".github/actions/pr-diff/action.yml",
      requiredInputs: [
        "range",
        "paths",
        "theme",
        "render-svg-dir",
        "comment-pr",
        "comment-marker",
        "fail-on-breaking",
        "check-rules",
        "fail-on-rule-violations",
        "version",
        "skip-setup",
      ],
      requiredOutputs: [
        "has-changes",
        "has-breaking",
        "has-rule-violations",
        "report-json-path",
        "report-md-path",
        "svg-dir",
      ],
    },
  ];

  for (const action of actions) {
    const abs = path.join(ROOT, action.rel);
    const content = fs.readFileSync(abs, "utf8");

    assert.match(content, /^name:\s+\S+/m, `${action.rel} missing name`);
    const descMatch = content.match(/^description:\s+(.+)$/m);
    assert.ok(descMatch, `${action.rel} missing description`);
    const descText = descMatch[1].trim().replace(/^['"]|['"]$/g, "");
    assert.ok(
      descText.length > 0 && descText.length < 125,
      `${action.rel} description must be < 125 chars for GitHub Marketplace (got ${descText.length})`,
    );
    const brandIcon = content.match(/^  icon:\s+(\S+)\s*$/m);
    const brandColor = content.match(/^  color:\s+(\S+)\s*$/m);
    assert.ok(brandIcon, `${action.rel} missing branding.icon`);
    assert.ok(
      brandColor &&
        [
          "white",
          "black",
          "yellow",
          "blue",
          "green",
          "orange",
          "red",
          "purple",
          "gray-dark",
        ].includes(brandColor[1]),
      `${action.rel} branding.color must be a valid GitHub Marketplace color`,
    );
    assert.match(content, /^\s+using:\s+composite\s*$/m, `${action.rel} must use composite`);

    for (const input of action.requiredInputs) {
      assert.match(
        content,
        new RegExp(`^  ${input}:\\s*$`, "m"),
        `${action.rel} missing input '${input}'`,
      );
    }
    for (const output of action.requiredOutputs) {
      assert.match(
        content,
        new RegExp(`^  ${output}:\\s*$`, "m"),
        `${action.rel} missing output '${output}'`,
      );
    }

    // Security invariant: never interpolate ${{ inputs.* }} directly inside shell run blocks.
    const runBlockMatches = content.matchAll(/run:\s*\|\n((?: {8,}.*\n|\n)*)/g);
    let blockCount = 0;
    for (const match of runBlockMatches) {
      blockCount += 1;
      const body = match[1];
      assert.doesNotMatch(
        body,
        /\$\{\{\s*inputs\./,
        `${action.rel} must pass inputs via env: instead of interpolating \${{ inputs.* }} directly in run:`,
      );
    }
    assert.ok(blockCount >= 2, `${action.rel} should define Unix and Windows steps`);

    // Verify referenced install scripts exist at the exact relative path from github.action_path.
    const actionDir = path.dirname(abs);
    assert.ok(
      fs.existsSync(path.resolve(actionDir, "../../../scripts/install.sh")),
      `${action.rel} relative install.sh target missing`,
    );
    assert.ok(
      fs.existsSync(path.resolve(actionDir, "../../../scripts/install.ps1")),
      `${action.rel} relative install.ps1 target missing`,
    );

    // Optional strict YAML parser check when ruby is present (standard on macOS & Ubuntu).
    try {
      run("ruby", ["--disable-gems", "-ryaml", "-e", "YAML.load_file(ARGV[0])", abs]);
    } catch (err) {
      if (err.code !== "ENOENT") {
        throw new Error(`YAML parse failed for ${action.rel}: ${err.stderr || err.message}`);
      }
    }

    if (action.rel.includes("pr-diff")) {
      assert.match(
        content,
        /<!-- specdraw-pr-diff -->/,
        "pr-diff action must embed idempotent hidden HTML comment marker",
      );
      assert.match(
        content,
        /skipping PR comment/i,
        "pr-diff action must silently skip posting a new comment on zero changes",
      );
      assert.match(
        content,
        /PATCH/,
        "pr-diff action must update existing sticky PR comment via PATCH",
      );
    }
  }
}

function testInstallShDryRunMatrix() {
  const cases = [
    { os: "Darwin", arch: "arm64", expected: "aarch64-apple-darwin" },
    { os: "Darwin", arch: "x86_64", expected: "x86_64-apple-darwin" },
    { os: "Linux", arch: "x86_64", expected: "x86_64-unknown-linux-gnu" },
    { os: "Linux", arch: "aarch64", expected: "aarch64-unknown-linux-gnu" },
  ];

  for (const tc of cases) {
    // Default mirror is Cloudflare R2 (`https://dl.specdraw.dev`) with GitHub Releases fallback.
    const out = run("sh", ["scripts/install.sh", "--version", "v0.13.1", "--dry-run"], {
      env: {
        ...process.env,
        SPECDRAW_TEST_OS: tc.os,
        SPECDRAW_TEST_ARCH: tc.arch,
        SPECDRAW_MIRROR: "",
        SPECDRAW_REPO: "",
      },
    });
    assert.match(out, new RegExp(`^target=${tc.expected}$`, "m"));
    assert.match(out, /^mirror=r2$/m);
    assert.match(
      out,
      new RegExp(
        `^archive_url=https://dl\\.specdraw\\.dev/releases/v0\\.13\\.1/specdraw-cli-${tc.expected}\\.tar\\.gz$`,
        "m",
      ),
    );
    assert.match(
      out,
      new RegExp(
        `^fallback_archive_url=https://github\\.com/specdraw/specdraw/releases/download/v0\\.13\\.1/specdraw-cli-${tc.expected}\\.tar\\.gz$`,
        "m",
      ),
    );
    assert.match(
      out,
      /^checksum_url=https:\/\/dl\.specdraw\.dev\/releases\/v0\.13\.1\/SHA256SUMS\.txt$/m,
    );
    assert.match(out, /^verify_checksum=1$/m);
  }

  // Latest version resolves cleanly against R2 `/releases/latest/`.
  const latestOut = run("sh", ["scripts/install.sh", "--dry-run"], {
    env: {
      ...process.env,
      SPECDRAW_TEST_OS: "Darwin",
      SPECDRAW_TEST_ARCH: "arm64",
      SPECDRAW_MIRROR: "",
      SPECDRAW_REPO: "",
    },
  });
  assert.match(
    latestOut,
    /^archive_url=https:\/\/dl\.specdraw\.dev\/releases\/latest\/specdraw-cli-aarch64-apple-darwin\.tar\.gz$/m,
  );
  assert.match(
    latestOut,
    /^fallback_archive_url=https:\/\/github\.com\/specdraw\/specdraw\/releases\/latest\/download\/specdraw-cli-aarch64-apple-darwin\.tar\.gz$/m,
  );

  // Explicit `--mirror github` routes directly to GitHub Releases.
  const ghOut = run("sh", ["scripts/install.sh", "--version", "v0.13.1", "--mirror", "github", "--dry-run"], {
    env: {
      ...process.env,
      SPECDRAW_TEST_OS: "Linux",
      SPECDRAW_TEST_ARCH: "x86_64",
      SPECDRAW_MIRROR: "",
      SPECDRAW_REPO: "",
    },
  });
  assert.match(ghOut, /^mirror=github$/m);
  assert.match(
    ghOut,
    /^archive_url=https:\/\/github\.com\/specdraw\/specdraw\/releases\/download\/v0\.13\.1\/specdraw-cli-x86_64-unknown-linux-gnu\.tar\.gz$/m,
  );

  // Custom fork SPECDRAW_REPO automatically defaults to `github` mirror instead of R2.
  const forkOut = run("sh", ["scripts/install.sh", "--version", "v0.13.1", "--dry-run"], {
    env: {
      ...process.env,
      SPECDRAW_TEST_OS: "Linux",
      SPECDRAW_TEST_ARCH: "x86_64",
      SPECDRAW_MIRROR: "",
      SPECDRAW_REPO: "example-org/specdraw",
    },
  });
  assert.match(forkOut, /^mirror=github$/m);
  assert.match(
    forkOut,
    /^archive_url=https:\/\/github\.com\/example-org\/specdraw\/releases\/download\/v0\.13\.1\/specdraw-cli-x86_64-unknown-linux-gnu\.tar\.gz$/m,
  );

  // Reverse test: invalid mirror must fail fast.
  assert.throws(
    () => run("sh", ["scripts/install.sh", "--mirror", "invalid", "--dry-run"]),
    /unsupported mirror/,
  );

  // Verify Windows PowerShell installer mirrors the same R2 + GitHub fallback contract.
  const ps1 = fs.readFileSync(path.join(ROOT, "scripts", "install.ps1"), "utf8");
  assert.match(ps1, /https:\/\/dl\.specdraw\.dev/);
  assert.match(ps1, /SPECDRAW_MIRROR/);
  assert.match(ps1, /FallbackBaseUrl/);
  assert.match(ps1, /SHA256SUMS\.txt/);
}

function testInstallLocalMcpRegistration() {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "specdraw-mcp-test-"));
  try {
    const freshConfig = path.join(tmpDir, "nested", "mcp_config.json");

    // 1. Dry-run prints plan and never touches disk.
    const dryOut = run("bash", [
      "scripts/install-local.sh",
      "--mcp-only",
      "--mcp-config",
      freshConfig,
      "--bin-dir",
      "/opt/specdraw/bin",
      "--dry-run",
    ]);
    assert.match(dryOut, /register_mcp=1 -> /);
    assert.match(dryOut, /command=\/opt\/specdraw\/bin\/specdraw args=\["mcp"\]/);
    assert.equal(fs.existsSync(freshConfig), false, "dry-run must not create config file");

    // 2. Fresh registration creates parent dir and valid JSON config.
    run("bash", [
      "scripts/install-local.sh",
      "--mcp-only",
      "--mcp-config",
      freshConfig,
      "--bin-dir",
      "/opt/specdraw/bin",
    ]);
    const parsedFresh = JSON.parse(fs.readFileSync(freshConfig, "utf8"));
    assert.deepEqual(parsedFresh, {
      mcpServers: {
        specdraw: {
          command: "/opt/specdraw/bin/specdraw",
          args: ["mcp"],
          disabled: false,
        },
      },
    });

    // 3. Merging into existing config preserves sibling servers and creates .bak backup.
    const existingConfig = path.join(tmpDir, "existing_mcp.json");
    const original = {
      mcpServers: {
        playwright: {
          command: "npx",
          args: ["-y", "@playwright/mcp@latest"],
          disabled: false,
        },
      },
      extraSetting: true,
    };
    fs.writeFileSync(existingConfig, JSON.stringify(original, null, 2) + "\n", "utf8");

    const mergeOut = run("bash", [
      "scripts/install-local.sh",
      "--mcp-only",
      "--mcp-config",
      existingConfig,
      "--bin-dir",
      "/usr/local/bin",
    ]);
    assert.match(mergeOut, /Backed up existing MCP config/);
    assert.ok(fs.existsSync(`${existingConfig}.bak`), "backup file must be created on update");
    assert.deepEqual(JSON.parse(fs.readFileSync(`${existingConfig}.bak`, "utf8")), original);

    const parsedMerged = JSON.parse(fs.readFileSync(existingConfig, "utf8"));
    assert.equal(parsedMerged.extraSetting, true);
    assert.deepEqual(parsedMerged.mcpServers.playwright, original.mcpServers.playwright);
    assert.deepEqual(parsedMerged.mcpServers.specdraw, {
      command: "/usr/local/bin/specdraw",
      args: ["mcp"],
      disabled: false,
    });

    // 4. Re-running with identical config is strictly idempotent (no overwrite).
    const beforeMtime = fs.statSync(existingConfig).mtimeMs;
    const idemOut = run("bash", [
      "scripts/install-local.sh",
      "--mcp-only",
      "--mcp-config",
      existingConfig,
      "--bin-dir",
      "/usr/local/bin",
    ]);
    assert.match(idemOut, /already up to date/);
    assert.equal(fs.statSync(existingConfig).mtimeMs, beforeMtime);

    // 5. Malformed JSON fails fast and never overwrites the broken file.
    const brokenConfig = path.join(tmpDir, "broken.json");
    fs.writeFileSync(brokenConfig, "{ not valid json", "utf8");
    assert.throws(
      () =>
        run("bash", [
          "scripts/install-local.sh",
          "--mcp-only",
          "--mcp-config",
          brokenConfig,
        ]),
      /failed to parse existing MCP config/,
    );
    assert.equal(fs.readFileSync(brokenConfig, "utf8"), "{ not valid json");
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

testShellSyntax();
testActionManifests();
testStandaloneMarketplaceActions();
testMcpRegistryAndDirectoryManifests();
testInstallShDryRunMatrix();
testInstallLocalMcpRegistration();
testHomebrewTemplatesAndReleaseWorkflow();
testPublishOpenVsxScript();
testDesktopFileAssociationsAndMimePackaging();
console.log(
  "PASS: GitHub Composite & Marketplace Actions, MCP Registry manifests, Homebrew templates, desktop file associations & install-local.sh tests",
);

function testHomebrewTemplatesAndReleaseWorkflow() {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "specdraw-homebrew-test-"));
  try {
    const checksums = path.join(tmpDir, "SHA256SUMS.txt");
    const outDir = path.join(tmpDir, "out");
    const assets = [
      ["specdraw-cli-aarch64-apple-darwin.tar.gz", "1".repeat(64)],
      ["specdraw-cli-x86_64-apple-darwin.tar.gz", "2".repeat(64)],
      ["specdraw-cli-aarch64-unknown-linux-gnu.tar.gz", "3".repeat(64)],
      ["specdraw-cli-x86_64-unknown-linux-gnu.tar.gz", "4".repeat(64)],
      ["SpecDraw-aarch64-apple-darwin.dmg", "5".repeat(64)],
      ["SpecDraw-x86_64-apple-darwin.dmg", "6".repeat(64)],
    ];
    fs.writeFileSync(
      checksums,
      assets.map(([name, sha]) => `${sha}  ${name}`).join("\n") + "\n",
      "utf8",
    );

    run("node", [
      "scripts/render-homebrew.mjs",
      "--version",
      "0.13.0",
      "--checksums",
      checksums,
      "--out-dir",
      outDir,
    ]);

    const formulaPath = path.join(outDir, "Formula", "specdraw.rb");
    const caskPath = path.join(outDir, "Casks", "specdraw.rb");
    const formula = fs.readFileSync(formulaPath, "utf8");
    const cask = fs.readFileSync(caskPath, "utf8");

    assert.doesNotMatch(formula, /\{\{[A-Z0-9_]+\}\}/, "Formula has unreplaced placeholders");
    assert.doesNotMatch(cask, /\{\{[A-Z0-9_]+\}\}/, "Cask has unreplaced placeholders");
    assert.match(formula, /homepage "https:\/\/specdraw\.dev"/);
    assert.match(formula, /version "0\.13\.0"/);
    assert.match(formula, /license "MIT"/);
    assert.match(formula, /https:\/\/dl\.specdraw\.dev\/releases\/v0\.13\.0\/specdraw-cli-aarch64-apple-darwin\.tar\.gz/);
    assert.match(formula, new RegExp("1".repeat(64)));
    assert.match(formula, new RegExp("4".repeat(64)));
    assert.match(cask, /homepage "https:\/\/specdraw\.dev"/);
    assert.match(cask, /version "0\.13\.0"/);
    assert.match(cask, /https:\/\/dl\.specdraw\.dev\/releases\/v0\.13\.0\/SpecDraw-#\{arch\}-apple-darwin\.dmg/);
    assert.match(cask, /dev\.specdraw\.app\.plist/);
    assert.match(cask, /dev\.specdraw\.app\.savedState/);
    assert.doesNotMatch(cask, /dev\.specdraw\.studio/, "Cask zap must match dev.specdraw.app bundle ID");
    assert.match(cask, new RegExp("5".repeat(64)));
    assert.match(cask, new RegExp("6".repeat(64)));

    // Verify custom --download-base-url override works (e.g., GitHub Releases fallback).
    const ghOutDir = path.join(tmpDir, "out-gh");
    run("node", [
      "scripts/render-homebrew.mjs",
      "--version",
      "0.13.0",
      "--checksums",
      checksums,
      "--download-base-url",
      "https://github.com/specdraw/specdraw/releases/download/v0.13.0",
      "--out-dir",
      ghOutDir,
    ]);
    assert.match(
      fs.readFileSync(path.join(ghOutDir, "Formula", "specdraw.rb"), "utf8"),
      /https:\/\/github\.com\/specdraw\/specdraw\/releases\/download\/v0\.13\.0\/specdraw-cli-aarch64-apple-darwin\.tar\.gz/,
    );

    // Syntax check rendered Ruby files & release.yml when ruby is installed.
    try {
      run("ruby", ["-c", formulaPath]);
      run("ruby", ["-c", caskPath]);
      run("ruby", [
        "--disable-gems",
        "-ryaml",
        "-e",
        "YAML.load_file(ARGV[0])",
        path.join(ROOT, ".github", "workflows", "release.yml"),
      ]);
    } catch (err) {
      if (err.code !== "ENOENT") {
        throw new Error(`Ruby validation failed: ${err.stderr || err.message}`);
      }
    }

    // Reverse check: missing asset checksum must fail fast.
    const incompleteChecksums = path.join(tmpDir, "MISSING_SHA256SUMS.txt");
    fs.writeFileSync(
      incompleteChecksums,
      `${"a".repeat(64)}  specdraw-cli-aarch64-apple-darwin.tar.gz\n`,
      "utf8",
    );
    assert.throws(
      () =>
        run("node", [
          "scripts/render-homebrew.mjs",
          "--version",
          "0.13.0",
          "--checksums",
          incompleteChecksums,
          "--out-dir",
          path.join(tmpDir, "bad-out"),
        ]),
      /Missing SHA-256 entry/,
    );

    // Verify macOS packager supports Developer ID Hardened Runtime signing & matches Bundle ID.
    const macPackager = fs.readFileSync(
      path.join(ROOT, "scripts", "package-studio-macos.sh"),
      "utf8",
    );
    assert.match(macPackager, /BUNDLE_ID="dev\.specdraw\.app"/);
    assert.match(macPackager, /--sign-identity/);
    assert.match(macPackager, /--options runtime --timestamp/);
    assert.match(macPackager, /codesign --verify --deep --strict/);

    // Verify release.yml secret-gated Apple notarization, R2 mirror, OIDC marketplace & Homebrew tap jobs.
    const releaseYml = fs.readFileSync(
      path.join(ROOT, ".github", "workflows", "release.yml"),
      "utf8",
    );
    for (const secretName of [
      "APPLE_CERTIFICATE",
      "APPLE_CERTIFICATE_PASSWORD",
      "APPLE_SIGNING_IDENTITY",
      "KEYCHAIN_PASSWORD",
      "APPLE_API_KEY",
      "APPLE_API_KEY_P8",
      "APPLE_API_ISSUER",
      "CLOUDFLARE_ACCOUNT_ID",
      "R2_ACCESS_KEY_ID",
      "R2_SECRET_ACCESS_KEY",
      "VSCE_PAT",
      "OVSX_PAT",
      "HOMEBREW_TAP_TOKEN",
    ]) {
      assert.ok(releaseYml.includes(secretName), `release.yml missing secret reference ${secretName}`);
    }
    assert.match(releaseYml, /xcrun notarytool submit/);
    assert.match(releaseYml, /xcrun stapler staple/);
    assert.match(releaseYml, /spctl --assess/);
    assert.match(releaseYml, /sync-r2-releases:/);
    assert.match(releaseYml, /AWS_REQUEST_CHECKSUM_CALCULATION:\s+when_required/);
    assert.match(releaseYml, /releases\/latest\/version\.txt/);
    assert.doesNotMatch(
      releaseYml,
      /^\s+publish-vscode-extensions:/m,
      "VS Marketplace and Open VSX must be separate jobs so single-side failures can be re-run safely",
    );
    assert.match(releaseYml, /^\s+publish-vs-marketplace:/m);
    assert.match(releaseYml, /^\s+publish-open-vsx:/m);
    assert.match(releaseYml, /OVSX_TRUSTED_PUBLISHING/);
    assert.match(releaseYml, /bash scripts\/publish-open-vsx\.sh/);
    assert.match(releaseYml, /id-token:\s+write/);
    assert.match(releaseYml, /--oidc/);
    assert.match(releaseYml, /update-homebrew-tap:[\s\S]*?needs:\s*\[publish-release,\s*sync-r2-releases\]/);
    assert.match(releaseYml, /sync-marketplace-actions:/);
    assert.ok(
      releaseYml.includes("MARKETPLACE_ACTIONS_TOKEN"),
      "release.yml missing secret reference MARKETPLACE_ACTIONS_TOKEN",
    );
    try {
      run("ruby", [
        "--disable-gems",
        "-ryaml",
        "-e",
        "YAML.load_file(ARGV[0])",
        path.join(ROOT, ".github", "workflows", "release.yml"),
      ]);
    } catch (err) {
      if (err.code !== "ENOENT") {
        throw new Error(`release.yml YAML parse failed: ${err.stderr || err.message}`);
      }
    }
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

function testPublishOpenVsxScript() {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "specdraw-ovsx-test-"));
  try {
    const vsixPath = path.join(tmpDir, "specdraw-1.2.0.vsix");
    fs.writeFileSync(vsixPath, "dummy-vsix-payload");

    const fakeCurl = path.join(tmpDir, "fake-curl.sh");
    fs.writeFileSync(
      fakeCurl,
      `#!/usr/bin/env bash
set -euo pipefail
URL="\${@: -1}"
if [[ "\${URL}" == *"/details" ]]; then
  printf '%s' "\${FAKE_NS_CODE:-200}"
  exit 0
fi
COUNT_FILE="\${FAKE_CURL_COUNT_FILE:-}"
IDX=1
if [[ -n "\${COUNT_FILE}" ]]; then
  if [[ -f "\${COUNT_FILE}" ]]; then
    IDX=$(( $(cat "\${COUNT_FILE}") + 1 ))
  fi
  echo "\${IDX}" > "\${COUNT_FILE}"
fi
if [[ "\${IDX}" -ge 2 && -n "\${FAKE_VER_CODE_AFTER:-}" ]]; then
  printf '%s' "\${FAKE_VER_CODE_AFTER}"
else
  printf '%s' "\${FAKE_VER_CODE:-404}"
fi
`,
      { mode: 0o755 },
    );

    const fakeOvsx = path.join(tmpDir, "fake-ovsx.sh");
    fs.writeFileSync(
      fakeOvsx,
      `#!/usr/bin/env bash
set -euo pipefail
echo "$*" >> "\${FAKE_OVSX_LOG}"
COUNT=1
if [[ -f "\${FAKE_OVSX_COUNT}" ]]; then
  COUNT=$(( $(cat "\${FAKE_OVSX_COUNT}") + 1 ))
fi
echo "\${COUNT}" > "\${FAKE_OVSX_COUNT}"

case "\${FAKE_OVSX_MODE}" in
  succeed)
    echo "Published specdraw.specdraw v1.2.0"
    exit 0
    ;;
  transient-then-ok)
    if [[ "\${COUNT}" -lt 3 ]]; then
      echo "Could not check the size limit for specdraw.specdraw at https://open-vsx.org (Invalid access token.). Publishing anyway..."
      echo "The server responded with status 503: Service Unavailable" >&2
      exit 1
    fi
    echo "Published specdraw.specdraw v1.2.0"
    exit 0
    ;;
  always-503)
    echo "The server responded with status 503: Service Unavailable" >&2
    exit 1
    ;;
  permanent-auth)
    echo "Invalid access token." >&2
    exit 1
    ;;
  *)
    echo "Unknown mode" >&2
    exit 9
    ;;
esac
`,
      { mode: 0o755 },
    );

    const runCase = (name, extraEnv, extraArgs = []) => {
      const caseDir = path.join(tmpDir, name);
      fs.mkdirSync(caseDir, { recursive: true });
      const ovsxLog = path.join(caseDir, "ovsx.log");
      const ovsxCount = path.join(caseDir, "ovsx.count");
      const curlCount = path.join(caseDir, "curl.count");
      const env = {
        ...process.env,
        OVSX_PAT: "",
        OVSX_TRUSTED_PUBLISHING: "",
        OVSX_RETRY_BASE_SECONDS: "0",
        OVSX_MAX_ATTEMPTS: "3",
        OVSX_BIN: fakeOvsx,
        CURL_BIN: fakeCurl,
        FAKE_OVSX_LOG: ovsxLog,
        FAKE_OVSX_COUNT: ovsxCount,
        FAKE_CURL_COUNT_FILE: curlCount,
        FAKE_VER_CODE: "404",
        FAKE_VER_CODE_AFTER: "",
        FAKE_NS_CODE: "200",
        FAKE_OVSX_MODE: "succeed",
        ...extraEnv,
      };
      const output = run(
        "bash",
        ["scripts/publish-open-vsx.sh", "--vsix", vsixPath, ...extraArgs],
        { env },
      );
      const attempts = fs.existsSync(ovsxCount)
        ? Number(fs.readFileSync(ovsxCount, "utf8").trim())
        : 0;
      const calls = fs.existsSync(ovsxLog)
        ? fs.readFileSync(ovsxLog, "utf8").trim().split("\n").filter(Boolean)
        : [];
      return { output, attempts, calls };
    };

    // 1. Missing credentials skips cleanly without invoking ovsx.
    const skipped = runCase("no-creds", {});
    assert.match(skipped.output, /skipping Open VSX publish/);
    assert.equal(skipped.attempts, 0);

    // 2. Idempotent skip when version is already live on Open VSX (HTTP 200).
    const alreadyLive = runCase("already-live", {
      OVSX_PAT: "pat-live",
      FAKE_VER_CODE: "200",
    });
    assert.match(alreadyLive.output, /already published on Open VSX/);
    assert.equal(alreadyLive.attempts, 0);

    // 3. Transient 503 (+ preflight Invalid access token warning) retries and succeeds on attempt 3.
    const recovered = runCase("transient-ok", {
      OVSX_PAT: "pat-retry",
      FAKE_OVSX_MODE: "transient-then-ok",
    });
    assert.equal(recovered.attempts, 3);
    assert.match(recovered.output, /retrying in 0s/);
    assert.match(recovered.calls[0], /^publish .*specdraw-1\.2\.0\.vsix --pat pat-retry$/);

    // 4. Exhausted transient 503 fails after exactly 3 attempts (negative check).
    const exhaustedDir = path.join(tmpDir, "exhausted-503");
    fs.mkdirSync(exhaustedDir, { recursive: true });
    const exhaustedCount = path.join(exhaustedDir, "ovsx.count");
    assert.throws(
      () =>
        run("bash", ["scripts/publish-open-vsx.sh", "--vsix", vsixPath, "--version", "v1.2.0"], {
          env: {
            ...process.env,
            OVSX_PAT: "pat-503",
            OVSX_TRUSTED_PUBLISHING: "",
            OVSX_RETRY_BASE_SECONDS: "0",
            OVSX_MAX_ATTEMPTS: "3",
            OVSX_BIN: fakeOvsx,
            CURL_BIN: fakeCurl,
            FAKE_OVSX_LOG: path.join(exhaustedDir, "ovsx.log"),
            FAKE_OVSX_COUNT: exhaustedCount,
            FAKE_VER_CODE: "404",
            FAKE_NS_CODE: "200",
            FAKE_OVSX_MODE: "always-503",
          },
        }),
    );
    assert.equal(Number(fs.readFileSync(exhaustedCount, "utf8").trim()), 3);

    // 5. Permanent auth error (no 5xx/429/network error) fails fast on attempt 1 without retrying.
    const permDir = path.join(tmpDir, "perm-auth");
    fs.mkdirSync(permDir, { recursive: true });
    const permCount = path.join(permDir, "ovsx.count");
    assert.throws(
      () =>
        run("bash", ["scripts/publish-open-vsx.sh", "--vsix", vsixPath], {
          env: {
            ...process.env,
            OVSX_PAT: "bad-pat",
            OVSX_TRUSTED_PUBLISHING: "",
            OVSX_RETRY_BASE_SECONDS: "0",
            OVSX_MAX_ATTEMPTS: "3",
            OVSX_BIN: fakeOvsx,
            CURL_BIN: fakeCurl,
            FAKE_OVSX_LOG: path.join(permDir, "ovsx.log"),
            FAKE_OVSX_COUNT: permCount,
            FAKE_VER_CODE: "404",
            FAKE_NS_CODE: "200",
            FAKE_OVSX_MODE: "permanent-auth",
          },
        }),
    );
    assert.equal(Number(fs.readFileSync(permCount, "utf8").trim()), 1);

    // 6. Upload landed server-side despite non-zero exit (post-check returns 200) -> succeeds in 1 attempt.
    const landed = runCase("post-check-200", {
      OVSX_PAT: "pat-landed",
      FAKE_OVSX_MODE: "always-503",
      FAKE_VER_CODE: "404",
      FAKE_VER_CODE_AFTER: "200",
    });
    assert.equal(landed.attempts, 1);
    assert.match(landed.output, /now visible on Open VSX/);

    // 7. OIDC Trusted Publishing mode passes --trusted-publishing and skips create-namespace.
    const oidc = runCase("oidc-mode", {
      OVSX_TRUSTED_PUBLISHING: "true",
      FAKE_NS_CODE: "404",
    });
    assert.equal(oidc.attempts, 1);
    assert.equal(oidc.calls.length, 1);
    assert.match(oidc.calls[0], /^publish .*specdraw-1\.2\.0\.vsix --trusted-publishing$/);

    // 8. Missing .vsix file fails fast (negative check).
    assert.throws(
      () =>
        run("bash", [
          "scripts/publish-open-vsx.sh",
          "--vsix",
          path.join(tmpDir, "missing.vsix"),
        ]),
      /existing \.vsix file/,
    );
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

function testDesktopFileAssociationsAndMimePackaging() {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "specdraw-file-assoc-test-"));
  try {
    const dummyBin = path.join(tmpDir, "specdraw-studio-dummy");
    fs.writeFileSync(dummyBin, "#!/bin/sh\nexit 0\n", { mode: 0o755 });

    // 1. Static & live macOS Info.plist UTI / LSHandlerRank verification.
    const macScript = fs.readFileSync(
      path.join(ROOT, "scripts", "package-studio-macos.sh"),
      "utf8",
    );
    assert.match(macScript, /<key>UTExportedTypeDeclarations<\/key>/);
    assert.match(macScript, /<string>dev\.specdraw\.diagram<\/string>/);
    assert.match(macScript, /<key>LSHandlerRank<\/key>/);

    if (process.platform === "darwin") {
      const macOut = path.join(tmpDir, "mac-out");
      run("bash", [
        "scripts/package-studio-macos.sh",
        "--binary",
        dummyBin,
        "--target",
        "aarch64-apple-darwin",
        "--version",
        "1.0.1",
        "--out-dir",
        macOut,
        "--skip-dmg",
      ]);
      const plistPath = path.join(macOut, "SpecDraw.app", "Contents", "Info.plist");
      const plistJson = JSON.parse(run("plutil", ["-convert", "json", "-o", "-", plistPath]));

      const exported = plistJson.UTExportedTypeDeclarations;
      assert.ok(Array.isArray(exported) && exported.length >= 1, "missing UTExportedTypeDeclarations");
      const specUti = exported.find((u) => u.UTTypeIdentifier === "dev.specdraw.diagram");
      assert.ok(specUti, "missing dev.specdraw.diagram UTI declaration");
      assert.ok(
        specUti.UTTypeConformsTo.includes("public.yaml") &&
          specUti.UTTypeConformsTo.includes("public.plain-text"),
        "dev.specdraw.diagram must conform to public.yaml and public.plain-text for Quick Look",
      );
      assert.deepEqual(specUti.UTTypeTagSpecification["public.filename-extension"], ["specdraw"]);
      assert.deepEqual(specUti.UTTypeTagSpecification["public.mime-type"], [
        "application/x-specdraw",
      ]);

      const docTypes = plistJson.CFBundleDocumentTypes;
      assert.ok(Array.isArray(docTypes) && docTypes.length >= 4, "expected >= 4 CFBundleDocumentTypes");
      const ownerEntries = docTypes.filter((d) => d.LSHandlerRank === "Owner");
      assert.equal(ownerEntries.length, 1, "only the exclusive .specdraw type may claim Owner rank");
      assert.deepEqual(ownerEntries[0].CFBundleTypeExtensions, ["specdraw"]);
      assert.deepEqual(ownerEntries[0].LSItemContentTypes, ["dev.specdraw.diagram"]);

      for (const genericExt of ["yaml", "yml", "json", "mmd", "mermaid"]) {
        const ownersForGeneric = docTypes.filter(
          (d) =>
            Array.isArray(d.CFBundleTypeExtensions) &&
            d.CFBundleTypeExtensions.includes(genericExt),
        );
        assert.ok(ownersForGeneric.length >= 1, `missing document type for .${genericExt}`);
        for (const entry of ownersForGeneric) {
          assert.equal(
            entry.LSHandlerRank,
            "Alternate",
            `generic extension .${genericExt} MUST use LSHandlerRank=Alternate to never hijack default editors`,
          );
        }
      }
    }

    // 2. Live Linux archive & shared-mime-info verification.
    const linuxOut = path.join(tmpDir, "linux-out");
    run("bash", [
      "scripts/package-studio-linux.sh",
      "--binary",
      dummyBin,
      "--target",
      "x86_64-unknown-linux-gnu",
      "--out-dir",
      linuxOut,
    ]);
    const archivePath = path.join(linuxOut, "SpecDraw-x86_64-unknown-linux-gnu.tar.gz");
    const entries = run("tar", ["-tzf", archivePath]);
    assert.match(entries, /specdraw-mime\.xml/);
    assert.match(entries, /specdraw\.desktop/);

    const mimeXml = run("tar", [
      "-xOf",
      archivePath,
      "SpecDraw-x86_64-unknown-linux-gnu/specdraw-mime.xml",
    ]);
    assert.match(mimeXml, /<mime-type type="application\/x-specdraw">/);
    assert.match(mimeXml, /<sub-class-of type="application\/yaml"\/>/);
    assert.match(mimeXml, /<sub-class-of type="text\/plain"\/>/);
    assert.match(mimeXml, /<glob pattern="\*\.specdraw" weight="60"\/>/);
    assert.match(mimeXml, /<glob pattern="\*\.specdraw\.yaml" weight="60"\/>/);
    assert.match(mimeXml, /<glob pattern="\*\.specdraw\.yml" weight="60"\/>/);
    assert.match(mimeXml, /<glob pattern="\*\.specdraw\.json" weight="60"\/>/);
    assert.doesNotMatch(
      mimeXml,
      /<glob pattern="\*\.ya?ml"/,
      "Linux shared-mime-info must never hijack generic *.yaml/*.yml",
    );
    assert.doesNotMatch(
      mimeXml,
      /<glob pattern="\*\.json"/,
      "Linux shared-mime-info must never hijack generic *.json",
    );

    const desktopEntry = run("tar", [
      "-xOf",
      archivePath,
      "SpecDraw-x86_64-unknown-linux-gnu/specdraw.desktop",
    ]);
    assert.match(desktopEntry, /^Exec=specdraw-desktop %f$/m);
    assert.match(desktopEntry, /^MimeType=application\/x-specdraw;/m);

    // 3. install-local.sh Linux desktop installer uses valid icon-256.png & registers MIME XML.
    const installLocal = fs.readFileSync(path.join(ROOT, "scripts", "install-local.sh"), "utf8");
    assert.doesNotMatch(installLocal, /app-icon-256\.png/);
    assert.match(installLocal, /assets\/icons\/icon-256\.png/);
    assert.match(installLocal, /mime\/packages/);
    assert.match(installLocal, /\$\{MIME_DIR\}\/specdraw\.xml/);
    assert.match(installLocal, /application\/x-specdraw/);
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

function testStandaloneMarketplaceActions() {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "specdraw-marketplace-test-"));
  try {
    const outDir = path.join(tmpDir, "actions");
    run("node", [
      "scripts/render-marketplace-actions.mjs",
      "--version",
      "1.2.0",
      "--out-dir",
      outDir,
    ]);

    for (const repoDir of ["pr-diff-action", "md-check-action", "setup-specdraw"]) {
      const rootDir = path.join(outDir, repoDir);
      const manifestPath = path.join(rootDir, "action.yml");
      const shPath = path.join(rootDir, "scripts", "install.sh");
      const ps1Path = path.join(rootDir, "scripts", "install.ps1");
      const readmePath = path.join(rootDir, "README.md");

      for (const reqFile of [
        manifestPath,
        shPath,
        ps1Path,
        readmePath,
        path.join(rootDir, "LICENSE"),
        path.join(rootDir, "THIRD_PARTY_NOTICES.md"),
      ]) {
        assert.ok(fs.existsSync(reqFile), `missing required standalone file ${reqFile}`);
      }
      assert.equal(
        fs.existsSync(path.join(rootDir, ".github")),
        false,
        `${repoDir} must not ship .github/workflows in standalone Marketplace repo`,
      );

      const manifest = fs.readFileSync(manifestPath, "utf8");
      assert.doesNotMatch(
        manifest,
        /\.\.\/\.\.\/\.\.\/scripts/,
        `${repoDir}/action.yml leaked monorepo-relative Unix script path`,
      );
      assert.doesNotMatch(
        manifest,
        /\.\.\\\.\.\\\.\.\\scripts/,
        `${repoDir}/action.yml leaked monorepo-relative Windows script path`,
      );
      assert.match(manifest, /"\$\{ACTION_PATH\}\/scripts\/install\.sh"/);
      assert.match(manifest, /Join-Path \$env:ACTION_PATH 'scripts\\install\.ps1'/);

      // Security invariant preserved after path rewrite.
      for (const match of manifest.matchAll(/run:\s*\|\n((?: {8,}.*\n|\n)*)/g)) {
        assert.doesNotMatch(match[1], /\$\{\{\s*inputs\./);
      }

      // Bundled install.sh runs cleanly right out of the standalone action root.
      const dryRun = run("sh", [shPath, "--version", "v1.2.0", "--dry-run"], {
        cwd: rootDir,
        env: {
          ...process.env,
          SPECDRAW_TEST_OS: "Linux",
          SPECDRAW_TEST_ARCH: "x86_64",
          SPECDRAW_MIRROR: "",
          SPECDRAW_REPO: "",
        },
      });
      assert.match(
        dryRun,
        /^archive_url=https:\/\/dl\.specdraw\.dev\/releases\/v1\.2\.0\/specdraw-cli-x86_64-unknown-linux-gnu\.tar\.gz$/m,
      );

      const readme = fs.readFileSync(readmePath, "utf8");
      assert.match(readme, new RegExp(`uses: specdraw/${repoDir}@v1`));

      try {
        run("ruby", ["--disable-gems", "-ryaml", "-e", "YAML.load_file(ARGV[0])", manifestPath]);
      } catch (err) {
        if (err.code !== "ENOENT") {
          throw new Error(`Standalone YAML parse failed for ${repoDir}: ${err.stderr || err.message}`);
        }
      }
    }

    // Reverse check: invalid semver must fail fast.
    assert.throws(
      () =>
        run("node", [
          "scripts/render-marketplace-actions.mjs",
          "--version",
          "latest",
          "--out-dir",
          path.join(tmpDir, "bad"),
        ]),
      /Invalid --version/,
    );
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

function testMcpRegistryAndDirectoryManifests() {
  const cargoToml = fs.readFileSync(path.join(ROOT, "Cargo.toml"), "utf8");
  const verMatch = cargoToml.match(/^\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"/m);
  assert.ok(verMatch, "could not extract workspace version from Cargo.toml");
  const workspaceVersion = verMatch[1];

  // 1. Official MCP Registry `server.json` (schema 2025-12-11 invariants).
  const serverJson = JSON.parse(fs.readFileSync(path.join(ROOT, "server.json"), "utf8"));
  assert.equal(
    serverJson.$schema,
    "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json",
  );
  assert.match(serverJson.name, /^[a-zA-Z0-9.-]+\/[a-zA-Z0-9._-]+$/);
  assert.equal(serverJson.name, "io.github.specdraw/specdraw");
  assert.equal(serverJson.version, workspaceVersion);
  assert.ok(
    typeof serverJson.description === "string" &&
      serverJson.description.length >= 1 &&
      serverJson.description.length <= 100,
    `server.json description must be 1..=100 chars (got ${serverJson.description?.length})`,
  );
  assert.equal(serverJson.websiteUrl, "https://specdraw.dev");
  assert.equal(serverJson.repository?.url, "https://github.com/specdraw/specdraw");
  assert.equal(serverJson.repository?.source, "github");
  assert.ok(
    Array.isArray(serverJson.icons) &&
      serverJson.icons.some((i) => i.mimeType === "image/png" && /^https:\/\//.test(i.src)),
    "server.json should include an HTTPS image/png icon for universal MCP client support",
  );

  assert.ok(Array.isArray(serverJson.packages) && serverJson.packages.length >= 1);
  const cargoPkg = serverJson.packages[0];
  assert.equal(cargoPkg.registryType, "cargo");
  assert.equal(cargoPkg.registryBaseUrl, "https://crates.io");
  assert.equal(cargoPkg.identifier, "specdraw-cli");
  assert.equal(cargoPkg.version, workspaceVersion);
  assert.equal(cargoPkg.transport?.type, "stdio");
  assert.equal(cargoPkg.packageArguments?.[0]?.type, "positional");
  assert.equal(cargoPkg.packageArguments?.[0]?.value, "mcp");
  const namedFlags = cargoPkg.packageArguments
    .filter((a) => a.type === "named")
    .map((a) => a.name);
  assert.deepEqual(namedFlags, ["--font-dir", "--icon-dir", "--config"]);

  // Crates.io strips HTML comments; verify visible `mcp-name:` token in crates/specdraw-cli/README.md.
  const cliReadme = fs.readFileSync(path.join(ROOT, "crates", "specdraw-cli", "README.md"), "utf8");
  const cliReadmeWithoutComments = cliReadme.replace(/<!--[\s\S]*?-->/g, "");
  assert.ok(
    cliReadmeWithoutComments.includes(`mcp-name: ${serverJson.name}`),
    `crates/specdraw-cli/README.md must visibly contain 'mcp-name: ${serverJson.name}' outside HTML comments`,
  );

  // 2. Glama ownership manifest `glama.json`.
  const glamaJson = JSON.parse(fs.readFileSync(path.join(ROOT, "glama.json"), "utf8"));
  assert.equal(glamaJson.$schema, "https://glama.ai/mcp/schemas/server.json");
  assert.ok(Array.isArray(glamaJson.maintainers) && glamaJson.maintainers.length >= 1);
  assert.equal(
    new Set(glamaJson.maintainers).size,
    glamaJson.maintainers.length,
    "glama.json maintainers must be unique",
  );

  // 3. Smithery `smithery.yaml` parse & live JS commandFunction evaluation.
  const smitheryPath = path.join(ROOT, "smithery.yaml");
  const smitheryText = fs.readFileSync(smitheryPath, "utf8");
  assert.match(smitheryText, /type:\s+stdio/);
  const fnMatch = smitheryText.match(/commandFunction:\s*\|-\n([\s\S]+?)\n  exampleConfig:/);
  assert.ok(fnMatch, "smithery.yaml missing commandFunction block");
  const fnSrc = fnMatch[1].replace(/^    /gm, "");
  const commandFn = new Function(`return (${fnSrc});`)();
  assert.deepEqual(commandFn({}), { command: "specdraw", args: ["mcp"] });
  assert.deepEqual(
    commandFn({ fontDir: "/fonts", iconDir: "/icons", configPath: "/repo/specdraw.toml" }),
    {
      command: "specdraw",
      args: [
        "mcp",
        "--font-dir",
        "/fonts",
        "--icon-dir",
        "/icons",
        "--config",
        "/repo/specdraw.toml",
      ],
    },
  );
  try {
    run("ruby", ["--disable-gems", "-ryaml", "-e", "YAML.load_file(ARGV[0])", smitheryPath]);
  } catch (err) {
    if (err.code !== "ENOENT") {
      throw new Error(`smithery.yaml YAML parse failed: ${err.stderr || err.message}`);
    }
  }
}
