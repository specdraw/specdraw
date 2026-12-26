//! Zero-lint starter templates shared across `specdraw-cli`, MCP `specdraw_init`,
//! and `specdraw-studio` (`New Diagram`).

use crate::ir::{DiagramKind, Document};

const ARCH_TEMPLATE: &str = r#"version: "0.1"
meta:
  slug: "__SLUG__"
  title: "系统分层架构图"
  subtitle: "接入层 → 服务层 → 数据层"
  domain: "分布式服务架构"
  stack: "Rust"

theme:
  preset: "editorial-light"

canvas:
  width: 1280
  height: 760

diagram:
  kind: "arch"
  layers:
    - id: "ingress"
      name: "接入层"
      tone: "blue"
      nodes:
        - id: "gateway"
          title: "API Gateway"
          subtitle: "TLS 终止 · 鉴权与限流"
          col: 3.5
          span: 5.0
          featured: true
    - id: "service"
      name: "业务服务层"
      tone: "green"
      nodes:
        - id: "core_svc"
          title: "核心编排服务"
          subtitle: "领域状态机 · 幂等事务"
          col: 1.5
          span: 4.2
          featured: true
        - id: "event_bus"
          title: "异步事件总线"
          subtitle: "削峰填谷 · 最终一致"
          col: 6.3
          span: 4.2
          shape: "queue"
    - id: "storage"
      name: "存储层"
      tone: "purple"
      nodes:
        - id: "primary_db"
          title: "事务主库 (PostgreSQL)"
          subtitle: "ACID 强一致存储"
          col: 3.5
          span: 5.0
          shape: "database"
          featured: true
  edges:
    - { id: "e1", from: "gateway", to: "core_svc", label: "gRPC 请求", kind: "main", step: 1 }
    - { id: "e2", from: "core_svc", to: "primary_db", label: "写入状态", kind: "main", step: 2 }
    - { id: "e3", from: "core_svc", to: "event_bus", label: "发布事件", kind: "dashed" }
  legend:
    - { kind: "main", label: "核心主链路" }
    - { kind: "dashed", label: "异步事件流" }
"#;

const MINDMAP_TEMPLATE: &str = r#"version: "0.1"
meta:
  slug: "__SLUG__"
  title: "项目技术方案思维导图"
  subtitle: "围绕核心目标拆分架构模块与里程碑"

theme:
  preset: "editorial-light"

diagram:
  kind: "mindmap"
  layout: "balanced"
  root:
    id: "root"
    title: "核心主题"
    note: "一句话价值主张"
    children:
      - id: "b_arch"
        title: "核心架构"
        tone: "blue"
        side: "right"
        badge: "P0"
        children:
          - { id: "a1", title: "声明式数据模型", note: "YAML / JSON 双编码" }
          - { id: "a2", title: "确定性布局渲染", note: "毫秒级纯矢量输出" }
      - id: "b_quality"
        title: "质量保障"
        tone: "green"
        side: "right"
        children:
          - { id: "q1", title: "自动化几何质检" }
          - { id: "q2", title: "多端像素一致性" }
      - id: "b_workflow"
        title: "协作工作流"
        tone: "purple"
        side: "left"
        children:
          - { id: "w1", title: "AI Agent 自动生成" }
          - { id: "w2", title: "桌面端交互微调" }
      - id: "b_delivery"
        title: "交付形态"
        tone: "amber"
        side: "left"
        children:
          - { id: "d1", title: "单二进制 CLI + MCP" }
          - { id: "d2", title: "SVG / PNG / PDF 导出" }
"#;

const SEQUENCE_TEMPLATE: &str = r#"version: "0.1"
meta:
  slug: "__SLUG__"
  title: "核心接口调用时序图"
  subtitle: "客户端经网关访问后端服务与数据库的完整同步交互"

theme:
  preset: "editorial-light"

diagram:
  kind: "sequence"
  autonumber: true
  participants:
    - { id: "client", label: "客户端", kind: "client", tone: "blue" }
    - { id: "api", label: "API 服务", kind: "service", tone: "green" }
    - { id: "db", label: "主数据库", kind: "database", tone: "purple" }
  events:
    - { type: "message", from: "client", to: "api", label: "POST /v1/orders", kind: "sync", activate: true }
    - { type: "message", from: "api", to: "db", label: "INSERT order_record", kind: "sync", activate: true }
    - type: "group"
      kind: "alt"
      label: "写入成功"
      events:
        - { type: "message", from: "db", to: "api", label: "COMMIT OK", kind: "return", deactivate: true }
        - { type: "message", from: "api", to: "client", label: "201 Created", kind: "return", deactivate: true }
      else_branches:
        - label: "唯一键冲突"
          events:
            - { type: "message", from: "db", to: "api", label: "DuplicateKeyError", kind: "error" }
            - { type: "message", from: "api", to: "client", label: "409 Conflict", kind: "error" }
"#;

