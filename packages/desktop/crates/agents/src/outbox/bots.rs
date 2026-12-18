//! The bots.v2 verbs: making, changing, opening and deleting bots, their files and skills, and the drafts bots
//! proposed. Each returns the request id pocketd's reply carries.

use super::Outbox;
use crate::bots::tasks::{self, TaskGroup};
use crate::bots::{BotPatch, FactChange, NewBot};
use crate::ids::bot_request_id;
use serde_json::{Value, json};

/// How many items a `bot.timeline` page asks for.
const PAGE: u32 = 200;
/// The most of a file one `bot.attachment.put` carries, as pocketd's `AttachChunk`.
const ATTACH_CHUNK: usize = 512 << 10;

impl Outbox {
    /// Sends `m` of type `kind` under a new bot request id, which it returns.
    fn bot_verb(&self, kind: &str, mut m: Value) -> String {
        let id = bot_request_id();
        m["type"] = json!(kind);
        m["id"] = json!(id);
        self.send(m);
        id
    }

    pub fn bot_create(&self, new: &NewBot) -> String {
        self.bot_verb("bot.create", json!(new))
    }

    pub fn bot_update(&self, bot_id: &str, patch: &BotPatch) -> String {
        self.bot_verb("bot.update", json!({"botId": bot_id, "patch": patch}))
    }

    /// pocketd moves the bot's folder to the Trash; its chats stay as ordinary sessions.
    pub fn bot_delete(&self, bot_id: &str) -> String {
        self.bot_verb("bot.delete", json!({"botId": bot_id}))
    }

    /// Makes a folder holding `members`; pocketd takes each out of the folder it was in.
    pub fn group_create(&self, name: &str, members: &[String]) -> String {
        self.bot_verb("group.create", json!({"name": name, "members": members, "githubIdentity": "app"}))
    }

    pub fn group_rename(&self, group_id: &str, name: &str) -> String {
        self.bot_verb("group.update", json!({"groupId": group_id, "patch": {"name": name}}))
    }

    /// Deletes the folder; its bots stay, in no folder.
    pub fn group_delete(&self, group_id: &str) -> String {
        self.bot_verb("group.delete", json!({"groupId": group_id}))
    }

    /// Moves the bot into folder `group_id`, or out of every folder for `None`.
    pub fn group_move(&self, bot_id: &str, group_id: Option<&str>) -> String {
        match group_id {
            Some(g) => self.bot_verb("group.move", json!({"botId": bot_id, "groupId": g})),
            None => self.bot_verb("group.move", json!({"botId": bot_id})),
        }
    }

    /// Starts the bot's home chat if it has none running.
    pub fn bot_open(&self, bot_id: &str) -> String {
        self.bot_verb("bot.open", json!({"botId": bot_id}))
    }

    pub fn bot_thread(&self, bot: &str, home: &str, task: &str, title: &str, text: &str, project: &str) -> String {
        self.bot_verb("bot.thread", json!({"botId":bot, "agentId":home,"taskId":task,"title":title,"text":text,"project":project}))
    }

    /// Runs the bot's failed kickoff again, in a new Home chat.
    pub fn bot_kickoff_retry(&self, bot_id: &str) -> String {
        self.bot_verb("bot.kickoff.retry", json!({"botId": bot_id}))
    }

    pub fn bot_file_read(&self, bot_id: &str, path: &str) -> String {
        self.bot_verb("bot.file.read", json!({"botId": bot_id, "path": path}))
    }

    /// Writes the file only if it is still at `base_revision`; else pocketd refuses with `stale_file`.
    pub fn bot_file_write(&self, bot_id: &str, path: &str, content: &str, base_revision: &str) -> String {
        self.bot_verb("bot.file.write", json!({"botId": bot_id, "path": path, "content": content, "baseRevision": base_revision}))
    }

    pub fn bot_skill_approve(&self, bot_id: &str, name: &str, sha: &str) -> String {
        self.bot_verb("bot.skill.approve", json!({"botId": bot_id, "name": name, "sha": sha}))
    }

    pub fn bot_skill_reject(&self, bot_id: &str, name: &str) -> String {
        self.bot_verb("bot.skill.reject", json!({"botId": bot_id, "name": name}))
    }

