// Replace a 稿件's cover with the two rendered posters, through the creator centre's own editor.
//
//   node set-bili-cover.mjs <port> <aid> <4x3.png> <16x9.png>
//
// Why the editor rather than an API: bilibili fixes the cover when the 稿件 is created, and the
// only documented way to change it is this dialog. It exposes one `input[type=file]` that accepts
// image/png and image/jpeg, with a 4:3 slot (首页推荐) and a 16:9 slot (个人空间), so each ratio is
// uploaded through the same input after switching tabs.
//
// The dialog is opened by clicking `.cover-img`; that is also where 封面设置 lives, which is how the
// selector was found. Nothing here submits the 稿件 -- changing the cover is a separate click, so
// this can be re-run safely if a step fails.

import { readFileSync, existsSync } from 'node:fs';

const [port, aid, p43, p169] = process.argv.slice(2);
if (!port || !aid || !p43 || !p169) {
  console.error('usage: node set-bili-cover.mjs <port> <aid> <4x3.png> <16x9.png>');
  process.exit(2);
}
for (const p of [p43, p169]) {
  if (!existsSync(p)) {
    console.error(`missing file: ${p}`);
    process.exit(2);
  }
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

async function evaluate(socket, expression) {
  const result = await rpc(socket, 'Runtime.evaluate', {
    expression: `(async () => { ${expression} })()`,
    awaitPromise: true,
    returnByValue: true,
  });
  if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails));
  return result.result.value;
}

// The file input has to be reached as a remote object: DOM.setFileInputFiles takes an objectId, and
// Runtime.evaluate with returnByValue cannot produce one.

const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const page = targets.find((t) => t.type === 'page');
const socket = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
  socket.addEventListener('open', resolve);
  socket.addEventListener('error', () => reject(new Error('websocket failed')));
});
await rpc(socket, 'DOM.enable', {});
await rpc(socket, 'Page.enable', {});

const url = `https://member.bilibili.com/platform/upload/video/frame?aid=${aid}&type=edit`;
await rpc(socket, 'Page.navigate', { url });
await new Promise((r) => setTimeout(r, 6000));

const opened = await evaluate(socket, `
  for (let i = 0; i < 40 && !document.querySelector('.cover-img'); i++) {
    await new Promise(s => setTimeout(s, 500));
  }
  const slot = document.querySelector('.cover-img');
  if (!slot) return false;
  slot.scrollIntoView({ block: 'center' });
  await new Promise(s => setTimeout(s, 400));
  for (const type of ['mouseover', 'mousedown', 'mouseup', 'click']) {
    slot.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, view: window }));
  }
  for (let i = 0; i < 30 && !document.querySelector('.cover-editor'); i++) {
    await new Promise(s => setTimeout(s, 400));
  }
  return !!document.querySelector('.cover-editor');
`);
console.log(`dialog opened: ${opened}`);
if (!opened) process.exit(1);

const imageInput = 'input[type=file][accept="image/png, image/jpeg"]';
async function setFile(path) {
  const handle = await rpc(socket, 'Runtime.evaluate', {
    expression: `document.querySelector('${imageInput}')`,
    returnByValue: false,
  });
  if (!handle.result.objectId) throw new Error('no image file input');
  await rpc(socket, 'DOM.setFileInputFiles', { files: [path], objectId: handle.result.objectId });
}

// 首页推荐 is the 4:3 slot and is where the dialog opens.
await setFile(p43);
await new Promise((r) => setTimeout(r, 4000));
console.log('uploaded 4:3');

const switched = await evaluate(socket, `
  const tabs = Array.from(document.querySelectorAll('.cover-app-preview-buttons .button'));
  const space = tabs.find(t => (t.innerText || '').includes('个人空间'));
  if (!space) return false;
  for (const type of ['mousedown', 'mouseup', 'click']) {
    space.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, view: window }));
  }
  await new Promise(s => setTimeout(s, 1500));
  return true;
`);
console.log(`switched to 个人空间: ${switched}`);
if (switched) {
  await setFile(p169);
  await new Promise((r) => setTimeout(r, 4000));
  console.log('uploaded 16:9');
}

const state = await evaluate(socket, `
  const dlg = document.querySelector('.cover-editor');
  return { open: !!dlg, text: dlg ? (dlg.innerText || '').replace(/\\s+/g, ' ').slice(0, 200) : '' };
`);
console.log(JSON.stringify(state));
socket.close();
