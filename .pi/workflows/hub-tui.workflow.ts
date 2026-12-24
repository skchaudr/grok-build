// Rebuild every workflow screen in grok acpx in the style of abtop, checked on the real screen, installed on both Macs. Needs a clean checkout.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { action, agent, assistantMessage, choice, compute, defineHumanChoices, defineWorkflow, humanDecision, humanDecisionEdge, idempotentEffect, manualEffect, type WorkflowNodeContext } from "@osolmaz/pi-workflows";

/**
 *   prune             Sonnet deletes the tests that only pin wording or layout, so only tests of behavior are left
 *   kept              runs those; a failure goes back to prune, and what is still failing after two tries is handed to integrate by name
 * For each slice in turn (home, workflow, run, runs):
 *   scout             Sonnet picks the code the builder needs, and how abtop does it
 *   build             Fable, no tools, writes the slice as its reply; press M to watch
 *   place             puts it in the checkout, so the next scout reads it; a reply that is cut off or does not fit is written again
 * Then once for all of it:
 *   integrate  work   Sonnet connects the slices and makes them compile; a missing or wrong screen it sends back to scout and build
 *   test              the tests, then the release build; all failures go to integrate together
 *   review     fresh  Opus uses the build beside abtop, and marks what fails: "rebuild" goes to scout and build, "fix" to integrate
 *   land, install     push main, install that same build on both Macs
 *   ask               YOU, only after three failed tests or reviews in a row
 */

const DATA = path.join(homedir(), ".pi/agent/workflows/hub-tui");
const ABTOP = path.join(DATA, "abtop");
const REX_SESSION = "4612c3";
const TRIES = 3;
const MAX_CODE = 400_000;
/** Home writes this for all four screens; every later builder is shown it whole. */
const PANELS = "crates/codegen/xai-grok-pager/src/views/panels.rs";
const CHECK = "cargo check --release -p xai-grok-pager -p xai-grok-pager-bin --tests";
const TESTS = [
  "cargo test --release -p xai-grok-pager --lib --no-fail-fast -- views::workflow_ views::action_menu views::acpx_modal app::dispatch::tests::modes shift_tab_cycle_thinking_tests external_ctrl_o_defaults_to_write_edit",
  "cargo test --release -p xai-grok-pager-bin --bin grok-acpx-acp",
];
const BUILD = "cargo build --release -p xai-grok-pager-bin -p xai-grok-traces";

