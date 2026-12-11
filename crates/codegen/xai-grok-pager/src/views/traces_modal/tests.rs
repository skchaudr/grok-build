use super::*;

fn row(source: &str, path: &str) -> SessionRow {
    SessionRow {
        id: "x".into(),
        source: source.into(),
        title: "t".into(),
        file_path: path.into(),
        model: None,
        cwd: None,
        started_at: None,
        updated_at: None,
        event_count: 0,
        user_count: 0,
        assistant_count: 0,
        tool_count: 0,
        error_count: 0,
        input_tokens: None,
        output_tokens: None,
        duration_ms: None,
        status: Status::Unknown,
        parent_id: None,
        label: None,
        agent_type: None,
        now: None,
        last_event_at: None,
        children: 0,
        failed: false,
        host: None,
        ..Default::default()
    }
}

#[test]
fn resume_targets() {
    let c = resume_target(&row("claude", "/h/.claude/projects/-w/3a680ac6-2551-4c67-88d3-a18d8b3bbe73.jsonl")).unwrap();
    assert_eq!(c.native_id, "3a680ac6-2551-4c67-88d3-a18d8b3bbe73");
    let x = resume_target(&row("codex", "/h/.codex/sessions/2026/06/06/rollout-2026-06-06T16-07-29-019e9f31-031e-7fb0-9562-b793939a558a.jsonl")).unwrap();
    assert_eq!(x.native_id, "019e9f31-031e-7fb0-9562-b793939a558a");
    let g = resume_target(&row("grok", "/h/.grok/sessions/%2Fw/01a10b35-4b73-7903-a589-181aba7b40f5/chat_history.jsonl")).unwrap();
    assert_eq!(g.native_id, "01a10b35-4b73-7903-a589-181aba7b40f5");
    assert_eq!(resume_target(&row("dsh", "/h/.dsh/sessions/a/b/session.v2.jsonl.zstd")), None);
    assert_eq!(resume_target(&row("bb", "/h/.bb/bb.db#thr_x")), None);
    assert_eq!(source_label("bb"), "bb");
}

#[test]
fn resume_actions_copy_commands() {
    let cmd = |source: &str, path: &str, cwd: Option<&str>| {
        let mut r = row(source, path);
        r.cwd = cwd.map(Into::into);
        resume_action(&r)
    };
    let copy = |s: &str| Some(ResumeAction::CopyCommand(s.into()));
    assert_eq!(cmd("pi", "/h/.pi/s/a.jsonl", Some("/w")), copy("cd /w && pi --session /h/.pi/s/a.jsonl"));
    assert_eq!(cmd("omp", "/h/.omp/s/a.jsonl", Some("/w")), copy("cd /w && omp --resume /h/.omp/s/a.jsonl"));
    assert_eq!(cmd("pi", "/h/.pi/s/a.jsonl", None), copy("pi --session /h/.pi/s/a.jsonl"));
    assert_eq!(cmd("pi", "/h/my s/a.jsonl", Some("/w x")), copy("cd '/w x' && pi --session '/h/my s/a.jsonl'"));
    assert_eq!(
        cmd("cursor", "/h/.cursor/projects/p/agent-transcripts/c1/c1.jsonl", Some("/w")),
        copy("cursor-agent --resume c1")
    );
    assert!(matches!(cmd("claude", CLAUDE_PATH, None), Some(ResumeAction::InPager(_))));
    assert_eq!(cmd("dsh", DSH_PATH, None), None);
    assert_eq!(cmd("bb", "/h/.bb/bb.db#thr_x", None), None);
}

#[test]
fn r_copies_pi_command_and_reports_it() {
    let mut state = list_state("pi", PI_PATH, vec![]);
    state.sessions[0].cwd = Some("/w".into());
    state.rebuild_ledger();
    let want = "cd /w && pi --session /h/.pi/sessions/synthetic-pi.jsonl";
    match handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE)) {
        InputOutcome::Action(Action::TracesCopy { text }) => assert_eq!(text, want),
        _ => panic!("r on a pi row must copy"),
    }
    state.report_copy(&crate::clipboard::CopyDelivery::Clipboard {
        result: crate::clipboard::CopyResult {
            message: "Copied",
            message_lead: "Copied",
            ticks: 30,
            delivery: crate::clipboard::ClipboardDelivery::Confirmed,
        },
        file: None,
    });
    assert_eq!(state.status.as_deref(), Some(&*format!("copied: {want}")));
}

#[test]
fn r_on_a_claude_row_asks_first_and_y_copies_its_command() {
    let mut state = list_state("claude", CLAUDE_PATH, vec![]);
    state.sessions[0].cwd = Some("/w".into());
    state.rebuild_ledger();
    let key = |state: &mut TracesModalState, c: char| handle_traces_key(state, &KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    assert!(matches!(key(&mut state, 'r'), InputOutcome::Changed), "the first r only warns");
    assert!(state.warning().is_some_and(|s| s.contains("in grok") && s.contains("model turn")), "{:?}", state.warning());
    assert!(matches!(key(&mut state, 'r'), InputOutcome::Action(Action::TracesResume { .. })), "the second r resumes");
    key(&mut state, 'r');
    key(&mut state, 'j');
    assert!(state.warning().is_none(), "any other key dismisses the warning");
    match key(&mut state, 'y') {
        InputOutcome::Action(Action::TracesCopy { text }) => {
            assert!(text.contains("Id: 3a680ac6-2551-4c67-88d3-a18d8b3bbe73") && text.contains("Project: /w"), "{text}")
        }
        _ => panic!("y copies the session's details"),
    }
}

#[test]
fn slash_searches_the_board_and_esc_clears_before_leaving() {
    let mut state = list_state("claude", CLAUDE_PATH, vec![]);
    state.board = Some(board::Board::new());
    let press = |state: &mut TracesModalState, code: KeyCode| handle_traces_key(state, &KeyEvent::new(code, KeyModifiers::NONE));
    press(&mut state, KeyCode::Char('/'));
    assert_eq!(state.typing, Typing::Ledger);
    for c in "codex".chars() {
        press(&mut state, KeyCode::Char(c));
    }
    press(&mut state, KeyCode::Enter);
    assert_eq!((state.typing, state.query.as_str()), (Typing::No, "codex"));
    assert!(wants_esc(&state), "Esc clears the search first");
    press(&mut state, KeyCode::Esc);
    assert!(state.query.is_empty() && !wants_esc(&state), "then Esc may leave");
}

#[test]
fn r_without_action_says_so_and_hides_hint() {
    let mut state = list_state("dsh", DSH_PATH, vec![]);
    match handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE)) {
        InputOutcome::Action(Action::TracesNotice { text }) => assert_eq!(text, "no resume command for dsh"),
        _ => panic!("r on dsh must notice"),
    }
    assert!(!hint_labels(&state, u16::MAX).contains(&"r resume"));
}

fn hint_labels(state: &TracesModalState, width: u16) -> Vec<&'static str> {
    shortcuts(state, width).iter().map(|sc| sc.label).collect()
}

fn list_state(source: &str, path: &str, hosts: Vec<String>) -> TracesModalState {
    let mut state = TracesModalState::open_with_hosts(None, hosts);
    state.mode = Mode::List;
    if !source.is_empty() {
        state.sessions = vec![row(source, path)];
        state.rebuild_ledger();
    }
    state
}

/// Synthetic paths only. Claude and grok resolve a resume target; pi and dsh do not.
const CLAUDE_PATH: &str = "/h/.claude/projects/-w/3a680ac6-2551-4c67-88d3-a18d8b3bbe73.jsonl";
const GROK_PATH: &str = "/h/.grok/sessions/%2Fw/01a10b35-4b73-7903-a589-181aba7b40f5/chat_history.jsonl";
const PI_PATH: &str = "/h/.pi/sessions/synthetic-pi.jsonl";
const DSH_PATH: &str = "/h/.dsh/sessions/a/b/session.v2.jsonl.zstd";

#[test]
fn hint_bar_lists_only_keys_that_work() {
    let has = |state: &TracesModalState, label: &'static str| hint_labels(state, u16::MAX).contains(&label);

    let empty = list_state("", "", vec![]);
    assert!(!has(&empty, "H host"), "no hosts configured");
    assert!(!has(&empty, "r resume"), "nothing selected");
    assert!(has(&empty, "g/G ends"));

    let hosts_only = list_state("", "", vec!["user@synthetic".into()]);
    assert!(has(&hosts_only, "H host"));
    assert!(!has(&hosts_only, "r resume"));

    let pi = list_state("pi", PI_PATH, vec!["user@synthetic".into()]);
    assert!(has(&pi, "H host"));
    assert!(has(&pi, "r resume"), "pi copies a command");
    assert!(has(&pi, "g/G ends"));

    let claude = list_state("claude", CLAUDE_PATH, vec![]);
    assert!(!has(&claude, "H host"));
    assert!(has(&claude, "r resume"));

    let claude_hosts = list_state("claude", CLAUDE_PATH, vec!["user@synthetic".into()]);
    assert!(has(&claude_hosts, "H host"));
    assert!(has(&claude_hosts, "r resume"));
    assert!(has(&claude_hosts, "g/G ends"));

    let mut dsh = TracesModalState::open_with_hosts(None, vec![]);
    dsh.mode = Mode::Trajectory;
    dsh.session = Some(row("dsh", DSH_PATH));
    assert!(!has(&dsh, "r resume"), "dsh has no resume target");
    assert!(has(&dsh, "g/G ends"));

    let mut grok = TracesModalState::open_with_hosts(None, vec![]);
    grok.mode = Mode::Trajectory;
    grok.session = Some(row("grok", GROK_PATH));
    assert!(has(&grok, "r resume"));
    assert!(has(&grok, "g/G ends"));

    let prompt = trajectory(vec![ev(1, "message", "user", "synthetic prompt")]);
    assert!(prompt.turn_prompt_text().is_some(), "y copies only from a prompt row");
    assert!(has(&prompt, "y copy"));

    let mut live = TracesModalState::open_with_hosts(None, vec![]);
    live.mode = Mode::Live;
    live.set_live(
        vec![
            LiveRow {
                session_id: "root".into(),
                source: "claude".into(),
                title: "parent".into(),
                state: LiveState::Working,
                text: "synthetic".into(),
                age_ms: 1_000,
                ..Default::default()
            },
            LiveRow {
                session_id: "kid".into(),
                parent_id: Some("root".into()),
                source: "claude".into(),
                title: "child".into(),
                label: Some("child".into()),
                state: LiveState::Working,
                text: "synthetic".into(),
                age_ms: 500,
                ..Default::default()
            },
        ],
        vec![],
    );
    live.live_sel = Some("root".into());
    let folded = handle_traces_key(&mut live, &KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
    assert!(matches!(folded, InputOutcome::Changed), "c folds the open root");
    live.live_sel = Some("root".into());
    assert!(has(&live, "c fold"));
    assert!(has(&live, "o open"));
    assert!(!has(&live, "q back"), "q stays unlisted");
}

#[test]
fn hint_bar_drops_overflow_keys_in_order() {
    let mut state = tree_state(&[("r", None), ("c", Some("r"))]);
    state.hosts = vec!["user@synthetic".into()];
    let wide = hint_labels(&state, 400);
    assert!(wide.contains(&"E all") && wide.contains(&"</> more/less") && wide.contains(&"x errors"));
    assert!(wide.contains(&"S cass search"));
    assert!(modal_window::shortcuts_rows_needed(&shortcuts(&state, 400), 400) <= 2);

    let mid = hint_labels(&state, 110);
    assert!(!mid.contains(&"S cass search"), "the cass search hint drops before any older one");
    assert!(!mid.contains(&"E all"), "E drops next");
    assert!(mid.contains(&"</> more/less"));
    assert!(mid.contains(&"x errors"));
    assert!(mid.contains(&"H host") && mid.contains(&"r resume") && mid.contains(&"g/G ends"));
    assert!(modal_window::shortcuts_rows_needed(&shortcuts(&state, 110), 110) <= 2);

    let tight = hint_labels(&state, 100);
    assert!(!tight.contains(&"E all") && !tight.contains(&"</> more/less"));
    assert!(tight.contains(&"x errors"), "x drops after E and </>");
    assert!(modal_window::shortcuts_rows_needed(&shortcuts(&state, 100), 100) <= 2);

    let mut grok = TracesModalState::open_with_hosts(None, vec![]);
    grok.mode = Mode::Trajectory;
    grok.session = Some(row("grok", GROK_PATH));
    let traj = hint_labels(&grok, 90);
    assert!(!traj.contains(&"E all") && !traj.contains(&"</> more/less"));
    assert!(traj.contains(&"n noise"), "n drops after </>");
    assert!(traj.contains(&"g/G ends") && traj.contains(&"r resume"));
    assert!(modal_window::shortcuts_rows_needed(&shortcuts(&grok, 90), 90) <= 2);
}

fn line(ts: &str, text: &str) -> String {
    format!("{{\"type\":\"message\",\"timestamp\":\"{ts}\",\"message\":{{\"role\":\"user\",\"content\":\"{text}\"}}}}\n")
}

/// Three pi sessions (a < b < c by time), indexed, with a modal and a writer handle on one db.
fn live_fixture() -> (tempfile::TempDir, [xai_grok_traces::Root; 1], TraceIndex, TracesModalState) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("pi");
    std::fs::create_dir_all(&dir).unwrap();
    for (n, ts) in [("a", "2026-10-01T00:00:01Z"), ("b", "2026-10-01T00:00:02Z"), ("c", "2026-10-01T00:00:03Z")] {
        std::fs::write(dir.join(format!("{n}.jsonl")), line(ts, &format!("task {n}"))).unwrap();
    }
    let roots = [xai_grok_traces::Root {
        id: "pi".into(),
        source: "pi".into(),
        path: dir,
        format: xai_grok_traces::Format::Jsonl,
        file_name: None,
    }];
    let db = tmp.path().join("idx/t.sqlite");
    let mut writer = TraceIndex::open(&db).unwrap();
    writer.scan(&roots).unwrap();
    let mut state = TracesModalState::open_with_hosts(Some(TraceIndex::open(&db).unwrap()), vec![]);
    // One-line fixtures count as trivial; this fixture is about ordering and live updates.
    state.show_all = true;
    state.refresh();
    (tmp, roots, writer, state)
}

fn hook(writer: &mut TraceIndex, roots: &[xai_grok_traces::Root], file: &std::path::Path, append: &str) {
    use std::io::Write;
    std::fs::OpenOptions::new().append(true).open(file).unwrap().write_all(append.as_bytes()).unwrap();
    let payload = format!(r#"{{"hook_event_name":"PostToolUse","transcript_path":"{}"}}"#, file.display());
    xai_grok_traces::hook::ingest(writer, roots, xai_grok_traces::hook::extract("pi", payload.as_bytes())).unwrap();
}

fn titles(state: &TracesModalState) -> Vec<&str> {
    state.sessions.iter().map(|s| s.title.as_str()).collect()
}

/// Polls until the worker's snapshot (if one was started) has been applied; true if anything redrew.
fn settle(state: &mut TracesModalState) -> bool {
    let mut redraw = state.poll_live();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while state.inflight.is_some() && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(5));
        redraw |= state.poll_live();
    }
    redraw
}

#[test]
fn live_poll_keeps_selection_by_session_id() {
    let (_tmp, roots, mut writer, mut state) = live_fixture();
    assert_eq!(titles(&state), ["task c", "task b", "task a"]);
    assert!(!state.live);
    state.selected = 1;
    assert!(!state.poll_live(), "nothing changed");

    let a = roots[0].path.join("a.jsonl");
    hook(&mut writer, &roots, &a, &line("2026-10-01T00:00:09Z", "later"));
    assert!(settle(&mut state));
    assert_eq!(titles(&state), ["task a", "task c", "task b"], "a moved to the top");
    assert_eq!((state.selected, state.selected_session().unwrap().title.as_str()), (2, "task b"));
    assert!(state.live, "fresh receipt shows the live marker");
    assert!(state.poll_live_at(i64::MAX / 2), "marker flips off after the window");
    assert!(!state.live);
}

#[test]
fn live_poll_appends_events_and_follows_the_bottom() {
    let (_tmp, roots, mut writer, mut state) = live_fixture();
    let a = roots[0].path.join("a.jsonl");
    state.selected = 2; // task a
    state.open_selected();
    assert_eq!(state.events.len(), 1);
    state.goto(state.oshown.len() - 1);

    hook(&mut writer, &roots, &a, &line("2026-10-01T00:00:05Z", "second"));
    assert!(settle(&mut state));
    assert_eq!((state.events.len(), state.selected_event()), (2, Some(1)), "at the bottom: follows");

    state.goto(0);
    hook(&mut writer, &roots, &a, &line("2026-10-01T00:00:06Z", "third"));
    assert!(settle(&mut state));
    assert_eq!((state.events.len(), state.selected_event()), (3, Some(0)), "mid-list: stays put");
}

/// `TRACES_DB=<copy of traces.sqlite> cargo test -p xai-grok-pager --lib traces_perf -- --ignored --nocapture`
#[test]
#[ignore = "profiling against a real index"]
fn traces_perf() {
    let Some(db) = std::env::var_os("TRACES_DB") else { return };
    let t = |label: &str, f: &mut dyn FnMut()| {
        let start = std::time::Instant::now();
        f();
        eprintln!("{label:<28} {:>8.2} ms", start.elapsed().as_secs_f64() * 1e3);
    };
    if std::env::var_os("TRACES_SCAN").is_some() {
        let mut w = TraceIndex::open(std::path::Path::new(&db)).unwrap();
        t("scan (background thread)", &mut || {
            w.scan(&xai_grok_traces::user_roots()).unwrap();
        });
    }
    let mut state = None;
    t("open (ledger query)", &mut || state = Some(TracesModalState::open_with_hosts(Some(TraceIndex::open(std::path::Path::new(&db)).unwrap()), vec![])));
    let mut state = state.unwrap();
    eprintln!("ledger items {} roots {}", state.ledger.len(), state.sessions.len());
    t("render ledger (warm theme)", &mut || {
        draw(&mut state, 200, 50);
    });
    t("poll, nothing changed", &mut || {
        state.poll_live();
    });
    t("render ledger 200x50", &mut || {
        draw(&mut state, 200, 50);
    });
    t("reload_sessions (sync)", &mut || state.reload_sessions());
    state.watermark = -1;
    t("poll, index changed (UI)", &mut || {
        state.poll_live();
    });
    t("  worker settle", &mut || {
        settle(&mut state);
    });
    // The biggest session by events.
    let big = state.index.as_ref().unwrap().list_sessions(&SessionFilter { sort: Sort::Events, limit: 1, ..Default::default() }).unwrap();
    let Some(big) = big.into_iter().next() else { return };
    eprintln!("biggest: {} events", big.event_count);
    t("open_session (big)", &mut || state.open_session(big.clone()));
    eprintln!("trajectory events {}", state.events.len());
    t("render trajectory 200x50", &mut || {
        draw(&mut state, 200, 50);
    });
    t("load_events (poll path)", &mut || state.load_events());
}

#[test]
fn formats() {
    assert_eq!(fmt_duration(Some(61_000)), "1m01s");
    assert_eq!(fmt_tokens(Some(12_345)), "12.3k");
    assert_eq!(
        [3_000, 42_000, 180_000, 7_200_000, 5 * 86_400_000].map(fmt_age),
        ["now", "42s", "3m", "2h", "5d"]
    );
}

