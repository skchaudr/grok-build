//! What each Grok window on this Mac announces to the others: a file with its live chats and a private socket.
//! Also the reader of the other windows, and of the Claude sessions that run in plain terminals.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;

use super::roster::{RosterActivity, RosterEntry, RosterOrigin};

/// `origin.kind` of a roster row that stands for an agent of another window.
pub(crate) const PEER_ORIGIN: &str = "peer";
/// Characters of an agent's newest message that are announced.
pub(crate) const MAX_REPLY_CHARS: usize = 2_000;

const READ_ONLY_CLAUDE: &str =
    "This Claude runs in its own terminal, which Grok cannot message. Answer it there.";
const BUSY: &str = "that window is busy";
const UNKNOWN_OUTCOME: &str =
    "that window did not answer in time, so it is not known whether the message arrived";

const MAX_FILE: u64 = 1024 * 1024;
const MAX_REQUEST: usize = 256 * 1024;
const MAX_ANSWER: usize = 4 * 1024 * 1024;
const TRANSCRIPT_TAIL: u64 = 256 * 1024;
const FULL_TRANSCRIPT_TAIL: u64 = 2 * 1024 * 1024;
const FULL_TRANSCRIPT_MAX_MESSAGES: usize = 120;
const WAITING_CALLS: usize = 16;
const READ_TIME: Duration = Duration::from_secs(5);
const ANSWER_TIME: Duration = Duration::from_secs(10);
const CALL_TIME: Duration = Duration::from_secs(15);
/// A move of `changed_ms` below this is not worth writing the file again.
const CHANGED_SLACK_MS: u64 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PeerActivity {
    Working,
    Idle,
    NeedsInput,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PeerSession {
    pub session_id: String,
    pub title: String,
    pub cwd: String,
    /// "Claude", "Pi" or "Grok".
    pub agent: String,
    pub activity: PeerActivity,
    /// 0 when it is not known.
    pub changed_ms: i64,
    /// The end of the agent's newest message, at most 2,000 characters.
    pub last_reply: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PeerRoute {
    Socket(PathBuf),
    ReadOnly(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Peer {
    pub session: PeerSession,
    pub route: PeerRoute,
}

impl Peer {
    pub(crate) fn roster_entry(&self) -> RosterEntry {
        let session = &self.session;
        RosterEntry {
            session_id: session.session_id.clone(),
            title: Some(session.title.clone()),
            cwd: session.cwd.clone(),
            is_worktree: false,
            session_kind: Some("external".to_owned()),
            model_id: Some(session.agent.clone()),
            yolo: false,
            activity: match session.activity {
                PeerActivity::Working => RosterActivity::Working,
                PeerActivity::Idle => RosterActivity::Idle,
                PeerActivity::NeedsInput => RosterActivity::NeedsInput,
            },
            last_turn_summary: session
                .last_reply
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map(str::to_owned),
            resident: true,
            last_change_unix_ms: session.changed_ms,
            origin: RosterOrigin {
                kind: PEER_ORIGIN.to_owned(),
                host: None,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Delivery {
    Steer,
    Queue,
}

/// `agent` names a session by its id, a unique start of it, or its exact title.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub(crate) enum Request {
    List,
    Read {
        agent: String,
    },
    Send {
        agent: String,
        text: String,
        delivery: Delivery,
    },
    Start {
        prompt: String,
        kind: Option<String>,
        folder: Option<String>,
    },
    Stop {
        agent: String,
    },
    Release {
        agent: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Call {
    /// The number of the `AgentId` that asks, in this window.
    pub caller: Option<usize>,
    /// Who asks, for people. Empty when an agent of this very window asks: the window knows its name.
    pub from: String,
    /// Typed by the user.
    pub from_user: bool,
    pub request: Request,
}

/// The receiver answers exactly once.
#[derive(Debug)]
pub(crate) struct Incoming {
    pub call: Call,
    pub reply: oneshot::Sender<Result<Value, String>>,
}

fn folder() -> PathBuf {
    xai_grok_shell::util::grok_home::grok_home().join("peers")
}

/// The socket of the window with process id `pid`. It exists only while that window runs.
pub(crate) fn window_socket(pid: u32) -> PathBuf {
    socket_in(&folder(), pid)
}

fn socket_in(folder: &Path, pid: u32) -> PathBuf {
    folder.join(format!("{pid}.sock"))
}

/// This window's announcement and socket. Both files go when it is dropped.
#[derive(Debug)]
pub(crate) struct PeerHost {
    pid: u32,
    file: PathBuf,
    socket: PathBuf,
    published: Option<Vec<PeerSession>>,
    listener: tokio::task::JoinHandle<()>,
}

impl PeerHost {
    /// Must run inside the tokio runtime.
    pub(crate) fn start() -> io::Result<(Self, mpsc::Receiver<Incoming>)> {
        Self::start_in(&folder(), std::process::id())
    }

    pub(super) fn start_in(
        folder: &Path,
        pid: u32,
    ) -> io::Result<(Self, mpsc::Receiver<Incoming>)> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
        let file = folder.join(format!("{pid}.json"));
        let socket = socket_in(folder, pid);
        remove(&file);
        remove(&socket);
        let listener = UnixListener::bind(&socket)?;
        if let Err(error) = fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)) {
            remove(&socket);
            return Err(error);
        }
        let (tx, rx) = mpsc::channel(WAITING_CALLS);
        let host = Self {
            pid,
            file,
            socket,
            published: None,
            listener: tokio::spawn(listen(listener, tx)),
        };
        Ok((host, rx))
    }

    /// Write the sessions down for the other windows, when something about them changed.
    pub(crate) fn publish(&mut self, sessions: Vec<PeerSession>) {
        if self
            .published
            .as_ref()
            .is_some_and(|old| same_sessions(old, &sessions))
        {
            return;
        }
        let file = json!({ "version": 1, "pid": self.pid, "sessions": &sessions });
        match write_private(&self.file, file.to_string().as_bytes()) {
            Ok(()) => self.published = Some(sessions),
            Err(error) => tracing::debug!(%error, "could not announce the sessions of this window"),
        }
    }
}

impl Drop for PeerHost {
    fn drop(&mut self) {
        self.listener.abort();
        remove(&self.file);
        remove(&self.socket);
    }
}

fn same_sessions(old: &[PeerSession], new: &[PeerSession]) -> bool {
    old.len() == new.len()
        && old.iter().zip(new).all(|(old, new)| {
            old.changed_ms.abs_diff(new.changed_ms) < CHANGED_SLACK_MS
                && *new
                    == PeerSession {
                        changed_ms: new.changed_ms,
                        ..old.clone()
                    }
        })
}

fn remove(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::debug!(%error, "could not remove a file of a Grok window");
    }
}

/// Write a file only its owner can read, in one step for whoever reads it meanwhile.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let written = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temporary)
        .and_then(|mut file| file.write_all(bytes))
        .and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        remove(&temporary);
    }
    written
}

async fn listen(listener: UnixListener, tx: mpsc::Sender<Incoming>) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(answer_connection(stream, tx.clone()));
            }
            Err(error) => {
                tracing::debug!(%error, "could not accept a call from another window");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

async fn answer_connection(mut stream: UnixStream, tx: mpsc::Sender<Incoming>) {
    let result = match timeout(READ_TIME, read_line(&mut stream, MAX_REQUEST)).await {
        Ok(Ok(Some(line))) if line.is_empty() => return,
        Ok(Ok(Some(line))) => hand_over(&line, &tx).await,
        Ok(Ok(None)) => Err("the message is too long".to_owned()),
        Ok(Err(error)) => {
            tracing::debug!(%error, "could not read a call from another window");
            return;
        }
        Err(_) => Err("the request did not arrive in time".to_owned()),
    };
    let answer = match result {
        Ok(value) => json!({ "ok": value }),
        Err(reason) => json!({ "error": reason }),
    };
    let line = format!("{answer}\n");
    if !matches!(
        timeout(READ_TIME, stream.write_all(line.as_bytes())).await,
        Ok(Ok(()))
    ) {
        tracing::debug!("a caller left before its answer");
    }
}

/// One line, without a limit on time. `None` when it is longer than `limit` bytes.
async fn read_line(stream: &mut UnixStream, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    BufReader::new(stream)
        .take(limit as u64 + 1)
        .read_until(b'\n', &mut line)
        .await?;
    Ok((line.len() <= limit).then_some(line))
}

async fn hand_over(line: &[u8], tx: &mpsc::Sender<Incoming>) -> Result<Value, String> {
    let call: Call = serde_json::from_slice(line).map_err(|_| {
        "that window runs another version of Grok, which does not know this request".to_owned()
    })?;
    let (reply, answer) = oneshot::channel();
    tx.try_send(Incoming { call, reply })
        .map_err(|_| BUSY.to_owned())?;
    match timeout(ANSWER_TIME, answer).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err("that window gave no answer".to_owned()),
        Err(_) => Err(UNKNOWN_OUTCOME.to_owned()),
    }
}

/// Ask the window behind `socket`. The call is sent once, whatever happens.
pub(crate) async fn call(socket: PathBuf, call: Call) -> Result<Value, String> {
    match timeout(CALL_TIME, exchange(&socket, &call)).await {
        Ok(result) => result,
        Err(_) => Err(UNKNOWN_OUTCOME.to_owned()),
    }
}

async fn exchange(socket: &Path, call: &Call) -> Result<Value, String> {
    let mut line =
        serde_json::to_vec(call).map_err(|_| "the request could not be written".to_owned())?;
    line.push(b'\n');
    if line.len() > MAX_REQUEST {
        return Err("the message is too long".to_owned());
    }
    let lost = || {
        "that window closed before it answered, so it is not known whether the message arrived"
            .to_owned()
    };
    let mut stream = UnixStream::connect(socket)
        .await
        .map_err(|_| "that window has closed".to_owned())?;
    stream.write_all(&line).await.map_err(|_| lost())?;
    let answer = read_line(&mut stream, MAX_ANSWER)
        .await
        .map_err(|_| lost())?
        .ok_or_else(|| "the answer of that window is too long".to_owned())?;
    if answer.is_empty() {
        return Err(lost());
    }
    let unreadable = || "the answer of that window cannot be read".to_owned();
    let mut answer: Value = serde_json::from_slice(&answer).map_err(|_| unreadable())?;
    if let Some(reason) = answer.get("error").and_then(Value::as_str) {
        return Err(reason.to_owned());
    }
    answer
        .get_mut("ok")
        .map(Value::take)
        .ok_or_else(unreadable)
}

#[derive(Deserialize)]
struct Announcement {
    /// Read one by one, so that a session only a newer build understands does not hide the others.
    #[serde(default)]
    sessions: Vec<Value>,
}

/// Every agent that runs outside this window. Reads files: call it off the event loop.
pub(crate) fn scan() -> Vec<Peer> {
    let (mut peers, announced) = scan_windows(&folder(), std::process::id());
    if let Some(home) = xai_dirs::home_dir() {
        peers.extend(scan_claude(&home.join(".claude"), announced));
    }
    peers
}

/// The sessions of the other windows, and the ids that any window announces, this one included.
fn scan_windows(folder: &Path, own: u32) -> (Vec<Peer>, BTreeSet<String>) {
    let mut peers = Vec::new();
    let mut announced = BTreeSet::new();
    for path in json_files(folder) {
        let Some(pid) = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| stem.parse::<u32>().ok())
        else {
            continue;
        };
        if !running(pid) {
            remove(&path);
            remove(&socket_in(folder, pid));
            continue;
        }
        let Some(file) = read_json::<Announcement>(&path) else {
            continue;
        };
        for session in file.sessions {
            let Ok(session) = serde_json::from_value::<PeerSession>(session) else {
                continue;
            };
            if announced.insert(session.session_id.clone()) && pid != own {
                peers.push(Peer {
                    session,
                    route: PeerRoute::Socket(socket_in(folder, pid)),
                });
            }
        }
    }
    (peers, announced)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeSession {
    pid: u32,
    session_id: String,
    cwd: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    updated_at: i64,
}

/// Claude sessions in plain terminals. Only the `.json` files are opened; the `.key` files beside them are secrets.
fn scan_claude(claude: &Path, mut announced: BTreeSet<String>) -> Vec<Peer> {
    let mut sessions: Vec<ClaudeSession> = json_files(&claude.join("sessions"))
        .iter()
        .filter_map(|path| read_json(path))
        .collect();
    // A resumed session can have a file of an earlier process too; the newest one counts.
    sessions.sort_by_key(|session| std::cmp::Reverse(session.updated_at));
    sessions
        .into_iter()
        .filter(|session| running(session.pid) && announced.insert(session.session_id.clone()))
        .map(|session| {
            let title = session
                .name
                .map(|name| name.trim().to_owned())
                .filter(|name| !name.is_empty())
                .or_else(|| {
                    Path::new(&session.cwd)
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                })
                .unwrap_or_else(|| session.cwd.clone());
            let last_reply =
                transcript(claude, &session.cwd, &session.session_id).unwrap_or_default();
            Peer {
                session: PeerSession {
                    session_id: session.session_id,
                    title,
                    cwd: session.cwd,
                    agent: "Claude".to_owned(),
                    activity: if session.status.as_deref() == Some("busy") {
                        PeerActivity::Working
                    } else {
                        PeerActivity::Idle
                    },
                    changed_ms: session.updated_at,
                    last_reply,
                },
                route: PeerRoute::ReadOnly(READ_ONLY_CLAUDE),
            }
        })
        .collect()
}

/// Role of a parsed message in an external Claude Code JSONL transcript.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TranscriptRole {
    User,
    Assistant,
}

/// One readable user or assistant message from an external Claude Code JSONL transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranscriptMessage {
    pub role: TranscriptRole,
    pub text: String,
}

