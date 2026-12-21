use serde::Deserialize;

/// `session.move`'s `files`, `worktree` and `into`.
pub const MOVE_OPTIONS_CAP: &str = "session-move-options.v1";

/// What a move brings and where it lands; `None` leaves each to pocketd.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MoveOptions {
    pub files: Option<Vec<String>>,
    pub worktree: Option<String>,
    pub into: Option<String>,
    /// Sends a project the destination lacks from the session's machine instead of cloning it there.
    pub copy: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Held {
    pub id: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Move {
    pub request_id: String,
    pub agent_id: String,
    pub machine_id: String,
    pub machine_name: String,
    pub source_machine: String,
    pub source_name: String,
    pub source_path: String,
    pub provider: String,
    pub state: String,
    pub step: String,
    pub commits: usize,
    pub files: usize,
    pub bytes: i64,
    pub new_agent_id: String,
    pub new_path: String,
    pub reason: String,
    pub detail: String,
    pub moved_at: i64,
    pub summary_only: bool,
    pub can_delete: bool,
    pub old_deleted: bool,
    pub needs_confirm: bool,
    pub held: Vec<Held>,
    pub asked_by: String,
    pub allowed_by: String,
}

impl Move {
    pub fn moving(&self) -> bool {
        matches!(self.state.as_str(), "packing" | "sending" | "opening")
    }
    pub fn waiting(&self) -> bool {
        self.state == "waiting"
    }
    pub fn failed(&self) -> bool {
        self.state == "failed"
    }
}

impl crate::Agents {
    pub fn move_of(&self, agent: &str) -> Option<&Move> {
        self.moves
            .values()
            .filter(|m| m.state != "cancelled" && (m.agent_id == agent || m.new_agent_id == agent))
            .max_by_key(|m| (m.waiting() || m.moving(), m.agent_id == agent, m.request_id.as_str()))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_active_move_takes_precedence_over_a_failed_move_regardless_of_request_id() {
        for state in ["waiting", "packing", "sending", "opening"] {
            let mut agents = crate::Agents::default();
            for (request, state) in [("z", "failed"), ("a", state)] {
                agents.moves.insert(
                    request.into(),
                    super::Move {
                        request_id: request.into(),
                        agent_id: "source".into(),
                        state: state.into(),
                        held: vec![super::Held { id: request.into(), text: request.into() }],
                        ..Default::default()
                    },
                );
            }
            let selected = agents.move_of("source").unwrap();
            assert_eq!(selected.request_id, "a");
            assert_eq!(selected.held[0].text, "a");
        }
    }

    #[test]
    fn the_daemons_saved_move_restores_the_waiting_note_and_held_messages() {
        let raw = include_str!("../../../../pocketd/internal/proto/testdata/golden/server/session_move_waiting.json");
        let frame: crate::event::Frame = serde_json::from_str(raw).unwrap();
        let event = crate::event::registry_event(&frame, raw).unwrap();
        let mut agents = crate::Agents::default();
        agents.apply(event);
        let moving = &agents.moves["move-1"];
        assert!(moving.waiting());
        assert!(!moving.moving());
        assert_eq!(moving.held[0].text, "Run the tests");
        assert!(crate::caps::CAPS.contains(&"session-move.v1"));
    }

    #[test]
    fn a_host_cannot_replace_the_coordinators_move_records() {
        let raw = include_str!("../../../../pocketd/internal/proto/testdata/golden/server/session_move_list.json");
        let frame: crate::event::Frame = serde_json::from_str(raw).unwrap();
        let event = crate::event::registry_event(&frame, raw).unwrap();
        let mut agents = crate::Agents::default();
        agents.apply_from(Some("vps"), event);
        assert!(agents.moves.is_empty());
        agents.apply(crate::event::registry_event(&frame, raw).unwrap());
        assert_eq!(agents.moves.len(), 1);
    }

    #[test]
    fn a_failed_move_keeps_what_the_agent_last_printed() {
        let raw = include_str!("../../../../pocketd/internal/proto/testdata/golden/server/session_move_failed.json");
        let frame: crate::event::Frame = serde_json::from_str(raw).unwrap();
        let mut agents = crate::Agents::default();
        agents.apply(crate::event::registry_event(&frame, raw).unwrap());
        let failed = &agents.moves["move-1"];
        assert!(failed.failed());
        assert_eq!(failed.reason, "The agent exited 1");
        assert!(failed.detail.contains("are not trusted"));
    }
}
