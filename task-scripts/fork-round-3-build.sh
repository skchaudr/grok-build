#!/bin/zsh
# The only way fork-round-3 compiles. One cargo at a time on this Mac: it waits for any other, such as a Zed build.
#   fork-round-3-build.sh check     compiler errors only, makes no program
#   fork-round-3-build.sh release   the build that is reviewed and lands, in target/release
set -eu
cd "${0:A:h}/.."
min_gb=${ROUND3_MIN_FREE_GB:-40}
case ${1:-} in
  check) verb=check ;;
  release) verb=build ;;
  *) print -u2 'usage: fork-round-3-build.sh check|release'; exit 64 ;;
esac
if pgrep -x cargo >/dev/null; then
  print 'waiting for another cargo to finish'
  while pgrep -x cargo >/dev/null; do sleep 5; done
fi
mkdir -p target/
free_gb=$(( $(df -Pk target/ | awk 'NR==2 {print $4}') / 1048576 ))
if (( free_gb < min_gb )); then
  print -u2 "not built: ${free_gb} GB free on the build disk, and this needs ${min_gb}"
  exit 75
fi
# --release for the check too, so there is one build folder and not a debug one beside it.
exec nice -n 10 cargo $verb --release --locked -p xai-grok-pager-bin -p xai-grok-traces
