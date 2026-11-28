# ACPX findings index

This index maps the finding IDs used in the Nov 27–28, 2026 ACPX discussion to the issues they described. IDs F1–F4 were reused in early reviews. Use the topic alongside those IDs. This is a record of observations and dispositions, not a repair queue.

## Severity and triage order

Severity measures operator impact if the behavior occurs. Verification and resolution are separate. No confirmed critical issue is established here. A reproducible case where entering an answer cancels the run would be critical; the historical record confirms the cancel request but does not link it to the typed command.

| Priority | Open, partial, or unverified issue | Severity and reason |
| --- | --- | --- |
| 1 | F1: Gate appears complete before PIW confirms progress. | High. An operator may lose the only usable way to continue a waiting run or mistake a sent answer for an accepted decision. Verify on a parked run. |
| 2 | F10: A mirrored picker row could open the native run for the same ID. | High if triggered. It could expose native answer controls for the wrong run. Code-supported; no real collision observed. |
| 3 | F12: Pager reports `/open` unsupported while replay activity appears. | Medium. Observed once; the contradictory feedback makes it unclear whether replay worked. |
| 4 | F8: Prompt/reply navigation and copy in Agent Turns replay are unverified. | Medium if broken. The operator may be unable to inspect or copy saved evidence. This is a verification gap, not a confirmed defect. |
| 5 | F11: A finished replay leaves a review block marked “Thinking.” | Medium. An observed stale status can prompt unnecessary waiting. The path label improved; the underlying block was not verified. |
| 6 | F15: Preview flattens a failed attempt and a later cancellation into one label. | Medium. It hides part of the recovery story. The mismatch is observed; the input that led to cancellation is unverified. |
| 7 | F16: `/open` by workflow name fails in ACPX chat. | Medium. The typed route fails; the modal is a verified way to open the run. |
| 8 | F2: Direct run-ID display in the modal is unverified. | Low. Flows already copies `/open <run_id>`, and the stage tree still copies stage output. Treat F2 as partial. |
| 9 | F9: Socket-presence test fails after its listener closes. | Low on current evidence. It affects test confidence; no user-facing socket failure was established. |

Resolved IDs by original impact: **High:** F3 (wrong answer authority on mirrored replay). **Medium:** F1's mirror-discovery issue, F4 (detail linewise copy unavailable), F6 (missing command pickers), F13 (copy changed diagnostic bytes), F14 (false cancellation label). **Low:** F5 (successful copy styled as a warning), F7 (misleading tab name). F1 remains partial overall because the gate-status issue is open. The early packet-review IDs below describe draft issues and are excluded from product triage.

## Product findings

| ID | Finding | Disposition |
| --- | --- | --- |
| F1 | ACPX chat could only discover native saved runs. | `c8662887` added PIW mirror discovery and read-only chat replay. Workflow-name lookup is still missing (F16). |
| F1 | A locally sent answer could make a waiting gate look completed in the modal before PIW reported progress. | Cross-surface answer authority remains separate work. The historical `/answer` to `run.cancel` link is unverified. |
| F2 | The run ID needed to be visible and copyable without replacing the stage-output copy key. | `1f7fe9b1` made Flows copy `/open <run_id>` and left stage-output copy intact. Direct display remains unverified. |
| F3 | Reusing native gate restoration for mirrored PIW chat replay could offer the wrong answer action. | `c8662887` kept mirrored replay read-only and preserved native gate restoration. |
| F4 | The run detail could scroll but had no keyboard focus for linewise copy. | `92f80438` added focus and range copy. `3c41c6db` added initial focus on detail zoom and direct access to recorded failure diagnostics in the step inspector. Live `beta8-merge` inspector copies matched the saved bytes. |
| F5 | Confirmed clipboard delivery looked like a warning. | `c8662887` separated confirmed copy from fallback warnings. Exact clipboard delivery was later verified in the preview and inspector. |
| F6 | Bare `/open` and `/flow` only showed help. | Picker changes landed in `2d1887f9`. |
| F7 | “Sessions” made one-shot worker replays look like resumable conversations. | `4771d12a` renamed the tab to “Agent Turns”; `c8662887` clarified Enter in help. |
| F8 | Prompt/reply navigation and copying inside Agent Turns replay needed a live check. | Separate replay-navigation work. Opening the saved stream was observed; prompt/reply navigation and selection were not verified in this pass. |
| F9 | The chat socket test `a_live_socket_never_needs_a_start` fails after its test listener closes. | Reproduced. `piw_server.rs` asserts refused or missing and does not print the observed socket state. Cause unverified. |
| F10 | A duplicate ID across native and mirror stores can appear twice in the picker; opening either row resolves native first. | Code inference from `agent.rs`. No saved-data collision was observed. Align picker deduplication with lookup precedence if addressed. |
| F11 | An interrupted replay left a review attempt marked “Thinking” after the run ended. | Observed in the pager replay. `project.rs` now gives unfinished attempts “No recorded outcome” in chat's executed path (`8370b98e`); closure of the underlying tool block was not verified. |
| F12 | The pager showed an unsupported `/open` fallback despite replay step activity. | Observed once. `app/agent_view/queue.rs` emits the fallback; its trigger in that replay is unverified. |
| F13 | The returned preview code trimmed trailing whitespace before copying a diagnostic. | `c6f0e26a` preserved it and added exact-copy regression coverage. |
| F14 | The returned preview could mistake any cancellation-related detail for a cancelled run. | `c6f0e26a` removed the substring heuristic. The `beta8-merge` case in F15 showed why last-attempt outcome alone cannot determine run status either. |
| F15 | The `beta8-merge` preview says “Failed.” PIW recorded a failed `cargo_check`, another checkpoint, and a later accepted `run.cancel`. | Keep the recorded run state and failed attempt distinct without implying an intentional cancellation. The cancel receipt identifies a Grok client; it does not establish what input triggered the request. |
| F16 | `/open beta8-merge` returns “Run not found” in ACPX chat even though the modal can open the run. | Observed by name. `resolve_run_dir` in `agent.rs` matches an exact directory name. Add an unambiguous workflow-name lookup if addressed. Exact mirror-ID replay was not checked in this pass. |

## Early packet review IDs

These IDs also occurred in draft packet reviews. They do not identify additional live defects.

| ID | Draft issue |
| --- | --- |
| F1 | Missing source excerpts for detail rendering; in another draft, missing ledger test fixtures. |
| F2 | Apparent edit overlap between ledger and detail, later narrowed to context overlap; in another draft, a preview assignment that needed to wait for the opening design decision. |
| F3 | A copy action emitted `/open <id>` before chat discovery supported that run; in another draft, the gate packet lacked answer and reconnection paths. |
| F4 | The timeline packet omitted stage-renderer context that would be needed if the edit changed fold indicators. |

Related records: `.handoffs/004-acpx-progressive-disclosure-2026-11-26.md`, `friction-log/11.27.friction.log.md`, and `task-scripts/acpx-disclosure-review/`.
