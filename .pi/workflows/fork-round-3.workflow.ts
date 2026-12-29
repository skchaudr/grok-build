// Round 3: finish the Grok Fork upgrade. Half the packets go to Neon, half to Opus 5.6. Integrate, release build, live review, land. A second build only for a broken core feature, a third only when a person says so.
import { execFile, spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import { homedir, tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import {
  action,
  agent,
  choice,
  compute,
  defineHumanChoices,
  defineWorkflow,
  humanDecision,
  humanDecisionEdge,
  idempotentEffect,
  manualEffect,
  type WorkflowNodeContext,
} from "@osolmaz/pi-workflows";

/**
 *   prepare         the build packets are there and fit the code, no local code changes, latest main
 *   write           every packet, no tools. Neon's go through `slices acp`, all at once. Each of Opus 5.6's (OPUS) is its own run of
 *                   round-3-packet, side by side, so piw and `grok acpx` show each one. One that failed is sent once more
 *   place           puts the returned edits and new files into this checkout. What does not fit goes to the integrator
 *   integrate       one Opus agent: joins the parts and finishes what is missing. Later it fixes only the core features that are broken
 *   retry_integrate the integrator failed or ran out of time: once more, then the gate. Unfinished code is never compiled, built or landed
 *   compile         `cargo check`: compiler errors, no program. Errors go back to the integrator
 *   build_and_fuzz  the release build, then Bombadil presses the keys on the chat and workflow screens
 *   review          a fresh Opus uses the build and says, for each core feature, whether it works. The second time only what did not
 *   decide          every core feature works: land. One is broken after the first build: integrate and build once more. Otherwise the gate
 *   gate            a person decides: land, land without the broken features, one more pass with another release build, or stop
 *   set_aside       land without them: keeps the code as it was, and the integrator takes the broken features out. Then build, review, land
 *   land, install   push main, then the same binaries on both Macs
 *
 * The packets are PACKETS, a `slices` tasks file (REPOS, TASKS) plus BASE, the commit they were cut from:
 *   - custom_id is the part's id, or `<part>-<name>` where a part has several packets. Every part has at least one.
 *   - an output ending in `.edits.md` is an edit list (`## Edit N`, `Path:`, `OLD:`, `NEW:`, `~~~` fences).
 *     Any other output is a whole new file at that path.
 *
 * Every compile goes through BUILD, which waits for any other cargo on this Mac and stops when the disk is nearly full.
 * The pager's test suite is never compiled or run here.
 */

type Dict = Record<string, unknown>;
type Ctx = WorkflowNodeContext;

const DATA = path.join(homedir(), ".pi/agent/workflows/fork-round-3");
/** Native Grok's guide (native/), Codex's source (codex/) and Zed's theme files (zed/), gathered in round 1. */
const REF = path.join(homedir(), ".pi/agent/workflows/fork-upgrade");
/** The build packets, and the one engine that sends them. */
const PACKETS = "task-scripts/fork-round-3.py";
const ENGINE = path.join(homedir(), "repos/pi-workflows/skills/parallel-slices/scripts/slices.py");
/** These packets go to Opus. The rest go to Neon. */
const OPUS = ["agents", "copy-cursor", "copy-keys", "scroll-glide", "sidebar-list", "sidebar-switch"];
const OPUS_MODEL = "claude-opus-5-6";
/**
 * Claude steps run on this Mac's installed Claude Code. Without this the server uses the older one inside acpx's cached
 * adapter, which refuses `claude-opus-5-6` ("Invalid value for config option model") and means Opus 5.5 by `opus`.
 */
const CLAUDE = path.join(homedir(), ".local/bin/claude");
if (fs.existsSync(CLAUDE)) process.env.CLAUDE_CODE_EXECUTABLE = CLAUDE;
const OPUS_PACKET = ".pi/workflows/round-3-packet.workflow.ts";
const PIW = process.env.ROUND3_PIW ?? path.join(homedir(), "repos/pi-workflows/dist/viewer/cli.js");
const BUILDER = ["--model", "gemini-4-neon", "--thought-level", "medium", "--timeout", "1500"];
const SPEC = "tests/bombadil/grok-acpx.spec.ts";
const CHAT_SPEC = "tests/bombadil/grok-chat.spec.ts";
const CHAT_START = "tests/bombadil/grok-chat.sh";
const PAGER = "crates/codegen/xai-grok-pager/src";
const RENDER = "crates/codegen/xai-grok-pager-render/src";
/** The Claude adapter `gb claude` runs. */
const CLAUDE_ADAPTER = "/opt/homebrew/lib/node_modules/@agentclientprotocol/claude-agent-acp/dist";
const GB = path.join(homedir(), ".grok-hub/scripts/hub/gb");
/** Everything a slice may change, and all that lands. */
const PATHS = ["crates", "tests/bombadil"];
const STAGE = [...PATHS, ":(exclude,glob)**/*.snap.new"];
const BINARIES = ["xai-grok-pager", "grok-pi-acp", "grok-acpx-acp", "grok-traces"];
const COMPILE_REPAIRS = 2;
/** Compiles, one cargo at a time on this Mac. Exit 75: not enough free disk. */
const BUILD = "task-scripts/fork-round-3-build.sh";

const MODELS = [
  "# Models for test messages",
  "- Claude: Haiku only. Pi: `openai-codex` first, then xAI Grok, then a free OpenRouter model. `gb fork`: its own default.",
  "- If a model is refused, use the next one. A refused model is never a reason to report something as untested.",
  "- Keep messages short. Anything that needs no model, such as times, scrolling and the sidebar, is checked with saved chats.",
];

/** `done` is what a person can see working at the end. */
/** `core` numbers the lines of `done`, from 1, that must work before this lands. */
/** `code` is where the packets for this part start: "file#function". */
type Slice = { id: string; title: string; core: number[]; code: string[]; done: string[]; brief: string[] };
const SLICES: Slice[] = [
  {
    id: "agents",
    title: "Many live agents in one Grok, from the session list, messaging each other",
    core: [1, 2, 3, 4],
    code: [
      `${PAGER}/app/roster.rs#RosterEntry`,
      `${PAGER}/views/dashboard/row.rs#build_rows_with_roster`,
      `${PAGER}/app/dispatch/dashboard.rs#dispatch_open_dashboard`,
      `${PAGER}/app/dispatch/dashboard.rs#dispatch_dashboard_attach`,
      `${PAGER}/app/dispatch/dashboard.rs#dispatch_dashboard_dispatch`,
      `${PAGER}/app/dispatch/dashboard.rs#dispatch_dashboard_peek_reply`,
      `${PAGER}/app/dispatch/dashboard.rs#dispatch_dashboard_question_answer`,
      `${PAGER}/app/dispatch/dashboard.rs#dispatch_dashboard_change_location`,
      `${PAGER}/views/dashboard/peek.rs#compute_peek_fields`,
      `${PAGER}/app/session_sidebar.rs#set_session_sidebar_roster`,
      `${PAGER}/app/session_sidebar.rs#fetch_session_sidebar_sessions`,
      `${PAGER}/app/effects/session_list.rs#session_picker_entry_to_roster`,
      `${PAGER}/slash/commands/fork.rs#ForkToDashboardCommand`,
    ],
    done: [
      "From one open Grok, the session list starts a Claude agent and a Pi agent in the same folder, and both work while you read a third chat.",
      "You open any of them from the list and type to it. The chat you came from, its draft and its place are untouched.",
      "An agent messages another one while it works, in the same Grok, and the other answers. Each message is a row in the sender's chat and arrives in the other's.",
      "In `gb claude`, messages between the main agent and its subagents show as rows, and in `gb fork` they still do.",
      "In `gb pi`, starting a second agent keeps the first one and its running turn.",
      "`/cd <folder>` in a new, empty chat moves it to that folder. A new chat starts in the folder of the one on screen.",
      "Agents in other Grok windows, and plain `claude` in a terminal, are in the same list. One in a Grok window opens beside the list and takes messages. A plain `claude` can only be read, and says so. One that quits leaves within a few seconds.",
      "An agent starts another one with a tool, messages it, reads its answer and stops it.",
      "`/agent-limit 50`, `/agent-limit 50 2h` and `/agent-limit off` set how many messages agents may send each other. There is no limit until the user sets one.",
    ],
    brief: [
      'Sab: "within one gb process, one TUI, can navigate through multiple different ongoing live running sessions", and "the agents can literally message each other", as in native Grok: "Agents in one session can now message each other while they work ... Each message shows as a row in the transcript, and you can open a running subagent and send it a message yourself".',
      "- The session list at the left replaces the full-screen dashboard for this. Everything here is reached from the list and happens in the chat beside it.",
      "- Agents share a folder unless the user picks another: reviewers, auditors and orchestrators work on the same files.",
      "- One packet wrote this part: app/peers.rs, app/peer_hub.rs, app/agent_tools.rs and the edits that connect them.",
      "- `gb fork` has native Grok's agent messaging already (`send_subagent_message`, `active_agent_messages`). Do not break it, and do not build a second one there.",
      "- Claude gets the tools as an MCP server. Pi takes no MCP servers through pi-acp, so it uses the same tools as shell commands, and a message to it ends with the command that answers.",
      "- A message goes to the process that owns the session. Never load a session that is running elsewhere into a second process.",
      "- Claude sessions outside Grok are listed and can be read, not messaged. Never open the .key files beside their session files.",
      "- The announcing folder and socket are for this user only. A message carries its sender's name, and never answers a permission question for the agent that gets it.",
      "- The change stays in this repository. `gb` lives in another one, so do not depend on changing it. Agents on other machines are not part of this.",
      `- Start in ${PAGER}/app/session_sidebar.rs, ${PAGER}/app/dispatch/session_sidebar.rs and ${PAGER}/app/dispatch/session/lifecycle.rs.`,
    ],
  },
  {
    id: "steer",
    title: "Open a subagent in its own chat with a message box, as native Grok does",
    core: [1, 2, 3],
    code: [
      `${PAGER}/app/agent_view/role.rs#for_spawn`,
      `${PAGER}/app/agent_view/role.rs#ChildMessageRoute`,
      `${PAGER}/app/agent_view/role.rs#ChildMessaging`,
      `${PAGER}/app/agent_view/role.rs#composer_route`,
      `${PAGER}/app/effects/subagent_message.rs#send`,
      `${PAGER}/app/dispatch/subagent_message.rs#dispatch_send_subagent_message`,
      `${PAGER}/app/agent_view/subagent_messages.rs#intercept_child_composer`,
      `${PAGER}/app/agent_view/subagent_messages.rs#compose_child_message`,
      `${PAGER}/app/agent_view/subagent_messages.rs#finish_child_message`,
      `${PAGER}/app/agent_view/subagent_messages.rs#child_composer_hints`,
      `${PAGER}/app/dispatch/prompt.rs#claude_child_steer_refused`,
      `${PAGER}/app/dispatch/prompt.rs#try_dispatch_external_pi_child_steer`,
    ],
    done: [
      "In `gb claude`, `gb grok-pi` and `gb fork`, a running subagent can be opened from the chat, its text and tool calls appear as they happen, and `Esc` on an empty box returns to the same place. The screen names the key that opens it.",
      "The opened subagent has a message box like the main chat's, and shows whether a message is sending, delivered or refused.",
      "In `gb claude` and in `gb grok-pi`, a message typed there goes directly to that subagent. If one of them cannot do it, the same Grok messages other agents instead. Say which of the two each one does.",
      "In `gb fork`, a message steers a running subagent.",
    ],
    brief: [
      "Sab: native Grok's new subagents \"open with a new chat box finally\". Match it.",
      `- Native Grok's guide says how it behaves: ${REF}/native/16-subagents.md, from "When you open a subagent" on. A frame with the child's whole transcript and a composer. \`Enter\` queues or steers as \`follow_up_behavior\` says, the send-now chord steers, \`Space\` goes to the box, \`Esc\` on an empty draft goes back. A refused message keeps its draft and says why.`,
      "# Preferred: open a subagent and message it directly",
      "- What Sab types goes to that subagent itself. Asking the main agent to pass it on is not this, and is not the alternative either. Do not build it.",
      "- Claude: today `for_spawn` refuses every Claude child. The comment at the top of `acp/claude_subagents.rs` says why a prompt to the child was refused: the adapter takes prompts and `_session/steering` for the root session only. The child's session id is the SDK's task id. Look for a direct way in with the adapter source and the installed Claude Code, and add a `ChildMessageRoute` for it.",
      `- The Claude adapter's source is in ${CLAUDE_ADAPTER}: steering-priority.js, native-subagents.js and async-tasks.js.`,
      "- Pi: `ChildMessageRoute::ChildSession`, a prompt to the child's own session, with `sendNow` to steer. It is written on both sides and was never tried: crates/codegen/pi-grok-adapter/src/pi_adapter/agent.rs and queue_bridge.rs are the receiving side. That adapter is `gb grok-pi`. `gb pi` runs the stock `pi-acp`, whose source has nothing about subagents.",
      "- Fork: `ChildMessageRoute::Address` worked for a reviewer. Do not break it.",
      "# Alternative: message other agents from the same Grok",
      "- The agents part builds this. Here, a subagent that cannot be messaged directly stays readable, and its message box is replaced by one line with the key that opens those agents.",
      "# Either way",
      "- Sab: \"right now I do not know if I can even watch subagents\". Down from an empty prompt already reaches a running subagent. While one runs, the chat names the key that opens it. The opened view updates live, in all three agents.",
      `- Start in ${PAGER}/acp/claude_subagents.rs and ${PAGER}/app/agent_view/role.rs.`,
    ],
  },
  {
    id: "glass",
    title: "Glass background in a see-through Rex window",
    core: [1, 2],
    code: [
      `${RENDER}/theme/glass.rs#Page`,
      `${RENDER}/theme/glass.rs#scope`,
      `${RENDER}/theme/glass.rs#apply`,
      `${RENDER}/theme/glass.rs#canvas_of`,
    ],
    done: [
      "With `/glass` on, the chat background is unpainted.",
      "With `/glass` on, the prompt box, user messages, code blocks and current-line bar are unpainted and still readable.",
      "The same holds in a light theme, and turning glass off restores the theme exactly.",
    ],
    brief: [
      'Sab: "importantly, I want to experiment with getting a glass or transparent background with my grok fork". Sab\'s terminal is Rex, which supports transparency.',
      "- `/glass` clears the main background today. The prompt box, the user message box, code blocks and the current-line bar stay solid. With glass on, those let the terminal through too.",
      "- A terminal cell is either painted or not, so mark those areas without a fill: a border, a side bar or text colour. Text and selection must stay readable over a light and a dark desktop.",
      "- Popups and menus stay solid, because they cover text.",
      "- It works with every theme, light ones included, and turning it off restores the theme exactly.",
      `- Start in ${RENDER}/theme/glass.rs and ${RENDER}/appearance/cache.rs.`,
    ],
  },
  {
    id: "scroll",
    title: "Smooth scrolling through a long chat, like Codex",
    core: [1, 2],
    code: [
      `${PAGER}/scrollback/state/nav.rs#scroll_up`,
      `${PAGER}/scrollback/state/nav.rs#scroll_down`,
      `${PAGER}/scrollback/state/nav.rs#page_scroll_rows`,
      `${PAGER}/scrollback/state/nav.rs#goto_top`,
      `${PAGER}/scrollback/state/nav.rs#goto_bottom`,
      `${PAGER}/scrollback/state/line_nav.rs#line_cursor_to_top`,
      `${PAGER}/scrollback/state/line_nav.rs#reveal_line_cursor`,
      `${PAGER}/scrollback/state/line_nav.rs#page_line_cursor`,
    ],
    done: [
      "Up, Down, j and k move by whole block. A message taller than the screen is read through a few rows at a time, and never skipped.",
      "The view stays still while the block you move to is on screen, and glides when it is not, also past tables, code, folded tool groups and very long messages.",
      "Half pages, pages and long jumps glide, and the mouse wheel is smooth.",
      "Text arriving while scrolled up does not move the view.",
      "`gg` and `G` reach the top and bottom in chats, in transcripts opened from `/traces` and in `gb acpx`.",
    ],
    brief: [
      'Sab: "codex offers transcript navigation that is linewise ... not block navigation which is disorienting, in codex it is smooth scrolling viewport, grok it is jarring".',
      "- Navigation is by block. The copy part adds selecting in line_mode.rs and line_nav.rs, so change those two only for `gg`.",
      "- The view moves the least it can. It never jumps to the start of a block that is already on screen, and a block taller than the screen scrolls by a few rows for each press.",
      "- New text arriving while scrolled up never moves the view.",
      "- `gg` did nothing in an opened transcript although `Home` worked. `gg` and `G` work in chats, Traces transcripts and `grok acpx`, with Vim mode on or off, as long as the composer does not have the keyboard.",
      `- Codex's line mode is ${REF}/codex/codex-rs/tui/src/transcript_view. Read it for behaviour, and write ours on the fork's own types. Start in ${PAGER}/scrollback/state/nav.rs and ${PAGER}/scrollback/state/line_nav.rs.`,
    ],
  },
  {
    id: "copy",
    title: "Move by block, then pick exact text with the keys, and reply",
    core: [1, 3, 6, 7, 8],
    code: [
      `${PAGER}/app/agent_view/line_mode.rs#handle_line_mode_key`,
      `${PAGER}/app/agent_view/line_mode.rs#handle_line_mode_esc`,
      `${PAGER}/app/agent_view/line_mode.rs#paint_line_cursor`,
      `${PAGER}/app/agent_view/line_mode.rs#line_mode_hints`,
      `${PAGER}/scrollback/state/line_nav.rs#LinePos`,
      `${PAGER}/scrollback/state/line_nav.rs#LineNav`,
      `${PAGER}/scrollback/state/line_nav.rs#sync_line_cursor`,
      `${PAGER}/scrollback/state/line_nav.rs#move_line_cursor`,
      `${PAGER}/scrollback/state/line_nav.rs#line_cursor_to_response`,
      `${PAGER}/scrollback/state/line_nav.rs#rows_text`,
      `${PAGER}/scrollback/state/nav.rs#snap_to_response`,
      `${PAGER}/scrollback/text_selection.rs#PersistentTextSelection`,
      `${PAGER}/scrollback/text_selection.rs#SelectionEndpoint`,
      `${PAGER}/scrollback/text_selection.rs#hit_test_nearest_in_range`,
      `${PAGER}/scrollback/text_selection.rs#reconstruct_selection_text_with_boundaries`,
      `${PAGER}/app/agent_view/selection.rs#update_active_text_drag`,
      `${PAGER}/app/agent_view/viewer.rs#insert_quoted_reply`,
      `${PAGER}/app/agent_view/viewer.rs#focus_scrollback`,
      `${PAGER}/app/agent_view/viewer.rs#reopen_block_viewer_after_reply`,
      `${PAGER}/views/block_viewer/selection.rs#format_blockquote`,
    ],
    done: [
      "`Tab` goes from the prompt into the chat and back. It never opens the message viewer.",
      "`Tab` lands where you left the chat, in copy mode on the same line, or at the end the first time.",
      "`Enter` always replies. In copy mode the line the cursor is on goes into the prompt as a quote, selected or not, or the selection if there is one. Otherwise it is the message or tool call you are on. The keyboard moves to the prompt, the draft is kept and nothing is sent. `Tab` goes back to that same line, and another `Enter` adds a second quote.",
      "`l` or Right opens a folded tool call, and `Ctrl-O` expands them all.",
      "Outside copy mode, the keys always move by whole block: `j`/`k` and `{`/`}` one message or tool call, `J`/`K` a turn.",
      "`v` turns on copy mode: a cursor on one line, nothing selected. Only there do `h` `j` `k` `l`, the arrows and `w` `b` `e` `0` `^` `$` move through the text, as in vi.",
      "In copy mode `v` selects characters and `V` whole lines, and each changes a selection to its own kind. `V` outside copy mode turns it on with the line selected.",
      "Selecting behaves like selecting with the mouse, just with the keyboard, across messages too. `o` switches ends, `y` copies, `Y` copies whole lines, `Esc` clears, and a second `Esc` leaves copy mode.",
      "The view stays still while the target is on screen, and glides when it is not. It never snaps.",
      "`z` folds one message and `E` folds all. The footer and shortcuts list name these keys.",
    ],
    brief: [
      'Sab: "The goal is moving fast when I need to but stop the jarring viewport snapping and finally have something that enables grok build to be a place for precision when I need it".',
      '- Sab: "block navigation, until press v, then its like a vi motions copy mode, each line whether or not it is selected, upon hitting enter, triggers it as a reply in the chat, so I would hit enter and move back to the input prompt to reply to it or annotate it, then hit Tab, and would return right back the same spot i hit enter at". So `blocks` is the default. The `lines` setting stays for whoever picks it.',
      "- The mouse and the keyboard share one selection and one way to turn it into text, in text_selection.rs.",
      `- Keys are in ${PAGER}/actions/defaults.rs. For behaviour, look at Codex's Select Transcript mode: ${REF}/codex/codex-rs/tui/src/transcript_view/select_mode.rs.`,
    ],
  },
  {
    id: "sidebar",
    title: "Session sidebar: switch chats beside the one you are reading, and its two bugs",
    core: [1, 2, 3, 5],
    code: [
      `${PAGER}/app/session_sidebar.rs#refresh_session_sidebar`,
      `${PAGER}/app/session_sidebar.rs#session_sidebar_items`,
      `${PAGER}/app/session_sidebar.rs#wake_session_sidebar`,
      `${PAGER}/app/session_sidebar.rs#session_sidebar_key`,
      `${PAGER}/app/dispatch/session_sidebar.rs#dispatch_toggle_session_sidebar`,
      `${PAGER}/app/dispatch/session_sidebar.rs#show_selected`,
      `${PAGER}/app/dispatch/session_sidebar.rs#switch`,
      `${PAGER}/views/session_sidebar.rs#set_items`,
      `${PAGER}/views/session_sidebar.rs#headers`,
      `${PAGER}/views/session_sidebar.rs#load_persisted_open`,
      `${PAGER}/app/event_loop.rs#ctrl_bracket_as_esc`,
      `${PAGER}/app/dispatch/dashboard.rs#dispatch_dashboard_overlay_cycle`,
    ],
    done: [
      "With two chats in one repository and a third in another, the sidebar groups them by repository, one row each with a title, status or age, and the chat beside it keeps most of the width. Give the sidebar's width in columns.",
      "With the list focused, j, k and the arrows move the highlight while the chat you were reading stays in view, and `Enter` opens the highlighted chat beside the list.",
      "From the chat, `Ctrl-]` goes to the next session in the list and `Ctrl-[` to the previous one, with the sidebar open or collapsed, and rows do not change places because of it.",
      "After every switch, by list or by key, the active marker is on the chat being shown, its row is in view, and the sidebar is still open.",
      "One key collapses the sidebar, the chat takes the space, and the same key brings it back. While it is closed, the chat's footer names that key.",
      "With no saved choice the sidebar is open on the left at start, and resuming a session puts the keyboard in it instead of opening the full-screen view.",
      "The full-screen picker opens from the sidebar and finds an older session by search.",
      "The open chat's project folder stays in the sidebar while a subagent runs and after it ends.",
      "An old chat previewed in the sidebar shows when each message was written, not when it was loaded.",
    ],
    brief: [
      'Sab: "I want to keep reading the conversation while I scan nearby sessions, switch to another one, and jump back. Keep the sidebar open throughout so I can switch repeatedly without reopening the session picker".',
      "- The sidebar landed in rounds 1 and 2: F6 toggles it, it is 32 columns wide, and it groups chats by project. Keep that and add what is missing.",
      'Sab: "Exactly what native Grok and Codex have ... a left sidebar that replaces the older resume sessions view, so that you can quick access your sessions and quickly switch between them".',
      "- So the left sidebar is the everyday way to reach a session. It is closed until F6 is pressed today (`load_persisted_open` falls back to false). Open it by default, and keep a person's own choice to close it. Resuming without naming a session focuses the sidebar. The full-screen picker is only for searching older sessions, one key from the sidebar, and the footer names that key.",
      "- Today a moved highlight loads that chat after a short pause (`LOAD_PAUSE`), which takes away the one being read. Moving only highlights; `Enter` or a click opens.",
      "- `Ctrl-[` and `Ctrl-]` switch from the chat and from its prompt, in the list's order, and load a saved chat too. Each chat keeps its draft and its reading place. Today `Ctrl+PgUp`, `Ctrl+PgDn` and `Ctrl-]` do this only in a chat opened from the dashboard; make all four work in every chat.",
      "- `ctrl_bracket_as_esc` in app/event_loop.rs turns `Ctrl-[` into Esc before any view sees it, because dictation can swallow Esc. Keep that wherever Esc has something to close or clear: a menu, popup, viewer, subagent screen or selection. Otherwise `Ctrl-[` is previous session. It never cancels a running turn. A terminal without the Kitty keyboard protocol cannot tell it from Esc, so `Ctrl+PgUp` stays.",
      "- The footer and the shortcuts list name the switch keys and the sidebar key. Today the footer names F6 only once the keyboard is in the list, so with the list closed nothing on the chat screen shows it. Show it in the chat's footer and on the welcome screen too.",
      "- In `gb claude`, a whole project folder, with the open chat in it, vanished from the sidebar while a subagent ran. Round 2 shipped a guess. Find the cause in the code: list every path that can drop a group and close each one: the open chat's project is always listed.",
      "- An old chat previewed in the sidebar shows the time it was loaded on each message. Show when each message was written, from the saved session. If a time is not saved, show none.",
      `- Start in ${PAGER}/app/session_sidebar.rs, ${PAGER}/app/dispatch/session_sidebar.rs and ${PAGER}/views/session_sidebar.rs.`,
    ],
  },
  {
    id: "hub",
    title: "Workflow screen, grok acpx: timings, next agent, message a step",
    core: [1, 2, 3],
    code: [
      `${PAGER}/views/workflow_agent.rs#replay`,
      `${PAGER}/views/workflow_agent.rs#push_step`,
      `${PAGER}/views/acpx_modal/run.rs#selected_agents`,
      `${PAGER}/views/acpx_modal/run.rs#running_agent_node`,
      `${PAGER}/views/acpx_modal/run.rs#live_conversation`,
      `${PAGER}/views/acpx_modal/run.rs#shortcuts`,
      `${PAGER}/views/acpx_modal.rs#StepMessageBar`,
      `${PAGER}/piw/client.rs#send_step_message`,
      `${PAGER}/app/dispatch/standalone_traces.rs#open_acpx`,
      `${PAGER}/app/dispatch/standalone_traces.rs#open_live_in`,
      `${PAGER}/app/dispatch/standalone_traces.rs#leave_view`,
    ],
    done: [
      "In a transcript opened from `gb acpx`, `v` opens that agent's timings, and Esc goes back the way it came.",
      "`Tab` in that transcript moves to the step's next running agent, and wraps round.",
      "`m` messages the running step, and the message shows as sent, then received, or the screen says why not.",
    ],
    brief: [
      "- In a transcript opened from `grok acpx`, `v` opens the Traces timings for that agent, and Esc returns to the transcript, then to the same step.",
      "- `Tab` in that transcript moves to the next running agent of the step, and wraps round.",
      "- `m` messages the running step. The message shows in its conversation as sent, then as received. If the step cannot take one, the screen says why.",
      "- The footer lists exactly the keys that work on that screen.",
      `- Start in ${PAGER}/views/workflow_agent.rs, ${PAGER}/views/acpx_modal/run.rs, ${PAGER}/piw/client.rs and ${PAGER}/app/dispatch/standalone_traces.rs.`,
    ],
  },
  {
    id: "chat",
    title: "Three chat bugs: double Worked for, /model in gb pi, lost message in gb fork",
    core: [2, 3],
    code: [
      `${PAGER}/app/turn_completion.rs#push_turn_terminal_marker`,
      `${PAGER}/app/turn_completion.rs#finalize_turn_from_terminal`,
      `${PAGER}/app/turn_completion.rs#finalize_child_view_turn`,
      `${PAGER}/app/turn_completion.rs#terminal_marker`,
      `${PAGER}/slash/commands/model.rs#run`,
      `${PAGER}/app/dispatch/prompt.rs#dispatch_send_prompt`,
      `${PAGER}/app/dispatch/prompt.rs#dispatch_queue_follow_up`,
      `${PAGER}/app/dispatch/prompt.rs#handle_prompt_response`,
    ],
    done: [
      "In `gb fork`, waking a finished subagent with a message shows \"Worked for…\" once.",
      "`/model` in `gb pi` lets a person choose a model and see it change.",
      "In `gb fork`, a message sent while the main agent is busy is always on screen as waiting, sent or refused.",
    ],
    brief: [
      '- "Worked for…" appears twice after a finished subagent is woken. One turn gets one line.',
      '- `/model` in `gb pi` fails with "Method not found". `gb pi` runs the stock `pi-acp` (/opt/homebrew/lib/node_modules/pi-acp/dist/index.js), which offers both `unstable_setSessionModel` and `setSessionConfigOption`; `ModelSwitchWire` in acp/model_state.rs picks the request. Use the one that works, and let the person choose a model and see it change.',
      "- A message sent to a busy main agent in `gb fork` was seen nowhere. Trace a message from Enter to the agent: at every point it is on screen as waiting, sent or refused.",
      `- Start in ${PAGER}/app/turn_completion.rs and ${PAGER}/app/dispatch/prompt.rs.`,
    ],
  },
];
const gateChoices = defineHumanChoices({
  land: choice({ label: "Land it on main and install it on both Macs. If the code changed since the build, it is built again first" }),
  without: choice({ label: "Land without the broken ones. They are taken out, the old behaviour comes back, and it is built and checked once more" }),
  again: choice({ label: "Fix what is listed, then build once more and review again" }),
  stop: choice({ label: "Stop. Keep the work in the checkout" }),
});

/** One fixed path, so an agent's permission can name it. */
const isRecord = (v: unknown): v is Dict => typeof v === "object" && v !== null && !Array.isArray(v);
const nonEmpty = (v: unknown): v is string => typeof v === "string" && v.trim() !== "";
const strings = (v: unknown) => (Array.isArray(v) ? v.map(String).filter((s) => s.trim() !== "") : []);
const at = (rel: string) => path.join(process.cwd(), rel);
/** Input `{ "continueRun": "<run id>" }` carries on after a run that stopped: its findings and finished slices are reused. */
const continued = (ctx: Ctx) => (isRecord(ctx.input) && nonEmpty(ctx.input.continueRun) ? path.basename(ctx.input.continueRun) : undefined);
const sliceDir = (ctx: Ctx) => path.join(DATA, "runs", continued(ctx) ?? ctx.state.runId);
/** What was taken out before landing, as a patch on what landed. */
const takenOut = (ctx: Ctx) => path.join(sliceDir(ctx), "taken-out.patch");
function fail(message: string): never {
  throw new Error(message);
}

function runSync(command: string, args: string[]) {
  const r = spawnSync(command, args, { cwd: process.cwd(), encoding: "utf8", maxBuffer: 32 * 1024 * 1024 });
  return { ok: r.status === 0, stdout: r.stdout ?? "", stderr: r.stderr ?? "" };
}

function runAsync(command: string, args: string[], signal: AbortSignal) {
  return new Promise<{ ok: boolean; out: string; code: number | null }>((resolve) => {
    const child = spawn(command, args, { cwd: process.cwd(), signal, stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    const take = (chunk: Buffer) => {
      out = (out + chunk.toString()).slice(-2_000_000);
    };
    child.stdout.on("data", take);
    child.stderr.on("data", take);
    child.on("error", (err) => resolve({ ok: false, out: `${out}\n${String(err)}`, code: null }));
    child.on("close", (code) => resolve({ ok: code === 0, out, code }));
  });
}

function gitOk(args: string[], env = process.env) {
  const r = spawnSync("git", args, { cwd: process.cwd(), encoding: "utf8", env, maxBuffer: 32 * 1024 * 1024 });
  if (r.status !== 0) fail(`git ${args[0]} failed: ${(r.stderr || r.stdout || String(r.error ?? "")).trim()}`);
  return r.stdout.trim();
}

async function build(kind: "check" | "release", signal: AbortSignal) {
  const r = await runAsync("zsh", [at(BUILD), kind], signal);
  if (r.code === 75) fail(`${r.out.trim()}. Free some space, then start again with { "continueRun": "<this run's id>" }`);
  return r;
}

async function waitCargoFree(signal: AbortSignal) {
  while (spawnSync("pgrep", ["-x", "cargo"]).status === 0) {
    signal.throwIfAborted();
    await new Promise((resolve) => setTimeout(resolve, 4000));
  }
}

/** How often `node` ran since the last of `marks`. */
const runsSince = (ctx: Ctx, node: string, ...marks: string[]) => {
  const steps = visited(ctx);
  return steps.slice(Math.max(...marks.map((m) => steps.lastIndexOf(m))) + 1).filter((id) => id === node).length;
};
const visited = (ctx: Ctx) => (ctx.state.steps as { nodeId: string }[]).map((s) => s.nodeId);
const lastOf = (ctx: Ctx, ...ids: string[]) => visited(ctx).filter((id) => ids.includes(id)).at(-1);

/** Where the integrator stopped, if it has not finished since: the first retry after the last compile. */
const stoppedAt = (ctx: Ctx) => visited(ctx).indexOf("retry_integrate", visited(ctx).lastIndexOf("compile") + 1);
const unfinished = (ctx: Ctx) => stoppedAt(ctx) >= 0;
/** The step the integrator works for. One that stopped gets the same work again, unless a person chose set_aside since. */
const workFrom = (ctx: Ctx) => {
  const steps = visited(ctx);
  const stop = stoppedAt(ctx);
  if (stop >= 0 && steps.lastIndexOf("set_aside") > stop) return "set_aside";
  return (stop < 0 ? steps : steps.slice(0, stop)).filter((id) => ["place", "compile", "build_and_fuzz", "decide", "gate", "set_aside"].includes(id)).at(-1);
};
/** Every brief and every edit that did not fit, for an integrator that starts without memory of them. */
const briefFile = (ctx: Ctx) => path.join(sliceDir(ctx), "integrator-brief.md");
const briefsAndLeft = (left: Left[]) =>
  SLICES.flatMap((s) => [
    `# ${s.title}`,
    ...briefOf(s),
    "",
    ...left.filter((l) => partOf(l.id) === s).flatMap((l) => [`Not put in, from ${l.id}: ${l.why}`, l.text, ""]),
  ]).join("\n");

const compileTrouble = (out: string) => {
  const i = out.search(/^error(\[E\d+\])?:/m);
  return (i >= 0 ? out.slice(i) : out.slice(-10_000)).slice(0, 24_000);
};

/** The code as it stands in the checkout, as one git tree id. The real index is not touched. */
function codeTree() {
  const dir = fs.mkdtempSync(path.join(tmpdir(), "round-3-index-"));
  const env = { ...process.env, GIT_INDEX_FILE: path.join(dir, "index") };
  try {
    gitOk(["read-tree", "HEAD"], env);
    gitOk(["add", "-A", "--", ...STAGE], env);
    return gitOk(["write-tree"], env);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}
const sha = (file: string) => createHash("sha256").update(fs.readFileSync(file)).digest("hex");
type CoreCheck = { id: string; state: "works" | "broken" | "not_tried"; evidence: string };
/** `notes` is everything that is not a broken core feature: it goes to the owner and never starts a build. */
type Review = { core: CoreCheck[]; standing: string; notChecked: string[]; notes: string[] };
type Decided = Review & { route: string };
/** The core features the last review could not call working, for the next one to look at. */
const recheck = (ctx: Ctx) => ((ctx.outputs.decide as Decided | undefined)?.core ?? []).filter((c) => c.state !== "works");
/** What a person chose to land without. `ids` are out, `accepted` were not tried and stay in, `tree` is the code with everything in it. */
type Aside = { route: string; ids: string[]; accepted: string[]; tree: string };
const asideOf = (ctx: Ctx) => ctx.outputs.set_aside as Aside | undefined;
const isOut = (ctx: Ctx, id: string) => (asideOf(ctx)?.ids ?? []).includes(id);
/** The core features this review tries. Nothing: all of them. After something was taken out, that and the rest of its part. */
const toTry = (ctx: Ctx): CoreCheck[] => {
  if (lastOf(ctx, "decide", "set_aside") !== "set_aside") return recheck(ctx);
  const parts = new Set((asideOf(ctx)?.ids ?? []).map((id) => id.split(".")[0]));
  return ((ctx.outputs.decide as Decided | undefined)?.core ?? []).filter((c) => parts.has(c.id.split(".")[0]));
};
const lineOf = (ctx: Ctx, id: string) => {
  const text = core.find((c) => c.id === id)?.text;
  return isOut(ctx, id) ? `Taken out on purpose: "${text}" It works when this behaves as it did before round 3, and nothing of the new feature is left on screen.` : text;
};
/** The second release build starts by itself. Any later one needs a person at the gate. */
const secondBuildLeft = (ctx: Ctx, builds: number) => builds < 2 && !visited(ctx).includes("gate");
type Left = { id: string; why: string; text: string };
type Placed = { files: string[]; left: Left[] };
type Packet = { id: string; context: string[]; outputs: string[]; asksForEdits: boolean };
type Candidate = { tree: string; binaries: Record<string, string> };
const builtFiles = (): Record<string, string> => Object.fromEntries(BINARIES.map((b) => [b, sha(at(`target/release/${b}`))]));
const candidateOf = (ctx: Ctx) => (ctx.outputs.build_and_fuzz as { candidate?: Candidate } | undefined)?.candidate;
/** Why the checkout is no longer the build that was looked at, or nothing. */
function changedSince(c: Candidate) {
  if (codeTree() !== c.tree) return "the code changed after it was built";
  const now = builtFiles();
  const other = BINARIES.filter((b) => now[b] !== c.binaries[b]);
  return other.length ? `rebuilt since: ${other.join(", ")}` : "";
}

/** Code files that differ from the commit this run started on. */
function changedFiles(ctx: Ctx) {
  const { baseHead } = load(ctx, "base", { baseHead: "HEAD" });
  const list = (args: string[]) => gitOk(args).split("\n").filter(Boolean);
  return new Set([...list(["diff", "--name-only", baseHead, "--", ...PATHS]), ...list(["ls-files", "--others", "--exclude-standard", "--", ...PATHS])]);
}

const saved = (ctx: Ctx, step: string) => path.join(sliceDir(ctx), `${step}.json`);
const save = (ctx: Ctx, step: string, value: unknown) => fs.writeFileSync(saved(ctx, step), JSON.stringify(value, null, 2));

function load<T>(ctx: Ctx, step: string, otherwise: T): T {
  return fs.existsSync(saved(ctx, step)) ? (JSON.parse(fs.readFileSync(saved(ctx, step), "utf8")) as T) : otherwise;
}

const briefOf = (slice: Slice) => [...slice.brief, "", "What must work at the end:", ...slice.done.map((d) => `- ${d}`)];

const core = SLICES.flatMap((s) => s.core.map((n) => ({ id: `${s.id}.${n}`, text: s.done[n - 1] ?? "" })));
const partOf = (id: string) => SLICES.find((s) => id === s.id || id.startsWith(`${s.id}-`));
const relOf = (entry: string) => entry.replace(/^[^:]+:/, "").replace(/#L\d+-\d+$/, "");
const isEdits = (rel: string) => rel.endsWith(".edits.md");
const inScope = (rel: string) => path.normalize(rel) === rel && PATHS.some((p) => rel.startsWith(`${p}/`));

function packets(): { base: string; tasks: Packet[] } {
  if (!fs.existsSync(at(PACKETS))) fail(`the build packets are not made yet: ${PACKETS} is missing. It needs at least one packet for each of ${SLICES.map((s) => s.id).join(", ")}`);
  const dump = [
    "import json, runpy, sys",
    "m = runpy.run_path(sys.argv[1])",
    "print(json.dumps({'base': m.get('BASE', ''), 'tasks': [{'id': t['custom_id'], 'context': t.get('context_files', []), 'outputs': t['output_files'], 'asksForEdits': '## Edit' in t['prompt']} for t in m['TASKS']]}))",
  ].join("\n");
  const r = runSync("python3", ["-c", dump, at(PACKETS)]);
  if (!r.ok) fail(`${PACKETS} could not be read:\n${r.stderr.slice(-2000)}`);
  return JSON.parse(r.stdout) as { base: string; tasks: Packet[] };
}

/** What would waste a send, or make a return unusable. */
function packetProblems({ base, tasks }: { base: string; tasks: Packet[] }) {
  const problems: string[] = [];
  const without = SLICES.filter((s) => !tasks.some((t) => partOf(t.id) === s)).map((s) => s.id);
  if (without.length) problems.push(`no packet for: ${without.join(", ")}`);
  for (const t of tasks) {
    if (!partOf(t.id)) problems.push(`${t.id}: belongs to no part. Name it <part> or <part>-<name>`);
    for (const rel of t.outputs.map(relOf)) {
      if (isEdits(rel)) {
        if (!t.asksForEdits) problems.push(`${t.id}: its prompt does not give the edit list format`);
      } else if (!inScope(rel)) problems.push(`${t.id}: ${rel} is outside ${PATHS.join(" and ")}`);
      else if (fs.existsSync(at(rel))) problems.push(`${t.id}: ${rel} already exists, so it needs an edit list`);
    }
  }
  const quoted = [...new Set(tasks.flatMap((t) => t.context.map(relOf)))];
  if (!base || !runSync("git", ["cat-file", "-e", `${base}^{commit}`]).ok) problems.push("BASE must be the commit the packets were cut from");
  else if (quoted.length) {
    const moved = gitOk(["diff", "--name-only", base, "HEAD", "--", ...quoted]);
    if (moved) problems.push(`these files changed since the packets were cut, so their line ranges are stale:\n${moved}`);
  }
  const check = runSync("python3", [ENGINE, "check", at(PACKETS)]);
  if (!check.ok) problems.push((check.stderr || check.stdout).trim().slice(-3000));
  return problems;
}

const isOpus = (t: Packet) => OPUS.includes(t.id);
const buildDir = (ctx: Ctx) => path.join(sliceDir(ctx), "build");
/** Where `slices` put one returned file. */
const returnedFile = (ctx: Ctx, rel: string) => path.join(buildDir(ctx), path.basename(fs.realpathSync(process.cwd())), rel);

/** Why a packet has no usable return, or nothing. */
function notReturned(ctx: Ctx, t: Packet) {
  const usage = path.join(buildDir(ctx), "_returns", `${t.id}.usage.json`);
  if (!fs.existsSync(usage)) return "nothing came back";
  const { ok, error } = JSON.parse(fs.readFileSync(usage, "utf8")) as { ok: boolean; error?: string };
  if (!ok) return error || "it failed";
  return t.outputs.every((o) => fs.existsSync(returnedFile(ctx, relOf(o)))) ? "" : "a returned file is missing";
}

/** Runs the engine in its own process group, so stopping the run also stops the calls it started. */
function sendPackets(ids: string[], out: string, signal: AbortSignal) {
  return new Promise<void>((resolve, reject) => {
    const log = fs.openSync(path.join(out, "slices.log"), "a");
    const child = spawn("python3", [ENGINE, "acp", at(PACKETS), "--only", ids.join(","), "--output", out, ...BUILDER], { cwd: out, detached: true, stdio: ["ignore", log, log] });
    fs.closeSync(log);
    const stop = () => {
      try {
        if (child.pid) process.kill(-child.pid, "SIGTERM");
      } catch {
        // Already gone.
      }
    };
    signal.addEventListener("abort", stop, { once: true });
    if (signal.aborted) stop();
    child.on("error", reject);
    child.on("close", () => {
      signal.removeEventListener("abort", stop);
      resolve();
    });
  });
}

/** One pi-workflows command, and the JSON it prints. */
function piw(args: string[]) {
  return new Promise<Dict>((resolve, reject) => {
    execFile(process.execPath, [PIW, ...args, "--json"], { cwd: process.cwd(), encoding: "utf8", maxBuffer: 64 * 1024 * 1024 }, (error, stdout, stderr) => {
      if (error) return reject(new Error((stderr || stdout || error.message).trim().slice(-1000)));
      try {
        resolve(JSON.parse(stdout) as Dict);
      } catch {
        reject(new Error(`pi-workflows ${args[0]} printed no JSON`));
      }
    });
  });
}
const ENDED = ["completed", "failed", "timed_out", "cancelled"];

/** Waits for a run to end. The server queues what it has no room for. */
async function endOf(runId: string, signal: AbortSignal) {
  for (let misses = 0; ; ) {
    signal.throwIfAborted();
    try {
      const status = String((await piw(["run", runId])).status);
      if (ENDED.includes(status)) return status;
      misses = 0;
    } catch (error) {
      misses += 1;
      if (misses >= 10) throw error;
    }
    await sleep(Number(process.env.ROUND3_POLL_MS ?? 5000), undefined, { signal });
  }
}

/** Each packet as its own run, all started together. One that failed is started once more, one that a person cancelled is not. */
async function sendOpus(ctx: Ctx, tasks: Packet[]) {
  const runs = load<Record<string, string>>(ctx, "opus-runs", {});
  const live = new Set<string>();
  const one = async (t: Packet) => {
    // After a restart of this step, a run from before it is waited for and not started twice.
    let runId = runs[t.id];
    for (let sends = 0; notReturned(ctx, t); ) {
      let why = "";
      try {
        if (!runId) {
          if (sends >= 2) return;
          sends += 1;
          const input = { id: t.id, dir: buildDir(ctx), repo: path.basename(fs.realpathSync(process.cwd())), outputs: t.outputs.map(relOf) };
          runId = String((await piw(["start", at(OPUS_PACKET), "--input", JSON.stringify(input), "--cwd", process.cwd()])).runId);
          runs[t.id] = runId;
          save(ctx, "opus-runs", runs);
        }
        live.add(runId);
        const status = await endOf(runId, ctx.signal);
        live.delete(runId);
        why = status === "completed" ? "" : `its run ${runId} ${status === "timed_out" ? "ran out of time" : status}`;
        if (status === "cancelled") sends = 2;
      } catch (error) {
        ctx.signal.throwIfAborted();
        why = error instanceof Error ? error.message : String(error);
      }
      runId = undefined;
      if (why && notReturned(ctx, t)) {
        const usage = path.join(buildDir(ctx), "_returns", `${t.id}.usage.json`);
        fs.mkdirSync(path.dirname(usage), { recursive: true });
        fs.writeFileSync(usage, JSON.stringify({ slice: t.id, ok: false, error: why }, null, 2));
      }
    }
  };
  try {
    await Promise.all(tasks.map(one));
  } finally {
    // Only when this step was stopped: its packets stop with it.
    await Promise.allSettled([...live].map((id) => piw(["cancel", id])));
  }
}

/** Works out every change in memory first, then writes them all. An edit goes in only where its old text is there exactly once. */
function placeReturns(ctx: Ctx, tasks: Packet[]): Placed {
  const texts = new Map<string, string>();
  const left: Left[] = [];
  const read = (rel: string) => texts.get(rel) ?? (inScope(rel) && fs.existsSync(at(rel)) ? fs.readFileSync(at(rel), "utf8") : undefined);
  for (const t of tasks) {
    const why = notReturned(ctx, t);
    if (why) {
      left.push({ id: t.id, why: `${why}. Write this part yourself`, text: "" });
      continue;
    }
    for (const rel of t.outputs.map(relOf)) {
      const text = fs.readFileSync(returnedFile(ctx, rel), "utf8");
      if (!isEdits(rel)) {
        if (read(rel) === undefined) texts.set(rel, text);
        else left.push({ id: t.id, why: `another packet already made ${rel}`, text });
        continue;
      }
      const sections = text.split(/^(?=## )/m).filter((x) => x.startsWith("## "));
      if (!sections.some((x) => x.startsWith("## Edit"))) left.push({ id: t.id, why: "no edits could be read from what it returned", text });
      for (const section of sections) {
        if (!section.startsWith("## Edit")) {
          left.push({ id: t.id, why: "its notes for you", text: section });
          continue;
        }
        const file = /^Path:\s*`?([^`\n]+)`?/m.exec(section)?.[1]?.trim() ?? "";
        const before = /^OLD:[ \t]*\n~~~[^\n]*\n([\s\S]*?)\n~~~/m.exec(section)?.[1];
        const after = /^NEW:[ \t]*\n~~~[^\n]*\n(?:([\s\S]*?)\n)?~~~/m.exec(section);
        const now = read(file);
        const found = before && now !== undefined ? now.split(before).length - 1 : 0;
        if (!before || !after || now === undefined || found !== 1) {
          left.push({ id: t.id, why: now === undefined ? `there is no file ${file || "named"} to edit` : `its old text is in ${file} ${found} times`, text: section });
          continue;
        }
        const i = now.indexOf(before);
        texts.set(file, now.slice(0, i) + (after[1] ?? "") + now.slice(i + before.length));
      }
    }
  }
  for (const [rel, text] of texts) {
    fs.mkdirSync(path.dirname(at(rel)), { recursive: true });
    fs.writeFileSync(at(rel), text);
  }
  return { files: [...texts.keys()], left };
}

const BUILD_ENV = () => `env GB_PAGER=${at("target/release/xai-grok-pager")} GB_GROK_ACPX_ACP=${at("target/release/grok-acpx-acp")} GB_GROK_PI_ACP=${at("target/release/grok-pi-acp")}`;
const useBuild = (ctx: Ctx, session: string) => [
  "# The build",
  `\`${BUILD_ENV()} ${GB} claude\`, and the same with \`pi\`, \`grok-pi\`, \`fork\` or \`acpx\` at the end. Start it with \`--interactive\` in \`rex window new\`.`,
  `- Workflow screen: open this run, ${ctx.state.runId}, in \`acpx\`. Do not start or stop workflow runs.`,
  "- Glass: in `rex capture --format=html`, a see-through cell has no background colour.",
  "- Agents on this Mac: the list also shows Sab's own running agents. Message, open or stop only the ones you started.",
  "- Copying: save the clipboard with `pbpaste` before you start and put it back with `pbcopy` at the end.",
  "",
  ...rexRules(ctx, session),
  "",
  ...MODELS,
];

/** The integrator is one agent in one session, every time. It only checks for compiler errors. It never makes a build. */
const INTEGRATOR_TOOLS = [
  "Read", "Edit", "Write", "Grep", "Glob", "Bash(rg:*)", "Bash(ls:*)", "Bash(sleep:*)", "Bash(gortex:*)", "Bash(git diff:*)", "Bash(git status:*)",
  `Bash(${BUILD} check)`, "Bash(bombadil:*)",
];
/** The compiler errors of the step that stopped the run, or nothing. */
const stillBroken = (ctx: Ctx) => {
  const last = lastOf(ctx, "compile", "build_and_fuzz");
  const error = last ? String((ctx.outputs[last] as Dict | undefined)?.buildError ?? "") : "";
  return error ? [error] : [];
};
const bombadilNotes = (ctx: Ctx) => ["# What Bombadil found", String((ctx.outputs.build_and_fuzz as Dict | undefined)?.bombadilNotes || "It has not run.")];

const rexRules = (ctx: Ctx, session: string) => [
  "# Windows",
  `- Make one Rex session, \`rex session new ${session} -c /tmp\`, and open every window there with \`-s ${session} --focus=false --keep-open\`. Open nothing in any other session: that is where Sab works.`,
  "- At most 4 windows at once, and close each when you are done with it. Reuse a window instead of opening another. At the end, `rex session kill " + session + "`, also when something failed.",
  `- Drive them with \`rex send-key\`, \`rex send\` and \`rex capture\`, always with \`-s ${session} -b <block>\`: without \`-s\`, Rex only looks in the session you run in. Never use Ghostty or tmux.`,
  "- The mouse works through `rex send`, with columns and rows counted from 1: press `$'\\x1b[<0;COL;ROWM'`, then one `$'\\x1b[<32;COL;ROWM'` for each step of the drag, then release with `$'\\x1b[<0;COL;ROWm'` (small m).",
];

/** The demo from acpx-polish, so the workflow screen has something to open. */
const DEMO_WORKFLOW = `import { agent, defineWorkflow } from "@osolmaz/pi-workflows";
export default defineWorkflow({
  source: import.meta.url,
  name: "alpha",
  title: "Alpha demo",
  startAt: "step1",
  nodes: {
    step1: agent({ agent: "claude", model: "sonnet", allowedTools: ["Read"], prompt: () => "Read file", expectedOutput: '{ "ok": true }' }),
  },
  edges: [],
});
`;

/** Runs one Bombadil script on the built program in a throwaway home, and says what it found. */
async function bombadil(screen: string, spec: string, seconds: number, start: (root: string) => string, signal: AbortSignal) {
  const root = fs.mkdtempSync("/tmp/bombadil-fork-round-3-");
  try {
    const limits = ["--columns", "100", "--rows", "32", "--time-limit-fuzz", `${seconds}s`, "--time-limit-run", `${Math.min(seconds, 20)}s`];
    const r = await runAsync("bombadil", ["terminal", "fuzz", "--specification", at(spec), "--exit-on-violation", ...limits, "--output-path", path.join(root, "fuzz.bin"), "--", "sh", "-c", start(root)], signal);
    if (r.ok) return `## ${screen}: every check held.`;
    const made = (f: string) => fs.statSync(path.join(root, f)).mtimeMs;
    const trace = fs.readdirSync(root).filter((f) => /^fuzz.*\.bin$/.test(f)).sort((a, b) => made(a) - made(b)).at(-1);
    const screens = trace ? runSync("bombadil", ["trace", path.join(root, trace), "--screen"]).stdout.slice(-6000) : "";
    return `## ${screen}: a check failed, or it could not run (exit ${r.code})\n${r.out.slice(-8000)}\n\nLast screens:\n${screens}`;
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
}

async function fuzz(signal: AbortSignal) {
  const hub = bombadil("Workflow screen", SPEC, 25, (root) => {
    const demo = path.join(root, "repos/demo");
    fs.mkdirSync(path.join(demo, ".pi/workflows"), { recursive: true });
    fs.writeFileSync(path.join(demo, ".pi/workflows/alpha.workflow.ts"), DEMO_WORKFLOW);
    return `cd ${demo} && exec env -u PAGER HOME=${root} ${at("target/release/xai-grok-pager")} --agent-cmd ${at("target/release/grok-acpx-acp")}`;
  }, signal);
  const ready = [CHAT_SPEC, CHAT_START].every((f) => fs.existsSync(at(f)));
  const chat = ready
    ? bombadil("Chat flows", CHAT_SPEC, 90, (root) => `exec env -u PAGER HOME=${root} bash ${at(CHAT_START)} ${at("target/release")}`, signal)
    : `## Chat flows: not run, because ${CHAT_SPEC} or ${CHAT_START} is missing. Write them.`;
  return (await Promise.all([hub, chat])).join("\n\n");
}

export default defineWorkflow({
  source: import.meta.url,
  name: "fork-round-3",
  title: "Round 3 · finish the Grok Fork upgrade",
  startAt: "prepare",
  maxSteps: 150,
  nodes: {
    prepare: action({
      effect: idempotentEffect("fork-round-3.prepare"),
      statusDetail: "Build packets ready, clean tree, latest main",
      timeoutMs: 10 * 60_000,
      run: (ctx) => {
        const head = () => gitOk(["rev-parse", "HEAD"]);
        if (continued(ctx)) {
          const { baseHead } = load(ctx, "base", { baseHead: "" });
          // A commit that leaves the code and the packets alone, such as a fix to this workflow, does not matter.
          const same = baseHead !== "" && runSync("git", ["diff", "--quiet", baseHead, "HEAD", "--", ...PATHS, PACKETS]).ok;
          if (!same) fail(`cannot continue: that run started on ${baseHead || "an unknown commit"}, and the checkout is on ${head()}`);
        } else {
          // Files outside the code, such as notes beside the workflows, neither block the run nor land with it.
          const dirty = [gitOk(["status", "--porcelain", "--untracked-files=no"]), gitOk(["ls-files", "--others", "--exclude-standard", "--", ...PATHS])].filter(Boolean).join("\n");
          if (dirty) fail(`the code must be unchanged before several agents write in it:\n${dirty}`);
          gitOk(["pull", "--ff-only", "origin", "main"]);
        }
        const made = packets();
        const problems = packetProblems(made);
        if (problems.length) fail(`${PACKETS} is not ready to send:\n- ${problems.join("\n- ")}`);
        fs.mkdirSync(buildDir(ctx), { recursive: true });
        if (!continued(ctx)) save(ctx, "base", { baseHead: head() });
        return { baseHead: head(), packets: made.tasks };
      },
    }),

    write: action({
      effect: idempotentEffect("fork-round-3.write"),
      statusDetail: "All packets: Neon's here, each of Opus's as its own run",
      timeoutMs: 6 * 60 * 60_000,
      run: async (ctx) => {
        const all = (ctx.outputs.prepare as { packets: Packet[] }).packets;
        const opus = all.filter(isOpus);
        if (opus.length) {
          const made = runSync("python3", [ENGINE, "acp", at(PACKETS), "--only", opus.map((t) => t.id).join(","), "--output", buildDir(ctx), "--dry-run"]);
          if (!made.ok) fail(`the packets for Opus could not be written:\n${(made.stderr || made.stdout).slice(-3000)}`);
        }
        const neon = async () => {
          const waiting = () => all.filter((t) => !isOpus(t) && notReturned(ctx, t));
          for (let sends = 0; sends < 2 && waiting().length; sends += 1) {
            await sendPackets(waiting().map((t) => t.id), buildDir(ctx), ctx.signal);
            ctx.signal.throwIfAborted();
          }
        };
        const sent = await Promise.allSettled([neon(), sendOpus(ctx, opus)]);
        ctx.signal.throwIfAborted();
        for (const r of sent) if (r.status === "rejected") throw r.reason;
        const missing = all.filter((t) => notReturned(ctx, t)).map((t) => ({ id: t.id, why: notReturned(ctx, t) }));
        if (missing.length === all.length) fail(`no packet came back. ${missing[0]?.why}. See ${path.join(buildDir(ctx), "slices.log")}`);
        // Without any of Opus's packets the integrator would have to write the hardest parts itself.
        if (opus.length && opus.every((t) => notReturned(ctx, t))) fail(`none of the Opus packets came back. ${notReturned(ctx, opus[0]!)}. Start again with { "continueRun": "${path.basename(sliceDir(ctx))}" } to keep the others`);
        return { returned: all.length - missing.length, missing };
      },
    }),

    place: action({
      effect: idempotentEffect("fork-round-3.place"),
      statusDetail: "Put the returned code into the checkout",
      run: (ctx) => {
        const before = load<Placed | undefined>(ctx, "placed", undefined);
        const keep = (placed: Placed) => {
          fs.mkdirSync(sliceDir(ctx), { recursive: true });
          fs.writeFileSync(briefFile(ctx), briefsAndLeft(placed.left));
          return placed;
        };
        if (before && before.files.some((f) => changedFiles(ctx).has(f))) return keep(before);
        const placed = placeReturns(ctx, (ctx.outputs.prepare as { packets: Packet[] }).packets);
        if (!placed.files.length) fail("nothing that came back fits the code");
        save(ctx, "placed", placed);
        return keep(placed);
      },
    }),

    integrate: agent({
      agent: "claude",
      model: OPUS_MODEL,
      session: "work",
      allowedTools: INTEGRATOR_TOOLS,
      timeoutMs: 5 * 60 * 60_000,
      prompt: (ctx) => {
        const work = () => {
          const check = `Check it with \`${BUILD} check\`, from the top of the checkout. It finds compiler errors and makes no program. It waits while another project builds. The first one starts from nothing and is long, so run it in the background; if it is cut off, run it again and it carries on. Fix everything you can see before each check, so there are few. Do not make a build, do not compile, run or write the pager's own tests, and do not commit.`;
          const from = workFrom(ctx);
          if (from === "compile" || from === "build_and_fuzz") {
            return ["It does not compile. Fix every compiler error.", check, "", "# Compiler errors", String((ctx.outputs[from] as Dict).buildError ?? "")].join("\n");
          }
          if (from === "set_aside") {
            const { baseHead } = load(ctx, "base", { baseHead: "HEAD" });
            const seen = ctx.outputs.decide as Decided;
            return [
              "The owner wants to land this without the core features below, because they are broken. Take them out and put back how those places worked before. Do not try to fix them.",
              `- \`git diff ${baseHead} -- <file>\` shows the old code beside the new.`,
              "- Take out all of each one: its keys, settings, commands, footer hints, help text and its steps in the Bombadil spec. A key it took over does again what it did before.",
              "- Every other feature stays exactly as it is. Where one of them uses code of a feature you take out, keep that code.",
              check,
              "",
              "# Take out",
              ...asideOf(ctx)!.ids.map((id) => `- ${core.find((c) => c.id === id)?.text}\n  ${seen.core.find((c) => c.id === id)?.evidence ?? ""}`),
              ...stillBroken(ctx),
            ].join("\n");
          }
          if (from === "decide" || from === "gate") {
            const seen = ctx.outputs.decide as Decided | undefined;
            return [
              from === "decide"
                ? "A fresh reviewer used the build, and the core features below are broken. Fix those and nothing else. Another release build comes after you, and it is the last one, so read your own changes again before you submit."
                : "The build was used, and the owner wants one more pass. Fix what is below.",
              check,
              "",
              "# Core features that do not work yet",
              ...recheck(ctx).map((c) => `- ${lineOf(ctx, c.id)}\n  ${c.state === "broken" ? "Broken" : "Not tried"}: ${c.evidence}`),
              ...(from === "gate" ? ["", "# Also on the owner's list", ...(seen?.notes ?? []).map((n) => `- ${n}`), ...stillBroken(ctx)] : []),
              "",
              ...bombadilNotes(ctx),
            ].join("\n");
          }
          const { left } = ctx.outputs.place as Placed;
          return [
            "You are the integrator. Code for eight parts of an upgrade to the Grok fork was written at the same time by workers without tools, who saw only excerpts, and has been put into this checkout. Nothing has been compiled. Make it one working program.",
            "- `git status` and `git diff` show everything that changed.",
            "- Connect every part: module registration, call sites, events, settings. Finish what is missing. Leave no part out, and do not cut one down to make it compile.",
            "- Look for keys used twice, two parts changing the same function, settings missing from the settings window, and footers that show the wrong keys.",
            "- Add nothing that was not asked for.",
            check,
            "A release build comes after you, and a fresh reviewer uses it. You get one pass to fix core features that are broken in it.",
            "",
            "# Bombadil: let it press the keys, so nobody has to",
            `- Write ${CHAT_SPEC}, in the style of ${SPEC}, and ${CHAT_START}. The script gets the folder with the built programs as its first argument and an empty throwaway HOME. It puts saved chats there, two in one project and one in another, and starts the Grok fork on them with no model and no network.`,
            "- The spec presses the keys of these flows and checks the screen after each: `Tab` into the chat, select, `Enter`, `Tab` back to the same place; the jump keys, `gg` and `G`; choosing chats in the sidebar with the list and with the switch keys, the marker following; collapsing the sidebar and bringing it back; a second Grok started in another folder appearing in the list, and leaving it when it quits.",
            "- `bombadil skill show` and `bombadil terminal fuzz --help` explain it. It runs on the release build after you.",
            "",
            briefsAndLeft(left),
          ].join("\n");
        };
        return [
          ...(unfinished(ctx) ? ["The last attempt at this stopped partway. Look at `git diff` first, keep what is right, and finish the rest.", ""] : []),
          work(),
          ...(workFrom(ctx) === "place" ? [] : ["", `Every brief and every edit that did not fit is in ${briefFile(ctx)}. Read it first if you do not remember it.`]),
        ].join("\n");
      },
      expectedOutput: '{ "summary": "what works now", "keys": ["new key: what it does"], "gaps": ["what is missing and why"] }',
      validate: (o) => {
        if (!isRecord(o) || !nonEmpty(o.summary)) fail("submit { summary, keys, gaps }");
        if (!gitOk(["status", "--porcelain", "--", "crates"])) fail("there are no changes under crates/");
        return { summary: o.summary, keys: strings(o.keys), gaps: strings(o.gaps) };
      },
    }),

    retry_integrate: compute({
      run: (ctx) => ({ route: runsSince(ctx, "retry_integrate", "compile", "gate") ? "gate" : "integrate" }),
    }),

    compile: action({
      effect: idempotentEffect("fork-round-3.compile"),
      statusDetail: "cargo check, after any other build on this Mac",
      timeoutMs: 6 * 60 * 60_000,
      run: async (ctx) => {
        const check = await build("check", ctx.signal);
        if (check.ok) return { route: "build_and_fuzz", buildError: "" };
        const failedBefore = runsSince(ctx, "compile", "place", "build_and_fuzz", "decide", "gate");
        return { route: failedBefore >= COMPILE_REPAIRS ? "gate" : "integrate", buildError: compileTrouble(check.out) };
      },
    }),

    build_and_fuzz: action({
      effect: idempotentEffect("fork-round-3.build-and-fuzz"),
      statusDetail: "The release build, then Bombadil on the chat and workflow screens",
      timeoutMs: 6 * 60 * 60_000,
      run: async (ctx) => {
        const from = lastOf(ctx, "integrate", "land");
        const tree = codeTree();
        const built = await build("release", ctx.signal);
        if (!built.ok) {
          const builds = visited(ctx).filter((id) => id === "build_and_fuzz").length + 1;
          return { route: secondBuildLeft(ctx, builds) ? "integrate" : "gate", buildError: compileTrouble(built.out), bombadilNotes: "" };
        }
        if (codeTree() !== tree) fail("the code changed while it was being built, so nobody could say what the build contains");
        const candidate: Candidate = { tree, binaries: builtFiles() };
        const aside = asideOf(ctx);
        if (aside?.ids.length) {
          fs.mkdirSync(sliceDir(ctx), { recursive: true });
          gitOk(["diff", "--binary", `--output=${takenOut(ctx)}`, tree, aside.tree, "--", ...PATHS]);
        }
        return { route: from === "land" ? String((ctx.outputs.land as Dict).next) : "review", buildError: "", bombadilNotes: await fuzz(ctx.signal), candidate };
      },
    }),

    review: agent({
      agent: "claude",
      model: OPUS_MODEL,
      allowedTools: ["Read", "Grep", "Glob", "Bash(rg:*)", "Bash(ls:*)", "Bash(gortex:*)", "Bash(git diff:*)", "Bash(git status:*)", "Bash(sleep:*)", "Bash(pbpaste)", "Bash(pbcopy:*)", "Bash(rex:*)"],
      timeoutMs: 2 * 60 * 60_000,
      prompt: (ctx) =>
        [
          "Use the built Grok fork the way its owner would, with fresh eyes, and say what works. Do not edit files.",
          "",
          ...(toTry(ctx).length
            ? [
                "# Core features to try, in the running program",
                ...toTry(ctx).map((c) => `- ${c.id}: ${lineOf(ctx, c.id)}\n  In the build before this one: ${c.evidence}`),
                "Do not go through the rest again. If you run into a core feature that the last change broke, add it.",
                ...(asideOf(ctx) ? [`The installed program, \`${GB} claude\` without the variables below, is from before round 3. Compare with it.`] : []),
                "",
                "# The other core features, for their ids",
                ...core.filter((c) => !toTry(ctx).some((r) => r.id === c.id)).map((c) => `- ${c.id}: ${lineOf(ctx, c.id)}`),
              ]
            : ["# Core features. Try every one of these first, in the running program", ...core.map((c) => `- ${c.id}: ${c.text}`)]),
          "",
          "# What broken means",
          "- `broken`: you tried it in the running program, tried it a second time, and the owner cannot do what the line says: nothing happens, the wrong thing happens, it loses work, or it hangs or crashes.",
          "- `works`: the owner can do it, even if a detail is off. Wording, spacing, colour, a hint missing from a footer, an odd but harmless edge case, and anything you only saw in the code are never `broken`. They go in `notes`.",
          "- `broken` costs another release build. When you are not sure, it is `works` with a note.",
          "- `not_tried`: you could not get to it. That is not `broken`.",
          "",
          "# Everything that was asked for",
          ...SLICES.flatMap((s) => [`## ${s.title}`, ...s.done.map((d) => `- ${d}`), ""]),
          "- Send real messages while they work: between a Claude and a Pi agent in one Grok, both ways, to an agent in a second Grok window, and to a subagent, in `grok-pi` and `fork`. The goal is what native Grok does: open a running subagent and message it directly. Where that is not possible, agents message each other another way. Try both in `claude` too. A plain `claude` in a terminal can only be read: check that it is listed and says so.",
          "",
          "# What the integrator says, which is not evidence",
          JSON.stringify(ctx.outputs.integrate ?? "It left no report.", null, 1),
          "",
          ...bombadilNotes(ctx),
          "",
          ...useBuild(ctx, "round3-review"),
          "",
          "# Your answer",
          `- \`core\`: ${toTry(ctx).length ? "every id under the first heading" : "every id above"} once, with \`works\`, \`broken\` or \`not_tried\`, and in \`evidence\` what you did and what the screen showed. For \`broken\` also \`cannot\`: what the owner cannot do, in one sentence.`,
          "- `notes`: everything else that is wrong, for the owner to read. Nothing here is fixed or built now.",
        ].join("\n"),
      expectedOutput: '{ "core": [{ "id": "agents.1", "state": "works | broken | not_tried", "evidence": "what you did and saw", "cannot": "only for broken: what the owner cannot do" }], "standing": "where things stand, in a few plain sentences", "notChecked": [], "notes": [] }',
      validate: (o, ctx) => {
        if (!isRecord(o) || !Array.isArray(o.core) || !nonEmpty(o.standing)) fail("submit { core, standing, notChecked, notes }");
        const given = o.core.filter(isRecord);
        const before = ctx.outputs.decide as Decided | undefined;
        const again = toTry(ctx);
        const checks = core.map(({ id }): CoreCheck => {
          const [c, twice] = given.filter((g) => g.id === id);
          const kept = again.length && !again.some((r) => r.id === id) ? before?.core.find((r) => r.id === id) : undefined;
          if (!c && kept) return kept;
          if (!c || twice) fail(`core needs ${id} exactly once`);
          if (c.state !== "works" && c.state !== "broken" && c.state !== "not_tried") fail(`${id}: state is works, broken or not_tried`);
          if (!nonEmpty(c.evidence)) fail(`${id}: say in evidence what you did and saw`);
          if (c.state !== "broken") return { id, state: c.state, evidence: c.evidence };
          if (!nonEmpty(c.cannot)) fail(`${id}: say in cannot what the owner cannot do. If there is nothing, it is works with a note`);
          return { id, state: c.state, evidence: `${c.cannot} ${c.evidence}` };
        });
        return { core: checks, standing: o.standing, notChecked: strings(o.notChecked), notes: [...(again.length ? (before?.notes ?? []) : []), ...strings(o.notes)] };
      },
    }),

    decide: compute({
      run: (ctx) => {
        const seen = ctx.outputs.review as Review;
        const has = (state: CoreCheck["state"]) => seen.core.some((c) => c.state === state);
        const builds = visited(ctx).filter((id) => id === "build_and_fuzz").length;
        const accepted = asideOf(ctx)?.accepted ?? [];
        if (seen.core.every((c) => c.state === "works" || (c.state === "not_tried" && accepted.includes(c.id)))) return { ...seen, route: "land" };
        return { ...seen, route: has("broken") && secondBuildLeft(ctx, builds) ? "integrate" : "gate" };
      },
    }),

    gate: humanDecision({
      audience: "operator",
      choices: gateChoices,
      request: (ctx) => {
        // A reviewer that failed leaves the answer of the loop before it, which is about another build.
        const seen = lastOf(ctx, "review", "decide") === "decide" ? (ctx.outputs.review as Review) : undefined;
        const buildError = stillBroken(ctx).join("");
        const why = String((ctx.outputs.land as Dict | undefined)?.why ?? "");
        const list = (title: string, items: string[]) =>
          items.length ? [{ kind: "section" as const, title }, { kind: "bullets" as const, items: items.map((i) => i.slice(0, 400)) }] : [];
        const text = (c: CoreCheck) => `${isOut(ctx, c.id) ? "Taken out: " : ""}${core.find((x) => x.id === c.id)?.text} ${c.evidence}`;
        const advice = unfinished(ctx) ? "The integrator stopped twice. The code is unfinished and has not been built since, so it cannot land yet: choose one more pass, or stop." : buildError ? "It does not compile." : seen ? seen.standing : "The reviewer did not finish, so nobody fresh has used this build.";
        return {
          title: "Round 3 stopped short: land it anyway?",
          subject: { review: seen ?? null, buildError },
          presentation: {
            schema: "pi-workflows.decision-presentation.v1",
            summary: advice.slice(0, 1500),
            blocks: [
              ...list("Changed since the review", why ? [why] : []),
              ...list("Core, not working", (seen?.core ?? []).filter((c) => c.state !== "works").map(text)),
              ...list("Core, works", (seen?.core ?? []).filter((c) => c.state === "works").map(text)),
              ...list("Compiler errors", buildError ? [buildError] : []),
              ...list("Not checked", seen?.notChecked ?? []),
              ...list("Small notes", (seen?.notes ?? []).slice(0, 12)),
              { kind: "section", title: "Try it" },
              { kind: "paragraph", text: `${BUILD_ENV()} ${GB} claude` },
            ],
          },
        };
      },
    }),

    set_aside: action({
      effect: idempotentEffect("fork-round-3.set-aside"),
      statusDetail: "Keeping the code as it is, before the broken features come out",
      run: (ctx): Aside => {
        const before = asideOf(ctx);
        const left = recheck(ctx);
        const broken = left.filter((c) => c.state === "broken").map((c) => c.id);
        return {
          // With nothing known to be broken there is nothing to take out: it lands as it is, unless it does not compile.
          route: broken.length ? "integrate" : stillBroken(ctx).length ? "gate" : "land",
          ids: [...new Set([...(before?.ids ?? []), ...broken])],
          accepted: left.filter((c) => c.state === "not_tried").map((c) => c.id),
          tree: before?.tree ?? codeTree(),
        };
      },
    }),

    stopped: action({
      effect: idempotentEffect("fork-round-3.stopped"),
      statusDetail: "Stopped by a person. Nothing was pushed or installed",
      run: (ctx) => ({ installed: false, review: ctx.outputs.review ?? null }),
    }),

    land: action({
      effect: manualEffect("git.commit-push"),
      statusDetail: "Commit and push main",
      timeoutMs: 30 * 60_000,
      run: async (ctx) => {
        if (unfinished(ctx)) return { route: "gate", why: "the integrator did not finish, so there is nothing to land" };
        const approved = candidateOf(ctx);
        const changed = approved ? changedSince(approved) : "it does not compile yet";
        // Landing never starts a build unless a person asked for it.
        const asked = lastOf(ctx, "gate", "build_and_fuzz") === "gate";
        if (!approved || changed) return asked ? { route: "build_and_fuzz", next: "land", why: changed } : { route: "gate", why: `${changed}. Landing needs another release build` };
        gitOk(["add", "-A", "--", ...STAGE]);
        // After a rebuild the commit already exists, and only repairs, if any, are new.
        if (gitOk(["diff", "--cached", "--name-only", "--", ...PATHS])) gitOk([
          "commit",
          "-m",
          asideOf(ctx)?.ids.length ? "feat(pager): round 3 of the fork upgrade, without the features that did not work" : "feat(pager): many live agents in one window that message each other, subagent chat box, character cursor, full glass, smooth scrolling, left session sidebar and chat fixes",
          "-m",
          "Built by the fork-round-3 workflow: parallel slices through acpx, one integrator, Bombadil and a live review.",
          ...(asideOf(ctx)?.ids.length ? ["-m", `Left out:\n${asideOf(ctx)!.ids.map((id) => `- ${core.find((c) => c.id === id)?.text}`).join("\n")}`] : []),
          "-m",
          "Co-authored-by: claude-code opus-5.6",
        ]);
        if (gitOk(["rev-parse", "HEAD^{tree}"]) !== approved.tree) fail("the commit is not the approved code. It is committed here and was not pushed");
        gitOk(["fetch", "origin", "main"]);
        if (!runSync("git", ["merge-base", "--is-ancestor", "origin/main", "HEAD"]).ok) {
          const code = gitOk(["diff", "--name-only", "HEAD...origin/main", "--", ".", ":(exclude).pi", ":(exclude)docs"]);
          const rebase = runSync("git", ["rebase", "--autostash", "origin/main"]);
          if (!rebase.ok) {
            runSync("git", ["rebase", "--abort"]);
            fail(`main has changes that clash with this. Committed here, not pushed:\n${(rebase.stderr || rebase.stdout).slice(-3000)}`);
          }
          // The build does not have the other code in it. A person says whether to build again.
          if (code) return { route: "gate", why: `main brought other code, so landing needs another release build: ${code.split("\n").slice(0, 20).join(", ")}` };
        }
        gitOk(["push", "origin", "HEAD:main"]);
        return { route: "install", commit: gitOk(["rev-parse", "HEAD"]) };
      },
    }),

    install: action({
      effect: manualEffect("fork.install"),
      statusDetail: "Install on both Macs",
      timeoutMs: 60 * 60_000,
      run: async (ctx) => {
        await waitCargoFree(ctx.signal);
        const { binaries } = candidateOf(ctx) ?? fail("there is no build to install");
        const now = builtFiles();
        if (BINARIES.some((b) => now[b] !== binaries[b])) fail("main was pushed, but target/release is no longer the approved build, so nothing was installed");
        // --as-built copies these files and compares checksums on both Macs. Without it the script would build again.
        const r = await runAsync("zsh", ["scripts/install-fork.sh", "--as-built"], ctx.signal);
        if (!r.ok) fail(`main was pushed, but install failed:\n${r.out.slice(-4000)}`);
        if (sha(path.join(homedir(), ".grok/bin/grok-fork")) !== binaries["xai-grok-pager"]) fail("the installed Grok is not the approved build");
        return { installed: true, land: ctx.outputs.land, review: ctx.outputs.review ?? null, ...(asideOf(ctx)?.ids.length ? { leftOut: asideOf(ctx)!.ids, patch: takenOut(ctx) } : {}) };
      },
    }),
  },
  edges: [
    { from: "prepare", to: "write" },
    { from: "write", to: "place" },
    { from: "place", to: "integrate" },
    { from: "integrate", switch: { on: "$result.outcome", cases: { ok: "compile", failed: "retry_integrate", timed_out: "retry_integrate" } } },
    { from: "retry_integrate", switch: { on: "$.route", cases: { integrate: "integrate", gate: "gate" } } },
    { from: "compile", switch: { on: "$.route", cases: { integrate: "integrate", build_and_fuzz: "build_and_fuzz", gate: "gate" } } },
    { from: "build_and_fuzz", switch: { on: "$.route", cases: { integrate: "integrate", review: "review", land: "land", gate: "gate" } } },
    { from: "review", switch: { on: "$result.outcome", cases: { ok: "decide", failed: "gate", timed_out: "gate" } } },
    { from: "decide", switch: { on: "$.route", cases: { land: "land", integrate: "integrate", gate: "gate" } } },
    humanDecisionEdge({ from: "gate", choices: gateChoices, cases: { land: "land", without: "set_aside", again: "integrate", stop: "stopped" } }),
    { from: "set_aside", switch: { on: "$.route", cases: { integrate: "integrate", land: "land", gate: "gate" } } },
    { from: "land", switch: { on: "$.route", cases: { install: "install", build_and_fuzz: "build_and_fuzz", gate: "gate" } } },
  ],
});
