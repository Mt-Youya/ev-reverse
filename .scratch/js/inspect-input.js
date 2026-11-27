// Take the image file input apart: does it hold our file, and what listeners does the app have on it?
// Used to explain why setting files produced no upload.

const input = document.querySelector('.cover-editor-panel-select input[type=file][accept="image/png, image/jpeg"]');
const describe = (e) => ({
  tag: e.tagName,
  accept: e.getAttribute('accept'),
  files: e.files ? Array.from(e.files).map((f) => ({ name: f.name, size: f.size, type: f.type })) : null,
  value: e.value,
  rect: (() => { const r = e.getBoundingClientRect(); return [Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)]; })(),
});
const out = { input: input ? describe(input) : null };

// Same node, via a fresh query just in case this component re-renders its input on every open.
out.allImageInputs = Array.from(document.querySelectorAll('input[type=file]'))
  .filter((e) => (e.getAttribute('accept') || '').includes('image'))
  .map(describe);

// Any blob <img> that appeared after the upload attempt would be the freshly read local file.
out.blobImgs = Array.from(document.querySelectorAll('img'))
  .filter((e) => (e.currentSrc || e.src || '').startsWith('blob:'))
  .map((e) => ({
    src: (e.currentSrc || e.src).slice(0, 80),
    natural: e.naturalWidth + 'x' + e.naturalHeight,
    visible: e.offsetWidth > 0,
    chain: (() => { const c = []; let n = e; for (let i = 0; n && i < 4; i++, n = n.parentElement) c.push(n.tagName.toLowerCase() + (typeof n.className === 'string' && n.className ? '.' + n.className.split(/\s+/)[0] : '')); return c.join(' < '); })(),
  }));

// The object behind the editor: fabric canvases are stored on the canvas element in some versions.
out.canvasProbe = Array.from(document.querySelectorAll('.cover-editor-panel-canvas-image canvas.lower-canvas')).map((c) => ({
  cls: c.parentElement ? c.parentElement.className : null,
  backing: c.width + 'x' + c.height,
  css: c.style.cssText.slice(0, 80),
  keys: Object.keys(c).slice(0, 20),
}));

return out;
