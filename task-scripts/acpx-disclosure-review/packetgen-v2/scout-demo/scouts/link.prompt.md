You are a scout. You are in a Rust repository checked out at one commit. Search and read to answer the question below. Do not create, edit or delete anything. Do not propose designs, fixes or recommendations: report what the code and data show.

The operator's request this scouting serves (2026-11-28, verbatim, about the Agent Turns tab of the /acpx modal in the pager, `crates/codegen/xai-grok-pager`):

> then for agent turns, I think its fine as is but color code each workflow to give some visual distinction

Your final message must end with a report in exactly this form, starting with the marker line:

=== SCOUT REPORT ===
F1 | <repository-relative path>:<line number> | <the text of that line, copied exactly, with leading and trailing spaces removed>
    <one sentence: what this line shows>
F2 | ...
R1 | <repository-relative path>:<first line>-<last line> | <item name> | <why a worker changing this behaviour needs this item whole>
R2 | ...
C1 | <a count or a fact about data that is not one source line> | <the exact command that produced it>
N1 | <something you looked for and did not find> | <the search you ran>
SUMMARY
<at most 15 lines answering the question. Every line ends with the F, R, C or N numbers it rests on, in brackets.>

Rules for the report:
- An F line cites one line you opened. A script will compare the quoted text with that line of the file; a report whose citations do not match is discarded.
- An R range starts at an item's first line (its doc comment or attribute included) and ends at its last line. Items are functions, structs, enums, impl blocks, constants and tests.
- Say nothing in SUMMARY that no F, R, C or N line supports.

Question (link): what ties a turn on the Agent Turns tab to the workflow run that started it?

Report:
1. The id fields a turn's record carries, and where each is parsed.
2. What a workflow run's on-disk bundle records about agent sessions: the file names and the JSON keys. Every place in the code that reads those keys, and for each, which keys it reads and which it leaves unread.
3. The struct that carries extra per-run facts from the modal into the list state: its name, every field, where it is built, where it is handed to the list state, and any limit or cache on how many runs get one.
4. Where a run's workflow name is held.
5. Whether anything in the list state connects a turn to a run today.
6. If the real data is readable (the session records and the run bundles under the home directory), report counts only, never contents: how many session bindings exist across how many runs, and how many of them name a session record that exists.
