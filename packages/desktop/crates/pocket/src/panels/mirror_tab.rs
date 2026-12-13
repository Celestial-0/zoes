use super::frame::{Mirror, TabFile};
use super::{Panels, PanelsEvent};
use gpui_kit::*;
use theme::*;
use workspace::Tab;
use workspace::tree::PaneId;

impl Panels {
    /// A panel's preview as a tab after the panel's: a double click keeps the file in a tab of its own, the close ends the preview, a right click offers both and the file's actions.
    pub(super) fn mirror_tab(&self, pane: PaneId, m: Mirror, file: Option<&TabFile>, cx: &mut Context<Self>) -> Stateful<Div> {
        let Mirror { doc, lead, close, keep } = m;
        let tab = Tab::Doc(doc);
        let menu = self.actions.as_ref().filter(|(p, t, _)| *p == pane && *t == tab).map(|(_, _, at)| {
            // `run` updates Desktop, which updates Panels: run inside a Panels listener, that would update Panels while it is updating.
            let row = |id: &'static str, icon: &str, label: &str, run: super::frame::Click, cx: &mut Context<Self>| {
                let this = cx.weak_entity();
                ui::menu_row(id, icon, label, None).on_click(move |e, window, cx| {
                    _ = this.update(cx, |this, cx| {
                        this.actions = None;
                        cx.notify();
                    });
                    run(e, window, cx);
                })
            };
            let open = vec![row("mirror-keep", "external", "Open in tab", keep.clone(), cx)];
            let shut = vec![row("mirror-menu-close", "x", "Close", close.clone(), cx)];
            self.actions_menu([open, self.file_rows(&tab, file, cx), shut], *at, cx)
        });
        let close_button = ui::control(div().id("mirror-close"))
            .size(px(18.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(5.))
            .cursor_pointer()
            .hover(|s| s.bg(FILL_2))
            .child(icon("x", 11., TEXT_3))
            .on_click(move |e, window, cx| {
                cx.stop_propagation();
                close(e, window, cx);
            });
        div()
            .id("mirror-tab")
            .h(px(28.))
            .min_w(px(80.))
            .max_w(px(240.))
            .flex()
            .flex_initial()
            .items_center()
            .gap(px(4.))
            .pl(px(8.))
            .pr(px(5.))
            .rounded(px(7.))
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .bg(FILL_3)
            .text_color(TEXT)
            .cursor_pointer()
            // Else the bar's drag_area moves the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, cx.listener(move |_, e: &MouseDownEvent, _, cx| cx.emit(PanelsEvent::TabMenu(pane, tab.clone(), e.position))))
            .child(lead.view(false).flex_1().min_w_0())
            .child(close_button)
            .children(menu)
            .on_click(move |e, window, cx| {
                if e.click_count() > 1 {
                    keep(e, window, cx);
                }
            })
    }
}
