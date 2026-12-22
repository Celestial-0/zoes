use super::catalog::Setting;
use super::projects::MachineState;
use super::side::MachineSide;
use super::{AccountsAct, Settings, SettingsEvent, action, card, dropdown, focus_ring, row};
use crate::accounts::{self, BUILT_IN, FLASH_FOR, Key, Tone};
use crate::desktop::chrome::Confirm;
use crate::machines::tile;
use crate::util::now_ms;
use chrono::Local;
use daemon::Account;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use i18n::{t, tf};
use list::Mach;
pub(crate) use list::Scope;
use store::LaunchPick;
use theme::*;
use ui::{StatusMark, Variant, status_pill};

mod list;
mod sheet;

pub(super) const ROWS: &[Setting] = &[];

/// The menu that adds an account on a machine, and the one that picks which machines the page lists.
pub(crate) const ADD_MENU: &str = "accounts-add";
pub(crate) const MACHINE_MENU: &str = "accounts-machine";

/// The filter field, the machines shown, and the hint the field wears.
pub(crate) struct View {
    pub(crate) filter: Entity<InputState>,
    pub(crate) scope: Scope,
    hint: String,
}

impl View {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Settings>) -> (Self, Subscription) {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(t("Filter accounts")));
        let sub = cx.subscribe_in(&filter, window, |_, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        });
        (Self { filter, scope: Scope::default(), hint: String::new() }, sub)
    }
}

const METERS: f32 = 280.;

fn meter(label: &'static str, w: &daemon::Window, stale: bool, now: i64) -> Div {
    let (percent, tone, reset) = accounts::meter(w, now, &Local);
    let (fill, ink) = match tone {
        _ if stale => (TEXT_5, TEXT_4),
        Tone::Bad => (FAILED, FAILED_TEXT),
        Tone::Warn => (WAITING, WAITING_TEXT),
        _ => (TEXT_3, TEXT_2),
    };
    let track =
        div().flex_1().h(px(5.)).rounded(px(3.)).bg(FILL_4).overflow_hidden().child(div().h_full().w(relative(percent as f32 / 100.)).rounded(px(3.)).bg(fill));
    div()
        .flex()
        .items_center()
        .gap(px(7.))
        .text_size(px(11.5))
        .line_height(px(14.))
        .text_color(TEXT_3)
        .child(div().w(px(34.)).flex_none().child(label))
        .child(track)
        .child(div().w(px(36.)).flex_none().flex().justify_end().font_weight(FontWeight::SEMIBOLD).text_color(ink).child(format!("{percent}%")))
        .child(div().w(px(92.)).flex_none().whitespace_nowrap().text_color(TEXT_3).child(reset))
}

fn meters(a: &Account, now: i64) -> Div {
    let usage = a.usage.as_ref();
    let stale = usage.is_some_and(|u| u.stale);
    let windows =
        usage.into_iter().flat_map(|u| [(t("5h"), &u.session), (t("Week"), &u.week)]).filter_map(|(label, w)| w.as_ref().map(|w| meter(label, w, stale, now)));
    div().w(px(METERS)).flex_none().flex().flex_col().gap(px(5.)).children(windows.collect::<Vec<_>>())
}

fn adds_accounts(provider: &str) -> bool {
    agents::providers::get(provider).is_some_and(|b| b.adds_accounts)
}

/// Why an account can't be removed, which its menu says: the built-in login stays, and an account with sessions running on it
/// stays until they close.
fn remove_blocked(a: &Account) -> Option<String> {
    match a.running {
        _ if a.id == BUILT_IN => Some(t("The built-in login stays. Sign out instead.").into()),
        0 => None,
        1 => Some(t("Close its session first.").into()),
        n => Some(tf("Close its {} sessions first.", &[&n.to_string()])),
    }
}

/// Whether "Use for new agents" applies: a signed-in account that new agents don't already start on.
fn can_use_for_new(a: &Account) -> bool {
    a.signed_in && !a.default
}

/// Whether the code field shows its Enter button: once it holds something to send.
fn enter_visible(code: &str) -> bool {
    !code.trim().is_empty()
}

