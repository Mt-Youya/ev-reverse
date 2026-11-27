// Diagnose the creator-centre cover editor DOM for one 稿件.
//
//   node cover-probe.mjs <port> <bv> [outJson]
//
// Navigates to the edit page, clicks the cover slot, and dumps everything needed to tell the two
// upload slots (首页推荐 4:3 / 个人空间 16:9) apart: every file input with its ancestry and
// visibility, the tab strip, and every image inside the editor with its src and rect.

const [port, bv, outArg] = process.argv.slice(2);
if (!port || !bv) {
  console.error('usage: node cover-probe.mjs <port> <bv> [outJson]');
  process.exit(2);
}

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

async function waitFor(socket, expression, timeoutMs = 30000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (await evaluate(socket, `return !!(${expression});`)) return true;
    await sleep(600);
  }
  return false;
}

async function realClick(socket, point) {
  await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mouseMoved', x: point.x, y: point.y });
  await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mousePressed', x: point.x, y: point.y, button: 'left', clickCount: 1 });
  await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mouseReleased', x: point.x, y: point.y, button: 'left', clickCount: 1 });
}

async function clickAt(socket, bodyExpr) {
  const point = await evaluate(socket, bodyExpr);
  if (!point) return false;
  await realClick(socket, point);
  return true;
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

const aid = await evaluate(socket, `
  const r = await fetch('https://api.bilibili.com/x/web-interface/view?bvid=${bv}', { credentials: 'include' });
  const d = await r.json();
  return d.code === 0 ? String(d.data.aid) : null;
`);
console.log(`aid=${aid}`);
await rpc(socket, 'Page.navigate', { url: `https://member.bilibili.com/platform/upload/video/frame?aid=${aid}&type=edit` });
console.log('waiting for .cover-img ...', await waitFor(socket, `document.querySelector('.cover-img')`, 60000));
await sleep(3000);

const opened = await clickAt(socket, `
  const el = document.querySelector('.cover-img');
  if (!el) return null;
  el.scrollIntoView({ block: 'center' });
  await new Promise(s => setTimeout(s, 400));
  const r = el.getBoundingClientRect();
  return { x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) };
`);
console.log('clicked .cover-img:', opened);
console.log('editor visible:', await waitFor(
  socket,
  `(() => { const d = document.querySelector('.cover-editor'); return d && d.offsetParent !== null; })()`,
  20000,
));
await sleep(2500);

const dump = await evaluate(socket, `
  const info = (el) => {
    if (!el) return null;
    const r = el.getBoundingClientRect();
    const cs = getComputedStyle(el);
    return {
      tag: el.tagName,
      cls: (el.className && el.className.toString ? el.className.toString() : '') .slice(0, 160),
      id: el.id || null,
      accept: el.getAttribute && el.getAttribute('accept'),
      type: el.type || null,
      rect: { x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.width), h: Math.round(r.height) },
      display: cs.display + '/' + cs.visibility + '/op=' + cs.opacity,
      offsetParent: el.offsetParent ? el.offsetParent.tagName + '.' + String(el.offsetParent.className || '').slice(0, 60) : null,
      attached: el.isConnected,
      path: (() => { const out = []; let n = el; for (let i = 0; n && i < 8; i++, n = n.parentElement) out.push(n.tagName.toLowerCase() + (n.className ? '.' + String(n.className).split(/\\s+/).slice(0,2).join('.') : '')); return out.join(' < '); })(),
    };
  };
  const allInputs = Array.from(document.querySelectorAll('input[type=file]')).map(info);
  const editor = document.querySelector('.cover-editor');
  const inEditor = editor ? Array.from(editor.querySelectorAll('input[type=file]')).map(info) : [];
  const tabs = Array.from(document.querySelectorAll('.cover-app-preview-buttons .button, .cover-app-preview-buttons button')).map(e => ({
    text: (e.innerText || '').trim(),
    cls: String(e.className || '').slice(0, 160),
    rect: (() => { const r = e.getBoundingClientRect(); return { x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.width), h: Math.round(r.height) }; })(),
    selected: e.className.includes('selected') || e.className.includes('active') || e.getAttribute('aria-selected') === 'true',
  }));
  const imgs = editor ? Array.from(editor.querySelectorAll('img')).map(e => ({
    cls: String(e.className || '').slice(0, 100),
    src: (e.currentSrc || e.src || '').slice(0, 160),
    natural: e.naturalWidth + 'x' + e.naturalHeight,
    rect: (() => { const r = e.getBoundingClientRect(); return { x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.width), h: Math.round(r.height) }; })(),
    visible: e.offsetParent !== null,
  })) : [];
  const canvases = editor ? Array.from(editor.querySelectorAll('canvas')).map(e => ({ cls: String(e.className || ''), w: e.width, h: e.height })) : [];
  const buttons = editor ? Array.from(editor.querySelectorAll('button, .button')).map(e => ({
    text: (e.innerText || '').trim().slice(0, 30),
    cls: String(e.className || '').slice(0, 120),
    rect: (() => { const r = e.getBoundingClientRect(); return { x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.width), h: Math.round(r.height) }; })(),
  })) : [];
  // One level of the structure: direct children of the editor with a hint of what they hold.
  const outline = editor ? Array.from(editor.querySelectorAll('*')).filter(e => {
    const r = e.getBoundingClientRect();
    return r.width > 20 && r.height > 20 && e.children.length > 0;
  }).slice(0, 120).map(e => {
    const r = e.getBoundingClientRect();
    return {
      d: e.tagName + '.' + String(e.className || '').split(/\\s+/).slice(0,3).join('.'),
      rect: [Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)],
      text: (e.innerText || '').trim().slice(0, 40),
      kids: e.children.length,
    };
  }) : [];
  return {
    url: location.href,
    frames: Array.from(document.querySelectorAll('iframe')).map(f => f.src),
    allInputCount: allInputs.length,
    allInputs,
    inEditorCount: inEditor.length,
    inEditor,
    tabs,
    tabStripText: (document.querySelector('.cover-app-preview-buttons') || {}).innerText || null,
    imgs,
    canvases,
    buttons,
    editorHtmlHead: editor ? editor.outerHTML.slice(0, 4000) : null,
    outline,
  };
`);

const json = JSON.stringify(dump, null, 2);
if (outArg) {
  const { writeFileSync } = await import('node:fs');
  writeFileSync(outArg, json);
  console.log(`wrote ${outArg} (${json.length} bytes)`);
} else {
  console.log(json);
}
socket.close();
