// Put biliup's cookies into a browser profile, so the creator centre can be driven without a QR
// scan by hand.
//
//   node inject-bili-cookies.mjs <port> [cookies.json]
//
// biliup's jar at ~/.biliup/cookies.json is refreshed by its own login and was still valid when
// this was written (the CLI uploaded successfully with it minutes earlier). The browser profile,
// by contrast, is disposable -- %TEMP% is cleaned, so after a couple of idle weeks the profile is
// gone and with it the session, even though the account is perfectly logged in.
//
// Setting the cookies is enough: SESSDATA authenticates, and bili_jct is the csrf token the creator
// centre's own JavaScript reads to sign its writes, which is why it is injected readable by script.

import { readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const [port, jarArg] = process.argv.slice(2);
if (!port) {
  console.error('usage: node inject-bili-cookies.mjs <port> [cookies.json]');
  process.exit(2);
}
const jarPath = jarArg || join(homedir(), '.biliup', 'cookies.json');
const jar = JSON.parse(readFileSync(jarPath, 'utf8'));
const cookies = jar.cookie_info?.cookies || jar.cookies || [];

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

await rpc(socket, 'Network.enable', {});

const payload = cookies.map((c) => ({
  name: c.name,
  value: String(c.value),
  domain: '.bilibili.com',
  path: '/',
  secure: true,
  httpOnly: false,
  sameSite: 'None',
}));
await rpc(socket, 'Network.setCookies', { cookies: payload });
console.log(`injected ${payload.length} cookie(s): ${payload.map((c) => c.name).join(', ')}`);

// Ask the site itself who it thinks we are -- a cookie that is present but rejected answers
// isLogin:false, and that is the difference between "injected" and "logged in".
const probe = await rpc(socket, 'Runtime.evaluate', {
  expression: `fetch('https://api.bilibili.com/x/web-interface/nav', {credentials: 'include'})
    .then(r => r.json()).then(d => JSON.stringify({
      code: d.code,
      isLogin: d.data && d.data.isLogin,
      uname: d.data && d.data.uname,
      mid: d.data && d.data.mid
    }))`,
  awaitPromise: true,
  returnByValue: true,
});
console.log(`nav: ${probe.result.value}`);
socket.close();
