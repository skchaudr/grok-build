//! `J` jump, `x` stop, `s` steer and `S` interrupt, on the board, the follow deck and grok's trace view.
//! Who can act on a row and the commands come from `xai_grok_traces::control`; this runs them off the UI thread
//! and reports what happened on the status line (a toast in grok's view). A key that acts on a session (stop,
//! steer, resume) first raises a warning naming what and whom; Enter or the same key confirms, anything else
//! dismisses it.
use std::sync::mpsc;
use std::time::{Duration, Instant};

use xai_grok_traces::control::{self, AcpxIndex, Act, Liveness, Owner, Plan};
use xai_grok_traces::live::LiveState;

use super::*;

/// How stale the acpx session records may get before a poll re-reads them (for the badges). A key re-reads them
/// when they are older than [`ACPX_KEY_TTL`], so an action never works from a stale record.
const ACPX_TTL: Duration = Duration::from_secs(30);
const ACPX_KEY_TTL: Duration = Duration::from_secs(1);

/// The steer line being typed.
pub(crate) struct Steer {
    pub row: SessionRow,
    pub text: String,
    /// "steer" or "queue" (acpx), see [`control::steer_word`].
    pub word: &'static str,
}

/// What a confirmed warning does.
pub(crate) enum Confirm {
    Stop(SessionRow),
    /// Opens the steer line.
    Steer(SessionRow),
    Resume(SessionRow, Resume),
}

/// A warning up: what it does on confirm, the key that confirms besides Enter, and its text.
pub(crate) struct Pending {
    what: Confirm,
    key: char,
    text: String,
}

pub(crate) struct Control {
    acpx: AcpxIndex,
    acpx_at: Option<Instant>,
    /// The warning raised by a key that would act on a session, until confirmed or dismissed.
    pending: Option<Pending>,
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
            pending: None,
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

/// Between a warning's question and its keys.
const KEYS_GAP: &str = "   ";

/// A warning as drawn: one bar across `w` in the warning colour, bold, so it cannot be missed.
pub(crate) fn warning_line(text: &str, w: usize, theme: &crate::theme::Theme) -> ratatui::text::Line<'static> {
    use unicode_width::UnicodeWidthStr;
    // A narrow screen shortens the question, never the keys that answer it.
    let (ask, keys) = text.rsplit_once(KEYS_GAP).unwrap_or((text, ""));
    let keys = if keys.is_empty() { String::new() } else { format!("{KEYS_GAP}{keys}") };
    let room = w.saturating_sub(keys.width()).max(8);
    let mut ask = format!(" ⚠  {ask}");
    // Too long: the quoted session name gives way first, so the question still reads whole.
    if ask.width() > room
        && let (Some(a), Some(b)) = (ask.find('"'), ask.rfind('"'))
        && b > a
    {
        let name = &ask[a + 1..b];
        let keep = name.width().saturating_sub(ask.width() - room).max(8);
        ask = format!("{}{}{}", &ask[..=a], crate::render::line_utils::truncate_str(name, keep), &ask[b..]);
    }
    let ask = crate::render::line_utils::truncate_str(&ask, room);
    let body = crate::render::line_utils::truncate_str(&format!("{ask}{keys}"), w);
    let pad = w.saturating_sub(body.width());
    let style = ratatui::style::Style::default().fg(theme.canvas()).bg(theme.warning).add_modifier(ratatui::style::Modifier::BOLD);
    ratatui::text::Line::from(ratatui::text::Span::styled(format!("{body}{}", " ".repeat(pad)), style))
}

fn act_word(act: &Act) -> &'static str {
    match act {
        Act::Jump => "jumped to",
        Act::Stop => "stopped",
        Act::Steer(_) => "sent to",
    }
}

impl TracesModalState {
    /// Who can act on `row`, for a top-level session that is open in acpx, running, or recently written.
    pub(crate) fn owner(&self, row: &SessionRow) -> Option<Owner> {
        if row.parent_id.is_some() {
            return None;
        }
        let owner = control::owner_of(row, &self.ctl.acpx);
        // A recently written row with no pid recorded still shows who could act; one whose recorded pid is gone does not.
        let unknown = row.status == Status::Active && (row.harness_pid.is_none() || row.host.is_some());
        let shown = matches!(owner, Owner::Acpx(_)) || unknown || self.running(row);
        shown.then_some(owner)
    }

    /// Whether `row`'s harness is alive and still on this session: on this machine by its pid, with no newer session
    /// of the same process in the list (after `/clear` or a resume in one Claude, the older rows are not it any
    /// more); on another machine by its live list, else by having been written recently.
    pub(crate) fn running(&self, row: &SessionRow) -> bool {
        match &row.host {
            None => {
                let newer = |o: &SessionRow| {
                    o.id != row.id
                        && o.host.is_none()
                        && o.harness_pid == row.harness_pid
                        && o.harness_start == row.harness_start
                        && o.updated_at > row.updated_at
                };
                control::harness_running(row) && !self.shown_roots.iter().any(newer)
            }
            Some(host) => {
                row.status == Status::Active
                    || self.remote_live.values().any(|rl| rl.rows.iter().any(|r| r.session_id == row.id && r.host.as_deref() == Some(host)))
            }
        }
    }

