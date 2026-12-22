//! Direct edits of a design's HTML source: one element's text, font size or colour, patched in place so every other
//! byte of the document stays as it was.

use std::collections::HashMap;
use std::ops::ControlFlow;
use std::time::{Duration, Instant};
use tree_sitter::{Node, ParseOptions, ParseState, Parser};

pub const MAX_TEXT: usize = 2_000;
pub const MIN_FONT_PX: f32 = 8.;
pub const MAX_FONT_PX: f32 = 200.;

const MAX_SOURCE: usize = 600_000;
const MAX_DEPTH: usize = 512;
const MAX_SEGMENTS: usize = 32;
/// Parsing deeply nested or badly broken markup grows faster than its size, so it is given up on.
const PARSE_BUDGET: Duration = Duration::from_millis(500);
/// Elements whose text a script, a template engine or the browser's own handling owns.
const DYNAMIC_CONTAINERS: [&str; 6] = ["script", "style", "template", "noscript", "textarea", "title"];
/// Elements whose content the page doesn't show as text.
const UNSHOWN: [&str; 3] = ["script", "style", "template"];
/// Elements that never hold anything; the parser still nests the text after one inside it.
const VOID: [&str; 14] = ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
const TEMPLATE_MARKERS: [&str; 5] = ["{{", "}}", "<%", "${", "{%"];

/// The element the page reported, by what its picker wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target<'a> {
    pub selector: &'a str,
    pub tag: &'a str,
    /// The start of the element's `innerText` on the page, at most 40 characters; empty when unknown.
    pub text: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Text(String),
    /// A font size in CSS pixels, written as an inline `font-size`.
    FontSize(f32),
    /// A CSS colour of a plain kind: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, `hsl()`, `hsla()` or a named colour.
    Color(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotFound,
    Ambiguous,
    Mixed,
    NoText,
    Dynamic,
    InvalidValue,
    Unchanged,
    Differs,
}

impl Refusal {
    /// Why, in words for the person who asked.
    pub fn reason(self) -> &'static str {
        match self {
            Self::NotFound => "That element isn't in the saved source as the page shows it.",
            Self::Ambiguous => "More than one element in the source matches it.",
            Self::Mixed => "Its text is mixed with other elements.",
            Self::NoText => "It has no text of its own.",
            Self::Dynamic => "A script or template fills it in.",
            Self::InvalidValue => "That value isn't one the editor can write.",
            Self::Unchanged => "That is what it already is.",
            Self::Differs => "The saved source doesn't match what the page shows.",
        }
    }
}

/// What the element, found in the source, allows.
#[derive(Clone, Debug, PartialEq)]
pub struct Inspected {
    /// The text a text edit replaces, or why none can.
    pub text: Result<String, Refusal>,
}

/// Finds the one element `target` names in `html`. Style edits are open whenever it is found.
pub fn inspect(html: &str, target: &Target) -> Result<Inspected, Refusal> {
    let (elements, at) = resolve(html, target)?;
    let text = text_span(html, &elements[at]).map(|(start, end)| decode(slice(html, start, end)));
    Ok(Inspected { text })
}

/// `html` with `edit` made to the element `target` names, and nothing else changed.
pub fn apply(html: &str, target: &Target, edit: &Edit) -> Result<String, Refusal> {
    let value = match edit {
        Edit::Text(text) => valid_text(text)?.to_owned(),
        Edit::FontSize(px) => font_value(*px)?,
        Edit::Color(css) => valid_color(css)?.to_owned(),
    };
    let (elements, at) = resolve(html, target)?;
    let element = &elements[at];
    let out = match edit {
        Edit::Text(_) => edit_text(html, element, &value)?,
        Edit::FontSize(_) => edit_style(html, element, "font-size", &value)?,
        Edit::Color(_) => edit_style(html, element, "color", &value)?,
    };
    confirm(&out, target, edit, &value)?;
    Ok(out)
}

/// The source of the element `target` names, start tag through end tag, cut after `max_chars` characters with a `…`
/// when it is longer. `None` whenever [`inspect`] would refuse.
pub fn context(html: &str, target: &Target, max_chars: usize) -> Option<String> {
    let (elements, at) = resolve(html, target).ok()?;
    let (start, end) = elements[at].outer;
    let source = html.get(start..end)?;
    match source.char_indices().nth(max_chars) {
        Some((cut, _)) => Some(format!("{}…", &source[..cut])),
        None => Some(source.to_owned()),
    }
}

/// The next font size a step of about 12% away, in whole pixels, kept within the editor's bounds.
pub fn stepped_font(px: f32, larger: bool) -> f32 {
    let next = if larger { px * 1.12 } else { px / 1.12 };
    next.round().clamp(MIN_FONT_PX, MAX_FONT_PX)
}

enum Item {
    /// A run of text and entities between two other nodes: the source span from its first byte to its last.
    Text(usize, usize),
    Break,
    Child(usize),
}

struct Value {
    start: usize,
    end: usize,
    quote: Option<u8>,
}

struct Attr {
    name: String,
    end: usize,
    has_eq: bool,
    value: Option<Value>,
}

struct Element {
    tag: String,
    parent: Option<usize>,
    nth: usize,
    attrs: Vec<Attr>,
    content: Vec<Item>,
    /// Start tag through end tag, or what there is of it.
    outer: (usize, usize),
    /// Where an attribute can be added: after the last one, or the tag name.
    insert_at: usize,
    /// Its own start tag, or the region it sits in, didn't parse cleanly.
    tainted: bool,
    /// Something in it didn't parse as text or elements.
    text_unsure: bool,
    /// In or is a script, template, … or holds a template marker the parser tripped over.
    dynamic: bool,
}

struct Frame {
    parent: Option<usize>,
    tainted: bool,
    in_error: bool,
}

struct Tag {
    name: String,
    attrs: Vec<Attr>,
    insert_at: usize,
    complete: bool,
}

fn slice(html: &str, start: usize, end: usize) -> &str {
    html.get(start..end).unwrap_or("")
}

fn is_html_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\x0c' | b'\r')
}

fn trim_html(html: &str, start: usize, end: usize) -> (usize, usize) {
    let bytes = html.as_bytes();
    let (mut s, mut e) = (start.min(bytes.len()), end.min(bytes.len()));
    while s < e && is_html_space(bytes[s]) {
        s += 1;
    }
    while e > s && is_html_space(bytes[e - 1]) {
        e -= 1;
    }
    (s, e)
}

/// Every element the parse shows, in document order. `None` when the document is too deep or won't parse at all.
fn index(html: &str) -> Option<Vec<Element>> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_html::LANGUAGE.into()).ok()?;
    let started = Instant::now();
    let mut over_budget = |_: &ParseState| if started.elapsed() > PARSE_BUDGET { ControlFlow::Break(()) } else { ControlFlow::Continue(()) };
    let bytes = html.as_bytes();
    let options = ParseOptions::new().progress_callback(&mut over_budget);
    let tree = parser.parse_with_options(&mut |at, _| &bytes[at.min(bytes.len())..], None, Some(options))?;
    let mut build = Build { elements: Vec::new(), frames: Vec::new(), counts: HashMap::new(), poisoned: false };
    let mut cursor = tree.walk();
    loop {
        let pushed = build.visit(html, cursor.node())?;
        if pushed && cursor.goto_first_child() {
            continue;
        }
        if pushed {
            build.frames.pop();
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return Some(build.elements);
            }
            build.frames.pop();
        }
    }
}

struct Build {
    elements: Vec<Element>,
    frames: Vec<Frame>,
    /// How many of each tag a parent has had so far, whichever frame its children came in.
    counts: HashMap<(Option<usize>, String), usize>,
    /// Set once the source holds something a browser may read as a comment that swallows the rest,
    /// after which nothing can be told apart from it.
    poisoned: bool,
}

impl Build {
    /// Records `node`; whether it opened a frame its children belong to.
    fn visit(&mut self, html: &str, node: Node) -> Option<bool> {
        if node.is_missing() {
            return Some(false);
        }
        if node.kind() == "document" {
            self.frames.push(Frame { parent: None, tainted: false, in_error: false });
            return Some(true);
        }
        let (parent, tainted, in_error) = {
            let top = self.frames.last()?;
            (top.parent, top.tainted, top.in_error)
        };
        match node.kind() {
            "element" | "script_element" | "style_element" => {
                let start_tag = node.child(0).filter(|c| matches!(c.kind(), "start_tag" | "self_closing_tag"));
                let Some(start_tag) = start_tag else {
                    self.mark_unsure(parent);
                    return Some(false);
                };
                let at = self.open(html, start_tag, node.byte_range())?;
                let element = &self.elements[at];
                let opaque = node.kind() != "element" || matches!(element.tag.as_str(), "textarea" | "title");
                if opaque || node.child_count() < 2 {
                    return Some(false);
                }
                let frame = if VOID.contains(&element.tag.as_str()) {
                    Frame { parent, tainted, in_error }
                } else {
                    Frame { parent: Some(at), tainted: element.tainted, in_error: false }
                };
                self.push(frame)
            }
            "start_tag" | "self_closing_tag" if in_error => {
                self.open(html, node, node.byte_range())?;
                Some(false)
            }
            "text" | "entity" => {
                self.add_text(html, parent, node.start_byte(), node.end_byte());
                Some(false)
            }
            "comment" => {
                if let Some(p) = parent {
                    self.elements[p].content.push(Item::Break);
                }
                Some(false)
            }
            "erroneous_end_tag" => {
                self.stray_end_tag(parent, html.get(node.byte_range())?);
                Some(false)
            }
            "ERROR" => {
                let text = html.get(node.byte_range())?;
                if !text.contains('<') && !in_error {
                    self.add_text(html, parent, node.start_byte(), node.end_byte());
                    return Some(false);
                }
                if self.stray_end_tag(parent, text) {
                    return Some(false);
                }
                let mut cursor = node.walk();
                self.poisoned |= node.children(&mut cursor).any(|c| c.kind() == "<!");
                if let Some(p) = parent {
                    self.elements[p].text_unsure = true;
                    self.elements[p].dynamic |= has_marker(text);
                }
                self.push(Frame { parent, tainted: true, in_error: true })
            }
            _ => Some(false),
        }
    }

