# Architecture

`evmedia` captures a lesson from a running EVPlayer2, decrypts its segments, and produces a
playable file. It ships as two binaries: a CLI, and a desktop window that drives that CLI.

## Crates

The workspace uses a flat five-layer one-way dependency layout (`members = ["crates/*"]`; see `.agents/rules/evmedia-architecture.md` for full rules):

```
Layer 1 (Pure Kernel):   evmedia-contract      evmedia-codec
                             ↑        ↑            ↑
Layer 2 (Portable):      evmedia-gui  └─ evmedia-core   evmedia-publish-core
                                             ↑                   ↑
Layer 3 (Platform):                     evmedia-win              │
                                             ↑                   │
Layer 4 (Facades):                        evmedia         evmedia-publish
Layer 5 (Tooling):                                 xtask
```

| Layer | Crate | What it is | What it may depend on |
|---|---|---|---|
| L1 | `evmedia-contract` | Shared CLI/GUI surface: `args/{mod,catalog,export}`, events, exit codes, reporter, spec. No I/O or business logic. | `clap`, `serde`, `serde_json` |
| L1 | `evmedia-codec` | Pure sans-I/O kernel: `crypto`, `evs`, `keyscan`, `paths`, `vod`. No network, no async runtime, no platform code. | crypto/hash crates, `serde`, `anyhow` |
| L2 | `evmedia-core` | Portable product runtime: `catalog/{mod,api,remote}`, `evc/{mod,slots}`, `harvest`, `media`, `download`, `decode`, `full_export`. **Makes no Windows API call.** | `evmedia-contract`, `evmedia-codec`, http/tokio crates |
| L2 | `evmedia-publish-core` | Portable R2/Bilibili publishing (`r2/{mod,etag,multipart,sigv4}`, `bili/{mod,upload,audit}`), normalization, collection mapping (`collections/{mod,tables,tags}`), gap planning (`gaps/{mod,export_plan}`), and verification engine. | http/tokio/hash crates |
| L3 | `evmedia-win` | Windows live source: reading player memory, deriving keys, driving playhead. Fully `#![cfg(windows)]`-gated. | `evmedia-contract`, `evmedia-core`, `windows-sys` (Windows only) |
| L4 | `evmedia` | Main CLI facade (`commands/{mod,batch,fetch,recover}`). `default-members = ["crates/evmedia"]`. | `evmedia-contract`, `evmedia-core`, `evmedia-win` (Windows) |
| L4 | `evmedia-gui` | Tauri desktop shell: course tree, batch queue, session validation. Deliberately **not** linked against core/codec/win. | `evmedia-contract`, `tauri`, `rfd` |
| L4 | `evmedia-publish` | Publishing CLI and local progress HTTP server facade (`commands/{mod,bili,ops,r2,watch}` + `server/{mod,control,sampler,schema}` + `main.rs`). | `evmedia-publish-core`, `clap`, `tokio` |
| L5 | `xtask` | Zero-dependency workspace quality gate CLI (`cargo xtask check`). | std only |

Each of these boundaries is enforced by `crates/evmedia/tests/source_budget.rs`, which asserts layer isolation, the 500-line/420-line file budgets, zero dependencies in `xtask`, and no `#[path = ...]` or `foo.rs + foo/` split module pairs.

Inside `evmedia-gui`, one module owns one question, and the names say which:

| Module | The question it answers |
|---|---|
| `catalog` | What did `evmedia catalog` write? (parse only) |
| `refresh` | Running that process and reading back the tree |
| `session` | Is this credential file usable? |
| `sniff` | Validating the configured `session.json` and checking `ffmpeg`/`ffprobe` |
| `plan` | Which argv, which output path, which `--work` for one lesson |
| `job` | Spawning one CLI run and keeping what it says |
| `protocol` | Where the CLI's event vocabulary becomes the queue's |
| `queue` | What to export, what is running, what happened |
| `server` | The `invoke()` surface and the webview events |
| `log` | Where a window with no console says what it did |

## The two seams

**`harvest::Harvester`** is what keeps Windows out of the harvest loop. The loop knows about
segments, keys, gaps and the playhead; `evmedia-win::WinSource` is the only real implementation,
and the fixture under `crates/evmedia-core/tests/harvest_fixture/` is the other, shared by
`grab_loop.rs` and `grab_sweep.rs`. That is why the loop's resume, retry, completeness, sweep and
merge behaviour can be tested with no player, no Windows and no network.

`Harvester` has `Playhead` as a supertrait, so a source is one object rather than two and the loop
passes the harvester itself to `seek::seek_window_to`. That function reads `window()` for where the
playhead is and calls `step()` to move it. A source that has no playhead is not a special case: it
answers `window()` with `None`, and the seek reports `Ok(false)` — could not arrive — rather than
retrying.

**`evmedia-contract`** is what keeps the GUI and the CLI from disagreeing. The argv is defined
once, in `args.rs`; the GUI builds the same structs and calls `ToArgv`, and re-parses every argv
through `Cli::try_parse_from` before spawning, so it cannot run something the CLI would reject.
The GUI's forms are generated from `describe()`, which walks the clap definition at runtime —
a new flag shows up in the window without a second edit. The event stream and exit codes are
frozen in `docs/CLI-CONTRACT.md`.

## Why the GUI cannot link the core

The requirement is that the window's interactions *are* CLI runs. The obvious way to satisfy
that is by discipline, which decays. Instead, `evmedia-gui`'s manifest omits `evmedia-core` and
`evmedia-win`, so an engineer reaching for `core::harvest::grab::run` from the GUI cannot import
it, and the test suite fails if anyone adds the dependency back.

