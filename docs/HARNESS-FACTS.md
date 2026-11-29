# Harness facts

One place for per-harness facts that agents keep rediscovering. Check here before researching; update here when you learn something. Every row names its source and whether it was **live**-tested, read from **code/schema**, or only **documented**.

Last updated 2026-11-29.

## Session logs

| Harness | Path |
|---|---|
| Claude Code | `~/.claude/projects/*/*.jsonl` |
| Pi | `~/.pi/agent/sessions/**/*.jsonl` (the mini has almost no tool calls; the Air has real ones) |
| Codex | `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` (the 2026-11-03 rollout on the mini is plain) or `.jsonl.zst` (`zstd -dc`), also `archived_sessions` |
| Cursor | `~/.cursor/projects/*/agent-transcripts/**/*.jsonl` |
| Grok | `~/.grok/sessions/<cwd>/<id>/updates.jsonl` (`rawInput`) |

## Per-call intent field (what the call is for)

Sampled 2026-10-26 from real logs on the mini.

| Harness | Field | Populated | Tools |
|---|---|---|---|
| Claude Code | `input.description` | ~78% of Bash; Agent/Monitor 100% | Bash, Agent, Monitor; not Edit/Write/Read |
| Cursor | `input.description` | 99.6% of Shell | Shell, Task, Subagent |
| Grok | `rawInput.description` | 100% | run_terminal_command |
| Codex | `justification` | ~1-2.5% | exec_command; reasoning `summary` items (~21%) are not tied to a call id |
| Pi | `task_name` | only with the pi-grok-bash extension | bash |

## Pi tool-call argument shapes

| Tool | Shape | Source | Status |
|---|---|---|---|
| `edit` | `{path, edits: [{oldText, newText}]}`; legacy top-level `{path, oldText, newText}` also accepted and normalized | Pi 1.4.0 `dist/core/tools/edit.js:5-30` (same in 1.3.0); legacy `dist/bundle/chunks/chunk-66G7ITPS.js:759`; grok-pi `pi-grok-adapter/src/tool_projection.rs:93-111` (also accepts `old_text`/`new_text`, `filePath`/`file_path`/`target_file`) | code/schema + real Air log (2026-07-06) |
| `write` | `{path, content}` | Pi `dist/core/tools/write.js:8-11`; adapter `tool_projection.rs:110` | code/schema + real Air log (2026-07-27) |
| `bash` | `{command, task_name?}` (`task_name` from pi-grok-bash) | adapter `tool_projection.rs:349, 402-413, 455`; `background_bash_bridge.rs:237-240` (`description` first, then `task_name`) | code + real Air log (2026-10-25) |

Pi paths are under `~/.pi/agent/install/releases/<ver>/node_modules/@earendil-works/pi-coding-agent/`.

## Codex code-mode `exec` arguments

A code-mode `exec` call's arguments are one JS string, not an object; shell commands sit inside it as `exec_command({cmd: "..."})`, possibly several per script. grok-traces reads the first `cmd` string (`classify.rs` `codemode_command`) and appends `+N` for the rest. Lines indexed before 2026-11-11 keep the JS's first line.

## Terminal colour markers (2026-11-11, Mini and sab-air)

- Rex sets `TERM_PROGRAM=rex`, `COLORTERM=truecolor`, `REX_SESSION`, `REX_BLOCK`.
- herdr sets `HERDR_ENV=1`, `TERM=xterm-256color`, `COLORTERM=truecolor`.
- ssh drops `COLORTERM`, so a remote shell reads as 256 colours.
- The pager treats `TERM_PROGRAM=rex`, `REX_SESSION` or `HERDR_ENV` as truecolor (`xai-grok-pager-render/src/theme/color_support.rs` `truecolor_marker`).

## Pre-tool hooks: blocking a call

