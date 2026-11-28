"""Prints a mock of the sectioned Runs list from the real runs on this machine.

Reads ~/.acpx/flows/runs (live.json, steps.json, flow.json) and writes plain
text: one section per run, newest first, a header line and up to seven indented
lines. Nothing here is the renderer; it is the acceptance target for the packet.

Usage: python3 -I mock_runs.py [width] [max_runs]
"""

import json
import os
import sys
import time
from datetime import datetime

WIDTH = int(sys.argv[1]) if len(sys.argv) > 1 else 66
MAX_RUNS = int(sys.argv[2]) if len(sys.argv) > 2 else 6
BASE = os.path.expanduser("~/.acpx/flows/runs")
GLYPH = {"waiting": "◐", "running": "●", "completed": "✓", "failed": "✗", "cancelled": "⊘"}
WORD = {"completed": "done"}


def load(path):
    try:
        with open(path) as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


def ts(text):
    try:
        return datetime.fromisoformat(text.replace("Z", "+00:00")).timestamp()
    except (AttributeError, ValueError):
        return 0.0


def age(seconds):
    seconds = max(0, int(seconds))
    for unit, size in (("d", 86400), ("h", 3600), ("m", 60)):
        if seconds >= size:
            return f"{seconds // size}{unit}"
    return f"{seconds}s"


def clip(text, width):
    text = " ".join(str(text).split())
    return text if len(text) <= width else text[: max(0, width - 1)] + "…"


runs = []
for name in os.listdir(BASE):
    d = os.path.join(BASE, name)
    live = load(os.path.join(d, "projections", "live.json")) or load(os.path.join(d, "manifest.json"))
    if not live:
        continue
    steps = load(os.path.join(d, "projections", "steps.json")) or []
    if isinstance(steps, dict):
        steps = steps.get("steps", [])
    flow = load(os.path.join(d, "flow.json")) or {}
    nodes = flow.get("nodes") or {}
    agents = sorted({b.get("agentName") for b in (live.get("sessionBindings") or {}).values() if b.get("agentName")})
    runs.append((ts(live.get("startedAt")), name, live, steps, len(nodes), agents))
runs.sort(key=lambda r: r[0], reverse=True)

now = time.time()
print(f" Runs │ Agent Turns".ljust(WIDTH))
for started, name, live, steps, node_count, agents in runs[:MAX_RUNS]:
    status = live.get("status", "?")
    flow_name = live.get("flowName") or "?"
    title = live.get("runTitle") or ""
    left = f"{GLYPH.get(status, '?')} {flow_name}"
    right = f"{WORD.get(status, status)} {age(now - started)}"
    print(left + " " * max(1, WIDTH - len(left) - len(right)) + right)
    rows = []
    detail = live.get("statusDetail") or live.get("error")
    if status == "waiting" and detail:
        rows.append(("asks", detail))
    elif status in ("failed", "cancelled") and detail:
        rows.append(("error", detail))
    if title and title != flow_name:
        rows.append(("title", title))
    node = live.get("waitingOn") or live.get("currentNode")
    done = len({s.get("nodeId") for s in steps if isinstance(s, dict)})
    where = f"{done} of {node_count} steps run" if node_count else f"{done} steps run"
    rows.append(("at", f"{node} · {where}" if node else where))
    if agents:
        rows.append(("agent", ", ".join(agents)))
    took = ts(live.get("updatedAt")) - started
    rows.append(("started", datetime.fromtimestamp(started).strftime("%b %d %H:%M") + f" · ran {age(took)}"))
    if live.get("flowPath"):
        rows.append(("flow", os.path.basename(live["flowPath"])))
    rows.append(("run", live.get("runId") or name))
    for label, value in rows[:7]:
        print(f"    {label:<8} " + clip(value, WIDTH - 13))
