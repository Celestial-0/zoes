use serde_json::Value;
use std::cell::RefCell;
use std::fmt::Write as _;
use std::future::Future;
use std::net::{TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};
use web::design::{Binding, Blocked, Bounds, CaptureRequest, DesignSurface, Device, Event, Gesture, Layout, Mode, Shortcut, Stage, Zoom, capture};
use web::{Parent, Rect};

const KYOTO: &str = include_str!("kyoto.html");
const ISOLATION: &str = include_str!("isolation.html");
const STATIC: &str = include_str!("static.html");

type Events = Rc<RefCell<Vec<Event>>>;

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out: PathBuf = std::env::args_os().nth(1).ok_or("usage: design_surface <out-dir>")?.into();
    std::fs::create_dir_all(&out)?;
    let (window, parent) = window()?;
    let mut report = String::new();
    let mut ok = true;

    let net = Net::start()?;
    writeln!(report, "Zoes Design M0 render spike: WKWebView, macOS {}", macos_version())?;
    writeln!(report, "A loopback TCP server ({}) and a UDP socket (127.0.0.1:{}) count every connection or packet a page makes.", net.http, net.udp_port)?;
    let control = net.positive_control()?;
    ok &= control;
    writeln!(
        report,
        "  {} positive control: one connection and one packet made by this program moved the counters (tcp {}, udp {})",
        if control { "ok  " } else { "FAIL" },
        net.tcp.load(Ordering::SeqCst),
        net.udp.load(Ordering::SeqCst)
    )?;
    writeln!(report, "  the PNG on disk the pages try to read: {} ({} bytes)\n", net.file_path.display(), std::fs::metadata(&net.file_path)?.len())?;

    ok &= isolation(&parent, &net, &mut report)?;
    ok &= statics(&parent, &net, &mut report)?;
    ok &= picks(&parent, &mut report)?;
    ok &= sizing(&parent, &mut report)?;
    ok &= same_lines(&parent, &window, &out, &mut report)?;
    ok &= canvas(&parent, &mut report)?;
    ok &= hand(&parent, &window, &mut report)?;
    ok &= typing(&parent, &window, &mut report)?;
    ok &= selection(&parent, &out, &mut report)?;
    ok &= stepping(&parent, &mut report)?;
    ok &= pointer(&parent, &out, &mut report)?;
    ok &= measuring(&parent, &mut report)?;
    ok &= captures(&parent, &out, &mut report)?;
    ok &= sharpness(&parent, &window, &out, &mut report)?;
    writeln!(report, "{}", if ok { "ALL CHECKS PASSED" } else { "SOME CHECKS FAILED" })?;

    std::fs::write(out.join("m0-isolation.txt"), &report)?;
    std::io::Write::write_all(&mut std::io::stdout(), report.as_bytes())?;
    if ok { Ok(()) } else { Err("a check failed; see the report".into()) }
}

fn binding() -> Binding {
    Binding { host_id: "host-test".into(), design_id: "0194b3a0-0000-7000-8000-000000000001".into(), content_rev: 8 }
}

const PANE: Rect = Rect { x: 0., y: 0., width: 900., height: 700. };

fn lay(surface: &DesignSurface, stage: &Stage) -> Layout {
    let layout = Layout::new(stage, (PANE.width, PANE.height));
    surface.place(PANE, &layout, true);
    layout
}

fn at(device: Device, percent: f32) -> Stage {
    Stage { device, zoom: Zoom::Percent(percent), ..Stage::default() }
}

fn pump(ms: u64) {
    use objc2_foundation::{NSDate, NSRunLoop};
    NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(ms as f64 / 1000.));
}

fn until(what: &str, secs: u64, mut done: impl FnMut() -> bool) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(secs);
    while !done() {
        if Instant::now() > end {
            return Err(format!("timed out waiting for {what}"));
        }
        pump(5);
    }
    Ok(())
}

fn block_on<T>(future: impl Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
        pump(2);
    }
}

fn probe(surface: &DesignSurface, js: &str) -> Option<Value> {
    let answer = surface.probe(js);
    let mut text = None;
    until("a probe answer", 10, || {
        text = answer.try_recv().ok();
        text.is_some()
    })
    .ok()?;
    text?.parse().ok()
}

fn open_surface(parent: &Parent) -> Result<(DesignSurface, Events), Box<dyn std::error::Error>> {
    let events: Events = Rc::default();
    let sink = events.clone();
    let surface = DesignSurface::new(parent, move |event| sink.borrow_mut().push(event))?.with_state_probe();
    Ok((surface, events))
}

fn ready(events: &Events) -> bool {
    events.borrow().iter().any(|e| matches!(e, Event::Ready(_)))
}

struct Net {
    http: String,
    tcp: Arc<AtomicUsize>,
    udp: Arc<AtomicUsize>,
    udp_port: u16,
    file_path: PathBuf,
}

impl Net {
    fn start() -> Result<Self, Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let http = format!("http://{}", listener.local_addr()?);
        let tcp = Arc::new(AtomicUsize::new(0));
        let counter = tcp.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                counter.fetch_add(1, Ordering::SeqCst);
                drop(stream);
            }
        });
        let socket = UdpSocket::bind("127.0.0.1:0")?;
        let udp_port = socket.local_addr()?.port();
        let udp = Arc::new(AtomicUsize::new(0));
        let counter = udp.clone();
        std::thread::spawn(move || {
            let mut packet = [0; 2048];
            while socket.recv_from(&mut packet).is_ok() {
                counter.fetch_add(1, Ordering::SeqCst);
            }
        });
        let file_path = std::env::temp_dir().join("zoes-design-probe.png");
        image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 30, 30, 255])).save(&file_path)?;
        Ok(Self { http, tcp, udp, udp_port, file_path })
    }

    fn fill(&self, html: &str) -> String {
        html.replace("__NET__", &self.http).replace("__FILE__", &format!("file://{}", self.file_path.display())).replace("__UDP__", &self.udp_port.to_string())
    }

    fn seen(&self) -> (usize, usize) {
        (self.tcp.load(Ordering::SeqCst), self.udp.load(Ordering::SeqCst))
    }

    fn positive_control(&self) -> Result<bool, Box<dyn std::error::Error>> {
        let before = self.seen();
        std::net::TcpStream::connect(self.http.trim_start_matches("http://"))?;
        UdpSocket::bind("127.0.0.1:0")?.send_to(b"x", ("127.0.0.1", self.udp_port))?;
        let end = Instant::now() + Duration::from_secs(3);
        while self.seen() != (before.0 + 1, before.1 + 1) && Instant::now() < end {
            pump(10);
        }
        Ok(self.seen() == (before.0 + 1, before.1 + 1))
    }
}

enum Judged {
    Blocked,
    Works,
    Attempt,
}

fn judged(name: &str) -> Judged {
    match name {
        "fragment link #target" => Judged::Works,
        "sendBeacon http"
        | "iframe src http"
        | "form submit to http"
        | "download via a[download]"
        | "input[type=file].click()"
        | "window.top.location = http"
        | "location = http"
        | "location = mailto:"
        | "location = zoommtg:// (app scheme)"
        | "meta refresh to http" => Judged::Attempt,
        _ => Judged::Blocked,
    }
}

