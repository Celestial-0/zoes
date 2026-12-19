#!/bin/sh
# Plan §3: Export from the open design's header. Native NSSavePanel (cx.prompt_for_new_path): an unattended run can't answer it,
# so this run is under a watchdog and only shows what the click does.
export FIXTURE_CHAT=images-and-pages FIXTURE_DESIGN=1
export CAPTURE_KEYS="cmd-k;enter" CAPTURE_TYPE=">Design" CAPTURE_CLICKS="440,262;1359,68"
exec "$(dirname "$0")/drive-env.sh" j3-export chat export=chat,key,type,key,click,pause,pause,click,pause,pause
