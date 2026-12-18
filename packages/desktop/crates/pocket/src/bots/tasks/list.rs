//! The Tasks page's frame and its list: the bot's name back to its Chat, the group filter, each group under its
//! heading, and the detail beside the list, or in its place while the page is narrow.

use super::logic::{self, Line};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use agents::bots::tasks::{TaskCounts, TaskGroup, TaskRow};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::{R_POPOVER, icon};
use ui::{Look, Mood, Variant};

pub(super) fn symbol(g: TaskGroup, size: f32) -> Svg {
    icon(logic::icon(g), size, logic::color(g))
}

fn count(n: impl ToString) -> Div {
    div().text_size(px(12.)).text_color(TEXT_2).child(n.to_string())
}

impl Desktop {
    pub(crate) fn tasks_page(&mut self, bot: &BotInfo, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let width = self.bot_screens.tasks.width.get();
        let narrow = width < logic::NARROW;
        let (groups, counts, filter, listed, more, selected) = match self.agents.tasks.bots.get(&bot.id) {
            Some(b) => (b.rows.iter().map(|r| r.group).collect(), b.counts, b.filter, b.listed, b.cursor.is_some() && !b.stale, b.selected.clone()),
            None => (Vec::new(), None, None, false, false, None),
        };
        let empty = groups.is_empty();
        let stale = self.agents.tasks.bots.get(&bot.id).is_some_and(|b| b.stale);
        self.bot_screens.tasks.relist(logic::lines(&groups));
        let reading = self.bot_screens.tasks.reading.contains(&bot.id) && selected.is_some();
        let (pad, lead) = self.bar_start(10., cx);
        let header = crate::desktop::chrome::drag_area(div())
            .h(px(50.))
            .pl(px(pad))
            .pr(px(10.))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .children(lead)
            .child(
                div()
                    .id("tasks-identity")
                    .h(px(30.))
                    .px(px(8.))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(FILL_3))
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(TEXT)
                    .child(div().truncate().child(bot.name.clone()))
                    .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new("Back to chat").build(window, cx))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.change_tab(super::Tab::Chat, cx))),
            )
            .child(self.task_filter(filter, counts.unwrap_or_default(), cx));
        let probe = {
            let width = self.bot_screens.tasks.width.clone();
            canvas(
                move |bounds, window, _| {
                    let w = f32::from(bounds.size.width);
                    if (width.get() - w).abs() >= 1. {
                        width.set(w);
                        window.refresh();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
        };
        let body: AnyElement = if stale && !listed {
            div().into_any_element()
        } else if !listed {
            centred_note("Loading tasks…").into_any_element()
        } else if empty {
            self.tasks_empty(bot, counts.map_or(0, |c| c.total()), cx).into_any_element()
        } else {
            self.task_list(&bot.id, more, cx).into_any_element()
        };
        let body = div().flex_1().min_h_0().flex().flex_col().when(stale, |d| d.child(self.stale_note(None, cx))).child(body);
        let detail = selected.filter(|_| listed && (!narrow || reading)).map(|task| self.task_detail(bot, &task, narrow, window, cx));
        let page = div().relative().flex_1().min_w_0().min_h_0().flex().bg(theme::Token::new(0xf4f4f6ff, 0x151516ff)).child(probe);
        if narrow {
            return match detail {
                Some(detail) => page.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(header)
                        .child(div().flex_1().min_h_0().flex().flex_col().px(px(8.)).pb(px(8.)).child(detail)),
                ),
                None => page.child(div().flex_1().min_w_0().flex().flex_col().child(header).child(body)),
            };
        }
        let side = div().w(px(logic::list_width(width))).flex_none().h_full().flex().flex_col().child(header).child(body);
        let main = div().flex_1().min_w_0().flex().flex_col().p(px(8.)).pl_0().children(detail);
        page.child(side).child(main)
    }

    fn task_filter(&self, filter: Option<TaskGroup>, counts: TaskCounts, cx: &mut Context<Self>) -> Div {
        let label = filter.map_or("All tasks", TaskGroup::label);
        let shown = filter.map_or(counts.total(), |g| counts.get(g));
        let open = self.bot_screens.tasks.menu;
        let button = div()
            .id("tasks-filter")
            .h(px(30.))
            .px(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .rounded(px(6.))
            .bg(FILL_2)
            .hover(|s| s.bg(FILL_3))
            .cursor_pointer()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(TEXT_BODY)
            .children(filter.map(|g| symbol(g, 14.)))
            .child(label)
            .child(count(shown))
            .child(icon("chevron-down", 13., TEXT_2));
        let button = ui::popover_trigger(
            button,
            open,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.close_menus(cx);
                this.bot_screens.tasks.menu = true;
                cx.notify();
            }),
        );
        let menu = open.then(|| {
            let rows = std::iter::once(None).chain(TaskGroup::ORDER.map(Some)).filter(|g| g.is_none_or(|g| counts.get(g) > 0 || filter == Some(g)));
            let rows: Vec<_> = rows
                .enumerate()
                .map(|(i, g)| {
                    let n = g.map_or(counts.total(), |g| counts.get(g));
                    let lead = g.map_or_else(|| icon("task-all", 14., TEXT_2), |g| symbol(g, 14.));
                    let label = format!("{} · {n}", g.map_or("All tasks", TaskGroup::label));
                    ui::menu_pick(("tasks-filter-pick", i), lead, &label, g == filter)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.filter_tasks(g, cx)))
                })
                .collect();
            let list = ui::pop(div().occlude().w(px(220.)).p(px(4.)).rounded(px(R_POPOVER)).flex().flex_col())
                .bg(SEARCH_SURFACE)
                .children(rows)
                .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.bot_screens.tasks.menu = false;
                    cx.notify();
                }));
            ui::dropdown_right(34., ui::menu_in("tasks-filter-menu", list))
        });
        div().relative().flex_none().child(button).children(menu)
    }

    fn task_list(&mut self, bot: &str, more: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let last = self.bot_screens.tasks.lines.len().saturating_sub(1);
        let bot = bot.to_string();
        list(
            self.bot_screens.tasks.list.clone(),
            cx.processor(move |this: &mut Desktop, ix: usize, _, cx| {
                if ix == last && more {
                    this.agents.tasks.more(&this.outbox.local, &bot);
                }
                let Some(b) = this.agents.tasks.bots.get(&bot) else { return div().into_any_element() };
                let counts = b.counts.unwrap_or_default();
                let selected = b.selected.clone();
                match this.bot_screens.tasks.lines.get(ix).copied() {
                    Some(Line::Heading(g)) => heading(g, &counts, ix == 0).into_any_element(),
                    Some(Line::Row(i)) => match b.rows.get(i).cloned() {
                        Some(row) => this.task_row(&row, selected.as_deref() == Some(row.task_id.as_str()), cx).into_any_element(),
                        None => div().into_any_element(),
                    },
                    None => div().into_any_element(),
                }
            }),
        )
        .flex_1()
        .min_h_0()
        .px(px(8.))
        .pb(px(12.))
    }

    fn task_row(&self, row: &TaskRow, picked: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let now = crate::util::now_ms();
        let task = row.task_id.clone();
        let at = if row.updated_at > 0 { row.updated_at } else { row.created_at };
        div()
            .id(SharedString::from(format!("task-row-{}", row.task_id)))
            .w_full()
            .px(px(10.))
            .py(px(8.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .rounded(px(6.))
            .cursor_pointer()
            .when(picked, |d| d.bg(theme::Token::new(0xe6e6eaff, 0x2a2a2dff)).shadow(vec![ui::ring(HAIRLINE, 1.)]))
            .when(!picked, |d| d.hover(|s| s.bg(FILL_2)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(TEXT)
                            .child(row.title.clone()),
                    )
                    .child(count(crate::bots::panel::logic::age(at, now))),
            )
            .child(div().truncate().text_size(px(13.)).line_height(px(18.)).text_color(TEXT_2).child(if row.group == TaskGroup::Done {
                row.preview.replace("**", "").replace('`', "")
            } else {
                row.preview.clone()
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select_task(&task, cx)))
    }

    fn tasks_empty(&self, bot: &BotInfo, total: u32, cx: &mut Context<Self>) -> Div {
        let all = (total > 0).then(|| {
            ui::button("tasks-view-all", Variant::Secondary, None, "View all tasks")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.filter_tasks(None, cx)))
        });
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .p(px(24.))
            .child(ui::mascot(Look::decode(&bot.avatar), 56., Mood::Idle))
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(if total > 0 {
                "No tasks in this group"
            } else {
                "No tasks yet"
            }))
            .children(all)
    }

    /// The Tasks button in the bot's title bar, with how many tasks wait on the owner.
    pub(crate) fn tasks_button(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !self.agents.bot_tasks_offered(&bot.host) {
            return None;
        }
        let waiting = self.tasks_needing(&bot.id);
        Some(
            div()
                .id("bot-tasks")
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded_full()
                .bg(FILL_2)
                .hover(|s| s.bg(FILL_4))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(TEXT_BODY)
                .child(icon("task-all", 15., TEXT_2))
                .child("Tasks")
                .when(waiting > 0, |d| {
                    d.child(
                        div()
                            .min_w(px(18.))
                            .h(px(18.))
                            .px(px(5.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(logic::color(TaskGroup::Needs))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::Token::fixed(0xffffffff))
                            .child(waiting.to_string()),
                    )
                })
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_tasks(None, cx))),
        )
    }
}

fn heading(g: TaskGroup, counts: &TaskCounts, first: bool) -> Div {
    div()
        .w_full()
        .px(px(10.))
        .pt(px(if first { 6. } else { 16. }))
        .pb(px(5.))
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(TEXT_BODY)
        .child(symbol(g, 14.))
        .child(g.label())
        .child(div().text_size(px(12.)).text_color(TEXT_3).child(counts.get(g).to_string()))
}

pub(super) fn centred_note(text: &'static str) -> Div {
    div().flex_1().flex().items_center().justify_center().p(px(24.)).text_size(px(13.)).text_color(TEXT_2).child(text)
}
