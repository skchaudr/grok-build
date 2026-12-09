#!/usr/bin/env python3
"""Open a pager build's traces screen in a Rex tab, press view-only keys, save every screen, close the tab.

    scripts/traces-screen-check.py BIN OUTDIR [--session S] [--wait SECONDS] [--step name:key,key ...]

For workflow stages and reviews: OUTDIR gets NN-name.txt (plain), NN-name.vt (with colours; render with
scripts/ansi2png.py) and index.txt (step, keys, width, first line). The session list is real, so only view keys
are sent: r, s, x, J, y and S resume (a paid turn), steer, stop or copy there, and are refused.
Exit 1 when the pager is gone, a screen is blank, or a screen shows a panic.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
import time
from pathlib import Path

FORBIDDEN = set("rsxJyS")

# The default pass: board, its views and help, then the first running session in the deck and in grok's view.
# Keys are single characters (sent as text) or Rex key names (escape, enter, tab, f3).
STEPS: list[tuple[str, list[str]]] = [
    ("home", []),
    ("help", ["?"]),
    ("help-closed", ["?"]),
    ("compact", ["c"]),
    ("compact-off", ["c"]),
    ("view-longest", ["2"]),
    ("view-failed", ["3"]),
    ("view-projects", ["4"]),
    ("view-harness", ["5"]),
    ("view-live", ["1"]),
    ("deck", ["g", "f"]),
    ("deck-help", ["?"]),
    ("deck-help-closed", ["?"]),
    ("deck-last-call-open", ["k", "l"]),
    ("deck-next-error", ["h", "e", "l"]),
    ("board-again", ["escape"]),
    ("grok-view", ["g", "enter"]),
    ("grok-view-side", ["f3"]),
    ("grok-view-side-closed", ["f3"]),
    ("board-last", ["escape"]),
]


def rex(*args: str) -> str:
    return subprocess.run(["rex", *args], capture_output=True, text=True).stdout


def blocks(session: str) -> set[str]:
    out = rex("block", "ls", "-s", session).splitlines()[1:]
    return {line.split()[1] for line in out if len(line.split()) > 1}


def press(session: str, block: str, keys: list[str]) -> None:
    for k in keys:
        if len(k) == 1:
            rex("send", "-s", session, "-b", block, "--", k)
        else:
            rex("send-key", "-s", session, "-b", block, k)


def parse_step(spec: str) -> tuple[str, list[str]]:
    name, _, keys = spec.partition(":")
    return name, [k for k in keys.split(",") if k]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("bin")
    ap.add_argument("outdir")
    ap.add_argument("--session", default=os.environ.get("REX_SESSION"))
    ap.add_argument("--wait", type=float, default=2.5, help="seconds after each step's keys before capturing")
    ap.add_argument("--start-timeout", type=float, default=90.0, help="seconds to wait for the board to draw")
    ap.add_argument("--step", action="append", default=[], help="extra step name:key,key appended to the pass")
    a = ap.parse_args()
    if not a.session:
        print("no Rex session: pass --session or run inside Rex", file=sys.stderr)
        return 2
    steps = STEPS + [parse_step(s) for s in a.step]
    bad = [(n, k) for n, ks in steps for k in ks if k in FORBIDDEN]
    if bad:
        print(f"refused, these keys act on real sessions: {bad}", file=sys.stderr)
        return 2
    out = Path(a.outdir)
    out.mkdir(parents=True, exist_ok=True)

    before = blocks(a.session)
    rex("window", "new", "-s", a.session, "traces-screen-check", "--focus=false", "--", a.bin, "traces")
    new = blocks(a.session) - before
    if len(new) != 1:
        print(f"could not find the new tab (new blocks: {sorted(new)})", file=sys.stderr)
        return 1
    block = new.pop()
    index, failures = [], []
    try:
        deadline = time.time() + a.start_timeout
        while time.time() < deadline and "traces" not in rex("capture", "-s", a.session, "-b", block):
            time.sleep(1)
        for i, (name, keys) in enumerate(steps):
            if block not in blocks(a.session):
                failures.append(f"{name}: the pager's tab is gone")
                break
            press(a.session, block, keys)
            time.sleep(a.wait)
            text = rex("capture", "-s", a.session, "-b", block)
            stem = out / f"{i:02d}-{name}"
            stem.with_suffix(".txt").write_text(text)
            stem.with_suffix(".vt").write_text(rex("capture", "-s", a.session, "-b", block, "--format=vt"))
            lines = text.splitlines()
            first = next((l.strip() for l in lines if l.strip()), "")
            width = max((len(l) for l in lines), default=0)
            index.append(f"{i:02d}-{name}\tkeys={','.join(keys) or '-'}\twidth={width}\t{first[:100]}")
            if not first:
                failures.append(f"{name}: blank screen")
            if "panicked" in text:
                failures.append(f"{name}: panic on screen")
    finally:
        rex("block", "close", "-s", a.session, block)
    (out / "index.txt").write_text("\n".join(index + [f"FAIL {f}" for f in failures]) + "\n")
    print((out / "index.txt").read_text(), end="")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
