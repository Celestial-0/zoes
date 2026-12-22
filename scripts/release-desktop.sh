#!/bin/sh
# Builds the Linux or Windows desktop: pocket-desktop with pocketd beside it, which installs itself as the
# user's service on first launch (crates/daemon/src/service/bundled.rs), packed as
# packages/desktop/target/release-<target>/Zoes-<target>.tar.gz (.zip on Windows, plus Zoes-windows-amd64-setup.exe from
# scripts/zoes-setup.iss). Unsigned. A published build also gets the signed manifest the installed apps update from.
# Usage: scripts/release-desktop.sh <version> <linux-amd64|linux-arm64|windows-amd64> [--publish]    e.g. 0.1.0 linux-amd64
# Linux builds for the machine it runs on.
# Windows builds on Windows: gpui compiles its release shaders with the SDK's fxc.exe. It needs cargo-zigbuild and Inno Setup's iscc.
# --publish needs tag v<version> at HEAD, a clean tree, gh logged in, the R2 keys scripts/upload-r2.sh needs and the release key
# in ANYWHERE_SPARKLE_KEY, and adds the archive to dl.zoes.dev and to the release scripts/release-mac.sh creates, waiting up
# to two hours for it.
set -eu
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DESKTOP="$ROOT/packages/desktop"
TARGET="${CARGO_TARGET_DIR:-$DESKTOP/target}"
REPO=mingo023/zoes
UPDATE_PUBLIC_KEY=$(sed -n 's/^SPARKLE_PUBLIC_KEY=//p' "$ROOT/scripts/release-mac.sh")

fail() {
  echo "release-desktop: $*" >&2
  exit 1
}

# A published build is exactly the tagged commit.
check_tag() {
  if [ "$(git -C "$ROOT" rev-parse -q --verify "v$VERSION^{commit}")" != "$(git -C "$ROOT" rev-parse HEAD)" ]; then
    fail "tag v$VERSION must exist and point at HEAD"
  fi
  [ -z "$(git -C "$ROOT" status --porcelain --untracked-files=no)" ] || fail "commit or stash changes before publishing"
}

build() {
  "$ROOT/scripts/build-ghostty.sh" "$PLATFORM"
  case "$PLATFORM" in
    linux-*)
      (cd "$DESKTOP" && ANYWHERE_CHANNEL=release ANYWHERE_VERSION="$VERSION" cargo build --profile dist -p pocket --features cef)
      cp "$TARGET/dist/pocket-desktop" "$OUT/Zoes/"
      chromium
      cc=cc
      exe=
      ;;
    windows-amd64)
      (cd "$DESKTOP" && ANYWHERE_CHANNEL=release ANYWHERE_VERSION="$VERSION" cargo zigbuild --profile dist -p pocket --target x86_64-pc-windows-gnu)
      cp "$TARGET/x86_64-pc-windows-gnu/dist/pocket-desktop.exe" "$OUT/Zoes/"
      # The GNU target links wry's WebView2 loader as a DLL, which Windows doesn't ship; without it the app won't start.
      # Cargo 1.100 moved build-script output from build/<crate>-<hash>/out to build/<crate>/<hash>/out; match both.
      cp "$(find "$TARGET/x86_64-pc-windows-gnu/dist/build" -path '*webview2-com-sys*/out/x64/WebView2Loader.dll' | head -n 1)" "$OUT/Zoes/"
      cc="zig cc -target x86_64-windows-gnu"
      exe=.exe
      ;;
  esac
  (cd "$ROOT/packages/pocketd" && CGO_ENABLED=1 GOOS="${PLATFORM%-*}" GOARCH="${PLATFORM#*-}" CC="$cc" go build -trimpath \
    -ldflags "-s -w -X main.version=$VERSION -X pocketd/internal/config.channel=release -X pocketd/internal/crashreport.dsn=${ZOES_SENTRY_DSN:-}" -o "$OUT/Zoes/pocketd$exe" ./cmd/pocketd)
}

# The Chromium runtime the in-app browser loads (crates/web, the `cef` feature), into Zoes/cef/, where the binary's rpath
# looks. CEF's build copies it into the target folder (build/ inside it since Cargo 1.100). Stripped, libcef.so is a fifth
# of its size. The app loads it when the first page opens; linked, every launch would cost ~45 MB.
chromium() {
  if readelf -d "$OUT/Zoes/pocket-desktop" | grep -q 'NEEDED.*libcef'; then
    fail "pocket-desktop links libcef.so; it should load it on demand (crates/web/src/page/chromium/library.rs)"
  fi
  lib="$(find "$TARGET/dist" -maxdepth 2 -name libcef.so | head -n 1)"
  [ -n "$lib" ] || fail "no libcef.so under $TARGET/dist"
  src="$(dirname "$lib")"
  mkdir -p "$OUT/Zoes/cef"
  for f in libcef.so libEGL.so libGLESv2.so libvk_swiftshader.so libvulkan.so.1 vk_swiftshader_icd.json \
    icudtl.dat v8_context_snapshot.bin chrome_100_percent.pak chrome_200_percent.pak resources.pak; do
    if [ -e "$src/$f" ]; then cp "$src/$f" "$OUT/Zoes/cef/"; fi
  done
  cp -R "$src/locales" "$OUT/Zoes/cef/"
  strip --strip-unneeded "$OUT/Zoes/cef/libcef.so"
}

