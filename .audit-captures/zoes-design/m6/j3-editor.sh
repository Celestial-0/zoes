#!/bin/sh
# Plan §3: the design opens beside its chat; device switch; source. Real clicks. The pane's 1280/768/390 control takes the 390 click
# but not the 768 one (see index.md). The edit journey is j3-edit.sh.
export FIXTURE_CHAT=images-and-pages FIXTURE_DESIGN=1
P="cmd-k;enter"
export CAPTURE_KEYS="$P;$P;$P;$P" CAPTURE_TYPE=">Design|>Design|>Design|>Design"
export CAPTURE_CLICKS="440,262;440,262;1191,838;440,262;1239,838;440,262;1332,68"
O=chat,key,type,key,click,pause,pause
exec "$(dirname "$0")/drive-env.sh" j3-editor chat \
  opened=$O \
  device-768=$O,click,pause \
  device-390=$O,click,pause \
  source=$O,click,pause
