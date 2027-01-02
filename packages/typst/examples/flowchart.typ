// Example 2: Decision Flowchart (`flowchart`) via `#show: specdraw.init`
#import "../lib.typ" as specdraw

#set page(width: 18cm, height: auto, margin: 1.4cm)
#show: specdraw.init.with(theme: "editorial-light", strict: true, width: 100%)

= CI Release Verification Pipeline (`flowchart`)

```specdraw
version: "1.0"
meta:
  title: "Deterministic Diagram Quality Gate"
  subtitle: "Automated parse, layout, routing, and 8-gate lint check"
diagram:
  kind: flowchart
  direction: tb
  nodes:
    - id: start
      label: "IR Source"
      subtitle: "`.specdraw.yaml`"
      shape: start
      tone: blue
    - id: parse
      label: "Parse & Semantic Check"
      subtitle: "IR v1.0 schema"
      shape: process
    - id: gate
      label: "8 Lint Gates Pass?"
      shape: decision
      tone: amber
    - id: emit
      label: "Emit Pure SVG"
      subtitle: "0 foreignObject"
      shape: end
      tone: green
    - id: fix
      label: "Return Diagnostics"
      subtitle: "Line + column + fix hint"
      shape: process
      tone: red
  edges:
    - from: start
      to: parse
      kind: main
    - from: parse
      to: gate
      kind: main
    - from: gate
      to: emit
      label: "Yes (0 errors)"
      kind: main
    - from: gate
      to: fix
      label: "No"
      kind: dashed
```