    /// Accepts the draft, with the owner's `edits` (a whole `{bot}` or `{skill}` body) when given; null or
    /// `{}` accepts it as it stands.
    pub fn draft_accept(&self, draft_id: &str, edits: Value) -> String {
        let mut m = json!({"draftId": draft_id});
        if edits.as_object().is_some_and(|e| !e.is_empty()) {
            m["edits"] = edits;
        }
        self.bot_verb("draft.accept", m)
    }

    pub fn draft_dismiss(&self, draft_id: &str) -> String {
        self.bot_verb("draft.dismiss", json!({"draftId": draft_id}))
    }

    /// Asks for the bot's memory; pocketd sends it again on each change.
    pub fn bot_memory(&self, bot_id: &str) -> String {
        self.bot_verb("bot.memory", json!({"botId": bot_id}))
    }

    pub fn bot_notes(&self, bot: &str, previous: &[String], notes: &[&str]) -> String {
        self.bot_verb("bot.memory.set", json!({"botId":bot,"previousNotes":previous,"notes":notes}))
    }

    pub fn bot_schedule(&self, draft: crate::automations::AutomationDraft) -> String {
        self.bot_verb("automation.save", json!({"automation":draft}))
    }

    pub fn bot_memory_set(&self, bot_id: &str, fact_id: &str, change: &FactChange) -> String {
        let mut m = json!({"botId": bot_id, "factId": fact_id});
        match change {
            FactChange::Keep => m["state"] = json!("kept"),
            FactChange::Archive => m["state"] = json!("archived"),
            FactChange::Text(text) => m["text"] = json!(text),
            FactChange::Project(project) => m["project"] = json!(project),
            FactChange::Forget => m["forget"] = json!(true),
        }
        self.bot_verb("bot.memory.set", m)
    }

    /// Asks pocketd to draft a lesson the owner may remember, as `suggest_memory` does from a chat.
    pub fn bot_memory_suggest(&self, bot_id: &str, text: &str, quote: &str, project: &str) -> String {
        let mut m = json!({"botId": bot_id, "text": text, "quote": quote});
        if !project.is_empty() {
            m["project"] = json!(project);
        }
        self.bot_verb("bot.memory.suggest", m)
    }

    pub fn bot_memory_undo(&self, bot_id: &str, entry_id: &str) -> String {
        self.bot_verb("bot.memory.undo", json!({"botId": bot_id, "entryId": entry_id}))
    }

    /// Asks for the bot's activity; pocketd sends it again on each change.
    pub fn bot_activity(&self, bot_id: &str) -> String {
        self.bot_verb("bot.activity", json!({"botId": bot_id}))
    }

    pub fn bot_suggestion_dismiss(&self, bot_id: &str, suggestion: &str) -> String {
        self.bot_verb("bot.suggestion.dismiss", json!({"botId": bot_id, "suggestionId": suggestion}))
    }

    /// Asks for a page of the bot's chat across its home chats: the newest, or what comes before item `seq` of home chat
    /// `agent`.
    pub fn bot_timeline(&self, bot_id: &str, before: Option<(&str, i64)>) -> String {
        let mut m = json!({"botId": bot_id, "limit": PAGE});
        if let Some((agent, seq)) = before {
            m["agentId"] = json!(agent);
            m["beforeSeq"] = json!(seq);
        }
        self.bot_verb("bot.timeline", m)
    }

    /// Moves the owner's read mark of the bot's chat up to item `seq` of home chat `agent`.
    pub fn bot_read(&self, bot_id: &str, agent: &str, seq: i64) -> String {
        self.bot_verb("bot.read", json!({"botId": bot_id, "agentId": agent, "seq": seq}))
    }

    /// Moves the owner's read mark back to just before the bot's latest message.
    pub fn bot_unread(&self, bot_id: &str) -> String {
        // pocketd finds the latest message itself, but still checks agentId and seq are there.
        self.bot_verb("bot.read", json!({"botId": bot_id, "agentId": "latest", "seq": 1, "unread": true}))
    }

