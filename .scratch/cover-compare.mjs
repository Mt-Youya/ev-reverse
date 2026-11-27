// Compare two platform-state snapshots: visibility, 分P count, and cover URLs before vs after.
//
//   node cover-compare.mjs <state-before.json> <state-after.json>
//
// "只改封面" is only true if state and videos stayed identical while the cover URLs changed. Items
// whose baseline cover was already replaced (edited before the snapshot was taken) show as n/a and
// rely on the visual sheet instead.

import { readFileSync } from 'node:fs';

const [beforePath, afterPath] = process.argv.slice(2);
if (!beforePath || !afterPath) {
  console.error('usage: node cover-compare.mjs <state-before.json> <state-after.json>');
  process.exit(2);
}
const before = JSON.parse(readFileSync(beforePath, 'utf8'));
const after = JSON.parse(readFileSync(afterPath, 'utf8'));
const byBv = new Map(before.map((row) => [row.bv, row]));

const norm = (url) => (url || '').replace(/^https?:/, '');
const rows = [];
let changed = 0;
let sameCover = 0;
let unknown = 0;

for (const [index, afterRow] of after.entries()) {
  const beforeRow = byBv.get(afterRow.bv) || {};
  const beforeArchive = beforeRow.archive || {};
  const afterArchive = afterRow.archive || {};
  const beforeCover = norm(beforeArchive.cover || beforeRow.pic);
  const afterCover = norm(afterArchive.cover || afterRow.pic);
  const beforeCover43 = norm(beforeArchive.cover43);
  const afterCover43 = norm(afterArchive.cover43);
  const stateBefore = beforeArchive.state ?? beforeRow.viewState;
  const stateAfter = afterArchive.state ?? afterRow.viewState;
  const videosBefore = beforeArchive.videos ?? beforeRow.videos;
  const videosAfter = afterArchive.videos ?? afterRow.videos;

  let coverStatus;
  if (!beforeCover) coverStatus = 'n/a';
  else if (beforeCover === afterCover) coverStatus = 'UNCHANGED';
  else coverStatus = 'changed';
  if (coverStatus === 'changed') changed += 1;
  else if (coverStatus === 'UNCHANGED') sameCover += 1;
  else unknown += 1;

  const cover43Status = !beforeCover43
    ? 'n/a'
    : beforeCover43 === afterCover43
      ? 'UNCHANGED'
      : 'changed';

  rows.push({
    index: index + 1,
    bv: afterRow.bv,
    label: afterRow.label || afterRow.title || afterRow.bv,
    stateBefore,
    stateAfter,
    stateDesc: afterArchive.stateDesc || '',
    stateSame: String(stateBefore ?? '') === String(stateAfter ?? '') || stateBefore === undefined,
    videosBefore,
    videosAfter,
    videosSame: String(videosBefore ?? '') === String(videosAfter ?? '') || videosBefore === undefined,
    cover169: coverStatus,
    cover43: cover43Status,
    afterCover,
    afterCover43,
  });
}

console.log('idx  bv               label                state before->after   videos before->after  16:9      4:3');
for (const row of rows) {
  console.log(
    `${String(row.index).padStart(3)}  ${row.bv}  ${String(row.label).padEnd(20).slice(0, 20)}  ${String(row.stateBefore)}->${String(row.stateAfter)}  ${String(row.videosBefore)}->${String(row.videosAfter)}  ${row.cover169.padEnd(9)}  ${row.cover43}`,
  );
}

const badStates = rows.filter((row) => !row.stateSame);
const badVideos = rows.filter((row) => !row.videosSame);
console.log(`\n16:9 cover changed: ${changed}, unchanged: ${sameCover}, no baseline: ${unknown}`);
console.log(`state changed: ${badStates.length}${badStates.length ? ' -> ' + badStates.map((r) => r.bv).join(', ') : ''}`);
console.log(`videos changed: ${badVideos.length}${badVideos.length ? ' -> ' + badVideos.map((r) => r.bv).join(', ') : ''}`);
const report = {
  summary: {
    total: rows.length,
    cover169Changed: changed,
    cover169Unchanged: sameCover,
    cover169NoBaseline: unknown,
    stateChanged: badStates.map((row) => row.bv),
    videosChanged: badVideos.map((row) => row.bv),
  },
  rows,
};
const out = '.scratch/state-compare.json';
const { writeFileSync } = await import('node:fs');
writeFileSync(out, JSON.stringify(report, null, 2), 'utf8');
console.log(`wrote ${out}`);
