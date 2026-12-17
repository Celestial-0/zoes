use super::{Follow, InlineElement, InlineRenderContext, MarkdownNode, MarkdownParseContext, MarkdownPlugin, markdown_ast};
use crate::bots::colors::*;
use gpui_kit::base::HoverCard;
use gpui_kit::*;
use html5ever::tendril::TendrilSink;
use markup5ever_rcdom::{NodeData, RcDom};
use std::io::Read;
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use ureq::config::{Config, IpFamily};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

pub(super) struct Links(pub Follow);

#[derive(Clone)]
struct Link {
    url: String,
    domain: String,
}

impl MarkdownPlugin for Links {
    fn name(&self) -> &str {
        "bot-web-link"
    }

    fn parse(&self, node: &markdown_ast::Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let markdown_ast::Node::Link(link) = node else { return None };
        let url = url::Url::parse(&link.url).ok()?;
        if !matches!(url.scheme(), "http" | "https") || link.children.iter().any(|n| matches!(n, markdown_ast::Node::Image(_))) {
            return None;
        }
        let domain = url.domain()?.trim_end_matches('.');
        if !domain.contains('.') || domain.ends_with(".local") || domain.ends_with(".localhost") || domain.ends_with(".internal") {
            return None;
        }
        let label = node.to_string();
        let title =
            if label.trim().is_empty() || label == link.url { link.title.as_deref().filter(|t| !t.trim().is_empty()).unwrap_or(domain) } else { &label };
        Some(MarkdownNode::new(self.name(), Link { url: link.url.clone(), domain: domain.to_owned() }).text(title.to_owned()))
    }

    fn render_inline(&self, node: &MarkdownNode, style: &InlineRenderContext, window: &mut Window, cx: &mut App) -> Option<InlineElement> {
        let link = node.data::<Link>()?;
        let url = link.url.clone();
        let offset = node.source_range()?.start;
        let follow = self.0.clone();
        let label = node.as_text().to_owned();
        let menu = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            follow(&url, Some(&label), window, cx);
        };
        let size = style.font_size();
        let title = div().min_w_0().truncate().border_b_1().border_color(SEPARATOR_STRONG).child(node.as_text().to_owned());
        let row = div()
            .id(("bot-web-link", offset))
            .max_w(px(260.))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(size)
            .line_height(size * 1.1)
            .text_color(style.text_style().color)
            .cursor_pointer()
            .child(mark(&link.domain, size * 0.94, window, cx))
            .child(title)
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_click(menu.clone())
            .on_aux_click(menu);
        let link = link.clone();
        let label = node.as_text().to_owned();
        let open = self.0.clone();
        let hover = HoverCard::new(("link-preview", offset))
            .cursor_pointer()
            .anchor(Anchor::BottomCenter)
            .open_delay(Duration::from_millis(350))
            .trigger(row)
            .content(move |_, window, cx| preview(link, label, open, window, cx));
        Some(InlineElement::new(hover).with_baseline(size * 0.9))
    }
}

fn mark(domain: &String, size: Pixels, window: &mut Window, cx: &mut App) -> AnyElement {
    match window.use_asset::<Favicon>(domain, cx).flatten() {
        Some(image) => img(image).size(size).rounded(px(3.)).into_any_element(),
        None => theme::icon("globe", 14., TEXT_3).into_any_element(),
    }
}

