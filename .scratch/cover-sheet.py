"""Build verification contact sheets: expected cover art next to the cover B站 now serves.

    python cover-sheet.py <download-report.json> <manifest.json> <outDir>

Grid of 3x4 稿件 per sheet. Each cell stacks the expected rendered art over the downloaded online
cover, so a human can see whether they are the same picture. Two ratio families (16:9 / 4:3).

No perceptual hashing here on purpose: these covers share a dark background and a common layout, and
16x16 grey hashes were measured to be useless on this set (right pair 0.18, wrong pair 0.19). The
check is a pixel-by-pixel look.
"""

import json
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

FONT = "C:/Windows/Fonts/msyh.ttc"
FONT_BOLD = "C:/Windows/Fonts/msyhbd.ttc"
BG = (26, 28, 34)
PANEL = (40, 42, 50)
FG = (236, 236, 236)
DIM = (150, 152, 160)
BAD = (210, 60, 60)

CELL_W, CELL_H = 356, 214
GAP = 16
MARGIN = 24
COLS = 3
ROWS_PER_SHEET = 4


def load(path):
    with open(path, "r", encoding="utf-8") as handle:
        return json.load(handle)


def fit(path, box):
    if not path or not Path(path).exists():
        return None
    image = Image.open(path).convert("RGB")
    image.thumbnail(box, Image.LANCZOS)
    return image


def paste(canvas, draw, x, y, img, label):
    draw.rectangle([x, y, x + CELL_W, y + CELL_H], fill=PANEL, outline=(72, 74, 84))
    if img is None:
        draw.rectangle([x + 6, y + 6, x + CELL_W - 6, y + CELL_H - 6], outline=BAD, width=3)
        draw.text((x + 14, y + 14), "MISSING", font=font_small, fill=BAD)
        return
    canvas.paste(img, (x + (CELL_W - img.width) // 2, y + (CELL_H - img.height) // 2))


def draw_sheet(items, ratio, out_path):
    # Each 稿件 gets a cell with two stacked images: expected (top) and online (bottom).
    stack_h = CELL_H
    label_h = 46
    cell_total = stack_h * 2 + label_h + 10
    width = MARGIN * 2 + COLS * CELL_W + (COLS - 1) * GAP
    height = MARGIN * 2 + 44 + ROWS_PER_SHEET * (cell_total + GAP)
    canvas = Image.new("RGB", (width, height), BG)
    draw = ImageDraw.Draw(canvas)
    draw.text(
        (MARGIN, MARGIN),
        f"{ratio} 封面核验 — 上：交付期望图（AI 插画） / 下：B站线上实际封面",
        font=font_title,
        fill=FG,
    )
    for index, entry in enumerate(items):
        col = index % COLS
        row = index // COLS
        x = MARGIN + col * (CELL_W + GAP)
        y = MARGIN + 44 + row * (cell_total + GAP)
        expected = fit(entry.get("expected"), (CELL_W - 8, CELL_H - 8))
        online = fit(entry.get("online"), (CELL_W - 8, CELL_H - 8))
        paste(canvas, draw, x, y, expected, "expected")
        paste(canvas, draw, x, y + stack_h + 6, online, "online")
        header = f'{entry["index"]:02d} · {entry["label"]}'
        draw.text((x + 4, y + stack_h * 2 + 12), header, font=font, fill=FG)
        meta = f'{entry["bv"]} · {entry["state"] or "?"} · {entry.get("videos") if entry.get("videos") is not None else "?"}P'
        draw.text((x + 4, y + stack_h * 2 + 12 + 20), meta, font=font_small, fill=DIM)
    canvas.save(out_path)
    print(f"wrote {out_path} ({width}x{height})")


def main():
    report_path, manifest_path, out_dir = sys.argv[1:4]
    rows = load(report_path)
    manifest = load(manifest_path)
    by_bv = {item.get("bv"): item for item in manifest}
    Path(out_dir).mkdir(parents=True, exist_ok=True)

    for ratio in ("16x9", "4x3"):
        items = []
        for index, row in enumerate(rows, 1):
            source = by_bv.get(row["bv"], {})
            cover = row.get("covers", {}).get(ratio) or {}
            items.append(
                {
                    "index": index,
                    "bv": row["bv"],
                    "label": row.get("label") or source.get("label") or row["bv"],
                    "state": row.get("stateDesc") or (f'state={row.get("state")}' if row.get("state") is not None else ""),
                    "videos": row.get("videos"),
                    "expected": source.get("cover169" if ratio == "16x9" else "cover43"),
                    "online": cover.get("file"),
                }
            )
        for sheet in range(0, len(items), COLS * ROWS_PER_SHEET):
            chunk = items[sheet:sheet + COLS * ROWS_PER_SHEET]
            number = sheet // (COLS * ROWS_PER_SHEET) + 1
            draw_sheet(chunk, ratio, str(Path(out_dir) / f"verify-{ratio}-{number}.png"))


font = ImageFont.truetype(FONT, 18)
font_small = ImageFont.truetype(FONT, 15)
font_title = ImageFont.truetype(FONT_BOLD, 25)

if __name__ == "__main__":
    main()
