import json, urllib.request, io
from pathlib import Path
import numpy as np
from PIL import Image

base = json.loads(Path('.scratch/state-baseline.json').read_text(encoding='utf-8'))
man = json.loads(Path('.scratch/cover-manifest.json').read_text(encoding='utf-8'))
by_bv = {i['bv']: i for i in man}
headers = {'User-Agent': 'Mozilla/5.0', 'Referer': 'https://www.bilibili.com/'}

def fetch(url):
    req = urllib.request.Request(url.replace('http:', 'https:'), headers=headers)
    return Image.open(io.BytesIO(urllib.request.urlopen(req, timeout=30).read())).convert('RGB')

def mae(a, b, size):
    ia = a.resize(size, Image.LANCZOS); ib = b.resize(size, Image.LANCZOS)
    return float(np.abs(np.asarray(ia, dtype=np.int16) - np.asarray(ib, dtype=np.int16)).mean())

rows = []
for row in base:
    arch = row.get('archive') or {}
    src = by_bv.get(row['bv'])
    if arch.get('cover') and src:
        try:
            old = fetch(arch['cover'])
            new_path = Path('.scratch/online') / (row['bv'] + '-16x9.jpg')
            new = Image.open(new_path).convert('RGB')
            expected = Image.open(src['cover169']).convert('RGB')
            rows.append((row['bv'], round(mae(expected, old, (480,270)),2), round(mae(expected, new, (480,270)),2)))
        except Exception as e:
            rows.append((row['bv'], 'err', str(e)))
for r in rows[:8]:
    print(r)
olds = [r[1] for r in rows if isinstance(r[1], (int,float))]
news = [r[2] for r in rows if isinstance(r[2], (int,float))]
print('n=', len(olds), 'old-vs-expected MAE mean=', round(sum(olds)/len(olds),2) if olds else None, 'new-vs-expected MAE mean=', round(sum(news)/len(news),3) if news else None)
