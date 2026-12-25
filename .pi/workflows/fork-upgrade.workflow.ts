// Bring the Grok fork up to native Grok and Codex: themes and glass, line-by-line chat, session sidebar, subagent chat. Four Opus agents write at once in this checkout.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import {
  action,
  agent,
  defineWorkflow,
  idempotentEffect,
  manualEffect,
  type WorkflowNodeContext,
} from "@osolmaz/pi-workflows";

/**
 *   prefetch        clean tree, latest main, one Gortex briefing per slice
 *   write           four Opus agents edit this checkout at the same time; none of them compiles
 *   join            one Opus makes the four parts compile and work together
 *   build_and_fuzz  one release build (only a failed build goes back to join), then 25s of Bombadil as notes
 *   review          fresh Opus uses the built program beside native Grok and Codex; one round of fixes at most
 *   land, install   push main, install on both Macs
 *
 * The pager's test suite is never compiled or run here.
 */

type Dict = Record<string, unknown>;
type Ctx = WorkflowNodeContext;

const DATA = path.join(homedir(), ".pi/agent/workflows/fork-upgrade");
const SPEC = "tests/bombadil/grok-acpx.spec.ts";
const PAGER = "crates/codegen/xai-grok-pager/src";
const THEME = "crates/codegen/xai-grok-pager-render/src/theme";
const SHIP_BAR =
  "Only these go in fixes: it crashes, it loses someone's work, a basic job that worked before is now impossible, or one of the four parts does not work at all. Everything else ships and goes in notes. No program is free of bugs, so do not look for zero.";