#[test]
fn names_lose_wrapper_noise() {
    let mut r = row("claude", "/p/a.jsonl");
    r.title = "<command-message>## Fix the index</command-message>".into();
    assert_eq!(clean_name(&r), "Fix the index");
    r.label = Some("  Explore index code ".into());
    assert_eq!(clean_name(&r), "Explore index code", "dispatch label beats title");
    r.label = None;
    r.title = "chat_history.jsonl".into();
    r.cwd = Some("/w/proj/".into());
    assert_eq!(clean_name(&r), "proj session");
}

const PID: &str = "0b7e1c2a-0000-4000-8000-0000000000aa";

fn jl(lines: &[&str]) -> String {
    lines.join("\n") + "\n"
}

/// A Claude parent that dispatched one Agent, its subagent transcript and meta, indexed; a modal on the same db.
fn claude_fixture() -> (tempfile::TempDir, TracesModalState) {
    let tmp = tempfile::tempdir().unwrap();
    let proj = tmp.path().join("claude/-w");
    let subs = proj.join(PID).join("subagents");
    std::fs::create_dir_all(&subs).unwrap();
    std::fs::write(
        proj.join(format!("{PID}.jsonl")),
        jl(&[
            r#"{"type":"file-history-snapshot","timestamp":"2026-10-01T00:00:00Z","snapshot":{}}"#,
            r#"{"type":"user","timestamp":"2026-10-01T00:00:01Z","cwd":"/w","message":{"role":"user","content":"index everything please"}}"#,
            r#"{"type":"assistant","timestamp":"2026-10-01T00:00:02Z","message":{"role":"assistant","model":"claude-opus-5-5","content":[{"type":"tool_use","name":"Agent","input":{"description":"Explore index code","subagent_type":"Explore","prompt":"look at the index"}}]}}"#,
            r#"{"type":"user","timestamp":"2026-10-01T00:00:09Z","message":{"role":"user","content":[{"type":"tool_result","content":"found it"}]}}"#,
            r#"{"type":"assistant","timestamp":"2026-10-01T00:00:10Z","message":{"role":"assistant","content":"all done here"}}"#,
        ]),
    )
    .unwrap();
    std::fs::write(
        subs.join("agent-x.jsonl"),
        jl(&[
            r#"{"type":"user","timestamp":"2026-10-01T00:00:03Z","message":{"role":"user","content":"look at the index and report"}}"#,
            r#"{"type":"assistant","timestamp":"2026-10-01T00:00:04Z","message":{"role":"assistant","content":[{"type":"tool_use","name":"Bash","input":{"command":"rg index"}}]}}"#,
            r#"{"type":"user","timestamp":"2026-10-01T00:00:05Z","message":{"role":"user","content":[{"type":"tool_result","content":"ok"}]}}"#,
            r#"{"type":"assistant","timestamp":"2026-10-01T00:00:08Z","message":{"role":"assistant","content":"the index lives in index.rs"}}"#,
        ]),
    )
    .unwrap();
    std::fs::write(subs.join("agent-x.meta.json"), r#"{"agentType":"Explore","description":"Explore index code"}"#).unwrap();
    let roots = [xai_grok_traces::Root {
        id: "claude-projects".into(),
        source: "claude".into(),
        path: tmp.path().join("claude"),
        format: xai_grok_traces::Format::Jsonl,
        file_name: None,
    }];
    let db = tmp.path().join("idx/t.sqlite");
    TraceIndex::open(&db).unwrap().scan(&roots).unwrap();
    let state = TracesModalState::open_with_hosts(Some(TraceIndex::open(&db).unwrap()), vec![]);
    (tmp, state)
}

fn press(state: &mut TracesModalState, code: KeyCode) {
    handle_traces_key(state, &KeyEvent::new(code, KeyModifiers::NONE));
}

fn draw(state: &mut TracesModalState, w: u16, h: u16) -> String {
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    let theme = Theme::current();
    match state.mode {
        Mode::Trajectory => render_trajectory(&mut buf, area, state, &theme),
        Mode::Inspector => render_inspector(&mut buf, area, state, &theme),
        _ => render_ledger(&mut buf, area, state, &theme),
    }
    (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect::<Vec<_>>().join("\n")
}

/// Right-aligned flag text on the ledger header (tabs sit on the left, padded by spaces).
fn header_flags(screen: &str) -> String {
    let line = screen.lines().next().unwrap_or("").trim_end();
    match line.rfind("   ") {
        Some(i) => line[i..].trim().to_string(),
        None => line.trim().to_string(),
    }
}

#[test]
fn ledger_flags_omit_default_sort() {
    let mut state = TracesModalState::open_with_hosts(None, vec![]);
    state.scanning = false;
    let flags = header_flags(&draw(&mut state, 160, 12));
    assert!(flags.contains("0 sessions"), "{flags}");
    assert!(!flags.contains("sort:"), "{flags}");

    state.sort = Sort::Events;
    let flags = header_flags(&draw(&mut state, 160, 12));
    assert!(flags.contains("sort:events"), "{flags}");

    state.errors_only = true;
    let flags = header_flags(&draw(&mut state, 160, 12));
    let errors_at = flags.find("errors").unwrap_or_else(|| panic!("{flags}"));
    let sort_at = flags.find("sort:events").unwrap_or_else(|| panic!("{flags}"));
    let counts_at = flags.rfind("0 sessions").unwrap_or_else(|| panic!("{flags}"));
    assert!(errors_at < sort_at && sort_at < counts_at, "{flags}");
    assert!(flags.ends_with("0 sessions"), "{flags}");
}

#[test]
fn ledger_nests_subagents_under_their_parent() {
    let (_tmp, mut state) = claude_fixture();
    assert_eq!(state.sessions.len(), 1, "roots only by default");
    assert_eq!(state.ledger.len(), 2, "parent then its child");
    assert!(matches!(&state.nodes[state.ledger[1]].item, Item::Row { row } if row.parent_id.is_some()));
    let screen = draw(&mut state, 140, 20);
    assert!(screen.lines().any(|l| l.contains("└─") && l.contains("Explore index code")), "{screen}");
    assert!(screen.contains("index everything please"), "{screen}");
    assert!(screen.contains("2 sessions"), "{screen}");

    // `a` flattens: no tree prefixes, both sessions are plain rows.
    press(&mut state, KeyCode::Char('a'));
    assert!(state.show_all);
    assert_eq!(state.sessions.len(), 2);
    assert!(!draw(&mut state, 140, 20).contains("└─"));
}

#[test]
fn ctrl_and_alt_chords_do_not_fire_nav_letters() {
    let (_tmp, mut state) = claude_fixture();
    let before = state.show_all;
    handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('a'), KeyModifiers::ALT));
    assert_eq!(state.show_all, before);
    press(&mut state, KeyCode::Char('x'));
    assert!(state.errors_only);
    handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL));
    assert!(state.errors_only, "Ctrl+X must not toggle the errors filter");
}

#[test]
fn many_children_collapse_until_expanded() {
    let (_tmp, mut state) = claude_fixture();
    let kid = match &state.nodes[state.ledger[1]].item {
        Item::Row { row } => row.clone(),
        _ => unreachable!(),
    };
    let parent = state.sessions[0].id.clone();
    state.children.insert(parent.clone(), (0..9).map(|i| SessionRow { id: format!("k{i}"), ..kid.clone() }).collect());
    state.rebuild_ledger();
    assert_eq!(state.ledger.len(), 1 + MAX_KIDS + 1);
    assert!(matches!(state.nodes[*state.ledger.last().unwrap()].item, Item::More { hidden: 3, .. }));
    assert!(draw(&mut state, 140, 20).contains("+3 more"));
    state.selected = state.ledger.len() - 1;
    press(&mut state, KeyCode::Enter);
    assert_eq!(state.mode, Mode::List, "Enter on +N more expands instead of opening");
    assert_eq!(state.ledger.len(), 1 + 9);
}

/// A ledger from `(id, parent)` edges; parents must come before their children.
fn tree_state(edges: &[(&str, Option<&str>)]) -> TracesModalState {
    let mut state = TracesModalState::open_with_hosts(None, vec![]);
    let mut children: HashMap<String, Vec<SessionRow>> = HashMap::new();
    for &(id, parent) in edges {
        let r = SessionRow { id: id.into(), title: format!("task {id}"), ..row("claude", "/h/x.jsonl") };
        match parent {
            None => state.sessions.push(r),
            Some(p) => children.entry(p.into()).or_default().push(r),
        }
    }
    state.children = children;
    state.rebuild_ledger();
    state
}

/// Session ids of the visible ledger lines, in order.
fn shown(state: &TracesModalState) -> Vec<String> {
    state.ledger.iter().map(|&n| state.tree.nodes[n].key.clone()).collect()
}

fn select(state: &mut TracesModalState, id: &str) {
    state.selected = state.position_of(id).expect("row is shown");
}

#[test]
fn nested_tree_renders_and_folds() {
    // r ─┬─ c1 ── g1 ── gg1
    //    └─ c2
    let mut state = tree_state(&[("r", None), ("c1", Some("r")), ("g1", Some("c1")), ("gg1", Some("g1")), ("c2", Some("r"))]);
    assert_eq!(shown(&state), ["r", "c1", "c2"], "roots open, deeper parents start folded");
    let screen = draw(&mut state, 140, 20);
    assert!(screen.lines().any(|l| l.contains("├─ ›") && l.contains("(+2)")), "{screen}");

    select(&mut state, "c1");
    press(&mut state, KeyCode::Char('l'));
    assert_eq!(shown(&state), ["r", "c1", "g1", "c2"]);
    select(&mut state, "g1");
    press(&mut state, KeyCode::Right);
    assert_eq!(shown(&state), ["r", "c1", "g1", "gg1", "c2"]);
    let screen = draw(&mut state, 140, 20);
    assert!(screen.lines().any(|l| l.contains("│     └─") && l.contains("task gg1")), "{screen}");

    // `h` on a leaf selects its parent; on an open parent it folds; on a folded one it moves up.
    select(&mut state, "gg1");
    press(&mut state, KeyCode::Char('h'));
    assert_eq!(state.selected_session().unwrap().id, "g1");
    assert_eq!(shown(&state), ["r", "c1", "g1", "gg1", "c2"], "parent stays open");
    press(&mut state, KeyCode::Char('h'));
    assert_eq!(shown(&state), ["r", "c1", "g1", "c2"], "open parent folds");
    assert_eq!(state.selected_session().unwrap().id, "g1");
    press(&mut state, KeyCode::Char('h'));
    assert_eq!(state.selected_session().unwrap().id, "c1", "folded parent: selection moves up");
    press(&mut state, KeyCode::Char('e'));
    assert_eq!(shown(&state), ["r", "c1", "c2"], "e folds the open node");
    let screen = draw(&mut state, 140, 20);
    assert!(screen.lines().any(|l| l.contains("├─ ›") && l.contains("task c1") && l.contains("(+2)")), "{screen}");
}

#[test]
fn angle_brackets_fold_a_subtree_and_leave_siblings_alone() {
    let mut state = tree_state(&[
        ("r", None),
        ("c1", Some("r")),
        ("g1", Some("c1")),
        ("gg1", Some("g1")),
        ("c2", Some("r")),
        ("r2", None),
        ("s1", Some("r2")),
        ("s1a", Some("s1")),
    ]);
    assert_eq!(shown(&state), ["r", "c1", "c2", "r2", "s1"]);
    press(&mut state, KeyCode::Char('E'));
    assert_eq!(shown(&state).len(), 8, "E expands everything when anything is folded");

    select(&mut state, "c1");
    press(&mut state, KeyCode::Char('<'));
    assert_eq!(shown(&state), ["r", "c1", "c2", "r2", "s1", "s1a"], "< folds c1 and g1, nothing else");

    select(&mut state, "r2");
    press(&mut state, KeyCode::Char('<'));
    assert_eq!(shown(&state), ["r", "c1", "c2", "r2"], "< on r2 folds its branch only");

    select(&mut state, "r");
    press(&mut state, KeyCode::Char('>'));
    assert_eq!(shown(&state), ["r", "c1", "g1", "gg1", "c2", "r2"], "> opens r's branch; r2 stays folded");

    press(&mut state, KeyCode::Char('E'));
    assert_eq!(shown(&state).len(), 8, "E expands everything since r2 is folded");
}

#[test]
fn selection_and_folds_survive_a_live_requery() {
    let mut state = tree_state(&[("r", None), ("c1", Some("r")), ("g1", Some("c1")), ("c2", Some("r"))]);
    select(&mut state, "c1");
    press(&mut state, KeyCode::Char('e'));
    assert_eq!(shown(&state), ["r", "c1", "g1", "c2"]);
    select(&mut state, "c2");

    // A requery that adds a root in front of the others.
    let mut sessions = vec![SessionRow { id: "new".into(), ..state.sessions[0].clone() }];
    sessions.extend(state.sessions.clone());
    let snap = Snapshot { generation: state.generation, ledger: Ok((sessions, state.children.clone())), trajectory: None };
    assert!(state.apply(snap));
    assert_eq!(state.selected_session().unwrap().id, "c2", "selection follows its session id");
    assert_eq!(shown(&state), ["new", "r", "c1", "g1", "c2"], "c1 stays expanded");
}

#[test]
fn noise_is_hidden_until_n() {
    let (_tmp, mut state) = claude_fixture();
    state.open_selected();
    assert_eq!(state.mode, Mode::Trajectory);
    assert!(state.events.iter().all(|e| !e.noise), "no noise rows by default");
    let quiet = state.events.len();
    press(&mut state, KeyCode::Char('n'));
    assert!(state.include_noise);
    assert!(state.events.len() > quiet && state.events.iter().any(|e| e.noise), "n shows the snapshot row");
    assert!(draw(&mut state, 140, 24).contains("noise shown"));
    press(&mut state, KeyCode::Char('n'));
    assert_eq!(state.events.len(), quiet);
}

#[test]
fn results_fold_into_their_call_and_agent_rows_open_the_child() {
    let (_tmp, mut state) = claude_fixture();
    let parent = state.selected_session().unwrap().id.clone();
    state.open_selected();
    assert!(state.hidden.iter().zip(&state.events).all(|(&h, e)| h || !is_result(e)), "adjacent results are hidden");
    assert!(shown_events(&state).iter().all(|&i| !is_result(&state.events[i])), "and get no row of their own");
    let at = state.events.iter().position(is_dispatch).expect("an Agent row");
    assert!(matches!(&state.folded[at], Some(Fold { error: false, .. })));
    state.sel = Some(OutlineKey::Ev(state.events[at].line));
    let screen = draw(&mut state, 140, 24);
    assert!(screen.contains("Agent  Explore index code"), "{screen}");
    assert!(screen.contains("→ Explore index code") && screen.contains("✓"), "{screen}");

    press(&mut state, KeyCode::Enter);
    let child = state.session.clone().unwrap();
    assert_eq!((state.mode, child.parent_id.as_deref()), (Mode::Trajectory, Some(parent.as_str())));
    let screen = draw(&mut state, 140, 24);
    assert!(screen.contains("rg index") && screen.contains("↑ "), "child shows its tool and its parent\n{screen}");

    press(&mut state, KeyCode::Esc);
    assert_eq!(state.session.as_ref().unwrap().id, parent, "Esc returns to the parent");
    assert_eq!(state.selected_event(), Some(at), "at the row we left");
    press(&mut state, KeyCode::Esc);
    assert_eq!(state.mode, Mode::List);
}

#[test]
fn remote_rows_merge_and_render_with_a_host() {
    let (_tmp, mut state) = claude_fixture();
    state.hosts = vec!["sab@sab-air".into()];
    let mut r = row("codex", "/remote/x.jsonl");
    r.id = "sab-air:codex:abc".into();
    r.title = "remote refactor job".into();
    r.host = Some("sab-air".into());
    r.updated_at = Some(i64::MAX / 4);
    r.status = Status::Active;
    let mut kid = r.clone();
    kid.id = "sab-air:codex:kid".into();
    kid.title = "remote kid".into();
    kid.parent_id = Some(r.id.clone());
    state.apply_host(HostResult { target: "sab@sab-air".into(), result: Ok(Fetched { rows: vec![r, kid], note: None }) });
    assert_eq!(state.shown_roots.len(), 2, "local root + remote root; the remote child nests");
    assert_eq!(state.shown_roots[0].host.as_deref(), Some("sab-air"), "newest first across hosts");
    let screen = draw(&mut state, 140, 20);
    assert!(screen.contains("HOST") && screen.contains("sab-air") && screen.contains("remote refactor job"), "{screen}");
    assert!(screen.lines().any(|l| l.contains("└─") && l.contains("remote kid")), "{screen}");

    // A remote row still running there is not resumed (a second writer); r on an ended one is tested apart.
    state.selected = 0;
    assert!(matches!(state.resume(state.selected_session().cloned()), InputOutcome::Changed));
    assert!(state.status.as_deref().is_some_and(|s| s.contains("second writer")), "{:?}", state.status);

    // An unreachable host keeps its rows and says so in the header.
    state.apply_host(HostResult {
        target: "sab@sab-air".into(),
        result: Err(remote::Error::Unreachable { host: "sab@sab-air".into(), detail: "timeout".into() }),
    });
    assert_eq!(state.shown_roots.len(), 2);
    assert!(draw(&mut state, 160, 20).contains("sab-air unreachable"));

    // H filters to this machine only.
    press(&mut state, KeyCode::Char('H'));
    assert_eq!(state.shown_roots.len(), 1);
    assert!(state.shown_roots[0].host.is_none());
}

/// Outline rows as `Turn(1)`-style keys, in order.
fn shown_rows(state: &TracesModalState) -> Vec<String> {
    state.oshown.iter().filter_map(|&n| state.key_at(n)).map(|k| format!("{k:?}")).collect()
}

/// Event indices of the visible event rows.
fn shown_events(state: &TracesModalState) -> Vec<usize> {
    state
        .oshown
        .iter()
        .filter_map(|&n| match state.outline_items.get(n)? {
            OutlineItem::Event(i) => Some(*i),
            _ => None,
        })
        .collect()
}

fn select_call(state: &mut TracesModalState, line: i64) {
    let pos = state.oshown.iter().position(|&n| matches!(state.key_at(n), Some(OutlineKey::Ev(l)) if *l == line)).expect("call row");
    state.goto(pos);
}

fn ev(line: i64, kind: &str, role: &str, text: &str) -> EventRow {
    EventRow {
        line,
        event_type: "x".into(),
        kind: kind.into(),
        role: Some(role.into()),
        title: if kind == "tool" { "Bash".into() } else { String::new() },
        preview: text.into(),
        timestamp: None,
        duration_ms: None,
        input_tokens: None,
        output_tokens: None,
        turn: None,
        step: None,
        depth: 0,
        model: None,
        is_error: false,
        noise: false,
        detail: None,
        intent: None,
    }
}

/// A trajectory over `rows` with no index behind it.
fn trajectory(rows: Vec<EventRow>) -> TracesModalState {
    let mut state = TracesModalState::open_with_hosts(None, vec![]);
    state.session = Some(row("claude", "/h/x.jsonl"));
    state.mode = Mode::Trajectory;
    state.install_trajectory(rows, None, vec![]);
    state
}

/// Bookkeeping rows: not user turns, so the outline stays one synthetic turn.
fn synthetic_events(n: usize) -> Vec<EventRow> {
    (1..=n).map(|i| ev(i as i64, "note", "system", "synthetic")).collect()
}

