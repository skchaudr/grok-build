//! The read-only past-session view: a made-up Claude transcript goes through the session-event handler, then is drawn at full and half width with vim mode on.

use super::{
    AgentPane, AgentView, AppRenderParams, BannerSlotParams, ComposerRoute, InputMode, OverlayHeader,
    test_fixtures,
};
use crate::acp::model_state::ModelState;
use crate::actions::ActionRegistry;
use crate::app::actions::Action;
use crate::app::agent::AgentId;
use crate::app::app_view::{ActiveView, AppView, InputOutcome};
use crate::app::dispatch::{SwitchCause, standalone_traces, switch_to_agent};
use crate::scrollback::block::RenderBlock;
use crate::scrollback::blocks::ToolCallBlock;
use crate::scrollback::render::ScratchBuffer;
use crate::views::modal::ActiveModal;
use crate::views::traces_modal::TracesModalState;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use serde_json::{Value, json};

fn at(sec: u64) -> String {
    format!("2026-01-01T00:{:02}:{:02}.000Z", sec / 60, sec % 60)
}

fn line(kind: &str, sec: u64, content: Value) -> Value {
    json!({ "type": kind, "timestamp": at(sec), "promptId": "p-1", "message": { "id": format!("m{sec}"), "role": kind, "content": content } })
}

fn tool_use(sec: u64, id: &str, name: &str, input: Value) -> Value {
    line(
        "assistant",
        sec,
        json!([{ "type": "tool_use", "id": id, "name": name, "input": input }]),
    )
}

fn result(sec: u64, id: &str, text: &str, tur: Value) -> Value {
    let mut l = line(
        "user",
        sec,
        json!([{ "type": "tool_result", "tool_use_id": id, "content": text }]),
    );
    l["toolUseResult"] = tur;
    l
}

/// A short session: a prompt, thinking, a command that took 2s, two reads, a search, an edit, a plan, a finished subagent and an answer.
fn transcript() -> Vec<Value> {
    let mut thinking = line(
        "assistant",
        1,
        json!([{ "type": "thinking", "thinking": "", "signature": "sig" }]),
    );
    thinking["thinkingDurationMs"] = json!(3000);
    vec![
        line(
            "user",
            0,
            json!("Find where the parser reads config and fix the typo."),
        ),
        thinking,
        line(
            "assistant",
            2,
            json!([{ "type": "text", "text": "I'll look at the build first." }]),
        ),
        tool_use(
            3,
            "t1",
            "Bash",
            json!({ "command": "cargo build", "description": "Build the crate" }),
        ),
        result(5, "t1", "Compiling demo\nFinished", Value::Null),
        tool_use(
            6,
            "t2",
            "Read",
            json!({ "file_path": "/work/demo/src/config.rs" }),
        ),
        result(
            7,
            "t2",
            "1→fn load() {}",
            json!({ "file": { "content": "fn load() {}", "numLines": 1, "startLine": 1, "totalLines": 1 } }),
        ),
        tool_use(
            8,
            "t3",
            "Read",
            json!({ "file_path": "/work/demo/src/main.rs" }),
        ),
        result(
            9,
            "t3",
            "1→fn main() {}",
            json!({ "file": { "content": "fn main() {}", "numLines": 1, "startLine": 1, "totalLines": 1 } }),
        ),
        tool_use(10, "t4", "Grep", json!({ "pattern": "recieve" })),
        result(
            11,
            "t4",
            "Found 1 file",
            json!({ "filenames": ["/work/demo/src/config.rs"], "numFiles": 1 }),
        ),
        tool_use(
            12,
            "t5",
            "Edit",
            json!({ "file_path": "/work/demo/src/config.rs", "old_string": "recieve", "new_string": "receive" }),
        ),
        result(13, "t5", "updated", Value::Null),
        tool_use(
            14,
            "t6",
            "TodoWrite",
            json!({ "todos": [{ "content": "Fix typo", "status": "completed" }, { "content": "Add a test", "status": "pending" }] }),
        ),
        tool_use(
            15,
            "t7",
            "Agent",
            json!({ "description": "Review the diff", "subagent_type": "explore", "prompt": "review" }),
        ),
        result(
            20,
            "t7",
            "Looks right.",
            json!({ "status": "completed", "agentId": "r1", "totalDurationMs": 5000 }),
        ),
        line(
            "assistant",
            21,
            json!([{ "type": "text", "text": "Fixed the typo in config.rs." }]),
        ),
    ]
}

fn app() -> AppView {
    app_with(true)
}

