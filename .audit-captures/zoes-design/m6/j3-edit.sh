#!/bin/sh
# Plan §3: pick the headline → chip → Text edit → saved revision → undo → redo, with the pane beside its chat.
# Preconditions by named step, because synthetic clicks don't reach the native web view (headline) and the pane's lower row
# (edit bar, device 768) doesn't take them: `design-pick` picks #headline, `design-edit` types "Kyoto, slowly" and applies.
# The header's undo and redo are real clicks. The fixture keeps a saved revision across specs, so each stage is its own run.
export FIXTURE_CHAT=images-and-pages FIXTURE_DESIGN=1
P="cmd-k;enter"
export CAPTURE_KEYS="$P" CAPTURE_TYPE=">Design"
O=chat,key,type,key,click,pause,pause
E=design-pick,pause,design-edit,pause,pause
D="$(dirname "$0")/drive-env.sh"
CAPTURE_CLICKS="440,262" "$D" j3-edit-picked chat picked=$O,design-pick,pause,pause
CAPTURE_CLICKS="440,262" "$D" j3-edit-saved chat edit-saved=$O,$E
CAPTURE_CLICKS="440,262;1269,68" "$D" j3-edit-undone chat undone=$O,$E,click,pause,pause
CAPTURE_CLICKS="440,262;1269,68;1295,68" "$D" j3-edit-redone chat redone=$O,$E,click,pause,pause,click,pause,pause