/// How the flash fades: held for a third of its time, then out.
fn flash_fade(t: f32) -> f32 {
    if t < 0.35 { 1. } else { 1. - (t - 0.35) / 0.65 }
}

fn menu_row(id: impl Into<ElementId>, icon: &str, label: &str, enabled: bool) -> Stateful<Div> {
    ui::menu_row(id, icon, label, None).when(!enabled, |d| d.opacity(0.45).cursor_default())
}

impl Settings {
    fn account_machines(&self) -> Vec<Mach<'_>> {
        self.side.accounts.machines.iter().map(|m| Mach { host: &m.host, title: &m.title, list: &m.list }).collect()
    }

    /// Words the filter's hint for the accounts on the page now; an input only takes a new one with a window.
    pub(super) fn sync_accounts_hint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hint = {
            let machines = self.account_machines();
            list::placeholder(&machines, &self.accounts_view.scope.held(&machines))
        };
        if self.accounts_view.hint != hint {
            self.accounts_view.filter.update(cx, |f, cx| f.set_placeholder(hint.clone(), window, cx));
            self.accounts_view.hint = hint;
        }
    }

    fn machine_tile(&self, host: &accounts::Host, size: f32) -> Div {
        let (glyph, colour) = self.machine(host).map_or(("server", None), |m| (m.glyph, m.colour));
        tile(glyph, colour, size)
    }

    /// What the toolbar holds for this page: when usage was read, and the menu that adds an account.
    pub(super) fn accounts_actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let checking = self.side.accounts.checking;
        let reload = if checking {
            div().size(px(26.)).flex().items_center().justify_center().child(spinner("accounts-checking", 14., TEXT_3)).into_any_element()
        } else {
            ui::icon_button_sized("accounts-reload", "reload", 26., TEXT_3)
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Accounts(AccountsAct::Reload))))
                .into_any_element()
        };
        let status = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .text_color(TEXT_3)
            .child(accounts::checked(checking, self.side.accounts.checked_at, now_ms()))
            .child(reload);
        vec![status.into_any_element(), self.add_account(cx).into_any_element()]
    }

    /// "Add account…", and under it each machine the page lists, with the agents that take an account.
    fn add_account(&self, cx: &mut Context<Self>) -> Div {
        let open = self.menu == Some(ADD_MENU);
        let button = ui::button("accounts-add", Variant::Secondary, Some("plus"), t("Add account\u{2026}")).child(icon("chevron-down", 12., TEXT_3));
        let trigger = dropdown::trigger(focus_ring(button.tab_index(0)), ADD_MENU, open, cx);
        if !open {
            return div().relative().child(trigger);
        }
        let machines = self.account_machines();
        let scope = self.accounts_view.scope.held(&machines);
        let mut menu = ui::pop(div()).min_w(px(250.)).p(px(4.)).flex().flex_col().occlude();
        for (i, m) in self.side.accounts.machines.iter().filter(|m| scope.includes(&m.host)).enumerate() {
            let label = div().px(px(8.)).pt(px(6.)).pb(px(4.)).text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(TEXT_3);
            menu = menu.when(i > 0, |d| d.child(ui::menu_divider())).child(label.child(tf("Add account on {}", &[m.title.as_str()])));
            for provider in LaunchPick::PROVIDERS.into_iter().filter(|p| adds_accounts(p)) {
                let signing = m.signins.iter().any(|s| s.provider == provider);
                let key = Key { host: m.host.clone(), provider: provider.into(), id: String::new() };
                let id = SharedString::from(format!("accounts-add-{i}-{provider}"));
                let item = div()
                    .id(id)
                    .h(px(30.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(8.))
                    .text_size(px(13.))
                    .text_color(TEXT)
                    .child(provider_icon(provider, 14., TEXT))
                    .child(provider_name(provider))
                    .when(signing, |d| d.opacity(0.45))
                    .when(!signing, |d| {
                        d.cursor_pointer().hover(|d| d.bg(FILL_2)).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.menu = None;
                            cx.emit(SettingsEvent::Accounts(AccountsAct::SignIn(key.clone())));
                            cx.notify();
                        }))
                    });
                menu = menu.child(item);
            }
        }
        let menu = ui::menu_in("accounts-add-menu-in", dropdown::shuts(menu, ADD_MENU, cx));
        div().relative().child(trigger).child(ui::dropdown_right(36., menu))
    }

    fn accounts_filter(&self, query: &str, cx: &mut Context<Self>) -> Div {
        let clear = (!query.is_empty()).then(|| {
            ui::icon_button_sized("accounts-filter-clear", "x", 24., TEXT_3)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.accounts_view.filter.update(cx, |f, cx| f.set_value("", window, cx))))
        });
        div()
            .flex_1()
            .min_w_0()
            .h(px(32.))
            .pl(px(12.))
            .pr(px(6.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(16.))
            .bg(FILL_1)
            .border_1()
            .border_color(SEPARATOR)
            .child(icon("search", 14., TEXT_3))
            .child(div().flex_1().min_w_0().child(Input::new(&self.accounts_view.filter).appearance(false).p_0().text_size(px(13.))))
            .children(clear)
    }

    /// The button that picks whose accounts the page lists: all machines, or one.
    fn machine_picker(&self, machines: &[Mach], scope: &Scope, cx: &mut Context<Self>) -> Div {
        let open = self.menu == Some(MACHINE_MENU);
        let count = |n: usize| div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(TEXT_3).child(n.to_string());
        let picked = machines.iter().find(|m| scope.includes(m.host));
        let (lead, name, n) = match picked.filter(|_| *scope != Scope::All) {
            Some(m) => (self.machine_tile(m.host, 18.), m.title.to_string(), list::count(m)),
            None => (tile("layers", None, 18.), t("All machines").to_string(), machines.iter().map(list::count).sum()),
        };
        let button = div()
            .id("accounts-machine")
            .h(px(32.))
            .pl(px(8.))
            .pr(px(10.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .rounded(px(16.))
            .bg(FILL_1)
            .border_1()
            .border_color(SEPARATOR)
            .hover(|d| d.bg(FILL_3))
            .when(open, |d| d.bg(FILL_3))
            .child(lead)
            .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).whitespace_nowrap().child(name))
            .child(count(n))
            .child(icon("chevron-down", 11., TEXT_3));
        let trigger = dropdown::trigger(focus_ring(button.tab_index(0)), MACHINE_MENU, open, cx);
        if !open {
            return div().relative().child(trigger);
        }
        let mut options = vec![(Scope::All, tile("layers", None, 18.), t("All machines").to_string(), None, machines.iter().map(list::count).sum::<usize>())];
        options.extend(machines.iter().map(|m| {
            let state = self.machine(m.host).map_or(MachineState::Local, |x| x.state);
            (Scope::of(m.host), self.machine_tile(m.host, 18.), m.title.to_string(), Some(state), list::count(m))
        }));
        let mut menu =
            ui::pop(div()).min_w(px(290.)).p(px(4.)).flex().flex_col().occlude().child(
                div().px(px(8.)).pt(px(6.)).pb(px(4.)).text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(TEXT_3).child(t("Show accounts on")),
            );
        for (i, (target, lead, name, state, n)) in options.into_iter().enumerate() {
            menu = menu.when(i == 1, |d| d.child(ui::menu_divider()));
            let row = dropdown::pick_row(("accounts-machine-option", i), *scope == target)
                .h(px(30.))
                .w_full()
                .gap(px(8.))
                .child(lead)
                .child(div().child(name))
                .child(div().flex().flex_1().items_center().justify_end().gap(px(8.)).children(state.map(MachineState::pill)).child(count(n)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.accounts_view.scope = target.clone();
                    cx.notify();
                }));
            menu = menu.child(row);
        }
        let menu = ui::menu_in("accounts-machine-menu-in", dropdown::shuts(menu, MACHINE_MENU, cx));
        div().relative().child(trigger).child(ui::dropdown_right(36., menu))
    }

    pub(crate) fn accounts_settings(&self, cx: &mut Context<Self>) -> Div {
        let now = now_ms();
        let machines = self.account_machines();
        let scope = self.accounts_view.scope.held(&machines);
        let query = self.accounts_view.filter.read(cx).value().to_string();
        let rows = list::rows(&machines, &scope, &query);
        let all = scope == Scope::All;
        let toolbar = div()
            .mb(px(-4.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(self.accounts_filter(&query, cx))
            .children((machines.len() > 1).then(|| self.machine_picker(&machines, &scope, cx)));
        let found =
            list::match_line(&rows, &machines, &scope, &query).map(|line| div().ml(px(2.)).mb(px(-7.)).text_size(px(12.)).text_color(TEXT_3).child(line));
        let policies: Vec<Div> = self
            .side
            .accounts
            .machines
            .iter()
            .filter(|m| scope.includes(&m.host) && m.auto_switch.is_some())
            .map(|m| self.auto_switch_row(m, all, cx))
            .collect();
        let policy = (!policies.is_empty()).then(|| card(policies));
        let mut lines = Vec::new();
        for r in &rows {
            let m = &self.side.accounts.machines[r.machine];
            let a = r.account;
            match a.pending {
                // The sheet stands for a sign-in still running here.
                true if m.signins.iter().any(|s| s.provider == a.provider) && a.error.is_empty() => {}
                true => lines.push(self.pending_row(&m.host, a, cx)),
                false => lines.push(self.account_row(m, a, accounts::shared(&m.list, &a.provider), all, now, cx)),
            }
        }
        if lines.is_empty() && !query.trim().is_empty() {
            lines.push(self.no_match_row(list::no_match(&query, &scope, &machines), &scope, cx));
        }
        let list = (!lines.is_empty()).then(|| card(lines));
        let caption = div()
            .ml(px(2.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(TEXT_3)
            .child(t("New sessions start on the selected account, unless their project picks one in Settings \u{203a} Projects. Usage is checked every 5 minutes while Zoes is open."));
        div().flex().flex_col().gap(px(12.)).child(toolbar).children(found).children(policy).children(list).child(caption)
    }

    fn no_match_row(&self, line: String, scope: &Scope, cx: &mut Context<Self>) -> Div {
        let widen = (*scope != Scope::All).then(|| {
            ui::button("accounts-search-all", Variant::Ghost, None, t("Search all machines")).h(px(24.)).px(px(10.)).text_size(px(12.)).on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.accounts_view.scope = Scope::All;
                    cx.notify();
                },
            ))
        });
        let clear = ui::button("accounts-clear-filter", Variant::Ghost, None, t("Clear filter"))
            .h(px(24.))
            .px(px(10.))
            .text_size(px(12.))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.accounts_view.filter.update(cx, |f, cx| f.set_value("", window, cx))));
        div()
            .min_h(px(44.))
            .py(px(8.))
            .pl(px(14.))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .text_size(px(12.5))
            .text_color(TEXT_2)
            .child(div().flex_1().child(line))
            .children(widen)
            .child(clear)
    }

    /// Whether the machine moves a session at its account's limit to another; off while no agent has a second account there.
    fn auto_switch_row(&self, m: &MachineSide, named: bool, cx: &mut Context<Self>) -> Div {
        let (host, list) = (&m.host, m.list.as_slice());
        let many = LaunchPick::PROVIDERS.into_iter().any(|p| accounts::shared(list, p));
        let on = many && m.auto_switch == Some(true);
        let hint = if many {
            t("A session that hits its limit resumes on the account with the most left")
        } else {
            t("Add a second account of the same agent to switch between them")
        };
        let id = SharedString::from(format!("accounts-auto-{}", host.as_deref().unwrap_or_default()));
        let host = host.clone();
        let switch = switch(SharedString::from(format!("{id}-switch")), on);
        let toggle = div().id(id).flex_none().child(switch).when(!many, |d| d.opacity(0.45)).when(many, |d| {
            d.cursor_pointer()
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Accounts(AccountsAct::SetAuto { host: host.clone(), on: !on }))))
        });
        let title = if named {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div().flex().items_center().gap(px(6.)).text_size(px(12.)).text_color(TEXT_2).child(self.machine_tile(&m.host, 18.)).child(m.title.clone()),
                )
                .child(div().text_color(TEXT_4).child("\u{b7}"))
                .child(t("Switch accounts at a limit"))
                .into_any_element()
        } else {
            t("Switch accounts at a limit").into_any_element()
        };
        row(title, Some(hint), toggle).min_h(px(57.5))
    }

    fn account_row(&self, m: &MachineSide, a: &Account, shared: bool, named: bool, now: i64, cx: &mut Context<Self>) -> Div {
        let host = &m.host;
        let key = Key::of(host, a);
        let key_of_row = key.clone();
        let id = SharedString::from(format!("account-{}-{}-{}", host.as_deref().unwrap_or_default(), a.provider, a.id));
        let name = accounts::name(a).to_string();
        let renaming = self.side.accounts.rename.as_ref().filter(|(k, _)| *k == key).map(|(_, input)| input.clone());
        let (weight, ink) = if a.signed_in { (FontWeight::SEMIBOLD, TEXT) } else { (FontWeight::MEDIUM, TEXT_2) };
        let title = match renaming {
            Some(input) => div().flex_1().min_w_0().child(Input::new(&input).appearance(false).p_0().text_size(px(13.))),
            None => div().truncate().text_size(px(13.)).line_height(px(18.)).font_weight(weight).text_color(ink).child(name.clone()),
        };
        let tags = accounts::tags(a, shared, now, &Local).into_iter().map(|(label, tone)| tag(label, tone));
        let line = div().flex().items_center().gap(px(8.)).min_w_0().child(title).children(tags.collect::<Vec<_>>());
        let detail = accounts::subline(a, provider_name(&a.provider), &m.name);
        let sub = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(TEXT_3)
            .child(provider_icon(&a.provider, 12., TEXT_2))
            .child(div().flex_none().text_color(TEXT_2).child(provider_name(&a.provider)))
            .children((!detail.is_empty()).then(|| div().min_w_0().truncate().flex().gap(px(6.)).child(div().flex_none().child("\u{b7}")).child(detail)));
        let who = div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(line).child(sub);
        let machine = named.then(|| {
            div()
                .w(px(84.))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(6.))
                .overflow_hidden()
                .text_size(px(12.))
                .text_color(TEXT_2)
                .whitespace_nowrap()
                .child(self.machine_tile(host, 16.))
                .child(m.title.clone())
        });
        let side = if a.signed_in {
            meters(a, now)
        } else {
            let key = key.clone();
            div().w(px(METERS)).flex_none().flex().justify_end().child(
                action(SharedString::from(format!("{id}-sign-in")), "Sign in\u{2026}")
                    .h(px(24.))
                    .rounded(px(12.))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Accounts(AccountsAct::SignIn(key.clone()))))),
            )
        };
        // Sign out would do nothing for a login pocketd keeps no others of, and Rename only names those others. Its
        // column stays, empty, so the meters line up with the other rows'.
        let mut more = div().relative().flex_none().w(px(24.));
        if adds_accounts(&a.provider) {
            let open = self.side.accounts.menu.as_ref() == Some(&key);
            let toggle = key.clone();
            let trigger = ui::popover_trigger(
                ui::icon_button_sized(SharedString::from(format!("{id}-more")), "more", 24., TEXT_3),
                open,
                cx.listener(move |_, _: &MouseDownEvent, _, cx| cx.emit(SettingsEvent::Accounts(AccountsAct::Menu(Some(toggle.clone()))))),
            );
            let menu = open.then(|| account_menu(&id, key.clone(), a, name, cx));
            more = more.child(trigger).children(menu.map(|m| ui::dropdown_right(30., m)));
        }
        let can_default = !a.default && a.signed_in;
        let radio = div().id(SharedString::from(format!("{id}-default"))).flex_none().child(ui::radio(a.default)).when(!a.signed_in, |d| d.opacity(0.35)).when(
            can_default,
            |d| {
                d.cursor_pointer().on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.emit(SettingsEvent::Accounts(AccountsAct::Op { host: key.host.clone(), msg: key.op("accounts.default") }))
                }))
            },
        );
        let row = div()
            .id(SharedString::from(format!("{id}-row")))
            .min_h(px(57.5))
            .py(px(9.))
            .pl(px(14.))
            .pr(px(12.))
            .flex()
            .items_center()
            .gap(px(14.))
            .hover(|d| d.bg(FILL_1))
            .child(radio)
            .child(who)
            .children(machine)
            .child(side)
            .child(more);
        if self.side.accounts.flash.as_ref() != Some(&key_of_row) {
            return div().child(row);
        }
        let tint = |t: f32| Hsla::from(WAITING_BG).opacity(flash_fade(t));
        div().child(row.with_animation(SharedString::from(format!("{id}-flash")), Animation::new(FLASH_FOR), move |d, t| d.bg(tint(t))))
    }

    /// A sign-in that ended with the reason it failed, or one running with no sheet to show it.
    fn pending_row(&self, host: &crate::accounts::Host, a: &Account, cx: &mut Context<Self>) -> Div {
        let row = div().min_h(px(48.)).py(px(8.)).pl(px(14.)).pr(px(12.)).flex().items_center().gap(px(10.)).text_size(px(12.5));
        if a.error.is_empty() {
            return row
                .child(spinner(SharedString::from(format!("account-pending-{}", a.id)), 13., TEXT_3))
                .child(div().text_color(TEXT_2).child(t("Signing in\u{2026}")));
        }
        let key = Key::of(host, a);
        let again = Key { id: String::new(), ..key.clone() };
        let retry = action(SharedString::from(format!("account-retry-{}", a.id)), t("Try again"))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Accounts(AccountsAct::SignIn(again.clone())))));
        let dismiss = action(SharedString::from(format!("account-dismiss-{}", a.id)), t("Dismiss")).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.emit(SettingsEvent::Accounts(AccountsAct::Op { host: key.host.clone(), msg: key.op("accounts.remove") }))
        }));
        row.child(icon("warning", 13., FAILED)).child(div().flex_1().min_w_0().text_color(FAILED_TEXT).child(a.error.clone())).child(retry).child(dismiss)
    }
}

