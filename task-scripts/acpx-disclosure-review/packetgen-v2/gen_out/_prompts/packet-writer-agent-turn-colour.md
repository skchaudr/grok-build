Use only the supplied packet. Do not use tools, read or write files,
run commands, or dispatch other agents. Return exactly one file block with the
specified path and fence language. Treat the attached excerpts as evidence;
lines outside the excerpts are not available to you. Do not invent function
names, line numbers or files that the repository map and excerpts do not show.

=== REPOSITORY CONTEXT (23 excerpts) ===

### `task-scripts/acpx-disclosure-review/packetgen-v2/_bundle/agent-turns/objective.md` (repository grok-build, complete file)
````
# Objective: Agent Turns rows are coloured by workflow

You are writing the task packet (not the implementation) for the change below. Facts as of 7249d314 on main; the source is unchanged since 04f8c309.

## What the operator said (2026-11-28, verbatim, about the /acpx opening screen)

> So Flows should be renamed Runs, but then organize it by a scrollable list where it is ONE workflow per section, each section is up to 8 lines, it provides all the metadata for that workflow run, and hitting enter gives more details
>
> The key point is providing nested infomation, indented, you know
>
> The previews should replace the executed path with a much longer table that is neatly organized rather than a scattered dense path
>
> then for agent turns, I think its fine as is but color code each workflow to give some visual distinction

Your packet covers only the fourth paragraph. The rename, the sectioned list and the preview table are separate packets. Do not include them.

## What the code and the data show

- The Agent Turns tab lists one row per saved agent session record (`SessionSummary`, from `~/.acpx/sessions/<record id>.json`). `LedgerState::render_session_row` in views/acpx_modal/ledger.rs draws a row through `SessionColumns::build_spans`.
- A `SessionSummary` holds no workflow name and no run id. Nothing in the ledger connects a turn to a run today.
- The connection exists on disk. A run's `projections/live.json` (and `projections/run.json`) has an object `sessionBindings`; each binding has `bundleId`, `agentName`, `acpxRecordId` and `acpSessionId`. `acpxRecordId` is the same string as the record's `acpx_record_id`, which `parse_session_file` reads into `SessionSummary::record_id`. Checked on one machine on 2026-11-28: 30 bindings across 17 runs, and every one of the 30 names an existing record.
- acpx/bundle.rs reads `sessionBindings` only in `extract_agent_map`, and only `bundleId` and `agentName`. It does not read `acpxRecordId`. `SessionRef` has no record id.
- Per-run facts reach the ledger through `RowExtra`: `row_extra` in views/acpx_modal.rs loads the run with `bundle::load_run` for the newest `EXTRAS_LIMIT` (80) runs, cached by `updated_ms`, and `load_extras` hands the map to `LedgerState::set_extras`. The ledger does no I/O. A run's workflow name is `RunSummary::flow_name`.
- A turn from a one-shot worker, or from a run older than the newest 80, has no binding the ledger can see.
- A session row already uses colour for state: the glyph is `theme.accent_running` when the record is open and `theme.gray_dim` when closed, and the selected row is bold on `theme.bg_highlight`.

## Decisions made for the writer (the coordinator's picks; the operator may overrule each)

1. A turn's workflow is the `flow_name` of the run whose bindings name the turn's record id. When two runs name the same record, the run started latest wins.
2. The colour is a function of the workflow name alone, so the same workflow has the same colour on every row and on every launch. It is picked from a fixed palette of existing `Theme` colours by a hash of the name's bytes written out in the packet (no randomly seeded hasher). The palette has at least six colours and contains none of the colours the row uses for state (`accent_running`, `gray_dim`, `accent_error`, `accent_success`, `warning`).
3. The colour is applied to the row's title cell. The glyph, the other cells, the bold and the highlight background of the selected row stay as they are.
4. A turn with no known workflow is drawn exactly as today.
5. `RowExtra` gains one field, added at the end, carrying the run's record ids. Another packet written against the same base also adds to `RowExtra`; keep the edit to that struct and to the `RowExtra { .. }` literal in `row_extra` to the one added line each.

## Rules for this packet, from the earlier runs

- Every existing test that asserts text or style this change alters, or that builds a struct literal this change adds a field to without `..Default::default()`, is in your source list, whole, so the worker edits it instead of leaving it to the coordinator.
- Where the objective and the code settle a choice, state the choice. Do not write alternatives ("X or Y") in the task text. A choice they do not settle goes under QUESTIONS.
- The new tests assert the complete expected value (the exact `Color` of a named cell), not that some colour is present.
- A fixture detail the worker needs and the excerpts show (how a test writes `live.json`, how a `SessionSummary` is built) is quoted in the task text.

````

### `task-scripts/acpx-disclosure-review/packetgen-v2/_bundle/agent-turns/repo-map.md` (repository grok-build, complete file)
````
# Repository map (line numbers at HEAD 7249d314)

File sizes in lines:
    3888 xai-grok-pager/src/views/acpx_modal.rs
    4814 xai-grok-pager/src/views/acpx_modal/ledger.rs
    1935 xai-grok-pager/src/acpx/bundle.rs
     695 xai-grok-pager/src/acpx/sessions.rs
     547 xai-grok-pager-render/src/theme/tokyonight.rs
   11879 total

