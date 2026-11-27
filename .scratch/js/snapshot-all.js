// Snapshot every 稿件's platform-side state: visibility, 分P count, and both cover URLs.
//
//   runs in the bilibili.com tab (authenticated, same-origin CORS)
//
// Reading this before and after an edit is how "只改封面" is actually checked: state (-50 仅自己可见
// etc.) and videos count must not move.

const item = JSON.parse(process.env.MANIFEST_ITEM_JSON || '{}');
const bvs = item.bvs || [];
const out = [];
for (const bv of bvs) {
  const row = { bv };
  try {
    const r = await fetch(`https://api.bilibili.com/x/web-interface/view?bvid=${bv}`, { credentials: 'include' });
    const d = await r.json();
    row.view = { code: d.code, message: d.message };
    if (d.code === 0) {
      row.aid = String(d.data.aid);
      row.title = d.data.title;
      row.videos = d.data.videos;
      row.state = d.data.state;
      row.pic = d.data.pic;
    }
  } catch (error) {
    row.viewError = error.message;
  }
  if (row.aid) {
    try {
      const r = await fetch(`https://member.bilibili.com/x/vupre/web/archive/view?aid=${row.aid}`, { credentials: 'include' });
      const d = await r.json();
      row.archive = d.code === 0
        ? {
            code: 0,
            state: d.data.archive.state,
            stateDesc: d.data.archive.state_desc,
            cover: d.data.archive.cover,
            cover43: d.data.archive.cover43,
            videos: Array.isArray(d.data.videos) ? d.data.videos.length : null,
            isSpaceHidden: d.data.archive.is_space_hidden,
            spaceHidden: d.data.space_hidden,
            originState: d.data.origin_state,
            title: d.data.archive.title,
            ptime: d.data.archive.ptime,
          }
        : { code: d.code, message: d.message };
    } catch (error) {
      row.archiveError = error.message;
    }
  }
  out.push(row);
}
return out;
