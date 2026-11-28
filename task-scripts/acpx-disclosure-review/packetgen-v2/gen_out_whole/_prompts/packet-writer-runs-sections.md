Use only the supplied packet. Do not use tools, read or write files,
run commands, or dispatch other agents. Return exactly one file block with the
specified path and fence language. Treat the attached excerpts as evidence;
lines outside the excerpts are not available to you. Do not invent function
names, line numbers or files that the repository map and excerpts do not show.

=== REPOSITORY CONTEXT (30 excerpts) ===

### `task-scripts/acpx-disclosure-review/packetgen-v2/_bundle/runs/objective.md` (repository grok-build, complete file)
````
# Objective: the Flows tab becomes Runs, one indented section per run

You are writing the task packet (not the implementation) for the change below. Facts as of 7249d314 on main; the source is unchanged since 04f8c309.

## What the operator said (2026-11-28, verbatim, about the /acpx opening screen)

> So Flows should be renamed Runs, but then organize it by a scrollable list where it is ONE workflow per section, each section is up to 8 lines, it provides all the metadata for that workflow run, and hitting enter gives more details
>
> The key point is providing nested infomation, indented, you know
>
> The previews should replace the executed path with a much longer table that is neatly organized rather than a scattered dense path
>
> then for agent turns, I think its fine as is but color code each workflow to give some visual distinction

The coordinator then proposed two lines per run, opening to eight on the selected one. The operator rejected it:

> Do you really think I want to see 10 runs when in my mind I hve only run 1
>
> and 2 lines, spiiritually very different from 8 lines, that conflicts with me choosing 8 lines

Earlier the same day he endorsed this about the same screen: "Right now Flows 75, 10 needs you, the section counts, the step rails, and the preview all ask for attention at once. The 75 runs can stay available as history. The opening screen doesn't need to announce the size of the archive."

Your packet covers the first two paragraphs of the first quote. The preview table and the Agent Turns colours are separate packets. Do not include them.

## The acceptance target

mock.txt is the list as it must read in his 66-column pane, generated from real runs. Every run is a section: one header line, then up to seven indented `label value` lines. The run started most recently is first.

## What the code shows

- The tab label is built in `LedgerState::render_tab_row` as `" Flows {flow_count} "`. `build_summary_spans` adds `N needs you` and the running count; the order label (`[grouped]`) comes from `FlowOrder::label`. `LedgerTab::Flows` is an enum variant used in views/acpx_modal.rs as well.
- The list is a `Vec<FlowListRow>` from `build_flow_rows`. In the default order (`FlowOrder::Grouped`) it emits `Header` rows for Waiting for input, Running and Recent outcomes, folds repeated finished runs and repeated waiting runs into groups (`build_flow_entries`, `expand_entry`, Space toggles), and draws each run as one line in `render_flow_row`: glyph, title, rail marks, executed count, state text, age. In the other two orders (`Recent`, `Name`) there are no section headers, and finished runs still fold.
- Indented lines under a run already exist: `FlowListRow::Continuation`, produced by `continuation_lines_for`. Today only the selected run gets them. They hold the inline preview lines when the modal supplied them (a pane narrower than 120 columns), otherwise the wrapped question and the executed path. `Continuation` rows are not selectable, so selection already moves run to run.
- Every fact in mock.txt is already in memory, in `RunSummary` (`flow_name`, `title`, `status`, `started_ms`, `updated_ms`, `finished_ms`, `current_node`, `waiting_on`, `status_detail`, `error`, `run_id`) or in the run's `RowExtra` (`rail`, `executed`, `agents`, `stalled`, `question`, `answers`, `flow_path`). The ledger does no I/O.
- The ledger's test module is about 1,700 lines (line 3122 to the end). The repository map lists every test by name and every assertion on rendered text, so you can see which tests assert what this change removes.

## Decisions made for the writer (the coordinator's picks; the operator may overrule each)