type Slice = { id: string; title: string; graph: string; brief: string[] };
const SLICES: Slice[] = [
  {
    id: "themes",
    title: "More Zed themes, richer Zed colours, a shorter Pi list, and glass",
    graph: "theme registration, ThemeKind, Pi theme picker list, theme cache current palette, background painting, ui settings",
    brief: [
      'Sab: "There are way too many pi themes ... bring in some more Zed themes and do a pass on zed themes to ensure they are getting similar coverage as the best pi themes are getting. But importantly, I want to experiment with getting a glass or transparent background with my grok fork ontop of it"',
      `- Zed ports are generated: edit scripts/themes/zed_port.py, then run it as \`python3 scripts/themes/zed_port.py ${DATA}/zed .\`. Never edit zed_ports.rs by hand. Every Zed source theme is under ${DATA}/zed. Keep docs/custom/THEMES.md in step.`,
      `- Coverage: the ports repeat a few colours. In Kanso Mist five backgrounds are identical and headings 1 to 4 match. ${THEME}/pi/map.rs derives in-between shades (shift_luminance, blend) for what a theme leaves out. Do the same in the script for every port: where the source repeats or omits a value, derive a distinct one from the theme's own colours. Keep colours the source does set apart. Text must stay readable: keep the contrast rules the script's comments describe, and make the script fail when one is broken.`,
      "- Add 12 to 16 new ports, dark and light, chosen to look different from each other and from the 22 there now. Prefer Nord, Rosé Pine, Catppuccin, Nightfox, Tokyo Night, Serendipity, Vercel, V0, 0x96f, and themes built for glass or blur. For a blurred or translucent source, use an opaque base colour and leave see-through to the glass switch.",
      "- Pi themes: the picker lists about 100. Show a curated set of the best 20 or so, varied, and put the rest behind one 'All Pi themes' row or the picker's search. Delete none; `/theme <name>` must still find every one, and a hidden theme that is in use still shows.",
      "- Glass: a setting, `[ui] glass`, off by default, in the settings window and as a `/glass` command that toggles it live and saves it. It works with every theme: page backgrounds become Color::Reset so the terminal's own transparency shows through, while text, accents, code blocks, the band behind your messages, selections and popups keep the theme's colours, so they stay readable. Apply it in one place, where the current palette is handed out, not at each drawing site. Code that needs a real background colour for contrast or blending must still get the theme's original one.",
    ],
  },
  {
    id: "lines",
    title: "Move, select and copy by line in the chat",
    graph: "scrollback pane keyboard navigation, entry selection, text selection copy, scroll viewport by rows, scrollback key hints",
    brief: [
      'Sab: "Codex has EXACTLY what I want for Grok fork --> linewise navigation, as well as linewise copy, NOT block navigation and only in a separate message popup viewer is it linewise" and "in codex it is smooth scrolling viewport, grok it is jarring".',
      `- Codex is open source and in Rust. Its version is ${DATA}/codex/codex-rs/tui/src/transcript_view/select_mode.rs, with select_mode/ and selection.rs beside it. Read it for behaviour, and write ours on the fork's own scrollback types.`,
      "- When the chat has the keyboard, there is a cursor on a line of the visible, wrapped text. Up/Down and j/k move it one line. The view scrolls one row at a time, only when the cursor reaches the edge, and never jumps to a block. Page, half-page, top and bottom keys move the cursor too.",
      "- `v` or Shift+Up/Down starts a selection that grows by line, `o` swaps its ends, `y` copies what is selected, `Y` copies whole lines, Enter with a selection copies it and returns to the latest message, Esc clears the selection first and leaves second. Copied text is the real text: wrapped lines are joined, and no borders, bullets or padding are added.",
      "- Enter with no selection does what Enter does today for the block under the cursor: open a tool call, a message, or a subagent. Keep fold and unfold, search, links, mouse selection, and the jumps between turns working from the cursor's line.",
      "- Line by line is the default. A setting, 'Transcript navigation: Lines / Blocks', brings the old way back. The footer shows the keys that work right now.",
      `- Start in ${PAGER}/scrollback/ (scrollback_pane.rs, text_selection.rs, state/nav.rs, state/selection.rs). New code goes in a new file there. This part adds no global key.`,
    ],
  },
  {
    id: "sidebar",
    title: "A slim session list on the left",
    graph: "dashboard rows state, session list grouping by project, switch active agent, dashboard preview, agent view layout split, session replay load",
    brief: [
      'Sab: "note its sidebar, as you navigate those sessiosn to the left they mostly load, so having numerous at a time and switching becomes really simple rather that the current grok agents dashboard which is a full on whole screen and is so much space for what really could be compact".',
      `- Native Grok has it too. Its dashboard guide is ${DATA}/native/23-dashboard.md. Codex's is in ${DATA}/codex/codex-rs/tui/src (app/conversation_workspace.rs, app/agents_overview_selection.rs).`,
      "- A column on the left, about 32 wide, with the chat beside it. First row '+ New Agent', then sessions grouped by project, one line each: a status mark, the name cut to fit, and its age at the right. The open session is highlighted. Running, waiting for you, and idle look different.",
      "- Moving up and down loads that session's chat beside the list after a short pause, so holding a key does not load every one on the way. Loading never blocks the keyboard. Enter puts the keyboard in that chat, and Esc in the list goes back to the chat you came from. Text typed but not sent in any session is kept.",
      "- One new global key opens and focuses it, pressed again it closes. Pick one that is free in src/actions/defaults.rs and in ~/.config/rex/bindings. It is remembered between starts. On a terminal too narrow for both, focus shows the list alone.",
      "- Mouse: click a row to open it, wheel to scroll the list.",
      `- Reuse the dashboard's rows and state (${PAGER}/views/dashboard/) and its way of attaching a session. Put the view in a new file. The full-screen dashboard and the F3 panel stay as they are.`,
    ],
  },
  {
    id: "subagents",
    title: "Open a subagent, chat with it and steer it",
    graph: "subagent fullscreen takeover, ComposerRoute child session, SendChildPrompt effect, claude subagents bridge, send_subagent_message, queued prompts",
    brief: [
      'Sab: "grok now offers a subagent chat and steering now for you, they also provide the main parent model with more robust subagent tools so they are not fire and forget".',
      `- Native Grok's rules are in ${DATA}/native/16-subagents.md, from 'Sending messages to subagents' and from the part on the subagent view's composer.`,
      `- What exists: ${PAGER}/app/agent_view/role.rs decides whether a subagent's view has a composer. Pi subagents have one (ChildSession, Effect::SendChildPrompt). Every other kind is Hidden. ${PAGER}/acp/claude_subagents.rs says claude-agent-acp 0.76.0 refuses session/prompt to a child. Check the version installed now (find it from \`which claude-agent-acp\` and read its source) before you rely on that.`,
      "- In a subagent's view: a composer; Enter queues the message for after its current turn, or steers when [ui].follow_up_behavior is steer; the send-now key steers. Waiting messages are listed above the composer with who sent them. A refused message shows a row saying why, and the text is kept.",
      "- For Claude subagents, use whatever route the installed adapter really offers. If it offers none, do not fake one: show one line in the subagent's view saying this agent cannot take messages, and say so in your report with what the adapter would need.",
      "- For Grok's own agent, make the parent model's messaging tool (active_agent_messages) available in the fork if everything it needs is here, and say so if it is not.",
      "- Reaching a subagent must not need scrolling up to it: the 'subagent still running' line above the composer, and the count in the header, open the running subagent, or a short list when there are several. Clicking them works too. This part adds no global key.",
    ],
  },
];

