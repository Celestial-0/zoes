use crate::bots::colors::*;
use agents::delegations::Delegation;
use gpui_kit::*;
use std::time::Duration;

#[derive(Clone, Copy)]
pub(crate) enum PixelMark {
    Green,
    Cyan,
    Blue,
    Violet,
    Pink,
}

fn wave(t: f32, diagonal: usize) -> f32 {
    let phase = (t - diagonal as f32 * 0.1).rem_euclid(1.);
    let x = (phase * 2. - 1.).abs();
    0.2 + 0.8 * x * x * (3. - 2. * x)
}

impl PixelMark {
    fn grid(self, time: Option<f32>) -> Div {
        let (ink, mask) = match self {
            Self::Green => (GRID_GREEN, 0b111_111_111),
            Self::Cyan => (GRID_CYAN, 0b101_101_010),
            Self::Blue => (GRID_BLUE, 0b111_111_000),
            Self::Violet => (GRID_VIOLET, 0b111_111_101),
            Self::Pink => (GRID_PINK, 0b111_000_111),
        };
        div().size(px(14.)).flex_none().flex().flex_col().gap(px(1.75)).children((0..3).map(|row| {
            div().flex().gap(px(1.75)).children((0..3).map(|col| {
                let on = mask & (1 << (8 - 3 * row - col)) != 0;
                let alpha = time.map_or(if on { 1. } else { 0. }, |t| wave(t, row + col));
                div().size(px(3.5)).rounded(px(0.9)).bg(ink).opacity(alpha)
            }))
        }))
    }

    pub(crate) fn render(self, id: impl Into<ElementId>, live: bool, cx: &App) -> AnyElement {
        if !live || cx.reduce_motion() {
            return self.grid(None).into_any_element();
        }
        div()
            .flex_none()
            .with_animation(id, Animation::new(Duration::from_millis(1200)).repeat_synced().with_max_fps(25.), move |d, t| d.child(self.grid(Some(t))))
            .into_any_element()
    }
}

pub(crate) fn worker_mark(d: &Delegation, scope: &str, cx: &App) -> AnyElement {
    // Delegations identify tasks, not roles. The same worker keeps its mark across all views.
    let seed = d.task_id.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    let mark = [PixelMark::Violet, PixelMark::Green, PixelMark::Cyan, PixelMark::Pink, PixelMark::Blue][(seed % 5) as usize];
    mark.render(SharedString::from(format!("{scope}-grid-{}", d.task_id)), d.status != "queued" && !d.phase().settled(), cx)
}

#[cfg(test)]
mod tests {
    use super::wave;

    #[test]
    fn a_wave_takes_120ms_per_diagonal_and_loops_without_a_jump() {
        for i in 0..5 {
            let t = i as f32 * 0.1;
            assert!((wave(t, i) - 1.).abs() < 0.001);
            assert!((wave(t + 0.5, i) - 0.2).abs() < 0.001);
            assert!((wave(1., i) - wave(0., i)).abs() < 0.001);
        }
    }
}
