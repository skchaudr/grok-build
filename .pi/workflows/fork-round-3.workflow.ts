// Round 3: finish the Grok Fork upgrade. Shape from acpx-polish: write, integrate, build with Bombadil, one live review, then a person decides.
import { spawn, spawnSync } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import fs from "node:fs";
import { homedir, tmpdir } from "node:os";
import path from "node:path";
import {
  action,
  agent,
  choice,
  defineHumanChoices,
  defineWorkflow,
  humanDecision,
  humanDecisionEdge,
  idempotentEffect,
  manualEffect,
  textInput,
  type WorkflowActionContext,
  type WorkflowNodeContext,
} from "@osolmaz/pi-workflows";

/**
 *   prefetch        no local code changes, latest main, one Gortex briefing per part; a failed briefing is repaired
 *   write           one Opus agent per part, all editing this checkout at once; none of them compiles
 *   join            the integrator: finishes unfinished parts, makes everything compile and work together, writes Bombadil's chat flows
 *   build_and_fuzz  one release build, then Bombadil presses the keys on the chat and workflow screens
 *   try             the integrator uses the build once, and fixes what is wrong and what Bombadil found
 *   look            a fresh Opus uses the fixed build once: what works, where things stand, and land or one more round
 *   gate            a person decides. No time limit
 *   round           one more round: the integrator fixes, checks on screen, and it lands
 *   land, install   push main, then the same binaries on both Macs
 *
 * The pager's test suite is never compiled or run here.
 */

type Dict = Record<string, unknown>;
type Ctx = WorkflowNodeContext;

const DATA = path.join(homedir(), ".pi/agent/workflows/fork-round-3");
/** Native Grok's guide (native/), Codex's source (codex/) and Zed's theme files (zed/), gathered in round 1. */
const REF = path.join(homedir(), ".pi/agent/workflows/fork-upgrade");
/** What round 2's agents reported, and its comparison with native Grok and Codex. */
const ROUND2 = path.join(REF, "runs/20261225T133608294Z-fork-upgrade-6cb57775");
const SPEC = "tests/bombadil/grok-acpx.spec.ts";
const CHAT_SPEC = "tests/bombadil/grok-chat.spec.ts";
const CHAT_START = "tests/bombadil/grok-chat.sh";
const PAGER = "crates/codegen/xai-grok-pager/src";
const RENDER = "crates/codegen/xai-grok-pager-render/src";
const GB = path.join(homedir(), ".grok-hub/scripts/hub/gb");
/** Everything a slice may change, and all that lands. */
const PATHS = ["crates", "tests/bombadil"];
const STAGE = [...PATHS, ":(exclude,glob)**/*.snap.new"];
const BINARIES = ["xai-grok-pager", "grok-pi-acp", "grok-acpx-acp", "grok-traces"];
const COMPILE_REPAIRS = 2;

const MODELS = [
  "# Models for test messages",
  "- Claude: Haiku only. Pi: `openai-codex` first, then xAI Grok, then a free OpenRouter model. `gb fork`: its own default.",
  "- If a model is refused, use the next one. A refused model is never a reason to report something as untested.",
  "- Keep messages short. Anything that needs no model, such as times, scrolling and the sidebar, is checked with saved chats.",
];

