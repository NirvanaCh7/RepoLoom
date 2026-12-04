# GitHub API 限流与查询限制

- 核对日期：2026-12-03
- 适用范围：GitHub.com 的 REST API 与 GraphQL API；不展开 GitHub Enterprise Server 的实例级配置
- REST 文档版本：`2026-03-10`
- 依据：GitHub 官方文档为主，GitHub Enterprise 更新公告与 Microsoft 文档作交叉核对；文末附来源和本机实测记录

## 1. 结论速览

- `gh` 没有独立的 API 配额。它使用当前主机、当前账号的 Token，限额按该 Token 对应的用户、GitHub App 安装或 Actions 仓库等主体计算。[cite:7][cite:8]
- 匿名 REST 主限额是 **60 次/小时/IP**；普通认证用户通常是 **5,000 次/小时**。[cite:1]
- REST 与 GraphQL 的**主限额分开计算**：普通用户的 GraphQL 通常是 **5,000 points/小时**，不是 5,000 次请求/小时。[cite:2]
- Search API 有独立的分钟级限额；即使 `core` 还有很多余额，搜索仍可能被限流。[cite:3][cite:4]
- 次级限流看并发、每分钟点数、CPU 时间、内容创建频率等；**100 并发是上限，不是推荐值**。官方建议串行队列，写操作之间至少间隔 1 秒。[cite:1][cite:5]
- 同一个用户的多个 PAT 不会得到多份独立的个人额度；PAT、OAuth 用户 Token、GitHub App 用户 Token 的用量通常合并计算。GitHub App 安装 Token 是另一类安装级额度。[cite:1][cite:4]
- `GET /rate_limit` 不消耗 REST 主额度，但**可能计入次级限流**；官方更建议直接读取响应头。[cite:1][cite:4]
- GraphQL 超限不一定返回非 2xx：主限额超限时 HTTP 状态仍可能是 `200`，错误在响应体中。[cite:2]

## 2. REST API 主限额

主限额按小时窗口计算。除 Search、LFS 等独立桶外，普通 REST 请求通常计入 `core` 资源。[cite:1][cite:4]

| 认证 / 调用主体 | 官方主限额 | 关键条件 |
| --- | --- | --- |
| 未认证请求 | 60 次/小时/IP | 只能获取公开数据；按来源 IP 关联，不按用户或应用计算 |
| PAT、OAuth 用户 Token、GitHub App 用户 Token | 通常 5,000 次/小时/用户 | 代同一用户发出的请求通常共享个人额度 |
| GitHub App 安装 Token，非 Enterprise Cloud 组织 | 最低 5,000 次/小时/安装 | 仓库数、组织用户数超过 20 后可按规则增加，上限 12,500 次/小时 |
| GitHub App 安装 Token，Enterprise Cloud 组织 | 15,000 次/小时/安装 | 适用于安装在 Enterprise Cloud 组织的 App |
| OAuth App 使用 client ID + client secret 获取公开数据 | 5,000 次/小时/App | App 由 Enterprise Cloud 组织拥有时为 15,000 次/小时 |
| Actions 内置 `GITHUB_TOKEN` | 1,000 次/小时/仓库 | 访问属于 GitHub Enterprise Cloud 账号的资源时为 15,000 次/小时/仓库 |
| Git LFS API | 未认证 300 次/分钟；认证 3,000 次/分钟 | 独立的 LFS 限流桶，不是普通 `core` 的 5,000 次/小时 |

补充说明：

1. **Enterprise Cloud 的 15,000 不是所有认证方式的通用值。** PAT 不因为企业订阅就自动提高到 15,000；提高额度主要适用于符合条件的 GitHub App、OAuth App 和 Actions 场景，且 Actions 的 15,000 有资源归属条件。[cite:1][cite:13]
2. 官方给出的共享额度示例：上限 15,000 的 App 代用户发出 10,000 次请求后，该用户的 5,000 次 PAT 预算也会耗尽，即使 App 自身还剩 5,000 次。不同认证方式不能简单理解成可累加的独立池。[cite:1]
3. GitHub App 安装量扩容的具体计数条件以官方原文为准；不能简单用“仓库数 × 50”估算所有安装的额度。[cite:1]
4. Git LFS Batch API 默认每个请求最多处理 100 个 LFS 对象，因此“请求数”和“对象数”不能混为一谈。[cite:1]

## 3. GraphQL API 主限额

GraphQL 使用 **points**，额度和计算方式都独立于 REST `core`。[cite:2]

