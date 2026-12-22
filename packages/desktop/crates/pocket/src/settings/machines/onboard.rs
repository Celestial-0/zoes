//! The Add a machine sheet past its form: pocketd's install on the new host, then its agents and their sign-ins.

use super::sheet::{Sheet, sheet};
use super::small;
use crate::fleet::onboard::{self, AgentState, Piece, View};
use crate::settings::side::OnboardSide;
use crate::settings::ssh_hosts::checklist_title;
use crate::settings::{AccountsAct, HostsAct, Settings, SettingsEvent};
use agents::hosts::Step;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use hosts::checklist::{Checklist, Mark, Outcome, label};
use i18n::{t, tf};
use theme::*;

fn step_row(id: usize, step: Step, mark: Mark) -> Div {
    step_line(("machine-add-step", id), mark, label(step))
}

/// One step of a checklist: a mark for how far it got, then what it does.
fn step_line(id: impl Into<ElementId>, mark: Mark, text: impl IntoElement) -> Div {
    let (lead, color) = match mark {
        Mark::Done | Mark::Skipped => (ui::seal(14.).into_any_element(), TEXT_2),
        Mark::Active => (spinner(id, 14., TEXT_3).into_any_element(), TEXT),
        Mark::Failed => (icon("state-failed", 14., FAILED).into_any_element(), FAILED_TEXT),
        Mark::Pending => (div().text_color(TEXT_4).child("\u{b7}").into_any_element(), TEXT_4),
    };
    div()
        .h(px(26.))
        .flex()
        .items_center()
        .gap(px(10.))
        .text_size(px(13.))
        .text_color(color)
        .child(div().w(px(16.)).flex_none().flex().justify_center().child(lead))
        .child(text)
}

fn steps(list: &Checklist) -> Div {
    let rows = list.rows().enumerate().map(|(i, (step, mark))| step_row(i, step, mark));
    let failure = match &list.outcome {
        Some(Outcome::Failed(why)) => Some(div().mt(px(6.)).pl(px(26.)).text_size(px(12.)).text_color(TEXT_2).child(why.clone())),
        _ => None,
    };
    div().flex().flex_col().children(rows).children(failure)
}

fn piece(p: Piece) -> Div {
    match p {
        Piece::Text(t) => div().child(t),
        Piece::Code(c) => div().font_family(MONO).text_size(px(11.5)).text_color(TEXT_2).child(c),
    }
}

fn lead(i: usize, provider: &'static str, state: &AgentState) -> AnyElement {
    match state {
        AgentState::Installing => spinner(("machine-add-agent-spin", i), 13., TEXT_3).into_any_element(),
        AgentState::Ready(_) => ui::seal(16.).into_any_element(),
        _ => provider_icon(provider, 16., TEXT).into_any_element(),
    }
}

