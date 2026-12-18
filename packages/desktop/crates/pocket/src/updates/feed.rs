//! Updates off macOS: a thread polls the release feed, then downloads, checks and stages what's new; the app puts it in
//! place when it next quits or restarts.
use super::Event;
use futures::channel::mpsc::UnboundedSender;
use gpui_kit::App;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The first look waits out the launch's own work.
const FIRST_CHECK: Duration = Duration::from_secs(60);

enum Command {
    Check,
    Every(Duration),
}

/// A downloaded, verified release: on Linux its unpacked `Zoes` folder, on Windows its setup.
struct Staged {
    version: String,
    path: PathBuf,
}

/// What one look at the feed came to.
enum Found {
    Newest,
    Staged(String),
    AlreadyStaged(String),
    /// A newer release this copy can't install over itself, as when its folder belongs to root.
    CantInstall(String, String),
}

pub struct Feed {
    commands: mpsc::Sender<Command>,
    staged: Arc<Mutex<Option<Staged>>>,
    /// The app's folder: the executable's, captured before a swap moves it.
    install: PathBuf,
    /// "Restart to update" was pressed, so the swap at exit happens even with automatic installs off.
    #[cfg_attr(windows, expect(dead_code, reason = "Windows installs through its setup, never at exit"))]
    restart_asked: Cell<bool>,
}

impl Feed {
    /// `None` where releases have no build for this machine, and in a build with no version to compare.
    pub fn start(tx: UnboundedSender<Event>) -> Option<Self> {
        let target = updater::TARGET?;
        if !updater::newer(channel::version(), "0.0.0") {
            return None;
        }
        let install = std::env::current_exe().ok()?.parent()?.to_path_buf();
        let work = updater::work_dir(&install)?;
        let (commands, rx) = mpsc::channel();
        let staged = Arc::new(Mutex::new(None));
        let worker = Worker { target, install: install.clone(), work, tx, staged: staged.clone(), warned: None };
        std::thread::Builder::new().name("updates".into()).spawn(move || worker.run(rx)).ok()?;
        Some(Self { commands, staged, install, restart_asked: Cell::new(false) })
    }

    pub fn check(&self) {
        let _ = self.commands.send(Command::Check);
    }

    /// Installing at quit follows the setting itself, read then (`at_exit`).
    pub fn configure(&self, _automatic: bool, interval_secs: f64) {
        let _ = self.commands.send(Command::Every(Duration::from_secs_f64(interval_secs)));
    }

    /// Restarts on the staged release: the swap happens at exit, then the app opens from the same folder.
    #[cfg(not(windows))]
    pub fn install(&self, cx: &mut App) -> Result<(), String> {
        if self.staged.lock().map_err(|e| e.to_string())?.is_none() {
            return Ok(());
        }
        self.restart_asked.set(true);
        cx.set_restart_path(self.install.join("pocket-desktop"));
        cx.restart();
        Ok(())
    }

    /// Quits into the staged setup, which closes pocketd, installs, and opens the app again.
    #[cfg(windows)]
    pub fn install(&self, cx: &mut App) -> Result<(), String> {
        let mut staged = self.staged.lock().map_err(|e| e.to_string())?;
        let Some(setup) = staged.as_ref() else { return Ok(()) };
        updater::run_setup(&setup.path)?;
        staged.take();
        cx.quit();
        Ok(())
    }

    /// Swaps the staged release in as the app quits, when asked to or when updates install automatically.
    #[cfg(not(windows))]
    pub fn at_exit(&self, automatic: bool) {
        if !(automatic || self.restart_asked.get()) {
            return;
        }
        let Some(staged) = self.staged.lock().ok().and_then(|mut s| s.take()) else { return };
        let Some(work) = updater::work_dir(&self.install) else { return };
        if let Err(e) = updater::swap(&staged.path, &self.install, &work) {
            eprintln!("updates: installing {}: {e}", staged.version);
        }
    }
}

struct Worker {
    target: &'static str,
    install: PathBuf,
    work: PathBuf,
    tx: UnboundedSender<Event>,
    staged: Arc<Mutex<Option<Staged>>>,
    /// The release last reported as one this copy can't install, so the toast shows once.
    warned: Option<String>,
}

