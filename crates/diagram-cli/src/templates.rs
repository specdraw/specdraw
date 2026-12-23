//! Zero-lint starter templates for `diagram-cli init` and MCP `diagram_init`.

use diagram_core::ir::{DiagramKind, Document};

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
