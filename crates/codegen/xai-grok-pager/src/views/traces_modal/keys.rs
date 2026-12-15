//! Keys and mouse for the traces modal.
use super::*;

/// Esc in a sub-view or an editor is handled here; only the ledger's Esc closes the modal.
pub fn wants_esc(state: &TracesModalState) -> bool {
    // A kept search is cleared by Esc before Esc leaves the list.
    state.typing != Typing::No
        || state.mode != Mode::List
        || !state.query.is_empty()
        || state.cass.is_some()
        || state.steering()
        || state.confirming()
        || state.help
        || state.board.as_ref().is_some_and(|b| b.popup.is_some())
}

/// Mouse in the list and the trajectory. A click selects; a click on the selected row (a double-click)
/// is Enter; the wheel moves by [`WHEEL`] rows; a click on a fold glyph toggles that fold.
/// The inspector ignores the mouse.
pub fn handle_traces_mouse(state: &mut TracesModalState, mouse: &MouseEvent) -> InputOutcome {
    if cass_search::shown(state) {
        return cass_search::handle_mouse(state, mouse);
    }
    match state.mode {
        Mode::Inspector => InputOutcome::Unchanged,
        Mode::Follow if state.board.is_some() => deck::handle_mouse(state, mouse),
        Mode::Follow => match mouse.kind {
            MouseEventKind::ScrollDown => state.wheel(WHEEL),
            MouseEventKind::ScrollUp => state.wheel(-WHEEL),
            _ => InputOutcome::Unchanged,
        },
        Mode::Live => match mouse.kind {
            MouseEventKind::ScrollDown => {
                state.live_wheel(true);
                InputOutcome::Changed
            }
            MouseEventKind::ScrollUp => {
                state.live_wheel(false);
                InputOutcome::Changed
            }
            _ => InputOutcome::Unchanged,
        },
        Mode::List if state.board.is_some() => board::handle_mouse(state, mouse),
        Mode::List | Mode::Trajectory => match mouse.kind {
            MouseEventKind::ScrollDown => state.wheel(WHEEL),
            MouseEventKind::ScrollUp => state.wheel(-WHEEL),
            MouseEventKind::Down(MouseButton::Left) => state.click(mouse.column, mouse.row),
            _ => InputOutcome::Unchanged,
        },
    }
}

pub fn handle_traces_key(state: &mut TracesModalState, key: &KeyEvent) -> InputOutcome {
    let expired = state.expire_status();
    match traces_key(state, key) {
        InputOutcome::Unchanged if expired => InputOutcome::Changed,
        other => other,
    }
}

