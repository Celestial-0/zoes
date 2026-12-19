use crate::McpAction;
use crate::automations::AutomationDraft;
use crate::checkpoints;
use crate::hosts;
use crate::ids::{
    BTW, COMMANDS, CREATE, DELEGATIONS, INTERRUPT, MCP, MCP_ACT, MOVE, NEXT, PAIR, QUEUE, REMOTE_CONTROL, RETITLE, SETTINGS, SUGGEST, auto_id, board_id,
    boat_id, cloud_id, delete_id, host_id, inspect_id, login_id, prompt_id, queue_id, registry_id, request_id,
};
use crate::locals::Local;
use crate::registry::Shared;
use crate::tickets::{self, TicketDraft};
use crate::timelines::{self, NEWEST, OLDER};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;

mod bots;

/// A reply to a permission ask. pocketd interrupts the turn on a deny.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Decision {
    Allow,
    Deny,
    Always,
}

/// Client messages for pocketd. They wait in a queue while it is unreachable.
#[derive(Clone)]
pub struct Outbox(pub(super) Sender<Value>);

impl From<Sender<Value>> for Outbox {
    fn from(tx: Sender<Value>) -> Self {
        Self(tx)
    }
}

impl Outbox {
    pub fn move_session(&self, request: &str, agent: &str, machine: &str, now: bool, options: Option<&crate::moves::MoveOptions>) {
        let mut message = json!({"type":"session.move","id":format!("{MOVE}{request}"),"requestId":request,"agentId":agent,"machineId":machine,"now":now});
        if let Some(o) = options {
            if let Some(files) = &o.files {
                message["files"] = json!(files);
            }
            if let Some(worktree) = &o.worktree {
                message["worktree"] = worktree.as_str().into();
            }
            if let Some(into) = &o.into {
                message["into"] = into.as_str().into();
            }
            if o.copy {
                message["copy"] = true.into();
            }
        }
        self.send(message);
    }

    /// Asks for the ignored files the checkout at `path` could bring along; the answer is `project.ignored` with `id`.
    pub fn project_ignored(&self, id: &str, path: &str) {
        self.send(json!({"type": "project.ignored.list", "id": id, "path": path}));
    }
    pub fn move_action(&self, request: &str, action: &str, force: bool) {
        let mut msg = json!({"type":format!("session.move.{action}"),"id":format!("{MOVE}{request}:{action}"),"requestId":request});
        if action == "delete" {
            msg["force"] = force.into();
        }
        self.send(msg);
    }

    pub fn machine_tasks(&self, settings: &crate::machine_policy::Tasks) {
        self.send(json!({"type":"machine.tasks.set","id":"machine-tasks","settings":settings}));
    }

    pub fn host_link(&self, source: &str, target: &str, enabled: bool) {
        self.send(json!({"type":"host.links.set","id":"host-links","sourceId":source,"targetId":target,"enabled":enabled}));
    }

    pub fn machine_policy(&self, policy: &crate::machine_policy::Policy) {
        self.send(json!({"type":"machine.policy.set", "id":"machine-policy", "policy":policy}));
    }

    pub fn view(&self, ids: &[String]) {
        self.send(json!({"type": "agent.view", "id": "view", "agentIds": ids}));
    }

    pub fn seen(&self, ids: &[String]) {
        self.send(json!({"type": "agent.seen", "id": "seen", "agentIds": ids}));
    }

    /// Asks for the newest page of the chat's timeline; asked once for each chat, however often it is wanted.
    pub fn timeline(&self, agent_id: &str) {
        self.send(timelines::request(NEWEST, agent_id));
    }

    /// Asks for the page above the oldest item held, when pocketd said there is one and none is on its way.
    pub fn older(&self, agent_id: &str) {
        self.send(timelines::request(OLDER, agent_id));
    }

    pub fn pin(&self, agent_id: &str, pinned: bool) {
        self.send(json!({"type": "agent.pin", "id": "pin", "agentId": agent_id, "pinned": pinned}));
    }

    /// Names the agent's session, and the Worktree or Local it runs in, again from its latest conversation.
    pub fn retitle(&self, agent_id: &str) {
        self.send(json!({"type": "agent.retitle", "id": format!("{RETITLE}{}", NEXT.fetch_add(1, Ordering::Relaxed)), "agentId": agent_id}));
    }

    pub fn preview_context(&self, agent_id: &str, provider: &str, model: &str) -> String {
        let id = format!("{}{}", crate::chat_handoff::PREVIEW, request_id());
        self.send(json!({"type":"agent.handoff.preview","id":id,"agentId":agent_id,"provider":provider,"model":model}));
        id
    }

    pub fn handoff(&self, agent_id: &str, provider: &str, model: &str, revision: &str, body: &str, text: &str) -> String {
        let id = prompt_id();
        self.send(
            json!({"type":"agent.handoff","id":id,"agentId":agent_id,"provider":provider,"model":model,"revision":revision,"contextText":body,"text":text}),
        );
        id
    }

    /// Types `text` into the agent's terminal and presses Enter; returns the request id a refusal names.
    pub fn prompt(&self, agent_id: &str, text: &str) -> String {
        let id = prompt_id();
        self.send(json!({"type": "agent.prompt", "id": id, "agentId": agent_id, "text": text}));
        id
    }

