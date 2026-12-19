pub(super) const PAIR_CAP: &str = "pair.v1";
pub(super) const OPEN_CAP: &str = "open.v1";
pub(super) const NAMES_CAP: &str = "names.v1";
pub(super) const RETITLE_CAP: &str = "retitle.v1";
pub(super) const AUTOMATIONS_CAP: &str = "automations.v1";
pub(super) const BOARD_CAP: &str = "board.v1";
pub(super) const BOARD_RUN_CAP: &str = "board-run.v1";
pub(super) const BOARD_COMMENTS_CAP: &str = "board-comments.v1";
pub(super) const BOARD_COMMENT_FILES_CAP: &str = "board-comment-files.v1";
pub(super) const BOARD_COMMENT_STORAGE_CAP: &str = "board-comment-files.v2";
pub(super) const BOARD_PICK_CAP: &str = "board-pick.v1";
pub(super) const BOARD_LABELS_CAP: &str = "board-labels.v1";
pub(super) const LOCALS_CAP: &str = "locals.v1";
pub(super) const FORK_CAP: &str = "fork.v1";
pub(super) const ACCOUNTS_CAP: &str = "accounts.v1";
pub(super) const SETTINGS_CAP: &str = "settings.v1";
pub(super) const ACCESS_CAP: &str = "access.v1";
pub(super) const ORCHESTRATOR_CAP: &str = "orchestrator.v1";
pub(super) const HOSTS_CAP: &str = "hosts.v1";
pub(super) const REGISTRY_CAP: &str = "registry.v2";
pub(super) const WORKTREES_CAP: &str = "worktrees.v1";
pub(super) const DELIVERY_CAP: &str = "delivery.v1";
pub(super) const BOTS_V2_CAP: &str = "bots.v2";
pub(super) const REMOTE_CONTROL_STATE_CAP: &str = "remote-control-state.v1";
pub(super) const CLOUD_CAP: &str = "cloud.v1";
pub(super) const PORTS_CAP: &str = "ports.v1";
pub(super) const SIM_CAP: &str = "sim.v1";
pub(super) const BOAT_CAP: &str = "boat.v1";
pub(super) const SUGGEST_CAP: &str = "suggest.v1";

/// What this client understands beyond protocol 3.
pub(super) const CAPS: [&str; 47] = [
    PAIR_CAP,
    "session-move.v1",
    "scopes.v1",
    "summary.v2",
    "host.v1",
    OPEN_CAP,
    NAMES_CAP,
    RETITLE_CAP,
    AUTOMATIONS_CAP,
    BOARD_CAP,
    BOARD_RUN_CAP,
    BOARD_COMMENTS_CAP,
    BOARD_COMMENT_FILES_CAP,
    BOARD_COMMENT_STORAGE_CAP,
    BOARD_PICK_CAP,
    BOARD_LABELS_CAP,
    LOCALS_CAP,
    FORK_CAP,
    ACCOUNTS_CAP,
    "subagents.v1",
    SETTINGS_CAP,
    "commands.v1",
    ACCESS_CAP,
    "skills.v1",
    ORCHESTRATOR_CAP,
    HOSTS_CAP,
    REGISTRY_CAP,
    "machine-policy.v1",
    "share-work.v1",
    "host-links.v1",
    "workspace.v1",
    WORKTREES_CAP,
    DELIVERY_CAP,
    crate::chat_handoff::CAP,
    "gh.v1",
    BOTS_V2_CAP,
    REMOTE_CONTROL_STATE_CAP,
    PORTS_CAP,
    SIM_CAP,
    crate::checkpoints::CHECKPOINT_CAP,
    crate::setup::SETUP_CAP,
    crate::setup::SETUP_CHECK_CAP,
    crate::setup::SETUP_FILES_CAP,
    crate::setup::IGNORED_CAP,
    crate::moves::MOVE_OPTIONS_CAP,
    crate::bots::tasks::CAP,
    crate::design::DESIGN_CAP,
];

#[test]
fn shared_desktop_capabilities_match_the_wire_contract() {
    assert_eq!(
        CAPS,
        [
            "pair.v1",
            "session-move.v1",
            "scopes.v1",
            "summary.v2",
            "host.v1",
            "open.v1",
            "names.v1",
            "retitle.v1",
            "automations.v1",
            "board.v1",
            "board-run.v1",
            "board-comments.v1",
            "board-comment-files.v1",
            "board-comment-files.v2",
            "board-pick.v1",
            "board-labels.v1",
            "locals.v1",
            "fork.v1",
            "accounts.v1",
            "subagents.v1",
            "settings.v1",
            "commands.v1",
            "access.v1",
            "skills.v1",
            "orchestrator.v1",
            "hosts.v1",
            "registry.v2",
            "machine-policy.v1",
            "share-work.v1",
            "host-links.v1",
            "workspace.v1",
            "worktrees.v1",
            "delivery.v1",
            "chat-handoff.v1",
            "gh.v1",
            "bots.v2",
            "remote-control-state.v1",
            "ports.v1",
            "sim.v1",
            "checkpoint.v1",
            "project-setup.v1",
            "project-setup-check.v1",
            "project-setup-files.v1",
            "project-ignored.v1",
            "session-move-options.v1",
            "bot.tasks.v1",
            "design.v1",
        ]
    );
}
