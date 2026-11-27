// Show the DOM around the two ratio preview blocks: the label, its container, and the siblings that
// make up each block. This is what tells the two slots apart structurally.

const label = (needle) =>
  Array.from(document.querySelectorAll('*')).find(
    (e) => e.children.length === 0 && (e.textContent || '').trim() === needle,
  );

const rectOf = (el) => {
  const r = el.getBoundingClientRect();
  return [Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)];
};
const describe = (el) => ({
  tag: el.tagName,
  cls: String(el.className && el.className.baseVal !== undefined ? el.className.baseVal : el.className || '').slice(0, 100),
  rect: rectOf(el),
  text: (el.innerText || '').trim().slice(0, 40),
  kids: el.children.length,
});

const out = {};
for (const [key, needle] of Object.entries({ a: '首页推荐封面（4:3）', b: '个人空间封面（16:9）' })) {
  const el = label(needle);
  if (!el) {
    out[key] = null;
    continue;
  }
  const chain = [];
  let n = el;
  for (let i = 0; n && i < 7; i++, n = n.parentElement) chain.push(describe(n));
  out[key] = { chain, siblings: Array.from(el.parentElement ? el.parentElement.children : []).map(describe) };
}

// The whole editing panel, two levels deep, with classes and rects.
const panel = document.querySelector('.cover-editor-panel');
const walk = (el, depth) => {
  if (depth > 2) return [];
  return Array.from(el.children).map((child) => ({ ...describe(child), children: walk(child, depth + 1) }));
};
out.panelTree = panel ? walk(panel, 0) : null;

// The upload row's siblings: what else sits on the panel-select row.
const select = document.querySelector('.cover-editor-panel-select');
out.selectRow = select ? Array.from(select.children).map(describe) : null;

return out;
