//! Drawing the traces modal: ledger, trajectory, inspector, status line.
use super::*;


pub(super) fn source_color(source: &str, theme: &Theme) -> Color {
    match source {
        "claude" => theme.accent_assistant,
        "codex" => theme.accent_success,
        "pi" => theme.accent_thinking,
        "omp" => theme.accent_plan,
        "dsh" => theme.accent_user,
        "grok" => theme.accent_model,
        "cursor" => theme.accent_user,
        _ => theme.gray_bright,
    }
}

pub fn fmt_duration(ms: Option<i64>) -> String {
    match ms {
        None => "-".into(),
        Some(ms) if ms < 1000 => format!("{ms}ms"),
        Some(ms) if ms < 60_000 => format!("{:.1}s", ms as f64 / 1000.0),
        Some(ms) if ms < 3_600_000 => format!("{}m{:02}s", ms / 60_000, (ms / 1000) % 60),
        Some(ms) => format!("{}h{:02}m", ms / 3_600_000, (ms / 60_000) % 60),
    }
}

pub fn fmt_tokens(n: Option<i64>) -> String {
    match n {
        None => "-".into(),
        Some(n) if n < 1000 => n.to_string(),
        Some(n) if n < 1_000_000 => format!("{:.1}k", n as f64 / 1e3),
        Some(n) => format!("{:.1}m", n as f64 / 1e6),
    }
}

pub(super) fn fmt_time(ms: Option<i64>, with_date: bool) -> String {
    let Some(dt) = ms.and_then(chrono::DateTime::from_timestamp_millis) else { return "-".into() };
    let local = dt.with_timezone(&chrono::Local);
    local.format(if with_date { "%b %d %H:%M" } else { "%H:%M:%S" }).to_string()
}

pub(super) fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Draws `cells` left to right, each truncated to its width, separated by one space.
pub(super) fn put_row(buf: &mut Buffer, area: Rect, y: u16, cells: &[(String, usize, Style)]) {
    let mut x = area.x;
    let right = area.x + area.width;
    for (text, width, style) in cells {
        if x >= right {
            break;
        }
        let w = (*width).min((right - x) as usize);
        let t = truncate_str(text, w);
        buf.set_span(x, y, &Span::styled(t.as_str(), *style), w as u16);
        x = x.saturating_add(w as u16 + 1);
    }
}

pub(super) fn fill(buf: &mut Buffer, area: Rect, y: u16, style: Style) {
    for x in area.x..area.x + area.width {
        if let Some(cell) = buf.cell_mut((x, y)) {
            cell.set_style(style);
        }
    }
}

pub(super) fn keep_visible(sel: usize, scroll: &mut usize, height: usize) {
    if height == 0 {
        return;
    }
    if sel < *scroll {
        *scroll = sel;
    } else if sel >= *scroll + height {
        *scroll = sel + 1 - height;
    }
}

/// Footer width the shortcut bar actually gets, matching `modal_window`'s frame math.
pub(super) fn footer_hint_width(area: Rect, sizing: &ModalSizing) -> u16 {
    let max_width = area.width.saturating_sub(4).min(sizing.max_width);
    let preferred = (area.width as f32 * sizing.width_pct) as u16;
    let modal_width = preferred.min(max_width).max(sizing.min_width).min(area.width);
    modal_width.saturating_sub(2).saturating_sub(sizing.h_pad * 2)
}

/// Hints for keys that do something in `state`. `width` is the footer in columns;
/// past two lines, drop `E`, `</>`, `n`, then `x` until the bar fits.
pub(super) fn shortcuts(state: &TracesModalState, width: u16) -> Vec<Shortcut<'static>> {
    let plain = |label: &'static str| Shortcut { label, clickable: false, id: 0 };
    if state.typing == Typing::Live {
        return vec![plain("type to filter"), plain("Enter keep"), plain("Esc clear")];
    }
    if state.typing != Typing::No {
        return vec![plain("type to filter"), plain("Enter search events"), plain("Esc clear")];
    }
    if state.peek.is_some() {
        return vec![plain("j/k scroll"), plain("Esc back")];
    }
    let resume = |row: Option<&SessionRow>| row.is_some_and(|row| resume_action(row).is_some());
    let mut hints = match state.mode {
        Mode::List => {
            let mut v = vec![
                plain("j/k move"),
                plain("g/G ends"),
                plain("Tab source"),
                plain("/ search"),
                plain("S cass search"),
                plain("a all"),
                plain("A active"),
                plain("x errors"),
            ];
            if !state.hosts.is_empty() {
                v.push(plain("H host"));
            }
            v.extend([
                plain("s sort"),
                plain("Enter open"),
                plain("e toggle"),
                plain("E all"),
                plain("</> more/less"),
                plain("h/l fold"),
            ]);
            if resume(state.selected_session()) {
                v.push(plain("r resume"));
            }
            if state.index.is_some() && state.selected_session().is_some_and(|s| s.host.is_none()) {
                v.push(plain("f follow"));
            }
            v.extend([plain("R rescan"), plain("L live"), plain("Esc close")]);
            v
        }
        Mode::Trajectory => {
            let mut v = vec![
                plain("j/k move"),
                plain("g/G ends"),
                plain("h/l fold"),
                plain("Enter inspect/open agent"),
                plain("e fold"),
                plain("E all"),
                plain("</> more/less"),
                plain("n noise"),
                plain("x errors"),
                plain("!/* errors"),
                plain("t/T tool"),
                plain("⇅ in/out"),
                plain("/ search"),
                plain("y copy"),
            ];
            if state.session_active() {
                v.insert(2, plain("f follow"));
            }
            if resume(state.session.as_ref()) {
                v.push(plain("r resume"));
            }
            v.push(plain("Esc back"));
            v
        }
        Mode::Follow => vec![
            plain("j/k scroll"),
            plain("G live"),
            plain("Tab agent"),
            plain("e next error"),
            plain("h/l fold"),
            plain("Enter open call"),
            plain("o trajectory"),
            plain("f subagent"),
            plain("p parent"),
            plain("Esc back"),
        ],
        Mode::Live => vec![
            plain("j/k move"),
            plain("Enter open"),
            plain("o open"),
            plain("h/l fold"),
            plain("c fold"),
            plain("/ search"),
            plain("Esc back"),
        ],
        Mode::Inspector => {
            let mut v = vec![plain("j/k scroll"), plain("g/G ends"), plain("^U/^D page"), plain("w wrap"), plain(if state.payload.meta { "m payload" } else { "m metadata" }), plain("y copy"), plain("Y copy json")];
            if state.payload.failed() {
                v.push(plain("r retry"));
            }
            v.push(plain("Esc back"));
            v
        }
    };
    // The cass search hint goes first: the bar was sized without it, so the older hints keep their widths.
    for label in ["⇅ in/out", "S cass search", "E all", "</> more/less", "n noise", "x errors"] {
        if modal_window::shortcuts_rows_needed(&hints, width) <= 2 {
            break;
        }
        hints.retain(|hint| hint.label != label);
    }
    hints
}

