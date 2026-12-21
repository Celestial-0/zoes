#!/bin/sh
# Usage: drive.sh [--serve] <scenario> <out-dir> <spec> …
# Starts the fake pocketd on a fresh fixture, drives pocket-desktop --capture through each spec (a script file or
# <name>=<step>,<step>), keeps evidence in <out-dir>, then stops the fixture it started and deletes its scratch dir.
# A script's `env` lines and FIXTURE_*/CAPTURE_* knobs from the environment reach both. With --serve the app then takes
# lines from ctl.sh <out-dir> until one is `quit`.
set -eu
serve=
[ "${1:-}" != --serve ] || { serve=1; shift; }
[ $# -ge 3 ] || { [ -n "$serve" ] && [ $# -eq 2 ]; } || { sed -n 2,6p "$0"; exit 2; }
scenario=$1 out=$2; shift 2
extra=
for spec; do
  case $spec in *.txt)
    f=$(sed -n 's/^fixture[[:space:]]\{1,\}//p' "$spec" | tail -1)
    [ -z "$f" ] || [ "$f" = "$scenario" ] || { echo "$spec runs against fixture $f, not $scenario" >&2; exit 2; }
    extra="$extra $(sed -n 's/^env[[:space:]]\{1,\}//p' "$spec" | tr '\n' ' ')" ;;
  esac
done
for w in $extra; do
  case $w in [A-Za-z_]*=*) ;; *) echo "env takes VAR=value words, not $w" >&2; exit 2 ;; esac
done
# Inside a Zoes terminal this points at the user's live pocketd and would win over POCKET_HOME.
unset POCKETD_SOCK
root=$(cd "$(dirname "$0")/../../../.." && pwd)
bin="$root/packages/desktop/target/release/pocket-desktop"
# One verify build at a time machine-wide, on half the cores: parallel sessions otherwise pin every core.
lock=$(command -v lockf > /dev/null && echo "lockf -k" || echo flock)
cores=$(sysctl -n hw.ncpu 2> /dev/null || nproc)
$lock "${TMPDIR:-/tmp}/verify-zoes-build.lock" \
  cargo build -q --release -j $(( cores / 2 )) -p pocket --features capture --manifest-path "$root/packages/desktop/Cargo.toml"
mkdir -p "$out"
out=$(cd "$out" && pwd -P)
fx=$(mktemp -d "${TMPDIR:-/tmp}/verify-zoes.XXXXXX")
pid= app=
cleanup() {
  for p in $app $pid; do kill "$p" 2>/dev/null || true; done
  rm -rf "$fx" "$fx.log" "$out/run.pid" "$out/ctl.sock"
}
trap cleanup EXIT INT TERM
FIXTURE_LOG="$out/pocketd-frames.jsonl" env $extra bun "$root/.ui-review/fixture/fixture.ts" "$scenario" "$fx" > "$fx.log" 2>&1 &
pid=$!
echo "$pid $fx" > "$out/run.pid"
i=0
until grep -q "^ready" "$fx.log"; do
  kill -0 "$pid" 2>/dev/null || { cat "$fx.log" >&2; exit 1; }
  i=$((i + 1)); [ $i -lt 150 ] || { echo "fixture not ready after 30s" >&2; exit 1; }
  sleep 0.2
done
fx=$(cd "$fx" && pwd -P)
printf '%s\n' "$@" > "$out/steps.txt"
for spec; do case $spec in *.txt) { echo "## $spec"; cat "$spec"; } >> "$out/steps.txt" ;; esac; done
env | grep -E '^(CAPTURE|FIXTURE)_' >> "$out/steps.txt" || true
set --${serve:+ --serve "$fx/ctl.sock"} "$@"
[ -z "$serve" ] || echo "$fx/ctl.sock" > "$out/ctl.sock"
# The Add host form's username placeholder is $USER.
HOME="$fx/home" POCKET_HOME="$fx/pocket" USER=dev env $extra "$bin" --capture "$out" "$@" > "$out/desktop.log" 2>&1 &
app=$!
echo "$pid $fx $app" > "$out/run.pid"
wait "$app" || { cat "$out/desktop.log" >&2; exit 1; }
app=
cat "$out/desktop.log"
# Git side effects, read after the app quit: every repo and worktree the fixture made, plus any the run added.
for g in $(find "$fx/home/code" -maxdepth 3 -name .git 2>/dev/null | sort); do
  w=$(dirname "$g")
  echo "## ${w#"$fx/home/"}"
  git -C "$w" log --oneline -3
  git -C "$w" status --short
done > "$out/git-state.txt"
find "$fx/home/code" -maxdepth 2 -type d | sed "s|$fx/home/||" | sort > "$out/tree.txt"
cp "$fx/pocket/logs/desktop.log" "$out/link.log" 2>/dev/null || true
