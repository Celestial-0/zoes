#[cfg(webview)]
use std::cell::{Cell, RefCell};
#[cfg(webview)]
use std::rc::Rc;
#[cfg(target_os = "windows")]
use wry::dpi::{LogicalPosition, LogicalSize};
#[cfg(not(target_os = "linux"))]
use wry::raw_window_handle::HasWindowHandle;
#[cfg(webview)]
use wry::{NewWindowResponse, PageLoadEvent, WebView, WebViewBuilder};

#[cfg(chromium)]
mod chromium;
#[cfg(any(chromium, webview))]
mod control;
#[cfg(all(target_os = "linux", not(feature = "cef")))]
mod linux;
#[cfg(wkwebview)]
mod macos;
#[cfg(wkwebview)]
pub(crate) use macos::{Frame, snapshot as snapshot_view, snapshot_wide};
#[cfg(webview)]
mod native_control;
#[cfg(any(chromium, webview))]
mod steer;

#[cfg(all(chromium, target_os = "linux"))]
pub use chromium::Parent;
#[cfg(chromium)]
pub use chromium::{Gpu, Page, Texture, pump, set_gpu, set_profile, set_reach, set_waker, subprocess};
#[cfg(all(target_os = "linux", not(feature = "cef")))]
pub use linux::{Page, Parent};

/// A rect in the parent window, in logical pixels from its top left.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug)]
pub enum Event {
    Started(String),
    Finished(String),
    Title(String),
    /// The page moved its own history, which fires no load; read the URL back with [`Page::url`].
    Moved,
    /// A link or script asked for a window of its own.
    Open(String),
    #[cfg(wkwebview)]
    FilterFailed,
    #[cfg(wkwebview)]
    Forward {
        request: crate::Request,
        navigation: u64,
    },
    /// A link to a scheme another app handles.
    External(String),
    Pressed,
    /// The agent's glow came on or went out; [`Page::glowing`] says which.
    Glowing,
    /// Esc in a native page holding the keys, which the app's own views never see. The page gets it too.
    Escape,
    /// The picker's click on an element; see [`Page::set_picking`].
    Picked(crate::Element),
    /// Esc in the page turned the picker off.
    PickEnded,
    /// Any other message the page's script posted to `window.ipc`; any page may post one, so the tab decides what it trusts.
    Posted(String),
    /// A page the app draws ([`crate::OFFSCREEN`]) has a new frame for [`Page::take_frame`].
    Painted,
    /// A script's dialog, which the page waits on; `Some` answers OK, with what was typed into a `prompt`.
    Dialog {
        kind: crate::Dialog,
        message: String,
        reply: crate::Reply<String>,
    },
    /// The page took back any dialog it was waiting on, as it navigated away.
    DialogGone,
    /// A file input or a save asks for paths.
    Files {
        pick: crate::Files,
        reply: crate::Reply<Vec<std::path::PathBuf>>,
    },
    /// `origin` asks for the camera, the microphone, or both.
    Media {
        origin: String,
        camera: bool,
        microphone: bool,
        reply: crate::Reply<()>,
    },
    /// A right-click on the page, for the app's menu.
    Menu(crate::Menu),
    Download(crate::Download),
    /// What the user copied or cut in a page that keeps a clipboard of its own, for the app's.
    Copied(String),
}

/// Edits WKWebView takes only as responder actions: without an Edit menu, ⌘C in the page copies nothing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Edit {
    Copy,
    Cut,
    Paste,
    SelectAll,
    Undo,
    Redo,
}

#[cfg(webview)]
/// Hidden alone, a WKWebView still takes every drag that crosses its last rect, so a parked page also moves out of the window.
const PARKED: f32 = -20_000.;

#[cfg(webview)]
/// Run in the main frame, where wry defines `window.ipc`.
const MOVED: &str = "(() => {
    const moved = () => window.ipc.postMessage('moved');
    for (const name of ['pushState', 'replaceState']) {
        const original = history[name];
        history[name] = function (...args) {
            const result = original.apply(this, args);
            moved();
            return result;
        };
    }
    addEventListener('popstate', moved);
    addEventListener('hashchange', moved);
})();";

