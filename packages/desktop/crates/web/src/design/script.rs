//! The page script, with or without the harness's probe.

const SURFACE: &str = include_str!("surface.js");
const PROBE: &str = include_str!("surface_probe.js");
const MARK: &str = "/*PROBE*/";

/// The script a page runs before its own. Only the example harness asks for the probe, which reads the overlay back.
pub(crate) fn surface(probe: bool) -> String {
    SURFACE.replace(MARK, if probe { PROBE } else { "const probe = {};" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_a_page_gets_has_no_way_to_read_the_overlay_back() {
        let script = surface(false);
        assert!(!script.contains(MARK) && !script.contains("state: () =>") && !script.contains("transitionDuration"));
        assert!(script.contains("...probe,"));
    }

    #[test]
    fn the_harness_script_adds_state_and_nothing_else_is_spliced() {
        let script = surface(true);
        assert!(!script.contains(MARK) && script.contains("state: () =>"));
        assert_eq!(script.matches("const probe").count(), 1);
    }
}
