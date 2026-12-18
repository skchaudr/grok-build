# Inspect, reply, compare

After review, open Grok ACPX in the root of `grok-build` on Air and enter **`/flow scouts`**.
The pager starts a Pi Workflows run in this directory and follows it. No JSON is needed.
Bare `/flow` is a recent/default file picker. It can miss a newly installed project workflow.

Press **F4** or use **`/acpx`**. Open the run and select a finished `packet_5`, `packet_6`, `packet_7` or `summary` step.
Press **Enter** for the inspector. **Tab** cycles available tabs, **[** and **]** move between attempts,
**Y** copies the current tab (raw JSON for structured output), and **Esc** goes back.
The packet step shows the exact file path, source ranges, byte count, SHA-256, reason and gap.
The full prospective builder input is in that file. The scout prompt includes extra examples that may be omitted from it.
Use Ctrl+C and choose Stop running in the active pager to cancel.

## What runs

1. `index` copies an explicit list of source files into a disposable directory. AEL checks the scoped bindings in
   `system.k` and the signature/verifier baseline in `ael.lock`. Gortex locates symbols in the copy using a private
   daemon. No repository registration in the shared daemon is needed.
2. Three sequential Claude Sonnet steps run through ACPX. Each sees only its own brief, required source,
   candidate examples and the small shared index. It selects examples and optional line ranges or flags a gap.
   PIW controls Claude and Antigravity harnesses here. The Claude allowlist requests Read and Grep plus PIW
   submission/update. Local Claude settings can grant more. The allowlist is not filesystem isolation.
3. Each packet action rechecks source identity and writes one content-addressed text file under
   `~/.pi/agent/workflows/scout-packets/<run-id>/`. `summary` returns the three receipts and ends the run.
   No approval stops, builder, repository writes, integration or build stages. A failed prerequisite stops execution.
   A recorded gap or size warning stays visible without holding up the other scouts.

## Review before launch

| Slice | Prospective output | Check against the receiving code |
| --- | --- | --- |
| 5 | decision_view.rs | The integrator resolves large decision artifacts before passing the request to the renderer. The display receives standard presentation blocks. |
| 6 | decision_editor.rs | Both gate selection paths and paste must reach the editor. The existing answer path consumes the selected key and text. |
| 7 | plan-comparison.ts | The workflow supplies two successful plan versions and consumes standard presentation blocks. Persistent slice IDs and model/permission fields are proposed additions to the AA example. |

`assembled` means mechanical checks passed. Inspect whether the selected excerpts suffice.
`missing context` means the packet is incomplete. `review size` flags a packet above the previous sample's
46,687-byte upper end. Check any substantially larger packet with Sab before a future Fable dispatch.

Local prerequisites are the sibling `pi-workflows` and `aa-cli` checkouts, Gortex on PATH, the AEL binary at
`../switch-decision-harness/runs/aa/ael-bin/ael` (or an absolute `AEL_BIN`), and authenticated Claude through ACPX.
Run `node --test .pi/workflows/tests/scouts.test.mjs` from the repository root for offline checks.
Review the workflow and this directory together. Restart with a new run after changing the helper sources.
