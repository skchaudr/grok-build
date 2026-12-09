import { agent, compute, defineWorkflow, idempotentEffect, shell } from "@osolmaz/pi-workflows";

const REPO_CWD = "/Users/sab-mini/repos/grok-build-traces-wf";
const BASE_COMMIT = "69bfec7a";
const WF_CARGO_TARGET = "/Volumes/Mini-SSD/offload/repos/grok-build-traces-wf-target";
const MAX_FIXES_PER_STAGE = 2;
const MAX_REVIEW_ROUNDS = 1;
const MAX_FINAL_FIXES = 1;
const CARGO_EXEC_TIMEOUT_MS = 20 * 60_000;
const CARGO_NODE_TIMEOUT_MS = 25 * 60_000;

const cargoEnv = (): Record<string, string> => ({
  ...(Object.fromEntries(
    Object.entries(process.env).filter((entry): entry is [string, string] => typeof entry[1] === "string"),
  )),
  CARGO_TARGET_DIR: WF_CARGO_TARGET,
  RUSTC_WRAPPER: "",
});

const AGY_READ_TOOLS = [
  "read_file",
  "run_command(rg)",
  "run_command(git status)",
  "run_command(git diff)",
  "run_command(git log)",
  "run_command(git show)",
  "run_command(ls)",
  "run_command(wc)",
  "run_command(head)",
  "run_command(tail)",
];

const CLAUDE_CODE_TOOLS = [
  "Read",
  "Edit",
  "Write",
  "Grep",
  "Glob",
  "Bash(cargo --config:*)",
  "Bash(cargo check:*)",
  "Bash(cargo test:*)",
  "Bash(cargo clippy:*)",
  "Bash(rg:*)",
  "Bash(git status:*)",
  "Bash(git diff:*)",
  "Bash(git log:*)",
  "Bash(ls:*)",
  "Bash(wc:*)",
  "Bash(head:*)",
  "Bash(tail:*)",
  "Bash(python3:*)",
];

type CodingOutput = {
  changedFiles: string[];
  summary: string;
  notesForNext?: string;
};

type ReviewOutput = {
  verdict: "approve" | "changes_requested";
  blockingIssues: string[];
  suggestions: string[];
  summary: string;
};

function countVisits(state: { steps: Array<{ nodeId: string }> }, nodeId: string): number {
  return state.steps.filter((s) => s.nodeId === nodeId).length;
}

function tailOutput(stdout: string, stderr: string, maxChars = 14_000): string {
  const combined = [stdout.trim(), stderr.trim()].filter(Boolean).join("\n--- STDERR ---\n");
  return combined.length > maxChars ? combined.slice(-maxChars) : combined;
}

function validateCodingOutput(output: unknown): CodingOutput {
  if (!output || typeof output !== "object" || Array.isArray(output)) {
    throw new Error("Submission must be a JSON object with non-empty changedFiles and summary.");
  }
  const obj = output as Record<string, unknown>;
  if (
    !Array.isArray(obj.changedFiles) ||
    obj.changedFiles.length === 0 ||
    !obj.changedFiles.every((f) => typeof f === "string" && f.trim().length > 0)
  ) {
    throw new Error("changedFiles must be a non-empty array of modified file paths.");
  }
  if (typeof obj.summary !== "string" || obj.summary.trim().length === 0) {
    throw new Error("summary must be a non-empty string.");
  }
  return {
    changedFiles: obj.changedFiles as string[],
    summary: obj.summary,
    notesForNext: typeof obj.notesForNext === "string" ? obj.notesForNext : undefined,
  };
}

function validateReviewOutput(output: unknown): ReviewOutput {
  if (!output || typeof output !== "object" || Array.isArray(output)) {
    throw new Error("Review submission must be a JSON object.");
  }
  const obj = output as Record<string, unknown>;
  if (obj.verdict !== "approve" && obj.verdict !== "changes_requested") {
    throw new Error('verdict must be "approve" or "changes_requested".');
  }
  if (!Array.isArray(obj.blockingIssues) || !obj.blockingIssues.every((x) => typeof x === "string")) {
    throw new Error("blockingIssues must be an array of strings.");
  }
  if (obj.verdict === "changes_requested" && obj.blockingIssues.length === 0) {
    throw new Error('verdict "changes_requested" requires at least one entry in blockingIssues.');
  }
  if (!Array.isArray(obj.suggestions) || !obj.suggestions.every((x) => typeof x === "string")) {
    throw new Error("suggestions must be an array of strings.");
  }
  if (typeof obj.summary !== "string" || obj.summary.trim().length === 0) {
    throw new Error("summary must be a non-empty string.");
  }
  return {
    verdict: obj.verdict,
    blockingIssues: obj.blockingIssues as string[],
    suggestions: obj.suggestions as string[],
    summary: obj.summary,
  };
}

function verifyScript(testCommands: string[]): string {
  const lines = [
    "set -euo pipefail",
    'CHANGES="$(git status --porcelain -- . \':!.agents\')"',
    'if [ -z "$CHANGES" ]; then echo "ERROR: zero working-tree edits detected"; exit 2; fi',
    'echo "=== Modified files ==="',
    'printf "%s\\n" "$CHANGES"',
    ...testCommands,
  ];
  return lines.join("\n");
}

