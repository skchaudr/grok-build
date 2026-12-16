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