    /// The live list's row for `id`, local or remote.
    fn live_row(&self, id: &str) -> Option<&LiveRow> {
        self.live_rows.iter().chain(self.remote_live.values().flat_map(|rl| rl.rows.iter())).find(|r| r.session_id == id)
    }

    /// What acting on `row` needs to know about its harness. `full` (about to act) reads the process's argv and the
    /// session's receipts for a permission card; a check for display does neither.
    fn liveness(&self, row: &SessionRow, full: bool) -> Liveness {
        let running = self.running(row);
        Liveness {
            running,
            headless: full && running && row.host.is_none() && control::harness_headless(row),
            waiting: if full { self.waiting(row) } else { self.live_row(&row.id).is_some_and(|r| r.state == LiveState::Waiting) },
        }
    }

    /// Whether `row` waits on a permission card: its current turn's receipts folded now (this machine), else the
    /// live list's row (another machine, or no index).
    fn waiting(&self, row: &SessionRow) -> bool {
        let folded = (row.host.is_none())
            .then_some(self.index.as_ref())
            .flatten()
            .and_then(|idx| idx.turn_receipts(&row.id).ok())
            .and_then(|receipts| {
                let strict = xai_grok_traces::live::strict_ids(&row.source);
                xai_grok_traces::live::fold_session(&row.source, row, &receipts, &[], now_ms(), strict).row
            });
        match folded {
            Some(r) => r.state == LiveState::Waiting,
            None => self.live_row(&row.id).is_some_and(|r| r.state == LiveState::Waiting),
        }
    }

    /// The row as the list has it now (status changes under a followed or viewed row).
    pub(crate) fn fresh(&self, row: SessionRow) -> SessionRow {
        let found = self.shown_roots.iter().chain(self.shown_children.values().flatten()).find(|r| r.id == row.id);
        found.cloned().unwrap_or(row)
    }

