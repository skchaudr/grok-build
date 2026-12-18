// Plan comparison: what changed between two consecutive successful proposals, as presentation
// blocks a plan gate can prepend to the current plan. Pure: no I/O, inputs are never mutated.
//
// Slices are matched by their stable `id` only. The integrator preserves IDs across reorders, so a
// slice with the same id at a different position is a move, not a remove plus an add. Slices whose
// id is missing or shared are never matched by position or by task text: they are listed as
// ambiguous and left out of the comparison.

type Needs = { change: string; use: string; pattern: string | null };

/** The selectable plan's slice shape, extended with a stable id, agent, model and allowedTools. */
export type PlanSlice = {
  id: string;
  task?: string;
  files?: string[];
  needs?: Partial<Needs>;
  builder?: string;
  agent?: string;
  model?: string;
  allowedTools?: string[];
  commitMessage?: string;
  verifyCmd?: string;
};

export type Plan = { slices: PlanSlice[]; rationale: string; openQuestions: string[] };

// Structural copy of the server's DecisionPresentationBlock, kept local so this module is portable.
export type DecisionPresentationBlock =
  | { kind: "paragraph"; text: string }
  | { kind: "section"; title: string }
  | { kind: "bullets"; items: string[] }
  | { kind: "fields"; items: Array<{ label: string; value: string }> }
  | { kind: "preformatted"; text: string };

type Field = { label: string; value: string };

const TITLE = "Changes since the previous proposal";
const UNSET = "(unset)";
const HEADLINE_CHARS = 120;
const EXCERPT_CHARS = 160;
const EXCERPT_LEAD = 40;

/** 1-based positions of every slice per id, in plan order, plus the positions that carry no usable id. */
type PlanIndex = { positions: Map<string, number[]>; missing: number[] };

function idOf(slice: PlanSlice): string | null {
  const id = (slice as { id?: unknown } | null | undefined)?.id;
  return typeof id === "string" && id.trim() !== "" ? id.trim() : null;
}

function indexPlan(plan: Plan): PlanIndex {
  const positions = new Map<string, number[]>();
  const missing: number[] = [];
  plan.slices.forEach((slice, index) => {
    const id = idOf(slice);
    if (id === null) missing.push(index + 1);
    else positions.set(id, [...(positions.get(id) ?? []), index + 1]);
  });
  return { positions, missing };
}

