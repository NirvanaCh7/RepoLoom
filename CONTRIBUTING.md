# 参与 RepoLoom

提交问题时，请列出操作系统、Git 版本、RepoLoom 的版本或提交号、复现步骤、预期与实际结果。请使用临时目录和虚构项目示例，移除账号、绝对路径、令牌和私有仓库信息。安全问题请按[安全说明](SECURITY.md)私下报告。

## 本地开发

先按 [Tauri 的平台准备说明](https://v2.tauri.app/start/prerequisites/) 安装构建工具。用 `mise install` 获取 [mise.toml](mise.toml) 中的 Node、pnpm、Rust，再在根目录执行以下命令。

```bash
pnpm install --frozen-lockfile
pnpm tauri dev
```

## 提交前验证

```bash
pnpm test
pnpm build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked
```

- 测试用临时目录、回环地址和本地模拟数据。不要在自动测试里使用个人仓库、真实令牌或向 GitHub 写入。修改索引结构时请覆盖旧数据库迁移和失败回滚。
- 变更依赖时提交对应的锁文件。运行 `pnpm notices` 并检查[第三方声明](THIRD_PARTY_NOTICES.md)，然后执行 `pnpm notices:check`、`pnpm audit` 和 `cargo audit --file src-tauri/Cargo.lock`。首次运行可能需要下载其他平台的包和 RustSec 公告库。
- 变更工作流可运行 `actionlint`，用 `pnpm release:notes` 预览本地提交摘要。请勿通过推送正式标签测试发布脚本。

## 提交变更

请在 PR 里说明用户可见的变化、验证过的平台和剩余限制。影响文件删除、远端、凭据或网络访问的变更，请写明失败时保留哪些数据。界面截图请使用虚构示例。提交标题可用 `feat:`、`fix:`、`perf:`、`docs:` 等前缀供发布说明分组。

除非另有说明，提交到本项目的贡献使用与项目相同的 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 双许可。请确保拥有贡献代码、图标及其他材料的相应权限。
