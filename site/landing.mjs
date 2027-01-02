// SpecDraw Landing Page controller:
// - EN / zh-CN localization (shared localStorage key with /playground/)
// - Two-state color-scheme toggle (Modern Web Guidance `dark-mode-toggle`)
// - Accessible tablists with arrow-key navigation & `beforematch` reveal (Modern Web Guidance `tabs`)
// - Copy-to-clipboard buttons with polite live-region announcements

const COLOR_SCHEME_KEY = 'specdraw-color-scheme';
const LOCALE_KEY = 'specdraw-playground-locale';

// Creem Merchant of Record live checkout URLs (Store #1 Live Mode).
const CHECKOUT_URLS = {
  supporter: 'https://www.creem.io/product/prod_1ZqrVURbI8RvQDIqaiaViK',
  pro: 'https://www.creem.io/product/prod_2D2Zg56R4wQlVVo9PptYbc',
};

const PACK_DETAILS = {
  supporter: {
    en: {
      price: '$9 USD · One-Time Purchase',
      title: 'SpecDraw Supporter Pack',
      summary:
        'Instant self-serve ZIP download containing 9 verified starter templates, 4 custom WCAG-AA theme token overlays, editable PPTX slides, and the offline IR v1.0 handbook.',
      files: [
        'templates/ — 9 strict-validated starter templates covering all 9 kinds (.specdraw.yaml & .json)',
        'themes/ — 4 WCAG-AA custom token overlays (Nord Slate, Rose Paper, Emerald Ops, Midnight Amber)',
        'exports/pptx/ — Editable DrawingML 16:9 starter slides + Light/Dark reference SVGs',
        'handbook/ — Offline IR v1.0 Quick Reference & AI Agent MCP Playbook + LICENSE-COMMERCIAL.txt',
      ],
      note: 'Checkout & global VAT/sales tax are processed by Creem (Merchant of Record). Backed by our 14-day full refund guarantee. Email support@specdraw.dev anytime for invoice or order assistance.',
      actionLabel: 'Request Checkout Link via support@specdraw.dev',
      mailto: 'mailto:support@specdraw.dev?subject=SpecDraw%20Supporter%20Pack%20(%249)',
    },
    zh: {
      price: '$9 美元 · 一次性买断',
      title: 'SpecDraw 支持者数字包（Supporter Pack）',
      summary:
        '100% 自服务即时下载 ZIP 归档，内含 9 大图种严格校验模板、4 套 WCAG-AA 自定义主题色板、可编辑 PPTX 起步母版与离线 IR v1.0 手册。',
      files: [
        'templates/ — 覆盖全部 9 类工程图种的 0 错误严格校验模板（.specdraw.yaml + .json）',
        'themes/ — 4 套 WCAG-AA 自定义 Token 配色包（Nord Slate / Rose Paper / Emerald Ops / Midnight Amber）',
        'exports/pptx/ — 原生可编辑 DrawingML 16:9 起步幻灯片 + 明暗双主题参考 SVG',
        'handbook/ — 离线 IR v1.0 速查手册、AI Agent MCP 实践指南与商业授权许可文件',
      ],
      note: '在线结账与全球税费由记录商家 Creem 统一处理，支持 14 天无理由全额退款。如有发票或订单需求，欢迎随时联系 support@specdraw.dev。',
      actionLabel: '邮件联系 support@specdraw.dev 获取购买链接',
      mailto: 'mailto:support@specdraw.dev?subject=SpecDraw%20Supporter%20Pack%20(%249)',
    },
  },
  pro: {
    en: {
      price: '$19 USD · One-Time Purchase',
      title: 'SpecDraw Pro Template & Theme Pack',
      summary:
        'Full production diagram library with 38+ strict-validated templates across all 9 kinds, 8 brand theme kits, editable PowerPoint/Keynote decks, vector PDFs, and Git/Markdown CI automation kits.',
      files: [
        'templates/production/ — 38+ strict-validated engineering diagrams (Cloud-AI, K8s Mesh, Banking C4, Multi-Tenant ER, OAuth2/Saga, Star Schemas & Multi-Quarter Roadmaps)',
        'themes/ — 8 WCAG-AA brand theme token kits + drop-in specdraw.toml project configs',
        'exports/pptx/ & exports/pdf/ — Native editable DrawingML .pptx decks + print-ready vector PDFs + dual-theme SVGs',
        'automation/ — Zero-drift Markdown CI, Git PR Architecture Diff workflow recipes & Mermaid migration bundle',
      ],
      note: 'Includes lifetime v1.x template pack updates and perpetual personal & commercial use license. Backed by our 14-day full refund guarantee via Creem (Merchant of Record).',
      actionLabel: 'Request Checkout Link via support@specdraw.dev',
      mailto: 'mailto:support@specdraw.dev?subject=SpecDraw%20Pro%20Template%20%26%20Theme%20Pack%20(%2419)',
    },
    zh: {
      price: '$19 美元 · 一次性买断',
      title: 'SpecDraw 专业模板与主题全集（Pro Pack）',
      summary:
        '包含全部 38+ 份严格 0 错校验生产级工程模板、8 套品牌主题配置包、可编辑 PPTX 演示母版、印刷级矢量 PDF 与文档/PR 自动化套件。',
      files: [
        'templates/production/ — 38+ 份 9 大图种生产级模板（云原生 AI、K8s 服务网格、银行级 C4、多租户 SaaS ER、OAuth2/Saga 分布式事务与多季度路线图）',
        'themes/ — 8 套 WCAG-AA 品牌主题 Token 配置包与开箱即用 specdraw.toml 项目配置',
        'exports/pptx/ 与 exports/pdf/ — 原生可编辑 DrawingML .pptx 幻灯片集 + 印刷级矢量 PDF + 明暗双主题 SVG',
        'automation/ — Markdown 文档零漂移 CI、Git PR 视觉架构 Diff 工作流模板与 Mermaid 迁移套件',
      ],
      note: '包含 v1.x 模板包终身免费更新与永久个人/商业使用许可，由记录商家 Creem 处理支付并享 14 天无理由全额退款保障。',
      actionLabel: '邮件联系 support@specdraw.dev 获取购买链接',
      mailto: 'mailto:support@specdraw.dev?subject=SpecDraw%20Pro%20Template%20%26%20Theme%20Pack%20(%2419)',
    },
  },
};

