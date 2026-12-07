//! What can be done to a session from traces: jump to it, stop its turn, steer it.
//!
//! A session started by acpx is driven through acpx (`cancel`, `prompt --no-wait`). One running in a terminal pane
//! that the hook recorded (Rex, tmux, Herdr) is driven by typing into that pane, when the harness is one that reads
//! Esc as stop and a typed line as the next message (Claude's TUI, the grok pager). Anything else is read-only, with
//! the reason. Every action is a list of argv to run in order, so it is tested without running anything.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::query::{SessionRow, Status};

/// A terminal pane, recorded from the hook's environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pane {
    Rex { server: Option<String>, session: Option<String>, block: String },
    Tmux { socket: Option<String>, pane: String },
    Herdr { pane: String },
}

impl Pane {
    /// The pane the hook runs in, from its environment (`get` reads one variable).
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Option<Pane> {
        let get = |k: &str| get(k).filter(|v| !v.trim().is_empty());
        if let Some(block) = get("REX_BLOCK") {
            return Some(Pane::Rex { server: get("REX_SERVER"), session: get("REX_SESSION"), block });
        }
        if let Some(pane) = get("TMUX_PANE") {
            // `$TMUX` is `<socket>,<server pid>,<session>`.
            let socket = get("TMUX").and_then(|t| t.split(',').next().map(str::to_string)).filter(|s| !s.is_empty());
            return Some(Pane::Tmux { socket, pane });
        }
        get("HERDR_PANE_ID").map(|pane| Pane::Herdr { pane })
    }

    /// One line for the index: `rex\t<server>\t<session>\t<block>`, `tmux\t<socket>\t<pane>`, `herdr\t<pane>`.
    pub fn encode(&self) -> String {
        let o = |v: &Option<String>| v.clone().unwrap_or_default();
        match self {
            Pane::Rex { server, session, block } => format!("rex\t{}\t{}\t{block}", o(server), o(session)),
            Pane::Tmux { socket, pane } => format!("tmux\t{}\t{pane}", o(socket)),
            Pane::Herdr { pane } => format!("herdr\t{pane}"),
        }
    }

    pub fn decode(s: &str) -> Option<Pane> {
        let f: Vec<&str> = s.split('\t').collect();
        let some = |v: &str| (!v.is_empty()).then(|| v.to_string());
        match f.as_slice() {
            ["rex", server, session, block] if !block.is_empty() => {
                Some(Pane::Rex { server: some(server), session: some(session), block: block.to_string() })
            }
            ["tmux", socket, pane] if !pane.is_empty() => Some(Pane::Tmux { socket: some(socket), pane: pane.to_string() }),
            ["herdr", pane] if !pane.is_empty() => Some(Pane::Herdr { pane: pane.to_string() }),
            _ => None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Pane::Rex { .. } => "rex",
            Pane::Tmux { .. } => "tmux",
            Pane::Herdr { .. } => "herdr",
        }
    }
}

/// An acpx session record (`~/.acpx/sessions/<id>.json`, `acpx.session.v1`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AcpxSession {
    pub name: Option<String>,
    pub agent_command: String,
    pub cwd: String,
    pub closed: bool,
}

/// acpx's open sessions, keyed by the ACP session id the agent gave them (the harness's own session id).
#[derive(Clone, Debug, Default)]
pub struct AcpxIndex(pub HashMap<String, AcpxSession>);

