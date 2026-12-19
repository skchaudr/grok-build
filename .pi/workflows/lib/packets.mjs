import { createHash } from "node:crypto";
import {
  mkdirSync as mkdir,
  readFileSync as readFile,
  realpathSync as realpath,
  writeFileSync as writeFile,
  statSync,
} from "node:fs";
import path from "node:path";

const MAX_BODY_BYTES = 46687;
const SOURCE_EXT = new Set([
  "c",
  "cc",
  "cpp",
  "cjs",
  "go",
  "h",
  "hpp",
  "java",
  "js",
  "jsx",
  "kt",
  "mjs",
  "py",
  "rb",
  "rs",
  "sh",
  "swift",
  "ts",
  "tsx",
  "toml",
  "mts",
  "d.ts",
  "kts",
  "scala",
  "cs",
  "zig",
  "lua",
  "md",
]);

const sha256 = (text) => createHash("sha256").update(text, "utf8").digest("hex");
const isText = (s) => typeof s === "string";
const nonEmpty = (s) => isText(s) && s.trim() !== "";
const isLine = (n) => Number.isSafeInteger(n) && n >= 1;
const isBlank = (lines) => lines.every((line) => line.trim() === "");

export function validate(value) {
  if (!value || typeof value !== "object" || Array.isArray(value))
    throw new TypeError("output must be an object");
  const { picks, reason, gap = "" } = value;
  if (!Array.isArray(picks)) throw new TypeError("picks must be an array");
  if (!nonEmpty(reason) || reason.length > 1000)
    throw new TypeError("use a short nonempty reason (up to 1000 characters)");
  if (!isText(gap) || gap.length > 1000)
    throw new TypeError("use a gap string of at most 1000 characters");
  if (picks.length === 0 && !nonEmpty(gap)) throw new TypeError("no picks requires a nonempty gap");
  return {
    picks: picks.map((p, i) => {
      if (!p || typeof p !== "object") throw new TypeError(`pick ${i} must be an object`);
      const { root, file, from, to } = p;
      if (!nonEmpty(root) || root === "." || root === ".." || /[\\/]/.test(root))
        throw new TypeError(`pick ${i}: root must be an alias`);
      if (
        !nonEmpty(file) ||
        path.isAbsolute(file) ||
        file.includes("\\") ||
        file.split("/").some((s) => s === "" || s === "..")
      )
        throw new TypeError(`pick ${i}: file must be a relative path`);
      if (!isLine(from) || !isLine(to) || from > to)
        throw new TypeError(`pick ${i}: range must be 1-based inclusive`);
      return { root, file: path.posix.normalize(file), from, to };
    }),
    reason: reason.trim(),
    gap: gap.trim(),
  };
}

export function sourceLines(roots, alias, file, since = 0) {
  if (!nonEmpty(file) || path.isAbsolute(file) || file.includes("\\"))
    throw Error("Expected relative source path");
  if (!Object.hasOwn(roots, alias) || !path.isAbsolute(roots[alias]))
    throw new Error(`unknown root alias: ${alias}`);
  if (file.split("/").some((s) => s.startsWith(".")))
    throw new Error(`hidden or traversal path rejected: ${alias}/${file}`);
  if (!SOURCE_EXT.has(path.extname(file).slice(1)))
    throw new Error(`non-source file rejected: ${alias}/${file}`);
  const rootReal = realpath(roots[alias]);
  const expected = path.join(rootReal, file);
  const real = realpath(expected);
  if (real !== expected) throw new Error(`symlink rejected: ${alias}/${file}`);
  const before = statSync(real);
  if (!before.isFile()) throw Error("Not a source file: " + file);
  const lines = readFile(real, "utf8").split("\n");
  const after = statSync(real);
  // MISS (2026-12-17 run-slices `8f1e3aa2`, preserved intentionally):
  // Problem: Whole-file `after.mtimeMs > since` aborted `workbench` try 1 at slice 5 after 19m
  //   when another run edited an out-of-scope region of `src/views/acpx_modal.rs` (compounded
  //   by `scout-slice.workflow.ts` falling back to root `state.startedAt` for `since`). The
  //   scouted lines themselves were unaffected, so the abort threw away 4 completed builds.
  // Why: Written as a coarse whole-file freshness guard to prevent stale excerpts.
  // Fix: Anchor freshness to the scout's own start time (handling mounted `*/scout` nodeIds)
  //   and check whether the selected line range/hash actually drifted rather than aborting on
  //   any unrelated touch anywhere in the file.
  if (
    (since && Math.floor(after.mtimeMs) > since) ||
    before.mtimeMs !== after.mtimeMs ||
    before.ino !== after.ino
  )
    throw Error(
      "Selected source changed after scouting started: " +
        file +
        " — rerun against current sources",
    );
  if (lines.at(-1) === "") lines.pop();
  return lines;
}