function commitScript(message: string): string {
  const trailer = "Co-Authored-By: Claude Sonnet 5.5 via pi-workflows <noreply@anthropic.com>";
  return [
    "set -euo pipefail",
    "git add -- . ':!.agents'",
    "if git diff --cached --quiet; then echo 'nothing new to commit'; exit 0; fi",
    `git commit -m ${JSON.stringify(message)} -m ${JSON.stringify(trailer)}`,
  ].join("\n");
}

function liveScreenCaptureScript(): string {
  return [
    "set -euo pipefail",
    'REX="/Users/sab-mini/.local/bin/rex"',
    'if [ ! -x "$REX" ]; then REX="$(command -v rex)"; fi',
    'cargo build -p xai-grok-pager-bin --bin xai-grok-pager',
    `BIN="${WF_CARGO_TARGET}/debug/xai-grok-pager"`,
    'if [ ! -x "$BIN" ]; then echo "ERROR: built binary missing at $BIN"; exit 2; fi',
    'SESS="wf-traces-screen-$$"',
    'cleanup() { "$REX" kill "$SESS" >/dev/null 2>&1 || true; }',
    "trap cleanup EXIT",
    '"$REX" new "$SESS" --cwd /Users/sab-mini/repos -- "$BIN" traces >/dev/null',
    "sleep 2.5",
    'echo "=== SCREEN 1: HOME ==="',
    '"$REX" capture -s "$SESS" --trim | tail -n 50',
    '"$REX" send -s "$SESS" "V"',
    "sleep 0.8",
    'echo "=== SCREEN 2: VIEWS & THEMES POPUP (V) ==="',
    '"$REX" capture -s "$SESS" --trim | tail -n 50',
    '"$REX" send-key -s "$SESS" escape',
    "sleep 0.5",
    '"$REX" send -s "$SESS" "f"',
    "sleep 1.5",
    'echo "=== SCREEN 3: DECK (f) ==="',
    '"$REX" capture -s "$SESS" --trim | tail -n 50',
    '"$REX" send -s "$SESS" "v"',
    "sleep 1.5",
    'echo "=== SCREEN 4: GROK VIEW (v) ==="',
    '"$REX" capture -s "$SESS" --trim | tail -n 50',
    '"$REX" send -s "$SESS" "?"',
    "sleep 0.8",
    'echo "=== SCREEN 5: HELP (?) ==="',
    '"$REX" capture -s "$SESS" --trim | tail -n 50',
  ].join("\n");
}

const COMMON_CONTEXT = `
Repository: ${REPO_CWD} (isolated branch feat/traces-views-wf, base commit ${BASE_COMMIT}).
Primary source-of-truth spec (read directly):
- docs/traces/SPEC-views-2026-12-08.md (includes commit 69bfec7a views popup + theme cycling, all findings, checked facts 1-6, reusable pager pieces, and open flaws)

Committed product decisions for this build (all locked):
1. Deck stats / system impact / project impact:
   - Performance: per-call duration bars (scaled to longest call, * on slowest), context curve (CTX sparkline from trace_event_usage.context_tokens, working on past sessions too), and error count with 'e' jump.
   - System impact: live process memory (and CPU if available) sampled from stored harness_pid for live sessions + total hook overhead per call.
   - Project impact: files touched/edited summary (file audit list + real highlighted diffs on Edit calls via xai_grok_pager_diff::diff_hunks_from_strings + render_diff_hunks_highlighted).
2. Home page master-detail layout, session differentiation, and views/themes popup:
   - Scannable sessions table on top with distinct state badges (● Run, ○ Wait, ✗ Err, ◇ Done), harness, project, summary; fix waiting-at-prompt live detection using live::fold_all (with recent-activity fallback for harnesses without PID/hooks); fix header vs section running-count mismatch; hide noise by default (title-generator '-'/'T' rows, '(no prompt)' rows) with a toggle key (listed in ?); replace raw subagent UUIDs with labels/titles.
   - Selected-session lower inspector updating live as selection moves, with single-key switches between Timeline (duration bars + CTX sparkline), Chat + Subagents, and File audit; panel visibility toggles (listed in ?).
   - Views popup with themes (opened with 'V' on Home, listed in ?): switches views on/off (compact vs comfortable, which home panels show, the Also live strip) and cycles themes with live preview via the settings modal registry & preview_theme_inner, persisted to config.toml.
3. Deck keys:
   - 'f' opens the Deck for ANY session (live or ended); Enter stays Grok's view; 'v' toggles between them; ←/→ traverses adjacent traces from the deck.
4. Progressive hook disclosure:
   - Compact aggregate badge on call rows (e.g., hook count + ms, red on failure), inline expand under the call for per-hook timings (Claude transcript hook attachments read on demand, Grok hook_execution batches/receipts, Pi trace_receipts — graceful no-op when a harness has none), plus a popup sub-trace view for stdout/stderr inspection.
5. Failed split:
   - Separate real session failures (auth/quota/model/crash/StopFailure) from sessions whose last tool call merely errored, rather than one misleading "Failed" bucket.

Known open flaws to fix:
- Remove the invented permission-card refusal on Act::Steer(_) (control.rs).
- Rewire Ask (the librarian) to use grok-traces CLI with session IDs (not raw transcript paths), and pick/display its model the same way grok enables picking a model (OpenSideModelPicker / side model slot pattern).
- Fix [Dashboard] header inside trace views, and give Also live a real bordered panel (max 3 rows, focusable/scrollable, no per-poll glyph churn).

Hard operational rules:
- When running cargo from Bash, ALWAYS pass: cargo --config 'build.rustc-wrapper=""' <check|test> ... (sccache socket is unavailable inside this environment; target symlink already points to the isolated Cargo target directory on Mini-SSD).
- Do NOT run git commit — the workflow's deterministic verify and commit shell nodes check your working-tree diff and commit each stage after tests pass.
- Never run release builds, cargo install, git push, git reset --hard, or live commands against real user sessions.
- Keep all edits strictly inside ${REPO_CWD}. Do not leave scratch files behind.
`.trim();

