# `dioxus-ui` 上游反馈与反哺台账 (`DIOXUS_UI_FEEDBACK`)

> 本文件记录开发 `specdraw-studio`（早期名 `diagram-desktop`）过程中对上游组件库 [dioxus-ui](https://github.com/dioxuspress/dioxus-ui)（`dioxus-shadcn`）发现的通用能力缺口、交互边界与上游提议。
>
> **执行纪律**：
> 1. **只提炼通用能力**：绝不把图表画布、节点/连线渲染器等业务领域组件塞入 `dioxus-ui`。
> 2. **先复现再上游修**：`AUDIT-CANDIDATE` 条目来自前期代码审计，须在 Stage 2 桌面端真实命中并复现后转为 `CONFIRMED`，再按批次提交上游 RFC/PR（遵守上游 SemVer、`template_parity` 与 `npm run verify`）。
> 3. **禁止下游脏 hack**：命中通用缺陷时在台账登记并推动上游修复，不在 `specdraw-studio` 里维护长期私有魔改补丁。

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

### FB-diagram-004 — 桌面工作台高频通用新原语（`ColorPicker` / `ColorSwatch` & `Toolbar`；`InlineEdit` 暂缓）
- **状态**：`LANDED`（上游 PR [#37](https://github.com/dioxuspress/dioxus-ui/pull/37) 已合入 `dioxus-ui` `main` @ `d8abcd87`，发版 PR [#38](https://github.com/dioxuspress/dioxus-ui/pull/38) 合入 `7ee2084b` 并随 `dioxus-shadcn 0.10.1` 发布至 crates.io，附注标签 `v0.10.1`；`specdraw-studio` 已升级至 `dioxus-shadcn = "0.10.1"` 并全面回切原生组件）
- **上游位置**：`crates/dioxus-shadcn/src/{color_picker.rs, toolbar.rs}` 及对应 CLI 模板、注册表、双语文档与站点示例（公开组件数 100 → 102）
- **复现证据（真实多处消费者）**：
  - **`ColorPicker` / `ColorSwatch`**（3 处真实消费者）：`specdraw-studio` 在 Node Inspector（8 色语义色板）、Edge Inspector（8 色语义色板 + 原生 `<input type="color">` + Hex `Input`）与 Theme Inspector（6 个白名单主题 Token）均手写了同类色块与 `#RRGGBB` 校验样板，且需要分离 `on_value_change`（实时预览）与 `on_value_commit`（单条 Undo 快照）。
  - **`Toolbar`**（2 处真实消费者）：画布底部悬浮视口控制条（Undo/Redo/Flow/Zoom/Fit）与左侧 IR 编辑器工具条（YAML/JSON/Revert/Apply）均需 WAI-ARIA `role="toolbar"` 单 `Tab` 停留点、方向键漫游焦点与区分动作按钮（无 `aria-pressed`）vs 开关按钮（`aria-pressed`）。
  - **`InlineEdit`（当前版本暂缓上游抽离）**：Stage 4 已先在 Inspector 中落地防 IME 抖动重命名框；待出现第二处行内双态编辑消费者时再评估上游 RFC。
- **落地与下游接入**：
  - 上游 RFC 0086 在 `dioxus-shadcn 0.10.1` 交付 `ColorPicker` / `ColorSwatch`（`ColorPickerSize::Sm`、内置 `#RGB`/`#RRGGBB` 校验、草稿态红框与 `on_value_change`/`on_value_commit` 双回调）与 `Toolbar` / `ToolbarGroup` / `ToolbarButton` / `ToolbarToggle` / `ToolbarSeparator`（`role="toolbar"` 单 Tab 停留点与方向键漫游焦点）。
  - 下游 `crates/specdraw-studio/Cargo.toml` 升级至 `dioxus-shadcn = "0.10.1"`，启用 `color-picker` 与 `toolbar` 特性，并移除已不再使用的 `separator` 特性。
  - 下游 `crates/specdraw-studio/src/{app.rs, state.rs}` 与 `assets/studio.css`：
    - Node Inspector 与 Edge Inspector 8 色语义色板全部替换为原生 `ColorSwatch`，删除手写 `.studio-swatch-btn*`/`.studio-swatch-dot` 样式；
    - Edge Inspector 自定义色与 Theme Inspector 全部 6 个白名单 Token（`Accent`/`Background`/`Surface`/`Border`/`Ink`/`Muted`）切换为原生 `ColorPicker { size: ColorPickerSize::Sm }`，配套 `preview_edge_color`/`commit_edge_color` 与 `preview_theme_token`/`commit_theme_token` 保证拖拽调色实时预览、松手/确认仅落盘 1 条 Undo 快照，且聚焦失焦默认色不产生冗余脏状态；
    - 画布底部悬浮控制条与左侧 IR 编辑器工具条全面切换为原生 `Toolbar`/`ToolbarGroup`/`ToolbarButton`/`ToolbarToggle`/`ToolbarSeparator`，并隔离工具条内方向键避免误触发画布节点微调；
    - 补齐 `studio.css` 工具类桥接与 WebKit 控件重置规则，纳入 `ssr_emitted_base_utility_classes_are_backed_by_studio_css` 自动化防漂移测试。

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

- 文档：[RFC 0085: Canvas Workbench Overlay and Input Ergonomics](https://github.com/dioxuspress/dioxus-ui/blob/main/docs/rfcs/0085-canvas-workbench-overlay-and-input-ergonomics.md)
- 上游合入与发版：`dioxus-ui` `main` @ `aa612ab8` → crates.io `dioxus-shadcn 0.10.0`（同步 `dioxus-shadcn-core 0.10.0`、`dioxus-shadcn-primitives 0.10.0`）
- 上游通过门禁：
  - `cargo fmt --all -- --check` + `cargo deny check` + `typos`（pre-commit 全绿）
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`（0 警告）
  - `cargo test --workspace --all-features`（480+ 测试全绿，含新增 RFC 0085 单测与 SSR 测试）
  - `cargo test -p dioxus-shadcn-cli --test registry`（10/10）与 `--test template_parity`（2/2）
  - `./scripts/generated-fixture-smoke.sh`（100 模板源码拷贝夹具全绿）
  - `npm run verify` + `verify:tailwind-static` + `verify:tailwind-conflicts` + `verify:preview-css` + `verify:site-css` + `verify:site-catalog` + `verify:class-merge-table`（全部通过）
- 本仓依赖状态：`crates/specdraw-studio/Cargo.toml` 已升级至可移植的 crates.io `dioxus-shadcn = "0.10.1"`（`Cargo.lock` 锁定 `0.10.1`），并完成全部 5 项 `LANDED` 能力的端到端接入与单测/SSR 覆盖。

---

## `dioxus-shadcn 0.10.1` 上游发布与下游接入记录（`dioxus-ui` PR [#37](https://github.com/dioxuspress/dioxus-ui/pull/37) & PR [#38](https://github.com/dioxuspress/dioxus-ui/pull/38)）

- 文档：[RFC 0086: ColorPicker and Toolbar Workbench Primitives](https://github.com/dioxuspress/dioxus-ui/blob/main/docs/rfcs/0086-color-picker-and-toolbar-workbench-primitives.md)
- 上游合入与发版：`dioxus-ui` `main` @ `7ee2084b`（标签 `v0.10.1`）→ crates.io 全 4 个 Crate 发布就绪（`dioxus-shadcn-core 0.10.1`、`dioxus-shadcn-primitives 0.10.1`、`dioxus-shadcn 0.10.1`、`dioxus-shadcn-cli 0.10.1`）
- 上游通过门禁：`npm run verify:release` 全绿（含 `verify:semver` 对比 `v0.10.0` `202/202` 通过、102 特性与 102 模板源码拷贝冒烟、`verify:fullstack-hydration`、`verify:csp` 59 个严格 CSP 夹具）+ `cargo publish --workspace --dry-run` 全通过
- 下游接入范围：Node/Edge 8 色 `ColorSwatch`、Edge 自定义色 + Theme 6 Token `ColorPicker`（支持实时预览与单条 Undo 提交）、Canvas 浮动视口与左侧 IR 编辑器 `Toolbar`（`role="toolbar"` 方向键漫游焦点与单 Tab 停留点）

---

## Stage 7（`v0.5.0`）新增上游复核台账

在 Stage 7 期间，`dioxus-shadcn 0.10.1` 的 `ResizablePanel { collapsed }`、`AlertDialog`、`MenubarSub`、`Dialog`、`Kbd`、`Toolbar`、`ColorSwatch`、`ColorPicker` 均零阻塞支撑了折叠/Zen 模式、未保存防丢确认、Recent Files 子菜单、快捷键速查与多选批量调色；同时记录 2 处真实复现的通用增强建议，待下一批次集中反哺上游 `dioxus-ui`：

### FB-diagram-006 — `AlertDialogAction` / `AlertDialogCancel` 缺少 `..attributes` 透传
- **状态**：`LANDED`（上游 PR [#39](https://github.com/dioxuspress/dioxus-ui/pull/39) 合入 `dioxus-ui` `main` @ `38f88491`，发版 PR [#40](https://github.com/dioxuspress/dioxus-ui/pull/40) 合入 `aa35a028` 并随 `dioxus-shadcn 0.11.0` 发布，附注标签 `v0.11.0`；`specdraw-studio` 已升级至 `dioxus-shadcn = "0.11.0"` 并透传动作按钮 `data-testid`）
- **上游位置**：`crates/dioxus-shadcn/src/alert_dialog.rs`（及 CLI 模板）
- **复现证据**：
  - `specdraw-studio` 使用 `AlertDialog` 拦截 `dirty == true` 时的文档替换操作；`AlertDialogContent` 支持 `#[props(extends = GlobalAttributes)]` 透传 `data-testid`，但 `AlertDialogAction` 与 `AlertDialogCancel` 均未暴露 `#[props(extends = GlobalAttributes)]`，无法在动作按钮上直接附加 `data-testid` 或自定义 `aria-*` 属性。
- **落地与下游接入**：
  - 上游 `dioxus-shadcn 0.11.0` 为 `AlertDialogAction` 与 `AlertDialogCancel` 补齐 `#[props(extends = GlobalAttributes, extends = button)]` 透传。
  - 下游 `crates/specdraw-studio/src/ui/dialogs.rs` 已为未保存保护弹窗的取消、放弃与保存按钮分别透传 `data-testid="studio-unsaved-cancel"` / `"studio-unsaved-discard"` / `"studio-unsaved-save"` 并纳入 SSR 回归测试。

### FB-diagram-007 — `MenubarSubTrigger` 依赖 Tailwind 任意值 `after:[mask:url(...)]` 生成子菜单箭头
- **状态**：`LANDED`（上游 PR [#39](https://github.com/dioxuspress/dioxus-ui/pull/39) / PR [#40](https://github.com/dioxuspress/dioxus-ui/pull/40) 随 `dioxus-shadcn 0.11.0` 发布；`specdraw-studio` 已删除 `::after` mask 回退规则与 SSR `after:[mask:` 豁免）
- **上游位置**：`crates/dioxus-shadcn/src/{menu_marks.rs, menubar.rs, dropdown_menu.rs, context_menu.rs}`（及 CLI 模板）
- **复现证据**：
  - `specdraw-studio` 使用 `MenubarSub` / `MenubarSubTrigger` 实现 `File → Open Recent` 子菜单；`MenubarSubTrigger` 发射任意值类名 `after:[mask:url(...)]`，在脱离 Tailwind JIT 构建管的纯 CSS 桌面 WebView 场景下无法直接渲染右侧展开箭头，下游须额外通过 `[role="menuitem"][aria-haspopup="menu"]::after` 提供回退规则，并在 SSR 工具类守护测试中显式豁免 `after:[mask:`。
- **落地与下游接入**：
  - 上游 `dioxus-shadcn 0.11.0` 将 `MenubarSubTrigger` / `DropdownMenuSubTrigger` / `ContextMenuSubTrigger` 的展开箭头统一改为内联轻量 `<svg>`（`ms-auto size-4 shrink-0 rtl:rotate-180`，`aria-hidden="true"`），彻底消除对 `after:[mask:url(...)]` 的隐式依赖。
  - 下游 `crates/specdraw-studio/assets/studio.css` 已移除 `[role="menuitem"][aria-haspopup="menu"]:not([data-dxui-menubar-trigger])::after` 及 `.after\:*` 兜底规则，改由标准 `.ms-auto` / `.size-4` / `.shrink-0` / `.rtl\:rotate-180` 驱动；`crates/specdraw-studio/src/app_tests.rs` 已删除 `after:[mask:` 白名单豁免并新增内联 `<svg>` 箭头 SSR 断言。

---

## Stage 8（`v0.5.1`）新增上游复核台账

### FB-diagram-008 — `anchored_overlay` 缺少纵向 `y` 视口钳制且存在二次右键外部关闭竞态
- **状态**：`LANDED`（上游 PR [#39](https://github.com/dioxuspress/dioxus-ui/pull/39) / PR [#40](https://github.com/dioxuspress/dioxus-ui/pull/40) 随 `dioxus-shadcn 0.11.0` 发布；`specdraw-studio` 已删除 `ctx_opened_at` 180ms 右键关闭竞态兜底）
- **上游位置**：`crates/dioxus-shadcn/src/{anchored_overlay.rs, context_menu.rs, menubar.rs, dropdown_menu.rs}`（及 CLI 模板）
- **复现证据**：
  1. **纵向裁剪**：`anchored_overlay_script` 仅对横向 `x` 执行了 `Math.min(Math.max(padding, x), Math.max(padding, viewportWidth - padding - width))`，而纵向 `y = side === "top" ? rect.top - height - offset : rect.bottom + offset` 未按 `[padding, viewportHeight - padding - height]` 钳制。当 `ContextMenuContent` 在窗口中下部展开且菜单项较多时，顶部或底部菜单项直接超出视口裁切。
  2. **二次右键竞态**：当一个 `ContextMenu` 处于打开状态时，在画布另一处右键点击会先后触发 `document` 捕获阶段 `pointerdown`（`e.button === 2`）与画布 `contextmenu`。`anchored_overlay_script` 在捕获阶段收到 `button === 2` 后通过独立 eval 通道异步回传 `"pointer-outside"`，与下游 `viewport.js` 发送的新 `context_menu_request` 产生竞态——若 `"pointer-outside"` 晚到达，会立即关闭刚刚重新打开的菜单。
- **落地与下游接入**：
  - 上游 `dioxus-shadcn 0.11.0` 在 `anchored_overlay_script` 中对 `x`/`y` 双轴统一做 `[padding, viewport - padding - size]` 视口钳制（并同步为菜单浮层增加 `max-h-[calc(100dvh-16px)]` 高度保护），且在点锚定浮层 `onPointerDown` 中忽略二次右键与 macOS `Ctrl+Click`、在未 `preventDefault()` 的外部 `contextmenu` 或其他点锚定浮层触发 `dxui:point-overlay-open` 时准确关闭旧菜单。
  - 下游 `crates/specdraw-studio/src/{app.rs, ui/mod.rs, ui/sidebar.rs, ui/actions.rs, ui/context_menu.rs}` 已彻底删除 `ctx_opened_at` 与 180ms 关闭窗口临时绕过，`ContextMenu::on_open_change` 回归简洁无状态关闭。

---

## `dioxus-shadcn 0.11.0` 上游发布与下游接入记录（`dioxus-ui` PR [#39](https://github.com/dioxuspress/dioxus-ui/pull/39) & PR [#40](https://github.com/dioxuspress/dioxus-ui/pull/40)）

- 上游合入与发版：`dioxus-ui` `main` @ `38f88491`（PR #39 修复 `FB-diagram-006/007/008`）→ `aa35a028`（PR #40，附注标签 `v0.11.0`）→ crates.io 全 4 个 Crate 发布就绪（`dioxus-shadcn-core 0.11.0`、`dioxus-shadcn-primitives 0.11.0`、`dioxus-shadcn 0.11.0`、`dioxus-shadcn-cli 0.11.0`）
- 本仓依赖状态：`crates/specdraw-studio/Cargo.toml` 已升级至 `dioxus-shadcn = "0.11.0"`（`Cargo.lock` 锁定 `0.11.0`），全部 `FB-diagram-001` 至 `FB-diagram-008` 均已清零并转为 `LANDED`。
