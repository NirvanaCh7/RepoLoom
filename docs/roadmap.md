# RepoLoom Roadmap

- 状态：参考
- 基线：v0.1.0（单提交，本地仓库索引 + 备份 + 轻量 Git 服务）
- 取代：此前的外部计划稿，以及 [README](../README.md) 中的「后续规划（GitHub 层）」列表
- 最后更新：2026-12-26

> **说明：本文件仅供参考，不作为铁律。** 里程碑顺序、范围、技术选型和版本映射都可以根据实际开发进展、外部 API 验证结果和使用反馈调整；它用于减少决策成本和记录当前判断，不构成对功能、排期或发布时间的承诺。偏离本文件时，只需在事后或决策点同步更新对应内容，不需要为了保持一致而牺牲更合理的实现。

本文件是 RepoLoom 当前的路线图基线。它把两条既有路线合成一条执行路径：

1. **已交付的本地路线**：扫描、索引、备份、`git daemon`。
2. **尚未开始的远程路线**：GitHub 接入、私密关注、动态聚合、私有镜像、用量、多平台。

合并后的定位不变：**Local-first、Desktop-first、Multi-provider 的个人 Git 资产控制台**。本地资产是已交付的地基，远程资产与个人关系数据是下一阶段的目标。

---

## 1. 产品定位

RepoLoom 管理三类对象：

| 对象 | 内容 | 当前状态 |
| --- | --- | --- |
| 本地资产 | Git 仓库、分支、提交、远端、体积、备份、本地 Git 服务 | 已交付 |
| 远程资产 | 账号、仓库、Release、Issue、PR、Actions、LFS、用量 | 未开始 |
| 个人关系与数据 | 私密关注、标签、备注、已读、镜像关系、同步游标 | 部分（本地收藏/备注） |

**长期差异化**不是“另一个 Git 客户端”，也不是 GitHub Dashboard 复刻，而是：

- 私密关注：不改动 GitHub 的 Star / Watch / Follow。
- 统一动态：跨账号、跨仓库、跨平台的可过滤时间线。
- 本地与远程的对应：本地仓库、远程仓库、镜像关系三者可追踪。
- 诚实的用量：能拿到就展示真实值，拿不到就明确“未知”，不把未知显示成 0。

**明确不做**：

- 完整 Git 客户端（merge / rebase / conflict 编辑）。
- GitHub 社交操作（自动 Star / Follow / Watch）。
- 把 Issue / PR / Release 复制进 Git 镜像。
- AI 功能、云端同步、团队协作。
- 遥测和远端日志。

---

## 2. 当前基线（v0.1.0）

### 2.1 已交付

- [x] Tauri 2 + React 19 + TypeScript + Vite 工程。
- [x] 目录扫描：递归发现 `.git`、worktree、bare，跳过重目录与隐藏目录。
- [x] 仓库索引：路径、分支、HEAD、远端（host / owner / name）、ahead / behind、脏文件、体积构成、缺失状态。
- [x] 仓库详情：远端、分支、最近提交、备注、图标。
- [x] 收藏、搜索、排序、列表/卡片视图、忽略名单。
- [x] 环境自检覆盖 Git、中文路径的非裸仓库推送、gh、git-lfs、打开命令、存储、SQLite 和监控目录。
- [x] 首次引导与主题（含 macOS Dock 图标跟随系统）。
- [x] 备份支持裸仓库与带工作区的非裸远端、接收设置检查、显式转换、分支与标签推送、中途停止、重新选择未处理项和克隆恢复。
- [x] 本地 `git daemon` 仅共享启动时发现的裸仓库，默认 `127.0.0.1` 只读，push 需显式开启。
- [x] CI（macOS + Windows）、Release 工作流、DMG/NSIS 打包、版本一致性校验。
- [x] CSP、路径删除守卫、双许可、第三方声明。

### 2.2 已知差距与债务

以下进度包含 v0.1.0 之后的开发变更。

