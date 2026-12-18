# `run-slices` Per-Agent Audit — 2026-12-17

Audit of the four `run-slices` workflow runs executed on `sab-air.local` on 2026-12-17, compiled from `~/.pi/agent/workflows/state.sqlite` (`runs`, `node_attempts`, `step_activities`), `~/.pi/agent/workflows/scout-packets/`, and landed commit `f3515603`.

## 1. Run Summary

| Run ID | Area | Final Status | Why It Ended There |
|---|---|---|---|
| `20261217T131614674Z-run-slices-9a5573b0` | `decisions` (slices 5–6) | `failed` | `integrate` completed; failed at removed `approve_install` gate (`request()` missing `subject`). |
| `20261217T131911346Z-run-slices-a9e611d0` | `comparison` (slice 7) | `completed` | TS-only slice; `check_rust` skipped `approve_install` and routed to `finish`. |
| `20261217T132031739Z-run-slices-8f1e3aa2` | `workbench` (try 1) | `failed` | Aborted at slice 5 (`scout/packet`) because `decisions` edited `acpx_modal.rs` mid-scout. |
| `20261217T134718269Z-run-slices-eee4aeb5` | `workbench` (try 2) | `cancelled` | `integrate` completed; cancelled 11s into `install_sync` to prevent `cargo build --release` on `sab-air`. |

## 2. Per-Agent Execution Table

> Note: `step_activities` (`kind = 'tool'`) logs ~3 rows per tool invocation (call start, progress, result), so `tool_events` is ~3× the actual tool-call count.

| Run | Node | Attempt | Status | Duration (s) | `tool_events` |
|---|---|---:|---|---:|---:|
| `decisions` (`9a5573b0`) | `scout/scout` | 1 | `completed` | 52.2 | 91 |
| `decisions` (`9a5573b0`) | `build/build` | 1 | `completed` | 140.7 | 6 |
| `decisions` (`9a5573b0`) | `scout/scout` | 2 | `completed` | 62.0 | 48 |
| `decisions` (`9a5573b0`) | `build/build` | 2 | `completed` | 123.9 | 6 |
| `decisions` (`9a5573b0`) | `integrate/integrate` | 1 | `completed` | 671.1 | 74 |
| `comparison` (`a9e611d0`) | `scout/scout` | 1 | `completed` | 17.3 | 32 |
| `comparison` (`a9e611d0`) | `build/build` | 1 | `completed` | 73.9 | 6 |
| `comparison` (`a9e611d0`) | `integrate/integrate` | 1 | `completed` | 30.1 | 17 |
| `workbench` try 1 (`8f1e3aa2`) | `scout/scout` | 1 | `completed` | 70.0 | 44 |
| `workbench` try 1 (`8f1e3aa2`) | `build/build` | 1 | `completed` | 44.2 | 6 |
| `workbench` try 1 (`8f1e3aa2`) | `scout/scout` | 2 | `completed` | 81.3 | 59 |
| `workbench` try 1 (`8f1e3aa2`) | `build/build` | 2 | `completed` | 417.8 | 6 |
| `workbench` try 1 (`8f1e3aa2`) | `scout/scout` | 3 | `completed` | 57.7 | 58 |
| `workbench` try 1 (`8f1e3aa2`) | `build/build` | 3 | `completed` | 218.9 | 6 |
| `workbench` try 1 (`8f1e3aa2`) | `scout/scout` | 4 | `completed` | 28.8 | 71 |
| `workbench` try 1 (`8f1e3aa2`) | `build/build` | 4 | `completed` | 144.1 | 5 |
| `workbench` try 1 (`8f1e3aa2`) | `scout/scout` | 5 | `completed` | 48.7 | 37 |
| `workbench` try 2 (`eee4aeb5`) | `scout/scout` | 1 | `completed` | 23.4 | 39 |
| `workbench` try 2 (`eee4aeb5`) | `build/build` | 1 | `completed` | 47.5 | 6 |
| `workbench` try 2 (`eee4aeb5`) | `scout/scout` | 2 | `completed` | 38.2 | 84 |
| `workbench` try 2 (`eee4aeb5`) | `build/build` | 2 | `completed` | 326.6 | 6 |
| `workbench` try 2 (`eee4aeb5`) | `scout/scout` | 3 | `completed` | 72.7 | 42 |
| `workbench` try 2 (`eee4aeb5`) | `build/build` | 3 | `completed` | 205.0 | 6 |
| `workbench` try 2 (`eee4aeb5`) | `scout/scout` | 4 | `completed` | 26.4 | 56 |
| `workbench` try 2 (`eee4aeb5`) | `build/build` | 4 | `completed` | 162.9 | 6 |
| `workbench` try 2 (`eee4aeb5`) | `scout/scout` | 5 | `completed` | 45.0 | 55 |
| `workbench` try 2 (`eee4aeb5`) | `build/build` | 5 | `completed` | 50.7 | 6 |
| `workbench` try 2 (`eee4aeb5`) | `scout/scout` | 6 | `completed` | 20.1 | 50 |
| `workbench` try 2 (`eee4aeb5`) | `build/build` | 6 | `completed` | 59.4 | 5 |
| `workbench` try 2 (`eee4aeb5`) | `scout/scout` | 7 | `completed` | 41.4 | 44 |
| `workbench` try 2 (`eee4aeb5`) | `build/build` | 7 | `completed` | 26.5 | 6 |
| `workbench` try 2 (`eee4aeb5`) | `integrate/integrate` | 1 | `completed` | 442.2 | 74 |

## 3. Packet Sizes on Disk (`scout-packets`)

All 14 assembled packets were well below the original 46,687-byte cap (total: 188,480 bytes across 14 packets):

- **`decisions` (`9a5573b0`):** 16,765 B; 23,800 B
- **`comparison` (`a9e611d0`):** 4,059 B
- **`workbench` try 1 (`8f1e3aa2`):** 9,037 B; 10,034 B; 15,689 B; 17,064 B
- **`workbench` try 2 (`eee4aeb5`):** 7,266 B; 8,989 B; 9,866 B; 15,387 B; 16,075 B; 16,463 B; 17,986 B

## 4. Key Takeaways for Future Runs

1. **Do not split shared-checkout areas into concurrent runs:** Running `decisions` and `workbench` concurrently caused `workbench` try 1 to abort after 4 Fable builds when `decisions` edited `acpx_modal.rs` mid-scout. Use `area: "all"` in `.pi/workflows/run-slices.workflow.ts` so all 10 slices run sequentially in one run.
2. **Scout tool bloat (`scout/scout`):** Output packets were small (4–23.8 KB), but Sonnet scouts emitted 32–91 `tool_events` (~10–30 tool calls) per slice because `scouts.workflow.ts` grants `Read`, `Grep`, and `Glob` alongside `lookup.mjs` (Gortex). Tightening `scouts.workflow.ts` to rely primarily on Gortex/`lookup.mjs` would cut scout tool calls significantly.
3. **Host awareness for `install_sync`:** `run-slices.workflow.ts` now guards `install_sync` against running `cargo build` on `sab-air`. When building from `sab-air`, sync to `ssh mini` (on `Mini-SSD`) and run `scripts/install-fork.sh` there.
4. **Landing & Verification (`f3515603`):** Targeted `xai-grok-pager` tests (`acpx_modal`, `decision_`, `workflow_workbench`, `open_workbench`), release build + dual-machine install (`grok-fork`, `grok-traces`, `grok-acpx-acp`, `grok-pi-acp`), and 13/13 workflow JS tests (`plan-review`, `run-slices`, `slice-stages`) all passed.
