// @workflow-input smoke identifier Use rust or ts for a small Fable test. Otherwise set run and digest.
// @workflow-input run identifier Scout run ID from the packet receipt.
// @workflow-input digest identifier Packet SHA-256 from the same receipt (64 lowercase hex digits).
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { agent, defineWorkflow } from "@osolmaz/pi-workflows";
import { relativeFile } from "./lib/build-part.mjs";

const NOTICE_BYTES = 140_061; // 3x the original 46,687-byte (~12k token) threshold; notice-only, never blocks.

function packet(input: unknown): { text: string; sizeNotice?: string } {
  const { run, digest, smoke } = (input ?? {}) as Record<string, string>;
  if (smoke === "rust") return { text: "Return exactly this source line: pub fn ok() -> bool { true }" };
  if (smoke === "ts") return { text: 'Return exactly this source line: export const text = "✓";' };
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
  const sizeNotice =
    contents.length > NOTICE_BYTES
      ? `Packet is ${contents.length} bytes (exceeds ${NOTICE_BYTES}-byte notice threshold).`
      : undefined;
  return { text: contents.toString("utf8"), ...(sizeNotice && { sizeNotice }) };
}

const SUBMIT =
  "\nUse only the supplied context. Call only workflow submit. Put the complete source in output.code, without fences, tests or commentary.";
// The packet's Target line is a suggestion. A builder that disagrees says where the code belongs.
const WHERE =
  " The Target line is a suggested location. If your judgment is that the code belongs in another file, also put that relative path in output.file. Otherwise leave file out.";

export default defineWorkflow({
  source: import.meta.url,
  name: "build-slice",
  exits: { built: { from: "build" } },
  title: "Fable · code-only slice",
  startAt: "build",
  nodes: {
    build: agent({
      agent: "claude",
      model: "claude-fable-5-2",
      allowedTools: [],
      timeoutMs: 1200000,
      prompt: ({ input }) =>
        packet(input).text + SUBMIT + ((input as { smoke?: string })?.smoke ? "" : WHERE),
      expectedOutput: '{"code":"complete source text","file":"optional/relative/path"}',
      validate: (value, context) => {
        const { code, file } = (value ?? {}) as { code?: string; file?: string };
        if (typeof code !== "string" || !code.trim() || code.trimStart().startsWith("```"))
          throw Error("Submit source in code without markdown fences");
        const sizeNotice = context?.input ? packet(context.input).sizeNotice : undefined;
        return {
          code,
          ...(file !== undefined && { file: relativeFile(file, "file") }),
          ...(sizeNotice && { sizeNotice }),
        };
      },
    }),
  },
  edges: [],
});
