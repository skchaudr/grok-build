// Write one hub-panels slice, or fix the compile errors in it. The builder asks for code it cannot see. Started by hub-panels, which compiles.
// @workflow-input slices! text Absolute path of the plan's slices file
// @workflow-input id! text Slice id
// @workflow-input fix text Absolute path of this slice's compile errors, when it is being fixed
import fs from "node:fs";
import path from "node:path";
import { action, agent, defineWorkflow, idempotentEffect, type WorkflowNodeContext } from "@osolmaz/pi-workflows";

/**
 *   build    own session   write the slice, or ask for code it cannot see; no tools
 *   fetch    fresh         find what it asked for, read-only; then build again (3 at most)
 *   save                   keep the finished files outside the checkout; hub-panels places every slice at once and compiles
 */

const MAX_FETCHES = 3;

type Dict = Record<string, unknown>;
type Region = { path: string; startLine: number; endLine: number };
type Slice = { id: string; title: string; result: string; check: string; files: string[]; regions: Region[]; code: string };
type Fix = { errors: string; around: Region[] };
type Plan = { how: string; slices: Slice[] };
type Edit = { path: string; find: string; replace: string };
type Built = { need: string[]; files: { path: string; text: string }[]; edits: Edit[]; notes: string };
type Ctx = WorkflowNodeContext;

const isRecord = (v: unknown): v is Dict => typeof v === "object" && v !== null && !Array.isArray(v);
const text = (v: unknown): v is string => typeof v === "string" && v.trim() !== "";
const fail = (message: string): never => {
  throw new Error(message);
};
const at = (rel: string) => path.join(process.cwd(), rel);
const read = (rel: string) => fs.readFileSync(at(rel), "utf8");
const steps = (ctx: Ctx) => ctx.state.steps as unknown as { nodeId: string; outcome: string; output?: unknown }[];
const outputsOf = (ctx: Ctx, id: string) => steps(ctx).filter((s) => s.nodeId === id && s.outcome === "ok").map((s) => s.output as Dict);

function load(input: unknown) {
  const { slices, id } = input as { slices: string; id: string };
  const plan = JSON.parse(fs.readFileSync(slices, "utf8")) as Plan;
  const slice = plan.slices.find((s) => s.id === id) ?? fail(`no slice ${id} in ${slices}`);
  const { fix } = input as { fix?: string };
  return { plan, slice, fix: fix ? (JSON.parse(fs.readFileSync(fix, "utf8")) as Fix) : undefined };
}

const show = (r: Region) => `### ${r.path}:${r.startLine}-${r.endLine}\n\`\`\`\n${read(r.path).split("\n").slice(r.startLine - 1, r.endLine).join("\n")}\n\`\`\``;

/** The slice's files after this submission. Each edit must match once, in order. */
function applied(built: Built, slice: Slice) {
  const out = new Map<string, string>();
  for (const f of built.files) {
    if (!slice.files.includes(f.path)) fail(`${f.path} is not one of this slice's files: ${slice.files.join(", ")}`);
    out.set(f.path, f.text.endsWith("\n") ? f.text : `${f.text}\n`);
  }
  built.edits.forEach((e, i) => {
    if (!slice.files.includes(e.path)) fail(`edit ${i + 1}: ${e.path} is not one of this slice's files: ${slice.files.join(", ")}`);
    const now = out.get(e.path) ?? read(e.path);
    const hits = now.split(e.find).length - 1;
    if (hits !== 1) fail(`edit ${i + 1} in ${e.path}: "find" matches ${hits} times, it must match exactly once. It starts: ${e.find.slice(0, 120)}`);
    const k = now.indexOf(e.find);
    out.set(e.path, now.slice(0, k) + e.replace + now.slice(k + e.find.length));
  });
  return out;
}

