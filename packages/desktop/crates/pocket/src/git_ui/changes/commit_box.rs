use super::{Changes, ChangesEvent, CommitKind, Offer, commit_label, commit_ready};
use crate::git_ui::pull_request::{Ship, ship};
use crate::git_ui::pull_requests::PrItem;
use git::Repo;
use gpui_kit::component::input::Textarea;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

type Act<V> = Box<dyn Fn(&mut V, &mut Window, &mut Context<V>)>;

/// The primary button with a chevron beside it that opens `menu`; it takes the primary colour only when `ready`.
#[expect(clippy::too_many_arguments, reason = "a view helper takes each part it draws")]
pub(crate) fn split_button<V: 'static>(
    id: &'static str,
    lead: impl IntoElement,
    label: impl IntoElement,
    ready: bool,
    open: bool,
    main: Act<V>,
    on_open: Act<V>,
    menu: Stateful<Div>,
    cx: &mut Context<V>,
) -> Div {
    let wash = black().opacity(0.08);
    let ink = if ready { ON_PRIMARY } else { TEXT_2 };
    let primary = div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(7.))
        .rounded_l(px(8.))
        .child(lead)
        .child(label)
        .when(ready, |d| d.cursor_pointer().hover(|s| s.bg(wash)))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| main(this, window, cx)));
    let chevron = div()
        .id((id, 1u32))
        .w(px(34.))
        .h_full()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_r(px(8.))
        .cursor_pointer()
        .hover(|s| s.bg(wash))
        .when(open, |d| d.bg(wash))
        .child(icon("chevron-down", 13., ink));
    let chevron = ui::popover_trigger(
        chevron,
        open,
        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
            on_open(this, window, cx);
            cx.notify();
        }),
    );
    let button = div()
        .h(px(32.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .bg(if ready { PRIMARY } else { FILL_4 })
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ink)
        .child(primary)
        .child(div().w(px(1.)).h(px(18.)).flex_none().bg(black().opacity(0.3)))
        .child(chevron);
    let menu = ui::pop(menu).w(px(232.)).p(px(6.)).flex().flex_col().occlude();
    div().relative().child(button).when(open, |d| d.child(ui::dropdown(34., ui::menu_in((id, 2u32), menu))))
}

