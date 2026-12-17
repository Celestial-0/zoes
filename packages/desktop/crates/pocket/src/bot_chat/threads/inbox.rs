use super::{Desktop, Overlay, Status, unread_dot, worker_mark};
use crate::bots::colors::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

fn matches_search(query: &str, bot: &str, title: &str) -> bool {
    query.is_empty() || bot.to_lowercase().contains(query) || title.to_lowercase().contains(query)
}

impl Desktop {
    pub(crate) fn start_bot_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let homes: Vec<_> = self.agents.bots.bots.iter().filter_map(|b| self.live_chat(b)).collect();
        self.delegated_ask(homes);
        let focused = self.overlay == Some(Overlay::BotSearch);
        self.bot_screens.search.update(cx, |s, cx| {
            s.set_value("", window, cx);
            if focused {
                s.focus(window, cx);
            } else {
                window.focus(&self.root, cx);
            }
        });
    }

    pub(crate) fn bot_search_view(&self, cx: &mut Context<Self>) -> Div {
        use gpui_kit::component::input::Input;
        use theme::icon;
        let search = &self.bot_screens.search;
        let all = self.overlay == Some(Overlay::AllThreads);
        let q = search.read(cx).value().trim().to_lowercase();
        let mut rows = vec![];
        let mut threads = vec![];
        for (i, bot) in self.agents.bots.bots.iter().enumerate() {
            if !all && matches_search(&q, &bot.name, "") {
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
            for d in self.thread_list(bot).into_iter().filter(|d| matches_search(&q, &bot.name, &d.title)) {
                let status = if self.proof_for(&d.task_id).is_some_and(|p| p.merged) { Status::Done } else { Status::of(d) };
                threads.push((status, bot, d));
            }
        }
        threads.sort_by_key(|(s, _, d)| (*s, std::cmp::Reverse(d.created_at)));

        let mut i = 0;
        for group in threads.chunk_by(|a, b| a.0 == b.0) {
            rows.push(
                div()
                    .mt(px(22.))
                    .mb(px(9.))
                    .px(px(5.))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(TEXT_2)
                    .child(group[0].0.label())
                    .into_any_element(),
            );
            let mut card = div().w_full().bg(CARD).rounded(px(14.)).border_1().border_color(HAIRLINE).overflow_hidden();
            for (j, (status, bot, d)) in group.iter().enumerate() {
                let detail = if d.queued_for == "start" {
                    "Starts when you press Start"
                } else if d.ask.is_some() {
                    "Permission requested"
                } else {
                    [&d.question, &d.summary, &d.branch].into_iter().find(|s| !s.is_empty()).map_or(status.label(), String::as_str)
                };
                card = card.child(
                    search_row(("found-thread", i), worker_mark(d, "search", cx), &d.title, &format!("{} · {detail}", bot.name))
                        .rounded_none()
                        .border_0()
                        .when(j > 0, |r| r.border_t_1().border_color(HAIRLINE))
                        .when(self.bot_screens.threads.unread(d), |r| r.child(unread_dot()))
                        .child(icon("split-right", 14., TEXT_BODY))
                        .on_click(self.open_thread_action(bot, d, cx)),
                );
                i += 1;
            }
            rows.push(card.into_any_element());
        }
        let close = ui::icon_button_sized("search-close", "x", 32., TEXT_2)
            .bg(FILL_2)
            .rounded_full()
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close_overlay(window, cx)));
        let new = ui::button("search-new", ui::Variant::Primary, Some("plus"), "New thread").h(px(36.)).px(px(18.)).text_size(px(14.)).rounded_full().on_click(
            cx.listener(|this, _: &ClickEvent, window, cx| {
                this.close_overlay(window, cx);
                this.change_tab(crate::bots::tab::Tab::Chat, cx);
                this.open(Overlay::NewThread, window, cx);
            }),
        );
        let results = div()
            .id("bot-results")
            .mt(px(if all { 16. } else { 12. }))
            .min_h_0()
            .overflow_y_scroll()
            .when(rows.is_empty(), |d| d.child(div().py(px(24.)).text_center().text_color(TEXT_2).child(if all { "No threads yet" } else { "No matches" })))
            .children(rows);
        let field = div()
            .mt(px(23.))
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
        let sheet = ui::sheet(div().occlude().flex().flex_col().w(px(630.)).max_w(relative(0.92)).max_h(relative(0.85)).px(px(24.)).pt(px(22.)).pb(px(20.)))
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
                    .child(if all { "All threads" } else { "Search" })
                    .child(close),
            )
            .children((!all).then_some(field))
            .child(results)
            .child(div().mt(px(20.)).flex().flex_none().justify_end().child(new));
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
        .px(px(10.))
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
                .child(div().truncate().line_height(px(18.)).text_size(px(13.)).text_color(TEXT).child(title.to_owned()))
                .when(!detail.is_empty(), |d| d.child(div().truncate().line_height(px(17.)).text_size(px(12.)).text_color(TEXT_2).child(detail.to_owned()))),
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
