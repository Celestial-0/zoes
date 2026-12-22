use super::drop::Aim;
use super::frame::{Drawing, TabFace};
use super::tab_menu::leaving_view;
use super::{Panels, PanelsEvent};
use crate::slide::Slide;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::Instant;
use theme::*;
use workspace::tree::{Pane, PaneId, Target};
use workspace::{Place, Tab};

pub(super) const GAP: f32 = 2.;
/// The + menu's top: 6px below a 24px + centred in the strip.
pub(super) const MENU_TOP: f32 = 30.;

/// Whether a menu opened from `x` hangs leftward from its trigger: when the trigger sits in the window's right 40%.
pub(super) fn opens_leftward(x: f32, window: f32) -> bool {
    x > window * 0.6
}

/// What a tab drag carries. The held tab draws itself on the strip, so the drag has no preview.
pub(super) struct DragTab;

/// Each of a strip's `n` tabs' left edge and width on screen, in the window; fewer before the strip is first drawn.
pub(super) fn slots(scroll: &ScrollHandle, n: usize) -> Vec<(f32, f32)> {
    let scrolled = f32::from(scroll.offset().x);
    (0..n).map_while(|i| scroll.bounds_for_item(i)).map(|b| (f32::from(b.left()) + scrolled, f32::from(b.size.width))).collect()
}

/// A hovered tab's close, over the end of its label, which fades out under it into the tab's `tint` on the pane's fill.
fn close_over(button: impl IntoElement, tint: Token) -> Div {
    let fade = |solid: Hsla| linear_gradient(90., linear_color_stop(solid.opacity(0.), 0.), linear_color_stop(solid, 0.45));
    let tint: Hsla = tint.into();
    let layer = || div().absolute().inset_0().rounded_r(px(7.));
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(px(44.))
        .flex()
        .items_center()
        .justify_end()
        .pr(px(5.))
        // Over glass the pane has no fill of its own; the window's tint stands in, so the label still fades out.
        .child(layer().bg(fade(if see_through() { WINDOW.into() } else { super::pane_fill() })))
        .child(layer().bg(fade(tint)))
        .child(div().relative().child(button))
}

impl Panels {
    /// Moves tab `from` of `pane` to `to` in the same strip.
    pub(super) fn move_tab(&mut self, pane: PaneId, from: usize, to: usize, cx: &mut Context<Self>) {
        self.edit(cx, |w| w.tree.move_tab(pane, from, Target::Into { pane, index: to }));
        cx.emit(PanelsEvent::Changed);
    }

    fn hover_tab(&mut self, pane: PaneId, i: usize, on: bool, cx: &mut Context<Self>) {
        let strip = self.strips.entry(pane).or_default();
        let hover = on.then(|| strip.scroll.bounds_for_item(i).map(|b| (i, f32::from(b.size.width)))).flatten();
        if on || strip.hover.is_some_and(|(at, _)| at == i) {
            strip.hover = hover;
            cx.notify();
        }
    }

    fn release_tab(&mut self, cx: &mut Context<Self>) {
        // Every left release passes here, a held + menu row's too, whose drop still needs the aim.
        if self.drag.is_none() {
            return;
        }
        let aim = self.aim.take();
        self.at = None;
        let Some((pane, d)) = self.drag.as_mut() else { return };
        let (pane, from) = (*pane, d.from);
        match (d.release(), aim) {
            (Some((from, to)), _) => self.move_tab(pane, from, to, cx),
            (None, Some(Aim::To(to))) => self.move_tab_to(pane, from, to, cx),
            _ => {}
        }
    }