    /// Hands `text` to pocketd to run now when the agent is idle and to hold in its queue while it works; returns the request id a refusal names.
    pub fn prompt_queued(&self, agent_id: &str, text: &str) -> String {
        let id = prompt_id();
        self.send(json!({"type": "agent.prompt", "id": id, "agentId": agent_id, "text": text, "queue": true}));
        id
    }

    /// Prompts a bot's home chat with what the owner's message replies to, as `(agent, item)`, and the files sent with it.
    pub fn prompt_bot(&self, agent_id: &str, text: &str, queue: bool, reply_to: Option<(&str, &str)>, files: &[String]) -> String {
        let id = prompt_id();
        let mut m = json!({"type": "agent.prompt", "id": id, "agentId": agent_id, "text": text});
        if queue {
            m["queue"] = json!(true);
        }
        if let Some((agent, item)) = reply_to {
            m["replyTo"] = json!({"agentId": agent, "itemId": item});
        }
        if !files.is_empty() {
            m["files"] = json!(files);
        }
        self.send(m);
        id
    }

    pub fn queue_list(&self, agent_id: &str) {
        self.send(json!({"type": "queue.list", "id": format!("{QUEUE}{agent_id}"), "agentId": agent_id}));
    }

    pub fn queue_edit(&self, agent_id: &str, entry: &str, text: &str) {
        self.send(json!({"type": "queue.edit", "id": queue_id(), "agentId": agent_id, "entryId": entry, "text": text}));
    }

    pub fn queue_cancel(&self, agent_id: &str, entry: &str) {
        self.send(json!({"type": "queue.cancel", "id": queue_id(), "agentId": agent_id, "entryId": entry}));
    }

    /// Moves `entry` ahead of `before`, or to the end when that is "".
    pub fn queue_reorder(&self, agent_id: &str, entry: &str, before: &str) {
        self.send(json!({"type": "queue.reorder", "id": queue_id(), "agentId": agent_id, "entryId": entry, "before": before}));
    }

    pub fn queue_send_now(&self, agent_id: &str, entry: &str) {
        self.send(json!({"type": "queue.send_now", "id": queue_id(), "agentId": agent_id, "entryId": entry}));
    }

    /// Sends a request of the Design library, as `Catalog` made it.
    pub fn design(&self, ask: &crate::design::Ask) {
        self.send(crate::design::frame(ask));
    }

    /// Answers the review `id` of an agent's Design tool.
    pub fn design_review_result(&self, id: &str, answer: &crate::design::agent::Answer) {
        self.send(answer.frame(id));
    }

    /// Asks for the chat's turns and their checkpoints.
    pub fn checkpoints(&self, agent_id: &str) {
        self.send(json!({"type": "checkpoint.list", "id": format!("{}{agent_id}", checkpoints::LIST), "agentId": agent_id}));
    }

    /// Asks what taking the chat back to before the prompt at `item_seq` would do to its files.
    pub fn rewind_preview(&self, agent_id: &str, item_seq: i64) {
        self.send(
            json!({"type": "checkpoint.preview", "id": format!("{}{item_seq}:{agent_id}", checkpoints::PREVIEW), "agentId": agent_id, "itemSeq": item_seq}),
        );
    }

    /// Takes the chat back to before the prompt at `item_seq`, and with `files` the files its turns changed since.
    pub fn rewind(&self, agent_id: &str, item_seq: i64, files: bool) {
        self.send(json!({"type": "checkpoint.rewind", "id": format!("{}{item_seq}:{agent_id}", checkpoints::REWIND), "agentId": agent_id, "itemSeq": item_seq, "files": files}));
    }

    pub fn interrupt(&self, agent_id: &str) {
        let id = format!("{INTERRUPT}{}", NEXT.fetch_add(1, Ordering::Relaxed));
        self.send(json!({"type": "agent.interrupt", "id": id, "agentId": agent_id}));
    }

    /// Has the agent take the prompts sent into its turn now, rather than after its current step.
    pub fn send_now(&self, agent_id: &str) {
        self.send(json!({"type": "agent.send_now", "id": "send-now", "agentId": agent_id}));
    }

    pub fn compact(&self, agent_id: &str) {
        self.send(json!({"type": "agent.compact", "id": "compact", "agentId": agent_id}));
    }

    /// Asks for the agent's slash commands; a pocketd that can't list them answers with an empty `Commands`.
    pub fn commands(&self, agent_id: &str) {
        self.send(json!({"type": "agent.commands", "id": format!("{COMMANDS}{agent_id}"), "agentId": agent_id}));
    }

    /// Asks for the slash commands `provider` offers in `project` on `account`, "" being the project's own: what
    /// pocketd last found, then what it finds now if that differs.
    pub fn skills(&self, provider: &str, account: &str, project: &str) {
        self.send(json!({"type": "skills.list", "id": "skills", "provider": provider, "account": account, "project": project}));
    }

    /// Asks for every session the chat delegated to.
    pub fn delegations(&self, agent_id: &str) {
        self.send(json!({"type": "agent.delegations", "id": format!("{DELEGATIONS}{agent_id}"), "agentId": agent_id}));
    }

