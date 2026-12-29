// Write one round 3 packet as text with Opus 5.6. No tools and the checkout is not touched, so packets run side by side, each as its own run. fork-round-3 starts these.
// @workflow-input id! text The packet's id, such as copy-keys
// @workflow-input dir! text The build folder of the round 3 run, with the packet in _packets/<id>.md
// @workflow-input repo! text The repository's folder name inside that build folder
// @workflow-input outputs! list The files the packet returns
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { action, agent, assistantMessage, defineWorkflow, idempotentEffect } from "@osolmaz/pi-workflows";

type Input = { id: string; dir: string; repo: string; outputs: string[] };
/**
 * Claude steps run on this Mac's installed Claude Code. Without this the server uses the older one inside acpx's cached
 * adapter, which refuses `claude-opus-5-6` ("Invalid value for config option model") and means Opus 5.5 by `opus`.
 */
const CLAUDE = path.join(homedir(), ".local/bin/claude");
if (fs.existsSync(CLAUDE)) process.env.CLAUDE_CODE_EXECUTABLE = CLAUDE;
const MODEL = "claude-opus-5-6";
/** Its `split_files` reads every packet's return, so Opus and Neon are read the same way. */
const ENGINE = path.join(homedir(), "repos/pi-workflows/skills/parallel-slices/scripts/slices.py");
const text = (v: unknown): v is string => typeof v === "string" && v.trim() !== "";
function fail(message: string): never {
  throw new Error(message);
}

function parse(value: unknown): Input {
  const v = (value ?? {}) as Partial<Input>;
  if (!text(v.id) || !text(v.dir) || !text(v.repo) || !Array.isArray(v.outputs) || !v.outputs.length || !v.outputs.every(text)) return fail("input is { id, dir, repo, outputs }");
  if (v.outputs.some((o) => path.isAbsolute(o) || path.normalize(o) !== o || o.startsWith(".."))) fail("outputs are paths inside the repository");
  return { id: v.id, dir: v.dir, repo: v.repo, outputs: v.outputs };
}

export default defineWorkflow({
  name: "round-3-packet",
  title: ({ input }) => `Round 3 packet · ${(input as Input).id}`,
  input: parse,
  startAt: "write",
  maxSteps: 4,
  nodes: {
    write: agent({
      agent: "claude",
      model: MODEL,
      allowedTools: [],
      timeoutMs: 60 * 60_000,
      prompt: ({ input }) => {
        const { id, dir, outputs } = input as Input;
        return [
          fs.readFileSync(path.join(dir, "_packets", `${id}.md`), "utf8"),
          "",
          "# Your reply",
          "Reply with the files as plain text, in the FILE format above, and nothing before, between or after them. All of these, each once:",
          ...outputs.map((o) => `=== FILE: ${o} ===`),
        ].join("\n");
      },
      // Plain text, not a submission: a reply cut off at the output limit is continued where it stopped.
      expectedOutput: assistantMessage(),
    }),
    save: action({
      effect: idempotentEffect("round-3-packet.save"),
      statusDetail: "Check and save the returned files",
      run: ({ input, outputs: done }) => {
        const { id, dir, repo, outputs } = input as Input;
        const reply = String(done.write);
        const returns = path.join(dir, "_returns");
        fs.mkdirSync(returns, { recursive: true });
        fs.writeFileSync(path.join(returns, `${id}.md`), reply);
        const read = spawnSync("python3", ["-c", "import json, runpy, sys\nprint(json.dumps(runpy.run_path(sys.argv[1])['split_files'](sys.stdin.read())))", ENGINE], { input: reply, encoding: "utf8", maxBuffer: 32 * 1024 * 1024 });
        if (read.status !== 0) fail(`the reply could not be read: ${(read.stderr || String(read.error ?? "")).slice(-1000)}`);
        const files = JSON.parse(read.stdout) as Record<string, string>;
        const missing = outputs.filter((o) => !text(files[o]));
        if (missing.length) fail(`not in the reply, or cut off: ${missing.join(", ")}`);
        const noEdits = outputs.filter((o) => o.endsWith(".edits.md") && !files[o]?.includes("## Edit"));
        if (noEdits.length) fail(`no ## Edit sections in ${noEdits.join(", ")}`);
        for (const o of outputs) {
          const to = path.join(dir, repo, o);
          fs.mkdirSync(path.dirname(to), { recursive: true });
          fs.writeFileSync(to, `${files[o]}\n`);
        }
        // Last, because this is what says the packet came back.
        fs.writeFileSync(path.join(returns, `${id}.usage.json`), JSON.stringify({ slice: id, ok: true, error: null, requested: { model: MODEL, agent: "claude" } }, null, 2));
        return { id, files: outputs };
      },
    }),
  },
  edges: [{ from: "write", to: "save" }],
});
