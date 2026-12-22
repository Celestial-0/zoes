use super::menus::{Side, hung};
use super::{Design, Menu};
use crate::board::parts::bar_button;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use ui::Variant;

const BUTTON_H: f32 = 26.;
const BAR_H: f32 = 38.;

impl Design {
    /// The picked designs that are on screen, in the order shown: the only ones a bulk change may reach.
    pub(super) fn picked_visible(&self) -> Vec<String> {
        self.picks.targets(&self.view.visible_ids())
    }

    pub(super) fn bulk_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        // `Picks::keep` drops what leaves the screen, so every pick is one shown.
        let count = self.picks.picked.len();
        if count == 0 {
            return None;
        }
        let clear = ui::glyph_frame("design-bulk-clear", 22., 22., 7.)
            .child(icon("x", 14., TEXT_2))
            .tooltip(|window, cx| Tooltip::new("Clear selection").build(window, cx))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.picks.clear();
                cx.notify();
            }));
        let open = self.menu == Some(Menu::MovePicked);
        let button = bar_button("design-bulk-move", Variant::Ghost, Some("folder"), "Move to…")
            .h(px(BUTTON_H))
            .gap(px(6.))
            .font_weight(FontWeight::NORMAL)
            .text_color(TEXT)
            .when(open, |d| d.bg(FILL_3));
        // As tall as the bar, so the menu hangs clear of the bar and not just of the button in it.
        let move_to = div()
            .relative()
            .h(px(BAR_H))
            .flex()
            .items_center()
            .child(self.menu_trigger(button, Menu::MovePicked, cx))
            .children(open.then(|| hung(Side::Above, BAR_H, self.move_menu(&self.picked_visible(), cx))));
        let bar = div()
            .h(px(BAR_H))
            .pl(px(12.))
            .pr(px(5.))
            .flex()
            .items_center()
            .gap(px(3.))
            .rounded(px(11.))
            .bg(POPOVER)
            .shadow(vec![ui::ring(SEPARATOR_STRONG, 1.), ui::shadow(rgba(0x00000073), 14., 34.)])
            .text_size(px(12.5))
            .child(div().text_color(TEXT).child(format!("{count} selected")))
            .child(clear)
            .child(div().w(px(1.)).h(px(15.)).mx(px(3.)).bg(SEPARATOR))
            .child(move_to);
        Some(div().absolute().left_0().right_0().bottom(px(16.)).flex().justify_center().child(bar))
    }
}
