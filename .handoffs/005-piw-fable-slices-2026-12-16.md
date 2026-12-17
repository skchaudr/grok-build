---
title: "Handoff 005 — Ten Fable slices for Grok ACPX"
date: 2026-12-16
---

# Handoff 005 — Ten Fable slices for Grok ACPX

**Keep the builder's job small. Make the handoffs repeatable.** On December 15 Pacific time, the Air ran Sonnet scouts, Fable 5.2 builders and Sonnet integrators through Pi Workflows and ACPX. The Mini built the product. Claude then operated the installed UI through Rex. The stages were separate PIW runs coordinated by the lead.

## What survived integration

All **10/10** new files landed at the paths chosen before scouting. At the shipped revision `8005f527`, **5,108 of 5,167 generated lines (98.9%)** survived in order. **4/10 files matched Fable's submission byte for byte** — the library (1), proposal inspector (5), reply editor (6) and navigation (10). On December 16, 2026, all ten files were still identical to their shipped versions and in use at `7ad3cd36`. The workbench, decision modal and plan-review workflow call them. See the [per-slice evidence](#evidence).

**Three additional integration files alone totaled 3,138 lines**, including tests. Paths below are relative to `crates/codegen/xai-grok-pager/src/` at `8005f527`.

| Integration work | File | Lines |
| --- | --- | ---: |
| Workbench controller | [views/workflow_workbench.rs](../crates/codegen/xai-grok-pager/src/views/workflow_workbench.rs) | 1,712 |
| Decision handling | [views/acpx_modal/decision.rs](../crates/codegen/xai-grok-pager/src/views/acpx_modal/decision.rs) | 912 |
| Launch adapter | [piw/workbench_launch.rs](../crates/codegen/xai-grok-pager/src/piw/workbench_launch.rs) | 514 |

**What to carry forward.** One new file per builder worked well here. We never compared who should choose the target or when. A scout can start with an optional hint and recommend a path before builder dispatch. Budget separately for wiring and check the operator's full task. Slice 9 kept 318 of 325 lines, yet “New workflow” collected just a name and intent before handing a prompt to the composer. The [brief](../workflows/workbench.mjs) also called for inputs, model and tool policy, outputs and review gates. Those fields existed in the draft type but were missing from the form.

## What to add to parallel-slices

Suggested wording for `skills/parallel-slices/SKILL.md` in `pi-workflows`

> When the feature crosses existing application boundaries, name the caller, the data it actually has, the output file and who connects it before dispatch. Give the builder freedom inside that boundary. For a new interface, state which side gets to define it.
>
> For a PIW Claude builder, use an empty project-tool allowlist and one source field, `output.code`. Smoke-test the transport, then pilot one real slice and exclude it from subsequent sends. Check the recorded activity. Count workflow discovery and submission separately from project tools. Keep the standalone runner's zero-tool requirement intact.
>
> Scouts select source. Assemble verbatim excerpts programmatically. Keep the scout's reasoning and gaps with the receipt. Resolve missing facts before sending. Give testing, registration and wiring to named integration owners. Start each area as soon as its inputs are ready. One coordinator owns shared files and release checks.

Use the PIW instructions alongside the standalone dispatch section. The existing review brief assumes a Python tasks file and provider billing flags. For this route, check the actual workflow definition, harness, reviewed packet bytes and digest, and pilot activity. The existing 731-line example remains useful for Neon. The longest complete Fable return here was 1,227 lines, 37,616 UTF-8 bytes. Neither observation establishes a universal limit.

## Run measurements

| Date (PST) | Repo · runner | Model | Requests | In per slice | Returned per slice | Estimate | Cost | Outcome |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-15 | grok-build · PIW build-slice via Claude ACPX | claude-fable-5-2 | 2 smokes separately, 1 pilot + 9 more | 3,528–24,332 packet bytes | 4,910–37,616 bytes, 155–1,227 lines | subscription | Claude Max share unmeasured | 10/10 integrated, 0 project tool calls. First scout to pilot 9m33s, pilot to last return 14m27s, last return to live verdict 28m23s. Earlier preparation unmeasured. |

## How the run worked

The [November Grok run](004-acpx-progressive-disclosure-2026-11-26.md) used standalone ACPX. This time PIW recorded the scout, builder, integration and live review stages. Each of ten builder runs recorded one tool discovery and one workflow submission. Three Sonnet integration runs split the work by application area. The first two started while other slices were still being generated. Peak simultaneous active builder steps was three.

The best example was slice 6. The scout found that the pager dropped the question prompt and length limits. The builder received the server's text requirements and wrote a local editor. The integrator carried the metadata through the pager, routed keyboard and paste events, and sent the answer. All 471 editor lines survived unchanged. This is a useful scout even though its packet reported a gap.