    fn push(&mut self, frame: Frame) -> Option<bool> {
        if self.frames.len() > MAX_DEPTH {
            return None;
        }
        self.frames.push(frame);
        Some(true)
    }

    fn mark_unsure(&mut self, parent: Option<usize>) {
        if let Some(p) = parent {
            self.elements[p].text_unsure = true;
        }
    }

    /// A browser makes an empty element of a lone `</p>` or `</br>`, which moves the count of the siblings after it.
    fn stray_end_tag(&mut self, parent: Option<usize>, text: &str) -> bool {
        let name = text.trim().strip_prefix("</").and_then(|t| t.strip_suffix('>')).map(str::trim);
        let Some(tag) = ["p", "br"].into_iter().find(|t| name.is_some_and(|n| n.eq_ignore_ascii_case(t))) else {
            return false;
        };
        *self.counts.entry((parent, tag.to_owned())).or_insert(0) += 1;
        true
    }

    fn add_text(&mut self, html: &str, parent: Option<usize>, start: usize, end: usize) {
        let Some(p) = parent else { return };
        let element = &mut self.elements[p];
        if let Some(Item::Text(_, last_end)) = element.content.last_mut() {
            if !slice(html, *last_end, start).bytes().all(is_html_space) || html.get(*last_end..start).is_none() {
                element.text_unsure = true;
            }
            *last_end = end;
            return;
        }
        element.content.push(Item::Text(start, end));
    }

    /// Adds the element whose start tag is `start_tag` to the frame on top.
    fn open(&mut self, html: &str, start_tag: Node, outer: std::ops::Range<usize>) -> Option<usize> {
        let top = self.frames.last()?;
        let tag = read_tag(html, start_tag);
        let outer = if VOID.contains(&tag.name.as_str()) { start_tag.byte_range() } else { outer };
        let count = self.counts.entry((top.parent, tag.name.clone())).or_insert(0);
        *count += 1;
        let at = self.elements.len();
        let inherited = top.parent.is_some_and(|p| self.elements[p].dynamic);
        self.elements.push(Element {
            dynamic: inherited || DYNAMIC_CONTAINERS.contains(&tag.name.as_str()),
            nth: *count,
            parent: top.parent,
            tainted: self.poisoned || top.tainted || !tag.complete,
            tag: tag.name,
            attrs: tag.attrs,
            content: Vec::new(),
            outer: (outer.start, outer.end),
            insert_at: tag.insert_at,
            text_unsure: false,
        });
        if let Some(p) = top.parent {
            self.elements[p].content.push(Item::Child(at));
        }
        Some(at)
    }
}

fn read_tag(html: &str, node: Node) -> Tag {
    let mut tag = Tag { name: String::new(), attrs: Vec::new(), insert_at: node.start_byte(), complete: !node.has_error() };
    let mut closed = false;
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "tag_name" => match html.get(child.byte_range()) {
                Some(name) => {
                    tag.name = name.to_ascii_lowercase();
                    tag.insert_at = child.end_byte();
                }
                None => tag.complete = false,
            },
            "attribute" => match read_attr(html, child) {
                Some(attr) => {
                    tag.insert_at = child.end_byte();
                    tag.attrs.push(attr);
                }
                None => tag.complete = false,
            },
            ">" | "/>" => closed = !child.is_missing() && child.end_byte() > child.start_byte(),
            _ => {}
        }
    }
    tag.complete &= closed && !tag.name.is_empty();
    tag
}

fn read_attr(html: &str, node: Node) -> Option<Attr> {
    let mut attr = Attr { name: String::new(), end: node.end_byte(), has_eq: false, value: None };
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "attribute_name" => attr.name = html.get(child.byte_range())?.to_ascii_lowercase(),
            "=" => attr.has_eq = true,
            "attribute_value" => attr.value = Some(Value { start: child.start_byte(), end: child.end_byte(), quote: None }),
            "quoted_attribute_value" => {
                let (start, end) = (child.start_byte(), child.end_byte());
                let quote = *html.as_bytes().get(start)?;
                if end < start + 2 || html.as_bytes().get(end - 1) != Some(&quote) {
                    return None;
                }
                attr.value = Some(Value { start: start + 1, end: end - 1, quote: Some(quote) });
            }
            _ => {}
        }
    }
    (!attr.name.is_empty()).then_some(attr)
}

enum Segment<'a> {
    Id(&'a str),
    Tag { tag: String, class: Option<&'a str>, nth: Option<usize> },
}

fn parse_selector(selector: &str) -> Option<Vec<Segment<'_>>> {
    let segments: Vec<&str> = selector.split(" > ").collect();
    if segments.len() > MAX_SEGMENTS {
        return None;
    }
    segments.into_iter().map(parse_segment).collect()
}

fn parse_segment(segment: &str) -> Option<Segment<'_>> {
    if segment.contains(char::is_whitespace) {
        return None;
    }
    if let Some(id) = segment.strip_prefix('#') {
        return (!id.is_empty()).then_some(Segment::Id(id));
    }
    let (rest, nth) = match segment.split_once(":nth-of-type(") {
        Some((rest, tail)) => {
            let n: usize = tail.strip_suffix(')')?.parse().ok().filter(|n| *n >= 1)?;
            (rest, Some(n))
        }
        None => (segment, None),
    };
    let (tag, class) = match rest.split_once('.') {
        Some((tag, class)) if !class.is_empty() => (tag, Some(class)),
        Some(_) => return None,
        None => (rest, None),
    };
    (!tag.is_empty()).then(|| Segment::Tag { tag: tag.to_ascii_lowercase(), class, nth })
}

fn attr_value<'h>(html: &'h str, element: &Element, name: &str) -> Option<&'h str> {
    let attr = element.attrs.iter().find(|a| a.name == name)?;
    attr.value.as_ref().map(|v| slice(html, v.start, v.end))
}

fn segment_matches(html: &str, element: &Element, segment: &Segment) -> bool {
    match segment {
        Segment::Id(id) => attr_value(html, element, "id") == Some(id),
        Segment::Tag { tag, class, nth } => {
            element.tag == *tag
                && nth.is_none_or(|n| element.nth == n)
                && class.is_none_or(|c| attr_value(html, element, "class").is_some_and(|v| v.split_ascii_whitespace().any(|x| x == c)))
        }
    }
}

/// Whether `elements[at]` ends the chain `segments`, each segment the parent of the one after.
fn chain_matches(html: &str, elements: &[Element], at: usize, segments: &[Segment]) -> bool {
    let mut current = at;
    for (i, segment) in segments.iter().enumerate().rev() {
        let element = &elements[current];
        if !segment_matches(html, element, segment) {
            return false;
        }
        if i > 0 {
            match element.parent {
                Some(parent) => current = parent,
                None => return false,
            }
        }
    }
    true
}

/// The one element `target` names, with the index it was found in.
fn resolve(html: &str, target: &Target) -> Result<(Vec<Element>, usize), Refusal> {
    if html.len() > MAX_SOURCE {
        return Err(Refusal::NotFound);
    }
    let segments = parse_selector(target.selector).ok_or(Refusal::NotFound)?;
    let elements = index(html).ok_or(Refusal::NotFound)?;
    let mut found = (0..elements.len()).filter(|&i| chain_matches(html, &elements, i, &segments));
    let at = found.next().ok_or(Refusal::NotFound)?;
    if found.next().is_some() {
        return Err(Refusal::Ambiguous);
    }
    let element = &elements[at];
    if element.tainted || !target.tag.eq_ignore_ascii_case(&element.tag) {
        return Err(Refusal::NotFound);
    }
    if !agrees(html, &elements, at, target.text) {
        return Err(Refusal::Differs);
    }
    Ok((elements, at))
}

fn squash(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect()
}

/// Whether the page's sample of the element's text is the start of what the source says, or the source's is of the sample's.
fn agrees(html: &str, elements: &[Element], at: usize, sample: &str) -> bool {
    let sample = squash(sample);
    if sample.is_empty() {
        return true;
    }
    let source = squash(&descendant_text(html, elements, at));
    !source.is_empty() && (source.starts_with(&sample) || sample.starts_with(&source))
}

fn descendant_text(html: &str, elements: &[Element], at: usize) -> String {
    let mut out = String::new();
    let mut stack = vec![(at, 0)];
    while let Some((element, position)) = stack.pop() {
        let Some(item) = elements[element].content.get(position) else { continue };
        stack.push((element, position + 1));
        match item {
            Item::Text(start, end) => out.push_str(&decode(slice(html, *start, *end))),
            Item::Break => {}
            Item::Child(child) => {
                if !UNSHOWN.contains(&elements[*child].tag.as_str()) {
                    stack.push((*child, 0));
                }
            }
        }
    }
    out
}

