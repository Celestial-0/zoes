//! Tests recorded on a device: what the user does there becomes steps, which pocketd keeps and does again on that
//! device or another.

use crate::api::{self, App};
use crate::events::{Events, KEPT_ALIVE};
use crate::hold::Agent;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Test {
    pub id: String,
    pub name: String,
    /// The name of the device it was recorded on.
    pub device: String,
    /// What it does, in words.
    pub steps: Vec<String>,
}

/// A test being made on a device.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Recording {
    /// The device's id, and its name.
    pub device: String,
    pub name: String,
    /// The chat whose agent records it, if one does.
    pub by: Option<Agent>,
    pub steps: Vec<String>,
    /// How many steps it was given, also those since undone.
    pub taken: u64,
    /// Whether pocketd knows the screen as it is now, so it can tell what a tap is on.
    pub ready: bool,
    pub off: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Running,
    Passed,
    Failed,
    Stopped,
}

/// The last time a test was done on a device.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Run {
    pub device: String,
    pub test: String,
    pub state: State,
    /// The step it is at, or stopped at; 0 is opening the app.
    pub step: usize,
    pub of: usize,
    pub doing: String,
    pub why: String,
    /// The screen it ended on.
    pub picture: PathBuf,
    pub ms: u64,
}

/// Every test kept, those being recorded and how the last runs went.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Recorded {
    pub tests: Vec<Test>,
    pub recordings: Vec<Recording>,
    pub runs: Vec<Run>,
}

impl Recorded {
    pub fn on(&self, device: &str) -> Option<&Recording> {
        self.recordings.iter().find(|r| r.device == device)
    }

    pub fn run(&self, device: &str, test: &str) -> Option<&Run> {
        self.runs.iter().find(|r| r.device == device && r.test == test)
    }

    pub fn runs_on(&self, device: &str) -> bool {
        self.runs.iter().any(|r| r.device == device && r.state == State::Running)
    }
}

/// Follows the tests until what it returns is dropped. `tell` runs on a background thread.
pub fn watch(page: &str, tell: impl Fn(Recorded) + Send + 'static) -> Events {
    Events::open(page.to_string(), "api/tests".into(), Some(KEPT_ALIVE), move |all| {
        if let Some(all) = all {
            tell(all);
        }
    })
}

