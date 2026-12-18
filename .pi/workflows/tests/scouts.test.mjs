import { test } from "node:test";
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { roots, slices } from "../lib/briefs.mjs";
import { query } from "../lib/gortex.mjs";

const loader = await import(
  pathToFileURL(resolve("../pi-workflows/dist/workflows/loader.js")).href
);
const { sourceKind, definition: flow } = await loader.resolveWorkflowRef("scouts", {
  cwd: process.cwd(),
});
test("pager name resolves to a gate-free project workflow", () => {
  assert.equal(sourceKind, "project");
  assert.deepEqual(
    slices.map((s) => s.id),
    [5, 6, 7],
  );
  const order = [flow.startAt];
  for (const step of flow.edges) {
    assert.equal(order.at(-1), step.from);
    order.push(step.to);
  }
  assert.deepEqual(order, [
    "index",
    "scout_5",
    "packet_5",
    "scout_6",
    "packet_6",
    "scout_7",
    "packet_7",
    "summary",
  ]);
  assert.equal(flow.maxSteps, order.length);
  assert.deepEqual(
    order.map((id) => flow.nodes[id].nodeType),
    ["action", "agent", "action", "agent", "action", "agent", "action", "compute"],
  );
});

test("each scout can select any source under a declared alias, without mutable tools", () => {
  for (const { id, target } of slices) {
    const node = flow.nodes["scout_" + id];
    assert.equal(node.model, "sonnet");
    assert.deepEqual(node.allowedTools, [
      "Read",
      "Grep",
      "Glob",
      "Bash(node .pi/workflows/lib/lookup.mjs:*)",
    ]);
    const prompt = node.prompt({
      outputs: { index: { [id]: { matches: [{ file: "another.rs" }] } } },
    });
    assert.ok(prompt.includes("another.rs") && prompt.includes(target));
    assert.doesNotMatch(prompt, /\bAEL\b/);
    const s = {
      picks: [{ root: "pager", file: "src/piw/gate.rs", from: 1, to: 4 }],
      reason: "Shows the caller",
      gap: "",
    };
    assert.deepEqual(node.validate(s), s);
    s.picks[0].root = "bogus";
    assert.throws(() => node.validate(s), /alias/);
  }
});

test("the scout can correct invalid picks before its packet action runs", () => {
  const scout = flow.nodes.scout_5;
  const pick = { root: "pager", file: "src/piw/gate.rs", from: 1, to: 3 };
  const check = (override) =>
    scout.validate({ picks: [{ ...pick, ...override }], reason: "Gate types", gap: "" });
  assert.throws(() => check({ file: roots.pager + "/" + pick.file }), /relative|ENOENT/);
  assert.throws(() => check({ file: "src/no-such-file.rs" }), /relative|ENOENT/);
  assert.throws(() => check({ to: 1000000 }), /out of range/);
  assert.throws(() => check({ file: "src/fixture.ndjson" }), /non-source/);
  assert.throws(() => check({ from: 6, to: 6 }), /blank range/);
  const accepted = check({});
  assert.deepEqual(accepted.picks, [pick]);
  assert.throws(
    () =>
      flow.nodes.packet_5.run({
        outputs: { scout_5: accepted },
        state: { startedAt: "2000-01-01T00:00:00.000Z", runId: "test-drift" },
      }),
    /changed after scouting/,
  );
});

test(
  "real Gortex lookup and scout prompts",
  { skip: process.env.SCOUT_GORTEX_TEST !== "1" },
  async () => {
    const signal = AbortSignal.timeout(160000);
    const index = await flow.nodes.index.run({ signal });
    for (const {
      id,
      start: [alias, term],
    } of slices) {
      const hit = index[id].matches.find((m) => m.symbol.includes(term));
      assert.ok(hit?.line > 0 && !hit.file.startsWith(".."), term);
      assert.ok(flow.nodes["scout_" + id].prompt({ outputs: { index } }).includes(hit.file));
      assert.equal(index[id].root, alias);
    }
    const data = await query(roots.plans, "explore", ["planOf"], signal);
    assert.match(JSON.stringify(data), /planOf/);
  },
);
