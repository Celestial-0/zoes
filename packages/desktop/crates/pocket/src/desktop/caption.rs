//! The strip across the window's top on Windows, holding Minimize, Maximize and Close: the window hides the system's
//! title bar, and nothing else there moves or closes it.

use gpui_kit::*;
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

/// The strip's height at `zoom`, none without one: the buttons keep their own size as the window zooms, as traffic lights do.
pub(crate) fn height(has_caption: bool, zoom: f32) -> f32 {
    if has_caption { HEIGHT / zoom } else { 0. }
}

/// The room above a card inset `inset` from the window's edges: none under the strip, which already parts them.
pub(crate) fn card_top(has_caption: bool, inset: f32) -> f32 {
    if has_caption { 0. } else { inset }
}

/// The strip, where the window has one. Its empty part moves the window.
pub(crate) fn strip(window: &Window) -> Option<Div> {
    let zoom = window.zoom();
    HAS_CAPTION.then(|| {
        let rest = div().flex_1().h_full().window_control_area(WindowControlArea::Drag);
        let ink = if window.is_window_active() { TEXT } else { TEXT_3 };
        div()
            .h(px(height(true, zoom)))
            .w_full()
            .flex_none()
            .flex()
            .bg(nav_fill())
            .child(rest)
            .children(buttons(window.is_maximized()).map(|b| button(b, ink, zoom)))
    })
}

fn button(b: Button, ink: Token, zoom: f32) -> Stateful<Div> {
    let (id, glyph, name) = b.face();
    let close = b == Button::Close;
    let (hover, pressed): (Hsla, Hsla) = if close { (rgba(CLOSE_HOVER).into(), rgba(CLOSE_PRESSED).into()) } else { (FILL_3.into(), FILL_2.into()) };
    let lit: Hsla = if close { gpui_kit::white() } else { TEXT.into() };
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
