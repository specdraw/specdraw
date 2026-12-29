# SpecDraw 发布平台配置与开源首发操作指南 (`distribution-and-launch-guide`)

> 本文档面向仓库维护者，整理所有**需要账号、令牌、证书或人工审批**的外部发布平台配置步骤，与自动化流水线 [.github/workflows/release.yml](../.github/workflows/release.yml)、[.github/workflows/pages.yml](../.github/workflows/pages.yml) 及 [TODOs.md](../TODOs.md) 中的 `S24.1`–`S24.5` 一一对应。
>
> **总体分发架构（兼顾全球与中国大陆高速可达，零 VPS 运维、全自动 SSL）**：
> - **官网 & WASM Playground**：`https://specdraw.dev` → **Cloudflare Pages**（GitHub Actions 负责编译 `wasm32` 与测试，产物直推 Cloudflare Pages，自动免费 HTTPS）
> - **全平台安装包高速镜像**：`https://dl.specdraw.dev` → **Cloudflare R2**（免费 10 GB 存储 + **$0 出口流量费**，自定义域名自动 HTTPS；GitHub Releases 同步保留为开源不可变归档源）
> - **macOS 官方信任分发**：**Apple Developer ID Application** 签名 + `notarytool` 公证 + `stapler` 装订，消除 Gatekeeper 拦截告警
> - **包管理器与插件商店**：Homebrew Tap（`specdraw/homebrew-tap`，下载走 `dl.specdraw.dev`）+ VS Code Marketplace + Open VSX（Cursor / Windsurf / VSCodium）+ `crates.io`

---

## 0. 明天人工准备总览表

| 优先级 | 平台 / 项目 | 需准备的资源与 GitHub Secrets | 预计耗时 | 解锁能力 |
| :---: | :--- | :--- | :---: | :--- |
| **P0** | **Cloudflare Pages（官网）** | 建 Pages 项目 + 绑 `specdraw.dev` + `CLOUDFLARE_ACCOUNT_ID` / `CLOUDFLARE_API_TOKEN` | 5 分钟 | `https://specdraw.dev` 全球及中国区高速访问、零服务器、自动 SSL |
| **P0** | **Cloudflare R2（下载镜像）** | 建 R2 桶 + 绑 `dl.specdraw.dev` + `R2_ACCESS_KEY_ID` / `R2_SECRET_ACCESS_KEY` | 5 分钟 | `install.sh` / `install.ps1` / `.dmg` / Homebrew 中国区高速免梯下载（$0 流量费） |
| **P0** | **Apple Developer ID 公证** | `.p12` 证书 + 密码 + 签名标识 + 公证凭据（API Key `.p8` 或 Apple ID 专用密码） | 10 分钟 | macOS `.dmg` / `.app` / CLI 通过 Apple 公证，0 Gatekeeper 弹窗 |
| **P0** | **Homebrew Tap** | 新建公开仓 `specdraw/homebrew-tap` + `HOMEBREW_TAP_TOKEN` | 5 分钟 | `brew install specdraw/tap/specdraw` 与 `--cask` 真机可用且走 R2 加速 |
| **P0** | **VS Code Marketplace** | 注册发布者 `specdraw` + **Trusted Publishing (GitHub OIDC)**（免 PAT，可选回退 `VSCE_PAT`） | 5 分钟 | VS Code 官方扩展商店搜到 `specdraw.specdraw` 并随发版自动更新 |
| **P0** | **Open VSX Registry** | 签署协议 + 创建命名空间 `specdraw` + `OVSX_PAT` | 5 分钟 | Cursor / Windsurf / VSCodium / Trae 直接搜索安装 `SpecDraw` |
| **P0** | **GitHub 仓库门面** | 开启 Discussions、添加 Topics、上传 Social Preview OG 图 | 5 分钟 | 完善开源首页展示、SEO 检索与社区反馈入口 |
| **P1** | **MCP & 社区目录提交** | 提交 Smithery / Glama / PulseMCP / 官方 MCP 清单与首发帖 | 20 分钟 | 获取最精准的 AI Agent 与 Rust 工程师首批真实用户与反馈 |
| **可选** | **Cloudflare Email Routing** | 转发 `hello@specdraw.dev` / `security@specdraw.dev` 到个人邮箱 | 2 分钟 | 免费官方域名邮箱（安全通告与外部联系） |
| **可选** | **`crates.io` Trusted Publishing** | 在 crates.io 绑定 GitHub Actions OIDC | 5 分钟 | 可替代本机手动 `cargo publish` |

