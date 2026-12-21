//! The page pocketd serves to show and drive this machine's devices and simulators, from `sim.open`.

use crate::Event;
use crate::ids::{NEXT, SIM};
use crate::outbox::Outbox;
use serde::Deserialize;
use serde_json::json;
use std::sync::atomic::Ordering;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Frame {
    id: String,
    url: String,
    message: String,
}

pub(super) fn decode(kind: &str, raw: &str) -> Option<Event> {
    if !matches!(kind, "sim.opened" | "error") {
        return None;
    }
    let f: Frame = serde_json::from_str(raw).ok()?;
    match kind {
        "sim.opened" => Some(Event::SimOpened(Ok(f.url))),
        "error" if f.id.starts_with(SIM) => Some(Event::SimOpened(Err(f.message))),
        _ => None,
    }
}

impl Outbox {
    /// Asks pocketd for the Simulator's page; `Event::SimOpened` answers.
    pub fn sim_open(&self) {
        let _ = self.0.send(json!({"type": "sim.open", "id": format!("{SIM}{}", NEXT.fetch_add(1, Ordering::Relaxed))}));
    }
}