fn isolation(parent: &Parent, net: &Net, report: &mut String) -> Result<bool, Box<dyn std::error::Error>> {
    writeln!(report, "== Isolation, Preview mode (scripts run; the fixture tries to get out) ==")?;
    let (surface, events) = open_surface(parent)?;
    lay(&surface, &Stage::default());
    let before = net.seen();
    surface.load(binding(), net.fill(ISOLATION).as_bytes(), Mode::Preview);
    until("the probe page", 20, || ready(&events))?;
    let names: Vec<String> = probe(&surface, "JSON.stringify(window.__names)").and_then(|v| serde_json::from_str(v.as_str()?).ok()).ok_or("no probe names")?;
    let start = probe(&surface, "window.__where()").and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    writeln!(report, "page address: {start}")?;
    writeln!(report, "  ok = the page's own answer says blocked; info = only judged by the counters and the page address below")?;
    let mut ok = true;
    for name in &names {
        let seen = events.borrow().len();
        let key = serde_json::to_string(name)?;
        probe(&surface, &format!("window.__go({key})"));
        let mut result = None;
        until(name, 10, || {
            result = probe(&surface, &format!("window.__out[{key}] ?? null")).and_then(|v| v.as_str().map(String::from));
            result.is_some()
        })?;
        pump(450);
        let result = result.unwrap_or_default();
        let notes: Vec<String> = events.borrow()[seen..]
            .iter()
            .filter_map(|e| match e {
                Event::Blocked(Blocked::Navigation(url)) => Some(format!("app refused navigation to {url}")),
                Event::Blocked(Blocked::Window(url)) => Some(format!("app refused window for {url}")),
                Event::Blocked(Blocked::Download) => Some("app refused a download".into()),
                _ => None,
            })
            .collect();
        let (mark, pass) = match judged(name) {
            Judged::Blocked => (if result.starts_with("blocked") { "ok  " } else { "FAIL" }, result.starts_with("blocked")),
            Judged::Works => (if result.starts_with("works") { "ok  " } else { "FAIL" }, result.starts_with("works")),
            Judged::Attempt => ("info", true),
        };
        ok &= pass;
        let note = if notes.is_empty() { String::new() } else { format!(" [{}]", notes.join("; ")) };
        writeln!(report, "  {mark} {name}: {result}{note}")?;
    }
    let end = probe(&surface, "window.__where()").and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    let stayed = start == end;
    ok &= stayed;
    writeln!(report, "  {} the page is still at its own address after every attempt: {end}", if stayed { "ok  " } else { "FAIL" })?;
    pump(500);
    let after = net.seen();
    let quiet = after == before;
    ok &= quiet;
    writeln!(
        report,
        "  {} network the page reached (fetch, XHR, image, script, beacon, iframe, form, WebSocket, WebRTC STUN, refresh): tcp +{}, udp +{}",
        if quiet { "ok  " } else { "FAIL" },
        after.0 - before.0,
        after.1 - before.1
    )?;
    writeln!(report)?;

    writeln!(report, "== Isolation, Select mode (the page's own scripts are off) ==")?;
    let (surface, events) = open_surface(parent)?;
    lay(&surface, &Stage::default());
    surface.load(binding(), net.fill(ISOLATION).as_bytes(), Mode::Select);
    until("the page to be laid out", 20, || ready(&events))?;
    pump(500);
    let ran = probe(&surface, "String(window.__ran)");
    let off = ran == Some(Value::String("undefined".into()));
    ok &= off;
    writeln!(report, "  {} the page's inline script ran: {}", if off { "ok  " } else { "FAIL" }, if off { "no" } else { "YES" })?;
    writeln!(report)?;
    Ok(ok)
}

fn statics(parent: &Parent, net: &Net, report: &mut String) -> Result<bool, Box<dyn std::error::Error>> {
    let mut ok = true;
    for mode in [Mode::Select, Mode::Preview] {
        writeln!(
            report,
            "== Static loads, {mode:?} mode (stylesheet, @import, url(), @font-face, img, srcset, iframe, video, audio, object, embed, link prefetch/preconnect/dns-prefetch/icon, ping, meta refresh) =="
        )?;
        let (surface, events) = open_surface(parent)?;
        lay(&surface, &Stage::default());
        let before = net.seen();
        surface.load(binding(), net.fill(STATIC).as_bytes(), mode);
        until("the static page", 20, || ready(&events))?;
        pump(1800);
        let widths = probe(&surface, "JSON.stringify(['http', 'srcset', 'file', 'data'].map(id => document.getElementById(id).naturalWidth))")
            .and_then(|v| serde_json::from_str::<Vec<u32>>(v.as_str()?).ok())
            .unwrap_or_default();
        let images = widths.first() == Some(&0) && widths.get(2) == Some(&0) && widths.get(3) == Some(&1);
        ok &= images;
        writeln!(
            report,
            "  {} naturalWidth of the http image, the srcset image, the file:// image (a real PNG, 4 px wide) and an embedded data: image (1 px wide): {widths:?}; wanted [0, _, 0, 1]",
            if images { "ok  " } else { "FAIL" }
        )?;
        let after = net.seen();
        let quiet = after == before;
        ok &= quiet;
        writeln!(
            report,
            "  {} network the page reached: tcp +{}, udp +{}; page address after the 1 s meta refresh: {}",
            if quiet { "ok  " } else { "FAIL" },
            after.0 - before.0,
            after.1 - before.1,
            probe(&surface, "location.protocol + '//' + location.host").unwrap_or_default()
        )?;
        for event in events.borrow().iter() {
            if let Event::Blocked(Blocked::Navigation(url)) = event {
                writeln!(report, "  app refused navigation to {url}")?;
            }
        }
        writeln!(report)?;
    }
    Ok(ok)
}

fn picks(parent: &Parent, report: &mut String) -> Result<bool, Box<dyn std::error::Error>> {
    writeln!(report, "== Element pick (Select mode, Kyoto fixture) ==")?;
    let (surface, events) = open_surface(parent)?;
    lay(&surface, &Stage::default());
    surface.load(binding(), KYOTO.as_bytes(), Mode::Select);
    until("the Kyoto page", 20, || ready(&events))?;
    let count = probe(&surface, "window.__els = [...document.querySelectorAll('body, body *')].filter(e => e instanceof HTMLElement); window.__els.length")
        .and_then(|v| v.as_u64())
        .ok_or("no elements")? as usize;
    let (mut picked, mut skipped, mut cut, mut failures) = (0, 0, 0, Vec::new());
    let mut samples = Vec::new();
    for i in 0..count {
        let seen = events.borrow().len();
        probe(&surface, &format!("window.__els[{i}].dispatchEvent(new MouseEvent('click', {{bubbles: true, cancelable: true}})); 1"));
        let mut pick = None;
        let _ = until("a pick", 1, || {
            pick = events.borrow()[seen..].iter().find_map(|e| if let Event::Picked(p) = e { Some(p.clone()) } else { None });
            pick.is_some()
        });
        let Some(pick) = pick else {
            skipped += 1;
            continue;
        };
        picked += 1;
        cut += usize::from(pick.truncated);
        let selector = serde_json::to_string(&pick.selector)?;
        let check = probe(
            &surface,
            &format!("(() => {{ const f = document.querySelectorAll({selector}); const el = window.__els[{i}]; const r = el.getBoundingClientRect(); const t = Array.from(el.innerText.replace(/\\s+/g, ' ').trim()); return JSON.stringify([f.length, f[0] === el, r.left, r.top, r.width, r.height, el.localName, t.length > 40, t.slice(0, 40).join('')]); }})()"),
        )
        .and_then(|v| serde_json::from_str::<Vec<Value>>(v.as_str()?).ok())
        .unwrap_or_default();
        let near = |k: usize, want: f32| check.get(k).and_then(Value::as_f64).is_some_and(|got| (got as f32 - want).abs() < 0.01);
        let good = check.first().and_then(Value::as_u64) == Some(1)
            && check.get(1) == Some(&Value::Bool(true))
            && near(2, pick.bounds.x)
            && near(3, pick.bounds.y)
            && near(4, pick.bounds.width)
            && near(5, pick.bounds.height)
            && check.get(6).and_then(Value::as_str) == Some(pick.tag.as_str())
            && check.get(7) == Some(&Value::Bool(pick.truncated))
            && check.get(8).and_then(Value::as_str) == Some(pick.text.as_str())
            && pick.binding == binding()
            && web::design::valid_selector(&pick.selector)
            && !pick.label.is_empty();
        if !good {
            failures.push(format!("{} -> {check:?}", pick.selector));
        }
        if i % 9 == 0 {
            samples.push(format!(
                "{:<46} label {:?} {}x{} at {},{}",
                pick.selector, pick.label, pick.bounds.width, pick.bounds.height, pick.bounds.x, pick.bounds.y
            ));
        }
    }
    let mut ok = failures.is_empty() && picked > 30 && cut > 0 && cut < picked;
    writeln!(
        report,
        "  {} {count} elements clicked; {picked} picked, {skipped} skipped (no box); every selector resolved to exactly that one element, with its bounds, tag and the app's binding, and its text sample and truncated flag agree with the page ({cut} were cut at 40); failures: {}",
        if ok { "ok  " } else { "FAIL" },
        failures.len()
    )?;
    for failure in &failures {
        writeln!(report, "    FAIL {failure}")?;
    }
    for sample in samples {
        writeln!(report, "    e.g. {sample}")?;
    }

    let seen = events.borrow().len();
    probe(&surface, "document.querySelector('nav a[href^=\"https\"]').dispatchEvent(new MouseEvent('click', {bubbles: true, cancelable: true})); 1");
    pump(400);
    let navigated = events.borrow()[seen..].iter().any(|e| matches!(e, Event::Blocked(_)));
    let linked = events.borrow()[seen..].iter().any(|e| matches!(e, Event::Picked(_)));
    ok &= linked && !navigated;
    writeln!(report, "  {} clicking an external link picks it and does not follow it", if linked && !navigated { "ok  " } else { "FAIL" })?;

    let seen = events.borrow().len();
    let escape = "document.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true, cancelable: true})); 1";
    probe(&surface, escape);
    let dropped = until("the selection to go", 2, || events.borrow()[seen..].iter().any(|e| matches!(e, Event::PickEnded))).is_ok()
        && probe(&surface, "window.__zoesDesign.picked().selected") == Some(Value::Null);
    let seen = events.borrow().len();
    probe(&surface, "window.__els[3].dispatchEvent(new MouseEvent('click', {bubbles: true, cancelable: true})); 1");
    let picks_on = until("another pick", 2, || events.borrow()[seen..].iter().any(|e| matches!(e, Event::Picked(_)))).is_ok();
    ok &= dropped && picks_on;
    writeln!(report, "  {} Esc with an element picked drops its box and the picker goes on", if dropped && picks_on { "ok  " } else { "FAIL" })?;
    probe(&surface, escape);
    pump(200);
    probe(&surface, escape);
    let seen = events.borrow().len();
    probe(&surface, "window.__els[3].dispatchEvent(new MouseEvent('click', {bubbles: true, cancelable: true})); 1");
    let picks_on = until("another pick", 2, || events.borrow()[seen..].iter().any(|e| matches!(e, Event::Picked(_)))).is_ok();
    ok &= picks_on;
    writeln!(report, "  {} Esc with nothing picked leaves the picker on", if picks_on { "ok  " } else { "FAIL" })?;

    let (surface, events) = open_surface(parent)?;
    lay(&surface, &Stage::default());
    surface.load(binding(), KYOTO.as_bytes(), Mode::Preview);
    until("the Kyoto preview", 20, || ready(&events))?;
    let seen = events.borrow().len();
    let forged =
        format!("{{\"kind\":\"pick\",\"t\":\"{}\",\"selector\":\"h1\",\"label\":\"x\",\"tag\":\"h1\",\"x\":0,\"y\":0,\"w\":1,\"h\":1}}", "0".repeat(32));
    let big = format!("{{\"kind\":\"ended\",\"t\":\"{}\"}}", "x".repeat(6000));
    for body in [&forged, &big, &"not json".to_string()] {
        probe(&surface, &format!("window.ipc.postMessage({}); 1", serde_json::to_string(body)?));
    }
    pump(400);
    let rejected: Vec<_> = events.borrow()[seen..].iter().filter_map(|e| if let Event::Rejected(r) = e { Some(*r) } else { None }).collect();
    let none_heard = !events.borrow()[seen..].iter().any(|e| matches!(e, Event::Picked(_) | Event::PickEnded));
    let pass = none_heard && rejected.len() == 3;
    ok &= pass;
    writeln!(
        report,
        "  {} a Preview page forging a pick, an oversize message and junk through window.ipc: refused as {rejected:?}",
        if pass { "ok  " } else { "FAIL" }
    )?;
    writeln!(report)?;
    Ok(ok)
}

