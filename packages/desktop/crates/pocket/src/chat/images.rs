use super::files::Files;
use super::pages::Embeds;
use super::transcript::{View, ViewEvent};
use crate::lightbox::{Gallery, Lightbox, Loaded, Picture, size_of};
use gpui_kit::base::text::{MarkdownNode, MarkdownParseContext, MarkdownPlugin, markdown_ast};
use gpui_kit::*;
use percent_encoding::percent_decode_str;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use theme::*;
use url::Url;

/// Where each picture of a group was last drawn, for the preview to grow out of it.
pub(crate) type Drawn = Rc<RefCell<HashMap<(SharedString, usize), Bounds<Pixels>>>>;

/// A chat's preview of its images: those a prompt attached, a tool read and a reply showed.
#[derive(Default)]
pub(crate) struct Images {
    pub(crate) lightbox: Option<Lightbox>,
    /// Each previewed picture, by its key.
    opened: HashMap<String, Loaded>,
    pub(crate) drawn: Drawn,
}

/// Opens a chat's images and pages.
#[derive(Clone)]
pub(crate) struct Opener {
    view: WeakEntity<View>,
    drawn: Drawn,
    pub(crate) embeds: Embeds,
    pub(crate) files: Files,
    agent: String,
}

impl Opener {
    pub(crate) fn new(cx: &Context<View>, drawn: Drawn, embeds: Embeds, files: Files, agent: String) -> Self {
        Self { view: cx.weak_entity(), drawn, embeds, files, agent }
    }

    pub(crate) fn agent(&self) -> &str {
        &self.agent
    }

    pub(crate) fn save_design(&self, call: String, cx: &mut App) {
        _ = self.view.update(cx, |_, cx| cx.emit(ViewEvent::SaveDesign(call)));
    }

    pub(crate) fn open_design(&self, design: String, cx: &mut App) {
        _ = self.view.update(cx, |_, cx| cx.emit(ViewEvent::OpenDesign(design)));
    }

    pub(crate) fn view(&self) -> WeakEntity<View> {
        self.view.clone()
    }

    pub(crate) fn preview_page(&self, page: chat::Preview, cx: &mut App) {
        _ = self.view.update(cx, |_, cx| cx.emit(ViewEvent::PreviewPage(page)));
    }

    /// `child` drawn as picture `at` of `group`, a click on it previewing `pictures` from there.
    pub(crate) fn wrap(&self, group: &SharedString, pictures: &[Picture], at: usize, child: impl IntoElement) -> Stateful<Div> {
        let (drawn, key) = (self.drawn.clone(), (group.clone(), at));
        let probe = canvas(move |b, _, _| _ = drawn.borrow_mut().insert(key.clone(), b), |_, _, _, _| {}).absolute().inset_0();
        let (view, group, pictures) = (self.view.clone(), group.clone(), pictures.to_vec());
        let id = SharedString::from(format!("picture:{group}:{at}"));
        opens(id, child, move |window, cx| _ = view.update(cx, |v, cx| v.open_pictures(group.clone(), pictures.clone(), at, window, cx))).child(probe)
    }
}

/// `child` opening a preview on a click; the press doesn't reach the text around it, whose selection would take the keys.
fn opens(id: SharedString, child: impl IntoElement, open: impl Fn(&mut Window, &mut App) + 'static) -> Stateful<Div> {
    div().id(id).relative().cursor_pointer().child(child).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(move |_, window, cx| {
        cx.stop_propagation();
        open(window, cx);
    })
}

pub(crate) fn pictures(keys: &[String]) -> Vec<Picture> {
    keys.iter().map(|key| Picture { alt: String::new(), url: key.clone() }).collect()
}

/// The file an image in a reply points at: an absolute path, a `file:` URL, or a path under `cwd`; a web address is none.
pub(crate) fn local_image(url: &str, cwd: &Path) -> Option<PathBuf> {
    let url = Url::from_directory_path(cwd).ok()?.join(url).ok()?;
    let path = if url.scheme() == "file" { url.to_file_path().ok()? } else { return None };
    crate::composer::is_image(&path).then_some(path)
}

/// The same for a chat on a host, whose `folder` this machine's path rules may not take.
fn host_image(url: &str, folder: &str) -> Option<String> {
    let url = if hosts::on_windows(url) {
        Url::parse(&format!("file:///{url}"))
    } else {
        let mut base = Url::parse("file:///").ok()?;
        base.set_path(&format!("{}/", folder.replace('%', "%25")));
        base.join(url)
    }
    .ok()?;
    let path = percent_decode_str(url.path()).decode_utf8().ok()?.into_owned();
    (url.scheme() == "file" && crate::composer::is_image(Path::new(&path))).then_some(path)
}

/// A reply's paragraph holding only images of files, drawn by [`ReplyImages`] so each opens the preview; any other image draws as TextView draws it.
pub(crate) struct ReplyImages {
    pub(crate) cwd: String,
    pub(crate) files: Files,
    pub(crate) group: SharedString,
    pub(crate) view: WeakEntity<View>,
}