fn app_with(vim: bool) -> AppView {
    // Thinking blocks follow the machine's `[ui]` setting; the view is checked with them on.
    crate::appearance::cache::set_show_thinking_blocks(true);
    // The process-wide collapse-edits flag is shared with other tests; pin it on so Edit rows render collapsed every run.
    crate::appearance::cache::set_collapsed_edit_blocks(true);
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let mut app = AppView::new(
        tx,
        ModelState::default(),
        Vec::new(),
        crate::render::draw::EscapeWriter::disconnected(),
    );
    let id = AgentId(0);
    let mut agent = test_fixtures::make_agent();
    agent.vim_mode = vim;
    if vim {
        agent.set_input_mode(InputMode::Vim);
    } else {
        agent.set_active_pane(AgentPane::Prompt, true);
        agent.set_input_mode(InputMode::Simple);
    }
    agent.active_modal = Some(ActiveModal::Traces {
        state: Box::new(TracesModalState::open(None)),
    });
    app.agents.insert(id, agent);
    switch_to_agent(&mut app, id, SwitchCause::New);
    app
}

fn row(tmp: &tempfile::TempDir) -> xai_grok_traces::SessionRow {
    let path = tmp.path().join("s1.jsonl");
    let body: Vec<String> = transcript().iter().map(Value::to_string).collect();
    std::fs::write(&path, body.join("\n")).unwrap();
    xai_grok_traces::SessionRow {
        id: "claude:s1".into(),
        source: "claude".into(),
        file_path: path,
        cwd: Some("/work/demo".into()),
        ..Default::default()
    }
}

fn opened(tmp: &tempfile::TempDir) -> AppView {
    let mut app = app();
    standalone_traces::open_claude_in(&mut app, row(tmp), true);
    app
}

fn agent(app: &AppView) -> &AgentView {
    let ActiveView::Agent(id) = app.active_view else {
        panic!("agent view")
    };
    &app.agents[&id]
}

fn blocks(agent: &AgentView) -> Vec<&RenderBlock> {
    (0..agent.scrollback.len())
        .filter_map(|i| agent.scrollback.get(i))
        .map(|e| &e.block)
        .collect()
}

fn draw(agent: &mut AgentView, width: u16) -> String {
    agent.last_terminal_size = (width, 40);
    let area = Rect::new(0, 0, width, 40);
    let mut buf = Buffer::empty(area);
    let mut scratch = ScratchBuffer::new();
    agent.draw(
        area,
        &mut buf,
        &ActionRegistry::defaults(),
        &mut scratch,
        None,
        false,
        BannerSlotParams::none(),
        &crate::app::bundle::BundleState::default(),
        false,
        &mut Vec::new(),
        AppRenderParams {
            overlay_header: OverlayHeader::default(),
            ..AppRenderParams::default()
        },
    );
    // Entry times are local-time clock strings; the snapshot must not depend on the machine's zone.
    // Short stamps are `HH:MM`, prefixed `MM-DD ` for earlier days (the AM/PM form is gone).
    let clock = regex::Regex::new(r"(\d{2}-\d{2} )?\d{1,2}:\d{2}( [AP]M)?").unwrap();
    (0..area.height)
        .map(|y| {
            let row: String = (0..area.width)
                .filter_map(|x| buf.cell((x, y)).map(|c| c.symbol().to_string()))
                .collect();
            clock.replace_all(row.trim_end(), "<time>").into_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_transcript_lands_in_grok_blocks_with_no_composer() {
    let tmp = tempfile::tempdir().unwrap();
    let app = opened(&tmp);
    let a = agent(&app);
    assert!(a.active_modal.is_none(), "the list steps aside");
    assert!(a.trace_return.is_some());
    assert_eq!(a.composer_route(), ComposerRoute::Hidden);
    assert_eq!(a.session.cwd.to_str(), Some("/work/demo"));

    let b = blocks(a);
    assert!(b.iter().any(|x| matches!(x, RenderBlock::UserPrompt(_))));
    assert!(b.iter().any(|x| matches!(x, RenderBlock::Thinking(_))));
    assert!(b.iter().any(|x| matches!(x, RenderBlock::AgentMessage(_))));
    assert!(
        b.iter().any(|x| matches!(x, RenderBlock::Subagent(_))),
        "the subagent row appears"
    );

    let build = b
        .iter()
        .find_map(|x| match x {
            RenderBlock::ToolCall(ToolCallBlock::Execute(e)) => Some(e),
            _ => None,
        })
        .expect("the command's own block");
    assert_eq!(build.command, "cargo build");
    assert_eq!(
        build.elapsed_ms(),
        Some(2000),
        "the call carries its real duration, not a live clock"
    );
    assert!(
        build
            .output
            .as_deref()
            .is_some_and(|o| o.contains("Finished"))
    );
    assert!(
        b.iter()
            .any(|x| matches!(x, RenderBlock::ToolCall(ToolCallBlock::Edit(_))))
    );
    assert!(
        b.iter()
            .any(|x| matches!(x, RenderBlock::ToolCall(ToolCallBlock::Search(_))))
    );
    assert_eq!(
        b.iter()
            .filter(|x| matches!(x, RenderBlock::ToolCall(ToolCallBlock::Read(_))))
            .count(),
        2
    );
    assert_eq!(a.todo.todos().len(), 2, "TodoWrite fills the plan pane");
    assert_eq!(a.subagent_sessions.len(), 1);
}

/// A made-up grok session `g1`, as the index lists it.
fn grok_row(tmp: &tempfile::TempDir) -> xai_grok_traces::SessionRow {
    let cwd = "/work/demo";
    let dir = tmp.path().join("sessions").join(xai_grok_config::encode_cwd_dirname(cwd)).join("g1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("chat_history.jsonl"), "").unwrap();
    let acp = |u: Value| json!({ "timestamp": 1, "method": "session/update", "params": { "sessionId": "g1", "update": u } });
    let lines = [
        acp(json!({ "sessionUpdate": "user_message_chunk", "content": { "type": "text", "text": "Review the diff." } })),
        json!({ "timestamp": 2, "method": "_x.ai/session/update", "params": { "sessionId": "g1", "update": {
            "sessionUpdate": "subagent_spawned", "subagent_id": "sa1", "parent_session_id": "g1",
            "child_session_id": "c1", "subagent_type": "explore", "description": "Review the diff" } } }),
        acp(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "Looks right." } })),
    ];
    let body: Vec<String> = lines.iter().map(Value::to_string).collect();
    std::fs::write(dir.join("updates.jsonl"), body.join("\n")).unwrap();
    xai_grok_traces::SessionRow {
        id: "grok:g1".into(),
        source: "grok".into(),
        file_path: dir.join("chat_history.jsonl"),
        cwd: Some(cwd.into()),
        ..Default::default()
    }
}

/// Its own `updates.jsonl` replays as is, and the xAI subagent spawn becomes the subagent row.
#[test]
fn a_past_grok_session_replays_its_updates_with_the_subagent_row() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app();
    standalone_traces::open_grok_in(&mut app, grok_row(&tmp), true);
    let a = agent(&app);
    assert!(a.active_modal.is_none(), "the list steps aside");
    assert_eq!(a.composer_route(), ComposerRoute::Hidden);
    let b = blocks(a);
    assert!(b.iter().any(|x| matches!(x, RenderBlock::UserPrompt(_))));
    assert!(b.iter().any(|x| matches!(x, RenderBlock::AgentMessage(_))));
    assert!(b.iter().any(|x| matches!(x, RenderBlock::Subagent(_))), "the subagent row survives");
    assert_eq!(a.subagent_sessions.len(), 1);
}

