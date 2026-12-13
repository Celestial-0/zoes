use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    pub machine_id: String,
    pub agents_from_others: String,
    pub highest_access: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub files: usize,
    pub machine_id: String,
    pub machine_name: String,
    pub action: String,
    pub title: String,
    pub project_id: String,
    pub project_name: String,
    pub access: String,
    pub worktree: bool,
}

#[cfg(test)]
mod tests {

    #[test]
    fn machine_cards_decode_the_daemons_recorded_name_and_access() {
        assert!(crate::caps::CAPS.contains(&"machine-policy.v1"));
        let raw = include_str!("../../../../pocketd/internal/proto/testdata/golden/server/permission_request_machine.json");
        let frame: crate::event::Frame = serde_json::from_str(raw).unwrap();
        let request = frame.request.unwrap().machine.unwrap();
        assert_eq!((request.machine_name.as_str(), request.access.as_str(), request.title.as_str()), ("vps", "edits", "Run the Linux tests"));
    }

    #[test]
    fn policy_frames_update_the_authoritative_machine_values() {
        let raw = include_str!("../../../../pocketd/internal/proto/testdata/golden/server/machine_policy_list.json");
        let frame: crate::event::Frame = serde_json::from_str(raw).unwrap();
        let event = crate::event::registry_event(&frame, raw).unwrap();
        let mut agents = crate::Agents::default();
        agents.apply(event);
        assert_eq!(agents.machine_policies[""].agents_from_others, "nothing");
        assert_eq!(agents.machine_policies["vps"].highest_access, "edits");
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tasks {
    pub machine_id: String,
    pub limit: u8,
    pub through_mac: bool,
}

#[cfg(test)]
mod sharing_tests {
    #[test]
    fn task_settings_use_the_daemons_limits_and_forwarding_choice() {
        let raw = include_str!("../../../../pocketd/internal/proto/testdata/golden/server/machine_tasks_list.json");
        let frame: crate::event::Frame = serde_json::from_str(raw).unwrap();
        let mut agents = crate::Agents::default();
        agents.apply(crate::event::registry_event(&frame, raw).unwrap());
        assert_eq!(agents.machine_tasks["vps"].limit, 8);
        assert!(agents.machine_tasks["vps"].through_mac);
        assert!(!agents.machine_tasks[""].through_mac);
    }
}
