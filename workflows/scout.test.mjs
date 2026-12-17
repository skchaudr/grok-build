// Walks the scout's steps with made-up scout answers. No model, no Gortex, no workflow run.
import { after, test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { resolveWorkflowRef } from "../../pi-workflows/dist/workflows/loader.js";

const home = mkdtempSync(join(tmpdir(), "scout-test-"));
process.env.HOME = home;
after(() => rmSync(home, { recursive: true, force: true }));

const load = async (name) => (await resolveWorkflowRef(name, { cwd: process.cwd() })).definition;
const flow = await load("scout");
const { nodes } = flow;
const builder = (await load("build-slice")).nodes.build;
const input = flow.input({ task: "Show one list row.", target: "src/row.rs" });
const state = { runId: "test-run", startedAt: new Date().toISOString() };
const found = {
  picks: [{ root: "workflows", file: "build-slice.workflow.ts", from: 10, to: 20 }],
  notes: ["The packet is found by run and digest (build-slice.workflow.ts:24)."],
  questions: [],
  reason: "The caller passes a run and a digest.",
  gap: "",
  wiring: ["Register the module in mod.rs."],
};
const submit = (change = {}) => nodes.scout.validate({ ...found, ...change }, { input });
const walk = (scout, answer) => {
  const packet = nodes.packet.run({ input, outputs: { scout }, state });
  if (!answer) return { packet };
  const ask = { choice: "answer", input: { answer } };
  return {
    packet,
    ask,
    answer: nodes.answer.run({ outputs: { scout, packet, ask }, state }),
  };
};

test("the packet goes to build-slice as it is", () => {
  const scout = submit();
  const packet = nodes.packet.run({ input, outputs: { scout }, state });
  assert.equal(packet.route, "ready");
  const out = nodes.ready.run({ outputs: { scout, packet }, state });
  const prompt = builder.prompt({ input: out });
  for (const text of [input.task, input.target, found.notes[0], "const { run, digest, smoke }"])
    assert.ok(prompt.includes(text), text);
  assert.ok(!prompt.includes(found.wiring[0]));
  assert.deepEqual(out.wiring, found.wiring);
});

test("hints are leads in the prompt only when given", () => {
  const prompt = (value) => nodes.scout.prompt({ input: flow.input(value) });
  const base = { task: "Show one list row.", target: "src/row.rs" };
  assert.match(prompt({ ...base, hints: "see row.rs" }), /leads, not limits: see row\.rs/);
  assert.match(prompt(base), /No starting point is given/);
  assert.ok(!("hints" in flow.input(base)));
  assert.throws(() => flow.input({ ...base, hints: "  " }), /hints must be text/);
  assert.throws(() => flow.input({ ...base, hints: 5 }), /hints must be text/);
});

test("a gap blocks the packet, even with questions", () => {
  const scout = submit({
    gap: "The row type is not in any root.",
    questions: ["Newest first?"],
  });
  const { packet } = walk(scout);
  assert.equal(packet.route, "blocked");
  const out = nodes.blocked.run({ outputs: { scout, packet }, state });
  assert.match(out.reason, /The row type is not in any root\./);
  assert.deepEqual(out.wiring, found.wiring);
  assert.equal(out.digest, packet.digest);
});

test("a question waits for the operator, and the answer reaches the builder", () => {
  const scout = submit({ questions: ["Newest first?"] });
  const packet = nodes.packet.run({ input, outputs: { scout }, state });
  assert.equal(packet.route, "ask");
  const request = nodes.ask.humanDecision.request({
    input,
    outputs: { scout },
  });
  assert.match(JSON.stringify(request), /Newest first\?/);
  const { answer } = walk(scout, "Yes, newest first.");
  assert.equal(answer.route, "ready");
  const out = nodes.ready.run({ outputs: { scout, packet, answer }, state });
  assert.deepEqual(out.wiring, found.wiring);
  assert.match(builder.prompt({ input: out }), /Newest first\?[^]*Yes, newest first\./);
});

test("an answer that makes the packet too big blocks it and keeps it usable", () => {
  const questions = ["Newest first?"];
  const base = walk(submit({ questions, notes: ["x"] })).packet.bytes;
  const scout = submit({ questions, notes: ["x".repeat(46_687 - base - 500)] });
  const { packet, answer } = walk(scout, "y".repeat(3_000));
  assert.ok(packet.bytes <= 46_687);
  assert.equal(answer.route, "blocked");
  assert.match(answer.reason, new RegExp(`${answer.bytes} bytes.*46687`));
  const out = nodes.blocked.run({ outputs: { scout, packet, answer }, state });
  assert.equal(out.reason, answer.reason);
  assert.equal(out.digest, answer.digest);
  assert.ok(existsSync(out.packet));
});

test("a bad submission goes back to the scout with the reason", () => {
  const pick = found.picks[0];
  assert.throws(() => submit({ picks: [{ ...pick, file: "nope.ts" }] }), /File not found/);
  assert.throws(() => submit({ picks: [{ ...pick, to: 9999 }] }), /out of range/);
  assert.throws(() => submit({ questions: "none" }), /Use \[\] for none/);
  assert.throws(() => submit({ wiring: "none" }), /Use \[\] for none/);
  assert.throws(() => submit({ notes: ["x".repeat(50_000)] }), /more than the builder accepts/);
});
