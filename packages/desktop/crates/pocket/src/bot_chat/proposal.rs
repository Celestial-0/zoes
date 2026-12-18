//! The card a bot's proposal draws in its chat: what it proposes, and Create / Not now until the owner answers.

use crate::bots::colors::*;
use crate::bots::memory::logic::Lesson;
use crate::desktop::Desktop;
use agents::bots::Draft;
use gpui_kit::*;
use serde_json::Value;
use theme::icon;
use ui::Variant;

/// What the owner pressed on a proposal card.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ProposalAction {
    Accept(String),
    Dismiss(String),
    OpenBot(String),
    /// Opens the bot's settings.
    Settings(String),
    /// Opens the bot's Memory page to edit a lesson before remembering it.
    EditLesson {
        bot: String,
        draft: String,
    },
}

/// A bot a proposal made, as its card shows it.
pub(crate) struct Made {
    pub id: String,
    pub name: String,
    pub look: ui::Look,
    pub job: String,
}

/// The card for the bot a proposal made: its face, its job line, Made, then Open and Settings.
pub(crate) fn made(id: &str, m: &Made, cx: &mut Context<Desktop>) -> Div {
    let head = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(ui::mascot(m.look, 28., ui::Mood::Idle))
        .child(div().flex_none().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(m.name.clone()))
        .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(TEXT_2).child(m.job.clone()))
        .child(
            div()
                .h(px(20.))
                .px(px(8.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(3.))
                .rounded(px(10.))
                .bg(SUCCESS_BG)
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(SUCCESS_TEXT)
                .child(icon("check", 11., SUCCESS_TEXT))
                .child("Made"),
        );
    let foot = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            ui::button(SharedString::from(format!("{id}-open")), Variant::Secondary, None, format!("Open {}", m.name))
                .on_click(cx.listener(emit(ProposalAction::OpenBot(m.id.clone())))),
        )
        .child(
            ui::button(SharedString::from(format!("{id}-settings")), Variant::Ghost, None, "Settings")
                .on_click(cx.listener(emit(ProposalAction::Settings(m.id.clone())))),
        );
    div().child(ui::card(SharedString::from(format!("{id}-made"))).flex().flex_col().gap(px(10.)).child(head).child(foot))
}

/// Where the draft behind a card stands.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Shown {
    Open,
    /// Accepted; `open` is the bot to open, for a bot proposal.
    Created {
        open: Option<String>,
    },
    Dismissed,
    Expired,
    /// pocketd no longer lists it.
    Gone,
}

/// Where `draft` stands at `now` (ms): an open draft past its expiry shows expired before pocketd marks it.
pub(crate) fn shown(draft: Option<&Draft>, now: i64) -> Shown {
    let Some(d) = draft else { return Shown::Gone };
    match d.status.as_str() {
        "accepted" => Shown::Created { open: d.result.bot_ids.first().cloned().filter(|_| d.kind == "bot") },
        "dismissed" => Shown::Dismissed,
        "expired" => Shown::Expired,
        _ if d.expires_at > 0 && d.expires_at <= now => Shown::Expired,
        _ => Shown::Open,
    }
}

/// What a card says about a draft.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Proposal {
    pub name: String,
    /// The proposing bot's name.
    pub by: String,
    /// The draft soul's first paragraph.
    pub does: String,
    pub why: String,
    pub skills: Vec<String>,
    pub connectors: Vec<String>,
}

/// `d` as its card says it; `bots` maps bot ids to names.
pub(crate) fn proposal(d: &Draft, bots: &[(String, String)]) -> Proposal {
    let text = |key: &str| d.body.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let bot_name = |id: &str| bots.iter().find(|(b, _)| b == id).map_or_else(|| id.to_string(), |(_, n)| n.clone());
    Proposal {
        name: text("name"),
        by: bot_name(&d.bot_id),
        does: first_paragraph(&text("soul")),
        why: d.why.clone(),
        skills: names(d.body.get("skills")),
        connectors: names(d.body.get("connectors")),
    }
}

/// A list of names given as strings or as objects with a `name`.
fn names(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|list| list.iter().filter_map(|e| e.as_str().or_else(|| e.get("name").and_then(Value::as_str))).map(str::to_string).collect())
        .unwrap_or_default()
}

