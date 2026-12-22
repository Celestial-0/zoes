use super::logic::{Col, Item, Quick, quick};
use super::side::Extra;
use super::{Activity, ActivityEvent};
use crate::util::{ago, now_ms};
use agents::{Decision, Permission};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::Instant;
use theme::*;

const ROW_HEIGHT: f32 = 40.;
const PILL_W: f32 = 104.;
const AGE_W: f32 = 32.;
const ACTIONS_W: f32 = 140.;

/// A status's glyph, turning while `busy`: an animation that never stops redraws the whole window every frame.
pub(super) fn state_glyph(name: &'static str, color: Token, size: f32, busy: bool) -> AnyElement {
    let glyph = icon(name, size, color);
    if !busy {
        return glyph.into_any_element();
    }
    glyph
        .with_animation(("activity-spin", size as usize), Animation::new(std::time::Duration::from_millis(1600)).repeat_synced().with_max_fps(20.), |s, t| {
            s.with_transformation(Transformation::rotate(percentage(t)))
        })
        .into_any_element()
}

/// A group's glyph and colour.
pub(super) fn col_icon(col: Col) -> (&'static str, Token) {
    match col {
        Col::NeedsYou => ("state-needs", WAITING),
        Col::Done => ("state-done", SUCCESS),
        Col::Working => ("state-working", WORKING),
        Col::InReview => ("state-review", TEXT_2),
        Col::Idle => ("state-idle", TEXT_3),
    }
}

/// A session's glyph: its group's, but a failed turn and an agent that isn't attached say so.
pub(super) fn item_glyph(item: &Item, size: f32) -> AnyElement {
    let (name, color) = match item.status {
        None => ("state-detached", TEXT_3),
        Some(_) if item.failed() => ("state-failed", FAILED),
        Some(_) => col_icon(item.col()),
    };
    state_glyph(name, color, size, item.col() == Col::Working)
}

/// A small outlined tag, as a row's diff shows.
fn tag() -> Div {
    div()
        .h(px(20.))
        .px(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .rounded(px(10.))
        .bg(SURFACE)
        .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5)])
        .text_size(px(11.5))
        .text_color(TEXT_2)
        .whitespace_nowrap()
}