    /// `J` jump, `x` stop, `s` steer on `row`. `None`: not one of those keys.
    pub(crate) fn control_key(&mut self, row: Option<SessionRow>, key: &KeyEvent) -> Option<InputOutcome> {
        // Ctrl+x is `x` (stop); every other Ctrl/Alt chord is not one of these keys.
        let ctrl_x = key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('x');
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) && !ctrl_x {
            return None;
        }
        let code = key.code;
        if !matches!(code, KeyCode::Char('J' | 'x' | 's')) {
            return None;
        }
        let Some(row) = row else { return Some(InputOutcome::Unchanged) };
        // A held key repeats: only a fresh press raises a warning.
        if key.kind == KeyEventKind::Repeat {
            return Some(InputOutcome::Unchanged);
        }
        let row = self.fresh(row);
        self.ctl.refresh_acpx(ACPX_KEY_TTL);
        let name = clean_name(&row);
        Some(match code {
            KeyCode::Char('J') => self.act(&row, Act::Jump),
            KeyCode::Char('x') => match self.check(&row, &Act::Stop, false) {
                Err(why) => self.say(why),
                Ok(_) => self.warn(Confirm::Stop(row), 'x', format!("Stop the running turn of \"{name}\"?"), "stop"),
            },
            _ => match self.check(&row, &Act::Steer(String::new()), false) {
                Err(why) => self.say(why),
                Ok(_) => {
                    let queue = self.owner(&row).is_some_and(|o| control::steer_word(&o) == "queue");
                    let ask = if queue {
                        format!("Queue a message for \"{name}\" after its turn (via acpx)?")
                    } else {
                        format!("Type a message into the running turn of \"{name}\"?")
                    };
                    self.warn(Confirm::Steer(row), 's', ask, "write it")
                }
            },
        })
    }

    /// Raises the warning `ask`; Enter or `key` does `what` (`verb` names it in the keys shown).
    pub(crate) fn warn(&mut self, what: Confirm, key: char, ask: String, verb: &str) -> InputOutcome {
        let text = format!("{ask}{KEYS_GAP}Enter/{key}: {verb}  ·  Esc: cancel");
        self.ctl.pending = Some(Pending { what, key, text });
        InputOutcome::Changed
    }

    /// A warning is up: every key goes to it.
    pub(crate) fn confirming(&self) -> bool {
        self.ctl.pending.is_some()
    }

    /// The warning's text, while one is up.
    pub(crate) fn warning(&self) -> Option<&str> {
        self.ctl.pending.as_ref().map(|p| p.text.as_str())
    }

    /// A key while a warning is up. Enter or its own key (Ctrl+x too, for a stop) confirms and does exactly that one
    /// thing; Esc or any other key dismisses it and does nothing else. A release or a held key's repeat is ignored.
    pub(crate) fn confirm_key(&mut self, key: &KeyEvent) -> InputOutcome {
        if key.kind != KeyEventKind::Press {
            return InputOutcome::Unchanged;
        }
        let Some(p) = self.ctl.pending.take() else { return InputOutcome::Unchanged };
        let plain = !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let own = key.code == KeyCode::Char(p.key) && (plain || (p.key == 'x' && key.modifiers == KeyModifiers::CONTROL));
        let enter = key.code == KeyCode::Enter && key.modifiers.is_empty();
        if !(own || enter) {
            return InputOutcome::Changed;
        }
        match p.what {
            Confirm::Stop(row) => {
                let row = self.fresh(row);
                self.act(&row, Act::Stop)
            }
            Confirm::Steer(row) => {
                let row = self.fresh(row);
                let word = self.owner(&row).map_or("steer", |o| control::steer_word(&o));
                self.ctl.steer = Some(Steer { row, text: String::new(), word });
                InputOutcome::Changed
            }
            Confirm::Resume(row, how) => self.do_resume(&row, how),
        }
    }

    /// Whether `act` can be done on `row`, without running anything. `full`: about to act (see [`Self::liveness`]).
    fn check(&self, row: &SessionRow, act: &Act, full: bool) -> Result<Plan, String> {
        let owner = self.owner(row).ok_or_else(|| {
            if row.parent_id.is_some() { "a subagent: act on the session that started it" } else { "the session is not running" }.to_string()
        })?;
        let target = match &row.host {
            Some(_) => Some(self.target_for(row).ok_or("no ssh target for its machine")?),
            None => None,
        };
        control::plan(&owner, act, self.liveness(row, full), target.as_deref())
    }

    fn act(&mut self, row: &SessionRow, act: Act) -> InputOutcome {
        match self.check(row, &act, true) {
            Err(why) => self.say(why),
            Ok(Plan::Copy(text)) => {
                // The copy's own result is said by the clipboard path; this names what it was for.
                self.ctl.note = Some((format!("{}: run it there", text.split(':').next().unwrap_or("on its machine")), Instant::now()));
                self.copy_note = Some(text.clone());
                InputOutcome::Action(Action::TracesCopy { text })
            }
            Ok(Plan::Run(cmds)) => self.run_cmds(cmds, format!("{} {}", act_word(&act), clean_name(row))),
        }
    }

    /// Runs `cmds` in order off the UI thread; the status line says `done`, or what failed. Tests record them.
    pub(crate) fn run_cmds(&mut self, cmds: Vec<Vec<String>>, done: String) -> InputOutcome {
        #[cfg(test)]
        {
            let _ = done;
            self.ctl.ran.push(cmds);
        }
        #[cfg(not(test))]
        {
            let tx = self.ctl.tx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(match control::run(&cmds) {
                    Ok(control::Ran::Done) => done,
                    Ok(control::Ran::StillRunning) => format!("{done} (still running: its result was not waited for)"),
                    Err(e) => e,
                });
            });
        }
        InputOutcome::Changed
    }

    fn say(&mut self, msg: impl Into<String>) -> InputOutcome {
        let msg = msg.into();
        self.set_status(msg.clone());
        self.ctl.note = Some((msg, Instant::now()));
        InputOutcome::Changed
    }

    /// Keys while the steer line is open: Enter sends, Esc drops it.
    pub(crate) fn steer_key(&mut self, key: &KeyEvent) -> InputOutcome {
        let Some(steer) = self.ctl.steer.as_mut() else { return InputOutcome::Unchanged };
        match key.code {
            KeyCode::Esc => self.ctl.steer = None,
            KeyCode::Enter => {
                let steer = self.ctl.steer.take().expect("steer");
                let text = steer.text.trim().to_string();
                if text.is_empty() {
                    return InputOutcome::Changed;
                }
                let row = self.fresh(steer.row);
                return self.act(&row, Act::Steer(text));
            }
            _ if edit_line(&mut steer.text, key) => {}
            _ => return InputOutcome::Unchanged,
        }
        InputOutcome::Changed
    }

    /// Steer from the F3 panel's input (queued after the turn when the owner is acpx).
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
        self.check(&self.fresh(row.clone()), &Act::Steer(String::new()), false).err()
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

    /// The steer line as drawn: `steer <name>: text▏`, or `queue <name> (after its turn, via acpx): text▏`.
    pub(crate) fn steer_line(&self) -> Option<String> {
        let s = self.ctl.steer.as_ref()?;
        let how = if s.word == "queue" { " (after its turn, via acpx)" } else { "" };
        Some(format!("{} {}{how}: {}▏", s.word, clean_name(&s.row), s.text))
    }

    /// What the status row shows: a warning while one is up, the steer line while typed, else the status.
    pub(crate) fn status_line(&self) -> Option<String> {
        self.warning().map(str::to_string).or_else(|| self.steer_line()).or_else(|| self.status.clone())
    }

    /// A warning, else the steer line while typed, else the last control note: what grok's view shows above its strip.
    pub(crate) fn control_line(&self) -> Option<String> {
        self.warning().map(str::to_string).or_else(|| self.steer_line()).or_else(|| self.ctl.note.as_ref().map(|(m, _)| m.clone()))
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
