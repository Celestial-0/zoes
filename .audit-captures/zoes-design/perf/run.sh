#!/bin/bash
# Usage: run.sh <out-dir> <name>=<step>,… …   (FIXTURE_* and CAPTURE_* pass through)
# GRIM_AT=<s> takes a grim screenshot of the cage after that many seconds (render_to_image is not implemented on Linux); pair it with CAPTURE_PAUSE_MS.
# Headless Linux stand-in for verify-zoes drive.sh: fixture under bun, the capture binary inside a headless cage.
set -eu
out=$1; shift
root=$(cd "$(dirname "$0")/../../.." && pwd)
bin="$root/packages/desktop/target/release/pocket-desktop"
unset POCKETD_SOCK; export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-$HOME/.cache/tmp/xdg}
mkdir -p "$out"; out=$(cd "$out" && pwd -P)
fx=$(mktemp -d "${TMPDIR:-/tmp}/zoes-perf.XXXXXX")
pid= 
trap 'kill $pid 2>/dev/null || true; rm -rf "$fx" "$fx.log"' EXIT
FIXTURE_LOG="$out/pocketd-frames.jsonl" mise x bun@1.4.5 -- bun "$root/.ui-review/fixture/fixture.ts" "${SCENARIO:-sessions}" "$fx" > "$fx.log" 2>&1 &
pid=$!
for _ in $(seq 150); do grep -q "^ready" "$fx.log" && break; kill -0 $pid || { cat "$fx.log" >&2; exit 1; }; sleep 0.2; done
printf '%s\n' "$@" > "$out/steps.txt"
env | grep -E '^(CAPTURE|FIXTURE)_' >> "$out/steps.txt" || true
HOME="$fx/home" POCKET_HOME="$fx/pocket" USER=dev WLR_BACKENDS=headless WLR_RENDERER=${WLR_RENDERER:-pixman} WLR_LIBINPUT_NO_DEVICES=1 \
  cage -- sh -c '[ -z "${GRIM_AT:-}" ] || { sleep "$GRIM_AT"; grim "$1"; } & shift; exec "$@"' sh "$out/grim.png" "$bin" --capture "$out" "$@" > "$out/desktop.log" 2>&1 || { tail -20 "$out/desktop.log" >&2; exit 1; }
grep '^\[bench' "$out/desktop.log" || true
