The three bench slices are written at the same time by builders who cannot see each other. These signatures are fixed. Write yours exactly; call the others exactly. The module path is `crate::views::<file name>`.

```rust
// views/workflow_source.rs: pure functions over the file's text, no I/O.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind { Agent, Code }            // Code: action, compute, shell, decision, include

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting { Model, Session, Tools, CallLimit, Prompt }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingValue {
    Unset,                                   // the key is absent
    Literal(String),                         // decoded text; a prompt that is one plain string or template
    Code(String),                            // the expression's source text, when code computes the value
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub id: String,
    pub kind: StepKind,
    pub model: SettingValue,                 // `const X = "lit"` used as `model: X` is Literal
    pub session: SettingValue,
    pub tools: Option<Vec<String>>,          // None: key absent, or not a plain list of strings
    pub call_limit: SettingValue,            // Literal holds the digits
    pub prompt: SettingValue,                // `() => "text"` with a plain string is Literal too
}

/// Steps in run order: follow edges from startAt, then the rest in file order.
pub fn read_steps(source: &str) -> Result<Vec<Step>, String>;
/// Text for Model, Session, CallLimit and Prompt; an empty value removes an optional key.
/// Refuses a Code value unless `overwrite_code`. Every byte outside the one value stays as it is.
/// Changing a model that comes from a shared const writes the literal on this step only.
pub fn set_setting(source: &str, step: &str, setting: Setting, value: &str, overwrite_code: bool) -> Result<String, String>;
pub fn set_tools(source: &str, step: &str, tools: &[String]) -> Result<String, String>;
/// Inserts an agent step after `after` (None: first) and joins the edges around it.
pub fn add_step(source: &str, after: Option<&str>, id: &str) -> Result<String, String>;
/// Removes the step. Joins its neighbours when it has one way in and one plain way out;
/// refuses with a reason when a switch or an include uses it.
pub fn remove_step(source: &str, id: &str) -> Result<String, String>;
pub fn empty_workflow(name: &str) -> String;

// views/workflow_check.rs: disk and process, no UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveOutcome {
    Checked { steps: usize, problems: Vec<String> },
    Unavailable(String),                     // written, but the check could not run
}
pub struct Save { /* private */ }
impl Save {
    /// Writes atomically, then checks on a worker thread. Err: nothing was written.
    pub fn start(path: &Path, new_text: &str, cwd: &Path) -> Result<Self, String>;
    pub fn poll(&mut self) -> Option<SaveOutcome>;       // Some once
    pub fn revert(&self) -> Result<(), String>;          // puts the previous bytes back
}
pub fn new_workflow_path(cwd: &Path, name: &str) -> Result<PathBuf, String>;

// views/workflow_bench.rs: the screen. Holds the text; never touches disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BenchOutcome { Unchanged, Changed, Save(String), Close, Run }
pub struct BenchState { /* private */ }
impl BenchState {
    pub fn new(name: String, source: String) -> Self;
    pub fn name(&self) -> &str;
    pub fn source(&self) -> &str;
    pub fn set_source(&mut self, source: String);        // after a revert
    pub fn set_notice(&mut self, notice: Option<String>);
    pub fn handle_key(&mut self, key: &crossterm::event::KeyEvent) -> BenchOutcome;
    pub fn handle_paste(&mut self, text: &str) -> BenchOutcome;
    pub fn shortcut_labels(&self) -> Vec<String>;        // drawn by the modal window's footer
    pub fn render(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme);
}
```

`pi-workflows check <file> --cwd <dir> --json` prints one JSON object on success, with `nodeCount`, `edgeCount` and `findings: [{ "severity": "info" | "warning" | "blocker", "code", "nodeId", "message" }]`. Info findings are not problems. A file that does not load prints `Workflow check failed: <reason>` as plain text and exits 1; that reason is the problem to show.
