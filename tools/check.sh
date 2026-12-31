#!/usr/bin/env bash
# Runs what CI runs, as far as this computer can. The hook before a push runs it, too.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
# A hook gets these from git, and they would lead other git commands astray.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE

target=${CARGO_TARGET_DIR:-target}
logs=$target/check
mkdir -p "$logs"
names=() pids=()

state() { [ -z "$(git status --porcelain)" ] && git rev-parse 'HEAD^{tree}'; }
checked=$(state)

# Jobs in the background do not hear Ctrl-C.
end() {
  local pid
  for pid in ${pids[@]+"${pids[@]}"}; do
    pkill -P "$pid"
    kill "$pid"
  done 2>/dev/null
}
trap end EXIT
trap 'exit 130' INT TERM HUP

begin() {
  local name=$1
  shift
  "$@" >"$logs/$name.log" 2>&1 </dev/null &
  names+=("$name")
  pids+=($!)
}

# Waits for everything that was begun and shows what failed.
finish() {
  local failed=0 i
  for i in "${!pids[@]}"; do
    if wait "${pids[$i]}"; then
      echo "ok      ${names[$i]}"
    else
      failed=1
      echo "FAILED  ${names[$i]}, all of it in $logs/${names[$i]}.log:"
      grep -vE '^ *(Compiling|Checking|Running|Downloaded|Doc-tests) |^test .* ok$|^running |^$' \
        "$logs/${names[$i]}.log" | tail -n 60
    fi
  done
  names=() pids=()
  [ "$failed" = 0 ] || exit 1
}

lint() { cargo clippy --locked --all-targets "$@" -- -D warnings; }
# Finds what only breaks on other systems, without having one.
lint_windows() { lint --target x86_64-pc-windows-msvc; }
# The window needs Apple's shader compiler.
lint_macos() {
  lint --target aarch64-apple-darwin --workspace --exclude qlcrs-ui --exclude qlcrs-stories
}

# Runs a test program on a tenth of a processor, about as slow as the macOS machines of CI on a bad day.
# Tests that are impatient fail here first.
starved() {
  local core=$1 program=$2 parent=$BASHPID spinners=() result
  for _ in 1 2 3; do
    taskset -c "$core" bash -c 'while kill -0 "$1" 2>/dev/null; do :; done' _ "$parent" &
    spinners+=($!)
  done
  taskset -c "$core" nice -n 10 "$program"
  result=$?
  kill "${spinners[@]}"
  return "$result"
}

echo "Checking what CI checks. The first time takes some minutes, later about one."
# Alone, because rustup breaks a toolchain that two of it install at once.
if [ "$(uname)" = Linux ]; then
  begin toolchain rustup target add x86_64-pc-windows-msvc aarch64-apple-darwin
else
  begin toolchain cargo --version
fi
finish
begin format cargo fmt --check
begin lint lint
if [ "$(uname)" = Linux ]; then
  begin lint-windows lint_windows
  begin lint-macos lint_macos
fi
finish

begin tests cargo test --locked
finish

if [ "$(uname)" = Linux ]; then
  # The tests that start programs, and so depend on real time.
  programs=$(cargo test --locked --no-run 2>&1 |
    sed -nE 's/^ *Executable tests\/(.*)\.rs \((.*\/qlcrs-(artnet|device|engine|midi|osc|sacn)\/.*)\)$/\3-\1 \2/p')
  [ -n "$programs" ] || { echo "FAILED  no test programs found for a slow computer"; exit 1; }
  core=0
  while read -r name program; do
    # Both need the port of Art-Net.
    [ "$name" != artnet-restart ] || finish
    begin "slow-$name" starved "$core" "$program"
    # Each has a core of its own.
    core=$(((core + 1) % $(nproc)))
    [ "$core" != 0 ] || finish
  done <<<"$programs"
  finish
fi

# The hook lets exactly this state pass without another run. Nothing may have changed meanwhile.
if [ -n "$checked" ] && [ "$checked" = "$(state)" ]; then
  echo "$checked" >"$logs/passed"
fi
