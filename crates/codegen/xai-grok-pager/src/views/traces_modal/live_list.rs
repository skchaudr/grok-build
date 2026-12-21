//! `grok live` / `L`: the running-agents list: the fold worker, the remote hosts, the rows and their render.
use super::*;

/// One long-lived thread that folds on request; it opens the index once and again only after an error.
pub(super) struct FoldWorker {
    pub(super) tx: mpsc::Sender<FoldReq>,
    pub(super) rx: mpsc::Receiver<LiveFold>,
}

pub(super) fn spawn_fold_worker(path: std::path::PathBuf) -> FoldWorker {
    let (tx, req_rx) = mpsc::channel::<FoldReq>();
    let (out_tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut index: Option<TraceIndex> = None;
        while let Ok(req) = req_rx.recv() {
            let ix = match index.take() {
                Some(ix) => ix,
                None => match TraceIndex::open(&path) {
                    Ok(ix) => ix,
                    Err(e) => {
                        let f = LiveFold::failed(&req, e.to_string());
                        if out_tx.send(f).is_err() {
                            break;
                        }
                        continue;
                    }
                },
            };
            let f = compute_fold(&ix, &req);
            if f.rows.is_ok() {
                index = Some(ix);
            }
            if out_tx.send(f).is_err() {
                break;
            }
        }
    });
    FoldWorker { tx, rx }
}

impl LiveFold {
    pub(super) fn failed(req: &FoldReq, e: String) -> Self {
        Self {
            generation: req.generation,
            at: req.at,
            rows: Err(e),
            titles: HashMap::new(),
            receipts_hour: 0,
            receipts_any: None,
        }
    }
}

/// One displayed row: ages already advanced, state rendered, title composed.
pub(super) struct LiveLine {
    pub(super) row: LiveRow,
    pub(super) child: bool,
    pub(super) glyph: &'static str,
    pub(super) title: String,
    pub(super) text: String,
    pub(super) marks: Vec<&'static str>,
    /// Collapsed root: number of hidden children.
    pub(super) hidden: usize,
}

pub(super) struct LiveView {
    pub(super) lines: Vec<LiveLine>,
    pub(super) agents: usize,
    pub(super) waiting: usize,
}

/// Short host name: up to the first dot; `local` when it cannot be read.
pub(super) fn short_hostname() -> String {
    #[cfg(unix)]
    {
        let mut buf = [0u8; 256];
        // SAFETY: `buf` is valid for `buf.len()` bytes and gethostname NUL-terminates within it on success.
        let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
        if rc == 0 {
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            let name = String::from_utf8_lossy(&buf[..end]).into_owned();
            if let Some(short) = name.split('.').next().filter(|s| !s.is_empty()) {
                return short.to_string();
            }
        }
    }
    "local".into()
}

/// `row` as it will be at render time: `extra_ms` added to its age, time in state and quiet time.
pub(super) fn advance(row: &LiveRow, extra_ms: i64) -> LiveRow {
    let mut r = row.clone();
    if extra_ms != 0 {
        r.age_ms += extra_ms;
        r.since_ms = Some(r.since_ms.unwrap_or(0) + extra_ms);
        r.quiet_ms += extra_ms;
    }
    r
}

pub(super) fn pad_to(s: &str, w: usize) -> String {
    let sw = s.width();
    if sw >= w {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(w - sw))
    }
}

/// `s` cut to `w - 1` columns plus `…`, padded to exactly `w`.
pub(super) fn ellipsize(s: &str, w: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for ch in s.chars() {
        let c = ch.width().unwrap_or(0);
        if used + c > w.saturating_sub(1) {
            break;
        }
        out.push(ch);
        used += c;
    }
    let mut out = out.trim_end().to_string();
    out.push('…');
    pad_to(&out, w)
}

/// Hard cut to exactly `w` columns, ending in `…` when text was dropped.
pub(super) fn cut(s: &str, w: usize) -> String {
    if w == 0 {
        return String::new();
    }
    if s.width() <= w {
        pad_to(s, w)
    } else {
        ellipsize(s, w)
    }
}

