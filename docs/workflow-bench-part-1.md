# Part 1, home screen: what the first run starts from

Status: draft, not approved by Sab. The three sections match the `build-part` inputs `task`, `done_when` and `hints`. The whole plan is in `docs/workflow-bench-plan.md`.

## task

Make `grok acpx` open on a home screen that asks what the person wants to do and guides the next choice. It replaces the blank welcome screen for `grok acpx`. Other ways to start the pager keep their own welcome screen.

The home screen has three areas:

1. **Four paths:** run a workflow, reuse or edit one, design a new one, talk to an agent (Grok, Claude or Grok Pi). Each path says where it leads, and its next screen offers the next choice.
2. **Waiting for you:** each run that waits for an answer, with its question. Enter opens the question.
3. **Recent runs:** status, workflow, steps, each run of a step in order, start time, duration. Show failed and cancelled runs as what they are.

A list of workflows shows what each one is for, its stages and its last result. It does not show a file path as the description. Each workflow needs a one-line description that the screen can read.

"Design a new one" keeps what exists today until part 2 replaces it, and says so plainly. It must not look finished.

Quality bar: meeting only the letter of `done_when` fails. A bare list of names and paths fails. Every screen tells a first-time user what they can do next and where it leads. Use real data.

## done_when

A person who has only `grok acpx` and one of these goals can reach it with no outside help:

- Get a plan made for adding CSV export, and approve it.
- Find out what ran last and whether it worked.
- Take a workflow you already have and make your own version of it.
- Talk to Claude, then get back to where you started.

## hints

Leads from earlier work. They are not limits. Check any line marked "not confirmed".

**Seen in the running app (installed build, 2026-12-16)**

- `gb fork claude grok-pi acpx` runs all four agents in one pager. `/new` opens the picker. Each agent opened its own session under one leader. No message was sent, so a real conversation is not confirmed.
- F5 opened the Workflows list inside each of the four sessions, and Esc closed it. On the welcome screen F5 does nothing.
- The first character typed on the welcome screen starts a session on the first agent without asking.
- The picker is titled "Machine", lists Grok as `fork`, and does not remember the last pick.
- In the Workflows list, `l` opens the newest run of any workflow, not of the selected one.
- A cancelled plan shows as "completed", and the footer still says that the run continues.
- The preview misses stages: `scouts` shows 1 of 8. `beta8-merge` looks ready to launch, but Pi Workflows rejects it.
- "New workflow" puts a prompt in the composer. In an acpx session that only prints help text, because the acpx agent is a command driver and not a model.

**Where the code is** (under `crates/codegen/xai-grok-pager/src/` unless noted)

- Agent picker: `app/agent_choice.rs`.
- F5 list and its screens: `views/workflow_workbench.rs`, `workflow_library.rs`, `workflow_preview.rs`, `workflow_config.rs`, `workflow_live.rs`, `workflow_design.rs`, `workflow_navigation.rs`.
- Launch: `launch_piw` in `app/modals.rs`. From the code, the pager launches the run itself and not through the session's agent. Not confirmed by a run.
- Runs and gates: `piw/` (`mirror.rs`, `gate.rs`), `views/acpx_modal.rs` (F4), `views/decision_view.rs`, `views/decision_editor.rs`.
- The run table that Sab likes is in `piw`, the separate viewer, and not in F4. Its columns: status, workflow, steps, reruns, failed, last step, each run of a step, started, duration, run id. The pager already loads the same kind of data.
- Launcher: `~/.grok-hub/scripts/hub/gb`, outside this repository. Several agents become repeated `--agent-choice NAME=CMD`, and the first is the default. `GB_PAGER` and `GB_GROK_ACPX_ACP` override the binaries.
- Shelved draft: `archive/workbench-stages-draft-2026-12-16.patch`. It has code for F5 on the welcome screen, for opening on the list, and for real stages from the Pi Workflows resolver. It was never compiled, and it orders stages wrongly when a workflow loops.
- The resolver returns a workflow's nodes and edges without starting a run, but it loads the module, so top-level code runs. Input fields are in `// @workflow-input` comments, not in its answer. How to call it: `evidence/workflow-blocks-2026-12-16/resolve.sh`.

**Find these first. Nobody has answered them.**

1. How does `grok acpx` start with all the agents? Today it starts only the workflow driver. Can the pager do it, or must the launcher outside this repository change?
2. Where does the home screen get "waiting for you" across runs, before any session is open?
3. How does a person get from a conversation back to the home screen, and what happens to the session?
4. Where is the last agent pick saved, and what already saves choices like it?