export default defineWorkflow({
  name: "traces-views-full",
  startAt: "scout_plan",
  nodes: {
    scout_plan: agent({
      agent: "agy",
      model: "claude-opus-5-5",
      allowedTools: AGY_READ_TOOLS,
      maxToolCalls: 40,
      timeoutMs: 12 * 60_000,
      statusDetail: "Opus 5.5 scouting exact code seams",
      prompt: () => `${COMMON_CONTEXT}

Your job (strict read-only scout):
1. Read docs/traces/SPEC-views-2026-12-08.md completely.
2. Inspect the exact code seams for all three implementation stages:
   - Stage 1 (Librarian Ask + Steer permission-card fix):
     * crates/codegen/xai-grok-pager/src/app/dispatch/standalone_traces.rs (ASK_IDENTITY, ask_message, ask)
     * crates/codegen/xai-grok-pager/src/app/dispatch/settings/ui.rs (dispatch_open_side_model_picker / recap_model slot pattern) & config/settings registration
     * crates/codegen/xai-grok-pager/src/views/side_panel/mod.rs (Ask header/model display + picker shortcut)
     * crates/codegen/xai-grok-traces/src/control.rs & crates/codegen/xai-grok-pager/src/views/traces_modal/control.rs (permission-card refusal)
   - Stage 2 (Home page live/wait + noise + Failed split + master-detail inspector + views/themes popup + Also live + header):
     * crates/codegen/xai-grok-traces/src/{live.rs,query.rs,index.rs}
     * crates/codegen/xai-grok-pager/src/views/traces_modal/{board.rs,deck.rs,help.rs,keys.rs} & views/traces_modal.rs
     * Settings registry & live theme preview (views/settings_modal, preview_theme_inner in app/dispatch/settings/setters.rs:1725, config.toml persistence)
     * Header [Dashboard] button wiring (acp/mod.rs:130 or agent_view/render.rs)
   - Stage 3 (Deck revival + highlighted commands/diffs + stats/CPU-mem/CTX + folded hooks + ←/→ traversal):
     * crates/codegen/xai-grok-pager/src/views/traces_modal/board.rs:473-495 (routing fix for 'f', Enter, 'v')
     * traces_follow.rs / deck.rs, views/tasks_pane.rs (highlight_bash_command), xai-grok-pager-diff (diff_hunks_from_strings), scrollback/blocks/tool/{edit.rs,hook.rs}
     * Hook data sources (Claude transcript attachments, Grok updates.jsonl hook_execution / trace_receipts, Pi trace_receipts) & live PID memory/CPU sampling helper
3. Produce a crisp, file-and-symbol-accurate blueprint for Stages 1, 2, and 3, including exact test targets and any snapshot tests that will need updating.

Submit JSON matching expectedOutput.`,
      expectedOutput: `{ "stage1Plan": string, "stage2Plan": string, "stage3Plan": string, "testTargets": string[], "keyRisks": string[] }`,
    }),

    // ======================== STAGE 1 ========================
    stage1_librarian_steer: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: CLAUDE_CODE_TOOLS,
      timeoutMs: null,
      statusDetail: "Sonnet Stage 1: Librarian Ask + Steer fix",
      validate: validateCodingOutput,
      prompt: ({ outputs }) => `${COMMON_CONTEXT}

Stage 1 scope — Librarian (Ask) + Steer permission-card fix:
1. Ask instructions & structured CLI access (standalone_traces.rs):
   - Update ASK_IDENTITY and ask_message so Ask receives the session ID (plus harness, title, host if remote) and is instructed to query structured trace data via the \`grok-traces\` CLI (\`list\`, \`live --json\`, \`events <id> --json\`, \`raw <id> <line>\`, \`search\`, \`follow\`) instead of reading a raw transcript file path.
   - Keep Ask as a normal grok session so grok's existing save/resume continues to work seamlessly.
2. Pick & display Ask's model using grok's native model picker mechanism:
   - Reuse grok's existing side-model slot pattern (like \`recap_model\` / \`dispatch_open_side_model_picker\` / \`OpenSideModelPicker\`) to add an Ask model slot (e.g., \`traces_ask_model\`), apply the chosen model when creating/sending to the Ask session, show the active model name in the F3 Ask panel, and wire a clear key in the Ask panel (documented in ?/hints) to open the native searchable model picker.
3. Steer permission-card refusal removal:
   - Remove the invented \`live.waiting\` refusal on \`Act::Steer(_)\` in xai-grok-traces/src/control.rs (and any redundant waiting guard for steer in traces_modal/control.rs), so steer sends cleanly instead of refusing and dropping input. Update the corresponding unit test(s).
4. Run targeted checks with \`cargo --config 'build.rustc-wrapper=""' test ...\` before submitting so Stage 1 compiles and passes cleanly.

Scout blueprint:
${JSON.stringify(outputs.scout_plan, null, 2)}

Submit JSON matching expectedOutput.`,
      expectedOutput: `{ "changedFiles": string[], "summary": string, "notesForNext": string }`,
    }),

    verify_stage1: shell({
      effect: idempotentEffect("cargo.verify_stage1"),
      timeoutMs: CARGO_NODE_TIMEOUT_MS,
      statusDetail: "Verify Stage 1 diff & tests",
      exec: () => ({
        command: "bash",
        args: [
          "-c",
          verifyScript([
            "cargo test -p xai-grok-traces control",
            "cargo test -p xai-grok-pager -- standalone_traces trace_view side_panel traces_modal",
          ]),
        ],
        cwd: REPO_CWD,
        env: cargoEnv(),
        allowNonZeroExit: true,
        timeoutMs: CARGO_EXEC_TIMEOUT_MS,
      }),
      parse: (r) => ({
        ok: r.exitCode === 0,
        exitCode: r.exitCode,
        tail: tailOutput(r.stdout, r.stderr),
      }),
    }),

    route_stage1: compute({
      run: ({ outputs, state }) => {
        const check = outputs.verify_stage1 as { ok?: boolean } | undefined;
        if (check?.ok) return { route: "pass" };
        if (countVisits(state, "fix_stage1") < MAX_FIXES_PER_STAGE) return { route: "fix" };
        return { route: "fail" };
      },
    }),

    fix_stage1: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: CLAUDE_CODE_TOOLS,
      timeoutMs: null,
      statusDetail: "Sonnet fixing Stage 1 failures",
      validate: validateCodingOutput,
      prompt: ({ outputs }) => `${COMMON_CONTEXT}

Stage 1 verification failed. Fix every compilation error, test failure, or snapshot mismatch and re-verify with \`cargo --config 'build.rustc-wrapper=""' test ...\`.

Failure output:
${JSON.stringify(outputs.verify_stage1, null, 2)}

Submit JSON matching expectedOutput.`,
      expectedOutput: `{ "changedFiles": string[], "summary": string }`,
    }),

    commit_stage1: shell({
      effect: idempotentEffect("git.commit_stage1"),
      statusDetail: "Commit Stage 1 locally",
      exec: () => ({
        command: "bash",
        args: ["-c", commitScript("feat(traces): wire Ask librarian to grok-traces + model picker; drop steer permission-card block")],
        cwd: REPO_CWD,
        allowNonZeroExit: false,
        timeoutMs: 60_000,
      }),
      parse: (r) => ({ ok: r.exitCode === 0, out: tailOutput(r.stdout, r.stderr, 2000) }),
    }),

    // ======================== STAGE 2 ========================
    stage2_home_and_strip: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: CLAUDE_CODE_TOOLS,
      timeoutMs: null,
      statusDetail: "Sonnet Stage 2: Home master-detail, views/themes popup, Live/Wait, Strip",
      validate: validateCodingOutput,
      prompt: ({ outputs }) => `${COMMON_CONTEXT}

Stage 2 scope — Home page redesign, Live/Wait detection, noise filtering, Failed split, views/themes popup, and Grok-view strip/header polish:
1. Live / Waiting-at-prompt detection & accurate counts:
   - Wire live::fold_all (xai-grok-traces/src/live.rs) into the home board so sessions with an alive harness PID whose last boundary is Stop/Idle/agent_end stay in Live with a clear ○ Wait ("your turn") state alongside ● Run (working/tool/compacting) sessions, rather than dropping into Today as ◇ ended. Keep recent-activity fallback for harnesses without PID/hooks.
   - Fix the header vs section running-count mismatch (header should match top-level live count, or explicitly distinguish subagents).
2. Noise filtering:
   - Filter out noise rows by default on the home board: title-generator helper sessions ("-" / short Claude folder 'T' title runs) and empty "(no prompt)" zero-call rows.
   - Add a keybinding toggle (e.g. 'H', shown in ? help) to show/hide filtered noise rows and indicate hidden count subtly.
3. Failed split:
   - Separate real session failures (e.g., auth/quota/model/StopFailure/crash errors) from sessions whose last tool call merely errored, with clear labels/grouping instead of lumping everything under one misleading "Failed" bucket.
4. Subagent labels (no raw UUIDs):
   - Show subagent label/title/summary instead of raw UUIDs across the home board and Also live strip (falling back gracefully only if truly unnamed).
5. Home page master-detail layout & scannable rows:
   - Clean up the crammed row layout into a scannable table (distinct state icon ● Run / ○ Wait / ✗ Err / ◇ Done, harness, project, concise title/summary, duration/age) so rows read cleanly at 80–150+ columns.
   - Add a selected-session lower inspector pane driven live by the highlighted row, with single-key switches between:
     * Timeline (per-call duration bars + CTX sparkline from trace_event_usage.context_tokens)
     * Chat + Subagents (compact U/A message preview + subagents)
     * File audit (files read/written)
   - Support toggling the lower inspector panel on/off (and maximizing/splitting cleanly using deck::bands or equivalent), with keys clearly documented in ? help.
6. Views popup with live-previewed theme cycling (commit 69bfec7a):
   - Press 'V' on Home (documented in ? help) to open a clean Views & Themes popup that switches views on/off: compact vs comfortable rows, which home panels show (including lower inspector), and the Also live strip.
   - Include theme cycling inside that popup using grok's existing settings registry and preview_theme_inner so themes preview live as you cycle and persist to config.toml.
7. Grok trace view header & Also live panel:
   - Fix the [Dashboard] header label inside trace views (use a Traces label via acp/mod.rs:130 or hide the dashboard launcher button in trace views).
   - Give the Also live strip a real bordered panel frame, cap visible rows at 3, make it focusable/scrollable when >3 live sessions exist, and avoid per-poll animated glyph/current-call churn on every tick.
8. Add/update unit tests and run \`cargo --config 'build.rustc-wrapper=""' test ...\` before submitting.

Scout blueprint:
${JSON.stringify(outputs.scout_plan, null, 2)}

Stage 1 notes:
${JSON.stringify(outputs.stage1_librarian_steer, null, 2)}

Submit JSON matching expectedOutput.`,
      expectedOutput: `{ "changedFiles": string[], "summary": string, "notesForNext": string }`,
    }),

    verify_stage2: shell({
      effect: idempotentEffect("cargo.verify_stage2"),
      timeoutMs: CARGO_NODE_TIMEOUT_MS,
      statusDetail: "Verify Stage 2 diff & tests",
      exec: () => ({
        command: "bash",
        args: [
          "-c",
          verifyScript([
            "cargo test -p xai-grok-traces",
            "cargo test -p xai-grok-pager -- standalone_traces traces_modal traces_follow trace_view side_panel",
          ]),
        ],
        cwd: REPO_CWD,
        env: cargoEnv(),
        allowNonZeroExit: true,
        timeoutMs: CARGO_EXEC_TIMEOUT_MS,
      }),
      parse: (r) => ({
        ok: r.exitCode === 0,
        exitCode: r.exitCode,
        tail: tailOutput(r.stdout, r.stderr),
      }),
    }),

    route_stage2: compute({
      run: ({ outputs, state }) => {
        const check = outputs.verify_stage2 as { ok?: boolean } | undefined;
        if (check?.ok) return { route: "pass" };
        if (countVisits(state, "fix_stage2") < MAX_FIXES_PER_STAGE) return { route: "fix" };
        return { route: "fail" };
      },
    }),

    fix_stage2: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: CLAUDE_CODE_TOOLS,
      timeoutMs: null,
      statusDetail: "Sonnet fixing Stage 2 failures",
      validate: validateCodingOutput,
      prompt: ({ outputs }) => `${COMMON_CONTEXT}

Stage 2 verification failed. Fix every compilation error, test failure, or snapshot mismatch and re-verify with \`cargo --config 'build.rustc-wrapper=""' test ...\`.

Failure output:
${JSON.stringify(outputs.verify_stage2, null, 2)}

Submit JSON matching expectedOutput.`,
      expectedOutput: `{ "changedFiles": string[], "summary": string }`,
    }),

    commit_stage2: shell({
      effect: idempotentEffect("git.commit_stage2"),
      statusDetail: "Commit Stage 2 locally",
      exec: () => ({
        command: "bash",
        args: [
          "-c",
          commitScript(
            "feat(traces): home master-detail inspector, views/themes popup, Live/Wait fold, noise filter, Failed split, Also-live panel",
          ),
        ],
        cwd: REPO_CWD,
        allowNonZeroExit: false,
        timeoutMs: 60_000,
      }),
      parse: (r) => ({ ok: r.exitCode === 0, out: tailOutput(r.stdout, r.stderr, 2000) }),
    }),

    // ======================== STAGE 3 ========================
    stage3_deck_and_hooks: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: CLAUDE_CODE_TOOLS,
      timeoutMs: null,
      statusDetail: "Sonnet Stage 3: Deck revival, diffs, stats, folded hooks",
      validate: validateCodingOutput,
      prompt: ({ outputs }) => `${COMMON_CONTEXT}

Stage 3 scope — Deck revival, highlighted commands/diffs, stats/system/project impact, ←/→ traversal, and progressive hook fold:
1. Restore deck routing & traversal:
   - Fix board.rs:473-495 (undoing the e1bd1a26 regression): 'f' opens the Deck for ANY session (live or ended, across Claude, Grok, Pi, dpi, Codex, Cursor, OMP, bb); Enter stays Grok's view; 'v' toggles cleanly between Deck and Grok's view.
   - Add ←/→ navigation in the Deck to traverse adjacent sessions cleanly without returning to the home board.
2. Upgrade Deck call rows (Section 5 of SPEC-views-2026-12-08.md):
   - Render the actual command/content as the primary row, highlighted with grok's existing renderers (highlight_bash_command from views/tasks_pane.rs, syntect for Python/shell), with duration bar + duration on the right (* on slowest call) and red error emphasis with 'e' jumping between errors.
   - Preserve multi-line scripts (one line per command up to a clean cap, then "… +N lines") instead of flattening/muting everything into grey "Bash Bash Bash". Let the tool name step back (and support filtering by tool name).
   - For Edit calls (both preview/expanded 'l' and diffs): convert old/new strings via xai_grok_pager_diff::diff_hunks_from_strings and render highlighted diffs via scrollback/blocks/tool/edit.rs::render_diff_hunks_highlighted instead of dumping raw JSON transcript lines.
   - Replace raw subagent UUID prefixes in the deck stream with concise subagent labels/titles.
3. Stats, system impact, and project impact strip in the Deck:
   - Performance: call count, total active duration, scaled per-call duration bars, error count, and CTX sparkline across turns (from trace_event_usage.context_tokens, for both live and past sessions).
   - System impact: sample live memory (RSS) and CPU % for running sessions from stored harness_pid (clean cross-platform helper using macOS/Linux proc APIs or lightweight ps fallback, cached/throttled so UI never stalls), plus total hook overhead ms.
   - Project impact: files touched/edited summary (toggleable file-audit panel/section).
   - Panel toggles (max/split/min expressible as on/off toggles) documented in ? help.
4. Progressive hook disclosure:
   - Show a compact aggregate hook badge on tool rows when hook runs exist (e.g., "3 hooks · 42ms", highlighted red if any hook failed).
   - Pressing expand ('l' or dedicated hook key) reveals per-hook rows ("✓ hook-name (12ms)" / "✗ hook-name") reading on demand from:
     * Claude transcript attachment lines (hookName, toolUseID, exitCode, stdout/stderr, durationMs),
     * Grok updates.jsonl hook_execution batches / trace_receipts,
     * Pi trace_receipts (with call IDs and durations),
     and degrading cleanly when a harness has no hook records.
   - Provide a popup sub-trace modal for inspecting full hook stdout/stderr without cluttering the main stream.
5. Add/update thorough unit tests and verify with \`cargo --config 'build.rustc-wrapper=""' test ...\` AND \`cargo --config 'build.rustc-wrapper=""' check -p xai-grok-pager-bin --bin xai-grok-pager\` before submitting.

Scout blueprint:
${JSON.stringify(outputs.scout_plan, null, 2)}

Stage 2 notes:
${JSON.stringify(outputs.stage2_home_and_strip, null, 2)}

Submit JSON matching expectedOutput.`,
      expectedOutput: `{ "changedFiles": string[], "summary": string, "notesForNext": string }`,
    }),

    verify_stage3: shell({
      effect: idempotentEffect("cargo.verify_stage3"),
      timeoutMs: CARGO_NODE_TIMEOUT_MS,
      statusDetail: "Verify Stage 3 diff, tests & pager binary",
      exec: () => ({
        command: "bash",
        args: [
          "-c",
          verifyScript([
            "cargo test -p xai-grok-traces",
            "cargo test -p xai-grok-pager -- standalone_traces traces_modal traces_follow trace_view side_panel shortcuts",
            "cargo check -p xai-grok-pager-bin --bin xai-grok-pager",
          ]),
        ],
        cwd: REPO_CWD,
        env: cargoEnv(),
        allowNonZeroExit: true,
        timeoutMs: CARGO_EXEC_TIMEOUT_MS,
      }),
      parse: (r) => ({
        ok: r.exitCode === 0,
        exitCode: r.exitCode,
        tail: tailOutput(r.stdout, r.stderr),
      }),
    }),

    route_stage3: compute({
      run: ({ outputs, state }) => {
        const check = outputs.verify_stage3 as { ok?: boolean } | undefined;
        if (check?.ok) return { route: "pass" };
        if (countVisits(state, "fix_stage3") < MAX_FIXES_PER_STAGE) return { route: "fix" };
        return { route: "fail" };
      },
    }),

    fix_stage3: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: CLAUDE_CODE_TOOLS,
      timeoutMs: null,
      statusDetail: "Sonnet fixing Stage 3 failures",
      validate: validateCodingOutput,
      prompt: ({ outputs }) => `${COMMON_CONTEXT}

Stage 3 verification failed. Fix every compilation error, test failure, or snapshot mismatch and re-verify with \`cargo --config 'build.rustc-wrapper=""' test ...\`.

Failure output:
${JSON.stringify(outputs.verify_stage3, null, 2)}

Submit JSON matching expectedOutput.`,
      expectedOutput: `{ "changedFiles": string[], "summary": string }`,
    }),

    commit_stage3: shell({
      effect: idempotentEffect("git.commit_stage3"),
      statusDetail: "Commit Stage 3 locally",
      exec: () => ({
        command: "bash",
        args: ["-c", commitScript("feat(traces): revive Deck with highlighted commands/diffs, stats/impact, traversal, folded hooks")],
        cwd: REPO_CWD,
        allowNonZeroExit: false,
        timeoutMs: 60_000,
      }),
      parse: (r) => ({ ok: r.exitCode === 0, out: tailOutput(r.stdout, r.stderr, 2000) }),
    }),

    // ======================== DIFF + LIVE SCREEN CAPTURE + REVIEW ========================
    capture_diff: shell({
      effect: idempotentEffect("git.capture_diff"),
      statusDetail: "Capture branch diff for review",
      exec: () => ({
        command: "bash",
        args: [
          "-c",
          [
            "set -euo pipefail",
            `echo "=== COMMITS ==="`,
            `git log --oneline ${BASE_COMMIT}..HEAD`,
            `echo "=== STAT ==="`,
            `git diff --stat ${BASE_COMMIT}..HEAD -- ':!.pi/workflows'`,
          ].join("\n"),
        ],
        cwd: REPO_CWD,
        allowNonZeroExit: false,
        timeoutMs: 60_000,
      }),
      parse: (r) => ({
        summary: tailOutput(r.stdout, r.stderr, 14_000),
      }),
    }),

    capture_screens: shell({
      effect: idempotentEffect("rex.capture_screens"),
      timeoutMs: CARGO_NODE_TIMEOUT_MS,
      statusDetail: "Build debug binary & capture live Rex screens",
      exec: () => ({
        command: "bash",
        args: ["-c", liveScreenCaptureScript()],
        cwd: REPO_CWD,
        env: cargoEnv(),
        allowNonZeroExit: true,
        timeoutMs: CARGO_EXEC_TIMEOUT_MS,
      }),
      parse: (r) => ({
        ok: r.exitCode === 0,
        exitCode: r.exitCode,
        screens: tailOutput(r.stdout, r.stderr, 20_000),
      }),
    }),

    route_screens: compute({
      run: ({ outputs }) => {
        const cap = outputs.capture_screens as { ok?: boolean } | undefined;
        return { route: cap?.ok ? "ok" : "fail" };
      },
    }),

    review_diff: agent({
      agent: "agy",
      model: "claude-opus-5-5",
      allowedTools: AGY_READ_TOOLS,
      maxToolCalls: 40,
      timeoutMs: 12 * 60_000,
      statusDetail: "Opus 5.5 reviewing diff & live Rex screen captures",
      validate: validateReviewOutput,
      prompt: ({ outputs, state }) => `${COMMON_CONTEXT}

Your job (strict independent read-only review — round ${countVisits(state, "review_diff") + 1}):
Inspect BOTH the branch diff since ${BASE_COMMIT} (using \`git diff ${BASE_COMMIT}..HEAD -- ':!.pi/workflows'\`, \`git log\`, \`git show\`, and \`read_file\`) AND the live rendered Rex screen captures below against docs/traces/SPEC-views-2026-12-08.md (including commit 69bfec7a views/themes popup) and all 5 committed product decisions.

Branch diff summary:
${JSON.stringify(outputs.capture_diff, null, 2)}

Live Rex screen captures from the built binary:
${JSON.stringify(outputs.capture_screens, null, 2)}

Check strictly for:
1. Visual & functional truth from the captured screens: does Home actually show clean rows + Live/Wait + lower inspector, does 'V' open the Views & Themes popup with live theme cycling, does 'f' actually open the Deck (not Grok's view), does 'v' switch to Grok's view without [Dashboard] and with a bordered Also live panel, and does '?' list the keys cleanly?
2. Missing requirements or stubbed/fake wiring (Ask CLI + model picker, Steer permission-card fix, Edit diffs via diff_hunks_from_strings + render_diff_hunks_highlighted, Failed split, noise filter, live PID memory/CPU, progressive hook disclosure).
3. Regressions, unsafe error handling, or stray scratch files.

Only put real bugs, broken screens, or missing spec items in \`blockingIssues\`. Put nice-to-have polish in \`suggestions\`.
Submit JSON matching expectedOutput.`,
      expectedOutput: `{ "verdict": "approve" | "changes_requested", "blockingIssues": string[], "suggestions": string[], "summary": string }`,
    }),

    route_review: compute({
      run: ({ outputs, state }) => {
        const review = outputs.review_diff as ReviewOutput | undefined;
        if (review?.verdict === "approve") return { route: "approve" };
        if (countVisits(state, "apply_review_fixes") < MAX_REVIEW_ROUNDS) return { route: "fix" };
        return { route: "done_with_notes" };
      },
    }),

    apply_review_fixes: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: CLAUDE_CODE_TOOLS,
      timeoutMs: null,
      statusDetail: "Sonnet addressing Opus 5.5 review findings",
      validate: validateCodingOutput,
      prompt: ({ outputs }) => `${COMMON_CONTEXT}

Opus 5.5 reviewed the branch diff and live Rex screen captures and requested fixes for the blocking issues below. Fix every blocking issue cleanly, add tests for them, and verify with \`cargo --config 'build.rustc-wrapper=""' test ...\` and \`cargo --config 'build.rustc-wrapper=""' check -p xai-grok-pager-bin --bin xai-grok-pager\`.

Review findings:
${JSON.stringify(outputs.review_diff, null, 2)}

Submit JSON matching expectedOutput.`,
      expectedOutput: `{ "changedFiles": string[], "summary": string }`,
    }),

    verify_final: shell({
      effect: idempotentEffect("cargo.verify_final"),
      timeoutMs: CARGO_NODE_TIMEOUT_MS,
      statusDetail: "Final test verification after review fixes",
      exec: () => ({
        command: "bash",
        args: [
          "-c",
          verifyScript([
            "cargo test -p xai-grok-traces",
            "cargo test -p xai-grok-pager -- standalone_traces traces_modal traces_follow trace_view side_panel shortcuts",
            "cargo check -p xai-grok-pager-bin --bin xai-grok-pager",
          ]),
        ],
        cwd: REPO_CWD,
        env: cargoEnv(),
        allowNonZeroExit: true,
        timeoutMs: CARGO_EXEC_TIMEOUT_MS,
      }),
      parse: (r) => ({
        ok: r.exitCode === 0,
        exitCode: r.exitCode,
        tail: tailOutput(r.stdout, r.stderr),
      }),
    }),

    route_final: compute({
      run: ({ outputs, state }) => {
        const check = outputs.verify_final as { ok?: boolean } | undefined;
        if (check?.ok) return { route: "pass" };
        if (countVisits(state, "fix_final") < MAX_FINAL_FIXES) return { route: "fix" };
        return { route: "fail" };
      },
    }),

    fix_final: agent({
      agent: "claude",
      model: "sonnet",
      allowedTools: CLAUDE_CODE_TOOLS,
      timeoutMs: null,
      statusDetail: "Sonnet fixing final test failure",
      validate: validateCodingOutput,
      prompt: ({ outputs }) => `${COMMON_CONTEXT}

Final verification after review fixes failed. Fix every compilation or test error and re-verify.

Failure output:
${JSON.stringify(outputs.verify_final, null, 2)}

Submit JSON matching expectedOutput.`,
      expectedOutput: `{ "changedFiles": string[], "summary": string }`,
    }),

    commit_review_fixes: shell({
      effect: idempotentEffect("git.commit_review_fixes"),
      statusDetail: "Commit review fixes locally before re-review",
      exec: () => ({
        command: "bash",
        args: ["-c", commitScript("fix(traces): address Opus 5.5 review findings")],
        cwd: REPO_CWD,
        allowNonZeroExit: false,
        timeoutMs: 60_000,
      }),
      parse: (r) => ({ ok: r.exitCode === 0, out: tailOutput(r.stdout, r.stderr, 2000) }),
    }),

    // ======================== TERMINALS ========================
    abort_failed: compute({
      run: ({ outputs }) => {
        const failedStage = outputs.verify_final
          ? "verify_final"
          : outputs.capture_screens && !(outputs.capture_screens as { ok?: boolean }).ok
            ? "capture_screens"
            : outputs.verify_stage3
              ? "verify_stage3"
              : outputs.verify_stage2
                ? "verify_stage2"
                : "verify_stage1";
        throw new Error(
          `Workflow aborted: ${failedStage} failed on branch feat/traces-views-wf (${REPO_CWD}). Inspect persisted outputs for details.`,
        );
      },
    }),

    finish: compute({
      run: ({ outputs }) => ({
        status: "completed",
        repo: REPO_CWD,
        branch: "feat/traces-views-wf",
        commits: outputs.capture_diff ?? null,
        screens: outputs.capture_screens ?? null,
        review: outputs.review_diff ?? null,
        reviewFixes: outputs.apply_review_fixes ?? null,
        nextSteps:
          "Inspect live screens and diff, then push feat/traces-views-wf or merge to main manually when satisfied.",
      }),
    }),
  },

  edges: [
    { from: "scout_plan", to: "stage1_librarian_steer" },
    { from: "stage1_librarian_steer", to: "verify_stage1" },
    { from: "verify_stage1", to: "route_stage1" },
    {
      from: "route_stage1",
      switch: {
        on: "$.route",
        cases: {
          pass: "commit_stage1",
          fix: "fix_stage1",
          fail: "abort_failed",
        },
      },
    },
    { from: "fix_stage1", to: "verify_stage1" },
    { from: "commit_stage1", to: "stage2_home_and_strip" },

    { from: "stage2_home_and_strip", to: "verify_stage2" },
    { from: "verify_stage2", to: "route_stage2" },
    {
      from: "route_stage2",
      switch: {
        on: "$.route",
        cases: {
          pass: "commit_stage2",
          fix: "fix_stage2",
          fail: "abort_failed",
        },
      },
    },
    { from: "fix_stage2", to: "verify_stage2" },
    { from: "commit_stage2", to: "stage3_deck_and_hooks" },

    { from: "stage3_deck_and_hooks", to: "verify_stage3" },
    { from: "verify_stage3", to: "route_stage3" },
    {
      from: "route_stage3",
      switch: {
        on: "$.route",
        cases: {
          pass: "commit_stage3",
          fix: "fix_stage3",
          fail: "abort_failed",
        },
      },
    },
    { from: "fix_stage3", to: "verify_stage3" },
    { from: "commit_stage3", to: "capture_diff" },

    { from: "capture_diff", to: "capture_screens" },
    { from: "capture_screens", to: "route_screens" },
    {
      from: "route_screens",
      switch: {
        on: "$.route",
        cases: {
          ok: "review_diff",
          fail: "abort_failed",
        },
      },
    },
    { from: "review_diff", to: "route_review" },
    {
      from: "route_review",
      switch: {
        on: "$.route",
        cases: {
          approve: "finish",
          fix: "apply_review_fixes",
          done_with_notes: "finish",
        },
      },
    },
    { from: "apply_review_fixes", to: "verify_final" },
    { from: "verify_final", to: "route_final" },
    {
      from: "route_final",
      switch: {
        on: "$.route",
        cases: {
          pass: "commit_review_fixes",
          fix: "fix_final",
          fail: "abort_failed",
        },
      },
    },
    { from: "fix_final", to: "verify_final" },
    { from: "commit_review_fixes", to: "capture_diff" },
  ],
});