The window therefore shells out to `evmedia.exe`. Its Rust side spawns the processes, parses the
JSON event lines and forwards them to the web view; the view is plain static HTML/CSS/JS with no
bundler, so `cargo build` alone produces the binary.

## How the window batches

One lesson is one process. The queue holds a worker count of them at a time — three by default —
and each is an independent `evmedia export-evs` with its own `--work` directory, so a lesson that
fails takes nothing else down with it. Inside a worker, `--jobs` parallelises that lesson's
segments, which is the CLI's own concurrency; the window only ever adds the outer level.

Three details are load-bearing:

- **A process is not settled until its pipes are drained.** The CLI's last line is the `finished`
  event, and a process exits before its parent has necessarily read it. Settling a job on "the
  process is gone" turned a finished export into a reported failure the first time it was tried,
  which is why `Running::drain` exists.
- **The exit code decides nothing.** `complete`, `partial` and `cancelled` can all exit 0, and
  `partial` leaves a file that looks finished. Only the status the CLI reported is a promise.
- **The session is validated before any batch starts.** Python/Frida probes have been removed from
  the repository; `sniff` checks the configured `session.json` (or `<export root>/session.json`)
  directly and reports missing or malformed credential fields up front.

## Platform gating

Two independent mechanisms, so a non-Windows `cargo check --workspace` succeeds:

- `evmedia-win/src/lib.rs` starts with `#![cfg(windows)]`, so the whole crate compiles to an
  empty shell off Windows and no module inside needs its own `#[cfg]`;
- `windows-sys` appears only under `[target.'cfg(windows)'.dependencies]`, so it is not even
  resolved on other platforms.

`default-members = ["crates/evmedia"]` means a plain `cargo build --release` produces only the
CLI. The GUI pulls in a windowing stack, and a broken WebView or a newer MSRV requirement in it
must never be able to block the command line tool. Build the GUI explicitly:

```
cargo build --release -p evmedia-gui
```

## How a lesson is captured

1. The player holds two things in readable memory while a lesson is open: playback-context
   objects, and the fully signed segment URLs it built for its own requests.
2. A context carries the segment index (`+8`), the filename (`+0x18`), and a 32-byte key-schedule
   slot (`+0x120`). `scan::segment_indexes` and `scan::segment_urls` find them by their vtable
   range, and the loop joins the two on filename.
3. Keys come from two sources, and both are needed. A live context carries the key in its
   key-schedule slot (`+0x120`), which `scan::active_keys` reconstructs — exact, cheap, and it
   brings the index and the filename with it. A key outlives its context, though, and once the
   context is gone it is only a loose 32-hex string on the heap: `scan::hex_candidates` collects
   those and `keyscan` tests each against the segments' own bytes. Neither covers the other's
   ground, so the loop consults both.
4. Each segment is fetched, cached under `enc/`, decrypted into `dec/`, and the whole set is
   merged in index order.
5. The order of those steps is load-bearing in one specific way: **the download must never be
   gated on already holding a key.** Downloading needs none — only decrypting does — so gating it
   is circular, and a segment whose key has not arrived yet would never be fetched at all.

### The key-schedule slot

`+0x120` holds the segment key once the player has decrypted that segment: the first 16 bytes
verbatim, the second 16 MixColumns'd, which `crypto::schedule_to_key` inverts. It reads
`0xBAADF00D` until then, which is how "not decrypted yet" is detected.

This was believed disproven for a while, and the code that read it was deleted on that belief. The
belief came from a test that was itself broken — a probe length that was not AES-block aligned, so
AES rejected it and every key was read as a wrong key. The conclusion outlived the bug it came
from. Measured directly against a live player (`tools/parser-tools/probe_schedule_key.py`): 333
filled slots yielded 333 keys and opened 333 segments, with no failures.

Its limit is coverage, not correctness — it sees only segments the player still holds a context
for. `scan::segment_indexes` deliberately walks *every* context, decrypted or not, because that is
what gap detection needs: a segment the playhead skipped has a context and no key.

### Keys exist only during playback

This is the constraint the whole design works around. A segment's key is computed when the
player decrypts it for playback, and nowhere else — the download path does not compute it. A
segment the playhead never reached therefore has no key anywhere, and waiting will not produce
one. That is what the sweep is for: `evmedia-win::playhead` posts `WM_KEYDOWN`/`WM_KEYUP` to the
player's own window to walk the playhead back over a gap, which needs no focus, no injection and
no UI coordinates.

### The salt formula does not apply to this build

`HANDOFF.md` records an earlier, disproven line of attack. The documented derivation
`key = MD5(tk + filename + salt)` is **not** what this build does: a direct search of process
memory for the concatenation `tk + filename` returned nothing, and neither did ~1.1 million
candidate combinations. An earlier collector (`src/evplayer_windows.rs`, since replaced by
`evmedia-win/src/capture.rs`) rested entirely on that formula and could therefore only ever fail.
`capture-ev` now recovers keys the same way everything else does: by testing heap candidates
against the segment's own bytes.

## Data contracts

- **`Catalog`** — course folders and video leaves, for browsing and selection.
- **`DownloadManifest v1`** — authorised segment URLs, headers, ordering, optional SHA-256.
  Downloads are written atomically and may run concurrently. `download` accepts a segment list in
  this argument's place: the list's `d_p`/`k_l` are enough to fill the manifest in, and each
  segment keeps the filename the list gave it, which is what `derive` matches against.
- **`EvManifest`** — an ordered set of encrypted segments plus the key material for each.
- **`CaptureManifest`** — what `capture-ev` writes; the same three top-level fields the previous
  collector emitted, so existing `decode-ev` invocations keep working.

Other platforms (Android, macOS, iOS) need their own adapters. Stock iOS does not let one app
inspect another's memory, so its adapter would have to receive data through an authorised
in-app export instead.
