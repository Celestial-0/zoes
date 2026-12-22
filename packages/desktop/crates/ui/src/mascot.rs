//! Bot avatars are stored as `mascot:<acc>:<body>`. Legacy faces and coat keys remain readable.
mod greeting;

use crate::bot_face::{Face, FaceTone};
use gpui_kit::*;
use greeting::{Motion, Preview};
use std::sync::{Arc, LazyLock, OnceLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Acc {
    #[default]
    None,
    Glasses,
    Monocle,
    Headphones,
    Sprout,
    Band,
    Feather,
    Crown,
    Bow,
    Shades,
    Cap,
    Star,
    Halo,
}

impl Acc {
    pub const ALL: [Acc; 13] = [
        Acc::Monocle,
        Acc::Glasses,
        Acc::Band,
        Acc::Sprout,
        Acc::Feather,
        Acc::None,
        Acc::Headphones,
        Acc::Crown,
        Acc::Bow,
        Acc::Shades,
        Acc::Cap,
        Acc::Star,
        Acc::Halo,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Acc::None => "none",
            Acc::Glasses => "glasses",
            Acc::Monocle => "monocle",
            Acc::Headphones => "headphones",
            Acc::Sprout => "sprout",
            Acc::Band => "band",
            Acc::Crown => "crown",
            Acc::Bow => "bow",
            Acc::Shades => "shades",
            Acc::Cap => "cap",
            Acc::Star => "star",
            Acc::Halo => "halo",
            Acc::Feather => "feather",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Acc::None => "None",
            Acc::Glasses => "Glasses",
            Acc::Monocle => "Monocle",
            Acc::Headphones => "Headphones",
            Acc::Sprout => "Sprout",
            Acc::Band => "Medic band",
            Acc::Crown => "Crown",
            Acc::Bow => "Bow",
            Acc::Shades => "Sunglasses",
            Acc::Cap => "Cap",
            Acc::Star => "Star",
            Acc::Halo => "Halo",
            Acc::Feather => "Feather",
        }
    }

    /// The antenna light each accessory comes with, as the design pairs them.
    pub fn light(self) -> u32 {
        match self {
            Acc::Headphones => 0x8ee6cc,
            Acc::Shades | Acc::Cap => 0x7cc4ff,
            Acc::None | Acc::Monocle | Acc::Crown | Acc::Star | Acc::Halo | Acc::Feather => 0xffc15e,
            Acc::Glasses => 0xb9a2ff,
            Acc::Band => 0xff8a7a,
            Acc::Sprout => 0x8fdc7a,
            Acc::Bow => 0xff9ac1,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Body {
    #[default]
    Ink,
    Cream,
    Clay,
    Red,
    Orange,
    Amber,
    Moss,
    Teal,
    Blue,
    Violet,
    Pink,
    Slate,
    Cocoa,
    Gold,
    Yellow,
    Green,
    Mint,
    Grey,
    Sky,
}

impl Body {
    pub const ALL: [Body; 12] = [
        Body::Cream,
        Body::Cocoa,
        Body::Red,
        Body::Orange,
        Body::Gold,
        Body::Yellow,
        Body::Green,
        Body::Mint,
        Body::Blue,
        Body::Violet,
        Body::Pink,
        Body::Grey,
    ];
    const LEGACY: [Body; 7] = [Body::Ink, Body::Clay, Body::Amber, Body::Moss, Body::Teal, Body::Slate, Body::Sky];

    pub fn key(self) -> &'static str {
        match self {
            Body::Mint => "mint",
            Body::Ink => "ink",
            Body::Violet => "violet",
            Body::Cream => "cream",
            Body::Moss => "moss",
            Body::Sky => "sky",
            Body::Cocoa => "cocoa",
            Body::Red => "red",
            Body::Gold => "gold",
            Body::Yellow => "yellow",
            Body::Green => "green",
            Body::Blue => "blue",
            Body::Pink => "pink",
            Body::Grey => "grey",
            Body::Orange => "orange",
            Body::Clay => "clay",
            Body::Amber => "amber",
            Body::Teal => "teal",
            Body::Slate => "slate",
        }
    }

    fn ramp(self) -> [u32; 5] {
        match self {
            Body::Mint | Body::Teal => [0x064b44, 0x13856a, 0x22bf91, 0x52eab1, 0xbeffde],
            Body::Ink => [0x070910, 0x151822, 0x30313c, 0x525562, 0x989baa],
            Body::Violet => [0x2c1462, 0x52349e, 0x8763df, 0xb196f7, 0xe0d7ff],
            Body::Cream => [0x755240, 0xb79c80, 0xe5d6bd, 0xfff2dc, 0xfffefa],
            Body::Moss => [0x08322d, 0x135741, 0x298761, 0x61c786, 0xbef7c7],
            Body::Sky => [0x0a1830, 0x1d3b67, 0x3265a7, 0x73a7e0, 0xc4e3ff],
            Body::Cocoa | Body::Clay => [0x482619, 0x784428, 0xa36c3a, 0xd69f69, 0xffe1b8],
            Body::Red => [0x68112e, 0xb6223b, 0xfa3045, 0xff8287, 0xffd4ca],
            Body::Gold | Body::Amber => [0x864211, 0xcf7508, 0xff9b11, 0xffcb62, 0xffefc0],
            Body::Yellow => [0x965c09, 0xdda600, 0xffd700, 0xffe869, 0xfffdd6],
            Body::Green => [0x044634, 0x087644, 0x13bc75, 0x5ee69d, 0xccfddb],
            Body::Blue => [0x092d79, 0x095ac9, 0x1c89fe, 0x77bbff, 0xd2f3ff],
            Body::Pink => [0x861243, 0xcb2068, 0xff3b98, 0xff89be, 0xffd0ed],
            Body::Grey | Body::Slate => [0x272731, 0x515158, 0x79797c, 0xadadaf, 0xededed],
            Body::Orange => [0x80221d, 0xbd411b, 0xfa762b, 0xffad51, 0xffe6a6],
        }
    }

    pub fn hex(self) -> u32 {
        self.ramp()[2]
    }

    pub fn pale(self) -> bool {
        self == Body::Cream
    }

    fn wool(self) -> Arc<RenderImage> {
        static MASK: LazyLock<image::RgbaImage> = LazyLock::new(|| {
            image::load_from_memory_with_format(include_bytes!("wool.webp"), image::ImageFormat::WebP)
                .expect("bundled wool texture")
                .resize_exact(360, 300, image::imageops::FilterType::Triangle)
                .into_rgba8()
        });
        static COATS: [OnceLock<Arc<RenderImage>>; Body::ALL.len() + Body::LEGACY.len()] = [const { OnceLock::new() }; Body::ALL.len() + Body::LEGACY.len()];
        COATS[self as usize]
            .get_or_init(|| {
                let ramp = self.ramp();
                let palette: [[u8; 3]; 256] = std::array::from_fn(|i| {
                    let x = i * 4;
                    let j = (x / 255).min(3);
                    let t = x - j * 255;
                    // GPUI expects BGRA. The design uses a five-stop sRGB transfer table.
                    [0, 8, 16].map(|shift| {
                        let channel = |v: u32| ((v >> shift) & 255u32) as usize;
                        ((channel(ramp[j]) * (255 - t) + channel(ramp[j + 1]) * t) / 255) as u8
                    })
                });
                let mut pixels = MASK.clone();
                for pixel in pixels.pixels_mut() {
                    let colour = palette[pixel[0] as usize];
                    pixel.0[..3].copy_from_slice(&colour);
                }
                Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
            })
            .clone()
    }

    /// The tint a bot's own chat bubbles and highlights take.
    pub fn tint(self) -> Hsla {
        Hsla::from(rgb(self.hex()))
    }

    fn of_tone(tone: FaceTone) -> Body {
        match tone {
            FaceTone::Graphite => Body::Ink,
            FaceTone::Sage => Body::Moss,
            FaceTone::Clay => Body::Clay,
            FaceTone::Plum => Body::Violet,
            FaceTone::Slate => Body::Slate,
            FaceTone::Ochre => Body::Amber,
            FaceTone::Rose => Body::Pink,
            FaceTone::Teal => Body::Teal,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub acc: Acc,
    pub body: Body,
}

impl Look {
    pub fn encode(self) -> String {
        format!("mascot:{}:{}", self.acc.key(), self.body.key())
    }

    /// `mascot:<acc>:<body>`, a part it doesn't know read as the default; `face:…` as its tone's body; anything else
    /// (an emoji, nothing) as the default look.
    pub fn decode(avatar: &str) -> Look {
        if let Some(rest) = avatar.strip_prefix("mascot:") {
            let mut parts = rest.split(':');
            let acc = parts.next().and_then(|k| Acc::ALL.into_iter().find(|a| a.key() == k)).unwrap_or_default();
            let body = parts.next().and_then(|k| Body::ALL.into_iter().chain(Body::LEGACY).find(|b| b.key() == k)).unwrap_or_default();
            return Look { acc, body };
        }
        if avatar.starts_with("face:") {
            return Look { acc: Acc::None, body: Body::of_tone(Face::decode(avatar).tone) };
        }
        Look::default()
    }
}

/// What the mascot is doing: its eyes, where it looks and its antenna light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mood {
    #[default]
    Idle,
    Thinking,
    /// It needs you: the light turns amber and it looks your way.
    Pointing,
    Oops,
    Asleep,
    Happy,
    /// It watches work below it: eyes down, glancing side to side, standing still.
    Watching,
}

const AMBER: u32 = 0xffb224;
const RED: u32 = 0xff6b6b;

struct Pose {
    eyes: &'static str,
    look: (f32, f32),
    light: Option<u32>,
    light_op: f32,
    halo: f32,
}

fn pose(mood: Mood) -> Pose {
    let p = |eyes, look, light, light_op, halo| Pose { eyes, look, light, light_op, halo };
    match mood {
        Mood::Idle => p("mascot-eyes", (5., 1.), None, 1., 0.36),
        Mood::Thinking => p("mascot-eyes", (-4., -5.), None, 1., 0.42),
        Mood::Pointing => p("mascot-eyes", (7., 0.), Some(AMBER), 1., 0.5),
        Mood::Oops => p("mascot-eyes-squint", (2., 6.), Some(RED), 1., 0.4),
        Mood::Asleep => p("mascot-eyes-closed", (0., 0.), None, 0.22, 0.),
        Mood::Happy => p("mascot-eyes-happy", (0., 0.), None, 1., 0.5),
        Mood::Watching => p("mascot-eyes", (glance(0.), 7.), None, 1., 0.4),
    }
}

/// `look` in `mood`, `size` px square, cropped to the figure as the design's `tight` avatars are.
pub fn mascot(look: Look, size: f32, mood: Mood) -> Div {
    draw(look, size, mood, 0., Motion::sample(None, None))
}

pub fn working(id: impl Into<ElementId>, look: Look, size: f32) -> impl IntoElement {
    let cycle = Animation::new(std::time::Duration::from_millis(1800)).repeat_synced().with_max_fps(24.);
    div().size(px(size)).with_animation(id, cycle, move |d, t| {
        let (sin, cos) = (std::f32::consts::TAU * t).sin_cos();
        let motion = Motion { angle: 7_f32.to_radians() * sin, lift: 5. * cos, ..Motion::sample(None, None) };
        d.child(draw(look, size, Mood::Thinking, t, motion))
    })
}

pub fn preview(id: impl Into<ElementId>, look: Look, size: f32, mood: Mood, still: bool) -> AnyElement {
    if still {
        return mascot(look, size, mood).into_any_element();
    }
    let id = id.into();
    let key = SharedString::from(format!("{id:?}:{look:?}:{size}:{mood:?}"));
    div().id(id).size(px(size)).flex_none().child(crate::own_view(key, move || Preview { look, size, mood }.into_any_element())).into_any_element()
}

fn draw(look: Look, size: f32, mood: Mood, t: f32, motion: Motion) -> Div {
    let k = size / 166.;
    let wave = if motion.hello.is_some() { 0. } else { (std::f32::consts::TAU * t).sin() };
    let art = 200. * k;
    let bob = if mood == Mood::Watching { 0. } else { wave };
    let (left, top) = (-20. * k, (-8. - 1.6 * bob) * k);
    let sway =
        motion.hello.map_or(0., |t| 4. * (t * std::f32::consts::TAU / 1.8).sin()).to_radians() - motion.angle * 1.4 + ((1. - motion.sy) * 44.).to_radians();
    let antenna = |x: f32, y: f32| {
        let (sin, cos) = sway.sin_cos();
        motion.place(110. + (x - 110.) * cos - (y - 48.) * sin, 48. + (x - 110.) * sin + (y - 48.) * cos)
    };
    let layer = |name: &str, color: Hsla, (dx, dy): (f32, f32)| {
        let (x, y, angle) = if matches!(name, "mascot-antenna" | "mascot-light" | "mascot-shine") {
            let (x, y) = antenna(100., 100.);
            (x, y, motion.angle + sway)
        } else {
            let (x, y) = motion.place(100. + dx, 100. + dy);
            (x, y, motion.angle)
        };
        let transform = Transformation::rotate(radians(angle))
            .with_scaling(gpui_kit::size(motion.sx, motion.sy))
            .with_translation(point(px((x - 100.) * k), px((y - 100.) * k)));
        svg().path(format!("icons/{name}.svg")).absolute().top(px(top)).left(px(left)).size(px(art)).text_color(color).with_transformation(transform)
    };
    let pale = look.body.pale();
    let hex = |h: u32| Hsla::from(rgb(h));
    let body = look.body.tint();
    let (eye, metal) = if pale { (hex(0x352f37), hex(0x5b5650)) } else { (hex(0xf7eedb), hex(0xe8e3da)) };
    let mut p = pose(mood);
    if let Some(t) = motion.hello {
        p = pose(Mood::Idle);
        p.look = (4., 1.);
        p.halo = 0.42;
        if t > 0.12 && t < 1.55 {
            p.eyes = "mascot-eyes-happy";
        }
    } else if mood == Mood::Idle {
        p.look.0 -= 9. * ((t - 0.5).min(0.85 - t) * 18.).clamp(0., 1.);
        if (0.83..0.86).contains(&t) {
            p.eyes = "mascot-eyes-closed";
        }
    } else if mood == Mood::Watching {
        p.look.0 = glance(t);
        if (WATCH_BLINK..WATCH_BLINK + 0.15 / WATCH.as_secs_f32()).contains(&t) {
            p.eyes = "mascot-eyes-closed";
        }
    }
    let light = hex(p.light.unwrap_or(look.acc.light()));
    let still = (0., 0.);
    let (bulb_x, bulb_y) = antenna(131., 19.);
    let (cx, cy) = motion.place(102., 107.);
    let wool = img(look.body.wool())
        .absolute()
        .object_fit(ObjectFit::Fill)
        .left(px(left + (cx - 90. * motion.sx) * k))
        .top(px(top + (cy - 75. * motion.sy) * k))
        .w(px(180. * motion.sx * k))
        .h(px(150. * motion.sy * k));
    let sparks = [(40., 52.), (168., 60.), (150., 6.)].into_iter().enumerate().filter_map(|(i, (x, y))| {
        let u = (motion.hello? - 0.3 - i as f32 * 0.08) / 0.6;
        if !(0. ..1.).contains(&u) {
            return None;
        }
        let scale = (std::f32::consts::PI * u).sin() * (1.1 - i as f32 * 0.15);
        Some(
            svg()
                .path("icons/mascot-spark.svg")
                .absolute()
                .left(px(left + (x - 7.) * k))
                .top(px(top + (y - 7.) * k))
                .size(px(14. * k))
                .text_color(light)
                .with_transformation(Transformation::scale(gpui_kit::size(scale, scale))),
        )
    });
    let accs: Vec<Svg> = match look.acc {
        Acc::None => vec![],
        Acc::Crown => vec![layer("mascot-acc-crown", hex(0xffc557), still)],
        Acc::Bow => vec![layer("mascot-acc-bow", hex(0xff6495), still), layer("mascot-acc-bow-detail", hex(0xffb4d2), still)],
        Acc::Shades => vec![layer("mascot-acc-shades", hex(0x20212a), p.look), layer("mascot-acc-shades-detail", Hsla::white(), p.look)],
        Acc::Cap => vec![layer("mascot-acc-cap", hex(0x6398ff), still), layer("mascot-acc-cap-detail", hex(0x3969ca), still)],
        Acc::Star => vec![layer("mascot-acc-star", hex(0xffd548), still)],
        Acc::Halo => vec![layer("mascot-acc-halo", hex(0xffde78), still)],
        Acc::Glasses => vec![layer("mascot-acc-glasses", metal, p.look)],
        Acc::Monocle => vec![layer("mascot-acc-monocle", hex(0xe8c36a), p.look)],
        Acc::Headphones => vec![
            layer("mascot-acc-headphones", metal, still),
            layer("mascot-acc-headphones-cups", light, still),
            layer("mascot-acc-headphones-rim", Hsla::black().opacity(0.25), still),
        ],
        Acc::Sprout => vec![layer("mascot-acc-sprout", hex(0x7bd88f), still), layer("mascot-acc-sprout-leaf", hex(0x5fbf6f), still)],
        Acc::Band => vec![layer("mascot-acc-band", hex(0xf4f2ee), still), layer("mascot-acc-band-cross", hex(RED), still)],
        Acc::Feather => vec![layer("mascot-acc-feather", hex(0xf4f2ee), still), layer("mascot-acc-feather-lines", hex(0xc9c2b4), still)],
    };
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(
            div()
                .absolute()
                .top(px(top + (bulb_y - 18.) * k))
                .left(px(left + (bulb_x - 18.) * k))
                .size(px(36. * k))
                .rounded_full()
                // gpui grows a spread shadow without growing its corner radius, which squares the glow off.
                .shadow(vec![crate::shadow(light.opacity(p.halo * (1. + wave * 0.2)), 0., 16. * k)]),
        )
        .child(layer("mascot-antenna", body, still))
        .child(layer("mascot-light", light.opacity(p.light_op), still))
        .child(layer("mascot-shine", Hsla::white().opacity(p.light_op * 0.65), still))
        .child(wool)
        .child(layer(p.eyes, Hsla::black().opacity(0.38), (p.look.0, p.look.1 + 3.)))
        .child(layer(p.eyes, eye, p.look))
        .children(accs)
        .children(sparks)
}

const WATCH: std::time::Duration = std::time::Duration::from_millis(3600);
/// Where in a watch the eyes blink.
const WATCH_BLINK: f32 = 2.4 / 3.6;

/// Where the eyes look across, in the artwork's units, `t` through a watch: left, a quick glance right, back.
fn glance(t: f32) -> f32 {
    let s = t * WATCH.as_secs_f32();
    let ease = |u: f32| 0.5 - 0.5 * (std::f32::consts::PI * u).cos();
    match s {
        s if s < 1.4 => -4.,
        s if s < 1.64 => -4. + 7. * ease((s - 1.4) / 0.24),
        s if s < 3.36 => 3.,
        s => 3. - 7. * ease(((s - 3.36) / 0.24).min(1.)),
    }
}

/// `look` watching work below it, `size` px square: it stands still, glances and blinks; drawn once when `still`.
pub fn watching(id: impl Into<ElementId>, look: Look, size: f32, still: bool) -> AnyElement {
    if still {
        return mascot(look, size, Mood::Watching).into_any_element();
    }
    let id = id.into();
    let key = SharedString::from(format!("{id:?}:{look:?}:{size}:watching"));
    let content = move || {
        let watch = Animation::new(WATCH).repeat().with_max_fps(24.);
        div()
            .size(px(size))
            .with_animation("mascot-watch", watch, move |d, t| d.child(draw(look, size, Mood::Watching, t, Motion::sample(None, None))))
            .into_any_element()
    };
    div().id(id).size(px(size)).flex_none().child(crate::own_view(key, content)).into_any_element()
}

/// How long one mascot's hop takes.
const HOP: std::time::Duration = std::time::Duration::from_millis(900);

/// How high above its place a mascot is `t` through a hop that starts at `start` and lasts `length`, both as fractions
/// of the whole animation; 0 before and after it.
fn hop_lift(t: f32, start: f32, length: f32) -> f32 {
    let p = (t - start) / length;
    if !(0. ..=1.).contains(&p) { 0. } else { (p * std::f32::consts::PI).sin() }
}

/// `look` hopping once, as the `index`th of `count` that hop in turn, `height` px high; still when `still`.
pub fn hopping(id: impl Into<ElementId>, look: Look, size: f32, index: usize, count: usize, height: f32, still: bool) -> AnyElement {
    let figure = div().child(mascot(look, size, Mood::Happy));
    if still {
        return figure.into_any_element();
    }
    let gap = 0.12;
    let total = HOP.as_secs_f32() + gap * count.saturating_sub(1) as f32;
    let (start, length) = (gap * index as f32 / total, HOP.as_secs_f32() / total);
    figure
        .with_animation(id, Animation::new(std::time::Duration::from_secs_f32(total)), move |d, t| d.mt(px(-height * hop_lift(t, start, length))))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Acc, Body, Look, glance, hop_lift};

    #[test]
    fn a_watch_looks_left_glances_right_and_comes_back() {
        assert_eq!((glance(0.), glance(0.3), glance(0.6), glance(1.)), (-4., -4., 3., -4.));
        assert!(glance(0.42) > -4. && glance(0.42) < 3.);
    }

    #[test]
    fn a_hop_rises_then_lands_in_its_own_turn() {
        assert_eq!(hop_lift(0.1, 0.2, 0.5), 0.);
        assert!((hop_lift(0.45, 0.2, 0.5) - 1.).abs() < 1e-5, "highest halfway through");
        assert!(hop_lift(0.7, 0.2, 0.5).abs() < 1e-5);
        assert_eq!(hop_lift(0.9, 0.2, 0.5), 0.);
    }

    #[test]
    fn a_look_reads_back_what_it_wrote() {
        for acc in Acc::ALL {
            for body in Body::ALL.into_iter().chain(Body::LEGACY) {
                let look = Look { acc, body };
                assert_eq!(Look::decode(&look.encode()), look);
            }
        }
        assert_eq!(Look { acc: Acc::Monocle, body: Body::Moss }.encode(), "mascot:monocle:moss");
    }

    #[test]
    fn a_dev_face_reads_as_its_tones_body_and_anything_else_as_the_default() {
        assert_eq!(Look::decode("face:wink:teal"), Look { acc: Acc::None, body: Body::Teal });
        assert_eq!(Look::decode("face:round:plum").body, Body::Violet);
        assert_eq!(Look::decode("🔎"), Look::default());
        assert_eq!(Look::decode("mascot:cape:neon"), Look::default());
        assert_eq!(Look::decode("mascot:sprout"), Look { acc: Acc::Sprout, body: Body::Ink });
    }

    #[test]
    fn only_pale_bodies_take_dark_eyes() {
        let pale: Vec<Body> = Body::ALL.into_iter().filter(|b| b.pale()).collect();
        assert_eq!(pale, [Body::Cream]);
    }
}
