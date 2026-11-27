// Replace the cover of one 稿件 through the creator centre's own editor, then submit the 稿件.
//
//   node cover-item.mjs <port> <manifest.json> <index> [outDir]
//
// Why this shape (learned the hard way on this task):
//  - biliup cannot change a cover without appending a new part, so the edit page is the only route.
//  - The editor holds both ratio canvases at once; the one with class "active" is the upload target.
//    Selecting a ratio means clicking its title bar -- the 首页推荐/个人空间 buttons on the right are
//    only a phone preview and do not change the target. An earlier attempt clicked those and so
//    uploaded the 4:3 art twice, leaving 16:9 (the cover B站 actually shows) untouched.
//  - The component starts its upload flow from the click that opens the file chooser, so directly
//    setting files on the hidden input does nothing. The chooser is intercepted, which also reports
//    the exact input node -- no guessing between slots, and no 0-byte phantom file if the path is
//    read inside node (PowerShell 5.1 mangles CJK paths).
//  - 立即投稿 only reacts to CDP-dispatched input, not to a synthetic DOM MouseEvent.
//
// Screenshots and the editor's own rendered crops are written to outDir as evidence.

import { writeFileSync, mkdirSync, readFileSync, existsSync, statSync } from 'node:fs';
import { join } from 'node:path';

const [port, manifestPath, indexArg, outArg] = process.argv.slice(2);
if (!port || !manifestPath || indexArg === undefined) {
  console.error('usage: node cover-item.mjs <port> <manifest.json> <index> [outDir]');
  process.exit(2);
}
const index = Number(indexArg);
const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
const item = manifest[index];
const outDir = outArg || join('.scratch', 'shots', `item${index}`);
mkdirSync(outDir, { recursive: true });

for (const key of ['cover43', 'cover169']) {
  if (!existsSync(item[key])) throw new Error(`missing ${key}: ${item[key]}`);
  console.log(`${key}: ${item[key]} (${statSync(item[key]).size} bytes)`);
}

let nextId = 0;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const log = (...args) => console.log(new Date().toISOString().slice(11, 19), ...args);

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

let events = [];
async function evaluate(socket, body) {
  const result = await rpc(socket, 'Runtime.evaluate', {
    expression: `(async () => { ${body} })()`,
    awaitPromise: true,
    returnByValue: true,
  });
  if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails).slice(0, 600));
  return result.result.value;
}

async function waitFor(socket, expression, timeoutMs, what) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (await evaluate(socket, `return !!(${expression});`)) return true;
    await sleep(500);
  }
  throw new Error(`timeout waiting for ${what}`);
}

async function realClick(socket, point) {
  await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mouseMoved', x: point.x, y: point.y });
  await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mousePressed', x: point.x, y: point.y, button: 'left', clickCount: 1 });
  await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mouseReleased', x: point.x, y: point.y, button: 'left', clickCount: 1 });
}

// Resolve a visible element to viewport coordinates, scrolling it into view first.
async function pointOf(socket, expression) {
  return evaluate(socket, `
    const el = (${expression});
    if (!el) return null;
    el.scrollIntoView({ block: 'center', inline: 'center' });
    await new Promise(r => setTimeout(r, 300));
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return null;
    return { x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) };
  `);
}

async function clickExpr(socket, expression, what) {
  const point = await pointOf(socket, expression);
  if (!point) throw new Error(`cannot find ${what}`);
  await realClick(socket, point);
}

async function shot(socket, name) {
  const data = await rpc(socket, 'Page.captureScreenshot', { format: 'png' });
  const file = join(outDir, `${name}.png`);
  writeFileSync(file, Buffer.from(data.data, 'base64'));
  return file;
}

// The editor's rendered crop for each ratio, straight off the fabric canvas.
async function cropHashes(socket) {
  return evaluate(socket, `
    const out = {};
    for (const [key, sel] of Object.entries({ '4x3': '.editor_4_3 canvas.lower-canvas', '16x9': '.editor_16_9 canvas.lower-canvas' })) {
      const c = document.querySelector(sel);
      if (!c) { out[key] = null; continue; }
      try {
        const url = c.toDataURL('image/png');
        out[key] = { length: url.length };
        window.__cropUrls = window.__cropUrls || {};
        window.__cropUrls[key] = url;
      } catch (error) { out[key] = 'TAINTED'; }
    }
    return out;
  `);
}

