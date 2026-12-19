//! The design surface on WKWebView.
//!
//! One page instance is one WKWebView in a non-persistent data store, built for one document, mode and token. Changing
//! the document or the mode builds a new one, so nothing of the old page (its scripts, scroll or token) carries over.
//! The page is sized to the device's viewport and scaled by the page zoom, so its CSS viewport is the device's.

use super::Zoom;
use super::bridge::{Bridge, Report, new_token};
use super::geometry::{Layout, Stage};
use super::measure::{self, Measure, Origin};
use super::policy::{self, BLOCK_NETWORK_RULES, SCHEME, shown};
use super::script;
use super::{Binding, Blocked, Bounds, Capture, CaptureError, CaptureRequest, Device, Event, Mode, Unsupported, Viewport, pointer};
use crate::page::{Frame, snapshot_view, snapshot_wide};
use crate::{Parent, Rect};
use block2::RcBlock;
use futures::{FutureExt, channel::oneshot, select};
use objc2::MainThreadMarker;
use objc2_foundation::{NSError, NSPoint, NSRect, NSSize, NSString};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use wry::http::Response;
use wry::{NewWindowResponse, PermissionResponse, WebView, WebViewBuilder, WebViewExtMacOS};

/// Where a page nobody looks at waits, off the window.
const PARKED: f32 = -20_000.;

/// The page instance: a WKWebView in a clipping frame, and what it was built for.
struct Live {
    view: Rc<WebView>,
    frame: Frame,
    mode: Mode,
}

impl Live {
    fn new(parent: &Parent, binding: Binding, html: &[u8], mode: Mode, viewport: Viewport, probe: bool, sink: Rc<dyn Fn(Event)>) -> wry::Result<Self> {
        let token = new_token();
        let document = policy::document_url(&token);
        let script = format!("({})({},{})", script::surface(probe), json(&token), json(if mode == Mode::Select { "select" } else { "preview" }));
        let bridge = Bridge::new(token, binding, mode);
        let html: Arc<[u8]> = html.into();
        let [heard, steered, opened, saved] = [(); 4].map(|_| sink.clone());
        let served_document = document.clone();
        let allowed_document = document.clone();
        let builder = WebViewBuilder::new()
            .with_incognito(true)
            .with_background_color((255, 255, 255, 255))
            .with_devtools(false)
            .with_initialization_script(script)
            .with_custom_protocol(SCHEME.into(), move |_, request| {
                let served = policy::serve(&request.uri().to_string(), &served_document, &html, mode);
                let mut response = Response::builder().status(served.status);
                for (name, value) in served.headers {
                    response = response.header(name, value);
                }
                response.body(Cow::Owned(served.body)).unwrap_or_else(|_| Response::new(Cow::Borrowed(&[][..])))
            })
            .with_ipc_handler(move |request| {
                heard(match bridge.accept(request.body()) {
                    Ok(Report::Ready(laid)) => Event::Ready(laid),
                    Ok(Report::Picked(pick)) => Event::Picked(pick),
                    Ok(Report::Ended) => Event::PickEnded,
                    Err(reject) => Event::Rejected(reject),
                })
            })
            .with_navigation_handler(move |url| {
                let allowed = policy::allows_navigation(&allowed_document, &url);
                if !allowed {
                    steered(Event::Blocked(Blocked::Navigation(shown(&url))));
                }
                allowed
            })
            .with_new_window_req_handler(move |url, _| {
                opened(Event::Blocked(Blocked::Window(shown(&url))));
                NewWindowResponse::Deny
            })
            .with_download_started_handler(move |_, _| {
                saved(Event::Blocked(Blocked::Download));
                false
            })
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_back_forward_navigation_gestures(false);
        let frame = Frame::new(parent, Rect { x: PARKED, y: PARKED, width: viewport.width as f32, height: viewport.height as f32 })?;
        frame.round_bottom(0.);
        let view = Rc::new(builder.build_as_child(&frame)?);
        seal_then_load(&view, document, sink);
        Ok(Self { view, frame, mode })
    }

