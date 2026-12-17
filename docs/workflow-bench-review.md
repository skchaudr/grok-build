# How we judge the workflow bench

For Sab, Astra and the lead. Do not put this text in the task or hints of a scout, builder or integrator: they would build to pass it.

## Standard: zero-context usability

Agreed by Sab and Astra, 2026-12-17. A fresh reviewer gets exactly two things: `grok acpx`, and a goal. No walkthrough, remembered shortcuts, source or briefing. Can they discover, configure, launch, observe and interact with a workflow on their own? Every point where they need outside guidance is a usability finding.

Each fix gets a new reviewer, because the last one has learned the screen.

- A screen that only meets the letter of "Done when" fails.
- Sab's example of a screen that works and is still bad, 2026-12-16: the F5 list. It shows a name and a file path, and leaves the rest of the screen empty.

## Goals for part 1

Proposed, not confirmed by Sab. These lines are the `done_when` input of the run.

- Get a plan made for adding CSV export, and approve it.
- Find out what ran last and whether it worked.
- Take a workflow you already have and make your own version of it.
- Talk to Claude, then get back to where you started.

Parts 2 to 5 have no goals yet. Write each in plain words, with no button or screen names.

## Done when

Approved by Sab with the plan, 2026-12-16. Part 1 was extended with the agents on the same day.

- **1. Home screen:** `grok acpx` opens on this screen. Without help or a file path, Sab can tell what each path does, see what waits for him and what ran last, and reach a workflow to run or reuse. Sab can pick each of Grok, Claude and Grok Pi, have a real conversation, and return here.
- **2. Design from scratch:** from `grok acpx`, Sab can name a workflow, add stages and connect them, and the screen marks what is missing.
- **3. Launch and save:** from `grok acpx`, Sab can save the workflow from part 2, reopen it and launch it, without opening a file.
- **4. Reuse:** from `grok acpx`, Sab can add an existing workflow as a stage in a new one, launch it, and the two pass work along without copied IDs.
- **5. Describe a goal:** Sab types a goal, and an agent's draft opens in the design screen, ready to adjust and launch.
