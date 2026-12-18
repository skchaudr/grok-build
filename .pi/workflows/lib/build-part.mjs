// Plain functions behind build-part, verify, integrate and the two edited stages.
// The workflow files call these, so the tests can call them with made-up data and a temporary HOME.
import { createHash } from "node:crypto";
import {
  constants,
  copyFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  writeFileSync,
} from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { save } from "./packets.mjs";

// The builder's size limit. It matches MAX_BODY_BYTES in packets.mjs and the check in build-slice.
export const BUILDER_LIMIT = 46687;
export const STAGES = ["scout", "build", "integrate"];
export const OWNERS = [...STAGES, "operator"];
export const packetRoot = () => join(homedir(), ".pi/agent/workflows/scout-packets");
export const codeRoot = () => join(homedir(), ".pi/agent/workflows/build-part");
const join = (...parts) => path.join(...parts);

const isText = (s) => typeof s === "string" && s.trim() !== "";
const unique = (items) => [...new Set(items)];

// ---------- small checks shared by the stages ----------

/** A project-relative file path. Returns it normalised. */
export function relativeFile(value, what = "file") {
  if (
    !isText(value) ||
    path.isAbsolute(value) ||
    value.includes("\\") ||
    value.split("/").some((part) => part === "" || part === "..")
  )
    throw Error(`${what} must be a relative path inside the project, such as src/row.rs.`);
  return path.posix.normalize(value.trim());
}

/** Accept text, or text that is absent. Blank text is a mistake. */
export function optionalText(value, key, name = key) {
  if (!Object.hasOwn(value, key)) return {};
  if (!isText(value[key])) throw Error(`${name} must be text that is not blank. Leave it out for none.`);
  return { [key]: value[key].trim() };
}

export function textList(value, what) {
  if (!Array.isArray(value) || value.some((s) => !isText(s)))
    throw Error(`${what} must be an array of text. Use [] for none.`);
  return value.map((s) => s.trim());
}

/** Files that stay inside the project folder, as relative paths. */
export function projectFiles(files, root = process.cwd()) {
  const list = textList(files, "files");
  return unique(
    list.map((file) => {
      const rel = path.isAbsolute(file) ? path.relative(root, file) : file;
      return relativeFile(rel, `File ${file}`);
    }),
  );
}

