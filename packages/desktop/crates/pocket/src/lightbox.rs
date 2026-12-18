use crate::desktop::caption;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use theme::icon;

const TOP: f32 = 56.;
const BOTTOM: f32 = 44.;
const SIDE: f32 = 64.;
/// How far past its edge a zoomed image pans, so its border shows.
const PAN_EDGE: f32 = 24.;
const MOVE: Duration = Duration::from_millis(320);
const CLOSE: Duration = Duration::from_millis(260);
const FADE: Duration = Duration::from_millis(240);
const NOTE: Duration = Duration::from_millis(1600);
const INK: u32 = 0xf3f3f0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    /// `b`, in the window, as the preview places it: from `above` down, under the caption strip.
    fn of(b: Bounds<Pixels>, above: f32) -> Self {
        Self { x: b.origin.x.into(), y: f32::from(b.origin.y) - above, w: b.size.width.into(), h: b.size.height.into() }
    }

    fn holds(&self, p: Point<Pixels>) -> bool {
        let (x, y): (f32, f32) = (p.x.into(), p.y.into());
        (self.x..=self.x + self.w).contains(&x) && (self.y..=self.y + self.h).contains(&y)
    }

    fn toward(self, to: Rect, t: f32) -> Rect {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Rect { x: l(self.x, to.x), y: l(self.y, to.y), w: l(self.w, to.w), h: l(self.h, to.h) }
    }
}

/// An image of `size` fitted between the bars of a `view`-sized window, never past its own size, and the scale that took.
pub(crate) fn fit(size: (f32, f32), view: (f32, f32)) -> (Rect, f32) {
    let (aw, ah) = ((view.0 - SIDE * 2.).max(1.), (view.1 - TOP - BOTTOM).max(1.));
    let s = (aw / size.0).min(ah / size.1).min(1.);
    let (w, h) = (size.0 * s, size.1 * s);
    (Rect { x: (view.0 - w) / 2., y: TOP + (ah - h) / 2., w, h }, s)
}

/// What a zoom shows: the image at its own size, or twice it when it already fits.
pub(crate) fn zoom_scale(size: (f32, f32), view: (f32, f32)) -> f32 {
    if fit(size, view).1 < 0.999 { 1. } else { 2. }
}

fn zoomed(size: (f32, f32), view: (f32, f32), pan: (f32, f32)) -> Rect {
    let z = zoom_scale(size, view);
    let (w, h) = (size.0 * z, size.1 * z);
    let middle = TOP + (view.1 - TOP - BOTTOM) / 2.;
    Rect { x: view.0 / 2. - w / 2. + pan.0, y: middle - h / 2. + pan.1, w, h }
}

/// `pan` kept so a zoomed image can't leave the window; one that fits doesn't move.
pub(crate) fn clamp_pan(size: (f32, f32), view: (f32, f32), pan: (f32, f32)) -> (f32, f32) {
    let z = zoom_scale(size, view);
    let (w, h, room) = (size.0 * z, size.1 * z, view.1 - TOP - BOTTOM);
    let mx = if w > view.0 { (w - view.0) / 2. + PAN_EDGE } else { 0. };
    let my = if h > room { (h - room) / 2. + PAN_EDGE } else { 0. };
    (pan.0.clamp(-mx, mx), pan.1.clamp(-my, my))
}

/// Whether `url` opens in a browser, rather than as a file or another app's link.
pub(crate) fn web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// The last segment of `url`'s path, as the image's file name.
fn file_name(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or_default().rsplit('/').next().unwrap_or_default()
}

/// An image to preview: its address or file, and what it shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Picture {
    pub(crate) alt: String,
    pub(crate) url: String,
}

/// The size in pixels of the image at `path`. Reads the file, so call it off the UI thread.
/// The format comes from the bytes, not the extension: agents save JPEGs as `.png`.
pub(crate) fn size_of(path: &std::path::Path) -> Option<(f32, f32)> {
    let (w, h) = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_dimensions().ok()?;
    Some((w as f32, h as f32))
}

/// Reads the files, so call it off the UI thread.
pub(crate) fn sizes_of(paths: Vec<PathBuf>) -> Vec<(PathBuf, Option<(f32, f32)>)> {
    paths
        .into_iter()
        .map(|path| {
            let size = size_of(&path);
            (path, size)
        })
        .collect()
}