/// One thing the user did. Places are fractions of the screen.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Tap {
        x: f32,
        y: f32,
    },
    Hold {
        x: f32,
        y: f32,
        ms: u64,
    },
    Swipe {
        from: (f32, f32),
        to: (f32, f32),
        ms: u64,
    },
    /// What is there must show.
    See {
        x: f32,
        y: f32,
    },
    Type(String),
    Press(&'static str),
    Key(Vec<String>),
    Rotate(&'static str),
}

/// A finger that moves less than this is meant to stay where it is.
const STILL: f32 = 0.025;
const HOLD: Duration = Duration::from_millis(500);

impl Step {
    /// What a finger that went down at `from` and up at `to` did.
    pub fn finger(from: (f32, f32), to: (f32, f32), took: Duration) -> Step {
        let ms = took.as_millis() as u64;
        let moved = (to.0 - from.0).abs().max((to.1 - from.1).abs());
        let (x, y) = from;
        match moved > STILL {
            true => Step::Swipe { from, to, ms },
            false if took >= HOLD => Step::Hold { x, y, ms },
            false => Step::Tap { x, y },
        }
    }

    fn json(&self) -> Value {
        match self {
            Step::Tap { x, y } => json!({"do": "tap", "x": x, "y": y}),
            Step::Hold { x, y, ms } => json!({"do": "hold", "x": x, "y": y, "ms": ms}),
            Step::Swipe { from, to, ms } => json!({"do": "swipe", "x": from.0, "y": from.1, "x2": to.0, "y2": to.1, "ms": ms}),
            Step::See { x, y } => json!({"do": "see", "x": x, "y": y}),
            Step::Type(text) => json!({"do": "type", "text": text}),
            Step::Press(button) => json!({"do": "press", "text": button}),
            Step::Key(keys) => json!({"do": "key", "keys": keys}),
            Step::Rotate(way) => json!({"do": "rotate", "text": way}),
        }
    }
}

/// Which steps are on their way to pocketd, which decides who does the next one. The device gets it at once while
/// pocketd knows the screen it is on and nothing is ahead of it; else pocketd does it, in its turn.
#[derive(Debug, Default, PartialEq)]
pub struct Queue {
    sent: usize,
    /// Those of `sent` pocketd is to do itself.
    waiting: usize,
    /// How many steps pocketd last said it took.
    taken: u64,
}

impl Queue {
    /// Whether the device gets a finger's touch at once.
    pub fn touches(&self, r: &Recording) -> bool {
        r.ready && self.sent == 0 && r.taken >= self.taken
    }

    /// Whether it gets a key at once, which is on whatever has the focus.
    pub fn types(&self) -> bool {
        self.waiting == 0
    }

    pub fn send(&mut self, did: bool) {
        self.sent += 1;
        self.waiting += usize::from(!did);
    }

    pub fn answered(&mut self, did: bool, taken: Option<u64>) {
        self.sent = self.sent.saturating_sub(1);
        self.waiting = self.waiting.saturating_sub(usize::from(!did));
        self.taken = taken.unwrap_or(self.taken);
    }

    /// Whether anything waits for pocketd to do it.
    pub fn holds(&self) -> bool {
        self.waiting > 0
    }

    /// A recording that starts counts from none.
    pub fn restart(&mut self) {
        self.taken = 0;
    }
}

fn post(page: &str, what: &str, device: &str, mut body: Value) -> Result<Vec<u8>, String> {
    body["device"] = device.into();
    api::call(page, "POST", &format!("api/tests/{what}"), body.to_string().as_bytes())
}

/// Starts a test on the device with `app` opened anew, or at its home screen.
pub fn record(page: &str, device: &str, app: Option<&App>) -> Result<(), String> {
    let body = app.map_or_else(|| json!({}), |a| json!({"app": a.id, "appName": a.name}));
    post(page, "record", device, body).map(drop)
}

/// Adds a step to the test, and returns how many it took. `did` is how long ago the device had it, when it did.
pub fn step(page: &str, device: &str, step: &Step, did: Option<Duration>) -> Result<u64, String> {
    #[derive(Deserialize)]
    struct Reply {
        taken: u64,
    }
    let ago = did.map_or(0, |d| d.as_millis() as u64);
    let reply = post(page, "step", device, json!({"step": step.json(), "done": did.is_some(), "ago": ago}))?;
    serde_json::from_slice::<Reply>(&reply).map(|r| r.taken).map_err(|e| e.to_string())
}

/// Takes the last step off the test, which doesn't undo it on the device.
pub fn undo(page: &str, device: &str) -> Result<(), String> {
    post(page, "undo", device, json!({})).map(drop)
}

pub fn save(page: &str, device: &str, name: &str) -> Result<(), String> {
    post(page, "save", device, json!({"name": name})).map(drop)
}

pub fn discard(page: &str, device: &str) -> Result<(), String> {
    post(page, "discard", device, json!({})).map(drop)
}

pub fn run(page: &str, device: &str, test: &str) -> Result<(), String> {
    post(page, "run", device, json!({"test": test})).map(drop)
}

pub fn stop(page: &str, device: &str) -> Result<(), String> {
    post(page, "stop", device, json!({})).map(drop)
}

pub fn remove(page: &str, test: &str) -> Result<(), String> {
    api::call(page, "DELETE", &format!("api/tests/{test}"), b"").map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finger_taps_holds_or_swipes_by_how_far_and_how_long() {
        let quick = Duration::from_millis(90);
        assert_eq!(Step::finger((0.5, 0.5), (0.51, 0.49), quick), Step::Tap { x: 0.5, y: 0.5 });
        assert_eq!(Step::finger((0.5, 0.5), (0.5, 0.5), Duration::from_millis(700)), Step::Hold { x: 0.5, y: 0.5, ms: 700 });
        assert_eq!(Step::finger((0.5, 0.8), (0.5, 0.2), quick), Step::Swipe { from: (0.5, 0.8), to: (0.5, 0.2), ms: 90 });
    }

    #[test]
    fn a_touch_goes_to_the_device_at_once_only_on_a_screen_pocketd_knows() {
        let mut q = Queue::default();
        let mut r = Recording { ready: true, ..Default::default() };
        assert!(q.touches(&r) && q.types());
        q.send(true);
        assert!(!q.touches(&r), "what the tap on its way changes isn't known yet");
        assert!(q.types(), "a key only needs what came before to be done");
        q.answered(true, Some(1));
        assert!(!q.touches(&r), "pocketd said it took the step, and what it knows is from before");
        (r.taken, r.ready) = (1, false);
        assert!(!q.touches(&r));
        q.send(false);
        assert!(!q.types() && q.holds(), "a key waits for the tap pocketd is to do");
        q.answered(false, None);
        r.ready = true;
        assert!(q.touches(&r) && q.types());
    }

    #[test]
    fn what_pocketd_tells_of_tests_is_read() {
        let all: Recorded = serde_json::from_str(
            r#"{"tests":[{"id":"t","name":"In","device":"Pixel","steps":["Tap “Sign in”"]}],"recordings":[{"device":"mac~U","name":"iPhone","by":{"id":"a","title":"Login"},"steps":[],"taken":2,"ready":true,"off":false}],"runs":[{"device":"e","test":"t","name":"In","state":"failed","step":2,"of":3,"why":"gone","picture":"/p.jpg","at":1,"ms":900}]}"#,
        )
        .unwrap();
        assert_eq!(all.on("mac~U").map(|r| (r.taken, r.ready)), Some((2, true)));
        assert_eq!(all.run("e", "t").map(|r| (r.state, r.step)), Some((State::Failed, 2)));
        assert!(all.run("e", "x").is_none() && !all.runs_on("e"));
    }
}
