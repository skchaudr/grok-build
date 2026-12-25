// Rebuild every workflow screen in grok acpx in the style of abtop, use it on the real screen, install it on both Macs.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { action, agent, assistantMessage, compute, defineWorkflow, idempotentEffect, manualEffect, type WorkflowNodeContext } from "@osolmaz/pi-workflows";

/**
 *   abtop       get abtop's source
 *   For each of home, workflow, run, runs:
 *     scout     Sonnet picks the code, and how abtop does it
 *     build     Fable writes it, no tools; press M to watch
 *     place     puts it in the checkout
 *   integrate   Sonnet connects it all; may send missing pieces back to Fable once
 *   check       the release build, then 25 seconds of Bombadil; only a failed build goes back to Sonnet
 *   review      Opus uses it beside abtop; only crashes, lost work and blocked basics go back, once
 *   land        commit and push main
 *   install     both Macs
 *   stopped     the second review still found a blocker; nothing is pushed
 *
 * The pager's test suite is not compiled or run here: 12,000 tests, nearly all upstream's, that found no real bug.
 */

const DATA = path.join(homedir(), ".pi/agent/workflows/hub-tui");
const ABTOP = path.join(DATA, "abtop");
const PANELS = "crates/codegen/xai-grok-pager/src/views/panels.rs";
const READ_TOOLS = ["Read", "Grep", "Glob", "Bash(rg:*)"];
const REVIEW_TOOLS = ["Read", "Grep", "Glob", "Bash"];
const TOOLS = ["Read", "Edit", "Write", "Bash", "Grep", "Glob"];
const BUILD = ["build", "--release", "--locked", "-p", "xai-grok-pager-bin", "-p", "xai-grok-traces"];
const SPEC = "tests/bombadil/grok-acpx.spec.ts";
const SHIP_BAR = "Only these go back: it crashes, it loses or overwrites someone's work, or a basic job is impossible (finding, opening, editing or running a workflow, or following a run). Everything else ships and goes in leftovers. No program is free of bugs, so do not look for zero.";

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

