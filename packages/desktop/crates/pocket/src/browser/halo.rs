//! The lit frame around a page an agent drives. The page's own script glows inside it; GPUI can't draw over a native
//! page, so this glow fills the margin around it.
use gpui_kit::*;

/// How far the frame reaches around the page.
pub(crate) const MARGIN: f32 = 8.;

fn glow(tint: u32, alpha: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow { color: Hsla::from(rgb(tint)).opacity(alpha), offset: point(px(0.), px(0.)), blur_radius: px(blur), spread_radius: px(spread), inset: false }
}

/// Under the page, so only its glow shows, in the margin, following the page's round corners.
pub(super) fn halo(tint: u32) -> Div {
    div()
        .absolute()
        .top(px(MARGIN))
        .left(px(MARGIN))
        .right(px(MARGIN))
        .bottom(px(MARGIN))
        .rounded(px(web::PAGE_RADIUS))
        .bg(rgb(tint))
        .shadow(vec![glow(tint, 0.9, 6., 1.), glow(tint, 0.4, 16., 3.)])
}
