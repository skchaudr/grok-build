import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import {
  action,
  agent,
  compute,
  defineWorkflow,
  idempotentEffect,
  manualEffect,
  type WorkflowNodeContext,
} from "@osolmaz/pi-workflows";

/**
 * message-viewer-return: one change to grok-build's pager, carried by ONE Claude session.
 *
 * The change (Sab): in the TUI, h/l already move through the whole conversation in the message viewer.
 * After Enter in the viewer to reply to a part and Tab back to the conversation, he lands on block
 * selection and must press Enter again to reopen the viewer. Wanted: Tab from the prompt editor back to
 * the conversation reopens the message viewer at the exact spot (message and cursor position) he left.
 * Out of scope: inline reply fields, a full vim cursor on the main screen.
 *
 * Shape (every Claude step is sonnet; `work` is one shared session, `review` is fresh):
 *
 *   scout     work   Read + Gortex on sab-air, 15 calls: file:line facts, line ranges (read from disk), change plan
 *   build     work   no tools: the change as a unified diff against HEAD
 *   apply            git apply the diff; ok -> integrate, failure -> apply_failed                   (action)
 *   apply_failed     counts failed applies; back to the step that wrote the diff, 3 failures end the run
 *   integrate work   Read Edit Bash(cargo check/test), 25 calls: check, targeted tests, fix, report
 *   verify           re-runs cargo check and the integrator's test commands itself; pass -> review    (action)
 *   verify_failed    counts failed verifies; back to integrate with the failing tail, 3rd failure ends the run
 *   review    fresh  Read Grep Bash(git diff), 20 calls: pass/fail against the change statement, given verify's tail
 *   decide    work   no tools: mode land | generate | edit (land only on a pass)
 *   route_decision   counts repair rounds; a third repair ends the run
 *   reset            generate only: undoes only the files the last applied diff touched            (action)
 *   repair_generate work  no tools: full replacement diff against HEAD -> apply
 *   repair_edit  work  Read Edit, 25 calls -> integrate
 *   land             stages every change in the checkout (clean at launch), commits with the trailer, pushes main (action)
 *
 * Nothing is built in release or installed here. After land, run scripts/install-fork.sh and look at the
 * screen by hand.
 */

const CRATE = "crates/codegen/xai-grok-pager";
const MODEL = "sonnet";
const MAX_APPLY_FAILURES = 3;
const MAX_REPAIR_ROUNDS = 2;
const MAX_VERIFY_FAILURES = 3;
const TEST_COMMAND = /^cargo test --release -p xai-grok-pager --lib [A-Za-z0-9_:.-]+$/;
const TRAILER = "Co-authored-by: claude-code sonnet-5.5";

const CHANGE = [
  `Change, in the TUI crate ${CRATE} of this checkout:`,
  "Sab navigates the conversation through the message viewer (h/l already move through the whole conversation in it).",
  "Today, after he presses Enter in the viewer to reply to a part and then Tab back to the conversation from the",
  "prompt editor, he lands on block selection and must press Enter again to reopen the message viewer.",
  "Wanted: Tab from the prompt editor back to the conversation reopens the message viewer at the exact spot",
  "(message and cursor position) he left it. Closing the viewer without replying (Esc) keeps today's Tab behavior.",
  "Not part of this change: inline reply fields, and a full vim cursor on the main screen.",
].join("\n");

type Dict = Record<string, unknown>;
type Ctx = WorkflowNodeContext;
type Step = { nodeId: string; outcome: string; output?: unknown };

const isRecord = (v: unknown): v is Dict => typeof v === "object" && v !== null && !Array.isArray(v);
const text = (v: unknown): v is string => typeof v === "string" && v.trim() !== "";
const list = (v: unknown): v is unknown[] => Array.isArray(v) && v.length > 0;
const fail = (message: string): never => {
  throw new Error(message);
};
const clip = (s: string, n = 6000) => (s.length > n ? `...${s.slice(s.length - n)}` : s);

