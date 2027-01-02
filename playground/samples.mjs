// Static font descriptors, multi-source import samples, and architecture diff demo IR
// shared by the SpecDraw zero-backend WASM Playground.

export const FONT_SPECS = [
  { family: 'Inter', weight: 400, format: 'truetype', mime: 'font/ttf', url: './dist/fonts/Inter-Regular.ttf' },
  { family: 'Inter', weight: 700, format: 'truetype', mime: 'font/ttf', url: './dist/fonts/Inter-Bold.ttf' },
  { family: 'JetBrains Mono', weight: 400, format: 'truetype', mime: 'font/ttf', url: './dist/fonts/JetBrainsMono-Regular.ttf' },
  { family: 'Noto Sans SC', weight: 400, format: 'opentype', mime: 'font/otf', url: './dist/fonts/NotoSansSC-Regular.otf' },
  { family: 'Noto Sans SC', weight: 700, format: 'opentype', mime: 'font/otf', url: './dist/fonts/NotoSansSC-Bold.otf' },
];

export const MERMAID_SAMPLES = {
  flow: 'flowchart TB\n  start([Start Order]) ==> auth[API Auth]\n  auth -->|OK| pay{Risk Check}\n  pay -->|Low| db[(Orders DB)]\n  pay -.->|High| rev[/Manual Review/]\n  rev --> db\n  db --> finish([Complete])',
  seq: 'sequenceDiagram\n  autonumber\n  actor User\n  participant API as Gateway\n  participant DB as Postgres\n  User->>API: POST /orders\n  activate API\n  API->>DB: INSERT order\n  DB-->>API: order_id\n  API-->>User: 201 Created\n  deactivate API',
  mindmap: 'mindmap\n  root((SpecDraw))\n    ir[Declarative IR]\n      :::blue\n      YAML / JSON Lossless\n      JSON Schema 2020-12\n      Semantic Diff\n    core{{Pure-Rust Engine}}\n      :::teal\n      cosmic-text Typography\n      8px A* Orthogonal Routing\n      Built-in Tech Icons\n    agent)AI Agent Loop(\n      :::purple\n      CLI + stdio MCP\n      8-Gate Geometric Lint\n      6 External Importers\n    studio(Desktop Studio)\n      :::orange\n      Dioxus 0.7 Native\n      WASM Playground\n      VS Code Live Preview',
  class: 'classDiagram\n  direction TB\n  namespace domain {\n    class Order {\n      +id: OrderId\n      -total_cents: i64\n      +mark_paid(tx_id: String)\n    }\n    class OrderItem {\n      <<struct>>\n      +sku: String\n      +qty: u32\n    }\n  }\n  class PaymentGateway {\n    <<interface>>\n    +charge(req: ChargeReq) Receipt\n  }\n  PaymentGateway <|.. StripeAdapter : implements\n  Order "1" *-- "1..*" OrderItem : owns\n  Order ..> PaymentGateway : invokes',
  er: 'erDiagram\n  direction TB\n  ORGANIZATIONS["Tenant"] {\n    uuid id PK\n    varchar(64) slug UK\n  }\n  SUBSCRIPTIONS["Active Plan"] {\n    uuid id PK\n    uuid org_id FK\n    timestamptz renew_at "nullable"\n  }\n  INVOICES["Billing"] {\n    uuid id PK\n    uuid sub_id FK\n    bigint amount_cents\n  }\n  ORGANIZATIONS ||--o{ SUBSCRIPTIONS : owns\n  SUBSCRIPTIONS ||--o{ INVOICES : generates',
  state: 'stateDiagram-v2\n  direction TB\n  [*] --> Created\n  state "Payment Phase" as Payment {\n    Authorizing --> Authorizing : retry [attempts < 3] / switchChannel()\n    state PayCheck <<choice>>\n    Authorizing --> PayCheck : webhook_recv\n    PayCheck --> Paid : [verified == true]\n  }\n  Created --> Authorizing : submit_pay\n  PayCheck --> Cancelled : [timeout]\n  Paid --> Fulfilled : ship_confirmed\n  Fulfilled --> [*]\n  Cancelled --> [*]\n  classDef ok fill:#dcfce7\n  class Paid,Fulfilled ok',
  c4: 'C4Container\n  title Online Banking C4 Container Architecture\n  Person(customer, "Banking Customer", "Personal banking account holder")\n  System_Boundary(c1, "Internet Banking System") {\n    Container(web_app, "Web Application", "React, TypeScript", "Delivers customer SPA")\n    Container(api_app, "API Application", "Rust, Axum", "Provides JSON/HTTPS API")\n    ContainerDb(db, "Database", "PostgreSQL", "Stores accounts and credentials")\n    ContainerQueue(events, "Audit Event Bus", "Kafka", "Streams settlement events")\n  }\n  System_Ext(mainframe, "Mainframe Banking System", "Core ledger balances")\n  Rel(customer, web_app, "Visits & signs in", "HTTPS")\n  Rel(web_app, api_app, "Makes API calls", "JSON / HTTPS")\n  Rel(api_app, db, "Reads & writes", "SQL / TLS")\n  Rel(api_app, events, "Publishes events", "Kafka Async")\n  Rel(api_app, mainframe, "Queries ledger", "XML / HTTPS")',
  gantt: 'gantt\n  title Cloud Platform v2.0 Migration Roadmap\n  dateFormat YYYY-MM-DD\n  axisFormat %b %d\n  excludes weekends\n  section Foundation\n  Architecture RFC & Signoff :done, rfc, 2026-02-02, 14d\n  Multi-Region VPC & Mesh    :done, vpc, after rfc, 18d\n  Zero-Downtime DB Sharding  :crit, active, db, after vpc, 24d\n  section Application Cutover\n  Gateway Canary Routing     :active, gw, 2026-03-02, 21d\n  Payment Service Cutover    :crit, pay, after db gw, 16d\n  Full Traffic Cutover       :milestone, cutover, after pay, 0d',
  sql: '-- PostgreSQL Multi-Tenant Billing Schema\nCREATE TABLE organizations (\n  id UUID PRIMARY KEY,\n  slug VARCHAR(64) NOT NULL UNIQUE,\n  name VARCHAR(120) NOT NULL\n);\n\nCREATE TABLE users (\n  id UUID PRIMARY KEY,\n  email VARCHAR(255) NOT NULL UNIQUE,\n  display_name VARCHAR(120) NOT NULL\n);\n\nCREATE TABLE memberships (\n  org_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,\n  user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,\n  role VARCHAR(32) NOT NULL DEFAULT \'member\',\n  PRIMARY KEY (org_id, user_id)\n);\n\nCREATE TABLE subscriptions (\n  id UUID PRIMARY KEY,\n  org_id UUID NOT NULL UNIQUE REFERENCES organizations(id),\n  plan_code VARCHAR(32) NOT NULL,\n  renews_at TIMESTAMPTZ\n);\n\nCREATE TABLE invoices (\n  id UUID PRIMARY KEY,\n  subscription_id UUID NOT NULL REFERENCES subscriptions(id),\n  amount_cents BIGINT NOT NULL,\n  paid_at TIMESTAMPTZ\n);',
  prisma: 'datasource db {\n  provider = "postgresql"\n}\n\nmodel Organization {\n  id           String        @id @default(uuid())\n  slug         String        @unique\n  name         String\n  subscription Subscription?\n  projects     Project[]\n}\n\nmodel Subscription {\n  id       String       @id @default(uuid())\n  orgId    String       @unique\n  plan     String\n  org      Organization @relation(fields: [orgId], references: [id])\n  invoices Invoice[]\n}\n\nmodel Invoice {\n  id             String       @id @default(uuid())\n  subscriptionId String\n  amountCents    Int\n  subscription   Subscription @relation(fields: [subscriptionId], references: [id])\n}\n\nmodel Project {\n  id    String       @id @default(uuid())\n  orgId String\n  name  String\n  org   Organization @relation(fields: [orgId], references: [id])\n}\n',
  compose: 'name: cloud-ai-platform\nservices:\n  envoy-edge:\n    image: envoyproxy/envoy:v1.31-latest\n    ports: ["443:8443"]\n    depends_on: [api-gateway]\n  api-gateway:\n    image: ghcr.io/acme/rust-api:1.4\n    depends_on:\n      agent-runtime: { condition: service_healthy }\n      redis-cache: { condition: service_healthy }\n      postgres-db: { condition: service_healthy }\n  agent-runtime:\n    build: ./services/agent-python\n    depends_on: [vllm-inference, kafka-bus, qdrant-vector]\n  vllm-inference:\n    image: vllm/vllm-openai:v0.6.4\n  kafka-bus:\n    image: bitnami/kafka:3.8\n  redis-cache:\n    image: redis:7.4-alpine\n  postgres-db:\n    image: postgres:16-alpine\n  qdrant-vector:\n    image: qdrant/qdrant:v1.12\n',
  k8s: 'apiVersion: networking.k8s.io/v1\nkind: Ingress\nmetadata:\n  name: public-ingress\n  namespace: app\nspec:\n  ingressClassName: envoy\n  rules:\n    - host: api.acme.dev\n      http:\n        paths:\n          - path: /api\n            pathType: Prefix\n            backend:\n              service:\n                name: api-svc\n                port: { number: 80 }\n---\napiVersion: v1\nkind: Service\nmetadata:\n  name: api-svc\n  namespace: app\nspec:\n  selector: { app: api-gateway }\n  ports:\n    - { name: http, port: 80, targetPort: 8080 }\n---\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: api-gateway\n  namespace: app\nspec:\n  replicas: 3\n  template:\n    metadata:\n      labels: { app: api-gateway }\n    spec:\n      containers:\n        - name: api\n          image: ghcr.io/acme/rust-api:1.6.0\n          env:\n            - { name: DATABASE_URL, value: postgres://postgres-svc.data.svc.cluster.local:5432/app }\n---\napiVersion: v1\nkind: Service\nmetadata:\n  name: postgres-svc\n  namespace: data\nspec:\n  selector: { app: postgres-primary }\n  ports:\n    - { name: pg, port: 5432, targetPort: 5432 }\n---\napiVersion: apps/v1\nkind: StatefulSet\nmetadata:\n  name: postgres-primary\n  namespace: data\nspec:\n  replicas: 2\n  template:\n    metadata:\n      labels: { app: postgres-primary }\n    spec:\n      containers:\n        - { name: postgres, image: postgres:16-alpine }\n',
  cargo: '[package]\nname = "commerce-gateway"\nversion = "0.11.0"\nedition = "2024"\n\n[dependencies]\ncommerce-core = { path = "../commerce-core" }\ncommerce-auth = { path = "../commerce-auth" }\naxum = "0.8"\ntokio = "1.42"\nsqlx = "0.8"\nserde = "1.0"\n',
  proto: 'syntax = "proto3";\npackage acme.commerce.v1;\n\nservice OrderService {\n  rpc CreateOrder(CreateOrderRequest) returns (OrderResponse);\n  rpc StreamOrderEvents(GetOrderRequest) returns (stream OrderEvent);\n}\n\nenum OrderStatus {\n  ORDER_STATUS_PENDING = 0;\n  ORDER_STATUS_PAID = 1;\n}\n\nmessage CreateOrderRequest {\n  string customer_id = 1;\n  repeated LineItem items = 2;\n}\n\nmessage GetOrderRequest { string order_id = 1; }\nmessage OrderResponse { Order order = 1; }\nmessage Order {\n  string id = 1;\n  OrderStatus status = 2;\n  repeated LineItem items = 3;\n}\nmessage LineItem { string sku = 1; int32 quantity = 2; }\nmessage OrderEvent { string order_id = 1; OrderStatus status = 2; }\n',
  graphql: 'interface Node { id: ID! }\nenum OrderStatus { PENDING PAID SHIPPED }\ntype Customer implements Node {\n  id: ID!\n  email: String!\n  orders: [Order!]!\n}\ntype Order implements Node {\n  id: ID!\n  status: OrderStatus!\n  customer: Customer!\n}\ninput CreateOrderInput {\n  customerId: ID!\n  couponCode: String\n}\ntype Query {\n  order(id: ID!): Order\n  customer(id: ID!): Customer\n}\ntype Mutation {\n  createOrder(input: CreateOrderInput!): Order!\n}\n',
  terraform: 'provider "aws" {\n  region = "us-east-1"\n}\n\nmodule "vpc" {\n  source = "terraform-aws-modules/vpc/aws"\n  cidr   = "10.20.0.0/16"\n}\n\nresource "aws_lb" "edge_alb" {\n  name               = "prod-edge-alb"\n  load_balancer_type = "application"\n  subnets            = module.vpc.public_subnets\n  security_groups    = [aws_security_group.api_sg.id]\n}\n\nresource "aws_security_group" "api_sg" {\n  name   = "prod-api-sg"\n  vpc_id = module.vpc.vpc_id\n  ingress {\n    from_port   = 443\n    to_port     = 443\n    protocol    = "tcp"\n    cidr_blocks = ["0.0.0.0/0"]\n  }\n}\n\nresource "aws_ecs_service" "api" {\n  name            = "core-api"\n  security_groups = [aws_security_group.api_sg.id]\n  depends_on      = [aws_lb.edge_alb]\n  environment {\n    DB_URL    = "postgres://${aws_db_instance.primary.endpoint}/app"\n    REDIS_URL = aws_elasticache_cluster.cache.cache_nodes[0].address\n    BUCKET    = aws_s3_bucket.assets.bucket\n  }\n}\n\nresource "aws_db_instance" "primary" {\n  identifier     = "prod-postgres"\n  engine         = "postgres"\n  instance_class = "db.r6g.large"\n}\n\nresource "aws_elasticache_cluster" "cache" {\n  cluster_id = "prod-redis"\n  engine     = "redis"\n}\n\nresource "aws_s3_bucket" "assets" {\n  bucket = "acme-prod-assets"\n}\n',
  gha: 'name: CI/CD Release Pipeline\non:\n  push:\n    branches: [main]\n    tags: ["v*"]\n  pull_request:\n    branches: [main]\njobs:\n  lint:\n    name: Format & Clippy\n    runs-on: ubuntu-latest\n    steps:\n      - uses: dtolnay/rust-toolchain@stable\n  test-matrix:\n    name: Matrix Tests\n    runs-on: ${{ matrix.os }}\n    strategy:\n      matrix:\n        os: [ubuntu-latest, macos-15, windows-latest]\n        rust: [stable, beta]\n    steps:\n      - run: cargo test --workspace\n  build:\n    name: Build & Package\n    needs: [lint, test-matrix]\n    runs-on: ubuntu-latest\n    steps:\n      - uses: docker/build-push-action@v6\n  deploy-staging:\n    name: Deploy Staging\n    needs: [build]\n    if: github.ref == \'refs/heads/main\'\n    environment: staging\n    runs-on: ubuntu-latest\n    steps:\n      - uses: cloudflare/wrangler-action@v3\n  deploy-prod:\n    name: Production Release\n    needs: [deploy-staging]\n    if: startsWith(github.ref, \'refs/tags/v\')\n    environment: production\n    runs-on: ubuntu-latest\n    steps:\n      - uses: aws-actions/configure-aws-credentials@v4\n',
  openapi: 'openapi: 3.1.0\ninfo:\n  title: Commerce API\n  version: 2.0.0\nservers:\n  - url: https://api.commerce.dev/v2\nsecurity:\n  - bearerAuth: []\npaths:\n  /v2/orders:\n    post:\n      tags: [Orders]\n      operationId: createOrder\n      requestBody:\n        content:\n          application/json:\n            schema:\n              $ref: \'#/components/schemas/OrderRequest\'\n      responses:\n        \'201\':\n          description: Created\n          content:\n            application/json:\n              schema:\n                $ref: \'#/components/schemas/Order\'\n        \'400\':\n          description: Invalid payload\n  /v2/payments/charge:\n    post:\n      tags: [Payments]\n      operationId: chargePayment\n      responses:\n        \'200\':\n          description: Authorized\n          content:\n            application/json:\n              schema:\n                $ref: \'#/components/schemas/Receipt\'\ncomponents:\n  securitySchemes:\n    bearerAuth:\n      type: http\n      scheme: bearer\n  schemas:\n    OrderRequest: { type: object }\n    Order: { type: object }\n    Receipt: { type: object }',
};

