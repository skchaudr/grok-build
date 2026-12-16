// @workflow-input demo bool Set true for two sample plans without an agent. Leave brief empty.
// @workflow-input brief text Or describe a plan for Sonnet, e.g. "Make workflow launches easier".
import {
  agent,
  choice,
  compute,
  defineHumanChoices,
  defineWorkflow,
  humanDecision,
  humanDecisionEdge,
  textInput,
} from "@osolmaz/pi-workflows";
import {
  comparePlans,
  type DecisionPresentationBlock,
  type Plan,
  type PlanSlice,
} from "./plan-comparison.ts";

// Input is a brief (a Sonnet planner proposes and refines) or {demo:true} (two fixed proposals, no agent).
type ReviewInput = { brief: string } | { demo: true };

type Record_ = { previous: Plan; notes: string; revisions: number };
type Proposal = { plan: Plan; previous: Plan | null; revisions: number; notes: string };

const MAX_STEPS = 80;

function parseInput(value: unknown): ReviewInput {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    throw new Error("plan-review input must be an object: {brief:string} or {demo:true}");
  }
  const raw = value as Record<string, unknown>;
  if (raw.demo === true) {
    if (raw.brief !== undefined)
      throw new Error("plan-review input takes a brief or demo, not both");
    return { demo: true };
  }
  if (typeof raw.brief !== "string" || raw.brief.trim() === "") {
    throw new Error("plan-review input requires a non-empty brief, or demo:true");
  }
  return { brief: raw.brief.trim() };
}

const isDemo = (input: unknown) => (input as { demo?: boolean }).demo === true;

function validatePlan(output: unknown): Plan {
  if (output === null || typeof output !== "object" || Array.isArray(output)) {
    throw new Error("plan output must be an object { slices, rationale, openQuestions }");
  }
  const raw = output as Record<string, unknown>;
  if (!Array.isArray(raw.slices) || raw.slices.length < 1)
    throw new Error("plan output requires at least one slice");
  const seen = new Set<string>();
  const slices = raw.slices.map((slice, index) => {
    const id = (slice as { id?: unknown } | null)?.id;
    if (typeof id !== "string" || id.trim() === "")
      throw new Error(`slice ${index + 1} requires a non-empty string id`);
    if (seen.has(id.trim())) throw new Error(`slice id "${id.trim()}" is used twice`);
    seen.add(id.trim());
    const task = (slice as { task?: unknown }).task;
    if (typeof task !== "string" || task.trim() === "")
      throw new Error(`slice "${id.trim()}" requires a task`);
    const item = slice as PlanSlice;
    for (const key of ["files", "allowedTools"] as const) {
      const list = item[key];
      if (list !== undefined && (!Array.isArray(list) || list.some((v) => typeof v !== "string")))
        throw new Error("Expected an array of strings for " + key);
    }
    for (const key of ["agent", "model", "builder", "verifyCmd", "commitMessage"] as const) {
      if (item[key] !== undefined && typeof item[key] !== "string")
        throw new Error("Expected text for " + key);
    }
    if (
      item.needs !== undefined &&
      (!item.needs ||
        typeof item.needs !== "object" ||
        Array.isArray(item.needs) ||
        Object.values(item.needs).some((v) => v !== null && typeof v !== "string"))
    )
      throw new Error("Expected a needs object with text values");
    return { ...item, id: id.trim() };
  });
  if (typeof raw.rationale !== "string" || raw.rationale.trim() === "") {
    throw new Error("plan output requires a non-empty rationale");
  }
  if (!Array.isArray(raw.openQuestions) || raw.openQuestions.some((q) => typeof q !== "string")) {
    throw new Error("plan output requires openQuestions as an array of strings (empty when none)");
  }
  return { slices, rationale: raw.rationale.trim(), openQuestions: raw.openQuestions as string[] };
}

const PLAN_EXPECTED_OUTPUT = `{ "slices": [ { "id": "stable-short-id", "task": "what to change, in full", "files": ["repo/relative/file"], "needs": { "change": "...", "use": "...", "pattern": null }, "agent": "...", "model": "...", "allowedTools": ["..."], "commitMessage": "...", "verifyCmd": "..." } ], "rationale": "why these slices, in this order", "openQuestions": ["only what the notes leave open"] }`;