| 认证 / 调用主体 | 官方主限额 |
| --- | --- |
| 用户，包括 PAT 以及 App 代用户发起的请求 | 5,000 points/小时/用户 |
| Enterprise Cloud 组织拥有的 GitHub App 代用户请求 | 10,000 points/小时 |
| Enterprise Cloud 组织拥有或批准的 OAuth App 代成员请求 | 10,000 points/小时，且用户须为该组织成员 |
| 非 Enterprise Cloud 组织的 GitHub App 安装 Token | 5,000 points/小时/安装起步，可按仓库和用户数增加，上限 12,500 |
| Enterprise Cloud 组织的 GitHub App 安装 Token | 10,000 points/小时/安装 |
| OAuth App 使用 client ID + client secret 获取公开数据 | 5,000 points/小时；Enterprise Cloud 组织拥有的 App 为 10,000 |
| Actions `GITHUB_TOKEN` | 1,000 points/小时/仓库；访问属于 GitHub.com 企业账号的资源时为 15,000 points/小时/仓库 |

### 3.1 匿名访问

官方认证指南列出的方式是 PAT、GitHub App 和 OAuth App，没有提供类似匿名 REST 的 60 次/小时 GraphQL 档位。[cite:11]

本机于 2026-12-03 不带 `Authorization` 调用 `POST https://api.github.com/graphql`，当前出口 IP 返回：

- HTTP `403`
- `x-ratelimit-limit: 0`
- `x-ratelimit-remaining: 0`
- `x-ratelimit-resource: graphql`

该实测只代表当时的网络出口和响应，不用于推断所有匿名请求的统一状态码。实现上应始终携带 Token，并分别处理认证失败与限流，不要假设存在匿名 GraphQL 免费池。

### 3.2 GraphQL 查询成本

主限额的 point 成本不是简单的“一次请求 1 point”。官方粗略估算方法是：[cite:2]

1. 汇总满足每个唯一 connection 所需的请求数，假设每个请求都取到 `first` 或 `last` 的上限。
2. 将总数除以 100 并四舍五入，得到近似 point 值。
3. 单次调用最低消耗 1 point。

实际查询成本可以通过 `rateLimit { cost }` 查询。官方同时说明，计算公式和限额未来可能变化。[cite:2]

### 3.3 节点、超时和其他资源限制

除小时 points 外，GraphQL 还存在查询结构限制：[cite:2]

- connection 必须提供 `first` 或 `last`，取值必须在 `1` 到 `100` 之间。
- 单次请求最多请求 **500,000 个节点**。
- GitHub 处理请求超过约 **10 秒**时可能终止请求，返回 `502` 或 `504`；官方保留调整超时时间的权利。
- 发生超时后，下一小时可能被扣除额外的主限额 points。
- 过深嵌套、一次请求大量对象、同时使用多个大分页参数等，可能触发其他资源限制；响应可能是部分数据加错误，而不是完整成功。

## 4. Search API 的独立限流

Search 使用单独的资源桶。`search` 不包含代码搜索，`code_search` 单独表示代码搜索；二者都不等同于 `core`。这里的 30/10 次每分钟是 **REST Search 端点**的规则；GraphQL 的 `search` 查询使用 GraphQL 主限额和查询资源限制，不消耗 REST 的 `search` 桶。[cite:2][cite:3][cite:4]

| 搜索类型 | 已认证 | 未认证 |
| --- | --- | --- |
| 除 Search code 外的搜索端点 | 30 次/分钟 | 10 次/分钟 |
| Search code | 10 次/分钟，且必须认证 | 不可用 |

补充规则：[cite:3][cite:12]

- 每次搜索最多返回 **1,000 条结果**。
- 搜索端点的 `per_page` 通常最多 **100 条**，具体以对应端点文档为准；翻页本身也会产生请求并消耗搜索限额。
- 其他 REST 列表端点的 `per_page` 上限和默认值同样以具体端点为准，不能统一假设为 100。
- Search 的独立分钟限额不代表搜索请求不受次级限流约束。

## 5. Secondary Rate Limit（次级限流）

次级限流用于防止突发、滥用和过高计算负载。即使小时主额度没有用完，也可能触发。[cite:1][cite:2]

