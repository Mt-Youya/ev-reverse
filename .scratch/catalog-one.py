"""Episode count and total runtime for one catalog collection, by title."""

import json
import pathlib
import sys

CATALOG = pathlib.Path(r"D:\Codes\github\ev-reverse\verify_fresh\catalog.json")
wanted = sys.argv[1] if len(sys.argv) > 1 else "项目：飞书知识库RAG系统实战"


def walk(node):
    title = node.get("title") or ""
    if title == wanted:
        lessons = []

        def collect(n):
            for child in n.get("children") or []:
                if child.get("kind") == "folder":
                    collect(child)
                else:
                    duration = (child.get("video") or {}).get("duration_seconds") or 0
                    lessons.append((child.get("title"), float(duration)))

        collect(node)
        return lessons
    for child in node.get("children") or []:
        found = walk(child)
        if found:
            return found
    return None


catalog = json.loads(CATALOG.read_text(encoding="utf-8"))
lessons = None
for root in catalog["roots"]:
    lessons = walk(root)
    if lessons:
        break

if not lessons:
    print(f"{wanted}: not found in the catalog")
    raise SystemExit(1)

total = sum(d for _, d in lessons)
minutes = int(total) // 60
print(f"{wanted}: {len(lessons)} episode(s), {int(total)}s = {minutes // 60}h{minutes % 60:02d}m")
for title, duration in lessons:
    print(f"   {title}  {int(duration)}s")
