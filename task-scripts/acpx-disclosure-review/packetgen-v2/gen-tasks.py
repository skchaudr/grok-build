"""One-shot packet writers for the /acpx opening-screen changes of 2026-11-28.

Loads the existing task file for its helpers and conventions, and defines one
task per change. Each task's worker returns a task packet, not an
implementation. Loading this file runs nothing.
"""

import importlib.util
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASE_PATH = HERE.parents[1] / "acpx-disclosure-slices.py"
_spec = importlib.util.spec_from_file_location("acpx_disclosure_slices", BASE_PATH)
base = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(base)

REPOS = base.REPOS
ROOT = "task-scripts/acpx-disclosure-review/packetgen-v2"
BUNDLE = f"{ROOT}/_bundle"
RENDER = "crates/codegen/xai-grok-pager-render/src"
SLICES = "task-scripts/acpx-disclosure-slices.py"
MODAL = base.MODAL
APP_MODAL = base.APP_MODAL
ACPX = base.ACPX

SYSTEM = """Use only the supplied packet. Do not use tools, read or write files,
run commands, or dispatch other agents. Return exactly one file block with the
specified path and fence language. Treat the attached excerpts as evidence;
lines outside the excerpts are not available to you. Do not invent function
names, line numbers or files that the repository map and excerpts do not show."""

FIVE_SECTIONS = """Return exactly the file block below. The markdown has five sections in this order:
- `SLICE_ID:` one line, kebab-case.
- `SOURCE_RANGES:` the entries, one per line, nothing else.
- `SPEC:` the complete task text for the worker.
- `RANGE_NOTES:` one line per range saying which items it covers and why.
- `QUESTIONS:` open questions for the coordinator, or `none`.
"""

SIX_SECTIONS = FIVE_SECTIONS.replace("five sections", "six sections") + """- `REMAINING_SLICES:` one line per later packet this change still needs, in
  landing order: the functions and tests it owns and what it depends on.
"""


def writer_spec(map_note, contract, sections=FIVE_SECTIONS):
    return f"""
You write task packets for other one-shot workers. You do not implement the
task. A worker you never talk to will receive exactly: a fixed system note, the
source excerpts you list, and the task text you write. It has no tools and
cannot ask questions. The attached examples in {SLICES} (acpx-opening-preview,
detail-focus) are packets that were dispatched and landed; match their shape.
{map_note}
Write the packet for the change in objective.md. The worker will return an
exact old/new edit list; the harness adds the edit-list format and the return
block to your task text automatically, so do not write them.

Your task text must contain, as the examples do:
- Ownership: the files, and the exact functions, structs, constants and tests the
  worker may edit; what it must not edit and why.
- Goal in the operator's terms, with the acceptance sentence.
{contract}- Representation guidance only where the code forces a choice, naming the real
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

{sections}"""


def writer_task(custom_id, out, spec, context):
    return {
        "custom_id": custom_id,
        "context_files": context,
        "output_files": [f"grok:{out}"],
        "prompt": f"Slice ID: {custom_id}\n\n{spec.strip()}\n\n"
        f"Return exactly:\n=== FILE: {out} ===\n```markdown\n<complete packet file>\n```",
    }


EXAMPLES = [
    # Examples: helpers, and two landed packets (ranges plus text).
    f"grok:{SLICES}#L14-90",
    f"grok:{SLICES}#L362-432",
    f"grok:{SLICES}#L489-573",
]

PREVIEW_SPEC = writer_spec(
    map_note="""The objective for your packet is in objective.md. The repository map gives
every item, tests included, with its line number, and lists every line that
mentions the code this change touches.
""",
    contract="""- The behaviour contract in exact terms: the heading text, the columns in
  order, what each cell holds for each outcome, how widths are computed, what
  the empty case shows, and what the table looks like in the wide side preview
  and in the narrow inline preview. Give one worked example table as the worker
  must render it.
""",
)

PREVIEW_CONTEXT = [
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
    *EXAMPLES,
]