#[cfg(any(test, not(target_os = "linux"), feature = "cef"))]
const SCHEMES: [&str; 7] = ["http:", "https:", "about:", "data:", "blob:", "file:", "javascript:"];

#[cfg(webview)]
/// A WKWebView laid over the parent window's view, parked until placed.
pub struct Page {
    view: Rc<WebView>,
    control: Rc<native_control::Control>,
    placed: Cell<Option<Rect>>,
    /// What the picker script was last told, sent again to each new document.
    picking: Cell<bool>,
    marks: RefCell<Vec<(usize, String)>>,
    /// Whether the page may save downloads; see [`Page::set_downloads`].
    downloads: Rc<Cell<bool>>,
    #[cfg(target_os = "macos")]
    glue: macos::Glue,
    #[cfg(wkwebview)]
    routes: Option<Rc<RefCell<crate::forward::Routes>>>,
    sink: Rc<dyn Fn(Event)>,
}

/// A window handle that outlives the borrow, since building a page polls the app's queued tasks and nothing may hold the app then.
#[cfg(not(target_os = "linux"))]
#[derive(Clone, Copy)]
pub struct Parent(wry::raw_window_handle::RawWindowHandle);

#[cfg(not(target_os = "linux"))]
impl Parent {
    pub fn of(window: &impl HasWindowHandle) -> Option<Self> {
        window.window_handle().ok().map(|h| Self(h.as_raw()))
    }
}

#[cfg(not(target_os = "linux"))]
impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<wry::raw_window_handle::WindowHandle<'_>, wry::raw_window_handle::HandleError> {
        // SAFETY: a `Parent` is taken from a window and opens pages on the main thread, and only while the app state the window owns is still alive.
        Ok(unsafe { wry::raw_window_handle::WindowHandle::borrow_raw(self.0) })
    }
}

