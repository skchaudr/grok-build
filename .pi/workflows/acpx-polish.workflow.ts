// Polish grok acpx after hub-tui: kill dead-chat/resume shell, wire real agent handoff + live step.message UI, add Bombadil fuzz spec, and install on both Macs.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import {
  action,
  agent,
  defineWorkflow,
  idempotentEffect,
  manualEffect,
  type WorkflowNodeContext,
} from "@osolmaz/pi-workflows";

/**
 *   prefetch        local Gortex graph briefing on grok-build (0 tokens, fails fast if daemon is down)
 *   implement       Opus implements all changes + Bombadil spec directly (no Sonnet handoffs, no Fable ping-pong)
 *   build_and_fuzz  single cargo build --release (compile error routes to implement) + 25s isolated Bombadil fuzz (notes for review)
 *   review          fresh Opus reads Bombadil notes + checks real built binary in Rex (max 1 fix round; never chases zero bugs)
 *   land            commit crates/ + tests/bombadil/ and push origin/main (throws on error)
 *   install         install that build on both Macs (throws on error)
 */

type Dict = Record<string, unknown>;
type Ctx = WorkflowNodeContext;

const DATA = path.join(homedir(), ".pi/agent/workflows/acpx-polish");
const SPEC = "tests/bombadil/grok-acpx.spec.ts";
const TASK =
  "grok acpx startup welcome flash, GROK_RESUME_CMD quit banner, WorkbenchOutcome::Draft design with agent N/e handoff, piw client step.message live agent messaging on run screen, workflow_library apply_runs name fallback, Home focus marker, step settings popup height";

const isRecord = (v: unknown): v is Dict => typeof v === "object" && v !== null && !Array.isArray(v);
const nonEmpty = (v: unknown): v is string => typeof v === "string" && v.trim() !== "";
const fail = (message: string): never => {
  throw new Error(message);
};
const at = (rel: string) => path.join(process.cwd(), rel);

function runSync(command: string, args: string[], cwd: string = process.cwd()) {
  const r = spawnSync(command, args, {
    cwd,
    encoding: "utf8",
    maxBuffer: 32 * 1024 * 1024,
  });
  return { ok: r.status === 0, stdout: r.stdout ?? "", stderr: r.stderr ?? "", status: r.status };
}

function runAsync(command: string, args: string[], signal: AbortSignal, env?: NodeJS.ProcessEnv) {
  return new Promise<{ ok: boolean; out: string; code: number | null }>((resolve) => {
    const child = spawn(command, args, {
      cwd: process.cwd(),
      env: env ?? process.env,
      signal,
      stdio: ["ignore", "pipe", "pipe"],
    });
    let out = "";
    const take = (chunk: Buffer) => {
      out = (out + chunk.toString()).slice(-2_000_000);
    };
    child.stdout.on("data", take);
    child.stderr.on("data", take);
    child.on("error", (err) => resolve({ ok: false, out: `${out}\n${String(err)}`, code: null }));
    child.on("close", (code) => resolve({ ok: code === 0, out, code }));
  });
}

function gitOk(args: string[]) {
  const r = runSync("git", args);
  if (!r.ok) fail(`git ${args[0]} failed: ${(r.stderr || r.stdout).trim()}`);
  return r.stdout.trim();
}

async function waitCargoFree(signal: AbortSignal) {
  while (spawnSync("pgrep", ["-x", "cargo"]).status === 0) {
    signal.throwIfAborted();
    await new Promise((resolve) => setTimeout(resolve, 4000));
  }
}

const lastOf = (ctx: Ctx, ...ids: string[]) =>
  (ctx.state.steps as { nodeId: string }[])
    .map((s) => s.nodeId)
    .filter((id) => ids.includes(id))
    .at(-1);

const compileTrouble = (out: string) => {
  const idx = out.search(/^error(\[E\d+\])?:/m);
  return (idx >= 0 ? out.slice(idx) : out.slice(-10_000)).slice(0, 24_000);
};

