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
- Windows：`RepoLoom_*_x64-setup.exe`（NSIS 安装包）、`RepoLoom_*_x64-portable.exe`（免安装单文件版）

macOS 要求 10.15+；Windows 要求 10/11 与 WebView2。

当前发布包**未做 Developer ID 签名与公证**，macOS 首次打开需要清除隔离标记：

1. 把 `RepoLoom.app` 拖入「应用程序」。
2. 双击 DMG 内的 `首次打开.command`。
3. 如果脚本也被 Gatekeeper 拦截，右键选择「打开」，或手动执行：

```bash
xattr -dr com.apple.quarantine /Applications/RepoLoom.app
```

`首次打开.command` 只做这一件事，不会修改仓库或系统配置。

Windows 安装包与免安装版均未签名，SmartScreen 可能提示未知发布者；选择「更多信息 → 仍要运行」即可。免安装版可直接运行，但不会创建开始菜单快捷方式或注册卸载信息。

## 功能

- **目录扫描**　递归查找 Git 工作树（含关联工作树）和以 `.git` 结尾的裸仓库，自动跳过隐藏目录及 `node_modules`、`target`、`vendor`、`Library` 等目录。监控目录重叠时，子目录独立扫描。暂停子目录后，扫描父目录也会跳过它。
- **启动引导**：首次启动可选择扫描常用目录（Documents / Projects / code / src 等，不含个人私有目录），或手动指定一个/多个目录；完成标记写入 SQLite，之后启动自动增量刷新。
- **仓库索引**　扫描时读取分支、HEAD 提交、主远端、领先或落后提交数、改动项数、本地分支数和标签数。关联工作树使用自己的分支和共享远端。HEAD 未变化时复用已索引的提交信息。
- **仓库图标**　仓库接近可视区域时才查找 `icon.*`、`logo.*`、`favicon.*` 等图标，支持仓库根目录、`public`、`assets`、`src-tauri/icons` 和 Xcode 的 `AppIcon.appiconset`。列表和卡片共享缓存，找不到图标时显示首字母。macOS 优先将位图缩为 128px PNG。
- **体积构成**　分别估算检出代码、Git 数据、未跟踪文件和忽略项的体积。列表与详情使用同一次扫描的结果，点击刷新可重新测量。
- **检索与视图**　按名称、路径、主远端或最近提交的标题、作者、SHA 搜索。支持收藏、改动、缺失筛选，以及最近活跃、名称、体积、改动排序。列表与卡片每页显示 100 个仓库，底部可跳页。
- **行内菜单**：收藏、复制路径、文件管理器 / 编辑器 / 终端打开、刷新单个仓库。
- **移出与忽略**：移出索引、删除 `.git` 并移出、删除整个目录；后两者仅允许在监控目录内执行并二次确认。三种移除都会写入忽略名单，之后扫描不再自动加回。
- **仓库详情**：远端列表、全部分支、最近 12 条提交、备注（持久化到 SQLite）、在文件管理器 / 编辑器 / 终端打开。
- **持续维护**　侧栏可取消扫描，正在执行的 Git 命令结束后才会停止。取消后保留上次索引和扫描时间。监控目录离线或读取不完整时会提示，只有完整扫描的目录才会标记缺失仓库。扫描期间可以检索和编辑备注，单仓库刷新、移除和清空数据需要等扫描结束。
- **环境自检**　检测 Git 路径与版本、非裸仓库中文路径推送、提交身份、gh 登录态、git-lfs、系统打开命令、索引目录写入、SQLite 完整性和监控目录读取。
- **备份与 Git 服务**　批量创建裸仓库或带工作区的非裸仓库作为本地备份远端。两种备份都可以克隆恢复，Git 服务仅共享裸仓库。
- **外观**：默认跟随系统深浅色，也可固定浅色 / 深色；首屏在渲染前应用主题，避免浅色模式闪暗。

## 隐私与安全

