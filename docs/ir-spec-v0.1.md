# 统一声明式工程图 IR 规格说明书 (`ir-spec-v0.1`)

> 对应任务：`TODOs.md` -> `S0.3`（已同步至 `v0.12.0` 全 9 大图种、33 枚内置纯 SVG 技术栈图标、5 套主题、云原生节点形态、内联连线样式、轻量内联上下标 `^{sup}`/`_{sub}`、自定义 `--font-dir`、项目级 `specdraw.toml`、`flowchart.legend`、拥塞感知正交总线路由、IR 校验器 2.0 / 21 项诊断码含 `MISSING_GLYPH`、Compose/Prisma 等 6 源确定性导入、语义架构 Diff 与原生 DrawingML PPTX 导出契约）
> 状态：**v0.1 向后兼容演进中（`specdraw-core` 唯一真相源）**
> 关联实测依据：[01-text-and-svg-parity.md](spikes/01-text-and-svg-parity.md)、[02-flowchart-layout-eval.md](spikes/02-flowchart-layout-eval.md)

---

## 1. 设计原则与双编码契约

1. **AI 只写语义，不算像素坐标**：`diagram` 段仅描述实体、层级、分组与拓扑关系；文本测量、换行、节点排布、正交避障路由全部由 `specdraw-core` 确定性算出。
2. **语义层与交互微调层物理分离**：`diagram`（主结构）与 `overrides`（可选增量偏移、端口偏好、视口状态）解耦。AI 重写或修改 `diagram` 时，引擎自动保留匹配 ID 的有效 `overrides`，对失效 ID 仅报 `ORPHAN_OVERRIDE` 警告而不阻断渲染。
3. **YAML / JSON 无损双编码**：
   - `.specdraw.yaml`（推荐给 AI Skill 与人类维护）：精简省 token，支持 `#` 注释。
   - `.specdraw.json`（推荐给 MCP Tool 入参与程序化生成）：严格对应 `schemars` 自动导出的 JSON Schema。
   - `.specdraw`（可选单后缀别名）：与上述格式完全等价，全端（CLI / MCP / Studio / Playground / VS Code 扩展）自动按内容首字符嗅探 YAML 或 JSON。
   - **无损等价约束**：同一 Rust 强类型根结构 `Document` 通过 `serde` 同时派生 YAML 与 JSON 编解码；任意合法 `.specdraw.yaml` 转 JSON 再转回 YAML 后反序列化得到的 `Document` 必须 `PartialEq` 完全相等。
   - **严格字段校验**：核心语义结构体默认启用 `#[serde(deny_unknown_fields)]`，防止 AI 幻觉字段静默丢失。

---

## 2. 顶层信封契约 (`Document`)

```yaml
version: "0.1"              # 必填，当前规格固定 "0.1"
meta:                       # 必填，文档元数据与出版/SEO 属性
  slug: "order-pipeline"    # 可选，默认 "diagram"，用于导出文件名
  title: "订单处理链路架构图" # 必填，主标题（`backtick` 内文本自动切等宽字体）
  subtitle: "接入层 → 编排层 → 事务存储" # 可选，一句话副标题
  domain: "订单编排系统"     # 可选，领域短语，用于自动合成 caption / alt
  stack: "Rust"             # 可选，技术栈前缀，默认 ""
  caption: null             # 可选，显式覆盖图注（省略时自动按结构合成）
  alt: null                 # 可选，显式覆盖无障碍与 SVG <desc>
  forbidden: []             # 可选，禁用词列表（命中即触发 FORBIDDEN_TOKEN 错误）

theme:                      # 可选，缺省全部走默认 Light 主题
  preset: "editorial-light" # "editorial-light" | "editorial-dark" | "blueprint" | "academic" | "sketch"
  palette: "default"        # 可选，默认 "default"
  tokens: {}                # 可选，白名单视觉覆盖（bg / surface / border / ink / muted / accent）

canvas:                     # 可选，未指定维度时由布局引擎紧凑自动计算
  width: null               # 可选 u32（120..=32000；arch 默认 1440；其他图种默认 auto）
  height: null              # 可选 u32（120..=32000；默认 auto）
  padding: 36               # 可选 u32（0..=512；默认 36px，对齐 8px 网格）

diagram:                    # 必填，按 kind 字段判别（#[serde(tag = "kind")]）
  kind: "arch"              # "arch" | "c4" | "gantt" | "mindmap" | "sequence" | "flowchart" | "class" | "er" | "state"
  # ... 各图种专属语义结构 ...

overrides:                  # 可选，通常由 specdraw-studio 交互微调写入
  nodes: {}                 # Map<node_id, NodeOverride>
  edges: {}                 # Map<edge_key, EdgeOverride>
  viewport: null            # 可选 ViewportState（仅桌面端记忆缩放/平移，不影响 CLI 导出）
```

### 2.1 共享基础枚举

| 枚举 | 允许取值 | 语义说明 |
| :--- | :--- | :--- |
| `Tone` | `blue` \| `green` \| `purple` \| `amber` \| `red` \| `teal` \| `slate` \| `neutral` | 统一跨图种语义色板，自动映射到当前 Light/Dark 主题的 fill/border/ink token |
| `EdgeKind` | `main` \| `normal` \| `dashed` \| `error` | `main`: 主链路高亮强调；`normal`: 常规实线；`dashed`: 虚线/异步/编译期依赖；`error`: 异常/重试/回滚红线 |
| `EdgeLineStyle` | `solid` \| `dashed` \| `dotted` \| `thick` | 可选显式线型覆盖（支持写在全 9 类图种边结构内联字段或 `overrides.edges`，优先级 `overrides > inline > semantic default`） |
| `EdgeMarker` | `none` \| `arrow` \| `open_arrow` \| `hollow_triangle` \| `filled_diamond` \| `hollow_diamond` \| `cross` \| `dot` \| `er_one` \| `er_zero_one` \| `er_one_more` \| `er_zero_more` | 可选对称起终点端头（`start_marker` / `end_marker`），支持写在全 9 类图种边结构内联字段或 `overrides.edges` |
| `Side` | `top` \| `bottom` \| `left` \| `right` | 节点连接端口侧边 |
| `Corridor` | `left` \| `right` \| `top` \| `bottom` | 长跨层/回环边外侧绕行走廊 |

