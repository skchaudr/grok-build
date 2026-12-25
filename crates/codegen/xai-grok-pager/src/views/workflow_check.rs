//! Save a workflow file atomically, then ask pi-workflows to check it.
//!
//! Disk and process only. The check runs on a worker thread so the pager
//! never blocks; poll it like `WorkbenchLaunch`.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::workflow_design::{WORKFLOW_DIR, WORKFLOW_SUFFIX, validate_workflow_name};
use super::workflow_library::workflow_file_stem;
use super::workflow_source;
use crate::piw::workbench_launch::{PiwCli, resolve_driver_cli};

const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
const WAIT_INTERVAL: Duration = Duration::from_millis(25);
const FAILED_PREFIX: &str = "Workflow check failed:";
const MAX_DETAIL_CHARS: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveOutcome {
    Checked { steps: usize, problems: Vec<String> },
    /// Written, but the check could not run.
    Unavailable(String),
}

/// One save in flight: the new text is on disk, the check runs in the background.
pub struct Save {
    path: PathBuf,
    previous: Option<Vec<u8>>,
    result_rx: mpsc::Receiver<SaveOutcome>,
    finished: bool,
}

impl Save {
    /// Writes atomically, then checks on a worker thread. Err: nothing was written.
    pub fn start(path: &Path, new_text: &str, cwd: &Path) -> Result<Self, String> {
        Self::start_with(path, new_text, cwd, resolve_driver_cli())
    }

    fn start_with(
        path: &Path,
        new_text: &str,
        cwd: &Path,
        cli: Result<PiwCli, String>,
    ) -> Result<Self, String> {
        let previous = match std::fs::read(path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                return Err(format!("could not read `{}`: {error}", path.display()));
            }
        };
        write_atomic(path, new_text.as_bytes())?;

        let (tx, result_rx) = mpsc::channel();
        let worker_tx = tx.clone();
        let worker_path = path.to_path_buf();
        let worker_cwd = cwd.to_path_buf();
        let spawn = thread::Builder::new()
            .name("piw-workflow-check".to_string())
            .spawn(move || {
                let outcome = match cli {
                    Ok(cli) => run_check(&cli, &worker_path, &worker_cwd),
                    Err(reason) => SaveOutcome::Unavailable(reason),
                };
                let _ = worker_tx.send(outcome);
            });
        if let Err(error) = spawn {
            let _ = tx.send(SaveOutcome::Unavailable(format!(
                "could not start the check thread: {error}"
            )));
        }