/// A tab with the same grok session open keeps its scrollback: the replay is bound to the index id.
#[test]
fn a_past_grok_session_open_in_a_tab_replays_only_into_its_own_view() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app();
    let origin = AgentId(0);
    app.next_agent_id = 1;
    app.agents.get_mut(&origin).unwrap().bind_session_id(agent_client_protocol::SessionId::new("g1"));
    standalone_traces::open_grok_in(&mut app, grok_row(&tmp), false);
    assert_ne!(app.active_view, ActiveView::Agent(origin));
    assert!(blocks(agent(&app)).iter().any(|x| matches!(x, RenderBlock::AgentMessage(_))));
    assert_eq!(app.agents[&origin].scrollback.len(), 0, "the live tab gets none of the replay");
}

#[test]
fn esc_goes_back_to_the_sessions_list_and_the_view_empties() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    let esc = Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    let InputOutcome::Action(Action::TracesLeaveView) = app.handle_input(&esc) else {
        panic!("Esc in the read-only view leaves it")
    };
    standalone_traces::leave_view(&mut app);
    let a = agent(&app);
    assert!(
        matches!(a.active_modal, Some(ActiveModal::Traces { .. })),
        "the sessions list is back"
    );
    assert!(a.trace_return.is_none());
    assert_eq!(a.scrollback.len(), 0);
    assert!(a.subagent_sessions.is_empty());
    assert_eq!(a.composer_route(), ComposerRoute::RootSession);
}

#[test]
fn v_in_a_trace_view_asks_for_its_deck_and_leaves_the_view() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    agent_mut(&mut app).side_panel.open = true;
    agent_mut(&mut app).side_panel.focused = false;
    let v = Event::Key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE));
    let InputOutcome::Action(Action::TracesOpenDeck(row)) = app.handle_input(&v) else {
        panic!("v in a trace view opens the session's deck")
    };
    assert_eq!(row.id, "claude:s1");
    standalone_traces::open_deck(&mut app, *row);
    let a = agent(&app);
    assert!(a.trace_return.is_none(), "the read-only view is left");
    assert!(!a.side_panel.open && !a.side_panel.focused, "the F3 side panel closes when switching to the deck");
    assert!(matches!(a.active_modal, Some(ActiveModal::Traces { .. })), "back on the traces modal, where the deck opens");
}

