import { useCallback, useEffect, useRef, useState } from "react";
import { pausePipeline, resumePipeline } from "./api";
import { clockTime, fmtBytes, fmtDur, fmtSpeed, pct, stageName } from "./format";
import type { ProgressPayload } from "./types";
import { useProgress } from "./useProgress";

const PAUSE_PROMPT = [
  "中断上传？",
  "",
  "正在传输的分片会废弃，恢复后该集从 0 重新上传。",
  "已完成的 R2 对象与 B 站稿件不受影响。",
].join("\n");

function Sparkline({ points }: { points: [number, number][] }) {
  if (!points.length) return <svg className="spark" viewBox="0 0 300 62" preserveAspectRatio="none" />;
  const w = 300;
  const h = 62;
  const pad = 4;
  const max = Math.max(0.2, ...points.map((p) => p[1]));
  const step = points.length > 1 ? (w - pad * 2) / (points.length - 1) : 0;
  const path = points
    .map((p, i) => {
      const x = pad + i * step;
      const y = h - pad - (p[1] / max) * (h - pad * 2);
      return `${i ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
  const area = `${path} L${w - pad},${h - pad} L${pad},${h - pad} Z`;
  return (
    <svg className="spark" viewBox="0 0 300 62" preserveAspectRatio="none">
      <defs>
        <linearGradient id="spark-g" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#4ade80" stopOpacity=".35" />
          <stop offset="1" stopColor="#4ade80" stopOpacity="0" />
        </linearGradient>
      </defs>
      <path d={area} fill="url(#spark-g)" />
      <path d={path} fill="none" stroke="#4ade80" strokeWidth="1.6" strokeLinejoin="round" />
    </svg>
  );
}

function StatCards({ data, error }: { data: ProgressPayload | null; error: string | null }) {
  const total = data?.total;
  const speed = data?.speed_bps ?? 0;
  const remaining = Math.max(0, (total?.bytes ?? 0) - (total?.done_bytes ?? 0));
  const eta = speed > 0 ? remaining / speed : Infinity;
  const totalPct = pct(total?.done_bytes ?? 0, total?.bytes ?? 0);

  return (
    <section className="hero">
      <div className="card">
        <div className="label">总进度</div>
        <div className="big">
          {total ? totalPct.toFixed(1) : "–"}
          <span>%</span>
        </div>
        <div className="bar" style={{ marginTop: 12 }}>
          <i style={{ width: Math.min(100, totalPct) + "%" }} />
        </div>
        <div className="row meta mono" style={{ marginTop: 10 }}>
          <span>{`${total?.done_files ?? 0} / ${total?.files ?? 0} 集`}</span>
          <span>{`${fmtBytes(total?.done_bytes)} / ${fmtBytes(total?.bytes)}`}</span>
        </div>
      </div>
      <div className="card">
        <div className="label">实时速度</div>
        <div className="big">
          {data ? fmtSpeed(speed) : "–"}
          <span>MB/s</span>
        </div>
        <Sparkline points={data?.speed_samples ?? []} />
        <div className="meta mono" style={{ color: "var(--muted)", fontSize: 12 }}>
          最近 5 分钟
        </div>
      </div>
      <div className="card">
        <div className="label">预计完成</div>
        <div className="big">{fmtDur(eta)}</div>
        <div className="meta" style={{ color: "var(--muted)", marginTop: 8 }}>
          {remaining > 0
            ? `剩余 ${fmtBytes(remaining)}` +
              (speed > 0 ? `，约 ${clockTime(new Date(Date.now() + eta * 1000))} 完成` : "")
            : "全部完成"}
        </div>
        {error ? <div className="err">接口错误：{error}</div> : null}
      </div>
    </section>
  );
}

function Courses({ data }: { data: ProgressPayload | null }) {
  const inflight = data?.inflight ?? [];
  return (
    <section className="grid2">
      <div className="card">
        <div className="label">三门课程</div>
        <div className="collections">
          {(data?.collections ?? []).map((course) => {
            const ratio = pct(course.done_bytes, course.bytes);
            const running = inflight.find((row) => row.title === course.title);
            return (
              <div className="course" key={course.title}>
                <h3>{course.title}</h3>
                <div className="row meta">
                  <span className="mono">
                    {course.done_files} / {course.files} 集
                  </span>
                  <span className="mono">
                    {fmtBytes(course.done_bytes)} / {fmtBytes(course.bytes)}
                  </span>
                </div>
                <div className="bar thin" style={{ marginTop: 8 }}>
                  <i style={{ width: Math.min(100, ratio) + "%" }} />
                </div>
                {running ? (
                  <div className="running">
                    <span>↑ {running.name}</span>
                    <span className="mono">
                      {fmtBytes(running.bytes)} / {fmtBytes(running.size)}
                    </span>
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>
      </div>
      <div className="card">
        <div className="label">正在传输</div>
        <ul className="list">
          {inflight.length ? (
            inflight.map((row) => (
              <li key={row.title + row.name}>
                <span>
                  {row.title} · {row.name}
                </span>
                <span className="mono when">
                  {fmtBytes(row.bytes)} / {fmtBytes(row.size)}
                  {row.age > 90 ? ` · 停滞 ${Math.round(row.age / 60)} 分` : ""}
                </span>
              </li>
            ))
          ) : (
            <li className="meta">当前没有在途分片</li>
          )}
        </ul>
      </div>
    </section>
  );
}

function Recent({ data }: { data: ProgressPayload | null }) {
  const rows = data?.recent ?? [];
  return (
    <section className="grid2">
      <div className="card">
        <div className="label">最近完成</div>
        <ul className="list">
          {rows.length ? (
            rows.map((row) => (
              <li key={row.title + row.name}>
                <span>
                  {row.title} · {row.name}
                </span>
                <span className="mono when">
                  {fmtBytes(row.bytes)} · {row.at}
                </span>
              </li>
            ))
          ) : (
            <li className="meta">暂无</li>
          )}
        </ul>
      </div>
      <div className="card">
        <div className="label">说明</div>
        <div className="meta" style={{ color: "var(--muted)", fontSize: 13, lineHeight: 1.75 }}>
          数据每 2 秒刷新；后台每 8 秒向 R2 采样一次。
          <br />
          速度 = 已完成字节 + 在途分片字节的净增量，
          <br />
          因此不用等文件传完就能看到真实速率。
          <br />
          R2 走本地代理 <code>127.0.0.1:7897</code>，
          <br />
          换节点后速率会立即反映在这里。
        </div>
        {data?.error ? <div className="err">采样错误：{data.error}</div> : null}
      </div>
    </section>
  );
}

export default function App() {
  const { data, error, loaded, refresh } = useProgress();
  const [busy, setBusy] = useState(false);
  const [toast, setToast] = useState<{ text: string; bad: boolean } | null>(null);
  const toastTimer = useRef<number | null>(null);

  const showToast = useCallback((text: string, bad = false) => {
    setToast({ text, bad });
    if (toastTimer.current !== null) window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 6000);
  }, []);

  useEffect(() => () => {
    if (toastTimer.current !== null) window.clearTimeout(toastTimer.current);
  }, []);

  const running = !!data?.pipeline?.running;
  const speed = data?.speed_bps ?? 0;
  const stalled = Boolean(data?.updated_at) && speed < 0.05 * 1024 * 1024;
  const dotClass = "dot" + (!running ? " bad" : stalled ? " slow" : "");
  const procs = data?.processes ?? [];

  const onPause = async () => {
    if (!window.confirm(PAUSE_PROMPT)) return;
    setBusy(true);
    try {
      const result = await pausePipeline();
      showToast(result.message);
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusy(false);
      void refresh();
    }
  };

  const onResume = async () => {
    setBusy(true);
    try {
      const result = await resumePipeline();
      showToast(result.message);
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusy(false);
      void refresh();
    }
  };

  return (
    <div className="wrap">
      <header>
        <div>
          <h1>
            上传进度 <small>Cloudflare R2 · 增量补齐</small>
          </h1>
          <div className="chips">
            <span className="chip">
              阶段：
              {data ? (
                <>
                  {stageName(data.stage?.stage)}
                  {data.stage?.last_time ? ` · 日志 ${data.stage.last_time}` : ""}
                </>
              ) : (
                "…"
              )}
            </span>
            <span className="chip">
              进程：{procs.length ? procs.map((p) => `${p.what}#${p.pid}`).join(" · ") : "无"}
            </span>
            <span className={"chip" + (data?.bili_done ? " ok" : "")}>
              B 站：{data ? (data.bili_done ? "已完成" : "未完成") : "…"}
            </span>
          </div>
        </div>
        <div className="actions">
          <button className="btn danger" type="button" disabled={!loaded || !running || busy} onClick={onPause}>
            中断上传
          </button>
          <button className="btn primary" type="button" disabled={!loaded || running || busy} onClick={onResume}>
            恢复上传
          </button>
          <div className="pill">
            <span className={dotClass} />
            <span>
              {!loaded
                ? "连接中…"
                : error
                  ? "连接失败：" + error
                  : running
                    ? stalled
                      ? "运行中 · 当前无流量"
                      : `运行中 · ${data?.updated_at ?? "–"}`
                    : "已中断 · 上传已停止"}
            </span>
          </div>
        </div>
      </header>

      <StatCards data={data} error={error} />
      <Courses data={data} />
      <Recent data={data} />

      <footer>
        <span>上次采样 {data?.updated_at ?? "–"}</span>
        <span>ev-reverse · Vite + React · API 来自 tools/progress_server.py</span>
      </footer>
      <div className={"toast" + (toast ? " show" : "") + (toast?.bad ? " bad" : "")}>{toast?.text ?? ""}</div>
    </div>
  );
}
