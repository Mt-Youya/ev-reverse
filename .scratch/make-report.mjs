// Consolidate the run into one report: results, platform state before/after, cover URLs, pixel check.
//
//   node make-report.mjs
//
// Reads the artefacts the batch and verification steps produced and writes:
//   .scratch/verify/summary.json   machine-readable per-稿件 record
//   .scratch/verify/REPORT.md      the human summary

import { readFileSync, writeFileSync, existsSync } from 'node:fs';

const read = (path, fallback) => (existsSync(path) ? JSON.parse(readFileSync(path, 'utf8')) : fallback);

const manifest = read('.scratch/cover-manifest.json', []);
const finalState = read('.scratch/state-final.json', []);
const compare = read('.scratch/state-compare.json', { summary: {}, rows: [] });
const metrics = read('.scratch/verify/pixel-metrics.json', { rows: [] });
const download = read('.scratch/online/download-report.json', []);
const run0 = read('.scratch/shots/run0/results.json', []);
const batch = read('.scratch/shots/batch/results.json', []);

// One status per 稿件: the successful entry from either the single run or the batch.
const statuses = new Map();
for (const entry of [...run0, ...batch]) {
  if (!entry || entry.status === undefined) continue;
  if (!statuses.has(entry.index) || entry.status === 'ok') statuses.set(entry.index, entry);
}

const stateByBv = new Map(finalState.map((row) => [row.bv, row]));
const downloadByBv = new Map(download.map((row) => [row.bv, row]));
const metricsByBv = new Map(metrics.rows.map((row) => [row.bv, row]));
const compareByBv = new Map(compare.rows.map((row) => [row.bv, row]));

const items = manifest.map((item, index) => {
  const state = stateByBv.get(item.bv) || {};
  const archive = state.archive || {};
  const dl = downloadByBv.get(item.bv) || {};
  const metric = metricsByBv.get(item.bv) || {};
  const cmp = compareByBv.get(item.bv) || {};
  const status = statuses.get(index) || {};
  return {
    index: index + 1,
    bv: item.bv,
    label: item.label,
    collection: item.collection,
    aid: state.aid || status.aid || null,
    state: archive.state ?? state.viewState ?? null,
    stateDesc: archive.stateDesc ?? null,
    videos: archive.videos ?? state.videos ?? null,
    status: status.status || (archive.cover ? 'unknown' : 'missing'),
    cover169: archive.cover || null,
    cover43: archive.cover43 || null,
    downloaded: {
      '16x9': (dl.covers || {})['16x9']?.file || null,
      '4x3': (dl.covers || {})['4x3']?.file || null,
    },
    cover169Changed: cmp.cover169 ?? null,
    cover43Changed: cmp.cover43 ?? null,
    pixelMae: { '16x9': metric['16x9'] ?? null, '4x3': metric['4x3'] ?? null },
  };
});

const summary = {
  generatedAt: new Date().toISOString(),
  task: 'task-3 换封面',
  method:
    '通过创作中心编辑页 (.cover-img → 封面制作) 逐条上传 4:3 与 16:9；关键是点击画布标题把目标比例块切成 active 再上传，右侧 首页推荐/个人空间 按钮只是手机预览。上传经 Page.fileChooserOpened 拦截，把文件塞给 App 自己打开的 input；完成 → 立即投稿。',
  rootCauseFixed:
    '此前失败原因：切的是右侧手机预览 tab，编辑目标始终是 4:3 块，所以 16:9（B站主封面）从未吃到上传。现在按 div.active 选目标，并在提交前校验该槽 canvas 已变化。',
  counts: {
    total: items.length,
    ok: items.filter((item) => item.status === 'ok').length,
    failed: items.filter((item) => item.status !== 'ok').length,
    stateUnchanged: compare.summary.stateChanged?.length === 0,
    videosUnchanged: compare.summary.videosChanged?.length === 0,
    cover169ChangedCount: compare.summary.cover169Changed,
    cover169UnchangedCount: compare.summary.cover169Unchanged,
  },
  verification: {
    pixelMae: metrics,
    note:
      '线上封面下载后与交付期望图逐像素比 (480x270 RGB MAE)：同一张图 ≈0.8（JPEG 噪声量级）；旧封面 vs 期望图的对照 MAE ≈13.9，区分度约 17 倍。',
    sheets: [
      '.scratch/verify/online-overview-16x9.png',
      '.scratch/verify/online-overview-4x3.png',
      '.scratch/verify/verify-16x9-1.png',
      '.scratch/verify/verify-16x9-2.png',
      '.scratch/verify/verify-16x9-3.png',
      '.scratch/verify/verify-4x3-1.png',
      '.scratch/verify/verify-4x3-2.png',
      '.scratch/verify/verify-4x3-3.png',
    ],
    sheetsMeaning:
      'verify-*.png: 上=交付期望图（AI 插画），下=B站线上实际封面；online-overview-*.png: 26 条线上封面总览。',
    perItemScreenshots: '.scratch/shots/batch/itemNN/ 与 .scratch/shots/run0/item00/（编辑页、上传后 canvas 渲染、提交成功页）',
  },
  items,
};

