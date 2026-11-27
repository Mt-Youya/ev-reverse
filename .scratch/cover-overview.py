"""One-screen overview of what B站 now serves as the cover for each 稿件.

    python cover-overview.py <download-report.json> <outDir>

Grid 5x6 per ratio, online covers only, labelled with index / label / bv. This is the sheet to look
at to answer "are all 26 covers the new AI art now?".
"""

import json
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

FONT = "C:/Windows/Fonts/msyh.ttc"
FONT_BOLD = "C:/Windows/Fonts/msyhbd.ttc"
BG = (24, 26, 32)
PANEL = (38, 40, 48)
FG = (236, 236, 236)
DIM = (150, 152, 160)
BAD = (210, 60, 60)

COLS, ROWS = 5, 6
TILE_W, TILE_H = 332, 187
GAP = 14
MARGIN = 26


def main():
    report_path, out_dir = sys.argv[1:3]
    rows = json.loads(Path(report_path).read_text(encoding="utf-8"))
    Path(out_dir).mkdir(parents=True, exist_ok=True)
    font = ImageFont.truetype(FONT, 16)
    font_small = ImageFont.truetype(FONT, 13)
    font_title = ImageFont.truetype(FONT_BOLD, 25)

    for ratio in ("16x9", "4x3"):
        width = MARGIN * 2 + COLS * TILE_W + (COLS - 1) * GAP
        row_h = TILE_H + 46
        height = MARGIN * 2 + 44 + ROWS * (row_h + GAP)
        canvas = Image.new("RGB", (width, height), BG)
        draw = ImageDraw.Draw(canvas)
        draw.text(
            (MARGIN, MARGIN),
            f"B站线上封面总览 · {ratio} · 共 {len(rows)} 条（已下载线上真图）",
            font=font_title,
            fill=FG,
        )
        for index, row in enumerate(rows, 1):
            col = (index - 1) % COLS
            line = (index - 1) // COLS
            x = MARGIN + col * (TILE_W + GAP)
            y = MARGIN + 44 + line * (row_h + GAP)
            draw.rectangle([x, y, x + TILE_W, y + TILE_H], fill=PANEL, outline=(70, 72, 80))
            cover = (row.get("covers") or {}).get(ratio) or {}
            path = cover.get("file")
            if path and Path(path).exists():
                image = Image.open(path).convert("RGB")
                image.thumbnail((TILE_W - 8, TILE_H - 8), Image.LANCZOS)
                canvas.paste(image, (x + (TILE_W - image.width) // 2, y + (TILE_H - image.height) // 2))
            else:
                draw.rectangle([x + 6, y + 6, x + TILE_W - 6, y + TILE_H - 6], outline=BAD, width=3)
                draw.text((x + 14, y + 12), "MISSING", font=font, fill=BAD)
            draw.text((x + 2, y + TILE_H + 3), f"{index:02d} · {row.get('label') or row['bv']}", font=font, fill=FG)
            draw.text(
                (x + 2, y + TILE_H + 21),
                f'{row["bv"]} · {row.get("stateDesc") or row.get("state") or "?"} · {row.get("videos")}P',
                font=font_small,
                fill=DIM,
            )
        out = Path(out_dir) / f"online-overview-{ratio}.png"
        canvas.save(out)
        print(f"wrote {out} ({width}x{height})")


if __name__ == "__main__":
    main()
