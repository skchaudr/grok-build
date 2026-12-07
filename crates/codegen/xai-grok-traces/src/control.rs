//! What can be done to a session from traces: jump to it, stop its turn, steer it.
//!
//! A session started by acpx is driven through acpx (`cancel`, `prompt --no-wait`). One running in a terminal pane
//! that the hook recorded (Rex, tmux, Herdr) is driven by typing into that pane, when the harness is one that reads
//! Esc as stop and a typed line as the next message (Claude's TUI, the grok pager). Anything else is read-only, with
//! the reason. Every action is a list of argv to run in order, so it is tested without running anything.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::query::SessionRow;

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

/// Launchers that run the harness outside any terminal: a pane in its environment is the launcher's, not its input.
const NO_PANE_VIA: [&str; 3] = ["zed", "cursor", "bb"];

/// Who can act on `row`. acpx wins over a pane: it needs no terminal.
pub fn owner_of(row: &SessionRow, acpx: &AcpxIndex) -> Owner {
    if row.parent_id.is_some() {
        return Owner::ReadOnly("a subagent: act on the session that started it".into());
    }
    if let Some(a) = native_session(row).and_then(|n| acpx.get(&n)) {
        return Owner::Acpx(a.clone());
    }
    if let Some(via) = row.via.as_deref().filter(|v| NO_PANE_VIA.contains(v)) {
        return Owner::ReadOnly(format!("started from {via}: no terminal pane to type into"));
    }
    let Some(pane) = row.pane.as_deref().and_then(Pane::decode) else {
        let from = row.via.as_deref().map(|v| format!(" (started from {v})")).unwrap_or_default();
        return Owner::ReadOnly(format!("no acpx session or terminal pane recorded{from}"));
    };
    Owner::Pane(pane)
}

/// What is known about the session's harness process when acting on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Liveness {
    /// The harness process is alive (on another machine: its live list has the row).
    pub running: bool,
    /// The harness reads no terminal (`-p`, stream-json, `agent stdio`): its pane is not its input.
    pub headless: bool,
    /// It waits on a permission card: Enter typed into it would answer the card.
    pub waiting: bool,
}

/// Whether the harness process recorded for `row` on this machine is alive.
pub fn harness_running(row: &SessionRow) -> bool {
    match (row.harness_pid, row.harness_start) {
        (Some(pid), Some(start)) => crate::live::alive(pid, start),
        (Some(pid), None) => crate::live::alive_pid(pid),
        (None, _) => false,
    }
}

/// Whether the harness recorded for `row` on this machine runs headless, from its argv. An argv that cannot be read
/// (no permission, the process gone, no pid) counts as headless: typing goes only where it is known to be read.
pub fn harness_headless(row: &SessionRow) -> bool {
    row.harness_pid.and_then(crate::live::proc_argv).is_none_or(|argv| headless_argv(&argv))
}

/// Flags that make a harness one-shot or machine-driven: Claude's `-p` and stream-json (the SDK and ACP adapters),
/// grok's `-p`/`--single`/`--print` and `--prompt-json`/`--prompt-file`.
const HEADLESS_FLAGS: [&str; 8] = ["-p", "--print", "--single", "--prompt-json", "--prompt-file", "--input-format", "--output-format", "--sdk-url"];
/// Subcommands that serve a protocol instead of a terminal (`grok agent stdio|headless|serve`).
const HEADLESS_SUBCOMMANDS: [&str; 3] = ["stdio", "headless", "serve"];

pub fn headless_argv(argv: &[String]) -> bool {
    let args = argv.get(1..).unwrap_or_default();
    let flag = |a: &str| HEADLESS_FLAGS.iter().any(|f| a == *f || a.strip_prefix(f).is_some_and(|rest| rest.starts_with('=')));
    args.iter().any(|a| flag(a))
        || args.windows(2).any(|w| w[0] == "agent" && HEADLESS_SUBCOMMANDS.contains(&w[1].as_str()))
        || args.iter().any(|a| a == "stdio")
}

/// What the user asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Bring the session's pane to the front.
    Jump,
    /// End the running turn.
    Stop,
    /// A message for the running turn. A pane takes it as typed, mid-turn where the harness reads input then; acpx
    /// can only queue it after the turn (ACP has no mid-turn input), see [`steer_word`].
    Steer(String),
}

/// What a steer does through `owner`: "steer" into a pane, "queue" through acpx (`prompt --no-wait` queues).
pub fn steer_word(owner: &Owner) -> &'static str {
    if matches!(owner, Owner::Acpx(_)) { "queue" } else { "steer" }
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