Claude exercised a real PIW gate with deterministic proposals. It pasted multiline Unicode feedback, reviewed and sent it, saw added, removed, moved and edited slices, then approved the revised plan. The stored decision and returned plan confirm the result. Live review also caught a hard-to-find shortcut and overlapping hints, addressed in `8005f527`. The demo ended at the approved plan. A live planner rewriting a plan, execution of the approved plan, and simultaneous agreement across Grok, piw and chat remain separate checks.

## What slowed us down

1. **The lead edited nine packets.** Eight scouts reported gaps. Some needed a missing source root, such as the text editor crate or project workflows. Others described types that had yet to be designed. Supply the first kind of evidence, assign the second kind of decision, and let the scout correct invalid selections in its own step. Slice 9 corrected a bad relative path this way. All ten scouts used Gortex. This run gives no comparison against grep alone.
2. **The handoff depended on temporary scripts.** Keep one small record per slice with the source revision, original and reviewed packet digests, target, builder run ID, returned file hash and integration area. Let a resumed coordinator stage accepted output and dispatch only missing work. Freeze workflow definitions while queued. Two scout runs failed on changed definitions and had to be relaunched.
3. **Integration was another substantial implementation.** Give each area a behavioral check. Keep the final live check independent and start it at a fresh welcome screen so finding the workflow is part of the test.

**Next experiment.** Reuse the original source revision and try just slices 3, 6 and 10. Can the scout supply the editor API, identify the dropped prompt and limits, and leave the new navigation types to the builder? Compare the packets to this run before spending another Fable call. Track how many need a lead edit, why, and how long the edits take. An honest gap that assigns a known integration task is useful.

## Evidence

Air PIW run ID suffixes below are from December 16 UTC. Look up the full IDs in `~/.pi/agent/workflows/state.sqlite`. For the builder, join `node_attempts.output_hash` to `blobs.blob_hash` and read the `build` node's `code`. Count distinct tool call IDs in `step_activities`. The submitted packet's SHA-256 identifies its file under `~/.pi/agent/workflows/scout-packets/<run>/`.

| Slice | Builder | Target | Packet bytes | Source lines | Exact matching lines |
| --- | --- | --- | ---: | ---: | ---: |
| 1 | a53c879d | workflow_library.rs | 3,625 | 290 | 290 |
| 2 | 8d7b31d8 | workflow_preview.rs | 10,736 | 1,227 | 1,220 |
| 3 | 6d961c2f | workflow_config.rs | 18,812 | 976 | 963 |
| 4 | 5ade590e | workflow_live.rs | 22,955 | 669 | 650 |
| 5 · pilot | 8a7271d4 | decision_view.rs | 24,332 | 507 | 507 |
| 6 | 5c5b653e | decision_editor.rs | 13,743 | 471 | 471 |
| 7 | f799ff74 | plan-comparison.ts | 4,929 | 249 | 244 |
| 8 | ecdd4b3c | workflow_agent.rs | 6,594 | 298 | 290 |
| 9 | 299c0cd8 | workflow_design.rs | 9,127 | 325 | 318 |
| 10 | aeb08652 | workflow_navigation.rs | 3,528 | 155 | 155 |
| Total | 10 | 9 Rust, 1 TypeScript | 118,381 | 5,167 | 5,108 |

The [original briefs for 5–7](../workflows/briefs.mjs) and [other seven briefs](../workflows/workbench.mjs) specify the targets. Rust paths start at `crates/codegen/xai-grok-pager/src/views/` and the TypeScript path starts at `.pi/workflows/`. Compare each submission's UTF-8 bytes directly to `git show 8005f527:<path>` for file equality. For line reuse, sum matching block sizes from Python `difflib.SequenceMatcher(None, submitted.splitlines(), shipped.splitlines(), autojunk=False)`. Count comments and blank lines, then divide by all submitted lines. The percentage measures reuse of generated text. New wiring, tests and correctness are separate evidence.

- Scouts for 5–7 started in `20261216T021528502Z-scouts-8ec795e6`. The seven other packets used separate [scout-slice](../.pi/workflows/scout-slice.workflow.ts) runs. The two smoke runs ended in `4802bc47` and `acf9f23a`.
- [Integration](../workflows/integrate-slices.workflow.ts) ran as `1d69b257` for comparison, `8d2c3781` for decisions and `bb7cec45` for the workbench. The lead handled shared registration, staging, verification and release. The integrated build at `b09691a9` passed 23 workflow tests including real Gortex and 347 targeted pager tests.
- The [plan-review demo](../.pi/workflows/plan-review.workflow.ts) ended in `e80ed338`. Claude's live review ended in `f159c861`. The earlier test gate `3f41ad90` was cancelled during cleanup. The review helper and packet amendments ran outside the checked-in definitions.
