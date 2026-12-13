use gpui_kit::component::input::{InlineToken, InlineTokenContext, InputContent, Textarea};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

/// A command or skill picked into the prompt, as one piece: its book and name in the command's ink.
fn pill_token(t: &InlineTokenContext) -> Div {
    let ink = Hsla::from(COMMAND);
    div()
        .h(t.line_height())
        .flex()
        .items_center()
        .gap(px(3.))
        .rounded(px(5.))
        .when(t.is_selected(), |d| d.bg(ink.opacity(0.12)))
        .text_color(ink)
        .font_weight(FontWeight::MEDIUM)
        .child(icon("book", 13., ink))
        .child(t.token().label().clone())
}

/// The pill a picked `/name` shows as; the text stays the command.
pub(crate) fn command_token(name: &str) -> InlineToken {
    InlineToken::new(name.to_string(), format!("/{name}")).with_label(name.to_string())
}

/// `text` with the pills of `before` that its change left whole, moved to where they now sit, and `pill` at its offset.
pub(crate) fn kept_pills(before: &InputContent, text: String, pill: Option<(usize, InlineToken)>) -> InputContent {
    let old = before.text().as_ref();
    let start = shared_len(old.chars(), text.chars());
    let end = old.len() - shared_len(old[start..].chars().rev(), text[start..].chars().rev());
    let shift = text.len() as isize - old.len() as isize;
    let moved = before.tokens().iter().filter_map(|t| match t.range() {
        r if r.end <= start => Some((r, t.token().clone())),
        r if r.start >= end => Some((r.start.wrapping_add_signed(shift)..r.end.wrapping_add_signed(shift), t.token().clone())),
        _ => None,
    });
    let pill = pill.map(|(at, token)| (at..at + token.text().len(), token));
    moved.chain(pill).fold(InputContent::new(text), |content, (range, token)| content.clone().with_token(range, token).unwrap_or(content))
}

/// `textarea` showing picked commands and quotes as tokens.
pub(crate) fn with_pills(textarea: Textarea) -> Textarea {
    textarea.token(|t, _, _| if super::quotes::is_quote(t.token()) { super::quotes::quote_token(t) } else { pill_token(t) })
}

/// The bytes `a` and `b` share at their start.
fn shared_len(a: impl Iterator<Item = char>, b: impl Iterator<Item = char>) -> usize {
    a.zip(b).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum()
}

#[cfg(test)]
mod tests {
    use super::{command_token, kept_pills};
    use gpui_kit::component::input::InputContent;

    fn pills(content: &InputContent) -> Vec<&str> {
        content.tokens().iter().map(|t| &content.text()[t.range()]).collect()
    }

    #[test]
    fn a_picked_command_turns_into_a_pill_and_the_others_keep_theirs() {
        let first = kept_pills(&InputContent::new("/pro"), "/prototype ".into(), Some((0, command_token("prototype"))));
        assert_eq!(pills(&first), ["/prototype"]);
        let second = kept_pills(&first, "/prototype /apple-design ".into(), Some((11, command_token("apple-design"))));
        assert_eq!(pills(&second), ["/prototype", "/apple-design"]);
        let mentioned =
            kept_pills(&InputContent::new("a /prototype").with_token(2..12, command_token("prototype")).unwrap(), "@x.rs a /prototype".into(), None);
        assert_eq!(pills(&mentioned), ["/prototype"]);
        assert_eq!(mentioned.tokens()[0].range(), 8..18);
    }

    #[test]
    fn a_pill_whose_text_changed_is_text_again() {
        let held = InputContent::new("/review now").with_token(0..7, command_token("review")).unwrap();
        assert!(kept_pills(&held, "/rev now".into(), None).tokens().is_empty());
    }
}
