// Download the platform-stored covers for every 稿件 in a snapshot, so they can be looked at.
//
//   node cover-download.mjs <snapshot.json> <outDir> [manifest.json]
//
// The URLs come from the creator centre's archive API (state-<tag>.json). A changed cover means a
// new image hash in the URL, so these files are exactly what viewers would get.

import { readFileSync, writeFileSync, mkdirSync, existsSync } from 'node:fs';
import { join } from 'node:path';

const [snapshotPath, outDirArg, manifestPath] = process.argv.slice(2);
if (!snapshotPath || !outDirArg) {
  console.error('usage: node cover-download.mjs <snapshot.json> <outDir> [manifest.json]');
  process.exit(2);
}
const outDir = outDirArg;
mkdirSync(outDir, { recursive: true });
const rows = JSON.parse(readFileSync(snapshotPath, 'utf8'));
const manifest = manifestPath && existsSync(manifestPath) ? JSON.parse(readFileSync(manifestPath, 'utf8')) : [];
const byBv = new Map(manifest.map((item) => [item.bv, item]));

const headers = { 'User-Agent': 'Mozilla/5.0', Referer: 'https://www.bilibili.com/' };
const results = [];

for (const row of rows) {
  const archive = row.archive || {};
  const label = row.title || archive.title || (byBv.get(row.bv) || {}).label || row.bv;
  const entry = { bv: row.bv, aid: row.aid, label, state: archive.state, stateDesc: archive.stateDesc, videos: archive.videos, covers: {} };
  for (const [ratio, url] of Object.entries({ '16x9': archive.cover, '4x3': archive.cover43 })) {
    if (!url) {
      entry.covers[ratio] = { error: 'no url' };
      continue;
    }
    const fileName = `${row.bv}-${ratio}.jpg`;
    const file = join(outDir, fileName);
    try {
      const response = await fetch(url.replace(/^http:/, 'https:'), { headers, redirect: 'follow' });
      const bytes = Buffer.from(await response.arrayBuffer());
      writeFileSync(file, bytes);
      entry.covers[ratio] = { file: file.replace(/\\/g, '/'), bytes: bytes.length, http: response.status, url };
      console.log(`${row.bv} ${ratio}: ${response.status} ${bytes.length} bytes -> ${fileName}`);
    } catch (error) {
      entry.covers[ratio] = { error: error.message, url };
      console.log(`${row.bv} ${ratio}: FAILED ${error.message}`);
    }
  }
  results.push(entry);
}

const reportPath = join(outDir, 'download-report.json');
writeFileSync(reportPath, JSON.stringify(results, null, 2), 'utf8');
console.log(`\nwrote ${reportPath} (${results.length} rows)`);
