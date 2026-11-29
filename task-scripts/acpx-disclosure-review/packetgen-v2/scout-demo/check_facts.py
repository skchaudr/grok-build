"""Check a scout report's citations against the source tree.

Usage: python3 check_facts.py <checkout> <report.md> [<report.md> ...]

An F line passes when its quoted text equals that line of the file with leading
and trailing spaces removed. An R line passes when the file exists and the
range lies inside it. Prints one line per report and writes <stem>.checked.md
beside each report: the report with every failed line marked.
"""

import pathlib
import re
import sys

root = pathlib.Path(sys.argv[1])
F = re.compile(r"^F(\d+) \| (\S+?):(\d+) \| (.*)$")
R = re.compile(r"^R(\d+) \| (\S+?):(\d+)-(\d+) \| ")
cache = {}


def lines_of(path):
    if path not in cache:
        p = root / path
        cache[path] = p.read_text().splitlines() if p.is_file() else None
    return cache[path]


worst = 0
for name in sys.argv[2:]:
    out, f_ok, f_bad, r_ok, r_bad = [], 0, 0, 0, 0
    for line in pathlib.Path(name).read_text().splitlines():
        fm, rm = F.match(line), R.match(line)
        if fm:
            src = lines_of(fm.group(2))
            n = int(fm.group(3))
            quoted = fm.group(4).strip().strip("`")
            if src is not None and 1 <= n <= len(src) and src[n - 1].strip() == quoted:
                f_ok += 1
            else:
                f_bad += 1
                near = ""
                if src is not None:
                    hits = [i + 1 for i, s in enumerate(src) if s.strip() == quoted]
                    near = f" (that text is at line {hits[0]})" if hits else " (text not in the file)"
                else:
                    near = " (no such file)"
                line = f"MISMATCH{near}: {line}"
        elif rm:
            src = lines_of(rm.group(2))
            a, b = int(rm.group(3)), int(rm.group(4))
            if src is not None and 1 <= a <= b <= len(src):
                r_ok += 1
            else:
                r_bad += 1
                line = f"BAD RANGE: {line}"
        out.append(line)
    pathlib.Path(name.replace(".report.md", ".checked.md")).write_text("\n".join(out) + "\n")
    print(f"{pathlib.Path(name).name}: facts {f_ok} of {f_ok + f_bad} match, ranges {r_ok} of {r_ok + r_bad} valid")
    worst = max(worst, f_bad + r_bad)
sys.exit(1 if worst else 0)
