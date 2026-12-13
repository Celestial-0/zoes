use super::{Explorer, ExplorerEvent};
use crate::desktop::Desktop;
use crate::explorer::preview::{FileView, relative};
use crate::git_ui::changes::header::head_button;
use crate::git_ui::diff::detail::{self as layout, FILES_PREVIEW, Head, Mode, blank};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::Duration;
use theme::*;

/// How long the preview takes to slide over the list or back off it.
const SLIDE: Duration = Duration::from_millis(380);
/// The list fades out in this much of the slide.
const FADE: f32 = 220. / 380.;

/// The file the Files panel previews, and the slide that brings it over the list while the panel is narrow.
#[derive(Default)]
pub(crate) struct Preview {
    pub(crate) path: Option<String>,
    /// The last slide, counted so each runs afresh, and whether it brought the preview in; `None` once a preview shows without one.
    slide: Option<(usize, bool)>,
    slides: usize,
    width: f32,
    mode: Mode,
    menu: bool,
    /// Where the list's seam was dragged to.
    list: Option<f32>,
}

impl Preview {
    /// Records the panel's width; true when it changed.
    fn measure(&mut self, width: f32) -> bool {
        let moved = self.width != width;
        (self.width, self.mode) = (width, layout::mode(width));
        moved
    }

    /// Shows `path`; with `slide` it comes in over the list, unless a preview already covers it.
    fn open(&mut self, path: String, slide: bool) {
        let covered = self.path.is_some() && self.slide.is_none_or(|(_, opening)| opening);
        self.path = Some(path);
        self.menu = false;
        if covered {
            return;
        }
        self.slide = slide.then(|| {
            self.slides += 1;
            (self.slides, true)
        });
    }

    /// Takes the preview away: at once, or with `slide` back off the list, returning the slide to `settle` once it ends.
    fn close(&mut self, slide: bool) -> Option<usize> {
        self.menu = false;
        if !slide {
            (self.path, self.slide) = (None, None);
            return None;
        }
        self.slides += 1;
        self.slide = Some((self.slides, false));
        Some(self.slides)
    }

    /// Lets go of the file once slide `n` took it away, unless it came back meanwhile.
    fn settle(&mut self, n: usize) -> bool {
        let gone = self.slide == Some((n, false));
        if gone {
            (self.path, self.slide) = (None, None);
        }
        gone
    }
}

/// How far the preview covers the list `t` into a slide.
fn covered(opening: bool, t: f32) -> f32 {
    let curve = ui::ease::cubic_bezier(0.32, 0.72, 0., 1.)(t);
    if opening { curve } else { 1. - curve }
}

/// How visible the list is `t` into a slide: it fades out early on the way in and back early on the way out.
fn list_opacity(opening: bool, t: f32) -> f32 {
    let faded = ui::ease::cubic_bezier(0., 0., 0.58, 1.)((t / FADE).min(1.));
    if opening { 1. - faded } else { faded }
}

impl Explorer {
    /// Previews `path` in the panel; a double click opens it in a tab of its own.
    pub(crate) fn open(&mut self, path: String, pin: bool, cx: &mut Context<Self>) {
        if pin {
            return cx.emit(ExplorerEvent::Open { path, pin: true });
        }
        let slide = self.preview.mode == Mode::Narrow && !cx.reduce_motion();
        self.preview.open(path, slide);
        cx.emit(ExplorerEvent::Previewed);
        cx.notify();
    }