impl Settings {
    pub(super) fn onboard_sheet(&self, o: &OnboardSide, at: (f32, f32), cx: &mut Context<Self>) -> Option<Div> {
        let close = |_: &mut Settings, cx: &mut Context<Settings>| cx.emit(SettingsEvent::Hosts(HostsAct::CloseAdd));
        let (id, title, body, fine, buttons) = match &o.view {
            View::Form => return None,
            View::Installing(_) => {
                let title = o.checklist.as_ref().map_or_else(|| onboard::title(&o.view, &o.name), |list| checklist_title(list, &o.name));
                let body = o.checklist.as_ref().map_or_else(|| steps(&Checklist::new(false)), steps);
                let cancel = ui::button("machine-add-cancel", ui::Variant::Secondary, None, t("Cancel"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| close(this, cx)));
                let next = ui::button("machine-add-continue", ui::Variant::Primary, None, t("Continue"));
                let next = if o.installed {
                    next.on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::Continue))))
                } else {
                    next.opacity(0.45).cursor_default()
                };
                ("machine-add-install", title, vec![body.into_any_element()], self.machine_fine_print(o), vec![cancel, next])
            }
            View::Agents(_) => {
                let rows: Vec<AnyElement> =
                    o.agents.iter().enumerate().map(|(i, (provider, state))| self.agent_row(i, provider, state, o, cx).into_any_element()).collect();
                let intro = div().text_size(px(12.)).text_color(TEXT_2).child(tf(
                    "Install the agents you\u{2019}ll run on {} and sign each in there. You can do this later in Settings \u{203a} Agents and Accounts.",
                    &[&o.name],
                ));
                let states: Vec<AgentState> = o.agents.iter().map(|(_, s)| s.clone()).collect();
                let finish = match onboard::any_ready(&states) {
                    true => ui::button("machine-add-done", ui::Variant::Primary, None, t("Done")),
                    false => ui::button("machine-add-done", ui::Variant::Secondary, None, t("Skip for now")),
                }
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::Done))));
                let list = div().flex().flex_col().children(rows);
                (
                    "machine-add-agents",
                    onboard::title(&o.view, &o.name),
                    vec![intro.into_any_element(), list.into_any_element()],
                    onboard::fine_print(&o.name),
                    vec![finish],
                )
            }
            View::SigningIn { host, provider } => {
                let body = o.sign_in.as_ref().map(|s| self.sign_in_body(&Some(host.clone()), &o.name, s, cx).into_any_element()).into_iter().collect();
                let (host, provider) = (host.clone(), provider.to_string());
                let cancel = ui::button("machine-add-signin-cancel", ui::Variant::Secondary, None, t("Cancel")).on_click(cx.listener(
                    move |_, _: &ClickEvent, _, cx| {
                        cx.emit(SettingsEvent::Accounts(AccountsAct::Cancel { host: Some(host.clone()), provider: provider.clone() }))
                    },
                ));
                ("machine-add-signin", onboard::title(&o.view, &o.name), body, String::new(), vec![cancel])
            }
        };
        Some(sheet(Sheet { id, title, body, fine, buttons }, close, at, cx))
    }

    fn machine_fine_print(&self, o: &OnboardSide) -> String {
        let latest = self.monitor.watch.series.get(&o.host).and_then(|s| s.latest());
        onboard::machine_line(&o.address, latest.map_or("", |s| s.system.as_str()), latest.map(|s| crate::settings::monitor::gb(s.mem.total)))
    }

    fn agent_row(&self, i: usize, provider: &'static str, state: &AgentState, o: &OnboardSide, cx: &mut Context<Self>) -> Div {
        let id = |what: &str| SharedString::from(format!("machine-add-agent-{what}-{provider}"));
        let action = match state {
            AgentState::Missing | AgentState::Failed(_) => Some(
                small(id("install"), ui::Variant::Secondary, t("Install"))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::InstallAgent(provider))))),
            ),
            AgentState::Installing => Some(
                small(id("cancel"), ui::Variant::Secondary, t("Cancel"))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::CancelAgentInstall(provider))))),
            ),
            AgentState::SignedOut => Some(
                small(id("sign-in"), ui::Variant::Primary, t("Sign in"))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::SignInAgent(provider))))),
            ),
            AgentState::Checking | AgentState::Ready(_) => None,
        };
        let failed = matches!(state, AgentState::Failed(_));
        let line = onboard::row_line(provider, state, &o.name);
        div()
            .py(px(10.))
            .flex()
            .items_center()
            .gap(px(12.))
            .when(i > 0, |d| d.border_t_1().border_color(HAIRLINE))
            .child(div().w(px(16.)).flex_none().flex().justify_center().child(lead(i, provider, state)))
            .child(
                div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().text_size(px(13.)).text_color(TEXT).child(provider_name(provider))).child(
                    div().flex().flex_wrap().text_size(px(12.)).text_color(if failed { FAILED_TEXT } else { TEXT_3 }).children(line.into_iter().map(piece)),
                ),
            )
            .children(action)
    }
}
