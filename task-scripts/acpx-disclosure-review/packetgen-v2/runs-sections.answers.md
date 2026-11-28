Coordinator answers (these override the task text above where they differ):
- Order label. The tab row keeps the existing order label where width allows; in the new order it reads `[sections]`.
- Agent Turns keeps its count: ` Agent Turns {sess_count} `. The first row of mock.txt left it out by mistake.
- Counts. Leave `build_summary_spans` as it is. `render_tab_row` leaves the summary out only in `FlowOrder::Sections`; in the other orders the tab row is as today except that the first label reads ` Runs ` with no count. In `render_at_120x14_shows_tabs_needs_you_question_rail_and_count`, select the grouped order at the start, change only the `Flows 3` assertion to `Runs`, and keep the `1 needs you · 1 running` assertion.
- The `started` line. Add `fn fmt_started(ms: i64) -> String` to `ledger.rs`:
  `chrono::DateTime::from_timestamp_millis(ms).map(|utc| utc.with_timezone(&chrono::Local).format("%b %d %H:%M").to_string()).unwrap_or_default()`.
  The duration is `run.finished_ms.unwrap_or(run.updated_ms).saturating_sub(run.started_ms)` through `crate::acpx::bundle::fmt_duration` (it takes `u64` milliseconds). A test never writes a date or a duration as a literal: it builds the expected `started` row from `fmt_started` and `fmt_duration` with the fixture's values.
- The first new test asserts, with `assert_eq!` on `row_text`, every row of the first two sections it renders, header rows included, at 66 columns.
- Existing tests. The coordinator selects the grouped order in every existing test, in `ledger.rs` and in `views/acpx_modal.rs`, that fails only because the default order changed. The list above is not complete; do not edit those tests.