export const DIFF_DEMO_OLD = `version: "1.0"
meta:
  slug: "checkout-arch-diff"
  title: "Checkout Platform Architecture"
  subtitle: "v1.0 Baseline"
diagram:
  kind: "arch"
  layers:
    - id: "edge"
      name: "Edge & Gateway"
      tone: "blue"
      nodes:
        - { id: "gw", title: "API Gateway", subtitle: "TLS & Auth", shape: "gateway", icon: "envoy" }
    - id: "core"
      name: "Domain Services"
      tone: "teal"
      nodes:
        - { id: "order_svc", title: "Order Service", subtitle: "REST / Sync", shape: "card", icon: "rust" }
        - { id: "legacy_pay", title: "Legacy Billing", subtitle: "SOAP Adapter", shape: "card" }
    - id: "data"
      name: "Storage"
      tone: "purple"
      nodes:
        - { id: "pg_db", title: "PostgreSQL 15", subtitle: "Primary Store", shape: "card", icon: "postgres" }
  edges:
    - { from: "gw", to: "order_svc", kind: "main", label: "POST /orders" }
    - { from: "order_svc", to: "legacy_pay", kind: "normal", label: "charge" }
    - { from: "order_svc", to: "pg_db", kind: "normal", label: "SQL" }
`;

