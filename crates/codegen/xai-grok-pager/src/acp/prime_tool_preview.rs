use serde_json::{Map, Value};

const MAX_PREVIEW_CHARS: usize = 72;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ToolPreviewKind {
    Python,
    Shell,
}

/// Rewrites `params.update.title` on standard ACP `session/update` tool call
/// messages for Prime sessions so Python and Shell tool calls show a brief,
/// single-line preview derived from `rawInput`.
///
/// Only `params.update.title` is modified; `rawInput`, `rawOutput`, and all
/// other fields remain untouched. Unknown tools, non-matching payloads, and
/// updates without usable `rawInput` are left intact.
pub(crate) fn rewrite_tool_title(message: &mut Value) {
    let Some(root) = message.as_object_mut() else {
        return;
    };

    if let Some(jsonrpc) = root.get("jsonrpc") {
        if jsonrpc.as_str() != Some("2.0") {
            return;
        }
    }

    if root.get("method").and_then(Value::as_str) != Some("session/update") {
        return;
    }

    let Some(update) = root
        .get_mut("params")
        .and_then(Value::as_object_mut)
        .and_then(|params| params.get_mut("update"))
        .and_then(Value::as_object_mut)
    else {
        return;
    };

    let Some(session_update) = update.get("sessionUpdate").and_then(Value::as_str) else {
        return;
    };
    if !matches!(session_update, "tool_call" | "tool_call_update") {
        return;
    }

    let Some(raw_input) = update.get("rawInput").and_then(Value::as_object) else {
        return;
    };
    if raw_input.is_empty() {
        return;
    }

    let existing_title = update.get("title").and_then(Value::as_str);
    let tool_kind = update.get("kind").and_then(Value::as_str);

    let Some(preview_kind) = classify_tool(existing_title, tool_kind) else {
        return;
    };

    let rewritten = match preview_kind {
        ToolPreviewKind::Python => {
            extract_python_source(raw_input).map(|preview| format!("Python · {preview}"))
        }
        ToolPreviewKind::Shell => {
            extract_shell_source(raw_input).map(|preview| format!("Shell · {preview}"))
        }
    };

    if let Some(new_title) = rewritten {
        update.insert("title".to_string(), Value::String(new_title));
    }
}

fn classify_tool(title: Option<&str>, kind: Option<&str>) -> Option<ToolPreviewKind> {
    if let Some(raw_title) = title {
        let normalized = raw_title.trim().to_ascii_lowercase();
        if matches!(
            normalized.as_str(),
            "python cell" | "python_repl" | "python" | "eval python"
        ) {
            return Some(ToolPreviewKind::Python);
        }
        if matches!(normalized.as_str(), "bash" | "shell" | "bash command") {
            return Some(ToolPreviewKind::Shell);
        }
    }

    if kind
        .map(|value| value.trim().eq_ignore_ascii_case("execute"))
        .unwrap_or(false)
    {
        return Some(ToolPreviewKind::Shell);
    }

    None
}

fn extract_python_source(raw_input: &Map<String, Value>) -> Option<String> {
    let code = raw_input.get("code").and_then(Value::as_str)?;
    format_preview(code)
}

fn extract_shell_source(raw_input: &Map<String, Value>) -> Option<String> {
    let args = raw_input.get("args");

    if let Some(command) = raw_input.get("command") {
        if let Some(preview) = extract_command_value(command, args) {
            return Some(preview);
        }
    }

    if let Some(cmd) = raw_input.get("cmd") {
        if let Some(preview) = extract_command_value(cmd, args) {
            return Some(preview);
        }
    }

    None
}

fn extract_command_value(value: &Value, args: Option<&Value>) -> Option<String> {
    match value {
        Value::String(command) => {
            // Require a non-empty command before appending optional args.
            format_preview(command)?;

            let mut combined = command.clone();
            if let Some(Value::Array(arg_values)) = args {
                for arg in arg_values {
                    if let Some(arg_str) = arg.as_str() {
                        combined.push(' ');
                        combined.push_str(arg_str);
                    }
                }
            }
            format_preview(&combined)
        }
        Value::Array(parts) => {
            let mut combined = String::new();
            for part in parts {
                let part_str = part.as_str()?;
                if !combined.is_empty() {
                    combined.push(' ');
                }
                combined.push_str(part_str);
            }
            format_preview(&combined)
        }
        _ => None,
    }
}

