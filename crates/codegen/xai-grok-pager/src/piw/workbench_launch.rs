//! Launch PIW workflows from the workflow workbench and wait for their mirror.

use std::ffi::OsString;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::acpx::bundle;
use crate::piw::mirror::PiwMirror;
use crate::piw::{mirror, runtime};

const SERVER_START_TIMEOUT: Duration = Duration::from_secs(15);
const RUN_START_TIMEOUT: Duration = Duration::from_secs(120);
const MIRROR_TIMEOUT: Duration = Duration::from_secs(45);
const POLL_INTERVAL: Duration = Duration::from_millis(100);
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(240);
const PIWORKFLOWS_PACKAGE_NAME: &str = "@osolmaz/pi-workflows";

/// Starts one PIW workflow in the background and watches its exact mirror run.
/// Dropping this value releases its mirror watch; the PIW run keeps running.
pub(crate) struct WorkbenchLaunch {
    result_rx: mpsc::Receiver<Result<PathBuf, String>>,
    lease: Arc<Mutex<WatchLease>>,
    started_at: Instant,
    finished: bool,
}

impl WorkbenchLaunch {
    pub(crate) fn start(cwd: PathBuf, workflow: PathBuf, input_json: Option<String>) -> Self {
        let (result_tx, result_rx) = mpsc::channel();
        let lease = Arc::new(Mutex::new(WatchLease::default()));
        let worker_lease = Arc::clone(&lease);
        let worker_tx = result_tx.clone();

        let spawn = thread::Builder::new()
            .name("piw-workbench-launch".to_string())
            .spawn(move || {
                let result = launch_and_wait(cwd, workflow, input_json, &worker_lease);
                let _ = worker_tx.send(result);
            });

        if let Err(error) = spawn {
            let _ = result_tx.send(Err(format!("could not start PIW launch thread: {error}")));
        }

        Self {
            result_rx,
            lease,
            started_at: Instant::now(),
            finished: false,
        }
    }