/// The trajectory header (source, title, counts), wide enough that a notice is not cut off.
fn meta_line(state: &mut TracesModalState) -> String {
    rows_at(state, 160, 12).first().cloned().unwrap_or_default()
}

#[test]
fn trajectory_event_row_is_within_the_first_three_rows() {
    let mut state = trajectory(vec![ev(1, "message", "user", "first event text")]);
    let session = state.session.as_mut().unwrap();
    session.event_count = 4;
    session.tool_count = 2;
    session.context_tokens = Some(50);
    session.context_window = Some(200);
    session.title = "narrow terminal title that has to clip before the counts".into();
    let rows = rows_at(&mut state, 80, 24);
    let at = rows.iter().position(|l| l.contains("#1")).expect("event row 1");
    assert!(at < 3, "event row 1 within the first 3 content rows, at {at}:\n{}", rows.join("\n"));
    assert!(rows[0].contains("4 events") && rows[0].contains("2 tools") && rows[0].contains("ctx 25%"), "{}", rows[0]);
    state.mode = Mode::Inspector;
    assert!(rows_at(&mut state, 80, 24).iter().any(|l| l.contains("ACTIVITY")), "inspector keeps the multi-row header");
}

#[test]
fn traces_header_without_context_has_no_ctx() {
    let mut state = trajectory(vec![ev(1, "message", "user", "hi")]);
    let line = rows_at(&mut state, 160, 12)[0].clone();
    assert!(line.contains("events") && !line.contains("ctx"), "{line}");
}

#[test]
fn traces_header_with_model_shows_short_model() {
    let mut state = trajectory(vec![ev(1, "message", "user", "hi")]);
    state.session.as_mut().unwrap().model = Some("claude-sonnet-5-5-20250929".into());
    let line = rows_at(&mut state, 160, 12)[0].clone();
    assert!(line.contains("· sonnet-5-5 ·") && !line.contains("20250929"), "{line}");
}

#[test]
fn traces_capital_t_cycles_tools_backward() {
    let mut state = trajectory(vec![ev(1, "message", "user", "hi")]);
    state.tools = vec!["Bash".into(), "Read".into(), "Edit".into()];
    press(&mut state, KeyCode::Char('t'));
    press(&mut state, KeyCode::Char('t'));
    assert_eq!(state.tool_filter, Some(1));
    press(&mut state, KeyCode::Char('T'));
    assert_eq!(state.tool_filter, Some(0));
}

#[test]
fn traces_ledger_name_column_is_at_least_24_with_counts_shown() {
    // At 100 cols the counts columns are on and the name would get 23 by the 2/5 split.
    let c = ledger_cols(100, false);
    assert!(c.counts && c.name >= 24, "name {} at 100 cols", c.name);
    assert!(ledger_cols(20, false).name <= 20, "a narrow ledger still fits its flex");
}

#[test]
fn meta_line_names_a_truncated_event_page() {
    let mut state = trajectory(synthetic_events(EVENT_PAGE));
    state.session.as_mut().unwrap().event_count = 6000;
    let meta = meta_line(&mut state);
    assert!(meta.contains("showing 5000/6000"), "{meta}");

    state.session.as_mut().unwrap().event_count = 5000;
    let meta = meta_line(&mut state);
    assert!(!meta.contains("showing"), "{meta}");

    state.session.as_mut().unwrap().event_count = 6000;
    state.event_query = "synthetic".into();
    let meta = meta_line(&mut state);
    assert!(!meta.contains("showing"), "{meta}");

    state.event_query.clear();
    state.session.as_mut().unwrap().host = Some("box".into());
    state.remote_loading = true;
    let meta = meta_line(&mut state);
    assert!(!meta.contains("showing"), "remote fetch still in flight: {meta}");
}

/// A user prompt, three Bash calls with their results (lines 2, 4, 6), and a reply.
fn three_calls() -> Vec<EventRow> {
    vec![
        ev(1, "message", "user", "fix it"),
        ev(2, "tool", "tool", "ls"),
        ev(3, "tool", "tool_result", "a"),
        ev(4, "tool", "tool", "pwd"),
        ev(5, "tool", "tool_result", "b"),
        ev(6, "tool", "tool", "date"),
        ev(7, "tool", "tool_result", "c"),
        ev(8, "message", "assistant", "done"),
    ]
}

/// A user prompt, `n` Bash calls with their results, and a reply. Call `i` is line `2 + 2i`.
fn n_calls(n: usize) -> Vec<EventRow> {
    let mut rows = vec![ev(1, "message", "user", "fix it")];
    let mut line = 2;
    for _ in 0..n {
        rows.push(ev(line, "tool", "tool", "ls"));
        line += 1;
        rows.push(ev(line, "tool", "tool_result", "a"));
        line += 1;
    }
    rows.push(ev(line, "message", "assistant", "done"));
    rows
}

#[test]
fn turn_collapses_to_a_summary_and_back() {
    let mut state = trajectory(three_calls());
    assert_eq!(
        shown_rows(&state),
        ["Turn(1)", "Run(2)", "Ev(8)"],
        "turn open, run closed"
    );
    assert!(draw(&mut state, 140, 20).contains("3 tool calls"));

    state.goto(0);
    press(&mut state, KeyCode::Char('h'));
    assert_eq!(shown_rows(&state), ["Turn(1)"]);
    assert!(draw(&mut state, 140, 20).contains("3 tools · 1 msg"), "{}", draw(&mut state, 140, 20));

    press(&mut state, KeyCode::Char('l'));
    assert_eq!(shown_rows(&state).len(), 3);
}

#[test]
fn runs_start_closed_and_a_manual_fold_survives_requery() {
    let mut state = trajectory(three_calls());
    assert_eq!(shown_rows(&state), ["Turn(1)", "Run(2)", "Ev(8)"], "a short run starts closed");
    let long = trajectory(n_calls(12));
    assert_eq!(shown_rows(&long), ["Turn(1)", "Run(2)", "Ev(26)"], "a long run starts closed");

    state.goto(1);
    press(&mut state, KeyCode::Char('l'));
    assert!(shown_rows(&state).contains(&"Ev(2)".to_string()), "l expands the run");
    press(&mut state, KeyCode::Char('h'));
    assert!(!shown_rows(&state).contains(&"Ev(2)".to_string()), "h collapses it again");

    let (tx, rx) = mpsc::channel();
    tx.send(Snapshot {
        generation: state.generation,
        ledger: Ok((state.sessions.clone(), state.children.clone())),
        trajectory: Some(Loaded {
            session_id: "x".into(),
            rows: three_calls(),
            session: None,
            children: vec![],
        }),
    })
    .unwrap();
    state.inflight = Some(rx);
    assert!(state.poll_live_at(1), "the queued snapshot is a requery");
    assert!(
        !shown_rows(&state).contains(&"Ev(2)".to_string()),
        "a poll_live_at requery keeps the manual collapse"
    );
}

fn queue_trajectory(state: &mut TracesModalState, rows: Vec<EventRow>) {
    let (tx, rx) = mpsc::channel();
    tx.send(Snapshot {
        generation: state.generation,
        ledger: Ok((Vec::new(), HashMap::new())),
        trajectory: Some(Loaded { session_id: "x".into(), rows, session: None, children: Vec::new() }),
    })
    .unwrap();
    state.inflight = Some(rx);
}

#[test]
fn follow_mode_pins_new_rows_until_a_move_key() {
    let mut idle = trajectory(three_calls());
    assert!(!hint_labels(&idle, u16::MAX).contains(&"f follow"));
    press(&mut idle, KeyCode::Char('f'));
    assert!(!idle.follow);

    let mut state = trajectory(three_calls());
    state.session.as_mut().unwrap().status = Status::Active;
    assert!(hint_labels(&state, u16::MAX).contains(&"f follow"));
    press(&mut state, KeyCode::Char('f'));
    assert_eq!(state.status.as_deref(), Some("follow on"));
    assert!(draw(&mut state, 80, 12).lines().next().is_some_and(|l| l.contains("FOL")));
    state.goto(0);

    let was = state.sel_pos();
    let mut rows = three_calls();
    rows.push(ev(9, "message", "assistant", "later"));
    queue_trajectory(&mut state, rows);
    assert!(state.poll_live_at(1));
    assert_eq!(state.sel_pos(), state.oshown.len() - 1);
    assert!(state.sel_pos() > was);

    press(&mut state, KeyCode::Char('k'));
    assert!(!state.follow);
    assert_eq!(state.status.as_deref(), Some("follow off"));
    let stayed = state.sel.clone();
    let mut rows = three_calls();
    rows.push(ev(9, "message", "assistant", "later"));
    rows.push(ev(10, "message", "assistant", "again"));
    queue_trajectory(&mut state, rows);
    assert!(state.poll_live_at(1));
    assert_eq!(state.sel, stayed);

    press(&mut state, KeyCode::Char('f'));
    assert_eq!(state.status.as_deref(), Some("follow on"));
    press(&mut state, KeyCode::Char('f'));
    assert_eq!(state.status.as_deref(), Some("follow off"));
    assert!(!draw(&mut state, 80, 12).lines().next().is_some_and(|l| l.contains("FOL")));
}

#[test]
fn bang_and_star_jump_errors_and_wrap() {
    let mut rows = Vec::new();
    for i in 0..10 {
        let role = if i == 0 { "user" } else { "assistant" };
        let mut e = ev(i, "message", role, "synthetic");
        e.is_error = matches!(i, 2 | 7 | 9);
        rows.push(e);
    }
    let mut state = trajectory(rows);
    assert_eq!(state.selected_event(), Some(0));
    let jumps = [(2, "error 1/3"), (7, "error 2/3"), (9, "error 3/3"), (2, "error 1/3")];
    for (idx, status) in jumps {
        press(&mut state, KeyCode::Char('!'));
        assert_eq!(state.selected_event(), Some(idx));
        assert_eq!(state.status.as_deref(), Some(status));
    }
    press(&mut state, KeyCode::Char('*'));
    assert_eq!(state.selected_event(), Some(9), "`*` from 2 wraps to the last error");
    assert_eq!(state.status.as_deref(), Some("error 3/3"));
}

#[test]
fn bang_reveals_an_error_inside_a_collapsed_run() {
    let mut failed = ev(3, "tool", "tool_result", "synthetic fail");
    failed.is_error = true;
    let rows = vec![
        ev(1, "message", "user", "synthetic"),
        ev(2, "tool", "tool", "call-a"),
        failed,
        ev(4, "tool", "tool", "call-b"),
        ev(5, "tool", "tool_result", "synthetic ok"),
        ev(6, "tool", "tool", "call-c"),
        ev(7, "tool", "tool_result", "synthetic ok"),
        ev(8, "tool", "tool", "call-d"),
        ev(9, "tool", "tool_result", "synthetic ok"),
        ev(10, "tool", "tool", "call-e"),
        ev(11, "tool", "tool_result", "synthetic ok"),
        ev(12, "tool", "tool", "call-f"),
        ev(13, "tool", "tool_result", "synthetic ok"),
    ];
    let mut state = trajectory(rows);
    assert!(!shown_events(&state).contains(&1), "the run starts collapsed");
    press(&mut state, KeyCode::Char('!'));
    assert_eq!(state.selected_event(), Some(1));
    assert!(shown_events(&state).contains(&1), "the folded error row is revealed");
    assert_eq!(state.status.as_deref(), Some("error 1/1"));
}

#[test]
fn bang_with_no_errors_keeps_the_selection() {
    let mut state = trajectory(three_calls());
    let before = state.sel.clone();
    let event = state.selected_event();
    press(&mut state, KeyCode::Char('!'));
    assert_eq!(state.selected_event(), event);
    assert_eq!(state.sel, before);
    assert_eq!(state.status.as_deref(), Some("no errors"));
    press(&mut state, KeyCode::Char('*'));
    assert_eq!(state.selected_event(), event);
    assert_eq!(state.sel, before);
    assert_eq!(state.status.as_deref(), Some("no errors"));
}