const isRecord = (v: unknown): v is Dict => typeof v === "object" && v !== null && !Array.isArray(v);
const nonEmpty = (v: unknown): v is string => typeof v === "string" && v.trim() !== "";
const strings = (v: unknown) => (Array.isArray(v) ? v.map(String).filter((s) => s.trim() !== "") : []);
const at = (rel: string) => path.join(process.cwd(), rel);
const sliceDir = (ctx: Ctx) => path.join(DATA, "runs", ctx.state.runId);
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

/** One Opus agent writing one slice in this checkout. Its full log is <id>.jsonl and its report is <id>.md. */
async function writeSlice(slice: Slice, briefing: string, dir: string, signal: AbortSignal) {
  const report = path.join(dir, `${slice.id}.md`);
  if (fs.existsSync(report)) return { id: slice.id, ok: true, report: fs.readFileSync(report, "utf8") };
  const prompt = [
    `Write one part of an upgrade to the Grok fork, a Rust ratatui program, in this checkout: ${slice.title}.`,
    "",
    ...slice.brief,
    "",
    "# Three other agents are writing in this same checkout right now",
    ...SLICES.filter((s) => s.id !== slice.id).map((s) => `- ${s.title}`),
    "Leave their work alone, and never undo a change you did not make. In a file you share with them, read the lines again just before you edit, and keep each edit small. Put your own code in new files where that fits.",
    "",
    "# How to work",
    "- Edit the files directly. Finish the whole part, wired in, with nothing left as a stub.",
    "- Do not compile, and do not write or repair tests: another agent compiles all four parts together after you. So check each name, type and import against the source as you write.",
    "- Do not run git commands that change anything.",
    '- `gortex` is running for this repo: `gortex context -t "..." --index .` finds code by task. `rg` finds text.',
    "- Never put a person's name in code or comments.",
    "",
    "# Where to start, from Gortex",
    briefing,
    "",
    "End with a report: what works now, which keys and settings you added, which files you changed that others share, and what you left out and why.",
  ].join("\n");
  fs.writeFileSync(path.join(dir, `${slice.id}.prompt.md`), prompt);
  const env = { ...process.env };
  delete env.CLAUDECODE;
  const allowed = [
    "Read", "Edit", "Write", "Grep", "Glob",
    "Bash(rg:*)", "Bash(ls:*)", "Bash(which:*)", "Bash(gortex:*)",
    "Bash(git diff:*)", "Bash(git status:*)", "Bash(git log:*)",
    ...(slice.id === "themes" ? ["Bash(python3 scripts/themes/zed_port.py:*)"] : []),
  ];
  const denied = [
    "Agent", "Bash(cargo:*)", "Bash(rm:*)",
    "Bash(git commit:*)", "Bash(git push:*)", "Bash(git stash:*)", "Bash(git checkout:*)",
    "Bash(git restore:*)", "Bash(git reset:*)", "Bash(git clean:*)",
  ];
  const args = [
    "-p", "--model", "opus", "--output-format", "stream-json", "--verbose", "--strict-mcp-config",
    "--add-dir", DATA,
    "--allowedTools", allowed.join(","),
    "--disallowedTools", denied.join(","),
  ];
  const log = fs.createWriteStream(path.join(dir, `${slice.id}.jsonl`), { flags: "a" });
  return new Promise<{ id: string; ok: boolean; report: string }>((resolve) => {
    const child = spawn("claude", args, { cwd: process.cwd(), env, signal, stdio: ["pipe", "pipe", "pipe"] });
    let tail = "";
    let errors = "";
    let result: Dict | undefined;
    const take = (line: string) => {
      if (!line.includes('"type":"result"')) return;
      try {
        const event = JSON.parse(line) as Dict;
        if (event.type === "result") result = event;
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
    child.on("error", (err) => resolve({ id: slice.id, ok: false, report: String(err) }));
    child.on("close", (code) => {
      take(tail);
      log.end();
      const text = String(result?.result ?? "");
      const ok = code === 0 && result?.is_error !== true && text.trim() !== "";
      if (ok) fs.writeFileSync(report, text);
      resolve({ id: slice.id, ok, report: ok ? text : `stopped early (exit ${code}). ${text || errors}` });
    });
    child.stdin.on("error", () => {});
    child.stdin.end(prompt);
  });
}

/** Bombadil presses keys in the built program for 25 seconds, in a throwaway home. What it finds is a note for the reviewer. */
async function fuzz(signal: AbortSignal) {
  const root = fs.mkdtempSync("/tmp/bombadil-fork-upgrade-");
  try {
    const demo = path.join(root, "repos/demo");
    fs.mkdirSync(demo, { recursive: true });
    const start = `cd ${demo} && exec env -u PAGER HOME=${root} ${at("target/release/xai-grok-pager")} --agent-cmd ${at("target/release/grok-acpx-acp")}`;
    const spec = fs.existsSync(at(SPEC)) ? ["--specification", at(SPEC)] : [];
    const limits = ["--exit-on-violation", "--columns", "100", "--rows", "32", "--time-limit-fuzz", "25s", "--time-limit-run", "8s"];
    const r = await runAsync("bombadil", ["terminal", "fuzz", ...spec, ...limits, "--output-path", path.join(root, "fuzz.bin"), "--", "sh", "-c", start], signal);
    if (r.ok) return "Bombadil found nothing.";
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
  name: "fork-upgrade",
  title: "Grok fork · themes and glass, lines, sidebar, subagents",
  startAt: "prefetch",
  maxSteps: 40,
  nodes: {
    prefetch: action({
      effect: idempotentEffect("fork-upgrade.prefetch"),
      statusDetail: "Clean tree, latest main, Gortex briefings",
      timeoutMs: 10 * 60_000,
      run: (ctx) => {
        const dirty = gitOk(["status", "--porcelain"]);
        if (dirty) fail(`the checkout must be clean before four agents write in it:\n${dirty}`);
        gitOk(["pull", "--ff-only", "origin", "main"]);
        fs.mkdirSync(sliceDir(ctx), { recursive: true });
        const briefings: Record<string, string> = {};
        for (const s of SLICES) {
          const r = runSync("gortex", ["--no-progress", "--loading-wait", "120s", "context", "-t", s.graph, "--index", process.cwd(), "-n", "14", "--token-budget", "5000"]);
          if (!r.ok) fail(`gortex gave no briefing for ${s.id}: ${(r.stderr || r.stdout).slice(-600)}`);
          briefings[s.id] = r.stdout.slice(0, 28_000);
        }
        return { briefings, baseHead: gitOk(["rev-parse", "HEAD"]) };
      },
    }),

    write: action({
      effect: idempotentEffect("fork-upgrade.write"),
      statusDetail: "Four Opus agents writing at once",
      timeoutMs: null,
      run: async (ctx) => {
        const { briefings } = ctx.outputs.prefetch as { briefings: Record<string, string> };
        const parts = await Promise.all(SLICES.map((s) => writeSlice(s, briefings[s.id] ?? "", sliceDir(ctx), ctx.signal)));
        ctx.signal.throwIfAborted();
        if (!parts.some((p) => p.ok)) fail(`no slice finished:\n${parts.map((p) => `${p.id}: ${p.report}`).join("\n").slice(-4000)}`);
        return { parts };
      },
    }),

    join: agent({
      agent: "claude",
      model: "opus",
      session: "work",
      allowedTools: [
        "Read", "Edit", "Write", "Grep", "Glob",
        "Bash(rg:*)", "Bash(gortex:*)", "Bash(cargo check:*)", "Bash(python3 scripts/themes/zed_port.py:*)",
        "Bash(git diff:*)", "Bash(git status:*)",
      ],
      timeoutMs: null,
      prompt: (ctx) => {
        const check =
          "Verify with `cargo check -p xai-grok-pager -p xai-grok-pager-bin`. Fix everything you can see before each compile, so there are few. Do not compile, run, write or repair tests, do not run a release build, and do not commit.";
        const prev = lastOf(ctx, "build_and_fuzz", "review");
        if (prev === "build_and_fuzz") {
          return ["The release build failed. Fix every compiler error.", check, "", "# Compiler errors", String((ctx.outputs.build_and_fuzz as Dict).buildError ?? "")].join("\n");
        }
        if (prev === "review") {
          const rev = ctx.outputs.review as { fixes: string[]; notes: string[] };
          return [
            "A fresh reviewer used the built program and found these blockers. Fix them all. There is one more review after this.",
            ...rev.fixes.map((f) => `- ${f}`),
            "",
            "Its smaller notes. Fix only those that are quick and safe:",
            ...rev.notes.map((n) => `- ${n}`),
            "",
            check,
          ].join("\n");
        }
        const { parts } = ctx.outputs.write as { parts: { id: string; ok: boolean; report: string }[] };
        return [
          "Four agents wrote four parts of an upgrade to the Grok fork in this checkout at the same time. Nothing has been compiled. Make them compile and work together as one program.",
          "- `git status` and `git diff` show everything they changed.",
          "- Look for keys used twice, two parts changing the same function, settings missing from the settings window, and footers that show the wrong keys.",
          "- Finish any part that stopped early.",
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
      effect: idempotentEffect("fork-upgrade.build-and-fuzz"),
      statusDetail: "Release build, then 25s of Bombadil",
      timeoutMs: 60 * 60_000,
      run: async (ctx) => {
        await waitCargoFree(ctx.signal);
        const build = await runAsync("cargo", ["build", "--release", "--locked", "-p", "xai-grok-pager-bin", "-p", "xai-grok-traces"], ctx.signal);
        if (!build.ok) return { route: "join", buildError: compileTrouble(build.out), bombadilNotes: "" };
        return { route: "review", buildError: "", bombadilNotes: await fuzz(ctx.signal) };
      },
    }),

    review: agent({
      agent: "claude",
      model: "opus",
      allowedTools: ["Read", "Grep", "Bash(git diff:*)", "Bash(git status:*)", "Bash(rex:*)", "Bash(sleep:*)"],
      timeoutMs: 45 * 60_000,
      prompt: (ctx) => {
        const join = ctx.outputs.join as { summary: string; keys: string[]; gaps: string[] };
        const env = `env GB_PAGER=${at("target/release/xai-grok-pager")} GB_GROK_ACPX_ACP=${at("target/release/grok-acpx-acp")}`;
        return [
          "Use the built Grok fork and judge four new parts on the screen. Do not edit files, and do not start or stop workflow runs.",
          "",
          "# What was built",
          join.summary,
          ...join.keys.map((k) => `- ${k}`),
          ...(join.gaps.length ? ["Known gaps:", ...join.gaps.map((g) => `- ${g}`)] : []),
          "",
          "# What was asked for",
          ...SLICES.flatMap((s) => [`## ${s.title}`, ...s.brief]),
          "",
          "# How to look",
          "Open every window with `--focus=false`, in a Rex session from `rex ls`, and close it when you are done. Use `rex send-key`, `rex send` and `rex capture`.",
          `- The new build: \`rex window new fork-upgrade-review -s <session> --focus=false --keep-open -c /tmp --interactive -- ${env} ${homedir()}/.grok-hub/scripts/hub/gb claude\``,
          "- Native Grok, to compare: the same command, ending in `-- ssh -t sab-air .grok/bin/grok`. Codex: `-- ssh -t sab-air .local/bin/codex`. Only look around in these. Send them no messages and change no settings.",
          "- In the new build you may send short messages, such as asking for a 40-line list, or for one subagent that counts the files in /tmp. Send nothing in a session that was there before you.",
          "",
          "# Try",
          "1. Themes: switch between four Zed themes, two of them new. Turn glass on and off in two of them. Put the theme and glass back as they were.",
          "2. Lines: move by line through a long answer, check the view scrolls a row at a time, select three lines and copy them.",
          "3. Sidebar: open it, move through several sessions, check the chat beside it follows, and go back to where you were.",
          "4. Subagents: open a running one without scrolling to it, and try to send it a message.",
          "5. Normal chat, `/theme` and the dashboard still work.",
          "",
          "# Bombadil's 25 seconds of random keys. You decide whether any of it is a real bug",
          String((ctx.outputs.build_and_fuzz as Dict).bombadilNotes ?? ""),
          "",
          "# When it ships",
          SHIP_BAR,
          visited(ctx).includes("review")
            ? "This is the last review. Anything in fixes stops the run, and nothing is installed."
            : "There is one round of fixes after this, then a last review.",
        ].join("\n");
      },
      expectedOutput:
        '{ "seen": { "themes": "what you saw", "lines": "...", "sidebar": "...", "subagents": "..." }, "capturedScreen": "text from rex capture", "fixes": [], "notes": [] }',
      validate: (o, ctx) => {
        if (!isRecord(o) || !isRecord(o.seen) || !Array.isArray(o.fixes)) fail("submit { seen, capturedScreen, fixes, notes }");
        const seen = o.seen as Dict;
        const missing = SLICES.filter((s) => !nonEmpty(seen[s.id])).map((s) => s.id);
        if (missing.length) fail(`say what you saw on the screen for: ${missing.join(", ")}`);
        const capturedScreen = String(o.capturedScreen ?? "").trim();
        if (capturedScreen.length < 40) fail("include real text from rex capture in capturedScreen");
        const fixes = strings(o.fixes);
        const route = fixes.length === 0 ? "land" : visited(ctx).includes("review") ? "stopped" : "join";
        return { route, seen, capturedScreen, fixes, notes: strings(o.notes) };
      },
    }),

    stopped: action({
      effect: idempotentEffect("fork-upgrade.stopped"),
      statusDetail: "The last review still found a blocker",
      run: (ctx) => ({ installed: false, why: "The work is in the checkout, not committed.", review: ctx.outputs.review }),
    }),

    land: action({
      effect: manualEffect("git.commit-push"),
      statusDetail: "Commit and push main",
      timeoutMs: 5 * 60_000,
      run: () => {
        gitOk(["add", "-A", "--", "crates", "scripts/themes", "docs/custom/THEMES.md", ":(exclude,glob)**/*.snap.new"]);
        const files = gitOk(["diff", "--cached", "--name-only"]);
        if (!files) fail("nothing to commit");
        gitOk([
          "commit",
          "-m",
          "feat(pager): line-by-line chat, session sidebar, subagent chat, glass and more Zed themes",
          "-m",
          "Written by the fork-upgrade workflow: four Opus agents at once, one build, Bombadil and a live review.",
          "-m",
          "Co-authored-by: claude-code opus-5.6",
        ]);
        gitOk(["pull", "--rebase", "--autostash", "origin", "main"]);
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
        return {
          installed: true,
          land: ctx.outputs.land,
          gaps: (ctx.outputs.join as { gaps: string[] }).gaps,
          notes: (ctx.outputs.review as { notes: string[] }).notes,
        };
      },
    }),
  },
  edges: [
    { from: "prefetch", to: "write" },
    { from: "write", to: "join" },
    { from: "join", to: "build_and_fuzz" },
    { from: "build_and_fuzz", switch: { on: "$.route", cases: { join: "join", review: "review" } } },
    { from: "review", switch: { on: "$.route", cases: { join: "join", land: "land", stopped: "stopped" } } },
    { from: "land", to: "install" },
  ],
});
