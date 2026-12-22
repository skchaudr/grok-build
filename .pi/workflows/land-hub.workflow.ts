// Put the built bench-hub slices together: place, wire, test, review, repair, land on main, build, install. Needs a clean checkout.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { action, agent, compute, defineWorkflow, idempotentEffect, manualEffect, type WorkflowNodeContext } from "@osolmaz/pi-workflows";

/**
 *   place            write every slice's new files and edits into the checkout (action)
 *   integrate work   wire the slices, make them compile, make the tests pass
 *   verify           the workflow runs the same checks itself (action); a failure goes back to integrate, 3 at most
 *   review    fresh  read the diff against Sab's words and the approved screens
 *   repair    work   on a fail, fix the findings in place, then integrate again; 2 rounds at most
 *   land             commit every change and push main (action)
 *   install          one release build, installed on this Mac and on sab-air, checksums compared (action)
 */

const HUB = ".pi/workflows/bench-hub";
const OUT = path.join(homedir(), ".pi/agent/workflows/bench-hub");
const MAX_VERIFY_FAILURES = 3;
const MAX_REPAIR_ROUNDS = 2;
const TRAILER = "Co-authored-by: claude-code sonnet-5.6";
const TESTS = [
  "cargo test --release -p xai-grok-pager --lib views::workflow_",
  "cargo test --release -p xai-grok-pager --lib views::acpx_modal",
  "cargo test --release -p xai-grok-pager --lib app::dispatch::tests::modes",
  "cargo test --release -p xai-grok-pager-bin --bin grok-acpx-acp",
];
const CHECK = "cargo check -p xai-grok-pager -p xai-grok-pager-bin";
const WORK_TOOLS = ["Read", "Edit", "Write", "Bash(rg:*)", "Bash(git diff:*)", "Bash(cargo check:*)", "Bash(cargo test:*)"];

type Dict = Record<string, unknown>;
type Ctx = WorkflowNodeContext;
type Built = { id: string; newFiles: { path: string; text: string }[]; edits: { path: string; find: string; replace: string }[]; notes: string };
type Hub = { slices: { id: string; title: string; result: string; check: string; newFiles: string[]; editsFiles: string[] }[]; wiring: Record<string, string[]> };

const isRecord = (v: unknown): v is Dict => typeof v === "object" && v !== null && !Array.isArray(v);
const text = (v: unknown): v is string => typeof v === "string" && v.trim() !== "";
const fail = (message: string): never => {
  throw new Error(message);
};
const clip = (s: string, n = 6000) => (s.length > n ? `...${s.slice(s.length - n)}` : s);
const at = (rel: string) => path.join(process.cwd(), rel);
const read = (rel: string) => fs.readFileSync(at(rel), "utf8");
const hub = () => JSON.parse(read(`${HUB}/slices.json`)) as Hub;
const known = () => new Set(read(`${HUB}/known-failures.txt`).split("\n").map((l) => l.trim()).filter(Boolean));
const times = (ctx: Ctx, id: string, ok: (o: Dict) => boolean) =>
  (ctx.state.steps as { nodeId: string; outcome: string; output?: unknown }[]).filter((s) => s.nodeId === id && s.outcome === "ok" && isRecord(s.output) && ok(s.output)).length;

