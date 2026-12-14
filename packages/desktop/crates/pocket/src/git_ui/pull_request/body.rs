use crate::chat::selectable::selectable;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

const SIZE: f32 = 13.5;
const LINE: f32 = 22.;

/// A block of a PR's Markdown, as much of it as a narrow panel shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Block {
    Heading(u8, String),
    Para(String),
    Task(bool, String),
    Bullet(String),
    Quote(String),
    Code(String),
    Pictures(Vec<Picture>),
    /// A table's header row, then its rows, each as long as the header.
    Table(Vec<String>, Vec<Vec<String>>),
    /// A `<details>` fold: its summary, whether it starts open, and what it holds.
    Details {
        summary: String,
        open: bool,
        blocks: Vec<Block>,
    },
}

impl Block {
    /// The first line of what the block says, if it is text.
    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Block::Heading(_, t) | Block::Para(t) | Block::Task(_, t) | Block::Bullet(t) | Block::Quote(t) => t.lines().next(),
            Block::Details { summary, .. } => Some(summary),
            _ => None,
        }
    }
}

/// An image the Markdown shows, as `![alt](url)` or `<img src alt>`.
pub(crate) use crate::lightbox::Picture;

/// Whether `at` in `line` falls inside inline code, between backticks.
fn in_code(line: &str, at: usize) -> bool {
    line[..at].matches('`').count() % 2 == 1
}

/// Whether `url` is an SVG, which the panel can't draw: bots' badges, icons and buttons.
fn vector(url: &str) -> bool {
    url.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase().ends_with(".svg")
}

