//! The command surface shared by CEF, WebView2 and WKWebView.
use super::{
    Page,
    steer::{IDLE, Steer},
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    sync::{Arc, Weak},
    time::{Duration, Instant},
};
use url::Url;

type Response = Result<Value, String>;

pub(super) const TAKEN: &str = "The user took over the browser. Wait until they hand it back, then take a browser_snapshot.";
const STEPPED_IN: &str = "The user stepped in and used the page, so this didn't run. Take a browser_snapshot and go on from what it shows.";

/// How far the page the agent last asked for has got. Until it commits, the one it replaces is still on screen, and
/// stays there when the server has nothing to show (a 204 or a download).
#[derive(Default)]
pub(super) struct Navigation(Cell<Stage>);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Stage {
    #[default]
    Idle,
    Asked,
    /// Asked for a jump within the page, which loads nothing and can't fail.
    Jumping,
    /// The engine took it up. A failure before this is an older page's, dropped to make way.
    Begun,
    Committed,
    Failed,
}

impl Navigation {
    pub(super) fn ask(&self, jumps: bool) {
        self.0.set(if jumps { Stage::Jumping } else { Stage::Asked });
    }

    #[cfg_attr(not(any(chromium, test)), expect(dead_code, reason = "wry doesn't say which page a failure is of"))]
    pub(super) fn begin(&self) {
        if self.0.get() == Stage::Asked {
            self.0.set(Stage::Begun);
        }
    }

    /// A page loaded. Only the one asked for commits here: one the page goes to later is its own doing.
    pub(super) fn commit(&self) {
        if matches!(self.0.get(), Stage::Asked | Stage::Jumping | Stage::Begun) {
            self.0.set(Stage::Committed);
        }
    }

    /// The address changed within the page. The page before can do that too, so it only answers a jump.
    pub(super) fn moved(&self) {
        if self.0.get() == Stage::Jumping {
            self.0.set(Stage::Committed);
        }
    }

    #[cfg_attr(not(any(chromium, test)), expect(dead_code, reason = "wry doesn't say which page a failure is of"))]
    pub(super) fn fail(&self) {
        if self.0.get() == Stage::Begun {
            self.0.set(Stage::Failed);
        }
    }

    async fn settled(&self, limit: Duration) {
        wait_while(limit, || matches!(self.0.get(), Stage::Asked | Stage::Jumping | Stage::Begun)).await
    }
}

async fn wait_while(limit: Duration, waiting: impl Fn() -> bool) {
    let from = Instant::now();
    while waiting() && from.elapsed() < limit {
        async_io::Timer::after(Duration::from_millis(5)).await;
    }
}

/// What the engine has been handed and not yet answered. None of it can be taken back.
#[derive(Default)]
pub(super) struct InFlight(RefCell<Vec<Weak<()>>>);

impl InFlight {
    /// Kept until the engine answers, or drops the question.
    pub(super) fn start(&self) -> Arc<()> {
        let token = Arc::new(());
        let mut waiting = self.0.borrow_mut();
        waiting.retain(|w| w.strong_count() > 0);
        waiting.push(Arc::downgrade(&token));
        token
    }

    async fn settled(&self, limit: Duration) {
        let waiting = self.0.take();
        wait_while(limit, || waiting.iter().any(|w| w.strong_count() > 0)).await
    }
}

/// Whether going from `from` to `to` only jumps within the page, which loads nothing. Asked for the fragment it
/// is already at, WebKit loads the page again and Chromium doesn't.
pub(super) fn jumps_within(from: &str, to: &str) -> bool {
    let (Ok(mut from), Ok(mut to)) = (Url::parse(from), Url::parse(to)) else { return false };
    if to.fragment().is_none() || cfg!(wkwebview) && from == to {
        return false;
    }
    from.set_fragment(None);
    to.set_fragment(None);
    from == to
}

pub(super) fn origin(url: &str) -> Option<String> {
    let u = Url::parse(url).ok()?;
    (matches!(u.scheme(), "http" | "https") && u.username().is_empty() && u.password().is_none()).then(|| u.origin().ascii_serialization())
}

/// The overlay over a page an agent drives: its glow and the pill saying who has the page.
#[derive(Clone, Copy)]
pub(super) enum Glow {
    /// The pill, and the glow as `Steer::glows` says.
    Show,
    Off,
    /// Gone at once, for a screenshot.
    Hold,
}

