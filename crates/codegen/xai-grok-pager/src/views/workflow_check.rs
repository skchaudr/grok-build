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
    interpret(
        &String::from_utf8_lossy(&stdout),
        &String::from_utf8_lossy(&stderr),
        status.success(),
    )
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