/** `done` is what a person can see working at the end. */
type Slice = { id: string; title: string; graph: string; done: string[]; brief: string[] };
const SLICES: Slice[] = [
  {
    id: "agents",
    title: "The dashboard as a hub: one open Grok manages many agents, Claude and Pi, in any folder",
    graph: "dashboard rows peek reply dispatch attach stop, session roster entries origin activity, FetchRoster effect, session sidebar groups rows, dashboard roster rows, composer route send message, fork session peer agent",
    done: [
      "From one open Grok, the dashboard starts a Claude agent and a Pi agent in two different folders, and both work while you stay there.",
      "It lists them with the agents already running elsewhere on this Mac, plain `claude` in a terminal included: name, agent, folder, and working, idle or waiting for an answer. One that quits leaves within a few seconds.",
      "From the dashboard, without leaving it, you read an agent's latest text and send it a message. It arrives while the agent works and while it is idle, and shows as waiting, delivered or refused.",
      "Opening an agent gives its live conversation with a message box, and one key goes back to the dashboard. The chat you came from is untouched.",
      "An agent waiting for an answer stands out, and you can answer it from there if this Grok started it.",
      "In `gb claude`, the main agent starts another agent, messages it while it works, reads its answer and stops it. It is listed under the main agent.",
    ],
    brief: [
      "This is the most valuable part of the round. Sab wants the dashboard treated \"like a proper hub\", with \"one open session manage many agents\". Agents show up regardless of working directory, as `gb` was meant to do.",
      "- It is also what makes up for subagents: where a Claude or Pi subagent cannot be messaged in its own chat, a full agent started from here can be.",
      'Sab: "Main agent --> some other agent connected to it --> interact/steer both". And: "why must it be subagents, why not get a little creative and have peer agents launched by a main agent, then they absolutely can be".',
      "# What is true today",
      `- The dashboard already lists, peeks, replies, starts, stops and opens agents, but only those in its own process (${PAGER}/app/dispatch/dashboard.rs, ${PAGER}/views/dashboard, docs/user-guide/23-dashboard.md). Grow the hub from it, not a new screen.`,
      "- `gb claude` starts a pager with its own agent and joins nothing. `gb all` starts a private leader that is stopped when that pager exits. So no Grok sees another.",
      `- The pager can already list sessions a leader holds (${PAGER}/app/roster.rs, with working, idle and needs-input states), and the sidebar and dashboard take those rows.`,
      "- Every running Claude Code session, the ones inside `gb claude` included, has a file at ~/.claude/sessions/<pid>.json with sessionId, cwd, name, status and messagingSocketPath. Claude's own SendMessage tool reaches other sessions through that socket.",
      "- `gb` stopped using one shared leader because an old one kept running an old build. One shared process also takes every agent down when it stops.",
      "# What to build",
      "- First, one Grok that manages agents it starts itself: Claude and Pi side by side, each in its own folder, whichever agent `gb` was started with. `gb all` already runs several kinds in one pager.",
      "- Then the agents already running elsewhere on this Mac, in the same list. It works for a plain `gb claude` with nothing else set up, survives any one Grok stopping, and works between an old and a new build. The likely shape: each Grok announces its own sessions in a folder under ~/.grok and takes messages on its own socket there, and Claude sessions outside Grok come from their files above. If the code shows a better one, use it and say why.",
      "- The change stays in this repository. `gb` lives in another one, so do not depend on changing it.",
      "- A message goes to the process that owns the session, which handles it like a typed message: it steers a working agent and starts a turn in an idle one. Never load a session that is running elsewhere into a second process.",
      "- For Claude sessions outside Grok, find out how SendMessage delivers and use that. If it can only be done through a Claude agent, send it through the main agent and say so on screen. If an agent can be seen but not messaged, its row says so.",
      "- The announcing folder and socket are for this user only. A message carries its sender's name, and never answers a permission question for the agent that gets it.",
      "- A peer the main agent starts is a full session in this list, not fire and forget. Routes to build on: SendMessage between two Claude sessions, a chat you fork, and a named `acpx claude` session.",
      "- Agents on other machines are not part of this.",
      "- The sidebar part owns how the sidebar is drawn. Give it rows: running agents from every folder belong in it, grouped by project like the rest. A person's saved sessions keep working as they do now.",
      `- Start in ${PAGER}/app/roster.rs, ${PAGER}/app/session_sidebar.rs, ${PAGER}/app/effects/session_list.rs, ${PAGER}/app/dispatch/dashboard.rs and ${PAGER}/slash/commands/fork.rs.`,
    ],
  },
  {
    id: "steer",
    title: "Open a subagent in its own chat with a message box, as native Grok does",
    graph: "claude subagents bridge, subagent fullscreen view, composer route child messaging, SendMessage tool, follow up behavior steer queue",
    done: [
      "In `gb claude`, `gb pi` and `gb fork`, a running subagent can be opened from the chat, its text and tool calls appear as they happen, and `Esc` on an empty box returns to the same place. The screen names the key that opens it.",
      "The opened subagent has a message box like the main chat's, and shows whether a message is sending, delivered or refused.",
      "In `gb claude` and in `gb pi`, a message typed there reaches the running subagent, or the screen says it cannot and points to the dashboard. Say which of the two each one does.",
      "In `gb fork`, a message steers a running subagent.",
    ],
    brief: [
      "Sab: native Grok's new subagents \"open with a new chat box finally\". Match it.",
      "- Find out first whether it can work for Claude and for Pi: read how each adapter would carry a message to a running subagent, and report the answer for each. Build it where it can work. Where it cannot, the opened subagent says so and names the dashboard's key: the hub part covers that agent. Do not force it.",
      `- Native Grok's guide says how it behaves: ${REF}/native/16-subagents.md, from "When you open a subagent" on. A frame with the child's whole transcript and a composer. \`Enter\` queues or steers as \`follow_up_behavior\` says, the send-now chord steers, \`Space\` goes to the box, \`Esc\` on an empty draft goes back. A refused message keeps its draft and says why.`,
      "- Claude's built-in subagents: the message goes through the main agent's SendMessage tool. `acp/claude_subagents.rs` says no message can reach a child: that is true only of a direct prompt, so correct it.",
      "- `gb pi`: messaging and steering a subagent is written and was never tried. Read it through end to end and finish what is missing. `gb fork` worked for a reviewer; do not break it.",
      "- Sab: \"right now I do not know if I can even watch subagents\". Down from an empty prompt already reaches a running subagent. While one runs, the chat names the key that opens it. The opened view updates live, in all three agents.",
      `- Start in ${PAGER}/acp/claude_subagents.rs and ${PAGER}/app/agent_view/role.rs.`,
    ],
  },
  {
    id: "glass",
    title: "Glass background in a see-through Rex window",
    graph: "glass setting apply_glass theme backgrounds, composer background, code block background, selected row background",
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
    title: "Smooth line-by-line scrolling through a long chat, like Codex",
    graph: "line mode cursor scroll viewport, scrollback nav, gg and G keys, trace view keys, smooth scroll animation",
    done: [
      "Up, Down, j and k move the cursor one row at a time, and with the cursor at the left edge `v` selects whole lines.",
      "Past the bottom or top edge of a long chat, one press moves the view one row, also through tables, code, folded tool groups and very long messages.",
      "Holding the key, half pages, pages and the mouse wheel glide, and the view never jumps to the start of a block.",
      "Text arriving while scrolled up does not move the view.",
      "`gg` and `G` reach the top and bottom in chats, in transcripts opened from `/traces` and in `gb acpx`.",
    ],
    brief: [
      'Sab: "codex offers transcript navigation that is linewise ... not block navigation which is disorienting, in codex it is smooth scrolling viewport, grok it is jarring".',
      "- The line cursor itself landed in round 1. Do not redo it. Another agent is adding a character cursor in line_mode.rs and line_nav.rs, so change those two only for `gg` and for what happens at the edge of the view.",
      "- In a long chat, one key press moves the view by at most one row once the cursor reaches the edge. Holding the key, half pages, pages and the mouse wheel glide. The view never jumps to the start of a block, including past folded tool groups, tables, code and very long messages.",
      "- New text arriving while scrolled up never moves the view.",
      "- `gg` did nothing in an opened transcript although `Home` worked. `gg` and `G` work in chats, Traces transcripts and `grok acpx`, with Vim mode on or off, as long as the composer does not have the keyboard.",
      `- Codex's line mode is ${REF}/codex/codex-rs/tui/src/transcript_view. Read it for behaviour, and write ours on the fork's own types. Start in ${PAGER}/scrollback/state/nav.rs and ${PAGER}/scrollback/state/line_nav.rs.`,
    ],
  },
  {
    id: "copy",
    title: "Move fast, then pick exact text: margin and character selection in the chat, with reply",
    graph: "line mode cursor selection, mouse text selection hit test nearest in range, copy selection text, selection highlight, fold keys h l, next response jump",
    done: [
      "`Tab` from the prompt puts the cursor back where it last was in the chat, same row, same character, same view, also after a message was sent and new text arrived. With no earlier place it starts at the end. `Tab` goes back to the prompt.",
      "h, l, j, k and the arrows move by one character or one displayed row, wrapped rows included. w, b, e, 0, ^ and $ move by word and to the ends of the row, as in vi. `h` on the first character goes to the margin.",
      "With the cursor in the margin, `v` and `V` both select whole lines, and moving up or down adds lines.",
      "During a margin selection, w, e, $ or l puts the cursor on the text and the selection becomes character by character, without losing the line it started on.",
      "On text, `v` selects by character: a selection starts halfway through a wrapped diff line, runs into the next tool call's command and stops mid-line.",
      "`o` moves the other end, so the starting character can be adjusted.",
      "A mouse drag also runs from one message into the next, and `y` copies exactly the same text as the mouse does for the same passage.",
      "On text, `V` selects whole lines and `Y` copies whole lines.",
      "With anything selected, lines or characters, `Enter` puts it in the prompt as a `> ` quote, ready to type, with any draft kept and nothing sent. `Tab` then returns to exactly where `Enter` was pressed, and a second selection and `Enter` adds a second quote below the first reply.",
      "`J`/`K` jump a turn and `{`/`}` jump one message or tool call, and with a selection open they extend it. `Esc` clears the selection, `z` folds and `E` folds all.",
      "No cursor key moves the view while its target is already on screen. A jump to something off screen glides there instead of snapping.",
    ],
    brief: [
      'Sab: "full vi navigation character selection ... preserving the ability to navigate fast and copy large chunks quickly like today, but then also the ability to slow down and be more fine tuned". And: "Grok already offers multi message spanning mouse copy, I am just asking for the same but with my keyboard".',
      "- Today the keyboard cursor stays at the left edge and picks whole lines only. Give it any character, and selections that run from the middle of one message to the middle of another.",
      "- Grok's mouse drag cannot leave the message it starts in: `hit_test_nearest_in_range` keeps the end inside the anchor's entry and range. So extend the shared selection in text_selection.rs until its two ends can sit in different messages, and use it for the mouse and the keyboard: one highlight, one way to turn a selection into text. The messages between the ends are taken whole. Table cell selection inside one table stays as it is.",
      "- What Sab wants, in Sab's words: \"The goal is moving fast when I need to but stop the jarring viewport snapping and finally have something that enables grok build to be a place for precision when I need it\".",
      "- `Tab` in, `Tab` out, with no separate copy mode and no `Ctrl-X [`. Sab: \"I hit tab, I am in the last place I was in the conversation / else I am right at the prompt editor / end\". Remember the place as message, row, character and scroll position. Sending a message or new text arriving must not lose it: today `sync_line_cursor` moves the cursor to the last line whenever the chat follows new text. If the person scrolled the chat after leaving it, the place is what they scrolled to. This cursor replaces the line cursor in `lines` navigation; `blocks` navigation stays as it is.",
      "- The cursor is either in the margin, left of the text, or on a character. Sab: \"if I am anywhere on the margins and not actually on any text, v/V activates selection mode now so as I move up or down I select\". In the margin, up and down stay in the margin, and `v` or `V` selects whole lines. The first visit starts in the margin.",
      "- Sab: \"if I start hitting w/e/$, on soon as I am on text and selecting it is no longer line mode\". Any sideways move onto text turns a line selection into a character selection. Its fixed end becomes the start of the line it began on, or the end of that line when selecting upward. During a character selection `h` stops at the first character instead of entering the margin.",
      "- Keys in the chat: `h`/`l` one character, `j`/`k` one displayed row including wrapped rows, arrows the same. `w`, `b`, `e`, `0`, `^` and `$` as in vi, and `w`, `b` and `e` continue into the next row or message. On text, `v` selects characters and `V` whole lines. `o` switches ends, `y` copies the selection, `Y` copies whole lines, `Enter` replies to the selection, `Esc` clears it. Without a selection, `y`, `Enter` and `Esc` do what they do today.",
      `- Sab: "when I select and hit enter, it does not reply to it like it would if I opened up the message viewer first and hit enter on it". Today \`handle_line_mode_key\` in line_mode.rs copies the selection and jumps to the bottom. Make it quote exactly the selected text with \`format_blockquote\` and \`insert_quoted_reply\`, as the viewer does in ${PAGER}/app/agent_view/viewer.rs, then clear the selection and keep the cursor's place, so \`Tab\` returns to it. The footer says "reply" for \`Enter\`, not "copy, go to latest".`,
      "- Moving up or down keeps the column, also past a shorter row. Wide characters and emoji count as one step. The cursor is visible on every theme, and the view follows it by one row at the edge.",
      "- Sab: \"upper case J/K ought to preserve the block/message-spanning navigation, and same with {}\". `J`/`K` keep jumping a turn. `{`/`}` are free today: they jump to the previous and next message or tool call. With a selection open, all four extend it.",
      "- No snapping: `J`/`K` go through `snap_to_response` today, which pulls the turn to the top of the view every time. If the target is on screen, only the cursor moves. If it is off screen, the view glides until the target sits near the top. Keys pressed during a glide are not lost.",
      "- `h`, `l`, Left, Right and `e` fold today. In `lines` navigation they move the cursor, `z` (free today) folds the message under it, and `E` keeps folding all. The shortcuts list and the footer name the new keys.",
      `- Start in ${PAGER}/app/agent_view/line_mode.rs, ${PAGER}/scrollback/state/line_nav.rs, ${PAGER}/app/agent_view/selection.rs and ${PAGER}/scrollback/text_selection.rs. The keys are in ${PAGER}/actions/defaults.rs.`,
      `- Codex's Select Transcript mode is the reference: ${REF}/codex/codex-rs/tui/src/transcript_view/select_mode.rs and select_mode/. Read it for behaviour, and write ours on the fork's own types.`,
    ],
  },
  {
    id: "sidebar",
    title: "Session sidebar: switch chats beside the one you are reading, and its two bugs",
    graph: "session sidebar groups rows projects, session roster refresh, preview load timestamps, ctrl bracket as esc, dashboard overlay prev next session",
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
    graph: "acpx modal run view workflow_agent open agent transcript, traces timeline view, step.message client, footer hints",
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
    graph: "turn completion worked for marker, woken subagent turn, model command set_model pi, prompt queue busy agent queue panel",
    done: [
      "In `gb fork`, waking a finished subagent with a message shows \"Worked for…\" once.",
      "`/model` in `gb pi` lets a person choose a model and see it change.",
      "In `gb fork`, a message sent while the main agent is busy is always on screen as waiting, sent or refused.",
    ],
    brief: [
      '- "Worked for…" appears twice after a finished subagent is woken. One turn gets one line.',
      '- `/model` in `gb pi` fails with "Method not found". Find what Pi\'s adapter does support, use that, and let the person choose a model and see it change.',
      "- A message sent to a busy main agent in `gb fork` was seen nowhere. Trace a message from Enter to the agent: at every point it is on screen as waiting, sent or refused.",
      `- Start in ${PAGER}/app/turn_completion.rs and ${PAGER}/app/dispatch/prompt.rs.`,
    ],
  },
];
const gateChoices = defineHumanChoices({
  land: choice({ label: "Land this build on main and install it on both Macs" }),
  round: choice({ label: "One more round: the integrator fixes, checks on screen and lands it", input: textInput({ name: "instructions", prompt: "What to fix? Say \"as recommended\" for the reviewer's list.", minLength: 1, maxLength: 8_000 }) }),
  stop: choice({ label: "Stop. Keep the work in the checkout" }),
});