pub fn render_traces_modal(buf: &mut Buffer, full_area: Rect, state: &mut TracesModalState, compact: bool) {
    state.hit_list = None;
    if cass_search::shown(state) {
        return cass_search::render(buf, full_area, state);
    }
    if state.mode == Mode::List && state.board.is_some() {
        return board::render(buf, full_area, state);
    }
    if state.mode == Mode::Follow && state.board.is_some() {
        return deck::render(buf, full_area, state);
    }
    let theme = Theme::current();
    let sizing = ModalSizing { width_pct: 1.0, max_width: u16::MAX, min_width: 44, v_margin: 0, h_pad: 2, v_pad: 0, footer_lines: 2 }
        .with_compact(compact);
    let shortcuts = shortcuts(state, footer_hint_width(full_area, &sizing));
    let config = ModalWindowConfig {
        title: TITLE,
        tabs: None,
        shortcuts: &shortcuts,
        sizing,
        fold_info: None,
    };
    let Some(ModalContentArea { content, .. }) = modal_window::render_modal_window(buf, full_area, &mut state.window, &config, &theme)
    else {
        return;
    };
    if content.height < 4 || content.width < 20 {
        return;
    }
    match state.mode {
        Mode::List => render_ledger(buf, content, state, &theme),
        Mode::Trajectory => render_trajectory(buf, content, state, &theme),
        Mode::Inspector => render_inspector(buf, content, state, &theme),
        Mode::Live => render_live(buf, content, state, &theme),
        Mode::Follow => {
            let now = now_ms();
            if let Some(f) = state.follow_view.as_mut() {
                f.render(buf, content, state.index.as_ref(), &theme, now);
            }
        }
    }
}

pub(super) fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// "now", "42s", "3m", "2h", "5d".
pub fn fmt_age(ago_ms: i64) -> String {
    let s = ago_ms.max(0) / 1000;
    match s {
        0..10 => "now".into(),
        10..60 => format!("{s}s"),
        60..3600 => format!("{}m", s / 60),
        3600..86_400 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86_400),
    }
}

pub(super) fn age_of(s: &SessionRow, now: i64) -> String {
    s.last_event_at.or(s.updated_at).map_or("-".into(), |t| fmt_age(now - t))
}

/// Dispatch description (else title) without leading markup or a bare file name.
pub fn clean_name(s: &SessionRow) -> String {
    // A label that is only the session file's name (Pi's `2026-12-09T10-12-23-840Z_<uuid>`) is no name: the title
    // (its first prompt) is.
    let raw = s.label.as_deref().filter(|l| !l.trim().is_empty() && !looks_like_file_stem(l.trim())).unwrap_or(&s.title);
    let mut t = one_line(raw);
    loop {
        let before = t.len();
        t = t.trim_start_matches(|c: char| matches!(c, '#' | '*' | '>' | '"' | '\'' | '`') || c.is_whitespace()).to_string();
        // A wrapper tag such as `<command-message>`: drop it and its closing twin.
        if t.starts_with('<')
            && let Some(end) = t.find('>')
        {
            let tag = t[1..end].to_string();
            if !tag.is_empty() && !tag.starts_with('/') && tag.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') {
                t = t[end + 1..].replacen(&format!("</{tag}>"), " ", 1);
            }
        }
        if t.len() == before {
            break;
        }
    }
    t = t.trim().to_string();
    if t.is_empty() {
        t = one_line(&s.title);
    }
    if !t.contains(' ') && (t.ends_with(".jsonl") || t.ends_with(".json") || (looks_like_file_stem(&t) && !looks_like_uuid(&t))) {
        let dir = s.cwd.as_deref().and_then(|c| c.trim_end_matches('/').rsplit('/').next()).filter(|d| !d.is_empty());
        t = format!("{} session", dir.unwrap_or(source_label(&s.source)));
    }
    // A subagent with no name of its own: its type, else a short id, never the whole uuid.
    if looks_like_uuid(&t) || (s.parent_id.is_some() && (t.is_empty() || t == s.id)) {
        let id = s.id.rsplit(':').next().unwrap_or(&s.id);
        t = match s.agent_type.as_deref().filter(|a| !a.is_empty()) {
            Some(a) => format!("{a} · {}", id.chars().take(8).collect::<String>()),
            None => format!("subagent {}", id.chars().take(8).collect::<String>()),
        };
    }
    t
}

fn looks_like_uuid(t: &str) -> bool {
    t.len() == 36 && t.matches('-').count() == 4 && t.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// A uuid, or a timestamped file name ending in one (`2026-12-09T10-12-23-840Z_01a25a4a-…`).
fn looks_like_file_stem(t: &str) -> bool {
    let stamped = t.len() > 11 && t.as_bytes()[..4].iter().all(u8::is_ascii_digit) && t.as_bytes()[10] == b'T';
    let tail = t.rsplit(['_', '/']).next().unwrap_or(t);
    looks_like_uuid(t) || (stamped && !t.contains(' ')) || (looks_like_uuid(tail) && !t.contains(' '))
}

/// ● running, ✗ failed, ✓ done, ○ idle.
pub(super) fn status_symbol(s: &SessionRow) -> &'static str {
    match s.status {
        Status::Active => "●",
        _ if s.failed => "✗",
        Status::Completed => "✓",
        _ => "○",
    }
}

pub(super) fn status_glyph(s: &SessionRow, theme: &Theme) -> (&'static str, Color) {
    let color = match s.status {
        Status::Active => theme.accent_running,
        _ if s.failed => theme.accent_error,
        Status::Completed => theme.gray,
        _ => theme.gray_dim,
    };
    (status_symbol(s), color)
}

pub(super) struct Cols {
    pub(super) name: usize,
    pub(super) now: usize,
    pub(super) counts: bool,
    pub(super) cwd: bool,
    pub(super) tokens: bool,
}

/// Fixed columns by priority; NAME and NOW share what is left.
pub(super) fn ledger_cols(width: usize, host: bool) -> Cols {
    let (counts, cwd, tokens) = (width >= 100, width >= 130, width >= 160);
    // glyph, source, age, tools (+1 separator each), plus the NAME and NOW separators.
    let mut fixed = (1 + 1) + (7 + 1) + (4 + 1) + (5 + 1) + 2 + if host { 9 } else { 0 };
    if counts {
        fixed += (5 + 1) + (4 + 1) + (6 + 1);
    }
    if cwd {
        fixed += 22 + 1;
    }
    if tokens {
        fixed += 12 + 1;
    }
    let flex = width.saturating_sub(fixed);
    let name = (flex * 2 / 5).max(24).min(flex);
    Cols { name, now: flex - name, counts, cwd, tokens }
}