### 2.2 `overrides` 微调层契约

```yaml
overrides:
  nodes:
    order_svc:
      x: 420.0              # 可选，绝对坐标锁定 X（px，±32000 内；桌面端拓扑编辑前自动冻结防整图跳变）
      y: 240.0              # 可选，绝对坐标锁定 Y（px，±32000 内）
      dx: 16.0              # 相对自动布局或锁定坐标的 X 偏移（px，±32000 内，推荐 8px 倍数）
      dy: -8.0              # 相对自动布局或锁定坐标的 Y 偏移（px，±32000 内）
      width: 240.0          # 可选显式覆盖节点宽度（<= 8000）
      collapsed: false      # 可选，mindmap 折叠状态覆盖
      tone: "teal"          # 可选，局部语义色调覆盖
  edges:
    e_retry:                # 优先匹配显式 edge.id；若边未设 id，则使用确定性键 "{from}->{to}" 或 "{from}->{to}#{index}"
      from_side: "right"
      to_side: "right"
      corridor: "right"
      label_dx: 8.0
      label_dy: -12.0
      tone: "amber"         # 可选，局部连线语义色调覆盖
      color: "#EA580C"      # 可选，局部 #RRGGBB 显式色值覆盖
      animated: true        # 可选，单边脉冲动画开关
      line_style: "dashed"  # 可选，显式线型覆盖
      start_marker: "dot"   # 可选，起点对称端头覆盖
      end_marker: "arrow"   # 可选，终点对称端头覆盖
      waypoints:            # 可选，多段正交自定义拐点（展开前画布坐标）
        - { x: 640.0, y: 312.0 }
  viewport:
    zoom: 1.0
    pan_x: 0.0
    pan_y: 0.0
```

---

## 3. 九大图种语义规格 (`diagram`)

> **全图种统一边样式字段**：全部 9 类图种的连线结构（`ArchEdge`、`MindmapRelation`、`SeqMessage`、`FlowEdge`、`ClassRelation`、`ErRelation`、`StateTransition`、`C4Relation`、`GanttDependency`）均统一支持可选内联字段 `tone?: Tone`、`color?: "#RRGGBB"`、`animated?: bool`、`line_style?: EdgeLineStyle`、`start_marker?: EdgeMarker`、`end_marker?: EdgeMarker`；渲染严格遵循 `overrides.edges.<key> > inline > semantic default` 优先级。

### 3.1 架构分层图 (`kind: "arch"`)

继承并升维 `svg-arch-diagram` 的 12 列确定性泳道 + 8px 网格 A* 正交避障模型。

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :---: | :--- | :--- |
| `layers` | `ArchLayer[]` | 是 | — | 自上而下有序水平泳道（建议 3–6 层） |
| `edges` | `ArchEdge[]` | 否 | `[]` | 节点间或节点到整层（`"layer:<layer_id>"`）的正交连线 |
| `legend` | `LegendItem[]` | 否 | `[]` | 右下角图例项 `{ kind: EdgeKind, label: string }` |

**`ArchLayer` 字段**：
- `id` (`string`, 必填，唯一)、`name` (`string`, 必填，支持 `\n` 折行，单行建议 ≤ 11 汉字或 ≤ 18 英文)、`tone` (`Tone`, 必填)、`height_weight` (`f32`, 默认 `1.0`)、`nodes` (`ArchNode[]`, 必填且非空)。

**`ArchNode` 字段**：
- `id` (`string`, 必填，全局唯一)
- `title` (`string`, 必填，支持 `` `mono` `` 内联等宽)
- `subtitle` (`string?`, 可选次级说明)
- `shape` (`"auto" | "card" | "queue" | "macro" | "kernel" | "database" | "container" | "cloud" | "gateway" | "cache" | "user"`, 默认 `"auto"`；其中 `cloud`/`gateway`/`cache`/`user` 为高频云原生矢量形态)
- `row` (`u8`, 默认 `0`，同泳道内多子行堆叠)
- `col` (`f32?`, `0.0..12.0`) & `span` (`f32?`, `1.2..12.0`)：同行全省略则引擎自动均匀分布；显式指定用于跨层主链路垂直零折弯对齐
- `featured` (`bool`, 默认 `false`，热点卡片边框+顶色条+阴影)
- `dashed` (`bool`, 默认 `false`，辅助/可选/编译期虚线卡片)
- `enclose` (`string[]`, 默认 `[]`，容器节点视觉包裹的子节点 ID 列表)

**`ArchEdge` 字段**：
- `id` (`string?`), `from` (`string`), `to` (`string`), `label` (`string?`, 建议 ≤ 22 字), `kind` (`EdgeKind`, 默认 `"normal"`), `step` (`u8?`, `1..=20` 编号徽章), `bidirectional` (`bool`, 默认 `false`), `via` (`string?`, 中转节点 ID), `from_side` (`Side?`), `to_side` (`Side?`), `corridor` (`Corridor?`) + 全图种统一内联视觉字段（`tone`/`color`/`animated`/`line_style`/`start_marker`/`end_marker`）。

---

### 3.2 思维导图 (`kind: "mindmap"`)

纯递归大纲树 + 双向平衡 Tidy Tree + 渐细有机贝塞尔连线 + 分支色系自动继承。

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :---: | :--- | :--- |
| `layout` | `"balanced" \| "right" \| "left"` | 否 | `"balanced"` | 双向平衡或单向展开 |
| `root` | `MindmapNode` | 是 | — | 中心主题根节点（递归树） |
| `relations` | `MindmapRelation[]` | 否 | `[]` | 可选跨分支 A* 关联 `{ id?, from, to, label?, kind?: "dashed" \| "normal" \| "main" \| "error", ...内联视觉字段 }`（默认 `dashed`） |

