use gpui_kit::*;
use theme::*;

/// "+120 −30 · 4 files" in mono, the counts in their colours.
pub fn change_size(additions: u32, deletions: u32, files: u32, text_size: f32) -> Div {
    let noun = if files == 1 { "file" } else { "files" };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .font_family(MONO)
        .text_size(px(text_size))
        .font_weight(FontWeight::MEDIUM)
        .text_color(TEXT_3)
        .child(div().text_color(SUCCESS_TEXT).child(format!("+{additions}")))
        .child(div().text_color(FAILED_TEXT).child(format!("\u{2212}{deletions}")))
        .child(format!("\u{b7} {files} {noun}"))
}
