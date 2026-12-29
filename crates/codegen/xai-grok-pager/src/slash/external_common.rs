//! Common slash commands offered for every external ACP agent (`grok pi`, `grok claude`, DSH).
//!
//! When the agent does not advertise a name, an unsupported stub stays in the menu and
//! returns a visible notice instead of falling back to Grok builtins.

use super::command::{CommandExecCtx, CommandProvenance, CommandResult, SlashCommand};

/// Names always listed for external-agent sessions. `/model` is handled by the pager's
/// model picker (ACP `model` config); it is not stubbed here.
pub const COMMON_EXTERNAL_AGENT_COMMANDS: &[&str] = &[
    "usage",
    "context",
    "compact",
    "model",
    "login",
];

/// Commands that get an unsupported stub when the agent does not advertise them.
pub const EXTERNAL_COMMON_STUB_COMMANDS: &[&str] = &["usage", "context", "compact", "login"];

/// Short agent name from an `--agent-cmd` line, for notices when the session reports no agent name.
/// Skips a leading `env`, its `VAR=value` pairs and `-u NAME` unsets, takes the program's basename, and drops an `-acp` / `-code-acp` suffix.
pub fn agent_label_from_cmd(cmd: &str) -> Option<String> {
    let mut words = cmd.split_whitespace().peekable();
    if words.peek() == Some(&"env") {
        words.next();
    }
    let mut program = None;
    while let Some(w) = words.next() {
        if matches!(w, "-u" | "--unset") {
            words.next(); // `env -u NAME` takes an argument
        } else if !w.contains('=') && !w.starts_with('-') {
            program = Some(w);
            break;
        }
    }
    let program = program?;
    let base = program.rsplit('/').next().unwrap_or(program);
    let label = base
        .strip_suffix("-code-acp")
        .or_else(|| base.strip_suffix("-acp"))
        .unwrap_or(base);
    (!label.is_empty()).then(|| label.to_string())
}

/// True when an external-agent label names a Claude ACP host (`claude`, `claude-agent`, `claude-code`, …).
pub fn is_claude_label(label: Option<&str>) -> bool {
    // Also the adapter's own name, `@agentclientprotocol/claude-agent-acp`.
    label.is_some_and(|l| {
        let name = l.rsplit('/').next().unwrap_or(l);
        name.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("claude"))
    })
}

/// True when the agent's process holds one active session: `grok-pi` (grok-pi-acp). `pi` (pi-acp) starts one Pi per session.
pub fn is_single_session_host(label: Option<&str>) -> bool {
    label.is_some_and(|l| {
        l.rsplit('/')
            .next()
            .unwrap_or(l)
            .eq_ignore_ascii_case("grok-pi")
    })
}

/// True when an external-agent label names Pi: `pi` (pi-acp, and Pi's own session info) or `grok-pi` (grok-pi-acp).
pub fn is_pi_label(label: Option<&str>) -> bool {
    label.is_some_and(|l| {
        let name = l.rsplit('/').next().unwrap_or(l);
        name.eq_ignore_ascii_case("pi") || name.eq_ignore_ascii_case("grok-pi")
    })
}

/// True when an external-agent label names Prime Agent: `prime`, `prime-agent`, or a path to `prime-acp`.
pub fn is_prime_label(label: Option<&str>) -> bool {
    label.is_some_and(|l| {
        let name = l.rsplit('/').next().unwrap_or(l);
        name.eq_ignore_ascii_case("prime") || name.eq_ignore_ascii_case("prime-agent")
    })
}

/// Pager builtins that stay forwarded to a Claude session as typed text, so the Claude CLI answers instead.
/// `/hooks`, `/plugin(s)`, `/marketplace` need grok-only ACP methods (`x.ai/hooks/list`, ...) and the CLI prints
/// "isn't available in this environment"; `/effort` needs model effort metadata the adapter doesn't send
/// (it exposes effort as a separate config option), so the CLI applies the level.
const CLAUDE_FORWARDED_BUILTINS: &[&str] = &["effort", "hooks", "plugin", "plugins", "marketplace"];

pub fn claude_forwards_builtin(token: &str) -> bool {
    CLAUDE_FORWARDED_BUILTINS
        .iter()
        .any(|n| n.eq_ignore_ascii_case(token))
}

fn description_for(name: &str) -> &'static str {
    match name {
        "usage" => "View token and cost usage",
        "context" => "View context window usage",
        "compact" => "Compact the conversation context",
        "login" => "Log in or re-authenticate",
        _ => "Agent command",
    }
}

/// Placeholder slash command shown when an external agent has not advertised the name.
pub struct UnsupportedExternalSlashCommand {
    name: String,
    agent_label: String,
}