fn has_marker(text: &str) -> bool {
    TEMPLATE_MARKERS.iter().any(|m| text.contains(m))
}

/// The bytes of the element's one direct text, without the whitespace around it, when a person may edit them.
fn text_span(html: &str, element: &Element) -> Result<(usize, usize), Refusal> {
    if element.dynamic || element.attrs.iter().any(|a| a.name == "contenteditable") {
        return Err(Refusal::Dynamic);
    }
    let span = text_run(html, element)?;
    if has_marker(slice(html, span.0, span.1)) {
        return Err(Refusal::Dynamic);
    }
    Ok(span)
}

fn text_run(html: &str, element: &Element) -> Result<(usize, usize), Refusal> {
    if element.text_unsure {
        return Err(Refusal::NotFound);
    }
    let mut runs = element.content.iter().filter_map(|item| match item {
        Item::Text(start, end) => Some(trim_html(html, *start, *end)).filter(|(s, e)| s < e),
        _ => None,
    });
    let span = runs.next().ok_or(Refusal::NoText)?;
    if runs.next().is_some() {
        return Err(Refusal::Mixed);
    }
    Ok(span)
}

fn splice(html: &str, start: usize, end: usize, with: &str) -> String {
    let mut out = String::with_capacity(html.len() + with.len());
    out.push_str(slice(html, 0, start));
    out.push_str(with);
    out.push_str(slice(html, end, html.len()));
    out
}

/// Entities the editor reads: the common named ones and numeric references. Any other stays as written.
fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match entity_at(rest) {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The character the entity `text` starts with stands for, and how long the entity is.
fn entity_at(text: &str) -> Option<(char, usize)> {
    let tail = text.strip_prefix('&')?;
    let end = tail.find(';').filter(|end| *end <= 10)?;
    Some((entity_char(&tail[..end])?, end + 2))
}

/// `raw` decoded, with where each byte of it, and its end, is in `raw`. `None` when it has an entity a browser may read
/// and `entity_at` does not: it could stand for a quote or a `;`.
fn decoded_style(raw: &str) -> Option<(String, Vec<usize>)> {
    let (mut out, mut from, mut at) = (String::with_capacity(raw.len()), Vec::with_capacity(raw.len() + 1), 0);
    while let Some(first) = raw[at..].chars().next() {
        let (c, len) = match entity_at(&raw[at..]) {
            Some(entity) => entity,
            None if first == '&' => {
                let tail = &raw[at + 1..];
                let name = tail.len() - tail.trim_start_matches(|c: char| c.is_ascii_alphanumeric()).len();
                let unread = tail.starts_with('#') || (name > 0 && tail[name..].starts_with(';')) || tail.to_ascii_lowercase().starts_with("quot");
                if unread {
                    return None;
                }
                (first, 1)
            }
            None => (first, first.len_utf8()),
        };
        out.push(c);
        from.resize(out.len(), at);
        at += len;
    }
    from.push(at);
    Some((out, from))
}

fn entity_char(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{a0}'),
        _ => {
            let digits = name.strip_prefix('#')?;
            let code = match digits.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => digits.parse().ok()?,
            };
            char::from_u32(code).filter(|c| *c != '\0')
        }
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn valid_text(text: &str) -> Result<&str, Refusal> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > MAX_TEXT || text.chars().any(char::is_control) {
        return Err(Refusal::InvalidValue);
    }
    Ok(text)
}

fn edit_text(html: &str, element: &Element, new: &str) -> Result<String, Refusal> {
    let (start, end) = text_span(html, element)?;
    if decode(slice(html, start, end)) == new {
        return Err(Refusal::Unchanged);
    }
    Ok(splice(html, start, end, &escape(new)))
}

fn font_value(px: f32) -> Result<String, Refusal> {
    if !px.is_finite() || !(MIN_FONT_PX..=MAX_FONT_PX).contains(&px) {
        return Err(Refusal::InvalidValue);
    }
    let rounded = (f64::from(px) * 100.).round() / 100.;
    Ok(format!("{rounded}px"))
}

#[rustfmt::skip]
const NAMED_COLORS: [&str; 150] = [
    "aliceblue", "antiquewhite", "aqua", "aquamarine", "azure", "beige", "bisque", "black", "blanchedalmond", "blue", "blueviolet", "brown",
    "burlywood", "cadetblue", "chartreuse", "chocolate", "coral", "cornflowerblue", "cornsilk", "crimson", "cyan", "darkblue", "darkcyan",
    "darkgoldenrod", "darkgray", "darkgreen", "darkgrey", "darkkhaki", "darkmagenta", "darkolivegreen", "darkorange", "darkorchid", "darkred",
    "darksalmon", "darkseagreen", "darkslateblue", "darkslategray", "darkslategrey", "darkturquoise", "darkviolet", "deeppink", "deepskyblue",
    "dimgray", "dimgrey", "dodgerblue", "firebrick", "floralwhite", "forestgreen", "fuchsia", "gainsboro", "ghostwhite", "gold", "goldenrod",
    "gray", "green", "greenyellow", "grey", "honeydew", "hotpink", "indianred", "indigo", "ivory", "khaki", "lavender", "lavenderblush",
    "lawngreen", "lemonchiffon", "lightblue", "lightcoral", "lightcyan", "lightgoldenrodyellow", "lightgray", "lightgreen", "lightgrey",
    "lightpink", "lightsalmon", "lightseagreen", "lightskyblue", "lightslategray", "lightslategrey", "lightsteelblue", "lightyellow", "lime",
    "limegreen", "linen", "magenta", "maroon", "mediumaquamarine", "mediumblue", "mediumorchid", "mediumpurple", "mediumseagreen",
    "mediumslateblue", "mediumspringgreen", "mediumturquoise", "mediumvioletred", "midnightblue", "mintcream", "mistyrose", "moccasin",
    "navajowhite", "navy", "oldlace", "olive", "olivedrab", "orange", "orangered", "orchid", "palegoldenrod", "palegreen", "paleturquoise",
    "palevioletred", "papayawhip", "peachpuff", "peru", "pink", "plum", "powderblue", "purple", "rebeccapurple", "red", "rosybrown",
    "royalblue", "saddlebrown", "salmon", "sandybrown", "seagreen", "seashell", "sienna", "silver", "skyblue", "slateblue", "slategray",
    "slategrey", "snow", "springgreen", "steelblue", "tan", "teal", "thistle", "tomato", "turquoise", "violet", "wheat", "white", "whitesmoke",
    "yellow", "yellowgreen", "transparent", "currentcolor",
];

fn unsigned_number(text: &str) -> bool {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    match text.split_once('.') {
        Some((whole, fraction)) => (whole.is_empty() || digits(whole)) && digits(fraction),
        None => digits(text),
    }
}

/// Whether `args` are what `name` takes, in commas or in spaces with a slash before the alpha. Stricter than the newest
/// browsers, which mix numbers and percentages: an older one would drop the declaration.
fn color_arguments(name: &str, args: &str) -> bool {
    let percent = |v: &str| v.strip_suffix('%').is_some_and(unsigned_number);
    let (channels, alpha): (Vec<&str>, Option<&str>) = if args.contains(',') {
        let mut parts: Vec<&str> = args.split(',').map(|part| part.trim_matches(' ')).collect();
        let alpha = (parts.len() == 4).then(|| parts.remove(3));
        (parts, alpha)
    } else {
        let (channels, alpha) = args.split_once('/').map_or((args, None), |(channels, alpha)| (channels, Some(alpha.trim_matches(' '))));
        (channels.split(' ').filter(|part| !part.is_empty()).collect(), alpha)
    };
    let [first, second, third] = channels[..] else { return false };
    let fits = match name {
        "rgb" | "rgba" => channels.iter().all(|v| unsigned_number(v)) || channels.iter().all(|v| percent(v)),
        "hsl" | "hsla" => unsigned_number(first.strip_suffix("deg").unwrap_or(first)) && percent(second) && percent(third),
        _ => false,
    };
    fits && alpha.is_none_or(|a| unsigned_number(a) || percent(a))
}

fn valid_color(css: &str) -> Result<&str, Refusal> {
    let css = css.trim();
    let lower = css.to_ascii_lowercase();
    let ok = if let Some(hex) = lower.strip_prefix('#') {
        matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
    } else if let Some((name, args)) = lower.split_once('(') {
        args.strip_suffix(')').is_some_and(|args| color_arguments(name, args))
    } else {
        lower.len() <= 20 && NAMED_COLORS.contains(&lower.as_str())
    };
    if ok { Ok(css) } else { Err(Refusal::InvalidValue) }
}

