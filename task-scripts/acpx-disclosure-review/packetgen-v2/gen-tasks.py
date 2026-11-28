"""One-shot packet writer for the preview-table change (executed path -> table).

Loads the existing task file for its helpers and conventions, and defines one
task whose worker returns a task packet, not an implementation. Loading this
file runs nothing.
"""

import importlib.util
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASE_PATH = HERE.parents[1] / "acpx-disclosure-slices.py"
_spec = importlib.util.spec_from_file_location("acpx_disclosure_slices", BASE_PATH)
base = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(base)

REPOS = base.REPOS
BUNDLE = "task-scripts/acpx-disclosure-review/packetgen-v2/_bundle"
OUT = "task-scripts/acpx-disclosure-review/packetgen-v2/preview-step-table.packet.md"
SLICES = "task-scripts/acpx-disclosure-slices.py"
MODAL = base.MODAL
APP_MODAL = base.APP_MODAL
ACPX = base.ACPX

SYSTEM = """Use only the supplied packet. Do not use tools, read or write files,
run commands, or dispatch other agents. Return exactly one file block with the
specified path and fence language. Treat the attached excerpts as evidence;
lines outside the excerpts are not available to you. Do not invent function
names, line numbers or files that the repository map and excerpts do not show."""

SPEC = f"""
You write task packets for other one-shot workers. You do not implement the
task. A worker you never talk to will receive exactly: a fixed system note, the
source excerpts you list, and the task text you write. It has no tools and
cannot ask questions. The attached examples in {SLICES} (acpx-opening-preview,
detail-focus) are packets that were dispatched and landed; match their shape.
The objective for your packet is in objective.md. The repository map gives
every item, tests included, with its line number, and lists every line that
mentions the code this change touches.

Write the packet for the change in objective.md. The worker will return an
exact old/new edit list; the harness adds the edit-list format and the return
block to your task text automatically, so do not write them.

Your task text must contain, as the examples do:
- Ownership: the files, and the exact functions, structs, constants and tests the
  worker may edit; what it must not edit and why.
- Goal in the operator's terms, with the acceptance sentence.
- The behaviour contract in exact terms: the heading text, the columns in
  order, what each cell holds for each outcome, how widths are computed, what
  the empty case shows, and what the table looks like in the wide side preview
  and in the narrow inline preview. Give one worked example table as the worker
  must render it.
- Representation guidance only where the code forces a choice, naming the real
  functions and types to call or change.
- Tests: the new tests in the existing styles, and each existing test that
  changes, by name, with what its assertion becomes.
- Anything the worker would otherwise have to guess, stated once.

Your source list is the evidence the worker will see. Every OLD block the worker
quotes must come from it. List ranges as one entry per line in the form
`grok:<repo-relative path>#L<start>-<end>`. Each range must start at an item's
first line (include its doc comment) and end at the line before the next item
in the map, so whole functions, structs and tests are included. Include every
item the worker must replace, every anchor it inserts beside, the read-only
helpers it must call, and every test it must change. Each range is at most
32 KB. Keep the list as small as the task allows.

If something the worker needs is not in the map or the excerpts, do not guess:
put it under QUESTIONS.

Return exactly the file block below. The markdown has five sections in this order:
- `SLICE_ID:` one line, kebab-case.
- `SOURCE_RANGES:` the entries, one per line, nothing else.
- `SPEC:` the complete task text for the worker.
- `RANGE_NOTES:` one line per range saying which items it covers and why.
- `QUESTIONS:` open questions for the coordinator, or `none`.
"""

CONTEXT = [
    f"grok:{BUNDLE}/objective.md",
    f"grok:{BUNDLE}/repo-map.md",
    # Evidence: where the modal chooses the side preview or the inline preview.
    f"grok:{APP_MODAL}#L1128-1170",
    # Evidence: the preview line type, its inline hand-off, its wide render and wrap.
    f"grok:{APP_MODAL}#L1246-1271",
    f"grok:{APP_MODAL}#L1477-1655",
    # Evidence: the preview lines as built today, and the path line being replaced.
    f"grok:{APP_MODAL}#L1672-1880",
    f"grok:{APP_MODAL}#L2166-2181",
    # Evidence: the narrow inline preview in the ledger, and the wrap it uses.
    f"grok:{MODAL}/ledger.rs#L42-48",
    f"grok:{MODAL}/ledger.rs#L986-1086",
    f"grok:{MODAL}/ledger.rs#L2978-3029",
    f"grok:{MODAL}/ledger.rs#L4718-4814",
    # Evidence: the step record, outcome words and glyphs, and the duration format.
    f"grok:{ACPX}/bundle.rs#L20-135",
    f"grok:{ACPX}/bundle.rs#L161-185",
    f"grok:{ACPX}/bundle.rs#L590-614",
    f"grok:{ACPX}/step_digest.rs#L170-181",
    # Examples: helpers, and two landed packets (ranges plus text).
    f"grok:{SLICES}#L14-90",
    f"grok:{SLICES}#L362-432",
    f"grok:{SLICES}#L489-573",
]

TASKS = [
    {
        "custom_id": "packet-writer-preview-step-table",
        "context_files": CONTEXT,
        "output_files": [f"grok:{OUT}"],
        "prompt": f"Slice ID: packet-writer-preview-step-table\n\n{SPEC.strip()}\n\n"
        f"Return exactly:\n=== FILE: {OUT} ===\n```markdown\n<complete packet file>\n```",
    }
]