        Ok(Self {
            path: path.to_path_buf(),
            previous,
            result_rx,
            finished: false,
        })
    }

    /// `None` while the check runs; `Some` exactly once.
    pub fn poll(&mut self) -> Option<SaveOutcome> {
        if self.finished {
            return None;
        }
        match self.result_rx.try_recv() {
            Ok(outcome) => {
                self.finished = true;
                Some(outcome)
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.finished = true;
                Some(SaveOutcome::Unavailable(
                    "the check worker exited without a result".to_string(),
                ))
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }

    /// Puts the previous bytes back; removes the file if it did not exist before.
    pub fn revert(&self) -> Result<(), String> {
        match &self.previous {
            Some(bytes) => write_atomic(&self.path, bytes),
            None => match std::fs::remove_file(&self.path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(format!("could not remove `{}`: {error}", self.path.display())),
            },
        }
    }
}

/// The path a new workflow called `name` would be written to.
pub fn new_workflow_path(cwd: &Path, name: &str) -> Result<PathBuf, String> {
    let _ = validate_workflow_name(name).map_err(|error| error.to_string())?;
    let path = cwd
        .join(WORKFLOW_DIR)
        .join(format!("{name}{WORKFLOW_SUFFIX}"));
    if path.exists() {
        return Err(format!("a workflow named `{name}` already exists"));
    }
    Ok(path)
}

/// Copy the workflow file `source` under `name`, beside it and with the same suffix. The copy's
/// own `name:` follows when it was the file's name. Gives back the new path and its text.
pub fn copy_workflow(source: &Path, name: &str) -> Result<(PathBuf, String), String> {
    validate_workflow_name(name)?;
    let file = source.file_name().and_then(|file| file.to_str()).unwrap_or_default();
    let (old, suffix) = match workflow_file_stem(file) {
        Some(stem) => (stem, &file[stem.len()..]),
        None => ("", WORKFLOW_SUFFIX),
    };
    let path = source.with_file_name(format!("{name}{suffix}"));
    if path.exists() {
        return Err(format!("a workflow named `{name}` already exists"));
    }
    let text = std::fs::read_to_string(source)
        .map_err(|error| format!("could not read `{}`: {error}", source.display()))?;
    let text = workflow_source::rename_workflow(&text, old, name);
    write_atomic(&path, text.as_bytes())?;
    Ok((path, text))
}

/// Give the workflow file `source` the name `name`: the file under the new name is written
/// first, then the old one is removed.
pub fn rename_workflow_file(source: &Path, name: &str) -> Result<(PathBuf, String), String> {
    let (path, text) = copy_workflow(source, name)?;
    if let Err(error) = std::fs::remove_file(source) {
        let _ = std::fs::remove_file(&path);
        return Err(format!("could not remove `{}`: {error}", source.display()));
    }
    Ok((path, text))
}

/// Delete the workflow file `path`. Anything that is not a workflow file is refused.
pub fn delete_workflow_file(path: &Path) -> Result<(), String> {
    let file = path.file_name().and_then(|file| file.to_str()).unwrap_or_default();
    if workflow_file_stem(file).is_none() {
        return Err(format!("`{}` is not a workflow file", path.display()));
    }
    std::fs::remove_file(path)
        .map_err(|error| format!("could not delete `{}`: {error}", path.display()))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("could not create `{}`: {error}", parent.display()))?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| format!("`{}` has no file name", path.display()))?;
    let temp = parent.join(format!(".{file_name}.tmp-{}", std::process::id()));
    if let Err(error) = std::fs::write(&temp, bytes) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("could not write `{}`: {error}", temp.display()));
    }
    if let Err(error) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("could not replace `{}`: {error}", path.display()));
    }
    Ok(())
}

fn run_check(cli: &PiwCli, path: &Path, cwd: &Path) -> SaveOutcome {
    run_check_keeping(cli, path, cwd, &mut None)
}

/// As `run_check`, and leaves what the check printed in `printed`.
fn run_check_keeping(
    cli: &PiwCli,
    path: &Path,
    cwd: &Path,
    printed: &mut Option<String>,
) -> SaveOutcome {
    let mut command = Command::new(&cli.program);
    command
        .args(&cli.args)
        .arg("check")
        .arg(path)
        .arg("--cwd")
        .arg(cwd)
        .arg("--json")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .current_dir(cli.cwd.as_deref().unwrap_or(cwd));

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return SaveOutcome::Unavailable(format!(
                "could not run `{}`: {error}",
                cli.program.display()
            ));
        }
    };
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return SaveOutcome::Unavailable("the check output could not be read".to_string());
    };
    let stdout_reader = thread::spawn(move || read_all(stdout));
    let stderr_reader = thread::spawn(move || read_all(stderr));

    let deadline = Instant::now() + CHECK_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(WAIT_INTERVAL),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return SaveOutcome::Unavailable(format!(
                    "the check timed out after {} seconds",
                    CHECK_TIMEOUT.as_secs()
                ));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return SaveOutcome::Unavailable(format!("waiting for the check failed: {error}"));
            }
        }
    };
    let stdout = stdout_reader
        .join()
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    let stderr = stderr_reader
        .join()
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    let stdout = String::from_utf8_lossy(&stdout).into_owned();
    let outcome = interpret(&stdout, &String::from_utf8_lossy(&stderr), status.success());
    *printed = Some(stdout);
    outcome
}