    /// Asks how the agent's MCP servers stand.
    pub fn mcp(&self, agent_id: &str) {
        self.send(json!({"type": "agent.mcp", "id": format!("{MCP}{agent_id}"), "agentId": agent_id}));
    }

    /// Asks the agent to act on MCP server `server`, then how its servers stand.
    pub fn mcp_act(&self, agent_id: &str, action: McpAction, server: &str) {
        self.send(json!({"type": "agent.mcp", "id": format!("{MCP_ACT}{agent_id}"), "agentId": agent_id, "action": action.wire(), "server": server}));
    }

    /// Asks the agent a side question; returns the request id its `Btw` event names.
    pub fn btw(&self, agent_id: &str, question: &str) -> String {
        let id = format!("{BTW}{}", NEXT.fetch_add(1, Ordering::Relaxed));
        self.send(json!({"type": "agent.btw", "id": id, "agentId": agent_id, "text": question}));
        id
    }

    /// Asks for the message the user would likely send next; returns the request id its `Suggestion` event names.
    pub fn suggest(&self, agent_id: &str) -> String {
        let id = format!("{SUGGEST}{}", NEXT.fetch_add(1, Ordering::Relaxed));
        self.send(json!({"type": "agent.suggest", "id": id, "agentId": agent_id}));
        id
    }

    /// Queues a Remote Control change and returns whether the queue accepted it.
    pub fn remote_control(&self, agent_id: &str, on: bool) -> bool {
        self.0.send(json!({"type": "agent.remote_control", "id": format!("{REMOTE_CONTROL}{agent_id}"), "agentId": agent_id, "enabled": on})).is_ok()
    }

    /// Switches the agent's model, effort or both; "" keeps one as it is.
    pub fn settings(&self, agent_id: &str, model: &str, effort: &str) {
        let mut msg = json!({"type": "agent.settings", "id": SETTINGS, "agentId": agent_id});
        for (key, value) in [("model", model), ("effort", effort)].into_iter().filter(|(_, v)| !v.is_empty()) {
            msg[key] = value.into();
        }
        self.send(msg);
    }

    /// Switches the model's own setting `id` to `value`.
    pub fn option(&self, agent_id: &str, id: &str, value: &str) {
        self.send(json!({"type": "agent.settings", "id": SETTINGS, "agentId": agent_id, "options": {id: value}}));
    }

    /// Switches what the agent may do without asking.
    pub fn access(&self, agent_id: &str, access: &str) {
        self.send(json!({"type": "agent.settings", "id": SETTINGS, "agentId": agent_id, "access": access}));
    }

    pub fn resolve(&self, request_id: &str, decision: Decision) {
        if decision == Decision::Always {
            self.send(json!({"type":"permission.resolve","id":"resolve","requestId":request_id,"decision":"allow","option":"always"}));
            return;
        }
        let decision = match decision {
            Decision::Allow => "allow",
            Decision::Deny => "deny",
            Decision::Always => "allow",
        };
        self.send(json!({"type": "permission.resolve", "id": "resolve", "requestId": request_id, "decision": decision}));
    }

    /// Allows the ask with the allow variant `option` it offered, as a bot's "bot-always".
    pub fn allow_with(&self, request_id: &str, option: &str) {
        self.send(json!({"type": "permission.resolve", "id": "resolve", "requestId": request_id, "decision": "allow", "option": option}));
    }

    /// Allows an AskUserQuestion with `answers`, keyed by question, in place of its dialog's.
    pub fn answer(&self, request_id: &str, answers: &HashMap<String, String>) {
        self.send(json!({"type": "permission.resolve", "id": "resolve", "requestId": request_id, "decision": "allow", "answers": answers}));
    }

    /// Denies the ask with `message`, which pocketd types as the agent's next prompt.
    pub fn reply(&self, request_id: &str, message: &str) {
        self.send(json!({"type": "permission.resolve", "id": "resolve", "requestId": request_id, "decision": "deny", "message": message}));
    }

    pub fn pair_begin(&self) {
        self.send(json!({"type": "pair.begin", "id": PAIR}));
    }

    /// Sends `agent.create` and returns its requestId.
    pub fn create(&self, spec: Value) -> String {
        let request = request_id();
        self.create_as(&request, spec);
        request
    }

    /// Sends `agent.create` under `request`, one from `request_id`.
    pub fn create_as(&self, request: &str, spec: Value) {
        self.send(json!({"type": "agent.create", "id": format!("{CREATE}{request}"), "requestId": request, "spec": spec}));
    }

    pub fn providers(&self) {
        self.send(json!({"type": "agent.providers", "id": "providers"}));
    }

    /// [`Self::providers`] after pocketd reads its login shell again, so an agent installed since is found.
    pub fn providers_fresh(&self) {
        self.send(json!({"type": "agent.providers", "id": "providers", "fresh": true}));
    }

    /// Sets the display name of the worktree at `path`; "" clears it.
    pub fn rename(&self, path: &str, title: &str) {
        self.send(json!({"type": "worktree.rename", "id": "rename", "path": path, "title": title}));
    }

    pub fn local_create(&self, local: &Local) {
        self.send(json!({"type": "local.create", "id": "local", "localId": local.id, "project": local.project, "name": local.name}));
    }

