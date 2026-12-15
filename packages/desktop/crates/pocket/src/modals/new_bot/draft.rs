//! The New bot sheet over plain data: which of its steps show, what it checks before sending, the `bot.create` it
//! sends, and what follows once pocketd lists the bot: the folder it moves into, how its new work starts and the
//! instructions put in its SOUL.md. The same sheet edits a bot's look.

use agents::bots::{BotInfo, BotPatch, NewBot};
use ui::{Acc, Body, Look};

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Draft {
    pub(crate) look: Look,
    /// The folder a folder's + opened the sheet from.
    pub(crate) folder: Option<String>,
    /// The bot whose look the sheet edits; none makes a new one.
    pub(crate) editing: Option<String>,
    pub(crate) job: String,
    /// The linked host it runs on; empty is this computer.
    pub(crate) computer: String,
    pub(crate) projects: Vec<String>,
    /// The harness picked; none leaves pocketd's default.
    pub(crate) harness: Option<String>,
    pub(crate) new_work: String,
    pub(crate) instructions: String,
}

/// A step of the New bot sheet: who it is, the computer it runs on, and where and how it works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Who,
    Computer,
    Work,
}

impl Step {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Step::Who => "Who is it?",
            Step::Computer => "Where does it live?",
            Step::Work => "Where does it start?",
        }
    }
}

/// The steps a new bot's sheet walks: who it is always; the computer only with two or more to pick from; its projects,
/// harness, new work and instructions only with two or more projects or harnesses to pick from.
pub(crate) fn steps(computers: usize, projects: usize, harnesses: usize) -> Vec<Step> {
    let mut s = vec![Step::Who];
    if computers > 1 {
        s.push(Step::Computer);
    }
    if projects > 1 || harnesses > 1 {
        s.push(Step::Work);
    }
    s
}

/// "Step 2 of 3", or nothing when there is one step.
pub(crate) fn step_words(at: usize, of: usize) -> Option<String> {
    (of > 1).then(|| format!("Step {} of {of}", at + 1))
}

/// Why `name` can't be a bot's: empty, or another bot's ignoring case. `editing` may keep its own name.
pub(crate) fn refused(name: &str, editing: Option<&str>, bots: &[BotInfo]) -> Option<String> {
    if name.is_empty() {
        return Some("A bot needs a name.".into());
    }
    let taken = bots.iter().any(|b| Some(b.id.as_str()) != editing && b.name.trim().eq_ignore_ascii_case(name));
    taken.then(|| format!("{name} is taken. Pick another name."))
}

/// The `bot.create` for `name`, or why it can't go.
pub(crate) fn request(draft: &Draft, name: &str, bots: &[BotInfo]) -> Result<NewBot, String> {
    let name = name.trim();
    match refused(name, None, bots) {
        Some(e) => Err(e),
        None => Ok(NewBot {
            name: name.into(),
            avatar: Some(draft.look.encode()),
            job: Some(draft.job.trim().to_string()).filter(|j| !j.is_empty()),
            projects: draft.projects.clone(),
            agent: draft.harness.clone(),
            ..Default::default()
        }),
    }
}

/// The `bot.update` an edited look sends: only what changed; none when nothing did.
pub(crate) fn edit(bot: &BotInfo, look: Look, name: &str, bots: &[BotInfo]) -> Result<Option<BotPatch>, String> {
    let name = name.trim();
    if let Some(e) = refused(name, Some(&bot.id), bots) {
        return Err(e);
    }
    let patch = BotPatch {
        name: (name != bot.name).then(|| name.to_string()),
        avatar: (Look::decode(&bot.avatar) != look).then(|| look.encode()),
        ..Default::default()
    };
    Ok((patch != BotPatch::default()).then_some(patch))
}

/// The automation the dialog turns into a bot, as much of it as the dialog shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FromAutomation {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) webhook: bool,
}

/// The `bot.create` that turns `from` into a bot named `name`: pocketd takes its prompt as the job.
pub(crate) fn turn_request(draft: &Draft, name: &str, from: &FromAutomation, bots: &[BotInfo]) -> Result<NewBot, String> {
    request(draft, name, bots).map(|req| NewBot { automation_id: Some(from.id.clone()), ..req })
}

/// The look a new sheet starts on for `seed`: a different one each time, so bots made in a row don't all match.
pub(crate) fn shuffled(seed: u64) -> Look {
    let n = seed as usize;
    Look { acc: Acc::ALL[n % Acc::ALL.len()], body: Body::ALL[n / Acc::ALL.len() % Body::ALL.len()] }
}

/// What a `bot.create` was asked for, held until pocketd answers it: the form may change or close meanwhile.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Submitted {
    pub(crate) name: String,
    /// The folder to move it into once listed.
    pub(crate) folder: Option<String>,
    /// How its new work starts, sent once listed: `bot.create` takes none. None leaves the default, asking first.
    pub(crate) new_work: Option<String>,
    /// What to put under its job in SOUL.md once listed; `bot.create` takes only the job.
    pub(crate) instructions: Option<String>,
    /// The linked host it runs on, set once listed: `bot.create` makes every bot on this computer.
    pub(crate) host: Option<String>,
}

impl Submitted {
    pub(crate) fn of(draft: &Draft, name: &str) -> Self {
        Self {
            name: name.trim().to_string(),
            folder: draft.folder.clone(),
            new_work: Some(draft.new_work.clone()).filter(|w| w == "now"),
            instructions: Some(draft.instructions.trim().to_string()).filter(|i| !i.is_empty()),
            host: Some(draft.computer.clone()).filter(|c| !c.is_empty()),
        }
    }
}