TURNS = f"{BUNDLE}/agent-turns"
TURNS_SPEC = writer_spec(
    map_note="""The objective for your packet is in objective.md. repo-map.md gives every
item, tests included, with its line number. mentions.md lists every line that
mentions the code this change touches.
""",
    contract="""- The behaviour contract in exact terms: how a turn's workflow is found, the
  palette in order, the hash written out, which cell takes the colour, and what
  a turn without a workflow looks like. Give one worked example: two workflow
  names and the palette entry each one maps to.
""",
)
TURNS_CONTEXT = [
    f"grok:{TURNS}/objective.md",
    f"grok:{TURNS}/repo-map.md",
    f"grok:{TURNS}/mentions.md",
    # Evidence: the per-run facts, the ledger state and its setters.
    f"grok:{MODAL}/ledger.rs#L53-67",
    f"grok:{MODAL}/ledger.rs#L240-315",
    f"grok:{MODAL}/ledger.rs#L411-415",
    # Evidence: the Agent Turns list, its row and its columns.
    f"grok:{MODAL}/ledger.rs#L2669-2806",
    f"grok:{MODAL}/ledger.rs#L2807-2977",
    # Evidence: test helpers and a test that builds sessions.
    f"grok:{MODAL}/ledger.rs#L3126-3185",
    f"grok:{MODAL}/ledger.rs#L4267-4297",
    # Evidence: how extras and sessions are loaded, and the row_extra tests.
    f"grok:{APP_MODAL}#L347-389",
    f"grok:{APP_MODAL}#L462-469",
    f"grok:{APP_MODAL}#L1007-1036",
    f"grok:{APP_MODAL}#L3684-3774",
    # Evidence: the run records, the loader and the binding reader.
    f"grok:{ACPX}/bundle.rs#L259-283",
    f"grok:{ACPX}/bundle.rs#L400-452",
    f"grok:{ACPX}/bundle.rs#L1211-1288",
    # Evidence: the session record and how its id is read.
    f"grok:{ACPX}/sessions.rs#L8-22",
    f"grok:{ACPX}/sessions.rs#L150-232",
    # Evidence: the theme's colours.
    f"grok:{RENDER}/theme/tokyonight.rs#L46-145",
    *EXAMPLES,
]

RUNS = f"{BUNDLE}/runs"
RUNS_SPEC = writer_spec(
    map_note="""The objective for your packet is in objective.md and its acceptance target in
mock.txt. repo-map.md gives every item, tests included, with its line number.
mentions.md lists every line that mentions the code this change touches and
every assertion on rendered text in the ledger's tests.
""",
    contract="""- The behaviour contract in exact terms: the tab row text, the order, the
  header line's cells, each indented line's label, value and omission rule, the
  cut to seven, what the selected section looks like, and what the grouped
  order still shows. Give one worked example: three runs (waiting, failed,
  done) as the worker must render them in a 66-column pane.
""",
    sections=SIX_SECTIONS,
)
RUNS_CONTEXT = [
    f"grok:{RUNS}/objective.md",
    f"grok:{RUNS}/mock.txt",
    f"grok:{RUNS}/repo-map.md",
    f"grok:{RUNS}/mentions.md",
    # Evidence: the tab, the per-run facts, the orders, the sections, the row types, the state.
    f"grok:{MODAL}/ledger.rs#L18-23",
    f"grok:{MODAL}/ledger.rs#L53-67",
    f"grok:{MODAL}/ledger.rs#L68-92",
    f"grok:{MODAL}/ledger.rs#L115-139",
    f"grok:{MODAL}/ledger.rs#L147-239",
    f"grok:{MODAL}/ledger.rs#L240-303",
    f"grok:{MODAL}/ledger.rs#L434-462",
    # Evidence: how entries, groups and list rows are built, and the indented lines.
    f"grok:{MODAL}/ledger.rs#L587-696",
    f"grok:{MODAL}/ledger.rs#L697-776",
    f"grok:{MODAL}/ledger.rs#L835-985",
    f"grok:{MODAL}/ledger.rs#L1042-1086",
    f"grok:{MODAL}/ledger.rs#L1202-1257",
    # Evidence: the render path: tab row, summary, list, section header, run row, state text.
    f"grok:{MODAL}/ledger.rs#L1547-1584",
    f"grok:{MODAL}/ledger.rs#L1639-1781",
    f"grok:{MODAL}/ledger.rs#L1782-2033",
    f"grok:{MODAL}/ledger.rs#L2064-2119",
    f"grok:{MODAL}/ledger.rs#L2120-2459",
    f"grok:{MODAL}/ledger.rs#L2575-2668",
    f"grok:{MODAL}/ledger.rs#L3099-3121",
    # Evidence: test helpers and the test that asserts the tab row.
    f"grok:{MODAL}/ledger.rs#L3126-3185",
    f"grok:{MODAL}/ledger.rs#L3624-3677",
    # Evidence: the help rows for this screen, and the run summary record.
    f"grok:{APP_MODAL}#L2182-2203",
    f"grok:{ACPX}/bundle.rs#L268-283",
    *EXAMPLES,
]

TASKS = [
    writer_task(
        "packet-writer-preview-step-table",
        f"{ROOT}/preview-step-table.packet.md",
        PREVIEW_SPEC,
        PREVIEW_CONTEXT,
    ),
    writer_task(
        "packet-writer-agent-turn-colour",
        f"{ROOT}/agent-turn-colour.packet.md",
        TURNS_SPEC,
        TURNS_CONTEXT,
    ),
    writer_task(
        "packet-writer-runs-sections",
        f"{ROOT}/runs-sections.packet.md",
        RUNS_SPEC,
        RUNS_CONTEXT,
    ),
]
