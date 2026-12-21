//! What the user pins on a device's frozen screen for an agent to fix. pocketd keeps the notes; the agent closes them.

use crate::api::{self, Element, Info, Rect};
use crate::events::{Events, KEPT_ALIVE};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::{ImageFormat, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Open,
    Fixed,
    /// The agent needs the user's word to go on.
    Asks,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Note {
    pub n: u32,
    /// The device's steady name.
    pub device: String,
    pub text: String,
    pub on: Target,
    pub state: State,
    /// What the agent said as it closed the note, and the chat it is in.
    pub reply: String,
    pub by: String,
}

/// What a note is on, and where it was.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Target {
    pub r#type: String,
    pub label: String,
    pub id: String,
    pub value: String,
    pub frame: Rect,
}

impl Target {
    pub fn name(&self) -> &str {
        [&self.label, &self.value, &self.id].into_iter().find(|s| !s.is_empty()).map_or("This spot", |s| s)
    }
}

/// An element this big is the page the rest is on, and not what a press on it means.
const PAGE: f32 = 0.5;
/// The box around a spot where nothing says what it is, as a fraction of the screen's width.
const SPOT: f32 = 0.08;

/// What a press at `x`, `y` is on: the smallest element there that says anything, else the spot itself. `aspect` is the
/// screen's width over its height.
pub fn under(els: &[Element], x: f32, y: f32, aspect: f32) -> Target {
    let area = |e: &&Element| e.frame.w * e.frame.h;
    let holds = |e: &&Element| (e.frame.x..=e.frame.x + e.frame.w).contains(&x) && (e.frame.y..=e.frame.y + e.frame.h).contains(&y);
    let says = |e: &&Element| [&e.label, &e.value, &e.id].iter().any(|s| !s.trim().is_empty());
    let found = els.iter().filter(holds).filter(says).filter(|e| area(e) <= PAGE).min_by(|a, b| area(a).total_cmp(&area(b)));
    if let Some(e) = found {
        return Target { r#type: e.r#type.clone(), label: e.label.clone(), id: e.id.clone(), value: e.value.clone(), frame: e.frame };
    }
    let (w, h) = (SPOT, SPOT * aspect);
    Target { frame: Rect { x: (x - w / 2.).clamp(0., 1. - w), y: (y - h / 2.).clamp(0., 1. - h), w, h }, ..Default::default() }
}

/// A screen as it was, and what was on it.
pub struct Still {
    pub picture: RgbaImage,
    pub els: Vec<Element>,
}

/// Takes the device's screen and what is on it at the same time. A screen that can't be read can still be pinned on.
pub fn freeze(page: &str, device: &str) -> Result<Still, String> {
    let (picture, els) = std::thread::scope(|s| {
        let els = s.spawn(|| api::ui(page, device).unwrap_or_default());
        (api::call(page, "GET", &format!("api/devices/{device}/screenshot"), b""), els.join().unwrap_or_default())
    });
    let picture = image::load_from_memory(&picture?).map_err(|e| e.to_string())?.into_rgba8();
    Ok(Still { picture, els })
}

/// The notes kept, and the highest number a note ever had. The next note comes after it, whatever was removed since:
/// an agent told of note 3 must never find another note under that number.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub notes: Vec<Note>,
    pub last: u32,
}

/// Follows every note kept until what it returns is dropped. `tell` runs on a background thread.
pub fn watch(page: &str, tell: impl Fn(Kept) + Send + 'static) -> Events {
    Events::open(page.to_string(), "api/notes".into(), Some(KEPT_ALIVE), move |kept| {
        if let Some(kept) = kept {
            tell(kept);
        }
    })
}

/// A note about to be sent.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pin {
    pub n: u32,
    pub text: String,
    pub on: Target,
}

#[derive(Deserialize)]
struct Worded {
    #[serde(default)]
    text: String,
}

fn worded(body: &[u8]) -> Result<String, String> {
    serde_json::from_slice::<Worded>(body).map(|w| w.text).map_err(|e| e.to_string())
}

/// Keeps `pins` with the screen they were put on, and returns what to tell the agent.
pub fn pin(page: &str, device: &Info, screen: &RgbaImage, pins: &[Pin]) -> Result<String, String> {
    let picture = STANDARD.encode(marked(screen, pins)?);
    let body = serde_json::json!({"id": device.id, "device": device.steady, "name": device.name, "picture": picture, "notes": pins}).to_string();
    worded(&api::call(page, "POST", "api/notes", body.as_bytes())?)
}

pub fn remove(page: &str, n: u32) -> Result<(), String> {
    api::call(page, "DELETE", &format!("api/notes/{n}"), b"").map(drop)
}

/// Has a closed note open again, and returns what to tell the agent.
pub fn reopen(page: &str, n: u32) -> Result<String, String> {
    worded(&api::call(page, "POST", &format!("api/notes/{n}/reopen"), b"")?)
}

/// Says which chat `notes` went to. Its agent alone reads and closes them from then on.
pub fn told(page: &str, notes: &[u32], chat: &str) -> Result<(), String> {
    let body = serde_json::json!({"notes": notes, "chat": chat}).to_string();
    api::call(page, "POST", "api/notes/told", body.as_bytes()).map(drop)
}

const MARK: Rgba<u8> = Rgba([0xe5, 0x1c, 0x4b, 0xff]);
const INK: Rgba<u8> = Rgba([0xff, 0xff, 0xff, 0xff]);
/// 0 to 9, five rows of three dots each, the top one first.
const DIGITS: [u16; 10] = [0x7b6f, 0x2c97, 0x73e7, 0x73cf, 0x5bc9, 0x79cf, 0x79ef, 0x7249, 0x7bef, 0x7bcf];