| 项 | 现状 | 处理里程碑 |
| --- | --- | --- |
| 远程层 | 无 HTTP、无认证、无 Provider、无账号/关注/事件表 | M1 |
| 分支/标签计数 | 扫描和单仓库刷新均统计实际的本地分支和标签 | M0 已实现 |
| 数据库迁移 | 已引入 `PRAGMA user_version`，当前版本为 1 | M0 已实现 |
| 测试覆盖 | 已覆盖扫描取消、索引迁移、分页、图标缓存、两种备份模式、推送失败和本地 Git 服务生命周期 | M0 |
| 备份语义 | 原子推送全部或当前本地分支及可选标签。完整引用镜像和 LFS 对象备份留待后续扩展 | M3 |
| 后台同步 | 只有前台扫描，无调度器 | M1/M2 |
| 并发模型 | SQLite 单连接，扫描、备份、刷新与移除互斥，Git 探测期间可查询和编辑备注 | M1 |
| 安全文档 | 无 `SECURITY.md` | M0 |
| 发布可信度 | 未签名、未公证；DMG 脚本无 codesign | M0 临时签名，M5 正式签名 |
| 托盘/自动更新/系统通知 | 未实现 | M5 |

### 2.3 技术栈事实

当前实际依赖（不是计划里的目标栈）：

- Rust：`tauri`、`serde`、`serde_json`、`rusqlite`（bundled）、`percent-encoding`、`rayon`、`tauri-plugin-dialog`；macOS 额外使用 `objc2`。
- 前端：React 19、Vite、`@tauri-apps/api`、`@tauri-apps/plugin-dialog`。
- 未引入：Tokio（独立依赖）、Reqwest、SQLx、Keyring、Notify、Tracing、TanStack Router/Query、Tailwind/shadcn、ECharts。
- 目录：根目录平铺，不是 `apps/desktop` monorepo。

这些选择在本地阶段是合理的。远程阶段按需补齐，不做一次性重构。

---

## 3. 路线图总览

### 3.1 执行顺序

```text
Baseline 本地核心（已交付）
    │
    ▼
M0 基线收敛与可信发布
    │
    ▼
M1 远程基础与 GitHub 接入   ← Spike 门禁
    │
    ▼
M2 Private Watch 与 Activity Feed   ← 首个可用远程版本（MVP-2）
    │
    ├──────────────┐
    ▼              ▼
M3 私有镜像与用量   M4 多平台 Provider
    │              │
    └──────┬───────┘
           ▼
M5 发布硬化（签名、更新、托盘、恢复）
```

### 3.2 里程碑表

| 里程碑 | 主题 | 依赖 | 状态 | 目标版本 |
| --- | --- | --- | --- | --- |
| Baseline | 本地仓库索引、备份、Git 服务 | — | 已交付 | v0.1.0 |
| M0 | 基线收敛与可信发布 | Baseline | 进行中 | v0.1.x |
| M1 | 远程基础与 GitHub 接入 | M0 + Spike 门禁 | 未开始 | v0.2.0 |
| M2 | Private Watch 与 Activity Feed | M1 | 未开始 | v0.3.0 |
| M3 | 私有镜像与用量 | M1 / M2 | 未开始 | v0.4.0 |
| M4 | 多平台 Provider | M2 | 未开始 | v0.5.0 |
| M5 | 发布硬化 | M0–M4 | 未开始 | v1.0.0 |

**MVP 重新定义**：

- **MVP-1（已交付）**：本地仓库扫描、索引、详情、备份、`git daemon`。
- **MVP-2（下一目标）**：`gh` 账号导入 + 远程仓库列表/导入 + Private Watch + Release/Issue/PR 聚合 + 本地仓库关联。
- MVP-2 不包含：私有镜像、用量、多平台、AI、云端同步。

---

## 4. 里程碑详情

### M0：基线收敛与可信发布

**目标**：在引入网络、Token 和后台同步之前，把现有本地产品变成可信、可迁移、可测试的基线。

**交付物**

- [x] README 的后续规划已指向本文件。
- [ ] 增加 `docs/architecture.md` 与 `docs/data-model.md`，与代码保持一致。
- [x] 数据库按 `PRAGMA user_version` 顺序迁移，使用 v0.1.0 表结构验证升级与失败回滚。
- [x] 扫描时统计真实分支和标签数，README 已同步。
- [x] 覆盖索引增删改查、迁移、扫描取消、离线目录和重叠目录。
- [x] 覆盖备份转换、工作区保护、推送失败和恢复，以及 Git 服务启动、端口冲突与停止。
- [ ] 新增 `SECURITY.md`：删除 scope、`git daemon` 无认证、未来 Token 存储、漏洞报告渠道。
- [ ] `package-dmg.sh` 增加 ad-hoc codesign，并在 README 说明校验方式。
- [x] CI 在 macOS 和 Windows 上运行索引、迁移、备份及前端逻辑测试。