- **全本地**：没有遥测，不发起业务网络请求，不向任何服务器上传仓库路径、远端、提交、备注或统计数据。
- **数据位置**：`~/Library/Application Support/com.nirvanach7.repoloom/repoloom.db`，SQLite WAL 模式。删除该目录或使用「清空数据」即可移除索引；都不会删除磁盘上的仓库。
- **最小权限**：Tauri 能力只开放 `dialog` 与核心 API；生产 CSP 限制脚本为 `'self'`，不加载远程代码。
- **Git 服务边界**　`git://` 没有认证。服务默认只监听 `127.0.0.1` 且只读。非回环地址会向同一网络开放共享的裸仓库，开启写权限还允许推送或改写。两项操作都会要求确认。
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
pnpm test           # 图标缓存、并发限制、备份请求与确认提示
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
- `RepoLoom_*_x64-portable.exe`

pnpm 与 Cargo 构建缓存分别配置在 Node setup 和 `Swatinem/rust-cache` 中，macOS 两个架构使用独立 cache key。

macOS DMG 内含 `RepoLoom.app`、「应用程序」快捷方式、`首次打开.command` 和 `使用说明.txt`。签名与公证尚未配置，Release 产物仍依赖首次打开脚本清除 quarantine。

## 项目结构

```text
src/                     React 前端
  api.ts                 invoke / event 封装
  backup.ts              备份请求、目标类型与确认提示
  theme.ts               主题解析与应用
  repoIcons.ts           图标缓存、请求复用与并发限制
  components/            Sidebar、Toolbar、RepoTable、RepoDetailPanel、DoctorPanel、Icon
src-tauri/src/
  scanner.rs             目录遍历、重叠目录处理、并行探测、进度与取消
  gitinfo.rs             .git 解析：config 远端、HEAD、git log / status / for-each-ref、体积
  tools.rs               本地工具解析与环境自检
  tools/backup_check.rs  Git 非裸仓库推送和中文路径兼容性检测
  db.rs                  SQLite 迁移、分页检索、扫描事务与统计
  schema/v0.sql          v0.1.0 表结构，供初始化和升级测试使用
  repoicon.rs            仓库图标检测与 128px PNG 转换
  backup.rs              备份远端、原子推送、源关系核对和克隆恢复
  backup/target.rs       目标路径检查、工作区保护与裸仓库转换
  server.rs              本地 git daemon 启停与 git:// 克隆地址
  commands.rs            Tauri 命令与事件转发
src-tauri/tests/         索引、分页、迁移、备份与本地 Git 服务集成测试
tests/                   前端逻辑测试
public/theme-init.js     首屏主题预置，避免浅色模式闪暗
```

### 备份源与 Git 服务

在「备份 → 备份源」添加本地或已挂载的可写目录，再到「批量备份 → 目标类型」选择备份方式。默认的远端名为 `backup`。如果它已用于裸仓库，可为带工作区的目标另取 `backup-files`，两份备份可以放在同一目录。

| 目标类型 | 新建路径 | 使用方式 |
| --- | --- | --- |
| 裸仓库（默认） | `<备份源>/<仓库名>.git` | 保存 Git 数据，可通过内置 Git 服务共享 |
| 带工作区（非 bare） | `<备份源>/<仓库名>` | 可以直接浏览文件。目标仓库设置 `receive.denyCurrentBranch=updateInstead`，推送到已检出分支时同步工作区 |

新目标优先使用源仓库的当前分支。空目标首次接收时会对齐默认分支，避免推送成功后没有可浏览的文件。已有提交的目标会保留自己的检出分支。推送到其他分支只更新对应的引用。源仓库无需切换分支，也不会创建名为 `backup` 的分支。

选择「带工作区」后，RepoLoom 在新建或明确接管的目标仓库中设置 `receive.denyCurrentBranch=updateInstead`，写入后会回读检查。若你随后更改了这个值，再次备份会跳过该目标。可在「备份源」中点击非裸仓库旁的「检查接收设置」，只读查看目标本地配置，也可在终端核对。

```bash
git -C "/Volumes/备份盘/项目名" config --local --get receive.denyCurrentBranch
# 预期输出 updateInstead
```

接管已有目标时会先试推送。实际推送被拒后，会尝试恢复目标原有的接收设置和空仓库的默认分支。源仓库新建的远端会保留，方便核对或重试。