**`MindmapNode` 字段**：
- `id` (`string`, 必填，全局唯一)
- `title` (`string`, 必填，节点文本，自动由 `cosmic-text` 按深度最大宽度折行)
- `note` (`string?`, 可选副标题/小字备注)
- `badge` (`string?`, 可选微型标签，如 `"v0.1"` / `"核心"`)
- `tone` (`Tone?`, 可选；一级分支省略时按主题调色板自动循环分配，深层子节点默认继承父分支色系)
- `side` (`"left" | "right" | null`, 可选，仅根节点直接子节点生效；省略时按子树节点权重自动左右均衡分配)
- `collapsed` (`bool`, 默认 `false`，折叠子树并在节点侧渲染 `+N` 折叠徽标)
- `children` (`MindmapNode[]`, 默认 `[]`)

---

### 3.3 UML 时序图 (`kind: "sequence"`)

结构化生命线与事件流，支持激活条、自调用、嵌套组合片段与跨生命线注释。

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :---: | :--- | :--- |
| `autonumber` | `bool` | 否 | `false` | 是否为消息自动渲染序号徽章 |
| `participants` | `Participant[]` | 是 | — | 从左到右有序生命线实体（至少 2 个，单参与者仅允许自调用） |
| `events` | `SeqEvent[]` | 是 | — | 按时间轴从上到下排列的交互事件列表 |

**`Participant` 字段**：
- `id` (`string`, 必填，唯一)、`label` (`string`, 必填)、`subtitle` (`string?`, 可选)、`kind` (`"actor" | "client" | "service" | "database" | "queue" | "external"`, 默认 `"service"`)、`tone` (`Tone?`)。

**`SeqEvent` 判别联合体 (`#[serde(tag = "type", rename_all = "snake_case")]`)**：
1. `type: "message"`：
   - `id` (`string?`), `from` (`string`), `to` (`string`, 允许 `from == to` 自调用), `label` (`string`), `kind` (`"sync" | "async" | "return" | "error"`, 默认 `"sync"`), `activate` (`bool`, 默认 `false`), `deactivate` (`bool`, 默认 `false`)。
2. `type: "group"`（组合片段，支持递归嵌套）：
   - `id` (`string?`), `kind` (`"alt" | "opt" | "loop" | "par" | "critical" | "break"`), `label` (`string`), `events` (`SeqEvent[]`, 主分支事件), `else_branches` (`SeqBranch[]`, 默认 `[]`，用于 `alt`/`par` 附加分支 `{ label: string, events: SeqEvent[] }`)。
3. `type: "note"`：
   - `over` (`string[]`, 必填，1 个或多个参与者 ID), `position` (`"over" | "left" | "right"`, 默认 `"over"`), `text` (`string`)。
4. `type: "divider"`：
   - `label` (`string`, 横跨全图的阶段分隔线标题)。

---

### 3.4 流程图 (`kind: "flowchart"`)

基于 Spike 02 锁定方案：**`dagre 0.1.2` 复合图拓扑排布（支持多层嵌套子图与环路） + `specdraw-core::routing` 8px 网格 A* 正交路由与胶囊标签**。

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :---: | :--- | :--- |
| `direction` | `"tb" \| "lr" \| "bt" \| "rl"` | 否 | `"tb"` | 主流向（自上而下 / 自左向右等） |
| `groups` | `FlowGroup[]` | 否 | `[]` | 可嵌套子图容器列表（必须构成无环森林） |
| `nodes` | `FlowNode[]` | 是 | — | 流程节点列表（至少 1 个） |
| `edges` | `FlowEdge[]` | 否 | `[]` | 有向流转边列表（支持回环/重试边） |

**`FlowGroup` 字段**：
- `id` (`string`, 必填，全局唯一，不得与节点 ID 冲突)、`title` (`string`, 必填)、`parent` (`string?`, 父子图 ID)、`tone` (`Tone?`)。

**`FlowNode` 字段**：
- `id` (`string`, 必填，全局唯一)、`label` (`string`, 必填)、`subtitle` (`string?`)、`shape` (`"start" | "end" | "process" | "decision" | "io" | "database" | "queue" | "subroutine" | "cloud" | "gateway" | "cache" | "user"`, 默认 `"process"`)、`group` (`string?`, 所属子图 ID)、`tone` (`Tone?`)。

**`FlowEdge` 字段**：
- `id` (`string?`), `from` (`string`), `to` (`string`), `label` (`string?`), `kind` (`EdgeKind`, 默认 `"normal"`), `bidirectional` (`bool`, 默认 `false`), `from_side` (`Side?`), `to_side` (`Side?`), `corridor` (`Corridor?`) + 全图种统一内联视觉字段。

---

### 3.5 UML 类图 (`kind: "class"`)

分栏 UML 类 / 接口 / Trait / 枚举卡片、标签式包容器与标准 UML 关系端头，复用 `layout::layered`（`dagre`）+ 8px A* 正交路由。

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :---: | :--- | :--- |
| `direction` | `"tb" \| "lr" \| "bt" \| "rl"` | 否 | `"tb"` | 主流向 |
| `packages` | `ClassPackage[]` | 否 | `[]` | 可嵌套包容器 `{ id, title, parent?, tone? }` |
| `classes` | `ClassEntity[]` | 是 | — | 类/接口实体列表（至少 1 个） |
| `relations` | `ClassRelation[]` | 否 | `[]` | 类间关系列表 |

