use super::PrSide;
use super::body::{Picture, all_pictures, blocks};
use crate::lightbox::{Gallery, Lightbox, Loaded};
use git::github::{self, Pr};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder, ImageFormat, ImageReader};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use theme::*;

const SINGLE_MAX_H: f32 = 220.;
const TILE_H: f32 = 104.;
/// Tiles a group shows; the last one counts the rest.
const TILES: usize = 4;

/// Thumbnail bounds by group and place in it.
type Drawn = HashMap<(SharedString, usize), Bounds<Pixels>>;

/// Pixels a picture may have, so a small file can't decode to gigabytes.
const PIXELS: u64 = 40_000_000;
/// Bytes every frame of an animation may take decoded; a bigger one previews as its first frame.
const FRAMES_BUDGET: u64 = 256 << 20;
/// The longest side a thumbnail is drawn from.
const STILL_SIDE: u32 = 1600;
/// How long a failed download waits before the PR's next change tries it again.
const RETRY: Duration = Duration::from_secs(60);
/// Downloads that run at once, so a PR full of screenshots doesn't take every background thread.
const DOWNLOADS: usize = 4;

/// An image saved to disk, with its size in pixels.
pub(crate) struct Saved {
    /// What the preview shows: the image, or its still when it is an animation too big to play.
    pub(crate) path: PathBuf,
    /// What a thumbnail shows: a first frame no bigger than [`STILL_SIDE`], so a thumbnail neither animates nor decodes a huge picture.
    pub(crate) still: PathBuf,
    pub(crate) size: (f32, f32),
    pub(crate) gif: bool,
}

pub(crate) enum Load<'a> {
    Waiting,
    Ready(&'a Saved),
    Failed,
}

/// The PR's images saved so far, and those that won't load.
#[derive(Default)]
pub(crate) struct Images {
    asked: HashSet<String>,
    saved: HashMap<String, Saved>,
    /// When each download failed; `None` for an address the panel never fetches.
    failed: HashMap<String, Option<Instant>>,
    /// Downloads waiting their turn: the address, the PR's address, and the folder to save to.
    queue: VecDeque<(String, String, PathBuf)>,
    running: usize,
    /// Where each thumbnail was last drawn, by its group and place in it, for the preview to grow from.
    pub(super) drawn: Rc<RefCell<Drawn>>,
}

impl Images {
    pub(crate) fn load(&self, url: &str) -> Load<'_> {
        match self.saved.get(url) {
            Some(saved) => Load::Ready(saved),
            None if self.failed.contains_key(url) => Load::Failed,
            None => Load::Waiting,
        }
    }

    pub(crate) fn insert(&mut self, url: String, saved: Saved) {
        self.asked.insert(url.clone());
        self.failed.remove(&url);
        self.saved.insert(url, saved);
    }

    /// Those of `urls` to fetch now, marked asked: each once, and again once a failed download has waited [`RETRY`].
    fn ask(&mut self, urls: impl IntoIterator<Item = String>, now: Instant) -> Vec<String> {
        urls.into_iter()
            .filter(|u| {
                let retry = self.failed.get(u).is_some_and(|at| at.is_some_and(|t| now.duration_since(t) >= RETRY));
                if retry {
                    // Restarts the wait, so a refresh while this retry runs doesn't queue a second download into the same file.
                    self.failed.insert(u.clone(), Some(now));
                }
                self.asked.insert(u.clone()) || retry
            })
            .collect()
    }
}

/// The count of images a group's last tile stands for.
fn more_label(n: usize) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x0a0a0a8f))
        .text_color(gpui_kit::white())
        .text_size(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(format!("+{n}"))
}

pub(super) use crate::lightbox::web;

/// Every image the PR's description, reviews and comments show.
fn pictures_of(pr: &Pr) -> Vec<String> {
    let bodies = [pr.body.as_str()].into_iter().chain(pr.notes.iter().map(|n| n.body.as_str())).chain(pr.submitted.iter().map(|s| s.body.as_str()));
    bodies.flat_map(|b| all_pictures(blocks(b))).map(|p| p.url).collect()
}

