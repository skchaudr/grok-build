# AGENTS.md

If this document is REFERENCED directly, of course follow it, but if not, do not assume every last part is relevant to your task or overrides it. 

In Sab's parallel-slice generation workflow, the Fable 5.2 run cost about 15 times as much as any of his other runs. Check the context size of each slice packet before dispatch, and ask Sab before proceeding if it's substantially larger than usual.

For all other agents, this grok build fork is playing a very important role in agentic observability and legibility. The goal is always makechanges and then build locally and rsync it over to sab-air (ssh sab-mini@sab-air) 

Build and install with `scripts/install-fork.sh`: one cargo run builds grok-fork and grok-traces, installs both here and on sab-air, and fails on a checksum mismatch.

Any change to a theme or to how a TUI screen is coloured: look at it on screen in every shipped theme (`GROK_THEME=<name>`), not only at the contrast test (`visibility_tests`). Sab, 2026-11-11: every theme must be "distinct and clear and visually confirmed and verified by any agent working on it".

## Execution and delivery judgment

For kickoff, delegation, review and release decisions, read `.pi/agents/delivery-policy.md` and include its policy in delegated assignments; Rex does not auto-load role files. Co-design the actual task workflow with the operator before creating or launching it; the experimental kickoff/landing definitions and prompt are archived in `/Users/sab-mini/repos/pi-workflows/archive/grok-build/2026-11-17/`, not installed here. Do not mistake activity for progress or a reviewer finding for repair authority: disposition each claim, repair only accepted material delivery blockers, and preserve nonblocking notes/unknowns. Control execution with stage permissions and routing, not arbitrary agent tool/turn quotas. Existing build/install guidance applies only within the user's actual delivery authority; drafting a workflow does not authorize product execution.


For workflow operability work, read [the workflow operator map](docs/workflow-operator-map.md) before changing the Grok Build TUI, ACPX dispatch, or Pi Workflows integration.

## Project memory

Before acting on plan state, ownership, rules or what's next, query the project's objects in `.mygraph/objects.jsonl`: one JSON object per line, rebuilt by a git hook after each commit. Filter by field first; search for words only to narrow the result.

| Field | What it holds |
|---|---|
| `meta.kind` | `commit`, `file`, `file-section` |
| `status` | `current` (at HEAD) or `historical` (commits) |
| `meta.path`, `meta.heading` | the file, and the heading of the section |
| `affects.files[].path` | files a commit touched |
| `evidence[0].ref` | where it is written: `path:line` or a commit sha |
| `summary` | the original text, unchanged |

This repo has no rooms yet, so every object has `type` `observation` and room `root`; do not filter on those. The file is about 150 MB: always go through `jq` with a filter, never read it whole.

```bash
f() { jq -r "select($1) | \"\(.evidence[0].ref): \(.summary[:200])\"" .mygraph/objects.jsonl; }
f '.meta.path=="docs/workflow-operator-map.md"'                                       # the sections of a file
f '(.meta.heading//"")|test("install";"i")'                                           # sections by heading
f '.meta.kind=="commit" and any(.affects.files[]; .path=="scripts/install-fork.sh")'  # a file's history
f '.meta.kind=="file-section" and (.summary|ascii_downcase|contains("leader"))'       # a word, in document sections (slowest, about 5 s)
```

- `current` on a file only means it is still at HEAD, not that it is still true. Open `evidence[0].ref` before acting on it.
- No `.mygraph/` folder on this machine, or no field fits the question: `python3 ~/repos/MyGraph/tools/mygraph.py ask grok-build "<question>"`.

## Definitions

`definitions.jsonl` at the repo root says what this project's words mean and how they relate, one line per term and scope.

- Unsure what a word means here? Check first: `rg -i '"term":"ledger"' definitions.jsonl`. The line whose scope is the closest folder wins; `/` covers the whole repo.
- `relations` holds how a term connects to others, as [verb, term, condition].
- Use a defined word as it is. Do not repeat its definition in docs.
- Not there, or it means something else in this folder? Add a line in the same format, then carry on. Define a word only when its meaning here would surprise a capable agent.
- Meaning changed? Edit the line; git keeps the old one. Never add a second line for the same term and scope.
- `draft` means Sab has not confirmed it. Only Sab's word makes it `current`.
