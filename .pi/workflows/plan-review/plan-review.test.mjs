import { test } from "node:test";
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const loader = await import(
  pathToFileURL(resolve("../pi-workflows/dist/workflows/loader.js")).href
);
const { sourceKind, definition: flow } = await loader.resolveWorkflowRef("plan-review", {
  cwd: process.cwd(),
});

const text = (blocks) => JSON.stringify(blocks);

// Walk the demo path through the node callbacks, as the engine would, with a given gate response.
function demoRound(outputs) {
  const input = { demo: true };
  const plan = flow.nodes.plan_demo.run({ input, outputs });
  const next = { ...outputs, plan_demo: plan };
  next.proposal = flow.nodes.proposal.run({ input, outputs: next });
  const request = flow.nodes.gate.humanDecision.request({ input, outputs: next });
  return { next, request };
}

test("resolves as a project workflow with approve, revise (text input) and cancel", () => {
  assert.equal(sourceKind, "project");
  const choices = flow.nodes.gate.humanDecision.choices;
  assert.deepEqual(Object.keys(choices), ["approve", "revise", "cancel"]);
  assert.equal(choices.revise.input.kind, "text");
  assert.ok(choices.revise.input.minLength >= 1);
  assert.equal(choices.approve.input, undefined);
  const planner = flow.nodes.plan_agent;
  assert.equal(planner.model, "sonnet");
  assert.deepEqual(planner.allowedTools, []);
});

test("input accepts a brief or demo and rejects anything else", () => {
  assert.deepEqual(flow.input({ brief: " notes " }), { brief: "notes" });
  assert.deepEqual(flow.input({ demo: true }), { demo: true });
  assert.throws(() => flow.input({}));
  assert.throws(() => flow.input({ brief: "  " }));
  assert.throws(() => flow.input({ brief: "x", demo: true }));
});

test("demo: first proposal says so, revision shows changes and echoes notes, approve returns exact plan", () => {
  const first = demoRound({});
  assert.match(text(first.request.presentation.blocks), /First proposal/);
  assert.match(text(first.request.presentation.blocks), /Persist parsed commands/);

  const gate = { choice: "revise", input: { notes: "Version the store.\nAdd a CLI." } };
  const record = flow.nodes.record.run({
    input: { demo: true },
    outputs: { ...first.next, gate },
  });
  assert.equal(record.route, "demo");
  assert.deepEqual(record.previous, first.next.proposal.plan);

  const second = demoRound({ ...first.next, gate, record });
  const blocks = text(second.request.presentation.blocks);
  assert.notDeepEqual(second.next.proposal.plan, first.next.proposal.plan);
  assert.match(blocks, /Version the store\.\\nAdd a CLI\./);
  assert.match(blocks, /Changes since the previous proposal/);
  assert.match(blocks, /Added/);
  assert.match(blocks, /Removed/);
  assert.match(blocks, /Moved/);
  assert.match(blocks, /Current proposal/);
  assert.equal(second.next.proposal.previous, first.next.proposal.plan);

  const done = flow.nodes.approved.run({ outputs: second.next });
  assert.deepEqual(second.request.subject.plan, done.plan);
  assert.equal(done.approved, true);
  assert.equal(done.plan, second.next.proposal.plan);
  assert.deepEqual(flow.nodes.cancelled.run({}), { approved: false, plan: null });
});

test("planner prompt carries notes, previous plan and the stable-id rule; output validated", () => {
  const input = { brief: "Build the thing" };
  const first = flow.nodes.plan_agent.prompt({ input, outputs: {} });
  assert.match(first, /Build the thing/);
  assert.doesNotMatch(first, /REVISION/);
  const previous = { slices: [{ id: "a", task: "t" }], rationale: "r", openQuestions: [] };
  const revised = flow.nodes.plan_agent.prompt({
    input,
    outputs: { record: { previous, notes: "split a", revisions: 1 } },
  });
  assert.match(revised, /split a/);
  assert.match(revised, /"id":"a"/);
  assert.match(revised, /Keep the id/);

  const validate = flow.nodes.plan_agent.validate;
  assert.deepEqual(validate(previous), previous);
  for (const bad of [
    { allowedTools: "*" },
    { files: [1] },
    { model: 42 },
    { needs: { change: {} } },
  ])
    assert.throws(() => validate({ ...previous, slices: [{ ...previous.slices[0], ...bad }] }));
  assert.throws(() => validate({ ...previous, slices: [{ task: "t" }] }), /id/);
  assert.throws(
    () => validate({ ...previous, slices: [previous.slices[0], previous.slices[0]] }),
    /twice/,
  );
});

test("graph: revise loops through record back to the planner or demo; approve and cancel end", () => {
  const find = (from) => flow.edges.filter((edge) => edge.from === from);
  const gateCases = find("gate")[0].switch.cases;
  assert.deepEqual(gateCases, { approve: "approved", revise: "record", cancel: "cancelled" });
  assert.deepEqual(find("record")[0].switch.cases, { planner: "plan_agent", demo: "plan_demo" });
  assert.equal(find("approved").length + find("cancelled").length, 0);
});

test("comparison shows commit message changes and unset versus no-tools permissions", () => {
  const plan = (slice) => ({
    slices: [{ id: "a", task: "t", ...slice }],
    rationale: "r",
    openQuestions: [],
  });
  const blocks = (before, after) =>
    text(flow.nodes.gate.humanDecision.request({
      outputs: { proposal: { plan: plan(after), previous: plan(before), revisions: 1, notes: "" } },
    }).presentation.blocks);
  assert.match(blocks({}, { allowedTools: [] }), /\(unset\) → \(no tools\)/);
  assert.match(blocks({ allowedTools: [] }, {}), /\(no tools\) → \(unset\)/);
  assert.match(blocks({ commitMessage: "old" }, { commitMessage: "new" }), /commit message/);
  assert.match(blocks({ allowedTools: [] }, { allowedTools: [] }), /No slice changes/);
});
