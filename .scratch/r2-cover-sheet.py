"""Download every collection's cover poster back out of R2 and build a contact sheet.

The site reads covers from R2, so a local file and a bilibili cover both prove the wrong thing.
This fetches the objects the site would fetch (`<prefix>封面/<name>-合集封面-16x9.png`) and lays
them out, which is the only check that answers "what will the site show".

Run:  python .scratch/r2-cover-sheet.py
"""

import io
import pathlib
import sys

from PIL import Image, ImageDraw

REPO = pathlib.Path(r"D:\Codes\github\ev-reverse")
OUT = REPO / "verify_fresh" / "out"
BUCKET = "cyrus-media-private"

sys.path.insert(0, str(REPO / "tools"))
import clean_work as cw  # noqa: E402
import upload_to_r2  # noqa: E402

COLLECTIONS = [
    "前端架构课程/工程管理实战", "前端架构课程/前端工具链", "前端架构课程/新自定义脚手架",
    "前端架构课程/微前端架构实战", "前端架构课程/Electron", "前端架构课程/React源码分析",
    "前端架构课程/文档协同", "前端架构课程/脚手架技术内幕", "前端架构课程/运维自动化项目实战",
    "前端架构课程/vite深度剖析", "前端架构课程/前端服务监控", "前端架构课程/rollup",
    "前端架构课程/国际化（i18n）", "前端架构课程/企业级包管理方案", "前端架构课程/esbuild",
    "鸿蒙Next课程/鸿蒙就业指导", "鸿蒙Next课程/鸿蒙认证考试辅导", "前端架构课程/React源码解析",
    "前端架构课程/vue源码解析(新)", "前端架构课程/vue-router源码分析", "前端架构课程/通用组件库开发",
    "前端架构课程/浏览器插件开发", "前端架构课程/Recoil源码分析", "前端架构课程/pinia源码",
    "前端架构课程/RxJS", "前端架构课程/主题切换", "AI 大全栈/AI/项目：飞书知识库RAG系统实战",
]


def main() -> int:
    s3 = upload_to_r2.client(upload_to_r2.credentials())
    tiles = []
    for index, collection in enumerate(COLLECTIONS, 1):
        name = pathlib.Path(collection).name
        prefix = cw.R2_BY_COLLECTION.get(collection)
        if not prefix:
            print(f"{index:>2} NO PREFIX {collection}")
            continue
        key = f"{prefix}封面/{name}-合集封面-16x9.png"
        try:
            body = s3.get_object(Bucket=BUCKET, Key=key)["Body"].read()
            image = Image.open(io.BytesIO(body)).convert("RGB")
            local = OUT / collection / "封面" / f"{name}-合集封面-16x9.png"
            local_size = local.stat().st_size if local.exists() else -1
            tiles.append((image, f"{index}. {name[:14]}", len(body), local_size))
            print(f"{index:>2}/{len(COLLECTIONS)} {name:<22} r2={len(body):>8}B local={local_size:>8}B {'match' if len(body) == local_size else 'DIFF'}")
        except Exception as error:  # noqa: BLE001 - a missing key is a row, not a crash
            print(f"{index:>2}/{len(COLLECTIONS)} {name:<22} ERROR {error}")

    width, height, cols = 280, 158, 6
    rows = (len(tiles) + cols - 1) // cols
    sheet = Image.new("RGB", (cols * width, rows * (height + 16)), (20, 20, 24))
    draw = ImageDraw.Draw(sheet)
    for n, (image, label, _, _) in enumerate(tiles):
        x, y = (n % cols) * width, (n // cols) * (height + 16)
        sheet.paste(image.resize((width, height)), (x, y))
        draw.text((x + 3, y + height + 2), label, fill=(235, 235, 235))
    target = REPO / ".scratch" / "r2-covers-sheet.png"
    sheet.save(target)
    print(f"\n{len(tiles)}/{len(COLLECTIONS)} fetched -> {target}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