pub(super) fn render_ledger(buf: &mut Buffer, area: Rect, state: &mut TracesModalState, theme: &Theme) {
    let dim = Style::default().fg(theme.gray);
    // Tabs.
    let mut x = area.x;
    for tab in 0..=SOURCES.len() {
        let label = tab_source(tab).map_or("All", source_label);
        let style = if tab == state.source_tab {
            Style::default().fg(theme.canvas()).bg(tab_source(tab).map_or(theme.accent_user, |s| source_color(s, theme))).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text_secondary)
        };
        let text = format!(" {label} ");
        if x + text.width() as u16 > area.x + area.width {
            break;
        }
        buf.set_span(x, area.y, &Span::styled(text.as_str(), style), text.width() as u16);
        x += text.width() as u16 + 1;
    }
    let mut flags = Vec::new();
    if state.live {
        flags.push("● live".to_string());
    }
    if state.scanning {
        flags.push("indexing…".to_string());
    }
    if state.errors_only {
        flags.push("errors".into());
    }
    if state.active_only {
        flags.push("active only".into());
    }
    if state.show_all {
        flags.push("all".into());
    }
    match state.host_filter {
        0 => {}
        1 => flags.push("local only".into()),
        n => flags.push(format!("host:{}", state.hosts.get(n - 2).map_or("?", |t| remote::label(t)))),
    }
    if state.sort != Sort::Updated {
        flags.push(format!("sort:{:?}", state.sort).to_lowercase());
    }
    let (active, failed, total) = state.counts();
    let mut counts = Vec::new();
    if active > 0 {
        counts.push(format!("{active} active"));
    }
    if failed > 0 {
        counts.push(format!("{failed} failed"));
    }
    counts.push(format!("{total} sessions"));
    flags.push(counts.join(" · "));
    let right = flags.join(" · ");
    let rw = right.width() as u16;
    if area.width > rw && x < area.x + area.width - rw {
        buf.set_span(area.x + area.width - rw, area.y, &Span::styled(right.as_str(), dim), rw);
    }

    // Search line.
    let search_y = area.y + 1;
    let (text, style) = match (state.typing == Typing::Ledger, state.query.is_empty()) {
        (true, _) => (format!("/{}▏", state.query), Style::default().fg(theme.text_primary)),
        (false, true) => ("/ to search titles, cwd, model · Enter searches events too".into(), dim),
        (false, false) => (format!("/{}{}", state.query, if state.deep { "  (events)" } else { "" }), Style::default().fg(theme.fuzzy_accent)),
    };
    // A red health line takes the right of the search row; the search hint yields to it.
    let remote_alert = (!state.remote_err.is_empty()).then(|| {
        let mut v: Vec<&String> = state.remote_err.values().collect();
        v.sort();
        v.into_iter().cloned().collect::<Vec<_>>().join(" · ")
    });
    let alert = state.health.clone().or(remote_alert);
    let health_w = alert.as_deref().map_or(0, |h| h.width().min(area.width as usize * 2 / 3)) as u16;
    if let Some(health) = &alert {
        let red = Style::default().fg(theme.accent_error).add_modifier(Modifier::BOLD);
        buf.set_span(area.x + area.width - health_w, search_y, &Span::styled(truncate_str(health, health_w as usize).as_str(), red), health_w);
    }
    let search_w = area.width.saturating_sub(health_w + u16::from(health_w > 0));
    buf.set_span(area.x, search_y, &Span::styled(truncate_str(&text, search_w as usize).as_str(), style), search_w);

    let status_rows = u16::from(state.status.is_some());
    let list = Rect { y: area.y + 3, height: area.height.saturating_sub(3 + status_rows), ..area };
    state.hit_list = Some(HitList { rect: list, mode: Mode::List });
    let show_host = !state.hosts.is_empty();
    let c = ledger_cols(area.width as usize, show_host);
    let mut head: Vec<(String, usize, Style)> = vec![
        (" ".into(), 1, dim),
        ("SOURCE".into(), 7, dim),
        ("NAME".into(), c.name, dim),
        ("NOW".into(), c.now, dim),
        ("AGE".into(), 4, dim),
        ("TOOLS".into(), 5, dim),
    ];
    if show_host {
        head.insert(2, ("HOST".into(), 8, dim));
    }
    if c.counts {
        head.extend([("  EVT".into(), 5, dim), (" ERR".into(), 4, dim), ("   DUR".into(), 6, dim)]);
    }
    if c.cwd {
        head.push(("CWD".into(), 22, dim));
    }
    if c.tokens {
        head.push(("   IN/OUT".into(), 12, dim));
    }
    put_row(buf, area, area.y + 2, &head);
    if state.ledger.is_empty() {
        let msg = if state.scanning { "Indexing local sessions…" } else { "No sessions match. (a shows every session)" };
        buf.set_span(list.x, list.y, &Span::styled(msg, dim), list.width);
    }
    keep_visible(state.selected, &mut state.scroll, list.height as usize);
    let now = now_ms();
    for (i, &n) in state.ledger.iter().enumerate().skip(state.scroll).take(list.height as usize) {
        let y = list.y + (i - state.scroll) as u16;
        let selected = i == state.selected;
        let base = if selected { Style::default().bg(theme.bg_highlight).fg(theme.text_primary) } else { Style::default().fg(theme.text_primary) };
        if selected {
            fill(buf, list, y, base);
        }
        let Some(node) = state.nodes.get(n) else { continue };
        match &node.item {
            Item::More { hidden, .. } => put_row(buf, list, y, &{
                let mut v = vec![(" ".into(), 1, base), ("".into(), 7, base)];
                if show_host {
                    v.push(("".into(), 8, base));
                }
                v.push((format!("{}  +{hidden} more (l)", guide_prefix(&node.guides)), c.name, base.fg(theme.gray)));
                v
            }),
            Item::Row { row: s } => {
                let (glyph, glyph_color) = status_glyph(s, theme);
                let foldable = state.tree.has_children(n);
                let collapsed = foldable && state.tree.nodes.get(n).is_some_and(|x| state.folds.is_collapsed(&x.key));
                let fold = match (foldable, collapsed) {
                    (false, _) => "  ".to_string(),
                    (true, true) => format!("{} ", crate::glyphs::chevron()),
                    (true, false) => format!("{} ", crate::glyphs::chevron_down()),
                };
                let mut name = format!("{}{fold}{}", guide_prefix(&node.guides), clean_name(s));
                if collapsed {
                    // The hidden count stays visible; the name gives way to it.
                    let tag = format!(" (+{})", node.hidden);
                    name = format!("{}{tag}", truncate_str(&name, c.name.saturating_sub(tag.width())).as_str());
                }
                let running = s.status == Status::Active;
                let now_text = one_line(s.now.as_deref().unwrap_or_default());
                let mut v = vec![
                    (glyph.to_string(), 1, base.fg(glyph_color)),
                    (source_label(&s.source).to_string(), 7, base.fg(source_color(&s.source, theme))),
                    (name, c.name, base),
                    (now_text, c.now, base.fg(if running { theme.text_secondary } else { theme.gray })),
                    (format!("{:>4}", age_of(s, now)), 4, base.fg(theme.text_secondary)),
                    (format!("{:>5}", s.tool_count), 5, base.fg(theme.accent_tool)),
                ];
                if show_host {
                    v.insert(2, (s.host.clone().unwrap_or_default(), 8, base.fg(theme.accent_user)));
                }
                if c.counts {
                    v.push((format!("{:>5}", s.event_count), 5, base.fg(theme.text_secondary)));
                    v.push((if s.error_count > 0 { format!("{:>4}", s.error_count) } else { String::new() }, 4, base.fg(theme.accent_error)));
                    v.push((format!("{:>6}", fmt_duration(s.duration_ms)), 6, base.fg(theme.text_secondary)));
                }
                if c.cwd {
                    v.push((s.cwd.clone().or_else(|| s.model.clone()).unwrap_or_default(), 22, base.fg(theme.path)));
                }
                if c.tokens {
                    v.push((format!("{:>5}/{:<6}", fmt_tokens(s.input_tokens), fmt_tokens(s.output_tokens)), 12, base.fg(theme.gray_bright)));
                }
                put_row(buf, list, y, &v);
            }
        }
    }
    render_status(buf, area, state, theme);
}