    /// Stops the bot's turn and workers, and cancels its queued workers.
    pub fn bot_stop(&self, bot_id: &str) -> String {
        self.bot_verb("bot.stop", json!({"botId": bot_id}))
    }

    /// Stops every bot's turns and workers, and cancels their queued workers.
    pub fn bots_stop(&self) -> String {
        self.bot_verb("bots.stop", json!({}))
    }

    /// Gives the bot MCP server `name` with `config`; `secrets` fill its `{{secret:KEY}}` slots and stay on pocketd.
    pub fn bot_connector_set(&self, bot_id: &str, name: &str, config: &Value, secrets: &Value) -> String {
        self.bot_verb("bot.connector.set", json!({"botId": bot_id, "name": name, "config": config, "secrets": secrets}))
    }

    pub fn bot_connector_delete(&self, bot_id: &str, name: &str) -> String {
        self.bot_verb("bot.connector.delete", json!({"botId": bot_id, "name": name}))
    }

    /// Asks for a file the bot sent.
    pub fn bot_attachment(&self, bot_id: &str, file_id: &str) -> String {
        self.bot_verb("bot.attachment", json!({"botId": bot_id, "fileId": file_id}))
    }

    /// Adds the owner's `emoji` to item `item` of home chat `agent`, or takes it off; pocketd answers with `bot.marks`.
    pub fn bot_react(&self, bot_id: &str, agent: &str, item: &str, emoji: &str) -> String {
        self.bot_verb("bot.react", json!({"botId": bot_id, "agentId": agent, "itemId": item, "emoji": emoji}))
    }

    /// Sends file `name` for the owner's next message to the bot, under `file_id`, in chunks pocketd puts back together;
    /// returns the last chunk's request id, which `bot.attachment.done` answers.
    pub fn bot_attachment_put(&self, bot_id: &str, file_id: &str, name: &str, data: &[u8]) -> String {
        use base64::Engine as _;
        let mut chunks = data.chunks(ATTACH_CHUNK).peekable();
        let mut index = 0;
        loop {
            let chunk = chunks.next().unwrap_or_default();
            let last = chunks.peek().is_none();
            let data = base64::engine::general_purpose::STANDARD.encode(chunk);
            let id = self.bot_verb("bot.attachment.put", json!({"botId": bot_id, "fileId": file_id, "name": name, "index": index, "data": data, "last": last}));
            if last {
                return id;
            }
            index += 1;
        }
    }

    /// A new id for a file the owner attaches, as `bot.attachment.put` takes it.
    pub fn bot_file_id() -> String {
        crate::ids::bot_file_id()
    }

    /// Stops one of the bot's workers, or withdraws a hand-off, by its task id.
    pub fn bot_worker_stop(&self, bot_id: &str, task_id: &str) -> String {
        self.bot_verb("bot.worker.stop", json!({"botId": bot_id, "taskId": task_id}))
    }

    /// Asks for a page of the bot's Library: `filter` is all, images, links or files, `order` newest or oldest, and
    /// `after` the id of the last entry of the page before.
    pub fn bot_library(&self, bot_id: &str, filter: &str, query: &str, order: &str, after: Option<i64>) -> String {
        let mut m = json!({"botId": bot_id, "filter": filter, "order": order});
        if !query.is_empty() {
            m["query"] = json!(query);
        }
        if let Some(after) = after {
            m["before"] = json!(after);
        }
        self.bot_verb("bot.library", m)
    }

    /// Closes a goal of the bot, whether or not its criteria hold.
    pub fn bot_goal_close(&self, bot_id: &str, goal_id: &str) -> String {
        self.bot_verb("bot.goal.close", json!({"botId": bot_id, "goalId": goal_id}))
    }

    /// Asks what to check before merging the PR of the bot's worker `task_id`; pocketd answers with `bot.proof`.
    pub fn bot_proof(&self, bot_id: &str, task_id: &str) -> String {
        self.bot_verb("bot.proof", json!({"botId": bot_id, "taskId": task_id}))
    }