function git(args: string[], input?: string) {
  const r = spawnSync("git", args, { cwd: process.cwd(), input, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  return { ok: r.status === 0, out: (r.stdout ?? "").trim(), err: `${r.stderr ?? ""}${r.error ? String(r.error) : ""}`.trim() };
}

function run(line: string, signal: AbortSignal) {
  const [command, ...args] = line.split(" ") as [string, ...string[]];
  return new Promise<{ ok: boolean; out: string }>((resolve) => {
    const child = spawn(command, args, { cwd: process.cwd(), signal, stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    const take = (chunk: Buffer) => {
      out = (out + chunk.toString()).slice(-2_000_000);
    };
    child.stdout.on("data", take);
    child.stderr.on("data", take);
    child.on("error", (e) => resolve({ ok: false, out: `${out}\n${String(e)}` }));
    child.on("close", (code) => resolve({ ok: code === 0, out }));
  });
}

const sliceList = () =>
  hub()
    .slices.map((s) => `## ${s.id}: ${s.title}\n${s.result}\nWorks when: ${s.check}\nFiles: ${s.newFiles.concat(s.editsFiles).join(", ")}`)
    .join("\n\n");

export default defineWorkflow({
  name: "land-hub",
  title: "Workflow hub · integrate, review, land",
  startAt: "place",
  maxSteps: 60,
  nodes: {
    place: action({
      effect: manualEffect("bench-hub.place"),
      run: () => {
        const owner = new Map<string, string>();
        const files = new Map<string, string>();
        const notes: Dict = {};
        for (const { id } of hub().slices) {
          const file = path.join(OUT, `${id}.json`);
          if (!fs.existsSync(file)) fail(`slice ${id} has not been built: ${file} is missing`);
          const built = JSON.parse(fs.readFileSync(file, "utf8")) as Built;
          notes[id] = built.notes;
          for (const p of new Set([...built.newFiles, ...built.edits].map((x) => x.path))) {
            if (owner.has(p)) fail(`${p} is changed by both ${owner.get(p)} and ${id}`);
            owner.set(p, id);
          }
          for (const f of built.newFiles) files.set(f.path, f.text.endsWith("\n") ? f.text : `${f.text}\n`);
          for (const e of built.edits) {
            const now = files.get(e.path) ?? read(e.path);
            const i = now.indexOf(e.find);
            if (i < 0 || now.indexOf(e.find, i + 1) >= 0) fail(`${id}: an edit in ${e.path} no longer matches exactly once: ${e.find.slice(0, 120)}`);
            files.set(e.path, now.slice(0, i) + e.replace + now.slice(i + e.find.length));
          }
        }
        // Everything is worked out before the first write, so a failure above leaves the checkout as it was.
        for (const [p, body] of files) {
          fs.mkdirSync(path.dirname(at(p)), { recursive: true });
          fs.writeFileSync(at(p), body);
        }
        const add = git(["add", "--intent-to-add", "--", ...files.keys()]);
        if (!add.ok) fail(`git add failed: ${add.err}`);
        return { files: [...files.keys()], notes };
      },
    }),

    integrate: agent({
      agent: "claude",
      model: "sonnet",
      session: "work",
      allowedTools: WORK_TOOLS,
      maxToolCalls: 200,
      timeoutMs: 120 * 60_000,
      prompt: (ctx) => {
        const { outputs } = ctx;
        const verify = outputs.verify as { ok?: boolean; command?: string; failed?: string[]; tail?: string } | undefined;
        const repaired = outputs.repair !== undefined;
        if (verify?.ok === false || repaired) {
          return [
            "Make the change compile and pass the tests again, then submit.",
            ...(verify?.ok === false ? ["The workflow ran the checks itself and this failed:", `command: ${verify.command}`, `failed tests: ${(verify.failed ?? []).join(", ") || "none listed"}`, clip(verify.tail ?? "")] : []),
            "Commands, as before:",
            CHECK,
            ...TESTS,
          ].join("\n");
        }
        return [
          "You are the integrator. Builders without tools wrote the slices below side by side; their files are in this checkout, uncommitted, and nothing has been compiled. Make them one working feature.",
          "",
          read("docs/workflow-bench-screens.md"),
          "",
          "# Slices",
          sliceList(),
          "",
          "# Wiring left to you",
          ...Object.entries(hub().wiring).flatMap(([area, items]) => items.map((w) => `- (${area}) ${w}`)),
          "- (all) Enter on a workflow in Home opens the Bench, `n` opens an empty one, `r` in the Bench runs it through the launch path that exists today, inputs included.",
          "- (all) What F5 could do before stays reachable: preview, inputs, launch, live run, replay, inspector.",
          "",
          "# Builders' notes",
          JSON.stringify((outputs.place as { notes: unknown }).notes, null, 1),
          "",
          "# Work",
          `1. \`${CHECK}\` until it is clean of errors.`,
          "2. The tests, in release:",
          ...TESTS.map((t) => `   ${t}`),
          `   Failures listed in ${HUB}/known-failures.txt were there before; leave them. Never weaken or skip a test. When a snapshot changed because the screen was meant to change, read the .snap.new file, judge it against the approved screens, and update the .snap to match.`,
          "3. Add one test that goes Home, Enter, Bench, Enter, popup, change a call limit, save, and reads the change back from a temporary workflow file.",
          "Do not commit, and do not build the release binaries. Keep the screens as calm as the approved ones; if a builder added more, take it out.",
        ].join("\n");
      },
      expectedOutput: '{ "wired": ["what now works, with its key"], "changed": "what you changed in the builders\' code", "unfinished": ["anything not working; empty when none"] }',
      validate: (output) => {
        if (!isRecord(output) || !Array.isArray(output.wired) || output.wired.length === 0 || !Array.isArray(output.unfinished)) {
          return fail("submit { wired: [...], changed, unfinished: [...] }");
        }
        return { wired: output.wired, changed: String(output.changed ?? ""), unfinished: output.unfinished };
      },
    }),

    verify: action({
      effect: idempotentEffect("cargo.check-test"),
      timeoutMs: 90 * 60_000,
      run: async ({ signal }) => {
        const old = known();
        const ran: Dict[] = [];
        for (const command of [CHECK, ...TESTS]) {
          const r = await run(command, signal);
          const failed = [...new Set([...r.out.matchAll(/^test (\S+) .*FAILED$/gm)].map((m) => m[1] as string))].filter((t) => !old.has(t));
          const result = /^test result: .*$/m.exec(r.out)?.[0] ?? "";
          // A test run may end nonzero only for failures that were on main before this change.
          const ok = r.ok || (command !== CHECK && result !== "" && failed.length === 0);
          ran.push({ command, ok, result });
          if (!ok) return { ok: false, command, failed, ran, tail: clip(r.out, 5000) };
        }
        return { ok: true, ran };
      },
    }),

    verify_failed: compute({
      run: (ctx) => {
        const failures = times(ctx, "verify", (o) => o.ok === false);
        const v = ctx.outputs.verify as { command: string; tail: string };
        if (failures >= MAX_VERIFY_FAILURES) fail(`the checks failed ${failures} times; last: ${v.command}\n${v.tail}`);
        return { failures };
      },
    }),

    review: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: ["Read", "Grep", "Bash(git diff:*)"],
      maxToolCalls: 80,
      timeoutMs: 40 * 60_000,
      prompt: ({ outputs }) =>
        [
          "You are a fresh reviewer. The checkout holds an uncommitted change to the grok-build pager. Judge it against what Sab asked for and approved:",
          "",
          read("docs/workflow-bench-screens.md"),
          "",
          "# What was planned",
          sliceList(),
          "",
          "Start with `git diff HEAD --stat`, then read the diff file by file and the code around it. Look for:",
          "- something Sab asked for that a person cannot do or reach with the keys on screen;",
          "- a screen that shows more than the approved one;",
          "- an edit to a workflow file that could damage it, or lose it on a failed write;",
          "- a render or key path that blocks on a file, a process or the network;",
          "- a key or an ability that existed before and is gone;",
          "- a test that would pass without the change.",
          "The workflow ran the checks itself and recorded:",
          JSON.stringify((outputs.verify as { ran: unknown }).ran),
          "",
          "The integrator lists as unfinished: " + JSON.stringify((outputs.integrate as { unfinished: unknown }).unfinished),
          "Submit pass when what was asked is there and nothing that worked is broken. Otherwise fail, with each finding and its fix.",
        ].join("\n"),
      expectedOutput: '{ "verdict": "pass" | "fail", "summary": "two sentences", "findings": [{ "severity": "blocking" | "note", "path": "...", "line": 0, "problem": "...", "fix": "..." }] }',
      validate: (output) => {
        if (!isRecord(output) || (output.verdict !== "pass" && output.verdict !== "fail") || !text(output.summary) || !Array.isArray(output.findings)) {
          return fail('submit { "verdict": "pass" | "fail", "summary", "findings": [...] }');
        }
        if (!output.findings.every((f) => isRecord(f) && (f.severity === "blocking" || f.severity === "note") && text(f.problem))) fail("each finding needs severity blocking|note and a problem");
        const blocking = output.findings.some((f) => (f as Dict).severity === "blocking");
        if (blocking !== (output.verdict === "fail")) fail("fail needs a blocking finding, and pass cannot have one");
        return { verdict: output.verdict, summary: output.summary, findings: output.findings };
      },
    }),

    repair: agent({
      agent: "claude",
      model: "sonnet",
      session: "work",
      allowedTools: WORK_TOOLS,
      maxToolCalls: 100,
      timeoutMs: 60 * 60_000,
      prompt: (ctx) => {
        if (times(ctx, "repair", () => true) >= MAX_REPAIR_ROUNDS) fail(`review still fails after ${MAX_REPAIR_ROUNDS} repair rounds; the work is in the checkout, uncommitted`);
        return [
          "A fresh reviewer read the whole change and found this. Fix the blocking findings in place, and the notes that are right and small. If a finding is wrong, leave the code and say why.",
          JSON.stringify(ctx.outputs.review, null, 1),
        ].join("\n\n");
      },
      expectedOutput: '{ "fixed": ["finding and what you did"], "rejected": ["finding and why it is wrong"] }',
      validate: (output) => {
        if (!isRecord(output) || !Array.isArray(output.fixed) || !Array.isArray(output.rejected)) return fail("submit { fixed: [...], rejected: [...] }");
        return { fixed: output.fixed, rejected: output.rejected };
      },
    }),

    land: action({
      effect: manualEffect("git.commit-push"),
      run: ({ outputs }) => {
        const review = outputs.review as { summary: string };
        const untracked = git(["ls-files", "--others", "--exclude-standard"]).out.split("\n").filter((f) => f && !f.endsWith(".snap.new"));
        const changed = git(["diff", "--name-only", "HEAD"]).out.split("\n").filter(Boolean);
        const files = [...new Set([...changed, ...untracked])];
        if (files.length === 0) fail("nothing to commit");
        const add = git(["add", "--", ...files]);
        if (!add.ok) fail(`git add failed: ${add.err}`);
        const message = `feat(acpx): open on the workflow list, design workflows step by step, calmer flow screens\n\n${review.summary}\n\nWritten by build-hub-slice and land-hub; review passed.\n\n${TRAILER}\n`;
        const commit = git(["commit", "-F", "-"], message);
        if (!commit.ok) fail(`git commit failed: ${commit.err || commit.out}`);
        const hash = git(["rev-parse", "HEAD"]).out;
        const push = git(["push", "origin", "main"]);
        if (!push.ok) fail(`committed ${hash}, but the push failed: ${push.err}`);
        return { commit: hash, files };
      },
    }),

    install: action({
      effect: manualEffect("fork.build-install"),
      timeoutMs: 120 * 60_000,
      run: async ({ signal }) => {
        // The script refuses to start beside another cargo, so wait for that one to end.
        while (spawnSync("pgrep", ["-x", "cargo"]).status === 0) {
          signal.throwIfAborted();
          await new Promise((resolve) => setTimeout(resolve, 10_000));
        }
        const r = await run("zsh scripts/install-fork.sh", signal);
        if (!r.ok) fail(`main has the change, but the build or install failed:\n${clip(r.out, 5000)}`);
        return { installed: r.out.split("\n").filter((l) => l.includes(" matches here and on ")) };
      },
    }),
  },
  edges: [
    { from: "place", to: "integrate" },
    { from: "integrate", to: "verify" },
    { from: "verify", switch: { on: "$.ok", cases: { true: "review", false: "verify_failed" } } },
    { from: "verify_failed", to: "integrate" },
    { from: "review", switch: { on: "$.verdict", cases: { pass: "land", fail: "repair" } } },
    { from: "repair", to: "integrate" },
    { from: "land", to: "install" },
  ],
});
