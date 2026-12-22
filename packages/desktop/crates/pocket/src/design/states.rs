use super::{Design, DesignEvent};
use crate::board::parts::bar_button;
use agents::design::Load;
use gpui_kit::*;
use theme::*;

fn centered(glyph: &'static str, title: &str, line: &str) -> Div {
    div()
        .flex_1()
        .pt(px(56.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .child(div().size(px(40.)).rounded(px(20.)).bg(FILL_2).flex().items_center().justify_center().child(icon(glyph, 16., TEXT_2)))
        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
        .child(div().max_w(px(360.)).text_size(px(13.)).text_color(TEXT_3).child(line.to_string()))
}

impl Design {
    /// What stands in for the library before there is one to show: not offered, loading, or a first read that failed.
    pub(super) fn state_in_place_of_library(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.offered {
            return Some(centered("pen-tool", "Designs aren't available", "This Mac's Zoes daemon doesn't keep a library yet. Update it to use Designs."));
        }
        match &self.load {
            Load::Ready => None,
            Load::Idle | Load::Loading if !self.online => Some(centered("cloud", "Offline", "Designs load once Zoes reconnects to its daemon.")),
            Load::Idle | Load::Loading => {
                Some(div().flex_1().pt(px(56.)).flex().flex_col().items_center().gap(px(10.)).child(ui::busy("design-loading", "Loading designs…")))
            }
            Load::Failed(message) => Some(
                centered("circle-x", "Couldn't load your designs", message).child(
                    div().mt(px(6.)).child(
                        bar_button("design-retry", ui::Variant::Secondary, None, "Try again")
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DesignEvent::Refresh))),
                    ),
                ),
            ),
        }
    }

    /// A line over the library while what it shows may be behind pocketd: the link is down, or a refresh failed.
    pub(super) fn stale_banner(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.stale || !matches!(self.load, Load::Ready) {
            return None;
        }
        let line = if self.online { "Couldn't refresh. Showing the last designs we have." } else { "Offline. Showing the last designs we have." };
        Some(
            div()
                .flex_none()
                .mx(px(self.inset()))
                .mt(px(8.))
                .h(px(30.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(8.))
                .bg(FILL_2)
                .text_size(px(12.5))
                .text_color(TEXT_2)
                .child(icon("cloud", 13., TEXT_3))
                .child(div().flex_1().child(line))
                .children(self.online.then(|| {
                    bar_button("design-stale-retry", ui::Variant::Ghost, None, "Retry")
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DesignEvent::Refresh)))
                })),
        )
    }
}
