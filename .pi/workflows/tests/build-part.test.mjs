// Runs the real build-part graph in this process with made-up stage answers.
// No model, no Gortex, no cargo. A fake ssh and rsync stand first on PATH, git works in a temporary
// repository whose origin is a local bare folder, and HOME is a temporary folder.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const piw = join(here, "../../../../pi-workflows/dist");
const policy = readFileSync(join(here, "../.pi/agents/delivery-policy.md"), "utf8");
const root = mkdtempSync(join(tmpdir(), "build-part-test-"));
const fake = join(root, "fake-bin");
process.env.HOME = join(root, "home");
process.env.FAKE_DIR = join(root, "fake-state");
process.env.PATH = `${fake}:${process.env.PATH}`;
mkdirSync(process.env.HOME, { recursive: true });
mkdirSync(process.env.FAKE_DIR, { recursive: true });
mkdirSync(fake, { recursive: true });
const script = (name, body) => {
  writeFileSync(join(fake, name), "#!/bin/sh\n" + body);
  chmodSync(join(fake, name), 0o755);
};
// The fake ssh runs nothing. It records its arguments and plays the Mini's build output.
script(
  "ssh",
  `echo "ssh $*" >> "$FAKE_DIR/log"
body=$(cat)
case "$body" in *"cargo build"*)
  echo "== build"
  if [ -f "$FAKE_DIR/build-fail" ]; then echo "error[E0425]: cannot find value x" >&2; exit 101; fi
  echo "binary: /mini/target/release/xai-grok-pager"
  echo "worktree: /mini/wt" ;;
esac
exit 0
`,
);
script("rsync", `echo "rsync $*" >> "$FAKE_DIR/log"\nexit 0\n`);
script("rex", `echo "rex $*" >> "$FAKE_DIR/log"\nexit 0\n`);

const { resolveWorkflowRef } = await import(piw + "/workflows/loader.js");
const { compileWorkflowDefinition, compositionMetadata } = await import(piw + "/workflows/composition.js");
const { WorkflowEngine } = await import(piw + "/workflows/engine.js");
const { WorkflowRunStore } = await import(piw + "/workflows/store.js");
const { HumanDecisionStore } = await import(piw + "/workflows/human-decision.js");
const { recordWorkflowSubmission, requestForAttempt } = await import(piw + "/workflows/requests.js");
const part = await import("../lib/build-part.mjs");

const load = async (name) => (await resolveWorkflowRef(name, { cwd: process.cwd() })).definition;
const definition = await load("build-part");
const verifyFlow = await load("verify");
const integrateFlow = await load("integrate");
const oldIntegrate = await load(join(here, "../integrate-slices.workflow.ts"));
const compiled = compileWorkflowDefinition(definition);
const outsideCwd = process.cwd();
after(() => {
  process.chdir(outsideCwd);
  rmSync(root, { recursive: true, force: true });
});

const git = (dir, ...args) => execFileSync("git", args, { cwd: dir, encoding: "utf8" }).trim();
let count = 0;
/** A fresh project with a Cargo crate, one file the scout picks, and a local bare origin. */
function project() {
  const dir = join(root, `project-${++count}`);
  const origin = join(root, `origin-${count}.git`);
  mkdirSync(join(dir, "src"), { recursive: true });
  mkdirSync(join(dir, ".pi/agents"), { recursive: true });
  writeFileSync(join(dir, ".pi/agents/delivery-policy.md"), policy);
  writeFileSync(join(dir, "Cargo.toml"), '[package]\nname = "demo"\nversion = "0.1.0"\n');
  writeFileSync(join(dir, "src/row.rs"), "pub struct Row {\n    pub id: u32,\n}\n");
  writeFileSync(join(dir, "src/lib.rs"), "mod row;\n");
  git(root, "init", "-q", "--bare", "-b", "main", origin);
  git(root, "init", "-q", "-b", "main", dir);
  for (const [k, v] of [["user.name", "t"], ["user.email", "t@example.com"]]) git(dir, "config", k, v);
  git(dir, "remote", "add", "origin", origin);
  git(dir, "add", "-A");
  git(dir, "commit", "-q", "-m", "start");
  git(dir, "push", "-q", "origin", "main");
  process.chdir(dir);
  return { dir, origin, head: () => git(dir, "rev-parse", "HEAD"), originHead: () => git(origin, "rev-parse", "main") };
}