#[cfg(webview)]
impl Page {
    /// `sink` runs on the main thread, including from inside WebKit's callbacks.
    pub fn new(url: &str, parent: &impl HasWindowHandle, reach: Option<&crate::Reach>, private: bool, sink: impl Fn(Event) + 'static) -> wry::Result<Self> {
        #[cfg(not(wkwebview))]
        if reach.is_some() {
            return Err(wry::Error::Io(std::io::Error::new(std::io::ErrorKind::Unsupported, "pages here can't reach another machine's localhost")));
        }
        let sink = Rc::new(sink);
        let [ipc, loads, titles, opens, links] = [(); 5].map(|_| sink.clone());
        let parked = Rect { x: PARKED, y: PARKED, width: 800., height: 600. };
        #[cfg(wkwebview)]
        let routes = reach.map(|_| Rc::new(RefCell::new(crate::forward::Routes::default())));
        #[cfg(wkwebview)]
        let [loaded, opened, navigation] = [(); 3].map(|_| routes.clone());
        let downloads = Rc::new(Cell::new(true));
        let saves = downloads.clone();
        let control = Rc::new(native_control::Control::new(private && reach.is_none() && url == "about:blank"));
        let nav_control = control.clone();
        let [load_control, move_control, open_control] = [(); 3].map(|_| control.clone());
        let builder = WebViewBuilder::new()
            .with_initialization_script(MOVED)
            .with_initialization_script(crate::pick::SCRIPT)
            .with_ipc_handler(move |request| match request.body().as_str() {
                "moved" => {
                    move_control.moved();
                    ipc(Event::Moved)
                }
                "heard" => {
                    let was = move_control.steer.glows();
                    move_control.steer.heard();
                    if move_control.steer.glows() != was {
                        ipc(Event::Glowing);
                    }
                }
                body => ipc(crate::pick::event(body).unwrap_or_else(|| Event::Posted(body.to_string()))),
            })
            .with_on_page_load_handler(move |event, url| {
                load_control.loaded(&event, &url);
                #[cfg(wkwebview)]
                let url = match (&loaded, &event) {
                    (Some(r), PageLoadEvent::Started) => r.borrow_mut().commit(url),
                    (Some(r), _) => r.borrow().display(url),
                    _ => url,
                };
                loads(match event {
                    PageLoadEvent::Started => Event::Started(url),
                    PageLoadEvent::Finished => Event::Finished(url),
                })
            })
            .with_document_title_changed_handler(move |title| titles(Event::Title(title)))
            .with_new_window_req_handler(move |url, _| {
                #[cfg(wkwebview)]
                let url = if let Some(r) = &opened {
                    let Some(allowed) = r.borrow().popup(url) else { return NewWindowResponse::Deny };
                    allowed
                } else {
                    url
                };
                if open_control.popped(&url) {
                    return NewWindowResponse::Deny;
                }
                opens(if opens_here(&url) { Event::Open(url) } else { Event::External(url) });
                NewWindowResponse::Deny
            })
            .with_navigation_handler(move |url| {
                if !nav_control.allows(&url) {
                    return false;
                }
                #[cfg(wkwebview)]
                if navigation.as_ref().is_some_and(|r| !r.borrow().allows(&url)) {
                    return false;
                }
                let here = opens_here(&url);
                if !here {
                    links(Event::External(url));
                }
                here
            })
            .with_download_started_handler(move |_, _| saves.get())
            .with_incognito(private || reach.is_some())
            .with_back_forward_navigation_gestures(true)
            .with_devtools(true);
        let builder = control.configure(builder);
        #[cfg(target_os = "macos")]
        {
            let frame = macos::Frame::new(parent, parked)?;
            let builder = if reach.is_some() { builder } else { builder.with_url(url) };
            let view = builder.with_user_agent(macos::user_agent()).build_as_child(&frame)?;
            frame.fill(&view);
            let view = Rc::new(view);
            control.attach(&view);
            let page = Self {
                view,
                control,
                routes,
                sink: sink.clone(),
                placed: Cell::new(None),
                picking: Cell::new(false),
                marks: RefCell::default(),
                downloads,
                glue: macos::Glue::new(
                    frame,
                    {
                        let sink = sink.clone();
                        move || sink(Event::Pressed)
                    },
                    move || sink(Event::Escape),
                ),
            };
            if reach.is_some() {
                page.load(url);
            }
            Ok(page)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let view = builder.with_url(url).with_bounds(bounds(parked)).with_visible(false).build_as_child(parent)?;
            let view = Rc::new(view);
            control.attach(&view);
            Ok(Self { control, view, sink, placed: Cell::new(None), picking: Cell::new(false), marks: RefCell::default(), downloads })
        }
    }

    /// Shows the page over `rect`. True if it was parked, and so doesn't hold the keys.
    pub fn place(&self, rect: Rect) -> bool {
        let was = self.placed.replace(Some(rect));
        if was != Some(rect) && !self.closed() {
            self.set_bounds(rect);
        }
        if was.is_none() {
            self.set_visible(true);
        }
        was.is_none()
    }

    /// Whether the page is off screen, with nothing to picture.
    pub fn parked(&self) -> bool {
        self.placed.get().is_none()
    }

    pub fn park(&self) {
        let Some(rect) = self.placed.take() else { return };
        self.give_keys();
        #[cfg(target_os = "macos")]
        self.glue.parked();
        self.set_visible(false);
        if !self.closed() {
            // At its own size, so the page doesn't lay out again for a viewport nobody sees.
            self.set_bounds(Rect { x: PARKED, y: PARKED, ..rect });
        }
    }

    fn set_bounds(&self, rect: Rect) {
        #[cfg(target_os = "macos")]
        self.glue.frame.place(self.control.fit(&self.view, rect));
        #[cfg(not(target_os = "macos"))]
        let _ = self.view.set_bounds(bounds(rect));
    }