**验收标准**

- v0.1.0 创建的数据库可以无损升级，`PRAGMA user_version` 正确。
- README 对分支/标签计数、备份语义的描述与 UI 一致。
- DB、备份、daemon 至少各有一个自动化测试；CI 双平台通过。
- `SECURITY.md` 存在，威胁模型覆盖删除与 `git daemon`。
- 打包产物通过 `codesign --verify`（ad-hoc），首次打开说明与实测一致。

**本阶段不做**：正式 Developer ID 签名/公证、网络请求、远程账号。

---

### M1：远程基础与 GitHub 接入

**目标**：建立最小可用的远程数据通路，完成 GitHub 账号、仓库与本地仓库的关联。M1 不产出动态 Feed。

#### M1.0 Spike 门禁（先验证，再开发）

必须先用一个独立验证分支回答以下问题，不通过就调整范围，而不是硬做：

| 验证项 | 要回答的问题 | 不通过时的退路 |
| --- | --- | --- |
| `gh` Token 导入 | `gh auth status --json hosts` 能否稳定发现账号；`gh auth token` 能否按 host/user 取值 | 退回手动 PAT 输入 |
| GitHub App Device Flow | 注册、授权、刷新链路是否可用；安装范围是否覆盖“关注任意公开仓库” | App 后置，`gh` 导入长期作为主路径 |
| REST 增量 | Release / Issue / PR 的 ETag / Last-Modified / 分页是否稳定 | 降低刷新频率或只做 Release |
| Rate Limit 预算 | 100–200 个关注仓库的默认刷新间隔需要多少配额 | 缩小默认关注数量或只同步显式订阅类型 |
| Billing / LFS | 普通个人账号能否取得用量数据 | Usage 降级为本地估算 + 手动导入 |

**门禁通过标准**：至少一条认证路径能稳定列出仓库并读取 Release / Issue / PR；限流预算能覆盖目标仓库规模；Token 不需要落库。

#### M1.1 实现

- [ ] 引入 HTTP/异步依赖：`reqwest`（rustls）+ 必要的异步运行时；所有请求带超时。
- [ ] `security` 模块：`TokenSource` 抽象；`gh` Token 按需获取、不缓存；GitHub App 刷新 Token 只进系统 Keychain。
- [ ] `providers` 模块：`providers/github/`；按能力拆分 trait（仓库、Release、Issue、PR、用量），避免一个“全能力” trait。
- [ ] 数据库新增：`providers`、`accounts`、`repositories`、`repository_links`、`sync_cursors`。
- [ ] 远端 URL 归一化复用 `gitinfo::split_remote_url`，建立本地 `repos` 与远程 `repositories` 的关联；允许一个远程仓库对应多个本地副本。
- [ ] Tauri 命令：导入 `gh` 账号、列出账号、列出/搜索远程仓库、导入、关联/解除关联、刷新。
- [ ] UI：Accounts 与 Repositories 两个页面；出现第二个顶层页面时再引入 TanStack Router；不强制引入 Tailwind。
- [ ] 限流器：按账号令牌桶，读取 `x-ratelimit-remaining` / `x-ratelimit-reset`，403/429 按 `Retry-After` 退避；同账号请求串行排队。
- [ ] ETag / Last-Modified 缓存写入 `sync_cursors`，处理 304。
- [ ] 日志：引入 `tracing`；Authorization、Token、带凭据的 URL 必须脱敏。

**验收标准**

- 能导入 `gh` 账号，列出、搜索、导入远程仓库，并与本地仓库建立关联。
- Token 不出现在 SQLite、日志或前端存储中；App 刷新 Token 只在 Keychain。
- 有 mock HTTP 测试覆盖 ETag / 304 / 429 / 网络错误。
- UI 不直接发网络请求；所有请求在 Rust 侧。
- 单账号失败不影响其他账号。

**本阶段不做**：Activity Feed、Watch、镜像、用量、多平台。

---

### M2：Private Watch 与 Activity Feed

**目标**：在不依赖 GitHub 通知箱的前提下，交付首个有实际使用价值的远程版本。

**交付物**

