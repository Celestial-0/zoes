//! A page in Chromium (CEF), rendered offscreen: CEF hands over each frame, which the app draws where the page sits,
//! and the app's input goes back through [`Page::send`]. Given the app's GPU ([`set_gpu`]), a frame stays on the GPU:
//! Chromium shares it as a DMA-BUF, copied there into a texture on the app's device ([`Page::textures`]). Otherwise it
//! comes as BGRA pixels ([`Page::take_frame`]). Everything runs on the main thread: CEF's loop is pumped by the app's
//! ([`pump`]).
//!
//! On Linux the runtime (`libcef.so`, its `.pak`s, `icudtl.dat`, `v8_context_snapshot.bin`, `locales/`) sits beside
//! the binary or in `cef/` beside it, where the binary's rpath finds it. On macOS it is the app bundle's
//! `Chromium Embedded Framework.framework`, with CEF's subprocesses in its helper apps.

mod control;
#[cfg(target_os = "linux")]
mod dmabuf;
mod engine;
#[cfg(target_os = "macos")]
mod framework;
mod handlers;
mod input;
#[cfg(target_os = "linux")]
mod library;
#[cfg(target_os = "macos")]
mod nsapp;
#[cfg(target_os = "macos")]
use framework as library;

use super::{Edit, Rect, marks_json};
use crate::{Button, Cursor, Event, Input};
use cef::{Browser, BrowserSettings, CefString, ImplBrowser, ImplBrowserHost, ImplFrame, KeyEvent, KeyEventType, MouseButtonType, MouseEvent, WindowInfo};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

pub use engine::{Gpu, pump, set_gpu, set_profile, set_reach, set_waker, subprocess};

/// No range: an input method's text goes where the caret is. CEF reads a null range as the empty one at 0.
const NO_RANGE: cef::Range = cef::Range { from: u32::MAX, to: u32::MAX };

/// A frame of a page on the app's GPU.
#[derive(Clone)]
pub struct Texture {
    pub texture: wgpu::Texture,
    /// The device it is on: after the app's device was lost, it can't be drawn.
    pub device: Arc<wgpu::Device>,
}

/// Pages draw offscreen, so they need no parent window.
#[derive(Clone, Copy)]
#[cfg(target_os = "linux")]
pub struct Parent;

#[cfg(target_os = "linux")]
impl Parent {
    pub fn of<W: ?Sized>(_: &W) -> Option<Self> {
        Some(Self)
    }
}

