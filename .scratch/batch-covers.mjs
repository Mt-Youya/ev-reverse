// Replace the cover of every 稿件 in a manifest, through the creator centre's own editor.
//
//   node batch-covers.mjs <port> <manifest.json> [startIndex]
//
// Manifest: [{ collection, bv, label, cover43, cover169 }]; the aid is resolved here from the BV.
//
// Every click is dispatched as real input (Input.dispatchMouseEvent), not as a synthetic DOM
// MouseEvent. Measured on 2026-10-29: a synthetic click opened the cover dialog and the 完成 button
// reacted, but 立即投稿 did nothing at all -- no toast, no navigation, no error -- until the same
// spot was clicked through CDP. So one helper does all clicking, by selector or by button text.
//
// Flow per 稿件: edit page -> click 封面 -> upload 4:3 (首页推荐) -> click 个人空间 -> upload 16:9 ->
// 完成 -> decline the "16:9 未修改" sync prompt -> 完成 -> 立即投稿 -> wait for 稿件投递成功.

import { readFileSync, existsSync } from 'node:fs';

const [port, manifestPath, startArg] = process.argv.slice(2);
if (!port || !manifestPath) {
  console.error('usage: node batch-covers.mjs <port> <manifest.json> [startIndex]');
  process.exit(2);
}
const startIndex = Number(startArg || 0);
const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));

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
  if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails).slice(0, 300));
  return result.result.value;
}

async function waitFor(socket, expression, timeoutMs = 30000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (await evaluate(socket, `return !!(${expression});`)) return true;
    await sleep(700);
  }
  return false;
}

async function realClick(socket, point) {
  await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mouseMoved', x: point.x, y: point.y });
  await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mousePressed', x: point.x, y: point.y, button: 'left', clickCount: 1 });
  await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mouseReleased', x: point.x, y: point.y, button: 'left', clickCount: 1 });
}

// Click the first element matching a selector, or whose trimmed text equals/contains `text`.
async function click(socket, { selector, text, exact = true } = {}) {
  const point = await evaluate(socket, `
    const sel = ${JSON.stringify(selector || null)};
    const want = ${JSON.stringify(text || null)};
    const exact = ${exact};
    let el;
    if (sel) {
      el = document.querySelector(sel);
    } else {
      el = Array.from(document.querySelectorAll('button, div, span, a'))
        .filter(e => {
          const t = (e.innerText || '').trim();
          if (!t || t.length > 12) return false;
          return exact ? t === want : t.includes(want);
        })[0];
    }
    if (!el) return null;
    el.scrollIntoView({ block: 'center' });
    await new Promise(s => setTimeout(s, 300));
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return null;
    return { x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) };
  `);
  if (!point) return false;
  await realClick(socket, point);
  return true;
}

async function setFile(socket, path) {
  const handle = await rpc(socket, 'Runtime.evaluate', {
    expression: `document.querySelector('input[type=file][accept="image/png, image/jpeg"]')`,
    returnByValue: false,
  });
  if (!handle.result.objectId) throw new Error('no image file input');
  await rpc(socket, 'DOM.setFileInputFiles', { files: [path], objectId: handle.result.objectId });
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

const results = [];
for (let index = startIndex; index < manifest.length; index++) {
  const item = manifest[index];
  const tag = `${index + 1}/${manifest.length} ${item.label}`;
  if (!existsSync(item.cover43) || !existsSync(item.cover169)) {
    console.log(`SKIP ${tag}: cover file missing`);
    results.push({ ...item, status: 'skip' });
    continue;
  }
  try {
    const aid = await evaluate(socket, `
      const r = await fetch('https://api.bilibili.com/x/web-interface/view?bvid=${item.bv}', { credentials: 'include' });
      const d = await r.json();
      return d.code === 0 ? String(d.data.aid) : null;
    `);
    if (!aid) throw new Error(`cannot resolve aid for ${item.bv}`);

    await rpc(socket, 'Page.navigate', {
      url: `https://member.bilibili.com/platform/upload/video/frame?aid=${aid}&type=edit`,
    });
    if (!(await waitFor(socket, `document.querySelector('.cover-img')`, 45000))) {
      throw new Error('edit form never appeared');
    }
    await sleep(2500);

    if (!(await click(socket, { selector: '.cover-img' }))) throw new Error('no .cover-img');
    if (!(await waitFor(socket, `document.querySelector('.cover-editor') && document.querySelector('.cover-editor').offsetParent !== null`, 20000))) {
      throw new Error('cover editor never opened');
    }
    await sleep(1500);

    await setFile(socket, item.cover43);
    await sleep(4500);

    if (!(await click(socket, { text: '个人空间', exact: false }))) throw new Error('no 个人空间 tab');
    await sleep(1500);

    await setFile(socket, item.cover169);
    await sleep(4500);

    // 完成 can raise a "16:9 未修改, 是否同步" prompt; decline it so the real 16:9 poster is kept.
    // Visibility, not presence: the editor element stays in the DOM after it closes.
    const editorOpen = `const d = document.querySelector('.cover-editor'); return !!(d && d.offsetParent !== null);`;
    for (let attempt = 0; attempt < 3; attempt++) {
      if (!(await evaluate(socket, editorOpen))) break;
      if (!(await click(socket, { text: '完成' }))) throw new Error('no 完成 button');
      await sleep(2000);
      if (await click(socket, { text: '不同步', exact: false })) await sleep(1500);
    }
    if (await evaluate(socket, editorOpen)) {
      throw new Error('cover editor still open');
    }

    if (!(await click(socket, { selector: '.submit-add' }))) throw new Error('no submit button');
    await sleep(3000);

    const ok = await waitFor(socket, `
      document.body.innerText.includes('稿件投递成功') || location.href.includes('/upload-manager')
    `, 60000);
    console.log(`${ok ? 'OK  ' : 'MISS'} ${tag}`);
    results.push({ ...item, status: ok ? 'ok' : 'unconfirmed' });
  } catch (error) {
    console.log(`FAIL ${tag}: ${error.message}`);
    results.push({ ...item, status: 'fail', error: error.message });
  }
}

console.log('\n=== summary ===');
for (const r of results) console.log(`${r.status.padEnd(12)} ${r.bv} ${r.label}`);
socket.close();