    fn set_visible(&self, visible: bool) {
        #[cfg(target_os = "macos")]
        self.glue.frame.set_visible(visible);
        #[cfg(not(target_os = "macos"))]
        let _ = self.view.set_visible(visible);
    }

    /// Calls `done` with a TIFF of what the page shows, or `None` if it can't be taken.
    pub fn snapshot(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        #[cfg(target_os = "macos")]
        macos::snapshot(&self.view, done);
        #[cfg(not(target_os = "macos"))]
        done(None);
    }

    /// Goes where the user asked.
    pub fn load(&self, url: &str) {
        self.control.steer.touch();
        self.go(url);
    }

    fn go(&self, url: &str) {
        self.control.steer.open(url);
        #[cfg(wkwebview)]
        if let Some(routes) = &self.routes {
            use wry::WebViewExtMacOS;
            // Cancel any provisional navigation before waiting for the forward
            // or rules. A late commit from it would invalidate this new request.
            // SAFETY: the page and its WKWebView are confined to the main thread.
            unsafe { self.view.webview().stopLoading() };
            let request = routes.borrow_mut().begin(url);
            if let Some(request) = request {
                (self.sink)(Event::Forward { request, navigation: self.navigation() });
            } else {
                macos::filter::load(&self.view, routes, url.to_string(), self.sink.clone());
            }
            return;
        }
        let _ = self.view.load_url(url);
    }

    #[cfg(wkwebview)]
    pub fn navigation(&self) -> u64 {
        self.routes.as_ref().map_or(0, |r| r.borrow().navigation)
    }

    #[cfg(wkwebview)]
    pub fn load_forward(&self, forward: crate::Forward) {
        if let Some(routes) = &self.routes {
            let url = routes.borrow_mut().install(forward);
            macos::filter::load(&self.view, routes, url.into(), self.sink.clone());
        }
    }

    #[cfg(wkwebview)]
    pub fn preview_expired(&self) -> bool {
        self.routes.as_ref().is_some_and(|r| r.borrow().expired())
    }

    #[cfg(wkwebview)]
    pub fn replace_for(&self, url: &str) -> bool {
        self.routes.as_ref().is_some_and(|r| r.borrow().replace_for(url))
    }

    #[cfg(wkwebview)]
    pub fn preview_retry_url(&self) -> Option<String> {
        self.routes.as_ref().and_then(|r| r.borrow().retry())
    }

    /// Rounds the page's bottom corners by `radius` points; [`PAGE_RADIUS`](crate::PAGE_RADIUS) unless it sits in a card of another radius.
    #[cfg(wkwebview)]
    pub fn round_bottom(&self, radius: f32) {
        self.glue.frame.round_bottom(radius.into());
    }

    pub fn reload(&self) {
        self.control.steer.touch();
        let _ = self.view.reload();
    }

    pub fn back(&self) {
        self.control.steer.touch();
        let _ = self.view.go_back();
    }

    pub fn forward(&self) {
        self.control.steer.touch();
        let _ = self.view.go_forward();
    }

    pub fn can_go_back(&self) -> bool {
        self.view.can_go_back().unwrap_or(false)
    }

    pub fn can_go_forward(&self) -> bool {
        self.view.can_go_forward().unwrap_or(false)
    }

    pub fn url(&self) -> Option<String> {
        // Wry unwraps WKWebView.URL, which is nil until the first navigation commits.
        #[cfg(wkwebview)]
        if self.routes.as_ref().is_some_and(|r| !r.borrow().has_document()) {
            return None;
        }
        let url = self.view.url().ok()?;
        #[cfg(wkwebview)]
        if let Some(routes) = &self.routes {
            return Some(routes.borrow_mut().moved(url));
        }
        Some(url)
    }

    pub fn take_keys(&self) {
        if self.placed.get().is_some() && !self.closed() {
            let _ = self.view.focus();
        }
    }

