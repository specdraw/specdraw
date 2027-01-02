// Complete multi-feature showcase: arch + academic CJK/sup/sub + Mermaid import + visual diff + validate
#import "../lib.typ" as specdraw

#set page(width: 21cm, margin: 1.5cm)
#set text(size: 10pt)
#show: specdraw.init.with(theme: "academic", width: 100%)

= SpecDraw × Typst WASM Showcase

== 1. Academic Figure (`^{sup}`/`_{sub}` + CJK + `` `mono` ``)

```specdraw
version: "1.0"
meta:
  title: "检索增强生成管线 RAG-v2 (Top-k_{vec})"
  subtitle: "零 `<foreignObject>` 纯矢量学术图示 · 复杂度 O(log N + k·d^{2})"
diagram:
  kind: flowchart
  direction: tb
  nodes:
    - id: query
      label: "用户查询 Query"
      subtitle: "q_{raw} -> emb(q) ∈ R^{d}"
      shape: start
      tone: blue
    - id: recall
      label: "混合召回 Hybrid Recall"
      subtitle: "`BM25` + `HNSW` (Top-k_{1})"
      tone: teal
    - id: rerank
      label: "交叉重排 Cross-Encoder"
      subtitle: "score_{i} = f_{θ}(q, d_{i})"
      tone: purple
    - id: gen
      label: "受控生成 LLM"
      subtitle: "P(y_{t} | y_{<t}, C_{top})"
      shape: end
      tone: green
  edges:
    - from: query
      to: recall
      label: "向量检索"
      kind: main
    - from: recall
      to: rerank
      label: "Top-50"
      kind: main
    - from: rerank
      to: gen
      label: "Top-5 引用"
      kind: main
```

== 2. One-Line Mermaid Import (`specdraw.import-diagram`)

#specdraw.import-diagram(
  ```mermaid
  flowchart LR
    User[Typst Author] ==> Plugin[SpecDraw WASM]
    Plugin --> SVG[Pure Vector SVG]
    SVG --> PDF[Camera-Ready PDF]
  ```,
  from: "mermaid",
  enhance: true,
  theme: "editorial-light",
  width: 95%,
)

== 3. Semantic Visual Diff (`specdraw.diff`)

#let v1 = ```yaml
version: "1.0"
meta:
  title: "Auth Architecture"
diagram:
  kind: flowchart
  direction: tb
  nodes:
    - id: api
      label: "API Gateway"
    - id: legacy
      label: "Legacy Session Store"
    - id: db
      label: "PostgreSQL"
  edges:
    - from: api
      to: legacy
      kind: main
    - from: legacy
      to: db
      kind: main
```

#let v2 = ```yaml
version: "1.0"
meta:
  title: "Auth Architecture (v2)"
diagram:
  kind: flowchart
  direction: tb
  nodes:
    - id: api
      label: "API Gateway"
      subtitle: "JWT RS256"
    - id: jwks
      label: "JWKS Edge Cache"
      tone: green
    - id: db
      label: "PostgreSQL"
  edges:
    - from: api
      to: jwks
      kind: main
    - from: api
      to: db
      kind: normal
```

#specdraw.diff(v1, v2, theme: "editorial-light", width: 80%)

== 4. Structured Lint Report (`specdraw.validate`)

#let rep = specdraw.validate(v2)
#assert(rep.ok)
Validation passed: *#rep.metrics.node_count nodes*, *#rep.metrics.edge_count edges*, *#rep.metrics.crossings crossings*, *#rep.error_count errors*.
