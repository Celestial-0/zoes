use super::library::{COMPACT, NARROW};
use super::{Design, DesignEvent, Dialog, Menu};
use crate::board::parts::kbd;
use gpui_kit::component::input::Input;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

fn bar_control(id: &'static str, glyph: &'static str, label: &'static str, ink: Token, compact: bool) -> Stateful<Div> {
    ui::text_control(id, 26., if compact { 8. } else { 10. })
        .gap(px(6.))
        .rounded(px(8.))
        .text_size(px(12.))
        .text_color(ink)
        .child(icon(glyph, 14., ink))
        .children((!compact).then_some(label))
}

impl Design {
    pub(crate) fn bar(&self, cx: &mut Context<Self>) -> (Div, Div) {
        let compact = self.width <= NARROW;
        let bare = self.width <= COMPACT;
        let has = !self.filters.query.is_empty();
        let trailing = if !has {
            (!bare).then(|| kbd("/").into_any_element())
        } else {
            let clear = ui::icon_button_sized("design-search-clear", "x", 18., TEXT_3)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.clear_search(window, cx)));
            Some(clear.into_any_element())
        };
        let field = div()
            .id("design-search-field")
            .when(!compact, |d| d.ml(px(8.)))
            .flex_1()
            .min_w_0()
            .max_w(px(300.))
            .h(px(32.))
            .pl(px(12.))
            .pr(px(12.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(16.))
            .cursor_text()
            .bg(if self.searching { SURFACE } else { FILL_2 })
            .border_1()
            .border_color(SEPARATOR)
            // A border, not a ring shadow, which would paint under the field's translucent fill.
            .when(self.searching, |d| {
                d.relative().child(div().absolute().inset(px(-3.)).rounded(px(18.)).border_2().border_color(Hsla::from(INDIGO).opacity(0.27)))
            })
            .child(icon("search", 14., if has { TEXT_2 } else { TEXT_3 }))
            .child(div().flex_1().min_w_0().text_size(px(13.)).child(Input::new(&self.search).appearance(false).p_0()))
            .children(trailing)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.focus_search(window, cx)));
        let back = ui::icon_button_sized("design-back", "arrow-left", 26., TEXT_2)
            .tooltip(|window, cx| Tooltip::new("Back").build(window, cx))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DesignEvent::Leave)));
        let title = div()
            .ml(px(-2.))
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(back)
            .children((!bare).then(|| div().flex_none().text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::SEMIBOLD).child("Designs")))
            .child(field);
        let (end, gap) = if compact { (-5., 4.) } else { (4., 8.) };
        let right = div().mr(px(end)).flex().items_center().gap(px(gap)).child(self.filter_button(compact, cx)).child(self.new_folder_button(compact, cx));
        (title, right)
    }

    fn filter_button(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let open = self.menu == Some(Menu::Filter);
        let active = !self.filters.projects.is_empty();
        let button = bar_control("design-filter", "filter", "Filter", TEXT_BODY, compact)
            .when(open || active, |d| d.bg(FILL_3).text_color(TEXT))
            .hover(|s| s.bg(FILL_3).text_color(TEXT))
            .active(|s| s.bg(FILL_4))
            .tooltip(|window, cx| Tooltip::new("Filter by project · F").build(window, cx));
        let trigger = ui::popover_trigger(
            button,
            open,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.menu = Some(Menu::Filter);
                cx.notify();
            }),
        );
        div().relative().child(trigger).children(open.then(|| ui::dropdown_right(34., self.filter_menu(cx))))
    }

    fn new_folder_button(&self, compact: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        bar_control("design-new-folder", "folder-plus", "New folder", ON_PRIMARY, compact)
            .bg(PRIMARY)
            .font_weight(FontWeight::SEMIBOLD)
            .hover(|s| s.opacity(0.92))
            .active(|s| s.opacity(0.85))
            .when(compact, |d| d.tooltip(|window, cx| Tooltip::new("New folder").build(window, cx)))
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
                ui::control(div().id(("design-chip", i)))
                    .h(px(26.))
                    .pl(px(8.))
                    .pr(px(6.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .rounded(px(7.))
                    .bg(FILL_3)
                    .text_color(TEXT)
                    .cursor_pointer()
                    .hover(|s| s.bg(FILL_4))
                    .child(name)
                    .child(div().size(px(18.)).flex().flex_none().items_center().justify_center().child(icon("x", 16., TEXT_3)))
                    .tooltip(|window, cx| Tooltip::new("Remove filter").build(window, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_project(&target, cx)))
            })
            .collect();
        Some(
            div()
                .flex_none()
                .px(px(self.inset().min(18.)))
                .py(px(8.))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .border_b_1()
                .border_color(HAIRLINE)
                .text_size(px(12.))
                .text_color(TEXT_3)
                .child("Project")
                .children(chips)
                .child(
                    crate::board::parts::bar_button("design-chips-clear", ui::Variant::Ghost, None, "Clear")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_projects(cx))),
                ),
        )
    }
}