#[test]
fn peek_shows_partial_then_final_and_esc_keeps_selection() {
    let mut state = trajectory(vec![ev(1, "message", "user", "go"), ev(2, "tool", "tool", "ls")]);
    state.session.as_mut().unwrap().status = Status::Active;
    select_call(&mut state, 2);
    let sel = state.sel.clone();
    press(&mut state, KeyCode::Char('p'));
    assert!(draw(&mut state, 80, 16).contains("no output yet"));
    state.raw_lines.insert(2, r#"{"input":{"command":"ls"},"output":"partial text"}"#.into());
    assert!(state.poll_live_at(1), "peek re-reads on the poll");
    assert!(draw(&mut state, 80, 16).contains("partial text"));
    let many = (1..=25).map(|n| format!("row{n:02}")).collect::<Vec<_>>().join("\n");
    state.raw_lines.insert(2, serde_json::json!({ "output": many }).to_string());
    assert!(state.poll_live_at(1));
    let screen = draw(&mut state, 40, 30);
    assert!(screen.contains("row06") && screen.contains("row25") && !screen.contains("row05"), "{screen}");
    press(&mut state, KeyCode::Char('j'));
    press(&mut state, KeyCode::Esc);
    assert_eq!((state.mode, state.peek, state.sel), (Mode::Trajectory, None, sel));

    let mut done = trajectory(vec![ev(1, "message", "user", "go"), ev(2, "tool", "tool", "ls"), ev(3, "tool", "tool_result", "ok")]);
    done.session.as_mut().unwrap().status = Status::Active;
    done.raw_lines.insert(2, r#"{"output":"partial text"}"#.into());
    done.raw_lines.insert(3, r#"{"type":"tool_result","content":"final output"}"#.into());
    select_call(&mut done, 2);
    let sel = done.sel.clone();
    press(&mut done, KeyCode::Char('p'));
    let screen = draw(&mut done, 80, 16);
    assert!(screen.contains("final output") && !screen.contains("partial text"), "{screen}");
    press(&mut done, KeyCode::Esc);
    assert_eq!((done.mode, done.sel), (Mode::Trajectory, sel));
}

#[test]
fn bang_and_star_type_into_the_search_prompt() {
    let mut state = trajectory(three_calls());
    let event = state.selected_event();
    let status = state.status.clone();
    press(&mut state, KeyCode::Char('/'));
    press(&mut state, KeyCode::Char('!'));
    press(&mut state, KeyCode::Char('*'));
    assert_eq!(state.event_query, "!*");
    assert_eq!(state.selected_event(), event);
    assert_eq!(state.status, status);
}

#[test]
fn run_is_one_row_until_expanded() {
    let mut state = trajectory(three_calls());
    assert_eq!(shown_rows(&state), ["Turn(1)", "Run(2)", "Ev(8)"], "the run starts closed");
    state.goto(1);
    press(&mut state, KeyCode::Right);
    assert!(shown_rows(&state).contains(&"Ev(2)".to_string()));
    assert!(shown_rows(&state).contains(&"Ev(6)".to_string()));
    assert!(draw(&mut state, 140, 40).contains("Bash  ls"));
}

#[test]
fn angle_bracket_opens_runs_and_bodies_under_a_turn() {
    let mut state = trajectory(three_calls());
    state.goto(0);
    press(&mut state, KeyCode::Char('>'));
    assert_eq!(shown_rows(&state).len(), 10, "{:?}", shown_rows(&state));
    assert!(shown_rows(&state).contains(&"Body(8)".to_string()));

    press(&mut state, KeyCode::Char('G'));
    assert_eq!(state.selected_event(), Some(7), "G lands on the last visible row");
    press(&mut state, KeyCode::Char('g'));
    assert_eq!(state.selected_event(), Some(0));
}

#[test]
fn body_expands_from_the_cached_text_not_the_index() {
    let mut state = trajectory(three_calls());
    state.bodies.insert(2, "{\n  \"cached\": \"yes\"\n}".into());
    state.goto(1);
    press(&mut state, KeyCode::Right);
    state.sel = Some(OutlineKey::Ev(2));
    press(&mut state, KeyCode::Char('l'));
    assert!(shown_rows(&state).contains(&"Body(2)".to_string()));
    let screen = draw(&mut state, 140, 24);
    assert!(screen.contains("\"cached\": \"yes\""), "{screen}");
}

#[test]
fn selection_follows_its_key_through_live_growth() {
    let mut state = trajectory(three_calls());
    state.goto(1);
    press(&mut state, KeyCode::Right);
    state.sel = Some(OutlineKey::Ev(6));
    let mut grown = three_calls();
    grown.push(ev(9, "message", "assistant", "more"));
    state.install_trajectory(grown, None, vec![]);
    assert_eq!(state.sel, Some(OutlineKey::Ev(6)));
    assert_eq!(state.selected_event(), Some(5));
}

#[test]
fn filters_open_the_runs_that_hold_matches() {
    let mut state = trajectory(three_calls());
    assert!(!shown_rows(&state).contains(&"Ev(4)".to_string()));
    state.event_query = "pwd".into();
    state.rebuild_outline();
    assert!(shown_rows(&state).contains(&"Ev(4)".to_string()), "a filter opens the run");
    state.event_query.clear();
    state.rebuild_outline();
    assert!(shown_rows(&state).contains(&"Ev(4)".to_string()), "and it stays open once seen");
}

#[test]
fn e_toggles_one_row_and_capital_e_toggles_all() {
    let mut state = trajectory(three_calls());
    state.goto(0);
    press(&mut state, KeyCode::Char('e'));
    assert_eq!(shown_rows(&state), ["Turn(1)"]);
    press(&mut state, KeyCode::Char('E'));
    assert_eq!(shown_rows(&state).len(), 10, "anything folded: expand all");
    press(&mut state, KeyCode::Char('E'));
    assert_eq!(shown_rows(&state), ["Turn(1)"], "nothing folded: collapse all");
}

#[test]
fn fit_rows_keeps_the_selected_row_on_screen() {
    let mut scroll = 0;
    fit_rows(5, &mut scroll, &[1, 1, 1, 1, 1, 1], &[], 3);
    assert_eq!(scroll, 3);
    let mut scroll = 0;
    fit_rows(2, &mut scroll, &[1, 4, 1], &[], 3);
    assert_eq!(scroll, 2, "a tall row above pushes the top down");
}

/// 25 identical assistant replies under one prompt (lines 2..=26), scrolled to the end and then
/// row `line` selected, so the list is scrolled and the selection sits mid-screen.
fn identical_replies(line: i64) -> TracesModalState {
    let mut rows = vec![ev(1, "message", "user", "go")];
    rows.extend((2..=26).map(|l| ev(l, "message", "assistant", "reply")));
    let mut state = trajectory(rows);
    for l in [26, line] {
        state.sel = Some(OutlineKey::Ev(l));
        draw(&mut state, 80, ANCHOR_H);
    }
    state
}

const ANCHOR_H: u16 = 20;

/// Screen line of event row `line`'s header.
fn header_y(state: &mut TracesModalState, line: i64) -> usize {
    let tag = format!("#{line}");
    rows_at(state, 80, ANCHOR_H)
        .iter()
        .position(|r| r.find(&tag).is_some_and(|i| !r[i + tag.len()..].starts_with(|c: char| c.is_ascii_digit())))
        .unwrap_or_else(|| panic!("row #{line} is on screen"))
}

const LONG_BODY: &str = "reply\nsecond line\nthird line\nfourth line";

#[test]
fn traces_anchor_l_keeps_the_header_line_before_and_after_the_body_loads() {
    let mut state = identical_replies(13);
    let y = header_y(&mut state, 13);
    press(&mut state, KeyCode::Char('l'));
    assert_eq!(header_y(&mut state, 13), y, "loading row");
    assert!(state.settle_body(13, Ok(LONG_BODY.to_string())));
    assert_eq!(header_y(&mut state, 13), y, "body loaded");
}

#[test]
fn traces_anchor_capital_e_keeps_the_selected_header_line() {
    let mut state = identical_replies(13);
    let y = header_y(&mut state, 13);
    press(&mut state, KeyCode::Char('E'));
    assert_eq!(header_y(&mut state, 13), y, "everything expanded");
    for l in 2..=26 {
        state.settle_body(l, Ok(LONG_BODY.to_string()));
    }
    assert_eq!(header_y(&mut state, 13), y, "bodies loaded");
}

#[test]
fn traces_anchor_h_on_an_expanded_row_keeps_the_header_line() {
    let mut state = identical_replies(13);
    press(&mut state, KeyCode::Char('l'));
    assert!(state.settle_body(13, Ok(LONG_BODY.to_string())));
    let y = header_y(&mut state, 13);
    press(&mut state, KeyCode::Char('h'));
    assert_eq!(header_y(&mut state, 13), y);
}

#[test]
fn traces_anchor_body_arriving_above_does_not_move_the_selection() {
    let mut state = identical_replies(11);
    press(&mut state, KeyCode::Char('l'));
    state.sel = Some(OutlineKey::Ev(13));
    let y = header_y(&mut state, 13);
    assert!(state.settle_body(11, Ok(LONG_BODY.to_string())));
    assert_eq!(header_y(&mut state, 13), y);
}

#[test]
fn bodies_wrap_to_width_and_cap() {
    assert_eq!(wrap_body("abcdef\nxy", 4), ["abcd", "ef", "xy"]);
    let long = "x\n".repeat(300);
    let lines = wrap_body(&long, 10);
    assert_eq!(lines.len(), BODY_LINES + 1);
    assert_eq!(lines.last().map(String::as_str), Some("… Enter for inspector"));
}

#[test]
fn body_wrap_keeps_words_whole() {
    assert_eq!(wrap_body("aaa bbbb cc", 6), ["aaa", "bbbb", "cc"]);
    assert_eq!(wrap_body("ab cdef", 4), ["ab", "cdef"]);
}

#[test]
fn body_wrap_cjk_rows_fit_odd_width() {
    let rows = wrap_body("中文字符测试", 5);
    assert_eq!(rows, ["中文", "字符", "测试"]);
    assert_eq!(wrap_body("中文 字符", 5), ["中文", "字符"]);
    for row in rows {
        assert!(cols(&row) <= 5, "{row:?} is wider than 5 columns");
    }
}

#[test]
fn body_wrap_repeats_indent_on_continuations() {
    assert_eq!(wrap_body("  one two three", 8), ["  one", "  two", "  three"]);
}

#[test]
fn body_wrap_indent_wider_than_row_is_dropped() {
    assert_eq!(wrap_body("      abc", 4), ["abc"]);
}

#[test]
fn body_wrap_hard_splits_over_long_url() {
    assert_eq!(wrap_body("https://a.b/cdefghij", 8), ["https://", "a.b/cdef", "ghij"]);
}

#[test]
fn body_wrap_keeps_blank_lines() {
    assert_eq!(wrap_body("ab\n\n  cd", 10), ["ab", "", "  cd"]);
    assert_eq!(wrap_body("ab\n   \ncd", 10), ["ab", "", "cd"]);
}

#[test]
fn body_wrap_exact_fit_has_no_trailing_row() {
    assert_eq!(wrap_body("abcd", 4), ["abcd"]);
    assert_eq!(wrap_body("  abcd", 6), ["  abcd"]);
}

#[test]
fn body_wrap_tiny_widths_do_not_panic() {
    assert_eq!(wrap_body("", 0), Vec::<String>::new());
    assert_eq!(wrap_body("  x", 0), ["x"]);
    assert_eq!(wrap_body("abc", 1), ["a", "b", "c"]);
    assert_eq!(wrap_body("中", 1), ["中"]);
}

#[test]
fn body_wrap_expands_tabs() {
    assert_eq!(wrap_body("\tab", 10), ["    ab"]);
    assert_eq!(wrap_body("a\tb", 10), ["a    b"]);
}

#[test]
fn activity_strip_buckets_events() {
    let mk = |t: i64, err: bool, turn: i64| EventRow {
        line: 0,
        event_type: "x".into(),
        kind: "tool".into(),
        role: Some("tool".into()),
        title: "Bash".into(),
        preview: String::new(),
        timestamp: Some(t),
        duration_ms: None,
        input_tokens: None,
        output_tokens: None,
        turn: Some(turn),
        step: None,
        depth: 0,
        model: None,
        is_error: err,
        noise: false,
        detail: None,
        intent: None,
    };
    let events = [mk(0, false, 1), mk(10, false, 1), mk(11, false, 1), mk(100, true, 2)];
    let b = bucket_events(&events, 11);
    assert_eq!((b[0], b[1], b[10]), ((1, false, true), (2, false, false), (1, true, true)));
}

#[test]
fn body_text_reads_each_harness_shape() {
    // Claude assistant: the text block, then the command string (not pretty JSON).
    let claude = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Let me check."},{"type":"tool_use","name":"Bash","input":{"command":"ls"}}]}}"#;
    assert_eq!(body_text(claude), "Let me check.\n\nls");
    // Claude tool result: content as a string, then as an array of text blocks.
    let plain = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"file.txt"}]}}"#;
    assert_eq!(body_text(plain), "file.txt");
    let blocks = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":[{"type":"text","text":"out 1"},{"type":"text","text":"out 2"}]}]}}"#;
    assert_eq!(body_text(blocks), "out 1\n\nout 2");
    // Codex response item.
    let codex = r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Done."}]}}"#;
    assert_eq!(body_text(codex), "Done.");
    // `cmd` and `script` are body text the same way `command` is.
    assert_eq!(body_text(r#"{"input":{"cmd":"echo hi"}}"#), "echo hi");
    assert_eq!(body_text(r#"{"arguments":{"script":"echo there"}}"#), "echo there");
    // Pi read: arguments carry no text, so the whole line pretty-prints.
    let pi = r#"{"type":"message","message":{"role":"assistant","content":[{"type":"toolCall","id":"c1","name":"read","arguments":{"path":"a.rs"}}]}}"#;
    assert_eq!(body_text(pi), pretty(Ok(Some(pi.to_string()))));
}

#[test]
fn body_text_dedupes_and_falls_back_to_pretty() {
    let dup = r#"{"message":{"role":"user","content":"same"},"toolUseResult":{"stdout":"same","stderr":""}}"#;
    assert_eq!(body_text(dup), "same");
    assert_eq!(body_text(r#"{"type":"x"}"#), "{\n  \"type\": \"x\"\n}");
    assert_eq!(body_text("not json"), "not json");
    // Edit/Read inputs (path, description) are not text, so the call falls back to the whole line.
    let edit = r#"{"input":{"file_path":"a.rs","description":"edit a"}}"#;
    assert_eq!(body_text(edit), pretty(Ok(Some(edit.to_string()))));
    // Real text wins: the input object is not pretty-printed beside it.
    assert_eq!(body_text(r#"{"text":"note","input":{"file_path":"a.rs"}}"#), "note");
}

#[test]
fn body_text_renders_bash_script_with_real_newlines() {
    // Five lines and no braces, so a pretty-printed command cannot pass these asserts.
    let script = "python3 -c \"\nimport os\nprint(1)\nprint(2)\n\"";
    assert_eq!(script.lines().count(), 5);
    let raw = serde_json::json!({
        "type": "assistant",
        "message": {
            "role": "assistant",
            "content": [{
                "type": "tool_use",
                "name": "Bash",
                "input": {"command": script}
            }]
        }
    });
    let body = body_text(&serde_json::to_string(&raw).unwrap());
    assert!(body.contains(script), "{body:?}");
    assert!(!body.contains("\\n"), "{body:?}");
    assert!(!body.contains('{') && !body.contains('}'), "{body:?}");
}

#[test]
fn body_text_omits_bare_usage_numbers() {
    let usage_only = r#"{"usage":{"input":3005,"output":0}}"#;
    let body = body_text(usage_only);
    assert!(body.lines().all(|line| line != "3005" && line != "0"), "{body:?}");
    // No text anywhere: the whole record pretty-prints, and those lines are not bare numbers.
    assert_eq!(body, pretty(Ok(Some(usage_only.to_string()))));

    let with_text = r#"{"text":"hello","usage":{"input":3005,"output":0}}"#;
    let body = body_text(with_text);
    assert_eq!(body, "hello");
    assert!(body.lines().all(|line| line != "3005" && line != "0"), "{body:?}");
}

#[test]
fn expanded_rows_show_a_call_as_code_and_a_message_as_prose() {
    let mut state = trajectory(vec![ev(1, "tool", "tool", "python3 -c \""), ev(2, "message", "assistant", "Short reply")]);
    let head = "python3 -c \"";
    // Not read yet, then failed, then read-but-empty: each is one gutter row.
    assert_eq!(state.body_lines(0, head, 80), ["│ loading…"]);
    state.body_failed.insert(1);
    assert_eq!(state.body_lines(0, head, 80), ["│ (could not read, press l to retry)"]);
    state.body_failed.clear();
    assert!(state.settle_body(1, Ok(String::new())));
    assert_eq!(state.body_lines(0, head, 59), ["│(no body)"]);
    // A call: what the header does not show as gutter rows, then the separator and the result.
    let body = format!("{head}\nimport os\n\n\nprint(1)\n{RESULT_ERR_SEP}\nboom");
    assert!(state.settle_body(1, Ok(body)));
    assert_eq!(
        state.body_lines(0, head, 80),
        ["│ import os", "│", "│ print(1)", "", &format!("│ {RESULT_ERR_SEP}"), "│ boom"]
    );
    // Prose is wrapped words with no gutter; a header that holds it all leaves nothing.
    assert!(state.settle_body(2, Ok("Short reply and then a second line of words that wraps".into())));
    assert_eq!(state.body_lines(1, "Short reply", 20), ["and then a second", "line of words that", "wraps"]);
    assert!(state.settle_body(2, Ok("Short reply".into())));
    assert!(state.body_lines(1, "Short reply", 20).is_empty());
}

#[test]
fn guides_cut_levels_deeper_than_three() {
    assert_eq!(guide_prefix(&[true]), "└─ ");
    assert_eq!(guide_prefix(&[false, false, true]), "│  │  └─ ");
    assert_eq!(guide_prefix(&[false, true, false, true]), "…    │  └─ ");
}

#[test]
fn a_skipped_sibling_does_not_leave_the_last_drawn_one_open() {
    let mk = |id: &str| SessionRow { id: id.into(), ..row("claude", "/h/x.jsonl") };
    // The second `a` repeats the first, so `session` skips it: `b` is the last line drawn.
    let kids: HashMap<String, Vec<SessionRow>> = HashMap::from([("p".to_string(), vec![mk("a"), mk("a"), mk("b")])]);
    let all_kids = HashSet::new();
    let mut flat = Flatten { kids: &kids, all_kids: &all_kids, tree: Vec::new(), nodes: Vec::new(), seen: HashSet::new() };
    flat.session(&mk("p"), None, Vec::new());
    let (_, nodes) = flat.finish();
    let guides: Vec<String> = nodes.iter().map(|n| guide_prefix(&n.guides)).collect();
    assert_eq!(guides, ["", "├─ ", "└─ "]);
}

#[test]
fn esc_from_a_child_restores_the_parent_folds_and_selects_its_agent_row() {
    // Calls on lines 2, 4 and 6 form a run; line 6 is the Agent dispatch that opens the child.
    let mut rows = three_calls();
    if let Some(agent) = rows.get_mut(5) {
        agent.title = "Agent".into();
    }
    let mut state = trajectory(rows);
    state.session_children = vec![SessionRow { id: "child".into(), ..row("claude", "/h/child.jsonl") }];
    state.dispatch_child = state.match_dispatches();
    state.goto(1);
    press(&mut state, KeyCode::Right);
    state.sel = Some(OutlineKey::Ev(6));
    assert!(shown_rows(&state).contains(&"Ev(6)".to_string()));
    let before = state.ofolds.clone();

    press(&mut state, KeyCode::Enter);
    assert_eq!(state.session.as_ref().map(|s| s.id.as_str()), Some("child"));
    press(&mut state, KeyCode::Char('E'));
    assert_ne!(state.ofolds, before, "the child's folds are its own");

    press(&mut state, KeyCode::Esc);
    assert_eq!(state.session.as_ref().map(|s| s.id.as_str()), Some("x"));
    assert_eq!(state.ofolds, before, "the parent's folds come back");
    assert_eq!(state.sel, Some(OutlineKey::Ev(6)));
    assert!(shown_rows(&state).contains(&"Ev(6)".to_string()), "the Agent row is shown inside its run");
    assert!(state.trail.is_empty());
}

#[test]
fn a_failed_body_read_is_not_cached_and_l_retries_it() {
    let mut state = trajectory(three_calls());
    state.body_pending.insert(2);
    state.body_tx.send(BodyMsg { session_id: "x".into(), line: 2, text: Err("boom".into()) }).unwrap();
    state.poll_remote();
    assert!(!state.bodies.contains_key(&2), "an error is not cached");
    assert!(!state.body_pending.contains(&2));
    assert!(state.status.as_deref().is_some_and(|s| s.contains("press l to retry")), "{:?}", state.status);

    // The row is skipped while its failure stands; `l` on a row that cannot fold clears it.
    state.goto(0);
    press(&mut state, KeyCode::Char('l'));
    assert!(state.body_failed.is_empty());
    assert!(!state.bodies.contains_key(&2));
}

#[test]
fn a_filter_does_not_reopen_a_run_the_user_collapsed() {
    let mut state = trajectory(three_calls());
    state.event_errors_only = true;
    state.rebuild_outline();
    assert!(shown_rows(&state).contains(&"Ev(4)".to_string()), "the filter opens the run");
    state.goto(1);
    press(&mut state, KeyCode::Char('h'));
    assert!(!shown_rows(&state).contains(&"Ev(4)".to_string()));

    state.install_trajectory(three_calls(), None, vec![]);
    assert!(!shown_rows(&state).contains(&"Ev(4)".to_string()), "a live poll keeps the manual collapse");
}

#[test]
fn turn_counts_list_the_nonzero_parts() {
    assert_eq!(turn_counts(14, 3, 1), "  · 14 tools · 3 msgs · ✗1");
    assert_eq!(turn_counts(1, 0, 0), "  · 1 tool");
    assert_eq!(turn_counts(0, 2, 0), "  · 2 msgs");
    assert_eq!(turn_counts(0, 0, 0), "");
}

#[test]
fn turn_head_keeps_the_counts_beside_the_prompt_and_drops_them_when_narrow() {
    let counts = turn_counts(14, 3, 1);
    assert_eq!(
        turn_head("alpha beta gamma", 60, &counts),
        ("alpha beta gamma".to_string(), counts.clone())
    );
    // Eight cells stay for the prompt beside the counts, so it wraps there.
    assert_eq!(
        turn_head("alpha beta gamma", 36, &counts),
        ("alpha".to_string(), counts.clone())
    );
    // One cell fewer and the counts go; the whole prompt fits in what is left.
    assert_eq!(
        turn_head("alpha beta gamma", 35, &counts),
        ("alpha beta gamma".to_string(), String::new())
    );
    assert_eq!(
        turn_head("alpha beta gamma", 14, &counts),
        ("alpha beta".to_string(), String::new())
    );
    assert_eq!(turn_head("", 14, &counts), (String::new(), String::new()));
}

#[test]
fn continuation_is_what_the_header_does_not_show() {
    assert_eq!(
        continuation("hello world", "hello world and more"),
        "and more"
    );
    assert_eq!(
        continuation("a b", "a b"),
        "",
        "a header that is the whole text leaves nothing"
    );
    assert_eq!(
        continuation("a b", "a b\n  c d\n\ne"),
        "c d\n\ne",
        "the rest keeps its lines"
    );
    assert_eq!(
        continuation("a  b", "a b\tc"),
        "c",
        "whitespace runs compare equal"
    );
    assert_eq!(
        continuation("https://ex.com/aa", "https://ex.com/aabb cc"),
        "bb cc",
        "a header cut mid-token"
    );
    assert_eq!(
        continuation("foo", "bar baz"),
        "bar baz",
        "disagreeing texts show everything"
    );
    assert_eq!(
        continuation("abc", "ab"),
        "ab",
        "a text shorter than the header"
    );
    assert_eq!(continuation("", "  x"), "x", "no header: the whole text");
}

#[test]
fn continuation_drops_the_preview_ellipsis_and_the_wrappers() {
    assert_eq!(continuation("abc def…", "abc def ghi jkl"), "ghi jkl", "the preview's cut marker is not text");
    assert_eq!(continuation("abc def…", "abc def"), "", "a whole preview leaves nothing");
    assert_eq!(continuation("abc de…", "abc def ghi"), "def ghi", "the cut lands mid-word: the word is whole");
    assert_eq!(continuation("wait…", "wait… then more"), "then more", "a typed ellipsis is text when it matches");
    assert_eq!(continuation_full(None, "hello world…"), "hello world", "uncached: the index text without its marker");
    assert_eq!(continuation_full(Some(&"hello world".to_string()), "hello"), "hello world");

    let body = "<user_query>\nhello world\n</user_query>";
    assert_eq!(continuation("hello", &continuation_source(body)), "world");
    let injected = "<system-reminder>\nctx\n</system-reminder>\n\nhello world";
    assert_eq!(continuation("hello", &continuation_source(injected)), "world");
    let only = "<system-reminder>\nctx\n</system-reminder>";
    assert_eq!(continuation_source(only), only, "nothing but wrappers: the body as it is");
}

#[test]
fn index_text_is_the_text_for_messages_and_the_summary_for_tools() {
    let mut msg = ev(1, "message", "assistant", "let me look");
    msg.detail = Some("Bash ls".into());
    assert_eq!(index_text(&msg), "let me look", "a message with a tool call shows its text");
    msg.preview.clear();
    assert_eq!(index_text(&msg), "Bash ls", "a message without text falls back to its detail");

    let mut call = ev(2, "tool", "tool", "ls");
    call.detail = Some("ls -la".into());
    assert_eq!(index_text(&call), "ls -la", "a tool row shows its summary");
    call.intent = Some("List files".into());
    assert_eq!(index_text(&call), "List files", "a tool row shows its intent over its summary");
    call.intent = None;
    call.detail = None;
    assert_eq!(index_text(&call), "ls", "a tool row without a summary falls back to its preview");
}

#[test]
fn message_headers_come_from_the_text_and_tool_headers_from_the_summary() {
    let mut user = ev(1, "message", "user", "fix it");
    user.detail = Some("Bash ls".into());
    let mut reply = ev(3, "message", "assistant", "wrapup");
    reply.detail = Some("Bash pwd".into());
    let mut call = ev(2, "tool", "tool", "zzprobe");
    call.detail = Some("ls -la".into());
    let mut state = trajectory(vec![user, call, ev(4, "tool", "tool_result", "a"), reply]);
    let screen = draw(&mut state, 140, 24);
    let row = |tag: &str| screen.lines().find(|l| l.contains(tag)).unwrap_or_default().to_string();
    let turn = row("#1");
    assert!(turn.contains("fix it") && !turn.contains("Bash ls"), "{turn}");
    assert!(row("#2").contains("Bash  ls -la"), "{screen}");
    let answer = row("#3");
    assert!(answer.contains("wrapup") && !answer.contains("Bash pwd"), "{answer}");
}

#[test]
fn turn_row_shows_its_line_chip_and_counts_when_expanded() {
    let mut state = trajectory(three_calls());
    let screen = draw(&mut state, 140, 20);
    let turn = screen
        .lines()
        .find(|l| l.contains("fix it"))
        .expect("turn row");
    assert!(
        turn.contains("#1") && turn.contains("USER") && turn.contains("· 3 tools · 1 msg"),
        "{turn}"
    );
}

#[test]
fn turn_whose_opener_is_filtered_out_shows_the_preview() {
    let mut state = trajectory(three_calls());
    state.hidden[0] = true;
    state.rebuild_outline();
    assert!(matches!(state.outline_items[0], OutlineItem::Turn { opener: false, .. }), "{:?}", state.outline_items[0]);
    let screen = draw(&mut state, 140, 20);
    assert!(!screen.contains("turn ·"), "{screen}");
}

#[test]
fn event_header_reads_the_same_collapsed_and_expanded() {
    let rows = vec![
        ev(1, "message", "user", "fix it"),
        ev(2, "tool", "tool", "zzprobe"),
        ev(3, "tool", "tool_result", "a"),
        ev(4, "message", "assistant", "wrapup"),
    ];
    let mut state = trajectory(rows);
    let row = |screen: &str, tag: &str| screen.lines().find(|l| l.contains(tag)).map(str::to_string).unwrap_or_default();

    let collapsed = row(&draw(&mut state, 140, 24), "#2");
    assert!(collapsed.contains("Bash  zzprobe"), "{collapsed}");
    state.sel = Some(OutlineKey::Ev(2));
    press(&mut state, KeyCode::Right);
    assert!(shown_rows(&state).contains(&"Body(2)".to_string()), "{:?}", shown_rows(&state));
    let expanded = row(&draw(&mut state, 140, 24), "#2");
    assert!(expanded.contains("Bash  zzprobe"), "{expanded}");
}

#[test]
fn long_bash_row_at_80_cols_keeps_the_tail_the_fixed_chrome_clipped() {
    let cmd = "alpha alpha alpha alpha alpha alpha alpha CLIPPED tail";
    let mut call = ev(2, "tool", "tool", cmd);
    call.detail = Some(cmd.into());
    let mut state = trajectory(vec![ev(1, "message", "user", "run it"), call]);
    let row = draw(&mut state, 80, 16).lines().find(|l| l.contains("#2")).unwrap_or("").to_string();
    assert!(row.contains("CLIPPED"), "fixed chrome used to clip this tail at 80 cols:\n{row}");
}

/// An opener and two assistant rows. The middle one's cached body is `body`.
fn two_replies(body: &str) -> TracesModalState {
    let mut state = trajectory(vec![
        ev(1, "message", "user", "Check"),
        ev(2, "message", "assistant", "done"),
        ev(3, "message", "assistant", "later"),
    ]);
    assert!(state.settle_body(2, Ok(body.to_string())));
    state.sel = Some(OutlineKey::Ev(2));
    press(&mut state, KeyCode::Char('l'));
    state
}

#[test]
fn row_heights_map_an_empty_body_to_zero() {
    assert_eq!(
        row_heights(&[None, Some(vec![]), Some(vec!["a".into(), "b".into()])]),
        vec![1, 0, 2]
    );
}

#[test]
fn expanded_event_whose_text_fits_draws_no_body_row() {
    let mut state = two_replies("done");
    assert!(
        shown_rows(&state).contains(&"Body(2)".to_string()),
        "the empty body stays an outline row: {:?}",
        shown_rows(&state)
    );
    let screen = draw(&mut state, 80, 24);
    assert!(!screen.contains("(no more)"), "{screen}");
    let list = list_lines(&screen.lines().map(|l| l.trim_end().to_string()).collect::<Vec<_>>());
    let at = list.iter().position(|l| l.contains("#2")).expect("event row");
    assert!(list[at].contains('⌄'), "the event stays expanded: {}", list[at]);
    assert!(
        list[at + 1].contains("#3"),
        "no phantom line under the event: {list:#?}"
    );
    press(&mut state, KeyCode::Char('j'));
    assert_eq!(state.sel, Some(OutlineKey::Ev(3)), "j skips the empty body");
    press(&mut state, KeyCode::Char('k'));
    assert_eq!(state.sel, Some(OutlineKey::Ev(2)), "k skips the empty body");
}

#[test]
fn expanded_event_with_more_text_still_draws_body_rows() {
    let mut state = two_replies("done and then some more detail");
    let screen = draw(&mut state, 80, 24);
    assert!(screen.contains("and then some more detail"), "{screen}");
    assert!(!screen.contains("(no more)"), "{screen}");
    let list = list_lines(&screen.lines().map(|l| l.trim_end().to_string()).collect::<Vec<_>>());
    let at = list.iter().position(|l| l.contains("#2")).expect("event row");
    assert!(
        list[at + 1].contains("and then some more detail"),
        "the continuation is the next line: {list:#?}"
    );
    press(&mut state, KeyCode::Char('j'));
    assert_eq!(state.sel, Some(OutlineKey::Body(2)), "j lands on a real body row");
}

// ---- header stability, prompt rows, seams, snapshots ----

const SNAP_W: u16 = 56;
const SNAP_H: u16 = 16;
const URL: &str = "https://example.com/very/long/path/that/does/not/break/anywhere";
const BODY: &str = "https://example.com/docs/architecture/index-layout/shard-0042/manifest.json lists the shards, and the reader merges them at startup before any query runs.";

/// The opener of the turn fixtures: a long multi-sentence prompt with a hex token and a long URL.
fn opener_prompt() -> String {
    format!("Yoooooo please check the commit so the fix that landed as 7eb90d57 is verified, then read {URL} and summarize what changed and what is still open for the team.")
}

/// What the event row keeps in the index: the first 100 chars and an ellipsis.
fn short_of(s: &str) -> String {
    if s.chars().count() > 100 {
        format!("{}…", s.chars().take(100).collect::<String>())
    } else {
        s.to_string()
    }
}

/// Rows of the trajectory at `w` x `h`, trailing spaces trimmed.
fn rows_at(state: &mut TracesModalState, w: u16, h: u16) -> Vec<String> {
    draw(state, w, h).lines().map(|l| l.trim_end().to_string()).collect()
}

fn snapshot_rows(state: &mut TracesModalState) -> Vec<String> {
    rows_at(state, SNAP_W, SNAP_H)
}

/// The first row holding `tag`, or empty.
fn row_with(rows: &[String], tag: &str) -> String {
    rows.iter().find(|r| r.contains(tag)).cloned().unwrap_or_default()
}

/// A row with the fold mark normalised, so collapsed and expanded rows compare.
fn fold_normalised(row: &str) -> String {
    row.replace('⌄', "›")
}

/// One opener turn: the prompt (its full text cached when `body`), a call and an assistant reply.
fn opener_turn(prompt: &str, body: bool) -> TracesModalState {
    let mut state = trajectory(vec![
        ev(1, "message", "user", &short_of(prompt)),
        ev(2, "tool", "tool", "ls"),
        ev(3, "message", "assistant", "done"),
    ]);
    if body {
        assert!(state.settle_body(1, Ok(prompt.to_string())));
    }
    draw(&mut state, SNAP_W, SNAP_H);
    state
}

/// An opener and an assistant reply whose body is `BODY`.
fn reply_fixture() -> TracesModalState {
    let mut state = trajectory(vec![
        ev(1, "message", "user", "Check the build"),
        ev(2, "message", "assistant", &short_of(BODY)),
    ]);
    assert!(state.settle_body(2, Ok(BODY.to_string())));
    state
}

/// An opener, an Agent dispatch with its folded result, and a reply; the dispatch opens a child session.
fn dispatch_fixture() -> TracesModalState {
    let mut agent = ev(2, "tool", "tool", "Explore index");
    agent.title = "Agent".into();
    let child = SessionRow { label: Some("Explore index".into()), status: Status::Completed, ..row("claude", "/h/child.jsonl") };
    let mut state = trajectory(vec![]);
    state.install_trajectory(
        vec![ev(1, "message", "user", "Check the build"), agent, ev(3, "tool", "tool_result", "found it"), ev(4, "message", "assistant", "done")],
        None,
        vec![child],
    );
    assert!(state.settle_body(2, Ok("look at the index and report".to_string())));
    state
}

#[test]
fn trajectory_snapshot_turn_prompt() {
    let prompt = opener_prompt();
    let mut state = opener_turn(&prompt, true);
    let rows = snapshot_rows(&mut state);
    let at = rows.iter().position(|r| r.contains("#1")).expect("turn row");
    let shown: Vec<&str> = rows[at..at + 5].iter().map(String::as_str).collect();
    assert_eq!(
        shown,
        vec![
            "    #1 USER   ⌄ Yoooooo please check  · 1 tool · 1 msg",
            "                the commit so the fix that landed as",
            "                7eb90d57 is verified, then read",
            "                https://example.com/very/long/path/that/",
            "              › … 3 more lines",
        ]
    );
    assert_eq!(rows.iter().filter(|r| r.contains("Yoooooo")).count(), 1, "{rows:#?}");
    assert!(shown_rows(&state).contains(&"PromptMore(1)".to_string()));
    assert!(!shown_rows(&state).contains(&"PromptRest(1)".to_string()), "more rows default collapsed");

    state.sel = Some(OutlineKey::PromptMore(1));
    press(&mut state, KeyCode::Char('l'));
    let all = snapshot_rows(&mut state);
    for tok in prompt.split_whitespace().filter(|t| t.chars().count() <= 40) {
        assert!(all.iter().any(|r| r.split_whitespace().any(|w| w == tok)), "`{tok}` is not whole in any row:\n{all:#?}");
    }
    let i = all.iter().position(|r| r.contains("https://")).expect("url row");
    let piece = all[i].trim_start();
    assert!(all[i + 1].contains("more lines"), "{all:#?}");
    let next = all[i + 2].trim_start().split(' ').next().unwrap_or_default();
    assert_eq!(format!("{piece}{next}"), URL, "{all:#?}");
}

#[test]
fn trajectory_snapshot_event_body() {
    let mut state = reply_fixture();
    state.sel = Some(OutlineKey::Ev(2));
    press(&mut state, KeyCode::Char('l'));
    assert!(shown_rows(&state).contains(&"Body(2)".to_string()), "{:?}", shown_rows(&state));
    let rows = snapshot_rows(&mut state);
    let at = rows.iter().position(|r| r.contains("#1")).expect("turn row");
    let shown: Vec<&str> = rows[at..at + 6].iter().map(String::as_str).collect();
    assert_eq!(
        shown,
        vec![
            "    #1 USER   ⌄ Check the build  · 1 msg",
            "    #2 ◆   ⌄ https://example.com/docs/architecture/index",
            "                  -layout/shard-0042/manifest.json",
            "                  lists the shards, and the reader",
            "                  merges them at startup before any",
            "                  query runs.",
        ]
    );
    // Header and body, with the whitespace dropped, spell the source exactly: no word repeats at the seam.
    let got: String = std::iter::once("https://example.com/docs/architecture/index".to_string())
        .chain(rows[at + 2..at + 6].iter().map(|r| r.trim().to_string()))
        .collect::<String>()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let want: String = BODY.chars().filter(|c| !c.is_whitespace()).collect();
    assert_eq!(got, want);
}

/// One turn per string, in order. Short strings stay one line at 100 columns; `three_line_prompt`
/// wraps to three.
fn user_turns(texts: &[&str]) -> TracesModalState {
    trajectory(texts.iter().enumerate().map(|(i, t)| ev((i + 1) as i64, "message", "user", t)).collect())
}

/// 42 × "alpha" is three lines in the 84-column prompt cell of a 100-wide trajectory
/// (text column 86, minus the fold mark).
fn three_line_prompt() -> String {
    std::iter::repeat("alpha").take(42).collect::<Vec<_>>().join(" ")
}

/// List rows of a trajectory draw. The status line anchors the bottom; the one header row sits above.
fn list_lines(rows: &[String]) -> Vec<String> {
    assert!(
        rows.last().is_some_and(|l| l.contains("trace index")),
        "status row anchors the list: {rows:#?}"
    );
    rows.get(1..rows.len() - 1).unwrap_or_default().to_vec()
}

#[test]
fn trajectory_snapshot_single_line_blocks_stay_dense() {
    let mut state = user_turns(&["red", "green", "blue"]);
    let list = list_lines(&rows_at(&mut state, 100, 24));
    assert!(list[0].contains("#1") && list[0].contains("red"), "{list:#?}");
    assert!(list[1].contains("#2") && list[1].contains("green"), "{list:#?}");
    assert!(list[2].contains("#3") && list[2].contains("blue"), "{list:#?}");
    assert!(list[3].is_empty(), "no spacer after a single-line block: {list:#?}");
}

#[test]
fn trajectory_snapshot_spacer_around_a_wrapped_turn() {
    let long = three_line_prompt();
    let mut state = user_turns(&["red", long.as_str(), "blue"]);
    let list = list_lines(&rows_at(&mut state, 100, 24));
    let mid = list.iter().position(|r| r.contains("#2")).expect("wrapped turn");
    assert_eq!(mid, 2, "one spacer between the single-line turn and the wrapped one: {list:#?}");
    assert!(list[0].contains("#1") && list[0].contains("red"), "{list:#?}");
    assert!(list[1].is_empty(), "{list:#?}");
    assert!(!list[mid + 1].is_empty() && !list[mid + 2].is_empty(), "the prompt is three lines: {list:#?}");
    assert!(list[mid + 3].is_empty(), "one spacer below the wrapped turn: {list:#?}");
    assert!(list[mid + 4].contains("#3") && list[mid + 4].contains("blue"), "{list:#?}");
}

#[test]
fn trajectory_snapshot_one_spacer_between_tall_blocks() {
    let long = three_line_prompt();
    let mut state = user_turns(&[long.as_str(), long.as_str()]);
    let list = list_lines(&rows_at(&mut state, 100, 24));
    assert!(list[0].contains("#1"), "the first block has no spacer above it: {list:#?}");
    let second = list.iter().position(|r| r.contains("#2")).expect("second turn");
    assert!(second >= 2, "{list:#?}");
    assert!(list[second - 1].is_empty(), "{list:#?}");
    assert!(!list[second - 2].is_empty(), "exactly one spacer between the blocks: {list:#?}");
    assert!(!list[second].is_empty() && !list.get(second + 1).is_some_and(|l| l.is_empty()), "{list:#?}");
}

#[test]
fn trajectory_snapshot_no_spacer_above_the_first_block() {
    let long = three_line_prompt();
    let mut state = user_turns(&[long.as_str(), "blue"]);
    let list = list_lines(&rows_at(&mut state, 100, 24));
    assert!(list[0].contains("#1"), "a multi-line block first on screen has no spacer above it: {list:#?}");
    assert!(!list[1].is_empty(), "the wrapped prompt stays against its header: {list:#?}");
}

#[test]
fn trajectory_snapshot_selection_skips_the_spacer() {
    let long = three_line_prompt();
    let mut state = user_turns(&["red", long.as_str(), "blue"]);
    state.sel = Some(OutlineKey::Turn(3));
    let rows = rows_at(&mut state, 100, 24);
    let y = rows.iter().position(|r| r.contains("#3")).expect("selected turn");
    assert!(y > 5 && rows[y - 1].is_empty(), "the spacer sits above the selected row: {rows:#?}");
    // The terminal-native palette's highlight is Reset, which cannot be told from an unpainted cell.
    let _theme = crate::theme::cache::pin_theme();
    let was_locked = crate::theme::cache::terminal_native_locked();
    crate::theme::cache::set_terminal_native_lock(false);
    struct RestoreLock(bool);
    impl Drop for RestoreLock {
        fn drop(&mut self) {
            crate::theme::cache::set_terminal_native_lock(self.0);
        }
    }
    let _restore = RestoreLock(was_locked);
    let area = Rect::new(0, 0, 100, 24);
    let mut buf = Buffer::empty(area);
    let theme = Theme::current();
    render_trajectory(&mut buf, area, &mut state, &theme);
    assert_ne!(theme.bg_highlight, Color::Reset);
    assert_ne!(buf[(8, (y - 1) as u16)].bg, theme.bg_highlight, "the spacer is not selected");
    assert_eq!(buf[(8, y as u16)].bg, theme.bg_highlight, "the selected row is");
}

#[test]
fn trajectory_snapshot_narrow_list_has_no_spacers() {
    // Height 9: one header row plus the status line leave a list of 7, under the cutoff of 8.
    let long = three_line_prompt();
    let mut state = user_turns(&["red", long.as_str(), "blue"]);
    let list = list_lines(&rows_at(&mut state, 100, 9));
    let mid = list.iter().position(|r| r.contains("#2")).expect("wrapped turn");
    let next = list.iter().position(|r| r.contains("#3")).expect("following turn");
    assert_eq!(mid, 1, "no spacer above the wrapped turn: {list:#?}");
    assert_eq!(next, mid + 3, "three prompt lines, then the next block, with no spacer: {list:#?}");
}

#[test]
fn j_from_the_last_row_of_a_block_steps_one_outline_row() {
    let long = three_line_prompt();
    let mut state = user_turns(&["red", long.as_str(), "blue"]);
    rows_at(&mut state, 100, 24);
    let roots: Vec<usize> = (0..state.oshown.len())
        .filter(|&i| {
            state.oshown.get(i).and_then(|&n| state.outline.nodes.get(n)).is_some_and(|node| node.depth == 0)
        })
        .collect();
    assert!(roots.len() >= 3 && roots[2] > roots[1] + 1, "the wrapped turn is more than one row: {roots:?}");
    let last = roots[2] - 1;
    let len = state.oshown.len();
    state.goto(last);
    press(&mut state, KeyCode::Char('j'));
    assert_eq!(state.sel_pos(), last + 1);
    assert_eq!(state.oshown.len(), len, "a spacer is not an outline row");
}

#[test]
fn turn_row_is_identical_collapsed_and_expanded() {
    let mut state = opener_turn(&opener_prompt(), true);
    let expanded = row_with(&snapshot_rows(&mut state), "#1");
    state.sel = Some(OutlineKey::Turn(1));
    press(&mut state, KeyCode::Char('h'));
    let collapsed = row_with(&snapshot_rows(&mut state), "#1");
    assert!(expanded.contains('⌄') && collapsed.contains('›'), "{expanded}\n{collapsed}");
    assert_eq!(fold_normalised(&collapsed), fold_normalised(&expanded));
}

#[test]
fn event_row_is_identical_collapsed_and_expanded() {
    let mut state = reply_fixture();
    let collapsed = row_with(&snapshot_rows(&mut state), "#2");
    state.sel = Some(OutlineKey::Ev(2));
    press(&mut state, KeyCode::Char('l'));
    let expanded = row_with(&snapshot_rows(&mut state), "#2");
    assert!(collapsed.contains('›') && expanded.contains('⌄'), "{collapsed}\n{expanded}");
    assert!(!collapsed.contains("ASSIST") && !collapsed.ends_with('-'), "chip text and age stay off at 56 cols: {collapsed}");
    assert_eq!(fold_normalised(&collapsed), fold_normalised(&expanded));
}

#[test]
fn dispatch_row_with_child_suffix_is_identical_collapsed_and_expanded() {
    let mut state = dispatch_fixture();
    let collapsed = row_with(&rows_at(&mut state, 90, SNAP_H), "Agent");
    assert!(collapsed.contains("→ Explore index") && collapsed.contains('✓'), "{collapsed}");
    state.sel = Some(OutlineKey::Ev(2));
    press(&mut state, KeyCode::Char('l'));
    let expanded = row_with(&rows_at(&mut state, 90, SNAP_H), "Agent");
    assert_eq!(fold_normalised(&collapsed), fold_normalised(&expanded));
}

#[test]
fn a_prompt_of_three_rows_or_fewer_has_no_more_row() {
    let mut state = opener_turn("Yoooooo please check the commit so the fix landed", false);
    assert!(shown_rows(&state).contains(&"Prompt(1)".to_string()), "{:?}", shown_rows(&state));
    assert!(!shown_rows(&state).iter().any(|r| r.starts_with("PromptMore")), "{:?}", shown_rows(&state));
    assert!(!draw(&mut state, SNAP_W, SNAP_H).contains("more lines"));
}

#[test]
fn selecting_any_prompt_row_selects_the_opener() {
    let mut state = opener_turn(&opener_prompt(), true);
    for key in [OutlineKey::Prompt(1), OutlineKey::PromptMore(1)] {
        state.sel = Some(key);
        assert_eq!(state.selected_event(), Some(0));
    }
    assert_eq!(state.turn_prompt_text(), Some(opener_prompt()));
    state.sel = Some(OutlineKey::PromptMore(1));
    press(&mut state, KeyCode::Char('l'));
    state.sel = Some(OutlineKey::PromptRest(1));
    assert_eq!(state.selected_event(), Some(0));
}

#[test]
fn a_stale_opener_event_key_selects_its_turn() {
    let mut state = opener_turn(&opener_prompt(), true);
    assert!(state.reveal(&OutlineKey::Ev(1)), "the turn stands in for the opener");
    state.sel = Some(OutlineKey::Ev(1));
    state.rebuild_outline();
    assert_eq!(state.sel, Some(OutlineKey::Turn(1)));
}

#[test]
fn a_vanished_prompt_key_selects_its_turn() {
    let mut state = opener_turn(&opener_prompt(), true);
    state.sel = Some(OutlineKey::Prompt(1));
    // The body shrinks to the header: no continuation, so no prompt rows.
    state.bodies.insert(1, "Yoooooo please check".into());
    state.dirty_outline = true;
    draw(&mut state, SNAP_W, SNAP_H);
    assert!(!shown_rows(&state).iter().any(|r| r.starts_with("Prompt")), "{:?}", shown_rows(&state));
    assert_eq!(state.sel, Some(OutlineKey::Turn(1)));
}

#[test]
fn a_prompt_that_appears_on_body_arrival_keeps_the_turn_selected() {
    let mut state = opener_turn("Check the build", false);
    state.goto(0);
    assert!(!shown_rows(&state).iter().any(|r| r.starts_with("Prompt")));
    let grown = "Check the build and then read the logs and report anything that still fails in the nightly job across all shards.";
    assert!(state.settle_body(1, Ok(grown.into())));
    draw(&mut state, SNAP_W, SNAP_H);
    assert!(shown_rows(&state).contains(&"Prompt(1)".to_string()), "{:?}", shown_rows(&state));
    assert_eq!(state.sel, Some(OutlineKey::Turn(1)));
}

#[test]
fn resizing_rebuilds_the_prompt_and_keeps_the_selection() {
    let mut state = opener_turn(&opener_prompt(), true);
    state.goto(0);
    for w in [30u16, 90, 40, SNAP_W] {
        let screen = draw(&mut state, w, SNAP_H);
        assert!(screen.contains("#1"), "{screen}");
        assert_eq!(state.outline_w, w as usize - 14);
        assert_eq!(state.sel, Some(OutlineKey::Turn(1)));
    }
}

#[test]
fn narrow_rows_drop_the_counts_before_the_header() {
    // Text cell 12: the counts would leave 1 cell for the header, under MIN_HEAD_W, so they go.
    let mut state = reply_fixture();
    let rows = rows_at(&mut state, 26, SNAP_H);
    let turn = row_with(&rows, "#1");
    assert!(turn.contains("Check") && !turn.contains('·'), "{turn}");
    // Text cell 20: 9 cells of counts leave 9 for the header, so they stay.
    let rows = rows_at(&mut state, 34, SNAP_H);
    let turn = row_with(&rows, "#1");
    assert!(turn.contains("Check") && turn.contains("· 1 msg"), "{turn}");
    // Body expanded at the narrow width: no panic, header still shown.
    state.sel = Some(OutlineKey::Ev(2));
    press(&mut state, KeyCode::Char('l'));
    let rows = rows_at(&mut state, 26, SNAP_H);
    assert!(!row_with(&rows, "#2").trim().is_empty());
}

#[test]
fn status_line_expires_after_four_seconds() {
    let mut s = TracesModalState::open_with_hosts(None, vec![]);
    s.set_status("indexed 3 changed files");
    s.poll_live_at(0);
    assert_eq!(s.status.as_deref(), Some("indexed 3 changed files"));
    s.status_at = Some(Instant::now() - Duration::from_secs(5));
    s.poll_live_at(0);
    assert!(s.status.is_none());
    assert!(s.status_at.is_none());
}

fn mouse_at(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent { kind, column, row, modifiers: KeyModifiers::NONE }
}

fn click_at(state: &mut TracesModalState, column: u16, row: u16) -> InputOutcome {
    handle_traces_mouse(state, &mouse_at(MouseEventKind::Down(MouseButton::Left), column, row))
}

fn ledger_rows(n: usize) -> TracesModalState {
    let mut state = TracesModalState::open_with_hosts(None, vec![]);
    state.clear_status();
    state.sessions = (0..n)
        .map(|i| SessionRow { id: format!("s{i}"), title: format!("task {i}"), ..row("dsh", "/h/x.jsonl") })
        .collect();
    state.rebuild_ledger();
    state
}

fn paint_ledger(state: &mut TracesModalState, w: u16, h: u16) -> Buffer {
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    render_ledger(&mut buf, area, state, &Theme::current());
    buf
}

fn paint_trajectory(state: &mut TracesModalState, w: u16, h: u16) -> Buffer {
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    render_trajectory(&mut buf, area, state, &Theme::current());
    buf
}

fn find_glyph(buf: &Buffer, glyph: &str) -> Option<(u16, u16)> {
    let area = buf.area;
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            if buf[(x, y)].symbol() == glyph {
                return Some((x, y));
            }
        }
    }
    None
}

#[test]
fn row_at_y_walks_heights_gaps_and_scroll() {
    // 2-line row, a height-0 row, then a 1-line row whose pre-spacer sits on y=12.
    let heights = [2, 0, 1];
    let gaps = [(0, 0), (0, 0), (1, 0)];
    let hit = row_at_y(11, 10, 20, 0, &heights, &gaps).unwrap();
    assert_eq!((hit.index, hit.top), (0, 10), "lower line of a tall row stays that row");
    assert!(row_at_y(12, 10, 20, 0, &heights, &gaps).is_none(), "spacer is not a row");
    assert_eq!(row_at_y(13, 10, 20, 0, &heights, &gaps).unwrap().index, 2);
    // Scrolled in: the first drawn row's pre-spacer is not painted, so y=10 is row 2.
    assert_eq!(row_at_y(10, 10, 20, 2, &[1, 1, 1], &[(0, 0), (0, 0), (1, 0)]).unwrap().index, 2);
    assert!(row_at_y(9, 10, 20, 0, &heights, &gaps).is_none());
    assert!(row_at_y(20, 10, 20, 0, &heights, &gaps).is_none());
}

#[test]
fn mouse_click_selects_a_ledger_row_and_second_click_opens_it() {
    let mut state = ledger_rows(6);
    let _ = paint_ledger(&mut state, 80, 12);
    // Header is row 2; the first session is row 3. Row 5 is session s2.
    assert!(matches!(click_at(&mut state, 40, 2), InputOutcome::Unchanged), "header is not a row");
    assert!(matches!(click_at(&mut state, 90, 5), InputOutcome::Unchanged), "outside the list");
    assert_eq!(state.selected, 0);
    assert!(matches!(click_at(&mut state, 40, 5), InputOutcome::Changed));
    assert_eq!(state.selected, 2);
    assert_eq!(state.mode, Mode::List);
    assert!(matches!(click_at(&mut state, 40, 5), InputOutcome::Changed));
    assert_eq!(state.mode, Mode::Trajectory);
    assert_eq!(state.session.as_ref().map(|s| s.id.as_str()), Some("s2"));
}

#[test]
fn second_click_on_a_past_grok_row_opens_it_read_only() {
    let mut state = ledger_rows(6);
    state.sessions[2].source = "grok".into();
    state.rebuild_ledger();
    let _ = paint_ledger(&mut state, 80, 12);
    assert!(matches!(click_at(&mut state, 40, 5), InputOutcome::Changed));
    let open = click_at(&mut state, 40, 5);
    assert!(matches!(open, InputOutcome::Action(Action::TracesOpenGrok(r)) if r.id == "s2"));
}

#[test]
fn mouse_wheel_moves_ledger_selection_by_three_and_scrolls() {
    let mut state = ledger_rows(20);
    let _ = paint_ledger(&mut state, 80, 8);
    // List height is 5 (rows start at y=3). Selection 0 is already at the top.
    let up = handle_traces_mouse(&mut state, &mouse_at(MouseEventKind::ScrollUp, 10, 4));
    assert!(matches!(up, InputOutcome::Unchanged));
    assert_eq!(state.selected, 0);
    assert!(matches!(handle_traces_mouse(&mut state, &mouse_at(MouseEventKind::ScrollDown, 10, 4)), InputOutcome::Changed));
    assert_eq!((state.selected, state.scroll), (3, 0));
    assert!(matches!(handle_traces_mouse(&mut state, &mouse_at(MouseEventKind::ScrollDown, 10, 4)), InputOutcome::Changed));
    assert_eq!((state.selected, state.scroll), (6, 2));
}

#[test]
fn mouse_fold_click_toggles_that_ledger_row() {
    let mut state = tree_state(&[("r", None), ("c1", Some("r")), ("g1", Some("c1")), ("gg1", Some("g1")), ("c2", Some("r"))]);
    state.clear_status();
    assert_eq!(shown(&state), ["r", "c1", "c2"]);
    let buf = paint_ledger(&mut state, 140, 20);
    let (x, y) = find_glyph(&buf, crate::glyphs::chevron()).expect("collapsed fold glyph");
    assert!(matches!(click_at(&mut state, x, y), InputOutcome::Changed));
    assert_eq!(shown(&state), ["r", "c1", "g1", "c2"], "the triangle toggles, it does not open");
    assert_eq!(state.mode, Mode::List);
    assert_eq!(state.selected_session().map(|s| s.id.as_str()), Some("c1"));
}

#[test]
fn mouse_trajectory_selects_scrolls_and_toggles_a_fold() {
    let mut state = user_turns(&["a", "b", "c", "d", "e", "f", "g", "h"]);
    state.clear_status();
    let _ = paint_trajectory(&mut state, 100, 8);
    // One-row compact header: the list starts at y=1 and is 7 lines tall. Row 1 is "b".
    assert!(matches!(click_at(&mut state, 40, 2), InputOutcome::Changed));
    assert_eq!(state.sel_pos(), 1);
    assert!(matches!(handle_traces_mouse(&mut state, &mouse_at(MouseEventKind::ScrollDown, 40, 6)), InputOutcome::Changed));
    assert_eq!(state.sel_pos(), 4);
    assert_eq!(state.event_scroll, 0, "every row still fits the 7-line viewport");

    let mut state = trajectory(three_calls());
    state.clear_status();
    let buf = paint_trajectory(&mut state, 100, 24);
    let (x, y) = find_glyph(&buf, crate::glyphs::chevron_down()).expect("open fold glyph");
    let before = shown_rows(&state);
    assert!(before.len() > 1, "{before:?}");
    assert!(matches!(click_at(&mut state, x, y), InputOutcome::Changed));
    assert_eq!(shown_rows(&state), ["Turn(1)"]);
    assert_eq!(state.mode, Mode::Trajectory, "a fold click is not Enter");
}

#[test]
fn mouse_inspector_ignores_clicks_and_the_wheel() {
    let mut state = trajectory(three_calls());
    state.mode = Mode::Inspector;
    let sel = state.sel.clone();
    let scroll = state.event_scroll;
    assert!(matches!(click_at(&mut state, 14, 5), InputOutcome::Unchanged));
    assert!(matches!(handle_traces_mouse(&mut state, &mouse_at(MouseEventKind::ScrollDown, 14, 5)), InputOutcome::Unchanged));
    assert_eq!(state.mode, Mode::Inspector);
    assert_eq!(state.sel, sel);
    assert_eq!(state.event_scroll, scroll);
}

/// An inspector on a Bash call with script `script` and result `out`; `raw` is a fake source line.
fn payload_state(script: &str, out: &str) -> TracesModalState {
    let mut state = trajectory(three_calls());
    let own = Ok(Some(format!("{{\"input\":{{\"command\":{script:?}}}}}")));
    let res = Some((Ok(Some(format!("{{\"output\":{out:?}}}"))), false));
    state.payload.open(Some(compose_body(own, res)), Shape::Call);
    state.raw = Some("{\n  \"parentId\": \"p1\"\n}".into());
    let line = state.selected_event().map(|i| state.events[i].line).unwrap_or(1);
    state.raw_lines.insert(line, "RAWLINE".into());
    state.mode = Mode::Inspector;
    state
}

#[test]
fn inspector_opens_on_the_payload_and_m_flips_to_json_and_back() {
    let mut state = payload_state("python3 - <<EOF\nprint(1)\nEOF", "1");
    let rows = rows_at(&mut state, 100, 24).join("\n");
    assert!(rows.contains("1 │ python3 - <<EOF") && rows.contains("3 │ EOF") && rows.contains(RESULT_SEP), "{rows}");
    assert!(!rows.contains("parentId"), "{rows}");
    press(&mut state, KeyCode::Char('m'));
    let rows = rows_at(&mut state, 100, 24).join("\n");
    assert!(rows.contains("parentId") && rows.contains("line "), "{rows}");
    assert!(!rows.contains("python3 -"), "{rows}");
    press(&mut state, KeyCode::Esc);
    assert_eq!(state.mode, Mode::Inspector, "Esc leaves metadata first");
    assert!(!state.payload.meta);
    press(&mut state, KeyCode::Esc);
    assert_eq!(state.mode, Mode::Trajectory);
}

#[test]
fn w_toggles_wrap_in_both_views() {
    let long = "x".repeat(200);
    let mut state = payload_state(&long, "r");
    let count = |rows: &[String]| rows.iter().filter(|r| r.contains("xxxx")).count();
    assert!(count(&rows_at(&mut state, 80, 24)) > 1, "payload wraps by default");
    press(&mut state, KeyCode::Char('w'));
    assert_eq!(count(&rows_at(&mut state, 80, 24)), 1, "w truncates");
    state.raw = Some(format!("{{\"k\": \"{long}\"}}"));
    press(&mut state, KeyCode::Char('m'));
    assert_eq!(count(&rows_at(&mut state, 80, 24)), 1, "metadata honours the same toggle");
    press(&mut state, KeyCode::Char('w'));
    assert!(count(&rows_at(&mut state, 80, 24)) > 1, "metadata wraps when w is on");
}

#[test]
fn y_copies_the_command_and_capital_y_the_raw_line() {
    let mut state = payload_state("echo a\necho b", "out");
    let copied = |o: InputOutcome| match o {
        InputOutcome::Action(Action::TracesCopy { text }) => text,
        _ => panic!("no copy action"),
    };
    let y = handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
    assert_eq!(copied(y), "echo a\necho b", "no margin, no separator, no result");
    let upper = handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('Y'), KeyModifiers::SHIFT));
    assert_eq!(copied(upper), "RAWLINE");
}

#[test]
fn inspector_scrolls_by_page_and_to_the_ends() {
    let out = (1..=100).map(|i| format!("l{i}")).collect::<Vec<_>>().join("\n");
    let mut state = payload_state("c", &out);
    rows_at(&mut state, 80, 24);
    handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL));
    assert_eq!(state.raw_scroll, 10);
    handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    assert_eq!(state.raw_scroll, 0);
    press(&mut state, KeyCode::Char('G'));
    assert!(rows_at(&mut state, 80, 24).iter().any(|r| r.contains("l100")), "G reaches the last line");
    press(&mut state, KeyCode::Char('g'));
    assert_eq!(state.raw_scroll, 0);
}

#[test]
fn inspector_hints_list_the_keys_that_work() {
    let mut state = payload_state("c", "o");
    let hints = hint_labels(&state, 120);
    for want in ["j/k scroll", "g/G ends", "w wrap", "m metadata", "y copy", "Y copy json", "Esc back"] {
        assert!(hints.contains(&want), "{hints:?}");
    }
    assert!(!hints.contains(&"r retry"));
    state.payload.open(Some(Err("io".into())), Shape::Call);
    assert!(hint_labels(&state, 120).contains(&"r retry"));
}

fn modal_screen(state: &mut TracesModalState, w: u16, h: u16) -> String {
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    render_traces_modal(&mut buf, area, state, false);
    (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>().trim_end().to_string()).collect::<Vec<_>>().join("\n")
}

/// Polls until the follow worker has answered its first tick.
fn follow_settled(state: &mut TracesModalState) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !state.follow_view.as_ref().is_some_and(|f| f.visible().len() > 1) && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(10));
        state.poll_live();
    }
}

