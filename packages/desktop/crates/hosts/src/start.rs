use agents::workspace::{Direct, Reply};
use std::collections::HashSet;
use std::time::Duration;

#[derive(Clone)]
pub struct Branches {
    pub current: String,
    pub branches: Vec<(String, Option<i64>)>,
    pub remote: Vec<String>,
    pub taken: HashSet<String>,
}

#[derive(Clone)]
pub enum Client {
    Socket(Option<crate::Host>),
    Cloud(Direct),
}

impl Client {
    pub fn for_machine(machine: Option<&str>, direct: Option<Direct>, hosts: &[crate::Host]) -> Result<Self, String> {
        if let Some(direct) = direct {
            return Ok(Self::Cloud(direct));
        }
        match machine {
            None => Ok(Self::Socket(None)),
            Some(id) => hosts.iter().find(|h| h.id == id).cloned().map(|h| Self::Socket(Some(h))).ok_or_else(|| "The machine disconnected".into()),
        }
    }

    pub fn branches(&self, key: &str, folders: &str) -> Result<Branches, String> {
        let (current, branches, remote) = match self {
            Self::Cloud(direct) => {
                let Reply::Branches { current, local, remote, .. } = direct.read("branch.list", crate::split(key).1)? else {
                    return Err("Unexpected branch reply".into());
                };
                let remote = git::remote_branch_names(local.iter().map(|b| b.name.as_str()), remote.into_iter().map(|b| b.name));
                (current, local.into_iter().map(|b| (b.name, b.at)).collect(), remote)
            }
            Self::Socket(_) => {
                let runner = crate::runner_for(key);
                let current = git::read(&runner, key, true).map(|r| r.branch).unwrap_or_default();
                (current, git::dated_branches(&runner, key), git::remote_branches(&runner, key))
            }
        };
        let folders = matches!(self, Self::Socket(None))
            .then(|| std::fs::read_dir(folders))
            .into_iter()
            .flatten()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok());
        let taken = taken_names(&branches, &remote, folders);
        Ok(Branches { current, branches, remote, taken })
    }

    pub fn accounts(&self, usage: bool) -> Result<daemon::Msg, String> {
        match self {
            Self::Cloud(direct) => {
                let Reply::Accounts { accounts, .. } = direct.read("account.list", "")? else { return Err("Unexpected account reply".into()) };
                Ok(daemon::Msg {
                    accounts: accounts
                        .into_iter()
                        .map(|a| daemon::Account {
                            id: a.id,
                            provider: a.provider,
                            label: a.name,
                            email: a.email,
                            plan: a.plan,
                            signed_in: a.signed_in,
                            default: a.is_default,
                            ..Default::default()
                        })
                        .collect(),
                    ..Default::default()
                })
            }
            Self::Socket(host) => {
                let endpoint = host.as_ref().map_or_else(daemon::Endpoint::own, crate::Host::endpoint);
                daemon::request_to(&endpoint, &serde_json::json!({"op":if usage { "accounts.usage" } else { "accounts" }}), Duration::from_secs(15))
            }
        }
    }
}

pub fn terminal_list(terminals: Vec<agents::workspace::Terminal>, agents: &[agents::Summary], host: &str) -> daemon::Msg {
    let items = terminals
        .into_iter()
        .filter(|t| !t.exited)
        .map(|t| {
            let agent = agents.iter().find(|a| a.id == crate::session::tag(host, &t.agent_id));
            daemon::Info { id: t.id, cwd: t.cwd, local: t.local_id, cmd: agent.map_or(t.title, |a| a.provider.clone()), ..Default::default() }
        })
        .collect();
    daemon::Msg { ev: "terminals".into(), items, ..Default::default() }
}