type Dict = Record<string, any>;
type Ctx = WorkflowNodeContext;
type Todo = { slice: string; what: string };
const at = (rel: string) => path.join(process.cwd(), rel);
const read = (rel: string) => fs.readFileSync(at(rel), "utf8");
const out = (ctx: Ctx, id: string) => (ctx.outputs[id] ?? {}) as Dict;
const list = (v: unknown) => (Array.isArray(v) ? v : []) as any[];
const lastOf = (ctx: Ctx, ...ids: string[]) => (ctx.state.steps as { nodeId: string }[]).map((s) => s.nodeId).filter((id) => ids.includes(id)).at(-1);
const request = () => `# What Sab asked for\n${read("docs/hub-panels.md")}\n\n${read("docs/workflow-bench-screens.md")}`;
const slice = (ctx: Ctx) => SLICES.find((s) => s.id === out(ctx, "next").queue[0].slice) as Slice;
const what = (ctx: Ctx) => out(ctx, "next").queue[0].what as string;
const fail = (message: string): never => {
  throw new Error(message);
};
const sliceIds = SLICES.map((s) => s.id);
const forFable = (v: unknown): Todo[] => {
  const items = list(v);
  for (const x of items) {
    const id = typeof x?.slice === "string" ? x.slice.trim().toLowerCase() : "";
    if (!sliceIds.includes(id) || typeof x?.what !== "string" || !x.what.trim()) {
      fail(`each fable item needs slice (${sliceIds.join(" | ")}) and non-empty what`);
    }
  }
  return SLICES.map((s) => ({
    slice: s.id,
    what: items
      .filter((x) => String(x.slice).trim().toLowerCase() === s.id)
      .map((x) => String(x.what).trim())
      .join("\n"),
  })).filter((t) => t.what);
};
/** The picked lines, or nothing where the pick does not exist. */
const realPath = (file: string) => (file.startsWith("abtop/") ? path.join(ABTOP, file.slice(6)) : at(file));
const code = (r: Dict) => {
  const real = realPath(String(r.file));
  return fs.statSync(real, { throwIfNoEntry: false })?.isFile() ? fs.readFileSync(real, "utf8").split("\n").slice(Math.max(0, Number(r.from) - 1), Number(r.to)).join("\n") : "";
};
const git = (...args: string[]) => spawnSync("git", args, { cwd: process.cwd(), encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
const gitOk = (...args: string[]) => {
  const r = git(...args);
  if (r.status !== 0) fail(`git ${args[0]} failed: ${(r.stderr || r.stdout).trim()}`);
  return r;
};

function run(command: string, args: string[], signal: AbortSignal) {
  return new Promise<{ ok: boolean; out: string }>((resolve) => {
    const child = spawn(command, args, { cwd: process.cwd(), signal, stdio: ["ignore", "pipe", "pipe"] });
    let all = "";
    const take = (c: Buffer) => (all = (all + c.toString()).slice(-4_000_000));
    child.stdout.on("data", take);
    child.stderr.on("data", take);
    child.on("error", (e) => resolve({ ok: false, out: `${all}\n${String(e)}` }));
    child.on("close", (status) => resolve({ ok: status === 0, out: all }));
  });
}
/** What went wrong, without the pages of compile lines around it. */
const trouble = (text: string) => {
  const i = text.search(/^error/m);
  return (i >= 0 ? text.slice(i) : text.slice(-8000)).slice(0, 24_000);
};
/** How often `from` was followed directly by `to`. */
const went = (ctx: Ctx, from: string, to: string) => {
  const ids = (ctx.state.steps as { nodeId: string }[]).map((s) => s.nodeId);
  return ids.filter((id, i) => id === from && ids[i + 1] === to).length;
};
const reviewed = (ctx: Ctx) => (ctx.state.steps as { nodeId: string }[]).some((s) => s.nodeId === "review");
async function cargoFree(signal: AbortSignal) {
  while (spawnSync("pgrep", ["-x", "cargo"]).status === 0) {
    signal.throwIfAborted();
    await new Promise((resolve) => setTimeout(resolve, 4000));
  }
}
/** Bombadil presses keys in the built program for 25 seconds, in a throwaway home. What it finds is a note for Opus. */
async function fuzz(signal: AbortSignal) {
  const root = fs.mkdtempSync("/tmp/bombadil-hub-tui-");
  try {
    const demo = path.join(root, "repos/demo");
    fs.mkdirSync(path.join(demo, ".pi/workflows"), { recursive: true });
    fs.writeFileSync(
      path.join(demo, ".pi/workflows/alpha.workflow.ts"),
      [
        'import { agent, defineWorkflow } from "@osolmaz/pi-workflows";',
        "export default defineWorkflow({",
        "  source: import.meta.url,",
        '  name: "alpha",',
        '  title: "Alpha demo",',
        '  startAt: "step1",',
        "  nodes: {",
        '    step1: agent({ agent: "claude", model: "sonnet", allowedTools: ["Read"], prompt: () => "Read file", expectedOutput: \'{ "ok": true }\' }),',
        "  },",
        "  edges: [],",
        "});",
      ].join("\n"),
    );
    const start = `cd ${demo} && exec env -u PAGER HOME=${root} ${at("target/release/xai-grok-pager")} --agent-cmd ${at("target/release/grok-acpx-acp")}`;
    const spec = fs.existsSync(at(SPEC)) ? ["--specification", at(SPEC)] : [];
    const limits = ["--exit-on-violation", "--columns", "100", "--rows", "32", "--time-limit-fuzz", "25s", "--time-limit-run", "8s"];
    const r = await run("bombadil", ["terminal", "fuzz", ...spec, ...limits, "--output-path", path.join(root, "fuzz.bin"), "--", "sh", "-c", start], signal);
    if (r.ok) return "Bombadil found nothing.";
    const made = (f: string) => fs.statSync(path.join(root, f)).mtimeMs;
    const trace = fs.readdirSync(root).filter((f) => /^fuzz.*\.bin$/.test(f)).sort((a, b) => made(a) - made(b)).at(-1);
    const screen = trace ? spawnSync("bombadil", ["trace", path.join(root, trace), "--screen"], { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 }).stdout ?? "" : "";
    return `Bombadil stopped on a problem, or could not run.\n${r.out.slice(-8000)}${screen ? `\n\nLast screens:\n${screen.slice(-6000)}` : ""}`;
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
}

export default defineWorkflow({
  source: import.meta.url,
  name: "hub-tui",
  title: "Hub TUI · every workflow screen",
  startAt: "abtop",
  // Three rounds of four screens with a rewrite each, plus failed builds, fit in this. A step's timeoutMs null is no limit.
  maxSteps: 120,
  nodes: {
    abtop: action({
      effect: idempotentEffect("hub-tui.abtop"),
      statusDetail: "Get abtop's source",
      timeoutMs: null,
      run: () => {
        gitOk("pull", "--ff-only", "origin", "main");
        fs.mkdirSync(DATA, { recursive: true });
        if (!fs.existsSync(ABTOP)) gitOk("clone", "--depth", "1", "https://github.com/graykode/abtop", ABTOP);
        return { abtop: ABTOP };
      },
    }),

    next: compute({
      run: (ctx) => {
        const from = lastOf(ctx, "place", "integrate", "review");
        const queue: Todo[] = !from ? SLICES.map((s) => ({ slice: s.id, what: "" })) : from === "place" ? out(ctx, "next").queue.slice(1) : out(ctx, from).fable;
        return { route: queue.length ? "scout" : "integrate", queue };
      },
    }),

    scout: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: READ_TOOLS,
      timeoutMs: null,
      prompt: (ctx) => {
        const s = slice(ctx);
        return [
          "Collect what a builder needs to write this change. The builder has no tools and sees only what you pick, so a missing piece becomes a guess.",
          "",
          `# The change: ${s.screens}`,
          s.result,
          ...Object.values(s.points).map((p) => `- ${p}`),
          ...(what(ctx) ? ["", "# It was built once, and this is missing or wrong", what(ctx)] : []),
          "",
          request(),
          "",
          "# Where to look",
          "- crates/codegen/xai-grok-pager/src/views/: workflow_*.rs, action_menu.rs, acpx_modal.rs and acpx_modal/. Earlier parts of this run are already in there, not compiled yet.",
          `- abtop's source is in ${ABTOP}: how it does its panels, its Config popup and its layout. Name those files as abtop/<path>.`,
          "",
          "Pick the functions the builder will change, whole, with the types and import lines they use. Known from earlier runs:",
          ...(JSON.parse(read(".pi/workflows/hub-tui/lessons.json")) as string[]).map((l) => `- ${l}`),
          "In notes, say how the pieces connect, what the change replaces, and anything the picked code does not show.",
        ].join("\n");
      },
      expectedOutput: '{ "regions": [{ "file": "crates/... or abtop/...", "from": 1, "to": 80 }], "notes": "..." }',
      validate: (o) => {
        const said = (o ?? {}) as Dict;
        const regions = list(said.regions);
        if (!regions.length) fail("submit non-empty regions");
        const checked = regions.map((r) => {
          const file = typeof r?.file === "string" ? r.file.trim() : "";
          const from = Number(r?.from);
          const to = Number(r?.to);
          if (!file || file.includes("..") || !Number.isInteger(from) || !Number.isInteger(to)) fail("each region needs { file, from, to }");
          const real = realPath(file);
          if (!fs.statSync(real, { throwIfNoEntry: false })?.isFile()) fail(`not a file: ${file}`);
          const lines = fs.readFileSync(real, "utf8").split("\n").length;
          if (from < 1 || to < from || to > lines) fail(`${file} has lines 1..${lines}, not ${from}..${to}`);
          return { file, from, to };
        });
        return { regions: checked, notes: String(said.notes ?? "") };
      },
    }),

    build: agent({
      agent: "claude",
      model: "claude-fable-5-2",
      allowedTools: [],
      timeoutMs: null,
      prompt: (ctx) => {
        const s = slice(ctx);
        const { regions, notes } = out(ctx, "scout");
        return [
          `Write this change to the grok-build pager, a Rust ratatui program: ${s.screens}.`,
          "",
          s.result,
          ...Object.values(s.points).map((p) => `- ${p}`),
          "",
          ...(what(ctx) ? ["# It was built once. Change what is there so that this is right", what(ctx), ""] : []),
          ...(lastOf(ctx, "scout", "place") === "place" ? [`# Your last reply could not be placed: ${String(out(ctx, "place").problem ?? "")}. Write the whole reply again.`, ""] : []),
          ...(s.id === "home"
            ? [
                `The panels are shared by all four screens, so put them in their own file, ${PANELS}: switching by number key, sharing the space, the c popup, and remembering what is on per screen. These screens use it after you:`,
                ...SLICES.slice(1).map((x) => `- ${x.screens}. ${x.result}`),
              ]
            : [`Use the shared panels in ${PANELS}, shown below. Add to them if this screen needs more.`]),
          "",
          request(),
          "",
          "# Scout's notes",
          String(notes ?? ""),
          "",
          ...(fs.existsSync(at(PANELS)) ? [`# ${PANELS}, whole`, read(PANELS), ""] : []),
          "# Current code",
          ...list(regions).map((r) => `## ${r.file} lines ${r.from}-${r.to}\n${code(r)}`),
          "",
          "# How to answer",
          "Write the complete change: code and wiring. No tests: they are not run. New screens go in new files where that fits.",
          "The workflow reads your reply as blocks, each marker alone on its line:",
          "@@@ NEW crates/path/file.rs",
          "the whole file",
          "@@@ END",
          "@@@ EDIT crates/path/file.rs",
          "@@@ FIND",
          "existing lines, copied exactly, enough of them to occur once in the file",
          "@@@ WITH",
          "the lines that replace them",
          "@@@ END",
          "One EDIT block per place.",
        ].join("\n");
      },
      expectedOutput: assistantMessage(),
    }),

    place: action({
      effect: idempotentEffect("hub-tui.place"),
      statusDetail: "Put it in the checkout",
      timeoutMs: null,
      run: (ctx) => {
        const id = slice(ctx).id;
        const reply = String(ctx.outputs.build);
        const dir = path.join(DATA, ctx.state.runId);
        const saved = path.join(dir, `${(ctx.state.steps as unknown[]).length}-${id}.txt`);
        fs.mkdirSync(dir, { recursive: true });
        fs.writeFileSync(saved, reply);
        const waiting = lastOf(ctx, "place", "integrate") === "place" ? list(out(ctx, "place").parts) : [];
        const blocks = [...reply.matchAll(/^@@@ (NEW|EDIT) (\S+)[^\n]*\n([\s\S]*?)^@@@ END[^\n]*$/gm)];
        const opened = [...reply.matchAll(/^@@@ (NEW|EDIT) /gm)].length;
        const again = lastOf(ctx, "scout", "place") !== "place";
        if (again && opened > blocks.length) return { route: "build", problem: "reply stopped before the last @@@ END", parts: waiting };
        if (again && id === "home" && !fs.existsSync(at(PANELS)) && !blocks.some((m) => m[1] === "NEW" && m[2] === PANELS)) {
          return { route: "build", problem: `missing @@@ NEW ${PANELS}, which the other screens need`, parts: waiting };
        }
        let placed = 0;
        const misfits: string[] = [];
        for (const m of blocks) {
          const [, kind, file, body] = m as unknown as [string, string, string, string];
          if (!file.startsWith("crates/") || file.includes("..")) {
            misfits.push(`${file}: outside crates/`);
            continue;
          }
          const now = fs.existsSync(at(file)) ? read(file) : "";
          const e = /^@@@ FIND[^\n]*\n([\s\S]*?)^@@@ WITH[^\n]*\n([\s\S]*)$/m.exec(body);
          const [find, replace] = [e?.[1] ?? "", e?.[2] ?? ""];
          const i = find ? now.indexOf(find) : -1;
          if (kind === "NEW") {
            fs.mkdirSync(path.dirname(at(file)), { recursive: true });
            fs.writeFileSync(at(file), body);
            placed += 1;
          } else if (i >= 0 && now.indexOf(find, i + 1) < 0) {
            fs.writeFileSync(at(file), now.slice(0, i) + replace + now.slice(i + find.length));
            placed += 1;
          } else if (replace && now.includes(replace)) {
            placed += 1;
          } else {
            misfits.push(`${file}: ${find.trim().split("\n")[0]}`);
          }
        }
        if (placed === 0 && again) return { route: "build", problem: `nothing in the reply could be placed (${misfits.join("; ") || "no @@@ blocks"})`, parts: waiting };
        return { route: "next", problem: "", parts: [...waiting, { part: id, reply: saved, misfits }] };
      },
    }),

    integrate: agent({
      agent: "claude",
      model: "sonnet",
      session: "work",
      allowedTools: TOOLS,
      timeoutMs: null,
      prompt: (ctx) => {
        const last = lastOf(ctx, "check", "review");
        return [
          ...(lastOf(ctx, "place", "integrate") === "place"
            ? ["Fable wrote these parts without tools, and they are in the checkout, not compiled yet. Connect them into one working program. `misfits` are edits that did not fit; the full text is in `reply`.", JSON.stringify(out(ctx, "place").parts, null, 1), ""]
            : []),
          ...(last === "check" && out(ctx, "check").trouble ? ["The release build failed with this:", out(ctx, "check").trouble, ""] : []),
          ...(last === "review" && list(out(ctx, "review").sonnet).length ? ["Opus used the program and found these mistakes:", ...list(out(ctx, "review").sonnet).map((x) => `- ${typeof x === "string" ? x : JSON.stringify(x)}`), ""] : []),
          ...(lastOf(ctx, "integrate") ? [] : ["# What should work on the screen", ...SLICES.flatMap((s) => Object.values(s.points)).map((p) => `- ${p}`), "", request(), ""]),
          "Fix everything together, then compile, so there are few compiles. `cargo check -p xai-grok-pager -p xai-grok-pager-bin` is the quick one. The workflow runs the release build after you.",
          "Do not compile, run, write or repair tests, and leave the existing test code alone.",
          `All four screens share the panels in ${PANELS}. The old preview and the hub's live run screen are replaced, so they can go.`,
          went(ctx, "integrate", "next")
            ? "Fable has already had its second try, so leave fable empty. Fix what you can, and put the rest in leftovers."
            : `If a whole screen or panel is missing or unusable, put it in fable and Fable writes it. You can do this once in the run. ${SHIP_BAR}`,
        ].join("\n");
      },
      expectedOutput: '{ "changed": "what you changed", "fable": [{ "slice": "home | workflow | run | runs", "what": "what is missing or unusable" }], "leftovers": ["..."] }',
      validate: (o, ctx) => {
        const said = (o ?? {}) as Dict;
        const asked = forFable(said.fable);
        const fable = went(ctx, "integrate", "next") ? [] : asked;
        const leftovers = [...list(said.leftovers), ...(fable.length ? [] : asked.map((t) => `${t.slice}: ${t.what}`))];
        return { route: fable.length ? "next" : "check", changed: String(said.changed ?? ""), fable, leftovers };
      },
    }),

    check: action({
      effect: idempotentEffect("hub-tui.check"),
      statusDetail: "Release build, then 25s of Bombadil",
      timeoutMs: null,
      run: async (ctx) => {
        await cargoFree(ctx.signal);
        const built = await run("cargo", BUILD, ctx.signal);
        if (!built.ok) return { route: "integrate", trouble: trouble(built.out), bombadil: "" };
        return { route: "review", trouble: "", bombadil: await fuzz(ctx.signal) };
      },
    }),

    review: agent({
      agent: "claude",
      model: "opus",
      allowedTools: REVIEW_TOOLS,
      timeoutMs: null,
      prompt: (ctx) =>
        [
          "Use this program the way Sab would, beside abtop, and say what is wrong with it. Judge what you see on the screen. Do not edit code or start/stop/answer any workflow run.",
          "",
          `- The new build: \`rex window new hub-review -s 4612c3 --focus=false --keep-open -c ${homedir()} --interactive -- env GB_PAGER=${at("target/release/xai-grok-pager")} GB_GROK_ACPX_ACP=${at("target/release/grok-acpx-acp")} ${homedir()}/.grok-hub/scripts/hub/gb acpx\``,
          "- abtop: `rex window new abtop-review -s 4612c3 --focus=false --keep-open -- ssh -t sab-air /opt/homebrew/bin/abtop`",
          "- `rex send -b <block>` types text, `rex send-key -b <block>` presses a key, `rex capture -b <block>` reads the screen. `rex ls` lists the sessions if that one is gone. Close both windows after.",
          `- Save at least one captured screen from this build to ${path.join(DATA, ctx.state.runId, "review.txt")}.`,
          "- The run you see as live is this workflow.",
          "",
          "# What should work",
          ...SLICES.flatMap((s) => [`## ${s.id}`, ...Object.values(s.points).map((p) => `- ${p}`)]),
          "",
          request(),
          "",
          "# What Bombadil found in 25 seconds of random keys. You decide whether any of it is a real bug",
          String(out(ctx, "check").bombadil ?? ""),
          "",
          "# When it ships",
          SHIP_BAR,
          "Of what goes back: in fable, put a screen that is missing or unusable as a whole. In sonnet, put the other blockers. With both empty, it is installed.",
          reviewed(ctx)
            ? "This is the last review. If anything is in fable or sonnet, the run stops and nothing is installed."
            : "There is one round of fixes after this, then a last review.",
        ].join("\n"),
      expectedOutput: '{ "fable": [{ "slice": "home | workflow | run | runs", "what": "..." }], "sonnet": ["..."], "leftovers": ["..."] }',
      validate: (o, ctx) => {
        const said = (o ?? {}) as Dict;
        const [fable, sonnet, leftovers] = [forFable(said.fable), list(said.sonnet), list(said.leftovers)];
        if (fable.length === 0 && sonnet.length === 0) {
          const proof = path.join(DATA, ctx.state.runId, "review.txt");
          const built = fs.statSync(at("target/release/xai-grok-pager"), { throwIfNoEntry: false })?.mtimeMs ?? 0;
          if (!fs.existsSync(proof) || fs.statSync(proof).mtimeMs < built || !fs.readFileSync(proof, "utf8").trim()) {
            fail(`save a live screen capture from this build to ${proof} before approving`);
          }
        }
        return { route: !fable.length && !sonnet.length ? "land" : reviewed(ctx) ? "stopped" : "next", fable, sonnet, leftovers };
      },
    }),

    land: action({
      effect: manualEffect("git.commit-push"),
      timeoutMs: null,
      run: () => {
        gitOk("add", "-A", "--", "crates", ":(exclude,glob)**/*.snap.new");
        gitOk("commit", "-m", "feat(acpx): every workflow screen is panels you switch on and off, in the style of abtop", "-m", "Written by the hub-tui workflow; Opus used it on the real screen.", "-m", "Co-authored-by: claude-code fable-5.2");
        const pull = gitOk("pull", "--rebase", "--autostash", "origin", "main");
        const push = gitOk("push", "origin", "HEAD:main");
        return { commit: gitOk("rev-parse", "HEAD").stdout.trim(), pushed: true, said: `${pull.stderr}\n${push.stderr}`.trim() };
      },
    }),

    install: action({
      effect: manualEffect("fork.install"),
      timeoutMs: null,
      run: async (ctx) => {
        // Without --no-build: landing pulled in GitHub's main, so the installer builds what was pushed.
        await cargoFree(ctx.signal);
        const r = await run("zsh", ["scripts/install-fork.sh"], ctx.signal);
        if (!r.ok) fail(`main was pushed, but install failed:\n${r.out.slice(-4000)}`);
        return { installed: true, said: r.out.slice(-4000), land: out(ctx, "land"), leftovers: [...list(out(ctx, "integrate").leftovers), ...list(out(ctx, "review").leftovers)] };
      },
    }),

    stopped: compute({
      run: (ctx) => ({ installed: false, why: "The last review still found a blocker. The work is in the checkout, not committed.", review: out(ctx, "review") }),
    }),
  },
  edges: [
    { from: "abtop", to: "next" },
    { from: "next", switch: { on: "$.route", cases: { scout: "scout", integrate: "integrate" } } },
    { from: "scout", to: "build" },
    { from: "build", to: "place" },
    { from: "place", switch: { on: "$.route", cases: { next: "next", build: "build" } } },
    { from: "integrate", switch: { on: "$.route", cases: { next: "next", check: "check" } } },
    { from: "check", switch: { on: "$.route", cases: { integrate: "integrate", review: "review" } } },
    { from: "review", switch: { on: "$.route", cases: { next: "next", land: "land", stopped: "stopped" } } },
    { from: "land", to: "install" },
  ],
});