fn claude_transcript_path(claude: &Path, cwd: &str, session_id: &str) -> Option<PathBuf> {
    // The id becomes part of a path.
    if !session_id
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    {
        return None;
    }
    let project: String = cwd
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect();
    Some(
        claude
            .join("projects")
            .join(project)
            .join(format!("{session_id}.jsonl")),
    )
}

/// Load the recent conversation turns of an external Claude Code session from `~/.claude/projects/.../<id>.jsonl`.
pub(crate) fn claude_transcript_messages(cwd: &str, session_id: &str) -> Vec<TranscriptMessage> {
    let Some(home) = xai_dirs::home_dir() else {
        return Vec::new();
    };
    claude_transcript_messages_in(&home.join(".claude"), cwd, session_id)
}

fn claude_transcript_messages_in(
    claude: &Path,
    cwd: &str,
    session_id: &str,
) -> Vec<TranscriptMessage> {
    let Some(path) = claude_transcript_path(claude, cwd, session_id) else {
        return Vec::new();
    };
    let Ok(mut file) = fs::File::open(path) else {
        return Vec::new();
    };
    let Ok(len) = file.metadata().map(|m| m.len()) else {
        return Vec::new();
    };
    let start = len.saturating_sub(FULL_TRANSCRIPT_TAIL);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if file
        .take(FULL_TRANSCRIPT_TAIL)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let text = if start > 0 {
        match text.split_once('\n') {
            Some((_, rest)) => rest,
            None => return Vec::new(),
        }
    } else {
        &text
    };
    let mut messages: Vec<TranscriptMessage> = Vec::new();
    for line in text.lines() {
        let Some(msg) = transcript_line(line) else {
            continue;
        };
        if let Some(last) = messages.last_mut()
            && last.role == msg.role
            && msg.role == TranscriptRole::Assistant
        {
            last.text.push_str("\n\n");
            last.text.push_str(&msg.text);
        } else {
            messages.push(msg);
        }
    }
    if messages.len() > FULL_TRANSCRIPT_MAX_MESSAGES {
        let drop_count = messages.len() - FULL_TRANSCRIPT_MAX_MESSAGES;
        messages.drain(..drop_count);
    }
    messages
}

