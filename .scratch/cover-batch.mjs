// Replace covers for a range of 稿件 through the creator centre's own editor.
//
//   node cover-batch.mjs <port> <manifest.json> <startIndex> <count> [outRoot]
//
// One fresh tab per 稿件 (created through /json/new, closed through /json/close). A tab left behind
// mid-edit has a beforeunload guard that freezes Runtime.evaluate; browser-initiated close bypasses
// it, so a failure in one 稿件 cannot wedge the rest of the run.
//
// Flow per 稿件, and why each step is the way it is:
//   1. /x/web-interface/view?bvid= -> aid, then the edit page.
//   2. click .cover-img -> 封面制作 dialog.
//   3. click a ratio's title bar to make it the active block (this is the upload target; the
//      首页推荐/个人空间 buttons on the right are only a phone preview).
//   4. real CDP click on the upload area, intercept the file chooser it opens, and attach the file to
//      the exact input the app reported. Setting files on the hidden input directly does nothing.
//   5. save the editor's rendered crop of each ratio as evidence, then 完成 / (sync prompt) / 立即投稿.
//   6. wait for 稿件投递成功 or a URL change.
//
// Results are appended to <outRoot>/results.json after every 稿件 so progress survives a crash.

import { writeFileSync, mkdirSync, readFileSync, existsSync, statSync } from 'node:fs';
import { join } from 'node:path';

const [port, manifestPath, startArg, countArg, outRootArg] = process.argv.slice(2);
if (!port || !manifestPath) {
  console.error('usage: node cover-batch.mjs <port> <manifest.json> <startIndex> <count> [outRoot]');
  process.exit(2);
}
const start = Number(startArg || 0);
const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
const count = countArg === undefined ? 1 : Number(countArg);
const outRoot = outRootArg || join('.scratch', 'shots', 'batch');
mkdirSync(outRoot, { recursive: true });
const resultsPath = join(outRoot, 'results.json');
const results = existsSync(resultsPath) ? JSON.parse(readFileSync(resultsPath, 'utf8')) : [];

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const log = (...args) => console.log(new Date().toISOString().slice(11, 19), ...args);

async function httpJson(path, method = 'GET') {
  const response = await fetch(`http://127.0.0.1:${port}${path}`, { method });
  const text = await response.text();
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
}

function makeRpc() {
  let nextId = 0;
  return function rpc(socket, method, params, timeoutMs = 25000) {
    return new Promise((resolve, reject) => {
      const id = ++nextId;
      const timer = setTimeout(() => {
        socket.removeEventListener('message', onMessage);
        reject(new Error(`${method} timed out after ${timeoutMs}ms`));
      }, timeoutMs);
      const onMessage = (event) => {
        const message = JSON.parse(event.data);
        if (message.id !== id) return;
        clearTimeout(timer);
        socket.removeEventListener('message', onMessage);
        if (message.error) reject(new Error(`${method}: ${JSON.stringify(message.error)}`));
        else resolve(message.result);
      };
      socket.addEventListener('message', onMessage);
      socket.send(JSON.stringify({ id, method, params }));
    });
  };
}
const rpc = makeRpc();

function connect(url) {
  return new Promise((resolve, reject) => {
    const socket = new WebSocket(url);
    socket.addEventListener('open', () => resolve(socket));
    socket.addEventListener('error', () => reject(new Error('websocket failed')));
  });
}