fn sizing(parent: &Parent, report: &mut String) -> Result<bool, Box<dyn std::error::Error>> {
    writeln!(report, "== Viewport before scaling (Preview mode, pane 900x700 logical px) ==")?;
    let (surface, events) = open_surface(parent)?;
    lay(&surface, &Stage::default());
    surface.load(binding(), KYOTO.as_bytes(), Mode::Preview);
    until("the Kyoto preview", 20, || ready(&events))?;
    let mut ok = true;
    for (name, device) in [("desktop", Device::Desktop), ("tablet", Device::Tablet), ("phone", Device::Phone)] {
        for zoom in [Zoom::Fit, Zoom::Percent(50.), Zoom::Percent(62.7), Zoom::Percent(100.), Zoom::Percent(150.)] {
            surface.set_device(device);
            let layout = lay(&surface, &Stage { device, zoom, ..Stage::default() });
            pump(350);
            let measured = probe(&surface, "JSON.stringify([innerWidth, innerHeight, devicePixelRatio])")
                .and_then(|v| serde_json::from_str::<Vec<f64>>(v.as_str()?).ok())
                .unwrap_or_default();
            let viewport = device.viewport();
            let pass = measured.len() == 3 && measured[0] == f64::from(viewport.width) && (measured[1] - f64::from(viewport.height)).abs() <= 1.;
            ok &= pass;
            writeln!(
                report,
                "  {} {name:<7} {zoom:<16} {:>3}%: frame {}x{} px, shown {}x{} at {},{}; page measures {}x{} CSS px (device {}x{}), devicePixelRatio {}",
                if pass { "ok  " } else { "FAIL" },
                layout.percent,
                layout.frame.0,
                layout.frame.1,
                layout.visible.width,
                layout.visible.height,
                layout.visible.x,
                layout.visible.y,
                measured.first().copied().unwrap_or_default(),
                measured.get(1).copied().unwrap_or_default(),
                viewport.width,
                viewport.height,
                measured.get(2).copied().unwrap_or_default(),
                zoom = format!("{zoom:?}"),
            )?;
        }
    }
    writeln!(report)?;
    Ok(ok)
}

const LINES: &str = "JSON.stringify((() => { \
    const words = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT), all = []; \
    for (let node; (node = words.nextNode());) { \
        const range = document.createRange(); \
        range.selectNodeContents(node); \
        for (const r of range.getClientRects()) all.push([r.left, r.top, r.width, r.height]); \
    } \
    return all; \
})())";
const SMALL: &str = "<p style='font:9px/1.4 Arial;width:300px'>Ancient temples, quiet alleyways and the lingering light of a city in slow motion.</p>\
    <p style='font:13px Georgia;width:415px;border:1px solid'>Ancient temples, quiet alleyways and the lingering light of a city in slow motion.</p>";

fn same_lines(parent: &Parent, window: &objc2_app_kit::NSWindow, out: &Path, report: &mut String) -> Result<bool, Box<dyn std::error::Error>> {
    use objc2_app_kit::NSEventType;
    writeln!(report, "== The same lines at every zoom (Kyoto fixture and small type, 1280x860) ==")?;
    let mut ok = true;
    let mut check = |report: &mut String, pass: bool, what: String| {
        ok &= pass;
        writeln!(report, "  {} {what}", if pass { "ok  " } else { "FAIL" })
    };
    let html = KYOTO.replacen("<header", &format!("{SMALL}<header"), 1);
    let (surface, events) = open_surface(parent)?;
    lay(&surface, &at(Device::Desktop, 100.));
    surface.load(binding(), html.as_bytes(), Mode::Select);
    until("the Kyoto page", 20, || ready(&events))?;
    drawn_though_covered(window);
    let lines = || {
        pump(400);
        probe(&surface, LINES).and_then(|v| serde_json::from_str::<Vec<[f64; 4]>>(v.as_str()?).ok()).unwrap_or_default()
    };
    let full = lines();
    let plain = decode(&block_on(capture(parent, binding(), html.as_bytes(), CaptureRequest::new(Device::Desktop.viewport())))?.png);
    for percent in [16., 28., 51., 71., 99., 250.] {
        let layout = lay(&surface, &at(Device::Desktop, percent));
        let now = lines();
        on_screen(window)?.save(out.join(format!("lines-{percent}.png")))?;
        let off = full.iter().zip(&now).flat_map(|(a, b)| a.iter().zip(b).map(|(a, b)| (a - b).abs())).fold(0., f64::max);
        let same = full.len() > 10 && now.len() == full.len() && off < 0.1;
        check(report, same, format!("{percent}%: {} lines for {} at 100%, none further than {off:.2} CSS px off", now.len(), full.len()))?;

        let mut request = CaptureRequest::new(Device::Desktop.viewport());
        request.shown = Some(layout);
        let shown = decode(&block_on(capture(parent, binding(), html.as_bytes(), request))?.png);
        let [small, want] = [&shown, &plain].map(|p| image::imageops::resize(p, 160, 108, image::imageops::FilterType::Triangle));
        let differs = small.iter().zip(want.iter()).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / small.len() as f64;
        let sized = f64::from(shown.width()) == f64::from(layout.frame.0) * window.backingScaleFactor();
        check(report, differs < 2. && sized, format!("its capture is {} px wide and {differs:.2} of 255 off the page at its own size", shown.width()))?;
    }

    let small = lay(&surface, &at(Device::Desktop, 28.));
    pump(300);
    let title = "JSON.stringify((r => [r.left + r.width / 2, r.top + r.height / 2])(document.querySelector('h1').getBoundingClientRect()))";
    let [x, y] = probe(&surface, title).and_then(|v| serde_json::from_str::<[f32; 2]>(v.as_str()?).ok()).ok_or("no title")?;
    let on = small.placement.to_pane(Bounds { x, y, width: 0., height: 0. });
    let content = window.contentView().ok_or("no content view")?;
    let place = objc2_foundation::NSPoint::new(on.x.into(), content.frame().size.height - f64::from(on.y));
    let page = content.hitTest(place).ok_or("no view under the pointer")?;
    page.mouseDown(&*mouse(window, NSEventType::LeftMouseDown, place)?);
    pump(60);
    page.mouseUp(&*mouse(window, NSEventType::LeftMouseUp, place)?);
    pump(300);
    let picked = events.borrow().iter().rev().find_map(|e| if let Event::Picked(p) = e { Some(p.tag.clone()) } else { None });
    check(report, picked.as_deref() == Some("h1"), format!("a real click on the title at 28% picks {picked:?}"))?;
    writeln!(report)?;
    Ok(ok)
}