| Harness | Hook | Deny output | Reason reaches model? | Source | Status |
|---|---|---|---|---|---|
| Claude Code | `PreToolUse` | stdout `{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"…"}}`, exit 0 | not proven in any repo | `~/.claude/hooks/guard-bash.sh`; `docs/traces/MAP.md` hooks row 5 (5 hook-denied calls on the mini, 2026-10-21) | **live** (denials fire) |
| Codex | `PreToolUse` (shell only) in `~/.codex/hooks.json` | stdout `{"decision":"deny","reason":"…"}`, exit 2 | not proven | `skchaudr/agent-harness-hooks` `adapters/grok_codex/entry.py:46-48`, `docs/02-adapter-grok-codex.md:45-52` | documented; offline test only (`scripts/test-hook.sh:51`) |
| Pi | extension `pi.on("tool_call")` | return `{ block: true, reason }` (undefined = allow) | not proven | `agent-harness-hooks` `adapters/pi/extension.template.ts:11-16`, `docs/04-adapter-pi.md:19-24`; Pi `docs/extensions.md` | documented |
| Cursor | `preToolUse` / `beforeShellExecution` in `~/.cursor/hooks.json` | **no deny path exists anywhere**; all local hooks reply `{"permission":"allow"}` (`xai-grok-traces/src/bin/grok-traces.rs:59-65`; Orca `cursor-hook.sh` cannot deny via stdout) | n/a | allow path: `MAP.md` (CLI works, app unverified) | allow **live** (CLI); deny unknown |
| Grok | `PreToolUse`, `SubagentStart`, `SubagentStop` in `~/.grok/hooks/traces.json` (all `grok-traces hook grok`, registered 2026-11-01) | not checked; capture-only | not checked | `async: true` is ignored by grok (`xai-grok-hooks/src/config.rs:101-111` has no such field); hooks run synchronously, so PreToolUse adds a process spawn before each tool (`xai-grok-hooks/src/dispatcher.rs:320-340`, `xai-grok-shell/src/session/acp_session_impl/tool_calls.rs:1310-1320`). PreToolUse payload `toolUseId`, `toolName`, `toolInput` (`xai-grok-hooks/src/event.rs:474-480`, camelCase), fired at `tool_calls.rs:2798`; `xai-grok-traces/src/hook.rs:26` `TOOL_USE_ID` aliases cover `toolUseId` | code; not run live |

Open: for every harness, one live session proving the deny **reason** reaches the model and the model retries.

## Codex hooks (live feed)

Codex 0.163.0 on both Macs. Read from code/schema 2026-11-09 (openai/codex `9f04d88`) and Codex's own `hooks/list`; **no live Codex turn has fired them yet**.

- **Trust gate.** A `~/.codex/hooks.json` hook runs only if `config.toml` has `[hooks.state."<hooks.json path>:<event>:<group>:<handler>"]` with `trusted_hash` equal to its current hash and `enabled` not `false` (`codex-rs/hooks/src/engine/discovery.rs:811-924`). Untrusted hooks are skipped silently; `codex --dangerously-bypass-hook-trust` is the only bypass. The hash is over a normalized TOML identity (`discovery.rs:972-998`), so read it, do not compute it: `codex app-server` JSON-RPC `initialize` then `hooks/list` (`{"cwds":[...]}`) returns each hook's `key`, `currentHash`, `trustStatus`, `enabled` without starting a thread.
- **Keys are positions.** Inserting a group shifts every later key: old trust entries then point at different hooks (`modified`), and the moved hooks become `untrusted`. Re-run `hooks/list` after any hooks.json edit.
- **2026-11-09 state.** The mini's six `grok-traces hook codex` hooks were `untrusted`/`modified` (so zero Codex receipts ever); now trusted+enabled (backup `~/.codex/config.toml.bak-2026-11-09`). sab-air's were already trusted; `session_start`, `user_prompt_submit` and `stop` are trusted but **disabled** there (a `/hooks` toggle), left as found.
- **Events.** PreToolUse, PermissionRequest, PostToolUse, PreCompact, PostCompact, SessionStart, SessionEnd, SubagentStart, SubagentStop, Interrupt, UserPromptSubmit, Stop. No `PostToolUseFailure`: the hooks.json entries under it never run.
- **Payload** (`codex-rs/hooks/schema/generated/*.command.input.schema.json`): Claude's snake_case names. Every event: `session_id`, `transcript_path`, `cwd`, `hook_event_name`, `model`, `permission_mode`; tool events add `turn_id`, `tool_name`, `tool_use_id`, `tool_input`; PostToolUse adds `tool_response`; Stop adds `last_assistant_message`; SubagentStop adds `agent_id`, `agent_transcript_path`.
- **Tool names** (`codex-rs/core/src/tools/hook_names.rs`): shell is `Bash` (`tool_input.command`), patches `apply_patch` (matcher aliases `Write`, `Edit`), spawns `spawn_agent` (alias `Agent`), MCP `mcp__<server>__<tool>`.
- **Ids.** `tool_use_id` is the call id (`core/src/tools/registry.rs:150`). In code mode the model calls an `exec` JavaScript tool (`custom_tool_call`); each nested call gets `call_id = "exec-<uuid>"` (`core/src/tools/code_mode/delegate.rs:323`), which is also the rollout's `item_completed` item id. grok-traces skips `exec`/`wait` wrapper receipts (`merge.rs` `receipt_signals`).
- **Rollout content.** `event_msg` `item_completed` items: `UserMessage`, `AgentMessage`, `Reasoning` (encrypted, `summary_text` usually empty, item spans ~1 ms so no thinking time), `CommandExecution` (`command` argv, `aggregated_output`, `exit_code`), `FileChange` (`changes` by path), `McpToolCall`, `WebSearch`. A call's item lands only when it finishes; there is no `item_started`, so a running call is known from its hook alone.
- **Phoenix.** No otel config in `~/.codex/config.toml`; the live feed does not query Phoenix for Codex.

