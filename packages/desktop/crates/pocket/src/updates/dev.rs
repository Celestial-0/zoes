//! Zoes Dev's updates: a thread polls main's newest CI build, then downloads, checks and unpacks it; the app swaps it in,
//! with its pocketd, when it next quits or restarts.
use super::{Command, Event};
use futures::channel::mpsc::UnboundedSender;
use gpui_kit::App;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const APP: &str = "Zoes Dev.app";

/// A downloaded, verified build, unpacked to a folder holding `Zoes Dev.app` and `pocketd`.
struct Staged {
    commit: String,
    dir: PathBuf,
}

/// What one look at main's newest build came to.
enum Found {
    Newest,
    /// Main went back to the running commit, so the build staged before is gone.
    Withdrawn,
    Staged(String),
    AlreadyStaged(String),
}

pub struct Dev {
    commands: mpsc::Sender<Command>,
    staged: Arc<Mutex<Option<Staged>>>,
    app: PathBuf,
    /// "Restart to update" was pressed, so the swap at exit happens even with automatic installs off.
    restart_asked: Cell<bool>,
}

impl Dev {
    /// `None` when the app isn't running from a bundle.
    pub fn start(commit: &'static str, tx: UnboundedSender<Event>) -> Option<Self> {
        let app = std::env::current_exe().ok()?.ancestors().nth(3).filter(|p| p.extension().is_some_and(|e| e == "app"))?.to_path_buf();
        let work = updater::work_dir(&app)?;
        let (commands, rx) = mpsc::channel();
        let staged = Arc::new(Mutex::new(None));
        let worker = Worker { commit, app: app.clone(), work, tx, staged: staged.clone() };
        std::thread::Builder::new().name("updates".into()).spawn(move || worker.run(rx)).ok()?;
        Some(Self { commands, staged, app, restart_asked: Cell::new(false) })
    }

    pub fn check(&self) {
        let _ = self.commands.send(Command::Check);
    }

    /// Installing at quit follows the setting itself, read then (`at_exit`).
    pub fn configure(&self, _automatic: bool, interval_secs: f64) {
        let _ = self.commands.send(Command::Every(Duration::from_secs_f64(interval_secs)));
    }

    /// Restarts on the staged build: the swap happens at exit, then the app opens from the same bundle.
    pub fn install(&self, cx: &mut App) {
        if self.staged.lock().is_ok_and(|s| s.is_some()) {
            self.restart_asked.set(true);
            cx.restart();
        }
    }

    /// Swaps the staged build in as the app quits, when asked to or when updates install automatically.
    pub fn at_exit(&self, automatic: bool) {
        if !(automatic || self.restart_asked.get()) {
            return;
        }
        let Some(staged) = self.staged.lock().ok().and_then(|mut s| s.take()) else { return };
        let Some(work) = updater::work_dir(&self.app) else { return };
        // pocketd first: if the app's swap then fails, the old app finds the build again on its next look and retries both.
        if let Err(e) = replace_daemon(&staged.dir.join("pocketd")).and_then(|()| updater::swap(&staged.dir.join(APP), &self.app, &work)) {
            eprintln!("updates: installing {}: {e}", staged.commit);
        }
    }
}

struct Worker {
    commit: &'static str,
    app: PathBuf,
    work: PathBuf,
    tx: UnboundedSender<Event>,
    staged: Arc<Mutex<Option<Staged>>>,
}

impl Worker {
    fn run(self, rx: mpsc::Receiver<Command>) {
        // What a previous run left: the bundle a swap replaced, or a download it never installed.
        let _ = std::fs::remove_dir_all(&self.work);
        super::poll(rx, |asked| {
            let found = self.look();
            if let Some(event) = report(found, asked) {
                let _ = self.tx.unbounded_send(event);
            }
        });
    }

    fn look(&self) -> Result<Found, String> {
        let build = updater::dev_latest()?;
        let commit = short(&build.commit).to_string();
        if build.commit == self.commit {
            return Ok(if self.unstage(None)? { Found::Withdrawn } else { Found::Newest });
        }
        if self.staged.lock().map_err(|e| e.to_string())?.as_ref().is_some_and(|s| s.commit == build.commit) {
            return Ok(Found::AlreadyStaged(commit));
        }
        updater::prepare(&self.app, &self.work)?;
        let zip = updater::dev_download(&build, &self.work)?;
        let dir = unpack(&zip, &self.work.join(&build.commit));
        let _ = std::fs::remove_file(&zip);
        self.unstage(Some(Staged { commit: build.commit, dir: dir? }))?;
        Ok(Found::Staged(commit))
    }

    /// Stages `next` in place of the build staged before, whose folder goes; says whether there was one.
    fn unstage(&self, next: Option<Staged>) -> Result<bool, String> {
        let old = std::mem::replace(&mut *self.staged.lock().map_err(|e| e.to_string())?, next);
        Ok(old.map(|old| std::fs::remove_dir_all(old.dir)).is_some())
    }
}