async function saveCrops(socket, name) {
  const urls = await evaluate(socket, `return (window.__cropUrls || {});`);
  const files = {};
  for (const [key, url] of Object.entries(urls)) {
    if (!url) continue;
    const file = join(outDir, `${name}-${key}.png`);
    writeFileSync(file, Buffer.from(url.split(',')[1], 'base64'));
    files[key] = file;
  }
  return files;
}

// Upload the given image into whichever ratio block is currently active.
async function uploadActiveSlot(socket, imagePath, ratioKey) {
  await rpc(socket, 'Page.setInterceptFileChooserDialog', { enabled: true });
  events = [];
  await clickExpr(
    socket,
    `document.querySelector('.cover-editor-panel-select .upload-area')`,
    'upload area',
  );
  let chooser = null;
  for (let wait = 0; wait < 50 && !chooser; wait++) {
    chooser = events.find((m) => m.method === 'Page.fileChooserOpened');
    if (!chooser) await sleep(200);
  }
  if (!chooser) throw new Error('upload area did not open a file chooser');
  log(`chooser opened (backendNodeId ${chooser.params.backendNodeId}), setting ${ratioKey} file`);
  await rpc(socket, 'DOM.setFileInputFiles', { files: [imagePath], backendNodeId: chooser.params.backendNodeId });
  // The app reads the file, uploads it, and repaints the crop canvas; 6s is comfortable at 1.5MB.
  await sleep(6500);
  events = [];
}

const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const page = targets.find((t) => t.type === 'page');
const socket = new WebSocket(page.webSocketDebuggerUrl);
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

const result = { index, bv: item.bv, label: item.label, steps: [] };
const step = (name, extra) => {
  result.steps.push({ name, ...(extra || {}) });
  log('step:', name, extra ? JSON.stringify(extra) : '');
};