impl AcpxIndex {
    /// `$ACPX_HOME/sessions`, else `~/.acpx/sessions`.
    pub fn default_dir() -> Option<PathBuf> {
        if let Some(home) = std::env::var_os("ACPX_HOME") {
            return Some(PathBuf::from(home).join("sessions"));
        }
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".acpx/sessions"))
    }

    /// Every readable, open record in `dir`. Stream files and broken records are skipped.
    pub fn load(dir: &Path) -> AcpxIndex {
        let mut out = HashMap::new();
        let Ok(entries) = std::fs::read_dir(dir) else { return AcpxIndex(out) };
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "json") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&p) else { continue };
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
            if v.get("schema").and_then(|s| s.as_str()) != Some("acpx.session.v1") {
                continue;
            }
            let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
            let (Some(id), Some(agent_command), Some(cwd)) = (s("acp_session_id"), s("agent_command"), s("cwd")) else { continue };
            let closed = v.get("closed").and_then(|c| c.as_bool()).unwrap_or(false);
            if closed {
                continue;
            }
            out.insert(id, AcpxSession { name: s("name"), agent_command, cwd, closed });
        }
        AcpxIndex(out)
    }

    pub fn get(&self, native_id: &str) -> Option<&AcpxSession> {
        self.0.get(native_id)
    }
}

/// Who can act on a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Owner {
    Acpx(AcpxSession),
    Pane(Pane),
    ReadOnly(String),
}

impl Owner {
    /// The row badge: `acpx`, `rex`, `tmux`, `herdr`, `read-only`.
    pub fn badge(&self) -> &'static str {
        match self {
            Owner::Acpx(_) => "acpx",
            Owner::Pane(p) => p.label(),
            Owner::ReadOnly(_) => "read-only",
        }
    }
}

/// The harness's own session id: the row's `native_id` (its last path part), else the transcript's file stem.
fn native_session(row: &SessionRow) -> Option<String> {
    if let Some(n) = row.native_id.as_deref().filter(|n| !n.is_empty()) {
        return Some(n.rsplit('/').next().unwrap_or(n).trim_end_matches(".jsonl").to_string());
    }
    if row.source == "grok" {
        return row.file_path.parent()?.file_name()?.to_str().map(str::to_string);
    }
    row.file_path.file_stem()?.to_str().map(str::to_string)
}

/// Whether typing into the session's pane reaches the agent: Claude's TUI and the grok pager read Esc as stop and a
/// typed line as the next message.
fn pane_steerable(row: &SessionRow) -> bool {
    matches!(row.source.as_str(), "claude" | "grok")
}

/// Who can act on `row`. acpx wins over a pane: it needs no terminal.
pub fn owner_of(row: &SessionRow, acpx: &AcpxIndex) -> Owner {
    if row.parent_id.is_some() {
        return Owner::ReadOnly("a subagent: act on the session that started it".into());
    }
    if let Some(a) = native_session(row).and_then(|n| acpx.get(&n)) {
        return Owner::Acpx(a.clone());
    }
    let Some(pane) = row.pane.as_deref().and_then(Pane::decode) else {
        let from = row.via.as_deref().map(|v| format!(" (started from {v})")).unwrap_or_default();
        return Owner::ReadOnly(format!("no acpx session or terminal pane recorded{from}"));
    };
    if !pane_steerable(row) {
        return Owner::ReadOnly(format!("{} does not take typed messages from traces", crate::source_label(&row.source)));
    }
    Owner::Pane(pane)
}

/// What the user asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Bring the session's pane to the front.
    Jump,
    /// End the running turn.
    Stop,
    /// A message for after the running turn (acpx queues it; a pane takes it as typed).
    Steer(String),
    /// Stop the running turn, then send the message.
    Interrupt(String),
}

/// How to carry out an act.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Run these, in order.
    Run(Vec<Vec<String>>),
    /// Nothing can run from here: copy this for the user to run where the session is.
    Copy(String),
}

fn argv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

fn acpx_base(a: &AcpxSession) -> Vec<String> {
    argv(&["acpx", "--agent", &a.agent_command, "--cwd", &a.cwd])
}

fn acpx_cmd(a: &AcpxSession, sub: &str, extra: &[&str]) -> Vec<String> {
    let mut v = acpx_base(a);
    v.push(sub.into());
    if let Some(name) = &a.name {
        v.extend(argv(&["-s", name]));
    }
    v.extend(argv(extra));
    v
}

fn rex(server: &Option<String>, rest: &[&str]) -> Vec<String> {
    let mut v = argv(&["rex"]);
    if let Some(s) = server {
        v.extend(argv(&["-S", s]));
    }
    v.extend(argv(rest));
    v
}

