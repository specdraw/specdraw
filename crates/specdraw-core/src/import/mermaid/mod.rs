//! One-way Mermaid importer to canonical IR v0.1.
//!
//! Converts mainstream real-world Mermaid sources (`flowchart` / `graph`,
//! `sequenceDiagram`, `classDiagram`, `erDiagram`, and `stateDiagram-v2`) into
//! clean, idiomatic `.specdraw.yaml` documents without external regex or parser
//! crates so the importer stays fast, deterministic, and `wasm32-unknown-unknown`
//! compatible.

mod class;
mod er;
mod flowchart;
mod sequence;
mod state;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ir::{Document, FlowDirection, ThemePreset, Tone};

/// Recognized Mermaid diagram family supported by the importer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MermaidKind {
  Flowchart,
  Sequence,
  Class,
  Er,
  State,
}

/// Optional overrides applied while importing Mermaid input.
#[derive(Debug, Clone, Default)]
pub struct MermaidImportOptions {
  /// Explicit title overriding any frontmatter or `title:` directive.
  pub title: Option<String>,
  /// Explicit slug overriding the auto-generated slug.
  pub slug: Option<String>,
  /// Target theme preset for the imported document.
  pub theme: ThemePreset,
}

/// Non-fatal import diagnostic for skipped directives or degraded Mermaid constructs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportWarning {
  /// 1-based source line number where the warning originated.
  pub line: usize,
  /// Machine-readable warning code.
  pub code: String,
  /// Human-readable explanation.
  pub message: String,
}

impl ImportWarning {
  pub(super) fn new(line: usize, code: impl Into<String>, message: impl Into<String>) -> Self {
    Self {
      line,
      code: code.into(),
      message: message.into(),
    }
  }
}

/// Successful output of [`import_mermaid`].
#[derive(Debug, Clone)]
pub struct MermaidImportResult {
  pub document: Document,
  pub source_kind: MermaidKind,
  pub warnings: Vec<ImportWarning>,
}

/// Fatal errors emitted when Mermaid input cannot be recognized or parsed.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ImportError {
  #[error("empty Mermaid input")]
  EmptyInput,
  #[error("unsupported or unrecognized Mermaid diagram header: '{0}'")]
  UnsupportedDiagram(String),
  #[error("Mermaid parse error at line {line}: {message}")]
  ParseError { line: usize, message: String },
}

/// Logical source line retaining its original 1-based line number.
#[derive(Debug, Clone)]
pub(super) struct SourceLine {
  pub(super) line_no: usize,
  pub(super) text: String,
}

pub(super) const GROUP_TONES: [Tone; 5] = [
  Tone::Blue,
  Tone::Teal,
  Tone::Purple,
  Tone::Amber,
  Tone::Slate,
];

/// Converts a supported Mermaid diagram string into an IR v0.1 [`Document`].
pub fn import_mermaid(
  input: &str,
  options: &MermaidImportOptions,
) -> Result<MermaidImportResult, ImportError> {
  let (frontmatter_title, lines) = preprocess_source(input);
  let Some((first_idx, first_line)) = lines.iter().enumerate().find(|(_, l)| !l.text.is_empty())
  else {
    return Err(ImportError::EmptyInput);
  };

  let header_raw = first_line.text.trim();
  let header_lower = header_raw.to_ascii_lowercase();
  let body = &lines[first_idx + 1..];

  if header_lower == "flowchart"
    || header_lower.starts_with("flowchart ")
    || header_lower == "graph"
    || header_lower.starts_with("graph ")
  {
    flowchart::parse_flowchart(header_raw, body, frontmatter_title, options)
  } else if header_lower == "sequencediagram" || header_lower.starts_with("sequencediagram ") {
    sequence::parse_sequence(body, frontmatter_title, options)
  } else if header_lower == "classdiagram"
    || header_lower.starts_with("classdiagram ")
    || header_lower == "classdiagram-v2"
    || header_lower.starts_with("classdiagram-v2 ")
  {
    class::parse_class(body, frontmatter_title, options)
  } else if header_lower == "erdiagram" || header_lower.starts_with("erdiagram ") {
    er::parse_er(body, frontmatter_title, options)
  } else if header_lower == "statediagram-v2"
    || header_lower.starts_with("statediagram-v2 ")
    || header_lower == "statediagram"
    || header_lower.starts_with("statediagram ")
  {
    state::parse_state(body, frontmatter_title, options)
  } else {
    Err(ImportError::UnsupportedDiagram(header_raw.to_owned()))
  }
}

/// Helper summarizing warning counts by code (useful for structured CLI/MCP telemetry).
#[must_use]
pub fn warning_code_histogram(warnings: &[ImportWarning]) -> BTreeMap<String, usize> {
  let mut map = BTreeMap::new();
  for w in warnings {
    *map.entry(w.code.clone()).or_insert(0) += 1;
  }
  map
}

// ============================================================================
// Shared Preprocessing & Lexing Helpers
// ============================================================================