    /// The + menu's search box, emptied and focused as the menu opens; Enter in it opens the first row.
    fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.is_none() {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::t("Search")));
            self._subs.push(cx.subscribe(&search, |this, _, e: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    this.pick_first(cx);
                }
            }));
            self.search = Some(search);
        }
        let Some(search) = self.search.clone() else { return };
        search.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
    }

    /// A + whose menu opens a new tab at `place`, hung from its right edge when it sits in the window's right part.
    pub(super) fn new_tab_controls(&mut self, place: Place, draw: &Drawing, cx: &mut Context<Self>) -> Div {
        let open = self.menu == Some(place);
        let plus = ui::control(div().id("new-tab"))
            .size(px(24.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .when(open, |d| d.bg(FILL_3))
            .when(!open, |d| d.hover(|s| s.bg(FILL_2)))
            .active(|s| s.bg(FILL_3))
            .group("pane-plus")
            .child(icon("plus", 14., if open { TEXT } else { TEXT_2 }).group_hover("pane-plus", |s| s.text_color(TEXT)))
            .when(!open, |d| d.tooltip(|window, cx| Tooltip::new(i18n::t("Open in this pane")).build(window, cx)));
        let plus = ui::popover_trigger(
            plus,
            open,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                this.open_search(window, cx);
                this.menu = Some(place);
                this.tools = None;
                this.menu_right = opens_leftward(e.position.x.into(), window.viewport_size().width.into());
                this.actions = None;
                cx.emit(PanelsEvent::NewTabMenu);
                cx.notify();
            }),
        );
        let still = self.still || cx.reduce_motion();
        let menu = if open {
            let look = self.menu_look(draw.menus.new_tab.as_ref(), cx);
            let menu = ui::menu_pop_in("tab-menu-in", self.tab_menu_view(place, &look, cx), still);
            let right = look.right;
            self.fade.open(place, look);
            Some((right, menu.into_any_element()))
        } else {
            self.fade.leaving(place, Instant::now()).map(|look| (look.right, ui::menu_pop_out("tab-menu-out", leaving_view(look), still).into_any_element()))
        };
        let menu = menu.map(|(right, menu)| if right { ui::dropdown_right(MENU_TOP, menu) } else { ui::dropdown(MENU_TOP, menu) });
        div().relative().flex().flex_none().items_center().child(plus).children(menu)
    }

    /// `pane`'s tabs in worktree `tree`.
    #[expect(clippy::too_many_arguments, reason = "a strip draws from the frame, the pane, its width and the window")]
    pub(super) fn strip_tabs(
        &mut self,
        draw: &Drawing,
        tree: &str,
        pane: &Pane<Tab>,
        faces: Vec<TabFace>,
        compact: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let (p, active, tabs) = (pane.id, pane.active, &pane.tabs);
        let reduce_motion = cx.reduce_motion();
        let strip = self.strips.entry(p).or_default();
        let scroll = strip.scroll.clone();
        // A tab closed or opened since: the hovered index may name another tab now.
        if strip.tabs != tabs.len() {
            strip.hover = None;
        }
        strip.tabs = tabs.len();
        let width = strip.hover.filter(|_| self.drag.is_none());
        let shown = Some((tree.to_string(), active));
        if strip.revealed != shown {
            scroll.scroll_to_item(active);
            strip.revealed = shown;
        }
        let slots = (self.drag.is_some() || self.row.is_some()).then(|| slots(&scroll, tabs.len()));
        if let Some(slots) = &slots {
            self.slots.insert(p, slots.clone());
        }
        if let (Some((_, d)), Some(slots)) = (self.drag.as_mut().filter(|(at, _)| *at == p), slots) {
            // gpui ends a drag on any mouse up, even one the strip never sees; a hold outliving it would keep its tab lifted.
            if !d.lay(slots) || !(d.released || cx.has_active_drag()) {
                self.drag = None;
                window.request_animation_frame();
            } else if d.ease(Instant::now(), reduce_motion) {
                window.request_animation_frame();
            } else if d.released {
                self.drag = None;
                window.request_animation_frame();
            }
        }
        let drag = self.drag.as_ref().filter(|(at, _)| *at == p).map(|(_, d)| d);
        let held = drag.and_then(Slide::held);
        let away = drag.is_some_and(|d| d.away);
        let offsets = drag.map(|d| d.offsets.clone()).unwrap_or_default();
        let items: Vec<_> = tabs
            .iter()
            .zip(faces)
            .enumerate()
            .map(|(i, (tab, face))| {
                let lifted = held == Some(i);
                let selected = i == active;
                let bare = compact && !selected;
                let TabFace { lead, closable } = face;
                let button = ui::control(div().id(("close-tab", i)))
                    .size(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(|s| s.bg(FILL_3))
                    .group("pane-close")
                    .child(icon("x", 11., TEXT_3).group_hover("pane-close", |s| s.text_color(TEXT)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.strips.entry(p).or_default().hover = None;
                        cx.emit(PanelsEvent::Close(p, i));
                    }));
                let shows_close = closable && !bare;
                let hovered = width.filter(|(at, _)| *at == i && shows_close).map(|(_, w)| w);
                let doc = match tab {
                    Tab::Doc(d) => Some(d.clone()),
                    Tab::Term(_) | Tab::Web(_) | Tab::Design { .. } | Tab::Panel(_) => None,
                };
                let menu_tab = tab.clone();
                let tab = ui::control(div().id(("tab", i)))
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .pl(px(8.))
                    .pr(px(8.))
                    .cursor_pointer()
                    .child(lead.view(bare).flex_1().min_w_0())
                    .on_click(cx.listener(move |_, ev: &ClickEvent, _, cx| {
                        let pin = doc.clone().filter(|_| ev.click_count() > 1);
                        cx.emit(PanelsEvent::Select { pane: p, tab: i, pin });
                    }))
                    .on_drag(DragTab, {
                        let this = cx.weak_entity();
                        move |_, grab, window, cx| {
                            let pointer = f32::from(window.mouse_position().x);
                            this.update(cx, |this, cx| {
                                this.drag = Some((p, Slide::new(i, grab.x.into(), pointer, GAP)));
                                cx.emit(PanelsEvent::Grab(p, i));
                            })
                            .ok();
                            cx.new(|_| EmptyView)
                        }
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |_, e: &MouseDownEvent, _, cx| cx.emit(PanelsEvent::TabMenu(p, menu_tab.clone(), e.position))),
                    );
                let visual = div()
                    .id(("tab-face", i))
                    .group("term-tab")
                    .relative()
                    .left(px(offsets.get(i).copied().unwrap_or(0.)))
                    .h(px(28.))
                    .w_full()
                    .flex()
                    .items_center()
                    .rounded(px(7.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .whitespace_nowrap()
                    .when(selected, |d| d.bg(FILL_3).text_color(TEXT))
                    .when(!selected, |d| d.text_color(TEXT_2).hover(|s| s.bg(FILL_1).text_color(TEXT_BODY)))
                    .when(lifted && away, |d| d.opacity(0.35))
                    // Else the bar's drag_area moves the window, which takes the mouse before the tab's drag can start.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Middle, cx.listener(move |_, _: &MouseDownEvent, _, cx| cx.emit(PanelsEvent::Close(p, i))))
                    .on_hover(cx.listener(move |this, on: &bool, _, cx| this.hover_tab(p, i, *on, cx)))
                    .child(tab)
                    .when(hovered.is_some(), |d| d.child(close_over(button, if selected { FILL_3 } else { FILL_1 })));
                // The slot holds the tab's place while it slides, so the strip can measure where tabs sit; deferred, the held tab draws over the rest.
                // Held at its width while hovered, so the close lies over the label's end rather than widening the tab.
                let slot = div().min_w_0().max_w(px(240.)).h_full().flex().items_center();
                slot.map(|d| match hovered {
                    Some(w) => d.flex_none().w(px(w)),
                    None => d.flex_initial(),
                })
                .child(if lifted { deferred(visual).into_any_element() } else { visual.into_any_element() })
            })
            .collect();
        // As f32: Pixels orders -0 below 0, so a strip that can't scroll would show its right fade.
        let (offset, max) = (f32::from(scroll.offset().x), f32::from(scroll.max_offset().x));
        let fade = |left: bool| {
            let solid = super::pane_fill();
            let (solid, clear) = (solid, solid.opacity(0.));
            let (from, to) = if left { (solid, clear) } else { (clear, solid) };
            div().absolute().top_0().bottom_0().w(px(24.)).when(left, |d| d.left_0()).when(!left, |d| d.right_0()).bg(linear_gradient(
                90.,
                linear_color_stop(from, 0.),
                linear_color_stop(to, 1.),
            ))
        };
        let strip = div()
            .id("tab-strip")
            .track_scroll(&scroll)
            .overflow_x_scroll()
            .h_full()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(GAP))
            .on_drag_move(cx.listener(move |this, e: &DragMoveEvent<DragTab>, _, cx| {
                let pointer = f32::from(e.event.position.x);
                // A drag move comes every frame, moved or not; notifying on each would redraw forever.
                if let Some((_, d)) = this.drag.as_mut().filter(|(at, d)| *at == p && d.pointer != pointer) {
                    d.pointer = pointer;
                    cx.notify();
                }
            }))
            .capture_any_mouse_up(cx.listener(|this, e: &MouseUpEvent, _, cx| {
                if e.button == MouseButton::Left {
                    this.release_tab(cx);
                }
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.release_tab(cx)))
            .children(items);
        div()
            .relative()
            .flex()
            .flex_initial()
            .min_w_0()
            .h_full()
            .child(strip)
            .when(offset < 0., |d| d.child(fade(true)))
            .when(offset > -max, |d| d.child(fade(false)))
            .children(self.tab_actions(tree, p, tabs, draw.menus.actions.as_ref(), cx))
    }
}

#[cfg(test)]
mod tests {
    use super::opens_leftward;

    #[test]
    fn a_menu_hangs_leftward_only_from_a_trigger_in_the_right_two_fifths() {
        assert!(!opens_leftward(500., 1000.) && !opens_leftward(600., 1000.));
        assert!(opens_leftward(601., 1000.));
    }
}