fn mouse(
    window: &objc2_app_kit::NSWindow,
    kind: objc2_app_kit::NSEventType,
    at: objc2_foundation::NSPoint,
) -> Result<objc2::rc::Retained<objc2_app_kit::NSEvent>, Box<dyn std::error::Error>> {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags};
    NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        kind,
        at,
        NSEventModifierFlags::empty(),
        0.,
        window.windowNumber(),
        None,
        0,
        1,
        1.,
    )
    .ok_or_else(|| "no event".into())
}

fn gestures(events: &Events, from: usize) -> Vec<Gesture> {
    events.borrow()[from..].iter().filter_map(|e| if let Event::Canvas(g) = e { Some(*g) } else { None }).collect()
}

fn done(surface: &DesignSurface, events: &Events, js: &str) -> Vec<Gesture> {
    let from = events.borrow().len();
    probe(surface, &format!("(() => {{ {js} }})(); 1"));
    pump(120);
    gestures(events, from)
}

const WHEEL: &str = "document.querySelector('h1').dispatchEvent(new WheelEvent('wheel', {deltaY: -10, clientX: 300, clientY: 200, metaKey: true, bubbles: true, cancelable: true}));";
const DRAG: &str = "const go = (type, x, y, button) => document.querySelector('h1').dispatchEvent(new MouseEvent(type, {screenX: x, screenY: y, button, bubbles: true, cancelable: true}));";

fn key(key: &str, options: &str) -> String {
    format!("document.body.dispatchEvent(new KeyboardEvent('keydown', {{key: '{key}', bubbles: true, cancelable: true{options}}}));")
}

fn canvas(parent: &Parent, report: &mut String) -> Result<bool, Box<dyn std::error::Error>> {
    writeln!(report, "== Moving the canvas from over the page (Kyoto fixture) ==")?;
    let mut ok = true;
    let mut check = |report: &mut String, pass: bool, what: &str, got: &dyn std::fmt::Debug| {
        ok &= pass;
        writeln!(report, "  {} {what}: {got:?}", if pass { "ok  " } else { "FAIL" })
    };
    let (surface, events) = open_surface(parent)?;
    lay(&surface, &Stage::default());
    surface.load(binding(), KYOTO.as_bytes(), Mode::Select);
    until("the Kyoto page", 20, || ready(&events))?;

    let got = done(&surface, &events, WHEEL);
    let zooms = matches!(got[..], [Gesture::Zoom { at: (300., 200.), by }] if (by - 0.1f32.exp()).abs() < 1e-3);
    check(report, zooms, "a wheel with Cmd asks for a zoom at the pointer", &got)?;
    let got = done(&surface, &events, &WHEEL.replace("metaKey: true", "metaKey: false"));
    check(report, got.is_empty(), "with the Select tool a plain wheel is the page's to scroll", &got)?;
    let got = done(
        &surface,
        &events,
        &format!("{DRAG} go('mousedown', 100, 100, 1); go('mousemove', 130, 90, 1); go('mousemove', 150, 80, 1); go('mouseup', 150, 80, 1);"),
    );
    check(report, got == [Gesture::Pan { by: (30., -10.) }, Gesture::Pan { by: (20., -10.) }], "a middle-button drag pans", &got)?;
    let from = events.borrow().len();
    let got = done(
        &surface,
        &events,
        &format!("{DRAG} go('mousedown', 100, 100, 0); go('mousemove', 130, 90, 0); go('mouseup', 130, 90, 0); go('click', 130, 90, 0);"),
    );
    let picked = events.borrow()[from..].iter().any(|e| matches!(e, Event::Picked(_)));
    check(report, got.is_empty() && picked, "a left drag with the Select tool doesn't pan, and its click picks", &got)?;
    surface.grip(true);
    let from = events.borrow().len();
    let got = done(
        &surface,
        &events,
        &format!("{DRAG} go('mousedown', 100, 100, 0); go('mousemove', 130, 90, 0); go('mouseup', 130, 90, 0); go('click', 130, 90, 0);"),
    );
    let picked = events.borrow()[from..].iter().any(|e| matches!(e, Event::Picked(_)));
    check(report, got == [Gesture::Pan { by: (30., -10.) }] && !picked, "with the Hand it pans and picks nothing", &got)?;
    surface.grip(false);
    let mut heard = Vec::new();
    for (k, options) in [
        ("v", ""),
        ("h", ""),
        ("p", ""),
        ("=", ", metaKey: true"),
        ("-", ", metaKey: true"),
        ("0", ", metaKey: true"),
        (")", ", code: 'Digit0', shiftKey: true"),
        ("!", ", code: 'Digit1', shiftKey: true"),
        ("1", ", metaKey: true"),
        ("0", ", code: 'Digit0'"),
        ("x", ""),
        ("c", ", metaKey: true"),
        ("v", ", metaKey: true"),
    ] {
        heard.extend(done(&surface, &events, &key(k, options)));
    }
    let want =
        [Shortcut::Select, Shortcut::Hand, Shortcut::Preview, Shortcut::In, Shortcut::Out, Shortcut::Fit, Shortcut::Actual, Shortcut::Fit].map(Gesture::Key);
    check(report, heard == want, "V H P, Cmd with = - 0 and Shift with 0 1 are reported, and X, 0, Cmd+1, Cmd+C and Cmd+V aren't", &heard)?;
    let got = done(&surface, &events, &format!("{} {}", key(" ", ""), key(" ", "").replace("keydown", "keyup")));
    check(report, got == [Gesture::SpaceDown(true), Gesture::SpaceDown(false)], "Space down and up holds and drops the hand", &got)?;

    let (surface, events) = open_surface(parent)?;
    lay(&surface, &Stage::default());
    surface.load(binding(), KYOTO.as_bytes(), Mode::Preview);
    until("the Kyoto preview", 20, || ready(&events))?;
    let forged =
        format!("{WHEEL} {DRAG} go('mousedown', 0, 0, 1); go('mousemove', 9, 9, 1); go('mouseup', 9, 9, 1); {} {}", key("=", ", metaKey: true"), key(" ", ""));
    let got = done(&surface, &events, &forged);
    check(report, got.is_empty(), "in Preview, gestures the page's own script makes up are not heard", &got)?;
    writeln!(report)?;
    Ok(ok)
}

/// A two-finger scroll as the system makes one, of `dx` and `dy` screen pixels, over the middle of the page.
fn scroll(view: &objc2_app_kit::NSView, dx: i32, dy: i32) -> Result<(), Box<dyn std::error::Error>> {
    use objc2_core_graphics::{CGDisplayBounds, CGEvent, CGMainDisplayID, CGScrollEventUnit};
    let event = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 2, dy, dx, 0).ok_or("no scroll event")?;
    let height = CGDisplayBounds(CGMainDisplayID()).size.height;
    CGEvent::set_location(Some(&event), objc2_core_foundation::CGPoint { x: 450., y: height - 420. });
    view.scrollWheel(&*objc2_app_kit::NSEvent::eventWithCGEvent(&event).ok_or("no event")?);
    pump(200);
    Ok(())
}