try {
  // 1. Fresh edit page (any previous attempt is discarded).
  const aid = await evaluate(socket, `
    const r = await fetch('https://api.bilibili.com/x/web-interface/view?bvid=${item.bv}', { credentials: 'include' });
    const d = await r.json();
    return d.code === 0 ? String(d.data.aid) : null;
  `);
  if (!aid) throw new Error(`cannot resolve aid for ${item.bv}`);
  result.aid = aid;
  await rpc(socket, 'Page.navigate', { url: `https://member.bilibili.com/platform/upload/video/frame?aid=${aid}&type=edit` });
  await waitFor(socket, `document.querySelector('.cover-img')`, 60000, '.cover-img');
  await sleep(3000);
  step('edit page ready', { aid });

  // 2. Open the cover editor.
  await clickExpr(socket, `document.querySelector('.cover-img')`, '.cover-img');
  await waitFor(
    socket,
    `(() => { const d = document.querySelector('.cover-editor'); if (!d) return false; const r = d.getBoundingClientRect(); return r.width > 100 && r.height > 100; })()`,
    30000,
    'cover editor',
  );
  await sleep(2000);
  step('cover editor open', { screenshot: await shot(socket, '01-editor-open') });

  // 3. Upload 4:3 into the 4:3 block.
  await evaluate(socket, `
    const span = Array.from(document.querySelectorAll('.cover-editor-panel-canvas-title span')).find(s => s.textContent.includes('首页推荐封面'));
    span.click();
    await new Promise(r => setTimeout(r, 700));
  `);
  await cropHashes(socket);
  await uploadActiveSlot(socket, item.cover43, '4x3');
  const crop4 = await cropHashes(socket);
  result.crop4 = crop4;
  step('uploaded 4:3', { crops: crop4, screenshot: await shot(socket, '02-after-4x3') });

  // 4. Upload 16:9 into the 16:9 block.
  await evaluate(socket, `
    const span = Array.from(document.querySelectorAll('.cover-editor-panel-canvas-title span')).find(s => s.textContent.includes('个人空间封面'));
    span.click();
    await new Promise(r => setTimeout(r, 700));
  `);
  await uploadActiveSlot(socket, item.cover169, '16x9');
  const crop16 = await cropHashes(socket);
  result.crop16 = crop16;
  result.crops = await saveCrops(socket, 'crops-final');
  step('uploaded 16:9', { crops: crop16, screenshot: await shot(socket, '03-after-16x9') });

  // 5. 完成 -- if the editor thinks one ratio is unchanged it raises a sync prompt; both slots were
  // just replaced, so declining is correct, but record whatever it says.
  await clickExpr(
    socket,
    `document.querySelector('.cover-editor-content-right-bottom .submit')`,
    '完成 button',
  );
  await sleep(2500);
  const prompt = await evaluate(socket, `
    const texts = Array.from(document.querySelectorAll('.bcc-dialog, .bcc-dialog__wrap, [class*=dialog]'))
      .filter(e => { const r = e.getBoundingClientRect(); return r.width > 100 && r.height > 100; })
      .map(e => ({ cls: String(e.className || '').slice(0, 80), text: (e.innerText || '').trim().slice(0, 200) }))
      .filter(e => /同步|未修改|确认/.test(e.text));
    return texts;
  `);
  result.syncPrompt = prompt;
  if (prompt.length) {
    log('sync prompt:', JSON.stringify(prompt));
    await shot(socket, '04-sync-prompt');
    const buttons = await evaluate(socket, `
      return Array.from(document.querySelectorAll('button, .button, .bcc-button, [class*=btn]'))
        .filter(e => { const r = e.getBoundingClientRect(); return r.width > 10 && r.height > 10; })
        .map(e => ({ tag: e.tagName, cls: String(e.className || '').slice(0, 60), text: (e.innerText || '').trim().slice(0, 20) }));
    `);
    result.syncPromptButtons = buttons;
    // Decline: keep the two crops exactly as uploaded.
    const clicked = await evaluate(socket, `
      const want = /不同步|确认同步/;
      const btn = Array.from(document.querySelectorAll('button, .button, .bcc-button'))
        .filter(e => { const r = e.getBoundingClientRect(); return r.width > 10 && r.height > 10; })
        .find(e => want.test((e.innerText || '').trim()));
      if (!btn) return null;
      btn.click();
      await new Promise(r => setTimeout(r, 1200));
      return (btn.innerText || '').trim();
    `);
    result.syncPromptClicked = clicked;
    await sleep(2000);
  }

  // The editor may need a second 完成 after dismissing its own confirmation.
  const stillOpen = await evaluate(socket, `
    const d = document.querySelector('.cover-editor');
    if (!d) return false;
    const r = d.getBoundingClientRect();
    return r.width > 100 && r.height > 100;
  `);
  if (stillOpen) {
    log('editor still open, closing again');
    await clickExpr(socket, `document.querySelector('.cover-editor-content-right-bottom .submit')`, '完成 button (2)');
    await sleep(3000);
  }
  await shot(socket, '05-after-commit-dialog');
  const coverPreview = await evaluate(socket, `
    const img = document.querySelector('.cover-img img') || document.querySelector('.cover-img');
    return img ? { tag: img.tagName, src: (img.currentSrc || img.src || '').slice(0, 200), bg: getComputedStyle(img).backgroundImage.slice(0, 200) } : null;
  `);
  result.coverPreviewAfterDialog = coverPreview;
  step('cover dialog closed', { coverPreview });

  // 6. 立即投稿.
  await clickExpr(socket, `document.querySelector('.submit-add')`, '立即投稿');
  const submitted = await waitFor(
    socket,
    `document.body.innerText.includes('稿件投递成功') || /upload-manager/.test(location.href)`,
    90000,
    '稿件投递成功',
  ).catch(() => false);
  result.submitted = submitted;
  result.finalUrl = await evaluate(socket, `return location.href;`);
  result.finalShot = await shot(socket, '06-after-submit');
  step('submitted', { submitted, url: result.finalUrl });
  result.status = submitted ? 'ok' : 'unconfirmed';
} catch (error) {
  result.status = 'fail';
  result.error = error.message;
  log('FAILED:', error.message);
  try {
    result.errorShot = await shot(socket, '99-error');
    result.bodyTail = await evaluate(socket, `return (document.body.innerText || '').slice(-800);`);
  } catch {}
}

writeFileSync(join(outDir, 'result.json'), JSON.stringify(result, null, 2), 'utf8');
console.log(JSON.stringify(result, null, 2));
socket.close();
