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
