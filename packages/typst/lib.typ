// Official Typst WASM plugin wrapper for SpecDraw (`@preview/specdraw`).
//
// Renders declarative SpecDraw YAML/JSON IR (or imported Mermaid/SQL/K8s/OpenAPI/
// Prisma/Protobuf/GraphQL/Compose/Cargo sources) into crisp pure-vector SVG with
// zero `<foreignObject>`, native `^{sup}`/`_{sub}` typography, CJK+Latin shaping,
// and 8 deterministic geometric lint gates — completely offline inside Typst's WASM
// sandbox with zero CLI or Chromium dependency.

#let _plugin = plugin("specdraw_typst.wasm")

#let _to-bytes(src) = {
  if type(src) == bytes {
    src
  } else if type(src) == str {
    bytes(src)
  } else if type(src) == content and src.func() == raw {
    bytes(src.text)
  } else {
    panic("specdraw: expected raw code block, str, or bytes, got " + str(type(src)))
  }
}

#let _u32-le(n) = bytes((
  calc.rem(n, 256),
  calc.rem(calc.quo(n, 256), 256),
  calc.rem(calc.quo(n, 65536), 256),
  calc.rem(calc.quo(n, 16777216), 256),
))

#let _pack-fonts(fonts) = {
  if fonts == none or fonts == () {
    bytes(())
  } else {
    let list = if type(fonts) == array { fonts } else { (fonts,) }
    let acc = bytes(())
    for item in list {
      if type(item) != bytes {
        panic("specdraw: each `fonts` entry must be `bytes` (load with `read(\"path.ttf\", encoding: none)`)")
      }
      acc += _u32-le(item.len()) + item
    }
    acc
  }
}

#let _encode-options(
  theme: auto,
  tokens: none,
  strict: false,
  format: "specdraw",
  enhance: false,
  as-kind: "auto",
  font: auto,
  cjk-font: auto,
  mono-font: auto,
) = {
  let opts = (
    strict: strict,
    format: format,
    enhance: enhance,
    target_kind: as-kind,
  )
  if theme != auto and theme != none {
    opts.insert("theme", theme)
  }
  if tokens != none {
    opts.insert("tokens", tokens)
  }
  if font != auto and font != none {
    opts.insert("font", font)
  }
  if cjk-font != auto and cjk-font != none {
    opts.insert("cjk_font", cjk-font)
  }
  if mono-font != auto and mono-font != none {
    opts.insert("mono_font", mono-font)
  }
  bytes(json.encode(opts))
}

/// Renders a SpecDraw (or supported import format) source into raw pure-SVG `bytes`.
#let render-svg(
  source,
  theme: auto,
  tokens: none,
  strict: false,
  format: "specdraw",
  enhance: false,
  as-kind: "auto",
  font: auto,
  cjk-font: auto,
  mono-font: auto,
  fonts: (),
) = {
  let src-bytes = _to-bytes(source)
  let opts-bytes = _encode-options(
    theme: theme,
    tokens: tokens,
    strict: strict,
    format: format,
    enhance: enhance,
    as-kind: as-kind,
    font: font,
    cjk-font: cjk-font,
    mono-font: mono-font,
  )
  let font-pack = _pack-fonts(fonts)
  if font-pack.len() == 0 {
    _plugin.render_svg(src-bytes, opts-bytes)
  } else {
    _plugin.render_svg_with_fonts(src-bytes, opts-bytes, font-pack)
  }
}

/// Renders a SpecDraw diagram (YAML, JSON, or raw block) as a native vector Typst `#image`.
#let render(
  source,
  theme: auto,
  tokens: none,
  strict: false,
  format: "specdraw",
  enhance: false,
  as-kind: "auto",
  font: auto,
  cjk-font: auto,
  mono-font: auto,
  fonts: (),
  width: auto,
  height: auto,
  fit: "contain",
  alt: none,
) = {
  let svg = render-svg(
    source,
    theme: theme,
    tokens: tokens,
    strict: strict,
    format: format,
    enhance: enhance,
    as-kind: as-kind,
    font: font,
    cjk-font: cjk-font,
    mono-font: mono-font,
    fonts: fonts,
  )
  image(svg, format: "svg", width: width, height: height, fit: fit, alt: alt)
}