/** One fixed path, so an agent's permission can name it. */
const SHOT_PATH = path.join(DATA, "shot.sh");
/** Saves one Rex block as <name>.png and <name>.txt. Cells the program does not paint take the page colour, so glass shows as pink. */
const SHOT = `#!/bin/bash
# shot.sh <run id> <rex block> <picture name> [page colour] [saved picture to put below it]
set -e
unset REX_BLOCK # with it set, -b only finds blocks in the session this runs from
dir="$(cd "$(dirname "$0")" && pwd)/runs/$(basename "$1")/pictures"; mkdir -p "$dir"; shift
name="$(basename "$2")"; tmp="$(mktemp -d)"
rex capture -b "$1" --trim > "$dir/$name.txt"
rex capture -b "$1" --format=html > "$dir/$name.html"
cat "$dir/$name.html" > "$tmp/body"
if [ -n "$4" ]; then cat "$dir/$(basename "$4").html" >> "$tmp/body"; basename "$4" > "$dir/$name.beside"; fi
# Quick Look draws a page about 1024 by 1024 and cuts off the rest, so shrink the screens to fit.
zoom="$(perl -CSD -ne 's/<[^>]*>//g; s/&#?[A-Za-z0-9]+;/x/g; chomp; $c = length if length > $c; $r++; END { $z = 1; for ([$c * 7.85, 1000], [$r * 17 + 30, 1000]) { $f = $_->[1] / ($_->[0] || 1); $z = $f if $f < $z } printf "%.3f", $z }' "$tmp/body")"
{ echo '<meta charset=utf-8><style>body{margin:0;zoom:'"$zoom"';background:'"\${3:-#777}"'}body>div{font:13px/17px Menlo!important;width:max-content;margin-bottom:12px}body>div div{display:inline-block!important;height:17px;vertical-align:top}</style>'; cat "$tmp/body"; } > "$tmp/$name.html"
qlmanage -t -s 2000 -o "$tmp" "$tmp/$name.html" >/dev/null 2>&1
mv "$tmp/$name.html.png" "$dir/$name.png"; rm -r "$tmp"
echo "$dir/$name.png"
`;