#[test]
fn inside_a_grok_session_the_view_opens_beside_it_and_esc_leaves_the_session_as_it_was() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app();
    let origin = AgentId(0);
    // The fixture inserts its agent by hand; real creation paths advance the counter.
    app.next_agent_id = 1;
    {
        let a = app.agents.get_mut(&origin).unwrap();
        a.bind_session_id(agent_client_protocol::SessionId::new("grok-live"));
        a.scrollback
            .push_block(RenderBlock::system("the user's own entry".to_string()));
    }
    standalone_traces::open_claude_in(&mut app, row(&tmp), false);
    assert_ne!(app.active_view, ActiveView::Agent(origin), "a view of its own");
    assert!(agent(&app).trace_return.is_some());
    assert!(blocks(agent(&app)).iter().any(|x| matches!(x, RenderBlock::ToolCall(_))));
    let o = &app.agents[&origin];
    assert_eq!(o.session.session_id.as_ref().map(|s| &*s.0), Some("grok-live"));
    assert_eq!(o.scrollback.len(), 1);

    standalone_traces::leave_view(&mut app);
    assert_eq!(app.active_view, ActiveView::Agent(origin));
    assert_eq!(app.agents.len(), 1, "the read-only view is closed");
    let o = &app.agents[&origin];
    assert!(matches!(o.active_modal, Some(ActiveModal::Traces { .. })), "the sessions list is back");
    assert_eq!(o.session.session_id.as_ref().map(|s| &*s.0), Some("grok-live"));
    assert_eq!(o.scrollback.len(), 1);
    assert!(matches!(o.scrollback.get(0).map(|e| &e.block), Some(RenderBlock::System(_))));
    assert_eq!(o.composer_route(), ComposerRoute::RootSession);
}

#[test]
fn esc_with_the_origin_closed_hands_the_list_to_another_session_or_the_welcome_screen() {
    let tmp = tempfile::tempdir().unwrap();
    for other in [false, true] {
        let mut app = app();
        let origin = AgentId(0);
        app.next_agent_id = 1;
        standalone_traces::open_claude_in(&mut app, row(&tmp), false);
        let ActiveView::Agent(view) = app.active_view else { panic!() };
        app.agents.shift_remove(&origin);
        let spare = AgentId(9);
        if other {
            app.agents.insert(spare, test_fixtures::make_agent());
        }
        standalone_traces::leave_view(&mut app);
        assert!(!app.agents.contains_key(&view), "the read-only view is closed");
        if other {
            assert_eq!(app.active_view, ActiveView::Agent(spare));
            assert!(matches!(app.agents[&spare].active_modal, Some(ActiveModal::Traces { .. })));
        } else {
            assert_eq!(app.active_view, ActiveView::Welcome);
        }
    }
}

#[test]
fn esc_goes_back_with_vim_mode_off() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app_with(false);
    standalone_traces::open_claude_in(&mut app, row(&tmp), true);
    assert_eq!(agent(&app).active_pane, AgentPane::Scrollback);
    let esc = Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(matches!(
        app.handle_input(&esc),
        InputOutcome::Action(Action::TracesLeaveView)
    ));
}

#[test]
fn cancel_and_rewind_do_nothing_in_a_subagent_opened_from_the_view() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    let ActiveView::Agent(id) = app.active_view else {
        panic!()
    };
    let parent = app.agents.get_mut(&id).unwrap();
    parent.insert_test_child("child".into(), Box::new(test_fixtures::make_agent()));
    parent.active_subagent = Some("child".into());
    for action in [Action::Rewind, Action::RewindShowPicker, Action::CancelTurn] {
        assert!(crate::app::dispatch::dispatch(action, &mut app).is_empty());
        assert!(agent(&app).subagent_views["child"].rewind_state.is_none());
    }
}

#[test]
fn cancel_and_rewind_do_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    for action in [Action::Rewind, Action::RewindShowPicker, Action::CancelTurn] {
        assert!(crate::app::dispatch::dispatch(action, &mut app).is_empty());
        assert!(agent(&app).rewind_state.is_none());
    }
}

#[test]
fn opening_twice_does_not_stack_sessions() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    let first = agent(&app).scrollback.len();
    standalone_traces::leave_view(&mut app);
    standalone_traces::open_claude_in(&mut app, row(&tmp), true);
    assert_eq!(agent(&app).scrollback.len(), first);
}

