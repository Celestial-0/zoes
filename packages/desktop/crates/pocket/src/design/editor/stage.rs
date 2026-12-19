use super::Editor;
use gpui_kit::component::input::Editor as SourceView;
use gpui_kit::*;
use theme::*;

const DOT_GAP: f32 = 20.;

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(action) = self.pending_action.take() {
            self.choose(action, window, cx);
        }
        let width: f32 = window.viewport_size().width.into();
        let stage = if self.viewing_source { self.source_view() } else { self.stage(cx) };
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(CANVAS)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                let cmd = e.keystroke.modifiers.platform;
                match (e.keystroke.key.as_str(), cmd, e.keystroke.modifiers.shift) {
                    ("z", true, false) if this.focus.is_focused(window) => this.undo(cx),
                    ("z", true, true) if this.focus.is_focused(window) => this.redo(cx),
                    ("escape", false, _) if this.selected.is_some() => this.dismiss_pick(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(self.header(width, cx))
            .child(stage)
            .children(self.edit_bar(cx))
            .child(self.tools(cx))
            .child(self.status(cx))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)))
            .on_mouse_down_out(cx.listener(|_, _, _, _| {}))
            .on_children_prepainted(|_, _, _| {})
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

    /// The dotted stage the page sits on, under the project and file label, the device and its size.
    fn stage(&mut self, cx: &mut Context<Self>) -> Div {
        self.show_page(cx);
        let viewport = self.device().viewport();
        let label = div()
            .h(px(28.))
            .flex_none()
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .text_color(TEXT_3)
            .child(div().min_w_0().truncate().child(self.project.clone().unwrap_or_else(|| "Project unavailable".into())))
            .child("/")
            .child("index.html")
            .child(div().flex_1())
            .child(format!("{:?} · {} × {}", self.device(), viewport.width, viewport.height));
        let this = cx.entity();
        let shot = self.shot.clone();
        let canvas = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                paint_dots(bounds, window);
                let rect = window.unzoomed(bounds);
                let rect = web::Rect { x: rect.origin.x.into(), y: rect.origin.y.into(), width: rect.size.width.into(), height: rect.size.height.into() };
                this.read(cx).place(rect);
                if let Some(shot) = shot.clone() {
                    let at = fitted(bounds, &shot);
                    window.paint_image(at, at, Corners::all(px(4.)), shot, 0, false).ok();
                }
            },
        )
        .absolute()
        .size_full();
        div().flex_1().min_h_0().flex().flex_col().child(label).child(div().flex_1().min_h_0().relative().child(canvas))
    }
}

fn fitted(area: Bounds<Pixels>, image: &RenderImage) -> Bounds<Pixels> {
    let dims = image.size(0);
    let (w, h) = (dims.width.0 as f32, dims.height.0 as f32);
    let k = (f32::from(area.size.width) / w).min(f32::from(area.size.height) / h).min(1.);
    let (fw, fh) = (w * k, h * k);
    Bounds::new(point(area.origin.x + (area.size.width - px(fw)) / 2., area.origin.y + (area.size.height - px(fh)) / 2.), size(px(fw), px(fh)))
}

fn paint_dots(bounds: Bounds<Pixels>, window: &mut Window) {
    let dot = hsla(0., 0., 0.5, 0.22);
    let (w, h): (f32, f32) = (bounds.size.width.into(), bounds.size.height.into());
    let mut y = DOT_GAP / 2.;
    while y < h {
        let mut x = DOT_GAP / 2.;
        while x < w {
            window.paint_quad(fill(Bounds::new(bounds.origin + point(px(x), px(y)), size(px(1.5), px(1.5))), dot).corner_radii(px(1.)));
            x += DOT_GAP;
        }
        y += DOT_GAP;
    }
}
