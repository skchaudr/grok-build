//! What the app does with messages between agents, and with the agents of other Grok windows ([`super::peers`]).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use super::actions::{Action, Effect};
use super::agent::AgentId;
use super::agent_choice::AgentChoice;
use super::agent_view::AgentView;
use super::app_view::{ActiveView, AppView};
use super::dispatch::{
    SwitchCause, dispatch_interject_from_held_queue, dispatch_new_session_inner_with_id,
    insert_agent, maybe_drain_queue_and_note_peek, resolve_location_input, switch_to_agent,
};
use super::peers::{
    self, Call, Delivery, Incoming, MAX_REPLY_CHARS, PEER_ORIGIN, Peer, PeerActivity, PeerHost,
    PeerRoute, PeerSession, Request, TranscriptRole,
};
use super::roster::RosterEntry;
use crate::scrollback::block::RenderBlock;
use crate::slash::command::{CommandExecCtx, CommandResult, SlashCommand, slash_meta};
use crate::slash::external_common::{
    agent_label_from_cmd, is_claude_label, is_pi_label, is_single_session_host,
};
use crate::views::dashboard::row::classify_top_level;
use crate::views::dashboard::{DashboardRowId, RowState};
use crate::views::session_sidebar::Item;
use crate::views::session_title::entry_title;

/// How often this window announces its chats and reads the other windows.
const WAKE_EVERY: Duration = Duration::from_secs(2);
const LIMIT_FORMS: &str =
    "Use /agent-limit 50, /agent-limit 50 2h (m, h or d), or /agent-limit off";

type Reply = oneshot::Sender<Result<Value, String>>;
type Answer = Result<(Value, Vec<Effect>), String>;

#[derive(Default)]
pub(crate) struct PeerState {
    host: Option<PeerHost>,
    list: Vec<Peer>,
    woke: Option<Instant>,
    /// The open chats that show an agent of another window.
    chats: HashMap<AgentId, PeerChat>,
    /// The agents that were started by another agent.
    started: HashMap<AgentId, Started>,
    limit: Option<AgentLimit>,
    /// When each message from an agent was sent.
    sent: Vec<SystemTime>,
    /// How many of `sent` came before the user's last prompt.
    before_prompt: usize,
    /// The user has been told that the limit is reached.
    told: bool,
}

#[derive(Default)]
struct PeerChat {
    /// The newest reply in the chat.
    shown: String,
    /// The reply at the last look, which may still be growing.
    seen: String,
    gone: bool,
}

struct Started {
    by: Option<AgentId>,
    /// The id its starter was given. The agent may choose another one for its session.
    id: String,
}

impl PeerState {
    fn find(&self, session_id: &str) -> Option<&Peer> {
        self.list
            .iter()
            .find(|peer| peer.session.session_id == session_id)
    }

    /// The user typed a prompt, which starts a plain limit from zero.
    pub(crate) fn user_typed(&mut self) {
        self.before_prompt = self.sent.len();
        self.told = false;
    }

    fn used(&self, limit: AgentLimit) -> usize {
        match limit.seconds {
            None => self.sent.len() - self.before_prompt,
            Some(seconds) => {
                let span = Duration::from_secs(seconds);
                self.sent
                    .iter()
                    .rev()
                    .take_while(|at| at.elapsed().unwrap_or_default() < span)
                    .count()
            }
        }
    }
}

/// How many messages agents may send: since the user's last prompt, or in any `seconds`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct AgentLimit {
    messages: usize,
    #[serde(default)]
    seconds: Option<u64>,
}

impl AgentLimit {
    fn span(self) -> String {
        match self.seconds {
            None => "since your last prompt".to_owned(),
            Some(seconds) if seconds % 86_400 == 0 => format!("in any {}d", seconds / 86_400),
            Some(seconds) if seconds % 3_600 == 0 => format!("in any {}h", seconds / 3_600),
            Some(seconds) => format!("in any {}m", seconds / 60),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum LimitInput {
    Show,
    Off,
    Set(AgentLimit),
}

fn parse_limit(input: &str) -> Option<LimitInput> {
    let words: Vec<&str> = input.split_whitespace().collect();
    match words.as_slice() {
        [] => Some(LimitInput::Show),
        [word] if word.eq_ignore_ascii_case("off") => Some(LimitInput::Off),
        [messages] => Some(LimitInput::Set(AgentLimit {
            messages: messages.parse().ok()?,
            seconds: None,
        })),
        [messages, span] => Some(LimitInput::Set(AgentLimit {
            messages: messages.parse().ok()?,
            seconds: Some(parse_span(span)?),
        })),
        _ => None,
    }
}

fn parse_span(span: &str) -> Option<u64> {
    let (number, unit) = if let Some(number) = span.strip_suffix('m') {
        (number, 60)
    } else if let Some(number) = span.strip_suffix('h') {
        (number, 3_600)
    } else {
        (span.strip_suffix('d')?, 86_400)
    };
    number
        .parse::<u64>()
        .ok()?
        .checked_mul(unit)
        .filter(|seconds| *seconds > 0)
}

fn limit_file() -> PathBuf {
    xai_grok_shell::util::grok_home::grok_home().join("agent-limit.json")
}

fn read_limit(path: &Path) -> Option<AgentLimit> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes)
        .inspect_err(|error| tracing::debug!(%error, "could not read the agent limit"))
        .ok()
}

fn save_limit(path: &Path, limit: Option<AgentLimit>) -> std::io::Result<()> {
    match limit {
        Some(limit) => peers::write_private(path, json!(limit).to_string().as_bytes()),
        None => match std::fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },
    }
}

/// `/agent-limit [messages] [time]`: how many messages agents may send each other.
pub struct AgentLimitCommand;

impl SlashCommand for AgentLimitCommand {
    slash_meta! {
        name: "agent-limit",
        description: "Limit how many messages agents may send each other",
        usage: "/agent-limit [messages [time] | off]",
        takes_args: true,
        arg_placeholder: "50, 50 2h or off",
    }

    fn run(&self, _ctx: &mut CommandExecCtx, args: &str) -> CommandResult {
        CommandResult::Action(Action::SetAgentLimit {
            input: args.trim().to_owned(),
        })
    }
}

/// `/takeover`: move the active peer session from its other Grok window into this window.
pub struct TakeoverCommand;

