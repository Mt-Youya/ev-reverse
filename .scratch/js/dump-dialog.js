// Dump the cover editor's visible structure: text, controls, scroll containers, upload affordances.
// Returns a compact object; call it repeatedly while stepping through the dialog.

const dialogRoot = document.querySelector('.cover-editor') || document.body;
const rectOf = (el) => {
  const r = el.getBoundingClientRect();
  return { x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.width), h: Math.round(r.height) };
};
const visible = (el) => {
  const r = el.getBoundingClientRect();
  const cs = getComputedStyle(el);
  return r.width > 0 && r.height > 0 && cs.display !== 'none' && cs.visibility !== 'hidden' && Number(cs.opacity) > 0.01;
};
const pathOf = (el) => {
  const out = [];
  let n = el;
  for (let i = 0; n && i < 6; i++, n = n.parentElement) {
    out.push(n.tagName.toLowerCase() + (n.className && typeof n.className === 'string' ? '.' + n.className.trim().split(/\s+/).slice(0, 2).join('.') : ''));
  }
  return out.join(' < ');
};

const textNodes = Array.from(dialogRoot.querySelectorAll('*'))
  .filter((e) => visible(e) && e.children.length === 0 && (e.innerText || '').trim())
  .map((e) => ({ text: (e.innerText || '').trim().slice(0, 40), tag: e.tagName, cls: String(e.className || '').slice(0, 40), rect: rectOf(e), path: pathOf(e) }))
  .sort((a, b) => a.rect.y - b.rect.y || a.rect.x - b.rect.x);

const controls = Array.from(dialogRoot.querySelectorAll('button, input, [role=button], .button, .bcc-button, label'))
  .filter(visible)
  .map((e) => ({
    tag: e.tagName,
    type: e.type || null,
    text: (e.innerText || e.value || '').trim().slice(0, 40),
    cls: String(e.className || '').slice(0, 60),
    rect: rectOf(e),
    path: pathOf(e),
  }))
  .sort((a, b) => a.rect.y - b.rect.y || a.rect.x - b.rect.x);

const scrollables = Array.from(dialogRoot.querySelectorAll('*'))
  .filter((e) => {
    if (!visible(e)) return false;
    const cs = getComputedStyle(e);
    return /(auto|scroll)/.test(cs.overflowY) && e.scrollHeight > e.clientHeight + 4;
  })
  .map((e) => ({ cls: String(e.className || '').slice(0, 60), scrollTop: e.scrollTop, scrollHeight: e.scrollHeight, clientHeight: e.clientHeight, rect: rectOf(e) }));

const imgs = Array.from(dialogRoot.querySelectorAll('img'))
  .filter(visible)
  .map((e) => ({ cls: String(e.className || '').slice(0, 40), src: (e.currentSrc || e.src || '').slice(0, 120), natural: e.naturalWidth + 'x' + e.naturalHeight, rect: rectOf(e) }));

return {
  dialog: dialogRoot.className,
  titleText: (document.querySelector('.cover-editor-header, .cover-editor-title') || {}).innerText || null,
  textNodes,
  controls,
  scrollables,
  imgs,
  inputs: Array.from(document.querySelectorAll('input[type=file]')).map((e) => ({ accept: e.getAttribute('accept'), path: pathOf(e), visible: visible(e) })),
  tabStrip: Array.from(document.querySelectorAll('.cover-app-preview-buttons .button')).map((e) => ({ text: (e.innerText || '').trim(), cls: e.className, rect: rectOf(e) })),
};
