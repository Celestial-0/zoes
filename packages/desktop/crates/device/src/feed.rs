//! One device's stream on a background thread: frames decoded as they come, the newest kept for the view to draw.

use crate::decoder::{Decoder, Picture};
use crate::wire::{self, Input, Message, Screen, Stats};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message as Ws, WebSocket};

/// Loopback carries 60 fps at full resolution; zoes-device still backs off if the link can't.
pub const BITRATE: u32 = 12_000_000;
/// What a linked machine's device starts at: its stream crosses a network of unknown speed, and grows to fit it.
pub const REMOTE_BITRATE: u32 = 3_000_000;
const ACK_EVERY: Duration = Duration::from_millis(100);
const RETRY_AFTER: Duration = Duration::from_secs(1);
const CONNECT_WITHIN: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Shared {
    picture: Option<Picture>,
    screen: Option<Screen>,
    name: String,
    error: Option<String>,
    stats: Option<Stats>,
}

pub struct Feed {
    shared: Arc<Mutex<Shared>>,
    input: Sender<Input>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    drawn: Arc<AtomicU32>,
}

impl Feed {
    /// Streams `url` until dropped, reconnecting when the stream ends. `wake` runs on a background thread after each
    /// new picture or state change. Without `video` the stream only takes input, for a screen read another way.
    pub fn open(url: String, video: bool, wake: impl Fn() + Send + Sync + 'static) -> Feed {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(!video));
        let drawn = Arc::new(AtomicU32::new(0));
        let (input, inputs) = mpsc::channel();
        let run = Run { url, paused: paused.clone(), drawn: drawn.clone(), shared: shared.clone(), stop: stop.clone(), wake: Arc::new(wake), inputs };
        let _ = std::thread::Builder::new().name("device-feed".into()).spawn(move || run.run());
        Feed { shared, input, stop, paused, drawn }
    }

    pub fn picture(&self) -> Option<Picture> {
        self.shared.lock().ok()?.picture.clone()
    }

    pub fn screen(&self) -> Option<Screen> {
        self.shared.lock().ok()?.screen
    }

    pub fn name(&self) -> String {
        self.shared.lock().map(|s| s.name.clone()).unwrap_or_default()
    }

    pub fn error(&self) -> Option<String> {
        self.shared.lock().ok()?.error.clone()
    }

    pub fn stats(&self) -> Option<Stats> {
        self.shared.lock().ok()?.stats
    }

    pub fn send(&self, input: Input) {
        let _ = self.input.send(input);
    }

    /// Stops or restarts the video, also across reconnects; input goes through either way.
    pub fn set_paused(&self, paused: bool) {
        if self.paused.swap(paused, Ordering::Relaxed) != paused {
            self.send(if paused { Input::Pause } else { Input::Resume });
        }
    }

