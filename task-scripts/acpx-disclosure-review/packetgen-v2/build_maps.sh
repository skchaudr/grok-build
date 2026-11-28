#!/bin/sh
# Builds the repository maps for the Agent Turns colour and Runs-section writer runs.
# Run from the repository root. Output is committed beside this script.
set -eu
OUT=task-scripts/acpx-disclosure-review/packetgen-v2/_bundle
SRC=crates/codegen/xai-grok-pager/src
VIEWS=$SRC/views
THEME=crates/codegen/xai-grok-pager-render/src/theme/tokyonight.rs
HEAD_SHA=$(git rev-parse --short HEAD)
ITEMS='^\s*(pub(\((crate|super)\))? )?(fn|struct|enum|impl|const|static|mod) |^\s*#\[cfg\(test\)\]'

items() {
  echo "## $2: every item, tests included (line: text)"
  rg -n "$ITEMS" "$1" | sed 's/^/  /'
  echo
}

{
  echo "# Repository map (line numbers at HEAD $HEAD_SHA)"
  echo
  echo "File sizes in lines:"
  wc -l "$VIEWS/acpx_modal.rs" "$VIEWS/acpx_modal/ledger.rs" "$SRC/acpx/bundle.rs" "$SRC/acpx/sessions.rs" "$THEME" | sed "s#crates/codegen/##"
  echo
  items "$VIEWS/acpx_modal/ledger.rs" "xai-grok-pager/src/views/acpx_modal/ledger.rs"
  items "$VIEWS/acpx_modal.rs" "xai-grok-pager/src/views/acpx_modal.rs"
  items "$SRC/acpx/bundle.rs" "xai-grok-pager/src/acpx/bundle.rs"
  items "$SRC/acpx/sessions.rs" "xai-grok-pager/src/acpx/sessions.rs"
} > "$OUT/agent-turns/repo-map.md"

{
  echo "# Mentions (line numbers at HEAD $HEAD_SHA)"
  echo
  echo "## Every line that mentions a session record, a binding, RowExtra or a session row (file:line: text)"
  rg -n 'acpxRecordId|acpx_record_id|sessionBindings|record_id|RowExtra|set_sessions|set_extras|render_session_row|build_spans|SessionSummary \{' \
    "$VIEWS/acpx_modal.rs" "$VIEWS/acpx_modal/ledger.rs" "$SRC/acpx/bundle.rs" "$SRC/acpx/sessions.rs" | sed "s#$SRC/#  #" | cut -c1-170
} > "$OUT/agent-turns/mentions.md"

{
  echo "# Repository map (line numbers at HEAD $HEAD_SHA)"
  echo
  echo "File sizes in lines:"
  wc -l "$VIEWS/acpx_modal.rs" "$VIEWS/acpx_modal/ledger.rs" "$SRC/acpx/bundle.rs" | sed "s#crates/codegen/##"
  echo
  items "$VIEWS/acpx_modal/ledger.rs" "xai-grok-pager/src/views/acpx_modal/ledger.rs"
  items "$VIEWS/acpx_modal.rs" "xai-grok-pager/src/views/acpx_modal.rs"
} > "$OUT/runs/repo-map.md"

{
  echo "# Mentions and test assertions (line numbers at HEAD $HEAD_SHA)"
  echo
  echo "## Every line that mentions the tab label, the counts, the order, a section header, a group or a continuation (file:line: text)"
  rg -n 'Flows|needs you|\[grouped\]|flow_order|FlowOrder::|FlowListRow::|SectionKind::|Continuation|continuation_lines|toggle_selected_flow_group|Space' \
    "$VIEWS/acpx_modal.rs" "$VIEWS/acpx_modal/ledger.rs" | sed "s#$SRC/#  #" | cut -c1-170
  echo
  echo "## Every assertion on rendered text in the ledger's tests (line: text)"
  awk 'NR>=3122' "$VIEWS/acpx_modal/ledger.rs" | rg -n 'assert.*(contains|row_text|all_text|starts_with)|^    fn ' | awk -F: '{ n=$1+3121; $1=""; sub(/^ /,""); print "  " n ":" $0 }' | cut -c1-170
} > "$OUT/runs/mentions.md"
wc -c "$OUT"/agent-turns/*.md "$OUT"/runs/*.md "$OUT"/runs/mock.txt
