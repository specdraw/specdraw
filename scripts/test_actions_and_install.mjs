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
    assert.match(content, /^description:\s+\S+/m, `${action.rel} missing description`);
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
testInstallShDryRunMatrix();
testInstallLocalMcpRegistration();
testHomebrewTemplatesAndReleaseWorkflow();
testDesktopFileAssociationsAndMimePackaging();
console.log("PASS: GitHub Composite Actions, Homebrew templates, desktop file associations & install-local.sh tests");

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
    assert.match(releaseYml, /publish-vscode-extensions:/);
    assert.match(releaseYml, /id-token:\s+write/);
    assert.match(releaseYml, /--oidc/);
    assert.match(releaseYml, /update-homebrew-tap:[\s\S]*?needs:\s*\[publish-release,\s*sync-r2-releases\]/);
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
