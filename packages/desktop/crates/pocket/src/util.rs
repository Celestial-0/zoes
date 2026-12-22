use crate::fs::fs_at;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use store::ProjectIcon;

pub const LOCAL_ICON: &str = "laptop";
pub const WORKTREE_ICON: &str = "worktree";

pub fn basename(path: &str) -> String {
    folder(path).to_string()
}

/// `basename`, borrowed.
pub fn folder(path: &str) -> &str {
    path.trim_end_matches(std::path::is_separator).rsplit(std::path::is_separator).next().unwrap_or_default()
}

/// "/Users/me/code/app" reads as "~/code/app".
pub fn tilde(path: &str) -> String {
    tilde_in(path, &crate::modals::form::home())
}

/// `tilde` against `home`, another machine's maybe.
pub fn tilde_in(path: &str, home: &str) -> String {
    match path.strip_prefix(home) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with(std::path::is_separator)) => format!("~{rest}"),
        _ => path.to_string(),
    }
}

/// "~/code/app" reads as "/Users/me/code/app" with `home` "/Users/me"; the home may be another machine's.
pub fn untilde_in(path: &str, home: &str) -> String {
    match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(std::path::is_separator) => format!("{home}{rest}"),
        _ => path.to_string(),
    }
}

/// `rel` under `base` with the separator `base` is written with: an agent's folder may be on a unix host while this desktop runs Windows.
pub fn join(base: &str, rel: &str) -> String {
    if base.is_empty() || Path::new(rel).has_root() {
        return Path::new(base).join(rel).to_string_lossy().into_owned();
    }
    let sep = if base.contains('\\') && !base.contains('/') { '\\' } else { '/' };
    format!("{}{sep}{rel}", base.trim_end_matches(sep))
}

/// Two letters for the rail, from the repository's last dash-separated word: "app-android" is AN.
pub fn initials(name: &str) -> String {
    let word = name.rsplit('-').find(|w| !w.is_empty()).unwrap_or(name);
    word.chars().filter(|c| c.is_alphanumeric()).take(2).collect::<String>().to_uppercase()
}

/// A project's tile mark: its icon, else `letters`.
pub fn mark(icon: Option<&ProjectIcon>, letters: String) -> ui::Mark {
    match icon {
        Some(ProjectIcon::Emoji(e)) => ui::Mark::Emoji(e.clone()),
        Some(ProjectIcon::Image(path)) => ui::Mark::Image { path: path.clone(), letters },
        None => ui::Mark::Letters(letters),
    }
}

/// Reads `.gitignore`s up to the repository root, so call it off the UI thread. `None` on a host that isn't connected.
pub fn list_dir(dir: &Path, files: &store::prefs::files::Files) -> Option<Vec<(bool, PathBuf)>> {
    let fs = fs_at(dir);
    match fs {
        crate::fs::Fs::NotConnected => return None,
        crate::fs::Fs::Remote(_) => return Some(fs.list(dir, files).unwrap_or_default()),
        crate::fs::Fs::Local => {}
    }
    let git = files.hide_ignored;
    let walk = ignore::WalkBuilder::new(dir).standard_filters(false).max_depth(Some(1)).parents(git).git_ignore(git).git_exclude(git).git_global(git).build();
    let mut entries: Vec<(bool, PathBuf)> = walk
        .flatten()
        .filter(|e| e.depth() == 1 && files.shows(&e.file_name().to_string_lossy()))
        .map(|e| (e.file_type().is_some_and(|t| t.is_dir()), e.into_path()))
        .collect();
    files.sort(&mut entries);
    Some(entries)
}

/// Listings of `dirs`, leaving out those on a host that isn't connected so the ones shown stay. Call it off the UI thread.
pub fn list_dirs(dirs: Vec<PathBuf>, files: &store::prefs::files::Files) -> HashMap<PathBuf, Vec<(bool, PathBuf)>> {
    dirs.into_iter().filter_map(|d| list_dir(&d, files).map(|l| (d, l))).collect()
}

#[derive(Clone, Debug)]
pub struct TrashItem {
    pub path: PathBuf,
    #[cfg(target_os = "linux")]
    pub original: Option<std::sync::Arc<std::fs::File>>,
}

#[cfg(target_os = "linux")]
impl TrashItem {
    pub fn check_original(&self) -> std::io::Result<()> {
        use std::io::ErrorKind;
        use std::os::unix::fs::MetadataExt;
        let original = self.original.as_ref().ok_or(ErrorKind::NotFound)?.metadata()?;
        let current = self.path.symlink_metadata()?;
        if (current.dev(), current.ino()) != (original.dev(), original.ino()) {
            return Err(ErrorKind::NotFound.into());
        }
        Ok(())
    }
}