const isRecord = (v: unknown): v is Dict => typeof v === "object" && v !== null && !Array.isArray(v);
const nonEmpty = (v: unknown): v is string => typeof v === "string" && v.trim() !== "";
const strings = (v: unknown) => (Array.isArray(v) ? v.map(String).filter((s) => s.trim() !== "") : []);
const at = (rel: string) => path.join(process.cwd(), rel);
/** Input `{ "continueRun": "<run id>" }` carries on after a run that stopped: its findings and finished slices are reused. */
const continued = (ctx: Ctx) => (isRecord(ctx.input) && nonEmpty(ctx.input.continueRun) ? path.basename(ctx.input.continueRun) : undefined);
const sliceDir = (ctx: Ctx) => path.join(DATA, "runs", continued(ctx) ?? ctx.state.runId);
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

async function waitCargoFree(signal: AbortSignal) {
  while (spawnSync("pgrep", ["-x", "cargo"]).status === 0) {
    signal.throwIfAborted();
    await new Promise((resolve) => setTimeout(resolve, 4000));
  }
}

const visited = (ctx: Ctx) => (ctx.state.steps as { nodeId: string }[]).map((s) => s.nodeId);
const lastOf = (ctx: Ctx, ...ids: string[]) => visited(ctx).filter((id) => ids.includes(id)).at(-1);

const compileTrouble = (out: string) => {
  const i = out.search(/^error(\[E\d+\])?:/m);
  return (i >= 0 ? out.slice(i) : out.slice(-10_000)).slice(0, 24_000);
};

const pictureDir = (ctx: Ctx) => path.join(sliceDir(ctx), "pictures");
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
type Look = { recommend: "land" | "round"; done: string[]; standing: string; liveEvidence: string; fixes: string[]; notChecked: string[]; notes: string[] };
type Candidate = { tree: string; binaries: Record<string, string> };
const builtFiles = (): Record<string, string> => Object.fromEntries(BINARIES.map((b) => [b, sha(at(`target/release/${b}`))]));
const candidateOf = (ctx: Ctx) => (ctx.outputs.build_and_fuzz as { candidate?: Candidate }).candidate;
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

/** Gortex's leads for a part. If it has none, the repo is tracked again; if it still has none, the writer gets its own first. */
function briefing(slice: Slice) {
  const ask = () => runSync("gortex", ["--no-progress", "--loading-wait", "120s", "context", "-t", slice.graph, "--index", process.cwd(), "-n", "14", "--token-budget", "5000"]);
  let r = ask();
  if (!r.ok || !r.stdout.trim()) {
    runSync("gortex", ["track", process.cwd()]);
    r = ask();
  }
  return r.ok && r.stdout.trim() ? r.stdout.slice(0, 28_000) : `Gortex was not ready. Get this first, and again until it answers: gortex context -t "${slice.graph}" --index .`;
}

const BUILD_ENV = () => `env GB_PAGER=${at("target/release/xai-grok-pager")} GB_GROK_ACPX_ACP=${at("target/release/grok-acpx-acp")}`;
const useBuild = (ctx: Ctx, session: string) => [
  "# The build",
  `\`${BUILD_ENV()} ${GB} claude\`, and the same with \`pi\`, \`fork\` or \`acpx\` at the end. Start it with \`--interactive\` in \`rex window new\`.`,
  `- Workflow screen: open this run, ${ctx.state.runId}, in \`acpx\`. Do not start or stop workflow runs.`,
  "- Glass: `#f0f` as the picture's page colour shows every unpainted cell in pink.",
  "- Agents on this Mac: the list also shows Sab's own running agents. Message, open or stop only the ones you started.",
  "- Copying: save the clipboard with `pbpaste` before you start and put it back at the end.",
  "",
  ...rexRules(ctx, session),
  "",
  ...MODELS,
];

