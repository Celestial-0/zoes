//! Where an agent's selector lands in a page: how many elements it matches and, for exactly one, its box. The page
//! answers a call the app makes; what it says is data to check, not something to trust.

#![cfg_attr(all(not(wkwebview), not(test)), expect(dead_code, reason = "only the WKWebView surface runs it; other builds compile it for its tests"))]

use super::geometry::{Bounds, Viewport};

/// A review names at most this many selectors, and so does a call.
pub const MAX_SELECTORS: usize = 8;

/// A selector matching more than this is said to match this many.
const MAX_MATCHES: u32 = 100_000;

/// What one selector matched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    pub matches: u32,
    /// Set for exactly one match.
    pub extent: Option<Extent>,
}

/// A box in CSS pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extent {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Where a box is measured from: the viewport's top left, as an overlay in the page is placed, or the page's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Viewport,
    Page,
}

/// The script call that measures `selectors`; the page's answer is an array of `{matches, x, y, w, h}`.
pub fn call(selectors: &[String], from: Origin) -> String {
    let list: Vec<&String> = selectors.iter().take(MAX_SELECTORS).collect();
    format!("window.__zoesDesign?.measure({},{})", serde_json::to_string(&list).unwrap_or_else(|_| "[]".into()), from == Origin::Page)
}

/// Reads the page's answer to `call` for `asked` selectors: one measure each, in order, with anything it can't make sense of a miss.
pub fn parse(answer: &str, asked: usize) -> Vec<Measure> {
    let items: Vec<serde_json::Value> = serde_json::from_str(answer).unwrap_or_default();
    (0..asked.min(MAX_SELECTORS)).map(|i| items.get(i).map_or(Measure { matches: 0, extent: None }, measure)).collect()
}

fn measure(item: &serde_json::Value) -> Measure {
    let matches = item["matches"].as_u64().map_or(0, |n| n.min(u64::from(MAX_MATCHES)) as u32);
    let number = |key: &str| item[key].as_f64().filter(|v| v.is_finite() && v.abs() < 1e7);
    let extent = match (matches, number("x"), number("y"), number("w"), number("h")) {
        (1, Some(x), Some(y), Some(width), Some(height)) if width >= 0. && height >= 0. => {
            let hundredths = |v: f64| (v * 100.).round() / 100.;
            Some(Extent { x: hundredths(x), y: hundredths(y), width: hundredths(width), height: hundredths(height) })
        }
        _ => None,
    };
    Measure { matches, extent }
}

/// Where the pointer goes for a measure taken from the viewport's top left: the one element's box, if it has a size
/// and is at least partly in view. None is a target that can't be pointed at, which the pane says in words.
pub fn aim(measure: &Measure, viewport: Viewport) -> Option<Bounds> {
    let e = measure.extent.filter(|e| e.width > 0. && e.height > 0.)?;
    let in_view = e.x < f64::from(viewport.width) && e.y < f64::from(viewport.height) && e.x + e.width > 0. && e.y + e.height > 0.;
    in_view.then_some(Bounds { x: e.x as f32, y: e.y as f32, width: e.width as f32, height: e.height as f32 })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Viewport = Viewport { width: 1280, height: 860 };

    fn one(x: f64, y: f64, width: f64, height: f64) -> Measure {
        Measure { matches: 1, extent: Some(Extent { x, y, width, height }) }
    }

    #[test]
    fn the_page_script_defines_the_method_the_call_names() {
        assert!(include_str!("surface.js").contains("    measure,"));
    }

    #[test]
    fn the_call_carries_the_selectors_as_data_and_says_where_from() {
        let js = call(&["#hero h1".into(), "a\"});alert(1);({".into()], Origin::Page);
        assert!(js.starts_with("window.__zoesDesign?.measure([") && js.ends_with("],true)") && !js.contains('\n'));
        let args = js.strip_prefix("window.__zoesDesign?.measure(").and_then(|r| r.strip_suffix(",true)")).unwrap();
        let parsed: Vec<String> = serde_json::from_str(args).unwrap();
        assert_eq!(parsed, ["#hero h1", "a\"});alert(1);({"]);
        assert!(call(&[], Origin::Viewport).ends_with(",false)"));
    }

    #[test]
    fn a_call_asks_for_no_more_than_eight_selectors() {
        let many: Vec<String> = (0..20).map(|i| format!(".a{i}")).collect();
        let args = call(&many, Origin::Viewport);
        assert!(args.contains(".a7") && !args.contains(".a8"));
    }

    #[test]
    fn a_unique_match_has_its_box_rounded_to_hundredths_and_others_have_none() {
        let got = parse(r#"[{"matches":1,"x":0,"y":64.126,"w":1280,"h":320},{"matches":0},{"matches":3,"x":1,"y":1,"w":1,"h":1}]"#, 3);
        assert_eq!(got[0], one(0., 64.13, 1280., 320.));
        assert_eq!(got[1], Measure { matches: 0, extent: None });
        assert_eq!(got[2], Measure { matches: 3, extent: None });
    }

    #[test]
    fn an_answer_that_is_short_or_not_an_answer_reads_as_no_match_for_each_selector_asked() {
        let miss = Measure { matches: 0, extent: None };
        assert_eq!(parse(r#"[{"matches":1,"x":0,"y":0,"w":1,"h":1}]"#, 2)[1], miss);
        assert_eq!(parse("not json", 2), [miss, miss]);
        assert_eq!(parse("null", 1), [miss]);
    }

    #[test]
    fn a_box_with_a_bad_number_is_not_believed_and_a_count_is_bounded() {
        for bad in [r#""x":"0""#, r#""x":1e300"#, r#""w":-5"#] {
            let answer = format!(r#"[{{"matches":1,"x":0,"y":0,"w":10,"h":10,{bad}}}]"#);
            assert_eq!(parse(&answer, 1)[0].extent, None, "{bad}");
        }
        assert_eq!(parse(r#"[{"matches":99999999999}]"#, 1)[0].matches, MAX_MATCHES);
    }

    #[test]
    fn the_pointer_aims_at_a_unique_box_that_has_a_size_and_is_in_view() {
        assert_eq!(aim(&one(40., 120., 600., 72.), VIEW), Some(Bounds { x: 40., y: 120., width: 600., height: 72. }));
        assert!(aim(&one(1200., 800., 400., 400.), VIEW).is_some(), "partly in view counts");
    }

    #[test]
    fn a_target_that_cannot_be_pointed_at_is_status_only() {
        assert!(aim(&Measure { matches: 0, extent: None }, VIEW).is_none());
        assert!(aim(&Measure { matches: 2, extent: None }, VIEW).is_none());
        assert!(aim(&one(10., 10., 0., 20.), VIEW).is_none(), "an element with no size");
        assert!(aim(&one(0., 900., 100., 40.), VIEW).is_none(), "below the fold");
        assert!(aim(&one(-300., 0., 100., 40.), VIEW).is_none(), "scrolled out on the left");
        assert!(aim(&one(1280., 0., 100., 40.), VIEW).is_none());
    }
}
