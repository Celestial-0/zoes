#!/bin/sh
# Plan §3: the edit bar by real input: click the value field, type, click Apply. Only the pick is a named step (the headline is in the native web view).
export FIXTURE_CHAT=images-and-pages FIXTURE_DESIGN=1
export CAPTURE_KEYS="cmd-k;enter;cmd-a;cmd-k;enter;cmd-a"
export CAPTURE_TYPE=">Design|Kyoto, slowly|>Design|Kyoto, slowly"
export CAPTURE_CLICKS="440,262;1248,785;440,262;1248,785;1382,785"
O=chat,key,type,key,click,pause,pause,design-pick,pause,pause,click,pause,key,type
exec "$(dirname "$0")/drive-env.sh" j3-edit-input chat \
  typed=$O,pause \
  applied=$O,click,pause,pause
