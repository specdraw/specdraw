# Stage 7 设计规格与实施计划：品牌资产体系、Studio 轻编辑工作台与桌面分发 (`v0.5`)

> 本文档是 `SpecDraw` **Stage 7（方案 C）** 的单一设计真相源，对应 [TODOs.md](../TODOs.md) 中的 `S7.1`–`S7.8`。
> 目标：在不违背「纯声明式 IR + 零 `<foreignObject>` + 零高频帧 IPC + 零功耗回退」核心架构红线的前提下，补齐 SpecDraw 统一品牌视觉资产，将 `specdraw-studio` 从「精修查看器」升级为「高效轻编辑工作台」，并把桌面安装包正式纳入 GitHub Release 流水线。

---

## 1. 现状盘点与目标边界

`v0.4.0` 已在 crates.io（`specdraw-core` / `specdraw-cli`）与 GitHub Releases 正式发布，覆盖 7 大工程图种、5 套 WCAG-AA 主题、8 项几何质检、Mermaid 6 图种导入与零后端 WASM Playground。当前真实短板集中在三处：

1. **视觉品牌割裂且桌面端无原生图标**：Studio 顶栏仅用 `13×13` 黑白双框占位 SVG（`app.rs`）；`WindowBuilder` 未绑定窗口图标与 macOS Dock 图标（`main.rs`）；`playground/index.html` Favicon 风格独立；双语 README 缺少随深浅模式切换的品牌字标与 `1280×640` Social Preview。
2. **Studio 桌面端效率与轻编辑闭环缺口**：
   - **P0 瑕疵与视野短板**：双侧栏无法一键折叠（默认画布仅占 52%）、`Fit` 对称上下边距被底部悬浮 `Toolbar` 遮挡、`⌘R` 菜单标注但根 `onkeydown` 漏接、未保存切图/新建无防丢确认、`viewport.js` 的 `onContextMenu` 残留 ~50 行 `event.button === 0` 死代码、缺少拖拽文件打开/导入、最近文件列表与快捷键速查。
   - **P1 轻编辑缺口**：IR 编辑与画布缺少双向定位与防抖实时渲染；已支持改名/拖拽/改色/改拐点/删除，唯独缺语义「新增节点/连线/复制」；缺少多选批量微调与对齐分布；大图放大后缺缩略导览图。
3. **非 Rust 工程师获取 Studio 门槛高**：`.github/workflows/release.yml` 仅发布 CLI / Playground / Skill，尚未构建和分发桌面安装包（macOS `.app`/`.dmg`、Linux 桌面包、Windows `.zip`）。

### 当前版本（`v0.5`）明确不做与可执行重估条件

| 当前版本不做 | 为什么现在不做 | 可执行重估条件 |
| :--- | :--- | :--- |
| 多标签页多文档编辑 | 单文档 + 外部文件热监听已满足 AI Agent 协作主链路；多标签会成倍放大 `FileWatcher`、Undo 栈与视口实例复杂度 | 当外部真实 Issue 中明确要求同窗口多图标签对比编辑达到 `>= 5` 条时重估 |
| 自由矢量画笔 / 自由便签 / 任意贝塞尔绘图 | 与「声明式 IR + 8 项确定性几何质检」核心定位冲突，易滑向 ProcessOn/Figma 同质化深水区 | 仅在独立插件/标注层提案具备清晰 IR 隔离边界时重估 |
| 接入 Monaco / CodeMirror 等重型 JS 编辑器 | 纯 Rust `highlight.rs` 零外部依赖、零 `'unsafe-eval'`、启动极快 | 当真实用户提供 `> 2,000` 行单文件且实测 `highlight.rs` 键入延迟 `> 32ms/frame` 时重估 |

---

## 2. 模块级设计方案（按任务拆解）

### `S7.1` — 统一品牌与 Logo 资产体系及多端接入

