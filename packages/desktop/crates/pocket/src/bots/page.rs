//! The Bots page's main pane: the floating title pill with the bot's menu, its chat or one of its pages, the Activity
//! panel beside them, the empty and loading states, and the Delete dialog.

use super::list::logic;
use super::panel;
use super::soul::Part;
use super::soul::settings::{Choice, Computer, Harness, computers, model_choices};
use super::tab::Tab;
use crate::desktop::Desktop;
use agents::bots::{BotInfo, BotPatch};
use gpui_kit::*;
use theme::*;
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

fn banner(text: impl Into<SharedString>, buttons: impl IntoIterator<Item = Stateful<Div>>) -> Div {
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
        let now = crate::util::now_ms();
        let said = logic::said(&bot, &self.agents.list, &self.agents.pending, now);
        let tab = self.bot_screens.tab;
        let width = window.viewport_size().width.as_f32();
        let shows = panel::logic::shows(self.bot_screens.panel, width);
        let bar = self.bot_bar(&bot, shows, cx);
        let main = match tab {
            Tab::Chat => self.bot_chat(&bot, window, cx),
            page => self.bot_tab_page(&bot, page, cx).pt(px(52.)),
        };
        let side = shows.then(|| self.bot_panel(&bot, said.mood, said.line.clone(), cx));
        let column = div().relative().flex_1().min_w_0().min_h_0().flex().flex_col().child(main).child(bar);
        page.child(div().relative().flex_1().min_h_0().flex().child(column).children(side))
    }

    fn bot_chat(&mut self, bot: &BotInfo, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let id = bot.id.clone();
        let paused = bot.paused.then(|| {
            banner(
                format!("{} is paused. Your messages and its automations wait until you wake it.", bot.name),
                [super::soul::small("bot-resume", Variant::Secondary, "Wake")
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_bot_paused(&id, false, cx)))],
            )
        });
        let unreachable = (!bot.host_error.is_empty()).then(|| self.host_banner(bot, cx));
        let setup = (!bot.paused).then(|| super::setup::steps(bot)).flatten();
        let chat = if let Some(steps) = setup {
            self.bot_setup(bot, &steps, cx)
        } else if bot.terminal_id.is_empty() {
            centred(if bot.paused {
                "Paused. Nothing runs until you wake it.".to_string()
            } else if unreachable.is_some() {
                format!("{} runs on {}. Its chat opens here once it can be reached.", bot.name, self.host_name(&bot.host))
            } else {
                format!("{} is starting. Its chat opens here once it's ready.", bot.name)
            })
        } else {
            self.bot_chat_view(bot, window, cx)
        };
        let banners = (paused.is_some() || unreachable.is_some()).then(|| div().pt(px(52.)).flex().flex_col().children(paused).children(unreachable));
        div().flex_1().min_h_0().flex().flex_col().children(banners).child(chat)
    }

    /// The pill in the middle of the title bar: the bot's mascot and name, opening its menu.
    /// The floating toolbar over the chat: the bot's title pill (its menu) in the middle, Pause or Wake and, with the
    /// panel hidden, its toggle at the end, over a fade from the window colour.
    fn bot_bar(&mut self, bot: &BotInfo, panel_shown: bool, cx: &mut Context<Self>) -> Div {
        let open = self.bot_screens.menu;
        let pill = div()
            .id("bot-pill")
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
            .hover(|s| s.bg(FILL_4))
            .child(ui::mascot(Look::decode(&bot.avatar), 22., Mood::Idle))
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(bot.name.clone()));
        let pill = ui::popover_trigger(
            pill,
            open,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.close_menus(cx);
                this.bot_screens.menu = true;
                cx.notify();
            }),
        );
        let menu = if open { Some(self.bot_menu(bot, cx).into_any_element()) } else { None };
        let (id, paused) = (bot.id.clone(), bot.paused);
        let pause = div()
            .id("bot-pause")
            .h(px(32.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(16.))
            .bg(GLASS)
            .shadow(vec![ui::ring(HAIRLINE, 0.5)])
            .hover(|s| s.bg(FILL_4))
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(TEXT)
            .child(icon(if paused { "play" } else { "status-paused" }, 12., TEXT))
            .child(if paused { "Wake" } else { "Pause" })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_bot_paused(&id, !paused, cx)));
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
                .tooltip(|window, cx| {
                    let keys = crate::settings::hint(&crate::bots::ToggleBotPanel, cx).map(|k| format!(" ({k})")).unwrap_or_default();
                    gpui_kit::component::tooltip::Tooltip::new(format!("Show panel{keys}")).build(window, cx)
                })
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_bot_panel(window, cx)))
        });
        let (pad, lead) = self.bar_start(14., cx);
        // The page under the chat is the window's glass, so the fade is too.
        let fade = Hsla::from(WINDOW);
        crate::desktop::chrome::drag_area(div())
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(60.))
            .pl(px(pad))
            .pr(px(14.))
            .flex()
            .items_center()
            .bg(linear_gradient(180., linear_color_stop(fade, 0.45), linear_color_stop(fade.opacity(0.), 1.)))
            .children(lead)
            .child(div().absolute().top(px(12.)).left_0().right_0().flex().justify_center().child(div().relative().child(pill).children(menu)))
            .child(div().ml_auto().flex().items_center().gap(px(8.)).child(pause).children(toggle))
    }

    fn bot_menu(&self, bot: &BotInfo, cx: &mut Context<Self>) -> impl IntoElement {
        let pages = std::iter::once(Tab::Chat).chain(Tab::PAGES).enumerate().map(|(i, tab)| {
            ui::menu_pick(("bot-menu-tab", i), icon(tab.icon(), 13., TEXT_2), tab.name(), self.bot_screens.tab == tab)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.change_tab(tab, cx)))
        });
        let id = bot.id.clone();
        let look = ui::menu_row("bot-menu-look", "sparkle", "Edit look", None).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.bot_screens.menu = false;
            this.open_edit_look(&id, window, cx);
        }));
        let (id, paused) = (bot.id.clone(), bot.paused);
        let pause = ui::menu_row("bot-menu-pause", if paused { "play" } else { "status-paused" }, if paused { "Wake" } else { "Pause" }, None)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_bot_paused(&id, !paused, cx)));
        let id = bot.id.clone();
        let delete = ui::danger_row("bot-menu-delete", "trash", "Delete bot…")
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.ask_delete_bot(&id, window, cx)));
        let list = ui::pop(div().occlude().w(px(220.)).p(px(4.)).rounded(px(R_POPOVER)).flex().flex_col())
            .children(pages)
            .child(ui::menu_divider())
            .child(look)
            .child(pause)
            .child(ui::menu_divider())
            .child(delete)
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.bot_screens.menu = false;
                cx.notify();
            }));
        div().absolute().top(px(42.)).left(px(-50.)).child(ui::menu_in("bot-menu-in", list))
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
            Tab::Chat => div().into_any_element(),
            Tab::Automations => self.wakes_view(bot, cx).rounded(px(14.)).bg(SURFACE).shadow(vec![ui::ring(HAIRLINE, 1.)]).into_any_element(),
            Tab::Connectors => {
                self.bot_screens.connectors.update(cx, |c, cx| c.set(bot, cx));
                div().child(self.bot_screens.connectors.clone()).into_any_element()
            }
            Tab::Memory => {
                let frame = super::memory::Frame { bot: bot.id.clone(), name: bot.name.clone(), memory: self.agents.bots.memory.get(&bot.id).cloned() };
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
                            .bg(SURFACE)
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

    fn bot_computers(&self) -> Vec<Choice> {
        let hosts = &self.fleet.hosts;
        computers(channel::this_machine!(), hosts.list.iter().map(|h| (Computer { id: h.id.clone(), name: self.host_name(&h.id) }, hosts.links.get(&h.id))))
    }

    fn host_banner(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Div {
        let id = bot.id.clone();
        let retry = super::soul::small("bot-host-retry", Variant::Secondary, "Retry")
            .on_click(cx.listener(move |this, _: &ClickEvent, _, _| _ = this.outbox.local.bot_open(&id)));
        let id = bot.id.clone();
        let here = super::soul::small("bot-run-here", Variant::Secondary, "Run here instead").on_click(cx.listener(move |this, _: &ClickEvent, _, _| {
            // pocketd opens the home chat of a bot it moves; asking too would race it.
            this.bot_screens.opened.insert(id.clone());
            this.outbox.local.bot_update(&id, &BotPatch { host: Some(String::new()), ..Default::default() });
        }));
        banner(bot.host_error.clone(), [retry, here])
    }

    fn danger_zone(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Div {
        let id = bot.id.clone();
        let delete = ui::button("bot-settings-delete", Variant::Danger, Some("trash"), "Delete bot…")
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.ask_delete_bot(&id, window, cx)));
        div()
            .rounded(px(14.))
            .bg(SURFACE)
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
