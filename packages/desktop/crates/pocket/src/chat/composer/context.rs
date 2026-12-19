use super::queue::{control, surface};
use super::{ChatBoxEvent, ComposerState, close_menu};
use crate::composer::model_menu::Entry;
use crate::desktop::Desktop;
use agents::chat_handoff::Preview;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;
use theme::*;

pub(super) const TRANSFERRING: &str = "Transferring context…";

/// Lives alongside the draft, never in the transcript or the shared prompt input.
pub(super) struct Transfer {
    source: String,
    from: String,
    pub(super) provider: String,
    model: String,
    pub(super) name: String,
    loading: Option<String>,
    preview: Option<Preview>,
    error: Option<String>,
    open: bool,
    sending: Option<(String, String)>,
    editor: Entity<TextareaState>,
    // Cache the editable content on change. Reading the input materializes
    // its entire rope, which must not happen on every window redraw.
    body: SharedString,
    details: bool,
    _subscription: Subscription,
}

impl Transfer {
    pub(super) fn sending(&self) -> bool {
        self.sending.is_some()
    }

    pub(super) fn blocked(&self) -> bool {
        self.sending() || self.loading.is_some() || self.error.is_some() || self.preview.as_ref().is_none_or(|p| !p.accepts(&self.body))
    }
}

fn supported(agent: &agents::Summary, provider: &str, caps: &[String]) -> bool {
    agent.chat_only
        && agent.bot.is_none()
        && agent.relationship != "subagent"
        && agent.provider != provider
        && agents::providers::get(&agent.provider).is_some()
        && agents::providers::get(provider).is_some()
        && caps.iter().any(|s| s == agents::chat_handoff::CAP)
        && caps.iter().any(|s| s == "delivery.v1")
        && agent.provider_session_id.as_deref().is_some_and(|id| !id.is_empty())
}

impl Desktop {
    pub(super) fn select_context(&mut self, id: &str, entry: &Entry, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.agents.get(id) else { return };
        let (host, _) = hosts::session::untag(id);
        let caps = host.map_or(self.agents.caps.as_slice(), |host| self.agents.machine_caps.get(host).map_or(&[][..], Vec::as_slice));
        if !self.agents.owner() || !supported(agent, &entry.provider, caps) {
            self.chats.composer.update(cx, |c, _| c.transfers.remove(id));
            return self.switch_chat_agent(id, entry.provider.clone(), entry.value.clone(), cx);
        }
        let from = crate::status::model_or_agent(agent);
        let source = agent.provider.clone();
        let Some(loading) = self.outbox.preview_context(id, &entry.provider, &entry.value) else {
            self.fail("Reconnect to the chat’s machine to switch providers", cx);
            return cx.notify();
        };
        self.chats.composer.update(cx, |c, cx| {
            // Changing models on the proposed destination keeps any manual edit.
            if let Some(h) = c.transfers.get_mut(id)
                && h.provider == entry.provider
                && h.source == source
            {
                h.model = entry.value.clone();
                h.name = entry.label.clone();
                h.loading = Some(loading);
                h.error = None;
                return cx.notify();
            }
            let editor = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder("No history will be sent. Add notes here or reset the selection.")
                    .auto_grow(3, 8)
                    .submit_on_enter(false)
            });
            let key = id.to_string();
            let subscription = cx.subscribe(&editor, move |this, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change)
                    && let Some(t) = this.transfers.get_mut(&key)
                    && t.editor == input
                {
                    t.body = input.read(cx).value();
                    cx.notify();
                }
            });
            c.transfers.insert(
                id.into(),
                Transfer {
                    source,
                    from,
                    provider: entry.provider.clone(),
                    model: entry.value.clone(),
                    name: entry.label.clone(),
                    loading: Some(loading),
                    preview: None,
                    error: None,
                    open: false,
                    sending: None,
                    editor,
                    body: SharedString::default(),
                    details: false,
                    _subscription: subscription,
                },
            );
        });
        close_menu(self, cx);
    }

    pub(super) fn refresh_context(&self, id: &str, cx: &mut Context<Self>) {
        self.chats.composer.update(cx, |c, cx| {
            let Some(h) = c.transfers.get_mut(id) else { return };
            if h.sending() {
                return;
            }
            h.loading = self.outbox.preview_context(id, &h.provider, &h.model);
            h.error = h.loading.is_none().then(|| "Reconnect to the chat’s machine to refresh".into());
            h.open = true;
            h.details = false;
            cx.notify();
        });
    }

    pub(crate) fn context_prepared(&mut self, request: &str, result: Result<Preview, String>, window: &mut Window, cx: &mut Context<Self>) {
        self.chats.composer.update(cx, |c, cx| {
            let Some(h) = c.transfers.values_mut().find(|h| h.loading.as_deref() == Some(request)) else { return };
            h.loading = None;
            match result {
                Ok(p) => {
                    // Refresh must never overwrite notes the user typed.
                    let edited = h.preview.as_ref().is_some_and(|old| old.context != h.body);
                    if !edited {
                        h.body = p.context.clone().into();
                        h.editor.update(cx, |s, cx| s.set_value(h.body.clone(), window, cx));
                    }
                    h.preview = Some(p);
                }
                Err(reason) => h.error = Some(reason),
            }
            cx.notify();
        });
        cx.notify();
    }

    pub(super) fn send_context(&mut self, agent: &str, text: &str, busy: bool, cx: &mut Context<Self>) {
        if busy || !self.agents.queues.of(agent).is_empty() || self.chats.editing.contains_key(agent) || self.move_of(agent).is_some_and(|m| m.waiting()) {
            self.fail("Finish the current turn, queue or move before switching providers", cx);
            return cx.notify();
        }
        if chat::slash(text).is_some() {
            self.fail("Send a message to switch providers before using a slash command", cx);
            return cx.notify();
        }
        self.chats.composer.update(cx, |c, cx| {
            let Some(h) = c.transfers.get_mut(agent) else { return };
            if h.blocked() {
                h.open = true;
                return cx.notify();
            }
            let Some(p) = &h.preview else { return };
            // Read the authoritative field at send time, even if its change event is still queued.
            let body = h.editor.read(cx).value();
            if !p.accepts(&body) {
                h.open = true;
                return cx.notify();
            }
            let Some(request) = self.outbox.handoff(agent, &h.provider, &h.model, &p.revision, &body, text) else {
                h.error = Some("Reconnect to the chat’s machine to send".into());
                return cx.notify();
            };
            let original = c.draft.prompt(c.input.read(cx).value().as_ref());
            h.sending = Some((request, original));
            h.open = false;
            cx.notify();
        });
        cx.notify();
    }

    pub(crate) fn settle_context(&mut self, agent: &str, request: &str, error: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.chats.composer.update(cx, |c, cx| {
            let h = c.transfers.get_mut(agent)?;
            if !h.sending.as_ref().is_some_and(|(id, _)| id == request) {
                return None;
            }
            let (_, sent) = h.sending.take()?;
            if let Some(reason) = error {
                h.error = Some(reason.into());
                h.open = true;
                cx.notify();
                return None;
            }
            let h = c.transfers.remove(agent)?;
            // The user may have typed the next prompt, or switched tabs, while waiting.
            if c.holds(agent) {
                if c.draft.prompt(c.input.read(cx).value().as_ref()) == sent {
                    c.draft.sent(false);
                    c.input.update(cx, |s, cx| s.set_value("", window, cx));
                }
            } else if c.drafts.parked(agent).is_some_and(|(t, d)| d.prompt(t) == sent) {
                let (text, draft) = c.drafts.parked_mut(agent);
                text.clear();
                draft.sent(false);
            }
            cx.notify();
            Some((h.provider, h.model))
        });
        if let Some((provider, model)) = picked {
            self.model_used(&provider, &model, cx)
        }
    }
}

