use gpui_kit::*;
use theme::*;

/// The design's on/off switch: 30×18, ink when on. Unlike `toggle`, which turns green and springs, it is a plain
/// setting control.
pub fn switch(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    crate::control(div().id(id))
        .w(px(30.))
        .h(px(18.))
        .p(px(2.))
        .flex()
        .flex_none()
        .rounded(px(9.))
        .cursor_pointer()
        .bg(if on { TEXT } else { FILL_4 })
        .hover(|s| s.shadow(vec![crate::ring(FILL_3, 3.)]))
        .child(div().ml(px(if on { 12. } else { 0. })).size(px(14.)).rounded(px(7.)).bg(ON_TEXT).shadow(vec![crate::shadow(rgba(0x0000001f), 1., 2.)]))
}
