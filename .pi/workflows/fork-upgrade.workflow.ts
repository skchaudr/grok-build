// Bring the Grok fork up to native Grok and Codex. Each round compares them on screen, then several Opus agents write at once in this checkout. Round 2: live agents inside the hub, the rough edges from round 1, and what the comparison finds.
import { spawn, spawnSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import fs from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import {
  action,
  agent,
  defineWorkflow,
  idempotentEffect,
  manualEffect,
  type WorkflowActionContext,
  type WorkflowNodeContext,
} from "@osolmaz/pi-workflows";

/**
 *   prefetch        clean tree, latest main, one Gortex briefing per slice
 *   compare         Opus uses native Grok, Codex and the installed fork side by side and lists what the fork lacks
 *   write           one Opus agent per slice, all editing this checkout at the same time; none of them compiles
 *   join            one Opus makes the parts compile and work together
 *   build_and_fuzz  one release build (only a failed build goes back to join), then 25s of Bombadil as notes
 *   review          fresh Opus uses the built program; one round of fixes at most
 *   land, install   push main, install on both Macs
 *
 * The pager's test suite is never compiled or run here.
 */

type Dict = Record<string, unknown>;
type Ctx = WorkflowNodeContext;

const DATA = path.join(homedir(), ".pi/agent/workflows/fork-upgrade");
const SPEC = "tests/bombadil/grok-acpx.spec.ts";
const PAGER = "crates/codegen/xai-grok-pager/src";
const SHIP_BAR =
  "Only these go in fixes: it crashes, it loses someone's work, a basic job that worked before is now impossible, or one of the parts does not work at all. Everything else ships and goes in notes. No program is free of bugs, so do not look for zero.";

type Slice = { id: string; title: string; graph: string; brief: string[] };
const SLICES: Slice[] = [
  {
    id: "hub",
    title: "Live agents inside the workflow hub",
    graph: "acpx modal run view step detail conversation live, ReplayRequest open_acpx, open_live_in trace view, piw mirror state updates, trace_return leave_view",
    brief: [
      'Sab, on a step that shows "session events file unavailable" while its agents work: "I just will have to juggle both apps while I am focusing on workflows, and all because the same interface and code does not need a new viewer". So the hub itself shows them.',
      "- A workflow step can start agents of its own. It now publishes one update for each: `type` is `agent-session`, `key` names the agent, and `data` is `{ schema: \"pi-workflows.agent-session.v1\", label, source: \"claude\", sessionId, cwd, transcript, status: \"running\" | \"completed\" | \"failed\", line }`. `line` is the last thing it said and `transcript` is its session file. The newest update for a key replaces the older ones. This very workflow's `write` step publishes them.",
      `- They arrive in the run view's state as \`updates\`, each with nodeId, attemptId, type, key and data. The server side is ~/repos/pi-workflows/src/server/view.ts, read only. ${PAGER}/piw/mirror.rs turns that state into what the hub reads and drops updates today. Carry them through, for finished steps too.`,
      "- In the step's detail pane, list its agents: a status mark, the label, how long since it last wrote, and its latest line, updating while it runs. The pane must not say 'session events file unavailable' for a step that has agents. For a step with neither agents nor a conversation, say in plain words that it runs code and has no conversation.",
      `- Arrow keys and the mouse pick an agent. Enter opens its full transcript in the same view Traces uses, live while it runs, with that view's own keys. Reuse open_live_in, open_claude_in and the trace view in ${PAGER}/app/dispatch/standalone_traces.rs; do not write a second transcript viewer. open_live_in only returns to a Traces list now, so make the way back work for the hub.`,
      "- Esc returns to the hub exactly as it was: same run, same step, same agent selected, graph still updating.",
      "- An `agent` step that is running now opens the same way, live, not only after it ends.",
      "- The graph's return arrow stops one row short of the box it points at (seen under `join`). Make it touch.",
    ],
  },
  {
    id: "feel",
    title: "The rough edges of the sidebar and the chat",
    graph: "session sidebar focus and footer hints, rebind_pi_session_for, last activity age ordering, follow newest reply after send, composer border colour",
    brief: [
      "A reviewer used the new session list (F6), line-by-line chat, themes and subagent view, and found these. Fix each at its cause:",
      "- Coming back from the list to a chat in the Claude build shows 'Pi could not switch to the selected session'. It is false: the message reaches the right session. dispatch/ctx.rs rebind_pi_session_for must run only for a Pi agent.",
      "- Enter in the session list must put the keyboard in that chat's composer. It goes to whichever pane the chat last used, so typed letters act as keys and are lost.",
      "- Looking at an old session in the list changes its age to 'now' and moves it up. Only a new message or real agent work may change a session's age and place, here and in the full-screen dashboard.",
      "- While the list has the keyboard, the footer shows the chat's keys. Show the list's.",
      "- Opening the list must have the open session in view, however long the groups above it are.",
      "- Sending a message while scrolled up must bring the view to the newest line and follow the reply.",
      "- The composer border is the same blue in Nord, Kanso Mist and Dracula. It must follow the theme.",
      "- In a Claude answer with a subagent in the middle, two sentences ran together ('butterfly.The subagent'). Separate pieces of text need a break between them.",
      "- The in-app shortcut list still describes the old `v` and `Y`. It must match the 'Transcript navigation' setting in use.",
      `- Start in ${PAGER}/app/session_sidebar.rs, ${PAGER}/app/dispatch/session_sidebar.rs, ${PAGER}/views/session_sidebar.rs and ${PAGER}/app/agent_view/line_mode.rs.`,
    ],
  },
  {
    id: "parity",
    title: "What native Grok and Codex still do better",
    graph: "line_nav cursor and smooth scroll, session sidebar rows, subagent composer steering queue, subagent list and status rows",
    brief: [
      'Sab: "they made a lot of improvements and since they do not ship upstream anymore, we have to eyeball it and make the changes ourselves", about the sidebar, line-by-line navigation with a smooth viewport, and subagent chat and steering.',
      `- Someone has just used all three side by side. What the fork lacks, or does worse, is listed below. Build those. Codex's source is ${DATA}/codex/codex-rs/tui/src and native Grok's guide is ${DATA}/native. Read them for behaviour, and write ours on the fork's own types.`,
    ],
  },
];

const isRecord = (v: unknown): v is Dict => typeof v === "object" && v !== null && !Array.isArray(v);
const nonEmpty = (v: unknown): v is string => typeof v === "string" && v.trim() !== "";
const strings = (v: unknown) => (Array.isArray(v) ? v.map(String).filter((s) => s.trim() !== "") : []);
const at = (rel: string) => path.join(process.cwd(), rel);
/** Input `{ "continueRun": "<run id>" }` carries on after a run that stopped: its comparison and finished slices are reused. */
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

type Difference = { area: string; theirs: string; ours: string };
type Compared = { differences: Difference[]; broken: string[]; notes: string[] };
/** A slice's instructions, with the comparison's findings added to the one that builds them. */
function briefOf(slice: Slice, ctx: Ctx) {
  if (slice.id !== "parity") return slice.brief;
  const found = JSON.parse(fs.readFileSync(path.join(sliceDir(ctx), "compare.json"), "utf8")) as Compared;
  return [
    ...slice.brief,
    ...found.differences.map((d) => `- ${d.area}: they ${d.theirs}. The fork: ${d.ours}`),
    ...(found.broken.length ? ["Broken in the fork, fix these first:", ...found.broken.map((b) => `- ${b}`)] : []),
  ];
}

const visited = (ctx: Ctx) => (ctx.state.steps as { nodeId: string }[]).map((s) => s.nodeId);
const lastOf = (ctx: Ctx, ...ids: string[]) => visited(ctx).filter((id) => ids.includes(id)).at(-1);

const compileTrouble = (out: string) => {
  const i = out.search(/^error(\[E\d+\])?:/m);
  return (i >= 0 ? out.slice(i) : out.slice(-10_000)).slice(0, 24_000);
};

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
    "End with a report: what works now, which keys and settings you added, which files you changed that others share, and what you left out and why.",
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
    "--add-dir", DATA,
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
  title: "Grok fork · live agents in the hub, rough edges, native parity",
  startAt: "prefetch",
  maxSteps: 40,
  nodes: {
    prefetch: action({
      effect: idempotentEffect("fork-upgrade.prefetch"),
      statusDetail: "Clean tree, latest main, Gortex briefings",
      timeoutMs: 10 * 60_000,
      run: (ctx) => {
        if (continued(ctx)) {
          if (!fs.existsSync(path.join(sliceDir(ctx), "compare.json"))) fail(`no comparison saved in ${sliceDir(ctx)}`);
          return { route: "write", briefings: {}, baseHead: gitOk(["rev-parse", "HEAD"]) };
        }
        const dirty = gitOk(["status", "--porcelain"]);
        if (dirty) fail(`the checkout must be clean before several agents write in it:\n${dirty}`);
        gitOk(["pull", "--ff-only", "origin", "main"]);
        fs.mkdirSync(sliceDir(ctx), { recursive: true });
        const briefings: Record<string, string> = {};
        for (const s of SLICES) {
          const r = runSync("gortex", ["--no-progress", "--loading-wait", "120s", "context", "-t", s.graph, "--index", process.cwd(), "-n", "14", "--token-budget", "5000"]);
          if (!r.ok) fail(`gortex gave no briefing for ${s.id}: ${(r.stderr || r.stdout).slice(-600)}`);
          briefings[s.id] = r.stdout.slice(0, 28_000);
        }
        return { route: "compare", briefings, baseHead: gitOk(["rev-parse", "HEAD"]) };
      },
    }),

    compare: agent({
      agent: "claude",
      model: "opus",
      allowedTools: ["Read", "Grep", "Glob", "Bash(rg:*)", "Bash(rex:*)", "Bash(sleep:*)"],
      timeoutMs: 45 * 60_000,
      prompt: () =>
        [
          "Use three terminal programs side by side: native Grok, Codex and our Grok fork. Find what the fork lacks or does worse. Do not edit files, and do not start or stop workflow runs.",
          "",
          "# Open them",
          "Make your own Rex session first, `rex session new fork-compare -c /tmp`, and open every window there with `-s fork-compare --focus=false --keep-open`. Open none in any other session. When you are done, `rex session kill fork-compare`. Use `rex send-key`, `rex send` and `rex capture`. Make the windows about the same size.",
          "- Native Grok: `rex window new cmp-native -s fork-compare --focus=false --keep-open -- ssh -t sab-air 'cd /tmp && exec .grok/bin/grok'` (use the full path under the home folder if that does not start).",
          "- Codex: the same way, with `.local/bin/codex`.",
          `- Our fork, already installed: \`rex window new cmp-fork -s fork-compare --focus=false --keep-open -c /tmp --interactive -- ${homedir()}/.grok-hub/scripts/hub/gb claude\`. \`gb pi\` and \`gb fork\` open it with Pi and with Grok's own agent.`,
          "Start a new session in each, in /tmp. There you may send short, harmless messages: a 40-line list, or one subagent that counts the files in /tmp slowly. Send nothing in a session that was there before you, and change no settings.",
          "",
          "# Compare only these",
          "1. The session list on the left (F6 in the fork): what a row shows, how a chat loads as you move, going back, narrow and wide windows.",
          "2. Moving through a long answer: by line, by page, selecting, copying, how the view scrolls, what happens while text is still arriving.",
          "3. Subagents: seeing that one runs, opening it, sending it a message, steering it, waiting messages, coming back, and what the parent model can do with it. In the fork, do this under `gb pi` and `gb fork` as well: nobody has tried messaging a subagent there yet. Claude subagents cannot take messages; that is known.",
          `Native Grok's guide is ${DATA}/native and Codex's source is ${DATA}/codex/codex-rs/tui/src. Use them to know which keys to press. Report only what you saw happen on a screen.`,
          "",
          "# What to report",
          "- differences: at most 10, the ones a person feels most first. Each says what they do and what the fork does instead. Leave out branding, colours, and differences that only look different and work as well.",
          "- broken: things in the fork that fail outright.",
          "- notes: what you could not try, and why.",
          "Already being fixed, so leave them out: the false 'Pi could not switch' message, Enter in the list not reaching the composer, looking at a session changing its age, the footer in the list, sending while scrolled up, the composer border colour, the old `v` and `Y` in the shortcut list.",
        ].join("\n"),
      expectedOutput:
        '{ "screens": { "native": "text from rex capture", "codex": "text from rex capture", "fork": "text from rex capture" }, "differences": [{ "area": "sidebar | lines | subagents", "theirs": "what native Grok or Codex does", "ours": "what the fork does" }], "broken": [], "notes": [] }',
      validate: (o) => {
        if (!isRecord(o) || !isRecord(o.screens) || !Array.isArray(o.differences)) fail("submit { screens, differences, broken, notes }");
        const screens = o.screens as Dict;
        const unseen = ["native", "codex", "fork"].filter((k) => String(screens[k] ?? "").trim().length < 80);
        if (unseen.length) fail(`open these and include real text from rex capture: ${unseen.join(", ")}`);
        const differences = o.differences.map((d) => {
          if (!isRecord(d) || !nonEmpty(d.area) || !nonEmpty(d.theirs) || !nonEmpty(d.ours)) fail("each difference needs area, theirs and ours");
          return { area: d.area, theirs: d.theirs, ours: d.ours };
        });
        const broken = strings(o.broken);
        if (!differences.length && !broken.length) fail("list at least one difference: these are three separate programs");
        return { screens, differences: differences.slice(0, 10), broken, notes: strings(o.notes) };
      },
    }),

    write: action({
      effect: idempotentEffect("fork-upgrade.write"),
      statusDetail: "Three Opus agents writing at once",
      timeoutMs: null,
      run: async (ctx) => {
        const { briefings } = ctx.outputs.prefetch as { briefings: Record<string, string> };
        if (!continued(ctx)) fs.writeFileSync(path.join(sliceDir(ctx), "compare.json"), JSON.stringify(ctx.outputs.compare, null, 2));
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
      allowedTools: [
        "Read", "Edit", "Write", "Grep", "Glob",
        "Bash(rg:*)", "Bash(gortex:*)", "Bash(cargo check:*)",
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
          "Several agents each wrote a part of an upgrade to the Grok fork in this checkout at the same time. Nothing has been compiled. Make the parts compile and work together as one program.",
          "- `git status` and `git diff` show everything they changed.",
          "- Look for keys used twice, two parts changing the same function, settings missing from the settings window, and footers that show the wrong keys.",
          "- Finish any part that stopped early.",
          "- Fix what they wrote. Do not cut a part out to make it compile.",
          check,
          "",
          ...parts.flatMap((p) => {
            const s = SLICES.find((x) => x.id === p.id);
            return [`# ${s?.title}${p.ok ? "" : " (STOPPED EARLY)"}`, "What it should do:", ...(s ? briefOf(s, ctx) : []), "", "What its agent reported:", p.report, ""];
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
          "Use the built Grok fork and judge its new parts on the screen. Do not edit files, and do not start or stop workflow runs.",
          "",
          "# What was built",
          join.summary,
          ...join.keys.map((k) => `- ${k}`),
          ...(join.gaps.length ? ["Known gaps:", ...join.gaps.map((g) => `- ${g}`)] : []),
          "",
          "# What was asked for",
          ...SLICES.flatMap((s) => [`## ${s.title}`, ...briefOf(s, ctx)]),
          "",
          "# How to look",
          "Make your own Rex session first, `rex session new fork-review -c /tmp`, and open every window there with `-s fork-review --focus=false`. Open none in any other session. When you are done, `rex session kill fork-review`. Use `rex send-key`, `rex send` and `rex capture`.",
          `- The new build: \`rex window new fork-upgrade-review -s fork-review --focus=false --keep-open -c /tmp --interactive -- ${env} ${homedir()}/.grok-hub/scripts/hub/gb claude\``,
          `- The hub: the same command, ending in \`gb acpx\` instead of \`gb claude\`. Pi and Grok's own agent: \`gb pi\` and \`gb fork\`.`,
          "- In the new build you may send short messages, such as asking for a 40-line list, or for one subagent that counts the files in /tmp. Send nothing in a session that was there before you.",
          "",
          "# Try",
          `1. Hub: open this run, ${ctx.state.runId}. Its \`write\` step has finished agents: they are listed, Enter opens a transcript, Esc returns to the same place. Your own \`review\` step is running: open it live.`,
          "2. Feel: check each fix in that part, one by one, and say for each whether it holds.",
          "3. Parity: check each listed difference and each broken item, and say for each whether the fork now does it. Message and steer a running subagent under `gb pi` and `gb fork`.",
          "4. Normal chat, `/theme`, `/glass`, `/traces` and the dashboard still work. Put the theme and glass back as they were.",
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
        '{ "seen": { "hub": "what you saw", "feel": "...", "parity": "..." }, "capturedScreen": "text from rex capture", "fixes": [], "notes": [] }',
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
          "feat(pager): live agents inside the workflow hub, sidebar and chat fixes, closer to native Grok and Codex",
          "-m",
          "Written by the fork-upgrade workflow: a side-by-side comparison, three Opus agents at once, one build, Bombadil and a live review.",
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
    { from: "prefetch", switch: { on: "$.route", cases: { compare: "compare", write: "write" } } },
    { from: "compare", to: "write" },
    { from: "write", to: "join" },
    { from: "join", to: "build_and_fuzz" },
    { from: "build_and_fuzz", switch: { on: "$.route", cases: { join: "join", review: "review" } } },
    { from: "review", switch: { on: "$.route", cases: { join: "join", land: "land", stopped: "stopped" } } },
    { from: "land", to: "install" },
  ],
});
