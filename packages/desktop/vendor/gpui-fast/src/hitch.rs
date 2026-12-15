//! A log of scroll hitches, for lag that shows only now and then on someone else's machine.
//!
//! What a frame does (its phases, the views it redrew and who notified them, the list rows it laid out, the tasks run
//! before it, how long the renderer waited for a drawable) is kept in memory for [`KEPT`]. A frame that comes late,
//! draws or presents slowly, or a main-thread task that runs long while a wheel scroll is under way writes what's kept
//! to the log file, so a smooth scroll writes nothing. Only the main thread records; elsewhere every call is a
//! no-op.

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

/// Records a frame that took `drew` to draw and `presented` to present, and writes what's kept if it came late or
/// drew slowly during a scroll. `gap` since the previous frame shows the display's pace: 8.3ms at 120Hz, 16.7ms at 60Hz.
pub(crate) fn frame_drawn(drew: Duration, presented: Duration, context: impl FnOnce() -> String) {
    let late = STATE.with_borrow_mut(|state| {
        let state = state.as_mut()?;
        let now = Instant::now();
        let waited = state.unshown_wheel.take().map(|at| now - at);
        let scrolling = state.last_wheel.is_some_and(|at| now - at < SCROLLING);
        let gap = state.last_frame.replace(now).map(|at| now - at);
        Some((waited, scrolling, gap, mem::take(&mut state.notifies), state.drawable_waited.take()))
    });
    let Some((waited, scrolling, gap, notifies, drawable)) = late else { return };
    note(|| {
        let waited = waited.map(|w| format!(" wheel-waited={}", ms(w))).unwrap_or_default();
        let gap = gap.map(|g| format!(" gap={}", ms(g))).unwrap_or_default();
        let drawable = drawable.map(|d| format!(" drawable-waited={}", ms(d))).unwrap_or_default();
        let mut by = String::new();
        for (at, count) in &notifies {
            write!(by, " {}:{}x{count}", at.file().rsplit('/').next().unwrap_or_default(), at.line()).ok();
        }
        let by = if by.is_empty() { by } else { format!(" notified-by{by}") };
        format!("frame drew={} present={}{drawable}{gap}{waited} {}{by}", ms(drew), ms(presented), context())
    });
    if let Some(reason) = hitch(waited, scrolling, drew, presented) {
        write_kept(&reason);
    }
}

/// Why a frame is a hitch, if it is: the wheel event it shows waited too long, or it drew or presented for longer
/// than a 120Hz frame while scrolling.
fn hitch(waited: Option<Duration>, scrolling: bool, drew: Duration, presented: Duration) -> Option<String> {
    match waited {
        Some(waited) if waited > LATE_FRAME => Some(format!("wheel event waited {} for a frame", ms(waited))),
        _ if scrolling && drew > SLOW_FRAME => Some(format!("frame drew for {} while scrolling", ms(drew))),
        _ if scrolling && presented > SLOW_FRAME => Some(format!("frame presented for {} while scrolling", ms(presented))),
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

    #[test]
    fn a_smooth_scrolling_frame_is_no_hitch() {
        assert_eq!(hitch(Some(FAST), true, FAST, FAST), None);
    }

    #[test]
    fn a_frame_slow_to_present_while_scrolling_is_a_hitch() {
        assert_eq!(hitch(None, true, FAST, SLOW), Some("frame presented for 12.0ms while scrolling".into()));
    }

    #[test]
    fn a_slow_frame_without_a_scroll_is_no_hitch() {
        assert_eq!(hitch(None, false, SLOW, SLOW), None);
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
            hitch(Some(Duration::from_millis(30)), true, SLOW, SLOW),
            Some("wheel event waited 30.0ms for a frame".into())
        );
    }
}