    pub(crate) fn close_preview(&mut self, cx: &mut Context<Self>) {
        let slide = self.preview.mode == Mode::Narrow && !cx.reduce_motion();
        if let Some(n) = self.preview.close(slide) {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SLIDE).await;
                this.update(cx, |e, cx| {
                    if e.preview.settle(n) {
                        cx.emit(ExplorerEvent::Previewed);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
        cx.emit(ExplorerEvent::Previewed);
        cx.notify();
    }

    /// `tree` with the previewed file beside it, or slid over it while the panel is narrow.
    pub(super) fn with_preview(&mut self, tree: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let measure = layout::measure(cx, |this: &mut Self, width, _| this.preview.measure(width));
        let panel = div().id("explore-panel").relative().flex_1().min_h_0().flex().child(measure);
        let (mode, width) = (self.preview.mode, self.preview.width);
        let detail = self.detail(cx);
        if mode != Mode::Narrow {
            let detail = detail.unwrap_or_else(|| blank("file", "Select a file to preview it"));
            let w = layout::list_width(width, self.preview.list);
            let set: fn(&mut Self, Option<f32>) = |this, x| this.preview.list = x;
            return panel
                .child(tree.w(px(w)).flex_none().border_r(px(1.)).border_color(SEPARATOR))
                .child(detail)
                .child(layout::list_seam("files-list-seam", w, set, cx))
                .on_drag_move(layout::on_list_seam("files-list-seam", set, cx));
        }
        let Some(detail) = detail else { return panel.flex_col().child(tree) };
        let shadow =
            |x: f32, blur: f32, color: Hsla| BoxShadow { color, offset: point(px(x), px(0.)), blur_radius: px(blur), spread_radius: px(0.), inset: false };
        let detail = div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .bg(crate::panels::pane_fill())
            .occlude()
            .shadow(vec![shadow(-1., 0., HAIRLINE.into()), shadow(-16., 32., black().opacity(0.28))])
            .child(detail);
        let tree = div().absolute().inset_0().flex().flex_col().child(tree);
        match self.preview.slide.filter(|_| !cx.reduce_motion()) {
            Some((n, opening)) => panel
                .child(tree.with_animation(("drill-list", n), Animation::new(SLIDE), move |d, t| {
                    let x = -0.22 * width * covered(opening, t);
                    d.left(px(x)).right(px(-x)).opacity(list_opacity(opening, t))
                }))
                .child(detail.with_animation(("drill-detail", n), Animation::new(SLIDE), move |d, t| {
                    let x = width * (1. - covered(opening, t));
                    d.left(px(x)).right(px(-x))
                })),
            None => panel.child(detail),
        }
    }

    /// The previewed file under its head.
    fn detail(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let (path, view) = (self.preview.path.clone()?, self.inputs.detail.clone()?);
        let rel = relative(&path, self.inputs.root.as_deref().unwrap_or_default());
        let totals = self.inputs.repo.as_ref().and_then(|r| r.files.iter().find(|f| f.path == rel)).map(|f| (f.added, f.removed));
        let more = self.detail_more(path, cx);
        let head = Head { path: &rel, mode: self.preview.mode, back_to: "Files", totals }.render(
            None,
            more,
            Box::new(|this: &mut Self, _, cx| this.close_preview(cx)),
            cx,
        );
        Some(div().flex_1().min_w_0().min_h_0().flex().flex_col().child(head).child(view))
    }

    fn detail_more(&self, path: String, cx: &mut Context<Self>) -> AnyElement {
        let open = self.preview.menu;
        let button = ui::popover_trigger(
            head_button("preview-more", "more").when(open, |d| d.bg(FILL_3)),
            open,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.preview.menu = true;
                cx.notify();
            }),
        );
        let menu = ui::pop(div().id("preview-menu"))
            .w(px(200.))
            .p(px(6.))
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.preview.menu = false;
                cx.notify();
            }))
            .child(ui::menu_row("preview-open-tab", "external", "Open in tab", None).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.preview.menu = false;
                cx.emit(ExplorerEvent::Open { path: path.clone(), pin: true });
                cx.notify();
            })));
        div().relative().child(button).when(open, |d| d.child(ui::dropdown_right(28., ui::menu_in("preview-menu-in", menu)))).into_any_element()
    }
}

impl Desktop {
    /// The file the Files panel previews, kept under the panel's own preview key and read anew when that key showed another.
    pub(super) fn files_detail(&mut self, cx: &mut Context<Self>) -> Option<Entity<FileView>> {
        let path = self.explorer.read(cx).preview.path.clone()?;
        let pane = FILES_PREVIEW;
        if self.preview.read(cx).file(pane) != Some(path.as_str()) {
            let source = self.store.files.markdown_source;
            self.preview.update(cx, |p, _| p.state.open(pane, path, source));
            self.load_file(pane, cx);
        }
        let (files, code_size) = (&self.store.files, self.store.appearance.code_size());
        Some(self.preview.update(cx, |p, cx| {
            p.style(files, code_size);
            p.view(pane, cx)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::{Preview, covered, list_opacity};

    fn narrow() -> Preview {
        let mut p = Preview::default();
        p.measure(400.);
        p
    }

    #[test]
    fn opening_from_nothing_slides_the_preview_in_but_switching_files_does_not() {
        let mut p = narrow();
        p.open("/r/a.rs".into(), true);
        assert_eq!(p.slide, Some((1, true)));
        p.open("/r/b.rs".into(), true);
        assert_eq!((p.path.as_deref(), p.slide), (Some("/r/b.rs"), Some((1, true))));
    }

    #[test]
    fn closing_slides_away_and_lets_go_of_the_file_only_once_that_slide_ends() {
        let mut p = narrow();
        p.open("/r/a.rs".into(), true);
        let n = p.close(true).unwrap();
        assert!(p.path.is_some());
        assert!(p.settle(n));
        assert_eq!((p.path, p.slide), (None, None));
    }

    #[test]
    fn a_file_opened_while_the_last_slides_away_slides_back_in_and_stays() {
        let mut p = narrow();
        p.open("/r/a.rs".into(), true);
        let n = p.close(true).unwrap();
        p.open("/r/b.rs".into(), true);
        assert!(!p.settle(n));
        assert_eq!(p.path.as_deref(), Some("/r/b.rs"));
        assert_eq!(p.slide, Some((n + 1, true)));
    }

    #[test]
    fn closing_without_a_slide_lets_go_at_once() {
        let mut p = Preview::default();
        p.open("/r/a.rs".into(), false);
        assert_eq!(p.slide, None);
        assert_eq!(p.close(false), None);
        assert_eq!(p.path, None);
    }

    #[test]
    fn the_slide_runs_from_uncovered_to_covered_and_back_with_the_list_fading_early() {
        assert_eq!((covered(true, 0.), covered(true, 1.), covered(false, 0.), covered(false, 1.)), (0., 1., 1., 0.));
        assert_eq!((list_opacity(true, 0.), list_opacity(true, 0.6), list_opacity(false, 0.6)), (1., 0., 1.));
    }
}