- **`ClassEntity`**：`id`, `name`, `stereotype` (`"class" | "interface" | "abstract" | "enum" | "struct" | "trait" | "service"`, 默认 `"class"`), `package?`, `tone?`, `attributes[]` & `methods[]` (`{ visibility?: "public" | "private" | "protected" | "package", name, is_static?: false }`)。
- **`ClassRelation`**：`id?`, `from`, `to`, `kind` (`"inheritance" | "realization" | "composition" | "aggregation" | "association" | "link" | "dependency"`, 默认 `"association"`；`link` 为无箭头实线), `label?`, `from_cardinality?`, `to_cardinality?`, `from_side?`, `to_side?`, `corridor?` + 统一内联视觉字段。

---

### 3.6 ER 实体关系图 (`kind: "er"`)

数据库表卡片（`PK`/`FK`/`UK` 徽标与斑马纹行）+ 乌鸦脚（Crow's-Foot）双向基数端头。

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :---: | :--- | :--- |
| `direction` | `"tb" \| "lr" \| "bt" \| "rl"` | 否 | `"tb"` | 主流向 |
| `groups` | `ErGroup[]` | 否 | `[]` | 可嵌套领域分组 `{ id, title, parent?, tone? }` |
| `entities` | `ErEntity[]` | 是 | — | 数据表实体列表（至少 1 个） |
| `relations` | `ErRelation[]` | 否 | `[]` | 实体关联列表 |

- **`ErEntity`**：`id`, `name`, `subtitle?`, `group?`, `tone?`, `columns[]` (`{ name, data_type, key?: "pk" | "fk" | "uk", nullable?: false, note? }`)。
- **`ErRelation`**：`id?`, `from`, `to`, `from_card` & `to_card` (`"one" | "zero_or_one" | "one_or_more" | "zero_or_more"`, 默认 `"one"` / `"zero_or_more"`), `label?`, `identifying` (`bool`, 默认 `true` 实线，`false` 虚线), `from_side?`, `to_side?`, `corridor?` + 统一内联视觉字段。

---

### 3.7 有限状态机 (`kind: "state"`)

支持初始实心点（`●`）、终态牛眼（`◉`）、条件菱形（`◇`）、分叉/汇合条（`fork_join`）、嵌套复合状态区域与右侧自环。

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :---: | :--- | :--- |
| `direction` | `"tb" \| "lr" \| "bt" \| "rl"` | 否 | `"tb"` | 主流向 |
| `regions` | `StateRegion[]` | 否 | `[]` | 可嵌套复合状态区 `{ id, title, parent?, tone? }` |
| `states` | `StateNode[]` | 是 | — | 状态节点列表（至少 1 个） |
| `transitions` | `StateTransition[]` | 否 | `[]` | 状态迁移列表（`from == to` 渲染右侧自环） |

- **`StateNode`**：`id`, `label`, `kind` (`"initial" | "final" | "normal" | "choice" | "fork_join"`, 默认 `"normal"`), `region?`, `tone?`, `entry_action?`, `exit_action?`。
- **`StateTransition`**：`id?`, `from`, `to`, `event?`, `guard?`, `action?`, `kind` (`EdgeKind`, 默认 `"normal"`), `from_side?`, `to_side?`, `corridor?` + 统一内联视觉字段。

---

### 3.8 C4 软件架构模型 (`kind: "c4"`)

支持 Context / Container / Component 三级抽象视图、人物/内外部系统/容器/组件/数据库/队列专用轮廓、虚线边界容器、技术栈徽标与协议标注连线。

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :---: | :--- | :--- |
| `level` | `"context" \| "container" \| "component"` | 否 | `"container"` | C4 抽象层级 |
| `direction` | `"tb" \| "lr" \| "bt" \| "rl"` | 否 | `"tb"` | 主流向 |
| `boundaries` | `C4Boundary[]` | 否 | `[]` | 虚线范围边界 `{ id, title, kind?: "enterprise" \| "system" \| "container" \| "boundary", parent?, tone? }` |
| `elements` | `C4Element[]` | 是 | — | 架构元素列表（至少 1 个） |
| `relations` | `C4Relation[]` | 否 | `[]` | 协议/交互关系列表 |

- **`C4Element`**：`id`, `name`, `kind` (`"person" | "external_person" | "system" | "external_system" | "container" | "component" | "database" | "queue"`, 默认 `"container"`), `technology?`, `description?`, `boundary?`, `tone?`, `external` (`bool`, 默认 `false`)。
- **`C4Relation`**：`id?`, `from`, `to`, `label?`, `technology?`（合并展示为 `label [technology]`）, `kind` (`EdgeKind`, 默认 `"normal"`), `bidirectional` (`bool`, 默认 `false`), `from_side?`, `to_side?`, `corridor?` + 统一内联视觉字段。

---

### 3.9 出版级甘特图 / 演进路线图 (`kind: "gantt"`)

基于零依赖公历与工期计算引擎（`ir::gantt_time`）的纯 Rust 时间轴排版器，支持分组泳道、进度填充条、菱形里程碑、前置依赖自动排期与 A* 依赖连线及今日基线。

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :---: | :--- | :--- |
| `today` | `string?` (`YYYY-MM-DD`) | 否 | `null` | 可选垂直今日参考基线与表头胶囊 |
| `tick_unit` | `"auto" \| "day" \| "week" \| "month" \| "quarter"` | 否 | `"auto"` | 时间轴刻度粒度 |
| `sections` | `GanttSection[]` | 否 | `[]` | 可选水平分组泳道 `{ id, title, tone? }` |
| `tasks` | `GanttTask[]` | 是 | — | 任务条与里程碑列表（至少 1 个） |
| `dependencies` | `GanttDependency[]` | 否 | `[]` | 可选显式/自定义样式的依赖连线（与 `task.after` 自动去重） |

