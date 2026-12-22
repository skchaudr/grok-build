// Answer one question about the pager for the hub-panels plan. Read-only. Started by hub-panels.
// @workflow-input question! text What to find out
// @workflow-input leads text Where to start looking
import fs from "node:fs";
import path from "node:path";
import { agent, defineWorkflow } from "@osolmaz/pi-workflows";

type Dict = Record<string, unknown>;
const isRecord = (v: unknown): v is Dict => typeof v === "object" && v !== null && !Array.isArray(v);
const text = (v: unknown): v is string => typeof v === "string" && v.trim() !== "";
const fail = (message: string): never => {
  throw new Error(message);
};
const lessons = () => JSON.parse(fs.readFileSync(path.join(process.cwd(), ".pi/workflows/hub-panels/lessons.json"), "utf8")) as string[];

/** A bad path or range goes back to the scout in the same step, with the reason. */
function checkRange(r: unknown) {
  if (!isRecord(r) || !text(r.path) || !Number.isInteger(r.startLine) || !Number.isInteger(r.endLine) || !text(r.why)) return fail("each region is { path, startLine, endLine, why }");
  const [from, to] = [r.startLine as number, r.endLine as number];
  if (path.isAbsolute(r.path) || r.path.split("/").includes("..")) fail(`${r.path}: give a path relative to the repository root`);
  const file = path.join(process.cwd(), r.path);
  if (!fs.existsSync(file) || !fs.statSync(file).isFile()) fail(`${r.path}: no such file`);
  const count = fs.readFileSync(file, "utf8").split("\n").length;
  if (from < 1 || to < from || to > count) fail(`${r.path}:${from}-${to}: out of range (the file has ${count} lines)`);
  return { path: r.path, startLine: from, endLine: to, why: r.why };
}

export default defineWorkflow({
  name: "hub-scout",
  title: "Hub panels · scout",
  input: (v: unknown) => (isRecord(v) && text(v.question) ? { question: v.question, leads: String(v.leads ?? "") } : fail("question is required")),
  startAt: "scout",
  maxSteps: 4,
  nodes: {
    scout: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: ["Read", "Bash(rg:*)"],
      maxToolCalls: 40,
      timeoutMs: 20 * 60_000,
      prompt: ({ input }) => {
        const { question, leads } = input as { question: string; leads: string };
        return [
          "You are a scout. Find what is asked below in this repository. You change nothing and design nothing.",
          "",
          question,
          ...(leads ? [`Start at: ${leads}`] : []),
          "",
          "Builders without tools will work from the line ranges you give, so a range must hold everything needed to use the code: signatures, types, imports, one example of its use.",
          "Earlier scouts left these out:",
          ...lessons().map((l) => `- ${l}`),
          "",
          "Submit ranges, not text. Put anything you could not find under `gaps`; a gap is a useful answer.",
        ].join("\n");
      },
      expectedOutput: '{ "answer": "what you found, briefly", "regions": [{ "path": "crates/...", "startLine": 1, "endLine": 9, "why": "..." }], "gaps": ["..."] }',
      validate: (o) => {
        if (!isRecord(o) || !text(o.answer) || !Array.isArray(o.regions) || !Array.isArray(o.gaps)) return fail("submit { answer, regions, gaps }");
        if (o.regions.length === 0 && o.gaps.length === 0) fail("give at least one region, or say under gaps why there is none");
        return { answer: o.answer, regions: o.regions.map(checkRange), gaps: o.gaps.map(String) };
      },
    }),
  },
  edges: [],
});
