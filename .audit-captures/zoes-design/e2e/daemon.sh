#!/bin/sh
# Usage: daemon.sh start|stop <base-dir>
# An isolated real pocketd: its own POCKET_HOME and HOME under <base-dir>, its own socket and port, one registered
# project (a git repo) and the e2e fake claude on PATH. Nothing of the user's home, socket or env reaches it.
set -eu
cmd=$1 base=$2
root=$(cd "$(dirname "$0")/../../.." && pwd)
home=$base/home
case $cmd in
start)
  mkdir -p "$home/user" "$base/fake"
  [ -x "$base/pocketd" ] || (cd "$root/packages/pocketd" && go build -o "$base/pocketd" ./cmd/pocketd)
  [ -x "$base/fake/claude" ] || (cd "$root/packages/pocketd" && go build -o "$base/fake/claude" ./e2e/fakeclaude)
  if [ ! -f "$home/config.json" ]; then
    printf '{"token":"e2e-token","port":47911,"listen":"loopback","restore":{"resumeAgents":false}}' > "$home/config.json"
    chmod 600 "$home/config.json"
    repo=$home/repo
    mkdir -p "$repo" "$home/claude"
    git -C "$repo" init -q -b main
    git -C "$repo" -c user.name=e2e -c user.email=e2e@x -c commit.gpgsign=false commit -q --allow-empty -m init
    repo=$(cd "$repo" && pwd -P)
    printf '{"projects":["%s"],"repos":{"%s":{"name":"kyoto-site"}},"worktree":{"root":"%s"}}' "$repo" "$repo" "$home" > "$home/desktop.json"
    printf '{"projects":{"%s":{"hasTrustDialogAccepted":true}}}' "$repo" > "$home/claude/.claude.json"
    printf '%s' "$repo" > "$base/repo.path"
    sh_rc="export PATH='$base/fake':\$PATH
export CLAUDE_CONFIG_DIR='$home/claude'
"
    for f in .zshenv .bash_profile .profile; do printf '%s' "$sh_rc" > "$home/$f"; done
    mkdir -p "$home/.config/fish"
    printf "set -gx PATH '%s' \$PATH\nset -gx CLAUDE_CONFIG_DIR '%s'\n" "$base/fake" "$home/claude" > "$home/.config/fish/config.fish"
  fi
  env -u POCKETD_SOCK -u CLAUDE_CODE_SANDBOXED HOME="$home" POCKET_HOME="$home" SHELL=/bin/zsh POCKETD_RESTORE_SHELL=/bin/sh \
    CLAUDE_CONFIG_DIR="$home/claude" PATH="$base/fake:$PATH" "$base/pocketd" serve > "$base/daemon.log" 2>&1 &
  echo $! > "$base/daemon.pid"
  i=0
  until [ -S "$home/pocketd.sock" ]; do i=$((i + 1)); [ $i -lt 50 ] || { cat "$base/daemon.log"; exit 1; }; sleep 0.2; done
  echo "pocketd $(cat "$base/daemon.pid") sock=$home/pocketd.sock"
  ;;
stop)
  [ -f "$base/daemon.pid" ] && kill "$(cat "$base/daemon.pid")" 2>/dev/null || true
  rm -f "$base/daemon.pid"
  ;;
esac