- **`GanttTask`**：`id`, `label`, `section?`, `start?` (`YYYY-MM-DD`), `end?` (`YYYY-MM-DD`), `duration?`（如 `"14d"`/`"2w"`/`"1m"`/`"12h"`）, `after[]`（前置任务 ID 列表，自动紧接最晚前置结束日排期并绘制完成-开始箭头）, `status` (`"planned" | "active" | "done" | "critical" | "milestone"`, 默认 `"planned"`), `progress` (`u8?`, `0..=100`), `owner?`, `tone?`。
- **`GanttDependency`**：`id?`, `from`, `to`, `label?`, `kind` (`EdgeKind`, 默认 `"normal"`) + 统一内联视觉字段。

---

## 4. 校验错误码与几何质检门禁规范 (`Diagnostic`)

CLI `validate` 与 MCP `validate` 工具统一返回如下结构化诊断 JSON，驱动 AI Agent 在 1–2 轮内精确自愈：

```json
{
  "ok": false,
  "error_count": 1,
  "warning_count": 1,
  "metrics": {
    "node_count": 12,
    "edge_count": 15,
    "canvas_width": 1440,
    "canvas_height": 920,
    "aspect_ratio": 1.57,
    "crossings": 0
  },
  "diagnostics": [
    {
      "code": "IR_SYNTAX_ERROR",
      "severity": "error",
      "line": 12,
      "column": 7,
      "field_path": "diagram.nodes[1].shpae",
      "message": "YAML parse error: unknown field `shpae`, expected one of ...",
      "suggestion": "Unknown field `shpae`. Did you mean `shape`? Valid fields: ..."
    },
    {
      "code": "TEXT_OVERFLOW",
      "severity": "error",
      "target_id": "order_svc",
      "message": "Node title width 218.4px exceeds inner box width 186.0px by 32.4px",
      "suggestion": "Increase `span` from 2.2 to >= 2.8, shorten title, or insert a manual newline."
    },
    {
      "code": "ORPHAN_OVERRIDE",
      "severity": "warning",
      "target_id": "legacy_cache",
      "message": "overrides.nodes references unknown node id 'legacy_cache'",
      "suggestion": "Remove stale entry from overrides.nodes or run desktop cleanup."
    }
  ],
  "summary": {
    "kind": "arch",
    "title": "订单系统架构",
    "groups": [{ "id": "service", "label": "业务服务层", "node_ids": ["order_svc"] }],
    "node_ids": ["gateway", "order_svc", "primary_db"],
    "disconnected_node_ids": [],
    "main_path": ["gateway", "order_svc", "primary_db"]
  }
}
```

### 规范诊断码全集（20 项）

| 阶段 | Code | 默认 Severity | 触发条件与自愈建议 |
| :--- | :--- | :--- | :--- |
| **IR 校验** | `IR_SYNTAX_ERROR` | `error` | YAML/JSON 语法错误、版本不匹配或未知字段（附 `line`/`column`、`field_path` 与 `Did you mean` 建议） |
| **IR 校验** | `DUPLICATE_ID` | `error` | 节点 / 泳道 / 子图 / 参与者 / 边 ID 重复 |
| **IR 校验** | `UNKNOWN_REF` | `error` | 边端点、`group`、`parent`、`enclose`、`via`、`over` 引用不存在的 ID |
| **IR 校验** | `GROUP_CYCLE` | `error` | 子图 `parent` 构成环路（前置拦截 `dagre` panic） |
| **IR 校验** | `EMPTY_DIAGRAM` | `error` | 缺少必填节点、泳道或参与者 |
| **几何门禁 1** | `TEXT_OVERFLOW` | `error` | 基于 `cosmic-text` 精确测量，文本超出节点框、泳道侧栏或参与者头部可用区 |
| **几何门禁 2** | `NODE_OVERLAP` | `error` | 任意两个非包含关系节点包围盒重叠（间距 `< 4px`） |
| **几何门禁 3** | `EDGE_THROUGH_NODE` | `error` | 路由后的连线穿过非起止端点节点内部 |
| **几何门禁 4** | `LABEL_COLLISION` | `error` | 胶囊标签/步骤徽章与节点框或其他标签发生碰撞 |
| **几何门禁 5** | `SUBGRAPH_BOUNDARY_VIOLATION` | `error` | 外部节点闯入子图框、同级子图框相交或子图未完整包裹子节点 |
| **几何门禁 6** | `FORBIDDEN_TOKEN` | `error` | 标题、节点、边、图注或 alt 中出现 `meta.forbidden` 列表中的禁用词 |
| **几何门禁 7** | `ASPECT_RATIO_OUT_OF_RANGE` | `warning` | 画布宽高比 `< 0.45` 或 `> 2.6`（支持 `validate --fix` 自动平衡） |
| **几何门禁 8** | `ROUTING_FALLBACK` | `error` | A* 网格路由未找到完全无碰路径而降级（建议指定 `corridor` 或放宽 `height_weight`） |
| **微调校验** | `ORPHAN_OVERRIDE` | `warning` | `overrides` 中存在当前 `diagram` 已不存在的 ID（支持 `validate --fix` / `fmt --prune-overrides` 清理） |
| **AI 语义校验** | `DISCONNECTED_NODE` | `warning` | 多节点图中的孤立无连线节点（`--strict` 拦截） |
| **AI 语义校验** | `DUPLICATE_EDGE` | `warning` | 相同起止与标签/语义签名的重复平行边（支持 `validate --fix` 去重） |
| **AI 语义校验** | `INCOMPLETE_DECISION` | `warning` | `flowchart` `decision` 或 `state` `choice` 出度 `< 2` |
| **AI 语义校验** | `UNUSED_PARTICIPANT` | `warning` | `sequence` 中未发送或接收任何消息的参与者 |
| **AI 语义校验** | `PLACEHOLDER_TEXT` | `warning` | 文案残留 `TODO` / `TBD` / `FIXME` / `XXX` / `...` / `待补充` 等占位词 |
| **AI 语义校验** | `HIGH_EDGE_CROSSINGS` | `warning` | 交叉边数超出阈值 `max(4, edge_count / 3)`，建议调整节点顺序或指定 `corridor` |

