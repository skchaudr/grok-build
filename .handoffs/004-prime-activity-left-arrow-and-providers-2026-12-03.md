# Handoff 004: Prime activity in gb-prime is installed, but Left on an empty prompt doesn't reliably open Tasks, and the footer counts are wrongly limited to the prompt

Written 2026-12-03 23:12 PST by Claude Code (claude-opus-5-5), on the Air (m5-air). It doesn't continue a numbered handoff; the prior record for this work is Prime session `01a238fd-8016-7424-b003-73424c0bb863` and its artifacts dir (see Leftovers).

## Purpose

Sab, in the Prime coordinator session: "Grok Build basically solely would show at the bottom the same 4 keybinds, prime-agent shows the number of subagents, the number of factory runs, the number of heartbeats, which is way more helpful." He agreed (21:55Z) that Prime's activity dock should *be* gb-prime's footer. Translate Prime's multi-agent interface (footer, sidebar and header chrome, subagents) onto Grok Build's existing multi-agent UI. Prime owns models, auth and inference, and gb-prime displays and controls what Prime sends over ACP.

## Where this repo came from

`/Users/sab-mini/repos/grok-build-prime-activity` is a linked git worktree of `~/repos/grok-build` (remote `git@github.com:skchaudr/grok-build.git`). Branch `sab/prime-activity` was created 2026-12-03 14:33 PST from `7e2185bc`, which is the main checkout's HEAD on branch `acpx-main-thread-slice1`. The Prime coordinator created it. It isn't on `main`.

## Current state (checked by command at 23:10)

