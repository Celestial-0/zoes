//! The check before merging a worker's PR: its checks, whether it is up to date, conflicts, and red flags such as a
//! skipped test or edits outside the bot's folders, with Refresh and Merge, which reads "Merge anyway" while a flag
//! stands and asks once more before it merges.

use super::cards::{shell, small};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use crate::desktop::chrome::Overlay;
use agents::bots::{BotInfo, Proof};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashMap;
use theme::{MONO, icon};
use ui::{StepMark, Variant};

/// A worker's merge check: asked under a request id, or answered.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Proofing {
    Asked(String),
    Came(Box<Proof>),
}

/// A merge sent to pocketd: the bot, its worker's task and the PR's number.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Merge {
    pub bot: String,
    pub task: String,
    pub number: u32,
}

/// What a reply to a bot request settled.
#[derive(Debug, PartialEq)]
pub(crate) enum Settled {
    /// It answered none of the checks or merges here.
    Other,
    /// A check pocketd refused, now shown as failed, or one it answered.
    Check,
    Merge {
        merge: Merge,
        failed: bool,
    },
}

/// Each worker's merge check by task id, and the merges sent by request id.
#[derive(Default)]
pub(crate) struct Proofs {
    checks: HashMap<String, Proofing>,
    merges: HashMap<String, Merge>,
}

impl Proofs {
    pub(crate) fn get(&self, task: &str) -> Option<&Proofing> {
        self.checks.get(task)
    }

    pub(crate) fn asked(&mut self, task: &str, request: String) {
        self.checks.insert(task.to_string(), Proofing::Asked(request));
    }

    pub(crate) fn came(&mut self, p: Proof) {
        self.checks.insert(p.task_id.clone(), Proofing::Came(Box::new(p)));
    }

    pub(crate) fn merging(&mut self, request: String, merge: Merge) {
        self.merges.insert(request, merge);
    }

    /// Forgets the checks and merges still in flight when the link to pocketd dropped, so each card asks again.
    pub(crate) fn forget_unanswered(&mut self) {
        self.checks.retain(|_, p| matches!(p, Proofing::Came(_)));
        self.merges.clear();
    }

    /// Settles the merge or check sent as `request`; a check pocketd refused reads as one GitHub didn't answer.
    pub(crate) fn settle(&mut self, request: &str, failed: bool) -> Settled {
        if let Some(merge) = self.merges.remove(request) {
            return Settled::Merge { merge, failed };
        }
        let Some(task) = self.checks.iter().find(|(_, p)| matches!(p, Proofing::Asked(r) if r == request)).map(|(t, _)| t.clone()) else {
            return Settled::Other;
        };
        if failed {
            self.came(Proof { task_id: task, problem: "failed".into(), ..Default::default() });
        }
        Settled::Check
    }
}

/// What the card lists, a mark and a line each.
pub(crate) fn checklist(p: &Proof, bot: &str) -> Vec<(StepMark, String)> {
    let base = p.pr.as_ref().map_or("its base", |pr| pr.base.as_str());
    let mut out = Vec::new();
    out.push(match p.checks {
        Some(c) if c.failed > 0 => (StepMark::Failed, crate::util::plural(c.failed as usize, "check fails", "checks fail")),
        Some(c) if c.pending > 0 => (StepMark::Now, crate::util::plural(c.pending as usize, "check still runs", "checks still run")),
        Some(c) if c.passed > 0 => (StepMark::Done, "Checks pass on the last commit".into()),
        _ => (StepMark::Next, "No checks ran".into()),
    });
    out.push(match p.behind {
        0 => (StepMark::Done, format!("Up to date with {base}")),
        n => (StepMark::Look, format!("{} behind {base}", crate::util::plural(n as usize, "commit", "commits"))),
    });
    if p.mergeable == "CONFLICTING" {
        out.push((StepMark::Failed, format!("Conflicts with {base}")));
    }
    for f in &p.flags {
        match f.kind.as_str() {
            "skipped-test" => out.push((StepMark::Failed, format!("Skips \u{201c}{}\u{201d}", f.text))),
            "outside-folders" => out.push((StepMark::Look, format!("Edits {}, outside {bot}\u{2019}s folders", places(&f.paths)))),
            _ => {}
        }
    }
    out
}

/// "apps/api", "a and b", "a, b and 3 more".
fn places(paths: &[String]) -> String {
    match paths {
        [] => "files".into(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    }
}

/// Merge, or "Merge anyway" while a red flag stands.
pub(crate) fn merge_label(p: &Proof) -> &'static str {
    if p.flags.is_empty() { "Merge" } else { "Merge anyway" }
}

