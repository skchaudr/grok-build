#[cfg(any(unix, test))]
use std::collections::HashSet;
#[cfg(any(unix, test))]
use std::ffi::OsStr;
#[cfg(unix)]
use std::io::BufReader;
#[cfg(any(unix, test))]
use std::io::{self, BufRead, Write};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(any(unix, test))]
use std::path::PathBuf;
#[cfg(any(unix, test))]
use std::time::{Duration, Instant};

#[cfg(any(unix, test))]
use serde_json::{Value, json};

#[cfg(any(unix, test))]
const EXPECTED_PROTOCOL_NAME: &str = "prime-agent.daemon";
#[cfg(any(unix, test))]
const CLIENT_ID: &str = "grok-prime-activity";
#[cfg(any(unix, test))]
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;
#[cfg(any(unix, test))]
const MAX_FRAMES_PER_CALL: usize = 64;
#[cfg(any(unix, test))]
const IO_TIMEOUT: Duration = Duration::from_millis(450);
#[cfg(any(unix, test))]
const CYCLE_BUDGET: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PrimeActivity {
    pub(crate) subagents: Option<usize>,
    pub(crate) heartbeats: Option<(usize, usize)>,
    pub(crate) factory: Option<(usize, usize)>,
}

impl PrimeActivity {
    #[cfg(unix)]
    pub(crate) fn fetch(session_id: &str) -> Self {
        let session_id = session_id.trim();
        if session_id.is_empty() {
            return Self::default();
        }

        let deadline = Instant::now() + CYCLE_BUDGET;
        let candidates = resolve_socket_paths_from_env();
        for path in candidates {
            if Instant::now() >= deadline {
                break;
            }
            if let Ok(stream) = UnixStream::connect(&path) {
                return fetch_from_stream(stream, session_id, deadline);
            }
        }

        Self::default()
    }

    #[cfg(not(unix))]
    pub(crate) fn fetch(_session_id: &str) -> Self {
        Self::default()
    }

    pub(crate) fn footer(&self) -> String {
        let subagents = match self.subagents {
            Some(count) => {
                let label = if count == 1 { "subagent" } else { "subagents" };
                format!("◆ {count} {label}")
            }
            None => "◆ - subagents".to_string(),
        };

        let heartbeats = match self.heartbeats {
            Some((total, paused)) => {
                let label = if total == 1 {
                    "heartbeat"
                } else {
                    "heartbeats"
                };
                if paused > 0 {
                    format!("◷ {total} {label} ({paused} paused)")
                } else {
                    format!("◷ {total} {label}")
                }
            }
            None => "◷ - heartbeats".to_string(),
        };

        let factory = match self.factory {
            Some((running, paused)) => {
                if paused > 0 {
                    format!("⚙ {running} factory ({paused} paused)")
                } else {
                    format!("⚙ {running} factory")
                }
            }
            None => "⚙ - factory".to_string(),
        };

        format!("{subagents} · {heartbeats} · {factory}")
    }
}

#[cfg(unix)]
pub(crate) fn cancel_subagent(parent_session_id: &str, child_id: &str) -> bool {
    let deadline = Instant::now() + CYCLE_BUDGET;
    for path in resolve_socket_paths_from_env() {
        if let Ok(stream) = UnixStream::connect(path) {
            return cancel_from_stream(stream, parent_session_id, child_id, deadline);
        }
    }
    false
}

#[cfg(unix)]
fn cancel_from_stream(
    stream: UnixStream,
    parent_session_id: &str,
    child_id: &str,
    deadline: Instant,
) -> bool {
    let Ok(writer) = stream.try_clone() else {
        return false;
    };
    let mut reader = BufReader::new(stream);
    let mut writer = writer;
    if !apply_io_timeouts(&writer, deadline) {
        return false;
    }
    let Some(protocol) = read_daemon_hello(&mut reader, deadline) else {
        return false;
    };
    let list = send_command_and_read_response(
        &mut reader,
        &mut writer,
        "list",
        &protocol,
        json!({ "type": "list" }),
        deadline,
    );
    let active = list
        .as_ref()
        .map(|data| resolve_session_scope(data, parent_session_id).active_session_id)
        .unwrap_or_else(|| parent_session_id.to_owned());
    let Some(reply) = send_command_and_read_response(
        &mut reader,
        &mut writer,
        "cancel",
        &protocol,
        json!({
            "type": "cancel_rlm_child",
            "activeSessionId": active,
            "childId": child_id,
        }),
        deadline,
    ) else {
        return false;
    };
    // A `success: true` envelope is not consent: the daemon can decline the
    // cancel (`data.cancelled == false`), which must not read as success.
    reply
        .get("cancelled")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

#[cfg(not(unix))]
pub(crate) fn cancel_subagent(_parent_session_id: &str, _child_id: &str) -> bool {
    false
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PrimeTranscriptRow {
    User(String),
    Assistant(String),
    Tool(String),
}

#[cfg(unix)]
fn fetch_child_transcript(
    parent_session_id: &str,
    child_id: &str,
) -> Option<Vec<PrimeTranscriptRow>> {
    let deadline = Instant::now() + CYCLE_BUDGET;
    for path in resolve_socket_paths_from_env() {
        if let Ok(stream) = UnixStream::connect(path) {
            return fetch_transcript_from_stream(stream, parent_session_id, child_id, deadline);
        }
    }
    None
}

#[cfg(unix)]
fn fetch_transcript_from_stream(
    stream: UnixStream,
    parent_session_id: &str,
    child_id: &str,
    deadline: Instant,
) -> Option<Vec<PrimeTranscriptRow>> {
    let Ok(writer) = stream.try_clone() else {
        return None;
    };
    let mut reader = BufReader::new(stream);
    let mut writer = writer;
    if !apply_io_timeouts(&writer, deadline) {
        return None;
    }
    let Some(protocol) = read_daemon_hello(&mut reader, deadline) else {
        return None;
    };
    let mut next_id = 0;
    let mut call = |command| {
        next_id += 1;
        send_command_and_read_response(
            &mut reader,
            &mut writer,
            &next_id.to_string(),
            &protocol,
            command,
            deadline,
        )
    };
    let listing = call(json!({ "type": "list" }))?;
    let parent = resolve_session_scope(&listing, parent_session_id).active_session_id;
    let children = call(json!({ "type": "get_rlm_children", "activeSessionId": parent }))?;
    let child = children
        .get("children")?
        .as_array()?
        .iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(child_id))?;
    // Running children keep an active session the daemon can serve directly.
    if let Some(active) = child.get("activeSessionId").and_then(Value::as_str) {
        if let Some(messages) = call(json!({ "type": "get_messages", "activeSessionId": active }))
            && let Some(rows) = messages
                .get("messages")
                .and_then(Value::as_array)
                .map(|rows| rows.iter().flat_map(prime_transcript_rows).collect::<Vec<_>>())
            && !rows.is_empty()
        {
            return Some(rows);
        }
    }
    // Finished children have no active session, but the roster row carries their
    // `sessionDir`: read the session log from disk instead.
    child
        .get("sessionDir")
        .and_then(Value::as_str)
        .and_then(transcript_rows_from_session_dir)
}

/// Read a finished child's transcript from its session directory: the newest session
/// `*.jsonl` (side logs like `semantic-edges.jsonl` are not session transcripts).
#[cfg(unix)]
fn transcript_rows_from_session_dir(dir: &str) -> Option<Vec<PrimeTranscriptRow>> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return None;
    };
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().and_then(|ext| ext.to_str()) == Some("jsonl")
                && path.file_name().and_then(|name| name.to_str())
                    != Some("semantic-edges.jsonl")
        })
        .filter_map(|path| {
            let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
            Some((modified, path))
        })
        .collect();
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates
        .into_iter()
        .find_map(|(_, path)| {
            let rows = transcript_rows_from_session_log(&path);
            (!rows.is_empty()).then_some(rows)
        })
}

