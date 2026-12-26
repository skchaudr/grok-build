// Round 3: finish the Grok Fork upgrade. Shape copied from acpx-polish; every part is proven with pictures, and nothing reaches main until a person says so.
import { spawn, spawnSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import fs from "node:fs";
import { homedir } from "node:os";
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
 *   prefetch        clean tree, latest main, one Gortex briefing per slice, the picture script
 *   prove           sends real messages to running Claude agents by each route, before any code is written
 *   reproduce       makes the open bugs happen on the installed build, before anyone fixes them
 *   compare         pictures of native Grok, Codex and the fork on the same screens
 *   write           one Opus agent per slice, all editing this checkout at once; none of them compiles
 *   join            one Opus makes the slices compile and work together
 *   build_and_fuzz  one release build (only a failed build goes back to join), then 25s of Bombadil as notes
 *   look            fresh Opus uses the build and must bring a picture for every slice; one round of fixes
 *   gate            a person opens the pictures and the build, then says land, fix or stop. No time limit
 *   land, install   push main, install on both Macs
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
const ZED_THEMES = 38;

const MODELS = [
  "# Models for test messages",
  "- Claude: Haiku only. Pi: `openai-codex` first, then xAI Grok, then a free OpenRouter model. `gb fork`: its own default.",
  "- If a model is refused, use the next one. A refused model is never a reason to report something as untested.",
  "- Keep messages short. Anything that needs no model, such as themes, times, scrolling and the sidebar, is checked with saved chats.",
];

type Slice = { id: string; title: string; graph: string; needs?: ("prove" | "reproduce" | "compare")[]; pictures: string[]; brief: string[] };
const SLICES: Slice[] = [
  {
    id: "steer",
    title: "Steer a main agent and the agent connected to it, in grok claude, gb pi and gb fork",
    graph: "fork session peer agent, claude subagents bridge, composer route child messaging, session sidebar rows, SendMessage tool, acpx named session",
    needs: ["prove"],
    pictures: ["steer-claude-peer", "steer-claude-main-hears-back", "steer-claude-subagent", "steer-pi", "steer-fork"],
    brief: [
      'Sab: "Main agent --> some other agent connected to it --> interact/steer both". And: "why must it be subagents, why not get a little creative and have peer agents launched by a main agent, then they absolutely can be".',
      "- Peers come first. In `grok claude`, a chat you fork, and a Claude session the main agent starts, are full sessions. They sit under the main agent in the compact sidebar, not only in the full-screen dashboard. Moving to one loads its chat, and typing there goes straight to it, while it works or after.",
      "- The main agent can start a peer, message it, read its answer and stop it, so peers are not fire and forget. Use the routes that `prove` saw work, listed below. Do not build on one that failed.",
      "- Claude's built-in subagents get a text box too. The message goes through the main agent's SendMessage tool, and the screen says so. `acp/claude_subagents.rs` says no message can reach a child: that is true only of a direct prompt, so correct it.",
      "- `gb pi`: messaging and steering a subagent is written and was never tried. Read it through end to end and finish what is missing. `gb fork` worked for a reviewer; do not break it.",
      "- A sent message shows whether it is waiting, delivered or refused. It never just disappears.",
      `- Start in ${PAGER}/slash/commands/fork.rs, ${PAGER}/acp/claude_subagents.rs, ${PAGER}/app/agent_view/role.rs and ${PAGER}/app/session_sidebar.rs.`,
    ],
  },
  {
    id: "glass",
    title: "Glass background in a see-through Rex window",
    graph: "glass setting apply_glass theme backgrounds, composer background, code block background, selected row background",
    pictures: ["glass-chat", "glass-prompt-and-code", "glass-light-theme"],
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
    pictures: ["pi-best-1", "pi-best-2", "pi-best-3", "theme-diff-dark", "theme-diff-light"],
    brief: [
      'Sab: "bring in some more Zed themes and do a pass on zed themes to ensure they are getting similar coverage as the best pi themes are getting". And: "There are way too many pi themes".',
      `- Round 1 brought the Zed themes to ${ZED_THEMES}. Nobody compared them with Pi's. Pick the three richest Pi themes, list every colour role they set to a distinct value, and give each Zed theme the same coverage from its own palette. No role may fall back to a neighbour's colour when the theme's Zed file has a better one.`,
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
    needs: ["reproduce", "compare"],
    pictures: ["scroll-1", "scroll-2", "scroll-3", "scroll-gg-top"],
    brief: [
      'Sab: "codex offers transcript navigation that is linewise ... not block navigation which is disorienting, in codex it is smooth scrolling viewport, grok it is jarring".',
      "- In a long chat, one key press moves the view by at most one row once the cursor reaches the edge. Holding the key, half pages, pages and the mouse wheel glide. The view never jumps to the start of a block, including past folded tool groups, tables, code and very long messages.",
      "- New text arriving while scrolled up never moves the view.",
      "- `gg` did nothing in an opened transcript although `Home` worked. `gg` and `G` work in chats, Traces transcripts and `grok acpx`, with Vim mode on or off, as long as the composer does not have the keyboard.",
      `- Codex's line mode is ${REF}/codex/codex-rs/tui/src/transcript_view. Read it for behaviour, and write ours on the fork's own types. Start in ${PAGER}/app/agent_view/line_mode.rs and ${PAGER}/scrollback/state/nav.rs.`,
    ],
  },
  {
    id: "sidebar",
    title: "Session sidebar: the vanished project folder and the wrong times on old chats",
    graph: "session sidebar groups rows projects, session roster refresh, preview load timestamps, replayed message time",
    needs: ["reproduce"],
    pictures: ["sidebar-folder-kept", "sidebar-old-chat-times"],
    brief: [
      "- In `gb claude`, a whole project folder, with the open chat in it, vanished from the sidebar while a subagent ran. Round 2 shipped a guess. Find the cause from `reproduce` below and from the code. If it could not be made to happen, list every path that can drop a group and close each one: the open chat's project is always listed.",
      "- An old chat previewed in the sidebar shows the time it was loaded on each message. Show when each message was written, from the saved session. If a time is not saved, show none.",
      `- Start in ${PAGER}/app/session_sidebar.rs, ${PAGER}/app/dispatch/session_sidebar.rs and ${PAGER}/views/session_sidebar.rs.`,
    ],
  },
  {
    id: "hub",
    title: "Workflow screen, grok acpx: timings, next agent, message a step",
    graph: "acpx modal run view workflow_agent open agent transcript, traces timeline view, step.message client, footer hints",
    needs: ["reproduce"],
    pictures: ["hub-timings", "hub-next-agent", "hub-message-sent"],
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
    needs: ["reproduce"],
    pictures: ["chat-worked-for-once", "chat-pi-model", "chat-fork-busy-message"],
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
    pictures: ["pair-sidebar-native", "pair-sidebar-codex", "pair-sidebar-fork", "pair-subagent-native", "pair-subagent-fork", "pair-scroll-codex", "pair-scroll-fork"],
    brief: [
      'Sab: "they made a lot of improvements and since they do not ship upstream anymore, we have to eyeball it and make the changes ourselves".',
      "- `compare` below used all three and saved pictures. Open the pictures. Build every difference listed that another slice does not already own.",
      `- Codex's source is ${REF}/codex/codex-rs/tui/src and native Grok's guide is ${REF}/native. Read them for behaviour, and write ours on the fork's own types.`,
    ],
  },
];
const PICTURES = SLICES.flatMap((s) => s.pictures);

const gateChoices = defineHumanChoices({
  land: choice({ label: "Land it on main and install on both Macs" }),
  fix: choice({ label: "Fix this first", input: textInput({ name: "instructions", prompt: "What is wrong?", minLength: 1, maxLength: 8_000 }) }),
  stop: choice({ label: "Stop. Keep the work in the checkout" }),
});

/** One fixed path, so an agent's permission can name it. */
const SHOT_PATH = path.join(DATA, "shot.sh");
/** Saves one Rex block as <name>.png and <name>.txt. Cells the program does not paint take the page colour, so glass shows as pink. */
const SHOT = `#!/bin/bash
# shot.sh <run id> <rex block> <picture name> [page colour] [saved picture to put below it]
set -e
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

function gitOk(args: string[]) {
  const r = runSync("git", args);
  if (!r.ok) fail(`git ${args[0]} failed: ${(r.stderr || r.stdout).trim()}`);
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
const themePictures = (ctx: Ctx, since: number) =>
  fs.existsSync(pictureDir(ctx))
    ? fs.readdirSync(pictureDir(ctx)).filter((f) => /^zed-.+\.png$/.test(f) && missingPictures(ctx, [f.slice(0, -4)], since).length === 0)
    : [];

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

/** Words that admit a thing was not checked. */
const UNTRIED = /\b(?:not|never|nobody|\w+n't)\s+(?:\w+\s+){0,3}?(?:tried|tested|seen|checked|verified|reproduced|opened|looked)\b|\b(?:untested|untried|unverified|unchecked)\b|\b(?:could not|couldn't|cannot|can't|did not|didn't|unable to)\s+(?:\w+\s+)?(?:test|try|check|verify|open|reproduce|show)\b/i;

const saved = (ctx: Ctx, step: string) => path.join(sliceDir(ctx), `${step}.json`);
const save = (ctx: Ctx, step: string, value: unknown) => fs.writeFileSync(saved(ctx, step), JSON.stringify(value, null, 2));

/** A slice's instructions, with what the earlier steps found on a real screen. */
function briefOf(slice: Slice, ctx: Ctx) {
  return [
    ...slice.brief,
    ...(slice.needs ?? []).flatMap((step) => ["", `What \`${step}\` found, its pictures are in ${pictureDir(ctx)}:`, fs.readFileSync(saved(ctx, step), "utf8")]),
  ];
}