const FLOWCHART_TEMPLATE: &str = r#"version: "0.1"
meta:
  slug: "__SLUG__"
  title: "业务审批与执行流程图"
  subtitle: "包含条件分流、异常处理与核心履约子域"

theme:
  preset: "editorial-light"

diagram:
  kind: "flowchart"
  direction: "tb"
  groups:
    - { id: "sg_core", title: "核心处理域", tone: "blue" }
  nodes:
    - { id: "start", label: "开始：接收任务", shape: "start" }
    - { id: "validate", label: "参数校验与权限检查", shape: "decision", group: "sg_core" }
    - { id: "process", label: "执行核心业务逻辑", shape: "process", group: "sg_core" }
    - { id: "persist", label: "结果写入主库", shape: "database", group: "sg_core" }
    - { id: "reject", label: "记录告警并返回拒绝", shape: "process" }
    - { id: "done", label: "结束：返回响应", shape: "end" }
  edges:
    - { from: "start", to: "validate", kind: "main" }
    - { from: "validate", to: "process", label: "校验通过", kind: "main" }
    - { from: "validate", to: "reject", label: "参数非法", kind: "error" }
    - { from: "process", to: "persist", kind: "main" }
    - { from: "persist", to: "done", label: "成功", kind: "main" }
    - { from: "reject", to: "done" }
"#;

const CLASS_TEMPLATE: &str = r#"version: "0.1"
meta:
  slug: "__SLUG__"
  title: "领域服务 UML 类图"
  subtitle: "接口契约、实现类与聚合实体关系"

theme:
  preset: "editorial-light"

diagram:
  kind: "class"
  direction: "tb"
  packages:
    - { id: "pkg_core", title: "domain::core", tone: "blue" }
  classes:
    - id: "repo"
      name: "OrderRepository"
      stereotype: "trait"
      package: "pkg_core"
      methods:
        - { visibility: "public", name: "find(id: Uuid) -> Option<Order>" }
        - { visibility: "public", name: "save(order: &Order) -> Result<()>" }
    - id: "pg_repo"
      name: "PostgresOrderRepo"
      stereotype: "struct"
      package: "pkg_core"
      attributes:
        - { visibility: "private", name: "pool: PgPool" }
      methods:
        - { visibility: "public", name: "find(id: Uuid) -> Option<Order>" }
        - { visibility: "public", name: "save(order: &Order) -> Result<()>" }
    - id: "order"
      name: "Order"
      stereotype: "class"
      package: "pkg_core"
      attributes:
        - { visibility: "public", name: "id: Uuid" }
        - { visibility: "private", name: "total_cents: i64" }
      methods:
        - { visibility: "public", name: "mark_paid()" }
  relations:
    - { from: "pg_repo", to: "repo", kind: "realization", label: "implements" }
    - { from: "repo", to: "order", kind: "dependency", label: "persists" }
"#;

const ER_TEMPLATE: &str = r#"version: "0.1"
meta:
  slug: "__SLUG__"
  title: "核心业务实体 ER 关系图"
  subtitle: "用户、订单与明细表的主外键与基数约束"

theme:
  preset: "editorial-light"

diagram:
  kind: "er"
  direction: "tb"
  entities:
    - id: "users"
      name: "users"
      tone: "blue"
      columns:
        - { name: "id", data_type: "UUID", key: "pk" }
        - { name: "email", data_type: "VARCHAR(128)", key: "uk" }
        - { name: "created_at", data_type: "TIMESTAMPTZ" }
    - id: "orders"
      name: "orders"
      tone: "green"
      columns:
        - { name: "id", data_type: "UUID", key: "pk" }
        - { name: "user_id", data_type: "UUID", key: "fk" }
        - { name: "total_cents", data_type: "BIGINT" }
    - id: "order_items"
      name: "order_items"
      tone: "purple"
      columns:
        - { name: "id", data_type: "UUID", key: "pk" }
        - { name: "order_id", data_type: "UUID", key: "fk" }
        - { name: "sku", data_type: "VARCHAR(64)" }
        - { name: "qty", data_type: "INT" }
  relations:
    - { from: "users", to: "orders", from_card: "one", to_card: "zero_or_more", label: "places" }
    - { from: "orders", to: "order_items", from_card: "one", to_card: "one_or_more", label: "contains" }
"#;

const STATE_TEMPLATE: &str = r#"version: "0.1"
meta:
  slug: "__SLUG__"
  title: "工单处理有限状态机"
  subtitle: "覆盖初始化、审核判断、重试自转移与终止态"

theme:
  preset: "editorial-light"

diagram:
  kind: "state"
  direction: "tb"
  states:
    - { id: "init", label: "Start", kind: "initial" }
    - { id: "draft", label: "草稿 (Draft)", entry_action: "initForm()", tone: "slate" }
    - { id: "review", label: "审批中 (InReview)", entry_action: "assignReviewer()", tone: "blue" }
    - { id: "approved", label: "已通过 (Approved)", tone: "green" }
    - { id: "rejected", label: "已驳回 (Rejected)", tone: "red" }
    - { id: "done", label: "End", kind: "final" }
  transitions:
    - { from: "init", to: "draft", kind: "main" }
    - { from: "draft", to: "review", event: "submit", kind: "main" }
    - { from: "review", to: "review", event: "request_info", kind: "dashed" }
    - { from: "review", to: "approved", event: "approve", kind: "main" }
    - { from: "review", to: "rejected", event: "reject", kind: "error" }
    - { from: "approved", to: "done", kind: "main" }
    - { from: "rejected", to: "done" }
