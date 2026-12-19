#!/bin/sh
# Plan §3: open the Design library (rail and palette), folder filter, project filter chips, `/` search, sort. Nothing here writes.
P="cmd-k;enter"
export CAPTURE_KEYS="$P;$P;$P;$P;$P;/;$P;$P;$P"
export CAPTURE_TYPE=">Design|>Design|>Design|>Design|>Design|kyoto|>Design|>Design|>Design"
export CAPTURE_CLICKS="24,193;417,113;1250,24;417,113;1250,24;1095,330;1315,170;1315,170;1213,241;1315,170;1216,273"
S=key,type,key
exec "$(dirname "$0")/drive-env.sh" j1-library sessions \
  rail=click,pause \
  palette=$S,pause \
  folder=$S,click,pause \
  filter-open=$S,click \
  project-chip=$S,click,click,click,pause \
  search=$S,key,type,pause \
  sort-menu=$S,click,pause \
  sort-name=$S,click,click,pause \
  sort-project=$S,click,click,pause