    pub fn give_keys(&self) {
        if self.holds_keys() {
            #[cfg(target_os = "macos")]
            self.glue.give_keys();
            #[cfg(not(target_os = "macos"))]
            let _ = self.view.focus_parent();
        }
    }

    /// Whether the page, or a view inside it, is first responder.
    fn holds_keys(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.glue.holds_keys();
        #[cfg(not(target_os = "macos"))]
        false
    }

    pub fn edit(&self, edit: Edit) {
        #[cfg(target_os = "macos")]
        if self.holds_keys() {
            macos::edit(edit);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = edit;
    }

    /// While off, a download the page starts is refused rather than saved.
    pub fn set_downloads(&self, on: bool) {
        self.downloads.set(on);
    }

    /// While on, a click on the page picks the element under it, posted as [`Event::Picked`], instead of pressing it.
    pub fn set_picking(&self, on: bool) {
        if self.picking.replace(on) != on {
            self.run(&format!("window.__zoesPick?.set({on})"));
        }
    }

    /// Badges each element a selector finds with its number, in place of the last badges. Cheap when unchanged, so
    /// it can run on every frame.
    pub fn set_marks(&self, marks: &[(usize, String)]) {
        if *self.marks.borrow() != marks {
            *self.marks.borrow_mut() = marks.to_vec();
            self.run(&format!("window.__zoesPick?.marks({})", marks_json(marks)));
        }
    }

    /// A new document starts with the picker off and no badges; call once it loads.
    pub fn reapply(&self) {
        #[cfg(wkwebview)]
        if let Some(script) = self.routes.as_ref().and_then(|r| r.borrow().link_script()) {
            self.run(&script);
        }
        let marks = marks_json(&self.marks.borrow());
        self.run(&format!("window.__zoesPick?.set({});window.__zoesPick?.marks({marks})", self.picking.get()));
        self.sync_glow();
    }

    fn run(&self, js: &str) {
        let _ = self.view.evaluate_script(js);
    }

    /// A native page draws itself, so it has no frames for the app to draw.
    pub fn take_frame(&self) -> Option<crate::Frame> {
        None
    }

    /// A native page takes its input from the OS.
    pub fn send(&self, _: crate::Input) {}

    pub fn cursor(&self) -> crate::Cursor {
        crate::Cursor::Arrow
    }

    pub fn set_scale(&self, _: f32) {}

    /// wry's `set_bounds` and `focus` unwrap the page's window, gone once it closes.
    fn closed(&self) -> bool {
        #[cfg(target_os = "macos")]
        return macos::closed(&self.view);
        #[cfg(not(target_os = "macos"))]
        false
    }
}

#[cfg(webview)]
/// Removed while first responder, the page would leave the window with none, and GPUI's view deaf to keys.
impl Drop for Page {
    fn drop(&mut self) {
        self.give_keys();
    }
}

#[cfg(any(test, not(target_os = "linux"), feature = "cef"))]
fn opens_here(url: &str) -> bool {
    SCHEMES.iter().any(|s| url.starts_with(s))
}

#[cfg(any(not(target_os = "linux"), feature = "cef"))]
fn marks_json(marks: &[(usize, String)]) -> String {
    serde_json::to_string(marks).unwrap_or_else(|_| "[]".into())
}

#[cfg(target_os = "windows")]
fn bounds(rect: Rect) -> wry::Rect {
    wry::Rect { position: LogicalPosition::new(rect.x, rect.y).into(), size: LogicalSize::new(rect.width, rect.height).into() }
}

#[cfg(test)]
mod tests {
    use super::opens_here;

    #[test]
    fn web_pages_open_in_the_tab_and_other_schemes_go_to_their_apps() {
        for url in ["https://example.com", "http://127.0.0.1:3000", "about:blank", "data:text/html,hi", "blob:https://example.com/1"] {
            assert!(opens_here(url), "{url}");
        }
        for url in ["mailto:a@example.com", "zoommtg://zoom.us/join", "vscode://file/tmp", "tel:123"] {
            assert!(!opens_here(url), "{url}");
        }
    }
}
