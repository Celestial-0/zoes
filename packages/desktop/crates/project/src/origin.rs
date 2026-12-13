//! Whether two git origin URLs name one repository.

/// `origin` as git clones it with the GitHub login Boat gives each sandbox: GitHub's SSH forms become HTTPS, any other
/// URL stays as it is.
pub fn https_url(origin: &str) -> String {
    let origin = origin.trim();
    match origin.strip_prefix("git@github.com:").or_else(|| origin.strip_prefix("ssh://git@github.com/")) {
        Some(path) => format!("https://github.com/{}.git", path.trim_end_matches('/').trim_end_matches(".git")),
        None => origin.to_string(),
    }
}

/// The origin URL without what differs between two clones of one repository: a trailing `.git` or `/`, and GitHub's
/// SSH form against its HTTPS one, which is how a Boat machine clones what this Mac cloned over SSH.
pub fn same_origin(a: &str, b: &str) -> bool {
    let norm = |u: &str| https_url(u).trim_end_matches('/').trim_end_matches(".git").to_lowercase();
    norm(a) == norm(b)
}

#[cfg(test)]
mod tests {
    use super::{https_url, same_origin};

    #[test]
    fn github_ssh_origins_become_https_and_others_stay() {
        assert_eq!(https_url("git@github.com:me/app.git"), "https://github.com/me/app.git");
        assert_eq!(https_url("git@github.com:me/app"), "https://github.com/me/app.git");
        assert_eq!(https_url("ssh://git@github.com/me/app"), "https://github.com/me/app.git");
        assert_eq!(https_url("ssh://git@github.com/me/app.git/"), "https://github.com/me/app.git");
        assert_eq!(https_url("https://github.com/me/app"), "https://github.com/me/app");
        assert_eq!(https_url("/srv/origin.git"), "/srv/origin.git");
    }

    #[test]
    fn origins_match_without_a_trailing_git_or_slash() {
        assert!(same_origin("git@github.com:me/app.git", "git@github.com:me/app"));
        assert!(same_origin("https://github.com/Me/App/", "https://github.com/me/app.git"));
        assert!(!same_origin("git@github.com:me/app", "git@github.com:me/api"));
    }

    #[test]
    fn github_ssh_and_https_origins_of_one_repo_match_and_other_hosts_stay_apart() {
        assert!(same_origin("git@github.com:me/app.git", "https://github.com/me/app"));
        assert!(same_origin("ssh://git@github.com/me/app/", "https://github.com/ME/app.git"));
        assert!(!same_origin("git@gitlab.com:me/app", "https://gitlab.com/me/app"));
        assert!(!same_origin("/srv/a.git", "/srv/b.git"));
    }
}