/** The integrator is one agent in one session: it joins the parts, tries the build, and does the extra round. */
const INTEGRATOR_TOOLS = [
  "Read", "Edit", "Write", "Grep", "Glob", "Bash(rg:*)", "Bash(ls:*)", "Bash(sleep:*)", "Bash(gortex:*)", "Bash(git diff:*)", "Bash(git status:*)",
  "Bash(cargo check:*)", "Bash(cargo build:*)", "Bash(bombadil:*)", `Bash(bash ${CHAT_START}:*)`, "Bash(pbpaste)", "Bash(rex:*)", `Bash(${SHOT_PATH}:*)`,
];
const RELEASE = "cargo build --release --locked -p xai-grok-pager-bin -p xai-grok-traces";
const bombadilNotes = (ctx: Ctx) => ["# What Bombadil found", String((ctx.outputs.build_and_fuzz as Dict | undefined)?.bombadilNotes ?? "It has not run.")];

const rexRules = (ctx: Ctx, session: string) => [
  "# Windows",
  `- Make one Rex session, \`rex session new ${session} -c /tmp\`, and open every window there with \`-s ${session} --focus=false --keep-open\`. Open nothing in any other session: that is where Sab works.`,
  "- At most 4 windows at once, and close each when you are done with it. Reuse a window instead of opening another. At the end, `rex session kill " + session + "`, also when something failed.",
  `- Drive them with \`rex send-key\`, \`rex send\` and \`rex capture\`, always with \`-s ${session} -b <block>\`: without \`-s\`, Rex only looks in the session you run in. Never use Ghostty or tmux.`,
  "- The mouse works through `rex send`, with columns and rows counted from 1: press `$'\\x1b[<0;COL;ROWM'`, then one `$'\\x1b[<32;COL;ROWM'` for each step of the drag, then release with `$'\\x1b[<0;COL;ROWm'` (small m).",
  "",
  "# Pictures, for looks: glass, colours, layout",
  `- \`${SHOT_PATH} ${path.basename(sliceDir(ctx))} <block> <name>\` saves a picture of a block as ${pictureDir(ctx)}/<name>.png. Open it with Read. For anything else, \`rex capture\` is enough.`,
  "- Bars behind table borders, and thin lines between rows, come from the picture script, not from Grok.",
];

type Publish = (update: Parameters<WorkflowActionContext["publishUpdate"]>[0]) => void;
/** Sends updates one at a time. The step must await `drain` before it returns: an update still in flight when a step ends fails the whole run. */
function updateQueue(ctx: WorkflowActionContext) {
  let last: Promise<unknown> = Promise.resolve();
  const publish: Publish = (update) => {
    last = last.then(() => ctx.publishUpdate(update)).catch(() => undefined);
  };
  return { publish, drain: () => last };
}

/** Tells the hub about an agent this step started, so its transcript can be opened from there. */
function agentPublisher(publish: Publish, slice: Slice, sessionId: string) {
  const cwd = fs.realpathSync(process.cwd());
  const transcript = path.join(homedir(), ".claude/projects", cwd.replace(/[^A-Za-z0-9]/g, "-"), `${sessionId}.jsonl`);
  let line = "starting";
  let sentAt = 0;
  const send = (status: "running" | "completed" | "failed") => {
    sentAt = Date.now();
    const data = { schema: "pi-workflows.agent-session.v1", label: slice.title, source: "claude", sessionId, cwd, transcript, status, line };
    publish({ type: "agent-session", key: slice.id, data });
  };
  return {
    start: () => send("running"),
    say: (text: string) => {
      line = text.trim().split("\n")[0]?.slice(0, 200) || line;
      if (Date.now() - sentAt > 5000) send("running");
    },
    end: (ok: boolean) => send(ok ? "completed" : "failed"),
  };
}