/// Session-log lines are events, not bare messages: `message` events nest the chat message
/// (the same role/content shape the daemon's `get_messages` serves) and `custom_message`
/// events carry a string payload, which the daemon path surfaces as `role: "custom"`.
#[cfg(unix)]
fn transcript_rows_from_session_log(path: &std::path::Path) -> Vec<PrimeTranscriptRow> {
    let Ok(contents) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for line in contents.lines() {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        match event.get("type").and_then(Value::as_str) {
            Some("message") => {
                if let Some(message) = event.get("message") {
                    rows.extend(prime_transcript_rows(message));
                }
            }
            Some("custom_message") => {
                if let Some(content) = event.get("content").cloned() {
                    rows.extend(prime_transcript_rows(&json!({
                        "role": "custom",
                        "content": content,
                    })));
                }
            }
            _ => {}
        }
    }
    rows
}

#[cfg(not(unix))]
fn fetch_child_transcript(
    _parent_session_id: &str,
    _child_id: &str,
) -> Option<Vec<PrimeTranscriptRow>> {
    None
}

fn prime_transcript_rows(message: &Value) -> Vec<PrimeTranscriptRow> {
    let role = message
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let content = message.get("content");
    let mut rows = Vec::new();
    if matches!(role, "user" | "custom") {
        if let Some(text) = prime_content_text(content) {
            rows.push(PrimeTranscriptRow::User(text));
        }
        return rows;
    }
    if role == "assistant" {
        if let Some(items) = content.and_then(Value::as_array) {
            for item in items {
                match item.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(text) = item
                            .get("text")
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                        {
                            rows.push(PrimeTranscriptRow::Assistant(text.to_owned()));
                        }
                    }
                    Some("toolCall") => {
                        let name = item.get("name").and_then(Value::as_str).unwrap_or("tool");
                        let args = item.get("arguments").cloned().unwrap_or(Value::Null);
                        let source = args
                            .get("code")
                            .or_else(|| args.get("command"))
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                            .unwrap_or_else(|| args.to_string());
                        let preview: String = source
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .chars()
                            .take(240)
                            .collect();
                        rows.push(PrimeTranscriptRow::Tool(format!("{name} · {preview}")));
                    }
                    _ => {}
                }
            }
        } else if let Some(text) = prime_content_text(content) {
            rows.push(PrimeTranscriptRow::Assistant(text));
        }
    } else if role == "toolResult" {
        if let Some(text) = prime_content_text(content).filter(|s| !s.trim().is_empty()) {
            let preview: String = text.chars().take(4000).collect();
            rows.push(PrimeTranscriptRow::Tool(format!("Result · {preview}")));
        }
    }
    rows
}

fn prime_content_text(content: Option<&Value>) -> Option<String> {
    match content? {
        Value::String(text) if !text.trim().is_empty() => Some(text.clone()),
        Value::Array(items) => {
            let text = items
                .iter()
                .filter_map(|item| {
                    (item.get("type").and_then(Value::as_str) == Some("text"))
                        .then(|| item.get("text")?.as_str())
                        .flatten()
                })
                .collect::<Vec<_>>()
                .join(
                    "
",
                );
            (!text.trim().is_empty()).then_some(text)
        }
        _ => None,
    }
}

#[derive(Default)]
pub(crate) struct PrimeTranscriptLoader {
    receivers: std::collections::HashMap<
        String,
        std::sync::mpsc::Receiver<(String, Option<Vec<PrimeTranscriptRow>>)>,
    >,
}

impl PrimeTranscriptLoader {
    fn request(
        &mut self,
        child: String,
        fetch: impl FnOnce() -> Option<Vec<PrimeTranscriptRow>> + Send + 'static,
    ) {
        if self.receivers.contains_key(&child) {
            return;
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        self.receivers.insert(child.clone(), receiver);
        std::thread::spawn(move || {
            let _ = sender.send((child, fetch()));
        });
    }

    fn poll(&mut self) -> Option<(String, Option<Vec<PrimeTranscriptRow>>)> {
        for child in self.receivers.keys().cloned().collect::<Vec<_>>() {
            let result = self.receivers.get(&child)?.try_recv();
            match result {
                Ok((child, rows)) => {
                    self.receivers.remove(&child);
                    return Some((child, rows));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.receivers.remove(&child);
                    return Some((child, None));
                }
            }
        }
        None
    }

    pub(crate) fn in_flight(&self) -> bool {
        !self.receivers.is_empty()
    }
}

pub(crate) struct PrimeActivityPoller {
    current: PrimeActivity,
    receiver: Option<std::sync::mpsc::Receiver<(u32, String, PrimeActivity)>>,
    key: Option<(u32, String)>,
    next_fetch: Option<std::time::Instant>,
}

impl Default for PrimeActivityPoller {
    fn default() -> Self {
        Self {
            current: PrimeActivity::default(),
            receiver: None,
            key: None,
            next_fetch: None,
        }
    }
}

impl PrimeActivityPoller {
    pub(crate) fn needs_tick(&self) -> bool {
        self.key.is_some()
    }