- [ ] `subscriptions`：订阅类型（Release / Issue / PR / Commit）、优先级、静默、关键词过滤、标签、备注。
- [ ] `activity_events`：统一事件模型；`(provider_id, native_event_id)` 唯一去重；区分“平台原生事件”与“RepoLoom 推导事件”。
- [ ] 同步引擎：
  - 首次添加：回填最近一段有界窗口的 Release / Issue / PR。
  - 增量：按 resource 维护游标、ETag、Last-Modified。
  - 每账号独立队列；退避重试；支持取消；同一资源不并发拉取。
  - Commit 事件只在用户显式订阅时按默认分支轮询，标注为 best-effort。
- [ ] Activity 页面：跨仓库时间线；两级筛选（平台/账号/组织/仓库 + 事件类型）；已读、备注、标签。
- [ ] Watchlist 页面：新增/移除关注、按类型开关、静默、关键词过滤、忽略规则。
- [ ] 本地通知规则先做应用内未读；系统通知放到 M5。

**验收标准**

- 重复同步不产生重复事件。
- 断网后 Feed 仍可读；恢复后继续增量同步。
- 静默、关键词过滤、标签、已读均在本地生效，不修改 GitHub 社交关系。
- 每个账号的同步错误相互隔离，UI 显示最近同步时间与错误。
- 文档明确事件覆盖范围与不完整性，不宣称“完整历史”。

**本阶段不做**：系统通知、镜像、用量、多平台、Webhook（无法为任意公开仓库安装）。

---

### M3：私有镜像与用量

**目标**：补齐“个人资产控制”的另外两块能力，并保持破坏性操作的安全边界。

#### M3.1 私有镜像

- [ ] 创建私有目标仓库（需要写权限；显式确认；先校验目标可见性）。
- [ ] 镜像流程：`git clone --mirror`（或复用本地 bare 备份）→ 添加私有远端 → LFS fetch/push → 推送分支与 tags。
- [ ] 安全默认：不自动 prune、不默认 force；需要 prune 时先展示 ref 差异并二次确认。
- [ ] 上游追踪：领先/落后、最近同步、失败原因、源 URL 与许可证保留。
- [ ] UI 明确区分：Fork / Mirror / Local Clone / Local Backup。

#### M3.2 用量

- [ ] Billing API 适配（仅在 Spike 验证可用时）。
- [ ] 本地 LFS 估算：对象数量、文件大小、版本分布。
- [ ] 手动导入官方账单或用量报告。
- [ ] UI 状态：真实 / 估算 / 无权限 / 不支持 / 数据过期；**未知不能显示为 0**。
- [ ] 图表仅在有用量数据时引入 ECharts。

**验收标准**

- 镜像可创建、可增量同步、失败可恢复；默认操作不删除目标端 ref。
- 用量页面能区分数据来源与可信度；不支持时明确说明。
- 若 Billing/LFS 接口不可用，Usage 降级为本地估算 + 手动导入，不阻塞 M3 其他部分。

**本阶段不做**：复制 Issue / PR / Release 等平台数据到镜像；自动计费告警。

---

### M4：多平台 Provider

**目标**：验证能力驱动架构，而不是为每个平台写一套 UI。

- [ ] GitLab 适配（PAT 或 OAuth；`glab` 仅作可选集成）。
- [ ] Forgejo / Gitea 适配。
- [ ] Codeberg 适配（基于 Forgejo/Gitea）。
- [ ] 能力声明：仓库、Release、Issue、PR/MR、CI、用量分别声明支持情况。
- [ ] 统一模型：MR → PR、Pipeline → CI 事件；平台差异只存在于 Provider。
- [ ] 多平台 Activity、Watchlist、Repositories 复用同一套页面。

**验收标准**

- 至少 GitHub + GitLab 在同一界面可用。
- 不支持的能力在 UI 中隐藏或标注，而不是报错。
- 页面层不出现平台分支判断。

**本阶段不做**：所有平台功能完全对齐。

---

### M5：发布硬化

**目标**：从“能用”变成“可以长期使用”。

- [ ] Developer ID 签名、Hardened Runtime、公证（macOS）；Windows 签名或明确说明。
- [ ] Tauri Updater：签名清单、增量更新、失败回滚说明。
- [ ] 系统托盘、开机自启、系统通知、后台同步策略。
- [ ] 应用数据备份/恢复（SQLite + 设置），导入/导出。
- [ ] 每个版本的数据库迁移测试；网络恢复测试；限流诊断页面。
- [ ] 崩溃与错误只写本地日志，不上传。

**验收标准**

- 签名/公证后的应用首次打开不需要清除 quarantine。
- Updater 可从上一版本升级成功。
- 数据备份/恢复演练通过。
- 从每个已发布版本升级到最新版的迁移测试通过。

