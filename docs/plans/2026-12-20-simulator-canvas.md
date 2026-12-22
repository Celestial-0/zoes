# Simulator canvas

Implementation plan for the desktop's Simulator tab. Written on branch `device-native-review` (origin/main `577516325` plus the uncommitted zoes-device work) on 2026-12-20.

The Simulator tab becomes a canvas: every running simulator and emulator side by side in a device frame, picked, moved and resized like objects, with a floating Inspector drawer for settings and debugging. The design reference is the [prototype](../../.ui-review/prototypes/simulator-canvas.html). Its weather screens, logs, requests and builds are fixtures.

This builds on the native panel that is not merged yet: `crates/device` (H.264 feed through VideoToolbox, IOSurface for local simulators), `browser/simulator/screen.rs` (`SimScreen`, one device) and pocketd serving zoes-device. Merge those first (section 8, PRs A–C).

## 1. What ships, and what waits

Each control is built only when zoes-device can back it. A control with no backend isn't drawn: no disabled placeholders and no "coming soon".

| Area | Phase 1 (zoes-device today) | Later (needs zoes-device work) |
| --- | --- | --- |
| Canvas | All booted devices, select, move, resize, pan, zoom, fit, 100%, frame on/off, remove from canvas, add (boots an iOS simulator or an Android AVD) | Shut down |
| Bottom toolbar | Devices, layout, Home, Screenshot, Rotate (Android) | Record, Annotate, Rotate on iOS |
| Top toolbar | Count, layout, keyboard, zoom −/fit/%/+, frame, collapse, more, Inspector | |
| Settings tab | Appearance, Text Size, Reduce Motion, Increase Contrast, Show Borders, Reduce Transparency (iOS), Color filter, VoiceOver (iOS) | Liquid Glass, Slow Animations, Location, Time Zone, Sound/Output/Input, Face ID/Fingerprint, Contacts, Photo Library |
| Info tab | Model, system, connection, identifier, resolution, orientation, stream fps/bitrate/delay/dropped (`stats`) | |
| Apps tab | Foreground app, its CPU/memory (`usage`) | Installed apps, launch, terminate, install |
| Accessibility tab | UI tree (`/ui`), find an element, highlight it on the device | Screen audit |
| Actions tab | Home, Screenshot, Type | Permissions, status bar override, keychain reset, push notification |
| Logs, Network, Build, AI tabs | Not shown | Each needs its own backend; see section 7 |

The Settings rows follow `Settings()` from zoes-device for the selected device, so iOS and Android show their own lists (`ios/settings.go`, `android/settings.go`). The prototype's labels are kept where they match.

## 2. Code layout

Follow ADR 0003. All in `crates/pocket/src/browser/simulator/` unless noted.

| File | Holds |
| --- | --- |
| `canvas.rs` | `Canvas`: plain state with no GPUI entities. Devices on the canvas (id, position, scale, removed), pan, zoom, selection, layout. Free functions: `arrange(layout, sizes, area)`, `fit_all`, `zoom_about(point, factor)`, `hit(point) -> Hit` (device, its handle, the × or nothing), `to_device(point) -> (id, x, y)` for touches. All the canvas tests are here. |
| `canvas_view.rs` | `SimCanvas` entity, the tab's view in place of `SimScreen`. It owns `Canvas`, the device list, both toolbars and the drawer, handles pointer, wheel, pinch and keys, and draws the dotted background. |
| `device_view.rs` | `DeviceView` entity, one per device on the canvas. It owns that device's `Feed` / `SimDisplay` and draws its frame and picture. A new frame notifies only this entity. |
| `frame_art.rs` | The device bezel drawn as quads: outer rounded rect, screen inset, radius from the platform and screen ratio, side buttons, Dynamic Island or punch hole. No image assets. |
| `inspector.rs` and `inspector/` | `Inspector` entity, the floating drawer: tab row, header with a device picker, one file per tab (`settings.rs`, `info.rs`, `apps.rs`, `accessibility.rs`, `actions.rs`). |
| `crates/device/src/api.rs` | New calls: `settings`, `set_setting`, `ui`, `usage`, `watch_app` (SSE), `app_icon`, `input` (POST, for Home or Type when no stream is open). |
| `crates/device/src/wire.rs` | Parse `stats` into `Stats { fps, bitrate, delay_ms, dropped }`. Add `Input::Rotate`. |

`screen.rs` goes away. Its `fit`, `fraction` and `dom_code` and their tests move into `canvas.rs` and `device_view.rs`.

## 3. Rendering and performance

**Step 0: redraw only the device that changed.** Today each frame of `SimScreen` makes `Desktop::render` run (about 68 runs a second while a simulator animates, against 21 at rest). The root view fails gpui-fast's splice check at `vendor/gpui-fast/src/fast/splice.rs:346`. The cause is any scroll-offset read in its subtree, and `strip_tabs` reads one at `crates/pocket/src/panels/strip.rs:289`. A divider's `deferred` trips `splice.rs:394` when panes are split. With several devices the cost multiplies. So before the canvas:

