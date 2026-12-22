import { after, beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { query } from "../lib/gortex.mjs";

// A fake `gortex` on PATH: logs each call's args, answers from FAKE_MODE.
const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "gortex-test-")));
const bin = path.join(dir, "bin");
const log = path.join(dir, "calls.log");
const repo = path.join(dir, "repo");
const sub = path.join(repo, "pkg");
fs.mkdirSync(bin);
fs.mkdirSync(sub, { recursive: true });
fs.writeFileSync(
  path.join(bin, "gortex"),
  `#!/bin/sh
echo "$*" >> "${log}"
case "$FAKE_MODE" in
  nodaemon) echo "Error: no gortex daemon is running — start it with x" >&2; exit 1 ;;
  top)
    # accept only the repo top level as --index
    case "$*" in *"--index ${repo} "*|*"--index ${repo}") ;; *) echo "Error: repo not tracked" >&2; exit 1 ;; esac ;;
esac
case "$1" in
  explore) echo '{"entry":"planOf"}' ;;
  call) echo '{"results":[{"id":"pkg/a.rs::Foo","absolute_file_path":"${sub}/a.rs","start_line":7},{"id":"other::Bar","absolute_file_path":"${repo}/other.rs","start_line":1}]}' ;;
  daemon) echo "temp daemon started" >&2; exit 9 ;;
esac
`,
  { mode: 0o755 },
);
execFileSync("git", ["init", "-q"], { cwd: repo });

const saved = { PATH: process.env.PATH, mode: process.env.FAKE_MODE, temp: process.env.SCOUT_GORTEX_TEMP_DAEMON };
process.env.PATH = bin + path.delimiter + saved.PATH;
beforeEach(() => {
  fs.rmSync(log, { force: true });
  delete process.env.FAKE_MODE;
  delete process.env.SCOUT_GORTEX_TEMP_DAEMON;
});
after(() => {
  process.env.PATH = saved.PATH;
  fs.rmSync(dir, { recursive: true, force: true });
});
const calls = () => (fs.existsSync(log) ? fs.readFileSync(log, "utf8").trim().split("\n") : []);

test("search queries the live daemon with --index and normal HOME, never a temp daemon", async () => {
  const home = process.env.HOME;
  const out = await query(repo, "search", ["Foo"]);
  assert.equal(process.env.HOME, home);
  assert.deepEqual(out, [
    {
      term: "Foo",
      matches: [
        { file: "pkg/a.rs", line: 7, symbol: "pkg/a.rs::Foo" },
        { file: "other.rs", line: 1, symbol: "other::Bar" },
      ],
    },
  ]);
  assert.deepEqual(calls(), [
    `call search --index ${repo} --arg operation=symbols --arg query=Foo`,
  ]);
});

test("explore passes the task to gortex explore and parses its json", async () => {
  assert.deepEqual(await query(repo, "explore", ["how is planOf used"]), { entry: "planOf" });
  assert.deepEqual(calls(), [`explore --index ${repo} --format json how is planOf used`]);
});

test("a root inside a repo retries with the git top level and drops hits outside the root", async () => {
  process.env.FAKE_MODE = "top";
  const [r] = await query(sub, "search", ["Foo"]);
  assert.deepEqual(r.matches, [{ file: "a.rs", line: 7, symbol: "pkg/a.rs::Foo" }]);
  assert.equal(calls().length, 2);
  assert.match(calls()[0], new RegExp(`--index ${sub} `));
  assert.match(calls()[1], new RegExp(`--index ${repo} `));
});

test("no daemon fails fast with the start command and no retry or temp daemon", async () => {
  process.env.FAKE_MODE = "nodaemon";
  await assert.rejects(
    () => query(sub, "search", ["Foo"]),
    /No Gortex daemon is running.*gortex daemon start --detach.*gortex track/s,
  );
  assert.equal(calls().length, 1);
  assert.ok(!calls().some((c) => c.startsWith("daemon")));
});

test("a root the daemon refuses names the track command", async () => {
  process.env.FAKE_MODE = "top";
  const other = fs.mkdtempSync(path.join(dir, "untracked-"));
  await assert.rejects(() => query(other, "search", ["Foo"]), /does not track .*gortex track .* --wait/s);
});

test("missing gortex binary is reported as not installed", async () => {
  const path0 = process.env.PATH;
  process.env.PATH = "/nonexistent-dir";
  try {
    await assert.rejects(() => query(repo, "search", ["Foo"]), /not installed or not on PATH/);
  } finally {
    process.env.PATH = path0;
  }
});

test("bad arguments are rejected before any gortex call", async () => {
  await assert.rejects(() => query(repo, "search", ["--index"]), /Use search/);
  await assert.rejects(() => query(repo, "call", ["x"]), /Use search/);
  await assert.rejects(() => query(repo, "search", []), /Use search/);
  assert.deepEqual(calls(), []);
});
