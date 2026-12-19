#!/bin/bash
# Usage: bench.sh <round> ; runs the matrix once into <round>/<case>/ (raw desktop.log inside each).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
r=$here/${1:-r1}
run() { # name, then env assignments via exported vars
  local name=$1; shift
  "$here/run.sh" "$r/$name" "$@" | sed "s|^|$name  |"
}
export FIXTURE_REGISTRY=1 CAPTURE_BENCH_FRAMES=${CAPTURE_BENCH_FRAMES:-200}
for size in 6 1200; do
  if [ $size = 1200 ]; then export FIXTURE_DESIGNS=1200 FIXTURE_DESIGN=1; else unset FIXTURE_DESIGNS; export FIXTURE_DESIGN=1; fi
  run d$size-library lib=design,bench
  CAPTURE_SCROLLS="800,500,0,-20" run d$size-scroll lib=design,bench-scroll
  CAPTURE_KEYS="/" CAPTURE_TYPE="variant 1" run d$size-search lib=design,key,type,pause,bench
  CAPTURE_KEYS="f;escape" CAPTURE_CLICKS="950,329" run d$size-project lib=design,key,click,key,pause,bench
  CAPTURE_KEYS="f;escape;/" CAPTURE_TYPE="variant 1" CAPTURE_CLICKS="950,329" run d$size-project-search lib=design,key,click,key,pause,key,type,pause,bench
done
unset FIXTURE_DESIGNS FIXTURE_DESIGN FIXTURE_REGISTRY
FIXTURE_SESSIONS=60 FIXTURE_CHANGED=1200 run sessions66-changed1200 lib=bench