/// The bot a create named `name` made: the newest of that name.
pub(crate) fn created<'a>(bots: &'a [BotInfo], name: &str) -> Option<&'a BotInfo> {
    bots.iter().filter(|b| b.name.trim().eq_ignore_ascii_case(name.trim())).max_by_key(|b| b.created_at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str, created_at: i64) -> BotInfo {
        BotInfo { id: format!("bot_{created_at}"), name: name.into(), created_at, ..Default::default() }
    }

    #[test]
    fn a_new_bot_sends_its_name_and_look_only() {
        let draft = Draft { look: Look { acc: Acc::Monocle, body: Body::Teal }, ..Default::default() };
        let sent = request(&draft, "  Scout ", &[]).unwrap();
        assert_eq!(sent, NewBot { name: "Scout".into(), avatar: Some("mascot:monocle:teal".into()), ..Default::default() });
    }

    #[test]
    fn a_name_that_is_empty_or_taken_is_refused() {
        let draft = Draft::default();
        assert_eq!(request(&draft, " ", &[]), Err("A bot needs a name.".into()));
        assert_eq!(request(&draft, "ci watch", &[named("CI Watch", 1)]), Err("ci watch is taken. Pick another name.".into()));
    }

    #[test]
    fn editing_a_look_sends_only_what_changed_and_may_keep_its_own_name() {
        let bot = BotInfo { avatar: "mascot:none:ink".into(), ..named("Scout", 1) };
        let bots = [bot.clone(), named("Specs", 2)];
        assert_eq!(edit(&bot, Look::default(), "Scout", &bots), Ok(None));
        let teal = Look { acc: Acc::None, body: Body::Teal };
        assert_eq!(edit(&bot, teal, "Scout", &bots), Ok(Some(BotPatch { avatar: Some("mascot:none:teal".into()), ..Default::default() })));
        assert_eq!(edit(&bot, Look::default(), " Scout 2 ", &bots).unwrap().and_then(|p| p.name).as_deref(), Some("Scout 2"));
        assert!(edit(&bot, Look::default(), "specs", &bots).is_err());
    }

    #[test]
    fn a_dev_face_saved_again_unchanged_sends_nothing() {
        let bot = BotInfo { avatar: "face:round:teal".into(), ..named("Scout", 1) };
        assert_eq!(edit(&bot, Look { acc: Acc::None, body: Body::Teal }, "Scout", std::slice::from_ref(&bot)), Ok(None));
    }

    #[test]
    fn a_submitted_create_keeps_the_folder_and_name_it_was_asked_with() {
        let draft = Draft { folder: Some("g1".into()), ..Default::default() };
        assert_eq!(Submitted::of(&draft, " Scout "), Submitted { name: "Scout".into(), folder: Some("g1".into()), ..Default::default() });
    }

    #[test]
    fn which_steps_show_for_each_count_of_computers_projects_and_harnesses() {
        assert_eq!(steps(1, 1, 1), [Step::Who]);
        assert_eq!(steps(0, 0, 0), [Step::Who]);
        assert_eq!(steps(2, 1, 1), [Step::Who, Step::Computer]);
        assert_eq!(steps(1, 2, 1), [Step::Who, Step::Work]);
        assert_eq!(steps(1, 0, 3), [Step::Who, Step::Work]);
        assert_eq!(steps(3, 4, 2), [Step::Who, Step::Computer, Step::Work]);
        assert_eq!((step_words(0, 1), step_words(1, 3)), (None, Some("Step 2 of 3".into())));
    }

    #[test]
    fn a_new_bot_sends_its_job_projects_and_harness_and_holds_its_computer_new_work_and_instructions_for_later() {
        let draft = Draft {
            job: " Finds bugs ".into(),
            computer: "devbox".into(),
            projects: vec!["/a".into(), "/b".into()],
            harness: Some("codex".into()),
            new_work: "now".into(),
            instructions: " Use pnpm. ".into(),
            ..Default::default()
        };
        let sent = request(&draft, "Scout", &[]).unwrap();
        assert_eq!((sent.job.as_deref(), sent.host_id.as_deref(), sent.projects.len(), sent.agent.as_deref()), (Some("Finds bugs"), None, 2, Some("codex")));
        let held = Submitted::of(&draft, "Scout");
        assert_eq!((held.new_work.as_deref(), held.instructions.as_deref(), held.host.as_deref()), (Some("now"), Some("Use pnpm."), Some("devbox")));
        let plain = Submitted::of(&Draft { new_work: "ask".into(), ..Default::default() }, "Scout");
        assert_eq!((plain.new_work, plain.instructions, plain.host), (None, None, None));
    }

    #[test]
    fn the_created_bot_is_the_newest_of_its_name() {
        let bots = [named("Scout", 1), named("Other", 5), named("scout", 3)];
        assert_eq!(created(&bots, "Scout").map(|b| b.id.as_str()), Some("bot_3"));
        assert!(created(&bots, "Nova").is_none());
    }

    #[test]
    fn turning_an_automation_into_a_bot_names_it() {
        let from = FromAutomation { id: "auto_1".into(), name: "Triage new GitHub issues".into(), webhook: true };
        let sent = turn_request(&Draft::default(), " Issue Triage ", &from, &[]).unwrap();
        assert_eq!((sent.name.as_str(), sent.automation_id.as_deref()), ("Issue Triage", Some("auto_1")));
        assert!(turn_request(&Draft::default(), "", &from, &[]).is_err());
    }

    #[test]
    fn shuffle_reaches_every_accessory_and_body() {
        let looks: Vec<Look> = (0..84).map(shuffled).collect();
        assert!(Acc::ALL.iter().all(|a| looks.iter().any(|l| l.acc == *a)));
        assert!(Body::ALL.iter().all(|b| looks.iter().any(|l| l.body == *b)));
    }
}