function plannerPrompt(input: unknown, outputs: Record<string, unknown>): string {
  const brief = (input as { brief: string }).brief;
  const record = outputs.record as Record_ | undefined;
  const lines = [
    "PLAN. Propose how to split the work described in the notes into slices. You have no tools: work only from the text below, then submit the plan through the workflow submission.",
    "",
    "Notes:",
    brief,
    "",
    "Every slice needs a short, stable `id` (kebab-case) and a full `task`. `files`, `needs`, `agent`, `model`, `allowedTools`, `commitMessage` and `verifyCmd` are optional but should be set when known. Order the slices so each builds only on earlier ones.",
  ];
  if (record) {
    lines.push(
      "",
      "REVISION. The operator reviewed your previous plan and asked for changes.",
      `Operator notes: ${record.notes}`,
      `Previous plan: ${JSON.stringify(record.previous)}`,
      "Return the complete revised plan; it replaces the previous one. Keep the id of every slice that continues to exist, even if it is reordered or reworded. Use a new id only for a new slice, and drop the id of a removed slice.",
    );
  }
  return lines.join("\n");
}

// Two distinct deterministic proposals: the second reorders, edits, adds and removes against the first.
function demoPlan(revisions: number, notes: string): Plan {
  if (revisions === 0) {
    return {
      slices: [
        {
          id: "parse",
          task: "Parse the operator's request into a typed command.",
          files: ["src/parse.rs"],
          verifyCmd: "cargo test parse",
        },
        {
          id: "store",
          task: "Persist parsed commands to the local store.",
          files: ["src/store.rs"],
          verifyCmd: "cargo test store",
        },
        { id: "docs", task: "Document the command format.", files: ["docs/commands.md"] },
      ],
      rationale: "Parse first, then store, then document.",
      openQuestions: ["Should commands be versioned?"],
    };
  }
  return {
    slices: [
      {
        id: "store",
        task: "Persist parsed commands to the local store, versioned by schema number.",
        files: ["src/store.rs", "src/schema.rs"],
        verifyCmd: "cargo test store",
      },
      {
        id: "parse",
        task: "Parse the operator's request into a typed command.",
        files: ["src/parse.rs"],
        verifyCmd: "cargo test parse",
      },
      {
        id: "cli",
        task: "Expose the commands on the command line.",
        files: ["src/main.rs"],
        verifyCmd: "cargo test cli",
      },
    ],
    rationale: `Store first so parsing can target the schema, then the CLI. Revision notes: ${notes || "(none)"}`,
    openQuestions: [],
  };
}

function sliceBlocks(slice: PlanSlice, index: number): DecisionPresentationBlock[] {
  const fields: Array<{ label: string; value: string }> = [];
  const add = (label: string, value: string | undefined) => {
    if (value && value.trim() !== "") fields.push({ label, value });
  };
  add("Files", slice.files?.join(", "));
  add("Change", slice.needs?.change);
  add("Use", slice.needs?.use);
  add("Pattern", slice.needs?.pattern ?? undefined);
  add("Agent", slice.agent ?? slice.builder);
  add("Model", slice.model);
  add(
    "Permissions",
    slice.allowedTools?.length === 0 ? "No project tools" : slice.allowedTools?.join(", "),
  );
  add("Commit", slice.commitMessage);
  add("Verify", slice.verifyCmd);
  return [
    { kind: "section", title: `${index + 1}. ${slice.id}` },
    { kind: "paragraph", text: slice.task ?? "(no task text)" },
    ...(fields.length > 0 ? [{ kind: "fields" as const, items: fields }] : []),
  ];
}

