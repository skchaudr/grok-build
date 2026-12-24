// Do one task the hub-panels lead gives out, as one Sonnet or one Haiku. Started by hub-panels.
// @workflow-input task! text What to do
// @workflow-input model! text sonnet or haiku
// @workflow-input calls! number Most tool calls it may make
import { agent, compute, defineWorkflow } from "@osolmaz/pi-workflows";

type Input = { task: string; model: "sonnet" | "haiku"; calls: number };
const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const text = (v: unknown): v is string => typeof v === "string" && v.trim() !== "";
const fail = (message: string): never => {
  throw new Error(message);
};

const worker = (model: string) =>
  agent({
    agent: "claude",
    model,
    allowedTools: ["Read", "Edit", "Write", "Bash"],
    maxToolCalls: (ctx) => (ctx.input as Input).calls,
    timeoutMs: 90 * 60_000,
    prompt: ({ input }) =>
      [
        (input as Input).task,
        "",
        `You have ${(input as Input).calls} tool calls. If they run out, submit what you have and say what is left.`,
        "Report what you saw, with file:line or the command's own output. Never report something as working that you did not see work.",
      ].join("\n"),
    expectedOutput: '{ "report": "what you did and saw", "unfinished": ["what is left; empty when nothing"] }',
    validate: (o) => (isRecord(o) && text(o.report) && Array.isArray(o.unfinished) ? { report: o.report, unfinished: o.unfinished.map(String) } : fail("submit { report, unfinished: [...] }")),
  });

export default defineWorkflow({
  name: "hub-worker",
  title: "Hub panels · worker",
  input: (v: unknown): Input =>
    isRecord(v) && text(v.task) && (v.model === "sonnet" || v.model === "haiku") && Number.isInteger(v.calls)
      ? { task: v.task, model: v.model, calls: v.calls as number }
      : fail("task, model (sonnet or haiku) and calls are required"),
  startAt: "pick",
  maxSteps: 4,
  nodes: {
    pick: compute({ run: ({ input }) => ({ model: (input as Input).model }) }),
    sonnet: worker("sonnet"),
    haiku: worker("haiku"),
  },
  edges: [{ from: "pick", switch: { on: "$.model", cases: { sonnet: "sonnet", haiku: "haiku" } } }],
});
