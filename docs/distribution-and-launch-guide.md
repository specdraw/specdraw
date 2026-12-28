# SpecDraw 发布平台配置与开源首发操作指南 (`distribution-and-launch-guide`)

> 本文档面向仓库维护者，整理所有**需要账号、令牌或人工审批**的外部发布平台配置步骤，与自动化流水线 [.github/workflows/release.yml](../.github/workflows/release.yml)、[.github/workflows/pages.yml](../.github/workflows/pages.yml) 及 [TODOs.md](../TODOs.md) 中的 `S24.1` / `S24.5` 一一对应。
>
> **设计原则**：`SpecDraw` 的 `release.yml` 已在 Stage 23 完整打通 Homebrew Tap、VS Code Marketplace 与 Open VSX 的自动发布代码，并在缺少 Secret 时安全跳过。只要按本文完成一次平台建仓与 Secret 录入，**当前 `v0.13.0` 可立即补推生效，后续每次推送 `v*` 标签将全自动同步所有渠道**。

---

## 0. 人工准备总览表

| 优先级 | 平台 / 项目 | 需配置的 GitHub Secret / 资源 | 预计耗时 | 解锁能力 |
| :---: | :--- | :--- | :---: | :--- |
| **P0** | **Homebrew Tap** | 新建公开仓 `specdraw/homebrew-tap` + Secret `HOMEBREW_TAP_TOKEN` | 5 分钟 | 让 README 第一行 `brew install specdraw/tap/specdraw` 与 `--cask` 真实可用 |
| **P0** | **VS Code Marketplace** | 注册发布者 `specdraw` + Secret `VSCE_PAT` | 10 分钟 | VS Code 官方扩展商店搜到 `specdraw.specdraw` 并随发版自动更新 |
| **P0** | **Open VSX Registry** | 签署协议 + 创建命名空间 `specdraw` + Secret `OVSX_PAT` | 5 分钟 | Cursor / Windsurf / VSCodium / Trae 直接搜索安装 `SpecDraw` |
| **P0** | **GitHub 仓库门面** | 开启 Discussions、添加 Topics、上传 Social Preview OG 图 | 5 分钟 | 完善开源首页展示、SEO 检索与社区反馈入口 |
| **P1** | **MCP & 社区目录提交** | 提交 MCP 目录（Smithery / Glama / PulseMCP / 官方清单）与首发帖 | 20 分钟 | 获取最精准的 AI Agent 与 Rust 工程师首批真实用户与反馈 |
| **可选** | **自定义域名（如 `specdraw.dev`）** | 域名 DNS + GitHub Pages Custom Domain + `CNAME` | 15 分钟 | 品牌短域名（零成本阶段可先继续用 `specdraw.github.io/specdraw/`） |
| **可选** | **crates.io CI 自动发布** | crates.io Trusted Publishing (OIDC) 或 `CARGO_REGISTRY_TOKEN` | 5 分钟 | 目前手动 `cargo publish` 已发 `0.13.0`，按需开启自动发布 |
| **可选（暂缓）** | **macOS Apple 公证** | Apple Developer Program（$99/年）+ 签名证书与 App 专用密码 | 30 分钟 | 消除 `.dmg` 首次打开 Gatekeeper 隔离提示（建议有外部下载量后再投入） |

---

## 1. P0-1：开通 Homebrew Tap（`specdraw/homebrew-tap`）

> 对应流水线 Job：`release.yml` 中的 `update-homebrew-tap`；渲染模板：[packaging/homebrew/specdraw.rb.tmpl](../packaging/homebrew/specdraw.rb.tmpl) 与 [packaging/homebrew/specdraw-studio.rb.tmpl](../packaging/homebrew/specdraw-studio.rb.tmpl)。

### 步骤 1：创建公开 Tap 仓库（必须先初始化默认分支）

1. 在 GitHub 组织 `specdraw` 下创建公开仓库 **`homebrew-tap`**（完整路径：`https://github.com/specdraw/homebrew-tap`）。
2. 创建时勾选 **Add a README file**（或手动推一个初始提交到 `main` 分支）。
   - **注意**：仓库**不能完全为空**，否则 CI 执行 `git push origin HEAD` 时会因无初始分支失败。
3. 也可直接用 `gh` 一条命令完成初始化：

