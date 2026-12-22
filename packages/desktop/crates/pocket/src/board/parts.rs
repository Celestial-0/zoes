use super::Layout;
use super::logic::{Col, Tone};
use agents::tickets::Status;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use ui::Variant;

pub(super) const TITLE_PLACEHOLDER: &str = "Ticket title";
pub(super) const DESCRIPTION_PLACEHOLDER: &str = "Add description… what should the agent do, what does done look like";

/// A column's mark, or a ticket's when `status` says more than its column.
pub(super) fn status_glyph(col: Col, status: Status) -> impl IntoElement {
    let (name, color) = match (col, status) {
        (Col::Working, Status::Starting) => ("status-queued", WORKING),
        (Col::Working, _) => ("status-half", WORKING),
        (Col::NeedsYou, Status::Failed) => ("status-closed", FAILED),
        (Col::NeedsYou, Status::Stopped) => ("status-stopped", TEXT_3),
        (Col::NeedsYou, _) => ("status-needs", TEXT),
        (Col::Done, _) => ("status-three-quarters", SUCCESS),
        (Col::InReview, _) => ("status-full", GOAL_TEXT),
        (Col::Merged, _) => ("status-merged", INDIGO),
        (Col::Closed, _) => ("status-closed", TEXT_4),
        (Col::Todo, _) => ("status-todo", TEXT_4),
        (Col::Queued, _) => ("status-queued", TEXT_3),
    };
    icon(name, 14., color)
}

pub(super) fn priority_glyph(priority: u8) -> impl IntoElement {
    let (name, color) = match priority {
        1 => ("priority-urgent", WORKING),
        2 => ("priority-high", TEXT_3),
        3 => ("priority-medium", TEXT_3),
        4 => ("priority-low", TEXT_3),
        _ => ("priority-none", TEXT_4),
    };
    icon(name, 14., color)
}

/// `field` with a multi-line input's built-in padding, which its style can't reach, pulled back out.
pub(super) fn flush_textarea(field: Div) -> Div {
    field.mx(px(-10.)).my(px(-8.))
}

pub(super) fn key_chip(keys: &str, fill: impl Into<Fill>) -> Div {
    div()
        .px(px(4.))
        .py(px(3.))
        .rounded(px(4.))
        .bg(fill)
        .opacity(0.85)
        .text_size(px(10.5))
        .line_height(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .child(ui::os_keys(keys))
}

pub(super) fn bar_button(id: impl Into<ElementId>, v: Variant, lead: Option<&str>, label: impl IntoElement) -> Stateful<Div> {
    ui::button(id, v, lead, label).h(px(24.)).px(px(10.)).rounded(px(7.)).text_size(px(12.)).line_height(px(16.)).font_weight(FontWeight::MEDIUM)
}

/// A single key, as the design's header and menus show it.
pub(super) fn kbd(key: &str) -> Div {
    div()
        .min_w(px(17.))
        .h(px(17.))
        .px(px(4.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .bg(FILL_4)
        .font_family(MONO)
        .text_size(px(11.))
        .text_color(TEXT_2)
        .child(ui::os_keys(key))
}

/// A header button: its icon, its name and its key.
pub(super) fn head_button(id: impl Into<ElementId>, glyph: &'static str, label: &'static str, key: Option<&str>, on: bool, compact: bool) -> Stateful<Div> {
    let label = i18n::t(label);
    div()
        .id(id)
        .h(px(32.))
        .px(px(if compact { 8. } else { 12. }))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .rounded(px(16.))
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .text_color(if on { TEXT } else { TEXT_2 })
        .when(on, |d| d.bg(FILL_3))
        .hover(|s| s.bg(FILL_3).text_color(TEXT))
        .child(icon(glyph, 14., TEXT_2))
        .children((!compact).then_some(label))
        .children(key.filter(|_| !compact).map(kbd))
        .when(compact, |d| d.tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(label).build(window, cx)))
}

/// How many slots are taken, one bar each.
pub(super) fn slot_meter(taken: usize, limit: usize) -> Div {
    let bars = (0..limit.min(12)).map(|i| div().w(px(4.)).h(px(12.)).rounded(px(2.)).bg(if i < taken { WORKING } else { FILL_4 }));
    div()
        .h(px(28.))
        .px(px(10.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .rounded(px(14.))
        .text_size(px(12.))
        .text_color(if taken >= limit { TEXT_BODY } else { TEXT_2 })
        .whitespace_nowrap()
        .child(div().flex().gap(px(2.)).children(bars))
        .child(i18n::tf("{} of {} working", &[&taken.to_string(), &limit.to_string()]))
}

/// A label's color from its `#rrggbb`, gray when it has none.
pub(super) fn label_color(hex: &str) -> Hsla {
    u32::from_str_radix(hex.trim_start_matches('#'), 16).map_or_else(|_| TEXT_3.into(), |c| rgb(c).into())
}

pub(super) fn label_dot(color: Hsla) -> Div {
    div().size(px(8.)).flex_none().rounded_full().bg(color)
}

/// A ticket's label: an outlined pill with the label's colored dot.
pub(super) fn tag(label: &str, color: Hsla) -> Div {
    div()
        .h(px(22.))
        .px(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .rounded_full()
        .border_1()
        .border_color(SEPARATOR)
        .text_size(px(12.))
        .text_color(TEXT_BODY)
        .whitespace_nowrap()
        .child(label_dot(color))
        .child(label.to_string())
}

/// A ticket's project: a folder and its name.
pub(super) fn project_mark(name: String) -> Div {
    div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(4.))
        .text_size(px(11.5))
        .text_color(TEXT_2)
        .child(icon("folder", 12., TEXT_3))
        .child(div().min_w_0().truncate().child(name))
}

/// A ticket's agent: its brand mark and name.
pub(super) fn agent_mark(provider: &str, name: String) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .text_size(px(11.5))
        .text_color(TEXT_3)
        .child(theme::provider_icon(provider, 12., theme::provider_color(provider)))
        .child(name)
}

/// A needs-you note's mark, its word, and the word's colour; none for a quiet line.
pub(super) fn note_kind(tone: Tone) -> Option<(&'static str, &'static str, Token)> {
    let kind = tone.kind()?;
    Some(match tone {
        Tone::Failed => ("status-closed", kind, FAILED_TEXT),
        Tone::Quiet => ("status-paused", kind, TEXT),
        _ => ("status-asked", kind, TEXT),
    })
}

/// What a column or list section says beside its name, if anything.
pub(super) fn col_heading(col: Col, count: usize, sub: Option<String>, layout: Layout) -> Div {
    let heading_color = if layout == Layout::List && count == 0 { TEXT_2 } else { TEXT };
    let count = if layout == Layout::Board && col == Col::NeedsYou && count > 0 {
        div()
            .px(px(7.))
            .rounded(px(9.))
            .text_size(px(12.))
            .line_height(px(18.))
            .bg(TEXT)
            .text_color(ON_TEXT)
            .font_weight(FontWeight::MEDIUM)
            .child(count.to_string())
    } else {
        div().text_size(px(12.)).line_height(px(16.)).text_color(TEXT_3).child(count.to_string())
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(13.))
        .line_height(px(18.))
        .whitespace_nowrap()
        .child(status_glyph(col, Status::None))
        .child(div().font_weight(FontWeight::NORMAL).text_color(heading_color).child(i18n::t(col.name())))
        .child(count)
        .children(sub.map(|s| div().text_size(px(12.)).line_height(px(16.)).text_color(TEXT_2).child(s)))
}
