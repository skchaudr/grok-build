// Verify a change. A shell step builds and runs the targeted tests on the Mini.
// Then a fresh Sonnet reviewer judges the real running app against done-when. It cannot edit source.
import { existsSync, readFileSync } from "node:fs";
import {
  agent,
  compute,
  defineWorkflow,
  manualEffect,
  shell,
} from "@osolmaz/pi-workflows";
import {
  OWNERS,
  STAGES,
  checksScript,
  parseChecks,
  projectFiles,
  testPlan,
} from "../../workflows/build-part.mjs";

type Earlier = { n: number; owner: string; stage: string; summary: string; answer?: string };
type Input = {
  task: string;
  done_when: string;
  files: string[];
  earlier: Earlier[];
  controls?: string;
  issues?: string;
};
type Checks = { status: "pass" | "fail"; exitCode: number | null; failedAt?: string; binary?: string; worktree?: string; stdout: string; stderr: string };
type Problem = {
  owner: string;
  summary: string;
  evidence: string;
  repeat: boolean;
  repeatOf?: number;
  question?: string;
  then?: string;
};

const text = (value: unknown, what: string) => {
  if (typeof value !== "string" || !value.trim()) throw Error(`${what} must be text that is not blank.`);
  return value.trim();
};

function parseInput(value: unknown): Input {
  const v = (value ?? {}) as Record<string, unknown>;
  const files = projectFiles(v.files);
  if (files.length === 0) throw Error("files must name at least one changed file.");
  const earlier = v.earlier ?? [];
  if (!Array.isArray(earlier)) throw Error("earlier must be an array. Use [] for none.");
  return {
    task: text(v.task, "task"),
    done_when: text(v.done_when, "done_when"),
    files,
    earlier: earlier as Earlier[],
    ...(typeof v.controls === "string" && { controls: v.controls }),
    ...(typeof v.issues === "string" && { issues: v.issues }),
  };
}

const checkedProblem = (value: unknown, earlier: Earlier[]): Problem => {
  const p = (value ?? {}) as Record<string, unknown>;
  if (!OWNERS.includes(p.owner as string))
    throw Error(`problem.owner must be one of ${OWNERS.join(", ")}.`);
  if (typeof p.repeat !== "boolean") throw Error("problem.repeat must be true or false.");
  if (p.repeat) {
    if (!Number.isInteger(p.repeatOf) || (p.repeatOf as number) < 1 || (p.repeatOf as number) > earlier.length)
      throw Error("A repeat names the earlier problem it repeats: set repeatOf to its number n.");
  } else if (p.repeatOf !== undefined) throw Error("Leave repeatOf out unless repeat is true.");
  if (p.owner === "operator") {
    if (!STAGES.includes(p.then as string))
      throw Error(`An operator problem names the stage that continues after the answer. Set then to ${STAGES.join(", ")}.`);
  } else if (p.then !== undefined) throw Error("Leave then out unless the owner is operator.");
  return {
    owner: p.owner as string,
    summary: text(p.summary, "problem.summary"),
    evidence: text(p.evidence, "problem.evidence"),
    repeat: p.repeat,
    ...(p.repeat && { repeatOf: p.repeatOf as number }),
    ...(p.owner === "operator" && {
      question: text(p.question, "problem.question"),
      then: p.then as string,
    }),
  };
};

const list = (items: string[]) => items.map((item) => "- " + item).join("\n") || "none";
const fence = (title: string, body: string) => `${title}:\n${body.trim() || "(empty)"}`;