pub(crate) fn tag(label: String, tone: Tone) -> Div {
    let mark = match tone {
        Tone::Tag => return ui::tag(label),
        Tone::Bad => StatusMark::Dot(FAILED),
        Tone::Warn => StatusMark::Dot(WAITING_DOT),
        Tone::Stale => StatusMark::Ring(WAITING_DOT),
        Tone::Plain | Tone::Accent => StatusMark::None,
    };
    status_pill(label, mark)
}

/// The page's switch: neutral, where `ui::toggle` is green.
fn switch(id: impl Into<ElementId>, on: bool) -> impl IntoElement {
    div().w(px(34.)).h(px(20.)).p(px(3.)).flex().flex_none().rounded(px(10.)).shadow(vec![ui::ring(SEPARATOR, 1.)]).with_spring(
        id,
        SpringAnimation::new(SPRING).to(on),
        |d, t| {
            let rgb = |c: Token| Rgba::from(Hsla::from(c));
            let track = t.interpolate_clamped(rgb(FILL_4), rgb(TEXT));
            let knob = t.interpolate_clamped(rgb(TEXT_2), rgb(WINDOW_SOLID));
            d.bg(track).child(div().ml(px(t.interpolate_clamped(0., 14.))).size(px(14.)).rounded(px(7.)).bg(knob))
        },
    )
}