/// Where a picture stands: still loading, saved at a path with its size in pixels, or never coming.
#[derive(Clone)]
pub(crate) enum Loaded {
    Waiting,
    Ready(PathBuf, (f32, f32)),
    Failed,
}

struct Drag {
    from: Point<Pixels>,
    pan: (f32, f32),
    moved: bool,
}

/// The preview of a group's images over the whole window.
pub(crate) struct Lightbox {
    group: SharedString,
    pictures: Vec<Picture>,
    at: usize,
    /// The shown image's size once it loaded, for a pan to stop at its edge.
    size: Option<(f32, f32)>,
    zoomed: bool,
    pan: (f32, f32),
    drag: Option<Drag>,
    /// Where the image moves from, and since when: out of its thumbnail, into a zoom, back on close.
    moving: Option<(Rect, Instant)>,
    /// Where the image was drawn last, to hit-test a click and to start the next move from.
    shown: Option<Rect>,
    opened: Instant,
    closing: Option<Instant>,
    /// How many times the image changed, so the new one fades in.
    turns: usize,
    note: Option<Instant>,
    focus: FocusHandle,
}

impl Lightbox {
    fn start_move(&mut self, now: Instant) {
        self.moving = self.shown.map(|r| (r, now));
    }
}

/// A view that previews its images in a [`Lightbox`] it holds.
pub(crate) trait Gallery: Sized + 'static {
    fn lightbox(&mut self) -> &mut Option<Lightbox>;
    fn image(&self, picture: &Picture, cx: &App) -> Loaded;
    /// Where the thumbnail of `group`'s picture `at` was last drawn, for the preview to grow from.
    fn thumb(&self, group: &SharedString, at: usize) -> Option<Bounds<Pixels>>;
    /// Whether the bar offers to copy a picture's address and open it in a browser; a local file has neither.
    fn links(&self) -> bool;
    fn open_link(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>);

    fn open_lightbox(&mut self, group: SharedString, pictures: Vec<Picture>, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let above = caption::height(caption::strip_shown(), window.zoom());
        let from = self.thumb(&group, at).map(|b| Rect::of(b, above));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        *self.lightbox() = Some(Lightbox {
            group,
            pictures,
            at,
            size: None,
            zoomed: false,
            pan: (0., 0.),
            drag: None,
            moving: from.map(|r| (r, now)),
            shown: None,
            opened: now,
            closing: None,
            turns: 0,
            note: None,
            focus,
        });
        cx.notify();
    }

    fn close_lightbox(&mut self, cx: &mut Context<Self>) {
        let Some(lb) = self.lightbox().as_mut().filter(|lb| lb.closing.is_none()) else { return };
        let now = Instant::now();
        lb.start_move(now);
        lb.closing = Some(now);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLOSE).await;
            this.update(cx, |p, cx| {
                // A preview opened during the close animation isn't the one this timer closes.
                let lightbox = p.lightbox();
                if lightbox.as_ref().is_some_and(|lb| lb.closing == Some(now)) {
                    *lightbox = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn toggle_zoom(&mut self, cx: &mut Context<Self>) {
        let Some(lb) = self.lightbox().as_mut() else { return };
        lb.start_move(Instant::now());
        lb.zoomed = !lb.zoomed;
        lb.pan = (0., 0.);
        cx.notify();
    }

    fn turn(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(lb) = self.lightbox().as_mut() else { return };
        let Some(at) = lb.at.checked_add_signed(by).filter(|&a| a < lb.pictures.len()) else { return };
        (lb.at, lb.size, lb.zoomed, lb.pan, lb.moving, lb.turns) = (at, None, false, (0., 0.), None, lb.turns + 1);
        cx.notify();
    }

    fn pan_by(&mut self, delta: (f32, f32), view: (f32, f32), cx: &mut Context<Self>) {
        let Some(lb) = self.lightbox().as_mut().filter(|lb| lb.zoomed) else { return };
        let Some(size) = lb.size else { return };
        lb.pan = clamp_pan(size, view, (lb.pan.0 + delta.0, lb.pan.1 + delta.1));
        lb.moving = None;
        cx.notify();
    }

    fn lightbox_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "escape" => self.close_lightbox(cx),
            "left" => self.turn(-1, cx),
            "right" => self.turn(1, cx),
            "space" => self.toggle_zoom(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn copy_image_link(&mut self, cx: &mut Context<Self>) {
        let Some(lb) = self.lightbox().as_mut() else { return };
        cx.write_to_clipboard(ClipboardItem::new_string(lb.pictures[lb.at].url.clone()));
        lb.note = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTE).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
        cx.notify();
    }

    /// The preview over the window, all but its caption strip, while one is open.
    fn lightbox_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let viewport = window.viewport_size();
        let above = caption::height(caption::strip_shown(), window.zoom());
        let view: (f32, f32) = (viewport.width.into(), f32::from(viewport.height) - above);
        let now = Instant::now();
        let (picture, group, at) = self.lightbox().as_ref().map(|lb| (lb.pictures[lb.at].clone(), lb.group.clone(), lb.at))?;
        let image = self.image(&picture, cx);
        let thumb = self.thumb(&group, at).map(|b| Rect::of(b, above));
        let links = self.links();
        let lb = self.lightbox().as_mut()?;
        let saved = match &image {
            Loaded::Ready(path, size) => Some((path.clone(), *size)),
            _ => None,
        };
        lb.size = saved.as_ref().map(|(_, size)| *size);
        let target = lb.size.map(|size| match (lb.closing, lb.zoomed) {
            (Some(_), _) => thumb.unwrap_or_else(|| fit(size, view).0),
            (None, true) => zoomed(size, view, lb.pan),
            (None, false) => fit(size, view).0,
        });
        let length = if lb.closing.is_some() { CLOSE } else { MOVE };
        let glide = ui::ease::glide();
        let progress = |since: Instant, over: Duration| (now.saturating_duration_since(since).as_secs_f32() / over.as_secs_f32()).min(1.);
        let rect = target.map(|to| match lb.moving {
            Some((from, since)) if progress(since, length) < 1. => from.toward(to, glide(progress(since, length))),
            _ => to,
        });
        lb.shown = rect;
        let ease = ui::ease::css_ease();
        let fade = match lb.closing {
            Some(since) => 1. - ease(progress(since, FADE)),
            None => ease(progress(lb.opened, FADE)),
        };
        let settling = lb.moving.is_some_and(|(_, since)| progress(since, length) < 1.) || progress(lb.closing.unwrap_or(lb.opened), FADE) < 1.;
        if settling {
            window.request_animation_frame();
        }
        let multi = lb.pictures.len() > 1;
        let scale = lb.size.map(|size| if lb.zoomed { zoom_scale(size, view) } else { fit(size, view).1 });
        let foot = match (lb.note.is_some_and(|at| now.duration_since(at) < NOTE), lb.zoomed, multi) {
            (true, ..) => "Copied the link",
            (_, true, _) => "Drag or scroll to pan · Space to fit",
            (_, false, true) => "Click or Space to zoom · ← → to move · Esc to close",
            (_, false, false) => "Click or Space to zoom · Esc to close",
        };
        let (at, count, zoomed, turns, focus) = (lb.at, lb.pictures.len(), lb.zoomed, lb.turns, lb.focus.clone());

        let ink = |a: f32| Hsla::from(rgb(INK)).opacity(a);
        let swallow = |d: Stateful<Div>| d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let bar_button = |id: &'static str, glyph: &'static str| {
            swallow(
                div()
                    .id(id)
                    .size(px(32.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(9.))
                    .cursor_pointer()
                    .hover(|s| s.bg(hsla(0., 0., 1., 0.12)))
                    .active(|s| s.bg(hsla(0., 0., 1., 0.2)))
                    .child(icon(glyph, 14., rgb(INK))),
            )
        };
        let name = file_name(&picture.url).to_string();
        let (title, file) = if picture.alt.is_empty() || picture.alt == name { (name, None) } else { (picture.alt.clone(), Some(name)) };
        let url = picture.url.clone();
        let top = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(TOP))
            .flex()
            .items_center()
            .gap(px(4.))
            .pl(px(crate::desktop::chrome::lights(crate::desktop::chrome::HAS_LIGHTS, window.zoom()).max(10.)))
            .pr(px(10.))
            // Darker than the design's: GPUI has no backdrop blur to hide the window behind the bar.
            .bg(linear_gradient(180., linear_color_stop(hsla(0., 0., 0., 0.85), 0.), linear_color_stop(hsla(0., 0., 0., 0.), 1.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .mr(px(6.))
                    .child(div().text_size(px(12.5)).line_height(px(16.)).font_weight(FontWeight::SEMIBOLD).truncate().child(title))
                    .children(file.map(|f| div().font_family(theme::MONO).text_size(px(11.)).line_height(px(14.)).text_color(ink(0.66)).truncate().child(f))),
            )
            .when(multi, |d| {
                d.child(div().px(px(6.)).font_family(theme::MONO).text_size(px(11.5)).text_color(ink(0.75)).child(format!("{} / {count}", at + 1)))
            })
            .children(scale.map(|s| {
                div()
                    .min_w(px(44.))
                    .px(px(6.))
                    .text_right()
                    .font_family(theme::MONO)
                    .text_size(px(11.5))
                    .text_color(ink(0.75))
                    .child(format!("{}%", (s * 100.).round()))
            }))
            .child(
                bar_button("pr-lb-zoom", if zoomed { "zoom-out" } else { "zoom-in" })
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(if zoomed { "Fit to window" } else { "Zoom to 100%" }).build(window, cx)
                    })
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_zoom(cx))),
            )
            .when(links, |d| d.child(bar_button("pr-lb-copy", "link").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_image_link(cx)))))
            .when(links && web(&url), |d| {
                d.child(
                    bar_button("pr-lb-open", "external").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_link(url.clone(), window, cx))),
                )
            })
            .child(bar_button("pr-lb-close", "x").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_lightbox(cx))))
            // Occluding, so a press on them doesn't reach the picture below, whose click shuts the preview.
            .children(caption::over(true).map(|c| c.self_stretch().mr(px(-10.)).occlude()));
        let nav = |id: &'static str, glyph: &'static str, by: isize, enabled: bool| {
            swallow(
                div()
                    .id(id)
                    .absolute()
                    .top(relative(0.5))
                    .mt(px(-20.))
                    .size(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(hsla(0., 0., 0.14, 0.72))
                    .border_1()
                    .border_color(hsla(0., 0., 1., 0.14))
                    .child(icon(glyph, 14., gpui_kit::white())),
            )
            .when(!enabled, |d| d.opacity(0.35))
            .when(enabled, |d| {
                d.cursor_pointer().hover(|s| s.bg(hsla(0., 0., 0.2, 0.8))).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.turn(by, cx)))
            })
        };
        let chrome = div()
            .absolute()
            .inset_0()
            .opacity(fade)
            .child(top)
            .when(multi, |d| {
                d.child(nav("pr-lb-prev", "arrow-left", -1, at > 0).left(px(14.))).child(nav("pr-lb-next", "arrow-right", 1, at + 1 < count).right(px(14.)))
            })
            .child(div().absolute().left_0().right_0().bottom(px(14.)).text_center().text_size(px(11.5)).text_color(ink(0.62)).child(foot));

        let failed = matches!(image, Loaded::Failed);
        let image = match (rect, saved) {
            (Some(r), Some((path, _))) => div()
                .absolute()
                .left(px(r.x))
                .top(px(r.y))
                .w(px(r.w))
                .h(px(r.h))
                .shadow(vec![ui::shadow(rgba(0x00000066), 8., 24.)])
                .child(img(path).size_full())
                .with_animation(
                    ElementId::NamedInteger("pr-lb-image".into(), turns as u64),
                    Animation::new(FADE).with_easing(ui::ease::css_ease()),
                    // With no thumbnail to grow from or shrink into, the image fades with the backdrop instead of popping.
                    move |d, t| d.opacity(if turns == 0 { 1. } else { t } * if thumb.is_none() { fade } else { 1. }),
                )
                .into_any_element(),
            _ => div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(ink(0.75))
                .child(if failed { "Image unavailable" } else { "Loading…" })
                .into_any_element(),
        };
        let stage = div()
            .id("pr-lb-stage")
            .absolute()
            .inset_0()
            .overflow_hidden()
            .when(zoomed, |d| d.cursor(CursorStyle::OpenHand))
            .child(image)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, _| {
                    if let Some(lb) = this.lightbox().as_mut() {
                        lb.drag = Some(Drag { from: e.position, pan: lb.pan, moved: false });
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                let Some(lb) = this.lightbox().as_mut() else { return };
                let Some(drag) = lb.drag.as_mut().filter(|_| e.pressed_button == Some(MouseButton::Left)) else { return };
                let (dx, dy): (f32, f32) = ((e.position.x - drag.from.x).into(), (e.position.y - drag.from.y).into());
                drag.moved |= dx.abs() > 3. || dy.abs() > 3.;
                let start = drag.pan;
                let current = lb.pan;
                this.pan_by((start.0 + dx - current.0, start.1 + dy - current.1), view, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseUpEvent, _, cx| {
                    let Some(lb) = this.lightbox().as_mut() else { return };
                    let Some(drag) = lb.drag.take() else { return };
                    match (drag.moved, lb.shown.is_some_and(|r| r.holds(e.position - point(px(0.), px(above))))) {
                        (true, _) => {}
                        (false, true) => this.toggle_zoom(cx),
                        (false, false) => this.close_lightbox(cx),
                    }
                }),
            )
            .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                let d = e.delta.pixel_delta(px(16.));
                this.pan_by((d.x.into(), d.y.into()), view, cx);
            }));
        let root = div()
            .id("pr-lightbox")
            .track_focus(&focus)
            .occlude()
            .w(px(view.0))
            .h(px(view.1))
            .relative()
            .text_color(rgb(INK))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| this.lightbox_key(e, cx)))
            .child(div().absolute().inset_0().bg(rgba(0x0a0a0ad1)).opacity(fade))
            .child(stage)
            .child(chrome);
        Some(deferred(anchored().position(point(px(0.), px(above))).child(root)).with_priority(3).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{BOTTOM, Rect, SIDE, TOP, clamp_pan, file_name, fit, size_of, zoom_scale};
    use gpui_kit::{bounds, point, px, size};

    #[test]
    fn under_a_caption_strip_a_thumbnail_sits_that_much_higher_in_the_preview() {
        let thumb = bounds(point(px(300.), px(200.)), size(px(80.), px(60.)));
        assert_eq!(Rect::of(thumb, 32.), Rect { x: 300., y: 168., w: 80., h: 60. });
        assert_eq!(Rect::of(thumb, 0.), Rect { x: 300., y: 200., w: 80., h: 60. });
    }

    #[test]
    fn a_big_image_shrinks_to_fit_between_the_bars_and_a_small_one_keeps_its_size() {
        let view = (1440., 900.);
        let (r, s) = fit((4000., 2000.), view);
        assert_eq!((r.w, s), (1440. - SIDE * 2., (1440. - SIDE * 2.) / 4000.));
        assert!(r.y >= TOP && r.y + r.h <= 900. - BOTTOM);
        let (r, s) = fit((200., 100.), view);
        assert_eq!((r.w, r.h, s), (200., 100., 1.));
        assert_eq!((r.x, r.y), (620., TOP + (900. - TOP - BOTTOM - 100.) / 2.));
    }

    #[test]
    fn a_zoom_shows_the_image_at_its_size_or_doubled_when_it_already_fits() {
        assert_eq!(zoom_scale((4000., 2000.), (1440., 900.)), 1.);
        assert_eq!(zoom_scale((200., 100.), (1440., 900.)), 2.);
    }

    #[test]
    fn a_pan_stops_past_the_edge_and_an_image_that_fits_stays_put() {
        let view = (1440., 900.);
        assert_eq!(clamp_pan((4000., 400.), view, (5000., 50.)), ((4000. - 1440.) / 2. + 24., 0.));
        assert_eq!(clamp_pan((200., 100.), view, (30., -30.)), (0., 0.));
    }

    #[test]
    fn an_image_is_named_by_the_last_part_of_its_path() {
        assert_eq!(file_name("https://github.com/user-attachments/assets/1b99.png?jwt=x#y"), "1b99.png");
        assert_eq!(file_name("https://x/"), "");
    }

    #[test]
    fn an_image_gets_its_size_from_its_content_not_its_name() {
        let dir = std::env::temp_dir().join(format!("pocket-size-of-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (jpeg, png, text) = (dir.join("shot.png"), dir.join("shot.jpg"), dir.join("notes.png"));
        image::RgbImage::new(7, 5).save_with_format(&jpeg, image::ImageFormat::Jpeg).unwrap();
        image::RgbImage::new(3, 2).save_with_format(&png, image::ImageFormat::Png).unwrap();
        std::fs::write(&text, "not an image").unwrap();
        let sizes = (size_of(&jpeg), size_of(&png), size_of(&text));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(sizes, (Some((7., 5.)), Some((3., 2.)), None));
    }
}