#[test]
fn an_unreadable_transcript_stays_on_the_list_with_a_status() {
    let mut app = app();
    let missing = xai_grok_traces::SessionRow {
        id: "claude:x".into(),
        source: "claude".into(),
        file_path: "/nope/x.jsonl".into(),
        ..Default::default()
    };
    standalone_traces::open_claude_in(&mut app, missing, true);
    let a = agent(&app);
    assert!(a.trace_return.is_none());
    let Some(ActiveModal::Traces { state }) = &a.active_modal else {
        panic!("list stays")
    };
    assert!(
        state
            .status
            .as_deref()
            .is_some_and(|s| s.contains("can't read"))
    );
}

#[test]
fn snapshot_full_width_vim() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    let ActiveView::Agent(id) = app.active_view else {
        panic!()
    };
    insta::assert_snapshot!(
        "trace_view_full_width",
        draw(app.agents.get_mut(&id).unwrap(), 100)
    );
}

#[test]
fn snapshot_half_width_vim() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    let ActiveView::Agent(id) = app.active_view else {
        panic!()
    };
    insta::assert_snapshot!(
        "trace_view_half_width",
        draw(app.agents.get_mut(&id).unwrap(), 50)
    );
}

#[test]
fn a_pi_row_opens_read_only_through_the_pi_converter() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("pi.jsonl");
    let entries = [
        json!({"type":"message","id":"a","parentId":null,"timestamp":at(0),"message":{"role":"user","content":[{"type":"text","text":"look around"}]}}),
        json!({"type":"message","id":"b","parentId":"a","timestamp":at(2),"message":{"role":"assistant","content":[{"type":"toolCall","id":"c1","name":"bash","arguments":{"command":"ls"}}]}}),
        json!({"type":"message","id":"c","parentId":"b","timestamp":at(3),"message":{"role":"toolResult","toolCallId":"c1","content":[{"type":"text","text":"a.txt"}]}}),
    ];
    let body: Vec<String> = entries.iter().map(Value::to_string).collect();
    std::fs::write(&path, body.join("\n")).unwrap();
    let row = xai_grok_traces::SessionRow { id: "pi:s1".into(), source: "pi".into(), file_path: path, ..Default::default() };
    let mut app = app();
    standalone_traces::open_claude_in(&mut app, row, true);
    let a = agent(&app);
    assert!(a.trace_return.is_some());
    assert!(blocks(a).iter().any(|x| matches!(x, RenderBlock::ToolCall(_))), "the bash call is drawn");
}

/// The list behind the view holds the viewed session and `others`, all running.
fn with_live(app: &mut AppView, tmp: &tempfile::TempDir, others: &[(&str, &str)]) {
    let ActiveView::Agent(id) = app.active_view else { panic!("agent view") };
    let a = app.agents.get_mut(&id).unwrap();
    let Some(ActiveModal::Traces { state }) = a.trace_return.as_mut() else { panic!("list parked") };
    let mut me = row(tmp);
    me.status = xai_grok_traces::Status::Active;
    let mut roots = vec![me];
    for (id, source) in others {
        roots.push(xai_grok_traces::SessionRow {
            id: (*id).into(),
            source: (*source).into(),
            title: format!("{id} title"),
            status: xai_grok_traces::Status::Active,
            ..Default::default()
        });
    }
    state.set_shown_for_test(roots, std::collections::HashMap::new());
}

#[test]
fn the_view_shows_the_other_live_agents_and_leads_its_hints_with_back_and_next() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    let quiet = draw(agent_mut(&mut app), 100);
    assert!(!quiet.contains("Also live") && !quiet.contains("next live"), "nothing else running\n{quiet}");
    with_live(&mut app, &tmp, &[("claude:s2", "claude")]);
    let screen = draw(agent_mut(&mut app), 100);
    assert!(screen.contains("Also live") && screen.contains("claude:s2 title"), "{screen}");
    assert!(screen.contains("back") && screen.contains("next live"), "{screen}");
    assert!(!screen.contains("s1 title"), "the viewed session is not in its own strip\n{screen}");
}

#[test]
fn tab_moves_to_the_next_running_session_and_does_nothing_when_there_is_none() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    let tab = Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert!(!matches!(app.handle_input(&tab), InputOutcome::Action(Action::TracesNextLive { .. })), "no other session");
    // Cursor: grok's view cannot read it, so the list opens it itself and the view hands the list back.
    with_live(&mut app, &tmp, &[("cursor:s2", "cursor")]);
    let InputOutcome::Action(Action::TracesNextLive { back: false }) = app.handle_input(&tab) else {
        panic!("Tab with another session running")
    };
    standalone_traces::next_live(&mut app, false);
    let a = agent(&app);
    assert!(a.trace_return.is_none() && matches!(a.active_modal, Some(ActiveModal::Traces { .. })), "the list took the session");
}

