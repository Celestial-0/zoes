use crate::add_to_chat::{Body, Quote};
use gpui_kit::component::input::{InlineToken, InlineTokenContext, InputContent, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::sync::atomic::{AtomicU32, Ordering};
use theme::*;

const OPEN: char = '\u{E000}';
const CLOSE: char = '\u{E001}';
const ID_HEAD: &str = "quote:";

/// A quote a draft holds, under the id its marker in the typed text names.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HeldQuote {
    pub(crate) id: u32,
    pub(crate) quote: Quote,
}

/// An id no draft holds, as a marker pasted into another draft must name no quote there.
pub(crate) fn next_id(held: &[HeldQuote]) -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let own = held.iter().map(|h| h.id + 1).max().unwrap_or(1);
    NEXT.fetch_max(own, Ordering::Relaxed);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The text that stands for quote `id` in what's typed: private-use marks the textarea shows as the quote's token.
pub(crate) fn marker(id: u32) -> String {
    format!("{OPEN}{id}{CLOSE}")
}

pub(crate) fn token(held: &HeldQuote) -> InlineToken {
    InlineToken::new(format!("{ID_HEAD}{}:{}", held.quote.icon(), held.id), marker(held.id)).with_label(label(&held.quote))
}

/// A chat quote shows its first words; a file's, where it's from.
fn label(quote: &Quote) -> String {
    match &quote.body {
        Body::Chat { text } => {
            let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let cut: String = words.chars().take(26).collect();
            if cut.len() < words.len() { format!("“{}…", cut.trim_end()) } else { format!("“{cut}") }
        }
        _ => quote.label(),
    }
}

/// Each marker in `text`: its byte range and the id it names.
fn markers(text: &str) -> Vec<(std::ops::Range<usize>, u32)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find(OPEN).map(|at| from + at) {
        let digits = start + OPEN.len_utf8();
        let Some(end) = text[digits..].find(CLOSE).map(|at| digits + at) else { break };
        match text[digits..end].parse() {
            Ok(id) => {
                found.push((start..end + CLOSE.len_utf8(), id));
                from = end + CLOSE.len_utf8();
            }
            Err(_) => from = digits,
        }
    }
    found
}

/// The quotes `text` names, in the order they stand there.
pub(crate) fn named<'a>(text: &str, held: &'a [HeldQuote]) -> Vec<&'a Quote> {
    markers(text).into_iter().filter_map(|(_, id)| held.iter().find(|h| h.id == id).map(|h| &h.quote)).collect()
}

/// `text` without its markers, as the words alone read.
pub(crate) fn stripped(text: &str) -> String {
    let mut out = String::new();
    let mut copied = 0;
    for (r, _) in markers(text) {
        out.push_str(&text[copied..r.start]);
        copied = r.end;
    }
    out.push_str(&text[copied..]);
    out
}

/// What's sent: each held quote in full where its marker stands, set apart from the words around it. A marker no quote
/// is held for sends nothing.
pub(crate) fn expanded(text: &str, held: &[HeldQuote]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let words = |s: &str, parts: &mut Vec<String>| {
        let s = s.trim_matches(['\n', ' ']);
        if !s.is_empty() {
            parts.push(s.to_string());
        }
    };
    let mut copied = 0;
    for (r, id) in markers(text) {
        words(&text[copied..r.start], &mut parts);
        if let Some(h) = held.iter().find(|h| h.id == id) {
            parts.push(h.quote.payload());
        }
        copied = r.end;
    }
    words(&text[copied..], &mut parts);
    parts.join("\n\n")
}

/// `text` as it reads outside the textarea: each marker as its quote's label.
pub(crate) fn readable(text: &str, held: &[HeldQuote]) -> String {
    let mut out = String::new();
    let mut copied = 0;
    for (r, id) in markers(text) {
        out.push_str(&text[copied..r.start]);
        if let Some(h) = held.iter().find(|h| h.id == id) {
            out.push_str(&label(&h.quote));
        }
        copied = r.end;
    }
    out.push_str(&text[copied..]);
    out
}

/// Only `text`'s markers, one a line: what stays typed when a command the app runs takes no quote.
pub(crate) fn only_markers(text: &str) -> String {
    markers(text).iter().map(|(r, _)| &text[r.clone()]).collect::<Vec<_>>().join("\n")
}

/// `content` with a token on each held quote's marker that has none, as after a draft comes back or an undo.
pub(crate) fn tokened(content: InputContent, held: &[HeldQuote]) -> InputContent {
    let text = content.text().to_string();
    markers(&text).into_iter().fold(content, |content, (range, id)| {
        let Some(h) = held.iter().find(|h| h.id == id) else { return content };
        content.clone().with_token(range, token(h)).unwrap_or(content)
    })
}

/// Whether a quote at `cursor` must start a new line.
pub(crate) fn needs_break(text: &str, cursor: usize) -> bool {
    !text[..cursor].is_empty() && !text[..cursor].ends_with('\n')
}

/// `text` with `marker` after it on a line of its own start, and `then` after the marker.
pub(crate) fn appended(text: &str, marker: &str, then: &str) -> String {
    let gap = if needs_break(text, text.len()) { "\n" } else { "" };
    let then = if then.is_empty() { String::new() } else { format!(" {then}") };
    format!("{text}{gap}{marker}{then}")
}

pub(crate) fn is_quote(token: &InlineToken) -> bool {
    token.id().starts_with(ID_HEAD)
}

