//! The cards in a bot's chat, flat as the prototype's: the workers it started, a worker's report, failure or question,
//! a question of its own with options, a connector it asks for, a file it sent, an automation it made, a proposal.

use super::proposal;
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use agents::bots::thread::{Entry, Kind, Outcome};
use agents::delegations::{Delegation, Phase};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use ui::{Look, Mood, Variant};

fn shell() -> Div {
    div().w_full().px(px(14.)).py(px(12.)).flex().flex_col().gap(px(9.)).rounded(px(12.)).bg(CARD).shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5)])
}

/// A card's title row: its state's icon and colour, then the title.
fn head(glyph: &str, tint: Token, title: String) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(icon(glyph, 15., tint))
        .child(div().min_w_0().truncate().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(title))
}

fn meta(text: impl Into<SharedString>) -> Div {
    div().text_size(px(12.)).text_color(TEXT_3).child(text.into())
}

fn body(text: String) -> Div {
    div().text_size(px(13.5)).line_height(px(21.)).text_color(TEXT_BODY).child(text)
}

fn actions() -> Div {
    div().flex().flex_wrap().items_center().gap(px(6.))
}

fn small(id: String, v: Variant, glyph: Option<&str>, label: impl Into<SharedString>) -> Stateful<Div> {
    ui::button(SharedString::from(id), v, glyph, label.into()).h(px(26.)).px(px(10.)).rounded(px(13.)).text_size(px(12.5))
}

/// A tag in the state's colours: Done, Working, Waiting, Failed.
fn state_tag(phase: Phase) -> Div {
    let (label, fg, bg) = match phase {
        Phase::Done => ("Done", SUCCESS_TEXT, SUCCESS_BG),
        Phase::Failed => ("Failed", FAILED_TEXT, FAILED_BG),
        Phase::Stopped => ("Stopped", TEXT_2, FILL_3),
        Phase::Asking => ("Needs you", WAITING_TEXT, WAITING_BG),
        Phase::Starting => ("Starting", TEXT_2, FILL_3),
        Phase::Working => ("Working", WORKING, ACCENT_BG),
    };
    div()
        .h(px(20.))
        .px(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(10.))
        .bg(bg)
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .child(label)
}

/// A hand-off's state, read as a worker's.
fn handoff_phase(state: &str) -> Phase {
    match state {
        "done" => Phase::Done,
        "failed" => Phase::Failed,
        "stopped" => Phase::Stopped,
        _ => Phase::Working,
    }
}

/// A card's "who" line: a bot's face and name, then what it did.
fn from(look: Look, name: String, what: String) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(7.))
        .text_size(px(12.))
        .text_color(TEXT_2)
        .child(ui::mascot(look, 18., Mood::Idle))
        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(name))
        .child(div().min_w_0().truncate().child(what))
}

fn code_chip(text: String) -> Div {
    div().flex_none().px(px(5.)).rounded(px(4.)).bg(FILL_2).font_family(MONO).text_size(px(11.5)).text_color(TEXT_2).child(text)
}

fn elapsed(ms: i64) -> String {
    let s = (ms / 1000).max(0);
    if s < 60 { format!("{s}s") } else { format!("{}m {:02}s", s / 60, s % 60) }
}

impl Desktop {
    /// A card's text as markdown, at the card's size.
    fn bot_card_text(&self, key: &str, text: &str, cx: &mut Context<Self>) -> Div {
        let Some(bot) = self.shown_bot() else { return body(text.to_string()) };
        let ctx = self.bot_text_ctx(&bot, cx);
        div().child(super::text::prose(key, text.to_string(), &ctx.bots, &ctx.follow).text_size(px(13.5)).line_height(px(21.)))
    }

