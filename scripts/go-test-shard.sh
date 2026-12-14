#!/bin/sh
# Runs one part of pocketd's tests, so CI spreads the slow e2e package over jobs.
#   go-test-shard.sh unit   every package but e2e
#   go-test-shard.sh I N    the e2e tests at sorted index I mod N
set -eu
cd "$(dirname "$0")/../packages/pocketd"
if [ "$1" = unit ]; then
  exec go test -timeout 20m $(go list ./... | grep -v '/e2e$')
fi
tests=$(grep -hoE '^func Test[A-Za-z0-9_]+\(' e2e/*_test.go | sed -E 's/^func (Test[A-Za-z0-9_]+).*/\1/' |
  grep -vx TestMain | sort | awk -v i="$1" -v n="$2" '(NR - 1) % n == i' | paste -sd'|' -)
exec go test -timeout 20m -run "^($tests)\$" ./e2e