/// Types `token` at the input's cursor, on a line of its own start, with `then` after it.
pub(crate) fn type_quote(input: &Entity<TextareaState>, token: InlineToken, then: &str, window: &mut Window, cx: &mut App) {
    input.update(cx, |s, cx| {
        if needs_break(&s.value(), s.cursor()) {
            s.replace_text_in_range(None, "\n", window, cx);
        }
        _ = s.replace_with_token(token, window, cx);
        if !then.is_empty() {
            s.replace_text_in_range(None, &format!(" {then}"), window, cx);
        }
    });
}

/// Takes `held`'s marker out of the input, and the spaces that leaves at its end.
pub(crate) fn drop_quote(input: &Entity<TextareaState>, held: &HeldQuote, window: &mut Window, cx: &mut App) {
    let words = input.read(cx).value().replace(&marker(held.id), "").trim_end().to_string();
    input.update(cx, |s, cx| s.set_value(words, window, cx));
}

/// Puts back the tokens of the held quotes whose markers lost theirs.
pub(crate) fn retoken(input: &Entity<TextareaState>, held: &[HeldQuote], cx: &mut App) {
    let content = input.read(cx).content();
    let bare: Vec<_> = markers(content.text())
        .into_iter()
        .filter(|(range, _)| !content.tokens().iter().any(|t| t.range() == *range))
        .filter_map(|(range, id)| Some((range, token(held.iter().find(|h| h.id == id)?))))
        .collect();
    if bare.is_empty() {
        return;
    }
    input.update(cx, |s, cx| {
        for (range, token) in bare {
            let _ = s.mark_token(range, token, cx);
        }
    });
}

/// A quote in the prompt: its icon and first words, on the line it opens.
pub(crate) fn quote_token(t: &InlineTokenContext) -> Div {
    let icon_name = t.token().id().strip_prefix(ID_HEAD).and_then(|rest| rest.split(':').next()).unwrap_or("quote").to_string();
    div()
        .h(t.line_height())
        .max_w(px(260.).min(t.available_width()))
        .pl(px(1.))
        .pr(px(2.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(px(6.))
        .when(t.is_selected(), |d| d.bg(FILL_3))
        .text_color(TEXT_2)
        .child(icon(&icon_name, 13., TEXT_3))
        .child(div().min_w_0().truncate().child(t.token().label().clone()))
}

#[cfg(test)]
mod tests {
    use super::{HeldQuote, appended, expanded, marker, named, needs_break, only_markers, readable, stripped, tokened};
    use crate::add_to_chat::Quote;
    use gpui_kit::component::input::InputContent;

    fn held(id: u32, text: &str) -> HeldQuote {
        HeldQuote { id, quote: Quote::chat(text).unwrap() }
    }

    #[test]
    fn a_quote_is_sent_where_its_marker_stands_between_the_words() {
        let (a, b) = (held(1, "Found it."), held(2, "Two options."));
        let typed = format!("{} testing\n{} testing 2", marker(1), marker(2));
        assert_eq!(expanded(&typed, &[a.clone(), b.clone()]), format!("{}\n\ntesting\n\n{}\n\ntesting 2", a.quote.payload(), b.quote.payload()));
    }

    #[test]
    fn a_deleted_marker_sends_nothing_and_an_unknown_one_is_dropped() {
        let a = held(1, "Found it.");
        assert_eq!(expanded("why?", std::slice::from_ref(&a)), "why?");
        assert_eq!(expanded(&format!("{}why?", marker(9)), &[a]), "why?");
    }

    #[test]
    fn markers_read_as_their_labels_and_strip_to_the_words() {
        let a = held(3, "Xong bro, video đã nằm ở ~/ trên máy bro rồi nhé, mở là xem được");
        let typed = format!("{} testing", marker(3));
        assert_eq!(stripped(&typed), " testing");
        assert_eq!(readable(&typed, std::slice::from_ref(&a)), "“Xong bro, video đã nằm ở ~… testing");
        assert_eq!(named(&typed, std::slice::from_ref(&a)), [&a.quote]);
        assert_eq!(only_markers(&format!("/model {}x{}", marker(1), marker(2))), format!("{}\n{}", marker(1), marker(2)));
    }

    #[test]
    fn a_broken_marker_is_text() {
        let typed = "\u{E000}x\u{E001} and \u{E000}4";
        assert_eq!(stripped(typed), typed);
    }

    #[test]
    fn a_quote_opens_its_own_line() {
        assert!(!needs_break("", 0));
        assert!(!needs_break("a\n", 2));
        assert!(needs_break("look", 4));
        assert_eq!(appended("", "Q", "why?"), "Q why?");
        assert_eq!(appended("look", "Q", ""), "look\nQ");
    }

    #[test]
    fn a_command_reads_its_argument_without_the_quotes_typed_in_it() {
        let typed = format!("/model {}", marker(1));
        assert_eq!(chat::slash(&typed).map(|(_, arg)| arg.to_string()), Some(marker(1)), "the raw text hands the marker on");
        assert_eq!(chat::slash(&stripped(&typed)).map(|(_, arg)| arg.to_string()), Some(String::new()));
    }

    #[test]
    fn markers_of_held_quotes_get_their_tokens_back() {
        let a = held(1, "Found it.");
        let text = format!("x {} y {}", marker(1), marker(2));
        let content = tokened(InputContent::new(text), &[a]);
        assert_eq!(content.tokens().len(), 1);
        assert_eq!(&content.text()[content.tokens()[0].range()], marker(1));
    }
}
