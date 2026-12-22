//! The agent's pointer is drawn inside the page, over the same scaled content, so it is placed in viewport pixels and
//! never scaled again. It is inert: no hit box, focus or text for the page, a pick or a snapshot to find.

#![cfg_attr(all(not(wkwebview), not(test)), expect(dead_code, reason = "only the WKWebView surface runs it; other builds compile it for its tests"))]

use super::geometry::Bounds;

pub const MOVE_MS: u32 = 300;
pub const MOVE_EASING: &str = "cubic-bezier(.77,0,.175,1)";
pub const OUTLINE_MS: u32 = 150;
pub const MAX_NAME: usize = 40;

/// The script call that moves the named pointer to `target`, in viewport pixels. With `reduced_motion` the pointer
/// jumps and the outline shows at once.
pub fn move_to(name: &str, target: Bounds, reduced_motion: bool) -> Option<String> {
    let finite = [target.x, target.y, target.width, target.height].iter().all(|v| v.is_finite());
    if !finite || target.width <= 0. || target.height <= 0. {
        return None;
    }
    let spec = serde_json::json!({
        "name": clean(name),
        "x": target.x,
        "y": target.y,
        "w": target.width,
        "h": target.height,
        "reduced": reduced_motion,
    });
    Some(format!("window.__zoesDesign?.pointer({spec})"))
}

pub const CLEAR: &str = "window.__zoesDesign?.clear()";
pub const SUSPEND: &str = "window.__zoesDesign?.suspend()";
pub const RESUME: &str = "window.__zoesDesign?.resume()";
/// Takes the selection box off the element last picked.
pub const DESELECT: &str = "window.__zoesDesign?.deselect()";

/// Draws the selection box on the one element `selector` matches.
pub fn select(selector: &str) -> String {
    format!("window.__zoesDesign?.select({})", serde_json::Value::from(selector))
}

/// Tells the page how far it is scaled, for what is drawn over it to keep its size on the screen.
pub fn scaled(by: f32) -> String {
    format!("window.__zoesDesign?.scaled({by})")
}

/// Whether a drag on the page is the hand's, which moves the canvas and never picks.
pub fn grip(on: bool) -> String {
    format!("window.__zoesDesign?.grip({on})")
}

fn clean(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGET: Bounds = Bounds { x: 40., y: 120., width: 600., height: 72. };

    #[test]
    fn the_call_names_the_agent_and_the_target_in_viewport_pixels() {
        let js = move_to("Codex", TARGET, false).unwrap();
        let spec = js.strip_prefix("window.__zoesDesign?.pointer(").and_then(|rest| rest.strip_suffix(')')).unwrap();
        let spec: serde_json::Value = serde_json::from_str(spec).unwrap();
        assert_eq!(spec, serde_json::json!({"name": "Codex", "x": 40.0, "y": 120.0, "w": 600.0, "h": 72.0, "reduced": false}));
    }

    #[test]
    fn a_name_cannot_break_out_of_the_call_and_is_cut_to_a_label() {
        let js = move_to("x\"});alert(1);({\n", TARGET, false).unwrap();
        assert!(!js.contains('\n') && js.matches("pointer(").count() == 1);
        assert!(js.contains(r#"x\"});alert(1);({"#));
        let long = move_to(&"é".repeat(100), TARGET, false).unwrap();
        assert!(long.contains(&"é".repeat(MAX_NAME)) && !long.contains(&"é".repeat(MAX_NAME + 1)));
    }

    #[test]
    fn a_target_without_a_size_or_with_a_bad_number_moves_nothing() {
        for target in
            [Bounds { width: 0., ..TARGET }, Bounds { height: -1., ..TARGET }, Bounds { x: f32::NAN, ..TARGET }, Bounds { y: f32::INFINITY, ..TARGET }]
        {
            assert!(move_to("Codex", target, false).is_none(), "{target:?}");
        }
    }

    #[test]
    fn reduced_motion_is_passed_on_for_the_page_to_jump() {
        assert!(move_to("Codex", TARGET, true).unwrap().contains(r#""reduced":true"#));
    }

    #[test]
    fn each_call_names_a_method_the_page_script_defines() {
        let script = include_str!("surface.js");
        for call in [CLEAR, SUSPEND, RESUME, DESELECT] {
            let method = call.trim_start_matches("window.__zoesDesign?.").trim_end_matches("()");
            assert!(script.contains(&format!("    {method}")), "{method}");
        }
        assert!(script.contains("pointer,"));
        assert!(script.contains("    scaled: (by)") && scaled(0.52) == "window.__zoesDesign?.scaled(0.52)");
        assert!(script.contains("    select: (selector)") && select("#a\"b") == r##"window.__zoesDesign?.select("#a\"b")"##);
        assert!(script.contains("    grip: (on)") && grip(true) == "window.__zoesDesign?.grip(true)");
    }

    #[test]
    fn the_page_script_glides_in_300_ms_on_the_plan_curve_and_fades_the_outline_in_150() {
        let script = include_str!("surface.js");
        assert!(script.contains(&format!("'transform {MOVE_MS}ms ' + EASING")));
        assert!(script.contains(&format!("const EASING = '{MOVE_EASING}'")));
        assert!(script.contains(&format!("'opacity {OUTLINE_MS}ms ease-out'")));
    }
}