pub(super) fn render_status(buf: &mut Buffer, area: Rect, state: &TracesModalState, theme: &Theme) {
    if let Some(status) = &state.status {
        let y = area.y + area.height - 1;
        buf.set_span(
            area.x,
            y,
            &Span::styled(truncate_str(status, area.width as usize).as_str(), Style::default().fg(theme.accent_user).add_modifier(Modifier::BOLD)),
            area.width,
        );
    }
}

pub(super) fn role_chip(e: &EventRow) -> &'static str {
    match (e.kind.as_str(), e.role.as_deref()) {
        (_, Some("tool_result")) => "RESULT",
        ("tool", _) => "TOOL",
        (_, Some("user")) => "USER",
        (_, Some("assistant")) => "ASSIST",
        ("reasoning", _) => "THINK",
        ("system", _) => "SYSTEM",
        ("step", _) => "STEP",
        ("turn", _) => "TURN",
        ("telemetry", _) => "TOKENS",
        _ => "EVENT",
    }
}

pub(super) fn role_glyph(e: &EventRow) -> &'static str {
    match (e.is_error, e.kind.as_str(), e.role.as_deref()) {
        (true, _, _) => "✗",
        (_, _, Some("tool_result")) => "✓",
        (_, "tool", _) => "▸",
        (_, _, Some("assistant")) => "◆",
        (_, _, Some("user")) => "›",
        (_, "reasoning", _) => "?",
        (_, "telemetry", _) => "$",
        (_, "system", _) => "*",
        _ => "·",
    }
}

pub(super) fn fmt_token_pair(e: &EventRow) -> String {
    format!("⇅{:>5}/{:<6}", fmt_tokens(e.input_tokens), fmt_tokens(e.output_tokens))
}

pub(super) fn echoed(column: &str, row_text: &str) -> bool {
    let c = column.trim();
    c.chars().any(|ch| ch != '-' && ch != '/') && row_text.to_ascii_lowercase().contains(&c.to_ascii_lowercase())
}

pub(super) fn text_has_title(title: &str, text: &str) -> bool {
    let title = title.trim();
    let text = text.trim_start();
    text.get(..title.len()).is_some_and(|h| !title.is_empty() && h.eq_ignore_ascii_case(title))
        && text.get(title.len()..).is_some_and(|r| r.chars().next().is_none_or(|c| c.is_whitespace()))
}

pub(super) fn event_cols(width: usize, e: &EventRow, row_text: &str) -> (bool, bool, bool, usize) {
    let chip = width >= 100 && !echoed(role_chip(e), row_text);
    let age = width >= 120 && !echoed(&fmt_time(e.timestamp, false), row_text);
    let has_tokens = e.input_tokens.is_some() || e.output_tokens.is_some();
    let tokens = width >= 120 && has_tokens && !echoed(&fmt_token_pair(e), row_text);
    let used = 9 + usize::from(chip) * 7 + usize::from(age) * 9 + usize::from(tokens) * 14;
    (chip, age, tokens, width.saturating_sub(used))
}

pub(super) fn chip_color(e: &EventRow, theme: &Theme) -> Color {
    if e.is_error {
        theme.accent_error
    } else if e.kind == "tool" {
        theme.accent_tool
    } else if e.role.as_deref() == Some("user") || e.kind == "system" || e.kind == "reasoning" {
        theme.accent_user
    } else {
        theme.accent_assistant
    }
}

pub(super) const SHADES: [char; 5] = [' ', '░', '▒', '▓', '█'];

/// Bucket of event `i` out of `n` given the time span `(lo, hi)`: by time when it has one, else by position.
pub(super) fn bucket_of(events: &[EventRow], i: usize, n: usize, span: (Option<i64>, Option<i64>)) -> usize {
    let frac = match (events[i].timestamp, span) {
        (Some(t), (Some(a), Some(b))) if b > a => (t - a) as f64 / (b - a) as f64,
        _ => i as f64 / (events.len().max(2) - 1) as f64,
    };
    ((frac * (n - 1) as f64).round() as usize).min(n - 1)
}

pub(super) fn time_span(events: &[EventRow]) -> (Option<i64>, Option<i64>) {
    let stamps = events.iter().filter_map(|e| e.timestamp);
    (stamps.clone().min(), stamps.max())
}

/// Per-bucket (event count, has error, turn starts here) over `n` buckets.
pub(super) fn bucket_events(events: &[EventRow], n: usize) -> Vec<(u32, bool, bool)> {
    let mut out = vec![(0u32, false, false); n];
    if n == 0 {
        return out;
    }
    let span = time_span(events);
    let mut prev_turn = None;
    for (i, e) in events.iter().enumerate() {
        let b = &mut out[bucket_of(events, i, n, span)];
        b.0 += 1;
        b.1 |= e.is_error;
        if e.turn.is_some() && e.turn != prev_turn {
            b.2 = true;
        }
        prev_turn = e.turn.or(prev_turn);
    }
    out
}

/// Two lines: shaded activity per bucket (red where something failed), then turn starts `│` and the cursor `▲`.
pub(super) fn render_strip(buf: &mut Buffer, area: Rect, events: &[EventRow], selected: usize, theme: &Theme) {
    let gutter = 9u16;
    let n = area.width.saturating_sub(gutter) as usize;
    buf.set_span(area.x, area.y, &Span::styled("ACTIVITY", Style::default().fg(theme.gray)), gutter);
    if n == 0 || events.is_empty() {
        return;
    }
    let buckets = bucket_events(events, n);
    let max = buckets.iter().map(|b| b.0).max().unwrap_or(0).max(1) as usize;
    for (i, (count, err, turn)) in buckets.iter().enumerate() {
        let x = area.x + gutter + i as u16;
        if *count > 0 {
            let level = (*count as usize * 4).div_ceil(max).clamp(1, 4);
            let fg = if *err { theme.accent_error } else { theme.accent_assistant };
            buf.set_span(x, area.y, &Span::styled(SHADES[level].to_string().as_str(), Style::default().fg(fg)), 1);
        }
        if *turn {
            buf.set_span(x, area.y + 1, &Span::styled("│", Style::default().fg(theme.gray_dim)), 1);
        }
    }
    if selected < events.len() {
        let at = area.x + gutter + bucket_of(events, selected, n, time_span(events)) as u16;
        buf.set_span(at, area.y + 1, &Span::styled("▲", Style::default().fg(theme.text_primary).add_modifier(Modifier::BOLD)), 1);
    }
}

