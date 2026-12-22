use super::canvas::Area;
use super::header::tip;
use super::{Editor, EditorEvent};
use gpui_kit::component::input::Editor as SourceView;
use gpui_kit::*;
use std::cell::RefCell;
use std::sync::Arc;
use std::time::Instant;
use theme::*;
use web::design::{Device, Layout};

/// The height the tools stand in at the foot of the stage, which frames are fitted above.
const TOOLS: f32 = 62.;
/// The frame's label: its height, and how far above the frame it stands.
const LABEL: f32 = 18.;
const LABEL_GAP: f32 = 10.;
/// A label narrower than this drops the device's name.
const TIGHT: f32 = 300.;

/// The dot grid's spacing, and the side of the tile it is drawn from.
const DOT_STEP: f32 = 16.;
const TILE: f32 = 256.;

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
        let note = (self.source_shortened).then(|| {
            div()
                .flex_none()
                .px(px(12.))
                .py(px(6.))
                .text_size(px(12.))
                .text_color(TEXT_3)
                .border_b_1()
                .border_color(SEPARATOR)
                .child("Long data URIs are shortened here. This is a view only: Export writes the complete file.")
        });
        let unsupported = (!web::design::SUPPORTED).then(|| {
            div()
                .flex_none()
                .px(px(12.))
                .py(px(6.))
                .text_size(px(12.))
                .text_color(TEXT_3)
                .border_b_1()
                .border_color(SEPARATOR)
                .child("This build can't draw designs, so you see the source. Export gives you the file.")
        });
        div().flex_1().min_h_0().flex().flex_col().children(unsupported).children(note).child(
            div().flex_1().min_h_0().child(
                SourceView::new(&self.source).appearance(false).readonly(true).size_full().font_family(code_font()).text_size(px(13.)).line_height(px(22.)),
            ),
        )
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
        if self.canvas.gliding(now) {
            window.request_animation_frame();
        }
        let label = self.canvas.shown(now).map(|(layout, _)| self.frame_label(&layout, window.zoom(), cx));
        let dots = dot_tile(&self.canvas.dots, window);
        let (this, shot) = (cx.entity(), self.shot.clone());
        let painted = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                paint_dots(bounds, &dots, window);
                let zoom = window.zoom();
                let clear = Bounds::new(bounds.origin, size_above_tools(bounds));
                let own = window.unzoomed(clear);
                let area = Area { origin: (own.origin.x.into(), own.origin.y.into()), size: (own.size.width.into(), own.size.height.into()) };
                let editor = this.read(cx);
                if editor.canvas.measured(area) {
                    // The label and the percentage were drawn for the last area.
                    window.request_animation_frame();
                }
                let Some((layout, settled)) = editor.canvas.shown(Instant::now()) else { return };
                editor.place(&area, &layout, settled);
                let frame = frame_bounds(bounds.origin, &layout, zoom);
                let dragging = editor.canvas.dragging();
                window.with_content_mask(Some(ContentMask { bounds: clear }), |window| paint_frame(frame, shot.clone(), window));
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

    /// What stands above the frame, as wide as it is.
    fn frame_label(&self, layout: &Layout, zoom: f32, cx: &mut Context<Self>) -> Div {
        let (x, y, width) = (layout.placement.origin.0 / zoom, layout.placement.origin.1 / zoom, layout.frame.0 / zoom);
        let viewport = self.device().viewport();
        let project = div()
            .id("design-project")
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .hover(|s| s.text_color(TEXT))
            .tooltip(tip("Open the designs"))
            .child(icon("folder", 14., TEXT_3))
            .child(div().min_w_0().truncate().child(self.project.clone().unwrap_or_else(|| "Project unavailable".into())))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(EditorEvent::Library)));
        let device = match self.device() {
            Device::Desktop => "Desktop",
            Device::Tablet => "Tablet",
            Device::Phone => "Phone",
        };
        div()
            .absolute()
            .left(px(x))
            .top(px(y - LABEL_GAP - LABEL))
            .w(px(width))
            .h(px(LABEL))
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(12.))
            .text_color(TEXT_2)
            .whitespace_nowrap()
            .child(project)
            .child(div().flex_none().text_color(TEXT_4).child("/"))
            .child(div().flex_none().child("index.html"))
            .child(div().flex_1())
            .children((width >= TIGHT).then(|| div().flex_none().child(device)))
            .child(div().flex_none().child(format!("{} × {}", viewport.width, viewport.height)))
    }
}

fn size_above_tools(stage: Bounds<Pixels>) -> Size<Pixels> {
    size(stage.size.width, (stage.size.height - px(TOOLS)).max(px(0.)))
}

fn frame_bounds(stage: Point<Pixels>, layout: &Layout, zoom: f32) -> Bounds<Pixels> {
    let ((x, y), (w, h)) = (layout.placement.origin, layout.frame);
    Bounds::new(stage + point(px(x / zoom), px(y / zoom)), size(px(w / zoom), px(h / zoom)))
}

/// The page's edge and shadow, and its picture where the page itself isn't there to cover them.
fn paint_frame(frame: Bounds<Pixels>, shot: Option<Arc<RenderImage>>, window: &mut Window) {
    let round = Corners::all(px(web::design::FRAME_RADIUS / window.zoom()));
    window.paint_drop_shadows(frame, round, &[ui::ring(SEPARATOR_STRONG, 1.), ui::shadow(rgba(0x00000033), 8., 28.)]);
    window.paint_quad(fill(frame, white()).corner_radii(round));
    if let Some(shot) = shot {
        window.paint_image(frame, frame, round, shot, 0, false).ok();
    }
}

/// The last dot tile, with the colour and scale it was made for.
pub(super) type Dots = RefCell<Option<(Rgba, f32, Arc<RenderImage>)>>;

/// A tile of the dot grid. A stage takes a few a frame, where a quad for each dot would cost milliseconds.
fn dot_tile(kept: &Dots, window: &Window) -> Arc<RenderImage> {
    let (color, scale) = (Rgba::from(Hsla::from(FILL_3)), window.scale_factor());
    let mut kept = kept.borrow_mut();
    if let Some((_, _, tile)) = kept.as_ref().filter(|(c, s, _)| *c == color && *s == scale) {
        return tile.clone();
    }
    let side = (TILE * scale).round() as u32;
    let bgra = [color.b, color.g, color.r].map(|c| (c * 255.).round() as u8);
    let (middle, radius) = (DOT_STEP / 2., 0.9);
    let mut buffer = image::RgbaImage::new(side, side);
    for (x, y, pixel) in buffer.enumerate_pixels_mut() {
        let [dx, dy] = [x, y].map(|v| ((v as f32 + 0.5) / scale).rem_euclid(DOT_STEP) - middle);
        let inside = ((radius - dx.hypot(dy)) * scale + 0.5).clamp(0., 1.);
        *pixel = image::Rgba([bgra[0], bgra[1], bgra[2], (color.a * inside * 255.).round() as u8]);
    }
    let tile = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
    *kept = Some((color, scale, tile.clone()));
    tile
}

fn paint_dots(b: Bounds<Pixels>, tile: &Arc<RenderImage>, window: &mut Window) {
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    let [left, top] = [w, h].map(|side| ((side / 2.).round() % DOT_STEP) - DOT_STEP);
    let mut y = top;
    while y < h {
        let mut x = left;
        while x < w {
            let at = Bounds::new(b.origin + point(px(x), px(y)), size(px(TILE), px(TILE)));
            window.paint_image(b, at, Corners::default(), tile.clone(), 0, false).ok();
            x += TILE;
        }
        y += TILE;
    }
}
