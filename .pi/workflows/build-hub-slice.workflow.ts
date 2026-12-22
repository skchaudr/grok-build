// Write one bench-hub slice as text. The builder has no tools and the checkout is not touched, so slices run side by side.
// @workflow-input id! text A slice id from bench-hub/slices.json, such as home-1
import fs from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { action, agent, defineWorkflow, idempotentEffect } from "@osolmaz/pi-workflows";

type Dict = Record<string, unknown>;
type Region = { path: string; startLine: number; endLine: number };
type Slice = {
  id: string;
  title: string;
  result: string;
  check: string;
  newFiles: string[];
  editsFiles: string[];
  regions: Region[];
  contract?: string;
};
type Edit = { path: string; find: string; replace: string };
type NewFile = { path: string; text: string };

const HUB = ".pi/workflows/bench-hub";
const OUT = path.join(homedir(), ".pi/agent/workflows/bench-hub");
const isRecord = (v: unknown): v is Dict => typeof v === "object" && v !== null && !Array.isArray(v);
const text = (v: unknown): v is string => typeof v === "string" && v.trim().length > 0;
const fail = (message: string): never => {
  throw new Error(message);
};
const read = (rel: string) => fs.readFileSync(path.join(process.cwd(), rel), "utf8");

function sliceOf(input: unknown): { slice: Slice; others: Slice[]; wiring: string[] } {
  const id = isRecord(input) ? input.id : undefined;
  const hub = JSON.parse(read(`${HUB}/slices.json`)) as { slices: Slice[]; wiring: Record<string, string[]> };
  const slice = hub.slices.find((s) => s.id === id);
  if (!slice) return fail(`id must be one of ${hub.slices.map((s) => s.id).join(", ")}`);
  const area = slice.id.split("-")[0] as string;
  return { slice, others: hub.slices.filter((s) => s !== slice && s.id.startsWith(`${area}-`)), wiring: hub.wiring[area] ?? [] };
}

const regionText = (r: Region) =>
  `### ${r.path}:${r.startLine}-${r.endLine}\n\`\`\`\n${read(r.path).split(/\r?\n/).slice(r.startLine - 1, r.endLine).join("\n")}\n\`\`\``;

/** Each edit must match once, in order, on the text left by the edits before it. */
function checkEdits(edits: Edit[], allowed: string[]) {
  const files = new Map<string, string>();
  edits.forEach((e, i) => {
    if (!allowed.includes(e.path)) fail(`edit ${i + 1}: ${e.path} is not a file this slice edits (${allowed.join(", ") || "none"})`);
    const now = files.get(e.path) ?? read(e.path);
    const hits = now.split(e.find).length - 1;
    if (hits !== 1) fail(`edit ${i + 1} in ${e.path}: "find" matches ${hits} times, it must match exactly once. It starts: ${e.find.slice(0, 120)}`);
    const at = now.indexOf(e.find);
    files.set(e.path, now.slice(0, at) + e.replace + now.slice(at + e.find.length));
  });
}

export default defineWorkflow({
  name: "build-hub-slice",
  title: ({ input }) => `Build · ${sliceOf(input).slice.title}`,
  input: (value: unknown) => ({ id: sliceOf(value).slice.id }),
  startAt: "build",
  maxSteps: 6,
  nodes: {
    build: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: [],
      timeoutMs: 45 * 60_000,
      prompt: ({ input }) => {
        const { slice, others, wiring } = sliceOf(input);
        return [
          "You are a builder. You have no tools: write the code from what is below. Other builders write the other slices at the same time, and an integrator then wires, compiles and tests everything.",
          "",
          read("docs/workflow-bench-screens.md"),
          "",
          `# Your slice: ${slice.title}`,
          slice.result,
          `It works when: ${slice.check}`,
          `New files: ${slice.newFiles.join(", ") || "none"}. Existing files you may edit: ${slice.editsFiles.join(", ") || "none"}.`,
          ...(slice.contract ? ["", "# Signatures", read(`${HUB}/${slice.contract}`)] : []),
          "",
          "# Built by others in this area (do not write these)",
          ...others.map((s) => `- ${s.title}: ${s.newFiles.concat(s.editsFiles).join(", ")}`),
          "Left to the integrator:",
          ...wiring.map((w) => `- ${w}`),
          "",
          "# Rules",
          "- Complete code: no placeholders, no TODO, no unused stubs. Include the tests the slice names, in the file's own test module.",
          "- Use only names you can see below or in std. If you need one you cannot see, say which under `notes`.",
          "- Colours only from `Theme`. Nothing on a render path may read a file, start a process or block.",
          "- Keep the screen calm: when unsure whether to show something, leave it out.",
          "",
          "# Code, read from disk just now",
          ...slice.regions.map(regionText),
          "",
          "# Submit",
          "`newFiles` holds whole files. `edits` change existing files: `find` is exact text that occurs exactly once in the file, long enough to be unique, and `replace` takes its place. Edits apply in order.",
        ].join("\n");
      },
      expectedOutput:
        '{ "newFiles": [{ "path": "crates/...", "text": "whole file" }], "edits": [{ "path": "crates/...", "find": "exact text", "replace": "new text" }], "notes": "what the integrator must know" }',
      validate: (output, { input }) => {
        const { slice } = sliceOf(input);
        if (!isRecord(output) || !Array.isArray(output.newFiles) || !Array.isArray(output.edits)) return fail("submit { newFiles, edits, notes }");
        const newFiles = output.newFiles as NewFile[];
        const edits = output.edits as Edit[];
        if (!newFiles.every((f) => isRecord(f) && text(f.path) && text(f.text))) fail("each new file is { path, text }");
        if (!edits.every((e) => isRecord(e) && text(e.path) && text(e.find) && typeof e.replace === "string")) fail("each edit is { path, find, replace }");
        for (const want of slice.newFiles) if (!newFiles.some((f) => f.path === want)) fail(`missing new file ${want}`);
        for (const f of newFiles) if (!slice.newFiles.includes(f.path)) fail(`${f.path} is not one of this slice's new files`);
        if (newFiles.length === 0 && edits.length === 0) fail("the slice changes nothing");
        checkEdits(edits, slice.editsFiles);
        return { id: slice.id, newFiles, edits, notes: typeof output.notes === "string" ? output.notes : "" };
      },
    }),
    save: action({
      effect: idempotentEffect("bench-hub.save"),
      run: ({ outputs }) => {
        const built = outputs.build as { id: string; newFiles: NewFile[]; edits: Edit[]; notes: string };
        fs.mkdirSync(OUT, { recursive: true });
        const file = path.join(OUT, `${built.id}.json`);
        fs.writeFileSync(`${file}.tmp`, JSON.stringify(built, null, 1));
        fs.renameSync(`${file}.tmp`, file);
        const lines = (s: string) => s.split("\n").length;
        return {
          file,
          newLines: built.newFiles.reduce((n, f) => n + lines(f.text), 0),
          edits: built.edits.length,
          notes: built.notes,
        };
      },
    }),
  },
  edges: [{ from: "build", to: "save" }],
});