    /// Squash-merges PR `number` from worktree `tree`, as a bot's merge check found it; pocketd acks or refuses it.
    pub fn bot_merge(&self, tree: &str, number: u32) -> String {
        self.bot_verb("gh.pr.merge", json!({"tree": tree, "number": number, "method": "squash"}))
    }

    pub fn merge_review(&self, p: &crate::bots::Proof, number: u32) -> String {
        self.bot_verb("gh.pr.merge", json!({"botId":p.bot_id,"taskId":p.task_id,"tree":p.tree,"number":number,"method":"squash","revision":p.revision}))
    }

    /// Hands a To do or Queued ticket to the bot: it reads the ticket in its home chat, adds what it knows and starts it.
    pub fn bot_ticket_hand(&self, bot_id: &str, ticket_id: &str) -> String {
        self.bot_verb("bot.ticket.hand", json!({"botId": bot_id, "ticketId": ticket_id}))
    }

    /// Asks for a page of the bot's tasks in `group` (all for none) after `cursor`, or with `count_only` just how many
    /// each group holds. Either way pocketd tells this client of the bot's changes until it asks of another bot.
    pub fn bot_tasks_list(&self, bot_id: &str, group: Option<TaskGroup>, cursor: Option<&str>, count_only: bool) -> String {
        let mut m = json!({"botId": bot_id});
        if count_only {
            m["countOnly"] = json!(true);
        } else {
            m["limit"] = json!(tasks::PAGE);
        }
        if let Some(g) = group {
            m["group"] = json!(g.wire());
        }
        if let Some(c) = cursor {
            m["cursor"] = json!(c);
        }
        self.bot_verb("bot.tasks.list", m)
    }

    pub fn bot_tasks_unwatch(&self, bot_id: &str) -> String {
        self.bot_verb("bot.tasks.list", json!({"botId": bot_id, "unwatch": true}))
    }

    pub fn bot_task_detail(&self, bot_id: &str, task_id: &str) -> String {
        self.bot_verb("bot.task.detail", json!({"botId": bot_id, "taskId": task_id}))
    }

    /// Asks for the newest page of the task's activity, or the one before `cursor`.
    pub fn bot_task_activity(&self, bot_id: &str, task_id: &str, cursor: Option<&str>) -> String {
        self.task_page("bot.task.activity", bot_id, task_id, cursor)
    }

    /// Asks for the newest page of the task's comments, or the one before `cursor`.
    pub fn bot_task_comments(&self, bot_id: &str, task_id: &str, cursor: Option<&str>) -> String {
        self.task_page("bot.task.comments", bot_id, task_id, cursor)
    }

    /// Posts the owner's comment; sent again under the same `comment_id`, pocketd keeps the one it saved.
    pub fn bot_task_comment(&self, bot_id: &str, task_id: &str, comment_id: &str, text: &str) -> String {
        self.bot_verb("bot.task.comment", json!({"botId": bot_id, "taskId": task_id, "commentId": comment_id, "text": text}))
    }

    fn task_page(&self, kind: &str, bot_id: &str, task_id: &str, cursor: Option<&str>) -> String {
        let mut m = json!({"botId": bot_id, "taskId": task_id, "limit": tasks::PAGE});
        if let Some(c) = cursor {
            m["cursor"] = json!(c);
        }
        self.bot_verb(kind, m)
    }
}

#[cfg(test)]
mod tests {
    use crate::Outbox;
    use crate::bots::{BotPatch, FactChange, NewBot};
    use serde_json::{Value, json};
    use std::sync::mpsc::channel;

    /// What `send` sent, and the id it returned, which must be the frame's.
    fn sent(send: impl FnOnce(&Outbox) -> String) -> Value {
        let (tx, rx) = channel();
        let id = send(&Outbox(tx));
        let mut sent = rx.try_iter().next().unwrap();
        assert_eq!(sent["id"], json!(id));
        assert!(id.starts_with("botreq-"));
        sent.as_object_mut().unwrap().remove("id");
        sent
    }

