// Resize the automation window for real (not an emulation override), so the larger layout survives
// across CDP sessions -- every helper script here opens its own connection.
//
//   node cdp-window.mjs <port> <width> <height>

const [port, widthArg, heightArg] = process.argv.slice(2);
if (!port) {
  console.error('usage: node cdp-window.mjs <port> <width> <height>');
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

const version = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
const socket = new WebSocket(version.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
  socket.addEventListener('open', resolve);
  socket.addEventListener('error', () => reject(new Error('websocket failed')));
});

const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const page = targets.find((t) => t.type === 'page');
const { windowId } = await rpc(socket, 'Browser.getWindowForTarget', { targetId: page.id });
await rpc(socket, 'Browser.setWindowBounds', { windowId, bounds: { width, height, windowState: 'normal' } });
const after = await rpc(socket, 'Browser.getWindowBounds', { windowId });
console.log(`window ${windowId}: ${JSON.stringify(after.bounds)}`);
socket.close();
