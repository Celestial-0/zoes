//! A log of scroll hitches, for lag that shows only now and then on someone else's machine.
//!
//! What a frame does (its phases, the views it redrew and who notified them, the list rows it laid out, the tasks run
//! before it, how long the renderer waited for a drawable) is kept in memory for [`KEPT`]. A frame that comes late,
//! draws or presents slowly, a run of display ticks that presents nothing, or a main-thread task that runs long while
//! a wheel scroll is under way writes what's kept to the log file, so a smooth scroll writes nothing. Only the main
//! thread records; elsewhere every call is a no-op.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::mem;
use std::panic::Location;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const KEPT: Duration = Duration::from_secs(2);
/// A wheel event this recent means a scroll is under way: momentum events keep coming while a fling glides.
const SCROLLING: Duration = Duration::from_millis(300);
/// One frame at 120Hz, of drawing alone: waiting on the display to present is pacing, not slowness.
const SLOW_FRAME: Duration = Duration::from_micros(8_333);
/// Three frames at 120Hz between a wheel event and the frame that shows it.
const LATE_FRAME: Duration = Duration::from_millis(25);
/// A main-thread task this long is kept.
const LONG_TASK: Duration = Duration::from_millis(2);
/// A view's render this long is kept.
const SLOW_RENDER: Duration = Duration::from_millis(1);
/// The log moves aside to `<name>.old` past this size.
const MAX_BYTES: u64 = 5 << 20;

struct State {
    kept: VecDeque<(Instant, String)>,
    out: Sender<String>,
    last_wheel: Option<Instant>,
    /// The first wheel event that moved what it scrolls and that no frame has shown yet.
    unshown_wheel: Option<Instant>,
    task: Option<(Instant, &'static Location<'static>)>,
    last_frame: Option<Instant>,
    /// When a frame last reached the screen, while every display tick since has asked for another.
    last_present: Option<Instant>,
    /// Where the notifies and refreshes since the last frame came from, with how many each.
    notifies: Vec<(&'static Location<'static>, u32)>,
    /// How long the renderer waited for drawables since the last frame.
    drawable_waited: Option<Duration>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Starts logging hitches to `path`, opening each run with `header`. Call it on the main thread.
pub fn enable(path: PathBuf, header: String) {
    let (out, lines) = mpsc::channel::<String>();
    std::thread::Builder::new()
        .name("hitch-log".into())
        .spawn(move || write_all(path, lines))
        .ok();
    out.send(format!("=== {} {header}\n", unix_now())).ok();
    STATE.with_borrow_mut(|state| {
        *state = Some(State {
            kept: VecDeque::new(),
            out,
            last_wheel: None,
            unshown_wheel: None,
            task: None,
            last_frame: None,
            last_present: None,
            notifies: Vec::new(),
            drawable_waited: None,
        })
    });
}

fn write_all(path: PathBuf, lines: mpsc::Receiver<String>) {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).ok();
    }
    let open = || OpenOptions::new().create(true).append(true).open(&path).ok();
    let mut file: Option<File> = open();
    let mut size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    for text in lines {
        if size > MAX_BYTES {
            fs::rename(&path, path.with_extension("old")).ok();
            file = open();
            size = 0;
        }
        if let Some(file) = file.as_mut()
            && file.write_all(text.as_bytes()).is_ok()
        {
            size += text.len() as u64;
        }
    }
}

fn unix_now() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("unix={}.{:03}", now.as_secs(), now.subsec_millis())
}

/// Keeps a line about the current frame; `line` runs only while logging.
pub(crate) fn note(line: impl FnOnce() -> String) {
    STATE.with_borrow_mut(|state| {
        let Some(state) = state else { return };
        let now = Instant::now();
        while state.kept.front().is_some_and(|(at, _)| now - *at > KEPT) {
            state.kept.pop_front();
        }
        state.kept.push_back((now, line()));
    });
}

/// Now, but only while logging, so a render reads no clock otherwise.
pub(crate) fn render_started() -> Option<Instant> {
    STATE.with_borrow(Option::is_some).then(Instant::now)
}

/// Keeps a line for a render begun at `start` that took [`SLOW_RENDER`] or more.
pub(crate) fn rendered(start: Option<Instant>, what: impl FnOnce() -> String) {
    let Some(took) = start.map(|start| start.elapsed()) else { return };
    if took >= SLOW_RENDER {
        note(|| format!("{} rendered in {}", what(), ms(took)));
    }
}

/// Records a wheel event. Only one that `moved` what it scrolls waits for a frame: one at a list's end, or only
/// sideways over a list that scrolls down, leaves nothing to draw.
pub(crate) fn wheel(moved: bool) {
    STATE.with_borrow_mut(|state| {
        let Some(state) = state else { return };
        let now = Instant::now();
        state.last_wheel = Some(now);
        if moved {
            state.unshown_wheel.get_or_insert(now);
        }
    });
}

