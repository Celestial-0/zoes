use std::collections::HashMap;

/// Each chat's draft, while the one input holds a single chat's.
pub(crate) struct Drafts<T> {
    /// The agent whose chat the input holds the draft of.
    owner: Option<String>,
    parked: HashMap<String, T>,
}

impl<T> Default for Drafts<T> {
    fn default() -> Self {
        Self { owner: None, parked: HashMap::new() }
    }
}

impl<T: Default> Drafts<T> {
    /// Gives the input to `agent`'s chat; `held` takes out what the input holds now, for the chat that had it.
    /// Returns `agent`'s draft to put in, or None when its chat has the input already.
    pub(crate) fn switch(&mut self, agent: &str, held: impl FnOnce() -> T) -> Option<T> {
        if self.owner.as_deref() == Some(agent) {
            return None;
        }
        if let Some(owner) = self.owner.replace(agent.to_string()) {
            self.parked.insert(owner, held());
        }
        Some(self.parked.remove(agent).unwrap_or_default())
    }

    /// Forgets a closed chat's draft; true when the input holds it, to empty.
    pub(crate) fn close(&mut self, agent: &str) -> bool {
        self.parked.remove(agent);
        let held = self.owner.as_deref() == Some(agent);
        if held {
            self.owner = None;
        }
        held
    }

    /// Gives `from`'s draft to `to`. Returns it when `to`'s chat has the input, to put in.
    pub(crate) fn hand(&mut self, from: &str, to: &str) -> Option<T> {
        if self.owner.as_deref() == Some(from) {
            self.owner = Some(to.to_string());
            return None;
        }
        let draft = self.parked.remove(from)?;
        if self.owner.as_deref() == Some(to) {
            return Some(draft);
        }
        self.parked.insert(to.to_string(), draft);
        None
    }

    pub(crate) fn owner(&self) -> Option<&str> {
        self.owner.as_deref()
    }

    /// The draft of a chat that hasn't the input.
    pub(crate) fn parked(&self, agent: &str) -> Option<&T> {
        self.parked.get(agent)
    }

    /// The draft of a chat that hasn't the input, to edit; an empty one if it had none.
    pub(crate) fn parked_mut(&mut self, agent: &str) -> &mut T {
        self.parked.entry(agent.to_string()).or_default()
    }

    pub(crate) fn all_parked(&mut self) -> impl Iterator<Item = &mut T> {
        self.parked.values_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::Drafts;

    #[test]
    fn a_change_to_every_parked_draft_reaches_each_chat_that_has_one() {
        let mut drafts = Drafts::<String>::default();
        drafts.parked_mut("a").push('x');
        drafts.parked_mut("b").push('y');
        drafts.all_parked().for_each(String::clear);
        assert_eq!(["a", "b"].map(|c| drafts.parked(c).unwrap().as_str()), ["", ""]);
    }

    fn to(drafts: &mut Drafts<String>, input: &mut String, agent: &str) {
        if let Some(draft) = drafts.switch(agent, || std::mem::take(input)) {
            *input = draft;
        }
    }

    #[test]
    fn switching_chats_keeps_each_draft() {
        let (mut drafts, mut input) = (Drafts::default(), String::new());
        to(&mut drafts, &mut input, "a");
        input.push_str("for a");
        to(&mut drafts, &mut input, "b");
        assert_eq!(input, "", "a's text stays with a");
        assert_eq!(drafts.parked("a").map(String::as_str), Some("for a"));
        input.push_str("for b");
        to(&mut drafts, &mut input, "a");
        assert_eq!(input, "for a");
        to(&mut drafts, &mut input, "a");
        assert_eq!(input, "for a", "the chat holding the input keeps it as is");
        to(&mut drafts, &mut input, "b");
        assert_eq!(input, "for b");
    }

    #[test]
    fn text_added_to_a_chat_without_the_input_is_there_when_it_takes_it() {
        let (mut drafts, mut input) = (Drafts::default(), String::new());
        to(&mut drafts, &mut input, "a");
        drafts.parked_mut("b").push_str("@src/a.rs ");
        assert_eq!(input, "", "the chat holding the input doesn't get it");
        to(&mut drafts, &mut input, "b");
        assert_eq!(input, "@src/a.rs ");
    }

    #[test]
    fn a_closed_chat_drops_its_draft() {
        let (mut drafts, mut input) = (Drafts::default(), String::new());
        to(&mut drafts, &mut input, "a");
        input.push_str("for a");
        to(&mut drafts, &mut input, "b");
        input.push_str("for b");
        assert!(!drafts.close("a"), "the input holds b's draft");
        assert!(drafts.close("b"), "the input holds b's draft, to empty");
        assert_eq!(drafts.owner(), None);
        input.clear();
        to(&mut drafts, &mut input, "a");
        assert_eq!(input, "");
    }

    #[test]
    fn a_handed_draft_follows_the_chat_that_takes_its_place() {
        let (mut drafts, mut input) = (Drafts::default(), String::new());
        to(&mut drafts, &mut input, "a");
        input.push_str("for a");
        assert_eq!(drafts.hand("a", "b"), None, "the input keeps the text, now b's");
        assert_eq!(drafts.owner(), Some("b"));
        to(&mut drafts, &mut input, "c");
        to(&mut drafts, &mut input, "b");
        assert_eq!(input, "for a");
        to(&mut drafts, &mut input, "c");
        assert_eq!(drafts.hand("b", "c"), Some("for a".to_string()), "c holds the input, so it gets the text to put in");
    }
}
