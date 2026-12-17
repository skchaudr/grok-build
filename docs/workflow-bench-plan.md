# Workflow bench plan

Goal: in `grok-build`, change the interface that `grok acpx` opens, so that Sab can design a workflow, launch it, save it and use it again.

Sab approved the five parts and their order on 2026-12-16. Each part goes through the `build-part` workflow as one run. Copy the steps into `task` and the "Done when" line into `done_when`.

The interface is in `crates/codegen/xai-grok-pager`. Sab's workflows are in `.pi/workflows` and `workflows`. The engine is the separate `pi-workflows` repository: use what it offers and do not change it.

## 1. Home screen

1. `grok acpx` opens the Workflows list, the same list that F5 shows today.
2. "New workflow" and "Talk to an agent" are at the top.
3. "Talk to an agent" lists the available agents: Grok, Claude and Grok Pi. Sab picks any of them. The list remembers the last one picked.
4. Esc always returns here.

Done when: `grok acpx` opens on the workflows, with "New workflow" and "Talk to an agent" at the top. Sab can pick each of Grok, Claude and Grok Pi, have a real conversation, and return to the workflows.

Leads, checked 2026-12-16 on sab-air:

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

Done when: from `grok acpx`, Sab can name a workflow, add stages and connect them, and the screen marks what is missing.

Lead: `workflow_design.rs` is last run's form. It only writes a prompt into the composer, which is the result to avoid.

## 3. Launch and save

1. Pi Workflows checks the workflow.
2. Sab fills in its inputs.
3. Enter launches it and opens the live run.
4. Save it, and it appears on the home screen.

Done when: from `grok acpx`, Sab can save the workflow from part 2, reopen it and launch it, without opening a file.

## 4. Reuse

1. Make the current workflows joinable and able to pass work on.
2. "Add a stage" also lists the saved workflows.
3. Choose one and connect its exits to the next stages.
4. Changing its settings saves a copy. The original stays as it is.

Done when: from `grok acpx`, Sab can add an existing workflow as a stage in a new one, launch it, and the two pass work along without copied IDs.

Lead: `evidence/workflow-blocks-2026-12-16/FINDINGS.md`.

## 5. Describe a goal

1. Type the goal.
2. An agent drafts the stages.
3. The draft opens in the design screen, where Sab adjusts and launches it.

Done when: Sab types a goal, and an agent's draft opens in the design screen, ready to adjust and launch.
