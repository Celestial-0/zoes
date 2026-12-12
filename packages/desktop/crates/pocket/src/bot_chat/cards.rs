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
use ui::Variant;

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
            Kind::Failed { text } => shell().child(head("warning", FAILED_TEXT, format!("{} stopped", bot.name))).child(body(text.clone())).into_any_element(),
            Kind::Connector { name, reason } => self.bot_connector(bot, &id, name, reason, cx).into_any_element(),
            Kind::File { bot_id, file_id, name, size } => self.bot_file(&id, bot_id, file_id, name, *size, cx).into_any_element(),
            Kind::Proposal { draft } => {
                let d = self.agents.bots.drafts.iter().find(|d| d.id == *draft);
                let bots: Vec<(String, String)> = self.agents.bots.bots.iter().map(|b| (b.id.clone(), b.name.clone())).collect();
                let p = d.map(|d| proposal::proposal(d, &bots)).unwrap_or_default();
                let shown = proposal::shown(d, crate::util::now_ms());
                proposal::card(&id, draft, &p, &shown, cx).into_any_element()
            }
            Kind::Automation { id: auto } => self.bot_automation(&id, auto, cx).into_any_element(),
            _ => div().into_any_element(),
        }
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
        div()
            .w_full()
            .flex()
            .flex_col()
            .rounded(px(12.))
            .bg(CARD)
            .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5)])
            .overflow_hidden()
            .children(rows.collect::<Vec<_>>())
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
            .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new("Save to Downloads and open").build(window, cx))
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