    pub fn local_rename(&self, id: &str, title: &str) {
        self.send(json!({"type": "local.rename", "id": "local", "localId": id, "title": title}));
    }

    /// Deletes the Local and closes its terminals; its files stay.
    pub fn local_delete(&self, id: &str) {
        self.send(json!({"type": "local.delete", "id": "local", "localId": id}));
    }

    /// Lists the folder `path` as a project, with `repo` as its settings; a path already listed stays as it is.
    pub fn project_add(&self, path: &str, repo: Option<&Value>) {
        let mut msg = json!({"type": "project.add", "id": registry_id(), "path": path});
        if let Some(repo) = repo {
            msg["repo"] = repo.clone();
        }
        self.send(msg);
    }

    pub fn project_remove(&self, path: &str) {
        self.send(json!({"type": "project.remove", "id": registry_id(), "path": path}));
    }

    /// `files` is a folder on that machine holding ignored files to copy into the checkout once it's made.
    pub fn project_setup(&self, request: &str, origin: &str, path: &str, branch: &str, bundle: Option<&str>, files: Option<&str>) {
        let mut message = json!({"type": "project.setup", "id": request, "requestId": request, "origin": origin, "path": path, "branch": branch});
        if let Some(bundle) = bundle {
            message["type"] = "project.unbundle".into();
            message["bundle"] = bundle.into();
        }
        if let Some(files) = files {
            message["files"] = files.into();
        }
        self.send(message);
    }

    pub fn project_setup_cancel(&self, request: &str) {
        self.send(json!({"type": "project.setup.cancel", "id": format!("{request}:cancel"), "requestId": request}));
    }

    /// Asks the machine whether it can read `origin`; it answers with `project.setup.checked`.
    pub fn project_setup_check(&self, request: &str, origin: &str) {
        self.send(json!({"type": "project.setup.check", "id": request, "requestId": request, "origin": origin}));
    }

    pub fn project_set(&self, path: &str, repo: &Value) {
        self.send(json!({"type": "project.set", "id": registry_id(), "path": path, "repo": repo}));
    }

    pub fn worktree_track(&self, path: &str, tracked: bool) {
        self.send(json!({"type": "worktree.track", "id": registry_id(), "path": path, "tracked": tracked}));
    }

    /// Replaces the shared settings whole.
    pub fn settings_shared(&self, settings: &Shared) {
        self.send(json!({"type": "settings.shared", "id": registry_id(), "settings": settings}));
    }

    /// Asks what deleting the worktree at `path` takes; returns the request id its reply carries.
    pub fn worktree_inspect(&self, path: &str) -> String {
        let id = inspect_id();
        self.send(json!({"type": "worktree.inspect", "id": id, "path": path}));
        id
    }

    /// Deletes the worktree at `path` and its subagents', `trash` moving their folders to the Trash, each teardown bounded by
    /// `teardown_secs` or skipped; the commits the sheet showed go too. Returns the request id its reply carries.
    /// Deletes the worktree at `path`, and `branch` with it while the worktree is still on it.
    pub fn worktree_delete(&self, path: &str, branch: Option<&str>, trash: bool, teardown_secs: u32, teardown: bool) -> String {
        let id = delete_id();
        let mut m = json!({"type": "worktree.delete", "id": id, "path": path, "deleteBranch": branch.is_some(), "force": true, "trash": trash, "teardownSecs": teardown_secs, "teardown": teardown});
        if let Some(branch) = branch {
            m["branch"] = branch.into();
        }
        self.send(m);
        id
    }

    /// Adds the ticket to To do, or edits the one with the draft's `id`; `start` also queues it.
    pub fn board_save(&self, draft: TicketDraft, start: bool) {
        self.send(json!({"type": "board.save", "id": board_id(), "ticket": draft, "start": start}));
    }

    pub fn board_edit(&self, draft: TicketDraft, expected: Option<i64>) -> String {
        self.board_mutation(json!({"type": "board.save", "ticket": draft, "start": false}), expected)
    }

    pub fn board_place(&self, ticket: &str, state: tickets::State, before: Option<&str>, expected: Option<i64>) -> String {
        self.board_mutation(json!({"type": "board.move", "ticketId": ticket, "column": state, "before": before.unwrap_or_default()}), expected)
    }

    pub fn board_comments(&self, ticket: Option<&str>) {
        self.send(json!({"type": "board.comments", "id": board_id(), "ticketId": ticket.unwrap_or_default()}));
    }

    pub fn board_comment_request() -> String {
        format!("{}{}", crate::ids::BOARD_MUTATION, request_id())
    }

    pub fn board_comment(&self, request: &str, ticket: &str, text: &str, files: Vec<tickets::CommentFileUpload>) {
        let mut frame = json!({"type": "board.comment", "id": request, "ticketId": ticket, "body": text});
        if !files.is_empty() {
            frame["files"] = json!(files);
        }
        self.send(frame);
    }

    pub fn board_comment_file(&self, ticket: &str, file: i64) {
        self.send(json!({"type": "board.comment.file", "id": board_id(), "ticketId": ticket, "fileId": file}));
    }

    fn board_mutation(&self, mut frame: Value, expected: Option<i64>) -> String {
        let request = format!("{}{}", crate::ids::BOARD_MUTATION, request_id());
        frame["id"] = request.clone().into();
        if let Some(expected) = expected {
            frame["expectedChangedAt"] = expected.into();
        }
        self.send(frame);
        request
    }

