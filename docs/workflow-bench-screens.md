# Workflow bench screens

Approved by Sab on 2026-12-22. Where this differs from `workflow-bench-plan.md`, this file is newer.

## Sab's words

- "turn this into a workflow design bench. So, if I open up that workflow, yes, it should give me the option to view it, to view different steps. To add a step, remove a step, to change the tool calls, change the task prompts, like all of those things, and I should be able to do that from scratch or from choosing a past workflow"
- "I should be able to see available workflows that are available to the server. I mean, at the very least, what's available in the current the project working directory."
- "for some reason agents always thing 'stuff the screen with as much info as possible = better'"
- "I particularly like the clean formatting of gtop, and abtop has a great popup panel that is used to toggle on and off settings with ease, so much of workflows can be done this way, taskdog tui gets points for care for theme and navigation ease"
- "acpx modal currently tries to fit everything into one screen when toggles and filters could keep the info cleaner and more organized"
- "a better home screen, make it less into a chat agent window homescreen and a workflow hub homescreen"
- On the acpx modal: "its mostly good just needs a little de-cramming done to it"

## Home

The panels in `hub-panels.md`. They replace the single list drawn here on 2026-12-22.

## Bench

The one screen for a workflow, opened by Enter on it. It is made of panels, switched as on Home. Steps, and the selected step's prompt and settings, start on; recent runs start off. The drawings show the steps panel alone.

An existing workflow opens on its steps, in order. `n` opens the same screen with no steps.

```
 message-viewer-return

 ▸ scout
   build
   apply
   integrate
   verify
   review
   decide
   land


 ↵ settings   a add   d remove   r run   ? help
```

Enter on a step opens the settings popup over the list, in the manner of abtop's Config panel: a short list, the current value beside each name, Enter or Space to change it.

```
 message-viewer-return

 ▸ scout      ╭────────────── scout ──────────────╮
   build      │                                   │
   apply      │ ▸ Model            sonnet         │
   integrate  │   Session          work           │
   verify     │   Read             on             │
   review     │   Edit             off            │
   decide     │   Bash             gortex only    │
   land       │   Call limit       15             │
              │   Prompt           open           │
              │                                   │
              │  Space change   ↵ open   Esc back │
              ╰───────────────────────────────────╯
```

- `Prompt` opens the full text in an editor.
- Edits go into the real workflow file, and pi-workflows checks it after each change.
- During a run the steps screen stays the same and each step gets a mark as it finishes.
- Past runs, checks and loops show only when asked for.
- Colours come from the grok theme.

## acpx modal

The screens for a run, all runs, sessions and the inspector. Panels as on Home: keep what works, and move what crowds the screen behind a toggle, a filter or a popup.
