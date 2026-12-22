use crate::accounts::{self, Host};
use crate::settings::fields::filter_matches;
use daemon::Account;
use i18n::{t, tf};
use store::LaunchPick;
use theme::provider_name;

/// The machines the Accounts page lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Scope {
    All,
    #[default]
    ThisMac,
    Machine(String),
}

impl Scope {
    pub(super) fn includes(&self, host: &Host) -> bool {
        match self {
            Scope::All => true,
            Scope::ThisMac => host.is_none(),
            Scope::Machine(id) => host.as_deref() == Some(id),
        }
    }

    pub(super) fn of(host: &Host) -> Self {
        host.clone().map_or(Scope::ThisMac, Scope::Machine)
    }

    /// This scope, or all machines once the one it names has left the page.
    pub(super) fn held(&self, machines: &[Mach]) -> Scope {
        if machines.iter().any(|m| self.includes(m.host)) { self.clone() } else { Scope::All }
    }
}

/// A machine and the accounts its pocketd lists.
pub(super) struct Mach<'a> {
    pub host: &'a Host,
    pub title: &'a str,
    pub list: &'a [Account],
}

/// An account on the page, and the machine it's on by its index in the machines.
#[derive(Debug)]
pub(super) struct Row<'a> {
    pub machine: usize,
    pub account: &'a Account,
}

/// Accounts a machine holds that the page counts: not a sign-in still running, nor a duplicate nothing uses.
pub(super) fn count(m: &Mach) -> usize {
    m.list.iter().filter(|a| !a.pending && accounts::on_page(a)).count()
}

/// The rows to draw: each in scope machine's accounts by provider, those that match `query`. A sign-in that ended with an
/// error stays until someone dismisses it, but not while searching, as it has no name to match.
pub(super) fn rows<'a>(machines: &[Mach<'a>], scope: &Scope, query: &str) -> Vec<Row<'a>> {
    let searching = !query.trim().is_empty();
    let all = *scope == Scope::All;
    let mut rows = Vec::new();
    for (machine, m) in machines.iter().enumerate().filter(|(_, m)| scope.includes(m.host)) {
        for provider in LaunchPick::PROVIDERS {
            let of = m.list.iter().filter(|a| a.provider == provider && (a.pending || accounts::on_page(a)));
            for account in of {
                let keep = if account.pending {
                    !searching
                } else {
                    let name = accounts::name(account);
                    let machine_name = if all { m.title } else { "" };
                    filter_matches(query, &[name, &account.email, &account.label, provider_name(provider), machine_name])
                };
                if keep {
                    rows.push(Row { machine, account });
                }
            }
        }
    }
    rows
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", t(if n == 1 { one } else { many }))
}

/// The filter field's hint: what it filters, and where.
pub(super) fn placeholder(machines: &[Mach], scope: &Scope) -> String {
    match scope {
        Scope::All => {
            tf("Filter {} on {}", &[&plural(machines.iter().map(count).sum(), "account", "accounts"), &plural(machines.len(), "machine", "machines")])
        }
        _ => {
            let shown: Vec<&Mach> = machines.iter().filter(|m| scope.includes(m.host)).collect();
            tf("Filter {} on {}", &[&plural(shown.iter().map(|m| count(m)).sum(), "account", "accounts"), shown.first().map_or("", |m| m.title)])
        }
    }
}

/// How many accounts match a search, under the filter; nothing for a blank one or no match.
pub(super) fn match_line(rows: &[Row], machines: &[Mach], scope: &Scope, query: &str) -> Option<String> {
    let found: Vec<&Row> = rows.iter().filter(|r| !r.account.pending).collect();
    if query.trim().is_empty() || found.is_empty() {
        return None;
    }
    let n = if found.len() == 1 { t("1 match").to_string() } else { tf("{} matches", &[&found.len().to_string()]) };
    let on = match scope {
        Scope::All => plural(found.iter().map(|r| r.machine).collect::<std::collections::BTreeSet<_>>().len(), "machine", "machines"),
        _ => machines[found[0].machine].title.to_string(),
    };
    Some(tf("{} on {}", &[&n, &on]))
}