    /// Pending while the CLI runs or the exact mirrored run is not loadable.
    pub(crate) fn poll(&mut self) -> Option<Result<PathBuf, String>> {
        if self.finished {
            return None;
        }
        match self.result_rx.try_recv() {
            Ok(result) => {
                self.finished = true;
                Some(result)
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.finished = true;
                Some(Err("PIW launch worker exited without a result".to_string()))
            }
            Err(mpsc::TryRecvError::Empty) if self.started_at.elapsed() >= LAUNCH_TIMEOUT => {
                self.finished = true;
                Some(Err(format!(
                    "PIW launch did not produce a mirrored run within {} seconds",
                    LAUNCH_TIMEOUT.as_secs()
                )))
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }
}

impl Drop for WorkbenchLaunch {
    fn drop(&mut self) {
        let mut lease = lock_unpoisoned(&self.lease);
        lease.release();
    }
}

#[derive(Default)]
struct WatchLease {
    dropped: bool,
    watched: Option<(Arc<PiwMirror>, String)>,
}

impl WatchLease {
    fn watch(&mut self, mirror: Arc<PiwMirror>, run_id: String) {
        mirror.want_run(&run_id);
        if self.dropped {
            mirror.release_run(&run_id);
        } else {
            self.watched = Some((mirror, run_id));
        }
    }

    fn release(&mut self) {
        self.dropped = true;
        if let Some((mirror, run_id)) = self.watched.take() {
            mirror.release_run(&run_id);
        }
    }
}

fn launch_and_wait(
    cwd: PathBuf,
    workflow: PathBuf,
    input_json: Option<String>,
    lease: &Arc<Mutex<WatchLease>>,
) -> Result<PathBuf, String> {
    let cli = resolve_driver_cli()?;

    // The package CLI ensures the singleton server is running before it
    // returns. Its server lock prevents a second runtime beside a live one.
    let server_start = cli.server_start();
    run_cli(
        &server_start,
        &cwd,
        SERVER_START_TIMEOUT,
        "starting the PIW server",
    )?;

    // Starting this after `server start` also covers the first workbench run
    // on a machine where the PIW server was previously absent.
    let mirror = runtime::ensure_mirror_started().ok_or_else(|| {
        let socket = crate::piw::client::PiwClient::default_socket_path()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "the default PIW socket".to_string());
        format!("PIW server started, but the mirror runtime could not connect to {socket}")
    })?;

    let input_json = input_json.unwrap_or_else(|| "{}".to_string());
    let run_start = cli.run_start(&workflow, &cwd, &input_json);
    let output = run_cli(
        &run_start,
        &cwd,
        RUN_START_TIMEOUT,
        "starting the PIW workflow",
    )?;
    let run_id = parse_run_id(&String::from_utf8_lossy(&output.stdout)).ok_or_else(|| {
        let detail = output_detail(&output);
        if detail.is_empty() {
            "PIW workflow start returned no JSON runId".to_string()
        } else {
            format!("PIW workflow start returned no JSON runId: {detail}")
        }
    })?;

    lock_unpoisoned(lease).watch(Arc::clone(&mirror), run_id.clone());
    wait_for_mirror(mirror.root(), &run_id)
}

fn wait_for_mirror(mirror_root: &Path, run_id: &str) -> Result<PathBuf, String> {
    let run_dir = mirror_root.join(mirror::folder_name(run_id));
    let deadline = Instant::now() + MIRROR_TIMEOUT;
    let mut last_problem: String;

    loop {
        match bundle::load_run(&run_dir) {
            Ok(run) if run.summary.run_id == run_id => return Ok(run_dir),
            Ok(run) => {
                last_problem = format!(
                    "the folder loaded as run `{}`, expected `{run_id}`",
                    run.summary.run_id
                );
            }
            Err(error) => last_problem = error.to_string(),
        }

        if Instant::now() >= deadline {
            return Err(format!(
                "PIW run `{run_id}` did not become loadable in its mirror folder `{}` within {} seconds: {last_problem}",
                run_dir.display(),
                MIRROR_TIMEOUT.as_secs()
            ));
        }
        thread::sleep(POLL_INTERVAL);
    }
}

fn run_cli(
    cli: &PiwCli,
    fallback_cwd: &Path,
    timeout: Duration,
    operation: &str,
) -> Result<Output, String> {
    let mut command = Command::new(&cli.program);
    command
        .args(&cli.args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .current_dir(cli.cwd.as_deref().unwrap_or(fallback_cwd));

    let mut child = command.spawn().map_err(|error| {
        format!(
            "could not run `{}` while {operation}: {error}",
            cli.display()
        )
    })?;
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    let stdout_reader = thread::spawn(move || read_all(stdout));
    let stderr_reader = thread::spawn(move || read_all(stderr));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{} timed out after {} seconds while {operation}",
                    cli.display(),
                    timeout.as_secs()
                ));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "waiting for `{}` failed while {operation}: {error}",
                    cli.display()
                ));
            }
        }
    };
    let output = Output {
        status,
        stdout: stdout_reader
            .join()
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default(),
        stderr: stderr_reader
            .join()
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default(),
    };
    if output.status.success() {
        return Ok(output);
    }

    let detail = output_detail(&output);
    let status = output.status;
    Err(if detail.is_empty() {
        format!("{} failed with {status} while {operation}", cli.display())
    } else {
        format!(
            "{} failed with {status} while {operation}: {detail}",
            cli.display()
        )
    })
}

