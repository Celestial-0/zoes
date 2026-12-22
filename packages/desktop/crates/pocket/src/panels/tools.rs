use super::strip::MENU_TOP;
use super::tab_face::{panel_icon, panel_label};
use super::{Panels, PanelsEvent};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use workspace::Panel;
use workspace::tree::{PaneId, Rect};

const TOOLS: [Panel; 6] = [Panel::Terminal, Panel::Browser, Panel::Files, Panel::Changes, Panel::PullRequest, Panel::Simulator];

/// A tile's width: two sit in a row of the menu. Off a Mac its key reads "Ctrl+Shift+4", not "⌘⇧4".
const TILE_W: f32 = if cfg!(target_os = "macos") { 168. } else { 220. };

/// How far a pane's edge may sit from the main area's and still touch it.
const TOLERANCE: f32 = 1.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ToolTarget {
    Split(PaneId),
    Into(PaneId),
}

/// The pane in the main area's top-right corner.
pub(super) fn corner(layout: &[(PaneId, Rect)], bounds: Rect) -> Option<PaneId> {
    let touches = |a: f32, b: f32| (a - b).abs() <= TOLERANCE;
    layout.iter().find(|(_, r)| touches(r.x + r.w, bounds.x + bounds.w) && touches(r.y, bounds.y)).map(|(p, _)| *p)
}

/// Where a tool goes: beside a lone drawn pane that has `room` to split, else into the corner pane.
pub(super) fn tool_target(drawn: usize, corner: PaneId, room: bool) -> ToolTarget {
    if drawn == 1 && room { ToolTarget::Split(corner) } else { ToolTarget::Into(corner) }
}

impl Panels {
    pub(super) fn tools_button(&mut self, p: PaneId, cx: &mut Context<Self>) -> Option<Div> {
        let w = self.workspaces.read(cx).get(self.tree()?)?;
        corner(&w.tree.drawn_layout(self.bounds), self.bounds).filter(|c| *c == p)?;
        let open = self.tools == Some(p);
        let button = ui::control(div().id("tools"))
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
            .group("pane-tools")
            .child(icon("layout-grid", 13., if open { TEXT } else { TEXT_2 }).group_hover("pane-tools", |s| s.text_color(TEXT)))
            .when(!open, |d| d.tooltip(|window, cx| Tooltip::new(i18n::t("Tools")).build(window, cx)));
        let button = ui::popover_trigger(
            button,
            open,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                (this.tools, this.menu, this.actions) = (Some(p), None, None);
                cx.notify();
            }),
        );
        let menu = open.then(|| ui::dropdown_right(MENU_TOP, ui::menu_in("tools-menu-in", self.tools_menu(p, cx))));
        Some(div().relative().flex().flex_none().items_center().child(button).children(menu))
    }

    pub(crate) fn open_tools(&mut self, cx: &mut Context<Self>) {
        let Some(w) = self.tree().and_then(|t| self.workspaces.read(cx).get(t)) else { return };
        self.tools = corner(&w.tree.drawn_layout(self.bounds), self.bounds);
        cx.notify();
    }

    fn tools_menu(&self, pane: PaneId, cx: &mut Context<Self>) -> Stateful<Div> {
        let tree = self.tree().and_then(|t| self.workspaces.read(cx).get(t));
        let tiles: Vec<Stateful<Div>> = TOOLS
            .into_iter()
            .map(|panel| {
                let open = panel.is_tab() && tree.is_some_and(|w| w.panel_tab(panel).is_some());
                let key = crate::settings::hint(&crate::actions::TogglePanel(panel.key()), cx);
                div()
                    .id(("tool", panel.key() as usize))
                    .h(px(32.))
                    .w(px(TILE_W))
                    .px(px(8.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(7.))
                    .text_size(px(12.5))
                    .text_color(TEXT)
                    .cursor_pointer()
                    .bg(FILL_1)
                    .hover(|s| s.bg(FILL_2))
                    .active(|s| s.bg(FILL_3))
                    .child(icon(panel_icon(panel), 14., TEXT_2))
                    .child(div().flex_1().min_w_0().truncate().child(panel_label(panel)))
                    .child(
                        div().flex().flex_none().items_center().gap(px(8.)).children(open.then(|| ui::dot(6., SUCCESS))).children(key.as_deref().map(ui::kbd)),
                    )
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(PanelsEvent::Tool(panel, pane))))
            })
            .collect();
        ui::pop(div().id("tools-menu"))
            .occlude()
            .w(px(2. * TILE_W + 4. + 16.))
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().px(px(8.)).pt(px(2.)).pb(px(4.)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT_3).child(i18n::t("TOOLS")))
            .child(div().flex().flex_wrap().gap(px(4.)).children(tiles))
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.tools = None;
                cx.notify();
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::{ToolTarget, corner, tool_target};
    use workspace::tree::Rect;

    const AREA: Rect = Rect { x: 10., y: 40., w: 1000., h: 600. };

    fn at(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x: AREA.x + x, y: AREA.y + y, w, h }
    }

    #[test]
    fn a_lone_pane_is_the_corner() {
        assert_eq!(corner(&[(3, AREA)], AREA), Some(3));
    }

    #[test]
    fn side_by_side_the_right_pane_is_the_corner() {
        let layout = [(0, at(0., 0., 500., 600.)), (1, at(500., 0., 500., 600.))];
        assert_eq!(corner(&layout, AREA), Some(1));
    }

    #[test]
    fn with_the_right_column_split_the_top_right_pane_is_the_corner() {
        let layout = [(0, at(0., 0., 500., 600.)), (1, at(500., 300., 500., 300.)), (2, at(500., 0., 500., 300.))];
        assert_eq!(corner(&layout, AREA), Some(2));
    }

    #[test]
    fn a_pane_within_a_pixel_of_the_corner_still_touches_it() {
        assert_eq!(corner(&[(0, at(0., 0.9, 999.1, 599.))], AREA), Some(0));
        assert_eq!(corner(&[(0, at(0., 2., 1000., 598.))], AREA), None);
    }

    #[test]
    fn no_pane_in_the_corner_means_no_corner() {
        assert_eq!(corner(&[], AREA), None);
        assert_eq!(corner(&[(0, at(0., 0., 500., 600.))], AREA), None);
    }

    #[test]
    fn a_tool_splits_off_a_lone_drawn_pane_that_has_room() {
        assert_eq!(tool_target(1, 4, true), ToolTarget::Split(4));
    }

    #[test]
    fn a_tool_goes_into_the_corner_pane_when_panes_are_shared_or_there_is_no_room() {
        assert_eq!([tool_target(1, 4, false), tool_target(2, 4, true), tool_target(3, 4, false)], [ToolTarget::Into(4); 3]);
    }
}
