//! Guided PI Workflows design: builds an editable draft prompt that asks the main agent
//! to create, revise or duplicate a workflow in the project's `.pi/workflows` directory.
//!
//! Everything here is a pure function of its inputs: no file is read or written, nothing
//! is registered and no app state is touched. The integrator places the returned text in
//! the composer so the user can edit it before sending, and owns all I/O, including the
//! directory listing that feeds [`check_overwrite`].

use std::path::{Path, PathBuf};

/// Project-relative directory that holds workflow files.
pub const WORKFLOW_DIR: &str = ".pi/workflows";
/// Suffix every workflow file carries.
pub const WORKFLOW_SUFFIX: &str = ".workflow.ts";

const MAX_NAME_LEN: usize = 64;
const MAX_FIELD_CHARS: usize = 4000;
const MAX_PATH_CHARS: usize = 1024;
const UNSPECIFIED: &str = "(unspecified: propose a value and ask before assuming)";

/// What the draft asks the main agent to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesignMode {
    /// Create a workflow that does not exist yet.
    New,
    /// Change an existing workflow in place.
    Revise,
    /// Copy an existing workflow under a new name, then adapt it.
    Duplicate,
}

impl DesignMode {
    pub fn label(self) -> &'static str {
        match self {
            DesignMode::New => "new",
            DesignMode::Revise => "revise",
            DesignMode::Duplicate => "duplicate",
        }
    }
}

/// An editable workflow design. Empty optional fields render as an explicit
/// "unspecified" marker so the agent asks instead of guessing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowDraft {
    pub mode: DesignMode,
    pub name: String,
    pub source: Option<PathBuf>,
    pub intent: String,
    pub inputs: String,
    pub model_policy: String,
    pub tool_policy: String,
    pub outputs: String,
    pub review_gates: String,
}

impl WorkflowDraft {
    /// Validates the name, source and intent and infers the mode: no source is a new
    /// workflow, a source whose file name matches `name` is a revision, any other source
    /// is a duplication.
    pub fn new(name: &str, source: Option<&Path>, intent: &str) -> Result<Self, String> {
        let name = name.trim();
        validate_workflow_name(name)?;
        let intent = clean_field(intent);
        if intent.is_empty() {
            return Err("Describe what the workflow should do".to_string());
        }
        let mode = match source {
            None => DesignMode::New,
            Some(path) => {
                if source_workflow_name(path)? == name {
                    DesignMode::Revise
                } else {
                    DesignMode::Duplicate
                }
            }
        };
        Ok(Self {
            mode,
            name: name.to_string(),
            source: source.map(Path::to_path_buf),
            intent,
            inputs: String::new(),
            model_policy: String::new(),
            tool_policy: String::new(),
            outputs: String::new(),
            review_gates: String::new(),
        })
    }

    /// Project-relative file the workflow lives in.
    pub fn target_path(&self) -> PathBuf {
        workflow_relative_path(&self.name)
    }

