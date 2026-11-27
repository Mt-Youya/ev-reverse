"""Compare each 稿件's live cover against the poster that was delivered for its collection.

The 稿件's cover is a cropped, recompressed upload, so bytes never match. What does match is the
picture: both are reduced to a small greyscale grid and compared, which survives recompression and
scaling while still rejecting a completely different image (the vector fallback is a dark field with
a thin line graph, nothing like the isometric art).

Run:  python verify-covers.py
"""

import io
import json
import pathlib
import subprocess
import urllib.request

from PIL import Image

BILIUP = pathlib.Path.home() / ".biliup" / "bin" / "biliup.exe"
COOKIES = pathlib.Path.home() / ".biliup" / "cookies.json"
REPO = pathlib.Path(r"D:\Codes\github\ev-reverse")
MANIFEST = REPO / ".scratch" / "cover-manifest.json"


def signature(image: Image.Image) -> list[int]:
    small = image.convert("L").resize((16, 16), Image.LANCZOS)
    pixels = list(small.getdata())
    mean = sum(pixels) / len(pixels)
    return [1 if p > mean else 0 for p in pixels]


def distance(a: list[int], b: list[int]) -> float:
    return sum(x != y for x, y in zip(a, b)) / len(a)


def archive(bv: str) -> dict:
    raw = subprocess.run(
        [str(BILIUP), "-u", str(COOKIES), "show", bv],
        capture_output=True, text=True, encoding="utf-8", errors="replace",
    ).stdout
    return json.loads(raw[raw.find("{"):])


def fetch(url: str) -> Image.Image:
    request = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
    with urllib.request.urlopen(request, timeout=30) as response:
        return Image.open(io.BytesIO(response.read()))


def main() -> None:
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    rows = []
    for item in manifest:
        label = item["label"]
        folder = REPO / "verify_fresh" / "out" / item["collection"] / "封面"
        posters = []
        for suffix in ("16x9", "4x3"):
            path = folder / f"{label}-合集封面-{suffix}.png"
            if path.exists():
                posters.append(signature(Image.open(path)))
        if not posters:
            rows.append((label, item["bv"], "NO POSTER", None))
            continue
        try:
            data = archive(item["bv"])
            cover_url = (data.get("archive") or {}).get("cover") or ""
            state = (data.get("archive") or {}).get("state")
            if not cover_url:
                rows.append((label, item["bv"], f"NO COVER (state={state})", None))
                continue
            live = signature(fetch(cover_url))
            best = min(distance(live, p) for p in posters)
            verdict = "新插画" if best <= 0.30 else "不是新插画"
            rows.append((label, item["bv"], f"{verdict}  dist={best:.2f}  state={state}", best))
        except Exception as error:  # noqa: BLE001 - a network or parse failure is a row, not a crash
            rows.append((label, item["bv"], f"ERROR {error}", None))

    changed = [r for r in rows if r[2].startswith("新插画")]
    print(f"{len(changed)} / {len(rows)} 条稿件已是新插画\n")
    print(f"{'稿件':<26} {'BV':<14} 判定")
    for label, bv, verdict, _ in rows:
        print(f"{label:<26} {bv:<14} {verdict}")


if __name__ == "__main__":
    main()
