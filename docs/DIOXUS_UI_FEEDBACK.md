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
- **状态**：`AUDIT-CANDIDATE`
- **上游位置**：`crates/dioxus-shadcn/src/context_menu.rs`（`context_menu_key_script` 与 `ContextMenuContent`）
- **观察与背景**：
  - `PopoverContent` 在 v0.9.0（RFC 0084）已支持虚拟 `anchor_rect` 与实时重定位，但 `ContextMenuContent` 尚无程序化 `anchor_point: Option<(f64, f64)>` 能力，画布内右键菜单（位于 Transform 容器外挂载）需要基于视口坐标精确弹出。
  - `context_menu_key_script` 在 `document.documentElement` 上的 `MutationObserver` 缺少类似 `Slider`/`Resizable` 的 `removedNodes.length > 0` 守卫，在高频画布 DOM 变更场景可能触发不必要检查。
- **建议方向**：纳入上游后续工作台 RFC（如 RFC 0085），补齐守卫并评估程序化坐标定位属性（minor bump，保持向后兼容）。

### FB-diagram-002 — `NumberInput` 缺少紧凑尺寸与 `on_value_commit` 回调
- **状态**：`AUDIT-CANDIDATE`
- **上游位置**：`crates/dioxus-shadcn/src/number_input.rs`
- **观察与背景**：
  - 当前样式硬编码 `h-10` / `w-10`，在属性检查器（Inspector）窄栏中偏大（`Button` 与 `NativeSelect` 已在 RFC 0083 支持 `Xs`/`Sm` 紧凑尺寸）。
  - 缺少 `on_value_commit` 回调（类似 `Slider` 的 `on_value_commit`），在连续调整数值（间距、字号、坐标偏移）时不利于精确记录单步 Undo/Redo 快照。
- **建议方向**：补齐 `NumberInputSize`（`Default`/`Sm`/`Xs`）与可选 `on_value_commit` 回调。

### FB-diagram-003 — `Command` 过滤仅支持子串包含（尚无模糊匹配）
- **状态**：`AUDIT-CANDIDATE`
- **上游位置**：`crates/dioxus-shadcn/src/command.rs`（`command_matches`）
- **观察与背景**：
  - 桌面端命令面板搜索节点、主题、导出动作时，缩写输入（如 `expng` 匹配 `Export PNG`）依赖模糊匹配；该项在 `dioxus-ui/TODOs.md` 当前列为 Deferred，若 Stage 2 实测体验受限可向上游提供轻量零依赖子序列评分实现。

### FB-diagram-004 — 桌面工作台高频通用新原语候选（`ColorPicker` / `Toolbar` / `InlineEdit`）
- **状态**：`AUDIT-CANDIDATE`
- **上游位置**：`dioxus-ui` 组件目录（v0.9.0 共 100 个组件，尚未包含颜色选择器与无障碍工具栏）
- **观察与背景**：
  - 主题/节点配色调整强依赖通用 `ColorSwatch` / `ColorPicker`；顶部/画布工具条需要带键盘漫游焦点（`role="toolbar"`）的 `Toolbar`；大纲树重命名需要 `InlineEdit`。
  - **落地纪律**：先在 `diagram-desktop` 验证最小交互形态，确认具备跨应用通用价值且不引入商业许可素材后，再按 `dioxus-ui` RFC 流程向上游贡献。

### FB-diagram-005 — 部分容器组件缺少 `..attributes` 透传
- **状态**：`AUDIT-CANDIDATE`
- **上游位置**：`dioxus-ui` 样式组件集（已在 `dioxus-ui/TODOs.md` 记录为已知待办）
- **观察与背景**：
  - 桌面端端到端测试（`data-testid`）与自定义无障碍属性常需在容器组件透传属性；仅在 Stage 2 实际命中具体组件时登记精确列表并按需向上游补齐。
