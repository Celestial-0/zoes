//! The bot settings sheet over plain data: its fields as the bot has them, and what Save sends, which is only what the
//! owner changed.

use crate::modals::bot_fields::{soul_of, split_job};
use crate::modals::new_bot::draft::refused;
use agents::bots::{BotInfo, BotPatch};
use ui::Look;

/// The sheet's fields. `workers` is the wire's list: empty is the bot's own harness only.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Fields {
    pub(crate) look: Look,
    pub(crate) name: String,
    pub(crate) job: String,
    pub(crate) projects: Vec<String>,
    pub(crate) harness: String,
    pub(crate) access: String,
    pub(crate) workers: Vec<String>,
    pub(crate) computer: String,
    pub(crate) new_work: String,
    pub(crate) folders: Vec<String>,
    /// SOUL.md below its job; none until pocketd sent the file.
    pub(crate) instructions: Option<String>,
    pub(crate) pinned: bool,
    pub(crate) reviews: bool,
    pub(crate) allow: Vec<String>,
}

impl Fields {
    pub(crate) fn of(bot: &BotInfo) -> Self {
        let projects = if bot.projects.is_empty() && !bot.project.is_empty() { vec![bot.project.clone()] } else { bot.projects.clone() };
        Self {
            look: Look::decode(&bot.avatar),
            name: bot.name.clone(),
            job: bot.job.clone(),
            projects,
            harness: bot.harness().to_string(),
            access: bot.access.clone(),
            workers: bot.workers.clone(),
            computer: bot.host.clone(),
            new_work: bot.new_work.clone(),
            folders: bot.folders.clone(),
            instructions: None,
            pinned: bot.pinned,
            reviews: bot.reviews,
            allow: bot.allow.clone(),
        }
    }

    /// Takes SOUL.md as pocketd sent it: what follows its job becomes the instructions.
    pub(crate) fn with_soul(mut self, soul: &str) -> Self {
        self.instructions = Some(split_job(soul).1.trim_end().to_string());
        self
    }

    /// Whether its workers may run on `harness`.
    pub(crate) fn may_start(&self, harness: &str) -> bool {
        if self.workers.is_empty() { self.harness == harness } else { self.workers.iter().any(|w| w == harness) }
    }

    /// Turns `harness` on or off for its workers, in `order`; only its own harness alone is kept as empty.
    pub(crate) fn toggle_worker(&mut self, harness: &str, order: &[&str]) {
        let on = !self.may_start(harness);
        let next: Vec<String> = order.iter().filter(|h| if **h == harness { on } else { self.may_start(h) }).map(|h| h.to_string()).collect();
        self.workers = if next == [self.harness.clone()] { Vec::new() } else { next };
    }
}

/// What Save sends: the patch of the fields that changed, and the whole SOUL.md when its instructions did.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Save {
    pub(crate) patch: Option<BotPatch>,
    pub(crate) soul: Option<String>,
}

fn changed<T: PartialEq + Clone>(was: &T, now: &T) -> Option<T> {
    (was != now).then(|| now.clone())
}