    pub(super) fn bot_card(&mut self, bot: &BotInfo, e: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let id = e.id.clone();
        match &e.kind {
            Kind::Workers { tasks } => self.bot_workers(bot, tasks, cx).into_any_element(),
            Kind::Delivered { outcome, title, question, task_id, child_id, pr } => {
                self.bot_delivered(&id, *outcome, title, question, task_id, child_id, pr.as_ref(), cx).into_any_element()
            }
            Kind::Question { question, options, open } => self.bot_question(bot, &id, question, options, *open, cx).into_any_element(),
            Kind::Failed { text } => self.bot_failed(&id, text, cx).into_any_element(),
            Kind::Brief { from: name, bot: by, brief } => {
                let look = by.as_deref().and_then(|b| self.bot_face(b)).map_or_else(|| Look::decode(""), |(_, l)| l);
                shell().child(from(look, name.clone(), format!("handed this to {}", bot.name))).child(body(brief.clone())).into_any_element()
            }
            Kind::Connector { name, reason } => self.bot_connector(bot, &id, name, reason, cx).into_any_element(),
            Kind::File { bot_id, file_id, name, size } => self.bot_file(&id, bot_id, file_id, name, *size, cx).into_any_element(),
            Kind::Proposal { draft } => {
                let d = self.agents.bots.drafts.iter().find(|d| d.id == *draft);
                let bots: Vec<(String, String)> = self.agents.bots.bots.iter().map(|b| (b.id.clone(), b.name.clone())).collect();
                let p = d.map(|d| proposal::proposal(d, &bots)).unwrap_or_default();
                let shown = proposal::shown(d, crate::util::now_ms());
                let made = match &shown {
                    proposal::Shown::Created { open: Some(b) } => self.agents.bots.bot(b).map(|b| proposal::Made {
                        id: b.id.clone(),
                        name: b.name.clone(),
                        look: Look::decode(&b.avatar),
                        job: b.job.clone(),
                    }),
                    _ => None,
                };
                match made {
                    Some(m) => proposal::made(&id, &m, cx).into_any_element(),
                    None => proposal::card(&id, draft, &p, &shown, cx).into_any_element(),
                }
            }
            Kind::Automation { id: auto } => self.bot_automation(&id, auto, cx).into_any_element(),
            _ => div().into_any_element(),
        }
    }