/// `line` without its images, and the images in the order written; a linked image counts as the image, and one in inline code stays text.
/// An SVG reads as its alt text, or as nothing when linked, since a bot's button means nothing without its link.
fn take_pictures(line: &str) -> (String, Vec<Picture>) {
    let (mut rest, mut found) = (line.to_string(), Vec::new());
    let (mut from, mut cut) = (0, false);
    loop {
        let markdown = rest[from..].find("![").map(|i| from + i);
        let html = rest[from..].to_ascii_lowercase().find("<img").map(|i| from + i);
        let Some(at) = markdown.into_iter().chain(html).min() else { break };
        from = at + 2;
        if in_code(&rest, at) {
            continue;
        }
        let image = if markdown == Some(at) { markdown_image(&rest, at) } else { Some(html_image(&rest, at)) };
        let Some((start, stop, picture, linked)) = image else { continue };
        let said = match picture {
            Some(p) if vector(&p.url) && !linked => format!(" {} ", p.alt),
            Some(p) if vector(&p.url) => String::new(),
            p => {
                found.extend(p);
                String::new()
            }
        };
        rest.replace_range(start..stop, &said);
        from = start + said.len();
        cut = true;
    }
    if cut {
        rest = rest.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    (rest.trim().to_string(), found)
}

/// The `![alt](url)` at `at` in `s`, with the link around it if any: where it starts and ends, the image, and whether it was linked.
fn markdown_image(s: &str, at: usize) -> Option<(usize, usize, Option<Picture>, bool)> {
    let mid = s[at..].find("](").map(|i| at + i)?;
    let end = s[mid..].find(')').map(|i| mid + i)?;
    let url = s[mid + 2..end].split_whitespace().next().unwrap_or_default().to_string();
    let picture = Picture { alt: s[at + 2..mid].to_string(), url };
    let linked = at > 0 && s[..at].ends_with('[') && s[end + 1..].starts_with("](");
    Some(match s[end + 1..].find(')').filter(|_| linked) {
        Some(close) => (at - 1, end + 1 + close + 1, Some(picture), true),
        None => (at, end + 1, Some(picture), false),
    })
}

/// The `<img>` tag at `at` in `s`: where it starts and ends, its image when it has a source, and whether an `<a>` before it is still open.
fn html_image(s: &str, at: usize) -> (usize, usize, Option<Picture>, bool) {
    let end = s[at..].find('>').map_or(s.len(), |i| at + i + 1);
    let tag = &s[at..end];
    let before = s[..at].to_ascii_lowercase();
    let linked = before.rfind("<a ").is_some_and(|a| before.rfind("</a>").is_none_or(|c| c < a));
    (at, end, attribute(tag, "src").map(|url| Picture { alt: attribute(tag, "alt").unwrap_or_default(), url }), linked)
}

/// Tags GitHub renders that the panel shows as their text alone.
const TAGS: &[&str] = &[
    "a",
    "abbr",
    "b",
    "br",
    "code",
    "dd",
    "del",
    "details",
    "div",
    "dl",
    "dt",
    "em",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "i",
    "ins",
    "kbd",
    "li",
    "mark",
    "ol",
    "p",
    "picture",
    "pre",
    "s",
    "samp",
    "small",
    "source",
    "span",
    "strong",
    "sub",
    "summary",
    "sup",
    "u",
    "ul",
    "blockquote",
    "caption",
    "center",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
];

/// The widest and longest table drawn as one; a wider one reads as text and rows past the last start a new paragraph,
/// so a small comment can't ask for millions of cells.
const COLUMNS: usize = 16;
const ROWS: usize = 200;

/// How deep folds nest before deeper ones read as text, so a comment of thousands of nested folds can't stall a frame.
const FOLDS: usize = 8;

/// The length of the tag `s` starts with when it is one of [`TAGS`], and whether it breaks the line.
fn tag(s: &str) -> Option<(usize, bool)> {
    let end = s.find('>')? + 1;
    let inner = s[1..end - 1].trim_start_matches('/');
    let name = &inner[..inner.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(inner.len())];
    let rest = &inner[name.len()..];
    let name = name.to_ascii_lowercase();
    let attributes = rest.trim().trim_end_matches('/');
    let shaped = rest.is_empty()
        || rest.starts_with('/')
        || (rest.starts_with([' ', '\n']) && (attributes.is_empty() || attributes.contains('=') || attributes == "open"));
    (TAGS.contains(&name.as_str()) && shaped).then_some((end, name == "br"))
}

/// `s` without HTML comments and the tags in [`TAGS`], `<br>` as a new line and entities decoded; inline code keeps what it holds.
fn strip_html(s: &str) -> String {
    let (mut out, mut rest, mut code) = (String::with_capacity(s.len()), s, false);
    while let Some(c) = rest.chars().next() {
        if c == '`' {
            code = !code;
        } else if !code && rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |e| &rest[e + 3..]);
            continue;
        } else if let Some((len, br)) = (!code && c == '<').then(|| tag(rest)).flatten() {
            if br {
                out.push('\n');
            }
            rest = &rest[len..];
            continue;
        } else if let Some((name, said)) = ENTITIES.iter().find(|(name, _)| !code && rest.starts_with(name)) {
            out.push_str(said);
            rest = &rest[name.len()..];
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

const ENTITIES: [(&str, &str); 7] = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'"), ("&nbsp;", " "), ("&amp;", "&")];

/// A table row's cells, split at pipes that aren't escaped or in inline code.
fn cells(line: &str) -> Vec<&str> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').filter(|r| !r.ends_with('\\')).unwrap_or(t);
    let (mut out, mut start, mut code) = (Vec::new(), 0, false);
    for (i, c) in t.char_indices() {
        match c {
            '`' => code = !code,
            '|' if !code && !t[..i].ends_with('\\') => {
                out.push(t[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(t[start..].trim());
    out
}

/// Whether `line` is the `|---|:--:|` row under a table's header.
fn table_rule(line: &str) -> bool {
    line.contains('|') && cells(line).iter().all(|c| !c.is_empty() && c.contains('-') && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
}

/// A cell's text, tags gone and `<br>` as a new line; its images go to `shots`, to show under the table.
fn cell(s: &str, shots: &mut Vec<Picture>) -> String {
    let (text, pictures) = take_pictures(s);
    shots.extend(pictures);
    let lines: Vec<String> = strip_html(&text).lines().map(plain).filter(|l| !l.is_empty()).collect();
    lines.join("\n").replace("\\|", "|")
}

/// The line holding the `</details>` that closes the one opened on `lines[from]`, minding nested folds, code fences and HTML comments.
fn details_end(lines: &[&str], from: usize) -> usize {
    let (mut depth, mut fence, mut comment) = (0, false, false);
    for (k, l) in lines.iter().enumerate().skip(from) {
        let t = l.trim();
        if fence {
            fence = !closes_fence(t);
            continue;
        }
        let mut said = String::new();
        let mut rest = t;
        while !rest.is_empty() {
            let (mark, inside) = if comment { ("-->", true) } else { ("<!--", false) };
            let Some(at) = rest.find(mark) else {
                if !inside {
                    said.push_str(rest);
                }
                break;
            };
            if !inside {
                said.push_str(&rest[..at]);
            }
            rest = &rest[at + mark.len()..];
            comment = !comment;
        }
        if said.trim_start().starts_with("```") {
            fence = true;
            continue;
        }
        let lower: String = said.to_ascii_lowercase().split('`').step_by(2).collect();
        depth += lower.matches("<details").count() as i32 - lower.matches("</details>").count() as i32;
        if depth <= 0 {
            return k;
        }
    }
    lines.len() - 1
}

/// Whether `t` closes a code fence: backticks alone, with no info string after them.
fn closes_fence(t: &str) -> bool {
    t.starts_with("```") && t.trim_start_matches('`').trim().is_empty()
}

/// Where `name` first shows in `lower` outside an HTML comment.
fn outside_comment(lower: &str, name: &str) -> Option<usize> {
    lower.match_indices(name).map(|(at, _)| at).find(|&at| lower[..at].rfind("<!--").is_none_or(|open| lower[open..at].contains("-->")))
}

/// The `<details>` fold written across `lines`, and what its last line holds after `</details>`.
fn details(lines: &[&str], depth: usize) -> (Block, String) {
    let s = lines.join("\n");
    let opened = s.find('>').map_or(s.len(), |i| i + 1);
    let open = s[..opened].to_ascii_lowercase().split_whitespace().any(|w| w.trim_end_matches('>').split('=').next() == Some("open"));
    let mut inner = s[opened..].to_string();
    let mut after = String::new();
    if let Some(close) = inner.to_ascii_lowercase().rfind("</details>") {
        after = inner[close + "</details>".len()..].trim().to_string();
        inner.truncate(close);
    }
    let lower = inner.to_ascii_lowercase();
    let mut summary = String::new();
    let nested = outside_comment(&lower, "<details").unwrap_or(lower.len());
    if let Some(at) = outside_comment(&lower[..nested], "<summary")
        && let Some(gt) = lower[at..].find('>').map(|i| at + i + 1)
        && let Some(close) = lower[gt..].find("</summary>").map(|i| gt + i)
    {
        summary = plain(&strip_html(&take_pictures(&inner[gt..close]).0).split_whitespace().collect::<Vec<_>>().join(" "));
        inner.replace_range(at..close + "</summary>".len(), "");
    }
    let summary = if summary.is_empty() { "Details".to_string() } else { summary };
    (Block::Details { summary, open, blocks: parse(&inner, depth + 1) }, after)
}

/// Every image `blocks` show, folds included.
pub(crate) fn all_pictures(blocks: Vec<Block>) -> Vec<Picture> {
    blocks
        .into_iter()
        .flat_map(|b| match b {
            Block::Pictures(p) => p,
            Block::Details { blocks, .. } => all_pictures(blocks),
            _ => Vec::new(),
        })
        .collect()
}

/// The value of `name="…"` or `name='…'` in an HTML tag.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(name).map(|i| from + i) {
        from = at + name.len();
        let starts_word = lower[..at].ends_with(char::is_whitespace);
        let value = lower[from..].trim_start().strip_prefix('=').map(str::trim_start).filter(|_| starts_word);
        let Some(quote) = value.and_then(|v| v.chars().next()).filter(|c| matches!(c, '"' | '\'')) else { continue };
        let start = tag.len() - value.unwrap_or_default().len() + 1;
        let len = tag[start..].find(quote)?;
        return Some(tag[start..start + len].to_string());
    }
    None
}

/// Adds `pictures` to the images just before, so images written one after another show as one group.
fn push_pictures(out: &mut Vec<Block>, pictures: Vec<Picture>) {
    if pictures.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(Block::Pictures(last)) => last.extend(pictures),
        _ => out.push(Block::Pictures(pictures)),
    }
}

/// The blocks of `md`, leaving out HTML comments and lines that are only a tag, as templates and bots leave.
pub(crate) fn blocks(md: &str) -> Vec<Block> {
    parse(md, 0)
}

/// The blocks of `md`, inside `depth` folds.
fn parse(md: &str, depth: usize) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let (mut comment, mut code): (bool, Option<Vec<&str>>) = (false, None);
    // A paragraph runs on until a blank line.
    let mut joins = false;
    // Images found beside text, shown after the line they were on.
    let mut pending = Vec::new();
    let lines: Vec<&str> = md.lines().collect();
    let mut at = 0;
    while let Some(&line) = lines.get(at) {
        at += 1;
        push_pictures(&mut out, std::mem::take(&mut pending));
        let t = line.trim();
        let joined = std::mem::replace(&mut joins, false);
        if let Some(lines) = code.as_mut() {
            if closes_fence(t) {
                out.push(Block::Code(lines.join("\n")));
                code = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        if comment {
            comment = !t.contains("-->");
            continue;
        }
        if t.starts_with("<!--") {
            comment = !t.contains("-->");
            continue;
        }
        if t.starts_with("```") {
            code = Some(Vec::new());
            continue;
        }
        if depth < FOLDS && t.get(..8).is_some_and(|o| o.eq_ignore_ascii_case("<details")) {
            let end = details_end(&lines, at - 1);
            let (fold, after) = details(&lines[at - 1..=end], depth);
            out.push(fold);
            out.extend(parse(&after, depth));
            at = end + 1;
            continue;
        }
        if t.starts_with('|') && cells(t).len() <= COLUMNS && lines.get(at).is_some_and(|l| table_rule(l)) {
            let mut shots = Vec::new();
            let head: Vec<String> = cells(t).into_iter().map(|c| cell(c, &mut shots)).collect();
            let rows = lines[at + 1..].iter().take_while(|l| l.trim().starts_with('|')).take(ROWS);
            let rows: Vec<Vec<String>> = rows
                .map(|l| {
                    let row = cells(l);
                    (0..head.len()).map(|k| row.get(k).map_or_else(String::new, |c| cell(c, &mut shots))).collect()
                })
                .collect();
            at += 1 + rows.len();
            out.push(Block::Table(head, rows));
            push_pictures(&mut out, shots);
            continue;
        }
        if t.len() >= 3 && ['-', '*', '_', '='].iter().any(|&c| t.chars().all(|ch| ch == c)) {
            continue;
        }
        let (raw, pictures) = take_pictures(t);
        let rest = strip_html(&raw).split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        let t = rest.trim();
        let bare = raw.starts_with('<') && raw.ends_with('>') && t == raw;
        pending = pictures;
        if t.is_empty() && !pending.is_empty() {
            push_pictures(&mut out, std::mem::take(&mut pending));
            continue;
        }
        let block = match () {
            _ if t.is_empty() || bare => None,
            _ if t.starts_with('#') => Some(Block::Heading(t.bytes().take_while(|b| *b == b'#').count().min(6) as u8, plain(t.trim_start_matches('#').trim()))),
            _ => match t.get(..6).map(str::to_ascii_lowercase).as_deref() {
                Some("- [x] " | "* [x] ") => Some(Block::Task(true, plain(&t[6..]))),
                Some("- [ ] " | "* [ ] ") => Some(Block::Task(false, plain(&t[6..]))),
                _ if t.starts_with("- ") || t.starts_with("* ") => Some(Block::Bullet(plain(&t[2..]))),
                _ if t.starts_with('>') => {
                    let said = plain(t.trim_start_matches('>').trim());
                    let kind =
                        said.strip_prefix("[!").and_then(|k| k.strip_suffix(']')).filter(|k| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphabetic()));
                    let said = match kind {
                        Some(kind) => kind[..1].to_string() + &kind[1..].to_ascii_lowercase(),
                        None => said,
                    };
                    if let Some(Block::Quote(q)) = out.last_mut() {
                        q.push('\n');
                        q.push_str(&said);
                        continue;
                    }
                    Some(Block::Quote(said))
                }
                _ => {
                    joins = true;
                    if let (Some(Block::Para(p)), true) = (out.last_mut(), joined) {
                        p.push(' ');
                        p.push_str(&plain(t));
                        continue;
                    }
                    Some(Block::Para(plain(t)))
                }
            },
        };
        out.extend(block);
    }
    push_pictures(&mut out, pending);
    if let Some(lines) = code {
        out.push(Block::Code(lines.join("\n")));
    }
    out
}

/// `s` without the inline marks a panel can't style: code ticks, bold, a word's `_emphasis_`, and links reduced to their text.
fn plain(s: &str) -> String {
    let mut code = false;
    let mut emphasis = |w: &str| {
        let was = code;
        code ^= w.matches('`').count() % 2 == 1;
        let core = w.trim_end_matches([',', '.', ':', ';']);
        let inner = core.strip_prefix('_').and_then(|c| c.strip_suffix('_')).filter(|c| !c.is_empty() && !c.starts_with('_') && !c.ends_with('_'));
        match inner.filter(|_| !was && !w.contains('`')) {
            Some(inner) => format!("{inner}{}", &w[core.len()..]),
            None => w.to_string(),
        }
    };
    let mut out = s.split(' ').map(&mut emphasis).collect::<Vec<_>>().join(" ").replace("**", "").replace('`', "");
    let mut from = 0;
    while let Some(open) = out[from..].find('[').map(|i| from + i) {
        let Some(mid) = out[open..].find(']').map(|i| open + i) else { break };
        from = mid;
        let Some(close) = out[mid..].strip_prefix("](").and(out[mid..].find(')')).map(|i| mid + i) else { continue };
        out.replace_range(mid..=close, "");
        out.remove(open);
        from = mid - 1;
    }
    out.trim().to_string()
}

/// `said` as a Markdown quote, ready to answer under.
pub(crate) fn quote(said: &str) -> String {
    let quoted: Vec<String> = said.trim().lines().map(|l| format!("> {l}").trim_end().to_string()).collect();
    format!("{}\n\n", quoted.join("\n"))
}

/// The room above `cur`, as the web's collapsing margins would leave it: a heading sits apart from what came before and close to what follows, list items sit together.
fn space(prev: Option<&Block>, cur: &Block) -> f32 {
    match (prev, cur) {
        (None, _) => 0.,
        (Some(Block::Para(_)), _) => 12.,
        (_, Block::Heading(..)) | (Some(Block::Heading(..)), _) => 4.,
        (Some(Block::Task(..) | Block::Bullet(_)), Block::Task(..) | Block::Bullet(_)) => 0.,
        (Some(Block::Details { .. }), Block::Details { .. }) => 2.,
        _ => 8.,
    }
}

pub(crate) fn selectable_text(id: impl Into<ElementId>, text: impl Into<SharedString>) -> impl IntoElement {
    let text = text.into();
    let styled = StyledText::new(text.clone());
    let layout = styled.layout().clone();
    selectable(id, text, layout, styled)
}

fn checkbox(on: bool) -> Div {
    div()
        .size(px(14.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(if on { TEXT } else { FILL_3 })
        .when(on, |d| d.child(icon("check", 10., ON_TEXT)))
}

/// What flips a `<details>` fold.
pub(crate) type Toggle = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Whether the fold at a key shows what it holds, given whether it starts open, and what flips it.
pub(crate) type Folds<'a> = &'a dyn Fn(&str, bool) -> (bool, Toggle);

/// `md` as the panel's prose.
pub(crate) fn body_view(selection_scope: &str, md: &str, pictures: &mut dyn FnMut(&str, &[Picture]) -> AnyElement, folds: Folds) -> Div {
    let views = views(selection_scope, &blocks(md), pictures, folds);
    div().flex().flex_col().font_family(ui_font()).text_size(px(SIZE)).line_height(px(LINE)).text_color(TEXT_BODY).children(views)
}

fn views(scope: &str, blocks: &[Block], pictures: &mut dyn FnMut(&str, &[Picture]) -> AnyElement, folds: Folds) -> Vec<Div> {
    blocks
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let key = format!("{scope}:{i}");
            let text = |t: String| selectable_text(SharedString::from(key.clone()), t);
            let view = match b.clone() {
                Block::Heading(_, t) => div().text_size(px(15.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(text(t)),
                Block::Para(t) => div().child(text(t)),
                Block::Task(done, t) => div()
                    .min_h(px(28.))
                    .py(px(3.))
                    .flex()
                    .items_start()
                    .gap(px(9.))
                    .child(checkbox(done).mt(px(4.)))
                    .child(div().flex_1().min_w_0().child(text(t))),
                Block::Bullet(t) => div()
                    .py(px(2.))
                    .flex()
                    .items_start()
                    .child(div().w(px(18.)).h(px(LINE)).flex_none().pl(px(5.)).flex().items_center().child(ui::dot(5., TEXT_3)))
                    .child(div().flex_1().min_w_0().child(text(t))),
                Block::Quote(t) => div().pl(px(10.)).border_l_2().border_color(SEPARATOR_STRONG).text_color(TEXT_2).child(text(t)),
                Block::Pictures(p) => div().child(pictures(&key, &p)),
                Block::Code(t) => div()
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(10.))
                    .bg(WELL)
                    .border_1()
                    .border_color(SEPARATOR)
                    .font_family(code_font())
                    .text_size(px(12.5))
                    .line_height(px(LINE))
                    .text_color(TEXT)
                    .child(text(t)),
                Block::Table(head, rows) => table(&key, &head, &rows),
                Block::Details { summary, open, blocks } => {
                    let (shown, toggle) = folds(&key, open);
                    let head = div()
                        .id(SharedString::from(format!("{key}:fold")))
                        .mx(px(-4.))
                        .px(px(4.))
                        .py(px(2.))
                        .flex()
                        .items_start()
                        .gap(px(6.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|s| s.bg(FILL_1))
                        .active(|s| s.bg(FILL_3))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(TEXT)
                        .child(div().h(px(LINE)).flex().items_center().child(icon(if shown { "chevron-down" } else { "chevron-right" }, 12., TEXT_3)))
                        .child(div().flex_1().min_w_0().child(summary))
                        .on_click(toggle);
                    let inside = shown.then(|| {
                        div()
                            .mt(px(4.))
                            .ml(px(5.))
                            .pl(px(13.))
                            .border_l_1()
                            .border_color(SEPARATOR)
                            .flex()
                            .flex_col()
                            .children(views(&key, &blocks, pictures, folds))
                    });
                    div().flex().flex_col().child(head).children(inside)
                }
            };
            view.mt(px(space(i.checked_sub(1).map(|k| &blocks[k]), b)))
        })
        .collect()
}

/// A table with its header shaded, each column an equal share of the width.
fn table(key: &str, head: &[String], rows: &[Vec<String>]) -> Div {
    let row = |r: usize, cells: &[String]| {
        div()
            .flex()
            .when(r > 0, |d| d.border_t_1().border_color(SEPARATOR))
            .when(r == 0, |d| d.bg(FILL_1).font_weight(FontWeight::SEMIBOLD).text_color(TEXT))
            .children(cells.iter().enumerate().map(|(c, t)| {
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(10.))
                    .py(px(6.))
                    .when(c > 0, |d| d.border_l_1().border_color(SEPARATOR))
                    .child(selectable_text(SharedString::from(format!("{key}:{r}:{c}")), t.clone()))
            }))
    };
    let rows = std::iter::once(head).chain(rows.iter().map(Vec::as_slice)).enumerate().map(|(r, cells)| row(r, cells));
    div().rounded(px(10.)).border_1().border_color(SEPARATOR).overflow_hidden().text_size(px(12.5)).line_height(px(18.)).children(rows)
}

#[cfg(test)]
mod tests {
    use super::{Block, Picture, all_pictures, blocks, quote, space};

    fn pic(alt: &str, url: &str) -> Picture {
        Picture { alt: alt.into(), url: url.into() }
    }

    #[test]
    fn images_written_one_after_another_show_as_one_group() {
        let md = "![first](https://github.com/a.png)\n\n<img width=\"300\" alt=\"second\" src=\"https://github.com/b.png\" />\n\nAfter.";
        assert_eq!(
            blocks(md),
            [Block::Pictures(vec![pic("first", "https://github.com/a.png"), pic("second", "https://github.com/b.png")]), Block::Para("After.".into())]
        );
    }

    #[test]
    fn an_image_inside_a_paragraph_shows_after_its_text() {
        assert_eq!(blocks("See ![shot](https://x/s.png) here."), [Block::Para("See here.".into()), Block::Pictures(vec![pic("shot", "https://x/s.png")])]);
    }

    #[test]
    fn a_linked_image_is_the_image_and_its_link_is_dropped() {
        assert_eq!(blocks("[![CI](https://x/ci.png)](https://ci.example)"), [Block::Pictures(vec![pic("CI", "https://x/ci.png")])]);
    }

    #[test]
    fn an_image_tag_is_read_by_its_own_src_not_one_ending_in_src() {
        assert_eq!(blocks("<img data-src='https://x/lazy.png' src='https://x/real.png'>"), [Block::Pictures(vec![pic("", "https://x/real.png")])]);
        assert_eq!(blocks("<img alt=\"no source\">"), []);
    }

    #[test]
    fn images_keep_their_written_order_across_html_and_markdown() {
        assert_eq!(
            blocks("<img src=\"https://x/1.png\"> ![two](https://x/2.png)"),
            [Block::Pictures(vec![pic("", "https://x/1.png"), pic("two", "https://x/2.png")])]
        );
    }

    #[test]
    fn image_syntax_in_inline_code_stays_text() {
        let said = blocks("Write `![alt](url)` or `<img src=\"x\">` to add one.");
        assert!(!said.iter().any(|b| matches!(b, Block::Pictures(_))));
        assert!(matches!(&said[..], [Block::Para(p)] if p.contains("<img src=\"x\">")));
    }

    #[test]
    fn an_image_in_code_stays_code() {
        assert_eq!(blocks("```\n![a](https://x/a.png)\n```"), [Block::Code("![a](https://x/a.png)".into())]);
    }

    #[test]
    fn a_description_reads_as_headings_paragraphs_and_tasks() {
        let md = "## Summary\nA member invites a teammate\nby email.\n\nSecond `para`.\n\n### Testing\n- [x] Accepted once\n- [ ] Expired link\n* plain bullet";
        assert_eq!(
            blocks(md),
            [
                Block::Heading(2, "Summary".into()),
                Block::Para("A member invites a teammate by email.".into()),
                Block::Para("Second para.".into()),
                Block::Heading(3, "Testing".into()),
                Block::Task(true, "Accepted once".into()),
                Block::Task(false, "Expired link".into()),
                Block::Bullet("plain bullet".into()),
            ]
        );
    }

    #[test]
    fn template_comments_and_bare_tags_are_left_out() {
        let md = "<!--\nThank you for contributing!\n-->\n<div>\n<!-- one line -->\nKept **bold** and [a link](https://x.y).\n</div>";
        assert_eq!(blocks(md), [Block::Para("Kept bold and a link.".into())]);
    }

    #[test]
    fn quotes_join_and_code_keeps_its_lines() {
        let md = "> one\n> two\n\n```rust\nfn a() {}\n  b();\n```\n```\nunclosed";
        assert_eq!(blocks(md), [Block::Quote("one\ntwo".into()), Block::Code("fn a() {}\n  b();".into()), Block::Code("unclosed".into())]);
    }

    #[test]
    fn a_bracket_that_is_not_a_link_stays_as_written() {
        assert_eq!(blocks("See [1] and [the docs](https://x.y), or [x]."), [Block::Para("See [1] and the docs, or [x].".into())]);
    }

    #[test]
    fn an_empty_description_has_no_blocks() {
        assert!(blocks("").is_empty());
        assert!(blocks("\n  \n<!-- -->").is_empty());
    }

    #[test]
    fn a_quote_reply_quotes_every_line_then_leaves_room_to_answer() {
        assert_eq!(quote("Does it remember?\n\nOr only the scroll?\n"), "> Does it remember?\n>\n> Or only the scroll?\n\n");
    }

    #[test]
    fn a_heading_sits_apart_from_what_came_before_and_list_items_sit_together() {
        let (h, p, t) = (Block::Heading(2, String::new()), Block::Para(String::new()), Block::Task(false, String::new()));
        assert_eq!([space(None, &h), space(Some(&p), &h), space(Some(&h), &p), space(Some(&p), &t), space(Some(&t), &t)], [0., 12., 4., 12., 0.]);
        assert_eq!(space(Some(&t), &h), 4.);
    }

    #[test]
    fn a_table_reads_as_its_header_and_rows_with_html_breaks_as_new_lines() {
        let md = "**Changes**\n\n|Layer / File(s)|Summary|\n|:---|:---|\n|**Retry** <br> `service.rs`|Re-registers \\| kicks.|\n|Short|\n\nAfter.";
        assert_eq!(
            blocks(md),
            [
                Block::Para("Changes".into()),
                Block::Table(
                    vec!["Layer / File(s)".into(), "Summary".into()],
                    vec![vec!["Retry\nservice.rs".into(), "Re-registers | kicks.".into()], vec!["Short".into(), String::new()]]
                ),
                Block::Para("After.".into()),
            ]
        );
    }

    #[test]
    fn a_details_fold_keeps_its_summary_and_folds_what_it_holds() {
        let md = "<details>\n<summary><strong><picture><img src=\"https://x/cog.svg\" width=\"16\" alt=\"\"></picture> Run configuration</strong></summary>\n<dl>\n<dd>\n<br>\n\n- **Plan**: Advanced\n\n</dd>\n</dl>\n</details>\nAfter.";
        assert_eq!(
            blocks(md),
            [
                Block::Details { summary: "Run configuration".into(), open: false, blocks: vec![Block::Bullet("Plan: Advanced".into())] },
                Block::Para("After.".into())
            ]
        );
    }

    #[test]
    fn nested_folds_and_a_fold_in_code_close_where_they_should() {
        let md = "<details open>\n<summary>Outer</summary>\n\n<details><summary>Inner</summary>\nIn.\n</details>\n\n```\n<details>\n```\n</details>\nOut.";
        let [Block::Details { summary, open: true, blocks: inside }, Block::Para(after)] = &blocks(md)[..] else { panic!("{:?}", blocks(md)) };
        assert_eq!((summary.as_str(), after.as_str()), ("Outer", "Out."));
        assert_eq!(
            inside,
            &[Block::Details { summary: "Inner".into(), open: false, blocks: vec![Block::Para("In.".into())] }, Block::Code("<details>".into())]
        );
    }

    #[test]
    fn an_svg_badge_reads_as_its_alt_and_a_linked_svg_button_is_left_out() {
        let badge = "**3 actionable comments** · <sub><picture><source srcset=\"https://x/major-dark.svg\" /><img width=\"72\" alt=\"Major\" src=\"https://x/major.svg\" /></picture></sub> 1";
        assert_eq!(blocks(badge), [Block::Para("3 actionable comments · Major 1".into())]);
        let button = "<a href=\"https://app.example/stack\"><picture><img src=\"https://x/explain.svg\" alt=\"Explain Change →\" height=\"32\"></picture></a>";
        assert_eq!(blocks(button), []);
    }

    #[test]
    fn inline_comments_tags_and_entities_leave_only_the_text() {
        let md =
            "- [ ] <!-- {\"checkboxId\":\"4b0d\"} --> Ask to <strong title=\"x\">fix</strong> the install&apos;s error\nKeep `<b>` and Vec<String> &amp; more.";
        assert_eq!(blocks(md), [Block::Task(false, "Ask to fix the install's error".into()), Block::Para("Keep <b> and Vec<String> & more.".into())]);
    }

    #[test]
    fn a_word_in_underscores_reads_without_them() {
        assert_eq!(blocks("- _observed_ — a snake_case name, _done_."), [Block::Bullet("observed — a snake_case name, done.".into())]);
    }

    #[test]
    fn an_alert_marker_reads_as_its_kind_and_a_bare_one_stays_text() {
        assert_eq!(blocks("> [!NOTE]\n> Wait."), [Block::Quote("Note\nWait.".into())]);
        assert_eq!(blocks("> [!]"), [Block::Quote("[!]".into())]);
        assert_eq!(blocks("> [!é]"), [Block::Quote("[!é]".into())]);
    }

    #[test]
    fn a_summary_reads_without_its_icon_or_extra_spaces() {
        let md = "<details><summary><strong>Merge Risk:</strong> <strong><img src=\"https://x/r.svg\" alt=\"\"> Minimal</strong></summary>\n</details>";
        assert!(matches!(&blocks(md)[..], [Block::Details { summary, .. }] if summary == "Merge Risk: Minimal"));
    }

    #[test]
    fn inline_code_keeps_entities_and_a_fold_tag_as_written() {
        assert_eq!(blocks("Write `&amp;` for &amp;."), [Block::Para("Write &amp; for &.".into())]);
        let md = "<details><summary>Tags</summary>\nUse `<details>` here.\n</details>\nAfter.";
        assert_eq!(
            blocks(md),
            [Block::Details { summary: "Tags".into(), open: false, blocks: vec![Block::Para("Use <details> here.".into())] }, Block::Para("After.".into())]
        );
    }

    #[test]
    fn a_rule_line_shows_nothing() {
        assert_eq!(blocks("One.\n\n---\n\n=====\nTwo."), [Block::Para("One.".into()), Block::Para("Two.".into())]);
    }

    #[test]
    fn images_inside_a_fold_are_still_found() {
        assert_eq!(all_pictures(blocks("<details><summary>Shots</summary>\n![a](https://x/a.png)\n</details>")), [pic("a", "https://x/a.png")]);
    }

    #[test]
    fn escaped_angle_brackets_and_prose_in_brackets_stay_text() {
        assert_eq!(blocks("&lt;branch-name&gt;"), [Block::Para("<branch-name>".into())]);
        assert_eq!(blocks("Use <a or b> here."), [Block::Para("Use <a or b> here.".into())]);
        assert_eq!(blocks("<table>"), []);
    }

    #[test]
    fn underscores_in_code_and_dunder_names_are_kept() {
        assert_eq!(blocks("Call `a _b_ c` now; __init__ runs."), [Block::Para("Call a _b_ c now; __init__ runs.".into())]);
    }

    #[test]
    fn a_fold_without_its_own_summary_does_not_take_a_nested_one() {
        let md = "<details>\n<details><summary>Inner</summary>\nIn.\n</details>\n</details>";
        assert_eq!(
            blocks(md),
            [Block::Details {
                summary: "Details".into(),
                open: false,
                blocks: vec![Block::Details { summary: "Inner".into(), open: false, blocks: vec![Block::Para("In.".into())] }]
            }]
        );
    }

    #[test]
    fn a_fold_tag_inside_a_comment_does_not_keep_the_fold_open() {
        let md = "<details><summary>S</summary>\n<!-- old <details> -->\n<!--\n<details>\n-->\nIn.\n</details>\nAfter.";
        assert_eq!(blocks(md), [Block::Details { summary: "S".into(), open: false, blocks: vec![Block::Para("In.".into())] }, Block::Para("After.".into())]);
    }

    #[test]
    fn a_pipe_line_over_a_plain_rule_is_not_a_table() {
        assert_eq!(blocks("| quoted\n---"), [Block::Para("| quoted".into())]);
    }

    #[test]
    fn images_in_table_cells_show_under_the_table() {
        let md = "|Before|After|\n|-|-|\n|![a](https://x/a.png)|![b](https://x/b.png)|";
        assert_eq!(
            blocks(md),
            [
                Block::Table(vec!["Before".into(), "After".into()], vec![vec![String::new(), String::new()]]),
                Block::Pictures(vec![pic("a", "https://x/a.png"), pic("b", "https://x/b.png")]),
            ]
        );
    }

    #[test]
    fn html_table_and_quote_tags_leave_their_text() {
        assert_eq!(blocks("<td><a href=\"x\">Preview</a></td>"), [Block::Para("Preview".into())]);
        assert_eq!(blocks("<blockquote><p>Release notes</p></blockquote>"), [Block::Para("Release notes".into())]);
    }

    #[test]
    fn an_open_attribute_with_a_value_still_opens_the_fold() {
        assert!(matches!(&blocks("<details open=\"\"><summary>S</summary>\nIn.\n</details>")[..], [Block::Details { open: true, .. }]));
    }

    #[test]
    fn folds_nested_past_the_limit_read_as_text() {
        let md = format!("{}In.\n{}", "<details>\n".repeat(3000), "</details>\n".repeat(3000));
        fn depth(b: &[Block]) -> usize {
            b.iter().map(|b| if let Block::Details { blocks, .. } = b { 1 + depth(blocks) } else { 0 }).max().unwrap_or(0)
        }
        let started = std::time::Instant::now();
        assert_eq!(depth(&blocks(&md)), super::FOLDS);
        assert!(started.elapsed() < std::time::Duration::from_millis(500));
    }

    #[test]
    fn a_row_opening_with_an_empty_cell_keeps_its_columns() {
        assert_eq!(blocks("|Before|After|\n|-|-|\n||new|"), [Block::Table(vec!["Before".into(), "After".into()], vec![vec![String::new(), "new".into()]])]);
    }

    #[test]
    fn a_fence_inside_a_comment_does_not_swallow_the_fold() {
        let md = "<details><summary>S</summary>\n<!--\n```text\n-->\nIn.\n</details>\nAfter.";
        assert_eq!(blocks(md), [Block::Details { summary: "S".into(), open: false, blocks: vec![Block::Para("In.".into())] }, Block::Para("After.".into())]);
    }

    #[test]
    fn a_huge_table_is_bounded() {
        let wide = format!("{}|\n{}|\n| |", "|h".repeat(4000), "|-".repeat(4000));
        assert!(!blocks(&wide).iter().any(|b| matches!(b, Block::Table(..))));
        let long = format!("|a|b|\n|-|-|\n{}", "|x|y|\n".repeat(1000));
        let rows: usize = blocks(&long).iter().map(|b| if let Block::Table(_, r) = b { r.len() } else { 0 }).sum();
        assert_eq!(rows, super::ROWS);
    }

    #[test]
    fn a_fence_with_text_after_its_backticks_does_not_close_code() {
        let md = "<details><summary>S</summary>\n```\n```not-a-closer\n</details>\n```\n</details>\nAfter.";
        let [Block::Details { blocks: inside, .. }, Block::Para(after)] = &blocks(md)[..] else { panic!("{:?}", blocks(md)) };
        assert_eq!((inside.as_slice(), after.as_str()), (&[Block::Code("```not-a-closer\n</details>".into())][..], "After."));
    }

    #[test]
    fn text_after_a_closing_fold_tag_shows_after_the_fold() {
        assert_eq!(
            blocks("<details><summary>S</summary>\nIn.\n</details> After."),
            [Block::Details { summary: "S".into(), open: false, blocks: vec![Block::Para("In.".into())] }, Block::Para("After.".into())]
        );
    }

    #[test]
    fn a_commented_out_summary_is_not_the_fold_heading() {
        let md = "<details>\n<!-- <summary>Old</summary> -->\n<summary>New</summary>\nIn.\n</details>";
        assert!(matches!(&blocks(md)[..], [Block::Details { summary, .. }] if summary == "New"));
    }
}
