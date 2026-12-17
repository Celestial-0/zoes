use super::catalog::Setting;

pub(super) const ROWS: &[Setting] = &[Setting::switch("enable-bots", "Agents", "Bots", |s| s.bots.enabled, |s, on| s.bots.enabled = on)
    .hint("Show Bots in the sidebar to chat with bots and give them tasks")
    .effect(|d, cx| {
        d.agents.bots_enabled = d.store.bots.enabled;
        d.automations_changed(cx);
    })];
