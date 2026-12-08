//! Render snapshots for every side panel state: closed, open unfocused, focused, zoomed, each page, narrow terminal.

use super::super::{AgentView, AppRenderParams, BannerSlotParams, KeyOwner, test_fixtures};
use crate::actions::ActionRegistry;
use crate::app::app_view::InputOutcome;
use crate::scrollback::render::ScratchBuffer;
use crate::views::side_panel::Page;
use agent_client_protocol as acp;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use serde_json::json;
use xai_grok_traces::SessionRow;

fn agent() -> AgentView {
    // `AgentView::new` reads both from the machine's config.toml; pin the defaults the snapshots show.
    crate::appearance::cache::set_simple_mode(true);
    crate::appearance::cache::set_vim_mode(false);
    let mut agent = test_fixtures::make_agent();
    let id = acp::ModelId::new("grok-4.5");
    agent.session.models.available = [(
        id.clone(),
        acp::ModelInfo::new(id.clone(), "Grok 4.5".to_owned()),
    )]
    .into_iter()
    .collect();
    agent.session.models.set_current(id, None);
    agent.session.session_id = Some(acp::SessionId::new("01a1be7d-f425-7ca2-aed9-9097e2168b46"));
    agent.session.cwd = "/work/grok-build".into();
    agent.generated_session_title = Some("side panel".into());
    agent.apply_context_used(84_000, 200_000);
    agent.side_panel.five_hour_pct = Some(22);
    agent
}

