// Walks the scout's steps with made-up scout answers. No model, no Gortex, no workflow run.
import { after, test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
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
  gap: "Register the module.",
};
const submit = (change = {}) => nodes.scout.validate({ ...found, ...change }, { input });

test("the packet goes to build-slice as it is", () => {
  const scout = submit();
  const packet = nodes.packet.run({ input, outputs: { scout }, state });
  assert.equal(packet.route, "ready");
  const out = nodes.ready.run({ outputs: { scout, packet }, state });
  const prompt = builder.prompt({ input: out });
  for (const text of [input.task, input.target, found.notes[0], "const { run, digest, smoke }"])
    assert.ok(prompt.includes(text), text);
  assert.ok(!prompt.includes(found.gap));
  assert.equal(out.gap, found.gap);
});

test("a question waits for the operator, and the answer reaches the builder", () => {
  const scout = submit({ questions: ["Newest first?"] });
  const packet = nodes.packet.run({ input, outputs: { scout }, state });
  assert.equal(packet.route, "ask");
  const request = nodes.ask.humanDecision.request({ input, outputs: { scout } });
  assert.match(JSON.stringify(request), /Newest first\?/);
  const ask = { choice: "answer", input: { answer: "Yes, newest first." } };
  const out = nodes.ready.run({ outputs: { scout, packet, ask }, state });
  assert.match(builder.prompt({ input: out }), /Newest first\?[^]*Yes, newest first\./);
});

test("a bad submission goes back to the scout with the reason", () => {
  const pick = found.picks[0];
  assert.throws(() => submit({ picks: [{ ...pick, file: "nope.ts" }] }), /File not found/);
  assert.throws(() => submit({ picks: [{ ...pick, to: 9999 }] }), /out of range/);
  assert.throws(() => submit({ questions: "none" }), /Use \[\] for none/);
  assert.throws(() => submit({ notes: ["x".repeat(50_000)] }), /more than the builder accepts/);
});
