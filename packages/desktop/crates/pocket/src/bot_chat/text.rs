//! A bot message's text as the prototype's `.md`: paragraphs, lists, tables and quotes in a markdown view, blue links
//! and `#123` refs, `@Bot` mentions as pills, and each fenced block as a card with its language and Copy.

use super::logic::{self, Part};
use crate::desktop::Desktop;
use gpui_kit::base::text::{InlineElement, InlineRenderContext, MarkdownNode, MarkdownParseContext, MarkdownPlugin, TextView, TextViewStyle, markdown_ast};
use gpui_kit::*;
use std::sync::Arc;
use theme::*;
use ui::{Look, Mood};

pub(super) const SIZE: f32 = 15.;
pub(super) const LINE: f32 = 24.;

/// Where a link in a message goes.
pub(super) type Follow = Arc<dyn Fn(&str, &mut Window, &mut App) + Send + Sync>;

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
            .on_click(move |_, window, cx| follow(&url, window, cx));
        Some(InlineElement::new(pill).with_baseline(size * 0.95))
    }
}

fn style() -> TextViewStyle {
    let link = if is_dark() { rgb(0x5aa9ff) } else { rgb(0x1d6fd6) };
    let mut table = StyleRefinement::default().rounded(px(10.)).border_1().border_color(SEPARATOR_STRONG);
    table.overflow.x = Some(Overflow::Scroll);
    let quote = StyleRefinement::default().border_l_2().border_color(SEPARATOR_STRONG).pl(px(12.)).py(px(2.)).text_color(TEXT_2);
    TextViewStyle::default()
        .with_foreground(TEXT_BODY.into())
        .with_muted_foreground(TEXT_2.into())
        .with_link(link.into())
        .with_link_underline(Hsla::transparent_black())
        .with_strong(TEXT.into())
        .with_list_marker(TEXT_3.into())
        .with_list_indent(px(22.))
        .with_list_item_gap(px(4.))
        .with_selection(SELECTION.into())
        .with_border(SEPARATOR.into())
        .with_code_background(FILL_2.into())
        .with_code_border(HAIRLINE.into())
        .with_inline_code(HighlightStyle { color: Some(TEXT.into()), background_color: Some(FILL_2.into()), ..Default::default() })
        .with_blockquote(quote)
        .with_table(table)
        .with_table_cell(StyleRefinement::default().px(px(12.)).py(px(7.)))
        .with_table_head(StyleRefinement::default().text_color(TEXT).bg(FILL_1))
        .with_table_inner_rules()
        .with_code_font(code_font())
        .with_paragraph_gap(rems(0.625))
        .with_heading_font_size(|_, _| px(15.))
        .with_heading_line_height(|_| px(LINE))
        .with_dark(is_dark())
}

/// One prose part laid out as markdown.
pub(super) fn prose(key: &str, text: String, bots: &[(String, String, Look)], follow: &Follow) -> TextView {
    let on_link = follow.clone();
    TextView::markdown(SharedString::from(format!("bot-md-{key}")), text)
        .style(style())
        .plugin(Mentions { bots: bots.to_vec(), follow: follow.clone() })
        .on_link_click(move |url, _, window, cx| on_link(url, window, cx))
        .selectable(true)
        .scrollable(false)
        .w_full()
        .text_size(px(SIZE))
        .line_height(px(LINE))
        .text_color(TEXT_BODY)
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
            .children(code.split('\n').map(|l| div().whitespace_nowrap().child(if l.is_empty() { " ".to_string() } else { l.replace('\t', "    ") })));
        div().w_full().rounded(px(12.)).bg(WELL).shadow(vec![ui::ring(HAIRLINE, 1.)]).overflow_hidden().child(head).child(body)
    }

    /// A message's text: prose and code in order, `key` naming it.
    pub(super) fn bot_text(&self, key: &str, text: &str, t: &Ctx, cx: &mut Context<Self>) -> Div {
        let names: Vec<(String, String)> = t.bots.iter().map(|(id, n, _)| (id.clone(), n.clone())).collect();
        let parts = logic::parts(text).into_iter().enumerate().map(|(i, p)| match p {
            Part::Prose(p) => div().w_full().child(prose(&format!("{key}-{i}"), logic::linked(&p, &names, t.repo.as_deref()), &t.bots, &t.follow)),
            Part::Code { lang, code } => {
                let k = format!("{key}:{i}");
                let copied = t.copied.as_deref() == Some(k.as_str());
                self.bot_code(&k, &lang, &code, copied, cx)
            }
        });
        div().w_full().min_w_0().flex().flex_col().gap(px(10.)).children(parts.collect::<Vec<_>>())
    }
}
