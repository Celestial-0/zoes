use super::{Desktop, reply_target};
use crate::board::DraftFile;
use crate::bot_chat::{attach, composer::round};
use crate::bots::colors::*;
use crate::composer::quotes::{self, HeldQuote};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub(super) struct Draft {
    pub(super) input: Entity<TextareaState>,
    _changes: Subscription,
    files: Vec<DraftFile>,
    reply: Option<(String, HeldQuote)>,
    quotes: Vec<HeldQuote>,
    pub(super) waiting: bool,
    pub(super) scroll: ScrollHandle,
}

impl Desktop {
    pub(super) fn thread_draft(&mut self, task: &str, window: &mut Window, cx: &mut Context<Self>) -> &mut Draft {
        self.bot_screens.threads.drafts.entry(task.into()).or_insert_with(|| {
            let input = cx.new(|cx| TextareaState::new(window, cx).placeholder("Reply in thread").auto_grow(1, 6).submit_on_enter(true));
            let id = task.to_string();
            let changes = cx.subscribe_in(&input, window, move |this: &mut Desktop, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { secondary: false, .. } => this.send_thread(&id, window, cx),
                InputEvent::Change => {
                    if let Some(d) = this.bot_screens.threads.drafts.get_mut(&id) {
                        quotes::retoken(&d.input, &d.quotes, cx);
                        if let Some((_, held)) = &d.reply
                            && quotes::named(&d.input.read(cx).value(), std::slice::from_ref(held)).is_empty()
                        {
                            d.reply = None;
                        }
                    }
                    cx.notify()
                }
                _ => {}
            });
            Draft { waiting: false, input, _changes: changes, files: vec![], reply: None, quotes: vec![], scroll: ScrollHandle::new() }
        })
    }

    pub(in crate::bot_chat) fn add_thread_selection(&mut self, task: &str, quote: crate::add_to_chat::Quote, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_thread().is_some_and(|d| self.thread_origin(d).task_id == task) {
            let d = self.thread_draft(task, window, cx);
            crate::bot_chat::insert_quote(&d.input, &mut d.quotes, quote, window, cx);
        }
    }

    pub(super) fn quote_thread(&mut self, task: &str, item: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(quote) = crate::add_to_chat::Quote::chat(text) else { return };
        let held = HeldQuote { id: quotes::next_id(&[]), quote };
        let d = self.thread_draft(task, window, cx);
        if let Some((_, old)) = &d.reply {
            quotes::drop_quote(&d.input, old, window, cx);
        }
        quotes::type_quote(&d.input, quotes::token(&held), "", window, cx);
        d.input.update(cx, |s, cx| {
            s.replace_text_in_range(None, " ", window, cx);
            s.focus(window, cx)
        });
        d.reply = Some((item.into(), held));
        cx.notify();
    }

    pub(super) fn attach_thread(&mut self, task: &str, files: impl IntoIterator<Item = DraftFile>, cx: &mut Context<Self>) {
        if let Some(d) = self.bot_screens.threads.drafts.get_mut(task) {
            for f in files {
                if !d.files.contains(&f) {
                    d.files.push(f)
                }
            }
            cx.notify()
        }
    }

    pub(in crate::bot_chat) fn remove_thread_file(&mut self, task: &str, i: usize) {
        if let Some(d) = self.bot_screens.threads.drafts.get_mut(task) {
            d.files.remove(i);
        }
    }

    fn thread_target(&self, task: &str) -> Option<String> {
        let child = reply_target(self.thread_origin(self.selected_thread()?), task)?;
        self.agents.get(child).map(|_| child.into())
    }

    fn send_thread(&mut self, task: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(child) = self.thread_target(task) else { return };
        let Some(bot) = self.shown_bot() else { return };
        let d = self.thread_draft(task, window, cx);
        let text = quotes::expanded(&d.input.read(cx).value(), &d.quotes).trim().to_owned();
        if text.is_empty() && d.files.is_empty() {
            return;
        }
        d.quotes.clear();
        if d.files.is_empty() && d.reply.is_none() && self.bot_type_answer(&child, &text, cx) {
            self.thread_draft(task, window, cx).input.update(cx, |s, cx| s.set_value("", window, cx));
            return;
        }
        let d = self.thread_draft(task, window, cx);
        let files = std::mem::take(&mut d.files);
        let reply = d.reply.take().map(|(id, _)| id);
        d.input.update(cx, |s, cx| s.set_value("", window, cx));
        d.scroll.set_offset(point(px(0.), px(0.)));
        if files.is_empty() {
            if let Some(item) = reply {
                let queue = self.agents.holds_queue(&child);
                self.outbox.prompt_bot(&child, &text, queue, Some((&child, &item)), &[]);
            } else {
                self.chat_command(&child, chat::Command::Send(text), cx);
            }
        } else {
            let task = task.to_owned();
            let kept = files.clone();
            let read = cx.background_spawn(async move { attach::read_files(files) });
            cx.spawn_in(window, async move |this, cx| {
                let result = read.await;
                this.update_in(cx, |this, window, cx| {
                    let files = match result {
                        Ok(files) => files,
                        Err(why) => {
                            let d = this.thread_draft(&task, window, cx);
                            d.files.extend(kept);
                            if d.input.read(cx).value().is_empty() {
                                d.input.update(cx, |s, cx| s.set_value(text, window, cx));
                            }
                            return this.fail(why, cx);
                        }
                    };
                    let ids = this.put_chat_files(&bot.id, files);
                    let queue = this.agents.holds_queue(&child);
                    this.outbox.prompt_bot(&child, &text, queue, reply.as_deref().map(|item| (child.as_str(), item)), &ids);
                    cx.notify()
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    pub(super) fn thread_composer(&self, task: &str, window: &Window, cx: &mut Context<Self>) -> Div {
        let d = &self.bot_screens.threads.drafts[task];
        let typed = d.input.read(cx).value();
        let disabled = self.thread_target(task).is_none() || (quotes::expanded(&typed, &d.quotes).trim().is_empty() && d.files.is_empty());
        let id = task.to_owned();
        let send = round("thread-send", "arrow-up", if disabled { FILL_3 } else { PRIMARY }, if disabled { TEXT_3 } else { ON_PRIMARY })
            .when(!disabled, |s| s.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.send_thread(&id, window, cx))));
        let id = task.to_owned();
        let plus = round("thread-plus", "plus", FILL_2, TEXT_2).on_click(cx.listener(move |this, _: &ClickEvent, w, cx| {
            let id = id.clone();
            this.pick_path(false, w, cx, move |this, paths, _, cx| this.attach_thread(&id, paths.into_iter().map(DraftFile::Path), cx))
        }));
        let id = task.to_owned();
        let this = cx.weak_entity();
        let field = crate::composer::pills::with_pills(Textarea::new(&d.input))
            .appearance(false)
            .text_color(TEXT)
            .xsmall()
            .text_size(px(15.))
            .line_height(px(22.))
            .on_paste(move |item, _, cx| {
                let Some(files) = attach::pasted_files(item) else { return false };
                this.update(cx, |d, cx| d.attach_thread(&id, files, cx)).is_ok()
            });
        let focus = d.input.focus_handle(cx).is_focused(window);
        let outline = ui::ring(if focus { ACCENT_RING } else { SEPARATOR_STRONG }, 0.5);
        div()
            .flex()
            .flex_col()
            .rounded(px(24.))
            .bg(COMPOSER_SURFACE)
            .shadow(vec![outline, ui::shadow(SHADOW, 4., 24.)])
            .p(px(6.))
            .children(self.file_tray(&d.files, Some(task), cx))
            .child(div().flex().items_center().gap(px(6.)).child(plus).child(div().flex_1().min_w_0().child(field)).child(send))
    }
}