/// Exactly `w` columns: the first wrapped line of `text`; `…` (inside `w`) when text was dropped.
/// A single word longer than `w` is hard-cut.
pub(super) fn fit(text: &str, w: usize) -> String {
    if w == 0 {
        return String::new();
    }
    let t = text.replace(['\r', '\n', '\t'], " ");
    if t.width() <= w {
        return pad_to(&t, w);
    }
    let first = modal_window::word_wrap(&t, w)
        .first()
        .copied()
        .unwrap_or("");
    ellipsize(first, w)
}

pub(super) struct LiveCols {
    pub(super) source: bool,
    pub(super) ctx: bool,
    pub(super) marks: bool,
    pub(super) title: usize,
    pub(super) fill: usize,
}

pub(super) fn live_cols(width: usize) -> LiveCols {
    let title = if width >= 100 {
        28
    } else if width >= 60 {
        20
    } else {
        14
    };
    let (source, ctx, marks) = (width >= 48, width >= 100, width >= 36);
    // indent, glyph, then `sep + cell` per column: title, [source], [ctx], text, age, [marks].
    let fixed = 1
        + 2
        + if source { 8 } else { 0 }
        + 1
        + title
        + if ctx { 14 } else { 0 }
        + 1
        + 5
        + if marks { 5 } else { 0 };
    LiveCols {
        source,
        ctx,
        marks,
        title,
        fill: width.saturating_sub(fixed),
    }
}

pub(super) fn ctx_text(row: &LiveRow) -> String {
    let k = |n: i64| (n + 500) / 1000;
    match (row.context_tokens, row.context_window) {
        (Some(t), Some(w)) => format!("ctx {}k/{}k", k(t), k(w)),
        (Some(t), None) => format!("ctx {}k", k(t)),
        _ => String::new(),
    }
}

pub(super) fn glyph_color(glyph: &str, theme: &Theme) -> Color {
    match glyph {
        "⚠" | "⚠?" => theme.accent_error,
        "▶" | "⏳" | "⟳" => theme.accent_tool,
        "●" => theme.accent_running,
        _ => theme.gray,
    }
}

/// A `SessionRow` for a remote live row, enough for the ledger's remote open path.
pub(super) fn remote_session(row: &LiveRow) -> SessionRow {
    SessionRow {
        id: row.session_id.clone(),
        host: row.host.clone(),
        source: row.source.clone(),
        title: row.title.clone(),
        model: row.model.clone(),
        previous_model: row.previous_model.clone(),
        parent_id: row.parent_id.clone(),
        native_id: row.native_id.clone(),
        context_tokens: row.context_tokens,
        context_window: row.context_window,
        ..Default::default()
    }
}

pub(super) fn compute_fold(index: &TraceIndex, req: &FoldReq) -> LiveFold {
    let alive = |pid: i64, start: Option<i64>| match start {
        Some(s) => live::alive(pid, s),
        None => live::alive_pid(pid),
    };
    match live::fold_all(index, req.now_ms, alive) {
        Ok(rows) => {
            let ids: HashSet<&str> = rows.iter().map(|r| r.session_id.as_str()).collect();
            let titles = rows
                .iter()
                .filter_map(|r| r.parent_id.as_deref())
                .filter(|p| !ids.contains(p))
                .filter_map(|p| {
                    Some((p.to_string(), clean_name(&index.session(p).ok().flatten()?)))
                })
                .collect();
            LiveFold {
                generation: req.generation,
                at: req.at,
                rows: Ok(rows),
                titles,
                receipts_hour: index
                    .receipt_count_since(req.now_ms - HOUR_MS)
                    .unwrap_or(0),
                receipts_any: req
                    .need_total
                    .then(|| index.receipt_count_since(0).unwrap_or(0) > 0),
            }
        }
        Err(e) => LiveFold::failed(req, e.to_string()),
    }
}

impl TracesModalState {
    /// `grok live`'s state: Live mode from the start, and the first fold under way.
    pub fn open_live(index: Option<TraceIndex>, hosts: Vec<String>, standalone: bool) -> Self {
        let mut s = Self::open_with_hosts(index, hosts);
        s.standalone = standalone;
        s.enter_live();
        s
    }

