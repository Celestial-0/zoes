use super::canvas::Area;
use super::header::tip;
use super::{Editor, EditorEvent};
use gpui_kit::component::input::Editor as SourceView;
use gpui_kit::*;
use std::sync::Arc;
use std::time::Instant;
use theme::*;
use web::design::Layout;

const TOOLS: f32 = 62.;
const LABEL: f32 = 18.;
const LABEL_GAP: f32 = 10.;
const EDGE: f32 = 12.;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Fits {
    names: bool,
    device: bool,
    size: bool,
    text: f32,
    gap: f32,
}

impl Fits {
    fn at(width: f32) -> Self {
        let tight = width <= 300.;
        let (text, gap) = if tight { (11., 4.) } else { (12., 8.) };
        Self { names: width >= 110., device: !tight, size: width > 225., text, gap }
    }
}

fn label_span(x: f32, width: f32, pane: f32) -> (f32, f32) {
    let left = x.max(EDGE);
    (left, ((x + width).min(pane - EDGE) - left).max(0.))
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(action) = self.pending_action.take() {
            self.choose(action, window, cx);
        }
        if self.viewing_source {
            self.sync_source(window, cx);
        }
        let stage = if self.viewing_source { self.source_view() } else { self.stage(window, cx) };
        let root = div().flex_1().min_h_0().min_w_0().flex().flex_col().bg(CANVAS).track_focus(&self.focus).on_key_down(cx.listener(
            |this, e: &KeyDownEvent, window, cx| {
                let cmd = e.keystroke.modifiers.platform;
                match (e.keystroke.key.as_str(), cmd, e.keystroke.modifiers.shift) {
                    ("z", true, false) if this.focus.is_focused(window) => this.undo(cx),
                    ("z", true, true) if this.focus.is_focused(window) => this.redo(cx),
                    ("escape", false, _) if this.zoom_menu => this.close_zoom_menu(cx),
                    ("escape", false, _) if this.selected.is_some() => this.dismiss_pick(cx),
                    _ if this.canvas_key(e, window, cx) => {}
                    _ => return,
                }
                cx.stop_propagation();
            },
        ));
        self.canvas_keys(root, cx)
            .child(stage)
            .child(self.status(cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.release_keys();
                    window.focus(&this.focus, cx);
                }),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, _| this.release_keys()))
    }
}

impl Editor {
    fn source_view(&self) -> Div {
        // The source view brings its own 8 px above the first line, and its line numbers stand in the left margin.
        div()
            .flex_1()
            .min_h_0()
            .pr(px(24.))
            .pt(px(16.))
            .child(SourceView::new(&self.source).appearance(false).readonly(true).size_full().font_family(code_font()).text_size(px(13.)).line_height(px(20.8)))
    }

    /// A press outside the page takes the keys back from it, as GPUI's view doesn't on its own.
    pub(super) fn release_keys(&self) {
        if let Some(surface) = &self.surface {
            surface.give_keys();
        }
    }