function trimmed(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

/** Prose is compared with whitespace collapsed, so re-wrapping alone is not a change. */
function prose(value: unknown): string {
  return trimmed(value).replace(/\s+/g, " ");
}

function entries(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  return [...new Set(value.map(trimmed).filter((entry) => entry !== ""))];
}

function clip(text: string, start: number, length: number): string {
  const end = Math.min(text.length, start + length);
  return `${start > 0 ? "…" : ""}${text.slice(start, end)}${end < text.length ? "…" : ""}`;
}

function headline(slice: PlanSlice): string {
  const task = prose(slice.task);
  return task === "" ? "(no task text)" : clip(task, 0, HEADLINE_CHARS);
}

function scalarChange(label: string, before: unknown, after: unknown): Field[] {
  const from = trimmed(before);
  const to = trimmed(after);
  return from === to ? [] : [{ label, value: `${from || UNSET} → ${to || UNSET}` }];
}

/** Long text: both excerpts start just before the first difference, so the change is always in view. */
function proseChange(label: string, before: unknown, after: unknown): Field[] {
  const from = prose(before);
  const to = prose(after);
  if (from === to) return [];
  let shared = 0;
  while (shared < from.length && shared < to.length && from[shared] === to[shared]) shared++;
  const start = Math.max(0, shared - EXCERPT_LEAD);
  const show = (text: string) => (text === "" ? UNSET : `"${clip(text, start, EXCERPT_CHARS)}"`);
  return [{ label, value: `${show(from)} → ${show(to)}` }];
}

/** An omitted tool list is "not specified" and an empty one is "no tools": moving between them is a change. */
function permissionChange(before: unknown, after: unknown): Field[] {
  if (Array.isArray(before) && Array.isArray(after)) return setChange("permissions", before, after);
  if (!Array.isArray(before) && !Array.isArray(after)) return [];
  const show = (value: unknown) =>
    Array.isArray(value) ? entries(value).join(", ") || "(no tools)" : UNSET;
  return [{ label: "permissions", value: `${show(before)} → ${show(after)}` }];
}

/** Lists are compared as sets: reordering or repeating entries is not a change. */
function setChange(label: string, before: unknown, after: unknown): Field[] {
  const from = entries(before);
  const to = entries(after);
  const added = to.filter((entry) => !from.includes(entry));
  const removed = from.filter((entry) => !to.includes(entry));
  const parts: string[] = [];
  if (added.length > 0) parts.push(`added ${added.join(", ")}`);
  if (removed.length > 0) parts.push(`removed ${removed.join(", ")}`);
  return parts.length === 0 ? [] : [{ label, value: parts.join("; ") }];
}

function diffSlice(before: PlanSlice, after: PlanSlice): Field[] {
  return [
    ...proseChange("task", before.task, after.task),
    ...proseChange("needs.change", before.needs?.change, after.needs?.change),
    ...proseChange("needs.use", before.needs?.use, after.needs?.use),
    ...proseChange("needs.pattern", before.needs?.pattern, after.needs?.pattern),
    ...setChange("files", before.files, after.files),
    ...scalarChange("owner (agent)", before.agent, after.agent),
    ...scalarChange("owner (builder)", before.builder, after.builder),
    ...scalarChange("model", before.model, after.model),
    ...permissionChange(before.allowedTools, after.allowedTools),
    ...scalarChange("verification", before.verifyCmd, after.verifyCmd),
    ...proseChange("commit message", before.commitMessage, after.commitMessage),
  ];
}

/** Indexes of one longest increasing run of `ranks`: the slices that kept their relative order. */
function stableIndexes(ranks: number[]): Set<number> {
  const length = ranks.map(() => 1);
  const link = ranks.map(() => -1);
  let best = -1;
  ranks.forEach((rank, i) => {
    for (let j = 0; j < i; j++) {
      if (ranks[j] < rank && length[j] + 1 > length[i]) {
        length[i] = length[j] + 1;
        link[i] = j;
      }
    }
    if (best === -1 || length[i] > length[best]) best = i;
  });
  const stable = new Set<number>();
  for (let i = best; i !== -1; i = link[i]) stable.add(i);
  return stable;
}

function ambiguityNotes(label: string, index: PlanIndex): string[] {
  const notes = index.missing.map((position) => `${label}: slice ${position} has no id`);
  for (const [id, at] of index.positions) {
    if (at.length > 1) notes.push(`${label}: id "${id}" is shared by slices ${at.join(", ")}`);
  }
  return notes;
}

/**
 * Blocks describing how `current` differs from `previous`: added, removed, moved and changed slices.
 * `previous` is null for a first proposal, which is stated rather than shown as all additions.
 */
export function comparePlans(previous: Plan | null, current: Plan): DecisionPresentationBlock[] {
  const blocks: DecisionPresentationBlock[] = [{ kind: "section", title: TITLE }];
  if (previous === null) {
    blocks.push({
      kind: "paragraph",
      text: "First proposal: there is no earlier proposal to compare against.",
    });
    return blocks;
  }

  const before = indexPlan(previous);
  const after = indexPlan(current);
  // An id shared within either proposal cannot be matched in the other one either.
  const ambiguousIds = new Set<string>();
  for (const index of [before, after]) {
    for (const [id, at] of index.positions) if (at.length > 1) ambiguousIds.add(id);
  }
  const beforeIds = [...before.positions.keys()].filter((id) => !ambiguousIds.has(id));
  const afterIds = [...after.positions.keys()].filter((id) => !ambiguousIds.has(id));
  const beforeAt = (id: string) => before.positions.get(id)![0];
  const afterAt = (id: string) => after.positions.get(id)![0];

  const added = afterIds.filter((id) => !before.positions.has(id));
  const removed = beforeIds.filter((id) => !after.positions.has(id));
  const common = afterIds.filter((id) => before.positions.has(id));

  // A move is a change in order relative to the other surviving slices, so a slice that only
  // shifted because something was added or removed ahead of it is not reported.
  const previousOrder = beforeIds.filter((id) => after.positions.has(id));
  const stable = stableIndexes(common.map((id) => previousOrder.indexOf(id)));
  const moved = common.filter((_, index) => !stable.has(index));

  const changed = common
    .map((id) => ({
      id,
      fields: diffSlice(previous.slices[beforeAt(id) - 1], current.slices[afterAt(id) - 1]),
    }))
    .filter((change) => change.fields.length > 0);

  const ambiguous = [
    ...ambiguityNotes("previous proposal", before),
    ...ambiguityNotes("current proposal", after),
  ];

  const counts = [
    [added.length, "added"],
    [removed.length, "removed"],
    [moved.length, "moved"],
    [changed.length, "changed"],
  ] as const;
  const summary = counts.filter(([count]) => count > 0).map(([count, word]) => `${count} ${word}`);
  if (summary.length > 0) {
    blocks.push({ kind: "paragraph", text: `Slices: ${summary.join(", ")}.` });
  } else if (ambiguous.length > 0) {
    blocks.push({ kind: "paragraph", text: "No changes among the slices that could be matched." });
  } else {
    blocks.push({ kind: "paragraph", text: "No slice changes since the previous proposal." });
  }

  if (ambiguous.length > 0) {
    blocks.push({ kind: "section", title: "Ambiguous IDs (not compared)" });
    blocks.push({ kind: "bullets", items: ambiguous });
    blocks.push({
      kind: "paragraph",
      text: "Slices with a missing or shared id are not matched by position or task text. They are left out of this comparison in both proposals, so it may be incomplete.",
    });
  }
  if (added.length > 0) {
    blocks.push({ kind: "section", title: "Added" });
    blocks.push({
      kind: "bullets",
      items: added.map(
        (id) => `${id} (slice ${afterAt(id)}): ${headline(current.slices[afterAt(id) - 1])}`,
      ),
    });
  }
  if (removed.length > 0) {
    blocks.push({ kind: "section", title: "Removed" });
    blocks.push({
      kind: "bullets",
      items: removed.map(
        (id) => `${id} (was slice ${beforeAt(id)}): ${headline(previous.slices[beforeAt(id) - 1])}`,
      ),
    });
  }
  if (moved.length > 0) {
    blocks.push({ kind: "section", title: "Moved" });
    blocks.push({
      kind: "bullets",
      items: moved.map((id) => `${id}: slice ${beforeAt(id)} → slice ${afterAt(id)}`),
    });
  }
  if (changed.length > 0) {
    blocks.push({ kind: "section", title: "Changed" });
    for (const { id, fields } of changed) {
      blocks.push({ kind: "paragraph", text: `${id} (slice ${afterAt(id)})` });
      blocks.push({ kind: "fields", items: fields });
    }
  }
  return blocks;
}
