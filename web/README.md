# 上传进度面板（Vite + React + TS）

本地只读进度面板的 React 版本，替代 `tools/progress_server.py` 里内联的单页。
数据来自同一个 Python 服务（默认 `127.0.0.1:8787`），本页只负责展示和转发
「中断上传 / 恢复上传」两个动作。

## 启动

```bash
# 1) 先起 API（采样 R2 / 本地 / 日志，提供 /api/progress、/api/pause、/api/resume）
python tools/progress_server.py --port 8787

# 2) 再起前端
cd web
npm install       # 第一次
npm run dev       # http://127.0.0.1:5173/
```

`vite.config.ts` 把 `/api` 代理到 `http://127.0.0.1:8787`，所以页面同源、不需要 CORS。
Python 服务自己那套内联页面仍然可用（`http://127.0.0.1:8787/`），两者读同一份状态。

## 构建

```bash
npm run build     # tsc --noEmit + vite build -> web/dist/
```

## 结构

- `src/useProgress.ts` — 每 2 秒轮询 `/api/progress`
- `src/api.ts` — `fetchProgress` / `pausePipeline` / `resumePipeline`
- `src/format.ts` — 字节、速度、时长、阶段名格式化
- `src/App.tsx` — 顶栏（阶段/进程/B 站状态/按钮）、总进度、速度曲线、三门课、在途、最近完成
- `src/styles.css` — 与 Python 内联页一致的暗色样式
