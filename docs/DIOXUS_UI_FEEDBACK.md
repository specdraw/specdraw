# `dioxus-ui` 上游反馈与反哺台账 (`DIOXUS_UI_FEEDBACK`)

> 本文件记录开发 `diagram-desktop` 过程中对上游组件库 [dioxus-ui](file:///Users/hal/github/dioxuspress.dev/dioxus-ui)（`dioxus-shadcn`）发现的通用能力缺口、交互边界与上游提议。
>
> **执行纪律**：
> 1. **只提炼通用能力**：绝不把图表画布、节点/连线渲染器等业务领域组件塞入 `dioxus-ui`。
> 2. **先复现再上游修**：`AUDIT-CANDIDATE` 条目来自前期代码审计，须在 Stage 2 桌面端真实命中并复现后转为 `CONFIRMED`，再按批次提交上游 RFC/PR（遵守上游 SemVer、`template_parity` 与 `npm run verify`）。
> 3. **禁止下游脏 hack**：命中通用缺陷时在台账登记并推动上游修复，不在 `diagram-desktop` 里维护长期私有魔改补丁。

---

## 状态说明

- `AUDIT-CANDIDATE`：前期阅读 `dioxus-ui` v0.9.0 源码时发现的潜在通用缺口，待 Stage 2 实测确认。
- `CONFIRMED`：已在 `diagram-desktop` 实际开发中复现并确认影响。
- `UPSTREAM-PR`：已在上游 `dioxus-ui` 创建 RFC 或 PR。
- `LANDED`：已合入 `dioxus-ui` 主干并升级本仓依赖版本。

---

## 反馈清单

### FB-diagram-001 — `ContextMenu` 缺少坐标锚定 API 与 `MutationObserver` 过滤守卫
- **状态**：`CONFIRMED`（S2.3 桌面画布右键菜单实测命中）
- **上游位置**：`crates/dioxus-shadcn/src/context_menu.rs`（`context_menu_key_script` L55 与 `ContextMenuContent` L208）及 `crates/dioxus-shadcn/src/menubar.rs`（`menubar_script` L102）
- **复现证据**：
  - `diagram-desktop` 画布位于 `ResizablePanel`（`overflow-hidden`）与 CSS `transform: matrix(...)` 容器内，薄 JS 视口控制器 `viewport.js` 拦截 `contextmenu` 后向 Rust 发送视口坐标 `(client_x, client_y)`；由于 `ContextMenuContent` 缺少 `anchor_point: Option<(f64, f64)>` 属性，挂载在 Transform 容器外的 `ContextMenuContent` 无法按视口坐标程序化锚定（S2.3 临时回退至 `PopoverContent { anchor_rect }`）。
  - `context_menu_key_script` 与 `menubar_script` 在 `document.documentElement` 上创建的 `MutationObserver` 缺少 `records.some((record) => record.removedNodes.length > 0)` 过滤守卫，画布 SVG 属性更新时产生无谓回调。
- **修复计划（S2.4）**：为 `ContextMenuContent` 增加向后兼容的 `anchor_point: Option<(f64, f64)>`（复用 `anchored_overlay` 现有 `anchor_point` 支持）与 `..attributes` 透传，并为 `context_menu_key_script`/`menubar_script` 补齐 `removedNodes.length > 0` 守卫。

### FB-diagram-002 — `NumberInput` 缺少紧凑尺寸与 `on_value_commit` 回调
- **状态**：`CONFIRMED`（S2.3 右侧属性检查器实测命中）
- **上游位置**：`crates/dioxus-shadcn/src/number_input.rs`（`NUMBER_INPUT_BASE_CLASS` L10、`NUMBER_INPUT_BUTTON_CLASS` L12、`NumberInput` L65）
- **复现证据**：
  - `diagram-desktop` 右侧窄栏属性检查器（`dx`/`dy`/`width`/`label_dx`/`label_dy`）需 28–32px 紧凑数值控件；当前 `NumberInput` 硬编码 `h-10` 与 `w-10` 加减按钮，无法与 `ButtonSize::Xs`/`Sm`、`InputSize::Sm`、`NativeSelectSize::Sm` 视觉对齐。
  - `NumberInput` 仅有逐键触发的 `on_value_change`，输入多位数字时每个字符都会写入一条 Undo 快照；缺少类似 `Slider::on_value_commit` 的提交回调（按钮点击、方向键/Home/End、Enter、blur 时触发一次）。
- **修复计划（S2.4）**：新增 `NumberInputSize`（`Xs`/`Sm`/`Md` 默认 `Md`，完全向后兼容）、`number_input_sized_class` 与可选 `on_value_commit: Option<EventHandler<f64>>` 回调（含 Enter 键提交）。

### FB-diagram-003 — `Command` 过滤仅支持子串包含（尚无模糊匹配）
- **状态**：`CONFIRMED`（S2.3 `⌘K` 命令面板实测命中）
- **上游位置**：`crates/dioxus-shadcn/src/command.rs`（`command_matches` L64）
- **复现证据**：
  - 在 `diagram-desktop` 的 `⌘K` 命令面板输入缩写（如 `expng` 检索 `Export Dual-Theme SVG + PNG + PDF`，或 `edark` 检索 `Switch Theme: Editorial Dark`）时，`command_matches` 返回 `false`。
- **修复计划（S2.4）**：保留 `command_matches` 语义不变，新增零依赖子序列模糊评分与匹配辅助函数 `command_fuzzy_score(label, query) -> Option<u32>` 与 `command_fuzzy_matches(label, query) -> bool`（连续命中、词首边界与前缀加权）。

### FB-diagram-004 — 桌面工作台高频通用新原语候选（`ColorPicker` / `Toolbar` / `InlineEdit`）
- **状态**：`AUDIT-CANDIDATE`（S2.4 暂不引入新组件，待后续独立 RFC 评估）
- **上游位置**：`dioxus-ui` 组件目录（v0.9.0 共 100 个组件，尚未包含颜色选择器与无障碍工具栏）
- **观察与背景**：
  - 主题/节点配色调整强依赖通用 `ColorSwatch` / `ColorPicker`；顶部/画布工具条需要带键盘漫游焦点（`role="toolbar"`）的 `Toolbar`；大纲树重命名需要 `InlineEdit`。
  - **落地纪律**：当前 `Input` 十六进制 Token 覆盖已满足 v0.2 验证闭环，避免在 S2.4 一次性扩张新原语范围；后续按 `dioxus-ui` 独立 RFC 流程贡献。

### FB-diagram-005 — 部分容器组件缺少 `..attributes` 透传
- **状态**：`CONFIRMED`（S2.1–S2.3 `dioxus-ssr` 测试与右键/命令面板实测命中）
- **上游位置**：`crates/dioxus-shadcn/src/{context_menu.rs, badge.rs, command.rs}`
- **复现证据**：
  - 在 `diagram-desktop` 中为 `ContextMenuContent`、`ContextMenuItem`、`Badge`、`Command`、`CommandItem` 附加 `data-testid` 或自定义语义标记属性时无法透传。
- **修复计划（S2.4）**：在本次反哺涉及的 `ContextMenuContent`、`ContextMenuItem`、`Badge`、`Command`、`CommandItem` 上补齐 `#[props(extends = GlobalAttributes, extends = ...)] attributes: Vec<Attribute>` 透传并补充 SSR 单元测试。
