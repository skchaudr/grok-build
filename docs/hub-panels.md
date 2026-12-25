# Hub panels: the `grok acpx` home screen, and fixes to the step editor

## Sab's words (2026-12-22)

- On abtop: "I do not have to decide on one thing, I can decide between 7 things, plus the theme. That's a clear solid TUI ops hub"
- "Hm you seemed to miss the point of abtop and toggling on panels"
- "The core parts of a workflow for me would be the model, harness, the steps, recent runs, past workflows, for checks and tests the only one that matters is `workflows`"
- "The only steps I want to see on the home page is if its a live workflow, or the most recently ran, otherwise, hitting enter on a workflow should open up the acpx modal which covers it all"
- "So live/recent, past runs/library of runs"
- "I guess workflows check on the hub but no blockers is pointless, the other info it provides is important"
- "We could have one letter and one menu that held all those actions and I so I wouldnt have to start every session with ? or memorize a letter"
- "for some reason agents always thing 'stuff the screen with as much info as possible = better'"
- "I particularly like the clean formatting of gtop, and abtop has a great popup panel that is used to toggle on and off settings with ease"
- 2026-12-24, on the second Opus review, which turned on all six Home panels at 80x24 and reported them as "six slivers" next to abtop: "Wtf I wish I could street the workfflow, like did the Opus reviewer not look at abtop at all???? YEAH if you HAVE ALL panels on the screen, they are not going to all be nice and big"
- 2026-12-24, on the run shipping only when the reviewer asks for no more fixes: "Also, I FUCKING HATE this idea of "No more fixes" NEVER IN THE HISTORY OF SOFTWARE HAS THERE EVER BEEN BUG FREE SOFTWARE"

## For the reviewer

- The question is whether this is good enough to ship, not whether it has faults. It always will.
- Send work back in `fable` or `sonnet` only if it crashes, loses or overwrites someone's work, or makes one of the main things impossible: finding, opening, editing or running a workflow, or following a run.
- Every other mistake goes in `leftovers`, even an easy one. Leftovers ship and are fixed later.
- Judge Home with its default panels on (1, 2 and 3). Small panels when all six are on is expected, not a fault.
- Use abtop before comparing with it: switch its panels on and off, and open its Config popup. That review only captured its opening screen, with two panels showing.
- Compare the same number of panels at the same size.

## An agent's proposal, not yet seen working by Sab

The panels are the screen. Each stands on its own, and those that are on share the space.

| Key | Panel | Starts | Shows |
|---|---|---|---|
| 1 | Live / latest run | on | the running workflows, or the most recent run when none is running |
| 2 | Steps | on | the steps of that live or latest run only |
| 3 | Past runs | on | one row per run, newest first |
| 4 | Workflow library | off | every workflow file, never-run ones included |
| 5 | Models + harnesses | off | the harness and model of each step of the live or latest run |
| 6 | Workflow check | off | for the highlighted workflow: where it asks first, what it changes, its retries, what a step error does, what is untested |

```
╭───────────────── Panels ─────────────────╮
│ ► Theme                  catppuccin      │
│   Live / latest run (1)  on              │
│   Steps (2)              on              │
│   Past runs (3)          on              │
│   Workflow library (4)   off             │
│   Models + harnesses (5) off             │
│   Workflow check (6)     off             │
│                                          │
│   Enter/Space to change   Esc close      │
╰──────────────────────────────────────────╯
```

- `c` opens this popup. The number keys switch a panel without it.
- `g` keeps the actions: run, new, filter, chat. Enter on a workflow opens its one screen, where its steps are read and edited. Enter on a run opens the run screen.
- What is on, and the theme, are remembered for the next start.
- Data comes from what the hub already loads. `pi-workflows check <file> --cwd <dir> --json` runs off the render path and is kept until the file changes.

## Fixes from the last run, in the same change

Sab, 2026-12-22: "why would we possibly want to run it as two workflows if we are working on the same surface area"

1. Step editor: turning a step's Bash off and on loses its limit. `Bash(rg:*)` becomes off, then "gortex only", with no way back to `rg`.
2. Step editor: a prompt built by code is read only.
3. Duplicate drafts a request for an agent. It should copy the file under a new name.
4. A new workflow cannot be renamed.
5. Run view: Enter does nothing on a running step.
6. Done already: three tests were failing when the Tab change landed (`d2e36f25`): two in `shift_tab_cycle_thinking_tests`, and `external_ctrl_o_defaults_to_write_edit`.
7. Home listed one workflow, because it reads only the folder it is started in and a global folder that holds `loop`. List the workflows of every repository in ~/repos, wherever it is started. Sab, 2026-12-24: "the home screen was so bad, literally only one workflow showed, I do not use the function keys often so F4 to find all took way too long"