export default defineWorkflow({
  name: "hub-build",
  title: ({ input }) => `Hub panels · build ${(input as { id: string }).id}`,
  input: (v: unknown) => (isRecord(v) && text(v.slices) && text(v.id) ? { slices: v.slices, id: v.id, ...(text(v.fix) ? { fix: v.fix } : {}) } : fail("slices and id are required")),
  startAt: "build",
  maxSteps: 40,
  nodes: {
    build: agent({
      agent: "claude",
      model: "sonnet",
      session: "builder",
      allowedTools: [],
      timeoutMs: 45 * 60_000,
      prompt: (ctx) => {
        const { plan, slice, fix } = load(ctx.input);
        const last = steps(ctx).at(-1);
        if (last?.nodeId === "fetch") {
          const got = last.output as { answer: string; regions: Region[] };
          return ["Here is what you asked for. Finish the slice, then submit it.", got.answer, ...got.regions.map(show)].join("\n\n");
        }
        return [
          "You are a builder. You have no tools: write the code from what is below. Other builders write the other slices at the same time.",
          ...(fix
            ? ["This slice is written and in the checkout, but it does not compile. Fix every error below in one go and change nothing else. Use `edits` against the files as they are now.", "", "# Errors", fix.errors, "", "# The code around them", ...fix.around.map(show)]
            : ["The files already exist with their signatures, and everything is already connected and compiles. Fill in your part and keep the signatures."]),
          "",
          read("docs/hub-panels.md"),
          "",
          `# Your slice: ${slice.title}`,
          slice.result,
          `It works when: ${slice.check}`,
          `Your files: ${slice.files.join(", ")}`,
          "",
          "# How the pieces connect",
          plan.how,
          "",
          "# Written by others",
          ...plan.slices.filter((s) => s !== slice).map((s) => `- ${s.title}: ${s.files.join(", ")}`),
          "",
          "# Rules",
          "- If you need code you cannot see below, do not guess: submit only `need`, with every question you have. You get the code and carry on here.",
          "- Finished code, with the slice's tests in the file's own test module.",
          "- Colours only from `Theme`. Nothing on a render path reads a file, starts a process or blocks.",
          "- When unsure whether to show something, leave it out.",
          "",
          "# Your files now",
          ...slice.files.map((f) => {
            const body = read(f);
            const lines = body.split("\n").length;
            return lines > 600 ? `### ${f}: ${lines} lines, the parts you need are below` : `### ${f}\n\`\`\`\n${body}\n\`\`\``;
          }),
          "",
          "# Code to use",
          slice.code,
          "",
          "`files` replaces a whole file; use it for the small new ones. `edits` change a file in place: `find` is exact text that occurs once.",
        ].join("\n");
      },
      expectedOutput:
        '{ "need": ["what you must see before you can finish; empty when submitting code"], "files": [{ "path": "...", "text": "whole file" }], "edits": [{ "path": "...", "find": "...", "replace": "..." }], "notes": "what the integrator must know" }',
      validate: (o, ctx) => {
        if (!isRecord(o)) return fail("submit { need, files, edits, notes }");
        const built: Built = {
          need: Array.isArray(o.need) ? o.need.filter(text) : [],
          files: (Array.isArray(o.files) ? o.files : []) as Built["files"],
          edits: (Array.isArray(o.edits) ? o.edits : []) as Edit[],
          notes: typeof o.notes === "string" ? o.notes : "",
        };
        if (built.need.length > 0) {
          if (outputsOf(ctx, "fetch").length >= MAX_FETCHES) fail(`you have asked ${MAX_FETCHES} times; finish with what you have and put the rest under notes`);
          return { route: "fetch", need: built.need, files: [], edits: [], notes: built.notes };
        }
        if (!built.files.every((f) => isRecord(f) && text(f.path) && text(f.text))) fail("each file is { path, text }");
        if (!built.edits.every((e) => isRecord(e) && text(e.path) && text(e.find) && typeof e.replace === "string")) fail("each edit is { path, find, replace }");
        if (built.files.length + built.edits.length === 0) fail("submit code, or say under need what is missing");
        applied(built, load(ctx.input).slice);
        return { route: "save", need: [], files: built.files, edits: built.edits, notes: built.notes };
      },
    }),

    fetch: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: ["Read", "Bash(rg:*)"],
      maxToolCalls: 20,
      timeoutMs: 15 * 60_000,
      prompt: ({ outputs }) =>
        [
          "You are a scout. A builder without tools needs to see this code. Find it and give the line ranges that hold it, imports included. Change nothing.",
          ...(outputs.build as Built).need.map((n) => `- ${n}`),
          "If something does not exist, say so in the answer.",
        ].join("\n"),
      expectedOutput: '{ "answer": "a direct answer to each question", "regions": [{ "path": "crates/...", "startLine": 1, "endLine": 9 }] }',
      validate: (o) => {
        if (!isRecord(o) || !text(o.answer) || !Array.isArray(o.regions)) return fail("submit { answer, regions }");
        const regions = o.regions.map((r: unknown): Region => {
          if (!isRecord(r) || !text(r.path) || !Number.isInteger(r.startLine) || !Number.isInteger(r.endLine)) return fail("each region is { path, startLine, endLine }");
          if (path.isAbsolute(r.path) || r.path.split("/").includes("..") || !fs.existsSync(at(r.path))) fail(`${r.path}: no such file in the repository`);
          const count = read(r.path).split("\n").length;
          const [from, to] = [r.startLine as number, r.endLine as number];
          if (from < 1 || to < from || to > count) fail(`${r.path}:${from}-${to}: out of range (the file has ${count} lines)`);
          return { path: r.path, startLine: from, endLine: to };
        });
        return { answer: o.answer, regions };
      },
    }),

    save: action({
      effect: idempotentEffect("hub-panels.save-slice"),
      run: (ctx) => {
        const { slice } = load(ctx.input);
        const saved = path.join(path.dirname((ctx.input as { slices: string }).slices), `${ctx.state.runId}.json`);
        fs.writeFileSync(saved, JSON.stringify([...applied(ctx.outputs.build as Built, slice)].map(([file, body]) => ({ path: file, text: body }))));
        return { id: slice.id, saved, asked: outputsOf(ctx, "build").flatMap((b) => b.need as string[]), notes: (ctx.outputs.build as Built).notes };
      },
    }),
  },
  edges: [
    { from: "build", switch: { on: "$.route", cases: { fetch: "fetch", save: "save" } } },
    { from: "fetch", to: "build" },
  ],
});
