// Read one area of the workflow bench and say how many slices it takes. Read-only; starts nothing else.
// @workflow-input area! text home, bench, modal, modal-run or modal-detail
import fs from "node:fs";
import path from "node:path";
import { agent, defineWorkflow } from "@osolmaz/pi-workflows";

const INDEX = "/Users/sab-mini/repos/grok-build";
const PAGER = "crates/codegen/xai-grok-pager";

const AREAS = {
  home: {
    title: "home screen",
    ask: [
      "The Home screen: `grok acpx` opens on the workflow list instead of the chat welcome screen. It lists every workflow the project offers, never-run ones included, with the last result.",
      "Two known faults belong to this area. The `/flow` picker (`flow_picker_options` in the grok-acpx-acp agent) lists only workflows from run history. While that picker waits for the person, the pager still shows that it is waiting for the agent to accept the prompt, because the picker sends no session update (`app/prompt_ack.rs`).",
    ],
    leads: "views/workflow_workbench.rs, views/workflow_library.rs, views/welcome/, app/event_loop.rs near ACPX_AGENT_NAME, actions/defaults.rs OpenWorkflows",
  },
  bench: {
    title: "design bench",
    ask: [
      "The Bench: a workflow opens on its steps, Enter opens the settings popup, `Prompt` opens an editor, steps can be added and removed, a new workflow starts empty, and edits are written into the real `.workflow.ts` file and then checked.",
      "Workflow files are TypeScript, and prompts are often built by code instead of being plain text. Say how the pager can read steps and settings, how it writes one change without disturbing the rest of the file, and what it shows for a value that code computes. `pi-workflows check <name> --cwd <dir> --json` reports graph counts and checks.",
    ],
    leads: "views/workflow_workbench.rs, views/workflow_preview.rs, views/workflow_design.rs, views/workflow_config.rs, views/settings_modal/, views/pi_settings/, .pi/workflows/message-viewer-return.workflow.ts",
  },
  modal: {
    title: "acpx modal",
    ask: [
      "The acpx modal (F4: ledger, run view, detail, inspector). It is mostly good and needs a little de-cramming. Name what crowds each screen, and for each item say whether a toggle, a filter or a popup should hold it, or whether it stays. Keep every capability reachable and keep the existing keys.",
    ],
    leads: "views/acpx_modal.rs, views/acpx_modal/{ledger,run,detail,inspector,modal_view}.rs, src/acpx/bundle.rs",
  },
  "modal-run": {
    title: "acpx modal, run view",
    ask: [
      "Only the run view of the acpx modal: run.rs and modal_view.rs. It is mostly good and needs a little de-cramming. Read the render functions, name what crowds the screen at 80 and at 160 columns, and say for each item whether an existing toggle, a filter or a popup should hold it, or whether it stays. Keep every capability reachable and keep the existing keys. Submit one slice.",
      "An earlier scout read only the opening parts: RunView state and keys in run.rs 137-260 and 424-700. It found existing toggles v (graph), n (noise), m/z (graph zoom), M/Z (detail zoom). Start at the render functions. The waiting-gate banner stays visible.",
    ],
    leads: "views/acpx_modal/run.rs, views/acpx_modal/modal_view.rs",
  },
  "modal-detail": {
    title: "acpx modal, step detail",
    ask: [
      "Only the detail panel and the step inspector of the acpx modal: detail.rs and inspector.rs. They are mostly good and need a little de-cramming. Read the render functions, name what crowds each screen, and say for each item whether an existing fold, a toggle or a popup should hold it, or whether it stays. Keep every capability reachable and keep the existing keys and what y, Y and v copy. Submit one slice.",
      "An earlier scout read only the first 140 lines of detail.rs and 260 of inspector.rs, and suggested headline facts first with the rest under folds, and the inspector opening on Error for a failed step. Check both against the code.",
    ],
    leads: "views/acpx_modal/detail.rs, views/acpx_modal/inspector.rs",
  },
} as const;

type Dict = Record<string, unknown>;
const isRecord = (v: unknown): v is Dict => typeof v === "object" && v !== null && !Array.isArray(v);
const text = (v: unknown): v is string => typeof v === "string" && v.trim().length > 0;
const texts = (v: unknown): v is string[] => Array.isArray(v) && v.every(text);
const fail = (message: string): never => {
  throw new Error(message);
};

function area(input: unknown) {
  const key = isRecord(input) ? input.area : undefined;
  if (typeof key !== "string" || !Object.hasOwn(AREAS, key)) return fail(`area must be one of ${Object.keys(AREAS).join(", ")}`);
  return AREAS[key as keyof typeof AREAS];
}

