//! A web page as the panes hold it. Where the app draws pages itself ([`web::OFFSCREEN`], with Chromium) it also
//! holds the page's newest picture as an image, and [`canvas`] draws it and sends the page its pointer.

use gpui_kit::*;
use std::cell::{Cell, RefCell};
use std::ops::Deref;
use std::rc::{Rc, Weak};
use std::sync::Arc;

thread_local! {
    /// Images of pages dropped since they were last drawn, still in the atlas until a window frees them.
    static ORPHANS: RefCell<Vec<Arc<RenderImage>>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct Surface {
    page: web::Page,
    image: RefCell<Option<Arc<RenderImage>>>,
    /// Images replaced since they were drawn, which the next draw frees from the atlas.
    retired: RefCell<Vec<Arc<RenderImage>>>,
    /// The image last drawn, by address: only a drawn image is in the atlas.
    drawn: Cell<usize>,
    hovered: Cell<bool>,
    /// Whether the page gave its keys to a cover while still up, so it takes them back if the cover lifts before it parks.
    lent: Cell<bool>,
}

impl Surface {
    pub(crate) fn new(page: web::Page) -> Self {
        Self { page, image: RefCell::default(), retired: RefCell::default(), drawn: Cell::new(0), hovered: Cell::new(false), lent: Cell::new(false) }
    }

    pub(crate) fn lend_keys(&self) {
        self.page.give_keys();
        self.lent.set(true);
    }

    /// Whether the keys were lent, once.
    pub(crate) fn keys_lent(&self) -> bool {
        self.lent.take()
    }

    /// The page's picture, made from its newest frame if it drew one.
    fn latest(&self) -> Option<Arc<RenderImage>> {
        if let Some(f) = self.page.take_frame()
            && let Some(buffer) = image::RgbaImage::from_raw(f.width, f.height, f.bgra)
        {
            // GPUI draws a RenderImage's bytes as BGRA, which is what the page gave.
            let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
            if let Some(old) = self.image.replace(Some(image))
                && self.is_drawn(&old)
            {
                self.retired.borrow_mut().push(old);
            }
        }
        self.image.borrow().clone()
    }

    fn is_drawn(&self, image: &Arc<RenderImage>) -> bool {
        Arc::as_ptr(image) as usize == self.drawn.get()
    }

    fn draw(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        for old in self.retired.take().into_iter().chain(ORPHANS.take()) {
            window.drop_image(old).ok();
        }
        #[cfg(all(target_os = "linux", feature = "cef"))]
        if let Some((page, popup)) = self.page.textures() {
            let texture = |t: web::Texture| Arc::new(gpui_renderer_wgpu::ExternalTexture { texture: t.texture, device: t.device });
            window.paint_texture(bounds, texture(page));
            if let Some((t, at)) = popup {
                let origin = bounds.origin + point(px(at.x), px(at.y));
                window.paint_texture(Bounds::new(origin, size(px(at.width), px(at.height))), texture(t));
            }
            return;
        }
        if let Some(image) = self.latest() {
            self.drawn.set(Arc::as_ptr(&image) as usize);
            window.paint_image(bounds, bounds, Corners::all(px(web::PAGE_RADIUS)), image, 0, false).ok();
        }
    }
}

impl Deref for Surface {
    type Target = web::Page;

    fn deref(&self) -> &web::Page {
        &self.page
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        if let Some(image) = self.image.take().filter(|i| self.is_drawn(i)) {
            ORPHANS.with_borrow_mut(|o| o.push(image));
        }
    }
}

fn mods(m: &Modifiers) -> web::Mods {
    web::Mods { shift: m.shift, control: m.control, alt: m.alt, platform: m.platform }
}

fn button(b: MouseButton) -> Option<web::Button> {
    match b {
        MouseButton::Left => Some(web::Button::Left),
        MouseButton::Middle => Some(web::Button::Middle),
        MouseButton::Right => Some(web::Button::Right),
        _ => None,
    }
}

fn cursor(c: web::Cursor) -> CursorStyle {
    match c {
        web::Cursor::Arrow => CursorStyle::Arrow,
        web::Cursor::Hand => CursorStyle::PointingHand,
        web::Cursor::Text => CursorStyle::IBeam,
        web::Cursor::Crosshair => CursorStyle::Crosshair,
        web::Cursor::ResizeColumn => CursorStyle::ResizeLeftRight,
        web::Cursor::ResizeRow => CursorStyle::ResizeUpDown,
        web::Cursor::NotAllowed => CursorStyle::OperationNotAllowed,
        web::Cursor::Grab => CursorStyle::OpenHand,
        web::Cursor::Grabbing => CursorStyle::ClosedHand,
    }
}

/// Sends `input` to the page, if it is still open.
pub(crate) fn key(surface: &Weak<Surface>, input: web::Input) {
    if let Some(s) = surface.upgrade() {
        s.send(input);
    }
}

pub(crate) fn key_down(e: &KeyDownEvent) -> web::Input {
    web::Input::KeyDown { key: e.keystroke.key.clone(), mods: mods(&e.keystroke.modifiers) }
}

pub(crate) fn key_up(e: &KeyUpEvent) -> web::Input {
    web::Input::KeyUp { key: e.keystroke.key.clone(), mods: mods(&e.keystroke.modifiers) }
}

/// Draws an offscreen page over its bounds and sends it the pointer. A press takes `focus`, if given, so the page gets the
/// keys; `then` runs in paint with the bounds, to take the window's text input.
pub(crate) fn canvas(
    surface: Weak<Surface>,
    focus: Option<FocusHandle>,
    then: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    gpui_kit::canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            let Some(s) = surface.upgrade() else { return };
            s.set_scale(window.scale_factor());
            s.place(web::Rect { x: 0., y: 0., width: bounds.size.width.into(), height: bounds.size.height.into() });
            s.draw(bounds, window);
            window.set_cursor_style(cursor(s.cursor()), &hitbox);
            then(bounds, window, cx);
            let at = move |p: Point<Pixels>| (f32::from(p.x - bounds.origin.x), f32::from(p.y - bounds.origin.y));
            let (down, up, moved, wheel) = (s.clone(), s.clone(), s.clone(), s);
            let (h_down, h_moved, h_wheel) = (hitbox.clone(), hitbox.clone(), hitbox);
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || !h_down.is_hovered(window) {
                    return;
                }
                if let Some(focus) = &focus {
                    window.focus(focus, cx);
                }
                let ((x, y), Some(button)) = (at(e.position), button(e.button)) else { return };
                down.send(web::Input::Press { x, y, button, clicks: e.click_count, mods: mods(&e.modifiers) });
            });
            // Released anywhere, so a drag that leaves the page still ends in it.
            window.on_mouse_event(move |e: &MouseUpEvent, phase, _, _| {
                let ((x, y), Some(button)) = (at(e.position), button(e.button)) else { return };
                if phase == DispatchPhase::Bubble {
                    up.send(web::Input::Release { x, y, button, clicks: e.click_count, mods: mods(&e.modifiers) });
                }
            });
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let over = h_moved.is_hovered(window);
                if over || e.pressed_button.is_some() {
                    moved.hovered.set(true);
                    let (x, y) = at(e.position);
                    moved.send(web::Input::Move { x, y, held: e.pressed_button.and_then(button), mods: mods(&e.modifiers) });
                } else if moved.hovered.replace(false) {
                    moved.send(web::Input::Leave);
                }
            });
            window.on_mouse_event(move |e: &ScrollEvent, phase, window, _| {
                if phase != DispatchPhase::Bubble || !h_wheel.is_hovered(window) {
                    return;
                }
                // A wheel notch scrolls 40px, as Chromium's own Linux port counts it.
                let (dx, dy) = match e.delta {
                    ScrollDelta::Lines(l) | ScrollDelta::Pages(l) => (l.x * 40., l.y * 40.),
                    ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
                };
                let (x, y) = at(e.position);
                wheel.send(web::Input::Wheel { x, y, dx, dy, mods: mods(&e.modifiers) });
            });
        },
    )
    .absolute()
    .size_full()
}

/// What an input method sends a page the app draws, for a view whose page holds the keys.
pub(crate) struct Typing {
    marked: Option<String>,
}

impl Typing {
    pub(crate) fn new() -> Self {
        Self { marked: None }
    }

    pub(crate) fn marked_range(&self) -> Option<std::ops::Range<usize>> {
        self.marked.as_ref().map(|t| 0..t.encode_utf16().count())
    }

    pub(crate) fn unmark(&mut self) {
        self.marked = None;
    }

    pub(crate) fn text(&mut self, page: Option<Rc<Surface>>, text: &str) {
        self.marked = None;
        if let Some(page) = page {
            page.send(web::Input::Text(text.to_string()));
        }
    }

    pub(crate) fn compose(&mut self, page: Option<Rc<Surface>>, text: &str) {
        self.marked = (!text.is_empty()).then(|| text.to_string());
        if let Some(page) = page {
            page.send(web::Input::Compose(text.to_string()));
        }
    }
}