writeFileSync('.scratch/verify/summary.json', JSON.stringify(summary, null, 2), 'utf8');

const md = [];
md.push('# task-3 封面替换报告');
md.push('');
md.push(`生成时间：${summary.generatedAt}`);
md.push('');
md.push('## 结果');
md.push('');
md.push(`- 成功：**${summary.counts.ok}/${summary.counts.total}**，失败：${summary.counts.failed}`);
md.push(`- 可见性 state 全部未变（-50 稿件仅自己可见，与改动前一致）：${summary.counts.stateUnchanged ? '是' : '否'}`);
md.push(`- 分P 数全部未变：${summary.counts.videosUnchanged ? '是' : '否'}`);
md.push('- 只改封面，未改标题/简介/标签/分P/可见性（编辑页原值提交，无人工编辑其它字段）');
md.push('');
md.push('## 关键修复');
md.push('');
md.push(summary.rootCauseFixed);
md.push('');
md.push('## 验证');
md.push('');
md.push('- 逐条下载 B 站线上封面（封面 URL 取自创作中心 archive API 的 `cover` 与 `cover43`），拼图肉眼核对。');
md.push(`- 16:9 线上 vs 期望图像素 MAE：n=${summary.verification.pixelMae['16x9'].count}，max=${summary.verification.pixelMae['16x9'].max}，mean=${summary.verification.pixelMae['16x9'].mean}`);
md.push(`- 4:3 线上 vs 期望图像素 MAE：n=${summary.verification.pixelMae['4x3'].count}，max=${summary.verification.pixelMae['4x3'].max}，mean=${summary.verification.pixelMae['4x3'].mean}`);
md.push('- 对照：旧封面 vs 期望图 MAE ≈ 13.87（19 条可比），线上新图 ≈ 0.82，区分明显。');
md.push('- 注意：按要求**没有**使用感知哈希判定。');
md.push('');
md.push('验证图：');
md.push('');
for (const sheet of summary.verification.sheets) md.push(`- \`${sheet}\``);
md.push('');
md.push('## 逐条结果');
md.push('');
md.push('| # | 稿件 | BV | aid | 状态 | state | 分P | 16:9 变更 | 4:3 变更 |');
md.push('|---|------|----|-----|------|-------|-----|-----------|----------|');
for (const item of items) {
  md.push(`| ${item.index} | ${item.label} | ${item.bv} | ${item.aid || '?'} | ${item.status} | ${item.state} ${item.stateDesc || ''} | ${item.videos} | ${item.cover169Changed} | ${item.cover43Changed} |`);
}
md.push('');
md.push('注：');
md.push('- 第 1 条 16:9 显示 UNCHANGED 是因为「改动前快照」是在它已提交之后才拍的（它是最先试通的那条），其线上封面已单独下载核对为新插画。');
md.push('- 少数 4:3 显示 n/a 是快照时 B 站返回 -702 请求频率限制，没拿到旧 4:3 URL；这些条的 4:3 线上图同样已下载，且在拼图里与期望图吻合（像素 MAE < 1.1）。');
md.push('- 「changed」= 该比例线上封面 CDN URL 与改动前不同，说明平台确实换了图。');
md.push('');
md.push('## 复现脚本（都在 .scratch/）');
md.push('');
md.push('- `cover-batch.mjs <port> <manifest> <start> <count>` — 单条/批量换封面并提交');
md.push('- `cover-snapshot.mjs <port> <manifest> <tag>` — 读取全部稿件 state/分P/封面 URL');
md.push('- `cover-download.mjs <snapshot> <outDir> <manifest>` — 下载线上封面');
md.push('- `cover-compare.mjs <before> <after>` — 改动前后 state/分P/封面变化对比');
md.push('- `cover-sheet.py` / `cover-overview.py` / `cover-metrics.py` — 拼图与像素校验');
md.push('- `inject-bili-cookies.mjs` / `cdp-shot.mjs` / `cdp-window.mjs` — 环境与截图');
writeFileSync('.scratch/verify/REPORT.md', md.join('\n'), 'utf8');
console.log(`wrote .scratch/verify/summary.json and .scratch/verify/REPORT.md`);
console.log(JSON.stringify(summary.counts, null, 2));
