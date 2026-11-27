// Probe the creator-centre archive APIs for one aid and report which one still answers while the
// 稿件 is being re-reviewed, plus the cover URL fields it exposes.
//
// The public /x/web-interface/view returns 62012 ("审核中") right after a resubmit, so the online
// cover has to be read through an authenticated endpoint instead.

const aid = 117316058615994;
const endpoints = [
  `https://member.bilibili.com/x/web/archive/view?aid=${aid}`,
  `https://member.bilibili.com/x/vupre/web/archive/view?aid=${aid}`,
  `https://member.bilibili.com/x/web/archive/desc?aid=${aid}`,
  `https://member.bilibili.com/x/web/archive/list?aid=${aid}`,
  `https://member.bilibili.com/x/web/archive?aid=${aid}`,
];
const out = [];
for (const url of endpoints) {
  try {
    const r = await fetch(url, { credentials: 'include' });
    const text = await r.text();
    let data;
    try { data = JSON.parse(text); } catch { data = text.slice(0, 200); }
    out.push({
      url,
      http: r.status,
      code: data && data.code,
      message: data && data.message,
      dataKeys: data && data.data && typeof data.data === 'object' ? Object.keys(data.data).slice(0, 40) : null,
      coverFields: data && data.data && typeof data.data === 'object'
        ? Object.fromEntries(Object.entries(data.data).filter(([k, v]) => /cover|pic/i.test(k) && typeof v !== 'object'))
        : null,
      state: data && data.data && typeof data.data === 'object' ? data.data.state : undefined,
    });
  } catch (error) {
    out.push({ url, error: error.message });
  }
}
return out;
