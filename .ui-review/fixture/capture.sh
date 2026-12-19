#!/bin/sh
# Usage: capture.sh <dir> <name>=<steps> … — builds, then captures each screen against the design scenario it depicts.
set -e
# Run from a Pocket terminal, this points at the live pocketd and would win over the fixture's POCKET_HOME.
unset POCKETD_SOCK POCKETD_PTY POCKETD_PARENT
root=$(cd "$(dirname "$0")/../.." && pwd)
~/.cargo/bin/cargo build -q --release -p pocket --features capture --manifest-path "$root/packages/desktop/Cargo.toml"
# The design renders with -webkit-font-smoothing: antialiased; CoreGraphics' stroke dilation would thicken every glyph.
defaults write pocket-desktop AppleFontSmoothing -int 0
trap 'defaults delete pocket-desktop AppleFontSmoothing' EXIT
out=$1; shift
mkdir -p "$out"
for spec in "$@"; do
  # Settings' Projects and Machines pages need projects on devbox (online) and 10.0.4.12 (offline), next to this Mac's.
  extra=
  case ${spec%%=*} in
    host-links-on*) scenario=sessions extra="FIXTURE_HOST_FILES=1 FIXTURE_ONE_SIDEBAR=1 FIXTURE_MACHINE_POLICY=run FIXTURE_HOST_LINKS=on" ;;
    host-links-off*) scenario=sessions extra="FIXTURE_HOST_FILES=1 FIXTURE_ONE_SIDEBAR=1 FIXTURE_MACHINE_POLICY=run FIXTURE_HOST_LINKS=off" ;;
    share-settings*) scenario=sessions extra="FIXTURE_HOST_FILES=1 FIXTURE_ONE_SIDEBAR=1 FIXTURE_MACHINE_POLICY=ask" ;;
    share-large*) scenario=chat extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_SHARE_LARGE=1" ;;
    share-*) scenario=chat extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_SHARE_WORK=1" ;;
    move-from-host*) scenario=chat extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_MOVE=from-host" ;;
    move-picker*) scenario=chat extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_MOVE=picker" ;;
    move-choice*) scenario=chat extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_MOVE=choice" ;;
    move-waiting*) scenario=chat extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_MOVE=waiting" ;;
    move-moving*) scenario=chat extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_MOVE=sending" ;;
    move-moved*) scenario=chat extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_MOVE=moved" ;;
    move-failed*) scenario=chat extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_MOVE=failed" ;;
    chat-machine-*) scenario=chat extra="FIXTURE_ONE_SIDEBAR=1" ;;
    machine-policy-ask*) scenario=sessions extra="FIXTURE_HOST_FILES=1 FIXTURE_ONE_SIDEBAR=1 FIXTURE_MACHINE_POLICY=ask" ;;
    machine-policy-run*) scenario=sessions extra="FIXTURE_HOST_FILES=1 FIXTURE_ONE_SIDEBAR=1 FIXTURE_MACHINE_POLICY=run" ;;
    machine-policy-nothing*) scenario=sessions extra="FIXTURE_HOST_FILES=1 FIXTURE_ONE_SIDEBAR=1 FIXTURE_MACHINE_POLICY=nothing" ;;
    cloud-session-signin*) scenario=sessions extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_CLOUD_SESSIONS=1 FIXTURE_REGISTRY=1 FIXTURE_CLOUD_SIGNED_OUT=1" ;;
    cloud-session-access*) scenario=sessions extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_CLOUD_SESSIONS=1 FIXTURE_REGISTRY=1 FIXTURE_SETUP=deny" ;;
    cloud-session-old*) scenario=sessions extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_CLOUD_SESSIONS=1 FIXTURE_REGISTRY=1 FIXTURE_CLOUD_OLD=1" ;;
    cloud-session*) scenario=sessions extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_CLOUD_SESSIONS=1 FIXTURE_REGISTRY=1" ;;
    design-conflict*) scenario=chat extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_REGISTRY=1 FIXTURE_DESIGN=1 FIXTURE_DESIGN_CONFLICT=1 FIXTURE_CHAT=images-and-pages" ;;
    design-agent*) scenario=chat extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_REGISTRY=1 FIXTURE_DESIGN=1 FIXTURE_DESIGN_AGENT=pointer FIXTURE_CHAT=images-and-pages" ;;
    design-review*) scenario=chat extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_REGISTRY=1 FIXTURE_DESIGN=1 FIXTURE_DESIGN_AGENT=review FIXTURE_CHAT=images-and-pages" ;;
    design-chat*) scenario=chat extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_REGISTRY=1 FIXTURE_DESIGN=1 FIXTURE_CHAT=images-and-pages" ;;
    design-empty-folder*) scenario=sessions extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_REGISTRY=1 FIXTURE_DESIGN=1 FIXTURE_DESIGN_EXTRA=1" ;;
    design-empty*) scenario=sessions extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_REGISTRY=1 FIXTURE_DESIGN=empty" ;;
    design-extra*) scenario=sessions extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_REGISTRY=1 FIXTURE_DESIGN=1 FIXTURE_DESIGN_EXTRA=1" ;;
    design*) scenario=sessions extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_REGISTRY=1 FIXTURE_DESIGN=1" ;;
    one-no-access*) scenario=sessions extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_SETUP=deny" ;;
    one-setup*) scenario=sessions extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_SETUP=steps" ;;
    one-reconnect*) scenario=sessions extra="FIXTURE_ONE_SIDEBAR=1 FIXTURE_RECONNECT=timed_out" ;;
    one-*) scenario=sessions extra="FIXTURE_ONE_SIDEBAR=1" ;;
    settings-machines*) scenario=sessions extra="FIXTURE_HOST_FILES=1 FIXTURE_CLOUD=in" ;;
    machines*) scenario=sessions extra="FIXTURE_CLOUD=in FIXTURE_MACHINES=1" ;;
    settings-projects*|settings-hosts*|settings-accounts*) scenario=sessions extra=FIXTURE_HOST_FILES=1 ;;
    automations-empty*) scenario=sessions extra=FIXTURE_NO_AUTOMATIONS=1 ;;
    botlist-empty*) scenario=sessions extra=FIXTURE_BOTS_V2=1 ;;
    botlist-stale*) scenario=sessions extra="FIXTURE_BOTS=1 FIXTURE_BOTS_V2=1 FIXTURE_BOT_FILE_STALE=1" ;;
    botlist-first*) scenario=sessions extra="FIXTURE_BOTS=1 FIXTURE_BOTS_V2=1 FIXTURE_FIRST_RUN=1" ;;
    botlist-handoff*) scenario=sessions extra="FIXTURE_BOTS=1 FIXTURE_BOTS_V2=1 FIXTURE_BOT_HANDOFF=1" ;;
    botlist-host*) scenario=sessions extra="FIXTURE_BOTS=1 FIXTURE_BOTS_V2=1 FIXTURE_BOT_HOST=1" ;;
    botlist-p4*) scenario=sessions extra="FIXTURE_BOTS=1 FIXTURE_BOTS_V2=1 FIXTURE_BOT_P4=1" ;;
    botproto*)
      scenario=sessions extra="FIXTURE_BOTS=1 FIXTURE_BOTS_V2=1 FIXTURE_BOT_PROTO=1"
      case ${spec%%=*} in
        botproto-messages-*) extra="$extra FIXTURE_BOT_P5=1" ;;
        botproto-cards-*) extra="$extra FIXTURE_BOT_P6=1 FIXTURE_BOT_P7=1" ;;
        botproto-welcome*) extra="$extra FIXTURE_BOT_LIST=alone" ;;
        botproto-wait-*) extra="$extra FIXTURE_BOT_LIST=loading" ;;
        botproto-goal-*) extra="$extra FIXTURE_GOAL=1" ;;
      esac ;;
    botlist-chat*) scenario=sessions extra="FIXTURE_BOTS=1 FIXTURE_BOTS_V2=1 FIXTURE_BOT_CHAT=1 FIXTURE_CHAT=long-markdown" ;;
    botlist*) scenario=sessions extra="FIXTURE_BOTS=1 FIXTURE_BOTS_V2=1" ;;
    bots-empty*) scenario=sessions extra=FIXTURE_BOTS_V2=1 ;;
    bots*) scenario=sessions extra=FIXTURE_BOTS=1 ;;
    settings-cloud-signed-in*) scenario=sessions extra=FIXTURE_CLOUD=in ;;
    sign-in*) scenario=sessions extra=FIXTURE_CLOUD=out ;;
    settings-cloud-failed*) scenario=sessions extra=FIXTURE_CLOUD=failed ;;
    settings-cloud-kicked*) scenario=sessions extra=FIXTURE_CLOUD=kicked ;;
    settings-phone-signed-in*) scenario=sessions extra=FIXTURE_CLOUD=in ;;
    compact-sidebar-open|repositories-worktrees) scenario=worktrees ;;
    restore-*) scenario=restored ;;
    agents-chat*) scenario=agents-chat ;;
    agents*) scenario=agents ;;
    conversation-context*) scenario=chat extra="FIXTURE_CONVERSATION=high FIXTURE_CHAT=workflow-long" ;;
    conversation-popover*) scenario=chat extra="FIXTURE_CONVERSATION=popover FIXTURE_CHAT=workflow-long" ;;
    conversation-list*|conversation-search*) scenario=chat extra="FIXTURE_CONVERSATION=many FIXTURE_CHAT=workflow-long" ;;
    conversation-*) scenario=chat extra="FIXTURE_CONVERSATION=few FIXTURE_CHAT=workflow-long" ;;
    chat*|delegate*) scenario=chat ;;
    card|drawer) scenario=activity ;;
    *) scenario=sessions ;;
  esac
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
  TZ=$tz HOME="$fx/home" POCKET_HOME="$fx/pocket" USER=dev "$root/packages/desktop/target/release/pocket-desktop" --capture "$out" "$spec"
  kill $pid
done
