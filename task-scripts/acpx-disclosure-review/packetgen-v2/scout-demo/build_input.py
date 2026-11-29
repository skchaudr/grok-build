"""Build the task-generating slice's input from the checked scout reports.

Usage: python3 build_input.py <checkout> <stem> [<stem> ...]     (reads <stem>.checked.md)

Writes scout-facts.md (every report, with lines the checker marked removed) and
ranges.txt (the scouts' R ranges, merged per file, one `grok:` entry per line).
A merged range over 32 KB is left out of ranges.txt and listed at the end of
scout-facts.md, because the runner attaches at most 32 KB per range.
"""

import pathlib
import re
import sys

LIMIT = 32 * 1024
root = pathlib.Path(sys.argv[1])
here = pathlib.Path(__file__).resolve().parent
R = re.compile(r"^R\d+ \| (\S+?):(\d+)-(\d+) \| ")
facts, spans, dropped = [], {}, 0
for stem in sys.argv[2:]:
    name = pathlib.Path(stem).name
    facts.append(f"## Scout: {name}\n")
    for line in pathlib.Path(stem + ".checked.md").read_text().splitlines():
        if line.startswith(("MISMATCH", "BAD RANGE")):
            dropped += 1
            continue
        facts.append(line)
        m = R.match(line)
        if m:
            spans.setdefault(m.group(1), []).append((int(m.group(2)), int(m.group(3))))
    facts.append("")
entries, too_big = [], []
for path in sorted(spans):
    src = (root / path).read_text().splitlines(keepends=True)
    merged = []
    for a, b in sorted(spans[path]):
        if merged and a <= merged[-1][1] + 1:
            merged[-1][1] = max(merged[-1][1], b)
        else:
            merged.append([a, b])
    for a, b in merged:
        size = len("".join(src[a - 1 : b]).encode())
        (too_big if size > LIMIT else entries).append((path, a, b, size))
if too_big:
    facts.append("## Ranges the scouts named that are not attached (over 32 KB each)\n")
    facts += [f"- {p}:{a}-{b} ({s // 1024} KB)" for p, a, b, s in too_big]
(here / "scout-facts.md").write_text("\n".join(facts) + "\n")
(here / "ranges.txt").write_text("".join(f"grok:{p}#L{a}-{b}\n" for p, a, b, _ in entries))
total = sum(s for *_, s in entries)
print(f"{len(entries)} ranges attached, {total / 1024:.1f} KB; {len(too_big)} over the limit; {dropped} failed lines removed")
