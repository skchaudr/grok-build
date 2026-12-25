//! `grok acpx` hands a workflow draft (`N` / `e` on the hub) to a real coding agent.
//!
//! `grok-acpx-acp` is a flow command parser, and a pager started with one `--agent-cmd` talks to that
//! one agent only. With no leader to start a second one, the pager quits and re-execs itself on a
//! Claude agent in the same folder, with the draft in the new composer. Nothing is sent; the
//! workflows hub is still one key away there (F5).

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The draft the re-exec'd pager puts in its first composer. Read and removed once at startup.
const DRAFT_ENV: &str = "GROK_WORKBENCH_DRAFT";
/// Overrides the Claude agent command the hand-off starts.
const CLAUDE_CMD_ENV: &str = "GROK_CLAUDE_AGENT_CMD";
/// The wrapper launch command the quit hint names (see `GROK_RESUME_CMD_ENV`).
const RESUME_CMD_ENV: &str = "GROK_RESUME_CMD";

/// What to exec once the event loop has quit and the terminal is restored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentRelaunch {
    pub agent_cmd: String,
    pub draft: String,
}

static PENDING: Mutex<Option<AgentRelaunch>> = Mutex::new(None);

pub(crate) fn request(relaunch: AgentRelaunch) {
    *PENDING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(relaunch);
}

pub(crate) fn take() -> Option<AgentRelaunch> {
    PENDING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take()
}

/// The draft a hand-off left for this process, once.
pub(crate) fn take_startup_draft() -> Option<String> {
    let draft = std::env::var(DRAFT_ENV).ok().filter(|text| !text.trim().is_empty());
    // SAFETY: read once on the main thread before the event loop starts any other thread that reads env.
    unsafe { std::env::remove_var(DRAFT_ENV) };
    draft
}

/// The Claude agent command to hand a draft to: `GROK_CLAUDE_AGENT_CMD`, else a Claude ACP adapter
/// and the `claude` CLI found on `PATH`, launched the way `gb claude` does. None when there is none.
pub(crate) fn claude_agent_cmd() -> Option<String> {
    if let Some(cmd) = std::env::var(CLAUDE_CMD_ENV).ok().filter(|cmd| !cmd.trim().is_empty()) {
        return Some(cmd);
    }
    let path = std::env::var_os("PATH")?;
    let adapter = ["claude-agent-acp", "claude-acp", "claude-code-acp"]
        .iter()
        .find_map(|name| on_path(&path, name))?;
    let mut cmd = String::from("env -u CLAUDECODE");
    if let Some(claude) = on_path(&path, "claude") {
        cmd.push_str(&format!(" CLAUDE_CODE_EXECUTABLE={}", claude.display()));
    }
    cmd.push_str(&format!(" {}", adapter.display()));
    Some(cmd)
}

fn on_path(path: &OsString, name: &str) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// Replace this process with the pager on `relaunch.agent_cmd`. Returns only on failure.
pub(crate) fn exec(relaunch: &AgentRelaunch) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("--agent-cmd").arg(&relaunch.agent_cmd);
    cmd.env(DRAFT_ENV, &relaunch.draft);
    cmd.env(RESUME_CMD_ENV, "grok claude");
    cmd.env_remove("PAGER");
    eprintln!("Opening Claude with the workflow draft…");
    let _ = io::stdout().flush();
    let _ = io::stderr().flush();
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = cmd.exec();
        Err(io::Error::other(format!("failed to start Claude: {err}")))
    }
    #[cfg(not(unix))]
    {
        #[allow(clippy::disallowed_methods)] // the parent waits and exits with its status
        let status = cmd.status()?;
        std::process::exit(status.code().unwrap_or(0));
    }
}