    /// True once the user asked to leave the standalone live screen (q, or Esc with no query).
    pub fn live_wants_exit(&self) -> bool {
        self.live_exit
    }

    /// Ask the standalone live screen to close (Ctrl-C).
    pub fn request_live_exit(&mut self) {
        self.live_exit = true;
    }

    pub(super) fn enter_live(&mut self) {
        self.mode = Mode::Live;
        self.live_gen += 1;
        self.kick_fold(now_ms());
        self.poll_remote_live();
    }

    /// Ask the worker for a fold unless one is already out.
    pub(super) fn kick_fold(&mut self, now_ms: i64) {
        if self.live_inflight {
            return;
        }
        let Some(index) = &self.index else { return };
        let worker = self
            .live_worker
            .get_or_insert_with(|| spawn_fold_worker(index.db_path().to_path_buf()));
        let req = FoldReq {
            now_ms,
            at: Instant::now(),
            generation: self.live_gen,
            need_total: !self.live_receipts_any,
        };
        if worker.tx.send(req).is_ok() {
            self.live_inflight = true;
        } else {
            self.live_worker = None;
            self.set_status("fold: worker stopped");
        }
    }

    pub(super) fn apply_fold(&mut self, f: LiveFold) {
        match f.rows {
            Ok(rows) => {
                self.live_rows = rows;
                self.live_titles = f.titles;
                self.live_fold_at = f.at;
                self.live_folded = true;
                self.live_receipts_hour = f.receipts_hour;
                self.live_receipts_any |= f.receipts_any.unwrap_or(false);
                if self
                    .status
                    .as_deref()
                    .is_some_and(|s| s.starts_with("fold: "))
                {
                    self.clear_status();
                }
            }
            Err(e) => self.set_status(format!("fold: {e}")),
        }
    }