fn preprocess_source(input: &str) -> (Option<String>, Vec<SourceLine>) {
  let raw_lines: Vec<&str> = input.lines().collect();
  let mut start = 0usize;
  let mut end = raw_lines.len();

  // Strip optional leading/trailing markdown code fences (```mermaid ... ```).
  while start < end && raw_lines[start].trim().is_empty() {
    start += 1;
  }
  if start < end && raw_lines[start].trim().starts_with("```") {
    start += 1;
    while end > start && raw_lines[end - 1].trim().is_empty() {
      end -= 1;
    }
    if end > start && raw_lines[end - 1].trim() == "```" {
      end -= 1;
    }
  }

  // Extract optional Mermaid YAML frontmatter (`---\ntitle: ...\n---`).
  let mut frontmatter_title: Option<String> = None;
  while start < end && raw_lines[start].trim().is_empty() {
    start += 1;
  }
  if start < end
    && raw_lines[start].trim() == "---"
    && let Some(rel_close) = raw_lines[start + 1..end]
      .iter()
      .position(|l| l.trim() == "---")
  {
    let close_idx = start + 1 + rel_close;
    for fm_line in &raw_lines[start + 1..close_idx] {
      let trimmed = fm_line.trim();
      if let Some(rest) = strip_prefix_ci(trimmed, "title:") {
        let val = unquote_label(rest.trim());
        if !val.is_empty() {
          frontmatter_title = Some(val);
        }
      }
    }
    start = close_idx + 1;
  }

  let mut out = Vec::new();
  for (offset, raw) in raw_lines[start..end].iter().enumerate() {
    let line_no = start + offset + 1;
    let cleaned = strip_mermaid_comment(raw).trim().to_owned();
    if cleaned.is_empty() {
      continue;
    }
    out.push(SourceLine {
      line_no,
      text: cleaned,
    });
  }

  (frontmatter_title, out)
}

/// Strips `%% ...` comments outside quoted strings.
fn strip_mermaid_comment(line: &str) -> &str {
  let bytes = line.as_bytes();
  let mut in_quotes = false;
  let mut i = 0;
  while i < bytes.len() {
    let b = bytes[i];
    if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
      in_quotes = !in_quotes;
    } else if !in_quotes && b == b'%' && i + 1 < bytes.len() && bytes[i + 1] == b'%' {
      return &line[..i];
    }
    i += 1;
  }
  line
}

/// Splits a statement line on top-level `;` delimiters (ignoring semicolons inside quotes/brackets).
pub(super) fn split_statements(line: &str) -> Vec<&str> {
  let mut parts = Vec::new();
  let mut start = 0usize;
  let mut in_quotes = false;
  let mut paren = 0i32;
  let mut bracket = 0i32;
  let mut brace = 0i32;

  let bytes = line.as_bytes();
  for (idx, &b) in bytes.iter().enumerate() {
    if b == b'"' && (idx == 0 || bytes[idx - 1] != b'\\') {
      in_quotes = !in_quotes;
    } else if !in_quotes {
      match b {
        b'(' => paren += 1,
        b')' => paren = (paren - 1).max(0),
        b'[' => bracket += 1,
        b']' => bracket = (bracket - 1).max(0),
        b'{' => brace += 1,
        b'}' => brace = (brace - 1).max(0),
        b';' if paren == 0 && bracket == 0 && brace == 0 => {
          let seg = line[start..idx].trim();
          if !seg.is_empty() {
            parts.push(seg);
          }
          start = idx + 1;
        }
        _ => {}
      }
    }
  }
  let tail = line[start..].trim();
  if !tail.is_empty() {
    parts.push(tail);
  }
  parts
}

pub(super) fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
  if s.len() < prefix.len() {
    return None;
  }
  let head = s.get(..prefix.len())?;
  if head.eq_ignore_ascii_case(prefix) {
    Some(&s[prefix.len()..])
  } else {
    None
  }
}

pub(super) fn unquote_label(raw: &str) -> String {
  let trimmed = raw.trim();
  if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
    trimmed[1..trimmed.len() - 1]
      .replace("\\\"", "\"")
      .replace("\\n", "\n")
      .trim()
      .to_owned()
  } else if trimmed.len() >= 2
    && ((trimmed.starts_with('\'') && trimmed.ends_with('\''))
      || (trimmed.starts_with('`') && trimmed.ends_with('`')))
  {
    trimmed[1..trimmed.len() - 1].trim().to_owned()
  } else {
    trimmed.to_owned()
  }
}

/// Converts HTML `<br>`, `<br/>`, `<br />` tags and escaped `\n` into newline-separated lines.
pub(super) fn normalize_multiline_text(raw: &str) -> Vec<String> {
  let unquoted = unquote_label(raw);
  let mut normalized = String::with_capacity(unquoted.len());
  let chars: Vec<char> = unquoted.chars().collect();
  let mut i = 0;
  while i < chars.len() {
    if chars[i] == '<' {
      let rest: String = chars[i..].iter().collect();
      if let Some(close) = rest.find('>') {
        let tag = rest[1..close].trim().to_ascii_lowercase();
        if tag == "br" || tag == "br/" || tag == "br /" {
          normalized.push('\n');
          i += close + 1;
          continue;
        }
      }
    }
    normalized.push(chars[i]);
    i += 1;
  }
  normalized
    .lines()
    .map(|l| l.trim().to_owned())
    .filter(|l| !l.is_empty())
    .collect()
}

pub(super) fn split_label_and_subtitle(raw: &str) -> (String, Option<String>) {
  let lines = normalize_multiline_text(raw);
  match lines.as_slice() {
    [] => (String::new(), None),
    [single] => (single.clone(), None),
    [first, rest @ ..] => (first.clone(), Some(rest.join(" · "))),
  }
}

pub(super) fn slugify(raw: &str, fallback: &str) -> String {
  let mut out = String::new();
  let mut prev_dash = false;
  for ch in raw.chars() {
    if ch.is_ascii_alphanumeric() {
      out.push(ch.to_ascii_lowercase());
      prev_dash = false;
    } else if !prev_dash && !out.is_empty() {
      out.push('-');
      prev_dash = true;
    }
  }
  let trimmed = out.trim_matches('-').to_owned();
  if trimmed.is_empty() {
    fallback.to_owned()
  } else {
    trimmed
  }
}

pub(super) fn sanitize_id(raw: &str, fallback_prefix: &str, seq: &mut usize) -> String {
  let mut out = String::new();
  for ch in raw.chars() {
    if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
      out.push(ch);
    } else if (ch.is_whitespace() || ch == '.' || ch == ':')
      && !out.ends_with('_')
      && !out.is_empty()
    {
      out.push('_');
    }
  }
  let cleaned = out.trim_matches('_').to_owned();
  if cleaned.is_empty() {
    *seq += 1;
    format!("{fallback_prefix}_{seq}")
  } else {
    cleaned
  }
}