impl SlashCommand for TakeoverCommand {
    slash_meta! {
        name: "takeover",
        description: "Move this peer session from its other Grok window into this window",
        usage: "/takeover",
        takes_args: false,
    }

    fn run(&self, _ctx: &mut CommandExecCtx, _args: &str) -> CommandResult {
        CommandResult::Action(Action::TakeoverPeer)
    }
}

/// Who asks something of the agents.
struct Asker {
    id: Option<AgentId>,
    name: String,
    from_user: bool,
    /// An agent of this window asks, through its tools. Otherwise another window passed the call on.
    direct: bool,
}

/// Where an agent runs.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    Here(AgentId),
    There(String),
}

/// Which of `names` (place, id, title) `wanted` means: a whole id, else an exact title or the start of one id.
fn find<T: Clone + PartialEq>(
    names: &[(T, String, String)],
    wanted: &str,
) -> Result<Option<T>, String> {
    let wanted = wanted.trim();
    if wanted.is_empty() {
        return Ok(None);
    }
    if let Some((place, _, _)) = names.iter().find(|(_, id, _)| id == wanted) {
        return Ok(Some(place.clone()));
    }
    let mut found: Option<&T> = None;
    for (place, id, title) in names {
        if !id.starts_with(wanted) && title.trim() != wanted {
            continue;
        }
        if found.is_some_and(|found| found != place) {
            return Err(format!(
                "more than one agent is called \"{wanted}\"; use its whole id"
            ));
        }
        found = Some(place);
    }
    Ok(found.cloned())
}

fn no_agent(wanted: &str) -> String {
    format!("there is no agent called \"{wanted}\"")
}

/// Take the peers' rows out of `roster` and put the current ones in, over the saved rows of the same sessions.
fn merge(mut roster: Vec<RosterEntry>, peers: &[Peer]) -> Vec<RosterEntry> {
    let times: HashMap<String, i64> = roster
        .iter()
        .map(|row| (row.session_id.clone(), row.last_change_unix_ms))
        .collect();
    roster.retain(|row| row.origin.kind != PEER_ORIGIN);
    for peer in peers {
        let mut entry = peer.roster_entry();
        if entry.last_change_unix_ms == 0
            && let Some(time) = times.get(&entry.session_id)
        {
            entry.last_change_unix_ms = *time;
        }
        match roster
            .iter_mut()
            .find(|row| row.session_id == entry.session_id)
        {
            Some(row) => *row = entry,
            None => roster.push(entry),
        }
    }
    roster
}

fn kind_name(label: Option<&str>) -> &'static str {
    if is_claude_label(label) {
        "Claude"
    } else if is_pi_label(label) {
        "Pi"
    } else {
        "Grok"
    }
}

fn activity(agent: &AgentView) -> PeerActivity {
    match classify_top_level(agent) {
        RowState::NeedsInput => PeerActivity::NeedsInput,
        RowState::Working => PeerActivity::Working,
        _ => PeerActivity::Idle,
    }
}

fn last_reply(agent: &AgentView) -> String {
    (0..agent.scrollback.len())
        .rev()
        .filter_map(|index| agent.scrollback.entry(index))
        .find_map(|entry| match &entry.block {
            RenderBlock::AgentMessage(msg) => {
                let text = msg.text();
                Some(peers::tail(&text, MAX_REPLY_CHARS))
            }
            _ => None,
        })
        .unwrap_or_default()
}

fn unix_ms(at: Instant) -> i64 {
    SystemTime::now()
        .checked_sub(at.elapsed())
        .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
        .and_then(|since| i64::try_from(since.as_millis()).ok())
        .unwrap_or_default()
}

/// Replace what the composer of `agent` holds.
fn set_draft(agent: &mut AgentView, text: &str) {
    agent.prompt.set_text(text);
}

fn show_reply(agent: &mut AgentView, text: &str) {
    agent
        .scrollback
        .push_block(RenderBlock::agent_message(text));
}

fn show_note(agent: &mut AgentView, text: &str) {
    agent.scrollback.push_block(RenderBlock::system(text));
}

