//! A bot message's text as the prototype's `.md`: paragraphs, lists, tables and quotes in a markdown view, links with favicons
//! and `#123` refs, `@Bot` mentions as pills, and each fenced block as a card with its language and Copy.

mod links;

use super::logic::{self, Part};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use gpui_kit::base::text::{InlineElement, InlineRenderContext, MarkdownNode, MarkdownParseContext, MarkdownPlugin, TextView, markdown_ast};
use gpui_kit::*;
use std::sync::Arc;
use theme::{code_font, icon};
use ui::{Look, Mood};

pub(super) const SIZE: f32 = 15.;
pub(super) const LINE: f32 = crate::chat::markdown::BODY_LINE;

/// A label asks for the link menu; without one, follow the link.
pub(super) type Follow = Arc<dyn Fn(&str, Option<&str>, &mut Window, &mut App) + Send + Sync>;

/// `@Bot` links (`bot:<id>`) as pills with the bot's mascot.
struct Mentions {
    bots: Vec<(String, String, Look)>,
    follow: Follow,
}

impl MarkdownPlugin for Mentions {
    fn name(&self) -> &str {
        "mention"
    }

    fn parse(&self, node: &markdown_ast::Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let markdown_ast::Node::Link(link) = node else { return None };
        let id = link.url.strip_prefix("bot:")?;
        Some(MarkdownNode::new("mention", id.to_string()).text(id.to_string()))
    }

    fn render_inline(&self, node: &MarkdownNode, cx: &InlineRenderContext, _: &mut Window, _: &mut App) -> Option<InlineElement> {
        let id = node.data::<String>()?.clone();
        let (_, name, look) = self.bots.iter().find(|(b, _, _)| *b == id)?.clone();
        let size = cx.font_size();
        let follow = self.follow.clone();
        let url = format!("bot:{id}");
        let pill = div()
            .id(SharedString::from(format!("mention-{id}")))
            .h(px(20.))
            .pl(px(3.))
            .pr(px(7.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(10.))
            .bg(FILL_3)
            .hover(|s| s.bg(FILL_4))
            .cursor_pointer()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(TEXT)
            .child(ui::mascot(look, 14., Mood::Idle))
            .child(name)
            .on_click(move |_, window, cx| follow(&url, None, window, cx));
        Some(InlineElement::new(pill).with_baseline(size * 0.95))
    }
}

pub(super) fn selectable(id: &str, text: String) -> impl IntoElement {
    let text = SharedString::from(text);
    let styled = StyledText::new(text.clone());
    crate::chat::selectable::selectable(SharedString::from(format!("bot-select-{id}")), text, styled.layout().clone(), styled)
}

/// One prose part laid out as markdown.
pub(super) fn prose(key: &str, text: String, bots: &[(String, String, Look)], follow: &Follow, ink: theme::Token) -> TextView {
    let on_link = follow.clone();
    TextView::markdown(SharedString::from(format!("bot-md-{key}")), text)
        .style(
            crate::chat::markdown::style()
                .with_foreground(ink.into())
                .with_muted_foreground(TEXT_2.into())
                .with_strong(HighlightStyle::color(ink.into()))
                .with_link(ink.into())
                .with_link_underline(TEXT_2.into())
                .with_list_marker(ink.into())
                .with_code_border(CODE.into())
                .with_inline_code(HighlightStyle { color: Some(TEXT.into()), background_color: Some(CODE.into()), ..Default::default() }),
        )
        .plugin(links::Links(follow.clone()))
        .plugin(Mentions { bots: bots.to_vec(), follow: follow.clone() })
        .on_link_click(move |url, _, window, cx| on_link(url, Some(url), window, cx))
        .selectable(true)
        .scrollable(false)
        .w_full()
        .text_size(px(SIZE))
        .line_height(px(22.))
        .text_color(ink)
}

/// The data the text of the chat's messages needs.
#[derive(Clone)]
pub(super) struct Ctx {
    pub bots: Vec<(String, String, Look)>,
    pub repo: Option<String>,
    pub follow: Follow,
    pub copied: Option<String>,
}

impl Desktop {
    /// A fenced block: its language and Copy over code that scrolls sideways.
    fn bot_code(&self, key: &str, lang: &str, code: &str, copied: bool, cx: &mut Context<Self>) -> Div {
        let text = code.to_string();
        let k = key.to_string();
        let copy = div()
            .id(SharedString::from(format!("{key}-copy")))
            .h(px(24.))
            .px(px(8.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(TEXT_2)
            .hover(|s| s.bg(FILL_3).text_color(TEXT))
            .child(icon(if copied { "check" } else { "copy" }, 13., TEXT_2))
            .child(if copied { "Copied" } else { "Copy" })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                this.bot_screens.chat.copied(k.clone(), cx);
            }));
        let head = div()
            .h(px(32.))
            .pl(px(12.))
            .pr(px(6.))
            .flex()
            .items_center()
            .justify_between()
            .border_b(px(0.5))
            .border_color(HAIRLINE)
            .font_family(code_font())
            .text_size(px(11.5))
            .text_color(TEXT_3)
            .child(if lang.is_empty() { "text".to_string() } else { lang.to_string() })
            .child(copy);
        let body = div()
            .id(SharedString::from(format!("{key}-code")))
            .overflow_x_scroll()
            .px(px(14.))
            .pt(px(11.))
            .pb(px(12.))
            .font_family(code_font())
            .text_size(px(12.5))
            .line_height(px(20.))
            .text_color(TEXT_BODY)
            .children(code.split('\n').enumerate().map(|(i, l)| {
                div().whitespace_nowrap().child(selectable(&format!("{key}-{i}"), if l.is_empty() { " ".to_string() } else { l.replace('\t', "    ") }))
            }));
        div().w_full().rounded(px(12.)).bg(WELL).shadow(vec![ui::ring(HAIRLINE, 1.)]).overflow_hidden().child(head).child(body)
    }

    /// A message's text: prose and code in order, `key` naming it.
    pub(super) fn bot_text(&self, key: &str, text: &str, t: &Ctx, cx: &mut Context<Self>) -> Div {
        let names: Vec<(String, String)> = t.bots.iter().map(|(id, n, _)| (id.clone(), n.clone())).collect();
        let parts = logic::parts(text).into_iter().enumerate().map(|(i, p)| match p {
            Part::Prose(p) => div().w_full().child(prose(&format!("{key}-{i}"), logic::linked(&p, &names, t.repo.as_deref()), &t.bots, &t.follow, BOT_INK)),
            Part::Code { lang, code } => {
                let k = format!("{key}:{i}");
                let copied = t.copied.as_deref() == Some(k.as_str());
                self.bot_code(&k, &lang, &code, copied, cx)
            }
        });
        div().w_full().min_w_0().flex().flex_col().gap(px(10.)).children(parts.collect::<Vec<_>>())
    }
}