fn glow_script(glow: Glow, steer: &Steer) -> String {
    let mode = match glow {
        Glow::Show => "show",
        Glow::Off => "off",
        Glow::Hold => "hold",
    };
    let state = serde_json::json!({
        "lit": steer.glows(),
        "taken": steer.taken(),
        "acting": steer.acting(),
        "recording": steer.recording(),
        "reduced": steer.reduced(),
        // Offscreen Chromium sends the app a frame for each step of an animation, so the glow holds still there.
        "offscreen": cfg!(chromium),
        "radius": crate::PAGE_RADIUS,
        "native": crate::NATIVE_GLOW,
        "accent": format!("{},{},{}", steer.accent() >> 16, steer.accent() >> 8 & 0xff, steer.accent() & 0xff),
    });
    format!("({})({mode:?},{state})", include_str!("glow.js"))
}

/// Ends the agent's command, and shows the glow as it now stands, even when the command is dropped partway.
struct Resync<'a>(&'a Page);

impl Drop for Resync<'_> {
    fn drop(&mut self) {
        self.0.steer().act(false);
        self.0.steer().hold(false);
        self.0.sync_glow();
    }
}

/// How often to check whether the page has opened. The system web views don't report a jump within the page, so there
/// the pause also gives the jump time to land.
const OPEN_CHECK: Duration = Duration::from_millis(if cfg!(chromium) { 10 } else { 60 });
const OPEN_LIMIT: Duration = Duration::from_secs(6);

impl Page {
    /// Waits for the engine to finish what a dropped command had already handed it, so nothing of it lands later: a
    /// step on the page, or the page it was opening.
    pub async fn settled(&self) {
        let limit = Duration::from_secs(5);
        futures::join!(self.in_flight().settled(limit), self.opening().settled(limit));
    }

    /// The agent looks at the page only once the user leaves it alone.
    async fn wait_for_user(&self) -> Result<(), String> {
        let from = Instant::now();
        while self.steer().user_busy() {
            if from.elapsed() > IDLE * 5 {
                return Err("The user is still using the page. Take another browser_snapshot in a moment.".into());
            }
            async_io::Timer::after(Duration::from_millis(50)).await;
            self.check_control()?;
        }
        Ok(())
    }

    fn still_mine(&self, acts: u64) -> Result<(), String> {
        if self.steer().acts() == acts { Ok(()) } else { Err(STEPPED_IN.into()) }
    }

    /// What a press or key led to: the tab on its way elsewhere, or kept from going.
    async fn aftermath(&self, moves: u64, action: &Value) -> Response {
        let steer = self.steer();
        wait_while(Duration::from_millis(60), || steer.moves() == moves && !steer.was_blocked()).await;
        let mut value = json!({"performed":action});
        if let Some(why) = steer.blocked() {
            value["blocked"] = why.into();
        } else if steer.moves() != moves {
            value["navigating"] = true.into();
        }
        Ok(value)
    }

    pub async fn wait_for_page(&self) -> Response {
        let acts = self.steer().acts();
        let asked = Instant::now();
        while asked.elapsed() < OPEN_LIMIT {
            async_io::Timer::after(OPEN_CHECK).await;
            if !self.control_active() {
                return Err("Browser control ended".into());
            }
            self.still_mine(acts)?;
            let stage = self.opening().0.get();
            if stage == Stage::Failed {
                if let Some(why) = self.steer().blocked() {
                    return Err(why);
                }
                return Err("The page didn't open. The server may be down, or have sent a download or nothing to show.".into());
            }
            if stage == Stage::Committed && !self.page_loading() && self.check_control().is_ok() {
                return Ok(json!({"opened":true,"url":self.url()}));
            }
        }
        Err("Page not ready. Check the tab or try browser_snapshot.".into())
    }

    #[cfg(not(wkwebview))]
    pub(in crate::page) async fn viewport_image(&self, video: bool) -> Result<String, String> {
        let params = if video { json!({"format":"jpeg","quality":78}) } else { json!({"format":"png","optimizeForSpeed":true}) };
        let mut result = self.command("Page.captureScreenshot", params).await?;
        match result["data"].take() {
            Value::String(data) => Ok(data),
            _ => Err("No image returned".into()),
        }
    }