fn draw(agent: &mut AgentView, width: u16, height: u16) -> String {
    let area = Rect::new(0, 0, width, height);
    let mut buf = Buffer::empty(area);
    let _ = agent.draw(
        area,
        &mut buf,
        &ActionRegistry::defaults(),
        &mut ScratchBuffer::new(),
        None,
        false,
        BannerSlotParams::none(),
        &crate::app::bundle::BundleState::default(),
        false,
        &mut Vec::new(),
        AppRenderParams::default(),
    );
    (0..height)
        .map(|y| {
            (0..width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn press(agent: &mut AgentView, code: KeyCode) -> InputOutcome {
    agent.handle_input(
        &Event::Key(KeyEvent::new(code, KeyModifiers::NONE)),
        &ActionRegistry::defaults(),
    )
}

/// Every call complete, so the snapshot does not depend on the clock.
fn follow(agent: &mut AgentView) {
    let item = |kind: &str, extra: serde_json::Value| {
        let mut v =
            json!({"v": 1, "kind": kind, "agent": "root", "depth": 0, "line": 0, "ts": 1_000});
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().cloned().unwrap());
        v
    };
    let root = SessionRow {
        id: "root".into(),
        source: "grok".into(),
        title: "side panel".into(),
        model: Some("grok-4.5".into()),
        ..Default::default()
    };
    agent.side_panel.follow_for_test(
        root,
        &[
            item("user", json!({"text": "add the side panel"})),
            item("call", json!({"line": 3, "call_id": "t1", "tool": "Bash", "what": "cargo test"})),
            item("result", json!({"line": 4, "call_id": "t1", "ok": true, "error": "", "ms": 400})),
            item("call", json!({"line": 5, "call_id": "t2", "tool": "Read", "what": "src/views/side_panel.rs"})),
            item("result", json!({"line": 6, "call_id": "t2", "ok": false, "error": "exit 1  no such file", "ms": 100})),
        ],
        2_000,
    );
}

#[test]
fn closed() {
    let mut agent = agent();
    insta::assert_snapshot!(draw(&mut agent, 110, 24));
}

#[test]
fn focused_traces_page() {
    let mut agent = agent();
    assert!(matches!(
        press(&mut agent, KeyCode::F(3)),
        InputOutcome::Changed
    ));
    assert_eq!(agent.key_owner(), KeyOwner::SidePanel);
    follow(&mut agent);
    insta::assert_snapshot!(draw(&mut agent, 110, 24));
}

#[test]
fn traces_page_before_the_index_has_the_session() {
    let mut agent = agent();
    press(&mut agent, KeyCode::F(3));
    insta::assert_snapshot!(draw(&mut agent, 110, 24));
}

#[test]
fn focused_session_page() {
    let mut agent = agent();
    press(&mut agent, KeyCode::F(3));
    press(&mut agent, KeyCode::BackTab);
    assert_eq!(agent.side_panel.page, Page::Session);
    insta::assert_snapshot!(draw(&mut agent, 110, 30));
}

#[test]
fn focused_agents_page() {
    let mut agent = agent();
    press(&mut agent, KeyCode::F(3));
    press(&mut agent, KeyCode::Tab);
    assert_eq!(agent.side_panel.page, Page::Agents);
    insta::assert_snapshot!(draw(&mut agent, 110, 30));
}

#[test]
fn focused_recent_page() {
    let mut agent = agent();
    press(&mut agent, KeyCode::F(3));
    press(&mut agent, KeyCode::Tab);
    press(&mut agent, KeyCode::Tab);
    assert_eq!(agent.side_panel.page, Page::Recent);
    insta::assert_snapshot!(draw(&mut agent, 110, 30));
}

#[test]
fn open_unfocused_lets_the_chat_type() {
    let mut agent = agent();
    press(&mut agent, KeyCode::F(3));
    press(&mut agent, KeyCode::BackTab);
    press(&mut agent, KeyCode::Esc);
    assert!(agent.side_panel.open && agent.key_owner() != KeyOwner::SidePanel);
    insta::assert_snapshot!(draw(&mut agent, 110, 30));
}

#[test]
fn zoomed_swaps_the_sizes() {
    let mut agent = agent();
    press(&mut agent, KeyCode::F(3));
    press(&mut agent, KeyCode::BackTab);
    press(&mut agent, KeyCode::Char('z'));
    insta::assert_snapshot!(draw(&mut agent, 110, 30));
}

#[test]
fn narrow_terminal_focused_panel_takes_the_width() {
    let mut agent = agent();
    press(&mut agent, KeyCode::F(3));
    press(&mut agent, KeyCode::BackTab);
    insta::assert_snapshot!(draw(&mut agent, 50, 30));
}

#[test]
fn narrow_terminal_unfocused_panel_hides() {
    let mut agent = agent();
    press(&mut agent, KeyCode::F(3));
    press(&mut agent, KeyCode::Esc);
    insta::assert_snapshot!(draw(&mut agent, 50, 24));
}

#[test]
fn panel_turn_row_follows_the_chats_status_row() {
    use crate::app::agent::AgentState;
    let mut agent = agent();
    assert!(agent.side_panel_info().turn.is_none(), "idle: no row");
    agent.session.state = AgentState::TurnRunning;
    let turn = agent.side_panel_info().turn.expect("a running turn shows a row");
    assert!(matches!(
        turn.activity,
        Some(crate::acp::tracker::TurnActivity::Waiting(
            crate::acp::tracker::WaitingReason::Model
        ))
    ));
    assert_eq!(
        turn.activity,
        agent.resolve_turn_activity(),
        "one source: the activity the chat resolves"
    );
    agent.session.state = AgentState::TurnCancelling;
    assert!(matches!(
        agent.side_panel_info().turn.map(|t| t.state),
        Some(AgentState::TurnCancelling)
    ));
}

#[test]
fn traces_page_draws_the_live_status_row_beside_the_chats() {
    let mut agent = agent();
    press(&mut agent, KeyCode::F(3));
    follow(&mut agent);
    agent.session.state = crate::app::agent::AgentState::TurnRunning;
    let screen = draw(&mut agent, 110, 24);
    let rows = screen
        .lines()
        .filter(|l| l.contains("Waiting for response…"))
        .count();
    assert_eq!(rows, 2, "the chat's row and the panel's row:\n{screen}");
    assert!(agent.activity_started_at.is_some(), "the clock is armed");
}

/// Narrow and panel focused: the chat is not drawn, the panel still has a label and a clock.
#[test]
fn panel_row_has_its_clock_when_the_chat_is_not_drawn() {
    let mut agent = agent();
    press(&mut agent, KeyCode::F(3));
    follow(&mut agent);
    agent.session.state = crate::app::agent::AgentState::TurnRunning;
    assert!(agent.activity_started_at.is_none());
    let screen = draw(&mut agent, 60, 20);
    assert!(
        screen.contains("Waiting for response…"),
        "the panel row is drawn without the chat:\n{screen}"
    );
    assert!(
        agent.activity_started_at.is_some(),
        "armed outside the chat's draw"
    );
}

/// F4 opens the `/acpx` pop-up: the same `Action::OpenAcpx { run: None }` the slash command returns.
#[test]
fn f4_asks_for_the_acpx_popup() {
    let mut agent = agent();
    assert!(matches!(
        press(&mut agent, KeyCode::F(4)),
        InputOutcome::Action(crate::app::actions::Action::OpenAcpx { run: None })
    ));
}