/// Rows in the inspector session header: chip, meta, activity strip, cwd or filter.
pub(super) const FULL_HEADER_ROWS: u16 = 5;

/// `ctx N%`, or None when the session carries no context numbers.
pub(super) fn ctx_pct(session: &SessionRow) -> Option<String> {
    match (session.context_tokens, session.context_window) {
        (Some(used), Some(window)) if window > 0 => Some(format!("ctx {}%", (used.max(0) as i128 * 100 / window as i128).clamp(0, 100))),
        _ => None,
    }
}

/// `claude-sonnet-5-5-20250929` → `sonnet-5-5`.
pub(super) fn short_model(model: &str) -> &str {
    let m = model.strip_prefix("claude-").unwrap_or(model);
    match m.rsplit_once('-') {
        Some((head, date)) if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => m,
    }
}

/// One muted row: `source · model · title · N events · K tools · ctx%`. The title clips so the counts stay.
pub(super) fn render_compact_header(buf: &mut Buffer, area: Rect, state: &TracesModalState, theme: &Theme) {
    let Some(session) = state.session.clone() else { return };
    if area.width == 0 { return; }
    let mut tail = format!(" · {} · {}", count_of(session.event_count.max(0) as usize, "event", "events"), count_of(session.tool_count.max(0) as usize, "tool", "tools"));
    if let Some(ctx) = ctx_pct(&session) { tail.push_str(&format!(" · {ctx}")); }
    if state.follow { tail.push_str(" · FOL"); }
    if let Some(p) = &state.parent_name { tail.push_str(&format!(" · ↑ {p}")); }
    if state.events.len() >= EVENT_PAGE && session.event_count > state.events.len() as i64 && !state.filtering() && !(session.host.is_some() && state.remote_loading) {
        tail.push_str(&format!(" · showing {}/{}", state.events.len(), session.event_count));
    }
    let mut marks: Vec<String> = Vec::new();
    if state.event_errors_only { marks.push("errors only".into()); }
    if state.include_noise { marks.push("noise shown".into()); }
    if let Some(t) = state.tool_filter.and_then(|i| state.tools.get(i)) { marks.push(format!("tool:{t}")); }
    match state.typing {
        Typing::Events => marks.push(format!("/{}▏", state.event_query)),
        _ if !state.event_query.is_empty() => marks.push(format!("/{}", state.event_query)),
        _ => {}
    }
    if !marks.is_empty() {
        tail.push_str(&format!(" · {} · {} matching", marks.join(" · "), state.hidden.iter().filter(|h| !**h).count()));
    }
    let width = area.width as usize;
    let source = source_label(&session.source);
    let head = match session.model.as_deref() {
        Some(model) => {
            let full = session
                .previous_model
                .as_ref()
                .and_then(|_| session.model_label())
                .filter(|label| source.width() + 3 + label.width() + tail.width() <= width);
            format!(
                "{source} · {}",
                full.as_deref().unwrap_or_else(|| short_model(model))
            )
        }
        None => source.to_string(),
    };
    let prefix = format!("{head} · ");
    let name = clean_name(&session);
    let budget = width.saturating_sub(prefix.width() + tail.width());
    let name = if budget == 0 || name.is_empty() { String::new() } else if name.width() > budget { ellipsize(&name, budget).trim_end().to_string() } else { name };
    let line = if name.is_empty() { format!("{head}{tail}") } else { format!("{prefix}{name}{tail}") };
    buf.set_span(area.x, area.y, &Span::styled(truncate_str(&line, width).as_str(), Style::default().fg(theme.gray)), area.width);
}

