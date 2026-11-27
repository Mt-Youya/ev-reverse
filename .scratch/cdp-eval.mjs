// Evaluate a JS file in the already-open page and print the JSON result.
//
//   node cdp-eval.mjs <port> <script.js> [out.json]
//
// With out.json the result is written as UTF-8 (no BOM) instead of stdout: PowerShell's own
// redirection writes UTF-16, which node cannot parse back.
//
// The file is wrapped in an async function so it can await, and its return value is serialised --
// that keeps page-driving code out of the command line, where quoted selectors and Chinese text
// get mangled by the shell.

import { readFileSync } from 'node:fs';

const [port, file, outPath] = process.argv.slice(2);
if (!port || !file) {
  console.error('usage: node cdp-eval.mjs <port> <script.js> [out.json]');
  process.exit(2);
}
const body = readFileSync(file, 'utf8');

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
if (!page) {
  console.error('no page target');
  process.exit(2);
}
const socket = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
  socket.addEventListener('open', resolve);
  socket.addEventListener('error', () => reject(new Error('websocket failed')));
});

const result = await rpc(socket, 'Runtime.evaluate', {
  expression: `(async () => { ${body} })()`,
  awaitPromise: true,
  returnByValue: true,
  allowUnsafeEvalBlockedByCSP: true,
});
if (result.exceptionDetails) {
  console.error(JSON.stringify(result.exceptionDetails, null, 2));
  process.exit(1);
}
if (outPath) {
  const { writeFileSync } = await import('node:fs');
  writeFileSync(outPath, JSON.stringify(result.result.value, null, 2), 'utf8');
  console.log(`wrote ${outPath}`);
} else {
  console.log(JSON.stringify(result.result.value, null, 2));
}
socket.close();
