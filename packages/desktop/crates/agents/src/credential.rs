//! Credentials never enter a link frame, prompt, serialized state or tool result.
use crate::Summary;
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use wait_timeout::ChildExt as _;
use zeroize::Zeroizing;

pub const LIFETIME: Duration = Duration::from_secs(60);

pub struct Value(Zeroizing<String>);

impl Value {
    pub fn new(value: String) -> Option<Self> {
        let value = Zeroizing::new(value);
        (!value.is_empty() && value.len() <= 1024 && !value.contains(['\n', '\r', '\0'])).then_some(Self(value))
    }
    pub fn text(&self) -> &str {
        &self.0
    }

    /// Only an explicitly confirmed executable receives the line. Do not
    /// forward output, even on failure: many tools echo their input.
    pub fn deliver(self, argv: &[String], cwd: &str) -> bool {
        if !valid_command(argv) || !Path::new(cwd).is_absolute() {
            return false;
        }
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..]).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            cmd.creation_flags(0x08000000);
        }
        let Ok(mut child) = cmd.spawn() else { return false };
        let sent = child.stdin.take().is_some_and(|mut pipe| pipe.write_all(self.text().as_bytes()).and_then(|()| pipe.write_all(b"\n")).is_ok());
        drop(self);
        match child.wait_timeout(Duration::from_secs(10)) {
            Ok(Some(status)) => sent && status.success(),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                false
            }
        }
    }
}

pub fn valid_command(args: &[String]) -> bool {
    let Some(exe) = args.first() else { return false };
    let file = Path::new(exe);
    if !file.is_absolute() || exe.starts_with(r"\\") || exe.starts_with("//") || args.len() > 12 {
        return false;
    }
    #[cfg(windows)]
    if !file.extension().is_some_and(|v| v.eq_ignore_ascii_case("exe")) {
        return false;
    }
    args.iter().all(|s| !s.is_empty() && !s.contains(char::is_control)) && serde_json::to_vec(args).is_ok_and(|raw| raw.len() <= 240)
}

#[derive(PartialEq, Eq)]
pub struct Session {
    agent: String,
    account: String,
    terminal: String,
    provider: String,
    model: Option<String>,
    conversation: Option<String>,
    resets: u64,
    access: Option<String>,
    cwd: String,
}
impl From<&Summary> for Session {
    fn from(s: &Summary) -> Self {
        Self {
            agent: s.id.clone(),
            account: s.account.clone(),
            terminal: s.terminal_id.clone(),
            provider: s.provider.clone(),
            model: s.model.clone(),
            conversation: s.provider_session_id.clone(),
            resets: s.resets,
            access: s.access.clone(),
            cwd: s.cwd.clone(),
        }
    }
}

// Keep the routing metadata and the value separate. A reference copied to
// another terminal or a new provider cannot claim the pending delivery.
pub struct Lease {
    reference: String,
    scope: String,
    expires: Instant,
    value: Option<Value>,
}
impl Lease {
    pub fn new(reference: String, scope: String, value: Value, now: Instant) -> Self {
        Self { reference, scope, expires: now + LIFETIME, value: Some(value) }
    }
    pub fn take(&mut self, reference: &str, scope: &str, now: Instant) -> Option<Value> {
        if now >= self.expires {
            self.value = None;
        }
        if self.reference != reference || self.scope != scope || scope.is_empty() {
            return None;
        }
        self.value.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_handoff_or_a_new_chat_cannot_keep_a_pending_value() {
        let mut agent = Summary { id: "a".into(), provider: "codex".into(), ..Default::default() };
        let session = Session::from(&agent);
        agent.id = "b".into();
        assert!(session != Session::from(&agent));
        agent.id = "a".into();
        agent.provider = "claude".into();
        assert!(session != Session::from(&agent));
        agent.provider = "codex".into();
        agent.resets += 1;
        assert!(session != Session::from(&agent));
    }
    #[test]
    fn only_the_original_session_can_consume_a_reference_once() {
        let now = Instant::now();
        let mut lease = Lease::new("r".into(), "a".into(), Value::new(" 012345 ".into()).expect("valid fixture"), now);
        assert!(lease.take("r", "b", now).is_none());
        assert!(lease.take("x", "a", now).is_none());
        assert_eq!(lease.take("r", "a", now).expect("valid fixture").text(), " 012345 ");
        assert!(lease.take("r", "a", now).is_none());
    }
    #[test]
    fn expiry_is_enforced_even_when_the_ui_timer_has_not_run() {
        let now = Instant::now();
        let mut lease = Lease::new("r".into(), "a".into(), Value::new("dummy".into()).expect("valid fixture"), now);
        assert!(lease.take("r", "a", now + LIFETIME).is_none());
        assert!(lease.take("r", "a", now).is_none());
    }
    #[test]
    fn credentials_are_single_line_and_commands_have_absolute_paths() {
        for value in ["", "a\nb", "x\ry", "one\0two", &"a".repeat(1025)] {
            assert!(Value::new(value.into()).is_none())
        }
        assert!(!valid_command(&["relative".into()]));
    }
    #[cfg(unix)]
    #[test]
    fn the_child_reads_stdin_and_its_output_is_not_a_tool_result() {
        let args = vec!["/bin/sh".into(), "-c".into(), "read -r code; printf '%s' \"$code\"; test \"$code\" = 012345".into()];
        assert!(Value::new("012345".into()).expect("valid fixture").deliver(&args, "/"));
        assert!(!Value::new("different".into()).expect("valid fixture").deliver(&args, "/"));
    }
}
