import { after, test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import path from "node:path";
import { resolveWorkflowRef } from "../../../../pi-workflows/dist/workflows/loader.js";
import { compileWorkflowDefinition } from "../../../../pi-workflows/dist/workflows/composition.js";

const tempDirs = [];
after(() => {
  for (const dir of tempDirs) rmSync(dir, { recursive: true, force: true });
});

test("run-slices loads, compiles, extracts run from packet path, and flags size before build", async () => {
  const { definition } = await resolveWorkflowRef("run-slices", { cwd: process.cwd() });
  const compiled = compileWorkflowDefinition(definition);
  assert.equal(compiled.name, "run-slices");
  assert.ok(compiled.nodes.check_packet, "check_packet node exists before build");
  assert.ok(compiled.nodes.next_integrate, "next_integrate router exists");
  assert.ok(compiled.nodes.install_sync, "install_sync shell step exists");

  const allPrep = compiled.nodes.prepare.run({
    input: { area: "all" },
    state: { steps: [], outputs: {}, results: {} },
    outputs: {},
  });
  assert.equal(allPrep.sliceIds.length, 10);
  assert.deepEqual(allPrep.integrateAreas, ["decisions", "comparison", "workbench"]);

  const run = `test-run-${Date.now()}`;
  const dir = path.join(homedir(), ".pi/agent/workflows/scout-packets", run);
  tempDirs.push(dir);
  mkdirSync(dir, { recursive: true });

  const body = "x".repeat(150_000);
  const digest = createHash("sha256").update(body).digest("hex");
  const packetPath = path.join(dir, `${digest}.md`);
  writeFileSync(packetPath, body, "utf8");

  const packetOutput = { packet: packetPath, digest, bytes: 150_000, gap: "missing caller" };
  const checked = compiled.nodes.check_packet.run({
    input: { area: "decisions" },
    state: {
      steps: [
        { nodeId: "next", status: "completed" },
        { nodeId: "scout/__piw_exit_packet", status: "completed" },
      ],
      outputs: {
        next: { id: 5 },
        scout: { exit: "packet", output: packetOutput },
      },
      results: {},
    },
    outputs: {
      next: { id: 5 },
      "scout/__piw_exit_packet": packetOutput,
    },
  });

  assert.equal(checked.run, run);
  assert.equal(checked.digest, digest);
  assert.match(checked.sizeNotice, /150000 bytes/);
  assert.equal(checked.gapNotice, "missing caller");

  const buildInput = await compiled.nodes.build.run({
    input: { area: "decisions" },
    state: {
      steps: [{ nodeId: "check_packet", status: "completed" }],
      outputs: { check_packet: checked },
      results: {},
    },
    outputs: { check_packet: checked },
  });
  assert.deepEqual(buildInput.input, { run, digest });

  const buildPrompt = compiled.nodes["build/build"].prompt({
    input: { area: "decisions" },
    state: {
      steps: [
        { nodeId: "check_packet", status: "completed" },
        { nodeId: "build", status: "completed", output: buildInput },
      ],
      outputs: { check_packet: checked },
      results: {},
    },
    outputs: { check_packet: checked },
  });
  assert.ok(buildPrompt.startsWith(body));
});

test("build-slice accepts packets over 140061 bytes without throwing", async () => {
  const { definition } = await resolveWorkflowRef("build-slice", { cwd: process.cwd() });
  const run = `test-run-${Date.now()}`;
  const dir = path.join(homedir(), ".pi/agent/workflows/scout-packets", run);
  tempDirs.push(dir);
  mkdirSync(dir, { recursive: true });

  const body = "x".repeat(150_000);
  const digest = createHash("sha256").update(body).digest("hex");
  writeFileSync(path.join(dir, `${digest}.md`), body, "utf8");

  const prompt = definition.nodes.build.prompt({ input: { run, digest } });
  assert.ok(prompt.startsWith(body));

  const validated = definition.nodes.build.validate(
    { code: "pub fn ok() -> bool { true }" },
    { input: { run, digest } },
  );
  assert.match(validated.sizeNotice, /150000 bytes/);
});

test("integrate-slices has Bash enabled and includes generated paths and scout findings", async () => {
  const { definition } = await resolveWorkflowRef("integrate-slices", {
    cwd: process.cwd(),
  });
  assert.ok(definition.nodes.integrate.allowedTools.includes("Bash"));

  const tmp = mkdtempSync(path.join(tmpdir(), "integrate-gen-"));
  tempDirs.push(tmp);
  const saved = path.join(tmp, "decision_view.rs");
  writeFileSync(saved, "pub fn generated() {}", "utf8");

  const prompt = definition.nodes.integrate.prompt({
    input: {
      area: "decisions",
      generated: [
        {
          target: "crates/codegen/xai-grok-pager/src/views/decision_view.rs",
          codePath: saved,
        },
      ],
      scoutFindings: [
        {
          id: 5,
          references: ["pager:src/piw/gate.rs:10-40"],
          reason: "Gate section renders here",
          packetPath: "/tmp/scout-packets/run-abc/digest.md",
          gap: "check narrow width",
        },
      ],
    },
  });

  assert.match(prompt, /Generated modules saved separately/);
  assert.match(prompt, /Scout findings for these slices/);
  assert.match(prompt, /pager:src\/piw\/gate\.rs:10-40/);
  assert.match(prompt, /packet: \/tmp\/scout-packets\/run-abc\/digest\.md/);
  assert.ok(prompt.includes(saved));
  assert.ok(readFileSync(saved, "utf8").includes("generated"));
});

test("scout-slice checks source mtimes against the latest scout step startedAt, not root state.startedAt", async () => {
  const { definition } = await resolveWorkflowRef("scout-slice", { cwd: process.cwd() });
  const target = "crates/codegen/xai-grok-pager/src/views/acpx_modal.rs";
  // Use a future step startedAt after root startedAt; assemble/save should not reject the file based on root startedAt.
  const futureStepStart = new Date(Date.now() + 60_000).toISOString();
  const oldRootStart = new Date(0).toISOString();
  const runId = `test-scout-started-${Date.now()}`;
  tempDirs.push(path.join(homedir(), ".pi/agent/workflows/scout-packets", runId));

  const receipt = definition.nodes.packet.run({
    input: { id: 8 },
    state: {
      runId,
      startedAt: oldRootStart,
      steps: [{ nodeId: "scout", startedAt: futureStepStart, status: "completed" }],
    },
    outputs: {
      scout: {
        picks: [{ root: "pager", file: "src/views/acpx_modal.rs", from: 1, to: 5 }],
        reason: "Check modal",
        gap: "",
      },
    },
  });
  assert.ok(receipt.digest);
});