| 限制维度 | 官方列出的一般阈值 |
| --- | --- |
| 并发请求 | 最多 100 个，REST 与 GraphQL **共享**该并发上限 |
| 单端点每分钟点数 | REST 端点最多 900 points/分钟；GraphQL endpoint 最多 2,000 points/分钟 |
| CPU 时间 | 每 60 秒真实时间最多约 90 秒 CPU 时间，其中 GraphQL 最多 60 秒 |
| 高计算量请求 | 短时间内消耗过多计算资源可能被限制，没有完全公开的阈值 |
| 内容创建 | 一般最多 80 次/分钟、500 次/小时；部分端点更低，且包括 Web 界面操作 |
| OAuth access token 请求 | GitHub App 与 OAuth App 一般最多 2,000 次/小时 |

次级限流的点数与 GraphQL 主限额的 points **是两套计算**：[cite:1]

| 请求类型 | 次级限流点数 |
| --- | ---: |
| 无 mutation 的 GraphQL 请求 | 1 |
| 带 mutation 的 GraphQL 请求 | 5 |
| 大多数 REST `GET`、`HEAD`、`OPTIONS` | 1 |
| 大多数 REST `POST`、`PATCH`、`PUT`、`DELETE` | 5 |

部分 REST 端点有不公开的不同成本。官方还明确说明：

- 次级限流可能不经通知就调整。
- 可能因未公开原因触发。
- **没有查询次级限流剩余量的接口**，只能根据响应和退避策略处理。[cite:1][cite:14]

## 6. 查询自己的实时额度

### 6.1 使用 `gh`

先检查登录账号和主机：

```bash
gh auth status
```

查看完整额度响应：

```bash
gh api rate_limit
```

只看常用资源：

```bash
gh api rate_limit --jq '.resources | {
  core: (.core | {limit, remaining, used, reset}),
  search: (.search | {limit, remaining, used, reset}),
  code_search: (.code_search | {limit, remaining, used, reset}),
  graphql: (.graphql | {limit, remaining, used, reset})
}'
```

输出结构类似下面，数字仅为字段示例，不是实时额度：

```json
{
  "core": {
    "limit": 5000,
    "remaining": 4980,
    "used": 20,
    "reset": 1796318348
  },
  "search": {
    "limit": 30,
    "remaining": 28,
    "used": 2,
    "reset": 1796314876
  },
  "code_search": {
    "limit": 10,
    "remaining": 10,
    "used": 0,
    "reset": 1796314876
  },
  "graphql": {
    "limit": 5000,
    "remaining": 4990,
    "used": 10,
    "reset": 1796316691
  }
}
```

如需按主机或账号取 Token，可使用 `gh auth token`：[cite:9]

```bash
gh auth token --hostname github.com --user <login>
```

注意：`gh api` 本身要求先认证，即使 `curl` 可以匿名调用部分 REST 端点。[cite:10] 同一个 `gh` 命令也没有绕过 GitHub 限流的特殊通道。[cite:7]

### 6.2 使用 REST 响应头

普通 API 响应通常带以下头部；GraphQL 响应也使用同名头部，但数值单位是 points。[cite:1][cite:2]

| 响应头 | 含义 |
| --- | --- |
| `x-ratelimit-limit` | 当前窗口的总额度 |
| `x-ratelimit-remaining` | 当前窗口剩余额度 |
| `x-ratelimit-used` | 已使用额度 |
| `x-ratelimit-reset` | 窗口重置时间，UTC epoch 秒 |
| `x-ratelimit-resource` | 本次请求计入的资源，如 `core`、`search`、`graphql` |

`GET /rate_limit` 会返回 `resources` 分类，除上述四项外，还可能包含 `integration_manifest`、`dependency_snapshots`、`code_scanning_upload`、`actions_runner_registration` 等资源。[cite:4]

该接口不消耗主额度，但不是“无限免费轮询”：它仍可能计入次级限流。官方建议优先使用普通响应头，而不是为了查额度额外调用 API；如果 `/rate_limit` 的结果与实际响应头不一致，以响应头为准。[cite:1][cite:4]

使用 fine-grained Token 调用该端点不需要额外权限；只请求公共资源时也可以不认证。旧的 `rate` 对象正在停用，新代码应读取 `core`，二者在过渡期内包含相同信息。[cite:4]

### 6.3 使用 GraphQL 查询

```bash
gh api graphql -f query='
query {
  rateLimit {
    limit
    remaining
    used
    resetAt
    cost
  }
}'
```

其中 `cost` 是本次查询的 point 成本，`limit`、`remaining`、`used` 对应当前 GraphQL 主额度。[cite:2]

**时间格式差异：**REST 的 `reset` 是 Unix epoch 秒；GraphQL 查询中的 `resetAt` 在 schema 里是 `DateTime`，实测返回 ISO 8601 字符串，例如 `2026-12-03T17:21:52Z`。官方 GraphQL 字段表有一处把 `resetAt` 描述为 UTC epoch 秒，与 schema 类型及实测不一致。客户端应优先按 ISO 8601 解析，并对数值形式做兼容，不要把两种格式混用。

