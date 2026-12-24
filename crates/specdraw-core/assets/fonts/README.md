# Bundled Open-Source Fonts (SIL OFL 1.1)

All bundled fonts in this directory are licensed under the **SIL Open Font License 1.1 (OFL-1.1)** and embedded only when the `bundled-fonts` Cargo feature is enabled (default on native targets; disabled on `wasm32` where callers inject font bytes via `FontBundle`).

| File | Upstream Project | Version / Source | License | Role |
| :--- | :--- | :--- | :--- | :--- |
| `Inter-Regular.ttf` | rsms/inter | v4.1 static TTF | SIL OFL 1.1 | Latin UI body & labels (400) |
| `Inter-Bold.ttf` | rsms/inter | v4.1 static TTF | SIL OFL 1.1 | Latin headings & featured titles (700) |
| `JetBrainsMono-Regular.ttf` | JetBrains/JetBrainsMono | v2.304 static TTF | SIL OFL 1.1 | Inline `` `code` `` spans & paths (400) |
| `NotoSansSC-Regular.otf` | notofonts/noto-cjk | SubsetOTF/SC (`hb-subset` GB2312 + technical symbols, 8,342 codepoints) | SIL OFL 1.1 | Simplified Chinese body & labels (400) |
| `NotoSansSC-Bold.otf` | notofonts/noto-cjk | SubsetOTF/SC (`hb-subset` GB2312 + technical symbols, 8,342 codepoints) | SIL OFL 1.1 | Simplified Chinese headings & emphasis (700) |