    /// Says how many pixels long the picture is drawn, also across reconnects, so no larger one is encoded.
    pub fn set_drawn(&self, long: u32) {
        self.drawn.store(long, Ordering::Relaxed);
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Run {
    url: String,
    paused: Arc<AtomicBool>,
    drawn: Arc<AtomicU32>,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    wake: Arc<dyn Fn() + Send + Sync>,
    inputs: Receiver<Input>,
}

impl Run {
    fn run(self) {
        let mut again = false;
        while !self.stop.load(Ordering::Relaxed) {
            // A device someone turned off mustn't come on because its stream is asked for again.
            again |= self.shared.lock().is_ok_and(|s| s.screen.is_some());
            let drawn = self.drawn.load(Ordering::Relaxed);
            let err = match connect(&address(&self.url, again, drawn), CONNECT_WITHIN) {
                Ok(socket) => self.stream(socket, drawn),
                Err(e) => e,
            };
            self.set(|s| s.error = Some(err));
            std::thread::sleep(RETRY_AFTER);
        }
    }

    fn set(&self, f: impl FnOnce(&mut Shared)) {
        if let Ok(mut s) = self.shared.lock() {
            f(&mut s);
        }
        (self.wake)();
    }

    /// Reads until the stream fails or the feed is dropped, and says why it ended. `told` is the size the stream's
    /// address asked for.
    fn stream(&self, mut socket: WebSocket<MaybeTlsStream<TcpStream>>, mut told: u32) -> String {
        if let MaybeTlsStream::Plain(tcp) = socket.get_mut() {
            // Short reads let acks and input go out between frames.
            let _ = tcp.set_read_timeout(Some(Duration::from_millis(10)));
            let _ = tcp.set_nodelay(true);
        }
        if self.paused.load(Ordering::Relaxed) && !send(&mut socket, Input::Pause.json()) {
            return "The stream closed".into();
        }
        let mut decoder: Option<Decoder> = None;
        let mut newest: Option<u32> = None;
        let mut acked = Instant::now();
        let mut needs_key = false;
        let mut playing = false;
        let mut sized = false;
        while !self.stop.load(Ordering::Relaxed) {
            match socket.read() {
                Ok(Ws::Binary(b)) => {
                    let Some(f) = wire::frame(&b) else { continue };
                    newest = Some(f.seq);
                    if needs_key && !f.key {
                        continue;
                    }
                    let ok = decoder.as_mut().is_some_and(|d| d.decode(f.avcc));
                    needs_key = !ok;
                    playing |= ok;
                    if !ok && !send(&mut socket, wire::keyframe()) {
                        return "The stream closed".into();
                    }
                }
                Ok(Ws::Text(t)) => match wire::message(&t) {
                    Message::Device { name, screen, sized: takes } => {
                        sized = takes;
                        self.set(|s| (s.name, s.screen, s.error) = (name, Some(screen), None));
                    }
                    Message::Config { avcc } => {
                        let (shared, wake) = (self.shared.clone(), self.wake.clone());
                        decoder = wire::parameter_sets(&avcc).and_then(|p| {
                            Decoder::new(&p, move |picture| {
                                if let Ok(mut s) = shared.lock() {
                                    s.picture = Some(picture);
                                }
                                wake();
                            })
                        });
                    }
                    Message::Stats(stats) => self.set(|s| s.stats = Some(stats)),
                    // Once pictures flow, an error is a refused input; a stream that really failed closes and says so below.
                    Message::Error(e) if !playing => self.set(|s| s.error = Some(e)),
                    Message::Error(_) => {}
                    Message::Other => {}
                },
                Ok(Ws::Close(_)) => return "The stream closed".into(),
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(e) => return e.to_string(),
            }
            while let Ok(input) = self.inputs.try_recv() {
                if !send(&mut socket, input.json()) {
                    return "The stream closed".into();
                }
            }
            let drawn = self.drawn.load(Ordering::Relaxed);
            if sized && drawn != told {
                told = drawn;
                if !send(&mut socket, wire::size(drawn)) {
                    return "The stream closed".into();
                }
            }
            if let Some(seq) = newest.filter(|_| acked.elapsed() >= ACK_EVERY) {
                acked = Instant::now();
                if !send(&mut socket, wire::ack(seq)) {
                    return "The stream closed".into();
                }
            }
        }
        let _ = socket.close(None);
        String::new()
    }
}

fn address(url: &str, again: bool, drawn: u32) -> String {
    let mut url = url.to_string();
    if again {
        url.push_str("&again");
    }
    if drawn > 0 {
        url.push_str(&format!("&size={drawn}"));
    }
    url
}

/// Opens the socket with every wait bounded, so a daemon that takes the connection and then says nothing can't keep
/// the worker from seeing the feed dropped.
fn connect(url: &str, within: Duration) -> Result<WebSocket<MaybeTlsStream<TcpStream>>, String> {
    let host = url.strip_prefix("ws://").and_then(|rest| rest.split('/').next()).ok_or("Not a loopback stream")?;
    let addr = host.to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("No address for the stream")?;
    let tcp = TcpStream::connect_timeout(&addr, within).map_err(|e| e.to_string())?;
    let _ = tcp.set_read_timeout(Some(within));
    let _ = tcp.set_write_timeout(Some(within));
    tungstenite::client(url, MaybeTlsStream::Plain(tcp)).map(|(socket, _)| socket).map_err(|e| e.to_string())
}

/// False once the socket can't take more.
fn send(socket: &mut WebSocket<MaybeTlsStream<TcpStream>>, v: serde_json::Value) -> bool {
    socket.send(Ws::Text(v.to_string().into())).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn a_daemon_that_never_answers_the_handshake_fails_the_connect() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}/stream", listener.local_addr().unwrap());
        let began = Instant::now();
        assert!(connect(&url, Duration::from_millis(200)).is_err());
        assert!(began.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn a_reconnect_asks_for_the_size_the_picture_is_drawn() {
        assert_eq!(address("ws://h/stream?bitrate=1", false, 0), "ws://h/stream?bitrate=1");
        assert_eq!(address("ws://h/stream?bitrate=1", true, 1032), "ws://h/stream?bitrate=1&again&size=1032");
    }

    /// The first thing a feed says to a stream that opens with `device`, once its picture is drawn 1032 pixels long.
    fn first_said(device: &str) -> serde_json::Value {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let feed = Feed::open(format!("ws://{}/stream?bitrate=1", listener.local_addr().unwrap()), true, || {});
        let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
        socket.send(Ws::text(device)).unwrap();
        let began = Instant::now();
        while feed.screen().is_none() && began.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        feed.set_drawn(1032);
        // Longer than the feed takes to come round to what it has to say.
        std::thread::sleep(Duration::from_millis(100));
        feed.send(Input::Press("home"));
        serde_json::from_str(&socket.read().unwrap().into_text().unwrap()).unwrap()
    }

    #[test]
    fn a_stream_that_takes_sizes_is_told_how_long_the_picture_is_drawn() {
        let device = r#"{"type":"device","screen":{"width":1080,"height":2424},"features":{"size":true}}"#;
        assert_eq!(first_said(device), wire::size(1032));
    }

    #[test]
    fn a_stream_from_before_sizes_is_not_told_one() {
        assert_eq!(first_said(r#"{"type":"device","screen":{"width":1080,"height":2424}}"#), Input::Press("home").json());
    }

    /// Against a running stream: `ZOES_DEVICE_STREAM=ws://…/api/devices/<id>/stream cargo test -p device`.
    #[test]
    fn a_live_stream_decodes_to_pictures() {
        let Ok(url) = std::env::var("ZOES_DEVICE_STREAM") else { return };
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        let feed = Feed::open(url, true, move || {
            seen.fetch_add(1, Ordering::Relaxed);
        });
        std::thread::sleep(Duration::from_secs(5));
        let (w, h) = feed.picture().expect("a picture").size();
        eprintln!("{} wakes in 5s, {w}x{h}, error {:?}", count.load(Ordering::Relaxed), feed.error());
        assert!(w > 0 && h > 0);
        #[cfg(target_os = "macos")]
        {
            let format = objc2_core_video::CVPixelBufferGetPixelFormatType(&feed.picture().expect("a picture").buffer());
            assert_eq!(format, objc2_core_video::kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);
        }
    }
}