/// Returns the Trash item for Undo, `None` if already gone, or `Err` if the move couldn't be confirmed.
pub fn trash_for_undo(path: &Path) -> Result<Option<TrashItem>, ()> {
    if !path.exists() {
        return Ok(None);
    }
    trash(path).map(Some).ok_or(())
}

/// Moves `path` to the Trash. A missing destination doesn't rule out a successful move.
pub fn trash(path: &Path) -> Option<TrashItem> {
    if let crate::fs::Fs::Remote(host) = fs_at(path) {
        return Some(TrashItem {
            path: host.trash(&path.to_string_lossy()).ok()?.into(),
            #[cfg(target_os = "linux")]
            original: None,
        });
    }
    fs_at(path).local().ok()?;
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSFileManager, NSString, NSURL};
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        let mut landed = None;
        NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, Some(&mut landed)).ok()?;
        Some(TrashItem { path: landed?.path()?.to_string().into() })
    }
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{Mode, OFlags, open};
        // Keep the inode alive until Undo expires, even if the Trash is emptied and the name reused.
        let original = open(path, OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty()).ok()?;
        let path = daemon::trash_at(&daemon::sock_path(), path)?;
        let item = TrashItem { path, original: Some(std::sync::Arc::new(original.into())) };
        item.check_original().ok()?;
        Some(item)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = path;
        None
    }
}

/// How long a commit, push or `gh` call on a host gets.
const ON_HOST: std::time::Duration = std::time::Duration::from_secs(120);

/// `daemon::run_login` in `cwd`, on the host holding it when it's a host's.
pub fn run_login(argv: &[&str], cwd: &str, input: &str) -> Result<String, String> {
    let git::Runner::Remote(host) = hosts::runner_for(cwd) else { return daemon::run_login(argv, cwd, input) };
    let out = host.exec(cwd, argv, Some(input.as_bytes()), ON_HOST).map_err(|e| e.to_string())?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
    if out.success() {
        return Ok(text(&out.stdout));
    }
    Err(Some(text(&out.stderr)).filter(|e| !e.is_empty()).unwrap_or_else(|| text(&out.stdout)))
}

