# 第三方组件声明

RepoLoom 自有代码采用 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE)。第三方组件保留各自的许可和版权。打开「设置 → 开源许可与第三方声明」可离线搜索项目许可、组件版本、来源地址与授权文本。Windows 免安装版也内置这些内容。

[组件索引](licenses/dependencies.json) 覆盖 [Cargo.lock](src-tauri/Cargo.lock) 的外部 Rust 包和 [pnpm-lock.yaml](pnpm-lock.yaml) 的前端生产依赖，包括构建期和其他平台的 Rust 包。每个平台只会用到其中一部分。索引的 `license` 记录包声明的许可表达式，`refs` 对应[许可文本](licenses/texts.json)中的键。多个备选许可下可只随附其中一个选项。某些依赖还包含独立授权的第三方代码或数据，例如 AWS-LC、ring 和 webpki-root-certs。

## MPL-2.0 源代码

以下组件的源文件保持原样，按 [Mozilla Public License 2.0](licenses/MPL-2.0.txt) 提供。可通过下列链接取得与本版一致的源码包。

| 组件 | 作者 | 对应版本源码 |
| --- | --- | --- |
| cssparser | Simon Sapin | [0.38.0](https://crates.io/api/v1/crates/cssparser/0.38.0/download) |
| cssparser-macros | Simon Sapin | [0.7.1](https://crates.io/api/v1/crates/cssparser-macros/0.7.1/download) |
| dtoa-short | Xidorn Quan | [0.3.5](https://crates.io/api/v1/crates/dtoa-short/0.3.5/download) |
| option-ext | Simon Ochsenreither | [0.2.0](https://crates.io/api/v1/crates/option-ext/0.2.0/download) |
| selectors | The Servo Project Developers | [0.41.0](https://crates.io/api/v1/crates/selectors/0.41.0/download) |

## 补充来源与复核

部分组件在上游工作区根目录提供许可。[本地副本](licenses/upstream/) 依据发布包的 `.cargo_vcs_info.json` 核对。对应上游包括 [alloc-stdlib](https://github.com/dropbox/rust-alloc-no-stdlib/blob/0a81fd6928ea3b33c8cd484aa4575d50ffb98012/LICENSE)、[dlopen2](https://github.com/OpenByteDev/dlopen2/blob/cc80e4a0a90d499b677fdf7743699b4b3a43a989/LICENSE)、[objc2](https://github.com/madsmtm/objc2/blob/d7d2fa23ceaa5e6096c923b081040e5d81b3b9df/LICENSE.md)、[rsqlite-vfs](https://github.com/Spxg/sqlite-wasm-rs/blob/3d8318430bacd7d6a1aafdf5b5e54fb0fee8d451/LICENSE) 和 [webview2-com](https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE)。

更新依赖后，使用冻结的锁文件安装前端依赖，运行 `pnpm notices` 重新生成清单，再以 `pnpm notices:check` 复核。生成脚本读取 Cargo 元数据和已安装的 npm 包，合并重复的文本。部分未单独附许可文件的包采用其声明允许的标准许可文本。维护者需核对新增组件、复合许可、内嵌第三方代码和上述源码链接。
