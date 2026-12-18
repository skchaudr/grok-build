import { after, test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { assemble, save, validate } from "../lib/packets.mjs";

const dir = fs.mkdtempSync(path.join(os.tmpdir(), "scouts-"));
const src = path.join(dir, "src");
const out = path.join(dir, "out");
const outside = path.join(dir, "outside");
fs.mkdirSync(src);
fs.mkdirSync(out);
fs.mkdirSync(outside);
after(() => fs.rmSync(dir, { recursive: true, force: true }));

const lines = Array.from({ length: 10 }, (_, i) => `line${i + 1} héllo 日本語 🚀`);
fs.writeFileSync(path.join(src, "a.ts"), lines.join("\n") + "\n");
fs.writeFileSync(path.join(src, "big.ts"), "x".repeat(46688) + "\n");
fs.writeFileSync(path.join(outside, "secret.ts"), "const secret = 1;\n");
fs.symlinkSync(path.join(outside, "secret.ts"), path.join(src, "link.ts"));

const roots = { src };
const slice = { id: 5, objective: "Map parsers", target: "parser", integration: "root merges" };
const reason = "parser entry points";
const pick = (from, to, file = "a.ts") => ({ root: "src", file, from, to });

test("validate normalizes picks and defaults gap to empty string", () => {
  const v = validate({ picks: [pick(1, 3)], reason });
  assert.deepEqual(v, { picks: [pick(1, 3)], reason, gap: "" });
  assert.equal(v.picks[0].file, "a.ts");
});

test("validate rejects missing reason, bad ranges, and empty picks without gap", () => {
  assert.throws(() => validate({ picks: [pick(1, 2)], gap: "" }));
  assert.throws(() => validate({ picks: [pick(3, 2)], reason }));
  assert.throws(() => validate({ picks: [pick(0, 2)], reason }));
  assert.throws(() => validate({ picks: [], reason }));
  assert.equal(validate({ picks: [], reason, gap: "missing context" }).gap, "missing context");
});

test("assemble returns body and summary with status assembled and byte count", () => {
  const { body, summary } = assemble(slice, validate({ picks: [pick(1, 2)], reason }), roots);
  assert.equal(summary.status, "assembled");
  assert.equal(summary.bytes, Buffer.byteLength(body));
  assert.ok(body.includes(lines[0]) && body.includes(lines[1]));
  assert.ok(!body.includes(lines[2]));
  assert.ok(!body.includes(reason));
});

test("assemble keeps unicode content intact", () => {
  const { body } = assemble(slice, validate({ picks: [pick(3, 3)], reason }), roots);
  assert.ok(body.includes(lines[2]));
});

test("assemble dedups overlapping ranges", () => {
  const { body } = assemble(slice, validate({ picks: [pick(1, 4), pick(3, 6)], reason }), roots);
  for (let i = 1; i <= 6; i++) assert.equal(body.split(lines[i - 1]).length - 1, 1);
  assert.ok(!body.includes(lines[6]));
});

test("assemble rejects a symlink that leaves its root", () => {
  const sel = validate({ picks: [{ root: "src", file: "link.ts", from: 1, to: 1 }], reason });
  assert.throws(() => assemble(slice, sel, roots));
});

test("assemble with no picks carries the gap and no reason", () => {
  const { body, summary } = assemble(
    slice,
    validate({ picks: [], reason, gap: "missing context" }),
    roots,
  );
  assert.ok(!body.includes("missing context"));
  assert.ok(!body.includes(reason));
  assert.equal(summary.status, "missing context");
});

test("assemble flags bodies over 46687 bytes for review size", () => {
  const sel = validate({ picks: [pick(1, 1, "big.ts")], reason });
  const packet = assemble(slice, sel, roots);
  assert.ok(Buffer.byteLength(packet.body) > 46687);
  assert.match(JSON.stringify(packet), /review size/);
});

test("save writes the per-run file idempotently and returns summary plus absolute path", () => {
  const packet = assemble(slice, validate({ picks: [pick(1, 1)], reason }), roots);
  const a = save(packet, "run-1", out);
  const b = save(packet, "run-1", out);
  assert.equal(a.packet, b.packet);
  assert.ok(path.isAbsolute(a.packet));
  for (const k of Object.keys(packet.summary)) assert.deepEqual(a[k], packet.summary[k]);
  assert.ok(fs.readFileSync(a.packet, "utf8").includes(lines[0]));
  assert.equal(fs.readFileSync(a.packet, "utf8"), fs.readFileSync(b.packet, "utf8"));
});

test("gaps with partial context remain visible and out-of-bounds picks fail", () => {
  const selection = { picks: [pick(1, 2)], reason, gap: "missing caller" };
  const { body, summary } = assemble(slice, selection, roots);
  assert.equal(summary.status, "missing context");
  assert.ok(!body.includes(selection.gap));
  assert.throws(
    () => assemble(slice, { ...selection, picks: [pick(9, 12)] }, roots),
    /out of range/,
  );
  assert.throws(() => validate({ ...selection, picks: [pick(1, 2, "../outside/secret.ts")] }));
});

test("only selected source drift fails assembly", () => {
  const since = Date.now();
  const edited = new Date(since + 10000);
  fs.utimesSync(path.join(src, "big.ts"), edited, edited);
  assemble(slice, { picks: [pick(1, 2)], reason }, roots, since);
  assert.throws(
    () => assemble(slice, { picks: [pick(1, 1, "big.ts")], reason }, roots, since),
    /changed/,
  );
});