impl UnsupportedExternalSlashCommand {
    pub fn new(name: &str, agent_label: &str) -> Self {
        Self {
            name: name.to_string(),
            agent_label: agent_label.to_string(),
        }
    }
}

impl SlashCommand for UnsupportedExternalSlashCommand {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> &str {
        description_for(&self.name)
    }

    fn provenance(&self) -> CommandProvenance {
        CommandProvenance::Shell
    }

    fn usage(&self) -> &str {
        &self.name
    }

    fn run(&self, _ctx: &mut CommandExecCtx, _args: &str) -> CommandResult {
        CommandResult::Message(format!(
            "/{} is not supported by {}",
            self.name,
            self.agent_label
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::model_state::ModelState;
    use crate::app::bundle::BundleState;
    use crate::slash::command::CommandExecCtx;

    #[test]
    fn is_claude_label_covers_shipped_labels() {
        assert!(is_claude_label(Some("claude")));
        assert!(is_claude_label(Some("claude-agent")));
        assert!(is_claude_label(Some("claude-code")));
        assert!(is_claude_label(Some("@agentclientprotocol/claude-agent-acp")));
        assert!(is_claude_label(Some("Claude Agent")));
        assert!(!is_claude_label(Some("pi")));
        assert!(!is_claude_label(None));
        assert!(!is_claude_label(Some("grok-pi")));
        assert!(is_pi_label(Some("pi")));
        assert!(is_pi_label(Some("grok-pi")));
        assert!(is_pi_label(agent_label_from_cmd("/opt/bin/grok-pi-acp").as_deref()));
        assert!(!is_pi_label(Some("claude-agent")));
        assert!(!is_pi_label(None));
    }

    /// The `grok claude` command line must resolve to a Claude label: the context-tally guard in `dispatch/prompt.rs` keys on it.
    #[test]
    fn grok_claude_agent_cmd_resolves_to_a_claude_label() {
        let cmd = "env -u CLAUDECODE CLAUDE_CODE_EXECUTABLE=/Users/u/.local/bin/claude /Users/u/.local/bin/claude-agent-acp";
        assert!(is_claude_label(agent_label_from_cmd(cmd).as_deref()));
    }

    #[test]
    fn claude_forwards_effort_and_extension_modals_only() {
        for t in ["effort", "Effort", "hooks", "plugin", "plugins", "marketplace"] {
            assert!(claude_forwards_builtin(t), "{t}");
        }
        for t in ["model", "new", "copy", "export", "settings", "fork"] {
            assert!(!claude_forwards_builtin(t), "{t}");
        }
    }

    #[test]
    fn agent_label_from_cmd_names_the_program() {
        assert_eq!(
            agent_label_from_cmd("env CLAUDE_CODE_EXECUTABLE=/usr/bin/claude /home/u/.local/bin/claude-acp"),
            Some("claude".to_string())
        );
        assert_eq!(
            agent_label_from_cmd("env -u CLAUDECODE CLAUDE_CODE_EXECUTABLE=/Users/sab-mini/.local/bin/claude /Users/sab-mini/.local/bin/claude-agent-acp"),
            Some("claude-agent".to_string())
        );
        assert_eq!(
            agent_label_from_cmd("env -u FOO -u BAR claude-acp"),
            Some("claude".to_string())
        );
        assert_eq!(agent_label_from_cmd("pi-acp"), Some("pi".to_string()));
        assert_eq!(agent_label_from_cmd("claude-code-acp"), Some("claude".to_string()));
        assert_eq!(
            agent_label_from_cmd("env DSH_ACP_MODEL=x dsh --profile acp-enhanced"),
            Some("dsh".to_string())
        );
        assert_eq!(agent_label_from_cmd("cursor-agent acp"), Some("cursor-agent".to_string()));
        assert_eq!(agent_label_from_cmd("  "), None);
    }

    #[test]
    fn unsupported_stub_message_names_the_agent() {
        let cmd = UnsupportedExternalSlashCommand::new("usage", "pi");
        let models = ModelState::default();
        let bundle = BundleState::default();
        let mut ctx = CommandExecCtx {
            models: &models,
            session_id: None,
            bundle_state: &bundle,
            screen_mode: crate::app::ScreenMode::Fullscreen,
            billing_surface_visible: false,
            usage_command_visible: false,
            pager_state: crate::settings::PagerLocalSnapshot::default(),
        };
        let result = cmd.run(&mut ctx, "");
        assert!(matches!(
            result,
            CommandResult::Message(msg) if msg == "/usage is not supported by pi"
        ));
    }
}