---

## 5. 标准黄金样例集 (Golden Fixtures)

全 9 类图种的零告警黄金样例均以 `fixtures/*.specdraw.yaml` 作为仓库唯一运行测试集：
- `arch`：[fixtures/arch-engine.specdraw.yaml](../fixtures/arch-engine.specdraw.yaml)
- `c4`：[fixtures/c4-ecommerce-containers.specdraw.yaml](../fixtures/c4-ecommerce-containers.specdraw.yaml)
- `gantt`：[fixtures/gantt-release-roadmap.specdraw.yaml](../fixtures/gantt-release-roadmap.specdraw.yaml)
- `mindmap`：[fixtures/mindmap-roadmap.specdraw.yaml](../fixtures/mindmap-roadmap.specdraw.yaml)
- `sequence`：[fixtures/sequence-self-heal.specdraw.yaml](../fixtures/sequence-self-heal.specdraw.yaml)
- `flowchart`：[fixtures/flowchart-ecommerce.specdraw.yaml](../fixtures/flowchart-ecommerce.specdraw.yaml)
- `class`：[fixtures/class-order-domain.specdraw.yaml](../fixtures/class-order-domain.specdraw.yaml)
- `er`：[fixtures/er-saas-billing.specdraw.yaml](../fixtures/er-saas-billing.specdraw.yaml)
- `state`：[fixtures/state-order-lifecycle.specdraw.yaml](../fixtures/state-order-lifecycle.specdraw.yaml)

以下保留核心 4 类图种的完整内联样例以供快速阅读：

### 样例 1：架构分层图 (`arch`)

```yaml
version: "0.1"
meta:
  slug: "SpecDraw-engine"
  title: "`SpecDraw` 核心引擎分层架构"
  subtitle: "统一声明式 IR 驱动 Pure-Rust 布局渲染与 CLI / MCP / Desktop 多端消费"
  domain: "工程图渲染引擎"
  stack: "Rust"
  forbidden: ["示意图", "M2 Max"]

theme:
  preset: "editorial-light"

canvas:
  width: 1440
  height: 880

diagram:
  kind: "arch"
  layers:
    - id: "entry"
      name: "交互与\n接入层"
      tone: "blue"
      nodes:
        - id: "ai_skill"
          title: "AI Agent Skill"
          subtitle: "SKILL.md · 语法速查与自检闭环"
          col: 0.5
          span: 3.4
          featured: true
        - id: "cli_mcp"
          title: "`specdraw` + MCP"
          subtitle: "init / validate / render / stdio mcp"
          col: 4.3
          span: 3.4
          featured: true
        - id: "desktop"
          title: "Dioxus 0.7 Studio"
          subtitle: "dioxus-shadcn · 热重载与拖拽微调"
          col: 8.1
          span: 3.4
    - id: "ir_layer"
      name: "IR 与\n校验层"
      tone: "purple"
      nodes:
        - id: "ir_codec"
          title: "统一声明式 IR v0.1"
          subtitle: "YAML / JSON 无损双编码 · schemars"
          col: 1.5
          span: 4.2
          featured: true
        - id: "override_mgr"
          title: "`overrides` 合并器"
          subtitle: "坐标增量合并 · 孤立项警告"
          col: 6.3
          span: 4.2
          dashed: true
    - id: "engine"
      name: "排版与\n路由内核"
      tone: "green"
      height_weight: 1.25
      nodes:
        - id: "text_shaper"
          title: "`cosmic-text` 排版器"
          subtitle: "Inter + Noto Sans SC · Font-Run 切分"
          col: 0.4
          span: 3.6
        - id: "layout_engines"
          title: "多图种布局引擎"
          subtitle: "Arch / Mindmap / Sequence / Dagre"
          col: 4.2
          span: 3.6
          featured: true
        - id: "astar_router"
          title: "8px A* 正交路由器"
          subtitle: "端口分散 · 跨线桥 · 胶囊标签"
          col: 8.0
          span: 3.6
          shape: "queue"
          featured: true
    - id: "output"
      name: "质检与\n渲染输出"
      tone: "amber"
      nodes:
        - id: "geo_linter"
          title: "8 项确定性几何质检"
          subtitle: "结构化 JSON 诊断与修复建议"
          col: 0.8
          span: 3.5
        - id: "svg_gen"
          title: "纯标准 SVG 生成器"
          subtitle: "零 foreignObject · Light / Dark"
          col: 4.7
          span: 3.2
          featured: true
        - id: "exporters"
          title: "`resvg` + `svg2pdf`"
          subtitle: "共享 usvg 0.45 树 · 2x PNG & 矢量 PDF"
          col: 8.3
          span: 3.3
          shape: "kernel"
  edges:
    - id: "e1"
      from: "ai_skill"
      to: "cli_mcp"
      label: "调用 MCP/CLI"
      kind: "main"
      step: 1
    - id: "e2"
      from: "cli_mcp"
      to: "ir_codec"
      label: "提交 .specdraw.yaml"
      kind: "main"
      step: 2
    - id: "e3"
      from: "desktop"
      to: "override_mgr"
      label: "pointerup 写回偏移"
      kind: "dashed"
    - id: "e4"
      from: "ir_codec"
      to: "layout_engines"
      label: "强类型 AST"
      kind: "main"
      step: 3
    - id: "e5"
      from: "text_shaper"
      to: "layout_engines"
      label: "精确包围盒 px"
      kind: "normal"
    - id: "e6"
      from: "layout_engines"
      to: "astar_router"
      label: "障碍网格"
      kind: "main"
      step: 4
    - id: "e7"
      from: "astar_router"
      to: "svg_gen"
      label: "正交路径与标签位"
      kind: "main"
      step: 5
    - id: "e8"
      from: "svg_gen"
      to: "exporters"
      label: "UsvgExact 模式"
      kind: "normal"
    - id: "e9"
      from: "astar_router"
      to: "geo_linter"
      label: "几何自检"
      kind: "normal"
    - id: "e10"
      from: "geo_linter"
      to: "ai_skill"
      label: "失败诊断 JSON 自愈"
      kind: "dashed"
      corridor: "left"
  legend:
    - { kind: "main", label: "核心渲染主链路" }
    - { kind: "normal", label: "辅助计算与导出" }
    - { kind: "dashed", label: "自愈反馈与交互覆盖" }
```

