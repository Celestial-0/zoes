use super::{ChatBoxEvent, ComposerState};
use crate::composer::Menu;
use crate::desktop::Desktop;
use crate::modals::new_session::machine::Machine;
use agents::Summary;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

pub(crate) struct HostChip {
    agent: String,
    current: String,
    machine: Machine,
    machines: Vec<(Machine, bool)>,
    working: bool,
    name: String,
}

#[derive(Clone)]
pub(crate) enum Move {
    To(String),
    ToBoat(String),
    Start(String, bool),
    AddHost,
}

pub(super) fn mode(tree: Option<&git::Worktree>) -> &'static str {
    if tree.is_some_and(|t| !t.main) { "Worktree" } else { "Local" }
}

impl Desktop {
    pub(super) fn chat_host_chip(&self, agent: &Summary, _cx: &App) -> Option<HostChip> {
        let host = hosts::split(&agent.cwd).0;
        let current = crate::handoff::machine_of(&agent.cwd).0.to_string();
        let destinations = self.destinations(&current);
        let can_move = self.can_hand_off() && self.fleet.cloud.plan.direct(&current).is_none();
        let project = self.project_of(&agent.cwd, &self.store.projects).map(String::as_str);
        let machines = self
            .composer_machines(project)
            .into_iter()
            .map(|mut m| {
                if m.id.is_empty() {
                    m.id = crate::handoff::THIS_MAC.into();
                }
                m.enabled = can_move && destinations.contains(&m.id) && m.reach == project::start::Reach::Online;
                let boat = self.is_boat(&m.id);
                (m, boat)
            })
            .collect();
        Some(HostChip {
            agent: agent.id.clone(),
            current,
            machine: self.composer_machine(host, project),
            machines,
            working: agent.status == "working" || agent.status == "needsYou",
            name: self.agent_name(&agent.provider),
        })
    }

    pub(super) fn on_move(&mut self, agent: &str, m: &Move, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.agents.get(agent).map(|a| crate::handoff::machine_of(&a.cwd).0).unwrap_or_default();
        match m {
            Move::Start(host, now) => self.begin_move(agent, host, *now, cx),
            Move::To(host) if host != current => self.open_handoff(agent, Some(host.clone()), window, cx),
            Move::ToBoat(host) if host != current => self.move_to_boat(agent, host, window, cx),
            Move::AddHost => self.show_hosts(window, cx),
            _ => {}
        }
    }
}