## Pi extension result (live feed)

`tool_execution_end` carries `result` (`AgentToolResult`: `{content: [{type: "text", text}], details?}`), `isError`, `durationMs?`, `parentToolCallId?` (Pi `dist/core/extensions/types.d.ts:872-882`). `~/.pi/agent/extensions/traces.ts` forwards the text blocks' first 1024 chars as `result` (2026-11-09, both Macs identical, backups `traces.ts.bak-2026-11-09`); a driven `tool_execution_end` landed in `trace_receipts` with a 1024-char `result`.

## Grok subagent hooks

Read from code 2026-11-01; not run live.

- `SubagentStart` fires in the parent session when a subagent is spawned: `xai-grok-shell/src/session/acp_session_impl/updates.rs:726` (`SubagentSpawned` arm, line 655). Payload `subagentId`, `subagentType`, `description` (`xai-grok-hooks/src/event.rs:551-558`).
- `agent/subagent/mod.rs` fires no command hook. Line 190 is a doc comment on `client_hooks` (the ACP client path, which `has_enabled_hooks_for` at `session/acp_session/hooks.rs:168-176` also checks); lines 1812-1834 only build cancel messages.
- `SubagentStop` has no observe fire site. The `SubagentFinished` arm (`updates.rs:747-823`) fires nothing. The only fire is the child's turn-end gate, `session/acp_session_impl/stop_gate.rs:242` (phase `Gate`, `stop_gate.rs:209`), which runs only when a `SubagentStop` hook is registered. The child gets the parent's registry (`handle_request.rs:1663`), so the `traces.json` `SubagentStop` entry runs there as a gate. Empty stdout falls back to the exit code (`xai-grok-hooks/src/runner/command.rs:810-825`), so the capture hook does not block the stop.
- `subagentId` = child `session_id`: the child's `SessionId` is `request.id` (`agent/subagent/handle_request.rs:948`), its `SessionInfo.id` (`:954`), and the envelope's `session_id` is `session_info.id` (`session/acp_session/hooks.rs:151`, `acp_session.rs:1213-1215`). So child tool rows keyed on `session_id` match `subagentId`.

## Pi workflow packages

Both installed on the Air and on the mini (mini: pi-workflows 0.17.7, pi-extensible-workflows 6.2.2, `ls ~/.pi/agent/npm/node_modules/`, checked 2026-10-26) under `~/.pi/agent/npm/node_modules/`. Air `~/.pi/agent/settings.json` excludes pi-extensible-workflows' `-dist/src/index.js` (the entry that registers `workflow`).