    pub(crate) fn footer(&self) -> String {
        self.current.footer()
    }

    pub(crate) fn tick(&mut self, prime: bool, session_id: Option<&str>, epoch: u32) -> bool {
        let Some(session_id) = session_id.filter(|_| prime).map(str::to_owned) else {
            let changed = self.key.is_some();
            self.key = None;
            self.receiver = None;
            self.next_fetch = None;
            self.current = PrimeActivity::default();
            return changed;
        };
        let key = (epoch, session_id.clone());
        if self.key.as_ref() != Some(&key) {
            self.key = Some(key);
            self.receiver = None;
            self.next_fetch = Some(std::time::Instant::now());
            self.current = PrimeActivity::default();
        }
        let mut changed = false;
        if let Some(receiver) = &self.receiver {
            match receiver.try_recv() {
                Ok((reply_epoch, reply_session, activity)) => {
                    self.receiver = None;
                    self.next_fetch =
                        Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
                    if self.key.as_ref() == Some(&(reply_epoch, reply_session)) {
                        changed = self.current != activity;
                        self.current = activity;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.receiver = None;
                    self.next_fetch =
                        Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
                }
            }
        }
        if self.receiver.is_none()
            && self
                .next_fetch
                .is_some_and(|at| std::time::Instant::now() >= at)
        {
            let (sender, receiver) = std::sync::mpsc::channel();
            self.receiver = Some(receiver);
            self.next_fetch = None;
            std::thread::spawn(move || {
                let activity = PrimeActivity::fetch(&session_id);
                let _ = sender.send((epoch, session_id, activity));
            });
        }
        changed
    }
}

impl super::AgentView {
    pub(crate) fn tick_prime_activity(&mut self) -> bool {
        let prime = self.is_prime_hosted();
        let session_id = self.session.session_id.as_ref().map(ToString::to_string);
        let mut changed =
            self.prime_activity
                .tick(prime, session_id.as_deref(), self.session_binding_epoch);
        if let Some((child_id, rows)) = self.prime_transcripts.poll()
            && let Some(child) = self.subagent_views.get_mut(&child_id)
        {
            match rows {
                Some(rows) if !rows.is_empty() => {
                    child.scrollback.clear();
                    for row in rows {
                        use crate::scrollback::block::RenderBlock;
                        match row {
                            PrimeTranscriptRow::User(text) => {
                                child.scrollback.push_block(RenderBlock::user_prompt(text));
                            }
                            PrimeTranscriptRow::Assistant(text) => {
                                child
                                    .scrollback
                                    .push_block(RenderBlock::agent_message(text));
                            }
                            PrimeTranscriptRow::Tool(text) => {
                                child.scrollback.push_block(RenderBlock::system(text));
                            }
                        }
                    }
                }
                // A failed or empty fetch must never destroy a good snapshot: keep
                // whatever the child already shows.
                _ if !child.scrollback.is_empty() => {}
                _ => {
                    child
                        .scrollback
                        .push_block(crate::scrollback::block::RenderBlock::system(
                            "Prime child transcript is empty or unavailable",
                        ));
                }
            }
            changed = true;
        }
        changed
    }

    pub(crate) fn request_prime_transcript(&mut self, child_id: &str) {
        if !self.is_prime_hosted() {
            return;
        }
        let Some(parent) = self.session.session_id.as_ref().map(ToString::to_string) else {
            return;
        };
        let child = child_id.to_owned();
        self.prime_transcripts.request(child.clone(), move || {
            fetch_child_transcript(&parent, &child)
        });
    }
}

#[cfg(unix)]
fn resolve_socket_paths_from_env() -> Vec<PathBuf> {
    let explicit = std::env::var_os("PRIME_AGENT_DAEMON_SOCKET");
    let tmpdir = std::env::var_os("TMPDIR");
    let uid = std::env::var_os("HOME")
        .and_then(|home| std::fs::metadata(home).ok())
        .map(|metadata| metadata.uid());

    resolve_socket_candidates(explicit.as_deref(), tmpdir.as_deref(), uid)
}

#[cfg(any(unix, test))]
fn resolve_socket_candidates(
    explicit: Option<&OsStr>,
    tmpdir: Option<&OsStr>,
    uid: Option<u32>,
) -> Vec<PathBuf> {
    if let Some(raw_explicit) = explicit {
        let is_nonempty = raw_explicit
            .to_str()
            .map(|text| !text.trim().is_empty())
            .unwrap_or(!raw_explicit.is_empty());
        if is_nonempty {
            return vec![PathBuf::from(raw_explicit)];
        }
    }

    let Some(uid) = uid else {
        return Vec::new();
    };

    let dir_name = format!("prime-agent-rust-{uid}");
    let fallback = PathBuf::from("/tmp").join(&dir_name).join("daemon.sock");

    let primary_base = tmpdir
        .filter(|value| {
            value
                .to_str()
                .map(|text| !text.trim().is_empty())
                .unwrap_or(!value.is_empty())
        })
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));

    let primary = primary_base.join(&dir_name).join("daemon.sock");
    if primary == fallback {
        vec![primary]
    } else {
        vec![primary, fallback]
    }
}

#[cfg(unix)]
fn apply_io_timeouts(stream: &UnixStream, deadline: Instant) -> bool {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return false;
    }
    let timeout = remaining.min(IO_TIMEOUT);
    stream.set_read_timeout(Some(timeout)).is_ok()
        && stream.set_write_timeout(Some(timeout)).is_ok()
}

