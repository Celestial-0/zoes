use super::{Board, BoardEvent, Menu, can_review};
use crate::composer::launch::{access_choices, access_color, access_shown};
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use ui::Variant;

impl Board {
    fn launch_trigger(&self, id: &'static str, menu: Menu, content: impl IntoElement, props: bool, cx: &mut Context<Self>) -> Div {
        let open = self.launch.menu == Some(menu);
        let chip = ui::button(id, if props { Variant::Secondary } else { Variant::Ghost }, None, content).px(px(9.)).rounded(px(if props { 10. } else { 16. }));
        let button = div().relative().child(ui::popover_trigger(
            chip,
            open,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| this.open_launch_picker(menu, window, cx)),
        ));
        button.children(open.then(|| {
            let panel = self.launch_picker(menu, cx);
            match menu {
                Menu::Checkout | Menu::Base => ui::dropdown(36., panel),
                _ => div()
                    .absolute()
                    .bottom(relative(1.))
                    .left_0()
                    .child(deferred(anchored().anchor(Anchor::BottomLeft).snap_to_window_with_margin(px(8.)).child(panel)).with_priority(2)),
            }
        }))
    }

    fn open_launch_picker(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        if self.launch.menu == Some(menu) {
            return self.finish_launch_picker(window, cx);
        }
        self.launch.menu = Some(menu);
        self.launch.search.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.set_placeholder(menu.label(), window, cx);
            s.focus(window, cx);
        });
        if menu == Menu::Model {
            for agent in &self.launch.side.agents {
                cx.emit(BoardEvent::LaunchModels(agent.id.to_string()));
            }
        }
        cx.notify();
    }

    pub(super) fn finish_launch_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.launch.close_menu();
        self.launch.message.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub(super) fn pick_launch_pr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.launch.search.read(cx).value().trim().to_string();
        if valid_pr(&value) {
            self.launch.choices.pr = value;
            self.finish_launch_picker(window, cx);
        }
    }

    pub(super) fn launch_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let launch = &self.launch;
        let pick = &launch.choices.pick;
        let agent = launch.side.agents.iter().find(|a| a.id == pick.provider);
        let name = launch
            .side
            .models
            .iter()
            .find(|m| m.provider == pick.provider && m.value == pick.model)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| if pick.model.is_empty() { self.agent_name(&pick.provider) } else { pick.model.clone() });
        let model = div()
            .flex()
            .items_center()
            .gap(px(7.))
            .text_color(TEXT)
            .child(provider_icon(&pick.provider, 16., TEXT))
            .child(name)
            .children((!pick.effort.is_empty()).then(|| div().text_color(TEXT_3).child(crate::models::effort_label(&pick.effort))))
            .child(icon("chevron-down", 10., TEXT_3));
        let locked = agent.is_some_and(|a| a.never_asks);
        let access = if locked { "full" } else { pick.access.as_str() };
        let access_label = div()
            .flex()
            .items_center()
            .gap(px(7.))
            .text_color(access_color(access))
            .child(icon("shield", 14., access_color(access)))
            .child(access_shown(access, launch.side.default_access))
            .children((!locked).then(|| icon("chevron-down", 10., access_color(access))));
        let access = if locked || !launch.side.enabled {
            div().child(div().id("board-launch-locked-access").h(px(32.)).px(px(8.)).flex().items_center().child(access_label).when(locked, |d| {
                d.tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(i18n::t("This agent never asks before it acts, so it always runs with full access."))
                        .build(window, cx)
                })
            }))
        } else {
            self.launch_trigger("board-launch-access", Menu::Access, access_label, false, cx)
        };
        let can_plan = launch.side.enabled && agent.is_some_and(|a| a.plan);
        let plan = ui::button("board-launch-plan", if launch.choices.plan { Variant::Secondary } else { Variant::Ghost }, Some("list"), i18n::t("Plan"))
            .px(px(8.))
            .when(!can_plan, |d| d.opacity(0.45).cursor_default())
            .when(can_plan, |d| {
                d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.launch.choices.plan = !this.launch.choices.plan;
                    cx.notify();
                }))
            });
        let can_pr = launch.side.enabled && !launch.choices.local && launch.attachments.len() == 1 && !launch.attachments[0].reused;
        let pr = self.launch_trigger("board-launch-pr", Menu::Pr, icon("pull-request", 16., TEXT_2), false, cx);
        let attach = self.launch_trigger("board-launch-attach", Menu::Attach, icon("plus", 17., TEXT_2), false, cx);
        let send = ui::button("board-review-send", Variant::Primary, None, icon("arrow-up", 14., ON_TEXT))
            .size(px(32.))
            .p_0()
            .justify_center()
            .when(!launch.ready(cx), |d| d.opacity(0.45).cursor_default())
            .when(launch.ready(cx), |d| d.on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::FinishReview(true)))));
        let model = if launch.side.enabled {
            self.launch_trigger("board-launch-model", Menu::Model, model, false, cx)
        } else {
            div().h(px(32.)).px(px(8.)).flex().items_center().child(model)
        };
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(model)
            .child(access)
            .child(plan)
            .child(div().flex_1())
            .children(can_pr.then_some(pr))
            .child(attach)
            .child(send)
    }

    pub(super) fn launch_properties(&self, cx: &mut Context<Self>) -> Div {
        let launch = &self.launch;
        let mut projects = launch.attachments.iter().map(|a| a.draft.folder.as_str()).collect::<Vec<_>>();
        projects.sort_unstable();
        projects.dedup();
        let machine = if projects.len() > 1 { i18n::t("Per project") } else { launch.side.machine.as_str() };
        let project = if projects.len() > 1 {
            i18n::tf("{} projects", &[&projects.len().to_string()])
        } else {
            launch.project().map_or_else(|| i18n::t("No project").into(), |folder| self.repo_name(folder))
        };
        let checkout = i18n::t(if launch.choices.local { "Local" } else { "Worktree" });
        let base = launch
            .choices
            .base
            .as_deref()
            .or_else(|| launch.ticket_base())
            .or_else(|| (!launch.side.default_branch.is_empty()).then_some(launch.side.default_branch.as_str()))
            .unwrap_or_else(|| i18n::t("Default branch"));
        let multiple_bases = launch.attachments.first().is_some_and(|first| launch.attachments.iter().any(|a| a.draft.base != first.draft.base));
        let can_base = launch.side.enabled && projects.len() <= 1 && !multiple_bases && !launch.attachments.iter().any(|a| a.reused);
        let project_badge = |glyph, title: String| {
            div()
                .h(px(32.))
                .px(px(10.))
                .rounded(px(10.))
                .bg(FILL_2)
                .flex()
                .items_center()
                .gap(px(7.))
                .text_size(px(13.))
                .text_color(TEXT)
                .child(icon(glyph, 14., TEXT_2))
                .child(title)
        };
        let checkout_icon = if launch.choices.local { "folder" } else { "branch" };
        let checkout_view = if launch.side.enabled && launch.side.locatable {
            self.launch_trigger(
                "board-launch-checkout",
                Menu::Checkout,
                div().flex().items_center().gap(px(7.)).child(icon(checkout_icon, 14., TEXT_2)).child(checkout).child(icon("chevron-down", 10., TEXT_3)),
                true,
                cx,
            )
        } else {
            project_badge(checkout_icon, checkout.to_string())
        };
        let base_view = if !launch.choices.pr.is_empty() {
            project_badge("pull-request", i18n::tf("based off PR #{}", &[&pr_number(&launch.choices.pr).unwrap_or_default().to_string()]))
        } else if can_base {
            self.launch_trigger(
                "board-launch-base",
                Menu::Base,
                div().flex().items_center().gap(px(7.)).font_family(MONO).child(icon("branch", 14., TEXT_2)).child(base.to_string()).child(icon(
                    "chevron-down",
                    10.,
                    TEXT_3,
                )),
                true,
                cx,
            )
        } else {
            project_badge("branch", if multiple_bases { i18n::t("Each ticket’s base").to_string() } else { base.to_string() })
        };
        let cancel = ui::button("board-review-cancel", Variant::Ghost, None, i18n::t("esc to cancel"))
            .h(px(32.))
            .text_size(px(12.))
            .pr(px(0.))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::FinishReview(false))));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .child(project_badge("laptop", machine.to_string()))
            .child(project_badge("folder", project))
            .child(checkout_view)
            .children((!launch.choices.local).then_some(base_view))
            .child(div().flex_1())
            .child(cancel)
    }

    fn launch_picker(&self, menu: Menu, cx: &mut Context<Self>) -> Div {
        let mut rows = Vec::<AnyElement>::new();
        let launch = &self.launch;
        let query = launch.search.read(cx).value().trim().to_ascii_lowercase();
        let matches = |text: &str| query.is_empty() || text.to_ascii_lowercase().contains(&query);
        let label = menu.label();
        let field = div()
            .h(px(38.))
            .px(px(9.))
            .border_b_1()
            .border_color(HAIRLINE)
            .flex()
            .items_center()
            .gap(px(6.))
            .child(icon("search", 13., TEXT_3))
            .child(Input::new(&launch.search).aria_label(label).appearance(false).p_0());
        match menu {
            Menu::Model => {
                for agent in &launch.side.agents {
                    let models = launch.side.models.iter().filter(|m| m.provider == agent.id && (matches(&m.name) || matches(&agent.name))).collect::<Vec<_>>();
                    if models.is_empty() && !matches(&agent.name) {
                        continue;
                    }
                    rows.push(div().px(px(8.)).pt(px(8.)).text_size(px(11.5)).text_color(TEXT_3).child(agent.name.clone()).into_any_element());
                    let provider = agent.id;
                    for (i, model) in models.into_iter().enumerate() {
                        let value = model.value.clone();
                        let selected = provider == launch.choices.pick.provider && value == launch.choices.pick.model;
                        let row = ui::menu_pick(
                            (SharedString::from(format!("board-launch-model-{provider}")), i),
                            provider_icon(provider, 14., TEXT),
                            &model.name,
                            selected,
                        );
                        rows.push(
                            row.when(!agent.installed, |d| d.opacity(0.45))
                                .when(agent.installed, |d| {
                                    d.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                        this.launch.set_pick(provider, value.clone());
                                        this.launch.choices.plan &= this.launch.side.agents.iter().any(|a| a.id == provider && a.plan);
                                        this.finish_launch_picker(window, cx);
                                    }))
                                })
                                .into_any_element(),
                        );
                    }
                }
            }
            Menu::Access => {
                for (i, (value, title, hint)) in
                    access_choices(launch.side.default_access).into_iter().filter(|(_, title, _)| matches(title) || matches(i18n::t(title))).enumerate()
                {
                    let row = crate::composer::launch::access_row(
                        ("board-launch-access-row", i),
                        value == launch.choices.pick.access,
                        Some("shield"),
                        &title,
                        &hint,
                        access_color(&value),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.launch.choices.pick.access = value.clone();
                        this.finish_launch_picker(window, cx);
                    }));
                    rows.push(row.into_any_element());
                }
            }
            Menu::Checkout => {
                for (local, title, glyph) in [(false, "Worktree", "branch"), (true, "Local", "folder")] {
                    let title = i18n::t(title);
                    if !matches(title) {
                        continue;
                    }
                    rows.push(
                        ui::menu_pick(("board-launch-checkout-row", usize::from(local)), icon(glyph, 14., TEXT_2), title, launch.choices.local == local)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.launch.choices.local = local;
                                if local {
                                    this.launch.choices.pr.clear();
                                }
                                this.finish_launch_picker(window, cx);
                            }))
                            .into_any_element(),
                    );
                }
            }
            Menu::Base => {
                for (i, branch) in launch.side.branches.iter().filter(|branch| matches(branch)).enumerate() {
                    let branch = branch.clone();
                    let selected =
                        launch.choices.base.as_ref() == Some(&branch) || launch.choices.base.is_none() && launch.ticket_base() == Some(branch.as_str());
                    rows.push(
                        ui::menu_pick(("board-launch-base-row", i), icon("branch", 14., TEXT_2), &branch, selected)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.launch.choices.base = Some(branch.clone());
                                this.launch.choices.pr.clear();
                                this.finish_launch_picker(window, cx);
                            }))
                            .into_any_element(),
                    );
                }
            }
            Menu::Pr => {
                let value = launch.search.read(cx).value().trim().to_string();
                if valid_pr(&value) {
                    rows.push(
                        ui::menu_pick("board-launch-pr-pick", icon("pull-request", 14., TEXT_2), &i18n::tf("Use {}", &[&value]), false)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.pick_launch_pr(window, cx)))
                            .into_any_element(),
                    );
                }
                if !launch.choices.pr.is_empty() {
                    rows.push(
                        ui::menu_pick("board-launch-pr-unlink", icon("x", 14., TEXT_2), i18n::t("Unlink pull request"), false)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.launch.choices.pr.clear();
                                this.finish_launch_picker(window, cx);
                            }))
                            .into_any_element(),
                    );
                }
            }
            Menu::Attach => {
                for t in self
                    .tickets
                    .tickets
                    .iter()
                    .filter(|t| can_review(t))
                    .filter(|t| {
                        !launch.attachments.iter().any(|a| a.draft.id.as_deref() == Some(t.id.as_str()))
                            && (matches(&t.title) || self.extra(t).key.as_ref().is_some_and(|key| matches(key)))
                    })
                    .take(50)
                {
                    let id = t.id.clone();
                    let label = self.extra(t).key.as_ref().map_or_else(|| t.title.clone(), |key| format!("{key}  {}", t.title));
                    rows.push(
                        ui::menu_pick(SharedString::from(format!("board-launch-attach-{id}")), icon("blocks", 14., TEXT_2), &label, false)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.attach_launch_ticket(&id, window, cx)))
                            .into_any_element(),
                    );
                }
            }
        }
        let effort = (menu == Menu::Model && !launch.side.efforts.is_empty()).then(|| {
            div().px(px(7.)).py(px(6.)).border_t_1().border_color(HAIRLINE).flex().flex_wrap().gap(px(5.)).children(launch.side.efforts.iter().enumerate().map(
                |(i, level)| {
                    let selected = *level == launch.choices.pick.effort;
                    let level = level.clone();
                    ui::button(
                        ("board-launch-effort-row", i),
                        if selected { Variant::Secondary } else { Variant::Ghost },
                        None,
                        crate::models::effort_label(&level),
                    )
                    .h(px(26.))
                    .px(px(8.))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.launch.choices.pick.effort = level.clone();
                        cx.notify();
                    }))
                },
            ))
        });
        let empty = rows.is_empty();
        div().child(
            ui::pop(div().id("board-launch-picker").w(px(if menu == Menu::Access { 360. } else { 320. })).rounded(px(12.)).flex().flex_col().occlude())
                .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.launch.close_menu();
                    cx.notify();
                }))
                .child(field)
                .child(div().id("board-launch-picker-rows").max_h(px(270.)).overflow_y_scroll().p(px(4.)).children(rows).children(empty.then(|| {
                    div().text_size(px(12.)).text_color(TEXT_3).p(px(8.)).child(i18n::t(if menu == Menu::Pr {
                        "Enter a pull request number or URL"
                    } else {
                        "No matches"
                    }))
                })))
                .children(effort),
        )
    }
}

fn valid_pr(value: &str) -> bool {
    pr_number(value).is_some()
}

fn pr_number(value: &str) -> Option<u64> {
    let number = value.rsplit_once("/pull/").map_or(value.trim_start_matches('#'), |(url, number)| if url.starts_with("https://") { number } else { "" });
    number.parse::<u64>().ok().filter(|n| *n > 0)
}

impl Menu {
    fn label(self) -> &'static str {
        i18n::t(match self {
            Self::Model => "Search models",
            Self::Access => "Access",
            Self::Checkout => "Check out into…",
            Self::Base => "Search branches…",
            Self::Pr => "Pull request number or URL",
            Self::Attach => "Attach a ticket…",
        })
    }
}
