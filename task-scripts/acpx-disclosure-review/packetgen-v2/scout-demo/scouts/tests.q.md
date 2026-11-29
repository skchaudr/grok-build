Question (tests): which existing tests would a change to the Agent Turns row, or a new field on the per-run facts struct, have to touch?

The per-run facts struct is the one the /acpx modal builds for each run and hands to the ledger list state through a setter. Find it first.

Report:
1. Every place that struct is built with a literal that lists every field (no `..` rest syntax): path, line, and the enclosing function or test name. Give the total as a C line with the command that counted it.
2. Every test that renders Agent Turns rows, and what each asserts.
3. How an existing test reads the text or the style of one rendered cell: the helper names, and one example call.
4. The test helpers that build a turn's record and a run summary.
5. Every test or fixture that writes a run bundle to disk with session bindings in it (the JSON files a run keeps about its agent sessions), and the JSON shape it writes.
