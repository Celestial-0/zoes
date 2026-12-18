//! The Bots page's main pane: the floating title pill with the bot's menu, its chat or one of its pages, the Activity
//! panel beside them, the empty and loading states, and the Delete dialog.

use super::RunMenu;
use super::list::logic;
use super::panel;
use super::soul::Part;
use super::soul::settings::{Change, Choice, Computer, Harness, computers, model_choices, patch};
use super::tab::Tab;
use crate::bot_chat::threads::View as ThreadView;
use crate::bots::colors::*;
use crate::composer::effort_slider::effort_slider;
use crate::composer::model_menu::listed_name;
use crate::desktop::Desktop;
use crate::models::{effort_label, model_options};
use crate::pick_menu::pick_list;
use agents::bots::{BotInfo, BotPatch};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::{R_DIALOG, R_POPOVER, icon};
use ui::{Look, Mood, Variant};

fn centred(text: impl Into<SharedString>) -> Div {
    div()
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.))
        .child(div().max_w(px(360.)).text_center().text_size(px(13.)).text_color(TEXT_2).child(text.into()))
}

fn banner(lead: Option<AnyElement>, text: impl Into<SharedString>, buttons: impl IntoIterator<Item = Stateful<Div>>) -> Div {
    div()
        .w_full()
        .max_w(px(720.))
        .mx_auto()
        .mt(px(10.))
        .pl(px(14.))
        .pr(px(10.))
        .py(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .rounded(px(12.))
        .bg(FILL_2)
        .children(lead)
        .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(TEXT).child(text.into()))
        .children(buttons)
}

