use crate::bots::origin::quiet_done;
use crate::desktop::Desktop;
use crate::status::Status;
use crate::util::now_ms;
use agents::Summary;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;
use store::{Sound, Sounds};

/// A sound, ordered by priority: when several land in one window, the first wins.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Cue {
    Failed,
    NeedsYou,
    Done,
}

pub const COALESCE_MS: u64 = 250;
/// Older Done turns are news the user already missed; they stay silent.
pub const FRESH_MS: i64 = 45_000;

impl Cue {
    pub const ALL: [Cue; 3] = [Cue::NeedsYou, Cue::Done, Cue::Failed];

    fn of(status: Status) -> Option<Cue> {
        match status {
            Status::NeedsYou => Some(Cue::NeedsYou),
            Status::Done => Some(Cue::Done),
            Status::Failed => Some(Cue::Failed),
            Status::Working | Status::Idle => None,
        }
    }

    pub fn on(self, s: &Sounds) -> bool {
        match self {
            Cue::NeedsYou => s.needs_you,
            Cue::Done => s.done,
            Cue::Failed => s.failed,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Cue::NeedsYou => "Needs you",
            Cue::Done => "Done",
            Cue::Failed => "Failed",
        }
    }

    pub fn flip(self, s: &mut Sounds) {
        let on = match self {
            Cue::NeedsYou => &mut s.needs_you,
            Cue::Done => &mut s.done,
            Cue::Failed => &mut s.failed,
        };
        *on = !*on;
    }
}

/// A sound the app ships.
pub struct Builtin {
    pub sound: Sound,
    pub name: &'static str,
    file: &'static str,
    bytes: &'static [u8],
}

pub const BUILT_IN: &[Builtin] = &[
    Builtin { sound: Sound::Chime, name: "Chime", file: "chime.mp3", bytes: include_bytes!("../../assets/sounds/chime.mp3") },
    Builtin { sound: Sound::Ping, name: "Ping", file: "ping.mp3", bytes: include_bytes!("../../assets/sounds/ping.mp3") },
    Builtin { sound: Sound::Gasp, name: "Gasp", file: "gasp.mp3", bytes: include_bytes!("../../assets/sounds/gasp.mp3") },
    Builtin { sound: Sound::HighDing, name: "High Ding", file: "high-ding.mp3", bytes: include_bytes!("../../assets/sounds/high-ding.mp3") },
    Builtin { sound: Sound::Shimmer, name: "Shimmer", file: "shimmer.mp3", bytes: include_bytes!("../../assets/sounds/shimmer.mp3") },
    Builtin { sound: Sound::DingDong, name: "Ding Dong", file: "ding-dong.mp3", bytes: include_bytes!("../../assets/sounds/ding-dong.mp3") },
];

/// What the settings call `sound`: a built-in's name, else its file's, which the copy into Pocket's folder keeps unique.
pub fn sound_name(sound: &Sound) -> String {
    match sound {
        Sound::Custom(path) => std::path::Path::new(path).file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned()),
        s => BUILT_IN.iter().find(|b| b.sound == *s).map_or_else(String::new, |b| b.name.into()),
    }
}

/// Turns status changes into at most one sound per `COALESCE_MS` window.
pub struct Chime {
    statuses: HashMap<String, Status>,
    primed: bool,
    pending: Option<Cue>,
}

impl Chime {
    pub fn new() -> Self {
        Self { statuses: HashMap::new(), primed: false, pending: None }
    }

    /// Makes the next snapshot a silent baseline, as after a reconnect.
    pub fn rebase(&mut self) {
        self.primed = false;
    }

    /// Takes a snapshot; returns true when it opened a window, which the caller closes with `flush` after `COALESCE_MS`.
    pub fn heard(&mut self, agents: &[Summary], seen: &[String], on: &Sounds, quiet: &HashSet<String>, now_ms: i64) -> bool {
        let now: HashMap<String, Status> = agents.iter().filter_map(|a| Some((a.id.clone(), crate::status::alert_status(a, quiet)?))).collect();
        let before = &self.statuses;
        let cue = agents
            .iter()
            .filter(|a| self.primed && !seen.contains(&a.id))
            .filter_map(|a| {
                let s = now.get(&a.id)?;
                (before.get(&a.id)? != s).then_some((Cue::of(*s)?, a.updated_at))
            })
            .filter(|(cue, at)| on.all && cue.on(on) && (*cue != Cue::Done || now_ms - at <= FRESH_MS))
            .map(|(cue, _)| cue)
            .min();
        self.statuses = now;
        self.primed = true;
        let Some(cue) = cue else { return false };
        let opened = self.pending.is_none();
        self.pending = Some(self.pending.map_or(cue, |p| p.min(cue)));
        opened
    }