    #[test]
    fn a_bot_create_sends_only_what_the_owner_gave() {
        let new = NewBot { name: "SEO watcher".into(), job: Some("Watch our rankings".into()), ..Default::default() };
        assert_eq!(sent(|o| o.bot_create(&new)), json!({"type": "bot.create", "name": "SEO watcher", "job": "Watch our rankings"}));
        let full = NewBot {
            name: "Dev".into(),
            host_id: Some("devbox".into()),
            project: Some("/w/app".into()),
            template: Some("tpl_abcdefghijklmnop".into()),
            job: None,
            avatar: Some("🛠".into()),
            github_identity: Some("owner".into()),
            ack_own_login: true,
            automation_id: Some("auto-1".into()),
            ..Default::default()
        };
        assert_eq!(
            sent(|o| o.bot_create(&full)),
            json!({"type": "bot.create", "name": "Dev", "hostId": "devbox", "project": "/w/app", "template": "tpl_abcdefghijklmnop", "avatar": "🛠", "githubIdentity": "owner", "ackOwnLogin": true, "automationId": "auto-1"})
        );
    }

    #[test]
    fn a_bot_update_patches_only_the_fields_set() {
        let patch = BotPatch { paused: Some(true), ..Default::default() };
        assert_eq!(sent(|o| o.bot_update("bot-1", &patch)), json!({"type": "bot.update", "botId": "bot-1", "patch": {"paused": true}}));
    }

    #[test]
    fn the_bot_verbs_name_the_bot() {
        assert_eq!(sent(|o| o.bot_delete("bot-1")), json!({"type": "bot.delete", "botId": "bot-1"}));
        assert_eq!(sent(|o| o.bot_open("bot-1")), json!({"type": "bot.open", "botId": "bot-1"}));
        assert_eq!(sent(|o| o.bot_file_read("bot-1", "SOUL.md")), json!({"type": "bot.file.read", "botId": "bot-1", "path": "SOUL.md"}));
        assert_eq!(
            sent(|o| o.bot_file_write("bot-1", "SOUL.md", "# Soul", "r2")),
            json!({"type": "bot.file.write", "botId": "bot-1", "path": "SOUL.md", "content": "# Soul", "baseRevision": "r2"})
        );
        assert_eq!(
            sent(|o| o.bot_skill_approve("bot-1", "deploy", "ab12")),
            json!({"type": "bot.skill.approve", "botId": "bot-1", "name": "deploy", "sha": "ab12"})
        );
        assert_eq!(sent(|o| o.bot_skill_reject("bot-1", "deploy")), json!({"type": "bot.skill.reject", "botId": "bot-1", "name": "deploy"}));
    }

    #[test]
    fn the_folder_verbs_make_rename_delete_and_move() {
        assert_eq!(
            sent(|o| o.group_create("Quality", &["bot-1".into()])),
            json!({"type": "group.create", "name": "Quality", "members": ["bot-1"], "githubIdentity": "app"})
        );
        assert_eq!(sent(|o| o.group_rename("g1", "QA")), json!({"type": "group.update", "groupId": "g1", "patch": {"name": "QA"}}));
        assert_eq!(sent(|o| o.group_delete("g1")), json!({"type": "group.delete", "groupId": "g1"}));
        assert_eq!(sent(|o| o.group_move("bot-1", Some("g1"))), json!({"type": "group.move", "botId": "bot-1", "groupId": "g1"}));
        assert_eq!(sent(|o| o.group_move("bot-1", None)), json!({"type": "group.move", "botId": "bot-1"}));
    }

    /// pocketd's client golden `name` but its id.
    fn client(name: &str) -> Value {
        let raw = match name {
            "bot_timeline" => include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_timeline.json"),
            "bot_timeline_before" => include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_timeline_before.json"),
            "bot_read" => include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_read.json"),
            "bot_react" => include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_react.json"),
            "bot_attachment_put" => include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_attachment_put.json"),
            "bot_worker_stop" => include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_worker_stop.json"),
            "bot_proof" => include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_proof.json"),
            "bot_goal_close" => include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_goal_close.json"),
            "bot_library" => include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_library.json"),
            "bot_library_search" => include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_library_search.json"),
            "bot_update_design" => include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_update_design.json"),
            "bot_create_projects" => include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_create_projects.json"),
            "gh_pr_merge" => include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/gh_pr_merge.json"),
            _ => include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_attachment.json"),
        };
        let mut v: Value = serde_json::from_str(raw).unwrap();
        v.as_object_mut().unwrap().remove("id");
        v
    }

