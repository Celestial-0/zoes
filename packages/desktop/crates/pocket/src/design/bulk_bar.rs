use super::{Design, Menu};
use crate::board::parts::bar_button;
use gpui_kit::*;
use theme::*;
use ui::Variant;

impl Design {
    /// The picked designs that are on screen, in the order shown: the only ones a bulk change may reach.
    pub(super) fn picked_visible(&self) -> Vec<String> {
        self.picks.targets(&self.view.visible_ids())
    }

    /// The floating bar over the grid while designs are picked: how many, Clear and Move to….
    pub(super) fn bulk_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let ids = self.picked_visible();
        if ids.is_empty() {
            return None;
        }
        let clear = ui::glyph_frame("design-bulk-clear", 20., 20., 7.).child(icon("x", 11., TEXT_3)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.picks.clear();
            cx.notify();
        }));
        let count = ids.len();
        let target = ids;
        let move_to = bar_button("design-bulk-move", Variant::Ghost, Some("folder"), "Move to…").on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
            this.menu = Some(Menu::Move { ids: target.clone(), at: e.position() });
            cx.notify();
        }));
        let bar = div()
            .h(px(38.))
            .pl(px(12.))
            .pr(px(5.))
            .flex()
            .items_center()
            .gap(px(3.))
            .rounded(px(11.))
            .bg(POPOVER)
            .shadow(vec![ui::ring(SEPARATOR_STRONG, 1.), ui::shadow(rgba(0x00000073), 14., 34.)])
            .text_size(px(12.5))
            .child(div().font_weight(FontWeight::MEDIUM).text_color(TEXT).mr(px(2.)).child(format!("{count} selected")))
            .child(clear)
            .child(div().w(px(1.)).h(px(16.)).mx(px(5.)).bg(SEPARATOR))
            .child(move_to);
        Some(div().absolute().left_0().right_0().bottom(px(16.)).flex().justify_center().child(bar))
    }
}