class Executor {
  enforcesToolAllowlist = true;
  assistantMessageMode = "visible";
  requests = [];
  queues = new Map();
  /** Queue answers for one node. An answer is an output, or a function that returns one. */
  on(nodeId, ...answers) {
    this.queues.set(nodeId, [...(this.queues.get(nodeId) ?? []), ...answers]);
    return this;
  }
  count(nodeId) {
    return this.requests.filter((r) => r.nodeId === nodeId).length;
  }
  prompts(nodeId) {
    return this.requests.filter((r) => r.nodeId === nodeId).map((r) => r.prompt);
  }
  async runAgentStep(request) {
    const nodeId = request.contract.nodeId;
    this.requests.push({ nodeId, prompt: request.prompt });
    const queue = this.queues.get(nodeId) ?? [];
    // A newcomer reaches the goal unless a test says otherwise.
    if (!queue.length && nodeId === "verify/try") queue.push(reached);
    if (!queue.length) throw new Error("No scripted answer for " + nodeId);
    let answer = queue.shift();
    if (typeof answer === "function") answer = await answer(request);
    const accepted = await request.accept(answer);
    if (!accepted.ok) throw new Error(`${nodeId} rejected: ${accepted.error}`);
    return { output: accepted.value };
  }
}

const found = (change = {}) => ({
  picks: [{ root: "project", file: "src/row.rs", from: 1, to: 3 }],
  notes: ["Row is built in src/row.rs:1."],
  questions: [],
  reason: "Row is the nearest precedent.",
  gap: "",
  wiring: ["Declare the module in src/lib.rs."],
  location: { file: "src/list.rs", why: "src/row.rs:1 sits beside the new list." },
  ...change,
});
const CODE = "pub fn list() -> u32 {\n    1\n}\n";
const wire = (dir) => async () => {
  // The integrator declares the module, as the scout's wiring says.
  writeFileSync(join(dir, "src/lib.rs"), "mod row;\nmod list;\n");
  return { files: ["src/lib.rs"], controls: "Press l to list.", issues: "" };
};
const reached = { reached: true, steps: ["Started grok acpx. The list showed."], stuck: [], guessed: [] };
const passed = { verdict: "pass", observed: "Ran the app and pressed l. The list showed.", notes: ["Colours are plain."] };
const problem = (owner, summary, extra = {}) => ({
  verdict: "problem",
  observed: "Ran the app.",
  notes: [],
  problem: { owner, summary, evidence: `Seen in the app: ${summary}`, repeat: false, ...extra },
});

const INPUT = { task: "Add a list of rows.", done_when: "Pressing l shows the list.", mini_builds: true };
let db = 0;
function engineFor(executor) {
  const store = new WorkflowRunStore(join(root, `state-${++db}.sqlite`));
  return { store, engine: new WorkflowEngine({ store, executor }) };
}
async function decide(ctx, waiting, choice, input) {
  const request = requestForAttempt(ctx.store.state, waiting.runId, waiting.state.currentAttemptId).contract;
  const decisions = new HumanDecisionStore(ctx.store.databasePath, { state: ctx.store.state });
  const key = `answer-${++count}`;
  const accepted = await decisions.accept(request, {
    decisionId: request.decisionId,
    requestDigest: request.requestDigest,
    choice,
    ...(input && { input }),
    source: { channel: "pi", actorId: "person", eventId: key },
    idempotencyKey: key,
  });
  const record = requestForAttempt(ctx.store.state, waiting.runId, waiting.state.currentAttemptId);
  recordWorkflowSubmission(ctx.store.state, {
    requestId: record.requestId,
    submissionId: `s-${record.requestId}`,
    idempotencyKey: `s-${record.requestId}`,
    expectedRevision: record.revision,
    payload: accepted.decision.response,
    outcome: "accepted",
    settle: true,
  });
  return ctx.engine.resumeRun(compiled, waiting.runId);
}
const nodes = (state) => state.steps.map((s) => s.nodeId);

test("the fake ssh and rsync are the ones this test runs, and the temporary HOME is in use", () => {
  const found = execFileSync("sh", ["-c", "command -v ssh; command -v rsync; command -v rex"], { encoding: "utf8" }).trim().split("\n");
  assert.deepEqual(found, [join(fake, "ssh"), join(fake, "rsync"), join(fake, "rex")]);
});

