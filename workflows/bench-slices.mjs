// The five slices Sab agreed to, one scout run each. The text comes from docs/workflow-bench-plan.md and
// docs/workflow-bench-part-1.md, so the agreed steps are written in one place only.
// List them: node workflows/bench-slices.mjs. Print one scout's input: node workflows/bench-slices.mjs 1
// No slice names a target file or a type: the scout says where the code belongs.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const doc = (name) => readFileSync(new URL("../docs/" + name, import.meta.url), "utf8");
const sections = (text) =>
  Object.fromEntries(
    text
      .split(/^## /m)
      .slice(1)
      .map((s) => {
        const end = s.indexOf("\n");
        return [s.slice(0, end).trim(), s.slice(end).trim()];
      }),
  );

const plan = sections(doc("workflow-bench-plan.md"));
const first = sections(doc("workflow-bench-part-1.md"));

// What each scout answers first. Slice 1 has the four open questions in its own document.
const questions = {
  2: [
    "Which rules does Pi Workflows apply to names, stages, edges, limits and exits, so that the screen marks everything that would be refused?",
    "Which text fields, choice lists and forms does the pager already have that a design screen can use?",
    "Where is an unfinished design kept while the person works on it, and how do they get back to it?",
  ],
  3: [
    "What is the smallest source that Pi Workflows accepts for each kind of stage: an agent, a script, and a question to the person with choices?",
    "How can a saved workflow be opened in the design screen again, and what happens when its file was changed by hand?",
    "How does the pager launch a workflow file and follow the new run, and can the file be checked before it is saved?",
  ],
  4: [
    "Which exits does each current workflow need, and what does each one hand on that the next one can use?",
    "What does an included workflow need from its parent, and what can the parent read from it at each exit?",
    "How is a changed copy made and named, so that the original stays as it is?",
  ],
  5: [
    "Which agent can draft the stages from the home screen, and through which existing path does the pager call it?",
    "How does the draft come back, so that it opens in the design screen and not as text in a conversation?",
    "How does the agent learn which saved workflows exist and what each one is for?",
  ],
};

export const slices = Object.entries(plan).flatMap(([title, body]) => {
  const [, id, name] = title.match(/^(\d)\. (.+)$/) ?? [];
  if (!id) return [];
  const [steps, rest = ""] = body.split(/^Done when: /m);
  const end = rest.indexOf("\n");
  return [
    {
      id: Number(id),
      name,
      steps: steps.trim(),
      done: (end < 0 ? rest : rest.slice(0, end)).trim(),
      leads: end < 0 ? "" : rest.slice(end).trim(),
    },
  ];
});

/** The input of the `scout` workflow for one slice. */
export function scoutInput(id) {
  const slice = slices.find((s) => s.id === Number(id));
  if (!slice) throw Error("Choose one of: " + slices.map((s) => s.id).join(", "));
  const one = slice.id === 1;
  return {
    task: [
      `Part ${slice.id} of 5 of the workflow bench: ${slice.name}.`,
      one ? first.task : "",
      "Steps:\n" + slice.steps,
      "Done when: " + slice.done,
      one ? first.done_when : "",
      "Quality bar:\n" + plan["Quality bar for every part"],
    ]
      .filter(Boolean)
      .join("\n\n"),
    hints: [
      slice.leads,
      one
        ? first.hints
        : "Find these first:\n" + questions[slice.id].map((q, i) => `${i + 1}. ${q}`).join("\n"),
      "The other parts are in docs/workflow-bench-plan.md. The findings above are from earlier work: do not find them again, and correct them when the code disagrees.",
    ]
      .filter(Boolean)
      .join("\n\n"),
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const id = process.argv[2];
  console.log(
    id ? JSON.stringify(scoutInput(id), null, 2) : slices.map((s) => `${s.id}  ${s.name}`).join("\n"),
  );
}
