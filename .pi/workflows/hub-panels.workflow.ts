// Build the panel home screen of grok acpx and fix what the last run left, from scouting to installed. You approve every integration and repair before it starts.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import {
  action, agent, choice, compute, defineHumanChoices, defineWorkflow, humanDecision, humanDecisionEdge, idempotentEffect, manualEffect, textInput,
  type WorkflowNodeContext,
} from "@osolmaz/pi-workflows";

/**
 *   scouts             five hub-scout runs side by side, while the tests run on main to record what already fails
 *   plan       main    write the connecting code with empty panels, and cut the rest into slices
 *   seams              compile that; an error goes back to plan (3 at most)
 *   builders           one hub-build run per slice, side by side; each asks for missing code, none compiles
 *   compile            put every slice in place, one compile; errors go back to the builders of those files (3 compiles at most)
 *   propose    main    say what it will change, with how many calls and rebuilds
 *   approve            YOU: approve, change the budget, send back, or stop
 *   integrate  main    make the approved changes; it cannot compile, so every rebuild is a counted verify
 *                      out of approved calls with work left: back to propose, and so to you
 *   verify             tests, then the release build; a failure goes back to integrate, or to propose when the calls or rebuilds are used up
 *   review     fresh   use the built program on the real screen: is the task done? A no goes to propose, as a repair
 *   land               commit and push main
 *   install            install the build that was reviewed, on both Macs
 */

const CLI = path.join(homedir(), "repos/pi-workflows/dist/viewer/cli.js");
const REX_SESSION = "4612c3";
const VIEWS = "crates/codegen/xai-grok-pager/src/views";
const LESSONS = ".pi/workflows/hub-panels/lessons.json";
const AT_ONCE = 3; // The workflow server runs four at a time, and this run is one of them.
const MAX_SEAM_FAILURES = 3;
const MAX_COMPILES = 3;
/** Failing when the Tab change landed. They must pass, even if they fail on main. */
const MUST_PASS = ["app::agent_view::prompt::shift_tab_cycle_thinking_tests", "app::app_view::tests::external_ctrl_o_defaults_to_write_edit"];
const TRAILER = "Co-authored-by: claude-code sonnet-5.6";
const CHECK = ["check", "-p", "xai-grok-pager", "-p", "xai-grok-pager-bin", "--tests"];
const TESTS = [
  ["test", "--release", "-p", "xai-grok-pager", "--lib", "--no-fail-fast", "--", "views::workflow_", "views::action_menu", "views::acpx_modal", "app::dispatch::tests::modes", ...MUST_PASS],
  ["test", "--release", "-p", "xai-grok-pager-bin", "--bin", "grok-acpx-acp", "--no-fail-fast"],
];
const BUILD = ["build", "--release", "-p", "xai-grok-pager-bin", "-p", "xai-grok-traces"];

const SCOUTS = [
  {
    question: "How the home screen of `grok acpx` works today: state, key handling, the g menu, the footer, rendering, and where startup opens it. Include every test that presses Enter, a number key, c, g, n or Esc on it, or checks its rows or footer.",
    leads: `${VIEWS}/workflow_workbench.rs, ${VIEWS}/action_menu.rs, app/event_loop.rs`,
  },
  {
    question: "How the hub gets runs, from disk and from the workflow server, and what it knows of each: status, start time, duration, waiting for an answer, steps with their state, harness and model. Then how to open the acpx modal on one given run and return to the same row on Esc.",
    leads: `piw/mirror.rs, piw/runtime.rs, ${VIEWS}/workflow_library.rs, ${VIEWS}/workflow_live.rs, Action::OpenAcpx, ${VIEWS}/acpx_modal/ledger.rs`,
  },
  {
    question: "How the pager saves a small user setting and lists and switches themes. How a screen here runs a process off the render path and polls for the result (workflow_check.rs does). The JSON of `pi-workflows check --json`: gates, effects, enforcement, registry, agents.",
    leads: `${VIEWS}/workflow_check.rs, piw/workbench_launch.rs, appearance and theme code in xai-grok-pager-render`,
  },
  {
    question: "The five step editor and run view fixes in docs/hub-panels.md, one by one: the code that causes each, what a fix has to change, and every test that covers it. For editing a prompt built by code: how the editor finds and rewrites a value in the workflow file, and which text editor the pager already has.",
    leads: `${VIEWS}/workflow_bench.rs (Bash states near line 295 and 711, prompts near 1025), ${VIEWS}/workflow_source.rs, ${VIEWS}/workflow_design.rs, push_bench, save_bench and open_design in ${VIEWS}/workflow_workbench.rs, Enter near line 731 of ${VIEWS}/acpx_modal/run.rs`,
  },
  {
    question: `Why these tests fail, or whether they pass: ${MUST_PASS.join(", ")}. Read each test and the code it covers, and use git log and git show to see what changed. Say whether the test or the code is wrong.`,
    leads: "app/agent_view/prompt.rs, app/app_view.rs, commit d2e36f25",
  },
];

