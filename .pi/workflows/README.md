# Scout a set of slices

From Grok ACPX in the root of `grok-build`, enter **`/flow scouts`** after review.
Follow the pager, or press **F4** and open the run. Select a finished step and press
**Enter** for its output. The final **summary** lists the packets. Use **Y** in the
inspector to copy the current tab.

| Step | What to look for |
| --- | --- |
| index | Starting Gortex matches for each slice |
| scout_5 / 6 / 7 | Sonnet's own selections, short rationale and missing context |
| packet_5 / 6 / 7 | File path, source references, UTF-8 bytes, digest and status |

Each Sonnet scout uses the existing Claude ACPX harness in a separate sequential step.
The workflow requests Read, Grep, Glob and Bash scoped to `node workflows/lookup.mjs`.
PIW provides submission and update tools. Local Claude permission settings can broaden access.
There are no human gates. The run ends at the receipts. It never sends packets to a builder.

## Reuse

Change [briefs.mjs](briefs.mjs) to supply trusted source directories and one or more
slice briefs. Each brief gives a unique numeric ID, title, target path, objective,
integration boundary and a starting Gortex search (root alias and symbol name).
Starting matches are leads. Scouts choose which files and line ranges the builder sees.
The active graph is in [scouts.workflow.ts](scouts.workflow.ts). A small project entry
in `.pi/workflows/` exposes its name. Keep the helper files and briefs fixed during a run.

The current briefs use the pager crate, the server and viewer in the sibling
`pi-workflows` checkout, and examples in `../aa-cli/workflows`. Gortex must be
on PATH. Each initial source tree is indexed once with a temporary private daemon.
Follow-up helper calls create their own temporary index. Batch related symbol names.

```sh
node workflows/lookup.mjs plans search planOf validatePlan
node workflows/lookup.mjs plans explore "planOf"
node workflows/lookup.mjs plans lines feature-plan-selectable.workflow.ts 270 303
```

Packets live under `~/.pi/agent/workflows/scout-packets/<run-id>/`.
Overlapping excerpts are merged. A changed selected file fails the packet action
instead of asking the scout to repair it. An unrelated edit does not invalidate every slice.
An empty gap and a status of `assembled` mean the excerpts were retrieved successfully.
Check the actual caller and data shapes before generation. A gap or packet above
46,687 bytes is flagged for inspection. Confirm substantially larger packets with Sab
before any future Fable dispatch.

## Verify without model calls

```sh
node --test workflows/*.test.mjs
SCOUT_GORTEX_TEST=1 node --test workflows/*.test.mjs
```

Both use the sibling PI Workflows loader. The second also tests real local Gortex
queries and needs permission to open temporary Unix sockets.

[Archived v1](archive/scouts-v1/) contains the original fixed-source workflow,
its AEL baseline and tests. The old test has an extra `.archived` suffix to prevent
automatic discovery. Its original paths assume installation under `.pi/workflows/`.

## Individual stages

Open Grok ACPX in the project root. Each command starts a separate PIW run, visible
in F4. Independent runs share the server's concurrency limit.

- `/flow scout-slice {"id":1}` selects one of the ten briefs in `briefs.mjs` and
  `workbench.mjs`. Inspect the packet receipt and fill any real gaps before generation.
- `/flow build-slice {"smoke":"rust"}` or `{"smoke":"ts"}` exercises Fable 5.2
  with a tiny fixed prompt. For a reviewed packet, use
  `/flow build-slice {"run":"<packet directory name>","digest":"<sha256>"}`.
  This checks the packet digest and size, then requests one code-only submission.
  The source is in the build step's `code` output. The builder has an empty
  project-tool allowlist. Claude may discover the workflow tool before submission.
- Stage reviewed source at the target paths from the briefs in an integration
  checkout. Run `/flow workflows/integrate-slices.workflow.ts {"area":"decisions"}`
  for 5–6, `comparison` for 7, or `workbench` for 1–4 and 8–10. Sonnet can
  read, edit and write files in this stage. The coordinator handles module
  registration, tests, builds and commits. These stages do not install binaries.
- `/flow plan-review {"demo":true}` opens a decision on a sample proposal.
  Choose Revise, enter notes, then compare the two versions before approving
  or cancelling. The demo is deterministic. Use `{"brief":"..."}` for a Sonnet
  planner that revises the plan from your feedback. Approval returns the plan
  as data for subsequent execution.