    pub fn flush(&mut self) -> Option<Cue> {
        self.pending.take()
    }
}

impl Desktop {
    /// Hears the agents' latest statuses; after a reconnect, only takes them as the new baseline.
    pub(crate) fn chime(&mut self, connected: bool, cx: &mut Context<Self>) {
        if connected {
            self.chime.rebase();
            return;
        }
        let seen = if self.store.notifications.on_screen { Vec::new() } else { self.alerts.viewing.clone().unwrap_or_default() };
        let quiet = quiet_done(&self.agents);
        if !self.chime.heard(&self.agents.list, &seen, &self.store.sounds, &quiet, now_ms()) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(COALESCE_MS)).await;
            this.update(cx, |d, cx| d.chime.flush().map(|_| play(&d.store.sounds.sound, d.store.sounds.volume, cx))).ok();
        })
        .detach();
    }
}

/// The gain `afplay -v` and `pw-play --volume` take for a volume in percent: 1 is the file's own level.
fn gain(volume: u32) -> String {
    format!("{}", f64::from(volume.min(100)) / 100.)
}

/// A program that plays a sound file, and the arguments that go before the file's path.
type Player = (&'static str, Vec<String>);

/// What to try, in order, to play a sound at `volume` percent; the first that plays it wins. macOS has `afplay`. Elsewhere
/// PipeWire's `pw-play` comes first and PulseAudio's `paplay` after it: both read .mp3, .wav and .ogg through
/// libsndfile (mp3 since 1.1). Windows has nothing yet.
fn players(volume: u32) -> Vec<Player> {
    if cfg!(target_os = "macos") {
        vec![("afplay", vec!["-v".into(), gain(volume)])]
    } else if cfg!(windows) {
        Vec::new()
    } else {
        // `paplay` counts volume in 0..=65536, where 65536 is the file's own level.
        let pulse = volume.min(100) * 65_536 / 100;
        vec![("pw-play", vec!["--volume".into(), gain(volume)]), ("paplay", vec![format!("--volume={pulse}")])]
    }
}

/// Plays `sound` with the first of `players` that can, writing a built-in to the temp dir the first time.
pub(crate) fn play(sound: &Sound, volume: u32, cx: &App) {
    let players = players(volume);
    if players.is_empty() {
        return;
    }
    let sound = sound.clone();
    cx.background_executor()
        .spawn(async move {
            let path = match sound {
                Sound::Custom(path) => PathBuf::from(path),
                s => {
                    let b = BUILT_IN.iter().find(|b| b.sound == s).unwrap_or(&BUILT_IN[0]);
                    let dir = std::env::temp_dir().join("pocket-sounds");
                    let path = dir.join(b.file);
                    if std::fs::metadata(&path).map(|m| m.len()).ok() != Some(b.bytes.len() as u64) {
                        std::fs::create_dir_all(&dir).ok();
                        std::fs::write(&path, b.bytes).ok();
                    }
                    path
                }
            };
            // A player that isn't installed, or has no sound server to talk to, fails, and the next one gets its turn.
            for (program, args) in players {
                if std::process::Command::new(program).args(&args).arg(&path).status().is_ok_and(|s| s.success()) {
                    break;
                }
            }
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::{BUILT_IN, Chime, Cue, FRESH_MS, gain, players, sound_name};
    use agents::Summary;
    use std::collections::HashSet;
    use store::{Sound, Sounds};

    const NOW: i64 = 1_000_000;

    fn agent(id: &str, status: &str) -> Summary {
        Summary { id: id.into(), status: status.into(), attached: true, updated_at: NOW, ..Default::default() }
    }

    fn primed(agents: &[Summary]) -> Chime {
        let mut c = Chime::new();
        c.heard(agents, &[], &Sounds::default(), &HashSet::new(), NOW);
        c
    }

    #[test]
    fn the_first_snapshot_is_silent() {
        let mut c = Chime::new();
        assert!(!c.heard(&[agent("a", "needsYou")], &[], &Sounds::default(), &HashSet::new(), NOW));
        assert_eq!(c.flush(), None);
    }

    #[test]
    fn a_reconnect_is_silent() {
        let mut c = primed(&[agent("a", "working")]);
        c.rebase();
        assert!(!c.heard(&[agent("a", "needsYou")], &[], &Sounds::default(), &HashSet::new(), NOW));
        assert!(c.heard(&[agent("a", "done")], &[], &Sounds::default(), &HashSet::new(), NOW));
    }

    #[test]
    fn the_highest_cue_wins_a_window() {
        let mut c = primed(&[agent("a", "working"), agent("b", "working"), agent("f", "working")]);
        assert!(c.heard(&[agent("a", "done"), agent("b", "working"), agent("f", "working")], &[], &Sounds::default(), &HashSet::new(), NOW));
        let failed = Summary { failed: true, ..agent("f", "done") };
        assert!(!c.heard(&[agent("a", "done"), agent("b", "needsYou"), failed], &[], &Sounds::default(), &HashSet::new(), NOW));
        assert_eq!((c.flush(), c.flush()), (Some(Cue::Failed), None));
    }

    #[test]
    fn seen_sessions_stay_silent() {
        let mut c = primed(&[agent("a", "working")]);
        assert!(!c.heard(&[agent("a", "done")], &["a".into()], &Sounds::default(), &HashSet::new(), NOW));
    }

    #[test]
    fn a_stale_done_is_silent() {
        let mut c = primed(&[agent("a", "working")]);
        let stale = Summary { updated_at: NOW - FRESH_MS - 1, ..agent("a", "done") };
        assert!(!c.heard(&[stale], &[], &Sounds::default(), &HashSet::new(), NOW));
    }

    #[test]
    fn a_muted_cue_is_silent() {
        let mut c = primed(&[agent("a", "working"), agent("b", "working")]);
        let on = Sounds { needs_you: false, ..Sounds::default() };
        assert!(!c.heard(&[agent("a", "needsYou"), agent("b", "working")], &[], &on, &HashSet::new(), NOW));
        assert!(c.heard(&[agent("a", "needsYou"), agent("b", "done")], &[], &on, &HashSet::new(), NOW));
        assert_eq!(c.flush(), Some(Cue::Done));
    }

    #[test]
    fn full_volume_plays_at_afplays_normal_gain() {
        assert_eq!([100, 70, 0, 250].map(gain), ["1", "0.7", "0", "1"]);
    }

    #[test]
    fn every_os_but_windows_has_a_player_and_each_gets_the_volume_in_its_own_scale() {
        let tried = |volume| players(volume).into_iter().map(|(program, args)| format!("{program} {}", args.join(" "))).collect::<Vec<_>>();
        if cfg!(target_os = "macos") {
            assert_eq!(tried(70), ["afplay -v 0.7"]);
        } else if cfg!(windows) {
            assert!(tried(70).is_empty());
        } else {
            assert_eq!(tried(70), ["pw-play --volume 0.7", "paplay --volume=45875"]);
            assert_eq!(tried(250), ["pw-play --volume 1", "paplay --volume=65536"], "past 100% is the file's own level");
        }
    }

    #[test]
    fn the_default_sound_is_the_first_built_in() {
        assert_eq!(BUILT_IN[0].sound, Sound::default());
    }

    #[test]
    fn a_custom_sound_is_named_by_its_file() {
        assert_eq!([sound_name(&Sound::HighDing), sound_name(&Sound::Custom("/s/Bloop.wav".into()))], ["High Ding", "Bloop.wav"]);
    }

    #[test]
    fn muting_all_sounds_silences_every_cue() {
        let mut c = primed(&[agent("a", "working"), agent("b", "working"), agent("c", "working")]);
        let on = Sounds { all: false, ..Sounds::default() };
        assert!(!c.heard(&[agent("a", "needsYou"), agent("b", "done"), agent("c", "failed")], &[], &on, &HashSet::new(), NOW));
    }
}
