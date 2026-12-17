# Workflow bench plan

Goal: in `grok-build`, change the interface that `grok acpx` opens, so that Sab can design a workflow, launch it, save it and use it again.

Sab approved the five parts and their order on 2026-12-16. Each part goes through the `build-part` workflow as one run. Copy the steps into `task` and the "Done when" line into `done_when`.

The interface is in `crates/codegen/xai-grok-pager`. Sab's workflows are in `.pi/workflows` and `workflows`. The engine is the separate `pi-workflows` repository: use what it offers and do not change it.

## 1. Home screen

1. `grok acpx` opens the Workflows list, the same list that F5 shows today.
2. "New workflow" and "Talk to an agent" are at the top.
3. Esc always returns here.

Done when: `grok acpx` opens on the workflows, with "New workflow" and "Talk to an agent" at the top.

"Talk to an agent" starts Grok by default. Sab can choose Claude (`grok claude`) or Pi (`grok grok-pi`) instead. Today `grok acpx` has no model behind it and answers plain text with help.

Lead: the `grok` shell function already starts each of these, and `grok pick` already offers an agent picker. Both are in `~/.grok-hub/scripts/hub`. Reuse them.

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
