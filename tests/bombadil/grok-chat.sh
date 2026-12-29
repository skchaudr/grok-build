#!/bin/zsh
# Runs grok-chat.spec.ts: saved chats, no model, no network.
#   zsh tests/bombadil/grok-chat.sh <folder with the built programs> <empty throwaway HOME> [seconds]
# HOME must be a short path: macOS allows 103 characters for the socket that a Grok window makes in it.
set -eu
repo=${0:A:h:h:h}
if (( $# < 2 )); then
  print -u2 'usage: grok-chat.sh <folder with the built programs> <empty HOME> [seconds]'
  exit 64
fi
grok=${1:A}/xai-grok-pager
seconds=${3:-90}
[[ -x $grok ]] || { print -u2 "no program at $grok"; exit 66 }
mkdir -p "$2"
home=${2:A}
[[ -z $(ls -A "$home") ]] || { print -u2 "$home is not empty"; exit 73 }
(( ${#home} <= 70 )) || { print -u2 "$home is too long for a socket path"; exit 64 }

first=$home/.grok
second=$home/second
mkdir -p "$home"/{one,two,three,tmp} "$first/peers" "$second"
chmod 700 "$first/peers"
# The second Grok announces itself where the first one looks, but keeps its saved chat to itself.
# So its row can only come from its window, and must go with it.
ln -s "$first/peers" "$second/peers"
for folder in one two three; do git init -q "$home/$folder"; done

# save_chat <grok home> <project folder> <session id> <title> <marker>
# Every line of a chat has its marker and a number, so the screen shows which chat it is and where.
save_chat() {
  local dir=$1/sessions/${2//\//%2F}/$3
  mkdir -p "$dir"
  local now=$(date -u +%Y-%m-%dT%H:%M:%SZ) start=$(( ($(date +%s) - 86400) * 1000 ))
  print -r -- "{\"info\":{\"id\":\"$3\",\"cwd\":\"$2\"},\"session_summary\":\"$4\",\"generated_title\":\"$4\",\"title_is_manual\":true,\"created_at\":\"$now\",\"updated_at\":\"$now\",\"last_active_at\":\"$now\",\"num_messages\":80,\"num_chat_messages\":0,\"current_model_id\":\"grok-build\",\"chat_format_version\":1}" > "$dir/summary.json"
  local n i=1 kind text
  while (( i <= 80 )); do
    n=${(l:3::0:)i}
    if (( i % 2 )); then
      kind=user_message_chunk text="$5-$n asks"
    else
      kind=agent_message_chunk text="$5-$n answers\\n\\n- $5-$n first line\\n- $5-$n second line"
    fi
    print -r -- "{\"timestamp\":$(( start / 1000 + i )),\"method\":\"session/update\",\"params\":{\"sessionId\":\"$3\",\"update\":{\"sessionUpdate\":\"$kind\",\"content\":{\"type\":\"text\",\"text\":\"$text\"}},\"_meta\":{\"agentTimestampMs\":$(( start + i * 1000 ))}}}"
    i=$(( i + 1 ))
  done > "$dir/updates.jsonl"
}
alpha=11111111-1111-4111-8111-111111111111
delta=44444444-4444-4444-8444-444444444444
save_chat "$first" "$home/one" $alpha 'Alpha chat' ALPHA
save_chat "$first" "$home/one" 22222222-2222-4222-8222-222222222222 'Bravo chat' BRAVO
save_chat "$first" "$home/two" 33333333-3333-4333-8333-333333333333 'Charlie chat' CHARLIE
save_chat "$second" "$home/three" $delta 'Delta chat' DELTA

# Nothing listens on this port, so every request ends on this Mac.
nowhere=http://127.0.0.1:9
typeset -a offline=(
  PATH="$PATH" HOME="$home" TMPDIR="$home/tmp" SHELL=/bin/zsh TERM=xterm-256color LANG=en_US.UTF-8
  XAI_API_KEY=no-key HTTP_PROXY=$nowhere HTTPS_PROXY=$nowhere NO_PROXY=127.0.0.1
  GROK_CLI_CHAT_PROXY_BASE_URL=$nowhere GROK_XAI_API_BASE_URL=$nowhere GROK_MODELS_BASE_URL=$nowhere
  GROK_FEEDBACK_BASE_URL=$nowhere GROK_TRACE_UPLOAD_URL=$nowhere GROK_MANAGED_CONFIG_URL=$nowhere
  GROK_CODE_WEB_URL=$nowhere GROK_CONVERSATIONS_BASE_URL=$nowhere
  GROK_TELEMETRY_ENABLED=false GROK_TELEMETRY_MIXPANEL_ENABLED=false GROK_TELEMETRY_EVENTS_URL=
  GROK_TELEMETRY_TRACE_UPLOAD=false GROK_FEEDBACK_ENABLED=false GROK_TRACE_UPLOAD=false
  GROK_INSTRUMENTATION=disabled OTEL_SDK_DISABLED=true DISABLE_TELEMETRY=1
  GROK_DISABLE_AUTOUPDATER=1 GROK_PROMPT_SUGGESTIONS=false GROK_TURN_SUMMARY=0
  GROK_AGENT_ID=bombadil GROK_FILE_LOCK_SLOT_DIR="$home/tmp/locks"
)

# The second Grok: in its own folder after 10 seconds, and quit with its own keys 30 seconds later.
# `script` gives it a terminal, and its input holds only those keys.
{
  sleep 10
  { sleep 30; print -n '\x11'; sleep 0.3; print -n '\x11'; sleep 3 } |
    env -i $offline GROK_HOME="$second" script -q "$home/second.log" \
      /bin/sh -c 'stty cols 100 rows 30; cd "$1"; exec "$2" --no-leader --trust --resume "$3"' \
      sh "$home/three" "$grok" $delta
} >/dev/null 2>&1 &
other=$!
# Only when this script is cut short is it still there.
trap 'kill $other 2>/dev/null || true' EXIT

# A long quiet time before each look, so that a glide has ended. One run, because the second Grok comes and goes once.
bombadil terminal test --specification "$repo/tests/bombadil/grok-chat.spec.ts" --exit-on-violation \
  --time-limit "${seconds}s" --columns 130 --rows 40 --quiescence-timeout-ms 150 --output-path "$home/run.bin" \
  -- /usr/bin/env -i $offline GROK_HOME="$first" /bin/sh -c 'cd "$1"; exec "$2" --no-leader --trust --resume "$3"' \
  sh "$home/one" "$grok" $alpha
