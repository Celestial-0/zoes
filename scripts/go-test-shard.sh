#!/usr/bin/env bash
# Runs one part of pocketd's tests, so CI spreads the slow e2e package over jobs.
#   go-test-shard.sh unit     every package but e2e
#   go-test-shard.sh I N      the e2e tests at sorted index I mod N
#   go-test-shard.sh I N K    part I of N as K processes at once (parts I, I+N, … of N*K)
# An e2e part stops at its first failing test, and K processes stop together at the first one to fail.
set -eu
self=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
cd "$(dirname "$0")/../packages/pocketd"
if [ "$1" = unit ]; then
  exec go test -timeout 20m $(go list ./... | grep -v '/e2e$')
fi
if [ "${3:-1}" -gt 1 ]; then
  # Compiles the tests and what TestMain builds once, rather than in every process at once.
  go test -count=1 -run '^$' ./e2e
  logs=$(mktemp -d)
  # Each process gets a group of its own, so a failure ends the others with every pocketd they started.
  # Job control is why this is bash: dash refuses set -m without a tty.
  set -m
  pids=
  stop() {
    set +m
    # A holder a test froze (SIGSTOP) takes the TERM only once it runs again.
    for p in $pids; do
      kill -TERM -- "-$p" 2>/dev/null || true
      kill -CONT -- "-$p" 2>/dev/null || true
    done
    # Terminal holders leave the group (setsid); they run from the part's TMPDIR, where TestMain builds pocketd.
    pkill -f "^$logs/" 2>/dev/null || true
    pkill -CONT -f "^$logs/" 2>/dev/null || true
    wait 2>/dev/null
  }
  running() {
    for p in $pids; do
      kill -0 "$p" 2>/dev/null && return 0
    done
    return 1
  }
  trap 'stop; rm -rf "$logs"' EXIT
  trap 'exit 130' INT TERM
  j=0
  while [ "$j" -lt "$3" ]; do
    mkdir "$logs/$j"
    (set +e; TMPDIR="$logs/$j" "$self" $(($1 + j * $2)) $(($2 * $3)) >"$logs/$j.log" 2>&1; echo $? >"$logs/$j.exit") &
    pids="$pids $!"
    j=$((j + 1))
  done
  until [ "$(cat "$logs"/*.exit 2>/dev/null | grep -c .)" -eq "$3" ] || cat "$logs"/*.exit 2>/dev/null | grep -qvx 0 || ! running; do
    sleep 1
  done
  stop
  code=0
  for f in "$logs"/*.exit; do
    if [ "$(cat "$f")" != 0 ]; then
      cat "${f%.exit}.log"
      code=1
    fi
  done
  if [ "$code" = 0 ] && [ "$(cat "$logs"/*.exit | grep -c .)" -ne "$3" ]; then
    echo "An e2e part was killed before it reported." >&2
    code=1
  fi
  [ "$code" = 1 ] || cat "$logs"/*.log
  exit "$code"
fi
tests=$(grep -hoE '^func Test[A-Za-z0-9_]+\(' e2e/*_test.go | sed -E 's/^func (Test[A-Za-z0-9_]+).*/\1/' |
  grep -vx TestMain | sort | awk -v i="$1" -v n="$2" '(NR - 1) % n == i' | paste -sd'|' -)
exec go test -failfast -timeout 20m -run "^($tests)\$" ./e2e
