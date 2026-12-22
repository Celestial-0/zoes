use super::{Editor, EditorEvent};
use agents::design::editing::Phase;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

/// What the strip's save state says, and whether it is a problem: the footer says which and what to do about it.
pub(super) fn save_label(phase: &Phase) -> (&'static str, bool) {
    match phase {
        Phase::Saved => ("Saved", false),
        Phase::Saving => ("Saving…", false),
        Phase::Conflict | Phase::Disconnected | Phase::Failed(_) => ("Not saved", true),
    }
}

/// What of the strip's controls a pane has room for beside its tab. Undo, redo and Export always stay.
#[derive(Debug, PartialEq, Eq)]
struct Room {
    /// The save state and the way back's word; a save that failed shows in any width.
    quiet: bool,
    export_word: bool,
    /// The way back and the source.
    all: bool,
}

fn room(width: f32) -> Room {
    Room { quiet: width > 650., export_word: width > 510., all: width > 340. }
}

pub(super) fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |window, cx| Tooltip::new(text.clone()).build(window, cx)
}

fn glyph(id: &'static str, name: &'static str, says: &'static str) -> Stateful<Div> {
    ui::glyph_frame(id, 26., 26., 7.).child(icon(name, 14., TEXT_2)).tooltip(tip(says))
}

/// A button with nothing to do now: dimmed, and it takes no press.
fn idle(id: &'static str, name: &'static str, says: &'static str) -> Stateful<Div> {
    div().id(id).size(px(26.)).flex_none().flex().items_center().justify_center().child(icon(name, 14., TEXT_6)).tooltip(tip(says))
}

fn worded(id: &'static str, name: &'static str, word: Option<&'static str>, says: &'static str) -> Stateful<Div> {
    ui::control(div().id(id))
        .h(px(26.))
        .px(px(if word.is_some() { 8. } else { 6. }))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .rounded(px(7.))
        .cursor_pointer()
        .hover(|s| s.bg(FILL_3))
        .active(|s| s.bg(FILL_4))
        .text_size(px(12.))
        .text_color(TEXT_2)
        .whitespace_nowrap()
        .child(icon(name, 14., TEXT_2))
        .children(word)
        .tooltip(tip(says))
}

impl Editor {
    /// The pane's own width as last laid out; before that, wide.
    pub(super) fn width(&self) -> f32 {
        if self.pane_width.get() > 0. { self.pane_width.get() } else { f32::MAX }
    }

    /// Notes the pane's width as it is laid out, for what shows in it to fit from the next frame.
    pub(super) fn ruler(&self) -> impl IntoElement {
        let measured = self.pane_width.clone();
        canvas(
            move |bounds, window, _| {
                let w = f32::from(bounds.size.width);
                if measured.replace(w) != w {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The design's controls, in the pane's strip after its tab, which already names, closes and expands it.
    /// `narrow` is a window that shows the chat or the design, not both.
    pub(crate) fn controls(&self, narrow: bool, cx: &mut Context<Self>) -> Div {
        let room = room(self.width());
        let (label, problem) = save_label(self.phase());
        let undo = if self.can_undo() {
            glyph("design-undo", "undo", "Undo").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.undo(cx)))
        } else {
            idle("design-no-undo", "undo", "Nothing to undo")
        };
        let redo = if self.can_redo() {
            glyph("design-redo", "redo", "Redo").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.redo(cx)))
        } else {
            idle("design-no-redo", "redo", "Nothing to redo")
        };
        // gpui keeps a tooltip as built while its element lives, so each state is its own element.
        let source =
            if self.viewing_source { glyph("design-source-on", "code", "Show design").bg(FILL_3) } else { glyph("design-source", "code", "View HTML") }
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_source(window, cx)));
        let back = worded("design-library", "back", room.quiet.then_some("Designs"), "Back to Designs")
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(EditorEvent::Library)));
        let export = worded("design-export", "download", room.export_word.then_some("Export"), "Export HTML")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.export(false, cx)));
        let chat = narrow.then(|| glyph("design-chat", "sidebar", "Show chat").on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(EditorEvent::Chat))));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .when(room.all, |d| d.child(back))
            .when(room.quiet || problem, |d| {
                d.child(
                    div()
                        .id("design-save-state")
                        .mx(px(6.))
                        .flex_none()
                        .whitespace_nowrap()
                        .text_size(px(11.5))
                        .text_color(if problem { FAILED_TEXT } else { TEXT_3 })
                        .child(label),
                )
            })
            .child(undo)
            .child(redo)
            .child(div().w(px(1.)).h(px(15.)).mx(px(3.)).flex_none().bg(SEPARATOR))
            .when(web::design::SUPPORTED && room.all, |d| d.child(source))
            .child(export)
            .children(chat)
    }
}

#[cfg(test)]
mod tests {
    use super::{Phase, Room, room, save_label};

    #[test]
    fn only_a_clean_save_reads_as_saved_and_every_trouble_says_the_work_is_not() {
        assert_eq!(save_label(&Phase::Saved), ("Saved", false));
        assert_eq!(save_label(&Phase::Saving), ("Saving…", false));
        for trouble in [Phase::Conflict, Phase::Disconnected, Phase::Failed("x".into())] {
            assert_eq!(save_label(&trouble), ("Not saved", true), "{trouble:?}");
        }
    }

    #[test]
    fn a_narrowing_pane_drops_the_save_state_then_exports_word_then_the_rarer_buttons() {
        assert_eq!(room(705.), Room { quiet: true, export_word: true, all: true });
        assert_eq!(room(550.), Room { quiet: false, export_word: true, all: true });
        assert_eq!(room(410.), Room { quiet: false, export_word: false, all: true });
        assert_eq!(room(240.), Room { quiet: false, export_word: false, all: false });
    }
}