pub(super) fn render_trajectory(buf: &mut Buffer, area: Rect, state: &mut TracesModalState, theme: &Theme) {
    if state.peek.is_some() {
        render_inspector(buf, area, state, theme);
        return;
    }
    let Some(session) = state.session.clone() else { return };
    let dim = Style::default().fg(theme.gray);
    // Inspector keeps the block below. Trajectory draws one muted row and skips it.
    if state.mode != Mode::Inspector {
        render_compact_header(buf, area, state, theme);
    } else {
        let chip = format!(" {} ", source_label(&session.source));
        let cw = chip.width() as u16;
        buf.set_span(area.x, area.y, &Span::styled(chip.as_str(), Style::default().fg(theme.canvas()).bg(source_color(&session.source, theme)).add_modifier(Modifier::BOLD)), cw);
        let title_w = area.width.saturating_sub(cw + 1) as usize;
        buf.set_span(area.x + cw + 1, area.y, &Span::styled(truncate_str(&clean_name(&session), title_w).as_str(), Style::default().fg(theme.text_primary).add_modifier(Modifier::BOLD)), title_w as u16);

        // Meta line: status, agent type / model, age, counts, parent.
        let (glyph, glyph_color) = status_glyph(&session, theme);
        let mut segs: Vec<(String, Style)> = vec![(
            format!(
                "{glyph} {}",
                if session.failed && session.status != Status::Active {
                    "failed"
                } else {
                    session.status.as_str()
                }
            ),
            Style::default().fg(glyph_color),
        )];
        for t in [session.agent_type.clone(), session.model_label()]
            .into_iter()
            .flatten()
        {
            segs.push((t, dim));
        }
        let age = age_of(&session, now_ms());
        segs.push((if age == "now" || age == "-" { age } else { format!("{age} ago") }, dim));
        segs.push((format!("{} evt · {} tools · {}", session.event_count, session.tool_count, fmt_duration(session.duration_ms)), dim));
        if let Some(p) = &state.parent_name {
            segs.push((format!("↑ {p}"), Style::default().fg(theme.accent_user)));
        }
        // A full page with more events on the session is a silent cap. A filter hides rows on purpose,
        // and a remote fetch still in flight has not settled on this page.
        if state.events.len() >= EVENT_PAGE
            && session.event_count > state.events.len() as i64
            && !state.filtering()
            && !(session.host.is_some() && state.remote_loading)
        {
            segs.push((format!("showing {}/{}", state.events.len(), session.event_count), Style::default().fg(theme.accent_user)));
        }
        let mut x = area.x;
        let right = area.x + area.width;
        for (i, (text, style)) in segs.iter().enumerate() {
            if i > 0 {
                if x + 3 >= right {
                    break;
                }
                buf.set_span(x, area.y + 1, &Span::styled(" · ", dim), 3);
                x += 3;
            }
            let w = (text.width() as u16).min(right - x);
            buf.set_span(x, area.y + 1, &Span::styled(truncate_str(text, w as usize).as_str(), *style), w);
            x += w;
        }
        render_strip(buf, Rect { y: area.y + 2, height: 2, ..area }, &state.events, state.selected_event().unwrap_or(0), theme);

        let mut filters = Vec::new();
        if state.event_errors_only {
            filters.push("errors only".to_string());
        }
        if state.include_noise {
            filters.push("noise shown".to_string());
        }
        if let Some(t) = state.tool_filter.and_then(|i| state.tools.get(i)) {
            filters.push(format!("tool:{t}"));
        }
        let search = match state.typing {
            Typing::Events => format!("/{}▏", state.event_query),
            _ if !state.event_query.is_empty() => format!("/{}", state.event_query),
            _ => String::new(),
        };
        if !search.is_empty() {
            filters.push(search);
        }
        let line = if filters.is_empty() {
            session.cwd.clone().unwrap_or_else(|| session.file_path.display().to_string())
        } else {
            format!("{} · {} matching", filters.join(" · "), state.hidden.iter().filter(|h| !**h).count())
        };
        buf.set_span(area.x, area.y + 4, &Span::styled(truncate_str(&line, area.width as usize).as_str(), Style::default().fg(theme.fuzzy_accent)), area.width);
        return;
    }

    let status_rows = u16::from(state.status.is_some());
    let list = Rect { y: area.y + 1, height: area.height.saturating_sub(1 + status_rows), ..area };
    state.hit_list = Some(HitList { rect: list, mode: Mode::Trajectory });
    // Outline rows are built for this text width. A resize, or an opener body that changed its prompt,
    // rebuilds them here, before anything is measured.
    let text_w = (list.width as usize).saturating_sub(TEXT_COL);
    if text_w != state.outline_w || state.dirty_outline {
        state.outline_w = text_w;
        state.dirty_outline = false;
        state.rebuild_outline();
    }
    if state.oshown.is_empty() {
        let msg = if state.remote_loading { "Fetching events over ssh…" } else { "No events match." };
        buf.set_span(list.x, list.y, &Span::styled(msg, dim), list.width);
    }
    // Body rows are as tall as their wrapped text, so scrolling works in lines, not rows.
    // An expanded body with nothing past the header is height 0: not drawn, not selectable.
    // `gaps` is render-only: spacers never enter the outline, so selection still steps by row.
    let height = list.height as usize;
    let mut bodies = state.body_rows(text_w);
    let mut heights = row_heights(&bodies);
    state.note_heights(&heights);
    let mut gaps = row_gaps(state, &heights, height);
    place_scroll(state, &heights, &gaps, height);
    // Load the bodies on screen; one cached right here changes row heights, so measure again.
    if state.ensure_bodies(state.event_scroll, height) {
        if state.dirty_outline {
            state.dirty_outline = false;
            state.rebuild_outline();
        }
        bodies = state.body_rows(text_w);
        heights = row_heights(&bodies);
        state.note_heights(&heights);
        gaps = row_gaps(state, &heights, height);
        place_scroll(state, &heights, &gaps, height);
    }

    let bottom = list.y + list.height;
    state.anchor = None;
    let sel = state.sel_pos();
    let mut y = list.y;
    for (k, &n) in state.oshown.iter().enumerate().skip(state.event_scroll) {
        let h = heights.get(k).copied().unwrap_or(1) as u16;
        let (pre, post) = gaps.get(k).copied().unwrap_or((0, 0));
        // A spacer above the first drawn line would be a blank at the top of the list.
        if y > list.y {
            skip_lines(&mut y, pre, bottom);
        }
        if y >= bottom {
            break;
        }
        // Nothing to draw. Keep a spacer that belongs to this row (a block's trailing gap sits on
        // its last row, which may itself be empty).
        if h == 0 {
            skip_lines(&mut y, post, bottom);
            continue;
        }
        let span = h.min(bottom - y);
        let selected = k == sel;
        if selected {
            state.anchor = state.outline.nodes.get(n).map(|x| (x.key.clone(), usize::from(y - list.y)));
        }
        let base = if selected { Style::default().bg(theme.bg_highlight).fg(theme.text_primary) } else { Style::default().fg(theme.text_primary) };
        if selected {
            for dy in 0..span {
                fill(buf, list, y + dy, base);
            }
        }
        let depth = state.outline.nodes.get(n).map_or(0, |x| x.depth);
        let indent = "  ".repeat(depth);
        let mark = state.fold_mark(n);
        match state.outline_items.get(n) {
            Some(OutlineItem::Turn {
                event,
                tools,
                msgs,
                errors,
                ..
            }) => {
                let Some(e) = state.events.get(*event) else {
                    y += h;
                    skip_lines(&mut y, post, bottom);
                    continue;
                };
                // The header is the prompt's first line; the counts follow it, in every state.
                let (head, suffix) = turn_head(
                    &one_line(index_text(e)),
                    text_w,
                    &turn_counts(*tools, *msgs, *errors),
                );
                let text = format!("{indent}{mark}{head}{suffix}");
                put_row(
                    buf,
                    list,
                    y,
                    &[
                        (
                            format!("{:>6}", format!("#{}", e.line)),
                            6,
                            base.fg(theme.gray),
                        ),
                        (
                            role_chip(e).to_string(),
                            6,
                            base.fg(chip_color(e, theme)).add_modifier(Modifier::BOLD),
                        ),
                        (text, text_w, base.add_modifier(Modifier::BOLD)),
                    ],
                );
            }
            Some(OutlineItem::Run { count, errors, .. }) => {
                let mut text = format!("{indent}{mark}{}", count_of(*count, "tool call", "tool calls"));
                if *errors > 0 {
                    text.push_str(&format!("  · ✗{errors}"));
                }
                put_row(buf, list, y, &[(String::new(), 6, base), (String::new(), 6, base), (text, text_w, base.fg(theme.accent_tool))]);
            }
            Some(OutlineItem::Event(i)) => {
                let Some(e) = state.events.get(*i) else {
                    y += h;
                    skip_lines(&mut y, post, bottom);
                    continue;
                };
                // Noise (only present when `n` is on) is dimmed.
                let (text_style, chip_fg) = if e.noise { (base.fg(theme.gray_dim), theme.gray_dim) } else { (base, chip_color(e, theme)) };
                let eh = state.event_head(*i, depth, list.width as usize);
                let body_style = if is_result(e) && e.is_error { text_style.fg(theme.accent_error) } else { text_style };
                let mut cells = vec![
                    (format!("{:>6}", format!("#{}", e.line)), 6, base.fg(theme.gray)),
                    (role_glyph(e).to_string(), 1, base.fg(chip_fg).add_modifier(Modifier::BOLD)),
                ];
                if eh.chip {
                    cells.push((role_chip(e).to_string(), 6, base.fg(chip_fg).add_modifier(Modifier::BOLD)));
                }
                cells.push((format!("{indent}{mark}{}{}", eh.title, eh.head), eh.body_w, body_style));
                if eh.suffix_w > 0 {
                    cells.push((eh.suffix, eh.suffix_w, base.fg(if eh.failed { theme.accent_error } else { theme.accent_success })));
                }
                if eh.age {
                    cells.push((fmt_time(e.timestamp, false), 8, base.fg(theme.text_secondary)));
                }
                if eh.tokens {
                    cells.push((fmt_token_pair(e), 13, base.fg(theme.gray_bright)));
                }
                put_row(buf, list, y, &cells);
            }
            Some(OutlineItem::Body(_)) => {
                let indent_w = (2 * depth).min(text_w);
                // A failed call's result section (after its separator) is drawn in the error colour.
                let failed = matches!(state.outline_items.get(n), Some(OutlineItem::Body(i)) if state.folded.get(*i).and_then(Option::as_ref).is_some_and(|f| f.error));
                let mut in_result = false;
                for (dy, line) in bodies
                    .get(k)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .take(span as usize)
                    .enumerate()
                {
                    in_result |= traces_body::is_sep(line);
                    let fg = if in_result && failed { theme.accent_error } else { theme.text_secondary };
                    let text = format!("{}{line}", " ".repeat(indent_w));
                    put_row(buf, list, y + dy as u16, &[(String::new(), 6, base), (String::new(), 6, base), (text, text_w, base.fg(fg))]);
                }
            }
            Some(OutlineItem::Prompt(_) | OutlineItem::PromptRest(_)) => {
                // Continuation rows: under the turn's header text, in its style.
                let pad = " ".repeat(MARK_W);
                for (dy, line) in bodies
                    .get(k)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .take(span as usize)
                    .enumerate()
                {
                    let text = format!("{pad}{line}");
                    put_row(
                        buf,
                        list,
                        y + dy as u16,
                        &[
                            (String::new(), 6, base),
                            (String::new(), 6, base),
                            (text, text_w, base.add_modifier(Modifier::BOLD)),
                        ],
                    );
                }
            }
            Some(OutlineItem::PromptMore(_)) => {
                let total = state.prompt_rows_at(n, text_w).len();
                let text = format!("{mark}{}", more_label(total));
                put_row(
                    buf,
                    list,
                    y,
                    &[
                        (String::new(), 6, base),
                        (String::new(), 6, base),
                        (text, text_w, base.fg(theme.gray)),
                    ],
                );
            }
            None => {}
        }
        y += h;
        skip_lines(&mut y, post, bottom);
    }
    render_status(buf, area, state, theme);
}