pub(crate) fn notified(location: &'static Location<'static>) {
    STATE.with_borrow_mut(|state| {
        let Some(state) = state else { return };
        match state.notifies.iter_mut().find(|(at, _)| *at == location) {
            Some((_, count)) => *count += 1,
            None => state.notifies.push((location, 1)),
        }
    });
}

pub(crate) fn task_started(location: &'static Location<'static>) {
    STATE.with_borrow_mut(|state| {
        if let Some(state) = state {
            state.task = Some((Instant::now(), location));
        }
    });
}

pub(crate) fn task_ended() {
    let Some((took, location)) = STATE.with_borrow_mut(|state| {
        let (start, location) = state.as_mut()?.task.take()?;
        Some((start.elapsed(), location))
    }) else {
        return;
    };
    if took >= LONG_TASK {
        note(|| format!("task {}:{} {}", location.file(), location.line(), ms(took)));
    }
    if took > SLOW_FRAME && scrolling() {
        write_kept(&format!("task {}:{} ran {} while scrolling", location.file(), location.line(), ms(took)));
    }
}

/// Records that the renderer waited `took` for a drawable to draw the frame into: a wait means the compositor still
/// held every drawable, and the main thread was blocked meanwhile.
pub fn drawable_waited(took: Duration) {
    STATE.with_borrow_mut(|state| {
        if let Some(state) = state {
            *state.drawable_waited.get_or_insert_default() += took;
        }
    });
}

fn scrolling() -> bool {
    STATE.with_borrow(|state| state.as_ref().and_then(|s| s.last_wheel).is_some_and(|at| at.elapsed() < SCROLLING))
}

/// Records a display tick. One that `asks` for a present whatever was drawn, as every tick does while input comes
/// fast, keeps the run of presents going. Any other ends it, so the time to the next present says nothing.
pub(crate) fn tick(asks: bool) {
    STATE.with_borrow_mut(|state| {
        if let Some(state) = state
            && !asks
        {
            state.last_present = None;
        }
    });
}

/// What a present found: how long the wheel event it shows waited, whether a scroll is under way, how long the run
/// of ticks went without a present, and how long the renderer waited for drawables.
struct Shown {
    waited: Option<Duration>,
    scrolling: bool,
    unpresented: Option<Duration>,
    drawable: Option<Duration>,
}

/// A frame the platform `deferred` for want of a drawable reached no screen: its wheel event and the run of presents
/// keep waiting.
fn shown(state: &mut State, now: Instant, deferred: bool) -> Shown {
    Shown {
        waited: if deferred { None } else { state.unshown_wheel.take().map(|at| now - at) },
        scrolling: state.last_wheel.is_some_and(|at| now - at < SCROLLING),
        unpresented: if deferred { None } else { state.last_present.replace(now).map(|at| now - at) },
        drawable: state.drawable_waited.take(),
    }
}

/// Records a frame that took `drew` to draw and `presented` to present, and writes what's kept if it came late or
/// drew slowly during a scroll. `gap` since the previous frame shows the display's pace: 8.3ms at 120Hz, 16.7ms at 60Hz.
pub(crate) fn frame_drawn(drew: Duration, presented: Duration, deferred: bool, context: impl FnOnce() -> String) {
    let late = STATE.with_borrow_mut(|state| {
        let state = state.as_mut()?;
        let now = Instant::now();
        let gap = state.last_frame.replace(now).map(|at| now - at);
        Some((shown(state, now, deferred), gap, mem::take(&mut state.notifies)))
    });
    let Some((shown, gap, notifies)) = late else { return };
    note(|| {
        let waited = shown.waited.map(|w| format!(" wheel-waited={}", ms(w))).unwrap_or_default();
        let gap = gap.map(|g| format!(" gap={}", ms(g))).unwrap_or_default();
        let drawable = shown.drawable.map(|d| format!(" drawable-waited={}", ms(d))).unwrap_or_default();
        let mut by = String::new();
        for (at, count) in &notifies {
            write!(by, " {}:{}x{count}", at.file().rsplit('/').next().unwrap_or_default(), at.line()).ok();
        }
        let by = if by.is_empty() { by } else { format!(" notified-by{by}") };
        let present = if deferred { "deferred".into() } else { ms(presented) };
        format!("frame drew={} present={present}{drawable}{gap}{waited} {}{by}", ms(drew), context())
    });
    if let Some(reason) = hitch(&shown, drew, presented) {
        write_kept(&reason);
    }
}