    #[test]
    fn the_chat_verbs_send_what_the_goldens_do_but_the_page_size() {
        let mut page = sent(|o| o.bot_timeline("bot-1", Some(("a1", 12))));
        assert_eq!(page.as_object_mut().unwrap().remove("limit"), Some(json!(200)));
        let mut want = client("bot_timeline_before");
        want.as_object_mut().unwrap().remove("limit");
        assert_eq!(page, want);
        let mut newest = sent(|o| o.bot_timeline("bot-1", None));
        newest.as_object_mut().unwrap().remove("limit");
        assert_eq!(newest, client("bot_timeline"));
        assert_eq!(sent(|o| o.bot_read("bot-1", "a1", 12)), client("bot_read"));
        assert_eq!(sent(|o| o.bot_attachment("bot-1", "F4K2")), client("bot_attachment"));
    }

    #[test]
    fn the_library_and_the_designs_create_and_update_send_what_the_goldens_do() {
        assert_eq!(sent(|o| o.bot_library("bot-1", "all", "", "newest", None)), client("bot_library"));
        assert_eq!(sent(|o| o.bot_library("bot-1", "links", "rankings", "oldest", Some(40))), client("bot_library_search"));
        let patch = BotPatch {
            projects: Some(vec!["/Users/me/dev/zoes".into(), "/Users/me/dev/site".into()]),
            pinned: Some(true),
            job: Some("Finds pages that fell in search.".into()),
            new_work: Some("now".into()),
            folders: Some(vec!["apps/web/**".into()]),
            allow: Some(vec!["pnpm vitest run apps/web".into()]),
            ..Default::default()
        };
        assert_eq!(sent(|o| o.bot_update("bot-1", &patch)), client("bot_update_design"));
        let new = NewBot {
            name: "Scout".into(),
            projects: vec!["/Users/me/dev/zoes".into(), "/Users/me/dev/site".into(), "/Users/me/dev/docs".into()],
            job: Some("Finds pages that fell in search.".into()),
            avatar: Some("mascot:cap:mint".into()),
            ..Default::default()
        };
        assert_eq!(sent(|o| o.bot_create(&new)), client("bot_create_projects"));
    }

    #[test]
    fn reactions_pins_files_and_worker_stops_send_what_the_goldens_do() {
        assert_eq!(sent(|o| o.bot_react("bot-1", "a1", "i3", "🎉")), client("bot_react"));
        assert_eq!(sent(|o| o.bot_worker_stop("bot-1", "task1")), client("bot_worker_stop"));
        assert_eq!(sent(|o| o.bot_proof("bot-1", "task1")), client("bot_proof"));
        assert_eq!(sent(|o| o.bot_goal_close("bot-1", "goal_1")), client("bot_goal_close"));
        assert_eq!(sent(|o| o.bot_merge("/Users/me/dev/pocket", 118)), client("gh_pr_merge"));
        let png = [0x89, 0x50, 0x4e, 0x47];
        assert_eq!(sent(|o| o.bot_attachment_put("bot-1", "f4k2", "chart.png", &png)), client("bot_attachment_put"));
    }

    #[test]
    fn a_file_over_one_chunk_goes_in_parts_and_only_the_last_says_so() {
        let (tx, rx) = channel();
        _ = Outbox(tx).bot_attachment_put("bot-1", "f1", "big.bin", &vec![7u8; (512 << 10) + 1]);
        let frames: Vec<Value> = rx.try_iter().collect();
        let parts: Vec<(Value, Value)> = frames.iter().map(|f| (f["index"].clone(), f["last"].clone())).collect();
        assert_eq!(parts, [(json!(0), json!(false)), (json!(1), json!(true))]);
        let empty = sent(|o| o.bot_attachment_put("bot-1", "f2", "empty.txt", &[]));
        assert_eq!((empty["index"].clone(), empty["data"].clone(), empty["last"].clone()), (json!(0), json!(""), json!(true)));
    }

