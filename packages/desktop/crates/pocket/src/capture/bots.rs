use super::Step;
use crate::automations::Menu;
use crate::board::logic::{FiledBy, FilterCat};
use crate::bots::tab::Tab;
use crate::bots::tasks::logic::Section;
use crate::bots::wakes::Wake;
use crate::bots::wakes::form::Kind;
use crate::desktop::Desktop;
use crate::desktop::chrome::Overlay;
use agents::bots::tasks::{BotTasks, TaskComment, TaskCounts, TaskDetail, TaskEvent, TaskGroup, TaskRow, TaskState};
use agents::delegations::{Delegation, WorkStep};
use gpui_kit::{point, px};
use serde_json::json;

pub(super) const STEPS: &[(&str, Step)] = &[
    ("botlist", |d, window, cx| d.open_bots(window, cx)),
    ("botlist-captain", |d, window, cx| d.open_bot("bot_captain", window, cx)),
    ("botlist-paused", |d, window, cx| d.open_bot("bot_seo", window, cx)),
    ("botlist-starting", |d, window, cx| d.open_bot("bot_dev", window, cx)),
    ("botlist-planner", |d, window, cx| d.open_bot("bot_planner", window, cx)),
    ("botlist-qa", |d, window, cx| d.open_bot("bot_qa", window, cx)),
    ("botproto-zoe", |d, window, cx| d.open_bot("bot_zoe", window, cx)),
    ("botproto-scout", |d, window, cx| d.open_bot("bot_scout", window, cx)),
    ("botproto-specs", |d, window, cx| d.open_bot("bot_specs", window, cx)),
    ("botproto-patch", |d, window, cx| d.open_bot("bot_patch", window, cx)),
    ("botproto-sprout", |d, window, cx| d.open_bot("bot_sprout", window, cx)),
    ("botproto-quill", |d, window, cx| d.open_bot("bot_quill", window, cx)),
    ("botproto-task-overview", |d, _, cx| seed_tasks(d, Section::Overview, cx)),
    ("botproto-task-activity", |d, _, cx| seed_tasks(d, Section::Activity, cx)),
    ("botproto-task-comments", |d, _, cx| seed_tasks(d, Section::Comments, cx)),
    ("botproto-timeout", |d, _, cx| {
        d.bot_screens.capture_list_timeout();
        cx.notify();
    }),
    ("botproto-dismiss", |d, window, cx| d.close_overlay(window, cx)),
    ("botproto-seps", |d, _, cx| d.bot_screens.chat.capture_row("earlier", cx)),
    ("botproto-bubbles", |d, _, cx| d.bot_screens.chat.capture_row("r1", cx)),
    ("botproto-quote", |d, _, cx| d.bot_screens.chat.capture_row("q1", cx)),
    ("botproto-handoff", |d, _, cx| d.bot_screens.chat.capture_row("q5", cx)),
    ("botproto-questions", |d, _, cx| d.bot_screens.chat.capture_row("a5", cx)),
    ("botproto-workers", |d, _, cx| d.bot_screens.chat.capture_row("w1", cx)),
    ("botproto-proof", |d, _, cx| d.bot_screens.chat.capture_row("w4-0", cx)),
    ("botproto-merge", |d, window, cx| d.open(Overlay::MergeBotPr("p6done".into()), window, cx)),
    ("botproto-search", |d, window, cx| {
        d.open(Overlay::BotSearch, window, cx);
        d.bot_screens.search.update(cx, |s, cx| s.set_value("regen", window, cx));
    }),
    ("botproto-threads", |d, _, cx| {
        d.bot_screens.threads.menu = true;
        cx.notify();
    }),
    ("botproto-beside", |d, _, cx| d.show_threads(crate::bot_chat::threads::View::Thread { task: "p6w2".into(), beside: true }, cx)),
    ("botproto-inbox", |d, window, cx| d.open(Overlay::AllThreads, window, cx)),
    ("botproto-new-thread", |d, w, cx| d.open(Overlay::NewThread, w, cx)),
    ("botproto-schedules", |d, w, cx| d.open_panel_editor(false, w, cx)),
    ("botproto-notes", |d, w, cx| d.open_panel_editor(true, w, cx)),
    ("botproto-activity", |d, w, cx| d.open(Overlay::BotActivity, w, cx)),
    ("botproto-workerlog", |d, window, cx| d.open_worker_log("p6w3", window, cx)),
    ("botproto-branch", |d, window, cx| d.open_worker_log("p6branch", window, cx)),
    ("botproto-pr", |d, window, cx| d.open_worker_log("p6done", window, cx)),
    ("botproto-edit", |d, window, cx| d.open_bot_settings(window, cx)),
    ("botproto-dialogs", |d, _, cx| d.tell("Saved to Zoe’s settings", cx)),
    ("botproto-answered", |d, _, cx| d.bot_screens.chat.capture_row("a1", cx)),
    ("botproto-library", |d, _, cx| {
        d.bot_screens.chat.library = true;
        cx.notify();
    }),
    // The owner is replying to Specs' list of what it flagged.
    ("botproto-interact", |d, window, cx| {
        d.bot_set_reply(crate::bot_chat::Reply { id: "p3".into(), who: "Specs".into(), text: "What I flagged on #709".into() }, window, cx);
    }),
    ("botproto-msg-menu", |d, _, cx| {
        d.bot_screens.chat.menu = Some(crate::bot_chat::Menu::Message { id: "p3".into(), at: point(px(900.), px(400.)) });
        cx.notify();
    }),
    ("botproto-mention", |d, window, cx| {
        d.bot_screens.chat.input.update(cx, |s, cx| s.set_value("Ask @", window, cx));
        cx.notify();
    }),
    ("botproto-plus", |d, _, cx| {
        d.bot_screens.chat.menu = Some(crate::bot_chat::Menu::Plus { at: point(px(560.), px(860.)) });
        cx.notify();
    }),
    ("botlist-menu", |d, _, cx| {
        d.bot_screens.menu = Some(crate::bots::RunMenu::Agents);
        cx.notify();
    }),
    ("botlist-panel-off", |d, _, cx| {
        d.bot_screens.panel = Some(false);
        cx.notify();
    }),
    ("botlist-automations-tab", |d, _, cx| d.change_tab(Tab::Automations, cx)),
    ("botlist-connectors", |d, _, cx| d.change_tab(Tab::Connectors, cx)),
    ("botlist-memory", |d, _, cx| d.change_tab(Tab::Memory, cx)),
    ("botlist-abilities", |d, _, cx| d.change_tab(Tab::Abilities, cx)),
    ("botlist-settings", |d, _, cx| d.change_tab(Tab::Settings, cx)),
    ("botlist-memory-history", |d, _, cx| {
        d.bot_screens.memory.update(cx, |m, cx| {
            m.history = true;
            cx.notify();
        })
    }),
    ("botlist-wake-new", |d, window, cx| d.open_wake_editor("bot_captain", None, window, cx)),
    ("botlist-wake-edit", |d, window, cx| d.open_wake_editor("bot_captain", Some(Wake::Automation("au7".into())), window, cx)),
    ("botlist-wake-webhook", |d, window, cx| d.open_wake_editor("bot_captain", Some(Wake::Automation("au5".into())), window, cx)),
    ("botlist-wake-zone-open", |d, _, cx| d.bot_screens.wake_editor.update(cx, |e, cx| e.capture_open(true, cx))),
    ("botlist-wake-webhook-tab", |d, _, cx| d.bot_screens.wake_editor.update(cx, |e, cx| e.capture_tab(Kind::Webhook, cx))),
    ("botlist-wake-bot-tab", |d, _, cx| d.bot_screens.wake_editor.update(cx, |e, cx| e.capture_tab(Kind::Bot, cx))),
    ("botlist-wake-bot-sender-open", |d, _, cx| d.bot_screens.wake_editor.update(cx, |e, cx| e.capture_open(false, cx))),
    ("botlist-wake-bot-filled", |d, window, cx| d.bot_screens.wake_editor.update(cx, |e, cx| e.capture_rule(window, cx))),
    ("botlist-wake-bot-edit", |d, window, cx| d.open_wake_editor("bot_captain", Some(Wake::Bot("bot_dev".into())), window, cx)),
    ("botlist-wake-ticket", |d, window, cx| d.open_wake_editor("bot_captain", Some(Wake::Ticket), window, cx)),
    ("botlist-automations", |d, window, cx| d.open_automations(window, cx)),
    ("botlist-automation-menu", |d, window, cx| d.automations.update(cx, |a, cx| a.set_menu(Some(Menu::More(0)), window, cx))),
    ("botlist-turn-into-bot", |d, window, cx| d.open_turn_into_bot("au5", window, cx)),
    ("botlist-new", |d, window, cx| d.open(Overlay::NewBot, window, cx)),
    ("botlist-new-in-folder", |d, window, cx| d.open_new_bot_in(Some("team-android".into()), window, cx)),
    ("botlist-edit-look", |d, window, cx| d.open_edit_look("bot_captain", window, cx)),
    ("board-filed-by-menu", |d, _, cx| {
        d.board.update(cx, |b, _| b.toggle_menu(crate::board::Menu::FilterIn(FilterCat::Filer), None));
        cx.notify();
    }),
    ("board-filed-by", |d, _, cx| {
        d.board.update(cx, |b, _| b.filters.filer.toggle(FiledBy::AnyBot));
        d.board_changed(cx);
        cx.notify();
    }),
    ("board-ticket-bot", |d, window, cx| d.edit_ticket("t3", window, cx)),
    ("board-card-menu-todo", |d, _, cx| {
        d.board.update(cx, |b, _| b.toggle_menu(crate::board::Menu::Card { id: "t1".into(), at: point(px(700.), px(300.)), sub: None }, None));
        cx.notify();
    }),
    ("board-ask-bot", |d, _, cx| {
        d.board.update(cx, |b, _| b.toggle_menu(crate::board::Menu::AskBot { id: "t1".into(), at: point(px(700.), px(300.)) }, None));
        cx.notify();
    }),
    ("botlist-host-send", |d, _, cx| {
        if let Some(home) = d.shown_bot().map(|b| b.home_agent_id) {
            d.chat_command(&home, chat::Command::Send("Hold this for devbox".into()), cx);
        }
    }),
    ("botlist-computers", |d, _, cx| d.bot_screens.soul.update(cx, |s, cx| s.capture_computers(cx))),
    ("botlist-delete", |d, window, cx| {
        if let Some(bot) = d.shown_bot() {
            d.ask_delete_bot(&bot.id, window, cx);
        }
    }),
];

