// Upload one image through the editor's own file chooser, the way a human does it.
//
//   node cover-upload2.mjs <port> <manifest.json> <index> <4x3|16x9> [outDir]
//
// The image path is read from the manifest inside node on purpose: Windows PowerShell 5.1 reads
// UTF-8 files as ANSI, so any CJK path handed over as an argument arrives mangled and
// DOM.setFileInputFiles then attaches a 0-byte phantom file that the app silently ignores.
//
// Directly setting files on the hidden input had no visible effect either: the component's upload
// flow is started from the click (it captures which slot is active at that moment), so the click
// must come first. With Page.setInterceptFileChooserDialog the chooser event also names the exact
// input that the app opened, which removes any guesswork about which slot the file lands in.

import { writeFileSync, mkdirSync, readFileSync, existsSync, statSync } from 'node:fs';
import { join } from 'node:path';

const [port, manifestPath, indexArg, ratio, outArg] = process.argv.slice(2);
if (!port || !manifestPath || indexArg === undefined || !ratio) {
  console.error('usage: node cover-upload2.mjs <port> <manifest.json> <index> <4x3|16x9> [outDir]');
  process.exit(2);
}
const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
const item = manifest[Number(indexArg)];
const imagePath = ratio === '16x9' ? item.cover169 : item.cover43;
if (!existsSync(imagePath)) throw new Error(`missing image: ${imagePath}`);
console.log(`uploading ${imagePath} (${statSync(imagePath).size} bytes) into ${ratio}`);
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

async function realClick(socket, point) {
  await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mouseMoved', x: point.x, y: point.y });
  await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mousePressed', x: point.x, y: point.y, button: 'left', clickCount: 1 });
  await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mouseReleased', x: point.x, y: point.y, button: 'left', clickCount: 1 });
}

async function snapshot(socket, tag) {
  const state = await evaluate(socket, `
    const blocks = Array.from(document.querySelectorAll('.cover-editor-panel-canvas > div')).map((e) => ({
      cls: e.className,
      title: (e.querySelector('.cover-editor-panel-canvas-title span') || {}).textContent || '',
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
    if (!url || url === 'TAINTED') continue;
    const file = join(outDir, `${tag}-${key}.png`);
    writeFileSync(file, Buffer.from(url.split(',')[1], 'base64'));
    written[key] = file;
  }
  return { blocks: state.blocks, written };
}

const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const page = targets.find((t) => t.type === 'page');
const socket = new WebSocket(page.webSocketDebuggerUrl);
const events = [];
socket.addEventListener('message', (event) => {
  const message = JSON.parse(event.data);
  if (message.method) events.push(message);
});
await new Promise((resolve, reject) => {
  socket.addEventListener('open', resolve);
  socket.addEventListener('error', () => reject(new Error('websocket failed')));
});
await rpc(socket, 'DOM.enable', {});
await rpc(socket, 'Page.enable', {});
await rpc(socket, 'Network.enable', {});
await rpc(socket, 'Page.setInterceptFileChooserDialog', { enabled: true });

const label = ratio === '16x9' ? '个人空间封面' : '首页推荐封面';
const selected = await evaluate(socket, `
  const span = Array.from(document.querySelectorAll('.cover-editor-panel-canvas-title span')).find(s => s.textContent.includes(${JSON.stringify(label)}));
  if (!span) return null;
  span.click();
  await new Promise(r => setTimeout(r, 700));
  return Array.from(document.querySelectorAll('.cover-editor-panel-canvas > div')).map(e => e.className);
`);

const before = await snapshot(socket, 'chooser-before');

const point = await evaluate(socket, `
  const area = document.querySelector('.cover-editor-panel-select .upload-area');
  if (!area) return null;
  area.scrollIntoView({ block: 'center' });
  await new Promise(r => setTimeout(r, 300));
  const r = area.getBoundingClientRect();
  return { x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2), rect: [Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)] };
`);
if (!point) throw new Error('upload area not found');
await realClick(socket, point);

// The chooser event arrives with the backend node id of the input the app actually used.
let chooser = null;
for (let wait = 0; wait < 30 && !chooser; wait++) {
  chooser = events.find((m) => m.method === 'Page.fileChooserOpened');
  if (!chooser) await sleep(200);
}
if (!chooser) throw new Error('no file chooser was opened by the upload area');
await rpc(socket, 'DOM.setFileInputFiles', {
  files: [imagePath],
  backendNodeId: chooser.params.backendNodeId,
});
console.log(`chooser mode=${chooser.params.mode} backendNodeId=${chooser.params.backendNodeId}`);
await sleep(6000);

const after = await snapshot(socket, 'chooser-after');

const net = events
  .filter((m) => m.method === 'Network.requestWillBeSent')
  .map((m) => m.params.request.url)
  .filter((url) => !/^data:|\.(png|jpg|jpeg|webp|svg)(\?|$)/i.test(url) || /hdslb|bilibili/.test(url))
  .slice(-25);

const bodyText = await evaluate(socket, `return (document.body.innerText || '').slice(-1200);`);

console.log(JSON.stringify({ selected, before, after, point, net, bodyTail: bodyText.slice(-600) }, null, 2));
socket.close();