/// Why the check couldn't run, under "Couldn't check #809".
pub(crate) fn problem_line(problem: &str) -> &'static str {
    match problem {
        "missing" => "GitHub CLI isn't installed on this computer.",
        "signedOut" => "GitHub CLI isn't signed in.",
        "noRemote" => "The worker's repo has no GitHub remote.",
        "noPR" => "The worker's branch has no open PR.",
        _ => "GitHub didn't answer.",
    }
}

fn bone(w: f32, h: f32) -> Div {
    div().w(relative(w)).h(px(h)).rounded(px(4.)).bg(FILL_2)
}

impl Desktop {
    /// Asks pocketd for worker `task`'s merge check, again on Refresh.
    pub(crate) fn bot_proof_ask(&mut self, bot: &str, task: &str) {
        let request = self.outbox.local.bot_proof(bot, task);
        self.bot_screens.chat.proofs.asked(task, request);
    }

    pub(crate) fn bot_proof_came(&mut self, p: Proof, cx: &mut Context<Self>) {
        self.bot_screens.chat.proofs.came(p);
        cx.notify();
    }

    /// Settles a merge, or a check pocketd refused; true when `request` was one.
    pub(crate) fn bot_proof_reply(&mut self, request: &str, failed: bool, cx: &mut Context<Self>) -> bool {
        match self.bot_screens.chat.proofs.settle(request, failed) {
            Settled::Other => false,
            Settled::Check => true,
            Settled::Merge { merge, failed } => {
                if !failed {
                    self.tell(format!("Merged #{}", merge.number), cx);
                }
                self.bot_proof_ask(&merge.bot, &merge.task);
                true
            }
        }
    }

    /// The merge check on a worker's delivered PR, asked for the first time it shows.
    pub(super) fn bot_proof_card(&mut self, bot: &BotInfo, id: &str, task: &str, pr: &agents::bots::PrRef, cx: &mut Context<Self>) -> Div {
        if self.bot_screens.chat.proofs.get(task).is_none() {
            self.bot_proof_ask(&bot.id, task);
        }
        let refresh = {
            let (bid, task) = (bot.id.clone(), task.to_string());
            small(format!("{id}-refresh"), Variant::Ghost, None, "Refresh").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.bot_proof_ask(&bid, &task);
                cx.notify();
            }))
        };
        let p = match self.bot_screens.chat.proofs.get(task) {
            Some(Proofing::Came(p)) => p.clone(),
            _ => return shell().child(bone(0.4, 13.)).child(bone(0.72, 10.)).child(bone(0.55, 10.)),
        };
        if !p.problem.is_empty() {
            return shell()
                .child(
                    div().flex().items_center().gap(px(8.)).child(icon("state-failed", 15., FAILED_TEXT)).child(
                        div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(format!("Couldn\u{2019}t check #{}", pr.number)),
                    ),
                )
                .child(div().text_size(px(12.5)).text_color(TEXT_2).child(problem_line(&p.problem)))
                .child(div().flex().gap(px(6.)).child(refresh).child({
                    let url = format!("https://github.com/{}/pull/{}", pr.repo, pr.number);
                    small(format!("{id}-pr"), Variant::Ghost, Some("external"), "Open PR").on_click(move |_, _, cx| cx.open_url(&url))
                }));
        }
        let (number, repo, title, url) = match &p.pr {
            Some(x) => (x.number, x.repo.clone(), x.title.clone(), x.url.clone()),
            None => (pr.number, pr.repo.clone(), String::new(), format!("https://github.com/{}/pull/{}", pr.repo, pr.number)),
        };
        let name = repo.rsplit('/').next().unwrap_or(&repo).to_string();
        let open = small(format!("{id}-pr"), Variant::Secondary, Some("external"), "Open").on_click(move |_, _, cx| cx.open_url(&url));
        let top = div()
            .flex()
            .items_center()
            .gap(px(7.))
            .text_size(px(12.5))
            .text_color(TEXT_2)
            .child(icon("pull-request", 14., SUCCESS_TEXT))
            .child(name)
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(format!("#{number}")))
            .child(div().flex_1())
            .child(open);
        let meta = p.pr.as_ref().map(|x| {
            let chip = |t: String| div().px(px(5.)).rounded(px(4.)).bg(FILL_2).font_family(MONO).text_size(px(11.5)).text_color(TEXT_2).child(t);
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(TEXT_3)
                .child(chip(x.head.clone()))
                .child(icon("arrow-right", 12., TEXT_4))
                .child(chip(x.base.clone()))
                .children(p.diff.map(|d| ui::change_size(d.additions, d.deletions, d.files, 12.)))
        });
        let checks = checklist(&p, &bot.name).into_iter().map(|(mark, text)| {
            let color = match mark {
                StepMark::Failed => FAILED_TEXT,
                StepMark::Look => WAITING_TEXT,
                _ => TEXT_2,
            };
            div().flex().items_center().gap(px(9.)).text_size(px(12.5)).text_color(color).child(ui::step_mark(mark, 15.)).child(div().min_w_0().child(text))
        });
        // A bot on a linked host has its worktree there, where gh.pr.merge from here can't reach.
        let merge = (bot.host.is_empty() && !p.tree.is_empty()).then(|| {
            let label = merge_label(&p);
            let task = task.to_string();
            small(format!("{id}-merge"), if p.flags.is_empty() { Variant::Primary } else { Variant::Secondary }, None, label)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open(Overlay::MergeBotPr(task.clone()), window, cx)))
        });
        shell()
            .child(top)
            .when(!title.is_empty(), |c| c.child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(title)))
            .children(meta)
            .child(div().flex().flex_col().gap(px(6.)).children(checks))
            .child(div().flex().items_center().gap(px(6.)).child(div().flex_1()).child(refresh).children(merge))
    }
}