test("a task alone passes first time: placed, verified on the Mini, committed and pushed", async () => {
  const p = project();
  writeFileSync(join(p.dir, "notes.txt"), "unrelated work\n"); // untracked, must stay out of the commit
  writeFileSync(join(p.dir, "src/row.rs"), readFileSync(join(p.dir, "src/row.rs"), "utf8")); // same bytes
  const ex = new Executor()
    .on("scout/scout", found())
    .on("build/build", { code: CODE })
    .on("integrate/integrate", wire(p.dir))
    .on("verify/review", passed);
  const before = p.originHead();
  const ctx = engineFor(ex);
  const { state } = await ctx.engine.run(compiled, INPUT);
  assert.equal(state.status, "completed", state.error);
  const out = state.finalOutput;
  assert.equal(out.outcome, "done");
  assert.equal(out.pushed, true);
  assert.deepEqual([...out.files].sort(), ["src/lib.rs", "src/list.rs"]);
  assert.deepEqual(out.notes, passed.notes);
  assert.match(out.open_decisions[0], /not installed/);
  // The commit holds those two files and no others, is on origin, and names the harness and models.
  assert.notEqual(p.originHead(), before);
  assert.equal(p.originHead(), p.head());
  assert.deepEqual(git(p.dir, "show", "--name-only", "--format=", "HEAD").split("\n").sort(), ["src/lib.rs", "src/list.rs"]);
  assert.match(git(p.dir, "show", "-s", "--format=%B", "HEAD"), /Co-authored-by: claude-code fable-5\.2\nCo-authored-by: claude-code sonnet-5\.5/);
  assert.match(git(p.dir, "status", "--porcelain"), /\?\? notes\.txt/);
  // The task alone gave no target: the packet names the scout's location, and the code was copied there.
  assert.match(ex.prompts("build/build")[0], /^Target: src\/list\.rs$/m);
  assert.equal(readFileSync(join(p.dir, "src/list.rs"), "utf8"), CODE);
  assert.match(ex.prompts("scout/scout")[0], /No location is given/);
  // The checks ran through the fake Mini, and the reviewer saw their result.
  const log = readFileSync(join(process.env.FAKE_DIR, "log"), "utf8");
  assert.match(log, /ssh mini sh -s -- /);
  assert.match(log, /rsync -a --files-from=\S+ \.\/ mini:\.cache\/piw-build-part\//);
  assert.match(ex.prompts("verify/review")[0], /Checks on the Mini \(build and targeted tests\): pass/);
  assert.match(ex.prompts("verify/review")[0], /Built app: \/mini\/target\/release\/xai-grok-pager/);
  // The default step limit of 100 holds for a clean pass, with room.
  assert.ok(state.steps.length < 40, `${state.steps.length} steps`);
  assert.equal(ex.count("scout/scout") + ex.count("build/build"), 2);
});

test("an existing file is never overwritten: the integrator merges from the saved copy", async () => {
  const p = project();
  writeFileSync(join(p.dir, "src/list.rs"), "pub fn mine() {}\n");
  git(p.dir, "add", "-A");
  git(p.dir, "commit", "-q", "-m", "someone's list.rs");
  const ex = new Executor()
    .on("scout/scout", found())
    .on("build/build", { code: CODE })
    .on("integrate/integrate", async () => ({ files: ["src/list.rs", "src/lib.rs"], controls: "", issues: "" }))
    .on("verify/review", passed);
  const { state } = await engineFor(ex).engine.run(compiled, INPUT);
  assert.equal(state.status, "completed", state.error);
  assert.equal(readFileSync(join(p.dir, "src/list.rs"), "utf8"), "pub fn mine() {}\n");
  assert.match(ex.prompts("integrate/integrate")[0], /merge from the saved copy/);
  const saved = /saved at (\S+)\./.exec(ex.prompts("integrate/integrate")[0])[1];
  assert.equal(readFileSync(saved, "utf8"), CODE);
  assert.ok(saved.startsWith(join(process.env.HOME, ".pi/agent/workflows/build-part")));
  assert.ok(!saved.startsWith(process.cwd()), "the saved copy is outside the source tree");
  // Only the files the integrator named are committed. The copy step touched nothing here.
  assert.deepEqual([...state.finalOutput.files].sort(), ["src/lib.rs", "src/list.rs"]);
});

test("the builder may place the code elsewhere than the scout suggested", async () => {
  const p = project();
  const ex = new Executor()
    .on("scout/scout", found())
    .on("build/build", { code: CODE, file: "src/rows_list.rs" })
    .on("integrate/integrate", wire(p.dir))
    .on("verify/review", passed);
  const { state } = await engineFor(ex).engine.run(compiled, { ...INPUT, target: "src/list.rs" });
  assert.equal(state.status, "completed", state.error);
  assert.ok(existsSync(join(p.dir, "src/rows_list.rs")));
  assert.ok(!existsSync(join(p.dir, "src/list.rs")));
  assert.match(ex.prompts("scout/scout")[0], /Suggested location from the operator: src\/list\.rs/);
  assert.match(ex.prompts("integrate/integrate")[0], /suggested location is src\/rows_list\.rs/);
  assert.ok(state.finalOutput.files.includes("src/rows_list.rs"));
});

test("an integrate problem goes back to the integrator only, with the problem", async () => {
  const p = project();
  const ex = new Executor()
    .on("scout/scout", found())
    .on("build/build", { code: CODE })
    .on("integrate/integrate", wire(p.dir), async () => {
      writeFileSync(join(p.dir, "src/keys.rs"), "// key l\n");
      return { files: ["src/keys.rs"], controls: "l bound", issues: "" };
    })
    .on("verify/review", problem("integrate", "Pressing l does nothing"), passed);
  const { state } = await engineFor(ex).engine.run(compiled, INPUT);
  assert.equal(state.status, "completed", state.error);
  assert.equal(ex.count("scout/scout"), 1);
  assert.equal(ex.count("build/build"), 1);
  assert.equal(ex.count("integrate/integrate"), 2);
  assert.doesNotMatch(ex.prompts("integrate/integrate")[0], /Problem found/);
  assert.match(ex.prompts("integrate/integrate")[1], /Fix this problem[^]*Pressing l does nothing[^]*Seen in the app/);
  // The second reviewer sees the first problem, so that it can mark a repeat.
  assert.match(ex.prompts("verify/review")[1], /1\. \[integrate, sent to integrate\] Pressing l does nothing/);
  // Work that passed is kept: files from both integrator rounds are committed.
  assert.deepEqual([...state.finalOutput.files].sort(), ["src/keys.rs", "src/lib.rs", "src/list.rs"]);
});

test("a build problem makes a rebuild packet from the last packet, the problem and the old code", async () => {
  const p = project();
  const fixed = "pub fn list() -> u32 {\n    2\n}\n";
  const ex = new Executor()
    .on("scout/scout", found())
    .on("build/build", { code: CODE }, { code: fixed })
    .on("integrate/integrate", wire(p.dir), async () => ({ files: ["src/list.rs"], controls: "", issues: "" }))
    .on("verify/review", problem("build", "The list shows one row too few"), passed);
  const { state } = await engineFor(ex).engine.run(compiled, INPUT);
  assert.equal(state.status, "completed", state.error);
  assert.equal(ex.count("scout/scout"), 1);
  const [first, second] = ex.prompts("build/build");
  assert.match(second, /^# Slice 1:/);
  assert.ok(second.includes(first.split("\n## Excerpts")[0].split("\n").slice(0, 3).join("\n")));
  assert.match(second, /## Problem found when the code ran\n\nProblem found when the code ran \(owner build\): The list shows one row too few/);
  assert.match(second, /## Your previous code\n\npub fn list\(\) -> u32 \{\n    1\n\}/);
  // The first copy is not overwritten. The integrator gets the second saved copy to merge.
  assert.equal(readFileSync(join(p.dir, "src/list.rs"), "utf8"), CODE);
  const saved = /saved at (\S+)\./.exec(ex.prompts("integrate/integrate")[1])[1];
  assert.equal(readFileSync(saved, "utf8"), fixed);
  assert.match(saved, /round-2/);
  assert.ok(state.finalOutput.files.includes("src/list.rs"));
});

test("a scout problem re-enters the scout with the problem in the hints, then runs the stages again", async () => {
  const p = project();
  const ex = new Executor()
    .on("scout/scout", found(), found({ wiring: ["Declare the module in src/lib.rs.", "Bind l in src/keys.rs."] }))
    .on("build/build", { code: CODE }, { code: CODE + "// v2\n" })
    .on("integrate/integrate", async () => {
      // The integrator edits a file the scout picked. A later scout must still be able to pick it.
      writeFileSync(join(p.dir, "src/row.rs"), "pub struct Row {\n    pub id: u32,\n}\n// wired\n");
      return { files: ["src/row.rs", "src/lib.rs"], controls: "", issues: "" };
    }, async () => ({ files: ["src/lib.rs"], controls: "", issues: "" }))
    .on("verify/review", problem("scout", "The key map file was missed"), passed);
  const { state } = await engineFor(ex).engine.run(compiled, { ...INPUT, hints: "Look at row.rs" });
  assert.equal(state.status, "completed", state.error);
  assert.equal(ex.count("scout/scout"), 2);
  assert.equal(ex.count("build/build"), 2);
  assert.equal(ex.count("integrate/integrate"), 2);
  assert.match(ex.prompts("scout/scout")[0], /leads, not limits: Look at row\.rs/);
  assert.match(ex.prompts("scout/scout")[1], /Look at row\.rs\n\nProblem found when the code ran \(owner scout\): The key map file was missed/);
  assert.match(ex.prompts("integrate/integrate")[1], /Bind l in src\/keys\.rs\./);
});

test("an operator problem asks one question, then continues at the named stage with the answer", async () => {
  const p = project();
  const ex = new Executor()
    .on("scout/scout", found())
    .on("build/build", { code: CODE })
    .on("integrate/integrate", wire(p.dir), async () => ({ files: ["src/lib.rs"], controls: "", issues: "" }))
    .on(
      "verify/review",
      problem("operator", "The list order is not in done-when", { question: "Newest first?", then: "integrate" }),
      passed,
    );
  const ctx = engineFor(ex);
  const waiting = await ctx.engine.run(compiled, INPUT);
  assert.equal(waiting.state.status, "waiting");
  assert.equal(waiting.state.waitingOn, "ask");
  const request = requestForAttempt(ctx.store.state, waiting.runId, waiting.state.currentAttemptId).contract;
  assert.match(JSON.stringify(request.presentation), /Newest first\?/);
  assert.deepEqual(Object.keys(request.choices), ["answer", "cancel"]);
  assert.equal(request.choices.answer.input.kind, "text");
  const done = await decide(ctx, waiting, "answer", { answer: "Newest first." });
  assert.equal(done.state.status, "completed", done.state.error);
  assert.equal(ex.count("integrate/integrate"), 2);
  assert.equal(ex.count("build/build"), 1);
  assert.match(ex.prompts("integrate/integrate")[1], /The operator answered: Newest first\./);
  assert.equal(done.state.finalOutput.outcome, "done");
});

test("an operator answer can continue at the builder, whose new packet carries the answer", async () => {
  const p = project();
  const ex = new Executor()
    .on("scout/scout", found())
    .on("build/build", { code: CODE }, { code: CODE + "// rows\n" })
    .on("integrate/integrate", wire(p.dir), async () => ({ files: ["src/lib.rs"], controls: "", issues: "" }))
    .on("verify/review", problem("operator", "Rows or tables?", { question: "Which one?", then: "build" }), passed);
  const ctx = engineFor(ex);
  const waiting = await ctx.engine.run(compiled, INPUT);
  const done = await decide(ctx, waiting, "answer", { answer: "Rows." });
  assert.equal(done.state.status, "completed", done.state.error);
  assert.match(ex.prompts("build/build")[1], /The operator answered: Rows\./);
});

test("cancelling the question stops the run, commits nothing and lists the files left changed", async () => {
  const p = project();
  const ex = new Executor()
    .on("scout/scout", found())
    .on("build/build", { code: CODE })
    .on("integrate/integrate", wire(p.dir))
    .on("verify/review", problem("operator", "Which list?", { question: "Rows or tables?", then: "build" }));
  const ctx = engineFor(ex);
  const waiting = await ctx.engine.run(compiled, INPUT);
  const before = p.originHead();
  const done = await decide(ctx, waiting, "cancel");
  assert.equal(done.state.status, "completed");
  const out = done.state.finalOutput;
  assert.equal(out.outcome, "stopped");
  assert.match(out.reason, /cancelled/);
  assert.equal(out.committed, false);
  assert.deepEqual([...out.left_changed].sort(), ["src/lib.rs", "src/list.rs"]);
  assert.equal(p.originHead(), before);
  assert.equal(p.head(), before);
});

test("the same problem coming back stops the run and shows what was tried", async () => {
  const p = project();
  const ex = new Executor()
    .on("scout/scout", found())
    .on("build/build", { code: CODE })
    .on("integrate/integrate", wire(p.dir), async () => ({ files: ["src/lib.rs"], controls: "", issues: "" }))
    // The second time the reviewer words it differently and marks the repeat.
    .on("verify/review", problem("integrate", "Pressing l does nothing"), problem("integrate", "The l key is dead", { repeat: true, repeatOf: 1 }));
  const before = p.originHead();
  const { state } = await engineFor(ex).engine.run(compiled, INPUT);
  assert.equal(state.status, "completed", state.error);
  const out = state.finalOutput;
  assert.equal(out.outcome, "stopped");
  assert.match(out.reason, /Problem 2 is the same as problem 1, which was sent back to integrate/);
  assert.equal(out.problem.summary, "The l key is dead");
  assert.deepEqual(out.tried.map((t) => [t.n, t.stage, t.summary]), [
    [1, "integrate", "Pressing l does nothing"],
    [2, "integrate", "The l key is dead"],
  ]);
  assert.equal(out.committed, false);
  assert.deepEqual([...out.left_changed].sort(), ["src/lib.rs", "src/list.rs"]);
  assert.equal(p.originHead(), before);
  assert.equal(ex.count("integrate/integrate"), 2, "no third attempt");
});

test("the same problem in the same words also stops, without the reviewer's mark", async () => {
  const p = project();
  const ex = new Executor()
    .on("scout/scout", found())
    .on("build/build", { code: CODE }, { code: CODE + "// v2\n" })
    .on("integrate/integrate", wire(p.dir), async () => ({ files: ["src/list.rs"], controls: "", issues: "" }))
    .on("verify/review", problem("build", "The list is empty."), problem("build", "the list is EMPTY"));
  const { state } = await engineFor(ex).engine.run(compiled, INPUT);
  assert.equal(state.status, "completed", state.error);
  assert.equal(state.finalOutput.outcome, "stopped");
  assert.equal(ex.count("build/build"), 2, "the builder is not called a third time");
});

test("failed checks cannot pass: the reviewer may only diagnose", async () => {
  const p = project();
  writeFileSync(join(process.env.FAKE_DIR, "build-fail"), "1");
  let refused;
  const ex = new Executor()
    .on("scout/scout", found())
    .on("build/build", { code: CODE })
    .on("integrate/integrate", wire(p.dir))
    .on("verify/review", async (request) => {
      refused = await request.accept(passed);
      return problem("build", "cannot find value x", { repeat: false });
    })
    .on("build/build", async () => {
      rmSync(join(process.env.FAKE_DIR, "build-fail")); // the builder's fix makes the checks pass
      return { code: CODE + "// fixed\n" };
    })
    .on("integrate/integrate", async () => ({ files: ["src/list.rs"], controls: "", issues: "" }))
    .on("verify/review", passed);
  const { state } = await engineFor(ex).engine.run(compiled, INPUT);
  assert.equal(refused.ok, false);
  assert.match(refused.error, /checks failed, so this cannot pass/);
  assert.match(ex.prompts("verify/review")[0], /Checks on the Mini \(build and targeted tests\): fail, stopped at "build"/);
  assert.match(ex.prompts("verify/review")[0], /error\[E0425\]/);
  assert.match(ex.prompts("verify/review")[0], /You may not edit it/);
  assert.equal(ex.count("verify/try"), 1, "nobody tries an app that does not build");
  assert.equal(state.status, "completed", state.error);
  assert.equal(state.finalOutput.outcome, "done");
});

test("a rebuild packet that is too big stops the run with the reason and the limit", async () => {
  const p = project();
  // The first rebuild packet is the scout's packet plus about 25 KB of code and fits. The second adds
  // that whole packet and the new code again, so it is over 46687 bytes.
  const big = "// x\n".repeat(5_000) + CODE;
  const ex = new Executor()
    .on("scout/scout", found())
    .on("build/build", { code: big }, { code: big + "// v2\n" })
    .on("integrate/integrate", wire(p.dir), async () => ({ files: ["src/lib.rs"], controls: "", issues: "" }))
    .on("verify/review", problem("build", "The list shows one row too few"), problem("build", "Now the header is gone"));
  const before = p.originHead();
  const { state } = await engineFor(ex).engine.run(compiled, INPUT);
  assert.equal(state.status, "completed", state.error);
  const out = state.finalOutput;
  assert.equal(out.outcome, "stopped");
  assert.match(out.reason, /The rebuild packet is \d+ bytes\. The builder accepts 46687\./);
  assert.equal(ex.count("build/build"), 2);
  assert.equal(p.originHead(), before);
  assert.ok(out.left_changed.includes("src/list.rs"));
  assert.equal(part.BUILDER_LIMIT, 46687);
});

test("a blocked scout ends the run with its reason", async () => {
  const p = project();
  const ex = new Executor().on("scout/scout", found({ gap: "The key map type is in no root." }));
  const { state } = await engineFor(ex).engine.run(compiled, INPUT);
  assert.equal(state.status, "completed", state.error);
  assert.equal(state.finalOutput.outcome, "stopped");
  assert.match(state.finalOutput.reason, /The scout is blocked\. Missing context: The key map type is in no root\./);
  assert.deepEqual(state.finalOutput.left_changed, []);
  assert.equal(ex.count("build/build"), 0);
  assert.equal(p.head(), p.originHead());
});

test("a cancelled scout ends the run", async () => {
  project();
  const ex = new Executor().on("scout/scout", found({ questions: ["Newest first?"] }));
  const ctx = engineFor(ex);
  const waiting = await ctx.engine.run(compiled, INPUT);
  assert.equal(waiting.state.waitingOn, "scout/ask");
  const done = await decide(ctx, waiting, "cancel");
  assert.equal(done.state.finalOutput.outcome, "stopped");
  assert.equal(done.state.finalOutput.reason, "The scout was cancelled.");
  assert.equal(ex.count("build/build"), 0);
});

test("a run must state that its builds on the Mini are approved", () => {
  for (const mini_builds of [undefined, false, "true", 1])
    assert.throws(() => definition.input({ ...INPUT, mini_builds }), /Builds on the Mini are not approved/);
  const { mini_builds, ...rest } = INPUT;
  assert.throws(() => definition.input(rest), /Builds on the Mini are not approved/);
  assert.throws(() => definition.input({ ...INPUT, task: " " }), /task and done_when/);
  assert.throws(() => definition.input({ ...INPUT, done_when: undefined }), /task and done_when/);
  assert.throws(() => definition.input({ ...INPUT, hints: " " }), /hints must be text/);
  assert.throws(() => definition.input({ ...INPUT, target: 3 }), /target must be text/);
  assert.deepEqual(definition.input({ ...INPUT, task: " Add. " }), { ...INPUT, task: "Add." });
});

test("the verify reviewer refuses bad answers before they reach the parent", async () => {
  const { nodes } = verifyFlow;
  const ctx = (status = "pass") => ({
    input: { earlier: [{ n: 1, owner: "build", stage: "build", summary: "x" }] },
    outputs: { checks: { status }, next: { results: [{ goal: "g", ...reached }] } },
  });
  const ok = problem("build", "bad");
  assert.equal(nodes.review.validate(ok, ctx()).route, "build");
  assert.equal(nodes.review.validate(passed, ctx()).route, "pass");
  assert.throws(() => nodes.review.validate(passed, ctx("fail")), /cannot pass/);
  assert.throws(() => nodes.review.validate({ ...passed, problem: ok.problem }, ctx()), /A pass has no problem/);
  assert.throws(() => nodes.review.validate({ ...ok, problem: { ...ok.problem, owner: "me" } }, ctx()), /owner must be one of/);
  assert.throws(() => nodes.review.validate({ ...ok, problem: { ...ok.problem, evidence: " " } }, ctx()), /evidence/);
  assert.throws(() => nodes.review.validate({ ...ok, problem: { ...ok.problem, repeat: true } }, ctx()), /repeatOf/);
  assert.throws(() => nodes.review.validate({ ...ok, problem: { ...ok.problem, repeat: true, repeatOf: 2 } }, ctx()), /repeatOf/);
  assert.throws(() => nodes.review.validate({ ...ok, problem: { ...ok.problem, repeatOf: 1 } }, ctx()), /Leave repeatOf out/);
  assert.throws(() => nodes.review.validate(problem("operator", "p", { question: "q" }), ctx()), /names the stage/);
  assert.throws(() => nodes.review.validate(problem("operator", "p", { then: "build" }), ctx()), /question/);
  assert.throws(() => nodes.review.validate({ ...ok, observed: "" }, ctx()), /observed/);
  assert.throws(() => nodes.review.validate({ verdict: "maybe", observed: "x" }, ctx()), /verdict/);
  // Notes are separate from the problem and never change the route.
  assert.equal(nodes.review.validate({ ...passed, notes: ["a", "b"] }, ctx()).route, "pass");
  // A goal that nobody tried or reached cannot pass, whatever the review says.
  const tried = (results) => ({ ...ctx(), outputs: { checks: { status: "pass" }, next: { results } } });
  assert.throws(() => nodes.review.validate(passed, tried([])), /Nobody tried the app/);
  assert.throws(() => nodes.review.validate(passed, tried([{ goal: "g", ...reached, reached: false }])), /not reached[^]*g/);
  // The review can read source and cannot touch the app. The newcomer is the other way round.
  assert.deepEqual(nodes.review.allowedTools, ["Read", "Grep", "Glob"]);
  assert.deepEqual(nodes.try.allowedTools, [
    "Bash(rex -S Mini-M1 send:*)", "Bash(rex -S Mini-M1 send-key:*)", "Bash(rex -S Mini-M1 capture:*)",
  ]);
  assert.throws(() => nodes.try.validate({ ...reached, reached: false }), /stuck must say/);
  assert.throws(() => nodes.try.validate({ ...reached, steps: [] }), /steps must say/);
  assert.equal(nodes.review.model, "sonnet");
});

test("the integrator has the model, tools and timeout of integrate-slices, and checks its answer", async () => {
  const { nodes } = integrateFlow;
  const old = oldIntegrate.nodes.integrate;
  for (const key of ["agent", "model", "timeoutMs", "allowedTools"])
    assert.deepEqual(nodes.integrate[key], old[key], key);
  project();
  const input = {
    task: "t",
    code: "/x/list.rs",
    suggested: "src/list.rs",
    wiring: ["a"],
  };
  const prompt = nodes.integrate.prompt({ input });
  assert.ok(prompt.startsWith(policy), "the delivery policy comes first, as in integrate-slices");
  assert.match(prompt, /Wire the code into the application/);
  assert.match(nodes.integrate.prompt({ input: { ...input, problem: "It crashes." } }), /Fix this problem[^]*It crashes\./);
  const v = (out, extra) => nodes.integrate.validate(out, { input: { ...input, ...extra } });
  assert.deepEqual(v({ files: ["src/a.rs"], controls: "", issues: "" }), { files: ["src/a.rs"], controls: "", issues: "" });
  assert.deepEqual(v({ files: [join(process.cwd(), "src/a.rs")], controls: "c", issues: "" }).files, ["src/a.rs"]);
  assert.throws(() => v({ files: ["/etc/passwd"], controls: "", issues: "" }), /relative path/);
  assert.throws(() => v({ files: [], controls: "", issues: "" }, { problem: "p" }), /files must list/);
  assert.throws(() => v({ files: "a", controls: "", issues: "" }), /array/);
  assert.throws(() => v({ files: [], controls: 1, issues: "" }), /controls must be text/);
});

test("the checks script syncs only touched files, builds, and tests the crates that own them", () => {
  project();
  const files = ["src/list.rs", "src/lib.rs", "src/views/mod.rs"];
  assert.deepEqual(part.testPlan(["src/list.rs", "src/lib.rs", "docs/x.md"]), [{ crate: "demo", filters: ["list"] }]);
  const plan = part.testPlan(files);
  const script = part.checksScript({ run: "run-1", present: files, gone: ["old.rs"], plan });
  assert.match(script, /worktree add --detach/);
  assert.match(script, /cargo build --release -p xai-grok-pager-bin -p xai-grok-traces/);
  assert.match(script, /cargo test --release -p 'demo' -- 'list' 'views'/);
  assert.match(script, /rm -f '\.cache\/piw-build-part\/run-1\/old\.rs'/);
  assert.doesNotMatch(script, /rsync -a [^-]*\.\/ /);
  assert.throws(() => part.checksScript({ run: "../x", present: [], gone: [], plan: [] }), /not safe/);
  // The Mini's own checkout is only fetched into. No checkout, reset, clean or stash runs there.
  assert.doesNotMatch(script, /\b(checkout|reset|clean|stash|pull|merge)\b/);
});

test("the commit script names its files, never uses add -A and stays on main", () => {
  const script = part.commitScript({ files: ["a b.rs", "it's.rs"], message: "m" });
  assert.match(script, /git add -- 'a b\.rs' 'it'\\''s\.rs'/);
  assert.match(script, /git commit -q -m 'm' -- 'a b\.rs'/);
  assert.doesNotMatch(script, /add (-A|\.|--all)|commit -a/);
  assert.match(script, /= main \]/);
});

test("each goal gets a new newcomer who sees only that goal, and no stage before them sees any goal", async () => {
  const p = project();
  const done_when = "A person with only the app can:\n\n- Find the GOAL-ONE rows.\n- Read the GOAL-TWO total.";
  const ex = new Executor()
    .on("scout/scout", found())
    .on("build/build", { code: CODE })
    .on("integrate/integrate", wire(p.dir), async () => ({ files: ["src/lib.rs"], controls: "SECRET-CONTROLS", issues: "" }))
    .on("verify/try", reached, { reached: false, steps: ["Looked for a total."], stuck: ["No total on any screen."], guessed: [] },
      reached, { ...reached, guessed: ["That l means list."] })
    .on("verify/review", async (request) => {
      assert.equal((await request.accept(passed)).ok, false, "a missed goal cannot pass");
      return problem("integrate", "The total is not connected");
    }, passed);
  const { state } = await engineFor(ex).engine.run(compiled, { ...INPUT, task: "Add SECRET-TASK rows.", done_when });
  assert.equal(state.status, "completed", state.error);
  assert.equal(ex.count("verify/try"), 4, "two goals, then both again after the fix");
  const tries = ex.prompts("verify/try");
  assert.match(tries[0], /GOAL-ONE/);
  assert.doesNotMatch(tries[0], /GOAL-TWO/);
  assert.match(tries[1], /GOAL-TWO/);
  for (const prompt of tries) assert.doesNotMatch(prompt, /SECRET|src\/|list\.rs|xai-grok|Press l|The total is not connected/);
  for (const node of ["scout/scout", "build/build"]) assert.doesNotMatch(ex.prompts(node)[0], /GOAL-/);
  assert.doesNotMatch(ex.prompts("integrate/integrate")[0], /GOAL-/);
  // What a newcomer had to guess reaches the result, also on a pass.
  assert.deepEqual(state.finalOutput.findings, [{ goal: "Read the GOAL-TWO total.", kind: "guessed", what: "That l means list." }]);
  const log = readFileSync(join(process.env.FAKE_DIR, "log"), "utf8");
  assert.match(log, /rex -S Mini-M1 new try-\S+-1 --cwd \/mini\/wt --env GB_PAGER=\/mini\/target\/release\/xai-grok-pager --env GB_GROK_ACPX_ACP=\/mini\/target\/release\/grok-acpx-acp/);
  assert.match(log, /rex -S Mini-M1 kill try-\S+-2/);
});

test("the definition resolves with every exit the parent uses", () => {
  const mounts = Object.fromEntries(
    compositionMetadata(compiled).snapshot.mounts.map((m) => [m.mountPath[0], Object.keys(m.exits).sort()]),
  );
  assert.deepEqual(mounts, {
    build: ["built"],
    integrate: ["integrated"],
    scout: ["blocked", "cancelled", "ready"],
    verify: ["build", "integrate", "operator", "passed", "scout"],
  });
});
