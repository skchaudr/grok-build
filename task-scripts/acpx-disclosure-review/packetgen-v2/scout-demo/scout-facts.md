## Scout: row

=== SCOUT REPORT ===
F1 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2751 | fn render_session_row(
    Declares the method that draws one row of the Agent Turns tab.
F2 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2770 | buf.set_style(row, Style::default().bg(theme.bg_highlight));
    Sets the row background to the theme highlight color when the row is selected.
F3 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2774 | let (glyph, glyph_color) = if sess.closed {
    Determines status glyph and color based on whether the session is closed.
F4 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2777 | ("●", theme.accent_running)
    Selects a filled circle glyph in theme.accent_running color for an active session.
F5 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2775 | ("○", theme.gray_dim)
    Selects an open circle glyph in theme.gray_dim color for a closed session.
F6 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2789 | let spans = layout.build_spans(
    Delegates construction of styled cell spans to SessionColumns::build_spans.
F7 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2934 | .fg(theme.text_primary)
    Sets the primary text color for the session title cell.
F8 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2937 | let sec_style = Style::default().fg(theme.gray).add_modifier(base_mod);
    Sets the secondary text style in theme.gray for all metadata cells.
F9 | crates/codegen/xai-grok-pager/src/acpx/sessions.rs:8 | pub struct SessionSummary {
    Declares the backing struct representing one session row.
F10 | crates/codegen/xai-grok-pager/src/acpx/sessions.rs:150 | fn parse_session_file(base: &Path, path: &Path) -> Option<SessionSummary> {
    Declares the function that reads and parses an individual session JSON file on disk.
F11 | crates/codegen/xai-grok-pager/src/acpx/sessions.rs:151 | let bytes = fs::read(path).ok()?;
    Reads the file bytes from disk for session summary extraction.
F12 | crates/codegen/xai-grok-pager/src/acpx/sessions.rs:28 | Some(PathBuf::from(home).join(".acpx").join("sessions"))
    Constructs the base directory path for session JSON files on disk under ~/.acpx/sessions.
F13 | crates/codegen/xai-grok-pager/src/views/acpx_modal.rs:466 | .map(sessions::list_sessions)
    Loads session summaries from disk during modal session refresh.
R1 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2751-2804 | render_session_row | A worker altering row styles, selection appearance, or cell assembly needs this function whole.
R2 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2910-2975 | SessionColumns::build_spans | A worker altering column layout, text truncation, or cell styling needs this function whole.
R3 | crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs:2807-2815 | SessionColumns | A worker modifying visible column flags or column dimensions needs this struct whole.
R4 | crates/codegen/xai-grok-pager/src/acpx/sessions.rs:7-22 | SessionSummary | A worker adding fields or changing the row data model needs this struct whole.
R5 | crates/codegen/xai-grok-pager/src/acpx/sessions.rs:150-231 | parse_session_file | A worker reading additional properties from session JSON files needs this parser whole.
R6 | crates/codegen/xai-grok-pager/src/acpx/sessions.rs:31-64 | list_sessions | A worker changing how session directories on disk are scanned and sorted needs this function whole.
R7 | crates/codegen/xai-grok-pager/src/views/acpx_modal.rs:462-469 | AcpxModalState::rescan_sessions | A worker modifying how sessions are loaded or passed into the ledger needs this method whole.
C1 | SessionSummary contains 13 pub fields | sed -n '9,21p' crates/codegen/xai-grok-pager/src/acpx/sessions.rs | grep -c 'pub '
C2 | SessionColumns defines 6 optional column display flags | sed -n '2807,2815p' crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs | grep -c 'show_'
N1 | No workflow field or reference in sessions.rs | git grep -i "workflow" crates/codegen/xai-grok-pager/src/acpx/sessions.rs
N2 | No workflow-specific coloring logic in session row rendering | sed -n '2750,2980p' crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs | grep -i "workflow"
SUMMARY
Row drawing is performed by render_session_row, while cell spans are constructed by SessionColumns::build_spans. [F1, F6, R1, R2]
Each row renders up to 8 cells: status glyph, session title, agent, cwd, messages, tokens, cost, and age. [F6, R2, C2]
Cell 1 (status glyph) receives theme.gray_dim if closed or theme.accent_running if active, with base_mod modifier. [F3, F4, F5, R1, R2]
Cell 2 (session title) receives theme.text_primary with base_mod modifier. [F7, R2]
Cells 3-8 (agent, cwd, messages, tokens, cost, age) receive theme.gray with base_mod modifier when columns fit width. [F8, R2, C2]
A selected row sets background to theme.bg_highlight and changes base_mod from empty to Modifier::BOLD across all spans. [F2, R1, R2]
Backing struct SessionSummary contains 13 fields: record_id, acp_session_id, name, title, agent, cwd, created_ms, last_used_ms, closed, messages, tokens, cost_usd, stream_path. [F9, R4, C1]
SessionSummary is filled by parse_session_file invoked through list_sessions in AcpxModalState::rescan_sessions. [F10, F13, R5, R6, R7]
On disk, parse_session_file reads JSON files under ~/.acpx/sessions (<record_id>.json). [F10, F11, F12, R5]
State theme colours in use are theme.accent_running (active session), theme.gray_dim (closed session), and theme.bg_highlight (selected row). [F2, F4, F5, R1]
Non-state theme colours used in every row are theme.text_primary for title and theme.gray for secondary metadata. [F7, F8, R2]
No workflow field exists on SessionSummary, and no workflow-specific colouring logic exists in Agent Turns row rendering today. [N1, N2]