    fn stage(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.show_page(cx);
        let now = Instant::now();
        let picked = self.selected.as_ref().map(|s| s.pick.bounds);
        if self.canvas.keep_clear(now, cx.reduce_motion(), self.bar_room() * window.zoom(), picked) {
            cx.defer_in(window, |e, window, cx| e.ensure_shot(window, cx));
        }
        if self.canvas.gliding(now) {
            window.request_animation_frame();
        }
        let label = self.canvas.shown(now).map(|(layout, _)| self.frame_label(&layout, window.zoom(), cx));
        let dots = self.canvas.dots.clone();
        let (this, shot) = (cx.entity(), self.stand_in.picture());
        let painted = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                dots.paint(bounds, dots_from(bounds.size), window);
                let zoom = window.zoom();
                let clear = Bounds::new(bounds.origin, size_above_tools(bounds));
                let own = window.unzoomed(clear);
                let area = Area { origin: (own.origin.x.into(), own.origin.y.into()), size: (own.size.width.into(), own.size.height.into()) };
                if this.read(cx).canvas.measured(area) {
                    // The label and the percentage were drawn for the last area.
                    window.request_animation_frame();
                    let this = this.clone();
                    window.defer(cx, move |window, cx| this.update(cx, |e, cx| e.ensure_shot(window, cx)));
                }
                let editor = this.read(cx);
                let Some((layout, settled)) = editor.canvas.shown(Instant::now()) else { return };
                // The page draws over anything of GPUI's, so it stops short of the edit bar.
                let seen = Bounds::new(clear.origin, size(clear.size.width, (clear.size.height - px(editor.bar_room())).max(px(0.))));
                let shown = window.unzoomed(seen).size;
                editor.place(&area, &layout.cut_to((shown.width.into(), shown.height.into())), settled);
                let frame = frame_bounds(bounds.origin, &layout, zoom);
                let dragging = editor.canvas.dragging();
                window.with_content_mask(Some(ContentMask { bounds: seen }), |window| paint_frame(frame, shot.clone(), window));
                if dragging {
                    Self::follow_drag(&this, window);
                }
            },
        )
        .absolute()
        .size_full();
        let margin = div().id("design-canvas").flex_1().min_h_0().relative().overflow_hidden().children(label);
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .bg(WELL)
            .child(painted)
            .child(div().size_full().flex().flex_col().child(self.canvas_pointer(margin, cx)).child(self.tools(cx)))
    }

    fn frame_label(&self, layout: &Layout, zoom: f32, cx: &mut Context<Self>) -> Div {
        let (x, y, width) = (layout.placement.origin.0 / zoom, layout.placement.origin.1 / zoom, layout.frame.0 / zoom);
        let (x, width) = label_span(x, width, self.canvas.pane_width() / zoom);
        let (viewport, fits) = (self.device().viewport(), Fits::at(width));
        let project = div()
            .id("design-project")
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(5.))
            .cursor_pointer()
            .hover(|s| s.text_color(TEXT))
            .tooltip(tip("Open this project's designs"))
            .child(icon("folder", 14., TEXT_3))
            .child(div().min_w_0().truncate().child(self.project.clone().unwrap_or_else(|| "Project unavailable".into())))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(EditorEvent::Project)));
        div()
            .absolute()
            .left(px(x))
            .top(px(y - LABEL_GAP - LABEL))
            .w(px(width))
            .h(px(LABEL))
            .flex()
            .items_center()
            .gap(px(fits.gap))
            .text_size(px(fits.text))
            .text_color(TEXT_2)
            .whitespace_nowrap()
            .children(fits.names.then_some(project))
            .children(fits.names.then(|| div().flex_none().text_color(TEXT_4).child("/")))
            .children(fits.names.then(|| div().flex_none().child("index.html")))
            .child(div().flex_1())
            .children(fits.device.then(|| div().flex_none().child(self.device().label())))
            .children(fits.size.then(|| div().flex_none().child(format!("{} × {}", viewport.width, viewport.height))))
    }
}

fn size_above_tools(stage: Bounds<Pixels>) -> Size<Pixels> {
    size(stage.size.width, (stage.size.height - px(TOOLS)).max(px(0.)))
}

fn frame_bounds(stage: Point<Pixels>, layout: &Layout, zoom: f32) -> Bounds<Pixels> {
    let ((x, y), (w, h)) = (layout.placement.origin, layout.frame);
    Bounds::new(stage + point(px(x / zoom), px(y / zoom)), size(px(w / zoom), px(h / zoom)))
}

fn paint_frame(frame: Bounds<Pixels>, shot: Option<Arc<RenderImage>>, window: &mut Window) {
    let round = Corners::all(px(web::design::FRAME_RADIUS / window.zoom()));
    window.paint_drop_shadows(frame, round, &[ui::ring(SEPARATOR_STRONG, 1.), ui::shadow(rgba(0x00000033), 8., 28.)]);
    window.paint_quad(fill(frame, white()).corner_radii(round));
    if let Some(shot) = shot {
        window.paint_image(frame, frame, round, shot, 0, false).ok();
    }
}

/// Where the dots start for the middle of the stage to be midway between four of them.
fn dots_from(stage: Size<Pixels>) -> (f32, f32) {
    let from = |side: Pixels| f32::from(side) / 2. - (ui::DOT_STEP + ui::DOT) / 2.;
    (from(stage.width), from(stage.height))
}

#[cfg(test)]
mod tests {
    use super::{Fits, label_span};

    #[test]
    fn a_narrowing_frame_drops_the_device_then_the_size_and_never_the_names() {
        assert_eq!(Fits::at(301.), Fits { names: true, device: true, size: true, text: 12., gap: 8. });
        assert_eq!(Fits::at(300.), Fits { names: true, device: false, size: true, text: 11., gap: 4. });
        assert_eq!(Fits::at(226.), Fits { names: true, device: false, size: true, text: 11., gap: 4. });
        assert_eq!(Fits::at(225.), Fits { names: true, device: false, size: false, text: 11., gap: 4. });
    }

    #[test]
    fn a_label_stands_over_the_part_of_the_frame_that_shows() {
        assert_eq!(label_span(26., 648., 700.), (26., 648.));
        assert_eq!(label_span(-300., 1300., 700.), (12., 676.));
        assert_eq!(label_span(500., 648., 700.), (500., 188.));
        assert_eq!(label_span(-600., 648., 700.).1, 36.);
        assert_eq!(label_span(690., 648., 700.).1, 0.);
    }

    #[test]
    fn a_label_with_no_room_for_the_file_s_name_says_nothing() {
        assert!(Fits::at(110.).names && !Fits::at(109.).names);
    }
}