    pub fn board_prepare(&self, draft: TicketDraft) -> String {
        let request = format!("{}{}", crate::ids::BOARD_PREPARE, board_id());
        self.send(json!({"type": "board.save", "id": request, "ticket": draft, "start": false}));
        request
    }

    pub fn board_run(&self, draft: TicketDraft, run: tickets::TicketRun) {
        let mut ticket = json!(draft);
        ticket["run"] = json!(run);
        self.send(json!({"type": "board.save", "id": board_id(), "ticket": ticket, "start": true}));
    }

    pub fn board_delete(&self, ticket_id: &str) {
        self.send(json!({"type": "board.delete", "id": board_id(), "ticketId": ticket_id}));
    }

    pub fn board_start(&self, ticket_id: &str) {
        self.send(json!({"type": "board.start", "id": board_id(), "ticketId": ticket_id}));
    }

    pub fn board_close(&self, ticket_id: &str) {
        self.send(json!({"type": "board.close", "id": board_id(), "ticketId": ticket_id}));
    }

    pub fn board_reopen(&self, ticket_id: &str) {
        self.send(json!({"type": "board.reopen", "id": board_id(), "ticketId": ticket_id}));
    }

    /// Puts the unstarted ticket in `column` before the ticket `before`, or last.
    pub fn board_move(&self, ticket_id: &str, column: tickets::State, before: Option<&str>) {
        self.send(json!({"type": "board.move", "id": board_id(), "ticketId": ticket_id, "column": column, "before": before.unwrap_or_default()}));
    }

    /// Shows the ticket under `column` (a desktop column's key) without starting or stopping anything.
    pub fn board_pick(&self, ticket_id: &str, column: &str) {
        self.send(json!({"type": "board.pick", "id": board_id(), "ticketId": ticket_id, "column": column}));
    }

    pub fn board_label(&self, name: &str) {
        self.send(json!({"type": "board.label", "id": board_id(), "name": name}));
    }

    pub fn board_limit(&self, limit: usize) {
        self.send(json!({"type": "board.limit", "id": board_id(), "limit": limit}));
    }

    /// Creates the automation, or replaces the one with the draft's `id`.
    pub fn automation_save(&self, draft: AutomationDraft) {
        self.send(json!({"type": "automation.save", "id": auto_id(), "automation": draft}));
    }

    pub fn automation_enable(&self, automation_id: &str, enabled: bool) {
        self.send(json!({"type": "automation.enable", "id": auto_id(), "automationId": automation_id, "enabled": enabled}));
    }

    pub fn automation_delete(&self, automation_id: &str) {
        self.send(json!({"type": "automation.delete", "id": auto_id(), "automationId": automation_id}));
    }

    pub fn automation_run(&self, automation_id: &str) {
        self.send(json!({"type": "automation.run", "id": auto_id(), "automationId": automation_id}));
    }

    pub fn host_add(&self, target: &hosts::Target) -> String {
        let id = host_id();
        self.send(json!({"type": "host.add", "id": id, "target": target}));
        id
    }

    pub fn host_edit(&self, host_id: &str, target: &hosts::Target) -> String {
        let id = self::host_id();
        self.send(json!({"type": "host.edit", "id": id, "hostId": host_id, "target": target}));
        id
    }

    pub fn host_remove(&self, host_id: &str, uninstall: bool) -> String {
        let id = self::host_id();
        self.send(json!({"type": "host.remove", "id": id, "hostId": host_id, "uninstall": uninstall}));
        id
    }

    pub fn host_retry(&self, host_id: &str) {
        self.send(json!({"type": "host.retry", "id": self::host_id(), "hostId": host_id}));
    }

    pub fn host_install(&self, host_id: &str, update: bool, archive_dir: Option<&str>) -> String {
        let id = self::host_id();
        let mut m = json!({"type": "host.install", "id": id, "hostId": host_id, "update": update});
        if let Some(dir) = archive_dir {
            m["archiveDir"] = dir.into();
        }
        self.send(m);
        id
    }

    pub fn host_sign_in(&self, host_id: &str, password: &str) -> String {
        let id = self::host_id();
        self.send(json!({"type": "host.sign_in", "id": id, "hostId": host_id, "password": password}));
        id
    }

    pub fn boat_status(&self) -> String {
        self.boat(json!({"type": "boat.status"}))
    }

    /// Answered with the authorize URL to open in the browser; `boat.account` follows when the sign-in ends.
    pub fn boat_signin(&self) -> String {
        self.boat(json!({"type": "boat.signin"}))
    }

    pub fn boat_signin_cancel(&self) -> String {
        self.boat(json!({"type": "boat.signin.cancel"}))
    }

    pub fn boat_disconnect(&self) -> String {
        self.boat(json!({"type": "boat.disconnect"}))
    }

    /// Answered with the new host's `host.update`; it installs and connects by itself, a dev build's pocketd from
    /// `archive_dir`.
    pub fn boat_create(&self, name: &str, size: &str, archive_dir: Option<&str>) -> String {
        let mut msg = json!({"type": "boat.create", "name": name, "size": size});
        if let Some(dir) = archive_dir {
            msg["archiveDir"] = dir.into();
        }
        self.boat(msg)
    }