/// A 24px pill button: primary is ink, the rest are tinted.
pub(super) fn sm_button(id: SharedString, lead: Option<&'static str>, label: impl Into<SharedString>, primary: bool) -> Stateful<Div> {
    let fg = if primary { ON_PRIMARY } else { TEXT };
    let b = div()
        .id(id)
        .h(px(24.))
        .px(px(10.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .rounded(px(12.))
        .cursor_pointer()
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .text_color(fg)
        .children(lead.map(|name| icon(name, 12., fg)))
        .child(label.into());
    if primary {
        b.bg(PRIMARY).shadow(vec![BoxShadow { inset: true, ..ui::shadow(rgba(0xffffff2e), 1., 0.) }]).hover(|s| s.opacity(0.9))
    } else {
        b.bg(FILL_3).hover(|s| s.bg(FILL_4))
    }
}

/// The agent's short name, as its brand gives it, else its id.
pub(super) fn agent_short(provider: &str) -> String {
    brand(provider).map_or(provider, |b| b.short).to_string()
}

/// The project's tile, as the sidebar shows it.
pub(super) fn badge(mark: &ui::Mark) -> Div {
    ui::repo_tile(mark, 16., false)
}

/// "Bash wants to run" before its command in a chip.
fn ask_line(p: &Permission) -> Div {
    let (verb, what) = p.parts();
    let code = div()
        .min_w_0()
        .truncate()
        .px(px(5.))
        .rounded(px(4.))
        .bg(FILL_3)
        .font_family(MONO)
        .text_size(px(11.5))
        .line_height(px(16.))
        .text_color(TEXT_BODY)
        .child(what);
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(div().flex_none().child(format!("{} {}", p.tool_name, i18n::t(&verb.replacen("Wants", "wants", 1)))))
        .child(code)
}

impl Activity {
    pub(super) fn activity_row(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.grouped.items.get(i) else {
            return div().into_any_element();
        };
        let Some(extra) = self.side.extras.get(&item.id) else {
            // Scrolled past what was asked for last frame; `Desktop` gathers extras, so it must draw again.
            cx.emit(ActivityEvent::WantsExtras);
            return div().h(px(ROW_HEIGHT)).into_any_element();
        };
        let (motion, id) = (self.motion.clone(), item.id.clone());
        let row = self.activity_row_body(item, extra, cx).opacity(motion.borrow().opacity(&id, Instant::now()));
        div()
            .w_full()
            .child(row)
            .on_children_prepainted(move |drawn, window, _| {
                if let Some(&bounds) = drawn.first()
                    && motion.borrow_mut().drew(&id, bounds, Instant::now())
                {
                    window.request_animation_frame();
                }
            })
            .into_any_element()
    }

    /// A row on its own, for its place in the list or its copy in flight.
    pub(super) fn activity_row_body(&self, item: &Item, extra: &Extra, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = item.id.clone();
        let previewed = self.previewed.as_deref() == Some(item.id.as_str());
        let lead = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().size(px(14.)).flex_none().flex().items_center().justify_center().child(item_glyph(item, 14.)))
            .child(div().flex_none().max_w(relative(0.72)).truncate().font_weight(FontWeight::MEDIUM).text_color(TEXT).child(item.title.clone()))
            .children((self.fit.pill && extra.pr.is_some()).then(|| self.activity_pill(extra)).flatten())
            .children(self.activity_say(item, extra));
        let wide = self.fit.wide.then(|| {
            let project = div()
                .w(px(112.))
                .flex_none()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(badge(&extra.mark))
                .child(div().min_w_0().truncate().child(item.project_name.clone()));
            let agent = div().w(px(72.)).flex_none().min_w_0().child(ui::agent_label(&item.provider, agent_short(&item.provider)));
            let branch = div().w(px(160.)).flex_none().min_w_0().flex().items_center().gap(px(5.)).when(!item.branch.is_empty(), |d| {
                d.child(icon("branch", 12., TEXT_2)).child(div().min_w_0().truncate().font_family(MONO).text_size(px(11.5)).child(item.branch.clone()))
            });
            [project, agent, branch]
        });
        let pill =
            (self.fit.pill && extra.pr.is_none()).then(|| div().w(px(PILL_W)).flex_none().min_w_0().flex().justify_end().children(self.activity_pill(extra)));
        let age = div().w(px(AGE_W)).flex_none().flex().justify_end().whitespace_nowrap().child(ago(item.at, now_ms()));
        let actions = div().w(px(ACTIONS_W)).flex_none().flex().justify_end().gap(px(6.)).children(self.activity_actions(item, extra, cx));
        div()
            .id(SharedString::from(format!("activity-{id}")))
            .w_full()
            .h(px(ROW_HEIGHT))
            .pl(px(38.))
            .pr(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(HAIRLINE)
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(TEXT_2)
            .cursor_pointer()
            .when(previewed, |d| d.bg(SELECTION))
            .when(!previewed, |d| d.hover(|s| s.bg(FILL_1)))
            .child(lead.text_size(px(13.)).line_height(px(18.)))
            .children(wide.into_iter().flatten())
            .children(pill)
            .child(age)
            .child(actions)
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                // The list closes the preview on a click; a row opens it instead.
                cx.stop_propagation();
                cx.emit(ActivityEvent::Preview(id.clone()));
            }))
    }

    /// What the row says after its title: its ask, its failure, or what it is doing.
    fn activity_say(&self, item: &Item, extra: &Extra) -> Option<Div> {
        let say = || div().flex_shrink_1().min_w_0().pl(px(4.)).text_size(px(12.)).line_height(px(16.)).text_color(TEXT_2);
        if item.failed() {
            let code = (!item.note.is_empty())
                .then(|| div().flex_none().flex().child(" · ").child(div().font_family(MONO).text_size(px(11.5)).child(item.note.clone())));
            return Some(
                say()
                    .flex()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(div().flex_none().font_weight(FontWeight::MEDIUM).text_color(FAILED_TEXT).child("Turn failed"))
                    .children(code),
            );
        }
        if let Some(p) = extra.ask.as_ref() {
            return Some(match p.questions().first() {
                None => say().overflow_hidden().whitespace_nowrap().child(ask_line(p)),
                Some(q) => say().truncate().child(q.question.clone()),
            });
        }
        (!item.note.is_empty()).then(|| say().truncate().child(item.note.clone()))
    }

    /// The row's PR, else its uncommitted diff.
    fn activity_pill(&self, extra: &Extra) -> Option<Div> {
        if let Some(pr) = &extra.pr {
            let (name, color) = pr.glyph;
            return Some(
                tag()
                    .bg(ACCENT_BG)
                    .shadow(Vec::new())
                    .gap(px(5.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ACCENT)
                    .child(icon(name, 12., color))
                    .child(pr.word)
                    .child(div().font_family(MONO).child(format!("#{}", pr.number))),
            );
        }
        let (added, removed) = extra.diff?;
        Some(tag().child(ui::meta_diff(added, removed, 11.5)))
    }

    /// Deny and Allow once on an ask, Dismiss and Retry on a failed turn, Seen on an unseen one, Create PR for a branch's changes.
    fn activity_actions(&self, item: &Item, extra: &Extra, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let id = item.id.clone();
        let emit = |ev: ActivityEvent| {
            move |_: &mut Activity, _: &ClickEvent, _: &mut Window, cx: &mut Context<Activity>| {
                cx.stop_propagation();
                cx.emit(ev.clone());
            }
        };
        if item.failed() {
            let dismiss =
                sm_button(format!("activity-dismiss-{id}").into(), None, "Dismiss", false).on_click(cx.listener(emit(ActivityEvent::Seen(id.clone()))));
            let retry = extra
                .retry
                .then(|| sm_button(format!("activity-retry-{id}").into(), None, "Retry", true).on_click(cx.listener(emit(ActivityEvent::Retry(id.clone())))));
            return std::iter::once(dismiss).chain(retry).collect();
        }
        if item.col() == Col::NeedsYou {
            return match extra.ask.as_ref() {
                Some(p) if p.questions().is_empty() && !self.side.observe_only => self.activity_answers(&id, &p.request_id, cx),
                _ => Vec::new(),
            };
        }
        match quick(item.col(), &item.branch, extra.diff.is_some(), extra.pr.is_some()) {
            Some(Quick::Seen) => {
                vec![sm_button(format!("activity-seen-{id}").into(), Some("check"), "Seen", false).on_click(cx.listener(emit(ActivityEvent::Seen(id.clone()))))]
            }
            Some(Quick::CreatePr) => {
                vec![
                    sm_button(format!("activity-pr-{id}").into(), Some("pull-request"), "Create PR", false)
                        .on_click(cx.listener(emit(ActivityEvent::CreatePr(id.clone())))),
                ]
            }
            None => Vec::new(),
        }
    }

    pub(super) fn activity_answers(&self, id: &str, request: &str, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        [("deny", "Deny", Decision::Deny, false), ("allow", "Allow once", Decision::Allow, true)]
            .into_iter()
            .map(|(name, label, decision, primary)| {
                let request = request.to_string();
                sm_button(format!("activity-{name}-{id}").into(), None, label, primary).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ActivityEvent::Answer { request: request.clone(), decision });
                }))
            })
            .collect()
    }
}
