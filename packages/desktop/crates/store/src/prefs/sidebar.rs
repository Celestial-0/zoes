use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum SessionSort {
    #[default]
    Newest,
    Status,
    Activity,
    Name,
}

/// What a session row shows under and beside its title.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Details {
    pub model: bool,
    pub time: bool,
    pub branch: bool,
    pub diff: bool,
}

impl Default for Details {
    fn default() -> Self {
        Self { model: true, time: true, branch: true, diff: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum InboxSort {
    /// Needs you, then Failed, then Done; oldest first within each.
    #[default]
    Urgent,
    Newest,
    Oldest,
}

/// Sidebar and inbox.
#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
#[serde(default)]
pub struct Sidebar {
    #[serde(deserialize_with = "crate::lenient")]
    pub sort: SessionSort,
    pub details: Details,
    pub jump_hints: bool,
    pub hint_delay_ms: u32,
    #[serde(deserialize_with = "crate::lenient")]
    pub inbox_sort: InboxSort,
    /// The one machine the sidebar lists, by host id with "" for This Mac; `None` lists all of them.
    #[serde(deserialize_with = "crate::lenient")]
    pub machine: Option<String>,
    /// Each host's chosen colour (RGB), by host id.
    #[serde(deserialize_with = "crate::lenient")]
    pub space_colours: HashMap<String, u32>,
    /// Each host's name as the user renamed it, by host id; shown on this Mac only.
    #[serde(deserialize_with = "crate::lenient")]
    pub space_names: HashMap<String, String>,
    /// Each host's chosen icon, by host id.
    #[serde(deserialize_with = "crate::lenient")]
    pub space_icons: HashMap<String, String>,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            sort: SessionSort::default(),
            details: Details::default(),
            jump_hints: true,
            hint_delay_ms: 280,
            inbox_sort: InboxSort::default(),
            machine: None,
            space_colours: HashMap::new(),
            space_names: HashMap::new(),
            space_icons: HashMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_sort_falls_back_alone() {
        let s: Sidebar = serde_json::from_str(r#"{"sort":"random","jump_hints":false,"inbox_filter":"needsYou"}"#).unwrap();
        assert_eq!((s.sort, s.jump_hints), (SessionSort::Newest, false));
    }

    #[test]
    fn a_sidebar_from_before_these_settings_keeps_todays_list() {
        let s: Sidebar = serde_json::from_str("{}").unwrap();
        assert_eq!(s, Sidebar::default());
        assert_eq!((s.sort, s.details, s.hint_delay_ms), (SessionSort::Newest, Details::default(), 280));
    }

    #[test]
    fn the_machine_filter_and_host_colours_are_kept_a_bad_value_falls_back_alone_and_the_old_space_is_ignored() {
        let s: Sidebar = serde_json::from_str(r#"{"machine":"devbox","space":"build","space_colours":{"devbox":4294967}}"#).unwrap();
        assert_eq!((s.machine.as_deref(), s.space_colours.get("devbox")), (Some("devbox"), Some(&4294967)));
        let bad: Sidebar = serde_json::from_str(r#"{"machine":7,"space_colours":{"devbox":"red"},"jump_hints":false}"#).unwrap();
        assert_eq!((bad.machine, bad.space_colours, bad.jump_hints), (None, HashMap::new(), false));
        let old: Sidebar = serde_json::from_str(r#"{"space":"build","space_looks":{"":{"mode":"dark"}}}"#).unwrap();
        assert_eq!(old, Sidebar::default());
    }

    #[test]
    fn a_hosts_name_and_icon_are_kept_and_a_bad_value_falls_back_alone() {
        let s: Sidebar = serde_json::from_str(r#"{"space_names":{"devbox":"GPU box"},"space_icons":{"devbox":"cloud"}}"#).unwrap();
        assert_eq!((s.space_names.get("devbox").map(String::as_str), s.space_icons.get("devbox").map(String::as_str)), (Some("GPU box"), Some("cloud")));
        let bad: Sidebar = serde_json::from_str(r#"{"space_names":["GPU box"],"space_icons":{"devbox":7},"jump_hints":false}"#).unwrap();
        assert_eq!((bad.space_names, bad.space_icons, bad.jump_hints), (HashMap::new(), HashMap::new(), false));
    }
}
