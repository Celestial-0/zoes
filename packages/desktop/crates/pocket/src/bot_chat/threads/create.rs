use super::{Desktop, Overlay, View};
use crate::bots::colors::*;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::icon;

pub(super) struct Form {
    name: Entity<InputState>,
    brief: Entity<TextareaState>,
    _changes: [Subscription; 2],
    bot: String,
    project: String,
    picker: Option<bool>,
    pending: Option<(String, String)>,
}

impl Desktop {
    pub(crate) fn new_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bot) = self.shown_bot() else { return };
        let name = cx.new(|cx| InputState::new(window, cx));
        let brief = cx.new(|cx| TextareaState::new(window, cx).placeholder("Describe the task and what you want back.").auto_grow(4, 4));
        let changes = [cx.subscribe(&name, |_, _, _: &InputEvent, cx| cx.notify()), cx.subscribe(&brief, |_, _, _: &InputEvent, cx| cx.notify())];
        name.update(cx, |s, cx| s.focus(window, cx));
        self.bot_screens.threads.form = Some(Form { name, brief, _changes: changes, bot: bot.id, project: bot.project, picker: None, pending: None });
    }

    fn create_thread(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &self.bot_screens.threads.form else { return };
        let Some(bot) = self.agents.bots.bot(&f.bot) else { return };
        let Some(home) = self.live_chat(bot) else { return self.tell("Open this bot’s chat first", cx) };
        let title = f.name.read(cx).value();
        let text = f.brief.read(cx).value();
        if f.pending.is_some() || title.trim().is_empty() || text.trim().is_empty() || f.project.is_empty() {
            return;
        }
        let task = agents::Outbox::bot_file_id();
        let request = self.outbox.local.bot_thread(&bot.id, &home, &task, title.trim(), text.trim(), &f.project);
        if let Some(f) = &mut self.bot_screens.threads.form {
            f.pending = Some((request, format!("thread-{task}")));
        }
        cx.notify()
    }

    pub(crate) fn thread_created(&mut self, request: &str, ok: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = &mut self.bot_screens.threads.form else { return };
        if f.pending.as_ref().is_none_or(|(id, _)| id != request) {
            return;
        }
        let Some((_, task)) = f.pending.take() else { return };
        if !ok || self.overlay != Some(Overlay::NewThread) {
            return;
        }
        let bot = f.bot.clone();
        self.close_overlay(window, cx);
        self.open_bot(&bot, window, cx);
        self.show_threads(View::Thread { task, beside: true }, cx);
        if let Some(home) = self.shown_bot().and_then(|b| self.live_chat(&b)) {
            self.delegated_ask(vec![home]);
        }
    }

    fn thread_choice(&self, project: bool, value: &str, cx: &mut Context<Self>) -> Div {
        let id = if project { "thread-project" } else { "thread-bot" };
        let active = self.bot_screens.threads.form.as_ref().is_some_and(|f| f.picker == Some(project));
        let button = div()
            .id(id)
            .flex()
            .items_center()
            .h(px(40.))
            .px(px(13.))
            .rounded(px(11.))
            .bg(SEARCH_FIELD)
            .shadow(vec![ui::ring(if active { ACCENT_RING } else { HAIRLINE }, if active { 2. } else { 0.5 })])
            .cursor_pointer()
            .child(div().flex_1().min_w_0().truncate().child(value.to_string()))
            .child(icon("chevron-down", 14., TEXT))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(f) = &mut this.bot_screens.threads.form {
                    f.picker = (!active).then_some(project);
                }
                cx.notify()
            }));
        let mut wrap = div().relative().child(button);
        if active {
            let choices: Vec<_> = if project {
                self.store.projects.iter().filter(|key| hosts::split(key).0.is_none()).map(|path| (path.clone(), path.clone(), String::new())).collect()
            } else {
                self.agents.bots.bots.iter().map(|b| (b.id.clone(), b.name.clone(), b.project.clone())).collect()
            };
            let rows = choices
                .into_iter()
                .enumerate()
                .map(|(i, (key, label, path))| {
                    div()
                        .id((id, i))
                        .h(px(34.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(8.))
                        .cursor_pointer()
                        .hover(|s| s.bg(FILL_2))
                        .child(div().min_w_0().truncate().child(label))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if let Some(f) = &mut this.bot_screens.threads.form {
                                if project {
                                    f.project = key.clone()
                                } else {
                                    f.bot = key.clone();
                                    f.project = path.clone()
                                }
                                f.picker = None;
                            }
                            cx.notify()
                        }))
                })
                .collect::<Vec<_>>();
            let pop = ui::pop(div().id("thread-choices").max_h(px(204.)).overflow_y_scroll().occlude().rounded(px(12.)).p(px(6.)))
                .when(rows.is_empty(), |s| s.child("Add a project to Zoes first"))
                .children(rows)
                .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    if let Some(f) = &mut this.bot_screens.threads.form {
                        f.picker = None
                    }
                    cx.notify()
                }));
            wrap = wrap.child(deferred(div().absolute().top(px(44.)).left_0().right_0().child(pop)).with_priority(2));
        }
        wrap
    }

    pub(crate) fn thread_form(&self, cx: &mut Context<Self>) -> Div {
        let Some(f) = &self.bot_screens.threads.form else { return div() };
        let Some(bot) = self.agents.bots.bot(&f.bot) else { return div() };
        let ready = f.pending.is_none() && !f.name.read(cx).value().trim().is_empty() && !f.brief.read(cx).value().trim().is_empty() && !f.project.is_empty();
        let label = |s: &'static str| div().text_size(px(12.)).text_color(TEXT_2).mb(px(6.)).child(s);
        let close = cx.listener(|this, _: &ClickEvent, w, cx| this.close_overlay(w, cx));
        let cancel = ui::button("thread-cancel", ui::Variant::Secondary, None, "Cancel").rounded_full().h(px(36.)).px(px(16.)).on_click(close);
        let start = ui::button("thread-create", ui::Variant::Primary, None, "Start thread")
            .rounded_full()
            .h(px(36.))
            .px(px(16.))
            .when(!ready, |s| s.opacity(0.45))
            .when(ready, |s| s.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.create_thread(cx))));
        let sheet = ui::sheet(div().occlude().flex().flex_col().w(px(452.)).max_w(relative(0.92)).p(px(22.)).text_color(TEXT).text_size(px(14.)))
            .bg(SEARCH_SURFACE)
            .rounded(px(18.))
            .child(
                div().flex().items_center().justify_between().mb(px(16.)).text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child("New thread").child(
                    ui::icon_button_sized("thread-form-x", "x", 32., TEXT_2)
                        .rounded_full()
                        .bg(FILL_2)
                        .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.close_overlay(w, cx))),
                ),
            )
            .child(label("Bot"))
            .child(self.thread_choice(false, &bot.name, cx))
            .when(bot.project.is_empty(), |s| {
                s.child(div().mt(px(12.)).child(label("Project"))).child(self.thread_choice(
                    true,
                    if f.project.is_empty() { "Choose a project" } else { &f.project },
                    cx,
                ))
            })
            .child(div().mt(px(12.)).child(label("Thread name")))
            .child(
                div()
                    .h(px(40.))
                    .rounded(px(11.))
                    .bg(SEARCH_FIELD)
                    .flex()
                    .items_center()
                    .px(px(12.))
                    .child(Input::new(&f.name).appearance(false).p_0().text_size(px(14.))),
            )
            .child(div().mt(px(12.)).child(label("What needs doing?")))
            .child(
                div()
                    .h(px(108.))
                    .rounded(px(11.))
                    .bg(SEARCH_FIELD)
                    .p(px(10.))
                    .child(Textarea::new(&f.brief).appearance(false).text_size(px(14.)).line_height(px(21.))),
            )
            .child(div().mt(px(18.)).flex().justify_end().gap(px(8.)).child(cancel).child(start));
        div().absolute().inset_0().flex().items_center().justify_center().child(sheet)
    }
}
