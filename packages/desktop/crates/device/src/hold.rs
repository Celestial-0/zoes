//! Which agent has a device, and the user taking it over.

use crate::api;
use crate::events::{Events, KEPT_ALIVE};
use serde::Deserialize;

/// A chat whose agent uses a device.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Agent {
    pub id: String,
    pub title: String,
}

impl Agent {
    pub fn chat(&self) -> &str {
        if self.title.is_empty() { "New chat" } else { &self.title }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Hold {
    pub agent: Option<Agent>,
    /// The user has it to themselves until they give it back.
    pub taken: bool,
    /// What the agent is doing or did a moment ago, as in "Tapping Save".
    pub doing: String,
}

/// Follows `device`'s `Hold` until what it returns is dropped. `tell` runs on a background thread with each change, the
/// first one being how things stand.
pub fn watch(page: &str, device: &str, tell: impl Fn(Hold) + Send + 'static) -> Events {
    Events::open(page.to_string(), format!("api/devices/{device}/use"), Some(KEPT_ALIVE), move |hold| {
        if let Some(hold) = hold {
            tell(hold);
        }
    })
}

/// Takes the device over from its agent, once what it is doing has stopped, or gives it back.
pub fn take(page: &str, device: &str, taken: bool) -> Result<(), String> {
    let body = serde_json::json!({ "taken": taken }).to_string();
    api::call(page, "POST", &format!("api/devices/{device}/use"), body.as_bytes()).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hold_names_the_chat_or_calls_it_a_new_one() {
        let hold: Hold = serde_json::from_str(r#"{"agent":{"id":"a","title":"Fix login"},"taken":true,"doing":"Swiping"}"#).unwrap();
        assert_eq!((hold.agent.unwrap().chat(), hold.taken, hold.doing.as_str()), ("Fix login", true, "Swiping"));
        assert_eq!(serde_json::from_str::<Hold>(r#"{"agent":null,"taken":false}"#).unwrap(), Hold::default());
        assert_eq!(Agent::default().chat(), "New chat");
    }
}