export default defineWorkflow<Input>({
  source: import.meta.url,
  name: "verify",
  title: "Verify · build, test, run the app",
  input: parseInput,
  startAt: "checks",
  exits: {
    passed: { from: "pass" },
    scout: { from: "to_scout" },
    build: { from: "to_build" },
    integrate: { from: "to_integrate" },
    operator: { from: "to_operator" },
  },
  nodes: {
    checks: shell({
      statusDetail: "Build and run targeted tests on the Mini",
      effect: manualEffect("verify.checks"),
      timeoutMs: 1_900_000,
      exec: ({ input, state }) => {
        const { files } = input as Input;
        const present = files.filter((file) => existsSync(file));
        const gone = files.filter((file) => !present.includes(file));
        return {
          command: "sh",
          args: ["-c", checksScript({ run: state.runId, present, gone, plan: testPlan(present) })],
          timeoutMs: 1_800_000,
          allowNonZeroExit: true,
        };
      },
      parse: (result) => parseChecks(result),
    }),
    review: agent({
      statusDetail: "Judge the running app against done-when",
      agent: "claude",
      model: "sonnet",
      allowedTools: ["Read", "Grep", "Glob", "Bash(rex:*)"],
      timeoutMs: 1_800_000,
      prompt: ({ input, outputs }) => {
        const { task, done_when, files, earlier, controls, issues } = input as Input;
        const checks = outputs.checks as Checks;
        return [
          readFileSync(".pi/agents/delivery-policy.md", "utf8"),
          "You are a fresh reviewer. You did not write this code. Judge whether the real running app does what done-when says. Green tests do not show what a user sees.",
          "Task: " + task,
          "Done when: " + done_when,
          "Files changed:\n" + list(files),
          ...(controls ? ["Controls the integrator reports:\n" + controls] : []),
          ...(issues ? ["Unresolved issues the integrator reports:\n" + issues] : []),
          `Checks on the Mini (build and targeted tests): ${checks.status}` +
            (checks.failedAt ? `, stopped at "${checks.failedAt}"` : "") +
            (checks.binary ? `\nBuilt app: ${checks.binary} (on the Mini)` : ""),
          fence("Check output", checks.stdout),
          fence("Check errors", checks.stderr),
          ...(checks.status === "pass"
            ? [
                "Run the built app on the Mini through Rex and use the controls the task adds. Use `rex --help`; `rex hosts` lists the machines, and `rex -S HOST ...` runs a command on one. `rex new NAME` makes a session that no app shows. Drive the app with `rex send`, `rex send-key` and `rex capture`. Never run `rex open`. Never select a session in any Rex app. Never use tmux. Open no window on anyone's screen.",
              ]
            : [
                "The checks failed. Do not pass. Diagnose the failure from the output above and the source. Name one problem with its owner and evidence. You may read source. You may not edit it.",
              ]),
          "Earlier problems in this run, each sent to a stage to fix:\n" +
            (earlier
              .map(
                (p) =>
                  `- ${p.n}. [${p.owner}, sent to ${p.stage}] ${p.summary}` +
                  (p.answer ? ` (operator answered: ${p.answer})` : ""),
              )
              .join("\n") || "none"),
          "If the problem you find is the same as an earlier one that was sent back for a fix, set repeat to true and repeatOf to that problem's number n.",
          `Return verdict "pass", or verdict "problem" with exactly one problem. A problem is a delivery blocker: say what you did, what you saw, and why it must be fixed first. Everything else goes in notes. Notes never cause a repair. Unknown is not broken.`,
          "Owners: scout means context was missing or an integration point was missed. build means the builder's code itself is wrong. integrate means the code is fine but not connected. operator means only the operator can choose; then name the stage that continues after the answer (scout, build or integrate) and write the question.",
          "observed says what you ran and saw in the app, or what you read when the checks failed.",
        ].join("\n\n");
      },
      expectedOutput:
        '{"verdict":"pass"|"problem","observed":"...","notes":[],"problem":{"owner":"scout|build|integrate|operator","summary":"...","evidence":"...","repeat":false,"repeatOf":1,"question":"operator only","then":"operator only"}}',
      validate: (out, { input, outputs }) => {
        const { earlier } = input as Input;
        const checks = outputs.checks as Checks;
        const v = (out ?? {}) as Record<string, unknown>;
        const notes = v.notes ?? [];
        if (!Array.isArray(notes) || notes.some((n) => typeof n !== "string"))
          throw Error("notes must be an array of text. Use [] for none.");
        const observed = text(v.observed, "observed");
        if (v.verdict === "pass") {
          if (checks.status !== "pass")
            throw Error("The checks failed, so this cannot pass. Report the problem you diagnosed.");
          if (v.problem !== undefined) throw Error("A pass has no problem.");
          return { route: "pass", observed, notes };
        }
        if (v.verdict !== "problem") throw Error('verdict must be "pass" or "problem".');
        const problem = checkedProblem(v.problem, earlier);
        return { route: problem.owner, observed, notes, problem };
      },
    }),
    pass: compute({
      run: ({ outputs }) => {
        const { observed, notes } = outputs.review as { observed: string; notes: string[] };
        return { observed, notes, checks: { status: "pass" } };
      },
    }),
    ...Object.fromEntries(
      OWNERS.map((owner: string) => [
        "to_" + owner,
        compute({
          run: ({ outputs }) => {
            const { observed, notes, problem } = outputs.review as Record<string, unknown>;
            const { status, failedAt } = outputs.checks as Checks;
            return { problem, observed, notes, checks: { status, ...(failedAt && { failedAt }) } };
          },
        }),
      ]),
    ),
  },
  edges: [
    {
      from: "checks",
      to: "review",
    },
    {
      from: "review",
      switch: {
        on: "$.route",
        cases: {
          pass: "pass",
          scout: "to_scout",
          build: "to_build",
          integrate: "to_integrate",
          operator: "to_operator",
        },
      },
    },
  ] as never,
});