"#;

const C4_TEMPLATE: &str = r#"version: "0.1"
meta:
  slug: "__SLUG__"
  title: "SaaS 平台 C4 容器架构图"
  subtitle: "核心系统边界、服务容器、数据存储与外部依赖"

theme:
  preset: "editorial-light"

diagram:
  kind: "c4"
  level: "container"
  direction: "tb"
  boundaries:
    - { id: "b_sys", title: "核心业务平台", kind: "system", tone: "blue" }
  elements:
    - { id: "user", name: "平台用户", kind: "person", description: "通过浏览器访问系统并完成业务操作", tone: "blue" }
    - { id: "web", name: "Web 应用", kind: "container", technology: "React / TypeScript", description: "单页控制台与实时视图", boundary: "b_sys", tone: "teal" }
    - { id: "api", name: "核心 API 服务", kind: "container", technology: "Rust / Axum", description: "处理鉴权、领域逻辑与事务编排", boundary: "b_sys", tone: "green" }
    - { id: "db", name: "主关系数据库", kind: "database", technology: "PostgreSQL", description: "持久化核心业务实体", boundary: "b_sys", tone: "purple" }
    - { id: "ext_auth", name: "身份认证提供商", kind: "external_system", technology: "OIDC / OAuth2", description: "单点登录与令牌签发", tone: "slate" }
  relations:
    - { from: "user", to: "web", label: "浏览与操作", technology: "HTTPS", kind: "main" }
    - { from: "web", to: "api", label: "请求业务 API", technology: "HTTPS / JSON", kind: "main" }
    - { from: "api", to: "db", label: "读写数据", technology: "SQL / TLS", kind: "main" }
    - { from: "api", to: "ext_auth", label: "校验令牌", technology: "OIDC", kind: "dashed" }
"#;

const GANTT_TEMPLATE: &str = r#"version: "0.1"
meta:
  slug: "__SLUG__"
  title: "项目里程碑甘特图"
  subtitle: "核心需求评审、并行研发与上线发布计划"

theme:
  preset: "editorial-light"

diagram:
  kind: "gantt"
  today: "2026-04-18"
  sections:
    - { id: "sec_plan", title: "规划与设计", tone: "blue" }
    - { id: "sec_build", title: "研发与交付", tone: "green" }
  tasks:
    - { id: "t_spec", label: "需求与架构设计", section: "sec_plan", start: "2026-04-01", duration: "12d", status: "done", progress: 100, owner: "@arch" }
    - { id: "t_backend", label: "核心服务实现", section: "sec_build", after: ["t_spec"], duration: "18d", status: "active", progress: 60, owner: "@core" }
    - { id: "t_qa", label: "集成测试与压测", section: "sec_build", after: ["t_backend"], duration: "10d", status: "critical", owner: "@qa" }
    - { id: "m_release", label: "正式发布上线", section: "sec_build", after: ["t_qa"], status: "milestone", owner: "GA" }
  dependencies:
    - { from: "t_spec", to: "t_backend", kind: "main" }
    - { from: "t_qa", to: "m_release", kind: "main" }
"#;

/// Generates a minimal, valid, 0-lint starter YAML string for `kind`.
#[must_use]
pub fn starter_yaml(kind: DiagramKind, slug: &str) -> String {
  let clean_slug = if slug.trim().is_empty() {
    "diagram"
  } else {
    slug.trim()
  };
  let tpl = match kind {
    DiagramKind::Arch => ARCH_TEMPLATE,
    DiagramKind::Mindmap => MINDMAP_TEMPLATE,
    DiagramKind::Sequence => SEQUENCE_TEMPLATE,
    DiagramKind::Flowchart => FLOWCHART_TEMPLATE,
    DiagramKind::Class => CLASS_TEMPLATE,
    DiagramKind::Er => ER_TEMPLATE,
    DiagramKind::State => STATE_TEMPLATE,
    DiagramKind::C4 => C4_TEMPLATE,
    DiagramKind::Gantt => GANTT_TEMPLATE,
  };
  tpl.replace("__SLUG__", clean_slug)
}

/// Converts a starter template into pretty JSON if `as_json` is true.
pub fn starter_content(kind: DiagramKind, slug: &str, as_json: bool) -> Result<String, String> {
  let yaml = starter_yaml(kind, slug);
  if !as_json {
    return Ok(yaml);
  }
  let doc = Document::from_yaml(&yaml).map_err(|e| e.to_string())?;
  doc.to_json_pretty().map_err(|e| e.to_string())
}
