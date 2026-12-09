import crypto from "node:crypto";
import path from "node:path";
import { WorkflowClient } from "/Users/sab-mini/repos/pi-workflows/dist/client/client.js";

const [, , cmd, arg1, arg2] = process.argv;

if (!cmd) {
  console.error("Usage: node wf-ctl.mjs <status|resolve|start|get|cancel> [arg1] [arg2]");
  process.exit(1);
}

const client = new WorkflowClient();

function makeRunId(workflowName) {
  const ts = new Date().toISOString().replace(/[-:.]/g, "");
  const suffix = crypto.randomBytes(4).toString("hex");
  return `${ts}-${workflowName}-${suffix}`;
}

try {
  await client.ensureAvailable();
  if (cmd === "status") {
    const res = await client.request({ operation: "server.status" });
    console.log(JSON.stringify(res, null, 2));
  } else if (cmd === "resolve") {
    if (!arg1 || !arg2) throw new Error("resolve requires <workflowPath> <cwd>");
    const resolved = await client.resolveWorkflow({ workflowRef: arg1, cwd: arg2 });
    const snapshot = resolved.definitionSnapshot ?? {};
    console.log(
      JSON.stringify(
        {
          ok: true,
          workflowName: resolved.workflowName,
          definitionDigest: resolved.definitionDigest,
          nodeCount: Array.isArray(snapshot.nodes)
            ? snapshot.nodes.length
            : snapshot.nodes && typeof snapshot.nodes === "object"
              ? Object.keys(snapshot.nodes).length
              : null,
        },
        null,
        2,
      ),
    );
  } else if (cmd === "start") {
    if (!arg1 || !arg2) throw new Error("start requires <workflowPath> <cwd>");
    const projectPath = path.resolve(arg2);
    const resolved = await client.resolveWorkflow({ workflowRef: arg1, cwd: projectPath });
    const runId = makeRunId(resolved.workflowName);
    const res = await client.request({
      operation: "run.start",
      runId,
      payload: {
        projectPath,
        workflowName: resolved.workflowName,
        workflowSourceRef: resolved.workflowSourceRef,
        workflowSource: resolved.workflowSource,
        definitionDigest: resolved.definitionDigest,
        definitionSnapshot: resolved.definitionSnapshot,
        input: {},
        launchOptions: {},
        originSessionId: `agy-ctl-${runId}`,
        executionMode: "headless",
      },
    });
    console.log(JSON.stringify({ runId, ...res }, null, 2));
  } else if (cmd === "get") {
    if (!arg1) throw new Error("get requires <runId>");
    const run = await client.getRun(arg1);
    console.log(JSON.stringify(run, null, 2));
  } else if (cmd === "cancel") {
    if (!arg1) throw new Error("cancel requires <runId>");
    const res = await client.request({ operation: "run.cancel", runId: arg1 });
    console.log(JSON.stringify(res, null, 2));
  } else {
    throw new Error(`Unknown command: ${cmd}`);
  }
} finally {
  await client.close();
}
