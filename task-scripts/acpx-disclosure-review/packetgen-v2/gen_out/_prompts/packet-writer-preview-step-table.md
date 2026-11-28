Use only the supplied packet. Do not use tools, read or write files,
run commands, or dispatch other agents. Return exactly one file block with the
specified path and fence language. Treat the attached excerpts as evidence;
lines outside the excerpts are not available to you. Do not invent function
names, line numbers or files that the repository map and excerpts do not show.

=== REPOSITORY CONTEXT (18 excerpts) ===

### `task-scripts/acpx-disclosure-review/packetgen-v2/_bundle/objective.md` (repository grok-build, complete file)
````
# Objective: the run preview shows executed steps as a table

You are writing the task packet (not the implementation) for the change below. Facts as of 04f8c309 on main.

## What the operator said (2026-11-28, verbatim, about the /acpx opening screen)

> So Flows should be renamed Runs, but then organize it by a scrollable list where it is ONE workflow per section, each section is up to 8 lines, it provides all the metadata for that workflow run, and hitting enter gives more details
>
> The key point is providing nested infomation, indented, you know
>
> The previews should replace the executed path with a much longer table that is neatly organized rather than a scattered dense path
>
> then for agent turns, I think its fine as is but color code each workflow to give some visual distinction

Your packet covers only the third paragraph: the preview's executed path becomes a table. The rename, the sectioned list and the Agent Turns colours are separate packets, written later. Do not include them.

## The table the operator was shown and did not change

```
  #  step            result
  1  cargo_check     ✗ failed
  2  repair_compile  ✓
  3  cargo_check     ✓
```

He was also offered a duration or agent column and has not answered.

## What the code shows