pack() {
  case "$PLATFORM" in
    linux-*) ARCHIVE="$OUT/Zoes-$PLATFORM.tar.gz"; tar -C "$OUT" -czf "$ARCHIVE" Zoes ;;
    # Git Bash on the Windows runner has 7-Zip but no zip.
    windows-*)
      ARCHIVE="$OUT/Zoes-$PLATFORM.zip"
      if command -v zip >/dev/null; then (cd "$OUT" && zip -qr "$ARCHIVE" Zoes); else (cd "$OUT" && 7z a -tzip "$ARCHIVE" Zoes >/dev/null); fi
      ZOES_VERSION="$VERSION" ZOES_SOURCE="$(cygpath -w "$OUT/Zoes")" ZOES_OUT="$(cygpath -w "$OUT")" iscc -Q "$(cygpath -w "$ROOT/scripts/zoes-setup.iss")"
      SETUP="$OUT/Zoes-$PLATFORM-setup.exe"
      ;;
  esac
}

# What the installed apps poll (crates/updater): the file they install from, the setup on Windows, at its immutable
# v<version>/ URL, signed with the release key.
manifest() {
  file=${SETUP:-$ARCHIVE}
  url="https://dl.zoes.dev/v$VERSION/$(basename "$file")"
  MANIFEST="$OUT/Zoes-$PLATFORM.json"
  # A rerun of the tag publishes the file already at that URL, which caches keep for a year, so the digest stays its own.
  if curl -fsSL -o "$file.published" "$url"; then mv "$file.published" "$file"; else rm -f "$file.published"; fi
  # Git Bash would rewrite the public key, which starts with a slash, as a Windows path.
  (cd "$ROOT/scripts/sign-update" && MSYS_NO_PATHCONV=1 go run . "$PLATFORM" "$VERSION" "$url" "$UPDATE_PUBLIC_KEY") <"$file" >"$MANIFEST"
}

latest() {
  [ "$(gh release view --repo "$REPO" --json tagName -q .tagName)" = "v$VERSION" ]
}

publish() {
  # Signed first, so a key that doesn't fit fails before anything is uploaded.
  manifest
  tries=0
  until gh release view "v$VERSION" --repo "$REPO" >/dev/null 2>&1; do
    tries=$((tries + 1))
    [ "$tries" -le 120 ] || fail "release v$VERSION never appeared; release-mac.sh creates it"
    sleep 60
  done
  "$ROOT/scripts/upload-r2.sh" "v$VERSION" "$ARCHIVE" ${SETUP:+"$SETUP"}
  gh release upload "v$VERSION" "$ARCHIVE" ${SETUP:+"$SETUP"} --repo "$REPO" --clobber
  # An older tag's run that ends last mustn't replace a newer archive. A prerelease is never the latest release, so its
  # manifest never goes up; it goes last, once the file it names is there.
  if latest; then
    "$ROOT/scripts/upload-r2.sh" latest "$ARCHIVE" ${SETUP:+"$SETUP"}
    # Asked again: a newer tag may have become the latest while the archive went up.
    if latest; then "$ROOT/scripts/upload-r2.sh" latest "$MANIFEST"; fi
  fi
}

main() {
  usage="usage: scripts/release-desktop.sh <version> <linux-amd64|linux-arm64|windows-amd64> [--publish]"
  case "${1:-}" in
    [0-9]*.[0-9]*.[0-9]*) VERSION=$1 ;;
    *) echo "$usage" >&2; exit 2 ;;
  esac
  case "${2:-}" in
    linux-amd64|linux-arm64|windows-amd64) PLATFORM=$2 ;;
    *) echo "$usage" >&2; exit 2 ;;
  esac
  PUBLISH=0
  case "${3:-}" in
    --publish) PUBLISH=1 ;;
    "") ;;
    *) echo "$usage" >&2; exit 2 ;;
  esac
  OUT="$DESKTOP/target/release-$PLATFORM"
  SETUP=
  rm -rf "$OUT"
  mkdir -p "$OUT/Zoes"
  if [ "$PUBLISH" = 1 ]; then check_tag; fi
  build
  pack
  if [ "$PUBLISH" = 1 ]; then publish; fi
  echo "release-desktop: $ARCHIVE ${SETUP:-}"
}

main "$@"