fn read_all(mut reader: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn interpret(stdout: &str, stderr: &str, success: bool) -> SaveOutcome {
    if let Some(report) = parse_report(stdout) {
        let steps = report
            .get("nodeCount")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        let problems = report
            .get("findings")
            .and_then(Value::as_array)
            .map(|findings| findings.iter().filter_map(finding_problem).collect())
            .unwrap_or_default();
        return SaveOutcome::Checked { steps, problems };
    }

    let text = if stdout.trim().is_empty() {
        stderr.trim()
    } else {
        stdout.trim()
    };
    if success {
        return SaveOutcome::Unavailable("the check printed no report".to_string());
    }
    let reason = text.strip_prefix(FAILED_PREFIX).unwrap_or(text).trim();
    let reason: String = reason.chars().take(MAX_DETAIL_CHARS).collect();
    if reason.is_empty() {
        return SaveOutcome::Unavailable("the check failed without a message".to_string());
    }
    SaveOutcome::Checked {
        steps: 0,
        problems: vec![reason],
    }
}

/// What the check panel groups a workflow's report under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    Asks,
    Changes,
    Retries,
    StepError,
    Untested,
}

impl Topic {
    pub const ALL: [Topic; 5] = [
        Topic::Asks,
        Topic::Changes,
        Topic::Retries,
        Topic::StepError,
        Topic::Untested,
    ];

    pub fn heading(self) -> &'static str {
        match self {
            Topic::Asks => "Asks first",
            Topic::Changes => "Changes",
            Topic::Retries => "Retries",
            Topic::StepError => "On a step error",
            Topic::Untested => "Untested",
        }
    }
}