const sha256 = (text) => createHash("sha256").update(text, "utf8").digest("hex");
const shq = (text) => `'${String(text).replace(/'/g, `'\\''`)}'`;

// ---------- the parent's input ----------

export function parseWork(value) {
  const v = value ?? {};
  for (const key of ["task", "done_when"])
    if (!isText(v[key])) throw Error("Pass a task and done_when. Each is text that is not blank.");
  if (v.mini_builds !== true)
    throw Error(
      "Builds on the Mini are not approved. Set mini_builds to true. It states that the build and tests on the Mini are approved.",
    );
  return {
    task: v.task.trim(),
    done_when: v.done_when.trim(),
    mini_builds: true,
    ...optionalText(v, "hints"),
    ...optionalText(v, "target"),
  };
}

// ---------- problems, the ledger and where work goes next ----------

export function renderProblem(problem, answer) {
  return [
    `Problem found when the code ran (owner ${problem.owner}): ${problem.summary}`,
    `Evidence: ${problem.evidence}`,
    ...(answer ? [`The operator answered: ${answer}`] : []),
  ].join("\n");
}

const filesOf = (record) => record?.files ?? [];

/** Every project file the copy step and the integrator have touched so far. */
export function touchedNow(outputs) {
  return unique([
    ...(outputs.triage?.touched ?? []),
    ...filesOf(outputs.saved),
    ...filesOf(outputs.integrate?.output),
  ]);
}

/** Where the last verified problem sends the work now. Absent before the first problem. */
export function directive(outputs) {
  const t = outputs.triage;
  if (!t) return undefined;
  if (t.route === "ask")
    return { stage: t.stage, problem: t.problem, answer: outputs.answered?.answer };
  return { stage: t.route, problem: t.problem };
}

/** The packet the builder gets next: the scout's, or the rebuild packet. */
export function packetFor(outputs) {
  const d = directive(outputs);
  const from = d?.stage === "build" ? outputs.resend : outputs.scout.output;
  return { run: from.run, digest: from.digest };
}

export function scoutInput(input, outputs) {
  const d = directive(outputs);
  const problem = d?.stage === "scout" ? renderProblem(d.problem, d.answer) : "";
  const hints = [input.hints, problem].filter(Boolean).join("\n\n");
  return {
    task: input.task,
    ...(input.target && { target: input.target }),
    ...(hints && { hints }),
  };
}

export function integrateInput(input, outputs) {
  const d = directive(outputs);
  return {
    task: input.task,
    code: outputs.saved.codePath,
    suggested: outputs.saved.suggested,
    wiring: outputs.scout.output.wiring,
    ...(d?.stage === "integrate" && { problem: renderProblem(d.problem, d.answer) }),
  };
}

export function verifyInput(input, outputs) {
  const { controls, issues } = outputs.integrate.output;
  return {
    task: input.task,
    done_when: input.done_when,
    files: touchedNow(outputs),
    earlier: outputs.triage?.problems ?? [],
    controls,
    issues,
  };
}

const norm = (text) => text.toLowerCase().replace(/[^a-z0-9]+/g, " ").trim();

/** Record a verified problem and choose the route. The same problem twice stops the run. */
export function triage(outputs) {
  const { exit, output } = outputs.verify;
  if (exit === "passed") throw Error("Triage needs a problem.");
  const { problem } = output;
  const prev = outputs.triage ?? { problems: [], touched: [], route: "" };
  const answer = prev.route === "ask" ? outputs.answered?.answer : undefined;
  const earlier = prev.problems.map((p, i) =>
    i === prev.problems.length - 1 && answer ? { ...p, answer } : p,
  );
  const stage = problem.owner === "operator" ? problem.then : problem.owner;
  const entry = {
    n: earlier.length + 1,
    owner: problem.owner,
    stage,
    summary: problem.summary,
    evidence: problem.evidence,
    ...(problem.owner === "operator" && { question: problem.question }),
  };
  const same = problem.repeat
    ? earlier[problem.repeatOf - 1]
    : earlier.find((p) => p.owner === problem.owner && norm(p.summary) === norm(problem.summary));
  return {
    route: same ? "stop" : problem.owner === "operator" ? "ask" : problem.owner,
    stage,
    problem: entry,
    problems: [...earlier, entry],
    touched: unique([
      ...prev.touched,
      ...filesOf(outputs.saved),
      ...filesOf(outputs.integrate?.output),
    ]),
    ...(same && {
      repeatOf: same.n,
      reason: `Problem ${entry.n} is the same as problem ${same.n}, which was sent back to ${same.stage} to fix.`,
    }),
  };
}

export function askRequest(outputs) {
  const { problem } = outputs.triage;
  return {
    title: "Decision needed · " + problem.summary.slice(0, 60),
    subject: { question: problem.question, stage: problem.stage },
    presentation: {
      schema: "pi-workflows.decision-presentation.v1",
      summary: problem.question,
      blocks: [
        { kind: "paragraph", text: problem.question },
        { kind: "section", title: "What happened" },
        { kind: "paragraph", text: `${problem.summary}\n${problem.evidence}` },
        { kind: "section", title: "Work continues at" },
        { kind: "paragraph", text: problem.stage },
      ],
    },
  };
}

/** The final record for a run that stops, with what was tried. */
export function stopRecord(outputs, reason, left = []) {
  const t = outputs.triage;
  const answer = t?.route === "ask" ? outputs.answered?.answer : undefined;
  const tried = (t?.problems ?? []).map((p, i, all) =>
    i === all.length - 1 && answer ? { ...p, answer } : p,
  );
  return {
    outcome: "stopped",
    reason,
    ...(t?.problem && { problem: t.problem }),
    tried: tried.map(({ n, owner, stage, summary, answer: a }) => ({
      n,
      owner,
      stage,
      summary,
      ...(a && { answer: a }),
    })),
    left_changed: left,
    committed: false,
  };
}

// ---------- the builder's code: save it, copy it only to an empty path ----------

/** Save the builder's code outside the source tree. Copy it to the suggested path only if nothing is there. */
export function placeCode(outputs, { runId, cwd = process.cwd() }) {
  const { code, file } = outputs.build.output;
  const suggested = relativeFile(file ?? outputs.scout.output.location.file, "The suggested location");
  const round = (outputs.saved?.round ?? 0) + 1;
  const dir = join(codeRoot(), runId, `round-${round}`);
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  const codePath = join(dir, path.basename(suggested));
  writeFileSync(codePath, code, { mode: 0o600 });
  const target = path.resolve(cwd, suggested);
  if (path.relative(cwd, target).startsWith(".."))
    throw Error(`The suggested location is outside the project: ${suggested}`);
  let copied = false;
  let existed = false;
  try {
    mkdirSync(path.dirname(target), { recursive: true });
    copyFileSync(codePath, target, constants.COPYFILE_EXCL);
    copied = true;
  } catch (error) {
    if (error.code !== "EEXIST") throw error;
    // A rerun after a restart finds our own copy. Count it as copied. Any other file stays untouched.
    if (readFileSync(target, "utf8") === code) copied = true;
    else existed = true;
  }
  return {
    round,
    codePath,
    suggested,
    copied,
    existed,
    files: copied ? [suggested] : [],
    packet: packetFor(outputs),
  };
}

/** A new packet for the builder: the last packet, the problem and the previous code. */
export function rebuildPacket(outputs, { runId }) {
  const d = directive(outputs);
  const { packet: last, codePath } = outputs.saved;
  const lastBody = readFileSync(join(packetRoot(), last.run, last.digest + ".md"), "utf8");
  const body = [
    lastBody.trimEnd(),
    "## Problem found when the code ran",
    renderProblem(d.problem, d.answer),
    "## Your previous code",
    readFileSync(codePath, "utf8").trimEnd(),
    "Return the complete corrected source. Fix this problem and keep what already works.",
  ].join("\n\n") + "\n";
  const summary = { digest: sha256(body), bytes: Buffer.byteLength(body, "utf8") };
  const saved = save({ body, summary }, runId, packetRoot());
  const fits = saved.bytes <= BUILDER_LIMIT;
  return {
    run: runId,
    digest: saved.digest,
    packet: saved.packet,
    bytes: saved.bytes,
    route: fits ? "ok" : "too_big",
    reason: fits
      ? ""
      : `The rebuild packet is ${saved.bytes} bytes. The builder accepts ${BUILDER_LIMIT}.`,
  };
}

// ---------- the checks on the Mini ----------

/** The name of the Cargo package that owns a file, or null. */
export function crateOf(file, root = process.cwd()) {
  let dir = path.dirname(path.join(root, file));
  while (dir.startsWith(root)) {
    const manifest = join(dir, "Cargo.toml");
    if (existsSync(manifest)) {
      const text = readFileSync(manifest, "utf8");
      const at = text.indexOf("[package]");
      const name = at >= 0 && /^\s*name\s*=\s*"([^"]+)"/m.exec(text.slice(at));
      if (name) return name[1];
    }
    if (dir === root) break;
    dir = path.dirname(dir);
  }
  return null;
}

/** One cargo test line per crate that owns a touched Rust module. Each filter is a module name. */
export function testPlan(files, root = process.cwd()) {
  const crates = new Map();
  for (const file of files) {
    if (!file.endsWith(".rs")) continue;
    const name = crateOf(file, root);
    if (!name) continue;
    const stem = path.basename(file, ".rs");
    // lib.rs and main.rs hold registration only. Their name would run the whole crate or nothing.
    if (stem === "lib" || stem === "main") continue;
    const filter = stem === "mod" ? path.basename(path.dirname(file)) : stem;
    crates.set(name, unique([...(crates.get(name) ?? []), filter]));
  }
  return [...crates].map(([crate, filters]) => ({ crate, filters }));
}

const SAFE_RUN = /^[A-Za-z0-9_-]+$/;
const BUILD = ["--release", "-p", "xai-grok-pager-bin", "-p", "xai-grok-traces"];

/**
 * A shell script for this machine. It makes a detached worktree on the Mini (the Mini's own checkout
 * keeps its files), copies the touched files into it, then builds and runs the targeted tests there.
 */
export function checksScript({ run, present, gone, plan }) {
  if (!SAFE_RUN.test(run)) throw Error("The run ID has a character that is not safe in a path.");
  const where = `.cache/piw-build-part/${run}`;
  // Arguments are shell words that are already quoted.
  const remote = (body, ...words) => `ssh mini sh -s -- ${words.join(" ")} <<'REMOTE'\n${body}\nREMOTE`;
  const header = [
    "set -eu",
    'PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"',
    'repo="$HOME/repos/grok-build"',
    'wt="$HOME/.cache/piw-build-part/$1"',
  ].join("\n");
  const prepare = [
    header,
    'if [ ! -d "$wt" ]; then',
    '  git -C "$repo" fetch --quiet origin main',
    '  git -C "$repo" worktree add --detach --quiet "$wt" "$2"',
    "fi",
  ].join("\n");
  const build = [
    header,
    'export CARGO_TARGET_DIR="$(git -C "$repo" rev-parse --path-format=absolute --git-common-dir)/pi-grok-cargo-target"',
    "export RUSTC_WRAPPER=",
    'cd "$wt"',
    'echo "== build"',
    `nice -n 10 cargo build ${BUILD.join(" ")}`,
    ...plan.flatMap(({ crate, filters }) => [
      `echo "== test ${crate}"`,
      `cargo test --release -p ${shq(crate)} -- ${filters.map(shq).join(" ")}`,
    ]),
    'echo "binary: $CARGO_TARGET_DIR/release/xai-grok-pager"',
    'echo "worktree: $wt"',
  ].join("\n");
  return [
    "set -eu",
    'LIST=$(mktemp)',
    "trap 'rm -f \"$LIST\"' EXIT",
    present.length ? `printf '%s\\n' ${present.map(shq).join(" ")} > "$LIST"` : ': > "$LIST"',
    "BASE=$(git rev-parse HEAD)",
    'echo "== prepare"',
    remote(prepare, shq(run), '"$BASE"'),
    'echo "== sync"',
    `rsync -a --files-from="$LIST" ./ ${shq("mini:" + where + "/")}`,
    ...gone.map((file) => `ssh mini rm -f ${shq(where + "/" + file)}`),
    remote(build, shq(run)),
  ].join("\n");
}

const tail = (text, n = 6000) => (text.length > n ? "…" + text.slice(-n) : text);

export function parseChecks(result) {
  const out = result.stdout ?? "";
  const marks = [...out.matchAll(/^== (.+)$/gm)].map((m) => m[1]);
  const find = (key) => new RegExp(`^${key}: (.+)$`, "m").exec(out)?.[1];
  const pass = result.exitCode === 0;
  return {
    status: pass ? "pass" : "fail",
    exitCode: result.exitCode,
    ...(!pass && marks.length && { failedAt: marks.at(-1) }),
    ...(find("binary") && { binary: find("binary") }),
    ...(find("worktree") && { worktree: find("worktree") }),
    stdout: tail(out),
    stderr: tail(result.stderr ?? ""),
  };
}

// ---------- the newcomers who try the app ----------

/** The Mini's label in `rex hosts`. */
export const MINI = "Mini-M1";

/** Each line of done_when that starts with "- " is one goal. Without such lines the whole text is one goal. */
export function goalsOf(doneWhen) {
  const goals = doneWhen.split("\n").flatMap((line) => /^\s*- (.+)$/.exec(line)?.[1].trim() ?? []);
  return goals.length ? goals : [doneWhen.trim()];
}

/** Keep the last try, then choose the next goal. After the last goal the review starts. */
export function nextGoal(doneWhen, outputs) {
  const prev = outputs.next;
  const results = prev ? [...prev.results, { goal: prev.goal, ...outputs.try }] : [];
  const goal = goalsOf(doneWhen)[results.length];
  return { route: goal ? "try" : "review", n: results.length + 1, results, ...(goal && { goal }) };
}

export const roomName = (run, n) => `try-${run}-${n}`;

/** Arguments for `rex`: a session on the Mini where `grok acpx` opens the new build, not the installed one. */
export function openRoom({ binary, worktree }, name) {
  if (!binary || !worktree) throw Error("The checks did not say where the new build is.");
  return [
    "-S", MINI, "new", name,
    "--cwd", worktree,
    "--env", `GB_PAGER=${binary}`,
    "--env", `GB_GROK_ACPX_ACP=${path.posix.join(path.posix.dirname(binary), "grok-acpx-acp")}`,
  ];
}

export function checkedTry(value) {
  const v = value ?? {};
  if (typeof v.reached !== "boolean") throw Error("reached must be true or false.");
  const steps = textList(v.steps, "steps");
  if (steps.length === 0) throw Error("steps must say what you did and saw.");
  const stuck = textList(v.stuck, "stuck");
  if (!v.reached && stuck.length === 0) throw Error("The goal was not reached, so stuck must say where you stopped.");
  return { reached: v.reached, steps, stuck, guessed: textList(v.guessed, "guessed") };
}

/** Every point where a newcomer needed help. Code carries these to the result, so that no review can drop them. */
export const findingsOf = (results) =>
  results.flatMap(({ goal, stuck, guessed }) => [
    ...stuck.map((what) => ({ goal, kind: "stuck", what })),
    ...guessed.map((what) => ({ goal, kind: "guessed", what })),
  ]);

// ---------- the commit ----------

export function commitScript({ files, message }) {
  const list = files.map(shq).join(" ");
  return [
    "set -eu",
    '[ "$(git symbolic-ref --short HEAD)" = main ] || { echo "not on main" >&2; exit 4; }',
    `git add -- ${list}`,
    `if git diff --cached --quiet -- ${list}; then echo "nothing to commit"; exit 0; fi`,
    `git commit -q -m ${shq(message)} -- ${list}`,
    'echo "commit: $(git rev-parse HEAD)"',
    "git push -q origin main",
    'echo "pushed"',
  ].join("\n");
}

export function commitMessage(task, run) {
  const title = task.split("\n")[0].trim().slice(0, 72);
  return [
    title,
    "",
    `Built by the build-part workflow, run ${run}.`,
    "",
    "Co-authored-by: claude-code fable-5.2",
    "Co-authored-by: claude-code sonnet-5.5",
  ].join("\n");
}

export function parseCommit(result, files) {
  const out = result.stdout ?? "";
  const sha = /^commit: (\w+)$/m.exec(out)?.[1];
  const pushed = /^pushed$/m.test(out);
  return {
    status: result.exitCode === 0 ? (sha ? "pushed" : "nothing") : sha ? "push_failed" : "failed",
    files,
    ...(sha && { commit: sha }),
    pushed,
    ...(result.exitCode !== 0 && { error: tail(result.stderr ?? "", 1500) }),
  };
}

export const OPEN_DECISIONS = [
  "The binaries are not installed. Install with scripts/install-fork.sh when you approve it.",
];
