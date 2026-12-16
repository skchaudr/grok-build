import { resolve } from "node:path";
import { roots } from "./briefs.mjs";
import { query } from "./gortex.mjs";
import { sourceLines } from "./packets.mjs";

const [alias, mode, ...args] = process.argv.slice(2);
if (!Object.hasOwn(roots, alias))
  throw Error("Expected source alias: " + Object.keys(roots).join(", "));
if (mode === "lines") {
  const [file, first, last] = args;
  const lines = sourceLines({ [alias]: resolve(roots[alias]) }, alias, file);
  const start = Number(first),
    end = Number(last);
  if (
    !Number.isSafeInteger(start) ||
    !Number.isSafeInteger(end) ||
    start < 1 ||
    end < start ||
    start > lines.length
  )
    throw Error("Use lines <file> <first> <last>");
  console.log(
    lines
      .slice(start - 1, end)
      .map((s, i) => start + i + " " + s)
      .join("\n"),
  );
} else {
  const stop = new AbortController();
  for (const event of ["SIGTERM", "SIGINT"]) process.once(event, () => stop.abort());
  console.log(JSON.stringify(await query(roots[alias], mode, args, stop.signal), null, 2));
}
