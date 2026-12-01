//! `x.ai/git/worktree/create_from_worktree_sync` for acpx mode.
//!
//! The pager's welcome "New worktree" row (and `Ctrl+W`) asks the *agent* to create the worktree, then opens a
//! session rooted there. Grok's own agent answers that extension method; `grok-acpx-acp` did not, so the call
//! failed with "Method not found" and no session started. This answers it with the same workspace routine the Grok
//! agent uses (`xai_grok_workspace::worktree`), so the layout, naming and database entries are identical.
//!
//! acpx runs need a reproducible starting point, so the checkout is always clean: `HEAD` of the source, or the
//! requested `gitRef`. The source checkout's working tree and index are never read for content or modified.

use agent_client_protocol as acp;
use serde_json::{Value, json};
use xai_grok_workspace::worktree::{
    CreateWorktreeFromWorktreeRequest, WorktreeCopyMode, create_worktree_from_worktree_sync,
};

pub const CREATE_METHOD: &str = "x.ai/git/worktree/create_from_worktree_sync";

/// The `{"result": ..}` or `{"error": ..}` envelope the pager unwraps (`app/worktree_session.rs::ext_result`).
/// A failure travels as `error`, with the real message, rather than as a bare ACP error code.
pub async fn create_from_worktree_sync(params_json: &str) -> Value {
    match create(params_json).await {
        Ok(response) => json!({ "result": response }),
        Err(message) => json!({ "error": message }),
    }
}

async fn create(params_json: &str) -> Result<Value, String> {
    let mut request: CreateWorktreeFromWorktreeRequest = serde_json::from_str(params_json)
        .map_err(|e| format!("invalid worktree request: {e}"))?;
    request.copy_mode = WorktreeCopyMode::Clean;
    request
        .worktree_type
        .get_or_insert_with(|| xai_grok_shell::util::config::worktree_type().into());
    let created = create_worktree_from_worktree_sync(&request)
        .await
        .map_err(|e| e.to_string())?;
    serde_json::to_value(created).map_err(|e| format!("could not encode the worktree response: {e}"))
}

pub async fn ext_response(params_json: &str) -> Result<acp::ExtResponse, acp::Error> {
    let body = create_from_worktree_sync(params_json).await;
    let raw = serde_json::value::to_raw_value(&body)
        .map_err(|e| acp::Error::internal_error().data(e.to_string()))?;
    Ok(acp::ExtResponse::new(raw.into()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.email=t@example.com", "-c", "user.name=t", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git runs");
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// A disposable repo with one commit, a staged edit and an untracked file, plus an isolated `$GROK_HOME`.
    pub(crate) struct Fixture {
        pub _tmp: tempfile::TempDir,
        pub repo: PathBuf,
        pub head: String,
    }

    pub(crate) fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        // SAFETY: tests that touch the environment are `#[serial]`.
        unsafe { std::env::set_var("GROK_HOME", root.join("grok-home")) };
        let repo = root.join("repo");
        std::fs::create_dir_all(repo.join("flows")).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("tracked.txt"), "committed\n").unwrap();
        std::fs::write(repo.join("flows/demo.flow.ts"), "// committed flow\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "base"]);
        let head = git(&repo, &["rev-parse", "HEAD"]);
        std::fs::write(repo.join("tracked.txt"), "staged edit\n").unwrap();
        git(&repo, &["add", "tracked.txt"]);
        std::fs::write(repo.join("scratch.txt"), "untracked\n").unwrap();
        Fixture { _tmp: tmp, repo, head }
    }

    pub(crate) fn params(repo: &Path, extra: Value) -> String {
        let mut p = json!({
            "sourceWorktreePath": repo.to_string_lossy(),
            "newSessionId": "pager-test000001",
            "copyMode": "dirty",
            "worktreeType": "linked",
        });
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        p.to_string()
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn creates_a_clean_worktree_at_head_and_leaves_the_source_alone() {
        let fx = fixture();
        let before = git(&fx.repo, &["status", "--porcelain"]);

        let body = create_from_worktree_sync(&params(&fx.repo, json!({"label": "acpx-wt"}))).await;
        assert!(body.get("error").is_none(), "{body}");
        let result = &body["result"];
        let wt = PathBuf::from(result["worktreePath"].as_str().expect("worktreePath"));

        assert!(wt.join(".git").exists(), "not a worktree: {wt:?}");
        assert_ne!(wt.canonicalize().unwrap(), fx.repo, "worktree must not be the source checkout");
        assert_eq!(git(&wt, &["rev-parse", "HEAD"]), fx.head);
        // Clean means the committed content: no staged edit, no untracked file carried over.
        assert_eq!(git(&wt, &["status", "--porcelain"]), "");
        assert_eq!(std::fs::read_to_string(wt.join("tracked.txt")).unwrap(), "committed\n");
        assert!(!wt.join("scratch.txt").exists());
        // The source keeps its staged edit and untracked file, byte for byte.
        assert_eq!(git(&fx.repo, &["status", "--porcelain"]), before);
        assert_eq!(std::fs::read_to_string(fx.repo.join("tracked.txt")).unwrap(), "staged edit\n");
        assert_eq!(
            result["sourceGitRoot"].as_str().map(|p| PathBuf::from(p).canonicalize().unwrap()),
            Some(fx.repo.clone())
        );
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn a_git_ref_picks_the_starting_commit() {
        let fx = fixture();
        git(&fx.repo, &["commit", "-q", "--allow-empty", "-m", "later"]);
        let body =
            create_from_worktree_sync(&params(&fx.repo, json!({"gitRef": fx.head.clone()}))).await;
        assert!(body.get("error").is_none(), "{body}");
        let wt = PathBuf::from(body["result"]["worktreePath"].as_str().unwrap());
        assert_eq!(git(&wt, &["rev-parse", "HEAD"]), fx.head);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn a_failed_create_is_an_error_envelope_and_makes_no_worktree() {
        let fx = fixture();
        let not_a_repo = fx._tmp.path().join("plain-dir");
        std::fs::create_dir_all(&not_a_repo).unwrap();
        let body = create_from_worktree_sync(&params(&not_a_repo, json!({}))).await;
        let message = body["error"].as_str().unwrap_or_else(|| panic!("expected an error: {body}"));
        assert!(!message.is_empty());
        assert!(body.get("result").is_none());
        let bad = create_from_worktree_sync("{not json").await;
        assert!(bad["error"].as_str().unwrap().contains("invalid worktree request"), "{bad}");
        assert!(!fx._tmp.path().join("grok-home/worktrees").exists(), "a failed create left a worktree dir");
    }
}
