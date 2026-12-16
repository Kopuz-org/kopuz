"""Pool the frames of every round per scenario and print one table row per scenario and app."""
import json
import sys
from collections import defaultdict

BUDGET = 1000 / 60


def pct(values, p):
    values = sorted(values)
    return values[min(len(values) - 1, int(len(values) * p))] if values else 0


rows = []
for path in sys.argv[1:]:
    app = path.rsplit("-", 1)[-1].removesuffix(".jsonl")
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
        }))

keys = list(rows[0][2]) if rows else []
print("| scenario | app | " + " | ".join(keys) + " |")
print("|" + "---|" * (len(keys) + 2))
for scenario, app, m in sorted(rows, key=lambda row: row[:2]):
    cells = [f"{v:.1f}" if isinstance(v, float) else str(v) for v in m.values()]
    print(f"| {scenario} | {app} | " + " | ".join(cells) + " |")
