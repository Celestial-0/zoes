use gpui_kit::*;
use std::cell::RefCell;
use std::sync::Arc;
use theme::FILL_3;

/// The grid's spacing, and the side of the tile it is drawn from.
pub const DOT_STEP: f32 = 16.;
const TILE: f32 = 256.;
/// A dot's side.
pub const DOT: f32 = 1.5;

/// The dots behind a canvas, which keeps this to reuse the tile it was last drawn from.
#[derive(Default)]
pub struct DotGrid(RefCell<Option<(Rgba, f32, Arc<RenderImage>)>>);

impl DotGrid {
    /// Paints the grid over `b` with a dot's top left corner at `from`, moving with a canvas panned by as much.
    pub fn paint(&self, b: Bounds<Pixels>, from: (f32, f32), window: &mut Window) {
        let tile = self.tile(window);
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        let mut y = from.1.rem_euclid(TILE) - TILE;
        while y < h {
            let mut x = from.0.rem_euclid(TILE) - TILE;
            while x < w {
                let at = Bounds::new(point(b.origin.x + px(x.round()), b.origin.y + px(y.round())), size(px(TILE), px(TILE)));
                let _ = window.paint_image(b, at, Corners::default(), tile.clone(), 0, false);
                x += TILE;
            }
            y += TILE;
        }
    }

    fn tile(&self, window: &Window) -> Arc<RenderImage> {
        let (color, scale) = (Rgba::from(Hsla::from(FILL_3)), window.scale_factor());
        let mut kept = self.0.borrow_mut();
        match &*kept {
            Some((c, s, tile)) if *c == color && *s == scale => tile.clone(),
            _ => kept.insert((color, scale, tile(color, scale))).2.clone(),
        }
    }
}

/// A tile of the grid at `scale` device pixels a point. Drawn a few times a frame, where a quad per dot would cost
/// milliseconds.
fn tile(color: Rgba, scale: f32) -> Arc<RenderImage> {
    let side = (TILE * scale).round() as u32;
    let dot = (DOT * scale).round().max(1.) as u32;
    let bgra = image::Rgba([color.b, color.g, color.r, color.a].map(|c| (c * 255.).round() as u8));
    let mut buffer = image::RgbaImage::new(side, side);
    let n = (TILE / DOT_STEP) as u32;
    for (i, j) in (0..n).flat_map(|i| (0..n).map(move |j| (i, j))) {
        let (x, y) = ((i as f32 * DOT_STEP * scale) as u32, (j as f32 * DOT_STEP * scale) as u32);
        for (dx, dy) in (0..dot).flat_map(|dx| (0..dot).map(move |dy| (dx, dy))) {
            buffer.put_pixel(x + dx, y + dy, bgra);
        }
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
}
