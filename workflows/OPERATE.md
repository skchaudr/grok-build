# Operating workflows in Grok ACPX

One screen to pick a workflow, review its input, launch it and follow the run. F4 stays the global run ledger.

## Open it

| From | Key |
|---|---|
| Agent view, prompt idle or focused | **F5** (listed as `F5 workflows` in the shortcuts bar and in `?` help) |
| Slash command | `/acpx flows` or `/acpx flows <run id>` |

Esc walks back one screen at a time and never stops a run. The last Esc closes the workbench.

## Screens

1. **Library**: workflows found in `.pi/workflows` (project) and `~/.pi/agent/workflows` (global).
   `j/k` move, `/` search (typing filters; Esc clears), `Enter` preview, `n` new, `e` edit, `d` duplicate, `l` latest run, `r` rescan, `F4` ledger.
2. **Preview**: what the file declares (steps, gates, edges), read from source text only. Nothing is executed. `Enter` or `c` continues to launch, `j/k` scroll.
3. **Launch review**: choose a field with ↑/↓, press Space, type a value and press Enter to apply it. Press `x` to clear a field. For JSON use `e`, then `Ctrl+S` to accept. **Enter on the review launches**. Opening this screen never launches. Esc keeps your input for next time.
4. **Live run**: header, progress, what the run is doing or waiting on, step list, selected step detail.
   `j/k` pick a step, `f` follow the newest step, `J/K` scroll, `i` or `F4` inspect, `r` replay the step's session, `a` ask the agent about the run.

Launch starts Pi Workflows in the session directory and follows the returned run ID. F4 also lists it after you close the workbench.

## Try a revision without using a model

Open F5, select `plan-review`, then press Enter twice. Set `demo` to `true` with Space, type `true`, press Enter to apply, and press Enter on the review. For a real Sonnet plan, fill in `brief` instead. Approval returns the agreed plan. Execution is a separate step.

To add fields to your own workflow, put one comment per input above the imports, for example `// @workflow-input id! integer Slice number`. Types are text, identifier, tools, bool and integer. A trailing ! makes the key required. Workflows without these comments use the JSON editor.

## Gates

On a waiting run, `i` or `F4` opens the same inspector as the global ledger, inside the workbench. Press `d` to inspect the proposal. Select Revise to write notes. Enter reviews the text, Enter again sends it. Esc from review returns to editing. Open the next decision to compare revisions and approve or revise again. Esc returns to the live run on the same step.

## Design drafts

`n` / `e` / `d` collect a name and what the workflow should do, then **put an editable prompt in the composer**. Nothing is sent. Text already in the composer is kept; the draft goes below it. The prompt tells the agent not to write any file until you approve the design.

## Not obvious

- `r` replay opens the read-only session view. Esc returns to the workbench where you left it.
- A launch error appears in the workbench. Check F4 for an existing run before retrying.

## Check that it works

Computer-checkable acceptance for this surface: `cargo test -p xai-grok-pager workflow_workbench` and `cargo test -p xai-grok-pager open_workbench`. Live check: launch a workflow that parks at a human gate, confirm the live view shows `waiting on` with its choices, answer through `F4`, and confirm the same run keeps updating.

## Build a part from a task: `build-part`

Carries one task from scout to build to integrate to verify and commits it. Each verified problem goes back to the stage that owns it. Drafted and tested with made-up stage answers only. No live run has happened yet.

**Start.** In F5 pick `build-part` and fill the form. Required: `task`, `done_when` (goals for someone who has never seen the app, one per line that starts with `- `; only the reviewers see them) and `mini_builds`. Set `mini_builds` to `true`: it states that the build and tests on the Mini are approved. The run refuses to start without it. Optional: `hints` (leads for the scout) and `target` (a suggested file; the scout and the builder may choose another with a reason). With no `target`, the scout suggests the file and cites the line that shows why.

**What it does.**
1. Scout reads the code with Gortex and writes the builder's packet.
2. Builder (Fable) returns the code. The workflow saves it under `~/.pi/agent/workflows/build-part/<run>/` and copies it to the suggested path only if no file is there.
3. Integrator (Sonnet) places and wires it. It may merge into an existing file. It owns the final placement.
4. Verify builds and runs the targeted tests on the Mini in a separate git worktree (`~/.cache/piw-build-part/<run>` there). The Mini's own checkout keeps its files. Then each goal goes to a new Sonnet newcomer, who gets only `grok acpx` and that goal, in a private Rex session on the Mini that opens the new build. It opens no window. A second Sonnet step with the full context turns what they met into a pass or one problem. A goal that was not reached cannot pass.
5. On a pass, the workflow commits exactly the touched files to `main`, pushes, and ends.

**What it asks.** One question at most each time the reviewer finds a problem only you can settle. Type an answer, or cancel. The run then continues at the stage the reviewer named, with your answer. The scout may also ask its own question, as `scout` does alone. There are no other gates.

**How it ends.** The final result has an `outcome`.
- `done`: committed and pushed. It lists the commit, the files, the notes, the findings (each point where a newcomer was stuck or had to guess) and the open decisions. The binaries are not installed; run `scripts/install-fork.sh` when you approve it.
- `stopped`: no source is committed. It gives the reason, the problem with its evidence, what was tried, and `left_changed`, the files still changed in the checkout. Reasons: the same problem came back after a fix; the scout is blocked or cancelled; the rebuild packet is over the builder's 46687-byte limit; you cancelled a question.
- `not_committed`: the reviewer passed but the commit or push failed. The result gives the error. The files stay in the checkout.

**Cancel.** `/workflow cancel` in Pi, Ctrl+c then Stop in Grok Build, or `run.cancel` from a client. Cancelling mid-run leaves the changed files in the checkout and commits nothing. The Mini worktree stays; remove it with `git worktree remove --force ~/.cache/piw-build-part/<run>` on the Mini.

**Not obvious.**
- A rebuild packet is the last packet, the problem and the previous code. A large first return (about 20 KB or more) makes a second rebuild too big, and the run stops with the size.
- Starting a run does not approve anything else: no install, no other build.
