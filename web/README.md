# 上传进度面板（Vite + React + TS）

本地只读进度面板的 React 版本，由 Rust 服务 `evmedia-publish serve`（默认 `127.0.0.1:8787`）
提供 `/api/progress`、`/api/pause`、`/api/resume` 接口并直接托管 `web/dist/` 静态产物。

## 启动

```bash
# 1) 生产/一体模式：直接由 Rust 服务托管已构建的 web/dist 并提供 API
cargo run --release -p evmedia-publish -- serve --port 8787

# 2) 前端开发模式（热更新）：先启动后端，再起 Vite dev server
cd web
pnpm install      # 第一次
pnpm run dev      # http://127.0.0.1:5173/
```

`vite.config.ts` 把 `/api` 代理到 `http://127.0.0.1:8787`，因此前后端同源、无需配置 CORS。

## 构建

```bash
pnpm run build    # tsc --noEmit + vite build -> web/dist/
```

## 结构

- `src/useProgress.ts` — 每 2 秒轮询 `/api/progress`
- `src/api.ts` — `fetchProgress` / `pausePipeline` / `resumePipeline`
- `src/format.ts` — 字节、速度、时长、阶段名格式化
- `src/App.tsx` — 顶栏（阶段/进程/B 站状态/按钮）、总进度、速度曲线、三门课、在途、最近完成
- `src/styles.css` — 暗色控制台样式