/// One of the prototype's tasks for Zoe: its title, branch, group, minutes since it last moved, brief, checklist, what
/// each finished step left (text, file, result), the line it is on, the question it asks with its choices, and the
/// owner's note.
struct Sample {
    title: &'static str,
    branch: &'static str,
    group: TaskGroup,
    age: i64,
    summary: &'static str,
    steps: &'static [&'static str],
    history: &'static [(&'static str, &'static str, &'static str)],
    progress: &'static str,
    question: &'static str,
    context: &'static str,
    choices: &'static [&'static str],
    note: &'static str,
}

const NONE: Sample = Sample {
    title: "",
    branch: "",
    group: TaskGroup::Working,
    age: 0,
    summary: "",
    steps: &[],
    history: &[],
    progress: "",
    question: "",
    context: "",
    choices: &[],
    note: "",
};

/// The nine tasks of `.ui-review/prototypes/zoes-bot/tasks/data.js`.
const SAMPLES: [Sample; 9] = [
    Sample {
        title: "Add Google sign-in",
        branch: "feat/google-auth",
        group: TaskGroup::Needs,
        age: 2,
        summary: "Add Google as a sign-in option alongside email. Link existing accounts by verified email so people keep their workspaces.",
        steps: &["Connect the Google OAuth provider", "Match verified email addresses", "Choose who can sign in", "Apply the policy and run sign-in tests"],
        history: &[
            ("Registered the Google callback and added a Google button beside email sign-in.", "auth/providers/google.ts", "Callback verified"),
            ("Linked existing accounts only when Google verified the email. Unverified addresses stay separate.", "auth/link-account.ts", "6 tests passed"),
        ],
        progress: "Checking the selected access policy against team and external accounts on staging.",
        question: "Who should be able to sign in?",
        context: "The staging app accepts any Google account. I can limit access to the team while we test.",
        choices: &["Only @zoes.app", "Any Google account"],
        note: "Keep email sign-in available for existing users.",
    },
    Sample {
        title: "Migrate project settings",
        branch: "feat/settings-sync",
        group: TaskGroup::Needs,
        age: 8,
        summary: "Sync shortcuts and notification settings between the desktop app and the web.",
        steps: &["Compare local and synced settings", "Resolve conflicting shortcuts", "Verify the migration on a fresh install"],
        history: &[("Notification preferences match. Search, Quick Open and New Task have different shortcuts on this Mac.", "settings/shortcuts.json", "")],
        progress: "Importing the selected shortcuts into a clean profile and checking each binding.",
        question: "Which shortcuts should I keep?",
        context: "Three local shortcuts differ from the cloud copy. The local set was edited more recently.",
        choices: &["Keep local", "Use cloud copy"],
        note: "Leave appearance settings on each device.",
    },
    Sample {
        title: "Fix duplicate notifications",
        branch: "fix/duplicate-alerts",
        age: 1,
        summary: "Prevent the same alert from appearing twice when a laptop reconnects after sleep.",
        steps: &["Reproduce the reconnect issue", "Discard repeated event IDs", "Run reconnect tests", "Check alerts on a second device"],
        history: &[
            ("Both windows replayed the same alert when the laptop woke from sleep.", "", ""),
            ("Added a shared record of recently delivered event IDs across windows.", "notifications/delivery.ts", ""),
        ],
        progress: "Replaying the same event after reconnecting both windows. Only one alert should appear.",
        note: "Test with two windows open.",
        ..NONE
    },
    Sample {
        title: "Speed up project search",
        branch: "perf/search",
        age: 4,
        summary: "Keep search responsive in large workspaces by updating the index only for changed files.",
        steps: &["Measure search latency", "Update the file index", "Compare timings on 10,000 files"],
        history: &[("A cold search took 1.8 seconds across 10,000 files. Editing one file triggered a full rebuild.", "", "")],
        progress: "Reusing unchanged entries and indexing only files modified since the previous search.",
        note: "Include cold starts in the benchmark.",
        ..NONE
    },
    Sample {
        title: "Review the desktop update",
        branch: "review/updater",
        age: 6,
        summary: "Check the update flow for interrupted downloads and restarts with unsaved drafts.",
        steps: &["Inspect the release manifest", "Simulate interrupted downloads", "Check draft recovery"],
        history: &[("Compared the release hashes with the signed desktop builds.", "latest.json", "All hashes match")],
        progress: "Disconnecting halfway through an update to check whether the download resumes safely.",
        note: "Check offline users closely.",
        ..NONE
    },
    Sample {
        title: "Test keyboard navigation",
        branch: "qa/keyboard",
        group: TaskGroup::Todo,
        age: 14,
        summary: "Walk through setup without a mouse and report any controls that cannot be reached.",
        steps: &["Check tab order", "Verify focus after closing dialogs", "Summarize issues"],
        note: "Start with the new project dialog.",
        ..NONE
    },
    Sample {
        title: "Draft release notes",
        branch: "docs/release",
        group: TaskGroup::Todo,
        age: 18,
        summary: "Prepare the public changelog for the next desktop release using merged changes.",
        steps: &["Collect merged changes", "Write user-facing highlights", "Check links"],
        note: "Lead with the new account switcher.",
        ..NONE
    },
    Sample {
        title: "Restore unsent drafts",
        branch: "fix/draft-recovery",
        group: TaskGroup::Done,
        age: 32,
        summary: "Drafts now survive a restart. All 12 recovery tests passed, including switching accounts before quitting.",
        steps: &["Save drafts per account", "Restore the last draft", "Pass all 12 recovery tests"],
        history: &[
            ("Keyed drafts by account and conversation to keep workspaces separate.", "drafts/store.ts", ""),
            ("Restored unsent text when reopening a conversation after a restart.", "drafts/restore.ts", ""),
            ("Covered restarts, account changes and reopening a draft in a second window.", "drafts/recovery.test.ts", "12 tests passed"),
        ],
        note: "Please cover account switching too.",
        ..NONE
    },
    Sample {
        title: "Update onboarding copy",
        branch: "docs/onboarding",
        group: TaskGroup::Done,
        age: 50,
        summary: "Shortened the setup guide to three steps and verified the labels against the desktop app.",
        steps: &["Review setup labels", "Simplify the guide", "Check both themes"],
        history: &[
            ("Found two outdated button names in the project setup guide.", "", ""),
            ("Combined the account and project instructions and updated both button names.", "docs/onboarding.md", ""),
            ("Checked labels and screenshots in light and dark mode.", "", "Both themes verified"),
        ],
        note: "Use the same labels as the app.",
        ..NONE
    },
];

