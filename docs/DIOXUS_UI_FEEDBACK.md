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
- **状态**：`LANDED`（上游 PR [#35](https://github.com/dioxuspress/dioxus-ui/pull/35) 已合入 `dioxus-ui` `main` @ `aa612ab8`，随 `dioxus-shadcn 0.10.0` 发布；`diagram-desktop` 已升级至 `dioxus-shadcn = "0.10"` 并全面切换为原生 `ContextMenuContent { anchor_point }`）
- **上游位置**：`crates/dioxus-shadcn/src/context_menu.rs`（`context_menu_key_script` 与 `ContextMenuContent`）、`crates/dioxus-shadcn/src/anchored_overlay.rs` 与 `crates/dioxus-shadcn/src/menubar.rs`（`menubar_script`）
- **复现证据**：
  - `diagram-desktop` 画布位于 `ResizablePanel`（`overflow-hidden`）与 CSS `transform: matrix(...)` 容器内，薄 JS 视口控制器 `viewport.js` 拦截 `contextmenu` 后向 Rust 发送视口坐标 `(client_x, client_y)`；由于 `ContextMenuContent` 缺少 `anchor_point: Option<(f64, f64)>` 属性，挂载在 Transform 容器外的 `ContextMenuContent` 无法按视口坐标程序化锚定（S2.3 临时采用 `PopoverContent { anchor_rect }`）。
  - `context_menu_key_script` 与 `menubar_script` 在 `document.documentElement` 上创建的 `MutationObserver` 缺少 `records.some((record) => record.removedNodes.length > 0)` 过滤守卫，画布 SVG 属性更新时产生无谓回调。
- **落地与下游接入**：
  - 上游 RFC 0085 在 `dioxus-shadcn 0.10.0` 交付 `ContextMenuContent { anchor_point }`、打开态 `[x, y]` 实时重定位及 `MutationObserver` `removedNodes.length > 0` 守卫。
  - 下游 `crates/diagram-desktop/src/app.rs` 已移除 S2.3 `Popover` 过渡方案，切换为 Transform 容器外的原生 `ContextMenu` / `ContextMenuContent { anchor_point }` / `ContextMenuLabel` / `ContextMenuItem` / `ContextMenuSeparator`，并移除未使用的 `popover` 依赖特性。

### FB-diagram-002 — `NumberInput` 缺少紧凑尺寸与 `on_value_commit` 回调
- **状态**：`LANDED`（上游 PR [#35](https://github.com/dioxuspress/dioxus-ui/pull/35) 随 `dioxus-shadcn 0.10.0` 发布；`diagram-desktop` 已全面接入 `NumberInputSize::Sm` 与 `on_value_commit`）
- **上游位置**：`crates/dioxus-shadcn/src/number_input.rs`（及 CLI 模板）
- **复现证据**：
  - `diagram-desktop` 右侧窄栏属性检查器（`dx`/`dy`/`width`/`label_dx`/`label_dy`）需 28–32px 紧凑数值控件；`dioxus-shadcn` 0.9.0 硬编码 `h-10` 与 `w-10` 按钮且仅有逐键 `on_value_change`，输入多位数字时产生多余 Undo 快照。
- **落地与下游接入**：
  - 上游 RFC 0085 在 `dioxus-shadcn 0.10.0` 交付 `NumberInputSize`（`Xs`/`Sm`/`Md`）、`number_input_sized_class` 与 `on_value_commit`。
  - 下游 `crates/diagram-desktop/src/{app.rs, state.rs}` 将全部 5 个检查器数值框切换为原生 `size: NumberInputSize::Sm`（`h-8 text-xs` + `w-8` 步进按钮），通过 `on_value_change` 触发 `preview_{node,edge}_override` 实时预览、`on_value_commit` 触发 `commit_{node,edge}_override` 仅落盘单条原子 Undo 快照，并补齐多键入/归零无操作/步进按钮/中途 `⌘Z` 单测。

### FB-diagram-003 — `Command` 过滤仅支持子串包含（尚无模糊匹配）
- **状态**：`LANDED`（上游 PR [#35](https://github.com/dioxuspress/dioxus-ui/pull/35) 随 `dioxus-shadcn 0.10.0` 发布；`diagram-desktop` 已切换至 `command_fuzzy_score` 排序）
- **上游位置**：`crates/dioxus-shadcn/src/command.rs`（及 CLI 模板）
- **复现证据**：
  - 在 `diagram-desktop` 的 `⌘K` 命令面板输入缩写（如 `expng` 匹配 `Export Dual-Theme SVG + PNG + PDF`，`edark` 匹配 `Switch Theme: Editorial Dark`）时，`command_matches` 返回 `false`。
- **落地与下游接入**：
  - 上游 RFC 0085 在 `dioxus-shadcn 0.10.0` 交付零依赖 `command_fuzzy_score` 与 `command_fuzzy_matches`。
  - 下游 `crates/diagram-desktop/src/{state.rs, app.rs}` 新增 `rank_command_actions` 按 `command_fuzzy_score` 降序稳定排序（空查询保持策划顺序），并补齐 `expng`/`edark`/`bp` 正向及无效查询反向 SSR 与单测。

### FB-diagram-004 — 桌面工作台高频通用新原语候选（`ColorPicker` / `Toolbar` / `InlineEdit`）
- **状态**：`AUDIT-CANDIDATE`（S2.4 暂不引入新组件，待后续独立 RFC 评估）
- **上游位置**：`dioxus-ui` 组件目录（v0.9.0 共 100 个组件，尚未包含颜色选择器与无障碍工具栏）
- **观察与背景**：
  - 主题/节点配色调整强依赖通用 `ColorSwatch` / `ColorPicker`；顶部/画布工具条需要带键盘漫游焦点（`role="toolbar"`）的 `Toolbar`；大纲树重命名需要 `InlineEdit`。
  - **落地纪律**：当前 `Input` 十六进制 Token 覆盖已满足 v0.2 验证闭环，避免在 S2.4 一次性扩张新原语范围；后续按 `dioxus-ui` 独立 RFC 流程贡献。

### FB-diagram-005 — 部分容器组件缺少 `..attributes` 透传
- **状态**：`LANDED`（上游 PR [#35](https://github.com/dioxuspress/dioxus-ui/pull/35) 随 `dioxus-shadcn 0.10.0` 发布；`diagram-desktop` 已为上述 5 类组件透传语义化 `data-testid` / `data-studio-*` 属性）
- **上游位置**：`crates/dioxus-shadcn/src/{context_menu.rs, badge.rs, command.rs}`（及对应 CLI 模板）
- **复现证据**：
  - 在 `diagram-desktop` 中为 `ContextMenuContent`、`ContextMenuItem`、`Badge`、`Command`、`CommandItem` 附加 `data-testid` 或自定义语义属性时无法直接透传。
- **落地与下游接入**：
  - 上游 RFC 0085 在 `dioxus-shadcn 0.10.0` 为上述 5 个组件补齐 `..attributes` 透传。
  - 下游 `crates/diagram-desktop/src/app.rs` 已直接在 `ContextMenuContent`、`ContextMenuItem`、`Badge`、`Command`、`CommandItem` 上透传 `data-testid` 与 `data-studio-context-menu` 属性，并纳入 SSR 回归测试门禁。

---

## S2.4 上游验证与下游接入记录（`dioxus-ui` PR [#35](https://github.com/dioxuspress/dioxus-ui/pull/35) → `dioxus-shadcn 0.10.0`）

- 文档：[RFC 0085: Canvas Workbench Overlay and Input Ergonomics](file:///Users/hal/github/dioxuspress.dev/dioxus-ui/docs/rfcs/0085-canvas-workbench-overlay-and-input-ergonomics.md)
- 上游合入与发版：`dioxus-ui` `main` @ `aa612ab8` → crates.io `dioxus-shadcn 0.10.0`（同步 `dioxus-shadcn-core 0.10.0`、`dioxus-shadcn-primitives 0.10.0`）
- 上游通过门禁：
  - `cargo fmt --all -- --check` + `cargo deny check` + `typos`（pre-commit 全绿）
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`（0 警告）
  - `cargo test --workspace --all-features`（480+ 测试全绿，含新增 RFC 0085 单测与 SSR 测试）
  - `cargo test -p dioxus-shadcn-cli --test registry`（10/10）与 `--test template_parity`（2/2）
  - `./scripts/generated-fixture-smoke.sh`（100 模板源码拷贝夹具全绿）
  - `npm run verify` + `verify:tailwind-static` + `verify:tailwind-conflicts` + `verify:preview-css` + `verify:site-css` + `verify:site-catalog` + `verify:class-merge-table`（全部通过）
- 本仓依赖状态：`crates/diagram-desktop/Cargo.toml` 已升级至可移植的 crates.io `dioxus-shadcn = "0.10"`（`Cargo.lock` 锁定 `0.10.0`），并完成全部 4 项 `LANDED` 能力的端到端接入与单测/SSR 覆盖。
