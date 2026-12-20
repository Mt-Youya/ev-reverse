# evmedia

Turns a lesson in the Chinese course-video player **EVPlayer2** into a playable file.

图形界面：`cargo build --release -p evmedia-gui` 后双击 `target/release/evmedia-gui.exe`。
选导出目录 → 在导出目录放入或在「设置」中选择 `session.json` 后点「校验会话」→ 刷新目录 →
勾选课程 → 开始导出。批量、并发、断点续传都在窗口里，见
[桌面端说明](docs/DESKTOP-APP.md)。

CLI 整课导出与发布：运行 `evmedia export-evs` / `evmedia export-video` 导出完整 MP4/MKV；
R2 分片并发上传、B 站私密无水印投稿、双平台核验清理与 React 进度看板均由 `evmedia-publish`
提供，见 [整课导出说明](docs/FULL-VIDEO-EXPORT.md)、[R2 上传指南](docs/R2-UPLOAD.md) 与
[B 站投稿手册](docs/BILIBILI-UPLOAD.md)。

Three product binaries ship from one 9-crate five-layer workspace:

| | |
|---|---|
| `evmedia` | the main CLI — catalog, EVS/VOD export, live key harvest & recovery |
| `evmedia-gui` | a desktop window whose every interaction is an `evmedia` CLI invocation |
| `evmedia-publish` | R2/Bilibili publishing CLI, dual-platform verifier, watchdog, and live progress server (`web/dist`) |

`evmedia-gui` does not link the engine. It shells out to `evmedia.exe` — one child process per
lesson, N at a time — and every number on screen came out of that process's own JSON event stream.
See [`docs/CLI-CONTRACT.md`](docs/CLI-CONTRACT.md) for the boundary and
[`docs/DESKTOP-APP.md`](docs/DESKTOP-APP.md) for the window.

## Build

```powershell
# 1. Main CLI (`default-members = ["crates/evmedia"]`, produces target/release/evmedia.exe)
cargo build --release

# 2. Tauri desktop app (produces target/release/evmedia-gui.exe; plain static frontend, no Node needed)
cargo build --release -p evmedia-gui

# 3. Publishing CLI and live progress HTTP server (produces target/release/evmedia-publish.exe)
cargo build --release -p evmedia-publish
```

`cargo build --release --workspace` builds all three binaries together. Put `evmedia-gui.exe` and
`evmedia.exe` in the same folder (they already land in `target/release`) and the GUI finds the CLI
automatically.

### Windows 11 启动与打包

**前置环境**：Rust（MSVC 工具链）、`ffmpeg.exe` / `ffprobe.exe`（位于 `PATH` 中）、Windows 11
自带 WebView2 Runtime。仅在修改 `web/` 进度看板源码时需要 Node / pnpm。

**本地直接启动**：

```powershell
# 桌面端：先选导出目录，放入或选择 session.json 后点「校验会话」→「刷新目录」→ 开始导出
.\target\release\evmedia-gui.exe

# 实时上传进度看板（托管 web\dist 并提供 /api/progress、/api/pause、/api/resume）
# 若改动过 web/ 前端，先在 web\ 下执行 pnpm install && pnpm run build
.\target\release\evmedia-publish.exe serve --port 8787
# 浏览器打开 http://127.0.0.1:8787/
```

**生成 Windows 11 免安装便携 ZIP 包**（双击 `Launch.cmd` 运行）：

```powershell
# 1. 构建全部 Rust 发布二进制
cargo build --release -p evmedia -p evmedia-gui -p evmedia-publish

# 2. 构建受保护 H.264 兼容解码器 evmedia-ffmpeg.exe（需 MSVC C++ Build Tools + Git for Windows）
powershell -ExecutionPolicy Bypass -File tools\evc-decoder\build.ps1

# 3. 确认 ffmpeg.exe / ffprobe.exe 在 PATH 中并执行一键打包
Get-Command ffmpeg.exe, ffprobe.exe
powershell -ExecutionPolicy Bypass -File tools\package-desktop.ps1
```

打包产物位于 `target\packages\evmedia-windows-x64-<时间戳>.zip`，内含 `Launch.cmd`、
`evmedia-gui.exe`、`evmedia.exe`、`evmedia-publish.exe`、`evmedia-ffmpeg.exe`、`ffmpeg.exe`、
`ffprobe.exe` 及许可证文件。解压至独立目录后保持所有文件同目录，双击 `Launch.cmd` 启动。

