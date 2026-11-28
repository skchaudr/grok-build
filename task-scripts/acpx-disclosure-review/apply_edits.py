"""Apply one or more edit lists to the working tree.

Usage: python3 apply_edits.py <repo> <edits.md> [<edits.md> ...]

Each `## Edit` section names a `Path:` and gives an OLD and a NEW block fenced
with `~~~`. An edit is applied only when its OLD block matches exactly once in
the file as it stands at that moment; otherwise nothing more is written and the
script exits 1 with the edit named.
"""

import pathlib
import re
import sys

repo = pathlib.Path(sys.argv[1])
applied = 0
for listing in sys.argv[2:]:
    text = pathlib.Path(listing).read_text()
    for m in re.finditer(r"^## Edit (\d+)([^\n]*)\n(.*?)(?=^## |\Z)", text, re.M | re.S):
        body = m.group(3)
        pm = re.search(r"^Path:\s*`?([^`\n]+)`?", body, re.M)
        om = re.search(r"^OLD:\s*\n~~~[^\n]*\n(.*?)\n~~~", body, re.M | re.S)
        nm = re.search(r"^NEW:\s*\n~~~[^\n]*\n(.*?)\n~~~", body, re.M | re.S)
        label = f"{pathlib.Path(listing).name} edit {m.group(1)}"
        if not (pm and om and nm):
            sys.exit(f"STOP {label}: Path, OLD or NEW block not found")
        target = repo / pm.group(1).strip()
        src = target.read_text()
        count = src.count(om.group(1))
        if count != 1:
            sys.exit(f"STOP {label}: OLD matches {count} times in {target.name}")
        target.write_text(src.replace(om.group(1), nm.group(1), 1))
        applied += 1
        print(f"applied {label}{m.group(2)[:60]}")
print(f"{applied} edits applied")
