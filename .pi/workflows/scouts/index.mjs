// Run both tools on the same small copy. Never register anything with the user's daemon.
import { execFile, spawn } from "node:child_process";
import { promisify } from "node:util";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
import { realpath, mkdir, mkdtemp, writeFile, rm, readFile } from "node:fs/promises";
import { join, dirname, resolve } from "node:path";

const execute = promisify(execFile);
export async function indexSources(files, signal) {
  const tmp = await realpath(await mkdtemp("/tmp/acpx-scout-"));
  const cwd = join(tmp, "pilot");
  const env = { ...process.env, HOME: tmp, GORTEX_DAEMON_HTTP_ADDR: "", GORTEX_TOOLS: "readonly" };
  const run = async (tool, ...args) =>
    (
      await execute(tool, args, {
        cwd,
        env,
        signal,
        timeout: 30000,
        maxBuffer: 2 ** 20,
      })
    ).stdout;
  let daemon;
  try {
    for (const [file, source] of Object.entries(files)) {
      const dest = join(cwd, file);
      await mkdir(dirname(dest), { recursive: true });
      await writeFile(dest, source);
    }
    const ael = process.env.AEL_BIN || resolve("../switch-decision-harness/runs/aa/ael-bin/ael");
    await run(ael, "--no-daemon", "init", "--name", "grokpilot");
    for (const name of ["system.k", "ael.lock"]) {
      await writeFile(
        join(cwd, ".ael", name),
        await readFile(resolve(".pi/workflows/scouts", name)),
      );
    }
    await run(ael, "--no-daemon", "check", "--json");
    await mkdir(join(tmp, ".gortex"), { recursive: true });
    await writeFile(
      join(tmp, ".gortex/config.yaml"),
      "repos:\n  - path: " + JSON.stringify(cwd) + "\n",
    );
    let log = "";
    daemon = spawn("gortex", ["daemon", "start"], {
      cwd,
      env,
      stdio: ["ignore", "ignore", "pipe"],
    });
    daemon.stderr.on("data", (chunk) => {
      log = (log + chunk).slice(0, 900);
    });
    const started = once(daemon, "spawn");
    await started;
    const symbols = {};
    for (const name of [
      "append_gate_section",
      "answer_mirror_gate",
      "answer_request",
      "DecisionPresentationBlock",
      "planOf",
    ]) {
      let error;
      for (let i = 0; i < 60; i++) {
        signal?.throwIfAborted();
        if (daemon.exitCode !== null)
          throw Error("Private Gortex daemon exited " + daemon.exitCode + " " + log);
        try {
          const data = JSON.parse(
            await run(
              "gortex",
              "call",
              "search",
              "--arg",
              "operation=symbols",
              "--arg",
              "query=" + name,
            ),
          );
          const hit = data.results?.find(
            (r) => r.name === name && r.absolute_file_path?.startsWith(cwd + "/"),
          );
          if (hit) {
            symbols[name] = {
              file: hit.absolute_file_path.slice(cwd.length + 1),
              line: hit.start_line,
            };
            break;
          }
          error = JSON.stringify(data).slice(0, 250);
        } catch (e) {
          error = e.message;
        }
        await delay(200, undefined, { signal });
      }
      if (!symbols[name]) throw Error("Gortex missing " + name + ": " + error);
    }
    return { ael: "checked scoped bindings and lock", symbols };
  } finally {
    if (daemon?.pid && daemon.exitCode === null && daemon.signalCode === null) {
      const stopped = once(daemon, "exit");
      daemon.kill();
      const timer = setTimeout(() => daemon.kill("SIGKILL"), 2000);
      await stopped;
      clearTimeout(timer);
    }
    await rm(tmp, { recursive: true, force: true });
  }
}