    #[test]
    fn the_draft_verbs_name_the_draft() {
        assert_eq!(
            sent(|o| o.draft_accept("drf_1", json!({"skill": {"name": "seo", "body": "# SEO"}}))),
            json!({"type": "draft.accept", "draftId": "drf_1", "edits": {"skill": {"name": "seo", "body": "# SEO"}}})
        );
        assert_eq!(sent(|o| o.draft_accept("drf_1", Value::Null)), json!({"type": "draft.accept", "draftId": "drf_1"}));
        assert_eq!(sent(|o| o.draft_accept("drf_1", json!({}))), json!({"type": "draft.accept", "draftId": "drf_1"}));
        assert_eq!(sent(|o| o.draft_dismiss("drf_1")), json!({"type": "draft.dismiss", "draftId": "drf_1"}));
    }

    #[test]
    fn a_memory_change_carries_exactly_one_of_state_text_or_forget() {
        assert_eq!(sent(|o| o.bot_memory("bot-1")), json!({"type": "bot.memory", "botId": "bot-1"}));
        let set = |c: FactChange| sent(move |o| o.bot_memory_set("bot-1", "mem-1", &c));
        assert_eq!(set(FactChange::Keep), json!({"type": "bot.memory.set", "botId": "bot-1", "factId": "mem-1", "state": "kept"}));
        assert_eq!(set(FactChange::Archive)["state"], json!("archived"));
        assert_eq!(set(FactChange::Text("Ask first".into()))["text"], json!("Ask first"));
        assert_eq!(set(FactChange::Forget), json!({"type": "bot.memory.set", "botId": "bot-1", "factId": "mem-1", "forget": true}));
        assert_eq!(set(FactChange::Project("proj-a".into()))["project"], json!("proj-a"));
        assert_eq!(set(FactChange::Project(String::new()))["project"], json!(""));
        assert_eq!(sent(|o| o.bot_memory_undo("bot-1", "mch-2")), json!({"type": "bot.memory.undo", "botId": "bot-1", "entryId": "mch-2"}));
    }

