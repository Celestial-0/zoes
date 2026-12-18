//! Minimize, Maximize and Close on Windows, where the window hides the system's title bar and nothing else moves or closes
//! it: at the end of each screen's top bar, or in a strip across the window's top on screens without one.

use gpui_kit::*;
use std::cell::Cell;
use theme::*;

/// Whether the window draws its own caption buttons: macOS has traffic lights, and on Linux the window manager holds them.
pub(crate) const HAS_CAPTION: bool = cfg!(target_os = "windows");

/// The strip's height, a button's width and a glyph's side, as Windows 11 draws them at 100%.
const HEIGHT: f32 = 32.;
const BUTTON: f32 = 46.;
const GLYPH: f32 = 10.;

/// Windows' own red under Close, the same in light and dark.
const CLOSE_HOVER: u32 = 0xc42b1cff;
const CLOSE_PRESSED: u32 = 0xc42b1ce6;

/// What this frame draws the buttons from, read off the window as the frame starts, so a bar built without it can hold them.
#[derive(Clone, Copy)]
struct Frame {
    strip: bool,
    held: bool,
    maximized: bool,
    active: bool,
    zoom: f32,
}

thread_local! {
    static FRAME: Cell<Frame> = const { Cell::new(Frame { strip: HAS_CAPTION, held: false, maximized: false, active: true, zoom: 1. }) };
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Button {
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl Button {
    /// The id, the glyph's icon and the name a screen reader says.
    fn face(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Minimize => ("caption-minimize", "window-minimize", "Minimize"),
            Self::Maximize => ("caption-maximize", "window-maximize", "Maximize"),
            Self::Restore => ("caption-maximize", "window-restore", "Restore"),
            Self::Close => ("caption-close", "window-close", "Close"),
        }
    }

    /// What Windows takes the button for; it does the click itself, and shows Snap layouts over Maximize.
    fn area(self) -> WindowControlArea {
        match self {
            Self::Minimize => WindowControlArea::Min,
            Self::Maximize | Self::Restore => WindowControlArea::Max,
            Self::Close => WindowControlArea::Close,
        }
    }
}

fn buttons(maximized: bool) -> [Button; 3] {
    [Button::Minimize, if maximized { Button::Restore } else { Button::Maximize }, Button::Close]
}

/// Starts a frame with the strip, which a screen whose top bar holds the buttons takes away with `set_strip`.
pub(crate) fn begin_frame(window: &Window) {
    FRAME.set(Frame { strip: HAS_CAPTION, held: false, maximized: window.is_maximized(), active: window.is_window_active(), zoom: window.zoom() });
}

pub(crate) fn set_strip(on: bool) {
    FRAME.set(Frame { strip: on, ..FRAME.get() });
}

pub(crate) fn strip_shown() -> bool {
    FRAME.get().strip
}

/// The strip's height at `zoom`, none without one: the buttons keep their own size as the window zooms, as traffic lights do.
pub(crate) fn height(strip: bool, zoom: f32) -> f32 {
    if strip { HEIGHT / zoom } else { 0. }
}

/// The room above a card inset `inset` from the window's edges: none under the strip, which already parts them.
pub(crate) fn card_top(strip: bool, inset: f32) -> f32 {
    if strip { 0. } else { inset }
}

/// The strip, where this frame draws one. Its empty part moves the window.
pub(crate) fn strip() -> Option<Div> {
    strip_shown().then(|| {
        let rest = drag_space(div().flex_1().h_full());
        div().h(px(height(true, FRAME.get().zoom))).w_full().flex_none().flex().bg(nav_fill()).child(rest).children(controls())
    })
}

/// The buttons for the end of a top strip, filling its height, for the first bar to ask this frame. No rule before them: the New
/// session page's head has no edge to meet it.
pub(crate) fn in_bar() -> Option<Div> {
    let f = FRAME.get();
    (HAS_CAPTION && !f.strip && !f.held).then(|| {
        FRAME.set(Frame { held: true, ..f });
        div().h_full().flex().flex_none().ml(px(6.)).children(controls())
    })
}

/// The buttons hung in the top-right corner of a bar too tall for them, at the strip's height.
pub(crate) fn corner() -> Option<Div> {
    in_bar().map(|buttons| buttons.absolute().top_0().right_0().h(px(height(true, FRAME.get().zoom))))
}

/// `d` as the title bar's empty space where the window has caption buttons: Windows moves the window from it, maximizes it on a
/// double-click and snaps it, as gpui can't move a window there itself. Only for space with no control in it, which would lose its clicks.
pub(crate) fn drag_space(d: Div) -> Div {
    if HAS_CAPTION { d.window_control_area(WindowControlArea::Drag) } else { d }
}

fn controls() -> [Stateful<Div>; 3] {
    let f = FRAME.get();
    let ink = if f.active { TEXT } else { TEXT_3 };
    buttons(f.maximized).map(|b| button(b, ink, false, f.zoom))
}

/// The buttons for the end of an overlay's top bar, as it covers the bar holding them; light on a `dark` one.
pub(crate) fn over(dark: bool) -> Option<Div> {
    (HAS_CAPTION && !strip_shown()).then(|| {
        let f = FRAME.get();
        let ink = if dark { WHITE } else { TEXT };
        div().h_full().flex().flex_none().ml(px(6.)).children(buttons(f.maximized).map(|b| button(b, ink, dark, f.zoom)))
    })
}

fn button(b: Button, ink: Token, dark: bool, zoom: f32) -> Stateful<Div> {
    let (id, glyph, name) = b.face();
    let close = b == Button::Close;
    let (hover, pressed): (Hsla, Hsla) = match (close, dark) {
        (true, _) => (rgba(CLOSE_HOVER).into(), rgba(CLOSE_PRESSED).into()),
        (false, true) => (hsla(0., 0., 1., 0.14), hsla(0., 0., 1., 0.08)),
        (false, false) => (FILL_3.into(), FILL_2.into()),
    };
    let lit: Hsla = if close || dark { gpui_kit::white() } else { TEXT.into() };
    div()
        .id(id)
        .group(id)
        .role(Role::Button)
        .aria_label(name)
        .w(px(BUTTON / zoom))
        .h_full()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
        .window_control_area(b.area())
        .child(icon(glyph, GLYPH / zoom, ink).group_hover(id, move |s| s.text_color(lit)))
}

#[cfg(test)]
mod tests {
    use super::{Button, buttons, card_top, height};

    #[test]
    fn a_maximized_window_offers_restore_in_maximizes_place() {
        assert_eq!(buttons(false), [Button::Minimize, Button::Maximize, Button::Close]);
        assert_eq!(buttons(true), [Button::Minimize, Button::Restore, Button::Close]);
    }

    #[test]
    fn the_strip_keeps_its_size_on_screen_as_the_window_zooms() {
        assert_eq!([1., 2., 0.5].map(|zoom| height(true, zoom) * zoom), [32.; 3]);
    }

    #[test]
    fn a_window_without_a_strip_lays_out_as_before() {
        assert_eq!((height(false, 1.), card_top(false, 8.)), (0., 8.));
        assert_eq!(card_top(true, 8.), 0.);
    }
}