impl Desktop {
    pub(crate) fn bots_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let page = div().flex_1().min_w_0().min_h_0().flex().flex_col();
        if !self.agents.bots.listed {
            return page.child(self.detail_bar(div().flex_1(), div(), cx)).child(centred(""));
        }
        let Some(bot) = self.shown_bot() else {
            return page.child(self.detail_bar(div().flex_1(), div(), cx)).child(self.empty_bots(cx));
        };
        // A bot's screens have no one top bar at the window's corner to hold the caption buttons, so the strip does.
        crate::desktop::caption::set_strip(crate::desktop::caption::HAS_CAPTION);
        let now = crate::util::now_ms();
        let said = logic::said(&bot, &self.agents.list, &self.agents.pending, now);
        let tab = self.bot_screens.tab;
        let width = window.viewport_size().width.as_f32();
        let shows = panel::logic::shows(self.bot_screens.panel, width);
        let view = &self.bot_screens.threads.view;
        if tab == Tab::Chat {
            if let Some(review) = &self.bot_screens.threads.review {
                let from_thread = review.from_thread;
                let side = self.review_panel(&bot, cx);
                if width <= 1000. {
                    return page.child(side);
                }
                let main = if from_thread && let Some(d) = self.selected_thread().cloned() {
                    self.worker_thread(&bot, &d, true, window, cx)
                } else {
                    let main = self.bot_chat(&bot, window, cx);
                    let bar = self.bot_bar(&bot, said.mood, true, cx);
                    let mut column = div().relative().flex_1().min_w_0().min_h_0().flex().flex_col().child(main).child(bar);
                    if self.bot_screens.threads.menu {
                        column = column.child(self.thread_menu(&bot, cx))
                    }
                    column
                };
                return page.child(self.thread_split(main, side, cx));
            }
            match view {
                ThreadView::Thread { beside, .. } => {
                    if let Some(d) = self.selected_thread().cloned() {
                        let split = *beside && width >= 1000.;
                        let lane = self.worker_thread(&bot, &d, split, window, cx);
                        if !split {
                            return page.child(lane);
                        }
                        let main = self.bot_chat(&bot, window, cx);
                        let bar = self.bot_bar(&bot, said.mood, true, cx);
                        let mut column = div().relative().flex_1().min_w_0().min_h_0().flex().flex_col().child(main).child(bar);
                        if self.bot_screens.threads.menu {
                            column = column.child(self.thread_menu(&bot, cx))
                        }
                        return page.child(self.thread_split(column, lane, cx));
                    }
                }
                ThreadView::Home => {}
            }
        }
        if tab == Tab::Tasks {
            return page.child(self.tasks_page(&bot, window, cx));
        }
        let bar = self.bot_bar(&bot, said.mood, shows, cx);
        let main = match tab {
            Tab::Chat => self.bot_chat(&bot, window, cx),
            page => self.bot_tab_page(&bot, page, cx).pt(px(52.)),
        };
        let to = if shows { 1. } else { 0. };
        let glide = self.bot_screens.panel_glide.get_or_insert_with(|| crate::glide::Glide::from(to).response(0.42));
        if glide.tick(to, std::time::Instant::now(), cx.reduce_motion()) {
            window.request_animation_frame();
        }
        let w = glide.at().max(0.) * panel::WIDTH;
        let side = (shows || w >= 0.5).then(|| div().w(px(w)).h_full().flex_none().overflow_hidden().child(self.bot_panel(&bot, said.mood, cx)));
        let column = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(main)
            .child(bar)
            .children((self.bot_screens.threads.menu && tab == Tab::Chat).then(|| self.thread_menu(&bot, cx)));
        page.child(div().relative().flex_1().min_h_0().flex().child(column).children(side))
    }

    fn bot_chat(&mut self, bot: &BotInfo, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let id = bot.id.clone();
        let paused = bot.paused.then(|| {
            banner(
                None,
                format!("{} is paused. Your messages and its automations wait until you wake it.", bot.name),
                [super::soul::small("bot-resume", Variant::Secondary, "Wake")
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_bot_paused(&id, false, cx)))],
            )
        });
        let unreachable = (!bot.host_error.is_empty()).then(|| self.host_banner(bot, cx)).flatten();
        let signed_out = self.signed_out_banner(bot, cx);
        let setup = (!bot.paused).then(|| super::setup::steps(bot)).flatten();
        let chat = if let Some(steps) = setup.filter(super::setup::failed) {
            self.bot_setup(bot, &steps, cx)
        } else if bot.terminal_id.is_empty() {
            centred(if bot.paused {
                "Paused. Nothing runs until you wake it.".to_string()
            } else if !bot.host_error.is_empty() {
                format!("{} runs on {}. Its chat opens here once it can be reached.", bot.name, self.host_name(&bot.host))
            } else {
                format!("{} is starting. Its chat opens here once it's ready.", bot.name)
            })
        } else {
            self.bot_chat_view(bot, window, cx)
        };
        let shown = paused.is_some() || unreachable.is_some() || signed_out.is_some();
        let banners = shown.then(|| div().pt(px(52.)).flex().flex_col().children(paused).children(unreachable).children(signed_out));
        div().flex_1().min_h_0().flex().flex_col().children(banners).child(chat)
    }

    /// The floating toolbar over the chat: the bot's title pill in the middle, opening its panel, and at the end, with
    /// the panel hidden, its toggle, over a fade from the window colour.
    fn bot_bar(&mut self, bot: &BotInfo, mood: Mood, panel_shown: bool, cx: &mut Context<Self>) -> Div {
        let pill = div()
            .id("bot-pill")
            .max_w(relative(0.49))
            .h(px(36.))
            .pl(px(8.))
            .pr(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(18.))
            .bg(GLASS)
            .shadow(vec![ui::ring(HAIRLINE, 0.5), ui::shadow(rgba(0x00000014), 6., 20.)])
            .cursor_pointer()
            .hover(|s| s.bg(WELL))
            .child(ui::mascot(Look::decode(&bot.avatar), 22., mood))
            .child(div().min_w_0().truncate().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(bot.name.clone()))
            .child(icon("chevron-down", 12., TEXT))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_bot_panel(window, cx)));
        let toggle = (!panel_shown).then(|| {
            div()
                .id("bot-panel-toggle")
                .size(px(32.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(FILL_2)
                .hover(|s| s.bg(FILL_4))
                .child(icon("sidebar-right", 16., TEXT_2))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_bot_panel(window, cx)))
        });
        let (pad, lead) = self.bar_start(14., cx);
        crate::desktop::chrome::drag_area(div())
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(crate::bot_chat::BAR_HEIGHT))
            .pl(px(pad))
            .pr(px(16.))
            .flex()
            .items_center()
            .when_some(crate::panels::bare_card(), |d, fade| {
                d.bg(linear_gradient(180., linear_color_stop(fade, 0.45), linear_color_stop(fade.opacity(0.), 1.)))
            })
            .children(lead)
            .child(div().absolute().top(px(12.)).left_0().right_0().flex().justify_center().child(pill))
            .child(
                div()
                    .ml_auto()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .children((self.bot_screens.tab == Tab::Chat).then(|| self.tasks_button(bot, cx)).flatten())
                    .children((self.bot_screens.tab == Tab::Chat).then(|| self.thread_toggle(bot, cx)))
                    .children(toggle),
            )
    }

    fn bot_run_model<'a>(&'a self, bot: &'a BotInfo) -> &'a str {
        let agent = bot.harness();
        let model = if bot.model.is_empty() && !bot.terminal_id.is_empty() {
            self.agents.in_terminal(&bot.terminal_id).filter(|a| a.provider == agent).and_then(|a| a.model.as_deref()).unwrap_or_default()
        } else {
            &bot.model
        };
        self.listed_model(agent, model).map_or(model, |m| m.value.as_str())
    }

    pub(crate) fn bot_run_controls(&mut self, bot: &BotInfo, cx: &mut Context<Self>) -> Div {
        let agent = bot.harness();
        self.load_models_of(agent, cx);
        let model = self.bot_run_model(bot);
        let name = listed_name(model, self.offered_models(agent));
        let levels = self.efforts_on(agent, model);
        let effort = if bot.effort.is_empty() { "Default".to_string() } else { effort_label(&bot.effort) };
        let pill = div()
            .id("bot-harness")
            .max_w_full()
            .h(px(32.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(16.))
            .bg(CARD)
            .shadow(vec![ui::ring(SEPARATOR, 1.)])
            .hover(|s| s.bg(FILL_4))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(TEXT)
            .child(theme::provider_icon(agent, 13., TEXT_2))
            .child(div().min_w_0().truncate().child(name))
            .when(!levels.is_empty(), |d| d.child(div().flex_none().border_l_1().border_color(SEPARATOR).pl(px(7.)).text_color(TEXT_2).child(effort)))
            .child(icon("chevron-down", 11., TEXT_2));
        let pill = ui::popover_trigger(
            pill,
            self.bot_screens.menu.is_some(),
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.close_menus(cx);
                this.models.retry();
                this.bot_screens.menu = Some(RunMenu::models());
                cx.notify();
            }),
        );
        let menu = self.bot_screens.menu.as_ref().map(|menu| {
            let list = ui::pop(div().occlude().w(px(256.)).p(px(4.)).rounded(px(R_POPOVER)).flex().flex_col()).bg(SEARCH_SURFACE);
            let list = match menu {
                RunMenu::Agents => list.child(self.harness_menu(bot, cx)),
                RunMenu::Models { slider, scroll } => {
                    let id = bot.id.clone();
                    let mut list = list
                        .child(ui::menu_label("Agent"))
                        .child(
                            ui::menu_pick("bot-agent", theme::provider_icon(agent, 13., TEXT), theme::provider_name(agent), false)
                                .child(icon("chevron-right", 12., TEXT_2))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.bot_screens.menu = Some(RunMenu::Agents);
                                    cx.notify();
                                })),
                        )
                        .child(ui::menu_divider())
                        .child(ui::menu_label("Model"))
                        .child(self.bot_models(bot, model, scroll, cx));
                    if !levels.is_empty() {
                        let mut levels = levels;
                        levels.retain(|l| l != "default");
                        levels.insert(0, "default".into());
                        let on = if bot.effort.is_empty() { &levels[0] } else { &bot.effort };
                        let pick: crate::composer::launch::Pick = std::rc::Rc::new(move |this, value, cx| {
                            let effort = if value == "default" { String::new() } else { value };
                            this.change_bot_run(&id, Change::Effort(effort), cx);
                        });
                        list = list.child(effort_slider("bot-effort", "Effort", (&levels, Some(on)), slider, pick, cx));
                    }
                    list
                }
            };
            let list = list.on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.bot_screens.menu = None;
                cx.notify();
            }));
            ui::dropdown_right(38., ui::menu_in("bot-harness-menu", list))
        });
        div().relative().w_full().flex().justify_center().child(pill).children(menu)
    }

    fn bot_models(&self, bot: &BotInfo, current: &str, scroll: &UniformListScrollHandle, cx: &mut Context<Self>) -> Div {
        let offered = self.offered_models(bot.harness());
        let rows: Vec<_> = model_options(offered, current).map(|(value, name, _)| (value.to_string(), name.to_string(), value == current)).collect();
        if rows.is_empty() {
            return ui::menu_label(if self.models.loading(bot.harness()) { "Loading models…" } else { "Agent default" });
        }
        let id = bot.id.clone();
        let frame = div().h(px(32. * rows.len().min(4) as f32));
        pick_list(
            "bot-models",
            rows.len(),
            scroll,
            frame,
            |list| list.size_full(),
            move |_, i, cx| {
                let (value, label, checked) = &rows[i];
                let (id, value) = (id.clone(), value.clone());
                div()
                    .id(("bot-model", i))
                    .w_full()
                    .h(px(32.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .hover(|s| s.bg(FILL_2))
                    .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                    .when(*checked, |d| d.child(icon("check", 13., TEXT_2)))
                    .on_click(cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| this.change_bot_run(&id, Change::Model(value.clone()), cx)))
            },
            cx,
        )
    }

    fn change_bot_run(&mut self, id: &str, change: Change, cx: &mut Context<Self>) {
        let Some(bot) = self.agents.bots.bot(id) else { return };
        let Some(mut patch) = patch(bot, change) else { return };
        let agent = bot.harness();
        let current = self.bot_run_model(bot).to_owned();
        if let Some(model) = &patch.model {
            let key = |m: String| (id.to_string(), agent.to_string(), m);
            let levels = self.efforts_on(agent, model);
            let saved = &mut self.bot_screens.efforts;
            saved.insert(key(current.clone()), bot.effort.clone());
            let effort = saved.get(&key(model.clone())).filter(|e| levels.contains(e)).cloned().unwrap_or_default();
            if effort != bot.effort {
                patch.effort = Some(effort);
            }
            if let Some(RunMenu::Models { slider, .. }) = &mut self.bot_screens.menu {
                *slider = Default::default();
            }
        }
        // Until its Home renews after a harness switch, the live chat still runs the old harness.
        if self.agents.settings_offered()
            && let Some(chat) = self.live_chat(bot).filter(|c| self.agents.get(c).is_some_and(|a| a.provider == agent))
        {
            let model = patch.model.as_deref().unwrap_or_default();
            let target = patch.model.as_deref().unwrap_or(&current);
            let effort = patch.effort.as_deref().unwrap_or(&bot.effort);
            let effort = if effort.is_empty() { self.listed_model(agent, target).map_or("", |m| &m.default_effort) } else { effort };
            if !model.is_empty() || !effort.is_empty() {
                self.outbox.settings(&chat, model, effort);
            }
        }
        self.save_bot_settings(id, &patch);
        cx.notify();
    }

    fn harness_menu(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Div {
        let agent = bot.harness();
        let choices = self.bot_choices();
        let available = choices.available(&bot.host);
        let harnesses = available.iter().filter(|h| h.pickable() && bot.host_error.is_empty()).enumerate().map(|(i, h)| {
            let (bot_id, change) = (bot.id.clone(), Change::Harness(h.id.to_string()));
            let b = bot.clone();
            ui::menu_pick(("bot-harness-pick", i), theme::provider_icon(h.id, 13., TEXT), theme::provider_name(h.id), h.id == agent).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.bot_screens.menu = Some(RunMenu::models());
                    if let Some(patch) = patch(&b, change.clone()) {
                        this.outbox.local.bot_update(&bot_id, &patch);
                    }
                    cx.notify();
                },
            ))
        });
        div()
            .flex()
            .flex_col()
            .children((!bot.host_error.is_empty() || !available.iter().any(Harness::pickable)).then(|| ui::menu_label("No available harnesses")))
            .children(harnesses)
    }

    /// One of the bot's pages: the tabs to the others and back to the chat, its title, and the page in a centred column.
    fn bot_tab_page(&mut self, bot: &BotInfo, tab: Tab, cx: &mut Context<Self>) -> Div {
        let back = ui::button("bot-tab-back", Variant::Ghost, Some("arrow-left"), "Chat")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.change_tab(Tab::Chat, cx)));
        let tabs =
            ui::segmented_control("bot-tabs", &Tab::PAGES.map(|t| (t, t.name())), tab, false, cx.listener(|this, t: &Tab, _, cx| this.change_tab(*t, cx)));
        let head = div().flex().items_center().gap(px(10.)).child(back).child(tabs);
        let title = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().text_size(px(24.)).font_weight(FontWeight::BOLD).text_color(TEXT).child(tab.name()))
            .child(div().text_size(px(13.)).text_color(TEXT_2).child(tab.line(&bot.name)));
        let body: AnyElement = match tab {
            Tab::Chat | Tab::Tasks => div().into_any_element(),
            Tab::Automations => self.wakes_view(bot, cx).rounded(px(14.)).bg(SURFACE_SOLID).shadow(vec![ui::ring(HAIRLINE, 1.)]).into_any_element(),
            Tab::Connectors => {
                self.bot_screens.connectors.update(cx, |c, cx| c.set(bot, cx));
                div().child(self.bot_screens.connectors.clone()).into_any_element()
            }
            Tab::Memory => {
                let scopes = super::memory::logic::scopes(&bot.projects, &self.store.ids);
                let now = crate::util::now_ms();
                let lessons = (self.agents.bots.drafts.iter())
                    .filter(|d| {
                        d.kind == "memory" && d.bot_id == bot.id && crate::bot_chat::proposal::shown(Some(d), now) == crate::bot_chat::proposal::Shown::Open
                    })
                    .map(|d| super::memory::logic::lesson(d, &scopes))
                    .collect();
                let frame = super::memory::Frame {
                    bot: bot.id.clone(),
                    name: bot.name.clone(),
                    memory: self.agents.bots.memory.get(&bot.id).cloned(),
                    scopes,
                    lessons,
                };
                self.bot_screens.memory.update(cx, |m, cx| m.set(frame, cx));
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(self.soul_part(bot, Part::Soul, cx))
                    .child(
                        div()
                            .h(px(420.))
                            .rounded(px(14.))
                            .bg(SURFACE_SOLID)
                            .shadow(vec![ui::ring(HAIRLINE, 1.)])
                            .overflow_hidden()
                            .child(self.bot_screens.memory.clone()),
                    )
                    .into_any_element()
            }
            Tab::Abilities => self.soul_part(bot, Part::Skills, cx).into_any_element(),
            Tab::Settings => {
                div().flex().flex_col().gap(px(16.)).child(self.soul_part(bot, Part::Settings, cx)).child(self.danger_zone(bot, cx)).into_any_element()
            }
        };
        let column =
            div().w_full().max_w(px(720.)).mx_auto().px(px(24.)).pt(px(14.)).pb(px(40.)).flex().flex_col().gap(px(18.)).child(head).child(title).child(body);
        div().flex_1().min_h_0().child(div().id("bot-tab-page").size_full().overflow_y_scroll().child(column))
    }

    fn soul_part(&mut self, bot: &BotInfo, part: Part, cx: &mut Context<Self>) -> Div {
        let agent = bot.harness();
        if part == Part::Settings {
            self.load_models_of(agent, cx);
        }
        let frame = super::soul::Frame {
            bot: bot.clone(),
            skills: self.agents.bots.skills.get(&bot.id).cloned().unwrap_or_default(),
            drafts: self.agents.bots.drafts.clone(),
            board_limit: self.agents.board.limit,
            harnesses: agents::providers::IDS.into_iter().map(|id| Harness::of(id, self.agents.provider_info(id))).collect(),
            models: model_choices(agent, self.offered_models(agent)),
            efforts: self.efforts_on(agent, &bot.model),
            computers: self.bot_computers(),
        };
        self.bot_screens.soul.update(cx, |s, cx| {
            s.part = part;
            s.set(frame, cx)
        });
        div().child(self.bot_screens.soul.clone())
    }

    pub(crate) fn bot_computers(&self) -> Vec<Choice> {
        let hosts = &self.fleet.hosts;
        computers(channel::this_machine!(), hosts.list.iter().map(|h| (Computer { id: h.id.clone(), name: self.host_name(&h.id) }, hosts.links.get(&h.id))))
    }

    /// A problem not tied to one message, in the failed tint with ✕; shut, it stays shut while it says the same.
    fn problem_banner(&self, bot: &BotInfo, text: String, buttons: impl IntoIterator<Item = Stateful<Div>>, cx: &mut Context<Self>) -> Option<Div> {
        let key = (bot.id.clone(), text.clone());
        if self.bot_screens.dismissed.contains(&key) {
            return None;
        }
        let close = ui::icon_button_sized("bot-banner-close", "x", 22., FAILED_TEXT).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.bot_screens.dismissed.insert(key.clone());
            cx.notify();
        }));
        Some(banner(Some(icon("state-failed", 15., FAILED).into_any_element()), text, buttons).bg(FAILED_BG).pl(px(12.)).pr(px(6.)).child(close))
    }

    /// The bot's harness has accounts on its computer, but none signed in.
    fn signed_out_banner(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Option<Div> {
        let host: crate::accounts::Host = (!bot.host.is_empty()).then(|| bot.host.clone());
        if !crate::accounts::signed_out(self.accounts.list(&host), bot.harness()) {
            return None;
        }
        let place = if bot.host.is_empty() { "this Mac".to_string() } else { self.host_name(&bot.host) };
        let text = format!("{} is signed out on {place}.", theme::provider_name(bot.harness()));
        let scope = if bot.host.is_empty() { crate::settings::accounts::Scope::ThisMac } else { crate::settings::accounts::Scope::Machine(bot.host.clone()) };
        let sign_in = super::soul::small("bot-sign-in", Variant::Secondary, "Sign in").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.open_settings(&crate::actions::OpenSettings, window, cx);
            this.settings.update(cx, |s, _| s.accounts_view.scope = scope.clone());
            this.show_section(crate::settings::Section::Accounts, cx);
        }));
        self.problem_banner(bot, text, [sign_in], cx)
    }

    fn host_banner(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Option<Div> {
        let id = bot.id.clone();
        let retry = super::soul::small("bot-host-retry", Variant::Secondary, "Retry")
            .on_click(cx.listener(move |this, _: &ClickEvent, _, _| _ = this.outbox.local.bot_open(&id)));
        let id = bot.id.clone();
        let here = super::soul::small("bot-run-here", Variant::Secondary, "Run here instead").on_click(cx.listener(move |this, _: &ClickEvent, _, _| {
            // pocketd opens the home chat of a bot it moves; asking too would race it.
            this.bot_screens.opened.insert(id.clone());
            this.outbox.local.bot_update(&id, &BotPatch { host: Some(String::new()), ..Default::default() });
        }));
        self.problem_banner(bot, bot.host_error.clone(), [retry, here], cx)
    }

    fn danger_zone(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Div {
        let id = bot.id.clone();
        let delete = ui::button("bot-settings-delete", Variant::Danger, Some("trash"), "Delete bot…")
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.ask_delete_bot(&id, window, cx)));
        div()
            .rounded(px(14.))
            .bg(SURFACE_SOLID)
            .shadow(vec![ui::ring(HAIRLINE, 1.)])
            .px(px(16.))
            .py(px(14.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child("Delete bot"))
                    .child(div().text_size(px(12.)).text_color(TEXT_3).child("Its soul, memory, skills and automations go. You can't undo it.")),
            )
            .child(delete)
    }

    fn empty_bots(&self, cx: &mut Context<Self>) -> Div {
        let new = ui::button("bots-empty-new", Variant::Primary, Some("plus"), "New bot")
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_new_bot_in(None, window, cx)));
        div().flex_1().flex().items_center().justify_center().child(
            div()
                .w(px(420.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.))
                .p(px(24.))
                .text_center()
                .child(ui::mascot(Look::default(), 110., Mood::Happy))
                .child(div().mt(px(6.)).text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child("Make your first bot"))
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .text_color(TEXT_2)
                        .child("A bot does a job for you and remembers how you like it done. When code needs changing, it starts a worker that opens the PR."),
                )
                .child(div().mt(px(6.)).child(new)),
        )
    }

    /// The family says hello: seven mascots hop in turn over a flat fill, and the owner can make a first bot.
    pub(crate) fn bot_welcome_view(&mut self, cx: &mut Context<Self>) -> Div {
        use ui::{Acc, Body};
        // Where each sits in the 440×230 stage, by its centre, and how big; the main bot in the middle.
        let family = [
            (Acc::None, Body::Ink, 220., 115., 72.),
            (Acc::Monocle, Body::Ink, 145., 52., 48.),
            (Acc::Glasses, Body::Violet, 295., 52., 48.),
            (Acc::Feather, Body::Blue, 365., 118., 48.),
            (Acc::Sprout, Body::Moss, 295., 182., 48.),
            (Acc::Band, Body::Cream, 145., 182., 48.),
            (Acc::Headphones, Body::Clay, 75., 118., 48.),
        ];
        let still = cx.reduce_motion() || self.capturing;
        let count = family.len();
        let stage = div().relative().h(px(230.)).bg(FILL_1).overflow_hidden().children(family.into_iter().enumerate().map(|(i, (acc, body, x, y, size))| {
            div().absolute().left(px(x - size / 2.)).top(px(y - size / 2.)).child(ui::hopping(
                ("bot-welcome-hop", i),
                Look { acc, body },
                size,
                i,
                count,
                14.,
                still,
            ))
        }));
        let later = ui::button("bot-welcome-later", Variant::Secondary, None, "Not now")
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close_overlay(window, cx)));
        let make = ui::button("bot-welcome-make", Variant::Primary, None, "Make a bot").on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.close_overlay(window, cx);
            this.open_new_bot_in(None, window, cx);
        }));
        let body = div()
            .p(px(24.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .text_center()
            .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child("Meet the bots"))
            .child(
                div().text_size(px(13.5)).line_height(px(20.)).text_color(TEXT_2).child("Each one takes a job, works on its own, and tells you how it went."),
            )
            .child(div().mt(px(10.)).flex().gap(px(8.)).child(later).child(make));
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(ui::sheet(div().w(px(440.)).flex().flex_col()).rounded(px(R_DIALOG)).overflow_hidden().occlude().child(stage).child(body))
    }

    pub(crate) fn delete_bot_view(&mut self, bot: &str, cx: &mut Context<Self>) -> Div {
        let Some(bot) = self.agents.bots.bot(bot).cloned() else { return div() };
        let autos = self.agents.automations.items.iter().filter(|a| a.bot_id == bot.id).count();
        let what = match autos {
            0 => "its soul, memory and skills".to_string(),
            n => format!("its soul, memory, skills and {}", crate::util::plural(n, "automation", "automations")),
        };
        let lead = div().flex().items_center().gap(px(10.)).child(ui::mascot(Look::decode(&bot.avatar), 44., Mood::Oops));
        let body = div()
            .text_size(px(13.))
            .line_height(px(19.))
            .text_color(TEXT_BODY)
            .child(format!("This deletes {what} for good. Its chats stay as ordinary sessions. You can't undo it."));
        let cancel = ui::button("bot-delete-cancel", Variant::Secondary, None, "Cancel")
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close_overlay(window, cx)));
        let id = bot.id.clone();
        let delete = ui::button("bot-delete-go", Variant::Danger, None, "Delete bot")
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.delete_bot(&id, window, cx)));
        ui::ruled_dialog(Some(lead), &format!("Delete {}?", bot.name), [body.into_any_element()], [cancel, delete])
    }
}
