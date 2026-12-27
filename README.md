<p align="center">
  <img src="src-tauri/icons/128x128.png" width="96" alt="RepoLoom" />
</p>

<h1 align="center">RepoLoom</h1>

<p align="center">把散落在本地的 Git 仓库，收进一张可检索、可维护的网。</p>

RepoLoom 是一个本地优先的 Git 仓库管理工具，使用 Tauri 2、React、TypeScript 和 SQLite。无需登录即可扫描和检索本地仓库、管理备份、运行轻量 Git 服务，以及在本机收藏 GitHub 仓库。

v0.2.0 新增 [GitHub 工作台](docs/github-workspace.md)，支持隐秘 Star、完整克隆、ZIP 更新审查、独立私有副本、原生 fork 同步、GitHub Star、仓库和事项关注、与我相关的 Issue 和 PR、Actions 运行记录和用量账单。换机时可通过[备份位置的 JSON 清单](docs/backup-locations.md)恢复仓库与多个远端。

## 下载与安装

从 [Releases](https://github.com/NirvanaCh7/RepoLoom/releases) 选择对应平台的文件。请先核对下载来源与发布页的文件摘要。以下说明适用于 v0.2.0。首个版本 v0.1.0 未提供 Windows 免安装版。

- **macOS · Apple Silicon**　选择 `RepoLoom_*_macos-arm64.dmg`，将 `RepoLoom.app` 拖入「应用程序」。应用使用临时签名，尚未做 Developer ID 签名或 Apple 公证。新版 DMG 的 `首次打开.command` 仅检查签名完整性，不修改文件或安全设置。也可用 `codesign --verify --deep --strict /Applications/RepoLoom.app` 验证。临时签名不能证明发布者身份，遇到警告请先停止安装，参阅 [Apple 安全说明](https://support.apple.com/zh-cn/102445)。
- **Windows 10/11 · x64**　需 WebView2。`-setup.exe` 是 NSIS 安装包，`-portable.exe` 可直接运行，不创建开始菜单快捷方式或卸载记录。两者均未做发布者签名。免安装版仍会在用户的应用数据目录中保存索引。

## 功能

- **目录扫描**　递归查找 Git 工作树、关联工作树和以 `.git` 结尾的裸仓库。新增目录和手动扫描最多从监控目录向下找 10 层。启动扫描遇到工作树后再找两层，并在总深度上限内复查已知子库和 `.gitmodules` 声明的已初始化子模块。扫描不会初始化子模块。常规遍历跳过隐藏目录、符号链接及 `node_modules`、`target`、`vendor`、`Library` 等目录。嵌套的监控目录独立扫描，暂停的子目录也不会被父目录扫描。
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
- **备份与 Git 服务**　将本地仓库与备份位置对照，添加 `backup` 远端，批量推送或转换仓库类型。换机时可用[可选的 JSON 清单](docs/backup-locations.md)恢复多个远端。Git 服务仅共享裸仓库。
- **外观**：默认跟随系统深浅色，也可固定浅色 / 深色；首屏在渲染前应用主题，避免浅色模式闪暗。

## GitHub 工作台

从左侧栏进入，或从仓库详情的「远端」进入对应项目。搜索框接受 `owner/repo`、GitHub HTTPS 地址和 SSH 克隆地址。

| 目标 | 操作 |
| --- | --- |
| 仅自己收藏 | 「隐秘 Star」保存本机标签与备注，无需登录或联网。公开 Star 有单独的操作和确认。 |
| 跟进更新 | 「关注动态」添加仓库、Issue 或 PR，选择感兴趣的动态和检查间隔。可静默、标记已读、查看本地副本，或从最新提交进入 ZIP 差异检查。 |
| 查找个人事项 | 连接后在「与我相关」按创建、指派、提及、评论或待审查关系查找事项。默认手动查询，可选定时检查。 |
| 保存一份源码 | 「隐秘 Fork」默认克隆到新目录。也可只下载 ZIP，按提交 SHA 检查更新，比较实际文件后另存新版，保留旧版。 |
| 留一份私有云端副本 | 从克隆记录选择「推到私有仓库」。先在本机准备原始分支和标签，再创建独立私有仓库，关闭并核验 Actions 后推送。全程不创建 GitHub fork。 |
| 管理 GitHub 仓库 | 用 `gh auth login -h github.com` 登录后点击「连接 GitHub」。刷新「我的仓库」和「GitHub Star」，按可见性、fork、归档、本地关联或关注状态筛选。从「Fork 同步」对比并同步已有 fork 的默认分支。 |
| 核对用量 | 「用量与账单」优先查询个人或组织的 GitHub 账单，支持官方 CSV / JSON 报告。Actions 任务时长、当前缓存和产物、本地 LFS 对象分别展示。 |

使用前请阅读[关注范围、访问权限、ZIP 审查及常见错误](docs/github-workspace.md)。隐秘 Fork 不产生平台的 fork 关系。下载、克隆和推送仍会向 GitHub 发出网络请求。

## 隐私与安全

请先了解[安全边界和漏洞报告方式](SECURITY.md)。「设置 → 开源许可与第三方声明」可离线查看组件许可。

- **联网边界**　无遥测。打开工作台读取本机记录。设置定时关注后，应用运行时会按间隔只读检查，退出后停止。其他联网操作由用户发起。关注和已读状态不会同步到 GitHub。GitHub API 请求在 Rust 端执行，令牌不写入 SQLite。隐秘 Star 的标签与备注只保存在本机。
- **数据位置**　macOS 上的数据库位于 `~/Library/Application Support/com.nirvanach7.repoloom/repoloom.db`，使用 SQLite WAL。数据库包含路径、收藏、账号元数据、私有仓库名、关注动态及用量缓存，请妥善保管。「清空本地数据」会丢失隐秘收藏、关注设置、已读状态、克隆快照和 ZIP 版本关联，磁盘上的仓库、ZIP 和 GitHub 远端仍保留。
- **最小权限**：Tauri 能力只开放 `dialog` 与核心 API；生产 CSP 限制脚本为 `'self'`，不加载远程代码。
- **Git 服务边界**　`git://` 没有认证。服务默认只监听 `127.0.0.1` 且只读。非回环地址会向同一网络开放共享的裸仓库，开启写权限还允许推送或改写。两项操作都会要求确认。
- **删除操作**：删除 `.git` 或整个目录前会二次确认，并校验目标位于监控目录内。

## 开发

依赖通过 mise 管理。平台准备和验证步骤见[参与指南](CONTRIBUTING.md)。

```bash
git clone https://github.com/NirvanaCh7/RepoLoom.git
cd RepoLoom
mise install        # node 26 / pnpm 12 / rust 1.98
pnpm install --frozen-lockfile
pnpm tauri dev      # 开发；改 Rust 会重启窗口，先停 dev
```

常用命令：

```bash
pnpm test           # 图标缓存、备份、GitHub、用量、发布说明和构建路径检查
pnpm build          # tsc + vite build
pnpm notices:check  # 核对离线许可与锁文件
pnpm release:notes  # 本地预览提交摘要，不创建 Release
pnpm tauri build    # 只产出 .app（bundle.targets = ["app"]）
pnpm build:dmg      # macOS universal .app + 带首次打开脚本的 dmg
pnpm build:dmg:arm  # macOS arm64 .app + 对应 dmg
pnpm package:dmg    # 复用已有 universal .app，只重新打 dmg
```

Windows 打包需在 Windows 上执行：

```bash
pnpm build:windows  # NSIS x64 安装包
```

Windows 打包和 macOS 制作 DMG 时会检查未压缩的主程序。若仍含本机用户目录，脚本会报错并停止。请勿分发已经生成的未通过检查的文件。构建时的路径映射只在当前进程及其子进程中生效。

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

当前分支的 [CI](.github/workflows/ci.yml) 在 PR 和发布流程调用时运行。普通分支推送不会单独启动 CI。推送新的 `v*` 标签会启动 [Release](.github/workflows/release.yml)。

1. Ubuntu 任务先核对标签版本与 `package.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml`。版本不一致时不启动 macOS 和 Windows 任务。
2. 跨平台 CI 通过后创建草稿。GitHub 自动生成发布说明，前面附上自上一版本以来最近 30 条沿第一父提交收集的非合并提交摘要和安装说明。脚本跳过以 `(#编号)` 结尾的标题，减少与 PR 列表的重复。
3. macOS 和 Windows 并行构建并上传附件。两边成功后才发布。重跑会保留同标签草稿的说明，遇到已发布版本会停止。请使用新的版本号和标签。

本分支生成以下附件。

- `RepoLoom_*_macos-arm64.dmg`
- `RepoLoom_*_macos-arm64.app.tar.gz`
- `RepoLoom_*_x64-setup.exe`
- `RepoLoom_*_x64-portable.exe`

macOS 打包会验证应用架构、版本和签名，校验 DMG，并解压 `.app.tar.gz` 再次验证应用签名。

## 项目结构

```text
src/                     React 前端
  api.ts                 invoke / event 封装
  backup.ts              备份请求、关联状态与跟踪设置
  components/BackupCatalog.tsx  仓库对照、清单预览、换机恢复与转换
  github.ts              工作台类型、搜索、仓库关联与用量统计
  activity.ts            关注目标解析、未读筛选和本地源码匹配
  components/github/     关注动态、收藏、源码管理、差异审查、Actions 和账单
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
  schema/v2.sql          GitHub 工作台表结构
  schema/v3.sql          关注目标、动态和来源关系
  github/                GitHub API、凭据、Git 传输、ZIP 比对、用量和模拟测试
  db/github.rs           工作台的本机数据和账号缓存
  db/activity.rs         更新检查、来源去重和已读状态
  repoicon.rs            仓库图标检测与 128px PNG 转换
  backup.rs              备份远端、目标发现与原子推送
  backup/target.rs       目标检查、归属标记与工作区保护
  backup/catalog.rs      本地索引对照、历史检查与远端关联
  backup/manifest.rs     可选 JSON 清单、差异预览和写入检查
  backup/restore.rs      本地克隆与远端设置恢复
  backup/convert.rs      保留原仓库的双向转换
  server.rs              本地 git daemon 启停与 git:// 克隆地址
  commands.rs            Tauri 命令与事件转发
src-tauri/tests/         索引、分页、迁移、备份与本地 Git 服务集成测试
tests/                   前端逻辑测试
public/theme-init.js     首屏主题预置，避免浅色模式闪暗
```

### 备份位置与 Git 服务

在「备份 → 备份位置」添加本地或已挂载的目录。登记和对照只需读取权限，记录保存在本机。选中位置后，RepoLoom 会把找到的仓库与本地索引对照。写入清单、推送和转换才需要相应的写入权限。

- **本机有开发副本**　「可关联」表示已核对提交关系。点「添加 backup」并确认，只配置本地远端。遇到多个副本或只有同名线索时，展开「待核对」查看详情。
- **换机恢复**　在原设备点「生成清单 → 预览 JSON → 确认写入清单」，将 `repoloom.json` 保存在各仓库的共同上级目录。新设备登记同一目录，点「克隆恢复」。可以只保留 `backup`，也可以选择 `origin`、`upstream`、`private` 等远端，单独指定拉取和推送目标。没有清单也能克隆。
- **切换类型**　在仓库旁选择「转为裸仓库」或「转为带工作区」。转换保留原路径和旧仓库。备份、恢复和转换均不会自动改写清单。

详见[备份位置、清单示例与多远端恢复](docs/backup-locations.md)。

#### 批量备份

前往「批量备份 → 目标类型」选择备份方式。默认的远端名为 `backup`。如果它已用于裸仓库，可为带工作区的目标另取 `backup-files`，两份备份可以放在同一目录。

| 目标类型 | 新建路径 | 使用方式 |
| --- | --- | --- |
| 裸仓库（默认） | `<备份位置>/<仓库名>.git` | 保存 Git 数据，可通过内置 Git 服务共享 |
| 带工作区（非 bare） | `<备份位置>/<仓库名>` | 可以直接浏览文件。目标仓库设置 `receive.denyCurrentBranch=updateInstead`，推送到已检出分支时同步工作区 |

新目标优先使用源仓库的当前分支。空目标首次接收时会对齐默认分支，避免推送成功后没有可浏览的文件。已有提交的目标会保留自己的检出分支。推送到其他分支只更新对应的引用。源仓库无需切换分支，也不会创建名为 `backup` 的分支。

选择「带工作区」后，RepoLoom 在新建或明确接管的目标仓库中设置 `receive.denyCurrentBranch=updateInstead`，写入后会回读检查。若你随后更改了这个值，再次备份会跳过该目标。可在「备份位置」中点击非裸仓库旁的「检查接收设置」，只读查看目标本地配置，也可在终端核对。

```bash
git -C "/Volumes/备份盘/项目名" config --local --get receive.denyCurrentBranch
# 预期输出 updateInstead
```

接管已有目标时会先试推送。实际推送被拒后，会尝试恢复目标原有的接收设置和空仓库的默认分支。源仓库新建的远端会保留，方便核对或重试。

- 默认推送全部本地分支，可改为只推当前分支、附带标签或仅配置远端。分支和所选标签按原名在同一次 `git push --atomic` 中更新。空仓库只配置远端。遇到分叉或同名标签冲突时保留目标历史，不强推或删除目标引用。
- 备份只涵盖所选分支和标签可达的已提交内容。未提交修改、未跟踪文件、stash 和独立的 LFS 对象不在这项备份的范围内。
- 同名远端的读取与推送地址须指向备份位置内的同一个本地目标。备份位置本身就是仓库时，每次只能选择一个本地仓库。目标已标记为其他仓库、工作区有改动或忽略文件可能被覆盖时会跳过，并在结果中说明原因。
- 复用未标记仓库和批量转换都需要显式勾选。批量备份的转换选项只支持将工作区转成裸仓库，按引用创建镜像，将原工作区改名保留为 `.<名称>.worktree-<时间戳>`，再安装新仓库。
- 批量备份时可点「当前仓库完成后停止」。结果分别标出已推送、已是最新、跳过、失败和未处理。若 Git 接收了提交但工作区未同步，会提示核对并保留目标文件。选择「只选未处理」或「只选跳过和失败」后，核对选项、再次确认即可继续。
- 内置 Git 服务只共享启动时列出的裸仓库。新增裸仓库后需重启服务。非裸仓库和它的 `.git` 目录不在共享列表中。

#### 带工作区的备份与中文路径自检

在「环境自检 → 带工作区的备份 · 中文路径」查看本机 Git 的实测结果。自检只在临时目录中创建仓库、提交测试文件并验证推送后的文件内容，完成后清理。更换 Git 后可点击「重新检测」。

- **正常**　原生推送能同步中文路径下的工作区。
- **注意**　若中文路径推送失败、英文路径对照通过且兼容推送成功，使用带工作区的备份时，RepoLoom 会为受影响的非 ASCII 路径设置源仓库本地的 `remote.<远端名>.receivepack`，让 Git 在目标目录内接收推送。不会修改全局配置或覆盖自定义接收命令。若临时目录或英文路径对照也有问题，自检会说明无法确认的原因。
- **异常**　英文路径对照通过，但中文路径两种推送都失败。此时请改用纯英文路径或裸仓库。其他索引功能仍可使用。

完成配置后也可以手动执行 `git push backup <分支名>`。手动推送会使用 Git 自身的检查，跳过 RepoLoom 对目标路径、来源标记和文件冲突的额外检查。

### 数据表

首次打开旧索引时，RepoLoom 在同一事务中顺序执行迁移。版本 1 补齐体积字段并建立最近活跃排序索引，版本 2 增加 GitHub 工作台数据表，版本 3 增加本机关注和动态。迁移失败会回滚，遇到更高版本时会停止打开。

| 表 | 用途 |
| --- | --- |
| `roots` | 监控目录、启停状态、上次扫描时间 |
| `repos` | 仓库索引快照：标识、远端、分支、HEAD、脏文件、ahead/behind、体积、收藏、备注、状态 |
| `scans` | 已完成扫描的时间、目录和新增、更新、缺失数量 |
| `ignored_repos` | 主动移出的仓库路径、原因和时间 |
| `backup_sources` | 备份位置名称、目录（唯一）、登记时间 |
| `settings` | 键值配置，例如首次引导是否完成（`onboarded`） |
| `github_pins` | 本地收藏、标签与备注 |
| `github_cache` | 按账号保存的仓库、Star 和用量缓存，以及独立的本地导入报告 |
| `github_clones`、`github_copies` | 克隆时的分支和标签、独立私有目标及最近同步状态 |
| `github_archives` | ZIP 路径、提交 SHA、文件摘要及最近检查结果 |
| `github_watches` | 本机关注、身份核对、检查间隔、条件请求和错误记录 |
| `github_items`、`github_watch_items` | 最近动态、变化摘要、已读状态及多个来源的关联 |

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

v0.2.0 已覆盖本地仓库和 GitHub 工作台。可以聚合 GitHub 的 Release、Issue、PR 和默认分支最新提交。系统通知和其他平台接入仍在规划中。

## Agents & LLMs

| Agent | Model | 内容 |
| --- | --- | --- |
| ChatGPT | - | 项目名称来源、计划 |
| 豆包 | Deepseek V4.1 Flash 1017 (high) | 脚手架，本地基础功能 |
| Codex | GPT-5.6 Terra (xhigh) | SVG 图标 |
| QwenWork | Qwen4-Max、| 审计 |
| 千问办公| MiniMax-M3.1-Flash| 审计 |
| TraeCN | Coze-2.2-Turbo/Kuka-T (max) | 计划 |
| Codex | GPT-6.3 Astra (max+) | GitHub相关功能 |


## 许可证

RepoLoom 采用 **MIT OR Apache-2.0** 双许可，使用者可选择其中任意一个：

- [`LICENSE-MIT`](LICENSE-MIT)
- [`LICENSE-APACHE`](LICENSE-APACHE)

第三方组件许可见 [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)。

Copyright © 2026 NirvanaCh7。

除非另有说明，提交到本项目的贡献按同一双许可授权。RepoLoom 名称与图标不随代码许可证授予商标使用权。