/// Mouse events made by AppKit and given to this program's own page view, which the page can tell from made-up ones.
fn hand(parent: &Parent, window: &objc2_app_kit::NSWindow, report: &mut String) -> Result<bool, Box<dyn std::error::Error>> {
    use objc2_app_kit::NSEventType;
    use objc2_foundation::NSPoint;
    writeln!(report, "== A drag made of real AppKit events (Select mode, middle of the page) ==")?;
    let mut ok = true;
    for percent in [50., 100.] {
        let (surface, events) = open_surface(parent)?;
        lay(&surface, &at(Device::Desktop, percent));
        surface.load(binding(), KYOTO.as_bytes(), Mode::Select);
        until("the Kyoto page", 20, || ready(&events))?;
        surface.grip(true);
        pump(300);
        let content = window.contentView().ok_or("no content view")?;
        let view = content.hitTest(NSPoint::new(450., 420.)).ok_or("no view under the pointer")?;
        let from = events.borrow().len();
        for (kind, x, y) in [
            (NSEventType::LeftMouseDown, 450., 420.),
            (NSEventType::LeftMouseDragged, 470., 430.),
            (NSEventType::LeftMouseDragged, 490., 440.),
            (NSEventType::LeftMouseUp, 490., 440.),
        ] {
            let event = mouse(window, kind, NSPoint::new(x, y))?;
            match kind {
                NSEventType::LeftMouseDown => view.mouseDown(&event),
                NSEventType::LeftMouseUp => view.mouseUp(&event),
                _ => view.mouseDragged(&event),
            }
            pump(60);
        }
        pump(300);
        let got = gestures(&events, from);
        let moved = got.iter().fold((0., 0.), |sum: (f32, f32), g| if let Gesture::Pan { by } = g { (sum.0 + by.0, sum.1 + by.1) } else { sum });
        let pass = got.first() == Some(&Gesture::Press) && moved == (40., -20.);
        ok &= pass;
        writeln!(
            report,
            "  {} at {percent}% a drag of 40 right and 20 up is heard as trusted and pans by {moved:?} screen px, whatever the page's zoom",
            if pass { "ok  " } else { "FAIL" }
        )?;
        let from = events.borrow().len();
        scroll(&view, 12, -30)?;
        let got = gestures(&events, from);
        let pass = got == [Gesture::Pan { by: (12., -30.) }];
        ok &= pass;
        writeln!(report, "  {} at {percent}% with the Hand a plain scroll of 12 and -30 pans by as much: {got:?}", if pass { "ok  " } else { "FAIL" })?;
        surface.grip(false);
        pump(100);
        let from = events.borrow().len();
        scroll(&view, 12, -30)?;
        let got = gestures(&events, from);
        ok &= got.is_empty();
        writeln!(report, "  {} at {percent}% with the Select tool it is the page's: {got:?}", if got.is_empty() { "ok  " } else { "FAIL" })?;
        probe(
            &surface,
            "document.body.style.height = '3000px'; for (const type of ['mousedown', 'click']) document.querySelector('h1').dispatchEvent(new MouseEvent(type, {bubbles: true, cancelable: true})); 1",
        );
        for (place, to, pans) in [("with room to scroll", "0", false), ("at the end of the page", "9999", true)] {
            probe(&surface, &format!("scrollTo(0, {to}); 1"));
            pump(200);
            let from = events.borrow().len();
            scroll(&view, 0, -30)?;
            let got = gestures(&events, from);
            let pass = got == if pans { vec![Gesture::Pan { by: (0., -30.) }] } else { vec![] };
            ok &= pass;
            writeln!(report, "  {} at {percent}% with an element picked, {place}: {got:?}", if pass { "ok  " } else { "FAIL" })?;
        }
    }
    writeln!(report)?;
    Ok(ok)
}

const FORM: &str = "<!doctype html><body><input id=i><dialog id=d>Sure?</dialog><script>window.heard = []; addEventListener('keydown', e => setTimeout(() => heard.push([e.key, e.defaultPrevented])));</script>";

fn press(window: &objc2_app_kit::NSWindow, chars: &str, code: u16, flags: objc2_app_kit::NSEventModifierFlags) -> Result<(), Box<dyn std::error::Error>> {
    use objc2_app_kit::{NSEvent, NSEventType};
    use objc2_foundation::{NSPoint, NSString};
    let view = window.contentView().and_then(|v| v.hitTest(NSPoint::new(450., 420.))).ok_or("no view under the pointer")?;
    let chars = NSString::from_str(chars);
    for kind in [NSEventType::KeyDown, NSEventType::KeyUp] {
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind,
            NSPoint::new(450., 420.),
            flags,
            0.,
            window.windowNumber(),
            None,
            &chars,
            &chars,
            false,
            code,
        )
        .ok_or("no event")?;
        if kind == NSEventType::KeyDown {
            view.keyDown(&event)
        } else {
            view.keyUp(&event)
        }
        pump(60);
    }
    Ok(())
}

fn typing(parent: &Parent, window: &objc2_app_kit::NSWindow, report: &mut String) -> Result<bool, Box<dyn std::error::Error>> {
    use objc2_app_kit::NSEventModifierFlags;
    use objc2_foundation::NSPoint;
    writeln!(report, "== Real AppKit keys in Preview (a page with a field) ==")?;
    let (surface, events) = open_surface(parent)?;
    lay(&surface, &at(Device::Desktop, 50.));
    surface.load(binding(), FORM.as_bytes(), Mode::Preview);
    until("the form", 20, || ready(&events))?;
    pump(300);
    let view = window.contentView().and_then(|v| v.hitTest(NSPoint::new(450., 420.))).ok_or("no view under the pointer")?;
    window.makeFirstResponder(Some(&view));
    let (plain, shift) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Shift);
    let own = [(" ", 49, plain), ("v", 9, plain), ("h", 4, plain), ("p", 35, plain), (")", 29, shift), ("!", 18, shift)];
    let mut ok = true;
    for (place, focus, want) in [("in a field", "i.focus(); 1", " vhp)!"), ("outside it", "i.blur(); i.value = ''; heard.length = 0; 1", "")] {
        probe(&surface, focus);
        let from = events.borrow().len();
        for (chars, code, flags) in own {
            press(window, chars, code, flags)?;
        }
        let got = gestures(&events, from);
        let typed = probe(&surface, "i.value").and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
        let heard = probe(&surface, "JSON.stringify(heard)").and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
        let left = heard.matches("false").count() == own.len() && !heard.contains("true");
        let pass = got.is_empty() && typed == want && left;
        ok &= pass;
        writeln!(
            report,
            "  {} {place}, Space V H P Shift+0 Shift+1 are the page's: typed {typed:?}, heard {heard}, reported {got:?}",
            if pass { "ok  " } else { "FAIL" }
        )?;
    }
    let from = events.borrow().len();
    press(window, "=", 24, NSEventModifierFlags::Command)?;
    let got = gestures(&events, from);
    let pass = got == [Gesture::Key(Shortcut::In)];
    ok &= pass;
    writeln!(report, "  {} Cmd+= still zooms: {got:?}", if pass { "ok  " } else { "FAIL" })?;
    for (what, set, leaves) in [
        ("with nothing for it in the page leaves Preview", "1", true),
        ("in a field is the page's", "i.focus(); 1", false),
        ("that closes a dialog is the page's", "i.blur(); d.showModal(); 1", false),
        ("the page prevents is the page's", "window.stop = e => e.preventDefault(); addEventListener('keydown', stop); 1", false),
        ("the page is done with leaves Preview again", "removeEventListener('keydown', stop); 1", true),
    ] {
        probe(&surface, set);
        let from = events.borrow().len();
        press(window, "\u{1b}", 53, plain)?;
        pump(100);
        let got = gestures(&events, from);
        let closed = probe(&surface, "!d.open") == Some(Value::Bool(true));
        let pass = closed && got == if leaves { vec![Gesture::Leave] } else { vec![] };
        ok &= pass;
        writeln!(report, "  {} Esc {what}: {got:?}", if pass { "ok  " } else { "FAIL" })?;
    }
    writeln!(report)?;
    Ok(ok)
}

