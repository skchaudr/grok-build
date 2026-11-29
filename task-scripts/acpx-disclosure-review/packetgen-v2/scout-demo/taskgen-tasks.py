"""The task-generating slice: a zero-tool writer that turns checked scout facts into a task packet.

Reuses the writer contract from ../gen-tasks.py. Its evidence is objective.md,
scout-facts.md and the source ranges the scouts named (ranges.txt), all read
from the base checkout. Loading this file runs nothing.
"""

import importlib.util
from pathlib import Path

HERE = Path(__file__).resolve().parent
_s = importlib.util.spec_from_file_location("gen", HERE.parent / "gen-tasks.py")
gen = importlib.util.module_from_spec(_s)
_s.loader.exec_module(gen)

MAIN = HERE.parents[3]
REPOS = {"grok": str(MAIN / ".worktrees/scout-base"), "doc": str(MAIN)}
DEMO = "task-scripts/acpx-disclosure-review/packetgen-v2/scout-demo"
SYSTEM = gen.SYSTEM.replace("the repository map and excerpts", "the scout facts and excerpts")

SPEC = gen.writer_spec(
    map_note="""The objective for your packet is in objective.md. scout-facts.md holds what
four scouts found by searching the repository. A script compared every F line
with the source: an F line is one source line, an R line is one whole item, a C
line is a count with the command that produced it, an N line is something
looked for and not found. The attached source excerpts are the R ranges.
""",
    contract="""- The behaviour contract in exact terms: how a turn's workflow is found, the
  palette in order, the hash written out, which cell takes the colour, and what
  a turn without a workflow looks like. Give one worked example: two workflow
  names and the palette entry each one maps to.
""",
).replace(
    "end at the line before the next item\nin the map", "end at its last line, as the scouts' R ranges do"
).replace("is not in the map or the excerpts", "is not in the scout facts or the excerpts")

CONTEXT = [
    f"doc:{DEMO}/objective.md",
    f"doc:{DEMO}/scout-facts.md",
    *(HERE / "ranges.txt").read_text().split(),
    *gen.EXAMPLES,
]

TASKS = [
    {
        "custom_id": "task-writer-agent-turn-colour",
        "context_files": CONTEXT,
        "output_files": [f"doc:{DEMO}/agent-turn-colour.scouted.packet.md"],
        "prompt": f"Slice ID: task-writer-agent-turn-colour\n\n{SPEC.strip()}\n\n"
        f"Return exactly:\n=== FILE: {DEMO}/agent-turn-colour.scouted.packet.md ===\n"
        "```markdown\n<complete packet file>\n```",
    }
]