    /// Renders the draft as the prompt for the main agent. Fields are re-validated
    /// because they are public and may have been edited since construction.
    pub fn prompt(&self) -> Result<String, String> {
        validate_workflow_name(&self.name)?;
        let intent = clean_field(&self.intent);
        if intent.is_empty() {
            return Err("Describe what the workflow should do".to_string());
        }
        let source = match (&self.source, self.mode) {
            (None, DesignMode::New) => None,
            (Some(_), DesignMode::New) => {
                return Err("A new workflow cannot have a source file".to_string());
            }
            (None, _) => {
                return Err(format!(
                    "A {} needs a source workflow file",
                    self.mode.label()
                ));
            }
            (Some(path), mode) => {
                let source_name = source_workflow_name(path)?;
                match mode {
                    DesignMode::Revise if source_name != self.name => {
                        return Err(format!(
                            "A revision keeps its name: the source is {source_name}, not {}",
                            self.name
                        ));
                    }
                    DesignMode::Duplicate if source_name == self.name => {
                        return Err(format!(
                            "A duplicate needs a new name: {} is the source's name",
                            self.name
                        ));
                    }
                    _ => {}
                }
                Some(path.display().to_string())
            }
        };
        let target = format!("{WORKFLOW_DIR}/{}{WORKFLOW_SUFFIX}", self.name);

        let mut out = String::new();
        match (self.mode, &source) {
            (DesignMode::Revise, Some(source)) => out.push_str(&format!(
                "Revise the PI workflow `{}` in {source}.\n",
                self.name
            )),
            (DesignMode::Duplicate, Some(source)) => out.push_str(&format!(
                "Duplicate the PI workflow in {source} as `{}` at {target}, then adapt it.\n",
                self.name
            )),
            _ => out.push_str(&format!(
                "Design a new PI workflow `{}` at {target}.\n",
                self.name
            )),
        }
        out.push_str(
            "This is a draft: edit any section below before sending. Sections marked \
             unspecified are open questions.\n",
        );

        push_section(&mut out, "Intent", &intent);
        push_section(&mut out, "Inputs", &self.inputs);
        push_section(&mut out, "Model policy", &self.model_policy);
        push_section(&mut out, "Tool policy", &self.tool_policy);
        push_section(&mut out, "Outputs", &self.outputs);
        push_section(&mut out, "Review gates", &self.review_gates);

        out.push_str("\n## Before writing anything\n");
        out.push_str(
            "- Do not create, edit or delete any file until I approve the design in this conversation.\n",
        );
        match self.mode {
            DesignMode::New => out.push_str(&format!(
                "- Check that {target} does not exist and that no workflow in {WORKFLOW_DIR} is \
                 already named `{}`. If either exists, stop and ask; never overwrite.\n",
                self.name
            )),
            DesignMode::Revise => out.push_str(
                "- Read the source file completely first. Change only what the intent requires \
                 and keep its `name`. If the file is missing, stop and tell me.\n",
            ),
            DesignMode::Duplicate => out.push_str(&format!(
                "- Read the source file completely first and leave it unchanged. Check that \
                 {target} does not exist and that no workflow in {WORKFLOW_DIR} is already named \
                 `{}`. If either exists, stop and ask; never overwrite.\n",
                self.name
            )),
        }
        out.push_str(&format!(
            "- Read one or two existing files in {WORKFLOW_DIR} and follow their conventions.\n"
        ));
        out.push_str(
            "- Ask me about every unspecified section that changes the design; do not guess.\n",
        );

        out.push_str("\n## What a valid workflow needs\n");
        out.push_str(&format!(
            "- One file, {target}, whose default export is `defineWorkflow({{ ... }})` imported \
             from `@osolmaz/pi-workflows`.\n"
        ));
        out.push_str(&format!(
            "- `name: \"{}\"`, unique among the project's workflows, plus a short `title`.\n",
            self.name
        ));
        out.push_str(
            "- `startAt` names an existing node. `maxSteps` covers the longest path, retries included.\n\
             - Every node is reachable through `edges`: `{ from, to }`, or \
             `{ from, switch: { on, cases } }` where each case names an existing node.\n\
             - Each `agent({ ... })` node sets an exact `allowedTools` list (use `[]` for no tools), \
             a `timeoutMs`, a focused `prompt` and an `expectedOutput`: a JSON shape, or \
             `assistantMessage()` when the visible reply is the output.\n\
             - `model` needs `agent`, `agent` needs `allowedTools`, and a node with `agent` cannot \
             use `assistantMessage()`.\n\
             - Node prompts say what to read, what to produce, what not to touch and what to \
             report when a step fails.\n",
        );

        out.push_str("\n## What to show me for review\n");
        out.push_str(
            "1. The node list: for each node its purpose, tools, model and expected output.\n\
             2. The edges, including every switch case and where each review gate sits.\n",
        );
        match self.mode {
            DesignMode::Revise => {
                out.push_str("3. The proposed change as a diff against the current file.\n");
            }
            DesignMode::Duplicate => {
                out.push_str("3. The complete proposed file and what differs from the source.\n")
            }
            DesignMode::New => out.push_str("3. The complete proposed file.\n"),
        }
        out.push_str("4. A check a computer can run that shows the workflow works.\n");
        out.push_str("Then wait for my approval before writing.\n");
        Ok(out)
    }
}