/** What the reviewer must do on the screen. The task is done when each one is seen working. */
const MUST = {
  toggle: "Each number key turns its panel on and off, and the panels left on take up the space.",
  popup: "c opens the panel popup: every panel with on or off, and the theme. Enter or Space changes one while the popup stays open.",
  steps: "Steps shows only the live run, or the latest run when nothing is live. This workflow is live while you look, so it must be there with its steps.",
  open: "Enter on a run opens the acpx modal on that run, and Esc returns to the same row.",
  check: "With the check panel on, it says where the workflow asks first, what it changes, its retries and what is untested. It never says just 'no blockers'.",
  remembered: "After quitting and starting again, the same panels are on.",
  calm: "At the default panels nothing is cramped, cut off or drawn twice, and the footer names the keys needed to get around.",
  duplicate: "Duplicate copies a workflow file under a new name. Copy hub-scout as zz-review, and use only that copy for the next three.",
  rename: "A workflow made here can be renamed. Rename zz-review to zz-review-2.",
  bash: "Switching Bash through all its settings on a step comes back to the limits it had, such as rg, and the file says so.",
  prompt: "A prompt built by code opens for editing, and the change is saved in the file.",
  running: "Enter on a running step opens what it is doing now. This review step is running while you look.",
} as const;

type Dict = Record<string, unknown>;
type Ctx = WorkflowNodeContext;
type Step = { nodeId: string; outcome: string; output?: unknown; toolCalls?: number };
type Region = { path: string; startLine: number; endLine: number };
type Slice = { id: string; title: string; result: string; check: string; files: string[]; regions: Region[] };
type Fix = { errors: string; around: Region[] };
type Diagnostic = { message?: { level: string; rendered: string; spans: { file_name: string; line_start: number; line_end: number }[] } };
type Built = { id: string; saved?: string; asked?: string[]; notes?: string; failed?: string; runId?: string };
type Compiled = { route: string; tree: string; fixes: Record<string, Fix>; errorsLeft: string };
type Child = { ok: boolean; runId: string; output: unknown; error: string };
type Proposal = { changes: string[]; calls: number; rebuilds: number; why: string };
type Verify = { ok: boolean; stage: string; failed: string[]; tail: string };

const isRecord = (v: unknown): v is Dict => typeof v === "object" && v !== null && !Array.isArray(v);
const text = (v: unknown): v is string => typeof v === "string" && v.trim() !== "";
const texts = (v: unknown): v is string[] => Array.isArray(v) && v.every(text);
const fail = (message: string): never => {
  throw new Error(message);
};
const at = (rel: string) => path.join(process.cwd(), rel);
const read = (rel: string) => fs.readFileSync(at(rel), "utf8");
const stepsOf = (ctx: Ctx) => ctx.state.steps as unknown as Step[];
const runDir = (ctx: Ctx) => {
  const dir = path.join(homedir(), ".pi/agent/workflows/hub-panels", ctx.state.runId);
  fs.mkdirSync(dir, { recursive: true });
  return dir;
};
const allBuilt = (ctx: Ctx) => stepsOf(ctx).filter((s) => s.nodeId === "builders" && s.outcome === "ok").flatMap((s) => (s.output as { results: Built[] }).results);
const reviewFailed = (ctx: Ctx) => (ctx.outputs.review as { verdict?: string } | undefined)?.verdict === "fail";
/** What is left of the calls and rebuilds Sab approved last. */
function left(ctx: Ctx) {
  const g = ctx.outputs.grant as { calls: number; rebuilds: number };
  const all = stepsOf(ctx);
  const since = all.slice(all.findLastIndex((s) => s.nodeId === "grant") + 1);
  const calls = since.filter((s) => s.nodeId === "integrate").reduce((sum, s) => sum + (s.toolCalls ?? fail("the integrate step did not report its tool calls")), 0);
  return { calls: g.calls - calls, rebuilds: g.rebuilds - since.filter((s) => s.nodeId === "verify").length };
}