fn format_preview(raw: &str) -> Option<String> {
    let mut collapsed = String::new();
    let mut pending_space = false;

    for ch in raw.chars() {
        // Check whitespace before control characters because \n, \r, and \t are both.
        if ch.is_whitespace() {
            if !collapsed.is_empty() {
                pending_space = true;
            }
        } else if ch.is_control() {
            continue;
        } else {
            if pending_space {
                collapsed.push(' ');
                pending_space = false;
            }
            collapsed.push(ch);
        }
    }

    if collapsed.is_empty() {
        return None;
    }

    if collapsed.chars().count() <= MAX_PREVIEW_CHARS {
        return Some(collapsed);
    }

    let mut truncated: String = collapsed.chars().take(MAX_PREVIEW_CHARS - 1).collect();
    while truncated.ends_with(' ') {
        truncated.pop();
    }
    truncated.push('…');
    Some(truncated)
}

#[cfg(test)]
mod tests {
    use super::rewrite_tool_title;
    use serde_json::{Value, json};

    fn session_update_fixture(update: Value) -> Value {
        json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": "sess-prime-1",
                "update": update
            }
        })
    }

    #[test]
    fn rewrites_python_titles_from_raw_input_code() {
        for title in ["Python cell", "python_repl", "python", "Eval python"] {
            let mut msg = session_update_fixture(json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "call-1",
                "title": title,
                "kind": "execute",
                "status": "in_progress",
                "rawInput": {
                    "code": "import math\nprint(math.sqrt(144))\n",
                    "command": "ignored-shell-fallback"
                },
                "rawOutput": {
                    "stdout": "12.0\n"
                }
            }));

            rewrite_tool_title(&mut msg);

            assert_eq!(
                msg["params"]["update"]["title"],
                "Python · import math print(math.sqrt(144))"
            );
            assert_eq!(
                msg["params"]["update"]["rawInput"]["code"],
                "import math\nprint(math.sqrt(144))\n"
            );
            assert_eq!(msg["params"]["update"]["rawOutput"]["stdout"], "12.0\n");
        }
    }

    #[test]
    fn rewrites_shell_titles_from_command_and_cmd() {
        let mut bash_msg = session_update_fixture(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call-2",
            "title": "bash",
            "rawInput": {
                "command": "cargo test -p xai-grok-pager",
                "cmd": "ignored"
            }
        }));
        rewrite_tool_title(&mut bash_msg);
        assert_eq!(
            bash_msg["params"]["update"]["title"],
            "Shell · cargo test -p xai-grok-pager"
        );

        let mut shell_msg = session_update_fixture(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call-3",
            "title": "shell",
            "rawInput": {
                "cmd": "git status --short"
            }
        }));
        rewrite_tool_title(&mut shell_msg);
        assert_eq!(
            shell_msg["params"]["update"]["title"],
            "Shell · git status --short"
        );

        let mut bash_cmd_msg = session_update_fixture(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call-4",
            "title": "Bash command",
            "rawInput": {
                "command": "ls",
                "args": ["-la", "src"]
            }
        }));
        rewrite_tool_title(&mut bash_cmd_msg);
        assert_eq!(
            bash_cmd_msg["params"]["update"]["title"],
            "Shell · ls -la src"
        );
    }

    #[test]
    fn rewrites_execute_kind_with_shell_args() {
        let mut msg = session_update_fixture(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call-5",
            "title": "Run command",
            "kind": "execute",
            "rawInput": {
                "cmd": ["rg", "-n", "rewrite_tool_title", "crates"]
            }
        }));

        rewrite_tool_title(&mut msg);

        assert_eq!(
            msg["params"]["update"]["title"],
            "Shell · rg -n rewrite_tool_title crates"
        );
    }

    #[test]
    fn rewrites_tool_call_update_when_raw_input_matches() {
        let mut msg = session_update_fixture(json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "call-6",
            "title": "Python cell",
            "status": "completed",
            "rawInput": {
                "code": "sum(range(10))"
            },
            "rawOutput": {
                "result": "45"
            }
        }));

        rewrite_tool_title(&mut msg);

        assert_eq!(msg["params"]["update"]["title"], "Python · sum(range(10))");
        assert_eq!(msg["params"]["update"]["rawOutput"]["result"], "45");
    }

    #[test]
    fn leaves_arbitrary_tools_with_cmd_or_code_intact() {
        let mut arbitrary_cmd = session_update_fixture(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call-7",
            "title": "mcp_device_control",
            "kind": "other",
            "rawInput": {
                "cmd": "reboot"
            }
        }));
        let before_cmd = arbitrary_cmd.clone();
        rewrite_tool_title(&mut arbitrary_cmd);
        assert_eq!(arbitrary_cmd, before_cmd);

        let mut arbitrary_code = session_update_fixture(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call-8",
            "title": "format_snippet",
            "kind": "edit",
            "rawInput": {
                "code": "fn main() {}"
            }
        }));
        let before_code = arbitrary_code.clone();
        rewrite_tool_title(&mut arbitrary_code);
        assert_eq!(arbitrary_code, before_code);
    }

    #[test]
    fn leaves_empty_or_missing_raw_input_and_replay_intact() {
        let mut empty_raw = session_update_fixture(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call-9",
            "title": "Python cell",
            "rawInput": {}
        }));
        let before_empty = empty_raw.clone();
        rewrite_tool_title(&mut empty_raw);
        assert_eq!(empty_raw, before_empty);

        let mut blank_code = session_update_fixture(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call-10",
            "title": "Python cell",
            "rawInput": {
                "code": " \n\t\r\u{0000}\u{001b} "
            }
        }));
        let before_blank = blank_code.clone();
        rewrite_tool_title(&mut blank_code);
        assert_eq!(blank_code, before_blank);

        let mut replay_without_raw_input = session_update_fixture(json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "call-11",
            "title": "Bash command",
            "status": "completed"
        }));
        let before_replay = replay_without_raw_input.clone();
        rewrite_tool_title(&mut replay_without_raw_input);
        assert_eq!(replay_without_raw_input, before_replay);
    }

    #[test]
    fn ignores_non_standard_methods_and_other_session_updates() {
        let mut ext_update = json!({
            "jsonrpc": "2.0",
            "method": "_x.ai/session/update",
            "params": {
                "sessionId": "sess-prime-1",
                "update": {
                    "sessionUpdate": "tool_call",
                    "title": "bash",
                    "rawInput": { "command": "echo hi" }
                }
            }
        });
        let before_ext = ext_update.clone();
        rewrite_tool_title(&mut ext_update);
        assert_eq!(ext_update, before_ext);

        let mut non_tool_update = session_update_fixture(json!({
            "sessionUpdate": "agent_message_chunk",
            "title": "bash",
            "rawInput": { "command": "echo hi" }
        }));
        let before_chunk = non_tool_update.clone();
        rewrite_tool_title(&mut non_tool_update);
        assert_eq!(non_tool_update, before_chunk);
    }

    #[test]
    fn collapses_whitespace_strips_controls_preserves_utf8_and_caps_at_72_chars() {
        let mut control_and_utf8 = session_update_fixture(json!({
            "sessionUpdate": "tool_call",
            "title": "bash",
            "rawInput": {
                "command": "  echo\t\t'héllo\u{0000} 世界\u{0007} 🚀'\r\n&&   pwd  "
            }
        }));
        rewrite_tool_title(&mut control_and_utf8);
        assert_eq!(
            control_and_utf8["params"]["update"]["title"],
            "Shell · echo 'héllo 世界 🚀' && pwd"
        );

        let exact_72 = "é".repeat(72);
        let mut exact_msg = session_update_fixture(json!({
            "sessionUpdate": "tool_call",
            "title": "python",
            "rawInput": { "code": exact_72 }
        }));
        rewrite_tool_title(&mut exact_msg);
        let exact_title = exact_msg["params"]["update"]["title"].as_str().unwrap();
        let exact_preview = exact_title.strip_prefix("Python · ").unwrap();
        assert_eq!(exact_preview.chars().count(), 72);
        assert!(!exact_preview.ends_with('…'));

        let long_utf8 = "界".repeat(80);
        let mut long_msg = session_update_fixture(json!({
            "sessionUpdate": "tool_call",
            "title": "python",
            "rawInput": { "code": long_utf8 }
        }));
        rewrite_tool_title(&mut long_msg);
        let long_title = long_msg["params"]["update"]["title"].as_str().unwrap();
        let long_preview = long_title.strip_prefix("Python · ").unwrap();
        assert_eq!(long_preview.chars().count(), 72);
        assert!(long_preview.ends_with('…'));
        assert_eq!(long_preview.trim_end_matches('…').chars().count(), 71);
    }
}