| | pi-extensible-workflows (6.2.2 on Air; 6.3.0 on npm) | @osolmaz/pi-workflows (0.17.7) |
|---|---|---|
| Workflow format | inline JS: `workflow` tool with `name` + `script` or `scriptPath` (`README.md:21-35`) | `.pi/workflows/<name>.workflow.ts` (project) or `~/.pi/agent/workflows/` (global); `defineWorkflow({name, startAt, nodes, edges})` + `agent({prompt, expectedOutput})` (`README.md:94-115`, `examples/workflows/echo.workflow.ts`) |
| Launch | tool `workflow` (background unless `foreground: true`); slash `/workflow`, `/scout`, `/oracle`, `/review`, `/parallel-review`, `/review-loop`, `/deep-research` (`dist/src/host-navigator.js:1136`) | `/workflow <name-or-path> [task or --input-json]` (`src/extension/index.ts:359`); `workflow` tool with actions list/start/status/pause/resume/cancel/answer/update/submit (`index.ts:542`); `/workflow-channel`, `/resource-manager`, `/piw` |
| Tools registered | `workflow`, `workflow_status`, `workflow_retry`, `workflow_resume`, `workflow_respond`, `workflow_stop`, `workflow_catalog`, `workflow_result`, `agent`, `get_subagent_result`, `steer_subagent`, `subagents_*` (`dist/src/index.js`, `dist/src/host.js:32`) | `workflow` |
| Progress / state | `~/.pi/workflows/projects/<slug-hash>/sessions/<sessionId>/runs/<runId>/{state,journal,snapshot,result,summary}.json`, `workflow.js`, `evidence/` (`dist/src/index.js:428-437, 1581`); widget messages `customType: "workflow"` (`dist/src/host.js:147`) | `~/.pi/agent/workflows/state.sqlite` via a global server (`README.md:79, 236-241`); viewers `pi-workflows view`, `runs`, `view --once`; progress `session-run-adapter.ts:176-192` |

Sources: package files on the Air (read 2026-10-26). Status: pi-workflows launched live on the mini, see the smoke section below; pi-extensible-workflows not launched.

**Duplicate `workflow` tool.** Both packages register `workflow` unconditionally (`dist/src/index.js:13773`; `src/extension/index.ts:542`). Pi's `detectExtensionConflicts` (`resource-loader.js:974-987`, read from Pi 1.2.0 on the mini) records a diagnostic and does not throw. The `pi --mode rpc` exit was observed live on 2026-10-13 with pi-extensible-workflows 6.2.0 (`OBSERVATIONS.md:587`, workaround `PI_ACP_PI_COMMAND` pointing at a `pi -ne` wrapper); not re-run on Pi 1.4.0. grok-pi's gate: `pi -ne --mode rpc --extension <bundle>` exits 0 (grok-pi `AGENTS.md:151`).

## Pi DAG + subagent smoke (2026-10-26, mini)

Pi 1.4.0, pi-subagents 0.82.1, pi-workflows 0.17.7, model cliproxy/gemini-3.8-flash-high. Details: `docs/traces/SMOKE-pi-dag.md`.

