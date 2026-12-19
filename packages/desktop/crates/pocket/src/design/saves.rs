use gpui_kit::Global;
use std::collections::HashMap;

/// Where a chat's page stands on its way into the library.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Save {
    Saving,
    Saved(String),
    Failed(String),
}

/// What the page cards in chats offer: kept for this run only, as a summary of a chat carries no word of its saves.
#[derive(Default)]
pub(crate) struct Saves {
    offered: bool,
    by_call: HashMap<(String, String), Save>,
}

impl Global for Saves {}

impl Saves {
    pub(crate) fn offered(&self) -> bool {
        self.offered
    }

    pub(crate) fn offer(&mut self, offered: bool) {
        self.offered = offered;
    }

    pub(crate) fn state(&self, agent: &str, call: &str) -> Option<&Save> {
        self.by_call.get(&(agent.to_string(), call.to_string()))
    }

    /// Starts a save; false when one is under way or done, as the library holds the page already.
    pub(crate) fn begin(&mut self, agent: &str, call: &str) -> bool {
        if matches!(self.state(agent, call), Some(Save::Saving | Save::Saved(_))) {
            return false;
        }
        self.by_call.insert((agent.to_string(), call.to_string()), Save::Saving);
        true
    }

    pub(crate) fn finish(&mut self, agent: &str, call: &str, outcome: Result<String, String>) {
        let save = match outcome {
            Ok(design) => Save::Saved(design),
            Err(why) => Save::Failed(why),
        };
        self.by_call.insert((agent.to_string(), call.to_string()), save);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_saved_once_until_it_fails() {
        let mut saves = Saves::default();
        assert!(saves.begin("a1", "html_1"));
        assert!(!saves.begin("a1", "html_1"));
        saves.finish("a1", "html_1", Err("offline".into()));
        assert!(saves.begin("a1", "html_1"));
        saves.finish("a1", "html_1", Ok("d1".into()));
        assert_eq!(saves.state("a1", "html_1"), Some(&Save::Saved("d1".into())));
        assert!(!saves.begin("a1", "html_1"));
    }

    #[test]
    fn the_same_call_in_another_chat_is_its_own_page() {
        let mut saves = Saves::default();
        saves.begin("a1", "html_1");
        saves.finish("a1", "html_1", Ok("d1".into()));
        assert!(saves.begin("a2", "html_1"));
        assert_eq!(saves.state("a1", "html_1"), Some(&Save::Saved("d1".into())));
        assert_eq!(saves.state("a2", "html_1"), Some(&Save::Saving));
    }
}