fn account_menu(id: &SharedString, key: Key, a: &Account, name: String, cx: &mut Context<Settings>) -> impl IntoElement + use<> {
    let can_use = can_use_for_new(a);
    let use_for_new = menu_row(SharedString::from(format!("{id}-use")), "check", t("Use for new agents"), can_use).when(can_use, |d| {
        let key = key.clone();
        d.on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.emit(SettingsEvent::Accounts(AccountsAct::Menu(None)));
            cx.emit(SettingsEvent::Accounts(AccountsAct::Op { host: key.host.clone(), msg: key.op("accounts.default") }));
        }))
    });
    let rename = (a.id != BUILT_IN).then(|| {
        let (key, name) = (key.clone(), name.clone());
        ui::menu_row(SharedString::from(format!("{id}-rename")), "pencil", t("Rename"), None).on_click(
            cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Accounts(AccountsAct::Rename { key: key.clone(), name: name.clone() }))),
        )
    });
    let sign = if a.signed_in {
        let (key, name) = (key.clone(), name.clone());
        ui::menu_row(SharedString::from(format!("{id}-sign-out")), "x", t("Sign out"), None).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.emit(SettingsEvent::Accounts(AccountsAct::Menu(None)));
            cx.emit(SettingsEvent::Ask(Confirm::SignOutAccount { key: key.clone(), name: name.clone() }));
        }))
    } else {
        let key = key.clone();
        ui::menu_row(SharedString::from(format!("{id}-sign-in-menu")), "arrow-right", t("Sign in\u{2026}"), None)
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Accounts(AccountsAct::SignIn(key.clone())))))
    };
    let why = remove_blocked(a);
    let remove = match why {
        Some(_) => menu_row(SharedString::from(format!("{id}-remove")), "trash", t("Remove\u{2026}"), false),
        None => {
            ui::danger_row(SharedString::from(format!("{id}-remove")), "trash", t("Remove\u{2026}")).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.emit(SettingsEvent::Accounts(AccountsAct::Menu(None)));
                cx.emit(SettingsEvent::Ask(Confirm::RemoveAccount { key: key.clone(), name: name.clone() }));
            }))
        }
    };
    let why = why.map(|w| div().px(px(10.)).pb(px(6.)).max_w(px(220.)).text_size(px(11.5)).line_height(px(15.)).text_color(TEXT_4).child(w));
    let rows = div().child(use_for_new).children(rename).child(ui::menu_divider()).child(sign).child(remove).children(why);
    let menu = ui::pop(div())
        .min_w(px(220.))
        .p(px(4.))
        .flex()
        .flex_col()
        .occlude()
        .on_mouse_down_out(cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(SettingsEvent::Accounts(AccountsAct::Menu(None)))));
    ui::menu_in(SharedString::from(format!("{id}-menu-in")), menu.child(rows))
}