```bash
gh repo create specdraw/homebrew-tap \
  --public \
  --description "Official Homebrew Tap for SpecDraw CLI & Desktop Studio" \
  --add-readme
```

### 步骤 2：生成写入 Token 并配置 Secret `HOMEBREW_TAP_TOKEN`

二选一（推荐 Fine-grained PAT，最小权限）：

- **方案 A（推荐 · Fine-grained PAT）**：
  1. 打开 GitHub → `Settings` → `Developer settings` → `Personal access tokens` → `Fine-grained tokens` → `Generate new token`。
  2. **Resource owner**：选择组织 **`specdraw`**（若组织未开放 Fine-grained PAT，先在 `specdraw` 组织设置 `Settings → Personal access tokens → Settings` 中允许）。
  3. **Repository access**：选择 `Only select repositories` → 勾选 **`specdraw/homebrew-tap`**。
  4. **Permissions → Repository permissions**：将 **`Contents`** 设为 **`Read and write`**（其余保持 `No access`）。
  5. 生成后立即复制 Token。
- **方案 B（备选 · Classic PAT）**：
  - 勾选 `repo`（或仅公开仓库所需的 `public_repo`）权限即可。

将 Token 写入主仓 `specdraw/specdraw` 的 Actions Secret：
1. 打开 `https://github.com/specdraw/specdraw/settings/secrets/actions` → `New repository secret`。
2. Name 填 **`HOMEBREW_TAP_TOKEN`**，Value 粘贴刚才的 Token（或运行 `gh secret set HOMEBREW_TAP_TOKEN -R specdraw/specdraw`）。
3. `HOMEBREW_TAP_REPO` 变量默认就是 `specdraw/homebrew-tap`，无需额外配置。

### 步骤 3：立即补推 `v0.13.0`（无需等下个版本）

`v0.13.0` 的 Release Run `#52313797088` 已经完成全部 6 份 SHA-256 校验并渲染出通过 `ruby -c` 的 Formula 与 Cask，直接下载或本地重渲染推送即可：

```bash
# 方式 A：直接从 v0.13.0 Release 产物渲染（不依赖 Artifact 过期时间）
mkdir -p /tmp/specdraw-hb
gh release download v0.13.0 -R specdraw/specdraw -p SHA256SUMS.txt -D /tmp/specdraw-hb
node scripts/render-homebrew.mjs \
  --version 0.13.0 \
  --checksums /tmp/specdraw-hb/SHA256SUMS.txt \
  --out-dir /tmp/specdraw-hb/rendered
ruby -c /tmp/specdraw-hb/rendered/Formula/specdraw.rb
ruby -c /tmp/specdraw-hb/rendered/Casks/specdraw.rb

# 推送到 specdraw/homebrew-tap
git clone git@github.com:specdraw/homebrew-tap.git /tmp/homebrew-tap-repo
mkdir -p /tmp/homebrew-tap-repo/Formula /tmp/homebrew-tap-repo/Casks
cp /tmp/specdraw-hb/rendered/Formula/specdraw.rb /tmp/homebrew-tap-repo/Formula/specdraw.rb
cp /tmp/specdraw-hb/rendered/Casks/specdraw.rb /tmp/homebrew-tap-repo/Casks/specdraw.rb
cd /tmp/homebrew-tap-repo
git add Formula/specdraw.rb Casks/specdraw.rb
git commit -m "chore: publish specdraw v0.13.0 formula and cask"
git push origin HEAD
```

### 步骤 4：本机验收与 Gatekeeper 说明

```bash
brew tap specdraw/tap
brew install specdraw/tap/specdraw
specdraw --version
brew test specdraw/tap/specdraw

# macOS Desktop App（当前 .dmg 为 ad-hoc 签名，尚未接入 Apple Notarization）
brew install --cask --no-quarantine specdraw/tap/specdraw
```

> **提示**：在尚未开启 Apple Developer ID 公证前，macOS 用户若不加 `--no-quarantine` 安装 `.dmg`，首次启动可能遇到系统隔离拦截，可执行 `xattr -dr com.apple.quarantine /Applications/SpecDraw.app` 放行。

---

## 2. P0-2：上架 Visual Studio Marketplace（VS Code 官方商店）