/// Key presses and text for a pane. Text always follows `--`, so a message starting with `-` is not read as a flag.
fn pane_stop(p: &Pane) -> Vec<Vec<String>> {
    match p {
        Pane::Rex { server, block, .. } => vec![rex(server, &["send-key", "-b", block, "escape"])],
        Pane::Tmux { socket, pane } => vec![tmux(socket, &["send-keys", "-t", pane, "Escape"])],
        Pane::Herdr { pane } => vec![argv(&["herdr", "pane", "send-keys", pane, "Escape"])],
    }
}

fn pane_type(p: &Pane, text: &str) -> Vec<Vec<String>> {
    match p {
        Pane::Rex { server, block, .. } => {
            vec![rex(server, &["send", "-b", block, "--", text]), rex(server, &["send-key", "-b", block, "enter"])]
        }
        Pane::Tmux { socket, pane } => {
            vec![tmux(socket, &["send-keys", "-t", pane, "-l", "--", text]), tmux(socket, &["send-keys", "-t", pane, "Enter"])]
        }
        Pane::Herdr { pane } => vec![
            argv(&["herdr", "pane", "send-text", pane, "--", text]),
            argv(&["herdr", "pane", "send-keys", pane, "Enter"]),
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
/// An open acpx record is enough to act through acpx. Typing into a pane needs its harness alive, reading that
/// terminal, and not on a permission card (Enter would answer it).
/// A row on another machine runs its commands there over ssh (`ssh_target`); a jump there is copied instead.
pub fn plan(owner: &Owner, act: &Act, live: Liveness, ssh_target: Option<&str>) -> Result<Plan, String> {
    if let Owner::Pane(_) = owner {
        if !live.running {
            return Err("the session is not running: its harness process has exited or was never recorded".into());
        }
        if live.headless {
            return Err("it runs headless (-p, stream-json, stdio) or its command line cannot be read: its terminal may not be its input".into());
        }
        if live.waiting && matches!(act, Act::Steer(_)) {
            return Err("it waits on a permission card: Enter would answer it · J jumps to it".into());
        }
    }
    let cmds = match (owner, act) {
        (Owner::ReadOnly(why), _) => return Err(format!("read-only: {why}")),
        (Owner::Acpx(a), Act::Jump) => {
            let name = a.name.as_deref().unwrap_or("its cwd default");
            return Err(format!("acpx session {name}: no terminal to jump to; x stops it, s steers it"));
        }
        (Owner::Acpx(a), Act::Stop) => vec![acpx_cmd(a, "cancel", &[])],
        (Owner::Acpx(a), Act::Steer(t)) => vec![acpx_cmd(a, "prompt", &["--no-wait", "--", t])],
        (Owner::Pane(p), Act::Jump) => pane_jump(p)?,
        (Owner::Pane(p), Act::Stop) => pane_stop(p),
        (Owner::Pane(p), Act::Steer(t)) => pane_type(p, t),
    };
    match ssh_target {
        None => Ok(Plan::Run(cmds)),
        Some(target) if *act == Act::Jump => Ok(Plan::Copy(format!("on {target}: {}", shell_line(&cmds)))),
        Some(target) => Ok(Plan::Run(
            cmds.iter().map(|c| argv(&["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=3", target, &shell_line(std::slice::from_ref(c))])).collect(),
        )),
    }
}

/// How a plan's run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ran {
    Done,
    /// The last command was still running after [`RUN_WAIT`] (`acpx prompt --no-wait` on an idle session waits for
    /// the turn): it is left to finish on its own.
    StillRunning,
}

/// How long one command may run before it is left to finish.
pub const RUN_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// How long a command before the last may take: the next one depends on it (Enter after the text, prompt after
/// cancel), so it is waited for, up to this, then killed.
pub const STEP_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// Run a plan's commands in order; the first failure stops it. Only the last command may be left running.
pub fn run(cmds: &[Vec<String>]) -> Result<Ran, String> {
    use std::io::Read;
    for (i, c) in cmds.iter().enumerate() {
        let Some((bin, args)) = c.split_first() else { continue };
        let last = i + 1 == cmds.len();
        let mut child = std::process::Command::new(bin)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("{bin}: {e}"))?;
        // Drained on its own thread, so a chatty command never blocks on a full pipe.
        let stderr = child.stderr.take().map(|mut e| {
            std::thread::spawn(move || {
                let mut s = String::new();
                let _ = e.read_to_string(&mut s);
                s
            })
        });
        let deadline = std::time::Instant::now() + if last { RUN_WAIT } else { STEP_WAIT };
        let status = loop {
            match child.try_wait().map_err(|e| format!("{bin}: {e}"))? {
                Some(status) => break status,
                None if std::time::Instant::now() >= deadline && last => {
                    // Reap it when it ends, so it leaves no zombie.
                    std::thread::spawn(move || child.wait());
                    return Ok(Ran::StillRunning);
                }
                None if std::time::Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{bin} took over {}s; the rest was not run", STEP_WAIT.as_secs()));
                }
                None => std::thread::park_timeout(std::time::Duration::from_millis(50)),
            }
        };
        if !status.success() {
            let err = stderr.and_then(|h| h.join().ok()).unwrap_or_default();
            let err = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
            return Err(format!("{bin} failed ({}): {err}", status.code().map_or("signal".into(), |c| c.to_string())));
        }
    }
    Ok(Ran::Done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
    }

    fn row(source: &str, pane: Option<&str>) -> SessionRow {
        SessionRow { id: format!("{source}:x"), source: source.into(), native_id: Some("abc".into()), pane: pane.map(str::to_string), ..Default::default() }
    }

    const LIVE: Liveness = Liveness { running: true, headless: false, waiting: false };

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
        assert_eq!(owner_of(&row("pi", Some(&pane)), &AcpxIndex::default()).badge(), "rex", "any harness in a pane");
        let mut cursor = row("cursor", None);
        cursor.via = Some("cursor".into());
        let Owner::ReadOnly(why) = owner_of(&cursor, &AcpxIndex::default()) else { panic!() };
        assert!(why.contains("started from cursor"), "{why}");
        let mut kid = row("claude", Some(&pane));
        kid.parent_id = Some("claude:p".into());
        assert_eq!(owner_of(&kid, &acpx).badge(), "read-only");
        let mut zed = row("claude", Some(&pane));
        zed.via = Some("zed".into());
        let Owner::ReadOnly(why) = owner_of(&zed, &AcpxIndex::default()) else { panic!("a pane leaked into Zed's environment is not its input") };
        assert!(why.contains("started from zed"), "{why}");
    }

    #[test]
    fn acpx_acts_by_the_records_command_cwd_and_name() {
        let a = AcpxSession { name: Some("rev".into()), agent_command: "grok agent stdio".into(), cwd: "/w".into(), closed: false };
        let o = Owner::Acpx(a);
        // An open record is enough: an idle acpx session at its prompt is the natural one to steer.
        let idle = Liveness::default();
        let base = ["acpx", "--agent", "grok agent stdio", "--cwd", "/w"];
        let with = |rest: &[&str]| [&base[..], rest].concat().iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(plan(&o, &Act::Stop, idle, None), Ok(Plan::Run(vec![with(&["cancel", "-s", "rev"])])));
        assert_eq!(plan(&o, &Act::Steer("hi".into()), idle, None), Ok(Plan::Run(vec![with(&["prompt", "-s", "rev", "--no-wait", "--", "hi"])])));
        assert_eq!(steer_word(&o), "queue", "acpx queues after the turn; it cannot steer one");
        assert!(plan(&o, &Act::Jump, idle, None).unwrap_err().contains("no terminal"));
    }

    #[test]
    fn a_pane_is_typed_into_and_focused() {
        let p = Pane::Rex { server: None, session: Some("s".into()), block: "b".into() };
        let o = Owner::Pane(p);
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(plan(&o, &Act::Jump, LIVE, None), Ok(Plan::Run(vec![v(&["rex", "block", "focus", "-s", "s", "b"])])));
        assert_eq!(plan(&o, &Act::Stop, LIVE, None), Ok(Plan::Run(vec![v(&["rex", "send-key", "-b", "b", "escape"])])));
        assert_eq!(steer_word(&o), "steer");
        assert_eq!(
            plan(&o, &Act::Steer("-s build ls".into()), LIVE, None),
            Ok(Plan::Run(vec![
                v(&["rex", "send", "-b", "b", "--", "-s build ls"]),
                v(&["rex", "send-key", "-b", "b", "enter"]),
            ])),
            "text that looks like a flag follows --"
        );
        let herdr = Owner::Pane(Pane::Herdr { pane: "w1:p2".into() });
        assert!(plan(&herdr, &Act::Jump, LIVE, None).is_err(), "herdr cannot focus by id");
        // herdr's pane id is positional (`herdr pane send-text <PANE_ID> <TEXT>`).
        assert_eq!(
            plan(&herdr, &Act::Steer("-x".into()), LIVE, None),
            Ok(Plan::Run(vec![
                v(&["herdr", "pane", "send-text", "w1:p2", "--", "-x"]),
                v(&["herdr", "pane", "send-keys", "w1:p2", "Enter"]),
            ]))
        );
        let tmux = Owner::Pane(Pane::Tmux { socket: None, pane: "%1".into() });
        let Ok(Plan::Run(cmds)) = plan(&tmux, &Act::Steer("-a".into()), LIVE, None) else { panic!() };
        assert_eq!(cmds[0], v(&["tmux", "send-keys", "-t", "%1", "-l", "--", "-a"]));
    }

    #[test]
    fn a_pane_is_typed_into_only_while_its_harness_runs_reads_the_terminal_and_has_no_card_up() {
        let o = Owner::Pane(Pane::Rex { server: None, session: None, block: "b".into() });
        let steer = Act::Steer("hi".into());
        let gone = plan(&o, &steer, Liveness::default(), None).unwrap_err();
        assert!(gone.contains("not running"), "a pane whose harness exited is a shell now: {gone}");
        let headless = plan(&o, &steer, Liveness { headless: true, ..LIVE }, None).unwrap_err();
        assert!(headless.contains("headless"), "{headless}");
        let card = Liveness { waiting: true, ..LIVE };
        assert!(plan(&o, &steer, card, None).unwrap_err().contains("permission card"), "Enter would answer the card");
        assert!(plan(&o, &Act::Stop, card, None).is_ok(), "Esc on a card dismisses it, which is a stop");
        assert!(plan(&o, &Act::Jump, card, None).is_ok(), "jumping there is how the card gets answered");
    }

    #[test]
    fn headless_harnesses_are_told_by_their_argv() {
        let a = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        for h in [
            "claude -p hi",
            "claude --print",
            "claude --output-format stream-json --input-format stream-json",
            "grok agent stdio",
            "grok agent headless",
            "grok agent serve",
            "grok -p x",
            "grok --single x",
            "grok --prompt-json {}",
            "grok --prompt-file=q.json",
            "claude --output-format=json",
        ] {
            assert!(headless_argv(&a(h)), "{h}");
        }
        for t in ["claude", "claude --resume abc", "grok", "claude --model opus", "-p", "grok --singles"] {
            assert!(!headless_argv(&a(t)), "{t}");
        }
    }

    #[test]
    fn another_machine_runs_over_ssh_quoted_and_copies_its_jump() {
        let p = Pane::Tmux { socket: None, pane: "%1".into() };
        let o = Owner::Pane(p);
        assert_eq!(
            plan(&o, &Act::Jump, LIVE, Some("sab-mini@sab-air")),
            Ok(Plan::Copy("on sab-mini@sab-air: tmux select-window -t '%1' && tmux select-pane -t '%1' && tmux switch-client -t '%1'".into()))
        );
        let Ok(Plan::Run(cmds)) = plan(&o, &Act::Stop, LIVE, Some("sab-mini@sab-air")) else { panic!() };
        assert_eq!(cmds[0][..6], ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=3", "sab-mini@sab-air"].map(String::from));
        assert_eq!(cmds[0][6], "tmux send-keys -t '%1' Escape");
        // The remote shell sees each argument quoted: metacharacters in a message stay text.
        let Ok(Plan::Run(cmds)) = plan(&o, &Act::Steer("it's $(rm -rf ~); ok".into()), LIVE, Some("air")) else { panic!() };
        let line = &cmds[0][6];
        assert_eq!(shlex::split(line).unwrap(), ["tmux", "send-keys", "-t", "%1", "-l", "--", "it's $(rm -rf ~); ok"], "{line}");
    }

    #[test]
    fn run_stops_at_the_first_failure_and_leaves_a_slow_command_running() {
        let a = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        let sh = |script: &str| vec!["sh".to_string(), "-c".into(), script.into()];
        assert_eq!(run(&[a("true"), a("true")]), Ok(Ran::Done));
        let tmp = tempfile::tempdir().unwrap();
        let mark = tmp.path().join("ran");
        let err = run(&[sh("echo nope >&2; exit 3"), vec!["touch".into(), mark.display().to_string()]]).unwrap_err();
        assert_eq!(err, "sh failed (3): nope");
        assert!(!mark.exists(), "the rest is skipped after a failure");
        // A command that writes more than a pipe holds still finishes.
        assert_eq!(run(&[sh("head -c 200000 /dev/zero >&2")]), Ok(Ran::Done));
        let t = std::time::Instant::now();
        assert_eq!(run(&[a("sleep 30")]), Ok(Ran::StillRunning), "the last command is left to finish");
        assert!(t.elapsed() < RUN_WAIT + std::time::Duration::from_secs(2));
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