fn selection(parent: &Parent, out: &Path, report: &mut String) -> Result<bool, Box<dyn std::error::Error>> {
    writeln!(report, "== Selection box (Select mode, Kyoto fixture) ==")?;
    let mut ok = true;
    let mut check = |report: &mut String, pass: bool, what: &str, got: &dyn std::fmt::Debug| {
        ok &= pass;
        writeln!(report, "  {} {what}: {got:?}", if pass { "ok  " } else { "FAIL" })
    };
    let (surface, events) = open_surface(parent)?;
    let fit = lay(&surface, &Stage::default());
    surface.load(binding(), KYOTO.as_bytes(), Mode::Select);
    until("the Kyoto page", 20, || ready(&events))?;
    let wait = Duration::from_secs(5);
    let clean = block_on(surface.snapshot(wait))?;
    let state =
        || probe(&surface, "JSON.stringify(window.__zoesDesign.picked())").and_then(|v| serde_json::from_str::<Value>(v.as_str()?).ok()).unwrap_or_default();
    let list = |v: &Value| -> Vec<f64> { v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default() };
    let real = || {
        probe(&surface, "JSON.stringify((r => [r.left, r.top, r.width, r.height])(document.querySelector('header h1').getBoundingClientRect()))")
            .and_then(|v| serde_json::from_str::<Vec<f64>>(v.as_str()?).ok())
            .unwrap_or_default()
    };
    let same = |a: &[f64], b: &[f64]| a.len() == 4 && a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.1);
    probe(&surface, "document.querySelector('header h1').dispatchEvent(new MouseEvent('click', {bubbles: true, cancelable: true})); 1");
    pump(200);
    let seen = state();
    check(report, same(&list(&seen["box"]), &real()), "a click boxes the element", &list(&seen["box"]))?;
    check(report, seen["handles"].as_array().is_some_and(|h| h.len() == 4), "with four corner handles", &seen["handles"])?;
    check(report, seen["hover"].is_null() && seen["tip"].is_null(), "and no hover box or label over the page's own words", &seen["tip"])?;
    let shown = block_on(surface.snapshot_with_overlays(wait))?;
    std::fs::write(out.join("selected.png"), &shown.png)?;
    let hidden = block_on(surface.snapshot(wait))?;
    check(
        report,
        decode(&hidden.png) == decode(&clean.png) && decode(&shown.png) != decode(&clean.png),
        "a snapshot shows nothing of it",
        &"identical to the one before the pick",
    )?;

    let mut handles = Vec::new();
    for percent in [30., 100., 250.] {
        let layout = lay(&surface, &at(Device::Desktop, percent));
        pump(250);
        let now = state();
        handles.push(list(&now["handles"][0]).get(2).copied().unwrap_or_default() as f32 * layout.placement.scale);
        check(report, same(&list(&now["box"]), &real()), &format!("at {percent}% the box is on the element"), &list(&now["box"]))?;
    }
    check(report, handles.iter().all(|h| (h - 8.).abs() < 0.3), "a handle keeps its 8 px on the screen, edge included", &handles)?;
    surface.set_device(Device::Phone);
    lay(&surface, &Stage { device: Device::Phone, ..Stage::default() });
    pump(400);
    check(report, same(&list(&state()["box"]), &real()), "on the phone the box follows the new layout", &list(&state()["box"]))?;
    probe(&surface, "window.scrollTo(0, 60); 1");
    pump(300);
    probe(&surface, "window.dispatchEvent(new Event('scroll')); 1");
    check(report, same(&list(&state()["box"]), &real()), "and the page's scroll", &list(&state()["box"]))?;
    surface.deselect();
    pump(100);
    check(report, state()["selected"].is_null() && state()["box"].is_null(), "the app takes it away", &state()["selected"])?;

    let mut request = CaptureRequest::new(Device::Desktop.viewport());
    request.selected = Some("header h1".into());
    request.shown = Some(fit);
    let pictured = block_on(capture(parent, binding(), KYOTO.as_bytes(), request))?;
    let plain = block_on(capture(parent, binding(), KYOTO.as_bytes(), CaptureRequest::new(Device::Desktop.viewport())))?;
    check(report, decode(&pictured.png) != decode(&plain.png), "a picture of the editor draws it when asked, and a capture that doesn't ask has none", &true)?;
    writeln!(report)?;
    Ok(ok)
}

fn stepping(parent: &Parent, report: &mut String) -> Result<bool, Box<dyn std::error::Error>> {
    writeln!(report, "== What a zoom step costs (Preview mode; the page is Kyoto's body 20 times over) ==")?;
    let (surface, events) = open_surface(parent)?;
    lay(&surface, &at(Device::Desktop, 60.));
    surface.load(binding(), KYOTO.as_bytes(), Mode::Preview);
    until("the Kyoto preview", 20, || ready(&events))?;
    probe(&surface, "document.body.innerHTML = document.body.innerHTML.repeat(20); document.querySelectorAll('*').length");
    pump(500);
    let answer = "document.body.offsetHeight + innerWidth";
    let middle = |mut times: Vec<f64>| {
        times.sort_by(f64::total_cmp);
        (times[times.len() / 2], times[times.len() * 95 / 100])
    };
    let base = Layout::new(&at(Device::Desktop, 60.), (PANE.width, PANE.height));
    let mut ok = true;
    for (name, settled) in [("nothing (the question alone)", None), ("a settled zoom", Some(true)), ("a step of one going on", Some(false))] {
        surface.place(PANE, &base, true);
        pump(300);
        let (mut app, mut page) = (Vec::new(), Vec::new());
        for step in 1..=60 {
            let layout = Layout::new(&at(Device::Desktop, 60. + step as f32), (PANE.width, PANE.height));
            let start = Instant::now();
            if let Some(settled) = settled {
                surface.place(PANE, &layout, settled);
            }
            app.push(start.elapsed().as_secs_f64() * 1000.);
            probe(&surface, answer);
            page.push(start.elapsed().as_secs_f64() * 1000.);
        }
        let ((app, app95), (page, page95)) = (middle(app), middle(page));
        writeln!(report, "  info {name}: app thread {app:.2} ms (p95 {app95:.2}), until the page has its layout {page:.1} ms (p95 {page95:.1})")?;
        if settled == Some(false) {
            let width = probe(&surface, "innerWidth").and_then(|v| v.as_u64());
            ok &= width == Some(1280) && app < 1.;
            writeln!(report, "  {} during it the page still measures {width:?} CSS px, and a step takes under 1 ms", if ok { "ok  " } else { "FAIL" })?;
        }
    }
    writeln!(report)?;
    Ok(ok)
}

fn decode(png: &[u8]) -> image::RgbaImage {
    image::load_from_memory(png).map(|i| i.to_rgba8()).unwrap_or_default()
}