pub fn taken_names(branches: &[(String, Option<i64>)], remote: &[String], folders: impl Iterator<Item = String>) -> HashSet<String> {
    branches.iter().map(|(b, _)| b.clone()).chain(remote.iter().cloned()).chain(folders).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::mpsc::channel;

    #[test]
    fn cloud_reads_use_the_direct_link_and_keep_ssh_on_its_socket() {
        let (tx, rx) = channel();
        let direct = agents::workspace::Direct::new(tx.into());
        let cloud = Client::for_machine(Some("cloud"), Some(direct.clone()), &[]).unwrap();
        let host = crate::Host {
            id: "ssh".into(),
            name: "SSH".into(),
            target: crate::Target::alias("ssh"),
            windows: false,
            boat: None,
            socket: "/tmp/ssh.sock".into(),
        };
        assert!(matches!(Client::for_machine(Some("ssh"), None, &[host]).unwrap(), Client::Socket(Some(_))));
        assert!(Client::for_machine(Some("cloud"), None, &[]).is_err());
        direct.connected(&["workspace.v1".into(), agents::workspace::TERMINAL_CAP.into()], &["owner".into()]);
        let read = std::thread::spawn(move || cloud.branches("//cloud/home/dev/app", "unused"));
        let sent = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        assert_eq!(sent["type"], "branch.list");
        assert_eq!(sent["tree"], "/home/dev/app");
        direct.answer(
            serde_json::from_value(json!({"type":"branch.list", "id":sent["id"], "current":"main", "local":[{"name":"main","at":123}], "remote":[]})).unwrap(),
        );
        assert_eq!(read.join().unwrap().unwrap().current, "main");
    }
    #[test]
    fn cloud_remote_branches_use_origin_names_without_local_twins() {
        let (tx, rx) = channel();
        let direct = Direct::new(tx.into());
        direct.connected(&["workspace.v1".into(), agents::workspace::TERMINAL_CAP.into()], &["owner".into()]);
        let client = Client::Cloud(direct.clone());
        let read = std::thread::spawn(move || client.branches("//cloud/home/dev/app", "unused"));
        let sent = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        direct.answer(
            serde_json::from_value(json!({
                "type":"branch.list", "id":sent["id"], "current":"main",
                "local":[{"name":"main","at":123}],
                "remote":[
                    {"name":"origin/HEAD"}, {"name":"origin/main"}, {"name":"origin/calm-lynx"},
                    {"name":"upstream/other"}, {"name":"origin/feat/nested"}
                ]
            }))
            .unwrap(),
        );
        let branches = read.join().unwrap().unwrap();
        assert_eq!(branches.remote, ["calm-lynx", "feat/nested"]);
        assert_eq!(branches.branches, [("main".into(), Some(123))]);
        assert_eq!(branches.taken, ["main", "calm-lynx", "feat/nested"].map(String::from).into());
    }

    #[test]
    fn cloud_launch_and_setup_never_reach_this_mac_or_an_ssh_machine() {
        let (local, here) = channel();
        let (ssh, there) = channel();
        let (cloud, direct) = channel();
        let out = crate::session::Outboxes::new(local.into());
        out.add("ssh", ssh.into());
        out.add("cloud", cloud.into());
        let request = out.create(json!({"project":"//cloud/home/dev/app","checkout":{"worktree":"//cloud/home/dev/app"},"provider":"claude"})).unwrap();
        assert!(request.starts_with("cloud/"));
        assert!(out.project_setup("cloud", "setup", "git@github.com:me/app.git", "~/code/app", "main", None, None));
        let start = direct.recv().unwrap();
        assert_eq!(start["type"], "agent.create");
        assert_eq!(start["spec"]["project"], "/home/dev/app");
        assert_eq!(start["spec"]["checkout"]["worktree"], "/home/dev/app");
        assert_eq!(
            direct.recv().unwrap(),
            json!({"type":"project.setup","id":"setup","requestId":"setup","origin":"git@github.com:me/app.git","path":"~/code/app","branch":"main"})
        );
        assert!(here.try_recv().is_err());
        assert!(there.try_recv().is_err());
    }

    #[test]
    fn cloud_account_state_comes_from_that_machines_websocket() {
        let (tx, rx) = channel();
        let direct = Direct::new(tx.into());
        direct.connected(&["workspace.v1".into(), agents::workspace::TERMINAL_CAP.into()], &["owner".into()]);
        let client = Client::Cloud(direct.clone());
        let read = std::thread::spawn(move || client.accounts(false));
        let sent = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(sent["type"], "account.list");
        assert!(sent.get("tree").is_none());
        direct.answer(
            serde_json::from_value(
                json!({"type":"account.list","id":sent["id"],"accounts":[{"id":"builtin","provider":"claude","name":"Cloud login","signedIn":false}]}),
            )
            .unwrap(),
        );
        let accounts = read.join().unwrap().unwrap().accounts;
        assert_eq!(accounts[0].label, "Cloud login");
        assert!(!accounts[0].signed_in);
    }
    #[cfg(unix)]
    #[test]
    fn ssh_accounts_use_that_hosts_forwarded_socket() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixListener;
        let path = std::env::temp_dir().join(format!("cloud-start-{}.sock", agents::request_id()));
        let listener = UnixListener::bind(&path).unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            assert_eq!(serde_json::from_str::<serde_json::Value>(&line).unwrap(), json!({"op":"accounts"}));
            writeln!(&stream, "{}", json!({"ev":"accounts","accounts":[{"id":"builtin","provider":"claude","signedIn":true}]})).unwrap();
        });
        let host = crate::Host { id: "ssh".into(), name: "SSH".into(), target: crate::Target::alias("ssh"), windows: false, boat: None, socket: path.clone() };
        let client = Client::for_machine(Some("ssh"), None, &[host]).unwrap();
        assert!(client.accounts(false).unwrap().accounts[0].signed_in);
        server.join().unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn cloud_terminal_lists_feed_session_records_without_a_daemon_connection() {
        let terminals = serde_json::from_value(json!([{"id":"term","cwd":"/home/dev/app","cols":120,"rows":36,"localId":"local","agentId":"agent"}])).unwrap();
        let agents = [agents::Summary { id: "cloud/agent".into(), terminal_id: "cloud/term".into(), provider: "claude".into(), ..Default::default() }];
        let mut message = terminal_list(terminals, &agents, "cloud");
        crate::session::tag_msg("cloud", &mut message);
        assert_eq!(message.ev, "terminals");
        assert_eq!(message.items[0].id, "cloud/term");
        assert_eq!(message.items[0].cwd, "//cloud/home/dev/app");
        assert_eq!(message.items[0].local, "cloud/local");
        assert_eq!(message.items[0].cmd, "claude");
    }
}
