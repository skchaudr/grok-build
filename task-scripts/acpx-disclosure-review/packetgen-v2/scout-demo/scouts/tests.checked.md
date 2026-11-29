=== SCOUT REPORT ===
F1 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:57 | pub struct RowExtra {
    Defines the per-run cached facts struct passed from the modal into LedgerState.
F2 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:310 | pub fn set_extras(&mut self, extras: HashMap<String, RowExtra>) {
    Defines the setter on LedgerState that takes the map of per-run RowExtra facts.
F3 | crates/codegen/xai-grok-pager/src/views/acpx_modal.rs:1007 | fn row_extra(summary: &RunSummary) -> RowExtra {
    Constructs RowExtra from the run bundle folder in modal production code.
F4 | crates/codegen/xai-grok-pager/src/views/acpx_modal.rs:1021 | RowExtra {
    Builds RowExtra with an explicit literal listing all seven fields without rest syntax.
F5 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:1581 | LedgerTab::Sessions => self.render_sessions(buf, list_area, theme, now_ms),
    Dispatches rendering of the Agent Turns list when LedgerTab::Sessions is active.
F6 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2734 | self.render_session_row(buf, row_rect, sess, is_selected, theme, now_ms);
    Delegates the rendering of each individual agent turn row inside render_sessions.
F7 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2751 | fn render_session_row(
    Renders one Agent Turns row with its glyph, title, agent, cwd, messages, tokens, cost, and age.
F8 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:3130 | fn make_run(id: &str, title: &str, status: RunStatus, updated_ms: i64) -> RunSummary {
    Test helper constructing a synthetic RunSummary for ledger state tests.
F9 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:3151 | fn make_session(id: &str, title: &str, closed: bool, last_used_ms: i64) -> SessionSummary {
    Test helper constructing a synthetic SessionSummary turn record.
F10 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:3169 | fn row_text(buf: &Buffer, y: u16) -> String {
    Test helper aggregating the symbol of every cell along row y of a buffer.
F11 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:3665 | assert!(r0.contains("Agent Turns 0"));
    Asserts the tab header row rendered on the Flows tab shows the count of agent turns.
F12 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:3862 | fn make_named_run(
    Test helper constructing a RunSummary with custom flow_name, started_ms, and updated_ms.
F13 | crates/codegen/xai-grok-pager/src/views/acpx_modal/detail.rs:3162 | assert_eq!(buf[(0, 1)].bg, theme.bg_highlight);
    Asserts the background color of a specific rendered buffer cell in a modal test.
F14 | crates/codegen/xai-grok-pager/src/views/traces_follow.rs:1584 | assert_eq!(buf[(x + 8, y)].fg, theme.gray, "a call's target is muted");
    Asserts the foreground color of an individual rendered buffer cell in a trace view test.
F15 | crates/codegen/xai-grok-pager/src/acpx/bundle.rs:1217 | if let Some(bindings) = source.get("sessionBindings").and_then(Value::as_object) {
    Parses the sessionBindings object from live.json or run.json to map bundle IDs to agent names.
F16 | crates/codegen/xai-grok-pager/src/acpx/bundle.rs:1407 | "sessions": [
    Defines the session bindings array in SAMPLE_MANIFEST for bundle unit tests.
F17 | crates/codegen/xai-grok-pager/src/acpx/bundle.rs:1452 | "sessionBindings": {
    Defines the sessionBindings mapping in SAMPLE_LIVE_WAITING for bundle unit tests.
F18 | crates/codegen/xai-grok-pager/src/acpx/bundle.rs:1559 | fn write_bundle(dir: &Path) {
    Test helper writing manifest.json and live.json with session bindings to disk.
F19 | crates/codegen/xai-grok-pager/src/views/acpx_modal.rs:2337 | fn write_fixture(status: &str) -> TestFixture {
    Test fixture creating run bundle files with manifest sessions and standalone session JSON.
F20 | crates/codegen/xai-grok-pager/src/views/acpx_modal.rs:2425 | "sessions": [
    Defines the sessions array written to manifest.json by write_fixture.
R1 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:55-65 | pub struct RowExtra | Defines the per-run cached facts struct passed into LedgerState::set_extras; any field added here must be populated across all full-literal instantiation sites.
R2 | crates/codegen/xai-grok-pager/src/views/acpx_modal.rs:1006-1035 | fn row_extra | The modal's production constructor that maps a run bundle on disk into RowExtra without using struct rest syntax.
R3 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2751-2804 | fn render_session_row | Formats and styles each rendered row on the Agent Turns tab from SessionSummary and Theme.
R4 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2807-2815 | struct SessionColumns | Declares the column visibility flags for Agent Turns rows across terminal widths.
R5 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2817-2976 | impl SessionColumns | Computes widths and constructs styled spans for each column in an Agent Turns row.
R6 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:3130-3149 | fn make_run | Constructs synthetic RunSummary instances for ledger tests.
R7 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:3151-3167 | fn make_session | Constructs synthetic SessionSummary turn records for ledger tests.
R8 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:3169-3176 | fn row_text | Extracts all cell glyphs along a given buffer row for test assertion checking.
R9 | crates/codegen/xai-grok-pager/src/acpx/bundle.rs:1559-1573 | fn write_bundle | Creates a test run bundle directory on disk containing session definitions and sessionBindings.
R10 | crates/codegen/xai-grok-pager/src/views/acpx_modal.rs:2337-2466 | fn write_fixture | Creates a complete test fixture on disk including manifest session bindings and rec-100.json.
C1 | 24 struct literals initialize RowExtra listing every field without rest syntax: 1 in crates/codegen/xai-grok-pager/src/views/acpx_modal.rs:1021 and 23 across 11 test functions in crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs | python3 -c "import re; files=['crates/codegen/xai-grok-pager/src/views/acpx_modal.rs','crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs']; lines=[(f,i,l) for f in files for i,l in enumerate(open(f).readlines())]; count=sum(1 for f,i,l in lines if re.search(r'\bRowExtra\s*\{',l) and not l.strip().startswith(('pub struct','struct','fn ')) and not any(re.search(r'\.\.\s*[a-zA-Z_]',open(f).readlines()[j]) for j in range(i, i+15))); print(count)"
N1 | Any existing test that renders Agent Turns rows (or invokes render while LedgerTab::Sessions is active) | rg -n "render_sessions|render_session_row" crates/codegen/xai-grok-pager
SUMMARY
The per-run facts struct is RowExtra, constructed in row_extra and handed to LedgerState via set_extras. [F1, F2, F3, R1, R2]
RowExtra is instantiated without rest syntax in 24 places: row_extra in acpx_modal.rs and 23 test literals in ledger.rs. [F4, C1]
Adding a field to RowExtra touches these 5 tests: probe_title_state_age_render_at_live_width, stalled_running_run_is_placed_under_finished_with_stalled_at, render_at_120x14_shows_tabs_needs_you_question_rail_and_count, answered_gate_row_count_includes_the_answered_gate_and_matches_the_rail, and render_at_50x8_keeps_title_and_does_not_panic. [C1]
The other 6 tests touched are: answered_gate_counts_only_unanswered_and_moves_answered_to_finished, stalled_running_and_answered_waiting_same_flow_name_stay_individual, executed_count_and_path_with_retry_unknown_empty_and_unrun_rail, narrow_width_wraps_full_path_only_for_selected_run, unanswered_waiting_run_remains_in_needs_you_and_reverts_when_answer_removed, and set_extras_before_set_runs_matches_reverse_and_latest_started_wins (along with selected_unanswered_waiting_run_wraps_200_char_question_and_unselected_stays_one_row). [C1]
Zero existing tests render Agent Turns rows; render_sessions and render_session_row are never called in any test. [F5, F6, F7, R3, N1]
The only test asserting the string "Agent Turns" is render_at_120x14_shows_tabs_needs_you_question_rail_and_count, checking tab header text from Flows. [F11]
Existing tests read rendered cell text using helper row_text, calling buf[(x, y)].symbol(), as in let r0 = row_text(&buf, 0);. [F10, R8]
Rendered cell styles are asserted via direct buffer indexing like buf[(0, 1)].bg or buf[(x + 8, y)].fg. [F13, F14]
Turn records are generated in tests using helper make_session, returning a SessionSummary. [F9, R7]
Run summaries are generated in tests using helpers make_run and make_named_run, returning a RunSummary. [F8, F12, R6]
write_bundle in bundle.rs writes manifest.json with sessions array and live.json with sessionBindings object to disk. [F15, F16, F17, F18, R9]
write_fixture in acpx_modal.rs writes manifest.json with sessions array and sessions/rec-100.json with session fields to disk. [F19, F20, R10]
Changing Agent Turns row coloring touches no existing row render tests, as SessionColumns and render_session_row lack render tests. [R3, R4, R5, N1]