    #[test]
    fn a_scope_change_and_a_lesson_suggestion_are_like_their_goldens() {
        let like = |golden: &str, mut frame: Value| {
            let golden: Value = serde_json::from_str(golden).unwrap();
            frame["id"] = golden["id"].clone();
            assert_eq!(frame, golden);
        };
        let scope = sent(|o| o.bot_memory_set("bot-1", "mem-1", &FactChange::Project("p1".into())));
        like(include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_memory_set_project.json"), scope);
        let text = "Every bug fix ships with a regression test";
        let suggest = sent(|o| o.bot_memory_suggest("bot-1", text, "always include a regression test for bug fixes", "p1"));
        like(include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_memory_suggest.json"), suggest);
    }

    #[test]
    fn suggesting_a_lesson_sends_its_text_quote_and_project_when_it_has_one() {
        assert_eq!(
            sent(|o| o.bot_memory_suggest("bot-1", "Add a test", "always test", "proj-a")),
            json!({"type": "bot.memory.suggest", "botId": "bot-1", "text": "Add a test", "quote": "always test", "project": "proj-a"})
        );
        assert_eq!(
            sent(|o| o.bot_memory_suggest("bot-1", "Add a test", "always test", "")),
            json!({"type": "bot.memory.suggest", "botId": "bot-1", "text": "Add a test", "quote": "always test"})
        );
    }

    #[test]
    fn asking_for_a_bots_activity_names_the_bot() {
        assert_eq!(sent(|o| o.bot_activity("bot-1")), json!({"type": "bot.activity", "botId": "bot-1"}));
    }

    #[test]
    fn dismissing_a_suggestion_names_it_and_its_evidence_like_the_golden() {
        let golden: Value =
            serde_json::from_str(include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_suggestion_dismiss.json")).unwrap();
        let mut frame = sent(|o| o.bot_suggestion_dismiss("bot-1", "worker:task-9"));
        frame["id"] = golden["id"].clone();
        assert_eq!(frame, golden);
    }

    #[test]
    fn handing_a_ticket_names_the_bot_and_the_ticket_like_the_golden() {
        let golden: Value = serde_json::from_str(include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_ticket_hand.json")).unwrap();
        let mut frame = sent(|o| o.bot_ticket_hand("bot-1", "tk-7"));
        frame["id"] = golden["id"].clone();
        assert_eq!(frame, golden);
    }
}

#[cfg(test)]
mod task_inbox {
    /// pocketd's golden frame `$name`, read from a file one folder below the crate's `src`.
    macro_rules! golden {
        ($name:literal) => {
            include_str!(concat!("../../../../../pocketd/internal/proto/testdata/golden/", $name))
        };
    }

    use crate::Outbox;
    use crate::bots::tasks::TaskGroup;
    use serde_json::{Value, json};
    use std::sync::mpsc::channel;

    fn sent(send: impl FnOnce(&Outbox) -> String) -> Value {
        let (tx, rx) = channel();
        let id = send(&Outbox(tx));
        let mut sent = rx.try_iter().next().unwrap();
        assert_eq!(sent["id"], json!(id));
        sent.as_object_mut().unwrap().remove("id");
        sent
    }

    #[test]
    fn the_task_inbox_verbs_name_the_bot_task_and_page() {
        assert_eq!(
            sent(|o| o.bot_tasks_list("bot-1", Some(TaskGroup::Needs), Some("c1"), false)),
            json!({"type": "bot.tasks.list", "botId": "bot-1", "group": "needs", "cursor": "c1", "limit": 50})
        );
        assert_eq!(sent(|o| o.bot_tasks_list("bot-1", None, None, true)), json!({"type": "bot.tasks.list", "botId": "bot-1", "countOnly": true}));
        assert_eq!(sent(|o| o.bot_task_detail("bot-1", "t1")), json!({"type": "bot.task.detail", "botId": "bot-1", "taskId": "t1"}));
        assert_eq!(
            sent(|o| o.bot_task_activity("bot-1", "t1", Some("c2"))),
            json!({"type": "bot.task.activity", "botId": "bot-1", "taskId": "t1", "cursor": "c2", "limit": 50})
        );
        assert_eq!(sent(|o| o.bot_task_comments("bot-1", "t1", None)), json!({"type": "bot.task.comments", "botId": "bot-1", "taskId": "t1", "limit": 50}));
        assert_eq!(
            sent(|o| o.bot_task_comment("bot-1", "t1", "c9", "Ship it")),
            json!({"type": "bot.task.comment", "botId": "bot-1", "taskId": "t1", "commentId": "c9", "text": "Ship it"})
        );
    }

    /// pocketd's client golden `raw` but its id, and its limit where pocketd's page differs from this client's.
    fn golden(raw: &str) -> Value {
        let mut v: Value = serde_json::from_str(raw).unwrap();
        v.as_object_mut().unwrap().remove("id");
        if v.get("limit").is_some() {
            v["limit"] = json!(crate::bots::tasks::PAGE);
        }
        v
    }

    #[test]
    fn the_task_inbox_verbs_send_what_the_goldens_do_but_the_page_size() {
        let list = sent(|o| o.bot_tasks_list("bot-1", Some(TaskGroup::Needs), Some("c1"), false));
        assert_eq!(list, golden(golden!("client/bot_tasks_list.json")));
        assert_eq!(sent(|o| o.bot_tasks_unwatch("bot-1")), golden(golden!("client/bot_tasks_unwatch.json")));
        assert_eq!(sent(|o| o.bot_tasks_list("bot-1", None, None, true)), golden(golden!("client/bot_tasks_list_count.json")));
        assert_eq!(sent(|o| o.bot_task_detail("bot-1", "task1")), golden(golden!("client/bot_task_detail.json")));
        assert_eq!(sent(|o| o.bot_task_activity("bot-1", "task1", Some("c1"))), golden(golden!("client/bot_task_activity.json")));
        assert_eq!(sent(|o| o.bot_task_comments("bot-1", "task1", None)), golden(golden!("client/bot_task_comments.json")));
        let comment = sent(|o| o.bot_task_comment("bot-1", "task1", "cm-1", "Keep the old endpoint working too."));
        assert_eq!(comment, golden(golden!("client/bot_task_comment.json")));
    }
}
