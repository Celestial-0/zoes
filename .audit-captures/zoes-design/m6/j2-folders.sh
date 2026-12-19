#!/bin/sh
# Plan §3: New folder → Summer; select two → Move to… Summer; rename; cancel delete once, confirm. Coordinates are window points
# (1440×900), measured from the screenshots of the same screens.
P="cmd-k;enter"
export CAPTURE_KEYS="$P;$P;$P;$P;$P;$P;cmd-a;$P;cmd-a;$P;$P;$P;$P"
export CAPTURE_TYPE=">Design|Summer|>Design|Summer|>Design|>Design|>Design|>Design|Summer 2027|>Design|Summer 2027|>Design|>Design|>Design|>Design"
export CAPTURE_CLICKS="1372,24;879,444;1372,24;879,444;1027,538;1391,170;440,262;440,476;1391,170;440,262;440,476;935,865;1391,170;440,262;440,476;935,865;1000,807;1165,113;1228,134;879,444;1165,113;1228,134;879,444;1022,538;1165,113;1223,175;1165,113;1223,175;940,523;1165,113;1223,175;1028,523;1086,113"
S=key,type,key
exec "$(dirname "$0")/drive-env.sh" j2-folders sessions \
  new-typed=$S,click,click,type \
  created=$S,click,click,type,click \
  select-two=$S,click,click,click \
  move-menu=$S,click,click,click,click \
  moved=$S,click,click,click,click,click \
  rename-typed=$S,click,click,click,key,type \
  renamed=$S,click,click,click,key,type,click \
  delete-open=$S,click,click \
  delete-cancelled=$S,click,click,click \
  deleted=$S,click,click,click \
  unfiled=$S,click