/// Records a display tick that presented the last frame again, or the frame an earlier tick deferred, without
/// drawing one.
pub(crate) fn presented_again(presented: Duration, deferred: bool) {
    let Some(shown) = STATE.with_borrow_mut(|state| Some(shown(state.as_mut()?, Instant::now(), deferred))) else {
        return;
    };
    note(|| {
        let waited = shown.waited.map(|w| format!(" wheel-waited={}", ms(w))).unwrap_or_default();
        let drawable = shown.drawable.map(|d| format!(" drawable-waited={}", ms(d))).unwrap_or_default();
        let present = if deferred { "deferred".into() } else { ms(presented) };
        format!("present again present={present}{drawable}{waited}")
    });
    if let Some(reason) = hitch(&shown, Duration::ZERO, presented) {
        write_kept(&reason);
    }
}

/// Why a present is a hitch, if it is: the wheel event it shows waited too long, the ticks before it presented
/// nothing for as long, or it drew or presented for longer than a 120Hz frame while scrolling.
fn hitch(shown: &Shown, drew: Duration, presented: Duration) -> Option<String> {
    match (shown.waited, shown.unpresented) {
        (Some(waited), _) if waited > LATE_FRAME => Some(format!("wheel event waited {} for a frame", ms(waited))),
        (_, Some(unpresented)) if shown.scrolling && unpresented > LATE_FRAME => {
            Some(format!("no frame presented for {} while scrolling", ms(unpresented)))
        }
        _ if shown.scrolling && drew > SLOW_FRAME => Some(format!("frame drew for {} while scrolling", ms(drew))),
        _ if shown.scrolling && presented > SLOW_FRAME => {
            Some(format!("frame presented for {} while scrolling", ms(presented)))
        }
        _ => None,
    }
}

fn write_kept(reason: &str) {
    STATE.with_borrow_mut(|state| {
        let Some(state) = state else { return };
        let now = Instant::now();
        let mut text = format!("--- {} hitch: {reason}\n", unix_now());
        for (at, line) in state.kept.drain(..) {
            writeln!(text, "{:>9} {line}", format!("-{}", ms(now - at))).ok();
        }
        state.out.send(text).ok();
    });
}

pub(crate) fn ms(d: Duration) -> String {
    format!("{:.1}ms", d.as_secs_f64() * 1000.)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAST: Duration = Duration::from_millis(2);
    const SLOW: Duration = Duration::from_millis(12);
    const STALLED: Duration = Duration::from_millis(40);

    fn shown(waited: Option<Duration>, scrolling: bool, unpresented: Option<Duration>) -> Shown {
        Shown { waited, scrolling, unpresented, drawable: None }
    }

    #[test]
    fn a_smooth_scrolling_frame_is_no_hitch() {
        assert_eq!(hitch(&shown(Some(FAST), true, Some(FAST)), FAST, FAST), None);
    }

    #[test]
    fn a_frame_slow_to_present_while_scrolling_is_a_hitch() {
        assert_eq!(
            hitch(&shown(None, true, None), FAST, SLOW),
            Some("frame presented for 12.0ms while scrolling".into())
        );
    }

    #[test]
    fn a_slow_frame_without_a_scroll_is_no_hitch() {
        assert_eq!(hitch(&shown(None, false, Some(STALLED)), SLOW, SLOW), None);
    }

    #[test]
    fn ticks_that_present_nothing_during_a_scroll_are_a_hitch() {
        assert_eq!(
            hitch(&shown(Some(FAST), true, Some(STALLED)), FAST, FAST),
            Some("no frame presented for 40.0ms while scrolling".into())
        );
    }

    #[test]
    fn a_tick_that_asks_for_no_present_ends_the_run_of_presents() {
        enable(std::env::temp_dir().join(format!("hitch-run-{}.log", std::process::id())), String::new());
        let run = |deferred| STATE.with_borrow_mut(|state| super::shown(state.as_mut().unwrap(), Instant::now(), deferred));

        assert!(run(false).unpresented.is_none(), "the first present has none before it");
        tick(true);
        assert!(run(true).unpresented.is_none(), "a deferred frame reached no screen");
        assert!(run(false).unpresented.is_some());
        tick(false);
        assert!(run(false).unpresented.is_none());
    }

    #[test]
    fn only_a_wheel_event_that_moved_its_list_waits_for_a_frame() {
        enable(std::env::temp_dir().join(format!("hitch-test-{}.log", std::process::id())), String::new());
        let waiting = || STATE.with_borrow(|state| state.as_ref().unwrap().unshown_wheel.is_some());

        wheel(false);
        assert!(!waiting(), "a wheel at the list's end leaves nothing to draw");
        wheel(true);
        assert!(waiting());
    }

    #[test]
    fn a_wheel_event_left_waiting_is_a_hitch_before_anything_slow() {
        assert_eq!(
            hitch(&shown(Some(Duration::from_millis(30)), true, Some(STALLED)), SLOW, SLOW),
            Some("wheel event waited 30.0ms for a frame".into())
        );
    }
}