/// How many frames the animation at `path` has, counting no further than one past `limit`.
fn frames(path: &Path, format: ImageFormat, limit: u64) -> u64 {
    let Ok(file) = std::fs::File::open(path) else { return 1 };
    let file = std::io::BufReader::new(file);
    let count = |frames: image::Frames| frames.take(limit as usize + 1).filter_map(Result::ok).count() as u64;
    match format {
        ImageFormat::Gif => GifDecoder::new(file).map_or(1, |d| count(d.into_frames())),
        ImageFormat::WebP => WebPDecoder::new(file).map_or(1, |d| if d.has_animation() { count(d.into_frames()) } else { 1 }),
        _ => 1,
    }
}

/// Where `url` is saved in `dir`: named by a hash of the address, never by its path.
fn cached(url: &str, dir: &Path) -> PathBuf {
    let mut hash = DefaultHasher::new();
    url.hash(&mut hash);
    dir.join(format!("{:016x}", hash.finish()))
}

/// Downloads `url` into `dir`, named by a hash of the address, and reads its size; anything but a small PNG or JPEG also gets a still to draw thumbnails from.
fn save(url: &str, pr_url: &str, dir: &Path) -> Result<Saved, Unsaved> {
    std::fs::create_dir_all(dir).map_err(|_| Unsaved::Retry)?;
    let path = cached(url, dir);
    if !github::fetch_image(url, pr_url, &path) {
        return Err(Unsaved::Retry);
    }
    let saved = read(&path);
    if saved.is_err() {
        std::fs::remove_file(&path).ok();
        std::fs::remove_file(path.with_extension("png")).ok();
    }
    saved
}

/// Why an image isn't saved: a download or file to try again, or a picture too big to ever show.
enum Unsaved {
    Retry,
    Never,
}

/// The image saved at `path`, its size, and its still.
fn read(path: &Path) -> Result<Saved, Unsaved> {
    let open = || ImageReader::open(path).ok()?.with_guessed_format().ok();
    let reader = open().ok_or(Unsaved::Retry)?;
    let format = reader.format().ok_or(Unsaved::Retry)?;
    let (w, h) = reader.into_dimensions().map_err(|_| Unsaved::Retry)?;
    let pixels = u64::from(w) * u64::from(h);
    if pixels > PIXELS {
        return Err(Unsaved::Never);
    }
    let playable = FRAMES_BUDGET / (4 * pixels).max(1);
    let count = frames(path, format, playable);
    let plain = matches!(format, ImageFormat::Png | ImageFormat::Jpeg) && w.max(h) <= STILL_SIDE;
    let still = if plain { path.to_path_buf() } else { path.with_extension("png") };
    if !plain && !still.exists() {
        let first = open().and_then(|r| r.decode().ok()).ok_or(Unsaved::Retry)?;
        let first = if w.max(h) > STILL_SIDE { first.thumbnail(STILL_SIDE, STILL_SIDE) } else { first };
        first.save_with_format(&still, ImageFormat::Png).map_err(|_| Unsaved::Retry)?;
    }
    let shown = if count > playable { still.clone() } else { path.to_path_buf() };
    Ok(Saved { path: shown, still, size: (w as f32, h as f32), gif: format == ImageFormat::Gif && count > 1 })
}

impl Gallery for PrSide {
    fn lightbox(&mut self) -> &mut Option<Lightbox> {
        &mut self.lightbox
    }

    fn image(&self, picture: &Picture, _: &App) -> Loaded {
        match self.images.load(&picture.url) {
            Load::Ready(saved) => Loaded::Ready(saved.path.clone(), saved.size),
            Load::Waiting => Loaded::Waiting,
            Load::Failed => Loaded::Failed,
        }
    }

    fn thumb(&self, group: &SharedString, at: usize) -> Option<Bounds<Pixels>> {
        self.images.drawn.borrow().get(&(group.clone(), at)).copied()
    }

    fn links(&self) -> bool {
        true
    }

    fn open_link(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_pr(url, window, cx);
    }
}

impl PrSide {
    pub(crate) fn fetch_images(&mut self, pr: &Pr, dir: PathBuf, cx: &mut Context<Self>) {
        for url in self.images.ask(pictures_of(pr), Instant::now()) {
            if !github::image_fetchable(&url, &pr.url) {
                self.images.failed.insert(url, None);
                continue;
            }
            self.images.queue.push_back((url, pr.url.clone(), dir.clone()));
        }
        self.download_next(cx);
    }

