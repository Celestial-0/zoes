#!/bin/sh
# Plan §3: the agent's pointer from a fixture design.activity, and a review it asks for. Opening the design beside its chat binds it
# (design.bind); the fixture then answers with design.activity (pointer) or design.review (review). Own run for each.
export FIXTURE_CHAT=images-and-pages FIXTURE_DESIGN=1
export CAPTURE_KEYS="cmd-k;enter" CAPTURE_TYPE=">Design" CAPTURE_CLICKS="440,262"
O=chat,key,type,key,click,pause,pause,pause
D="$(dirname "$0")/drive-env.sh"
FIXTURE_DESIGN_AGENT=pointer "$D" j3-pointer chat pointer=$O
FIXTURE_DESIGN_AGENT=review "$D" j3-review chat review=$O,pause,pause
