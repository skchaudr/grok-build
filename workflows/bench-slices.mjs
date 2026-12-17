// The workflow bench as scout tasks: one slice, one scout run, one builder packet.
// Plan and quality bar: docs/workflow-bench-plan.md. Print one scout's input: node workflows/bench-slices.mjs ID
// `task` goes to the scout and then to the builder. `ask` and `look` become `hints`, which only the scout sees.
import { pathToFileURL } from "node:url";

const PAGER = "crates/codegen/xai-grok-pager/src/";

const rules = `Rules for every slice:
- Return one complete new file. The integrator registers modules, connects events and edits existing files.
- Import existing types. Do not copy them. Where a declaration below differs from the source excerpts, the excerpts win.
- No blocking file, process or network work while a frame is drawn. Screens take data in and return an outcome.
- Use the existing theme values. Add no colours.
- Each screen tells a first-time user what they can do next and where it leads. A file path is not a description. Empty, loading and error states say what to do.
- Screens work at 80x24 and use the room at 200x50. Cut long text with an ellipsis, never through a wide character.`;

const home = `Shared home types. Slice home-model owns them in ${PAGER}views/home_model.rs. Others import them.
pub enum HomePath { Run, Reuse, Design, Talk }
pub struct RunRow { pub dir: PathBuf, pub run_id: String, pub workflow: String, pub status: RunStatus, pub steps_done: usize, pub steps_total: usize, pub reruns: usize, pub failed: usize, pub last_step: Option<String>, pub outcomes: Vec<Outcome>, pub started_ms: Option<u64>, pub duration_ms: Option<u64> }
pub struct WaitingRow { pub dir: PathBuf, pub run_id: String, pub workflow: String, pub question: String, pub since_ms: Option<u64> }
pub struct WorkflowCard { pub name: String, pub path: PathBuf, pub source: &'static str, pub facts: Option<WorkflowFacts>, pub last: Option<RunRow>, pub usual_ms: Option<u64> }
pub struct AgentCard { pub choice: String, pub label: String, pub about: String }
pub struct HomeData { pub waiting: Vec<WaitingRow>, pub runs: Vec<RunRow>, pub workflows: Vec<WorkflowCard>, pub agents: Vec<AgentCard>, pub last_agent: Option<String>, pub loading: bool, pub error: Option<String> }
pub enum HomeOutcome { Unchanged, Changed, Choose(HomePath), RunWorkflow(PathBuf), CopyWorkflow(PathBuf), UseAsStage(PathBuf), OpenRun(PathBuf), AnswerRun(PathBuf), Talk(String), Back }
RunStatus and Outcome are the existing types in acpx/bundle.rs.`;

const facts = `Shared workflow facts. Slice workflow-facts owns them in ${PAGER}piw/workflow_facts.rs.
pub struct WorkflowFacts { pub purpose: Option<String>, pub stages: Vec<StageFact>, pub exits: Vec<String>, pub inputs: Vec<WorkflowInputKey>, pub refused: Option<String> }
pub struct StageFact { pub id: String, pub kind: String, pub agent: Option<String>, pub model: Option<String> }
WorkflowInputKey is the existing type in views/workflow_config.rs. refused holds the reason when Pi Workflows does not accept the file.`;

const draft = `Shared draft types. Slice draft-model owns them in ${PAGER}piw/bench_draft.rs. All derive Clone, Debug, PartialEq, Serialize and Deserialize.
pub struct BenchDraft { pub name: String, pub purpose: String, pub inputs: Vec<DraftInput>, pub stages: Vec<DraftStage>, pub start: Option<String>, pub copied_from: Option<PathBuf> }
pub struct DraftInput { pub name: String, pub required: bool, pub about: String }
pub struct DraftStage { pub id: String, pub job: String, pub work: StageWork, pub hands_on: String, pub limit_secs: Option<u32>, pub next: Vec<NextStep> }
pub enum StageWork { Agent { agent: String, model: String, tools: Vec<String> }, Script { command: String }, You { question: String, choices: Vec<String> }, Workflow { path: PathBuf, input: BTreeMap<String, String> } }
pub struct NextStep { pub when: Option<String>, pub to: NextTarget }
pub enum NextTarget { Stage(String), End(String) }
pub struct Missing { pub stage: Option<String>, pub what: String }
impl BenchDraft { pub fn missing(&self) -> Vec<Missing>; pub fn add_stage(&mut self, after: Option<&str>, stage: DraftStage) -> Result<(), String>; pub fn remove_stage(&mut self, id: &str); pub fn rename_stage(&mut self, id: &str, to: &str) -> Result<(), String>; pub fn connect(&mut self, from: &str, next: NextStep) -> Result<(), String> }
when is None for a plain next step, a choice for You, and an exit name for Workflow.`;

