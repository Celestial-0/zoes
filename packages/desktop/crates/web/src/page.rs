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
#[cfg(all(target_os = "linux", not(feature = "cef")))]
mod linux;
#[cfg(wkwebview)]
mod macos;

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
    /// A link to a scheme another app handles.
    External(String),
    Pressed,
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
    view: WebView,
    placed: Cell<Option<Rect>>,
    /// What the picker script was last told, sent again to each new document.
    picking: Cell<bool>,
    marks: RefCell<Vec<(usize, String)>>,
    /// Whether the page may save downloads; see [`Page::set_downloads`].
    downloads: Rc<Cell<bool>>,
    #[cfg(target_os = "macos")]
    glue: macos::Glue,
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
    /// `sink` runs on the main thread, from inside WebKit's callbacks. A host's `reach` fails: WebKit sends no
    /// loopback through a proxy (see [`crate::REACHES_HOSTS`]).
    pub fn new(url: &str, parent: &impl HasWindowHandle, reach: Option<&crate::Reach>, private: bool, sink: impl Fn(Event) + 'static) -> wry::Result<Self> {
        if reach.is_some() {
            return Err(wry::Error::Io(std::io::Error::new(std::io::ErrorKind::Unsupported, "pages here can't reach another machine's localhost")));
        }
        let sink = Rc::new(sink);
        let [ipc, loads, titles, opens, links] = [(); 5].map(|_| sink.clone());
        let parked = Rect { x: PARKED, y: PARKED, width: 800., height: 600. };
        let downloads = Rc::new(Cell::new(true));
        let saves = downloads.clone();
        let builder = WebViewBuilder::new()
            .with_url(url)
            .with_initialization_script(MOVED)
            .with_initialization_script(crate::pick::SCRIPT)
            .with_ipc_handler(move |request| match request.body().as_str() {
                "moved" => ipc(Event::Moved),
                body => ipc(crate::pick::event(body).unwrap_or_else(|| Event::Posted(body.to_string()))),
            })
            .with_on_page_load_handler(move |event, url| {
                loads(match event {
                    PageLoadEvent::Started => Event::Started(url),
                    PageLoadEvent::Finished => Event::Finished(url),
                })
            })
            .with_document_title_changed_handler(move |title| titles(Event::Title(title)))
            .with_new_window_req_handler(move |url, _| {
                opens(if opens_here(&url) { Event::Open(url) } else { Event::External(url) });
                NewWindowResponse::Deny
            })
            .with_navigation_handler(move |url| {
                let here = opens_here(&url);
                if !here {
                    links(Event::External(url));
                }
                here
            })
            .with_download_started_handler(move |_, _| saves.get())
            .with_incognito(private)
            .with_back_forward_navigation_gestures(true)
            .with_devtools(true);
        #[cfg(target_os = "macos")]
        {
            let frame = macos::Frame::new(parent, parked)?;
            let view = builder.with_user_agent(macos::user_agent()).build_as_child(&frame)?;
            frame.fill(&view);
            Ok(Self {
                view,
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
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let view = builder.with_bounds(bounds(parked)).with_visible(false).build_as_child(parent)?;
            Ok(Self { view, placed: Cell::new(None), picking: Cell::new(false), marks: RefCell::default(), downloads })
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
        self.glue.frame.place(rect);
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

    pub fn load(&self, url: &str) {
        let _ = self.view.load_url(url);
    }

    pub fn reload(&self) {
        let _ = self.view.reload();
    }

    pub fn back(&self) {
        let _ = self.view.go_back();
    }

    pub fn forward(&self) {
        let _ = self.view.go_forward();
    }

    pub fn can_go_back(&self) -> bool {
        self.view.can_go_back().unwrap_or(false)
    }

    pub fn can_go_forward(&self) -> bool {
        self.view.can_go_forward().unwrap_or(false)
    }

    pub fn url(&self) -> Option<String> {
        self.view.url().ok()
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
        let marks = marks_json(&self.marks.borrow());
        self.run(&format!("window.__zoesPick?.set({});window.__zoesPick?.marks({marks})", self.picking.get()));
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
