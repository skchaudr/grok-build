// Independent modules. The integrator connects these to the existing ACPX pager.
const view = (id, title, name, start, objective, integration) => ({
  id,
  title,
  target: "crates/codegen/xai-grok-pager/src/views/" + name + ".rs",
  start,
  objective,
  integration:
    integration +
    " Use existing dependencies. No app state, network, registration, or tests. The integrator routes actions and owns I/O.",
});
export const workbench = [
  view(
    1,
    "Workflow library",
    "workflow_library",
    ["server", "discoverWorkflows"],
    "Discover launchable user workflows like PIW. Supply a searchable, navigable library of project and global entries. Respect shadowing, deterministic order and empty states. Do not execute workflow code.",
    "Rust. Export pub struct Entry { pub name:String, pub path:std::path::PathBuf, pub source:String } and pub fn discover(cwd:&std::path::Path, home:&std::path::Path)->Vec<Entry>. Add selection and filtering helpers. Read only directory entries.",
  ),
  view(
    2,
    "Workflow preview",
    "workflow_preview",
    ["server", "resolveWorkflowRef"],
    "Readable prelaunch preview from TypeScript source. Explain workflow purpose, start, steps, gates, agent/model, inputs and uncertainty when dynamic. Never execute untrusted code or fabricate a graph.",
    "Rust. pub fn preview(source:&str, width:usize)->Vec<String>. Caller supplies source text and handles re-exports. Keep output compact, unicode and narrow terminal safe.",
  ),
  view(
    3,
    "Configuration",
    "workflow_config",
    ["driver", "parse_flow_input"],
    "Interactive JSON input editor for workflow launches, with multiline paste, validation, review before explicit launch and cancel. Support task or brief entry and explicit agent/model/harness/allowedTools input fields where the workflow accepts them. Never claim overrides of fixed nodes.",
    "Rust. Expose public editor constructor, key(crossterm::event::KeyEvent), paste and render methods and explicit output for approved serde_json::Value or cancel. Integrator runs PIW with the validated input. No shell interpolation.",
  ),
  view(
    4,
    "Live Run",
    "workflow_live",
    ["pager", "RunSummary"],
    "Readable, focused live run view for a single PIW mirror run: progress, current node/attempt, waiting choice, chronological step status and failure, selected step detail. Handle narrow widths and long output. Views must use actual status.",
    "Rust. pub fn live_lines(run:&crate::acpx::bundle::Run, selected:usize, width:usize, theme:&crate::theme::Theme)->Vec<ratatui::text::Line<'static>>. Caller owns scrolling and follows this run ID.",
  ),
  view(
    8,
    "Agent navigation",
    "workflow_agent",
    ["pager", "SessionRef"],
    "Make an agent handoff for a selected workflow definition or run step with source identity, context and an editable user question. Give the operator a concise useful starting prompt, no raw transcripts, secrets or automatic sends.",
    "Rust. pub fn agent_prompt(workflow:&str, source:Option<&std::path::Path>, run:Option<&crate::acpx::bundle::Run>, step:Option<usize>, question:&str)->String. Also pub fn replay(run:&crate::acpx::bundle::Run, step:usize)->Option<crate::views::acpx_modal::ReplayRequest> for the matching worker session only. Integrator routes replay or inserts draft into existing agent composer.",
  ),
  view(
    9,
    "Workflow design",
    "workflow_design",
    ["server", "defineWorkflow"],
    "Guided workflow design: new, revise or duplicate a workflow as an editable draft for the main agent. Capture intent, inputs, model and tool policy, outputs and review gates. Produce a focused prompt for a valid PIW workflow in the project. Guard unsafe names and accidental overwrites. No automatic writes.",
    "Rust. Provide pub fn design_prompt(name:&str, source:Option<&std::path::Path>, intent:&str)->Result<String,String> plus useful draft helpers. Main agent gets draft via composer for review.",
  ),
  view(
    10,
    "Cross-view navigation",
    "workflow_navigation",
    ["pager", "ActiveView"],
    "Keep cursor position and return context across Library, Preview, Configure, Live Run, Agent and F4 Inspector. Provide a small bounded, typed return stack keyed by workflow name / run ID, preserving selection and avoiding duplicates. Esc goes back. Closing a view must never cancel execution.",
    "Rust. Export public Location type and Navigation with push, back, current. Integrator maps routes to pager overlays, modal and composer. Keep independent of AppView.",
  ),
];