/// Moves `y` down `n` lines, stopping at `bottom`. The cells stay untouched, so a spacer is blank
/// and carries neither the selection fill nor a result colour.
pub(super) fn skip_lines(y: &mut u16, n: u16, bottom: u16) {
    for _ in 0..n {
        if *y >= bottom {
            break;
        }
        *y += 1;
    }
}

/// Lines per shown row: a body is as tall as its wrapped text (`Some([])` is 0), every other row is one line.
pub(super) fn row_heights(bodies: &[Option<Vec<String>>]) -> Vec<usize> {
    bodies.iter().map(|b| b.as_ref().map_or(1, Vec::len)).collect()
}

/// `1 tool` / `3 tools`.
pub(super) fn count_of(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A turn's counts after its header text: `  · 3 tools · 1 msg · ✗1`. Empty when there are none.
pub(super) fn turn_counts(tools: usize, msgs: usize, errors: usize) -> String {
    let mut parts = Vec::new();
    if tools > 0 {
        parts.push(count_of(tools, "tool", "tools"));
    }
    if msgs > 0 {
        parts.push(count_of(msgs, "msg", "msgs"));
    }
    if errors > 0 {
        parts.push(format!("✗{errors}"));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("  · {}", parts.join(" · "))
    }
}

/// A turn row's header at `text_w` cells: the first line of its prompt `src` (one line already), and the
/// counts `suffix`. The suffix goes when the prompt would keep fewer than `MIN_HEAD_W` cells beside it.
pub(super) fn turn_head(src: &str, text_w: usize, suffix: &str) -> (String, String) {
    let avail = text_w.saturating_sub(MARK_W);
    let sw = suffix.width();
    if sw > 0 && avail.saturating_sub(sw) >= MIN_HEAD_W {
        (first_line(src, avail - sw), suffix.to_string())
    } else {
        (first_line(src, avail), String::new())
    }
}

/// The first line `word_wrap` makes of `src` at `w` cells; empty for empty text.
pub(super) fn first_line(src: &str, w: usize) -> String {
    modal_window::word_wrap(src, w.max(1))
        .first()
        .map(|l| l.to_string())
        .unwrap_or_default()
}

/// The text an event's header and prompt are drawn from. A message row shows its preview (its text, not a
/// tool call's summary), else its detail; other rows show their intent, else their detail, else their preview.
pub(super) fn index_text(e: &EventRow) -> &str {
    let detail = e.intent.as_deref().filter(|d| !d.is_empty()).or(e.detail.as_deref().filter(|d| !d.is_empty()));
    let preview = (!e.preview.is_empty()).then_some(e.preview.as_str());
    if traces_outline::is_message(e) {
        preview.or(detail).unwrap_or_default()
    } else {
        detail.or(preview).unwrap_or_default()
    }
}

/// The text a header's continuation is cut from: `body` with its harness wrappers stripped, when that
/// leaves text; else `body` as it is.
pub(in crate::views) fn continuation_source(body: &str) -> String {
    let clean = xai_grok_traces::normalize::clean_text(body);
    if clean.is_empty() { body.to_string() } else { clean }
}

/// The text a header's continuation is cut from when the event's body is `cached`, else `index`: the index
/// text's preview ellipsis is a truncation marker, not text, so it is dropped.
pub(super) fn continuation_full(cached: Option<&String>, index: &str) -> String {
    match cached {
        Some(body) => continuation_source(body),
        None => index.strip_suffix('…').unwrap_or(index).to_string(),
    }
}

/// `… N more lines` for a prompt of `total` continuation rows; past the `wrap_body` cap, `N+`.
pub(super) fn more_label(total: usize) -> String {
    if total > BODY_LINES {
        format!("… {}+ more lines", BODY_LINES - PROMPT_LEAD)
    } else {
        format!("… {} more lines", total.saturating_sub(PROMPT_LEAD))
    }
}

/// Splits a composed body at its result separator: the event's own text, then the result section (empty
/// when there is none).
pub(in crate::views) fn split_result(text: &str) -> (&str, &str) {
    match [RESULT_SEP, RESULT_ERR_SEP]
        .iter()
        .filter_map(|sep| text.find(*sep))
        .min()
    {
        Some(at) => (
            text.get(..at).unwrap_or(text).trim_end(),
            text.get(at..).unwrap_or_default(),
        ),
        None => (text, ""),
    }
}

/// Byte offset where `want` ends inside `full`, matching from the start with whitespace runs equal. `None`
/// when they disagree or `full` runs out first. The offset is past the last matched non-space char.
pub(super) fn match_end(want: &str, full: &str) -> Option<usize> {
    let want: Vec<char> = want.chars().collect();
    let mut matched = 0;
    let mut end = 0;
    let mut chars = full.char_indices().peekable();
    while let Some(&w) = want.get(matched) {
        let (at, c) = chars.next()?;
        if c.is_whitespace() {
            if matched == 0 {
                continue;
            }
            if w != ' ' {
                return None;
            }
            matched += 1;
            while chars.peek().is_some_and(|&(_, d)| d.is_whitespace()) {
                chars.next();
            }
        } else {
            if w != c {
                return None;
            }
            matched += 1;
            end = at + c.len_utf8();
        }
    }
    Some(end)
}

/// Where a cut at `end` lands on a word: when `full` continues mid-token there, the start of that token,
/// so the continuation begins with the whole word. Otherwise `end`.
pub(super) fn whole_token_at(full: &str, end: usize) -> usize {
    let mid_token = full
        .get(end..)
        .and_then(|s| s.chars().next())
        .is_some_and(|c| !c.is_whitespace());
    if !mid_token {
        return end;
    }
    full.get(..end)
        .unwrap_or_default()
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8())
}