impl ComposerState {
    pub(super) fn context_card(&self, agent: &str, cx: &mut Context<Self>) -> Option<Div> {
        let h = self.transfers.get(agent)?;
        let action = |key: &str, label: &'static str| control(format!("handoff-{agent}-{key}"), label).px(px(6.)).text_color(TEXT_2).child(label);
        let working = h.sending() || h.loading.is_some();
        let status = if h.sending() {
            TRANSFERRING
        } else if h.loading.is_some() {
            "Preparing context…"
        } else if h.error.is_some() {
            "Review needed"
        } else {
            "Handoff"
        };
        let mark = working.then(|| {
            if cx.reduce_motion() {
                gradient_still(13.).into_any_element()
            } else {
                let id = SharedString::from(format!("handoff-progress-{agent}"));
                ui::own_view(id.clone(), move || gradient_spinner(id.clone(), 13.).into_any_element()).into_any_element()
            }
        });
        let mut head = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .text_color(TEXT_3)
            .children(mark)
            .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(status))
            .child(div().w(px(4.)))
            .child(provider_icon(&h.source, 14., TEXT_3))
            .child(div().min_w_0().truncate().child(h.from.clone()))
            .child(icon("arrow-right", 12., TEXT_3))
            .child(provider_icon(&h.provider, 14., TEXT_3))
            .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).text_color(TEXT).child(h.name.clone()))
            .child(div().flex_1());
        if h.sending() {
            return Some(surface().child(head));
        }
        let id = agent.to_string();
        if h.preview.is_some() {
            let a = id.clone();
            head = head.child(action("view", if h.open { "Hide" } else { "Review & edit" }).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if let Some(t) = this.transfers.get_mut(&a) {
                    t.open = !t.open;
                    if !t.open {
                        this.input.update(cx, |s, cx| s.focus(window, cx))
                    }
                    cx.notify();
                }
            })));
        }
        if h.error.is_some() {
            let a = id.clone();
            head = head
                .child(action("refresh", "Refresh").on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(ChatBoxEvent::RefreshContext(a.clone())))));
        }
        let a = id.clone();
        let cancel = ui::icon_button_sized(SharedString::from(format!("handoff-{agent}-undo")), "x", 24., TEXT_3)
            .tooltip(|window, cx| Tooltip::new("Cancel handoff").build(window, cx))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.transfers.remove(&a);
                this.input.update(cx, |s, cx| s.focus(window, cx));
                cx.notify();
            }));
        head = head.child(cancel);
        let mut card = surface().text_size(px(12.)).child(head);
        if let Some(why) = &h.error {
            card = card.child(div().text_color(TEXT_2).child(why.clone()))
        }
        let Some(p) = &h.preview else { return Some(card) };
        let body = h.body.as_ref();
        let edited = body != p.context;
        let note = if !p.accepts(body) {
            format!("Context too large · {} / {} bytes", body.len(), p.limit)
        } else if body.trim().is_empty() {
            "No additional history will be sent".into()
        } else {
            format!(
                "{}{} · ~{} tokens",
                if edited { "Edited · " } else { "" },
                if p.resume { "Only new context" } else { "New session" },
                body.len().div_ceil(4)
            )
        };
        if !h.open {
            if edited || !p.accepts(body) {
                card = card.child(div().text_color(TEXT_2).child(note))
            }
            return Some(card);
        }
        let account = if p.account.is_empty() { "Built-in account" } else { &p.account };
        let stats = format!("{note} · {account}");
        let mut bar = div().flex().items_center().text_color(TEXT_3).child(div().flex_1().min_w_0().truncate().child(stats));
        let a = id.clone();
        bar = bar.child(action("details", if h.details { "Back to edit" } else { "Details" }).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if let Some(h) = this.transfers.get_mut(&a) {
                h.details = !h.details;
                cx.notify()
            }
        })));
        if h.details {
            let strategy = if p.resume {
                "The destination keeps its previous conversation. Only the additional text in the editor is shared."
            } else {
                "The destination opens a new session in this worktree."
            };
            let content = if body.trim().is_empty() {
                "Only your current message and its attachments will be sent."
            } else {
                "The edited text is enclosed as read-only history before your current message. Clearing the editor sends no additional history."
            };
            let note = format!(
                "{strategy} {content}\n\nSuggested history · {} included · {} omitted for space · {} shortened · {} redacted · {} excluded.\n\nFile paths are references. Raw tool output, private reasoning and nested agent messages are excluded. Review your text for secrets before sending.",
                p.included, p.omitted, p.clipped, p.redacted, p.excluded
            );
            return Some(card.child(bar).child(div().py(px(6.)).text_color(TEXT_2).line_height(px(18.)).child(note)));
        }
        let a = id.clone();
        bar = bar.child(action("clear", "Clear").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            if let Some(h) = this.transfers.get_mut(&a) {
                h.body = SharedString::default();
                h.editor.update(cx, |s, cx| s.set_value("", window, cx));
                cx.notify();
            }
        })));
        bar = bar.child(action("reset", "Reset").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            if let Some(h) = this.transfers.get_mut(&id)
                && let Some(p) = &h.preview
            {
                h.body = p.context.clone().into();
                h.editor.update(cx, |s, cx| s.set_value(h.body.clone(), window, cx));
                cx.notify();
            }
        })));
        let details = if edited {
            "Only this edited context will accompany your message. The original chat stays intact.".to_string()
        } else {
            format!("{} included · {} omitted for space · {} shortened. Edit above to choose what to share.", p.included, p.omitted, p.clipped)
        };
        Some(
            card.child(bar)
                .child(
                    div()
                        .my(px(5.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(SEPARATOR)
                        .bg(COMPOSER_SURFACE)
                        .child(Textarea::new(&h.editor).appearance(false).text_size(px(13.)).line_height(px(19.))),
                )
                .child(div().text_color(TEXT_3).child(details)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::supported;
    #[test]
    fn managed_chats_with_receipts_can_switch_to_any_other_known_provider() {
        let caps = vec!["delivery.v1".into(), agents::chat_handoff::CAP.into()];
        let mut a =
            agents::Summary { id: "a".into(), provider: "claude".into(), chat_only: true, provider_session_id: Some("native".into()), ..Default::default() };
        assert!(supported(&a, "codex", &caps));
        assert!(!supported(&a, "codex", &[]));
        for target in agents::providers::IDS {
            assert_eq!(supported(&a, target, &caps), target != "claude");
        }
        assert!(!supported(&a, "unknown", &caps));
        a.id = "host/a".into();
        assert!(supported(&a, "codex", &caps));
        a.id = "a".into();
        a.chat_only = false;
        assert!(!supported(&a, "codex", &caps));
    }
}