/** A bad path or range goes back to the scout in the same step, with the reason. */
function checkRange(r: unknown) {
  if (!isRecord(r) || !text(r.path) || !Number.isInteger(r.startLine) || !Number.isInteger(r.endLine)) {
    return fail("each region is { path, startLine, endLine }");
  }
  const [from, to] = [r.startLine as number, r.endLine as number];
  if (path.isAbsolute(r.path) || r.path.split("/").includes("..")) fail(`${r.path}: give a path relative to the repository root`);
  const file = path.join(process.cwd(), r.path);
  if (!fs.existsSync(file) || !fs.statSync(file).isFile()) fail(`${r.path}: no such file`);
  const count = fs.readFileSync(file, "utf8").replace(/\r?\n$/, "").split("\n").length;
  if (from < 1 || to < from || to > count) fail(`${r.path}:${from}-${to}: out of range (the file has ${count} lines)`);
  return { path: r.path, startLine: from, endLine: to };
}

export default defineWorkflow({
  name: "scout-area",
  title: ({ input }) => `Scout · ${area(input).title}`,
  input: (value: unknown) => {
    area(value);
    return { area: (value as { area: string }).area };
  },
  startAt: "scout",
  maxSteps: 5,
  nodes: {
    scout: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: ["Read", "Bash(ssh sab-air gortex:*)"],
      maxToolCalls: 40,
      timeoutMs: 20 * 60_000,
      prompt: ({ input }) => {
        const a = area(input);
        return [
          `You are the scout for one area: the ${a.title}. You read code and propose slices. You change nothing.`,
          "",
          fs.readFileSync(path.join(process.cwd(), "docs/workflow-bench-screens.md"), "utf8"),
          "",
          "# Your area",
          ...a.ask,
          `Starting points, under ${PAGER}/src unless the path says otherwise: ${a.leads}`,
          "",
          "# Finding code",
          "Use the Gortex code graph, which holds this same code on sab-air:",
          `  ssh sab-air gortex call search --index ${INDEX} --format gcx --arg limit=8 --arg query=<symbol or word>`,
          "The same relative path is the file here. Read only the line ranges you need.",
          "",
          "# What to submit",
          "How many slices does this area take, and why that number? A slice is one builder's work: it can be written at the same time as the others and has one clear result on screen.",
          "Two slices may not edit the same existing file. Where they would meet, put the shared edit under `wiring`, which the integrator does afterwards.",
          "Builders have no tools. Each gets its slice text and its `regions`, read from disk, so include every line range it edits, calls or copies the style of. Give ranges, not text.",
          "Reuse the pager's existing widgets and keys, and name them. `check` says what a person sees or presses to know the slice works.",
        ].join("\n");
      },
      expectedOutput:
        '{ "slices": [{ "title": "...", "result": "what it builds", "newFiles": ["path"], "editsFiles": ["path"], "regions": [{ "path": "crates/...", "startLine": 1, "endLine": 9 }], "check": "..." }], "why": "why this many", "wiring": ["edit left to the integrator"], "testFilters": ["module::path"], "open": ["a product question only Sab can answer; usually empty"] }',
      validate: (output) => {
        if (!isRecord(output) || !Array.isArray(output.slices) || output.slices.length === 0) return fail("slices must be a nonempty list");
        const owner = new Map<string, string>();
        const slices = output.slices.map((s: unknown) => {
          if (!isRecord(s) || !text(s.title) || !text(s.result) || !text(s.check)) return fail("each slice needs title, result and check");
          if (!texts(s.newFiles) || !texts(s.editsFiles)) return fail(`${s.title}: newFiles and editsFiles must be lists of paths`);
          if (!Array.isArray(s.regions) || s.regions.length === 0) return fail(`${s.title}: regions must be a nonempty list`);
          for (const file of [...s.newFiles, ...s.editsFiles]) {
            if (owner.has(file)) fail(`${file} is in both "${owner.get(file)}" and "${s.title}"; give it one owner or move the edit to wiring`);
            owner.set(file, s.title);
          }
          return { title: s.title, result: s.result, check: s.check, newFiles: s.newFiles, editsFiles: s.editsFiles, regions: s.regions.map(checkRange) };
        });
        if (!text(output.why)) fail("why must say why this many slices");
        for (const key of ["wiring", "testFilters", "open"]) if (!texts(output[key])) fail(`${key} must be a list of strings`);
        return { slices, why: output.why, wiring: output.wiring, testFilters: output.testFilters, open: output.open };
      },
    }),
  },
  edges: [],
});