    /// The local fold's share of the 1s poll: take a finished fold, start the next. True when a fold was applied.
    pub(super) fn poll_fold(&mut self, now_ms: i64) -> bool {
        let mut applied = false;
        if self.live_inflight
            && let Some(w) = &self.live_worker
        {
            match w.rx.try_recv() {
                Ok(f) => {
                    self.live_inflight = false;
                    if f.generation == self.live_gen {
                        self.apply_fold(f);
                        applied = true;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.live_inflight = false;
                    self.live_worker = None;
                    self.set_status("fold: worker stopped");
                }
            }
        }
        self.kick_fold(now_ms);
        applied
    }

    /// Live mode's share of the 1s poll: the fold, and the remote answers.
    /// Always true: ages move every second.
    pub(super) fn poll_live_screen(&mut self, now_ms: i64) -> bool {
        self.poll_fold(now_ms);
        self.poll_remote_live();
        true
    }

    pub(super) fn poll_remote_live(&mut self) {
        let mut done = Vec::new();
        if let Some(rx) = &self.live_rx {
            loop {
                match rx.try_recv() {
                    Ok(h) => done.push(h),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.live_pending = 0;
                        break;
                    }
                }
            }
        }
        for h in done {
            self.live_pending = self.live_pending.saturating_sub(1);
            self.apply_live_host(h);
        }
        if self.live_pending == 0 {
            self.live_rx = None;
            if !self.hosts.is_empty() && self.live_at.is_none_or(|t| t.elapsed() >= REMOTE_EVERY) {
                self.live_at = Some(Instant::now());
                let (tx, rx) = mpsc::channel();
                self.live_rx = Some(rx);
                self.live_pending = self.hosts.len();
                for target in self.hosts.clone() {
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        let result = remote::fetch_live(&target);
                        let _ = tx.send(LiveHostResult { target, result });
                    });
                }
            }
        }
    }

    /// Ok replaces rows and note. Err shows the fetch cache (ages keep advancing from the fetch time) and keeps the note.
    pub(super) fn apply_live_host(&mut self, h: LiveHostResult) {
        let now = Instant::now();
        let old_note = self.remote_live.get(&h.target).and_then(|r| r.note.clone());
        let was_gated = self.remote_live.get(&h.target).is_some_and(|r| r.gated);
        let entry = match h.result {
            Ok(Fetched { rows, note }) => RemoteLive {
                gated: rows.is_empty() && note.is_some(),
                rows,
                fetched_at: now,
                ok: true,
                note,
            },
            Err(_) => match remote::cached_live(&h.target).filter(|_| !was_gated) {
                Some((elapsed, rows)) => RemoteLive {
                    rows,
                    fetched_at: now.checked_sub(elapsed).unwrap_or(now),
                    ok: false,
                    note: old_note,
                    gated: false,
                },
                None => RemoteLive {
                    rows: Vec::new(),
                    fetched_at: now,
                    ok: false,
                    note: old_note,
                    gated: was_gated,
                },
            },
        };
        self.remote_live.insert(h.target, entry);
    }

    #[cfg(test)]
    pub(super) fn fold_now(&mut self, now_ms: i64) {
        let Some(index) = &self.index else { return };
        let req = FoldReq {
            now_ms,
            at: Instant::now(),
            generation: self.live_gen,
            need_total: !self.live_receipts_any,
        };
        let f = compute_fold(index, &req);
        self.apply_fold(f);
    }

    #[cfg(test)]
    pub(super) fn set_live(
        &mut self,
        local: Vec<LiveRow>,
        remote: Vec<(&str, Vec<LiveRow>, Instant, bool, Option<&str>)>,
    ) {
        self.live_rows = local;
        self.live_fold_at = Instant::now();
        self.live_folded = true;
        self.hosts = remote.iter().map(|r| r.0.to_string()).collect();
        self.remote_live = remote
            .into_iter()
            .map(|(t, rows, fetched_at, ok, note)| {
                (
                    t.to_string(),
                    RemoteLive {
                        rows,
                        fetched_at,
                        ok,
                        note: note.map(String::from),
                        gated: false,
                    },
                )
            })
            .collect();
    }

    pub(super) fn row_title(&self, row: &LiveRow, child: bool, orphan: bool) -> String {
        let base = if orphan {
            let p = row.parent_id.as_deref().unwrap_or_default();
            let bare = row
                .host
                .as_deref()
                .and_then(|h| p.strip_prefix(h).and_then(|r| r.strip_prefix(':')))
                .unwrap_or(p);
            let title = if row.host.is_some() {
                bare.to_string()
            } else {
                self.live_titles
                    .get(p)
                    .cloned()
                    .unwrap_or_else(|| bare.to_string())
            };
            format!("↑ {title}")
        } else if child {
            one_line(
                row.label
                    .as_deref()
                    .filter(|l| !l.trim().is_empty())
                    .unwrap_or(&row.title),
            )
        } else {
            clean_name(&SessionRow {
                title: row.title.clone(),
                source: row.source.clone(),
                ..Default::default()
            })
        };
        match &row.host {
            Some(h) => format!("{h}: {base}"),
            None => base,
        }
    }

    /// Local and remote rows merged at `now`, ordered, filtered by the search, then collapsed.
    pub(super) fn live_view(&self, now: Instant) -> LiveView {
        let local_extra = now.saturating_duration_since(self.live_fold_at).as_millis() as i64;
        let mut all: Vec<LiveRow> = self
            .live_rows
            .iter()
            .map(|r| advance(r, local_extra))
            .collect();
        for target in &self.hosts {
            if let Some(rl) = self.remote_live.get(target) {
                let extra = now.saturating_duration_since(rl.fetched_at).as_millis() as i64;
                all.extend(rl.rows.iter().map(|r| advance(r, extra)));
            }
        }
        live::order(&mut all);
        let ids: HashSet<String> = all.iter().map(|r| r.session_id.clone()).collect();
        let mut lines: Vec<LiveLine> = all
            .into_iter()
            .map(|row| {
                let parent = row.parent_id.as_deref().filter(|p| **p != row.session_id);
                let child = parent.is_some_and(|p| ids.contains(p));
                let orphan = parent.is_some_and(|p| !ids.contains(p));
                let r = live::render(&row, 0);
                LiveLine {
                    child,
                    glyph: r.glyph,
                    title: self.row_title(&row, child, orphan),
                    text: r.text,
                    marks: r.marks,
                    hidden: 0,
                    row,
                }
            })
            .collect();
        let q = self.live_query.to_lowercase();
        if !q.is_empty() {
            let hit: Vec<bool> = lines
                .iter()
                .map(|l| l.title.to_lowercase().contains(&q) || l.text.to_lowercase().contains(&q))
                .collect();
            let mut keep = hit.clone();
            for (i, l) in lines.iter().enumerate() {
                if hit[i]
                    && l.child
                    && let Some(p) = lines
                        .iter()
                        .position(|x| Some(&x.row.session_id) == l.row.parent_id.as_ref())
                {
                    keep[p] = true;
                }
            }
            let mut i = 0;
            lines.retain(|_| {
                i += 1;
                keep[i - 1]
            });
        }
        let agents = lines.len();
        let waiting = lines
            .iter()
            .filter(|l| l.row.state == LiveState::Waiting)
            .count();
        let mut out: Vec<LiveLine> = Vec::new();
        let mut folded: Option<usize> = None;
        for l in lines {
            if !l.child {
                folded = self
                    .live_collapsed
                    .contains(&l.row.session_id)
                    .then_some(out.len());
                out.push(l);
            } else if let Some(r) = folded {
                out[r].hidden += 1;
                if l.row.state == LiveState::Waiting && out[r].row.state != LiveState::Waiting {
                    out[r].glyph = "⚠";
                }
            } else {
                out.push(l);
            }
        }
        LiveView {
            lines: out,
            agents,
            waiting,
        }
    }

    /// Index of the selected line; the selection follows its session id, else keeps its position.
    /// Only user moves change `live_sel`: a fallback row is shown selected without replacing it.
    pub(super) fn live_pos(&mut self, lines: &[LiveLine]) -> Option<usize> {
        if lines.is_empty() {
            return None;
        }
        let found = self
            .live_sel
            .as_ref()
            .and_then(|id| lines.iter().position(|l| l.row.session_id == *id));
        if let Some(i) = found {
            self.live_sel_idx = i;
            return Some(i);
        }
        Some(if self.live_sel.is_some() {
            self.live_sel_idx.min(lines.len() - 1)
        } else {
            0
        })
    }

    pub(super) fn live_move(&mut self, delta: isize) {
        let view = self.live_view(Instant::now());
        let Some(i) = self.live_pos(&view.lines) else {
            return;
        };
        let j = (i as isize + delta).clamp(0, view.lines.len() as isize - 1) as usize;
        self.live_sel = Some(view.lines[j].row.session_id.clone());
        self.live_sel_idx = j;
    }

    /// Mouse wheel on the live screen (three rows a notch, as in the other modals).
    pub fn live_wheel(&mut self, down: bool) {
        self.live_move(if down { 3 } else { -3 });
    }

    /// Selected root: its index, whether the selection is a child, whether it has children,
    /// whether it is collapsed, and its session id.
    ///
    /// A childless root's next line is not a child, or its `hidden` count is 0 while collapsed.
    pub(super) fn live_fold_target(&mut self) -> Option<(usize, bool, bool, bool, String)> {
        let view = self.live_view(Instant::now());
        let i = self.live_pos(&view.lines)?;
        let on_child = view.lines[i].child;
        let root = if on_child {
            view.lines[..i].iter().rposition(|l| !l.child).unwrap_or(i)
        } else {
            i
        };
        let has_children =
            view.lines[root].hidden > 0 || view.lines.get(root + 1).is_some_and(|l| l.child);
        let id = view.lines[root].row.session_id.clone();
        let collapsed = self.live_collapsed.contains(&id);
        Some((root, on_child, has_children, collapsed, id))
    }

    /// `h` / `←`: collapse the selected root. From a child, that selects the root.
    /// A collapsed root, or a root with no children, is unchanged and is not recorded.
    pub(super) fn live_collapse(&mut self) -> InputOutcome {
        let Some((root, _on_child, has_children, collapsed, id)) = self.live_fold_target() else {
            return InputOutcome::Unchanged;
        };
        if !has_children || collapsed {
            return InputOutcome::Unchanged;
        }
        self.live_collapsed.insert(id.clone());
        self.live_sel = Some(id);
        self.live_sel_idx = root;
        InputOutcome::Changed
    }

    /// `l` / `→`: expand a collapsed root. The selection stays. Anything else is unchanged.
    pub(super) fn live_expand(&mut self) -> InputOutcome {
        let Some((_, on_child, has_children, collapsed, id)) = self.live_fold_target() else {
            return InputOutcome::Unchanged;
        };
        if on_child || !has_children || !collapsed {
            return InputOutcome::Unchanged;
        }
        self.live_collapsed.remove(&id);
        InputOutcome::Changed
    }

    /// `c`: collapse or expand the selected row's root. From a child, collapse moves the selection to the root.
    pub(super) fn live_toggle(&mut self) -> InputOutcome {
        match self.live_collapse() {
            InputOutcome::Unchanged => self.live_expand(),
            other => other,
        }
    }

    pub(super) fn live_open(&mut self) -> Option<Action> {
        let (session, missing) = {
            let view = self.live_view(Instant::now());
            let Some(i) = self.live_pos(&view.lines) else {
                return None;
            };
            let row = &view.lines[i].row;
            if row.host.is_some() {
                (Some(remote_session(row)), None)
            } else {
                let id = row.session_id.clone();
                let session = self.index.as_ref().and_then(|ix| ix.session(&id).ok().flatten());
                let missing = session.is_none().then_some(id);
                (session, missing)
            }
        };
        match session {
            Some(mut s) if matches!(s.source.as_str(), "claude" | "pi" | "dpi" | "codex") => {
                s.status = Status::Active;
                Some(Action::TracesOpenClaude(Box::new(s)))
            }
            Some(s) => {
                self.live_return = true;
                self.trail.clear();
                self.open_session(s);
                None
            }
            None => {
                self.set_status(format!("cannot open {}", missing.unwrap_or_default()));
                None
            }
        }
    }

    pub(super) fn live_back(&mut self) {
        if self.standalone {
            self.live_exit = true;
        } else {
            self.live_query.clear();
            self.mode = Mode::List;
        }
    }
}