    /// A base64-encoded image of the viewport, for a PNG or an MP4 frame. A still leaves out the glow, so an agent's
    /// screenshot shows only the page; a recording keeps it, as it keeps the pointer.
    pub async fn capture_viewport(&self, video: bool) -> Result<String, String> {
        if video {
            return self.viewport_image(true).await;
        }
        let _restore = Resync(self);
        self.steer().hold(true);
        // A page that broke the glow still gets its screenshot.
        let _ = self.eval_control(&self.glow_script(Glow::Hold)).await;
        self.viewport_image(false).await
    }

    /// The user takes the page from the agent.
    pub fn take_over(&self) {
        self.steer().take(true);
        self.sync_glow();
    }

    /// The pill's Hand back, if the user's own press sent it; see `Steer::hand_back`.
    pub fn hand_back(&self) -> bool {
        let handed = self.steer().hand_back();
        self.sync_glow();
        handed
    }

    /// The user pressed the page, as the app saw it.
    pub fn press(&self) {
        self.steer().press();
    }

    /// The agent's turn ended (true), or another began. Between turns the page shows no glow or pill.
    pub fn rest(&self, on: bool) {
        if self.steer().resting() != on {
            self.steer().rest(on);
            self.sync_glow();
        }
    }

    pub fn set_recording(&self, on: bool) {
        self.steer().record(on);
        self.sync_glow();
    }

    pub fn taken_over(&self) -> bool {
        self.steer().taken()
    }

    /// The app's own reduced-motion setting, which the page's media query doesn't see.
    pub fn reduce_motion(&self, on: bool) {
        self.steer().reduce_motion(on);
    }

    /// Whether the glow around the page shows, which the app draws outside it.
    pub fn glowing(&self) -> bool {
        self.control_active() && self.steer().glows()
    }

    /// Paints the glow in the app's accent, `0xRRGGBB`.
    pub fn set_accent(&self, rgb: u32) {
        if self.steer().set_accent(rgb) {
            self.sync_glow();
        }
    }

    /// Lights the app's own glow over `pane`, the page with its bar, while the agent's glow is on; `None` puts it out.
    /// Only where [`crate::NATIVE_GLOW`] holds.
    pub fn halo(&self, pane: Option<crate::Rect>) {
        #[cfg(wkwebview)]
        self.glue.halo(pane.filter(|_| !self.parked() && self.glowing()), !self.steer().reduced(), self.steer().accent());
        #[cfg(not(wkwebview))]
        let _ = pane;
    }

    pub(in crate::page) fn sync_glow(&self) {
        self.emit(crate::Event::Glowing);
        if self.control_active() {
            let steer = self.steer();
            self.glow(if steer.holding() {
                Glow::Hold
            } else if steer.shows() {
                Glow::Show
            } else {
                Glow::Off
            });
        }
    }

    pub(in crate::page) fn glow(&self, glow: Glow) {
        self.run(&self.glow_script(glow));
    }

    fn glow_script(&self, glow: Glow) -> String {
        glow_script(glow, self.steer())
    }

    pub(in crate::page) fn remove_pointer(&self) {
        self.run("(() => { const key = Symbol.for('zoes.browser.pointer'); window[key]?.host?.remove(); delete window[key]; })()");
    }

    async fn control_step(&self, args: &Value, commit: bool, reduced: bool) -> Response {
        let script = include_str!("control.js");
        let pointer = include_str!("pointer.js");
        let expression = format!("({script})({args}, {}, ({pointer}), {commit}, {reduced})", cfg!(wkwebview));
        self.eval_control(&expression).await
    }

