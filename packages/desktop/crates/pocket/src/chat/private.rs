//! Private input replaces the composer. Only metadata and a one-use handle
//! travel over the local link. A credential is never a chat draft.
use crate::{desktop::Desktop, util::now_ms};
use agents::{
    browser::Request,
    credential::{self, Lease, Session, Value},
};
use gpui_kit::{
    component::input::{Input, InputState},
    *,
};
use serde_json::json;
use std::time::{Duration, Instant};
use theme::*;

enum Destination {
    Program { argv: Vec<String>, cwd: String },
    Field { tab: u64, origin: String, field: String, kind: String },
}

enum State {
    Asking(Entity<InputState>),
    Ready(Lease),
    Expired,
}

pub(super) struct Card {
    request: Request,
    session: Session,
    destination: Destination,
    state: State,
}

impl Card {
    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Desktop>) {
        if let State::Asking(input) = &self.state {
            input.update(cx, |s, cx| s.focus(window, cx));
        } else {
            window.blur(cx);
        }
    }

    fn current(&self, agent: &agents::Summary) -> bool {
        agent.id == self.request.agent_id && agent.status != "closed" && self.session == Session::from(agent)
    }
    fn reference(&self) -> &str {
        self.request.args["secretRef"].as_str().unwrap_or_default()
    }
}

impl Desktop {
    fn private_visible(&self, agent: &str, cx: &App) -> bool {
        !self.agents.observe_only()
            && self.overlay.is_none()
            && self.caller_pane(agent, cx).is_some()
            && self.agents.get(agent).is_some_and(|s| s.status != "closed" && self.chat_shown(&s.terminal_id))
    }