---

## 5. 数据模型演进

### 5.1 原则

1. **本地路径不是远程身份**：本地仓库可以换目录、可以有多个副本。
2. **远程仓库身份稳定**：以 `(provider_id, native_id)` 为主键；改名/转移只更新展示字段。
3. **API 数据与用户数据分开**：缓存可以重建，关注、标签、备注、已读不能丢。
4. **Token 不入库**：`gh` Token 按需获取；App 刷新 Token 存系统 Keychain。

### 5.2 目标表

| 表 | 归属 | 关键约束 | 说明 |
| --- | --- | --- | --- |
| `repos`（现有） | 本地 | `path` 唯一 | 视为 LocalRepository，不重命名，避免一次性迁移 |
| `providers` | 远程 | `(kind, base_url)` 唯一 | GitHub / GitLab / Forgejo / Codeberg |
| `accounts` | 远程 | `(provider_id, login)` 唯一 | 认证方式只存类型，不存 Token |
| `repositories` | 远程 | `(provider_id, native_id)` 唯一 | 远程仓库标准身份 |
| `repository_links` | 关系 | `(local_repo_id, repository_id)` 唯一 | 本地与远程多对多；`is_primary` 标记主关联 |
| `subscriptions` | 用户 | `(account_id, repository_id)` 唯一 | 关注类型、优先级、静默、过滤、标签 |
| `activity_events` | 缓存 | `(provider_id, native_event_id)` 唯一 | 推导事件使用 `derived:` 前缀 |
| `sync_cursors` | 缓存 | `(account_id, repository_id, resource)` 唯一 | ETag、Last-Modified、游标、上次同步 |
| `mirrors` | 用户 | `(source_repository_id, dest_repository_id)` 唯一 | 上游、目标、状态、最近同步 |
| `usage_snapshots` | 缓存 | `(account_id, kind, captured_at)` | 真实/估算/手动导入来源标记 |

### 5.3 迁移策略

- 使用 `PRAGMA user_version` 做顺序迁移，每个版本一个不可变步骤。
- 现有 `repos` 表保持不动；新增远程表，通过 `repository_links` 关联。
- 从 v0.1.0 数据库升级的夹具纳入 CI。
- 每个迁移在事务中执行；失败不留下半迁移状态。

---

## 6. 技术决策记录

| 编号 | 决策 | 理由 |
| --- | --- | --- |
| D1 | Local-first，SQLite 是事实来源 | 用户数据不能因平台 API 故障丢失 |
| D2 | 优先系统 Git CLI，不引入 libgit2 | 沿用 SSH、credential helper、hooks、LFS 环境 |
| D3 | 现阶段保留 `rusqlite`，不切 SQLx | 当前规模足够；同步层需要时增加写入线程/连接池即可 |
| D4 | 认证先 `gh` 导入，GitHub App 后置 | 降低上手摩擦；App 需注册、安装、权限验证 |
| D5 | 远程身份与本地路径分离 | 支持改名、转移、多副本、多账号 |
| D6 | API 缓存与用户数据分表 | 缓存可重建，个人关系不可丢 |
| D7 | Provider 按能力拆 trait，不做全能力接口 | 避免空实现和平台判断泄漏到 UI |
| D8 | 默认只读，破坏性操作二次确认 | 镜像、删除、push 都不可逆 |
| D9 | 无遥测；Token 不入库、不进日志 | 隐私是产品承诺 |
| D10 | 第二个顶层页面出现时再引入 Router | 当前单页足够，避免过度工程 |
| D11 | 版本化迁移用 `PRAGMA user_version` | 轻量、可测试、无需新依赖 |
| D12 | M1/M2 只在前台运行同步；托盘/自启后置 M5 | 明确能力边界，不假装后台常驻 |

---

## 7. 风险与止损

