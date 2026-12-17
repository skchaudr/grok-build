# Workflow bench plan

Goal: in `grok-build`, change the interface that `grok acpx` opens, so that Sab can design a workflow, launch it, save it and use it again.

Sab approved the five parts and their order on 2026-12-16. Each part goes through the `build-part` workflow as one run. One part at a time: each part changes the code that the next scout reads. This file says what the product does, and scouts and builders get it. How we judge the result is in `docs/workflow-bench-review.md`, and no scout, builder or integrator gets that.

The interface is in `crates/codegen/xai-grok-pager`. Sab's workflows are in `.pi/workflows` and `workflows`. The engine is the separate `pi-workflows` repository: use what it offers and do not change it.

## What every screen does

- It says what the person can do next, and where each choice leads.
- Each row helps them choose: it says what a thing is for. A file path is not a description.
- It uses the data that the pager already has. The run table in `piw`, the separate viewer, sets the density: status, steps, reruns, failures, each step's result, start time and duration.
- It works at a normal and at a small terminal size.

## 1. Home screen

The layout is proposed, not approved yet.

1. `grok acpx` opens the home screen. It asks "What do you want to do?" and offers these paths, each with one line that says where it leads:
   - Run a workflow
   - Reuse or edit a workflow
   - Design a new workflow
   - Talk to an agent
2. Anything that waits for Sab is shown above the rest, with the question it asks.
3. Recent runs fill the rest of the screen, in the style of the `piw` run table. Enter opens the run.
4. Each path guides the next choice. "Reuse or edit" lists the workflows with what each is for, its stages, its last result and its usual duration. Then it asks: run it as it is, change a copy, or use it as a stage in a new workflow.
5. "Talk to an agent" lists the available agents: Grok, Claude and Grok Pi. Sab picks any of them. The list remembers the last one picked.
6. Esc goes back one step, and always ends here.

Until part 2 exists, "Design a new workflow" opens the current form. The screen says so.

Leads, checked 2026-12-16 on sab-air:

- `piw` (`~/.cargo/bin/piw`) draws the run table that Sab likes. The pager does not have that table. It has the data: `RunSummary`, `Run` and `Step` in `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` hold status, times, the waiting step and each step's outcome.
- The workflow list knows only a name, a path and a source (`views/workflow_library.rs`, `Entry`). Pi Workflows has no field for what a workflow is for. A one-line comment at the top of each file can hold it, next to the `@workflow-input` comments.
- The pager already holds several agents at once: `crates/codegen/xai-grok-pager/src/app/agent_choice.rs`, filled from `--agent-choice NAME=CMD` or `[[agent_choice]]` in the config. Reuse it.
- `~/.grok-hub/scripts/hub/gb` already starts it with several agents, for example `grok claude grok-pi acpx`. In that script `fork` is Grok (`grok agent stdio`). Several agents need a leader, which the script starts. `grok acpx` alone starts only the workflow driver.
- Grok, Claude, Grok Pi and acpx each answered `initialize` and opened an empty session outside the pager. No message was sent.
- All four also work together in one pager. Tested off-screen with the installed build: `gb fork claude grok-pi acpx`, then `/new` and the picker. Each opened its own session under one leader. F5 opened the Workflows list in each, and Esc closed it. No message was sent and no workflow was launched.
- The picker is titled "Machine" and lists Grok as `fork`. Both names need to change for this screen.
- Typing the first character on the welcome screen starts a session on the first agent without asking. Only `/new` opened the picker.
- From the code, not tested: a Pi Workflows launch from F5 goes through the pager itself (`app/modals.rs`, `launch_piw`), not through the session's agent.
- The existing picker always starts on the first agent. It does not remember the last one.
- The F5 action is limited to the agent screen (`actions/defaults.rs`, `OpenWorkflows`).
- acpx wording ("Steps" for "Subagents") is set once per launch, from the launch agent, not per session (`app/event_loop.rs`, near `ACPX_AGENT_NAME`).

Lead: `archive/workbench-stages-draft-2026-12-16.patch` contains uncompiled code that opens on the list.

## 2. Design from scratch

1. Name the workflow and say what it is for.
2. Add a stage: what it does, and whether an agent, a script or Sab does it.
3. Set what the stage can touch, its limit and what it hands on.
4. Choose what comes next, including branches and going back.
5. The screen marks anything that is missing.

Lead: `workflow_design.rs` is last run's form. It only writes a prompt into the composer, which is the result to avoid.

## 3. Launch and save

1. Pi Workflows checks the workflow.
2. Sab fills in its inputs.
3. Enter launches it and opens the live run.
4. Save it, and it appears on the home screen.

## 4. Reuse

1. Make the current workflows joinable and able to pass work on.
2. "Add a stage" also lists the saved workflows.
3. Choose one and connect its exits to the next stages.
4. Changing its settings saves a copy. The original stays as it is.

Lead: `evidence/workflow-blocks-2026-12-16/FINDINGS.md`.

## 5. Describe a goal

1. Type the goal.
2. An agent drafts the stages.
3. The draft opens in the design screen, where Sab adjusts and launches it.
