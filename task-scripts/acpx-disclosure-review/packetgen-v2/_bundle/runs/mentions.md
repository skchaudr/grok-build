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
