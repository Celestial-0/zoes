//! Saved results, attachments and notes scoped to the selected bot.

use super::logic::{Filter, Query};
use super::{arow, group};
use crate::bots::colors::*;
use crate::bots::tab::Tab;
use crate::desktop::Desktop;
use agents::bots::{BotInfo, LibraryEntry, LibraryPage};
use gpui_kit::component::input::Input;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;
use theme::icon;

/// How near its end, in points, the panel asks for the Library's next page.
const NEXT_PAGE_WITHIN: f32 = 240.;

fn glyph(kind: &str) -> &'static str {
    match kind {
        "image" => "image",
        "link" => "link",
        _ => "file",
    }
}

impl Desktop {
    /// The search field, then the filter's segmented control and the sort button.
    pub(super) fn library_bar(&mut self, cx: &mut Context<Self>) -> Div {
        let pane = &self.bot_screens.pane;
        let search = ui::field_box()
            .h(px(32.))
            .px(px(10.))
            .gap(px(6.))
            .child(icon("search", 14., TEXT_3))
            .child(div().flex_1().min_w_0().text_size(px(13.)).child(Input::new(&pane.search).appearance(false).p_0()));
        let filter = ui::segmented_compact(
            Filter::ALL.iter().map(|f| (*f, f.label())).collect(),
            pane.filter,
            |this: &mut Self, f, cx| {
                this.bot_screens.pane.filter = f;
                cx.notify();
            },
            cx,
        );
        let oldest = pane.oldest_first;
        let tip = if oldest { "Oldest first" } else { "Newest first" };
        let sort = div()
            .id("bot-library-sort")
            .size(px(28.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(FILL_2))
            .child(icon(if oldest { "arrow-up" } else { "arrow-down" }, 15., TEXT_2))
            .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                let pane = &mut this.bot_screens.pane;
                pane.oldest_first = !pane.oldest_first;
                cx.notify();
            }));
        div()
            .mb(px(14.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(search)
            .child(div().flex().items_center().justify_between().gap(px(8.)).child(filter).child(sort))
    }

    /// What the Library shows for `bot`, asking pocketd afresh when the bot, filter, search or order changed.
    pub(super) fn bot_library(&mut self, bot: &BotInfo, cx: &mut Context<Self>) -> Vec<Div> {
        let pane = &self.bot_screens.pane;
        let query = Query { bot: bot.id.clone(), filter: pane.filter, search: pane.searched.clone(), oldest_first: pane.oldest_first };
        if pane.shelf.stale(&query) {
            let asked = self.outbox.local.bot_library(&bot.id, query.filter.wire(), &query.search, query.order(), None);
            self.bot_screens.pane.shelf.restart(query.clone(), asked);
        }
        let search = ui::icon_button_sized("library-search", if self.bot_screens.pane.searching { "x" } else { "search" }, 22., TEXT_2).on_click(cx.listener(
            |this, _: &ClickEvent, w, cx| {
                let pane = &mut this.bot_screens.pane;
                if pane.searching {
                    pane.reset(w, cx)
                } else {
                    pane.searching = true;
                    pane.search.update(cx, |s, cx| s.focus(w, cx));
                }
                cx.notify();
            },
        ));
        let mut saved = Vec::new();
        if query.filter == Filter::All {
            for d in self
                .thread_list(bot)
                .into_iter()
                .rev()
                .filter(|d| d.phase() == agents::delegations::Phase::Done && d.title.to_lowercase().contains(&query.search.to_lowercase()))
            {
                let task = d.task_id.clone();
                let sub = if d.summary.trim().is_empty() {
                    d.pr.as_ref().map_or_else(|| "View log".into(), |p| format!("{} #{}", p.repo, p.number))
                } else {
                    d.summary.lines().next().unwrap_or_default().into()
                };
                saved.push(
                    arow(format!("result-{task}").into(), icon("file", 16., TEXT_2).into_any_element(), d.title.clone(), sub, None)
                        .cursor_pointer()
                        .hover(|s| s.bg(FILL_2))
                        .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.open_worker_log(&task, w, cx)))
                        .into_any_element(),
                );
            }
        }
        let live = self.live_chat(bot);
        let mut files = Vec::new();
        let shelf = &self.bot_screens.pane.shelf;
        let loaded = shelf.loaded;
        for (i, e) in shelf.entries.clone().into_iter().enumerate().filter(|(_, e)| e.kind != "pin") {
            let group = if e.kind == "link" { &mut saved } else { &mut files };
            let day = crate::bot_chat::logic::day(e.at, crate::util::now_ms());
            group.push(self.library_row(i, e, day, live.clone(), cx).into_any_element());
        }
        let empty = |text: &'static str| div().py(px(24.)).text_center().text_size(px(13.)).text_color(TEXT_2).child(text).into_any_element();
        if saved.is_empty() {
            saved.push(empty(if loaded { "No results yet" } else { "Loading…" }))
        }
        if files.is_empty() {
            files.push(empty(if loaded { "No files yet" } else { "Loading…" }))
        }
        let mut out: Vec<_> =
            [group("Saved results", Some(search.into_any_element()), saved), group("Attachments", None, files)].into_iter().flatten().collect();
        if self.bot_screens.pane.searching {
            out.extend(self.library_foot(bot, cx));
        } else {
            let edit = div()
                .id("edit-memory")
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(TEXT_2)
                .child("Edit")
                .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.open_panel_editor(true, w, cx)));
            let notes = self.active_notes(&bot.id);
            let mut rows = Vec::new();
            if let Some(lines) = &notes {
                for line in lines {
                    rows.push(div().px(px(8.)).py(px(9.)).text_size(px(13.)).line_height(px(19.)).text_color(TEXT_BODY).child(line.clone()).into_any_element())
                }
            }
            if rows.is_empty() {
                rows.push(empty(if notes.is_some() { "No saved notes" } else { "Loading…" }))
            }
            out.extend(group("Memory", Some(edit.into_any_element()), rows));
        }
        out
    }

    fn library_row(&self, i: usize, e: LibraryEntry, day: String, live: Option<String>, cx: &mut Context<Self>) -> Stateful<Div> {
        let lead = icon(glyph(&e.kind), 16., TEXT_2).into_any_element();
        let sub = if e.kind == "link" || self.bot_screens.pane.searching { day } else { "Main chat".to_string() };
        let title = if e.title.trim().is_empty() { e.url.clone() } else { e.title.clone() };
        arow(format!("bot-lib-{i}").into(), lead, title, sub, None).cursor_pointer().hover(|s| s.bg(FILL_2)).on_click(cx.listener(
            move |this, _: &ClickEvent, _, cx| {
                if e.kind == "link" && !e.url.is_empty() {
                    cx.open_url(&e.url);
                } else {
                    let id = crate::bots::history::unread_item(live.as_deref(), &e.agent_id, &e.item_id);
                    if e.file_id.is_empty() {
                        return this.fail("This attachment is no longer available", cx);
                    }
                    this.locate_attachment(&id, cx);
                }
            },
        ))
    }

    fn library_foot(&mut self, bot: &BotInfo, cx: &mut Context<Self>) -> Vec<Div> {
        let lib = |id: &'static str, glyph: &str, title: &str, sub: String, tab: Tab, cx: &mut Context<Self>| {
            arow(id.into(), icon(glyph, 15., TEXT_3).into_any_element(), title.to_string(), sub, Some(icon("chevron-right", 12., TEXT_4).into_any_element()))
                .hover(|s| s.bg(FILL_2))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.change_tab(tab, cx)))
                .into_any_element()
        };
        let memory = vec![
            lib("bot-lib-soul", "file", "soul.md", "Who it is and how it works".into(), Tab::Memory, cx),
            lib("bot-lib-memory", "memory-stick", "MEMORY.md", "What it has learned".into(), Tab::Memory, cx),
        ];
        let conns = if bot.connectors.is_empty() { "None yet".to_string() } else { bot.connectors.join(", ") };
        let abilities = vec![
            lib("bot-lib-skills", "sparkle", "Skills and tools", "What it can do".into(), Tab::Abilities, cx),
            lib("bot-lib-connectors", "link", "Connectors", conns, Tab::Connectors, cx),
        ];
        [group("Memory", None, memory), group("Abilities", None, abilities)].into_iter().flatten().collect()
    }

    /// Asks for the Library's next page once the panel scrolls near its end.
    pub(super) fn library_scrolled(&mut self, cx: &mut Context<Self>) {
        let pane = &self.bot_screens.pane;
        let Some(after) = pane.shelf.next_after() else { return };
        let (offset, max) = (pane.scroll.offset().y.as_f32(), pane.scroll.max_offset().y.as_f32());
        if max + offset > NEXT_PAGE_WITHIN {
            return;
        }
        let q = pane.shelf.query.clone();
        let asked = self.outbox.local.bot_library(&q.bot, q.filter.wire(), &q.search, q.order(), Some(after));
        self.bot_screens.pane.shelf.asking(asked);
        cx.notify();
    }

    pub(crate) fn library_page_came(&mut self, page: &LibraryPage, cx: &mut Context<Self>) {
        if self.bot_screens.pane.shelf.apply(page) {
            cx.notify();
        }
    }
}
