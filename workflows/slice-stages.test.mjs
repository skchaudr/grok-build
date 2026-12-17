import { test } from "node:test";
import assert from "node:assert/strict";
import { resolveWorkflowRef } from "../../pi-workflows/dist/workflows/loader.js";
import { compileWorkflowDefinition, compositionMetadata } from "../../pi-workflows/dist/workflows/composition.js";
import { slices } from "./briefs.mjs";
import { workbench } from "./workbench.mjs";
const load = async (name) => (await resolveWorkflowRef(name, { cwd: process.cwd() })).definition;
test("each individual scout uses the intended brief and validation", async () => {
  const flow = await load("scout-slice");
  for (const { id, target, title } of [...slices, ...workbench]) {
    const input = { id };
    assert.ok(flow.title({ input }).includes(title));
    assert.ok(
      flow.nodes.scout.prompt({ input, outputs: { index: { [id]: {} } } }).includes(target),
    );
  }
  assert.throws(
    () =>
      flow.nodes.scout.validate({
        reason: "wrong path",
        picks: [{ root: "pager", file: "missing.rs", from: 1, to: 1 }],
      }),
    /relative/,
  );
  assert.throws(() => flow.title({ input: { id: 0 } }), /numeric/);
});
test("Fable receives only the packet and submits source, with no project tools", async () => {
  const {
    nodes: { build },
  } = await load("build-slice");
  assert.equal(build.agent, "claude");
  assert.equal(build.model, "claude-fable-5-2");
  assert.deepEqual(build.allowedTools, []);
  for (const smoke of ["rust", "ts"])
    assert.match(build.prompt({ input: { smoke } }), /only workflow submit/);
  for (const input of [
    {},
    { run: "../other", digest: "a".repeat(64) },
    { run: "ok", digest: "../../bad" },
  ])
    assert.throws(() => build.prompt({ input }), /digest/);
  for (const code of ["", null, "  ```rs\nfn demo() {}\n```"])
    assert.throws(() => build.validate({ code }));
  assert.deepEqual(build.validate({ code: "fn main() {}", analysis: "omit" }), {
    code: "fn main() {}",
  });
});
test("the builder may say the code belongs elsewhere, and build-slice has a built exit", async () => {
  const flow = await load("build-slice");
  const { build } = flow.nodes;
  // The loader drops exits from its result. The parent's mounts list them, and the PIW compiler checks them.
  assert.match(flow.source, /build-slice\.workflow\.ts$/);
  const parent = compileWorkflowDefinition(await load("build-part"));
  const mount = compositionMetadata(parent).snapshot.mounts.find((m) => m.workflowName === "build-slice");
  assert.deepEqual(Object.keys(mount.exits), ["built"]);
  assert.deepEqual(build.validate({ code: "x", file: "src/other.rs" }), { code: "x", file: "src/other.rs" });
  for (const file of ["/abs.rs", "../x.rs", "", 5])
    assert.throws(() => build.validate({ code: "x", file }), /relative path/);
  // smoke keeps its exact-line prompt and adds no location advice
  assert.doesNotMatch(build.prompt({ input: { smoke: "ts" } }), /output\.file/);
});
test("integrator is a separate tool-using stage with named areas", async () => {
  const {
    nodes: { integrate },
  } = await load("./workflows/integrate-slices.workflow.ts");
  assert.equal(integrate.model, "sonnet");
  assert.ok(integrate.allowedTools.includes("Edit"));
  assert.throws(() => integrate.prompt({ input: { area: "unknown" } }), /Choose/);
});