pub(super) fn parse_direction_token(raw: &str) -> Option<FlowDirection> {
  match raw
    .trim()
    .trim_end_matches(';')
    .to_ascii_uppercase()
    .as_str()
  {
    "TB" | "TD" => Some(FlowDirection::Tb),
    "LR" => Some(FlowDirection::Lr),
    "RL" => Some(FlowDirection::Rl),
    "BT" => Some(FlowDirection::Bt),
    _ => None,
  }
}

pub(super) fn parse_classdef_tone(rest: &str) -> Option<(String, Tone)> {
  let mut parts = rest.trim().splitn(2, char::is_whitespace);
  let name = parts.next()?.trim().to_owned();
  let props = parts.next()?.to_ascii_lowercase();
  if name.is_empty() {
    return None;
  }
  let tone = if props.contains("red")
    || props.contains("#f87")
    || props.contains("#ef4")
    || props.contains("#dc2")
    || props.contains("#fee")
    || props.contains("#fca")
  {
    Tone::Red
  } else if props.contains("green")
    || props.contains("#10b")
    || props.contains("#22c")
    || props.contains("#16a")
    || props.contains("#dcf")
    || props.contains("#d1f")
  {
    Tone::Green
  } else if props.contains("amber")
    || props.contains("orange")
    || props.contains("yellow")
    || props.contains("#f59")
    || props.contains("#fef")
  {
    Tone::Amber
  } else if props.contains("purple")
    || props.contains("violet")
    || props.contains("#8b5")
    || props.contains("#7c3")
    || props.contains("#ede")
  {
    Tone::Purple
  } else if props.contains("teal")
    || props.contains("cyan")
    || props.contains("#14b")
    || props.contains("#0d9")
    || props.contains("#ccf")
  {
    Tone::Teal
  } else if props.contains("blue")
    || props.contains("#256")
    || props.contains("#3b8")
    || props.contains("#dbe")
  {
    Tone::Blue
  } else {
    Tone::Slate
  };
  Some((name, tone))
}

pub(super) fn skip_ws(s: &str, mut pos: usize) -> usize {
  let bytes = s.as_bytes();
  while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
    pos += 1;
  }
  pos
}

/// Finds `close` outside double-quoted strings.
pub(super) fn find_closing_delim(s: &str, close: &str) -> Option<usize> {
  let bytes = s.as_bytes();
  let cbytes = close.as_bytes();
  let mut in_quotes = false;
  let mut i = 0;
  while i + cbytes.len() <= bytes.len() {
    let b = bytes[i];
    if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
      in_quotes = !in_quotes;
      i += 1;
      continue;
    }
    if !in_quotes && &bytes[i..i + cbytes.len()] == cbytes {
      return Some(i);
    }
    i += 1;
  }
  None
}

