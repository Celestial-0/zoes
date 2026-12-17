use super::{Look, Mood, draw};
use gpui_kit::*;
use std::time::{Duration, Instant};

#[derive(IntoElement)]
pub(super) struct Preview {
    pub look: Look,
    pub size: f32,
    pub mood: Mood,
}

#[derive(Default, Clone, Copy)]
struct Gesture {
    press: Option<Instant>,
    hello: Option<Instant>,
}

impl RenderOnce for Preview {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_state(cx, |_, _| Gesture::default());
        let gesture = *state.read(cx);
        let press = state.clone();
        let now = Instant::now();
        let since = |start: Option<Instant>| start.map(|start| now.duration_since(start).as_secs_f32());
        let poke = since(gesture.press).filter(|s| *s < 0.44);
        let hello = since(gesture.hello).filter(|s| *s < 1.8);
        let animation = Animation::new(Duration::from_millis(3600)).repeat();
        let animation = if poke.is_some() || hello.is_some() { animation } else { animation.with_max_fps(24.) };
        div()
            .id("mascot-touch")
            .size(px(self.size))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                press.update(cx, |g, cx| {
                    g.press = Some(Instant::now());
                    cx.notify();
                })
            })
            .on_click(move |_, _, cx| {
                state.update(cx, |g, cx| {
                    g.hello = Some(Instant::now());
                    cx.notify();
                })
            })
            .with_animation("mascot-motion", animation, move |d, t| d.child(draw(self.look, self.size, self.mood, t, Motion::sample(poke, hello))))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Motion {
    pub sx: f32,
    pub sy: f32,
    pub angle: f32,
    pub lift: f32,
    pub hello: Option<f32>,
}

type Keyframe = (f32, f32, fn(f32) -> f32);

fn keys(t: f32, start: f32, frames: &[Keyframe]) -> f32 {
    let (mut at, mut from) = (0., start);
    for &(end, to, ease) in frames {
        if t <= end {
            return from + (to - from) * ease((t - at) / (end - at));
        }
        (at, from) = (end, to);
    }
    from
}

fn out(t: f32) -> f32 {
    1. - (1. - t).powi(2)
}
fn smooth(t: f32) -> f32 {
    0.5 - 0.5 * (std::f32::consts::PI * t).cos()
}

impl Motion {
    pub fn sample(poke: Option<f32>, hello: Option<f32>) -> Self {
        let p = poke.map_or(1., |t| keys(t, 1., &[(0.07, 0.86, out), (0.2, 1.07, out), (0.32, 0.97, smooth), (0.44, 1., smooth)]));
        let t = hello.unwrap_or_default();
        let y = keys(t, 1., &[(0.12, 0.92, out), (0.28, 1.06, out), (0.45, 0.99, smooth), (0.6, 1., smooth)]);
        let lift = keys(t, 0., &[(0.12, 0., smooth), (0.28, 9., out), (0.46, 0., |t| t * t)]);
        let tilt = keys(t, 0., &[(0.3, -4., out), (0.55, 4., smooth), (0.8, -3., smooth), (1.05, 3., smooth), (1.3, -1.5, smooth), (1.55, 0., smooth)]);
        Self { sx: (2. - y) * (2. - p), sy: y * p, angle: tilt.to_radians(), lift, hello }
    }

    // Rotate about the feet in the artwork's 200 × 200 coordinate system.
    pub fn place(self, x: f32, y: f32) -> (f32, f32) {
        let (s, c) = self.angle.sin_cos();
        let (dx, dy) = ((x - 104.) * self.sx, (y - 168.) * self.sy);
        (104. + c * dx - s * dy, 168. + s * dx + c * dy - self.lift)
    }
}

#[cfg(test)]
mod tests {
    use super::Motion;

    #[test]
    fn pressing_squashes_the_body_without_lifting_the_feet() {
        let press = Motion::sample(Some(0.07), None);
        assert_eq!(press.place(104., 168.), (104., 168.));
        assert!(press.sy < 1. && press.sx > 1.);
        assert!(Motion::sample(Some(0.2), None).sy > 1.);
    }

    #[test]
    fn a_quick_click_combines_the_rebound_and_hop_then_settles() {
        let hop = Motion::sample(Some(0.2), Some(0.16));
        assert!(hop.lift > 0. && hop.sy > Motion::sample(None, Some(0.16)).sy);
        assert_eq!(Motion::sample(None, Some(0.28)).place(104., 168.), (104., 159.));
        assert_eq!(Motion::sample(Some(0.44), Some(1.55)).place(131., 19.), (131., 19.));
    }
}