fn read_all(mut reader: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn output_detail(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let detail = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    detail.chars().take(2_000).collect()
}

fn parse_run_id(stdout: &str) -> Option<String> {
    stdout.lines().find_map(|line| {
        serde_json::from_str::<Value>(line)
            .ok()?
            .get("runId")
            .and_then(Value::as_str)
            .filter(|run_id| !run_id.is_empty())
            .map(ToOwned::to_owned)
    })
}

#[derive(Clone, Debug)]
pub(crate) struct PiwCli {
    pub(crate) program: PathBuf,
    pub(crate) args: Vec<OsString>,
    pub(crate) cwd: Option<PathBuf>,
}

impl PiwCli {
    fn display(&self) -> String {
        let mut parts = vec![self.program.display().to_string()];
        parts.extend(
            self.args
                .iter()
                .take_while(|arg| *arg != "--input")
                .map(|arg| arg.to_string_lossy().into_owned()),
        );
        parts.join(" ")
    }

    fn server_start(&self) -> Self {
        let mut command = self.clone();
        command
            .args
            .extend([OsString::from("server"), OsString::from("start")]);
        command
    }

    fn run_start(&self, workflow: &Path, cwd: &Path, input_json: &str) -> Self {
        let mut command = self.clone();
        command.args.extend([
            OsString::from("start"),
            workflow.as_os_str().to_owned(),
            OsString::from("--cwd"),
            cwd.as_os_str().to_owned(),
            OsString::from("--input"),
            OsString::from(input_json),
            OsString::from("--json"),
        ]);
        command
    }
}

pub(crate) fn resolve_driver_cli() -> Result<PiwCli, String> {
    if let Some(cli) = std::env::var_os("GROK_PIWORKFLOWS_CLI").filter(|value| !value.is_empty()) {
        return Ok(PiwCli {
            program: PathBuf::from("node"),
            args: vec![cli],
            cwd: None,
        });
    }

    let agent_dir = pi_agent_dir().ok_or_else(|| {
        "cannot resolve the PIW package: neither PI_AGENT_DIR nor HOME is set".to_string()
    })?;
    let settings_path = agent_dir.join("settings.json");
    let settings = std::fs::read_to_string(&settings_path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let mut tried = Vec::new();

    if let Some(packages) = settings
        .as_ref()
        .and_then(|settings| settings.get("packages"))
        .and_then(Value::as_array)
    {
        for entry in packages {
            let Some(source) = entry_source(entry) else {
                continue;
            };
            let Some(package) = entry_candidate(&source, &agent_dir) else {
                continue;
            };
            tried.push(package.display().to_string());
            if is_piworkflows_package(&package) {
                return Ok(package_cli_entry(&package));
            }
        }
    }

    let tried = if tried.is_empty() {
        "no pi-workflows package entry was found".to_string()
    } else {
        format!("tried {}", tried.join(", "))
    };
    Err(format!(
        "No PIW package found in `{}` ({tried}); set GROK_PIWORKFLOWS_CLI to the package viewer CLI",
        settings_path.display()
    ))
}

fn pi_agent_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("PI_AGENT_DIR").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let home = std::env::var_os("HOME").filter(|value| !value.is_empty())?;
    Some(Path::new(&home).join(".pi").join("agent"))
}

fn entry_source(entry: &Value) -> Option<String> {
    match entry {
        Value::String(source) => Some(source.clone()),
        Value::Object(map) => map.get("source").and_then(Value::as_str).map(str::to_owned),
        _ => None,
    }
    .filter(|source| !source.is_empty())
}

fn entry_candidate(source: &str, agent_dir: &Path) -> Option<PathBuf> {
    if source == "npm:@osolmaz/pi-workflows" {
        return Some(
            agent_dir
                .join("npm")
                .join("node_modules")
                .join("@osolmaz")
                .join("pi-workflows"),
        );
    }
    if source.starts_with("npm:") {
        return None;
    }
    Some(PathBuf::from(source))
}

fn is_piworkflows_package(dir: &Path) -> bool {
    let package = std::fs::read_to_string(dir.join("package.json")).ok();
    package
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value.get("name").and_then(Value::as_str).map(str::to_owned))
        .is_some_and(|name| name == PIWORKFLOWS_PACKAGE_NAME)
}

fn package_cli_entry(package: &Path) -> PiwCli {
    let built = package.join("dist").join("viewer").join("cli.js");
    if built.is_file() {
        return PiwCli {
            program: PathBuf::from("node"),
            args: vec![built.into_os_string()],
            cwd: Some(package.to_path_buf()),
        };
    }
    PiwCli {
        program: PathBuf::from("node"),
        args: vec![
            OsString::from("--import"),
            OsString::from("tsx"),
            package
                .join("src")
                .join("viewer")
                .join("cli.ts")
                .into_os_string(),
        ],
        cwd: Some(package.to_path_buf()),
    }
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_start_uses_workflow_cwd_input_and_json_arguments() {
        let cli = PiwCli {
            program: PathBuf::from("node"),
            args: vec![OsString::from("/pkg/dist/viewer/cli.js")],
            cwd: Some(PathBuf::from("/pkg")),
        };
        let command = cli.run_start(
            Path::new("/flows/review.ts"),
            Path::new("/project"),
            r#"{"source":"workbench"}"#,
        );
        let args: Vec<String> = command
            .args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            vec![
                "/pkg/dist/viewer/cli.js",
                "start",
                "/flows/review.ts",
                "--cwd",
                "/project",
                "--input",
                r#"{"source":"workbench"}"#,
                "--json",
            ]
        );
        assert_eq!(command.cwd, Some(PathBuf::from("/pkg")));
    }

    #[test]
    fn parse_run_id_uses_json_output_and_ignores_empty_ids() {
        assert_eq!(
            parse_run_id("starting\n{\"runId\":\"wf-42\"}\n"),
            Some("wf-42".to_string())
        );
        assert_eq!(parse_run_id("{\"runId\":\"\"}\n"), None);
    }

    #[test]
    fn mirror_folder_is_derived_from_the_exact_returned_run_id() {
        let root = Path::new("/mirror");
        let run_id = "wf/42";
        assert_eq!(
            root.join(mirror::folder_name(run_id)),
            PathBuf::from("/mirror/piw-wf%2F42")
        );
        assert_eq!(
            mirror::run_id_of_folder(&root.join(mirror::folder_name(run_id))),
            Some(run_id.to_string())
        );
    }
}
