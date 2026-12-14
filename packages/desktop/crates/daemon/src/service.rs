//! pocketd as a Login Item: the release app registers the LaunchAgent plist it ships.
//! On Linux and Windows the pocketd beside the app installs itself as a service instead (`bundled`).

#[cfg(not(target_os = "macos"))]
mod bundled;

#[cfg(windows)]
pub use bundled::own_token;
#[cfg(not(target_os = "macos"))]
pub use bundled::{add_to_app_menu, bundle_version, open_at_login, open_login_items, register, restart, status};

/// What macOS reports for the bundled agent (`SMAppServiceStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    NotRegistered,
    Enabled,
    /// The user switched it off in Login Items.
    RequiresApproval,
    NotFound,
}

impl Service {
    #[cfg(any(test, target_os = "macos"))]
    fn from_raw(raw: isize) -> Self {
        match raw {
            1 => Self::Enabled,
            2 => Self::RequiresApproval,
            3 => Self::NotFound,
            _ => Self::NotRegistered,
        }
    }
}

/// An agent that never registered reports NotFound as often as NotRegistered.
pub fn should_register(s: Service) -> bool {
    matches!(s, Service::NotRegistered | Service::NotFound)
}

#[cfg(target_os = "macos")]
fn plist() -> String {
    format!("{}.plist", channel::daemon_label())
}

#[cfg(target_os = "macos")]
fn agent(plist: &str) -> objc2::rc::Retained<objc2_service_management::SMAppService> {
    let name = objc2_foundation::NSString::from_str(plist);
    unsafe { objc2_service_management::SMAppService::agentServiceWithPlistName(&name) }
}

/// Blocks on launchd; keep it off the UI thread.
#[cfg(target_os = "macos")]
pub fn status() -> Service {
    Service::from_raw(unsafe { agent(&plist()).status() }.0)
}

/// Blocks on launchd; keep it off the UI thread.
#[cfg(target_os = "macos")]
pub fn register() -> Result<(), String> {
    unsafe { agent(&plist()).registerAndReturnError() }.map_err(|e| e.localizedDescription().to_string())
}

pub fn register_if_needed() {
    let s = status();
    #[cfg(target_os = "macos")]
    let result = if should_register(s) {
        register()
    } else if reregister_on_open(s, job(channel::daemon_label())) {
        reregister()
    } else {
        Ok(())
    };
    #[cfg(not(target_os = "macos"))]
    let result = if should_register(s) { register() } else { Ok(()) };
    if let Err(e) = result {
        eprintln!("pocketd service: {e}");
    }
}

/// What `launchctl print` says about the agent's job.
#[cfg(any(test, target_os = "macos"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Job {
    running: bool,
    spawn_failed: bool,
    /// launchd holds a launch constraint (LWCR) the current code signature may no longer meet, as after a change of signing team.
    stale_constraint: bool,
}

/// macOS can keep reporting an agent Enabled that launchd never loaded, as after a reboot; only registering again loads it.
#[cfg(any(test, target_os = "macos"))]
fn reregister_on_open(s: Service, job: Option<Job>) -> bool {
    s == Service::Enabled && job.is_none_or(|j| j.spawn_failed)
}

#[cfg(any(test, target_os = "macos"))]
impl Job {
    fn parse(print: &str) -> Self {
        let field = |key: &str| print.lines().find_map(|l| l.trim().strip_prefix(key)).map(str::trim);
        let running = field("state = ") == Some("running");
        // launchd reports its own refusal to spawn as EX_CONFIG, with or without a `job state` line.
        let refused = !running && field("last exit code = ").is_some_and(|c| c.starts_with("78:"));
        Self {
            running,
            spawn_failed: field("job state = ") == Some("spawn failed") || refused,
            stale_constraint: field("properties = ").is_some_and(|p| p.split(" | ").any(|f| f == "needs LWCR update")),
        }
    }

    /// A `kickstart` would spawn into the same refusal; only registering again gives launchd a constraint the binary meets.
    fn needs_reregister(self) -> bool {
        self.spawn_failed || self.stale_constraint
    }
}

#[cfg(target_os = "macos")]
fn job(label: &str) -> Option<Job> {
    let uid = unsafe { libc::getuid() };
    let out = std::process::Command::new("launchctl").args(["print", &format!("gui/{uid}/{label}")]).output().ok()?;
    out.status.success().then(|| Job::parse(&String::from_utf8_lossy(&out.stdout)))
}

/// Blocks on launchd; keep it off the UI thread.
#[cfg(target_os = "macos")]
fn reregister() -> Result<(), String> {
    if let Err(e) = unregister(&plist())? {
        eprintln!("pocketd service: unregister: {e}");
    }
    register()
}