fn transcript_line(line: &str) -> Option<TranscriptMessage> {
    let entry: Value = serde_json::from_str(line).ok()?;
    if entry.get("isMeta").and_then(Value::as_bool) == Some(true)
        || entry.get("isSidechain").and_then(Value::as_bool) == Some(true)
    {
        return None;
    }
    let kind = entry.get("type").and_then(Value::as_str)?;
    match kind {
        "user" => {
            let content = entry.pointer("/message/content")?;
            let text = match content {
                Value::String(s) => s.trim().to_owned(),
                Value::Array(blocks) => blocks
                    .iter()
                    .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|b| b.get("text").and_then(Value::as_str))
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => return None,
            };
            if text.is_empty()
                || text.starts_with("<local-command-")
                || text.starts_with("<command-name>")
            {
                return None;
            }
            Some(TranscriptMessage {
                role: TranscriptRole::User,
                text,
            })
        }
        "assistant" => {
            let text = entry
                .pointer("/message/content")?
                .as_array()?
                .iter()
                .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            if text.is_empty() {
                return None;
            }
            Some(TranscriptMessage {
                role: TranscriptRole::Assistant,
                text,
            })
        }
        _ => None,
    }
}

/// The newest message a Claude session wrote, from the end of its transcript.
fn transcript(claude: &Path, cwd: &str, session_id: &str) -> Option<String> {
    let path = claude_transcript_path(claude, cwd, session_id)?;
    let mut file = fs::File::open(path).ok()?;
    let start = file.metadata().ok()?.len().saturating_sub(TRANSCRIPT_TAIL);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(TRANSCRIPT_TAIL).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let text = if start > 0 {
        text.split_once('\n')?.1
    } else {
        &text
    };
    text.lines()
        .rev()
        .filter(|line| line.contains("\"assistant\""))
        .find_map(assistant_text)
}

