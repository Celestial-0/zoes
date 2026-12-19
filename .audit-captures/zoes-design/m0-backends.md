# Zoes Design: restricted web surface, support by backend

M0 render spike plus the rendering half of M4. `m0-isolation.txt` is the recorded run of
`cargo run -p web --example design_surface -- <dir>` on macOS 26.6.2 (arm64, WKWebView). The PNGs beside it
come from the same run.

| Backend | Build | Design surface | Evidence |
| --- | --- | --- | --- |
| WKWebView (macOS, default build) | `wkwebview` | **Built and run.** Select, Preview, pick, device viewport and zoom, snapshot, capture, overlay pointer | `m0-isolation.txt`, all checks pass |
| Chromium (CEF), Linux and macOS with `--features cef` | `chromium` | `Unsupported`; never compiled with CEF here (needs the CEF download) | none |
| WebView2 (Windows) | `webview` | `Unsupported`; `cargo clippy --target x86_64-pc-windows-gnu` is clean | compile only |
| Linux without `cef` | none | `Unsupported`; `cargo clippy --target x86_64-unknown-linux-gnu` is clean | compile only |

`web::design::SUPPORTED` is true only for WKWebView. Elsewhere `DesignSurface::new` returns `Err(Unsupported)` and
`capture` returns `CaptureError::Unsupported`, so a caller shows source and export.

## What WKWebView does here

- **Own context.** A new `WKWebView` per page instance (per document and mode) in a non-persistent data store. The
  document is served from bytes by a custom scheme (`zoes-design://doc/<token>/index.html`) that answers only that one
  path. No file URL, and no shared cookies, storage or history with the browser feature.
- **Policy.** The response header is `Content-Security-Policy: sandbox allow-scripts; default-src 'none'; …`. The
  sandbox gives an opaque origin (no cookies, `localStorage`, `sessionStorage` or IndexedDB: `SecurityError`) and no
  popups, forms, downloads, dialogs or top navigation. `script-src` is `'none'` in Select and `'unsafe-inline'` (no
  `eval`) in Preview. A WebKit content rule list refuses `http(s)`, `ws(s)`, `ftp` and `file` loads before the
  document starts. The navigation handler allows only the document's own address and its fragments; windows,
  downloads and permission prompts are refused.
- **WebRTC and WebTransport.** Found by the harness: an unmodified WKWebView let a Preview page send UDP (STUN) to
  `127.0.0.1` (6 packets) although CSP, the sandbox and the content rules saw nothing. The surface's script now sets
  `RTCPeerConnection`, `webkitRTCPeerConnection`, `RTCDataChannel`, `RTCSessionDescription`, `RTCIceCandidate` and
  `WebTransport` to a non-writable `undefined` before the page runs; with frames and windows refused the page has no
  fresh global to recover them from. Re-run: 0 packets. Other UDP or non-HTTP channels of WebKit are not enumerated.
- **Scripts in Select.** `allow-scripts` is needed for the app's own injected script (it runs as the page's; WebKit
  applies the sandbox to it). The page's own scripts are refused by `script-src 'none'` (the fixture's inline script
  did not run).
- **Viewport before scale.** The WKWebView is sized `viewport × scale` and given `pageZoom = scale`, so
  `innerWidth × innerHeight` is the device's at every zoom (exact on width, within 1 px on height when the scale
  rounds). A frame larger than the pane is cut to it and offset by the pane's scroll.
- **Page-zoom side effect.** `devicePixelRatio` reads `display ratio × scale` (2, 1.4, 1, 3 at 100%, 70%, 50%, 150%).
- **Snapshot.** `takeSnapshot` with `snapshotWidth = viewport width` gives the viewport at full size even when the
  view is scaled, and `capture` loads a separate page off the window. Output is normalised to viewport pixels
  (a 2× display is downscaled), so it does not depend on the screen.
- **Scrollbars** are hidden in the page so its layout width is the device's whatever the system scrollbar setting.

## Not verified

- **Animation in this run.** The harness window reports `visibilityState: "hidden"` (display asleep or window
  occluded), so the page gets ~no animation frames. The pointer's transition values (300 ms,
  `cubic-bezier(.77,0,.175,1)`, outline 150 ms, reduced motion 0 ms) and target are read from computed style; the
  glide's end point as drawn is not observed.
- **Native placement** (clipping, hit testing, parking under menus, z-order against GPUI popovers) is not exercised
  in the real app window. The surface reuses the existing macOS `Frame`, which the browser feature already places.
- **Wheel routing** when the frame is larger than the pane: the page, not the pane, receives the wheel.
- **File inputs.** A click on `<input type=file>` is cancelled in the page (the harness did not hang on a modal
  panel), but the native panel path is wry's and was not driven with a real user gesture.
- **Selector uniqueness.** The page counts `querySelectorAll(selector).length` and the bridge refuses a pick unless it
  is 1 (`Reject::NotUnique`), and the selector's shape (`valid_selector`). The host does not re-resolve it in the
  page. WebKit confirmed all 38 elements of the Kyoto fixture pick to exactly their own element.
- **Keys.** The surface hands first responder back to the window's own view on park, on replacing a page and on drop
  (as `Page` does); it was not driven by a real click here.
- **Download refusal.** The sandbox (no `allow-downloads`) stops `a[download]` before the app's handler runs, so no
  `Blocked::Download` is reported; nothing arrives, but the harness does not assert a file is absent.