#[cfg(test)]
mod tests {
    use super::{can_use_for_new, enter_visible, flash_fade, remove_blocked};
    use crate::accounts::BUILT_IN;
    use daemon::Account;

    fn account(id: &str) -> Account {
        Account { id: id.into(), provider: "claude".into(), signed_in: true, ..Default::default() }
    }

    #[test]
    fn the_built_in_login_cannot_be_removed_and_the_menu_says_to_sign_out() {
        assert_eq!(remove_blocked(&account(BUILT_IN)).as_deref(), Some("The built-in login stays. Sign out instead."));
        assert_eq!(remove_blocked(&Account { running: 2, ..account(BUILT_IN) }).as_deref(), Some("The built-in login stays. Sign out instead."));
    }

    #[test]
    fn an_account_with_sessions_cannot_be_removed_until_they_close() {
        assert_eq!(remove_blocked(&Account { running: 1, ..account("work") }).as_deref(), Some("Close its session first."));
        assert_eq!(remove_blocked(&Account { running: 3, ..account("work") }).as_deref(), Some("Close its 3 sessions first."));
        assert_eq!(remove_blocked(&account("work")), None);
    }

    #[test]
    fn only_a_signed_in_account_new_agents_do_not_already_use_can_be_picked() {
        assert!(can_use_for_new(&account("work")));
        assert!(!can_use_for_new(&Account { default: true, ..account("work") }));
        assert!(!can_use_for_new(&Account { signed_in: false, ..account("work") }));
    }

    #[test]
    fn the_enter_button_shows_once_the_code_field_has_text_and_hides_when_cleared() {
        assert!(!enter_visible(""));
        assert!(!enter_visible("  \n"));
        assert!(enter_visible("a8Kq2-Lm9x"));
    }

    #[test]
    fn the_flash_holds_then_fades_out() {
        assert_eq!((flash_fade(0.), flash_fade(0.35), flash_fade(1.)), (1., 1., 0.));
        assert!(flash_fade(0.6) < 1. && flash_fade(0.6) > 0.);
    }
}
