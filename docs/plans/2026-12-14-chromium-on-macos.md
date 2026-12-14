# Chromium web tabs on macOS

## Why

A host's tab (see `2026-12-14-host-web-preview.md`) reaches the host's `localhost` through a SOCKS proxy. WKWebView never
sends loopback traffic through a proxy, so on macOS a host's tab can't open. Chromium (CEF) can, and Linux already draws
web tabs with it.

## Shape

macOS builds with the `cef` feature use the Linux path in `crates/web/src/page/chromium*` unchanged: CEF renders
offscreen and hands BGRA frames to the app, which paints them as images.

- `crates/web/build.rs` sets the cfgs: `chromium` (cef on Linux or macOS), `webview` (wry), `wkwebview` (wry on macOS).
- `page/chromium/framework.rs` loads `Chromium Embedded Framework.framework` from `Contents/Frameworks` (the helpers from
  three levels up) and finds the helper app.
- `page/chromium/nsapp.rs` gives GPUI's `NSApplication` class the `CefAppProtocol` methods CEF calls at runtime.
- `zoes-helper` (`crates/web/src/bin`) is the subprocess binary, copied into five `Zoes Helper*.app` bundles.
- Keys carry macOS virtual key codes (`input::native`), which CEF on macOS reads.
- Chat's inline HTML cards keep WKWebView on every macOS build; they never reach a host.
- No GPU textures: GPUI on macOS draws with Metal, so frames arrive as pixels. IOSurface sharing is a later step.

Release builds stay on WKWebView. Packaging CEF for release is a separate change: universal binary, notarization,
hardened-runtime entitlements, Chromium's sandbox (pages run with `no_sandbox` today), and the real keychain in place of
`use-mock-keychain`, whose fixed key leaves saved cookies readable to any local process.

## Run-book on a Mac

From the repo root, with Xcode command-line tools, `cmake` and `ninja` installed:

1. `cd packages/desktop && cargo clippy -p web -p pocket --features pocket/cef --all-targets -- -D warnings && cargo test -p web --features cef`
   (`a_key_event_carries_its_macos_code_and_character` runs only here)
2. From the repo root, `scripts/bundle-dev.sh --cef`. It builds `packages/desktop/target/release/Zoes Dev.app`
   (`<app>` below); the first build downloads CEF (~300 MB).
3. Check the bundle: `ls "<app>/Contents/Frameworks"` lists `Chromium Embedded Framework.framework` and five
   `Zoes Helper*.app`; `codesign --verify --deep "<app>"` passes.
4. Launch the bundled app from a terminal (`"<app>/Contents/MacOS/pocket-desktop"`) so its log shows; no
   `chromium: no … to adopt` line. Open any web tab (`https://example.com`): it draws, scrolls, takes clicks and
   typing, and the cursor changes over links. In a text field: Shift+letter types a capital, `?` types once,
   Backspace and arrows act once, Cmd+C/V copy and paste.
5. Run this branch's pocketd on both ends: here (`cd packages/pocketd && go build -o /tmp/pocketd ./cmd/pocketd`, then
   `/tmp/pocketd serve` from a terminal outside Zoes), and on the host (`scripts/package-pocketd.sh dev linux-amd64`, then
   update the host from the Dev app). Start a server in one of the host's Terminals (`python3 -m http.server 8123`) and
   open its port from the side panel: the page loads in a tab.
6. Quit the app: no crash report, and no `Zoes Helper` process left (`pgrep -fl "Zoes Helper"`).

If it crashes at start, look in `~/Library/Logs/DiagnosticReports` for `Zoes`. A crash in `-[NSApplication
isHandlingSendEvent]` means `nsapp::adopt` ran after CEF started; a missing framework means step 3 failed.
Pages that stay blank with a GPU or renderer process missing from `pgrep -fl "Zoes Helper"` point at the helper
names: Chromium derives `Zoes Helper (GPU)` and the rest from `browser_subprocess_path`, and `bundle-dev.sh` must
create exactly those.