/// Whether the labels' language changed since `seen`, which then follows it: an input sets its placeholder once, so its
/// owner sets it again then.
pub(crate) fn language_changed(seen: &mut i18n::Locale) -> bool {
    let now = i18n::current();
    std::mem::replace(seen, now) != now
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn ago(ms: i64, now: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    match minutes_ago(ms, now) {
        0 => i18n::t("now").into(),
        m if m < 60 => i18n::tf("{}m", &[&m.to_string()]),
        m if m < 24 * 60 => i18n::tf("{}h", &[&(m / 60).to_string()]),
        m if m < 48 * 60 => i18n::t("yesterday").into(),
        m => i18n::tf("{}d", &[&(m / (24 * 60)).to_string()]),
    }
}

fn minutes_ago(ms: i64, now: i64) -> i64 {
    (now - ms).max(0) / 60_000
}

/// "12m ago", but "now" and "yesterday" as they are.
pub fn ago_long(ms: i64, now: i64) -> String {
    match (ago(ms, now), minutes_ago(ms, now)) {
        (a, m) if a.is_empty() || m == 0 || (24 * 60..48 * 60).contains(&m) => a,
        (a, _) => i18n::tf("{} ago", &[&a]),
    }
}

/// "1 ticket", "2 tickets".
pub(crate) fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The first line with text in it, trimmed; empty when there is none.
pub fn first_line(s: &str) -> String {
    s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().to_string()
}

/// The items of a virtualized list worth building: those near its viewport, or all of `len` before it has measured one.
pub fn drawn_cards(top: usize, viewport: f32, overdraw: f32, min_card: f32, len: usize) -> Range<usize> {
    if viewport <= 0. {
        return 0..len;
    }
    let reach = ((viewport + 2. * overdraw) / min_card).ceil() as usize + 1;
    top.saturating_sub(reach / 2).min(len)..(top + reach).min(len)
}

#[cfg(test)]
mod tests {
    use super::{ago, ago_long, drawn_cards, first_line, folder, initials, list_dir, mark, tilde, tilde_in, untilde_in};
    use store::ProjectIcon;
    use store::prefs::files::Files;

    #[test]
    fn formats_times_like_the_design() {
        let min = 60_000;
        assert_eq!(ago(0, min), "");
        assert_eq!(ago(1, 30_000), "now");
        assert_eq!(ago(1, 1 + 22 * min), "22m");
        assert_eq!(ago(1, 1 + 3 * 60 * min + 5 * min), "3h");
        assert_eq!(ago(1, 1 + 30 * 60 * min), "yesterday");
        assert_eq!(ago(1, 1 + 72 * 60 * min), "3d");
        assert_eq!(ago_long(1, 1 + 14 * min), "14m ago");
        assert_eq!(ago_long(1, 30_000), "now");
    }

    #[test]
    fn initials_come_from_the_last_word() {
        assert_eq!(initials("app-android"), "AN");
        assert_eq!(initials("cs"), "CS");
        assert_eq!(initials("shared-ui"), "UI");
    }

    #[test]
    fn a_project_icon_replaces_its_letters_and_a_picture_keeps_them_for_when_it_cannot_load() {
        assert_eq!(mark(None, "AN".into()), ui::Mark::Letters("AN".into()));
        assert_eq!(mark(Some(&ProjectIcon::Emoji("🚀".into())), "AN".into()), ui::Mark::Emoji("🚀".into()));
        assert_eq!(mark(Some(&ProjectIcon::Image("/logo.png".into())), "AN".into()), ui::Mark::Image { path: "/logo.png".into(), letters: "AN".into() });
    }

    #[test]
    fn tilde_shortens_home_only() {
        let home = crate::modals::form::home();
        assert_eq!(tilde(&format!("{home}/code/app")), "~/code/app");
        assert_eq!(tilde(&format!("{home}x/app")), format!("{home}x/app"));
    }

    #[test]
    fn tilde_in_shortens_another_machines_home() {
        assert_eq!(tilde_in("/home/dev/code/app", "/home/dev"), "~/code/app");
        assert_eq!(tilde_in("/home/devs/app", "/home/dev"), "/home/devs/app");
        assert_eq!(tilde_in("/home/dev/code", ""), "/home/dev/code");
    }

    #[test]
    fn untilde_expands_only_a_leading_home() {
        assert_eq!(untilde_in("~/code/app", "/home/dev"), "/home/dev/code/app");
        assert_eq!(untilde_in("~x/app", "/home/dev"), "~x/app");
        assert_eq!(untilde_in("/code/~/app", "/home/dev"), "/code/~/app");
    }

    #[test]
    fn the_explorer_leaves_out_what_git_ignores_unless_asked_not_to() {
        let dir = std::env::temp_dir().join(format!("pocket-ignored-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        assert!(std::process::Command::new("git").arg("init").arg("-q").arg(&dir).status().unwrap().success());
        std::fs::write(dir.join(".gitignore"), "target\n*.log\n").unwrap();
        for f in ["a.log", "main.rs", "src/b.log", "src/lib.rs"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let names = |d: &str, files: &Files| {
            list_dir(&dir.join(d), files).unwrap().into_iter().map(|(_, p)| p.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>()
        };
        let shown = Files { hide_ignored: false, ..Files::default() };
        assert_eq!(names("", &Files::default()), ["src", ".gitignore", "main.rs"]);
        assert_eq!(names("src", &Files::default()), ["lib.rs"]);
        assert_eq!(names("", &shown), ["src", "target", ".gitignore", "a.log", "main.rs"]);
        assert_eq!(names("src", &shown), ["b.log", "lib.rs"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_is_the_paths_last_part_even_with_a_trailing_slash() {
        assert_eq!((folder("/w/app-login"), folder("/w/app/"), folder("app")), ("app-login", "app", "app"));
    }

    #[test]
    #[cfg(windows)]
    fn a_windows_path_s_folder_is_its_last_component() {
        assert_eq!((folder(r"C:\w\app-login"), folder(r"C:\w\app\"), super::basename(r"C:\w\app")), ("app-login", "app", "app".to_string()));
    }

    #[test]
    #[cfg(windows)]
    fn tilde_shortens_a_windows_home() {
        assert_eq!(tilde_in(r"C:\Users\me\code\app", r"C:\Users\me"), r"~\code\app");
        assert_eq!(tilde_in(r"C:\Users\mex\app", r"C:\Users\me"), r"C:\Users\mex\app");
        assert_eq!(untilde_in(r"~\code\app", r"C:\Users\me"), r"C:\Users\me\code\app");
    }

    #[test]
    fn first_line_skips_blank_lines() {
        assert_eq!(first_line("\n  Tagged, changelog updated\nmore"), "Tagged, changelog updated");
        assert_eq!(first_line(""), "");
    }

    #[test]
    fn a_column_draws_only_the_cards_near_its_viewport() {
        assert_eq!(drawn_cards(0, 0., 400., 50., 500), 0..500);
        assert_eq!(drawn_cards(0, 800., 400., 50., 500), 0..33);
        assert_eq!(drawn_cards(100, 800., 400., 50., 500), 84..133);
        assert_eq!(drawn_cards(490, 800., 400., 50., 500), 474..500);
        assert_eq!(drawn_cards(0, 800., 400., 50., 0), 0..0);
    }
}
