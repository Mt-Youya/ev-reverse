const before = Array.from(document.querySelectorAll('.cover-editor-panel-canvas > div')).map(e => e.className);
const span = Array.from(document.querySelectorAll('.cover-editor-panel-canvas-title span')).find(s => s.textContent.includes('个人空间封面'));
if (!span) return { error: 'label not found' };
span.click();
await new Promise(r => setTimeout(r, 800));
const after = Array.from(document.querySelectorAll('.cover-editor-panel-canvas > div')).map(e => e.className);
const uploadParent = document.querySelector('.bcc-upload.cover-upload');
return { before, after, uploadVisible: uploadParent ? uploadParent.offsetWidth : null };