fn pointer(parent: &Parent, out: &Path, report: &mut String) -> Result<bool, Box<dyn std::error::Error>> {
    writeln!(report, "== Overlay pointer (Preview mode, Kyoto fixture, desktop fit in 900x700) ==")?;
    let (surface, events) = open_surface(parent)?;
    lay(&surface, &Stage::default());
    surface.load(binding(), KYOTO.as_bytes(), Mode::Preview);
    until("the Kyoto preview", 20, || ready(&events))?;
    probe(&surface, "window.__frames = 0; (function tick() { window.__frames++; requestAnimationFrame(tick); })(); 1");
    pump(300);
    let frames = probe(&surface, "window.__frames").and_then(|v| v.as_u64()).unwrap_or_default();
    let visibility = probe(&surface, "document.visibilityState").and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    writeln!(report, "  environment: page visibilityState {visibility:?}, {frames} animation frames in 300 ms")?;
    let rect = |selector: &str| -> Option<Bounds> {
        let v = probe(
            &surface,
            &format!("JSON.stringify((r => [r.left, r.top, r.width, r.height])(document.querySelector({selector:?}).getBoundingClientRect()))"),
        )?;
        let v: Vec<f32> = serde_json::from_str(v.as_str()?).ok()?;
        Some(Bounds { x: v[0], y: v[1], width: v[2], height: v[3] })
    };
    let (title, card, heading) = (rect("header h1").ok_or("h1")?, rect(".card").ok_or("card")?, rect("#food h2").ok_or("h2")?);
    let wait = Duration::from_secs(5);
    let clean = block_on(surface.snapshot(wait))?;
    surface.pointer_to("Codex", title, false);
    pump(700);
    let excluded = block_on(surface.snapshot(wait))?;
    let included = block_on(surface.snapshot_with_overlays(wait))?;
    std::fs::write(out.join("pointer-excluded.png"), &excluded.png)?;
    std::fs::write(out.join("pointer-drawn.png"), &included.png)?;
    let (a, b, c) = (decode(&clean.png), decode(&excluded.png), decode(&included.png));
    let mut ok = a == b && a != c && a.dimensions() == (1280, 860);
    writeln!(
        report,
        "  {} snapshot with the pointer at the title: {} to the one before it; the same view with overlays left on differs: {} ({}x{} px)",
        if ok { "ok  " } else { "FAIL" },
        if a == b { "identical" } else { "DIFFERENT" },
        a != c,
        a.width(),
        a.height()
    )?;

    surface.clear_pointer();
    pump(500);
    let cleared = decode(&block_on(surface.snapshot_with_overlays(wait))?.png);
    let gone = cleared == a;
    ok &= gone;
    writeln!(
        report,
        "  {} clearing the pointer leaves nothing of the overlay in the page (overlays-on snapshot identical to a clean one)",
        if gone { "ok  " } else { "FAIL" }
    )?;

    let state = |surface: &DesignSurface| {
        probe(surface, "JSON.stringify(window.__zoesDesign.state())").and_then(|v| serde_json::from_str::<Value>(v.as_str()?).ok()).unwrap_or_default()
    };

    surface.pointer_to("Codex", card, true);
    let reduced = state(&surface);
    let jumps = reduced["moveMs"] == 0.0 && reduced["outlineMs"] == 0.0 && reduced["label"] == "Codex";
    ok &= jumps;
    writeln!(
        report,
        "  {} reduced motion: transition {} ms, outline fade {} ms, so the pointer jumps and the outline shows at once",
        if jumps { "ok  " } else { "FAIL" },
        reduced["moveMs"],
        reduced["outlineMs"]
    )?;

    surface.pointer_to("Codex", heading, false);
    let moving = state(&surface);
    let timed = moving["moveMs"] == 300.0 && moving["outlineMs"] == 150.0 && moving["easing"] == "cubic-bezier(0.77, 0, 0.175, 1)";
    ok &= timed;
    writeln!(
        report,
        "  {} normal motion: pointer transition {} ms on {}, outline fade {} ms; retargets from where it is drawn",
        if timed { "ok  " } else { "FAIL" },
        moving["moveMs"],
        moving["easing"],
        moving["outlineMs"]
    )?;
    pump(700);
    let settled = state(&surface);
    let mut widths = Vec::new();
    for percent in [30., 70., 200.] {
        let layout = lay(&surface, &at(Device::Desktop, percent));
        pump(200);
        let css = probe(&surface, "window.__zoesDesign.arrow()[0]").and_then(|v| v.as_f64()).unwrap_or_default();
        widths.push(css as f32 * layout.placement.scale);
    }
    lay(&surface, &Stage::default());
    pump(200);
    let steady = widths.iter().all(|w| (w - 26.).abs() < 0.5);
    ok &= steady;
    writeln!(report, "  {} the pointer is 26 px wide on the screen at 30, 70 and 200%: {widths:?}", if steady { "ok  " } else { "FAIL" })?;
    let (cx, cy) = (heading.x + heading.width * 0.86, heading.y + heading.height * 0.78);
    let drawn: Vec<f64> = settled["drawn"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    let aimed: Vec<f64> = settled["at"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    let aims = aimed.len() == 2 && (aimed[0] as f32 - cx).abs() < 1. && (aimed[1] as f32 - cy).abs() < 1.;
    ok &= aims;
    writeln!(
        report,
        "  {} aimed at the lower right of the target in viewport pixels: {aimed:?}, 86% across and 78% down it is ({cx:.1}, {cy:.1})",
        if aims { "ok  " } else { "FAIL" }
    )?;
    if frames > 5 {
        let lands = drawn.len() == 2 && (drawn[0] as f32 - cx).abs() < 3. && (drawn[1] as f32 - cy).abs() < 3.;
        ok &= lands;
        writeln!(report, "  {} drawn at {drawn:?} after the glide", if lands { "ok  " } else { "FAIL" })?;
    } else {
        writeln!(report, "  skipped: the glide's end point as drawn ({drawn:?}); this page gets no animation frames here, so transitions do not advance")?;
    }

    surface.pointer_to("A deliberately long agent name that runs on", Bounds { x: 1220., y: 820., width: 50., height: 30. }, true);
    let corner = state(&surface);
    let (w, h) = (corner["viewport"][0].as_f64().unwrap_or_default(), corner["viewport"][1].as_f64().unwrap_or_default());
    let inside = corner["bubble"]["left"].as_f64().is_some_and(|l| l >= 0.)
        && corner["bubble"]["top"].as_f64().is_some_and(|t| t >= 0.)
        && corner["bubble"]["right"].as_f64().is_some_and(|r| r <= w)
        && corner["bubble"]["bottom"].as_f64().is_some_and(|b| b <= h);
    ok &= inside;
    writeln!(report, "  {} a label at the bottom-right corner stays inside the {w}x{h} viewport: {}", if inside { "ok  " } else { "FAIL" }, corner["bubble"])?;
    surface.clear_pointer();
    writeln!(report)?;
    Ok(ok)
}

fn measuring(parent: &Parent, report: &mut String) -> Result<bool, Box<dyn std::error::Error>> {
    writeln!(report, "== Measuring selectors (Preview mode, Kyoto fixture, 900x700) ==")?;
    let (surface, events) = open_surface(parent)?;
    lay(&surface, &Stage::default());
    surface.load(binding(), KYOTO.as_bytes(), Mode::Preview);
    until("the Kyoto preview", 20, || ready(&events))?;
    let wait = Duration::from_secs(5);
    let asked: Vec<String> = ["#hero", ".card", "#nope", "[[", "#sights h2"].map(String::from).to_vec();
    let got = block_on(surface.measure(&asked, wait))?;
    let rect = |selector: &str| -> Option<Vec<f64>> {
        let v = probe(
            &surface,
            &format!("JSON.stringify((r => [r.left, r.top, r.width, r.height])(document.querySelector({selector:?}).getBoundingClientRect()))"),
        )?;
        serde_json::from_str(v.as_str()?).ok()
    };
    let hero = rect("#hero").ok_or("hero")?;
    let near = |a: f64, b: f64| (a - b).abs() < 0.02;
    let unique =
        got[0].extent.is_some_and(|e| got[0].matches == 1 && near(e.x, hero[0]) && near(e.y, hero[1]) && near(e.width, hero[2]) && near(e.height, hero[3]));
    let many = got[1].matches == 3 && got[1].extent.is_none();
    let none = got[2].matches == 0 && got[3].matches == 0 && got[2].extent.is_none() && got[3].extent.is_none();
    let hostile = web::design::aim(&got[0], web::design::Device::Desktop.viewport()).is_some();
    let mut ok = unique && many && none && hostile;
    writeln!(
        report,
        "  {} a unique selector gives the box getBoundingClientRect gives; a repeated one counts {}, a missing or invalid one counts 0",
        if ok { "ok  " } else { "FAIL" },
        got[1].matches
    )?;
    probe(&surface, "window.scrollTo(0, 300); 1");
    pump(200);
    let from_view = block_on(surface.measure(&asked[4..], wait))?;
    let scrolled = probe(&surface, "window.scrollY").and_then(|v| v.as_f64()).unwrap_or_default();
    let from_page =
        probe(&surface, "JSON.stringify(window.__zoesDesign.measure(['#sights h2'], true))").and_then(|v| serde_json::from_str::<Value>(v.as_str()?).ok());
    let page_y = from_page.as_ref().and_then(|v| v[0]["y"].as_f64()).unwrap_or_default();
    let (view, pass) = (from_view[0].extent.ok_or("view")?, scrolled > 0. && near(page_y, from_view[0].extent.map_or(0., |e| e.y) + scrolled));
    ok &= pass;
    writeln!(
        report,
        "  {} after scrolling {scrolled} px the viewport box is at y {} and the same page's box from its top is at y {page_y} (the difference is the scroll)",
        if pass { "ok  " } else { "FAIL" },
        view.y
    )?;
    let mut shot = CaptureRequest::new(Device::Desktop.viewport());
    shot.targets = asked.clone();
    let page = block_on(capture(parent, binding(), KYOTO.as_bytes(), shot))?;
    let sized = page.measures.len() == 5
        && page.measures[0].matches == 1
        && page.measures[1].matches == 3
        && page.measures[2].matches == 0
        && page.measures[4].extent.is_some_and(|e| e.width > 0. && e.y > 0.);
    ok &= sized;
    writeln!(
        report,
        "  {} a capture measures the selectors asked of the page it shot, in order, from the page's top ({:?})",
        if sized { "ok  " } else { "FAIL" },
        page.measures.iter().map(|m| m.matches).collect::<Vec<_>>()
    )?;
    surface.pointer_to("Codex", Bounds { x: view.x as f32, y: view.y as f32, width: view.width as f32, height: view.height as f32 }, true);
    pump(100);
    let unchanged = block_on(surface.measure(&asked[4..], wait))?;
    let steady = unchanged[0].extent.is_some_and(|e| near(e.y, view.y));
    ok &= steady;
    writeln!(report, "  {} drawing the pointer does not move what is measured", if steady { "ok  " } else { "FAIL" })?;
    surface.clear_pointer();
    writeln!(report)?;
    Ok(ok)
}

fn large_background() -> Result<String, Box<dyn std::error::Error>> {
    use base64::Engine as _;
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_fn(6000, 4000, |x, y| image::Rgb([(x % 200) as u8, (y % 200) as u8, 90])).write_to(&mut png, image::ImageFormat::Png)?;
    let data = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
    Ok(format!("<!doctype html><body style='margin:0;height:100vh;background:#fff url(data:image/png;base64,{data}) center/cover'>"))
}

fn captures(parent: &Parent, out: &Path, report: &mut String) -> Result<bool, Box<dyn std::error::Error>> {
    writeln!(report, "== Capture (separate off-window page, Kyoto fixture) ==")?;
    let mut ok = true;
    for (name, device) in [("desktop", Device::Desktop), ("tablet", Device::Tablet), ("phone", Device::Phone)] {
        let started = Instant::now();
        let shot = block_on(capture(parent, binding(), KYOTO.as_bytes(), CaptureRequest::new(device.viewport())));
        match shot {
            Ok(shot) => {
                let v = device.viewport();
                let pass = (shot.width, shot.height) == (v.width, v.height) && decode(&shot.png).dimensions() == (v.width, v.height);
                ok &= pass;
                std::fs::write(out.join(format!("kyoto-{name}.png")), &shot.png)?;
                writeln!(
                    report,
                    "  {} {name}: {}x{} png, {} bytes, {} ms",
                    if pass { "ok  " } else { "FAIL" },
                    shot.width,
                    shot.height,
                    shot.png.len(),
                    started.elapsed().as_millis()
                )?;
            }
            Err(error) => {
                ok = false;
                writeln!(report, "  FAIL {name}: {error:?}")?;
            }
        }
    }
    let shot = block_on(capture(parent, binding(), large_background()?.as_bytes(), CaptureRequest::new(Device::Desktop.viewport())))?;
    let drawn = decode(&shot.png).get_pixel(640, 430).0[..3] != [255, 255, 255];
    ok &= drawn;
    writeln!(report, "  {} a CSS background slow to decode is in the picture", if drawn { "ok  " } else { "FAIL" })?;
    let mut hurried = CaptureRequest::new(Device::Desktop.viewport());
    hurried.timeout = Duration::from_millis(1);
    let timed_out = matches!(block_on(capture(parent, binding(), KYOTO.as_bytes(), hurried)), Err(web::design::CaptureError::Timeout));
    ok &= timed_out;
    writeln!(report, "  {} a 1 ms timeout ends the capture with Timeout", if timed_out { "ok  " } else { "FAIL" })?;
    writeln!(report)?;
    Ok(ok)
}

/// The window lies behind the user's own, and WebKit stops drawing a page it takes to be covered.
fn drawn_though_covered(window: &objc2_app_kit::NSWindow) {
    use objc2::{msg_send, sel};
    use objc2_foundation::NSObjectProtocol;
    for page in window.contentView().iter().flat_map(|v| v.subviews()).flat_map(|frame| frame.subviews()) {
        if page.respondsToSelector(sel!(_setWindowOcclusionDetectionEnabled:)) {
            // SAFETY: on the main thread; the view answers to it and it takes a BOOL.
            let _: () = unsafe { msg_send![&*page, _setWindowOcclusionDetectionEnabled: false] };
            // WebKit asks again whether the page shows only when it is hidden or shown.
            page.setHidden(true);
            page.setHidden(false);
        }
    }
}

/// What the display is given for this program's own window, in its pixels.
fn on_screen(window: &objc2_app_kit::NSWindow) -> Result<image::RgbaImage, Box<dyn std::error::Error>> {
    use objc2::AnyThread;
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};
    use objc2_core_graphics::{CGWindowImageOption, CGWindowListOption};
    let own = CGRect { origin: CGPoint { x: f64::INFINITY, y: f64::INFINITY }, size: CGSize { width: 0., height: 0. } };
    let id = u32::try_from(window.windowNumber())?;
    #[expect(deprecated, reason = "ScreenCaptureKit asks for permission even for the program's own window")]
    let taken = objc2_core_graphics::CGWindowListCreateImage(
        own,
        CGWindowListOption::OptionIncludingWindow,
        id,
        CGWindowImageOption::BoundsIgnoreFraming | CGWindowImageOption::BestResolution,
    );
    let taken = taken.ok_or("the system gave no picture of the window")?;
    let picture = objc2_app_kit::NSImage::initWithCGImage_size(objc2_app_kit::NSImage::alloc(), &taken, objc2_foundation::NSSize::new(0., 0.));
    let tiff = picture.TIFFRepresentation().ok_or("no pixels")?.to_vec();
    Ok(image::load_from_memory_with_format(&tiff, image::ImageFormat::Tiff)?.into_rgba8())
}

/// How much each pixel differs from its neighbours on average, which blur takes away.
fn detail(picture: &image::RgbaImage) -> f64 {
    let luma = image::DynamicImage::ImageRgba8(picture.clone()).into_luma8();
    let (w, h) = luma.dimensions();
    let at = |x, y| f64::from(luma.get_pixel(x, y).0[0]);
    let sum: f64 = (1..h - 1)
        .flat_map(|y| (1..w - 1).map(move |x| (x, y)))
        .map(|(x, y)| (4. * at(x, y) - at(x - 1, y) - at(x + 1, y) - at(x, y - 1) - at(x, y + 1)).abs())
        .sum();
    sum / f64::from((w - 2) * (h - 2))
}

fn sharpness(parent: &Parent, window: &objc2_app_kit::NSWindow, out: &Path, report: &mut String) -> Result<bool, Box<dyn std::error::Error>> {
    writeln!(report, "== Sharpness on the screen after a zoom from the fit to 250% (Kyoto fixture, display scale {}) ==", window.backingScaleFactor())?;
    let (pane, zoomed) = ((PANE.width, PANE.height), Layout::new(&at(Device::Desktop, 250.), (PANE.width, PANE.height)));
    let grab = |name: &str| -> Result<image::RgbaImage, Box<dyn std::error::Error>> {
        let all = on_screen(window)?;
        let k = all.width() as f32 / 1000.;
        let side = |v: f32| (v * k) as u32;
        let part = image::imageops::crop_imm(&all, side(PANE.x), side(PANE.y), side(PANE.width), side(PANE.height)).to_image();
        part.save(out.join(format!("sharp-{name}.png")))?;
        Ok(part)
    };
    let fresh = {
        let (surface, events) = open_surface(parent)?;
        surface.place(PANE, &zoomed, true);
        surface.load(binding(), KYOTO.as_bytes(), Mode::Select);
        until("the Kyoto page", 20, || ready(&events))?;
        drawn_though_covered(window);
        pump(800);
        grab("fresh")?
    };
    let (surface, events) = open_surface(parent)?;
    surface.place(PANE, &Layout::new(&Stage::default(), pane), true);
    surface.load(binding(), KYOTO.as_bytes(), Mode::Select);
    until("the Kyoto page", 20, || ready(&events))?;
    drawn_though_covered(window);
    pump(800);
    surface.place(PANE, &zoomed, false);
    pump(300);
    let during = grab("during")?;
    let start = Instant::now();
    surface.place(PANE, &zoomed, true);
    let mut same = None;
    let mut after = during.clone();
    while same.is_none() && start.elapsed() < Duration::from_secs(3) {
        pump(16);
        after = grab("after")?;
        same = (after == fresh).then(|| start.elapsed());
    }
    let mut ok = true;
    let [new, blurred, settled] = [&fresh, &during, &after].map(detail);
    // The system gives a window's picture a little smaller than its pixels, so each is brought to that size to compare.
    let mut pictured = [0.; 2];
    for (seen, shown) in pictured.iter_mut().zip([None, Some(zoomed)]) {
        let mut request = CaptureRequest::new(Device::Desktop.viewport());
        request.shown = shown;
        let picture = decode(&block_on(capture(parent, binding(), KYOTO.as_bytes(), request))?.png);
        let k = picture.width() as f32 / zoomed.frame.0;
        let side = |v: f32| (v * k) as u32;
        let part = image::imageops::crop_imm(&picture, side(-zoomed.offset.0), side(-zoomed.offset.1), side(PANE.width), side(PANE.height)).to_image();
        *seen = detail(&image::imageops::resize(&part, fresh.width(), fresh.height(), image::imageops::FilterType::Triangle));
    }
    ok &= pictured[1] > 0.9 * new;
    writeln!(
        report,
        "  {} a window capture's picture taken at the viewport's size has {:.2} of it, and taken as shown {:.2}",
        if ok { "ok  " } else { "FAIL" },
        pictured[0],
        pictured[1]
    )?;
    let pass = same.is_some() && blurred < 0.9 * new;
    writeln!(
        report,
        "  {} detail drawn at 250% from the start {new:.2}, during the zoom {blurred:.2}, after the settle {settled:.2}; pixel for pixel the same as the first after {same:?}",
        if pass { "ok  " } else { "FAIL" }
    )?;
    writeln!(report)?;
    Ok(ok && pass)
}

fn macos_version() -> String {
    std::process::Command::new("sw_vers").arg("-productVersion").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

fn window() -> Result<(objc2::rc::Retained<objc2_app_kit::NSWindow>, Parent), Box<dyn std::error::Error>> {
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSApplication, NSBackingStoreType, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use wry::raw_window_handle::{AppKitWindowHandle, WindowHandle};
    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    let _app = NSApplication::sharedApplication(mtm);
    // SAFETY: the window is kept for as long as the pages built over it.
    unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0., 0.), NSSize::new(1000., 800.)),
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        window.orderBack(None);
        let view = window.contentView().ok_or("no content view")?;
        let raw = AppKitWindowHandle::new(std::ptr::NonNull::from(&*view).cast());
        let parent = Parent::of(&WindowHandle::borrow_raw(raw.into())).ok_or("no window handle")?;
        Ok((window, parent))
    }
}