> 对应流水线 Job：`release.yml` 中的 `publish-vscode-extensions`；扩展清单：[editors/vscode/package.json](../editors/vscode/package.json)（`"publisher": "specdraw"`, `"name": "specdraw"`）。

### 步骤 1：创建 Azure DevOps 组织与 PAT（最易踩坑处已标红）

1. 用微软账号登录 [Azure DevOps](https://dev.azure.com/)，按引导新建一个组织（例如 `specdraw-org`）。
2. 点击右上角 **User settings（人形齿轮图标）→ Personal access tokens → + New Token**。
3. 严格按以下参数填写：
   - **Name**：`specdraw-vsce-release`
   - **Organization**：**必须选择 `All accessible organizations`**（千万不要只选单个组织，否则 `vsce publish` 必报 `401 Unauthorized`）
   - **Expiration**：建议 90 或 180 天（并在日历设置到期前 14 天续期提醒）
   - **Scopes**：点击底部 `Show all scopes`，展开 **Marketplace**，勾选 **`Manage`**（`vso.gallery_manage`）
4. 点击 `Create` 并**立即复制** PAT。

### 步骤 2：注册发布者 ID `specdraw`

1. 打开 [Visual Studio Marketplace Publisher 管理页](https://marketplace.visualstudio.com/manage/createpublisher)。
2. 填写：
   - **Name**：`SpecDraw`
   - **ID**：`specdraw`（必须与 `editors/vscode/package.json` 的 `"publisher"` 字段完全一致）
   - 若 `specdraw` ID 已被全球其他开发者占用，请选一个可用 ID（如 `specdraw-dev`），并先修改 [editors/vscode/package.json](../editors/vscode/package.json) 的 `"publisher"` 后再打包发布。
3. 如希望展示已验证蓝色徽标，可在发布者设置中验证关联域名（可选）。

### 步骤 3：配置 GitHub Secret `VSCE_PAT` 并首次发布 `v0.13.0`

1. 将 PAT 保存至 `https://github.com/specdraw/specdraw/settings/secrets/actions` → Name 填 **`VSCE_PAT`**（或 `gh secret set VSCE_PAT -R specdraw/specdraw`）。
2. 直接下载 `v0.13.0` 的 `.vsix` 完成首次上架（之后每次打 `v*` 标签由 CI 自动更新）：

```bash
mkdir -p /tmp/specdraw-vsix
gh release download v0.13.0 -R specdraw/specdraw -p 'specdraw-0.13.0.vsix' -D /tmp/specdraw-vsix

# 首次推送到 VS Code Marketplace（也可直接在网页端 Upload extension 上传该 .vsix）
npx --yes @vscode/vsce publish \
  --packagePath /tmp/specdraw-vsix/specdraw-0.13.0.vsix \
  --pat "<你的_VSCE_PAT>"
```

### 步骤 4：验收

- 等待 2–5 分钟审核索引后，访问 `https://marketplace.visualstudio.com/items?itemName=specdraw.specdraw`。
- 在 VS Code 扩展面板搜索 `SpecDraw` 确认可安装并能预览 `.specdraw.yaml`。

---

## 3. P0-3：上架 Open VSX Registry（Cursor / Windsurf / VSCodium / Trae）

> Cursor 等非微软系 IDE 均从 **Open VSX** 拉取扩展，这是 AI 编程用户最集中的渠道。

### 步骤 1：登录并签署发布协议

1. 访问 [https://open-vsx.org/](https://open-vsx.org/)，点击右上角 **Log in with GitHub** 登录。
2. 点击右上角头像 → **Profile** → 找到并签署 **Eclipse Foundation Open VSX Publisher Agreement**（未签署协议时所有发布接口都会返回 `403`）。

### 步骤 2：生成 Access Token 并配置 Secret `OVSX_PAT`

1. 在 Open VSX 的 **Profile → Access Tokens** 中点击 **Generate New Token**（描述填 `specdraw-github-release`）。
2. 复制 Token，写入 `specdraw/specdraw` 的 GitHub Secret：**`OVSX_PAT`**（或 `gh secret set OVSX_PAT -R specdraw/specdraw`）。

### 步骤 3：创建命名空间 `specdraw` 并首次发布 `v0.13.0`（关键前置步）

> **注意**：Open VSX 首次发布前**必须先显式创建 namespace**，否则 `ovsx publish` 会报错 `Namespace 'specdraw' does not exist`。

```bash
# 1. 创建命名空间（全局只需执行一次）
npx --yes ovsx create-namespace specdraw -p "<你的_OVSX_PAT>"

# 2. 发布 v0.13.0 的 .vsix
npx --yes ovsx publish \
  /tmp/specdraw-vsix/specdraw-0.13.0.vsix \
  --pat "<你的_OVSX_PAT>"
```

- **可选（认领官方认证命名空间徽标）**：在 [EclipseFdn/open-vsx.org Issues](https://github.com/EclipseFdn/open-vsx.org/issues/new/choose) 选择 **Claim Namespace Ownership**，关联 `specdraw/specdraw` 仓库完成认领。

### 步骤 4：验收

- 访问 `https://open-vsx.org/extension/specdraw/specdraw` 确认元数据、图标、MIT 协议与 README 显示正常。
- 在 Cursor 扩展面板搜索 `SpecDraw` 确认一键安装可用。

---

## 4. P0-4：补齐 GitHub 仓库门面与社区设置

在 `https://github.com/specdraw/specdraw` 完成以下 4 项配置（约 5 分钟）：

1. **开启 Discussions**：`Settings → General → Features` → 勾选 **Discussions**（建议取消勾选未使用的 **Wiki**，保持 `docs/` 为唯一真相源）。
2. **上传 Social Preview 分享图**：`Settings → General → Social preview → Edit → Upload an image...` → 上传仓库内的 [assets/brand/specdraw-og.png](../assets/brand/specdraw-og.png)。
3. **补充 Repository Topics**：点击仓库主页右侧 `About` 齿轮图标 → 添加以下 Topics（或用 `gh` 一次写入）：

```bash
gh repo edit specdraw/specdraw \
  --enable-discussions \
  --enable-wiki=false \
  --add-topic rust \
  --add-topic diagrams \
  --add-topic architecture-diagram \
  --add-topic mermaid \
  --add-topic mcp \
  --add-topic ai-agents \
  --add-topic wasm \
  --add-topic c4-model \
  --add-topic dioxus \
  --add-topic pptx \
  --add-topic svg \
  --add-topic uml
```

4. **核验 GitHub Pages**：确认 `Settings → Pages` 显示 `Your site is live at https://specdraw.github.io/specdraw/` 且勾选 **Enforce HTTPS**。

---

## 5. P1：MCP 目录与开源社区首发渠道清单

建议在 **P0 全部通电 + `S24.2`（产品落地页）+ `S24.3`（AI 对比 Benchmark）完成** 后集中提交，转化率最高：

### 5.1 AI Agent / MCP 目录（最契合 SpecDraw 差异化定位）

| 平台 | 提交入口 | 推荐填写的核心卖点 |
| :--- | :--- | :--- |
| **MCP Official Community Servers** | `github.com/modelcontextprotocol/servers` (PR) | Pure-Rust zero-dependency stdio MCP (`specdraw mcp`), 8 tools, deterministic 8-gate geometric self-healing lint, 9 diagram kinds, semantic Git diff, SVG/PNG/PDF/PPTX |
| **Smithery** | `https://smithery.ai/` | 本地零 Node 依赖二进制 MCP；支持 `brew install specdraw/tap/specdraw` 一键装 |
| **Glama MCP Directory** | `https://glama.ai/mcp/servers` | 关联 GitHub 仓库与 MIT 协议、标注 8 个 MCP Tool 清单 |
| **PulseMCP** | `https://www.pulsemcp.com/` | 强调 AI Agent 1–2 轮自愈零重叠工程图闭环 + Git PR Diff |

### 5.2 Rust / 开发者社区目录与首发帖

- **目录收录 PR**：`rust-unofficial/awesome-rust`（Graphics / CLI / Visualization）、`awesome-mcp-servers`、Dioxus 官方 Showcase / Discord `#showcase`（天然呼应 Dioxus 0.7 Desktop + `dioxus-ui` 双向反哺故事）。
- **公开首发渠道**（带上 30 秒对比动图 + Benchmark 数据 + 在线 Playground 链接）：
  - 英文圈：Hacker News (`Show HN: SpecDraw – Pure-Rust AI-native diagram engine with deterministic layout linting & Git diff`)、Reddit `r/rust`、`r/LocalLLaMA` / `r/ClaudeAI`
  - 中文圈：V2EX（分享创造）、掘金、X / 即刻

---

## 6. 可选扩展配置（不阻塞当前首发）

### 6.1 自定义域名（如 `specdraw.dev`）

**决策建议**：在 0 Star 起步阶段可先免费使用 `https://specdraw.github.io/specdraw/`；当准备长期对外品牌推广时再注册域名并按以下步骤绑定：

1. 在域名注册商（如 Cloudflare / Porkbun / Namecheap）添加 DNS 记录：
   - 4 条 Apex `A` 记录指向 GitHub Pages：
     - `185.199.108.153`
     - `185.199.109.153`
     - `185.199.110.153`
     - `185.199.111.153`
   - 1 条 `www` 的 `CNAME` 记录指向 `specdraw.github.io`。
2. 在 `specdraw/specdraw` → `Settings → Pages → Custom domain` 填入 `specdraw.dev`，等待 DNS 校验通过后勾选 **Enforce HTTPS**。
3. 在 [.github/workflows/pages.yml](../.github/workflows/pages.yml) 打包阶段写入 `echo "specdraw.dev" > _site/CNAME`，并同步更新仓库 `homepageUrl`、`README`、[packaging/homebrew/](../packaging/homebrew/) 与 [editors/vscode/package.json](../editors/vscode/package.json)。

### 6.2 `crates.io` 自动发布（可选）

当前 `specdraw-core 0.13.0` 与 `specdraw-cli 0.13.0` 已通过本机 `cargo publish` 发布。如希望后续 `release.yml` 自动发版，可在 [crates.io](https://crates.io/) 对应 Crate 的 `Settings → Trusted Publishing` 绑定 `specdraw/specdraw` 的 `release.yml`（推荐免长期 Token 的 OIDC Trusted Publishing）。

### 6.3 macOS Apple Developer ID 签名与公证（建议暂缓）

- 前置成本：Apple Developer Program（$99/年）。
- 所需 Secret：`APPLE_CERTIFICATE_P12`、`APPLE_CERTIFICATE_PASSWORD`、`APPLE_SIGNING_IDENTITY`、`APPLE_ID`、`APPLE_APP_SPECIFIC_PASSWORD`、`APPLE_TEAM_ID`。
- **重估条件**：当 GitHub Releases 中 macOS `.dmg` 单版本下载量达到 `>= 200` 或收到社区多次 Gatekeeper 拦截反馈后再投入配置。

---

## 7. 通电验收总检脚本

明天完成 P0-1 ~ P0-4 后，在本机执行以下命令一次性核验全部外部渠道是否已真正就绪：

```bash
# 1. 核验 GitHub Secrets 已录入（不会泄露明文）
gh secret list -R specdraw/specdraw
# 预期看到：HOMEBREW_TAP_TOKEN、VSCE_PAT、OVSX_PAT

# 2. 核验 Homebrew Tap 仓库与 Formula/Cask 文件存在
gh repo view specdraw/homebrew-tap --json name,url,defaultBranchRef
curl -fsI https://raw.githubusercontent.com/specdraw/homebrew-tap/main/Formula/specdraw.rb | head -n 5
curl -fsI https://raw.githubusercontent.com/specdraw/homebrew-tap/main/Casks/specdraw.rb | head -n 5

# 3. 核验 VS Code Marketplace 与 Open VSX 页面可达
curl -fsI "https://marketplace.visualstudio.com/items?itemName=specdraw.specdraw" | head -n 5
curl -fsI "https://open-vsx.org/api/specdraw/specdraw" | head -n 5

# 4. 核验 GitHub Pages 与仓库 Discussions/Topics
curl -fsI "https://specdraw.github.io/specdraw/" | head -n 5
gh repo view specdraw/specdraw --json hasDiscussionsEnabled,repositoryTopics,homepageUrl
```

> **安全与维护纪律**：切勿将任何 PAT 明文提交到 Git 仓库、日志或对话记录中；所有有过期时间的 Token（`HOMEBREW_TAP_TOKEN`、`VSCE_PAT`）请在日历设置到期前 14 天轮换提醒。