    /// Starts queued downloads until [`DOWNLOADS`] run at once.
    fn download_next(&mut self, cx: &mut Context<Self>) {
        while self.images.running < DOWNLOADS {
            let Some((url, pr_url, dir)) = self.images.queue.pop_front() else { return };
            self.images.running += 1;
            let task = cx.background_executor().spawn({
                let url = url.clone();
                async move { save(&url, &pr_url, &dir) }
            });
            cx.spawn(async move |this, cx| {
                let saved = task.await;
                this.update(cx, |p, cx| {
                    p.images.running -= 1;
                    match saved {
                        Ok(saved) => p.images.insert(url, saved),
                        Err(Unsaved::Retry) => {
                            p.images.failed.insert(url, Some(Instant::now()));
                        }
                        Err(Unsaved::Never) => {
                            p.images.failed.insert(url, None);
                        }
                    }
                    p.download_next(cx);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    /// A group of images: one full width, more two to a row, a lone last one spanning the row, and past four, `+N` on the last.
    pub(super) fn pictures(&self, group: &str, pictures: &[Picture], cx: &mut Context<Self>) -> AnyElement {
        let group = SharedString::from(group.to_string());
        let shown = pictures.len().min(TILES);
        let more = pictures.len() - shown;
        if pictures.len() == 1 {
            return div().mt(px(6.)).mb(px(2.)).child(self.picture(&group, pictures, 0, None, cx)).into_any_element();
        }
        let tiles: Vec<AnyElement> = (0..shown)
            .map(|i| {
                let more = (i == shown - 1 && more > 0).then_some(more);
                div().h(px(TILE_H)).flex_1().min_w_0().child(self.picture(&group, pictures, i, more, cx)).into_any_element()
            })
            .collect();
        let mut tiles = tiles.into_iter();
        let mut rows = Vec::new();
        while let Some(first) = tiles.next() {
            rows.push(div().flex().gap(px(6.)).child(first).children(tiles.next()));
        }
        div().mt(px(6.)).mb(px(2.)).flex().flex_col().gap(px(6.)).children(rows).into_any_element()
    }

    /// One image of a group: its shimmer while it loads, the picture fading in, or what it was meant to show.
    fn picture(&self, group: &SharedString, pictures: &[Picture], i: usize, more: Option<usize>, cx: &mut Context<Self>) -> AnyElement {
        let p = &pictures[i];
        let tile = pictures.len() > 1;
        let frame = div()
            .id(SharedString::from(format!("pr-im:{group}:{i}")))
            .relative()
            .w_full()
            .h_full()
            .overflow_hidden()
            .rounded(px(10.))
            .border_1()
            .border_color(SEPARATOR)
            .bg(FILL_2);
        match self.images.load(&p.url) {
            Load::Ready(saved) => {
                let (w, h) = saved.size;
                let drawn = self.images.drawn.clone();
                let key = (group.clone(), i);
                let probe = canvas(
                    move |b, _, _| {
                        drawn.borrow_mut().insert(key.clone(), b);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0();
                let list = pictures.to_vec();
                let picture = img(saved.still.clone()).size_full().object_fit(ObjectFit::Cover).with_animation(
                    SharedString::from(format!("pr-im-in:{}", p.url)),
                    Animation::new(Duration::from_millis(300)).with_easing(ui::ease::css_ease()),
                    |e, t| e.opacity(t),
                );
                let group_name = group.clone();
                frame
                    .when(!tile, |d| d.h_auto().aspect_ratio(w / h.max(1.)).max_h(px(SINGLE_MAX_H)))
                    .group(SharedString::from(format!("pr-im-g:{group}:{i}")))
                    .cursor_pointer()
                    .child(picture)
                    .child(div().absolute().inset_0().group_hover(SharedString::from(format!("pr-im-g:{group}:{i}")), |s| s.bg(hsla(0., 0., 1., 0.07))))
                    .children(saved.gif.then(|| {
                        div()
                            .absolute()
                            .left(px(7.))
                            .bottom(px(7.))
                            .px(px(5.))
                            .py(px(1.))
                            .rounded(px(4.))
                            .bg(rgba(0x000000a8))
                            .text_color(gpui_kit::white())
                            .text_size(px(10.))
                            .line_height(px(13.))
                            .font_weight(FontWeight::BOLD)
                            .child("GIF")
                    }))
                    .children(more.map(more_label))
                    .child(probe)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_lightbox(group_name.clone(), list.clone(), i, window, cx)))
                    .into_any_element()
            }
            Load::Waiting => frame
                .when(!tile, |d| d.h(px(160.)))
                .bg(FILL_1)
                .with_animation(SharedString::from(format!("pr-im-wait:{group}:{i}")), Animation::new(Duration::from_millis(1300)).repeat(), |d, t| {
                    d.opacity(1. - 0.4 * (1. - (2. * t - 1.).abs()))
                })
                .into_any_element(),
            Load::Failed if more.is_some() => {
                let (list, group) = (pictures.to_vec(), group.clone());
                frame
                    .cursor_pointer()
                    .child(div().absolute().top(px(10.)).left(px(10.)).child(icon("image-off", 16., TEXT_3)))
                    .children(more.map(more_label))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_lightbox(group.clone(), list.clone(), i, window, cx)))
                    .into_any_element()
            }
            Load::Failed => {
                let url = p.url.clone();
                let open = web(&url).then(|| {
                    super::side::icon_button(SharedString::from(format!("pr-im-open:{group}:{i}")), icon("external", 14., TEXT_2))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_pr(url.clone(), window, cx)))
                });
                let text = div()
                    .min_w_0()
                    .child(div().text_size(px(12.)).line_height(px(15.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child("Image unavailable"))
                    .child(div().text_size(px(11.5)).line_height(px(15.)).text_color(TEXT_2).truncate().child(p.alt.clone()));
                if tile {
                    frame
                        .flex()
                        .flex_col()
                        .justify_end()
                        .gap(px(6.))
                        .p(px(10.))
                        .child(icon("image-off", 16., TEXT_3))
                        .child(text.w_full())
                        .children(open.map(|o| div().absolute().top(px(4.)).right(px(4.)).child(o)))
                        .into_any_element()
                } else {
                    frame
                        .h_auto()
                        .min_h(px(52.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .pl(px(12.))
                        .pr(px(6.))
                        .py(px(8.))
                        .child(icon("image-off", 16., TEXT_3))
                        .child(text.flex_1())
                        .children(open)
                        .into_any_element()
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Images, RETRY, cached, save};
    use image::codecs::gif::GifEncoder;
    use image::{Frame, Rgba, RgbaImage};
    use std::time::Instant;

    #[test]
    fn a_gif_saved_without_an_extension_still_decodes_and_gets_a_still() {
        let dir = std::env::temp_dir().join(format!("pr-images-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let url = "https://github.com/a.gif";
        let frame = |v| Frame::new(RgbaImage::from_pixel(4, 3, Rgba([v, 0, 0, 255])));
        let mut file = std::fs::File::create(cached(url, &dir)).unwrap();
        GifEncoder::new(&mut file).encode_frames([frame(0), frame(255)]).unwrap();
        drop(file);
        let Ok(saved) = save(url, "https://github.com/acme/app/pull/1", &dir) else { panic!("not saved") };
        assert!(saved.gif && saved.still.exists() && saved.still != saved.path);
        assert_eq!(saved.size, (4., 3.));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_download_that_is_not_an_image_leaves_the_cache() {
        let dir = std::env::temp_dir().join(format!("pr-images-html-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let url = "https://github.com/login.png";
        std::fs::write(cached(url, &dir), "<html>Sign in</html>").unwrap();
        assert!(save(url, "https://github.com/acme/app/pull/1", &dir).is_err());
        assert!(!cached(url, &dir).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_failed_download_is_tried_again_once_after_a_wait_and_a_refused_address_never() {
        let (mut images, now) = (Images::default(), Instant::now());
        let urls = || ["https://github.com/a.png".to_string(), "https://x.io/b.png".to_string()];
        assert_eq!(images.ask(urls(), now).len(), 2);
        images.failed.insert(urls()[0].clone(), Some(now));
        images.failed.insert(urls()[1].clone(), None);
        assert!(images.ask(urls(), now).is_empty());
        assert_eq!(images.ask(urls(), now + RETRY), [urls()[0].clone()]);
        assert!(images.ask(urls(), now + RETRY).is_empty());
    }
}