    // Keep private input out of browser_act, its JSON response and its
    // failure messages. The desktop rechecks the same field at delivery.
    pub async fn private_field(&self, site: &str, field: &str, input: Option<(&str, &str)>) -> Option<String> {
        self.check_control().ok()?;
        let url = Url::parse(&self.url()?).ok()?;
        if url.origin().ascii_serialization() != site
            || self.page_loading()
            || !(url.scheme() == "https" || url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
        {
            return None;
        }
        let script = include_str!("private.js");
        let argument = input.map(|(kind, text)| json!({"type":kind,"text":text}));
        let result = self.eval_control(&format!("({script})({},{},{})", json!(site), json!(field), json!(argument))).await.ok()?;
        if let Some((kind, _)) = input {
            return (result["ok"] == true).then(|| kind.into());
        }
        match result["type"].as_str()? {
            kind @ ("Password" | "One-time code") => Some(kind.into()),
            _ => None,
        }
    }

    async fn eval_control(&self, expression: &str) -> Response {
        #[cfg(wkwebview)]
        let value = self.evaluate_control(expression).await?;
        #[cfg(not(wkwebview))]
        let value = self.command("Runtime.evaluate", json!({"expression":expression,"returnByValue":true})).await?["result"]["value"].take();
        if let Some(message) = value["error"].as_str() {
            return Err(message.chars().take(250).collect());
        }
        if !value.is_object() || value.to_string().len() > 120_000 {
            return Err("Cannot inspect this page".into());
        }
        Ok(value)
    }

    pub async fn browser_command(&self, tool: &str, args: &Value) -> Response {
        self.browser_command_with_motion(tool, args, false).await
    }

    pub async fn browser_command_with_motion(&self, tool: &str, args: &Value, reduced: bool) -> Response {
        self.steer().reduce_motion(reduced);
        self.steer().act(true);
        let _done = Resync(self);
        self.sync_glow();
        self.run_command(tool, args, reduced).await
    }

    async fn run_command(&self, tool: &str, args: &Value, reduced: bool) -> Response {
        if self.steer().taken() {
            return Err(TAKEN.into());
        }
        if tool == "browser_open" {
            if !self.control_visible() {
                return Err("Show the agent's browser tab first".into());
            }
        } else {
            self.check_control()?;
        }
        let steer: &Steer = self.steer();
        if matches!(tool, "browser_open" | "browser_act" | "browser_resize") && steer.unseen() {
            return Err(STEPPED_IN.into());
        }
        match tool {
            "browser_open" => {
                let url = args["url"].as_str().ok_or("Missing URL")?;
                if origin(url).is_none() {
                    return Err("Only HTTP(S) without credentials is supported".into());
                }
                self.navigate(url);
                self.wait_for_page().await
            }
            #[cfg(wkwebview)]
            "browser_resize" => {
                self.remove_pointer();
                self.resize_viewport(args).await
            }
            #[cfg(not(wkwebview))]
            "browser_resize" => {
                self.remove_pointer();
                if args.get("width").is_none() {
                    self.command("Emulation.clearDeviceMetricsOverride", json!({})).await?;
                } else {
                    self.command(
                        "Emulation.setDeviceMetricsOverride",
                        json!({"width":args["width"],"height":args["height"],"deviceScaleFactor":1,"mobile":false}),
                    )
                    .await?;
                }
                Ok(json!({"resized":true}))
            }
            "browser_console" => self.console_messages().await,
            "browser_snapshot" => {
                self.wait_for_user().await?;
                let (acts, stepped_in) = (steer.acts(), steer.unseen());
                let mut value = self.control_step(args, false, reduced).await?;
                steer.see(acts);
                if stepped_in {
                    value["userActed"] = true.into();
                }
                if let Some(why) = steer.blocked() {
                    value["blocked"] = why.into();
                }
                Ok(value)
            }
            "browser_act" => {
                let (acts, moves) = (steer.acts(), steer.moves());
                steer.stepped();
                let mut value = self.control_step(args, false, reduced).await?;
                if let Some(ms @ 1..=250) = value["moveMs"].as_u64() {
                    // Yield to the webview and recorder. A hidden or released tab
                    // must never execute an action that was still in flight.
                    async_io::Timer::after(Duration::from_millis(ms)).await;
                    self.check_control()?;
                    self.still_mine(acts)?;
                    steer.stepped();
                    value = self.control_step(args, true, reduced).await?;
                }
                // These two are still to be sent; anything else has run by now.
                #[cfg(not(wkwebview))]
                if matches!(args["action"].as_str(), Some("click" | "press")) {
                    self.still_mine(acts)?;
                }
                #[cfg(not(wkwebview))]
                if args["action"] == "click" {
                    let x = value["x"].as_f64().ok_or("Missing click position")?;
                    let y = value["y"].as_f64().ok_or("Missing click position")?;
                    let mouse = |event| self.command("Input.dispatchMouseEvent", json!({"type":event,"x":x,"y":y,"button":"left","clickCount":1}));
                    // Sent together, so a request cancelled here can't leave the button held down.
                    let (down, up) = futures::join!(mouse("mousePressed"), mouse("mouseReleased"));
                    down.and(up)?;
                    return self.aftermath(moves, &args["action"]).await;
                }
                #[cfg(not(wkwebview))]
                if args["action"] == "press" {
                    let key = args["key"].as_str().unwrap_or_default();
                    let code = match key {
                        "Enter" => 13,
                        "Tab" => 9,
                        "Escape" => 27,
                        "ArrowUp" => 38,
                        "ArrowDown" => 40,
                        _ => return Err("Unsupported key".into()),
                    };
                    let press = |event, text| {
                        self.command("Input.dispatchKeyEvent", json!({"type":event,"key":key,"code":key,"windowsVirtualKeyCode":code,"text":text}))
                    };
                    let (down, up) = futures::join!(press("keyDown", if key == "Enter" { "\r" } else { "" }), press("keyUp", ""));
                    down.and(up)?;
                }
                if matches!(args["action"].as_str(), Some("click" | "press")) {
                    return self.aftermath(moves, &args["action"]).await;
                }
                Ok(value)
            }
            _ => Err("Unknown browser command".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(steps: &[fn(&Navigation)]) -> Stage {
        let n = Navigation::default();
        steps.iter().for_each(|step| step(&n));
        n.0.get()
    }

    #[test]
    fn only_the_page_asked_for_opens_or_fails() {
        use Navigation as N;
        fn ask(n: &N) {
            n.ask(false)
        }
        fn jump(n: &N) {
            n.ask(true)
        }
        assert_eq!(after(&[ask, N::begin, N::commit]), Stage::Committed);
        assert_eq!(after(&[ask, N::begin, N::fail]), Stage::Failed);
        // The page before it, still loading, is dropped first.
        assert_eq!(after(&[ask, N::fail, N::begin]), Stage::Begun);
        // The page before it moving its own history.
        assert_eq!(after(&[ask, N::moved]), Stage::Asked);
        assert_eq!(after(&[ask, N::begin, N::moved, N::fail]), Stage::Failed);
        // A jump within the page, and one that loaded the page after all.
        assert_eq!(after(&[jump, N::begin, N::moved]), Stage::Committed);
        assert_eq!(after(&[jump, N::commit]), Stage::Committed);
        // Where the page goes next on its own.
        assert_eq!(after(&[ask, N::begin, N::commit, N::begin, N::fail]), Stage::Committed);
        assert_eq!(after(&[ask, N::begin, N::commit, ask]), Stage::Asked);
    }

    #[test]
    fn settling_waits_for_the_engine_to_answer_or_drop_what_it_holds() {
        use futures::{FutureExt, executor::block_on};
        let engine = InFlight::default();
        let long = Duration::from_secs(60);
        block_on(engine.settled(long));
        let (answered, dropped) = (engine.start(), engine.start());
        drop(answered);
        let mut wait = Box::pin(engine.settled(long));
        assert!((&mut wait).now_or_never().is_none());
        drop(dropped);
        block_on(wait);
        // An engine that never answers holds nothing up for good, nor twice.
        let _stuck = engine.start();
        block_on(engine.settled(Duration::ZERO));
        block_on(engine.settled(long));
    }

    #[test]
    fn settling_waits_for_the_page_asked_for_to_open_or_fail() {
        use futures::{FutureExt, executor::block_on};
        let long = Duration::from_secs(60);
        let n = Navigation::default();
        block_on(n.settled(long));
        for end in [Navigation::commit, Navigation::fail] {
            n.ask(false);
            n.begin();
            let mut wait = Box::pin(n.settled(long));
            assert!((&mut wait).now_or_never().is_none());
            end(&n);
            block_on(wait);
        }
        n.ask(false);
        block_on(n.settled(Duration::ZERO));
    }

    #[test]
    fn only_a_new_fragment_of_the_same_page_jumps_within_it() {
        let page = "http://localhost:5173/a?q=1#top";
        assert!(jumps_within(page, "http://localhost:5173/a?q=1#end"));
        assert_eq!(jumps_within(page, page), cfg!(not(wkwebview)));
        for url in ["http://localhost:5173/a?q=1", "http://localhost:5173/a#end", "http://localhost:5173/b?q=1#end"] {
            assert!(!jumps_within(page, url), "{url}");
        }
    }
}
