// Read one 稿件's edit-form state from the creator centre's own API: cover URLs, visibility, 分P.
//
//   https://member.bilibili.com/x/vupre/web/archive/view?aid=<aid>
//
// The public view API answers 62012 while a resubmitted 稿件 is re-reviewed, so this is the only
// authenticated source that still reports the cover the platform stored.

const aid = 117316058615994;
const r = await fetch(`https://member.bilibili.com/x/vupre/web/archive/view?aid=${aid}`, { credentials: 'include' });
const d = await r.json();
if (d.code !== 0) return { error: d.code, message: d.message };
const archive = d.data.archive || {};
const pick = (obj) => Object.fromEntries(Object.entries(obj).filter(([k, v]) => /cover|pic|state|hidden|title|ptime|ctime/i.test(k) && (v === null || typeof v !== 'object')));
return {
  archiveKeys: Object.keys(archive),
  archive: pick(archive),
  nested: {
    cover: archive.cover || null,
    cover43: archive.cover43 || archive.cover_43 || null,
    cover169: archive.cover169 || archive.cover_16_9 || null,
  },
  videos: {
    count: Array.isArray(d.data.videos) ? d.data.videos.length : archive.videos,
    first: Array.isArray(d.data.videos) && d.data.videos[0] ? Object.keys(d.data.videos[0]).slice(0, 20) : null,
    titles: Array.isArray(d.data.videos) ? d.data.videos.slice(0, 3).map((v) => ({ title: v.title, filename: v.filename, index: v.index })) : null,
  },
  state: archive.state,
  originState: d.data.origin_state,
  spaceHidden: d.data.space_hidden,
  showSpaceHidden: d.data.show_space_hidden,
  watermark: d.data.watermark,
  raw_archive_cover_fields: Object.fromEntries(Object.entries(archive).filter(([k]) => /cover/i.test(k))),
};