/// The text of one transcript line, when it is a message of the agent that has any.
fn assistant_text(line: &str) -> Option<String> {
    let line: Value = serde_json::from_str(line).ok()?;
    if line.get("type").and_then(Value::as_str) != Some("assistant") {
        return None;
    }
    let text = line
        .pointer("/message/content")?
        .as_array()?
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    let text = tail(&text, MAX_REPLY_CHARS);
    (!text.is_empty()).then_some(text)
}

/// The last `max` characters of `text`.
pub(crate) fn tail(text: &str, max: usize) -> String {
    let text = text.trim();
    match text.char_indices().rev().nth(max.saturating_sub(1)) {
        Some((at, _)) => text[at..].to_owned(),
        None => text.to_owned(),
    }
}

fn json_files(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "json"))
        .collect();
    paths.sort();
    paths
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    if fs::metadata(path).ok()?.len() > MAX_FILE {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn running(pid: u32) -> bool {
    // 0 and negative numbers would name process groups.
    let Some(pid) = i32::try_from(pid).ok().filter(|pid| *pid > 0) else {
        return false;
    };
    !matches!(
        nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None),
        Err(nix::errno::Errno::ESRCH)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let next = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("gp{}-{next}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn session(id: &str) -> PeerSession {
        PeerSession {
            session_id: id.to_owned(),
            title: "Fix the parser".to_owned(),
            cwd: "/work".to_owned(),
            agent: "Claude".to_owned(),
            activity: PeerActivity::Working,
            changed_ms: 10_000,
            last_reply: "\nFirst line\nSecond".to_owned(),
        }
    }

    fn read_call() -> Call {
        Call {
            caller: None,
            from: "Tester".to_owned(),
            from_user: false,
            request: Request::Read {
                agent: "a".to_owned(),
            },
        }
    }

    #[tokio::test]
    async fn an_announced_session_is_found_until_its_window_goes() {
        let folder = Folder::new();
        let pid = std::process::id();
        let (mut host, _rx) = PeerHost::start_in(&folder.0, pid).unwrap();
        host.publish(vec![session("one")]);

        let (peers, _) = scan_windows(&folder.0, 0);
        assert_eq!(peers.len(), 1);
        assert_eq!(peers[0].session, session("one"));
        assert_eq!(
            peers[0].route,
            PeerRoute::Socket(socket_in(&folder.0, pid))
        );
        let row = peers[0].roster_entry();
        assert_eq!(row.origin.kind, PEER_ORIGIN);
        assert_eq!(row.last_turn_summary.as_deref(), Some("First line"));

        let (own, announced) = scan_windows(&folder.0, pid);
        assert!(own.is_empty());
        assert!(announced.contains("one"));

        drop(host);
        assert!(scan_windows(&folder.0, 0).0.is_empty());
        assert!(!socket_in(&folder.0, pid).exists());
    }

    #[test]
    fn a_small_move_in_time_is_no_change() {
        let old = [session("one")];
        let mut new = [session("one")];
        new[0].changed_ms += 4_999;
        assert!(same_sessions(&old, &new));
        new[0].changed_ms += 1;
        assert!(!same_sessions(&old, &new));
        let mut new = [session("one")];
        new[0].title.push('!');
        assert!(!same_sessions(&old, &new));
    }

    #[tokio::test]
    async fn a_call_is_answered_and_a_refusal_keeps_its_reason() {
        let folder = Folder::new();
        let pid = std::process::id();
        let (host, mut rx) = PeerHost::start_in(&folder.0, pid).unwrap();
        tokio::spawn(async move {
            while let Some(Incoming { call, reply }) = rx.recv().await {
                let answer = match call.request {
                    Request::Read { agent } => Ok(json!({ "agent": agent, "from": call.from })),
                    _ => Err("not today".to_owned()),
                };
                let _ = reply.send(answer);
            }
        });
        let socket = socket_in(&folder.0, pid);
        assert_eq!(
            call(socket.clone(), read_call()).await,
            Ok(json!({ "agent": "a", "from": "Tester" }))
        );
        let refused = Call {
            request: Request::List,
            ..read_call()
        };
        assert_eq!(
            call(socket.clone(), refused).await,
            Err("not today".to_owned())
        );
        drop(host);
        assert_eq!(
            call(socket, read_call()).await,
            Err("that window has closed".to_owned())
        );
    }

    #[tokio::test]
    async fn unknown_requests_and_a_full_window_are_errors() {
        let (tx, _rx) = mpsc::channel(1);
        let unknown = br#"{"caller":null,"from":"x","from_user":false,"request":{"op":"dance"}}"#;
        assert!(hand_over(unknown, &tx).await.is_err());

        let (reply, _answer) = oneshot::channel();
        tx.try_send(Incoming {
            call: read_call(),
            reply,
        })
        .unwrap();
        // A field this build does not know is ignored.
        let newer = br#"{"caller":null,"from":"x","from_user":false,"new":1,"request":{"op":"list"}}"#;
        assert_eq!(hand_over(newer, &tx).await, Err(BUSY.to_owned()));
    }

    #[test]
    fn the_files_of_a_dead_window_go() {
        let folder = Folder::new();
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        let file = folder.0.join(format!("{pid}.json"));
        fs::write(&file, "{}").unwrap();
        fs::write(socket_in(&folder.0, pid), "").unwrap();
        assert!(scan_windows(&folder.0, 0).0.is_empty());
        assert!(!file.exists());
        assert!(!socket_in(&folder.0, pid).exists());
    }

    #[test]
    fn a_plain_claude_is_listed_with_its_last_reply() {
        let folder = Folder::new();
        fs::create_dir_all(folder.0.join("sessions")).unwrap();
        fs::create_dir_all(folder.0.join("projects/-work-my-app")).unwrap();
        let pid = std::process::id();
        fs::write(
            folder.0.join("sessions/1.json"),
            json!({ "pid": pid, "sessionId": "abc-1", "cwd": "/work/my.app", "status": "busy", "updatedAt": 7 })
                .to_string(),
        )
        .unwrap();
        fs::write(
            folder.0.join("projects/-work-my-app/abc-1.jsonl"),
            concat!(
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"All done"}]}}"#,
                "\n",
                r#"{"type":"user","message":{"content":"thanks, assistant"}}"#,
                "\n",
            ),
        )
        .unwrap();
        let peers = scan_claude(&folder.0, BTreeSet::new());
        assert_eq!(peers.len(), 1);
        assert_eq!(peers[0].session.title, "my.app");
        assert_eq!(peers[0].session.activity, PeerActivity::Working);
        assert_eq!(peers[0].session.last_reply, "All done");
        assert_eq!(peers[0].route, PeerRoute::ReadOnly(READ_ONLY_CLAUDE));

        let announced = BTreeSet::from(["abc-1".to_owned()]);
        assert!(scan_claude(&folder.0, announced).is_empty());
    }

    #[test]
    fn the_tail_is_cut_between_characters() {
        assert_eq!(tail("  añb→c ", 3), "b→c");
        assert_eq!(tail("ab", 3), "ab");
        assert_eq!(tail("", 3), "");
    }

    #[test]
    fn claude_transcript_messages_loads_multi_turn_and_skips_tool_results() {
        let folder = Folder::new();
        fs::create_dir_all(folder.0.join("projects/-work-my-app")).unwrap();
        fs::write(
            folder.0.join("projects/-work-my-app/abc-2.jsonl"),
            concat!(
                r#"{"type":"user","message":{"content":"First question"}}"#,
                "\n",
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"First answer"}]}}"#,
                "\n",
                r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]}}"#,
                "\n",
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Continued answer"}]}}"#,
                "\n",
                r#"{"type":"user","isMeta":true,"message":{"content":"meta noise"}}"#,
                "\n",
                r#"{"type":"user","message":{"content":[{"type":"text","text":"Follow-up"}]}}"#,
                "\n",
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Final reply"}]}}"#,
                "\n",
            ),
        )
        .unwrap();
        let msgs = claude_transcript_messages_in(&folder.0, "/work/my.app", "abc-2");
        assert_eq!(
            msgs,
            vec![
                TranscriptMessage {
                    role: TranscriptRole::User,
                    text: "First question".to_owned(),
                },
                TranscriptMessage {
                    role: TranscriptRole::Assistant,
                    text: "First answer\n\nContinued answer".to_owned(),
                },
                TranscriptMessage {
                    role: TranscriptRole::User,
                    text: "Follow-up".to_owned(),
                },
                TranscriptMessage {
                    role: TranscriptRole::Assistant,
                    text: "Final reply".to_owned(),
                },
            ]
        );
    }
}