- Mini `settings.json` already excludes pi-extensible-workflows' `-dist/src/index.js`; `pi -p "reply with the single word PONG"` printed `PONG`, stderr only `Warning: No models match pattern "openai-codex/gpt-5.3-codex-spark"`, no duplicate-tool diagnostic. Not tested without the exclusion.
- pi-workflows failed on the mini until `@earendil-works/pi-ai`, `pi-coding-agent`, `pi-tui` were resolvable from `~/.pi/agent/npm/node_modules/`: `/workflow smoke` raised `ERR_MODULE_NOT_FOUND ... '@earendil-works/pi-ai' imported from .../@osolmaz/pi-workflows/src/builtins/pi-agent-group.ts` (`notify` event, rpc log). Peer deps are not auto-installed there (Air has them). Fix applied: three symlinks into `~/.pi/agent/install/releases/1.4.0/node_modules/@earendil-works/`, then `pi-workflows server stop`.
- `pi -p "/workflow smoke"` (before the symlink fix) exits 0 with empty stdout and creates no run (`pi-workflows runs`: "No workflow runs found."). Not retried after the fix. `pi --mode rpc` + `{"type":"prompt","message":"/workflow smoke"}` drives the run to completion with no TUI.
- `pi-workflows` is not on PATH; use `node ~/.pi/agent/npm/node_modules/@osolmaz/pi-workflows/dist/viewer/cli.js runs|view <id> --once`.
- An agent node with `allowedTools: ["subagent"]` can call `subagent` (async), poll `status`, and `workflow submit` the child's text; the compute node then saw it. Run `20261027T045847071Z-smoke-0bab5a31`: A and B ok, output `{"ok":true}`. Child run `a95d5e16-e6fe-4487-95ee-738c5f3b1501` ran in its own session file (`pi-subagent-session-*/<id>/run-0/session.jsonl`, session id `01a17bb9-c7ae-...` vs origin `01a17bb9-9ae6-...`), result `PONG`.
- Custom agent `tools: codemode, read` works in an async child: session shows a `codemode` toolCall (`tools.read({path:"README.md"})`) and the child returned `# smoke` (run `d48ed040-7a83-4fd4-8da2-49be24be90d7`).
- **Correction to `tools: inherit`:** in a project agent file `.pi/agents/*.md`, `tools: inherit` does NOT give Pi's builtins. The async child (run `71f80371-7877-4a90-93e5-1ba70784f581`) had only `contact_supervisor` and reported the `workflow` tool missing. `inherit` is valid only as a builtin override value (`docs/agents.md:246`, `src/agents/agents.js:1183`); the custom-agent path reads `frontmatter.tools` as a literal list (`agents.js:1922`). Omit `tools` to get builtins plus ambient extensions in an async child.
- A pi-subagents async child can start its own pi-workflows run: with `tools` omitted, child `5b647ca0-b884-43ef-bb59-2be21679cd21` called `workflow list`, started `echo`; `pi-workflows runs` shows run `20261027T050605717Z-echo-662e1b6c` with `originSessionId` `01a17bbe-4416-73a2-bb98-f6e4d9990503` = the child's session id (session header). Output `{"reply":"PONG"}` (sqlite `node_attempts`/`blobs`, queried by the child).
- A killed parent does not stop a detached async child (runner pid 1293 stayed alive, blocked on `contact_supervisor`); kill the runner pid from `status.json`.
- Whether any harness runs its hook in a sandbox that blocks Unix-socket `sendto` (the `grok-traces` wake datagram): unknown, not tested. A blocked send is swallowed; viewers fall back to their 2 s timer.

## grok claude: slash commands go through the model (open gap, 2026-11-14)

Sab, 2026-11-14: "grok claude does not handle slash commands intelligently or gracefully. If I want to make a deterministic change like changing effort level, it HAS to go the model first, it gets queued".

- Seen the same day: `/effort high` typed in a `grok claude` session while a turn was running was queued, then delivered to Claude as part of the next turn (a `<command-name>/effort</command-name>` block), not applied on the spot.
- A direct path already exists for the same setting: the Claude settings rows (`settings/claude.rs`: mode, model, effort, fast, agent) send `session/set_config_option` through `Effect::SetClaudeOption` with no model turn.
- Not traced yet: where the pager decides to forward a typed `/effort` (and the other Claude commands that only change a setting) as prompt text instead of using that path.

## Claude plan usage (5h / 7d) without a turn (2026-11-15)

- The Claude Agent SDK `query()` object has `usage_EXPERIMENTAL_MAY_CHANGE_DO_NOT_RELY_ON_THIS_API_YET()` (control request `get_usage`). Measured on the Mini with no prompt sent: 1.8 s, returns `rate_limits.five_hour` / `seven_day` `{utilization, resets_at}` from `GET /api/oauth/usage`. It does not need interactive Claude Code running.
- `claude-agent-acp` 0.76.0 never calls it; it only forwards `rate_limit_event` after a turn (`dist/acp-agent.js:4285`). The `~/.cache/claude-status` files come only from the TUI statusline command and can be stale (cstat said 5h 9% while `get_usage` said 12%).
- `ccusage` reads local transcripts (tokens/cost); it has no plan percent or reset time.
- Details: `docs/SCOUT-claude-usage-freshness-2026-11-15.md`.

## Claude running and background tool calls (2026-11-16)

Read from code, live receipts and transcripts on the Mini; no `grok claude` screen was driven. Details: `docs/INVESTIGATE-running-tool-visibility-2026-11-16.md`.