/// The outer error is a timeout, with the agent maybe still being torn down; the inner one is launchd's answer.
#[cfg(target_os = "macos")]
fn unregister(plist: &str) -> Result<Result<(), String>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let done = block2::RcBlock::new(move |e: *mut objc2_foundation::NSError| {
        let _ = tx.send(unsafe { e.as_ref() }.map(|e| e.localizedDescription().to_string()));
    });
    // The synchronous unregister returns before launchd reaps the running agent, and registering during that teardown can fail.
    unsafe { agent(plist).unregisterWithCompletionHandler(&done) };
    match rx.recv_timeout(std::time::Duration::from_secs(10)) {
        Ok(e) => Ok(e.map_or(Ok(()), Err)),
        Err(_) => Err("launchd is still stopping the service; try again in a moment".into()),
    }
}

#[cfg(any(test, target_os = "macos"))]
#[derive(Debug, PartialEq, Eq)]
enum Restart {
    Register,
    Reregister,
    Kickstart,
}

/// Only a release app's agent is SMAppService's to register; a dev build's is installed by hand. An agent a failed re-register left unregistered gets registered rather than kickstarted.
/// One macOS reports Enabled but launchd has no job for, as after a reboot, is registered again: launchd can't kickstart a job it never loaded.
#[cfg(any(test, target_os = "macos"))]
fn restart_step(release: bool, s: Service, job: Option<Job>) -> Restart {
    if !release {
        Restart::Kickstart
    } else if should_register(s) {
        Restart::Register
    } else if job.is_some_and(Job::needs_reregister) || (s == Service::Enabled && job.is_none()) {
        Restart::Reregister
    } else {
        Restart::Kickstart
    }
}

/// Restarts the bundled service through launchd; pocketd resumes its agents on the way back.
/// Registers the agent again when launchd refuses to spawn it, rather than leaving the app without a daemon.
#[cfg(target_os = "macos")]
pub fn restart() -> Result<(), String> {
    let (label, release) = (channel::daemon_label(), channel::is_release());
    match restart_step(release, status(), job(label)) {
        Restart::Register => return register(),
        Restart::Reregister => return reregister(),
        Restart::Kickstart => {}
    }
    let uid = unsafe { libc::getuid() };
    let out = std::process::Command::new("launchctl").args(["kickstart", "-k", &format!("gui/{uid}/{label}")]).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    if !release || came_back(label) { Ok(()) } else { reregister() }
}

/// Whether launchd got the job running again, or at least didn't give up on it, within a few seconds of a kickstart.
#[cfg(target_os = "macos")]
fn came_back(label: &str) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match job(label) {
            Some(j) if j.running => return true,
            Some(j) if j.spawn_failed => return false,
            _ if std::time::Instant::now() >= deadline => return true,
            _ => std::thread::sleep(std::time::Duration::from_millis(250)),
        }
    }
}

/// Whether opening at login must register (`Some(true)`) or unregister the app, given what macOS reports. One the user switched off in Login Items stays off.
pub fn login_step(want: bool, s: Service) -> Option<bool> {
    if want { should_register(s).then_some(true) } else { (s == Service::Enabled).then_some(false) }
}

/// Makes the app itself open at login, or not. Blocks on launchd; keep it off the UI thread.
#[cfg(target_os = "macos")]
pub fn open_at_login(on: bool) -> Result<(), String> {
    let app = unsafe { objc2_service_management::SMAppService::mainAppService() };
    let result = match login_step(on, Service::from_raw(unsafe { app.status() }.0)) {
        Some(true) => unsafe { app.registerAndReturnError() },
        Some(false) => unsafe { app.unregisterAndReturnError() },
        None => Ok(()),
    };
    result.map_err(|e| e.localizedDescription().to_string())
}

#[cfg(target_os = "macos")]
pub fn open_login_items() {
    unsafe { objc2_service_management::SMAppService::openSystemSettingsLoginItems() }
}

/// The version of the app bundle on disk, read fresh: an update may have swapped another build in under the running app.
/// Runs `plutil`; keep it off the UI thread.
#[cfg(target_os = "macos")]
pub fn bundle_version() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    plist_version(&exe.parent()?.parent()?.join("Info.plist"))
}

