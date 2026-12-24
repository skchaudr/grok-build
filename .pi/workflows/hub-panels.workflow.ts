// Make grok acpx open on abtop-style panels, checked on the real screen. Opus leads; each round it sends one Sonnet or three Haikus, until it is finished.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { action, agent, compute, defineWorkflow, idempotentEffect, type WorkflowNodeContext } from "@osolmaz/pi-workflows";

/**
 *   lead      Opus, one session throughout: reads the reports, then sends one Sonnet, sends three Haikus, or finishes
 *   workers   runs them, side by side when there are three, and returns their reports to lead
 */

const CLI = path.join(homedir(), "repos/pi-workflows/dist/viewer/cli.js");
const REX_SESSION = "4612c3";
const PAGER = "target/release/xai-grok-pager";

/** What has to be seen on the screen before the lead can finish. */
const MUST = {
  startup: "`grok acpx` opens on the panels, not on an empty chat.",
  toggle: "Each number key turns its panel on and off, and the panels left on take up the space.",
  popup: "c opens the panel popup, as in abtop: every panel with on or off, and the theme. It stays open while things change.",
  remembered: "After quitting and starting again, the same panels are on.",
  library: "Started from the home folder, the library lists the workflows of every repository in ~/repos, without a function key.",
  steps: "Steps shows only the live run, or the latest run when nothing is live.",
  open: "Enter on a run opens the acpx modal on that run, and Esc returns to the same row.",
  check: "The check panel says where the workflow asks first, what it changes, its retries and what is untested, never just 'no blockers'.",
  calm: "Beside abtop on sab-air it reads as the same kind of screen: nothing cramped, cut off or drawn twice.",
  duplicate: "Duplicate copies a workflow file under a new name. Do this and the next three on a copy named zz-review, then delete it.",
  rename: "A workflow made here can be renamed.",
  bash: "Switching a step's Bash through all its settings comes back to the limits it had, such as rg.",
  prompt: "A prompt built by code opens for editing, and the change is saved in the file.",
  running: "Enter on a running step opens what it is doing now. This workflow is running, so use it.",
} as const;

type Dict = Record<string, unknown>;
type Ctx = WorkflowNodeContext;
type Task = { task: string; calls: number };
type Report = { task: string; report?: string; unfinished?: string[]; failed?: string };

const isRecord = (v: unknown): v is Dict => typeof v === "object" && v !== null && !Array.isArray(v);
const text = (v: unknown): v is string => typeof v === "string" && v.trim() !== "";
const fail = (message: string): never => {
  throw new Error(message);
};
const at = (rel: string) => path.join(process.cwd(), rel);
const read = (rel: string) => fs.readFileSync(at(rel), "utf8");
const changedAt = (file: string) => fs.statSync(file).mtimeMs;
const git = (...args: string[]) => {
  const r = spawnSync("git", args, { cwd: process.cwd(), encoding: "utf8" });
  return r.status === 0 ? r.stdout.trim() : fail(`git ${args.join(" ")} failed: ${r.stderr}`);
};
const runDir = (ctx: Ctx) => {
  const dir = path.join(homedir(), ".pi/agent/workflows/hub-panels", ctx.state.runId);
  fs.mkdirSync(dir, { recursive: true });
  return dir;
};
const rounds = (ctx: Ctx) => (ctx.state.steps as unknown as { nodeId: string }[]).filter((s) => s.nodeId === "workers").length;