type Slice = { id: string; screens: string; result: string; points: Record<string, string> };
const SLICES: Slice[] = [
  {
    id: "home",
    screens: "Home, its panel popup, and the g menu every screen shares",
    result:
      "Home is the panels in docs/hub-panels.md: number keys and the c popup switch them, those left on share the space, and the choice and theme are remembered. The library panel lists the workflows of every repository in ~/repos, with their real last run. The g menu holds actions only; moving to top or bottom is not in it.",
    points: {
      startup: "`grok acpx` opens on the panels, not on an empty chat.",
      toggle: "Each number key turns its panel on and off, and the panels left on take up the space.",
      popup: "c opens a popup like abtop's Config: every panel with on or off, and the theme. It stays open while things change.",
      remembered: "After quitting and starting again, the same panels are on.",
      library: "Started from the home folder, every repository's workflows are listed without a function key, and watch-slice or any other workflow that has run does not say never run.",
      check: "The check panel says where the workflow asks first, what it changes, its retries and what is untested, never just 'no blockers'.",
      models: "The models and harnesses panel shows the harness and model of each step of the live or latest run.",
      menu: "g opens one menu of actions, on every screen, and nothing in it is only a way to scroll.",
    },
  },
  {
    id: "workflow",
    screens: "one screen for a workflow: steps, step settings, prompt editor, add and remove a step, inputs before a run, design with an agent. The old preview screen goes away; what it showed lives here",
    result:
      "A workflow that has never run still shows everything in it. Panels, switched the same way as on Home: steps, the selected step's prompt, its model, harness, tools and limits, and the workflow's recent runs. Steps can be edited, added and removed, and a workflow copied and renamed. Fixes 1 to 4 in docs/hub-panels.md belong here.",
    points: {
      never_run: "Opening a workflow that has never run shows its steps and the selected step's prompt, model, harness and tools without another key.",
      wf_toggle: "Its panels switch with the number keys and the c popup, as on Home.",
      duplicate: "Duplicate copies the file under a new name. Do this and the next four on a copy named zz-review, then delete it.",
      rename: "That copy can be renamed.",
      steps: "A step can be added and removed, and the file changes to match.",
      bash: "Switching a step's Bash through all its settings comes back to the limits it had, such as rg.",
      prompt: "A prompt built by code opens for editing, and the change is saved in the file.",
      inputs: "Running a workflow that needs inputs asks for them first, and Esc goes back without starting it.",
      one_screen: "Enter on a workflow opens this screen from Home and from the library, and the old preview is gone.",
    },
  },
  {
    id: "run",
    screens: "one screen for a run: header, graph, steps, step detail, the full-screen text view, and answering a question the run waits on. The hub's separate live run screen goes away; Enter on a run opens this one",
    result:
      "One run screen for live and finished runs, wherever it is opened from. Panels, switched the same way as on Home: graph, steps, the selected step's text, details. Enter on a running step shows its text arriving, gg and G move and G follows, and tool calls show as used of allowed when there is a limit.",
    points: {
      open: "Enter on a run opens the run screen, and Esc returns to the same row. The hub's old live run screen never appears.",
      running: "Enter on a running step shows what it is doing now. This workflow is running, so use it.",
      run_toggle: "Its panels switch with the number keys and the c popup, as on Home.",
      follow: "In the full-screen text view gg goes to the top, and G to the end.",
    },
  },
  {
    id: "runs",
    screens: "all runs, sessions, the inspector (output, prompt, response, errors) and help",
    result:
      "The full history behind Home's past runs panel, one line per run, with filters in the popup instead of on the screen. Sessions and the inspector follow the same look and the same keys. It is reachable from Home by a plain letter, not only F4. Help shows only the keys of the screen it was opened on.",
    points: {
      all_runs: "All runs opens from Home without a function key, one line per run, and its filters are in the popup.",
      inspector: "The inspector shows a finished step's output, prompt and response.",
      sessions: "Sessions opens from the same places as all runs, with the same look and keys.",
      help: "? shows the keys of the screen it was opened on, and no others.",
      calm: "Beside abtop, all four main screens read as the same kind of program: nothing cramped, cut off, drawn twice or left empty.",
    },
  },
];
const POINTS = Object.assign({}, ...SLICES.map((s) => s.points)) as Record<string, string>;