#[cfg(target_os = "macos")]
fn plist_version(plist: &std::path::Path) -> Option<String> {
    let out = crate::command("plutil").args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"]).arg(plist).output().ok()?;
    let version = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !version.is_empty()).then_some(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn the_bundle_version_is_read_from_the_info_plist_on_disk() {
        let dir = std::env::temp_dir().join(format!("bundle-version-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let plist = dir.join("Info.plist");
        std::fs::write(
            &plist,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>0.1.61</string></dict></plist>"#,
        )
        .unwrap();
        let read = plist_version(&plist);
        let missing = plist_version(&dir.join("gone.plist"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((read.as_deref(), missing), (Some("0.1.61"), None));
    }

    #[test]
    fn status_codes_map_to_service_states() {
        let got: Vec<Service> = [0, 1, 2, 3, 7].into_iter().map(Service::from_raw).collect();
        assert_eq!(got, [Service::NotRegistered, Service::Enabled, Service::RequiresApproval, Service::NotFound, Service::NotRegistered]);
    }

    const SPAWN_FAILED: &str = "gui/501/dev.mingo.anywhere.pocketd = {
	active count = 0
	state = spawn scheduled
	runs = 9
	last exit code = 78: EX_CONFIG
	job state = spawn failed
	properties = partial import | runatload | resolve program | needs LWCR update | has LWCR
}";

    #[test]
    fn an_agent_launchd_refuses_to_spawn_under_an_old_constraint_is_registered_again() {
        let j = Job::parse(SPAWN_FAILED);
        assert_eq!(j, Job { running: false, spawn_failed: true, stale_constraint: true });
        assert!(j.needs_reregister());
    }

    #[test]
    fn a_running_agent_with_a_current_constraint_is_only_kickstarted() {
        let j = Job::parse("gui/501/x = {\n\tstate = running\n\tjob state = running\n\tproperties = runatload | has LWCR\n}");
        assert_eq!(j, Job { running: true, spawn_failed: false, stale_constraint: false });
        assert!(!j.needs_reregister());
    }

    #[test]
    fn a_running_agent_still_under_the_old_constraint_is_registered_again_rather_than_kickstarted() {
        let j = Job::parse("\tstate = running\n\tproperties = runatload | needs LWCR update | has LWCR\n");
        assert!(j.running && j.needs_reregister());
    }

    #[test]
    fn a_job_launchd_could_not_spawn_counts_as_failed_without_a_job_state_line() {
        let j = Job::parse("\tstate = spawn scheduled\n\tlast exit code = 78: EX_CONFIG\n\tproperties = runatload | penalty box\n");
        assert!(j.spawn_failed && !j.stale_constraint);
    }

    #[test]
    fn a_restart_registers_only_a_release_agent_and_kickstarts_one_launchd_still_spawns() {
        let failed = Some(Job { spawn_failed: true, ..Job::default() });
        let healthy = Some(Job { running: true, ..Job::default() });
        assert_eq!(restart_step(false, Service::Enabled, failed), Restart::Kickstart);
        assert_eq!(restart_step(true, Service::Enabled, failed), Restart::Reregister);
        assert_eq!(restart_step(true, Service::Enabled, healthy), Restart::Kickstart);
        assert_eq!(restart_step(true, Service::NotRegistered, None), Restart::Register);
        assert_eq!(restart_step(true, Service::RequiresApproval, None), Restart::Kickstart);
    }

    #[test]
    fn an_enabled_agent_launchd_never_loaded_is_registered_again() {
        assert_eq!(restart_step(true, Service::Enabled, None), Restart::Reregister);
        assert_eq!(restart_step(false, Service::Enabled, None), Restart::Kickstart);
        assert!(reregister_on_open(Service::Enabled, None));
        assert!(!reregister_on_open(Service::RequiresApproval, None));
        assert!(!reregister_on_open(Service::Enabled, Some(Job { running: true, ..Job::default() })));
        assert!(reregister_on_open(Service::Enabled, Some(Job { spawn_failed: true, ..Job::default() })));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn unregistering_an_unknown_agent_answers_promptly_instead_of_timing_out() {
        let t = std::time::Instant::now();
        let got = unregister("brainless.scratch.i666.plist");
        assert!(matches!(got, Ok(Err(_))), "{got:?}");
        assert!(t.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn a_never_registered_agent_gets_registered() {
        assert!(should_register(Service::NotRegistered));
        assert!(should_register(Service::NotFound));
    }

    #[test]
    fn opening_at_login_changes_only_what_macos_does_not_already_have() {
        assert_eq!(login_step(true, Service::NotRegistered), Some(true));
        assert_eq!(login_step(true, Service::RequiresApproval), None);
        assert_eq!(login_step(true, Service::Enabled), None);
        assert_eq!(login_step(false, Service::Enabled), Some(false));
        assert_eq!(login_step(false, Service::NotFound), None);
    }

    #[test]
    fn an_agent_running_or_switched_off_by_the_user_is_left_alone() {
        assert!(!should_register(Service::Enabled));
        assert!(!should_register(Service::RequiresApproval));
    }
}