| Item | State |
|---|---|
| Branch `sab/prime-activity` | HEAD `0b4e1897`, pushed (`origin/sab/prime-activity` contains it), not on `origin/main`. Tree clean apart from this handoff. |
| Commits | `cb9577b5` feat: surface live activity and subagents; `b41f9230` route activity controls through the app; `035c8bc6` advertised identity for chrome; `0b4e1897` finish activity navigation and child transcript handling |
| Installed binary (Air) | `~/.grok/bin/grok-fork-prime`, 22:17. Built on the Mini in the scratch checkout `/Volumes/Mini-SSD/offload/scratch/grok-prime-activity-build`. `--version` prints `7e2185bc` (that checkout's git HEAD), so the stamp doesn't identify the code. Contains strings that exist only in the latest changes ("Prime didn't cancel"). Not proven byte-for-byte `0b4e1897`. |
| Launcher | `~/.local/bin/gb-prime` → `GB_PAGER=~/.grok/bin/grok-fork-prime ~/repos/grok-build/scripts/hub/gb prime` → agent `prime-agent --mode acp` (`scripts/hub/gb:87`) |
| Tests | Focused `prime_` suite 37/37 on the Mini at `0b4e1897` (coordinator report; log for the earlier 36/36 run is `glm-compile-fix-focused-tests.log` in the artifacts dir) |
| Prime config (`~/.prime/agent`) | Changed this session, see Finished |
| Running | Rex window 1 pane `038847`: native Prime coordinator (`pa`, session `f5ce0d3d5769` = `01a238fd…`). Rex window 2 pane `837972`: `grok-fork-prime` (PID 4731), draft Prime session `01a23fb7-02f6-75c2-9489-07370840cb2a`, one failed probe turn. No Claude subagents running. |

## Finished

- **Review rounds on the Prime activity diff.** Opus review, then DeepSeek MF1–MF3, then the checkpoint at `72218d0f`. Fixed and unit-tested:
  - identity on the real LoadSession path;
  - Left in the transcript returns `Action::Collapse`;
  - cancel only counts when the daemon replies `data.cancelled == true`, and a refused cancel clears `pending_kill`;
  - Left on a collapsed Tasks header falls through to back-out;
  - a finished child's transcript falls back to disk (`sessionDir`);
  - a failed fetch never wipes a good transcript;
  - reopening a finished child refetches (`0b4e1897`).
  - Checked by the focused tests listed above.
- **Footer counts render live.** `◆ 0 subagents · ◷ 0 heartbeats · ⚙ 0 factory` drew in pane `837972` with the prompt focused. Checked on screen.
- **Prime's start model fixed** (23:05):
  - `settings.json`: `enabledModels` is now `openai-codex/gpt-6.2-sol` first, then `opencode-go/deepseek-v4-pro`, `kimi-k3.1-pro`, `kimi-k3`, `kimi-k2.7-code`, `qwen3.8-flash`, `muse-spark-1.3-contributor`. I removed `opencode-go/deepseek-v4-flash` (OpenCode Go returns 400 for it) and all 13 `cliproxy/*` entries. The default is `openai-codex/gpt-6.2-sol`.
  - `models.json`: the `cliproxy` provider is gone. Sab says CLIProxyAPI is no longer used.
  - Backups: `~/.prime/agent/settings.json.bak-20261203-230534`, `models.json.bak-20261203-230534`.
  - Checked: a raw ACP `initialize` + `session/new` to `prime-agent --mode acp` returned model `["openai-codex","gpt-6.2-sol"]`, thinking `high`, 209 options. That left draft session `01a23fdf-8cf0-7069-9ea2-466c0a058f03`.

## Not working: decide and fix

### 1. Left on an empty prompt: two observations that conflict

- **Prime's account** (coordinator, reproduced in installed gb-prime):
  - With Tasks rows present, Tab cycles prompt → transcript → Tasks → prompt.
  - Left opens Tasks only when the empty composer has focus. In the transcript, Left opens a tool trace; in Tasks, it collapses the group.
  - The composer stays drawn when it doesn't own the keyboard, so users press Left believing they're in the prompt.
  - Prime also points out that native Prime's Left from an empty editor opens its Agents view, which gb-prime replaced with Tasks.
  - Conclusion: Left works, and the problem is focus and Tab.
- **Claude's probe** (pane `837972`, brand-new session, zero tasks and zero subagents):
  - After the failed first turn, the prompt showed the cursor `❯ _` and the activity footer. That footer only renders when `is_prime_hosted && active_pane == Prompt && surface()==Root && key_owner()==Pane` (`render.rs:3843`), so the prompt had focus.
  - Left moved focus to the transcript: the first turn was framed, and the hint bar became `Ctrl+e:collapse thinking │ Space:prompt │ Enter:open │ j/k:nav │ Shift+l/h:turn`.
  - Space returned to the prompt with the footer, then Left went to the transcript again. Reproduced twice.
  - Conclusion: Left fails from a focused, empty prompt when there are no tasks.
- **Where they differ.** Prime tested with Tasks rows present and with focus that had moved by Tab; Claude tested with no rows and confirmed focus by the footer.
- **What the source says** (read, not run):
  - `open_prime_tasks` (`app/agent_view/input.rs:131`) has no empty-list guard.
  - `TasksOverlay::toggle` (`views/overlay.rs:73`) shows the overlay without an empty check.
  - The only paths that move Tasks focus to Scrollback are `render.rs:1504` (`active_pane == Tasks && !tasks.is_visible()`) and `render.rs:1539` (dock on).
  - The auto-hide in `tasks_pane.rs:902-910` needs `opened_by_auto && !focused`, which `open_prime_tasks` never sets.
  - So the cause of Claude's observation isn't found.
  - Also unexplained: Ctrl+G opened a model picker in the live binary, but the source binds Ctrl+G to `ToggleTasks` (`actions/defaults.rs:39`) and the model picker to Ctrl+L (`defaults.rs:881`).
- **Dashboard overlay, a real but separate bug.** When `dashboard.attached_agent == Some(id)`, `app_view.rs:3163-3171` returns `DashboardOverlayExit` for Left on an empty prompt, before `open_prime_tasks` runs. The fix is to add `&& !a.is_prime_hosted()` to that condition.
- **The existing test misses all of this.** `prime_left_opens_existing_tasks_and_returns_to_an_unchanged_prompt` (`input.rs:1904`) calls `AgentView::handle_input` directly. It skips AppView routing and render, so it can't see either path.

### 2. Footer counts disappear when focus leaves the prompt

The footer gate in `render.rs` (~3843) shows the counts only when the prompt has focus, and shortcut hints otherwise. Claude proposed the prompt-only gate and called it correct. It wasn't in Sab's ask, and he rejected it. The counts belong on their own always-visible row in Prime sessions on the root view, like native Prime's footer (status row, separator, counts row). The context hint bar stays separate. Not yet decided:
- whether the row carries native's full content (`▸ N shell`, `← manage`, model and context);
- what Left means: native's "manage/Agents view", or Tasks.

### 3. Build stamp

Mini scratch builds print the base commit. Stamp the real commit, or `-dirty` plus a diff hash, so a live test can name the code it ran.

## Ahead

1. **Resume point.** In a brand-new gb-prime session (`gb-prime` in a fresh pane; Prime now starts on gpt-6.2-sol), with zero subagents and zero tasks, click into the prompt so the activity footer shows, then press Left once. Then repeat with one running subagent. Record which pane gets focus each time. That settles the conflict in "Not working" item 1. Don't probe pane `038847`; it's Sab's native Prime coordinator.
2. Fix Left so Tasks opens from a focused, empty prompt whether or not there are rows. Also add the dashboard-overlay exemption at `app_view.rs:3163`. Test it through `AppView::handle_input` plus a render pass, using helpers in `app/app_view_tests.rs` (`test_app_with_agent()` around line 394), with the Prime launch label set the way `app/dispatch/tests/session/load.rs:38` sets it.
3. Move the footer counts to their own always-visible row (item 2), after Sab decides its content.
4. Explain Ctrl+G → model picker in the live binary.
5. Fix the build stamp (item 3), then rebuild and reinstall `grok-fork-prime`, and check `--version`.
6. Hold release decisions to this rule: only a crash, a hang, data loss or a broken main flow blocks the release; everything else is a follow-up.

## Prime external-harness delegation (findings)

Source: read-only. Prime is 0.10.6-beta.39 installed. Its Rust source isn't on this machine; `~/.config/prime-agent` is a stale 0.10.2 checkout. Runtime: `~/.local/share/prime-agent/prime-agent-runtime`. Full report: `/private/tmp/claude-501/s/921460744412/scratchpad/prime-report.md` (scratchpad, may be cleared).

- **Prime has no external-harness delegation.**
  - Every child is a Prime session on a Prime model. `rlm.spawn(prompt, *, name, model, thinking, cwd, kind)` (`prime-agent-runtime/src/rlm/__init__.py:248`) documents only `kind="decision"`.
  - Factory node types are `subagent` (a harness id, or an inline `{prompt, name, model, thinking}`) and `python` (`rlm/factory.py:288`), which runs a callable in the kernel.
  - There's no ACP client in Prime.
  - A child can run `claude -p` or `codex exec` through bash or `python_repl`. That gets no tracking and no Agents-view row.
- **Grok Build has the mechanism, unused.**
  - A custom agent file (`~/.grok/agents/*.md` or `.grok/agents/*.md`; struct `AgentDefinition`, `xai-grok-agent/src/config.rs:696`) can carry `externalAcp: {argv, machine, harness, identity, model?, cwd?}` (`config.rs:795`).
  - `subagent/handle_request.rs:374-376` dispatches it to `external_acp::run_external_child` (`external_acp.rs:580`).
  - That code launches argv (`:176-210`), runs `initialize` → `session/new` or `session/load` → `session/prompt` (`:666-785`), collects message chunks as the result (`:380`), relays permission requests (`:340-358`), and supports resume.
  - It's compiled into `grok-fork-prime`. No agents folder exists, and it has never been run against Claude, Codex or Grok.
  - Sab judged this a weak form of orchestration; it doesn't make Grok "the orchestrator".
- **Places it could go in Prime** (not chosen or built):
  - a factory `python` node that runs an ACP client;
  - a new spawn `kind="external"` with `argv`, threaded through `rlm/__init__.py:248-280` and the host spawn handler (0.10.2: `pa-core/src/session_engine/rlm_host.rs:629, 670`; the 0.10.6 location is unknown).

Related Prime facts:
- **Catalog.** Fetched from `PrimeIntellect-ai/prime-agent-catalog` (`models/catalog.v1.json`) and cached at `~/.prime/agent/models/provider-model-catalog.v1.json`. It refreshes at startup, hourly, when the picker opens, and when auth changes. It lists every model each provider offers, with no entitlement check, so OpenCode Go's `deepseek-v4-flash` is still listed upstream. There's no refresh or entitlement command.
- **Providers.** Login is Prime TUI `/login` only, and credentials are in `~/.prime/agent/auth.json`, shared with gb-prime. Prime's ACP advertises no `authMethods`, and gb-prime hides `/login` for Prime (`slash/prime_menu.rs:19-24`).
- **Factory.**
  - A run is a state machine of Prime subagents built from `MACHINE.md` templates: bundled `builder`, `pr-manager` and `review-sweep`, or `~/.prime/agent/machines/`.
  - Run states: running, stopping, paused, done, failed, stopped. `resident` is a node lifecycle.
  - One daemon command, `factory_activity` (graph, status, watch, run, stop, resume).
  - Run state is in memory only.

## Rules Sab set in this work

- Builds run on the Mini (`ssh sab-mini@sab-mini`), not the Air.
- Release triage: only crash, hang, data loss or a broken main flow blocks; everything else is a follow-up. No scheduled extra review rounds.
- Check a requirement against Sab's own words, not an agent's restatement of them.
- No hedge-padding, and no relaying findings he didn't ask for.
- Don't run subagents unless he asks.

## What went wrong (don't repeat)

- Claude sent keys to Rex pane `038847` assuming it was gb-prime. It was Sab's native Prime coordinator. Left opened Prime's session manager, and Esc quit `pa`. The session was reattached; its footer model then showed `gpt-6.2-sol` instead of `kimi-k3.1-pro`. Before sending keys, check the pane's foreground process with `rex block call -b <id> process`.
- Claude narrowed the footer to prompt-only and passed it as correct.
- Claude briefed a Sonnet with its own hypothesis and barred it from the TUI, so it couldn't reproduce anything.
- Review findings were labelled blockers when they were ordinary bugs, which held the release.
- A `pgrep -fl` on the Mini printed another process's environment, including API keys, into this session's transcript.

## Leftovers

- Artifacts and review records: `/Users/sab-mini/.prime/agent/session-artifacts/01a238fd-8016-7424-b003-73424c0bb863/grok-prime-polish-qf7_1g_e/`. Includes `opus-plan-review.md`, `deepseek-review-full.md`, `fixture-0b4e1897.txt` and `release-0b4e1897.log`.
- Draft Prime sessions from probes: `01a23fb7-02f6-75c2-9489-07370840cb2a` (failed probe turn) and `01a23fdf-8cf0-7069-9ea2-466c0a058f03` (empty).
- Leave the `~/.prime/agent/*.bak-*` backups.
- Daily-memory note from earlier: `/Users/sab-mini/Obsidian/SSD/01_INBOX/daily_memory/claude-20261203-2139.md`.
