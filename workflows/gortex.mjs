// An on-demand, read-only Gortex session for a source tree, independent of shared tracking.
import { execFile, spawn } from "node:child_process";
import { promisify } from "node:util";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
import { mkdtemp, mkdir, realpath, rm, writeFile } from "node:fs/promises";
import { join, relative } from "node:path";

const exec = promisify(execFile);
export async function query(root, mode, terms, signal) {
  if (
    !["search", "explore"].includes(mode) ||
    !terms.length ||
    terms.some((t) => !t.trim() || t.startsWith("-"))
  )
    throw Error("Use search <symbol> ... or explore <task>");
  const cwd = await realpath(root);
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