fn agent_mut(app: &mut AppView) -> &mut AgentView {
    let ActiveView::Agent(id) = app.active_view else { panic!("agent view") };
    app.agents.get_mut(&id).unwrap()
}

fn parked(app: &mut AppView) -> &mut crate::views::traces_modal::TracesModalState {
    match agent_mut(app).trace_return.as_mut() {
        Some(ActiveModal::Traces { state }) => state,
        _ => panic!("list parked"),
    }
}

#[test]
fn on_a_running_session_the_view_jumps_stops_and_steers_and_question_mark_lists_its_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    let press = |app: &mut AppView, code: KeyCode| app.handle_input(&Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
    let j = KeyEvent::new(KeyCode::Char('J'), KeyModifiers::NONE);
    assert!(agent_mut(&mut app).trace_control_key(&j).is_none(), "on an ended session J stays the scrollback's next turn");

    let mut me = row(&tmp);
    me.status = xai_grok_traces::Status::Active;
    me.pane = Some(xai_grok_traces::control::Pane::Rex { server: None, session: None, block: "b9".into() }.encode());
    me.harness_pid = Some(i64::from(std::process::id()));
    parked(&mut app).set_shown_for_test(vec![me], std::collections::HashMap::new());
    press(&mut app, KeyCode::Char('J'));
    assert_eq!(parked(&mut app).ran_for_test(), [vec![vec!["rex".to_string(), "block".into(), "focus".into(), "b9".into()]]]);
    press(&mut app, KeyCode::Char('x'));
    let shown = draw(agent_mut(&mut app), 100);
    assert!(shown.contains("x again stops"), "the status shows above the strip\n{shown}");
    press(&mut app, KeyCode::Char('x'));
    assert_eq!(parked(&mut app).ran_for_test().len(), 2);
    // Ctrl+x stops as x does: twice.
    let ctrl_x = Event::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL));
    app.handle_input(&ctrl_x);
    app.handle_input(&ctrl_x);
    assert_eq!(parked(&mut app).ran_for_test().len(), 3, "Ctrl+x twice stops");
    assert_eq!(parked(&mut app).ran_for_test()[2][0], ["rex", "send-key", "-b", "b9", "escape"].map(String::from));

    press(&mut app, KeyCode::Char('s'));
    for c in "hi".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    let shown = draw(agent_mut(&mut app), 100);
    assert!(shown.contains("steer") && shown.contains(": hi"), "{shown}");
    press(&mut app, KeyCode::Enter);
    assert_eq!(parked(&mut app).ran_for_test()[3][0], ["rex", "send", "-b", "b9", "--", "hi"].map(String::from));
    press(&mut app, KeyCode::Char('s'));
    assert!(!matches!(press(&mut app, KeyCode::Esc), InputOutcome::Action(Action::TracesLeaveView)), "Esc drops the steer line first");
    assert!(!parked(&mut app).steering() && agent(&app).trace_return.is_some());

    press(&mut app, KeyCode::Char('?'));
    let shown = draw(agent_mut(&mut app), 100);
    assert!(shown.contains("Trace view keys") && shown.contains("Stop its running turn"), "{shown}");
    press(&mut app, KeyCode::Char('k'));
    assert!(!draw(agent_mut(&mut app), 100).contains("Trace view keys"), "any key closes it");
}

