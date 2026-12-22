use super::library::{Card, Grid};
use super::menus::{Side, hung};
use super::{Design, DesignEvent, DragDesigns, Menu};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

/// Room under a preview for its title and its line of details.
pub(super) const CAPTION_H: f32 = 37.;
/// Between a preview and its caption.
pub(super) const CAPTION_GAP: f32 = 8.;
const RADIUS: f32 = 9.;
/// How tall the ellipsis of a card or a folder is, which its menu hangs clear of.
pub(super) const MORE_H: f32 = 24.;
const CARD: &str = "design-card";

/// The line around a card or a tile. On white the usual separator is lost beside a pale page.
pub(super) fn edge() -> Token {
    if is_dark() { SEPARATOR } else { SEPARATOR_STRONG }
}

/// A checkbox in the page's action colour; the caller dresses the empty one for what it sits on.
pub(super) fn tick(on: bool, size: f32) -> Div {
    div()
        .size(px(size))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(size * 0.28))
        .when(on, |d| d.bg(INDIGO).child(icon("check", size * 0.67, ON_INDIGO)))
}

/// A pick's mark over a preview, legible on any picture.
fn pick_mark(on: bool) -> Div {
    tick(on, 18.).border_1().border_color(rgba(0xffffffcc)).when(!on, |d| d.bg(rgba(0x16161688)))
}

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
        let (open, drag_id) = (c.id.clone(), c.id.clone());
        let title = c.title.clone();
        let tip = c.title.clone();
        let details = format!("{} · {}", c.project, c.folder.as_deref().unwrap_or(agents::design::UNFILED));
        let frame = div()
            .absolute()
            .inset_0()
            .rounded(px(RADIUS))
            .map(|d| if picked { d.border_2().border_color(INDIGO) } else { d.border_1().border_color(edge()) })
            .group_hover(CARD, |s| s.border_2().border_color(INDIGO));
        let preview = div()
            .relative()
            .w(px(g.cell))
            .h(px(g.preview_height))
            .flex_none()
            .overflow_hidden()
            .rounded(px(RADIUS))
            .bg(FILL_2)
            .child(match self.thumbs.get(&c.into()) {
                Some(shot) => img(shot).size_full().rounded(px(RADIUS)).into_any_element(),
                None => placeholder(g.cell, g.preview_height).into_any_element(),
            })
            .child(frame)
            .when(self.picks.active(), |d| d.child(div().absolute().top(px(8.)).left(px(8.)).child(pick_mark(picked))));
        let menu = Menu::Move(id.clone());
        let moving = self.menu.as_ref() == Some(&menu);
        let button = ui::glyph_frame(SharedString::from(format!("design-move-{id}")), 23., MORE_H, 7.)
            .when(moving, |d| d.bg(FILL_3))
            .child(icon("more", 14., TEXT_2))
            .tooltip(|window, cx| Tooltip::new("Move to…").build(window, cx));
        let more = div()
            .absolute()
            .top(px(-3.))
            .right_0()
            .child(self.menu_trigger(button, menu, cx))
            .children(moving.then(|| hung(Side::Below, MORE_H, self.move_menu(std::slice::from_ref(&c.id), cx))));
        let caption = div()
            .relative()
            .w_full()
            .h(px(CAPTION_H))
            .px(px(2.))
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(
                div()
                    .when(!self.picks.active(), |d| d.pr(px(22.)))
                    .truncate()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(TEXT)
                    .child(title),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .line_height(px(16.))
                    .text_color(if c.project_available || !is_dark() { TEXT_3 } else { TEXT_4 })
                    .child(div().flex_1().min_w_0().truncate().child(details))
                    .child(div().flex_none().text_size(px(11.)).text_color(TEXT_3).child(crate::util::ago_long(c.updated_at, self.now_ms))),
            )
            .children((!self.picks.active()).then_some(more));
        div()
            .id(SharedString::from(format!("design-card-{id}")))
            .group(CARD)
            .w(px(g.cell))
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(CAPTION_GAP))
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
        } else if modifiers.secondary(cx) || self.picks.active() {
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
