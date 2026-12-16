use super::{Desktop, Status, View, action, age, worker_mark};
use crate::bots::colors::*;
use agents::bots::BotInfo;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl Desktop {
    pub(super) fn thread_assignee(&self) -> Option<BotInfo> {
        self.bot_screens.threads.assignee.as_deref().map_or_else(|| self.shown_bot(), |id| self.agents.bots.bot(id).cloned())
    }

    pub(super) fn thread_select(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let name = self.thread_assignee().map(|b| b.name).unwrap_or_else(|| "Select bot".into());
        action("thread-assignee", "chevron-down", &name).max_w(px(142.)).truncate().on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            let choosing = &mut this.bot_screens.threads.choosing;
            *choosing = !*choosing;
            cx.notify()
        }))
    }

    pub(crate) fn thread_inbox(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let composer = self.thread_composer("new", window, cx);
        let state = &self.bot_screens.threads;
        let mut threads = Vec::new();
        for bot in &self.agents.bots.bots {
            for task in self.thread_list(bot) {
                threads.push((bot, task, state.status(task)));
            }
        }
        threads.sort_by_key(|(_, d, status)| (*status, std::cmp::Reverse(d.created_at)));
        let filters = [None, Some(Status::Needs), Some(Status::Running), Some(Status::Unread), Some(Status::Waiting)];
        let tabs = filters
            .into_iter()
            .enumerate()
            .map(|(i, status)| {
                let count = threads.iter().filter(|r| status.is_none_or(|s| s == r.2)).count();
                let on = state.filter == status;
                div()
                    .id(("thread-filter", i))
                    .py(px(10.))
                    .flex()
                    .gap(px(6.))
                    .items_center()
                    .text_size(px(13.))
                    .text_color(if on { TEXT } else { TEXT_2 })
                    .cursor_pointer()
                    .border_b(px(2.))
                    .border_color(if on { TEXT } else { HAIRLINE })
                    .hover(|s| s.text_color(TEXT))
                    .child(status.map_or("All", Status::label))
                    .child(div().text_color(TEXT_3).child(count.to_string()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.bot_screens.threads.filter = status;
                        cx.notify()
                    }))
            })
            .collect::<Vec<_>>();
        let now = crate::util::now_ms();
        let rows = threads
            .into_iter()
            .filter(|t| state.filter.is_none_or(|s| s == t.2))
            .enumerate()
            .map(|(i, (bot, d, s))| {
                let detail = [
                    d.question.as_str(),
                    d.summary.as_str(),
                    d.steps.iter().find(|s| s.state == "cur").map_or("", |s| s.text.as_str()),
                    self.agents.get(&d.child_id).map_or("", |a| a.activity.as_str()),
                    d.branch.as_str(),
                ]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or(&d.agent);
                let row = div()
                    .id(("thread-item", i))
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(14.))
                    .py(px(14.))
                    .px(px(10.))
                    .cursor_pointer()
                    .child(worker_mark(d, "inbox", cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).text_color(TEXT).child(d.title.clone()))
                            .child(div().truncate().text_color(TEXT_2).text_size(px(12.5)).child(format!("{} · {detail}", bot.name))),
                    )
                    .child(div().flex_none().w(px(72.)).text_size(px(12.)).text_color(s.color()).child(s.label()))
                    .child(div().w(px(36.)).text_right().text_size(px(12.)).text_color(TEXT_3).child(age(d.created_at, now)))
                    .on_click(self.open_thread_action(bot, d, cx));
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .border_b_1()
                    .border_color(SEPARATOR)
                    .hover(|s| s.bg(FILL_1))
                    .child(row)
                    .child(action(("thread-beside", i), "split-right", "").on_click(self.open_thread_action(bot, d, cx)))
            })
            .collect::<Vec<_>>();
        let pick = state.choosing.then(|| {
            let list = self
                .agents
                .bots
                .bots
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    let id = b.id.clone();
                    action(("assign-bot", i), "bot", &b.name).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.bot_screens.threads.assignee = Some(id.clone());
                        this.bot_screens.threads.choosing = false;
                        cx.notify()
                    }))
                })
                .collect::<Vec<_>>();
            div().absolute().top(px(51.)).right(px(110.)).child(
                ui::pop(div().id("thread-bots").occlude().p(px(6.)).min_w(px(175.)).max_h(px(300.)).overflow_y_scroll().rounded(px(12.)))
                    .children(list)
                    .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        this.bot_screens.threads.choosing = false;
                        cx.notify()
                    })),
            )
        });
        let title = div()
            .flex()
            .items_center()
            .justify_between()
            .child(div().text_color(TEXT).text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).child("All threads"))
            .child(
                action("threads-return", "conversation", "Main chat")
                    .rounded_full()
                    .bg(FILL_1)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_threads(View::Home, cx))),
            );
        div().flex_1().min_w_0().min_h_0().flex().justify_center().child(
            div()
                .id("thread-inbox")
                .w_full()
                .max_w(px(650.))
                .p(px(20.))
                .overflow_y_scroll()
                .child(title)
                .child(div().mt(px(16.)).mb(px(16.)).relative().child(composer).children(pick.map(|p| deferred(p).with_priority(1))))
                .child(div().flex().flex_wrap().gap(px(16.)).border_b_1().border_color(SEPARATOR).children(tabs))
                .when(rows.is_empty(), |v| v.child(div().py(px(40.)).text_size(px(14.)).text_center().text_color(TEXT_2).child("No threads in this view")))
                .children(rows),
        )
    }
}

