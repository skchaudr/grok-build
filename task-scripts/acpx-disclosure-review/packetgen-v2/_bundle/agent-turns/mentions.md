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