#[test]
fn the_panel_beside_the_view_shows_the_viewed_session_not_the_pagers_own() {
    use crate::views::side_panel::Page;
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    let mut me = row(&tmp);
    me.status = xai_grok_traces::Status::Active;
    me.model = Some("claude-opus-5-5".into());
    me.user_count = 3;
    me.input_tokens = Some(1200);
    let kid = xai_grok_traces::SessionRow {
        id: "claude:k1".into(),
        source: "claude".into(),
        title: "kid".into(),
        label: Some("review the diff".into()),
        agent_type: Some("reviewer".into()),
        parent_id: Some("claude:s1".into()),
        status: xai_grok_traces::Status::Active,
        ..Default::default()
    };
    parked(&mut app).set_shown_for_test(vec![me], std::collections::HashMap::from([("claude:s1".to_string(), vec![kid])]));
    let a = agent_mut(&mut app);
    let info = a.side_panel_info();
    assert!(info.trace);
    assert_eq!((info.session_id.as_deref(), info.status.as_str(), info.model.as_deref()), (Some("claude:s1"), "running", Some("opus-5-5")));
    assert_eq!((info.turns, info.tokens_in), (Some(3), Some(1200)));
    assert_eq!(info.subagents.len(), 1, "the session's own subagents");
    assert_eq!(info.subagents[0].description, "review the diff");

    a.side_panel.open = true;
    a.side_panel.focused = true;
    a.poll_side_panel();
    let mut page = |p: Page| {
        a.side_panel.page = p;
        let area = Rect::new(0, 0, 60, 20);
        let mut buf = Buffer::empty(area);
        let info = a.side_panel_info();
        a.side_panel.render(&mut buf, area, &info, &crate::theme::Theme::current(), 0);
        (0..20).map(|y| (0..60).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect::<Vec<_>>().join("\n")
    };
    let traces = page(Page::Traces);
    assert!(!traces.contains("waiting for this session"), "the Traces page follows the viewed row\n{traces}");
    assert!(traces.contains("Esc trace") && !traces.contains("Esc chat"), "{traces}");
    assert!(page(Page::Flows).contains("no flows for this session"));
}

#[test]
fn an_ask_carries_the_question_first_then_the_session_and_its_id() {
    let row = xai_grok_traces::SessionRow {
        id: "claude:s1".into(),
        source: "claude".into(),
        title: "fix the build".into(),
        file_path: "/r/s1.jsonl".into(),
        ..Default::default()
    };
    let msg = standalone_traces::ask_message("why did it retry?", &row);
    assert_eq!(msg, "why did it retry?\n\nsession: Claude · fix the build\nsession id: claude:s1");
    assert!(!msg.contains("transcript:"));
    let remote = xai_grok_traces::SessionRow { host: Some("sab-air".into()), ..row };
    let m = standalone_traces::ask_message("q", &remote);
    assert!(m.contains("session id: claude:s1") && m.contains("ssh sab-air grok-traces events "), "{m}");
}

#[test]
fn asking_with_a_chosen_ask_model_creates_the_session_on_it() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    app.current_ui.traces_ask_model = "grok-x".into();
    let effects = standalone_traces::ask(&mut app, "why?".into());
    assert!(
        effects.iter().any(|e| matches!(e, crate::app::actions::Effect::CreateSession { model_id: Some(m), .. } if m.to_string() == "grok-x")),
        "{effects:?}"
    );
}

#[test]
fn the_ask_page_types_sends_and_flips_to_steer_and_esc_stays_in_the_trace() {
    use crate::views::side_panel::{Event as PanelEvent, Page};
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    let press = |app: &mut AppView, code: KeyCode, m: KeyModifiers| app.handle_input(&Event::Key(KeyEvent::new(code, m)));
    let a = agent_mut(&mut app);
    a.side_panel.open = true;
    a.side_panel.focused = true;
    a.side_panel.page = Page::Ask;
    press(&mut app, KeyCode::Right, KeyModifiers::NONE);
    assert_eq!(agent(&app).side_panel.page, Page::Agents, "an empty line lets the arrows turn the page");
    agent_mut(&mut app).side_panel.page = Page::Ask;
    for c in "why?".chars() {
        press(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
    }
    press(&mut app, KeyCode::Left, KeyModifiers::NONE);
    assert_eq!(agent(&app).side_panel.page, Page::Ask, "with text the arrows stay");
    let out = press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(matches!(out, InputOutcome::Action(Action::TracesAsk { ref text }) if text == "why?"), "{out:?}");
    assert_eq!(agent(&app).side_panel.ask_text(), "");
    press(&mut app, KeyCode::Char('t'), KeyModifiers::CONTROL);
    assert!(agent(&app).side_panel.ask_steer);
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(agent(&app).side_panel.page, Page::Agents, "Tab turns the page on Ask as everywhere");
    agent_mut(&mut app).side_panel.page = Page::Ask;
    let out = press(&mut app, KeyCode::Char('n'), KeyModifiers::CONTROL);
    assert!(matches!(out, InputOutcome::Action(Action::TracesAskNew)), "{out:?}");
    let out = press(&mut app, KeyCode::Char('o'), KeyModifiers::CONTROL);
    assert!(matches!(out, InputOutcome::Action(Action::OpenSideModelPicker { slot_key: "traces_ask_model" })), "Ctrl+O opens the model picker: {out:?}");
    let out = press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(!matches!(out, InputOutcome::Action(Action::TracesLeaveView)), "Esc gives keys back, it does not leave");
    assert!(!agent(&app).side_panel.focused && agent(&app).trace_return.is_some());
}

#[test]
fn asking_opens_one_ask_session_in_its_folder_and_the_view_stays_on_the_trace() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    let ActiveView::Agent(view) = app.active_view else { panic!() };
    let effects = standalone_traces::ask(&mut app, "why?".into());
    assert_eq!(app.active_view, ActiveView::Agent(view), "the view stays on the trace");
    let ask = app.traces_ask_agent.expect("an Ask session");
    assert_ne!(ask, view);
    assert!(!effects.iter().any(|e| matches!(e, crate::app::actions::Effect::UnregisterActiveSession { .. })));
    let cwd = effects.iter().find_map(|e| match e {
        crate::app::actions::Effect::CreateSession { cwd, .. } => Some(cwd.clone()),
        _ => None,
    });
    assert!(cwd.is_some_and(|c| c.starts_with(std::env::temp_dir()) && c.ends_with(format!("grok-traces-ask-test-{}", std::process::id()))), "created in the Ask folder (a temp one under test)");
    let queued: Vec<String> = app.agents[&ask].session.pending_prompts.iter().map(|p| p.text.clone()).collect();
    assert!(queued[0].starts_with("why?\n\nsession: Claude") && queued[0].ends_with(&standalone_traces::ask_identity()), "{queued:?}");
    let again = standalone_traces::ask(&mut app, "and then?".into());
    assert_eq!(app.traces_ask_agent, Some(ask), "the same session");
    assert!(!again.iter().any(|e| matches!(e, crate::app::actions::Effect::CreateSession { .. })));
    let last = app.agents[&ask].session.pending_prompts.back().map(|p| p.text.clone()).unwrap();
    assert!(last.starts_with("and then?") && !last.contains("You answer questions"), "the identity goes once");
}

