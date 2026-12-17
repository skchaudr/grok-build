# Can the existing workflows be joined as blocks?

Not yet. Read this before you investigate `includeWorkflow` again. Paths in code font are in `~/repos/pi-workflows` unless noted.

## Confirmed against the source and the resolver

- PIW rejects `scouts`, `plan-review` and `build-slice` as blocks: "Included workflow X must declare at least one exit" (`src/workflows/composition.ts`, about line 170).
- No file in grok-build `.pi/workflows` or `workflows` declares `exits`.
- `w-*.workflow.ts` here add exits without editing the originals. `pw-*.workflow.ts` include those, and PIW accepts each one. `p-*.workflow.ts` include the originals and are rejected.
- `includeWorkflow` takes only `input` and `settings` (`src/workflows/definition.ts`, about line 90). A parent cannot override a block's agent, model, tools or timeout directly.

| Block | Exits to add | Input |
|---|---|---|
| scouts | `done` from `summary` | none; slices are fixed in `workflows/briefs.mjs` |
| plan-review | `approved`, `cancelled` | `{brief}` or `{demo:true}` |
| build-slice | `built` from `build` | `{run,digest}` or `{smoke}` |

## Read from the code, not tested

- The order is plan-review, scouts, build-slice, integrate-slices.
- An approved plan has no packet run or digest, so it cannot feed build-slice directly.
- `integrate-slices` is fixed to three areas of the last job and is not in the library.
- Exit names appear in the parent's `definitionSnapshot.composition.mounts[].exits`. Input needs are not in the snapshot; `@workflow-input` comments hold them.
- A wrapper whose child sets no `source` leaves the mounted source list empty, which can weaken the change check on resume.

## Not tested

The full chain, the other workflows as blocks, run-time data fit, and resume with wrappers.