/// What `full` has past `header`, the first line of its header text (`header` is the same one-line source,
/// wrapped). Whitespace runs compare equal, and a header cut mid-token still matches. The matched text and
/// the whitespace after it are dropped; the rest keeps its own lines. A trailing `…` on the header is a
/// preview cut, not text: when the header as-is does not match, it is retried without the `…`, and the
/// continuation then starts at the whole word the cut landed in. `full` comes back unchanged when nothing
/// matches, so no text is lost to a mismatch.
pub(in crate::views) fn continuation(header: &str, full: &str) -> String {
    let header = one_line(header);
    let end = match match_end(&header, full) {
        Some(end) => end,
        None => match header
            .strip_suffix('…')
            .and_then(|bare| match_end(bare, full))
        {
            Some(end) => whole_token_at(full, end),
            None => return full.to_string(),
        },
    };
    full.get(end..).unwrap_or_default().trim_start().to_string()
}

/// The payload opened from the follow screen: the call under the whole pane, no trajectory behind it.
pub(super) fn render_follow_payload(buf: &mut Buffer, area: Rect, state: &mut TracesModalState, theme: &Theme) {
    let call = state.follow_view.as_ref().and_then(|f| f.selected_call()).map(|(_, c)| c.clone());
    let prompt = state.follow_view.as_ref().and_then(|f| f.selected_prompt()).map(|(_, ts)| ts);
    if state.payload.meta {
        let Some(raw) = &state.raw else { return };
        let wrap = state.payload.wrap;
        let lines: Vec<String> = raw.lines().flat_map(|l| if wrap { traces_payload::hard_wrap(l, area.width as usize) } else { vec![l.to_string()] }).collect();
        state.raw_scroll = state.raw_scroll.min(lines.len().saturating_sub(area.height as usize));
        let dim = Style::default().fg(theme.gray);
        for (i, line) in lines.iter().skip(state.raw_scroll).take(area.height as usize).enumerate() {
            buf.set_span(area.x, area.y + i as u16, &Span::styled(truncate_str(line, area.width as usize).as_str(), dim), area.width);
        }
    } else {
        let head = traces_payload::Head {
            title: call.as_ref().map_or_else(|| if prompt.is_some() { "prompt".to_string() } else { String::new() }, |c| c.tool.clone()),
            running: state.follow_view.as_ref().is_some_and(|f| f.is_live()),
            duration: fmt_duration(call.as_ref().and_then(|c| c.result.as_ref()).and_then(|r| r.ms)),
            time: fmt_time(call.as_ref().map(|c| c.started_ms).or(prompt.flatten()), true),
        };
        traces_payload::render(buf, area, &state.payload, &head, &mut state.raw_scroll, theme);
    }
    render_status(buf, area, state, theme);
}

pub(super) fn render_inspector(buf: &mut Buffer, area: Rect, state: &mut TracesModalState, theme: &Theme) {
    if state.follow_return {
        return render_follow_payload(buf, area, state, theme);
    }
    if state.peek.is_none() {
        render_trajectory(buf, area, state, theme);
    }
    let chrome = if state.session.is_some() && state.peek.is_none() { FULL_HEADER_ROWS } else { 0 };
    let pane = Rect { y: area.y + chrome, height: area.height.saturating_sub(chrome), ..area };
    if pane.height == 0 {
        return;
    }
    let dim = Style::default().fg(theme.gray);
    if state.peek.is_none() && !state.payload.meta {
        let running = state.session.as_ref().is_some_and(|s| s.status == Status::Active);
        let head = match state.selected_event().and_then(|i| state.events.get(i)) {
            Some(e) => traces_payload::Head {
                title: if e.title.is_empty() { role_chip(e).to_string() } else { e.title.clone() },
                running,
                duration: fmt_duration(e.duration_ms),
                time: fmt_time(e.timestamp, true),
            },
            None => traces_payload::Head { title: String::new(), running, duration: String::new(), time: String::new() },
        };
        traces_payload::render(buf, pane, &state.payload, &head, &mut state.raw_scroll, theme);
        render_status(buf, area, state, theme);
        return;
    }
    if let Some(e) = state.selected_event().and_then(|i| state.events.get(i)) {
        let head = format!("{} · line {} · {} · {}", e.event_type, e.line, fmt_time(e.timestamp, true), fmt_duration(e.duration_ms));
        buf.set_span(pane.x, pane.y, &Span::styled(truncate_str(&head, pane.width as usize).as_str(), Style::default().fg(theme.text_primary).add_modifier(Modifier::BOLD)), pane.width);
    }
    let Some(raw) = &state.raw else { return };
    let wrap = state.payload.wrap && state.peek.is_none();
    let lines: Vec<String> = raw.lines().flat_map(|l| if wrap { traces_payload::hard_wrap(l, pane.width as usize) } else { vec![l.to_string()] }).collect();
    let status_rows = u16::from(state.status.is_some());
    let body = Rect { y: pane.y + 2, height: pane.height.saturating_sub(2 + status_rows), ..pane };
    state.raw_scroll = state.raw_scroll.min(lines.len().saturating_sub(body.height as usize));
    for (i, line) in lines.iter().skip(state.raw_scroll).take(body.height as usize).enumerate() {
        let style = if line.trim_start().starts_with('"') { Style::default().fg(theme.text_primary) } else { dim };
        buf.set_span(body.x, body.y + i as u16, &Span::styled(truncate_str(line, body.width as usize).as_str(), style), body.width);
    }
    render_status(buf, area, state, theme);
}
