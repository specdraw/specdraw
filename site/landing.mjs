// SpecDraw Landing Page controller:
// - EN / zh-CN localization (shared localStorage key with /playground/)
// - Two-state color-scheme toggle (Modern Web Guidance `dark-mode-toggle`)
// - Accessible tablists with arrow-key navigation & `beforematch` reveal (Modern Web Guidance `tabs`)
// - Copy-to-clipboard buttons with polite live-region announcements

const COLOR_SCHEME_KEY = 'specdraw-color-scheme';
const LOCALE_KEY = 'specdraw-playground-locale';

const MESSAGES = {
  en: {
    navGallery: 'Gallery',
    navCompare: 'Why SpecDraw',
    navAi: 'AI & Git Diff',
    navInstall: 'Install',
    navPrivacy: 'Privacy',
    navPlayground: 'Open Playground →',
    heroKicker: 'Pure Rust · 9 Diagram Kinds · Zero <foreignObject> · MIT',
    heroTitle: 'Declarative Engineering Diagrams, Built for AI Agents & Humans.',
    heroLead:
      'Write semantic topology once in .specdraw.yaml. SpecDraw compiles it in milliseconds with exact cosmic-text typography, 8px A* orthogonal routing, 33 built-in tech-stack icons, 8 deterministic lint gates, and 5 WCAG-AA themes — across SVG, 2× PNG, vector PDF, editable PPTX, Desktop Studio, and zero-backend WASM.',
    ctaPlayground: 'Launch WASM Playground',
    ctaDiff: 'Try Visual Arch Diff',
    ctaInstall: 'Install CLI & App',
    metricParity: 'Cross-OS Text Parity',
    metricSpeed: 'Pure-Rust SVG Compile',
    metricIcons: 'Built-In SVG Tech Icons',
    metricDeps: 'Node.js / Chromium Deps',
    heroStageStatus: 'PASS · 0 errors · 0 crossings',
    heroStageCaption: 'Cloud & AI Architecture · Auto Light/Dark Pure SVG',
    heroStageEdit: 'Edit this diagram in WASM Playground →',
    galleryEyebrow: '9 Engineering Diagram Kinds',
    galleryTitle: 'One Semantic IR. Every Engineering Diagram.',
    gallerySub:
      'Switch between all 9 built-in diagram engines below — every SVG is pre-rendered with zero <foreignObject> and opens directly inside the zero-backend WASM Playground.',
    openInPlayground: 'Open in WASM Playground →',
    compareEyebrow: 'Mermaid vs SpecDraw',
    compareTitle: 'Migrate Existing Mermaid in One Command. Eliminate Broken Layouts.',
    compareSub:
      'Keep your existing Mermaid diagrams and import all 8 dialects deterministically (`specdraw import --enhance --strict`) with 8-gate geometric self-checking and lossless human/AI separation.',
    compareFlowTitle: 'Nested Flowchart + Retry Loop (Mermaid Import)',
    compareFlowDesc:
      'Imported from fixtures/mermaid/order-flow.mmd with zero node collisions, orthogonal rounded routes, and collision-free pill labels.',
    compareSeqTitle: 'OAuth2 PKCE Sequence (Dark Theme Import)',
    compareSeqDesc:
      'Imported from fixtures/mermaid/oauth-sequence.mmd with nested alt/loop fragments, WCAG-AA dark palette, and crisp role badges.',
    thDimension: 'Dimension',
    thMermaid: 'Traditional Mermaid (mmdc / Browser)',
    thSpecdraw: 'SpecDraw (Pure Rust)',
    rowText: 'Typography & Parity',
    rowTextM: 'Relies on <foreignObject> & browser fonts; CJK wrapping clips across OS / headless PDF.',
    rowTextS: 'Zero <foreignObject>; 5 bundled SIL OFL fonts + cosmic-text achieve <= 1.06px parity across SVG, PNG, PDF & WKWebView.',
    rowRouting: 'Routing & Labels',
    rowRoutingM: 'Curves frequently cross nodes or collide with edge labels in dense graphs.',
    rowRoutingS: '8px-grid A* orthogonal bus router with rounded bends, line-jump bridges & obstacle-free pill labels.',
    rowAi: 'AI Self-Healing Loop',
    rowAiM: 'Syntax errors only; blind to overlapping text, broken aspect ratios & crossed boxes.',
    rowAiS: 'IR Validator 2.0 + 8 geometric lint gates return exact line/column & target_id so Agents heal to 0 errors in 1–2 turns.',
    rowCollab: 'Human + AI Editing',
    rowCollabM: 'Manual visual tweaks are lost on code edits, or locked inside binary canvas files.',
    rowCollabS: 'Physical split between semantic `diagram` and visual `overrides`; Desktop Studio tweaks survive AI topology edits.',
    rowRuntime: 'Runtime & Exports',
    rowRuntimeM: 'Requires Node.js + Puppeteer + hundreds of MB of Headless Chromium.',
    rowRuntimeS: 'Single ~15 MB Rust binary outputting SVG, 2× PNG, vector PDF & native editable DrawingML .pptx.',
    aiEyebrow: 'AI-Native & Git-Native',
    aiTitle: 'Closed-Loop Architecture Diagrams Inside Your Agent & Pull Requests.',
    aiSub:
      'SpecDraw runs natively as a stdio MCP server, Git diff analyzer, VS Code / Cursor extension, and Markdown CI guard.',
    cardMcpTag: '8-Tool Stdio MCP + Skill',
    cardMcpTitle: 'Self-Healing AI Agent Loop',
    cardMcpDesc:
      'Register `specdraw mcp` in Claude Code, Cursor, Antigravity, or Codex. Agents generate IR, run 8-gate lint + optional Base64 PNG visual self-check, and converge to 0 overlaps.',
    cardDiffTag: 'Git-Native Architecture Diff',
    cardDiffTitle: 'Visual PR Reviews & Breaking Alerts',
    cardDiffDesc:
      'Run `specdraw diff --git main...HEAD` or `.github/actions/pr-diff` across .specdraw.yaml, K8s, Protobuf, GraphQL, SQL, Prisma, Compose, Cargo & OpenAPI to render 3-tone diff SVGs and catch breaking deletions.',
    cardMdTag: 'Markdown & Docs CI',
    cardMdTitle: 'Zero-Drift Fenced Diagrams',
    cardMdDesc:
      'Author ```specdraw blocks directly inside README or DioxusPress docs. `specdraw md --write` updates dual-theme SVGs incrementally and `--check` guards CI.',
    installEyebrow: 'Global & China-Friendly Mirror',
    installTitle: 'Install CLI, Desktop Studio & Editor Extensions.',
    installSub:
      'Primary downloads are served from Cloudflare R2 (dl.specdraw.dev) with automatic GitHub Releases fallback and SHA-256 verification. macOS builds are Apple Developer ID signed & notarized.',
    copyBtn: 'Copy',
    copiedToast: 'Copied to clipboard',
    copyFailedToast: 'Clipboard copy failed',
    installMirrorNote:
      'Prefer GitHub Releases directly? Pass SPECDRAW_MIRROR=github or browse immutable archives & SHA256SUMS.txt on GitHub Releases.',
    footerNote: 'MIT License · Bundled SIL OFL 1.1 Fonts · Zero Telemetry · Zero Backend',
    footerTerms: 'Terms & Refunds',
    footerPrivacy: 'Privacy',
    backHome: '← Back to SpecDraw Home',
    langBtn: '中文',
  },
  zh: {
    navGallery: '9 大图种',
    navCompare: '对比 Mermaid',
    navAi: 'AI 与 Git Diff',
    navInstall: '安装下载',
    navPrivacy: '隐私政策',
    navPlayground: '打开演练场 →',
    heroKicker: '纯 Rust · 9 大工程图种 · 零 <foreignObject> · MIT 开源',
    heroTitle: '为 AI Agent 与工程师而生的纯 Rust 声明式工程图引擎。',
    heroLead:
      '只需用 .specdraw.yaml 描述一次语义拓扑，SpecDraw 即可在毫秒级完成 cosmic-text 精准排版、8px A* 正交避障路由、33 枚内置技术栈矢量图标、8 项确定性几何质检与 5 套 WCAG-AA 主题渲染——统一输出 SVG、2× PNG、矢量 PDF 与原生可编辑 PPTX，覆盖桌面端与零后端 WASM。',
    ctaPlayground: '启动 WASM 在线演练场',
    ctaDiff: '体验视觉架构 Diff',
    ctaInstall: '安装 CLI 与桌面端',
    metricParity: '跨端文字像素误差',
    metricSpeed: '纯 Rust SVG 编译',
    metricIcons: '内置纯 SVG 技术图标',
    metricDeps: 'Node.js / 浏览器依赖',
    heroStageStatus: '通过 · 0 错误 · 0 交叉',
    heroStageCaption: '云原生与 AI 架构 · 自动适配明暗双主题纯 SVG',
    heroStageEdit: '在 WASM 演练场实时编辑此图 →',
    galleryEyebrow: '9 大核心工程图种',
    galleryTitle: '一份声明式 IR，通吃全部高频工程图表。',
    gallerySub:
      '点击下方标签预览全部 9 套纯 Rust 布局引擎的实出矢量图（零 <foreignObject>），并支持一键直达零后端 WASM 演练场交互编辑。',
    openInPlayground: '在 WASM 演练场中打开 →',
    compareEyebrow: '对比 Mermaid',
    compareTitle: '一条命令导入存量 Mermaid，彻底告别文字裁切与连线穿模。',
    compareSub:
      '无缝迁移全 8 类主流 Mermaid 语法（`specdraw import --enhance --strict`），即刻获得 8 项确定性几何质检闭环与语义/微调物理分离能力。',
    compareFlowTitle: '复杂嵌套子图 + 重试环路（Mermaid 导入）',
    compareFlowDesc:
      '由 fixtures/mermaid/order-flow.mmd 一键无损转换：零节点碰撞、圆角正交避障布线与无遮挡胶囊标签。',
    compareSeqTitle: 'OAuth2 PKCE 授权时序图（深色主题导入）',
    compareSeqDesc:
      '由 fixtures/mermaid/oauth-sequence.mmd 一键升级为 Editorial Dark 主题，嵌套 alt/loop 片段与 WCAG-AA 对比度全绿。',
    thDimension: '工程维度',
    thMermaid: '传统 Mermaid（mmdc / 浏览器）',
    thSpecdraw: 'SpecDraw（纯 Rust 引擎）',
    rowText: '排版与跨端一致',
    rowTextM: '依赖 <foreignObject> 与宿主机字体，中文换行与无头 PDF/PNG 极易截断偏移。',
    rowTextS: '零 <foreignObject>；内置 5 款 SIL OFL 字体 + cosmic-text 实测跨端误差 <= 1.06px。',
    rowRouting: '正交布线与标签',
    rowRoutingM: '复杂环路与高密度图中曲线常穿过节点或压住文字标签。',
    rowRoutingS: '自研 8px 网格 A* 正交总线路由 + 圆角折线 + 跨线桥 + 避障胶囊标签。',
    rowAi: 'AI 自愈质检闭环',
    rowAiM: '仅报语法错误，对文字溢出、节点重叠与画布长宽比失衡完全失明。',
    rowAiS: 'IR 校验器 2.0 + 8 项几何门禁精确回报行列与 target_id，AI 1–2 轮收敛至 0 错。',
    rowCollab: '人机协作微调',
    rowCollabM: '手调排版改代码即丢失，或脱离纯文本沦为二进制黑盒文件。',
    rowCollabS: '语义层 `diagram` 与微调层 `overrides` 物理分离，桌面端精修不与 AI 重写冲突。',
    rowRuntime: '运行体积与导出',
    rowRuntimeM: '依赖 Node.js + Puppeteer + 数百 MB Headless Chromium。',
    rowRuntimeS: '单文件约 15 MB 纯 Rust 二进制，一键导出 SVG / 2× PNG / 矢量 PDF / 可编辑 PPTX。',
    aiEyebrow: 'AI-Native & Git-Native',
    aiTitle: '把可信架构图直接接入你的 AI Agent 与 Pull Request 评审流。',
    aiSub:
      '内置零依赖 stdio MCP Server、Git 区间视觉架构 Diff、VS Code / Cursor 零后端扩展与 Markdown CI 守护。',
    cardMcpTag: '8 工具 Stdio MCP + Skill',
    cardMcpTitle: 'AI Agent 闭环自愈出图',
    cardMcpDesc:
      '在 Claude Code、Cursor、Antigravity 或 Codex 中注册 `specdraw mcp`，Agent 编写 IR 后经 8 项几何质检与可选 Base64 PNG 多模态自检，稳定收敛至零重叠。',
    cardDiffTag: 'Git 原生架构变更 Diff',
    cardDiffTitle: 'PR 视觉对比与破坏性告警',
    cardDiffDesc:
      '执行 `specdraw diff --git main...HEAD` 或接入 `.github/actions/pr-diff`，自动读取 IR / K8s / Protobuf / GraphQL / SQL / Prisma / Compose / Cargo / OpenAPI 渲染三色变更图并拦截破坏性变更。',
    cardMdTag: 'Markdown 文档零漂移',
    cardMdTitle: '文档内联围栏增量渲染',
    cardMdDesc:
      '在 README 或 DioxusPress 文档直接编写 ```specdraw 代码块，`specdraw md --write` 按哈希增量生成明暗双 SVG，`--check` 守卫 CI 零过期。',
    installEyebrow: '全球与中国大陆高速镜像',
    installTitle: '一键安装 CLI、原生桌面 Studio 与编辑器扩展。',
    installSub:
      '默认通过 Cloudflare R2（dl.specdraw.dev）中国区高速分发，异常自动回退 GitHub Releases 并强校验 SHA-256；macOS 安装包经 Apple Developer ID 签名公证。',
    copyBtn: '复制',
    copiedToast: '已复制到剪贴板',
    copyFailedToast: '复制失败，请手动选中复制',
    installMirrorNote:
      '如需直连 GitHub Releases，可设置环境变量 SPECDRAW_MIRROR=github，或在 GitHub Releases 查看全部不可变归档与 SHA256SUMS.txt。',
    footerNote: 'MIT 开源协议 · 内置 SIL OFL 1.1 字体 · 零遥测 · 零后端依赖',
    footerTerms: '服务条款与退款',
    footerPrivacy: '隐私政策',
    backHome: '← 返回 SpecDraw 首页',
    langBtn: 'EN',
  },
};