**在 macOS 上交叉构建 Windows `.exe`**（需安装 `cargo-xwin`、Homebrew `llvm` 与 `lld`）：

```bash
PATH="/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:$PATH" \
  cargo xwin build --release --target x86_64-pc-windows-msvc \
  -p evmedia -p evmedia-gui -p evmedia-publish --locked
```

产物位于 `target/x86_64-pc-windows-msvc/release/`；拷贝到 Windows 11 后可通过
`tools\package-desktop.ps1 -BuildOutput <exe 目录>` 参与打包。

## Use

```bash
# capture a lesson: harvest keys from the running player, download, decrypt, merge
evmedia grab --pid <EVPlayer2 pid> --output lesson_out --mp4

# the same lesson without the player: ask the API to sign the segments, then derive and decode
evmedia fetch --from-body captured.params --token <bearer> --output list.json
evmedia derive --playlist list.json --input <segments> --output manifest.json
evmedia decode-ev <segments> manifest.json lesson.ts

# the portable commands
evmedia tree examples/catalog.json
evmedia download manifest.json out --parallel 8
evmedia adapters
```

Then either double-click `evmedia-gui.exe` and pick `grab`, or use the command line directly.
The window and the terminal run the same code: the window builds its argv from the CLI's own
argument definitions and re-parses it through the CLI's parser before spawning, so they cannot
drift apart.

### The window's batch model

One lesson per `evmedia export-evs` process, N processes at a time, each with its own `--work`
directory under the export root. A lesson whose output already exists is skipped rather than
re-exported, so re-running a batch finishes only what is missing. A stop is the CLI's stop file,
not a kill, so a stopped lesson merges what it has and resumes next time.

## Layout

```
crates/
  evmedia-contract/     L1: argv + event schema + exit codes; the only crate the GUI shares
  evmedia-codec/        L1: pure sans-I/O crypto, EVS, keyscan, paths, and VOD parsers
  evmedia-core/         L2: portable catalog, download, decode, harvest, and media pipelines
  evmedia-publish-core/ L2: portable R2 SigV4/multipart, Bilibili upload/audit, gap & verify engine
  evmedia-win/          L3: Windows-only process memory scanning, key recovery, playhead control
  evmedia/              L4: main CLI facade (`default-members = ["crates/evmedia"]`)
  evmedia-gui/          L4: Tauri desktop window + static frontend (never links core/codec/win)
  evmedia-publish/      L4: publishing CLI, upload watchdog, and live progress HTTP server
  xtask/                L5: zero-dependency workspace quality gate (`cargo xtask check|budget`)
web/                    Vite + React upload progress dashboard served by `evmedia-publish serve`
tools/                  PowerShell packaging/verification scripts, EVC decoder build, cover cards
docs/                   architecture, CLI contract, desktop app, export and publishing playbooks
```

Every `.rs` file stays within the 420-line comfortable ceiling (500-line hard cap), enforced by
`cargo xtask check` and `cargo xtask budget`.

## Tests

```bash
# Full workspace gate: cargo fmt --check + clippy (-D warnings) + cargo test --workspace --locked
cargo xtask check

# Architecture isolation and 420/500-line source budget gate only
cargo xtask budget

# Cross-platform Windows MSVC clippy gate from macOS/Linux (requires cargo-xwin + llvm + lld)
PATH="/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:$PATH" \
  cargo xwin clippy --workspace --all-targets --target x86_64-pc-windows-msvc --locked -- -D warnings
```

The suite includes the harvest loop driven by a fixture — no player, no Windows, no network —
plus checks that the portable core never reaches for a Windows API, that the GUI cannot link the
core, and that the GUI's argv construction stays the exact inverse of clap's parsing.

The window adds its own: the queue driven end to end against `evmedia-stub` (a test double for the
wire that speaks the same argv and events), and that only the CLI's own `complete` status counts as
a success.

## Background

`HANDOFF.md` is the project's working notes, including the device-identity launcher that lets
EVPlayer2 run outside Windows Sandbox, and the documented decryption scheme that this build
turned out **not** to use.

`docs/KEY-DERIVATION.md` is the key derivation as read off `PlayerLibRender56_vs.dll`: the whole
chain from the context's `tk` and filename to the AES schedule, and the one input that is not on
the wire — which is why a lesson still costs one playback pass.