    /// Puts the page over `rect` in the parent window, showing `layout`'s part of its frame.
    fn show(&self, rect: Rect, layout: &Layout) {
        let visible = layout.visible;
        self.frame.place(Rect { x: rect.x + visible.x, y: rect.y + visible.y, width: visible.width, height: visible.height });
        let page = self.view.webview();
        // The container isn't flipped: the frame's top edge is `offset.1` below the container's top.
        let y = visible.height - layout.offset.1 - layout.frame.1;
        page.setFrame(NSRect::new(NSPoint::new(layout.offset.0.into(), y.into()), NSSize::new(layout.frame.0.into(), layout.frame.1.into())));
        let _ = self.view.zoom(f64::from(layout.placement.scale));
        self.frame.set_visible(true);
    }

    fn run(&self, js: &str) {
        let _ = self.view.evaluate_script(js);
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.frame.give_keys();
    }
}

fn json(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into())
}

/// Installs the rule list that refuses every network and file load, and only then starts the document, so nothing
/// it asks for first slips past. The rules back up the policy header rather than replace it.
fn seal_then_load(view: &Rc<WebView>, document: String, sink: Rc<dyn Fn(Event)>) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mtm = MainThreadMarker::new().expect("WebKit runs on the main thread");
    // SAFETY: all WebKit calls, including the completion handler, run on the main thread.
    let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(mtm) }) else { return sink(Event::Failed) };
    let id = NSString::from_str(&format!("zoes-design-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let rules = NSString::from_str(BLOCK_NETWORK_RULES);
    let (view, compiled, key) = (Rc::downgrade(view), store.clone(), id.clone());
    let done = RcBlock::new(move |list: *mut WKContentRuleList, _: *mut NSError| {
        // SAFETY: WebKit keeps the list alive for this callback; the view's controller retains it on its own.
        unsafe {
            compiled.removeContentRuleListForIdentifier_completionHandler(Some(&key), Some(&RcBlock::new(|_: *mut NSError| {})));
            let Some(view) = view.upgrade() else { return };
            let Some(list) = list.as_ref() else { return sink(Event::Failed) };
            view.manager().addContentRuleList(list);
        }
        let _ = view.upgrade().map(|view| view.load_url(&document));
    });
    // SAFETY: non-null strings and block; WebKit copies the block for the asynchronous completion.
    unsafe { store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(Some(&id), Some(&rules), Some(&done)) };
}

/// A restricted page for one design, drawn over the parent window. Build it, [`load`](Self::load) a document, and
/// [`place`](Self::place) it each time its pane moves. It lives on the main thread.
pub struct DesignSurface {
    parent: Parent,
    stage: Cell<Stage>,
    placed: Cell<Option<(Rect, (f32, f32))>>,
    live: RefCell<Option<Live>>,
    sink: Rc<dyn Fn(Event)>,
    probe: bool,
}

impl DesignSurface {
    /// `sink` runs on the main thread, from inside WebKit's callbacks.
    pub fn new(parent: &Parent, sink: impl Fn(Event) + 'static) -> Result<Self, Unsupported> {
        Ok(Self { parent: *parent, stage: Cell::default(), placed: Cell::default(), live: RefCell::default(), sink: Rc::new(sink), probe: false })
    }

    /// Pages loaded after this carry the harness's probe, for the example to read the pointer back. The app never asks.
    #[doc(hidden)]
    pub fn with_state_probe(mut self) -> Self {
        self.probe = true;
        self
    }

    /// Shows `html` for `binding` in `mode`, in a new page instance in place of any before. Wait for [`Event::Ready`]
    /// before sending the page a pointer.
    pub fn load(&self, binding: Binding, html: &[u8], mode: Mode) {
        let viewport = self.stage.get().viewport();
        match Live::new(&self.parent, binding, html, mode, viewport, self.probe, self.sink.clone()) {
            Ok(live) => {
                *self.live.borrow_mut() = Some(live);
                self.apply();
            }
            Err(_) => (self.sink)(Event::Failed),
        }
    }

    pub fn mode(&self) -> Option<Mode> {
        self.live.borrow().as_ref().map(|live| live.mode)
    }

    /// Fits the page in `rect`, a pane's stage in the parent window's logical pixels, `scroll` being how far the pane
    /// has scrolled a frame larger than it. Returns where the frame lies, so what the app draws over the page agrees.
    pub fn place(&self, rect: Rect, scroll: (f32, f32)) -> Option<Layout> {
        self.placed.set(Some((rect, scroll)));
        self.apply()
    }

    /// Takes the page off the window, keeping its state.
    pub fn park(&self) {
        self.placed.set(None);
        if let Some(live) = &*self.live.borrow() {
            live.frame.give_keys();
            live.frame.set_visible(false);
        }
    }

    /// A new device is fitted, as on opening. Its viewport reaches the page as a resize.
    pub fn set_device(&self, device: Device) -> Option<Layout> {
        self.change(|stage, _| stage.set_device(device))
    }

    pub fn zoom_in(&self) -> Option<Layout> {
        self.change(|stage, available| stage.zoom_in(available))
    }

    pub fn zoom_out(&self) -> Option<Layout> {
        self.change(|stage, available| stage.zoom_out(available))
    }

    pub fn reset_zoom(&self) -> Option<Layout> {
        self.change(|stage, _| stage.reset())
    }

    /// Restores a zoom the user had, e.g. on returning to a tab.
    pub fn set_zoom(&self, zoom: Zoom) -> Option<Layout> {
        self.change(|stage, _| stage.zoom = zoom)
    }

    /// Moves the named pointer to `target`, in viewport pixels, and outlines it. Nothing is drawn if the page isn't
    /// loaded; the pointer has no effect on the page's own state.
    pub fn pointer_to(&self, name: &str, target: Bounds, reduced_motion: bool) {
        if let (Some(js), Some(live)) = (pointer::move_to(name, target, reduced_motion), &*self.live.borrow()) {
            live.run(&js);
        }
    }

    pub fn clear_pointer(&self) {
        if let Some(live) = &*self.live.borrow() {
            live.run(pointer::CLEAR);
        }
    }

    /// What each selector matches in the page, as an element's box in viewport pixels, the way the pointer is placed.
    /// The page isn't changed; what it answers is checked before it is taken.
    pub async fn measure(&self, selectors: &[String], timeout: std::time::Duration) -> Result<Vec<Measure>, CaptureError> {
        let view = self.live.borrow().as_ref().map(|live| live.view.clone()).ok_or_else(|| CaptureError::Failed("no page is loaded".into()))?;
        measured(&view, selectors, Origin::Viewport, Instant::now() + timeout).await
    }

    /// What the page shows now, as the viewport's size in pixels, with no pointer or picker drawn over it. A page that
    /// is not placed on the window may give no picture, which is an error rather than a blank.
    pub async fn snapshot(&self, timeout: std::time::Duration) -> Result<Capture, CaptureError> {
        self.shoot(timeout, false).await
    }

    /// As [`snapshot`](Self::snapshot) but with the overlays left on, to show a test that they would otherwise appear.
    #[doc(hidden)]
    pub async fn snapshot_with_overlays(&self, timeout: std::time::Duration) -> Result<Capture, CaptureError> {
        self.shoot(timeout, true).await
    }

    async fn shoot(&self, timeout: std::time::Duration, overlays: bool) -> Result<Capture, CaptureError> {
        let deadline = Instant::now() + timeout;
        let viewport = self.stage.get().viewport();
        let view = self.live.borrow().as_ref().map(|live| live.view.clone()).ok_or_else(|| CaptureError::Failed("no page is loaded".into()))?;
        if !overlays {
            let _ = view.evaluate_script(pointer::SUSPEND);
        }
        let (shot, taken) = oneshot::channel();
        snapshot_wide(&view, f64::from(viewport.width), move |tiff| {
            let _ = shot.send(tiff);
        });
        let tiff = within(taken, deadline).await;
        if !overlays {
            let _ = view.evaluate_script(pointer::RESUME);
        }
        png(&tiff?.ok_or_else(|| CaptureError::Failed("the engine returned no picture".into()))?, viewport, Vec::new())
    }

    /// Runs `js` in the page; what it evaluates to arrives as JSON text. For tests of the surface's isolation: the
    /// app never asks a page anything.
    #[doc(hidden)]
    pub fn probe(&self, js: &str) -> std::sync::mpsc::Receiver<String> {
        let (tx, rx) = std::sync::mpsc::channel();
        if let Some(live) = &*self.live.borrow() {
            let _ = live.view.evaluate_script_with_callback(js, move |result| {
                let _ = tx.send(result);
            });
        }
        rx
    }

    fn change(&self, edit: impl FnOnce(&mut Stage, (f32, f32))) -> Option<Layout> {
        let mut stage = self.stage.get();
        let available = self.placed.get().map_or((f32::INFINITY, f32::INFINITY), |(rect, _)| (rect.width, rect.height));
        edit(&mut stage, available);
        self.stage.set(stage);
        self.apply()
    }

    fn apply(&self) -> Option<Layout> {
        let (rect, scroll) = self.placed.get()?;
        let layout = Layout::new(&self.stage.get(), (rect.width, rect.height), scroll);
        self.live.borrow().as_ref()?.show(rect, &layout);
        Some(layout)
    }
}

/// Renders one revision at one viewport to a PNG with nothing of the editor over it, for a thumbnail or for an agent
/// to look at. It uses a page of its own, off the window, so the pane is untouched, and goes quiet when done. Awaited
/// on the main thread. Bound how many run at once; each is a page.
pub async fn capture(parent: &Parent, binding: Binding, html: &[u8], request: CaptureRequest) -> Result<Capture, CaptureError> {
    let deadline = Instant::now() + request.timeout;
    let (ready, laid) = oneshot::channel();
    let ready = RefCell::new(Some(ready));
    let sink = move |event: Event| {
        let outcome = match event {
            Event::Ready(_) => Ok(()),
            Event::Failed => Err(CaptureError::Failed("the page did not start".into())),
            _ => return,
        };
        if let Some(ready) = ready.take() {
            let _ = ready.send(outcome);
        }
    };
    let live = Live::new(parent, binding, html, request.mode, request.viewport, false, Rc::new(sink)).map_err(|e| CaptureError::Failed(e.to_string()))?;
    let rect = Rect { x: PARKED, y: PARKED, width: request.viewport.width as f32, height: request.viewport.height as f32 };
    live.show(rect, &Layout::full(request.viewport));
    within(laid, deadline).await??;
    let measures = if request.targets.is_empty() { Vec::new() } else { measured(&live.view, &request.targets, Origin::Page, deadline).await? };
    match &request.pointer {
        Some(at) => {
            let found = measured(&live.view, std::slice::from_ref(&at.selector), Origin::Viewport, deadline).await?;
            if let Some(js) = found.first().and_then(|m| measure::aim(m, request.viewport)).and_then(|b| pointer::move_to(&at.name, b, true)) {
                live.run(&js);
            }
        }
        None => live.run(pointer::SUSPEND),
    }
    let (shot, taken) = oneshot::channel();
    snapshot_view(&live.view, move |tiff| {
        let _ = shot.send(tiff);
    });
    let tiff = within(taken, deadline).await?.ok_or_else(|| CaptureError::Failed("the engine returned no picture".into()))?;
    drop(live);
    png(&tiff, request.viewport, measures)
}

async fn measured(view: &WebView, selectors: &[String], from: Origin, deadline: Instant) -> Result<Vec<Measure>, CaptureError> {
    let (tx, rx) = oneshot::channel();
    let tx = std::sync::Mutex::new(Some(tx));
    view.evaluate_script_with_callback(&measure::call(selectors, from), move |answer| {
        if let Some(tx) = tx.lock().ok().and_then(|mut tx| tx.take()) {
            let _ = tx.send(answer);
        }
    })
    .map_err(|e| CaptureError::Failed(e.to_string()))?;
    Ok(measure::parse(&within(rx, deadline).await?, selectors.len()))
}

async fn within<T>(rx: oneshot::Receiver<T>, deadline: Instant) -> Result<T, CaptureError> {
    select! {
        result = rx.fuse() => result.map_err(|_| CaptureError::Failed("the page closed".into())),
        _ = async_io::Timer::at(deadline).fuse() => Err(CaptureError::Timeout),
    }
}

/// The picture at the viewport's size in pixels whatever the display's density, so a capture doesn't depend on the screen it was taken on.
fn png(tiff: &[u8], viewport: Viewport, measures: Vec<Measure>) -> Result<Capture, CaptureError> {
    use image::{ImageFormat, imageops::FilterType};
    let failed = |e: image::ImageError| CaptureError::Failed(e.to_string());
    let mut picture = image::load_from_memory_with_format(tiff, ImageFormat::Tiff).map_err(failed)?;
    if (picture.width(), picture.height()) != (viewport.width, viewport.height) {
        picture = picture.resize_exact(viewport.width, viewport.height, FilterType::Triangle);
    }
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, ImageFormat::Png).map_err(failed)?;
    Ok(Capture { png: png.into_inner(), width: viewport.width, height: viewport.height, measures })
}