#### 视觉语言与 Pure-SVG 单一真相源
- **核心色板**：延续 SpecDraw 标志性的 **Editorial Slate (`#0F172A`) + Blueprint Sky (`#38BDF8`) + Hot-Path Coral (`#EA580C`)**，深色画布配纯白/高对比描边，浅色单色版自动跟随 `currentColor`。
- **构图方案**：先产出 2–3 套极简几何纯 SVG 候选项（均满足零 `<foreignObject>`、`16px` Favicon 到 `1024px` Dock 全尺寸清晰），以「两枚语义节点卡片 + 圆角正交热路径构成字母 `S`」为主推荐方向，经确认并目检 `resvg` 光栅 PNG 后锁定唯一真相源。
- **资产目录与派生流水线**：
  - 源文件（`assets/brand/`）：
    - `specdraw-icon.svg`（`1024×1024` 圆角 squircle 主标，可用于 GitHub 组织头像与 App Icon）
    - `specdraw-mark-mono.svg`（`24×24` 像素对齐单色标，Studio 顶栏与深浅自适应）
    - `specdraw-logo-light.svg` / `specdraw-logo-dark.svg`（横版图形 + `SpecDraw` 字标，纯路径/内置字体无系统字体漂移）
    - `specdraw-og.svg` → `specdraw-og.png`（`1280×640` GitHub Social Preview 卡）
  - 确定性生成脚本（复用工作区 `resvg` 渲染 + 纯 Rust `.ico` 封装 + macOS `iconutil` 生成 `.icns`，零额外重依赖）：
    - `crates/specdraw-studio/assets/icons/icon-{32,128,256,512}.png`
    - `crates/specdraw-studio/assets/icons/app-icon.icns`（macOS bundle 图标）
    - `crates/specdraw-studio/assets/icons/app-icon.ico`（Windows 图标）
- **四端接入点**：
  1. `crates/specdraw-studio/src/main.rs`：解码内置 `icon-256.png` RGBA 传入 `WindowBuilder::with_window_icon(...)`；macOS 运行时通过已有 `objc2-app-kit`（增量开启 `NSApplication` + `NSImage` 特性，零新 crate）设置 Dock 图标，确保 `cargo run` 裸二进制与 `.app` 均显示原生图标。
  2. `crates/specdraw-studio/src/app.rs`：替换顶栏 `13×13` 占位 SVG 为正式品牌标；通过 `dioxus::document::Title`（或原生窗口标题 API）实时同步 OS 窗口标题（如 `• arch-engine.specdraw.yaml — SpecDraw Studio`）。
  3. `playground/index.html`：将 Favicon 与页眉品牌标统一为同一套 SVG。
  4. `README.md` 与 `README.zh-CN.md`：顶部接入 `<picture>` 标签自动适配 GitHub Light / Dark 主题横版 Logo Banner，同步升级 `playground/README.md` 展示引用。

---

### `S7.2` — P0 画布视野释放、Fit 底部避让与 3 处已验证瑕疵修复