1. The tab label reads `Runs`, with no count. The `N needs you` and running counts leave the tab row. The Agent Turns label is unchanged. The enum variant `LedgerTab::Flows` keeps its name.
2. The default order is every run as its own section, newest started first, with no Waiting / Running / Recent header rows and no folding of repeated runs. The existing grouped order and its folding stay reachable with the sort key and draw as they do today.
3. A section's header line: status glyph, workflow name, then the state word and age right-aligned. No rail marks, executed count, path or question on that line.
4. A section's indented lines, in this order, each omitted when its value is absent, cut to seven: `asks` (the question of an unanswered waiting run) or `error` (a failed or cancelled run's error or status detail) or `answered` (the recorded choice); `title` (when it differs from the workflow name); `at` (waiting or current node, then how many of the flow's nodes have run, from `rail`); `agent`; `started` (when it started and how long it ran); `flow` (the file name of `flow_path`); `run` (the run id). The label column is eight characters wide after a four-space indent. A value longer than the row is cut with `…`; it does not wrap.
5. Every run shows its section, selected or not. The selected run's header keeps today's highlight. In a pane narrower than 120 columns the selected run's inline preview lines follow its section lines, as they follow the run line today.
6. Scrolling keeps the whole selected section in view when it fits the list height.

## Fit the packet to one worker

Two earlier workers on this same file returned edit lists of 3,095 and 4,974 lines (494 s and 553 s), and both landed. Every OLD block a worker replaces is quoted in full, so replacing a function costs its length twice. Write one packet for the whole change when its edit list stays under about 4,000 lines. Only if it cannot, write the first slice that can land on its own with the whole test module passing, and list the slices that remain. Two rules keep the edit list small:

- A test that fails only because the default order changed is fixed by one line selecting the grouped order at its start. List those tests by name in the task text as a coordinator follow-up; the coordinator makes that edit. Do not attach them.
- A test that asserts text this slice removes in every order is attached whole and edited by the worker.

## Rules for this packet, from the earlier runs

- Where the objective and the code settle a choice, state the choice. Do not write alternatives ("X or Y") in the task text. A choice they do not settle goes under QUESTIONS.
- New tests assert complete rendered rows from `row_text`, not separate `contains` checks for a label and a value.
- A fixture detail the worker needs and the excerpts show is quoted in the task text.

````

### `task-scripts/acpx-disclosure-review/packetgen-v2/_bundle/runs/mock.txt` (repository grok-build, complete file)
````
 Runs │ Agent Turns                                               
✓ land                                                     done 6d
    title    land: slugify
    at       2 of 2 steps run
    started  Nov 21 22:16 · ran 0s
    flow     land.flow.ts
    run      2026-11-22T061652552Z-land-f352a9f0
◐ ship                                                  waiting 6d
    asks     accept
    title    ship: slugify
    at       accept · 4 of 6 steps run
    agent    grok-build
    started  Nov 21 22:15 · ran 1m
    flow     ship.flow.ts
    run      2026-11-22T061534918Z-ship-17ee39a2
✗ ship                                                   failed 6d
    error    Failed in review: Interrupted
    title    ship: slugify
    at       review · 2 of 6 steps run
    agent    grok-build
    started  Nov 21 14:48 · ran 50s
    flow     ship.flow.ts
    run      2026-11-21T224844905Z-ship-aecf1ec5
✓ land                                                     done 7d
    title    land: slugify
    at       2 of 2 steps run
    started  Nov 21 05:28 · ran 0s
    flow     land.flow.ts
    run      2026-11-21T132837577Z-land-47f85e39

````

### `task-scripts/acpx-disclosure-review/packetgen-v2/_bundle/runs/repo-map.md` (repository grok-build, complete file)
````
# Repository map (line numbers at HEAD 7249d314)

File sizes in lines:
    3888 xai-grok-pager/src/views/acpx_modal.rs
    4814 xai-grok-pager/src/views/acpx_modal/ledger.rs
    1935 xai-grok-pager/src/acpx/bundle.rs
   10637 total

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


````

### `task-scripts/acpx-disclosure-review/packetgen-v2/_bundle/runs/mentions.md` (repository grok-build, complete file)
````
# Mentions and test assertions (line numbers at HEAD 7249d314)

## Every line that mentions the tab label, the counts, the order, a section header, a group or a continuation (file:line: text)
  views/acpx_modal.rs:406:        if self.ledger.tab() != self::ledger::LedgerTab::Flows {
  views/acpx_modal.rs:477:        if !captures && self.ledger.tab() == self::ledger::LedgerTab::Flows {
  views/acpx_modal.rs:965:                    && self.ledger.tab() == self::ledger::LedgerTab::Flows
  views/acpx_modal.rs:1136:                let has_flows_preview = state.ledger.tab() == self::ledger::LedgerTab::Flows
  views/acpx_modal.rs:1139:                    // Wide Flows: list on the left, compact read-only preview on the right.
  views/acpx_modal.rs:1158:                    // Narrow Flows: pass unwrapped logical lines to the ledger inline hook so
  views/acpx_modal.rs:1270:/// Compact read-only preview state for the opening Flows ledger screen.
  views/acpx_modal.rs:1667:            "Press Space or Enter to expand and inspect each gate.",
  views/acpx_modal.rs:1716:            "Latest run in finished group (Space to expand)",
  views/acpx_modal.rs:1735:            "Continuation recorded; no input requested.",
  views/acpx_modal.rs:2185:        "Focus or leave the selected run preview (Flows); switch tabs when empty or on Agent Turns",
  views/acpx_modal.rs:2187:    ("h / l / ← / →", "Switch between Flows and Agent Turns"),
  views/acpx_modal.rs:2194:    ("Space", "Expand or collapse a waiting or finished-run group (Flows)"),
  views/acpx_modal.rs:2215:    ("Space, h / l, E", "Fold or unfold a stage; E folds all"),
  views/acpx_modal.rs:2592:        // Switch to Sessions tab in Ledger via h/l (Tab in Flows focuses the run preview).
  views/acpx_modal.rs:3117:        // Continuation run answering `wait-answered`.
  views/acpx_modal.rs:3158:        assert!(group_lines.contains("Space"), "got:\n{group_lines}");
  views/acpx_modal.rs:3162:        // Expand waiting group with Space, move to first member, inspect plain question/choices.
  views/acpx_modal.rs:3671:        // Agent Turns keeps its existing Tab route back to Flows.
  views/acpx_modal.rs:3673:        assert_eq!(state.ledger.tab(), self::ledger::LedgerTab::Flows);
  views/acpx_modal/ledger.rs:19:    Flows,
  views/acpx_modal/ledger.rs:205:enum ContinuationStyle {
  views/acpx_modal/ledger.rs:226:    Continuation {
  views/acpx_modal/ledger.rs:230:        style: ContinuationStyle,
  views/acpx_modal/ledger.rs:250:    flow_order: FlowOrder,
  views/acpx_modal/ledger.rs:277:            tab: LedgerTab::Flows,
  views/acpx_modal/ledger.rs:285:            flow_order: FlowOrder::Grouped,
  views/acpx_modal/ledger.rs:363:        if self.tab != LedgerTab::Flows {
  views/acpx_modal/ledger.rs:378:        if self.tab != LedgerTab::Flows {
  views/acpx_modal/ledger.rs:391:        if self.tab != LedgerTab::Flows {
  views/acpx_modal/ledger.rs:437:        } else if self.tab == LedgerTab::Flows {
  views/acpx_modal/ledger.rs:440:                "Space group",
  views/acpx_modal/ledger.rs:476:            LedgerTab::Flows => &self.flow_filter,
  views/acpx_modal/ledger.rs:483:            LedgerTab::Flows => &mut self.flow_filter,
  views/acpx_modal/ledger.rs:532:            SectionKind::WaitingForInput
  views/acpx_modal/ledger.rs:534:            SectionKind::Running
  views/acpx_modal/ledger.rs:536:            SectionKind::RecentOutcomes
  views/acpx_modal/ledger.rs:596:            if self.flow_order == FlowOrder::Grouped
  views/acpx_modal/ledger.rs:651:        match self.flow_order {
  views/acpx_modal/ledger.rs:652:            FlowOrder::Grouped => {
  views/acpx_modal/ledger.rs:657:                        SectionKind::WaitingForInput => 0,
  views/acpx_modal/ledger.rs:658:                        SectionKind::Running => 1,
  views/acpx_modal/ledger.rs:659:                        SectionKind::RecentOutcomes => 2,
  views/acpx_modal/ledger.rs:662:                        SectionKind::WaitingForInput => 0,
  views/acpx_modal/ledger.rs:663:                        SectionKind::Running => 1,
  views/acpx_modal/ledger.rs:664:                        SectionKind::RecentOutcomes => 2,
  views/acpx_modal/ledger.rs:672:            FlowOrder::Recent => {
  views/acpx_modal/ledger.rs:682:            FlowOrder::Name => {
  views/acpx_modal/ledger.rs:777:    fn toggle_selected_flow_group(&mut self) -> bool {
  views/acpx_modal/ledger.rs:778:        if self.tab != LedgerTab::Flows {
  views/acpx_modal/ledger.rs:833:    /// Build visual rows for the Flows tab. `list_height` is used to decide whether blank rows
  views/acpx_modal/ledger.rs:840:        if self.flow_order != FlowOrder::Grouped {
  views/acpx_modal/ledger.rs:856:                    SectionKind::WaitingForInput => waiting.push(entry),
  views/acpx_modal/ledger.rs:857:                    SectionKind::Running => running.push(entry),
  views/acpx_modal/ledger.rs:858:                    SectionKind::RecentOutcomes => finished.push(entry),
  views/acpx_modal/ledger.rs:864:            (SectionKind::WaitingForInput, waiting),
  views/acpx_modal/ledger.rs:865:            (SectionKind::Running, running),
  views/acpx_modal/ledger.rs:866:            (SectionKind::RecentOutcomes, finished),
  views/acpx_modal/ledger.rs:883:            .map(|item| self.continuation_lines_for_item(item, now_ms).len())
  views/acpx_modal/ledger.rs:896:                out.push(FlowListRow::Blank);
  views/acpx_modal/ledger.rs:898:            out.push(FlowListRow::Header {
  views/acpx_modal/ledger.rs:922:                out.push(FlowListRow::Run {
  views/acpx_modal/ledger.rs:935:                let continuations = self.continuation_lines_for_waiting_group(&key);
  views/acpx_modal/ledger.rs:936:                out.push(FlowListRow::WaitingGroup {
  views/acpx_modal/ledger.rs:943:                    out.push(FlowListRow::Continuation {
  views/acpx_modal/ledger.rs:961:        for (indent, prefix, text, style) in self.continuation_lines_for(idx, is_child, now_ms) {
  views/acpx_modal/ledger.rs:962:            out.push(FlowListRow::Continuation {
  views/acpx_modal/ledger.rs:971:    fn continuation_lines_for_item(
  views/acpx_modal/ledger.rs:975:    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
  views/acpx_modal/ledger.rs:979:            } => self.continuation_lines_for(*run_idx, *is_child, now_ms),
  views/acpx_modal/ledger.rs:981:                self.continuation_lines_for_waiting_group(key)
  views/acpx_modal/ledger.rs:986:    fn preview_continuation_lines(
  views/acpx_modal/ledger.rs:990:    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
  views/acpx_modal/ledger.rs:1001:            let style = ContinuationStyle::Preview {
  views/acpx_modal/ledger.rs:1024:    fn continuation_lines_for_waiting_group(
  views/acpx_modal/ledger.rs:1027:    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
  views/acpx_modal/ledger.rs:1039:        self.preview_continuation_lines(indent, preview_lines)
  views/acpx_modal/ledger.rs:1042:    fn continuation_lines_for(
  views/acpx_modal/ledger.rs:1047:    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
  views/acpx_modal/ledger.rs:1060:            return self.preview_continuation_lines(indent, preview_lines);
  views/acpx_modal/ledger.rs:1070:                    .map(|t| (indent, "", t, ContinuationStyle::Warning)),
  views/acpx_modal/ledger.rs:1080:                    out.push((indent, "", line, ContinuationStyle::Muted));
  views/acpx_modal/ledger.rs:1204:            LedgerTab::Flows => {
  views/acpx_modal/ledger.rs:1260:            LedgerTab::Flows => {
  views/acpx_modal/ledger.rs:1288:            LedgerTab::Flows => {
  views/acpx_modal/ledger.rs:1394:                    LedgerTab::Flows => LedgerTab::Sessions,
  views/acpx_modal/ledger.rs:1395:                    LedgerTab::Sessions => LedgerTab::Flows,
  views/acpx_modal/ledger.rs:1398:                    LedgerTab::Flows => self.reconcile_flow_selection(),
  views/acpx_modal/ledger.rs:1409:                    LedgerTab::Flows => {
  views/acpx_modal/ledger.rs:1422:                    LedgerTab::Flows => {
  views/acpx_modal/ledger.rs:1423:                        self.flow_order = self.flow_order.next();
  views/acpx_modal/ledger.rs:1434:                if self.toggle_selected_flow_group() {
  views/acpx_modal/ledger.rs:1441:                LedgerTab::Flows => {
  views/acpx_modal/ledger.rs:1463:                LedgerTab::Flows => {
  views/acpx_modal/ledger.rs:1483:                        LedgerTab::Flows => self.reconcile_flow_selection(),
  views/acpx_modal/ledger.rs:1505:                    LedgerTab::Flows => self.reconcile_flow_selection(),
  views/acpx_modal/ledger.rs:1513:                    LedgerTab::Flows => self.reconcile_flow_selection(),
  views/acpx_modal/ledger.rs:1524:                        LedgerTab::Flows => self.reconcile_flow_selection(),
  views/acpx_modal/ledger.rs:1580:            LedgerTab::Flows => self.render_flows(buf, list_area, theme, now_ms),
  views/acpx_modal/ledger.rs:1590:            LedgerTab::Flows => {
  views/acpx_modal/ledger.rs:1654:        let flows_style = if self.tab == LedgerTab::Flows {
  views/acpx_modal/ledger.rs:1670:        let left_flows = format!(" Flows {flow_count} ");
  views/acpx_modal/ledger.rs:1688:            LedgerTab::Flows => self.flow_order.label(),
  views/acpx_modal/ledger.rs:1739:                format!("{waiting} needs you"),
  views/acpx_modal/ledger.rs:1767:            LedgerTab::Flows => self.flow_active_only,
  views/acpx_modal/ledger.rs:1799:                (FlowListRow::Run { idx, .. }, FlowSelection::Run(sel_id)) => {
  views/acpx_modal/ledger.rs:1803:                    FlowListRow::WaitingGroup { key, .. },
  views/acpx_modal/ledger.rs:1814:            while let Some(FlowListRow::Continuation { style, .. }) = rows.get(sel_end) {
  views/acpx_modal/ledger.rs:1815:                if matches!(style, ContinuationStyle::Preview { cursor: true, .. }) {
  views/acpx_modal/ledger.rs:1829:                            && matches!(rows.get(sel_v - 1), Some(FlowListRow::Header { .. }))
  views/acpx_modal/ledger.rs:1846:                    && matches!(rows.get(sel_v - 1), Some(FlowListRow::Header { .. }))
  views/acpx_modal/ledger.rs:1874:                FlowListRow::Blank => {}
  views/acpx_modal/ledger.rs:1875:                FlowListRow::Header { kind, count } => {
  views/acpx_modal/ledger.rs:1878:                FlowListRow::Run {
  views/acpx_modal/ledger.rs:1900:                FlowListRow::WaitingGroup {
  views/acpx_modal/ledger.rs:1922:                FlowListRow::Continuation {
  views/acpx_modal/ledger.rs:1930:                        ContinuationStyle::Warning => {
  views/acpx_modal/ledger.rs:1940:                        ContinuationStyle::Muted => {
  views/acpx_modal/ledger.rs:1950:                        ContinuationStyle::Preview { cursor, selected } => {
  views/acpx_modal/ledger.rs:3413:        // Select second run on Flows tab
  views/acpx_modal/ledger.rs:3425:        // Switch back to Flows tab: r2 is still selected
  views/acpx_modal/ledger.rs:3427:        assert_eq!(state.tab(), LedgerTab::Flows);
  views/acpx_modal/ledger.rs:3495:        // Toggle active-only on Flows
  views/acpx_modal/ledger.rs:3664:        assert!(r0.contains("Flows 3"));
  views/acpx_modal/ledger.rs:3666:        assert!(r0.contains("1 needs you · 1 running"));
  views/acpx_modal/ledger.rs:3667:        assert!(r0.contains("[grouped]"));
  views/acpx_modal/ledger.rs:3854:        assert!(full.contains("1 needs you"));
  views/acpx_modal/ledger.rs:3888:        assert!(state.shortcuts().contains(&"Space group"));
  views/acpx_modal/ledger.rs:3921:        // Move back to r3 and expand with Space.
  views/acpx_modal/ledger.rs:4324:        assert!(full.contains("1 needs you"));
  views/acpx_modal/ledger.rs:4346:        assert!(!all_text(&buf2).contains("needs you"));
  views/acpx_modal/ledger.rs:4353:        assert!(full3.contains("1 needs you"));
  views/acpx_modal/ledger.rs:4523:        assert!(text.contains("7 needs you"), "{text}");
  views/acpx_modal/ledger.rs:4560:        // Explicit Space collapse on a child returns selection to the waiting group row.
  views/acpx_modal/ledger.rs:4679:                &format!("Continuation {i}"),
  views/acpx_modal/ledger.rs:4706:        assert!(text.contains("5 needs you"), "{text}");
  views/acpx_modal/ledger.rs:4801:            text: "2 separate gates; Space reveals them".to_string(),
  views/acpx_modal/ledger.rs:4812:        assert!(g_text.contains("▸ 2 separate gates; Space reveals them"), "{g_text}");

## Every assertion on rendered text in the ledger's tests (line: text)
  3126:    fn key(code  KeyCode) -> KeyEvent {
  3130:    fn make_run(id  &str, title  &str, status  RunStatus, updated_ms  i64) -> RunSummary {
  3151:    fn make_session(id  &str, title  &str, closed  bool, last_used_ms  i64) -> SessionSummary {
  3169:    fn row_text(buf  &Buffer, y  u16) -> String {
  3178:    fn all_text(buf  &Buffer) -> String {
  3186:    fn probe_title_state_age_render_at_live_width() {
  3273:            assert!(text.contains("done"), "state missing at w={w}  {text ?}");
  3297:    fn grouped_order_and_navigation_skips_headers_and_clamps() {
  3364:    fn stalled_running_run_is_placed_under_finished_with_stalled_at() {
  3394:        assert!(!text.contains("Waiting for input"), "{text}");
  3395:        assert!(text.contains("Running 1"), "{text}");
  3396:        assert!(text.contains("Recent outcomes 1"), "{text}");
  3397:        assert!(text.contains("⊘ Stalled Run"));
  3398:        assert!(text.contains("stalled at deploy_step"));
  3402:    fn tab_switching_keeps_per_tab_selection_and_selected_run_behavior() {
  3439:    fn filter_typing_enter_and_esc_ordering() {
  3484:    fn active_only_toggle_filters_runs_and_sessions() {
  3520:    fn order_cycling_on_flows_and_sessions() {
  3572:    fn enter_y_and_rescan_outcomes_on_both_tabs() {
  3602:    fn set_runs_preserves_selected_run_id_and_any_live() {
  3624:    fn render_at_120x14_shows_tabs_needs_you_question_rail_and_count() {
  3664:        assert!(r0.contains("Flows 3"));
  3665:        assert!(r0.contains("Agent Turns 0"));
  3666:        assert!(r0.contains("1 needs you · 1 running"));
  3667:        assert!(r0.contains("[grouped]"));
  3670:        assert!(full.contains("Waiting for input 1"));
  3671:        assert!(full.contains("Release pipeline"));
  3672:        assert!(full.contains("✓✓✓✗◐○ 4 steps ran"));
  3673:        assert!(full.contains("Ship to prod?"));
  3674:        assert!(full.contains("grok-build · grok-4"));
  3678:    fn answered_gate_row_count_includes_the_answered_gate_and_matches_the_rail() {
  3739:        assert!(!answered.contains("4/6"));
  3749:    fn render_at_50x8_keeps_title_and_does_not_panic() {
  3778:        assert!(full.contains("Compact Title"));
  3780:        assert!(!full.contains("1/2"));
  3784:    fn render_at_0x0_and_empty_state_do_not_panic() {
  3796:        assert!(full.contains("No acpx flow runs found"));
  3800:    fn answered_gate_counts_only_unanswered_and_moves_answered_to_finished() {
  3854:        assert!(full.contains("1 needs you"));
  3855:        assert!(full.contains("Waiting for input 1"));
  3856:        assert!(full.contains("Recent outcomes 2"));
  3862:    fn make_named_run(
  3877:    fn finished_group_folds_expands_navigates_and_keeps_pending_individual() {
  3888:        assert!(state.shortcuts().contains(&"Space group"));
  3902:        assert!(folded_text.contains("Waiting for input 1"), "{folded_text}");
  3903:        assert!(folded_text.contains("Recent outcomes 5"), "{folded_text}");
  3904:        assert!(folded_text.contains("▸"), "{folded_text}");
  3905:        assert!(folded_text.contains("(3)"), "{folded_text}");
  3949:    fn finished_group_tie_breaks_representative_and_order_by_run_id() {
  3981:    fn finished_group_search_matches_older_id_and_refresh_preserves_selection() {
  4014:    fn stalled_running_and_answered_waiting_same_flow_name_stay_individual() {
  4061:        assert!(!text.contains("Waiting for input"), "{text}");
  4062:        assert!(text.contains("Running 1"), "{text}");
  4063:        assert!(text.contains("Recent outcomes 4"), "{text}");
  4064:        assert!(text.contains("(2)"), "{text}");
  4088:    fn finished_group_works_under_recent_and_name_orders() {
  4128:    fn executed_count_and_path_with_retry_unknown_empty_and_unrun_rail() {
  4182:        assert!(retry_line.contains("✓✗○○"), "unrun nodes missing from rail  {retry_line}");
  4183:        assert!(retry_line.contains("3 steps ran"), "count missing  {retry_line}");
  4194:        assert!(unknown_line.contains("steps unknown"), "{unknown_line}");
  4195:        assert!(!unknown_line.contains("0 steps"), "{unknown_line}");
  4202:        assert!(empty_line.contains("○○"), "{empty_line}");
  4203:        assert!(empty_line.contains("no steps ran"), "{empty_line}");
  4204:        assert!(!full.contains("2/4"), "{full}");
  4208:    fn narrow_width_wraps_full_path_only_for_selected_run() {
  4254:        assert!(!lines[sel_idx].contains("repair_compile"), "{ ?}", lines[sel_idx]);
  4256:        assert!(wrapped_below_sel.contains("plan"), "{wrapped_below_sel}");
  4257:        assert!(wrapped_below_sel.contains("repair_compile"), "{wrapped_below_sel}");
  4258:        assert!(wrapped_below_sel.contains("publish_release"), "{wrapped_below_sel}");
  4261:        assert!(!lines[unsel_idx].contains("repair_compile"), "{ ?}", lines[unsel_idx]);
  4263:        assert!(!below_unsel.contains("repair_compile"), "{below_unsel}");
  4267:    fn y_copies_open_command_on_flows_and_record_id_on_sessions() {
  4298:    fn unanswered_waiting_run_remains_in_needs_you_and_reverts_when_answer_removed() {
  4324:        assert!(full.contains("1 needs you"));
  4325:        assert!(full.contains("Waiting for input 1"));
  4346:        assert!(!all_text(&buf2).contains("needs you"));
  4353:        assert!(full3.contains("1 needs you"));
  4354:        assert!(full3.contains("Waiting for input 1"));
  4358:    fn set_extras_before_set_runs_matches_reverse_and_latest_started_wins() {
  4428:        assert_eq!(t1, all_text(&b2));
  4429:        assert!(t1.contains("answered  NewChoice"));
  4430:        assert!(!t1.contains("Which?"));
  4434:    fn selected_unanswered_waiting_run_wraps_200_char_question_and_unselected_stays_one_row() {
  4477:            assert!(text.contains(w), "missing word {w} in \n{text}");
  4484:        assert!(row_text(&buf2, 2).contains("First Gate"));
  4485:        assert!(row_text(&buf2, 3).contains("Second Gate"));
  4489:    fn waiting_groups_fold_ship_and_mixed_talk_expand_navigate_and_survive_refresh() {
  4523:        assert!(text.contains("7 needs you"), "{text}");
  4524:        assert!(text.contains("Waiting for input 7"), "{text}");
  4525:        assert!(!text.contains("Running"), "{text}");
  4526:        assert!(!text.contains("Recent outcomes"), "{text}");
  4527:        assert!(text.contains("ship  slugify"), "{text}");
  4528:        assert!(text.contains("5 waiting"), "{text}");
  4529:        assert!(text.contains("mixed-talk"), "{text}");
  4530:        assert!(text.contains("2 waiting"), "{text}");
  4576:    fn waiting_groups_separate_by_source_root_and_recorded_flow_path() {
  4643:    fn five_unanswered_and_two_answered_native_waits_group_as_five_with_two_under_recent_outcomes() {
  4706:        assert!(text.contains("5 needs you"), "{text}");
  4707:        assert!(text.contains("Waiting for input 5"), "{text}");
  4708:        assert!(text.contains("5 waiting"), "{text}");
  4709:        assert!(text.contains("Recent outcomes 4"), "{text}");
  4718:    fn inline_preview_replaces_question_and_path_renders_cursor_wrapping_and_scrolls() {
  4765:        assert!(text.contains("▸ Diagnostic"), "{text}");
  4766:        assert!(text.contains("kappa"), "{text}");
  4767:        assert!(text.contains("▎ ✓ plan"), "{text}");
  4783:        assert!(focused_text.contains("▸ preview-line-11"), "{focused_text}");
  4791:        assert!(unfocused_text.contains("Ship Gate"), "{unfocused_text}");
  4811:        assert!(g_text.contains("2 waiting"), "{g_text}");
  4812:        assert!(g_text.contains("▸ 2 separate gates; Space reveals them"), "{g_text}");

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 18-23 of 4815 (repository grok-build)
````
pub enum LedgerTab {
    Flows,
    Sessions,
}

#[derive(Debug, Clone, PartialEq)]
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

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 68-92 of 4815 (repository grok-build)
````
enum FlowOrder {
    Grouped,
    Recent,
    Name,
}

impl FlowOrder {
    fn label(self) -> &'static str {
        match self {
            Self::Grouped => "grouped",
            Self::Recent => "recent",
            Self::Name => "name",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Grouped => Self::Recent,
            Self::Recent => Self::Name,
            Self::Name => Self::Grouped,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 115-139 of 4815 (repository grok-build)
````
enum SectionKind {
    WaitingForInput,
    Running,
    RecentOutcomes,
}

impl SectionKind {
    fn label(self) -> &'static str {
        match self {
            Self::WaitingForInput => "Waiting for input",
            Self::Running => "Running",
            Self::RecentOutcomes => "Recent outcomes",
        }
    }

    fn color(self, theme: &Theme) -> Color {
        match self {
            Self::WaitingForInput => theme.warning,
            Self::Running => theme.accent_running,
            Self::RecentOutcomes => theme.gray_dim,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 147-239 of 4815 (repository grok-build)
````
enum FlowSelection {
    Run(String),
    WaitingGroup(WaitingGroupKey),
}

#[derive(Debug, Clone)]
enum FlowGroupKind {
    Single,
    FinishedGroup(String),
    WaitingGroup(WaitingGroupKey),
}

#[derive(Debug, Clone)]
struct FlowGroupEntry {
    /// Representative run index in `runs` (newest member for a group).
    rep_idx: usize,
    /// Member indices in `runs` ordered newest-first (`members[0] == rep_idx`).
    members: Vec<usize>,
    kind: FlowGroupKind,
}

#[derive(Debug, Clone)]
enum GroupRef {
    Finished { key: String, rep_run_id: String },
    Waiting { key: WaitingGroupKey },
}

#[derive(Debug, Clone)]
enum VisibleFlowItem {
    Run {
        run_idx: usize,
        /// When this row represents a group of 2+ finished runs: `(member_count, expanded)`.
        group_rep: Option<(usize, bool)>,
        /// True when this row is a member inside an expanded finished or waiting group.
        is_child: bool,
        /// When this row belongs to a group (rep or child).
        group_ref: Option<GroupRef>,
    },
    WaitingGroup {
        key: WaitingGroupKey,
        count: usize,
        expanded: bool,
        latest_updated_ms: i64,
    },
}

impl VisibleFlowItem {
    fn selection(&self, runs: &[RunSummary]) -> Option<FlowSelection> {
        match self {
            Self::Run { run_idx, .. } => runs
                .get(*run_idx)
                .map(|r| FlowSelection::Run(r.run_id.clone())),
            Self::WaitingGroup { key, .. } => Some(FlowSelection::WaitingGroup(key.clone())),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContinuationStyle {
    Warning,
    Muted,
    Preview { cursor: bool, selected: bool },
}

#[derive(Debug, Clone)]
enum FlowListRow {
    Header { kind: SectionKind, count: usize },
    Blank,
    Run {
        idx: usize,
        group_rep: Option<(usize, bool)>,
        is_child: bool,
    },
    WaitingGroup {
        key: WaitingGroupKey,
        count: usize,
        expanded: bool,
        latest_updated_ms: i64,
    },
    Continuation {
        indent: usize,
        prefix: &'static str,
        text: String,
        style: ContinuationStyle,
    },
}

impl FlowListRow {
    fn is_selectable(&self) -> bool {
        matches!(self, Self::Run { .. } | Self::WaitingGroup { .. })
    }
}

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 240-303 of 4815 (repository grok-build)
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 434-462 of 4815 (repository grok-build)
````
    pub fn shortcuts(&self) -> Vec<&'static str> {
        if self.filter_open {
            vec!["Enter apply", "Esc clear"]
        } else if self.tab == LedgerTab::Flows {
            vec![
                "Enter open",
                "Space group",
                "Tab switch",
                "/ filter",
                "a active",
                "s sort",
                "y copy",
                "R rescan",
                "Esc close",
            ]
        } else {
            vec![
                "Enter open",
                "Tab switch",
                "/ filter",
                "a active",
                "s sort",
                "y copy",
                "R rescan",
                "Esc close",
            ]
        }
    }

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 587-696 of 4815 (repository grok-build)
````
    fn build_flow_entries(&self) -> Vec<FlowGroupEntry> {
        let mut waiting_grouped: HashMap<WaitingGroupKey, Vec<usize>> = HashMap::new();
        let mut finished_grouped: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut entries: Vec<FlowGroupEntry> = Vec::new();

        for (i, run) in self.runs.iter().enumerate() {
            if !self.matches_flow_filter(run) {
                continue;
            }
            if self.flow_order == FlowOrder::Grouped
                && let Some(key) = self.waiting_group_key(run)
            {
                waiting_grouped.entry(key).or_default().push(i);
            } else if Self::is_groupable_finished(run) {
                finished_grouped
                    .entry(run.flow_name.as_str())
                    .or_default()
                    .push(i);
            } else {
                entries.push(FlowGroupEntry {
                    rep_idx: i,
                    members: vec![i],
                    kind: FlowGroupKind::Single,
                });
            }
        }

        for (key, mut members) in waiting_grouped {
            if members.len() >= 2 {
                members
                    .sort_by(|&a, &b| Self::cmp_waiting_newest_first(&self.runs[a], &self.runs[b]));
                let rep_idx = members[0];
                entries.push(FlowGroupEntry {
                    rep_idx,
                    members,
                    kind: FlowGroupKind::WaitingGroup(key),
                });
            } else if let Some(&idx) = members.first() {
                entries.push(FlowGroupEntry {
                    rep_idx: idx,
                    members: vec![idx],
                    kind: FlowGroupKind::Single,
                });
            }
        }

        for (flow_name, mut members) in finished_grouped {
            if members.len() >= 2 {
                members.sort_by(|&a, &b| Self::cmp_group_newest_first(&self.runs[a], &self.runs[b]));
                let rep_idx = members[0];
                entries.push(FlowGroupEntry {
                    rep_idx,
                    members,
                    kind: FlowGroupKind::FinishedGroup(flow_name.to_string()),
                });
            } else if let Some(&idx) = members.first() {
                entries.push(FlowGroupEntry {
                    rep_idx: idx,
                    members: vec![idx],
                    kind: FlowGroupKind::Single,
                });
            }
        }

        match self.flow_order {
            FlowOrder::Grouped => {
                entries.sort_by(|a, b| {
                    let ra = &self.runs[a.rep_idx];
                    let rb = &self.runs[b.rep_idx];
                    let sa = match self.run_section(ra) {
                        SectionKind::WaitingForInput => 0,
                        SectionKind::Running => 1,
                        SectionKind::RecentOutcomes => 2,
                    };
                    let sb = match self.run_section(rb) {
                        SectionKind::WaitingForInput => 0,
                        SectionKind::Running => 1,
                        SectionKind::RecentOutcomes => 2,
                    };
                    sa.cmp(&sb)
                        .then_with(|| rb.updated_ms.cmp(&ra.updated_ms))
                        .then_with(|| rb.started_ms.cmp(&ra.started_ms))
                        .then_with(|| ra.run_id.cmp(&rb.run_id))
                });
            }
            FlowOrder::Recent => {
                entries.sort_by(|a, b| {
                    let ra = &self.runs[a.rep_idx];
                    let rb = &self.runs[b.rep_idx];
                    rb.updated_ms
                        .cmp(&ra.updated_ms)
                        .then_with(|| rb.started_ms.cmp(&ra.started_ms))
                        .then_with(|| ra.run_id.cmp(&rb.run_id))
                });
            }
            FlowOrder::Name => {
                entries.sort_by(|a, b| {
                    let ra = &self.runs[a.rep_idx];
                    let rb = &self.runs[b.rep_idx];
                    ra.title
                        .to_lowercase()
                        .cmp(&rb.title.to_lowercase())
                        .then_with(|| rb.updated_ms.cmp(&ra.updated_ms))
                        .then_with(|| ra.run_id.cmp(&rb.run_id))
                });
            }
        }
        entries
    }

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 697-776 of 4815 (repository grok-build)
````
    fn expand_entry(&self, entry: &FlowGroupEntry) -> Vec<VisibleFlowItem> {
        match &entry.kind {
            FlowGroupKind::WaitingGroup(key) => {
                let expanded = self.flow_expanded_waiting_groups.contains(key);
                let latest_updated_ms = self
                    .runs
                    .get(entry.rep_idx)
                    .map(|r| r.updated_ms)
                    .unwrap_or(0);
                let mut items = vec![VisibleFlowItem::WaitingGroup {
                    key: key.clone(),
                    count: entry.members.len(),
                    expanded,
                    latest_updated_ms,
                }];
                if expanded {
                    for &member_idx in &entry.members {
                        items.push(VisibleFlowItem::Run {
                            run_idx: member_idx,
                            group_rep: None,
                            is_child: true,
                            group_ref: Some(GroupRef::Waiting { key: key.clone() }),
                        });
                    }
                }
                items
            }
            FlowGroupKind::FinishedGroup(key) => {
                let expanded = self.flow_expanded_groups.contains(key);
                let rep_id = self
                    .runs
                    .get(entry.rep_idx)
                    .map(|r| r.run_id.clone())
                    .unwrap_or_default();
                let mut items = vec![VisibleFlowItem::Run {
                    run_idx: entry.rep_idx,
                    group_rep: Some((entry.members.len(), expanded)),
                    is_child: false,
                    group_ref: Some(GroupRef::Finished {
                        key: key.clone(),
                        rep_run_id: rep_id.clone(),
                    }),
                }];
                if expanded {
                    for &child_idx in &entry.members[1..] {
                        items.push(VisibleFlowItem::Run {
                            run_idx: child_idx,
                            group_rep: None,
                            is_child: true,
                            group_ref: Some(GroupRef::Finished {
                                key: key.clone(),
                                rep_run_id: rep_id.clone(),
                            }),
                        });
                    }
                }
                items
            }
            FlowGroupKind::Single => vec![VisibleFlowItem::Run {
                run_idx: entry.rep_idx,
                group_rep: None,
                is_child: false,
                group_ref: None,
            }],
        }
    }

    fn visible_flow_items(&self) -> Vec<VisibleFlowItem> {
        self.build_flow_entries()
            .iter()
            .flat_map(|entry| self.expand_entry(entry))
            .collect()
    }

    fn has_any_flow_group(&self) -> bool {
        self.build_flow_entries()
            .iter()
            .any(|entry| !matches!(entry.kind, FlowGroupKind::Single))
    }

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 835-985 of 4815 (repository grok-build)
````
    fn build_flow_rows(&self, list_height: usize, now_ms: i64) -> Vec<FlowListRow> {
        let entries = self.build_flow_entries();
        if entries.is_empty() {
            return Vec::new();
        }
        if self.flow_order != FlowOrder::Grouped {
            let mut out = Vec::new();
            for entry in &entries {
                for item in self.expand_entry(entry) {
                    self.push_visible_flow_item(&mut out, item, now_ms);
                }
            }
            return out;
        }

        let mut waiting = Vec::new();
        let mut running = Vec::new();
        let mut finished = Vec::new();
        for entry in entries {
            if let Some(r) = self.runs.get(entry.rep_idx) {
                match self.run_section(r) {
                    SectionKind::WaitingForInput => waiting.push(entry),
                    SectionKind::Running => running.push(entry),
                    SectionKind::RecentOutcomes => finished.push(entry),
                }
            }
        }

        let sections: Vec<(SectionKind, usize, Vec<VisibleFlowItem>)> = [
            (SectionKind::WaitingForInput, waiting),
            (SectionKind::Running, running),
            (SectionKind::RecentOutcomes, finished),
        ]
        .into_iter()
        .filter(|(_, sec_entries)| !sec_entries.is_empty())
        .map(|(kind, sec_entries)| {
            let run_count: usize = sec_entries.iter().map(|e| e.members.len()).sum();
            let visible: Vec<VisibleFlowItem> = sec_entries
                .iter()
                .flat_map(|e| self.expand_entry(e))
                .collect();
            (kind, run_count, visible)
        })
        .collect();

        let extra_rows: usize = sections
            .iter()
            .flat_map(|(_, _, items)| items.iter())
            .map(|item| self.continuation_lines_for_item(item, now_ms).len())
            .sum();
        let non_blank_rows: usize = sections
            .iter()
            .map(|(_, _, items)| 1 + items.len())
            .sum::<usize>()
            + extra_rows;
        let blank_count = sections.len().saturating_sub(1);
        let insert_blanks = non_blank_rows + blank_count <= list_height;

        let mut out = Vec::with_capacity(non_blank_rows + blank_count);
        for (i, (kind, run_count, items)) in sections.into_iter().enumerate() {
            if i > 0 && insert_blanks {
                out.push(FlowListRow::Blank);
            }
            out.push(FlowListRow::Header {
                kind,
                count: run_count,
            });
            for item in items {
                self.push_visible_flow_item(&mut out, item, now_ms);
            }
        }
        out
    }

    fn push_visible_flow_item(
        &self,
        out: &mut Vec<FlowListRow>,
        item: VisibleFlowItem,
        now_ms: i64,
    ) {
        match item {
            VisibleFlowItem::Run {
                run_idx,
                group_rep,
                is_child,
                ..
            } => {
                out.push(FlowListRow::Run {
                    idx: run_idx,
                    group_rep,
                    is_child,
                });
                self.append_continuations(out, run_idx, is_child, now_ms);
            }
            VisibleFlowItem::WaitingGroup {
                key,
                count,
                expanded,
                latest_updated_ms,
            } => {
                let continuations = self.continuation_lines_for_waiting_group(&key);
                out.push(FlowListRow::WaitingGroup {
                    key,
                    count,
                    expanded,
                    latest_updated_ms,
                });
                for (indent, prefix, text, style) in continuations {
                    out.push(FlowListRow::Continuation {
                        indent,
                        prefix,
                        text,
                        style,
                    });
                }
            }
        }
    }

    fn append_continuations(
        &self,
        out: &mut Vec<FlowListRow>,
        idx: usize,
        is_child: bool,
        now_ms: i64,
    ) {
        for (indent, prefix, text, style) in self.continuation_lines_for(idx, is_child, now_ms) {
            out.push(FlowListRow::Continuation {
                indent,
                prefix,
                text,
                style,
            });
        }
    }

    fn continuation_lines_for_item(
        &self,
        item: &VisibleFlowItem,
        now_ms: i64,
    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
        match item {
            VisibleFlowItem::Run {
                run_idx, is_child, ..
            } => self.continuation_lines_for(*run_idx, *is_child, now_ms),
            VisibleFlowItem::WaitingGroup { key, .. } => {
                self.continuation_lines_for_waiting_group(key)
            }
        }
    }

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 1042-1086 of 4815 (repository grok-build)
````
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

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 1202-1257 of 4815 (repository grok-build)
````
    fn move_selection(&mut self, delta: isize) -> bool {
        match self.tab {
            LedgerTab::Flows => {
                let items = self.visible_flow_items();
                if items.is_empty() {
                    return false;
                }
                let cur_pos = self
                    .flow_selection
                    .as_ref()
                    .and_then(|sel| {
                        items
                            .iter()
                            .position(|it| it.selection(&self.runs).as_ref() == Some(sel))
                    })
                    .unwrap_or(0);
                let max_pos = items.len().saturating_sub(1);
                let new_pos = (cur_pos as isize + delta).clamp(0, max_pos as isize) as usize;
                let new_sel = items[new_pos].selection(&self.runs);
                if new_sel != self.flow_selection {
                    self.flow_selection = new_sel;
                    true
                } else {
                    false
                }
            }
            LedgerTab::Sessions => {
                let indices = self.filtered_session_indices();
                if indices.is_empty() {
                    return false;
                }
                let cur_pos = self
                    .session_selected_id
                    .as_ref()
                    .and_then(|id| {
                        indices
                            .iter()
                            .position(|&i| self.sessions.get(i).map(|s| &s.record_id) == Some(id))
                    })
                    .unwrap_or(0);
                let max_pos = indices.len().saturating_sub(1);
                let new_pos = (cur_pos as isize + delta).clamp(0, max_pos as isize) as usize;
                let new_id = self
                    .sessions
                    .get(indices[new_pos])
                    .map(|s| s.record_id.clone());
                if new_id != self.session_selected_id {
                    self.session_selected_id = new_id;
                    true
                } else {
                    false
                }
            }
        }
    }

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 1547-1584 of 4815 (repository grok-build)
````
    pub fn render(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
        if area.width == 0 || area.height == 0 {
            return;
        }
        self.last_render_height = area.height as usize;
        self.last_render_width = area.width as usize;

        // Row 0: Tab header
        let list_area = Rect {
            x: area.x,
            y: area.y.saturating_add(1),
            width: area.width,
            height: area.height.saturating_sub(1),
        };

        let overflow_counter = self.compute_overflow_counter(list_area.height as usize, now_ms);
        self.render_tab_row(
            buf,
            Rect {
                x: area.x,
                y: area.y,
                width: area.width,
                height: 1,
            },
            theme,
            overflow_counter.as_deref(),
        );

        if list_area.height == 0 {
            return;
        }

        match self.tab {
            LedgerTab::Flows => self.render_flows(buf, list_area, theme, now_ms),
            LedgerTab::Sessions => self.render_sessions(buf, list_area, theme, now_ms),
        }
    }

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 1639-1781 of 4815 (repository grok-build)
````
    fn render_tab_row(
        &self,
        buf: &mut Buffer,
        row: Rect,
        theme: &Theme,
        overflow_counter: Option<&str>,
    ) {
        let w = row.width as usize;
        if w == 0 {
            return;
        }

        let flow_count = self.runs.len();
        let sess_count = self.sessions.len();

        let flows_style = if self.tab == LedgerTab::Flows {
            Style::default()
                .fg(theme.accent_assistant)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.gray)
        };
        let sess_style = if self.tab == LedgerTab::Sessions {
            Style::default()
                .fg(theme.accent_assistant)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.gray)
        };
        let sep_style = Style::default().fg(theme.gray_dim);

        let left_flows = format!(" Flows {flow_count} ");
        let left_sep = "│";
        let left_sess = format!(" Agent Turns {sess_count} ");
        let left_width = left_flows.width() + left_sep.width() + left_sess.width();

        let left_line = Line::from(vec![
            Span::styled(left_flows, flows_style),
            Span::styled(left_sep, sep_style),
            Span::styled(left_sess, sess_style),
        ]);
        buf.set_line(row.x, row.y, &left_line, row.width);

        // Build right-aligned components:
        // Summary, Filter/active, [order], overflow_counter
        // Drop order when overlapping tabs: [order], then filter text, then summary.
        let summary_spans = self.build_summary_spans(theme);
        let filter_spans = self.build_filter_spans(theme);
        let order_label = match self.tab {
            LedgerTab::Flows => self.flow_order.label(),
            LedgerTab::Sessions => self.session_order.label(),
        };
        let order_spans = vec![Span::styled(
            format!("[{order_label}]"),
            Style::default().fg(theme.gray_dim),
        )];
        let counter_spans: Vec<Span<'static>> = overflow_counter
            .map(|c| vec![Span::styled(c.to_string(), Style::default().fg(theme.gray))])
            .unwrap_or_default();

        // Try combinations in priority order:
        // 1. summary + filter + order + counter
        // 2. summary + filter + counter (drop [order])
        // 3. summary + counter (drop filter)
        // 4. counter only (drop summary)
        let candidates: [&[&Vec<Span<'static>>]; 4] = [
            &[&summary_spans, &filter_spans, &order_spans, &counter_spans],
            &[&summary_spans, &filter_spans, &counter_spans],
            &[&summary_spans, &counter_spans],
            &[&counter_spans],
        ];

        let avail = w.saturating_sub(left_width + 1);
        for group in candidates {
            let joined = join_span_groups(group, theme);
            let jw: usize = joined.iter().map(|s| s.content.width()).sum();
            if jw > 0 && jw <= avail {
                let rx = row.x.saturating_add((w - jw) as u16);
                let line = Line::from(joined);
                buf.set_line(rx, row.y, &line, jw as u16);
                break;
            }
        }
    }

    fn build_summary_spans(&self, theme: &Theme) -> Vec<Span<'static>> {
        let waiting = self
            .runs
            .iter()
            .filter(|r| r.status == RunStatus::Waiting && !self.is_answered(r))
            .count();
        let running = self
            .runs
            .iter()
            .filter(|r| r.status == RunStatus::Running && !self.is_stalled(r))
            .count();

        let mut spans = Vec::new();
        if waiting > 0 {
            spans.push(Span::styled(
                format!("{waiting} needs you"),
                Style::default().fg(theme.warning),
            ));
        }
        if running > 0 {
            if !spans.is_empty() {
                spans.push(Span::styled(" · ", Style::default().fg(theme.gray_dim)));
            }
            spans.push(Span::styled(
                format!("{running} running"),
                Style::default().fg(theme.accent_running),
            ));
        }
        spans
    }

    fn build_filter_spans(&self, theme: &Theme) -> Vec<Span<'static>> {
        let mut spans = Vec::new();
        let filter = self.active_filter();
        if self.filter_open || !filter.is_empty() {
            let text = if self.filter_open {
                format!("/{filter}▏")
            } else {
                format!("/{filter}")
            };
            spans.push(Span::styled(text, Style::default().fg(theme.command)));
        }
        let active_only = match self.tab {
            LedgerTab::Flows => self.flow_active_only,
            LedgerTab::Sessions => self.session_active_only,
        };
        if active_only {
            if !spans.is_empty() {
                spans.push(Span::raw(" "));
            }
            spans.push(Span::styled(
                "active",
                Style::default().fg(theme.accent_running),
            ));
        }
        spans
    }

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 1782-2033 of 4815 (repository grok-build)
````
    fn render_flows(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
        let list_h = area.height as usize;
        let rows = self.build_flow_rows(list_h, now_ms);

        if rows.is_empty() {
            let msg = if !self.flow_filter.is_empty() || self.flow_active_only {
                "No matching flow runs"
            } else {
                "No acpx flow runs found"
            };
            render_empty_centered(buf, area, msg, theme);
            return;
        }

        // Find visual row index of the selected run or waiting group
        let selected_visual_idx = self.flow_selection.as_ref().and_then(|sel| {
            rows.iter().position(|row| match (row, sel) {
                (FlowListRow::Run { idx, .. }, FlowSelection::Run(sel_id)) => {
                    self.runs.get(*idx).map(|r| &r.run_id) == Some(sel_id)
                }
                (
                    FlowListRow::WaitingGroup { key, .. },
                    FlowSelection::WaitingGroup(sel_key),
                ) => key == sel_key,
                _ => false,
            })
        });

        // Adjust scroll to keep selection (and any focused inline preview cursor) visible.
        if let Some(sel_v) = selected_visual_idx {
            let mut sel_end = sel_v + 1;
            let mut cursor_range: Option<(usize, usize)> = None;
            while let Some(FlowListRow::Continuation { style, .. }) = rows.get(sel_end) {
                if matches!(style, ContinuationStyle::Preview { cursor: true, .. }) {
                    cursor_range = match cursor_range {
                        None => Some((sel_end, sel_end + 1)),
                        Some((start, _)) => Some((start, sel_end + 1)),
                    };
                }
                sel_end += 1;
            }
            let sel_h = sel_end - sel_v;
            if let Some((cur_start, cur_end)) = cursor_range {
                if sel_h <= list_h {
                    if sel_v < self.flow_scroll {
                        self.flow_scroll = sel_v;
                        if sel_v > 0
                            && matches!(rows.get(sel_v - 1), Some(FlowListRow::Header { .. }))
                            && list_h > sel_h
                        {
                            self.flow_scroll = sel_v - 1;
                        }
                    } else if sel_end > self.flow_scroll + list_h {
                        self.flow_scroll = sel_end.saturating_sub(list_h).min(sel_v);
                    }
                } else if cur_start < self.flow_scroll {
                    self.flow_scroll = cur_start;
                } else if cur_end > self.flow_scroll + list_h {
                    self.flow_scroll = cur_end.saturating_sub(list_h).min(cur_start);
                }
            } else if sel_v < self.flow_scroll {
                self.flow_scroll = sel_v;
                // If the row right above `sel_v` is a section header, show it too when possible
                if sel_v > 0
                    && matches!(rows.get(sel_v - 1), Some(FlowListRow::Header { .. }))
                    && list_h > sel_h
                {
                    self.flow_scroll = sel_v - 1;
                }
            } else if sel_end > self.flow_scroll + list_h {
                self.flow_scroll = sel_end.saturating_sub(list_h).min(sel_v);
            }
        }
        let max_scroll = rows.len().saturating_sub(list_h);
        if self.flow_scroll > max_scroll {
            self.flow_scroll = max_scroll;
        }

        for (line_offset, row) in rows
            .iter()
            .skip(self.flow_scroll)
            .take(list_h)
            .enumerate()
        {
            let y = area.y.saturating_add(line_offset as u16);
            let row_rect = Rect {
                x: area.x,
                y,
                width: area.width,
                height: 1,
            };
            match row {
                FlowListRow::Blank => {}
                FlowListRow::Header { kind, count } => {
                    self.render_section_header(buf, row_rect, *kind, *count, theme);
                }
                FlowListRow::Run {
                    idx,
                    group_rep,
                    is_child,
                } => {
                    if let Some(run) = self.runs.get(*idx) {
                        let is_selected = matches!(
                            self.flow_selection,
                            Some(FlowSelection::Run(ref id)) if id == &run.run_id
                        );
                        self.render_flow_row(
                            buf,
                            row_rect,
                            run,
                            *group_rep,
                            *is_child,
                            is_selected,
                            theme,
                            now_ms,
                        );
                    }
                }
                FlowListRow::WaitingGroup {
                    key,
                    count,
                    expanded,
                    latest_updated_ms,
                } => {
                    let is_selected = matches!(
                        self.flow_selection,
                        Some(FlowSelection::WaitingGroup(ref sel_key)) if sel_key == key
                    );
                    self.render_waiting_group_row(
                        buf,
                        row_rect,
                        key,
                        *count,
                        *expanded,
                        *latest_updated_ms,
                        is_selected,
                        theme,
                        now_ms,
                    );
                }
                FlowListRow::Continuation {
                    indent,
                    prefix,
                    text,
                    style,
                } => {
                    buf.set_style(row_rect, Style::default().bg(theme.bg_highlight));
                    match style {
                        ContinuationStyle::Warning => {
                            let content = format!("{}{}", " ".repeat(*indent), text);
                            let line = Line::from(Span::styled(
                                truncate_str(&content, row_rect.width as usize),
                                Style::default()
                                    .fg(theme.warning)
                                    .add_modifier(Modifier::BOLD),
                            ));
                            buf.set_line(row_rect.x, row_rect.y, &line, row_rect.width);
                        }
                        ContinuationStyle::Muted => {
                            let content = format!("{}{}", " ".repeat(*indent), text);
                            let line = Line::from(Span::styled(
                                truncate_str(&content, row_rect.width as usize),
                                Style::default()
                                    .fg(theme.gray)
                                    .add_modifier(Modifier::BOLD),
                            ));
                            buf.set_line(row_rect.x, row_rect.y, &line, row_rect.width);
                        }
                        ContinuationStyle::Preview { cursor, selected } => {
                            let w = row_rect.width as usize;
                            let pad_str = " ".repeat((*indent).min(w));
                            let rem_after_pad = w.saturating_sub(pad_str.width());
                            let prefix_cut = truncate_str(prefix, rem_after_pad);
                            let rem_after_prefix =
                                rem_after_pad.saturating_sub(prefix_cut.width());
                            let text_cut = truncate_str(text, rem_after_prefix);

                            let prefix_style = if *cursor && *selected {
                                Style::default()
                                    .fg(theme.command)
                                    .add_modifier(Modifier::BOLD)
                            } else if *cursor {
                                Style::default()
                                    .fg(theme.accent_assistant)
                                    .add_modifier(Modifier::BOLD)
                            } else if *selected {
                                Style::default()
                                    .fg(theme.command)
                                    .add_modifier(Modifier::BOLD)
                            } else {
                                Style::default().fg(theme.gray_dim)
                            };

                            let text_style = if *cursor && *selected {
                                Style::default()
                                    .fg(theme.text_primary)
                                    .add_modifier(Modifier::BOLD | Modifier::REVERSED)
                            } else if *cursor {
                                Style::default()
                                    .fg(theme.text_primary)
                                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
                            } else if *selected {
                                Style::default()
                                    .fg(theme.text_primary)
                                    .add_modifier(Modifier::REVERSED)
                            } else {
                                Style::default().fg(theme.gray)
                            };

                            let line = Line::from(vec![
                                Span::raw(pad_str),
                                Span::styled(prefix_cut, prefix_style),
                                Span::styled(text_cut, text_style),
                            ]);
                            buf.set_line(row_rect.x, row_rect.y, &line, row_rect.width);
                        }
                    }
                }
            }
        }
    }

    fn render_section_header(
        &self,
        buf: &mut Buffer,
        row: Rect,
        kind: SectionKind,
        count: usize,
        theme: &Theme,
    ) {
        let w = row.width as usize;
        if w == 0 {
            return;
        }
        let label = format!("{} {} ", kind.label(), count);
        let label_cut = truncate_str(&label, w);
        let lw = label_cut.width();
        let rule_len = w.saturating_sub(lw);
        let rule = "─".repeat(rule_len);

        let line = Line::from(vec![
            Span::styled(
                label_cut,
                Style::default()
                    .fg(kind.color(theme))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(rule, Style::default().fg(theme.gray_dim)),
        ]);
        buf.set_line(row.x, row.y, &line, row.width);
    }

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 2064-2119 of 4815 (repository grok-build)
````
    fn flow_row_base_flex_budget(&self, run: &RunSummary, w: usize, now_ms: i64) -> usize {
        let extra = self.extras.get(&run.run_id);
        let stalled = extra.map(|e| e.stalled).unwrap_or(false);
        let show_rail = w >= 48;
        let show_age = w >= 64;
        let show_rail_count = w >= 80;
        let show_duration = w >= 96;
        let show_agents = w >= 120;

        let rail_width = self.widest_rail_column(show_rail, show_rail_count);
        let agents_w = if show_agents {
            extra
                .map(|e| e.agents.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| 1 + truncate_str(s, 26).width())
                .unwrap_or(0)
        } else {
            0
        };
        let age_w = if show_age {
            1 + fmt_age(now_ms.saturating_sub(run.updated_ms)).width()
        } else {
            0
        };
        let dur_w = if show_duration {
            let end_ms = if run.status.is_live() && !stalled {
                now_ms
            } else {
                run.finished_ms.unwrap_or(run.updated_ms)
            };
            let dur_ms = (end_ms - run.started_ms).max(0) as u64;
            1 + fmt_duration(dur_ms).width()
        } else {
            0
        };

        let glyph = if stalled { "⊘" } else { run.status.glyph() };
        let prefix_w = glyph.width() + 1;
        let rail_col_w = if rail_width > 0 { 1 + rail_width } else { 0 };
        let fixed_w = prefix_w + rail_col_w + agents_w + age_w + dur_w;
        w.saturating_sub(fixed_w)
    }

    fn can_show_inline_path(&self, run: &RunSummary, w: usize, now_ms: i64) -> bool {
        if w < 120 {
            return false;
        }
        let extra = self.extras.get(&run.run_id);
        let path = format_executed_path(extra.and_then(|e| e.executed.as_deref()));
        if path.is_empty() {
            return false;
        }
        self.flow_row_base_flex_budget(run, w, now_ms) > 17
    }

    #[allow(clippy::too_many_arguments)]
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 2120-2459 of 4815 (repository grok-build)
````
    fn render_flow_row(
        &self,
        buf: &mut Buffer,
        row: Rect,
        run: &RunSummary,
        group_rep: Option<(usize, bool)>,
        is_child: bool,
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

        let extra = self.extras.get(&run.run_id);
        let stalled = extra.map(|e| e.stalled).unwrap_or(false);
        let answered = self.is_answered(run);

        // Status glyph
        let (glyph, glyph_color) = if stalled {
            ("⊘", theme.gray)
        } else if answered {
            (RunStatus::Completed.glyph(), theme.accent_success)
        } else {
            let c = match run.status {
                RunStatus::Running => theme.accent_running,
                RunStatus::Waiting => theme.warning,
                RunStatus::Completed => theme.accent_success,
                RunStatus::Failed | RunStatus::TimedOut => theme.accent_error,
                RunStatus::Unknown => theme.gray_dim,
            };
            (run.status.glyph(), c)
        };

        // Optional right/middle columns dropped by width thresholds:
        // path & agents below 120, duration below 96, step count below 80, age below 64, rail below 48.
        let show_rail = w >= 48;
        let show_age = w >= 64;
        let show_rail_count = w >= 80;
        let show_duration = w >= 96;
        let show_agents = w >= 120;
        let show_inline_path = w >= 120;

        // Build rail + executed count spans
        let mut rail_spans: Vec<Span<'static>> = Vec::new();
        let mut rail_width: usize = 0;
        if show_rail {
            if let Some(ex) = extra
                && !ex.rail.is_empty()
            {
                // An answered gate is done, so the ticks read the same state.
                let rail: Vec<NodeState> = ex
                    .rail
                    .iter()
                    .map(|&ns| {
                        if answered && ns == NodeState::Waiting {
                            NodeState::Done(Outcome::Ok)
                        } else {
                            ns
                        }
                    })
                    .collect();
                for &ns in rail.iter().take(RAIL_MARKS_CAP) {
                    let g = ns.glyph();
                    let color = match ns {
                        NodeState::Running => theme.accent_running,
                        NodeState::Waiting => theme.warning,
                        NodeState::Done(Outcome::Ok) => theme.accent_success,
                        NodeState::Done(Outcome::Failed | Outcome::TimedOut) => theme.accent_error,
                        _ => theme.gray_dim,
                    };
                    rail_width += g.width();
                    rail_spans.push(Span::styled(
                        g.to_string(),
                        Style::default().fg(color).add_modifier(base_mod),
                    ));
                }
            }
            if show_rail_count {
                let count_label =
                    executed_count_label(extra.and_then(|e| e.executed.as_deref()));
                let cnt = if rail_width > 0 {
                    format!(" {count_label}")
                } else {
                    count_label
                };
                rail_width += cnt.width();
                rail_spans.push(Span::styled(
                    cnt,
                    Style::default().fg(theme.gray).add_modifier(base_mod),
                ));
            }

            // Pad the rail+count column to the longest one shown, so the state text starts in one column.
            let widest = self.widest_rail_column(show_rail, show_rail_count);
            if widest > rail_width {
                rail_spans.push(Span::raw(" ".repeat(widest - rail_width)));
                rail_width = widest;
            }
        }

        let agents_str = if show_agents {
            extra
                .map(|e| e.agents.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| truncate_str(s, 26))
                .unwrap_or_default()
        } else {
            String::new()
        };

        let age_str = if show_age {
            fmt_age(now_ms.saturating_sub(run.updated_ms))
        } else {
            String::new()
        };

        let dur_str = if show_duration {
            let end_ms = if run.status.is_live() && !stalled {
                now_ms
            } else {
                run.finished_ms.unwrap_or(run.updated_ms)
            };
            let dur_ms = (end_ms - run.started_ms).max(0) as u64;
            fmt_duration(dur_ms)
        } else {
            String::new()
        };

        // When the modal supplies an inline preview for this selected row, avoid duplicating
        // the gate question or inline executed path on the row itself.
        let preview_replaces_row_detail = selected && self.inline_preview.is_some();
        let (raw_state_text, state_color) =
            if preview_replaces_row_detail && run.status == RunStatus::Waiting && !answered {
                let wait_target = run.waiting_on.as_deref().unwrap_or("checkpoint");
                (format!("waiting: {wait_target}"), theme.warning)
            } else {
                self.flow_state_text(run, extra, stalled, theme)
            };

        // Calculate fixed columns width:
        // "<glyph> " (2 cols) + optional gaps & columns
        let child_indent = if is_child { 2 } else { 0 };
        let base_prefix_w = glyph.width() + 1;
        let rail_col_w = if rail_width > 0 { 1 + rail_width } else { 0 };
        let agents_col_w = if !agents_str.is_empty() {
            1 + agents_str.width()
        } else {
            0
        };
        let age_col_w = if !age_str.is_empty() {
            1 + age_str.width()
        } else {
            0
        };
        let dur_col_w = if !dur_str.is_empty() {
            1 + dur_str.width()
        } else {
            0
        };

        let fixed_w = base_prefix_w + rail_col_w + agents_col_w + age_col_w + dur_col_w;
        let flex_budget = w.saturating_sub(fixed_w);

        let wrap_selected_waiting = !preview_replaces_row_detail
            && selected
            && run.status == RunStatus::Waiting
            && !answered
            && !raw_state_text.is_empty();
        let executed_path = format_executed_path(extra.and_then(|e| e.executed.as_deref()));
        let inline_path_available = !preview_replaces_row_detail
            && show_inline_path
            && !executed_path.is_empty()
            && flex_budget > 17;
        let (display_state_text, display_state_color) = if inline_path_available {
            if run.status == RunStatus::Completed || raw_state_text.is_empty() {
                (executed_path, theme.gray)
            } else if wrap_selected_waiting {
                (raw_state_text, state_color)
            } else {
                (format!("{raw_state_text} · {executed_path}"), state_color)
            }
        } else {
            (raw_state_text, state_color)
        };

        let (group_marker, group_badge) = match group_rep {
            Some((count, expanded)) => (
                if expanded { "▾ " } else { "▸ " },
                format!(" ({count})"),
            ),
            None => ("", String::new()),
        };

        // Title and state text share what is left. Every row uses the same title width, so the columns line up.
        let longest_title = self
            .runs
            .iter()
            .map(|r| r.title.width())
            .max()
            .unwrap_or(0)
            + if self.has_any_flow_group() { 6 } else { 0 };

        let (title_spans, state_str) =
            if flex_budget <= 17 || display_state_text.is_empty() && rail_width == 0 {
                let first = if wrap_selected_waiting {
                    let (first, _, _) = self.flow_question_lines(run, w, now_ms);
                    first
                } else {
                    String::new()
                };
                let avail = flex_budget.saturating_sub(child_indent);
                let combined = format!("{group_marker}{}{group_badge}", run.title);
                let cut = truncate_str(&combined, avail);
                let spans = if cut.is_empty() {
                    Vec::new()
                } else {
                    vec![Span::styled(
                        cut,
                        Style::default()
                            .fg(theme.text_primary)
                            .add_modifier(base_mod),
                    )]
                };
                (spans, first)
            } else {
                let half = (flex_budget - 1).div_euclid(2);
                let title_col = longest_title.clamp(16, half.max(16));
                let effective_title_col = title_col.saturating_sub(child_indent);
                let mut t_spans: Vec<Span<'static>> = Vec::new();
                let marker_w = group_marker.width();
                let badge_w = group_badge.width();
                let name_budget = effective_title_col.saturating_sub(marker_w + badge_w);
                let title = truncate_str(&run.title, name_budget);
                let used_w = marker_w + title.width() + badge_w;
                let pad = effective_title_col.saturating_sub(used_w);

                if !group_marker.is_empty() {
                    t_spans.push(Span::styled(
                        group_marker.to_string(),
                        Style::default().fg(theme.gray).add_modifier(base_mod),
                    ));
                }
                if !title.is_empty() {
                    t_spans.push(Span::styled(
                        title,
                        Style::default()
                            .fg(theme.text_primary)
                            .add_modifier(base_mod),
                    ));
                }
                if !group_badge.is_empty() {
                    t_spans.push(Span::styled(
                        group_badge,
                        Style::default().fg(theme.gray).add_modifier(base_mod),
                    ));
                }
                if pad > 0 {
                    t_spans.push(Span::raw(" ".repeat(pad)));
                }

                let state = if wrap_selected_waiting {
                    let (first, _, _) = self.flow_question_lines(run, w, now_ms);
                    first
                } else {
                    truncate_str(&display_state_text, flex_budget - 1 - title_col)
                };
                (t_spans, state)
            };

        let mut spans: Vec<Span<'static>> = Vec::new();
        if child_indent > 0 {
            spans.push(Span::raw(" ".repeat(child_indent)));
        }
        spans.push(Span::styled(
            format!("{glyph} "),
            Style::default().fg(glyph_color).add_modifier(base_mod),
        ));
        spans.extend(title_spans);
        if !rail_spans.is_empty() {
            spans.push(Span::raw(" "));
            spans.extend(rail_spans);
        }
        if !state_str.is_empty() {
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                state_str,
                Style::default()
                    .fg(display_state_color)
                    .add_modifier(base_mod),
            ));
        }

        // Right-aligned metadata columns (agents, age, duration) so rows align cleanly
        let mut right_spans: Vec<Span<'static>> = Vec::new();
        if !agents_str.is_empty() {
            right_spans.push(Span::raw(" "));
            right_spans.push(Span::styled(
                agents_str,
                Style::default().fg(theme.gray).add_modifier(base_mod),
            ));
        }
        if !age_str.is_empty() {
            right_spans.push(Span::raw(" "));
            right_spans.push(Span::styled(
                age_str,
                Style::default().fg(theme.gray).add_modifier(base_mod),
            ));
        }
        if !dur_str.is_empty() {
            right_spans.push(Span::raw(" "));
            right_spans.push(Span::styled(
                dur_str,
                Style::default().fg(theme.gray_dim).add_modifier(base_mod),
            ));
        }

        let left_w: usize = spans.iter().map(|s| s.content.width()).sum();
        let right_w: usize = right_spans.iter().map(|s| s.content.width()).sum();
        if right_w > 0 && left_w + right_w < w {
            spans.push(Span::raw(" ".repeat(w - left_w - right_w)));
        }
        spans.extend(right_spans);

        let line = Line::from(spans);
        buf.set_line(row.x, row.y, &line, row.width);
    }

    #[allow(clippy::too_many_arguments)]
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 2575-2668 of 4815 (repository grok-build)
````
    fn flow_question_lines(
        &self,
        run: &RunSummary,
        w: usize,
        now_ms: i64,
    ) -> (String, usize, Vec<String>) {
        let extra = self.extras.get(&run.run_id);
        let stalled = extra.map(|e| e.stalled).unwrap_or(false);
        let (raw_state_text, _) = self.flow_state_text(run, extra, stalled, &Theme::default());
        if raw_state_text.is_empty() || w == 0 {
            return (String::new(), 0, Vec::new());
        }

        let show_rail = w >= 48;
        let show_rail_count = w >= 80;
        let rail_width = self.widest_rail_column(show_rail, show_rail_count);
        let prefix_w = run.status.glyph().width() + 1;
        let rail_col_w = if rail_width > 0 { 1 + rail_width } else { 0 };
        let flex_budget = self.flow_row_base_flex_budget(run, w, now_ms);
        let longest_title = self
            .runs
            .iter()
            .map(|r| r.title.width())
            .max()
            .unwrap_or(0)
            + if self.has_any_flow_group() { 6 } else { 0 };

        if flex_budget <= 17 {
            let indent = prefix_w;
            let wrap_w = w.saturating_sub(indent).max(1);
            let mut lines = vec![String::new()];
            lines.extend(wrap_words(&raw_state_text, wrap_w));
            (String::new(), indent, lines)
        } else {
            let half = (flex_budget - 1).div_euclid(2);
            let title_col = longest_title.clamp(16, half.max(16));
            let indent = prefix_w + title_col + rail_col_w + 1;
            let state_w = (flex_budget - 1 - title_col).max(1);
            let lines = wrap_words(&raw_state_text, state_w);
            let first = lines.first().cloned().unwrap_or_default();
            (first, indent, lines)
        }
    }

    fn flow_state_text(
        &self,
        run: &RunSummary,
        extra: Option<&RowExtra>,
        stalled: bool,
        theme: &Theme,
    ) -> (String, Color) {
        if run.status == RunStatus::Waiting {
            if let Some(choice) = self.answered.get(&run.run_id) {
                let text = if choice.is_empty() {
                    "answered".to_string()
                } else {
                    format!("answered: {choice}")
                };
                return (text, theme.gray);
            }
            if let Some(q) = extra.and_then(|e| e.question.as_deref()).filter(|q| !q.is_empty()) {
                return (q.to_string(), theme.warning);
            }
            let wait_target = run.waiting_on.as_deref().unwrap_or("checkpoint");
            return (format!("waiting: {wait_target}"), theme.warning);
        }
        if stalled {
            let node = run.current_node.as_deref().unwrap_or("unknown");
            return (format!("stalled at {node}"), theme.gray);
        }
        match run.status {
            RunStatus::Running => {
                let node = run.current_node.as_deref().unwrap_or("running");
                let text = match run.status_detail.as_deref().filter(|d| !d.is_empty()) {
                    Some(detail) => format!("{node} · {detail}"),
                    None => node.to_string(),
                };
                (text, theme.accent_running)
            }
            RunStatus::Failed | RunStatus::TimedOut => {
                let err = run
                    .error
                    .as_deref()
                    .or(run.status_detail.as_deref())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| run.status.label());
                (err.to_string(), theme.accent_error)
            }
            RunStatus::Completed => ("done".to_string(), theme.gray),
            RunStatus::Waiting => unreachable!(),
            RunStatus::Unknown => (run.status.label().to_string(), theme.gray_dim),
        }
    }

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 3099-3121 of 4815 (repository grok-build)
````
fn executed_count_label(executed: Option<&[(String, Outcome)]>) -> String {
    match executed {
        None => "steps unknown".to_string(),
        Some([]) => "no steps ran".to_string(),
        Some([_]) => "1 step ran".to_string(),
        Some(steps) => format!("{} steps ran", steps.len()),
    }
}

fn format_executed_path(executed: Option<&[(String, Outcome)]>) -> String {
    let Some(steps) = executed else {
        return String::new();
    };
    if steps.is_empty() {
        return String::new();
    }
    steps
        .iter()
        .map(|(node_id, outcome)| format!("{} {node_id}", NodeState::Done(*outcome).glyph()))
        .collect::<Vec<_>>()
        .join(" → ")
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

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 3624-3677 of 4815 (repository grok-build)
````
    fn render_at_120x14_shows_tabs_needs_you_question_rail_and_count() {
        let mut state = LedgerState::new();
        state.set_runs(vec![
            make_run("r-wait", "Release pipeline", RunStatus::Waiting, 9_000),
            make_run("r-run", "Nightly bench", RunStatus::Running, 8_000),
            make_run("r-done", "Unit suite", RunStatus::Completed, 5_000),
        ]);
        let mut extras = HashMap::new();
        extras.insert(
            "r-wait".to_string(),
            RowExtra {
                rail: vec![
                    NodeState::Done(Outcome::Ok),
                    NodeState::Done(Outcome::Ok),
                    NodeState::Done(Outcome::Ok),
                    NodeState::Done(Outcome::Failed),
                    NodeState::Waiting,
                    NodeState::NotRun,
                ],
                executed: Some(vec![
                    ("plan".to_string(), Outcome::Ok),
                    ("build".to_string(), Outcome::Ok),
                    ("test".to_string(), Outcome::Ok),
                    ("lint".to_string(), Outcome::Failed),
                ]),
                agents: "grok-build · grok-4".to_string(),
                stalled: false,
                question: Some("Ship to prod?".to_string()),
                answers: None,
                flow_path: None,
            },
        );
        state.set_extras(extras);

        let theme = Theme::default();
        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 14));
        let area_ = buf.area;
        state.render(&mut buf, area_, &theme, 10_000);

        let r0 = row_text(&buf, 0);
        assert!(r0.contains("Flows 3"));
        assert!(r0.contains("Agent Turns 0"));
        assert!(r0.contains("1 needs you · 1 running"));
        assert!(r0.contains("[grouped]"));

        let full = all_text(&buf);
        assert!(full.contains("Waiting for input 1"));
        assert!(full.contains("Release pipeline"));
        assert!(full.contains("✓✓✓✗◐○ 4 steps ran"));
        assert!(full.contains("Ship to prod?"));
        assert!(full.contains("grok-build · grok-4"));
    }

    #[test]
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 2182-2203 of 3889 (repository grok-build)
````
const LEDGER_KEYS: &[(&str, &str)] = &[
    (
        "Tab / Shift+Tab",
        "Focus or leave the selected run preview (Flows); switch tabs when empty or on Agent Turns",
    ),
    ("h / l / ← / →", "Switch between Flows and Agent Turns"),
    ("j / k / ↑ / ↓", "Move selection"),
    ("g / G", "Jump to first / last row"),
    ("J / K", "Scroll the preview of the selected run"),
    ("Preview: j / k, PgUp / PgDn", "Move the preview cursor by a row / a page"),
    ("Preview: v, y / Y", "Select line range; copy exact line/range or whole preview"),
    ("Enter", "Open selected flow run, expand waiting group, or replay agent turn"),
    ("Space", "Expand or collapse a waiting or finished-run group (Flows)"),
    ("/", "Filter rows by text"),
    ("a", "Only running and waiting runs"),
    ("s", "Cycle order: grouped, recent, name"),
    ("y", "Copy selected id or path"),
    ("R", "Rescan flows and agent turns on disk"),
    ("?", "Toggle this key reference"),
    ("Esc", "End preview selection / focus, clear filter, or close modal"),
];

````

### `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` lines 268-283 of 1936 (repository grok-build)
````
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

Slice ID: packet-writer-runs-sections

You write task packets for other one-shot workers. You do not implement the
task. A worker you never talk to will receive exactly: a fixed system note, the
source excerpts you list, and the task text you write. It has no tools and
cannot ask questions. The attached examples in task-scripts/acpx-disclosure-slices.py (acpx-opening-preview,
detail-focus) are packets that were dispatched and landed; match their shape.
The objective for your packet is in objective.md and its acceptance target in
mock.txt. repo-map.md gives every item, tests included, with its line number.
mentions.md lists every line that mentions the code this change touches and
every assertion on rendered text in the ledger's tests.

Write the packet for the change in objective.md. The worker will return an
exact old/new edit list; the harness adds the edit-list format and the return
block to your task text automatically, so do not write them.

Your task text must contain, as the examples do:
- Ownership: the files, and the exact functions, structs, constants and tests the
  worker may edit; what it must not edit and why.
- Goal in the operator's terms, with the acceptance sentence.
- The behaviour contract in exact terms: the tab row text, the order, the
  header line's cells, each indented line's label, value and omission rule, the
  cut to seven, what the selected section looks like, and what the grouped
  order still shows. Give one worked example: three runs (waiting, failed,
  done) as the worker must render them in a 66-column pane.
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

Return exactly the file block below. The markdown has six sections in this order:
- `SLICE_ID:` one line, kebab-case.
- `SOURCE_RANGES:` the entries, one per line, nothing else.
- `SPEC:` the complete task text for the worker.
- `RANGE_NOTES:` one line per range saying which items it covers and why.
- `QUESTIONS:` open questions for the coordinator, or `none`.
- `REMAINING_SLICES:` one line per later packet this change still needs, in
  landing order: the functions and tests it owns and what it depends on.

Return exactly:
=== FILE: task-scripts/acpx-disclosure-review/packetgen-v2/runs-sections.packet.md ===
```markdown
<complete packet file>
```
