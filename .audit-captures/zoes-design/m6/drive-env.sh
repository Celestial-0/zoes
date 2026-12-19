#!/bin/sh
# drive-env.sh <run-name> <scenario> <specs...>: one verify-zoes drive.sh run against the design fixture.
# Evidence goes to .ui-review/shots/verify/design-m6/<run-name>; CAPTURE_* and FIXTURE_* pass through from the caller.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
cd "$root"
n=$1 scenario=$2; shift 2
out=.ui-review/shots/verify/design-m6/$n
rm -rf "$out"
FIXTURE_ONE_SIDEBAR=1 FIXTURE_REGISTRY=1 FIXTURE_DESIGN=${FIXTURE_DESIGN:-1} \
  .claude/skills/verify-zoes/scripts/drive.sh "$scenario" "$out" "$@" | tail -1