impl ComposerState {
    pub(super) fn offline_machine(&self, host: &str, n: &crate::machine_notice::Note, cx: &mut Context<Self>) -> Div {
        let actions = n.actions.iter().enumerate().map(|(i, action)| {
            let (host, action) = (host.to_string(), *action);
            ui::button(("chat-reconnect", i), if i == 0 && n.actions.len() > 1 { ui::Variant::Ghost } else { ui::Variant::Secondary }, None, action.label())
                .h(px(26.))
                .text_size(px(12.5))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(ChatBoxEvent::Machine { host: host.clone(), action })))
        });
        div()
            .mt(px(10.))
            .flex()
            .items_center()
            .gap(px(9.))
            .text_size(px(13.))
            .text_color(TEXT_2)
            .child(if n.connecting { spinner("chat-connecting", 13., TEXT_3).into_any_element() } else { icon("server", 15., TEXT_3).into_any_element() })
            .child(div().flex_1().child(crate::machine_notice::line(n.text.clone(), n.failed)))
            .children(actions)
            .when(n.connecting, |d| d.child("Connecting…"))
    }

    pub(super) fn host_chip(&self, chip: &HostChip, cx: &mut Context<Self>) -> Div {
        let open = self.draft.menu == Some(Menu::Host);
        let m = &chip.machine;
        let trigger = ui::popover_trigger(
            ui::menu_chip("chat-host", open).child(icon(m.glyph, 14., m.tint.map_or(TEXT_2.into(), |c| Hsla::from(rgb(c))))).child(m.name.clone()).child(icon(
                "chevron-down",
                11.,
                TEXT_4,
            )),
            open,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.draft.toggle(Menu::Host);
                cx.notify();
            }),
        );
        let menu = open.then(|| self.host_menu(chip, cx));
        div().relative().flex_none().child(trigger).children(menu)
    }

    fn host_menu(&self, chip: &HostChip, cx: &mut Context<Self>) -> Div {
        if let Some(target) = self.move_target.as_ref().and_then(|id| chip.machines.iter().find(|(m, _)| &m.id == id).map(|(m, _)| m)) {
            let mut rows = vec![
                ui::menu_label(&format!("Move to {}", target.name)).into_any_element(),
                div()
                    .px(px(10.))
                    .py(px(7.))
                    .text_size(px(13.))
                    .text_color(TEXT_2)
                    .child(format!("{} is still working.", chip.name.trim_end_matches(" Code")))
                    .into_any_element(),
            ];
            for (i, (label, glyph, now)) in [("Move when it finishes ⏎", "clock", false), ("Stop it and move now", "bolt", true)].into_iter().enumerate() {
                let agent = chip.agent.clone();
                let machine = target.id.clone();
                rows.push(
                    ui::menu_row(("move-choice", i), glyph, label, None)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.close_menu(cx);
                            cx.emit(ChatBoxEvent::Move { agent: agent.clone(), to: Move::Start(machine.clone(), now) });
                        }))
                        .into_any_element(),
                );
            }
            rows.push(ui::menu_divider().into_any_element());
            rows.push(
                ui::menu_row("move-other", "arrow-left", "Other machines", None)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.move_target = None;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            return self.move_popover(rows, cx);
        }
        let mut rows = vec![ui::menu_label("Move to").into_any_element()];
        for (i, (m, boat)) in chip.machines.iter().enumerate() {
            let current = m.id == chip.current;
            let detail = if m.reach != project::start::Reach::Online {
                "offline".to_string()
            } else if current {
                "Runs here now".into()
            } else {
                if m.detail == "No zoes yet" { "No zoes yet".into() } else { "Has zoes".into() }
            };
            let row = div()
                .id(("chat-machine", i))
                .px(px(10.))
                .py(px(7.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(icon(m.glyph, 15., m.tint.map_or(TEXT_2.into(), |c| Hsla::from(rgb(c)))))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().text_size(px(13.5)).text_color(TEXT).child(m.name.clone()))
                        .child(div().text_size(px(12.)).text_color(TEXT_3).child(detail)),
                )
                .when(current, |d| d.child(icon("check", 14., TEXT_2)));
            let row = if m.enabled {
                let working = chip.working;
                let machine = m.id.clone();
                let agent = chip.agent.clone();
                let to = if *boat { Move::ToBoat(m.id.clone()) } else { Move::To(m.id.clone()) };
                row.cursor_pointer().hover(|d| d.bg(FILL_2)).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if working {
                        this.move_target = Some(machine.clone());
                        cx.notify();
                    } else {
                        this.close_menu(cx);
                        cx.emit(ChatBoxEvent::Move { agent: agent.clone(), to: to.clone() });
                    }
                }))
            } else {
                row.when(!current, |d| d.opacity(0.42)).cursor_default()
            };
            rows.push(row.into_any_element());
        }
        rows.push(ui::menu_divider().into_any_element());
        let agent = chip.agent.clone();
        rows.push(
            ui::menu_row("chat-host-add", "plus", "Add a machine…", None)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.close_menu(cx);
                    cx.emit(ChatBoxEvent::Move { agent: agent.clone(), to: Move::AddHost });
                }))
                .into_any_element(),
        );
        self.move_popover(rows, cx)
    }

    fn move_popover(&self, rows: Vec<AnyElement>, cx: &mut Context<Self>) -> Div {
        let pop = ui::pop(div().id("chat-host-menu"))
            .w(px(290.))
            .p(px(5.))
            .flex()
            .flex_col()
            .occlude()
            .children(rows)
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_menu(cx)));
        div().absolute().top(px(-6.)).left_0().child(
            deferred(anchored().anchor(Anchor::BottomLeft).snap_to_window_with_margin(px(8.)).child(ui::menu_in("chat-host-menu-in", pop))).with_priority(1),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::mode;

    fn tree(main: bool) -> git::Worktree {
        git::Worktree { path: "/code/app".into(), branch: "main".into(), main, made: false, created: None }
    }

    #[test]
    fn a_session_in_a_worktree_of_its_own_reads_worktree_and_one_in_the_projects_checkout_reads_local() {
        assert_eq!(mode(Some(&tree(false))), "Worktree");
        assert_eq!(mode(Some(&tree(true))), "Local");
        assert_eq!(mode(None), "Local", "a folder no tracked tree holds");
    }
}