fn tmux(socket: &Option<String>, rest: &[&str]) -> Vec<String> {
    let mut v = argv(&["tmux"]);
    if let Some(s) = socket {
        v.extend(argv(&["-S", s]));
    }
    v.extend(argv(rest));
    v
}

/// Key presses and text for a pane.
fn pane_stop(p: &Pane) -> Vec<Vec<String>> {
    match p {
        Pane::Rex { server, block, .. } => vec![rex(server, &["send-key", "-b", block, "escape"])],
        Pane::Tmux { socket, pane } => vec![tmux(socket, &["send-keys", "-t", pane, "Escape"])],
        Pane::Herdr { pane } => vec![argv(&["herdr", "pane", "send-keys", "--pane", pane, "Escape"])],
    }
}

fn pane_type(p: &Pane, text: &str) -> Vec<Vec<String>> {
    match p {
        Pane::Rex { server, block, .. } => {
            vec![rex(server, &["send", "-b", block, text]), rex(server, &["send-key", "-b", block, "enter"])]
        }
        Pane::Tmux { socket, pane } => {
            vec![tmux(socket, &["send-keys", "-t", pane, "-l", text]), tmux(socket, &["send-keys", "-t", pane, "Enter"])]
        }
        Pane::Herdr { pane } => vec![
            argv(&["herdr", "pane", "send-text", "--pane", pane, text]),
            argv(&["herdr", "pane", "send-keys", "--pane", pane, "Enter"]),
        ],
    }
}

fn pane_jump(p: &Pane) -> Result<Vec<Vec<String>>, String> {
    match p {
        Pane::Rex { server, session, block } => {
            let mut v = rex(server, &["block", "focus"]);
            if let Some(s) = session {
                v.extend(argv(&["-s", s]));
            }
            v.push(block.clone());
            Ok(vec![v])
        }
        Pane::Tmux { socket, pane } => Ok(vec![
            tmux(socket, &["select-window", "-t", pane]),
            tmux(socket, &["select-pane", "-t", pane]),
            tmux(socket, &["switch-client", "-t", pane]),
        ]),
        Pane::Herdr { pane } => Err(format!("herdr cannot focus a pane by id; it is {pane}")),
    }
}

