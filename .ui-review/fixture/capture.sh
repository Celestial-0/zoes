#!/bin/sh
# Usage: capture.sh <dir> <spec> … — builds, then captures each spec against the fixture it depicts. A spec is a script
# (.ui-review/scenarios/<name>.txt) or <name>=<step>,<step> for a single screen.
set -e
# Run from a Pocket terminal, this points at the live pocketd and would win over the fixture's POCKET_HOME.
unset POCKETD_SOCK POCKETD_PTY POCKETD_PARENT
root=$(cd "$(dirname "$0")/../.." && pwd)
~/.cargo/bin/cargo build -q --release -p pocket --features capture --manifest-path "$root/packages/desktop/Cargo.toml"
# The design renders with -webkit-font-smoothing: antialiased; CoreGraphics' stroke dilation would thicken every glyph.
pid= smoothing=
if command -v defaults > /dev/null; then
  defaults write pocket-desktop AppleFontSmoothing -int 0
  smoothing=1
fi
trap '[ -z "$pid" ] || kill $pid 2> /dev/null; [ -z "$smoothing" ] || defaults delete pocket-desktop AppleFontSmoothing' EXIT
. "$root/.ui-review/fixture/scenario.sh"
out=$1; shift
mkdir -p "$out"
for spec in "$@"; do
  r=$(fixture_of "$spec")
  scenario=${r%% *} extra=
  [ "$r" = "$scenario" ] || extra=${r#* }
  fx=$(mktemp -d)
  log="$fx.log"
  env $extra bun "$root/.ui-review/fixture/fixture.ts" "$scenario" "$fx" > "$log" 2>&1 &
  pid=$!
  until grep -q ready "$log"; do kill -0 $pid; sleep 0.2; done
  fx=$(cd "$fx" && pwd -P)
  # Local 14:00, so the design's "Earlier today" group holds whatever hour the capture runs.
  h=$(date -u +%H)
  tz="FXT$(( 12 - (50 - 10#$h) % 24 ))"
  # The Add host form's username placeholder is $USER.
  TZ=$tz HOME="$fx/home" POCKET_HOME="$fx/pocket" USER=dev env $extra "$root/packages/desktop/target/release/pocket-desktop" --capture "$out" "$spec"
  kill $pid
done
