"""Renders the writer's returned packet unchanged through the existing helper.

With ANSWERS=1 in the environment, the coordinator's answers are appended after
the writer's task text. Loading this file runs nothing.
"""

import importlib.util
import os
import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
_s = importlib.util.spec_from_file_location("base", HERE.parents[1] / "acpx-disclosure-slices.py")
base = importlib.util.module_from_spec(_s)
_s.loader.exec_module(base)
REPOS, SYSTEM = base.REPOS, base.SYSTEM

text = (HERE / "preview-step-table.packet.md").read_text()


def section(name, nxt):
    m = re.search(rf"^{name}:\s*\n(.*?)(?=^{nxt}:|\Z)", text, re.M | re.S)
    return m.group(1).strip()


slice_id = section("SLICE_ID", "SOURCE_RANGES")
ranges = [l.strip() for l in section("SOURCE_RANGES", "SPEC").splitlines() if l.strip()]
spec = section("SPEC", "RANGE_NOTES")
if os.environ.get("ANSWERS") == "1":
    spec += "\n\n" + (HERE / "coordinator-answers.md").read_text().strip()
TASKS = [base.task(slice_id, ranges, spec)]