export default defineWorkflow({
  source: import.meta.url,
  name: "acpx-polish",
  title: "Grok ACPX · real agent handoff, live messaging & Bombadil",
  startAt: "prefetch",
  maxSteps: 40,
  nodes: {
    prefetch: action({
      effect: idempotentEffect("acpx-polish.prefetch"),
      statusDetail: "Verify clean tree and gather graph leads",
      timeoutMs: 3 * 60_000,
      run: () => {
        const cwd = process.cwd();
        const dirty = runSync("git", ["status", "--porcelain"]);
        if (!dirty.ok) fail(`git status failed: ${dirty.stderr}`);
        if (dirty.stdout.trim() !== "") {
          fail(`working tree must be clean before starting (install-fork.sh requires a clean checkout):\n${dirty.stdout.trim()}`);
        }
        const ctxRes = runSync("gortex", [
          "--no-progress",
          "--loading-wait",
          "10s",
          "context",
          "-t",
          TASK,
          "--index",
          cwd,
          "-n",
          "16",
          "--token-budget",
          "5000",
        ]);
        const briefing = ctxRes.ok
          ? ctxRes.stdout.slice(0, 28_000)
          : [
              "Gortex is not tracking grok-build right now; start from these exact files:",
              "- crates/codegen/xai-grok-pager/src/app/modals.rs (WorkbenchOutcome::Draft)",
              "- crates/codegen/xai-grok-pager/src/views/workflow_workbench.rs (Home focus, Bench popup)",
              "- crates/codegen/xai-grok-pager/src/views/workflow_design.rs (stale assistantMessage note)",
              "- crates/codegen/xai-grok-pager/src/views/workflow_library.rs (apply_runs fallback)",
              "- crates/codegen/xai-grok-pager/src/views/acpx_modal/run.rs (m live messaging UI)",
              "- crates/codegen/xai-grok-pager/src/piw/client.rs (step.message client call)",
              "- crates/codegen/xai-grok-pager-bin/src/main.rs (startup welcome flash + GROK_RESUME_CMD quit banner)",
            ].join("\n");
        return { briefing, baseHead: gitOk(["rev-parse", "HEAD"]), gortexUsed: ctxRes.ok };
      },
    }),

    implement: agent({
      agent: "claude",
      model: "opus",
      session: "work",
      allowedTools: [
        "Read",
        "Edit",
        "Write",
        "Grep",
        "Glob",
        "Bash(rg:*)",
        "Bash(gortex:*)",
        "Bash(cargo check:*)",
        "Bash(git diff:*)",
        "Bash(git status:*)",
      ],
      timeoutMs: null,
      prompt: (ctx) => {
        const prev = lastOf(ctx, "build_and_fuzz", "review");
        if (prev === "build_and_fuzz") {
          const out = ctx.outputs.build_and_fuzz as { buildError?: string };
          return [
            "The release build failed to compile. Fix every compiler error, verify with `cargo check -p xai-grok-pager -p xai-grok-pager-bin`, and submit.",
            "",
            "# Compiler errors",
            String(out.buildError ?? ""),
          ].join("\n");
        }
        if (prev === "review") {
          const rev = ctx.outputs.review as { fixes?: string[]; notes?: string[] };
          return [
            "A fresh Opus reviewer found core issues on the live screen or Bombadil trace. Fix all listed items, verify with `cargo check -p xai-grok-pager -p xai-grok-pager-bin`, and submit.",
            "",
            "# Fixes required",
            ...(rev.fixes ?? []).map((f) => `- ${f}`),
            ...(rev.notes?.length ? ["", "# Reviewer notes", ...rev.notes.map((n) => `- ${n}`)] : []),
          ].join("\n");
        }
        const pre = ctx.outputs.prefetch as { briefing: string };
        return [
          "Polish `grok acpx` in `grok-build` on top of the landed `hub-tui` panels.",
          "",
          "# 1. Eliminate the fake chat shell & fix Design/Revise with an agent (`N` / `e`)",
          "- When started in `grok acpx` mode (hosted agent is `grok-acpx-acp`), open directly on the Home panels without flashing the old `acpx 1.0.45` chat welcome screen on frame 0.",
          "- When quitting `grok acpx`, do NOT print a bogus `grok acpx --resume acpx-...` exit hint (keep resume hints for real chat agents).",
          "- Fix `WorkbenchOutcome::Draft(text)` (`N` Design one with an agent / `e` Revise with an agent) in `grok acpx`: never dump the draft into `grok-acpx-acp`'s dead command parser where pressing Enter just prints `acpx commands` and `Esc` cannot return. Instead, switch/launch a real coding agent (default `claude`, using the pager's existing agent switching/spawning path, or if already inside a real coding agent like `grok claude`/`grok pi`, keep filling its composer as before). Also ensure `Esc` from an empty `grok acpx` fallback view reopens the hub.",
          "- In `crates/codegen/xai-grok-pager/src/views/workflow_design.rs`, remove the stale line claiming a node with `agent` cannot use `assistantMessage()` (`claude` supports `assistantMessage()`; only `agy` does not).",
          "",
          "# 2. Wire live mid-workflow agent messaging (`m` on the Run screen)",
          "- `pi-workflows` now supports the client operation `\"step.message\"` with payload `{ text: string, mode?: \"interrupt\" | \"queue\" }` (default `\"interrupt\"`) and emits `{ kind: \"operator_message\", text: string }` in `step_activity`.",
          "- Add `send_step_message` to `crates/codegen/xai-grok-pager/src/piw/client.rs` and expose it through the pager action path.",
          "- On the Run screen (when the selected/active step is a running agent step), bind `m` (and add it to the `g` menu) to open a clean inline prompt bar to send a message to the running agent via `step.message` (Enter sends, Esc cancels). Render `operator_message` entries clearly inline in the live step activity view.",
          "",
          "# 3. Fix three small `hub-tui` leftovers",
          "- In `crates/codegen/xai-grok-pager/src/views/workflow_library.rs` (`apply_runs`), when no run matches by exact/canonical file path, fall back to matching by workflow name so runs from another worktree do not show `never run`.",
          "- On Home (`workflow_workbench.rs`), draw the `▸` selection marker only on the currently focused list panel instead of all three list panels at once.",
          "- Trim the 3-4 extra blank rows inside the Bench step settings popup so its height fits its rows cleanly.",
          "",
          `# 4. Add a reusable Bombadil terminal spec (${SPEC})`,
          `- Create ${SPEC} exporting \`@antithesishq/bombadil/terminal/defaults\` plus four clean properties using \`state.grid.rowText(r)\` for rows 0..31:`,
          "  1. `noRustPanic`: screen never contains `panicked at` or `RUST_BACKTRACE`.",
          "  2. `neverTrappedInDeadChat`: once the hub has booted, never stay on a dead `grok-acpx-acp` chat box (`❯` + `acpx` without hub panels).",
          "  3. `escClosesPopups`: pressing Escape closes open `Panels`, `Menu`, or `Keys` popups within 2 seconds.",
          "  4. `atLeastOnePanelAlwaysOn`: Home never renders zero panels.",
          "",
          "# Pre-fetched Gortex context (you also have `gortex` via Bash(gortex:*) + Read)",
          pre.briefing,
          "",
          "Verify compilation with `cargo check -p xai-grok-pager -p xai-grok-pager-bin` (do NOT run `cargo test` or `cargo build --release` yourself; the next step builds the release binary once). Do not commit or push.",
        ].join("\n");
      },
      expectedOutput: '{ "summary": "concise summary of changes", "files": ["crates/..."] }',
      validate: (o) => {
        if (!isRecord(o) || !nonEmpty(o.summary) || !Array.isArray(o.files) || o.files.length === 0) {
          fail("submit { summary, files } with at least one changed file");
        }
        const status = runSync("git", ["status", "--porcelain", "--", "crates"]);
        if (!status.ok || status.stdout.trim() === "") {
          fail("no edits found under crates/; apply changes before submitting");
        }
        if (!fs.existsSync(at(SPEC)) || !fs.readFileSync(at(SPEC), "utf8").trim()) {
          fail(`missing or empty Bombadil spec at ${SPEC}`);
        }
        return { summary: o.summary.trim(), files: o.files.map(String) };
      },
    }),

    build_and_fuzz: action({
      effect: idempotentEffect("acpx-polish.build-and-fuzz"),
      statusDetail: "Release build + 25s isolated Bombadil fuzz",
      timeoutMs: 30 * 60_000,
      run: async (ctx) => {
        await waitCargoFree(ctx.signal);
        const build = await runAsync(
          "cargo",
          ["build", "--release", "-p", "xai-grok-pager-bin", "-p", "xai-grok-traces"],
          ctx.signal,
        );
        if (!build.ok) {
          return { route: "implement", buildError: compileTrouble(build.out), bombadilNotes: "" };
        }

        // Run Bombadil in a 100% disposable /tmp home + cwd; output goes to Opus review as notes.
        const tmpRoot = fs.mkdtempSync("/tmp/bombadil-acpx-polish-");
        const demoDir = path.join(tmpRoot, "repos/demo");
        const wfDir = path.join(demoDir, ".pi/workflows");
        const traceBase = path.join(tmpRoot, "fuzz.bin");
        fs.mkdirSync(wfDir, { recursive: true });
        fs.writeFileSync(
          path.join(wfDir, "alpha.workflow.ts"),
          [
            'import { agent, defineWorkflow } from "@osolmaz/pi-workflows";',
            "export default defineWorkflow({",
            "  source: import.meta.url,",
            '  name: "alpha",',
            '  title: "Alpha demo",',
            '  startAt: "step1",',
            "  nodes: {",
            '    step1: agent({ agent: "claude", model: "sonnet", allowedTools: ["Read"], prompt: () => "Read file", expectedOutput: \'{ "ok": true }\' }),',
            "  },",
            "  edges: [],",
            "});",
          ].join("\n"),
        );

        let bombadilNotes = "";
        try {
          const specArgs = fs.existsSync(at(SPEC)) ? ["--specification", at(SPEC)] : [];
          const fuzz = await runAsync(
            "bombadil",
            [
              "terminal",
              "fuzz",
              ...specArgs,
              "--exit-on-violation",
              "--columns",
              "100",
              "--rows",
              "32",
              "--time-limit-fuzz",
              "25s",
              "--time-limit-run",
              "8s",
              "--output-path",
              traceBase,
              "--",
              "sh",
              "-c",
              `cd ${demoDir} && exec env -u PAGER HOME=${tmpRoot} ${at("target/release/xai-grok-pager")} --agent-cmd ${at("target/release/grok-acpx-acp")}`,
            ],
            ctx.signal,
          );
          bombadilNotes = `Bombadil exit=${fuzz.code}\n${fuzz.out.slice(-8000)}`;
          if (!fuzz.ok) {
            const bins = fs
              .readdirSync(tmpRoot)
              .filter((f) => f.startsWith("fuzz") && f.endsWith(".bin"))
              .sort((a, b) => fs.statSync(path.join(tmpRoot, a)).mtimeMs - fs.statSync(path.join(tmpRoot, b)).mtimeMs);
            const lastBin = bins.at(-1);
            if (lastBin) {
              const tr = runSync("bombadil", ["trace", path.join(tmpRoot, lastBin), "--screen"]);
              bombadilNotes += `\n\n# Last trace tail (${lastBin})\n${tr.stdout.slice(-6000)}`;
            }
          }
        } finally {
          fs.rmSync(tmpRoot, { recursive: true, force: true });
        }
        return { route: "review", buildError: "", bombadilNotes };
      },
    }),

    review: agent({
      agent: "claude",
      model: "opus",
      allowedTools: [
        "Read",
        "Grep",
        "Bash(git diff:*)",
        "Bash(git status:*)",
        "Bash(gortex:*)",
        "Bash(rex:*)",
      ],
      timeoutMs: 25 * 60_000,
      prompt: (ctx) => {
        const bf = ctx.outputs.build_and_fuzz as { bombadilNotes: string };
        const impl = ctx.outputs.implement as { summary: string };
        const isFinal = (ctx.state.steps as { nodeId: string }[]).some((s) => s.nodeId === "review");
        return [
          "Independently verify the `acpx-polish` changes on the real built release binary. Do NOT edit files or start/stop any workflow runs.",
          "",
          "# What implementer reported",
          impl.summary,
          "",
          "# Bombadil 25s fuzz notes (YOU decide whether any violation or note is a real bug)",
          bf.bombadilNotes,
          "",
          "# Live check in Rex",
          `- Open an unfocused Rex window: \`rex window new acpx-polish-review -s 4612c3 --focus=false --keep-open -c ${homedir()} --interactive -- env GB_PAGER=${at("target/release/xai-grok-pager")} GB_GROK_ACPX_ACP=${at("target/release/grok-acpx-acp")} ${homedir()}/.grok-hub/scripts/hub/gb acpx\` (if session 4612c3 is gone, pick one from \`rex ls\`).`,
          "- Verify: (1) opens cleanly on Home panels without flashing the chat welcome screen and only the focused list draws `▸`, (2) Library shows real last runs, Bench step settings popup has no extra blank rows, (3) `N` opens a real coding agent instead of the dead `grok-acpx-acp` composer (do NOT send anything to an agent), (4) Run screen exposes `m` (and `g` menu item) for live agent messaging, (5) quitting with Ctrl+D twice prints no `grok acpx --resume acpx-...` line.",
          "- Include at least one non-empty screen snippet from `rex capture` in `capturedScreen` when approving, and close the Rex review window when done.",
          "",
          "# Ship bar (do NOT chase zero bugs)",
          "- Put ONLY broken core behavior in `fixes` (crash, dead-chat trap still present, `m` wiring broken, fake `--resume` still printed, or a real Bombadil bug).",
          "- Minor polish and cosmetic quirks go in `notes` and MUST NOT block shipping (`ok: true`).",
          ...(isFinal
            ? ["- This is the final review after one fix pass: ship with `ok: true` and list minor leftovers in `notes`, or set `ok: false` only if core behavior is still broken (which stops cleanly without looping again)."]
            : []),
        ].join("\n");
      },
      expectedOutput: '{ "ok": true, "capturedScreen": "captured text from rex capture", "liveEvidence": "what you saw on screen", "fixes": [], "notes": [] }',
      validate: (o, ctx) => {
        if (!isRecord(o) || typeof o.ok !== "boolean" || !nonEmpty(o.liveEvidence) || !Array.isArray(o.fixes)) {
          fail("submit { ok, capturedScreen, liveEvidence, fixes, notes }");
        }
        const fixes = o.fixes.map(String).filter((s) => s.trim() !== "");
        if (o.ok && fixes.length > 0) fail("ok cannot be true when fixes is non-empty");
        if (!o.ok && fixes.length === 0) fail("provide at least one concrete blocker in fixes when ok is false");
        const capturedScreen = typeof o.capturedScreen === "string" ? o.capturedScreen.trim() : "";
        if (o.ok) {
          if (capturedScreen.length < 40) {
            fail("include a real rex capture screen snippet in capturedScreen before approving");
          }
          const dir = path.join(DATA, ctx.state.runId);
          fs.mkdirSync(dir, { recursive: true });
          fs.writeFileSync(path.join(dir, "review.txt"), `${capturedScreen}\n`);
        }
        const priorReviews = (ctx.state.steps as { nodeId: string }[]).filter((s) => s.nodeId === "review").length;
        const route = o.ok ? "land" : priorReviews >= 1 ? "stopped" : "implement";
        return {
          route,
          ok: o.ok,
          liveEvidence: o.liveEvidence.trim(),
          fixes,
          notes: Array.isArray(o.notes) ? o.notes.map(String) : [],
        };
      },
    }),

    stopped: action({
      effect: idempotentEffect("acpx-polish.stopped"),
      statusDetail: "Stopped after final review blocker",
      run: (ctx) => ({ stopped: true, review: ctx.outputs.review }),
    }),

    land: action({
      effect: manualEffect("git.commit-push"),
      statusDetail: "Commit and push to origin/main",
      timeoutMs: 5 * 60_000,
      run: () => {
        gitOk(["add", "-A", "--", "crates", "tests/bombadil", ":(exclude,glob)**/*.snap.new"]);
        const staged = gitOk(["diff", "--cached", "--name-only"]);
        if (!staged) fail("nothing staged to commit under crates/ or tests/bombadil/");
        gitOk([
          "commit",
          "-m",
          "feat(acpx): real agent handoff, live step messaging UI, and Bombadil TUI spec",
          "-m",
          "Built and verified by the acpx-polish workflow (Opus + Gortex + Bombadil).\n\nCo-Authored-By: claude-code opus",
        ]);
        gitOk(["pull", "--rebase", "--autostash", "origin", "main"]);
        gitOk(["push", "origin", "HEAD:main"]);
        return { commit: gitOk(["rev-parse", "HEAD"]), files: staged.split("\n").filter(Boolean) };
      },
    }),

    install: action({
      effect: manualEffect("fork.install"),
      statusDetail: "Verify build receipt and install on both Macs",
      timeoutMs: 25 * 60_000,
      run: async (ctx) => {
        await waitCargoFree(ctx.signal);
        const r = await runAsync("zsh", ["scripts/install-fork.sh"], ctx.signal);
        if (!r.ok) fail(`main was pushed, but install failed:\n${r.out.slice(-4000)}`);
        return {
          installed: true,
          land: ctx.outputs.land,
          notes: (ctx.outputs.review as { notes?: string[] }).notes ?? [],
        };
      },
    }),
  },
  edges: [
    { from: "prefetch", to: "implement" },
    { from: "implement", to: "build_and_fuzz" },
    { from: "build_and_fuzz", switch: { on: "$.route", cases: { implement: "implement", review: "review" } } },
    { from: "review", switch: { on: "$.route", cases: { implement: "implement", land: "land", stopped: "stopped" } } },
    { from: "land", to: "install" },
  ],
});