---

## 1. P0-1：配置 Cloudflare Pages（`https://specdraw.dev` 官网 & Playground）

> **完全不需要 VPS / SSH 服务器，也不需要手动申请 SSL 证书。** GitHub Actions 编译好静态站点后通过 Wrangler 直接上传，Cloudflare 自动签发并续期 HTTPS 证书。

### 步骤 1：创建 Cloudflare Pages 项目并绑定域名

1. 登录 [Cloudflare Dashboard](https://dash.cloudflare.com/) → 左侧 **Workers & Pages** → **Create** → 切换到 **Pages** → 选择 **Direct Upload（直接上传）**（不要连 Git 自动构建，因为 Cloudflare 构建机装 Rust + `wasm-opt` 偏慢，交由 GitHub Actions 编译最快）。
2. 项目名填 **`specdraw-site`**，随便传一个空目录或占位 `index.html` 完成初始化。
3. 进入项目 `specdraw-site` → **Custom domains** → **Set up a custom domain**：
   - 添加 **`specdraw.dev`**（Cloudflare 会自动在你的 DNS 里生成指向该 Pages 的 CNAME 并自动签发 SSL 证书）。
   - 可选添加 **`www.specdraw.dev`**（后续可在 Cloudflare Rules 里设 301 重定向到 `https://specdraw.dev`）。

### 步骤 2：获取 Account ID 与 Pages API Token

1. **Account ID**：在 Cloudflare Dashboard 首页 URL（`https://dash.cloudflare.com/<ACCOUNT_ID>/...`）或右侧栏复制。
2. **API Token**：右上角头像 → **My Profile → API Tokens → Create Token → Create Custom Token**：
   - **Token name**：`specdraw-pages-deploy`
   - **Permissions**：`Account` → `Cloudflare Pages` → **`Edit`**
   - **Account Resources**：Include → 你的账户
   - 点击 **Continue to summary → Create Token**，立即复制。

### 步骤 3：写入 GitHub Secrets

打开 `https://github.com/specdraw/specdraw/settings/secrets/actions`（或用 `gh secret set`）录入：
- **`CLOUDFLARE_ACCOUNT_ID`**：你的 Cloudflare Account ID
- **`CLOUDFLARE_API_TOKEN`**：上面生成的 Pages 部署 Token

---

## 2. P0-2：配置 Cloudflare R2（`https://dl.specdraw.dev` 中国区高速下载镜像）

> Cloudflare R2 免费档包含 **10 GB/月存储 + 零出口流量费（$0 egress）**；SpecDraw 单版本全平台产物约 120 MB，可容纳数十个版本且中国大陆下载远快于 GitHub Releases。

### 步骤 1：创建 R2 存储桶并绑定自定义域名

1. Cloudflare Dashboard → **R2 Object Storage → Create bucket**：
   - **Bucket name**：`specdraw-releases`
   - **Location**：选 `Automatic` 或 `Asia-Pacific (APAC)`（对中国区更友好）。
2. 进入 `specdraw-releases` 桶 → **Settings → Public Access → Custom Domains → Connect Domain**：
   - 输入 **`dl.specdraw.dev`** → 确认添加。
   - Cloudflare 会**自动添加 DNS 记录并自动签发免费 SSL 证书**，几分钟内即可通过 `https://dl.specdraw.dev/...` 访问（无需开启 `r2.dev` 测试域）。

### 步骤 2：生成最小权限 R2 API Token

1. 返回 **R2 Object Storage** 概览页 → 右侧 **Manage R2 API Tokens → Create API token**：
   - **Token name**：`specdraw-release-uploader`
   - **Permissions**：**`Object Read & Write`**
   - **Specify bucket(s)**：选择 `Apply to specific buckets only` → 勾选 **`specdraw-releases`**
2. 创建后立即复制以下两项（只显示一次）：
   - **Access Key ID**
   - **Secret Access Key**

### 步骤 3：写入 GitHub Secrets

在 `specdraw/specdraw` Actions Secrets 录入：
- **`R2_ACCESS_KEY_ID`**：上面生成的 Access Key ID
- **`R2_SECRET_ACCESS_KEY`**：上面生成的 Secret Access Key
- （可选 Repository Variable）`R2_BUCKET`：默认 `specdraw-releases`，如改了桶名再配；S3 Endpoint 自动由 `https://${CLOUDFLARE_ACCOUNT_ID}.r2.cloudflarestorage.com` 拼接。

### 规划中的 R2 对象路径约定（供后续 `S24.2` 自动化同步落地）

- 版本归档：`https://dl.specdraw.dev/releases/v0.13.0/SpecDraw-aarch64-apple-darwin.dmg`（全量 13 产物 + `SHA256SUMS.txt`）
- 最新版本指针：`https://dl.specdraw.dev/releases/latest/...`（每次发版同步覆盖）
- 免 GitHub 直装脚本：`https://dl.specdraw.dev/install.sh` 与 `https://dl.specdraw.dev/install.ps1`

---

## 3. P0-3：准备 Apple Developer ID 签名与公证凭据（macOS 0 弹窗）

> 拥有 Apple Developer ID 后，我们会在 `release.yml` 与 `scripts/package-studio-macos.sh` 接入 **Hardened Runtime 签名 + `xcrun notarytool` 公证 + `xcrun stapler` 装订**（覆盖 `SpecDraw.app`、`SpecDraw-*.dmg` 与 macOS `specdraw` CLI），让所有 macOS 用户双击 `.dmg` 或 `brew install --cask` 零 Gatekeeper 警告。

### 步骤 1–3（一键复用本地现成脚本，自动写入 GitHub Secrets，无需手动复制粘贴）

由于本地 `/Users/hal/.private_keys/` 已存在有效期至 `2027-12-18` 的 `Developer ID Application: Jili yang (PGX36YNATP)` 证书（`Certificates.p12`）、App Store Connect API Key（`AuthKey_FHAHVS6F5V.p8`）及 `setup-apple-signing-secrets.sh`，**直接显式指定 `GH_REPO="specdraw/specdraw"` 运行即可自动调用 `gh secret set` 写入全部 7 个 Secrets**（严禁不传 `GH_REPO` 直接运行，否则会默认写入 `dataomni-rs/DataOmni`）：

```bash
# 1. 先干跑确认目标仓库是 specdraw/specdraw
GH_REPO="specdraw/specdraw" /Users/hal/.private_keys/setup-apple-signing-secrets.sh --dry-run

# 2. 确认无误后正式写入（按提示输入一次 .p12 密码，脚本自动完成全部 7 个 Secret 录入）
GH_REPO="specdraw/specdraw" /Users/hal/.private_keys/setup-apple-signing-secrets.sh
```

脚本自动写入的 7 个 Secret 名称（与 DataOmni 完全对齐，`S24.2` `release.yml` 直接按此命名消费）：
- 签名证书：`APPLE_CERTIFICATE`（`.p12` Base64）、`APPLE_CERTIFICATE_PASSWORD`、`APPLE_SIGNING_IDENTITY`、`KEYCHAIN_PASSWORD`（自动随机生成）
- App Store Connect 公证：`APPLE_API_KEY`（Key ID）、`APPLE_API_KEY_P8`（`.p8` Base64）、`APPLE_API_ISSUER`（Issuer ID）

> **说明**：若需在全新机器从零手动导出 `.p12` / `.p8`，仅需确保证书类型为 **`Developer ID Application`**（非 `Apple Development` / `Apple Distribution`），分别将 `.p12` 与 `.p8` 做 Base64 编码后写入上述同名 Secret 即可；`release.yml` 亦可在缺 Secret 时优雅降级为 ad-hoc 签名不阻断 Fork。

---

## 4. P0-4：开通 Homebrew Tap（`specdraw/homebrew-tap`）

> 对应流水线 Job：`release.yml` 中的 `update-homebrew-tap`；模板：[packaging/homebrew/specdraw.rb.tmpl](../packaging/homebrew/specdraw.rb.tmpl) 与 [packaging/homebrew/specdraw-studio.rb.tmpl](../packaging/homebrew/specdraw-studio.rb.tmpl)。

### 步骤 1：创建公开 Tap 仓库（必须初始化默认分支）

```bash
gh repo create specdraw/homebrew-tap \
  --public \
  --description "Official Homebrew Tap for SpecDraw CLI & Desktop Studio" \
  --add-readme
```

> **注意**：仓库**不能完全为空**，否则 CI 执行 `git push origin HEAD` 时会因无初始分支失败。

### 步骤 2：生成 Token 并写入 `HOMEBREW_TAP_TOKEN`

- **注意（切勿直接跑旧脚本）**：`/Users/hal/.private_keys/setup-homebrew-tap-token.sh` 硬编码了 `dataomni-rs/DataOmni` 与 `dataomni-rs/homebrew-tap` 且不接收仓库参数，**切勿直接执行**。请为 `specdraw/homebrew-tap` 单独生成 Fine-grained PAT 并写入 `specdraw/specdraw`：
- **推荐（Fine-grained PAT）**：GitHub → `Settings → Developer settings → Personal access tokens → Fine-grained tokens`：
  - Resource owner：`specdraw`（如组织尚未开启，先在组织 `Settings → Personal access tokens` 开启）
  - Repository access：仅选 **`specdraw/homebrew-tap`**
  - Permissions → `Contents`：**`Read and write`**
- **备选（Classic PAT）**：勾选 `public_repo`（或 `repo`）。
- 写入 `specdraw/specdraw` Secret：**`HOMEBREW_TAP_TOKEN`**（推荐命令行无痕录入：`gh secret set HOMEBREW_TAP_TOKEN -R specdraw/specdraw`）。

### 步骤 3：补推与验收

- 完成 `S24.2`（R2 镜像 + Apple 公证接通并发布 `v0.13.1`）后，`release.yml` 会全自动生成指向 `dl.specdraw.dev` 且经 Apple 公证的 Formula 与 Cask 并推送到 `specdraw/homebrew-tap`。
- 若想明天就先验证 `v0.13.0`（GitHub Releases 源），可直接运行：

```bash
mkdir -p /tmp/specdraw-hb
gh release download v0.13.0 -R specdraw/specdraw -p SHA256SUMS.txt -D /tmp/specdraw-hb
node scripts/render-homebrew.mjs \
  --version 0.13.0 \
  --checksums /tmp/specdraw-hb/SHA256SUMS.txt \
  --out-dir /tmp/specdraw-hb/rendered
ruby -c /tmp/specdraw-hb/rendered/Formula/specdraw.rb
ruby -c /tmp/specdraw-hb/rendered/Casks/specdraw.rb
```

然后把 `Formula/specdraw.rb` 与 `Casks/specdraw.rb` 提交推入 `specdraw/homebrew-tap`，再执行 `brew tap specdraw/tap && brew install specdraw/tap/specdraw && brew test specdraw/tap/specdraw`。

---

## 5. P0-5：上架 Visual Studio Marketplace（VS Code 官方商店）

> 扩展清单：[editors/vscode/package.json](../editors/vscode/package.json)（`"publisher": "specdraw"`, `"name": "specdraw"`）。

1. **注册发布者 ID `specdraw`**：
   - 打开 [Marketplace Create Publisher](https://marketplace.visualstudio.com/manage/createpublisher)，**ID 填 `specdraw`**（若被占用请告知我们同步修改 `editors/vscode/package.json`）。
   - *关于 Verified domain 蓝标*：微软要求域名与扩展均满 6 个月且 `https://specdraw.dev` `HEAD` 返回 `HTTP 200`，首次创建时留空即可，满 6 个月后再回 **Details** 补做 Cloudflare DNS TXT 验证。
2. **推荐：配置 Trusted Publishing（GitHub OIDC，免 PAT / 永不过期）**：
   - 进入发布者管理页 → **`Trusted Publishing`** → 点击 **Create**：
     - **Provider**：`GitHub Actions`
     - **Policy Name**：`specdraw-release`
     - **Repository owner**：`specdraw`
     - **Repository**：`specdraw`
     - **Workflow**：`release.yml`
     - **Environment**：留空
   - 配好后无需去 Azure DevOps 创建 `VSCE_PAT`；`release.yml` 自动使用 `id-token: write` + `npx @vscode/vsce publish --oidc --packagePath <vsix>`（若已配置 `VSCE_PAT` 仍保持兼容）。
3. **备选：传统 Azure DevOps PAT（仅当不使用 OIDC 时）**：
   - 登录 [Azure DevOps](https://dev.azure.com/) → **User settings → Personal access tokens → + New Token**：
     - **Organization**：**必须选择 `All accessible organizations`**（只选单组织必报 `401 Unauthorized`）
     - **Scopes**：`Show all scopes` → **Marketplace → `Manage`**（`vso.gallery_manage`）
   - 写入 `specdraw/specdraw` Secret：**`VSCE_PAT`**。

---

## 6. P0-6：上架 Open VSX Registry（Cursor / Windsurf / VSCodium / Trae）

1. 访问 [https://open-vsx.org/](https://open-vsx.org/) 用 GitHub 登录。
2. 在 **Profile** 中**签署 Eclipse Foundation Open VSX Publisher Agreement**（未签署必报 `403`）。
3. 在 **Profile → Access Tokens** 生成 Token，写入 `specdraw/specdraw` Secret：**`OVSX_PAT`**。
4. **首次发布前必须先建命名空间 `specdraw`**，再推送 `v0.13.0`：

```bash
npx --yes ovsx create-namespace specdraw -p "<你的_OVSX_PAT>"
npx --yes ovsx publish \
  /tmp/specdraw-vsix/specdraw-0.13.0.vsix \
  --pat "<你的_OVSX_PAT>"
```

- 可选：在 [EclipseFdn/open-vsx.org](https://github.com/EclipseFdn/open-vsx.org/issues/new/choose) 提交 `Claim Namespace Ownership` 关联 `specdraw/specdraw` 获取已验证徽标。

---

## 7. P0-7：补齐 GitHub 仓库门面与可选免费邮箱

1. 开启 Discussions、关闭无用 Wiki、设置 `homepageUrl` 为 `https://specdraw.dev` 并添加 Topics：

```bash
gh repo edit specdraw/specdraw \
  --homepage "https://specdraw.dev" \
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

2. 在 `https://github.com/specdraw/specdraw/settings` → **Social preview** 上传 [assets/brand/specdraw-og.png](../assets/brand/specdraw-og.png)。
3. **可选（2 分钟免费官方邮箱）**：在 Cloudflare → `specdraw.dev` → **Email → Email Routing** 开启转发，将 `security@specdraw.dev` 与 `hello@specdraw.dev` 转发到你的常用邮箱。

---

## 8. P1：MCP 目录与开源社区首发渠道清单

建议在 **P0 全部通电 + `S24.2`（R2 + Apple 公证）+ `S24.3`（`specdraw.dev` 落地页）+ `S24.4`（AI Benchmark）完成** 后集中提交：

- **MCP / AI Agent 目录**：`github.com/modelcontextprotocol/servers` (PR)、[Smithery](https://smithery.ai/)、[Glama](https://glama.ai/mcp/servers)、[PulseMCP](https://www.pulsemcp.com/)
- **Rust / 开源目录**：`rust-unofficial/awesome-rust`、`awesome-mcp-servers`、Dioxus Discord `#showcase`
- **首发帖渠道**：Hacker News (`Show HN`)、Reddit `r/rust` / `r/ClaudeAI`、V2EX、掘金、X

---

## 9. 通电验收总检脚本

明天配齐 P0 后，在本机执行以下命令一次性核验全部 Secrets 与外部渠道（不会泄露任何明文凭据）：

```bash
# 1. 核验 GitHub Secrets 清单
gh secret list -R specdraw/specdraw
# 预期包含（VS Marketplace 使用 Trusted Publishing OIDC 时无需 VSCE_PAT）：
#   CLOUDFLARE_ACCOUNT_ID, CLOUDFLARE_API_TOKEN
#   R2_ACCESS_KEY_ID, R2_SECRET_ACCESS_KEY
#   APPLE_CERTIFICATE, APPLE_CERTIFICATE_PASSWORD, APPLE_SIGNING_IDENTITY, KEYCHAIN_PASSWORD
#   APPLE_API_KEY, APPLE_API_KEY_P8, APPLE_API_ISSUER
#   HOMEBREW_TAP_TOKEN, OVSX_PAT (及可选 VSCE_PAT)

# 2. 核验自定义域名 HTTPS 与 DNS
curl -fsI https://specdraw.dev | head -n 5
curl -fsI https://dl.specdraw.dev 2>&1 | head -n 5   # 桶非空前返回 404 但 TLS 握手应已绿灯

# 3. 核验 Homebrew Tap、VS Code Marketplace 与 Open VSX
gh repo view specdraw/homebrew-tap --json name,url,defaultBranchRef
curl -fsI "https://marketplace.visualstudio.com/items?itemName=specdraw.specdraw" | head -n 5
curl -fsI "https://open-vsx.org/api/specdraw/specdraw" | head -n 5
```

> **安全纪律**：切勿将任何 `.p12`、`.p8`、PAT 或 R2 Secret Key 明文提交到 Git、日志或对话记录中；所有有过期时间的 Token 请在日历设置到期前 14 天续期提醒。
