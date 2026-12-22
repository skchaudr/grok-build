// Read-only Gortex queries against the user's live, already-indexed daemon (normal HOME).
// No daemon, or a root it does not track, fails fast with the command that fixes it.
// A throwaway daemon in /tmp (cold re-index, ~20s per query) runs only when
// SCOUT_GORTEX_TEMP_DAEMON=1.
import { execFile, spawn } from "node:child_process";
import { promisify } from "node:util";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
import { mkdtemp, mkdir, realpath, rm, writeFile } from "node:fs/promises";
import { join, relative } from "node:path";

const exec = promisify(execFile);
const TIMEOUT_MS = 60000;
const MAX_BUFFER = 4 * 1024 * 1024;

const inside = (rel) => rel !== ".." && !rel.startsWith("../");

// Turn a failed `gortex` invocation into a message that says what to run.
function liveError(err, cwd) {
  if (err?.name === "AbortError" || err?.code === "ABORT_ERR") return err;
  if (err?.code === "ENOENT")
    return Error("gortex is not installed or not on PATH. Install it, then run `gortex daemon start --detach`.");
  const text = String(err?.stderr || err?.message || err).trim();
  if (/no gortex daemon is running/i.test(text))
    return Error(
      "No Gortex daemon is running. Start it with `gortex daemon start --detach`, then `gortex track " +
        cwd +
        " --wait`. (SCOUT_GORTEX_TEMP_DAEMON=1 uses a slow throwaway daemon instead.)",
    );
  if (/not (tracked|tracking)|untracked|no such repo|unknown repo|not.*registered/i.test(text))
    return Error(
      "The Gortex daemon does not track " + cwd + ". Run `gortex track " + cwd + " --wait`. Daemon said: " + text.slice(0, 300),
    );
  return Error("gortex failed for " + cwd + ": " + text.slice(0, 400));
}

// The directory to pass as --index: the root itself, then (if that is refused) its git top level,
// because the daemon tracks repositories and a root may be a folder inside one.
async function gitTop(cwd) {
  try {
    const { stdout } = await exec("git", ["rev-parse", "--show-toplevel"], { cwd });
    return await realpath(stdout.trim());
  } catch {
    return cwd;
  }
}

async function queryLive(cwd, mode, terms, signal) {
  const run = async (args) => {
    const { stdout } = await exec("gortex", args, {
      cwd,
      signal,
      timeout: TIMEOUT_MS,
      maxBuffer: MAX_BUFFER,
    });
    return stdout;
  };
  // `args(index)` builds the command for one --index path.
  const ask = async (args) => {
    let first;
    try {
      return await run(args(cwd));
    } catch (err) {
      first = err;
    }
    signal?.throwIfAborted();
    const refusedForRoot =
      first?.code !== "ENOENT" && !/no gortex daemon is running/i.test(String(first?.stderr));
    const top = refusedForRoot ? await gitTop(cwd) : cwd;
    if (top !== cwd) {
      try {
        return await run(args(top));
      } catch {
        // Report the first failure, which names the root the caller asked about.
      }
    }
    throw liveError(first, cwd);
  };

  if (mode === "explore")
    return JSON.parse(await ask((index) => ["explore", "--index", index, "--format", "json", ...terms]));
  const results = [];
  for (const term of terms) {
    const data = JSON.parse(
      await ask((index) => [
        "call",
        "search",
        "--index",
        index,
        "--arg",
        "operation=symbols",
        "--arg",
        "query=" + term,
      ]),
    );
    if (!Array.isArray(data.results)) throw Error(JSON.stringify(data).slice(0, 400));
    results.push({
      term,
      matches: data.results
        .map((r) => ({ file: relative(cwd, r.absolute_file_path), line: r.start_line, symbol: r.id }))
        .filter((m) => inside(m.file)),
    });
  }
  return results;
}

export async function query(root, mode, terms, signal) {
  if (
    !["search", "explore"].includes(mode) ||
    !terms.length ||
    terms.some((t) => !t.trim() || t.startsWith("-"))
  )
    throw Error("Use search <symbol> ... or explore <task>");
  const cwd = await realpath(root);
  if (process.env.SCOUT_GORTEX_TEMP_DAEMON === "1") return queryTempDaemon(cwd, mode, terms, signal);
  return queryLive(cwd, mode, terms, signal);
}

// Opt-in only: a private daemon and HOME in /tmp, indexed from scratch for one query.
async function queryTempDaemon(cwd, mode, terms, signal) {
  const home = await realpath(await mkdtemp("/tmp/scout-"));
  const env = { ...process.env, HOME: home, GORTEX_DAEMON_HTTP_ADDR: "", GORTEX_TOOLS: "readonly" };
  let daemon;
  try {
    await mkdir(join(home, ".gortex"));
    await writeFile(
      join(home, ".gortex/config.yaml"),
      "repos:\n  - path: " + JSON.stringify(cwd) + "\n",
    );
    daemon = spawn("gortex", ["daemon", "start"], { cwd: home, env, stdio: "ignore" });
    await once(daemon, "spawn");
    const call = async (...args) => {
      const { stdout } = await exec("gortex", args, {
        cwd,
        env,
        signal,
        timeout: 60000,
        maxBuffer: 4 * 1024 * 1024,
      });
      return stdout;
    };
    // Wait for the private socket and initial indexing, without touching the user's daemon.
    const deadline = Date.now() + 60000;
    while (true) {
      signal?.throwIfAborted();
      if (daemon.exitCode !== null) throw Error("Private Gortex stopped before indexing " + cwd);
      try {
        const status = await call("status");
        if (status.split("\n").some((s) => s.includes(cwd) && /[1-9]\d* nodes/.test(s))) break;
      } catch (e) {
        if (e.code === "ENOENT") throw e;
      }
      if (Date.now() > deadline) throw Error("Gortex did not finish indexing " + cwd);
      await delay(400, undefined, { signal });
    }
    if (mode === "explore")
      return JSON.parse(await call("explore", "--index", cwd, "--format", "json", ...terms));
    const results = [];
    for (const term of terms) {
      const data = JSON.parse(
        await call(
          "call",
          "search",
          "--index",
          cwd,
          "--arg",
          "operation=symbols",
          "--arg",
          "query=" + term,
        ),
      );
      if (!Array.isArray(data.results)) throw Error(JSON.stringify(data).slice(0, 400));
      results.push({
        term,
        matches: data.results.map((r) => ({
          file: relative(cwd, r.absolute_file_path),
          line: r.start_line,
          symbol: r.id,
        })),
      });
    }
    return results;
  } finally {
    if (daemon?.pid && daemon.exitCode === null && daemon.signalCode === null) {
      const stopped = once(daemon, "exit");
      daemon.kill();
      const timer = setTimeout(() => daemon.kill("SIGKILL"), 2000);
      await stopped;
      clearTimeout(timer);
    }
    await rm(home, { recursive: true, force: true });
  }
}
