// Resize the page's layout viewport so the cover editor fits on one screen.
//
//   node cdp-viewport.mjs <port> <width> <height>
//
// The automation window starts at roughly 800x600, which puts the dialog's 取消/完成 row below the
// fold and makes screenshots useless for judging what changed.

const [port, widthArg, heightArg] = process.argv.slice(2);
if (!port) {
  console.error('usage: node cdp-viewport.mjs <port> <width> <height>');
  process.exit(2);
}
const width = Number(widthArg || 1600);
const height = Number(heightArg || 1000);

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
await rpc(socket, 'Emulation.setDeviceMetricsOverride', {
  width,
  height,
  deviceScaleFactor: 1,
  mobile: false,
});
console.log(`viewport set to ${width}x${height}`);
socket.close();
