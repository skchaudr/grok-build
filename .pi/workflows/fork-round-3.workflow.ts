// Round 3: finish the Grok Fork upgrade. Shape copied from acpx-polish; every part is proven with pictures, and nothing reaches main until a person says so.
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
 *   prefetch        no local code changes, latest main, one Gortex briefing per slice, the picture script
 *   prove           sends real messages to running Claude agents by each route. It only informs `steer`; it cannot stop the run
 *   baseline        uses the installed build: what already works is kept, what is broken gets written
 *   compare         pictures of native Grok, Codex and the fork on the same screens
 *   write           one Opus agent per slice that needs work, all editing this checkout at once; none of them compiles
 *   join            the one owner of the result: makes the slices compile and work together
 *   build_and_fuzz  one release build, then 25s of Bombadil as notes. Two compile repairs in a row, then it stops
 *   look            fresh Opus uses the build: works, broken or unverified for every behaviour. One automatic repair, of broken ones only
 *   gate            a person opens the pictures and approves this exact build, or says fix or stop. No time limit
 *   land            pushes only the approved code; if main brought other code, it builds and comes back to the gate
 *   install         the approved binaries, not a new build, on both Macs
 *
 * The pager's test suite is never compiled or run here.
 */

type Dict = Record<string, unknown>;
type Ctx = WorkflowNodeContext;

const DATA = path.join(homedir(), ".pi/agent/workflows/fork-round-3");
/** Native Grok's guide (native/), Codex's source (codex/) and Zed's theme files (zed/), gathered in round 1. */
const REF = path.join(homedir(), ".pi/agent/workflows/fork-upgrade");
const SPEC = "tests/bombadil/grok-acpx.spec.ts";
const PAGER = "crates/codegen/xai-grok-pager/src";
const RENDER = "crates/codegen/xai-grok-pager-render/src";
const GB = path.join(homedir(), ".grok-hub/scripts/hub/gb");
/** Everything a slice may change, and all that lands. */
const PATHS = ["crates", "scripts/themes", "docs/custom/THEMES.md"];
const STAGE = [...PATHS, ":(exclude,glob)**/*.snap.new"];
const BINARIES = ["xai-grok-pager", "grok-pi-acp", "grok-acpx-acp", "grok-traces"];
const COMPILE_REPAIRS = 2;

const MODELS = [
  "# Models for test messages",
  "- Claude: Haiku only. Pi: `openai-codex` first, then xAI Grok, then a free OpenRouter model. `gb fork`: its own default.",
  "- If a model is refused, use the next one. A refused model is never a reason to report something as untested.",
  "- Keep messages short. Anything that needs no model, such as themes, times, scrolling and the sidebar, is checked with saved chats.",
];

/**
 * `checks` are the behaviours a person can see, by picture name. `baseline` tries them on the installed build first, and
 * a slice whose checks all work is not written. `fresh` slices are known to be missing, so they skip the baseline.
 */
