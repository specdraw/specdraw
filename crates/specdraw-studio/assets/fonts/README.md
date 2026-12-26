# Studio Bundled Code Editor Font (SIL OFL 1.1)

This directory contains Desktop Studio-only webfont assets used strictly inside
`WKWebView` code surfaces (IR YAML/JSON editor and Mermaid import source editor).
Diagram SVG/PNG/PDF fonts remain untouched inside `crates/specdraw-core/assets/fonts/`.

| File | Upstream Project | Version / Source | License | Role |
| :--- | :--- | :--- | :--- | :--- |
| `MapleMonoCN-Regular.woff` | [subframe7536/maple-font](https://github.com/subframe7536/maple-font) (`MapleMono-CN.zip`, SHA-256 `cb1e79b2c23dff772ae351784ef2b84454a61b3920e9b20bd5db4bf207e4472d`) | v7.9 (`hb-subset` GB2312 Level 1 + ASCII + Latin + technical symbols, `-calt,-liga,-dlig`, `--no-hinting`, WOFF 1.0) | SIL OFL 1.1 | Strict 2:1 CJK/Latin monospace default for IR & Mermaid code editing (400) |

Rare CJK Level 2 characters outside the Level 1 subset automatically fall back to
`specdraw-core`'s bundled `Noto Sans SC` (8,342 GB2312 Level 1+2 codepoints) with
zero missing glyphs.