/// What Save sends for `now` against `was`, or why it can't: a name that is empty or another bot's. A changed job goes
/// in the patch unless the instructions changed too: then SOUL.md is written whole, job and all, so the two can't race.
pub(crate) fn save(bot: &BotInfo, was: &Fields, now: &Fields, bots: &[BotInfo]) -> Result<Save, String> {
    let name = now.name.trim();
    if let Some(e) = refused(name, Some(&bot.id), bots) {
        return Err(e);
    }
    let job = now.job.split_whitespace().collect::<Vec<_>>().join(" ");
    let soul = match (&was.instructions, &now.instructions) {
        (Some(a), Some(b)) if a.trim() != b.trim() => Some(soul_of(&job, b)),
        _ => None,
    };
    let patch = BotPatch {
        name: (name != was.name).then(|| name.to_string()),
        avatar: (now.look != was.look).then(|| now.look.encode()),
        job: (soul.is_none() && job != was.job).then(|| job.clone()),
        projects: changed(&was.projects, &now.projects),
        access: changed(&was.access, &now.access),
        agent: changed(&was.harness, &now.harness),
        workers: changed(&was.workers, &now.workers),
        host: changed(&was.computer, &now.computer),
        new_work: changed(&was.new_work, &now.new_work),
        folders: changed(&was.folders, &now.folders),
        pinned: changed(&was.pinned, &now.pinned),
        reviews: changed(&was.reviews, &now.reviews),
        allow: changed(&was.allow, &now.allow),
        ..Default::default()
    };
    Ok(Save { patch: (patch != BotPatch::default()).then_some(patch), soul })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui::{Acc, Body};

    fn scout() -> BotInfo {
        BotInfo {
            id: "bot-6".into(),
            name: "Scout".into(),
            avatar: "mascot:cap:mint".into(),
            job: "Finds bugs".into(),
            project: "/a/zoes".into(),
            projects: vec!["/a/zoes".into()],
            new_work: "ask".into(),
            allow: vec!["pnpm vitest run apps/web".into(), "git status*".into()],
            ..Default::default()
        }
    }

    #[test]
    fn saving_unchanged_fields_sends_nothing() {
        let bot = scout();
        let was = Fields::of(&bot).with_soul("Finds bugs\n\nUse pnpm.\n");
        assert_eq!(save(&bot, &was, &was.clone(), std::slice::from_ref(&bot)), Ok(Save::default()));
    }

    #[test]
    fn the_patch_holds_only_the_fields_that_changed() {
        let bot = scout();
        let was = Fields::of(&bot);
        let now = Fields {
            new_work: "now".into(),
            pinned: true,
            reviews: true,
            folders: vec!["apps/web/**".into()],
            allow: vec!["git status*".into()],
            look: Look { acc: Acc::None, body: Body::Teal },
            ..was.clone()
        };
        let sent = save(&bot, &was, &now, &[]).unwrap();
        let want = BotPatch {
            avatar: Some("mascot:none:teal".into()),
            new_work: Some("now".into()),
            pinned: Some(true),
            reviews: Some(true),
            folders: Some(vec!["apps/web/**".into()]),
            allow: Some(vec!["git status*".into()]),
            ..Default::default()
        };
        assert_eq!(sent, Save { patch: Some(want), soul: None });
    }

    #[test]
    fn a_new_job_alone_goes_in_the_patch_and_with_new_instructions_in_soul_md() {
        let bot = scout();
        let was = Fields::of(&bot).with_soul("Finds bugs\n\nUse pnpm.\n");
        let job = Fields { job: " Finds  and fixes bugs ".into(), ..was.clone() };
        assert_eq!(save(&bot, &was, &job, &[]).unwrap().patch.and_then(|p| p.job).as_deref(), Some("Finds and fixes bugs"));
        let both = Fields { instructions: Some("Use bun.".into()), ..job };
        assert_eq!(save(&bot, &was, &both, &[]).unwrap(), Save { patch: None, soul: Some("Finds and fixes bugs\n\nUse bun.\n".into()) });
    }

    #[test]
    fn instructions_not_yet_read_are_never_written() {
        let bot = scout();
        let was = Fields::of(&bot);
        let now = Fields { instructions: Some("New".into()), ..was.clone() };
        assert_eq!(save(&bot, &was, &now, &[]).unwrap().soul, None);
    }

    #[test]
    fn changed_name_job_and_permissions_keep_the_avatar() {
        let bot = scout();
        let was = Fields::of(&bot);
        let now = Fields { name: "Milo".into(), job: "Review code".into(), access: "auto".into(), ..was.clone() };
        assert_eq!(
            save(&bot, &was, &now, &[]).unwrap().patch,
            Some(BotPatch { name: Some(now.name), job: Some(now.job), access: Some(now.access), ..Default::default() })
        );
    }

    #[test]
    fn a_name_another_bot_has_is_refused() {
        let bot = scout();
        let other = BotInfo { id: "bot-7".into(), name: "Specs".into(), ..Default::default() };
        let was = Fields::of(&bot);
        let now = Fields { name: "specs".into(), ..was.clone() };
        assert!(save(&bot, &was, &now, &[bot.clone(), other]).is_err());
    }

    #[test]
    fn workers_toggle_off_the_bots_own_harness_alone_as_empty() {
        let bot = scout();
        let mut f = Fields::of(&bot);
        let order = ["claude", "codex"];
        assert!(f.may_start("claude") && !f.may_start("codex"));
        f.toggle_worker("codex", &order);
        assert_eq!(f.workers, ["claude", "codex"]);
        f.toggle_worker("codex", &order);
        assert!(f.workers.is_empty());
    }
}