export const DIFF_DEMO_NEW = `version: "1.0"
meta:
  slug: "checkout-arch-diff"
  title: "Checkout Platform Architecture"
  subtitle: "v2.0 Event-Driven Cutover"
diagram:
  kind: "arch"
  layers:
    - id: "edge"
      name: "Edge & Gateway"
      tone: "blue"
      nodes:
        - { id: "gw", title: "API Gateway", subtitle: "TLS, JWT & Rate Limit", shape: "gateway", icon: "envoy" }
    - id: "core"
      name: "Domain Services"
      tone: "teal"
      nodes:
        - { id: "order_svc", title: "Order Service", subtitle: "gRPC / Async Outbox", shape: "card", icon: "rust" }
        - { id: "fraud_ai", title: "Fraud Risk Engine", subtitle: "Real-Time Scoring", shape: "card", icon: "llm" }
    - id: "data"
      name: "Storage & Events"
      tone: "purple"
      nodes:
        - { id: "pg_db", title: "PostgreSQL 16", subtitle: "Primary + Outbox", shape: "card", icon: "postgres" }
        - { id: "kafka_bus", title: "Kafka Event Bus", subtitle: "Order Events", shape: "queue", icon: "kafka" }
  edges:
    - { from: "gw", to: "order_svc", kind: "main", label: "gRPC CreateOrder" }
    - { from: "order_svc", to: "fraud_ai", kind: "main", label: "Score TX" }
    - { from: "order_svc", to: "pg_db", kind: "normal", label: "SQL + Outbox" }
    - { from: "order_svc", to: "kafka_bus", kind: "dashed", label: "Publish Event" }
`;
