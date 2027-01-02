// Example 3: UML Sequence Diagram (`sequence`)
#import "../lib.typ" as specdraw

#set page(width: 19cm, height: auto, margin: 1.4cm)

= Typst WASM Plugin Invocation (`sequence`)

#specdraw.render(
  ```yaml
  version: "1.0"
  meta:
    title: "Zero-CLI Typst Plugin Execution"
    subtitle: "Pure bytes-in / bytes-out call over wasm-minimal-protocol"
  theme:
    preset: blueprint
  diagram:
    kind: sequence
    autonumber: true
    participants:
      - id: doc
        label: "Typst Compiler"
        subtitle: "0.13+"
        kind: client
        tone: blue
      - id: wasm
        label: "`specdraw_typst.wasm`"
        subtitle: "Pure Rust WASM"
        kind: service
        tone: teal
      - id: core
        label: "`specdraw-core`"
        subtitle: "cosmic-text + A*"
        kind: service
        tone: purple
    events:
      - type: message
        from: doc
        to: wasm
        label: "render_svg(yaml_bytes, opts_json)"
        kind: sync
        activate: true
      - type: message
        from: wasm
        to: core
        label: "Parse IR + shape + route + lint"
        kind: sync
        activate: true
      - type: message
        from: core
        to: wasm
        label: "Pure SVG (0 foreignObject)"
        kind: return
      - type: message
        from: wasm
        to: doc
        label: "SVG bytes -> #image(..., format: \"svg\")"
        kind: return
  ```,
  width: 100%,
)