async function runItem(item, index) {
  const outDir = join(outRoot, `item${String(index).padStart(2, '0')}`);
  mkdirSync(outDir, { recursive: true });
  const result = { index, bv: item.bv, label: item.label, collection: item.collection, steps: [] };
  const step = (name, extra) => {
    result.steps.push({ name, at: new Date().toISOString(), ...(extra || {}) });
    log(`  ${name}`, extra ? JSON.stringify(extra).slice(0, 400) : '');
  };

  // Open the tab on a member.bilibili.com page, not about:blank: B站's API is CORS-allowlisted for
  // its own pages, and a blank tab has no origin to send credentials from ("Failed to fetch").
  const target = await httpJson(
    '/json/new?' + encodeURIComponent('https://member.bilibili.com/platform/upload/video/frame'),
    'PUT',
  );
  if (!target.webSocketDebuggerUrl) throw new Error(`could not create tab: ${JSON.stringify(target).slice(0, 200)}`);
  const targetId = target.id;
  const socket = await connect(target.webSocketDebuggerUrl);
  const events = [];
  socket.addEventListener('message', (event) => {
    const message = JSON.parse(event.data);
    if (!message.method) return;
    events.push(message);
    if (message.method === 'Page.javascriptDialogOpening') {
      log('  native dialog:', message.params.type, message.params.message.slice(0, 80));
      rpc(socket, 'Page.handleJavaScriptDialog', { accept: true }, 5000).catch(() => {});
    }
  });

  const evaluate = async (body) => {
    const response = await rpc(socket, 'Runtime.evaluate', {
      expression: `(async () => { ${body} })()`,
      awaitPromise: true,
      returnByValue: true,
    });
    if (response.exceptionDetails) throw new Error(JSON.stringify(response.exceptionDetails).slice(0, 600));
    return response.result.value;
  };
  const waitExpr = async (expression, timeoutMs, what) => {
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      if (await evaluate(`return !!(${expression});`)) return true;
      await sleep(500);
    }
    throw new Error(`timeout waiting for ${what}`);
  };
  const realClick = async (point) => {
    await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mouseMoved', x: point.x, y: point.y });
    await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mousePressed', x: point.x, y: point.y, button: 'left', clickCount: 1 });
    await rpc(socket, 'Input.dispatchMouseEvent', { type: 'mouseReleased', x: point.x, y: point.y, button: 'left', clickCount: 1 });
  };
  const clickExpr = async (expression, what) => {
    const point = await evaluate(`
      const el = (${expression});
      if (!el) return null;
      el.scrollIntoView({ block: 'center', inline: 'center' });
      await new Promise(r => setTimeout(r, 300));
      const r = el.getBoundingClientRect();
      if (r.width < 2 || r.height < 2) return null;
      return { x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) };
    `);
    if (!point) throw new Error(`cannot find ${what}`);
    await realClick(point);
  };
  const shot = async (name) => {
    const data = await rpc(socket, 'Page.captureScreenshot', { format: 'png' });
    const file = join(outDir, `${name}.png`);
    writeFileSync(file, Buffer.from(data.data, 'base64'));
    return file;
  };
  const crops = async () =>
    evaluate(`
      const out = {};
      for (const [key, sel] of Object.entries({ '4x3': '.editor_4_3 canvas.lower-canvas', '16x9': '.editor_16_9 canvas.lower-canvas' })) {
        const c = document.querySelector(sel);
        if (!c) { out[key] = null; continue; }
        try { out[key] = c.toDataURL('image/png'); } catch (error) { out[key] = null; }
      }
      return out;
    `);
  const saveCrops = async (name) => {
    const data = await crops();
    const files = {};
    for (const [key, url] of Object.entries(data)) {
      if (!url) continue;
      const file = join(outDir, `${name}-${key}.png`);
      writeFileSync(file, Buffer.from(url.split(',')[1], 'base64'));
      files[key] = file;
    }
    return files;
  };

  // Attach one image to the active ratio block: the upload flow starts from the click, so the click
  // must come first; the intercepted chooser names the exact input the app opened. The slot's own
  // fabric canvas must visibly change before this returns -- otherwise a silently ignored upload
  // would be submitted as "success" (exactly how the earlier attempt lost the 16:9 cover).
  const upload = async (imagePath, ratioKey) => {
    if (!existsSync(imagePath)) throw new Error(`missing ${ratioKey} image: ${imagePath}`);
    const beforeCrops = await crops();
    const selector = ratioKey === '16x9' ? '16x9' : '4x3';
    await rpc(socket, 'Page.setInterceptFileChooserDialog', { enabled: true });
    const mark = events.length;
    await clickExpr(`document.querySelector('.cover-editor-panel-select .upload-area')`, `${ratioKey} upload area`);
    let chooser = null;
    for (let wait = 0; wait < 60 && !chooser; wait++) {
      chooser = events.slice(mark).find((m) => m.method === 'Page.fileChooserOpened');
      if (!chooser) await sleep(200);
    }
    if (!chooser) throw new Error('upload area did not open a file chooser');
    await rpc(socket, 'DOM.setFileInputFiles', { files: [imagePath], backendNodeId: chooser.params.backendNodeId });
    log(`  ${ratioKey} file attached (${statSync(imagePath).size} bytes)`);
    let changed = false;
    for (let wait = 0; wait < 20 && !changed; wait++) {
      await sleep(1000);
      const now = await crops();
      changed = !!now[selector] && now[selector] !== beforeCrops[selector];
    }
    if (!changed) throw new Error(`${ratioKey} canvas did not change after upload`);
    await sleep(1500);
  };

  try {
    await rpc(socket, 'DOM.enable', {});
    await rpc(socket, 'Page.enable', {});
    await rpc(socket, 'Network.enable', {});

    // Let the landing page finish loading: the aid lookup runs in that page's origin.
    for (let wait = 0; wait < 60; wait++) {
      if ((await evaluate(`return document.readyState;`)) === 'complete') break;
      await sleep(500);
    }

    let aid = null;
    for (let attempt = 0; attempt < 3 && !aid; attempt++) {
      aid = await evaluate(`
        const r = await fetch('https://api.bilibili.com/x/web-interface/view?bvid=${item.bv}', { credentials: 'include' });
        const d = await r.json();
        return d.code === 0 ? String(d.data.aid) : null;
      `).catch(() => null);
      if (!aid) await sleep(1500);
    }
    if (!aid) throw new Error(`cannot resolve aid for ${item.bv}`);
    result.aid = aid;

    await rpc(socket, 'Page.navigate', { url: `https://member.bilibili.com/platform/upload/video/frame?aid=${aid}&type=edit` });
    await waitExpr(`document.querySelector('.cover-img')`, 60000, '.cover-img');
    await sleep(3000);
    step('edit page ready', { aid, screenshot: await shot('01-edit-page') });

    await clickExpr(`document.querySelector('.cover-img')`, '.cover-img');
    await waitExpr(
      `(() => { const d = document.querySelector('.cover-editor'); if (!d) return false; const r = d.getBoundingClientRect(); return r.width > 100 && r.height > 100; })()`,
      30000,
      'cover editor',
    );
    await sleep(2000);
    step('cover editor open', { screenshot: await shot('02-editor-open') });

    // 4:3 first.
    await evaluate(`
      const span = Array.from(document.querySelectorAll('.cover-editor-panel-canvas-title span')).find(s => s.textContent.includes('首页推荐封面'));
      span.click();
      await new Promise(r => setTimeout(r, 800));
    `);
    await upload(item.cover43, '4x3');
    step('uploaded 4x3', { crops: await saveCrops('03-4x3'), screenshot: await shot('04-after-4x3') });

    // Then 16:9 -- the one B站 actually shows as the 稿件 cover.
    await evaluate(`
      const span = Array.from(document.querySelectorAll('.cover-editor-panel-canvas-title span')).find(s => s.textContent.includes('个人空间封面'));
      span.click();
      await new Promise(r => setTimeout(r, 800));
    `);
    await upload(item.cover169, '16x9');
    step('uploaded 16x9', { crops: await saveCrops('05-16x9'), screenshot: await shot('06-after-16x9') });

    // 完成. Both slots were replaced, so any "16:9 未修改" prompt would be a bug -- record it.
    await clickExpr(`document.querySelector('.cover-editor-content-right-bottom .submit')`, '完成');
    await sleep(2500);
    const prompt = await evaluate(`
      return Array.from(document.querySelectorAll('button, .button, .bcc-button'))
        .filter(e => { const r = e.getBoundingClientRect(); return r.width > 10 && r.height > 10; })
        .map(e => (e.innerText || '').trim())
        .filter(t => t && t.length < 20);
    `);
    result.dialogButtons = prompt;
    const syncHit = (prompt || []).some((t) => /不同步|确认同步/.test(t));
    if (syncHit) {
      log('  sync prompt appeared:', JSON.stringify(prompt));
      result.syncPrompt = prompt;
      await shot('07-sync-prompt');
      const clicked = await evaluate(`
        const btn = Array.from(document.querySelectorAll('button, .button, .bcc-button'))
          .filter(e => { const r = e.getBoundingClientRect(); return r.width > 10 && r.height > 10; })
          .find(e => /不同步|确认同步/.test((e.innerText || '').trim()));
        if (!btn) return null;
        btn.click();
        await new Promise(r => setTimeout(r, 1200));
        return (btn.innerText || '').trim();
      `);
      result.syncPromptClicked = clicked;
      await sleep(2500);
    }

    const stillOpen = await evaluate(`
      const d = document.querySelector('.cover-editor');
      if (!d) return false;
      const r = d.getBoundingClientRect();
      return r.width > 100 && r.height > 100;
    `);
    if (stillOpen) {
      log('  editor still open after 完成, closing again');
      await clickExpr(`document.querySelector('.cover-editor-content-right-bottom .submit')`, '完成 (retry)');
      await sleep(3000);
    }
    result.coverAfterDialog = await evaluate(`
      const img = document.querySelector('.cover-img img');
      return img ? { src: (img.currentSrc || img.src || '').slice(0, 200), natural: img.naturalWidth + 'x' + img.naturalHeight } : null;
    `);
    await shot('08-dialog-closed');

    await clickExpr(`document.querySelector('.submit-add')`, '立即投稿');
    const submitted = await waitExpr(
      `document.body.innerText.includes('稿件投递成功') || /upload-manager/.test(location.href)`,
      90000,
      '稿件投递成功',
    ).catch(() => false);
    result.submitted = submitted;
    result.finalUrl = await evaluate(`return location.href;`);
    result.finalShot = await shot('09-after-submit');
    step('submitted', { submitted, url: result.finalUrl });
    result.status = submitted ? 'ok' : 'unconfirmed';
  } catch (error) {
    result.status = 'fail';
    result.error = error.message;
    log('  FAILED:', error.message);
    try {
      result.errorShot = await shot('99-error');
      result.bodyTail = await evaluate(`return (document.body.innerText || '').slice(-600);`);
    } catch {}
  } finally {
    try {
      socket.close();
    } catch {}
    try {
      await httpJson(`/json/close/${targetId}`);
    } catch {}
  }
  return result;
}

for (let offset = 0; offset < count; offset++) {
  const index = start + offset;
  if (index >= manifest.length) break;
  const item = manifest[index];
  log(`=== ${index + 1}/${manifest.length} ${item.label} (${item.bv})`);
  let result;
  try {
    result = await runItem(item, index);
  } catch (error) {
    result = { index, bv: item.bv, label: item.label, status: 'fail', error: error.message };
    log('  outer failure:', error.message);
  }
  results.push(result);
  writeFileSync(resultsPath, JSON.stringify(results, null, 2), 'utf8');
  log(`=== ${item.label}: ${result.status}`);
  if (offset < count - 1) await sleep(1500);
}

const summary = results.slice(-count);
console.log(JSON.stringify({ done: summary.map((r) => ({ index: r.index, label: r.label, status: r.status, error: r.error || null })) }, null, 2));
