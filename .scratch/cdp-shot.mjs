// Capture the current viewport of the page as a PNG.
//
//   node cdp-shot.mjs <port> <out.png> [--full]
//
// Screenshots are the only reliable way to see what the creator centre actually rendered: the
// cover editor is a fixed-position overlay whose state lives in canvas bitmaps and blob URLs.

import { writeFileSync } from 'node:fs';

const [port, out, fullFlag] = process.argv.slice(2);
if (!port || !out) {
  console.error('usage: node cdp-shot.mjs <port> <out.png> [--full]');
  process.exit(2);
}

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
const page = targets.find((t) => t.type === 'page');
const socket = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
  socket.addEventListener('open', resolve);
  socket.addEventListener('error', () => reject(new Error('websocket failed')));
});
await rpc(socket, 'Page.enable', {});
const shot = await rpc(socket, 'Page.captureScreenshot', {
  format: 'png',
  captureBeyondViewport: fullFlag === '--full',
});
writeFileSync(out, Buffer.from(shot.data, 'base64'));
console.log(`wrote ${out}`);
socket.close();
