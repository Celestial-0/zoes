#!/bin/sh
# Plan §3: the chat page card: Save to Designs → Open in Design. `chat` selects the chat session (see j3-editor.sh).
export FIXTURE_CHAT=images-and-pages FIXTURE_DESIGN=1
export CAPTURE_CLICKS="697,552;697,552"
exec "$(dirname "$0")/drive-env.sh" j3-card chat \
  card-before=chat,pause \
  card-saved=chat,click,pause,pause \
  card-open=chat,click,pause,pause
