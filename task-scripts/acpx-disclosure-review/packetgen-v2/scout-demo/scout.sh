#!/bin/sh
# One tool-using scout: the question file's rules and question go to Flash started in the base checkout.
# Usage: scout.sh <id>     (reads scouts/<id>.q.md, writes scouts/<id>.events.jsonl)
ROOT=/Volumes/Mini-SSD/offload/repos/grok-build
D=$ROOT/task-scripts/acpx-disclosure-review/packetgen-v2/scout-demo
id=$1
cat "$D/scout-rules.md" > "$D/scouts/$id.prompt.md"
printf '\n' >> "$D/scouts/$id.prompt.md"
cat "$D/scouts/$id.q.md" >> "$D/scouts/$id.prompt.md"
date +%s > "$D/scouts/$id.start"
acpx --agent 'agy acp --sandbox' --cwd "$ROOT/.worktrees/scout-base" --model gemini-3.8-flash \
  --approve-reads --non-interactive-permissions deny \
  --prompt-retries 0 --timeout 900 --format json \
  exec --config-option thought_level=high --file "$D/scouts/$id.prompt.md" > "$D/scouts/$id.events.jsonl"
echo "acpx exit: $?"
date +%s > "$D/scouts/$id.end"
python3 -I "$D/extract.py" "$D/scouts/$id"