    pub(crate) fn private_request(&mut self, req: Request, window: &mut Window, cx: &mut Context<Self>) {
        let out = self.outbox.local.clone();
        let refuse = || out.browser_result(&req.id, Ok(json!({"ok":false})));
        if !self.private_visible(&req.agent_id, cx) {
            return refuse();
        }
        if req.tool == "use_secret" {
            return self.use_private(req, cx);
        }
        let Some(summary) = self.agents.get(&req.agent_id) else { return refuse() };
        let session = Session::from(summary);
        if self.chats.private.get(&req.agent_id).is_some_and(|c| !matches!(c.state, State::Expired)) {
            return refuse();
        }
        self.chats.validating_private.remove(&req.agent_id);
        if let Some(command) = req.args["command"].as_array() {
            let Some(argv) = command.iter().map(|s| s.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>() else { return refuse() };
            if summary.access.as_deref() != Some("full") || !credential::valid_command(&argv) {
                return refuse();
            }
            let destination = Destination::Program { argv, cwd: summary.cwd.clone() };
            self.show_private(req, session, destination, window, cx);
            return;
        }
        let Some((tab, page)) = self.credential_page(&req.agent_id) else { return refuse() };
        let Some(url) = page.url().and_then(|url| url::Url::parse(&url).ok()) else { return refuse() };
        let origin = url.origin().ascii_serialization();
        let Some(field) = req.args["fieldRef"].as_str().map(str::to_owned) else { return refuse() };
        self.chats.validating_private.insert(req.agent_id.clone(), req.id.clone());
        cx.spawn_in(window, async move |this, cx| {
            let kind = page.private_field(&origin, &field, None).await;
            this.update_in(cx, |d, window, cx| {
                if d.chats.validating_private.get(&req.agent_id) != Some(&req.id) {
                    return;
                }
                d.chats.validating_private.remove(&req.agent_id);
                let Some(kind) = kind.filter(|_| d.credential_page(&req.agent_id).is_some_and(|(id, _)| id == tab)) else {
                    return out.browser_result(&req.id, Ok(json!({"ok":false})));
                };
                d.show_private(req, session, Destination::Field { tab, origin, field, kind }, window, cx)
            })
            .ok();
        })
        .detach();
    }

    fn show_private(&mut self, req: Request, session: Session, destination: Destination, window: &mut Window, cx: &mut Context<Self>) {
        let id = req.agent_id.clone();
        if req.expired() || !self.private_visible(&id, cx) || !self.agents.get(&id).is_some_and(|s| session == Session::from(s)) {
            return self.outbox.local.browser_result(&req.id, Ok(json!({"ok":false})));
        }
        let input = cx.new(|cx| {
            InputState::new(window, cx).masked(true).placeholder("Enter privately").validate(|text, _| text.len() <= 1024 && !text.contains(['\r', '\n', '\0']))
        });
        let ttl = Duration::from_millis(req.deadline.saturating_sub(now_ms() as u64));
        let reference = req.args["secretRef"].as_str().unwrap_or_default().to_owned();
        self.chats.private.insert(id.clone(), Card { request: req, session, destination, state: State::Asking(input.clone()) });
        if self.terminal.focused.as_ref().is_some_and(|t| self.summary(t).is_some_and(|s| s.id == id)) {
            input.update(cx, |s, cx| s.focus(window, cx));
        }
        self.private_timer(id, reference, ttl, false, cx);
        cx.notify()
    }

    fn private_timer(&self, agent: String, reference: String, ttl: Duration, ready: bool, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ttl).await;
            this.update(cx, |d, cx| {
                let Some(card) = d.chats.private.get_mut(&agent) else { return };
                let request = card.request.id.clone();
                if card.reference() != reference || matches!(card.state, State::Ready(_)) != ready {
                    return;
                }
                // Keep typing out of the normal composer if the request
                // disappears while a user is still entering the value.
                let asking = matches!(card.state, State::Asking(_));
                card.state = State::Expired;
                if asking {
                    d.outbox.local.browser_result(&request, Ok(json!({"ok":false})));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn approve_private(&mut self, id: &str, request: &str, cx: &mut Context<Self>) {
        if !self.private_visible(id, cx) {
            return;
        }
        let Some(card) = self.chats.private.get_mut(id) else { return };
        if card.request.id != request || card.request.expired() || !self.agents.get(id).is_some_and(|s| card.current(s)) {
            return;
        }
        let State::Asking(input) = &card.state else { return };
        let Some(value) = Value::new(input.read(cx).value().to_string()) else { return };
        let reference = card.reference().to_owned();
        let scope = card.request.args["scope"].as_str().unwrap_or_default().to_owned();
        card.state = State::Ready(Lease::new(reference.clone(), scope, value, Instant::now()));
        self.outbox.local.browser_result(request, Ok(json!({"ok":true})));
        self.private_timer(id.into(), reference, credential::LIFETIME, true, cx);
        cx.notify()
    }

    /// Ends `request`, whose caller has gone: an interrupted tool must not leave an actionable card behind. A value on
    /// its way to its destination isn't recalled, and answers once it is done.
    pub(crate) fn withdraw_private(&mut self, agent: &str, request: &str, cx: &mut Context<Self>) {
        let refuse = || self.outbox.local.browser_result(request, Ok(json!({"ok":false})));
        if self.chats.validating_private.get(agent).is_some_and(|id| id == request) {
            self.chats.validating_private.remove(agent);
            refuse();
        }
        if let Some(card) = self.chats.private.get_mut(agent)
            && card.request.id == request
        {
            if matches!(card.state, State::Asking(_)) {
                refuse();
            }
            card.state = State::Expired;
            cx.notify();
        }
    }

    pub(crate) fn cancel_private(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(request) = self.chats.validating_private.remove(id) {
            self.outbox.local.browser_result(&request, Ok(json!({"ok":false})));
        }
        if let Some(card) = self.chats.private.remove(id) {
            if matches!(card.state, State::Asking(_)) {
                self.outbox.local.browser_result(&card.request.id, Ok(json!({"ok":false})));
            }
            cx.notify();
        }
    }

    pub(crate) fn clear_private(&mut self, cx: &mut Context<Self>) {
        self.chats.validating_private.clear();
        for card in self.chats.private.values_mut() {
            card.state = State::Expired;
        }
        cx.notify();
    }

    pub(crate) fn prune_private(&mut self, cx: &mut Context<Self>) {
        let stale: Vec<_> =
            self.chats.private.iter().filter(|(id, card)| !self.agents.get(id).is_some_and(|s| card.current(s))).map(|(id, _)| id.clone()).collect();
        for id in stale {
            self.cancel_private(&id, cx)
        }
    }

    fn use_private(&mut self, req: Request, cx: &mut Context<Self>) {
        let out = self.outbox.local.clone();
        let refuse = || out.browser_result(&req.id, Ok(json!({"ok":false})));
        let Some(card) = self.chats.private.get_mut(&req.agent_id) else { return refuse() };
        if !self.agents.get(&req.agent_id).is_some_and(|s| card.current(s)) {
            return refuse();
        }
        let State::Ready(lease) = &mut card.state else { return refuse() };
        let reference = req.args["secretRef"].as_str().unwrap_or_default();
        let scope = req.args["scope"].as_str().unwrap_or_default();
        let Some(value) = lease.take(reference, scope, Instant::now()) else { return refuse() };
        let Some(card) = self.chats.private.remove(&req.agent_id) else { return refuse() };
        cx.notify();
        match card.destination {
            Destination::Program { argv, cwd } => {
                // Dispatch while the checked session still owns the lease.
                // After this handoff the approved program cannot be recalled.
                let delivery = cx.background_spawn(async move { value.deliver(&argv, &cwd) });
                cx.spawn(async move |_, _| {
                    let ok = delivery.await;
                    out.browser_result(&req.id, Ok(json!({"ok":ok})));
                })
                .detach();
            }
            Destination::Field { tab, origin, field, kind } => {
                let Some(page) = self.begin_private_fill(&req.agent_id, tab) else { return refuse() };
                cx.spawn(async move |this, cx| {
                    let ok = page.private_field(&origin, &field, Some((&kind, value.text()))).await.is_some();
                    drop(value);
                    // Release before acknowledging, so a page that reflects a
                    // value cannot be read back via a snapshot, log or recording.
                    this.update(cx, |d, cx| {
                        d.release_private_page(tab);
                        cx.notify()
                    })
                    .ok();
                    out.browser_result(&req.id, Ok(json!({"ok":ok})));
                })
                .detach();
            }
        }
    }

    pub(super) fn private_card(&self, id: &str, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let card = self.chats.private.get(id)?;
        let request = card.request.id.clone();
        let agent = id.to_owned();
        let cancel_label = match card.state {
            State::Expired => "Dismiss",
            State::Ready(_) => "Revoke",
            State::Asking(_) => "Cancel",
        };
        let cancel = ui::button("private-cancel", ui::Variant::Secondary, None, cancel_label).on_click(cx.listener(move |d, _: &ClickEvent, _, cx| {
            if d.chats.private.get(&agent).is_some_and(|c| c.request.id == request) {
                d.cancel_private(&agent, cx)
            }
        }));
        let mut block = div()
            .flex()
            .flex_col()
            .gap(px(9.))
            .w_full()
            .max_w(px(super::composer::MAX_WIDTH))
            .rounded(px(16.))
            .bg(SURFACE)
            .border_1()
            .border_color(SEPARATOR_STRONG)
            .p(px(16.))
            .text_size(px(13.))
            .text_color(TEXT);
        let mut actions = div().flex().items_center().justify_end().gap(px(8.)).child(cancel);
        let title = match &card.state {
            State::Asking(_) => "Private request · 45 seconds to respond",
            State::Ready(_) => "Ready for one use · expires in 60 seconds",
            State::Expired => "Request ended · input cleared",
        };
        block = block.child(div().flex().items_center().gap(px(7.)).font_weight(FontWeight::SEMIBOLD).child(icon("lock", 15., TEXT_2)).child(title));
        if let State::Asking(input) = &card.state {
            let label = card.request.args["label"].as_str().unwrap_or_default().to_owned();
            let reason = card.request.args["reason"].as_str().unwrap_or_default().to_owned();
            let (target, notice, button) = match &card.destination {
                Destination::Program { argv, cwd } => (
                    format!("{}\nIn {}", json!(argv), json!(cwd)),
                    "This local program receives one line on stdin. Only approve a trusted program. Once dispatched, it can run even if you disconnect.",
                    "Authorize run",
                ),
                Destination::Field { origin, kind, .. } => (
                    format!("{kind} · {origin}"),
                    "This site receives the value. Once sent, stopping control cannot undo the fill. You take over to finish signing in.",
                    "Allow fill",
                ),
            };
            let focused = input.read(cx).focus_handle(cx).is_focused(window);
            block = block
                .child(div().text_color(TEXT_2).child(reason))
                .child(div().font_family(MONO).p(px(9.)).rounded(px(8.)).bg(FILL_1).child(target))
                .child(div().text_size(px(12.)).text_color(TEXT_2).child(notice))
                .child(div().font_weight(FontWeight::MEDIUM).child(label))
                .child(
                    div()
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(if focused { TEXT_3 } else { SEPARATOR_STRONG })
                        .child(Input::new(input).appearance(false).p_0()),
                );
            let agent = id.to_owned();
            let request = card.request.id.clone();
            actions = actions.child(
                ui::button("private-allow", ui::Variant::Primary, None, button)
                    .on_click(cx.listener(move |d, _: &ClickEvent, _, cx| d.approve_private(&agent, &request, cx))),
            );
        }
        block = block.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(div().text_color(TEXT_3).text_size(px(12.)).child("One use · kept out of chat history"))
                .child(actions),
        );
        Some(div().flex().justify_center().px(px(20.)).pb(px(14.)).child(block))
    }
}