- **Transcript timing.** A Claude `tool_use` line is on disk while the call runs (live test: a 7 s Bash call found its own command in the session jsonl mid-call). The `tool_result` line comes at the end.
- **Hook payloads.** `PreToolUse` fires at call start with `tool_name`, `tool_input` (`command`, `description`, `timeout`), `tool_use_id`. `PostToolUse` carries `duration_ms` and `tool_response`. An interrupted call can leave a `Pre` with no `Post` and no `PostToolUseFailure` (specimen calls at 13:24:47 and 13:28:42).
- **Backgrounded Bash.** `tool_response` has `backgroundTaskId` (explicit `run_in_background` and the harness's auto-background after the call's `timeout`; auto adds `timedOutAfterMs`). `grok-traces` `hook.rs::extract` drops it when stdout/stderr are empty. Output: `/private/tmp/claude-501/<project slug>/<session id>/tasks/<task id>.output`. Completion: a transcript `queue-operation` `enqueue` line whose content is `<task-notification>` with `<task-id>`, `<tool-use-id>`, `<output-file>`.
- **Adapter (`claude-agent-acp` 0.76.0).** Pending `tool_call` at stream start; `tool_progress` heartbeats become `tool_call_update` `in_progress` with `_meta.claudeCode.toolResponse.elapsedTimeSeconds`. Background lifecycle (`async_task_spawned`, `async_task_progress`, `async_task_state_update`) and `terminal_output` streaming are sent only to clients that advertise the JetBrains AIR `asyncTasks` capability / `_meta.terminal_output`. The grok pager advertises neither.

## Claude usage: `limits[]` and the Fable weekly limit (2026-11-16, live)

`get_usage` (see "Claude plan usage" above) also returns `rate_limits.limits[]`. Measured 14:24 on the Mini, no prompt sent: `kind: session` (45%), `kind: weekly_all` (69%), and `kind: weekly_scoped` with `scope.model.display_name: "Fable"` (75%, `severity: warning`, `is_active: true`), all resetting 2026-11-18T20:00Z except the session one. Each entry has `percent`, `severity`, `resets_at`, `is_active`. The named windows (`seven_day_opus`, `seven_day_sonnet`, ...) were all `null` for this account; the scoped limit is only in `limits[]`. The statusline cache files carry `five_hour` and `seven_day` only. Fields are in the experimental API, so treat the shape as unstable.

## Antigravity (`agy` 1.5.19) as an ACP agent: what controls its tools (2026-11-29)

Handshake **live** on the Mini (initialize + `session/new`, no prompt sent; probe `/tmp/agy-probe/handshake.py`). Settings keys read from strings in the `agy` binary (**documented**, not yet exercised).

- **Launch.** `agy acp [--sandbox]`. `agy acp` has no `--settings` flag (only top-level `agy` has it). Flags that move its state: `--app-data-dir` (default `antigravity-cli`), `--cli_dir_name` ("subdirectory under app_data_dir for CLI settings and logs"), `--gemini-dir`. acpx 0.22.0's built-in `antigravity` entry launches `agy_acp_server.par`, not `agy acp`; `createAgentRegistry({ overrides })` takes a custom argv.
- **Session modes** (`session/new` `modes`): `default` "Ask before edits and commands, per your permission settings", `accept-edits`, `auto`, `plan`. Starts in `default`. Config options: `model` (e.g. `gemini-3.8-flash`), `thought_level` (`low`/`medium`/`high`/`xhigh`), `mode`.
- **Why tool calls never reached acpx.** `default` defers to the user's `~/.gemini/antigravity-cli/settings.json`, which on the Mini has `"toolPermission": "always-proceed"`. Every command ran without asking, so acpx's deny policy never saw a request (2026-11-29 scouts: 169 `run_command`, 142 `read_file`, 0 permission requests).
- **Settings that restrict tools** (documented): `toolPermission` = `always-proceed` | `request-review` | `strict` | `proceed-in-sandbox`; `permission.allow` / `permission.deny` / `permission.ask` with grants `command(<prefix>)`, `read_file(<abs path>)`, `write_file(<abs path>)`, `mcp(<server>/<tool>)`, `read_url(<domain>)`; `nonWorkspaceFileAccessPolicy` and `internetAccessPolicy` = `allow` | `ask` | `deny`; `enableTerminalSandbox`.
- **No tool-call cap.** No user setting limits the number of tool calls; a cap has to be counted by the client from `tool_call` events.
- **Tool names seen** in the 2026-11-29 event streams: `run_command`, `read_file`, `update_steps`. Names present in the binary (not seen used): `grep_search`, `list_dir`, `view_file`, `find_by_name`.
