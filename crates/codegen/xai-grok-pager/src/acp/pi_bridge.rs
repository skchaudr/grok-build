//! Two things the `pi-acp` adapter leaves out, put back on the way from it to the chat.
//!
//! - It answers a refused request with a plain `end_turn` and says nothing. Pi writes the reason to its session file, so
//!   the answer becomes a failed one that carries it.
//! - Its opening list of extensions prints every package that has options as `[object Object]`. The names are in Pi's
//!   settings, in the same order.
//!
//! Read in pi-acp 0.0.33. Every other agent's lines pass through untouched.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::claude_feed::{str_of, ts_of};

const UNNAMED: &str = "- [object Object]";
/// The last message is well within this much of a session file's end.
const TAIL_BYTES: u64 = 256 * 1024;

struct Prompt {
    session_id: String,
    sent_at_ms: i64,
}

#[derive(Default)]
pub(crate) struct PiBridge {
    /// The agent on the other side is `pi-acp`.
    active: bool,
    /// Directory of the session opened last: its settings add packages to the user's.
    cwd: Option<PathBuf>,
    /// Prompts without an answer yet, by request id.
    prompts: HashMap<String, Prompt>,
}

fn request_id(msg: &Value) -> Option<String> {
    msg.get("id")
        .filter(|id| !id.is_null())
        .map(Value::to_string)
}

impl PiBridge {
    /// Take note of a line on its way to the agent.
    pub(crate) fn note_outbound(&mut self, line: &str) {
        if !self.active {
            return;
        }
        let Ok(msg) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let param = |name: &str| msg.get("params").and_then(|params| str_of(params, name));
        match msg.get("method").and_then(Value::as_str) {
            Some("session/new" | "session/load" | "session/resume") => {
                self.cwd = param("cwd").map(PathBuf::from);
            }
            Some("session/prompt") => {
                if let (Some(id), Some(session_id)) = (request_id(&msg), param("sessionId")) {
                    self.prompts.insert(
                        id,
                        Prompt {
                            session_id,
                            sent_at_ms: chrono::Utc::now().timestamp_millis(),
                        },
                    );
                }
            }
            _ => {}
        }
    }

    /// The line to hand on in place of `line` from the agent, or `None` to leave it as it is.
    pub(crate) fn rewrite_inbound(&mut self, line: &str) -> Option<String> {
        if !self.active {
            if line.contains("\"agentInfo\"") {
                let msg: Value = serde_json::from_str(line).ok()?;
                self.active = msg
                    .pointer("/result/agentInfo/name")
                    .and_then(Value::as_str)
                    .is_some_and(|name| name.ends_with("pi-acp"));
            }
            return None;
        }
        if line.contains(UNNAMED) {
            return self.name_extensions(line);
        }
        if self.prompts.is_empty() || !line.contains("\"result\"") && !line.contains("\"error\"") {
            return None;
        }
        let msg: Value = serde_json::from_str(line).ok()?;
        if msg.get("method").is_some() {
            return None;
        }
        let prompt = self.prompts.remove(&request_id(&msg)?)?;
        if msg.pointer("/result/stopReason").and_then(Value::as_str) != Some("end_turn") {
            return None;
        }
        let reason = refusal(&session_file(&prompt.session_id)?, prompt.sent_at_ms)?;
        let failed = json!({
            "jsonrpc": "2.0",
            "id": msg.get("id"),
            "error": { "code": -32603, "message": reason, "data": reason },
        });
        Some(failed.to_string())
    }

    fn name_extensions(&self, line: &str) -> Option<String> {
        let mut msg: Value = serde_json::from_str(line).ok()?;
        if msg.pointer("/params/update/sessionUpdate") != Some(&json!("agent_message_chunk")) {
            return None;
        }
        let text = msg.pointer_mut("/params/update/content/text")?;
        let listed = text.as_str()?;
        if !listed.contains("## Extensions") {
            return None;
        }
        let named = with_names(listed, &self.packages_with_options());
        *text = Value::String(named);
        serde_json::to_string(&msg).ok()
    }

    /// Sources of the packages that settings list as an object, the user's settings first, as the adapter reads them.
    fn packages_with_options(&self) -> Vec<String> {
        let user = std::env::var_os("PI_CODING_AGENT_DIR")
            .map(PathBuf::from)
            .or_else(|| xai_dirs::home_dir().map(|home| home.join(".pi").join("agent")));
        let project = self.cwd.as_ref().map(|cwd| cwd.join(".pi"));
        [user, project]
            .into_iter()
            .flatten()
            .filter_map(|dir| fs::read(dir.join("settings.json")).ok())
            .filter_map(|raw| serde_json::from_slice::<Value>(&raw).ok())
            .filter_map(|settings| settings.get("packages")?.as_array().cloned())
            .flatten()
            .filter(Value::is_object)
            .map(|package| str_of(&package, "source").unwrap_or_default())
            .collect()
    }
}

/// Put `names`, in order, where the text has a nameless item. An item that stays nameless is left out.
fn with_names(text: &str, names: &[String]) -> String {
    let mut names = names.iter();
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if line.trim_end() != UNNAMED {
            out.push_str(line);
        } else if let Some(name) = names.next().filter(|name| !name.is_empty()) {
            out.push_str(&format!("- {name}\n"));
        }
    }
    out
}

/// Pi's own file for a session, from the adapter's index.
fn session_file(session_id: &str) -> Option<PathBuf> {
    let index = xai_dirs::home_dir()?
        .join(".pi")
        .join("pi-acp")
        .join("session-map.json");
    let index: Value = serde_json::from_slice(&fs::read(index).ok()?).ok()?;
    str_of(index.get("sessions")?.get(session_id)?, "sessionFile").map(PathBuf::from)
}

/// Why the provider refused, when the session's last message says that the request sent at `since_ms` or later failed.
fn refusal(session_file: &Path, since_ms: i64) -> Option<String> {
    let mut file = fs::File::open(session_file).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL_BYTES)))
        .ok()?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail).ok()?;
    let tail = String::from_utf8_lossy(&tail);
    let last = tail
        .lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|entry| entry.get("type") == Some(&json!("message")))?;
    if ts_of(&last)? < since_ms {
        return None;
    }
    let message = last.get("message")?;
    if message.get("stopReason") != Some(&json!("error")) {
        return None;
    }
    let raw = str_of(message, "errorMessage").filter(|raw| !raw.trim().is_empty());
    Some(raw.map_or_else(
        || "The model provider refused the request.".to_owned(),
        |raw| readable(&raw),
    ))
}

/// The provider's sentence, with the status in the form the chat's error text understands.
fn readable(raw: &str) -> String {
    let body = serde_json::from_str::<Value>(raw).ok();
    let error = body.as_ref().and_then(|body| body.get("error"));
    let Some(sentence) = error.and_then(|error| str_of(error, "message")) else {
        return raw.trim().to_owned();
    };
    let code = error
        .and_then(|error| error.get("code"))
        .and_then(Value::as_u64)
        // Payment errors with a status would open Grok's own offer to buy credits.
        .filter(|code| (400..600).contains(code) && *code != 402)
        .filter(|_| !sentence.to_ascii_lowercase().contains("credits"));
    match code {
        Some(code) => format!("API error (status {code}): {sentence}"),
        None => sentence,
    }
}
