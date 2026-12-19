//! Native private tabs. WebView2 provides the same in-process DevTools calls as
//! CEF. WKWebView uses its public script, page zoom and snapshot interfaces.
use super::{
    Page,
    control::{Glow, InFlight, Navigation, jumps_within, origin},
    steer::Steer,
};
use futures::{FutureExt, channel::oneshot, select};
use serde_json::Value;
#[cfg(target_os = "windows")]
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};
use wry::{PageLoadEvent, WebView, WebViewBuilder};

type Response = Result<Value, String>;

pub(super) struct Control {
    dedicated: bool,
    pub(super) steer: Steer,
    /// The view, once built, for a window the page asks for to open in.
    view: RefCell<Weak<wry::WebView>>,
    loading: Cell<bool>,
    navigation: Navigation,
    in_flight: InFlight,
    #[cfg(wkwebview)]
    viewport: Cell<Option<(u32, u32)>>,
}

impl Control {
    pub(super) fn new(dedicated: bool) -> Self {
        Self {
            dedicated,
            steer: Steer::default(),
            view: RefCell::default(),
            loading: Cell::new(false),
            navigation: Navigation::default(),
            in_flight: InFlight::default(),
            #[cfg(wkwebview)]
            viewport: Cell::default(),
        }
    }
    pub(super) fn configure<'a>(&self, builder: WebViewBuilder<'a>) -> WebViewBuilder<'a> {
        if !self.dedicated {
            return builder;
        }
        #[cfg(target_os = "windows")]
        let builder = {
            use std::sync::atomic::{AtomicU64, Ordering};
            use wry::WebViewBuilderExtWindows;
            static NEXT: AtomicU64 = AtomicU64::new(0);
            builder.with_profile_name(format!("ZoesAgent-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
        };
        builder.with_initialization_script(include_str!("console.js")).with_initialization_script(include_str!("heard.js"))
    }
    pub(super) fn attach(&self, view: &Rc<WebView>) {
        *self.view.borrow_mut() = Rc::downgrade(view);
    }
    /// Whether a page, or a frame in it, may go to `url`.
    pub(super) fn allows(&self, url: &str) -> bool {
        self.steer.allows(url) || matches!(url, "about:blank" | "about:srcdoc")
    }
    /// Takes the window an agent's page asks for, going there itself. False for any other page.
    pub(super) fn popped(&self, url: &str) -> bool {
        if !self.steer.active() {
            return false;
        }
        if self.steer.allows(url)
            && let Some(view) = self.view.borrow().upgrade()
        {
            self.steer.open(url);
            let _ = view.load_url(url);
        }
        true
    }
    pub(super) fn loaded(&self, event: &PageLoadEvent, url: &str) {
        if self.steer.active() && origin(url).is_some() {
            // Both engines report a page started once it commits, so one that never does ends in the caller's timeout.
            let started = matches!(event, PageLoadEvent::Started);
            self.loading.set(started);
            if started {
                self.steer.arrive(url);
                self.navigation.commit();
            }
        }
    }
    /// The page says its address changed without a load.
    pub(super) fn moved(&self) {
        self.navigation.moved()
    }
    #[cfg(wkwebview)]
    pub(super) fn fit(&self, view: &WebView, mut rect: super::Rect) -> super::Rect {
        let Some((w, h)) = self.viewport.get() else { return rect };
        let zoom = (rect.width / w as f32).min(rect.height / h as f32).clamp(0.1, 1.);
        let _ = view.zoom(zoom.into());
        // AppKit snaps the view to points. Round up so a fractional width
        // cannot drop the page below the requested responsive breakpoint.
        let width = (w as f32 * zoom).ceil().min(rect.width);
        rect.x += (rect.width - width).max(0.) / 2.;
        rect.width = width;
        rect.height = (h as f32 * zoom).ceil().min(rect.height);
        rect
    }
}

async fn receive<T>(rx: oneshot::Receiver<T>) -> Result<T, String> {
    select! {
        result = rx.fuse() => result.map_err(|_| "Browser closed".into()),
        _ = async_io::Timer::after(Duration::from_secs(5)).fuse() => Err("Browser did not answer in time".into())
    }
}

impl Page {
    pub fn start_control(&self, url: &str) -> Result<(), String> {
        if !self.control.dedicated || self.control_active() {
            return Err("Browser control requires a new private tab".into());
        }
        // Older WebView2 runtimes can fall back to the default profile even
        // when Wry requested InPrivate. Never navigate such a tab for an agent.
        #[cfg(target_os = "windows")]
        {
            use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_13;
            use windows::core::{BOOL, Interface};
            use wry::WebViewExtWindows;
            let mut private = BOOL::default();
            let view = self.view.webview().cast::<ICoreWebView2_13>().map_err(|_| "Update WebView2 to use a private browser tab")?;
            // SAFETY: the page owns this WebView2 on the UI thread, and private is a valid output pointer.
            unsafe { view.Profile().and_then(|profile| profile.IsInPrivateModeEnabled(&mut private)) }.map_err(|e| e.to_string())?;
            if !private.as_bool() {
                return Err("WebView2 could not open a private tab".into());
            }
        }
        origin(url).ok_or("Use HTTP(S) without credentials")?;
        self.control.steer.start();
        self.set_downloads(false);
        self.control.loading.set(true);
        self.navigate(url);
        Ok(())
    }

    pub(super) fn navigate(&self, url: &str) {
        let from = self.url();
        self.opening().ask(from.as_ref().is_some_and(|from| jumps_within(from, url)));
        // The page reports a jump once it has made it, but has none to make to where it already is.
        if from.is_some() && from == url::Url::parse(url).ok().map(String::from) {
            self.opening().moved();
        }
        self.go(url);
    }

