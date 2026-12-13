use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub id: String,
    pub source_id: String,
    pub target_id: String,
    pub enabled: bool,
    pub last_used: i64,
}

#[cfg(test)]
mod tests {
    #[test]
    fn remote_reconnects_keep_the_macs_link_snapshot_until_the_mac_reconnects() {
        let mut agents = crate::Agents::default();
        agents.apply(crate::Event::HostLinks(Vec::new()));
        let connected = || crate::Event::Connected { scopes: vec![], caps: vec![], version: String::new() };
        agents.apply_from(Some("host"), connected());
        assert_eq!(agents.host_links, Some(Vec::new()));
        agents.forget("host");
        assert_eq!(agents.host_links, Some(Vec::new()));
        agents.apply(connected());
        assert_eq!(agents.host_links, None);
    }

    #[test]
    fn link_toggles_use_the_daemons_snapshot_and_ignore_host_snapshots() {
        let raw = include_str!("../../../../pocketd/internal/proto/testdata/golden/server/host_links_list.json");
        let frame: crate::event::Frame = serde_json::from_str(raw).unwrap();
        let mut agents = crate::Agents::default();
        agents.apply(crate::event::registry_event(&frame, raw).unwrap());
        let links = agents.host_links.as_ref().unwrap();
        assert!(links[0].enabled);
        assert!(!links[1].enabled);
        agents.apply_from(Some("host"), crate::Event::HostLinks(Vec::new()));
        assert_eq!(agents.host_links.as_ref().unwrap().len(), 2);
    }
}