/// The line for a search with no match, where it looked.
pub(super) fn no_match(query: &str, scope: &Scope, machines: &[Mach]) -> String {
    let at = match scope {
        Scope::All => t("on any machine").to_string(),
        _ => tf("on {}", &[machines.iter().find(|m| scope.includes(m.host)).map_or("", |m| m.title)]),
    };
    tf("No account matches \u{201c}{}\u{201d} {}.", &[query.trim(), &at])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(provider: &str, id: &str, email: &str) -> Account {
        Account { id: id.into(), provider: provider.into(), email: email.into(), signed_in: true, ..Default::default() }
    }

    fn names<'a>(rows: &[Row<'a>]) -> Vec<(usize, &'a str)> {
        rows.iter().map(|r| (r.machine, r.account.id.as_str())).collect()
    }

    struct Fleet {
        mac: Vec<Account>,
        devbox: Vec<Account>,
    }

    fn fleet() -> Fleet {
        Fleet {
            mac: vec![
                account("codex", "pro", "lola@gmail.com"),
                account("claude", "builtin", "minh@regask.com"),
                account("claude", "work", "minh@hodfords.com"),
            ],
            devbox: vec![account("claude", "builtin", "dev@regask.com")],
        }
    }

    fn machines<'a>(f: &'a Fleet, mac: &'a Host, devbox: &'a Host) -> Vec<Mach<'a>> {
        vec![Mach { host: mac, title: "This Mac", list: &f.mac }, Mach { host: devbox, title: "devbox", list: &f.devbox }]
    }

    #[test]
    fn rows_run_by_machine_then_agent_in_the_order_agents_are_listed() {
        let (f, mac, devbox) = (fleet(), None, Some("devbox".to_string()));
        let m = machines(&f, &mac, &devbox);
        assert_eq!(names(&rows(&m, &Scope::All, "")), [(0, "builtin"), (0, "work"), (0, "pro"), (1, "builtin")]);
        assert_eq!(names(&rows(&m, &Scope::ThisMac, "")), [(0, "builtin"), (0, "work"), (0, "pro")]);
        assert_eq!(names(&rows(&m, &Scope::Machine("devbox".into()), "")), [(1, "builtin")]);
    }

    #[test]
    fn a_search_matches_every_word_in_the_name_the_agent_or_a_machine_only_when_all_are_shown() {
        let (f, mac, devbox) = (fleet(), None, Some("devbox".to_string()));
        let m = machines(&f, &mac, &devbox);
        assert_eq!(names(&rows(&m, &Scope::All, "codex lola")), [(0, "pro")]);
        assert_eq!(names(&rows(&m, &Scope::All, "claude devbox")), [(1, "builtin")]);
        assert!(rows(&m, &Scope::Machine("devbox".into()), "devbox").is_empty());
        assert!(rows(&m, &Scope::All, "zzz").is_empty());
    }

    #[test]
    fn a_failed_sign_in_shows_until_a_search_starts() {
        let (mut f, mac, devbox) = (fleet(), None, Some("devbox".to_string()));
        f.mac.push(Account { pending: true, signed_in: false, error: "Sign-in ended".into(), ..account("codex", "pending", "") });
        let m = machines(&f, &mac, &devbox);
        assert_eq!(names(&rows(&m, &Scope::ThisMac, "")).last(), Some(&(0, "pending")));
        assert!(!names(&rows(&m, &Scope::ThisMac, "a")).contains(&(0, "pending")));
    }

    #[test]
    fn a_duplicate_login_nothing_uses_is_not_listed_or_counted() {
        let (mut f, mac, devbox) = (fleet(), None, Some("devbox".to_string()));
        f.mac.push(Account { same: "builtin".into(), ..account("claude", "copy", "minh@regask.com") });
        let m = machines(&f, &mac, &devbox);
        assert_eq!(count(&m[0]), 3);
        assert!(!names(&rows(&m, &Scope::All, "")).contains(&(0, "copy")));
    }

    #[test]
    fn the_hint_counts_what_is_shown_and_where() {
        let (f, mac, devbox) = (fleet(), None, Some("devbox".to_string()));
        let m = machines(&f, &mac, &devbox);
        assert_eq!(placeholder(&m, &Scope::All), "Filter 4 accounts on 2 machines");
        assert_eq!(placeholder(&m, &Scope::ThisMac), "Filter 3 accounts on This Mac");
        assert_eq!(placeholder(&m, &Scope::Machine("devbox".into())), "Filter 1 account on devbox");
    }

    #[test]
    fn a_scope_whose_machine_left_falls_back_to_all() {
        let (f, mac, devbox) = (fleet(), None, Some("devbox".to_string()));
        let m = machines(&f, &mac, &devbox);
        assert_eq!(Scope::Machine("gone".into()).held(&m), Scope::All);
        assert_eq!(Scope::Machine("devbox".into()).held(&m), Scope::Machine("devbox".into()));
        assert_eq!(Scope::ThisMac.held(&m), Scope::ThisMac);
    }

    #[test]
    fn the_match_line_counts_matches_and_where_they_are() {
        let (f, mac, devbox) = (fleet(), None, Some("devbox".to_string()));
        let m = machines(&f, &mac, &devbox);
        let line = |scope: &Scope, q: &str| match_line(&rows(&m, scope, q), &m, scope, q);
        assert_eq!(line(&Scope::All, "regask").as_deref(), Some("2 matches on 2 machines"));
        assert_eq!(line(&Scope::ThisMac, "regask").as_deref(), Some("1 match on This Mac"));
        assert_eq!(line(&Scope::All, "zzz"), None);
        assert_eq!(line(&Scope::All, ""), None);
    }

    #[test]
    fn an_empty_search_names_where_it_looked() {
        let (f, mac, devbox) = (fleet(), None, Some("devbox".to_string()));
        let m = machines(&f, &mac, &devbox);
        assert_eq!(no_match("zzz", &Scope::All, &m), "No account matches \u{201c}zzz\u{201d} on any machine.");
        assert_eq!(no_match("zzz ", &Scope::ThisMac, &m), "No account matches \u{201c}zzz\u{201d} on This Mac.");
    }
}