/// The pictures of a paragraph holding only images of files, or none.
fn reply_pictures(node: &markdown_ast::Node, cwd: &str, files: &Files) -> Option<Vec<Picture>> {
    let path =
        |url: &str| if files.local() { Some(local_image(url, Path::new(cwd))?.to_string_lossy().into_owned()) } else { host_image(url, files.folder(cwd)) };
    let markdown_ast::Node::Paragraph(p) = node else { return None };
    let mut pictures = Vec::new();
    for child in &p.children {
        match child {
            markdown_ast::Node::Image(i) => pictures.push(Picture { alt: i.alt.clone(), url: files.key(&path(&i.url)?) }),
            markdown_ast::Node::Text(t) if t.value.trim().is_empty() => {}
            markdown_ast::Node::Break(_) => {}
            _ => return None,
        }
    }
    (!pictures.is_empty()).then_some(pictures)
}

const REPLY_IMAGE_MAX_H: f32 = 360.;

/// How wide a loaded picture draws at most [`REPLY_IMAGE_MAX_H`] tall, read from the asset `img` draws; none while it loads.
fn capped_width(source: &ImageSource, window: &mut Window, cx: &mut App) -> Option<Pixels> {
    let data = match source {
        ImageSource::Resource(resource) => window.use_asset::<ImgResourceLoader>(resource, cx),
        ImageSource::Custom(load) => load(window, cx),
        _ => None,
    }?
    .ok()?;
    let size = data.render_size(0);
    Some(px(width_within(size.width.as_f32(), size.height.as_f32(), REPLY_IMAGE_MAX_H)))
}

/// How wide a `width`×`height` picture draws when it may be at most `max_h` tall.
fn width_within(width: f32, height: f32, max_h: f32) -> f32 {
    width * (max_h / height).min(1.)
}

impl MarkdownPlugin for ReplyImages {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "reply-images"
    }

    fn parse(&self, node: &markdown_ast::Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let pictures = reply_pictures(node, &self.cwd, &self.files)?;
        Some(MarkdownNode::new("reply-images", pictures).markdown(cx.node_source(node).unwrap_or_default().to_string()))
    }

    fn render(&self, node: &MarkdownNode, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pictures = node.data::<Vec<Picture>>().cloned().unwrap_or_default();
        // Keyed by the paragraph's first image, so two paragraphs of one reply don't share where their pictures were drawn.
        let group = SharedString::from(format!("{}:{}", self.group, pictures.first().map_or("", |p| p.url.as_str())));
        let images = pictures.iter().enumerate().map(|(at, p)| {
            let (view, all, key) = (self.view.clone(), pictures.clone(), (group.clone(), at));
            let source = self.files.source(&p.url);
            let image = img(source.clone()).max_w(relative(1.)).rounded(px(8.)).object_fit(ObjectFit::Contain);
            // GPUI sizes both sides of an img, and Taffy then scales one side's max into the other only when that other has none.
            let image = match capped_width(&source, window, cx) {
                Some(width) => image.w(width),
                None => image.max_h(px(REPLY_IMAGE_MAX_H)),
            };
            // Where the image was drawn, for the preview to grow out of it and shrink back into it.
            let probe = {
                let view = view.clone();
                canvas(
                    |_, _, _| {},
                    move |b, _, _, cx| {
                        if let Some(v) = view.upgrade() {
                            v.read(cx).images.drawn.borrow_mut().insert(key.clone(), b);
                        }
                    },
                )
                .absolute()
                .inset_0()
            };
            let group = group.clone();
            opens(SharedString::from(format!("reply-image:{group}:{at}")), image, move |window, cx| {
                _ = view.update(cx, |v, cx| v.open_pictures(group.clone(), all.clone(), at, window, cx));
            })
            .max_w_full()
            .child(probe)
        });
        div().my(px(4.)).flex().flex_wrap().gap(px(8.)).text_color(TEXT_3).children(images)
    }
}

impl Gallery for View {
    fn lightbox(&mut self) -> &mut Option<Lightbox> {
        &mut self.images.lightbox
    }

    fn image(&self, picture: &Picture, _: &App) -> Loaded {
        self.images.opened.get(&picture.url).cloned().unwrap_or(Loaded::Waiting)
    }

    fn thumb(&self, group: &SharedString, at: usize) -> Option<Bounds<Pixels>> {
        self.images.drawn.borrow().get(&(group.clone(), at)).copied()
    }

    fn links(&self) -> bool {
        false
    }

    fn open_link(&mut self, _: String, _: &mut Window, _: &mut Context<Self>) {}
}