    pub fn host_wake(&self, host_id: &str) -> String {
        self.boat(json!({"type": "host.wake", "hostId": host_id}))
    }

    pub fn host_sleep(&self, host_id: &str) -> String {
        self.boat(json!({"type": "host.sleep", "hostId": host_id}))
    }

    /// Answered with the URL to authorize `provider`'s own login on `host_id`.
    pub fn host_agent_login(&self, host_id: &str, provider: &str) -> String {
        let id = login_id();
        self.send(json!({"type": "host.agent_login", "id": id, "hostId": host_id, "provider": provider}));
        id
    }

    pub fn host_agent_login_cancel(&self, host_id: &str) -> String {
        let id = login_id();
        self.send(json!({"type": "host.agent_login.cancel", "id": id, "hostId": host_id}));
        id
    }

    fn boat(&self, mut m: Value) -> String {
        let id = boat_id();
        m["id"] = id.clone().into();
        self.send(m);
        id
    }

    pub fn cloud(&self, verb: crate::cloud::Verb) -> String {
        let id = cloud_id(verb);
        self.send(json!({"type": verb.wire(), "id": id}));
        id
    }

    pub fn cloud_revoke(&self, device: &str) -> String {
        let id = cloud_id(crate::cloud::Verb::Revoke);
        self.send(json!({"type": "cloud.revoke", "id": id, "deviceId": device}));
        id
    }

    pub fn cloud_route(&self, ask: &crate::cloud::relay::RouteAsk) -> String {
        let id = cloud_id(crate::cloud::Verb::Route);
        let route = match ask.route {
            crate::cloud::Route::Network => "network",
            crate::cloud::Route::Relay => "relay",
        };
        let mut m = json!({"type": "cloud.route", "id": id, "hostId": ask.host, "route": route});
        if let Some(from) = &ask.from {
            m["from"] = from.as_str().into();
        }
        self.send(m);
        id
    }

    fn send(&self, m: Value) {
        let _ = self.0.send(m);
    }
}

/// A create sent to pocketd, one at a time, and the failure it answered with until the next send.
#[derive(Default)]
pub struct CreateReply {
    pending: Option<String>,
    pub error: Option<(String, String)>,
}

impl CreateReply {
    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    pub fn sent(&mut self, request: String) {
        (self.pending, self.error) = (Some(request), None);
    }