function detectLocale() {
  let saved = null;
  try { saved = localStorage.getItem(LOCALE_KEY); } catch {}
  if (saved === 'en' || saved === 'zh') return saved;
  const nav = String(navigator.language || '').toLowerCase();
  return nav.startsWith('zh') ? 'zh' : 'en';
}

let locale = detectLocale();
const langBtn = document.getElementById('lang-btn');
const themeBtn = document.getElementById('theme-btn');
const toastEl = document.getElementById('live-toast');
const schemeMeta = document.querySelector('meta[name="color-scheme"]');
const systemDarkMql = window.matchMedia('(prefers-color-scheme: dark)');

function tr(key) {
  const dict = MESSAGES[locale] || MESSAGES.en;
  return dict[key] || MESSAGES.en[key] || key;
}

function applyLocale() {
  document.documentElement.lang = locale === 'zh' ? 'zh-CN' : 'en';
  for (const el of document.querySelectorAll('[data-i18n]')) {
    el.textContent = tr(el.dataset.i18n);
  }
  for (const block of document.querySelectorAll('[data-lang]')) {
    block.hidden = block.dataset.lang !== locale;
  }
  if (langBtn) {
    langBtn.textContent = tr('langBtn');
  }
}

if (langBtn) {
  langBtn.addEventListener('click', () => {
    locale = locale === 'zh' ? 'en' : 'zh';
    try { localStorage.setItem(LOCALE_KEY, locale); } catch {}
    applyLocale();
  });
}

