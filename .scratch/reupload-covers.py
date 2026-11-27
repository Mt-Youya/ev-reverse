"""Re-upload every collection's two cover posters to its R2 prefix.

The site reads its course covers straight out of R2, so replacing the local posters is not enough:
the objects under `<prefix>封面/` still hold the old vector render until they are overwritten. They
are tiny (about 1 MB each), so this runs the full 27 rather than trying to work out which ones the
site happens to be showing.

Driven from Python rather than PowerShell because every path here contains Chinese characters and
Windows PowerShell 5.1 re-encodes native-command arguments as ANSI -- a CJK path arrives as mojibake
and the uploader sees a file that does not exist.

Run:  python .scratch/reupload-covers.py [--apply]
"""

import json
import pathlib
import subprocess
import sys

REPO = pathlib.Path(r"D:\Codes\github\ev-reverse")
PYTHON = r"D:\DevelopmentTools\Anaconda\python.exe"
OUT = REPO / "verify_fresh" / "out"
MANIFEST = REPO / ".scratch" / "cover-manifest.json"
UPLOADER = REPO / "tools" / "upload_to_r2.py"

sys.path.insert(0, str(REPO / "tools"))
import clean_work as cw  # noqa: E402 - needs the path above


def collections() -> list[tuple[str, str, pathlib.Path]]:
    entries = json.loads(MANIFEST.read_text(encoding="utf-8"))
    entries.append(
        {
            "collection": "AI 大全栈/AI/项目：飞书知识库RAG系统实战",
            "label": "项目：飞书知识库RAG系统实战",
        }
    )
    found = []
    for entry in entries:
        collection = entry["collection"]
        label = entry["label"]
        cover_dir = OUT / collection / "封面"
        if not (cover_dir / f"{label}-合集封面-16x9.png").exists():
            continue
        prefix = cw.R2_BY_COLLECTION.get(collection)
        if not prefix:
            print(f"NO PREFIX {collection}")
            continue
        found.append((label, prefix, cover_dir))
    return found


def main() -> int:
    apply = "--apply" in sys.argv
    items = collections()
    print(f"{len(items)} collection(s), apply={apply}\n")
    failed = []
    for index, (label, prefix, cover_dir) in enumerate(items, 1):
        command = [
            PYTHON, str(UPLOADER),
            "--local", str(cover_dir),
            "--prefix", f"{prefix}封面/",
            "--include-images",
        ]
        if apply:
            command.append("--apply")
        result = subprocess.run(
            command, capture_output=True, text=True,
            encoding="utf-8", errors="replace", cwd=str(REPO),
            env={**__import__("os").environ, "NO_PROXY": "*", "no_proxy": "*"},
        )
        output = result.stdout + result.stderr
        uploaded = [line.strip() for line in output.splitlines() if line.strip().startswith("+ ")]
        skipped = [line.strip() for line in output.splitlines() if "SKIP" in line and "identical" in line]
        ok = result.returncode == 0 and "FAILED" not in output.upper()
        print(f"{index:>2}/{len(items)} {label:<22} up={len(uploaded)} skip={skipped[0] if skipped else '-'} {'OK' if ok else 'FAIL'}")
        if not ok:
            failed.append((label, output[-400:]))

    print(f"\n{len(items) - len(failed)}/{len(items)} OK")
    for label, tail in failed:
        print(f"\nFAIL {label}:\n{tail}")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
