//! The Zoes mascot family: the mascot's body in one of twelve colours, with one of seven accessories, drawn in a mood.
//! It travels in a bot's `avatar` as `mascot:<acc>:<body>`; dev's `face:<eyes>:<tone>` reads as the nearest body.

use crate::bot_face::{Face, FaceTone};
use gpui_kit::*;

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
}

impl Acc {
    pub const ALL: [Acc; 7] = [Acc::None, Acc::Monocle, Acc::Glasses, Acc::Band, Acc::Sprout, Acc::Feather, Acc::Headphones];

    pub fn key(self) -> &'static str {
        match self {
            Acc::None => "none",
            Acc::Glasses => "glasses",
            Acc::Monocle => "monocle",
            Acc::Headphones => "headphones",
            Acc::Sprout => "sprout",
            Acc::Band => "band",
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
            Acc::Feather => "Feather",
        }
    }

    /// The antenna light each accessory comes with, as the design pairs them.
    pub fn light(self) -> u32 {
        match self {
            Acc::None => 0x8ee6cc,
            Acc::Monocle | Acc::Feather => 0xffc15e,
            Acc::Glasses => 0xb9a2ff,
            Acc::Band => 0xff8a7a,
            Acc::Sprout => 0x8fdc7a,
            Acc::Headphones => 0xff9ac1,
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
}

impl Body {
    pub const ALL: [Body; 12] =
        [Body::Ink, Body::Cream, Body::Clay, Body::Red, Body::Orange, Body::Amber, Body::Moss, Body::Teal, Body::Blue, Body::Violet, Body::Pink, Body::Slate];

    pub fn key(self) -> &'static str {
        match self {
            Body::Ink => "ink",
            Body::Cream => "cream",
            Body::Clay => "clay",
            Body::Red => "red",
            Body::Orange => "orange",
            Body::Amber => "amber",
            Body::Moss => "moss",
            Body::Teal => "teal",
            Body::Blue => "blue",
            Body::Violet => "violet",
            Body::Pink => "pink",
            Body::Slate => "slate",
        }
    }

    pub fn hex(self) -> u32 {
        match self {
            Body::Ink => 0x1a1a1e,
            Body::Cream => 0xebe5da,
            Body::Clay => 0x6b3d2c,
            Body::Red => 0xd6403f,
            Body::Orange => 0xe8661f,
            Body::Amber => 0xf2b13a,
            Body::Moss => 0x1f3a2e,
            Body::Teal => 0x138277,
            Body::Blue => 0x2f6bd8,
            Body::Violet => 0x7a52d9,
            Body::Pink => 0xdf3f8c,
            Body::Slate => 0x5b6170,
        }
    }

    /// A pale body takes dark eyes and a dark sheen.
    pub fn pale(self) -> bool {
        let h = self.hex();
        let (r, g, b) = ((h >> 16) & 0xff, (h >> 8) & 0xff, h & 0xff);
        0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32 > 165.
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
            let body = parts.next().and_then(|k| Body::ALL.into_iter().find(|b| b.key() == k)).unwrap_or_default();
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
    }
}

/// `look` in `mood`, `size` px square, cropped to the figure as the design's `tight` avatars are.
pub fn mascot(look: Look, size: f32, mood: Mood) -> Div {
    let k = size / 166.;
    let art = 200. * k;
    let (left, top) = (-20. * k, -8. * k);
    let layer = |name: &str, color: Hsla, (dx, dy): (f32, f32)| {
        svg().path(format!("icons/{name}.svg")).absolute().top(px(top + dy * k)).left(px(left + dx * k)).size(px(art)).text_color(color)
    };
    let pale = look.body.pale();
    let hex = |h: u32| Hsla::from(rgb(h));
    let body = look.body.tint();
    let (eye, sheen, rim, metal) = if pale {
        (hex(0x1a1a1e), Hsla::black().opacity(0.07), Hsla::black().opacity(0.18), hex(0x5b5650))
    } else {
        (hex(0xf4f2ee), Hsla::white().opacity(0.12), Hsla::white().opacity(0.16), hex(0xe8e3da))
    };
    let p = pose(mood);
    let light = hex(p.light.unwrap_or(look.acc.light()));
    let still = (0., 0.);
    let accs: Vec<Svg> = match look.acc {
        Acc::None => vec![],
        Acc::Glasses => vec![layer("mascot-acc-glasses", metal, still)],
        Acc::Monocle => vec![layer("mascot-acc-monocle", hex(0xe8c36a), still)],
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
        .child(layer("mascot-halo", light.opacity(p.halo), still))
        .child(layer("mascot-body", body, still))
        .child(layer("mascot-rim", rim, still))
        .child(layer("mascot-sheen", sheen, still))
        .child(layer("mascot-light", light.opacity(p.light_op), still))
        .child(layer(p.eyes, eye, p.look))
        .children(accs)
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
    use super::{Acc, Body, Look, hop_lift};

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
            for body in Body::ALL {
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
        assert_eq!(pale, [Body::Cream, Body::Amber]);
    }
}