#[test]
fn steer_from_the_panel_reaches_the_viewed_agent_and_says_why_when_it_cannot() {
    use crate::views::side_panel::Page;
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    let mut me = row(&tmp);
    me.status = xai_grok_traces::Status::Active;
    parked(&mut app).set_shown_for_test(vec![me.clone()], std::collections::HashMap::new());
    let info = agent(&app).side_panel_info();
    assert!(info.steer_block.as_deref().is_some_and(|w| w.starts_with("read-only")), "{:?}", info.steer_block);
    me.pane = Some(xai_grok_traces::control::Pane::Rex { server: None, session: None, block: "b9".into() }.encode());
    me.harness_pid = Some(i64::from(std::process::id()));
    parked(&mut app).set_shown_for_test(vec![me], std::collections::HashMap::new());
    let a = agent_mut(&mut app);
    a.side_panel.open = true;
    a.side_panel.focused = true;
    a.side_panel.page = Page::Ask;
    a.side_panel.ask_steer = true;
    for c in "go".chars() {
        app.handle_input(&Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)));
    }
    app.handle_input(&Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)));
    assert_eq!(parked(&mut app).ran_for_test()[0][0], ["rex", "send", "-b", "b9", "--", "go"].map(String::from));
    assert!(app.traces_ask_agent.is_none(), "Steer never reaches the Ask session");
    // A steer that cannot go keeps its text and says why.
    let mut gone = row(&tmp);
    gone.status = xai_grok_traces::Status::Active;
    gone.pane = Some(xai_grok_traces::control::Pane::Rex { server: None, session: None, block: "b9".into() }.encode());
    parked(&mut app).set_shown_for_test(vec![gone], std::collections::HashMap::new());
    for c in "later".chars() {
        app.handle_input(&Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)));
    }
    app.handle_input(&Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)));
    assert_eq!(parked(&mut app).ran_for_test().len(), 1, "nothing ran for a pane whose harness is gone");
    assert_eq!(agent(&app).side_panel.ask_text(), "later", "the text stays in the line");
}


#[test]
fn the_ask_page_shows_the_session_line_the_input_and_steer_with_its_reason() {
    use crate::views::side_panel::Page;
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(&tmp);
    let mut me = row(&tmp);
    me.title = "fix the build".into();
    me.status = xai_grok_traces::Status::Active;
    parked(&mut app).set_shown_for_test(vec![me], std::collections::HashMap::new());
    let a = agent_mut(&mut app);
    a.side_panel.open = true;
    a.side_panel.focused = true;
    a.side_panel.page = Page::Ask;
    let mut page = |a: &mut AgentView, w: u16| {
        let area = Rect::new(0, 0, w, 16);
        let mut buf = Buffer::empty(area);
        let info = a.side_panel_info();
        a.side_panel.render(&mut buf, area, &info, &crate::theme::Theme::current(), 0);
        (0..16).map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect::<Vec<_>>().join("\n")
    };
    let shown = page(a, 60);
    assert!(shown.contains("Claude · \"fix the build\""), "{shown}");
    assert!(shown.contains("ask › ▏") && shown.contains("Ask about this session"), "{shown}");
    assert!(a.side_panel.take_ask_body().is_some(), "room left for the answer");
    a.side_panel.ask_steer = true;
    let shown = page(a, 60);
    assert!(shown.contains("steer › read-only"), "Steer shows why it cannot reach a read-only row\n{shown}");
    assert!(a.side_panel.take_ask_body().is_none(), "no Ask answer under Steer");
    let narrow = page(a, 24);
    assert!(narrow.contains("steer ›"), "24 columns\n{narrow}");
}