impl View {
    /// Previews `pictures` from picture `at`, opening those not read yet off the UI thread.
    pub(crate) fn open_pictures(&mut self, group: SharedString, pictures: Vec<Picture>, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let unread: Vec<String> =
            pictures.iter().map(|p| p.url.clone()).filter(|key| !matches!(self.images.opened.get(key), Some(Loaded::Ready(..)))).collect();
        self.open_lightbox(group, pictures, at, window, cx);
        // Each on its own, so one its host is slow to send holds up no other.
        for key in unread {
            let (files, path) = (self.files(), key.clone());
            let opening = cx.background_spawn(async move { files.open(&path).and_then(|path| size_of(&path).map(|size| (path, size))) });
            cx.spawn(async move |this, cx| {
                let opened = opening.await;
                this.update(cx, |v, cx| {
                    match opened {
                        Some((path, size)) => {
                            // GPUI keeps the failure of an earlier copy that was cut off.
                            let drawn = Resource::from(path.clone());
                            if matches!(cx.fetch_asset::<ImgResourceLoader>(&drawn), Some(Err(_))) {
                                cx.remove_asset::<ImgResourceLoader>(&drawn);
                            }
                            v.images.opened.insert(key, Loaded::Ready(path, size));
                        }
                        // An earlier try that fails late doesn't undo a later one that worked.
                        None => _ = v.images.opened.entry(key).or_insert(Loaded::Failed),
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Files, local_image, reply_pictures, width_within};
    use gpui_kit::base::text::markdown_ast::{Image, Node, Paragraph, Text};
    use std::path::{Path, PathBuf};

    #[test]
    fn a_replys_image_is_a_file_under_the_chats_folder_unless_absolute_and_never_a_web_address() {
        let cwd = Path::new("/r");
        assert_eq!(local_image("shots/a.png", cwd), Some(PathBuf::from("/r/shots/a.png")));
        assert_eq!(local_image("/tmp/b.JPG", cwd), Some(PathBuf::from("/tmp/b.JPG")));
        assert_eq!(local_image("file:///tmp/c.webp", cwd), Some(PathBuf::from("/tmp/c.webp")));
        assert_eq!(local_image("https://x.dev/a.png", cwd), None);
        assert_eq!(local_image("data:image/png;base64,AAAA", cwd), None);
        assert_eq!(local_image("my%20shot.png", cwd), Some(PathBuf::from("/r/my shot.png")));
        assert_eq!(local_image("file:///tmp/a%20b.png", cwd), Some(PathBuf::from("/tmp/a b.png")));
        assert_eq!(local_image("notes.md", cwd), None, "only images open in the preview");
    }

    #[test]
    fn a_picture_taller_than_the_cap_narrows_with_it_and_a_shorter_one_keeps_its_width() {
        assert_eq!(width_within(3000., 300., 360.), 3000.);
        assert_eq!(width_within(2880., 1800., 360.), 576.);
        assert_eq!(width_within(40., 40., 360.), 40.);
    }

    fn paragraph(children: Vec<Node>) -> Node {
        Node::Paragraph(Paragraph { children, position: None })
    }

    fn image(url: &str) -> Node {
        Node::Image(Image { alt: String::new(), url: url.into(), title: None, position: None })
    }

    fn text(value: &str) -> Node {
        Node::Text(Text { value: value.into(), position: None })
    }

    #[test]
    fn a_paragraph_of_only_file_images_becomes_pictures_and_any_words_or_web_image_keep_it_text() {
        let cwd = "/r";
        let files = Files::of(cwd, PathBuf::new());
        let urls = |n: &Node| reply_pictures(n, cwd, &files).map(|ps| ps.into_iter().map(|p| p.url).collect::<Vec<_>>());
        assert_eq!(urls(&paragraph(vec![image("a.png"), text(" "), image("/b.jpg")])), Some(vec!["/r/a.png".into(), "/b.jpg".into()]));
        assert_eq!(urls(&paragraph(vec![text("see "), image("a.png")])), None);
        assert_eq!(urls(&paragraph(vec![image("a.png"), image("https://x.dev/b.png")])), None);
        assert_eq!(urls(&paragraph(vec![text(" ")])), None);
    }

    #[test]
    fn a_reply_from_a_host_shows_the_hosts_images() {
        let shown = |cwd: &str, urls: &[&str]| {
            let files = Files::of(cwd, PathBuf::new());
            let reply = paragraph(urls.iter().map(|url| image(url)).collect());
            reply_pictures(&reply, cwd, &files).unwrap().into_iter().map(|p| p.url).collect::<Vec<_>>()
        };
        assert_eq!(shown("//devbox/r", &["shots/a.png", "/tmp/b.png"]), ["//devbox/r/shots/a.png", "//devbox/tmp/b.png"]);
        assert_eq!(shown("//devbox/100%25 #1", &["my%20shot.png"]), ["//devbox/100%25 #1/my shot.png"]);
        assert_eq!(
            shown("//pc/C:/r", &["shots/a.png", "file:///D:/b.png", r"C:\tmp\my%20c.png"]),
            ["//pc/C:/r/shots/a.png", "//pc/D:/b.png", "//pc/C:/tmp/my c.png"]
        );
    }
}
