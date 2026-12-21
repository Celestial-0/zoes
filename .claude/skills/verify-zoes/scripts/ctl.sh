#!/bin/sh
# Usage: ctl.sh <out-dir> <line> …   Sends each line to the app a `drive.sh --serve` run keeps open in <out-dir> and
# prints one JSON answer per line. Exits 1 at the first answer that isn't ok.
set -eu
[ $# -ge 2 ] || { sed -n 2,3p "$0"; exit 2; }
root=$(cd "$(dirname "$0")/../../../.." && pwd)
out=$1; shift
# drive.sh may still be building or starting the fixture: wait for its socket, up to a cold build's time.
gone() { echo "the served app in $out has quit; see $out/desktop.log" >&2; exit 1; }
i=0 seen=
until [ -f "$out/ctl.sock" ] && [ -S "$(cat "$out/ctl.sock")" ]; do
  if [ -f "$out/run.pid" ]; then seen=1; elif [ -n "$seen" ]; then gone; fi
  app=$(cut -d' ' -f3 "$out/run.pid" 2> /dev/null || true)
  [ -z "$app" ] || kill -0 "$app" 2> /dev/null || gone
  i=$((i + 1)); [ $i -lt 1500 ] || { echo "no served app in $out after 5 minutes" >&2; exit 1; }
  sleep 0.2
done
exec "$root/packages/desktop/target/release/pocket-desktop" --ctl "$(cat "$out/ctl.sock")" "$@"
