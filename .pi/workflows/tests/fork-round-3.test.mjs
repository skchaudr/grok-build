import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import { homedir, tmpdir } from "node:os";
import path from "node:path";

const engine = path.join(homedir(), "repos/pi-workflows/dist/workflows");
const { resolveWorkflowRef } = await import(path.join(engine, "loader.js"));
const { compileWorkflowDefinition } = await import(path.join(engine, "composition.js"));

const PARTS = ["agents", "steer", "glass", "scroll", "copy", "sidebar", "hub", "chat"];
const here = process.cwd();

// A small repository with an origin, so nothing here touches this checkout.
const root = fs.realpathSync(fs.mkdtempSync(path.join(tmpdir(), "round-3-test-")));
const repo = path.join(root, "grok-build");
// Read when the workflow loads, so it is set first.
process.env.ROUND3_PIW = path.join(root, "piw.cjs");
const { definition } = await resolveWorkflowRef("fork-round-3", { cwd: here });
const { nodes } = compileWorkflowDefinition(definition);
const runId = `test-${process.pid}`;
const runDir = path.join(homedir(), ".pi/agent/workflows/fork-round-3/runs", runId);
const oldPath = process.env.PATH;
after(() => {
  process.chdir(here);
  process.env.PATH = oldPath;
  fs.rmSync(root, { recursive: true, force: true });
  fs.rmSync(runDir, { recursive: true, force: true });
});
const git = (...args) => execFileSync("git", args, { cwd: repo, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
fs.mkdirSync(path.join(repo, "crates"), { recursive: true });
fs.mkdirSync(path.join(repo, "task-scripts"));
fs.writeFileSync(path.join(repo, "crates/a.rs"), "one\ntwo\ntwo\nthree\n");
execFileSync("git", ["init", "-q", "--bare", "-b", "main", path.join(root, "origin")]);
execFileSync("git", ["init", "-q", "-b", "main", repo]);
git("config", "user.email", "test@example.invalid");
git("config", "user.name", "test");
git("remote", "add", "origin", path.join(root, "origin"));
git("add", "-A");
git("commit", "-qm", "base");
git("push", "-q", "origin", "main");
process.chdir(repo);

const ctx = (steps = [], outputs = {}, input = {}) => ({
  input,
  outputs,
  state: { runId, steps: steps.map((nodeId) => ({ nodeId })), outputs },
  signal: new AbortController().signal,
});
const edits = (rel) => `Return === FILE: ${rel} ===\n## Edit 1`;
const writePackets = (tasks, base = git("rev-parse", "HEAD")) =>
  fs.writeFileSync("task-scripts/fork-round-3.py", `BASE = "${base}"\nREPOS = {"grok": ${JSON.stringify(repo)}}\nTASKS = ${JSON.stringify(tasks)}\n`);
const task = (id, over = {}) => ({ custom_id: id, context_files: ["grok:crates/a.rs#L1-4"], output_files: [`grok:r3/${id}.edits.md`], prompt: edits(`r3/${id}.edits.md`), ...over });
const all = () => PARTS.map((id) => task(id));

test("does not start without a usable packet for every part", () => {
  assert.throws(() => nodes.prepare.run(ctx()), /not made yet/);
  writePackets(all().slice(1));
  assert.throws(() => nodes.prepare.run(ctx()), /no packet for: agents/);
  writePackets([...all(), task("copy-keys", { output_files: ["grok:crates/a.rs"], prompt: "=== FILE: crates/a.rs ===" })]);
  assert.throws(() => nodes.prepare.run(ctx()), /already exists/);
  writePackets(all(), "");
  assert.throws(() => nodes.prepare.run(ctx()), /BASE/);
  writePackets(all().map((t) => ({ ...t, context_files: ["grok:crates/a.rs#L1-99"] })));
  assert.throws(() => nodes.prepare.run(ctx()), /outside the file/);
});

test("sends, resends only what failed, and places what fits", async () => {
  const tasks = [...all(), task("glass-new", { output_files: ["grok:crates/new.rs"], prompt: "=== FILE: crates/new.rs ===" })];
  writePackets(tasks);
  const prepared = nodes.prepare.run(ctx());
  assert.equal(prepared.packets.length, 9);

  const edit = (n, old, now) => `## Edit ${n}: x\nPath: crates/a.rs\nOLD:\n~~~rust\n${old}\n~~~\nNEW:\n~~~rust\n${now}\n~~~\n\n`;
  const text = { agents: edit(1, "one", "ONE $& 1") + edit(2, "two", "TWO") + "## Coordinator follow-ups\nregister it\n", steer: edit(1, "three", "THREE") };
  // Stands in for python3 on the send only: the first call fails `chat` and `hub`, the second returns `chat`.
  const bin = path.join(root, "bin");
  fs.mkdirSync(bin);
  fs.writeFileSync(path.join(root, "text.json"), JSON.stringify(text));
  fs.writeFileSync(path.join(bin, "python3"), `#!${process.execPath}
const fs = require("fs"), path = require("path"), a = process.argv.slice(2);
const out = a[a.indexOf("--output") + 1], ids = a[a.indexOf("--only") + 1].split(","), text = JSON.parse(fs.readFileSync(${JSON.stringify(path.join(root, "text.json"))}));
if (a.includes("--dry-run")) {
  fs.mkdirSync(path.join(out, "_packets"), { recursive: true });
  for (const id of ids) fs.writeFileSync(path.join(out, "_packets", id + ".md"), "packet of " + id);
  process.exit(0);
}
fs.appendFileSync(${JSON.stringify(path.join(root, "sends"))}, ids.join(",") + "\\n");
fs.mkdirSync(path.join(out, "_returns"), { recursive: true });
for (const id of ids) {
  const ok = id !== "hub" && (id !== "chat" || ids.length < 8);
  fs.writeFileSync(path.join(out, "_returns", id + ".usage.json"), JSON.stringify({ ok, error: ok ? null : "cut off" }));
  const f = path.join(out, "grok-build", id === "glass-new" ? "crates/new.rs" : "r3/" + id + ".edits.md");
  fs.mkdirSync(path.dirname(f), { recursive: true });
  if (ok) fs.writeFileSync(f, text[id] || "nothing\\n");
}
`, { mode: 0o755 });
  process.env.PATH = `${bin}:${oldPath}`;
  process.env.ROUND3_POLL_MS = "1";
  // Stands in for pi-workflows (ROUND3_PIW): the first run of `agents` fails, the second returns its file.
  const piw = path.join(root, "piw.cjs");
  const piwCalls = path.join(root, "piw-calls");
  fs.writeFileSync(piw, `const fs = require("fs"), a = process.argv.slice(2), log = ${JSON.stringify(piwCalls)};
fs.appendFileSync(log, a[0] + " " + (a[0] === "start" ? a[a.indexOf("--input") + 1] : a[1]) + "\\n");
const starts = fs.readFileSync(log, "utf8").split("\\n").filter((l) => l.startsWith("start ")).length;
if (a[0] === "start") console.log(JSON.stringify({ runId: "r" + starts }));
if (a[0] === "run") {
  if (a[1] === "r2") {
    const i = JSON.parse(fs.readFileSync(log, "utf8").split("\\n")[0].slice(6)), p = require("path");
    fs.mkdirSync(p.join(i.dir, i.repo, "r3"), { recursive: true });
    fs.writeFileSync(p.join(i.dir, i.repo, i.outputs[0]), JSON.parse(fs.readFileSync(${JSON.stringify(path.join(root, "text.json"))})).agents);
    fs.writeFileSync(p.join(i.dir, "_returns", "agents.usage.json"), JSON.stringify({ ok: true }));
  }
  console.log(JSON.stringify({ status: a[1] === "r1" ? "failed" : "completed" }));
}
`);
  const neon = tasks.map((t) => t.custom_id).filter((id) => id !== "agents");
  const written = await nodes.write.run(ctx(["prepare"], { prepare: prepared }));
  process.env.PATH = oldPath;
  assert.deepEqual(fs.readFileSync(path.join(root, "sends"), "utf8").trim().split("\n"), [neon.join(","), "hub,chat"]);
  assert.deepEqual(written, { returned: 8, missing: [{ id: "hub", why: "cut off" }] });

  const calls = fs.readFileSync(piwCalls, "utf8").trim().split("\n");
  assert.deepEqual(calls.map((l) => l.split(" ")[0]), ["start", "run", "start", "run"]);
  assert.deepEqual(JSON.parse(calls[0].slice(6)).outputs, ["r3/agents.edits.md"]);

  const placed = nodes.place.run(ctx(["prepare", "write"], { prepare: prepared }));
  assert.equal(fs.readFileSync("crates/a.rs", "utf8"), "ONE $& 1\ntwo\ntwo\nTHREE\n");
  assert.ok(fs.existsSync("crates/new.rs"));
  const why = (id) => placed.left.filter((l) => l.id === id).map((l) => l.why);
  assert.deepEqual(why("agents"), ["its old text is in crates/a.rs 2 times", "its notes for you"]);
  assert.match(why("hub")[0], /cut off/);
  assert.deepEqual(nodes.place.run(ctx([], { prepare: prepared })), placed, "a second pass changes nothing");

  const prompt = nodes.integrate.prompt(ctx(["place"], { place: placed }));
  assert.match(prompt, /Not put in, from hub: cut off/);
  assert.match(prompt, /register it/);

  // An integrator that crashes or runs out of time starts again with everything, and never goes to compile.
  const route = definition.edges.find((e) => e.from === "integrate").switch.cases;
  assert.deepEqual(route, { ok: "compile", failed: "retry_integrate", timed_out: "retry_integrate" });
  const afterStop = (...steps) => nodes.retry_integrate.run(ctx(steps)).route;
  const stopped = ["place", "integrate", "retry_integrate", "integrate"];
  assert.equal(afterStop("place", "integrate"), "integrate");
  assert.equal(afterStop(...stopped), "gate");
  assert.equal(afterStop("place", "integrate", "retry_integrate", "integrate", "compile", "integrate"), "integrate");
  for (const steps of [stopped.slice(0, 3), [...stopped, "retry_integrate", "gate"]]) {
    const again = nodes.integrate.prompt(ctx(steps, { place: placed }));
    assert.match(again, /stopped partway/);
    assert.match(again, /register it/);
  }
  const land = await nodes.land.run(ctx([...stopped, "retry_integrate", "gate"], { place: placed }));
  assert.equal(land.route, "gate");
  const asked = nodes.gate.humanDecision.request(ctx([...stopped, "retry_integrate"], { place: placed }));
  assert.match(asked.presentation.summary, /stopped twice/);
  const repair = nodes.integrate.prompt(ctx(["place", "integrate", "compile", "integrate", "retry_integrate"], { place: placed, compile: { buildError: "error: here" } }));
  assert.match(repair, /error: here/);
  assert.match(repair, /stopped partway/);
  const brief = /is in (\S+integrator-brief\.md)/.exec(repair)[1];
  assert.match(fs.readFileSync(brief, "utf8"), /register it/);
  assert.ok(nodes.review.allowedTools.includes("Bash(pbcopy:*)"));
});

test("one build when core works, a second only for a broken core feature, a third only through a person", async () => {
  const ids = [...nodes.review.prompt(ctx()).matchAll(/^- (\w+\.\d+): /gm)].map((m) => m[1]);
  assert.deepEqual([...new Set(ids.map((i) => i.split(".")[0]))], PARTS);
  const check = (id, state = "works") => ({ id, state, evidence: "seen", ...(state === "broken" ? { cannot: "Cannot do it." } : {}) });
  const answer = (states = {}, over = {}) => nodes.review.validate({ core: ids.map((id) => check(id, states[id])), standing: "ok", ...over }, ctx());
  const first = ["place", "integrate", "compile", "build_and_fuzz", "review"];
  const second = [...first, "decide", "integrate", "compile", "build_and_fuzz", "review"];
  const decide = (steps, review) => nodes.decide.run(ctx(steps, { review }));

  // Notes never start a build, and broken needs something the owner cannot do.
  assert.equal(decide(first, answer({}, { notes: ["a colour is off"] })).route, "land");
  assert.throws(() => answer({}, { core: ids.map((id) => ({ id, state: "broken", evidence: "seen" })) }), /cannot/);
  assert.throws(() => nodes.review.validate({ core: [], standing: "ok" }, ctx()), /agents\.1 exactly once/);
  const broken = answer({ "copy.3": "broken" }, { notes: ["a colour is off"] });
  const decided = decide(first, broken);
  assert.equal(decided.route, "integrate");
  assert.equal(decide(second, broken).route, "gate");
  assert.equal(decide([...first, "decide", "gate", "integrate", "compile", "build_and_fuzz", "review"], broken).route, "gate");
  assert.equal(decide(first, answer({ "copy.3": "not_tried" })).route, "gate");

  // The integrator gets the broken feature and not the notes, unless a person asked for more.
  const fix = nodes.integrate.prompt(ctx([...first, "decide"], { decide: decided }));
  assert.match(fix, /Broken: Cannot do it\. seen/);
  assert.doesNotMatch(fix, /a colour is off/);
  assert.match(nodes.integrate.prompt(ctx([...first, "decide", "gate"], { decide: decided })), /a colour is off/);

  // The second review looks at what was broken, and the rest and the notes are kept.
  const later = ctx(second, { decide: decided });
  assert.match(nodes.review.prompt(later), /Core features to try[^\n]*\n- copy\.3: /);
  const rechecked = nodes.review.validate({ core: [check("copy.3")], standing: "ok", notes: ["new"] }, later);
  assert.equal(rechecked.core.length, ids.length);
  assert.deepEqual(rechecked.notes, ["a colour is off", "new"]);
  assert.equal(decide(second, rechecked).route, "land");
  assert.throws(() => nodes.review.validate({ core: [check("copy.1")], standing: "ok" }, later), /copy\.3 exactly once/);

  // Landing without it: only the broken one comes out, and one that was not tried stays in.
  const atGate = decide(second, answer({ "copy.3": "broken", "hub.1": "not_tried" }, { notes: ["a colour is off"] }));
  fs.mkdirSync("tests/bombadil", { recursive: true });
  fs.writeFileSync("tests/bombadil/x", "x");
  const gated = [...second, "decide", "gate"];
  const set_aside = nodes.set_aside.run(ctx(gated, { decide: atGate }));
  assert.deepEqual([set_aside.route, set_aside.ids, set_aside.accepted], ["integrate", ["copy.3"], ["hub.1"]]);
  const outputs = { decide: atGate, set_aside };
  const takeOut = nodes.integrate.prompt(ctx([...gated, "set_aside"], outputs));
  assert.match(takeOut, /# Take out\n- `Enter` always replies/);
  assert.doesNotMatch(takeOut, /a colour is off/);
  const third = ctx([...gated, "set_aside", "integrate", "compile", "build_and_fuzz", "review"], outputs);
  assert.match(nodes.review.prompt(third), /- copy\.3: Taken out on purpose/);
  const part = ids.filter((id) => id.startsWith("copy."));
  assert.throws(() => nodes.review.validate({ core: [check("copy.3")], standing: "ok" }, third), /copy\.1 exactly once/);
  const without = nodes.review.validate({ core: part.map((id) => check(id)), standing: "ok" }, third);
  assert.equal(nodes.decide.run({ ...third, outputs: { ...outputs, review: without } }).route, "land");
  const worse = nodes.review.validate({ core: part.map((id) => check(id, id === "copy.1" ? "broken" : "works")), standing: "ok" }, third);
  assert.equal(nodes.decide.run({ ...third, outputs: { ...outputs, review: worse } }).route, "gate");
  assert.match(nodes.integrate.prompt(ctx([...gated, "set_aside", "integrate", "compile", "build_and_fuzz", "review", "decide", "gate"], { set_aside, decide: atGate })), /not work yet\n- Taken out on purpose/);
  // Nothing known to be broken: it lands as it is.
  assert.equal(nodes.set_aside.run(ctx(gated, { decide: decide(first, answer({ "hub.1": "not_tried" })) })).route, "land");

  // cargo stands in here: no exit code but 0 or 1 matters.
  const bin = path.join(root, "cargo-bin");
  fs.mkdirSync(bin);
  const script = "task-scripts/fork-round-3-build.sh";
  fs.copyFileSync(path.join(here, script), script);
  assert.ok(nodes.integrate.allowedTools.includes(`Bash(${script} check)`));
  const calls = path.join(root, "cargo-calls");
  const cargo = (code) => fs.writeFileSync(path.join(bin, "cargo"), `#!/bin/sh\necho "$@" >> ${calls}\necho "error: broken"\nexit ${code}\n`, { mode: 0o755 });
  fs.writeFileSync(path.join(bin, "pgrep"), "#!/bin/sh\nexit 1\n", { mode: 0o755 });
  process.env.PATH = `${bin}:${oldPath}`;
  process.env.ROUND3_MIN_FREE_GB = "0";
  const compile = async (...steps) => (await nodes.compile.run(ctx(steps))).route;
  cargo(0);
  assert.equal(await compile("place", "integrate"), "build_and_fuzz");
  cargo(1);
  assert.equal(await compile("place", "integrate"), "integrate");
  assert.equal(await compile("place", "integrate", "compile", "integrate", "compile", "integrate"), "gate");
  assert.doesNotMatch(fs.readFileSync(calls, "utf8"), /^build/m);
  // A release build that fails counts as one too.
  const release = async (...steps) => (await nodes.build_and_fuzz.run(ctx(steps))).route;
  assert.equal(await release("place", "integrate", "compile"), "integrate");
  assert.equal(await release(...second.slice(0, -2)), "gate");
  assert.match(fs.readFileSync(calls, "utf8"), /^build --release/m);
  // What was taken out is kept as a patch that puts it back.
  cargo(0);
  for (const b of ["xai-grok-pager", "grok-pi-acp", "grok-acpx-acp", "grok-traces"]) {
    fs.mkdirSync("target/release", { recursive: true });
    fs.writeFileSync(path.join("target/release", b), b);
  }
  fs.writeFileSync(path.join(bin, "bombadil"), "#!/bin/sh\nexit 0\n", { mode: 0o755 });
  fs.rmSync("tests/bombadil/x");
  fs.writeFileSync("tests/bombadil/y", "y");
  await nodes.build_and_fuzz.run(ctx([...gated, "set_aside", "integrate", "compile"], outputs));
  git("apply", path.join(runDir, "taken-out.patch"));
  assert.equal(fs.readFileSync("tests/bombadil/x", "utf8"), "x");
  cargo(1);
  process.env.ROUND3_MIN_FREE_GB = "999999";
  await assert.rejects(compile("place", "integrate"), /GB free/);
  process.env.ROUND3_MIN_FREE_GB = "0";
  // Another cargo is running for the first two looks: ours starts only after it.
  fs.writeFileSync(path.join(bin, "sleep"), "#!/bin/sh\nexit 0\n", { mode: 0o755 });
  const looks = path.join(root, "looks");
  fs.writeFileSync(path.join(bin, "pgrep"), `#!/bin/sh\necho x >> ${looks}\n[ $(wc -l < ${looks}) -lt 3 ]\n`, { mode: 0o755 });
  cargo(0);
  assert.equal(await compile("place", "integrate"), "build_and_fuzz");
  assert.equal(fs.readFileSync(looks, "utf8").trim().split("\n").length, 3);
  delete process.env.ROUND3_MIN_FREE_GB;
  process.env.PATH = oldPath;

  // Without a person's word, a changed checkout goes to the gate and is not built again.
  assert.equal((await nodes.land.run(ctx(["build_and_fuzz", "review", "decide"], {}))).route, "gate");
  assert.equal((await nodes.land.run(ctx(["build_and_fuzz", "review", "decide", "gate"], {}))).route, "build_and_fuzz");
  const request = nodes.gate.humanDecision.request(ctx(["review", "decide"], { review: broken }));
  assert.ok(request.presentation.blocks.some((b) => b.title === "Core, not working"));
});

test("one Opus packet replies in plain text and every file must be there", async () => {
  process.chdir(here);
  const one = compileWorkflowDefinition((await resolveWorkflowRef(".pi/workflows/round-3-packet.workflow.ts", { cwd: here })).definition).nodes;
  const dir = path.join(root, "packet");
  fs.mkdirSync(path.join(dir, "_packets"), { recursive: true });
  fs.writeFileSync(path.join(dir, "_packets/agents.md"), "the packet");
  const input = { id: "agents", dir, repo: "grok-build", outputs: ["crates/new.rs", "r3/agents.edits.md"] };
  assert.match(one.write.prompt({ input }), /^the packet[\s\S]*=== FILE: r3\/agents\.edits\.md ===$/);
  assert.equal(one.write.validate, undefined);
  assert.deepEqual(one.write.allowedTools, []);
  const file = (rel, body) => `=== FILE: ${rel} ===\n\`\`\`rust\n${body}\n\`\`\`\n\n`;
  const save = (write) => one.save.run({ input, outputs: { write } });
  assert.throws(() => save(file("crates/new.rs", "fn a() {}")), /agents\.edits\.md/);
  assert.ok(!fs.existsSync(path.join(dir, "_returns/agents.usage.json")), "a reply that lacks a file is not a return");
  save(file("crates/new.rs", "fn a() {}") + file("r3/agents.edits.md", "## Edit 1: x\nOLD:\n~~~rust\na\n~~~"));
  assert.equal(fs.readFileSync(path.join(dir, "grok-build/crates/new.rs"), "utf8"), "fn a() {}\n");
  assert.equal(JSON.parse(fs.readFileSync(path.join(dir, "_returns/agents.usage.json"), "utf8")).ok, true);
});