## xai-grok-pager/src/views/acpx_modal/ledger.rs: every item, tests included (line: text)
  18:pub enum LedgerTab {
  24:pub enum LedgerOutcome {
  37:pub struct GateAnswer {
  44:pub(super) struct InlinePreviewLine {
  53:const RAIL_MARKS_CAP: usize = 24;
  57:pub struct RowExtra {
  68:enum FlowOrder {
  74:impl FlowOrder {
  75:    fn label(self) -> &'static str {
  83:    fn next(self) -> Self {
  93:enum SessionOrder {
  98:impl SessionOrder {
  99:    fn label(self) -> &'static str {
  106:    fn next(self) -> Self {
  115:enum SectionKind {
  121:impl SectionKind {
  122:    fn label(self) -> &'static str {
  130:    fn color(self, theme: &Theme) -> Color {
  140:struct WaitingGroupKey {
  147:enum FlowSelection {
  153:enum FlowGroupKind {
  160:struct FlowGroupEntry {
  169:enum GroupRef {
  175:enum VisibleFlowItem {
  193:impl VisibleFlowItem {
  194:    fn selection(&self, runs: &[RunSummary]) -> Option<FlowSelection> {
  205:enum ContinuationStyle {
  212:enum FlowListRow {
  234:impl FlowListRow {
  235:    fn is_selectable(&self) -> bool {
  240:pub struct LedgerState {
  268:impl Default for LedgerState {
  269:    fn default() -> Self {
  274:impl LedgerState {
  275:    pub fn new() -> Self {
  304:    pub fn set_runs(&mut self, runs: Vec<RunSummary>) {
  310:    pub fn set_extras(&mut self, extras: HashMap<String, RowExtra>) {
  316:    pub fn answered_choice(&self, run_id: &str) -> Option<&str> {
  328:    fn rebuild_answered(&mut self) {
  362:    pub fn selected_run(&self) -> Option<&RunSummary> {
  377:    pub fn selected_waiting_group(&self) -> Option<(&str, usize)> {
  390:    pub fn selected_run_is_finished_group(&self) -> bool {
  407:    pub(super) fn set_inline_preview(&mut self, lines: Option<Vec<InlinePreviewLine>>) {
  411:    pub fn set_sessions(&mut self, sessions: Vec<SessionSummary>) {
  416:    pub fn tab(&self) -> LedgerTab {
  420:    pub fn any_live(&self) -> bool {
  426:    pub fn captures_text(&self) -> bool {
  430:    pub fn esc_closes(&self) -> bool {
  434:    pub fn shortcuts(&self) -> Vec<&'static str> {
  463:    fn is_stalled(&self, run: &RunSummary) -> bool {
  470:    fn is_answered(&self, run: &RunSummary) -> bool {
  474:    fn active_filter(&self) -> &str {
  481:    fn active_filter_mut(&mut self) -> &mut String {
  488:    fn is_run_active(&self, run: &RunSummary) -> bool {
  494:    fn matches_flow_filter(&self, run: &RunSummary) -> bool {
  515:    fn matches_session_filter(&self, s: &SessionSummary) -> bool {
  530:    fn run_section(&self, run: &RunSummary) -> SectionKind {
  540:    fn is_groupable_finished(run: &RunSummary) -> bool {
  548:    fn is_groupable_waiting(&self, run: &RunSummary) -> bool {
  552:    fn waiting_group_key(&self, run: &RunSummary) -> Option<WaitingGroupKey> {
  574:    fn cmp_waiting_newest_first(a: &RunSummary, b: &RunSummary) -> std::cmp::Ordering {
  581:    fn cmp_group_newest_first(a: &RunSummary, b: &RunSummary) -> std::cmp::Ordering {
  587:    fn build_flow_entries(&self) -> Vec<FlowGroupEntry> {
  697:    fn expand_entry(&self, entry: &FlowGroupEntry) -> Vec<VisibleFlowItem> {
  764:    fn visible_flow_items(&self) -> Vec<VisibleFlowItem> {
  771:    fn has_any_flow_group(&self) -> bool {
  777:    fn toggle_selected_flow_group(&mut self) -> bool {
  835:    fn build_flow_rows(&self, list_height: usize, now_ms: i64) -> Vec<FlowListRow> {
  909:    fn push_visible_flow_item(
  954:    fn append_continuations(
  971:    fn continuation_lines_for_item(
  986:    fn preview_continuation_lines(
  1024:    fn continuation_lines_for_waiting_group(
  1042:    fn continuation_lines_for(
  1087:    fn filtered_session_indices(&self) -> Vec<usize> {
  1121:    fn reconcile_flow_selection(&mut self) {
  1181:    fn reconcile_session_selection(&mut self) {
  1202:    fn move_selection(&mut self, delta: isize) -> bool {
  1258:    fn jump_start(&mut self) -> bool {
  1286:    fn jump_end(&mut self) -> bool {
  1314:    pub fn scroll(&mut self, delta: isize) -> bool {
  1318:    pub fn handle_key(&mut self, key: &KeyEvent) -> LedgerOutcome {
  1495:    fn handle_filter_key(&mut self, key: &KeyEvent) -> LedgerOutcome {
  1536:    fn selected_session(&self) -> Option<&SessionSummary> {
  1547:    pub fn render(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
  1585:    fn compute_overflow_counter(&self, list_height: usize, now_ms: i64) -> Option<String> {
  1639:    fn render_tab_row(
  1724:    fn build_summary_spans(&self, theme: &Theme) -> Vec<Span<'static>> {
  1755:    fn build_filter_spans(&self, theme: &Theme) -> Vec<Span<'static>> {
  1782:    fn render_flows(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
  2004:    fn render_section_header(
  2034:    fn rail_column_width_for(&self, run_id: &str, show_rail: bool, show_rail_count: bool) -> usize {
  2053:    fn widest_rail_column(&self, show_rail: bool, show_rail_count: bool) -> usize {
  2064:    fn flow_row_base_flex_budget(&self, run: &RunSummary, w: usize, now_ms: i64) -> usize {
  2107:    fn can_show_inline_path(&self, run: &RunSummary, w: usize, now_ms: i64) -> bool {
  2120:    fn render_flow_row(
  2460:    fn render_waiting_group_row(
  2575:    fn flow_question_lines(
  2619:    fn flow_state_text(
  2669:    fn render_sessions(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
  2739:    fn render_session_header(&self, buf: &mut Buffer, row: Rect, theme: &Theme) {
  2751:    fn render_session_row(
  2807:struct SessionColumns {
  2817:impl SessionColumns {
  2818:    const AGENT_W: usize = 12;
  2819:    const CWD_W: usize = 14;
  2820:    const MSGS_W: usize = 5;
  2821:    const TOKENS_W: usize = 7;
  2822:    const COST_W: usize = 7;
  2823:    const AGE_W: usize = 5;
  2825:    fn for_width(width: usize) -> Self {
  2846:    fn title_width(&self) -> usize {
  2870:    fn format_row(
  2911:    fn build_spans(
  2978:fn wrap_words(text: &str, max_w: usize) -> Vec<String> {
  3030:fn pad_right(s: &str, width: usize) -> String {
  3039:fn pad_left(s: &str, width: usize) -> String {
  3048:fn last_path_component(path: &str) -> &str {
  3060:fn fmt_tokens(tokens: u64) -> String {
  3073:fn join_span_groups(groups: &[&Vec<Span<'static>>], theme: &Theme) -> Vec<Span<'static>> {
  3087:fn render_empty_centered(buf: &mut Buffer, area: Rect, msg: &str, theme: &Theme) {
  3099:fn executed_count_label(executed: Option<&[(String, Outcome)]>) -> String {
  3108:fn format_executed_path(executed: Option<&[(String, Outcome)]>) -> String {
  3122:#[cfg(test)]
  3123:mod tests {
  3126:    fn key(code: KeyCode) -> KeyEvent {
  3130:    fn make_run(id: &str, title: &str, status: RunStatus, updated_ms: i64) -> RunSummary {
  3151:    fn make_session(id: &str, title: &str, closed: bool, last_used_ms: i64) -> SessionSummary {
  3169:    fn row_text(buf: &Buffer, y: u16) -> String {
  3178:    fn all_text(buf: &Buffer) -> String {
  3186:    fn probe_title_state_age_render_at_live_width() {
  3297:    fn grouped_order_and_navigation_skips_headers_and_clamps() {
  3364:    fn stalled_running_run_is_placed_under_finished_with_stalled_at() {
  3402:    fn tab_switching_keeps_per_tab_selection_and_selected_run_behavior() {
  3439:    fn filter_typing_enter_and_esc_ordering() {
  3484:    fn active_only_toggle_filters_runs_and_sessions() {
  3520:    fn order_cycling_on_flows_and_sessions() {
  3572:    fn enter_y_and_rescan_outcomes_on_both_tabs() {
  3602:    fn set_runs_preserves_selected_run_id_and_any_live() {
  3624:    fn render_at_120x14_shows_tabs_needs_you_question_rail_and_count() {
  3678:    fn answered_gate_row_count_includes_the_answered_gate_and_matches_the_rail() {
  3749:    fn render_at_50x8_keeps_title_and_does_not_panic() {
  3784:    fn render_at_0x0_and_empty_state_do_not_panic() {
  3800:    fn answered_gate_counts_only_unanswered_and_moves_answered_to_finished() {
  3862:    fn make_named_run(
  3877:    fn finished_group_folds_expands_navigates_and_keeps_pending_individual() {
  3949:    fn finished_group_tie_breaks_representative_and_order_by_run_id() {
  3981:    fn finished_group_search_matches_older_id_and_refresh_preserves_selection() {
  4014:    fn stalled_running_and_answered_waiting_same_flow_name_stay_individual() {
  4088:    fn finished_group_works_under_recent_and_name_orders() {
  4128:    fn executed_count_and_path_with_retry_unknown_empty_and_unrun_rail() {
  4208:    fn narrow_width_wraps_full_path_only_for_selected_run() {
  4267:    fn y_copies_open_command_on_flows_and_record_id_on_sessions() {
  4298:    fn unanswered_waiting_run_remains_in_needs_you_and_reverts_when_answer_removed() {
  4358:    fn set_extras_before_set_runs_matches_reverse_and_latest_started_wins() {
  4434:    fn selected_unanswered_waiting_run_wraps_200_char_question_and_unselected_stays_one_row() {
  4489:    fn waiting_groups_fold_ship_and_mixed_talk_expand_navigate_and_survive_refresh() {
  4576:    fn waiting_groups_separate_by_source_root_and_recorded_flow_path() {
  4643:    fn five_unanswered_and_two_answered_native_waits_group_as_five_with_two_under_recent_outcomes() {
  4718:    fn inline_preview_replaces_question_and_path_renders_cursor_wrapping_and_scrolls() {

## xai-grok-pager/src/views/acpx_modal.rs: every item, tests included (line: text)
  1:pub(crate) mod detail;
  2:pub(crate) mod inspector;
  3:pub(crate) mod ledger;
  4:pub(crate) mod modal_view;
  5:pub(crate) mod run;
  34:const MAX_TITLE_WIDTH: usize = 72;
  36:const PREVIEW_MIN_WIDTH: u16 = 120;
  38:const EXTRAS_LIMIT: usize = 80;
  41:pub enum Mode {
  49:pub struct ReplayRequest {
  57:pub enum AcpxOutcome {
  67:struct ModalNotice {
  72:impl ModalNotice {
  73:    fn warning(text: String) -> Self {
  78:pub struct AcpxModalState {
  108:impl AcpxModalState {
  109:    pub fn open() -> Self {
  113:    pub fn open_at(runs_base: Option<PathBuf>, sessions_base: Option<PathBuf>) -> Self {
  140:    pub fn open_run(&mut self, dir: &Path) -> bool {
  165:    pub fn mode(&self) -> Mode {
  169:    pub fn wants_poll(&self) -> bool {
  185:    pub fn poll(&mut self) -> bool {
  209:    pub fn wants_esc(&self) -> bool {
  216:    pub fn notice(&self) -> Option<&str> {
  221:    pub fn set_notice(&mut self, text: String) {
  225:    pub fn report_copy(&mut self, delivery: &crate::clipboard::CopyDelivery) {
  234:    pub fn handle_key(&mut self, key: &KeyEvent) -> AcpxOutcome {
  280:    pub fn handle_mouse(&mut self, mouse: &MouseEvent) -> AcpxOutcome {
  347:    fn rescan_runs(&mut self) -> bool {
  361:    fn load_extras(&mut self, runs: &[RunSummary]) {
  390:    fn sync_preview(&mut self) {
  405:    fn sync_ledger_preview(&mut self) {
  462:    fn rescan_sessions(&mut self) {
  471:    fn handle_ledger_key(&mut self, key: &KeyEvent) -> AcpxOutcome {
  589:    fn watch_open_mirror_run(&mut self, dir: &Path, bundle_run_id: &str) {
  606:    pub fn release_open_mirror_run(&mut self) {
  616:    pub fn cancel_open_mirror_run(&mut self) -> bool {
  643:    fn poll_answerers(&mut self) -> bool {
  670:    fn answer_mirror_gate(&mut self, run_id: &str, choice_label: &str, choice_key: &str) -> AcpxOutcome {
  696:    fn handle_run_key(&mut self, key: &KeyEvent) -> AcpxOutcome {
  842:    fn handle_step_key(&mut self, key: &KeyEvent) -> AcpxOutcome {
  885:    fn open_step_at(&mut self, idx: usize) -> bool {
  908:    fn replay_step(&mut self, idx: usize) -> AcpxOutcome {
  934:    fn title_text(&self) -> String {
  958:    fn active_shortcut_labels(&self) -> Vec<&'static str> {
  1007:fn row_extra(summary: &RunSummary) -> RowExtra {
  1037:fn parse_gate_answer(input: &serde_json::Value) -> Option<GateAnswer> {
  1054:fn read_run_answers(dir: &Path) -> Option<GateAnswer> {
  1061:fn session_replay(s: SessionSummary) -> ReplayRequest {
  1070:pub fn render_acpx_modal(
  1195:fn render_notice_row(buf: &mut Buffer, content: Rect, notice: &ModalNotice, theme: &Theme) {
  1217:enum PreviewIdentity {
  1232:impl PreviewIdentity {
  1233:    fn same_target(&self, other: &Self) -> bool {
  1246:enum PreviewLineKind {
  1256:struct PreviewLine {
  1261:impl PreviewLine {
  1262:    fn new(kind: PreviewLineKind, text: impl Into<String>) -> Self {
  1272:struct LedgerPreviewState {
  1283:impl LedgerPreviewState {
  1284:    fn new() -> Self {
  1297:    fn has_content(&self) -> bool {
  1301:    fn is_focused(&self) -> bool {
  1305:    #[cfg(test)]
  1306:    fn is_visual(&self) -> bool {
  1310:    #[cfg(test)]
  1311:    fn lines_text(&self) -> Vec<&str> {
  1315:    fn set_focused(&mut self, focused: bool) {
  1329:    fn clear_focus(&mut self) {
  1334:    fn sync(&mut self, identity: PreviewIdentity, lines: Vec<PreviewLine>) {
  1355:    fn page_step(&self) -> isize {
  1359:    fn move_cursor(&mut self, delta: isize) -> bool {
  1376:    fn jump_start(&mut self) -> bool {
  1384:    fn jump_end(&mut self) -> bool {
  1396:    fn toggle_visual(&mut self) -> bool {
  1408:    fn selected_range(&self) -> Option<(usize, usize)> {
  1413:    fn copy_selection(&self) -> Option<String> {
  1431:    fn copy_all(&self) -> Option<String> {
  1444:    fn handle_esc(&mut self) -> bool {
  1456:    fn scroll(&mut self, delta: isize) -> bool {
  1477:    fn inline_lines(&self) -> Vec<self::ledger::InlinePreviewLine> {
  1491:    fn render(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
  1632:fn wrap_display_line(text: &str, max_width: usize) -> Vec<String> {
  1656:fn build_waiting_group_preview_lines(label: &str, count: usize) -> Vec<PreviewLine> {
  1672:fn build_run_preview_lines(
  1884:fn is_run_cancelled(run: &Run) -> bool {
  1896:fn append_failure_evidence(lines: &mut Vec<PreviewLine>, run: &Run) {
  1985:fn step_diagnostic_lines(step: &bundle::Step) -> Vec<String> {
  1986:    const MAX_DIAGNOSTIC_LINES: usize = 4;
  2025:fn diagnostic_lines_from_text(text: &str, max_lines: usize) -> Vec<String> {
  2045:fn waiting_step_question(run: &Run, extra_question: Option<&str>) -> Option<String> {
  2080:fn completed_result_lines(run: &Run) -> Vec<String> {
  2081:    const MAX_RESULT_LINES: usize = 3;
  2097:fn extract_plain_value_lines(value: &serde_json::Value, max_lines: usize) -> Vec<String> {
  2158:fn non_empty_trimmed_lines(text: &str, max_lines: usize) -> Vec<String> {
  2166:fn executed_path_line(run: &Run) -> Option<String> {
  2182:const LEDGER_KEYS: &[(&str, &str)] = &[
  2204:const RUN_KEYS: &[(&str, &str)] = &[
  2224:const STEP_KEYS: &[(&str, &str)] = &[
  2241:fn render_help_overlay(buf: &mut Buffer, area: Rect, mode: Mode, theme: &Theme) {
  2311:fn now_ms() -> i64 {
  2317:#[cfg(test)]
  2318:mod tests {
  2324:    fn key(code: KeyCode) -> KeyEvent {
  2328:    struct TestFixture {
  2337:    fn write_fixture(status: &str) -> TestFixture {
  2468:    fn buffer_text(buf: &Buffer) -> String {
  2481:    fn copy_notice_distinguishes_confirmed_clipboard_from_file_fallback() {
  2506:    fn open_at_lists_runs_and_sessions_and_navigates_modes() {
  2539:    fn wants_esc_reflects_mode_and_help_state() {
  2563:    fn replay_on_acp_step_returns_expected_request() {
  2588:    fn opening_session_in_ledger_returns_replay_with_none_range() {
  2609:    fn step_arrows_navigate_steps_and_esc_lands_on_open_step() {
  2648:    fn step_next_bracket_advances_and_esc_preserves_run_selection() {
  2678:    fn detail_focus_tab_backtab_and_without_detail_area() {
  2709:    fn narrow_run_detail_zoom_focuses_copy_without_leaving_the_run() {
  2731:    fn detail_focus_range_copy_all_esc_unwind_and_tree_keys() {
  2802:    fn open_run_missing_dir_sets_notice_and_next_key_clears_it() {
  2821:    fn poll_detects_live_json_status_change_on_disk() {
  2854:    fn wants_poll_is_false_for_waiting_run() {
  2867:    fn question_mark_toggles_help_overlay_and_any_key_closes_it() {
  2891:    fn render_at_120x30_draws_title_and_tiny_sizes_do_not_panic() {
  2913:    fn write_custom_run(
  2934:    fn failed_cargo_check_preview_copies_exact_multiline_diagnostic_wide_and_narrow() {
  3073:    fn waiting_group_and_individual_wait_and_answered_wait_preview_evidence() {
  3206:    fn running_finished_group_cancelled_retries_and_missing_evidence_summaries() {
  3400:    fn single_run_state(
  3438:    fn one_step(outcome: &str, error: Option<&str>, output: serde_json::Value) -> serde_json::Value {
  3452:    fn diagnostic_lines_keep_original_bytes_except_the_line_terminator() {
  3465:    fn preview_copy_returns_diagnostic_line_with_trailing_space_and_tab() {
  3493:    fn one_line_step_error_does_not_hide_compiler_stderr() {
  3529:    fn focused_preview_swallows_workflow_action_keys() {
  3558:    fn known_run_status_survives_cancellation_text_and_earlier_cancelled_attempt() {
  3620:    fn preview_refresh_open_back_tab_reachability_filter_and_empty_layouts() {
  3684:    fn row_extra_reads_gate_answer_and_handles_missing_or_malformed_gate() {
  3715:    fn run_outside_extras_limit_gets_answers_with_empty_rail() {
  3759:    fn row_extra_reads_recorded_flow_path_without_requiring_file_to_exist() {
  3775:#[cfg(test)]
  3776:mod gate_answer_target_tests {
  3782:    fn key(code: KeyCode) -> KeyEvent {
  3788:    fn write_piw_gate_fixture() -> (tempfile::TempDir, PathBuf) {
  3844:    fn answer_target_is_parsed_and_routed_not_launched() {
  3881:    fn cancel_open_mirror_run_without_mirror_is_a_no_op() {

## xai-grok-pager/src/acpx/bundle.rs: every item, tests included (line: text)
  10:pub enum RunStatus {
  20:pub enum NodeKind {
  30:pub enum Outcome {
  40:pub enum NodeState {
  47:impl RunStatus {
  48:    pub fn from_str_tolerant(s: &str) -> Self {
  59:    pub fn label(self) -> &'static str {
  70:    pub fn glyph(self) -> &'static str {
  81:    pub fn is_live(self) -> bool {
  86:impl NodeKind {
  87:    pub fn from_str_tolerant(s: &str) -> Self {
  97:    pub fn label(self) -> &'static str {
  108:impl Outcome {
  109:    pub fn from_str_tolerant(s: &str) -> Self {
  120:impl NodeState {
  121:    pub fn glyph(self) -> &'static str {
  136:pub struct ArtifactRef {
  143:pub struct Conversation {
  150:pub struct ActionReceipt {
  161:pub struct Step {
  180:impl Step {
  181:    pub fn duration_ms(&self) -> u64 {
  188:pub struct FlowNode {
  205:pub struct FlowMount {
  213:pub enum FlowEdge {
  225:impl Default for FlowEdge {
  226:    fn default() -> Self {
  237:pub struct FlowDef {
  250:pub struct TraceEvent {
  261:pub struct SessionRef {
  270:pub struct RunSummary {
  286:pub struct Run {
  295:impl Run {
  296:    pub fn node_state(&self, node_id: &str) -> NodeState {
  313:    pub fn node_state_answered(&self, node_id: &str, answered: bool) -> NodeState {
  320:    pub fn taken_path(&self) -> Vec<String> {
  324:    pub fn edge_taken(&self, from: &str, to: &str) -> bool {
  330:    pub fn step_events(&self, attempt_id: &str) -> Vec<&TraceEvent> {
  337:    pub fn progress(&self) -> (usize, usize) {
  342:    pub fn duration_ms(&self, now_ms: i64) -> u64 {
  354:    pub fn session_events_path(&self, session_id: &str) -> Option<&Path> {
  362:pub fn runs_base() -> Option<PathBuf> {
  370:pub fn list_runs(base: &Path) -> Vec<RunSummary> {
  400:pub fn load_run(dir: &Path) -> io::Result<Run> {
  453:fn restore_question(summary: &mut RunSummary, flow: &FlowDef) {
  465:pub fn refresh(run: &mut Run) -> bool {
  544:pub fn read_artifact(
  584:pub fn parse_ts(s: &str) -> Option<i64> {
  590:pub fn fmt_duration(ms: u64) -> String {
  617:pub fn value_text(v: &Value) -> String {
  627:fn read_json_file(path: &Path) -> Option<Value> {
  632:fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
  636:fn string_field(v: &Value, key: &str) -> Option<String> {
  640:fn u64_field(v: &Value, key: &str) -> Option<u64> {
  644:fn i64_field(v: &Value, key: &str) -> Option<i64> {
  648:fn bool_field(v: &Value, key: &str) -> Option<bool> {
  652:fn error_field(v: &Value, key: &str) -> Option<String> {
  668:fn read_summary_from_dir(dir: &Path) -> Option<RunSummary> {
  677:fn build_summary(dir: &Path, live: Option<&Value>, manifest: Option<&Value>) -> RunSummary {
  739:fn empty_flow_def() -> FlowDef {
  744:fn parse_timeout_ms(v: &Value) -> Option<u64> {
  751:fn parse_path_segments(v: &Value) -> Vec<String> {
  768:fn parse_nonempty_string(v: &Value, key: &str) -> Option<String> {
  775:fn parse_positive_usize(v: &Value, key: &str) -> Option<usize> {
  782:fn parse_flow_mount(v: &Value) -> Option<FlowMount> {
  796:fn parse_flow_mounts(v: &Value) -> Vec<FlowMount> {
  807:fn parse_flow_def(v: &Value) -> FlowDef {
  923:fn parse_artifact_ref(v: &Value) -> Option<ArtifactRef> {
  939:fn parse_action_receipt(v: &Value) -> Option<ActionReceipt> {
  976:fn parse_conversation(v: &Value) -> Option<Conversation> {
  988:fn parse_steps(v: &Value) -> Option<Vec<Step>> {
  1049:fn read_trace_events(path: &Path) -> Option<Vec<TraceEvent>> {
  1068:fn parse_trace_event(v: &Value) -> Option<TraceEvent> {
  1107:fn build_trace_detail(kind: &str, root: &Value) -> String {
  1211:fn extract_agent_map(
  1231:fn parse_sessions(
  1271:pub struct AgentSettings {
  1279:impl AgentSettings {
  1281:    pub fn label(&self) -> String {
  1287:const STALLED_AFTER_MS: i64 = 90_000;
  1289:fn effort_of(options: Option<&Value>) -> Option<String> {
  1296:pub fn node_settings(run_dir: &Path) -> HashMap<String, AgentSettings> {
  1315:pub fn step_settings(run_dir: &Path) -> HashMap<String, AgentSettings> {
  1343:pub fn is_stalled(summary: &RunSummary, now_ms: i64) -> bool {
  1348:pub fn flow_path(run_dir: &Path) -> Option<PathBuf> {
  1357:pub fn gate_choices(run: &Run) -> Vec<(String, String)> {
  1371:pub fn gate_input(run: &Run, choice: &str) -> Value {
  1384:#[cfg(test)]
  1385:mod tests {
  1389:    const SAMPLE_MANIFEST: &str = r#"{
  1418:    const SAMPLE_FLOW: &str = r#"{
  1442:    const SAMPLE_LIVE_WAITING: &str = r#"{
  1464:    const SAMPLE_STEPS: &str = r#"[
  1546:    const SAMPLE_TRACE: &str = concat!(
  1559:    fn write_bundle(dir: &Path) {
  1576:    fn test_waiting_run_and_sessions() {
  1603:    fn test_running_run_current_node() {
  1626:    fn test_failed_step_and_node_state() {
  1653:    fn test_flow_switch_and_bfs_order_with_unreachable() {
  1699:    fn test_taken_path_and_edge_taken() {
  1715:    fn test_progress() {
  1725:    fn test_torn_ndjson_and_trace_details() {
  1751:    fn test_refresh_keeps_half_written_and_detects_change() {
  1781:    fn test_refresh_keeps_the_restored_gate_question() {
  1798:    fn test_list_runs_ordering_and_manifest_fallback() {
  1844:    fn test_read_artifact_security_and_utf8_cap() {
  1884:    fn test_parse_ts() {
  1891:    fn test_fmt_duration_units() {
  1901:    fn test_value_text() {
  1912:    fn test_enums_glyphs_and_labels() {

## xai-grok-pager/src/acpx/sessions.rs: every item, tests included (line: text)
  8:pub struct SessionSummary {
  24:pub fn sessions_base() -> Option<PathBuf> {
  31:pub fn list_sessions(base: &Path) -> Vec<SessionSummary> {
  66:pub fn agent_label(agent_command: &str) -> String {
  125:fn basename_str(s: &str) -> &str {
  133:fn is_env_assignment(word: &str) -> bool {
  150:fn parse_session_file(base: &Path, path: &Path) -> Option<SessionSummary> {
  233:fn get_field<'a>(
  247:fn get_str(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
  256:fn get_non_empty_str(
  270:fn parse_ts_ms(s: &str) -> i64 {
  276:fn value_as_u64(v: &Value) -> Option<u64> {
  292:fn extract_tokens(val: &Value) -> u64 {
  313:fn extract_cost(val: &Value) -> Option<f64> {
  331:#[cfg(test)]
  332:mod tests {
  336:    fn write_json(dir: &Path, filename: &str, value: &Value) {
  343:    fn test_ordering_by_last_use() {
  393:    fn test_title_fallbacks() {
  434:    fn test_both_casings_and_bundle_sample() {
  508:    fn test_token_object_vs_number() {
  565:    fn test_cost_shapes() {
  624:    fn test_agent_label_variants() {
  640:    fn test_skips_invalid_and_non_json_files() {
  687:    fn test_missing_base_directory_returns_empty() {


````

### `task-scripts/acpx-disclosure-review/packetgen-v2/_bundle/agent-turns/mentions.md` (repository grok-build, complete file)
````
# Mentions (line numbers at HEAD 7249d314)

## Every line that mentions a session record, a binding, RowExtra or a session row (file:line: text)
  acpx/sessions.rs:8:pub struct SessionSummary {
  acpx/sessions.rs:9:    pub record_id: String,
  acpx/sessions.rs:61:            .then_with(|| a.record_id.cmp(&b.record_id))
  acpx/sessions.rs:155:    let record_id = get_non_empty_str(obj, &["acpx_record_id", "acpxRecordId"])?;
  acpx/sessions.rs:166:        record_id.clone()
  acpx/sessions.rs:214:    let stream_path = base.join(format!("{record_id}.stream.ndjson"));
  acpx/sessions.rs:216:    Some(SessionSummary {
  acpx/sessions.rs:217:        record_id,
  acpx/sessions.rs:351:                "acpx_record_id": "rec-older",
  acpx/sessions.rs:362:                "acpx_record_id": "rec-newer",
  acpx/sessions.rs:373:                "acpx_record_id": "rec-middle",
  acpx/sessions.rs:383:        assert_eq!(list[0].record_id, "rec-newer");
  acpx/sessions.rs:384:        assert_eq!(list[1].record_id, "rec-middle");
  acpx/sessions.rs:385:        assert_eq!(list[2].record_id, "rec-older");
  acpx/sessions.rs:401:                "acpx_record_id": "id-1",
  acpx/sessions.rs:411:                "acpx_record_id": "id-2",
  acpx/sessions.rs:421:                "acpx_record_id": "id-3",
  acpx/sessions.rs:443:                "acpx_record_id": "00000000-0000-4000-8000-000000000002",
  acpx/sessions.rs:467:                "acpxRecordId": "rec-camel",
  acpx/sessions.rs:485:        assert_eq!(snake.record_id, "00000000-0000-4000-8000-000000000002");
  acpx/sessions.rs:496:        assert_eq!(camel.record_id, "rec-camel");
  acpx/sessions.rs:516:                "acpx_record_id": "t-num",
  acpx/sessions.rs:525:                "acpx_record_id": "t-total",
  acpx/sessions.rs:538:                "acpx_record_id": "t-sum",
  acpx/sessions.rs:551:                "acpx_record_id": "t-absent",
  acpx/sessions.rs:573:                "acpx_record_id": "c-num",
  acpx/sessions.rs:582:                "acpx_record_id": "c-amount",
  acpx/sessions.rs:591:                "acpx_record_id": "c-usd",
  acpx/sessions.rs:600:                "acpx_record_id": "c-total",
  acpx/sessions.rs:609:                "acpx_record_id": "c-none",
  acpx/sessions.rs:648:                "acpx_record_id": "valid-1",
  acpx/sessions.rs:656:            "{\"acpx_record_id\": \"should-ignore\"}\n",
  acpx/sessions.rs:660:        // Missing acpx_record_id
  acpx/sessions.rs:675:                "acpx_record_id": "inner-should-skip"
  acpx/sessions.rs:681:        assert_eq!(list[0].record_id, "valid-1");
  acpx/bundle.rs:1217:        if let Some(bindings) = source.get("sessionBindings").and_then(Value::as_object) {
  acpx/bundle.rs:1452:      "sessionBindings": {
  views/acpx_modal/ledger.rs:57:pub struct RowExtra {
  views/acpx_modal/ledger.rs:243:    extras: HashMap<String, RowExtra>,
  views/acpx_modal/ledger.rs:310:    pub fn set_extras(&mut self, extras: HashMap<String, RowExtra>) {
  views/acpx_modal/ledger.rs:411:    pub fn set_sessions(&mut self, sessions: Vec<SessionSummary>) {
  views/acpx_modal/ledger.rs:1103:                        .then_with(|| sa.record_id.cmp(&sb.record_id))
  views/acpx_modal/ledger.rs:1114:                        .then_with(|| sa.record_id.cmp(&sb.record_id))
  views/acpx_modal/ledger.rs:1191:                .any(|&i| self.sessions.get(i).map(|s| &s.record_id) == Some(cur_id))
  views/acpx_modal/ledger.rs:1198:            self.session_selected_id = Some(s.record_id.clone());
  views/acpx_modal/ledger.rs:1239:                            .position(|&i| self.sessions.get(i).map(|s| &s.record_id) == Some(id))
  views/acpx_modal/ledger.rs:1247:                    .map(|s| s.record_id.clone());
  views/acpx_modal/ledger.rs:1275:                    .map(|s| s.record_id.clone());
  views/acpx_modal/ledger.rs:1303:                    .map(|s| s.record_id.clone());
  views/acpx_modal/ledger.rs:1472:                        LedgerOutcome::Copy(sess.record_id.clone())
  views/acpx_modal/ledger.rs:1544:            .find_map(|idx| self.sessions.get(idx).filter(|s| s.record_id == id))
  views/acpx_modal/ledger.rs:1630:                            .position(|&i| self.sessions.get(i).map(|s| &s.record_id) == Some(id))
  views/acpx_modal/ledger.rs:2622:        extra: Option<&RowExtra>,
  views/acpx_modal/ledger.rs:2704:                    .position(|&i| self.sessions.get(i).map(|s| &s.record_id) == Some(id))
  views/acpx_modal/ledger.rs:2733:                    self.session_selected_id.as_deref() == Some(sess.record_id.as_str());
  views/acpx_modal/ledger.rs:2734:                self.render_session_row(buf, row_rect, sess, is_selected, theme, now_ms);
  views/acpx_modal/ledger.rs:2751:    fn render_session_row(
  views/acpx_modal/ledger.rs:2789:        let spans = layout.build_spans(
  views/acpx_modal/ledger.rs:2911:    fn build_spans(
  views/acpx_modal/ledger.rs:3151:    fn make_session(id: &str, title: &str, closed: bool, last_used_ms: i64) -> SessionSummary {
  views/acpx_modal/ledger.rs:3152:        SessionSummary {
  views/acpx_modal/ledger.rs:3153:            record_id: id.to_string(),
  views/acpx_modal/ledger.rs:3195:            RowExtra {
  views/acpx_modal/ledger.rs:3218:            RowExtra {
  views/acpx_modal/ledger.rs:3243:            RowExtra {
  views/acpx_modal/ledger.rs:3257:        state.set_extras(extras);
  views/acpx_modal/ledger.rs:3374:            RowExtra {
  views/acpx_modal/ledger.rs:3384:        state.set_extras(extras);
  views/acpx_modal/ledger.rs:3408:        state.set_sessions(vec![
  views/acpx_modal/ledger.rs:3490:        state.set_sessions(vec![
  views/acpx_modal/ledger.rs:3526:        state.set_sessions(vec![
  views/acpx_modal/ledger.rs:3575:        state.set_sessions(vec![make_session("s1", "Sess 1", false, 1000)]);
  views/acpx_modal/ledger.rs:3634:            RowExtra {
  views/acpx_modal/ledger.rs:3656:        state.set_extras(extras);
  views/acpx_modal/ledger.rs:3696:                RowExtra {
  views/acpx_modal/ledger.rs:3713:                    RowExtra {
  views/acpx_modal/ledger.rs:3727:            state.set_extras(extras);
  views/acpx_modal/ledger.rs:3760:            RowExtra {
  views/acpx_modal/ledger.rs:3770:        state.set_extras(extras);
  views/acpx_modal/ledger.rs:3810:            RowExtra {
  views/acpx_modal/ledger.rs:3822:            RowExtra {
  views/acpx_modal/ledger.rs:3834:            RowExtra {
  views/acpx_modal/ledger.rs:3847:        state.set_extras(extras);
  views/acpx_modal/ledger.rs:4027:            RowExtra {
  views/acpx_modal/ledger.rs:4039:            RowExtra {
  views/acpx_modal/ledger.rs:4053:        state.set_extras(extras);
  views/acpx_modal/ledger.rs:4138:            RowExtra {
  views/acpx_modal/ledger.rs:4159:            RowExtra {
  views/acpx_modal/ledger.rs:4169:        // r-unknown intentionally has no RowExtra entry.
  views/acpx_modal/ledger.rs:4170:        state.set_extras(extras);
  views/acpx_modal/ledger.rs:4225:                RowExtra {
  views/acpx_modal/ledger.rs:4236:        state.set_extras(extras);
  views/acpx_modal/ledger.rs:4267:    fn y_copies_open_command_on_flows_and_record_id_on_sessions() {
  views/acpx_modal/ledger.rs:4273:        state.set_sessions(vec![make_session("rec-42", "Agent Turn", false, 2_000)]);
  views/acpx_modal/ledger.rs:4307:            RowExtra {
  views/acpx_modal/ledger.rs:4317:        state.set_extras(extras_unanswered.clone());
  views/acpx_modal/ledger.rs:4330:            RowExtra {
  views/acpx_modal/ledger.rs:4343:        state.set_extras(extras_answered);
  views/acpx_modal/ledger.rs:4349:        state.set_extras(extras_unanswered);
  views/acpx_modal/ledger.rs:4358:    fn set_extras_before_set_runs_matches_reverse_and_latest_started_wins() {
  views/acpx_modal/ledger.rs:4367:            RowExtra {
  views/acpx_modal/ledger.rs:4379:            RowExtra {
  views/acpx_modal/ledger.rs:4394:            RowExtra {
  views/acpx_modal/ledger.rs:4409:        s1.set_extras(extras.clone());
  views/acpx_modal/ledger.rs:4414:        s2.set_extras(extras);
  views/acpx_modal/ledger.rs:4447:            RowExtra {
  views/acpx_modal/ledger.rs:4459:            RowExtra {
  views/acpx_modal/ledger.rs:4469:        state.set_extras(extras);
  views/acpx_modal/ledger.rs:4603:                RowExtra {
  views/acpx_modal/ledger.rs:4605:                    ..RowExtra::default()
  views/acpx_modal/ledger.rs:4611:        state.set_extras(extras);
  views/acpx_modal/ledger.rs:4658:                RowExtra {
  views/acpx_modal/ledger.rs:4661:                    ..RowExtra::default()
  views/acpx_modal/ledger.rs:4686:                RowExtra {
  views/acpx_modal/ledger.rs:4691:                    ..RowExtra::default()
  views/acpx_modal/ledger.rs:4697:        state.set_extras(extras);
  views/acpx_modal/ledger.rs:4724:            RowExtra {
  views/acpx_modal/ledger.rs:4731:                ..RowExtra::default()
  views/acpx_modal/ledger.rs:4734:        state.set_extras(extras);
  views/acpx_modal.rs:31:use self::ledger::{GateAnswer, LedgerOutcome, LedgerState, RowExtra};
  views/acpx_modal.rs:96:    extras: HashMap<String, (i64, RowExtra)>,
  views/acpx_modal.rs:370:        let mut all_extras: HashMap<String, RowExtra> = kept
  views/acpx_modal.rs:382:                RowExtra { answers, ..RowExtra::default() },
  views/acpx_modal.rs:385:        self.ledger.set_extras(all_extras);
  views/acpx_modal.rs:468:        self.ledger.set_sessions(list);
  views/acpx_modal.rs:1007:fn row_extra(summary: &RunSummary) -> RowExtra {
  views/acpx_modal.rs:1008:    let Ok(run) = bundle::load_run(&summary.dir) else { return RowExtra::default() };
  views/acpx_modal.rs:1021:    RowExtra {
  views/acpx_modal.rs:2441:            "acpx_record_id": "rec-100",

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 53-67 of 4815 (repository grok-build)
````
const RAIL_MARKS_CAP: usize = 24;

/// Per-run facts the parent loads (cached) so the ledger does no I/O.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RowExtra {
    pub rail: Vec<NodeState>,
    pub executed: Option<Vec<(String, Outcome)>>,
    pub agents: String,
    pub stalled: bool,
    pub question: Option<String>,
    pub answers: Option<GateAnswer>,
    pub flow_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 240-315 of 4815 (repository grok-build)
````
pub struct LedgerState {
    tab: LedgerTab,
    runs: Vec<RunSummary>,
    extras: HashMap<String, RowExtra>,
    answered: HashMap<String, String>,
    sessions: Vec<SessionSummary>,

    // Per-tab filter, order, active-only, selection & scroll
    flow_filter: String,
    flow_active_only: bool,
    flow_order: FlowOrder,
    flow_selection: Option<FlowSelection>,
    flow_scroll: usize,
    flow_expanded_groups: HashSet<String>,
    flow_expanded_waiting_groups: HashSet<WaitingGroupKey>,
    inline_preview: Option<Vec<InlinePreviewLine>>,

    session_filter: String,
    session_active_only: bool,
    session_order: SessionOrder,
    session_selected_id: Option<String>,
    session_scroll: usize,

    filter_open: bool,
    last_render_height: usize,
    last_render_width: usize,
}

impl Default for LedgerState {
    fn default() -> Self {
        Self::new()
    }
}

impl LedgerState {
    pub fn new() -> Self {
        Self {
            tab: LedgerTab::Flows,
            runs: Vec::new(),
            extras: HashMap::new(),
            answered: HashMap::new(),
            sessions: Vec::new(),

            flow_filter: String::new(),
            flow_active_only: false,
            flow_order: FlowOrder::Grouped,
            flow_selection: None,
            flow_scroll: 0,
            flow_expanded_groups: HashSet::new(),
            flow_expanded_waiting_groups: HashSet::new(),
            inline_preview: None,

            session_filter: String::new(),
            session_active_only: false,
            session_order: SessionOrder::Recent,
            session_selected_id: None,
            session_scroll: 0,

            filter_open: false,
            last_render_height: 14,
            last_render_width: 100,
        }
    }

    pub fn set_runs(&mut self, runs: Vec<RunSummary>) {
        self.runs = runs;
        self.rebuild_answered();
        self.reconcile_flow_selection();
    }

    pub fn set_extras(&mut self, extras: HashMap<String, RowExtra>) {
        self.extras = extras;
        self.rebuild_answered();
        self.reconcile_flow_selection();
    }

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 411-415 of 4815 (repository grok-build)
````
    pub fn set_sessions(&mut self, sessions: Vec<SessionSummary>) {
        self.sessions = sessions;
        self.reconcile_session_selection();
    }

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 2669-2806 of 4815 (repository grok-build)
````
    fn render_sessions(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
        let indices = self.filtered_session_indices();
        if indices.is_empty() {
            let msg = if !self.session_filter.is_empty() || self.session_active_only {
                "No matching agent turns"
            } else {
                "No agent turns found"
            };
            render_empty_centered(buf, area, msg, theme);
            return;
        }

        // Row 0 of `area` is the column header row in `theme.gray_dim`
        self.render_session_header(
            buf,
            Rect {
                x: area.x,
                y: area.y,
                width: area.width,
                height: 1,
            },
            theme,
        );

        let rows_h = area.height.saturating_sub(1) as usize;
        if rows_h == 0 {
            return;
        }

        let selected_pos = self
            .session_selected_id
            .as_ref()
            .and_then(|id| {
                indices
                    .iter()
                    .position(|&i| self.sessions.get(i).map(|s| &s.record_id) == Some(id))
            })
            .unwrap_or(0);

        if selected_pos < self.session_scroll {
            self.session_scroll = selected_pos;
        } else if selected_pos >= self.session_scroll + rows_h {
            self.session_scroll = (selected_pos + 1).saturating_sub(rows_h);
        }
        let max_scroll = indices.len().saturating_sub(rows_h);
        if self.session_scroll > max_scroll {
            self.session_scroll = max_scroll;
        }

        for (line_offset, &sess_idx) in indices
            .iter()
            .skip(self.session_scroll)
            .take(rows_h)
            .enumerate()
        {
            if let Some(sess) = self.sessions.get(sess_idx) {
                let y = area.y.saturating_add(1 + line_offset as u16);
                let row_rect = Rect {
                    x: area.x,
                    y,
                    width: area.width,
                    height: 1,
                };
                let is_selected =
                    self.session_selected_id.as_deref() == Some(sess.record_id.as_str());
                self.render_session_row(buf, row_rect, sess, is_selected, theme, now_ms);
            }
        }
    }

    fn render_session_header(&self, buf: &mut Buffer, row: Rect, theme: &Theme) {
        let w = row.width as usize;
        if w == 0 {
            return;
        }
        let layout = SessionColumns::for_width(w);
        let style = Style::default().fg(theme.gray_dim);
        let line_str = layout.format_row(" ", "SESSION", "AGENT", "CWD", "MSGS", "TOKENS", "COST", "AGE");
        let line = Line::from(Span::styled(truncate_str(&line_str, w), style));
        buf.set_line(row.x, row.y, &line, row.width);
    }

    fn render_session_row(
        &self,
        buf: &mut Buffer,
        row: Rect,
        sess: &SessionSummary,
        selected: bool,
        theme: &Theme,
        now_ms: i64,
    ) {
        let w = row.width as usize;
        if w == 0 {
            return;
        }
        let base_mod = if selected {
            Modifier::BOLD
        } else {
            Modifier::empty()
        };
        if selected {
            buf.set_style(row, Style::default().bg(theme.bg_highlight));
        }

        let layout = SessionColumns::for_width(w);
        let (glyph, glyph_color) = if sess.closed {
            ("○", theme.gray_dim)
        } else {
            ("●", theme.accent_running)
        };

        let cwd_last = last_path_component(&sess.cwd);
        let msgs = sess.messages.to_string();
        let tokens = fmt_tokens(sess.tokens);
        let cost = sess
            .cost_usd
            .map(|c| format!("${c:.2}"))
            .unwrap_or_default();
        let age = fmt_age(now_ms.saturating_sub(sess.last_used_ms));

        let spans = layout.build_spans(
            glyph,
            glyph_color,
            &sess.title,
            &sess.agent,
            cwd_last,
            &msgs,
            &tokens,
            &cost,
            &age,
            base_mod,
            theme,
        );
        let line = Line::from(spans);
        buf.set_line(row.x, row.y, &line, row.width);
    }
}

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 2807-2977 of 4815 (repository grok-build)
````
struct SessionColumns {
    width: usize,
    show_agent: bool,
    show_cwd: bool,
    show_msgs: bool,
    show_tokens: bool,
    show_cost: bool,
    show_age: bool,
}

impl SessionColumns {
    const AGENT_W: usize = 12;
    const CWD_W: usize = 14;
    const MSGS_W: usize = 5;
    const TOKENS_W: usize = 7;
    const COST_W: usize = 7;
    const AGE_W: usize = 5;

    fn for_width(width: usize) -> Self {
        // Drop columns from the right as width shrinks:
        // Order from left to right: glyph(2) + title + agent + cwd + msgs + tokens + cost + age
        // Drop from right: age (<56), cost (<110), tokens (<96), msgs (<84), cwd (<70), agent (<54)
        let show_agent = width >= 46;
        let show_cwd = width >= 64;
        let show_msgs = width >= 74;
        let show_tokens = width >= 86;
        let show_cost = width >= 98;
        let show_age = width >= 108;
        Self {
            width,
            show_agent,
            show_cwd,
            show_msgs,
            show_tokens,
            show_cost,
            show_age,
        }
    }

    fn title_width(&self) -> usize {
        let mut fixed = 2; // glyph + space
        if self.show_agent {
            fixed += 1 + Self::AGENT_W;
        }
        if self.show_cwd {
            fixed += 1 + Self::CWD_W;
        }
        if self.show_msgs {
            fixed += 1 + Self::MSGS_W;
        }
        if self.show_tokens {
            fixed += 1 + Self::TOKENS_W;
        }
        if self.show_cost {
            fixed += 1 + Self::COST_W;
        }
        if self.show_age {
            fixed += 1 + Self::AGE_W;
        }
        self.width.saturating_sub(fixed).max(1)
    }

    #[allow(clippy::too_many_arguments)]
    fn format_row(
        &self,
        glyph: &str,
        title: &str,
        agent: &str,
        cwd: &str,
        msgs: &str,
        tokens: &str,
        cost: &str,
        age: &str,
    ) -> String {
        let tw = self.title_width();
        let mut out = format!("{} {}", glyph, pad_right(&truncate_str(title, tw), tw));
        if self.show_agent {
            out.push(' ');
            out.push_str(&pad_right(&truncate_str(agent, Self::AGENT_W), Self::AGENT_W));
        }
        if self.show_cwd {
            out.push(' ');
            out.push_str(&pad_right(&truncate_str(cwd, Self::CWD_W), Self::CWD_W));
        }
        if self.show_msgs {
            out.push(' ');
            out.push_str(&pad_left(&truncate_str(msgs, Self::MSGS_W), Self::MSGS_W));
        }
        if self.show_tokens {
            out.push(' ');
            out.push_str(&pad_left(&truncate_str(tokens, Self::TOKENS_W), Self::TOKENS_W));
        }
        if self.show_cost {
            out.push(' ');
            out.push_str(&pad_left(&truncate_str(cost, Self::COST_W), Self::COST_W));
        }
        if self.show_age {
            out.push(' ');
            out.push_str(&pad_left(&truncate_str(age, Self::AGE_W), Self::AGE_W));
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn build_spans(
        &self,
        glyph: &str,
        glyph_color: Color,
        title: &str,
        agent: &str,
        cwd: &str,
        msgs: &str,
        tokens: &str,
        cost: &str,
        age: &str,
        base_mod: Modifier,
        theme: &Theme,
    ) -> Vec<Span<'static>> {
        let tw = self.title_width();
        let mut spans = Vec::new();
        spans.push(Span::styled(
            format!("{glyph} "),
            Style::default().fg(glyph_color).add_modifier(base_mod),
        ));
        spans.push(Span::styled(
            pad_right(&truncate_str(title, tw), tw),
            Style::default()
                .fg(theme.text_primary)
                .add_modifier(base_mod),
        ));
        let sec_style = Style::default().fg(theme.gray).add_modifier(base_mod);
        if self.show_agent {
            spans.push(Span::styled(
                format!(" {}", pad_right(&truncate_str(agent, Self::AGENT_W), Self::AGENT_W)),
                sec_style,
            ));
        }
        if self.show_cwd {
            spans.push(Span::styled(
                format!(" {}", pad_right(&truncate_str(cwd, Self::CWD_W), Self::CWD_W)),
                sec_style,
            ));
        }
        if self.show_msgs {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(msgs, Self::MSGS_W), Self::MSGS_W)),
                sec_style,
            ));
        }
        if self.show_tokens {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(tokens, Self::TOKENS_W), Self::TOKENS_W)),
                sec_style,
            ));
        }
        if self.show_cost {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(cost, Self::COST_W), Self::COST_W)),
                sec_style,
            ));
        }
        if self.show_age {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(age, Self::AGE_W), Self::AGE_W)),
                sec_style,
            ));
        }
        spans
    }
}

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 3126-3185 of 4815 (repository grok-build)
````
    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn make_run(id: &str, title: &str, status: RunStatus, updated_ms: i64) -> RunSummary {
        RunSummary {
            run_id: id.to_string(),
            dir: PathBuf::from(format!("/tmp/runs/{id}")),
            flow_name: format!("flow-{id}"),
            title: title.to_string(),
            status,
            started_ms: updated_ms - 5_000,
            updated_ms,
            finished_ms: matches!(
                status,
                RunStatus::Completed | RunStatus::Failed | RunStatus::TimedOut
            )
            .then_some(updated_ms),
            current_node: Some("build_node".to_string()),
            waiting_on: (status == RunStatus::Waiting).then(|| "approve_step".to_string()),
            status_detail: None,
            error: (status == RunStatus::Failed).then(|| "exit code 1".to_string()),
        }
    }

    fn make_session(id: &str, title: &str, closed: bool, last_used_ms: i64) -> SessionSummary {
        SessionSummary {
            record_id: id.to_string(),
            acp_session_id: format!("acp-{id}"),
            name: format!("name-{id}"),
            title: title.to_string(),
            agent: "grok".to_string(),
            cwd: "/workspace/my-repo".to_string(),
            created_ms: last_used_ms - 10_000,
            last_used_ms,
            closed,
            messages: 12,
            tokens: 12_300,
            cost_usd: Some(0.12),
            stream_path: PathBuf::from(format!("/tmp/sessions/{id}.stream.ndjson")),
        }
    }

    fn row_text(buf: &Buffer, y: u16) -> String {
        let w = buf.area.width;
        let mut s = String::new();
        for x in 0..w {
            s.push_str(buf[(x, y)].symbol());
        }
        s.trim_end().to_string()
    }

    fn all_text(buf: &Buffer) -> String {
        (0..buf.area.height)
            .map(|y| row_text(buf, y))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 4267-4297 of 4815 (repository grok-build)
````
    fn y_copies_open_command_on_flows_and_record_id_on_sessions() {
        let mut state = LedgerState::new();
        state.set_runs(vec![
            make_named_run("r-old", "ship", "Ship", RunStatus::Completed, 1_000, 1_500),
            make_named_run("r-new", "ship", "Ship", RunStatus::Completed, 2_000, 2_500),
        ]);
        state.set_sessions(vec![make_session("rec-42", "Agent Turn", false, 2_000)]);

        // Collapsed group representative copies /open <rep_id>.
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            LedgerOutcome::Copy("/open r-new".to_string())
        );

        // Expanded child copies /open <child_id>.
        state.handle_key(&key(KeyCode::Char(' ')));
        state.handle_key(&key(KeyCode::Down));
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            LedgerOutcome::Copy("/open r-old".to_string())
        );

        // Agent Turns tab still copies the selected record ID.
        state.handle_key(&key(KeyCode::Tab));
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            LedgerOutcome::Copy("rec-42".to_string())
        );
    }

    #[test]
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 347-389 of 3889 (repository grok-build)
````
    fn rescan_runs(&mut self) -> bool {
        let runs = runtime::list_runs_with_mirror(self.runs_base.as_deref());
        let changed = runs != self.runs_snapshot;
        self.runs_snapshot = runs.clone();
        self.load_extras(&runs);
        self.ledger.set_runs(runs);
        if let Some(rv) = self.run_view.as_mut() {
            let run_id = rv.run().summary.run_id.clone();
            rv.set_answered(self.ledger.answered_choice(&run_id).map(str::to_string));
        }
        changed
    }

    /// Rail, agents and question for the newest runs. A run is re-read only when acpx has written it since.
    fn load_extras(&mut self, runs: &[RunSummary]) {
        let now = now_ms();
        let mut kept = HashMap::new();
        for summary in runs.iter().take(EXTRAS_LIMIT) {
            let cached = self.extras.remove(&summary.run_id).filter(|(at, _)| *at == summary.updated_ms);
            let (at, mut extra) = cached.unwrap_or_else(|| (summary.updated_ms, row_extra(summary)));
            extra.stalled = bundle::is_stalled(summary, now);
            kept.insert(summary.run_id.clone(), (at, extra));
        }
        let mut all_extras: HashMap<String, RowExtra> = kept
            .iter()
            .map(|(id, (_, extra))| (id.clone(), extra.clone()))
            .collect();
        for summary in runs.iter().skip(EXTRAS_LIMIT) {
            let answers = self
                .answers
                .entry(summary.run_id.clone())
                .or_insert_with(|| read_run_answers(&summary.dir))
                .clone();
            all_extras.insert(
                summary.run_id.clone(),
                RowExtra { answers, ..RowExtra::default() },
            );
        }
        self.ledger.set_extras(all_extras);
        self.extras = kept;
    }

    /// Keep `preview` on the run selected in the list.
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 462-469 of 3889 (repository grok-build)
````
    fn rescan_sessions(&mut self) {
        let list = self
            .sessions_base
            .as_deref()
            .map(sessions::list_sessions)
            .unwrap_or_default();
        self.ledger.set_sessions(list);
    }
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 1007-1036 of 3889 (repository grok-build)
````
fn row_extra(summary: &RunSummary) -> RowExtra {
    let Ok(run) = bundle::load_run(&summary.dir) else { return RowExtra::default() };
    let steps = bundle::step_settings(&summary.dir);
    let nodes = bundle::node_settings(&summary.dir);
    // The agent that did the most recent agent step, else the first one the flow declares.
    let agents = run
        .steps
        .iter()
        .rev()
        .filter_map(|step| steps.get(&step.attempt_id))
        .chain(run.flow.nodes.iter().filter_map(|node| nodes.get(&node.id)))
        .map(bundle::AgentSettings::label)
        .find(|label| !label.is_empty())
        .unwrap_or_default();
    RowExtra {
        rail: run.flow.nodes.iter().map(|node| run.node_state(&node.id)).collect(),
        executed: Some(
            run.steps
                .iter()
                .map(|step| (step.node_id.clone(), step.outcome))
                .collect(),
        ),
        agents,
        stalled: false,
        question: (run.summary.status == bundle::RunStatus::Waiting).then(|| run.summary.status_detail.clone()).flatten(),
        answers: parse_gate_answer(&run.input),
        flow_path: bundle::flow_path(&summary.dir),
    }
}

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 3684-3774 of 3889 (repository grok-build)
````
    fn row_extra_reads_gate_answer_and_handles_missing_or_malformed_gate() {
        let fx = write_fixture("completed");
        let run_json_path = fx.run_dir.join("projections").join("run.json");

        fs::write(
            &run_json_path,
            r#"{"input":{"gate":{"runId":"r1","node":"g","choice":"approve"}}}"#,
        )
        .expect("write run.json");
        let runs = bundle::list_runs(&fx.runs_base);
        let summary = runs.first().expect("one run");
        let extra = row_extra(summary);
        assert_eq!(
            extra.answers,
            Some(GateAnswer {
                run_id: "r1".into(),
                choice: "approve".into(),
            })
        );

        fs::write(&run_json_path, r#"{"input":{"other":1}}"#).expect("write run.json without gate");
        let extra = row_extra(summary);
        assert_eq!(extra.answers, None);

        fs::write(&run_json_path, r#"{"input":{"gate":"not-an-object"}}"#)
            .expect("write run.json with string gate");
        let extra = row_extra(summary);
        assert_eq!(extra.answers, None);
    }

    #[test]
    fn run_outside_extras_limit_gets_answers_with_empty_rail() {
        let fx = write_fixture("completed");
        fs::write(
            fx.run_dir.join("projections").join("run.json"),
            r#"{"input":{"gate":{"runId":"waiting-run","node":"g","choice":"ship"}}}"#,
        )
        .expect("write old run.json");

        for i in 0..EXTRAS_LIMIT {
            let dir = fx.runs_base.join(format!("newer-{i:03}"));
            let proj = dir.join("projections");
            fs::create_dir_all(&proj).expect("create newer proj");
            let live = format!(
                r#"{{
                    "runId": "newer-{i:03}",
                    "flowName": "deploy-flow",
                    "runTitle": "Newer {i}",
                    "status": "completed",
                    "startedAt": "2025-03-02T10:{:02}:{:02}Z",
                    "updatedAt": "2025-03-02T10:{:02}:{:02}Z"
                }}"#,
                i / 60,
                i % 60,
                i / 60,
                i % 60
            );
            fs::write(proj.join("live.json"), live).expect("write newer live.json");
            fs::write(
                dir.join("flow.json"),
                r#"{"name":"deploy-flow","startAt":"plan","nodes":{"plan":{"nodeType":"acp"}}}"#,
            )
            .expect("write newer flow.json");
        }

        let state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        assert!(!state.extras.contains_key("run-001"));
        assert_eq!(
            state.ledger.answered_choice("waiting-run"),
            Some("ship")
        );
    }

    #[test]
    fn row_extra_reads_recorded_flow_path_without_requiring_file_to_exist() {
        let fx = write_fixture("completed");
        let missing_path = "/nonexistent/project-alpha/flows/ship.yaml";
        fs::write(
            fx.run_dir.join("manifest.json"),
            format!(r#"{{"flowPath":"{missing_path}"}}"#),
        )
        .expect("write manifest.json");

        let runs = bundle::list_runs(&fx.runs_base);
        let summary = runs.first().expect("one run");
        let extra = row_extra(summary);
        assert_eq!(extra.flow_path, Some(PathBuf::from(missing_path)));
    }
}

````

### `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` lines 259-283 of 1936 (repository grok-build)
````

#[derive(Debug, Clone, PartialEq)]
pub struct SessionRef {
    pub id: String,
    pub handle: String,
    pub events_path: PathBuf,
    pub agent_name: Option<String>,
}

/// One row of the runs ledger; cheap to load (projections/live.json, falling back to manifest.json).
#[derive(Debug, Clone, PartialEq)]
pub struct RunSummary {
    pub run_id: String,
    pub dir: PathBuf,
    pub flow_name: String,
    pub title: String,
    pub status: RunStatus,
    pub started_ms: i64,
    pub updated_ms: i64,
    pub finished_ms: Option<i64>,
    pub current_node: Option<String>,
    pub waiting_on: Option<String>,
    pub status_detail: Option<String>,
    pub error: Option<String>,
}
````

### `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` lines 400-452 of 1936 (repository grok-build)
````
pub fn load_run(dir: &Path) -> io::Result<Run> {
    let meta = fs::metadata(dir)?;
    if !meta.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "run path is not a directory",
        ));
    }
    // Check directory is readable
    let _ = fs::read_dir(dir)?;

    let live_val = read_json_file(&dir.join("projections/live.json"));
    let manifest_val = read_json_file(&dir.join("manifest.json"));
    let run_proj_val = read_json_file(&dir.join("projections/run.json"));

    let summary = build_summary(dir, live_val.as_ref(), manifest_val.as_ref());

    let flow = read_json_file(&dir.join("flow.json"))
        .map(|v| parse_flow_def(&v))
        .unwrap_or_else(empty_flow_def);

    let steps = read_json_file(&dir.join("projections/steps.json"))
        .and_then(|v| parse_steps(&v))
        .unwrap_or_default();

    let events = read_trace_events(&dir.join("trace.ndjson")).unwrap_or_default();

    let input = run_proj_val
        .as_ref()
        .and_then(|v| v.get("input"))
        .cloned()
        .unwrap_or(Value::Null);

    let sessions = parse_sessions(
        dir,
        manifest_val.as_ref(),
        live_val.as_ref(),
        run_proj_val.as_ref(),
    );

    let mut summary = summary;
    restore_question(&mut summary, &flow);
    Ok(Run {
        summary,
        flow,
        steps,
        events,
        input,
        sessions,
    })
}

/// acpx reports a checkpoint that has its own `run` with only its node id as the detail. Show the checkpoint's summary.
````

### `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` lines 1211-1288 of 1936 (repository grok-build)
````
fn extract_agent_map(
    live: Option<&Value>,
    run_proj: Option<&Value>,
) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for source in [run_proj, live].into_iter().flatten() {
        if let Some(bindings) = source.get("sessionBindings").and_then(Value::as_object) {
            for (_, bval) in bindings {
                if let (Some(bundle_id), Some(agent_name)) = (
                    str_field(bval, "bundleId"),
                    str_field(bval, "agentName"),
                ) {
                    map.insert(bundle_id.to_owned(), agent_name.to_owned());
                }
            }
        }
    }
    map
}

fn parse_sessions(
    dir: &Path,
    manifest: Option<&Value>,
    live: Option<&Value>,
    run_proj: Option<&Value>,
) -> Vec<SessionRef> {
    let Some(manifest_val) = manifest else {
        return Vec::new();
    };
    let Some(sessions_arr) = manifest_val.get("sessions").and_then(Value::as_array) else {
        return Vec::new();
    };

    let agent_map = extract_agent_map(live, run_proj);
    let mut result = Vec::with_capacity(sessions_arr.len());

    for sv in sessions_arr {
        let Some(id) = string_field(sv, "id") else {
            continue;
        };
        let handle = string_field(sv, "handle").unwrap_or_default();
        let rel_events = string_field(sv, "eventsPath")
            .unwrap_or_else(|| format!("sessions/{id}/events.ndjson"));
        let events_path = dir.join(rel_events);
        let agent_name = agent_map.get(&id).cloned();

        result.push(SessionRef {
            id,
            handle,
            events_path,
            agent_name,
        });
    }

    let _ = bool_field; // silence unused helper if not needed elsewhere
    result
}

/// Who ran (or will run) an agent node. Every field is None for non-agent nodes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentSettings {
    pub agent: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub handle: Option<String>,
    pub acp_session_id: Option<String>,
}

impl AgentSettings {
    /// "grok-build · grok-4.7 · low" from the parts that are known; "" when none.
    pub fn label(&self) -> String {
        [&self.agent, &self.model, &self.effort].into_iter().flatten().map(String::as_str).collect::<Vec<_>>().join(" · ")
    }
}

/// A run that says Running but has not been written for this long has lost its acpx process (it heartbeats every 5 s).
const STALLED_AFTER_MS: i64 = 90_000;

````

### `crates/codegen/xai-grok-pager/src/acpx/sessions.rs` lines 8-22 of 696 (repository grok-build)
````
pub struct SessionSummary {
    pub record_id: String,
    pub acp_session_id: String,
    pub name: String,
    pub title: String,
    pub agent: String,
    pub cwd: String,
    pub created_ms: i64,
    pub last_used_ms: i64,
    pub closed: bool,
    pub messages: usize,
    pub tokens: u64,
    pub cost_usd: Option<f64>,
    pub stream_path: PathBuf,
}
````

### `crates/codegen/xai-grok-pager/src/acpx/sessions.rs` lines 150-232 of 696 (repository grok-build)
````
fn parse_session_file(base: &Path, path: &Path) -> Option<SessionSummary> {
    let bytes = fs::read(path).ok()?;
    let val: Value = serde_json::from_slice(&bytes).ok()?;
    let obj = val.as_object()?;

    let record_id = get_non_empty_str(obj, &["acpx_record_id", "acpxRecordId"])?;
    let acp_session_id =
        get_str(obj, &["acp_session_id", "acpSessionId"]).unwrap_or_default();
    let name = get_str(obj, &["name"]).unwrap_or_default();
    let raw_title = get_str(obj, &["title"]).unwrap_or_default();

    let title = if !raw_title.is_empty() {
        raw_title
    } else if !name.is_empty() {
        name.clone()
    } else {
        record_id.clone()
    };

    let agent_cmd = get_str(obj, &["agent_command", "agentCommand"])
        .filter(|s| !s.is_empty())
        .or_else(|| {
            get_field(obj, &["agent_argv", "agentArgv"])
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .filter(|s| !s.is_empty())
        })
        .or_else(|| get_str(obj, &["agent_name", "agentName"]).filter(|s| !s.is_empty()))
        .unwrap_or_default();

    let agent = agent_label(&agent_cmd);
    let cwd = get_str(obj, &["cwd"]).unwrap_or_default();

    let created_ms = get_str(obj, &["created_at", "createdAt"])
        .map(|s| parse_ts_ms(&s))
        .unwrap_or(0);

    let last_used_ms = get_str(
        obj,
        &["last_used_at", "lastUsedAt", "updated_at", "updatedAt"],
    )
    .map(|s| parse_ts_ms(&s))
    .unwrap_or(created_ms);

    let closed = get_field(obj, &["closed"])
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let messages = get_field(obj, &["messages"])
        .and_then(Value::as_array)
        .map_or(0, Vec::len);

    let tokens = get_field(obj, &["cumulative_token_usage", "cumulativeTokenUsage"])
        .map(extract_tokens)
        .unwrap_or(0);

    let cost_usd =
        get_field(obj, &["cumulative_cost", "cumulativeCost"]).and_then(extract_cost);

    let stream_path = base.join(format!("{record_id}.stream.ndjson"));

    Some(SessionSummary {
        record_id,
        acp_session_id,
        name,
        title,
        agent,
        cwd,
        created_ms,
        last_used_ms,
        closed,
        messages,
        tokens,
        cost_usd,
        stream_path,
    })
}

````

### `crates/codegen/xai-grok-pager-render/src/theme/tokyonight.rs` lines 46-145 of 548 (repository grok-build)
````
pub struct Theme {
    // Backgrounds
    pub bg_base: Color,
    pub bg_light: Color,
    pub bg_dark: Color,
    pub bg_highlight: Color,
    pub bg_hover: Color, // Mouse hover row in dropdowns, between bg_highlight and bg_visual
    pub bg_terminal: Color, // For terminal output blocks (currently unused, using bg_dark instead)

    // Accent colors (for vertical lines)
    pub accent_user: Color,
    pub accent_assistant: Color,
    pub accent_thinking: Color,
    pub accent_tool: Color,
    pub accent_system: Color,
    pub accent_error: Color,
    pub accent_success: Color,
    pub accent_running: Color, // For tools that are currently running
    pub accent_skill: Color,   // For skill invocations (slash command skills)

    // Text colors
    pub text_primary: Color,
    pub text_secondary: Color,

    // Gray scale (dim, medium, bright)
    // Every theme defines these three; they provide a consistent hierarchy for secondary/meta text across all themes
    pub gray_dim: Color,    // Dimmest: meta punctuation (`$`, `(+N/-M)`, etc.)
    pub gray: Color,        // Medium: muted text, comments, collapsed content
    pub gray_bright: Color, // Brightest: tool accents, secondary labels

    // Semantic colors
    pub command: Color, // Yellow for shell commands
    pub path: Color,    // Orange for file paths
    pub running: Color, // Cyan for running indicator
    pub warning: Color, // Yellow/amber for warnings

    // Search
    pub fuzzy_accent: Color, // Highlight color for fuzzy search matches

    // Plan mode
    pub accent_plan: Color, // Golden accent for plan mode indicator

    // Context-window overhead category (context info block)
    pub accent_verify: Color, // Violet accent, distinct from plan gold

    // Remember mode
    pub accent_remember: Color, // Green accent for # remember mode

    // Selection
    pub selection_border: Color,
    pub hover_border: Color,
    pub prompt_border: Color,
    pub prompt_border_active: Color,

    // Prompt info
    pub accent_model: Color, // Model name in prompt info line

    // Scrollbar
    pub scrollbar_bg: Color,
    pub scrollbar_fg: Color,

    // Diff colors
    pub diff_delete_bg: Color,
    pub diff_delete_fg: Color,
    pub diff_insert_bg: Color,
    pub diff_insert_fg: Color,
    pub diff_equal_fg: Color,
    pub diff_gutter_fg: Color,

    // Visual selection / dropdown selection background
    pub bg_visual: Color,

    // Paste elements (chip + preview overlay)
    pub paste_bg: Color,
    pub paste_fg: Color,
    pub paste_dim: Color,

    // Markdown rendering colors, used by md_style.rs for headings, code blocks, inline code, links, etc
    // These default to the corresponding top-level theme colors but can be overridden per-theme to customise markdown appearance independently
    pub md_heading_h1: Color,        // H1 headings
    pub md_heading_h1_mod: Modifier, // H1 extra effects
    pub md_heading_h2: Color,        // H2 headings, task unchecked, tables
    pub md_heading_h2_mod: Modifier, // H2 extra effects
    pub md_heading_h3: Color,        // H3 headings, code language tag
    pub md_heading_h3_mod: Modifier, // H3 extra effects
    pub md_heading_h4: Color,        // H4 headings
    pub md_heading_h4_mod: Modifier, // H4 extra effects
    pub md_heading_h5: Color,        // H5 headings, link titles
    pub md_heading_h5_mod: Modifier, // H5 extra effects
    pub md_heading_h6: Color,        // H6 headings
    pub md_heading_h6_mod: Modifier, // H6 extra effects
    pub md_code: Color,              // Inline code, code block delimiters
    pub md_task_checked: Color,      // Task checked
    pub md_task_unchecked: Color,    // Task unchecked
    pub md_muted: Color,             // List items, rules, links
    pub md_quote: Color,             // Blockquote text and bar, set apart from body text
    pub md_code_bg: Color,           // Code block background
    pub md_text: Color,              // Default body text (plain paragraphs, strong, emphasis)
    pub link_fg: Color,              // Clickable link text color
}
````

### `task-scripts/acpx-disclosure-slices.py` lines 14-90 of 650 (repository grok-build)
````
ROOT = Path(__file__).resolve().parents[1]
REPOS = {"grok": str(ROOT), "piw": str(Path.home() / "repos/pi-workflows")}
MODAL = "crates/codegen/xai-grok-pager/src/views/acpx_modal"
ACPX = "crates/codegen/xai-grok-pager/src/acpx"
APP_MODAL = f"{MODAL}.rs"
CHAT = "crates/codegen/xai-grok-pager-bin/src/bin/grok-acpx-acp/agent.rs"
CHAT_DRIVER = "crates/codegen/xai-grok-pager-bin/src/bin/grok-acpx-acp/driver.rs"
GATE = "crates/codegen/xai-grok-pager/src/piw/gate.rs"
ARTIFACTS = "task-scripts/acpx-disclosure-returns"

SYSTEM = """Use only the supplied packet. Do not use tools, read or write files,
run commands, or dispatch other agents. Return exactly one file block with the
specified path and fence language. For edit tasks, return the Markdown edit
list in the format the task gives. For design tasks, return only the requested
Markdown artifact and use inline code or indented examples inside it. Do not
return placeholder code. Treat the attached excerpts as evidence; lines outside
the excerpts are not available to you. Rust edition 2024, toolchain 1.94.0. No
new dependencies, unsafe, or new production unwrap/expect. Preserve theme styles
and keymaps unless the task explicitly changes them. Do not change gate
authority, workflow state, or release behavior. Change ledger routing only
where the task explicitly owns a reviewed presentation or focus change."""

EDIT_FORMAT = """
Edit list format. The file is Markdown. List the edits in application order;
each edit has exactly this shape:

## Edit <N>: <short purpose>
Path: <repository-relative path>
OLD:
~~~rust
<existing lines copied verbatim from one attached excerpt>
~~~
NEW:
~~~rust
<complete replacement>
~~~

Rules:
- Copy OLD character for character from an attached excerpt, including
  indentation, blank lines and comments. Never retype, reformat, abbreviate or
  elide it. OLD must occur exactly once in the file: include enough lines to be
  unique, normally the whole function, impl item, struct or test.
- Every OLD quotes the original attached source, never the result of an
  earlier edit. No two OLD blocks overlap.
- To insert new code (a field, function or test), quote a nearby existing
  anchor as OLD and give the anchor plus the new code as NEW.
- NEW is complete code with no "...", "unchanged" or elided bodies.
- Prefer replacing whole functions and whole test functions to small fragments.
- Inside the file use only ~~~ fences, never triple backticks.
- Never edit code outside the attached excerpts. If the change needs that, add
  a final "## Coordinator follow-ups" section naming each location and reason.

The coordinator matches each OLD exactly once on the pinned base and stops on
zero or several matches, then applies the edits and runs format, compile and
the targeted tests.
"""


def source(path, *ranges, repo="grok"):
    return [f"{repo}:{path}#L{start}-{end}" for start, end in ranges]


def task(slice_id, context, spec, *, design=False):
    if design:
        extension, shape, tail = "md", "<complete Markdown artifact>", ""
    else:
        extension, shape, tail = "edits.md", "<complete Markdown edit list>", EDIT_FORMAT
    artifact = f"{ARTIFACTS}/{slice_id}.{extension}"
    return {
        "custom_id": slice_id,
        "context_files": context,
        "output_files": [f"grok:{artifact}"],
        "prompt": f"Slice ID: {slice_id}\n\n{spec.strip()}\n{tail}\n"
        f"Return exactly:\n=== FILE: {artifact} ===\n```markdown\n{shape}\n```",
    }


````

### `task-scripts/acpx-disclosure-slices.py` lines 362-432 of 650 (repository grok-build)
````
    task(
        "acpx-opening-preview",
        source(APP_MODAL, (1, 311), (354, 397), (505, 633), (726, 775),
               (838, 1021), (1098, 1261), (1286, 1343), (1368, 1389),
               (1458, 1560), (1649, 1672))
        + source(f"{MODAL}/ledger.rs", (18, 62), (361, 466), (1318, 1546), (1547, 1584))
        + source(f"{MODAL}/detail.rs", (1660, 1725))
        + source(f"{ACPX}/bundle.rs", (1, 135), (150, 187), (237, 361), (617, 625), (1356, 1370))
        + source(f"{ACPX}/step_digest.rs", (157, 329))
        + source("docs/acpx-modal-opening-screen.md", (1, 62)),
        rf"""
This implements the reviewed opening-screen preview and replaces the old
packet 4 design assignment. The ledger delta landed in 2bf86ead. The ledger
excerpts include the real InlinePreviewLine and all three preview methods.
Own only {APP_MODAL}: preview state, selected
preview evidence, Ledger-mode rendering and input, help and relevant tests.
Keep Flows as the initial view. Do not edit ledger.rs, detail.rs or Run/Step
behavior; the ledger supplies the shared interface below. No new landing mode.
Do not edit row_extra or its tests owned by packet 2; attach the new code to
anchors in the preview/input/render regions. The ledger packet adds no APP_MODAL
imports; it uses qualified paths for new helpers there. If a shared function is
edited, leave its non-Ledger arms intact. Packet 3b is already landed: preserve
its Run detail focus, copy and Esc behavior, along with the Step inspector's
landed navigation. Do not reset either view's independent focus state.

Replace the current ledger DetailPanel render with one compact, read-only
preview built from the existing selected-run bundle cache. Reuse recorded
status and fields; a waiting group shows its label, count and Space hint,
never a member's question/choices. A finished group previews the representative
and identifies it as such; obtain that indicator via the ledger interface.
An individual wait shows its saved question and choices as plain evidence when
present, with no pick shortcuts or answer action. A native ACPX run with a
recorded continuation answer shows that answer as history, not a request for
input. Leave PIW answer state to packet 5. Running shows the known current step.
Failed shows the failed attempt, available exit status and a short diagnostic
using existing step evidence; prefer a complete original diagnostic line to
a rewritten or summarized copy payload. Completed shows a short recorded
result, without raw structured wrappers; cancellations stay cancellations.
Use actual ordered Step attempts for the path and do not show unrun nodes.
State missing question or diagnostic plainly. Do not read artifacts on every
render, add new fetches, or widen bundle/cache limits. Keep preview identity
separate from DetailPanel; clear/clamp the cursor and range on selection,
refresh or mode changes so stale content cannot be copied.

At wide widths show the summary on the right; at narrow widths pass its
logical lines and selection to the ledger inline hook, with one visible copy
of the selected path (suppress standalone continuation when replaced). Use
the same logical lines for copy even when the screen wraps them. Tab/Shift+Tab
move between list and a nonempty preview with visible focus. When no preview
exists leave navigation usable. h/l or Left/Right from the list still switch
tabs. Agent Turns behavior stays as-is, including its existing Tab route.
Keep filter capture and help above preview input. When focused, j/k and
Up/Down move the line cursor, v starts/ends the range, y copies the exact
logical line/range, Y copies all preview lines, and Esc clears a selection
first then returns to the same list row. No render-only wraps, indentation,
ANSI or truncation in the copied payload. Use AcpxOutcome::Copy. List y keeps
packet 2 behavior. Route wants_esc accordingly, update displayed shortcuts
and help, and keep mouse wheel scrolling the pane under pointer without
mutating the unrelated run-detail panel. Enter from the list still opens the
selected run (after expanding a waiting group if necessary); Esc from Run
returns to the same row. No preview key can answer, launch, or cancel.

Tests: failed cargo_check with a multiline diagnostic, a waiting group and
individual question, running and finished summaries, unavailable evidence,
wide and narrow focus and wrapping, exact y/v/Y, Esc ordering, selection after
refresh/open/back, tab reachability and filter capture, empty/tiny layouts and
no workflow-control outcome from preview input. Coordinator validates the two
opening packets together and checks real clipboard paste and those views at
both widths before shipping; do not claim live verification.
""" + OPENING_PREVIEW_INTERFACE,
    ),
````

### `task-scripts/acpx-disclosure-slices.py` lines 489-573 of 650 (repository grok-build)
````
    task(
        "detail-focus",
        source(f"{MODAL}/detail.rs", (1, 260), (415, 445), (525, 740),
               (975, 995), (1220, 1275), (1365, 1380), (1436, 1500),
               (1725, 1835), (1975, 2058), (2477, 2540), (2622, 2713))
        + source(APP_MODAL, (1, 40), (78, 160), (199, 262), (377, 396),
                 (504, 558), (651, 694), (757, 864), (902, 917),
                 (1005, 1030), (1156, 1168), (1227, 1250), (1297, 1326))
        + source(f"{MODAL}/run.rs", (25, 45), (170, 215), (520, 545)),
        rf"""
Packet 3b. Ownership: {MODAL}/detail.rs (DetailPanel and its row building)
and, in {APP_MODAL}, only Run-mode routing: handle_key, handle_run_key,
wants_esc, open_run, active_shortcut_labels, the Mode::Run render branch,
RUN_KEYS, and their tests. Do not edit run.rs (attached read-only), the
ledger, the inspector, the Mode::Ledger preview branch or LEDGER_KEYS.

Goal, from the operator's friction log: in an open run he can Tab into the
detail pane of a failed stage, select the compiler-error line, copy it
exactly, and come back to the same stage.

Key contract, shared with later inspector and Agent Turns packets:
- Tab and Shift+Tab (KeyCode::Tab, KeyCode::BackTab) move focus between the
  stage tree and the detail pane, both directions. Only when the detail pane
  is drawn (RunViewState::detail_area() is Some) and the run view is not
  capturing keys (captures_keys()); otherwise Tab keeps doing nothing.
- With the detail pane focused: j/k and Up/Down move a line cursor by one row
  and keep it visible (scroll follows); PageUp/PageDown move by a page; v starts
  or ends a visual line range anchored at the cursor; y copies the cursor's
  copy unit, or every unit the range touches; Y copies the whole pane. Copies
  return AcpxOutcome::Copy(text), so the existing report_copy notice applies.
- Esc with the pane focused: first ends visual mode, then returns focus to the
  tree. Esc with the tree focused keeps leaving the run, as now.
- With the tree focused every current key keeps its meaning: v graph toggle,
  n noise toggle, y stage-output copy, J/K/D/U scrolling the detail pane, Space, Enter, r.
- With the pane focused, keys the pane does not use (r, [, ], F5, 1-9, c, !,
  n, Enter, ?) go to the run view exactly as before.
- Focus is shown by the cursor row: bg_highlight across the pane width, and
  the range rows in the same style while visual mode is on. Nothing is
  highlighted while the tree has focus. The footer shows the pane's keys
  while it has focus (e.g. "j/k line", "v range", "y copy", "Y all",
  "Esc tree"), and RUN_KEYS gains rows for Tab and the pane keys.
- Changing the selected stage (a new DetailTarget) moves the cursor to the
  first row and ends visual mode. Leaving the run (RunOutcome::Back) and
  open_run reset focus to the tree, so the Ledger preview never shows a
  cursor.

Copy units. The pane stores pre-wrapped rows, and wrap() drops the spaces it
breaks at, so copy text cannot be rebuilt from the rows. Record it where rows
are made: replace the row vector with a small module-private type (for
example `Rows`) that derefs to Vec<Line<'static>> so existing `out.push`,
`out.extend` and `.len()` keep working, and that also records, for rows
produced by wrapping one source line, the exact source line they copy as.
- Every row is in exactly one copy unit. A row pushed directly copies as its
  own visible text with trailing spaces trimmed. Rows from push_wrapped and
  push_wrapped_capped copy as the source line (each line of the text, split
  on newlines) whose wrapping produced them, with no indentation, prefix span
  or break added; a capped unit still copies its whole source line. The
  string-value loop in append_value_lines (the `wrap(s, body_w)` loop) does
  the same, copying the value's line without its indent span. Other direct
  wrap() loops may stay row-by-row.
- A range copies each touched unit once, in order, joined with newlines. Y
  copies every unit. Copies are plain text: no styles, no section-rule
  dashes or scrollbar characters added.
- Change the signatures of the helpers that take `&mut Vec<Line<'static>>`
  and of the builders that create the row vector, including
  format_value_lines, to the new type. Where rows built separately are added
  to the main rows (the `out.extend(...)` of value lines), keep their units,
  e.g. with an append method that offsets them; a plain Vec<Line> extended in
  copies row by row. No function is deleted or renamed; build_lines may
  return the new type.
- Cache: units are rebuilt with the rows under the existing CacheKey; no new
  reads, and nothing per frame beyond drawing.

Tests, in the existing styles: Tab then Shift+Tab move focus and back; Tab
does nothing without a detail area; with the pane focused j/k move the cursor
and v, j, y copy a two-unit range; y on the second row of a wrapped failure
line returns the whole source line exactly, e.g. a 70-character path that wraps
at width 30 copies as the original line with no added space or newline; Y
copies all units; Esc ends visual, then returns focus to the tree, then
leaves the run, landing on the same run in the list; with the tree focused y
still returns the stage output and v still toggles the graph; a new target resets
the cursor; the copied text contains no section-rule characters. Update the
wants_esc test only if its expectations change.
""",
    ),
````

=== TASK SPECIFICATION ===

Slice ID: packet-writer-agent-turn-colour

You write task packets for other one-shot workers. You do not implement the
task. A worker you never talk to will receive exactly: a fixed system note, the
source excerpts you list, and the task text you write. It has no tools and
cannot ask questions. The attached examples in task-scripts/acpx-disclosure-slices.py (acpx-opening-preview,
detail-focus) are packets that were dispatched and landed; match their shape.
The objective for your packet is in objective.md. repo-map.md gives every
item, tests included, with its line number. mentions.md lists every line that
mentions the code this change touches.

Write the packet for the change in objective.md. The worker will return an
exact old/new edit list; the harness adds the edit-list format and the return
block to your task text automatically, so do not write them.

Your task text must contain, as the examples do:
- Ownership: the files, and the exact functions, structs, constants and tests the
  worker may edit; what it must not edit and why.
- Goal in the operator's terms, with the acceptance sentence.
- The behaviour contract in exact terms: how a turn's workflow is found, the
  palette in order, the hash written out, which cell takes the colour, and what
  a turn without a workflow looks like. Give one worked example: two workflow
  names and the palette entry each one maps to.
- Representation guidance only where the code forces a choice, naming the real
  functions and types to call or change.
- Tests: the new tests in the existing styles, and each existing test that
  changes, by name, with what its assertion becomes.
- Anything the worker would otherwise have to guess, stated once.

Your source list is the evidence the worker will see. Every OLD block the worker
quotes must come from it. List ranges as one entry per line in the form
`grok:<repo-relative path>#L<start>-<end>`. Each range must start at an item's
first line (include its doc comment) and end at the line before the next item
in the map, so whole functions, structs and tests are included. Include every
item the worker must replace, every anchor it inserts beside, the read-only
helpers it must call, and every test it must change. Each range is at most
32 KB. Keep the list as small as the task allows.

If something the worker needs is not in the map or the excerpts, do not guess:
put it under QUESTIONS.

Return exactly the file block below. The markdown has five sections in this order:
- `SLICE_ID:` one line, kebab-case.
- `SOURCE_RANGES:` the entries, one per line, nothing else.
- `SPEC:` the complete task text for the worker.
- `RANGE_NOTES:` one line per range saying which items it covers and why.
- `QUESTIONS:` open questions for the coordinator, or `none`.

Return exactly:
=== FILE: task-scripts/acpx-disclosure-review/packetgen-v2/agent-turn-colour.packet.md ===
```markdown
<complete packet file>
```
