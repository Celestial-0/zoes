use super::library::{Card, Grid};
use super::{Design, DesignEvent, DragDesigns, Menu};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

/// Room under a preview for its title and its line of details.
pub(super) const CAPTION_H: f32 = 50.;

/// A page's outline drawn as grey bars, in the preview's place: no web view is made for a card.
fn placeholder(width: f32, height: f32) -> Div {
    let bar = |w: f32, h: f32| div().w(relative(w)).h(px(h)).rounded(px(3.)).bg(FILL_3);
    let pad = (width * 0.1).max(8.);
    div()
        .size_full()
        .p(px(pad))
        .flex()
        .flex_col()
        .gap(px((height * 0.045).max(3.)))
        .child(bar(0.45, (height * 0.07).max(4.)))
        .child(bar(0.9, (height * 0.035).max(3.)))
        .child(bar(0.78, (height * 0.035).max(3.)))
        .child(div().flex_1().w_full().rounded(px(4.)).bg(FILL_2))
}

impl Design {
    pub(super) fn design_card(&self, c: &Card, g: &Grid, cx: &mut Context<Self>) -> Stateful<Div> {
        let picked = self.picks.contains(&c.id);
        let id = c.id.clone();
        let (open, drag_id, menu_id) = (c.id.clone(), c.id.clone(), c.id.clone());
        let title = c.title.clone();
        let tip = c.title.clone();
        let details = match &c.folder {
            Some(folder) => format!("{} · {}", c.project, folder),
            None => c.project.clone(),
        };
        let preview = div()
            .relative()
            .w(px(g.cell))
            .h(px(g.preview_height))
            .flex_none()
            .overflow_hidden()
            .rounded(px(9.))
            .bg(SURFACE)
            .shadow(vec![ui::ring(if picked { ACCENT } else { SEPARATOR }, if picked { 2. } else { 1. })])
            .child(match self.record(&c.id).and_then(|r| self.thumbs.get(&super::thumbs::Key::new(&super::pane::host_of(r), &r.id, r.content_rev))) {
                Some(shot) => img(shot).size_full().into_any_element(),
                None => placeholder(g.cell, g.preview_height).into_any_element(),
            })
            .when(self.selecting || picked, |d| d.child(div().absolute().top(px(8.)).left(px(8.)).child(ui::checkbox(picked))));
        let more = ui::icon_button_sized(SharedString::from(format!("design-move-{id}")), "folder", 22., TEXT_3)
            .tooltip(|window, cx| Tooltip::new("Move to…").build(window, cx))
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.menu = Some(Menu::Move { ids: vec![menu_id.clone()], at: e.position() });
                cx.notify();
            }));
        let caption = div()
            .w_full()
            .h(px(CAPTION_H))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(title))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .text_color(if c.project_available { TEXT_3 } else { TEXT_4 })
                    .child(div().flex_1().min_w_0().truncate().child(details))
                    .child(div().flex_none().text_color(TEXT_4).child(crate::util::ago_long(c.updated_at, self.now_ms)))
                    .child(more),
            );
        div()
            .id(SharedString::from(format!("design-card-{id}")))
            .w(px(g.cell))
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(8.))
            .cursor_pointer()
            .child(preview)
            .child(caption)
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| this.click_card(&open, &e.modifiers(), cx)))
            .on_drag(DragDesigns { ids: Vec::new(), title: c.title.clone() }, {
                let this = cx.entity().downgrade();
                move |drag, _, _, cx| {
                    let ids = this.upgrade().map(|d| d.read(cx).drag_ids(&drag_id)).unwrap_or_default();
                    cx.new(|_| DragDesigns { ids, title: drag.title.clone() })
                }
            })
    }

    /// What a press on a card does: open it, pick it, or pick up to it.
    fn click_card(&mut self, id: &str, modifiers: &Modifiers, cx: &mut Context<Self>) {
        let visible: Vec<String> = self.view.visible_ids().into_iter().map(str::to_string).collect();
        let visible: Vec<&str> = visible.iter().map(String::as_str).collect();
        if modifiers.shift {
            self.picks.range_to(&visible, id);
        } else if modifiers.secondary(cx) || self.selecting {
            self.picks.toggle(id);
        } else {
            return cx.emit(DesignEvent::Open(id.to_string()));
        }
        cx.notify();
    }

    /// The designs a drag of `id` takes along: the whole pick when `id` is in it.
    fn drag_ids(&self, id: &str) -> Vec<String> {
        self.picks.drag_set(&self.view.visible_ids(), id)
    }
}