## 7. 超限表现与重试规则

| 场景 | HTTP / 响应表现 | 处理依据 |
| --- | --- | --- |
| REST 主限额耗尽 | `403` 或 `429`，且 `x-ratelimit-remaining: 0` | 等到 `x-ratelimit-reset` 后再试 |
| GraphQL 主限额耗尽 | HTTP 仍可能为 `200`，响应含错误，且 `x-ratelimit-remaining: 0` | 检查响应体错误与额度头，等到 reset |
| REST 次级限流 | `403` 或 `429`，错误信息说明 secondary rate limit | 按 `Retry-After`、reset 或至少 1 分钟等待处理 |
| GraphQL 次级限流 | HTTP `200` 或 `403`，响应含次级限流错误 | 同上，并检查 GraphQL `errors`，不能只看状态码 |

官方给出的等待顺序是：[cite:1][cite:5][cite:6]

1. 如果存在 `retry-after`，等待其指定的秒数。
2. 如果 `x-ratelimit-remaining` 为 `0`，等到 `x-ratelimit-reset`；该值是 UTC epoch 秒。
3. 否则至少等待 1 分钟再重试。
4. 如果仍因次级限流失败，逐次指数增加等待时间，并在设定次数后停止并报错。

持续强行请求可能导致集成被封禁。另一个容易误判的点是：**`403` 不一定是限流**。如果没有 `retry-after`，剩余额度不为 0，消息也没有 rate limit 相关内容，应优先检查 Token 权限、资源归属和仓库可见性，而不是盲目重试。[cite:14]

## 8. 降低额度消耗的官方做法

### 8.1 REST 轮询与缓存

- 使用已认证的条件请求，保存首次响应的 `ETag` 或 `Last-Modified`，后续发送 `If-None-Match` 或 `If-Modified-Since`。
- 正确携带 `Authorization` 的条件请求如果返回 `304 Not Modified`，**不消耗 REST 主额度**；这不等于没有发出请求，也不能保证不受次级限流约束。[cite:5]
- 保持同一资源的请求参数、分页大小、筛选条件和排序稳定，以提高 `304` 命中率。
- 只请求需要的数据；避免为了判断是否有变化而反复拉取大型完整列表。
- 能使用 Webhook 时优先用事件替代轮询；无法接收 Webhook 时再进行有节制的条件轮询。若响应包含 `x-poll-interval`，同一端点的轮询间隔不应小于该值。[cite:5]
- 不要持续重复请求明确的 `404`、校验错误或其他不会因重试自动恢复的 `4xx`。[cite:5]

### 8.2 并发与写操作

- 100 并发只是硬性上限；官方最佳实践是**串行请求或使用队列**，避免突发并发。[cite:5]
- 大量 `POST`、`PATCH`、`PUT`、`DELETE` 时，每次写操作之间至少等待 1 秒。[cite:2][cite:5]
- 搜索接口单独做分钟级节流，不能只根据 `core.remaining` 决定搜索频率。[cite:3]

### 8.3 GraphQL 查询

- 合并有关联的数据，减少多次 REST 往返，但要按 points 而不是请求数估算成本。
- 减小 `first` / `last`，使用游标分页，降低嵌套深度，只选择需要的字段。
- 拆分过大的查询，避免一次请求成千上万个对象或同时展开多个深层 connection。[cite:2]

### 8.4 多 Token 与多账号

- 同一用户的多个 PAT 共享个人额度，不能通过增加 Token 数量横向放大。[cite:1]
- 多账号、多个 GitHub App 安装是否具有独立额度，取决于对应的用户或安装主体；不能把“多一个 Token”一律视为多一份 `5,000`。[cite:1]
- 因此，不能只按 Token 字符串判断额度是否独立；用户 Token 应按用户、安装 Token 应按安装主体理解其额度归属。

## 9. 分页与搜索的计数提醒

- REST 每翻一页通常就是一次独立请求，并分别计入对应资源桶；不能把“一个仓库的 Issue 列表”固定估算成一次请求。[cite:12]
- 应根据 `Link` 头中的 `rel="next"` 翻页，而不是手写猜测 URL。[cite:5][cite:12]
- GraphQL 使用 cursor 分页，每个分页请求都会产生自己的 point 成本；单次查询合并多个 connection 也可能显著增加成本。[cite:2]
- 搜索结果有 1,000 条上限，因此“翻到最后一页”不保证能取得全部匹配结果。[cite:3]