impl Worker {
    fn run(mut self, rx: mpsc::Receiver<Command>) {
        // What a previous run left: the folder a swap replaced, or a download it never installed.
        let _ = std::fs::remove_dir_all(&self.work);
        let mut every = Duration::from_secs(6 * 3600);
        let mut last = None::<Instant>;
        let mut next = Instant::now() + FIRST_CHECK;
        loop {
            let asked = match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(Command::Check) => true,
                Ok(Command::Every(d)) => {
                    every = d;
                    next = last.map_or(next, |l| l + every);
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let found = self.look();
            last = Some(Instant::now());
            next = Instant::now() + every;
            if let Some(event) = self.report(found, asked) {
                let _ = self.tx.unbounded_send(event);
            }
        }
    }

    fn look(&self) -> Result<Found, String> {
        let release = updater::latest(self.target)?;
        let version = release.version.clone();
        if !updater::newer(&version, channel::version()) {
            return Ok(Found::Newest);
        }
        if self.staged.lock().map_err(|e| e.to_string())?.as_ref().is_some_and(|s| s.version == version) {
            return Ok(Found::AlreadyStaged(version));
        }
        if let Err(e) = updater::prepare(&self.install, &self.work) {
            return Ok(Found::CantInstall(version, e));
        }
        let path = stage(&updater::download(&release, &self.work)?, &self.work, &version)?;
        *self.staged.lock().map_err(|e| e.to_string())? = Some(Staged { version: version.clone(), path });
        Ok(Found::Staged(version))
    }

    /// What the app hears of a look. A look the user didn't ask for stays quiet unless there's something to do.
    fn report(&mut self, found: Result<Found, String>, asked: bool) -> Option<Event> {
        match found {
            Ok(Found::Staged(version)) => Some(Event::Ready(version)),
            Ok(Found::Newest) => asked.then(|| Event::Told(format!("Zoes {} is up to date", channel::version()))),
            Ok(Found::AlreadyStaged(version)) => asked.then(|| Event::Told(format!("Zoes {version} is ready to install"))),
            Ok(Found::CantInstall(version, why)) => {
                let first = self.warned.replace(version.clone()).as_ref() != Some(&version);
                (asked || first).then(|| Event::Failed(cant_install(&version, &self.install, &why)))
            }
            Err(e) if asked => Some(Event::Failed(format!("Couldn't check for updates: {e}"))),
            Err(e) => {
                eprintln!("updates: {e}");
                None
            }
        }
    }
}

fn cant_install(version: &str, install: &Path, why: &str) -> String {
    format!("Zoes {version} is out, but it can't install into {} ({why}). Download it from zoes.dev", install.display())
}

/// On Linux the archive unpacks next to the app when it arrives, so quitting only has to rename; Windows runs the setup as is.
fn stage(download: &Path, work: &Path, version: &str) -> Result<PathBuf, String> {
    if cfg!(windows) {
        return Ok(download.to_path_buf());
    }
    let app = updater::unpack(download, work, version);
    let _ = std::fs::remove_file(download);
    app
}

#[cfg(test)]
mod tests {
    use super::{Event, Found, Worker};
    use std::path::PathBuf;

    fn worker() -> Worker {
        let (tx, _) = futures::channel::mpsc::unbounded();
        Worker {
            target: "linux-amd64",
            install: PathBuf::from("/opt/Zoes"),
            work: PathBuf::from("/opt/.zoes-update"),
            tx,
            staged: Default::default(),
            warned: None,
        }
    }

    fn said(event: Option<Event>) -> Option<String> {
        event.map(|e| match e {
            Event::Ready(v) => format!("ready {v}"),
            Event::Told(t) => format!("told {t}"),
            Event::Failed(t) => format!("failed {t}"),
        })
    }

    #[test]
    fn a_look_nobody_asked_for_speaks_only_of_an_update() {
        let mut w = worker();
        assert_eq!(said(w.report(Ok(Found::Newest), false)), None);
        assert_eq!(said(w.report(Ok(Found::AlreadyStaged("0.3.0".into())), false)), None);
        assert_eq!(said(w.report(Err("offline".into()), false)), None);
        assert_eq!(said(w.report(Ok(Found::Staged("0.3.0".into())), false)), Some("ready 0.3.0".into()));
    }

    #[test]
    fn check_now_always_answers() {
        let mut w = worker();
        assert!(said(w.report(Ok(Found::Newest), true)).unwrap().starts_with("told Zoes "));
        assert_eq!(said(w.report(Ok(Found::AlreadyStaged("0.3.0".into())), true)), Some("told Zoes 0.3.0 is ready to install".into()));
        assert_eq!(said(w.report(Err("offline".into()), true)), Some("failed Couldn't check for updates: offline".into()));
    }

    #[test]
    fn a_release_this_copy_cant_install_is_reported_once_unless_asked_again() {
        let mut w = worker();
        let cant = |v: &str| Ok(Found::CantInstall(v.into(), "Permission denied".into()));
        assert_eq!(
            said(w.report(cant("0.3.0"), false)),
            Some("failed Zoes 0.3.0 is out, but it can't install into /opt/Zoes (Permission denied). Download it from zoes.dev".into())
        );
        assert_eq!(said(w.report(cant("0.3.0"), false)), None);
        assert!(said(w.report(cant("0.3.0"), true)).is_some());
        assert!(said(w.report(cant("0.4.0"), false)).is_some());
    }
}
