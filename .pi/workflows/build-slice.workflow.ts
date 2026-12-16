// @workflow-input smoke identifier Use rust or ts for a small Fable test. Otherwise set run and digest.
// @workflow-input run identifier Scout run ID from the packet receipt.
// @workflow-input digest identifier Packet SHA-256 from the same receipt (64 lowercase hex digits).
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { agent, defineWorkflow } from "@osolmaz/pi-workflows";

function packet(input: unknown): string {
  const { run, digest, smoke } = (input ?? {}) as Record<string, string>;
  if (smoke === "rust") return "Return exactly this source line: pub fn ok() -> bool { true }";
  if (smoke === "ts") return 'Return exactly this source line: export const text = "✓";';
  if (
    typeof run !== "string" ||
    !/^[a-zA-Z0-9_-]+$/.test(run) ||
    typeof digest !== "string" ||
    !/^[a-f0-9]{64}$/.test(digest)
  ) {
    throw Error("Provide a scout packet run and digest, or smoke rust or ts.");
  }
  const contents = readFileSync(
    join(homedir(), ".pi/agent/workflows/scout-packets", run, digest + ".md"),
  );
  if (createHash("sha256").update(contents).digest("hex") !== digest)
    throw Error("Packet digest mismatch");
  if (contents.length > 46687) throw Error("Review the packet size with Sab before dispatch");
  return contents.toString("utf8");
}

export default defineWorkflow({
  name: "build-slice",
  title: "Fable · code-only slice",
  startAt: "build",
  nodes: {
    build: agent({
      agent: "claude",
      model: "claude-fable-5-2",
      allowedTools: [],
      timeoutMs: 1200000,
      prompt: ({ input }) =>
        packet(input) +
        "\nUse only the supplied context. Call only workflow submit. Put the complete source in output.code, without fences, tests or commentary.",
      expectedOutput: '{"code":"complete source text"}',
      validate: (value) => {
        const code = (value as { code?: string } | null)?.code;
        if (typeof code !== "string" || !code.trim() || code.trimStart().startsWith("```"))
          throw Error("Submit source in code without markdown fences");
        return { code };
      },
    }),
  },
  edges: [],
});