function git(args: string[], opts: { input?: string; env?: Record<string, string> } = {}) {
  const r = spawnSync("git", args, { cwd: process.cwd(), input: opts.input, env: { ...process.env, ...opts.env }, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  if (r.status !== 0) fail(`git ${args[0]} failed: ${r.stderr || r.stdout}`);
  return r.stdout.trim();
}

function run(command: string, args: string[], signal: AbortSignal) {
  return new Promise<{ ok: boolean; out: string; stdout: string }>((resolve) => {
    const child = spawn(command, args, { cwd: process.cwd(), signal, stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    let stdout = "";
    const take = (c: Buffer) => {
      out = (out + c.toString()).slice(-2_000_000);
    };
    child.stdout.on("data", take);
    child.stdout.on("data", (c: Buffer) => {
      stdout = (stdout + c.toString()).slice(-2_000_000);
    });
    child.stderr.on("data", take);
    child.on("error", (e) => resolve({ ok: false, out: `${out}\n${String(e)}`, stdout }));
    child.on("close", (code) => resolve({ ok: code === 0, out, stdout }));
  });
}
const failedTests = (out: string) => [...new Set([...out.matchAll(/^test (\S+) .*FAILED$/gm)].map((m) => m[1] as string))];

/** Start one workflow run, wait for its end and return its output. Cancelling this run cancels it. `note` keeps its id, so a repeated step waits for the same run. */
async function child(name: string, input: Dict, note: string, signal: AbortSignal): Promise<Child> {
  const cli = (args: string[]) => run(process.execPath, [CLI, ...args, "--json"], new AbortController().signal);
  if (!fs.existsSync(note)) {
    const started = await cli(["start", name, "--cwd", process.cwd(), "--input", JSON.stringify(input)]);
    if (!started.ok) return { ok: false, runId: "", output: null, error: started.out };
    fs.writeFileSync(`${note}.new`, (JSON.parse(started.stdout) as { runId: string }).runId);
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
    const now = JSON.parse(r.stdout) as { status: string; finalOutput: unknown; error: unknown };
    if (now.status === "completed") return { ok: true, runId, output: now.finalOutput, error: "" };
    if (["failed", "cancelled", "timed_out"].includes(now.status)) return { ok: false, runId, output: null, error: `${now.status}: ${JSON.stringify(now.error)}` };
  }
}

async function sideBySide(name: string, inputs: Dict[], notes: string, signal: AbortSignal) {
  const results: Child[] = new Array(inputs.length);
  let next = 0;
  await Promise.all(
    Array.from({ length: AT_ONCE }, async () => {
      while (next < inputs.length) {
        const i = next++;
        results[i] = await child(name, inputs[i] as Dict, `${notes}-${i + 1}.run`, signal);
      }
    }),
  );
  return results;
}

function checkRange(r: unknown): Region {
  if (!isRecord(r) || !text(r.path) || !Number.isInteger(r.startLine) || !Number.isInteger(r.endLine)) return fail("each region is { path, startLine, endLine }");
  if (path.isAbsolute(r.path) || r.path.split("/").includes("..") || !fs.existsSync(at(r.path))) fail(`${r.path}: no such file in the repository`);
  const count = read(r.path).split("\n").length;
  const [from, to] = [r.startLine as number, r.endLine as number];
  if (from < 1 || to < from || to > count) fail(`${r.path}:${from}-${to}: out of range (the file has ${count} lines)`);
  return { path: r.path, startLine: from, endLine: to };
}

const show = (r: Region) => `### ${r.path}:${r.startLine}-${r.endLine}\n\`\`\`\n${read(r.path).split("\n").slice(r.startLine - 1, r.endLine).join("\n")}\n\`\`\``;

/** Give each compile error to the slice that owns the file. The rest wait for the integrator. */
export function sortErrors(errors: NonNullable<Diagnostic["message"]>[], slices: Slice[]) {
  const fixes: Record<string, Fix> = {};
  const others: string[] = [];
  const seen = new Set<string>();
  for (const e of errors) {
    if (e.spans.length === 0 || seen.has(e.rendered)) continue;
    seen.add(e.rendered);
    const span = e.spans.find((x) => slices.some((s) => s.files.includes(x.file_name)));
    const owner = span && slices.find((s) => s.files.includes(span.file_name));
    if (!span || !owner) {
      others.push(e.rendered);
      continue;
    }
    const fix = (fixes[owner.id] ??= { errors: "", around: [] });
    if (fix.errors.length + e.rendered.length > 12_000) continue;
    fix.errors += `${e.rendered}\n`;
    const count = read(span.file_name).split("\n").length;
    if (fix.around.some((r) => r.path === span.file_name && r.startLine <= span.line_start && r.endLine >= span.line_end)) continue;
    fix.around.push({ path: span.file_name, startLine: Math.max(1, span.line_start - 40), endLine: Math.min(count, span.line_end + 40) });
  }
  return { fixes, others };
}

/** The checkout as the builders left it, so the reviewer can see the integrator's lines on their own. */
function snapshot(ctx: Ctx) {
  const env = { GIT_INDEX_FILE: path.join(runDir(ctx), "index") };
  git(["read-tree", "HEAD"], { env });
  git(["add", "-A"], { env });
  const tree = git(["write-tree"], { env });
  git(["add", "--intent-to-add", "--", "."]);
  return tree;
}

const choices = defineHumanChoices({
  approve: choice({ label: "Approve" }),
  budget: choice({ label: "Change the budget", input: textInput({ name: "budget", prompt: "Calls and rebuilds, such as: 40 3", minLength: 3, maxLength: 20 }) }),
  back: choice({ label: "Send back, with a note", input: textInput({ name: "note", prompt: "What should change?", minLength: 1, maxLength: 4000 }) }),
  stop: choice({ label: "Stop" }),
});

export default defineWorkflow({
  name: "hub-panels",
  title: "Hub panels · grok acpx home screen",
  startAt: "scouts",
  maxSteps: 120,
  nodes: {
    scouts: action({
      effect: idempotentEffect("hub-panels.scout"),
      timeoutMs: 60 * 60_000,
      run: async (ctx) => {
        const { signal } = ctx;
        const onMain = async () => {
          const failing: string[] = [];
          for (const args of TESTS) {
            const r = await run("cargo", args, signal);
            if (!r.ok && failedTests(r.out).length === 0) fail(`the tests do not run on main:\n${r.out.slice(-4000)}`);
            failing.push(...failedTests(r.out));
          }
          return failing;
        };
        const [packets, failing] = await Promise.all([sideBySide("hub-scout", SCOUTS, path.join(runDir(ctx), "scout"), signal), onMain()]);
        const lost = packets.findIndex((p) => !p.ok);
        if (lost >= 0) fail(`scout ${lost + 1} failed (${packets[lost]?.runId}): ${packets[lost]?.error}`);
        return { packets: packets.map((p) => p.output), failing };
      },
    }),

    plan: agent({
      agent: "claude",
      model: "opus",
      session: "main",
      allowedTools: ["Read", "Edit", "Write", "Bash(rg:*)"],
      maxToolCalls: 120,
      timeoutMs: 60 * 60_000,
      prompt: (ctx) => {
        const seams = ctx.outputs.seams as { ok: boolean; errors: string } | undefined;
        if (seams?.ok === false) return `The connecting code does not compile. Fix every error in one go, then submit the plan again.\n\n${seams.errors}`;
        return [
          "You plan this change, write the code that connects it, and later integrate it in this same session.",
          "",
          read("docs/hub-panels.md"),
          "",
          "# What the scouts found",
          JSON.stringify((ctx.outputs.scouts as { packets: unknown }).packets, null, 1),
          "",
          "# Tests that already fail on main",
          (ctx.outputs.scouts as { failing: string[] }).failing.join("\n") || "none",
          `These must pass at the end: ${MUST_PASS.join(", ")}.`,
          "",
          "# Your work now",
          "1. In the checkout, write everything that joins the pieces: the panel list, which are on, saving that, key handling, the layout, and one new file per panel with its real signatures and an empty body. The app must compile and open with empty panels.",
          `   Name new files ${VIEWS}/workflow_hub_<panel>.rs. Update the old tests that the new keys break; those are yours, not a builder's.`,
          "2. Submit the rest as slices. A slice fills in its own files and touches nothing else, so builders can work side by side. As few slices as the work needs.",
          `The fixes are slices too, in files that already exist. ${VIEWS}/workflow_workbench.rs is yours alone: make every change it needs in step 1, for the panels and for the fixes.`,
          "Builders have no tools. Give each the line ranges it needs, the ones the scouts found and any others.",
          "Read only what the scouts did not cover. You cannot compile; the workflow does that when you submit.",
        ].join("\n");
      },
      expectedOutput: '{ "how": "how the pieces connect, for the builders", "slices": [{ "id": "past-runs", "title": "...", "result": "what it shows and does", "check": "what a person sees or presses", "files": ["crates/..."], "regions": [{ "path": "crates/...", "startLine": 1, "endLine": 9 }] }] }',
      validate: (o) => {
        if (!isRecord(o) || !text(o.how) || !Array.isArray(o.slices) || o.slices.length === 0 || o.slices.length > 9) return fail("submit { how, slices }, with one to nine slices");
        const owner = new Map<string, string>();
        const slices = o.slices.map((s: unknown): Slice => {
          if (!isRecord(s) || !text(s.id) || !/^[a-z0-9-]+$/.test(s.id) || !text(s.title) || !text(s.result) || !text(s.check)) return fail("each slice needs id (a-z, 0-9, -), title, result and check");
          if (!texts(s.files) || s.files.length === 0) return fail(`${s.id}: files must list the files it fills in`);
          for (const f of s.files) {
            if (!fs.existsSync(at(f))) fail(`${s.id}: ${f} does not exist yet; write it with its signatures first`);
            if (owner.has(f)) fail(`${f} is in both ${owner.get(f)} and ${s.id}; give it one owner`);
            owner.set(f, s.id);
          }
          if (!Array.isArray(s.regions)) return fail(`${s.id}: regions must be a list`);
          return { id: s.id, title: s.title, result: s.result, check: s.check, files: s.files, regions: s.regions.map(checkRange) };
        });
        if (new Set(slices.map((s) => s.id)).size !== slices.length) fail("slice ids must differ");
        return { how: o.how, slices };
      },
    }),

    seams: action({
      effect: idempotentEffect("cargo.check"),
      timeoutMs: 40 * 60_000,
      run: async (ctx) => {
        const r = await run("cargo", CHECK, ctx.signal);
        const failures = stepsOf(ctx).filter((s) => s.nodeId === "seams").length + 1;
        if (!r.ok && failures >= MAX_SEAM_FAILURES) fail(`the connecting code failed to compile ${failures} times:\n${r.out.slice(-4000)}`);
        return { ok: r.ok, errors: r.ok ? "" : r.out.slice(-12_000) };
      },
    }),

    builders: action({
      effect: idempotentEffect("hub-panels.build"),
      timeoutMs: 180 * 60_000,
      run: async (ctx) => {
        const plan = ctx.outputs.plan as { how: string; slices: Slice[] };
        const dir = runDir(ctx);
        const slices = path.join(dir, "slices.json");
        const compiled = ctx.outputs.compile as Compiled | undefined;
        const round = stepsOf(ctx).filter((s) => s.nodeId === "builders").length + 1;
        // Nothing is placed while builders run, so every builder reads the same checkout.
        if (!compiled) fs.writeFileSync(slices, JSON.stringify({ ...plan, slices: plan.slices.map((s) => ({ ...s, code: s.regions.map(show).join("\n\n") })) }, null, 1));
        const todo = plan.slices.filter((s) => !compiled || compiled.fixes[s.id]);
        const inputs = todo.map((s) => {
          if (!compiled) return { slices, id: s.id };
          const fix = path.join(dir, `fix-${round}-${s.id}.json`);
          fs.writeFileSync(fix, JSON.stringify(compiled.fixes[s.id]));
          return { slices, id: s.id, fix };
        });
        const results = await sideBySide("hub-build", inputs, path.join(dir, `build-${round}`), ctx.signal);
        return { results: results.map((r, i): Built => (r.ok ? (r.output as Built) : { id: (todo[i] as Slice).id, failed: r.error, runId: r.runId })) };
      },
    }),

    compile: action({
      effect: idempotentEffect("hub-panels.place-check"),
      timeoutMs: 40 * 60_000,
      run: async (ctx): Promise<Compiled> => {
        const { slices } = ctx.outputs.plan as { slices: Slice[] };
        for (const r of (ctx.outputs.builders as { results: Built[] }).results) {
          if (!r.saved) continue;
          for (const f of JSON.parse(fs.readFileSync(r.saved, "utf8")) as { path: string; text: string }[]) if (read(f.path) !== f.text) fs.writeFileSync(at(f.path), f.text);
        }
        const c = await run("cargo", [...CHECK, "--message-format", "json"], ctx.signal);
        const errors = c.stdout
          .split("\n")
          .filter((l) => l.startsWith("{") && l.endsWith("}"))
          .map((l) => (JSON.parse(l) as Diagnostic).message)
          .filter((m): m is NonNullable<Diagnostic["message"]> => m?.level === "error");
        if (!c.ok && errors.length === 0) fail(`cargo check failed without reporting an error in the code:\n${c.out.slice(-4000)}`);
        const { fixes, others } = sortErrors(errors, slices);
        const again = Object.keys(fixes).length > 0 && stepsOf(ctx).filter((s) => s.nodeId === "compile").length + 1 < MAX_COMPILES;
        const left = again ? [] : [...others, ...Object.values(fixes).map((f) => f.errors)];
        return { route: again ? "builders" : "propose", tree: again ? "" : snapshot(ctx), fixes: again ? fixes : {}, errorsLeft: left.join("\n").slice(0, 12_000) };
      },
    }),

    propose: agent({
      agent: "claude",
      model: "opus",
      session: "main",
      allowedTools: ["Read", "Bash(rg:*)", "Bash(git diff:*)"],
      maxToolCalls: 40,
      timeoutMs: 30 * 60_000,
      prompt: (ctx) => {
        const answer = ctx.outputs.approve as { choice: string; input?: { note?: string } } | undefined;
        const grant = ctx.outputs.grant as { problem?: string } | undefined;
        const verify = ctx.outputs.verify as Verify | undefined;
        const last = stepsOf(ctx).at(-1)?.nodeId;
        const why =
          last === "approve" && answer?.choice === "back"
            ? ["Sab sent your proposal back with this note:", answer.input?.note ?? ""]
            : last === "grant"
              ? ["Your proposal stands, but the budget Sab typed could not be read:", grant?.problem ?? "", "Submit the same proposal again."]
              : last === "review"
                ? ["A fresh reviewer used the built program. This is what does not work yet:", JSON.stringify(ctx.outputs.review, null, 1)]
                : last === "verify"
                  ? ["The approved calls or rebuilds are used up and this still fails:", `${verify?.stage}: ${verify?.failed.join(", ")}`, verify?.tail ?? ""]
                  : last === "integrate"
                    ? ["The approved calls are used up. You said this is unfinished:", ...(ctx.outputs.integrate as { unfinished: string[] }).unfinished.map((u) => `- ${u}`)]
                    : ["The builders are done. Their code is in the checkout, in the places you made for it.", JSON.stringify(allBuilt(ctx).map(({ saved: _, ...r }) => r), null, 1), "Compile errors left:", (ctx.outputs.compile as Compiled).errorsLeft || "none"];
        return [
          ...why,
          "",
          "Look at what is needed and propose it. Change nothing yet: Sab reads this and approves it, changes the budget or sends it back.",
          "`changes`: each change in one plain line, naming the file. Only what the task needs; perfect code is not the goal.",
          "`calls`: tool calls you need. `rebuilds`: how often it must be compiled and tested. A rebuild takes minutes, so plan to make all your changes before each one.",
          "`why`: what makes that number of rebuilds necessary.",
        ].join("\n");
      },
      expectedOutput: '{ "changes": ["..."], "calls": 40, "rebuilds": 2, "why": "..." }',
      validate: (o) => {
        if (!isRecord(o) || !texts(o.changes) || o.changes.length === 0 || !text(o.why)) return fail("submit { changes, calls, rebuilds, why }");
        if (!Number.isInteger(o.calls) || (o.calls as number) < 1 || !Number.isInteger(o.rebuilds) || (o.rebuilds as number) < 1) fail("calls and rebuilds are whole numbers of at least 1");
        return { changes: o.changes, calls: o.calls, rebuilds: o.rebuilds, why: o.why };
      },
    }),

    approve: humanDecision({
      audience: "operator",
      choices,
      request: (ctx) => {
        const p = ctx.outputs.propose as Proposal;
        const review = ctx.outputs.review as { points: { id: string; ok: boolean; saw: string }[] } | undefined;
        const repair = reviewFailed(ctx);
        return {
          title: repair ? "Repair wants to" : "Integrate wants to",
          subject: p,
          revision: stepsOf(ctx).filter((s) => s.nodeId === "approve").length + 1,
          presentation: {
            schema: "pi-workflows.decision-presentation.v1",
            summary: `${p.calls} calls, ${p.rebuilds} rebuild${p.rebuilds === 1 ? "" : "s"}. ${p.why}`,
            blocks: [
              { kind: "bullets" as const, items: p.changes },
              ...(repair && review
                ? [{ kind: "section" as const, title: "What the reviewer saw" }, { kind: "bullets" as const, items: review.points.filter((x) => !x.ok).map((x) => `${x.id}: ${x.saw}`) }]
                : []),
            ],
          },
        };
      },
    }),

    grant: compute({
      run: ({ outputs }) => {
        const p = outputs.propose as Proposal;
        const a = outputs.approve as { choice: string; input?: { budget?: string } };
        if (a.choice === "approve") return { route: "integrate", calls: p.calls, rebuilds: p.rebuilds };
        const typed = a.input?.budget ?? "";
        const [calls, rebuilds] = (typed.match(/\d+/g) ?? []).map(Number);
        if (!calls || !rebuilds) return { route: "propose", problem: `"${typed}" is not two numbers, calls then rebuilds` };
        return { route: "integrate", calls, rebuilds };
      },
    }),

    integrate: agent({
      agent: "claude",
      model: "opus",
      session: "main",
      allowedTools: ["Read", "Edit", "Write", "Bash(rg:*)", "Bash(git diff:*)"],
      // Sab's number, less what earlier tries used. Reaching it stops the step's tools.
      maxToolCalls: (ctx) => left(ctx).calls,
      timeoutMs: 60 * 60_000,
      prompt: (ctx) => {
        const p = ctx.outputs.propose as Proposal;
        const { calls, rebuilds } = left(ctx);
        const v = ctx.outputs.verify as Verify | undefined;
        const again = stepsOf(ctx).at(-1)?.nodeId === "verify" && v;
        return [
          ...(again
            ? ["That build failed. Fix everything below in one go.", `${v.stage}: ${v.failed.join(", ") || "see the output"}`, v.tail]
            : ["Sab approved this. Make these changes and nothing beyond them:", ...p.changes.map((c) => `- ${c}`)]),
          "",
          `Left of what Sab approved: ${calls} tool call${calls === 1 ? "" : "s"}, ${rebuilds} rebuild${rebuilds === 1 ? "" : "s"}.`,
          "You cannot compile. Submitting starts one rebuild, so finish every change you can see first.",
          "If the calls run out first, submit and list what is not done under `unfinished`. That goes to Sab instead of to a rebuild.",
          "Never weaken or skip a test. When a snapshot changed because the screen was meant to change, compare its .snap.new with docs/hub-panels.md, then update the .snap.",
        ].join("\n");
      },
      expectedOutput: '{ "changed": ["what you changed, one line each"], "unfinished": ["approved changes not done; empty when all are"], "missing": ["what a scout or the plan should have given a builder, for next time; empty when nothing"] }',
      validate: (o) => {
        if (!isRecord(o) || !texts(o.changed) || !texts(o.unfinished) || !texts(o.missing)) return fail("submit { changed: [...], unfinished: [...], missing: [...] }");
        if (o.changed.length + o.unfinished.length === 0) fail("say what you changed, or what is unfinished");
        return { route: o.unfinished.length > 0 ? "propose" : "verify", changed: o.changed, unfinished: o.unfinished, missing: o.missing };
      },
    }),

    verify: action({
      effect: idempotentEffect("cargo.test-build"),
      timeoutMs: 90 * 60_000,
      run: async (ctx) => {
        const old = new Set((ctx.outputs.scouts as { failing: string[] }).failing.filter((t) => !MUST_PASS.some((m) => t.startsWith(m))));
        const { calls, rebuilds } = left(ctx);
        const onFail = calls > 0 && rebuilds > 1 ? "integrate" : "propose";
        const failed: string[] = [];
        const tails: string[] = [];
        // Every suite runs, so one rebuild reports everything there is to fix.
        for (const args of TESTS) {
          const r = await run("cargo", args, ctx.signal);
          const mine = failedTests(r.out).filter((t) => !old.has(t));
          if (mine.length > 0) {
            failed.push(...mine);
            tails.push(r.out.slice(r.out.lastIndexOf("\nfailures:\n\n---- ")).slice(0, 12_000));
          } else if (!r.ok && failedTests(r.out).length === 0) {
            return { ok: false, route: onFail, stage: "compile", failed: [], tail: r.out.slice(-12_000) };
          }
        }
        if (failed.length > 0) return { ok: false, route: onFail, stage: "tests", failed, tail: tails.join("\n\n") };
        const b = await run("nice", ["-n", "10", "cargo", ...BUILD], ctx.signal);
        if (!b.ok) return { ok: false, route: onFail, stage: "release build", failed: [], tail: b.out.slice(-12_000) };
        return { ok: true, route: "review", stage: "release build", failed: [], tail: "" };
      },
    }),

    review: agent({
      agent: "claude",
      model: "opus",
      allowedTools: ["Read", "Bash(rex:*)", "Bash(rg:*)", "Bash(git diff:*)", "Bash(sleep:*)"],
      maxToolCalls: 120,
      timeoutMs: 45 * 60_000,
      prompt: ({ outputs }) =>
        [
          "You are a fresh reviewer. Use the program as Sab would and say whether the task is done. Judge by his words; the rest of this page is an agent's proposal.",
          "",
          read("docs/hub-panels.md"),
          "",
          "# Open it",
          `rex window new hub-review -s ${REX_SESSION} --focus=false --keep-open -c ${process.cwd()} --interactive -- env GB_PAGER=${at("target/release/xai-grok-pager")} GB_GROK_ACPX_ACP=${at("target/release/grok-acpx-acp")} ${homedir()}/.grok-hub/scripts/hub/gb acpx`,
          `Find its block with \`rex block ls -s ${REX_SESSION}\`. Press keys with \`rex send-key -s ${REX_SESSION} -b <block> <key>\` and read the screen with \`rex capture -s ${REX_SESSION} -b <block> --trim\`. Look at the screen before each key.`,
          "Ctrl+D twice quits. Never start, stop, answer or delete a workflow run, and touch no other window. Close hub-review when you finish.",
          "",
          "# See each of these for yourself",
          ...Object.entries(MUST).map(([id, what]) => `- ${id}: ${what}`),
          "",
          "# Then the integrator's own lines",
          `\`git diff ${(outputs.compile as Compiled).tree}\` shows what was changed after the builders finished. Look for something that worked before and is gone.`,
          "",
          "`ok` is false only when the person cannot do that thing. Anything else you notice goes under `bugs`; it does not hold up the change.",
        ].join("\n"),
      expectedOutput: '{ "points": [{ "id": "toggle", "ok": true, "keys": "what you pressed", "saw": "what the screen showed, quoting a line of it" }], "bugs": ["..."] }',
      validate: (o) => {
        if (!isRecord(o) || !Array.isArray(o.points) || !Array.isArray(o.bugs)) return fail("submit { points, bugs }");
        const points = o.points as { id: string; ok: boolean; keys: string; saw: string }[];
        for (const id of Object.keys(MUST)) {
          const p = points.find((x) => isRecord(x) && x.id === id);
          if (!p || typeof p.ok !== "boolean" || !text(p.keys) || !text(p.saw)) fail(`${id}: say what you pressed and what the screen showed`);
        }
        return { verdict: points.every((p) => p.ok) ? "pass" : "fail", points, bugs: o.bugs.map(String) };
      },
    }),

    land: action({
      effect: manualEffect("git.commit-push"),
      run: (ctx) => {
        // What the builders had to ask for and the integrator found missing, for the next scouts.
        const asked = allBuilt(ctx).flatMap((r) => r.asked ?? []);
        // The reviewer's own copies.
        for (const f of fs.readdirSync(at(".pi/workflows"))) if (f.startsWith("zz-review")) fs.rmSync(at(`.pi/workflows/${f}`));
        const missing = stepsOf(ctx).filter((s) => s.nodeId === "integrate" && s.outcome === "ok").flatMap((s) => (s.output as { missing: string[] }).missing);
        const lessons = JSON.parse(read(LESSONS)) as string[];
        fs.writeFileSync(at(LESSONS), `${JSON.stringify([...new Set([...lessons, ...asked.map((a) => `A builder had to ask: ${a}`), ...missing])], null, 2)}\n`);
        git(["add", "-A", "--", ".", ":!*.snap.new"]);
        git(["commit", "-F", "-"], { input: `feat(acpx): the home screen is panels you switch on and off, and the step editor keeps what it edits\n\nReviewed on the real screen before landing.\n\n${TRAILER}\n` });
        git(["push", "origin", "main"]);
        return { commit: git(["rev-parse", "HEAD"]) };
      },
    }),

    install: action({
      effect: manualEffect("fork.install"),
      timeoutMs: 20 * 60_000,
      run: async ({ signal, outputs }) => {
        const r = await run("zsh", ["scripts/install-fork.sh", "--no-build"], signal);
        if (!r.ok) fail(`main has the change, but the install failed:\n${r.out.slice(-4000)}`);
        return {
          installed: r.out.split("\n").filter((l) => l.includes(" matches here and on ")),
          bugs: (outputs.review as { bugs: string[] }).bugs,
        };
      },
    }),

    stopped: compute({ run: () => ({ status: "stopped by Sab; the work is in the checkout, uncommitted" }) }),
  },
  edges: [
    { from: "scouts", to: "plan" },
    { from: "plan", to: "seams" },
    { from: "seams", switch: { on: "$.ok", cases: { true: "builders", false: "plan" } } },
    { from: "builders", to: "compile" },
    { from: "compile", switch: { on: "$.route", cases: { builders: "builders", propose: "propose" } } },
    { from: "propose", to: "approve" },
    humanDecisionEdge({ from: "approve", choices, cases: { approve: "grant", budget: "grant", back: "propose", stop: "stopped" } }),
    { from: "grant", switch: { on: "$.route", cases: { integrate: "integrate", propose: "propose" } } },
    { from: "integrate", switch: { on: "$.route", cases: { verify: "verify", propose: "propose" } } },
    { from: "verify", switch: { on: "$.route", cases: { review: "review", integrate: "integrate", propose: "propose" } } },
    { from: "review", switch: { on: "$.verdict", cases: { pass: "land", fail: "propose" } } },
    { from: "land", to: "install" },
  ],
});