/// Imports an external diagram/schema source (`mermaid`, `sql`, `k8s`, `openapi`,
/// `prisma`, `proto`, `graphql`, `compose`, `cargo`, or `auto`) and renders it as
/// a crisp pure-vector Typst `#image`.
#let import-diagram(
  source,
  from: "auto",
  enhance: true,
  as-kind: "auto",
  theme: auto,
  tokens: none,
  strict: false,
  font: auto,
  cjk-font: auto,
  mono-font: auto,
  fonts: (),
  width: auto,
  height: auto,
  fit: "contain",
  alt: none,
) = render(
  source,
  theme: theme,
  tokens: tokens,
  strict: strict,
  format: from,
  enhance: enhance,
  as-kind: as-kind,
  font: font,
  cjk-font: cjk-font,
  mono-font: mono-font,
  fonts: fonts,
  width: width,
  height: height,
  fit: fit,
  alt: alt,
)

/// Computes a semantic architecture diff between `old-source` and `new-source` and
/// returns raw pure-SVG `bytes` (`#16A34A` added, `#D97706` modified, `#DC2626` removed).
#let diff-svg(
  old-source,
  new-source,
  theme: auto,
  tokens: none,
  format: "specdraw",
  enhance: false,
  as-kind: "auto",
  font: auto,
  cjk-font: auto,
  mono-font: auto,
  fonts: (),
) = {
  let old-bytes = _to-bytes(old-source)
  let new-bytes = _to-bytes(new-source)
  let opts-bytes = _encode-options(
    theme: theme,
    tokens: tokens,
    strict: false,
    format: format,
    enhance: enhance,
    as-kind: as-kind,
    font: font,
    cjk-font: cjk-font,
    mono-font: mono-font,
  )
  let font-pack = _pack-fonts(fonts)
  if font-pack.len() == 0 {
    _plugin.diff_svg(old-bytes, new-bytes, opts-bytes)
  } else {
    _plugin.diff_svg_with_fonts(old-bytes, new-bytes, opts-bytes, font-pack)
  }
}

/// Renders a visual architecture diff directly inside a Typst document.
#let diff(
  old-source,
  new-source,
  theme: auto,
  tokens: none,
  format: "specdraw",
  enhance: false,
  as-kind: "auto",
  font: auto,
  cjk-font: auto,
  mono-font: auto,
  fonts: (),
  width: auto,
  height: auto,
  fit: "contain",
  alt: none,
) = {
  let svg = diff-svg(
    old-source,
    new-source,
    theme: theme,
    tokens: tokens,
    format: format,
    enhance: enhance,
    as-kind: as-kind,
    font: font,
    cjk-font: cjk-font,
    mono-font: mono-font,
    fonts: fonts,
  )
  image(svg, format: "svg", width: width, height: height, fit: fit, alt: alt)
}

/// Runs SpecDraw IR validation + all 8 geometric lint gates and returns the structured
/// `ValidationReport` as a Typst `dictionary` (`ok`, `error_count`, `warning_count`,
/// `diagnostics`, `metrics`, `summary`).
#let validate(source) = json(_plugin.validate_json(_to-bytes(source)))

/// Document-wide show rule: renders every fenced ```` ```specdraw ```` raw block
/// automatically as a pure-vector diagram.
#let init(
  lang: "specdraw",
  theme: auto,
  tokens: none,
  strict: false,
  format: "specdraw",
  enhance: false,
  as-kind: "auto",
  font: auto,
  cjk-font: auto,
  mono-font: auto,
  fonts: (),
  width: auto,
  height: auto,
  fit: "contain",
  body,
) = {
  show raw.where(lang: lang): it => render(
    it,
    theme: theme,
    tokens: tokens,
    strict: strict,
    format: format,
    enhance: enhance,
    as-kind: as-kind,
    font: font,
    cjk-font: cjk-font,
    mono-font: mono-font,
    fonts: fonts,
    width: width,
    height: height,
    fit: fit,
  )
  body
}