- The preview is a list of `PreviewLine` values built by `build_run_preview_lines` in views/acpx_modal.rs. Its last section is the heading line "Executed path" followed by one Body line from `executed_path_line`, which joins every executed attempt as "<glyph> <node_id>" with " → ". On a run with many attempts that single line wraps into several rows of mixed glyphs and names; this is the "scattered dense path".
- The same lines are shown in two places. In a pane at least `PREVIEW_MIN_WIDTH` (120) columns wide they render in the side preview (`LedgerPreviewState::render`), which wraps each line by character with `wrap_display_line` and keeps runs of spaces. In a narrower pane they are handed to the ledger as `InlinePreviewLine` values and drawn under the selected row by `LedgerState::preview_continuation_lines` in views/acpx_modal/ledger.rs, which wraps each line with `wrap_words`. `wrap_words` splits on whitespace and rejoins with single spaces, so any column padding inside a preview line is lost in the narrow pane. The operator's pane is the narrow one.
- Each preview line is one unit for the cursor, the visual range and linewise copy (packet 3b's contract, reused by the preview). One table row per line means `y` copies one row.
- Each executed attempt is a `bundle::Step` in `run.steps`, in executed order, with `node_id`, `kind`, `started_ms`, `finished_ms`, `duration_ms()` and `agent_name`. The preview already takes the shown result from `step_digest::effective_outcome(step)`. `bundle::fmt_duration` formats a duration.
- Two tests in views/acpx_modal.rs assert the arrow-joined text (the lines containing `"✓ prepare → ✗ cargo_check"` and `"✗ check → ✓ check → ✓ ship"`). Tests near the end of views/acpx_modal/ledger.rs build `InlinePreviewLine` values directly, one with the text "✓ plan → ✓ cargo_check".
- views/acpx_modal/ledger.rs has its own `format_executed_path`, used by the list rows. It belongs to the sectioned-list packet and is not part of this one.

## Decisions made for the writer (the coordinator's picks; the operator may overrule each)

1. One table row per executed attempt, in executed order, one preview line per row, under one heading line. No cap on the number of rows; the preview already scrolls.
2. Columns, left to right: attempt number, step name (`node_id`), result (the existing glyph, then the outcome's word when the attempt did not succeed), duration, and the agent name when the step recorded one. Columns are padded to the widest cell by display width.
3. The table must stay aligned in the narrow inline preview as well as the wide side preview. Whatever the worker changes in the ledger to achieve that must leave the wrapping of every non-preview continuation line as it is.
4. A run with no executed steps keeps the existing "No steps executed yet" line.

## Rules for this packet, from the earlier runs

- Every existing test that asserts text this change removes, or that exercises behaviour this change alters, is in your source list, whole, so the worker edits it instead of leaving it to the coordinator.
- Where the objective and the code settle a choice, state the choice. Do not write alternatives ("X or Y") in the task text. A choice they do not settle goes under QUESTIONS.

````

### `task-scripts/acpx-disclosure-review/packetgen-v2/_bundle/repo-map.md` (repository grok-build, complete file)
````
# Repository map (line numbers at HEAD 04f8c309)

File sizes in lines:
    3888   views/acpx_modal.rs
    4814   views/acpx_modal/ledger.rs
    1935   acpx/bundle.rs
    1216   acpx/step_digest.rs
   11853 total

## views/acpx_modal.rs: every item, tests included (line: text)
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

## views/acpx_modal/ledger.rs: every item, tests included (line: text)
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

## acpx/bundle.rs: items up to the tests (line: text)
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

## Every line that mentions the executed path, the two wrap helpers or the inline preview (file:line: text)
  views/acpx_modal.rs:1140:                    state.ledger.set_inline_preview(None);
  views/acpx_modal.rs:1162:                        .set_inline_preview(Some(state.ledger_preview.inline_lines()));
  views/acpx_modal.rs:1165:                    state.ledger.set_inline_preview(None);
  views/acpx_modal.rs:1477:    fn inline_lines(&self) -> Vec<self::ledger::InlinePreviewLine> {
  views/acpx_modal.rs:1482:            .map(|(idx, line)| self::ledger::InlinePreviewLine {
  views/acpx_modal.rs:1527:            for (wrap_idx, chunk) in wrap_display_line(&line.text, text_width)
  views/acpx_modal.rs:1632:fn wrap_display_line(text: &str, max_width: usize) -> Vec<String> {
  views/acpx_modal.rs:1868:    lines.push(PreviewLine::new(PreviewLineKind::Section, "Executed path"));
  views/acpx_modal.rs:1869:    if let Some(path) = executed_path_line(run) {
  views/acpx_modal.rs:2166:fn executed_path_line(run: &Run) -> Option<String> {
  views/acpx_modal.rs:2179:    Some(parts.join(" → "))
  views/acpx_modal.rs:2229:    ("← / → , [ / ]", "Previous / next step in run"),
  views/acpx_modal.rs:3039:                assert!(all.contains("✓ prepare → ✗ cargo_check"));
  views/acpx_modal.rs:3384:        assert!(fin_text.contains("✗ check → ✓ check → ✓ ship"));
  views/acpx_modal/ledger.rs:44:pub(super) struct InlinePreviewLine {
  views/acpx_modal/ledger.rs:255:    inline_preview: Option<Vec<InlinePreviewLine>>,
  views/acpx_modal/ledger.rs:407:    pub(super) fn set_inline_preview(&mut self, lines: Option<Vec<InlinePreviewLine>>) {
  views/acpx_modal/ledger.rs:986:    fn preview_continuation_lines(
  views/acpx_modal/ledger.rs:989:        lines: &[InlinePreviewLine],
  views/acpx_modal/ledger.rs:1008:                wrap_words(&line.text, wrap_w)
  views/acpx_modal/ledger.rs:1039:        self.preview_continuation_lines(indent, preview_lines)
  views/acpx_modal/ledger.rs:1060:            return self.preview_continuation_lines(indent, preview_lines);
  views/acpx_modal/ledger.rs:1075:            let path = format_executed_path(extra.and_then(|e| e.executed.as_deref()));
  views/acpx_modal/ledger.rs:1079:                for line in wrap_words(&path, wrap_w) {
  views/acpx_modal/ledger.rs:2112:        let path = format_executed_path(extra.and_then(|e| e.executed.as_deref()));
  views/acpx_modal/ledger.rs:2300:        let executed_path = format_executed_path(extra.and_then(|e| e.executed.as_deref()));
  views/acpx_modal/ledger.rs:2606:            lines.extend(wrap_words(&raw_state_text, wrap_w));
  views/acpx_modal/ledger.rs:2613:            let lines = wrap_words(&raw_state_text, state_w);
  views/acpx_modal/ledger.rs:2978:fn wrap_words(text: &str, max_w: usize) -> Vec<String> {
  views/acpx_modal/ledger.rs:3108:fn format_executed_path(executed: Option<&[(String, Outcome)]>) -> String {
  views/acpx_modal/ledger.rs:3119:        .join(" → ")
  views/acpx_modal/ledger.rs:4185:            retry_line.contains("✓ cargo_check → ✗ repair_compile → ✓ cargo_check"),
  views/acpx_modal/ledger.rs:4739:        state.set_inline_preview(Some(vec![
  views/acpx_modal/ledger.rs:4740:            InlinePreviewLine {
  views/acpx_modal/ledger.rs:4745:            InlinePreviewLine {
  views/acpx_modal/ledger.rs:4750:            InlinePreviewLine {
  views/acpx_modal/ledger.rs:4751:                text: "✓ plan → ✓ cargo_check".to_string(),
  views/acpx_modal/ledger.rs:4771:        let mut tall: Vec<InlinePreviewLine> = (0..12)
  views/acpx_modal/ledger.rs:4772:            .map(|i| InlinePreviewLine {
  views/acpx_modal/ledger.rs:4778:        state.set_inline_preview(Some(tall.clone()));
  views/acpx_modal/ledger.rs:4787:        state.set_inline_preview(Some(tall));
  views/acpx_modal/ledger.rs:4800:        g_state.set_inline_preview(Some(vec![InlinePreviewLine {

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 1128-1170 of 3889 (repository grok-build)
````
    let now = now_ms();

    state.detail_rect = None;
    if state.help_open {
        render_help_overlay(buf, content, state.mode, &theme);
    } else {
        match state.mode {
            Mode::Ledger => {
                let has_flows_preview = state.ledger.tab() == self::ledger::LedgerTab::Flows
                    && state.ledger_preview.has_content();
                if has_flows_preview && content.width >= PREVIEW_MIN_WIDTH {
                    // Wide Flows: list on the left, compact read-only preview on the right.
                    state.ledger.set_inline_preview(None);
                    let list_w = (content.width * 9 / 20).clamp(56, 110);
                    let list = Rect::new(content.x, content.y, list_w, content.height);
                    let right_w = content.width.saturating_sub(list_w + 2);
                    let right = Rect::new(content.x + list_w + 2, content.y, right_w, content.height);
                    state.ledger.render(buf, list, &theme, now);
                    let rule_color = if state.ledger_preview.is_focused() {
                        theme.warning
                    } else {
                        theme.gray_dim
                    };
                    let rule = Style::default().fg(rule_color);
                    for y in content.y..content.y + content.height {
                        buf.set_stringn(content.x + list_w, y, "│", 1, rule);
                    }
                    state.ledger_preview.render(buf, right, &theme);
                    state.detail_rect = Some(right);
                } else if has_flows_preview {
                    // Narrow Flows: pass unwrapped logical lines to the ledger inline hook so
                    // the path and question render once and stay focusable/copyable.
                    state
                        .ledger
                        .set_inline_preview(Some(state.ledger_preview.inline_lines()));
                    state.ledger.render(buf, content, &theme, now);
                } else {
                    state.ledger.set_inline_preview(None);
                    state.ledger.render(buf, content, &theme, now);
                }
            }
            Mode::Run => {
                if let Some(rv) = state.run_view.as_mut() {
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 1246-1271 of 3889 (repository grok-build)
````
enum PreviewLineKind {
    Title,
    Badge,
    Section,
    Body,
    Diagnostic,
    Muted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PreviewLine {
    text: String,
    kind: PreviewLineKind,
}

impl PreviewLine {
    fn new(kind: PreviewLineKind, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind,
        }
    }
}

/// Compact read-only preview state for the opening Flows ledger screen.
/// Owns logical unwrapped lines for copy and independent cursor/range/scroll state.
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 1477-1655 of 3889 (repository grok-build)
````
    fn inline_lines(&self) -> Vec<self::ledger::InlinePreviewLine> {
        let range = self.selected_range();
        self.lines
            .iter()
            .enumerate()
            .map(|(idx, line)| self::ledger::InlinePreviewLine {
                text: line.text.clone(),
                cursor: self.focused && idx == self.cursor,
                selected: self.focused
                    && range.is_some_and(|(lo, hi)| idx >= lo && idx <= hi),
            })
            .collect()
    }

    fn render(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        if area.width == 0 || area.height == 0 {
            return;
        }

        let header_style = if self.focused {
            Style::default()
                .fg(theme.warning)
                .bg(theme.bg_base)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.gray_dim).bg(theme.bg_base)
        };
        let header_text = if self.focused {
            if self.visual_anchor.is_some() {
                "PREVIEW · focused · visual"
            } else {
                "PREVIEW · focused"
            }
        } else {
            "PREVIEW · Tab to focus"
        };
        let header = truncate_str(header_text, area.width as usize);
        buf.set_stringn(area.x, area.y, header, area.width as usize, header_style);

        let body_height = area.height.saturating_sub(1) as usize;
        if body_height == 0 {
            self.last_viewport_height = 0;
            self.max_scroll = 0;
            return;
        }
        self.last_viewport_height = body_height;

        let text_width = (area.width as usize).saturating_sub(2).max(1);
        let mut display_rows: Vec<(usize, bool, String)> = Vec::new();
        for (logical_idx, line) in self.lines.iter().enumerate() {
            for (wrap_idx, chunk) in wrap_display_line(&line.text, text_width)
                .into_iter()
                .enumerate()
            {
                display_rows.push((logical_idx, wrap_idx == 0, chunk));
            }
        }

        let total_rows = display_rows.len();
        self.max_scroll = total_rows.saturating_sub(body_height);
        if self.focused {
            let mut cursor_first = None;
            let mut cursor_last = None;
            for (row_idx, (logical_idx, _, _)) in display_rows.iter().enumerate() {
                if *logical_idx == self.cursor {
                    if cursor_first.is_none() {
                        cursor_first = Some(row_idx);
                    }
                    cursor_last = Some(row_idx);
                }
            }
            if let (Some(first), Some(last)) = (cursor_first, cursor_last) {
                if first < self.scroll {
                    self.scroll = first;
                } else if last >= self.scroll + body_height {
                    self.scroll = last.saturating_add(1).saturating_sub(body_height);
                }
            }
        }
        self.scroll = self.scroll.min(self.max_scroll);

        let range = self.selected_range();
        let blank_style = Style::default().fg(theme.text_primary).bg(theme.bg_base);
        for row_offset in 0..body_height {
            let y = area.y + 1 + row_offset as u16;
            let Some((logical_idx, is_first, text)) = display_rows.get(self.scroll + row_offset)
            else {
                buf.set_stringn(
                    area.x,
                    y,
                    " ".repeat(area.width as usize),
                    area.width as usize,
                    blank_style,
                );
                continue;
            };
            let is_cursor = self.focused && *logical_idx == self.cursor;
            let is_selected = self.focused
                && range.is_some_and(|(lo, hi)| *logical_idx >= lo && *logical_idx <= hi);
            let kind = self
                .lines
                .get(*logical_idx)
                .map_or(PreviewLineKind::Body, |line| line.kind);

            let mut line_style = match kind {
                PreviewLineKind::Title => Style::default()
                    .fg(theme.text_primary)
                    .bg(theme.bg_base)
                    .add_modifier(Modifier::BOLD),
                PreviewLineKind::Badge => Style::default().fg(theme.warning).bg(theme.bg_base),
                PreviewLineKind::Section => Style::default()
                    .fg(theme.gray_dim)
                    .bg(theme.bg_base)
                    .add_modifier(Modifier::BOLD),
                PreviewLineKind::Body => Style::default().fg(theme.text_primary).bg(theme.bg_base),
                PreviewLineKind::Diagnostic => Style::default().fg(theme.warning).bg(theme.bg_base),
                PreviewLineKind::Muted => Style::default().fg(theme.gray).bg(theme.bg_base),
            };
            if is_cursor || is_selected {
                line_style = line_style.add_modifier(Modifier::REVERSED);
            }

            let gutter = if is_cursor && *is_first {
                "▸ "
            } else if is_selected {
                "▎ "
            } else {
                "  "
            };
            let gutter_style = if is_cursor || is_selected {
                Style::default()
                    .fg(theme.warning)
                    .bg(theme.bg_base)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.gray_dim).bg(theme.bg_base)
            };

            let gutter_w = area.width.min(2);
            buf.set_stringn(area.x, y, gutter, gutter_w as usize, gutter_style);
            if area.width > 2 {
                let text_x = area.x + 2;
                let avail = (area.width - 2) as usize;
                buf.set_stringn(text_x, y, text, avail, line_style);
                let drawn = text.width().min(avail);
                if drawn < avail {
                    let pad_x = text_x + drawn as u16;
                    let pad_w = avail - drawn;
                    buf.set_stringn(pad_x, y, " ".repeat(pad_w), pad_w, line_style);
                }
            }
        }
    }
}

fn wrap_display_line(text: &str, max_width: usize) -> Vec<String> {
    if max_width == 0 || text.is_empty() {
        return vec![String::new()];
    }
    let mut out = Vec::new();
    let mut current = String::new();
    let mut cur_w = 0usize;
    for ch in text.chars() {
        let mut utf8 = [0u8; 4];
        let ch_str = ch.encode_utf8(&mut utf8);
        let w = ch_str.width();
        if cur_w > 0 && cur_w + w > max_width {
            out.push(std::mem::take(&mut current));
            cur_w = 0;
        }
        current.push(ch);
        cur_w += w;
    }
    if !current.is_empty() || out.is_empty() {
        out.push(current);
    }
    out
}

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 1672-1880 of 3889 (repository grok-build)
````
fn build_run_preview_lines(
    summary: &RunSummary,
    run: Option<&Run>,
    finished_group: bool,
    answered: Option<&str>,
    stalled: bool,
    extra_question: Option<&str>,
) -> Vec<PreviewLine> {
    let title = if !summary.title.trim().is_empty() {
        summary.title.trim()
    } else {
        summary.flow_name.trim()
    };

    let cancelled = run.is_some_and(is_run_cancelled);

    let status_label = if let Some(choice) = answered {
        format!("Answered: {choice}")
    } else if cancelled {
        "Cancelled".to_string()
    } else {
        match summary.status {
            bundle::RunStatus::Waiting => "Waiting for input".to_string(),
            bundle::RunStatus::Running => {
                if stalled {
                    "Running (stalled)".to_string()
                } else {
                    "Running".to_string()
                }
            }
            bundle::RunStatus::Completed => "Completed".to_string(),
            bundle::RunStatus::Failed => "Failed".to_string(),
            bundle::RunStatus::TimedOut => "Timed out".to_string(),
            bundle::RunStatus::Unknown => "Unknown".to_string(),
        }
    };

    let mut lines = vec![PreviewLine::new(
        PreviewLineKind::Title,
        format!("{title} · {status_label}"),
    )];
    if finished_group {
        lines.push(PreviewLine::new(
            PreviewLineKind::Badge,
            "Latest run in finished group (Space to expand)",
        ));
    }

    let Some(run) = run else {
        lines.push(PreviewLine::new(
            PreviewLineKind::Muted,
            "Run details unavailable on disk.",
        ));
        return lines;
    };

    if let Some(choice) = answered {
        lines.push(PreviewLine::new(
            PreviewLineKind::Body,
            format!("Recorded answer: {choice}"),
        ));
        lines.push(PreviewLine::new(
            PreviewLineKind::Muted,
            "Continuation recorded; no input requested.",
        ));
    } else if cancelled {
        if let Some(step) = run.steps.iter().rev().find(|s| {
            crate::acpx::step_digest::effective_outcome(s) == bundle::Outcome::Cancelled
        }) {
            lines.push(PreviewLine::new(
                PreviewLineKind::Body,
                format!("Cancelled at {}", step.attempt_id),
            ));
            for diag in step_diagnostic_lines(step) {
                lines.push(PreviewLine::new(PreviewLineKind::Diagnostic, diag));
            }
        } else {
            lines.push(PreviewLine::new(
                PreviewLineKind::Body,
                "Run was cancelled.",
            ));
        }
    } else {
        match run.summary.status {
            bundle::RunStatus::Waiting => {
                if let Some(question) = waiting_step_question(run, extra_question) {
                    let q_lines = non_empty_trimmed_lines(&question, 4);
                    if let Some((first, rest)) = q_lines.split_first() {
                        lines.push(PreviewLine::new(
                            PreviewLineKind::Body,
                            format!("Question: {first}"),
                        ));
                        for cont in rest {
                            lines.push(PreviewLine::new(PreviewLineKind::Body, cont.clone()));
                        }
                    } else {
                        lines.push(PreviewLine::new(
                            PreviewLineKind::Muted,
                            "Question: no saved gate question recorded",
                        ));
                    }
                } else {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Question: no saved gate question recorded",
                    ));
                }

                let choices = bundle::gate_choices(run);
                if choices.is_empty() {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Choices: none recorded",
                    ));
                } else {
                    let labels: Vec<&str> = choices.iter().map(|(label, _)| label.as_str()).collect();
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Body,
                        format!("Choices: {}", labels.join(", ")),
                    ));
                }
            }
            bundle::RunStatus::Running => {
                if let Some(node) = run
                    .summary
                    .current_node
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Body,
                        format!("Current step: {node}"),
                    ));
                } else if let Some(last) = run.steps.last() {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Body,
                        format!("Latest step: {}", last.node_id),
                    ));
                } else {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Current step: not yet recorded",
                    ));
                }
                if stalled {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Badge,
                        "Stalled: no recent progress recorded",
                    ));
                }
                if let Some(detail) = run
                    .summary
                    .status_detail
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    lines.push(PreviewLine::new(PreviewLineKind::Muted, detail));
                }
            }
            bundle::RunStatus::Failed | bundle::RunStatus::TimedOut => {
                append_failure_evidence(&mut lines, run);
            }
            bundle::RunStatus::Completed => {
                let result_lines = completed_result_lines(run);
                if result_lines.is_empty() {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Result: no saved result recorded",
                    ));
                } else {
                    lines.push(PreviewLine::new(PreviewLineKind::Section, "Result"));
                    for line in result_lines {
                        lines.push(PreviewLine::new(PreviewLineKind::Body, line));
                    }
                }
            }
            bundle::RunStatus::Unknown => {
                if let Some(detail) = run
                    .summary
                    .status_detail
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    lines.push(PreviewLine::new(PreviewLineKind::Body, detail));
                } else {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "No status evidence recorded.",
                    ));
                }
            }
        }
    }

    lines.push(PreviewLine::new(PreviewLineKind::Section, "Executed path"));
    if let Some(path) = executed_path_line(run) {
        lines.push(PreviewLine::new(PreviewLineKind::Body, path));
    } else {
        lines.push(PreviewLine::new(
            PreviewLineKind::Muted,
            "No steps executed yet",
        ));
    }

    lines
}

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 2166-2181 of 3889 (repository grok-build)
````
fn executed_path_line(run: &Run) -> Option<String> {
    if run.steps.is_empty() {
        return None;
    }
    let parts: Vec<String> = run
        .steps
        .iter()
        .map(|step| {
            let outcome = crate::acpx::step_digest::effective_outcome(step);
            let glyph = bundle::NodeState::Done(outcome).glyph();
            format!("{glyph} {}", step.node_id)
        })
        .collect();
    Some(parts.join(" → "))
}

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 42-48 of 4815 (repository grok-build)
````
/// One logical line supplied by the modal for narrow inline preview rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InlinePreviewLine {
    pub(super) text: String,
    pub(super) cursor: bool,
    pub(super) selected: bool,
}
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 986-1086 of 4815 (repository grok-build)
````
    fn preview_continuation_lines(
        &self,
        indent: usize,
        lines: &[InlinePreviewLine],
    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
        if self.last_render_width == 0 {
            return Vec::new();
        }
        let marker_w = 2;
        let wrap_w = self
            .last_render_width
            .saturating_sub(indent + marker_w)
            .max(1);
        let mut out = Vec::new();
        for line in lines {
            let style = ContinuationStyle::Preview {
                cursor: line.cursor,
                selected: line.selected,
            };
            let wrapped = if line.text.trim().is_empty() {
                vec![String::new()]
            } else {
                wrap_words(&line.text, wrap_w)
            };
            for (i, seg) in wrapped.into_iter().enumerate() {
                let prefix = if i == 0 && line.cursor {
                    "▸ "
                } else if line.selected {
                    "▎ "
                } else {
                    "  "
                };
                out.push((indent, prefix, seg, style));
            }
        }
        out
    }

    fn continuation_lines_for_waiting_group(
        &self,
        key: &WaitingGroupKey,
    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
        let is_selected = matches!(
            self.flow_selection,
            Some(FlowSelection::WaitingGroup(ref sel_key)) if sel_key == key
        );
        if !is_selected {
            return Vec::new();
        }
        let Some(ref preview_lines) = self.inline_preview else {
            return Vec::new();
        };
        let indent = RunStatus::Waiting.glyph().width() + 1;
        self.preview_continuation_lines(indent, preview_lines)
    }

    fn continuation_lines_for(
        &self,
        idx: usize,
        is_child: bool,
        now_ms: i64,
    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
        let Some(run) = self.runs.get(idx) else {
            return Vec::new();
        };
        let is_selected = matches!(
            self.flow_selection,
            Some(FlowSelection::Run(ref id)) if id == &run.run_id
        );
        if !is_selected {
            return Vec::new();
        }
        if let Some(ref preview_lines) = self.inline_preview {
            let indent = (if is_child { 2 } else { 0 }) + run.status.glyph().width() + 1;
            return self.preview_continuation_lines(indent, preview_lines);
        }
        let mut out = Vec::new();
        if run.status == RunStatus::Waiting && !self.is_answered(run) {
            let (_, indent, lines) =
                self.flow_question_lines(run, self.last_render_width, now_ms);
            out.extend(
                lines
                    .into_iter()
                    .skip(1)
                    .map(|t| (indent, "", t, ContinuationStyle::Warning)),
            );
        }
        if !self.can_show_inline_path(run, self.last_render_width, now_ms) {
            let extra = self.extras.get(&run.run_id);
            let path = format_executed_path(extra.and_then(|e| e.executed.as_deref()));
            if !path.is_empty() && self.last_render_width > 0 {
                let indent = (if is_child { 2 } else { 0 }) + run.status.glyph().width() + 1;
                let wrap_w = self.last_render_width.saturating_sub(indent).max(1);
                for line in wrap_words(&path, wrap_w) {
                    out.push((indent, "", line, ContinuationStyle::Muted));
                }
            }
        }
        out
    }

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 2978-3029 of 4815 (repository grok-build)
````
fn wrap_words(text: &str, max_w: usize) -> Vec<String> {
    let max_w = max_w.max(1);
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0;
    for word in text.split_whitespace() {
        let ww = word.width();
        if cur.is_empty() {
            if ww <= max_w {
                cur.push_str(word);
                cur_w = ww;
            } else {
                for ch in word.chars() {
                    let cw = ch.to_string().width();
                    if cur_w + cw > max_w && !cur.is_empty() {
                        lines.push(std::mem::take(&mut cur));
                        cur_w = 0;
                    }
                    cur.push(ch);
                    cur_w += cw;
                }
            }
        } else if cur_w + 1 + ww <= max_w {
            cur.push(' ');
            cur.push_str(word);
            cur_w += 1 + ww;
        } else {
            lines.push(std::mem::take(&mut cur));
            cur.clear();
            cur_w = 0;
            if ww <= max_w {
                cur.push_str(word);
                cur_w = ww;
            } else {
                for ch in word.chars() {
                    let cw = ch.to_string().width();
                    if cur_w + cw > max_w && !cur.is_empty() {
                        lines.push(std::mem::take(&mut cur));
                        cur_w = 0;
                    }
                    cur.push(ch);
                    cur_w += cw;
                }
            }
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 4718-4814 of 4815 (repository grok-build)
````
    fn inline_preview_replaces_question_and_path_renders_cursor_wrapping_and_scrolls() {
        let mut state = LedgerState::new();
        let wait = make_named_run("r-wait", "ship", "Ship Gate", RunStatus::Waiting, 1_000, 2_000);
        let mut extras = HashMap::new();
        extras.insert(
            "r-wait".to_string(),
            RowExtra {
                rail: vec![NodeState::Done(Outcome::Ok), NodeState::Waiting],
                executed: Some(vec![
                    ("plan".to_string(), Outcome::Ok),
                    ("cargo_check".to_string(), Outcome::Ok),
                ]),
                question: Some("Ship to prod now?".to_string()),
                ..RowExtra::default()
            },
        );
        state.set_extras(extras);
        state.set_runs(vec![wait]);

        // Supply inline preview with question, path, focused wrapped cursor line, and selected line.
        let long_cursor = "Diagnostic line alpha beta gamma delta epsilon zeta eta theta iota kappa";
        state.set_inline_preview(Some(vec![
            InlinePreviewLine {
                text: "Ship to prod now?".to_string(),
                cursor: false,
                selected: false,
            },
            InlinePreviewLine {
                text: long_cursor.to_string(),
                cursor: true,
                selected: false,
            },
            InlinePreviewLine {
                text: "✓ plan → ✓ cargo_check".to_string(),
                cursor: false,
                selected: true,
            },
        ]));

        let mut buf = Buffer::empty(Rect::new(0, 0, 56, 14));
        let area = buf.area;
        state.render(&mut buf, area, &Theme::default(), 10_000);
        let text = all_text(&buf);
        // Question and executed path appear only once (not duplicated on the run row).
        assert_eq!(text.matches("Ship to prod now?").count(), 1, "{text}");
        assert_eq!(text.matches("cargo_check").count(), 1, "{text}");
        // Focused cursor marker and wrapped words are visible.
        assert!(text.contains("▸ Diagnostic"), "{text}");
        assert!(text.contains("kappa"), "{text}");
        assert!(text.contains("▎ ✓ plan"), "{text}");

        // Tall preview exceeding viewport scrolls focused cursor into view; clearing cursor
        // keeps the selected row reachable.
        let mut tall: Vec<InlinePreviewLine> = (0..12)
            .map(|i| InlinePreviewLine {
                text: format!("preview-line-{i:02}"),
                cursor: i == 11,
                selected: false,
            })
            .collect();
        state.set_inline_preview(Some(tall.clone()));
        let mut small_buf = Buffer::empty(Rect::new(0, 0, 60, 6));
        let small_area = small_buf.area;
        state.render(&mut small_buf, small_area, &Theme::default(), 10_000);
        let focused_text = all_text(&small_buf);
        assert!(focused_text.contains("▸ preview-line-11"), "{focused_text}");

        // Unfocus preview cursor -> selected row returns into view even though preview is tall.
        tall[11].cursor = false;
        state.set_inline_preview(Some(tall));
        let mut unfocused_buf = Buffer::empty(Rect::new(0, 0, 60, 6));
        state.render(&mut unfocused_buf, small_area, &Theme::default(), 10_000);
        let unfocused_text = all_text(&unfocused_buf);
        assert!(unfocused_text.contains("Ship Gate"), "{unfocused_text}");

        // Inline preview supplied for a selected waiting group renders below the group row
        // without resolving a member.
        let mut g_state = LedgerState::new();
        g_state.set_runs(vec![
            make_named_run("g1", "ship", "Ship 1", RunStatus::Waiting, 1_000, 1_000),
            make_named_run("g2", "ship", "Ship 2", RunStatus::Waiting, 2_000, 2_000),
        ]);
        g_state.set_inline_preview(Some(vec![InlinePreviewLine {
            text: "2 separate gates; Space reveals them".to_string(),
            cursor: true,
            selected: false,
        }]));
        let mut g_buf = Buffer::empty(Rect::new(0, 0, 72, 10));
        let g_area = g_buf.area;
        g_state.render(&mut g_buf, g_area, &Theme::default(), 10_000);
        let g_text = all_text(&g_buf);
        assert!(g_state.selected_run().is_none());
        assert_eq!(g_state.selected_waiting_group(), Some(("ship", 2)));
        assert!(g_text.contains("2 waiting"), "{g_text}");
        assert!(g_text.contains("▸ 2 separate gates; Space reveals them"), "{g_text}");
    }
}
````

### `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` lines 20-135 of 1936 (repository grok-build)
````
pub enum NodeKind {
    Acp,
    Action,
    Compute,
    Checkpoint,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Outcome {
    Ok,
    TimedOut,
    Failed,
    Cancelled,
    Unknown,
}

/// What a node looks like right now, derived from steps + live state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeState {
    NotRun,
    Running,
    Waiting,
    Done(Outcome),
}

impl RunStatus {
    pub fn from_str_tolerant(s: &str) -> Self {
        match s {
            "running" => Self::Running,
            "waiting" => Self::Waiting,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "timed_out" => Self::TimedOut,
            _ => Self::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::TimedOut => "timed_out",
            Self::Unknown => "unknown",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::Running => "●",
            Self::Waiting => "◐",
            Self::Completed => "✓",
            Self::Failed => "✗",
            Self::TimedOut => "✗",
            Self::Unknown => "○",
        }
    }

    pub fn is_live(self) -> bool {
        matches!(self, Self::Running)
    }
}

impl NodeKind {
    pub fn from_str_tolerant(s: &str) -> Self {
        match s {
            "acp" => Self::Acp,
            "action" => Self::Action,
            "compute" => Self::Compute,
            "checkpoint" => Self::Checkpoint,
            _ => Self::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Acp => "acp",
            Self::Action => "action",
            Self::Compute => "compute",
            Self::Checkpoint => "checkpoint",
            Self::Unknown => "?",
        }
    }
}

impl Outcome {
    pub fn from_str_tolerant(s: &str) -> Self {
        match s {
            "ok" => Self::Ok,
            "timed_out" => Self::TimedOut,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => Self::Unknown,
        }
    }
}

impl NodeState {
    pub fn glyph(self) -> &'static str {
        match self {
            Self::NotRun => "○",
            Self::Running => "●",
            Self::Waiting => "◐",
            Self::Done(Outcome::Ok) => "✓",
            Self::Done(Outcome::Failed) => "✗",
            Self::Done(Outcome::TimedOut) => "✗",
            Self::Done(Outcome::Cancelled) => "⊘",
            Self::Done(Outcome::Unknown) => "?",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
````

### `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` lines 161-185 of 1936 (repository grok-build)
````
pub struct Step {
    pub attempt_id: String,
    pub node_id: String,
    pub kind: NodeKind,
    pub outcome: Outcome,
    pub started_ms: i64,
    pub finished_ms: i64,
    pub prompt_text: Option<String>,
    pub raw_text: Option<String>,
    pub output: Value,
    pub error: Option<String>,
    pub agent_name: Option<String>,
    pub action: Option<ActionReceipt>,
    pub conversation: Option<Conversation>,
    pub stdout: Option<ArtifactRef>,
    pub stderr: Option<ArtifactRef>,
    pub output_artifact: Option<ArtifactRef>,
}

impl Step {
    pub fn duration_ms(&self) -> u64 {
        let diff = self.finished_ms.saturating_sub(self.started_ms);
        if diff <= 0 { 0 } else { diff as u64 }
    }
}
````

### `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` lines 590-614 of 1936 (repository grok-build)
````
pub fn fmt_duration(ms: u64) -> String {
    if ms < 1_000 {
        format!("{ms}ms")
    } else if ms < 60_000 {
        let tenths = (ms + 50) / 100;
        let secs = tenths / 10;
        let rem = tenths % 10;
        if secs >= 60 {
            let mins = secs / 60;
            let rem_secs = secs % 60;
            format!("{mins}m{rem_secs:02}s")
        } else {
            format!("{secs}.{rem}s")
        }
    } else if ms < 3_600_000 {
        let total_secs = ms / 1_000;
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        format!("{mins}m{secs:02}s")
    } else {
        let total_mins = ms / 60_000;
        let hours = total_mins / 60;
        let mins = total_mins % 60;
        format!("{hours}h{mins:02}m")
    }
````

### `crates/codegen/xai-grok-pager/src/acpx/step_digest.rs` lines 170-181 of 1217 (repository grok-build)
````
pub fn effective_outcome(step: &Step) -> Outcome {
    if step.outcome != Outcome::Ok {
        return step.outcome;
    }
    if non_zero_exit_code(step).is_some()
        || step.output.get("ok").and_then(Value::as_bool) == Some(false)
    {
        Outcome::Failed
    } else {
        Outcome::Ok
    }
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

Slice ID: packet-writer-preview-step-table

You write task packets for other one-shot workers. You do not implement the
task. A worker you never talk to will receive exactly: a fixed system note, the
source excerpts you list, and the task text you write. It has no tools and
cannot ask questions. The attached examples in task-scripts/acpx-disclosure-slices.py (acpx-opening-preview,
detail-focus) are packets that were dispatched and landed; match their shape.
The objective for your packet is in objective.md. The repository map gives
every item, tests included, with its line number, and lists every line that
mentions the code this change touches.

Write the packet for the change in objective.md. The worker will return an
exact old/new edit list; the harness adds the edit-list format and the return
block to your task text automatically, so do not write them.

Your task text must contain, as the examples do:
- Ownership: the files, and the exact functions, structs, constants and tests the
  worker may edit; what it must not edit and why.
- Goal in the operator's terms, with the acceptance sentence.
- The behaviour contract in exact terms: the heading text, the columns in
  order, what each cell holds for each outcome, how widths are computed, what
  the empty case shows, and what the table looks like in the wide side preview
  and in the narrow inline preview. Give one worked example table as the worker
  must render it.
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
=== FILE: task-scripts/acpx-disclosure-review/packetgen-v2/preview-step-table.packet.md ===
```markdown
<complete packet file>
```
