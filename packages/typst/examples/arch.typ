// Example 1: Layered System Architecture (`arch`) rendered via SpecDraw WASM
#import "../lib.typ" as specdraw

#set page(width: 21cm, height: auto, margin: 1.4cm)
#set text(size: 10.5pt)

= Layered Architecture Diagram (`arch`)

#specdraw.render(
  ```yaml
  version: "1.0"
  meta:
    title: "Cloud-Native Inference Control Plane"
    subtitle: "12-column layered swimlanes with built-in vector icons"
  theme:
    preset: editorial-light
  diagram:
    kind: arch
    layers:
      - id: edge
        name: "Clients & Edge"
        tone: blue
        nodes:
          - id: web
            title: "Web Console"
            subtitle: "SPA + OIDC"
            shape: user
            icon: browser
            col: 0.4
            span: 3.4
          - id: cli
            title: "Developer CLI"
            subtitle: "`specdraw` / MCP"
            shape: card
            icon: terminal
            col: 4.3
            span: 3.4
          - id: gw
            title: "API Gateway"
            subtitle: "TLS 1.3 · Rate Limit"
            shape: gateway
            icon: envoy
            col: 8.2
            span: 3.4
            featured: true
      - id: compute
        name: "Orchestration & Compute"
        tone: teal
        nodes:
          - id: orch
            title: "Agent Orchestrator"
            subtitle: "Pure Rust · gRPC"
            shape: card
            icon: rust
            col: 0.8
            span: 4.8
            featured: true
          - id: gpu
            title: "Inference Pool"
            subtitle: "vLLM · Tensor Parallel"
            shape: kernel
            icon: gpu
            col: 6.4
            span: 4.8
      - id: data
        name: "State & Telemetry"
        tone: purple
        nodes:
          - id: cache
            title: "Redis Cache"
            subtitle: "Hot KV"
            shape: cache
            icon: redis
            col: 0.4
            span: 3.4
          - id: pg
            title: "PostgreSQL 16"
            subtitle: "Audit & Metadata"
            shape: database
            icon: postgres
            col: 4.3
            span: 3.4
          - id: bus
            title: "Event Stream"
            subtitle: "Metrics & Traces"
            shape: queue
            icon: kafka
            col: 8.2
            span: 3.4
    edges:
      - from: web
        to: gw
        label: "HTTPS"
        kind: main
      - from: cli
        to: gw
        label: "gRPC"
        kind: main
      - from: gw
        to: orch
        label: "Dispatch"
        kind: main
      - from: orch
        to: gpu
        label: "Batch Infer"
        kind: main
      - from: orch
        to: cache
        label: "Lookup"
        kind: normal
      - from: orch
        to: pg
        label: "Persist"
        kind: normal
      - from: gpu
        to: bus
        label: "Telemetry"
        kind: dashed
  ```,
  width: 100%,
)
