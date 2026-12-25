#!/bin/zsh
# Build grok-fork, grok-pi-acp, grok-acpx-acp and grok-traces in one cargo run, install them on this Mac and on sab-air, and check the checksums.
# grok-traces is the hook/indexer binary the harness hooks run; it shares the index with grok-fork, so it ships with it.
#   scripts/install-fork.sh            build, then install
#   scripts/install-fork.sh --no-build install a release recorded by this script for current GitHub main
#   scripts/install-fork.sh --as-built install whatever is in target/release now; no git, build-record or cargo checks
# Before installing, test with a release build: cargo test --release -p <crate> <filter>.
#   Debug and release artifacts do not share, so install only what the release build produced.
# Keep incremental on for release. Do not set CARGO_INCREMENTAL=0 or delete target/release/incremental.
# Observed, n=3, not proven: the same pager-bin release build took 2m30s (OBSERVATIONS.md:199, env not
#   recorded) and 11m01s with CARGO_INCREMENTAL=0 (OBSERVATIONS.md:235-239).
# The script exits at once if any other cargo is running on this machine; rerun after it finishes.
set -eu
set -o pipefail
cd "${0:A:h}/.."
REMOTE=${GROK_FORK_REMOTE:-sab-mini@sab-air}
release_dir="$PWD/target/release"
receipt="$release_dir/.grok-fork-build"
typeset -a sources=(xai-grok-pager grok-pi-acp grok-acpx-acp grok-traces)

die() { printf 'install-fork: %s\n' "$*" >&2; exit 1; }

# Compare with GitHub itself: an old origin/main ref would let an old checkout pass.
verified_main() {
  local commit remote_line main dirty
  commit=$(git rev-parse HEAD) || die 'could not read the checkout commit'
  remote_line=$(git ls-remote --exit-code origin refs/heads/main) || die 'could not verify origin/main'
  main=${remote_line%%$'\t'*}
  [[ "$commit" == "$main" ]] || die "checkout ${commit[1,12]} differs from origin/main ${main[1,12]}; build from a clean, up-to-date worktree"
  dirty=$(git status --porcelain) || die 'could not check the worktree'
  [[ -z "$dirty" ]] || die 'the worktree has local changes; build from a clean worktree'
  printf '%s\n' "$commit"
}

file_sha() { shasum -a 256 -- "$1" | cut -d' ' -f1; }

(( $# == 0 )) || { [[ $# == 1 && ( $1 == --no-build || $1 == --as-built ) ]] || die 'usage: scripts/install-fork.sh [--no-build|--as-built]'; }
if [[ ${1:-} == --as-built ]]; then
  commit=as-built
else
  commit=$(verified_main)
fi
if [[ ${1:-} == --as-built ]]; then
  :
elif [[ ${1:-} == --no-build ]]; then
  [[ -r "$receipt" ]] || die 'no build record; run scripts/install-fork.sh to build from origin/main'
else
  if pgrep -x cargo >/dev/null; then die 'cargo is already running; not starting a second build'; fi
  # Pin the output directory so an ambient CARGO_TARGET_DIR cannot leave old files under target/release.
  nice -n 10 cargo build --target-dir "$PWD/target" --release --locked \
    -p xai-grok-pager-bin -p xai-grok-traces
fi

# Verify a private copy of the entire set before replacing anything. Later Cargo
# builds may change target/release while an install is still transferring files.
staging=$(mktemp -d "$release_dir/.grok-fork-install.XXXXXX")
trap 'rm -rf -- "$staging"' EXIT
record="commit $commit"
typeset -A digest
for src in "${sources[@]}"; do
  [[ -f "$release_dir/$src" && -x "$release_dir/$src" ]] || die "missing executable: $release_dir/$src"
  cp -p -- "$release_dir/$src" "$staging/$src"
  digest[$src]=$(file_sha "$staging/$src")
  record+=$'\n'"${digest[$src]}  $src"
done
if [[ ${1:-} == --as-built ]]; then
  :
elif [[ $(verified_main) != "$commit" ]]; then
  die 'the source commit changed during the build'
elif [[ ${1:-} == --no-build ]]; then
  [[ $(<"$receipt") == "$record" ]] || die 'release files do not match a recorded build of origin/main; rebuild before installing'
else
  printf '%s\n' "$record" > "$staging/build-record"
  mv -- "$staging/build-record" "$receipt"
fi

# Copy then rename: copying over a running binary kills the sessions using it.
# grok-pi-acp is the Pi agent `grok grok-pi` starts; it must match the pager it talks to.
# grok-acpx-acp is the agent acpx mode starts (`--agent-cmd`); it is a bin of xai-grok-pager-bin, so the same cargo line builds it.
typeset -A bins=(xai-grok-pager grok-fork grok-traces grok-traces grok-pi-acp grok-pi-acp grok-acpx-acp grok-acpx-acp)
fail=0
for src dst in ${(kv)bins}; do
  cp "$staging/$src" ~/.grok/bin/$dst.new && mv ~/.grok/bin/$dst.new ~/.grok/bin/$dst
  rsync -a "$staging/$src" "$REMOTE:.grok/bin/$dst.new"
  ssh "$REMOTE" "mv ~/.grok/bin/$dst.new ~/.grok/bin/$dst"
  want=${digest[$src]}
  here=$(shasum -a 256 ~/.grok/bin/$dst | cut -d' ' -f1)
  there=$(ssh "$REMOTE" "shasum -a 256 ~/.grok/bin/$dst" | cut -d' ' -f1)
  if [[ $here == $want && $there == $want ]]; then
    echo "$dst ${want[1,12]} matches here and on $REMOTE"
  else
    echo "$dst MISMATCH: built ${want[1,12]} here ${here[1,12]} $REMOTE ${there[1,12]}" >&2
    fail=1
  fi
done
exit $fail