- 默认推送全部本地分支，可改为只推当前分支、附带标签或仅配置远端。分支和所选标签按原名在同一次 `git push --atomic` 中更新。空仓库只配置远端。遇到分叉或同名标签冲突时保留目标历史，不强推或删除目标引用。
- 备份只涵盖所选分支和标签可达的已提交内容。未提交修改、未跟踪文件、stash 和独立的 LFS 对象不在这项备份的范围内。
- 同名远端的读取与推送地址须指向备份源内的同一个本地目标。源目录本身就是仓库时，每次只能选择一个源仓库。目标已标记为其他仓库、工作区有改动或忽略文件可能被覆盖时会跳过，并在结果中说明原因。
- 复用未标记仓库和转换为裸仓库都需要显式勾选。转换仅在裸仓库模式可用，会先在临时目录创建裸仓库，将原工作区改名保留为 `.<名称>.worktree-<时间戳>`，再安装新仓库。
- 批量备份时可点「当前仓库完成后停止」。结果分别标出已推送、已是最新、跳过、失败和未处理。若 Git 接收了提交但工作区未同步，会提示核对并保留目标文件。选择「只选未处理」或「只选跳过和失败」后，核对选项、再次确认即可继续。
- 在「备份源」核对远端关联，点击「克隆」从任一种备份恢复已提交内容。克隆使用 `--no-local` 创建独立副本，遇到同名目录会停止。
- 内置 Git 服务只共享启动时列出的裸仓库。新增裸仓库后需重启服务。非裸仓库和它的 `.git` 目录不在共享列表中。

#### 带工作区的备份与中文路径自检

在「环境自检 → 带工作区的备份 · 中文路径」查看本机 Git 的实测结果。自检只在临时目录中创建仓库、提交测试文件并验证推送后的文件内容，完成后清理。更换 Git 后可点击「重新检测」。

- **正常**　原生推送能同步中文路径下的工作区。
- **注意**　若中文路径推送失败、英文路径对照通过且兼容推送成功，使用带工作区的备份时，RepoLoom 会为受影响的非 ASCII 路径设置源仓库本地的 `remote.<远端名>.receivepack`，让 Git 在目标目录内接收推送。不会修改全局配置或覆盖自定义接收命令。若临时目录或英文路径对照也有问题，自检会说明无法确认的原因。
- **异常**　英文路径对照通过，但中文路径两种推送都失败。此时请改用纯英文路径或裸仓库。其他索引功能仍可使用。

完成配置后也可以手动执行 `git push backup <分支名>`。手动推送会使用 Git 自身的检查，跳过 RepoLoom 对目标路径、来源标记和文件冲突的额外检查。

### 数据表

首次打开旧索引时，RepoLoom 在同一事务中补齐旧版缺少的体积字段、建立最近活跃排序索引并将 `PRAGMA user_version` 设为 1。迁移失败会回滚，遇到更高版本时会停止打开。

| 表 | 用途 |
| --- | --- |
| `roots` | 监控目录、启停状态、上次扫描时间 |
| `repos` | 仓库索引快照：标识、远端、分支、HEAD、脏文件、ahead/behind、体积、收藏、备注、状态 |
| `scans` | 已完成扫描的时间、目录和新增、更新、缺失数量 |
| `ignored_repos` | 主动移出的仓库路径、原因和时间 |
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

## Roadmap

完整的里程碑、验收标准、数据模型演进与风险止损见 [docs/roadmap.md](docs/roadmap.md)。

当前已交付本地仓库索引、备份与轻量 Git 服务；下一阶段是 GitHub 账号接入、远程仓库关联、Private Watch 与 Release / Issue / PR 聚合，之后再进入私有镜像、用量与多平台 Provider。

## Agents & LLMs

| Agent | Model | 内容 |
| --- | --- | --- |
| ChatGPT | - | 项目名称来源、计划 |
| 豆包 | Deepseek V4.1 Flash (high) | 脚手架，本地基础功能 |
| Codex | GPT-5.6 Terra (xhigh) | SVG 图标 |
| QwenWork | Qwen4-Max、| 审计 |
| 千问办公| MiniMax-M3.1-Flash|审计 |
| TraeCN | Kuka-T (max) | 计划 |


## 许可证

RepoLoom 采用 **MIT OR Apache-2.0** 双许可，使用者可选择其中任意一个：

- [`LICENSE-MIT`](LICENSE-MIT)
- [`LICENSE-APACHE`](LICENSE-APACHE)

第三方组件许可见 [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)。

Copyright © 2026 NirvanaCh7。

除非另有说明，提交到本项目的贡献按同一双许可授权。RepoLoom 名称与图标不随代码许可证授予商标使用权。