/** One Opus agent writing one slice in this checkout. Its full log is <id>.jsonl and its report is <id>.md. */
async function writeSlice(slice: Slice, briefing: string, ctx: WorkflowActionContext, publish: Publish) {
  const dir = sliceDir(ctx);
  const signal = ctx.signal;
  const report = path.join(dir, `${slice.id}.md`);
  const sessionFile = path.join(dir, `${slice.id}.session`);
  // A report only counts while the files it changed are still changed: the checkout may have been cleaned since.
  const touchedFile = path.join(dir, `${slice.id}.files.json`);
  const before = fs.existsSync(touchedFile) ? (JSON.parse(fs.readFileSync(touchedFile, "utf8")) as string[]) : [];
  const still = changedFiles(ctx);
  if (fs.existsSync(report) && before.length && before.every((f) => still.has(f))) {
    const text = fs.readFileSync(report, "utf8");
    if (fs.existsSync(sessionFile)) {
      const done = agentPublisher(publish, slice, fs.readFileSync(sessionFile, "utf8").trim());
      done.say(text);
      done.end(true);
    }
    return { id: slice.id, ok: true, report: text };
  }
  const prompt = [
    `Write one part of an upgrade to the Grok fork, a Rust ratatui program, in this checkout: ${slice.title}.`,
    "",
    ...briefOf(slice),
    "",
    `Rounds 1 and 2 already built much of this. ${ROUND2} has what round 2's agents built (feel.md, parity.md, hub.md) and how native Grok and Codex behave (compare.json). Keep what is there and write only what is missing.`,
    "",
    "# Other agents are writing in this same checkout right now",
    ...SLICES.filter((s) => s.id !== slice.id).map((s) => `- ${s.title}`),
    "Leave their work alone, and never undo a change you did not make. In a file you share with them, read the lines again just before you edit, and keep each edit small. Put your own code in new files where that fits.",
    "",
    "# How to work",
    "- Edit the files directly. Finish the whole part, wired in, with nothing left as a stub.",
    "- Do not compile, and do not write or repair tests: another agent compiles all the parts together after you. So check each name, type and import against the source as you write.",
    "- Do not run git commands that change anything.",
    '- `gortex` is running for this repo: `gortex context -t "..." --index .` finds code by task. `rg` finds text.',
    "- Never put a person's name in code or comments.",
    "",
    "# Where to start, from Gortex",
    briefing,
    "",
    "End with a report: what works now, which keys and settings you added, which files you changed that others share, and what you left out and why. Say plainly what is not finished: the integrator finishes it from your report.",
  ].join("\n");
  fs.writeFileSync(path.join(dir, `${slice.id}.prompt.md`), prompt);
  const env = { ...process.env };
  delete env.CLAUDECODE;
  const allowed = [
    "Read", "Edit", "Write", "Grep", "Glob",
    "Bash(rg:*)", "Bash(ls:*)", "Bash(which:*)", "Bash(gortex:*)",
    "Bash(git diff:*)", "Bash(git status:*)", "Bash(git log:*)",
  ];
  const denied = [
    "Agent", "Bash(cargo:*)", "Bash(rm:*)",
    "Bash(git commit:*)", "Bash(git push:*)", "Bash(git stash:*)", "Bash(git checkout:*)",
    "Bash(git restore:*)", "Bash(git reset:*)", "Bash(git clean:*)",
  ];
  const sessionId = randomUUID();
  fs.writeFileSync(sessionFile, sessionId);
  const hub = agentPublisher(publish, slice, sessionId);
  const args = [
    "-p", "--model", "opus", "--session-id", sessionId, "--output-format", "stream-json", "--verbose", "--strict-mcp-config",
    "--add-dir", DATA, REF,
    "--allowedTools", allowed.join(","),
    "--disallowedTools", denied.join(","),
  ];
  const log = fs.createWriteStream(path.join(dir, `${slice.id}.jsonl`), { flags: "a" });
  return new Promise<{ id: string; ok: boolean; report: string }>((resolve) => {
    const child = spawn("claude", args, { cwd: process.cwd(), env, signal, stdio: ["pipe", "pipe", "pipe"] });
    hub.start();
    let tail = "";
    let errors = "";
    let result: Dict | undefined;
    const touched = new Set<string>();
    const take = (line: string) => {
      if (!line.includes('"type":"result"') && !line.includes('"type":"assistant"')) return;
      try {
        const event = JSON.parse(line) as Dict;
        if (event.type === "result") result = event;
        const content = isRecord(event.message) ? event.message.content : undefined;
        if (event.type !== "assistant" || !Array.isArray(content)) return;
        for (const part of content) {
          if (!isRecord(part)) continue;
          if (part.type === "text" && nonEmpty(part.text)) hub.say(part.text);
          if (part.type === "tool_use" && (part.name === "Edit" || part.name === "Write") && isRecord(part.input)) {
            touched.add(path.relative(process.cwd(), path.resolve(String(part.input.file_path ?? ""))));
          }
        }
      } catch {
        // Not a whole event.
      }
    };
    child.stdout.setEncoding("utf8");
    child.stdout.on("data", (chunk: string) => {
      log.write(chunk);
      const lines = (tail + chunk).split("\n");
      tail = lines.pop() ?? "";
      lines.forEach(take);
    });
    child.stderr.on("data", (chunk: Buffer) => {
      errors = (errors + chunk.toString()).slice(-4000);
    });
    child.on("error", (err) => {
      hub.end(false);
      resolve({ id: slice.id, ok: false, report: String(err) });
    });
    child.on("close", (code) => {
      take(tail);
      log.end();
      const text = String(result?.result ?? "");
      const changed = changedFiles(ctx);
      const files = [...touched].filter((f) => changed.has(f));
      const ok = code === 0 && result?.is_error !== true && text.trim() !== "" && files.length > 0;
      if (ok) {
        fs.writeFileSync(touchedFile, JSON.stringify(files, null, 1));
        fs.writeFileSync(report, text);
      }
      hub.end(ok);
      resolve({ id: slice.id, ok, report: ok ? text : `stopped early (exit ${code}, ${files.length} files changed). ${text || errors}` });
    });
    child.stdin.on("error", () => {});
    child.stdin.end(prompt);
  });
}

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
  startAt: "prefetch",
  maxSteps: 60,
  nodes: {
    prefetch: action({
      effect: idempotentEffect("fork-round-3.prefetch"),
      statusDetail: "Clean tree, latest main, Gortex briefings",
      timeoutMs: 45 * 60_000,
      run: (ctx) => {
        const head = () => gitOk(["rev-parse", "HEAD"]);
        if (continued(ctx)) {
          const { baseHead } = load(ctx, "base", { baseHead: "" });
          if (baseHead !== head()) fail(`cannot continue: that run started on ${baseHead || "an unknown commit"}, and the checkout is on ${head()}`);
        } else {
          // Files outside the code, such as notes beside the workflows, neither block the run nor land with it.
          const dirty = [gitOk(["status", "--porcelain", "--untracked-files=no"]), gitOk(["ls-files", "--others", "--exclude-standard", "--", ...PATHS])].filter(Boolean).join("\n");
          if (dirty) fail(`the code must be unchanged before several agents write in it:\n${dirty}`);
          gitOk(["pull", "--ff-only", "origin", "main"]);
        }
        fs.mkdirSync(pictureDir(ctx), { recursive: true });
        fs.writeFileSync(SHOT_PATH, SHOT, { mode: 0o755 });
        if (!continued(ctx)) save(ctx, "base", { baseHead: head() });
        return { briefings: Object.fromEntries(SLICES.map((s) => [s.id, briefing(s)])), baseHead: head() };
      },
    }),

    write: action({
      effect: idempotentEffect("fork-round-3.write"),
      statusDetail: "One Opus agent per part, all at once",
      timeoutMs: 3 * 60 * 60_000,
      run: async (ctx) => {
        const { briefings } = ctx.outputs.prefetch as { briefings: Record<string, string> };
        const updates = updateQueue(ctx);
        const parts = await Promise.all(SLICES.map((s) => writeSlice(s, briefings[s.id] ?? "", ctx, updates.publish)));
        await updates.drain();
        ctx.signal.throwIfAborted();
        return { parts };
      },
    }),

    join: agent({
      agent: "claude",
      model: "opus",
      session: "work",
      allowedTools: INTEGRATOR_TOOLS,
      timeoutMs: 3 * 60 * 60_000,
      prompt: (ctx) => {
        const check = "Verify with `cargo check -p xai-grok-pager -p xai-grok-pager-bin`. Fix everything you can see before each compile, so there are few. The release build comes after you. Do not compile, run or write the pager's own tests, and do not commit.";
        if (visited(ctx).includes("build_and_fuzz")) {
          return ["The release build failed. Fix every compiler error.", check, "", "# Compiler errors", String((ctx.outputs.build_and_fuzz as Dict).buildError ?? "")].join("\n");
        }
        const { parts } = ctx.outputs.write as { parts: { id: string; ok: boolean; report: string }[] };
        return [
          "You are the integrator. Several agents each wrote a part of an upgrade to the Grok fork in this checkout at the same time, and nothing has been compiled. Make it one working program.",
          "- `git status` and `git diff` show everything they changed.",
          "- Finish every part that is marked unfinished or whose report says something is missing. Leave no part out, and do not cut one down to make it compile.",
          "- Look for keys used twice, two parts changing the same function, settings missing from the settings window, and footers that show the wrong keys.",
          "- Add nothing that was not asked for.",
          check,
          "",
          "# Bombadil: let it press the keys, so nobody has to",
          `- Write ${CHAT_SPEC}, in the style of ${SPEC}, and ${CHAT_START}. The script gets the folder with the built programs as its first argument and an empty throwaway HOME. It puts saved chats there, two in one project and one in another, and starts the Grok fork on them with no model and no network.`,
          "- The spec presses the keys of these flows and checks the screen after each: `Tab` into the chat, select, `Enter`, `Tab` back to the same place; the jump keys, `gg` and `G`; choosing chats in the sidebar with the list and with the switch keys, the marker following; collapsing the sidebar and bringing it back; a second Grok started in another folder appearing in the list, and leaving it when it quits.",
          "- `bombadil skill show` and `bombadil terminal fuzz --help` explain it. It runs after the release build, and you get what it finds.",
          "",
          ...parts.flatMap((p) => {
            const s = SLICES.find((x) => x.id === p.id);
            return [`# ${s?.title}${p.ok ? "" : " (UNFINISHED: finish it)"}`, ...(s ? briefOf(s) : []), "", "What its agent reported:", p.report, ""];
          }),
        ].join("\n");
      },
      expectedOutput: '{ "summary": "what works now", "keys": ["new key: what it does"], "gaps": ["what is missing and why"] }',
      validate: (o) => {
        if (!isRecord(o) || !nonEmpty(o.summary)) fail("submit { summary, keys, gaps }");
        if (!gitOk(["status", "--porcelain", "--", "crates"])) fail("there are no changes under crates/");
        return { summary: o.summary, keys: strings(o.keys), gaps: strings(o.gaps) };
      },
    }),

    build_and_fuzz: action({
      effect: idempotentEffect("fork-round-3.build-and-fuzz"),
      statusDetail: "Release build, then Bombadil on the chat and workflow screens",
      timeoutMs: 90 * 60_000,
      run: async (ctx) => {
        await waitCargoFree(ctx.signal);
        const steps = visited(ctx);
        const from = lastOf(ctx, "try", "look", "round", "land");
        const tree = codeTree();
        const build = await runAsync("cargo", RELEASE.split(" ").slice(1), ctx.signal);
        if (!build.ok) {
          const failedBefore = steps.slice(from ? steps.lastIndexOf(from) + 1 : 0).filter((id) => id === "build_and_fuzz").length;
          return { route: failedBefore >= COMPILE_REPAIRS ? "gate" : "join", buildError: compileTrouble(build.out), bombadilNotes: "" };
        }
        if (codeTree() !== tree) fail("the code changed while it was being built, so nobody could say what the build contains");
        const candidate: Candidate = { tree, binaries: builtFiles() };
        const next = () => {
          if (from === "land") return String((ctx.outputs.land as Dict).next);
          if (from === "round" && steps.includes("look")) return "land";
          return steps.includes("try") || from === "round" ? "look" : "try";
        };
        return { route: next(), buildError: "", bombadilNotes: await fuzz(ctx.signal), candidate };
      },
    }),

    try: agent({
      agent: "claude",
      model: "opus",
      session: "work",
      allowedTools: INTEGRATOR_TOOLS,
      timeoutMs: 3 * 60 * 60_000,
      prompt: (ctx) =>
        [
          "It compiles. Now use the built program yourself, every part of it, and fix what is wrong as you find it. This is your one pass before a fresh reviewer uses it.",
          "- Bombadil already pressed the keys of the flows below. Fix what it found, and spend your own time on what it cannot do: messaging running agents, looks, and how it feels to use.",
          "- Send real messages while they work: between Groks open in different folders, to a plain `claude` in a terminal, and to a subagent, in `claude`, `pi` and `fork`.",
          `- After fixing, rebuild with \`${RELEASE}\` and look again. Do not commit. Close your windows before you submit: the program is built once more after you.`,
          "",
          ...SLICES.flatMap((s) => [`# ${s.title}`, ...s.done.map((d) => `- ${d}`), ""]),
          ...bombadilNotes(ctx),
          "",
          ...useBuild(ctx, "round3-try"),
        ].join("\n"),
      expectedOutput: '{ "summary": "what you saw working in the running program", "fixed": ["what was wrong and is fixed"], "gaps": ["what is still wrong or was not tried"] }',
      validate: (o) => {
        if (!isRecord(o) || !nonEmpty(o.summary)) fail("submit { summary, fixed, gaps }");
        return { summary: o.summary, fixed: strings(o.fixed), gaps: strings(o.gaps) };
      },
    }),

    look: agent({
      agent: "claude",
      model: "opus",
      allowedTools: ["Read", "Grep", "Glob", "Bash(rg:*)", "Bash(ls:*)", "Bash(gortex:*)", "Bash(git diff:*)", "Bash(git status:*)", "Bash(sleep:*)", "Bash(pbpaste)", "Bash(rex:*)", `Bash(${SHOT_PATH}:*)`],
      timeoutMs: 2 * 60 * 60_000,
      prompt: (ctx) =>
        [
          "Use the built Grok fork the way its owner would, with fresh eyes, and say where it stands. You get one pass, then a person decides whether to land it. Do not edit files.",
          "",
          "# What was asked for",
          ...SLICES.flatMap((s) => [`## ${s.title}`, ...s.done.map((d) => `- ${d}`), ""]),
          "# What the integrator says, which is not evidence",
          JSON.stringify(ctx.outputs.try ?? ctx.outputs.join ?? "It left no report.", null, 1),
          "",
          ...bombadilNotes(ctx),
          "",
          ...useBuild(ctx, "round3-look"),
          "",
          "# Your answer",
          "- `recommend`: `land` if the main things work, small flaws and all. `round` if something core is broken, with each thing in `fixes`. Do not chase zero bugs.",
          "- `liveEvidence`: what you did and saw in the running program. `notChecked`: what you did not get to. That is fine, and it stops nothing.",
        ].join("\n"),
      expectedOutput: '{ "recommend": "land | round", "done": ["what works now"], "standing": "where things stand, in a few plain sentences", "liveEvidence": "what you did and saw", "fixes": [], "notChecked": [], "notes": [] }',
      validate: (o) => {
        if (!isRecord(o) || (o.recommend !== "land" && o.recommend !== "round") || !nonEmpty(o.standing) || !nonEmpty(o.liveEvidence)) fail("submit { recommend, done, standing, liveEvidence, fixes, notChecked, notes }");
        const fixes = strings(o.fixes);
        if (o.recommend === "round" && !fixes.length) fail("say in fixes what the extra round should fix");
        return { recommend: o.recommend, done: strings(o.done), standing: o.standing, liveEvidence: o.liveEvidence, fixes, notChecked: strings(o.notChecked), notes: strings(o.notes) };
      },
    }),

    gate: humanDecision({
      audience: "operator",
      choices: gateChoices,
      request: (ctx) => {
        const seen = ctx.outputs.look as Look | undefined;
        const buildError = String((ctx.outputs.build_and_fuzz as Dict | undefined)?.buildError ?? "");
        const why = String((ctx.outputs.land as Dict | undefined)?.why ?? "");
        const list = (title: string, items: string[]) =>
          items.length ? [{ kind: "section" as const, title }, { kind: "bullets" as const, items: items.map((i) => i.slice(0, 400)) }] : [];
        const advice = buildError
          ? "It does not compile yet. Recommended: one more round."
          : seen
            ? `Recommended: ${seen.recommend === "land" ? "land it" : "one more round"}. ${seen.standing}`
            : "The reviewer did not finish, so nobody fresh has used this build. Recommended: try it yourself, or one more round.";
        return {
          title: "Round 3: land it, or one more round?",
          subject: { look: seen ?? null, buildError },
          presentation: {
            schema: "pi-workflows.decision-presentation.v1",
            summary: advice.slice(0, 1500),
            blocks: [
              ...list("Changed since the review", why ? [why] : []),
              ...list("Works now", seen?.done ?? []),
              ...list("To fix", buildError ? [buildError] : (seen?.fixes ?? [])),
              ...list("Not checked", seen?.notChecked ?? []),
              ...list("Small notes", (seen?.notes ?? []).slice(0, 12)),
              { kind: "section", title: "Try it" },
              { kind: "paragraph", text: `${BUILD_ENV()} ${GB} claude` },
            ],
          },
        };
      },
    }),

    round: agent({
      agent: "claude",
      model: "opus",
      session: "work",
      allowedTools: INTEGRATOR_TOOLS,
      timeoutMs: 3 * 60 * 60_000,
      prompt: (ctx) => {
        const seen = ctx.outputs.look as Look | undefined;
        const { input } = ctx.outputs.gate as { input?: { instructions?: string } };
        return [
          "One more round, and then it lands. Fix these, and check each one yourself in the running program:",
          String(input?.instructions ?? "as recommended"),
          "",
          "# What the reviewer listed",
          ...(seen?.fixes ?? ["The reviewer did not finish."]).map((f) => `- ${f}`),
          ...((ctx.outputs.build_and_fuzz as Dict | undefined)?.buildError ? ["", "# It does not compile", String((ctx.outputs.build_and_fuzz as Dict).buildError)] : []),
          "",
          ...bombadilNotes(ctx),
          "",
          `Rebuild with \`${RELEASE}\`, and submit when you have seen the fixes work on screen. Do not commit. Close your windows first.`,
          "",
          ...useBuild(ctx, "round3-round"),
        ].join("\n");
      },
      expectedOutput: '{ "summary": "what you fixed and saw working", "gaps": [] }',
      validate: (o) => {
        if (!isRecord(o) || !nonEmpty(o.summary)) fail("submit { summary, gaps }");
        return { summary: o.summary, gaps: strings(o.gaps) };
      },
    }),

    stopped: action({
      effect: idempotentEffect("fork-round-3.stopped"),
      statusDetail: "Stopped by a person. Nothing was pushed or installed",
      run: (ctx) => ({ installed: false, look: ctx.outputs.look ?? null }),
    }),

    land: action({
      effect: manualEffect("git.commit-push"),
      statusDetail: "Commit and push main",
      timeoutMs: 30 * 60_000,
      run: async (ctx) => {
        const approved = candidateOf(ctx);
        const changed = approved ? changedSince(approved) : "it does not compile yet";
        if (!approved || changed) return { route: "build_and_fuzz", next: "gate", why: changed };
        gitOk(["add", "-A", "--", ...STAGE]);
        // After a rebuild the commit already exists, and only repairs, if any, are new.
        if (gitOk(["diff", "--cached", "--name-only", "--", ...PATHS])) gitOk([
          "commit",
          "-m",
          "feat(pager): dashboard as a hub for many agents, subagent chat box, character cursor, full glass, smooth scrolling, left session sidebar and chat fixes",
          "-m",
          "Written by the fork-round-3 workflow: one Opus agent per part at once, one integrator, Bombadil, a live review and a person's decision.",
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
          // Build again with the other code in it, then push.
          if (code) return { route: "build_and_fuzz", next: "land", why: `main brought other code: ${code.split("\n").slice(0, 20).join(", ")}` };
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
        return { installed: true, land: ctx.outputs.land, look: ctx.outputs.look ?? null, round: ctx.outputs.round ?? null };
      },
    }),
  },
  edges: [
    { from: "prefetch", to: "write" },
    { from: "write", to: "join" },
    { from: "build_and_fuzz", switch: { on: "$.route", cases: { join: "join", try: "try", look: "look", land: "land", gate: "gate" } } },
    // An agent that fails or runs out of time does not end the run: what is there still gets built, looked at and decided on.
    { from: "join", switch: { on: "$result.outcome", cases: { ok: "build_and_fuzz", failed: "build_and_fuzz", timed_out: "build_and_fuzz" } } },
    { from: "try", switch: { on: "$result.outcome", cases: { ok: "build_and_fuzz", failed: "build_and_fuzz", timed_out: "build_and_fuzz" } } },
    { from: "look", switch: { on: "$result.outcome", cases: { ok: "gate", failed: "gate", timed_out: "gate" } } },
    humanDecisionEdge({ from: "gate", choices: gateChoices, cases: { land: "land", round: "round", stop: "stopped" } }),
    { from: "round", switch: { on: "$result.outcome", cases: { ok: "build_and_fuzz", failed: "gate", timed_out: "gate" } } },
    { from: "land", switch: { on: "$.route", cases: { install: "install", build_and_fuzz: "build_and_fuzz" } } },
  ],
});
