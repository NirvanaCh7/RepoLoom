<p align="center">
  <img src="src-tauri/icons/128x128.png" width="96" alt="RepoLoom" />
</p>

<h1 align="center">RepoLoom</h1>

<p align="center">把散落在本地的 Git 仓库，收进一张可检索、可维护的网。</p>

RepoLoom 是一个本地优先的 Git 仓库索引与管理工具：Tauri 2 + React + TypeScript + SQLite（rusqlite bundled）。它不依赖云端账号，不上传仓库路径、远端地址或提交信息，打开就能看到本机所有仓库的分支、提交、改动、体积和备份状态。

当前版本聚焦本地仓库的**扫描、索引、备份与轻量 Git 服务**；GitHub 增强能力（release、issue、PR、Actions、LFS 用量等）预留在后续迭代。

## 下载与安装

从 [Releases](https://github.com/NirvanaCh7/RepoLoom/releases) 下载：

- macOS：`RepoLoom_*_macos-arm64.dmg`（Apple Silicon）
- Windows：`RepoLoom_*_x64-setup.exe`（NSIS 安装包）

macOS 要求 10.15+；Windows 要求 10/11 与 WebView2。

当前发布包**未做 Developer ID 签名与公证**，macOS 首次打开需要清除隔离标记：

1. 把 `RepoLoom.app` 拖入「应用程序」。
2. 双击 DMG 内的 `首次打开.command`。
3. 如果脚本也被 Gatekeeper 拦截，右键选择「打开」，或手动执行：

```bash
xattr -dr com.apple.quarantine /Applications/RepoLoom.app
```

`首次打开.command` 只做这一件事，不会修改仓库或系统配置。

Windows 安装包未签名，SmartScreen 可能提示未知发布者；选择「更多信息 → 仍要运行」即可。

## 功能

- **目录扫描**：添加任意监控目录，递归发现 `.git`（含 worktree、bare 仓库），自动跳过 `node_modules`、`target`、`vendor`、`Library` 等重目录与隐藏目录。
- **启动引导**：首次启动可选择扫描常用目录（Documents / Projects / code / src 等，不含个人私有目录），或手动指定一个/多个目录；完成标记写入 SQLite，之后启动自动增量刷新。
- **仓库索引**：路径、分支、HEAD 提交（SHA / 作者 / 标题 / 时间）、远端（host / owner / repo，支持本地目录远端）、ahead / behind、改动文件数、分支与标签数。
- **仓库图标**：按需检测 `icon.*` / `logo.*` / `favicon.*`，以及 `public`、`assets`、`src-tauri/icons`、Xcode `AppIcon.appiconset` 等位置；位图统一缩为 128px PNG，无图标回退字母块。
- **体积构成**：检出代码（tracked 文件）、Git 数据（`.git`）、未跟踪、忽略项（构建产物）四项明细；列表显示合计，详情看构成。
- **检索与视图**：按名称 / 路径 / 远端 / 提交搜索，收藏、有改动、缺失筛选，按最近活跃 / 名称 / 体积 / 改动排序；列表与卡片两种视图，偏好本地记忆。
- **行内菜单**：收藏、复制路径、文件管理器 / 编辑器 / 终端打开、刷新单个仓库。
- **移出与忽略**：移出索引、删除 `.git` 并移出、删除整个目录；后两者仅允许在监控目录内执行并二次确认。三种移除都会写入忽略名单，之后扫描不再自动加回。
- **仓库详情**：远端列表、全部分支、最近 12 条提交、备注（持久化到 SQLite）、在文件管理器 / 编辑器 / 终端打开。
- **持续维护**：增量扫描；磁盘上消失的仓库标记「已丢失」，可按「缺失」筛选后移出索引，不动磁盘文件。
- **环境自检**：检测 git 路径与版本、提交身份、gh 登录态、git-lfs、系统打开命令（macOS `open` / Windows `explorer`）、索引目录可写性、SQLite 完整性、监控目录可读性；工具按 PATH + 平台常见安装目录解析。
- **备份与 Git 服务**：登记可写备份源，批量创建/复用 bare 仓库并推送全部分支；内置只读 `git daemon`，可切换允许 push，生成 `git://` 克隆地址。
- **外观**：默认跟随系统深浅色，也可固定浅色 / 深色；首屏在渲染前应用主题，避免浅色模式闪暗。

## 隐私与安全

- **全本地**：没有遥测，不发起业务网络请求，不向任何服务器上传仓库路径、远端、提交、备注或统计数据。
- **数据位置**：`~/Library/Application Support/com.nirvanach7.repoloom/repoloom.db`，SQLite WAL 模式。删除该目录或使用「清空数据」即可移除索引；都不会删除磁盘上的仓库。
- **最小权限**：Tauri 能力只开放 `dialog` 与核心 API；生产 CSP 限制脚本为 `'self'`，不加载远程代码。
- **Git 服务边界**：`git://` 没有认证。默认只监听 `127.0.0.1` 且只读；监听非回环地址或开启 push 时会再次确认。非回环地址下同一网络内任何人都能读取备份源，开启写权限后还可推送或改写。
- **删除操作**：删除 `.git` 或整个目录前会二次确认，并校验目标位于监控目录内。

## 开发

依赖通过 mise 管理：

```bash
git clone https://github.com/NirvanaCh7/RepoLoom.git
cd RepoLoom
mise install        # node 26 / pnpm 12 / rust 1.98
pnpm install
pnpm tauri dev      # 开发；改 Rust 会重启窗口，先停 dev
```

常用命令：

```bash
pnpm build          # tsc + vite build
pnpm tauri build    # 只产出 .app（bundle.targets = ["app"]）
pnpm build:dmg      # macOS universal .app + 带首次打开脚本的 dmg
pnpm build:dmg:arm  # macOS arm64 .app + 对应 dmg
pnpm package:dmg    # 复用已有 universal .app，只重新打 dmg
```

Windows 打包需在 Windows 上执行：

```bash
pnpm build:windows  # NSIS x64 安装包
```

后端检查：

```bash
cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

`build:dmg` 使用 `universal-apple-darwin`，首次先安装 Intel target：

```bash
rustup target add x86_64-apple-darwin
```

## 发布

推送 `v` 前缀的 tag 会触发 GitHub Actions，构建 macOS arm64 与 Windows 包并创建 Release：

```bash
git tag -a v0.1.0 -m "RepoLoom v0.1.0"
git push origin v0.1.0
```

工作流会先校验 tag 与 `package.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml` 的版本一致，不一致直接失败；然后并行构建 macOS arm64 与 Windows x64，全部成功后发布 Release。产物包括：

- `RepoLoom_*_macos-arm64.dmg`
- `RepoLoom_*_macos-arm64.app.tar.gz`
- `RepoLoom_*_x64-setup.exe`

pnpm 与 Cargo 构建缓存分别配置在 Node setup 和 `Swatinem/rust-cache` 中，macOS 两个架构使用独立 cache key。

macOS DMG 内含 `RepoLoom.app`、「应用程序」快捷方式、`首次打开.command` 和 `使用说明.txt`。签名与公证尚未配置，Release 产物仍依赖首次打开脚本清除 quarantine。

## 项目结构

```text
src/                     React 前端
  api.ts                 invoke / event 封装
  theme.ts               主题解析与应用
  components/            Sidebar、Toolbar、RepoTable、RepoDetailPanel、DoctorPanel、Icon
src-tauri/src/
  scanner.rs             目录遍历与仓库发现（可裁剪目录、深度限制、取消）
  gitinfo.rs             .git 解析：config 远端、HEAD、git log / status / for-each-ref、体积
  tools.rs               本地工具解析与环境自检（git / gh / lfs / open / 存储 / 目录）
  db.rs                  SQLite 表结构、roots / repos / scans 的读写与统计
  repoicon.rs            仓库图标检测与 128px PNG 转换
  backup.rs              备份源、bare 目标、批量远端、全分支推送、源关系核对
  server.rs              本地 git daemon 启停与 git:// 克隆地址
  commands.rs            Tauri 命令 + 扫描编排（rayon 并行探测、事件进度）
tests/indexer.rs         端到端索引测试
public/theme-init.js     首屏主题预置，避免浅色模式闪暗
```

### 备份源与 Git 服务

- 可在「备份 → 备份源」登记任意可写目录（本地盘或挂载网络盘），添加时做写入探测。
- 批量备份会为仓库创建/复用 `<源>/<仓库名>.git` bare 目标，默认推送全部分支；可改远端名、只推当前分支、附加 tags。
- 目标若是普通工作区，可勾选「自动转换」：先 `git clone --bare` 到临时目录，再把原工作区改名为 `.<名称>.worktree-<时间戳>` 保留，最后安装 bare；失败会尝试回滚。
- 同名远端、同名 bare、非本地 URL 会逐条报告；`update_existing` 只更新本地路径远端。
- 「源关系」按仓库实际 remote 的本地路径规范化匹配，不依赖目录名，可列出「源里有、监控里没有」的项目，并直接加入索引或克隆。
- Git 服务基于 `git daemon --export-all`，自定义名称仅用于显示；默认 `127.0.0.1` 只读，勾选「允许 push」后追加 `--enable=receive-pack`。非回环地址或允许 push 会二次确认；仅本机监听但开启写权限时也会提示同机其他进程/用户风险。
- 空仓库不推送；全分支使用 `git push <remote> --all`，当前分支使用同名 refspec，不强制推送。

### 数据表

| 表 | 用途 |
| --- | --- |
| `roots` | 监控目录、启停状态、上次扫描时间 |
| `repos` | 仓库索引快照：标识、远端、分支、HEAD、脏文件、ahead/behind、体积、收藏、备注、状态 |
| `scans` | 每次扫描记录（耗时、新增/更新/缺失数量） |
| `backup_sources` | 备份源名称、可写目录（唯一）、登记时间 |
| `settings` | 键值配置，例如首次引导是否完成（`onboarded`） |

## 图标

主标以「经线 + 纬线」表达散落在本地的 Git 仓库被串联、整理的过程：三条竖线是独立仓库，金色曲线是跨仓库的索引与维护关系。

- `public/repoloom.svg`：Web 图标，随系统深浅色偏好自动切换。
- `public/repoloom-dark.svg` / `public/repoloom-light.svg`：固定配色的 SVG 成品。
- `src-tauri/icons/app-icon-dark.svg` / `app-icon-light.svg`：原生图标源文件，按 macOS 824/1024 网格留出透明边距；默认打包浅色版。
- `src-tauri/icons/app-icon-micro.svg` / `app-icon-micro-light.svg`：16 / 32px 简化稿，用于原生图标包的小尺寸层级。

原生图标包默认使用浅色版：`pnpm icons:light` 生成全部平台资源，`pnpm icons:dark` 切换为深色版。运行后 macOS 会监听系统外观并切换 Dock 图标（`NSApplication.applicationIconImage`），Finder / Launchpad 仍使用包内的静态 `.icns`。

上一版图标存档在 `public/repoloom-legacy*.svg` 与 `src-tauri/icons/repoloom-legacy-*.svg`，不参与当前打包。

## 后续规划（GitHub 层）

- 通过 `gh` CLI 与 REST / GraphQL API 建立 GitHub 身份与仓库映射（远端 host/owner/name 已入库，可直接作为主键）。
- 跟踪 release、issue、PR 动态，仓库 star / watch 状态。
- 私密镜像 / 本地跟踪：把仓库克隆到本地或镜像到自己的私有库，不创建公开 fork；不点 GitHub Follow，由 RepoLoom 在本地维护 watchlist。镜像仍须遵守源仓库许可证，最终可见性由 GitHub 规则决定。
- Actions 分钟数、LFS 存储与带宽用量统计，配合本地配额告警。
- 预留多宿主扩展（GitLab / Gitee），远端解析已按 host 泛化。

## Agents & LLMs

| 内容 | Agent | Model |
| --- | --- | --- |
| 项目名称来源 | ChatGPT | — |
| 脚手架，本地基础功能 | 豆包 | Deepseek V4.1 Flash (high) |
| SVG 图标 | Codex | GPT-5.6 Terra (xhigh) |
| 审计 | QwenWork、千问办公 | Qwen4-Max、MiniMax-M3.1-Flash|

## 许可证

RepoLoom 采用 **MIT OR Apache-2.0** 双许可，使用者可选择其中任意一个：

- [`LICENSE-MIT`](LICENSE-MIT)
- [`LICENSE-APACHE`](LICENSE-APACHE)

第三方组件许可见 [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)。

Copyright © 2026 NirvanaCh7。

除非另有说明，提交到本项目的贡献按同一双许可授权。RepoLoom 名称与图标不随代码许可证授予商标使用权。