---

### 样例 2：思维导图 (`mindmap`)

```yaml
version: "0.1"
meta:
  slug: "SpecDraw-roadmap"
  title: "`SpecDraw` 开源架构全景图"
  subtitle: "统一 IR、纯 Rust 渲染核、AI Skill 闭环与 Dioxus Studio 演进脉络"

theme:
  preset: "editorial-light"

diagram:
  kind: "mindmap"
  layout: "balanced"
  root:
    id: "root"
    title: "SpecDraw"
    note: "AI-Native 声明式工程图引擎"
    children:
      - id: "b_ir"
        title: "统一声明式 IR"
        tone: "purple"
        side: "right"
        badge: "v0.1"
        children:
          - id: "ir_dual"
            title: "YAML / JSON 无损双编码"
            note: "人机可读 + schemars 严格校验"
          - id: "ir_override"
            title: "语义与 overrides 解耦"
            note: "AI 更新结构不丢人工精修"
          - id: "ir_kinds"
            title: "四大首发图种"
            children:
              - { id: "k_arch", title: "架构分层图 (arch)" }
              - { id: "k_mind", title: "思维导图 (mindmap)" }
              - { id: "k_seq", title: "UML 时序图 (sequence)" }
              - { id: "k_flow", title: "流程图 (flowchart)" }
      - id: "b_core"
        title: "Pure-Rust 审美引擎"
        tone: "blue"
        side: "right"
        children:
          - id: "c_text"
            title: "cosmic-text 精确排版"
            note: "零 foreignObject · 误差 ≤ 1.06px"
          - id: "c_route"
            title: "8px A* 正交路由"
            note: "端口分散 · 跨线桥 · 无碰胶囊标签"
          - id: "c_export"
            title: "三格式毫秒导出"
            note: "SVG + 2x PNG + 矢量 PDF (< 25ms)"
      - id: "b_ai"
        title: "AI Agent 闭环"
        tone: "green"
        side: "left"
        children:
          - id: "ai_skill"
            title: "开源 SKILL.md 规范"
            note: "适配 Claude Code / Cursor / Codex"
          - id: "ai_mcp"
            title: "单二进制 CLI + stdio MCP"
          - id: "ai_lint"
            title: "8 项确定性几何质检"
            note: "结构化修复建议驱动 1–2 轮自愈"
      - id: "b_studio"
        title: "Dioxus 0.7 Studio"
        tone: "amber"
        side: "left"
        badge: "v0.2"
        children:
          - id: "st_ui"
            title: "dioxus-shadcn 工作台"
            note: "三栏布局 + 反向反哺上游组件库"
          - id: "st_vp"
            title: "薄 JS 视口控制器"
            note: "rAF + CSS matrix，500 节点零卡顿"
          - id: "st_watch"
            title: "文件监听热重载"
            note: "保存 .specdraw.yaml 即刻预览"
  relations:
    - from: "ai_lint"
      to: "c_route"
      label: "共享几何包围盒真值"
```

---

### 样例 3：UML 时序图 (`sequence`)

```yaml
version: "0.1"
meta:
  slug: "ai-self-heal-sequence"
  title: "AI Agent 声明式制图与几何自检时序图"
  subtitle: "展示 Agent 通过 MCP 协议生成 IR、触发几何质检并自动修复至零告警的完整交互"

theme:
  preset: "editorial-light"

diagram:
  kind: "sequence"
  autonumber: true
  participants:
    - id: "user"
      label: "工程师"
      kind: "actor"
      tone: "slate"
    - id: "agent"
      label: "AI Agent"
      subtitle: "Loaded SKILL.md"
      kind: "client"
      tone: "blue"
    - id: "mcp"
      label: "`specdraw mcp`"
      subtitle: "stdio JSON-RPC"
      kind: "service"
      tone: "purple"
    - id: "core"
      label: "`specdraw-core`"
      subtitle: "Layout + A* + Lint"
      kind: "service"
      tone: "green"
    - id: "studio"
      label: "Desktop Studio"
      subtitle: "File Watcher"
      kind: "external"
      tone: "amber"
  events:
    - type: "message"
      from: "user"
      to: "agent"
      label: "绘制订单支付流程图 (.specdraw.yaml)"
      kind: "sync"
      activate: true
    - type: "message"
      from: "agent"
      to: "mcp"
      label: "schema(kind='flowchart')"
      kind: "sync"
    - type: "message"
      from: "mcp"
      to: "agent"
      label: "返回 JSON Schema v0.1"
      kind: "return"
    - type: "group"
      kind: "loop"
      label: "最多 2 轮几何自愈循环"
      events:
        - type: "message"
          from: "agent"
          to: "mcp"
          label: "validate(ir_document)"
          kind: "sync"
          activate: true
        - type: "message"
          from: "mcp"
          to: "core"
          label: "文本测量 + Dagre + A* 路由 + 8 项质检"
          kind: "sync"
          activate: true
        - type: "message"
          from: "core"
          to: "core"
          label: "检测节点碰撞与标签重叠"
          kind: "sync"
        - type: "group"
          kind: "alt"
          label: "存在质检错误 (error_count > 0)"
          events:
            - type: "message"
              from: "core"
              to: "mcp"
              label: "返回 Diagnostics JSON + 修复建议"
              kind: "error"
              deactivate: true
            - type: "message"
              from: "mcp"
              to: "agent"
              label: "TEXT_OVERFLOW / LABEL_COLLISION"
              kind: "error"
              deactivate: true
          else_branches:
            - label: "0 错误通过 (ok = true)"
              events:
                - type: "message"
                  from: "core"
                  to: "mcp"
                  label: "ok: true (crossings = 0)"
                  kind: "return"
                - type: "message"
                  from: "mcp"
                  to: "agent"
                  label: "校验通过"
                  kind: "return"
    - type: "divider"
      label: "落盘与多端实时渲染"
    - type: "message"
      from: "agent"
      to: "mcp"
      label: "render(format=['svg','png','pdf'])"
      kind: "sync"
    - type: "message"
      from: "mcp"
      to: "studio"
      label: "写入 order.specdraw.yaml 触发 notify"
      kind: "async"
    - type: "note"
      over: ["studio"]
      position: "over"
      text: "零闪烁热重载 SVG\n人工微调仅写 overrides"
    - type: "message"
      from: "agent"
      to: "user"
      label: "交付零瑕疵图表与导出产物"
      kind: "return"
      deactivate: true
```