    /// Whether `request` was the one sent.
    pub fn answer(&mut self, request: &str, error: Option<(String, String)>) -> bool {
        if self.pending.as_deref() != Some(request) {
            return false;
        }
        (self.pending, self.error) = (None, error);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automations;
    use crate::ids::BOARD;
    use serde_json::Value;
    use std::sync::mpsc::channel;

    fn sent_but_id(send: impl FnOnce(&Outbox)) -> Value {
        let (tx, rx) = channel();
        send(&Outbox(tx));
        let mut sent = rx.try_iter().next().unwrap();
        sent.as_object_mut().unwrap().remove("id");
        sent
    }

    fn without_id(mut v: Value) -> Value {
        v.as_object_mut().unwrap().remove("id");
        v
    }

    #[test]
    fn resolve_sends_permission_resolve_with_the_decision() {
        let (tx, rx) = channel();
        let out = Outbox(tx);
        out.resolve("q1", Decision::Allow);
        out.resolve("q2", Decision::Deny);
        let sent: Vec<Value> = rx.try_iter().collect();
        assert_eq!(
            sent,
            vec![
                json!({"type": "permission.resolve", "id": "resolve", "requestId": "q1", "decision": "allow"}),
                json!({"type": "permission.resolve", "id": "resolve", "requestId": "q2", "decision": "deny"}),
            ]
        );
    }

    #[test]
    fn allow_with_sends_the_option_as_the_golden_does() {
        let (tx, rx) = channel();
        Outbox(tx).allow_with("q1", "always");
        let mut want: Value =
            serde_json::from_str(include_str!("../../../../pocketd/internal/proto/testdata/golden/client/permission_resolve_option.json")).unwrap();
        want["id"] = json!("resolve");
        assert_eq!(rx.try_iter().collect::<Vec<Value>>(), vec![want]);
    }

    #[test]
    fn reply_denies_with_the_message() {
        let (tx, rx) = channel();
        Outbox(tx).reply("q1", "Use pnpm instead");
        let sent: Vec<Value> = rx.try_iter().collect();
        assert_eq!(sent, vec![json!({"type": "permission.resolve", "id": "resolve", "requestId": "q1", "decision": "deny", "message": "Use pnpm instead"})]);
    }

    #[test]
    fn answer_allows_with_the_answers() {
        let (tx, rx) = channel();
        Outbox(tx).answer("q1", &HashMap::from([("Which color?".into(), "Blue".into())]));
        let sent: Vec<Value> = rx.try_iter().collect();
        assert_eq!(
            sent,
            vec![json!({"type": "permission.resolve", "id": "resolve", "requestId": "q1", "decision": "allow", "answers": {"Which color?": "Blue"}})]
        );
    }

    #[test]
    fn automation_messages_carry_a_fresh_auto_request_id() {
        let (tx, rx) = channel();
        let out = Outbox(tx);
        let draft = automations::AutomationDraft {
            id: None,
            name: "Morning review".into(),
            prompt: "Review new PRs".into(),
            provider: "claude".into(),
            folder: "/app".into(),
            schedule: automations::Schedule::Interval { every_min: 60 },
            enabled: true,
            access: String::new(),
            new_worktree: false,
            base: String::new(),
            model: String::new(),
            effort: String::new(),
            bot_id: String::new(),
            time_zone: String::new(),
            results_to: String::new(),
            only_when_found: false,
        };
        out.automation_save(draft);
        out.automation_enable("au1", false);
        out.automation_delete("au1");
        out.automation_run("au1");
        let sent: Vec<Value> = rx.try_iter().collect();
        assert_eq!(
            sent[0]["automation"],
            json!({"name": "Morning review", "prompt": "Review new PRs", "provider": "claude", "folder": "/app", "schedule": {"kind": "interval", "everyMin": 60}, "enabled": true})
        );
        let ids: Vec<&str> = sent.iter().map(|m| m["id"].as_str().unwrap()).collect();
        assert!(ids.iter().all(|id| id.starts_with("auto-")) && ids.iter().collect::<std::collections::HashSet<_>>().len() == 4);
        assert_eq!((&sent[1]["type"], &sent[1]["automationId"], &sent[1]["enabled"]), (&json!("automation.enable"), &json!("au1"), &json!(false)));
        assert_eq!((&sent[2]["type"], &sent[2]["automationId"]), (&json!("automation.delete"), &json!("au1")));
        assert_eq!((&sent[3]["type"], &sent[3]["automationId"]), (&json!("automation.run"), &json!("au1")));
    }

    #[test]
    fn board_messages_carry_a_board_request_id() {
        let (tx, rx) = channel();
        let out = Outbox(tx);
        out.board_save(
            tickets::TicketDraft {
                id: None,
                title: "T".into(),
                prompt: "P".into(),
                provider: "claude".into(),
                folder: "/app".into(),
                base: String::new(),
                priority: 0,
                labels: Vec::new(),
            },
            true,
        );
        out.board_start("t1");
        out.board_move("t1", tickets::State::Todo, None);
        out.board_limit(3);
        let sent: Vec<Value> = rx.try_iter().collect();
        assert_eq!(sent[0]["ticket"], json!({"title": "T", "prompt": "P", "provider": "claude", "folder": "/app"}));
        assert_eq!((&sent[0]["type"], &sent[0]["start"]), (&json!("board.save"), &json!(true)));
        assert_eq!((&sent[1]["type"], &sent[1]["ticketId"]), (&json!("board.start"), &json!("t1")));
        assert_eq!((&sent[2]["column"], &sent[2]["before"]), (&json!("todo"), &json!("")));
        assert_eq!((&sent[3]["type"], &sent[3]["limit"]), (&json!("board.limit"), &json!(3)));
        assert!(sent.iter().all(|m| m["id"].as_str().unwrap().starts_with(BOARD)));
    }

    #[test]
    fn setup_and_unbundle_carry_a_wire_id_and_preserve_the_progress_request() {
        let (tx, rx) = channel();
        let out = Outbox::from(tx);
        for bundle in [None, Some("/tmp/app.bundle")] {
            out.project_setup("r1", "git@github.com:me/app.git", "~/code/app", "main", bundle, None);
            let frame = rx.recv().unwrap();
            assert!(frame["id"].as_str().is_some_and(|id| !id.is_empty()));
            assert_eq!(frame["requestId"], "r1");
            assert_eq!(frame["type"], if bundle.is_some() { "project.unbundle" } else { "project.setup" });
            assert_eq!(frame["origin"], "git@github.com:me/app.git");
            assert_eq!(frame["path"], "~/code/app");
            assert_eq!(frame["branch"], "main");
            assert_eq!(frame["bundle"].as_str(), bundle);
        }
    }

    #[test]
    fn registry_messages_carry_a_registry_request_id_and_the_plans_fields() {
        let (tx, rx) = channel();
        let out = Outbox(tx);
        out.project_add("/app", Some(&json!({"name": "App"})));
        out.project_add("/api", None);
        out.project_remove("/app");
        out.project_set("/app", &json!({"setup": "make"}));
        out.worktree_track("/w/fox", false);
        out.settings_shared(&Shared { worktree_root: "/w".into(), ..Shared::default() });
        let sent: Vec<Value> = rx.try_iter().collect();
        assert!(sent.iter().all(|m| m["id"].as_str().unwrap().starts_with("registry-")));
        let sent: Vec<Value> = sent.into_iter().map(without_id).collect();
        assert_eq!(
            sent,
            vec![
                json!({"type": "project.add", "path": "/app", "repo": {"name": "App"}}),
                json!({"type": "project.add", "path": "/api"}),
                json!({"type": "project.remove", "path": "/app"}),
                json!({"type": "project.set", "path": "/app", "repo": {"setup": "make"}}),
                json!({"type": "worktree.track", "path": "/w/fox", "tracked": false}),
                json!({"type": "settings.shared", "settings": {"git": {"remote": "", "commit_all": null, "force_with_lease": false}, "access": "", "worktree_root": "/w"}}),
            ]
        );
    }

    #[test]
    fn worktree_inspect_and_delete_send_the_golden_frames_but_their_ids() {
        assert_eq!(sent_but_id(|o| _ = o.worktree_inspect("/Users/me/.worktrees/pocket/calm-otter")), without_id(golden!("client/worktree_inspect.json")));
        let delete = |o: &Outbox| _ = o.worktree_delete("/Users/me/.worktrees/pocket/calm-otter", Some("calm-otter"), true, 120, false);
        assert_eq!(sent_but_id(delete), without_id(golden!("client/worktree_delete_trash.json")));
    }

    #[test]
    fn handoff_sends_the_edited_history_separately_from_the_prompt() {
        assert_eq!(sent_but_id(|o| _ = o.preview_context("a1", "codex", "gpt-5")), without_id(golden!("client/agent_handoff_preview.json")));
        assert_eq!(
            sent_but_id(|o| _ = o.handoff("a1", "codex", "gpt-5", "r1", "Keep the tests", "Continue")),
            without_id(golden!("client/agent_handoff.json"))
        );
    }

    #[test]
    fn prompt_sends_the_golden_agent_prompt_frame_but_its_id() {
        assert_eq!(
            sent_but_id(|o| {
                o.prompt("a1", "hi");
            }),
            without_id(golden!("client/agent_prompt.json"))
        );
    }

    #[test]
    fn a_prompt_to_a_bot_carries_what_it_replies_to_and_its_files_as_the_golden_does() {
        let files = ["f4k2".to_string()];
        assert_eq!(
            sent_but_id(|o| _ = o.prompt_bot("a1", "Why that one?", false, Some(("a0", "i4")), &files)),
            without_id(golden!("client/agent_prompt_bot.json"))
        );
        assert_eq!(sent_but_id(|o| _ = o.prompt_bot("a1", "hi", false, None, &[])), without_id(golden!("client/agent_prompt.json")));
    }

    #[test]
    fn interrupt_sends_the_golden_agent_interrupt_frame_but_its_id() {
        assert_eq!(sent_but_id(|o| o.interrupt("a1")), without_id(golden!("client/agent_interrupt.json")));
    }

    #[test]
    fn send_now_sends_the_golden_agent_send_now_frame_but_its_id() {
        assert_eq!(sent_but_id(|o| o.send_now("a1")), without_id(golden!("client/agent_send_now.json")));
    }

    #[test]
    fn compact_sends_the_golden_agent_compact_frame_but_its_id() {
        assert_eq!(sent_but_id(|o| o.compact("a1")), without_id(golden!("client/agent_compact.json")));
    }

    #[test]
    fn settings_sends_the_golden_agent_settings_frame_but_its_id_and_leaves_out_what_stays() {
        assert_eq!(sent_but_id(|o| o.settings("a1", "opus", "high")), without_id(golden!("client/agent_settings.json")));
        assert_eq!(sent_but_id(|o| o.settings("a1", "", "low")), json!({"type": "agent.settings", "agentId": "a1", "effort": "low"}));
    }

    #[test]
    fn option_sends_the_golden_agent_settings_options_frame_but_its_id() {
        assert_eq!(sent_but_id(|o| o.option("a1", "fast", "true")), without_id(golden!("client/agent_settings_options.json")));
    }

    #[test]
    fn access_sends_the_golden_agent_access_frame_but_its_id() {
        assert_eq!(sent_but_id(|o| o.access("a1", "edits")), without_id(golden!("client/agent_access.json")));
    }

    #[test]
    fn commands_sends_the_golden_agent_commands_frame_but_its_id() {
        assert_eq!(sent_but_id(|o| o.commands("a1")), without_id(golden!("client/agent_commands.json")));
    }

    #[test]
    fn retitle_sends_the_golden_agent_retitle_frame_but_its_id() {
        assert_eq!(sent_but_id(|o| o.retitle("a1")), without_id(golden!("client/agent_retitle.json")));
    }

    #[test]
    fn suggest_sends_the_golden_agent_suggest_frame_but_its_id() {
        assert_eq!(sent_but_id(|o| _ = o.suggest("a1")), without_id(golden!("client/agent_suggest.json")));
    }

    #[test]
    fn skills_sends_the_golden_skills_list_frame_but_its_id() {
        assert_eq!(sent_but_id(|o| o.skills("codex", "3f9a0c1b2d4e", "/Users/me/dev/pocket")), without_id(golden!("client/skills_list_account.json")));
    }

    #[test]
    fn mcp_sends_the_golden_agent_mcp_frame_but_its_id() {
        assert_eq!(sent_but_id(|o| o.mcp("a1")), without_id(golden!("client/agent_mcp.json")));
    }

    #[test]
    fn mcp_act_sends_the_golden_sign_in_frame_but_its_id() {
        assert_eq!(sent_but_id(|o| o.mcp_act("a1", McpAction::Auth, "linear")), without_id(golden!("client/agent_mcp_auth.json")));
    }

    #[test]
    fn remote_control_sends_the_golden_frame_but_its_id() {
        assert_eq!(sent_but_id(|o| assert!(o.remote_control("a1", true))), without_id(golden!("client/agent_remote_control.json")));
    }
}
