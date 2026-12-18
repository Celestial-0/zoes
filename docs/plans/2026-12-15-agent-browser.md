# Agent control of the desktop browser

## Goal

A user asks the agent to test a web app. The user sees the page beside the chat, can intervene, and receives evidence from that very tab. Linux uses the embedded Chromium build, macOS uses WKWebView and Windows uses WebView2. Each desktop talks to its local pocketd. Phone and remote-host connections cannot claim these requests.

## Delivery plan

1. Add discoverable browser tools to the existing authenticated MCP server. Derive the session from the caller's terminal. Route a request to one local owner desktop over the existing socket with a negotiated capability, a unique ID, a deadline and at most one outstanding call per session. Never broadcast it to phones or save it in the event log.
2. Open a private tab directly for the visible calling session. Show an agent indicator and a stop button. Keep normal tabs, profiles and downloads out of scope. Stop control on request, close or disconnect. Restrict main-frame navigation to the initial HTTP(S) origin. Pause access when the tab is hidden.
3. Use CEF's in-process DevTools observer, WebView2's protocol API and WKWebView's script and snapshot APIs. Do not expose an HTTP debugging port or an arbitrary script/protocol tool. List visible controls and page text, act on a reference or unique CSS selector, emulate a viewport and collect recent console diagnostics. Treat page content as untrusted. Keep password values out of text snapshots.
4. Save a PNG of the current viewport and record short, bounded MP4 demonstrations with FFmpeg. Report missing support and errors. Keep image bytes out of the socket and give the agent the local path. Screenshots and recordings can include any visible information.
5. Test session and connection isolation, refusal, cancellation, malformed requests, navigation boundaries and the real Chromium path with a local fixture. Exercise a form, a narrow viewport, console errors, a screenshot and recording. Verify builds with and without CEF.

## Tool contract

The built-in browser is the Zoes tab beside the chat. Browser tools are listed at startup for all MCP clients, on `zoes-direct` for Codex and `zoes` for other clients. Users can request a browser test in plain language. `browser_open(url)` opens a page or navigates the session's existing tab within its original origin. It succeeds only once that page commits, so a 204 or a download is an error. `browser_snapshot` returns text and short-lived control references. `browser_act` accepts click, fill, select, press and scroll. The violet pointer moves before the agent interacts with a control and briefly marks clicks. It ignores input and fades when idle. Reduced motion skips travel. Refresh the snapshot after navigation. `browser_resize` sets dimensions or resets them. `browser_console` reads bounded diagnostics. `browser_screenshot` saves a PNG. `browser_record` starts or stops a clip. A clip cut short by a capture failure comes back with `endedEarly` and the reason. A repeated stop returns the last clip, in case the first answer was lost. `browser_stop` releases the tab. Opening after a stop creates a fresh private tab.

## Usage

1. Keep the requesting chat visible. Ask the agent to test a local web app in the Zoes browser. There is no browser approval dialog.
2. The agent opens the page using `browser_open` with a URL such as `http://localhost:5173/`. A private tab appears beside the chat if space allows.
3. In a snapshot each control has a `ref`. Pass it to `browser_act`, for example `{"action":"fill","ref":"<ref>","value":"Ada"}`. A unique CSS selector also works. After a navigation, obtain a fresh snapshot.
4. For mobile layout, use `browser_resize` with `{"width":390,"height":844}`. Send `{}` to restore the pane size. This tests CSS layout without changing the user agent or turning on touch emulation.
5. To keep a clip, call `browser_record` with `{"action":"start"}`, then `{"action":"stop"}` before releasing the tab. MP4 recording needs FFmpeg with libx264, runs at up to 12 frames per second, and stops capturing after 60 seconds. PNGs and MP4s are local temporary files. Use test data.
6. Choose **Agent · Stop** to release the tab. Nothing more is sent to the page from then on; a step it had already taken, such as a click, can still finish. Closing it, manually submitting another address or disconnecting also ends control. Another open starts a new private tab.

The browser does not fill password or file fields. Navigation stays on the same origin. WebKit uses DOM events for click and keyboard input, so sites that require trusted input can behave differently. On Windows and Linux the engines dispatch mouse and keyboard events.

## Repeatable checks

- From `packages/pocketd`, run `go test ./e2e -run TestABrowserTool` on Unix for the MCP round trip. Use `go test -race ./internal/browser ./internal/mcp ./internal/wsserver -run 'TestBrowser|TestOnlyTheChosen'` for routing and permission tests.
- From `packages/desktop` on macOS or Windows, run `cargo run -p web --example browser_control`. On Linux add `--features cef` and point `LD_LIBRARY_PATH` at the directory containing `libcef.so`. This starts a temporary loopback fixture and a real browser. It exercises the form, console, viewport, PNG and MP4 capture, then checks that controls stop working after release.

## Follow-up

Multi-host routing needs explicit target and artifact transfer semantics. Cross-origin sign-in, interacting inside nested frames, and attaching to an existing personal tab are outside this first delivery.