// Two-state color-scheme toggle (Modern Web Guidance `dark-mode-toggle`)
function getStoredScheme() {
  try {
    const v = localStorage.getItem(COLOR_SCHEME_KEY);
    return v === 'light' || v === 'dark' ? v : null;
  } catch {
    return null;
  }
}

function applySchemeMeta(stored) {
  if (schemeMeta) {
    schemeMeta.content = stored === 'light' || stored === 'dark' ? stored : 'light dark';
  }
}

if (themeBtn) {
  themeBtn.addEventListener('click', () => {
    const stored = getStoredScheme();
    const systemScheme = systemDarkMql.matches ? 'dark' : 'light';
    const rendered = stored || systemScheme;
    const target = rendered === 'dark' ? 'light' : 'dark';
    if (target === systemScheme) {
      try { localStorage.removeItem(COLOR_SCHEME_KEY); } catch {}
      applySchemeMeta(null);
    } else {
      try { localStorage.setItem(COLOR_SCHEME_KEY, target); } catch {}
      applySchemeMeta(target);
    }
  });
}

window.addEventListener('storage', (e) => {
  if (e.key === COLOR_SCHEME_KEY) {
    applySchemeMeta(e.newValue === 'light' || e.newValue === 'dark' ? e.newValue : null);
  }
  if (e.key === LOCALE_KEY && (e.newValue === 'en' || e.newValue === 'zh')) {
    locale = e.newValue;
    applyLocale();
  }
});

