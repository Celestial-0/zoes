//! Run on the host desktop with its native browser, or on Linux with --features cef under Xvfb.
#[cfg(not(any(chromium, webview)))]
fn main() {
    eprintln!("The Linux browser requires --features cef");
}

#[cfg(any(chromium, webview))]
fn pump() -> std::time::Duration {
    #[cfg(wkwebview)]
    {
        use objc2_foundation::{NSDate, NSRunLoop};
        NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.002));
    }
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let mut message = MSG::default();
        // SAFETY: service messages on the same UI thread that created the test window.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    web::pump().min(std::time::Duration::from_millis(10))
}

#[cfg(any(chromium, webview))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    use std::{
        cell::Cell,
        io::{Read, Write},
        net::TcpListener,
        rc::Rc,
        time::{Duration, Instant},
    };
    if let Some(code) = web::subprocess() {
        std::process::exit(code)
    }
    let dir = tempfile::tempdir()?;
    web::set_profile(dir.path().to_owned());
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}/", listener.local_addr()?);
    let elsewhere = TcpListener::bind("127.0.0.1:0")?;
    let away = format!("http://{}/", elsewhere.local_addr()?);
    let links = format!(
        r##"HTTP/1.0 200 OK
Content-Type: text/html

<title>Links</title>
<style>div{{position:relative;height:90px}} a{{display:inline-block;padding-top:48px}} i{{position:absolute;inset:0 0 auto 0;height:46px;background:#eee}} .all i{{height:90px}}</style>
<div id="partly"><a href="#reached">A link under a label</a><i>label</i></div>
<div class="all" id="covered"><a href="#covered">A covered link</a><i>cover</i></div>
<a id="away" href="{away}">Elsewhere</a> <a id="window" target="_blank" href="{away}window">A window of its own</a>"##
    );
    std::thread::spawn(move || {
        for mut stream in elsewhere.incoming().flatten() {
            let _ = stream.read(&mut [0; 2048]);
            let _ = stream.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: text/html\r\n\r\n<title>Elsewhere</title><p>Another origin</p>");
        }
    });
    let to_away = away.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let links = links.clone();
            std::thread::spawn(move || {
                let mut s = stream;
                let mut request = [0; 2048];
                let read = s.read(&mut request).unwrap_or_default();
                let request = String::from_utf8_lossy(&request[..read]);
                if request.starts_with("GET /empty ") {
                    // Long enough for the page before to move its own history meanwhile.
                    std::thread::sleep(Duration::from_millis(300));
                    let _ = s.write_all(b"HTTP/1.0 204 No Content\r\n\r\n");
                    return;
                }
                if request.starts_with("GET /links ") {
                    let _ = s.write_all(links.as_bytes());
                    return;
                }
                if request.starts_with("GET /moved ") {
                    // Long enough for the page before to look settled.
                    std::thread::sleep(Duration::from_millis(400));
                    let _ = s.write_all(b"HTTP/1.0 302 Found\r\nLocation: /there\r\n\r\n");
                    return;
                }
                let _ = s.write_all(
                    br#"HTTP/1.0 200 OK
Content-Type: text/html

<title>Browser control test</title>
<input id="name" aria-label="Name"><input type="password" value="hidden">
<select><option>One</option><option>Two</option></select>
<button onclick="document.querySelector('output').textContent=document.querySelector('input').value">Save</button>
<output></output><input autocomplete="one-time-code"><input type="number" autocomplete="one-time-code" value="73"><div style="height:2000px"></div>
<script>
console.error('test diagnostic');
const pointer = () => window[Symbol.for('zoes.browser.pointer')];
if (matchMedia('(prefers-reduced-motion: reduce)').matches) console.info('reduced motion');
document.querySelector('#name').addEventListener('input', event => {
    if (event.target.value === 'wander') setTimeout(() => history.pushState({}, '', '/wandered'), 150);
    if (event.target.value === 'new') setTimeout(() => {
        const button = document.querySelector('button');
        button.replaceWith(button.cloneNode(true));
    }, 90);
});
// On the document, so that it hears the button that replaces this one too.
document.addEventListener('click', event => {
    if (event.target.localName === 'button' && document.querySelector('input[type=number]').value === '73') console.info('original code preserved');
    const p = pointer();
    if (event.target.localName === 'button' && p?.host.isConnected && document.elementFromPoint(p.x, p.y) === event.target)
        console.info('pointer reached Save');
});
</script>"#,
                );
            });
        }
    });
    let loaded = Rc::new(Cell::new(false));
    let done = loaded.clone();
    #[cfg(chromium)]
    let parent = ();
    #[cfg(wkwebview)]
    let (_window, parent) = {
        use objc2::{MainThreadMarker, MainThreadOnly};
        use objc2_app_kit::{NSApplication, NSBackingStoreType, NSWindow, NSWindowStyleMask};
        use objc2_foundation::{NSPoint, NSRect, NSSize};
        use wry::raw_window_handle::{AppKitWindowHandle, WindowHandle};
        let mtm = MainThreadMarker::new().ok_or("Not on the main thread")?;
        let _app = NSApplication::sharedApplication(mtm);
        // SAFETY: retain this window for the entire lifetime of its child webview.
        unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0., 0.), NSSize::new(900., 650.)),
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window.orderBack(None);
            let view = window.contentView().ok_or("Missing test view")?;
            let raw = AppKitWindowHandle::new(std::ptr::NonNull::from(&*view).cast());
            (window, WindowHandle::borrow_raw(raw.into()))
        }
    };
    #[cfg(target_os = "windows")]
    let parent = {
        use windows::{Win32::UI::WindowsAndMessaging::*, core::w};
        use wry::raw_window_handle::{Win32WindowHandle, WindowHandle};
        // SAFETY: the test window lives until this process exits.
        unsafe {
            let window = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("Zoes browser test"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                0,
                0,
                940,
                720,
                None,
                None,
                None,
                None,
            )?;
            let raw = Win32WindowHandle::new(std::num::NonZeroIsize::new(window.0 as isize).ok_or("No test window")?);
            WindowHandle::borrow_raw(raw.into())
        }
    };
    let p = web::Page::new("about:blank", &parent, None, true, move |e| {
        if let web::Event::Finished(url) = e
            && url.starts_with("http://")
        {
            done.set(true)
        }
    })
    .map_err(|e| e.to_string())?;
    p.place(web::Rect { x: 0., y: 0., width: 900., height: 650. });
    assert!(p.start_control("file:///tmp/doc").is_err());
    p.start_control(&url)?;
    let until = Instant::now() + Duration::from_secs(12);
    while !loaded.get() {
        assert!(Instant::now() < until, "load timed out");
        std::thread::sleep(pump().min(Duration::from_millis(10)))
    }
    let test = async {
        assert_eq!(p.wait_for_page().await?["opened"], true);
        let snapshot = p.browser_command("browser_snapshot", &json!({})).await?;
        eprintln!("Snapshot: {snapshot}");
        assert!(!snapshot.to_string().contains("hidden"));
        let first = &snapshot["controls"][0]["ref"];
        let site = url::Url::parse(&url)?.origin().ascii_serialization();
        let password = snapshot["controls"][1]["ref"].as_str().ok_or("missing password field")?;
        let otp = snapshot["controls"][4]["ref"].as_str().ok_or("missing code field")?;
        assert!(p.private_field(&site, first.as_str().ok_or("missing name field")?, None).await.is_none());
        assert!(p.private_field("https://example.org", password, None).await.is_none());
        assert_eq!(p.private_field(&site, password, None).await.as_deref(), Some("Password"));
        assert!(p.private_field(&site, password, Some(("One-time code", "012345"))).await.is_none());
        assert!(p.private_field(&site, password, Some(("Password", "fixture-secret"))).await.is_some());
        assert!(p.private_field(&site, otp, Some(("One-time code", "012345"))).await.is_some());
        let numeric = snapshot["controls"][5]["ref"].as_str().ok_or("missing numeric field")?;
        assert_eq!(p.private_field(&site, numeric, None).await.as_deref(), Some("One-time code"));
        assert!(p.private_field(&site, numeric, Some(("One-time code", " 42 "))).await.is_none());
        p.browser_command("browser_act", &json!({"action":"fill","ref":first,"value":"Ada"})).await?;
        p.browser_command("browser_act", &json!({"action":"select","selector":"select","value":"Two"})).await?;
        p.browser_command("browser_act", &json!({"action":"press","selector":"#name","key":"Tab"})).await?;
        p.browser_command("browser_act", &json!({"action":"click","selector":"button"})).await?;
        assert!(p.browser_command("browser_act", &json!({"action":"fill","selector":"input","value":"?"})).await.is_err());
        assert!(p.browser_command("browser_act", &json!({"action":"fill","selector":"input[type=password]","value":"test"})).await.is_err());
        assert!(p.browser_command("browser_open", &json!({"url":"file:///tmp/doc"})).await.is_err());
        let console = p.browser_command("browser_console", &json!({})).await?;
        assert!(console.to_string().contains("test diagnostic"), "{console}");
        assert!(console.to_string().contains("pointer reached Save"), "{console}");
        assert!(console.to_string().contains("original code preserved"), "{console}");
        p.browser_command("browser_resize", &json!({"width":390,"height":844})).await?;
        async_io::Timer::after(Duration::from_millis(250)).await;
        let next = p.browser_command("browser_snapshot", &json!({})).await?;
        assert!(p.private_field(&site, password, Some(("Password", "invalid-ref"))).await.is_none());
        assert!(!next.to_string().contains("fixture-secret"));
        assert!(!next.to_string().contains("012345"));
        eprintln!("After save: {next}");
        assert!(next["width"].as_i64().is_some_and(|v| (v - 390).abs() <= 1));
        assert!(next["height"].as_i64().is_some_and(|v| (v - 844).abs() <= 1));
        assert!(next["text"].as_str().unwrap_or_default().contains("Ada"));
        assert!(p.browser_command("browser_act", &json!({"action":"click","ref":first})).await.is_err());
        let png = web::media::save_png(p.capture_viewport(false).await?)?;
        let data = std::fs::read(&png)?;
        assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(u32::from_be_bytes(data[16..20].try_into()?), 390);
        assert_eq!(u32::from_be_bytes(data[20..24].try_into()?), 844);
        eprintln!("PNG {} bytes, {}x{}", data.len(), u32::from_be_bytes(data[16..20].try_into()?), u32::from_be_bytes(data[20..24].try_into()?));
        std::fs::remove_file(png)?;
        let clip = web::media::Clip::start()?;
        for _ in 0..5 {
            assert!(clip.push(p.capture_viewport(true).await?));
            p.browser_command("browser_act", &json!({"action":"scroll","delta":12})).await?;
            async_io::Timer::after(web::media::FRAME_INTERVAL).await;
        }
        let path = clip.finish().await?;
        let bytes = std::fs::read(&path)?;
        assert_eq!(&bytes[4..8], b"ftyp");
        eprintln!("MP4 {} bytes", bytes.len());
        std::fs::remove_file(path)?;
        p.browser_command("browser_resize", &json!({})).await?;
        let at = |path: &str| json!({"url":format!("{url}{path}")});
        p.browser_command("browser_act", &json!({"action":"fill","selector":"#name","value":"wander"})).await?;
        assert!(p.browser_command("browser_open", &at("empty")).await.is_err(), "a page with nothing to show didn't open");
        assert!(p.url().is_some_and(|url| url.ends_with("/wandered")), "the page before didn't move its history");
        for (path, lands) in [("moved", "there"), ("there#end", "there#end"), ("there#end", "there#end"), ("there#top", "there#top"), ("", "")] {
            let opened = p.browser_command("browser_open", &at(path)).await?;
            assert_eq!(opened["url"], format!("{url}{lands}"));
        }
        let click = |selector: &str| json!({"action":"click","selector":selector});
        let at_url = async |want: String| {
            for _ in 0..100 {
                if p.url().as_ref() == Some(&want) {
                    return true;
                }
                async_io::Timer::after(Duration::from_millis(30)).await;
            }
            eprintln!("At {:?}, not {want}", p.url());
            false
        };
        p.browser_command("browser_open", &at("links")).await?;
        p.browser_command("browser_act", &click("#partly a")).await?;
        assert!(at_url(format!("{url}links#reached")).await, "a link partly under a label takes the click");
        assert!(p.browser_command("browser_act", &click("#covered a")).await.is_err(), "a covered link took the click");
        for (link, lands) in [("#away", to_away.clone()), ("#window", format!("{to_away}window"))] {
            let went = p.browser_command("browser_act", &click(link)).await?;
            assert!(at_url(lands).await, "{link} leads to another origin, in this tab");
            eprintln!("Followed {link}: {went}");
            p.wait_for_page().await?;
            assert!(p.browser_command("browser_snapshot", &json!({})).await?.to_string().contains("Another origin"));
            p.browser_command("browser_open", &at("links")).await?;
        }
        #[cfg(chromium)]
        {
            // The user steps in: the agent's click under way is dropped, and it looks again before the next.
            let press = async {
                async_io::Timer::after(Duration::from_millis(60)).await;
                p.send(web::Input::Press { x: 700., y: 500., button: web::Button::Left, clicks: 1, mods: Default::default() });
                p.send(web::Input::Release { x: 700., y: 500., button: web::Button::Left, clicks: 1, mods: Default::default() });
            };
            let away = click("#away");
            let (dropped, ()) = futures::join!(p.browser_command("browser_act", &away), press);
            assert!(dropped.is_err_and(|why| why.contains("user stepped in")));
            assert!(p.browser_command("browser_open", &at("")).await.is_err(), "the agent went on without looking");
            assert_eq!(p.url(), Some(format!("{url}links")));
            let from = Instant::now();
            assert_eq!(p.browser_command("browser_snapshot", &json!({})).await?["userActed"], true);
            assert!(from.elapsed() > Duration::from_secs(1), "the agent didn't wait for the user to finish");
            assert!(p.browser_command("browser_snapshot", &json!({})).await?.get("userActed").is_none());
            // An address of the user's keeps the agent along.
            p.load(&to_away);
            assert!(at_url(to_away.clone()).await);
            let seen = p.browser_command("browser_snapshot", &json!({})).await?;
            assert!(seen["userActed"] == true && seen.to_string().contains("Another origin"));
        }
        p.browser_command("browser_open", &at("")).await?;
        p.park();
        assert!(p.browser_command("browser_snapshot", &json!({})).await.is_err());
        p.place(web::Rect { x: 0., y: 0., width: 900., height: 650. });
        // Replacing the control during travel must not click its replacement.
        p.browser_command_with_motion("browser_act", &json!({"action":"fill","selector":"#name","value":"new"}), true).await?;
        let click = json!({"action":"click","selector":"button"});
        if !console.to_string().contains("reduced motion") {
            let changed = p.browser_command("browser_act", &click).await;
            assert!(changed.is_err(), "a replaced button must not receive the click");
            // Work dropped mid-travel, as a cancelled request's is, must not click later.
            let clicks = async || p.browser_command("browser_console", &json!({})).await.map(|log| log.to_string().matches("pointer reached Save").count());
            p.browser_command_with_motion("browser_act", &json!({"action":"fill","selector":"#name","value":"drop"}), true).await?;
            let before = clicks().await?;
            let dropped = futures::future::select(Box::pin(p.browser_command("browser_act", &click)), async_io::Timer::after(Duration::from_millis(60))).await;
            assert!(matches!(dropped, futures::future::Either::Right(_)), "the click ended before it could be dropped");
            drop(dropped);
            p.settled().await;
            async_io::Timer::after(Duration::from_millis(400)).await;
            assert_eq!(clicks().await?, before, "a dropped click landed");
            p.browser_command("browser_act", &click).await?;
            assert_eq!(clicks().await?, before + 1, "a click on the replaced button goes unheard");
            p.browser_command_with_motion("browser_act", &json!({"action":"fill","selector":"#name","value":"cancel"}), true).await?;
            let cancel = async {
                async_io::Timer::after(Duration::from_millis(60)).await;
                p.stop_control();
            };
            let (action, ()) = futures::join!(p.browser_command("browser_act", &click), cancel);
            assert!(action.is_err(), "a released tab must not finish a pending click");
        } else {
            p.stop_control()
        }
        assert!(p.browser_command("browser_snapshot", &json!({})).await.is_err());
        assert!(p.browser_command("browser_console", &json!({})).await.is_err());
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    futures::executor::block_on(async {
        futures::select! {
            result = futures::FutureExt::fuse(Box::pin(test)) => result,
            _ = futures::FutureExt::fuse(Box::pin(async {
                loop {
                    let delay = pump().clamp(Duration::from_millis(1), Duration::from_millis(10));
                    async_io::Timer::after(delay).await;
                }
            })) => unreachable!()
        }
    })?;
    drop(p);
    for _ in 0..30 {
        std::thread::sleep(pump().min(Duration::from_millis(5)))
    }
    eprintln!("Browser control smoke test passed");
    Ok(())
}