#[test]
fn enter_opens_an_ended_pi_row_read_only_and_follows_a_live_one() {
    let (_tmp, mut state) = claude_fixture();
    state.sessions[0].source = "pi".into();
    state.rebuild_ledger();
    assert!(state.selected_live());
    let enter = handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(enter, InputOutcome::Action(Action::TracesOpenClaude(r)) if r.source == "pi" && r.status == Status::Active));
    assert_eq!(state.mode, Mode::List);
    state.sessions[0].status = Status::Completed;
    state.rebuild_ledger();
    let enter = handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(enter, InputOutcome::Action(Action::TracesOpenClaude(r)) if r.source == "pi"), "an ended Pi row opens the read-only view");
}

#[test]
fn f_follows_the_selected_session_and_esc_returns_to_the_list() {
    let (_tmp, mut state) = claude_fixture();
    assert!(state.selected_session().is_some_and(|s| s.title.contains("index everything")));
    press(&mut state, KeyCode::Char('f'));
    assert_eq!(state.mode, Mode::Follow);
    follow_settled(&mut state);
    let screen = modal_screen(&mut state, 100, 30);
    assert!(screen.contains("› index everything please"), "{screen}");
    assert!(screen.contains("◆ Agent"), "{screen}");
    assert!(screen.contains("j/k scroll") && screen.contains("Tab agent") && screen.contains("e next error"), "hints\n{screen}");
    // j pauses the tail; G resumes it.
    press(&mut state, KeyCode::Char('k'));
    assert!(modal_screen(&mut state, 100, 14).contains("paused"));
    press(&mut state, KeyCode::Char('G'));
    assert!(!modal_screen(&mut state, 100, 14).contains("paused"), "the pinned tail needs no status line");
    assert!(wants_esc(&state));
    press(&mut state, KeyCode::Esc);
    assert_eq!((state.mode, state.follow_view.is_none()), (Mode::List, true));
}

