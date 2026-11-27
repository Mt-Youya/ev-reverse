// Dismiss whatever JavaScript dialog is blocking the page (typically the "离开此网站?" beforeunload
// confirmation left behind by an open editor, which freezes Runtime.evaluate and Page.captureScreenshot).
//
//   node cdp-clear-dialog.mjs <port> [accept|dismiss]

const [port, modeArg] = process.argv.slice(2);
const accept = modeArg !== 'dismiss';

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
let opened = null;
socket.addEventListener('message', (event) => {
  const message = JSON.parse(event.data);
  if (message.method === 'Page.javascriptDialogOpening') opened = message.params;
});
// Ask for the current dialog state; harmless when none is showing.
const deadline = Date.now() + 3000;
try {
  await Promise.race([
    rpc(socket, 'Page.handleJavaScriptDialog', { accept }),
    new Promise((resolve) => setTimeout(resolve, 2000)),
  ]);
  console.log(`handleJavaScriptDialog(${accept}) sent`);
} catch (error) {
  console.log(`no dialog to handle: ${error.message}`);
}
await new Promise((r) => setTimeout(r, 500));
console.log('dialogSeen:', JSON.stringify(opened));
socket.close();