// ---- live render

/// The live screen into `area`, no modal chrome.
pub fn render_live(buf: &mut Buffer, area: Rect, state: &mut TracesModalState, theme: &Theme) {
    render_live_at(buf, area, state, theme, Instant::now());
}

pub fn render_live_at(
    buf: &mut Buffer,
    area: Rect,
    state: &mut TracesModalState,
    theme: &Theme,
    now: Instant,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let w = area.width as usize;
    let dim = Style::default().fg(theme.gray);
    let view = state.live_view(now);

    // Header.
    let health = state.index.as_ref().and_then(|i| i.health());
    let (left, left_style) = if health.is_some() {
        (
            " index tripped · grok-traces doctor --reset".to_string(),
            Style::default().fg(theme.accent_error),
        )
    } else {
        let noun = if view.agents == 1 { "agent" } else { "agents" };
        let mut t = format!(" grok live · {} {noun}", view.agents);
        if view.waiting > 0 {
            t.push_str(&format!(" · {} waiting", view.waiting));
        }
        (t, Style::default().fg(theme.text_primary))
    };
    let mut hosts: Vec<(String, &str, Color)> =
        vec![(state.local_host.clone(), "●", theme.accent_running)];
    for t in &state.hosts {
        let (mark, color) = match state.remote_live.get(t) {
            None => ("…", theme.gray),
            Some(r) if r.ok => ("●", theme.accent_running),
            Some(_) => ("✗", theme.accent_error),
        };
        hosts.push((remote::label(t).to_string(), mark, color));
    }
    let host_w = |n: usize| {
        hosts[..n]
            .iter()
            .map(|(l, m, _)| l.width() + 1 + m.width())
            .sum::<usize>()
            + n.saturating_sub(1)
    };
    // The local host always stays: remote hosts drop first, then the left text is cut.
    let fits = (1..=hosts.len())
        .rev()
        .find(|&n| left.width() + 1 + host_w(n) < w);
    let shown = fits.unwrap_or(1);
    let left = if fits.is_none() {
        fit(&left, w.saturating_sub(host_w(1) + 2))
            .trim_end()
            .to_string()
    } else {
        left
    };
    buf.set_stringn(area.x, area.y, &left, w, left_style);
    {
        let mut x = area.x + w.saturating_sub(1 + host_w(shown)) as u16;
        for (i, (label, mark, color)) in hosts[..shown].iter().enumerate() {
            if i > 0 {
                x += 1;
            }
            buf.set_stringn(
                x,
                area.y,
                label,
                w,
                Style::default().fg(theme.text_secondary),
            );
            x += label.width() as u16 + 1;
            buf.set_stringn(x, area.y, mark, w, Style::default().fg(*color));
            x += mark.width() as u16;
        }
    }

    // Notes (schema gate), then the last row: typing, status, the committed query or the hints.
    let notes: Vec<String> = state
        .hosts
        .iter()
        .filter_map(|t| state.remote_live.get(t)?.note.clone())
        .collect();
    let (foot, foot_style) = if state.typing == Typing::Live {
        (
            Some(format!(" /{}▏", state.live_query)),
            Style::default().fg(theme.text_primary),
        )
    } else if let Some(s) = &state.status {
        (
            Some(format!(" {s}")),
            Style::default().fg(theme.accent_error),
        )
    } else if !state.live_query.is_empty() {
        (
            Some(format!(" /{}   esc clear", state.live_query)),
            Style::default().fg(theme.fuzzy_accent),
        )
    } else if state.standalone {
        (Some(HINTS.to_string()), dim)
    } else {
        (None, dim)
    };
    let foot_rows = usize::from(foot.is_some());
    let top = 1 + notes
        .len()
        .min((area.height as usize).saturating_sub(1 + foot_rows));
    for (i, note) in notes.iter().enumerate().take(top - 1) {
        buf.set_stringn(area.x, area.y + 1 + i as u16, fit(note, w), w, dim);
    }
    let body_h = (area.height as usize).saturating_sub(top + foot_rows);
    if let Some(f) = &foot
        && area.height as usize > top
    {
        buf.set_stringn(area.x, area.y + area.height - 1, fit(f, w), w, foot_style);
    }

    // Body.
    let body = Rect {
        y: area.y + top as u16,
        height: body_h as u16,
        ..area
    };
    if view.lines.is_empty() {
        for (i, r) in live_empty(state).iter().enumerate().take(body_h) {
            buf.set_stringn(body.x, body.y + i as u16, fit(r, w), w, dim);
        }
        return;
    }
    let sel = state.live_pos(&view.lines).unwrap_or(0);
    keep_visible(sel, &mut state.live_scroll, body_h);
    state.live_scroll = state
        .live_scroll
        .min(view.lines.len().saturating_sub(body_h));
    let c = live_cols(w);
    for (i, l) in view
        .lines
        .iter()
        .enumerate()
        .skip(state.live_scroll)
        .take(body_h)
    {
        let y = body.y + (i - state.live_scroll) as u16;
        let base = if i == sel {
            Style::default().bg(theme.bg_highlight)
        } else {
            Style::default()
        };
        if i == sel {
            fill(buf, body, y, base);
        }
        draw_live_line(buf, body, y, l, &c, base, theme);
    }
}