type Dict = Record<string, unknown>;
type Ctx = WorkflowNodeContext;
type Region = { file: string; from: number; to: number };
type Point = { id: string; works: boolean; saw: string; fix: string; kind: "fix" | "rebuild" | "" };
type Rebuild = { slice: string; why: string };
type Next = { route: string; index: number; queue: Rebuild[] };
const isRecord = (v: unknown): v is Dict => typeof v === "object" && v !== null && !Array.isArray(v);
const text = (v: unknown): v is string => typeof v === "string" && v.trim() !== "";
const fail = (message: string): never => {
  throw new Error(message);
};
const at = (rel: string) => path.join(process.cwd(), rel);
const read = (rel: string) => fs.readFileSync(at(rel), "utf8");
const real = (file: string) => (file.startsWith("abtop/") ? path.join(ABTOP, file.slice(6)) : at(file));
const code = (r: Region) => fs.readFileSync(real(r.file), "utf8").split("\n").slice(r.from - 1, r.to).join("\n");
const git = (args: string[], input?: string) => {
  const r = spawnSync("git", args, { cwd: process.cwd(), input, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  return r.status === 0 ? r.stdout.trim() : fail(`git ${args[0]} failed: ${r.stderr}`);
};
const runDir = (ctx: Ctx) => {
  const dir = path.join(DATA, ctx.state.runId);
  fs.mkdirSync(dir, { recursive: true });
  return dir;
};
const slice = (ctx: Ctx) => SLICES.find((s) => s.id === (ctx.outputs.next as Next).queue[0]?.slice) as Slice;
const why = (ctx: Ctx) => (ctx.outputs.next as Next).queue[0]?.why ?? "";
const sliceOf = (point: string) => (SLICES.find((s) => point in s.points) as Slice).id;
const lastOf = (ctx: Ctx, ...ids: string[]) => (ctx.state.steps as { nodeId: string }[]).map((s) => s.nodeId).filter((id) => ids.includes(id)).at(-1);
const request = () => `${read("docs/hub-panels.md")}\n\n${read("docs/workflow-bench-screens.md")}`;
/** Failures of a step in a row, since Sab was last asked. */
const failures = (ctx: Ctx, id: string) => {
  const steps = ctx.state.steps as { nodeId: string; output?: unknown }[];
  return steps.slice(steps.map((s) => s.nodeId).lastIndexOf("ask") + 1).filter((s) => s.nodeId === id && isRecord(s.output)).reduce((n, s) => ((s.output as Dict).route === "ok" ? 0 : n + 1), 0);
};

function run(line: string, signal: AbortSignal) {
  const [command, ...args] = line.split(" ") as [string, ...string[]];
  return new Promise<{ ok: boolean; out: string }>((resolve) => {
    const child = spawn(command, args, { cwd: process.cwd(), signal, stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    const take = (c: Buffer) => (out = (out + c.toString()).slice(-4_000_000));
    child.stdout.on("data", take);
    child.stderr.on("data", take);
    child.on("error", (e) => resolve({ ok: false, out: `${out}\n${String(e)}` }));
    child.on("close", (code) => resolve({ ok: code === 0, out }));
  });
}
/** The script and cargo both refuse or queue beside another cargo, so let that one end first. */
async function cargoFree(signal: AbortSignal) {
  while (spawnSync("pgrep", ["-x", "cargo"]).status === 0) {
    signal.throwIfAborted();
    await new Promise((r) => setTimeout(r, 5000));
  }
}
/** What went wrong, without the pages of compile lines around it. */
const trouble = (out: string) => {
  const from = [out.search(/^failures:$/m), out.search(/^error/m)].filter((i) => i >= 0);
  return (from.length ? out.slice(Math.min(...from)) : out.slice(-8000)).slice(0, 30_000);
};

async function runTests(signal: AbortSignal) {
  await cargoFree(signal);
  const bad: string[] = [];
  let count = 0;
  for (const line of TESTS) {
    const r = await run(line, signal);
    count += [...r.out.matchAll(/^test result: \w+\. (\d+) passed/gm)].reduce((n, m) => n + Number(m[1]), 0);
    if (!r.ok) bad.push(`$ ${line}\n${trouble(r.out)}`);
  }
  if (bad.length === 0 && count === 0) bad.push("no test ran");
  return { bad, count };
}

const choices = defineHumanChoices({
  more: choice({ label: "Keep going: three more tries" }),
  stop: choice({ label: "Stop: leave the work in the checkout" }),
});

export default defineWorkflow({
  source: import.meta.url,
  name: "hub-tui",
  title: "Hub TUI · every workflow screen",
  startAt: "abtop",
  maxSteps: 150,
  nodes: {
    abtop: action({
      effect: idempotentEffect("hub-tui.abtop"),
      statusDetail: "Get abtop's source",
      timeoutMs: 5 * 60_000,
      run: () => {
        if (git(["status", "--porcelain"])) fail("the checkout has uncommitted changes");
        git(["pull", "--ff-only", "origin", "main"]);
        fs.mkdirSync(DATA, { recursive: true });
        if (!fs.existsSync(path.join(ABTOP, "Cargo.toml"))) git(["clone", "--depth", "1", "https://github.com/graykode/abtop", ABTOP]);
        return { ready: true };
      },
    }),

    prune: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: ["Read", "Edit", "Bash(rg:*)", "Bash(rm crates/:*)", "Bash(git diff:*)"],
      timeoutMs: 45 * 60_000,
      prompt: (ctx) =>
        [
          ...(lastOf(ctx, "kept") ? ["You did the work below. The tests you kept were then run, and this failed:", (ctx.outputs.kept as { trouble: string }).trouble, "For each: delete it if it only pins how a screen looks; correct it if it is out of date; if the program itself is wrong, leave the test as it is and name it in unsure. Never loosen a test to make it pass.", ""] : []),
          "Every workflow screen of the grok-build pager is about to be redesigned. Delete the tests that would fail only because a screen looks different.",
          "Look in crates/codegen/xai-grok-pager/src/views/: workflow_*.rs, action_menu.rs, acpx_modal.rs and acpx_modal/, and in app/dispatch/tests/modes.rs.",
          "- Delete: tests of wording, footers, colors, column positions, which letter does what, and screen snapshots, with their .snap files and helpers nothing else uses.",
          "- Keep: tests of what must still be true after the redesign, such as an edit reaching the file, a run starting with its inputs, an answer reaching the right question, Esc not losing work, and drawing at tiny sizes without a panic. If one of these also pins wording or a key, delete only that line.",
          "Change no code outside tests. Do not compile: the workflow runs the tests you keep.",
        ].join("\n"),
      expectedOutput: '{ "deleted": 0, "kept": 0, "unsure": ["test you were unsure about, and what you did"] }',
      validate: (o) => (isRecord(o) && Number.isInteger(o.deleted) && Number.isInteger(o.kept) && Array.isArray(o.unsure) ? { deleted: o.deleted, kept: o.kept, unsure: o.unsure.map(String) } : fail("submit { deleted, kept, unsure }")),
    }),

    kept: action({
      effect: idempotentEffect("hub-tui.kept"),
      statusDetail: "Run the tests that are left",
      timeoutMs: 60 * 60_000,
      run: async (ctx) => {
        const { bad } = await runTests(ctx.signal);
        const tried = (ctx.state.steps as { nodeId: string }[]).filter((s) => s.nodeId === "kept").length;
        return { route: bad.length && tried < 2 ? "prune" : "next", trouble: bad.join("\n\n") };
      },
    }),

    next: compute({
      run: (ctx) => {
        const now = ctx.outputs.next as Next | undefined;
        const from = lastOf(ctx, "place", "integrate", "review");
        let queue: Rebuild[];
        if (!now || !from) queue = SLICES.map((s) => ({ slice: s.id, why: "" }));
        else if (from === "place") queue = now.queue.slice(1);
        else if (from === "integrate") queue = (ctx.outputs.integrate as { rebuild: Rebuild[] }).rebuild;
        else {
          const bad = (ctx.outputs.review as { points: Point[] }).points.filter((p) => p.kind === "rebuild");
          queue = SLICES.map((s) => ({ slice: s.id, why: bad.filter((p) => sliceOf(p.id) === s.id).map((p) => `${p.id}: ${p.fix}`).join("\n") })).filter((q) => q.why);
        }
        return { route: queue.length ? "scout" : "integrate", index: (now?.index ?? -1) + 1, queue };
      },
    }),

    scout: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: ["Read", "Bash(rg:*)"],
      maxToolCalls: 60,
      timeoutMs: 30 * 60_000,
      prompt: (ctx) => {
        const s = slice(ctx);
        return [
          "Collect what a builder needs to write this change. The builder has no tools and sees only what you pick, so a missing piece becomes a guess.",
          "",
          `# The change: ${s.screens}`,
          s.result,
          ...Object.values(s.points).map((p) => `- ${p}`),
          "",
          ...(why(ctx) ? ["# It was built once and this is missing or wrong. Pick the code as it is now", why(ctx), ""] : []),
          "# What Sab asked for",
          request(),
          "",
          "# Where to look",
          "- crates/codegen/xai-grok-pager/src/views/: workflow_*.rs, action_menu.rs, acpx_modal.rs and acpx_modal/. Earlier slices of this run are already in these files, not compiled yet.",
          `- abtop's source is in ${ABTOP}. Pick how it does its panels, its Config popup and its layout; name those files as abtop/<path>.`,
          "",
          "# Pick",
          "- Every function the builder will change, whole, and the types and import lines it uses.",
          "- Every existing test of behavior this change touches. The builder updates it.",
          ...(JSON.parse(read(".pi/workflows/hub-tui/lessons.json")) as string[]).map((l) => `- ${l}`),
          "",
          "In notes, say how the pieces connect, what must be deleted, and anything the picked code does not show.",
        ].join("\n");
      },
      expectedOutput: '{ "regions": [{ "file": "crates/... or abtop/...", "from": 1, "to": 80 }], "notes": "..." }',
      validate: (o) => {
        if (!isRecord(o) || !text(o.notes) || !Array.isArray(o.regions) || o.regions.length === 0) return fail("submit { regions, notes }");
        const regions = o.regions.map((r: unknown): Region => {
          if (!isRecord(r) || !text(r.file) || !Number.isInteger(r.from) || !Number.isInteger(r.to)) return fail("each region is { file, from, to }");
          if (r.file.includes("..") || !/^(crates|abtop|docs)\//.test(r.file) || !fs.statSync(real(r.file), { throwIfNoEntry: false })?.isFile()) return fail(`not a file: ${r.file}`);
          const lines = fs.readFileSync(real(r.file), "utf8").split("\n").length;
          if ((r.from as number) < 1 || (r.to as number) < (r.from as number) || (r.to as number) > lines) return fail(`${r.file} has lines 1 to ${lines}, not ${r.from} to ${r.to}`);
          return { file: r.file, from: r.from as number, to: r.to as number };
        });
        const size = regions.reduce((n, x) => n + code(x).length, 0);
        if (size > MAX_CODE) return fail(`the picked code is ${size} characters and the builder gets at most ${MAX_CODE}; pick functions, not whole files`);
        return { regions, notes: o.notes };
      },
    }),

    build: agent({
      agent: "claude",
      model: "claude-fable-5-2",
      allowedTools: [],
      timeoutMs: 60 * 60_000,
      prompt: (ctx) => {
        const s = slice(ctx);
        const { regions, notes } = ctx.outputs.scout as { regions: Region[]; notes: string };
        return [
          `Write this change to the grok-build pager, a Rust ratatui program: ${s.screens}.`,
          "",
          s.result,
          ...(s.id === "home"
            ? [
                `Write the panel code first, in its own file, ${PANELS}: switching by number key, sharing the space, the c popup, and remembering what is on per screen. It knows nothing about Home. A screen gives it a name, its panels (key, title, on or off at the start) and how to draw each one. These screens use it after you, written by builders who see only that file:`,
                ...SLICES.slice(1).map((x) => `- ${x.screens}. ${x.result}`),
              ]
            : [`The panels are in ${PANELS}, shown below. Use them; do not write a second version. If this screen needs something they lack, add it there without breaking the screens that use it.`]),
          "",
          "It is done when a person sees this on the screen:",
          ...Object.values(s.points).map((p) => `- ${p}`),
          "",
          "# What Sab asked for",
          request(),
          "",
          ...(why(ctx) ? ["# It was built once. Change what is there so that this is right", why(ctx), ""] : []),
          ...(lastOf(ctx, "scout", "place") === "place" ? [`# Your last reply could not be used: ${(ctx.outputs.place as { problem: string }).problem}. Write the whole reply again`, ""] : []),
          "# Scout's notes",
          notes,
          "",
          ...(fs.existsSync(at(PANELS)) ? [`# The shared panels, whole: ${PANELS}`, read(PANELS), ""] : []),
          "# Current code",
          ...regions.map((r) => `## ${r.file} lines ${r.from}-${r.to}\n${code(r)}`),
          "",
          "# How to answer",
          "Write the complete change: code, wiring, updated tests, and tests for what is new. Put new screens in new files where you can. Tests check what a person can do, not the exact wording on the screen.",
          "Reply with blocks in this form and nothing else, each marker alone on its line:",
          "@@@ NEW crates/path/file.rs",
          "the whole file",
          "@@@ END",
          "@@@ EDIT crates/path/file.rs",
          "@@@ FIND",
          "existing lines, copied exactly, enough of them to occur once in the file",
          "@@@ WITH",
          "the lines that replace them",
          "@@@ END",
          "One EDIT block per place. Do not edit text you were not shown.",
        ].join("\n");
      },
      expectedOutput: assistantMessage(),
    }),

    place: action({
      effect: idempotentEffect("hub-tui.place"),
      statusDetail: "Put the slice in the checkout",
      run: (ctx) => {
        const s = slice(ctx);
        const reply = String(ctx.outputs.build);
        const saved = path.join(runDir(ctx), `${s.id}.txt`);
        fs.writeFileSync(saved, reply);
        fs.writeFileSync(path.join(runDir(ctx), `${s.id}-${(ctx.outputs.next as Next).index}.txt`), reply);
        const earlier = (ctx.outputs.place as { slices: Dict[] } | undefined)?.slices ?? [];
        const placed = new Set<string>();
        const missed: string[] = [];
        const blocks = [...reply.matchAll(/^@@@ (NEW|EDIT) (\S+)[^\n]*\n([\s\S]*?)^@@@ END[^\n]*$/gm)];
        const opened = [...reply.matchAll(/^@@@ (NEW|EDIT) /gm)].length;
        const again = lastOf(ctx, "scout", "place") !== "place";
        const cut = opened > blocks.length;
        // A cut-off reply is not placed at all, so the second try starts from the code Fable was shown.
        if (again && cut) return { route: "build", problem: "it stopped before the last @@@ END", slices: earlier };
        const noPanels = !fs.existsSync(at(PANELS)) && !blocks.some((m) => m[1] === "NEW" && m[2] === PANELS);
        if (again && noPanels) return { route: "build", problem: `it has no @@@ NEW ${PANELS}, which the other screens need`, slices: earlier };
        if (noPanels) missed.push(`${PANELS} was not written`);
        if (cut) missed.push("the reply stopped before its last @@@ END; see the end of the reply");
        for (const m of blocks) {
          const [, kind, file, body] = m as unknown as [string, string, string, string];
          if (!file.startsWith("crates/") || file.includes("..")) {
            missed.push(`${file}: outside crates/`);
            continue;
          }
          if (kind === "NEW") {
            fs.mkdirSync(path.dirname(at(file)), { recursive: true });
            fs.writeFileSync(at(file), body);
            placed.add(file);
            continue;
          }
          const e = /^@@@ FIND[^\n]*\n([\s\S]*?)^@@@ WITH[^\n]*\n([\s\S]*)$/m.exec(body);
          const now = fs.existsSync(at(file)) ? read(file) : "";
          const [find, replace] = [e?.[1] ?? "", e?.[2] ?? ""];
          const i = find ? now.indexOf(find) : -1;
          if (i >= 0 && now.indexOf(find, i + 1) < 0) {
            fs.writeFileSync(at(file), now.slice(0, i) + replace + now.slice(i + find.length));
            placed.add(file);
          } else if (replace && now.includes(replace)) placed.add(file);
          else missed.push(`${file}: ${find.trim().split("\n")[0] ?? "no FIND text"}`);
        }
        if (placed.size === 0) {
          if (again) return { route: "build", problem: `none of it fit the code (${missed.join("; ") || "no @@@ blocks"})`, slices: earlier };
          missed.push("nothing in this reply could be placed");
        }
        return { route: "next", problem: "", slices: [...earlier.filter((x) => x.id !== s.id), { id: s.id, reply: saved, files: [...placed], missed }] };
      },
    }),

    integrate: agent({
      agent: "claude",
      model: "sonnet",
      session: "work",
      allowedTools: ["Read", "Edit", "Write", "Bash(rg:*)", "Bash(rm crates/:*)", "Bash(git diff:*)", "Bash(git status:*)", "Bash(cargo check:*)"],
      timeoutMs: 120 * 60_000,
      prompt: (ctx) => {
        const last = lastOf(ctx, "test", "review");
        const rebuilt = lastOf(ctx, "place", "integrate") === "place" && lastOf(ctx, "integrate") !== undefined;
        const again = ["Fix all of it before you submit: every test and build after this costs minutes. Find the cause before you edit; do not guess.", `Then \`${CHECK}\` until it has no errors, and submit.`];
        if (rebuilt) {
          const fixes = last === "review" ? (ctx.outputs.review as { points: Point[] }).points.filter((p) => p.kind === "fix") : [];
          return ["Fable rebuilt these slices, and they are in the checkout. Connect them again. `missed` are edits that did not fit; the full text is in `reply`.", JSON.stringify((ctx.outputs.place as { slices: Dict[] }).slices, null, 1), ...(fixes.length ? ["Fix these too:", JSON.stringify(fixes, null, 1)] : []), ...(last === "test" ? ["The last test run failed with this, before the rebuild:", (ctx.outputs.test as { trouble: string }).trouble] : []), "", ...again].join("\n");
        }
        if (last === "test") return ["The tests or the build failed. This is everything that failed:", (ctx.outputs.test as { trouble: string }).trouble, "", ...again].join("\n");
        if (last === "review") return ["A reviewer used the program. These do not work yet:", JSON.stringify((ctx.outputs.review as { points: Point[] }).points.filter((p) => p.kind === "fix"), null, 1), "", ...again].join("\n");
        return [
          "Four slices were written without tools and put in this checkout, uncommitted and never compiled. Make them one working program.",
          "",
          "# Slices. `missed` are edits that did not fit; the full text is in `reply`",
          JSON.stringify((ctx.outputs.place as { slices: Dict[] }).slices, null, 1),
          "",
          ...((ctx.outputs.kept as { trouble: string }).trouble ? ["# These failed before the slices were written, so the slices did not cause them. Fix the cause", (ctx.outputs.kept as { trouble: string }).trouble, ""] : []),
          "# What has to work on the screen",
          ...Object.values(POINTS).map((p) => `- ${p}`),
          "",
          "# What Sab asked for",
          request(),
          "",
          "# Work",
          "1. Put in the missed edits, and wire what is not connected: startup, keys, popups, opening a run from every place.",
          `2. \`${CHECK}\` until it has no errors. Read all the errors and fix them together each time.`,
          `3. Every screen uses the panels in ${PANELS}. If one has its own version, move it over.`,
          "4. Remove code nothing uses any more, such as the old preview and live run screens.",
          "You connect things and fix small mistakes. You do not write screens. When a panel, a screen or a whole behavior is missing or wrong, put it in rebuild with what is wrong, and Fable writes it again; you get the result back.",
          "Do not run tests, build or commit: the workflow does that next, once.",
        ].join("\n");
      },
      expectedOutput: '{ "changed": "what you changed", "rebuild": [{ "slice": "home | workflow | run | runs", "why": "what is missing or wrong" }] } with rebuild empty when nothing is',
      validate: (o, ctx) => {
        if (!isRecord(o) || !text(o.changed) || !Array.isArray(o.rebuild)) return fail("submit { changed, rebuild }");
        const rebuild = o.rebuild.map((x: unknown): Rebuild => (isRecord(x) && text(x.why) && SLICES.some((s) => s.id === x.slice) ? { slice: x.slice as string, why: x.why } : fail("each rebuild is { slice, why }")));
        const steps = ctx.state.steps as { nodeId: string; output?: unknown }[];
        const sent = steps.slice(Math.max(...["ask", "review"].map((id) => steps.map((s) => s.nodeId).lastIndexOf(id))) + 1).filter((s) => s.nodeId === "integrate" && isRecord(s.output) && s.output.route === "next").length;
        // Twice at most between reviews, then the reviewer decides on the real screen.
        return { route: rebuild.length && sent < 2 ? "next" : "test", changed: o.changed, rebuild };
      },
    }),

    test: action({
      effect: idempotentEffect("hub-tui.test"),
      statusDetail: "Tests, then the release build",
      timeoutMs: 90 * 60_000,
      run: async (ctx) => {
        const { bad, count } = await runTests(ctx.signal);
        if (bad.length === 0) {
          const r = await run(BUILD, ctx.signal);
          if (!r.ok) bad.push(`$ ${BUILD}\n${trouble(r.out)}`);
        }
        if (bad.length === 0) return { route: "ok", passed: count };
        return { route: failures(ctx, "test") + 1 >= TRIES ? "ask" : "integrate", trouble: bad.join("\n\n") };
      },
    }),

    review: agent({
      agent: "claude",
      model: "opus",
      allowedTools: ["Read", "Bash"],
      timeoutMs: 60 * 60_000,
      prompt: (ctx) =>
        [
          "Use this program and say what works. You did not write it. You have a real terminal; judge only what you see in it, never the code.",
          "",
          "# Open both",
          `- The new build: \`rex window new hub-review -s ${REX_SESSION} --focus=false --keep-open -c ~ --interactive -- env GB_PAGER=${at("target/release/xai-grok-pager")} GB_GROK_ACPX_ACP=${at("target/release/grok-acpx-acp")} ${homedir()}/.grok-hub/scripts/hub/gb acpx\``,
          `- abtop: \`rex window new abtop-review -s ${REX_SESSION} --focus=false --keep-open -- ssh -t sab-air /opt/homebrew/bin/abtop\``,
          "- Type text with `rex send -b <block>`, keys with `rex send-key -b <block>`, and read the screen with `rex capture -b <block>`. Check what has focus before you type letters.",
          `- If Rex session ${REX_SESSION} is gone, use another one from \`rex ls\`.`,
          "- Close both windows when you are done. Do not start, stop or answer any workflow run, and do not edit the program.",
          "",
          "# Try each of these",
          ...Object.entries(POINTS).map(([id, p]) => `- ${id}: ${p}`),
          "",
          "# What Sab asked for",
          request(),
          "",
          `Save the screen that shows each point to ${runDir(ctx)}/<id>.txt, and quote one line of it in saw. Small flaws that do not stop a person go in notes, not in works: false.`,
          "For what does not work, kind is rebuild when a panel, screen or behavior is missing, empty or looks nothing like abtop, and fix when it is there but has a mistake.",
        ].join("\n"),
      expectedOutput: '{ "points": [{ "id": "startup", "works": true, "saw": "a line of its saved screen", "fix": "what is wrong; empty when it works", "kind": "fix | rebuild; empty when it works" }], "notes": ["small flaws"] }',
      validate: (o, ctx) => {
        if (!isRecord(o) || !Array.isArray(o.points)) return fail("submit { points, notes }");
        const built = fs.statSync(at("target/release/xai-grok-pager")).mtimeMs;
        const points = Object.keys(POINTS).map((id): Point => {
          const p = (o.points as unknown[]).find((x) => isRecord(x) && x.id === id) as Dict | undefined;
          if (!p || typeof p.works !== "boolean") return fail(`${id} is missing`);
          if (!p.works) return text(p.fix) && (p.kind === "fix" || p.kind === "rebuild") ? { id, works: false, saw: String(p.saw ?? ""), fix: p.fix, kind: p.kind } : fail(`${id}: say what is wrong, and whether it is a fix or a rebuild`);
          const file = path.join(runDir(ctx), `${id}.txt`);
          if (!fs.existsSync(file) || fs.statSync(file).mtimeMs < built) return fail(`${id}: ${file} is missing or older than this build`);
          return text(p.saw) && fs.readFileSync(file, "utf8").includes(p.saw.trim()) ? { id, works: true, saw: p.saw, fix: "", kind: "" as const } : fail(`${id}: saw is not a line of ${file}`);
        });
        const route = points.every((p) => p.works) ? "ok" : failures(ctx, "review") + 1 >= TRIES ? "ask" : points.some((p) => p.kind === "rebuild") ? "next" : "integrate";
        return { route, points, notes: Array.isArray(o.notes) ? o.notes.map(String) : [] };
      },
    }),

    ask: humanDecision({
      audience: "operator",
      choices,
      request: (ctx) => {
        const review = ctx.outputs.review as { route: string; points: Point[] } | undefined;
        const last = lastOf(ctx, "test", "review");
        const items = review && last === "review" ? review.points.filter((p) => !p.works).map((p) => `${p.id}: ${p.fix}`) : [(ctx.outputs.test as { trouble?: string }).trouble?.slice(0, 1500) ?? ""];
        return {
          title: "Three tries did not fix this",
          subject: { items },
          revision: (ctx.state.steps as { nodeId: string }[]).filter((s) => s.nodeId === "ask").length + 1,
          presentation: { schema: "pi-workflows.decision-presentation.v1", summary: "Everything built so far is in the checkout.", blocks: [{ kind: "bullets" as const, items }] },
        };
      },
    }),

    land: action({
      effect: manualEffect("git.commit-push"),
      run: () => {
        git(["add", "-A", "--", "crates", ":(exclude,glob)**/*.snap.new"]);
        git(["commit", "-F", "-"], "feat(acpx): every workflow screen is panels you switch on and off, in the style of abtop\n\nWritten by the hub-tui workflow; a reviewer used it on the real screen.\n\nCo-authored-by: claude-code fable-5.2\n");
        git(["pull", "--rebase", "origin", "main"]);
        git(["push", "origin", "HEAD:main"]);
        return { commit: git(["rev-parse", "HEAD"]) };
      },
    }),

    install: action({
      effect: manualEffect("fork.install"),
      timeoutMs: 20 * 60_000,
      run: async (ctx) => {
        const r = await run("zsh scripts/install-fork.sh --no-build", ctx.signal);
        if (!r.ok) fail(`main has the change, but the install failed:\n${r.out.slice(-4000)}`);
        return { installed: r.out.split("\n").filter((l) => l.includes(" matches here and on ")), notes: (ctx.outputs.review as { notes: string[] }).notes };
      },
    }),

    resume: compute({
      run: (ctx) => ({ route: lastOf(ctx, "test", "review") === "review" && (ctx.outputs.review as { points: Point[] }).points.some((p) => p.kind === "rebuild") ? "next" : "integrate" }),
    }),

    stopped: compute({ run: () => ({ stopped: true }) }),
  },
  edges: [
    { from: "abtop", to: "prune" },
    { from: "prune", to: "kept" },
    { from: "kept", switch: { on: "$.route", cases: { next: "next", prune: "prune" } } },
    { from: "next", switch: { on: "$.route", cases: { scout: "scout", integrate: "integrate" } } },
    { from: "scout", to: "build" },
    { from: "build", to: "place" },
    { from: "place", switch: { on: "$.route", cases: { next: "next", build: "build" } } },
    { from: "integrate", switch: { on: "$.route", cases: { test: "test", next: "next" } } },
    { from: "test", switch: { on: "$.route", cases: { ok: "review", integrate: "integrate", ask: "ask" } } },
    { from: "review", switch: { on: "$.route", cases: { ok: "land", integrate: "integrate", next: "next", ask: "ask" } } },
    humanDecisionEdge({ from: "ask", choices, cases: { more: "resume", stop: "stopped" } }),
    { from: "resume", switch: { on: "$.route", cases: { next: "next", integrate: "integrate" } } },
    { from: "land", to: "install" },
  ],
});