pub(super) fn traces_key(state: &mut TracesModalState, key: &KeyEvent) -> InputOutcome {
    if key.kind == KeyEventKind::Release {
        return InputOutcome::Unchanged;
    }
    // A warning that a key would act on a session takes every key until confirmed or dismissed.
    if state.confirming() {
        return state.confirm_key(key);
    }
    if state.steering() {
        return state.steer_key(key);
    }
    if state.help {
        state.help = false;
        return InputOutcome::Changed;
    }
    // `S` opens the cass search; while its results are up they own the list's keys.
    if state.mode == Mode::List && state.typing == Typing::No {
        if state.cass.is_some() {
            return cass_search::handle_key(state, key);
        }
        if cass_search::is_open_key(key) {
            state.cass_prompt();
            return InputOutcome::Changed;
        }
    }
    if state.mode == Mode::List && state.typing == Typing::No && state.board.is_some() {
        return board::handle_key(state, key);
    }
    match state.typing {
        Typing::Cass => return cass_search::prompt_key(state, key),
        Typing::Ledger => {
            match key.code {
                KeyCode::Esc => {
                    state.typing = Typing::No;
                    state.query.clear();
                    state.deep = false;
                }
                KeyCode::Enter => {
                    state.typing = Typing::No;
                    state.deep = true;
                }
                _ if edit_line(&mut state.query, key) => state.deep = false,
                _ => return InputOutcome::Unchanged,
            }
            state.selected = 0;
            state.refresh();
            return InputOutcome::Changed;
        }
        Typing::Events => {
            match key.code {
                KeyCode::Esc => {
                    state.typing = Typing::No;
                    state.event_query.clear();
                }
                KeyCode::Enter => state.typing = Typing::No,
                _ if edit_line(&mut state.event_query, key) => {}
                _ => return InputOutcome::Unchanged,
            }
            state.load_events();
            return InputOutcome::Changed;
        }
        Typing::Live => {
            match key.code {
                KeyCode::Esc => {
                    state.typing = Typing::No;
                    state.live_query.clear();
                }
                KeyCode::Enter => state.typing = Typing::No,
                _ if edit_line(&mut state.live_query, key) => {}
                _ => return InputOutcome::Unchanged,
            }
            return InputOutcome::Changed;
        }
        Typing::No => {}
    }
    // The payload scrolls a page on Ctrl-U/D.
    if state.mode == Mode::Inspector && key.modifiers == KeyModifiers::CONTROL && matches!(key.code, KeyCode::Char('u' | 'd')) {
        state.raw_scroll = if key.code == KeyCode::Char('d') { state.raw_scroll + 10 } else { state.raw_scroll.saturating_sub(10) };
        return InputOutcome::Changed;
    }
    // Plain-letter nav keys ignore Ctrl/Alt chords (Ctrl+E is not `e`, Ctrl+R is not `r`). The deck's Ctrl+x is
    // its stop, as `x` is.
    let deck_stop = state.mode == Mode::Follow && state.board.is_some() && key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('x');
    if matches!(key.code, KeyCode::Char(_)) && key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) && !deck_stop {
        return InputOutcome::Unchanged;
    }
    let page = 10;
    match state.mode {
        Mode::List => {
            let len = state.ledger.len();
            match key.code {
                KeyCode::Char('j') | KeyCode::Down => move_sel(&mut state.selected, len, 1),
                KeyCode::Char('k') | KeyCode::Up => move_sel(&mut state.selected, len, -1),
                KeyCode::PageDown => move_sel(&mut state.selected, len, page),
                KeyCode::PageUp => move_sel(&mut state.selected, len, -page),
                KeyCode::Char('g') | KeyCode::Home => state.selected = 0,
                KeyCode::Char('G') | KeyCode::End => move_sel(&mut state.selected, len, isize::MAX / 2),
                KeyCode::Tab | KeyCode::BackTab => {
                    let n = SOURCES.len() + 1;
                    state.source_tab =
                        if key.code == KeyCode::Tab { (state.source_tab + 1) % n } else { (state.source_tab + n - 1) % n };
                    state.selected = 0;
                    state.refresh();
                }
                KeyCode::Char('/') => state.typing = Typing::Ledger,
                KeyCode::Char('L') => state.enter_live(),
                KeyCode::Char('f') => {
                    if !state.open_follow() {
                        return InputOutcome::Unchanged;
                    }
                }
                KeyCode::Char('x') => {
                    state.errors_only = !state.errors_only;
                    state.refresh();
                }
                KeyCode::Char('a') => {
                    state.show_all = !state.show_all;
                    state.selected = 0;
                    state.refresh();
                }
                KeyCode::Char('H') if !state.hosts.is_empty() => {
                    state.host_filter = (state.host_filter + 1) % (state.hosts.len() + 2);
                    state.selected = 0;
                    state.rebuild_ledger();
                }
                KeyCode::Char('A') => {
                    state.active_only = !state.active_only;
                    state.refresh();
                }
                KeyCode::Right | KeyCode::Char('l') => {
                    if !state.expand_selected() {
                        return InputOutcome::Unchanged;
                    }
                }
                KeyCode::Left | KeyCode::Char('h') => {
                    if !state.collapse_selected() {
                        return InputOutcome::Unchanged;
                    }
                }
                KeyCode::Char('e' | ' ') => {
                    if !state.toggle_selected() {
                        return InputOutcome::Unchanged;
                    }
                }
                KeyCode::Char('E') => {
                    if !state.fold_with(|f, t, _| f.toggle_all(t)) {
                        return InputOutcome::Unchanged;
                    }
                }
                KeyCode::Char('>') => {
                    if !state.fold_with(|f, t, n| f.expand_subtree(t, n)) {
                        return InputOutcome::Unchanged;
                    }
                }
                KeyCode::Char('<') => {
                    if !state.fold_with(|f, t, n| f.collapse_subtree(t, n)) {
                        return InputOutcome::Unchanged;
                    }
                }
                KeyCode::Char('s') => {
                    state.sort = match state.sort {
                        Sort::Updated => Sort::Started,
                        Sort::Started => Sort::Events,
                        Sort::Events => Sort::Duration,
                        Sort::Duration => Sort::Errors,
                        Sort::Errors => Sort::Updated,
                    };
                    state.refresh();
                }
                KeyCode::Char('R') => {
                    state.scanning = true;
                    return InputOutcome::Action(Action::TracesRescan);
                }
                KeyCode::Char('r') => return state.resume(state.selected_session().cloned()),
                KeyCode::Char('y') => return state.copy_session(state.selected_session().cloned()),
                KeyCode::Enter => {
                    if !state.expand_selected_more() {
                        if let Some(row) = state.past_to_open() {
                            let row = Box::new(row);
                            let open = if row.source == "grok" { Action::TracesOpenGrok(row) } else { Action::TracesOpenClaude(row) };
                            return InputOutcome::Action(open);
                        }
                        if let Some(row) = state.live_to_open() {
                            return InputOutcome::Action(Action::TracesOpenClaude(Box::new(row)));
                        }
                        if state.selected_live() {
                            state.open_follow();
                        } else {
                            state.open_selected();
                        }
                    }
                }
                _ => return InputOutcome::Unchanged,
            }
        }
        Mode::Follow if state.board.is_some() => return deck::handle_key(state, key),
        Mode::Follow => match key.code {
            KeyCode::Esc | KeyCode::Char('q') => state.leave_follow(),
            KeyCode::Enter => {
                if !state.follow_inspect() {
                    return InputOutcome::Unchanged;
                }
            }
            KeyCode::Char('o') => state.follow_trajectory(),
            KeyCode::Char('f') => {
                if !state.follow_into() {
                    return InputOutcome::Unchanged;
                }
            }
            KeyCode::Char('p') => {
                if !state.follow_parent() {
                    return InputOutcome::Unchanged;
                }
            }
            code => {
                if !state.follow_view.as_mut().is_some_and(|f| f.key(code)) {
                    return InputOutcome::Unchanged;
                }
            }
        },
        Mode::Live => {
            state.clear_status();
            match key.code {
                KeyCode::Char('j') | KeyCode::Down => state.live_move(1),
                KeyCode::Char('k') | KeyCode::Up => state.live_move(-1),
                KeyCode::PageDown => state.live_move(page),
                KeyCode::PageUp => state.live_move(-page),
                KeyCode::Char('g') | KeyCode::Home => state.live_move(isize::MIN / 2),
                KeyCode::Char('G') | KeyCode::End => state.live_move(isize::MAX / 2),
                KeyCode::Left | KeyCode::Char('h') => return state.live_collapse(),
                KeyCode::Right | KeyCode::Char('l') => return state.live_expand(),
                KeyCode::Char('c') => return state.live_toggle(),
                KeyCode::Char('o') | KeyCode::Enter => {
                    if let Some(action) = state.live_open() {
                        return InputOutcome::Action(action);
                    }
                }
                KeyCode::Char('/') => state.typing = Typing::Live,
                KeyCode::Char('q') => state.live_back(),
                KeyCode::Esc if !state.live_query.is_empty() => state.live_query.clear(),
                KeyCode::Esc => state.live_back(),
                _ => return InputOutcome::Unchanged,
            }
        }
        Mode::Trajectory if state.peek.is_some() => match key.code {
            KeyCode::Esc => state.close_peek(),
            KeyCode::Char('j') | KeyCode::Down => state.raw_scroll += 1,
            KeyCode::Char('k') | KeyCode::Up => state.raw_scroll = state.raw_scroll.saturating_sub(1),
            _ => return InputOutcome::Unchanged,
        },
        Mode::Trajectory => {
            let len = state.oshown.len();
            let nav = matches!(
                key.code,
                KeyCode::Char('j' | 'k' | 'g' | 'G') | KeyCode::Down | KeyCode::Up | KeyCode::PageDown | KeyCode::PageUp | KeyCode::Home | KeyCode::End
            );
            match key.code {
                KeyCode::Esc => state.leave_trajectory(),
                KeyCode::Char('j') | KeyCode::Down => state.step(1),
                KeyCode::Char('k') | KeyCode::Up => state.step(-1),
                KeyCode::PageDown => state.step(page),
                KeyCode::PageUp => state.step(-page),
                KeyCode::Char('g') | KeyCode::Home => state.goto(0),
                KeyCode::Char('G') | KeyCode::End => state.goto(len.saturating_sub(1)),
                KeyCode::Char('f') if state.session_active() => {
                    state.follow = !state.follow;
                    state.set_status(if state.follow { "follow on" } else { "follow off" });
                    if state.follow {
                        state.goto(len.saturating_sub(1));
                    }
                }
                KeyCode::Char('e' | ' ') => {
                    if !state.outline_fold(|f, t, n| f.toggle(t, n)) {
                        return InputOutcome::Unchanged;
                    }
                }
                KeyCode::Right | KeyCode::Char('l') => {
                    // On a row that cannot expand, `l` retries any body that failed to read.
                    if !state.outline_fold(|f, t, n| f.expand(t, n)) && !state.retry_bodies() {
                        return InputOutcome::Unchanged;
                    }
                }
                KeyCode::Left | KeyCode::Char('h') => {
                    if !state.outline_collapse() {
                        return InputOutcome::Unchanged;
                    }
                }
                KeyCode::Char('E') => {
                    if !state.outline_fold(|f, t, _| f.toggle_all(t)) {
                        return InputOutcome::Unchanged;
                    }
                }
                KeyCode::Char('>') => {
                    if !state.outline_fold(|f, t, n| f.expand_subtree(t, n)) {
                        return InputOutcome::Unchanged;
                    }
                }
                KeyCode::Char('<') => {
                    if !state.outline_fold(|f, t, n| f.collapse_subtree(t, n)) {
                        return InputOutcome::Unchanged;
                    }
                }
                KeyCode::Char('x') => {
                    state.event_errors_only = !state.event_errors_only;
                    state.load_events();
                }
                KeyCode::Char('!') => state.jump_error(true),
                KeyCode::Char('*') => state.jump_error(false),
                KeyCode::Char('n') => {
                    state.include_noise = !state.include_noise;
                    state.load_events();
                }
                KeyCode::Char('t') => {
                    state.tool_filter = match state.tool_filter {
                        _ if state.tools.is_empty() => None,
                        None => Some(0),
                        Some(i) if i + 1 < state.tools.len() => Some(i + 1),
                        Some(_) => None,
                    };
                    state.load_events();
                }
                KeyCode::Char('T') => {
                    state.tool_filter = match state.tool_filter {
                        _ if state.tools.is_empty() => None,
                        None => Some(state.tools.len() - 1),
                        Some(0) => None,
                        Some(i) => Some(i - 1),
                    };
                    state.load_events();
                }
                KeyCode::Char('/') => state.typing = Typing::Events,
                KeyCode::Char('r') => return state.resume(state.session.clone()),
                KeyCode::Char('y') => match state.selected_event_text() {
                    Some(text) => return InputOutcome::Action(Action::TracesCopy { text }),
                    None => return InputOutcome::Unchanged,
                },
                KeyCode::Char('p') => {
                    if !state.open_peek() {
                        return InputOutcome::Unchanged;
                    }
                }
                // A run's Enter expands or collapses it; on a dispatch row, Enter opens the child; otherwise the inspector.
                KeyCode::Enter if state.selected_run() => {
                    if !state.outline_fold(|f, t, n| f.toggle(t, n)) {
                        return InputOutcome::Unchanged;
                    }
                }
                KeyCode::Enter => match state.selected_event().and_then(|i| state.child_of(i)).cloned() {
                    Some(child) => state.enter_child(child),
                    None => state.open_inspector(),
                },
                _ => return InputOutcome::Unchanged,
            }
            if nav && state.follow {
                state.follow = false;
                state.set_status("follow off");
            }
        }
        Mode::Inspector => match key.code {
            KeyCode::Esc if state.payload.meta => {
                state.payload.meta = false;
                state.raw_scroll = 0;
            }
            KeyCode::Esc => {
                state.mode = if state.follow_return { Mode::Follow } else { Mode::Trajectory };
                state.raw = None;
            }
            KeyCode::Char('j') | KeyCode::Down => state.raw_scroll += 1,
            KeyCode::Char('k') | KeyCode::Up => state.raw_scroll = state.raw_scroll.saturating_sub(1),
            KeyCode::PageDown => state.raw_scroll += page as usize,
            KeyCode::PageUp => state.raw_scroll = state.raw_scroll.saturating_sub(page as usize),
            KeyCode::Char('g') | KeyCode::Home => state.raw_scroll = 0,
            KeyCode::Char('G') | KeyCode::End => state.raw_scroll = usize::MAX / 2,
            KeyCode::Char('m') => {
                state.payload.meta = !state.payload.meta;
                state.raw_scroll = 0;
            }
            KeyCode::Char('w') => state.payload.wrap = !state.payload.wrap,
            KeyCode::Char('r') if state.payload.failed() => state.open_inspector(),
            KeyCode::Char('y') => match state.payload.copy_text() {
                Some(text) => return InputOutcome::Action(Action::TracesCopy { text }),
                None => return InputOutcome::Unchanged,
            },
            KeyCode::Char('Y') => match state.raw_source_line() {
                Some(text) => return InputOutcome::Action(Action::TracesCopy { text }),
                None => return InputOutcome::Unchanged,
            },
            _ => return InputOutcome::Unchanged,
        },
    }
    InputOutcome::Changed
}
