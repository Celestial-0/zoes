use crate::bots::soul::settings::{Choice, Harness};

/// How a bot's new work starts, as (wire, label, what it means).
pub(crate) const NEW_WORK: [(&str, &str, &str); 2] = [
    ("now", "Starts right away", "Work it\u{2019}s handed begins at once. Merging still waits for you."),
    ("ask", "Asks before starting", "Waits for your OK first."),
];

pub(crate) fn new_work_label(wire: &str) -> &'static str {
    NEW_WORK.iter().find(|(w, ..)| *w == wire).map_or(NEW_WORK[1].1, |(_, l, _)| l)
}

/// What a bot may be set to: the computers, this computer's projects (pocketd takes no other, wherever the bot runs), and
/// the harnesses.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Choices {
    pub(crate) computers: Vec<Choice>,
    pub(crate) projects: Vec<String>,
    pub(crate) harnesses: Vec<Harness>,
    pub(crate) remote: std::collections::HashMap<String, Vec<Harness>>,
}

impl Choices {
    pub(crate) fn available(&self, computer: &str) -> &[Harness] {
        if computer.is_empty() {
            return &self.harnesses;
        }
        if !self.computers.iter().any(|c| c.computer.id == computer && c.state == Some("Online")) {
            return &[];
        }
        self.remote.get(computer).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn default_harness(&self) -> Option<String> {
        self.harnesses.iter().filter(|h| h.pickable()).min_by_key(|h| h.id != "claude").map(|h| h.id.to_string())
    }
}

/// The last part of a project's path, as the sidebar names it.
pub(crate) fn project_name(path: &str) -> String {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path).to_string()
}

/// "zoes", "zoes +2", or "None".
pub(crate) fn projects_value(chosen: &[String]) -> String {
    match chosen {
        [] => "None".into(),
        [one] => project_name(one),
        [first, rest @ ..] => format!("{} +{}", project_name(first), rest.len()),
    }
}

/// `list` with `item` taken out if it was in, else added at the end.
pub(crate) fn toggled(list: &[String], item: &str) -> Vec<String> {
    if list.iter().any(|i| i == item) { list.iter().filter(|i| *i != item).cloned().collect() } else { [list, &[item.to_string()]].concat() }
}

/// The folders typed as "apps/web/**, packages/ui/**": split on commas and line breaks, blanks dropped.
pub(crate) fn folders(text: &str) -> Vec<String> {
    text.split([',', '\n']).map(str::trim).filter(|f| !f.is_empty()).map(String::from).collect()
}

/// pocketd's `noJob`: the first paragraph of a soul with no job, which pocketd reads back as none.
const NO_JOB: &str = "What I do isn't written yet: I ask my owner in our first chat and write it here.";

/// SOUL.md's first paragraph joined onto one line, and what follows it, as pocketd's `splitJob` reads them: a soul that
/// opens with a heading has no job.
pub(crate) fn split_job(soul: &str) -> (String, String) {
    let soul = soul.replace("\r\n", "\n");
    let soul = soul.trim_start_matches('\n');
    if soul.starts_with('#') {
        return (String::new(), soul.to_string());
    }
    let mut para_end = soul.len();
    let mut rest_start = soul.len();
    let mut at = 0;
    for line in soul.split_inclusive('\n') {
        if at > 0 && line.trim().is_empty() {
            para_end = at - 1;
            rest_start = at + line.len();
            break;
        }
        at += line.len();
    }
    let job = soul[..para_end.min(soul.len())].split_whitespace().collect::<Vec<_>>().join(" ");
    let rest = soul.get(rest_start..).unwrap_or("").trim_start_matches('\n');
    (job, rest.to_string())
}