#[cfg(test)]
mod tests {
    use super::{Merge, Proofing, Proofs, Settled, checklist, merge_label, places};
    use agents::bots::Proof;
    use agents::bots::{Checks, Flag, ProofPr};
    use ui::StepMark;

    fn line(mark: StepMark, text: &str) -> (StepMark, String) {
        (mark, text.to_string())
    }

    fn proof() -> Proof {
        Proof {
            task_id: "t".into(),
            tree: "/w".into(),
            pr: Some(ProofPr { number: 809, base: "main".into(), ..Default::default() }),
            checks: Some(Checks { passed: 4, failed: 0, pending: 0 }),
            mergeable: "MERGEABLE".into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_clean_pr_passes_its_checks_is_up_to_date_and_merges_plainly() {
        let p = proof();
        assert_eq!(checklist(&p, "Scout"), [line(StepMark::Done, "Checks pass on the last commit"), line(StepMark::Done, "Up to date with main")]);
        assert_eq!(merge_label(&p), "Merge");
    }

    #[test]
    fn a_flag_lists_and_turns_merge_into_merge_anyway() {
        let flags = vec![
            Flag { kind: "skipped-test".into(), text: "applies coupon on yearly plan".into(), paths: vec![] },
            Flag { kind: "outside-folders".into(), text: String::new(), paths: vec!["apps/api".into()] },
        ];
        let p = Proof { flags, behind: 3, mergeable: "CONFLICTING".into(), checks: Some(Checks { passed: 1, failed: 2, pending: 0 }), ..proof() };
        let lines: Vec<(StepMark, String)> = checklist(&p, "Scout");
        assert_eq!(
            lines,
            [
                line(StepMark::Failed, "2 checks fail"),
                line(StepMark::Look, "3 commits behind main"),
                line(StepMark::Failed, "Conflicts with main"),
                line(StepMark::Failed, "Skips \u{201c}applies coupon on yearly plan\u{201d}"),
                line(StepMark::Look, "Edits apps/api, outside Scout\u{2019}s folders"),
            ]
        );
        assert_eq!(merge_label(&p), "Merge anyway");
    }

    #[test]
    fn a_reply_settles_its_merge_or_check_and_a_refused_check_reads_as_failed() {
        let mut p = Proofs::default();
        p.asked("t", "r1".into());
        p.merging("r2".into(), Merge { bot: "b".into(), task: "t".into(), number: 809 });
        assert_eq!(p.settle("r9", false), Settled::Other);
        assert_eq!(p.settle("r2", true), Settled::Merge { merge: Merge { bot: "b".into(), task: "t".into(), number: 809 }, failed: true });
        assert_eq!(p.settle("r2", false), Settled::Other, "a merge settles once");
        assert_eq!(p.settle("r1", true), Settled::Check);
        assert!(matches!(p.get("t"), Some(Proofing::Came(c)) if c.problem == "failed"));
    }

    #[test]
    fn running_checks_and_many_paths_read_short() {
        let p = Proof { checks: Some(Checks { passed: 0, failed: 0, pending: 1 }), ..proof() };
        assert_eq!(checklist(&p, "S")[0], line(StepMark::Now, "1 check still runs"));
        assert_eq!(checklist(&Proof { checks: None, ..proof() }, "S")[0], line(StepMark::Next, "No checks ran"));
        let many: Vec<String> = ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect();
        assert_eq!(places(&many), "a, b and 2 more");
    }

    #[test]
    fn a_dropped_link_forgets_what_was_in_flight_and_keeps_what_came() {
        let mut proofs = Proofs::default();
        proofs.asked("waiting", "r1".into());
        proofs.came(proof());
        proofs.merging("r2".into(), Merge { bot: "b".into(), task: "t".into(), number: 9 });
        proofs.forget_unanswered();
        assert!(proofs.get("waiting").is_none());
        assert!(matches!(proofs.get("t"), Some(Proofing::Came(_))));
        assert!(matches!(proofs.settle("r2", false), Settled::Other));
    }
}
