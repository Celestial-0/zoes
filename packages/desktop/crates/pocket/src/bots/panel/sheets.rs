use super::{arow, trow};
use crate::bots::{
    colors::*,
    wakes::{form::Form, logic::schedule_draft},
};
use crate::desktop::{Desktop, chrome::Overlay};
use agents::automations::{Automation, Schedule};
use agents::bots::BotInfo;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::icon;

pub(super) struct Editor {
    bot: String,
    previous: Vec<String>,
    notes: Entity<TextareaState>,
    name: Entity<InputState>,
    time: Entity<InputState>,
    _changes: [Subscription; 3],
    pending: Option<String>,
}

fn when(a: &Automation) -> String {
    match &a.schedule {
        Schedule::Days { days, time } if days.len() == 7 && a.time_zone.is_empty() => format!("Daily at {time}"),
        _ => crate::automations::logic::when_label(&a.schedule),
    }
}

impl Desktop {
    pub(crate) fn panel_sheet(&self, title: &'static str, body: Div, submit: Stateful<Div>, cx: &mut Context<Self>) -> Div {
        let activity = self.overlay == Some(Overlay::BotActivity);
        let close = ui::icon_button_sized("panel-sheet-close", "x", 32., TEXT_2)
            .bg(FILL_2)
            .rounded_full()
            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.close_overlay(w, cx)));
        let cancel = ui::button("panel-sheet-cancel", ui::Variant::Secondary, None, "Cancel")
            .h(px(36.))
            .rounded_full()
            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.close_overlay(w, cx)));
        let sheet = ui::sheet(
            div()
                .occlude()
                .w(px(if activity { 630. } else { 456. }))
                .max_w(relative(0.92))
                .max_h(relative(0.86))
                .px(px(24.))
                .pt(px(22.))
                .pb(px(20.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .text_size(px(14.))
                .text_color(TEXT),
        )
        .rounded(px(18.))
        .bg(SEARCH_SURFACE)
        .child(div().flex_none().flex().items_center().justify_between().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(title).child(close))
        .child(div().id("panel-sheet-body").min_h_0().overflow_y_scroll().p(px(2.)).child(body))
        .child(div().flex_none().flex().justify_end().gap(px(8.)).children((!activity).then_some(cancel)).child(submit.h(px(36.)).rounded_full()));
        div().absolute().inset_0().flex().items_center().justify_center().child(sheet)
    }

    pub(super) fn schedule_rows(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows: Vec<_> = self
            .agents
            .automations
            .items
            .iter()
            .filter(|a| a.bot_id == bot.id)
            .enumerate()
            .map(|(i, a)| {
                let (id, on) = (a.id.clone(), a.enabled);
                let toggle = ui::switch(("bot-panel-auto", i), on);
                arow(format!("bot-auto-{i}").into(), icon("clock", 15., TEXT_2).into_any_element(), a.name.clone(), when(a), Some(toggle.into_any_element()))
                    .cursor_pointer()
                    .hover(|s| s.bg(FILL_2))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.outbox.local.automation_enable(&id, !on)))
                    .into_any_element()
            })
            .collect();
        if rows.is_empty() {
            rows.push(
                trow("add-schedule".into(), icon("plus", 14., TEXT_2).into_any_element(), "Add a schedule".into(), String::new())
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.open_panel_editor(false, w, cx)))
                    .into_any_element(),
            )
        }
        rows
    }

    pub(super) fn active_notes(&self, id: &str) -> Option<Vec<String>> {
        Some(self.agents.bots.memory.get(id)?.facts.iter().rev().filter(|f| f.state != "archived").map(|f| f.text.clone()).collect())
    }

    pub(crate) fn open_panel_editor(&mut self, memory: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(bot) = self.shown_bot() else { return };
        let previous = if memory {
            let Some(notes) = self.active_notes(&bot.id) else {
                self.outbox.local.bot_memory(&bot.id);
                return self.tell("Loading memory…", cx);
            };
            notes
        } else {
            vec![]
        };
        let notes = cx.new(|cx| TextareaState::new(w, cx).auto_grow(6, 12));
        let name = cx.new(|cx| InputState::new(w, cx));
        let time = cx.new(|cx| InputState::new(w, cx));
        notes.update(cx, |s, cx| s.set_value(previous.join("\n"), w, cx));
        time.update(cx, |s, cx| s.set_value("09:00", w, cx));
        let changes = [
            cx.subscribe(&name, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe(&time, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe(&notes, |_, _, _: &InputEvent, cx| cx.notify()),
        ];
        if memory {
            self.open(Overlay::BotNotes, w, cx);
            notes.update(cx, |s, cx| s.focus(w, cx))
        } else {
            self.open(Overlay::BotSchedules, w, cx);
            name.update(cx, |s, cx| s.focus(w, cx))
        }
        self.bot_screens.pane.editor = Some(Editor { bot: bot.id, previous, notes, name, time, _changes: changes, pending: None });
    }

    fn save_panel(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &self.bot_screens.pane.editor else { return };
        let Some(bot) = self.shown_bot().filter(|b| b.id == f.bot && f.pending.is_none()) else { return };
        let request = if self.overlay == Some(Overlay::BotNotes) {
            let text = f.notes.read(cx).value();
            let lines: Vec<_> = text.lines().map(str::trim).filter(|s| !s.is_empty()).collect();
            self.outbox.local.bot_notes(&bot.id, &f.previous, &lines)
        } else {
            let mut form = Form::new(&bot, None, false, None);
            form.days = (0..7).collect();
            let Some(schedule) = form.schedule(&f.time.read(cx).value()) else { return self.fail("Use a time in HH:MM format", cx) };
            let mut draft = match schedule_draft(&bot, None, schedule, &form) {
                Ok(d) => d,
                Err(e) => return self.fail(e, cx),
            };
            draft.name = f.name.read(cx).value().trim().to_owned();
            draft.prompt = draft.name.clone();
            if let Some(problem) = draft.problem() {
                return self.fail(problem, cx);
            }
            self.outbox.local.bot_schedule(draft)
        };
        if let Some(f) = &mut self.bot_screens.pane.editor {
            f.pending = Some(request)
        }
        cx.notify()
    }

    pub(crate) fn panel_reply(&mut self, request: &str, ok: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.bot_screens.pane.editor.as_mut().filter(|f| f.pending.as_deref() == Some(request)) else { return };
        f.pending = None;
        if ok && matches!(self.overlay, Some(Overlay::BotNotes | Overlay::BotSchedules)) {
            self.close_overlay(w, cx);
        }
    }

    fn panel_save(&self, label: &'static str, enabled: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        ui::button("panel-save", ui::Variant::Primary, None, label)
            .when(!enabled, |s| s.opacity(0.45))
            .when(enabled, |s| s.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_panel(cx))))
    }

    pub(crate) fn notes_view(&self, cx: &mut Context<Self>) -> Div {
        let Some(f) = &self.bot_screens.pane.editor else { return div() };
        let body = div().flex().flex_col().gap(px(8.)).text_size(px(13.)).text_color(TEXT_2).child("One note per line").child(
            div()
                .rounded(px(11.))
                .bg(SEARCH_FIELD)
                .shadow(vec![ui::ring(ACCENT_RING, 2.)])
                .text_color(TEXT)
                .p(px(2.))
                .child(Textarea::new(&f.notes).appearance(false).text_size(px(14.)).line_height(px(21.))),
        );
        self.panel_sheet("Memory", body, self.panel_save("Save", f.pending.is_none(), cx), cx)
    }

    pub(crate) fn schedules_view(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let Some(f) = &self.bot_screens.pane.editor else { return div() };
        let field = |label: &'static str, input: &Entity<InputState>| {
            div().flex().flex_col().gap(px(8.)).text_color(TEXT_2).text_size(px(13.)).child(label).child(
                div()
                    .flex()
                    .items_center()
                    .h(px(40.))
                    .rounded(px(10.))
                    .px(px(10.))
                    .bg(SEARCH_FIELD)
                    .when(input.read(cx).focus_handle(cx).is_focused(window), |s| s.shadow(vec![ui::ring(ACCENT_RING, 2.)]))
                    .text_color(TEXT)
                    .text_size(px(14.))
                    .child(div().flex_1().min_w_0().child(Input::new(input).appearance(false).p_0()))
                    .when(label == "Daily at", |s| s.child(icon("clock", 15., TEXT_2))),
            )
        };
        let rows = self.agents.automations.items.iter().filter(|a| a.bot_id == f.bot).enumerate().map(|(i, a)| {
            let id = a.id.clone();
            let sub = when(a);
            let run = div().flex().items_center().gap(px(6.)).child("Run now").child(icon("play", 13., TEXT));
            arow(
                format!("run-now-{i}").into(),
                icon("clock", 15., TEXT_2).into_any_element(),
                a.name.clone(),
                if a.enabled { sub } else { format!("Paused · {}", sub.trim_start_matches("Daily at ")) },
                Some(run.into_any_element()),
            )
            .h(px(56.))
            .rounded(px(14.))
            .bg(CARD)
            .shadow(vec![ui::ring(SEPARATOR, 1.)])
            .cursor_pointer()
            .hover(|s| s.bg(FILL_2))
            .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| {
                this.outbox.local.automation_run(&id);
                this.close_overlay(w, cx)
            }))
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(rows)
            .child(field("New automation", &f.name))
            .child(field("Daily at", &f.time))
            .child(div().text_size(px(13.)).text_color(TEXT_2).child("The bot runs these instructions daily and reports back in chat."));
        let enabled = f.pending.is_none() && !f.name.read(cx).value().trim().is_empty();
        self.panel_sheet("Automations", body, self.panel_save("Add automation", enabled, cx), cx)
    }
}
