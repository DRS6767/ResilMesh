#!/usr/bin/env python3
"""把 demo-output/dashboard-data.json 注入 web/dashboard.template.html，生成单文件控制台 web/index.html。"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = ROOT / "web" / "dashboard.template.html"
DATA = ROOT / "demo-output" / "dashboard-data.json"
OUT = ROOT / "web" / "index.html"


def main() -> int:
    if not TEMPLATE.exists():
        print(f"模板不存在: {TEMPLATE}", file=sys.stderr)
        return 1
    if not DATA.exists():
        print(f"数据不存在: {DATA}（先运行 resilmesh demo）", file=sys.stderr)
        return 1
    data = json.loads(DATA.read_text(encoding="utf-8"))
    payload = json.dumps(data, ensure_ascii=False, separators=(",", ":")).replace("</", "<\\/")
    html = TEMPLATE.read_text(encoding="utf-8")
    marker = "__RESILMESH_DATA__"
    if marker not in html:
        print("模板中缺少 __RESILMESH_DATA__ 占位符", file=sys.stderr)
        return 1
    out = html.replace(marker, payload)
    OUT.write_text(out, encoding="utf-8")
    print(f"已生成 {OUT}（{OUT.stat().st_size / 1024:.1f} KiB，数据 {len(payload) / 1024:.1f} KiB）")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())