// Example 4: Academic Model Figure with `^{sup}`/`_{sub}` + CJK + Latin + Monospace
#import "../lib.typ" as specdraw

#set page(width: 19cm, height: auto, margin: 1.4cm)

= Academic Paper Figure (`^{sup}` / `_{sub}` + 中英混排)

#figure(
  specdraw.render(
    ```yaml
    version: "1.0"
    meta:
      title: "Transformer 注意力与复杂度 O(n^{2}·d)"
      subtitle: "纯矢量 Typst WASM 混排 · `softmax` · QK^{T}/√d_{k} · V"
    theme:
      preset: academic
    diagram:
      kind: flowchart
      direction: tb
      nodes:
        - id: embed
          label: "输入嵌入 + 位置编码"
          subtitle: "X^{(0)} = E(w_{1..n}) + PE_{pos}"
          tone: blue
        - id: qkv
          label: "多头线性投影 Q, K, V"
          subtitle: "x_{i} → R^{d} · H_{head}"
          tone: teal
        - id: attn
          label: "Scaled Dot-Product Attention"
          subtitle: "score_{i,j} = q_{i}·k_{j}^{T} / √d_{k}"
          tone: purple
        - id: ffn
          label: "前馈网络 FFN + LayerNorm"
          subtitle: "`GeLU(xW1)W2` · O(n·d^{2})"
          tone: green
      edges:
        - from: embed
          to: qkv
          label: "d_{model} 维向量"
          kind: main
        - from: qkv
          to: attn
          label: "H_{head} 通道"
          kind: main
        - from: attn
          to: ffn
          label: "Residual + LN"
          kind: main
    ```,
    strict: true,
    width: 92%,
  ),
  caption: [Zero-CLI pure-vector Transformer block rendered by `@preview/specdraw` with superscripts, subscripts, monospace code, and CJK labels.],
)
