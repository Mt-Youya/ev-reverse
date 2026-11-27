// Box model and visibility for the cover editor's structural containers, so the layout can be
// reasoned about without guessing from pixel positions.

const selectors = [
  '.cover-editor',
  '.cover-editor-content',
  '.cover-editor-content-left',
  '.cover-editor-content-center',
  '.cover-editor-content-right',
  '.cover-editor-content-right-top',
  '.cover-editor-panel',
  '.cover-editor-panel-select',
  '.cover-editor-panel-drag',
  '.bcc-upload.cover-upload',
  '.bcc-upload-wrapper',
  '.cover-editor-preview',
  '.cover-editor-canvas',
  '.cover-app-preview-buttons',
  '.cover-phone-view',
  '.cover-editor-content-right-bottom',
  '.upload-text',
  '.sub-text',
  '.cover-editor-header',
  '.cover-editor-footer',
];
const rectOf = (el) => {
  const r = el.getBoundingClientRect();
  const cs = getComputedStyle(el);
  return {
    tag: el.tagName,
    cls: String(el.className || '').slice(0, 80),
    rect: [Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)],
    display: cs.display,
    pos: cs.position,
    overflowY: cs.overflowY,
    scrollTop: el.scrollTop,
    scrollHeight: el.scrollHeight,
  };
};

const out = {};
for (const sel of selectors) {
  out[sel] = Array.from(document.querySelectorAll(sel)).map(rectOf);
}

// The panel selector's children and the upload widget's nearest labelled ancestor chain.
const panelSelect = document.querySelector('.cover-editor-panel-select');
out.panelSelectChain = panelSelect
  ? (() => {
      const out2 = [];
      let n = panelSelect;
      for (let i = 0; n && i < 6; i++, n = n.parentElement) {
        out2.push({
          tag: n.tagName,
          cls: String(n.className || '').slice(0, 80),
          rect: (() => { const r = n.getBoundingClientRect(); return [Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)]; })(),
        });
      }
      return out2;
    })()
  : null;

// What the upload widget actually looks like: its own children with text.
const upload = document.querySelector('.bcc-upload.cover-upload');
out.uploadHtml = upload ? upload.outerHTML.slice(0, 2500) : null;

// Every element whose own text is 上传封面 / 拖拽图片或点击上传, with ancestry -- to see which panel
// they belong to (the 4:3 panel, the 16:9 panel, or one shared dropzone).
out.uploadTextChains = Array.from(document.querySelectorAll('*'))
  .filter((e) => e.children.length === 0 && /上传封面|拖拽图片或点击上传|4:3封面预览|16:9封面预览/.test(e.textContent || ''))
  .map((e) => {
    const chain = [];
    let n = e;
    for (let i = 0; n && i < 6; i++, n = n.parentElement) {
      chain.push(n.tagName.toLowerCase() + (typeof n.className === 'string' && n.className ? '.' + n.className.trim().split(/\s+/).slice(0, 2).join('.') : ''));
    }
    const r = e.getBoundingClientRect();
    return {
      text: (e.textContent || '').trim().slice(0, 30),
      rect: [Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)],
      chain: chain.join(' < '),
    };
  });

return out;