/// The spans of the declarations in a `style` value, split on the `;` outside strings, parentheses and comments.
fn declarations(style: &str) -> Vec<(usize, usize)> {
    let bytes = style.as_bytes();
    let (mut spans, mut start, mut depth, mut quote, mut i) = (Vec::new(), 0, 0usize, None, 0);
    while i < bytes.len() {
        match (quote, bytes[i]) {
            (Some(_), b'\\') | (None, b'\\') => i += 1,
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, c @ (b'"' | b'\'')) => quote = Some(c),
            (None, b'(') => depth += 1,
            (None, b')') => depth = depth.saturating_sub(1),
            (None, b'/') if bytes.get(i + 1) == Some(&b'*') => {
                i = style.get(i + 2..).and_then(|rest| rest.find("*/")).map_or(bytes.len(), |end| i + 2 + end + 1);
            }
            (None, b';') if depth == 0 => {
                spans.push((start, i));
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    spans.push((start, bytes.len()));
    spans
}

/// `value` without its trailing `!important`, if it has one.
fn without_important(value: &str) -> Option<&str> {
    let head = value.get(..value.len().checked_sub("important".len())?)?;
    value.get(head.len()..)?.eq_ignore_ascii_case("important").then_some(())?;
    Some(head.trim_end().strip_suffix('!')?.trim_end())
}

fn edit_style(html: &str, element: &Element, property: &str, value: &str) -> Result<String, Refusal> {
    let Some(attr) = element.attrs.iter().find(|a| a.name == "style") else {
        return Ok(splice(html, element.insert_at, element.insert_at, &format!(" style=\"{property}: {value}\"")));
    };
    let Some(slot) = &attr.value else {
        if attr.has_eq {
            return Err(Refusal::NotFound);
        }
        return Ok(splice(html, attr.end, attr.end, &format!("=\"{property}: {value}\"")));
    };
    let raw = slice(html, slot.start, slot.end);
    let (style, source) = decoded_style(raw).ok_or(Refusal::NotFound)?;
    let style = style.as_str();
    let quoted = slot.quote.is_some();
    let used = declarations(style)
        .into_iter()
        .filter_map(|(start, end)| {
            let colon = start + style.get(start..end)?.find(':')?;
            style.get(start..colon)?.trim().eq_ignore_ascii_case(property).then_some((colon, end))
        })
        .max_by_key(|(colon, end)| (without_important(style[colon + 1..*end].trim()).is_some(), *colon));
    let edited = match used {
        Some((colon, end)) => {
            let body = &style[colon + 1..end];
            let lead = body.len() - body.trim_start().len();
            let trimmed = body.trim();
            let from = colon + 1 + lead;
            let to = from + without_important(trimmed).unwrap_or(trimmed).len();
            if style[from..to].eq_ignore_ascii_case(value) {
                return Err(Refusal::Unchanged);
            }
            let with = if from == to { format!(" {value}") } else { value.to_owned() };
            splice(raw, source[from], source[to], &with)
        }
        None => {
            let declaration = if quoted { format!("{property}: {value}") } else { format!("{property}:{value}") };
            let end = style.trim_end().len();
            let space = if quoted { " " } else { "" };
            if end == 0 {
                declaration
            } else if style[..end].ends_with(';') {
                splice(raw, source[end], source[end], &format!("{space}{declaration};"))
            } else {
                splice(raw, source[end], source[end], &format!(";{space}{declaration}"))
            }
        }
    };
    let unsafe_unquoted = !quoted && value.bytes().any(|b| is_html_space(b) || b"\"'=<>`".contains(&b));
    let written = if unsafe_unquoted {
        let quote = ['"', '\''].into_iter().find(|q| !edited.contains(*q)).ok_or(Refusal::NotFound)?;
        format!("{quote}{edited}{quote}")
    } else {
        edited
    };
    Ok(splice(html, slot.start, slot.end, &written))
}

/// Reads the edit back from the patched source, so a splice that parses differently than meant is never returned.
fn confirm(out: &str, target: &Target, edit: &Edit, value: &str) -> Result<(), Refusal> {
    let (elements, at) = resolve(out, &Target { text: "", ..*target }).map_err(|_| Refusal::NotFound)?;
    if let Edit::Text(_) = edit {
        let (start, end) = text_run(out, &elements[at])?;
        if decode(slice(out, start, end)) != value {
            return Err(Refusal::NotFound);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at<'a>(selector: &'a str, tag: &'a str) -> Target<'a> {
        Target { selector, tag, text: "" }
    }

    fn set(html: &str, selector: &str, tag: &str, new: &str) -> Result<String, Refusal> {
        apply(html, &at(selector, tag), &Edit::Text(new.into()))
    }

    fn read(html: &str, selector: &str, tag: &str) -> Result<String, Refusal> {
        inspect(html, &at(selector, tag)).and_then(|i| i.text)
    }

    fn size(html: &str, selector: &str, tag: &str, px: f32) -> Result<String, Refusal> {
        apply(html, &at(selector, tag), &Edit::FontSize(px))
    }

    fn paint(html: &str, selector: &str, tag: &str, css: &str) -> Result<String, Refusal> {
        apply(html, &at(selector, tag), &Edit::Color(css.into()))
    }

    /// A refusal, or exactly the patch a careful reader would make.
    fn refused_or(result: Result<String, Refusal>, expected: &str) {
        match result {
            Ok(out) => assert_eq!(out, expected),
            Err(refusal) => assert_eq!(refusal, Refusal::NotFound),
        }
    }

    #[test]
    fn a_text_edit_keeps_a_nested_icon_and_the_attributes_byte_identical() {
        let html = "<div><button class=\"btn\" data-x='1' disabled><svg width=\"16\" height=\"16\"><path d=\"M0 0\"/></svg> Save</button></div>";
        let out = set(html, "button", "button", "Save changes").unwrap();
        assert_eq!(out, html.replace("</svg> Save<", "</svg> Save changes<"));
    }

    #[test]
    fn a_repeated_label_is_refused_unless_its_selector_is_unique() {
        let html = "<ul><li><a id=\"x\">Learn more</a></li><li><a>Learn more</a></li><li><a>Learn more</a></li></ul>";
        assert_eq!(set(html, "a", "a", "Go"), Err(Refusal::Ambiguous));
        assert_eq!(read(html, "a", "a"), Err(Refusal::Ambiguous));
        let second = set(html, "li:nth-of-type(2) > a", "a", "Go").unwrap();
        assert_eq!(second, "<ul><li><a id=\"x\">Learn more</a></li><li><a>Go</a></li><li><a>Learn more</a></li></ul>");
        let by_id = set(html, "#x", "a", "Go").unwrap();
        assert_eq!(by_id, html.replacen("Learn more", "Go", 1));
    }

    #[test]
    fn a_duplicate_id_is_ambiguous_and_the_nth_of_type_path_resolves_one() {
        let html = "<div id=\"a\"><p>one</p></div><div id=\"a\"><p>two</p></div>";
        assert_eq!(set(html, "#a", "div", "x"), Err(Refusal::Ambiguous));
        assert_eq!(set(html, "#a > p", "p", "x"), Err(Refusal::Ambiguous));
        let out = set(html, "div:nth-of-type(2) > p", "p", "x").unwrap();
        assert_eq!(out, html.replace("two", "x"));
    }

    #[test]
    fn a_selector_chain_is_not_rooted_at_html() {
        let html = "<main><section><h2 class=\"title\">T</h2></section><h2 class=\"title\">U</h2></main>";
        assert_eq!(read(html, "section > h2.title", "h2").unwrap(), "T");
        assert_eq!(read(html, "main > h2.title", "h2").unwrap(), "U");
        assert_eq!(read(html, "h2.title", "h2"), Err(Refusal::Ambiguous));
        assert_eq!(read(html, "body > main > section > h2.title", "h2"), Err(Refusal::NotFound));
        assert_eq!(read(html, "html > body > main", "main"), Err(Refusal::NotFound));
    }

    #[test]
    fn a_tag_that_differs_from_the_picked_one_is_not_found() {
        let html = "<h2 class=\"title\">T</h2>";
        assert_eq!(set(html, "h2.title", "h1", "x"), Err(Refusal::NotFound));
        assert_eq!(set(html, "h2.title", "H2", "x"), Ok("<h2 class=\"title\">x</h2>".into()));
    }

    #[test]
    fn a_missing_element_is_not_found() {
        assert_eq!(read("<p>a</p>", "h1", "h1"), Err(Refusal::NotFound));
        assert_eq!(read("<p>a</p>", "#nope", "p"), Err(Refusal::NotFound));
        assert_eq!(read("<p>a</p>", "p:nth-of-type(2)", "p"), Err(Refusal::NotFound));
        assert_eq!(read("<p class=\"a b\">a</p>", "p.c", "p"), Err(Refusal::NotFound));
        assert_eq!(read("<p class=\"a b\">a</p>", "p.b", "p").unwrap(), "a");
        assert_eq!(read("<p>a</p>", "not a selector", "p"), Err(Refusal::NotFound));
    }

    #[test]
    fn mixed_content_is_refused_for_text_but_open_to_style() {
        let html = "<p>Hello <b>x</b> world</p>";
        assert_eq!(set(html, "p", "p", "x"), Err(Refusal::Mixed));
        assert_eq!(inspect(html, &at("p", "p")).unwrap().text, Err(Refusal::Mixed));
        assert_eq!(size(html, "p", "p", 20.).unwrap(), "<p style=\"font-size: 20px\">Hello <b>x</b> world</p>");
        assert_eq!(set("<p>A<!-- c -->B</p>", "p", "p", "x"), Err(Refusal::Mixed));
    }

    #[test]
    fn an_element_with_no_text_of_its_own_has_nothing_to_edit() {
        assert_eq!(set("<div></div>", "div", "div", "x"), Err(Refusal::NoText));
        assert_eq!(set("<div> \r\n <i></i> <!-- c --> </div>", "div", "div", "x"), Err(Refusal::NoText));
        assert_eq!(set("<div><b>x</b></div>", "div", "div", "x"), Err(Refusal::NoText));
        assert_eq!(inspect("<div></div>", &at("div", "div")).unwrap().text, Err(Refusal::NoText));
    }

    #[test]
    fn only_the_one_text_node_is_replaced_beside_whitespace_and_siblings() {
        let html = "<div>\n  <i class=\"ic\"></i>\n  Hello\n  <!-- note -->\n  <br>\n</div>";
        assert_eq!(set(html, "div", "div", "Bye").unwrap(), html.replace("Hello", "Bye"));
    }

    #[test]
    fn entities_are_decoded_for_inspection_and_escaped_on_write() {
        let html = "<p>R&amp;D&nbsp;&#65;&#x42; &foo; &lt;3 &quot;&apos;&gt;</p>";
        assert_eq!(read(html, "p", "p").unwrap(), "R&D\u{a0}AB &foo; <3 \"'>");
        assert_eq!(set("<p>old</p>", "p", "p", "R&D <3").unwrap(), "<p>R&amp;D &lt;3</p>");
        assert_eq!(set("<p>old</p>", "p", "p", "a > b &amp; c").unwrap(), "<p>a &gt; b &amp;amp; c</p>");
        assert_eq!(read("<p>R&amp;D &lt;3</p>", "p", "p").unwrap(), "R&D <3");
    }

    #[test]
    fn a_lone_ampersand_in_the_text_is_part_of_it() {
        assert_eq!(read("<p>Tom & Jerry</p>", "p", "p").unwrap(), "Tom & Jerry");
        assert_eq!(set("<p>Tom & Jerry</p>", "p", "p", "Ann").unwrap(), "<p>Ann</p>");
    }

    #[test]
    fn writing_what_the_element_already_says_is_unchanged() {
        assert_eq!(set("<p>Tom &amp; Jerry</p>", "p", "p", "Tom & Jerry"), Err(Refusal::Unchanged));
        assert_eq!(set("<p> same </p>", "p", "p", "  same\u{a0}"), Err(Refusal::Unchanged));
    }

    #[test]
    fn new_text_must_be_plain_and_not_too_long() {
        let html = "<p>x</p>";
        for bad in ["", "   ", "a\nb", "a\tb", "a\u{0}b", "a\rb", "a\u{7f}b"] {
            assert_eq!(set(html, "p", "p", bad), Err(Refusal::InvalidValue), "{bad:?}");
        }
        assert!(set(html, "p", "p", &"é".repeat(MAX_TEXT)).is_ok());
        assert_eq!(set(html, "p", "p", &"é".repeat(MAX_TEXT + 1)), Err(Refusal::InvalidValue));
    }

    #[test]
    fn surrounding_whitespace_and_crlf_are_kept() {
        let html = "<div>\r\n  <h1>\r\n    Title\r\n  </h1>\r\n</div>\r\n";
        let out = set(html, "h1", "h1", "  New  ").unwrap();
        assert_eq!(out, "<div>\r\n  <h1>\r\n    New\r\n  </h1>\r\n</div>\r\n");
        assert_eq!(read(html, "h1", "h1").unwrap(), "Title");
    }

    #[test]
    fn multibyte_text_before_the_element_keeps_offsets_right() {
        let html = "<p>Kyōto 京都 Việt Nam 🎌</p><h1 title=\"Đà Nẵng\">Cũ</h1><p>Tiếng Việt</p>";
        let out = set(html, "h1", "h1", "Mới 🎌").unwrap();
        assert_eq!(out, html.replace(">Cũ<", ">Mới 🎌<"));
        assert_eq!(read(html, "p:nth-of-type(2)", "p").unwrap(), "Tiếng Việt");
        let out = size(html, "h1", "h1", 30.).unwrap();
        assert_eq!(out, html.replace("title=\"Đà Nẵng\"", "title=\"Đà Nẵng\" style=\"font-size: 30px\""));
    }

    #[test]
    fn look_alike_tags_in_script_style_and_comments_are_never_matched() {
        let html = "<script>var s = \"<h1>fake</h1>\";</script><style>h1 { color: red } /* <h1>x</h1> */</style><!-- <h1>c</h1> --><h1>Real</h1>";
        assert_eq!(set(html, "h1", "h1", "X").unwrap(), html.replace("Real", "X"));
        let only_fake = "<script>var s = \"<h1>fake</h1>\";</script><!-- <h1>c</h1> --><style>h1{}</style>";
        assert_eq!(read(only_fake, "h1", "h1"), Err(Refusal::NotFound));
        assert_eq!(read(only_fake, "script", "script"), Err(Refusal::Dynamic));
    }

    #[test]
    fn uppercase_tags_resolve() {
        let html = "<DIV><H1 Class=\"Big\">Hi</H1></DIV>";
        assert_eq!(set(html, "div > h1", "h1", "Yo").unwrap(), "<DIV><H1 Class=\"Big\">Yo</H1></DIV>");
        assert_eq!(set(html, "h1.Big", "h1", "Yo").unwrap(), "<DIV><H1 Class=\"Big\">Yo</H1></DIV>");
        assert_eq!(size(html, "h1", "h1", 20.).unwrap(), "<DIV><H1 Class=\"Big\" style=\"font-size: 20px\">Hi</H1></DIV>");
    }

    #[test]
    fn an_attribute_value_holding_a_greater_than_sign_does_not_end_the_tag() {
        let html = "<a title=\"x > y\" href='a>b'>Go</a>";
        assert_eq!(set(html, "a", "a", "Stay").unwrap(), "<a title=\"x > y\" href='a>b'>Stay</a>");
        assert_eq!(size(html, "a", "a", 20.).unwrap(), "<a title=\"x > y\" href='a>b' style=\"font-size: 20px\">Go</a>");
    }

    #[test]
    fn a_sloppy_but_parsable_document_still_works() {
        let list = "<ul><li>a<li>b<li>c</ul>";
        assert_eq!(set(list, "li:nth-of-type(2)", "li", "X").unwrap(), "<ul><li>a<li>X<li>c</ul>");
        let loose = "<p>one<p>two<br><img src=a>";
        assert_eq!(size(loose, "p:nth-of-type(2)", "p", 20.).unwrap(), "<p>one<p style=\"font-size: 20px\">two<br><img src=a>");
        assert_eq!(paint(loose, "img", "img", "red").unwrap(), "<p>one<p>two<br><img src=a style=\"color: red\">");
        assert_eq!(paint(loose, "br", "br", "red").unwrap(), "<p>one<p>two<br style=\"color: red\"><img src=a>");
        assert_eq!(set("<div class=a id='x'>t</div>", "#x", "div", "u").unwrap(), "<div class=a id='x'>u</div>");
    }

    #[test]
    fn a_style_attribute_is_added_when_there_is_none() {
        assert_eq!(size("<h1 class=\"t\">Hi</h1>", "h1", "h1", 18.).unwrap(), "<h1 class=\"t\" style=\"font-size: 18px\">Hi</h1>");
        assert_eq!(size("<h1>Hi</h1>", "h1", "h1", 18.).unwrap(), "<h1 style=\"font-size: 18px\">Hi</h1>");
        assert_eq!(paint("<img src=\"a.png\" />", "img", "img", "#fff").unwrap(), "<img src=\"a.png\" style=\"color: #fff\" />");
        assert_eq!(paint("<hr/>", "hr", "hr", "red").unwrap(), "<hr style=\"color: red\"/>");
        assert_eq!(paint("<input disabled/>", "input", "input", "red").unwrap(), "<input disabled style=\"color: red\"/>");
        assert_eq!(paint("<br>", "br", "br", "red").unwrap(), "<br style=\"color: red\">");
    }

    #[test]
    fn a_style_declaration_is_replaced_where_it_stands() {
        let html = "<p style=\"color: red; font-size: 12px; margin: 0\">x</p>";
        assert_eq!(size(html, "p", "p", 18.).unwrap(), html.replace("12px", "18px"));
        assert_eq!(paint(html, "p", "p", "#00f").unwrap(), html.replace("red", "#00f"));
        let appended = size("<p style=\"color: red\">x</p>", "p", "p", 18.).unwrap();
        assert_eq!(appended, "<p style=\"color: red; font-size: 18px\">x</p>");
    }

    #[test]
    fn the_last_duplicate_declaration_is_the_one_replaced() {
        let html = "<p style=\"font-size:10px;color:red;FONT-SIZE:12px\">x</p>";
        assert_eq!(size(html, "p", "p", 18.).unwrap(), "<p style=\"font-size:10px;color:red;FONT-SIZE:18px\">x</p>");
    }

    #[test]
    fn important_is_kept_on_a_replaced_declaration() {
        let html = "<p style=\"font-size: 12px !important; color: red\">x</p>";
        assert_eq!(size(html, "p", "p", 18.).unwrap(), html.replace("12px", "18px"));
        let spaced = "<p style=\"font-size: 12px ! IMPORTANT\">x</p>";
        assert_eq!(size(spaced, "p", "p", 18.).unwrap(), spaced.replace("12px", "18px"));
    }

    #[test]
    fn single_quoted_and_unquoted_style_keep_their_own_quoting() {
        assert_eq!(size("<p style='color:red'>x</p>", "p", "p", 18.).unwrap(), "<p style='color:red; font-size: 18px'>x</p>");
        assert_eq!(size("<p style=color:red>x</p>", "p", "p", 18.).unwrap(), "<p style=color:red;font-size:18px>x</p>");
        assert_eq!(paint("<p style=color:red>x</p>", "p", "p", "blue").unwrap(), "<p style=color:blue>x</p>");
        assert_eq!(paint("<p style=margin:0>x</p>", "p", "p", "rgb(1, 2, 3)").unwrap(), "<p style=\"margin:0;color:rgb(1, 2, 3)\">x</p>");
        assert_eq!(size("<p style>x</p>", "p", "p", 18.).unwrap(), "<p style=\"font-size: 18px\">x</p>");
    }

    #[test]
    fn semicolons_inside_urls_and_strings_do_not_split_declarations() {
        let data = "<p style=\"background: url(data:image/png;base64,AAA=); color: red\">x</p>";
        assert_eq!(paint(data, "p", "p", "blue").unwrap(), data.replace("red", "blue"));
        let quoted = "<p style='background: url(\"a;b\"); font-family: \"A;B\"'>x</p>";
        assert_eq!(size(quoted, "p", "p", 18.).unwrap(), quoted.replace("\"A;B\"'", "\"A;B\"; font-size: 18px'"));
        let trap = "<p style=\"background: url(a;color:red)\">x</p>";
        assert_eq!(paint(trap, "p", "p", "blue").unwrap(), trap.replace(")\"", "); color: blue\""));
    }

    #[test]
    fn trailing_semicolons_and_whitespace_are_handled_on_append() {
        let cases = [
            ("color: red;", "color: red; font-size: 18px;"),
            ("color: red;  ", "color: red; font-size: 18px;  "),
            ("color:red  ", "color:red; font-size: 18px  "),
            ("color:red", "color:red; font-size: 18px"),
            ("", "font-size: 18px"),
            ("  ", "font-size: 18px"),
        ];
        for (before, after) in cases {
            let out = size(&format!("<p style=\"{before}\">x</p>"), "p", "p", 18.).unwrap();
            assert_eq!(out, format!("<p style=\"{after}\">x</p>"), "{before:?}");
        }
    }

    #[test]
    fn a_style_value_that_is_already_there_is_unchanged() {
        assert_eq!(size("<p style=\"font-size: 18px\">x</p>", "p", "p", 18.), Err(Refusal::Unchanged));
        assert_eq!(size("<p style=\"font-size: 18PX !important\">x</p>", "p", "p", 18.), Err(Refusal::Unchanged));
        assert_eq!(paint("<p style=\"COLOR: RED\">x</p>", "p", "p", "red"), Err(Refusal::Unchanged));
        assert_eq!(paint("<p style=\"color: #FFF\">x</p>", "p", "p", "#fff"), Err(Refusal::Unchanged));
    }

    #[test]
    fn an_edit_lands_on_the_declaration_the_browser_uses() {
        let cases = [
            ("color:red!important;color:blue", "color:lime!important;color:blue"),
            ("color:red !IMPORTANT;color:tan ! important;color:blue", "color:red !IMPORTANT;color:lime ! important;color:blue"),
            ("color:red;color:blue!important", "color:red;color:lime!important"),
            ("margin:0!important;color:red;color:blue", "margin:0!important;color:red;color:lime"),
        ];
        for (before, after) in cases {
            let html = |style: &str| format!("<p style=\"{style}\">x</p>");
            assert_eq!(paint(&html(before), "p", "p", "lime").unwrap(), html(after));
        }
        assert_eq!(paint("<p style=\"color:red!important;color:blue\">x</p>", "p", "p", "red"), Err(Refusal::Unchanged));
    }

    #[test]
    fn a_style_is_read_as_the_browser_decodes_it_and_its_entities_stay_as_written() {
        let cases = [
            ("font-family:&quot;Inter&quot;", "font-family:&quot;Inter&quot;; color: lime"),
            ("background:url(a?b&amp;c)", "background:url(a?b&amp;c); color: lime"),
            ("--name:a&amp;", "--name:a&amp;; color: lime"),
            ("font-family:&#34;Inter&#x22;", "font-family:&#34;Inter&#x22;; color: lime"),
            ("font-family:&quot;Inter&quot;;", "font-family:&quot;Inter&quot;; color: lime;"),
            ("font-family:&quot;A&quot;;color:red;margin:0", "font-family:&quot;A&quot;;color:lime;margin:0"),
            ("content:&quot;;color:red&quot;", "content:&quot;;color:red&quot;; color: lime"),
            ("margin:0&#59;color&#58;red", "margin:0&#59;color&#58;lime"),
            ("background:url(?a=1&b=2);color:red", "background:url(?a=1&b=2);color:lime"),
            ("font-family:'京都&quot;';color:red", "font-family:'京都&quot;';color:lime"),
        ];
        for (before, after) in cases {
            let html = |style: &str| format!("<p style=\"{style}\">x</p>");
            assert_eq!(paint(&html(before), "p", "p", "lime"), Ok(html(after)), "{before}");
        }
    }

    #[test]
    fn a_style_with_an_entity_the_editor_cannot_read_is_refused() {
        for style in ["margin:0&semi;color:red", "font-family:&quot Inter&quot ", "margin:0&#59 color:red"] {
            assert_eq!(paint(&format!("<p style=\"{style}\">x</p>"), "p", "p", "lime"), Err(Refusal::NotFound), "{style}");
        }
    }

    #[test]
    fn colours_of_a_plain_kind_are_accepted() {
        let good = [
            "#fff",
            "#FFFA",
            "#a1b2c3",
            "#a1b2c3d4",
            "rgb(1, 2, 3)",
            "rgba(1,2,3,.5)",
            "rgb(1 2 3 / 50%)",
            "hsl(120deg, 50%, 50%)",
            "hsla(120, 50%, 50%, 0.3)",
            "red",
            "RebeccaPurple",
            "transparent",
            "currentColor",
            "  navy ",
        ];
        for css in good {
            let out = paint("<p>x</p>", "p", "p", css).unwrap();
            assert_eq!(out, format!("<p style=\"color: {}\">x</p>", css.trim()), "{css}");
        }
    }

    #[test]
    fn a_colour_function_takes_only_the_values_a_browser_does() {
        let whole = [
            "rgb(1, 2, 3)",
            "rgb(10%, 20.5%, .5%)",
            "rgb(1 2 3)",
            "rgb(1 2 3/.5)",
            "rgb(1, 2, 3, 50%)",
            "rgba(1, 2, 3, .5)",
            "rgba(1 2 3 / 50%)",
            "hsl(20, 30%, 40%)",
            "hsl(20deg 30% 40%)",
            "hsla(20, 30%, 40%, .5)",
            "HSLA(20DEG 30% 40% / 0.5)",
        ];
        for css in whole {
            assert_eq!(valid_color(css), Ok(css));
        }
        let broken = [
            "rgb(1)",
            "rgb(1, 2)",
            "rgb(1, 2, 3, 4, 5)",
            "rgb(1, 2%, 3)",
            "rgb(1 2 3 4)",
            "rgb(1, 2 3)",
            "rgb(1, 2, 3 / .5)",
            "rgb(1 2 3 /)",
            "rgb(1 2 3 / 4 / 5)",
            "rgb(1,, 2, 3)",
            "rgb(1.2.3, 2, 3)",
            "rgb(1., 2, 3)",
            "rgb(1deg, 2, 3)",
            "rgba(1, 2)",
            "rgba(1, 2, 3,)",
            "hsl(20,30)",
            "hsl(20, 30, 40)",
            "hsl(20%, 30%, 40%)",
            "hsl(20 deg 30% 40%)",
            "hsla(20, 30%)",
            "hsla(20, 30%, 40%, 1deg)",
        ];
        for css in broken {
            assert_eq!(valid_color(css), Err(Refusal::InvalidValue), "{css}");
        }
    }

    #[test]
    fn colours_that_could_carry_more_than_a_colour_are_refused() {
        let long = "a".repeat(21);
        let bad = [
            "red; background:url(x)",
            "var(--x)",
            "url(http://x)",
            "'red'",
            "\"red\"",
            "red}",
            "expression(1)",
            "red !important",
            "#ff",
            "#fffff",
            "#ggg",
            "#fffffffff",
            "rgb(1, 2, 3",
            "rgb(a, b, c)",
            "rgb()",
            "reddish",
            "notacolour",
            "",
            "  ",
            "red\\",
            "rgb(var(--a))",
            "inherit",
            &long,
        ];
        for css in bad {
            assert_eq!(paint("<p>x</p>", "p", "p", css), Err(Refusal::InvalidValue), "{css:?}");
        }
    }

    #[test]
    fn font_sizes_are_bounded_and_written_compactly() {
        let html = "<p>x</p>";
        for bad in [7.9, 200.1, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -12., 0.] {
            assert_eq!(size(html, "p", "p", bad), Err(Refusal::InvalidValue), "{bad}");
        }
        assert_eq!(size(html, "p", "p", 8.).unwrap(), "<p style=\"font-size: 8px\">x</p>");
        assert_eq!(size(html, "p", "p", 200.).unwrap(), "<p style=\"font-size: 200px\">x</p>");
        assert_eq!(size(html, "p", "p", 12.5).unwrap(), "<p style=\"font-size: 12.5px\">x</p>");
        assert_eq!(size(html, "p", "p", 13.126).unwrap(), "<p style=\"font-size: 13.13px\">x</p>");
        assert_eq!(size(html, "p", "p", 14.001).unwrap(), "<p style=\"font-size: 14px\">x</p>");
    }

    #[test]
    fn the_font_steps_by_about_a_eighth_and_stays_within_bounds() {
        assert_eq!(stepped_font(16., true), 18.);
        assert_eq!(stepped_font(18., false), 16.);
        assert_eq!(stepped_font(8., true), 9.);
        assert_eq!(stepped_font(8., false), 8.);
        assert_eq!(stepped_font(200., true), 200.);
        assert_eq!(stepped_font(200., false), 179.);
        for px in 8..200 {
            let px = px as f32;
            assert!(stepped_font(px, true) > px, "larger than {px}");
            assert!(stepped_font(px + 1., false) < px + 1., "smaller than {}", px + 1.);
        }
    }

    #[test]
    fn template_markers_and_script_driven_text_are_dynamic() {
        for html in [
            "<p>{{ name }}</p>",
            "<p>Hi ${user}</p>",
            "<p>{% if a %}x{% endif %}</p>",
            "<p>a }} b</p>",
            "<p><%= x %></p>",
            "<template><p>x</p></template>",
            "<noscript><p>x</p></noscript>",
            "<p contenteditable>x</p>",
            "<p contenteditable=\"true\">x</p>",
            "<div><template><section><p>x</p></section></template></div>",
        ] {
            assert_eq!(set(html, "p", "p", "y"), Err(Refusal::Dynamic), "{html}");
        }
        for (html, tag) in [("<title>T</title>", "title"), ("<textarea>t</textarea>", "textarea"), ("<style>p{}</style>", "style")] {
            assert_eq!(set(html, tag, tag, "y"), Err(Refusal::Dynamic), "{html}");
        }
        assert_eq!(size("<template><p>x</p></template>", "p", "p", 20.).unwrap(), "<template><p style=\"font-size: 20px\">x</p></template>");
    }

    #[test]
    fn the_markup_inside_a_textarea_or_title_is_text() {
        let html = "<title>a<b>c</title><textarea><h1>x</h1></textarea><h1>Real</h1>";
        assert_eq!(set(html, "h1", "h1", "X").unwrap(), html.replace("Real", "X"));
        assert_eq!(read(html, "b", "b"), Err(Refusal::NotFound));
    }

    #[test]
    fn malformed_documents_are_refused_or_patched_correctly() {
        refused_or(set("<h1>A</h1><!-- oops <h2>B</h2>", "h1", "h1", "X"), "<h1>X</h1><!-- oops <h2>B</h2>");
        assert_eq!(set("<h1>A</h1><!-- oops <h2>B</h2>", "h2", "h2", "X"), Err(Refusal::NotFound));
        refused_or(set("<h1>A</h1><div class=\"x\"", "h1", "h1", "X"), "<h1>X</h1><div class=\"x\"");
        assert_eq!(size("<h1>A</h1><div class=\"x\"", "div.x", "div", 20.), Err(Refusal::NotFound));
        assert_eq!(size("<div class=\"x\" <p>a</p>", "div.x", "div", 20.), Err(Refusal::NotFound));
        refused_or(set("<p>A</p></div><h1>B</h1>", "h1", "h1", "X"), "<p>A</p></div><h1>X</h1>");
        refused_or(set("<div><h1>B</div></div></span><h1>C</h1>", "div > h1", "h1", "X"), "<div><h1>X</div></div></span><h1>C</h1>");
        assert!(set("<p a=\"x>text</p><p>ok</p>", "p", "p", "X").is_err());
    }

    #[test]
    fn deep_and_oversized_documents_are_refused_without_panicking() {
        let deep = |n: usize| format!("{}<p id=\"t\">x</p>{}", "<div>".repeat(n), "</div>".repeat(n));
        assert_eq!(set(&deep(600), "#t", "p", "y"), Err(Refusal::NotFound));
        assert_eq!(set(&deep(20_000), "#t", "p", "y"), Err(Refusal::NotFound));
        assert!(set(&deep(100), "#t", "p", "y").is_ok());
        let big = format!("<p>x</p>{}", " ".repeat(600_000));
        assert_eq!(set(&big, "p", "p", "y"), Err(Refusal::NotFound));
        let broken = "<div>".repeat(5_000) + &"<!--".repeat(5_000);
        assert_eq!(set(&broken, "div", "div", "y"), Err(Refusal::NotFound));
    }

    #[test]
    fn arbitrary_input_never_panics_and_only_returns_documents_that_still_resolve() {
        let tokens = [
            "<",
            ">",
            "</",
            "/>",
            "div",
            "p",
            "h1",
            "script",
            "style",
            "title",
            "textarea",
            " ",
            "\r\n",
            "=",
            "\"",
            "'",
            "<!--",
            "-->",
            "&",
            ";",
            "&amp;",
            "id",
            "id=a",
            "class=b",
            "style=",
            "{{",
            "é",
            "京",
            "🎌",
            "x",
            "#a",
            "li",
            "<li>",
            "<p>",
            "</p>",
            "<div id=a>",
            "</div>",
        ];
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..400 {
            let html: String = (0..(next() % 40)).map(|_| tokens[(next() % tokens.len() as u64) as usize]).collect();
            for selector in ["div", "p", "#a", "div > p", "p:nth-of-type(2)", "li.b", "h1", "div#a"] {
                let target = Target { selector, tag: selector.split(['.', ':', ' ']).next().unwrap_or(""), text: "" };
                let _ = inspect(&html, &target);
                for edit in [Edit::Text("new & <b>".into()), Edit::FontSize(20.), Edit::Color("red".into())] {
                    if let Ok(out) = apply(&html, &target, &edit) {
                        let removed = removed_by(&html, &out);
                        let forbidden = if matches!(edit, Edit::Text(_)) { b'<' } else { b'>' };
                        assert!(!removed.contains(&forbidden), "{html:?} -> {out:?}");
                    }
                }
            }
        }
        let bytes: Vec<u8> = (0..4_000).map(|_| (next() & 0xff) as u8).collect();
        let html = String::from_utf8_lossy(&bytes).into_owned();
        let _ = inspect(&html, &at("p", "p"));
        let _ = apply(&html, &at("p", "p"), &Edit::Text("x".into()));
    }

    /// The bytes of `before` that `after` doesn't keep, once the head and the tail they share are set aside.
    fn removed_by<'a>(before: &'a str, after: &str) -> &'a [u8] {
        let (b, a) = (before.as_bytes(), after.as_bytes());
        let head = b.iter().zip(a).take_while(|(x, y)| x == y).count();
        let tail = b.iter().rev().zip(a.iter().rev()).take(b.len().min(a.len()) - head).take_while(|(x, y)| x == y).count();
        &b[head..b.len() - tail]
    }

    #[test]
    fn an_edit_changes_only_the_bytes_of_the_element_it_names() {
        // (source, selector, tag, the text now there, the start tag's text before its closing `>`)
        let docs = [
            ("<!doctype html>\r\n<body>\r\n<h1 class=a>  Tiêu đề  </h1>\r\n<p>x</p></body>", "h1", "h1", "Tiêu đề", "<h1 class=a"),
            ("<ul><li>a</li><li data-k=\"1\">Kyōto 京都 &amp; co</li><li>c</li></ul>", "li:nth-of-type(2)", "li", "Kyōto 京都 &amp; co", "<li data-k=\"1\""),
            ("<div><!-- c --><span title='a>b'>  hi\n</span><br></div>", "span", "span", "hi", "<span title='a>b'"),
            ("<table><tr><td>Ô</td></tr></table>", "td", "td", "Ô", "<td"),
        ];
        for (html, selector, tag, old, start_tag) in docs {
            let target = at(selector, tag);
            let from = html.find(old).unwrap();
            let to = from + old.len();
            for new in ["Mới", "a & b < c", "x"] {
                let escaped = new.replace('&', "&amp;").replace('<', "&lt;");
                let out = apply(html, &target, &Edit::Text(new.into())).unwrap();
                assert_eq!(out, format!("{}{escaped}{}", &html[..from], &html[to..]));
            }
            let close = html.find(start_tag).unwrap() + start_tag.len();
            for (edit, written) in [(Edit::FontSize(33.), " style=\"font-size: 33px\""), (Edit::Color("#123456".into()), " style=\"color: #123456\"")] {
                let out = apply(html, &target, &edit).unwrap();
                assert_eq!(out, format!("{}{written}{}", &html[..close], &html[close..]));
            }
        }
    }

    #[test]
    fn the_page_sample_must_agree_with_the_source_text() {
        let html = "<p>one</p><p>two <b>and</b> three</p><div></div><p>Hello\n   <i>there</i> <script>x()</script>friend</p>";
        let with = |selector, tag, text| Target { selector, tag, text };
        let second = with("p:nth-of-type(2)", "p", "one");
        assert_eq!(inspect(html, &second), Err(Refusal::Differs));
        assert_eq!(apply(html, &second, &Edit::FontSize(20.)), Err(Refusal::Differs));
        assert_eq!(apply(html, &second, &Edit::Color("red".into())), Err(Refusal::Differs));
        assert!(inspect(html, &with("p:nth-of-type(2)", "p", "TWO And")).is_ok());
        assert!(inspect(html, &with("p:nth-of-type(2)", "p", "two and three, and more of it than the source has")).is_ok());
        assert_eq!(inspect(html, &with("p:nth-of-type(2)", "p", "two or")), Err(Refusal::Differs));
        assert!(inspect(html, &with("p:nth-of-type(3)", "p", "Hello there friend")).is_ok());
        assert!(inspect(html, &with("p:nth-of-type(3)", "p", "")).is_ok());
        assert_eq!(inspect(html, &with("div", "div", "x")), Err(Refusal::Differs));
        let long = format!("<p>{}</p>", "lorem ipsum dolor sit amet ".repeat(5));
        let cut: String = long.chars().skip(3).take(40).collect();
        assert!(inspect(&long, &with("p", "p", &cut)).is_ok());
    }

    #[test]
    fn a_nested_icon_does_not_count_against_the_page_sample() {
        let html = "<button><svg viewBox=\"0 0 1 1\"><title>icon</title></svg> Save</button>";
        let target = Target { selector: "button", tag: "button", text: "Save" };
        assert_eq!(apply(html, &target, &Edit::Text("Keep".into())).unwrap(), html.replace("Save", "Keep"));
    }

    #[test]
    fn a_stray_closing_p_counts_as_the_empty_paragraph_a_browser_makes_of_it() {
        let html = "<p><div>x</div></p><p>Target</p><p>Other</p>";
        let by_page = |n: usize, text| {
            let selector = format!("p:nth-of-type({n})");
            let target = Target { selector: &selector, tag: "p", text };
            (apply(html, &target, &Edit::Text("Changed".into())), apply(html, &target, &Edit::FontSize(20.)))
        };
        for text in ["", "Target", "Other"] {
            assert_eq!(by_page(1, text).0, if text.is_empty() { Err(Refusal::NoText) } else { Err(Refusal::Differs) });
            assert_eq!(by_page(2, text).0, Err(Refusal::NotFound));
            assert_eq!(by_page(5, text).0, Err(Refusal::NotFound));
        }
        assert_eq!(by_page(3, "").0.unwrap(), html.replace(">Target<", ">Changed<"));
        assert_eq!(by_page(3, "Target").1.unwrap(), html.replace("<p>Target", "<p style=\"font-size: 20px\">Target"));
        assert_eq!(by_page(3, "Other").0, Err(Refusal::Differs));
        assert_eq!(by_page(4, "").0.unwrap(), html.replace(">Other<", ">Changed<"));
        assert_eq!(by_page(4, "Target").0, Err(Refusal::Differs));
    }

    #[test]
    fn the_text_after_a_void_element_belongs_to_the_element_around_it() {
        assert_eq!(set("<p>a<br>b</p>", "p", "p", "X"), Err(Refusal::Mixed));
        assert_eq!(set("<p>Hello<br></p>", "p", "p", "X").unwrap(), "<p>X<br></p>");
        assert_eq!(set("<p><br>Only<img src=a></p>", "p", "p", "New").unwrap(), "<p><br>New<img src=a></p>");
        assert_eq!(set("<p>a<br>b <b>x</b></p>", "p", "p", "X"), Err(Refusal::Mixed));
        assert_eq!(read("<p>a<br>b</p>", "br", "br"), Err(Refusal::NoText));
        assert_eq!(read("<p>a<br>b <b>x</b></p>", "p > b", "b").unwrap(), "x");
        assert_eq!(size("<div><br>a<br>b</div>", "br:nth-of-type(2)", "br", 20.).unwrap(), "<div><br>a<br style=\"font-size: 20px\">b</div>");
        let target = Target { selector: "p", tag: "p", text: "a b" };
        assert!(inspect("<p>a<br>b</p>", &target).is_ok());
    }

    #[test]
    fn a_stray_closing_br_counts_as_the_line_break_a_browser_makes_of_it() {
        let html = "<div></br><br id=b></div>";
        assert_eq!(size(html, "br:nth-of-type(2)", "br", 20.).unwrap(), "<div></br><br id=b style=\"font-size: 20px\"></div>");
        assert_eq!(size(html, "br:nth-of-type(1)", "br", 20.), Err(Refusal::NotFound));
    }

    #[test]
    fn elements_inside_a_broken_region_still_count_for_the_siblings_after_it() {
        let html = "<div><p>a</p><p a=\"x>b</p></div><p>c</p><p>d</p>";
        for n in 1..=4 {
            let selector = format!("p:nth-of-type({n})");
            for text in ["", "c", "d"] {
                let target = Target { selector: &selector, tag: "p", text };
                if let Ok(out) = apply(html, &target, &Edit::Text("Changed".into())) {
                    assert!(out == html.replace(">c<", ">Changed<") || out == html.replace(">d<", ">Changed<"), "{selector} {text}");
                }
            }
        }
    }

    #[test]
    fn a_lone_ampersand_beside_a_whole_comment_leaves_the_rest_editable() {
        let html = "<p>a & b <!-- c --> d</p><h1>Later</h1>";
        assert_eq!(set(html, "h1", "h1", "X").unwrap(), html.replace("Later", "X"));
        assert_eq!(set(html, "p", "p", "X"), Err(Refusal::NotFound));
        assert_eq!(size(html, "p", "p", 20.).unwrap(), html.replacen("<p>", "<p style=\"font-size: 20px\">", 1));
    }

    #[test]
    fn an_unterminated_comment_poisons_every_element_after_it() {
        let html = "<h1>A</h1><!-- oops <h2>B</h2><h3>C</h3>";
        assert_eq!(set(html, "h2", "h2", "X"), Err(Refusal::NotFound));
        assert_eq!(set(html, "h3", "h3", "X"), Err(Refusal::NotFound));
    }

    #[test]
    fn a_selector_through_a_tbody_the_source_lacks_is_not_found() {
        let html = "<table><tr><td>x</td></tr></table>";
        assert_eq!(set(html, "table > tbody > tr > td", "td", "y"), Err(Refusal::NotFound));
        assert_eq!(set(html, "tbody > tr > td", "td", "y"), Err(Refusal::NotFound));
        let with_tbody = "<table><tbody><tr><td>x</td></tr></tbody></table>";
        assert_eq!(set(with_tbody, "table > tbody > tr > td", "td", "y").unwrap(), with_tbody.replace('x', "y"));
    }

    #[test]
    fn a_count_mismatch_is_caught_by_the_page_sample() {
        let html = "<ul><li>a<li>b<li>c</ul>";
        let page_counted_differently = Target { selector: "li:nth-of-type(2)", tag: "li", text: "c" };
        assert_eq!(apply(html, &page_counted_differently, &Edit::Text("X".into())), Err(Refusal::Differs));
        let agreed = Target { selector: "li:nth-of-type(3)", tag: "li", text: "c" };
        assert_eq!(apply(html, &agreed, &Edit::Text("X".into())).unwrap(), "<ul><li>a<li>b<li>X</ul>");
    }

    #[test]
    fn the_context_is_the_elements_own_source_byte_for_byte() {
        let html = "<div>\r\n<section id=\"s\" class='a'>\r\n  <h2>Hi &amp; <b>bye</b></h2>\r\n</section>\r\n</div>";
        let target = Target { selector: "#s", tag: "section", text: "" };
        assert_eq!(context(html, &target, 1_000).unwrap(), "<section id=\"s\" class='a'>\r\n  <h2>Hi &amp; <b>bye</b></h2>\r\n</section>");
        assert_eq!(context(html, &at("h2", "h2"), 1_000).unwrap(), "<h2>Hi &amp; <b>bye</b></h2>");
    }

    #[test]
    fn the_context_of_a_void_element_is_its_start_tag() {
        let html = "<p>a<br class=x>b<img src=a.png alt=\"> \" /></p>";
        assert_eq!(context(html, &at("br", "br"), 100).unwrap(), "<br class=x>");
        assert_eq!(context(html, &at("img", "img"), 100).unwrap(), "<img src=a.png alt=\"> \" />");
    }

    #[test]
    fn a_long_context_is_cut_on_a_character_boundary_with_an_ellipsis() {
        let html = "<p>Kyōto 京都 Việt Nam</p>";
        let target = at("p", "p");
        assert_eq!(context(html, &target, 10).unwrap(), "<p>Kyōto 京…");
        assert_eq!(context(html, &target, 7).unwrap(), "<p>Kyōt…");
        assert_eq!(context(html, &target, 0).unwrap(), "…");
        let whole = "<p>Kyōto 京都 Việt Nam</p>";
        assert_eq!(context(html, &target, whole.chars().count()).unwrap(), whole);
        assert_eq!(context(html, &target, whole.chars().count() - 1).unwrap(), format!("{}…", &whole[..whole.len() - 1]));
    }

    #[test]
    fn there_is_no_context_where_inspect_would_refuse() {
        let html = "<ul><li>a</li><li>b</li></ul>";
        assert_eq!(context(html, &at("li", "li"), 100), None);
        assert_eq!(context(html, &at("h1", "h1"), 100), None);
        assert_eq!(context(html, &at("li:nth-of-type(1)", "p"), 100), None);
        assert_eq!(context(html, &Target { selector: "li:nth-of-type(1)", tag: "li", text: "b" }, 100), None);
        assert_eq!(context("<div><p a=\"x>t</p></div>", &at("div", "div"), 100), None);
        assert_eq!(context(html, &at("li:nth-of-type(2)", "li"), 100).unwrap(), "<li>b</li>");
    }

    #[test]
    fn every_refusal_says_why() {
        for refusal in [
            Refusal::NotFound,
            Refusal::Ambiguous,
            Refusal::Mixed,
            Refusal::NoText,
            Refusal::Dynamic,
            Refusal::InvalidValue,
            Refusal::Unchanged,
            Refusal::Differs,
        ] {
            assert!(!refusal.reason().is_empty());
        }
    }
}
