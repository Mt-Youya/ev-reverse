---
name: evmedia-architecture
description: evmedia 九包扁平 Cargo Workspace 的五层单向依赖架构、功能模块划分、文件行数红线与测试门禁规范。在修改或新增 crates/ 下任何 Rust 代码时遵守。
---

# evmedia Rust 架构与编码规范（`crates/`）

## 1. 九包扁平 Workspace 与五层单向依赖

`crates/` 采用按功能域划分的扁平 Cargo Workspace（`members = ["crates/*"]`），无冗余中间分类目录。所有 Crate 严格遵守自上而下的五层单向依赖，严禁下层反向依赖上层，同层之间严禁横向依赖（所有硬约束均在 `crates/evmedia/tests/source_budget.rs` 中由测试强制执行）：

1. **第 1 层 — 纯算法与契约内核（彼此零依赖，零网络、零异步运行时、零平台绑定）**：
   - `crates/evmedia-contract`（`evmedia-contract`）：CLI 与 GUI 唯一共享契约面，承载 `args/{mod,catalog,export}.rs`、`event.rs`、`exit.rs`、`report.rs`、`spec.rs`。仅依赖 `clap`、`serde`、`serde_json`，禁止任何 I/O 与业务逻辑。
   - `crates/evmedia-codec`（`evmedia-codec`）：纯 Sans-I/O 密码学与格式内核，承载 `crypto.rs`、`evs.rs`、`keyscan.rs`、`paths.rs`、`vod.rs`。禁止依赖 `tokio`、`reqwest`、`windows-sys`、`tauri` 或其他内部 crate。
2. **第 2 层 — 可移植领域运行时层（单向依赖第 1 层，零 Windows API、零窗口依赖）**：
   - `crates/evmedia-core`（`evmedia-core`）：单向依赖 `evmedia-contract` 与 `evmedia-codec`，承载可移植采集与媒体管线：`catalog/{mod,api,remote}.rs`、`evc/{mod,slots}.rs`、`harvest/{mod,fetch,grab,seek}.rs`、`media/{mod,mux,remux}.rs`、`api.rs`、`decode.rs`、`download.rs`、`full_export.rs`、`playlist.rs`、`segment_queue.rs`、`verified_media.rs`、`vod.rs`。
   - `crates/evmedia-publish-core`（`evmedia-publish-core`）：可移植发布与双平台核验引擎，承载 `bili/{mod,upload,audit}.rs`、`collections/{mod,tables,tags}.rs`、`gaps/{mod,export_plan}.rs`、`norm.rs`、`r2/{mod,etag,multipart,sigv4}.rs`、`verify.rs`。零 CLI 解析、零 HTTP 服务端依赖。
3. **第 3 层 — 平台适配层（单向依赖第 1 & 第 2 层，平台门控隔离）**：
   - `crates/evmedia-win`（`evmedia-win`）：Windows 实时采集源（`capture.rs`、`playhead.rs`、`process.rs`、`scan.rs`、`source.rs`、`sweep.rs`）。crate 根部使用 `#![cfg(windows)]`，所有依赖均挂在 `[target.'cfg(windows)'.dependencies]` 下，确保非 Windows 平台零告警编译。
4. **第 4 层 — 应用门面与服务层（彼此零横向依赖）**：
   - `crates/evmedia`（`evmedia`）：主 CLI 门面，命令按子目录组织在 `commands/{mod,batch,fetch,recover}.rs`（并含 `bin/descriptor_probe.rs`）。根清单保持 `default-members = ["crates/evmedia"]`，确保默认 `cargo build --release` 只构建 CLI。
   - `crates/evmedia-gui`（`evmedia-gui`）：Tauri 桌面壳，链接期仅允许依赖 `evmedia-contract`、`tauri`、`rfd` 等壳层依赖，严禁链接 `evmedia-core`、`evmedia-win`、`evmedia-codec`、`evmedia-publish-core`。
   - `crates/evmedia-publish`（`evmedia-publish`）：发布 CLI 与本地进度 HTTP 服务门面（`commands/{mod,bili,ops,r2,watch}.rs` + `server/{mod,control,sampler,schema}.rs` + `main.rs`），单向依赖 `evmedia-publish-core`。
5. **第 5 层 — 工程门禁工具层**：
   - `crates/xtask`（`xtask`）：零外部依赖的工作区质量门禁 CLI（通过 `.cargo/config.toml` 别名执行 `cargo xtask check|fmt|clippy|test|budget`）。

## 2. 文件组织与模块化规范

- **生产源文件行数硬红线（硬上限 500 行，舒适线 420 行）**：`crates/*/src/**/*.rs` 与测试文件均严禁超过 500 行（超出 420 行即触发 `source_budget` 预警拆分）；超过时按「高内聚、低耦合」原则拆分为同功能子目录模块。
- **子目录与模块命名**：
  - 同一职责的多文件模块放入独立子目录（`<module>/mod.rs` + 子文件），禁止在父目录平铺多个带相同前缀的文件，严禁出现 `foo.rs + foo/` 拆分模块对。
  - 严禁使用 `#[path = "..."]` 属性绕过标准模块树。
- **规则真源**：仓库级 Agent 规则统一放在 `.agents/rules/*.md`，并通过相对路径软链接（`../../.agents/rules/<name>.md`）挂载到 `.claude/rules/`。

## 3. 提交前必跑质量门禁

统一通过零依赖 `xtask` CLI 或等价 Cargo 命令执行：

```bash
cargo xtask check
```

等价于依次执行：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

单独运行架构与行数守卫测试：

```bash
cargo xtask budget
```
