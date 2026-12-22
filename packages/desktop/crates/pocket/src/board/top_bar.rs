use super::parts::{kbd, slot_meter};
use super::{Board, BoardEvent, Menu};
use gpui_kit::component::input::Input;
use gpui_kit::*;
use theme::*;

impl Board {
    pub(super) fn board_bar(&self, compact: bool, cx: &mut Context<Self>) -> (Div, Div) {
        let has = !self.filters.query.is_empty();
        let trailing = if has {
            ui::icon_button_sized("board-search-clear", "x", 18., TEXT_3)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.search.update(cx, |s, cx| {
                        s.set_value("", window, cx);
                        s.focus(window, cx);
                    });
                }))
                .into_any_element()
        } else {
            kbd("/").into_any_element()
        };
        let field = div()
            .id("board-search-field")
            .flex_1()
            .min_w_0()
            .max_w(px(300.))
            .h(px(32.))
            .pl(px(11.))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(16.))
            .cursor_text()
            .bg(if self.searching { SURFACE } else { FILL_2 })
            .border_1()
            .border_color(if self.searching { ACCENT_RING } else { SEPARATOR })
            .child(icon("search", 13., if has { TEXT_2 } else { TEXT_3 }))
            .child(div().flex_1().min_w_0().text_size(px(13.)).child(Input::new(&self.search).appearance(false).p_0()))
            .child(trailing)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                if !this.searching {
                    this.set_search(true, window, cx);
                }
            }));
        let title = div()
            .ml(px(6.))
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(if compact { 8. } else { 16. }))
            .child(div().flex_none().text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::SEMIBOLD).child(i18n::t("Board")))
            .child(field);
        let meter = slot_meter(self.busy, self.tickets.limit)
            .id("board-slot-meter")
            .cursor_pointer()
            .hover(|d| d.bg(FILL_2))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::ToggleMenu(Menu::Display))));
        let right = div()
            .flex()
            .items_center()
            .gap(px(if compact { 4. } else { 8. }))
            .children((!compact).then_some(meter))
            .child(self.board_tools(compact, cx))
            .child(self.new_button(compact, cx));
        (title, right)
    }

    pub(super) fn set_search(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.searching = open;
        if open {
            self.search.update(cx, |s, cx| s.focus(window, cx));
        } else {
            self.filters.query.clear();
            self.search.update(cx, |s, cx| s.set_value("", window, cx));
            cx.emit(BoardEvent::Changed);
            cx.emit(BoardEvent::FocusRoot);
        }
        cx.notify();
    }
}