function cli(args: string[]) {
  return new Promise<{ ok: boolean; out: string; err: string }>((resolve) => {
    const child = spawn(process.execPath, [CLI, ...args, "--json"], { cwd: process.cwd(), stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    let err = "";
    child.stdout.on("data", (c: Buffer) => (out += c.toString()));
    child.stderr.on("data", (c: Buffer) => (err += c.toString()));
    child.on("error", (e) => resolve({ ok: false, out, err: String(e) }));
    child.on("close", (code) => resolve({ ok: code === 0, out, err }));
  });
}

/** Run one worker to its end. `note` keeps its run id, so a restart waits for the same run. A failure is a report too: the lead decides what to do about it. */
async function work(t: Task, model: string, note: string, signal: AbortSignal): Promise<Report> {
  if (!fs.existsSync(note)) {
    const started = await cli(["start", "hub-worker", "--cwd", process.cwd(), "--input", JSON.stringify({ ...t, model })]);
    if (!started.ok) return { task: t.task, failed: `did not start: ${started.err || started.out}` };
    fs.writeFileSync(`${note}.new`, (JSON.parse(started.out) as { runId: string }).runId);
    fs.renameSync(`${note}.new`, note);
  }
  const runId = fs.readFileSync(note, "utf8");
  for (;;) {
    if (signal.aborted) {
      await cli(["cancel", runId]);
      signal.throwIfAborted();
    }
    await new Promise((r) => setTimeout(r, 4000));
    const r = await cli(["run", runId]);
    if (!r.ok) continue;
    const now = JSON.parse(r.out) as { status: string; finalOutput: { report: string; unfinished: string[] }; error: unknown };
    if (now.status === "completed") return { task: t.task, ...now.finalOutput };
    if (["failed", "cancelled", "timed_out"].includes(now.status)) return { task: t.task, failed: `${now.status}: ${JSON.stringify(now.error)}` };
  }
}

/** Finished is checked here, not taken on the lead's word. Anything missing goes back to the lead in the same step. */
function checkFinished(ctx: Ctx, points: unknown) {
  const dir = runDir(ctx);
  const start = path.join(dir, "start");
  if (!fs.existsSync(start)) fail("nothing has been built yet");
  const files = git("diff", "--name-only", fs.readFileSync(start, "utf8"), "HEAD", "--", "crates").split("\n").filter((f) => f && fs.existsSync(at(f)));
  if (files.length === 0) fail("no commit since this run started changes the program");
  const edited = Math.max(...files.map((f) => changedAt(at(f))));
  const built = changedAt(at(PAGER));
  if (built < edited) fail(`${PAGER} is older than the last code change; build it again and look again`);

  const log = path.join(dir, "tests.log");
  if (!fs.existsSync(log) || changedAt(log) < edited) fail(`${log} is missing or older than the last code change`);
  const results = [...fs.readFileSync(log, "utf8").matchAll(/^test result: (\w+)\. (\d+) passed; (\d+) failed/gm)];
  if (results.reduce((n, r) => n + Number(r[2]), 0) === 0) fail(`${log}: no test ran`);
  if (results.some((r) => r[1] !== "ok")) fail(`${log}: tests failed`);

  const list = Array.isArray(points) ? points : [];
  const wrong = Object.keys(MUST).flatMap((id) => {
    const p = list.find((x) => isRecord(x) && x.id === id) as { saw?: unknown } | undefined;
    const file = path.join(dir, `${id}.txt`);
    if (!text(p?.saw)) return [`${id}: quote a line of its screen capture`];
    if (!fs.existsSync(file) || changedAt(file) < built) return [`${id}: ${file} is missing or from before the last build`];
    return fs.readFileSync(file, "utf8").includes(p.saw.trim()) ? [] : [`${id}: that line is not in ${file}`];
  });
  if (wrong.length > 0) fail(wrong.join("\n"));

  if (git("status", "--porcelain")) fail("there are uncommitted changes");
  git("fetch", "-q", "origin", "main");
  if (git("rev-parse", "HEAD") !== git("rev-parse", "origin/main")) fail("main is not pushed");
}

export default defineWorkflow({
  name: "hub-panels",
  title: "Hub panels · grok acpx home screen",
  startAt: "lead",
  maxSteps: 100,
  nodes: {
    lead: agent({
      agent: "claude",
      model: "opus",
      session: "lead",
      allowedTools: ["Read", "Bash(rg:*)", "Bash(git diff:*)", "Bash(git log:*)", "Bash(git status:*)"],
      timeoutMs: 60 * 60_000,
      prompt: (ctx) => {
        if (rounds(ctx) > 0) return ["The reports are in. Send the next worker or workers, or finish.", "", JSON.stringify((ctx.outputs.workers as { reports: Report[] }).reports, null, 1)].join("\n");
        const dir = runDir(ctx);
        return [
          "You lead this change until it works. You write no code: each round you send one Sonnet, or three Haikus side by side, and read what they report.",
          "",
          read("docs/hub-panels.md"),
          "",
          "# Done means each of these was seen on the real screen",
          ...Object.entries(MUST).map(([id, what]) => `- ${id}: ${what}`),
          "",
          "# Sending workers",
          "- Three Haikus: three separate small jobs, such as scouting, or edits in different files. They share this checkout, so no two touch the same file and none of them compiles.",
          "- One Sonnet: work that hangs together, and everything that compiles, tests, uses the screen, commits or installs.",
          "- A worker starts fresh and knows only what you write. Give it the goal, the files and lines, and what counts as done.",
          "- `calls` is the most tool calls it may make. Size it to the job.",
          "",
          "# What you should know",
          "- First find out how abtop does it. It is installed on sab-air (`ssh sab-air`) and its source has been cloned before. Have a worker open it and press its keys, and read the code for the panels, the popup and the layout.",
          "- Get startup, keys, popup and layout working on the screen before filling the panels. That is what broke last time.",
          "- A rebuild takes minutes. Gather every known problem and fix them together before the next one.",
          "- Builds and tests use --release: `cargo test --release -p xai-grok-pager --lib -- views::workflow_ views::action_menu views::acpx_modal app::dispatch::tests::modes shift_tab_cycle_thinking_tests external_ctrl_o_defaults_to_write_edit`, then `cargo build --release -p xai-grok-pager-bin -p xai-grok-traces`.",
          `- To open the new build: \`rex window new hub-look -s ${REX_SESSION} --focus=false --keep-open -c <folder> --interactive -- env GB_PAGER=${at(PAGER)} GB_GROK_ACPX_ACP=${at("target/release/grok-acpx-acp")} ${homedir()}/.grok-hub/scripts/hub/gb acpx\`. Keys: \`rex send-key\`. Screen: \`rex capture --trim\`. The worker closes its windows, and never starts, stops or answers a workflow run.`,
          "- Whoever checks the screen must not have written the code.",
          ...(JSON.parse(read(".pi/workflows/hub-panels/lessons.json")) as string[]).map((l) => `- ${l}`),
          "",
          "# Finishing",
          `1. One worker saves the test output to ${dir}/tests.log, and a screen capture for each point above to ${dir}/<point>.txt, all from the final build.`,
          "2. Once every point works, one worker commits to main with the trailer `Co-authored-by: claude-code sonnet-5.6`, pushes, runs `scripts/install-fork.sh --no-build`, and runs `git pull --ff-only` in sab-air's ~/repos/grok-build.",
          "3. Then finish, quoting one line from each capture. The workflow checks the captures, the tests, the build and the push itself.",
        ].join("\n");
      },
      expectedOutput:
        '{ "next": "sonnet", "tasks": [{ "task": "...", "calls": 60 }] } or { "next": "haikus", "tasks": [three of them] } or { "next": "finished", "summary": "...", "points": [{ "id": "startup", "saw": "a line of its capture" }] }',
      validate: (o, ctx) => {
        if (!isRecord(o)) return fail("submit one of the three forms");
        if (o.next === "finished") {
          if (!text(o.summary)) fail("summary is required");
          checkFinished(ctx, o.points);
          return { next: "finished", summary: o.summary };
        }
        const want = o.next === "sonnet" ? 1 : o.next === "haikus" ? 3 : fail("next is sonnet, haikus or finished");
        if (!Array.isArray(o.tasks) || o.tasks.length !== want) return fail(`${String(o.next)} takes exactly ${want} task${want === 1 ? "" : "s"}`);
        const tasks = o.tasks.map((t: unknown): Task => (isRecord(t) && text(t.task) && Number.isInteger(t.calls) && (t.calls as number) > 0 ? { task: t.task, calls: t.calls as number } : fail("each task is { task, calls }")));
        return { next: "workers", model: o.next === "sonnet" ? "sonnet" : "haiku", tasks };
      },
    }),

    workers: action({
      effect: idempotentEffect("hub-panels.workers"),
      timeoutMs: null,
      run: async (ctx) => {
        const { model, tasks } = ctx.outputs.lead as { model: string; tasks: Task[] };
        const dir = runDir(ctx);
        const start = path.join(dir, "start");
        if (!fs.existsSync(start)) fs.writeFileSync(start, git("rev-parse", "HEAD"));
        const round = rounds(ctx) + 1;
        return { reports: await Promise.all(tasks.map((t, i) => work(t, model, path.join(dir, `round-${round}-${i + 1}.run`), ctx.signal))) };
      },
    }),

    finished: compute({ run: ({ outputs }) => ({ summary: (outputs.lead as { summary: string }).summary }) }),
  },
  edges: [
    { from: "lead", switch: { on: "$.next", cases: { workers: "workers", finished: "finished" } } },
    { from: "workers", to: "lead" },
  ],
});