#[cfg(unix)]
fn fetch_from_stream(stream: UnixStream, session_id: &str, deadline: Instant) -> PrimeActivity {
    let Ok(writer) = stream.try_clone() else {
        return PrimeActivity::default();
    };
    let mut reader = BufReader::new(stream);
    let mut writer = writer;

    if !apply_io_timeouts(&writer, deadline) {
        return PrimeActivity::default();
    }

    let Some(protocol) = read_daemon_hello(&mut reader, deadline) else {
        return PrimeActivity::default();
    };

    let mut next_id: u64 = 1;
    let mut call = |command: Value| -> Option<Value> {
        if !apply_io_timeouts(&writer, deadline) {
            return None;
        }
        let request_id = next_id.to_string();
        next_id += 1;
        send_command_and_read_response(
            &mut reader,
            &mut writer,
            &request_id,
            &protocol,
            command,
            deadline,
        )
    };

    let scope = match call(json!({ "type": "list" })) {
        Some(data) => resolve_session_scope(&data, session_id),
        None => SessionScope {
            active_session_id: session_id.to_string(),
            durable_session_id: None,
        },
    };

    let (subagents, child_active_ids) = match call(json!({
        "type": "get_rlm_children",
        "activeSessionId": scope.active_session_id,
    })) {
        Some(data) => match parse_rlm_children(&data) {
            Some((running, children)) => (Some(running), children),
            None => (None, HashSet::new()),
        },
        None => (None, HashSet::new()),
    };

    let heartbeats = call(json!({ "type": "heartbeats_list" }))
        .and_then(|data| parse_heartbeats(&data, &scope, &child_active_ids));

    let factory = call(json!({
        "type": "factory_activity",
        "activeSessionId": scope.active_session_id,
        "action": "graph",
    }))
    .and_then(|data| parse_factory_runs(&data));

    PrimeActivity {
        subagents,
        heartbeats,
        factory,
    }
}

#[cfg(any(unix, test))]
fn read_bounded_line<R: BufRead>(reader: &mut R, max_bytes: usize) -> io::Result<Option<String>> {
    let mut buffer = Vec::new();
    loop {
        let available = match reader.fill_buf() {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };

        if available.is_empty() {
            if buffer.is_empty() {
                return Ok(None);
            }
            break;
        }

        if let Some(newline_pos) = available.iter().position(|byte| *byte == b'\n') {
            if buffer.len().saturating_add(newline_pos) > max_bytes {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "JSON line exceeds maximum size",
                ));
            }
            buffer.extend_from_slice(&available[..newline_pos]);
            reader.consume(newline_pos + 1);
            break;
        }

        if buffer.len().saturating_add(available.len()) > max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "JSON line exceeds maximum size",
            ));
        }
        buffer.extend_from_slice(available);
        let consumed = available.len();
        reader.consume(consumed);
    }

    if buffer.last() == Some(&b'\r') {
        buffer.pop();
    }

    String::from_utf8(buffer)
        .map(Some)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid UTF-8 in JSON line"))
}

#[cfg(any(unix, test))]
fn read_daemon_hello<R: BufRead>(reader: &mut R, deadline: Instant) -> Option<Value> {
    if Instant::now() >= deadline {
        return None;
    }

    let line = read_bounded_line(reader, MAX_LINE_BYTES).ok()??;
    let frame: Value = serde_json::from_str(&line).ok()?;
    extract_verified_protocol(&frame)
}

#[cfg(any(unix, test))]
fn extract_verified_protocol(frame: &Value) -> Option<Value> {
    if frame.get("type").and_then(Value::as_str) != Some("daemon_hello") {
        return None;
    }
    let protocol = frame.get("protocol")?;
    if !protocol.is_object() {
        return None;
    }
    if protocol.get("name").and_then(Value::as_str) != Some(EXPECTED_PROTOCOL_NAME) {
        return None;
    }
    Some(protocol.clone())
}

#[cfg(any(unix, test))]
fn build_command_envelope(request_id: &str, protocol: &Value, command: Value) -> Value {
    json!({
        "type": "command",
        "id": request_id,
        "clientId": CLIENT_ID,
        "protocol": protocol,
        "command": command,
    })
}

#[cfg(any(unix, test))]
fn send_command_and_read_response<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    request_id: &str,
    protocol: &Value,
    command: Value,
    deadline: Instant,
) -> Option<Value> {
    if Instant::now() >= deadline {
        return None;
    }

    let envelope = build_command_envelope(request_id, protocol, command);
    let mut payload = serde_json::to_string(&envelope).ok()?;
    payload.push('\n');
    writer.write_all(payload.as_bytes()).ok()?;
    writer.flush().ok()?;

    read_correlated_response(reader, request_id, deadline)
}

#[cfg(any(unix, test))]
fn read_correlated_response<R: BufRead>(
    reader: &mut R,
    request_id: &str,
    deadline: Instant,
) -> Option<Value> {
    for _ in 0..MAX_FRAMES_PER_CALL {
        if Instant::now() >= deadline {
            return None;
        }
        let line = read_bounded_line(reader, MAX_LINE_BYTES).ok()??;
        if line.trim().is_empty() {
            continue;
        }
        let frame: Value = serde_json::from_str(&line).ok()?;
        if frame.get("type").and_then(Value::as_str) != Some("response") {
            continue;
        }
        if frame.get("id").and_then(Value::as_str) != Some(request_id) {
            continue;
        }
        if frame.get("success").and_then(Value::as_bool) != Some(true) {
            return None;
        }
        return frame.get("data").cloned();
    }

    None
}

#[cfg(any(unix, test))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct SessionScope {
    active_session_id: String,
    durable_session_id: Option<String>,
}

#[cfg(any(unix, test))]
fn nonempty_str<'a>(object: &'a Value, key: &str) -> Option<&'a str> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

#[cfg(any(unix, test))]
fn resolve_session_scope(data: &Value, input_session_id: &str) -> SessionScope {
    let Some(sessions) = data.get("sessions").and_then(Value::as_array) else {
        return SessionScope {
            active_session_id: input_session_id.to_string(),
            durable_session_id: None,
        };
    };

    for row in sessions {
        if nonempty_str(row, "activeSessionId") == Some(input_session_id) {
            return SessionScope {
                active_session_id: input_session_id.to_string(),
                durable_session_id: nonempty_str(row, "sessionId").map(str::to_owned),
            };
        }
    }

    for row in sessions {
        if nonempty_str(row, "sessionId") == Some(input_session_id) {
            let active = nonempty_str(row, "activeSessionId")
                .unwrap_or(input_session_id)
                .to_string();
            return SessionScope {
                active_session_id: active,
                durable_session_id: Some(input_session_id.to_string()),
            };
        }
    }

    SessionScope {
        active_session_id: input_session_id.to_string(),
        durable_session_id: None,
    }
}

