"""Turn one scout's ACP event stream into its report, its tool-call list and its usage.

Usage: python3 extract.py <path stem>     (reads <stem>.events.jsonl, <stem>.start, <stem>.end)
Writes <stem>.report.md (text after the last report marker), <stem>.calls.txt, <stem>.usage.json.
"""

import json
import pathlib
import sys

MARK = "=== SCOUT REPORT ==="
stem = sys.argv[1]
message, calls, stop = [], {}, {}
for line in open(stem + ".events.jsonl"):
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if not isinstance(m, dict):
        continue
    if m.get("method") == "session/update":
        u = m["params"].get("update", {})
        kind = u.get("sessionUpdate")
        if kind == "agent_message_chunk":
            message.append((u.get("content") or {}).get("text", ""))
        elif kind in ("tool_call", "tool_call_update"):
            c = calls.setdefault(u.get("toolCallId"), {})
            c["name"] = u.get("name") or c.get("name")
            c["status"] = u.get("status") or c.get("status")
            a = u.get("args") or {}
            arg = a.get("CommandLine") or a.get("AbsolutePath") or a.get("Path") or a.get("Query")
            if arg is None and a:
                arg = json.dumps(a)[:200]
            c["arg"] = arg or c.get("arg")
    elif isinstance(m.get("result"), dict) and m["result"].get("stopReason"):
        stop = m["result"]
text = "".join(message)
report = text[text.rfind(MARK):] if MARK in text else ""
pathlib.Path(stem + ".report.md").write_text(report)
pathlib.Path(stem + ".calls.txt").write_text(
    "".join(f"{c.get('name')} | {c.get('status')} | {c.get('arg')}\n" for c in calls.values())
)


def stamp(suffix):
    p = pathlib.Path(stem + suffix)
    return int(p.read_text()) if p.exists() else None


start, end = stamp(".start"), stamp(".end")
names = [c.get("name") for c in calls.values()]
usage = {
    "seconds": end - start if start and end else None,
    "stopReason": stop.get("stopReason"),
    "usage": stop.get("usage"),
    "toolCalls": len(calls),
    "byTool": {n: names.count(n) for n in sorted(set(filter(None, names)))},
    "reportLines": len(report.splitlines()),
}
pathlib.Path(stem + ".usage.json").write_text(json.dumps(usage, indent=2) + "\n")
print(json.dumps(usage))