/// Splits a line at the first standalone `:` outside quotes (ignoring `::` and `:::`).
pub(super) fn split_single_colon(s: &str) -> Option<(&str, &str)> {
  let bytes = s.as_bytes();
  let mut in_quotes = false;
  for (i, &b) in bytes.iter().enumerate() {
    if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
      in_quotes = !in_quotes;
      continue;
    }
    if !in_quotes && b == b':' {
      let prev_colon = i > 0 && bytes[i - 1] == b':';
      let next_colon = i + 1 < bytes.len() && bytes[i + 1] == b':';
      if !prev_colon && !next_colon {
        return Some((&s[..i], &s[i + 1..]));
      }
    }
  }
  None
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::ir::{
    Cardinality, ClassRelationKind, ClassStereotype, Diagram, EdgeKind, ErKeyKind, FlowShape,
    MessageKind, NotePosition, ParticipantKind, SeqEvent, SeqGroupKind, StateKind, Visibility,
  };
  #[cfg(feature = "bundled-fonts")]
  use crate::render::Engine;

  #[test]
  fn imports_rich_mermaid_flowchart_with_subgraphs_shapes_chains_and_cycles() {
    let mmd = r#"
```mermaid
---
title: 订单聚合支付流程图
---
%% Example real-world Mermaid flowchart
flowchart TB
  start([开始：用户提交订单]) ==> auth[网关鉴权与限流]
  auth -->|通过| risk{实时风控评分}
  auth --x|鉴权拒绝| finish([结束：返回结果])
  subgraph sg_pay["风控与支付子系统"]
    direction LR
    risk -->|低风险| pay_req[[聚合支付编排]]
    risk -.->|高风险| manual[/人工复核工单/]
    manual --> pay_req
    pay_req --> pay_cb{三方回调校验}
    pay_cb -- 超时/失败 --> retry[幂等重试]
    retry -. 重试 <= 3 次 .-> pay_req
  end
  subgraph sg_store [事务存储与通知]
    pay_cb ==>|支付成功| db[(订单主库 PG<br/>主从同步)]
    db --> mq>OrderPaid 队列]
    mq --> wh[仓储拣货] & notify[履约通知]
  end
  wh & notify --> finish
  classDef danger fill:#fee,stroke:#ef4444
  class retry danger
  style start fill:#dcfce7
```
"#;

    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import ok");
    assert_eq!(res.source_kind, MermaidKind::Flowchart);
    assert_eq!(res.document.meta.title, "订单聚合支付流程图");
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "SUBGRAPH_DIRECTION_IGNORED")
    );
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "STYLE_DIRECTIVE_SIMPLIFIED")
    );
    assert!(res.warnings.iter().any(|w| w.code == "DIRECTIVE_SKIPPED"));

    let Diagram::Flowchart(flow) = &res.document.diagram else {
      panic!("expected flowchart");
    };
    assert_eq!(flow.direction, FlowDirection::Tb);
    assert_eq!(flow.groups.len(), 2);

    let find_node = |id: &str| {
      flow
        .nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap_or_else(|| panic!("missing node {id}"))
    };
    assert_eq!(find_node("start").shape, FlowShape::Start);
    assert_eq!(find_node("finish").shape, FlowShape::End);
    assert_eq!(find_node("risk").shape, FlowShape::Decision);
    assert_eq!(find_node("pay_req").shape, FlowShape::Subroutine);
    assert_eq!(find_node("manual").shape, FlowShape::Io);
    assert_eq!(find_node("db").shape, FlowShape::Database);
    assert_eq!(find_node("db").subtitle.as_deref(), Some("主从同步"));
    assert_eq!(find_node("mq").shape, FlowShape::Queue);
    assert_eq!(find_node("retry").tone, Some(Tone::Red));

    assert!(flow.edges.iter().any(|e| e.from == "mq" && e.to == "wh"));
    assert!(
      flow
        .edges
        .iter()
        .any(|e| e.from == "mq" && e.to == "notify")
    );
    assert!(
      flow
        .edges
        .iter()
        .any(|e| e.from == "wh" && e.to == "finish")
    );
    assert!(
      flow
        .edges
        .iter()
        .any(|e| e.from == "notify" && e.to == "finish")
    );
    assert!(
      flow
        .edges
        .iter()
        .any(|e| e.from == "auth" && e.to == "finish" && e.kind == EdgeKind::Error)
    );
    assert!(
      flow
        .edges
        .iter()
        .any(|e| e.from == "retry" && e.to == "pay_req" && e.kind == EdgeKind::Dashed)
    );

    let yaml = res.document.to_yaml().expect("to yaml");
    let reparsed = Document::from_yaml(&yaml).expect("reparse yaml");
    assert_eq!(reparsed, res.document);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered = engine.render(&res.document).expect("render imported flow");
      assert!(
        rendered.report.ok,
        "imported flowchart should pass all 8 lint gates, got: {:?}",
        rendered.report.diagnostics
      );
      assert!(rendered.svg.starts_with("<svg "));
    }
  }

  #[test]
  fn imports_flowchart_directions_chains_subgraph_edges_and_id_collisions() {
    let mmd = r#"
graph LR
  A[Start] --> B[Middle] --> C[Done]; C -.-> A
  subgraph A["Collision Group"]
    X[Inside]
  end
  subgraph EmptyGrp["Empty Group"]
  end
  B --> A
  X --> C
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import ok");
    let Diagram::Flowchart(flow) = &res.document.diagram else {
      panic!("expected flowchart");
    };
    assert_eq!(flow.direction, FlowDirection::Lr);
    assert!(flow.groups.iter().any(|g| g.id == "sg_A"));
    assert!(!flow.groups.iter().any(|g| g.title == "Empty Group"));
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "EMPTY_SUBGRAPH_DROPPED")
    );
    let ir_rep = res.document.validate();
    assert!(
      ir_rep.ok,
      "expected valid IR, got: {:?}",
      ir_rep.diagnostics
    );
  }

  #[test]
  fn imports_subgraph_targeted_edges_cleanly() {
    let mmd = r#"
flowchart TB
  entry[Gateway] --> sg_backend
  subgraph sg_backend["Backend Cluster"]
    svc[API Service] --> db[(Primary DB)]
  end
  sg_backend --> audit[Audit Log]
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import ok");
    let Diagram::Flowchart(flow) = &res.document.diagram else {
      panic!("expected flowchart");
    };
    assert!(
      flow
        .edges
        .iter()
        .any(|e| e.from == "entry" && e.to == "svc")
    );
    assert!(flow.edges.iter().any(|e| e.from == "db" && e.to == "audit"));
    assert_eq!(
      warning_code_histogram(&res.warnings).get("SUBGRAPH_EDGE_REMAPPED"),
      Some(&2)
    );
    assert!(res.document.validate().ok);
  }

  #[test]
  fn imports_rich_mermaid_sequence_with_nested_fragments_activations_and_notes() {
    let mmd = r#"
sequenceDiagram
  autonumber
  title: OAuth2 PKCE 授权交换时序图
  actor U as 用户终端
  participant App as Web 应用<br/>SPA Client
  box LightBlue Auth Core
    participant Auth as 认证服务
    participant DB as 用户数据库 @{ "type": "database" }
  end
  U->>+App: 点击登录按钮
  App->>Auth: GET /authorize (PKCE challenge)
  Auth-->>App: 302 重定向至登录页
  loop 最多 3 次凭据校验
    U->>+Auth: 提交账号与动态口令
    Auth->>DB: 查询用户与 MFA 状态
    alt 校验成功
      DB-->>Auth: 返回用户档案
      Auth->>Auth: 签发一次性 Authorization Code
      Auth-->>-App: 302 callback?code=...
    else 凭据错误
      DB--xAuth: 校验失败计数 +1
      Auth--xU: 401 提示重试
    end
  end
  == Token 兑换阶段 ==
  App->>+Auth: POST /oauth/token (code + verifier)
  Note over App,Auth: 校验 SHA256(verifier) == challenge
  Auth--)Audit: 异步写入登录审计事件
  Auth-->>-App: 200 Access Token + Refresh Token
  deactivate App
  Note right of U: 会话建立完成<br/>跳转控制台首页
