//! `J` jump, `x` stop, `s` steer and `S` interrupt, on the board, the follow deck and grok's trace view.
//! Who can act on a row and the commands come from `xai_grok_traces::control`; this runs them off the UI thread
//! and reports what happened on the status line (a toast in grok's view).
use std::sync::mpsc;
use std::time::{Duration, Instant};

use xai_grok_traces::control::{self, AcpxIndex, Act, Liveness, Owner, Plan};
use xai_grok_traces::live::LiveState;

use super::*;

/// How stale the acpx session records may get before a poll re-reads them (for the badges). A key re-reads them
/// when they are older than [`ACPX_KEY_TTL`], so an action never works from a stale record.
const ACPX_TTL: Duration = Duration::from_secs(30);
const ACPX_KEY_TTL: Duration = Duration::from_secs(1);
/// How long a first `x` stays armed.
const STOP_ARM: Duration = Duration::from_secs(3);

/// The steer line being typed.
pub(crate) struct Steer {
    pub row: SessionRow,
    pub text: String,
    /// `S` (or Tab in the line): stop the running turn first.
    pub interrupt: bool,
}

pub(crate) struct Control {
    acpx: AcpxIndex,
    acpx_at: Option<Instant>,
    /// The row a first `x` armed, and when; a second `x` on it within [`STOP_ARM`] stops it.
    armed_stop: Option<(String, Instant)>,
    pub(crate) steer: Option<Steer>,
    /// The last thing jump, stop or steer said, and when: grok's view shows only these, not the list's status.
    note: Option<(String, Instant)>,
    tx: mpsc::Sender<String>,
    rx: mpsc::Receiver<String>,
    /// Tests record the commands instead of running them.
    #[cfg(test)]
    pub(crate) ran: Vec<Vec<Vec<String>>>,
}

impl Default for Control {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Control {
            acpx: AcpxIndex::default(),
            acpx_at: None,
            armed_stop: None,
            steer: None,
            note: None,
            tx,
            rx,
            #[cfg(test)]
            ran: Vec::new(),
        }
    }
}

impl Control {
    fn refresh_acpx(&mut self, ttl: Duration) {
        if self.acpx_at.is_some_and(|at| at.elapsed() < ttl) || cfg!(test) {
            return;
        }
        self.acpx = AcpxIndex::default_dir().map(|d| AcpxIndex::load(&d)).unwrap_or_default();
        self.acpx_at = Some(Instant::now());
    }

    #[cfg(test)]
    pub(crate) fn set_acpx_for_test(&mut self, acpx: AcpxIndex) {
        self.acpx = acpx;
        self.acpx_at = Some(Instant::now() + Duration::from_secs(3600));
    }
}

fn act_word(act: &Act) -> &'static str {
    match act {
        Act::Jump => "jumped to",
        Act::Stop => "stopped",
        Act::Steer(_) => "sent to",
        Act::Interrupt(_) => "interrupted",
    }
}

impl TracesModalState {
    /// Who can act on `row`, for a top-level session that is open in acpx, running, or recently written.
    pub(crate) fn owner(&self, row: &SessionRow) -> Option<Owner> {
        if row.parent_id.is_some() {
            return None;
        }
        let owner = control::owner_of(row, &self.ctl.acpx);
        let shown = matches!(owner, Owner::Acpx(_)) || row.status == Status::Active || self.running(row);
        shown.then_some(owner)
    }

    /// Whether `row`'s harness is alive: by its pid on this machine, by its machine's live list elsewhere.
    pub(crate) fn running(&self, row: &SessionRow) -> bool {
        match &row.host {
            None => control::harness_running(row),
            Some(host) => self.remote_live.values().any(|rl| rl.rows.iter().any(|r| r.session_id == row.id && r.host.as_deref() == Some(host))),
        }
    }

    /// The live list's row for `id`, local or remote.
    fn live_row(&self, id: &str) -> Option<&LiveRow> {
        self.live_rows.iter().chain(self.remote_live.values().flat_map(|rl| rl.rows.iter())).find(|r| r.session_id == id)
    }