#[derive(Debug)]
pub struct Error(String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// What CEF's handlers and the page share.
struct Shared {
    control: control::Control,
    sink: Box<dyn Fn(Event)>,
    /// The page's size in logical pixels, and the window's pixels per logical one.
    size: Cell<(f32, f32)>,
    scale: Cell<f32>,
    placed: Cell<bool>,
    focused: Cell<bool>,
    cursor: Cell<Cursor>,
    /// Whether the page can go back, and forward.
    history: Cell<(bool, bool)>,
    /// The newest picture not yet taken.
    frame: RefCell<Option<crate::Frame>>,
    /// The page's own picture, kept while a `<select>` popup is open to draw the popup over.
    view: RefCell<Option<crate::Frame>>,
    popup: RefCell<Option<crate::Frame>>,
    /// Where the open popup sits, in logical pixels.
    popup_at: Cell<Option<(i32, i32)>>,
    /// What the picker script was last told, sent again to each new document.
    picking: Cell<bool>,
    marks: RefCell<Vec<(usize, String)>>,
    /// The GPU frames go to as textures; none while they come as pixels.
    gpu: RefCell<Option<Gpu>>,
    /// The page's newest frame on the GPU, and the open popup's.
    texture: RefCell<Option<Texture>>,
    popup_texture: RefCell<Option<Texture>>,
    /// Whether a texture came since the app last looked.
    fresh: Cell<bool>,
    /// A frame didn't import: the page opens again drawing through memory.
    failed: Cell<bool>,
    /// Downloads under way, by CEF's id, and the path each saves to.
    saving: RefCell<HashMap<u32, PathBuf>>,
    /// Whether the page may save downloads; see [`Page::set_downloads`].
    downloads: Cell<bool>,
    /// When the user last pressed, typed or edited in the page.
    touched: Cell<Option<Instant>>,
}

impl Shared {
    fn touch(&self) {
        self.touched.set(Some(Instant::now()));
        self.control.steer.touch();
    }

    fn show(&self, frame: crate::Frame) {
        // One event per frame taken: the app takes only the newest.
        if self.frame.replace(Some(frame)).is_none() {
            (self.sink)(Event::Painted);
        }
    }

    fn show_texture(&self, popup: bool, texture: Texture) {
        *if popup { &self.popup_texture } else { &self.texture }.borrow_mut() = Some(texture);
        if !self.fresh.replace(true) {
            (self.sink)(Event::Painted);
        }
    }

    /// The page's picture with the open popup over it.
    fn show_with_popup(&self) {
        let frame = {
            let (view, popup) = (self.view.borrow(), self.popup.borrow());
            let (Some(view), Some(popup), Some((x, y))) = (view.as_ref(), popup.as_ref(), self.popup_at.get()) else { return };
            let mut bgra = view.bgra.clone();
            let scale = self.scale.get() as f64;
            let at = |v: i32| (v as f64 * scale).round() as i64;
            input::composite(&mut bgra, view.width as usize, &popup.bgra, popup.width as usize, at(x), at(y));
            crate::Frame { width: view.width, height: view.height, bgra }
        };
        self.show(frame);
    }
}

/// A page in an offscreen Chromium browser.
pub struct Page {
    /// Replaced, at the same address, if its frames fail to reach the GPU.
    browser: RefCell<Browser>,
    shared: Rc<Shared>,
    /// A host's profile, for a page whose `localhost` is that host's; none for this machine's.
    context: Option<cef::RequestContext>,
}

/// Opens `url` in a browser whose frames go to `shared`, as textures if the app's GPU takes them.
fn open(url: &str, shared: &Rc<Shared>, context: Option<&cef::RequestContext>) -> Result<Browser, Error> {
    let gpu = engine::gpu();
    let window = WindowInfo { windowless_rendering_enabled: 1, shared_texture_enabled: gpu.is_some() as _, ..Default::default() };
    *shared.gpu.borrow_mut() = gpu;
    let settings = BrowserSettings { windowless_frame_rate: 60, ..Default::default() };
    let mut client = handlers::client(shared.clone());
    cef::browser_host_create_browser_sync(Some(&window), Some(&mut client), Some(&url.into()), Some(&settings), None, context.cloned().as_mut())
        .ok_or_else(|| Error("Chromium didn't open the page".into()))
}

impl Page {
    /// `sink` runs on the main thread, from inside [`pump`]. Given `reach`, the page's `localhost` is that host's; a
    /// `private` page keeps a profile of its own in memory.
    pub fn new<P: ?Sized>(url: &str, _parent: &P, reach: Option<&crate::Reach>, private: bool, sink: impl Fn(Event) + 'static) -> Result<Self, Error> {
        Self::new_sized(url, reach, private, (800., 600.), 1., sink)
    }

    /// CEF may lay out the document before the first place call. Start with the view's logical size and scale when known.
    pub fn new_sized(
        url: &str,
        reach: Option<&crate::Reach>,
        private: bool,
        size: (f32, f32),
        scale: f32,
        sink: impl Fn(Event) + 'static,
    ) -> Result<Self, Error> {
        engine::start().map_err(Error)?;
        let context = match reach {
            Some(reach) => Some(engine::context(reach)),
            None => private.then(engine::private_context),
        }
        .transpose()
        .map_err(Error)?;
        let shared = Rc::new(Shared {
            control: Default::default(),
            sink: Box::new(sink),
            size: Cell::new(size),
            scale: Cell::new(scale),
            placed: Cell::new(true),
            focused: Cell::new(false),
            cursor: Cell::new(Cursor::Arrow),
            history: Cell::new((false, false)),
            frame: RefCell::default(),
            view: RefCell::default(),
            popup: RefCell::default(),
            popup_at: Cell::new(None),
            picking: Cell::new(false),
            marks: RefCell::default(),
            gpu: RefCell::default(),
            texture: RefCell::default(),
            popup_texture: RefCell::default(),
            fresh: Cell::new(false),
            failed: Cell::new(false),
            saving: RefCell::default(),
            downloads: Cell::new(true),
            touched: Cell::new(None),
        });
        let browser = open(url, &shared, context.as_ref())?;
        engine::PAGES.set(engine::PAGES.get() + 1);
        Ok(Self { browser: RefCell::new(browser), shared, context })
    }

    fn browser(&self) -> Browser {
        self.browser.borrow().clone()
    }

    fn host(&self) -> Option<cef::BrowserHost> {
        self.browser().host()
    }

    /// The page's newest frame on the GPU, and the open popup's with where it sits; `None` while frames come as
    /// pixels ([`Self::take_frame`]).
    pub fn textures(&self) -> Option<(Texture, Option<(Texture, Rect)>)> {
        if self.shared.failed.replace(false) {
            self.reopen_without_textures();
            return None;
        }
        self.shared.fresh.set(false);
        let texture = self.shared.texture.borrow().clone()?;
        let popup = self.shared.popup_texture.borrow().clone().zip(self.shared.popup_at.get()).map(|(t, (x, y))| {
            let scale = self.shared.scale.get().max(1.);
            let size = t.texture.size();
            (t, Rect { x: x as f32, y: y as f32, width: size.width as f32 / scale, height: size.height as f32 / scale })
        });
        Some((texture, popup))
    }

    /// Opens the page again, where it was, in a browser that hands frames over as pixels.
    fn reopen_without_textures(&self) {
        let url = self.url().unwrap_or_default();
        self.shared.control.reset_observer();
        if let Some(host) = self.host() {
            host.close_browser(1);
        }
        self.shared.texture.take();
        self.shared.popup_texture.take();
        match open(&url, &self.shared, self.context.as_ref()) {
            Ok(browser) => *self.browser.borrow_mut() = browser,
            Err(e) => eprintln!("chromium: {e}"),
        }
    }

    /// Sizes the page to `rect` and shows it. True if it was parked, and so doesn't hold the keys.
    pub fn place(&self, rect: Rect) -> bool {
        let size = (rect.width.max(1.), rect.height.max(1.));
        if self.shared.size.replace(size) != size
            && let Some(host) = self.host()
        {
            host.was_resized();
        }
        let was = self.shared.placed.replace(true);
        if !was && let Some(host) = self.host() {
            host.was_hidden(0);
        }
        !was
    }

    /// Whether the page is hidden, with nothing to picture.
    pub fn parked(&self) -> bool {
        !self.shared.placed.get()
    }

    /// Hides the page: it stops drawing until placed again.
    pub fn park(&self) {
        if self.shared.placed.replace(false) {
            self.give_keys();
            if let Some(host) = self.host() {
                host.was_hidden(1);
            }
        }
    }

    /// The app draws the page itself, so nothing needs a picture to stand in for it.
    pub fn snapshot(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        done(None);
    }

    /// Goes where the user asked.
    pub fn load(&self, url: &str) {
        self.shared.control.steer.touch();
        self.go(url);
    }

    fn go(&self, url: &str) {
        self.shared.control.steer.open(url);
        if let Some(frame) = self.browser().main_frame() {
            frame.load_url(Some(&url.into()));
        }
    }

    pub fn reload(&self) {
        self.shared.control.steer.touch();
        self.browser().reload();
    }

    pub fn back(&self) {
        self.shared.control.steer.touch();
        self.browser().go_back();
    }

    pub fn forward(&self) {
        self.shared.control.steer.touch();
        self.browser().go_forward();
    }

    pub fn can_go_back(&self) -> bool {
        self.shared.history.get().0
    }

    pub fn can_go_forward(&self) -> bool {
        self.shared.history.get().1
    }

    pub fn url(&self) -> Option<String> {
        let frame = self.browser().main_frame()?;
        Some(CefString::from(&frame.url()).to_string())
    }

    pub fn take_keys(&self) {
        if self.shared.placed.get()
            && !self.shared.focused.replace(true)
            && let Some(host) = self.host()
        {
            host.set_focus(1);
        }
    }

    pub fn give_keys(&self) {
        if self.shared.focused.replace(false)
            && let Some(host) = self.host()
        {
            host.set_focus(0);
        }
    }

    /// Copy and cut also reach the app, as [`Event::Copied`]. Paste is the app's to send, as [`Input::Text`]:
    /// Chromium would read a clipboard of its own, and wait on it.
    pub fn edit(&self, edit: Edit) {
        self.shared.touch();
        let Some(frame) = self.browser().focused_frame().or_else(|| self.browser().main_frame()) else { return };
        match edit {
            Edit::Copy => frame.copy(),
            Edit::Cut => frame.cut(),
            Edit::Paste => {}
            Edit::SelectAll => frame.select_all(),
            Edit::Undo => frame.undo(),
            Edit::Redo => frame.redo(),
        }
    }

    /// While off, a download the page starts is refused rather than saved.
    pub fn set_downloads(&self, on: bool) {
        self.shared.downloads.set(on);
    }

    /// While on, a click on the page picks the element under it, posted as [`Event::Picked`], instead of pressing it.
    pub fn set_picking(&self, on: bool) {
        if self.shared.picking.replace(on) != on {
            self.run(&format!("window.__zoesPick?.set({on})"));
        }
    }

    /// Badges each element a selector finds with its number, in place of the last badges. Cheap when unchanged.
    pub fn set_marks(&self, marks: &[(usize, String)]) {
        if *self.shared.marks.borrow() != marks {
            *self.shared.marks.borrow_mut() = marks.to_vec();
            self.run(&format!("window.__zoesPick?.marks({})", marks_json(marks)));
        }
    }

    /// A new document starts with the picker off and no badges; call once it loads.
    pub fn reapply(&self) {
        let marks = marks_json(&self.shared.marks.borrow());
        self.run(&format!("window.__zoesPick?.set({});window.__zoesPick?.marks({marks})", self.shared.picking.get()));
        self.sync_glow();
    }

    pub(super) fn run(&self, js: &str) {
        if let Some(frame) = self.browser().main_frame() {
            frame.execute_java_script(Some(&js.into()), None, 0);
        }
    }

    /// The newest picture of the page, if it drew one since the last taken.
    pub fn take_frame(&self) -> Option<crate::Frame> {
        self.shared.frame.take()
    }

    pub fn cursor(&self) -> Cursor {
        self.shared.cursor.get()
    }

    /// The window's pixels per logical pixel, which the page draws at.
    pub fn set_scale(&self, scale: f32) {
        if self.shared.scale.replace(scale) != scale
            && let Some(host) = self.host()
        {
            host.notify_screen_info_changed();
            host.was_resized();
        }
    }

    pub fn send(&self, input: Input) {
        let Some(host) = self.host() else { return };
        let mouse = |x: f32, y: f32, flags: u32| MouseEvent { x: x.round() as _, y: y.round() as _, modifiers: flags };
        let kind = |b: Button| match b {
            Button::Left => MouseButtonType::LEFT,
            Button::Middle => MouseButtonType::MIDDLE,
            Button::Right => MouseButtonType::RIGHT,
        };
        match input {
            Input::Move { x, y, held, mods } => host.send_mouse_move_event(Some(&mouse(x, y, input::flags(mods, held))), 0),
            Input::Leave => host.send_mouse_move_event(Some(&mouse(0., 0., 0)), 1),
            Input::Press { x, y, button, clicks, mods } => {
                self.shared.touch();
                (self.shared.sink)(Event::Pressed);
                host.send_mouse_click_event(Some(&mouse(x, y, input::flags(mods, Some(button)))), kind(button), 0, clicks.clamp(1, 3) as _);
            }
            Input::Release { x, y, button, clicks, mods } => {
                host.send_mouse_click_event(Some(&mouse(x, y, input::flags(mods, None))), kind(button), 1, clicks.clamp(1, 3) as _);
            }
            Input::Wheel { x, y, dx, dy, mods } => host.send_mouse_wheel_event(Some(&mouse(x, y, input::flags(mods, None))), dx.round() as _, dy.round() as _),
            Input::KeyDown { key, mods } => {
                self.shared.touch();
                let mods = input::held(&key, mods);
                let code = input::vkey(&key);
                let flags = input::flags(mods, None);
                let (native_key_code, character) = input::native(&key, mods.shift);
                if code != 0 {
                    host.send_key_event(Some(&KeyEvent {
                        type_: KeyEventType::RAWKEYDOWN,
                        modifiers: flags,
                        windows_key_code: code,
                        native_key_code,
                        character,
                        unmodified_character: character,
                        ..Default::default()
                    }));
                }
                if let Some(c) = input::char_of(&key) {
                    self.char(c, flags);
                }
            }
            Input::KeyUp { key, mods } => {
                let mods = input::held(&key, mods);
                let code = input::vkey(&key);
                let (native_key_code, character) = input::native(&key, mods.shift);
                if code != 0 {
                    host.send_key_event(Some(&KeyEvent {
                        type_: KeyEventType::KEYUP,
                        modifiers: input::flags(mods, None),
                        windows_key_code: code,
                        native_key_code,
                        character,
                        unmodified_character: character,
                        ..Default::default()
                    }));
                }
            }
            Input::Text(text) => {
                self.shared.control.steer.touch();
                match text.encode_utf16().collect::<Vec<_>>()[..] {
                    // A character typed goes as a key's char, as a keyboard sends it; more, or an input method's commit, as text.
                    [c] => self.char(c, 0),
                    _ => host.ime_commit_text(Some(&text.as_str().into()), Some(&NO_RANGE), 0),
                }
            }
            Input::Compose(text) if text.is_empty() => host.ime_cancel_composition(),
            Input::Compose(text) => host.ime_set_composition(Some(&text.as_str().into()), None, Some(&NO_RANGE), None),
            Input::Paste(text) => {
                self.shared.touch();
                // The paste below fires no trusted event for the glow to fade on.
                self.sync_glow();
                // As the page's own paste would: one undoable edit, newlines kept where the field takes them.
                let text = serde_json::to_string(&text).unwrap_or_default();
                if let Some(frame) = self.browser().focused_frame().or_else(|| self.browser().main_frame()) {
                    frame.execute_java_script(Some(&format!("document.execCommand('insertText', false, {text})").as_str().into()), None, 0);
                }
            }
        }
    }

    fn char(&self, c: u16, flags: u32) {
        if let Some(host) = self.host() {
            host.send_key_event(Some(&KeyEvent {
                type_: KeyEventType::CHAR,
                modifiers: flags,
                windows_key_code: c as _,
                character: c,
                unmodified_character: c,
                ..Default::default()
            }));
        }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        if let Some(host) = self.host() {
            host.close_browser(1);
        }
        engine::PAGES.set(engine::PAGES.get().saturating_sub(1));
    }
}
