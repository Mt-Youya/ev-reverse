"""Live upload progress dashboard for the ev-reverse export pipeline.

Serves one page on http://127.0.0.1:8787 that shows, in real time:

* R2 upload progress per collection (files and bytes),
* the file(s) currently transferring plus their in-flight multipart bytes,
* measured throughput (MB/s) and an ETA,
* the current watcher stage, running child processes and recent completions.

Everything is read-only: local inventory from verify_fresh/out, remote state
from the R2 bucket via the same helpers the uploader uses.  The page polls
/api/progress every two seconds; sampling itself happens on a background
thread every ~8 seconds so R2 list calls stay cheap.

Usage:
    python tools/progress_server.py [--port 8787] [--interval 8]
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import re
import subprocess
import sys
import threading
import time
import traceback
from collections import deque
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import clean_work as c
import upload_to_r2 as u

REPO = Path(__file__).resolve().parent.parent
OUT = REPO / "verify_fresh" / "out"
LOG = Path(os.environ.get("TEMP", "")) / "watch-upload.log"
BUCKET = "cyrus-media-private"
VIDEO_EXT = {".mp4", ".mkv"}

COLLECTIONS = [
    ("漫剧", "AI 大全栈/AI/项目_LangGraph实现AI漫剧"),
    ("飞书 RAG", "AI 大全栈/AI/项目：飞书知识库RAG系统实战"),
    ("AI 短视频", "AI 大全栈/AI/项目：AI 短视频工作流"),
]

LOCAL_TTL = 300.0  # rescan local files every 5 minutes

_state_lock = threading.Lock()
_client = None  # boto3 client shared by the sampler and the pause cleanup
_state = {
    "updated_at": None,
    "error": None,
    "speed_bps": 0.0,
    "speed_samples": [],  # [[ts, bps], ...] for the sparkline
    "total": {"files": 0, "bytes": 0, "done_files": 0, "done_bytes": 0},
    "collections": [],
    "inflight": [],
    "recent": [],
    "stage": {},
    "processes": [],
    "bili_done": False,
}
_local_cache = {"at": 0.0, "items": {}}


# --------------------------------------------------------------------------- #
# local inventory
# --------------------------------------------------------------------------- #
def local_inventory() -> dict[str, dict[str, int]]:
    """{collection title: {file name: bytes}} for finished mp4/mkv files."""
    now = time.time()
    if now - _local_cache["at"] < LOCAL_TTL and _local_cache["items"]:
        return _local_cache["items"]
    items: dict[str, dict[str, int]] = {}
    for title, rel in COLLECTIONS:
        folder = OUT / rel
        files: dict[str, int] = {}
        if folder.is_dir():
            for path in folder.iterdir():
                if path.suffix.lower() in VIDEO_EXT and path.is_file():
                    files[path.name] = path.stat().st_size
        items[title] = files
    _local_cache.update(at=now, items=items)
    return items


# --------------------------------------------------------------------------- #
# remote snapshot
# --------------------------------------------------------------------------- #
def remote_snapshot(client) -> tuple[dict, list]:
    """Completed objects per collection prefix and in-flight multipart parts.

    Returns (completed, inflight) where `completed` maps prefix -> {name: (size,
    last_modified)} and `inflight` is a list of dicts with key/name/prefix/bytes.
    """
    prefixes = {c.R2_BY_COLLECTION[rel]: title for title, rel in COLLECTIONS}
    completed: dict[str, dict[str, tuple[int, dt.datetime]]] = {p: {} for p in prefixes}
    paginator = client.get_paginator("list_objects_v2")
    for prefix in prefixes:
        for page in paginator.paginate(Bucket=BUCKET, Prefix=prefix):
            for obj in page.get("Contents", []):
                name = obj["Key"].rsplit("/", 1)[-1]
                if not name.lower().endswith(tuple(VIDEO_EXT)):
                    continue
                completed[prefix][name] = (int(obj["Size"]), obj["LastModified"])
    inflight = []
    uploads = client.list_multipart_uploads(Bucket=BUCKET).get("Uploads", [])
    for up in uploads:
        prefix = next((p for p in prefixes if up["Key"].startswith(p)), None)
        if prefix is None:
            continue
        parts = client.list_parts(Bucket=BUCKET, Key=up["Key"], UploadId=up["UploadId"]).get("Parts", [])
        if not parts:
            continue
        inflight.append(
            {
                "name": up["Key"].rsplit("/", 1)[-1],
                "prefix": prefix,
                "bytes": sum(int(p["Size"]) for p in parts),
                "last": max(p["LastModified"] for p in parts),
            }
        )
    return completed, inflight


def pipeline_procs() -> list[dict]:
    """Python processes that belong to the export pipeline."""
    try:
        import psutil
    except ImportError:  # pragma: no cover - psutil ships with the anaconda env
        return []
    found = []
    for proc in psutil.process_iter(["pid", "name", "cmdline", "create_time"]):
        try:
            name = (proc.info["name"] or "").lower()
            cmdline = proc.info["cmdline"] or []
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            continue
        if name not in ("python.exe", "pythonw.exe"):
            continue  # ignore editors/harnesses whose argv merely mentions our scripts
        cmd = " ".join(cmdline)
        if "tools\\" not in cmd and "tools/" not in cmd:
            continue
        for marker, label in (
            ("watch_and_upload", "watcher"),
            ("r2_upload_all", "r2_upload_all"),
            ("upload_to_r2", "upload_to_r2"),
            ("bili_upload", "bili_upload"),
            ("biliup", "biliup"),
            ("export_missing", "export_missing"),
            ("evmedia", "evmedia"),
        ):
            if marker in cmd:
                found.append(
                    {
                        "pid": proc.info["pid"],
                        "what": label,
                        "age": max(0, int(time.time() - proc.info["create_time"])),
                        "cmd": cmd,
                    }
                )
                break
    return found


def proc_snapshot() -> list[dict]:
    return [
        {"pid": row["pid"], "what": row["what"], "age": row["age"]}
        for row in pipeline_procs()
        if row["pid"] != os.getpid()
    ]


def pipeline_running() -> bool:
    return any(row["pid"] != os.getpid() for row in pipeline_procs())


def _events_log(message: str) -> None:
    try:
        path = REPO / "build" / "progress-events.log"
        with path.open("a", encoding="utf-8") as handle:
            handle.write(f"{dt.datetime.now():%Y-%m-%d %H:%M:%S} {message}\n")
    except OSError:
        pass


def stop_pipeline(client) -> dict:
    """Kill the watcher tree, then drop the partial multipart uploads it left."""
    targets = [row for row in pipeline_procs() if row["what"] == "watcher" and row["pid"] != os.getpid()]
    if not targets:
        return {"ok": True, "message": "流水线已经停了"}
    killed = []
    for row in targets:
        proc = subprocess.run(
            ["taskkill", "/PID", str(row["pid"]), "/T", "/F"],
            capture_output=True,
            text=True,
            errors="ignore",
        )
        killed.append({"pid": row["pid"], "output": (proc.stdout or proc.stderr or "").strip()})
    time.sleep(2.0)
    aborted = 0
    try:
        prefixes = [c.R2_BY_COLLECTION[rel] for _, rel in COLLECTIONS]
        for upload in client.list_multipart_uploads(Bucket=BUCKET).get("Uploads", []):
            if any(upload["Key"].startswith(prefix) for prefix in prefixes):
                client.abort_multipart_upload(
                    Bucket=BUCKET, Key=upload["Key"], UploadId=upload["UploadId"]
                )
                aborted += 1
    except Exception as exc:  # cleanup is best effort; killing already succeeded
        _events_log(f"abort after pause failed: {type(exc).__name__}: {exc}")
    _events_log(f"paused watcher(s) {[row['pid'] for row in targets]}, aborted {aborted} mpu(s)")
    return {
        "ok": True,
        "message": f"已中断上传（watcher pid {[row['pid'] for row in targets]}，丢弃 {aborted} 个在途分片）",
        "killed": killed,
    }


def start_pipeline() -> dict:
    """Start a detached watcher in its own process group."""
    if pipeline_running():
        return {"ok": False, "message": "流水线已经在运行"}
    log_path = REPO / "build" / "watch-restart.log"
    log_path.parent.mkdir(parents=True, exist_ok=True)
    handle = open(log_path, "ab")
    flags = 0
    if os.name == "nt":
        flags = subprocess.CREATE_NEW_PROCESS_GROUP | subprocess.DETACHED_PROCESS
    env = dict(os.environ)
    # redirected stdout defaults to the locale codec (cp936), which crashes on the
    # watcher's Chinese log lines; force UTF-8 for the child and its subprocesses
    env["PYTHONIOENCODING"] = "utf-8"
    env["PYTHONUTF8"] = "1"
    proc = subprocess.Popen(
        [sys.executable, str(REPO / "tools" / "watch_and_upload.py"), "--loop-minutes", "20"],
        cwd=str(REPO),
        env=env,
        stdin=subprocess.DEVNULL,
        stdout=handle,
        stderr=subprocess.STDOUT,
        creationflags=flags,
        close_fds=True,
    )
    handle.close()
    time.sleep(1.5)
    _events_log(f"resumed watcher pid {proc.pid}")
    return {"ok": True, "message": f"已恢复上传（watcher pid {proc.pid}）", "pid": proc.pid}


def log_snapshot() -> dict:
    """Current watcher stage from the log tail (the file mixes encodings)."""
    if not LOG.exists():
        return {"stage": "未启动", "last_time": None, "mtime": None, "bili_done": False}
    # the watcher writes UTF-8; Windows consoles that read it as GBK only *look*
    # garbled, so decode one way and never merge encodings (that duplicated lines)
    raw = LOG.read_bytes()[-8000:]
    text = raw.decode("utf-8", "ignore")
    lines = [line.strip() for line in text.splitlines() if line.strip()]
    stage = None
    for line in reversed(lines):
        match = re.search(r"---\s*([A-Za-z0-9 ]+?)\s*---", line)
        if match:
            stage = match.group(1)
            break
    last_time = None
    for line in reversed(lines):
        match = re.match(r"\[(\d\d:\d\d:\d\d)\]", line)
        if match:
            last_time = match.group(1)
            break
    return {
        "stage": stage or "unknown",
        "last_time": last_time,
        "mtime": dt.datetime.fromtimestamp(LOG.stat().st_mtime).strftime("%H:%M:%S"),
        "bili_done": "bilibili uploads done" in text,
    }


# --------------------------------------------------------------------------- #
# sampler
# --------------------------------------------------------------------------- #
def take_sample(client, history: deque) -> None:
    local = local_inventory()
    completed, inflight = remote_snapshot(client)

    collections = []
    total_files = total_bytes = done_files = done_bytes = 0
    inflight_rows = []
    recent = []
    for title, rel in COLLECTIONS:
        prefix = c.R2_BY_COLLECTION[rel]
        files = local.get(title, {})
        done = completed.get(prefix, {})
        title_files = len(files)
        title_bytes = sum(files.values())
        title_done_files = sum(1 for name in files if name in done)
        title_done_bytes = sum(files[name] for name in files if name in done)
        title_inflight = 0
        for row in inflight:
            if row["prefix"] != prefix:
                continue
            size = files.get(row["name"], 0)
            if row["name"] not in done:
                title_inflight += row["bytes"]
                if size:
                    inflight_rows.append(
                        {
                            "title": title,
                            "name": row["name"],
                            "bytes": row["bytes"],
                            "size": size,
                            "age": int((dt.datetime.now(dt.timezone.utc) - row["last"]).total_seconds()),
                        }
                    )
        for name, (size, modified) in done.items():
            recent.append({"title": title, "name": name, "bytes": size, "at": modified})
        collections.append(
            {
                "title": title,
                "files": title_files,
                "bytes": title_bytes,
                "done_files": title_done_files,
                "done_bytes": title_done_bytes,
                "inflight_bytes": title_inflight,
            }
        )
        total_files += title_files
        total_bytes += title_bytes
        done_files += title_done_files
        done_bytes += title_done_bytes

    recent.sort(key=lambda item: item["at"], reverse=True)
    now = time.time()
    progress = done_bytes + sum(row["bytes"] for row in inflight_rows)
    history.append((now, progress))
    while history and now - history[0][0] > 300:
        history.popleft()
    speed = 0.0
    if len(history) >= 2:
        t0, b0 = history[0]
        t1, b1 = history[-1]
        if t1 - t0 >= 20:
            speed = max(0.0, (b1 - b0) / (t1 - t0))

    log = log_snapshot()
    procs = proc_snapshot()
    payload = {
        "updated_at": dt.datetime.now().strftime("%H:%M:%S"),
        "speed_bps": speed,
        "pipeline": {
            "running": bool(procs),
            "watchers": [row["what"] for row in procs if row["what"] == "watcher"],
            "uploader": next((row["pid"] for row in procs if row["what"] == "upload_to_r2"), None),
        },
        "total": {
            "files": total_files,
            "bytes": total_bytes,
            "done_files": done_files,
            "done_bytes": done_bytes,
            "inflight_bytes": sum(row["bytes"] for row in inflight_rows),
        },
        "collections": collections,
        "inflight": sorted(inflight_rows, key=lambda row: -row["bytes"]),
        "recent": [
            {
                "title": item["title"],
                "name": item["name"],
                "bytes": item["bytes"],
                "at": item["at"].astimezone().strftime("%H:%M"),
            }
            for item in recent[:8]
        ],
        "stage": {"stage": log["stage"], "last_time": log["last_time"], "mtime": log["mtime"]},
        "bili_done": log["bili_done"],
        "processes": procs,
        "error": None,
        "speed_samples": [[int(stamp * 1000), round(bps, 1)] for stamp, bps in spark_points(history)],
    }
    with _state_lock:
        _state.clear()
        _state.update(payload)


def spark_points(history: deque) -> list[tuple[float, float]]:
    """Downsample the byte history into instantaneous MB/s points."""
    points = []
    for index in range(1, len(history)):
        t0, b0 = history[index - 1]
        t1, b1 = history[index]
        span = t1 - t0
        if span <= 0:
            continue
        points.append((t1, max(0.0, (b1 - b0) / span / 2**20)))
    return points[-90:]


def sampler(client, interval: float) -> None:
    history: deque = deque()
    while True:
        try:
            take_sample(client, history)
        except Exception as exc:  # keep serving, surface the problem in the UI
            with _state_lock:
                _state["error"] = f"{type(exc).__name__}: {exc}"
                _state["updated_at"] = dt.datetime.now().strftime("%H:%M:%S")
            traceback.print_exc()
        time.sleep(interval)


# --------------------------------------------------------------------------- #
# HTTP
# --------------------------------------------------------------------------- #
PAGE = """<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>上传进度 · ev-reverse</title>
<style>
  :root {
    --bg: #080b12; --panel: #0f1522; --panel-2: #131b2b; --line: #1f2a3d;
    --text: #e6edf7; --muted: #8b9bb4; --accent: #4ade80; --accent-2: #38bdf8;
    --warn: #fbbf24; --bad: #f87171;
  }
  * { box-sizing: border-box; }
  body {
    margin: 0; min-height: 100vh; color: var(--text); background:
      radial-gradient(1200px 600px at 15% -10%, #14243a 0%, transparent 60%),
      radial-gradient(900px 500px at 100% 0%, #1b1230 0%, transparent 55%), var(--bg);
    font: 15px/1.5 "SF Pro Text", "Segoe UI", "PingFang SC", "Microsoft YaHei", system-ui, sans-serif;
  }
  .wrap { max-width: 1120px; margin: 0 auto; padding: 36px 28px 64px; }
  header { display: flex; align-items: flex-end; justify-content: space-between; gap: 24px; flex-wrap: wrap; }
  h1 { margin: 0; font-size: 26px; letter-spacing: .5px; font-weight: 650; }
  h1 small { color: var(--muted); font-weight: 400; font-size: 13px; margin-left: 10px; }
  .pill { display: inline-flex; align-items: center; gap: 8px; padding: 6px 12px; border-radius: 999px;
          border: 1px solid var(--line); background: var(--panel); font-size: 13px; color: var(--muted); }
  .actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .btn { font: inherit; font-size: 13px; font-weight: 600; letter-spacing: .02em; cursor: pointer;
         border-radius: 999px; padding: 8px 18px; border: 1px solid var(--line);
         background: var(--panel); color: var(--text); transition: transform .12s ease, background .2s ease, opacity .2s ease; }
  .btn:hover:not(:disabled) { transform: translateY(-1px); }
  .btn:disabled { opacity: .38; cursor: not-allowed; }
  .btn.primary { border-color: rgba(74,222,128,.5); background: linear-gradient(180deg, rgba(74,222,128,.22), rgba(56,189,248,.10)); color: #d7ffe6; }
  .btn.danger { border-color: rgba(248,113,113,.45); background: linear-gradient(180deg, rgba(248,113,113,.18), rgba(248,113,113,.05)); color: #ffdada; }
  .toast { position: fixed; right: 22px; bottom: 22px; max-width: 420px; padding: 12px 16px; border-radius: 14px;
           background: #142034; border: 1px solid var(--line); color: var(--text); font-size: 13px;
           box-shadow: 0 18px 40px rgba(0,0,0,.45); opacity: 0; transform: translateY(8px);
           transition: opacity .2s ease, transform .2s ease; pointer-events: none; z-index: 10; }
  .toast.show { opacity: 1; transform: translateY(0); }
  .toast.bad { border-color: rgba(248,113,113,.5); }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--accent); box-shadow: 0 0 12px var(--accent); }
  .dot.slow { background: var(--warn); box-shadow: 0 0 12px var(--warn); }
  .dot.bad { background: var(--bad); box-shadow: 0 0 12px var(--bad); }
  .hero { display: grid; grid-template-columns: 1.1fr 1fr 1fr; gap: 16px; margin: 26px 0 18px; }
  .card { background: linear-gradient(180deg, rgba(255,255,255,.03), transparent), var(--panel);
          border: 1px solid var(--line); border-radius: 18px; padding: 18px 20px; }
  .label { color: var(--muted); font-size: 12px; letter-spacing: .14em; text-transform: uppercase; }
  .big { font-size: 34px; font-weight: 650; margin-top: 8px; font-variant-numeric: tabular-nums; }
  .big span { font-size: 15px; color: var(--muted); font-weight: 500; margin-left: 4px; }
  .bar { height: 12px; border-radius: 999px; background: #0a0f19; border: 1px solid var(--line); overflow: hidden; }
  .bar > i { display: block; height: 100%; width: 0; border-radius: 999px;
             background: linear-gradient(90deg, var(--accent-2), var(--accent)); transition: width .6s ease; }
  .bar.thin { height: 8px; }
  .row { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; }
  .mono { font-variant-numeric: tabular-nums; font-feature-settings: "tnum"; }
  .collections { display: grid; gap: 14px; margin-top: 6px; }
  .course { background: var(--panel-2); border: 1px solid var(--line); border-radius: 16px; padding: 16px 18px; }
  .course h3 { margin: 0 0 10px; font-size: 15px; font-weight: 600; }
  .course .meta { color: var(--muted); font-size: 13px; }
  .course .running { margin-top: 10px; color: var(--accent-2); font-size: 13px; display: flex;
                     justify-content: space-between; gap: 12px; }
  .grid2 { display: grid; grid-template-columns: 1.15fr .85fr; gap: 16px; margin-top: 16px; }
  .list { margin: 10px 0 0; padding: 0; list-style: none; display: grid; gap: 8px; }
  .list li { display: flex; justify-content: space-between; gap: 12px; font-size: 13px; color: #c3cfdf;
             border-bottom: 1px dashed rgba(255,255,255,.06); padding-bottom: 8px; }
  .list li:last-child { border-bottom: 0; padding-bottom: 0; }
  .list .when { color: var(--muted); }
  .chips { display: flex; gap: 8px; flex-wrap: wrap; margin-top: 10px; }
  .chip { font-size: 12px; color: var(--muted); border: 1px solid var(--line); border-radius: 999px;
          padding: 4px 10px; background: var(--panel-2); }
  .chip.ok { color: var(--accent); border-color: rgba(74,222,128,.35); }
  .err { margin-top: 14px; color: var(--bad); font-size: 13px; }
  svg.spark { width: 100%; height: 62px; display: block; margin-top: 10px; }
  footer { margin-top: 22px; color: var(--muted); font-size: 12px; display: flex; gap: 16px; flex-wrap: wrap; }
  @media (max-width: 900px) { .hero { grid-template-columns: 1fr; } .grid2 { grid-template-columns: 1fr; } }
</style>
</head>
<body>
<div class="wrap">
  <header>
    <div>
      <h1>上传进度 <small>Cloudflare R2 · 增量补齐</small></h1>
      <div class="chips">
        <span class="chip" id="stageChip">阶段：…</span>
        <span class="chip" id="procChip">进程：…</span>
        <span class="chip" id="biliChip">B 站：…</span>
      </div>
    </div>
    <div class="actions">
      <button class="btn danger" id="pauseBtn" type="button">中断上传</button>
      <button class="btn primary" id="resumeBtn" type="button">恢复上传</button>
      <div class="pill"><span class="dot" id="dot"></span><span id="statusText">连接中…</span></div>
    </div>
  </header>

  <section class="hero">
    <div class="card">
      <div class="label">总进度</div>
      <div class="big" id="totalPct">–<span>%</span></div>
      <div class="bar" style="margin-top:12px"><i id="totalBar"></i></div>
      <div class="row meta mono" style="margin-top:10px">
        <span id="totalFiles">–</span><span id="totalBytes">–</span>
      </div>
    </div>
    <div class="card">
      <div class="label">实时速度</div>
      <div class="big" id="speed">–<span>MB/s</span></div>
      <svg class="spark" id="spark" viewBox="0 0 300 62" preserveAspectRatio="none"></svg>
      <div class="meta mono" style="color:var(--muted);font-size:12px" id="speedHint">最近 5 分钟</div>
    </div>
    <div class="card">
      <div class="label">预计完成</div>
      <div class="big" id="eta">–</div>
      <div class="meta" style="color:var(--muted);margin-top:8px" id="etaHint">剩余 –</div>
    </div>
  </section>

  <section class="grid2">
    <div class="card">
      <div class="label">三门课程</div>
      <div class="collections" id="courses"></div>
    </div>
    <div class="card">
      <div class="label">正在传输</div>
      <ul class="list" id="inflight"><li class="meta">—</li></ul>
    </div>
  </section>

  <section class="grid2">
    <div class="card">
      <div class="label">最近完成</div>
      <ul class="list" id="recent"><li class="meta">—</li></ul>
    </div>
    <div class="card">
      <div class="label">说明</div>
      <div class="meta" style="color:var(--muted);font-size:13px;line-height:1.75">
        数据每 2 秒刷新；后台每 8 秒向 R2 采样一次。<br>
        速度 = 已完成字节 + 在途分片字节的净增量，<br>
        因此不用等文件传完就能看到真实速率。<br>
        R2 走本地代理 <code>127.0.0.1:7897</code>，<br>
        换节点后速率会立即反映在这里。
      </div>
      <div class="err" id="err"></div>
    </div>
  </section>

  <footer>
    <span id="updated">–</span>
    <span>ev-reverse · progress_server.py</span>
  </footer>
  <div class="toast" id="toast"></div>
</div>

<script>
window.addEventListener("error", (event) => {
  const box = document.getElementById("err");
  if (box) box.textContent = "页面脚本错误：" + (event.message || event.error);
});
const INITIAL = __INITIAL_STATE__;
const $ = (id) => document.getElementById(id);
const MB = 1024 * 1024, GB = MB * 1024;
function fmtBytes(n) {
  if (!n) return "0 B";
  if (n >= GB) return (n / GB).toFixed(2) + " GB";
  if (n >= MB) return (n / MB).toFixed(0) + " MB";
  return (n / 1024).toFixed(0) + " KB";
}
function fmtSpeed(bps) { return (bps / MB).toFixed(2); }
function fmtDur(sec) {
  if (!isFinite(sec) || sec <= 0) return "–";
  const h = Math.floor(sec / 3600), m = Math.round((sec % 3600) / 60);
  if (h >= 24) return `${Math.floor(h / 24)} 天 ${h % 24} 小时`;
  if (h > 0) return `${h} 小时 ${m} 分`;
  return `${m} 分钟`;
}
function pct(part, whole) { return whole > 0 ? (part / whole * 100) : 0; }

function stageName(stage) {
  const map = {
    "bilibili uploads": "B 站上传",
    "id sync": "稿件 id 同步",
    "r2 uploads": "R2 上传",
    "publish cached": "发布已合并缓存",
    "download": "下载导出",
    "exports": "下载导出",
    "cleanup": "校验与清理",
    "verify": "双平台校验",
  };
  return map[stage] || stage || "–";
}

function render(data) {
  const total = data.total || {};
  const speed = data.speed_bps || 0;
  const remaining = Math.max(0, (total.bytes || 0) - (total.done_bytes || 0));
  const eta = speed > 0 ? remaining / speed : Infinity;

  $("totalPct").innerHTML = pct(total.done_bytes, total.bytes).toFixed(1) + "<span>%</span>";
  $("totalBar").style.width = Math.min(100, pct(total.done_bytes, total.bytes)) + "%";
  $("totalFiles").textContent = `${total.done_files || 0} / ${total.files || 0} 集`;
  $("totalBytes").textContent = `${fmtBytes(total.done_bytes)} / ${fmtBytes(total.bytes)}`;
  $("speed").innerHTML = fmtSpeed(speed) + "<span>MB/s</span>";
  $("eta").textContent = fmtDur(eta);
  $("etaHint").textContent = remaining > 0
    ? `剩余 ${fmtBytes(remaining)}` + (speed > 0 ? `，约 ${new Date(Date.now() + eta * 1000).toLocaleTimeString("zh-CN", {hour: "2-digit", minute: "2-digit"})} 完成` : "")
    : "全部完成";

  const dot = $("dot");
  const stalled = data.updated_at && speed < 0.05 * MB;
  const running = !!(data.pipeline && data.pipeline.running);
  $("pauseBtn").disabled = !running;
  $("resumeBtn").disabled = running;
  dot.className = "dot" + (!running ? " bad" : (stalled ? " slow" : ""));
  $("statusText").textContent = running
    ? (stalled ? "运行中 · 当前无流量" : `运行中 · ${data.updated_at || "–"}`)
    : "已中断 · 上传已停止";
  $("biliChip").textContent = "B 站：" + (data.bili_done ? "已完成" : "未完成");
  $("biliChip").className = "chip" + (data.bili_done ? " ok" : "");
  $("stageChip").textContent = "阶段：" + stageName(data.stage && data.stage.stage)
    + (data.stage && data.stage.last_time ? " · 日志 " + data.stage.last_time : "");
  const procs = data.processes || [];
  $("procChip").textContent = "进程：" + (procs.length ? procs.map(p => p.what + "#" + p.pid).join(" · ") : "无");

  const courses = $("courses");
  courses.innerHTML = "";
  (data.collections || []).forEach((course) => {
    const done = course.done_bytes || 0;
    const ratio = pct(done, course.bytes);
    const div = document.createElement("div");
    div.className = "course";
    const running = (data.inflight || []).filter(row => row.title === course.title);
    const inflightLine = running.length
      ? `<div class="running"><span>↑ ${running[0].name}</span><span class="mono">${fmtBytes(running[0].bytes)} / ${fmtBytes(running[0].size)}</span></div>`
      : "";
    div.innerHTML = `
      <h3>${course.title}</h3>
      <div class="row meta"><span class="mono">${course.done_files} / ${course.files} 集</span>
        <span class="mono">${fmtBytes(done)} / ${fmtBytes(course.bytes)}</span></div>
      <div class="bar thin" style="margin-top:8px"><i style="width:${Math.min(100, ratio)}%"></i></div>
      ${inflightLine}`;
    courses.appendChild(div);
  });

  const inflight = $("inflight");
  inflight.innerHTML = "";
  const rows = data.inflight || [];
  if (!rows.length) inflight.innerHTML = '<li class="meta">当前没有在途分片</li>';
  rows.forEach((row) => {
    const li = document.createElement("li");
    li.innerHTML = `<span>${row.title} · ${row.name}</span>
      <span class="mono when">${fmtBytes(row.bytes)} / ${fmtBytes(row.size)}${row.age > 90 ? " · 停滞 " + Math.round(row.age / 60) + " 分" : ""}</span>`;
    inflight.appendChild(li);
  });

  const recent = $("recent");
  recent.innerHTML = "";
  const done = data.recent || [];
  if (!done.length) recent.innerHTML = '<li class="meta">暂无</li>';
  done.forEach((row) => {
    const li = document.createElement("li");
    li.innerHTML = `<span>${row.title} · ${row.name}</span>
      <span class="mono when">${fmtBytes(row.bytes)} · ${row.at}</span>`;
    recent.appendChild(li);
  });

  drawSpark(data.speed_samples || []);
  $("updated").textContent = "上次采样 " + (data.updated_at || "–");
  $("err").textContent = data.error ? ("采样错误：" + data.error) : "";
}

function drawSpark(points) {
  const svg = $("spark");
  if (!points.length) { svg.innerHTML = ""; return; }
  const w = 300, h = 62, pad = 4;
  const max = Math.max(0.2, ...points.map(p => p[1]));
  const step = points.length > 1 ? (w - pad * 2) / (points.length - 1) : 0;
  const path = points.map((p, i) => {
    const x = pad + i * step;
    const y = h - pad - (p[1] / max) * (h - pad * 2);
    return `${i ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)}`;
  }).join(" ");
  svg.innerHTML = `<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#4ade80" stop-opacity=".35"/>
      <stop offset="1" stop-color="#4ade80" stop-opacity="0"/></linearGradient></defs>
    <path d="${path} L${300 - pad},${h - pad} L${pad},${h - pad} Z" fill="url(#g)"/>
    <path d="${path}" fill="none" stroke="#4ade80" stroke-width="1.6" stroke-linejoin="round"/>`;
}

async function tick() {
  try {
    const response = await fetch("/api/progress", { cache: "no-store" });
    if (!response.ok) throw new Error("HTTP " + response.status);
    render(await response.json());
  } catch (error) {
    $("statusText").textContent = "连接失败：" + error.message;
    $("dot").className = "dot bad";
  }
}
function toast(message, bad) {
  const element = $("toast");
  element.textContent = message;
  element.className = "toast show" + (bad ? " bad" : "");
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => { element.className = "toast"; }, 5000);
}

async function control(action) {
  if (action === "pause" && !confirm(
    "中断上传？\\n\\n正在传输的分片会作废，恢复后该集从 0 重新上传。\\nB 站与已完成的 R2 对象不受影响。"
  )) return;
  $("pauseBtn").disabled = true;
  $("resumeBtn").disabled = true;
  try {
    const response = await fetch("/api/" + action, { method: "POST" });
    const result = await response.json();
    toast(result.message || (result.ok ? "完成" : "失败"), !result.ok);
  } catch (error) {
    toast("请求失败：" + error.message, true);
  }
  setTimeout(tick, 800);
}

$("pauseBtn").addEventListener("click", () => control("pause"));
$("resumeBtn").addEventListener("click", () => control("resume"));
if (INITIAL && INITIAL.total) render(INITIAL);  // paint immediately, then poll
tick();
setInterval(tick, 2000);
</script>
</body>
</html>
"""


class Handler(BaseHTTPRequestHandler):
    def _send_json(self, payload: dict, status: int = 200) -> None:
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):  # noqa: N802 - stdlib naming
        route = self.path.split("?")[0]
        try:
            if route == "/api/pause":
                result = stop_pipeline(_client)
            elif route == "/api/resume":
                result = start_pipeline()
            else:
                self.send_error(404)
                return
        except Exception as exc:  # report failures to the page instead of dying
            traceback.print_exc()
            result = {"ok": False, "message": f"{type(exc).__name__}: {exc}"}
        with _state_lock:  # invalidate so the next poll reports the new process set
            _state["updated_at"] = dt.datetime.now().strftime("%H:%M:%S")
        self._send_json(result)

    def do_GET(self):  # noqa: N802 - stdlib naming
        if self.path.startswith("/api/progress"):
            with _state_lock:
                payload = json.dumps(_state, ensure_ascii=False).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)
            return
        if self.path in ("/", "/index.html"):
            with _state_lock:
                snapshot = json.dumps(_state, ensure_ascii=False)
            # inline the first sample so the page paints numbers before its fetch
            # resolves (and so offline screenshots are not blank)
            body = PAGE.replace("__INITIAL_STATE__", snapshot.replace("</", "<\\/")).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        self.send_error(404)

    def log_message(self, *args):  # silence per-request logging
        pass


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8787)
    parser.add_argument("--interval", type=float, default=8.0)
    args = parser.parse_args()

    global _client
    _client = u.client(u.credentials())
    server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    # sample on a thread: the first R2 listing can take many seconds over the
    # proxy, and the page must start serving immediately
    threading.Thread(target=sampler, args=(_client, args.interval), daemon=True).start()
    print(f"progress dashboard: http://127.0.0.1:{args.port}/", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
