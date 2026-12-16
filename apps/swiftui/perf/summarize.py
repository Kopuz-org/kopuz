"""Pool the frames of every round per scenario and print one table row per scenario and app."""
import csv
import json
import sys
from collections import defaultdict
from pathlib import Path
from statistics import mean


def pct(values, p):
    values = sorted(values)
    return values[min(len(values) - 1, int(len(values) * p))] if values else 0


def rendering(items, samples):
    if not samples or not all(item.get("visible") for item in items):
        return {}
    cpu, frames = 0, 0
    active = []
    for item in items:
        start = item["start_uptime"]
        end = start + item["seconds"]
        segment = [sample for sample in samples if start <= sample["uptime"] <= end]
        if len(segment) < 2:
            continue
        cpu += segment[-1]["server_seconds"] - segment[0]["server_seconds"]
        duration = segment[-1]["uptime"] - segment[0]["uptime"]
        frames += item["frames"] * duration / item["seconds"]
        active.extend(segment)
    if not frames:
        return {}
    return {
        "WindowServer ms/frame": 1000 * cpu / frames,
        "GPU %": mean(s["gpu_pct"] for s in active),
        "Renderer %": mean(s["renderer_pct"] for s in active),
        "Tiler %": mean(s["tiler_pct"] for s in active),
    }


rows = []
for path in sys.argv[1:]:
    app = Path(path).stem.rsplit("-", 1)[-1]
    if app not in ("kopuz", "baseline"):
        app = Path(path).stem
    samples = []
    render = Path(path).parent / "render.csv"
    if render.exists():
        with render.open() as stream:
            samples = [{key: float(value) for key, value in row.items()} for row in csv.DictReader(stream)]
    runs = defaultdict(list)
    for line in open(path):
        if line.strip():
            row = json.loads(line)
            runs[row["scenario"]].append(row)
    for scenario, items in runs.items():
        busy = [b for item in items for b in item["busy_ms"]]
        cpu = [c for item in items for c in item.get("cpu_ms", [])]
        minstr = [c for item in items for c in item.get("minstr", [])]
        budget = 1000 / items[0]["refresh_hz"]
        seconds = sum(item["seconds"] for item in items)
        hitch = [max(0, b - budget) for b in busy]
        rows.append((scenario, app, {
            "theme": items[0].get("theme", ""),
            "rounds": len(items),
            "frames": len(busy),
            "hitch ms/s": sum(hitch) / seconds,
            "hitch >1f": sum(h > budget for h in hitch),
            "hitch >3f": sum(h > 3 * budget for h in hitch),
            "median ms": pct(busy, 0.5),
            "p95 ms": pct(busy, 0.95),
            "worst ms": max(busy, default=0),
            ">16.7": sum(b > 16.67 for b in busy),
            ">8.3": sum(b > 8.33 for b in busy),
            "CPU median ms": pct(cpu, 0.5),
            "CPU p95 ms": pct(cpu, 0.95),
            "CPU >8.3": sum(c > 8.33 for c in cpu),
            "Minstr/frame": sum(minstr) / max(1, len(minstr)),
            "main CPU %": sum(item["main_cpu_pct"] for item in items) / len(items),
            "Hz": items[0]["refresh_hz"],
            **rendering(items, samples),
        }))

keys = list(dict.fromkeys(key for _, _, row in rows for key in row))
print("| scenario | app | " + " | ".join(keys) + " |")
print("|" + "---|" * (len(keys) + 2))
for scenario, app, m in sorted(rows, key=lambda row: row[:2]):
    cells = [f"{v:.1f}" if isinstance(v, float) else str(v) for v in (m.get(key, "") for key in keys)]
    print(f"| {scenario} | {app} | " + " | ".join(cells) + " |")