## 10. 本机查证记录

2026-12-03 使用 `gh 2.97.0` 验证：

- `gh auth status` 能正常显示 github.com 账号及认证状态；本文不记录账号、Token 或 scope 明细。
- `gh api rate_limit --jq '.resources | {core, search, code_search, graphql}'` 正常返回四个资源桶，且每个桶包含 `limit`、`remaining`、`used`、`reset`。
- `gh api graphql` 查询 `rateLimit { limit remaining used resetAt cost }` 成功；`cost` 返回整数，`resetAt` 返回 ISO 8601 字符串。
- 通过 GraphQL introspection 查询 `__type(name: "RateLimit")`，确认 `resetAt` 的字段类型为 `DateTime!`，`cost`、`limit`、`remaining`、`used` 为 `Int!`。
- 匿名 GraphQL POST 在当前出口 IP 收到 403，响应头显示 GraphQL 限额为 0，见第 3.1 节。

实时剩余额度会随账号、时间和其他客户端的共用情况变化，不应把某次实测的 `remaining` 写成长期固定值。

## Sources

<a id="cite-1"></a>
[cite:1] GitHub Docs — Rate limits for the REST API（主限额、LFS、Actions、次级限流、响应头与退避）：https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api?apiVersion=2026-03-10

<a id="cite-2"></a>
[cite:2] GitHub Docs — Rate limits and query limits for the GraphQL API（points、Actions、节点、超时、次级限流与优化）：https://docs.github.com/en/graphql/overview/rate-limits-and-query-limits-for-the-graphql-api

<a id="cite-3"></a>
[cite:3] GitHub Docs — REST API endpoints for search（搜索限额、认证要求、1,000 条结果与每页数量）：https://docs.github.com/en/rest/search/search?apiVersion=2026-03-10

<a id="cite-4"></a>
[cite:4] GitHub Docs — REST API endpoints for rate limits（`core`、`search`、`code_search`、`graphql` 等资源分类）：https://docs.github.com/en/rest/rate-limit/rate-limit?apiVersion=2026-03-10

<a id="cite-5"></a>
[cite:5] GitHub Docs — Best practices for using the REST API（串行队列、写操作间隔、条件请求、轮询与重试）：https://docs.github.com/en/rest/using-the-rest-api/best-practices-for-using-the-rest-api?apiVersion=2026-03-10

<a id="cite-6"></a>
[cite:6] GitHub Docs — Troubleshooting the REST API（403/429 与 rate limit 错误处理）：https://docs.github.com/en/rest/using-the-rest-api/troubleshooting-the-rest-api?apiVersion=2026-03-10

<a id="cite-7"></a>
[cite:7] GitHub CLI Manual — `gh api`：https://cli.github.com/manual/gh_api

<a id="cite-8"></a>
[cite:8] GitHub CLI Manual — `gh auth status`：https://cli.github.com/manual/gh_auth_status

<a id="cite-9"></a>
[cite:9] GitHub CLI Manual — `gh auth token`：https://cli.github.com/manual/gh_auth_token

<a id="cite-10"></a>
[cite:10] GitHub Docs — Getting started with the REST API（匿名 REST 与 `gh api` 认证要求）：https://docs.github.com/en/rest/using-the-rest-api/getting-started-with-the-rest-api?apiVersion=2026-03-10

<a id="cite-11"></a>
[cite:11] GitHub Docs — Forming calls with GraphQL（认证方式、endpoint 与 POST 调用）：https://docs.github.com/en/graphql/guides/forming-calls-with-graphql

<a id="cite-12"></a>
[cite:12] GitHub Docs — Using pagination in the REST API（Link 头、分页与 `per_page`）：https://docs.github.com/en/rest/using-the-rest-api/using-pagination-in-the-rest-api?apiVersion=2026-03-10

<a id="cite-13"></a>
[cite:13] GitHub Blog — Increase to API Limits in GitHub Enterprise subscriptions（Enterprise 提高限额的适用范围及 PAT 例外）：https://github.blog/changelog/2020-07-27-increase-to-api-limits-in-github-enterprise-subscriptions/

<a id="cite-14"></a>
[cite:14] Microsoft Learn — GitHub API rate limit exceeded: what it means and how to handle it（主/次级限流、响应头、403 区分与退避的交叉核对）：https://learn.microsoft.com/en-us/microsoft-cloud/dev/dev-proxy/concepts/github-api-rate-limit-exceeded