type Slice = { id: string; title: string; graph: string; needs?: ("prove" | "compare")[]; fresh?: boolean; checks: Record<string, string>; brief: string[] };
const SLICES: Slice[] = [
  {
    id: "steer",
    title: "Steer a main agent and the agent connected to it, in grok claude, gb pi and gb fork",
    graph: "fork session peer agent, claude subagents bridge, composer route child messaging, session sidebar rows, SendMessage tool, acpx named session",
    needs: ["prove"],
    fresh: true,
    checks: {
      "steer-watch": "In `gb claude`, `gb pi` and `gb fork`, a running subagent can be opened from the chat, its text and tool calls appear as they happen, and `Esc` returns to the same place. The screen names the key that opens it.",
      "steer-claude-peer": "In `gb claude`, a peer sits under its main agent in the sidebar, and a message typed there reaches it while it works.",
      "steer-claude-main-hears-back": "The main agent starts a peer, messages it and reads its answer.",
      "steer-claude-subagent": "In `gb claude`, a message typed to a built-in subagent reaches it through the main agent.",
      "steer-pi": "In `gb pi`, a message steers a running subagent.",
      "steer-fork": "In `gb fork`, a message steers a running subagent.",
    },
    brief: [
      'Sab: "Main agent --> some other agent connected to it --> interact/steer both". And: "why must it be subagents, why not get a little creative and have peer agents launched by a main agent, then they absolutely can be".',
      "- Peers come first. In `grok claude`, a chat you fork, and a Claude session the main agent starts, are full sessions. They sit under the main agent in the compact sidebar, not only in the full-screen dashboard. Moving to one loads its chat, and typing there goes straight to it, while it works or after.",
      "- The main agent can start a peer, message it, read its answer and stop it, so peers are not fire and forget. Use the routes that `prove` saw work, listed below. `arrived` says whether the message got in during the turn, which is what steering needs. Do not build on a route that failed. If none worked, leave Claude out, say so, and do Pi and the fork.",
      "- Claude's built-in subagents get a text box too. The message goes through the main agent's SendMessage tool, and the screen says so. `acp/claude_subagents.rs` says no message can reach a child: that is true only of a direct prompt, so correct it.",
      "- `gb pi`: messaging and steering a subagent is written and was never tried. Read it through end to end and finish what is missing. `gb fork` worked for a reviewer; do not break it.",
      "- Sab: \"right now I do not know if I can even watch subagents\". Down from an empty prompt already reaches a running subagent. While one runs, the chat names the key that opens it. The opened view updates live, in all three agents.",
      "- A sent message shows whether it is waiting, delivered or refused. It never just disappears.",
      `- Start in ${PAGER}/slash/commands/fork.rs, ${PAGER}/acp/claude_subagents.rs, ${PAGER}/app/agent_view/role.rs and ${PAGER}/app/session_sidebar.rs.`,
    ],
  },
  {
    id: "glass",
    title: "Glass background in a see-through Rex window",
    graph: "glass setting apply_glass theme backgrounds, composer background, code block background, selected row background",
    checks: {
      "glass-chat": "With `/glass` on, the chat background is unpainted.",
      "glass-prompt-and-code": "With `/glass` on, the prompt box, user messages, code blocks and current-line bar are unpainted and still readable.",
      "glass-light-theme": "The same holds in a light theme, and turning glass off restores the theme exactly.",
    },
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
    id: "themes",
    title: "Zed themes as rich as the best Pi themes",
    graph: "zed ports theme palette, pi theme map derived colours, curated pi list, diff colours, syntax comment colour",
    fresh: true,
    checks: {
      "pi-best-1": "The richest Pi theme, on the screen every theme is compared on.",
      "pi-best-2": "The second richest Pi theme, on the same screen.",
      "pi-best-3": "The third richest Pi theme, on the same screen.",
      "theme-diff-dark": "In a dark Zed theme, added, removed and changed words in a diff differ and are readable.",
      "theme-diff-light": "The same in a light Zed theme.",
      "theme-coverage": "Beside its Pi theme, every Zed theme shows as many distinct colours for the same things. Picture the weakest pair.",
    },
    brief: [
      'Sab: "bring in some more Zed themes and do a pass on zed themes to ensure they are getting similar coverage as the best pi themes are getting". And: "There are way too many pi themes".',
      `- Round 1 brought the Zed themes to 38. Nobody compared them with Pi's. Pick the three richest Pi themes, list every colour role they set to a distinct value, and give each Zed theme the same coverage from its own palette. No role may fall back to a neighbour's colour when the theme's Zed file has a better one.`,
      "- Fix the source, scripts/themes/zed_port.py, and regenerate. Do not hand-edit generated colours.",
      "- Known faint text: code comments in Ayu Glass Mirage and Kanso Mist against the code background, and grey text in Tokyo Night Dark's session list. Set a minimum contrast in the script for text on every background it is drawn on, so no theme can ship that way.",
      "- Diffs need added, removed and changed-word colours that differ from each other and stay readable.",
      `- The Pi picker was cut to 22 in ${RENDER}/theme/pi/curated.rs. Check each is worth keeping and none are near copies. No theme is deleted; a hidden one still loads by name.`,
      `- Zed's theme files are in ${REF}/zed. Update docs/custom/THEMES.md.`,
    ],
  },
  {
    id: "scroll",
    title: "Smooth line-by-line scrolling through a long chat, like Codex",
    graph: "line mode cursor scroll viewport, scrollback nav, gg and G keys, trace view keys, smooth scroll animation",
    needs: ["compare"],
    checks: {
      "scroll-line-cursor": "Up, Down, j and k move the cursor one row at a time, and with the cursor at the left edge `v` selects whole lines.",
      "scroll-edge": "Past the bottom or top edge of a long chat, one press moves the view one row, also through tables, code, folded tool groups and very long messages.",
      "scroll-glide": "Holding the key, half pages, pages and the mouse wheel glide, and the view never jumps to the start of a block.",
      "scroll-new-text": "Text arriving while scrolled up does not move the view.",
      "scroll-gg": "`gg` and `G` reach the top and bottom in chats, in transcripts opened from `/traces` and in `gb acpx`.",
    },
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
    fresh: true,
    checks: {
      "copy-return-place": "`Tab` from the prompt puts the cursor back where it last was in the chat, same row, same character, same view, also after a message was sent and new text arrived. With no earlier place it starts at the end. `Tab` goes back to the prompt.",
      "copy-char-cursor": "h, l, j, k and the arrows move by one character or one displayed row, wrapped rows included. w, b, e, 0, ^ and $ move by word and to the ends of the row, as in vi. `h` on the first character goes to the margin.",
      "copy-margin-lines": "With the cursor in the margin, `v` and `V` both select whole lines, and moving up or down adds lines.",
      "copy-margin-to-text": "During a margin selection, w, e, $ or l puts the cursor on the text and the selection becomes character by character, without losing the line it started on.",
      "copy-across-messages": "On text, `v` selects by character: a selection starts halfway through a wrapped diff line, runs into the next tool call's command and stops mid-line.",
      "copy-swap-end": "`o` moves the other end, so the starting character can be adjusted.",
      "copy-same-as-mouse": "A mouse drag also runs from one message into the next, and `y` copies exactly the same text as the mouse does for the same passage.",
      "copy-whole-lines": "On text, `V` selects whole lines and `Y` copies whole lines.",
      "copy-enter-replies": "With anything selected, lines or characters, `Enter` puts it in the prompt as a `> ` quote, ready to type, with any draft kept and nothing sent. `Tab` then returns to exactly where `Enter` was pressed, and a second selection and `Enter` adds a second quote below the first reply.",
      "copy-fast-jumps": "`J`/`K` jump a turn and `{`/`}` jump one message or tool call, and with a selection open they extend it. `Esc` clears the selection, `z` folds and `E` folds all.",
      "copy-no-snap": "No cursor key moves the view while its target is already on screen. A jump to something off screen glides there instead of snapping.",
    },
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
    checks: {
      "sidebar-beside-chat": "With two chats in one repository and a third in another, the sidebar groups them by repository, one row each with a title, status or age, and the chat beside it keeps most of the width. Give the sidebar's width in columns.",
      "sidebar-scan-and-open": "With the list focused, j, k and the arrows move the highlight while the chat you were reading stays in view, and `Enter` opens the highlighted chat beside the list.",
      "sidebar-switch-keys": "From the chat, `Ctrl-]` goes to the next session in the list and `Ctrl-[` to the previous one, with the sidebar open or collapsed, and rows do not change places because of it.",
      "sidebar-marker-follows": "After every switch, by list or by key, the active marker is on the chat being shown, its row is in view, and the sidebar is still open.",
      "sidebar-collapse": "One key collapses the sidebar, the chat takes the space, and the same key brings it back. While it is closed, the chat's footer names that key.",
      "sidebar-replaces-resume": "With no saved choice the sidebar is open on the left at start, and resuming a session puts the keyboard in it instead of opening the full-screen view.",
      "sidebar-full-picker": "The full-screen picker opens from the sidebar and finds an older session by search.",
      "sidebar-folder-kept": "The open chat's project folder stays in the sidebar while a subagent runs and after it ends.",
      "sidebar-old-chat-times": "An old chat previewed in the sidebar shows when each message was written, not when it was loaded.",
    },
    brief: [
      'Sab: "I want to keep reading the conversation while I scan nearby sessions, switch to another one, and jump back. Keep the sidebar open throughout so I can switch repeatedly without reopening the session picker".',
      "- The sidebar landed in rounds 1 and 2: F6 toggles it, it is 32 columns wide, and it groups chats by project. Keep that and add what is missing.",
      'Sab: "Exactly what native Grok and Codex have ... a left sidebar that replaces the older resume sessions view, so that you can quick access your sessions and quickly switch between them".',
      "- So the left sidebar is the everyday way to reach a session. It is closed until F6 is pressed today (`load_persisted_open` falls back to false). Open it by default, and keep a person's own choice to close it. Resuming without naming a session focuses the sidebar. The full-screen picker is only for searching older sessions, one key from the sidebar, and the footer names that key.",
      "- Today a moved highlight loads that chat after a short pause (`LOAD_PAUSE`), which takes away the one being read. Moving only highlights; `Enter` or a click opens.",
      "- `Ctrl-[` and `Ctrl-]` switch from the chat and from its prompt, in the list's order, and load a saved chat too. Each chat keeps its draft and its reading place. Today `Ctrl+PgUp`, `Ctrl+PgDn` and `Ctrl-]` do this only in a chat opened from the dashboard; make all four work in every chat.",
      "- `ctrl_bracket_as_esc` in app/event_loop.rs turns `Ctrl-[` into Esc before any view sees it, because dictation can swallow Esc. Keep that wherever Esc has something to close or clear: a menu, popup, viewer, subagent screen or selection. Otherwise `Ctrl-[` is previous session. It never cancels a running turn. A terminal without the Kitty keyboard protocol cannot tell it from Esc, so `Ctrl+PgUp` stays.",
      "- The footer and the shortcuts list name the switch keys and the sidebar key. Today the footer names F6 only once the keyboard is in the list, so with the list closed nothing on the chat screen shows it. Show it in the chat's footer and on the welcome screen too.",
      "- In `gb claude`, a whole project folder, with the open chat in it, vanished from the sidebar while a subagent ran. Round 2 shipped a guess. Find the cause from what `baseline` saw and from the code. If it could not be made to happen, list every path that can drop a group and close each one: the open chat's project is always listed.",
      "- An old chat previewed in the sidebar shows the time it was loaded on each message. Show when each message was written, from the saved session. If a time is not saved, show none.",
      `- Start in ${PAGER}/app/session_sidebar.rs, ${PAGER}/app/dispatch/session_sidebar.rs and ${PAGER}/views/session_sidebar.rs.`,
    ],
  },
  {
    id: "hub",
    title: "Workflow screen, grok acpx: timings, next agent, message a step",
    graph: "acpx modal run view workflow_agent open agent transcript, traces timeline view, step.message client, footer hints",
    checks: {
      "hub-timings": "In a transcript opened from `gb acpx`, `v` opens that agent's timings, and Esc goes back the way it came.",
      "hub-next-agent": "`Tab` in that transcript moves to the step's next running agent, and wraps round.",
      "hub-message-sent": "`m` messages the running step, and the message shows as sent, then received, or the screen says why not.",
    },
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
    checks: {
      "chat-worked-for-once": "In `gb fork`, waking a finished subagent with a message shows \"Worked for…\" once.",
      "chat-pi-model": "`/model` in `gb pi` lets a person choose a model and see it change.",
      "chat-fork-busy-message": "In `gb fork`, a message sent while the main agent is busy is always on screen as waiting, sent or refused.",
    },
    brief: [
      '- "Worked for…" appears twice after a finished subagent is woken. One turn gets one line.',
      '- `/model` in `gb pi` fails with "Method not found". Find what Pi\'s adapter does support, use that, and let the person choose a model and see it change.',
      "- A message sent to a busy main agent in `gb fork` was seen nowhere. Trace a message from Enter to the agent: at every point it is on screen as waiting, sent or refused.",
      `- Start in ${PAGER}/app/turn_completion.rs and ${PAGER}/app/dispatch/prompt.rs.`,
    ],
  },
  {
    id: "parity",
    title: "The fork beside native Grok and Codex",
    graph: "session sidebar rows, line navigation, subagent composer queue and status rows",
    needs: ["compare"],
    fresh: true,
    checks: {
      "pair-sidebar-fork": "The fork's session list does what `compare` found native Grok's and Codex's do better. Say what still differs.",
      "pair-subagent-fork": "The fork's subagent screen does what `compare` found native Grok's does better. Say what still differs.",
      "pair-scroll-fork": "Reading a long answer in the fork moves as calmly as in Codex. Say what still differs.",
    },
    brief: [
      'Sab: "they made a lot of improvements and since they do not ship upstream anymore, we have to eyeball it and make the changes ourselves".',
      "- `compare` below used all three and saved pictures. Open the pictures. Build the differences listed that another slice does not already own, and nothing else.",
      `- Codex's source is ${REF}/codex/codex-rs/tui/src and native Grok's guide is ${REF}/native. Read them for behaviour, and write ours on the fork's own types.`,
    ],
  },
];
/** Tried on the installed build before anything is written. */
const BASELINE = SLICES.filter((s) => !s.fresh).flatMap((s) => Object.keys(s.checks));
const CHECKS: Record<string, string> = Object.assign({}, ...SLICES.map((s) => s.checks));

