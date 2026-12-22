use super::{Board, parts::DESCRIPTION_PLACEHOLDER};
use crate::chat::markdown::{self, Press};
use crate::composer::rich::{markdown_decorations, rich_edit, rich_keys_with_enter};
use chat::rich::{self, Edit};
use gpui_kit::base::text::TextView;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Sizable, Size};
use gpui_kit::*;
use std::ops::Range;
use std::sync::Arc;
use theme::*;

pub(super) fn input(window: &mut Window, cx: &mut Context<TextareaState>, rows: usize, max_rows: usize) -> TextareaState {
    TextareaState::new(window, cx).placeholder(i18n::t(DESCRIPTION_PLACEHOLDER)).auto_grow(rows, max_rows).decorate(|text| markdown_decorations(text).collect())
}

type Format = fn(&str, Range<usize>) -> Edit;

pub(super) fn editor(input: &Entity<TextareaState>, cx: &mut Context<Board>) -> Div {
    let controls: [(&str, AnyElement, Format); 5] = [
        ("Bold", div().font_weight(FontWeight::BOLD).child("B").into_any_element(), |text, selection| rich::toggle(text, selection, "**")),
        ("Italic", div().italic().child("I").into_any_element(), |text, selection| rich::toggle(text, selection, "_")),
        ("Inline code", icon("code", 13., TEXT_2).into_any_element(), |text, selection| rich::toggle(text, selection, "`")),
        ("Bulleted list", icon("list", 13., TEXT_2).into_any_element(), rich::toggle_bullets),
        ("Link", icon("link", 13., TEXT_2).into_any_element(), rich::link),
    ];
    let controls = controls.into_iter().enumerate().map(|(i, (label, face, format))| {
        let input = input.clone();
        ui::glyph_frame(("board-description-format", i), 24., 24., 5.)
            .text_size(px(12.))
            .text_color(TEXT_2)
            .aria_label(label)
            .tooltip(move |window, cx| Tooltip::new(i18n::t(label)).build(window, cx))
            .child(face)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |_, _: &ClickEvent, window, cx| {
                rich_edit(&input, |text, selection| Some(format(text, selection)), window, cx);
                input.update(cx, |s, cx| s.focus(window, cx));
            }))
    });
    let toolbar = div().px(px(8.)).py(px(4.)).flex().gap(px(2.)).items_center().border_b_1().border_color(HAIRLINE).children(controls);
    let field = div()
        .px(px(8.))
        .py(px(8.))
        .text_color(TEXT_BODY)
        .child(Textarea::new(input).appearance(false).aria_label("Description").with_size(Size::XSmall).text_size(px(13.)).line_height(px(19.)));
    let frame = div().min_w_0().rounded(px(8.)).border_1().border_color(HAIRLINE).flex().flex_col().child(toolbar).child(field);
    rich_keys_with_enter(input, frame, true, cx)
}

pub(super) fn read(id: &str, source: &str) -> impl IntoElement {
    let open: markdown::Open = Arc::new(|url, press, _, cx| {
        if press == Press::Follow && (url.starts_with("https://") || url.starts_with("http://")) {
            cx.open_url(url);
        }
    });
    markdown::block(TextView::markdown(SharedString::from(format!("board-description-{id}")), source.to_string()), open)
        .text_size(px(13.))
        .line_height(px(19.))
        .text_color(TEXT_BODY)
}