export function proposalBlocks(proposal: Proposal): DecisionPresentationBlock[] {
  const { plan, previous, notes } = proposal;
  return [
    ...(notes
      ? [
          { kind: "section" as const, title: "Your revision notes" },
          { kind: "preformatted" as const, text: notes },
        ]
      : []),
    ...comparePlans(previous, plan),
    { kind: "section", title: "Current proposal" },
    { kind: "paragraph", text: plan.rationale },
    { kind: "section", title: "Open questions" },
    { kind: "bullets", items: plan.openQuestions.length > 0 ? plan.openQuestions : ["(none)"] },
    ...plan.slices.flatMap(sliceBlocks),
  ];
}

const reviewChoices = defineHumanChoices({
  approve: choice({ label: "Approve: return this exact plan" }),
  revise: choice({
    label: "Revise with notes: propose a new plan from your notes",
    input: textInput({
      name: "notes",
      prompt: "What should change in the plan? (multiple lines allowed)",
      minLength: 1,
      maxLength: 4_000,
    }),
  }),
  cancel: choice({ label: "Cancel: approve nothing" }),
});

export default defineWorkflow<ReviewInput>({
  source: import.meta.url,
  name: "plan-review",
  title: ({ input }) => (isDemo(input) ? "Plan review (demo)" : "Plan review"),
  input: parseInput,
  startAt: "start",
  maxSteps: MAX_STEPS,
  nodes: {
    start: compute({ run: ({ input }) => ({ route: isDemo(input) ? "demo" : "planner" }) }),
    plan_agent: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: [],
      timeoutMs: 600_000,
      prompt: ({ input, outputs }) => plannerPrompt(input, outputs),
      expectedOutput: PLAN_EXPECTED_OUTPUT,
      validate: validatePlan,
    }),
    plan_demo: compute({
      run: ({ outputs }) => {
        const record = outputs.record as Record_ | undefined;
        return demoPlan(record ? 1 : 0, record?.notes ?? "");
      },
    }),
    proposal: compute({
      run: ({ input, outputs }): Proposal => {
        const record = outputs.record as Record_ | undefined;
        const plan = (isDemo(input) ? outputs.plan_demo : outputs.plan_agent) as Plan;
        return {
          plan,
          previous: record?.previous ?? null,
          revisions: record?.revisions ?? 0,
          notes: record?.notes ?? "",
        };
      },
    }),
    gate: humanDecision({
      audience: "operator",
      choices: reviewChoices,
      request: ({ outputs }) => {
        const proposal = outputs.proposal as Proposal;
        const count = proposal.plan.slices.length;
        return {
          title: `Plan review: ${count} slice(s), proposal ${proposal.revisions + 1}`,
          subject: { plan: proposal.plan, revisions: proposal.revisions },
          presentation: {
            schema: "pi-workflows.decision-presentation.v1",
            summary: `${count} proposed slice(s), ${proposal.plan.openQuestions.length} open question(s)`,
            blocks: proposalBlocks(proposal),
          },
        };
      },
    }),
    // The reviewed proposal becomes "previous" for the next one; only proposals that reach the gate are recorded.
    record: compute({
      run: ({ input, outputs }): Record_ & { route: string } => {
        const proposal = outputs.proposal as Proposal;
        const gate = outputs.gate as { input?: { notes?: string } };
        return {
          previous: proposal.plan,
          notes: gate.input?.notes ?? "",
          revisions: proposal.revisions + 1,
          route: isDemo(input) ? "demo" : "planner",
        };
      },
    }),
    approved: compute({
      run: ({ outputs }) => ({ approved: true, plan: (outputs.proposal as Proposal).plan }),
    }),
    cancelled: compute({ run: () => ({ approved: false, plan: null }) }),
  },
  edges: [
    {
      from: "start",
      switch: { on: "$.route", cases: { planner: "plan_agent", demo: "plan_demo" } },
    },
    { from: "plan_agent", to: "proposal" },
    { from: "plan_demo", to: "proposal" },
    { from: "proposal", to: "gate" },
    humanDecisionEdge({
      from: "gate",
      choices: reviewChoices,
      cases: { approve: "approved", revise: "record", cancel: "cancelled" },
    }),
    {
      from: "record",
      switch: { on: "$.route", cases: { planner: "plan_agent", demo: "plan_demo" } },
    },
  ] as never,
});