#[test]
fn enter_follows_a_live_claude_row_and_opens_an_ended_one_read_only() {
    let (_tmp, mut state) = claude_fixture();
    // The fixture's files are fresh, so its row is live.
    assert!(state.selected_live());
    let enter = handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(enter, InputOutcome::Action(Action::TracesOpenClaude(r)) if r.source == "claude" && r.status == Status::Active));
    assert_eq!(state.mode, Mode::List);
    state.sessions[0].status = Status::Completed;
    state.rebuild_ledger();
    assert!(!state.selected_live());
    let enter = handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(enter, InputOutcome::Action(Action::TracesOpenClaude(_))), "an ended Claude row opens the read-only view");
    assert_eq!(state.mode, Mode::List);
}

#[test]
fn enter_opens_an_ended_codex_row_read_only_and_follows_a_live_one() {
    let (_tmp, mut state) = claude_fixture();
    state.sessions[0].source = "codex".into();
    state.rebuild_ledger();
    assert!(state.selected_live() && state.past_to_open().is_none());
    state.sessions[0].status = Status::Completed;
    state.rebuild_ledger();
    let enter = handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(enter, InputOutcome::Action(Action::TracesOpenClaude(r)) if r.source == "codex"));
}

#[test]
fn enter_on_a_followed_call_opens_its_payload_and_esc_comes_back() {
    let (_tmp, mut state) = claude_fixture();
    press(&mut state, KeyCode::Char('f'));
    follow_settled(&mut state);
    press(&mut state, KeyCode::Enter);
    assert_eq!(state.mode, Mode::Follow, "nothing is highlighted while the tail is pinned");
    // The live subagent's rows follow the parent's; up from the tail (its reply) is its Bash call.
    press(&mut state, KeyCode::Char('k'));
    assert!(state.follow_view.as_ref().and_then(|f| f.selected_call()).is_some());
    let closed = modal_screen(&mut state, 100, 40);
    assert!(!closed.contains("── result ──"), "highlighting a call does not open it\n{closed}");
    press(&mut state, KeyCode::Char('l'));
    let inline = modal_screen(&mut state, 100, 40);
    assert!(inline.contains("│ ── result ──") && inline.contains("│ ok"), "l shows the call's result inline\n{inline}");
    press(&mut state, KeyCode::Char('k'));
    assert!(modal_screen(&mut state, 100, 40).contains("│ ── result ──"), "an opened call stays open when the cursor moves off");
    press(&mut state, KeyCode::Char('j'));
    press(&mut state, KeyCode::Char('h'));
    assert!(!modal_screen(&mut state, 100, 40).contains("── result ──"), "h closes it");
    press(&mut state, KeyCode::Enter);
    assert_eq!((state.mode, state.follow_return), (Mode::Inspector, true));
    let screen = modal_screen(&mut state, 100, 14);
    assert!(screen.contains("rg index") && screen.contains("── result ──") && screen.contains("ok"), "the call, then its result\n{screen}");
    assert!(state.raw_source_line().is_some_and(|l| l.contains("tool_use")), "Y copies the raw line");
    press(&mut state, KeyCode::Esc);
    assert_eq!(state.mode, Mode::Follow);
    press(&mut state, KeyCode::Char('o'));
    assert_eq!((state.mode, state.follow_view.is_none()), (Mode::Trajectory, true));
}