    pub(super) fn opening(&self) -> &Navigation {
        &self.control.navigation
    }

    pub(super) fn steer(&self) -> &Steer {
        &self.control.steer
    }

    pub(super) fn in_flight(&self) -> &InFlight {
        &self.control.in_flight
    }

    pub fn stop_control(&self) {
        self.remove_pointer();
        self.glow(Glow::Off);
        self.control.steer.stop();
        #[cfg(wkwebview)]
        if self.control.viewport.take().is_some() {
            let _ = self.view.zoom(1.);
            if let Some(rect) = self.placed.get() {
                self.set_bounds(rect)
            }
        }
        #[cfg(target_os = "windows")]
        if let Ok(rx) = self.devtools("Emulation.clearDeviceMetricsOverride", json!({})) {
            drop(rx)
        }
    }

    pub(super) fn control_active(&self) -> bool {
        self.control.steer.active()
    }

    pub(super) fn emit(&self, event: crate::Event) {
        (self.sink)(event)
    }
    pub(super) fn page_loading(&self) -> bool {
        self.control.loading.get()
    }
    pub fn control_visible(&self) -> bool {
        self.control_active() && self.placed.get().is_some() && !self.closed() && !self.steer().taken()
    }

    pub(super) fn check_control(&self) -> Result<(), String> {
        if self.steer().taken() {
            return Err(super::control::TAKEN.into());
        }
        if !self.control_visible() {
            return Err("Show the agent's browser tab first".into());
        }
        if self.page_loading() || !self.url().is_some_and(|s| origin(&s).is_some()) {
            return Err("The requested page isn't ready".into());
        }
        Ok(())
    }

    pub(super) async fn evaluate_control(&self, expression: &str) -> Response {
        self.check_control()?;
        let (tx, rx) = oneshot::channel();
        let tx = std::sync::Mutex::new(Some((tx, self.control.in_flight.start())));
        self.view
            .evaluate_script_with_callback(expression, move |data| {
                if let Ok(mut sender) = tx.lock()
                    && let Some((tx, _settled)) = sender.take()
                {
                    let _ = tx.send(data);
                }
            })
            .map_err(|e| e.to_string())?;
        let raw = receive(rx).await?;
        self.check_control()?;
        if raw.len() > 180_000 {
            return Err("Browser result too large".into());
        }
        serde_json::from_str(&raw).map_err(|_| "Cannot inspect this page".into())
    }

    pub(super) async fn console_messages(&self) -> Response {
        self.evaluate_control("({messages: window.__zoesBrowserConsole || []})").await
    }

    #[cfg(target_os = "windows")]
    fn devtools(&self, method: &str, params: Value) -> Result<oneshot::Receiver<Response>, String> {
        use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
        use windows::core::HSTRING;
        use wry::WebViewExtWindows;
        let (tx, rx) = oneshot::channel();
        let settled = self.control.in_flight.start();
        let callback = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, raw| {
            drop(settled);
            let result = if let Err(e) = status {
                Err(e.to_string())
            } else if raw.len() > 24 << 20 {
                Err("Browser result too large".into())
            } else {
                serde_json::from_str(&raw).map_err(|_| "Invalid WebView2 reply".to_string())
            };
            let _ = tx.send(result);
            Ok(())
        }));
        // SAFETY: called on the WebView's UI thread. WebView2 retains the completion handler.
        unsafe { self.view.webview().CallDevToolsProtocolMethod(&HSTRING::from(method), &HSTRING::from(params.to_string()), &callback) }
            .map_err(|e| e.to_string())?;
        Ok(rx)
    }

    #[cfg(target_os = "windows")]
    pub(super) async fn command(&self, method: &str, params: Value) -> Response {
        self.check_control()?;
        let result = receive(self.devtools(method, params)?).await?;
        self.check_control()?;
        result
    }

    #[cfg(wkwebview)]
    pub(super) async fn resize_viewport(&self, args: &Value) -> Response {
        let viewport = args["width"].as_u64().zip(args["height"].as_u64()).map(|(w, h)| (w as u32, h as u32));
        self.control.viewport.set(viewport);
        if viewport.is_none() {
            self.view.zoom(1.).map_err(|e| e.to_string())?
        }
        if let Some(rect) = self.placed.get() {
            self.set_bounds(rect)
        }
        self.evaluate_control("({resized:true,width:innerWidth,height:innerHeight})").await
    }

    #[cfg(wkwebview)]
    pub(in crate::page) async fn viewport_image(&self, video: bool) -> Result<String, String> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        use image::{ImageFormat, imageops::FilterType};
        self.check_control()?;
        let (tx, rx) = oneshot::channel();
        self.snapshot(move |frame| {
            let _ = tx.send(frame);
        });
        let bytes = receive(rx).await?.ok_or("WebKit could not capture the viewport")?;
        self.check_control()?;
        let viewport = self.control.viewport.get();
        let (tx, rx) = oneshot::channel();
        std::thread::spawn(move || {
            let result = (|| -> image::ImageResult<_> {
                let mut frame = image::load_from_memory_with_format(&bytes, ImageFormat::Tiff)?;
                if let Some((w, h)) = viewport {
                    frame = frame.resize_exact(w, h, FilterType::Triangle)
                }
                let mut out = std::io::Cursor::new(Vec::new());
                if video {
                    frame.to_rgb8().write_to(&mut out, ImageFormat::Jpeg)?
                } else {
                    frame.write_to(&mut out, ImageFormat::Png)?
                }
                Ok(STANDARD.encode(out.into_inner()))
            })();
            let _ = tx.send(result.map_err(|e| e.to_string()));
        });
        let result = receive(rx).await?;
        self.check_control()?;
        result
    }
}