export const slices = [
  {
    id: "home-model", part: 1, target: PAGER + "views/home_model.rs", shared: [home, facts],
    task: `Turn run records into the rows of the home screen.
Public: the shared home types, pub fn run_row(summary: &RunSummary, run: Option<&Run>) -> RunRow, pub fn recent(rows: Vec<RunRow>) -> Vec<RunRow> (newest first), and pub fn cards(entries: &[Entry], facts: &HashMap<PathBuf, WorkflowFacts>, runs: &[RunRow]) -> Vec<WorkflowCard>.
A cancelled or failed run keeps that status and never reads as completed. outcomes has one entry for each run of a step, in order, so a step that ran three times has three. reruns counts the extra ones. usual_ms is the median duration of completed runs. When a run has no detail yet, use the summary and leave the unknown fields empty.`,
    ask: "Which fields of RunSummary, Run and Step give each column, and how does piw count steps, reruns and failures for the same table?",
    look: [PAGER + "acpx/bundle.rs", PAGER + "views/workflow_library.rs", "The run list of piw, the separate viewer, is in the piw root. Its commit 5756ac1 changed the run list on 2026-12-16."],
  },
  {
    id: "waiting", part: 1, target: PAGER + "piw/waiting.rs", shared: [home],
    task: `Collect every run that waits for the operator, across workflows, with no agent session open.
Public: pub struct WaitingFeed, with pub fn start(runs_base: Option<PathBuf>) -> Self, pub fn poll(&mut self) -> Option<Result<Vec<WaitingRow>, String>> that never blocks, and pub fn release(&mut self).
question is the text that the run asks, not the stage name. A run that was answered elsewhere or cancelled leaves the list. The oldest wait comes first. If the server is not running, return an error that says so.`,
    ask: "Where does the pager learn that a run waits for a person, and can it learn that for all runs before any session is open?",
    look: [PAGER + "piw/mirror.rs", PAGER + "piw/gate.rs", PAGER + "piw/mod.rs", PAGER + "views/acpx_modal.rs"],
  },
  {
    id: "workflow-facts", part: 1, target: PAGER + "piw/workflow_facts.rs", shared: [facts],
    task: `Say what a workflow is for, what its stages are and whether Pi Workflows accepts it.
Public: the shared facts types, pub fn purpose(source: &str) -> Option<String>, which reads a "// @workflow-purpose TEXT" line from the comments at the top of the file, pub fn parse_resolved(json: &str) -> Result<WorkflowFacts, String>, and pub struct FactsLoader with start(cwd: PathBuf, files: Vec<PathBuf>) and poll() -> Vec<(PathBuf, WorkflowFacts)> that never blocks.
Stages come in the order a run visits them, starting at the start stage. A loop must not change that order or repeat a stage. The loader runs a small number of resolver processes at once, stops a resolver that hangs, and keeps a result until the file changes. One bad file never hides the others.`,
    ask: "How does the pager find and call the Pi Workflows resolver, and which fields of its answer give stages, edges, start stage and exits?",
    look: [PAGER + "piw/workbench_launch.rs", PAGER + "views/workflow_inputs.rs", "evidence/workflow-blocks-2026-12-16/resolve.sh", "archive/workbench-stages-draft-2026-12-16.patch has an uncompiled piw/definition.rs. It orders stages wrongly when a workflow loops."],
  },
  {
    id: "home-screen", part: 1, target: PAGER + "views/home_screen.rs", shared: [home, facts],
    task: `Draw the screen that grok acpx opens on, and handle its keys.
Public: pub struct HomeScreen, with new(), set_data(&mut self, HomeData), handle_key(&mut self, &KeyEvent) -> HomeOutcome, handle_mouse(&mut self, &MouseEvent) -> HomeOutcome and render(&mut self, Rect, &mut Buffer, &Theme).
At the top it asks "What do you want to do?" with four numbered paths: run a workflow, reuse or edit one, design a new one, talk to an agent. Each has one line that says where it leads. Below that comes "Waiting for you" with each question, and then "Recent runs" with status, workflow, steps, the result of each step run, start time and duration. Up, Down, Tab and Shift+Tab move across all three areas. 1 to 4 choose a path. Enter acts on the selected row, and the footer says what Enter does there. New data must not move the selection to another item. With no runs yet, say how to start the first one. On a short terminal the paths and waiting runs stay visible and the run list gives up rows.`,
    ask: "What does the pager draw and which keys does it handle on the welcome screen, and what does the nearest list screen use for selection, scrolling, mouse and theme?",
    look: [PAGER + "views/workflow_workbench.rs", PAGER + "app/app_view.rs (ActiveView::Welcome)", PAGER + "views/welcome"],
  },
  {
    id: "workflow-chooser", part: 1, target: PAGER + "views/workflow_chooser.rs", shared: [home, facts],
    task: `Help the user pick a workflow, then ask what to do with it.
Public: pub enum ChooserGoal { Run, Reuse }, and pub struct WorkflowChooser with new(goal: ChooserGoal), set_cards(&mut self, Vec<WorkflowCard>), handle_key, handle_mouse and render with the same signatures as HomeScreen.
Each row shows the name, what the workflow is for, its stages as "plan > proposal > you decide", its last result and its usual duration. A missing purpose reads "No description yet". Typing filters by name and purpose. For Run, Enter returns RunWorkflow. For Reuse, Enter opens three choices with a line each: run it as it is, change a copy, use it as a stage in a new workflow. A workflow that Pi Workflows refuses stays in the list with the reason in plain words, and cannot be run. Esc goes back one step.`,
    ask: "How do the current library and preview screens filter, select and launch, and what can be reused as it is?",
    look: [PAGER + "views/workflow_library.rs", PAGER + "views/workflow_preview.rs", PAGER + "views/workflow_workbench.rs", PAGER + "views/workflow_config.rs"],
  },
  {
    id: "agent-start", part: 1, target: PAGER + "app/home_agents.rs", shared: [home],
    task: `Offer Grok, Claude and Grok Pi from the home screen of a plain "grok acpx".
Public: pub fn home_agents(choices: &[AgentChoice]) -> Vec<AgentCard>, and pub fn default_choices(configured: &[AgentChoice]) -> Vec<AgentChoice>, which gives the agents to start with when the user named only the workflow driver.
Labels are the names the user knows: "Grok", not "fork". The workflow driver is not an agent to talk to, so it is not in the list. An agent whose command is not installed is shown as unavailable with the reason and cannot be picked. Agents that the user configured stay, in their order.`,
    ask: "How can a plain grok acpx start with all the agents? Say whether the pager can do it alone, what the leader needs, and which part only the launcher outside this repository can do.",
    look: [PAGER + "app/agent_choice.rs", PAGER + "app/cli.rs (agent_choices, with_config_agent_choices)", PAGER + "app/event_loop.rs (ACPX_AGENT_NAME)", "The launcher is ~/.grok-hub/scripts/hub/gb. It is outside the roots. It turns several names into repeated --agent-choice NAME=CMD, the first is the default, and it starts a leader for them."],
  },
  {
    id: "agent-memory", part: 1, target: PAGER + "app/agent_memory.rs", shared: [home],
    task: `Remember the last agent the user picked, across launches.
Public: pub fn load() -> Option<String>, pub fn save(choice: &str) -> Result<(), String>, and pub fn preferred<'a>(agents: &'a [AgentCard], last: Option<&str>) -> Option<&'a AgentCard>.
Use the place and the method the pager already uses for small choices like this. A missing, damaged or unwritable file never stops the pager. A remembered agent that is no longer offered falls back to the first one offered. Two pagers that save at once must not damage the file.`,
    ask: "Where does the pager save small user choices between launches, and which helper writes them safely?",
    look: [PAGER + "app/agent_choice.rs", "Search for how the theme or another picker choice is saved."],
  },
  {
    id: "home-return", part: 1, target: PAGER + "app/home_route.rs", shared: [home],
    task: `Decide how the user gets from a conversation, a live run or a decision back to the home screen.
Public: pub enum HomeReturn { GoHome, CloseOverlay, LeaveToView }, pub struct ReturnContext with the facts the decision needs, pub fn on_back(context: &ReturnContext) -> HomeReturn, and pub fn hint(context: &ReturnContext) -> &'static str for the footer.
Going home never ends or cancels the conversation. The home screen can open it again. Esc first closes whatever is open on top, and must not take over a meaning that Esc already has in a conversation, such as stopping a reply. When Esc is taken, use a key that is free, and show it in the footer.`,
    ask: "What does Esc do today in each state of a conversation, what happens to a session when the view changes to Welcome, and how is that session opened again?",
    look: [PAGER + "app/app_view.rs (ActiveView)", PAGER + "app/dispatch/router.rs", PAGER + "actions/defaults.rs (OpenWorkflows)", PAGER + "views/workflow_navigation.rs"],
  },
  {
    id: "draft-model", part: 2, target: PAGER + "piw/bench_draft.rs", shared: [draft],
    task: `Hold a workflow while the user designs it, and say what is missing.
Public: the shared draft types and their methods.
missing() covers: no name, a name that is not valid, no purpose, no start stage, a stage with no job, an agent stage with no agent, model or limit, a script with no command, a question with no choices, a choice or an exit with no next step, a next step to a stage that does not exist, a stage that nothing reaches, and no way to reach an end. Each reads as an instruction, such as "Set a time limit for build". Going back to an earlier stage is allowed. Removing or renaming a stage updates every next step that names it.`,
    ask: "Which rules does Pi Workflows apply to names, stages, edges, limits and exits, so that a draft with nothing missing is also accepted?",
    look: ["In the piw root: src/workflows/schema.ts, src/workflows/types.ts and src/workflows/definition.ts.", PAGER + "views/workflow_design.rs (validate_workflow_name)"],
  },
  {
    id: "design-screen", part: 2, target: PAGER + "views/design_screen.rs", shared: [draft],
    task: `Let the user build a workflow stage by stage, with no file and no chat prompt.
Public: pub enum DesignOutcome { Unchanged, Changed, AddStage { after: Option<String> }, Save, Launch, Back }, and pub struct DesignScreen with new(draft: BenchDraft), draft(&self) -> &BenchDraft, insert(&mut self, after: Option<&str>, DraftStage) -> Result<(), String>, handle_key, handle_paste, handle_mouse and render.
A new draft first asks for a name and what the workflow is for. The left side shows the stages in order with their branches, such as "approve > build" and "revise > plan". The right side shows the selected stage as fields: what it does, who does it, what it can touch, its limit, what it hands on and what comes next. Enter edits a field in place. Fields with a known set of values offer them as choices. What is missing shows beside its stage and as a count at the top, and one key jumps to the next missing item. Launch stays closed while anything is missing and says why. Leaving with unsaved changes asks first. At 80 columns the two sides become two steps.`,
    ask: "Which text field, choice list and form code does the pager already have that this screen can use?",
    look: [PAGER + "views/workflow_config.rs", PAGER + "views/decision_editor.rs", PAGER + "views/workflow_workbench.rs"],
  },
  {
    id: "draft-writer", part: 3, target: PAGER + "piw/draft_writer.rs", shared: [draft],
    task: `Write a draft as a Pi Workflows file, and open that file as a draft again.
Public: pub fn write(draft: &BenchDraft) -> Result<String, String>, and pub fn read(source: &str) -> Result<BenchDraft, ReadError> with ReadError { NotADraft, ChangedByHand, Damaged(String) }.
The file has the purpose comment, the input comments, the stages, the edges, the exits and the limits, and Pi Workflows accepts it. It also carries the draft in one comment line, so it opens again exactly. read writes the draft out again and compares: if the rest of the file was changed by hand, it returns ChangedByHand and the file is left alone. User text with quotes, backticks, newlines, dollar signs or comment ends cannot break the file. Each kind of stage is covered, also an existing workflow used as a stage.`,
    ask: "What is the smallest accepted source for each kind of stage: an agent, a script, a question to the user with choices, and an included workflow with its exits?",
    look: [".pi/workflows/plan-review.workflow.ts", ".pi/workflows/build-part.workflow.ts", "In the piw root: docs/WORKFLOWS.md, docs/HUMAN_DECISIONS.md, docs/WORKFLOW_COMPOSITION.md and examples/workflows."],
  },
  {
    id: "save-launch", part: 3, target: PAGER + "piw/draft_save.rs", shared: [draft, facts],
    task: `Save a draft, check it with Pi Workflows and launch it from the same screen.
Public: pub enum SaveStep { Writing, Checking, Saved(PathBuf), Refused { reason: String, stage: Option<String> }, Failed(String) }, and pub struct DraftSave with start(cwd: PathBuf, draft: BenchDraft, replace: bool) and poll(&mut self) -> Option<SaveStep> that never blocks.
A new file never replaces another workflow unless replace is true. Check the file before it takes its final name, so a refused draft leaves the saved version as it was. A refusal names the stage when the reason does. After Saved, the integrator fills in the inputs with the existing form and launches with the existing launch code, and the live run opens.`,
    ask: "How does the pager launch a workflow file and follow the new run, and can the resolver check a file before it has its final name and place?",
    look: [PAGER + "piw/workbench_launch.rs", PAGER + "app/modals.rs (launch_piw)", PAGER + "views/workflow_workbench.rs (launch_piw, focus_run)", PAGER + "views/workflow_design.rs (check_overwrite)"],
  },
  {
    id: "joinable", part: 4, target: ".pi/workflows/plan-to-build.workflow.ts", shared: [],
    task: `Join two of Sab's workflows so that an approved plan goes straight into a build, with no copied IDs.
Return a new workflow plan-to-build. It takes a brief, includes plan-review, and passes the approved plan to build-part as task, done_when and hints. A cancelled plan ends the run and builds nothing. The result says what was planned, built and left open. Keep the statement that builds on the Mini are approved as an input of this workflow: it must never be filled in by the plan.
plan-review has no named exits yet. Say exactly which exits it needs and from which stages, for the integrator to add. Change nothing else in it. The old scouts, scout-slice and integrate-slices stay as they are.`,
    ask: "What does an approved plan contain, which inputs does build-part accept, and what is lost between the two?",
    look: [".pi/workflows/plan-review.workflow.ts", ".pi/workflows/build-part.workflow.ts", "workflows/build-part.mjs", "evidence/workflow-blocks-2026-12-16/FINDINGS.md"],
  },
  {
    id: "stage-picker", part: 4, target: PAGER + "views/stage_picker.rs", shared: [draft, home, facts],
    task: `Choose what to add to a draft: a new stage or a workflow that already exists.
Public: pub enum PickerOutcome { Unchanged, Changed, Add(DraftStage), Back }, and pub struct StagePicker with new(taken_ids: Vec<String>), set_cards(&mut self, Vec<WorkflowCard>), handle_key, handle_mouse and render.
It first offers an agent, a script, a question for you, and the saved workflows, each with a line that says when to use it. A workflow shows its purpose, the inputs it needs and its exits. Choosing one asks where each input comes from, and gives a stage with one open next step for each exit. A workflow with no named exits cannot be joined: show it, say that, and offer to change a copy. The included workflow's own agent, model, tools and limits cannot be changed from here, so offer "change a copy" for that and leave the original alone. Never give an ID that is taken.`,
    ask: "What does an included workflow need from its parent, and what can the parent read from it, for inputs and for each exit?",
    look: ["In the piw root: src/workflows/composition.ts, src/workflows/definition.ts and docs/WORKFLOW_COMPOSITION.md.", "evidence/workflow-blocks-2026-12-16/FINDINGS.md", PAGER + "views/workflow_config.rs"],
  },
  {
    id: "goal-draft", part: 5, target: ".pi/workflows/draft-workflow.workflow.ts", shared: [draft],
    task: `Turn a goal in plain words into a draft that opens in the design screen.
Return a new workflow draft-workflow. It takes goal, and optionally the list of saved workflows with their purpose, inputs and exits. One agent step returns a BenchDraft as JSON, in the form that serde gives the shared types. Its validate step refuses an unknown stage, an unknown saved workflow, a missing limit and a stage that nothing reaches, and tells the agent what to fix. It prefers saved workflows over new stages when they fit. It asks nothing, launches nothing and writes no workflow file. The result is the draft, with a short list of what it assumed, and the user changes it in the design screen.`,
    ask: "How does the pager read the final output of a finished run, so that the draft can open in the design screen?",
    look: [PAGER + "acpx/bundle.rs", PAGER + "piw/mirror.rs", ".pi/workflows/plan-review.workflow.ts"],
  },
];

/** The input of the `scout` workflow for one slice. */
export function scoutInput(id) {
  const slice = slices.find((s) => s.id === id);
  if (!slice) throw Error("Choose one of: " + slices.map((s) => s.id).join(", "));
  return {
    task: [slice.task, rules, ...slice.shared].join("\n\n"),
    target: slice.target,
    hints: [
      "Answer this question first, in notes, with the file and line of each fact: " + slice.ask,
      "Start here:\n" + slice.look.map((l) => "- " + l).join("\n"),
      "Findings from earlier work are in docs/workflow-bench-plan.md (the leads of part " +
        slice.part + ")" + (slice.part === 1 ? " and docs/workflow-bench-part-1.md (hints)" : "") + ". Do not find them again. Correct them when the code disagrees.",
      "Other slices are written at the same time against the same shared types. If the source makes a shared type wrong, say so in questions.",
    ].join("\n\n"),
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const id = process.argv[2];
  console.log(id ? JSON.stringify(scoutInput(id), null, 2) : slices.map((s) => `${s.part}  ${s.id.padEnd(17)} ${s.target}`).join("\n"));
}
