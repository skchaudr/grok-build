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
const { definition } = await resolveWorkflowRef("fork-round-3", { cwd: here });
const { nodes } = compileWorkflowDefinition(definition);

// A small repository with an origin, so nothing here touches this checkout.
const root = fs.realpathSync(fs.mkdtempSync(path.join(tmpdir(), "round-3-test-")));
const repo = path.join(root, "grok-build");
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
fs.appendFileSync(${JSON.stringify(path.join(root, "sends"))}, ids.join(",") + "\\n");
fs.mkdirSync(path.join(out, "_returns"), { recursive: true });
for (const id of ids) {
  const ok = id !== "hub" && (id !== "chat" || ids.length < 9);
  fs.writeFileSync(path.join(out, "_returns", id + ".usage.json"), JSON.stringify({ ok, error: ok ? null : "cut off" }));
  const f = path.join(out, "grok-build", id === "glass-new" ? "crates/new.rs" : "r3/" + id + ".edits.md");
  fs.mkdirSync(path.dirname(f), { recursive: true });
  if (ok) fs.writeFileSync(f, text[id] || "nothing\\n");
}
`, { mode: 0o755 });
  process.env.PATH = `${bin}:${oldPath}`;
  const written = await nodes.write.run(ctx(["prepare"], { prepare: prepared }));
  process.env.PATH = oldPath;
  assert.deepEqual(fs.readFileSync(path.join(root, "sends"), "utf8").trim().split("\n"), [tasks.map((t) => t.custom_id).join(","), "hub,chat"]);
  assert.deepEqual(written, { returned: 8, missing: [{ id: "hub", why: "cut off" }] });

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
});

test("two loops at most, and it lands only when every core feature works", () => {
  const ids = [...nodes.review.prompt(ctx()).matchAll(/^- (\w+\.\d+): /gm)].map((m) => m[1]);
  assert.deepEqual([...new Set(ids.map((i) => i.split(".")[0]))], PARTS);
  const answer = (fixes, bad) => nodes.review.validate({ core: ids.map((id) => ({ id, state: id === bad ? "not_tried" : "works", evidence: "seen" })), standing: "ok", fixes });
  const route = (reviews, review) => nodes.decide.run(ctx([...Array(reviews).fill("review")], { review })).route;
  assert.equal(route(1, answer([])), "land");
  assert.equal(route(1, answer(["x"])), "integrate");
  assert.equal(route(1, answer([], "copy.3")), "integrate");
  assert.equal(route(2, answer(["x"])), "land");
  assert.equal(route(2, answer([], "copy.3")), "gate");
  assert.throws(() => nodes.review.validate({ core: [], standing: "ok" }), /agents\.1 exactly once/);
  const second = nodes.integrate.prompt(ctx(["place", "build_and_fuzz", "review", "decide"], { review: answer(["fix this"], "copy.3") }));
  assert.match(second, /fix this/);
  assert.match(second, /Not tried: seen/);
  const request = nodes.gate.humanDecision.request(ctx(["review", "decide"], { review: answer([], "copy.3") }));
  assert.ok(request.presentation.blocks.some((b) => b.title === "Core, not working"));
});