    /// What acting on `row` needs to know about its harness. Headless is read from the process here only.
    fn liveness(&self, row: &SessionRow) -> Liveness {
        let running = self.running(row);
        Liveness {
            running,
            headless: running && row.host.is_none() && control::harness_headless(row),
            waiting: self.live_row(&row.id).is_some_and(|r| r.state == LiveState::Waiting),
        }
    }

    /// The row as the list has it now (status changes under a followed or viewed row).
    pub(crate) fn fresh(&self, row: SessionRow) -> SessionRow {
        let found = self.shown_roots.iter().chain(self.shown_children.values().flatten()).find(|r| r.id == row.id);
        found.cloned().unwrap_or(row)
    }

    /// `J`, `x`, `s` and (when `interrupt_key`) `S` on `row`. `None`: not one of those keys.
    pub(crate) fn control_key(&mut self, row: Option<SessionRow>, key: &KeyEvent, interrupt_key: bool) -> Option<InputOutcome> {
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return None;
        }
        let code = key.code;
        if !matches!(code, KeyCode::Char('J' | 'x' | 's')) && !(interrupt_key && code == KeyCode::Char('S')) {
            return None;
        }
        let Some(row) = row else { return Some(InputOutcome::Unchanged) };
        let row = self.fresh(row);
        self.ctl.refresh_acpx(ACPX_KEY_TTL);
        let armed = self.ctl.armed_stop.take().is_some_and(|(id, at)| id == row.id && at.elapsed() < STOP_ARM);
        Some(match code {
            KeyCode::Char('J') => self.act(&row, Act::Jump),
            // A held key repeats: only a fresh press arms or fires.
            KeyCode::Char('x') if key.kind == KeyEventKind::Repeat => InputOutcome::Unchanged,
            KeyCode::Char('x') if armed => self.act(&row, Act::Stop),
            KeyCode::Char('x') => match self.check(&row, &Act::Stop) {
                Err(why) => self.say(why),
                Ok(_) => {
                    self.ctl.armed_stop = Some((row.id.clone(), Instant::now()));
                    self.say(format!("x again stops {}'s running turn", clean_name(&row)))
                }
            },
            _ => match self.check(&row, &Act::Steer(String::new())) {
                Err(why) => self.say(why),
                Ok(_) => {
                    self.ctl.steer = Some(Steer { row, text: String::new(), interrupt: code == KeyCode::Char('S') });
                    InputOutcome::Changed
                }
            },
        })
    }

    /// Any key but `x` disarms a first `x`.
    pub(super) fn disarm_stop(&mut self, key: &KeyEvent) {
        if key.code != KeyCode::Char('x') {
            self.ctl.armed_stop = None;
        }
    }

    /// Whether `act` can be done on `row`, without running anything.
    fn check(&self, row: &SessionRow, act: &Act) -> Result<Plan, String> {
        let owner = self.owner(row).ok_or_else(|| {
            if row.parent_id.is_some() { "a subagent: act on the session that started it" } else { "the session is not running" }.to_string()
        })?;
        let target = match &row.host {
            Some(_) => Some(self.target_for(row).ok_or("no ssh target for its machine")?),
            None => None,
        };
        control::plan(&owner, act, self.liveness(row), target.as_deref())
    }

    fn act(&mut self, row: &SessionRow, act: Act) -> InputOutcome {
        match self.check(row, &act) {
            Err(why) => self.say(why),
            Ok(Plan::Copy(text)) => {
                // The copy's own result is said by the clipboard path; this names what it was for.
                self.ctl.note = Some((format!("{}: run it there", text.split(':').next().unwrap_or("on its machine")), Instant::now()));
                self.copy_note = Some(text.clone());
                InputOutcome::Action(Action::TracesCopy { text })
            }
            #[cfg(test)]
            Ok(Plan::Run(cmds)) => {
                self.ctl.ran.push(cmds);
                InputOutcome::Changed
            }
            #[cfg(not(test))]
            Ok(Plan::Run(cmds)) => {
                let done = format!("{} {}", act_word(&act), clean_name(row));
                let tx = self.ctl.tx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(match control::run(&cmds) {
                        Ok(control::Ran::Done) => done,
                        Ok(control::Ran::StillRunning) => format!("{done} (still running: its result was not waited for)"),
                        Err(e) => e,
                    });
                });
                InputOutcome::Changed
            }
        }
    }

    fn say(&mut self, msg: impl Into<String>) -> InputOutcome {
        let msg = msg.into();
        self.set_status(msg.clone());
        self.ctl.note = Some((msg, Instant::now()));
        InputOutcome::Changed
    }

    /// Keys while the steer line is open: Enter sends, Tab flips queue/interrupt, Esc drops it.
    pub(crate) fn steer_key(&mut self, key: &KeyEvent) -> InputOutcome {
        let Some(steer) = self.ctl.steer.as_mut() else { return InputOutcome::Unchanged };
        match key.code {
            KeyCode::Esc => self.ctl.steer = None,
            KeyCode::Tab | KeyCode::BackTab => steer.interrupt = !steer.interrupt,
            KeyCode::Enter => {
                let steer = self.ctl.steer.take().expect("steer");
                let text = steer.text.trim().to_string();
                if text.is_empty() {
                    return InputOutcome::Changed;
                }
                let act = if steer.interrupt { Act::Interrupt(text) } else { Act::Steer(text) };
                let row = self.fresh(steer.row);
                return self.act(&row, act);
            }
            _ if edit_line(&mut steer.text, key) => {}
            _ => return InputOutcome::Unchanged,
        }
        InputOutcome::Changed
    }

    /// Steer from the F3 panel's input: queued after the running turn.
    pub(crate) fn steer_text(&mut self, row: SessionRow, text: String) -> InputOutcome {
        let row = self.fresh(row);
        self.ctl.refresh_acpx(ACPX_KEY_TTL);
        self.act(&row, Act::Steer(text))
    }

    /// A paste while the steer line is open goes into it, newlines as spaces. False when no line is open.
    pub(crate) fn steer_paste(&mut self, text: &str) -> bool {
        let Some(steer) = self.ctl.steer.as_mut() else { return false };
        steer.text.push_str(&text.replace(['\r', '\n'], " "));
        true
    }

    /// Why steering `row` cannot work, when it cannot.
    pub(crate) fn steer_block(&self, row: &SessionRow) -> Option<String> {
        self.check(&self.fresh(row.clone()), &Act::Steer(String::new())).err()
    }

    /// The subagents the list holds for `id`.
    pub(crate) fn children_of(&self, id: &str) -> Vec<SessionRow> {
        self.shown_children.get(id).cloned().unwrap_or_default()
    }

    #[cfg(test)]
    pub(crate) fn ran_for_test(&self) -> &[Vec<Vec<String>>] {
        &self.ctl.ran
    }

    pub(crate) fn steering(&self) -> bool {
        self.ctl.steer.is_some()
    }

    /// The steer line as drawn: `steer <name> (queued · Tab interrupts): text▏`.
    pub(crate) fn steer_line(&self) -> Option<String> {
        let s = self.ctl.steer.as_ref()?;
        let how = if s.interrupt { "stops its turn first · Tab queues" } else { "after its turn · Tab interrupts" };
        Some(format!("steer {} ({how}): {}▏", clean_name(&s.row), s.text))
    }

    /// What the status row shows: the steer line while typed, else the status.
    pub(crate) fn status_line(&self) -> Option<String> {
        self.steer_line().or_else(|| self.status.clone())
    }

    /// The steer line while typed, else the last control note: what grok's view shows above its strip.
    pub(crate) fn control_line(&self) -> Option<String> {
        self.steer_line().or_else(|| self.ctl.note.as_ref().map(|(m, _)| m.clone()))
    }

    /// Takes results of finished commands (the last one is said) and expires the note. True when either changed.
    /// Re-reads acpx records when stale.
    pub(crate) fn poll_control(&mut self) -> bool {
        self.ctl.refresh_acpx(ACPX_TTL);
        let expired = self.ctl.note.as_ref().is_some_and(|(_, at)| at.elapsed() >= STATUS_TTL);
        if expired {
            self.ctl.note = None;
        }
        match self.ctl.rx.try_iter().last() {
            Some(last) => {
                self.say(last);
                true
            }
            None => expired,
        }
    }

    /// The board's badge for a running top-level row: `acpx`, `rex`, `tmux`, `herdr` or `read-only`.
    pub(super) fn owner_badge(&self, row: &SessionRow) -> Option<&'static str> {
        self.owner(row).map(|o| o.badge())
    }
}