const gateChoices = defineHumanChoices({
  land: choice({ label: "Land this exact build on main and install it on both Macs" }),
  fix: choice({ label: "Fix this first", input: textInput({ name: "instructions", prompt: "What is wrong?", minLength: 1, maxLength: 8_000 }) }),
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
/** Names of the pictures that are missing, too small to be a screen, or older than `since`. */
function missingPictures(ctx: Ctx, names: string[], since = 0) {
  return names.filter((name) => {
    const s = fs.statSync(path.join(pictureDir(ctx), `${name}.png`), { throwIfNoEntry: false });
    return !s || s.size < 5_000 || s.mtimeMs < since;
  });
}
/** Picture names of the Zed themes that exist now, read from the generated file, so none can be left out or made up. */
const zedThemes = () =>
  [...fs.readFileSync(at(`${RENDER}/theme/zed_ports.rs`), "utf8").matchAll(/pub const fn (\w+)\(\) -> Self/g)].map((m) => `zed-${String(m[1]).replaceAll("_", "-")}`);

/** The theme picture was saved with one of the best Pi themes below it, and both show the same text. */
function besidePi(ctx: Ctx, name: string) {
  const read = (file: string) => {
    const full = path.join(pictureDir(ctx), file);
    return fs.existsSync(full) ? fs.readFileSync(full, "utf8") : "";
  };
  const other = read(`${name}.beside`).trim();
  if (!/^pi-best-[123]$/.test(other)) return false;
  const lines = (text: string) => text.split("\n").map((l) => l.trim()).filter(Boolean);
  const theirs = new Set(lines(read(`${other}.txt`)));
  const ours = lines(read(`${name}.txt`));
  return ours.length > 0 && ours.filter((l) => theirs.has(l)).length >= ours.length * 0.7;
}

/** What a tester says about one behaviour. Unverified is an honest answer: a person sees it, and nobody is sent to "fix" it. */
type Result = { id: string; outcome: "works" | "broken" | "unverified"; did: string; saw: string };
const RESULT_SHAPE = '"scroll-gg": { "outcome": "works | broken | unverified", "did": "the exact keys", "saw": "what happened on the screen" }';
const RESULT_RULES = [
  "- `works`: you did it and the picture shows it. `broken`: you did it and it went wrong. `unverified`: you could not do it, or could not tell. Say why in `saw`.",
  "- Unverified is an honest answer and is never counted against you. Do not call something broken because you could not test it, and do not call it working because you expect it to.",
];
function readResults(o: unknown, checks: string[], ctx: Ctx, prefix = "", since = 0): Result[] {
  if (!isRecord(o) || !isRecord(o.results)) fail("submit { results }");
  const all = o.results as Dict;
  const results = checks.map((id) => {
    const r = all[id];
    if (!isRecord(r) || !["works", "broken", "unverified"].includes(String(r.outcome)) || !nonEmpty(r.did) || !nonEmpty(r.saw)) {
      fail(`${id}: give outcome (works, broken or unverified), did and saw`);
    }
    return { id, outcome: r.outcome as Result["outcome"], did: r.did, saw: r.saw };
  });
  const missing = missingPictures(ctx, results.filter((r) => r.outcome !== "unverified").map((r) => prefix + r.id), since);
  if (missing.length) fail(`works and broken need a picture of this build. Missing or too old: ${missing.join(", ")}`);
  return results;
}

/** When a message reached an agent, read from that agent's own transcript: with tool calls before and after it, it got in during the turn. */
function arrival(file: string, word: string) {
  const lines = fs.readFileSync(file, "utf8").split("\n").flatMap((line) => {
    try {
      return [JSON.parse(line) as Dict];
    } catch {
      return [];
    }
  });
  const got = lines.findIndex((l) => (l.type === "user" || l.type === "attachment") && JSON.stringify(l).includes(word));
  const usedTool = (part: Dict[]) => part.some((l) => l.type === "assistant" && JSON.stringify(l).includes('"type":"tool_use"'));
  if (got < 0) return "not seen in the transcript";
  return usedTool(lines.slice(0, got)) && usedTool(lines.slice(got + 1)) ? "during the turn" : "not shown to be during the turn";
}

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
type Candidate = { tree: string; binaries: Record<string, string> };
const builtFiles = (): Record<string, string> => Object.fromEntries(BINARIES.map((b) => [b, sha(at(`target/release/${b}`))]));
const candidateOf = (ctx: Ctx) => (ctx.outputs.build_and_fuzz as { candidate: Candidate }).candidate;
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

/** What `baseline` saw decides what is written: a slice with nothing broken or unknown is left alone. */
function plan(ctx: Ctx) {
  const seen = load<Result[]>(ctx, "baseline", []);
  const { differences } = load<{ differences: unknown[] }>(ctx, "compare", { differences: [] });
  return SLICES.map((slice) => {
    const results = seen.filter((r) => r.id in slice.checks);
    const working = results.filter((r) => r.outcome === "works");
    const write = slice.id === "parity" ? differences.length > 0 : slice.fresh === true || working.length < Object.keys(slice.checks).length;
    return { slice, results, working, write };
  });
}

/** A slice's instructions, with what the earlier steps found on a real screen. */
function briefOf(slice: Slice, ctx: Ctx) {
  const mine = plan(ctx).find((p) => p.slice.id === slice.id);
  const working = mine?.working ?? [];
  const seen = (mine?.results ?? []).filter((r) => r.outcome !== "works");
  return [
    ...slice.brief,
    "",
    "What must be true at the end:",
    ...Object.entries(slice.checks).filter(([id]) => !working.some((r) => r.id === id)).map(([id, what]) => `- ${id}: ${what}`),
    ...(working.length ? ["", "Already works on the installed build. Keep it exactly as it is, and do not rewrite it:", ...working.map((r) => `- ${CHECKS[r.id]}`)] : []),
    ...(seen.length
      ? [
          "",
          `What a tester saw on the installed build. Pictures are \`before-<name>\` in ${pictureDir(ctx)}. Where it says unverified, read the code, and change it only if the code shows a fault:`,
          ...seen.map((r) => `- ${r.id}, ${r.outcome}. Did: ${r.did} Saw: ${r.saw}`),
        ]
      : []),
    ...(slice.needs ?? []).flatMap((step) => ["", `What \`${step}\` found:`, JSON.stringify(load<unknown>(ctx, step, "Nothing: that step did not finish."), null, 1)]),
  ];
}

const rexRules = (ctx: Ctx, session: string) => [
  "# Windows",
  `- Make one Rex session, \`rex session new ${session} -c /tmp\`, and open every window there with \`-s ${session} --focus=false --keep-open\`. Open nothing in any other session: that is where Sab works.`,
  "- At most 4 windows at once, and close each when you are done with it. Reuse a window instead of opening another. At the end, `rex session kill " + session + "`, also when something failed.",
  `- Drive them with \`rex send-key\`, \`rex send\` and \`rex capture\`, always with \`-s ${session} -b <block>\`: without \`-s\`, Rex only looks in the session you run in. Never use Ghostty or tmux.`,
  "- The mouse works through `rex send`, with columns and rows counted from 1: press `$'\\x1b[<0;COL;ROWM'`, then one `$'\\x1b[<32;COL;ROWM'` for each step of the drag, then release with `$'\\x1b[<0;COL;ROWm'` (small m).",
  "",
  "# Pictures",
  `- \`${SHOT_PATH} ${path.basename(sliceDir(ctx))} <block> <name>\` saves a picture of a block as ${pictureDir(ctx)}/<name>.png. Open each one with Read and look at it. Text from \`rex capture\` is not a picture and proves nothing about looks.`,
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
    ...briefOf(slice, ctx),
    "",
    "# Other agents are writing in this same checkout right now",
    ...plan(ctx).filter((p) => p.write && p.slice.id !== slice.id).map((p) => `- ${p.slice.title}`),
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
    "End with a report: what works now, which keys and settings you added, which files you changed that others share, and what you left out and why. Say plainly what is not finished: every part is checked with pictures of the real program.",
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

/** Bombadil presses keys in the built program for 25 seconds, in a throwaway home. What it finds is a note for the reviewer. */
async function fuzz(signal: AbortSignal) {
  const root = fs.mkdtempSync("/tmp/bombadil-fork-round-3-");
  try {
    const demo = path.join(root, "repos/demo");
    fs.mkdirSync(path.join(demo, ".pi/workflows"), { recursive: true });
    fs.writeFileSync(path.join(demo, ".pi/workflows/alpha.workflow.ts"), DEMO_WORKFLOW);
    const start = `cd ${demo} && exec env -u PAGER HOME=${root} ${at("target/release/xai-grok-pager")} --agent-cmd ${at("target/release/grok-acpx-acp")}`;
    const spec = fs.existsSync(at(SPEC)) ? ["--specification", at(SPEC)] : [];
    const limits = ["--exit-on-violation", "--columns", "100", "--rows", "32", "--time-limit-fuzz", "25s", "--time-limit-run", "8s"];
    const r = await runAsync("bombadil", ["terminal", "fuzz", ...spec, ...limits, "--output-path", path.join(root, "fuzz.bin"), "--", "sh", "-c", start], signal);
    if (r.ok) return "Bombadil found nothing on the workflow screen, the only screen it opens. It says nothing about chats, the sidebar, subagents, themes or glass.";
    const made = (f: string) => fs.statSync(path.join(root, f)).mtimeMs;
    const trace = fs.readdirSync(root).filter((f) => /^fuzz.*\.bin$/.test(f)).sort((a, b) => made(a) - made(b)).at(-1);
    const screens = trace ? runSync("bombadil", ["trace", path.join(root, trace), "--screen"]).stdout.slice(-6000) : "";
    return `Bombadil stopped on a problem, or could not run (exit ${r.code}).\n${r.out.slice(-8000)}\n\nLast screens:\n${screens}`;
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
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
      timeoutMs: 10 * 60_000,
      run: (ctx) => {
        const head = () => gitOk(["rev-parse", "HEAD"]);
        if (continued(ctx)) {
          const lost = ["base", "baseline", "compare"].filter((step) => !fs.existsSync(saved(ctx, step)));
          if (lost.length) fail(`cannot continue, nothing saved from: ${lost.join(", ")}`);
          const { baseHead } = load(ctx, "base", { baseHead: "" });
          if (baseHead !== head()) fail(`cannot continue: that run started on ${baseHead}, and the checkout is on ${head()}`);
        } else {
          // Files outside the code, such as notes beside the workflows, neither block the run nor land with it.
          const dirty = [gitOk(["status", "--porcelain", "--untracked-files=no"]), gitOk(["ls-files", "--others", "--exclude-standard", "--", ...PATHS])].filter(Boolean).join("\n");
          if (dirty) fail(`the code must be unchanged before several agents write in it:\n${dirty}`);
          gitOk(["pull", "--ff-only", "origin", "main"]);
        }
        fs.mkdirSync(pictureDir(ctx), { recursive: true });
        fs.writeFileSync(SHOT_PATH, SHOT, { mode: 0o755 });
        if (!continued(ctx)) save(ctx, "base", { baseHead: head() });
        const briefings: Record<string, string> = {};
        for (const s of SLICES) {
          const r = runSync("gortex", ["--no-progress", "--loading-wait", "120s", "context", "-t", s.graph, "--index", process.cwd(), "-n", "14", "--token-budget", "5000"]);
          if (!r.ok) fail(`gortex gave no briefing for ${s.id}: ${(r.stderr || r.stdout).slice(-600)}`);
          briefings[s.id] = r.stdout.slice(0, 28_000);
        }
        const nonce = `heron-${randomUUID().slice(0, 8)}`;
        return { route: continued(ctx) ? "write" : "prove", briefings, nonce, baseHead: head() };
      },
    }),

    prove: agent({
      agent: "claude",
      model: "opus",
      allowedTools: ["Read", "Grep", "Glob", "Bash(rg:*)", "Bash(ls:*)", "Bash(sleep:*)", "Bash(rex:*)", "Bash(acpx:*)", "Bash(claude:*)"],
      timeoutMs: 30 * 60_000,
      prompt: (ctx) => {
        const { nonce } = ctx.outputs.prefetch as { nonce: string };
        return [
          "Find out, by doing it, which ways exist to message a Claude agent that is already working. Code will be built on your answer. Do not edit files, and do not start or stop workflow runs.",
          "",
          "# Try all three. Run each in /tmp",
          "1. `subagent`: a main Claude Code session starts one background subagent that runs `sleep 8` four times, one call after another. While it runs, the main agent uses its SendMessage tool to tell it something.",
          "2. `acpx-peer`: a named session, `acpx claude sessions new --name ...`, then a prompt with `-s <name>`. Send a second message while the first is running. See `acpx --help`.",
          "3. `session-peer`: two separate Claude Code sessions, where one messages the other with SendMessage. `claude --help` covers `--bg`, `agents` and `attach`, and there is a setting for messages from your other sessions. Set it with `--settings` for this test only; never edit a settings file.",
          `In each, the message is: "End your final answer with the word ${nonce}."`,
          "",
          "A route worked only if the agent that was already running received the message and its answer ended with that word. Send it while the agent still has work left: its transcript is checked for whether it got in during the turn. If a route fails, try a second way before you give up on it, and give the exact error.",
          "End every session you started.",
          "",
          ...rexRules(ctx, "round3-prove"),
          "",
          ...MODELS,
        ].join("\n");
      },
      expectedOutput:
        '{ "routes": [{ "route": "subagent | acpx-peer | session-peer", "worked": true, "how": "exact commands or tool calls", "reply": "the answer, word for word", "transcript": "/full/path/to/the/receiving/agent.jsonl", "error": "" }] }',
      validate: (o, ctx) => {
        if (!isRecord(o) || !Array.isArray(o.routes)) fail("submit { routes }");
        const { nonce } = ctx.outputs.prefetch as { nonce: string };
        const routes = ["subagent", "acpx-peer", "session-peer"].map((name) => {
          const r = (o.routes as unknown[]).find((x) => isRecord(x) && x.route === name);
          if (!isRecord(r) || typeof r.worked !== "boolean" || !nonEmpty(r.how)) fail(`report ${name} with worked and how`);
          if (!r.worked && !nonEmpty(r.error)) fail(`${name} did not work: give the exact error`);
          if (r.worked) {
            if (!String(r.reply ?? "").includes(nonce)) fail(`${name}: the reply does not contain ${nonce}, so it is not proven`);
            const file = String(r.transcript ?? "");
            if (!fs.existsSync(file) || !fs.readFileSync(file, "utf8").includes(nonce)) fail(`${name}: ${nonce} is not in the transcript ${file}`);
          }
          return { route: name, worked: r.worked, arrived: r.worked ? arrival(String(r.transcript), nonce) : "", how: r.how, reply: String(r.reply ?? ""), error: String(r.error ?? "") };
        });
        save(ctx, "prove", routes);
        return { routes };
      },
    }),

    baseline: agent({
      agent: "claude",
      model: "opus",
      allowedTools: ["Read", "Grep", "Glob", "Bash(rg:*)", "Bash(ls:*)", "Bash(sleep:*)", "Bash(rex:*)", `Bash(${SHOT_PATH}:*)`],
      timeoutMs: 90 * 60_000,
      prompt: (ctx) =>
        [
          "Use the installed Grok fork and say which of these behaviours work today. What works will be left alone and only the rest gets written, so a wrong answer either breaks something good or leaves a bug in. Do not edit files, and do not start or stop workflow runs.",
          `Open it with \`${GB} claude\`, \`${GB} pi\`, \`${GB} fork\` or \`${GB} acpx\`.`,
          ...(ctx.results.prove && ctx.results.prove.outcome !== "ok"
            ? ["", `The step before this one, which tested messaging, ended with ${ctx.results.prove.outcome}: ${ctx.results.prove.error ?? "no error text"}. It may have left its windows open: if \`rex ls\` shows a session named round3-prove, close it with \`rex session kill round3-prove\`. Do not redo its work.`]
            : []),
          "",
          "# The behaviours",
          ...BASELINE.map((id) => `- ${id}: ${CHECKS[id]}`),
          "",
          "# What was reported before. Try these, and believe only what you see",
          "- sidebar-folder-kept: with the sidebar open (F6) in `gb claude`, a whole project folder, with the open chat in it, vanished while a subagent ran. Try a subagent running, one finishing, a second chat in another folder, and switching away and back.",
          "- The other sidebar behaviours: use saved chats, two in one repository and one in another. No model is needed.",
          "- sidebar-old-chat-times: compare with the times in the chat's saved file.",
          "- scroll-gg: in an opened transcript `gg` did nothing, although Home worked. Vim mode is on.",
          "- chat-pi-model: it failed with \"Method not found\".",
          "- chat-fork-busy-message: a message once showed up nowhere. Try at least four times, with the queue panel open and closed.",
          "- glass: pass `#f0f` as the page colour to the picture script. Unpainted cells show pink.",
          "- hub: if no step is running, the keys that need one are unverified.",
          "",
          "# Outcomes",
          ...RESULT_RULES,
          "- A bug that was reported but does not happen after a real try is `unverified`, with everything you tried in `did`.",
          "- Save each picture as `before-<name>`. Do not guess at a cause: say what you saw.",
          "",
          ...rexRules(ctx, "round3-baseline"),
          "",
          ...MODELS,
        ].join("\n"),
      expectedOutput: `{ "results": { ${RESULT_SHAPE} } }`,
      validate: (o, ctx) => {
        const results = readResults(o, BASELINE, ctx, "before-");
        save(ctx, "baseline", results);
        return { results };
      },
    }),

    compare: agent({
      agent: "claude",
      model: "opus",
      allowedTools: ["Read", "Grep", "Glob", "Bash(rg:*)", "Bash(ls:*)", "Bash(sleep:*)", "Bash(rex:*)", `Bash(${SHOT_PATH}:*)`],
      timeoutMs: 45 * 60_000,
      prompt: (ctx) =>
        [
          "Put native Grok, Codex and our Grok fork side by side on the same screens, in pictures, and list what the fork lacks or does worse. Do not edit files, and do not start or stop workflow runs.",
          "",
          "- Native Grok: `ssh -t sab-air 'cd /tmp && exec ~/.grok/bin/grok'`. Codex: `ssh -t sab-air 'cd /tmp && exec ~/.local/bin/codex'`. Our fork: " + `\`${GB} claude\` and \`${GB} fork\`.`,
          `- Which keys to press: native Grok's guide is ${REF}/native and Codex's source is ${REF}/codex/codex-rs/tui/src.`,
          "- Make the windows the same size. Start a new chat in each. Send nothing in a chat that was there before you, and change no settings.",
          "- Native Grok and Codex: one chat each and at most three short messages in each, on the model it opens with. One of native Grok's asks for a subagent. Leave both chats there: a later step opens them again. Name them in notes.",
          "",
          "# The screens, with the picture names to use",
          "1. The session list: `before-sidebar-native`, `before-sidebar-codex`, `before-sidebar-fork`. What a row shows, how a chat loads as you move, going back. In native Grok, also press `Ctrl-[` and `Ctrl-]` in a chat and say what they do.",
          "2. The middle of a long answer: `before-scroll-codex`, `before-scroll-fork`. Press Down one step at a time and watch how far the view moves. Then half a page, a page, and while text arrives.",
          "3. A running subagent: `before-subagent-native`, `before-subagent-fork`. Open it, message it, steer it, watch the waiting message, come back. What can the main agent do with it?",
          "",
          "Report at most 12 differences, the ones a person feels most first. Leave out branding, and anything that only looks different and works as well.",
          "",
          ...rexRules(ctx, "round3-compare"),
          "",
          ...MODELS,
        ].join("\n"),
      expectedOutput: '{ "differences": [{ "area": "sidebar | scroll | subagents", "theirs": "what native Grok or Codex does", "ours": "what the fork does", "picture": "before-sidebar-codex" }], "notes": [] }',
      validate: (o, ctx) => {
        if (!isRecord(o) || !Array.isArray(o.differences)) fail("submit { differences, notes }. No differences is a valid answer");
        const names = ["sidebar-native", "sidebar-codex", "sidebar-fork", "scroll-codex", "scroll-fork", "subagent-native", "subagent-fork"].map((n) => `before-${n}`);
        const missing = missingPictures(ctx, names);
        if (missing.length) fail(`save these pictures: ${missing.join(", ")}`);
        const differences = o.differences.slice(0, 12).map((d) => {
          if (!isRecord(d) || !nonEmpty(d.area) || !nonEmpty(d.theirs) || !nonEmpty(d.ours)) fail("each difference needs area, theirs and ours");
          return { area: d.area, theirs: d.theirs, ours: d.ours, picture: String(d.picture ?? "") };
        });
        const found = { differences, notes: strings(o.notes) };
        save(ctx, "compare", found);
        return found;
      },
    }),

    write: action({
      effect: idempotentEffect("fork-round-3.write"),
      statusDetail: "One Opus agent per slice that needs work, all at once",
      timeoutMs: 3 * 60 * 60_000,
      run: async (ctx) => {
        const { briefings } = ctx.outputs.prefetch as { briefings: Record<string, string> };
        const updates = updateQueue(ctx);
        const todo = plan(ctx).filter((p) => p.write).map((p) => p.slice);
        const parts = await Promise.all(todo.map((s) => writeSlice(s, briefings[s.id] ?? "", ctx, updates.publish)));
        await updates.drain();
        ctx.signal.throwIfAborted();
        const unfinished = parts.filter((p) => !p.ok);
        if (unfinished.length) {
          fail(`${unfinished.length} of ${parts.length} slices did not finish. The rest are kept: start again with {"continueRun":"${path.basename(sliceDir(ctx))}"}.\n${unfinished.map((p) => `${p.id}: ${p.report}`).join("\n").slice(-4000)}`);
        }
        return { parts, leftAlone: plan(ctx).filter((p) => !p.write).map((p) => p.slice.title) };
      },
    }),

    join: agent({
      agent: "claude",
      model: "opus",
      session: "work",
      allowedTools: ["Read", "Edit", "Write", "Grep", "Glob", "Bash(rg:*)", "Bash(gortex:*)", "Bash(cargo check:*)", "Bash(git diff:*)", "Bash(git status:*)"],
      timeoutMs: 3 * 60 * 60_000,
      prompt: (ctx) => {
        const check =
          "Verify with `cargo check -p xai-grok-pager -p xai-grok-pager-bin`. Fix everything you can see before each compile, so there are few. Do not compile, run, write or repair tests, do not run a release build, and do not commit.";
        const prev = lastOf(ctx, "build_and_fuzz", "look", "gate");
        if (prev === "build_and_fuzz") {
          return ["The release build failed. Fix every compiler error.", check, "", "# Compiler errors", String((ctx.outputs.build_and_fuzz as Dict).buildError ?? "")].join("\n");
        }
        if (prev === "gate") {
          const answer = ctx.outputs.gate as { input?: { instructions?: string } };
          return ["Sab, or the person overseeing this for Sab, used the build and wants this fixed before it lands. Do all of it:", String(answer.input?.instructions ?? ""), "", `Pictures of the build: ${pictureDir(ctx)}`, check].join("\n");
        }
        if (prev === "look") {
          const broken = (ctx.outputs.look as { results: Result[] }).results.filter((r) => r.outcome === "broken");
          return [
            "A fresh reviewer used the built program and saw these go wrong. Fix these and nothing else.",
            ...broken.map((r) => `- ${r.id}. Should be: ${CHECKS[r.id]} They did: ${r.did} They saw: ${r.saw}`),
            "",
            `Pictures: ${pictureDir(ctx)}`,
            check,
          ].join("\n");
        }
        const { parts } = ctx.outputs.write as { parts: { id: string; ok: boolean; report: string }[] };
        return [
          "Several agents each wrote a part of an upgrade to the Grok fork in this checkout at the same time. Nothing has been compiled. Make the parts compile and work together as one program.",
          "- `git status` and `git diff` show everything they changed.",
          "- Look for keys used twice, two parts changing the same function, settings missing from the settings window, and footers that show the wrong keys.",
          "- Finish what a part was asked for and its report says is missing. Add nothing that was not asked for.",
          "- Fix what they wrote. Do not cut a part out to make it compile.",
          check,
          "",
          ...parts.flatMap((p) => {
            const s = SLICES.find((x) => x.id === p.id);
            return [`# ${s?.title}`, "What it should do:", ...(s ? briefOf(s, ctx) : []), "", "What its agent reported:", p.report, ""];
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
      statusDetail: "Release build, then 25s of Bombadil",
      timeoutMs: 60 * 60_000,
      run: async (ctx) => {
        await waitCargoFree(ctx.signal);
        const tree = codeTree();
        const build = await runAsync("cargo", ["build", "--release", "--locked", "-p", "xai-grok-pager-bin", "-p", "xai-grok-traces"], ctx.signal);
        if (!build.ok) {
          const steps = visited(ctx);
          const failedBefore = steps.slice(steps.lastIndexOf("look") + 1).filter((id) => id === "build_and_fuzz").length;
          return { route: failedBefore >= COMPILE_REPAIRS ? "stopped" : "join", buildError: compileTrouble(build.out), bombadilNotes: "", builtAt: 0 };
        }
        if (codeTree() !== tree) fail("the code changed while it was being built, so nobody could say what the build contains");
        const candidate: Candidate = { tree, binaries: builtFiles() };
        const builtAt = Date.now();
        return { route: "look", buildError: "", bombadilNotes: await fuzz(ctx.signal), builtAt, candidate };
      },
    }),

    look: agent({
      agent: "claude",
      model: "opus",
      allowedTools: ["Read", "Grep", "Glob", "Bash(rg:*)", "Bash(ls:*)", "Bash(git diff:*)", "Bash(git status:*)", "Bash(sleep:*)", "Bash(pbpaste)", "Bash(rex:*)", `Bash(${SHOT_PATH}:*)`],
      timeoutMs: 150 * 60_000,
      prompt: (ctx) => {
        const join = ctx.outputs.join as { summary: string; keys: string[]; gaps: string[] };
        const env = `env GB_PAGER=${at("target/release/xai-grok-pager")} GB_GROK_ACPX_ACP=${at("target/release/grok-acpx-acp")}`;
        return [
          "Use the built Grok fork and show, in pictures, whether each part does what Sab asked for. The last two rounds were passed by reviewers who read screen text and never looked. Do not edit files, and do not start or stop workflow runs.",
          "",
          "# What the builders say, which is not evidence",
          join.summary,
          ...join.keys.map((k) => `- ${k}`),
          ...(join.gaps.length ? ["Gaps they admit:", ...join.gaps.map((g) => `- ${g}`)] : []),
          "",
          "# The new build",
          `\`${env} ${GB} claude\`, and the same with \`pi\`, \`fork\` or \`acpx\` at the end. Start it with \`--interactive\` in \`rex window new\`.`,
          "",
          "# What was asked for, and what to judge",
          ...SLICES.flatMap((s) => [`## ${s.id}: ${s.title}`, ...s.brief, "Judge these, each with a picture of the same name:", ...Object.entries(s.checks).map(([id, what]) => `- ${id}: ${what}`), ""]),
          "# How to show each",
          "- steer: type to the connected agent yourself while it works, and show its answer to you. Do it with a peer and a built-in subagent in `gb claude`, and with a subagent in `gb pi` and `gb fork`.",
          "- glass: pass `#f0f` as the page colour. Every unpainted cell shows pink, so the prompt box and code blocks must be pink too. Then try a light theme.",
          `- themes: open one saved chat with headings, code, a table, a quote and an open diff. In that one window, always at the same size, switch with \`/theme\`. Save \`pi-best-1\` to \`pi-best-3\` first, light and dark both among them. Then, without moving the view, save \`zed-<theme name>\` for every Zed theme, each beside the Pi theme nearest to it: \`shot.sh <run> <block> zed-<theme name> '#777' pi-best-2\`. Look at every pair: the Zed theme is on top. The diff must be in every picture. The names: ${zedThemes().join(", ")}.`,
          "- scroll: a long saved chat. For `scroll-edge`, press Down once at a time at the bottom edge and compare the screen after each press: the text moves one row. Then go through tables, code and folded groups, and say where it jumps, if it does.",
          "- copy: a saved chat with a wrapped diff followed by a shell tool call. Start halfway through a diff line, extend into the command, stop mid-line, and use `o` to adjust the starting character. Read the copy with `pbpaste`. Then select the same passage with the mouse, compare the two texts character for character, and put both in `saw`. Save the clipboard with `pbpaste` before you start and put it back at the end.",
          `- hub: open this run, ${ctx.state.runId}, in \`gb acpx\`. Its \`write\` step has several finished agents and your own \`look\` step is running.`,
          "- parity: the same screens as the `before-` pictures. Compare each with the native one and say what still differs. For native Grok and Codex, open the chats `compare` made and send no messages. What it noted:",
          ...load<{ notes: string[] }>(ctx, "compare", { notes: [] }).notes.map((n) => `  - ${n}`),
          "- Also check that normal chat, `/theme`, `/traces` and the dashboard still work. Put the theme and glass back as they were.",
          "",
          ...rexRules(ctx, "round3-look"),
          "",
          ...MODELS,
          "",
          "# Bombadil's 25 seconds of random keys. You decide whether any of it is a real bug",
          String((ctx.outputs.build_and_fuzz as Dict).bombadilNotes ?? ""),
          "",
          "# Judging",
          ...RESULT_RULES,
          "- Judge what was asked. A small flaw in something that works goes in notes, and the thing still works. No program is free of bugs, so do not hunt for zero.",
          "- Broken things are repaired once. Unverified ones go to a person, who decides whether they matter.",
        ].join("\n");
      },
      expectedOutput: `{ "results": { ${RESULT_SHAPE} }, "notes": [] }`,
      validate: (o, ctx) => {
        const { builtAt } = ctx.outputs.build_and_fuzz as { builtAt: number };
        const results = readResults(o, Object.keys(CHECKS), ctx, "", builtAt);
        if (results.find((r) => r.id === "theme-coverage")?.outcome !== "unverified") {
          const themes = zedThemes();
          const missing = missingPictures(ctx, themes, builtAt);
          if (missing.length) fail(`these Zed themes have no picture of this build: ${missing.join(", ")}`);
          const unpaired = themes.filter((name) => !besidePi(ctx, name));
          if (unpaired.length) fail(`these are not paired with a pi-best picture of the same screen: ${unpaired.join(", ")}`);
        }
        const route = results.some((r) => r.outcome === "broken") && !visited(ctx).includes("look") ? "join" : "gate";
        const result = { route, results, notes: strings((o as Dict).notes), pictureDir: pictureDir(ctx) };
        save(ctx, "look", result);
        return result;
      },
    }),

    gate: humanDecision({
      audience: "operator",
      choices: gateChoices,
      request: ({ outputs }) => {
        const seen = outputs.look as { results: Result[]; notes: string[]; pictureDir: string };
        const { candidate } = outputs.build_and_fuzz as { candidate: Candidate };
        const only = (outcome: Result["outcome"]) => seen.results.filter((r) => r.outcome === outcome);
        const list = (title: string, items: string[]) =>
          items.length ? [{ kind: "section" as const, title }, { kind: "bullets" as const, items: items.map((i) => i.slice(0, 400)) }] : [];
        const said = (r: Result) => `${r.id}: ${r.saw}`;
        return {
          title: "Round 3: land this build, or fix it first?",
          subject: { ...seen, candidate },
          presentation: {
            schema: "pi-workflows.decision-presentation.v1",
            summary: `${only("works").length} of ${seen.results.length} behaviours work, ${only("broken").length} are broken, ${only("unverified").length} could not be checked. This build is not on main or installed yet.`,
            blocks: [
              ...list("Broken", only("broken").map(said)),
              ...list("Not checked: try these yourself", only("unverified").map(said)),
              ...list("Works", only("works").map((r) => CHECKS[r.id] ?? r.id)),
              ...list("Small notes", seen.notes.slice(0, 12)),
              { kind: "section", title: "Before you answer" },
              { kind: "paragraph", text: `You approve code ${candidate.tree.slice(0, 12)} and Grok binary ${String(candidate.binaries["xai-grok-pager"]).slice(0, 12)}. Exactly that is pushed and installed. Pictures: ${seen.pictureDir}. Glass in a real see-through Rex window has to be seen by eye.` },
            ],
          },
        };
      },
    }),

    stopped: action({
      effect: idempotentEffect("fork-round-3.stopped"),
      statusDetail: "Stopped. Nothing was pushed or installed",
      run: (ctx) => ({ installed: false, buildError: String((ctx.outputs.build_and_fuzz as Dict | undefined)?.buildError ?? ""), look: ctx.outputs.look ?? null }),
    }),

    land: action({
      effect: manualEffect("git.commit-push"),
      statusDetail: "Commit and push main",
      timeoutMs: 30 * 60_000,
      run: async (ctx) => {
        const approved = candidateOf(ctx);
        const changed = changedSince(approved);
        if (changed) return { route: "build_and_fuzz", why: changed };
        gitOk(["add", "-A", "--", ...STAGE]);
        // After a rebuild the commit already exists, and only repairs, if any, are new.
        if (gitOk(["diff", "--cached", "--name-only", "--", ...PATHS])) gitOk([
          "commit",
          "-m",
          "feat(pager): steer connected agents, character cursor, full glass, richer Zed themes, smooth scrolling, sidebar and chat fixes",
          "-m",
          "Written by the fork-round-3 workflow: the installed build tried first, one Opus agent per slice at once, pictures of every part, and a person's yes to this exact build.",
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
          // Other people's code makes this another program than the one that was approved.
          if (code) return { route: "build_and_fuzz", why: `main brought other code: ${code.split("\n").slice(0, 20).join(", ")}` };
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
        const { binaries } = candidateOf(ctx);
        const now = builtFiles();
        if (BINARIES.some((b) => now[b] !== binaries[b])) fail("main was pushed, but target/release is no longer the approved build, so nothing was installed");
        // --as-built copies these files and compares checksums on both Macs. Without it the script would build again.
        const r = await runAsync("zsh", ["scripts/install-fork.sh", "--as-built"], ctx.signal);
        if (!r.ok) fail(`main was pushed, but install failed:\n${r.out.slice(-4000)}`);
        if (sha(path.join(homedir(), ".grok/bin/grok-fork")) !== binaries["xai-grok-pager"]) fail("the installed Grok is not the approved build");
        const { results, notes } = ctx.outputs.look as { results: Result[]; notes: string[] };
        return { installed: true, land: ctx.outputs.land, stillOpen: results.filter((x) => x.outcome !== "works"), notes };
      },
    }),
  },
  edges: [
    { from: "prefetch", switch: { on: "$.route", cases: { prove: "prove", write: "write" } } },
    // Messaging is one slice. Whatever happens here, the rest goes on.
    { from: "prove", switch: { on: "$result.outcome", cases: { ok: "baseline", failed: "baseline", timed_out: "baseline" } } },
    { from: "baseline", to: "compare" },
    { from: "compare", to: "write" },
    { from: "write", to: "join" },
    { from: "join", to: "build_and_fuzz" },
    { from: "build_and_fuzz", switch: { on: "$.route", cases: { join: "join", look: "look", stopped: "stopped" } } },
    { from: "look", switch: { on: "$.route", cases: { join: "join", gate: "gate" } } },
    humanDecisionEdge({ from: "gate", choices: gateChoices, cases: { land: "land", fix: "join", stop: "stopped" } }),
    { from: "land", switch: { on: "$.route", cases: { install: "install", build_and_fuzz: "build_and_fuzz" } } },
  ],
});
