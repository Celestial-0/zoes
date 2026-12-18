use crate::actions::ToggleSidePanel;
use crate::desktop::{Desktop, caption};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use store::SideTab;
use theme::*;

const PAD: f32 = 6.;
const TABS: [(SideTab, &str); 2] = [(SideTab::Sessions, "Sessions"), (SideTab::Ports, "Ports")];

impl Desktop {
    /// The dock's tabs, its close button, and the caption buttons while it holds them.
    pub(super) fn side_header(&self, cx: &mut Context<Self>) -> Div {
        let shown = self.side_panel.shown.tab;
        let tabs = TABS.into_iter().map(|(tab, label)| {
            let on = tab == shown;
            div()
                .id(label)
                .h(px(28.))
                .px(px(9.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(8.))
                .cursor_pointer()
                .whitespace_nowrap()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .map(|d| if on { d.bg(FILL_2).text_color(TEXT) } else { d.text_color(TEXT_3).hover(|s| s.bg(FILL_1).text_color(TEXT_BODY)) })
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_side_tab(tab, cx)))
        });
        let close = ui::control(div().id("side-panel-close"))
            .group("side-panel-close")
            .size(px(24.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|s| s.bg(FILL_2))
            .active(|s| s.bg(FILL_3))
            .child(icon("x", 13., TEXT_2).group_hover("side-panel-close", |s| s.text_color(TEXT)))
            .tooltip(|window, cx| Tooltip::new("Close side panel").build(window, cx))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_side_panel(&ToggleSidePanel, window, cx)));
        div()
            .h(px(40.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(PAD))
            .border_b_1()
            .border_color(SEPARATOR)
            .children(tabs)
            .child(caption::drag_space(div().flex_1().self_stretch()))
            .child(close)
            .children(self.side_panel.holds_caption().then(caption::in_bar).flatten().map(|c| c.self_stretch().mr(px(-PAD))))
    }
}