/// `word` as one word of a shell command.
fn shell_word(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '.' | '_' | '-'));
    if plain {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

fn read_answer(title: &str, state: PeerActivity, last_reply: &str) -> Value {
    json!({ "title": title, "state": state, "last_reply": last_reply })
}

/// The agents outside this window, as they are now.
async fn scan_others(own: HashSet<String>) -> Vec<Peer> {
    let mut peers = tokio::task::spawn_blocking(peers::scan)
        .await
        .unwrap_or_default();
    peers.retain(|peer| !own.contains(&peer.session.session_id));
    peers
}

/// Answer a request about an agent outside this window.
async fn ask_other(
    asker: Asker,
    request: Request,
    wanted: String,
    own: HashSet<String>,
) -> Result<Value, String> {
    let others = scan_others(own).await;
    let names: Vec<(usize, String, String)> = others
        .iter()
        .enumerate()
        .map(|(at, peer)| {
            (
                at,
                peer.session.session_id.clone(),
                peer.session.title.clone(),
            )
        })
        .collect();
    let Some(peer) = find(&names, &wanted)?.and_then(|at| others.get(at)) else {
        return Err(no_agent(&wanted));
    };
    let session = &peer.session;
    match request {
        Request::Read { .. } => Ok(read_answer(
            &session.title,
            session.activity,
            &session.last_reply,
        )),
        Request::Send { text, delivery, .. } => match &peer.route {
            PeerRoute::ReadOnly(reason) => Err((*reason).to_owned()),
            PeerRoute::Socket(socket) => {
                let call = Call {
                    caller: None,
                    from: asker.name,
                    from_user: asker.from_user,
                    request: Request::Send {
                        agent: session.session_id.clone(),
                        text,
                        delivery,
                    },
                };
                peers::call(socket.clone(), call).await
            }
        },
        _ => Err("that cannot be asked of an agent in another window".to_owned()),
    }
}

impl AppView {
    /// Announce this window to the others. Runs once, inside the tokio runtime.
    pub(crate) fn start_peers(&mut self) -> Option<mpsc::Receiver<Incoming>> {
        self.peers.limit = read_limit(&limit_file());
        match PeerHost::start() {
            Ok((host, rx)) => {
                self.peers.host = Some(host);
                Some(rx)
            }
            Err(error) => {
                tracing::debug!(%error, "this window is not announced to the others");
                None
            }
        }
    }

    /// When the event loop must call [`Self::wake_peers`] next.
    pub(crate) fn peers_deadline(&self) -> Instant {
        self.peers
            .woke
            .map_or_else(Instant::now, |woke| woke + WAKE_EVERY)
    }

    pub(crate) fn wake_peers(&mut self) -> Vec<Effect> {
        self.peers.woke = Some(Instant::now());
        if self.peers.host.is_some() {
            let sessions = self.announced_sessions();
            if let Some(host) = self.peers.host.as_mut() {
                host.publish(sessions);
            }
        }
        let peer_on_screen = self
            .active_view
            .agent_id()
            .and_then(|id| self.agents.get(&id))
            .is_some_and(|agent| agent.peer.is_some());
        if peer_on_screen
            || self.session_sidebar_visible()
            || matches!(self.active_view, ActiveView::AgentDashboard)
        {
            vec![Effect::FetchPeers]
        } else {
            vec![]
        }
    }

    /// `id` is one of the user's chats, not an empty session kept ready or a view of another window's agent.
    fn is_real_chat(&self, id: AgentId, agent: &AgentView) -> bool {
        agent.peer.is_none()
            && self.home_session_agent != Some(id)
            && self.welcome_prewarm_agent != Some(id)
    }

    fn announced_sessions(&self) -> Vec<PeerSession> {
        self.agents
            .iter()
            .filter(|(id, agent)| self.is_real_chat(**id, agent) && agent.scrollback.len() > 0)
            .filter_map(|(id, agent)| {
                Some(PeerSession {
                    session_id: agent.session.session_id.as_ref()?.0.to_string(),
                    title: entry_title(agent),
                    cwd: agent.location_path().display().to_string(),
                    agent: kind_name(self.agent_label(Some(*id))).to_owned(),
                    activity: activity(agent),
                    changed_ms: agent.last_active_at.map(unix_ms).unwrap_or_default(),
                    last_reply: last_reply(agent),
                })
            })
            .collect()
    }

    /// Take the agents of the other windows, as just read.
    pub(crate) fn set_peers(&mut self, mut peers: Vec<Peer>) -> Vec<Effect> {
        let own: HashSet<String> = self
            .agents
            .values()
            .filter_map(|agent| Some(agent.session.session_id.as_ref()?.0.to_string()))
            .collect();
        peers.retain(|peer| !own.contains(&peer.session.session_id));
        let changed = peers != self.peers.list;
        self.peers.list = peers;

        // Outside leader mode an empty leader roster is what tells the dashboard to use the local one.
        if self.leader_mode {
            let roster = std::mem::take(&mut self.leader_roster);
            self.leader_roster = self.with_peers(roster);
        }
        let roster = std::mem::take(&mut self.dashboard_local_sessions);
        self.dashboard_local_sessions = self.with_peers(roster);
        let roster = std::mem::take(&mut self.session_sidebar.roster);
        self.session_sidebar.roster = self.with_peers(roster);

        self.update_peer_chats();
        if !changed {
            return vec![];
        }
        self.refresh_session_sidebar(true);
        self.resolve_session_sidebar_projects()
    }

    /// Add what the agents of other windows said since to the chats that show them.
    fn update_peer_chats(&mut self) {
        let PeerState { list, chats, .. } = &mut self.peers;
        for (id, agent) in self.agents.iter_mut() {
            let Some(session_id) = agent.peer.clone() else {
                continue;
            };
            let chat = chats.entry(*id).or_default();
            let Some(peer) = list
                .iter()
                .find(|peer| peer.session.session_id == session_id)
            else {
                if !chat.gone {
                    chat.gone = true;
                    show_note(agent, "This agent is no longer running.");
                }
                continue;
            };
            chat.gone = false;
            let reply = &peer.session.last_reply;
            // While the agent works its newest message may still grow; one that stood still is whole.
            let whole = peer.session.activity != PeerActivity::Working || *reply == chat.seen;
            if whole && !reply.is_empty() && *reply != chat.shown {
                show_reply(agent, reply);
                chat.shown.clone_from(reply);
            }
            chat.seen.clone_from(reply);
        }
    }

    /// `roster` with the current agents of the other windows in it.
    pub(crate) fn with_peers(&self, roster: Vec<RosterEntry>) -> Vec<RosterEntry> {
        merge(roster, &self.peers.list)
    }

    /// `session_id` runs in another window, so it must never be loaded here.
    pub(crate) fn is_peer(&self, session_id: &str) -> bool {
        self.peers.find(session_id).is_some()
    }

    /// `(is_readonly, agent_name)` when `session_id` is a live peer in another window or plain terminal.
    pub(crate) fn peer_route_and_agent(&self, session_id: &str) -> Option<(bool, String)> {
        let peer = self.peers.find(session_id)?;
        Some((
            matches!(peer.route, PeerRoute::ReadOnly(_)),
            peer.session.agent.clone(),
        ))
    }

    /// One row for an agent of another window, also while its chat is open here.
    pub(crate) fn place_peer_rows(&self, items: Vec<Item>) -> Vec<Item> {
        let open: HashMap<&str, AgentId> = self
            .agents
            .iter()
            .filter_map(|(id, agent)| Some((agent.peer.as_deref()?, *id)))
            .filter(|(session, _)| self.is_peer(session))
            .collect();
        let placed: HashSet<AgentId> = items
            .iter()
            .filter_map(|item| open.get(item.session.as_deref()?).copied())
            .collect();
        items
            .into_iter()
            .filter(|item| {
                let DashboardRowId::TopLevel(id) = item.id else {
                    return true;
                };
                let Some(agent) = self.agents.get(&id).filter(|agent| agent.peer.is_some()) else {
                    return true;
                };
                // Of an agent that has gone, only a chat in use keeps a row.
                !placed.contains(&id)
                    && (self.active_view == ActiveView::Agent(id)
                        || !agent.prompt.is_effectively_empty())
            })
            .map(|mut item| {
                let id = item
                    .session
                    .as_deref()
                    .and_then(|session| open.get(session).copied());
                if let Some(id) = id {
                    item.id = DashboardRowId::TopLevel(id);
                }
                item
            })
            .collect()
    }

    /// Show the chat of an agent that runs in another window.
    pub(crate) fn open_peer(&mut self, session_id: &str) -> Vec<Effect> {
        let open = self
            .agents
            .iter()
            .find(|(_, agent)| agent.peer.as_deref() == Some(session_id))
            .map(|(id, _)| *id);
        let id = match open {
            Some(id) => id,
            None => {
                let Some(peer) = self.peers.find(session_id).cloned() else {
                    self.show_toast("This agent is no longer running");
                    return vec![];
                };
                let session = peer.session;
                let id = insert_agent(self, PathBuf::from(&session.cwd), false);
                if let Some(agent) = self.agents.get_mut(&id) {
                    agent.peer = Some(session.session_id.clone());
                    agent.display_name = Some(session.title);
                    let is_readonly = matches!(peer.route, PeerRoute::ReadOnly(_));
                    agent.machine_name = Some(if is_readonly {
                        format!("{} · read-only", session.agent)
                    } else {
                        format!("{} · other window", session.agent)
                    });
                    let mut loaded_full = false;
                    if session.agent.eq_ignore_ascii_case("claude") {
                        let messages =
                            peers::claude_transcript_messages(&session.cwd, &session.session_id);
                        if !messages.is_empty() {
                            loaded_full = true;
                            for msg in messages {
                                match msg.role {
                                    TranscriptRole::User => {
                                        agent.scrollback.push_block(RenderBlock::user_prompt(msg.text));
                                    }
                                    TranscriptRole::Assistant => {
                                        show_reply(agent, &msg.text);
                                    }
                                }
                            }
                        }
                    }
                    if !loaded_full && !session.last_reply.is_empty() {
                        show_reply(agent, &session.last_reply);
                    }
                    match peer.route {
                        PeerRoute::ReadOnly(reason) => {
                            if !loaded_full && session.last_reply.is_empty() {
                                show_note(
                                    agent,
                                    "Read-only · No messages recorded in this terminal session yet. Reply in that terminal.",
                                );
                            } else {
                                show_note(agent, &format!("Read-only · {reason}"));
                            }
                        }
                        PeerRoute::Socket(_) => {
                            show_note(
                                agent,
                                "Live in another Grok window · Messages forward there (text replies mirror here; live tool traces stay there). Run /takeover to move this session here.",
                            );
                        }
                    }
                }
                self.peers.chats.insert(
                    id,
                    PeerChat {
                        shown: session.last_reply.clone(),
                        seen: session.last_reply,
                        gone: false,
                    },
                );
                id
            }
        };
        switch_to_agent(self, id, SwitchCause::Picker);
        self.refresh_session_sidebar(true);
        vec![]
    }

    /// The session in another window that `text`, typed in the chat on screen, is meant for.
    /// Commands of the pager keep working in such a chat.
    pub(crate) fn peer_for_prompt(&self, text: &str) -> Option<String> {
        let agent = self
            .active_view
            .agent_id()
            .and_then(|id| self.agents.get(&id))?;
        let peer = agent.peer.clone()?;
        let command = text
            .trim_start()
            .strip_prefix('/')
            .and_then(|rest| rest.split_whitespace().next());
        if let Some(command) = command
            && agent
                .prompt
                .slash_controller
                .registry()
                .get(command)
                .is_some()
        {
            return None;
        }
        Some(peer)
    }

    /// The user sent `text`. Asking about the limit does not start it from zero.
    pub(crate) fn note_user_prompt(&mut self, text: &str) {
        if !text.trim_start().starts_with("/agent-limit") {
            self.peers.user_typed();
        }
    }

    /// Send what the user typed in a peer's chat to the window that runs it.
    pub(crate) fn message_peer(&mut self, session_id: &str, text: String) -> Vec<Effect> {
        let Some(agent_id) = self.active_view.agent_id() else {
            return vec![];
        };
        if text.trim().is_empty() {
            return vec![];
        }
        let route = self.peers.find(session_id).map(|peer| peer.route.clone());
        let Some(agent) = self.agents.get_mut(&agent_id) else {
            return vec![];
        };
        let socket = match route {
            Some(PeerRoute::Socket(socket)) => socket,
            Some(PeerRoute::ReadOnly(reason)) => {
                set_draft(agent, &text);
                self.show_toast(reason);
                return vec![];
            }
            None => {
                set_draft(agent, &text);
                self.show_toast("This agent is no longer running");
                return vec![];
            }
        };
        set_draft(agent, "");
        agent.push_interjection_row(&text);
        agent.scrollback.enable_follow_mode();
        vec![Effect::CallPeer {
            agent_id,
            socket,
            call: Call {
                caller: None,
                from: "The user".to_owned(),
                from_user: true,
                request: Request::Send {
                    agent: session_id.to_owned(),
                    text,
                    delivery: Delivery::Steer,
                },
            },
        }]
    }

    /// What became of a message to a peer.
    pub(crate) fn peer_called(
        &mut self,
        agent_id: AgentId,
        text: &str,
        result: Result<(), String>,
    ) {
        match result {
            Ok(()) => self.show_toast("Delivered"),
            Err(reason) => {
                if let Some(agent) = self.agents.get_mut(&agent_id)
                    && agent.prompt.is_effectively_empty()
                {
                    set_draft(agent, text);
                }
                self.show_toast(&format!("Not delivered: {reason}"));
            }
        }
    }

    /// `/takeover`: ask the owning Grok window to release the active peer session, then resume it locally.
    pub(crate) fn takeover_peer(&mut self) -> Vec<Effect> {
        let Some(proxy_id) = self.active_view.agent_id() else {
            self.show_toast("Open a session from another Grok window first to take it over");
            return vec![];
        };
        let Some((session_id, cwd)) = self.agents.get(&proxy_id).and_then(|agent| {
            Some((agent.peer.clone()?, agent.location_path().to_path_buf()))
        }) else {
            self.show_toast("This session is already running in this window");
            return vec![];
        };
        let Some(peer) = self.peers.find(&session_id).cloned() else {
            // The owning window already closed or released it; resume it locally right away.
            return self.peer_takeover_completed(proxy_id, session_id, cwd, Ok(()));
        };
        match peer.route {
            PeerRoute::ReadOnly(reason) => {
                self.show_toast(reason);
                vec![]
            }
            PeerRoute::Socket(socket) => {
                let local_kind = kind_name(self.agent_label(None));
                if !peer.session.agent.eq_ignore_ascii_case(local_kind) {
                    self.show_toast(&format!(
                        "Cannot take over a {} session from a {} window",
                        peer.session.agent, local_kind
                    ));
                    return vec![];
                }
                if matches!(
                    peer.session.activity,
                    PeerActivity::Working | PeerActivity::NeedsInput
                ) {
                    self.show_toast(
                        "That session is currently active in its other window; wait for it to finish",
                    );
                    return vec![];
                }
                self.show_toast("Moving session to this window…");
                vec![Effect::TakeoverPeer {
                    proxy_id,
                    session_id,
                    cwd: PathBuf::from(&peer.session.cwd),
                    socket,
                }]
            }
        }
    }

    /// Finish `/takeover` once the owning window releases the session.
    pub(crate) fn peer_takeover_completed(
        &mut self,
        proxy_id: AgentId,
        session_id: String,
        cwd: PathBuf,
        result: Result<(), String>,
    ) -> Vec<Effect> {
        if let Err(reason) = result {
            self.show_toast(&format!("Could not take over session: {reason}"));
            return vec![];
        }
        self.peers
            .list
            .retain(|peer| peer.session.session_id != session_id);
        self.peers.chats.remove(&proxy_id);
        let was_viewing_proxy = self.active_view == ActiveView::Agent(proxy_id);
        if self.agents.contains_key(&proxy_id) {
            super::dispatch::remove_agent_and_cleanup(self, proxy_id);
        }
        if was_viewing_proxy {
            super::dispatch::show_welcome(self);
        }
        let has_cwd = !cwd.as_os_str().is_empty();
        let mut effects = super::dispatch::dispatch_load_session_ungated(
            self,
            session_id,
            has_cwd.then_some(cwd),
            false,
        );
        effects.push(Effect::FetchPeers);
        self.refresh_session_sidebar(true);
        self.show_toast("Session moved to this window");
        effects
    }

    /// Answer a request of another window or of an agent's tools.
    pub(crate) fn answer_call(&mut self, incoming: Incoming) -> Vec<Effect> {
        let Incoming { call, reply } = incoming;
        let direct = call.caller.is_some() || call.from.is_empty();
        let id = call
            .caller
            .map(AgentId)
            .filter(|id| self.agents.contains_key(id));
        let name = match id.and_then(|id| self.agents.get(&id)) {
            Some(agent) => entry_title(agent),
            None if call.from.is_empty() => "An agent".to_owned(),
            None => call.from,
        };
        let asker = Asker {
            id,
            name,
            from_user: call.from_user && !direct,
            direct,
        };
        let answer = match call.request {
            Request::List => {
                self.answer_list(asker.id, reply);
                return vec![];
            }
            Request::Start {
                prompt,
                kind,
                folder,
            } => self.start_agent(&asker, prompt, kind.as_deref(), folder.as_deref()),
            request => {
                let wanted = match &request {
                    Request::Read { agent }
                    | Request::Send { agent, .. }
                    | Request::Stop { agent }
                    | Request::Release { agent } => agent.clone(),
                    Request::List | Request::Start { .. } => String::new(),
                };
                match find(&self.agent_names(), &wanted) {
                    Err(reason) => Err(reason),
                    Ok(Some(Place::Here(id))) => self.answer_here(id, &asker, request),
                    Ok(place) => {
                        self.answer_elsewhere(place, asker, request, wanted, reply);
                        return vec![];
                    }
                }
            }
        };
        // A caller that stopped waiting is no reason to undo anything.
        match answer {
            Ok((value, effects)) => {
                let _ = reply.send(Ok(value));
                effects
            }
            Err(reason) => {
                let _ = reply.send(Err(reason));
                vec![]
            }
        }
    }

    /// The id by which others name an agent of this window. One that is still starting has the id it was promised.
    fn public_id(&self, id: AgentId) -> Option<String> {
        self.agents
            .get(&id)?
            .session
            .session_id
            .as_ref()
            .map(|session| session.0.to_string())
            .or_else(|| {
                self.peers
                    .started
                    .get(&id)
                    .map(|started| started.id.clone())
            })
    }

    /// Every agent that can be named: place, id, title.
    fn agent_names(&self) -> Vec<(Place, String, String)> {
        let mut names = Vec::new();
        for (id, agent) in &self.agents {
            if !self.is_real_chat(*id, agent) {
                continue;
            }
            let Some(public) = self.public_id(*id) else {
                continue;
            };
            let title = entry_title(agent);
            if let Some(started) = self.peers.started.get(id)
                && started.id != public
            {
                names.push((Place::Here(*id), started.id.clone(), title.clone()));
            }
            names.push((Place::Here(*id), public, title));
        }
        names.extend(self.peers.list.iter().map(|peer| {
            let session = &peer.session;
            (
                Place::There(session.session_id.clone()),
                session.session_id.clone(),
                session.title.clone(),
            )
        }));
        names
    }

    fn own_ids(&self) -> HashSet<String> {
        self.agents
            .keys()
            .filter_map(|id| self.public_id(*id))
            .collect()
    }

    fn answer_list(&self, caller: Option<AgentId>, reply: Reply) {
        let mut rows: Vec<Value> = self
            .agents
            .iter()
            .filter(|(id, agent)| self.is_real_chat(**id, agent))
            .filter_map(|(id, agent)| {
                let you = caller == Some(*id);
                Some(json!({
                    "id": self.public_id(*id)?,
                    "title": entry_title(agent),
                    "agent": kind_name(self.agent_label(Some(*id))),
                    "folder": agent.location_path().display().to_string(),
                    "state": activity(agent),
                    "you": you,
                    "can_message": !you,
                }))
            })
            .collect();
        let own = self.own_ids();
        tokio::spawn(async move {
            rows.extend(scan_others(own).await.into_iter().map(|peer| {
                json!({
                    "id": peer.session.session_id,
                    "title": peer.session.title,
                    "agent": peer.session.agent,
                    "folder": peer.session.cwd,
                    "state": peer.session.activity,
                    "you": false,
                    "can_message": matches!(peer.route, PeerRoute::Socket(_)),
                })
            }));
            let _ = reply.send(Ok(Value::Array(rows)));
        });
    }

    fn answer_here(&mut self, id: AgentId, asker: &Asker, request: Request) -> Answer {
        match request {
            Request::Read { agent } => {
                let agent = self.agents.get(&id).ok_or_else(|| no_agent(&agent))?;
                let answer = read_answer(&entry_title(agent), activity(agent), &last_reply(agent));
                Ok((answer, vec![]))
            }
            Request::Send { text, delivery, .. } => {
                if asker.id == Some(id) {
                    return Err("an agent cannot message itself".to_owned());
                }
                self.check_message(asker, &text)?;
                let answer = self.send_here(id, asker, &text, delivery)?;
                self.count_message(asker);
                Ok(answer)
            }
            Request::Stop { agent } => {
                let by = self.peers.started.get(&id).and_then(|started| started.by);
                if by.is_none() || by != asker.id {
                    return Err("only the agent that started it can stop an agent".to_owned());
                }
                let agent = self.agents.get(&id).ok_or_else(|| no_agent(&agent))?;
                let session_id = agent
                    .session
                    .session_id
                    .clone()
                    .ok_or_else(|| "that agent is still starting".to_owned())?;
                if !agent.session.state.is_busy() {
                    return Ok((json!({ "stopped": false }), vec![]));
                }
                let effect = Effect::CancelTurn {
                    session_id,
                    cancel_subagents: true,
                    trigger: None,
                    rewind_prompt_id: None,
                };
                Ok((json!({ "stopped": true }), vec![effect]))
            }
            Request::Release { agent } => {
                if !asker.from_user {
                    return Err("only the user can move a session to another window".to_owned());
                }
                self.release_here(id, &agent)
            }
            Request::List | Request::Start { .. } => {
                Err("that is not a question about one agent".to_owned())
            }
        }
    }

    /// Hand a request about an agent this window does not run to the one that does.
    fn answer_elsewhere(
        &mut self,
        place: Option<Place>,
        asker: Asker,
        request: Request,
        wanted: String,
        reply: Reply,
    ) {
        if let Err(reason) = self.may_ask_elsewhere(place, &asker, &request) {
            let _ = reply.send(Err(reason));
            return;
        }
        if matches!(request, Request::Send { .. }) {
            self.count_message(&asker);
        }
        let own = self.own_ids();
        tokio::spawn(async move {
            let _ = reply.send(ask_other(asker, request, wanted, own).await);
        });
    }

    fn may_ask_elsewhere(
        &mut self,
        place: Option<Place>,
        asker: &Asker,
        request: &Request,
    ) -> Result<(), String> {
        // A call is passed on once; it never wanders from window to window.
        if !asker.direct {
            return Err("that agent is no longer in that window".to_owned());
        }
        match request {
            Request::Stop { .. } => {
                Err("only the agent that started it can stop an agent".to_owned())
            }
            Request::Release { .. } => Err("that agent is no longer in that window".to_owned()),
            Request::Send { text, .. } => {
                if let Some(Place::There(session_id)) = place
                    && let Some(peer) = self.peers.find(&session_id)
                    && let PeerRoute::ReadOnly(reason) = peer.route
                {
                    return Err(reason.to_owned());
                }
                self.check_message(asker, text)
            }
            _ => Ok(()),
        }
    }

    /// Release an idle session from this window so another Grok window can resume it locally.
    fn release_here(&mut self, id: AgentId, wanted: &str) -> Answer {
        let Some(agent) = self.agents.get(&id) else {
            return Err(no_agent(wanted));
        };
        if agent.session.state.is_busy()
            || matches!(
                activity(agent),
                PeerActivity::Working | PeerActivity::NeedsInput
            )
        {
            return Err(
                "that session is currently active; wait for its turn to finish before taking it over"
                    .to_owned(),
            );
        }
        let session_id = agent
            .session
            .session_id
            .clone()
            .ok_or_else(|| "that session is still starting".to_owned())?;
        let cwd = agent.location_path().display().to_string();
        let mut effects = Vec::new();
        if matches!(self.active_view, ActiveView::Agent(active) if active == id) {
            let fallback = self
                .agents
                .iter()
                .find(|(other_id, other)| **other_id != id && self.is_real_chat(**other_id, other))
                .map(|(other_id, _)| *other_id);
            if let Some(target) = fallback {
                switch_to_agent(self, target, SwitchCause::Picker);
                effects.extend(super::dispatch::rebind_pi_session_for(self, target));
            } else {
                super::dispatch::show_welcome(self);
                self.welcome_prompt_focused = true;
                if self.is_pi_session() {
                    effects.extend(super::dispatch::dispatch_prewarm_welcome_session(self));
                } else if self.screen_mode.is_minimal() && !self.is_zdr_blocked() {
                    effects.extend(super::dispatch::dispatch_new_session(self));
                }
            }
        }
        effects.extend(super::dispatch::unregister_session_effect(Some(session_id)));
        super::dispatch::remove_agent_and_cleanup(self, id);
        if self.peers.host.is_some() {
            let sessions = self.announced_sessions();
            if let Some(host) = self.peers.host.as_mut() {
                host.publish(sessions);
            }
        }
        self.refresh_session_sidebar(true);
        self.show_toast("Session moved to another window");
        Ok((json!({ "released": true, "cwd": cwd }), effects))
    }

    /// Give a message to an agent of this window. It never answers a question put to the user.
    fn send_here(
        &mut self,
        id: AgentId,
        asker: &Asker,
        text: &str,
        delivery: Delivery,
    ) -> Answer {
        let mut message = if asker.from_user {
            text.to_owned()
        } else {
            format!("{} sent a message:\n\n{text}", asker.name)
        };
        if !asker.from_user && self.is_pi_agent(id) {
            message.push_str(&format!(
                "\n\nTo answer, run: {}",
                self.answer_command(id, asker)
            ));
        }
        let reconnecting = self.reconnect_pending;
        let gone = || "that agent has closed".to_owned();
        let agent = self.agents.get_mut(&id).ok_or_else(gone)?;
        let busy = agent.session.state.is_busy();
        if delivery == Delivery::Steer
            && busy
            && !reconnecting
            && agent.session.session_id.is_some()
            && activity(agent) != PeerActivity::NeedsInput
        {
            let effects = dispatch_interject_from_held_queue(self, id, message, Vec::new());
            return Ok((json!({ "delivery": "steered" }), effects));
        }
        agent.session.enqueue_prompt(message);
        let effects = maybe_drain_queue_and_note_peek(self, id);
        let sent = self
            .agents
            .get(&id)
            .is_some_and(|agent| agent.session.pending_prompts.is_empty());
        let delivery = if sent && !busy { "started" } else { "queued" };
        Ok((json!({ "delivery": delivery }), effects))
    }

    /// The command with which agent `id`, which has no agent tools, answers `asker`.
    fn answer_command(&self, id: AgentId, asker: &Asker) -> String {
        let to = asker
            .id
            .and_then(|id| self.public_id(id))
            .or_else(|| {
                let mut named = self
                    .peers
                    .list
                    .iter()
                    .filter(|peer| peer.session.title == asker.name);
                let peer = named.next()?;
                named
                    .next()
                    .is_none()
                    .then(|| peer.session.session_id.clone())
            })
            .unwrap_or_else(|| asker.name.clone());
        let program = std::env::current_exe()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| "grok".to_owned());
        let socket = peers::window_socket(std::process::id());
        format!(
            "{} agents send --window {} --caller {} {} \"<your answer>\"",
            shell_word(&program),
            shell_word(&socket.display().to_string()),
            id.0,
            shell_word(&to),
        )
    }

    /// The kind of agent to start; `None` is the one this window was opened with.
    fn choice_to_start(
        &self,
        caller: Option<AgentId>,
        kind: Option<&str>,
    ) -> Result<Option<AgentChoice>, String> {
        let Some(picker) = self.machine_picker.as_ref() else {
            let running = kind_name(self.agent_label(None));
            return match kind {
                Some(kind) if !kind.eq_ignore_ascii_case(running) => Err(format!(
                    "there is no agent kind \"{kind}\"; there is only {}",
                    running.to_lowercase()
                )),
                _ => Ok(None),
            };
        };
        let Some(kind) = kind else {
            let same = caller
                .and_then(|id| self.agents.get(&id))
                .and_then(|agent| agent.machine_name.as_deref())
                .and_then(|name| picker.choice_named(name));
            return Ok(Some(
                same.unwrap_or_else(|| picker.default_choice()).clone(),
            ));
        };
        match picker.choice_named(kind) {
            Some(choice) => Ok(Some(choice.clone())),
            None => Err(format!(
                "there is no agent kind \"{kind}\"; there are {}",
                picker.names().collect::<Vec<_>>().join(", ")
            )),
        }
    }

    /// Start an agent behind the chat on screen, which stays as it is.
    fn start_agent(
        &mut self,
        asker: &Asker,
        prompt: String,
        kind: Option<&str>,
        folder: Option<&str>,
    ) -> Answer {
        if !self.session_startup_allowed() {
            return Err("Grok is still starting; try again in a moment".to_owned());
        }
        if self.screen_mode.is_minimal() {
            return Err("this window shows one chat only, so it cannot start another".to_owned());
        }
        let choice = self.choice_to_start(asker.id, kind)?;
        let label = match choice.as_ref() {
            Some(choice) => agent_label_from_cmd(&choice.cmd),
            None => self.agent_label(None).map(str::to_owned),
        };
        if is_single_session_host(label.as_deref()) {
            return Err("this Pi runs one session at a time, so it cannot start another".to_owned());
        }
        let (base, worktree) = match asker.id.and_then(|id| self.agents.get(&id)) {
            Some(agent) => (agent.session.cwd.clone(), agent.session.is_worktree),
            None => (self.cwd.clone(), false),
        };
        let (cwd, worktree) = match folder {
            None => (base, worktree),
            Some(folder) => {
                let cwd = resolve_location_input(folder, &base)
                    .filter(|path| path.is_dir())
                    .ok_or_else(|| format!("{folder} is not a folder"))?;
                let worktree = worktree && cwd == base;
                (cwd, worktree)
            }
        };
        self.check_message(asker, &prompt)?;

        // As on the welcome screen, the new session does not come to the front. The user's own view and unused
        // session are set aside meanwhile, so that they are neither left nor dropped.
        let view = std::mem::replace(&mut self.active_view, ActiveView::Welcome);
        let home = self.home_session_agent.take();
        let husk = self.optimistic_home_husk.take();
        let pending = std::mem::replace(&mut self.pending_session_agent, choice);
        let (id, mut effects) = dispatch_new_session_inner_with_id(self, None, true);
        self.active_view = view;
        self.home_session_agent = home;
        self.optimistic_home_husk = husk;
        self.pending_session_agent = pending;

        let mut public = None;
        for effect in &mut effects {
            if let Effect::CreateSession {
                agent_id,
                cwd: session_cwd,
                preferred_session_id,
                ..
            } = effect
                && *agent_id == id
            {
                session_cwd.clone_from(&cwd);
                public.clone_from(preferred_session_id);
            }
        }
        if let Some(agent) = self.agents.get_mut(&id) {
            agent.prompt.slash_controller.set_cwd(&cwd);
            agent.prompt.file_search.retarget(&cwd);
            agent.session.cwd = cwd;
            agent.session.is_worktree = worktree;
            agent.session.enqueue_prompt(prompt);
        }
        let public = public.unwrap_or_default();
        self.peers.started.insert(
            id,
            Started {
                by: asker.id,
                id: public.clone(),
            },
        );
        self.count_message(asker);
        effects.extend(self.resolve_session_sidebar_projects());
        self.refresh_session_sidebar(true);
        Ok((json!({ "id": public }), effects))
    }

    /// Whether `asker` may send `text` now. The first refusal at the limit is shown to the user.
    fn check_message(&mut self, asker: &Asker, text: &str) -> Result<(), String> {
        if text.trim().is_empty() {
            return Err("the message is empty".to_owned());
        }
        // The window of the sender counts, so that a message is counted once.
        if !asker.direct {
            return Ok(());
        }
        let Some(limit) = self.peers.limit else {
            return Ok(());
        };
        if self.peers.used(limit) < limit.messages {
            self.peers.told = false;
            return Ok(());
        }
        let reason = format!(
            "The user's limit of {} agent messages is reached",
            limit.messages
        );
        if !self.peers.told {
            self.peers.told = true;
            self.show_toast(&format!(
                "Your limit of {} agent messages is reached. Change it with /agent-limit",
                limit.messages
            ));
        }
        Err(reason)
    }

    fn count_message(&mut self, asker: &Asker) {
        if asker.direct {
            self.peers.sent.push(SystemTime::now());
        }
    }

    /// `/agent-limit`.
    pub(crate) fn set_agent_limit(&mut self, input: &str) {
        let limit = match parse_limit(input) {
            None => {
                self.show_toast(LIMIT_FORMS);
                return;
            }
            Some(LimitInput::Show) => {
                let text = match self.peers.limit {
                    Some(limit) => format!(
                        "Agents sent {} of {} messages {}",
                        self.peers.used(limit),
                        limit.messages,
                        limit.span()
                    ),
                    None => "Agent messages have no limit".to_owned(),
                };
                self.show_toast(&text);
                return;
            }
            Some(LimitInput::Off) => None,
            Some(LimitInput::Set(limit)) => Some(limit),
        };
        self.peers.limit = limit;
        self.peers.told = false;
        let text = match limit {
            Some(limit) => format!(
                "Agents may send {} messages {}",
                limit.messages,
                limit.span()
            ),
            None => "Agent messages have no limit".to_owned(),
        };
        match save_limit(&limit_file(), limit) {
            Ok(()) => self.show_toast(&text),
            Err(error) => {
                tracing::debug!(%error, "could not save the agent limit");
                self.show_toast(&format!("{text}, until Grok closes: it could not be saved"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, kind: &str, changed: i64) -> RosterEntry {
        serde_json::from_value(json!({
            "sessionId": id,
            "cwd": "/work",
            "activity": "dormant",
            "lastChangeUnixMs": changed,
            "origin": { "kind": kind },
        }))
        .unwrap()
    }

    fn peer(id: &str, changed_ms: i64) -> Peer {
        Peer {
            session: PeerSession {
                session_id: id.to_owned(),
                title: format!("Title of {id}"),
                cwd: "/work".to_owned(),
                agent: "Claude".to_owned(),
                activity: PeerActivity::Idle,
                changed_ms,
                last_reply: String::new(),
            },
            route: PeerRoute::ReadOnly("no"),
        }
    }

    #[test]
    fn merge_replaces_adds_and_removes_in_place() {
        let roster = vec![
            row("a", "local", 1),
            row("old", PEER_ORIGIN, 2),
            row("b", "local", 3),
            row("c", "local", 4),
        ];
        let merged = merge(roster, &[peer("b", 0), peer("new", 9)]);
        let ids: Vec<&str> = merged.iter().map(|row| row.session_id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c", "new"]);
        assert_eq!(merged[1].origin.kind, PEER_ORIGIN);
        // A peer that does not know its time keeps the saved one, however often it is merged.
        assert_eq!(merged[1].last_change_unix_ms, 3);
        let again = merge(merged, &[peer("b", 0)]);
        let b = again.iter().find(|row| row.session_id == "b").unwrap();
        assert_eq!(b.last_change_unix_ms, 3);

        let left = merge(again, &[]);
        let ids: Vec<&str> = left.iter().map(|row| row.session_id.as_str()).collect();
        assert_eq!(ids, ["a", "c"]);
    }

    #[test]
    fn an_agent_is_named_by_id_start_or_title() {
        let names = vec![
            (1, "abc-1".to_owned(), "Review".to_owned()),
            (2, "abd-2".to_owned(), "Build".to_owned()),
            (3, "xyz-3".to_owned(), "Build".to_owned()),
        ];
        assert_eq!(find(&names, "abc-1"), Ok(Some(1)));
        assert_eq!(find(&names, "abd"), Ok(Some(2)));
        assert_eq!(find(&names, "Review"), Ok(Some(1)));
        assert_eq!(find(&names, "review"), Ok(None));
        assert_eq!(find(&names, " "), Ok(None));
        assert!(find(&names, "ab").is_err());
        assert!(find(&names, "Build").is_err());
    }

    #[test]
    fn limits_are_parsed() {
        let set = |messages, seconds| Some(LimitInput::Set(AgentLimit { messages, seconds }));
        assert_eq!(parse_limit(""), Some(LimitInput::Show));
        assert_eq!(parse_limit(" off "), Some(LimitInput::Off));
        assert_eq!(parse_limit("50"), set(50, None));
        assert_eq!(parse_limit("50 30m"), set(50, Some(1_800)));
        assert_eq!(parse_limit("50 2h"), set(50, Some(7_200)));
        assert_eq!(parse_limit("50 1d"), set(50, Some(86_400)));
        for wrong in ["many", "-1", "50 2", "50 0h", "50 h", "50 2w", "50 2h now"] {
            assert_eq!(parse_limit(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_plain_limit_starts_over_with_each_prompt_and_a_timed_one_does_not() {
        let now = SystemTime::now();
        let mut state = PeerState {
            sent: vec![now - Duration::from_secs(7_000), now, now],
            ..PeerState::default()
        };
        let plain = AgentLimit {
            messages: 5,
            seconds: None,
        };
        let hour = AgentLimit {
            messages: 5,
            seconds: Some(3_600),
        };
        assert_eq!(state.used(plain), 3);
        assert_eq!(state.used(hour), 2);
        state.user_typed();
        assert_eq!(state.used(plain), 0);
        assert_eq!(state.used(hour), 2);
    }

    #[test]
    fn a_saved_limit_is_read_back() {
        let path = std::env::temp_dir().join(format!("gp-limit-{}.json", std::process::id()));
        let limit = AgentLimit {
            messages: 50,
            seconds: Some(7_200),
        };
        save_limit(&path, Some(limit)).unwrap();
        assert_eq!(read_limit(&path), Some(limit));
        save_limit(&path, None).unwrap();
        assert_eq!(read_limit(&path), None);
        save_limit(&path, None).unwrap();
    }

    #[test]
    fn shell_words_are_quoted_when_needed() {
        assert_eq!(shell_word("/bin/grok-fork"), "/bin/grok-fork");
        assert_eq!(shell_word("Bob's agent"), r"'Bob'\''s agent'");
    }
}