/// A look the user didn't ask for stays quiet unless there's something to install.
fn report(found: Result<Found, String>, asked: bool) -> Option<Event> {
    match found {
        Ok(Found::Staged(commit)) => Some(Event::Ready(commit)),
        Ok(Found::Newest) => asked.then(|| Event::Told("Zoes Dev is up to date with main".into())),
        Ok(Found::Withdrawn) => Some(Event::Withdrawn),
        Ok(Found::AlreadyStaged(commit)) => asked.then(|| Event::Told(format!("Zoes Dev {commit} is ready to install"))),
        Err(e) if asked => Some(Event::Failed(format!("Couldn't check for updates: {e}"))),
        Err(e) => {
            eprintln!("updates: {e}");
            None
        }
    }
}

fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// Unpacks the build's zip into `dir`, which then holds `Zoes Dev.app` and `pocketd`.
fn unpack(zip: &Path, dir: &Path) -> Result<PathBuf, String> {
    let _ = std::fs::remove_dir_all(dir);
    let out = std::process::Command::new("ditto").arg("-x").arg("-k").arg(zip).arg(dir).output().map_err(|e| format!("ditto: {e}"))?;
    if !out.status.success() || !dir.join(APP).join("Contents/MacOS/pocket-desktop").is_file() || !dir.join("pocketd").is_file() {
        let _ = std::fs::remove_dir_all(dir);
        return Err(format!("the build didn't unpack to {APP} and pocketd: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(dir.to_path_buf())
}

/// Puts `pocketd` where `scripts/install-dev.sh` installed the Dev service's; the service sees its binary change and
/// upgrades itself. A Dev app whose service runs another pocketd leaves it alone.
fn replace_daemon(pocketd: &Path) -> Result<(), String> {
    let Some(to) = daemon_path().filter(|p| p.is_file()) else { return Ok(()) };
    let part = to.with_extension("new");
    std::fs::copy(pocketd, &part).and_then(|_| std::fs::rename(&part, &to)).map_err(|e| format!("pocketd: {e}"))
}

/// `ZOES_DEV_BIN/pocketd`, as `scripts/install-dev.sh` has it.
fn daemon_path() -> Option<PathBuf> {
    let dir = match std::env::var_os("ZOES_DEV_BIN") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support/Zoes Dev"),
    };
    Some(dir.join("pocketd"))
}

#[cfg(test)]
mod tests {
    use super::{Event, Found, report, unpack};

    fn said(event: Option<Event>) -> Option<String> {
        event.map(|e| match e {
            Event::Ready(v) => format!("ready {v}"),
            Event::Told(t) => format!("told {t}"),
            Event::Failed(t) => format!("failed {t}"),
            Event::Aborted => "aborted".into(),
            Event::Withdrawn => "withdrawn".into(),
        })
    }

    #[test]
    fn a_look_nobody_asked_for_speaks_only_of_a_new_build() {
        assert_eq!(said(report(Ok(Found::Newest), false)), None);
        assert_eq!(said(report(Ok(Found::AlreadyStaged("a1b2c3d".into())), false)), None);
        assert_eq!(said(report(Err("offline".into()), false)), None);
        assert_eq!(said(report(Ok(Found::Staged("a1b2c3d".into())), false)), Some("ready a1b2c3d".into()));
        assert_eq!(said(report(Ok(Found::Withdrawn), false)), Some("withdrawn".into()));
    }

    #[test]
    fn check_now_always_answers() {
        assert_eq!(said(report(Ok(Found::Newest), true)), Some("told Zoes Dev is up to date with main".into()));
        assert_eq!(said(report(Ok(Found::AlreadyStaged("a1b2c3d".into())), true)), Some("told Zoes Dev a1b2c3d is ready to install".into()));
        assert_eq!(said(report(Err("offline".into()), true)), Some("failed Couldn't check for updates: offline".into()));
    }

    #[test]
    fn a_zip_without_the_app_and_pocketd_is_refused() {
        let dir = std::env::temp_dir().join(format!("pocket-dev-unpack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = dir.join("src");
        std::fs::create_dir_all(src.join("Zoes Dev.app/Contents/MacOS")).unwrap();
        std::fs::write(src.join("Zoes Dev.app/Contents/MacOS/pocket-desktop"), "app").unwrap();
        let zip = dir.join("Zoes-Dev.zip");
        assert!(std::process::Command::new("ditto").args(["-c", "-k"]).arg(&src).arg(&zip).status().unwrap().success());
        let out = dir.join("out");
        assert!(unpack(&zip, &out).is_err());
        assert!(!out.exists());

        std::fs::write(src.join("pocketd"), "daemon").unwrap();
        assert!(std::process::Command::new("ditto").args(["-c", "-k"]).arg(&src).arg(&zip).status().unwrap().success());
        assert_eq!(unpack(&zip, &out), Ok(out.clone()));
        assert_eq!(std::fs::read_to_string(out.join("pocketd")).unwrap(), "daemon");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
