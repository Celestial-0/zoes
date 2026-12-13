use crate::{Event, Outbox};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const PREFIX: &str = "machine-read:";
pub const TERMINAL_CAP: &str = "terminal.v1";
pub const UPDATE: &str = "Update Zoes on this machine to start sessions and set up projects";

#[derive(Clone, Debug, Deserialize)]
pub struct Branch {
    pub name: String,
    pub at: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub provider: String,
    pub name: String,
    pub signed_in: bool,
    pub is_default: bool,
    pub email: String,
    pub plan: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Terminal {
    pub id: String,
    pub cwd: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub local_id: String,
    #[serde(default)]
    pub agent_id: String,
    #[serde(default)]
    pub exited: bool,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub enum Reply {
    #[serde(rename = "terminal.list")]
    Terminals {
        #[serde(default)]
        id: String,
        terminals: Vec<Terminal>,
    },
    #[serde(rename = "branch.list")]
    Branches {
        id: String,
        #[serde(default)]
        current: String,
        local: Vec<Branch>,
        remote: Vec<Branch>,
    },
    #[serde(rename = "account.list")]
    Accounts { id: String, accounts: Vec<Account> },
    #[serde(rename = "error")]
    Failed { id: String, message: String },
}

impl Reply {
    fn id(&self) -> &str {
        match self {
            Self::Terminals { id, .. } | Self::Branches { id, .. } | Self::Accounts { id, .. } | Self::Failed { id, .. } => id,
        }
    }
}

pub(super) fn decode(kind: &str, raw: &str) -> Option<Event> {
    if !matches!(kind, "branch.list" | "account.list" | "terminal.list" | "error") {
        return None;
    }
    let reply: Reply = serde_json::from_str(raw).ok()?;
    (reply.id().starts_with(PREFIX) || matches!(reply, Reply::Terminals { .. })).then_some(Event::Workspace(reply))
}

#[derive(Default)]
struct State {
    caps: Vec<String>,
    scopes: Vec<String>,
    pending: HashMap<String, mpsc::Sender<Reply>>,
}

#[derive(Clone)]
pub struct Direct {
    outbox: Outbox,
    state: Arc<Mutex<State>>,
}

impl Direct {
    pub fn new(outbox: Outbox) -> Self {
        Self { outbox, state: Arc::default() }
    }

    pub fn connected(&self, caps: &[String], scopes: &[String]) {
        let mut state = self.state.lock().expect("poisoned");
        state.caps = caps.to_vec();
        state.scopes = scopes.to_vec();
    }

    pub fn terminals(&self) {
        if self.state.lock().expect("poisoned").caps.iter().any(|c| c == TERMINAL_CAP) {
            _ = self.outbox.0.send(json!({"type":"terminal.list","id":"machine-terminals"}));
        }
    }

    pub fn close_terminal(&self, terminal: &str) {
        _ = self.outbox.0.send(json!({"type":"terminal.close","id":crate::request_id(),"terminalId":terminal}));
    }

    pub fn note(&self, has_project: bool) -> Option<&'static str> {
        let state = self.state.lock().expect("poisoned");
        if !state.scopes.iter().any(|s| s == "owner") {
            return Some("This connection can't start sessions or set up projects. Reconnect this machine with your Zoes Cloud account.");
        }
        let has = |cap| state.caps.iter().any(|c| c == cap);
        (!has("workspace.v1") || !has(TERMINAL_CAP) || !has_project && !has(crate::setup::SETUP_CAP)).then_some(UPDATE)
    }

    pub fn answer(&self, reply: Reply) {
        let pending = self.state.lock().expect("poisoned").pending.remove(reply.id());
        if let Some(tx) = pending {
            _ = tx.send(reply);
        }
    }

    pub fn disconnected(&self) {
        let mut state = self.state.lock().expect("poisoned");
        state.caps.clear();
        state.scopes.clear();
        for (id, tx) in state.pending.drain() {
            _ = tx.send(Reply::Failed { id, message: "The machine disconnected".into() });
        }
    }

    pub fn read(&self, kind: &str, tree: &str) -> Result<Reply, String> {
        if let Some(note) = self.note(true) {
            return Err(note.into());
        }
        let id = format!("{PREFIX}{}", crate::request_id());
        let (tx, rx) = mpsc::channel();
        self.state.lock().expect("poisoned").pending.insert(id.clone(), tx);
        let mut message = json!({"type":kind,"id":id});
        if kind == "branch.list" {
            message["tree"] = tree.into();
        }
        let sent = self.outbox.0.send(message);
        let reply = if sent.is_ok() { rx.recv_timeout(Duration::from_secs(15)).map_err(|e| e.to_string()) } else { Err("The machine disconnected".into()) };
        self.state.lock().expect("poisoned").pending.remove(&id);
        match reply? {
            Reply::Failed { message, .. } => Err(message),
            reply => Ok(reply),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_a_terminal_sends_the_existing_wire_request_over_the_direct_link() {
        let (tx, rx) = mpsc::channel();
        let direct = Direct::new(tx.into());
        direct.close_terminal("t1");
        let mut sent = rx.try_recv().unwrap();
        assert!(!sent["id"].as_str().unwrap().is_empty());
        sent["id"] = "tx".into();
        let golden = include_str!("../../../../pocketd/internal/proto/testdata/golden/client/terminal_close.json");
        assert_eq!(sent, serde_json::from_str::<serde_json::Value>(golden).unwrap());
    }

    #[test]
    fn a_cloud_machine_without_workspace_or_setup_support_shows_an_update_note() {
        let (tx, rx) = mpsc::channel();
        let direct = Direct::new(tx.into());
        direct.connected(&[], &["owner".into()]);
        assert_eq!(direct.note(true), Some(UPDATE));
        assert!(direct.read("branch.list", "/app").is_err());
        assert!(rx.try_recv().is_err());
        direct.connected(&["workspace.v1".into(), TERMINAL_CAP.into()], &["owner".into()]);
        assert_eq!(direct.note(false), Some(UPDATE));
        assert_eq!(direct.note(true), None);
    }

    #[test]
    fn workspace_replies_use_the_existing_branch_and_account_wire() {
        let branch = include_str!("../../../../pocketd/internal/proto/testdata/golden/server/branch_list.json").replace("\"bl\"", "\"machine-read:bl\"");
        assert!(matches!(decode("branch.list", &branch), Some(Event::Workspace(Reply::Branches { current, .. })) if current == "main"));
        let accounts = include_str!("../../../../pocketd/internal/proto/testdata/golden/server/account_list.json").replace("\"al\"", "\"machine-read:al\"");
        assert!(
            matches!(decode("account.list", &accounts), Some(Event::Workspace(Reply::Accounts { accounts, .. })) if accounts[0].signed_in && !accounts[1].signed_in)
        );
    }
    #[test]
    fn a_detached_checkout_decodes_with_an_empty_current_branch() {
        let raw = include_str!("../../../../pocketd/internal/proto/testdata/golden/server/branch_list_detached.json").replace("\"bl\"", "\"machine-read:bl\"");
        let Some(Event::Workspace(Reply::Branches { current, local, remote, .. })) = decode("branch.list", &raw) else {
            panic!("detached branch list was not decoded");
        };
        assert!(current.is_empty());
        assert!(local.is_empty());
        assert!(remote.is_empty());
    }

    #[test]
    fn losing_the_cloud_link_settles_its_pending_reads_and_clears_its_capabilities() {
        let (tx, rx) = mpsc::channel();
        let direct = Direct::new(tx.into());
        direct.connected(&["workspace.v1".into(), TERMINAL_CAP.into()], &["owner".into()]);
        let client = direct.clone();
        let read = std::thread::spawn(move || client.read("account.list", ""));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        direct.disconnected();
        assert_eq!(read.join().unwrap().unwrap_err(), "The machine disconnected");
        assert!(direct.note(true).is_some());
    }

    #[test]
    fn a_connection_without_owner_access_cannot_send_start_prerequisites() {
        let (tx, rx) = mpsc::channel();
        let direct = Direct::new(tx.into());
        direct.connected(&["workspace.v1".into(), crate::setup::SETUP_CAP.into()], &["observe".into()]);
        assert!(direct.note(false).unwrap().contains("Reconnect"));
        assert!(direct.read("account.list", "").is_err());
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn terminal_lists_decode_the_existing_golden_without_a_request_id() {
        let raw = include_str!("../../../../pocketd/internal/proto/testdata/golden/server/terminal_list.json");
        assert!(matches!(decode("terminal.list", raw), Some(Event::Workspace(Reply::Terminals { terminals, .. })) if !terminals.is_empty()));
    }
}