1. **双侧栏折叠与 Zen 专注模式（复用 `dioxus-shadcn` 原生能力）**：
   - `dioxus-shadcn 0.10.1` 的 `ResizablePanel` 已原生提供 `collapsed: bool` 属性；配合对应 `ResizableHandle` 的条件渲染/隐藏与状态信号 `left_collapsed` / `right_collapsed`，将剩余百分比无缝分配给中央画布（全折叠时画布占 `100%`）。
   - 快捷键：`⌘[` 切换左栏、`⌘]` 切换右栏、`⌘\` 切换专注模式（记住折叠前状态，再次按下精确恢复）；顶栏与 `View` 菜单、`⌘K` 命令面板同步提供入口。
2. **`Fit` 避让底部悬浮工具栏**：
   - 在 `crates/specdraw-studio/src/viewport.rs` 新增 `ViewportCamera::fit_canvas_insets(canvas_w, canvas_h, viewport_w, viewport_h, top, right, bottom, left)`（`fit_canvas` 退化为等距调用），默认使用 `top = 24, right = 24, left = 24, bottom = 72` 避让底部悬浮 `Toolbar`（`bottom: 14px` + ~40px 高度 + 18px 呼吸留白）。
   - 同步更新 `crates/specdraw-studio/assets/viewport.js` 的初始/快捷 Fit 计算与单元测试，验证高长宽比图 Fit 后底边严格位于工具条上方。
3. **补齐 3 处代码瑕疵**：
   - **`⌘R` 快捷键**：在 `app.rs` 根 `onkeydown` 的 `accel` 分支补齐 `r` 键触发 `do_reload_from_disk()`（并 `prevent_default()` 防止 WebView 整页刷新）。
   - **未保存变更防丢保护**：在 `crates/specdraw-studio/Cargo.toml` 启用 `dioxus-shadcn` 原生 `alert-dialog` 特性，挂载在 `ResizablePanelGroup` 与 Transform 容器外。当 `workspace.dirty == true` 时，执行切换 Sample、新建模板、打开文件、拖拽打开或 Mermaid 导入前，暂存 `PendingAction` 并弹出确认框（`Save & Continue` / `Discard & Continue` / `Cancel`）；非脏状态零打扰直通。
   - **死代码清理**：删除 `crates/specdraw-studio/assets/viewport.js` 中 `onContextMenu` 残留的 ~50 行 `event.button === 0` 分支，补齐 `viewport_js_test.mjs` 右键菜单回归校验。

---

### `S7.3` — P0 桌面工作流顺手度（拖拽打开/导入、最近文件与快捷键速查）

1. **窗口拖拽文件直接打开 / 导入**：
   - 利用 `dioxus-desktop 0.7` 原生启用且跨平台的 `file_drop_handler`（`ondrop` 事件提供真实 OS 文件路径）+ `ondragenter`/`ondragover`/`ondragleave` 视觉投放遮罩（挂载在 Transform 容器外，禁用 `backdrop-filter`）。
   - 按扩展名路由：`.specdraw.yaml` / `.specdraw.yml` / `.specdraw.json` / `.yaml` / `.json` → 直接打开文件并启动 `FileWatcher`；`.mmd` / `.mermaid` → 自动走 `import_mermaid` 并展示导入结果 Toast；其他不支持扩展名给出明确错误提示。全部经过 `S7.2` 的 `dirty` 防丢保护。
2. **持久化 Recent Files（最近文件列表）**：
   - 新增纯 Rust 轻量存储模块（零外部 crate）：使用标准系统配置目录（macOS `$HOME/Library/Application Support/SpecDraw/recent.json`、Linux `$XDG_CONFIG_HOME/specdraw/recent.json` 回退 `$HOME/.config/specdraw/recent.json`、Windows `%APPDATA%\SpecDraw\recent.json`），保存最多 8 条最近打开/另存为路径（去重、最近优先、写临时文件原子替换）。
   - 接入 `File → Open Recent` 菜单项与 `⌘K` 命令面板（点击前校验文件仍存在，不存在则提示并自动剔除），提供 `Clear Recent Files`；全路径测试通过注入临时路径参数实现完全隔离单测。
3. **快捷键速查面板（`?` / `⌘/`）**：
   - 基于 `dioxus-shadcn` 的 `Dialog` + `Kbd`（挂载在 Transform 与 `ResizablePanelGroup` 外），按 5 组清晰呈现：**Navigation & Viewport**、**Selection & Editing**、**Canvas Precision**（`Shift` 8px 网格吸附、`Alt` 暂关磁吸、`Space` 拖画布、双击改名、双击删拐点、方向键微调）、**Panels & Layout**、**File & Export**。
   - 接入 `View → Keyboard Shortcuts`、`⌘K` 与根键盘事件（聚焦输入框/textarea 时严格放行 `?` 字符）。

---

### `S7.4` — P1 画布 ↔ IR 源码双向定位与防抖实时渲染

1. **纯 Rust 实体行号索引器（`crates/specdraw-studio/src/highlight.rs`）**：
   - 新增 `locate_entity_line_range(source: &str, format: SourceFormat, entity_id: &str, kind: EntityKind) -> Option<(usize, usize)>`，支持 YAML 与 JSON 两种格式精准定位 `nodes` / `layers` / `participants` / `edges` / `subgraphs` / `groups` / `root` 中目标 ID 的起止 1-based 行号（零外部解析依赖，覆盖全部 7 类图种单测）。
   - 扩展 `highlight_ir_html` 与 `gutter_html` 接受 `selected_range: Option<(usize, usize)>`，输出 `.hl-line.is-selected` / `.hl-ln.is-selected` 柔和高亮态（错误行优先级高于选中行）。
2. **双向滚动联动（零高频 IPC）**：
   - 当用户在画布点击节点/连线、大纲选中图元或点击 Lint 告警项，且左侧处于 `IR` 标签页（或切换至 `IR` 标签页）时，向 `viewport.js` 发送一次离散 `scroll_ir_line` 指令，将 `<textarea>` 与高亮层平滑滚动至目标行居中。
   - 当焦点在 IR 编辑器内移动光标/点击行时，不强制抢夺画布视口，避免打断手写编辑节奏。
3. **可开关 Auto-Apply（300ms 防抖实时渲染）**：
   - 在左侧 IR 编辑器 `Toolbar` 增加 `Auto` 开关（`dioxus-shadcn` `Switch` 或 `ToolbarToggle`，默认开启；手动 `Apply ⌘↵` 依然可用）。
   - 使用单个版本计数器 + `300ms` 防抖异步任务（纯事件触发，静止时 **0 后台线程、0% CPU**）：
     - 解析与布局成功：更新画布 SVG、保留当前 `ViewportCamera` 缩放平移与编辑器滚动条位置，合并连续打字为合理的 Undo 快照（或在静音窗口合并）。
     - 解析出错：保留上一次合法渲染 SVG 不闪白，仅在编辑器高亮错误行并展示紧凑错误角标；修复语法后自动恢复绿灯渲染。

---

### `S7.5` — P1 最小语义「增」闭环（Add Node / Quick Connect / Duplicate `⌘D`）

保持声明式 IR `diagram` 语义纯洁性与 `overrides` 物理分离，补齐 CRUD 最后一块短板：

1. **全 7 图种语义新增节点（`add_node`）**：
   - 确定性无冲突 ID 生成器（扫描当前文档全部已有 ID，按图种语义前缀递增，如 `svc_N` / `node_N` / `step_N` / `cls_N` / `tbl_N` / `st_N` / `p_N`）。
   - 按 7 类图种分别落地最小合法语义结构：
     - `arch`：在当前选中节点所属 `layer`（或首个/最后一个 layer）追加节点，自动分配未占满列位或新行，零覆盖冲突；
     - `mindmap`：在选中节点下追加子节点（未选中则追加到根节点），自动继承分支色系；
     - `sequence`：追加新 `Participant`（默认 `service` 角色）；
     - `flowchart`：在当前选中子图或顶层追加 `process` 节点；
     - `class`：追加带默认字段/方法槽的 `ClassNode`；
     - `er`：追加带 `id` 主键列的 `ErEntity` 表卡片；
     - `state`：追加新 `StateNode`（`normal` 类型）。
   - 新增后自动选中该节点、重排渲染并平滑居中/聚焦，方便直接双击或右侧改名。
2. **快速连接连线（`add_edge`）**：
   - 在节点 Inspector 与画布右键菜单提供 `Connect to…`（支持选择目标节点 + 可选标签/样式；`sequence` 图种对应「添加消息至目标参与者」；`mindmap` 对应跨分支 `link`）。
   - 防止重复非法自连（`sequence`/`state`/`flowchart` 允许合法自环，其余给出明确提示）。
3. **复制选中节点（`duplicate_selected_node`，`⌘D`）**：
   - 深拷贝目标节点语义属性（形状、颜色 Tone、字段/属性列表等），赋予新稳定 ID 与带 `Copy` 后缀的可编辑标题，并放置在相邻非重叠语义槽位（不复制旧坐标 override 以免精确重叠）。
4. **统一事务与入口**：
   - 所有新增/连线/复制操作均走 `HistoryStack` 单步原子 Undo/Redo；入口覆盖顶部/底部工具栏、`Edit` 菜单、画布右键菜单、Inspector 与 `⌘K` 命令面板；补齐全 7 类图种单测与 8 项几何质检验证（新增默认图元不破坏 0 错误门禁）。

---

### `S7.6` — P1 多选、批量移动/配色与对齐分布

1. **选择模型扩展（`crates/specdraw-studio/src/state.rs`）**：
   - 保留主选中实体（`selected: Option<SelectedEntity>`）以向后兼容单选 Inspector 与键盘重命名，同时引入 `multi_selected_nodes: Vec<String>`（去重保序，主选中节点始终同步）。
   - 交互契约（与现有单指拖画布平移零冲突）：
     - `Shift + Click` 节点：切换加入/移出多选集合；
     - `Shift + Drag` 画布空白区：绘制低开销纯 CSS 框选矩形（marquee），`pointerup` 时基于 SVG 节点包围盒相交计算命中集合并一次性提交 `marquee_select` IPC；
     - `⌘A`（焦点不在输入框时）：选中当前画布全部可移动节点；`Esc` 或点击空白处清空选择。
2. **60fps 批量拖拽（`viewport.js` 零高频 IPC）**：
   - 选中 `>= 2` 个节点时，拖移其中任意节点会在 `viewport.js` 内按同一 `(dx, dy)` 同步平移全部选中节点 SVG 分组，并实时橡皮筋重绘所有关联边（支持 `Shift` 8px 网格吸附与对未选中节点的对齐参考线）。
   - `pointerup` 仅发送单次 `nodes_move_commit` IPC，Rust 将全部节点坐标偏移写入 `overrides.nodes` 并压入 **1 条原子 Undo 快照**。
3. **批量检查器与对齐/分布操作**：
   - 当 `multi_selected_nodes.len() >= 2` 时，右侧 Inspector 自动呈现 **Multi-Selection** 卡片：
     - 批量切换 8 色语义 `ColorSwatch`（单条 Undo）；
     - 6 向对齐：**Align Left / Center X / Right / Top / Middle Y / Bottom**（基于当前渲染 `Rect` 几何边界计算每个节点的 `dx`/`dy` 增量写入 `overrides.nodes`，单条 Undo）；
     - 双向等距分布（`>= 3` 节点启用）：**Distribute Horizontally / Vertically**（按外沿中心/间距均分，单条 Undo）；
     - 批量重置覆写 / 批量安全删除（单条 Undo）。
   - 覆盖对齐数学单测（含带既有 `overrides` 累加与非等宽节点）、批量 Undo 原子性测试与 `viewport_js_test.mjs` 框选+批量拖拽零 IPC 仿真测试。

---

### `S7.7` — P1 大图可开关纯 SVG Minimap 导览图

1. **视觉与触发策略**：
   - 右下角悬浮紧凑卡片（~`188×124px`），默认折叠不占视野；当图节点数 `>= 20` 时工具栏 Minimap 图标显示微弱可用提示，用户可通过底部 `Toolbar` 按钮、`View → Toggle Minimap`、`⌘K` 或单键 `M`（非输入焦点）随时展开/关闭。
   - **纯 SVG 轻量复用**：不二次渲染全文 SVG，而是直接基于 `StudioWorkspace` 已有的画布总尺寸与节点几何框（`PeerNodeBox` + 选中高亮标记）生成极简低节点数 `<svg>` 缩略图，避免 DOM 膨胀。
2. **零高频 IPC 双向同步（`viewport.js`）**：
   - 主画布平移/缩放时，`viewport.js` 在同一 `rAF` 周期直接更新 Minimap 内蓝色视口框的 `x/y/width/height`，**零 Rust IPC**。
   - 用户在 Minimap 上点击或拖动视口框时，`viewport.js` 实时换算主画布 `camera.pan_x / pan_y` 并驱动 `transform: matrix(...)`，仅在 `pointerup` 提交单次 `viewport_commit`。
3. **红线与功耗验证**：
   - 零 `<foreignObject>`、零 `backdrop-filter`、收起态不渲染任何定时/监听负载；在 `viewport_js_test.mjs` 补齐 Minimap 坐标映射与拖动零 IPC 仿真测试。

---

### `S7.8` — Studio 原生桌面安装包分发、CI/Release 流水线与 Stage 7 验收 (`v0.5.0`)

1. **标准元数据与原生打包脚本**：
   - 新增 `crates/specdraw-studio/Dioxus.toml`（`identifier = "dev.specdraw.studio"`、资源/图标路径对齐 `assets/icons/`），支持本地 `dx bundle`。
   - 新增确定性、零重外部依赖的打包脚本：
     - `scripts/package-studio-macos.sh`：组装标准 `SpecDraw Studio.app`（`Info.plist` 含 `CFBundleIconFile`、`.specdraw.yaml`/`.specdraw.json` 文档类型声明 `CFBundleDocumentTypes`、高 DPI `NSHighResolutionCapable` + `Resources/app-icon.icns` + `MacOS/specdraw-studio`），并使用系统自带 `hdiutil` 生成压缩 `.dmg`（附 `Applications` 软链便于拖放安装）。
     - Linux 打包：产出 `specdraw-studio-x86_64-unknown-linux-gnu.tar.gz`（含二进制、`specdraw-studio.desktop`、`icon-256.png`、`LICENSE`、`README.md`）。
     - Windows 打包：通过 `build.rs`（或资源嵌入）绑定 `app-icon.ico` 到 `specdraw-studio.exe`，产出 `specdraw-studio-x86_64-pc-windows-msvc.zip`。
2. **CI / Release 流水线扩展（`.github/workflows/release.yml`）**：
   - 新增 `build-studio` 矩阵任务：
     - `macos-15-intel`：`x86_64-apple-darwin`（原生打包 `.dmg`）与验证 `aarch64-apple-darwin` 交叉编译可行性（若 `objc2`/`tao` 跨平台链接通过则同步产出 arm64 `.dmg`，否则显式记录架构说明并避免不稳定 arm64 Runner 超时）；
     - `ubuntu-latest`：安装 `libwebkit2gtk-4.1-dev` + `libgtk-3-dev` + `libayatana-appindicator3-dev`（复用 `ci.yml` 实测通过的依赖集）打包 Linux Desktop 归档；
     - `windows-latest`：编译 `specdraw-studio.exe` 并打包 `.zip`。
   - 所有桌面包产物汇总进入 `publish-release` 的 `SHA256SUMS.txt` 并随 GitHub Release 一并发布。
3. **上游 `dioxus-ui` 反哺复核与 Stage 7 全量验收**：
   - 梳理 Stage 7 实现过程中发现的任何 `dioxus-shadcn` 通用能力缺口（如 `AlertDialog`、`ResizablePanel` 折叠动画/手势、`Switch` 紧凑尺寸等），按纪律先记录至 [docs/DIOXUS_UI_FEEDBACK.md](DIOXUS_UI_FEEDBACK.md)。
   - 执行全仓 6 项必跑门禁 + Release 实机回归验证（窗口/Dock 品牌图标、Light/Dark 双主题视觉验收、前台/后台 `top` 空闲 `0.0%` CPU、`LD_LIBRARY_PATH=/opt/homebrew/lib` 下 Copy PNG 无闪退、本地 `.app`/`.dmg` 启动冒烟测试）。

---

## 3. 全局工程红线与退出门禁

Stage 7 每个原子任务（`S7.1`–`S7.8`）提交前均必须全绿通过以下 6 项门禁：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo check -p specdraw-core --target wasm32-unknown-unknown
cargo check -p specdraw-core --no-default-features --features wasm --target wasm32-unknown-unknown
node crates/specdraw-studio/tests/viewport_js_test.mjs
```

核心红线（一票否决）：
- **零 `.unwrap()` / `.expect()`** 于生产 Rust 代码；
- **零 `<foreignObject>`** 于全部 SVG（含品牌 SVG 与 Minimap）；
- **零高频帧 Rust IPC**（平移、缩放、多选拖拽、框选、Minimap 拖动、IR 滚动同步）；
- **零 `backdrop-filter`**，空闲 CPU 实测保持 `0.0%`；
- **所有 Overlay 挂载在 `ResizablePanelGroup` 与 Transform 容器外**（`ContextMenu`、`AlertDialog`、`Dialog`、拖拽遮罩）。
