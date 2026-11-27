// Select a cover slot, upload one image into it, and report exactly what the editor now shows.
//
//   node cover-upload.mjs <port> <imagePath> <4x3|16x9> [outDir]
//
// The editor keeps both ratio canvases in the DOM at once. Only the block carrying class "active"
// receives the upload -- the tabs in the right-hand phone preview are *not* the editing target.
// That mismatch is what made an earlier attempt upload the same 4:3 art twice.
//
// outDir receives before/after PNGs decoded from each ratio's fabric canvas (lower-canvas), which
// is the rendered crop the editor is about to submit.

import { writeFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';

const [port, imagePath, ratio, outArg] = process.argv.slice(2);
if (!port || !imagePath || !ratio) {
  console.error('usage: node cover-upload.mjs <port> <imagePath> <4x3|16x9> [outDir]');
  process.exit(2);
}
const outDir = outArg || '.scratch/shots';

let nextId = 0;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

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

async function evaluate(socket, body) {
  const result = await rpc(socket, 'Runtime.evaluate', {
    expression: `(async () => { ${body} })()`,
    awaitPromise: true,
    returnByValue: true,
  });
  if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails).slice(0, 500));
  return result.result.value;
}

// Snapshot of the editor state that matters: which slot is active, and the rendered crop of each.
async function snapshot(socket, tag) {
  const state = await evaluate(socket, `
    const blocks = Array.from(document.querySelectorAll('.cover-editor-panel-canvas > div')).map((e) => ({
      cls: e.className,
      title: (e.querySelector('.cover-editor-panel-canvas-title span') || {}).textContent || '',
      imageCls: (e.querySelector('.cover-editor-panel-canvas-image') || {}).className || '',
    }));
    const canvasUrls = {};
    for (const [key, sel] of Object.entries({ '4x3': '.editor_4_3 canvas.lower-canvas', '16x9': '.editor_16_9 canvas.lower-canvas' })) {
      const c = document.querySelector(sel);
      if (!c) { canvasUrls[key] = null; continue; }
      try { canvasUrls[key] = c.toDataURL('image/png'); } catch (error) { canvasUrls[key] = 'TAINTED'; }
    }
    return { blocks, canvasUrls };
  `);
  mkdirSync(outDir, { recursive: true });
  const written = {};
  for (const [key, url] of Object.entries(state.canvasUrls)) {
    if (!url) continue;
    const file = join(outDir, `${tag}-${key}.png`);
    writeFileSync(file, Buffer.from(url.split(',')[1], 'base64'));
    written[key] = file;
  }
  return { blocks: state.blocks, written };
}

const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const page = targets.find((t) => t.type === 'page');
const socket = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
  socket.addEventListener('open', resolve);
  socket.addEventListener('error', () => reject(new Error('websocket failed')));
});
await rpc(socket, 'DOM.enable', {});
await rpc(socket, 'Page.enable', {});

const label = ratio === '16x9' ? '个人空间封面' : '首页推荐封面';
const before = await snapshot(socket, 'before');

// Select the slot by clicking its title: the active block is the upload target.
const selected = await evaluate(socket, `
  const span = Array.from(document.querySelectorAll('.cover-editor-panel-canvas-title span')).find(s => s.textContent.includes(${JSON.stringify(label)}));
  if (!span) return null;
  span.click();
  await new Promise(r => setTimeout(r, 700));
  return Array.from(document.querySelectorAll('.cover-editor-panel-canvas > div')).map(e => e.className);
`);

// The image input inside the upload widget of the editing panel (not the video input up the page).
const handle = await rpc(socket, 'Runtime.evaluate', {
  expression: `document.querySelector('.cover-editor-panel-select input[type=file][accept="image/png, image/jpeg"]')`,
  returnByValue: false,
});
if (!handle.result.objectId) throw new Error('image file input not found');
await rpc(socket, 'DOM.setFileInputFiles', { files: [imagePath], objectId: handle.result.objectId });
await sleep(5000);

const after = await snapshot(socket, 'after');

console.log(JSON.stringify({ ratio, selected, before, after }, null, 2));
socket.close();