/// SOUL.md with `job` as its first paragraph and `instructions` as all that follows.
pub(crate) fn soul_of(job: &str, instructions: &str) -> String {
    let job = job.split_whitespace().collect::<Vec<_>>().join(" ");
    let job = if job.is_empty() { NO_JOB } else { &job };
    match instructions.trim() {
        "" => format!("{job}\n"),
        instructions => format!("{job}\n\n{instructions}\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefer_installed_claude_then_any_installed_bot_harness() {
        let h = |id, installed| Harness { id, runs_bots: true, installed, ..Default::default() };
        let of = |harnesses| Choices { harnesses, ..Default::default() };
        assert_eq!(of(vec![h("claude", false), h("codex", true)]).default_harness().as_deref(), Some("codex"));
        assert_eq!(of(vec![h("claude", true), h("codex", true)]).default_harness().as_deref(), Some("claude"));
        assert_eq!(of(vec![h("codex", true), h("claude", false), h("pi", true)]).default_harness().as_deref(), Some("codex"));
        assert_eq!(of(vec![h("claude", false)]).default_harness(), None);
    }

    #[test]
    fn an_unreachable_host_never_uses_local_or_stale_permissions() {
        use crate::bots::soul::settings::Computer;
        let local = Harness { id: "claude", installed: true, runs_bots: true, ..Default::default() };
        let remote = Harness { ask_only: true, ..local.clone() };
        let mut choices = Choices {
            computers: vec![Choice { computer: Computer { id: "remote".into(), name: "Build".into() }, state: Some("Asleep") }],
            remote: [("remote".into(), vec![remote])].into(),
            harnesses: vec![local],
            ..Default::default()
        };
        assert!(choices.available("remote").is_empty());
        choices.computers[0].state = Some("Online");
        assert!(choices.available("remote")[0].ask_only);
        assert!(!choices.available("")[0].ask_only);
    }

    #[test]
    fn the_job_is_the_first_paragraph_on_one_line_and_a_heading_first_has_none() {
        assert_eq!(split_job("Finds pages\nthat fell.\n\n## How I work\n\nSlowly.\n"), ("Finds pages that fell.".into(), "## How I work\n\nSlowly.\n".into()));
        assert_eq!(split_job("# Soul\n\nText"), (String::new(), "# Soul\n\nText".into()));
        assert_eq!(split_job("Only a job"), ("Only a job".into(), String::new()));
        assert_eq!(split_job("\r\nJob\r\n  \r\nRest"), ("Job".into(), "Rest".into()));
    }

    #[test]
    fn a_soul_joins_its_job_and_instructions_and_reads_back_the_same() {
        let soul = soul_of("Keeps main green", "Never force-push.\n\n- Ask first.");
        assert_eq!(soul, "Keeps main green\n\nNever force-push.\n\n- Ask first.\n");
        assert_eq!(split_job(&soul), ("Keeps main green".into(), "Never force-push.\n\n- Ask first.\n".into()));
        assert_eq!(soul_of("Job", "  "), "Job\n");
        assert_eq!(split_job(&soul_of(" ", "Use pnpm.")), (NO_JOB.into(), "Use pnpm.\n".into()));
    }

    #[test]
    fn folders_split_on_commas_and_lines_and_drop_blanks() {
        assert_eq!(folders("apps/web/**, packages/ui/**,\n docs/** ,"), ["apps/web/**", "packages/ui/**", "docs/**"]);
        assert!(folders("  ").is_empty());
    }

    #[test]
    fn projects_read_as_the_first_and_how_many_more() {
        assert_eq!(projects_value(&[]), "None");
        assert_eq!(projects_value(&["/a/zoes".into()]), "zoes");
        assert_eq!(projects_value(&["/a/zoes/".into(), "/a/site".into(), "/b".into()]), "zoes +2");
        assert_eq!(toggled(&["a".into(), "b".into()], "a"), ["b"]);
        assert_eq!(toggled(&["a".into()], "b"), ["a", "b"]);
    }

    #[test]
    fn an_unknown_new_work_reads_as_asking_first() {
        assert_eq!(new_work_label("now"), "Starts right away");
        assert_eq!(new_work_label(""), "Asks before starting");
    }
}