fn shell_line(cmds: &[Vec<String>]) -> String {
    cmds.iter()
        .map(|c| c.iter().map(|a| shlex::try_quote(a).map(|q| q.into_owned()).unwrap_or_else(|_| a.clone())).collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join(" && ")
}

/// How to carry out `act` on `row`. `Err` says why it cannot be done.
/// A row on another machine runs its commands there over ssh (`ssh_target`); a jump there is copied instead.
pub fn plan(row: &SessionRow, owner: &Owner, act: &Act, ssh_target: Option<&str>) -> Result<Plan, String> {
    if row.status != Status::Active {
        return Err("the session is not running".into());
    }
    let cmds = match (owner, act) {
        (Owner::ReadOnly(why), _) => return Err(format!("read-only: {why}")),
        (Owner::Acpx(a), Act::Jump) => {
            let name = a.name.as_deref().unwrap_or("its cwd default");
            return Err(format!("acpx session {name}: no terminal to jump to; x stops it, s steers it"));
        }
        (Owner::Acpx(a), Act::Stop) => vec![acpx_cmd(a, "cancel", &[])],
        (Owner::Acpx(a), Act::Steer(t)) => vec![acpx_cmd(a, "prompt", &["--no-wait", "--", t])],
        (Owner::Acpx(a), Act::Interrupt(t)) => vec![acpx_cmd(a, "cancel", &[]), acpx_cmd(a, "prompt", &["--no-wait", "--", t])],
        (Owner::Pane(p), Act::Jump) => pane_jump(p)?,
        (Owner::Pane(p), Act::Stop) => pane_stop(p),
        (Owner::Pane(p), Act::Steer(t)) => pane_type(p, t),
        (Owner::Pane(p), Act::Interrupt(t)) => [pane_stop(p), pane_type(p, t)].concat(),
    };
    match ssh_target {
        None => Ok(Plan::Run(cmds)),
        Some(target) if *act == Act::Jump => Ok(Plan::Copy(format!("on {target}: {}", shell_line(&cmds)))),
        Some(target) => Ok(Plan::Run(
            cmds.iter().map(|c| argv(&["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=3", target, &shell_line(std::slice::from_ref(c))])).collect(),
        )),
    }
}

/// Run a plan's commands in order; the first failure stops it. `Ok` carries what to tell the user.
pub fn run(cmds: &[Vec<String>]) -> Result<(), String> {
    for c in cmds {
        let Some((bin, args)) = c.split_first() else { continue };
        let out = std::process::Command::new(bin)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("{bin}: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let err = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
            return Err(format!("{bin} failed ({}): {err}", out.status.code().map_or("signal".into(), |c| c.to_string())));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
    }

    fn row(source: &str, pane: Option<&str>) -> SessionRow {
        SessionRow {
            id: format!("{source}:x"),
            source: source.into(),
            native_id: Some("abc".into()),
            status: Status::Active,
            pane: pane.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn the_pane_comes_from_the_hooks_environment_and_round_trips() {
        let rex = Pane::from_env(env(&[("REX_BLOCK", "block:1"), ("REX_SESSION", "session:2"), ("TMUX_PANE", "%3")])).unwrap();
        assert_eq!(rex, Pane::Rex { server: None, session: Some("session:2".into()), block: "block:1".into() }, "Rex wins over tmux");
        let tmux = Pane::from_env(env(&[("TMUX_PANE", "%3"), ("TMUX", "/tmp/tmux-501/default,123,0")])).unwrap();
        assert_eq!(tmux, Pane::Tmux { socket: Some("/tmp/tmux-501/default".into()), pane: "%3".into() });
        let herdr = Pane::from_env(env(&[("HERDR_PANE_ID", "w1:p2")])).unwrap();
        assert_eq!(herdr, Pane::Herdr { pane: "w1:p2".into() });
        assert_eq!(Pane::from_env(env(&[("REX_BLOCK", " ")])), None, "blank is none");
        for p in [rex, tmux, herdr] {
            assert_eq!(Pane::decode(&p.encode()), Some(p));
        }
        assert_eq!(Pane::decode("rex\t\t\t"), None);
    }

    #[test]
    fn acpx_wins_then_a_pane_then_read_only_with_the_reason() {
        let acpx = AcpxIndex(HashMap::from([(
            "abc".to_string(),
            AcpxSession { name: Some("rev".into()), agent_command: "grok agent stdio".into(), cwd: "/w".into(), closed: false },
        )]));
        let pane = Pane::Rex { server: None, session: None, block: "b".into() }.encode();
        assert_eq!(owner_of(&row("claude", Some(&pane)), &acpx).badge(), "acpx");
        assert_eq!(owner_of(&row("claude", Some(&pane)), &AcpxIndex::default()).badge(), "rex");
        assert_eq!(owner_of(&row("grok", Some(&pane)), &AcpxIndex::default()).badge(), "rex");
        let Owner::ReadOnly(why) = owner_of(&row("pi", Some(&pane)), &AcpxIndex::default()) else { panic!() };
        assert!(why.contains("Pi"), "{why}");
        let mut cursor = row("cursor", None);
        cursor.via = Some("cursor".into());
        let Owner::ReadOnly(why) = owner_of(&cursor, &AcpxIndex::default()) else { panic!() };
        assert!(why.contains("started from cursor"), "{why}");
        let mut kid = row("claude", Some(&pane));
        kid.parent_id = Some("claude:p".into());
        assert_eq!(owner_of(&kid, &acpx).badge(), "read-only");
    }

    #[test]
    fn acpx_acts_by_the_records_command_cwd_and_name() {
        let a = AcpxSession { name: Some("rev".into()), agent_command: "grok agent stdio".into(), cwd: "/w".into(), closed: false };
        let r = row("grok", None);
        let o = Owner::Acpx(a);
        let base = ["acpx", "--agent", "grok agent stdio", "--cwd", "/w"];
        let with = |rest: &[&str]| [&base[..], rest].concat().iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(plan(&r, &o, &Act::Stop, None), Ok(Plan::Run(vec![with(&["cancel", "-s", "rev"])])));
        assert_eq!(plan(&r, &o, &Act::Steer("hi".into()), None), Ok(Plan::Run(vec![with(&["prompt", "-s", "rev", "--no-wait", "--", "hi"])])));
        assert_eq!(
            plan(&r, &o, &Act::Interrupt("hi".into()), None),
            Ok(Plan::Run(vec![with(&["cancel", "-s", "rev"]), with(&["prompt", "-s", "rev", "--no-wait", "--", "hi"])]))
        );
        assert!(plan(&r, &o, &Act::Jump, None).unwrap_err().contains("no terminal"));
    }

    #[test]
    fn a_pane_is_typed_into_and_focused() {
        let p = Pane::Rex { server: None, session: Some("s".into()), block: "b".into() };
        let r = row("claude", Some(&p.encode()));
        let o = Owner::Pane(p);
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(plan(&r, &o, &Act::Jump, None), Ok(Plan::Run(vec![v(&["rex", "block", "focus", "-s", "s", "b"])])));
        assert_eq!(plan(&r, &o, &Act::Stop, None), Ok(Plan::Run(vec![v(&["rex", "send-key", "-b", "b", "escape"])])));
        assert_eq!(
            plan(&r, &o, &Act::Interrupt("go on".into()), None),
            Ok(Plan::Run(vec![
                v(&["rex", "send-key", "-b", "b", "escape"]),
                v(&["rex", "send", "-b", "b", "go on"]),
                v(&["rex", "send-key", "-b", "b", "enter"]),
            ]))
        );
        let herdr = Owner::Pane(Pane::Herdr { pane: "w1:p2".into() });
        assert!(plan(&r, &herdr, &Act::Jump, None).is_err(), "herdr cannot focus by id");
    }

    #[test]
    fn nothing_acts_on_an_ended_session_and_another_machine_copies_its_jump() {
        let p = Pane::Tmux { socket: None, pane: "%1".into() };
        let mut r = row("claude", Some(&p.encode()));
        let o = Owner::Pane(p);
        assert_eq!(
            plan(&r, &o, &Act::Jump, Some("sab-mini@sab-air")),
            Ok(Plan::Copy("on sab-mini@sab-air: tmux select-window -t '%1' && tmux select-pane -t '%1' && tmux switch-client -t '%1'".into()))
        );
        let Ok(Plan::Run(cmds)) = plan(&r, &o, &Act::Stop, Some("sab-mini@sab-air")) else { panic!() };
        assert_eq!(cmds[0][..6], ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=3", "sab-mini@sab-air"].map(String::from));
        assert_eq!(cmds[0][6], "tmux send-keys -t '%1' Escape");
        r.status = Status::Completed;
        assert!(plan(&r, &o, &Act::Steer("x".into()), None).unwrap_err().contains("not running"));
    }

    #[test]
    fn acpx_records_load_open_ones_only() {
        let tmp = tempfile::tempdir().unwrap();
        let rec = |id: &str, closed: bool| {
            serde_json::json!({"schema": "acpx.session.v1", "acp_session_id": id, "agent_command": "claude", "cwd": "/w", "name": "n", "closed": closed}).to_string()
        };
        std::fs::write(tmp.path().join("a.json"), rec("open-1", false)).unwrap();
        std::fs::write(tmp.path().join("b.json"), rec("shut-1", true)).unwrap();
        std::fs::write(tmp.path().join("a.stream.ndjson"), "{}").unwrap();
        std::fs::write(tmp.path().join("c.json"), "not json").unwrap();
        let idx = AcpxIndex::load(tmp.path());
        assert_eq!(idx.0.keys().collect::<Vec<_>>(), ["open-1"]);
        assert_eq!(idx.get("open-1").unwrap().name.as_deref(), Some("n"));
    }
}