1. Measure with a temporary `[DEBUG-…]` render counter and capture `bench`, using one and then two animating devices.
2. Fix it. In the fork, change `read_an_offset` to `offset_read_changed` at `splice.rs:346`, as is already done for nested views at `splice.rs:606`, and add a fork test. If the fork's tests show why the guard is there, fall back to app side: move the offset read out of `strip_tabs`, and keep the dividers' `deferred` out of the path.
3. Pass: `Desktop::render` stays at its rest rate while two devices play, and `own_view` animations stop redrawing the window too.

**Status: deferred.** The fork's tests don't build here (their dev-dependencies and assets aren't vendored), so the `splice.rs:346` change couldn't be proved and was reverted. Device frames coalesce into one window frame per vsync, so the cost doesn't grow with the number of devices. Pick it up as its own PR with the fork's tests running.

**Feeds.**
- One `Feed` per Android device and one `SimDisplay` per local iOS simulator (zero copy; its stream carries input only).
- A device scrolled off the canvas or smaller than about 120 pt sends `pause`. Its picture freezes at the last frame and resumes on return. The Simulator tab hidden pauses all.
- The Android bitrate follows the drawn size. zoes-device's ABR already reacts to `ack` backlog, so start at `BITRATE` and let ABR settle.

**Animations.**
- Every motion lives in its own entity, never in `Desktop`'s tree: drawer slide, selection outline, device appear and remove, zoom to fit.
- Springs come from `ui::morph`'s timing where it fits.
- `theme` reduced motion turns each into a cross-fade or a jump.
- Pan and zoom follow the pointer with no animation.

## 4. Interaction

Interaction follows `docs/DESIGN.md`:
- A popover's trigger shuts it on a second press, Inspector included.
- A scroll area inside the drawer keeps the wheel until its end (`ui::nested_scroll`).

- **Canvas:** two-finger scroll pans. Pinch or ⌘-scroll zooms about the pointer, from 25% to 200%. Fit (⌘0) frames all devices; 100% (⌘1) shows device points 1:1. The zoom value is shown in the toolbar.
- **Device:**
  - A click on the screen is a touch. Down, move and up go through `to_device`, as `SimScreen` does now.
  - A click on the bezel or the name selects the device. Dragging the bezel moves it.
  - The corner handle scales it, from 40% to 150%.
  - × removes it from this canvas only. The simulator keeps running, and picking it in the device list brings it back.
- **Selection:** the outline is the theme accent, with the name in a pill and the ×. Esc closes the menu, then the inspector, then the device list. Keys go to the selected device, or to the only device when there is one. The keyboard toggle switches between typing into the device (keys and text) and Zoes's own shortcuts.
- **Device list:**
  - A drawer on the left, opened from the toolbar's Devices button or +, like the inspector on the right. Devices, Simulators and Android Emulators, each row with its kind, OS and a dot when on; long groups show five and "Show N more"; a filter at the bottom (⌘F).
  - Picking a device that is off opens its stream, which boots it (`ios.Open`, or `emulator -avd` for an `avd:` id). It shows "Booting…" until the first frame. A booted emulator comes back under its adb serial and keeps its place.
- **Layout:** Row (side by side, the default), Focus (the selected device large, the others small in a column) and Stack (one at a time, ←/→ to switch). A manual move or resize switches to Free and keeps positions.
- **Rotate** (Android) sends `rotate`. The frame turns with a spring, and the canvas re-fits if Fit was on.
- **Screenshot** keeps today's behaviour: the picture goes to the chat (`ScreenEvent::Shot`).
- **More menu:** Open the web inspector (today's page, for anything native lacks), and Copy device id.
- **Narrow panel** (under about 700 pt, when split beside a chat):
  - The drawer floats over the canvas the same way.
  - The canvas shifts so the selected device stays clear of it.
  - The bottom toolbar ends left of the drawer.

## 5. Inspector drawer

- The drawer is a floating card: 12 pt from the tab's top, right and bottom edges, 360 pt wide, radius and shadow from `theme`, and blur over the canvas.
- The canvas doesn't reflow under it. Instead the view pans so the selected device isn't covered.
- It slides in from the right with a spring and can be interrupted. It closes on Inspector, Esc or ×.
- The header is "Settings · iPhone 17 ▾": the tab name and a device picker. The picker follows the canvas selection and also changes it.
- Tabs load what they show when opened and refresh while open:
  - Settings: read once, then after each set.
  - Apps: SSE while open.
  - Info: `stats` live from the feed.
  - Accessibility: on demand, plus a Refresh button.
- **Writes** follow CLAUDE.md's click rule. A setting changes optimistically, the call runs in the background, and the row reverts with an inline error if zoes-device refuses.

Only tabs with a backend are drawn: Settings, Info, Apps, Accessibility and Actions in phase 1. The row keeps the prototype's order, so tabs added later slot in.

## 6. States

- **No device on:**
  - The canvas shows the note and **Choose a device**, as today.
  - The device list opens from it, and setup problems (`problems` from `api::devices`) are listed above.
  - It re-lists every 2 s while empty (already done).
- **Booting:** the frame is drawn with "Booting…" inside until the first frame.
- **Disconnected:** the frame keeps the last picture dimmed, with "Connection lost" and **Reconnect**. The other devices go on. After 30 s gone, the device leaves the canvas.
- **Tool missing:** a device whose platform has a problem shows it in its frame with the fix ("brew install …").

## 7. zoes-device work, later phases

Each is a release of zoes-device (a new tag, then the `go.mod` bump), then a tab or row here. In rough value order:

1. **Logs:** `simctl spawn log stream` and `adb logcat`, as an SSE `GET api/devices/{id}/logs?level=&q=`. Crash reports from `~/Library/Logs/DiagnosticReports` and `adb shell dumpsys dropbox`.
2. **Apps:** `simctl listapps`, `launch` and `terminate`, `pm list packages`, `am start` and `am force-stop`, and install by drag-and-drop of a `.app` or `.apk`.
3. **Location, time zone, permissions, push, status bar:**
   - iOS: `simctl location`, `privacy`, `push` and `status_bar`.
   - Android: `emu geo fix`, `pm grant` and `revoke`, `cmd notification`.
4. **Record:** `simctl io recordVideo`, `adb screenrecord`; the file goes to the chat like a screenshot.
5. **Shutdown:** `adb emu kill`, `simctl shutdown`. (Android boot landed in v0.1.1.)
6. **iOS rotate** needs the stream and touches to follow orientation. Today idb rotates the simulator but the video and touches stay portrait.
7. **Network capture:** a proxy per device. This is the largest item, so plan it separately.
8. **Build & Run:** `xcodebuild` and Gradle from the session's worktree. This belongs to the agent tooling rather than the panel, so plan it separately.
9. **AI tab:** the device tools are already in pocketd's MCP toolkit. The tab would only show which agent last used them. Leave it out until someone asks.

## 8. PRs

| PR | Contents | Depends on |
| --- | --- | --- |
| A | pocketd serves zoes-device in place of serve-sim (bump zoes-device to v0.1.1 first, which drops the local `replace`) | |
| B | Native panel through H.264 (`crates/device` feed and decoder, `SimScreen`) | A |
| C | IOSurface for local simulators and gpui-fast-apple drawing BGRA | B |
| D | Desktop redraws only the device that changed (section 3 step 0) | |
| E | Canvas: `canvas.rs`, `SimCanvas`, `DeviceView`, frame art, toolbars, layouts, add, remove, states | B, C, D |
| F | Inspector drawer: Settings, Info, Apps, Accessibility, Actions, and the `device::api` calls | E |
| G… | One per section 7 item, each with its zoes-device release | F |

Each PR comes from `.github/pull_request_template.md` with one `type:` label. Run the CLAUDE.md checks before each. For view PRs, capture before and after with `.ui-review/fixture/capture.sh`.

## 9. Testing

- **Unit, in `canvas.rs`:**
  - `row_layout_sets_devices_side_by_side_centred`
  - `zooming_keeps_the_point_under_the_pointer`
  - `fit_frames_every_device_with_a_margin`
  - `a_click_on_the_bezel_selects_and_on_the_screen_touches`
  - `a_device_scrolled_out_of_view_is_paused`
  - `a_removed_device_comes_back_from_add`
- **Unit, in `inspector/settings.rs`:**
  - `rows_follow_the_settings_the_device_offers`
  - `a_refused_setting_reverts_with_its_error`
- **The device crate:** request and parse tests for each new `api` call. The `a_live_…` tests stay gated by env.
- **pocketd:** the gated `TestABootedDeviceStreamsThroughTheServersOwnHandler` grows to cover settings get/set and `/ui`.
- **verify-zoes:**
  - Drive two devices through `FIXTURE_SIM_URL`.
  - Cover select, move, resize, pan and zoom (`pan`, `pinch` steps), a touch that opens an app, Home, a screenshot into the chat, the drawer opened and a setting toggled (check it on the device with `simctl ui` or `adb shell settings get`), and the empty, booting and disconnected states.
- **Performance:** `bench` with `FIXTURE_SESSIONS=60 FIXTURE_CHANGED=1200` and two devices animating. Count presented frames per device and `Desktop::render` calls per second. Targets:
  - p50 within today's 5–7 ms;
  - each local iOS simulator presented at its own rate (≥55/s on an idle machine);
  - `Desktop::render` at its rest rate.

## 10. Decisions to confirm

1. **Theme:** the panel follows the app's theme. The prototype is dark only because that's how it was reviewed; it doesn't make the panel dark on its own.
2. **Hidden tabs:** tabs without a backend are hidden, not shown disabled.
3. **× is not shutdown:** × removes a device from the canvas and leaves it running. Shutdown would be a separate item in More, once zoes-device has it.
4. **Persistence:** canvas positions, scale, layout and removed devices are this desktop's view, so they persist in `desktop.json` per project, keyed by device id. Nothing goes to pocketd.
5. **Selection colour:** the selection outline uses the theme accent, not Tether's orange.
6. **Fork change:** step 0 changes the gpui-fast fork, which is ours to patch. If its tests forbid it, the app-side fallback may not reach the target with split panes.