/// A check's report as the check panel shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CheckReport {
    pub steps: usize,
    /// The warnings and errors of the check, one sentence each.
    pub problems: Vec<String>,
    /// The answer under each topic, in plain sentences; a topic the report does not cover has
    /// none.
    pub facts: Vec<(Topic, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckState {
    Done(CheckReport),
    /// The check could not run.
    Unavailable(String),
}

/// One check of a workflow file, running on a worker thread. Nothing is written.
pub struct Check {
    result_rx: mpsc::Receiver<CheckState>,
    finished: bool,
}

impl Check {
    pub fn start(path: &Path, cwd: &Path) -> Self {
        let (tx, result_rx) = mpsc::channel();
        let worker_tx = tx.clone();
        let worker_path = path.to_path_buf();
        let worker_cwd = cwd.to_path_buf();
        let spawn = thread::Builder::new()
            .name("piw-workflow-report".to_string())
            .spawn(move || {
                let state = match resolve_driver_cli() {
                    Ok(cli) => {
                        let mut printed = None;
                        let outcome =
                            run_check_keeping(&cli, &worker_path, &worker_cwd, &mut printed);
                        check_state(outcome, printed.as_deref())
                    }
                    Err(reason) => CheckState::Unavailable(reason),
                };
                let _ = worker_tx.send(state);
            });
        if let Err(error) = spawn {
            let _ = tx.send(CheckState::Unavailable(format!(
                "could not start the check thread: {error}"
            )));
        }
        Self { result_rx, finished: false }
    }

    /// `None` while the check runs; `Some` exactly once.
    pub fn poll(&mut self) -> Option<CheckState> {
        if self.finished {
            return None;
        }
        match self.result_rx.try_recv() {
            Ok(state) => {
                self.finished = true;
                Some(state)
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.finished = true;
                Some(CheckState::Unavailable(
                    "the check worker exited without a result".to_string(),
                ))
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }
}

fn check_state(outcome: SaveOutcome, printed: Option<&str>) -> CheckState {
    match outcome {
        SaveOutcome::Unavailable(reason) => CheckState::Unavailable(reason),
        SaveOutcome::Checked { steps, problems } => {
            CheckState::Done(printed.and_then(parse_check_report).unwrap_or(CheckReport {
                steps,
                problems,
                facts: Vec::new(),
            }))
        }
    }
}

/// The report in what `pi-workflows check --json` printed, or None when it printed none.
pub fn parse_check_report(stdout: &str) -> Option<CheckReport> {
    parse_report(stdout).map(|report| read_report(&report))
}

/// Tools that let a step change files, in the spelling of either harness.
const EDIT_TOOLS: [&str; 8] =
    ["Edit", "edit", "Write", "write", "MultiEdit", "NotebookEdit", "Patch", "patch"];
/// Tools that run commands. With a limit, as in `Bash(rg:*)`, only the named command runs.
const SHELL_TOOLS: [&str; 6] = ["Bash", "bash", "Shell", "shell", "Execute", "execute"];
/// The longest a problem or an untested finding is shown at.
const PROBLEM_W: usize = 110;

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

/// A step's name, from the name itself or from an object that carries it.
fn node_name(value: &Value) -> Option<&str> {
    value
        .as_str()
        .or_else(|| value.get("nodeId").and_then(Value::as_str))
        .filter(|name| !name.is_empty())
}

/// The inspection that `pi-workflows check --json` prints, as answers: where the workflow asks
/// first, what it changes, its retries, what a step error does and what is untested. A part the
/// report does not carry gets no answer rather than a guess.
fn read_report(report: &Value) -> CheckReport {
    let mut out = CheckReport {
        steps: report.get("nodeCount").and_then(Value::as_u64).unwrap_or(0) as usize,
        ..CheckReport::default()
    };
    let mut untested = Vec::new();
    for finding in list(report, "findings") {
        let about =
            format!("{} {}", text(finding, "code"), text(finding, "message")).to_lowercase();
        if ["untested", "not tested", "no test"].iter().any(|word| about.contains(word)) {
            untested.push(first_sentence(&finding_text(finding), PROBLEM_W));
        } else if let Some(problem) = finding_problem(finding) {
            out.problems.push(first_sentence(&problem, PROBLEM_W));
        }
    }
    let probed = report
        .get("probe")
        .is_some_and(|probe| !probe.is_null() && probe != &Value::Bool(false));
    if !probed {
        untested.push("The check did not run the steps".to_string());
    } else if untested.is_empty() {
        untested.push("Nothing named by the check's probe".to_string());
    }
    let topics = [
        (Topic::Asks, asks(report)),
        (Topic::Changes, changes(report)),
        (Topic::Retries, retries(report)),
        (Topic::StepError, step_errors(report)),
        (Topic::Untested, untested),
    ];
    for (topic, lines) in topics {
        out.facts.extend(lines.into_iter().map(|line| (topic, line)));
    }
    out
}

/// Where the workflow waits for a person: the first gate on its earliest way to the end, then
/// the others.
fn asks(report: &Value) -> Vec<String> {
    let gates = list(report, "gates");
    let on_path = report
        .get("paths")
        .and_then(|paths| list(paths, "completionPaths").first())
        .and_then(|path| list(path, "gates").first())
        .and_then(node_name);
    let Some(first) = on_path.or_else(|| gates.first().and_then(node_name)) else {
        return if report.get("gates").is_some() {
            vec!["Never: no step waits for you".to_string()]
        } else {
            Vec::new()
        };
    };
    let choices = gates
        .iter()
        .find(|gate| text(gate, "nodeId") == first)
        .map(|gate| {
            list(gate, "choices").iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" / ")
        })
        .unwrap_or_default();
    let others: Vec<&str> =
        gates.iter().filter_map(node_name).filter(|name| *name != first).collect();
    let lead = if others.is_empty() { "Only at" } else { "First at" };
    let mut lines = vec![if choices.is_empty() {
        format!("{lead} {first}")
    } else {
        format!("{lead} {first}, where you pick {choices}")
    }];
    if !others.is_empty() {
        lines.push(format!("Then at {}", others.join(", ")));
    }
    lines
}

/// Which steps can change something: by their tools, and the steps that run code.
fn changes(report: &Value) -> Vec<String> {
    if report.get("agents").is_none() && report.get("effects").is_none() {
        return Vec::new();
    }
    let agents = list(report, "agents");
    let mut edits = Vec::new();
    let mut shell = Vec::new();
    let mut limited = Vec::new();
    let mut default = Vec::new();
    for agent in agents {
        let id = text(agent, "nodeId");
        let Some(tools) = agent.get("allowedTools").and_then(Value::as_array) else {
            default.push(id);
            continue;
        };
        let mut can_edit = false;
        let mut any_command = false;
        let mut commands = Vec::new();
        for tool in tools.iter().filter_map(Value::as_str) {
            let (base, limit) = match tool.split_once('(') {
                Some((base, rest)) => (base, Some(rest.trim_end_matches(')'))),
                None => (tool, None),
            };
            if EDIT_TOOLS.contains(&base) {
                can_edit = true;
            } else if SHELL_TOOLS.contains(&base) {
                match limit.and_then(|limit| limit.split(':').next()) {
                    Some(command) if !command.is_empty() => commands.push(command),
                    _ => any_command = true,
                }
            }
        }
        if can_edit {
            edits.push(id);
        }
        if any_command {
            shell.push(id);
        } else if !commands.is_empty() {
            limited.push(format!("{id} ({})", commands.join(", ")));
        }
    }
    let code: Vec<String> = list(report, "effects")
        .iter()
        .map(|effect| {
            let kind = [text(effect, "actionKind"), text(effect, "effectType")]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            let id = text(effect, "nodeId");
            if kind.is_empty() { id.to_string() } else { format!("{id} ({kind})") }
        })
        .collect();
    let mut lines = Vec::new();
    if !edits.is_empty() {
        lines.push(format!("Can edit files: {}", edits.join(", ")));
    }
    if !shell.is_empty() {
        lines.push(format!("Any shell command: {}", shell.join(", ")));
    }
    if !limited.is_empty() {
        lines.push(format!("Limited shell: {}", limited.join(", ")));
    }
    if !default.is_empty() {
        lines.push(format!("Default tools, may change files: {}", default.join(", ")));
    }
    if !code.is_empty() {
        lines.push(format!("Runs code: {}", code.join(", ")));
    }
    if lines.is_empty() {
        lines.push(if agents.is_empty() {
            "Nothing: no step has tools or runs code".to_string()
        } else {
            "Nothing: every step is read-only".to_string()
        });
    }
    lines
}

fn retries(report: &Value) -> Vec<String> {
    let Some(enforcement) = report.get("enforcement") else {
        return Vec::new();
    };
    let loops = list(enforcement, "retryLoops");
    if loops.is_empty() {
        return vec!["None: no step is run again".to_string()];
    }
    loops
        .iter()
        .map(|retry| {
            let nodes = list(retry, "nodes")
                .iter()
                .filter_map(node_name)
                .collect::<Vec<_>>()
                .join(" \u{2192} ");
            if retry.get("hasExit").and_then(Value::as_bool) == Some(false) {
                format!("{nodes} can run again, with no way out")
            } else {
                format!("{nodes} can run again")
            }
        })
        .collect()
}

/// What happens when a step fails: the steps with no route for their failure stop the run.
fn step_errors(report: &Value) -> Vec<String> {
    let steps: Vec<&Value> =
        list(report, "agents").iter().chain(list(report, "effects")).collect();
    if steps.is_empty() {
        return Vec::new();
    }
    let stop: Vec<&str> = steps
        .iter()
        .filter(|step| step.get("handlesFailure").and_then(Value::as_bool) == Some(false))
        .map(|step| text(step, "nodeId"))
        .collect();
    vec![match stop.len() {
        0 => "Every step routes its failure".to_string(),
        1 => format!("1 step stops the run on error: {}", stop[0]),
        n if n == steps.len() && n > 4 => format!("All {n} steps stop the run on error"),
        n => format!("{n} steps stop the run on error: {}", stop.join(", ")),
    }]
}

/// The first sentence of `text`; one longer than `max` is cut at a word, never inside one.
fn first_sentence(text: &str, max: usize) -> String {
    let sentence = text.split_once(". ").map_or(text, |(first, _)| first).trim_end_matches('.');
    if sentence.chars().count() <= max {
        return sentence.to_string();
    }
    let cut: String = sentence.chars().take(max).collect();
    let kept = cut.rfind(' ').map_or(cut.as_str(), |at| &cut[..at]);
    format!("{kept}\u{2026}")
}

/// `text` in lines of at most `width` columns, broken at words. A word longer than a line is
/// split.
pub fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for mut word in text.split_whitespace() {
        let mut len = word.chars().count();
        if used > 0 && used + 1 + len > width {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        while len > width {
            let at = word.char_indices().nth(width).map_or(word.len(), |(at, _)| at);
            lines.push(word[..at].to_string());
            word = &word[at..];
            len -= width;
        }
        if used > 0 {
            line.push(' ');
            used += 1;
        }
        line.push_str(word);
        used += len;
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

/// A finding in one line, whatever its severity.
fn finding_text(finding: &Value) -> String {
    let message = finding
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| finding.get("code").and_then(Value::as_str))
        .unwrap_or("finding");
    match finding
        .get("nodeId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    {
        Some(node) => format!("{node}: {message}"),
        None => message.to_string(),
    }
}

fn parse_report(stdout: &str) -> Option<Value> {
    let is_report = |value: &Value| {
        value.is_object() && (value.get("nodeCount").is_some() || value.get("findings").is_some())
    };
    if let Ok(value) = serde_json::from_str::<Value>(stdout.trim())
        && is_report(&value)
    {
        return Some(value);
    }
    stdout
        .lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
        .find(is_report)
}

fn finding_problem(finding: &Value) -> Option<String> {
    let severity = finding.get("severity").and_then(Value::as_str)?;
    if severity == "info" {
        return None;
    }
    let message = finding
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| finding.get("code").and_then(Value::as_str))
        .unwrap_or("problem");
    Some(
        match finding
            .get("nodeId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        {
            Some(node) => format!("{node}: {message}"),
            None => message.to_string(),
        },
    )
}

#[cfg(test)]
mod report_tests {
    use super::*;

    fn under(report: &CheckReport, topic: Topic) -> Vec<&str> {
        report
            .facts
            .iter()
            .filter(|(of, _)| *of == topic)
            .map(|(_, fact)| fact.as_str())
            .collect()
    }

    /// The shape of trace-deck-status: three read-only steps, no gate, no retry.
    const READ_ONLY: &str = r#"{"nodeCount":3,"edgeCount":2,
        "findings":[{"severity":"warn","code":"no-outcome-route","nodeId":"read_plan",
            "message":"Agent \"read_plan\" has no $result.outcome route. A failure stops the run without a recovery step."}],
        "gates":[],"effects":[],
        "agents":[
            {"nodeId":"read_plan","agent":"claude","allowedTools":["Read","Grep"],"handlesFailure":false},
            {"nodeId":"status","agent":"pi","allowedTools":["read"],"handlesFailure":false},
            {"nodeId":"report","agent":"claude","allowedTools":["Read","Glob"],"handlesFailure":false}
        ],
        "enforcement":{"retryLoops":[],"judges":[],"manualHardstops":[],"terminals":["report"]},
        "paths":{"completionPaths":[{"steps":[{"nodeId":"read_plan"}],"gates":[]}]}}"#;

    #[test]
    fn a_read_only_workflow_is_answered_in_sentences() {
        let report = parse_check_report(READ_ONLY).unwrap();
        assert_eq!(report.steps, 3);
        assert_eq!(under(&report, Topic::Asks), ["Never: no step waits for you"]);
        assert_eq!(under(&report, Topic::Changes), ["Nothing: every step is read-only"]);
        assert_eq!(under(&report, Topic::Retries), ["None: no step is run again"]);
        assert_eq!(
            under(&report, Topic::StepError),
            ["3 steps stop the run on error: read_plan, status, report"]
        );
        assert_eq!(under(&report, Topic::Untested), ["The check did not run the steps"]);
        // The warning is one whole sentence.
        assert_eq!(
            report.problems,
            ["read_plan: Agent \"read_plan\" has no $result.outcome route"]
        );
        let all = format!("{report:?}");
        for raw in ["handlesFailure", "gates:", "retryLoops", "not in the check"] {
            assert!(!all.contains(raw), "{raw} in {all}");
        }
    }

    #[test]
    fn gates_tools_code_and_retries_are_named_by_step() {
        let report = parse_check_report(
            r#"{"nodeCount":6,"findings":[
                {"severity":"info","code":"untested-node","nodeId":"land","message":"no test covers this step"}],
            "gates":[
                {"nodeId":"approve","kind":"humanDecision","choices":["yes","no"],"hasTimeout":false},
                {"nodeId":"decide","kind":"humanDecision","choices":["land","stop"],"hasTimeout":true}],
            "agents":[
                {"nodeId":"scout","allowedTools":["Read","Bash(rg:*)"],"handlesFailure":true},
                {"nodeId":"build","allowedTools":["read","edit","bash"],"handlesFailure":true},
                {"nodeId":"review","handlesFailure":true}],
            "effects":[{"nodeId":"land","actionKind":"shell","effectType":"push","handlesFailure":true}],
            "enforcement":{"retryLoops":[{"nodes":["build","review"],"hasExit":false}]},
            "paths":{"completionPaths":[{"steps":[],"gates":[{"nodeId":"decide"}]}]},
            "probe":{"ran":true}}"#,
        )
        .unwrap();
        // The first gate on the way to the end, not the first one listed.
        assert_eq!(
            under(&report, Topic::Asks),
            ["First at decide, where you pick land / stop", "Then at approve"]
        );
        assert_eq!(
            under(&report, Topic::Changes),
            [
                "Can edit files: build",
                "Any shell command: build",
                "Limited shell: scout (rg)",
                "Default tools, may change files: review",
                "Runs code: land (shell, push)",
            ]
        );
        assert_eq!(
            under(&report, Topic::Retries),
            ["build \u{2192} review can run again, with no way out"]
        );
        assert_eq!(under(&report, Topic::StepError), ["Every step routes its failure"]);
        assert_eq!(under(&report, Topic::Untested), ["land: no test covers this step"]);
        assert!(report.problems.is_empty());
    }

    #[test]
    fn a_report_with_only_counts_claims_nothing_it_was_not_told() {
        let report = parse_check_report(r#"{"nodeCount":2,"findings":[]}"#).unwrap();
        assert!(under(&report, Topic::Asks).is_empty());
        assert!(under(&report, Topic::Changes).is_empty());
        assert!(under(&report, Topic::Retries).is_empty());
        assert!(under(&report, Topic::StepError).is_empty());
    }

    #[test]
    fn long_text_breaks_at_words() {
        assert_eq!(wrap_words("one two three four", 9), ["one two", "three", "four"]);
        assert_eq!(wrap_words("abcdefghij kl", 4), ["abcd", "efgh", "ij", "kl"]);
        assert_eq!(wrap_words("", 10), [""]);
        assert_eq!(
            first_sentence("Human decision has no timeout edge. Add one.", 110),
            "Human decision has no timeout edge"
        );
        assert_eq!(first_sentence("alpha beta gamma delta", 12), "alpha beta\u{2026}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "grok-workflow-check-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A fake CLI: `sh <script>` where the script prints `body` and exits `code`.
    fn fake_cli(dir: &Path, body: &str, code: i32) -> PiwCli {
        let script = dir.join("fake-check.sh");
        std::fs::write(
            &script,
            format!("cat <<'FAKE_EOF'\n{body}\nFAKE_EOF\nexit {code}\n"),
        )
        .unwrap();
        PiwCli {
            program: PathBuf::from("sh"),
            args: vec![script.into_os_string()],
            cwd: None,
        }
    }

    fn finish(save: &mut Save) -> SaveOutcome {
        for _ in 0..500 {
            if let Some(outcome) = save.poll() {
                return outcome;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("the check did not finish");
    }

    fn workflow_file(dir: &Path, text: &str) -> PathBuf {
        let path = dir.join("demo.workflow.ts");
        std::fs::write(&path, text).unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn good_report_gives_checked_with_counts() {
        let dir = temp_dir();
        let path = workflow_file(&dir, "old");
        let cli = fake_cli(
            &dir,
            r#"{"nodeCount":14,"edgeCount":13,"findings":[{"severity":"info","code":"x","nodeId":"a","message":"fyi"}]}"#,
            0,
        );
        let mut save = Save::start_with(&path, "new", &dir, Ok(cli)).unwrap();
        assert_eq!(
            finish(&mut save),
            SaveOutcome::Checked {
                steps: 14,
                problems: vec![]
            }
        );
        assert!(save.poll().is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
    }

    #[cfg(unix)]
    #[test]
    fn report_with_problems_lists_them() {
        let dir = temp_dir();
        let path = workflow_file(&dir, "old");
        let cli = fake_cli(
            &dir,
            r#"{"nodeCount":3,"edgeCount":2,"findings":[{"severity":"blocker","code":"c","nodeId":"build","message":"no way out"},{"severity":"warning","code":"w","nodeId":"","message":"slow"},{"severity":"info","code":"i","nodeId":"a","message":"fyi"}]}"#,
            0,
        );
        let mut save = Save::start_with(&path, "new", &dir, Ok(cli)).unwrap();
        assert_eq!(
            finish(&mut save),
            SaveOutcome::Checked {
                steps: 3,
                problems: vec!["build: no way out".to_string(), "slow".to_string()]
            }
        );
    }

    #[test]
    fn missing_binary_is_unavailable() {
        let dir = temp_dir();
        let path = workflow_file(&dir, "old");
        let cli = PiwCli {
            program: dir.join("no-such-binary"),
            args: vec![],
            cwd: None,
        };
        let mut save = Save::start_with(&path, "new", &dir, Ok(cli)).unwrap();
        assert!(matches!(finish(&mut save), SaveOutcome::Unavailable(_)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
    }

    #[test]
    fn unresolved_cli_is_unavailable_with_its_reason() {
        let dir = temp_dir();
        let path = workflow_file(&dir, "old");
        let mut save = Save::start_with(&path, "new", &dir, Err("no package".to_string())).unwrap();
        assert_eq!(
            finish(&mut save),
            SaveOutcome::Unavailable("no package".to_string())
        );
    }

    #[cfg(unix)]
    #[test]
    fn failed_check_keeps_new_text_and_revert_restores_old_bytes() {
        let dir = temp_dir();
        let old = "export default {\r\n  // old \u{e9}\n}\n";
        let path = workflow_file(&dir, old);
        let cli = fake_cli(&dir, "Workflow check failed: cannot parse line 3", 1);
        let mut save = Save::start_with(&path, "broken", &dir, Ok(cli)).unwrap();
        assert_eq!(
            finish(&mut save),
            SaveOutcome::Checked {
                steps: 0,
                problems: vec!["cannot parse line 3".to_string()]
            }
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "broken");
        save.revert().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), old.as_bytes());
    }

    #[test]
    fn revert_removes_a_file_that_did_not_exist() {
        let dir = temp_dir();
        let path = dir.join(WORKFLOW_DIR).join("fresh.workflow.ts");
        let mut save = Save::start_with(&path, "new", &dir, Err("x".to_string())).unwrap();
        let _ = finish(&mut save);
        assert!(path.exists());
        save.revert().unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn new_workflow_path_refuses_an_existing_name() {
        let dir = temp_dir();
        let path = new_workflow_path(&dir, "fresh").unwrap();
        assert!(path.ends_with(format!("{WORKFLOW_DIR}/fresh{WORKFLOW_SUFFIX}")));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "x").unwrap();
        assert!(new_workflow_path(&dir, "fresh").is_err());
    }
}