const MESSAGES = {
  en: {
    navGallery: 'Gallery',
    navTemplates: 'Templates',
    navCompare: 'Why SpecDraw',
    navAi: 'AI & Git Diff',
    navInstall: 'Install',
    navPricing: 'Pricing',
    navEnterprise: 'Enterprise & Integrations',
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
    cardMcpTag: '9-Tool Stdio MCP + Skill',
    cardMcpTitle: 'Self-Healing AI Agent Loop',
    cardMcpDesc:
      'Register `specdraw mcp` in Claude Code, Cursor, Antigravity, or Codex. Agents generate IR, run 8-gate lint + optional Base64 PNG visual self-check, and converge to 0 overlaps.',
    cardDiffTag: 'Git-Native Architecture Diff',
    cardDiffTitle: 'Visual PR Reviews & Breaking Alerts',
    cardDiffDesc:
      'Run `specdraw diff --git main...HEAD` or `.github/actions/pr-diff` across .specdraw.yaml, Terraform, GitHub Actions, K8s, Protobuf, GraphQL, SQL, Prisma, Compose, Cargo & OpenAPI to render 3-tone diff SVGs, enforce `check-rules`, and catch breaking changes.',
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
    pricingEyebrow: 'Optional Digital Packs · Core Always MIT',
    pricingTitle: 'Free Open-Source Engine. Optional Production Template Packs.',
    pricingSub:
      'SpecDraw CLI, Desktop Studio, MCP Server, VS Code Extension, and WASM Playground remain 100% free under the MIT License. Optional one-time digital packs give teams production-ready templates, custom WCAG-AA theme kits, and editable PPTX decks — instant self-serve download, no login required, backed by a 14-day refund policy.',
    priceFreeTag: 'MIT Open Source',
    priceFreeTitle: 'Open-Source Core',
    priceFreeDesc: 'Complete Pure-Rust diagram engine, CLI, MCP server, Desktop Studio, and browser Playground.',
    priceFreeTerm: 'USD · Forever free',
    priceFreeF1: 'All 9 diagram kinds, 33 built-in SVG icons & 5 WCAG-AA themes',
    priceFreeF2: 'Single-binary CLI, 9-tool stdio MCP server & AI Agent Skill',
    priceFreeF3: 'Native Desktop Studio (macOS / Linux / Windows) & VS Code extension',
    priceFreeF4: 'SVG, 2× PNG, vector PDF, editable DrawingML PPTX & Git PR diff',
    priceFreeCta: 'Install Free Core',
    priceSupporterTag: 'One-Time Digital Download',
    priceSupporterTitle: 'Supporter Pack',
    priceSupporterDesc:
      'Curated starter templates, custom theme tokens, and offline handbook while supporting independent development.',
    priceOneTimeTerm: 'USD · One-time purchase',
    priceSupporterF1: '9 verified production starter templates covering all 9 diagram kinds (.yaml + .json)',
    priceSupporterF2: '4 custom WCAG-AA theme token presets (Nord Slate, Rose Paper, Emerald Ops, Midnight Amber)',
    priceSupporterF3: 'Pre-rendered Light & Dark SVG reference set + editable DrawingML .pptx starter slides',
    priceSupporterF4: 'Offline IR v1.0 & AI Agent MCP workflow handbook · Perpetual commercial license',
    priceSupporterCta: 'Get Supporter Pack — $9',
    priceProTag: 'Best Value · One-Time',
    priceProTitle: 'Pro Template & Theme Pack',
    priceProDesc:
      'Complete production blueprint library, 8 brand theme kits, editable PPTX slide decks, and CI workflow recipes.',
    priceProF1:
      'Everything in Supporter Pack, plus 38+ strict-validated production templates across all 9 kinds (Cloud-AI, K8s Mesh, Enterprise C4, SaaS ER, OAuth2/Saga, Roadmaps)',
    priceProF2: '8 WCAG-AA curated brand theme token kits + ready-to-drop specdraw.toml configs',
    priceProF3: 'Editable DrawingML .pptx deck bundle (PowerPoint / Keynote / WPS) + vector .pdf & dual-theme .svg set',
    priceProF4: 'Zero-drift Markdown CI, Git PR Diff recipes, Mermaid migration kit & lifetime v1.x pack updates',
    priceProCta: 'Get Pro Pack — $19',
    pricingTrustLead:
      'Payments, receipts & global VAT/sales tax are processed by Creem (Merchant of Record). 100% self-serve instant ZIP download with a 14-day full refund guarantee.',
    pricingTrustRefund: 'Read 14-Day Refund Policy',
    faq1Q: 'Is SpecDraw itself still 100% free and MIT open source?',
    faq1A:
      'Yes. The entire Pure-Rust engine, CLI, stdio MCP server, Desktop Studio, VS Code / Cursor extension, and WASM Playground remain MIT open source forever. Paid packs are strictly optional digital assets (curated templates, theme kits, and editable slide bundles).',
    faq2Q: 'How are the digital packs delivered after checkout?',
    faq2A:
      'Delivery is 100% automated and self-serve. Immediately after payment confirmation via Creem, you receive a direct ZIP archive download link and order receipt by email — no account registration or manual onboarding required.',
    faq3Q: 'What is your refund policy?',
    faq3A:
      'Every paid pack includes a 14-day no-hassle refund guarantee. If a pack does not fit your workflow, email support@specdraw.dev with your order ID within 14 calendar days for a full 100% refund.',
    faq4Q: 'Can I use the templates in client decks or commercial documentation?',
    faq4A:
      'Yes. One-time purchase grants a perpetual personal and commercial license to adapt the templates, themes, and exported SVG/PNG/PDF/PPTX files in unlimited projects and presentations (reselling the raw pack archive itself is not permitted).',
    dialogIncludedLabel: 'Included in the instant ZIP archive:',
    dialogCloseBtn: 'Close',
    entEyebrow: 'Zero-Tracking Intake · Core Always MIT',
    entTitle: 'Enterprise & Host Integrations — Built Only on Real Signal.',
    entSub:
      'SpecDraw ships zero telemetry and no external tracking forms. Tell us which host integration or custom asset pack your team needs via public GitHub requests or direct email — we evaluate milestones transparently against real engineering demand before building hosted services.',
    entC1Tag: 'Zero-Backend WASM',
    entC1Title: 'Confluence Cloud Forge Macro',
    entC1Desc:
      'In-page SpecDraw diagram macro powered by specdraw_core.wasm — render Mermaid, K8s, SQL, OpenAPI & Terraform diagrams with dark/light switching and editable .pptx export while diagram data never leaves your Atlassian tenant.',
    entC1Sr: ' about Confluence Cloud Forge Macro',
    entC2Tag: 'Editable DrawingML .pptx',
    entC2Title: 'SpecDraw Slides (Branded Decks)',
    entC2Desc:
      'Compile AI-authored IR, Terraform, K8s, or SQL directly into corporate-branded multi-slide progressive .pptx decks with custom fonts, brand color palettes, and native editable PowerPoint / Keynote shapes.',
    entC2Sr: ' about SpecDraw Slides Branded Decks',
    entC3Tag: 'Git-Native Review',
    entC3Title: 'SpecDraw Cloud (GitHub App)',
    entC3Desc:
      'Zero-config GitHub App option for organizations that want automatic PR visual architecture diffs, breaking-change alerts, and specdraw.toml compliance rule gates across repositories without maintaining workflow YAML.',
    entC3Sr: ' about SpecDraw Cloud GitHub App',
    entC4Tag: 'Offline Static Assets',
    entC4Title: 'Custom Brand Themes & Private Icon Kits',
    entC4Desc:
      'WCAG-AA audited corporate theme overlays, sanitized 24×24 private SVG icon directories (`--icon-dir`), repository specdraw.toml rule baselines, and CodeCard / DataOmni / DioxusPress pipeline onboarding.',
    entC4Sr: ' about Custom Brand Themes and Private Icon Kits',
    entEmailBtn: 'Email Inquiry',
    entGithubBtn: 'Request on GitHub',
    entPledge: 'Zero third-party trackers, zero marketing pixels, and zero mandatory logins. Public threshold ledger:',
    entLedgerLink: 'Read Signal Thresholds',
    entEcosystemLink: 'Ecosystem Workflows (CodeCard · DataOmni · DioxusPress)',
    entDiscussLink: 'Join Discussions',
    footerNote: 'MIT License · Bundled SIL OFL 1.1 Fonts · Zero Telemetry · Zero Backend',
    footerTerms: 'Terms & Refunds',
    footerPrivacy: 'Privacy',
    backHome: '← Back to SpecDraw Home',
    tplEyebrow: 'Free MIT Engineering Diagram Templates',
    tplHeroTitle: '24 Production Engineering Diagram Templates — Ready for WASM Playground & Git.',
    tplHeroLead:
      'Every template below is strict-validated with 0 errors and 0 <foreignObject>, pre-rendered in Light and Dark pure SVG, and opens directly inside the zero-backend WASM Playground with one click.',
    tplFilterAll: 'All (24)',
    tplSearchLabel: 'Search templates',
    tplSearchPlaceholder: 'Search K8s, RAG, OAuth2, ER, Saga, Gantt...',
    tplDetailsBtn: 'Inspect & Copy YAML',
    tplOpenPlayground: 'Open in Playground →',
    tplCopyYaml: 'Copy .specdraw.yaml',
    tplDownloadYaml: 'Download .yaml',
    tplDownloadSvg: 'Download SVG',
    tplBackAll: '← All 24 Templates',
    tplRelatedTitle: 'Related Engineering Templates',
    tplProTitle: 'Need 38+ Production Blueprints, 8 Brand Theme Kits & Editable .pptx Decks?',
    tplProDesc:
      'All core SpecDraw tools and these 24 starter templates are MIT free forever. Upgrade optionally to the one-time $19 Pro Template & Theme Pack for instant ZIP delivery.',
    tplProCta: 'View Pro Pack ($19) →',
    tplSourceLabel: 'Canonical Declarative Source (.specdraw.yaml)',
    langBtn: '中文',
  },
  zh: {
    navGallery: '9 大图种',
    navTemplates: '模板库',
    navCompare: '对比 Mermaid',
    navAi: 'AI 与 Git Diff',
    navInstall: '安装下载',
    navPricing: '定价与模板包',
    navEnterprise: '企业集成与定制',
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
    cardMcpTag: '9 工具 Stdio MCP + Skill',
    cardMcpTitle: 'AI Agent 闭环自愈出图',
    cardMcpDesc:
      '在 Claude Code、Cursor、Antigravity 或 Codex 中注册 `specdraw mcp`，Agent 编写 IR 后经 8 项几何质检与可选 Base64 PNG 多模态自检，稳定收敛至零重叠。',
    cardDiffTag: 'Git 原生架构变更 Diff',
    cardDiffTitle: 'PR 视觉对比与破坏性告警',
    cardDiffDesc:
      '执行 `specdraw diff --git main...HEAD` 或接入 `.github/actions/pr-diff`，自动读取 IR / Terraform / GitHub Actions / K8s / Protobuf / GraphQL / SQL / Prisma / Compose / Cargo / OpenAPI 渲染三色变更图、校验 `check-rules` 合规并拦截破坏性变更。',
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
    pricingEyebrow: '可选数字增强包 · 核心引擎永久 MIT 开源',
    pricingTitle: '开源引擎永久免费，按需选购生产级工程模板包。',
    pricingSub:
      'SpecDraw CLI、桌面端 Studio、MCP 服务、VS Code 扩展与 WASM 演练场永久基于 MIT 协议免费使用。可选一次性买断数字包提供开箱即用的生产模板、自定义 WCAG-AA 主题与可编辑 PPTX 幻灯片——免登录明码标价、即时自服务下载，享 14 天全额退款保障。',
    priceFreeTag: 'MIT 开源核心',
    priceFreeTitle: '开源核心版',
    priceFreeDesc: '完整纯 Rust 制图引擎、单文件 CLI、stdio MCP 服务、桌面 Studio 与浏览器演练场。',
    priceFreeTerm: '美元 · 永久免费',
    priceFreeF1: '全部 9 大工程图种、33 枚内置矢量图标与 5 套 WCAG-AA 主题',
    priceFreeF2: '单文件 CLI、9 工具 stdio MCP 服务与 AI Agent Skill',
    priceFreeF3: '原生桌面端 Studio（macOS / Linux / Windows）与 VS Code 扩展',
    priceFreeF4: '支持导出 SVG、2× PNG、矢量 PDF、原生可编辑 PPTX 与 Git PR 视觉 Diff',
    priceFreeCta: '免费安装核心版',
    priceSupporterTag: '一次性买断 · 即时下载',
    priceSupporterTitle: '支持者数字包（Supporter Pack）',
    priceSupporterDesc: '精选全图种起步模板、自定义主题色板与离线速查手册，助力独立开源持续演进。',
    priceOneTimeTerm: '美元 · 一次性买断',
    priceSupporterF1: '9 份严格 0 错校验生产级起步模板，完整覆盖全部 9 大图种（.yaml + .json）',
    priceSupporterF2: '4 套 WCAG-AA 自定义 Token 配色包（Nord Slate / Rose Paper / Emerald Ops / Midnight Amber）',
    priceSupporterF3: '预渲染明暗双主题参考 SVG + 原生可编辑 DrawingML .pptx 起步幻灯片',
    priceSupporterF4: '离线 IR v1.0 与 AI Agent MCP 实践指南 · 永久个人与商业使用许可',
    priceSupporterCta: '获取支持者包 — $9',
    priceProTag: '超值推荐 · 一次性买断',
    priceProTitle: '专业模板与主题全集（Pro Pack）',
    priceProDesc: '完整生产级架构蓝图库、8 套品牌主题配置包、可编辑 PPTX 演示集与文档 CI 自动化套件。',
    priceProF1:
      '包含支持者包全部内容，外加 38+ 份全 9 图种严格校验生产模板（云原生 AI、K8s 网格、银行 C4、多租户 SaaS ER、OAuth2/Saga、多季度路线图）',
    priceProF2: '8 套 WCAG-AA 品牌主题 Token 配置包与开箱即用 specdraw.toml 项目配置',
    priceProF3: '原生可编辑 DrawingML .pptx 幻灯片集（兼容 PowerPoint / Keynote / WPS）+ 矢量 PDF 与双主题 SVG',
    priceProF4: 'Markdown 文档零漂移 CI、Git PR Diff 工作流模板、Mermaid 迁移套件与 v1.x 终身更新',
    priceProCta: '获取专业模板全集 — $19',
    pricingTrustLead:
      '在线收款、账单收据与全球税费由记录商家 Creem（Merchant of Record）统一处理，100% 自服务即时 ZIP 下载，享 14 天无理由全额退款保障。',
    pricingTrustRefund: '查看 14 天退款政策',
    faq1Q: 'SpecDraw 核心软件是否永久保持 MIT 开源免费？',
    faq1A:
      '是的。整个纯 Rust 引擎、CLI、stdio MCP 服务、桌面 Studio、VS Code / Cursor 扩展与 WASM 演练场均永久遵循 MIT 开源协议免费使用。付费包仅限可选数字模板、主题色板与幻灯片资产。',
    faq2Q: '购买后如何获取数字产品包？',
    faq2A:
      '100% 自动化即时交付。通过 Creem 完成付款后，确认页与收据邮件会立即提供 ZIP 归档下载链接，无需注册账号或人工介入。',
    faq3Q: '退款政策是什么？',
    faq3A:
      '所有付费数字包均提供 14 天无理由全额退款保障。如不符合您的工作流，在购买后 14 个自然日内发送订单号至 support@specdraw.dev 即可获得 100% 退款。',
    faq4Q: '模板与主题能否用于商业客户方案或企业文档？',
    faq4A:
      '可以。一次性买断即授予永久个人与商业使用许可，可用于不限数量的项目文档、论文与商业演示（仅禁止将原始模板压缩包二次打包转售）。',
    dialogIncludedLabel: '即时下载 ZIP 归档内含以下数字交付物：',
    dialogCloseBtn: '关闭',
    entEyebrow: '零追踪意向入口 · 核心引擎永久 MIT 开源',
    entTitle: '企业集成与宿主插件 — 仅按真实信号启动立项。',
    entSub:
      'SpecDraw 坚持零遥测与零第三方追踪表单。欢迎通过公开 GitHub 集成意向单或直接邮件告知您的团队需求，我们每周按公开可执行信号门槛透明评估，在真实需求达标前不提前引入托管后端或登录墙。',
    entC1Tag: '零后端 WASM 宏',
    entC1Title: 'Confluence Cloud Forge 架构图宏',
    entC1Desc:
      '直接复用 specdraw_core.wasm 在 Confluence 页面内零服务端渲染 Mermaid / K8s / SQL / OpenAPI / Terraform 图表，支持明暗主题切换与可编辑 .pptx 导出，图表数据永不出租户。',
    entC1Sr: '（Confluence Cloud Forge 架构图宏）',
    entC2Tag: '可编辑 DrawingML .pptx',
    entC2Title: 'SpecDraw Slides（企业品牌幻灯片）',
    entC2Desc:
      '将 AI 生成 IR、Terraform、K8s 或 SQL 一键编译为企业品牌化的多页渐进高亮 .pptx 演示集，支持专属字体、品牌色板与 PowerPoint / Keynote 原生可编辑矢量图形。',
    entC2Sr: '（SpecDraw Slides 企业品牌幻灯片）',
    entC3Tag: 'Git 原生评审',
    entC3Title: 'SpecDraw Cloud（免配 GitHub App）',
    entC3Desc:
      '面向希望免维护 Workflow YAML 的工程组织，提供零配置托管 GitHub App，在跨仓库 PR 中自动评论三色架构变更图、破坏性告警与 specdraw.toml 规则门禁结果。',
    entC3Sr: '（SpecDraw Cloud 免配 GitHub App）',
    entC4Tag: '离线静态资产包',
    entC4Title: '定制品牌主题与私有 SVG 图标库',
    entC4Desc:
      '提供经 WCAG-AA 校验的企业主题 Token、安全清洗的 24×24 私有 SVG 图标目录（`--icon-dir`）、仓库级 specdraw.toml 架构规则基线及 CodeCard / DataOmni / DioxusPress 联动落地支持。',
    entC4Sr: '（定制品牌主题与私有 SVG 图标库）',
    entEmailBtn: '邮件咨询',
    entGithubBtn: 'GitHub 提报意向',
    entPledge: '零第三方追踪脚本、零营销像素、零强制登录。公开可执行启动门槛台账：',
    entLedgerLink: '查看信号门槛台账',
    entEcosystemLink: '跨产品联动指南（CodeCard · DataOmni · DioxusPress）',
    entDiscussLink: '参与 Discussions 讨论',
    footerNote: 'MIT 开源协议 · 内置 SIL OFL 1.1 字体 · 零遥测 · 零后端依赖',
    footerTerms: '服务条款与退款',
    footerPrivacy: '隐私政策',
    backHome: '← 返回 SpecDraw 首页',
    tplEyebrow: '免费 MIT 工程架构模板库',
    tplHeroTitle: '24 份生产级工程图模板 — 一键直达 WASM 演练场与 Git 工作流。',
    tplHeroLead:
      '以下全部 24 份模板均通过严格 0 错几何校验（零 <foreignObject>），内置预渲染明暗双主题纯 SVG，支持一键复制 .specdraw.yaml 或直接打开零后端 WASM 演练场在线修改。',
    tplFilterAll: '全部 (24)',
    tplSearchLabel: '搜索模板',
    tplSearchPlaceholder: '搜索 K8s、RAG、OAuth2、ER、Saga、甘特图...',
    tplDetailsBtn: '查看源码与详情',
    tplOpenPlayground: '在演练场打开 →',
    tplCopyYaml: '复制 .specdraw.yaml',
    tplDownloadYaml: '下载 .yaml',
    tplDownloadSvg: '下载 SVG',
    tplBackAll: '← 返回全部 24 份模板',
    tplRelatedTitle: '相关工程图模板',
    tplProTitle: '需要 38+ 份生产级架构蓝图、8 套品牌主题包与可编辑 .pptx 演示集？',
    tplProDesc:
      'SpecDraw 核心工具与这 24 份模板永久 MIT 免费。如需更多行业生产级模板、品牌色板与可编辑幻灯片，可选购一次性买断 $19 专业模板全集。',
    tplProCta: '查看专业模板全集 ($19) →',
    tplSourceLabel: '声明式源码（.specdraw.yaml）',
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
  for (const el of document.querySelectorAll('[data-i18n-placeholder]')) {
    el.setAttribute('placeholder', tr(el.dataset.i18nPlaceholder));
  }
  for (const block of document.querySelectorAll('[data-lang]')) {
    block.hidden = block.dataset.lang !== locale;
  }
  if (typeof updateTemplateFilterStatus === 'function') {
    updateTemplateFilterStatus();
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

for (const btn of document.querySelectorAll('[data-copy-target]')) {
  btn.addEventListener('click', async () => {
    const targetId = btn.getAttribute('data-copy-target') || '';
    const targetEl = targetId ? document.getElementById(targetId) : null;
    const text = targetEl ? targetEl.textContent || '' : '';
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      showToast(tr('copiedToast'));
    } catch {
      showToast(tr('copyFailedToast'));
    }
  });
}

// Templates gallery client-side filter + keyword search (`/templates/`)
let activeTemplateKind = 'all';
const tplCards = Array.from(document.querySelectorAll('[data-tpl-card]'));
const tplFilterBtns = Array.from(document.querySelectorAll('[data-tpl-filter]'));
const tplSearchInput = document.getElementById('tpl-search');
const tplCountStatus = document.getElementById('tpl-count-status');

function updateTemplateFilterStatus() {
  if (!tplCountStatus || tplCards.length === 0) return;
  const visible = tplCards.filter((card) => !card.hidden).length;
  tplCountStatus.textContent =
    locale === 'zh'
      ? `正在显示 ${visible} / ${tplCards.length} 份免费 MIT 工程模板`
      : `Showing ${visible} of ${tplCards.length} free MIT engineering templates`;
}

function applyTemplateFilters() {
  if (tplCards.length === 0) return;
  const query = (tplSearchInput ? tplSearchInput.value : '').trim().toLowerCase();
  for (const card of tplCards) {
    const kind = card.getAttribute('data-tpl-kind') || '';
    const hay = card.getAttribute('data-tpl-search') || '';
    const matchesKind = activeTemplateKind === 'all' || kind === activeTemplateKind;
    const matchesQuery = !query || hay.includes(query);
    card.hidden = !(matchesKind && matchesQuery);
  }
  updateTemplateFilterStatus();
}

for (const btn of tplFilterBtns) {
  btn.addEventListener('click', () => {
    activeTemplateKind = btn.getAttribute('data-tpl-filter') || 'all';
    for (const other of tplFilterBtns) {
      other.setAttribute('aria-pressed', String(other === btn));
    }
    applyTemplateFilters();
  });
}

if (tplSearchInput) {
  tplSearchInput.addEventListener('input', applyTemplateFilters);
}

// Digital pack CTA wiring (live Creem Checkout URL when configured; native <dialog> manifest inspector otherwise)
const packDialog = document.getElementById('pack-dialog');
const packDialogPrice = document.getElementById('pack-dialog-price');
const packDialogTitle = document.getElementById('pack-dialog-title');
const packDialogSummary = document.getElementById('pack-dialog-summary');
const packDialogFiles = document.getElementById('pack-dialog-files');
const packDialogNote = document.getElementById('pack-dialog-note');
const packDialogAction = document.getElementById('pack-dialog-action');

function openPackDialog(tier) {
  if (!packDialog || !PACK_DETAILS[tier]) return;
  const info = PACK_DETAILS[tier][locale] || PACK_DETAILS[tier].en;
  if (packDialogPrice) packDialogPrice.textContent = info.price;
  if (packDialogTitle) packDialogTitle.textContent = info.title;
  if (packDialogSummary) packDialogSummary.textContent = info.summary;
  if (packDialogFiles) {
    packDialogFiles.replaceChildren(
      ...info.files.map((item) => {
        const li = document.createElement('li');
        li.textContent = item;
        return li;
      }),
    );
  }
  if (packDialogNote) packDialogNote.textContent = info.note;
  if (packDialogAction) {
    packDialogAction.textContent = info.actionLabel;
    packDialogAction.setAttribute('href', info.mailto);
  }
  if (typeof packDialog.showModal === 'function') {
    packDialog.showModal();
  }
}

for (const link of document.querySelectorAll('[data-pack-cta]')) {
  const tier = link.getAttribute('data-pack-cta') || '';
  const liveUrl = CHECKOUT_URLS[tier];
  if (liveUrl) {
    link.setAttribute('href', liveUrl);
    link.setAttribute('target', '_blank');
    link.setAttribute('rel', 'noopener noreferrer');
  } else {
    link.addEventListener('click', (e) => {
      if (packDialog && typeof packDialog.showModal === 'function') {
        e.preventDefault();
        openPackDialog(tier);
      }
    });
  }
}

applyLocale();