function merge(ranges) {
  const out = [];
  for (const r of ranges.sort((a, b) => a.from - b.from || a.to - b.to)) {
    const last = out.at(-1);
    if (last && r.from <= last.to) last.to = Math.max(last.to, r.to);
    else out.push({ ...r });
  }
  return out;
}

// Validate the same files and ranges at submission and again at capture.
// Only the packet action checks whether edits occurred since run start.
export function checkedSources(picks, roots, since = 0) {
  const groups = new Map();
  for (const p of picks) {
    const key = JSON.stringify([p.root, p.file]);
    groups.set(key, [...(groups.get(key) ?? []), p]);
  }

  const sources = [];
  for (const key of [...groups.keys()].sort()) {
    const [alias, file] = JSON.parse(key);
    let lines;
    try {
      lines = sourceLines(roots, alias, file, since);
    } catch (err) {
      if (err.code !== "ENOENT") throw err;
      throw Error(`File not found: ${file}. Use a path relative to ${alias} (${roots[alias]}).`);
    }
    const ranges = [];
    for (const { from, to } of groups.get(key)) {
      if (to > lines.length)
        throw new Error(`out of range: ${alias}/${file}:${from}-${to} (last line ${lines.length})`);
      if (isBlank(lines.slice(from - 1, to)))
        throw new Error(`blank range: ${alias}/${file}:${from}-${to}`);
      ranges.push({ from, to });
    }
    sources.push({ alias, file, lines, ranges });
  }
  return sources;
}

export function assemble(slice, selection, roots, since = 0) {
  const { id, objective, target, integration } = slice ?? {};
  if (!Number.isSafeInteger(id) || ![objective, target, integration].every(nonEmpty))
    throw new TypeError("slice needs numeric id and nonempty objective, target, integration");
  const { picks, reason, gap } = validate(selection);

  const refs = [];
  const excerpts = [];
  for (const { alias, file, lines, ranges } of checkedSources(picks, roots, since)) {
    for (const r of merge(ranges)) {
      const ref = `${alias}/${file}:${r.from}-${r.to}`;
      refs.push(ref);
      excerpts.push(`### ${ref}\n${lines.slice(r.from - 1, r.to).join("\n")}`);
    }
  }

  const body =
    [
      `# Slice ${id}: ${objective.trim()}`,
      `Target: ${target.trim()}`,
      `Integration: ${integration.trim()}`,
      "Return only the complete source for the target file. No prose or separate deliverables.",
      "## Excerpts",
      excerpts.join("\n\n") || "none",
    ].join("\n") + "\n";

  const bytes = Buffer.byteLength(body, "utf8");
  const warnings = [];
  if (bytes > MAX_BODY_BYTES) warnings.push("size");
  if (gap !== "") warnings.push("gap");
  const status = gap ? "missing context" : warnings.length ? "review size" : "assembled";

  return {
    body,
    summary: { id, status, references: refs, bytes, digest: sha256(body), reason, gap, warnings },
  };
}

export function save(packet, runId, root) {
  if (!path.isAbsolute(root)) throw new TypeError("root must be an absolute path");
  if (!nonEmpty(runId) || /[\\/]/.test(runId) || runId === "." || runId === "..")
    throw new TypeError("runId must be a plain name");
  const { body, summary } = packet;
  if (sha256(body) !== summary.digest) throw new Error("digest does not match body");

  const dir = path.join(root, runId);
  mkdir(dir, { recursive: true, mode: 0o700 });
  const file = path.join(dir, `${summary.digest}.md`);
  try {
    writeFile(file, body, { flag: "wx", mode: 0o600 });
  } catch (err) {
    if (err.code !== "EEXIST") throw err;
    if (readFile(file, "utf8") !== body) throw new Error(`existing packet differs: ${file}`);
  }
  return { ...summary, packet: file };
}