/// A soul's first paragraph of prose, its heading skipped and its lines joined.
fn first_paragraph(soul: &str) -> String {
    soul.lines().map(str::trim).skip_while(|l| l.is_empty() || l.starts_with('#')).take_while(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

fn emit(action: ProposalAction) -> impl Fn(&mut Desktop, &ClickEvent, &mut Window, &mut Context<Desktop>) + 'static {
    move |this, _, window, cx| this.on_proposal(&action, window, cx)
}

/// What a lesson card says once its draft is answered; none while it is open.
pub(crate) fn lesson_status(shown: &Shown) -> Option<&'static str> {
    match shown {
        Shown::Open => None,
        Shown::Created { .. } => Some("Remembered"),
        Shown::Dismissed => Some("Dismissed"),
        Shown::Expired => Some("Expired. Correct the bot again if you still want it kept."),
        Shown::Gone => Some("This suggestion is gone."),
    }
}

/// The card for a lesson the bot suggests: its text, scope and source, then Remember, Edit and Dismiss.
pub(crate) fn lesson_card(id: &str, bot: &str, l: &Lesson, shown: &Shown, cx: &mut Context<Desktop>) -> Div {
    let head = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(TEXT_3).child("Suggested lesson"))
        .child(ui::tag("Memory"));
    let lines = l.lines().into_iter().map(|(label, value)| {
        div()
            .flex()
            .gap(px(10.))
            .text_size(px(12.5))
            .child(div().w(px(110.)).flex_none().text_color(TEXT_3).child(label))
            .child(div().flex_1().min_w_0().text_color(TEXT_2).child(value))
    });
    let foot = match lesson_status(shown) {
        None => div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                ui::button(SharedString::from(format!("{id}-remember")), Variant::Primary, None, "Remember")
                    .on_click(cx.listener(emit(ProposalAction::Accept(l.id.clone())))),
            )
            .child(
                ui::button(SharedString::from(format!("{id}-edit")), Variant::Secondary, None, "Edit")
                    .on_click(cx.listener(emit(ProposalAction::EditLesson { bot: bot.into(), draft: l.id.clone() }))),
            )
            .child(ui::link(SharedString::from(format!("{id}-dismiss")), "Dismiss").on_click(cx.listener(emit(ProposalAction::Dismiss(l.id.clone()))))),
        Some(note) => div().text_size(px(12.5)).text_color(if matches!(shown, Shown::Created { .. }) { SUCCESS } else { TEXT_3 }).child(note),
    };
    div().child(
        ui::card(SharedString::from(format!("{id}-lesson")))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(head)
            .child(div().text_size(px(13.5)).text_color(TEXT).child(l.text.clone()))
            .children(lines)
            .child(foot),
    )
}

/// The card for draft `draft`, at transcript row `id`.
pub(crate) fn card(id: &str, draft: &str, p: &Proposal, shown: &Shown, cx: &mut Context<Desktop>) -> Div {
    let head = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(ui::avatar(&crate::util::initials(&p.name), 28.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).truncate().child(p.name.clone()))
                .child(div().text_size(px(12.)).text_color(TEXT_3).child(format!("Proposed by {}", p.by))),
        )
        .child(ui::tag("New bot"));
    let list = |v: &[String]| v.join(", ");
    let fields = [("Does", p.does.clone()), ("Why", p.why.clone()), ("Skills", list(&p.skills)), ("Connectors", list(&p.connectors))];
    let fields = fields.into_iter().filter(|(_, v)| !v.is_empty()).map(|(label, value)| {
        div()
            .flex()
            .gap(px(10.))
            .text_size(px(12.5))
            .child(div().w(px(84.)).flex_none().text_color(TEXT_3).child(label))
            .child(div().flex_1().min_w_0().text_color(TEXT_2).child(value))
    });
    let note = |text: String| div().text_size(px(12.5)).text_color(TEXT_3).child(text);
    let foot = match shown {
        Shown::Open => div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                ui::button(SharedString::from(format!("{id}-create")), Variant::Primary, None, "Create bot")
                    .on_click(cx.listener(emit(ProposalAction::Accept(draft.into())))),
            )
            .child(ui::link(SharedString::from(format!("{id}-dismiss")), "Not now").on_click(cx.listener(emit(ProposalAction::Dismiss(draft.into()))))),
        Shown::Created { open } => {
            div().flex().items_center().gap(px(8.)).child(div().text_size(px(12.5)).text_color(SUCCESS).child("Created")).children(open.clone().map(|bot| {
                ui::button(SharedString::from(format!("{id}-open")), Variant::Secondary, None, format!("Open {}", p.name))
                    .on_click(cx.listener(emit(ProposalAction::OpenBot(bot))))
            }))
        }
        Shown::Dismissed => note("Dismissed".into()),
        Shown::Expired => note(format!("Expired. Ask {} again if you still want it.", p.by)),
        Shown::Gone => note("This proposal is gone.".into()),
    };
    div().child(ui::card(SharedString::from(format!("{id}-proposal"))).flex().flex_col().gap(px(10.)).child(head).children(fields).child(foot))
}