#[test]
fn f_follows_a_subagent_alone_and_p_returns_to_the_agent_row_that_spawned_it() {
    let (_tmp, mut state) = claude_fixture();
    press(&mut state, KeyCode::Char('f'));
    follow_settled(&mut state);
    let root = state.follow_view.as_ref().unwrap().root.id.clone();
    press(&mut state, KeyCode::Char('f'));
    assert_eq!(state.follow_view.as_ref().unwrap().root.id, root, "nothing is highlighted while the tail is pinned");
    press(&mut state, KeyCode::Char('g'));
    press(&mut state, KeyCode::Char('f'));
    assert_eq!(state.follow_view.as_ref().unwrap().root.id, root, "f on a root row does nothing");
    press(&mut state, KeyCode::Char('p'));
    assert_eq!(state.follow_view.as_ref().unwrap().root.id, root, "p in a root session does nothing");
    // Up from the tail (the subagent's reply) is its Bash call.
    press(&mut state, KeyCode::Char('G'));
    press(&mut state, KeyCode::Char('k'));
    press(&mut state, KeyCode::Char('f'));
    let kid = state.follow_view.as_ref().unwrap().root.clone();
    assert_eq!((state.mode, kid.parent_id.as_deref()), (Mode::Follow, Some(root.as_str())), "f follows the subagent alone");
    assert_ne!(kid.id, root);
    press(&mut state, KeyCode::Char('p'));
    follow_settled(&mut state);
    let f = state.follow_view.as_ref().unwrap();
    assert_eq!(f.root.id, root, "p follows the parent");
    assert_eq!(f.selected_call().map(|(_, c)| c.tool.as_str()), Some("Agent"), "the cursor is on the Agent row that spawned it");
}

#[test]
fn enter_on_a_followed_prompt_opens_the_whole_brief_and_esc_comes_back() {
    let (_tmp, mut state) = claude_fixture();
    let brief: String = (0..10).map(|n| format!("brief line {n}")).collect::<Vec<_>>().join("\n");
    let mut f = Follow::bare(state.sessions[0].clone());
    let root = f.root.id.clone();
    f.apply(&[serde_json::json!({"v": 1, "kind": "user", "agent": root, "depth": 0, "line": 0, "ts": 1_000, "text": brief})], 2_000);
    state.follow_view = Some(f);
    state.mode = Mode::Follow;
    press(&mut state, KeyCode::Enter);
    assert_eq!(state.mode, Mode::Follow, "nothing is highlighted while the tail is pinned");
    press(&mut state, KeyCode::Char('g'));
    press(&mut state, KeyCode::Enter);
    assert_eq!((state.mode, state.follow_return), (Mode::Inspector, true));
    assert_eq!(state.payload.body, Some(Ok(brief.clone())));
    let screen = modal_screen(&mut state, 100, 20);
    assert!(screen.contains("brief line 0") && screen.contains("brief line 9"), "the whole brief\n{screen}");
    press(&mut state, KeyCode::Esc);
    assert_eq!(state.mode, Mode::Follow);
}

#[test]
fn the_list_hint_offers_f_for_a_local_row_only() {
    let (_tmp, state) = claude_fixture();
    assert!(hint_labels(&state, u16::MAX).contains(&"f follow"));
    assert!(!hint_labels(&list_state("", "", vec![]), u16::MAX).contains(&"f follow"), "nothing selected");
}

fn live_row(id: &str, source: &str) -> SessionRow {
    SessionRow { id: id.into(), source: source.into(), title: id.into(), status: Status::Active, ..Default::default() }
}

#[test]
fn board_enter_opens_grok_view_for_a_live_row_it_reads_and_f_falls_back_to_it_without_an_index() {
    for key in [KeyCode::Enter, KeyCode::Char('f')] {
        let mut state = TracesModalState::open(None);
        state.set_shown_for_test(vec![live_row("claude:a", "claude")], HashMap::new());
        let out = handle_traces_key(&mut state, &KeyEvent::new(key, KeyModifiers::NONE));
        assert!(
            matches!(out, InputOutcome::Action(Action::TracesOpenClaude(ref r)) if r.id == "claude:a"),
            "{key:?} on a live Claude row opens grok's view when there is no index to build the deck from"
        );
        assert_eq!(state.mode, Mode::List, "no follow deck");
    }
    let mut state = TracesModalState::open(None);
    state.set_shown_for_test(vec![live_row("cursor:a", "cursor")], HashMap::new());
    let out = handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(!matches!(out, InputOutcome::Action(_)), "grok's view cannot read Cursor");
}

#[test]
fn f_opens_the_deck_for_an_ended_claude_row_and_enter_stays_grok_view() {
    let (_tmp, mut state) = claude_fixture();
    state.board = Some(board::Board::new());
    let mut ended = state.selected_session().expect("row").clone();
    ended.status = Status::Completed;
    state.set_shown_for_test(vec![ended.clone()], HashMap::new());
    let enter = handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(enter, InputOutcome::Action(Action::TracesOpenClaude(_))), "Enter is grok's view");
    assert_eq!(state.mode, Mode::List);
    press(&mut state, KeyCode::Char('f'));
    assert_eq!((state.mode, state.follow_view.as_ref().map(|f| f.root.id.clone())), (Mode::Follow, Some(ended.id.clone())));
    // The deck's `v` goes to grok's view of the same session.
    let v = handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE));
    match &v {
        InputOutcome::Action(Action::TracesOpenClaude(r)) => assert_eq!(r.id, ended.id),
        InputOutcome::Action(_) => panic!("other action"),
        InputOutcome::Changed => panic!("changed: {:?}", state.status_line()),
        InputOutcome::Unchanged => panic!("unchanged: mode {:?} follow {}", state.mode, state.follow_view.is_some()),
        _ => panic!("other outcome"),
    }
}

#[test]
fn the_deck_draws_its_stats_band_and_o_asks_for_a_call_first() {
    let (_tmp, mut state) = claude_fixture();
    state.board = Some(board::Board::new());
    let row = state.selected_session().expect("row").clone();
    state.set_shown_for_test(vec![row], HashMap::new());
    press(&mut state, KeyCode::Char('f'));
    follow_settled(&mut state);
    let screen = modal_screen(&mut state, 110, 36);
    for want in ["perf", "calls", "errors", "system", "project", "files edited"] {
        assert!(screen.contains(want), "missing {want:?}\n{screen}");
    }
    press(&mut state, KeyCode::Char('S'));
    assert!(!modal_screen(&mut state, 110, 36).contains("project"), "S hides the band");
    press(&mut state, KeyCode::Char('O'));
    assert!(state.status_line().is_some_and(|s| s.contains("highlight a call")), "{:?}", state.status_line());
    assert_eq!(state.mode, Mode::Follow);
    // The keys are listed in ?.
    press(&mut state, KeyCode::Char('?'));
    let help = modal_screen(&mut state, 130, 40);
    for want in ["stdout and stderr", "stats band", "files read and edited", "only calls of one tool", "previous / next trace", "one row per run"] {
        assert!(help.contains(want), "? lists {want:?}\n{help}");
    }
}

#[test]
fn arrows_follow_the_neighbouring_traces_without_going_back_to_the_board() {
    let (_tmp, mut state) = claude_fixture();
    state.board = Some(board::Board::new());
    state.set_shown_for_test(vec![live_row("claude:a", "claude"), live_row("claude:b", "claude"), live_row("claude:c", "claude")], HashMap::new());
    press(&mut state, KeyCode::Char('j'));
    press(&mut state, KeyCode::Char('f'));
    let at = |s: &TracesModalState| s.follow_view.as_ref().map(|f| f.root.id.clone()).unwrap_or_default();
    assert_eq!((state.mode, at(&state).as_str()), (Mode::Follow, "claude:b"));
    press(&mut state, KeyCode::Right);
    assert_eq!((state.mode, at(&state).as_str()), (Mode::Follow, "claude:c"), "→ follows the next trace on the board");
    press(&mut state, KeyCode::Right);
    assert_eq!(at(&state), "claude:c", "the last trace has no next");
    press(&mut state, KeyCode::Left);
    press(&mut state, KeyCode::Left);
    assert_eq!(at(&state), "claude:a");
    press(&mut state, KeyCode::Left);
    assert_eq!((state.mode, at(&state).as_str()), (Mode::Follow, "claude:a"), "the first has no previous");
    press(&mut state, KeyCode::Esc);
    press(&mut state, KeyCode::Char('f'));
    assert_eq!(at(&state), "claude:a", "Esc left the board on the row last followed");
}

#[test]
fn live_others_and_next_live_skip_the_current_session_and_other_machines() {
    let mut state = TracesModalState::open(None);
    let mut remote = live_row("sab-air:b", "claude");
    remote.host = Some("sab-air".into());
    let mut ended = live_row("claude:d", "claude");
    ended.status = Status::Completed;
    state.set_shown_for_test(vec![live_row("claude:a", "claude"), remote, live_row("pi:c", "pi"), ended], HashMap::new());
    let others: Vec<String> = state.live_others("claude:a").into_iter().map(|r| r.id).collect();
    assert_eq!(others, ["sab-air:b", "pi:c"], "running only, the current one left out");
    assert_eq!(state.next_live("claude:a", false).map(|r| r.id).as_deref(), Some("pi:c"));
    assert_eq!(state.next_live("pi:c", false).map(|r| r.id).as_deref(), Some("claude:a"));
    assert_eq!(state.next_live("claude:a", true).map(|r| r.id).as_deref(), Some("pi:c"));
}

/// The modal as the user sees it: the board or the deck when one is up.
fn screen(state: &mut TracesModalState, w: u16, h: u16) -> String {
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    render_traces_modal(&mut buf, area, state, false);
    (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect::<Vec<_>>().join("\n")
}

/// A running session in a Rex pane; its harness is this test process, alive by definition.
fn rex_row(id: &str, source: &str) -> SessionRow {
    let pane = xai_grok_traces::control::Pane::Rex { server: None, session: Some("s1".into()), block: "b1".into() };
    SessionRow { native_id: Some("n1".into()), pane: Some(pane.encode()), harness_pid: Some(i64::from(std::process::id())), ..live_row(id, source) }
}

fn argv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

#[test]
fn r_on_a_running_session_never_resumes_it() {
    let mut state = TracesModalState::open(None);
    state.set_shown_for_test(vec![rex_row("claude:a", "claude")], HashMap::new());
    for _ in 0..2 {
        let out = handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
        assert!(!matches!(out, InputOutcome::Action(Action::TracesResume { .. })));
    }
    assert!(state.status.as_deref().is_some_and(|s| s.contains("second writer") && s.contains("J jumps")), "{:?}", state.status);
    // Quiet for over five minutes (Idle) but its harness still runs: still a second writer.
    let mut quiet = rex_row("claude:a", "claude");
    quiet.status = Status::Idle;
    state.set_shown_for_test(vec![quiet], HashMap::new());
    state.status = None;
    for _ in 0..2 {
        let out = handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
        assert!(!matches!(out, InputOutcome::Action(Action::TracesResume { .. })));
    }
    assert!(state.status.as_deref().is_some_and(|s| s.contains("second writer")), "{:?}", state.status);
}

#[test]
fn a_quiet_session_whose_harness_runs_is_still_steered_and_one_whose_harness_is_gone_is_not() {
    let mut state = TracesModalState::open(None);
    let mut quiet = rex_row("claude:a", "claude");
    quiet.status = Status::Idle;
    state.set_shown_for_test(vec![quiet.clone()], HashMap::new());
    press(&mut state, KeyCode::Char('J'));
    assert_eq!(state.ctl.ran.len(), 1, "idle at its prompt for over five minutes, still running: {:?}", state.status);
    let mut gone = quiet;
    gone.status = Status::Active;
    gone.harness_pid = None;
    state.set_shown_for_test(vec![gone], HashMap::new());
    press(&mut state, KeyCode::Char('s'));
    assert!(!state.steering(), "written a minute ago but no harness to type into");
    assert!(state.status.as_deref().is_some_and(|s| s.contains("not running")), "{:?}", state.status);
}

#[test]
fn a_session_on_a_permission_card_is_typed_into_jumped_to_and_stopped() {
    let mut state = TracesModalState::open(None);
    let row = rex_row("claude:a", "claude");
    let card = LiveRow { session_id: row.id.clone(), state: LiveState::Waiting, ..Default::default() };
    state.set_live(vec![card], vec![]);
    state.set_shown_for_test(vec![row], HashMap::new());
    press(&mut state, KeyCode::Char('s'));
    press(&mut state, KeyCode::Enter);
    assert!(state.steering(), "a steer is taken on a card too: {:?}", state.status);
    assert!(!state.status.as_deref().is_some_and(|s| s.contains("permission card")), "{:?}", state.status);
    press(&mut state, KeyCode::Esc);
    press(&mut state, KeyCode::Char('J'));
    press(&mut state, KeyCode::Char('x'));
    press(&mut state, KeyCode::Char('x'));
    assert_eq!(state.ctl.ran.len(), 2, "jump and stop still go");
}

#[test]
fn a_steer_on_a_permission_card_read_from_receipts_is_sent() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let t = home.join(".claude/projects/-w/c1.jsonl");
    std::fs::create_dir_all(t.parent().unwrap()).unwrap();
    std::fs::write(&t, "{\"type\":\"user\",\"timestamp\":\"2026-10-01T00:00:00Z\",\"cwd\":\"/w\",\"sessionId\":\"c1\",\"message\":{\"role\":\"user\",\"content\":\"task\"}}\n").unwrap();
    // The index skips files under its own folder: it lives beside the home, not above it.
    let mut idx = TraceIndex::open(&tmp.path().join("idx/t.sqlite")).unwrap();
    let root = xai_grok_traces::Root { id: "claude".into(), source: "claude".into(), path: home.join(".claude/projects"), format: xai_grok_traces::Format::Jsonl, file_name: None };
    idx.scan(&[root]).unwrap();
    let mut row = idx.list_sessions(&xai_grok_traces::SessionFilter { source: Some("claude".into()), ..Default::default() }).unwrap().into_iter().next().expect("indexed");
    for (at_ms, event) in [(1, "UserPromptSubmit"), (2, "PermissionRequest")] {
        let r = xai_grok_traces::Receipt { at_ms, source: "claude".into(), event: event.into(), session_id: Some(row.id.clone()), ..Default::default() };
        idx.record_receipt(&r).unwrap();
    }
    let rex = rex_row(&row.id, "claude");
    (row.pane, row.harness_pid, row.status) = (rex.pane, rex.harness_pid, Status::Active);
    let mut state = TracesModalState::open(Some(idx));
    state.mode = Mode::List;
    state.set_shown_for_test(vec![row], HashMap::new());
    assert!(state.live_rows.is_empty(), "the board, not the Live screen");
    press(&mut state, KeyCode::Char('s'));
    press(&mut state, KeyCode::Enter);
    press(&mut state, KeyCode::Char('y'));
    press(&mut state, KeyCode::Enter);
    assert!(!state.ctl.ran.is_empty(), "the steer is sent: {:?}", state.status);
    assert!(!state.status.as_deref().is_some_and(|s| s.contains("permission card")), "{:?}", state.status);
}

#[test]
fn the_first_x_is_disarmed_by_any_other_key_and_a_held_x_never_stops() {
    let mut state = TracesModalState::open(None);
    state.set_shown_for_test(vec![rex_row("claude:a", "claude")], HashMap::new());
    press(&mut state, KeyCode::Char('x'));
    press(&mut state, KeyCode::Char('?'));
    press(&mut state, KeyCode::Char('?'));
    press(&mut state, KeyCode::Char('x'));
    assert!(state.ctl.ran.is_empty(), "the help key in between disarmed it");
    let mut held = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE);
    held.kind = KeyEventKind::Repeat;
    handle_traces_key(&mut state, &held);
    assert!(state.ctl.ran.is_empty(), "a repeat is not a second press");
}