/// `screen` as a PNG with a box around what each pin is on and its number at the corner.
fn marked(screen: &RgbaImage, pins: &[Pin]) -> Result<Vec<u8>, String> {
    let mut img = screen.clone();
    let (w, h) = (img.width() as f32, img.height() as f32);
    // A screen held sideways is marked as big as one held upright.
    let unit = (w.min(h) / 360.).max(1.);
    let line = (2. * unit) as i32;
    for pin in pins {
        let f = pin.on.frame;
        let (x, y) = ((f.x * w) as i32, (f.y * h) as i32);
        let (right, bottom) = (((f.x + f.w) * w) as i32, ((f.y + f.h) * h) as i32);
        for (x0, y0, x1, y1) in [(x, y, right, y + line), (x, bottom - line, right, bottom), (x, y, x + line, bottom), (right - line, y, right, bottom)] {
            fill(&mut img, x0, y0, x1, y1, MARK);
        }
        let (digits, dot) = (pin.n.to_string(), (2.4 * unit) as i32);
        let wide = digits.len() as i32 * 4 * dot + dot;
        let tall = 7 * dot;
        let (x, y) = (x.clamp(0, (w as i32 - wide).max(0)), (y - tall).max(0));
        fill(&mut img, x, y, x + wide, y + tall, MARK);
        for (i, d) in digits.bytes().enumerate() {
            let rows = DIGITS[usize::from(d - b'0')];
            for at in (0..15).filter(|at| rows >> (14 - at) & 1 == 1) {
                let (x, y) = (x + dot * (1 + i as i32 * 4 + at % 3), y + dot * (1 + at / 3));
                fill(&mut img, x, y, x + dot, y + dot, INK);
            }
        }
    }
    let mut png = Cursor::new(Vec::new());
    img.write_to(&mut png, ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(png.into_inner())
}

fn fill(img: &mut RgbaImage, x0: i32, y0: i32, x1: i32, y1: i32, color: Rgba<u8>) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    for y in y0.max(0)..y1.min(h) {
        for x in x0.max(0)..x1.min(w) {
            img.put_pixel(x as u32, y as u32, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(label: &str, x: f32, y: f32, w: f32, h: f32) -> Element {
        Element { label: label.into(), frame: Rect { x, y, w, h }, ..Default::default() }
    }

    #[test]
    fn a_press_means_the_smallest_thing_there_that_says_anything() {
        let els = [el("Page", 0., 0., 1., 1.), el("Card", 0.1, 0.1, 0.6, 0.5), el("", 0.2, 0.2, 0.1, 0.1), el("Pay", 0.15, 0.15, 0.3, 0.2)];
        assert_eq!(under(&els, 0.25, 0.25, 0.5).name(), "Pay");
        assert_eq!(under(&els, 0.6, 0.5, 0.5).name(), "Card");
        let spot = under(&els, 0.99, 0.99, 0.5);
        assert_eq!(spot.name(), "This spot", "the page itself is no answer");
        assert!(spot.frame.x + spot.frame.w <= 1.001 && spot.frame.y + spot.frame.h <= 1.001, "{:?}", spot.frame);
    }

    #[test]
    fn the_notes_come_with_the_highest_number_ever_given() {
        let kept: Kept = serde_json::from_str(r#"{"notes":[{"n":2,"text":"Blue"}],"last":5}"#).unwrap();
        assert_eq!((kept.notes.len(), kept.notes[0].n, kept.last), (1, 2, 5), "note 5 is gone, and its number with it");
        assert_eq!(serde_json::from_str::<Kept>(r#"{"notes":[],"last":0}"#).unwrap(), Kept::default());
    }

    #[test]
    fn each_pin_is_drawn_around_what_it_is_on_and_numbered() {
        let on = |x, y| Target { frame: Rect { x, y, w: 0.4, h: 0.2 }, ..Default::default() };
        let pins = [Pin { n: 1, text: "Blue".into(), on: on(0.25, 0.5) }, Pin { n: 12, text: "Up".into(), on: on(0.9, 0.) }];
        let screen = RgbaImage::from_pixel(360, 720, INK);
        let png = marked(&screen, &pins).unwrap();
        let got = image::load_from_memory(&png).unwrap().into_rgba8();
        assert_eq!((got.width(), got.height()), (360, 720));
        assert_eq!(*got.get_pixel(150, 361), MARK, "the top of the box");
        assert_eq!(*got.get_pixel(150, 400), INK, "what is in it still shows");
        // "1" is a bar down its middle: the mark's colour each side of it.
        assert_eq!((*got.get_pixel(95, 353), *got.get_pixel(91, 351)), (INK, MARK));
        assert_eq!(*got.get_pixel(359, 0), MARK, "a number at the edge stays on the screen");
    }

    #[test]
    fn a_note_comes_with_what_the_agent_made_of_it() {
        let notes: Vec<Note> = serde_json::from_str(
            r#"[{"n":3,"device":"avd:P","name":"P","text":"Blue","on":{"label":"Pay","frame":{"x":0.1,"y":0.2,"w":0.3,"h":0.4}},"picture":"/p.png","at":1,"state":"asks","reply":"Which blue?","by":"Fix login"}]"#,
        )
        .unwrap();
        assert_eq!((notes[0].n, notes[0].state, notes[0].reply.as_str(), notes[0].on.name()), (3, State::Asks, "Which blue?", "Pay"));
    }
}
