// @workflow-input task! text What to build, and how it should behave.
// @workflow-input done_when! text Goals for someone who has never seen the app, one per line that starts with "- ". Only the reviewers see them.
// @workflow-input hints text Optional leads for the scout: files, symbols or ideas. Not limits.
// @workflow-input target text Optional suggested file for the new code. The scout and builder may depart from it with a reason.
// @workflow-input mini_builds! bool Must be true. Starting the run states that its builds and tests on the Mini are approved.
// scout -> build -> integrate -> verify. Each verified problem goes back to the stage that owns it.
// A pass commits exactly the touched files to main and pushes. A stopped run commits no source.
import { execFileSync } from "node:child_process";
import {
  action,
  choice,
  compute,
  defineHumanChoices,
  defineWorkflow,
  humanDecision,
  humanDecisionEdge,
  idempotentEffect,
  includeWorkflow,
  manualEffect,
  shell,
  textInput,
} from "@osolmaz/pi-workflows";
import {
  OPEN_DECISIONS,
  askRequest,
  commitMessage,
  commitScript,
  integrateInput,
  packetFor,
  parseCommit,
  parseWork,
  placeCode,
  rebuildPacket,
  scoutInput,
  stopRecord,
  touchedNow,
  triage,
  verifyInput,
} from "../../workflows/build-part.mjs";
import build from "./build-slice.workflow.ts";
import integrate from "./integrate.workflow.ts";
import scout from "./scout.workflow.ts";
import verify from "./verify.workflow.ts";

type Input = { task: string; done_when: string; hints?: string; target?: string };
type Out = Record<string, any>;

// The files from this run that still differ from the last commit.
function left(files: string[]): string[] {
  if (files.length === 0) return [];
  try {
    const out = execFileSync("git", ["status", "--porcelain", "--", ...files], { encoding: "utf8" });
    return out.split("\n").filter(Boolean).map((line) => line.slice(3));
  } catch {
    return files;
  }
}

const choices = defineHumanChoices({
  answer: choice({
    label: "Answer: continue with this answer",
    input: textInput({ name: "answer", prompt: "Your answer", minLength: 1, maxLength: 4_000 }),
  }),
  cancel: choice({ label: "Cancel: stop the run" }),
});

// A stop node writes the final record for one reason. No source is committed.
const halt = (type: string, reason: (outputs: Out) => string) =>
  action({
    statusDetail: "Stop and list what is left in the checkout",
    effect: idempotentEffect(type),
    timeoutMs: 60_000,
    run: ({ outputs }) => stopRecord(outputs, reason(outputs), left(touchedNow(outputs))),
  });

export default defineWorkflow<Input>({
  source: import.meta.url,
  name: "build-part",
  title: ({ input }) => "Build · " + (input as Input).task.split("\n")[0].slice(0, 50),
  input: parseWork,
  startAt: "start",
  // Each goal takes five steps. A repeated problem stops the run long before this.
  maxSteps: 300,
  includes: {
    scout: includeWorkflow(scout as any, {
      input: ({ input, outputs }: any) => scoutInput(input, outputs),
    }),
    build: includeWorkflow(build as any, {
      input: ({ outputs }: any) => packetFor(outputs),
    }),
    integrate: includeWorkflow(integrate as any, {
      input: ({ input, outputs }: any) => integrateInput(input, outputs),
    }),
    verify: includeWorkflow(verify as any, {
      input: ({ input, outputs }: any) => verifyInput(input, outputs),
    }),
  },
  nodes: {
    start: compute({ run: () => ({}) }),
    saved: action({
      statusDetail: "Save the builder's code, copy it if the path is empty",
      effect: idempotentEffect("build-part.saved"),
      timeoutMs: 30_000,
      run: ({ outputs, state }) => placeCode(outputs, { runId: state.runId }),
    }),
    triage: compute({ run: ({ outputs }) => triage(outputs) }),
    resend: action({
      statusDetail: "Make the rebuild packet",
      effect: idempotentEffect("build-part.resend"),
      timeoutMs: 30_000,
      run: ({ outputs, state }) => rebuildPacket(outputs, { runId: state.runId }),
    }),
    ask: humanDecision({
      audience: "operator",
      choices,
      request: ({ outputs }) => askRequest(outputs),
    }),
    answered: compute({
      run: ({ outputs }) => ({
        stage: outputs.triage.stage,
        answer: (outputs.ask as { input: { answer: string } }).input.answer,
      }),
    }),
    commit: shell({
      statusDetail: "Commit the touched files to main and push",
      effect: manualEffect("build-part.commit"),
      timeoutMs: 400_000,
      exec: ({ input, outputs, state }) => ({
        command: "sh",
        args: [
          "-c",
          commitScript({
            files: touchedNow(outputs),
            message: commitMessage((input as Input).task, state.runId),
          }),
        ],
        timeoutMs: 300_000,
        allowNonZeroExit: true,
      }),
      parse: (result, { outputs }) => parseCommit(result, touchedNow(outputs)),
    }),
    finish: compute({
      run: ({ outputs }) => {
        const { status, files, commit, pushed, error } = outputs.commit as Out;
        const { observed, notes, findings } = (outputs.verify as Out).output;
        const done = status === "pushed" || status === "nothing";
        return {
          outcome: done ? "done" : "not_committed",
          commit_status: status,
          ...(commit && { commit }),
          pushed,
          ...(error && { error }),
          files,
          ...(done ? {} : { left_changed: files }),
          observed,
          notes,
          findings,
          open_decisions: OPEN_DECISIONS,
        };
      },
    }),
    halt_scout: halt("build-part.halt-scout", (o) =>
      o.scout.exit === "cancelled"
        ? "The scout was cancelled."
        : `The scout is blocked. ${o.scout.output.reason}`,
    ),
    halt_repeat: halt("build-part.halt-repeat", (o) => o.triage.reason),
    halt_size: halt("build-part.halt-size", (o) => o.resend.reason),
    halt_cancel: halt("build-part.halt-cancel", () => "The operator cancelled at a question."),
  },
  edges: [
    { from: "start", to: "scout" },
    { from: "scout.ready", to: "build" },
    { from: "scout.blocked", to: "halt_scout" },
    { from: "scout.cancelled", to: "halt_scout" },
    { from: "build.built", to: "saved" },
    { from: "saved", to: "integrate" },
    { from: "integrate.integrated", to: "verify" },
    { from: "verify.passed", to: "commit" },
    { from: "verify.scout", to: "triage" },
    { from: "verify.build", to: "triage" },
    { from: "verify.integrate", to: "triage" },
    { from: "verify.operator", to: "triage" },
    {
      from: "triage",
      switch: {
        on: "$.route",
        cases: {
          scout: "scout",
          build: "resend",
          integrate: "integrate",
          ask: "ask",
          stop: "halt_repeat",
        },
      },
    },
    { from: "resend", switch: { on: "$.route", cases: { ok: "build", too_big: "halt_size" } } },
    humanDecisionEdge({
      from: "ask",
      choices,
      cases: { answer: "answered", cancel: "halt_cancel" },
    }),
    {
      from: "answered",
      switch: { on: "$.stage", cases: { scout: "scout", build: "resend", integrate: "integrate" } },
    },
    { from: "commit", to: "finish" },
  ] as never,
});
