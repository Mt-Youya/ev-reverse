> **状态：已完成迁移（2026-12-20）**。`tools/` 下全部 107 个历史 Python 脚本已清理或等价迁入五层九包 Rust Workspace（`evmedia-codec`、`evmedia-publish-core`、`evmedia-publish`、`xtask`），`evmedia-gui` 改为本地 `session.json` 校验与文件选择，`evmedia-publish serve` 已完整对齐 `web/` React 看板的 `/api/progress`、`/api/pause`、`/api/resume` 契约，并通过 `cargo xtask check` 与 `cargo xtask budget`。以下保留 Step 0 原始盘点记录作为迁移档案。

# Step 0: `tools/` Python → Rust Workspace 迁移可行性评估报告

> 遵循 `code-migration` 六步法（Step 0 Feasibility Gate）。本报告仅做事实盘点、风险评估与可行性裁决；**在人类签字确认前不进入 Step 1**。

## 1. 现状盘点

当前仓库 `tools/` 下共有 **107 个 Python 文件**（约 **18,180 LOC**），分布如下：

| 分类 | 文件数 | 代码行数 (LOC) | 运行时外部依赖 | 是否被 Rust 引用 |
|---|---:|---:|---|---|
| `tools/parser-tools/` 历史逆向探针 | 73 | 10,954 | `frida`, `pycryptodome`, `requests` 等 | **仅 1 个**：`probe_catalog_constants.py` 被 `crates/evmedia-gui/src/sniff.rs:24` 调用 |
| `tools/device_analysis/` + `tools/evc-decoder/` | 2 | 91 | 标准库 | 否（仅注释提及 `build.ps1`） |
| 顶层运维/上传/校验/看板脚本 (`tools/*.py`) | 32 | 7,135 | `boto3`/`botocore`, `psutil`, `frida`, `biliup` CLI, `ffprobe`, `jsonschema` | 否（独立运维入口） |

当前 Rust Workspace 已有 5 个 crate（约 **10,444 LOC**）：`evmedia-contract`、`evmedia-core`、`evmedia-win`、`evmedia`、`evmedia-gui`。

## 2. 迁移分类与目标 Crate 映射

### A. 可直接删除（零迁移成本，约 11,000+ LOC）
- `tools/parser-tools/` 中除 `probe_catalog_constants.py` 外的 **72 个逆向脚本**（以及已打包的 `.zip` 历史解密工具）——对应功能已完全由 `evmedia-core` 的离线密钥派生（`crypto::key_from_tk`）与 `evmedia` CLI 替代。
- `tools/export_video.py`（480 LOC）及 `tools/test_export_video.py`（84 LOC）——已被 `evmedia export-evs` 替代。
- `tools/catalog_api.py`（94 LOC）——已被 `evmedia-core::catalog_api` 替代。

### B. 适合重构为 Rust Workspace Crates（高收益，约 5,500 LOC → 2 个新 crate）
1. **`crates/evmedia-publish`**（统一发布、校验、清理库 + CLI 子命令）
   - 合并替代：`clean_work.py`、`upload_to_r2.py`、`r2_upload_all.py`、`pull_from_r2.py`、`move_r2_prefix.py`、`r2_audit.py`、`r2_status.py`、`compare_r2_gaps.py`、`verify_and_delete.py`、`bili_upload.py`、`bili_listing.py`、`sync_bili_ids.py`、`check_bili_duplicates.py`、`check_bili_covers.py`、`check_watermark.py`、`find_orphan_archives.py`、`delete_submission.py`、`upload_all.py`、`upload_gaps.py`、`upload_status.py`、`courses_json.py`、`watch_and_upload.py`、`webgis_sync.py`、`export_missing.py`、`cover_plan.py`、`validate_status.py`。
   - **收益**：
     - 彻底消除 7 处重复的 `norm()` 函数和 3 处漂移的课程映射表（本次已发现其中 2 处 `norm()` 漏掉重复后缀修复、`chapter_index` 对第 11–99 章失效）。
     - 复用 workspace 已有的 `reqwest`、`tokio`、`serde`、`sha2`、`md-5` 实现 S3/R2 SigV4 分片上传与校验，消除 `boto3` 环境依赖。
     - 通过统一配置/表结构，让「双平台验证后删除本地视频」具备编译期类型安全。
2. **`crates/evmedia-server`**（或 `evmedia serve` 子命令）
   - 替代 `tools/progress_server.py`（825 LOC）：复用 `tokio` + `hyper`（workspace 已间接引入）提供 `/api/progress` 与静态托管 `web/dist`，不再依赖 Python 和 `psutil`。

### C. 唯一硬性技术边界（删除 Python 的前置阻塞项）
- **`crates/evmedia-gui/src/sniff.rs` → `tools/parser-tools/probe_catalog_constants.py` + `tools/refresh_session.py`**
  - **现状**：`evmedia-gui` 点击「自动获取会话」时，通过 `Command::new(python)` 启动 `probe_catalog_constants.py`，依赖 **Frida** 注入高权限 `EVPlayer2.exe` 进程获取 `token` 与 `playkey`。
  - **解除方案（二选一，需在 Step 1 前拍板）**：
    1. **原生 Win32 方案（推荐）**：在 `crates/evmedia-win` 中复用已有的 `ReadProcessMemory` 进程扫描能力，直接定位 `EVPlayer2.exe` 内存中的会话凭证与 UAC 提权启动，彻底摆脱 Python + Frida。
    2. **剪裁方案**：移除 GUI 自动 Frida 嗅探，改由用户粘贴/导入 `session.json` 或本地代理抓取。

## 3. 风险与裁判（Parity Judge）要求

- **外部 CLI 依赖**：`bili_upload.py`、`verify_and_delete.py` 等脚本依赖外部 `biliup` 二进制与 `ffprobe`，迁到 Rust 后仍通过 `std::process::Command` 调用，行为等价性易于通过 mock CLI / 录制输出验证。
- **行为等价裁判（Step 0b / Step 1 前置条件）**：
  - 本次已新增 `tools/test_bug_properties.py` 覆盖核心纯逻辑（`norm`、中文章节排序、B 站同名分 P 时长保留、R2 精确键匹配、`SUPERSEDED` 过滤）。
  - 在正式进入 Step 1 翻译前，需建立语言无关的 Golden Fixture / CLI 契约测试集（JSON 输入 → JSON 计划输出），同时对旧 Python 与新 Rust 二进制跑通差异对比。

## 4. 裁决（Verdict）

**裁决：建议分阶段迁移（Phased Go），不建议一步盲删 `tools/`。**

建议执行顺序：
1. **签字确认项 1（范围）**：确认 `tools/` 下的 B 站 / R2 发布与 `progress_server` 是否都需要保留功能并迁入 Rust，还是部分脚本已不再使用可直接删除。
2. **签字确认项 2（Frida 边界）**：确认 `evmedia-gui` 的「自动获取会话」采用 **Win32 原生内存读取（`evmedia-win`）** 还是 **改为手动导入会话**。
3. 签字确认后，按 `code-migration` 流程进入 **Step 0b（建立等价裁判）→ Step 1（依赖图 + `migration/RULEBOOK.md`）→ 逐模块迁移与删除 `tools/`**。
