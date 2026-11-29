#!/bin/sh
# Smoke test: the packet writer's model with read access to the repository.
cd /Volumes/Mini-SSD/offload/repos/grok-build
D=task-scripts/acpx-disclosure-review/packetgen-v2/smoke-tools
acpx --agent 'agy acp --sandbox' --cwd "$PWD" --model gemini-3.8-flash \
  --approve-reads --non-interactive-permissions deny --no-terminal \
  --prompt-retries 0 --timeout 300 --format json \
  exec --config-option thought_level=high --file "$D/prompt.md" | tee "$D/events.jsonl"
echo "exit: $?" | tee "$D/exit.txt"
date +%H:%M:%S > "$D/end.txt"