pub(super) fn live_empty(state: &TracesModalState) -> Vec<String> {
    if !state.live_query.is_empty() {
        return vec![" no match".into()];
    }
    if state.index.is_none() {
        return vec![" no live agents · no index".into()];
    }
    if !state.live_folded {
        return vec![" no live agents".into()];
    }
    let n = state.live_receipts_hour;
    let noun = if n == 1 { "receipt" } else { "receipts" };
    let mut rows = vec![format!(
        " no live agents · {n} hook {noun} in the last hour · grok-traces doctor"
    )];
    if !state.live_receipts_any {
        rows.push(INSTALL_LINE.into());
    }
    rows
}

pub(super) fn draw_live_line(
    buf: &mut Buffer,
    area: Rect,
    y: u16,
    l: &LiveLine,
    c: &LiveCols,
    base: Style,
    theme: &Theme,
) {
    let indent = if l.child { 3 } else { 1 };
    let title_w = if l.child {
        c.title.saturating_sub(2).max(1)
    } else {
        c.title
    };
    // Title cell: title text (cut first), ` via <x>` in gray, then the ` +N` tag, all inside `title_w`.
    let tag = match l.hidden {
        0 => String::new(),
        n => format!(" +{n}"),
    };
    let via = match l.row.via.as_deref() {
        Some(v) if !v.eq_ignore_ascii_case(&l.row.source) => format!(" via {v}"),
        _ => String::new(),
    };
    let via = if via.width() + tag.width() < title_w { via } else { String::new() };
    let head = if tag.is_empty() && via.is_empty() {
        fit(&l.title, title_w)
    } else {
        let room = title_w.saturating_sub(via.width() + tag.width());
        fit(&l.title, room).trim_end().to_string()
    };
    let used = head.width() + via.width() + tag.width();
    let (head, tag) = if used > title_w {
        (fit(&format!("{head}{tag}"), title_w), String::new())
    } else {
        (head, tag)
    };
    let pad = title_w.saturating_sub(head.width() + via.width() + tag.width());
    let text_color = if l.row.state == LiveState::Prompt || l.glyph == "◌" {
        theme.gray
    } else {
        theme.text_secondary
    };
    let mut cells: Vec<(String, Style)> = vec![
        (" ".repeat(indent), base),
        (pad_to(l.glyph, 2), base.fg(glyph_color(l.glyph, theme))),
        (" ".into(), base),
    ];
    if c.source {
        cells.push((
            fit(&source_label(&l.row.source).to_lowercase(), 7),
            base.fg(source_color(&l.row.source, theme)),
        ));
        cells.push((" ".into(), base));
    }
    cells.push((head, base.fg(theme.text_primary)));
    if !via.is_empty() {
        cells.push((via, base.fg(theme.gray)));
    }
    if !tag.is_empty() {
        cells.push((tag, base.fg(theme.text_primary)));
    }
    cells.push((" ".repeat(pad), base));
    cells.push((" ".into(), base));
    if c.ctx {
        cells.push((fit(&ctx_text(&l.row), 13), base.fg(theme.gray)));
        cells.push((" ".into(), base));
    }
    cells.push((fit(&l.text, c.fill), base.fg(text_color)));
    cells.push((" ".into(), base));
    cells.push((
        format!("{:>4}", live::fmt_age(live::age_ms(&l.row, 0))),
        base.fg(theme.text_secondary),
    ));
    if c.marks {
        cells.push((" ".into(), base));
        let color = if l.marks.contains(&"✗") {
            theme.accent_error
        } else {
            theme.gray
        };
        cells.push((cut(&l.marks.join(" "), 4), base.fg(color)));
    }
    let right = area.x + area.width;
    let mut x = area.x;
    for (text, style) in cells {
        if x >= right {
            break;
        }
        buf.set_stringn(x, y, &text, (right - x) as usize, style);
        x = x.saturating_add(text.width() as u16);
    }
}

pub(super) struct HostResult {
    pub(super) target: String,
    pub(super) result: Result<Fetched, remote::Error>,
}

pub(super) struct RemoteEvents {
    pub(super) session_id: String,
    pub(super) noise: bool,
    pub(super) result: Result<Vec<EventRow>, remote::Error>,
}

/// A body read for a trajectory row; `session_id` lets a stale one be dropped.
pub(super) struct BodyMsg {
    pub(super) session_id: String,
    pub(super) line: i64,
    pub(super) text: Result<String, String>,
}
