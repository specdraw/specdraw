# Security Policy

## Supported Versions

Security fixes are released for the latest minor/patch version on `main`:

| Version | Supported |
| :--- | :---: |
| `0.13.x` (latest) | Yes |
| `< 0.13` | Please upgrade to latest |

## Security Design Guarantees

- **Zero runtime network calls**: `specdraw-core`, `specdraw-cli` (including `specdraw mcp`), `specdraw-studio`, the WASM Playground, and the VS Code / Cursor extension never phone home, execute remote scripts, or fetch external network fonts/images during diagram compilation or rendering.
- **Strict CSP & zero `'unsafe-eval'`**: Both the WASM Playground and the VS Code WebView enforce strict Content Security Policies without `'unsafe-eval'` and escape untrusted text before DOM insertion.
- **Bounded IR numerics & zero `<foreignObject>`**: `specdraw-core` enforces strict coordinate/dimension bounds, bounded A\* routing budgets, and emits pure standard SVG primitives without HTML `<foreignObject>` or inline `<script>` elements.
- **Checksum-verified installers**: Official release archives ship with `SHA256SUMS.txt` verified automatically by `scripts/install.sh` and `scripts/install.ps1`.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for suspected security vulnerabilities (such as SVG/HTML injection, path traversal in `specdraw md`/`specdraw mcp`, parser DoS/panics on untrusted IR/Mermaid/SQL/Prisma/Compose/OpenAPI inputs, or supply-chain issues).

Instead:

1. Use **GitHub Private Vulnerability Reporting** under the repository's **Security → Advisories → Report a vulnerability** tab: <https://github.com/specdraw/specdraw/security/advisories/new>
2. Include:
   - Affected component (`specdraw-core`, `specdraw-cli`/`mcp`, `specdraw-studio`, `playground`, or `editors/vscode`) and version
   - Minimal reproducer input (`.specdraw.yaml`, `.mmd`, `.sql`, etc.)
   - Impact description and any suggested mitigation

We aim to acknowledge reports within **72 hours** and coordinate a patched release and advisory once verified.