/// Builds the default draft prompt for the composer. `source` is the existing workflow
/// file to revise (same name) or duplicate (different name); `None` designs a new one.
pub fn design_prompt(name: &str, source: Option<&Path>, intent: &str) -> Result<String, String> {
    WorkflowDraft::new(name, source, intent)?.prompt()
}

/// Accepts lowercase kebab-case names only, so a name can never carry a path separator,
/// a dot segment, whitespace or shell syntax into a file path or the prompt.
pub fn validate_workflow_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Workflow name is empty".to_string());
    }
    if name.len() > MAX_NAME_LEN {
        return Err(format!(
            "Workflow name is longer than {MAX_NAME_LEN} characters"
        ));
    }
    if !name.starts_with(|ch: char| ch.is_ascii_lowercase()) {
        return Err("Workflow name must start with a lowercase letter".to_string());
    }
    if !name
        .chars()
        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
    {
        return Err(
            "Workflow name may contain only lowercase letters, digits and hyphens".to_string(),
        );
    }
    if name.ends_with('-') || name.contains("--") {
        return Err(
            "Workflow name cannot end with a hyphen or contain consecutive hyphens".to_string(),
        );
    }
    Ok(())
}

/// Project-relative path for a workflow name. Validate the name first.
pub fn workflow_relative_path(name: &str) -> PathBuf {
    Path::new(WORKFLOW_DIR).join(format!("{name}{WORKFLOW_SUFFIX}"))
}

/// Workflow name implied by a source file name (`step.workflow.ts` gives `step`).
/// Rejects paths that are not workflow files or that are unsafe to show in a prompt.
pub fn source_workflow_name(source: &Path) -> Result<String, String> {
    let text = source
        .to_str()
        .ok_or_else(|| "Source path is not valid UTF-8".to_string())?;
    if text.chars().count() > MAX_PATH_CHARS {
        return Err("Source path is too long".to_string());
    }
    if text.chars().any(|ch| ch.is_control() || ch == '`') {
        return Err("Source path contains unsafe characters".to_string());
    }
    let stem = source
        .file_name()
        .and_then(|file| file.to_str())
        .and_then(|file| file.strip_suffix(WORKFLOW_SUFFIX))
        .filter(|stem| !stem.is_empty())
        .ok_or_else(|| format!("Source must be a {WORKFLOW_SUFFIX} file"))?;
    Ok(stem.to_string())
}

/// Overwrite guard for the integrator, which supplies the workflow names it found on
/// disk. A new or duplicated workflow must not take an existing name; a revision must
/// target one that exists.
pub fn check_overwrite<S: AsRef<str>>(
    mode: DesignMode,
    name: &str,
    existing: &[S],
) -> Result<(), String> {
    let exists = existing.iter().any(|known| known.as_ref() == name);
    match (mode, exists) {
        (DesignMode::New | DesignMode::Duplicate, true) => Err(format!(
            "A workflow named {name} already exists; pick another name or revise it"
        )),
        (DesignMode::Revise, false) => Err(format!("No workflow named {name} to revise")),
        _ => Ok(()),
    }
}

fn push_section(out: &mut String, heading: &str, body: &str) {
    let body = clean_field(body);
    out.push_str("\n## ");
    out.push_str(heading);
    out.push('\n');
    out.push_str(if body.is_empty() { UNSPECIFIED } else { &body });
    out.push('\n');
}

/// Trims, drops control characters other than newline and tab, and bounds the length.
fn clean_field(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .filter(|ch| !ch.is_control() || *ch == '\n' || *ch == '\t')
        .collect();
    let trimmed = cleaned.trim();
    match trimmed.char_indices().nth(MAX_FIELD_CHARS) {
        Some((end, _)) => trimmed[..end].trim_end().to_string(),
        None => trimmed.to_string(),
    }
}