fn preview(link: Link, label: String, open: Follow, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let title = match window.use_asset::<PageTitle>(&link.url, cx) {
        None => div().w_full().h(px(13.)).rounded(px(4.)).bg(FILL_3),
        Some(title) => div().text_size(px(13.5)).line_height(px(18.)).line_clamp(2).text_color(TEXT).child(title.unwrap_or(label)),
    };
    let address = link.url.split_once("://").map_or(link.url.as_str(), |(_, rest)| rest).to_owned();
    let footer = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(TEXT_2)
        .child(mark(&link.domain, px(14.), window, cx))
        .child(div().flex_1().min_w_0().truncate().child(address))
        .child("↗");
    let card = div()
        .id("open-link")
        .w(px(300.))
        .flex()
        .flex_col()
        .px(px(12.))
        .py(px(10.))
        .gap(px(10.))
        .rounded(px(12.))
        .bg(CARD)
        .shadow(vec![ui::ring(SEPARATOR_STRONG, 1.), ui::shadow(rgba(0x00000030), 5., 16.)])
        .cursor_pointer()
        .child(title)
        .child(footer)
        .on_click(move |_, window, cx| open(&link.url, None, window, cx));
    div().id("link-preview-card").pb(px(7.)).child(card)
}

enum PageTitle {}

impl Asset for PageTitle {
    type Source = String;
    type Output = Option<String>;

    fn load(url: String, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        futures::future::lazy(move |_| page_title(&url))
    }
}

fn page_title(url: &str) -> Option<String> {
    let mut url = url::Url::parse(url).ok()?;
    if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    url.set_fragment(None);
    let mut response = client().get(url.as_str()).call().ok()?;
    if !response.status().is_success() || !response.body().mime_type()?.eq_ignore_ascii_case("text/html") {
        return None;
    }
    let mut bytes = Vec::new();
    response.body_mut().as_reader().take(96 * 1024).read_to_end(&mut bytes).ok()?;
    let dom = html5ever::parse_document(RcDom::default(), Default::default()).one(String::from_utf8_lossy(&bytes).as_ref());
    let mut head = dom.document;
    for tag in ["html", "head", "title"] {
        let child = head.children.borrow().iter().find(|n| matches!(&n.data, NodeData::Element { name, .. } if name.local.as_ref() == tag))?.clone();
        head = child;
    }
    let text = head.children.borrow().first()?.clone();
    let NodeData::Text { contents } = &text.data else { return None };
    let title = contents.borrow().split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then(|| title.chars().take(256).collect())
}

enum Favicon {}

impl Asset for Favicon {
    type Source = String;
    type Output = Option<Arc<RenderImage>>;

    fn load(domain: String, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        futures::future::lazy(move |_| favicon(&domain))
    }
}

// Links come from chat. Check the actual addresses the connector will use, not a separate DNS lookup.
#[derive(Debug)]
struct PublicSites;

impl Resolver for PublicSites {
    fn resolve(&self, uri: &ureq::http::Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        if uri.port_u16().is_some_and(|port| port != 443) {
            return Err(ureq::Error::HostNotFound);
        }
        let addresses = DefaultResolver::default().resolve(uri, config, timeout)?;
        for address in addresses.iter() {
            let std::net::IpAddr::V4(ip) = address.ip() else { return Err(ureq::Error::HostNotFound) };
            if ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_documentation()
                || matches!(ip.octets(), [0 | 224.., ..] | [100, 64..=127, ..] | [192, 0, 0, _] | [198, 18 | 19, ..])
            {
                return Err(ureq::Error::HostNotFound);
            }
        }
        Ok(addresses)
    }
}

// Every redirect hop connects through PublicSites too, and https_only keeps them all on https.
fn client() -> &'static ureq::Agent {
    static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
        let config =
            Config::builder().proxy(None).ip_family(IpFamily::Ipv4Only).https_only(true).max_redirects(3).timeout_global(Some(Duration::from_secs(4))).build();
        ureq::Agent::with_parts(config, DefaultConnector::default(), PublicSites)
    });
    &AGENT
}

fn favicon(domain: &str) -> Option<Arc<RenderImage>> {
    let mut response = client().get(format!("https://{domain}/favicon.ico")).call().ok()?;
    let bytes = response.body_mut().with_config().limit(256 * 1024).read_to_vec().ok()?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(512);
    limits.max_image_height = Some(512);
    limits.max_alloc = Some(4 * 1024 * 1024);
    reader.limits(limits);
    let mut pixels = reader.decode().ok()?.thumbnail(32, 32).into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}