#[cfg(any(unix, test))]
fn parse_rlm_children(data: &Value) -> Option<(usize, HashSet<String>)> {
    let children = data.get("children")?.as_array()?;
    let mut running = 0usize;
    let mut child_active_ids = HashSet::new();

    for child in children {
        let Some(status) = child.get("status").and_then(Value::as_str) else {
            continue;
        };
        if status == "running" {
            running += 1;
        }
        if let Some(active_id) = nonempty_str(child, "activeSessionId") {
            child_active_ids.insert(active_id.to_string());
        }
    }

    Some((running, child_active_ids))
}

#[cfg(any(unix, test))]
fn parse_heartbeats(
    data: &Value,
    scope: &SessionScope,
    child_active_ids: &HashSet<String>,
) -> Option<(usize, usize)> {
    let rows = data.get("heartbeats")?.as_array()?;
    let mut total = 0usize;
    let mut paused = 0usize;

    for row in rows {
        let Some(job) = row.get("job").filter(|job| job.is_object()) else {
            continue;
        };

        let matches_durable = scope
            .durable_session_id
            .as_deref()
            .is_some_and(|durable| nonempty_str(job, "sessionId") == Some(durable));
        let matches_active = nonempty_str(job, "activeSessionId").is_some_and(|active_id| {
            active_id == scope.active_session_id || child_active_ids.contains(active_id)
        });

        if !matches_durable && !matches_active {
            continue;
        }

        let status = match job.get("status") {
            None | Some(Value::Null) => "active",
            Some(Value::String(value)) => value.as_str(),
            Some(_) => continue,
        };

        match status {
            "active" => {
                total += 1;
            }
            "paused" => {
                total += 1;
                paused += 1;
            }
            _ => {}
        }
    }

    Some((total, paused))
}