// Accessible tablist controller with roving tabindex, arrow keys, and `beforematch` reveal
function wireTablist(tablistEl) {
  const tabs = Array.from(tablistEl.querySelectorAll('[role="tab"]'));
  const scope = tablistEl.closest('[data-tabs-root]') || document;
  const panels = tabs.map((tab) => scope.querySelector(`[role="tabpanel"][aria-labelledby="${tab.id}"]`));

  function activate(index, { focus = false } = {}) {
    const nextIdx = (index + tabs.length) % tabs.length;
    tabs.forEach((tab, idx) => {
      const selected = idx === nextIdx;
      tab.setAttribute('aria-selected', String(selected));
      tab.tabIndex = selected ? 0 : -1;
      const panel = panels[idx];
      if (panel) {
        if (selected) {
          panel.removeAttribute('hidden');
        } else {
          panel.hidden = 'until-found';
        }
      }
    });
    const activeTab = tabs[nextIdx];
    activeTab.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    if (focus) activeTab.focus();
  }

  tabs.forEach((tab, idx) => {
    tab.addEventListener('click', () => activate(idx));
    const panel = panels[idx];
    if (panel) {
      panel.addEventListener('beforematch', () => activate(idx));
    }
  });

  tablistEl.addEventListener('keydown', (e) => {
    const current = tabs.findIndex((t) => t.getAttribute('aria-selected') === 'true');
    if (e.key === 'ArrowRight') {
      e.preventDefault();
      activate(current + 1, { focus: true });
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      activate(current - 1, { focus: true });
    } else if (e.key === 'Home') {
      e.preventDefault();
      activate(0, { focus: true });
    } else if (e.key === 'End') {
      e.preventDefault();
      activate(tabs.length - 1, { focus: true });
    }
  });
}

for (const list of document.querySelectorAll('[role="tablist"]')) {
  wireTablist(list);
}

// Copy-to-clipboard with polite status announcement
let toastTimer = null;
function showToast(msg) {
  if (!toastEl) return;
  clearTimeout(toastTimer);
  toastEl.textContent = msg;
  toastEl.setAttribute('data-visible', '');
  toastTimer = setTimeout(() => {
    toastEl.removeAttribute('data-visible');
  }, 2000);
}

for (const btn of document.querySelectorAll('[data-copy-text]')) {
  btn.addEventListener('click', async () => {
    const text = btn.getAttribute('data-copy-text') || '';
    try {
      await navigator.clipboard.writeText(text);
      showToast(tr('copiedToast'));
    } catch {
      showToast(tr('copyFailedToast'));
    }
  });
}

applyLocale();