    /// A turn that died: what went wrong, Try again with the owner's last message, and Switch harness.
    fn bot_failed(&mut self, id: &str, text: &str, cx: &mut Context<Self>) -> Div {
        let entries = self.bot_screens.chat.entries.clone();
        let at = entries.iter().position(|e| e.id == id).unwrap_or(entries.len());
        // Only a turn the owner opened can be tried again; a wake, hand-off or report after their message opened another.
        let opened = |e: &&Entry| matches!(&e.kind, Kind::Owner { .. } | Kind::Brief { .. } | Kind::Bot { via: Some(_), .. });
        let last = entries[..at].iter().rev().find(opened).and_then(|e| match &e.kind {
            Kind::Owner { text, reply, files } => {
                Some((text.clone(), reply.as_ref().map(|q| q.to.clone()), files.iter().map(|f| f.file_id.clone()).collect::<Vec<_>>()))
            }
            _ => None,
        });
        let again = last.map(|(text, reply, files)| {
            small(format!("{id}-again"), Variant::Secondary, None, "Try again").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.bot_resend(&text, reply.as_ref(), &files, cx);
            }))
        });
        let switch = small(format!("{id}-switch"), Variant::Ghost, None, "Switch harness").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.bot_screens.menu = true;
            cx.notify();
        }));
        shell()
            .child(head("state-failed", FAILED_TEXT, "The turn didn't finish".into()))
            .child(body(text.to_string()))
            .child(actions().children(again).child(switch))
    }

    /// "Handed to Specs · working · 4m", opening in place to the brief with Open and Stop.
    #[expect(clippy::too_many_arguments, reason = "a hand-off's fields, each drawn once")]
    pub(super) fn bot_handoff(
        &mut self,
        bot: &BotInfo,
        id: &str,
        task_id: &str,
        to: &str,
        brief: &str,
        state: &str,
        started_at: i64,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.bot_screens.chat.open.contains(id);
        let (name, look) = self.bot_face(to).unwrap_or_else(|| ("a bot".into(), Look::decode("")));
        let ago = super::logic::since(started_at, crate::util::now_ms());
        let key = id.to_string();
        let line = div()
            .id(SharedString::from(format!("{id}-hand")))
            .px(px(10.))
            .py(px(4.))
            .rounded(px(12.))
            .flex()
            .items_center()
            .gap(px(7.))
            .text_size(px(12.5))
            .text_color(TEXT_3)
            .cursor_pointer()
            .hover(|s| s.bg(FILL_2))
            .child(icon("arrow-right", 13., TEXT_4))
            .child("Handed to")
            .child(ui::mascot(look, 16., Mood::Idle))
            .child(div().font_weight(FontWeight::MEDIUM).text_color(TEXT_BODY).child(name.clone()))
            .child(format!("· {state} · {ago}"))
            .child(icon(if open { "chevron-up" } else { "chevron-down" }, 12., TEXT_4))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                let open = &mut this.bot_screens.chat.open;
                if !open.remove(&key) {
                    open.insert(key.clone());
                }
                cx.notify();
            }));
        let card = open.then(|| {
            let (target, bid, task) = (to.to_string(), bot.id.clone(), task_id.to_string());
            let go = small(format!("{id}-open"), Variant::Secondary, None, format!("Open {name}"))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_bot(&target, window, cx)));
            let stop = (state == "working").then(|| {
                small(format!("{id}-stop"), Variant::Ghost, None, "Stop").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.outbox.local.bot_worker_stop(&bid, &task);
                    cx.notify();
                }))
            });
            shell()
                .max_w(px(520.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().flex_1().min_w_0().child(from(look, name.clone(), format!("from {} · {ago}", bot.name))))
                        .child(state_tag(handoff_phase(state))),
                )
                .child(body(brief.to_string()))
                .child(actions().child(go).children(stop))
        });
        super::message::column(div().px(px(16.)).py(px(3.)).flex().flex_col().items_center().gap(px(8.)).child(line).children(card))
    }

    fn bot_workers(&mut self, bot: &BotInfo, tasks: &[String], cx: &mut Context<Self>) -> Div {
        let Some(home) = self.live_chat(bot) else { return div() };
        let now = crate::util::now_ms();
        let list: Vec<Delegation> = self.agents.delegations.of(&home).iter().filter(|d| tasks.contains(&d.task_id)).cloned().collect();
        let rows = list.iter().enumerate().map(|(i, d)| {
            let child = self.agents.get(&d.child_id);
            let branch = child.and_then(|c| std::path::Path::new(&c.tree).file_name().map(|n| n.to_string_lossy().to_string())).filter(|b| !b.is_empty());
            let step = match d.phase() {
                Phase::Asking => d.question.clone(),
                Phase::Done => "Finished".to_string(),
                Phase::Failed => "Stopped on an error".to_string(),
                _ => child.map(|c| c.activity.clone()).filter(|a| !a.is_empty()).unwrap_or_else(|| "Starting".into()),
            };
            let child_id = d.child_id.clone();
            div()
                .id(SharedString::from(format!("worker-{}", d.task_id)))
                .px(px(12.))
                .py(px(10.))
                .flex()
                .items_start()
                .gap(px(10.))
                .when(i > 0, |r| r.border_t(px(0.5)).border_color(HAIRLINE))
                .cursor_pointer()
                .hover(|s| s.bg(FILL_1))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.delegated_open(&child_id, window, cx)))
                .child(div().mt(px(5.)).size(px(8.)).flex_none().rounded_full().bg(provider_color(&d.agent)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(d.title.clone()))
                                .child(state_tag(d.phase())),
                        )
                        .child(
                            div()
                                .mt(px(4.))
                                .flex()
                                .items_center()
                                .gap(px(7.))
                                .text_size(px(12.))
                                .text_color(TEXT_3)
                                .children(d.pr.as_ref().map(|p| code_chip(format!("#{}", p.number))))
                                .children(branch.map(code_chip))
                                .child(div().min_w_0().truncate().child(step)),
                        ),
                )
                .child(div().mt(px(2.)).flex_none().font_family(MONO).text_size(px(11.5)).text_color(TEXT_3).child(elapsed(d.elapsed_ms(now))))
        });
        let rows: Vec<_> = rows.collect();
        let running: Vec<&Delegation> = list.iter().filter(|d| matches!(d.phase(), Phase::Starting | Phase::Working | Phase::Asking)).collect();
        let note = running.first().map(|first| {
            let (bid, tasks) = (bot.id.clone(), running.iter().map(|d| d.task_id.clone()).collect::<Vec<_>>());
            let label = if running.len() == 1 { format!("Stop {}'s worker", bot.name) } else { format!("Stop {}'s workers", bot.name) };
            let stop =
                small(format!("workers-{}-stop", first.task_id), Variant::Ghost, None, label).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    for t in &tasks {
                        this.outbox.local.bot_worker_stop(&bid, t);
                    }
                    cx.notify();
                }));
            let child = first.child_id.clone();
            let log = small(format!("workers-{}-log", first.task_id), Variant::Ghost, None, "Open log")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.delegated_open(&child, window, cx)));
            actions().child(stop).child(log)
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().w_full().flex().flex_col().rounded(px(12.)).bg(CARD).shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5)]).overflow_hidden().children(rows))
            .children(note)
    }

    #[expect(clippy::too_many_arguments, reason = "a delivery's fields, each drawn once")]
    fn bot_delivered(
        &mut self,
        id: &str,
        outcome: Outcome,
        title: &str,
        question: &str,
        task_id: &str,
        child_id: &str,
        pr: Option<&agents::bots::PrRef>,
        cx: &mut Context<Self>,
    ) -> Div {
        let (glyph, tint, title) = match outcome {
            Outcome::Done => ("circle-check", SUCCESS_TEXT, title.to_string()),
            Outcome::Failed => ("warning", FAILED_TEXT, format!("{title} failed")),
            Outcome::Asks => ("status-needs", WAITING_TEXT, format!("{title} needs you")),
        };
        let sub = pr.map(|p| format!("{} #{}", p.repo, p.number)).unwrap_or_else(|| format!("Worker {}", task_id.chars().take(8).collect::<String>()));
        let pr_button = pr.map(|p| {
            let url = format!("https://github.com/{}/pull/{}", p.repo, p.number);
            let label = if title.starts_with("Reviewed") { "Open review" } else { "Open PR" };
            small(format!("{id}-pr"), Variant::Secondary, Some("external"), label).on_click(move |_, _, cx| cx.open_url(&url))
        });
        let child = child_id.to_string();
        let open = small(format!("{id}-open"), Variant::Secondary, None, "Open worker")
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.delegated_open(&child, window, cx)));
        shell()
            .child(div().flex().flex_col().gap(px(2.)).child(head(glyph, tint, title)).child(meta(sub)))
            .when(!question.is_empty(), |c| c.child(self.bot_card_text(&format!("{id}-body"), question, cx)))
            .child(actions().children(pr_button).child(open))
    }

    fn bot_question(&mut self, bot: &BotInfo, id: &str, question: &str, options: &[String], open: bool, cx: &mut Context<Self>) -> Div {
        let home = self.live_chat(bot);
        let request = self.agents.pending.iter().find(|p| Some(&p.agent_id) == home.as_ref() && p.tool_name == "AskUserQuestion").map(|p| p.request_id.clone());
        let live = open && request.is_some();
        let text = self.bot_card_text(&format!("{id}-q"), question, cx);
        let buttons = options.iter().enumerate().map(|(i, label)| {
            let (req, q, l) = (request.clone().unwrap_or_default(), question.to_string(), label.clone());
            small(format!("{id}-opt-{i}"), if i == 0 { Variant::Primary } else { Variant::Secondary }, None, label.clone())
                .when(!live, |b| b.opacity(0.5))
                .when(live, |b| b.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.answer_question(&req, &q, &l, cx))))
        });
        shell()
            .child(head("status-needs", if live { WAITING_TEXT } else { TEXT_3 }, if live { format!("{} asks", bot.name) } else { "Answered".to_string() }))
            .child(text)
            .when(live, |c| c.child(actions().children(buttons.collect::<Vec<_>>())))
    }

    fn bot_connector(&mut self, bot: &BotInfo, id: &str, name: &str, reason: &str, cx: &mut Context<Self>) -> Div {
        let connected = bot.connectors.iter().any(|c| c.eq_ignore_ascii_case(name));
        let title = if connected { format!("{name} connected") } else { format!("Connect {name}") };
        let c = shell()
            .child(head("link", if connected { SUCCESS_TEXT } else { WAITING_TEXT }, title))
            .when(!reason.is_empty(), |c| c.child(body(reason.to_string())));
        if connected {
            return c;
        }
        let n = name.to_string();
        let add =
            small(format!("{id}-connect"), Variant::Primary, Some("plus"), "Add connector").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.change_tab(crate::bots::tab::Tab::Connectors, cx);
                this.bot_screens.connectors.update(cx, |c, cx| c.ask_for(&n, window, cx));
            }));
        c.child(actions().child(add).child(meta("Nothing connects until you finish it")))
    }

    fn bot_file(&mut self, id: &str, bot: &str, file: &str, name: &str, bytes: u64, cx: &mut Context<Self>) -> Div {
        if super::attach::shows_as_image(name) {
            let image = agents::ItemFile { file_id: file.to_string(), name: name.to_string(), kind: "image".into(), width: 0, height: 0 };
            return self.bot_files(bot, id, &[image], false, cx);
        }
        let (bot, file) = (bot.to_string(), file.to_string());
        let chip = div()
            .id(SharedString::from(format!("{id}-file")))
            .max_w(px(360.))
            .h(px(44.))
            .pl(px(10.))
            .pr(px(14.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(10.))
            .bg(CARD)
            .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5)])
            .cursor_pointer()
            .hover(|s| s.bg(FILL_1))
            .child(div().size(px(28.)).flex().flex_none().items_center().justify_center().rounded(px(7.)).bg(FILL_2).child(icon("file", 14., TEXT_2)))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(name.to_string()))
                    .child(div().text_size(px(11.5)).text_color(TEXT_3).child(super::logic::size(bytes))),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, _| _ = this.outbox.local.bot_attachment(&bot, &file)));
        div().flex().child(chip)
    }

    fn bot_automation(&mut self, id: &str, auto: &str, cx: &mut Context<Self>) -> Div {
        let Some(a) = self.agents.automations.items.iter().find(|a| a.id == auto) else {
            return shell().child(head("clock", TEXT_3, "Automation removed".into()));
        };
        let (name, on) = (a.name.clone(), a.enabled);
        let title = if on { "Automation on" } else { "Turn on this automation?" };
        let to = auto.to_string();
        let page = small(format!("{id}-autos"), Variant::Secondary, Some("clock"), "Automations")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.change_tab(crate::bots::tab::Tab::Automations, cx)));
        let toggle = small(format!("{id}-toggle"), if on { Variant::Ghost } else { Variant::Primary }, None, if on { "Pause" } else { "Turn on" }).on_click(
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.outbox.local.automation_enable(&to, !on);
                cx.notify();
            }),
        );
        shell()
            .child(div().flex().flex_col().gap(px(2.)).child(head("clock", if on { SUCCESS_TEXT } else { WAITING_TEXT }, title.into())).child(meta(name)))
            .child(body("Results come back here. Runs on this Mac while it's awake.".into()))
            .child(actions().child(page).child(toggle))
    }
}
