use crate::actions::AskInSidechat;
use crate::add_to_chat::Quote;
use crate::desktop::Desktop;
use gpui_kit::base::TextSelection;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use workspace::{Place, Tab};

/// A new chat opened beside the one on screen, to ask something without sending it there.
#[derive(Default)]
pub(crate) struct Sidechat {
    /// Sidechats still being made, by create request, with what each is asked about: its composer gets it once pocketd names its agent.
    making: HashMap<String, Option<Quote>>,
    agents: HashSet<String>,
}

impl Sidechat {
    pub(crate) fn making(&mut self, request: String, quote: Option<Quote>) {
        self.making.insert(request, quote);
    }

    /// Request `request` made `agent`: a sidechat from now on when it was one, handing back its quote.
    pub(crate) fn made(&mut self, request: &str, agent: &str) -> Option<Quote> {
        let quote = self.making.remove(request)?;
        self.agents.insert(agent.to_string());
        quote
    }

    pub(crate) fn failed(&mut self, request: &str) {
        self.making.remove(request);
    }

    pub(crate) fn is(&self, agent: &str) -> bool {
        self.agents.contains(agent)
    }
}

impl Desktop {
    /// A new chat at `place`, its composer holding `quote` once it starts.
    pub(crate) fn open_sidechat(&mut self, place: Place, quote: Option<Quote>, cx: &mut Context<Self>) {
        if let Some(request) = self.new_chat_tab_with(None, place, None, cx) {
            self.chats.sidechat.making(request, quote);
        }
    }

    /// Whether terminal `t` is a sidechat's.
    pub(crate) fn is_sidechat(&self, t: &str) -> bool {
        self.summary(t).is_some_and(|a| self.chats.sidechat.is(&a.id))
    }

    /// ⌥⌘8: a new sidechat beside the focused pane's chat.
    pub(crate) fn new_sidechat(&mut self, cx: &mut Context<Self>) {
        let place = self.beside_chat(Place::Pane(Some(self.focused_pane(cx))), cx);
        self.open_sidechat(place, None, cx);
    }

    /// Asks about `text` from `agent`'s chat in a sidechat: the chat shown beside it when there is one, else a new one there.
    pub(crate) fn ask_in_sidechat(&mut self, agent: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(quote) = Quote::chat(text).filter(|_| !self.agents.observe_only()) else { return };
        let place = self.beside_chat(Place::Pane(self.chat_pane(agent, cx)), cx);
        match self.chat_at(place, cx).filter(|other| other != agent) {
            Some(other) => self.quote_in_chat(&other, text, window, cx),
            None => {
                self.chats.select.update(cx, |s, _| s.dismiss());
                TextSelection::clear(window, cx);
                self.open_sidechat(place, Some(quote), cx);
            }
        }
    }

    /// ⇧⌘L in a chat: asks about its selection in a sidechat.
    pub(crate) fn ask_selection_in_sidechat(&mut self, _: &AskInSidechat, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Term(terminal)) = self.pane_tab(self.focused_pane(cx), cx).filter(|t| matches!(t, Tab::Term(t) if self.chat_shown(t))) else {
            return;
        };
        let Some(agent) = self.summary(&terminal).map(|a| a.id.clone()) else { return };
        let text = TextSelection::selected_text(window, cx);
        self.ask_in_sidechat(&agent, &text, window, cx);
    }

    /// The pane holding `agent`'s chat.
    fn chat_pane(&self, agent: &str, cx: &App) -> Option<workspace::tree::PaneId> {
        let terminal = self.agents.get(agent)?.terminal_id.clone();
        let w = self.workspaces.read(cx).get(&self.place(cx)?)?;
        w.tree.find(|t| *t == Tab::Term(terminal.clone())).map(|(pane, _)| pane)
    }

    /// The agent whose chat pane `place` shows.
    fn chat_at(&self, place: Place, cx: &App) -> Option<String> {
        let Place::Pane(Some(pane)) = place else { return None };
        match self.workspaces.read(cx).get(&self.place(cx)?)?.tree.pane(pane)?.active()? {
            Tab::Term(t) if self.chat_shown(t) => self.summary(t).map(|a| a.id.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Sidechat;
    use crate::add_to_chat::Quote;

    #[test]
    fn a_quote_waits_for_its_sidechat_and_is_handed_over_once() {
        let mut s = Sidechat::default();
        s.making("r1".into(), Quote::chat("Found it."));
        assert_eq!(s.made("r2", "a2"), None);
        assert_eq!(s.made("r1", "a1"), Quote::chat("Found it."));
        assert_eq!(s.made("r1", "a1"), None);
    }

    #[test]
    fn only_an_agent_a_sidechat_request_made_is_a_sidechat() {
        let mut s = Sidechat::default();
        s.making("r1".into(), None);
        s.making("r2".into(), None);
        s.made("r1", "a1");
        s.made("r3", "a3");
        s.failed("r2");
        s.made("r2", "a2");
        assert!(s.is("a1"));
        assert!(!s.is("a2"));
        assert!(!s.is("a3"));
    }
}
