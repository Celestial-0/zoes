#!/bin/sh
# Builds a signed "Zoes Dev.app" and opens it: macOS drops notifications from a binary with no bundle id.
# The ad-hoc signature changes every build, so macOS may ask to allow notifications again.
# Usage: scripts/bundle-dev.sh [--no-open] [--update-daemon] [--cef]
# --update-daemon also builds pocketd and hands the running Dev service over to it.
# --cef opens pages in Chromium (crates/web's `cef` feature) instead of WebKit, with CEF's framework and helpers bundled.
set -eu
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ID=dev.mingo.anywhere.dev
OPEN=1
UPDATE_DAEMON=0
CEF=0
for arg do
  case "$arg" in
    --no-open) OPEN=0 ;;
    --update-daemon) UPDATE_DAEMON=1 ;;
    --cef) CEF=1 ;;
    *) echo "usage: scripts/bundle-dev.sh [--no-open] [--update-daemon] [--cef]" >&2; exit 2 ;;
  esac
done
if [ "$UPDATE_DAEMON" = 1 ]; then
  DAEMON="${ZOES_DEV_BIN:-$HOME/Library/Application Support/Zoes Dev}/pocketd"
  service=$(launchctl print "gui/$(id -u)/$ID.pocketd" 2>/dev/null) || service=
  program=$(printf '%s\n' "$service" | sed -n 's/^[[:space:]]*program = //p')
  pid=$(printf '%s\n' "$service" | sed -n 's/^[[:space:]]*pid = //p')
  if [ "$program" != "$DAEMON" ] || [ -z "$pid" ] || [ ! -x "$DAEMON" ]; then
    echo "bundle-dev: --update-daemon requires the Dev service running from $DAEMON" >&2
    exit 1
  fi
fi
TARGET="${CARGO_TARGET_DIR:-$ROOT/packages/desktop/target}"
if [ "$CEF" = 1 ]; then
  (cd "$ROOT/packages/desktop" && cargo build --release -p pocket --features cef && cargo build --release -p web --features cef --bin zoes-helper)
else
  (cd "$ROOT/packages/desktop" && cargo build --release -p pocket)
fi
swift build -c release --package-path "$ROOT/packages/desktop/notch"
APP="$TARGET/release/Zoes Dev.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$TARGET/release/pocket-desktop" "$APP/Contents/MacOS/pocket-desktop"
cp "$ROOT/packages/desktop/notch/.build/release/anywhere-notch" "$APP/Contents/MacOS/anywhere-notch"
cp "$ROOT/packages/desktop/assets/AppIcon.icns" "$APP/Contents/Resources/AppIcon.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>$ID</string>
  <key>CFBundleName</key><string>Zoes Dev</string>
  <key>CFBundleExecutable</key><string>pocket-desktop</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.0.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>CFBundleURLTypes</key><array><dict><key>CFBundleURLName</key><string>$ID</string><key>CFBundleURLSchemes</key><array><string>zoes-dev</string></array></dict></array>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
</dict>
</plist>
PLIST
if [ "$CEF" = 1 ]; then
  # Chromium finds each helper beside `Zoes Helper` by name, so these names must match web's framework.rs.
  fw=$(find "${CEF_PATH:-$TARGET/release/build}" -maxdepth 5 -type d -name "Chromium Embedded Framework.framework" -exec stat -f '%m %N' {} + | sort -rn | head -n 1 | cut -d' ' -f2-)
  [ -d "$fw" ] || { echo "bundle-dev: no Chromium Embedded Framework.framework (set CEF_PATH or build with --cef)" >&2; exit 1; }
  mkdir -p "$APP/Contents/Frameworks"
  ditto "$fw" "$APP/Contents/Frameworks/Chromium Embedded Framework.framework"
  for kind in "" " (GPU)" " (Renderer)" " (Plugin)" " (Alerts)"; do
    name="Zoes Helper$kind"
    suffix=$(printf %s "$kind" | tr -d ' ()' | tr '[:upper:]' '[:lower:]')
    suffix=${suffix:+.$suffix}
    helper="$APP/Contents/Frameworks/$name.app"
    mkdir -p "$helper/Contents/MacOS"
    cp "$TARGET/release/zoes-helper" "$helper/Contents/MacOS/$name"
    cat > "$helper/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>$ID.helper$suffix</string>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleExecutable</key><string>$name</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.0.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
</dict>
</plist>
PLIST
    codesign --force --sign - "$helper"
  done
  codesign --force --sign - "$APP/Contents/Frameworks/Chromium Embedded Framework.framework"
fi
codesign --force --sign - "$APP/Contents/MacOS/anywhere-notch"
codesign --force --sign - "$APP"
if [ "$UPDATE_DAEMON" = 1 ]; then
  built="$TARGET/release/pocketd"
  (cd "$ROOT/packages/pocketd" && go build -o "$built" ./cmd/pocketd)
  if ! cmp -s "$built" "$DAEMON"; then
    staged=$(mktemp "$DAEMON.new.XXXXXX")
    trap 'rm -f "$staged"' EXIT
    cp "$built" "$staged"
    chmod 755 "$staged"
    mv -f "$staged" "$DAEMON"
  fi
  inode=$(stat -f '%i' "$DAEMON")
  # A handoff keeps its PID. Check the loaded executable, even if both builds report the same version.
  for attempt in $(seq 1 30); do
    loaded=$(/usr/sbin/lsof -a -p "$pid" -d txt -Fin 2>/dev/null | awk -v path="$DAEMON" '/^i/ { inode=substr($0, 2) } /^n/ && substr($0, 2) == path { print inode }')
    if [ "$loaded" = "$inode" ] && env -u POCKET_HOME -u POCKETD_SOCK "$DAEMON" status >/dev/null; then
      echo "bundle-dev: Dev pocketd is running the new build"
      break
    fi
    if [ "$attempt" = 30 ]; then
      echo "bundle-dev: Dev pocketd hasn't loaded the new build yet" >&2
      exit 1
    fi
    sleep 1
  done
fi
if [ "$OPEN" = 0 ]; then
  echo "bundle-dev: built $APP"
  exit 0
fi
osascript -e "if application id \"$ID\" is running then tell application id \"$ID\" to quit" >/dev/null 2>&1 || true
LOG="${TMPDIR:-/tmp/}pocket-dev.log"
# `open` hands the app launchd's environment, not this shell's, so a scratch pocketd is passed on.
set --
for name in POCKETD_SOCK POCKET_HOME; do
  eval "value=\${$name:-}"
  if [ -n "$value" ]; then set -- "$@" --env "$name=$value"; fi
done
open -n --stdout "$LOG" --stderr "$LOG" "$@" "$APP"
echo "bundle-dev: open $APP · log $LOG"
