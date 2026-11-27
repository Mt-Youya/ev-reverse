// Snapshot every 稿件's platform-side state: visibility, 分P count, and both cover URLs.
//
//   node cover-snapshot.mjs <port> <manifest.json> <tag>
//
// Runs the HTTP calls inside an authenticated bilibili.com tab (same-origin CORS, cookies already
// injected). Writes .scratch/state-<tag>.json. Comparing two snapshots is how "只改封面" is checked:
// state (-50 仅自己可见, etc.) and 分P count must not move; the cover URLs must change.

import { readFileSync, writeFileSync } from 'node:fs';

const [port, manifestPath, tag] = process.argv.slice(2);
if (!port || !manifestPath || !tag) {
  console.error('usage: node cover-snapshot.mjs <port> <manifest.json> <tag>');
  process.exit(2);
}
const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
const bvs = manifest.map((item) => item.bv);

let nextId = 0;
function rpc(socket, method, params) {
  return new Promise((resolve, reject) => {
    const id = ++nextId;
    const onMessage = (event) => {
      const message = JSON.parse(event.data);
      if (message.id !== id) return;
      socket.removeEventListener('message', onMessage);
      if (message.error) reject(new Error(`${method}: ${JSON.stringify(message.error)}`));
      else resolve(message.result);
    };
    socket.addEventListener('message', onMessage);
    socket.send(JSON.stringify({ id, method, params }));
  });
}

const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const page = targets.find((t) => t.type === 'page' && /bilibili\.com/.test(t.url)) || targets.find((t) => t.type === 'page');
if (!page) {
  console.error('no usable page target; open https://www.bilibili.com first');
  process.exit(2);
}
const socket = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
  socket.addEventListener('open', resolve);
  socket.addEventListener('error', () => reject(new Error('websocket failed')));
});

const body = `
  const bvs = ${JSON.stringify(bvs)};
  const out = [];
  for (const bv of bvs) {
    const row = { bv };
    try {
      const r = await fetch('https://api.bilibili.com/x/web-interface/view?bvid=' + bv, { credentials: 'include' });
      const d = await r.json();
      row.view = { code: d.code, message: d.message };
      if (d.code === 0) {
        row.aid = String(d.data.aid);
        row.title = d.data.title;
        row.videos = d.data.videos;
        row.viewState = d.data.state;
        row.pic = d.data.pic;
      }
    } catch (error) { row.viewError = error.message; }
    if (row.aid) {
      // -702 is B站's own rate limiter, not a real answer; retry slowly before recording a miss.
      for (let attempt = 0; attempt < 4; attempt++) {
        try {
          const r = await fetch('https://member.bilibili.com/x/vupre/web/archive/view?aid=' + row.aid, { credentials: 'include' });
          const d = await r.json();
          if (d.code === -702 && attempt < 3) {
            await new Promise((res) => setTimeout(res, 3000));
            continue;
          }
          row.archive = d.code === 0 ? {
            state: d.data.archive.state,
            stateDesc: d.data.archive.state_desc,
            cover: d.data.archive.cover,
            cover43: d.data.archive.cover43,
            videos: Array.isArray(d.data.videos) ? d.data.videos.length : null,
            isSpaceHidden: d.data.archive.is_space_hidden,
            originState: d.data.origin_state,
            title: d.data.archive.title,
            ptime: d.data.archive.ptime,
          } : { code: d.code, message: d.message };
          break;
        } catch (error) { row.archiveError = error.message; }
      }
    }
    await new Promise((res) => setTimeout(res, 1200));
    out.push(row);
  }
  return out;
`;

const response = await rpc(socket, 'Runtime.evaluate', {
  expression: `(async () => { ${body} })()`,
  awaitPromise: true,
  returnByValue: true,
});
if (response.exceptionDetails) {
  console.error(JSON.stringify(response.exceptionDetails).slice(0, 800));
  process.exit(1);
}
const rows = response.result.value;
const file = `.scratch/state-${tag}.json`;
writeFileSync(file, JSON.stringify(rows, null, 2), 'utf8');
console.log(`wrote ${file} (${rows.length} rows)`);
for (const row of rows) {
  const archive = row.archive || {};
  console.log(
    `${row.bv} aid=${row.aid || '?'} view=${row.view ? row.view.code : '?'} state=${archive.state ?? '?'} (${archive.stateDesc || '?'}) videos=${archive.videos ?? '?'} title=${row.title || archive.title || '?'}`,
  );
}
socket.close();
