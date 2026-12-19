use super::{Design, DesignEvent, Dialog, Menu};
use crate::board::parts::{head_button, kbd};
use gpui_kit::component::input::Input;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;
use theme::*;

/// Under this width the toolbar keeps its icons and drops their words.
const COMPACT_BELOW: f32 = 560.;

impl Design {
    /// The header's two halves: Back, the title and the search field, then Filter and New folder.
    pub(crate) fn bar(&self, cx: &mut Context<Self>) -> (Div, Div) {
        let compact = self.width > 0. && self.width < COMPACT_BELOW;
        let has = !self.filters.query.is_empty();
        let trailing = if has {
            ui::icon_button_sized("design-search-clear", "x", 18., TEXT_3)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.clear_search(window, cx)))
                .into_any_element()
        } else {
            kbd("/").into_any_element()
        };
        let field = div()
            .id("design-search-field")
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
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.focus_search(window, cx)));
        let back = ui::icon_button_sized("design-back", "arrow-left", 24., TEXT_2)
            .tooltip(|window, cx| Tooltip::new("Back").build(window, cx))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DesignEvent::Leave)));
        let title = div()
            .ml(px(6.))
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(if compact { 8. } else { 12. }))
            .child(back)
            .child(div().flex_none().text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::SEMIBOLD).child("Designs"))
            .child(field);
        let right = div().flex().items_center().gap(px(2.)).child(self.filter_button(compact, cx)).child(self.new_folder_button(compact, cx));
        (title, right)
    }

    fn filter_button(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let open = self.menu == Some(Menu::Filter);
        let active = !self.filters.projects.is_empty();
        let button = head_button("design-filter", "filter", "Filter", Some("F"), open || active, compact);
        let trigger = ui::popover_trigger(
            button,
            open,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.menu = Some(Menu::Filter);
                cx.notify();
            }),
        );
        div().relative().child(trigger).children(open.then(|| ui::dropdown_right(36., self.filter_menu(cx))))
    }

    fn new_folder_button(&self, compact: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        head_button("design-new-folder", "folder-plus", "New folder", None, false, compact)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_dialog(Dialog::New { designs: Vec::new() }, window, cx)))
    }

    /// The projects the filter holds, each as a chip that takes it away; a row of its own only while there are any.
    pub(super) fn filter_chips(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.filters.projects.is_empty() {
            return None;
        }
        let chips: Vec<_> = self
            .filters
            .projects
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let name = self.names.get(id).cloned().unwrap_or_else(|| "Project unavailable".to_string());
                let target = id.clone();
                div()
                    .h(px(26.))
                    .pl(px(10.))
                    .pr(px(4.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .rounded(px(13.))
                    .bg(FILL_2)
                    .border_1()
                    .border_color(SEPARATOR)
                    .text_size(px(12.5))
                    .text_color(TEXT)
                    .child(icon("folder", 12., TEXT_3))
                    .child(name)
                    .child(
                        ui::icon_button_sized(("design-chip-x", i), "x", 18., TEXT_3)
                            .tooltip(|window, cx| Tooltip::new("Remove filter").build(window, cx))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_project(&target, cx))),
                    )
            })
            .collect();
        Some(
            div().flex_none().px(px(20.)).pt(px(10.)).flex().flex_wrap().items_center().gap(px(6.)).children(chips).child(
                crate::board::parts::bar_button("design-chips-clear", ui::Variant::Ghost, None, "Clear")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_projects(cx))),
            ),
        )
    }
}
