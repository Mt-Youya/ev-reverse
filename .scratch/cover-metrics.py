"""Pixel-level check that each downloaded online cover really is the expected rendered art.

    python cover-metrics.py <download-report.json> <manifest.json> <out.json>

Not a perceptual hash: both images are resized to 480x270 (16:9) / 360x270 (4:3) and compared
directly per channel. A re-encoded copy of the same picture sits a few grey levels apart (JPEG
noise); a different illustration does not. This is a support metric -- the sheets are the evidence.
"""

import json
import sys
from pathlib import Path

import numpy as np
from PIL import Image


def mae(expected_path, actual_path, size):
    expected = Image.open(expected_path).convert("RGB").resize(size, Image.LANCZOS)
    actual = Image.open(actual_path).convert("RGB").resize(size, Image.LANCZOS)
    diff = np.abs(np.asarray(expected, dtype=np.int16) - np.asarray(actual, dtype=np.int16))
    return float(diff.mean())


def main():
    report_path, manifest_path, out_path = sys.argv[1:4]
    rows = json.loads(Path(report_path).read_text(encoding="utf-8"))
    manifest = json.loads(Path(manifest_path).read_text(encoding="utf-8"))
    by_bv = {item["bv"]: item for item in manifest}

    results = []
    for index, row in enumerate(rows, 1):
        source = by_bv.get(row["bv"], {})
        entry = {"index": index, "bv": row["bv"], "label": row.get("label")}
        for ratio, size, key in (("16x9", (480, 270), "cover169"), ("4x3", (360, 270), "cover43")):
            expected = source.get(key)
            cover = (row.get("covers") or {}).get(ratio) or {}
            actual = cover.get("file")
            if not expected or not actual or not Path(actual).exists():
                entry[ratio] = None
                continue
            try:
                entry[ratio] = round(mae(expected, actual, size), 3)
            except Exception as error:  # noqa: BLE001 - keep going, record why
                entry[ratio] = f"error: {error}"
        results.append(entry)

    for entry in results:
        print(f'{entry["index"]:02d} {entry["bv"]} 16x9={entry.get("16x9")} 4x3={entry.get("4x3")}')

    values_169 = [e["16x9"] for e in results if isinstance(e.get("16x9"), (int, float))]
    values_43 = [e["4x3"] for e in results if isinstance(e.get("4x3"), (int, float))]
    summary = {
        "method": "direct RGB mean-absolute-error after resize; lower = same picture",
        "16x9": {"count": len(values_169), "max": max(values_169) if values_169 else None,
                 "mean": round(sum(values_169) / len(values_169), 3) if values_169 else None},
        "4x3": {"count": len(values_43), "max": max(values_43) if values_43 else None,
                "mean": round(sum(values_43) / len(values_43), 3) if values_43 else None},
        "rows": results,
    }
    Path(out_path).write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f'\n16x9 n={summary["16x9"]["count"]} max={summary["16x9"]["max"]} mean={summary["16x9"]["mean"]}')
    print(f'4x3  n={summary["4x3"]["count"]} max={summary["4x3"]["max"]} mean={summary["4x3"]["mean"]}')
    print(f"wrote {out_path}")


if __name__ == "__main__":
    main()
