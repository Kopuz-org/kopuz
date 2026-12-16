"""Split a Time Profiler trace by the harness's scenario signposts and list, per scenario, where
the main thread spent its time: the functions on the stack (inclusive, any library, the
harness's own frames left out) and the leaf libraries (self).

    python3 perf/profile.py <trace> [top]
"""
import subprocess
import sys
import xml.etree.ElementTree as ET
from collections import Counter, defaultdict

trace = sys.argv[1]
top = int(sys.argv[2]) if len(sys.argv) > 2 else 15


def export(schema):
    xpath = f'/trace-toc/run[@number="1"]/data/table[@schema="{schema}"]'
    return subprocess.run(["xcrun", "xctrace", "export", "--input", trace, "--xpath", xpath],
                          check=True, capture_output=True).stdout


def rows(data):
    """Yield each row as a list of resolved child elements; refs point at earlier ids."""
    ids = {}
    for _, element in ET.iterparse(__import__("io").BytesIO(data), events=("end",)):
        if "id" in element.attrib:
            ids[element.attrib["id"]] = element
        if element.tag == "row":
            yield [ids.get(c.attrib["ref"], c) if "ref" in c.attrib else c for c in element], ids


intervals = []
open_ = {}
for row, _ in rows(export("os-signpost")):
    by = {c.tag: c for c in row}
    meta = by.get("os-log-metadata")
    name = meta.attrib.get("fmt") if meta is not None else None
    kind = by["event-type"].attrib.get("fmt")
    at = int(by["event-time"].text)
    ident = by["os-signpost-identifier"].text
    if kind == "Begin":
        open_[ident] = (name, at)
    elif kind == "End" and ident in open_:
        name, start = open_.pop(ident)
        intervals.append((name, start, at))

inclusive = defaultdict(Counter)
kopuz = defaultdict(Counter)
leafs = defaultdict(Counter)
leaf = defaultdict(Counter)
samples = Counter()
for row, ids in rows(export("time-profile")):
    by = {c.tag: c for c in row}
    thread = by.get("thread")
    if thread is None or not thread.attrib.get("fmt", "").startswith("Main Thread"):
        continue
    at = int(by["sample-time"].text)
    scenario = next((n for n, s, e in intervals if s <= at <= e), None)
    stack = by.get("tagged-backtrace", by.get("backtrace"))
    if scenario is None or stack is None:
        continue
    samples[scenario] += 1
    frames = [ids.get(f.attrib["ref"], f) if "ref" in f.attrib else f for f in stack.iter("frame")]
    seen = set()
    for i, frame in enumerate(frames):
        binary = frame.find("binary")
        if binary is not None and "ref" in binary.attrib:
            binary = ids.get(binary.attrib["ref"])
        lib = binary.attrib.get("name", "?") if binary is not None else "?"
        name = frame.attrib.get("name", "?")
        if i == 0:
            leaf[scenario][lib or "?"] += 1
            leafs[scenario][name] += 1
        if lib == "Kopuz" and not name.startswith(("Perf", "closure #1 in Perf", "Kopuz_main", "static KopuzApp.$main")) \
                and "PerfScenarios" not in name and "PerfHarness" not in name and name not in seen:
            kopuz[scenario][name] += 1
        if name not in seen and not name.startswith(("0x", "PerfHarness", "PerfScenarios", "closure #1 in PerfHarness")):
            seen.add(name)
            inclusive[scenario][name] += 1

for scenario in sorted(samples):
    total = samples[scenario]
    print(f"\n## {scenario}: {total} main-thread samples")
    print("  self by library:", ", ".join(f"{k} {v * 100 // total}%" for k, v in leaf[scenario].most_common(6)))
    for title, table in (("Kopuz code, inclusive", kopuz), ("leaf functions", leafs), ("all, inclusive", inclusive)):
        print(f"  {title}:")
        for name, count in table[scenario].most_common(top):
            print(f"  {count * 100 / total:5.1f}%  {name[:150]}")