"#;

    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import ok");
    assert_eq!(res.source_kind, MermaidKind::Sequence);
    assert_eq!(res.document.meta.title, "OAuth2 PKCE 授权交换时序图");
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "SEQUENCE_BOX_UNWRAPPED")
    );

    let Diagram::Sequence(seq) = &res.document.diagram else {
      panic!("expected sequence");
    };
    assert!(seq.autonumber);
    assert_eq!(seq.participants.len(), 5);
    assert_eq!(seq.participants[0].kind, ParticipantKind::Actor);
    assert_eq!(seq.participants[1].subtitle.as_deref(), Some("SPA Client"));
    assert_eq!(seq.participants[3].kind, ParticipantKind::Database);
    assert_eq!(seq.participants[4].id, "Audit");

    assert!(seq.events.iter().any(|e| matches!(
      e,
      SeqEvent::Group(g) if g.kind == SeqGroupKind::Loop
        && g.events.iter().any(|inner| matches!(inner, SeqEvent::Group(alt) if alt.kind == SeqGroupKind::Alt && alt.else_branches.len() == 1))
    )));
    assert!(
      seq
        .events
        .iter()
        .any(|e| matches!(e, SeqEvent::Divider(d) if d.label.contains("Token")))
    );
    assert!(seq.events.iter().any(|e| matches!(
      e,
      SeqEvent::Message(m) if m.to == "Audit" && m.kind == MessageKind::Async
    )));
    assert!(seq.events.iter().any(|e| matches!(
      e,
      SeqEvent::Note(n) if n.position == NotePosition::Over && n.over == vec!["App", "Auth"]
    )));

    let yaml = res.document.to_yaml().expect("to yaml");
    let reparsed = Document::from_yaml(&yaml).expect("reparse yaml");
    assert_eq!(reparsed, res.document);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered = engine.render(&res.document).expect("render imported seq");
      assert!(
        rendered.report.ok,
        "imported sequence should pass all 8 lint gates, got: {:?}",
        rendered.report.diagnostics
      );
      assert!(rendered.svg.starts_with("<svg "));
    }
  }

  #[test]
  fn imports_sequence_par_critical_opt_break_and_rect_flattening() {
    let mmd = r#"
sequenceDiagram
  participant API
  participant Cache
  participant DB
  opt 缓存预热开关开启
    rect rgb(240, 248, 255)
      API->>Cache: GET key
    end
  end
  par 并行查询
    API->>Cache: 读取热点数据
  and 异步降级
    API->>DB: 读取主库快照
  end
  critical 分布式锁段
    API->>DB: UPDATE balance
  option 锁超时
    API--xDB: 回滚事务
  end
  break 熔断触发
    API--xAPI: 快速失败
  end
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import ok");
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "SEQUENCE_RECT_FLATTENED")
    );
    let Diagram::Sequence(seq) = &res.document.diagram else {
      panic!("expected sequence");
    };
    assert_eq!(seq.events.len(), 4);
    assert!(res.document.validate().ok);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let report = engine.validate(&res.document);
      assert!(
        report.ok,
        "unexpected lint errors: {:?}",
        report.diagnostics
      );
    }
  }

  #[test]
  fn rejects_empty_and_unsupported_mermaid_inputs_cleanly() {
    assert_eq!(
      import_mermaid("   \n%% comment only\n", &MermaidImportOptions::default()).unwrap_err(),
      ImportError::EmptyInput
    );
    assert!(matches!(
      import_mermaid("gantt\n  title Schedule", &MermaidImportOptions::default()),
      Err(ImportError::UnsupportedDiagram(_))
    ));
    assert!(matches!(
      import_mermaid(
        "flowchart TB\n  %% no nodes",
        &MermaidImportOptions::default()
      ),
      Err(ImportError::ParseError { .. })
    ));
    assert!(matches!(
      import_mermaid(
        "sequenceDiagram\n  participant A",
        &MermaidImportOptions::default()
      ),
      Err(ImportError::ParseError { .. })
    ));
    assert!(matches!(
      import_mermaid(
        "classDiagram\n  %% empty class diagram",
        &MermaidImportOptions::default()
      ),
      Err(ImportError::ParseError { .. })
    ));
    assert!(matches!(
      import_mermaid(
        "erDiagram\n  %% empty er diagram",
        &MermaidImportOptions::default()
      ),
      Err(ImportError::ParseError { .. })
    ));
    assert!(matches!(
      import_mermaid(
        "stateDiagram-v2\n  %% empty state diagram",
        &MermaidImportOptions::default()
      ),
      Err(ImportError::ParseError { .. })
    ));
  }

  #[test]
  fn imports_rich_mermaid_class_diagram_with_namespaces_generics_stereotypes_and_all_relations() {
    let mmd = r#"
classDiagram
  direction LR
  title: Payment Domain Class Model
  namespace domain.core {
    class Repository~T~ {
      <<interface>>
      +findById(id: UUID) T
      +save(entity: T)$ bool
    }
    class Order["Order Aggregate"]:::accent {
      -List~OrderItem~ items
      #int version
      ~String internalTag
      +addItem(OrderItem item)* void
    }
  }
  namespace empty.pkg {
  }
  <<abstract>> BaseEntity
  OrderItem : +String sku
  OrderItem : +int qty
  BaseEntity <|-- Order : extends
  Repository <|.. OrderRepo : implements
  Order "1" *-- "1..*" OrderItem : owns
  OrderItem "1..*" --o "1" Catalog : belongs to
  OrderRepo ..> Order : persists
  Catalog <-- Order : looks up
  classDef accent fill:#dbeafe,stroke:#2563eb
  note for Order "Aggregate root"
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import class ok");
    assert_eq!(res.source_kind, MermaidKind::Class);
    assert_eq!(res.document.meta.title, "Payment Domain Class Model");
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "EMPTY_PACKAGE_DROPPED")
    );
    assert!(res.warnings.iter().any(|w| w.code == "NOTE_SKIPPED"));

    let Diagram::Class(cls) = &res.document.diagram else {
      panic!("expected class diagram");
    };
    assert_eq!(cls.direction, FlowDirection::Lr);
    assert_eq!(cls.packages.len(), 1);
    assert_eq!(cls.packages[0].title, "domain.core");

    let find_cls = |id: &str| {
      cls
        .classes
        .iter()
        .find(|c| c.id == id)
        .unwrap_or_else(|| panic!("missing class {id}"))
    };
    let repo = find_cls("Repository");
    assert_eq!(repo.name, "Repository<T>");
    assert_eq!(repo.stereotype, ClassStereotype::Interface);
    assert_eq!(repo.methods.len(), 2);
    assert!(repo.methods[1].is_static);

    let order = find_cls("Order");
    assert_eq!(order.name, "Order Aggregate");
    assert_eq!(order.tone, Some(Tone::Blue));
    assert_eq!(order.attributes[0].visibility, Visibility::Private);
    assert_eq!(order.attributes[0].name, "List<OrderItem> items");
    assert_eq!(order.attributes[1].visibility, Visibility::Protected);
    assert_eq!(order.attributes[2].visibility, Visibility::Package);
    assert_eq!(order.methods[0].name, "addItem(OrderItem item) void");

    assert_eq!(find_cls("BaseEntity").stereotype, ClassStereotype::Abstract);
    assert_eq!(find_cls("OrderItem").attributes.len(), 2);

    // Verify UML relation endpoint orientation matches `layout/class.rs` marker sides!
    // `BaseEntity <|-- Order`: triangle on BaseEntity -> from: Order, to: BaseEntity
    assert!(cls.relations.iter().any(|r| {
      r.from == "Order"
        && r.to == "BaseEntity"
        && r.kind == ClassRelationKind::Inheritance
        && r.label.as_deref() == Some("extends")
    }));
    // `Repository <|.. OrderRepo`: hollow triangle on Repository -> from: OrderRepo, to: Repository
    assert!(cls.relations.iter().any(|r| {
      r.from == "OrderRepo" && r.to == "Repository" && r.kind == ClassRelationKind::Realization
    }));
    // `Order "1" *-- "1..*" OrderItem`: filled diamond on Order -> from: Order, to: OrderItem
    assert!(cls.relations.iter().any(|r| {
      r.from == "Order"
        && r.to == "OrderItem"
        && r.kind == ClassRelationKind::Composition
        && r.from_cardinality.as_deref() == Some("1")
        && r.to_cardinality.as_deref() == Some("1..*")
    }));
    // `OrderItem "1..*" --o "1" Catalog`: hollow diamond on Catalog -> swapped from: Catalog, to: OrderItem
    assert!(cls.relations.iter().any(|r| {
      r.from == "Catalog"
        && r.to == "OrderItem"
        && r.kind == ClassRelationKind::Aggregation
        && r.from_cardinality.as_deref() == Some("1")
        && r.to_cardinality.as_deref() == Some("1..*")
    }));
    // `Catalog <-- Order`: swapped from: Order, to: Catalog
    assert!(cls.relations.iter().any(|r| {
      r.from == "Order" && r.to == "Catalog" && r.kind == ClassRelationKind::Association
    }));

    assert!(res.document.validate().ok);
    let yaml = res.document.to_yaml().expect("to yaml");
    assert_eq!(Document::from_yaml(&yaml).expect("reparse"), res.document);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered = engine.render(&res.document).expect("render imported class");
      assert!(
        rendered.report.ok,
        "imported class diagram failed lint: {:?}",
        rendered.report.diagnostics
      );
      assert!(rendered.svg.contains("uml-hollow-triangle"));
      assert!(rendered.svg.contains("uml-filled-diamond"));
    }
  }

  #[test]
  fn imports_rich_mermaid_er_diagram_with_crows_foot_english_aliases_keys_and_nullable() {
    let mmd = r#"
erDiagram
  direction LR
  CUSTOMER["Customer Account"] {
    uuid id PK "primary identifier"
    varchar(64) email UK
    decimal(10, 2) balance
    timestamp deleted_at? "soft delete"
  }
  "ORDER-ITEM" {
    uuid order_id PK,FK
    uuid sku_id PK,FK
    int qty
    varchar(32) memo "nullable note"
  }
  CUSTOMER ||--o{ ORDER : places
  ORDER }|..|{ "ORDER-ITEM" : "contains lines"
  CUSTOMER only one optionally to one or more AUDIT_LOG : emits
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import er ok");
    assert_eq!(res.source_kind, MermaidKind::Er);

    let Diagram::Er(er) = &res.document.diagram else {
      panic!("expected er diagram");
    };
    assert_eq!(er.direction, FlowDirection::Lr);
    assert_eq!(er.entities.len(), 4);

    let cust = er
      .entities
      .iter()
      .find(|e| e.id == "CUSTOMER")
      .expect("customer");
    assert_eq!(cust.subtitle.as_deref(), Some("Customer Account"));
    assert_eq!(cust.columns.len(), 4);
    assert_eq!(cust.columns[0].key, Some(ErKeyKind::Pk));
    assert_eq!(cust.columns[1].key, Some(ErKeyKind::Uk));
    assert_eq!(cust.columns[2].data_type, "decimal(10, 2)");
    assert!(cust.columns[3].nullable);
    assert_eq!(cust.columns[3].name, "deleted_at");

    let item = er
      .entities
      .iter()
      .find(|e| e.id == "ORDER-ITEM")
      .expect("order item");
    assert_eq!(item.columns[0].key, Some(ErKeyKind::Pk));
    assert!(
      item.columns[0]
        .note
        .as_deref()
        .is_some_and(|n| n.contains("FK"))
    );
    assert!(item.columns[3].nullable);

    assert_eq!(er.relations.len(), 3);
    assert_eq!(er.relations[0].from_card, Cardinality::One);
    assert_eq!(er.relations[0].to_card, Cardinality::ZeroOrMore);
    assert!(er.relations[0].identifying);

    assert_eq!(er.relations[1].from_card, Cardinality::OneOrMore);
    assert_eq!(er.relations[1].to_card, Cardinality::OneOrMore);
    assert!(!er.relations[1].identifying);

    assert_eq!(er.relations[2].from_card, Cardinality::One);
    assert_eq!(er.relations[2].to_card, Cardinality::OneOrMore);
    assert!(!er.relations[2].identifying);

    assert!(res.document.validate().ok);
    let yaml = res.document.to_yaml().expect("to yaml");
    assert_eq!(Document::from_yaml(&yaml).expect("reparse"), res.document);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered = engine.render(&res.document).expect("render imported er");
      assert!(
        rendered.report.ok,
        "imported er diagram failed lint: {:?}",
        rendered.report.diagnostics
      );
      assert!(rendered.svg.contains("er-one"));
      assert!(rendered.svg.contains("er-zero-more"));
    }
  }

  #[test]
  fn imports_rich_mermaid_state_diagram_with_composites_concurrency_pseudostates_and_guards() {
    let mmd = r#"
stateDiagram-v2
  direction TB
  [*] --> Draft
  state "Draft Order" as Draft
  Draft : entry / reserveStock()
  Draft : exit / auditDraft()

  state Active {
    [*] --> Processing
    Processing --> Processing : retry [attempts < 3] / backoff()
    state RiskGate <<choice>>
    Processing --> RiskGate : evaluated
    RiskGate --> Approved : [score >= 80] / emitApproved()
    --
    [*] --> Watching
    Watching --> Alerted : anomaly
  }

  state SyncBar <<fork>>
  Draft --> Active : submit
  Active --> SyncBar : complete
  SyncBar --> [*]

  note right of Draft
    Multi-line note
    should be skipped cleanly
  end note
  note left of Approved : Inline note skipped
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import state ok");
    assert_eq!(res.source_kind, MermaidKind::State);
    assert_eq!(
      warning_code_histogram(&res.warnings).get("NOTE_SKIPPED"),
      Some(&2)
    );
    assert!(
      res
        .warnings
        .iter()
        .any(|w| w.code == "COMPOSITE_STATE_EDGE_REMAPPED")
    );

    let Diagram::State(st) = &res.document.diagram else {
      panic!("expected state diagram");
    };
    // Base composite region `reg_Active` + 2 concurrent child regions (`_r1`, `_r2`).
    assert_eq!(st.regions.len(), 3);
    assert!(st.regions.iter().any(|r| r.id == "reg_Active"));
    assert!(
      st.regions
        .iter()
        .any(|r| r.parent.as_deref() == Some("reg_Active"))
    );

    let draft = st.states.iter().find(|s| s.id == "Draft").expect("draft");
    assert_eq!(draft.label, "Draft Order");
    assert_eq!(draft.entry_action.as_deref(), Some("reserveStock()"));
    assert_eq!(draft.exit_action.as_deref(), Some("auditDraft()"));

    assert_eq!(
      st.states
        .iter()
        .find(|s| s.id == "RiskGate")
        .expect("choice")
        .kind,
      StateKind::Choice
    );
    assert_eq!(
      st.states
        .iter()
        .find(|s| s.id == "SyncBar")
        .expect("fork")
        .kind,
      StateKind::ForkJoin
    );

    // Self-loop retry parses structured event + guard + action and renders dashed.
    let retry_tr = st
      .transitions
      .iter()
      .find(|t| t.from == "Processing" && t.to == "Processing")
      .expect("self loop");
    assert_eq!(retry_tr.event.as_deref(), Some("retry"));
    assert_eq!(retry_tr.guard.as_deref(), Some("attempts < 3"));
    assert_eq!(retry_tr.action.as_deref(), Some("backoff()"));
    assert_eq!(retry_tr.kind, EdgeKind::Dashed);

    // Composite edge remapping: `Draft --> Active` remaps into `Processing`.
    assert!(
      st.transitions
        .iter()
        .any(|t| t.from == "Draft" && t.to == "Processing" && t.event.as_deref() == Some("submit"))
    );

    let ir_rep = res.document.validate();
    assert!(ir_rep.ok, "IR validation failed: {:?}", ir_rep.diagnostics);
    let yaml = res.document.to_yaml().expect("to yaml");
    assert_eq!(Document::from_yaml(&yaml).expect("reparse"), res.document);

    #[cfg(feature = "bundled-fonts")]
    {
      let mut engine = Engine::bundled();
      let rendered = engine.render(&res.document).expect("render imported state");
      assert!(
        rendered.report.ok,
        "imported state diagram failed lint: {:?}",
        rendered.report.diagnostics
      );
      assert!(rendered.svg.contains("state-regions"));
    }
  }

  #[test]
  fn imports_golden_mermaid_corpus_files_with_zero_lint_errors() {
    let samples = [
      (
        include_str!("../../../../../fixtures/mermaid/order-flow.mmd"),
        MermaidKind::Flowchart,
      ),
      (
        include_str!("../../../../../fixtures/mermaid/oauth-sequence.mmd"),
        MermaidKind::Sequence,
      ),
      (
        include_str!("../../../../../fixtures/mermaid/payment-class.mmd"),
        MermaidKind::Class,
      ),
      (
        include_str!("../../../../../fixtures/mermaid/saas-billing-er.mmd"),
        MermaidKind::Er,
      ),
      (
        include_str!("../../../../../fixtures/mermaid/order-state.mmd"),
        MermaidKind::State,
      ),
    ];

    #[cfg(feature = "bundled-fonts")]
    let mut engine = Engine::bundled();

    for (src, expected_kind) in samples {
      let res = import_mermaid(src, &MermaidImportOptions::default()).expect("import corpus");
      assert_eq!(res.source_kind, expected_kind);
      let ir_rep = res.document.validate();
      assert!(ir_rep.ok, "IR validation failed: {:?}", ir_rep.diagnostics);

      // Assert non-trivial topology was actually extracted (prevent silent relation drop).
      match &res.document.diagram {
        Diagram::Flowchart(f) => {
          assert!(f.nodes.len() >= 5 && f.edges.len() >= 5);
        }
        Diagram::Sequence(s) => {
          assert!(s.participants.len() >= 3 && !s.events.is_empty());
        }
        Diagram::Class(c) => {
          assert_eq!(c.packages.len(), 2);
          assert_eq!(c.classes.len(), 6);
          assert_eq!(c.relations.len(), 5);
        }
        Diagram::Er(e) => {
          assert_eq!(e.entities.len(), 5);
          assert_eq!(e.relations.len(), 4);
        }
        Diagram::State(st) => {
          assert_eq!(st.regions.len(), 1);
          assert_eq!(st.states.len(), 8);
          assert_eq!(st.transitions.len(), 10);
        }
        other => panic!("unexpected diagram variant: {other:?}"),
      }

      #[cfg(feature = "bundled-fonts")]
      {
        let rendered = engine.render(&res.document).expect("render corpus");
        assert!(
          rendered.report.ok,
          "8-gate lint failed on {:?}: {:?}",
          expected_kind, rendered.report.diagnostics
        );
      }
    }
  }

  #[test]
  fn handles_class_v2_er_inline_and_legacy_state_edge_cases() {
    // 1. classDiagram-v2, inline `{ ... }`, cssClass, bidirectional relation, and package/class name collision.
    let cls_mmd = r#"
classDiagram-v2
  namespace Order {
    class Order { +UUID id; +total() i64 }
  }
  class Payment { +pay() }
  Order <--> Payment : sync
  classDef hl fill:#dcfce7
  cssClass "Order,Payment" hl
"#;
    let cls_res = import_mermaid(cls_mmd, &MermaidImportOptions::default()).expect("class v2 ok");
    assert_eq!(cls_res.source_kind, MermaidKind::Class);
    assert!(
      cls_res
        .warnings
        .iter()
        .any(|w| w.code == "BIDIRECTIONAL_CLASS_RELATION")
    );
    assert!(cls_res.document.validate().ok);
    let Diagram::Class(cd) = &cls_res.document.diagram else {
      panic!("expected class");
    };
    assert_eq!(cd.classes[0].tone, Some(Tone::Green));
    assert_eq!(cd.classes[0].attributes.len(), 1);
    assert_eq!(cd.classes[0].methods.len(), 1);

    // 2. erDiagram inline entity block + alias inside relationship + classDef tone.
    let er_mmd = r#"
erDiagram
  TAG { int id PK; varchar(32) label UK }
  p["Person"] ||--o{ a["Address"] : lives_at
  TAG }o--o{ p : labels
  classDef hot fill:#fee2e2
  class TAG hot
"#;
    let er_res = import_mermaid(er_mmd, &MermaidImportOptions::default()).expect("er edge ok");
    assert_eq!(er_res.source_kind, MermaidKind::Er);
    assert!(er_res.document.validate().ok);
    let Diagram::Er(ed) = &er_res.document.diagram else {
      panic!("expected er");
    };
    assert_eq!(ed.entities[0].columns.len(), 2);
    assert_eq!(ed.entities[0].tone, Some(Tone::Red));
    assert!(
      ed.entities
        .iter()
        .any(|e| e.id == "p" && e.subtitle.as_deref() == Some("Person"))
    );

    // 3. Legacy `stateDiagram` header + `->` arrow + nested scopes each with `[*]`.
    let st_mmd = r#"
stateDiagram
  [*] -> Boot
  state PhaseA {
    [*] -> A1
    A1 -> [*]
  }
  state PhaseB {
    [*] -> B1
    B1 -> [*]
  }
  Boot -> PhaseA : start
  PhaseA -> PhaseB : next
  PhaseB -> [*]
"#;
    let st_res = import_mermaid(st_mmd, &MermaidImportOptions::default()).expect("legacy state ok");
    assert_eq!(st_res.source_kind, MermaidKind::State);
    let st_rep = st_res.document.validate();
    assert!(
      st_rep.ok,
      "legacy state IR invalid: {:?}",
      st_rep.diagnostics
    );
    let Diagram::State(sd) = &st_res.document.diagram else {
      panic!("expected state");
    };
    let init_count = sd
      .states
      .iter()
      .filter(|s| s.kind == StateKind::Initial)
      .count();
    let final_count = sd
      .states
      .iter()
      .filter(|s| s.kind == StateKind::Final)
      .count();
    assert_eq!(init_count, 3);
    assert_eq!(final_count, 3);
  }

  #[test]
  fn import_flowchart_maps_linkstyle_stroke_colors_to_edges() {
    let mmd = r#"
flowchart LR
  A[Input] --> B[Validate]
  B --> C[Store]
  C --> D[Notify]
  linkStyle default stroke:#2563eb
  linkStyle 0,2 stroke:#ec4899,stroke-width:3px
"#;
    let res = import_mermaid(mmd, &MermaidImportOptions::default()).expect("import linkStyle");
    let Diagram::Flowchart(fc) = &res.document.diagram else {
      panic!("expected flowchart");
    };
    assert_eq!(fc.edges.len(), 3);
    assert_eq!(fc.edges[0].color.as_deref(), Some("#EC4899"));
    assert_eq!(fc.edges[1].color.as_deref(), Some("#2563EB"));
    assert_eq!(fc.edges[2].color.as_deref(), Some("#EC4899"));
    assert!(res.document.validate().ok);
  }
}