impl Desktop {
    /// The owner's answer on a proposal card.
    pub(crate) fn on_proposal(&mut self, action: &ProposalAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            // No edits: W refuses `edits: {}`, so Null leaves the field out.
            ProposalAction::Accept(draft) => _ = self.outbox.local.draft_accept(draft, Value::Null),
            ProposalAction::Dismiss(draft) => _ = self.outbox.local.draft_dismiss(draft),
            ProposalAction::OpenBot(bot) => self.open_bot(bot, window, cx),
            ProposalAction::EditLesson { bot, draft } => {
                self.open_bot(bot, window, cx);
                self.change_tab(crate::bots::tab::Tab::Memory, cx);
                self.bot_screens.memory.update(cx, |m, cx| m.edit_lesson(draft, cx));
            }
            ProposalAction::Settings(bot) => {
                self.open_bot(bot, window, cx);
                self.change_tab(crate::bots::tab::Tab::Settings, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: with it, `#[test]` here hit the recursion limit on CI.
    use super::{Shown, lesson_status, proposal, shown};
    use agents::bots::{Draft, DraftResult};
    use serde_json::json;

    fn draft(status: &str, body: serde_json::Value) -> Draft {
        Draft { id: "drf_1".into(), bot_id: "bot_seo".into(), kind: "bot".into(), body, status: status.into(), expires_at: 2_000, ..Default::default() }
    }

    #[test]
    fn a_draft_shows_open_until_accepted_dismissed_or_past_its_expiry() {
        assert_eq!(shown(Some(&draft("open", json!({}))), 1_000), Shown::Open);
        assert_eq!(shown(Some(&draft("open", json!({}))), 2_000), Shown::Expired);
        assert_eq!(shown(Some(&draft("expired", json!({}))), 0), Shown::Expired);
        assert_eq!(shown(Some(&draft("dismissed", json!({}))), 0), Shown::Dismissed);
        let made = Draft { result: DraftResult { bot_ids: vec!["bot_links".into()] }, ..draft("accepted", json!({})) };
        assert_eq!(shown(Some(&made), 0), Shown::Created { open: Some("bot_links".into()) });
        let skill = Draft { kind: "skill".into(), ..draft("accepted", json!({})) };
        assert_eq!(shown(Some(&skill), 0), Shown::Created { open: None });
        assert_eq!(shown(None, 0), Shown::Gone);
    }

    #[test]
    fn a_bot_proposal_says_what_it_does_from_its_souls_first_paragraph_and_names_its_skills_and_connectors() {
        let body = json!({
            "name": "Link checker",
            "soul": "# Link checker\n\nChecks every page for broken links\neach night.\n\nReports to the owner.",
            "skills": [{"name": "link-audit", "body": "Crawl and list."}, {"name": "report", "body": "Write it up."}],
            "connectors": ["github"]
        });
        let d = Draft { why: "Broken links keep coming back.".into(), ..draft("open", body) };
        let p = proposal(&d, &[("bot_seo".into(), "SEO watcher".into())]);
        assert_eq!((p.name.as_str(), p.by.as_str()), ("Link checker", "SEO watcher"));
        assert_eq!(p.does, "Checks every page for broken links each night.");
        assert_eq!(p.skills, ["link-audit", "report"]);
        assert_eq!(p.connectors, ["github"]);
        assert_eq!(p.why, "Broken links keep coming back.");
    }

    #[test]
    fn a_lesson_card_offers_its_buttons_while_open_and_says_how_it_ended_after() {
        assert_eq!(lesson_status(&Shown::Open), None);
        assert_eq!(lesson_status(&Shown::Created { open: None }), Some("Remembered"));
        assert_eq!(lesson_status(&Shown::Dismissed), Some("Dismissed"));
    }
}