| 编号 | 风险 | 触发信号 | 缓解 | 止损 |
| --- | --- | --- | --- | --- |
| R1 | GitHub App 安装/权限不覆盖公开仓库关注 | Spike 无法用 App Token 读取目标仓库 | 以 `gh` 导入为主路径 | App 永久后置 |
| R2 | Rate Limit 不足 | 目标仓库规模下刷新预算超限 | ETag、串行队列、自适应间隔 | 缩减为仅 Release 或降低默认关注数 |
| R3 | Events API 丢失/不完整 | 事件缺失、分页受限 | 以仓库维度接口为主，标注覆盖范围 | 不宣称完整历史 |
| R4 | Billing/LFS 不可用 | 接口 403/404 或数据缺失 | 本地估算 + 手动导入 | Usage 移出 MVP |
| R5 | `push --mirror` 删除目标端 ref | 目标 ref 差异非空 | 默认不 prune、不 force，先预览 | 禁用自动同步，只保留手动 |
| R6 | Token 泄漏 | 日志/数据库出现 Token | Keychain、脱敏、测试扫描 | 阻断发布 |
| R7 | 迁移损坏用户数据 | 升级失败或数据不一致 | 事务迁移、备份、夹具测试 | 回滚并保留备份 |
| R8 | 扫描成本过高 | 大仓库/大目录扫描超时 | 深度限制、裁剪目录、懒加载 | 降低默认深度 |
| R9 | 范围蔓延 | 里程碑外功能持续进入开发 | 评估价值与成本，必要时更新路线图或移入 Backlog | 暂缓非核心功能 |
| R10 | 未签名应用被 Gatekeeper 拦截 | 用户报告“应用已损坏” | M0 ad-hoc 签名，M5 正式签名 | 发布说明明确处置步骤 |

---

## 8. 工程约定

### 8.1 模块落点

保持当前平铺结构，按需增加模块，不引入 monorepo：

```text
src-tauri/src/
  providers/
    github/
    gitlab/
    forgejo/
  sync/
  activity/
  mirror/
  usage/
  security/
  migrations/
```

- Tauri 命令保持薄；业务逻辑放模块。
- 外部命令一律参数数组启动，不经过 shell。
- SQL 只出现在 `db` 或对应模块，不散落在命令层。
- 前端 `api.ts` 统一封装 `invoke`，组件不直接调用。

### 8.2 测试

- 纯函数：URL 归一化、事件归一化、能力选择。
- 集成：迁移夹具、同步去重、限流退避、备份失败、daemon 生命周期。
- HTTP 使用 mock server，CI 不访问真实 GitHub。
- 前端用 `pnpm test` 运行 Node 内置测试，`pnpm build` 检查类型并构建。

### 8.3 文档

- 里程碑变更时更新本文件。
- `docs/architecture.md` 记录模块边界与数据流。
- `docs/data-model.md` 记录表、约束与迁移。
- README 只保留面向用户的功能说明与本文链接。

---

## 9. 版本映射

| 版本 | 内容 |
| --- | --- |
| v0.1.x | M0：迁移、测试、安全文档、临时签名 |
| v0.2.0 | M1：`gh` 导入、远程仓库、本地关联 |
| v0.3.0 | M2：Private Watch、Activity Feed（MVP-2） |
| v0.4.0 | M3：私有镜像、用量 |
| v0.5.0 | M4：GitLab / Forgejo / Codeberg |
| v1.0.0 | M5：签名、公证、更新、托盘、备份恢复 |

---

## 附录：两条路线的合并说明

### 保留自原计划

- 产品定位、三类资产、五条工程原则。
- Provider 能力驱动、Git 操作走系统 CLI。
- Private Watch、Private Mirror、Usage、多平台顺序。
- 远程 Repository 与 Subscription 分离、API 数据与用户数据分离。

### 保留自 README

- 本地扫描、索引、备份、`git daemon` 是已交付的一等能力，不是临时脚手架。
- GitHub 层作为下一阶段，而不是推翻现有产品。
- 多宿主预留（GitLab / Gitee）合并为 M4 的 GitLab / Forgejo / Codeberg。

### 相对原计划的调整

- 认证顺序：`gh` 导入优先，GitHub App 经 Spike 后再定。
- 镜像安全：不使用无保护的 `push --mirror` 作为默认路径。
- 数据库：保留 `rusqlite`，不强制 SQLx。
- 目录：保持平铺，不引入 `apps/desktop`。
- Usage：可降级为估算 + 手动导入，不阻塞主线。
- MVP：拆成已交付的 MVP-1 与下一目标 MVP-2。

### 移入 Backlog / 暂缓

- AI 功能、云端同步、团队协作。
- 完整 Git 客户端操作。
- GitHub 社交操作自动化。
- 为任意公开仓库安装 Webhook。
- 以 GitHub Notifications API 作为主通知入口。
- 把 Issue / PR / Release 复制进 Git 镜像。