fn matches_search(query: &str, bot: &str, title: &str) -> bool {
    query.is_empty() || bot.to_lowercase().contains(query) || title.to_lowercase().contains(query)
}

impl Desktop {
    pub(crate) fn start_bot_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let homes: Vec<_> = self.agents.bots.bots.iter().filter_map(|b| self.live_chat(b)).collect();
        self.delegated_ask(homes);
        self.bot_screens.search.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
    }

    pub(crate) fn bot_search_view(&self, cx: &mut Context<Self>) -> Div {
        use gpui_kit::component::input::Input;
        use theme::icon;
        let search = &self.bot_screens.search;
        let q = search.read(cx).value().trim().to_lowercase();
        let mut rows = vec![];
        let mut threads = vec![];
        for (i, bot) in self.agents.bots.bots.iter().enumerate() {
            if matches_search(&q, &bot.name, "") {
                let id = bot.id.clone();
                rows.push(
                    search_row(("found-bot", i), ui::mascot(ui::Look::decode(&bot.avatar), 28., ui::Mood::Idle), &bot.name, &bot.job)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.close_overlay(window, cx);
                            this.open_bot(&id, window, cx);
                        }))
                        .into_any_element(),
                );
            }
            for d in self.thread_list(bot).iter().filter(|d| matches_search(&q, &bot.name, &d.title)) {
                threads.push((self.bot_screens.threads.status(d), bot, d));
            }
        }
        threads.sort_by_key(|(s, _, d)| (*s, std::cmp::Reverse(d.created_at)));
        let mut group = None;
        for (i, (status, bot, d)) in threads.into_iter().enumerate() {
            if group != Some(status) {
                rows.push(div().mt(px(16.)).mb(px(8.)).px(px(5.)).text_size(px(12.)).text_color(TEXT_2).child(status.label()).into_any_element());
                group = Some(status);
            }
            let detail = [&d.question, &d.summary, &d.branch].into_iter().find(|s| !s.is_empty()).map_or(status.label(), String::as_str);
            rows.push(
                search_row(("found-thread", i), worker_mark(d, "search", cx), &d.title, &format!("{} · {detail}", bot.name))
                    .child(icon("split-right", 14., TEXT_2))
                    .on_click(self.open_thread_action(bot, d, cx))
                    .into_any_element(),
            );
        }
        let close = ui::icon_button_sized("search-close", "x", 32., TEXT_2)
            .bg(FILL_2)
            .rounded_full()
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close_overlay(window, cx)));
        let new = ui::button("search-new", ui::Variant::Primary, Some("plus"), "New thread").h(px(36.)).px(px(18.)).text_size(px(14.)).rounded_full().on_click(
            cx.listener(|this, _: &ClickEvent, window, cx| {
                this.close_overlay(window, cx);
                this.change_tab(crate::bots::tab::Tab::Chat, cx);
                this.show_threads(View::Inbox, cx);
                this.focus_thread_input("new", window, cx);
            }),
        );
        let results = div()
            .id("bot-results")
            .min_h_0()
            .overflow_y_scroll()
            .when(rows.is_empty(), |d| d.child(div().py(px(24.)).text_center().text_color(TEXT_2).child("No matches")))
            .children(rows);
        let field = div()
            .h(px(38.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .rounded(px(11.))
            .bg(SEARCH_FIELD)
            .shadow(vec![ui::ring(ACCENT_RING, 3.)])
            .child(div().flex_1().min_w_0().child(Input::new(search).appearance(false).p_0().text_size(px(14.))))
            .when(!q.is_empty(), |d| {
                d.child(ui::icon_button_sized("search-clear", "x", 20., TEXT).on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.bot_screens.search.update(cx, |s, cx| {
                        s.set_value("", window, cx);
                        s.focus(window, cx);
                    });
                })))
            });
        let sheet = ui::sheet(
            div().occlude().flex().flex_col().w(px(630.)).max_w(relative(0.92)).max_h(relative(0.85)).px(px(24.)).pt(px(22.)).pb(px(20.)).gap(px(20.)),
        )
        .rounded(px(theme::R_DIALOG))
        .bg(SEARCH_SURFACE)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .text_size(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(TEXT)
                .child("Search")
                .child(close),
        )
        .child(field)
        .child(results)
        .child(div().flex().flex_none().justify_end().child(new));
        div().absolute().inset_0().flex().items_center().justify_center().child(sheet)
    }
}

fn search_row(id: (&'static str, usize), mark: impl IntoElement, title: &str, detail: &str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .py(px(10.))
        .px(px(12.))
        .bg(CARD)
        .rounded(px(14.))
        .border_1()
        .border_color(HAIRLINE)
        .cursor_pointer()
        .hover(|s| s.bg(WELL))
        .child(mark)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().text_size(px(13.)).text_color(TEXT).child(title.to_owned()))
                .when(!detail.is_empty(), |d| d.child(div().truncate().text_size(px(12.)).text_color(TEXT_2).child(detail.to_owned()))),
        )
}

#[cfg(test)]
mod tests {
    use super::matches_search;

    #[test]
    fn search_includes_the_owners_threads_and_matches_partial_titles() {
        assert!(matches_search("scout", "Scout", "Checkout"));
        assert!(matches_search("check", "Scout", "Checkout"));
        assert!(!matches_search("check", "Scout", ""));
        assert!(matches_search("", "Scout", "Checkout"));
    }
}
