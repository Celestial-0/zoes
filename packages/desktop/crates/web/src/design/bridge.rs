//! What a page may tell the app. Everything a page posts is untrusted: it is bound to the page instance that was
//! loaded, read only in the mode that allows it, and cut to sizes the app expects. A page can report; it can't command.

#![cfg_attr(all(not(wkwebview), not(test)), expect(dead_code, reason = "only the WKWebView surface runs it; other builds compile it for its tests"))]

use super::geometry::{Bounds, Viewport};
use super::policy::Mode;
use serde::Deserialize;

/// What the app knows about the design a page shows; the page never states it, so it can't misstate it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Binding {
    pub host_id: String,
    pub design_id: String,
    pub content_rev: u64,
}

/// An element the user picked, tied to the design and revision it was picked in.
#[derive(Clone, PartialEq, Debug)]
pub struct Pick {
    pub binding: Binding,
    /// Matches exactly one element of the document it was read from.
    pub selector: String,
    pub label: String,
    pub tag: String,
    /// The start of what the element shows, whitespace collapsed; empty when it shows no text.
    pub text: String,
    /// The element shows more than `text`.
    pub truncated: bool,
    /// The element's computed font size in CSS pixels.
    pub font_px: f32,
    /// Viewport pixels, from `getBoundingClientRect()`.
    pub bounds: Bounds,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Laid {
    /// What the page measured as its viewport, to compare with the device's.
    pub viewport: Viewport,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Report {
    Ready(Laid),
    Picked(Pick),
    /// Esc in the page dropped what was picked.
    Ended,
    Canvas(Gesture),
}

/// A request: the app holds the zoom and pan it leads to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Gesture {
    /// Scale by `by` about a point of the viewport.
    Zoom {
        at: (f32, f32),
        by: f32,
    },
    /// A drag of the hand, in screen pixels.
    Pan {
        by: (f32, f32),
    },
    SpaceDown(bool),
    Press,
    Key(Shortcut),
    /// Esc that a page in Preview had no use for.
    Leave,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tool {
    #[default]
    Select,
    Hand,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shortcut {
    Select,
    Hand,
    Preview,
    In,
    Out,
    Fit,
    Actual,
}

impl Shortcut {
    fn commands(self) -> bool {
        matches!(self, Self::In | Self::Out | Self::Fit)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reject {
    TooLarge,
    Malformed,
    /// Not from the page instance now shown.
    WrongToken,
    /// A kind of report this mode doesn't take.
    WrongMode,
    BadSelector,
    /// The page counted another number of elements than one for the selector.
    NotUnique,
    BadLabel,
    BadTag,
    BadBounds,
    BadViewport,
    BadSize,
    BadGesture,
}

pub const MAX_MESSAGE: usize = 4096;
pub const MAX_SELECTOR: usize = 512;
pub const MAX_SEGMENTS: usize = 24;
pub const MAX_LABEL: usize = 80;
pub const MAX_TAG: usize = 32;
const MAX_COORD: f32 = 100_000.;
const MAX_VIEWPORT: u32 = 10_000;
const MAX_FONT_PX: f64 = 1_000.;
/// One event's share of a zoom, and of a drag in screen pixels.
const ZOOM_BY: std::ops::RangeInclusive<f64> = 0.2..=5.;
const MAX_DRAG: f64 = 10_000.;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Raw {
    Ready { t: String, width: u32, height: u32 },
    Pick { t: String, selector: String, n: u32, label: String, tag: String, text: String, truncated: bool, px: f64, x: f64, y: f64, w: f64, h: f64 },
    Ended { t: String },
    Zoom { t: String, x: f64, y: f64, by: f64 },
    Pan { t: String, dx: f64, dy: f64 },
    Hold { t: String, down: bool },
    Press { t: String },
    Key { t: String, key: Shortcut },
    Leave { t: String },
}

pub struct Bridge {
    token: String,
    binding: Binding,
    mode: Mode,
}

impl Bridge {
    pub fn new(token: String, binding: Binding, mode: Mode) -> Self {
        Self { token, binding, mode }
    }

    /// What the message `body` reports, if it comes from this page instance and is well formed.
    pub fn accept(&self, body: &str) -> Result<Report, Reject> {
        if body.len() > MAX_MESSAGE {
            return Err(Reject::TooLarge);
        }
        let raw: Raw = serde_json::from_str(body).map_err(|_| Reject::Malformed)?;
        let token = match &raw {
            Raw::Ready { t, .. }
            | Raw::Pick { t, .. }
            | Raw::Ended { t }
            | Raw::Zoom { t, .. }
            | Raw::Pan { t, .. }
            | Raw::Hold { t, .. }
            | Raw::Press { t }
            | Raw::Leave { t }
            | Raw::Key { t, .. } => t,
        };
        if !constant_time_eq(token.as_bytes(), self.token.as_bytes()) {
            return Err(Reject::WrongToken);
        }
        match raw {
            Raw::Ready { width, height, .. } => {
                if !(1..=MAX_VIEWPORT).contains(&width) || !(1..=MAX_VIEWPORT).contains(&height) {
                    return Err(Reject::BadViewport);
                }
                Ok(Report::Ready(Laid { viewport: Viewport { width, height } }))
            }
            Raw::Ended { .. } if self.mode == Mode::Select => Ok(Report::Ended),
            Raw::Pick { selector, n, label, tag, text, truncated, px, x, y, w, h, .. } if self.mode == Mode::Select => {
                if !valid_selector(&selector) {
                    return Err(Reject::BadSelector);
                }
                if n != 1 {
                    return Err(Reject::NotUnique);
                }
                if !valid_label(&label) {
                    return Err(Reject::BadLabel);
                }
                if !valid_tag(&tag) {
                    return Err(Reject::BadTag);
                }
                if text.chars().count() > MAX_LABEL || text.chars().any(char::is_control) {
                    return Err(Reject::BadLabel);
                }
                if !(px.is_finite() && px > 0. && px <= MAX_FONT_PX) {
                    return Err(Reject::BadSize);
                }
                let bounds = bounds(x, y, w, h).ok_or(Reject::BadBounds)?;
                Ok(Report::Picked(Pick { binding: self.binding.clone(), selector, label, tag, text, truncated, font_px: px as f32, bounds }))
            }
            Raw::Zoom { x, y, by, .. } => {
                let limit = f64::from(MAX_COORD);
                if !(x.abs() <= limit && y.abs() <= limit && ZOOM_BY.contains(&by)) {
                    return Err(Reject::BadGesture);
                }
                Ok(Report::Canvas(Gesture::Zoom { at: (x as f32, y as f32), by: by as f32 }))
            }
            Raw::Pan { dx, dy, .. } if self.mode == Mode::Select => {
                if !(dx.abs() <= MAX_DRAG && dy.abs() <= MAX_DRAG) {
                    return Err(Reject::BadGesture);
                }
                Ok(Report::Canvas(Gesture::Pan { by: (dx as f32, dy as f32) }))
            }
            Raw::Hold { down, .. } if self.mode == Mode::Select => Ok(Report::Canvas(Gesture::SpaceDown(down))),
            Raw::Press { .. } => Ok(Report::Canvas(Gesture::Press)),
            Raw::Key { key, .. } if self.mode == Mode::Select || key.commands() => Ok(Report::Canvas(Gesture::Key(key))),
            Raw::Leave { .. } if self.mode == Mode::Preview => Ok(Report::Canvas(Gesture::Leave)),
            _ => Err(Reject::WrongMode),
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |diff, (a, b)| diff | (a ^ b)) == 0
}

fn bounds(x: f64, y: f64, w: f64, h: f64) -> Option<Bounds> {
    let finite = [x, y, w, h].iter().all(|v| v.is_finite());
    let limit = f64::from(MAX_COORD);
    if !finite || x.abs() > limit || y.abs() > limit || !(w > 0. && w <= limit) || !(h > 0. && h <= limit) {
        return None;
    }
    Some(Bounds { x: x as f32, y: y as f32, width: w as f32, height: h as f32 })
}

fn ident(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && s.len() <= 64 && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn valid_tag(tag: &str) -> bool {
    tag.len() <= MAX_TAG
        && tag.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && tag.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub fn valid_label(label: &str) -> bool {
    !label.is_empty() && label.chars().count() <= MAX_LABEL && !label.chars().any(char::is_control)
}

/// Whether `selector` is one the picker writes: segments joined by ` > `, each `#id` or `tag` with at most one
/// `.class` and one `:nth-of-type(n)`. Nothing else is accepted, so a selector can't carry script or markup when
/// it is handed on, and it names an element by its place in the document rather than by a name the page chose
/// freely. That it resolves to exactly one element is the picker's check, made against the page it picks in.
pub fn valid_selector(selector: &str) -> bool {
    if selector.is_empty() || selector.len() > MAX_SELECTOR {
        return false;
    }
    let segments: Vec<&str> = selector.split(" > ").collect();
    segments.len() <= MAX_SEGMENTS && segments.iter().all(|s| segment(s))
}

fn segment(segment: &str) -> bool {
    if let Some(id) = segment.strip_prefix('#') {
        return ident(id);
    }
    let rest = match segment.split_once(":nth-of-type(") {
        Some((rest, tail)) => {
            let Some(n) = tail.strip_suffix(')') else { return false };
            if n.is_empty() || n.len() > 4 || !n.chars().all(|c| c.is_ascii_digit()) || n.starts_with('0') {
                return false;
            }
            rest
        }
        None => segment,
    };
    let (tag, class) = match rest.split_once('.') {
        Some((tag, class)) => (tag, Some(class)),
        None => (rest, None),
    };
    valid_tag(tag) && class.is_none_or(ident)
}

/// An unpredictable page token: what a page instance must say to be heard.
pub fn new_token() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let mut token = String::with_capacity(32);
    for salt in 0..2u8 {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u8(salt);
        token.push_str(&format!("{:016x}", hasher.finish()));
    }
    token
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bridge(mode: Mode) -> Bridge {
        Bridge::new("tok".into(), Binding { host_id: "h1".into(), design_id: "d1".into(), content_rev: 8 }, mode)
    }

    fn pick(overrides: &[(&str, serde_json::Value)]) -> String {
        let mut message = serde_json::json!({"kind":"pick","t":"tok","selector":"#hero > h1","n":1,"label":"Kyoto, a guide","tag":"h1","text":"Kyoto, a guide","truncated":false,"px":48,"x":40.5,"y":120,"w":600,"h":72});
        for (key, value) in overrides {
            message[*key] = value.clone();
        }
        message.to_string()
    }

    #[test]
    fn a_pick_carries_the_design_and_revision_the_app_loaded_not_ones_the_page_states() {
        let forged = pick(&[("designId", "other".into()), ("contentRev", 99.into())]);
        assert_eq!(bridge(Mode::Select).accept(&forged), Err(Reject::Malformed));
        let Ok(Report::Picked(p)) = bridge(Mode::Select).accept(&pick(&[])) else { panic!("not a pick") };
        assert_eq!(p.binding, Binding { host_id: "h1".into(), design_id: "d1".into(), content_rev: 8 });
        assert_eq!((p.selector.as_str(), p.label.as_str(), p.tag.as_str()), ("#hero > h1", "Kyoto, a guide", "h1"));
        assert_eq!(p.bounds, Bounds { x: 40.5, y: 120., width: 600., height: 72. });
    }

    #[test]
    fn a_pick_carries_the_text_the_page_shows_and_its_font_size_for_the_source_to_be_checked_against() {
        let Ok(Report::Picked(p)) = bridge(Mode::Select).accept(&pick(&[("text", "Kyoto".into()), ("px", 17.5.into())])) else { panic!("not a pick") };
        assert_eq!((p.text.as_str(), p.font_px), ("Kyoto", 17.5));
        let Ok(Report::Picked(none)) = bridge(Mode::Select).accept(&pick(&[("text", "".into())])) else { panic!("not a pick") };
        assert_eq!(none.text, "");
        assert!(!p.truncated);
        let Ok(Report::Picked(cut)) = bridge(Mode::Select).accept(&pick(&[("truncated", true.into())])) else { panic!("not a pick") };
        assert!(cut.truncated);
        assert_eq!(bridge(Mode::Select).accept(&pick(&[("truncated", "yes".into())])), Err(Reject::Malformed));
    }

    #[test]
    fn a_text_sample_or_font_size_the_page_could_not_have_measured_is_refused() {
        let select = bridge(Mode::Select);
        for text in ["a\nb".to_string(), "é".repeat(MAX_LABEL + 1)] {
            assert_eq!(select.accept(&pick(&[("text", text.clone().into())])), Err(Reject::BadLabel), "{text:?}");
        }
        for px in [0., -3., 1e6] {
            assert_eq!(select.accept(&pick(&[("px", px.into())])), Err(Reject::BadSize), "{px}");
        }
        assert_eq!(select.accept(&pick(&[("px", serde_json::Value::Null)])), Err(Reject::Malformed));
    }

    #[test]
    fn a_message_from_another_page_instance_is_refused() {
        for token in ["", "tok2", "to", "TOK"] {
            assert_eq!(bridge(Mode::Select).accept(&pick(&[("t", token.into())])), Err(Reject::WrongToken), "{token:?}");
        }
        assert_eq!(bridge(Mode::Select).accept(r#"{"kind":"ended","t":"old"}"#), Err(Reject::WrongToken));
    }

    #[test]
    fn a_preview_page_can_say_it_is_ready_but_cannot_pick_or_end_a_pick() {
        let preview = bridge(Mode::Preview);
        assert_eq!(preview.accept(&pick(&[])), Err(Reject::WrongMode));
        assert_eq!(preview.accept(r#"{"kind":"ended","t":"tok"}"#), Err(Reject::WrongMode));
        let ready = preview.accept(r#"{"kind":"ready","t":"tok","width":1280,"height":860}"#);
        assert_eq!(ready, Ok(Report::Ready(Laid { viewport: Viewport { width: 1280, height: 860 } })));
    }

    #[test]
    fn a_select_page_reports_ready_and_the_end_of_a_pick() {
        let select = bridge(Mode::Select);
        assert!(matches!(select.accept(r#"{"kind":"ready","t":"tok","width":390,"height":844}"#), Ok(Report::Ready(_))));
        assert_eq!(select.accept(r#"{"kind":"ended","t":"tok"}"#), Ok(Report::Ended));
    }

    #[test]
    fn an_oversize_or_malformed_message_is_refused_before_it_is_read() {
        let select = bridge(Mode::Select);
        assert_eq!(select.accept(&pick(&[("label", "x".repeat(MAX_MESSAGE).into())])), Err(Reject::TooLarge));
        for body in ["", "moved", "{}", "[]", r#"{"kind":"pick"}"#, r#"{"kind":"command","t":"tok"}"#, r#"{"kind":"ended","t":"tok","run":"rm"}"#] {
            assert_eq!(select.accept(body), Err(Reject::Malformed), "{body}");
        }
    }

    #[test]
    fn bounds_must_be_finite_positive_in_size_and_within_reason() {
        let select = bridge(Mode::Select);
        for (key, value) in [("w", 0.), ("w", -4.), ("h", 0.), ("w", 1e9), ("x", 1e9), ("y", -1e9)] {
            assert_eq!(select.accept(&pick(&[(key, value.into())])), Err(Reject::BadBounds), "{key}={value}");
        }
        assert_eq!(select.accept(&pick(&[("x", serde_json::Value::Null)])), Err(Reject::Malformed));
        assert!(select.accept(&pick(&[("x", (-30).into()), ("y", (-12).into())])).is_ok());
    }

    #[test]
    fn a_selector_the_page_counts_other_than_once_is_not_a_pick() {
        let select = bridge(Mode::Select);
        for n in [0, 2, 40] {
            assert_eq!(select.accept(&pick(&[("n", n.into())])), Err(Reject::NotUnique), "{n} matches");
        }
        let mut without = serde_json::from_str::<serde_json::Value>(&pick(&[])).unwrap();
        without.as_object_mut().unwrap().remove("n");
        assert_eq!(select.accept(&without.to_string()), Err(Reject::Malformed));
        assert_eq!(select.accept(&pick(&[("n", (-1).into())])), Err(Reject::Malformed));
    }

    #[test]
    fn labels_and_tags_have_to_look_like_what_the_picker_writes() {
        let select = bridge(Mode::Select);
        assert_eq!(select.accept(&pick(&[("label", "".into())])), Err(Reject::BadLabel));
        assert_eq!(select.accept(&pick(&[("label", "a\nb".into())])), Err(Reject::BadLabel));
        assert_eq!(select.accept(&pick(&[("label", "é".repeat(MAX_LABEL + 1).into())])), Err(Reject::BadLabel));
        assert!(select.accept(&pick(&[("label", "é".repeat(MAX_LABEL).into())])).is_ok());
        for tag in ["", "H1", "h1>", "img src=x", &"a".repeat(MAX_TAG + 1)] {
            assert_eq!(select.accept(&pick(&[("tag", tag.into())])), Err(Reject::BadTag), "{tag:?}");
        }
        assert!(select.accept(&pick(&[("tag", "my-card".into())])).is_ok());
    }

    #[test]
    fn a_page_in_either_mode_can_ask_to_zoom() {
        for mode in [Mode::Select, Mode::Preview] {
            for (body, want) in [
                (r#"{"kind":"zoom","t":"tok","x":640,"y":430.5,"by":1.25}"#, Gesture::Zoom { at: (640., 430.5), by: 1.25 }),
                (r#"{"kind":"press","t":"tok"}"#, Gesture::Press),
                (r#"{"kind":"key","t":"tok","key":"in"}"#, Gesture::Key(Shortcut::In)),
                (r#"{"kind":"key","t":"tok","key":"out"}"#, Gesture::Key(Shortcut::Out)),
                (r#"{"kind":"key","t":"tok","key":"fit"}"#, Gesture::Key(Shortcut::Fit)),
            ] {
                assert_eq!(bridge(mode).accept(body), Ok(Report::Canvas(want)), "{mode:?} {body}");
            }
        }
    }

    #[test]
    fn a_page_in_preview_keeps_its_drags_and_its_keys_without_a_command() {
        for (body, want) in [
            (r#"{"kind":"pan","t":"tok","dx":-12,"dy":4}"#, Gesture::Pan { by: (-12., 4.) }),
            (r#"{"kind":"hold","t":"tok","down":true}"#, Gesture::SpaceDown(true)),
            (r#"{"kind":"key","t":"tok","key":"select"}"#, Gesture::Key(Shortcut::Select)),
            (r#"{"kind":"key","t":"tok","key":"hand"}"#, Gesture::Key(Shortcut::Hand)),
            (r#"{"kind":"key","t":"tok","key":"preview"}"#, Gesture::Key(Shortcut::Preview)),
            (r#"{"kind":"key","t":"tok","key":"actual"}"#, Gesture::Key(Shortcut::Actual)),
        ] {
            assert_eq!(bridge(Mode::Select).accept(body), Ok(Report::Canvas(want)), "{body}");
            assert_eq!(bridge(Mode::Preview).accept(body), Err(Reject::WrongMode), "{body}");
        }
    }

    #[test]
    fn only_a_page_in_preview_can_ask_to_leave_it() {
        let body = r#"{"kind":"leave","t":"tok"}"#;
        assert_eq!(bridge(Mode::Preview).accept(body), Ok(Report::Canvas(Gesture::Leave)));
        assert_eq!(bridge(Mode::Select).accept(body), Err(Reject::WrongMode));
    }

    #[test]
    fn a_gesture_no_hand_could_make_or_from_another_page_is_refused() {
        let select = bridge(Mode::Select);
        for (x, y, by) in [(1e9, 0., 1.1), (0., -1e9, 1.1), (0., 0., 0.), (0., 0., -1.), (0., 0., 50.)] {
            let body = format!(r#"{{"kind":"zoom","t":"tok","x":{x},"y":{y},"by":{by}}}"#);
            assert_eq!(select.accept(&body), Err(Reject::BadGesture), "{body}");
        }
        assert_eq!(select.accept(r#"{"kind":"pan","t":"tok","dx":1e6,"dy":0}"#), Err(Reject::BadGesture));
        for body in [
            r#"{"kind":"zoom","t":"tok","x":0,"y":0}"#,
            r#"{"kind":"zoom","t":"tok","x":0,"y":0,"by":null}"#,
            r#"{"kind":"zoom","t":"tok","x":0,"y":0,"by":1,"percent":300}"#,
            r#"{"kind":"pan","t":"tok","dx":"1","dy":0}"#,
            r#"{"kind":"key","t":"tok","key":"quit"}"#,
            r#"{"kind":"hold","t":"tok","down":1}"#,
        ] {
            assert_eq!(select.accept(body), Err(Reject::Malformed), "{body}");
        }
        for body in [r#"{"kind":"zoom","t":"old","x":0,"y":0,"by":1}"#, r#"{"kind":"pan","t":"old","dx":0,"dy":0}"#, r#"{"kind":"press","t":"old"}"#] {
            assert_eq!(select.accept(body), Err(Reject::WrongToken), "{body}");
        }
    }

    #[test]
    fn a_ready_report_needs_a_plausible_viewport() {
        let select = bridge(Mode::Select);
        for (w, h) in [(0, 800), (800, 0), (10_001, 800)] {
            let body = format!(r#"{{"kind":"ready","t":"tok","width":{w},"height":{h}}}"#);
            assert_eq!(select.accept(&body), Err(Reject::BadViewport), "{w}x{h}");
        }
    }

    #[test]
    fn selectors_the_picker_writes_are_accepted() {
        for selector in [
            "html",
            "#hero",
            "#hero > h1",
            "body > main > section.cards:nth-of-type(2) > article:nth-of-type(3) > h2",
            "div.Artwork_HkJNWQ",
            "ul > li:nth-of-type(12)",
            "#a_b-c9 > my-card.big-one > p",
            "p > #id",
        ] {
            assert!(valid_selector(selector), "{selector}");
        }
    }

    #[test]
    fn a_selector_that_could_carry_anything_but_a_position_is_refused() {
        for selector in [
            "",
            " ",
            "div,span",
            "div span",
            "div>span",
            "a[href^=javascript]",
            "#x\"]",
            "#x{color:red}",
            "div.a.b",
            "div:hover",
            "div:nth-of-type(0)",
            "div:nth-of-type(-1)",
            "div:nth-of-type(2n)",
            "div:nth-of-type(12345)",
            "div:nth-of-type(2",
            "#1abc",
            "#a b",
            "*",
            ".card",
            "DIV",
            "div.<img>",
            "div\\31 ",
            "div > ",
        ] {
            assert!(!valid_selector(selector), "{selector:?}");
        }
        assert!(!valid_selector(&format!("div{}", " > p".repeat(MAX_SEGMENTS))));
        assert!(!valid_selector(&"a".repeat(MAX_SELECTOR + 1)));
    }

    #[test]
    fn tokens_are_32_hex_digits_and_do_not_repeat() {
        let (a, b) = (new_token(), new_token());
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }
}