function git(args: string[], input?: string) {
  const r = spawnSync("git", args, {
    cwd: process.cwd(),
    input,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  return { ok: r.status === 0, out: (r.stdout ?? "").trim(), err: `${r.stderr ?? ""}${r.error ? String(r.error) : ""}`.trim() };
}

/** Run a command without a shell; resolve with its exit code and the last lines of its output. */
function run(command: string, args: string[], signal: AbortSignal) {
  return new Promise<{ ok: boolean; tail: string }>((resolve) => {
    const child = spawn(command, args, { cwd: process.cwd(), signal, stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    const take = (chunk: Buffer) => {
      out = (out + chunk.toString()).slice(-200_000);
    };
    child.stdout.on("data", take);
    child.stderr.on("data", take);
    child.on("error", (e) => resolve({ ok: false, tail: `${out}\n${String(e)}` }));
    child.on("close", (code) => resolve({ ok: code === 0, tail: out.trim().split("\n").slice(-40).join("\n") }));
  });
}

/** Files a unified diff touches, read from its own headers. Only paths under the pager crate count. */
function diffFiles(diff: string) {
  const created: string[] = [];
  const restore: string[] = [];
  const remove: string[] = [];
  const inCrate = (p: string) => p.startsWith(`${CRATE}/`) && !p.split("/").includes("..");
  for (const section of diff.split(/^(?=diff --git )/m)) {
    const head = /^diff --git a\/(.+?) b\/(.+)$/m.exec(section);
    if (!head) continue;
    const [a, b] = [head[1] as string, head[2] as string];
    if (/^new file mode /m.test(section) || /^--- \/dev\/null$/m.test(section)) {
      if (inCrate(b)) created.push(b);
    } else {
      if (inCrate(a)) restore.push(a);
      if (a !== b && inCrate(b)) remove.push(b); // a rename's new path
    }
  }
  return { created, restore, remove: [...new Set([...created, ...remove])], touched: [...new Set([...created, ...restore, ...remove])] };
}

const stepsOf = (ctx: Ctx, ...ids: string[]) =>
  (ctx.state.steps as Step[]).filter((s) => ids.includes(s.nodeId) && s.outcome === "ok");

/** The step that most recently wrote a diff: build or repair_generate. */
function lastGenerator(ctx: Ctx): "build" | "repair_generate" {
  const last = stepsOf(ctx, "build", "repair_generate").at(-1);
  return last?.nodeId === "repair_generate" ? "repair_generate" : "build";
}

function checkDiff(output: unknown): { diff: string; summary: string } {
  if (!isRecord(output) || !text(output.diff) || !text(output.summary)) {
    return fail(`submit { "diff": "<unified diff>", "summary": "<commit subject>" }`);
  }
  const diff = output.diff.endsWith("\n") ? output.diff : `${output.diff}\n`;
  if (!/^diff --git /m.test(diff) || !/^@@ /m.test(diff)) {
    fail("diff must be a unified git diff: `diff --git a/... b/...` headers and `@@` hunks");
  }
  const paths = [...diff.matchAll(/^\+\+\+ b\/(.+)$/gm)].map((m) => m[1] as string);
  if (paths.length === 0) fail("diff has no `+++ b/<path>` lines");
  const outside = paths.filter((p) => !p.startsWith(`${CRATE}/`));
  if (outside.length > 0) fail(`diff touches files outside ${CRATE}/: ${outside.join(", ")}`);
  if (output.summary.length > 100 || output.summary.includes("\n")) {
    fail("summary must be one line of at most 100 characters");
  }
  return { diff, summary: output.summary.trim() };
}

const GORTEX_INDEX = "/Users/sab-mini/repos/grok-build";

/** A scouted line range, read from disk; a bad range is rejected back to the scout with the reason. */
function readRegion(rel: string, startLine: number, endLine: number) {
  if (path.isAbsolute(rel) || rel.split(/[\\/]/).includes("..") || !rel.startsWith(`${CRATE}/`)) {
    return fail(`region ${rel}: give a path under ${CRATE}/, relative to the repository root`);
  }
  const file = path.join(process.cwd(), rel);
  if (!fs.existsSync(file) || !fs.statSync(file).isFile()) return fail(`region ${rel}: no such file`);
  const lines = fs.readFileSync(file, "utf8").split(/\r?\n/);
  if (lines.at(-1) === "") lines.pop();
  if (startLine < 1 || endLine < startLine || endLine > lines.length) {
    return fail(`region ${rel}:${startLine}-${endLine}: out of range (the file has ${lines.length} lines)`);
  }
  return { path: rel, startLine, endLine, text: lines.slice(startLine - 1, endLine).join("\n") };
}

const regionsText = (scout: unknown) =>
  ((scout as { regions: Array<{ path: string; startLine: number; endLine: number; text: string }> }).regions ?? [])
    .map((r) => `### ${r.path}:${r.startLine}-${r.endLine}\n\`\`\`\n${r.text}\n\`\`\``)
    .join("\n\n");

const DIFF_RULES = [
  "Return it as a unified git diff against HEAD, applied later with `git apply --recount`:",
  "- headers `diff --git a/<path> b/<path>`, `--- a/<path>`, `+++ b/<path>`, then `@@ -l,n +l,n @@` hunks;",
  "- every context and removed line must match the file character for character, from the regions you read;",
  "- at least 3 lines of unchanged context around each change; tabs/spaces exactly as in the source;",
  "- only files under " + CRATE + "/; a new test goes in an existing test module of the files you already read.",
].join("\n");

const DIFF_OUTPUT = `{ "diff": "the whole unified diff as one string", "summary": "one-line commit subject, at most 100 characters" }`;

export default defineWorkflow({
  name: "message-viewer-return",
  title: "Tab back into the message viewer where you left it",
  startAt: "scout",
  maxSteps: 80,
  nodes: {
    scout: agent({
      agent: "claude",
      model: MODEL,
      session: "work",
      allowedTools: ["Read", "Bash(ssh sab-air gortex:*)"],
      maxToolCalls: 15,
      timeoutMs: 10 * 60_000,
      prompt: () =>
        [
          CHANGE,
          "",
          `You are the scout. Work in ${CRATE}. Find, with file:line:`,
          "1. the message viewer: its state (which message, cursor position, anything else that places it) and how it opens and closes;",
          "2. the Enter / Esc / Tab handling between the prompt editor and the conversation: where Enter in the viewer hands focus to the prompt, and where Tab from the prompt lands on block selection;",
          "3. where the viewer's message and cursor state lives, or where it is dropped when focus leaves.",
          "Lead: `block_viewer_resume` (saved by `dismiss_block_viewer`, restored by `install_block_viewer`) already keeps the spot; `Action::FocusScrollback` does not use it.",
          "",
          `Locate code with the Gortex code graph, which indexes this repository at the same commit on sab-air (${GORTEX_INDEX}):`,
          `  ssh sab-air gortex call search --index ${GORTEX_INDEX} --format gcx --arg limit=8 --arg query=<symbol or word>`,
          "Paths it returns are under that folder; the same path relative to the repository root is the file here. Then Read only the",
          "line ranges you need on this machine; never read a whole file.",
          "",
          "The next steps in this same session have NO tools: a no-tool step writes the diff. Submit as `regions` every line range the change",
          "will touch, with enough lines around it for a diff hunk to match; the workflow reads those lines from disk and hands them to the",
          "next step verbatim, so give ranges, not text. Submit a short change plan, naming the structs/functions to change and where a test",
          "belongs, and the cargo test filters (module path fragments) that cover the touched modules.",
        ].join("\n"),
      expectedOutput: `{ "facts": [{ "path": "...", "line": 0, "fact": "what is there" }], "regions": [{ "path": "${CRATE}/src/...", "startLine": 0, "endLine": 0 }], "plan": ["step"], "testFilters": ["module::path fragment"] }`,
      validate: (output) => {
        if (!isRecord(output)) return fail("submit an object");
        const { facts, regions, plan, testFilters } = output;
        if (!list(facts) || !facts.every((f) => isRecord(f) && text(f.path) && Number.isInteger(f.line) && text(f.fact))) {
          fail("facts must be a nonempty list of { path, line, fact }");
        }
        if (!list(regions) || !regions.every((r) => isRecord(r) && text(r.path) && Number.isInteger(r.startLine) && Number.isInteger(r.endLine))) {
          fail("regions must be a nonempty list of { path, startLine, endLine }");
        }
        if (!list(plan) || !plan.every(text)) fail("plan must be a nonempty list of steps");
        if (!list(testFilters) || !testFilters.every(text)) fail("testFilters must be a nonempty list of test name filters");
        return { facts, regions: (regions as Dict[]).map((r) => readRegion(String(r.path), Number(r.startLine), Number(r.endLine))), plan, testFilters };
      },
    }),

    build: agent({
      agent: "claude",
      model: MODEL,
      session: "work",
      allowedTools: [],
      timeoutMs: 15 * 60_000,
      prompt: ({ outputs }) => {
        const prior = outputs.apply as { ok?: boolean; error?: string } | undefined;
        return [
          "You have no tools in this step. Write the change from your plan and these regions, read from disk just now:",
          "",
          regionsText(outputs.scout),
          "",
          CHANGE,
          "",
          DIFF_RULES,
          ...(prior?.ok === false
            ? [
                "",
                "Your previous diff did not apply. git said:",
                clip(prior.error ?? ""),
                "Fix the hunks the error names (context lines that do not match, wrong line numbers) and return the whole diff again.",
              ]
            : []),
        ].join("\n");
      },
      expectedOutput: DIFF_OUTPUT,
      validate: (output) => checkDiff(output),
    }),

    apply: action({
      effect: manualEffect("git.apply"),
      run: ({ outputs, state }) => {
        const generator = lastGenerator({ state, outputs } as Ctx);
        const { diff } = outputs[generator] as { diff: string };
        const r = git(["apply", "--recount", "--intent-to-add", "--whitespace=nowarn"], diff);
        const files = [...diff.matchAll(/^\+\+\+ b\/(.+)$/gm)].map((m) => m[1] as string);
        return r.ok ? { ok: true, files } : { ok: false, error: clip(r.err || r.out || "git apply failed") };
      },
    }),

    apply_failed: compute({
      run: (ctx) => {
        const failures = stepsOf(ctx, "apply").filter((s) => isRecord(s.output) && s.output.ok === false).length;
        if (failures >= MAX_APPLY_FAILURES) {
          fail(`the diff failed to apply ${failures} times (cap ${MAX_APPLY_FAILURES}); last error: ${(ctx.outputs.apply as Dict).error}`);
        }
        return { to: lastGenerator(ctx), failures };
      },
    }),

    integrate: agent({
      agent: "claude",
      model: MODEL,
      session: "work",
      allowedTools: ["Read", "Edit", "Bash(cargo check:*)", "Bash(cargo test:*)"],
      maxToolCalls: 25,
      timeoutMs: 45 * 60_000,
      prompt: ({ outputs }) => {
        const scout = outputs.scout as { testFilters: string[] };
        const review = outputs.review as { findings?: unknown } | undefined;
        const verify = outputs.verify as { ok?: boolean; command?: string; tail?: string } | undefined;
        return [
          "The diff is applied in the checkout and not committed. Make it build and pass tests. Do not commit, push, change git state,",
          "or run anything but the cargo commands below.",
          "",
          "1. `cargo check -p xai-grok-pager`. Fix errors with Edit; the warnings that were there before you are not yours.",
          `2. The pager's targeted tests for the modules you touched, in release (debug target is bloated): \`cargo test --release -p xai-grok-pager --lib <filter>\`.`,
          `   The scout suggested these filters: ${scout.testFilters.join(", ")}. Also run any new test you added by name.`,
          "   Do not run the whole workspace and do not build the binaries.",
          "3. Fix failures your change caused, staying inside the change; never weaken or skip a test. A failure that exists without your change",
          "   (docs/BUILD-side-panel-pages-2026-11-16.md records footer-hint snapshot failures, `Ctrl+x` vs `Ctrl+.`) is reported, not fixed.",
          ...(review ? ["", "A review found these; the repair is yours to make:", JSON.stringify(review.findings, null, 2)] : []),
          ...(verify?.ok === false
            ? [
                "",
                "The workflow re-ran the checks itself after your last report and they FAILED. Fix this, then rerun and submit again:",
                `command: ${verify.command}`,
                clip(verify.tail ?? "", 4000),
              ]
            : []),
          "",
          "Use test commands of exactly the form `cargo test --release -p xai-grok-pager --lib <filter>` (one filter, no extra flags): the workflow reruns them.",
          "Submit what ran and what passed. `tail` is the last lines of that command's real output, not a summary.",
        ].join("\n");
      },
      expectedOutput: `{ "checkPassed": true, "checkTail": "last lines of cargo check", "tests": [{ "command": "...", "passed": true, "tail": "last lines" }], "unrelatedFailures": ["test name"], "fixed": "what you changed by hand" }`,
      validate: (output) => {
        if (!isRecord(output)) return fail("submit an object");
        if (output.checkPassed !== true || !text(output.checkTail)) {
          fail("cargo check must pass: fix the errors, rerun it, and submit checkPassed true with its output tail");
        }
        const tests = output.tests;
        if (!list(tests) || !tests.every((t) => isRecord(t) && text(t.command) && typeof t.passed === "boolean" && text(t.tail))) {
          fail("tests must be a nonempty list of { command, passed, tail } with real output tails");
        }
        if (!(tests as Dict[]).some((t) => TEST_COMMAND.test(String(t.command).trim()))) {
          fail("at least one test command must be exactly `cargo test --release -p xai-grok-pager --lib <filter>` so the workflow can rerun it");
        }
        const failed = (tests as Dict[]).filter((t) => t.passed !== true).map((t) => t.command);
        if (failed.length > 0) fail(`tests still failing: ${failed.join("; ")}. Fix them, or, if the failure is not yours, run the filter without it.`);
        return {
          checkPassed: true,
          checkTail: clip(output.checkTail as string, 2000),
          tests: (tests as Dict[]).map((t) => ({ command: t.command, passed: true, tail: clip(t.tail as string, 2000) })),
          unrelatedFailures: Array.isArray(output.unrelatedFailures) ? output.unrelatedFailures : [],
          fixed: typeof output.fixed === "string" ? output.fixed : "",
        };
      },
    }),

    verify: action({
      effect: idempotentEffect("cargo.check-test"),
      timeoutMs: 45 * 60_000,
      run: async ({ outputs, signal }) => {
        const integrate = outputs.integrate as { tests: Array<{ command: string }> };
        const scout = outputs.scout as { testFilters: string[] };
        const fromIntegrate = integrate.tests.map((t) => t.command.trim()).filter((c) => TEST_COMMAND.test(c));
        const commands = [
          "cargo check -p xai-grok-pager",
          ...(fromIntegrate.length > 0
            ? [...new Set(fromIntegrate)]
            : scout.testFilters.filter((f) => /^[A-Za-z0-9_:.-]+$/.test(f)).map((f) => `cargo test --release -p xai-grok-pager --lib ${f}`)),
        ];
        const ran: Array<{ command: string; ok: boolean; tail: string }> = [];
        for (const command of commands) {
          const [bin, ...args] = command.split(" ");
          const r = await run(bin as string, args, signal);
          ran.push({ command, ok: r.ok, tail: clip(r.tail, 1500) });
          if (!r.ok) return { ok: false, command, ran, tail: clip(r.tail, 3000) };
          if (command === commands.at(-1)) return { ok: true, command, ran, tail: clip(r.tail, 3000) };
        }
        return { ok: false, command: "none", ran, tail: "no commands to run" };
      },
    }),

    verify_failed: compute({
      run: (ctx) => {
        const failures = stepsOf(ctx, "verify").filter((s) => isRecord(s.output) && s.output.ok === false).length;
        const v = ctx.outputs.verify as { command: string; tail: string };
        if (failures >= MAX_VERIFY_FAILURES) {
          fail(`verify failed ${failures} times (cap ${MAX_VERIFY_FAILURES}); last command ${v.command}:\n${v.tail}`);
        }
        return { to: "integrate", failures };
      },
    }),

    review: agent({
      agent: "claude",
      model: MODEL,
      allowedTools: ["Read", "Grep", "Bash(git diff:*)"],
      maxToolCalls: 20,
      timeoutMs: 15 * 60_000,
      prompt: ({ outputs }) =>
        [
          "You are a fresh reviewer. Review the uncommitted change in the checkout against this statement of what was asked:",
          "",
          CHANGE,
          "",
          "Run `git diff HEAD` (new files show as intent-to-add) and Read the surrounding source where the diff is not enough. Check:",
          "- Tab from the prompt editor back to the conversation reopens the message viewer on the same message at the same cursor position, in the path where Enter in the viewer sent focus to the prompt;",
          "- Tab / Enter / Esc / h / l behave as before everywhere else (viewer closed normally, no reply started, prompt reached another way);",
          "- no inline reply fields and no vim-style cursor on the main screen were added;",
          "- nothing unrelated changed; state saved on leaving the viewer is cleared when it should not be restored;",
          "- a test covers the return, and it would fail without the change.",
          "You may not build or run tests. The workflow itself re-ran the checks after the integrator and recorded:",
          JSON.stringify(outputs.verify),
          "(The integrator's own report is not evidence; this record is.) Judge whether those tests cover the change.",
          "",
          "Submit pass when the diff does what was asked and breaks nothing you can find; otherwise fail, with each finding and the fix it needs.",
        ].join("\n"),
      expectedOutput: `{ "verdict": "pass" | "fail", "summary": "two sentences", "findings": [{ "severity": "blocking" | "note", "path": "...", "line": 0, "problem": "...", "fix": "..." }] }`,
      validate: (output) => {
        if (!isRecord(output) || (output.verdict !== "pass" && output.verdict !== "fail") || !text(output.summary)) {
          return fail(`submit { "verdict": "pass" | "fail", "summary": "...", "findings": [...] }`);
        }
        const findings = Array.isArray(output.findings) ? output.findings : [];
        if (!findings.every((f) => isRecord(f) && (f.severity === "blocking" || f.severity === "note") && text(f.problem))) {
          fail("each finding needs severity blocking|note and a problem");
        }
        if (output.verdict === "fail" && !findings.some((f) => (f as Dict).severity === "blocking")) {
          fail("a fail verdict needs at least one blocking finding with its fix");
        }
        if (output.verdict === "pass" && findings.some((f) => (f as Dict).severity === "blocking")) {
          fail("a pass verdict cannot carry a blocking finding");
        }
        return { verdict: output.verdict, summary: output.summary, findings };
      },
    }),

    decide: agent({
      agent: "claude",
      model: MODEL,
      session: "work",
      allowedTools: [],
      timeoutMs: 5 * 60_000,
      prompt: ({ outputs }) =>
        [
          "No tools in this step. A fresh reviewer returned:",
          JSON.stringify(outputs.review, null, 2),
          "",
          'Choose the next move: "land" when the verdict is pass; on a fail, "edit" when the diff is right in shape and the findings are fixes to',
          'it (integrate edits the files in place), or "generate" when the diff itself is wrong or needs replacing (the files that diff touched are put back to HEAD and you write a',
          "full new diff). Judge from the findings and what you know of the change from the earlier steps.",
        ].join("\n"),
      expectedOutput: `{ "mode": "land" | "generate" | "edit", "reason": "one sentence" }`,
      validate: (output, { outputs }) => {
        if (!isRecord(output) || !["land", "generate", "edit"].includes(output.mode as string) || !text(output.reason)) {
          return fail(`submit { "mode": "land" | "generate" | "edit", "reason": "..." }`);
        }
        const verdict = (outputs.review as { verdict: string }).verdict;
        if (verdict === "pass" && output.mode !== "land") fail('the review passed: mode must be "land"');
        if (verdict === "fail" && output.mode === "land") fail('the review failed: mode must be "generate" or "edit"');
        return { mode: output.mode, reason: output.reason };
      },
    }),

    route_decision: compute({
      run: (ctx) => {
        const mode = (ctx.outputs.decide as { mode: string }).mode;
        const repairs = stepsOf(ctx, "decide").filter((s) => isRecord(s.output) && s.output.mode !== "land").length;
        if (mode !== "land" && repairs > MAX_REPAIR_ROUNDS) {
          fail(`review still failing after ${MAX_REPAIR_ROUNDS} repair rounds; the working tree is left as it is, nothing was committed`);
        }
        return { route: mode, repairs };
      },
    }),

    reset: action({
      effect: idempotentEffect("git.reset-diff-files"),
      run: (ctx) => {
        const { diff } = ctx.outputs[lastGenerator(ctx)] as { diff: string };
        const { restore, remove } = diffFiles(diff);
        // Tracked files go back to HEAD (index and worktree); files the diff created are unstaged and deleted.
        // Nothing else in the checkout is touched.
        if (restore.length > 0) {
          const r = git(["restore", "--source=HEAD", "--staged", "--worktree", "--", ...restore]);
          if (!r.ok) fail(`restoring ${restore.join(", ")} failed: ${r.err}`);
        }
        for (const file of remove) {
          git(["reset", "-q", "--", file]);
          fs.rmSync(path.join(process.cwd(), file), { force: true });
        }
        return { restored: restore, removed: remove };
      },
    }),

    repair_generate: agent({
      agent: "claude",
      model: MODEL,
      session: "work",
      allowedTools: [],
      timeoutMs: 15 * 60_000,
      prompt: ({ outputs }) =>
        [
          "No tools in this step. The files your earlier diff touched have been put back to HEAD: nothing of that diff or of the integrator's edits to those files is in them any more.",
          "Write the whole change again as one new diff against HEAD, folding in what the review found and what the integrator fixed by hand",
          "(you have both in this session). The regions as they are at HEAD:",
          "",
          regionsText(outputs.scout),
          "",
          "Review findings:",
          JSON.stringify((outputs.review as { findings: unknown }).findings, null, 2),
          "",
          CHANGE,
          "",
          DIFF_RULES,
          ...((outputs.apply as { ok?: boolean; error?: string } | undefined)?.ok === false
            ? ["", "Your previous replacement diff did not apply. git said:", clip((outputs.apply as { error: string }).error)]
            : []),
        ].join("\n"),
      expectedOutput: DIFF_OUTPUT,
      validate: (output) => checkDiff(output),
    }),

    repair_edit: agent({
      agent: "claude",
      model: MODEL,
      session: "work",
      allowedTools: ["Read", "Edit"],
      maxToolCalls: 25,
      timeoutMs: 20 * 60_000,
      prompt: ({ outputs }) =>
        [
          "The change is applied in the checkout. Fix what the review found by editing the files in place; do not rewrite what is fine.",
          "The next step compiles and tests it, so do not run anything.",
          "",
          JSON.stringify(outputs.review, null, 2),
          "",
          "Submit what you changed.",
        ].join("\n"),
      expectedOutput: `{ "edited": [{ "path": "...", "what": "..." }] }`,
      validate: (output) => {
        if (!isRecord(output) || !list(output.edited) || !output.edited.every((e) => isRecord(e) && text(e.path) && text(e.what))) {
          return fail("submit { edited: [{ path, what }] } with at least one edit");
        }
        return { edited: output.edited };
      },
    }),

    land: action({
      effect: manualEffect("git.commit-push"),
      run: (ctx) => {
        const { outputs } = ctx;
        const { summary } = outputs[lastGenerator(ctx)] as { summary: string };
        const review = outputs.review as { summary: string };
        const message = `${summary}\n\n${review.summary}\n\nWritten by the message-viewer-return workflow; review passed.\n\n${TRAILER}\n`;
        // The checkout is clean at launch, so every change in it is the run's: what verify compiled and review read is what lands,
        // including an integrator fix outside the crate. Files the diffs created show here through --intent-to-add.
        const files = git(["diff", "--name-only", "HEAD"]).out.split("\n").filter((f) => f !== "");
        if (files.length === 0) fail("nothing to commit: the run's files show no change");
        const add = git(["add", "--", ...files]);
        if (!add.ok) fail(`git add failed: ${add.err}`);
        const commit = git(["commit", "-F", "-", "--", ...files], message);
        if (!commit.ok) fail(`git commit failed: ${commit.err || commit.out}`);
        const commitHash = git(["rev-parse", "HEAD"]).out;
        const push = git(["push", "origin", "main"]);
        if (!push.ok) fail(`committed ${commitHash} but git push origin main failed: ${push.err}`);
        return { commit: commitHash, pushed: true, files };
      },
    }),
  },
  edges: [
    { from: "scout", to: "build" },
    { from: "build", to: "apply" },
    { from: "apply", switch: { on: "$.ok", cases: { true: "integrate", false: "apply_failed" } } },
    { from: "apply_failed", switch: { on: "$.to", cases: { build: "build", repair_generate: "repair_generate" } } },
    { from: "integrate", to: "verify" },
    { from: "verify", switch: { on: "$.ok", cases: { true: "review", false: "verify_failed" } } },
    { from: "verify_failed", to: "integrate" },
    { from: "review", to: "decide" },
    { from: "decide", to: "route_decision" },
    { from: "route_decision", switch: { on: "$.route", cases: { land: "land", generate: "reset", edit: "repair_edit" } } },
    { from: "reset", to: "repair_generate" },
    { from: "repair_generate", to: "apply" },
    { from: "repair_edit", to: "integrate" },
  ],
});
