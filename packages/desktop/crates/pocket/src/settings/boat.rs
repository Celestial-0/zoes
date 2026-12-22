//! Settings › Machines' Boat section: the account and its machines, or the button that signs in to Boat.

use super::catalog::Setting;
use super::machines::{self, small};
use super::{HostsAct, Settings, SettingsEvent, row};
use agents::hosts::Link;
use gpui_kit::*;
use i18n::{t, tf};
use theme::*;

/// What a Boat machine's row says under its name: what it is doing, then how many sessions are on it; none for a link
/// the row's own wording covers.
pub(super) fn machine_line(link: Option<&Link>, sessions: usize, working: bool) -> Option<String> {
    let state = match link {
        Some(Link::Online { .. }) if working => "Working",
        Some(Link::Online { .. }) => "Idle \u{b7} sleeps soon",
        Some(Link::Asleep) => "Asleep \u{b7} wakes on use",
        Some(Link::Connecting | Link::Waking) => return Some(t("Waking\u{2026}").into()),
        _ => return None,
    };
    Some(match sessions {
        0 => t(state).to_string(),
        1 => tf("{} \u{b7} 1 session", &[t(state)]),
        n => tf("{} \u{b7} {} sessions", &[t(state), &n.to_string()]),
    })
}

impl Settings {
    /// The Boat row the search lists: Sign in, or the account and its buttons.
    pub(super) fn boat_row(&mut self, setting: &'static Setting, cx: &mut Context<Self>) -> Div {
        let Some(side) = &self.side.boat else {
            return row(t(setting.label), Some("Update Zoes\u{2019}s background service to make Boat machines"), div());
        };
        match side.account.as_ref().filter(|a| a.connected) {
            None => row(t(setting.label), setting.hint, self.boat_sign_in_button(cx)),
            Some(_) => row(t(setting.label), setting.hint, div().flex().gap(px(8.)).child(self.boat_new_button(cx)).child(self.boat_disconnect_button(cx))),
        }
    }

    fn boat_sign_in_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        small("boat-sign-in", ui::Variant::Primary, t("Sign in with Boat"))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::OpenBoat))))
    }

    fn boat_new_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        small("boat-create", ui::Variant::Secondary, t("New machine"))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::OpenBoat))))
    }

    fn boat_disconnect_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        small("boat-disconnect", ui::Variant::Ghost, t("Disconnect"))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::BoatDisconnect))))
    }

    /// Settings › Machines' Boat section, under the machines table: its heading with the account, then a table of
    /// its machines (`rows`, already blocks); signed out, the heading offers Sign in and the table says what Boat is.
    pub(super) fn boat_section(&mut self, rows: Vec<Div>, cx: &mut Context<Self>) -> Option<Div> {
        let account = self.side.boat.as_ref()?.account.clone().filter(|a| a.connected);
        let connected = account.is_some();
        let facts = account.as_ref().map(|a| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(TEXT_3)
                .children(a.account.clone().or(a.plan.clone()))
                .children(a.trial.then(|| ui::tag(t("Free trial").to_string())))
                .children(a.balance.map(|b| tf("${} left", &[&format!("{b:.2}")])))
        });
        let buttons = match account {
            Some(_) => div().flex().gap(px(8.)).child(self.boat_new_button(cx)).child(self.boat_disconnect_button(cx)),
            None => div().child(self.boat_sign_in_button(cx)),
        };
        let head = div()
            .mb(px(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon("boat", 16., TEXT_2))
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child("Boat"))
            .children(facts)
            .child(div().flex_1())
            .child(buttons);
        let empty = t(if connected { "No Boat machines yet." } else { "Cloud machines that sleep when idle. You pay Boat directly." });
        Some(div().flex().flex_col().child(head).child(machines::provider_panel(rows, empty)))
    }
}

#[cfg(test)]
mod tests {
    use super::machine_line;
    use agents::hosts::Link;

    fn online() -> Link {
        Link::Online { version: "1".into(), uptime: 1 }
    }

    #[test]
    fn an_idle_machine_sleeps_soon_and_a_sleeping_one_wakes_on_use() {
        assert_eq!(machine_line(Some(&online()), 1, false).as_deref(), Some("Idle \u{b7} sleeps soon \u{b7} 1 session"));
        assert_eq!(machine_line(Some(&Link::Asleep), 0, false).as_deref(), Some("Asleep \u{b7} wakes on use"));
        assert_eq!(machine_line(Some(&Link::Asleep), 3, false).as_deref(), Some("Asleep \u{b7} wakes on use \u{b7} 3 sessions"));
    }

    #[test]
    fn a_machine_at_work_says_working_with_its_sessions() {
        assert_eq!(machine_line(Some(&online()), 2, true).as_deref(), Some("Working \u{b7} 2 sessions"));
        assert_eq!(machine_line(Some(&Link::Waking), 0, false).as_deref(), Some("Waking\u{2026}"));
        assert_eq!(machine_line(Some(&Link::Unknown), 0, false), None);
    }
}
