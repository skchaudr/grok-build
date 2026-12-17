// Verify a change. A shell step builds and runs the targeted tests on the Mini.
// Then a fresh Sonnet newcomer tries each goal with only `grok acpx` and the goal. A second Sonnet step,
// which has the full context, turns what they met into a pass or one problem for the stage that owns it.
import { existsSync, readFileSync } from "node:fs";
import {
  agent,
  compute,
  defineWorkflow,
  manualEffect,
  shell,
} from "@osolmaz/pi-workflows";
import {
  MINI,
  OWNERS,
  STAGES,
  checkedTry,
  checksScript,
  findingsOf,
  nextGoal,
  openRoom,
  parseChecks,
  projectFiles,
  roomName,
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
type Try = { goal: string; reached: boolean; steps: string[]; stuck: string[]; guessed: string[] };
type Next = { route: "try" | "review"; n: number; goal?: string; results: Try[] };
type Problem = {
  owner: string;
  summary: string;
  evidence: string;
  repeat: boolean;
  repeatOf?: number;
  question?: string;
  then?: string;
};

const REX = `rex -S ${MINI}`;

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
    // One goal at a time. Each goal gets a new session of the app and a new reviewer.
    next: compute({ run: ({ input, outputs }) => nextGoal((input as Input).done_when, outputs) }),
    open: shell({
      statusDetail: "Open a private terminal on the Mini that has the new build",
      effect: manualEffect("verify.open"),
      timeoutMs: 60_000,
      exec: ({ outputs, state }) => ({
        command: "rex",
        args: openRoom(outputs.checks as Checks, roomName(state.runId, (outputs.next as Next).n)),
        timeoutMs: 45_000,
      }),
      parse: () => ({ open: true }),
    }),
    try: agent({
      statusDetail: "A newcomer tries one goal in the app",
      agent: "claude",
      model: "sonnet",
      allowedTools: ["send", "send-key", "capture"].map((verb) => `Bash(${REX} ${verb}:*)`),
      timeoutMs: 1_800_000,
      // Zero context on purpose. Never add the task, the files, the controls or the checks here.
      prompt: ({ outputs, state }) => {
        const { goal, n } = outputs.next as Next;
        const room = roomName(state.runId, n);
        return [
          "You have never seen this app. Start it with `grok acpx` and try to reach this goal:\n" + goal,
          `A terminal is ready for you. Type into it with \`${REX} send --submit -s ${room} 'TEXT'\`, press keys with \`${REX} send-key -s ${room} KEY\`, and read the screen with \`${REX} capture -s ${room}\`.`,
          "Use only what the app shows you. Do not read source, files or documentation, and run nothing in the terminal except `grok acpx`. Ignore any project notes you were given. If you are stuck, say so. Do not work around it.",
          "Report honestly. reached is true only if you saw the goal happen on the screen. steps is what you did and saw, in order. stuck is each point where the app did not tell you what to do next. guessed is each thing you had to guess, also when the guess was right. Use [] for none.",
        ].join("\n\n");
      },
      expectedOutput: '{"reached":true,"steps":["..."],"stuck":[],"guessed":[]}',
      validate: (out) => checkedTry(out),
    }),
    close: shell({
      statusDetail: "Close that terminal",
      effect: manualEffect("verify.close"),
      timeoutMs: 60_000,
      exec: ({ outputs, state }) => ({
        command: "rex",
        args: ["-S", MINI, "kill", roomName(state.runId, (outputs.next as Next).n)],
        timeoutMs: 45_000,
        allowNonZeroExit: true,
      }),
      parse: (result) => ({ closed: result.exitCode === 0 }),
    }),
    // Full context, and no access to the app: it explains what the newcomers met and names the owner.
    review: agent({
      statusDetail: "Turn what the newcomers met into one problem, or pass",
      agent: "claude",
      model: "sonnet",
      allowedTools: ["Read", "Grep", "Glob"],
      timeoutMs: 1_800_000,
      prompt: ({ input, outputs }) => {
        const { task, files, earlier, controls, issues } = input as Input;
        const checks = outputs.checks as Checks;
        const { results } = (outputs.next ?? { results: [] }) as Next;
        return [
          readFileSync(".pi/agents/delivery-policy.md", "utf8"),
          "You did not write this code. People who had never seen the app tried to reach a goal in it, with no help. Decide whether the change passes. If not, find the cause in the source and name the stage that must fix it. Green tests do not show what a user sees.",
          "Task: " + task,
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
                "What each newcomer met:\n" + JSON.stringify(results, null, 2),
                "A goal that was not reached cannot pass. For a goal that was reached, each stuck or guessed point is a usability finding: decide whether it blocks delivery. You may read source. You may not edit it.",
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
          `Return verdict "pass", or verdict "problem" with exactly one problem. A problem is a delivery blocker: say what happened, where in the source it comes from, and why it must be fixed first. Everything else goes in notes. Notes never cause a repair. Unknown is not broken.`,
          "Owners: scout means context was missing or an integration point was missed. build means the builder's code itself is wrong. integrate means the code is fine but not connected. operator means only the operator can choose; then name the stage that continues after the answer (scout, build or integrate) and write the question.",
          "observed says what the newcomers did and saw, or what you read when the checks failed.",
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
        const results = (outputs.next as Next | undefined)?.results ?? [];
        const findings = findingsOf(results);
        if (v.verdict === "pass") {
          if (checks.status !== "pass")
            throw Error("The checks failed, so this cannot pass. Report the problem you diagnosed.");
          if (results.length === 0) throw Error("Nobody tried the app, so this cannot pass.");
          const missed = results.find((r) => !r.reached);
          if (missed) throw Error(`This goal was not reached, so this cannot pass: ${missed.goal}`);
          if (v.problem !== undefined) throw Error("A pass has no problem.");
          return { route: "pass", observed, notes, findings };
        }
        if (v.verdict !== "problem") throw Error('verdict must be "pass" or "problem".');
        const problem = checkedProblem(v.problem, earlier);
        return { route: problem.owner, observed, notes, findings, problem };
      },
    }),
    pass: compute({
      run: ({ outputs }) => {
        const { observed, notes, findings } = outputs.review as Record<string, unknown>;
        return { observed, notes, findings, checks: { status: "pass" } };
      },
    }),
    ...Object.fromEntries(
      OWNERS.map((owner: string) => [
        "to_" + owner,
        compute({
          run: ({ outputs }) => {
            const { observed, notes, findings, problem } = outputs.review as Record<string, unknown>;
            const { status, failedAt } = outputs.checks as Checks;
            return { problem, observed, notes, findings, checks: { status, ...(failedAt && { failedAt }) } };
          },
        }),
      ]),
    ),
  },
  edges: [
    // Nobody tries an app that does not build.
    { from: "checks", switch: { on: "$.status", cases: { pass: "next", fail: "review" } } },
    { from: "next", switch: { on: "$.route", cases: { try: "open", review: "review" } } },
    { from: "open", to: "try" },
    { from: "try", to: "close" },
    { from: "close", to: "next" },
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