/// Zoe's Tasks page with the prototype's nine tasks, on the first that needs the owner, showing `section`. Derives each
/// task's preview, activity and comments the way `data.js` does.
fn seed_tasks(d: &mut Desktop, section: Section, cx: &mut gpui_kit::Context<Desktop>) {
    let now = crate::util::now_ms();
    let at = |minutes: i64| now - minutes * 60_000;
    let mut b = BotTasks { listed: true, ..Default::default() };
    let mut counts = TaskCounts::default();
    for (i, t) in SAMPLES.iter().enumerate() {
        let id = format!("zoe-{i}");
        let child = if t.group == TaskGroup::Todo { String::new() } else { format!("zoe-task-{i}") };
        let completed = t.history.len();
        let queued = t.group == TaskGroup::Todo;
        let update = if queued {
            "Starts when a worker is free"
        } else if t.question.is_empty() {
            t.steps.get(completed).copied().unwrap_or(t.summary)
        } else {
            t.question
        };
        let minutes = t.age + 4 * (completed as i64 + 1);
        let event = |n: usize, time: i64, kind: &str, title: String, text: &str| TaskEvent {
            id: format!("{id}-e{n}"),
            time: at(time),
            kind: kind.into(),
            title,
            text: text.into(),
            ..Default::default()
        };
        let mut events = vec![event(0, minutes, "created", "Zoe created the task".into(), t.note)];
        events.push(if queued {
            event(1, minutes - 1, "queued", "Added to the queue".into(), t.summary)
        } else {
            event(1, minutes - 1, "started", format!("Claude started on {}", t.branch), &format!("First step: {}.", t.steps[0]))
        });
        for (n, (text, file, result)) in t.history.iter().enumerate() {
            let step = event(n + 2, minutes - 4 * (n as i64 + 1), "step", t.steps[n].into(), text);
            events.push(TaskEvent { file: (*file).into(), result: (*result).into(), ..step });
        }
        let (kind, title) = match t.group {
            TaskGroup::Done => ("done", "Task completed".to_string()),
            TaskGroup::Needs => ("question", update.to_string()),
            TaskGroup::Todo => ("queued", update.to_string()),
            _ => ("step", update.to_string()),
        };
        let last = if queued {
            format!("When a slot opens, Claude will start with \u{201c}{}\u{201d}.", t.steps[0])
        } else {
            [t.context, t.progress, t.summary].into_iter().find(|s| !s.is_empty()).unwrap_or_default().to_string()
        };
        let mut closing = event(events.len(), t.age, kind, title, &last);
        if t.group == TaskGroup::Needs {
            closing.request_id = format!("{id}-ask");
        }
        events.push(closing);
        events.reverse();
        let comment = |n: usize, time: i64, owner: bool, text: &str| TaskComment {
            id: format!("{id}-c{n}"),
            author_kind: if owner { "owner" } else { "bot" }.into(),
            author_id: if owner { String::new() } else { "bot_zoe".into() },
            text: text.into(),
            created_at: at(time),
        };
        let mut comments = vec![comment(0, minutes, true, t.note)];
        if !t.question.is_empty() {
            comments.push(comment(1, minutes - 1, false, t.context));
        }
        if !queued {
            comments.push(comment(2, t.age, false, update));
        }
        comments.reverse();
        let steps = (t.steps.iter().enumerate())
            .map(|(n, s)| WorkStep {
                text: (*s).into(),
                state: if n < completed {
                    "done"
                } else if n == completed && !queued {
                    "cur"
                } else {
                    "todo"
                }
                .into(),
            })
            .collect();
        let delegation = Delegation {
            task_id: id.clone(),
            parent_id: "zoe-home".into(),
            child_id: child.clone(),
            title: t.title.into(),
            agent: "claude".into(),
            status: match t.group {
                TaskGroup::Todo => "queued",
                TaskGroup::Done => "completed",
                _ => "working",
            }
            .into(),
            question: t.question.into(),
            created_at: at(minutes),
            settled_at: if t.group == TaskGroup::Done { at(t.age) } else { 0 },
            branch: t.branch.into(),
            queued_for: if queued { "slot".into() } else { String::new() },
            ..Default::default()
        };
        if !t.question.is_empty() {
            let request = format!("{id}-ask");
            let options: Vec<_> = t.choices.iter().map(|c| json!({ "label": c, "description": "" })).collect();
            d.agents.pending.retain(|p| p.request_id != request);
            d.agents.pending.push(agents::Permission {
                request_id: request,
                agent_id: child,
                tool_name: "AskUserQuestion".into(),
                detail: agents::Detail {
                    kind: "other".into(),
                    input: json!({ "questions": [{ "question": t.question, "options": options }] }),
                    ..Default::default()
                },
                ..Default::default()
            });
        }
        let comment_count = comments.len() as u32;
        let detail = TaskDetail { delegation, brief: t.summary.into(), steps, comment_count };
        b.tasks.insert(id.clone(), TaskState { detail: Some(detail), events, comments, ..Default::default() });
        b.rows.push(TaskRow {
            task_id: id,
            title: t.title.into(),
            group: t.group,
            created_at: at(minutes),
            preview: if t.group == TaskGroup::Done { t.summary } else { update }.into(),
            updated_at: at(t.age),
            agent: "claude".into(),
            branch: t.branch.into(),
        });
        match t.group {
            TaskGroup::Needs => counts.needs += 1,
            TaskGroup::Working => counts.working += 1,
            TaskGroup::Todo => counts.todo += 1,
            TaskGroup::Done => counts.done += 1,
            TaskGroup::Failed => counts.failed += 1,
            TaskGroup::Stopped => counts.stopped += 1,
        }
    }
    b.counts = Some(counts);
    d.agents.tasks.bots.insert("bot_zoe".into(), b);
    d.capture_tasks("bot_zoe", "zoe-0", section, cx);
}