#[test]
fn esc_on_the_boards_help_closes_the_help_not_the_list() {
    let mut state = TracesModalState::open(None);
    assert!(!wants_esc(&state), "the board's own Esc closes the list");
    press(&mut state, KeyCode::Char('?'));
    assert!(state.help);
    assert!(wants_esc(&state), "the help takes Esc, so the modal (and standalone grok traces) stays");
}

#[test]
fn a_paste_while_steering_goes_into_the_line() {
    let mut state = TracesModalState::open(None);
    state.set_shown_for_test(vec![rex_row("claude:a", "claude")], HashMap::new());
    assert!(!state.steer_paste("lost"), "no line open");
    press(&mut state, KeyCode::Char('s'));
    assert!(!state.steer_paste("lost"), "a warning is up, no line yet");
    press(&mut state, KeyCode::Char('s'));
    assert!(state.steer_paste("two\nlines"));
    press(&mut state, KeyCode::Enter);
    assert_eq!(state.ctl.ran[0][0], argv(&["rex", "send", "-b", "b1", "--", "two lines"]));
}

#[test]
fn a_session_in_a_rex_pane_is_jumped_to_stopped_on_the_second_x_and_steered() {
    let mut state = TracesModalState::open(None);
    state.set_shown_for_test(vec![rex_row("claude:a", "claude")], HashMap::new());
    assert!(screen(&mut state, 100, 12).contains("rex"), "the row's badge says what can act on it");
    press(&mut state, KeyCode::Char('J'));
    assert_eq!(state.ctl.ran, [vec![argv(&["rex", "block", "focus", "-s", "s1", "b1"])]]);
    press(&mut state, KeyCode::Char('x'));
    assert_eq!(state.ctl.ran.len(), 1, "the first x only warns");
    assert!(state.warning().is_some_and(|s| s.contains("Stop the running turn of \"claude:a\"")), "{:?}", state.warning());
    press(&mut state, KeyCode::Char('x'));
    assert_eq!(state.ctl.ran[1], [argv(&["rex", "send-key", "-b", "b1", "escape"])]);

    press(&mut state, KeyCode::Char('s'));
    press(&mut state, KeyCode::Enter);
    for c in "go on".chars() {
        press(&mut state, KeyCode::Char(c));
    }
    let scr = screen(&mut state, 100, 12);
    assert!(scr.contains("steer claude:a: go on"), "{scr}");
    press(&mut state, KeyCode::Enter);
    assert_eq!(state.ctl.ran[2], [argv(&["rex", "send", "-b", "b1", "--", "go on"]), argv(&["rex", "send-key", "-b", "b1", "enter"])]);
    assert!(!state.steering());

    press(&mut state, KeyCode::Char('s'));
    press(&mut state, KeyCode::Enter);
    press(&mut state, KeyCode::Esc);
    assert!(!state.steering() && state.ctl.ran.len() == 3, "Esc drops the line");
    // Any harness in a pane is steered the same way: typed text and Enter is its input.
    state.set_shown_for_test(vec![rex_row("codex:a", "codex")], HashMap::new());
    press(&mut state, KeyCode::Char('s'));
    press(&mut state, KeyCode::Enter);
    press(&mut state, KeyCode::Char('k'));
    press(&mut state, KeyCode::Enter);
    assert_eq!(state.ctl.ran[3][0], argv(&["rex", "send", "-b", "b1", "--", "k"]), "{:?}", state.status);
}

#[test]
fn an_acpx_session_is_stopped_and_steered_through_acpx() {
    let mut state = TracesModalState::open(None);
    let rec = xai_grok_traces::control::AcpxSession { name: Some("rev".into()), agent_command: "claude".into(), cwd: "/w".into(), closed: false };
    state.ctl.set_acpx_for_test(xai_grok_traces::control::AcpxIndex(HashMap::from([("n1".to_string(), rec)])));
    state.set_shown_for_test(vec![rex_row("claude:a", "claude")], HashMap::new());
    assert!(screen(&mut state, 100, 12).contains("acpx"), "acpx wins over the pane");
    press(&mut state, KeyCode::Char('x'));
    press(&mut state, KeyCode::Char('x'));
    assert_eq!(state.ctl.ran, [vec![argv(&["acpx", "--agent", "claude", "--cwd", "/w", "cancel", "-s", "rev"])]]);
    press(&mut state, KeyCode::Char('J'));
    assert!(state.status.as_deref().is_some_and(|s| s.contains("no terminal")), "{:?}", state.status);
}

#[test]
fn a_session_nothing_can_reach_is_badged_read_only_and_its_keys_say_why() {
    let mut state = TracesModalState::open(None);
    let mut cursor = live_row("cursor:a", "cursor");
    cursor.via = Some("cursor".into());
    state.set_shown_for_test(vec![cursor], HashMap::new());
    assert!(screen(&mut state, 100, 12).contains("read-only"));
    for key in ['J', 'x', 's'] {
        state.status = None;
        press(&mut state, KeyCode::Char(key));
        assert!(state.status.as_deref().is_some_and(|s| s.starts_with("read-only:") && s.contains("started from cursor")), "{key}: {:?}", state.status);
    }
    assert!(state.ctl.ran.is_empty() && !state.steering());
}

#[test]
fn question_mark_lists_the_boards_keys_and_any_key_closes_it() {
    let mut state = TracesModalState::open(None);
    state.set_shown_for_test(vec![live_row("claude:a", "claude")], HashMap::new());
    assert!(screen(&mut state, 80, 24).lines().last().unwrap().contains("?:keys"), "the bar leads with ?");
    press(&mut state, KeyCode::Char('?'));
    let shown = screen(&mut state, 80, 30);
    for want in ["Traces keys", "Bring a running session's terminal pane", "Stop a running session's turn", "Re-index the trace sources"] {
        assert!(shown.contains(want), "{want}\n{shown}");
    }
    press(&mut state, KeyCode::Char('j'));
    assert!(!state.help);
    assert!(!screen(&mut state, 80, 30).contains("Traces keys"));
}

#[test]
fn the_board_is_a_table_over_an_inspector_and_a_waiting_session_reads_wait() {
    let mut state = TracesModalState::open(None);
    let mut waiting = live_row("claude:w", "claude");
    waiting.title = "fix the build".into();
    waiting.status = Status::Completed;
    waiting.harness_pid = Some(7);
    let mut working = live_row("claude:r", "claude");
    working.title = "write the report".into();
    state.set_shown_for_test(vec![waiting, working], HashMap::new());
    state.board.as_mut().unwrap().set_live([("claude:w".into(), xai_grok_traces::live::LiveState::Prompt)], true);
    let wide = screen(&mut state, 130, 40);
    assert!(wide.contains("○ Wait") && wide.contains("fix the build"), "{wide}");
    assert!(wide.contains("Timeline") && wide.contains("Chat") && wide.contains("Files"), "the inspector's tabs: {wide}");
    assert!(wide.contains("1 waiting"), "{wide}");
    press(&mut state, KeyCode::Char('i'));
    let off = screen(&mut state, 130, 40);
    assert!(!off.contains("Timeline"), "i hides the inspector: {off}");
    press(&mut state, KeyCode::Char('a'));
    // No index in this test: the pane says it cannot read the row.
    assert!(screen(&mut state, 130, 40).contains("Could not read it"), "a shows it again on Files");
    let narrow = screen(&mut state, 60, 30);
    assert!(narrow.contains("Wait"), "{narrow}");
}

#[test]
fn v_opens_the_views_popup_and_esc_leaves_the_board_as_it_was() {
    let mut state = TracesModalState::open(None);
    state.set_shown_for_test(vec![live_row("claude:a", "claude")], HashMap::new());
    press(&mut state, KeyCode::Char('V'));
    let scr = screen(&mut state, 120, 40);
    assert!(scr.contains("Views & themes") && scr.contains("[x] ") && scr.contains("Theme"), "{scr}");
    assert!(keys::wants_esc(&state), "Esc belongs to the popup, not the router");
    press(&mut state, KeyCode::Char(' '));
    assert!(state.board.as_ref().unwrap().prefs.compact);
    press(&mut state, KeyCode::Esc);
    assert!(!keys::wants_esc(&state));
    assert!(!state.board.as_ref().unwrap().prefs.compact);
    assert!(!screen(&mut state, 120, 40).contains("Views & themes"));
}

fn ctrl_x() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL)
}

#[test]
fn ctrl_x_stops_a_turn_as_x_does() {
    let mut state = TracesModalState::open(None);
    state.set_shown_for_test(vec![rex_row("claude:a", "claude")], HashMap::new());
    handle_traces_key(&mut state, &ctrl_x());
    assert!(state.ctl.ran.is_empty(), "the first only arms: {:?}", state.status);
    handle_traces_key(&mut state, &ctrl_x());
    assert_eq!(state.ctl.ran, [vec![argv(&["rex", "send-key", "-b", "b1", "escape"])]]);
}

/// A session on sab-air in a Rex pane there, reached over ssh.
fn remote_rex_row(status: Status) -> SessionRow {
    SessionRow {
        id: "sab-air:claude:a".into(),
        host: Some("sab-air".into()),
        status,
        file_path: CLAUDE_PATH.into(),
        cwd: Some("/w".into()),
        ..rex_row("sab-air:claude:a", "claude")
    }
}

#[test]
fn x_and_s_on_a_remote_row_run_there_over_ssh() {
    let mut state = TracesModalState::open(None);
    state.hosts = vec!["sab@sab-air".into()];
    state.set_shown_for_test(vec![remote_rex_row(Status::Active)], HashMap::new());
    press(&mut state, KeyCode::Char('x'));
    press(&mut state, KeyCode::Char('x'));
    let ssh = |cmd: &str| argv(&["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=3", "sab@sab-air", cmd]);
    assert_eq!(state.ctl.ran, [vec![ssh("rex send-key -b b1 escape")]], "{:?}", state.status);
    press(&mut state, KeyCode::Char('s'));
    press(&mut state, KeyCode::Enter);
    for c in "go".chars() {
        press(&mut state, KeyCode::Char(c));
    }
    press(&mut state, KeyCode::Enter);
    assert_eq!(state.ctl.ran[1], [ssh("rex send -b b1 -- go"), ssh("rex send-key -b b1 enter")]);
}

#[test]
fn r_resumes_another_harness_in_a_new_rex_tab_after_asking() {
    let mut state = list_state("pi", PI_PATH, vec![]);
    state.sessions[0].cwd = Some("/w".into());
    state.rebuild_ledger();
    state.rex = Some("S1".into());
    let r = |state: &mut TracesModalState| handle_traces_key(state, &KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
    assert!(matches!(r(&mut state), InputOutcome::Changed));
    assert!(state.warning().is_some_and(|s| s.contains("in Pi, in a new Rex tab")), "{:?}", state.warning());
    assert!(state.ctl.ran.is_empty(), "the first r only asks");
    r(&mut state);
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let cmd = &state.ctl.ran[0][0];
    assert_eq!(cmd[..5], argv(&["rex", "window", "new", "-s", "S1"]));
    assert!(cmd[5].starts_with("resume "), "{cmd:?}");
    assert_eq!(cmd[6..], argv(&["--", &shell, "-lc", "cd /w && pi --session /h/.pi/sessions/synthetic-pi.jsonl"]));
}

#[test]
fn r_resumes_a_remote_session_on_its_machine_over_ssh() {
    let mut state = TracesModalState::open(None);
    state.hosts = vec!["sab@sab-air".into()];
    state.set_shown_for_test(vec![remote_rex_row(Status::Idle)], HashMap::new());
    let r = |state: &mut TracesModalState| handle_traces_key(state, &KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
    // Outside Rex the ssh line is copied.
    match r(&mut state) {
        InputOutcome::Action(Action::TracesCopy { text }) => assert!(text.starts_with("ssh -t sab@sab-air "), "{text}"),
        _ => panic!("no Rex: r copies the ssh line"),
    }
    state.rex = Some("S1".into());
    r(&mut state);
    assert!(state.warning().is_some_and(|s| s.contains("on sab-air over ssh")), "{:?}", state.warning());
    r(&mut state);
    let cmd = &state.ctl.ran[0][0];
    assert_eq!(cmd[cmd.len() - 4..], argv(&["ssh", "-t", "sab@sab-air", "exec \"$SHELL\" -l -c 'cd /w && claude --resume 3a680ac6-2551-4c67-88d3-a18d8b3bbe73'"]));
    // A remote session still running there is never resumed.
    state.set_shown_for_test(vec![remote_rex_row(Status::Active)], HashMap::new());
    state.ctl.ran.clear();
    r(&mut state);
    r(&mut state);
    assert!(state.ctl.ran.is_empty() && state.status.as_deref().is_some_and(|s| s.contains("second writer")), "{:?}", state.status);
}

#[test]
fn y_on_the_board_copies_the_session_not_a_command() {
    let mut state = TracesModalState::open(None);
    let row = SessionRow {
        model: Some("claude-opus-5-5".into()),
        cwd: Some("/w/proj".into()),
        file_path: CLAUDE_PATH.into(),
        status: Status::Idle,
        ..live_row("claude:a", "claude")
    };
    state.set_shown_for_test(vec![row], HashMap::new());
    match handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE)) {
        InputOutcome::Action(Action::TracesCopy { text }) => {
            let keys: Vec<&str> = text.lines().map(|l| l.split(':').next().unwrap_or_default()).collect();
            assert_eq!(keys, ["Title", "Harness", "Model", "Project", "Id", "State", "Path"], "{text}");
            assert!(text.contains("Model: claude-opus-5-5") && text.contains("Id: 3a680ac6-2551-4c67-88d3-a18d8b3bbe73") && text.contains("State: Done"), "{text}");
            assert!(text.ends_with(CLAUDE_PATH), "{text}");
        }
        _ => panic!("y copies the session"),
    }
}

/// Each key that acts on a running session raises a warning naming the act and the session; nothing runs until
/// Enter or the same key confirms it, and then exactly one thing runs. Esc or any other key dismisses it.
#[test]
fn stop_and_steer_warn_first_and_run_only_on_confirm() {
    let mut state = TracesModalState::open(None);
    state.set_shown_for_test(vec![rex_row("claude:a", "claude"), live_row("claude:b", "claude")], HashMap::new());
    let stop = argv(&["rex", "send-key", "-b", "b1", "escape"]);
    let key = |state: &mut TracesModalState, k: KeyEvent| handle_traces_key(state, &k);
    let plain = |c: char| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);

    // x, Ctrl+x and s each warn and do nothing more.
    for k in [plain('x'), ctrl_x(), plain('s')] {
        key(&mut state, k);
        let w = state.warning().map(str::to_string).unwrap_or_default();
        assert!(w.contains("\"claude:a\"") && w.contains("Esc: cancel"), "{k:?}: {w}");
        assert!(state.ctl.ran.is_empty() && !state.steering(), "{k:?} ran something before a confirm");
        assert!(wants_esc(&state), "the app leaves Esc to the warning instead of closing traces");
        // The warning is drawn as the bar above the footer.
        let scr = screen(&mut state, 120, 14);
        assert!(scr.contains("⚠") && scr.contains("Esc: cancel"), "{scr}");
        key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(state.warning().is_none() && state.ctl.ran.is_empty() && !state.steering(), "Esc dismisses {k:?}");
    }
    assert_eq!(state.mode, Mode::List, "Esc on a warning does not close the list");

    // Any other key dismisses and does only that: j does not move the selection.
    let marked = |state: &mut TracesModalState| screen(state, 120, 14).lines().find(|l| l.contains('▶')).unwrap_or_default().to_string();
    let before = marked(&mut state);
    key(&mut state, plain('x'));
    key(&mut state, plain('j'));
    assert!(state.warning().is_none() && state.ctl.ran.is_empty());
    assert_eq!(marked(&mut state), before, "the dismissing key does nothing else");
    key(&mut state, plain('j'));
    assert_ne!(marked(&mut state), before, "j moves once no warning is up");
    key(&mut state, plain('k'));

    // A held key's repeat neither confirms nor dismisses.
    key(&mut state, plain('x'));
    let mut held = plain('x');
    held.kind = KeyEventKind::Repeat;
    key(&mut state, held);
    assert!(state.warning().is_some() && state.ctl.ran.is_empty());

    // Enter confirms; then the same key; then Ctrl+x on Ctrl+x. Each confirm runs exactly one stop.
    key(&mut state, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(state.ctl.ran, [vec![stop.clone()]]);
    key(&mut state, plain('x'));
    key(&mut state, plain('x'));
    key(&mut state, ctrl_x());
    key(&mut state, ctrl_x());
    assert_eq!(state.ctl.ran, [vec![stop.clone()], vec![stop.clone()], vec![stop]]);
    assert!(state.warning().is_none());

    // s confirmed opens the steer line; nothing is sent until the line's own Enter.
    key(&mut state, plain('s'));
    key(&mut state, plain('s'));
    assert!(state.steering() && state.ctl.ran.len() == 3);
}

#[test]
fn r_warns_first_and_esc_or_another_key_does_nothing() {
    let mut state = list_state("pi", PI_PATH, vec![]);
    state.rebuild_ledger();
    state.rex = Some("S1".into());
    let key = |state: &mut TracesModalState, code: KeyCode| handle_traces_key(state, &KeyEvent::new(code, KeyModifiers::NONE));
    for dismiss in [KeyCode::Esc, KeyCode::Char('j'), KeyCode::Char('x')] {
        key(&mut state, KeyCode::Char('r'));
        assert!(state.warning().is_some_and(|w| w.contains("Resume") && w.contains("Enter/r: resume")), "{:?}", state.warning());
        key(&mut state, dismiss);
        assert!(state.warning().is_none() && state.ctl.ran.is_empty(), "{dismiss:?} dismisses and runs nothing");
    }
    key(&mut state, KeyCode::Char('r'));
    key(&mut state, KeyCode::Enter);
    assert_eq!(state.ctl.ran.len(), 1, "Enter confirms one resume");
}

#[test]
fn the_deck_warns_before_a_stop_too() {
    let mut state = TracesModalState::open(None);
    let row = rex_row("claude:a", "claude");
    state.set_shown_for_test(vec![row.clone()], HashMap::new());
    state.follow_view = Some(Follow::bare(row));
    state.mode = Mode::Follow;
    handle_traces_key(&mut state, &ctrl_x());
    let scr = screen(&mut state, 120, 20);
    assert!(scr.contains("⚠") && scr.contains("Stop the running turn of \"claude:a\"?"), "{scr}");
    assert!(state.ctl.ran.is_empty());
    handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!((state.mode, state.ctl.ran.len()), (Mode::Follow, 0), "Esc dismisses the warning, not the deck");
    handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(state.ctl.ran, [vec![argv(&["rex", "send-key", "-b", "b1", "escape"])]]);
}

#[test]
fn a_narrow_warning_shortens_the_name_and_keeps_its_keys() {
    let mut state = TracesModalState::open(None);
    let mut row = rex_row("claude:a", "claude");
    row.label = Some("A very long session title that will never fit on a narrow terminal next to its keys".into());
    state.set_shown_for_test(vec![row], HashMap::new());
    handle_traces_key(&mut state, &KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
    let scr = screen(&mut state, 100, 14);
    let bar = scr.lines().find(|l| l.contains('⚠')).unwrap_or_default();
    assert!(bar.contains("running turn of \"A very") && bar.contains("…\"?") && bar.contains("Enter/s: write it  ·  Esc: cancel"), "{scr}");
}