impl Changes {
    pub(super) fn commit_box(&self, repo: &Repo, cx: &mut Context<Self>) -> Div {
        let item = self.inputs.offer.as_ref().map(Offer::item);
        let shipping = ship(repo, item.as_ref());
        let wrap = div().flex_none().px(px(8.)).pb(px(6.)).flex().flex_col();
        if self.inputs.composing && shipping != Ship::Commit {
            return wrap.children(self.commit_error());
        }
        if let Some(ship) = Some(shipping).filter(|s| *s != Ship::Commit) {
            return wrap.child(self.ship_row(repo, ship, cx).mt(px(8.))).children(self.commit_error());
        }
        let has_changes = !repo.files.is_empty();
        let write = div()
            .id("commit-write")
            .size(px(24.))
            .mt(px(5.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .map(|d| if self.writing { d.child(spinner("commit-writing", 13., TEXT_3)) } else { d.child(icon("sparkle", 14., TEXT_3)) })
            .when(has_changes && !self.writing, |d| {
                d.cursor_pointer().hover(|s| s.bg(FILL_2)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.ask_message(cx)))
            })
            .when(!has_changes, |d| d.opacity(0.4));
        let field = div()
            .mt(px(4.))
            .min_h(px(34.))
            .pl(px(2.))
            .pr(px(4.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .bg(FILL_2)
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(TEXT)
            .child(div().flex_1().min_w_0().child(Textarea::new(&self.input).appearance(false)))
            .when(self.inputs.git.ai, |d| d.child(write));
        let commit_all = self.inputs.git.commit_all;
        let label = commit_label(&repo.files, self.busy, commit_all);
        let ready = commit_ready(&repo.files, &self.input.read(cx).value(), self.busy.is_some(), commit_all);
        let ink = if ready { ON_PRIMARY } else { TEXT_2 };
        let lead = if self.busy.is_some() { spinner("commit-busy", 13., ink).into_any_element() } else { icon("check", 14., ink).into_any_element() };
        let menu = div()
            .id("commit-menu")
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.commit_menu = false;
                cx.notify();
            }))
            .child(
                ui::menu_row("commit-push", "arrow-up", "Commit & Push", None)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.commit(CommitKind::Push, window, cx))),
            )
            .when(item == Some(PrItem::Create), |d| {
                d.child(
                    ui::menu_row("commit-ship", "pull-request", "Commit, push and create PR", None)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.commit(CommitKind::Ship, window, cx))),
                )
            })
            .child(
                ui::menu_row("commit-amend", "compose", "Amend Last Commit", None)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.commit(CommitKind::Amend, window, cx))),
            )
            .child(ui::menu_divider())
            .child(self.drafts_row(cx));
        let button = split_button::<Changes>(
            "commit",
            lead,
            label,
            ready,
            self.commit_menu,
            Box::new(|this, window, cx| this.commit(CommitKind::Commit, window, cx)),
            Box::new(|this, _, _| {
                this.commit_menu = true;
                this.menu = false;
            }),
            menu,
            cx,
        );
        wrap.child(field).child(button.mt(px(8.))).children(self.commit_error())
    }

    fn commit_error(&self) -> Option<Stateful<Div>> {
        self.error.clone().map(|e| {
            div()
                .id("commit-error")
                .mt(px(4.))
                .max_h(px(120.))
                .overflow_y_scroll()
                .px(px(10.))
                .py(px(8.))
                .rounded(px(9.))
                .bg(FAILED_BG)
                .font_family(MONO)
                .text_size(px(11.5))
                .text_color(FAILED)
                .child(e)
        })
    }

    /// What there is to ship once everything is committed: commits to push, or a pushed branch to open a PR for.
    fn ship_row(&self, repo: &Repo, ship: Ship, cx: &mut Context<Self>) -> Div {
        let busy = self.busy;
        let line = div().h(px(18.)).flex().items_center().gap(px(6.)).text_size(px(12.)).text_color(TEXT_3).whitespace_nowrap().overflow_hidden();
        let (line, lead, label, menu): (Div, AnyElement, String, Stateful<Div>) = match ship {
            Ship::Push { commits: n, create } => {
                let newest = repo.commits.first().map(|c| c.subject.clone()).unwrap_or_default();
                let line = line
                    .child(div().flex_none().child(if n == 1 {
                        i18n::t("1 commit to push").to_string()
                    } else {
                        i18n::tf("{} commits to push", &[&n.to_string()])
                    }))
                    .child("·")
                    .child(div().min_w_0().truncate().text_color(TEXT_2).child(newest));
                let label = busy.map_or_else(
                    || if n == 1 { i18n::t("Push 1 commit").to_string() } else { i18n::tf("Push {} commits", &[&n.to_string()]) },
                    |b| i18n::t(b).to_string(),
                );
                let menu = div()
                    .id("ship-menu")
                    .child(ui::menu_row("ship-push", "arrow-up", "Push", None).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        cx.emit(ChangesEvent::ShipMenu(false));
                        this.push(cx);
                    })))
                    .when(create, |d| {
                        d.child(
                            ui::menu_row("ship-push-pr", "pull-request", "Push and create PR", None)
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ChangesEvent::CreatePr))),
                        )
                    });
                (line, icon("arrow-up", 14., ON_PRIMARY).into_any_element(), label, menu)
            }
            _ => {
                let upstream = format!("{}/{}", self.inputs.git.remote, repo.branch);
                let line = line.child(ui::seal(14.)).child(div().min_w_0().truncate().child(i18n::tf("Up to date with {}", &[&upstream])));
                let menu = div().id("ship-menu").child(
                    ui::menu_row("ship-create", "pull-request", "Create pull request", None)
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ChangesEvent::CreatePr))),
                );
                (line, icon("pull-request", 14., ON_PRIMARY).into_any_element(), i18n::t("Create Pull Request").into(), menu)
            }
        };
        let menu = menu
            .on_mouse_down_out(cx.listener(|_, _: &MouseDownEvent, _, cx| {
                cx.emit(ChangesEvent::ShipMenu(false));
                cx.notify();
            }))
            .child(ui::menu_divider())
            .child(self.drafts_row(cx));
        let lead = if busy.is_some() { spinner("ship-busy", 13., ON_PRIMARY).into_any_element() } else { lead };
        let push = matches!(ship, Ship::Push { .. });
        let button = split_button::<Changes>(
            "ship",
            lead,
            label,
            busy.is_none(),
            self.inputs.ship_menu,
            Box::new(move |this, _, cx| {
                if push {
                    this.push(cx)
                } else if this.busy.is_none() {
                    cx.emit(ChangesEvent::CreatePr)
                }
            }),
            Box::new(|this, _, cx| {
                this.menu = false;
                cx.emit(ChangesEvent::ShipMenu(true));
            }),
            menu,
            cx,
        );
        div().flex().flex_col().gap(px(6.)).child(line).child(button)
    }

    fn drafts_row(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        ui::menu_row("pr-drafts", "pull-request", "Create PRs as drafts", None)
            .child(ui::checkbox(self.inputs.git.draft))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ChangesEvent::ToggleDraft)))
    }
}