const rexRules = (ctx: Ctx, session: string) => [
  "# Windows",
  `- Make one Rex session, \`rex session new ${session} -c /tmp\`, and open every window there with \`-s ${session} --focus=false --keep-open\`. Open nothing in any other session: that is where Sab works.`,
  "- At most 4 windows at once, and close each when you are done with it. Reuse a window instead of opening another. At the end, `rex session kill " + session + "`, also when something failed.",
  "- Drive them with `rex send-key`, `rex send` and `rex capture`. Never use Ghostty or tmux.",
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
  if (fs.existsSync(report)) {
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
    const take = (line: string) => {
      if (!line.includes('"type":"result"') && !line.includes('"type":"assistant"')) return;
      try {
        const event = JSON.parse(line) as Dict;
        if (event.type === "result") result = event;
        const content = isRecord(event.message) ? event.message.content : undefined;
        if (event.type !== "assistant" || !Array.isArray(content)) return;
        for (const part of content) if (isRecord(part) && part.type === "text" && nonEmpty(part.text)) hub.say(part.text);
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
      const ok = code === 0 && result?.is_error !== true && text.trim() !== "";
      if (ok) fs.writeFileSync(report, text);
      hub.end(ok);
      resolve({ id: slice.id, ok, report: ok ? text : `stopped early (exit ${code}). ${text || errors}` });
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
        if (continued(ctx)) {
          const lost = ["prove", "reproduce", "compare"].filter((step) => !fs.existsSync(saved(ctx, step)));
          if (lost.length) fail(`cannot continue, nothing saved from: ${lost.join(", ")}`);
        } else {
          const dirty = gitOk(["status", "--porcelain"]);
          if (dirty) fail(`the checkout must be clean before several agents write in it:\n${dirty}`);
          gitOk(["pull", "--ff-only", "origin", "main"]);
        }
        fs.mkdirSync(pictureDir(ctx), { recursive: true });
        fs.writeFileSync(SHOT_PATH, SHOT, { mode: 0o755 });
        const briefings: Record<string, string> = {};
        for (const s of SLICES) {
          const r = runSync("gortex", ["--no-progress", "--loading-wait", "120s", "context", "-t", s.graph, "--index", process.cwd(), "-n", "14", "--token-budget", "5000"]);
          if (!r.ok) fail(`gortex gave no briefing for ${s.id}: ${(r.stderr || r.stdout).slice(-600)}`);
          briefings[s.id] = r.stdout.slice(0, 28_000);
        }
        const nonce = `heron-${randomUUID().slice(0, 8)}`;
        return { route: continued(ctx) ? "write" : "prove", briefings, nonce, baseHead: gitOk(["rev-parse", "HEAD"]) };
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
          "A route worked only if the agent that was already running received the message and its answer ended with that word. Say when it arrived: during the work, or only after the turn ended. If a route fails, try a second way before you give up on it, and give the exact error.",
          "End every session you started.",
          "",
          ...rexRules(ctx, "round3-prove"),
          "",
          ...MODELS,
        ].join("\n");
      },
      expectedOutput:
        '{ "routes": [{ "route": "subagent | acpx-peer | session-peer", "worked": true, "arrived": "during the work", "how": "exact commands or tool calls", "reply": "the answer, word for word", "transcript": "/full/path/to/the/receiving/agent.jsonl", "error": "" }] }',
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
          return { route: name, worked: r.worked, arrived: String(r.arrived ?? ""), how: r.how, reply: String(r.reply ?? ""), error: String(r.error ?? "") };
        });
        save(ctx, "prove", routes);
        return { route: routes.some((r) => r.worked) ? "reproduce" : "stopped", routes };
      },
    }),

    reproduce: agent({
      agent: "claude",
      model: "opus",
      allowedTools: ["Read", "Grep", "Glob", "Bash(rg:*)", "Bash(ls:*)", "Bash(sleep:*)", "Bash(rex:*)", `Bash(${SHOT_PATH}:*)`],
      timeoutMs: 45 * 60_000,
      prompt: (ctx) =>
        [
          "Make these bugs happen in the installed Grok fork, and write down the exact keys that do it. Other agents fix them from your notes. Do not edit files, and do not start or stop workflow runs.",
          `Open it with \`${GB} claude\`, \`${GB} pi\`, \`${GB} fork\` or \`${GB} acpx\`.`,
          "",
          "- `folder`: in `gb claude`, with the session sidebar open (F6), a whole project folder, with the open chat in it, vanished while a subagent ran. Try at least four different ways: a subagent running, one finishing, a second chat in another folder, switching away and back.",
          "- `times`: an old chat previewed in the sidebar shows the time it was loaded instead of when it was written. Compare with the times in its saved file.",
          "- `gg`: in a transcript opened from `gb acpx` and from `/traces`, `gg` does nothing although Home works. Try with Vim mode on and off.",
          "- `worked`: in `gb fork`, wake a finished subagent with a message. \"Worked for…\" appears twice.",
          "- `model`: `/model` in `gb pi` fails with \"Method not found\".",
          "- `lost`: in `gb fork`, send a message while the main agent is busy with a subagent. It showed up nowhere. Try at least four times, with the queue panel open and closed.",
          "- `hub`: in `gb acpx`, open a step's agent: what do `v` and `Tab` do? On a running step, what does `m` do? If no step is running, read the code and say so.",
          "",
          "For each, save a picture named `before-<id>`. If it does not happen, say everything you tried. Do not guess at a cause: say what you saw.",
          "",
          ...rexRules(ctx, "round3-reproduce"),
          "",
          ...MODELS,
        ].join("\n"),
      expectedOutput: '{ "bugs": [{ "id": "folder", "happened": true, "keys": "exact steps", "saw": "what was on the screen", "tried": "everything tried" }] }',
      validate: (o, ctx) => {
        if (!isRecord(o) || !Array.isArray(o.bugs)) fail("submit { bugs }");
        const ids = ["folder", "times", "gg", "worked", "model", "lost", "hub"];
        const bugs = ids.map((id) => {
          const b = (o.bugs as unknown[]).find((x) => isRecord(x) && x.id === id);
          if (!isRecord(b) || typeof b.happened !== "boolean" || !nonEmpty(b.saw) || !nonEmpty(b.keys)) fail(`report ${id} with happened, keys and saw`);
          if (!b.happened && !nonEmpty(b.tried)) fail(`${id} did not happen: say everything you tried`);
          return { id, happened: b.happened, keys: b.keys, saw: b.saw, tried: String(b.tried ?? "") };
        });
        const missing = missingPictures(ctx, ids.map((id) => `before-${id}`));
        if (missing.length) fail(`save these pictures: ${missing.join(", ")}`);
        save(ctx, "reproduce", bugs);
        return { bugs };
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
          "1. The session list: `before-sidebar-native`, `before-sidebar-codex`, `before-sidebar-fork`. What a row shows, how a chat loads as you move, going back.",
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
        if (!isRecord(o) || !Array.isArray(o.differences) || !o.differences.length) fail("submit { differences, notes } with at least one difference");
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
      statusDetail: `${SLICES.length} Opus agents writing at once`,
      timeoutMs: 3 * 60 * 60_000,
      run: async (ctx) => {
        const { briefings } = ctx.outputs.prefetch as { briefings: Record<string, string> };
        const updates = updateQueue(ctx);
        const parts = await Promise.all(SLICES.map((s) => writeSlice(s, briefings[s.id] ?? "", ctx, updates.publish)));
        await updates.drain();
        ctx.signal.throwIfAborted();
        if (!parts.some((p) => p.ok)) fail(`no slice finished:\n${parts.map((p) => `${p.id}: ${p.report}`).join("\n").slice(-4000)}`);
        return { parts };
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
          const seen = ctx.outputs.look as { fixes: string[]; notes: string[] };
          return [
            "A fresh reviewer used the built program and found that these do not work. Fix them all.",
            ...seen.fixes.map((f) => `- ${f}`),
            "",
            "Its smaller notes. Fix those that are quick and safe:",
            ...seen.notes.map((n) => `- ${n}`),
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
          "- Finish any part that stopped early, and anything a report says is missing.",
          "- Fix what they wrote. Do not cut a part out to make it compile.",
          check,
          "",
          ...parts.flatMap((p) => {
            const s = SLICES.find((x) => x.id === p.id);
            return [`# ${s?.title}${p.ok ? "" : " (STOPPED EARLY)"}`, "What it should do:", ...(s?.brief ?? []), "", "What its agent reported:", p.report, ""];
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
        const build = await runAsync("cargo", ["build", "--release", "--locked", "-p", "xai-grok-pager-bin", "-p", "xai-grok-traces"], ctx.signal);
        if (!build.ok) return { route: "join", buildError: compileTrouble(build.out), bombadilNotes: "", builtAt: 0 };
        const builtAt = Date.now();
        return { route: "look", buildError: "", bombadilNotes: await fuzz(ctx.signal), builtAt };
      },
    }),

    look: agent({
      agent: "claude",
      model: "opus",
      allowedTools: ["Read", "Grep", "Glob", "Bash(rg:*)", "Bash(ls:*)", "Bash(git diff:*)", "Bash(git status:*)", "Bash(sleep:*)", "Bash(rex:*)", `Bash(${SHOT_PATH}:*)`],
      timeoutMs: 90 * 60_000,
      prompt: (ctx) => {
        const join = ctx.outputs.join as { summary: string; keys: string[]; gaps: string[] };
        const env = `env GB_PAGER=${at("target/release/xai-grok-pager")} GB_GROK_ACPX_ACP=${at("target/release/grok-acpx-acp")}`;
        return [
          "Use the built Grok fork and prove, in pictures, whether each part does what Sab asked for. The last two rounds were passed by reviewers who read screen text and never looked. Do not edit files, and do not start or stop workflow runs.",
          "",
          "# What the builders say, which is not evidence",
          join.summary,
          ...join.keys.map((k) => `- ${k}`),
          ...(join.gaps.length ? ["Gaps they admit:", ...join.gaps.map((g) => `- ${g}`)] : []),
          "",
          "# The new build",
          `\`${env} ${GB} claude\`, and the same with \`pi\`, \`fork\` or \`acpx\` at the end. Start it with \`--interactive\` in \`rex window new\`.`,
          "",
          "# What was asked for, and the pictures that must exist",
          ...SLICES.flatMap((s) => [`## ${s.id}: ${s.title}`, ...s.brief, `Pictures: ${s.pictures.join(", ")}`, ""]),
          "# How to show each",
          "- steer: type to the connected agent yourself while it works, and show its answer to you. Do it with a peer and a built-in subagent in `gb claude`, and with a subagent in `gb pi` and `gb fork`.",
          "- glass: pass `#f0f` as the page colour. Every unpainted cell shows pink, so the prompt box and code blocks must be pink too. Then try a light theme.",
          `- themes: open one saved chat with headings, code, a table, a quote and an open diff. In that one window, 100 columns by 30 rows, switch with \`/theme\`. Save \`pi-best-1\` to \`pi-best-3\` first, light and dark both among them. Then, without moving the view, save \`zed-<theme name>\` for all ${ZED_THEMES} Zed themes, each beside the Pi theme nearest to it: \`shot.sh <run> <block> zed-<theme name> '#777' pi-best-2\`. Look at every pair: the Zed theme is on top. The diff must be in every picture.`,
          "- scroll: a long saved chat. `scroll-1`, `scroll-2` and `scroll-3` are three single presses of Down in a row at the bottom edge: the text moves one row each time. Then go through tables, code and folded groups, and say where it jumps, if it does.",
          `- hub: open this run, ${ctx.state.runId}, in \`gb acpx\`. Its \`write\` step has ${SLICES.length} finished agents and your own \`look\` step is running.`,
          "- parity: the same screens as the `before-` pictures. Put each beside the native one and say what still differs. For native Grok and Codex, open the chats `compare` made and send no messages. What it noted:",
          ...(JSON.parse(fs.readFileSync(saved(ctx, "compare"), "utf8")) as { notes: string[] }).notes.map((n) => `  - ${n}`),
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
          "- A part passes when the pictures show it doing what was asked. Not tried, not seen or partly working is a fail: put it in fixes. A pass or a note that says something was not checked is rejected.",
          "- Small flaws in something that works go in notes. No program is free of bugs, so do not hunt for zero.",
          "- For each picture, say what it shows, in one sentence. If a thing cannot be shown, save a picture of what happens instead and put it in fixes.",
        ].join("\n");
      },
      expectedOutput: '{ "parts": [{ "id": "steer", "pass": true, "saw": "what you did and what happened" }], "pictures": { "steer-claude-peer": "what it shows" }, "fixes": [], "notes": [] }',
      validate: (o, ctx) => {
        if (!isRecord(o) || !Array.isArray(o.parts) || !isRecord(o.pictures) || !Array.isArray(o.fixes)) fail("submit { parts, pictures, fixes, notes }");
        const { builtAt } = ctx.outputs.build_and_fuzz as { builtAt: number };
        const pictures = o.pictures as Dict;
        const missing = missingPictures(ctx, PICTURES, builtAt);
        if (missing.length) fail(`these pictures of the new build are missing or older than it: ${missing.join(", ")}`);
        const untold = PICTURES.filter((p) => !nonEmpty(pictures[p]));
        if (untold.length) fail(`open these and say what they show: ${untold.join(", ")}`);
        const themes = themePictures(ctx, builtAt).length;
        const unpaired = themePictures(ctx, builtAt).filter((f) => !besidePi(ctx, f.slice(0, -4)));
        if (unpaired.length) fail(`these are not beside a pi-best picture of the same screen: ${unpaired.join(", ")}`);
        if (themes < ZED_THEMES) fail(`only ${themes} of ${ZED_THEMES} Zed themes have a zed-<name> picture of this build`);
        const parts = SLICES.map((s) => {
          const p = (o.parts as unknown[]).find((x) => isRecord(x) && x.id === s.id);
          if (!isRecord(p) || typeof p.pass !== "boolean" || !nonEmpty(p.saw)) fail(`judge ${s.id} with pass and saw`);
          return { id: s.id, title: s.title, pass: p.pass, saw: p.saw };
        });
        const fixes = strings(o.fixes);
        const failed = parts.filter((p) => !p.pass);
        const claims = [...parts.filter((p) => p.pass).map((p) => `${p.id}: ${p.saw}`), ...strings(o.notes)];
        const untried = claims.filter((c) => UNTRIED.test(c));
        if (untried.length) {
          fail(`these say something was not checked. Check it, or fail that part and put it in fixes. If you did check it, say what you saw:\n${untried.join("\n")}`);
        }
        if (failed.length && !fixes.length) fail(`say in fixes what is wrong with: ${failed.map((p) => p.id).join(", ")}`);
        if (fixes.length && !failed.length) fail("fixes is not empty, so at least one part did not pass");
        const route = fixes.length && !visited(ctx).includes("look") ? "join" : "gate";
        const result = { route, parts, pictures: Object.fromEntries(PICTURES.map((p) => [p, String(pictures[p])])), fixes, notes: strings(o.notes), pictureDir: pictureDir(ctx) };
        save(ctx, "look", result);
        return result;
      },
    }),

    gate: humanDecision({
      audience: "operator",
      choices: gateChoices,
      request: ({ outputs }) => {
        const seen = outputs.look as { parts: { title: string; pass: boolean; saw: string }[]; fixes: string[]; pictureDir: string };
        const passed = seen.parts.filter((p) => p.pass).length;
        return {
          title: "Round 3: land it, or fix it first?",
          subject: seen,
          presentation: {
            schema: "pi-workflows.decision-presentation.v1",
            summary: `${passed} of ${seen.parts.length} parts passed. Nothing is on main or installed yet.`,
            blocks: [
              { kind: "section", title: "Parts" },
              { kind: "bullets", items: seen.parts.map((p) => `${p.pass ? "Pass" : "FAIL"}: ${p.title}`) },
              ...(seen.fixes.length ? [{ kind: "section" as const, title: "Still wrong" }, { kind: "bullets" as const, items: seen.fixes.map((f) => f.slice(0, 400)) }] : []),
              { kind: "section", title: "Before you answer" },
              { kind: "paragraph", text: `Open the pictures in ${seen.pictureDir}. Glass in a real see-through Rex window has to be seen by eye: pictures only show which cells are unpainted.` },
            ],
          },
        };
      },
    }),

    stopped: action({
      effect: idempotentEffect("fork-round-3.stopped"),
      statusDetail: "Stopped. Nothing was committed or installed",
      run: (ctx) => ({ installed: false, prove: ctx.outputs.prove ?? null, look: ctx.outputs.look ?? null }),
    }),

    land: action({
      effect: manualEffect("git.commit-push"),
      statusDetail: "Commit and push main",
      timeoutMs: 30 * 60_000,
      run: async (ctx) => {
        gitOk(["add", "-A", "--", "crates", "scripts/themes", "docs/custom/THEMES.md", ":(exclude,glob)**/*.snap.new"]);
        const files = gitOk(["diff", "--cached", "--name-only"]);
        if (!files) fail("nothing to commit");
        gitOk([
          "commit",
          "-m",
          "feat(pager): steer connected agents, full glass, richer Zed themes, smooth scrolling, sidebar and chat fixes",
          "-m",
          "Written by the fork-round-3 workflow: messaging proven first, eight Opus agents at once, one build, pictures of every part, and a person's yes.",
          "-m",
          "Co-authored-by: claude-code opus-5.6",
        ]);
        gitOk(["fetch", "origin", "main"]);
        if (!runSync("git", ["merge-base", "--is-ancestor", "origin/main", "HEAD"]).ok) {
          gitOk(["rebase", "--autostash", "origin/main"]);
          await waitCargoFree(ctx.signal);
          const check = await runAsync("cargo", ["check", "--locked", "-p", "xai-grok-pager", "-p", "xai-grok-pager-bin"], ctx.signal);
          if (!check.ok) fail(`committed here but not pushed: it does not compile on top of the newest main.\n${compileTrouble(check.out)}`);
        }
        gitOk(["push", "origin", "HEAD:main"]);
        return { commit: gitOk(["rev-parse", "HEAD"]), files: files.split("\n") };
      },
    }),

    install: action({
      effect: manualEffect("fork.install"),
      statusDetail: "Install on both Macs",
      timeoutMs: 60 * 60_000,
      run: async (ctx) => {
        await waitCargoFree(ctx.signal);
        const r = await runAsync("zsh", ["scripts/install-fork.sh"], ctx.signal);
        if (!r.ok) fail(`main was pushed, but install failed:\n${r.out.slice(-4000)}`);
        const seen = ctx.outputs.look as { fixes: string[]; notes: string[] };
        return { installed: true, land: ctx.outputs.land, stillWrong: seen.fixes, notes: seen.notes };
      },
    }),
  },
  edges: [
    { from: "prefetch", switch: { on: "$.route", cases: { prove: "prove", write: "write" } } },
    { from: "prove", switch: { on: "$.route", cases: { reproduce: "reproduce", stopped: "stopped" } } },
    { from: "reproduce", to: "compare" },
    { from: "compare", to: "write" },
    { from: "write", to: "join" },
    { from: "join", to: "build_and_fuzz" },
    { from: "build_and_fuzz", switch: { on: "$.route", cases: { join: "join", look: "look" } } },
    { from: "look", switch: { on: "$.route", cases: { join: "join", gate: "gate" } } },
    humanDecisionEdge({ from: "gate", choices: gateChoices, cases: { land: "land", fix: "join", stop: "stopped" } }),
    { from: "land", to: "install" },
  ],
});