#[cfg(any(unix, test))]
fn parse_factory_runs(data: &Value) -> Option<(usize, usize)> {
    let runs = data.get("runs")?.as_array()?;
    let mut running = 0usize;
    let mut paused = 0usize;

    for run in runs {
        if !run.is_object() {
            continue;
        }

        let status = match run.get("state") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) => Some(value.as_str()),
            Some(_) => continue,
        };

        let usage_running = run
            .get("usage")
            .and_then(|usage| usage.get("running"))
            .and_then(Value::as_u64)
            .unwrap_or(0);

        if status == Some("paused") {
            paused += 1;
        } else if matches!(status, Some("running" | "stopping")) || usage_running > 0 {
            running += 1;
        }
    }

    Some((running, paused))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn transcript_loader_does_not_drop_a_second_request() {
        let mut loader = PrimeTranscriptLoader::default();
        let (tx_a, rx_a) = std::sync::mpsc::channel();
        let (tx_b, rx_b) = std::sync::mpsc::channel();
        loader.receivers.insert("a".into(), rx_a);
        loader.receivers.insert("b".into(), rx_b);
        tx_a.send((
            "a".into(),
            Some(vec![PrimeTranscriptRow::Assistant("A".into())]),
        ))
        .unwrap();
        tx_b.send((
            "b".into(),
            Some(vec![PrimeTranscriptRow::Assistant("B".into())]),
        ))
        .unwrap();
        let first = loader.poll().unwrap();
        let second = loader.poll().unwrap();
        let mut ids = [first.0, second.0];
        ids.sort();
        assert_eq!(ids, ["a", "b"]);
        assert!(!loader.in_flight());
    }

    #[test]
    fn footer_formats_example_empty_and_unknown() {
        let example = PrimeActivity {
            subagents: Some(2),
            heartbeats: Some((3, 1)),
            factory: Some((1, 0)),
        };
        assert_eq!(
            example.footer(),
            "◆ 2 subagents · ◷ 3 heartbeats (1 paused) · ⚙ 1 factory"
        );

        let empty = PrimeActivity {
            subagents: Some(0),
            heartbeats: Some((0, 0)),
            factory: Some((0, 0)),
        };
        assert_eq!(
            empty.footer(),
            "◆ 0 subagents · ◷ 0 heartbeats · ⚙ 0 factory"
        );

        let unknown = PrimeActivity::default();
        assert_eq!(
            unknown.footer(),
            "◆ - subagents · ◷ - heartbeats · ⚙ - factory"
        );

        let singular_and_paused = PrimeActivity {
            subagents: Some(1),
            heartbeats: Some((1, 1)),
            factory: Some((2, 1)),
        };
        assert_eq!(
            singular_and_paused.footer(),
            "◆ 1 subagent · ◷ 1 heartbeat (1 paused) · ⚙ 2 factory (1 paused)"
        );
    }

    #[test]
    fn scope_resolution_and_heartbeat_filtering() {
        let list_data = json!({
            "sessions": [
                { "sessionId": "dur-other", "activeSessionId": "act-other" },
                { "sessionId": "dur-1", "activeSessionId": "act-1" }
            ]
        });

        let scope = resolve_session_scope(&list_data, "act-1");
        assert_eq!(
            scope,
            SessionScope {
                active_session_id: "act-1".to_string(),
                durable_session_id: Some("dur-1".to_string()),
            }
        );

        let scope_by_durable = resolve_session_scope(&list_data, "dur-1");
        assert_eq!(
            scope_by_durable,
            SessionScope {
                active_session_id: "act-1".to_string(),
                durable_session_id: Some("dur-1".to_string()),
            }
        );

        let children_data = json!({
            "children": [
                { "status": "running", "activeSessionId": "child-1" },
                { "status": "completed", "activeSessionId": "child-2" },
                { "status": "error" }
            ]
        });
        let (running_children, child_ids) = parse_rlm_children(&children_data).unwrap();
        assert_eq!(running_children, 1);
        assert!(child_ids.contains("child-1"));
        assert!(child_ids.contains("child-2"));

        let heartbeats_data = json!({
            "heartbeats": [
                { "job": { "id": "hb-1", "sessionId": "dur-1", "status": "active" } },
                { "job": { "id": "hb-2", "activeSessionId": "act-1", "status": "paused" } },
                { "job": { "id": "hb-3", "activeSessionId": "child-2" } },
                { "job": { "id": "hb-4", "sessionId": "dur-1", "status": "stopped" } },
                { "job": { "id": "hb-5", "sessionId": "dur-other", "activeSessionId": "act-other", "status": "active" } }
            ]
        });
        assert_eq!(
            parse_heartbeats(&heartbeats_data, &scope, &child_ids),
            Some((3, 1))
        );
    }

    #[test]
    fn empty_vs_unknown_lane_parsing() {
        let scope = SessionScope {
            active_session_id: "act-1".to_string(),
            durable_session_id: Some("dur-1".to_string()),
        };
        let empty_children = HashSet::new();

        assert_eq!(
            parse_rlm_children(&json!({ "children": [] })),
            Some((0, HashSet::new()))
        );
        assert_eq!(parse_rlm_children(&json!({})), None);
        assert_eq!(
            parse_rlm_children(&json!({ "children": [{ "activeSessionId": "no-status" }] })),
            Some((0, HashSet::new()))
        );

        assert_eq!(
            parse_heartbeats(&json!({ "heartbeats": [] }), &scope, &empty_children),
            Some((0, 0))
        );
        assert_eq!(parse_heartbeats(&json!({}), &scope, &empty_children), None);
        assert_eq!(
            parse_heartbeats(
                &json!({ "heartbeats": [{ "not_job": {} }] }),
                &scope,
                &empty_children
            ),
            Some((0, 0))
        );

        assert_eq!(parse_factory_runs(&json!({ "runs": [] })), Some((0, 0)));
        assert_eq!(parse_factory_runs(&json!({})), None);
        assert_eq!(
            parse_factory_runs(&json!({ "runs": ["malformed"] })),
            Some((0, 0))
        );
    }

    #[test]
    fn factory_counts_running_stopping_resident_and_paused_separately() {
        let factory_data = json!({
            "runs": [
                { "state": "running", "usage": { "running": 1 } },
                { "state": "stopping", "usage": { "running": 0 } },
                { "state": "idle", "usage": { "running": 2 } },
                { "state": "paused", "usage": { "running": 0 } },
                { "state": "paused", "usage": { "running": 1 } },
                { "state": "completed", "usage": { "running": 0 } },
                { "state": "failed" }
            ]
        });

        assert_eq!(parse_factory_runs(&factory_data), Some((3, 2)));
    }

    #[test]
    fn socket_path_resolution_rules() {
        let explicit = resolve_socket_candidates(
            Some(OsStr::new("/custom/daemon.sock")),
            Some(OsStr::new("/var/tmp")),
            Some(501),
        );
        assert_eq!(explicit, vec![PathBuf::from("/custom/daemon.sock")]);

        let with_tmpdir = resolve_socket_candidates(
            Some(OsStr::new("   ")),
            Some(OsStr::new("/var/folders/abc")),
            Some(501),
        );
        assert_eq!(
            with_tmpdir,
            vec![
                PathBuf::from("/var/folders/abc/prime-agent-rust-501/daemon.sock"),
                PathBuf::from("/tmp/prime-agent-rust-501/daemon.sock"),
            ]
        );

        let default_tmp = resolve_socket_candidates(None, Some(OsStr::new("/tmp")), Some(501));
        assert_eq!(
            default_tmp,
            vec![PathBuf::from("/tmp/prime-agent-rust-501/daemon.sock")]
        );
    }

    #[test]
    fn protocol_envelope_bounded_line_and_response_correlation() {
        let hello = json!({
            "type": "daemon_hello",
            "protocol": { "name": "prime-agent.daemon", "version": 2 }
        });
        let protocol = extract_verified_protocol(&hello).unwrap();
        assert_eq!(
            build_command_envelope("1", &protocol, json!({ "type": "list" })),
            json!({
                "type": "command",
                "id": "1",
                "clientId": "grok-prime-activity",
                "protocol": { "name": "prime-agent.daemon", "version": 2 },
                "command": { "type": "list" }
            })
        );

        let bad_hello = json!({
            "type": "daemon_hello",
            "protocol": { "name": "other.daemon", "version": 1 }
        });
        assert!(extract_verified_protocol(&bad_hello).is_none());

        let mut oversized = Cursor::new(b"0123456789\n");
        assert!(read_bounded_line(&mut oversized, 5).is_err());

        let stream_data = concat!(
            "{\"type\":\"event\",\"name\":\"heartbeat_tick\"}\n",
            "{\"type\":\"response\",\"id\":\"99\",\"success\":true,\"data\":{}}\n",
            "{\"type\":\"response\",\"id\":\"1\",\"success\":true,\"data\":{\"runs\":[]}}\n"
        );
        let mut cursor = Cursor::new(stream_data.as_bytes());
        let deadline = Instant::now() + Duration::from_secs(1);
        assert_eq!(
            read_correlated_response(&mut cursor, "1", deadline),
            Some(json!({ "runs": [] }))
        );
    }

    #[cfg(unix)]
    #[test]
    fn end_to_end_unix_socket_round_trip() {
        use std::os::unix::net::UnixListener;
        use std::thread;

        let sock_path = PathBuf::from(format!(
            "/tmp/prime-act-test-{}-{}.sock",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        let _ = std::fs::remove_file(&sock_path);
        let listener = UnixListener::bind(&sock_path).unwrap();

        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut writer = stream.try_clone().unwrap();
            let mut reader = BufReader::new(stream);

            let protocol = json!({ "name": "prime-agent.daemon", "version": 1 });
            let hello = json!({ "type": "daemon_hello", "protocol": protocol });
            writeln!(writer, "{hello}").unwrap();
            writer.flush().unwrap();

            for _ in 0..4 {
                let line = read_bounded_line(&mut reader, MAX_LINE_BYTES)
                    .unwrap()
                    .unwrap();
                let req: Value = serde_json::from_str(&line).unwrap();
                assert_eq!(req["type"], "command");
                assert_eq!(req["clientId"], "grok-prime-activity");
                assert_eq!(req["protocol"], protocol);

                let id = req["id"].as_str().unwrap();
                let cmd_type = req["command"]["type"].as_str().unwrap();

                // Inject an async frame before responding.
                writeln!(writer, "{{\"type\":\"async_event\",\"seq\":1}}").unwrap();

                let data = match cmd_type {
                    "list" => json!({
                        "sessions": [{ "sessionId": "dur-42", "activeSessionId": "act-42" }]
                    }),
                    "get_rlm_children" => {
                        assert_eq!(req["command"]["activeSessionId"], "act-42");
                        json!({
                            "children": [
                                { "status": "running", "activeSessionId": "child-a" },
                                { "status": "running", "activeSessionId": "child-b" },
                                { "status": "completed", "activeSessionId": "child-c" }
                            ]
                        })
                    }
                    "heartbeats_list" => json!({
                        "heartbeats": [
                            { "job": { "id": "1", "sessionId": "dur-42", "status": "active" } },
                            { "job": { "id": "2", "activeSessionId": "act-42", "status": "paused" } },
                            { "job": { "id": "3", "activeSessionId": "child-a" } }
                        ]
                    }),
                    "factory_activity" => {
                        assert_eq!(req["command"]["activeSessionId"], "act-42");
                        assert_eq!(req["command"]["action"], "graph");
                        json!({
                            "runs": [
                                { "state": "idle", "usage": { "running": 1 } }
                            ]
                        })
                    }
                    other => panic!("unexpected command: {other}"),
                };

                let response = json!({
                    "type": "response",
                    "id": id,
                    "success": true,
                    "data": data,
                });
                writeln!(writer, "{response}").unwrap();
                writer.flush().unwrap();
            }
        });

        let client_stream = UnixStream::connect(&sock_path).unwrap();
        let activity = fetch_from_stream(client_stream, "act-42", Instant::now() + CYCLE_BUDGET);
        server.join().unwrap();
        let _ = std::fs::remove_file(&sock_path);

        assert_eq!(
            activity,
            PrimeActivity {
                subagents: Some(2),
                heartbeats: Some((3, 1)),
                factory: Some((1, 0)),
            }
        );
        assert_eq!(
            activity.footer(),
            "◆ 2 subagents · ◷ 3 heartbeats (1 paused) · ⚙ 1 factory"
        );
    }

    fn unique_test_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "{prefix}-{}-{}",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    #[test]
    fn finished_child_disk_transcript_skips_side_logs_and_maps_session_events() {
        let dir = unique_test_dir("prime-disk-transcript");
        std::fs::write(
            dir.join("session.jsonl"),
            concat!(
                "{\"type\":\"session\",\"version\":3,\"id\":\"s1\"}\n",
                "{\"type\":\"custom_message\",\"customType\":\"agent_message\",\"content\":\"task from parent\"}\n",
                "{\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":\"do the thing\"}}\n",
                "{\"type\":\"message\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"done\"}]}}\n",
                "{\"type\":\"message\",\"message\":{\"role\":\"toolResult\",\"content\":[{\"type\":\"text\",\"text\":\"out\"}]}}\n",
            ),
        )
        .unwrap();
        // Side logs must never feed the transcript.
        std::fs::write(
            dir.join("semantic-edges.jsonl"),
            "{\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":\"must not appear\"}}\n",
        )
        .unwrap();

        let rows = transcript_rows_from_session_dir(dir.to_str().unwrap()).unwrap();
        assert_eq!(
            rows,
            vec![
                PrimeTranscriptRow::User("task from parent".into()),
                PrimeTranscriptRow::User("do the thing".into()),
                PrimeTranscriptRow::Assistant("done".into()),
                PrimeTranscriptRow::Tool("Result · out".into()),
            ]
        );
        assert!(
            transcript_rows_from_session_dir(
                dir.join("missing").to_str().unwrap()
            )
            .is_none()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn fetch_child_transcript_falls_back_to_disk_for_a_finished_child() {
        use std::os::unix::net::UnixListener;
        use std::thread;

        let dir = unique_test_dir("prime-finished-child");
        std::fs::write(
            dir.join("session.jsonl"),
            "{\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":\"disk only\"}}\n",
        )
        .unwrap();

        let sock_path = PathBuf::from(format!(
            "/tmp/prime-fetch-test-{}-{}.sock",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        let _ = std::fs::remove_file(&sock_path);
        let listener = UnixListener::bind(&sock_path).unwrap();

        let session_dir = dir.display().to_string();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut writer = stream.try_clone().unwrap();
            let mut reader = BufReader::new(stream);

            let protocol = json!({ "name": "prime-agent.daemon", "version": 1 });
            let hello = json!({ "type": "daemon_hello", "protocol": protocol });
            writeln!(writer, "{hello}").unwrap();
            writer.flush().unwrap();

            for _ in 0..2 {
                let line = read_bounded_line(&mut reader, MAX_LINE_BYTES)
                    .unwrap()
                    .unwrap();
                let req: Value = serde_json::from_str(&line).unwrap();
                assert_eq!(req["type"], "command");
                assert_eq!(req["clientId"], "grok-prime-activity");
                assert_eq!(req["protocol"], protocol);

                let id = req["id"].as_str().unwrap();
                let cmd_type = req["command"]["type"].as_str().unwrap();
                let data = match cmd_type {
                    "list" => json!({
                        "sessions": [{ "sessionId": "dur-9", "activeSessionId": "act-9" }]
                    }),
                    "get_rlm_children" => {
                        assert_eq!(req["command"]["activeSessionId"], "act-9");
                        // A finished child: no active session, only its sessionDir on disk.
                        json!({
                            "children": [
                                { "id": "child-f", "status": "completed", "sessionDir": session_dir }
                            ]
                        })
                    }
                    // A finished child must not be asked for live messages.
                    other => panic!("unexpected command: {other}"),
                };

                let response = json!({
                    "type": "response",
                    "id": id,
                    "success": true,
                    "data": data,
                });
                writeln!(writer, "{response}").unwrap();
                writer.flush().unwrap();
            }
        });

        let client_stream = UnixStream::connect(&sock_path).unwrap();
        let rows = fetch_transcript_from_stream(
            client_stream,
            "act-9",
            "child-f",
            Instant::now() + CYCLE_BUDGET,
        );
        server.join().unwrap();
        let _ = std::fs::remove_file(&sock_path);
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(rows, Some(vec![PrimeTranscriptRow::User("disk only".into())]));
    }

    #[cfg(unix)]
    #[test]
    fn cancel_requires_the_daemons_cancelled_verdict() {
        use std::os::unix::net::UnixListener;
        use std::thread;

        let sock_path = PathBuf::from(format!(
            "/tmp/prime-cancel-test-{}-{}.sock",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        let _ = std::fs::remove_file(&sock_path);
        let listener = UnixListener::bind(&sock_path).unwrap();

        // One connection per verdict: declined, accepted, and an envelope with no verdict.
        let server = thread::spawn(move || {
            for verdict in [
                Some(false),
                Some(true),
                None,
            ] {
                let (stream, _) = listener.accept().unwrap();
                let mut writer = stream.try_clone().unwrap();
                let mut reader = BufReader::new(stream);

                let protocol = json!({ "name": "prime-agent.daemon", "version": 1 });
                let hello = json!({ "type": "daemon_hello", "protocol": protocol });
                writeln!(writer, "{hello}").unwrap();
                writer.flush().unwrap();

                for _ in 0..2 {
                    let line = read_bounded_line(&mut reader, MAX_LINE_BYTES)
                        .unwrap()
                        .unwrap();
                    let req: Value = serde_json::from_str(&line).unwrap();
                    let id = req["id"].as_str().unwrap();
                    let cmd_type = req["command"]["type"].as_str().unwrap();
                    assert_eq!(req["type"], "command");
                    assert_eq!(req["clientId"], "grok-prime-activity");
                    let data = match cmd_type {
                        "list" => json!({
                            "sessions": [{ "sessionId": "dur-5", "activeSessionId": "act-5" }]
                        }),
                        "cancel_rlm_child" => {
                            assert_eq!(req["command"]["activeSessionId"], "act-5");
                            assert_eq!(req["command"]["childId"], "child-x");
                            match verdict {
                                Some(cancelled) => json!({ "cancelled": cancelled }),
                                None => json!({}),
                            }
                        }
                        other => panic!("unexpected command: {other}"),
                    };
                    let response = json!({
                        "type": "response",
                        "id": id,
                        "success": true,
                        "data": data,
                    });
                    writeln!(writer, "{response}").unwrap();
                    writer.flush().unwrap();
                }
            }
        });

        let mut outcomes = Vec::new();
        for _ in 0..3 {
            let client_stream = UnixStream::connect(&sock_path).unwrap();
            outcomes.push(cancel_from_stream(
                client_stream,
                "act-5",
                "child-x",
                Instant::now() + CYCLE_BUDGET,
            ));
        }
        server.join().unwrap();
        let _ = std::fs::remove_file(&sock_path);

        // `success: true` with `cancelled: false` (or no verdict) must not read as success.
        assert_eq!(outcomes, vec![false, true, false]);
    }

    fn send_transcript_result(
        loader: &mut PrimeTranscriptLoader,
        child: &str,
        rows: Option<Vec<PrimeTranscriptRow>>,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        loader.receivers.insert(child.to_owned(), rx);
        tx.send((child.to_owned(), rows)).unwrap();
    }

    #[test]
    fn reopening_finished_child_fetches_again_after_a_running_snapshot() {
        let mut loader = PrimeTranscriptLoader::default();
        send_transcript_result(
            &mut loader,
            "child",
            Some(vec![PrimeTranscriptRow::Assistant("partial".into())]),
        );
        assert!(loader.poll().is_some());

        loader.request("child".into(), || {
            Some(vec![PrimeTranscriptRow::Assistant("finished".into())])
        });
        let reply = loader.receivers["child"]
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        assert_eq!(
            reply,
            (
                "child".into(),
                Some(vec![PrimeTranscriptRow::Assistant("finished".into())])
            )
        );
    }

    #[test]
    fn failed_or_empty_transcript_fetch_preserves_existing_child_content() {
        let mut agent = crate::test_util::make_agent_view(Some("parent-1"), "/tmp");
        agent.launch_agent_label = Some("prime-agent".into());

        let mut preserved = crate::test_util::make_agent_view(None, "/tmp");
        preserved
            .scrollback
            .push_block(crate::scrollback::block::RenderBlock::user_prompt("kept one"));
        preserved
            .scrollback
            .push_block(crate::scrollback::block::RenderBlock::user_prompt("kept two"));
        let mut empty = crate::test_util::make_agent_view(None, "/tmp");
        let mut stale = crate::test_util::make_agent_view(None, "/tmp");
        stale
            .scrollback
            .push_block(crate::scrollback::block::RenderBlock::user_prompt("stale one"));
        stale
            .scrollback
            .push_block(crate::scrollback::block::RenderBlock::user_prompt("stale two"));
        agent.subagent_views.insert("child-keep".into(), Box::new(preserved));
        agent.subagent_views.insert("child-empty".into(), Box::new(empty));
        agent.subagent_views.insert("child-refresh".into(), Box::new(stale));

        send_transcript_result(&mut agent.prime_transcripts, "child-keep", None);
        send_transcript_result(&mut agent.prime_transcripts, "child-empty", None);
        send_transcript_result(
            &mut agent.prime_transcripts,
            "child-refresh",
            Some(vec![PrimeTranscriptRow::Assistant("fresh".into())]),
        );

        agent.tick_prime_activity();
        agent.tick_prime_activity();
        agent.tick_prime_activity();

        // A failed fetch keeps the existing transcript (a clear+notice bug would drop it to one block).
        assert_eq!(
            agent.subagent_views["child-keep"].scrollback.len(),
            2,
            "a failed fetch must not destroy the existing transcript"
        );
        // An empty view still learns that the transcript is unavailable.
        assert_eq!(
            agent.subagent_views["child-empty"].scrollback.len(),
            1,
            "an empty child view gets the unavailable notice"
        );
        // A good fetch still replaces the transcript.
        assert_eq!(
            agent.subagent_views["child-refresh"].scrollback.len(),
            1,
            "a good fetch replaces the transcript"
        );
    }
}