---

### 样例 4：流程图 (`flowchart`，含 2 层嵌套子图与回环)

```yaml
version: "0.1"
meta:
  slug: "ecommerce-order-flow"
  title: "电商订单履行与聚合支付流程图"
  subtitle: "涵盖风控复核、多渠道支付重试环路与异步履约分发"

theme:
  preset: "editorial-light"

diagram:
  kind: "flowchart"
  direction: "tb"
  groups:
    - id: "sg_order"
      title: "订单履行核心域 (Order Domain)"
      tone: "blue"
    - id: "sg_pay"
      title: "风控与聚合支付子系统"
      parent: "sg_order"
      tone: "amber"
    - id: "sg_async"
      title: "异步履约与消息通知集群"
      tone: "green"
  nodes:
    - { id: "start", label: "开始：用户提交订单", shape: "start" }
    - { id: "auth", label: "网关鉴权与限流校验", shape: "process" }
    - { id: "parse", label: "解析商品 SKU 与收货地址", shape: "process" }
    - { id: "stock_chk", label: "库存预检与分仓锁定", shape: "decision", group: "sg_order" }
    - { id: "out_of_stock", label: "触发缺货补偿与推荐替换", shape: "process", group: "sg_order" }
    - { id: "risk", label: "实时反欺诈与风控评分", shape: "decision", group: "sg_pay" }
    - { id: "manual_rev", label: "人工风控复核工单", shape: "process", group: "sg_pay" }
    - { id: "pay_req", label: "创建多渠道聚合支付单", shape: "process", group: "sg_pay" }
    - { id: "pay_cb", label: "等待三方支付结果回调", shape: "decision", group: "sg_pay" }
    - { id: "pay_retry", label: "幂等重试/切备用渠道", shape: "process", group: "sg_pay" }
    - { id: "order_db", label: "写入订单事务主库 (PG)", shape: "database", group: "sg_order" }
    - { id: "mq", label: "发布 OrderPaid 事件", shape: "queue", group: "sg_async" }
    - { id: "warehouse", label: "通知智能仓储拣货打包", shape: "process", group: "sg_async" }
    - { id: "notify", label: "推送微信/短信履约通知", shape: "process", group: "sg_async" }
    - { id: "end", label: "结束：返回订单确认回执", shape: "end" }
  edges:
    - { from: "start", to: "auth", label: "HTTPS", kind: "main" }
    - { from: "auth", to: "parse", label: "通过", kind: "main" }
    - { from: "auth", to: "end", label: "鉴权拒绝", kind: "error", corridor: "left" }
    - { from: "parse", to: "stock_chk", kind: "main" }
    - { from: "stock_chk", to: "risk", label: "库存充足", kind: "main" }
    - { from: "stock_chk", to: "out_of_stock", label: "缺货" }
    - { from: "out_of_stock", to: "end", label: "取消订单" }
    - { from: "risk", to: "pay_req", label: "低风险", kind: "main" }
    - { from: "risk", to: "manual_rev", label: "高风险" }
    - { from: "manual_rev", to: "pay_req", label: "复核放行" }
    - { from: "manual_rev", to: "end", label: "风控拦截", kind: "error" }
    - { from: "pay_req", to: "pay_cb", label: "支付请求", kind: "main" }
    - { from: "pay_cb", to: "order_db", label: "支付成功", kind: "main" }
    - { from: "pay_cb", to: "pay_retry", label: "超时/失败", kind: "error" }
    - { id: "e_pay_retry", from: "pay_retry", to: "pay_req", label: "重试 ≤ 3 次", kind: "error" }
    - { from: "order_db", to: "mq", label: "事务提交", kind: "main" }
    - { from: "mq", to: "warehouse", label: "履约消费", kind: "main" }
    - { from: "mq", to: "notify", label: "通知消费" }
    - { from: "warehouse", to: "end", kind: "main" }
    - { from: "notify", to: "end" }
```

---

## 6. JSON 等价编码对照示例 (`.specdraw.json`)

上述任意 `.specdraw.yaml` 均与同名字段 JSON 严格等价，以下为 `mindmap` 精简 JSON 对照（亦为 MCP Tool `validate` / `render` 标准载荷）：

```json
{
  "version": "0.1",
  "meta": {
    "slug": "minimal-mindmap",
    "title": "极简思维导图"
  },
  "theme": {
    "preset": "editorial-dark"
  },
  "diagram": {
    "kind": "mindmap",
    "layout": "balanced",
    "root": {
      "id": "root",
      "title": "核心主题",
      "children": [
        { "id": "c1", "title": "分支 A", "tone": "blue" },
        { "id": "c2", "title": "分支 B", "tone": "green" }
      ]
    }
  }
}
```
