# Third-Party Notices

RepoLoom 的发布二进制包含下列第三方组件。除本文件列出的组件外，其余 Rust 与 Node 依赖均使用 MIT、Apache-2.0、BSD、ISC、Zlib、Unicode-3.0 或 Unlicense 等宽松许可。

## Mozilla Public License 2.0 组件

以下组件使用 MPL-2.0。RepoLoom 未修改这些组件的源文件；对应源代码可从下列仓库或 crates.io 获取。

| 组件 | 版本 | 版权/作者 | 源码 |
| --- | --- | --- | --- |
| `cssparser` | 0.38.0 | Simon Sapin `<simon.sapin@exyr.org>` | https://github.com/servo/rust-cssparser |
| `cssparser-macros` | 0.7.1 | Simon Sapin `<simon.sapin@exyr.org>` | https://github.com/servo/rust-cssparser |
| `dtoa-short` | 0.3.5 | Xidorn Quan `<me@upsuper.org>` | https://github.com/upsuper/dtoa-short |
| `option-ext` | 0.2.0 | Simon Ochsenreither `<simon@ochsenreither.de>` | https://github.com/soc/option-ext |
| `selectors` | 0.41.0 | The Servo Project Developers | https://github.com/servo/stylo |

MPL-2.0 是文件级 copyleft：上述组件的源文件仍受 MPL-2.0 约束；RepoLoom 的其余代码仍按 `MIT OR Apache-2.0` 授权。MPL-2.0 全文见 [`licenses/MPL-2.0.txt`](licenses/MPL-2.0.txt)，也可从 https://www.mozilla.org/MPL/2.0/ 获取。

## 获取完整依赖清单

- Rust：`src-tauri/Cargo.lock`
- Node：`pnpm-lock.yaml`

如需与本仓库构建完全一致的第三方源码，请使用对应 lockfile 中的版本，从 crates.io 或 npm 获取。
