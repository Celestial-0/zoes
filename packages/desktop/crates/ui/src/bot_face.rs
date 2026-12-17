use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Eyes {
    #[default]
    Mascot,
    Happy,
    Sleepy,
    Dots,
    Wide,
    Wink,
    Squint,
    Round,
}

impl Eyes {
    pub const ALL: [Eyes; 8] = [Eyes::Mascot, Eyes::Happy, Eyes::Sleepy, Eyes::Dots, Eyes::Wide, Eyes::Wink, Eyes::Squint, Eyes::Round];

    pub fn label(self) -> &'static str {
        match self {
            Eyes::Mascot => "Mascot",
            Eyes::Happy => "Happy",
            Eyes::Sleepy => "Sleepy",
            Eyes::Dots => "Dots",
            Eyes::Wide => "Wide",
            Eyes::Wink => "Wink",
            Eyes::Squint => "Squint",
            Eyes::Round => "Round",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Eyes::Mascot => "mascot",
            Eyes::Happy => "happy",
            Eyes::Sleepy => "sleepy",
            Eyes::Dots => "dots",
            Eyes::Wide => "wide",
            Eyes::Wink => "wink",
            Eyes::Squint => "squint",
            Eyes::Round => "round",
        }
    }

    fn svg(self) -> String {
        match self {
            Eyes::Mascot => "icons/mascot-eyes.svg".into(),
            Eyes::Happy => "icons/mascot-eyes-happy.svg".into(),
            e => format!("icons/bot-eyes-{}.svg", e.key()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FaceTone {
    #[default]
    Graphite,
    Sage,
    Clay,
    Plum,
    Slate,
    Ochre,
    Rose,
    Teal,
}

impl FaceTone {
    pub const ALL: [FaceTone; 8] =
        [FaceTone::Graphite, FaceTone::Sage, FaceTone::Clay, FaceTone::Plum, FaceTone::Slate, FaceTone::Ochre, FaceTone::Rose, FaceTone::Teal];

    pub fn label(self) -> &'static str {
        match self {
            FaceTone::Graphite => "Graphite",
            FaceTone::Sage => "Sage",
            FaceTone::Clay => "Clay",
            FaceTone::Plum => "Plum",
            FaceTone::Slate => "Slate",
            FaceTone::Ochre => "Ochre",
            FaceTone::Rose => "Rose",
            FaceTone::Teal => "Teal",
        }
    }

    pub fn hex(self) -> u32 {
        match self {
            FaceTone::Graphite => 0x6c6c6c,
            FaceTone::Sage => 0x59725d,
            FaceTone::Clay => 0x896353,
            FaceTone::Plum => 0x7f637c,
            FaceTone::Slate => 0x586d89,
            FaceTone::Ochre => 0x7d6948,
            FaceTone::Rose => 0x886267,
            FaceTone::Teal => 0x4a7275,
        }
    }
}

/// A bot's face: the mascot's body in one of eight tones with one of eight eyes. It travels in the bot's `avatar`
/// string as `face:<eyes>:<tone>`; anything else (an old emoji, nothing) reads as the default face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Face {
    pub eyes: Eyes,
    pub tone: FaceTone,
}

impl Face {
    pub fn encode(self) -> String {
        format!("face:{}:{}", self.eyes.key(), self.tone.label().to_lowercase())
    }

    pub fn decode(avatar: &str) -> Face {
        let mut parts = avatar.strip_prefix("face:").unwrap_or_default().split(':');
        let eyes = parts.next().and_then(|k| Eyes::ALL.into_iter().find(|e| e.key() == k)).unwrap_or_default();
        let tone = parts.next().and_then(|k| FaceTone::ALL.into_iter().find(|t| t.label().eq_ignore_ascii_case(k))).unwrap_or_default();
        Face { eyes, tone }
    }
}

/// What the antenna light says: off while idle or quiet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Light {
    #[default]
    Off,
    Waiting,
    Working,
    Failed,
}

const EYES: u32 = 0xf7f6f2;

/// `face` `size` px square. The SVGs share the mascot's 200-unit box; the body is cropped to 176 units, as the design
/// draws it, so the art fills the square.
pub fn bot_face(face: Face, size: f32, light: Light, dim: bool) -> Div {
    let k = size / 176.;
    let art = 200. * k;
    let layer = |path: String, color: Hsla| svg().path(path).absolute().top_0().left(px(-14. * k)).size(px(art)).text_color(color);
    let tone = Hsla::from(rgb(face.tone.hex()));
    let lamp = match light {
        Light::Off => tone.blend(Hsla::black().opacity(0.32)),
        Light::Waiting => WAITING.into(),
        Light::Working => WORKING.into(),
        Light::Failed => FAILED.into(),
    };
    let glow = (light != Light::Off).then(|| crate::shadow(lamp.opacity(0.6), 0., 10. * k));
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .when(dim, |d| d.opacity(0.55))
        .child(layer("icons/mascot-body.svg".into(), tone))
        .child(layer(face.eyes.svg(), rgb(EYES).into()))
        .child(div().absolute().left(px(110.5 * k)).top(px(12.5 * k)).size(px(13. * k)).rounded_full().bg(lamp).shadow(glow.into_iter().collect()))
}

#[cfg(test)]
mod tests {
    use super::{Eyes, Face, FaceTone};

    #[test]
    fn a_face_reads_back_what_it_wrote() {
        for eyes in Eyes::ALL {
            for tone in FaceTone::ALL {
                let face = Face { eyes, tone };
                assert_eq!(Face::decode(&face.encode()), face);
            }
        }
        assert_eq!(Face { eyes: Eyes::Round, tone: FaceTone::Teal }.encode(), "face:round:teal");
    }

    #[test]
    fn an_emoji_or_empty_avatar_is_the_default_face() {
        assert_eq!(Face::decode("🔎"), Face::default());
        assert_eq!(Face::decode(""), Face { eyes: Eyes::Mascot, tone: FaceTone::Graphite });
        assert_eq!(Face::decode("face:wink:mauve"), Face { eyes: Eyes::Wink, tone: FaceTone::Graphite });
    }
}
