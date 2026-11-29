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

Question (tests): which existing tests would a change to the Agent Turns row, or a new field on the per-run facts struct, have to touch?

The per-run facts struct is the one the /acpx modal builds for each run and hands to the ledger list state through a setter. Find it first.

Report:
1. Every place that struct is built with a literal that lists every field (no `..` rest syntax): path, line, and the enclosing function or test name. Give the total as a C line with the command that counted it.
2. Every test that renders Agent Turns rows, and what each asserts.
3. How an existing test reads the text or the style of one rendered cell: the helper names, and one example call.
4. The test helpers that build a turn's record and a run summary.
5. Every test or fixture that writes a run bundle to disk with session bindings in it (the JSON files a run keeps about its agent sessions), and the JSON shape it writes.
