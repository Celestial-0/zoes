#!/bin/sh
# Installs or updates Zoes for this user, with no root: curl -fsSL https://zoes.dev/install.sh | sh
# Removes it, keeping ~/.zoes: curl -fsSL https://zoes.dev/install.sh | sh -s -- --uninstall
# The app goes to ~/.local/share/zoes/Zoes and the zoes command to ~/.local/bin. On first launch the app adds itself to
# the app menu and has pocketd install itself as a systemd user service.
set -eu
URL=https://dl.zoes.dev/latest/Zoes-linux-amd64.tar.gz
DIR="${XDG_DATA_HOME:-$HOME/.local/share}/zoes"
APP="$DIR/Zoes"
BIN="$HOME/.local/bin"
ID=dev.mingo.anywhere
LABEL=$ID.pocketd
UNIT="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/$LABEL.service"

say() { echo "zoes: $*"; }
fail() {
  echo "zoes: $*" >&2
  exit 1
}

download() {
  if command -v curl >/dev/null; then
    curl -fL --progress-bar "$URL" -o "$1"
  elif command -v wget >/dev/null; then
    wget -q --show-progress -O "$1" "$URL"
  else
    fail "needs curl or wget"
  fi
}

install() {
  [ "$(uname -s)" = Linux ] || fail "this script is for Linux; see https://zoes.dev/docs/install"
  [ "$(uname -m)" = x86_64 ] || fail "Zoes for Linux is built for x86_64 only, not $(uname -m)"
  mkdir -p "$DIR" "$BIN"
  # Beside the target, so the final move is a rename on one filesystem.
  tmp="$(mktemp -d "$DIR/.install.XXXXXX")"
  trap 'rm -rf "$tmp"' EXIT
  say "downloading $URL"
  download "$tmp/zoes.tar.gz"
  tar -xzf "$tmp/zoes.tar.gz" -C "$tmp"
  [ -x "$tmp/Zoes/pocket-desktop" ] || fail "the archive holds no Zoes/pocket-desktop"
  fresh=1
  # Renamed rather than overwritten: a running app and pocketd keep their old files until they restart.
  if [ -e "$APP" ]; then
    fresh=0
    mv "$APP" "$tmp/old"
  fi
  mv "$tmp/Zoes" "$APP"
  ln -sf "$APP/pocketd" "$BIN/zoes"
  "$APP/pocketd" skill install || say "couldn't install the zoes skill for Claude Code and Codex"
  # The unit may point at a folder the archive was unpacked to by hand; point it here and restart onto the new pocketd.
  if [ -f "$UNIT" ]; then
    "$APP/pocketd" service install --label "$LABEL" >/dev/null && systemctl --user try-restart "$LABEL.service" ||
      say "couldn't restart pocketd; restart Zoes to use the new version"
  fi
  say "installed $APP"
  case ":$PATH:" in
    *":$BIN:"*) ;;
    *) say "add $BIN to your PATH to run zoes from a shell" ;;
  esac
  if [ "$fresh" = 1 ] && { [ -n "${WAYLAND_DISPLAY:-}" ] || [ -n "${DISPLAY:-}" ]; }; then
    say "opening Zoes; from now on it's in your app menu"
    nohup "$APP/pocket-desktop" >/dev/null 2>&1 &
  elif [ "$fresh" = 1 ]; then
    say "run $APP/pocket-desktop once to add Zoes to your app menu"
  else
    say "updated; restart Zoes to use the new version"
  fi
}

uninstall() {
  # Ends pocketd and the agents and terminals it runs.
  if [ -f "$UNIT" ] && [ -x "$APP/pocketd" ]; then
    "$APP/pocketd" service uninstall --label "$LABEL" >/dev/null
  fi
  if [ "$(readlink "$BIN/zoes" 2>/dev/null)" = "$APP/pocketd" ]; then rm -f "$BIN/zoes"; fi
  data="${XDG_DATA_HOME:-$HOME/.local/share}"
  rm -rf "$APP"
  rmdir "$DIR" 2>/dev/null || true
  rm -f "$data/applications/$ID.desktop" "$data/icons/hicolor/512x512@2/apps/$ID.png" \
    "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/$ID.desktop"
  say "removed Zoes; your projects and settings stay in ~/.zoes"
}

case "${1:-}" in
  "") install ;;
  --uninstall) uninstall ;;
  *) fail "usage: install.sh [--uninstall]" ;;
esac
