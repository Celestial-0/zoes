use crate::{Host, run_with};

fn git(host: &dyn Host, cwd: &str, index: Option<&str>, args: &[&str]) -> Result<String, String> {
    let env: Vec<(&str, &str)> = index.map(|i| ("GIT_INDEX_FILE", i)).into_iter().collect();
    let mut argv = vec!["git", "-c", "user.name=Anywhere", "-c", "user.email=handoff@anywhere.local"];
    argv.extend_from_slice(args);
    run_with(host, cwd, &env, &argv)
}

fn current_branch(host: &dyn Host, cwd: &str) -> Result<String, String> {
    // `-q` keeps a detached HEAD silent, so `run` says only that the command failed; any other error is the host's.
    git(host, cwd, None, &["symbolic-ref", "-q", "--short", "HEAD"])
        .map_err(|e| if e.ends_with(" failed") { "This worktree isn’t on a branch".to_string() } else { e })
}

pub fn history(host: &dyn Host, cwd: &str, id: &str) -> Result<(String, Vec<u8>), String> {
    let branch = current_branch(host, cwd)?;
    let dir = format!("{}/handoff", host.shared().map_err(|e| e.to_string())?);
    host.mkdir(&dir).map_err(|e| e.to_string())?;
    let file = format!("{dir}/{id}.history.pack");
    let made =
        git(host, cwd, None, &["bundle", "create", "-q", &file, &format!("refs/heads/{branch}")]).and_then(|_| host.read(&file).map_err(|e| e.to_string()));
    _ = host.remove(&file);
    Ok((branch, made?))
}
