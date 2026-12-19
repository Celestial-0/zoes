use super::{Editor, EditorEvent};
use agents::design::editing::Phase;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

/// What the header's save state says, and whether it is a problem.
pub(super) fn save_label(phase: &Phase) -> (&'static str, bool) {
    match phase {
        Phase::Saved => ("Saved", false),
        Phase::Saving => ("Saving…", false),
        Phase::Conflict => ("Not saved · changed elsewhere", true),
        Phase::Disconnected => ("Not saved · offline", true),
        Phase::Failed(_) => ("Couldn't save", true),
    }
}

fn tip(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| Tooltip::new(text).build(window, cx)
}

impl Editor {
    pub(super) fn header(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let (label, problem) = save_label(self.phase());
        let wide = width >= 520.;
        let button = |id: &'static str, glyph: &'static str, name: &'static str, on: bool| {
            let b = ui::icon_button_sized(id, glyph, 24., if on { TEXT_2 } else { TEXT_5 }).tooltip(tip(name));
            if on { b } else { b.cursor_default() }
        };
        let title = div()
            .id("design-title")
            .flex()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .px(px(6.))
            .h(px(26.))
            .rounded(px(7.))
            .cursor_pointer()
            .hover(|s| s.bg(FILL_2))
            .tooltip(tip("Back to Designs"))
            .child(icon("pencil", 13., TEXT_2))
            .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(self.title.clone()))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(EditorEvent::Library)));
        let close = button("design-close", "x", "Close design", true).on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(EditorEvent::Close)));
        let undo = button("design-undo", "undo", "Undo", self.can_undo());
        let undo = if self.can_undo() { undo.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.undo(cx))) } else { undo };
        let redo = button("design-redo", "redo", "Redo", self.can_redo());
        let redo = if self.can_redo() { redo.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.redo(cx))) } else { redo };
        let source = button("design-source", "code", if self.viewing_source { "Show design" } else { "View HTML" }, web::design::SUPPORTED)
            .when(self.viewing_source, |b| b.bg(FILL_3))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_source(window, cx)));
        let export = button("design-export", "arrow-down", "Export HTML", true).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.export(false, cx)));
        let focus = button("design-focus", if self.zoomed { "shrink" } else { "expand" }, if self.zoomed { "Restore" } else { "Focus design" }, true)
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(EditorEvent::Focus)));
        let chat = button("design-chat", "sidebar", "Show or hide chat", true).on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(EditorEvent::Chat)));
        div()
            .h(px(40.))
            .flex_none()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(2.))
            .border_b_1()
            .border_color(SEPARATOR)
            .child(title)
            .child(close)
            .children(self.follow_chip(cx).map(|chip| chip.ml(px(8.))))
            .child(div().flex_1())
            .when(wide || problem, |d| {
                d.child(div().id("design-save-state").mr(px(6.)).text_size(px(12.)).text_color(if problem { FAILED } else { TEXT_3 }).child(label))
            })
            .child(undo)
            .child(redo)
            .child(div().w(px(1.)).h(px(14.)).mx(px(4.)).bg(SEPARATOR))
            .child(source)
            .child(export)
            .child(focus)
            .child(chat)
    }
}

#[cfg(test)]
mod tests {
    use super::{Phase, save_label};

    #[test]
    fn only_a_clean_save_reads_as_saved_and_every_trouble_says_the_work_is_not() {
        assert_eq!(save_label(&Phase::Saved), ("Saved", false));
        assert_eq!(save_label(&Phase::Saving), ("Saving…", false));
        for trouble in [Phase::Conflict, Phase::Disconnected, Phase::Failed("x".into())] {
            let (label, problem) = save_label(&trouble);
            assert!(problem && label != "Saved" && label != "Saving…", "{trouble:?}");
        }
        assert!(save_label(&Phase::Conflict).0.starts_with("Not saved"));
    }
}
