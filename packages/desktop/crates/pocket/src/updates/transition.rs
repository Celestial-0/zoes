use super::Update;
use gpui_kit::{App, Task, Window};
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSDistributedNotificationCenter, NSString};
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command};
use std::time::Duration;

const READY_WITHIN: Duration = Duration::from_secs(3);

pub(super) struct Cover {
    child: Child,
    link: UnixStream,
}

impl Cover {
    pub(super) fn dismiss(self) {
        let Self { mut child, mut link } = self;
        if link.write_all(b"x").is_err() {
            let _ = child.kill();
        }
        std::thread::spawn(move || child.wait());
    }
}

pub(super) struct PendingCover {
    pub cover: Cover,
    pub visible: Task<bool>,
}

pub(super) fn show(update: &Update, cx: &App) -> Option<PendingCover> {
    let Update::Ready { version } = update else { return None };
    let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
    let window = app.mainWindow().or_else(|| app.windows().iter().find(|w| w.isVisible() && w.canBecomeMainWindow()))?;
    let frame = window.frame();
    let helper = std::env::current_exe().ok()?.parent()?.parent()?.join("Library/Helpers/ZoesUpdate.app/Contents/MacOS/zoes-update");
    let (link, end) = UnixStream::pair().ok()?;
    let ready = link.try_clone().ok()?;
    ready.set_read_timeout(Some(READY_WITHIN)).ok()?;
    let child = Command::new(helper)
        .args(args(version, cx.reduce_motion(), frame))
        .stdin(OwnedFd::from(end.try_clone().ok()?))
        .stdout(OwnedFd::from(end))
        .spawn()
        .ok()?;
    let shown = cx.background_executor().spawn(async move { renderer_ready(ready) });
    Some(PendingCover { cover: Cover { child, link }, visible: shown })
}

fn renderer_ready(mut link: UnixStream) -> bool {
    let mut byte = [0];
    link.read_exact(&mut byte).is_ok() && byte == [1]
}

fn args(version: &str, reduced: bool, frame: objc2_foundation::NSRect) -> [String; 6] {
    [
        version.to_string(),
        reduced.to_string(),
        frame.origin.x.to_string(),
        frame.origin.y.to_string(),
        frame.size.width.to_string(),
        frame.size.height.to_string(),
    ]
}

pub(crate) fn when_presented(window: &Window) {
    // GPUI runs callbacks before drawing. Force a draw and wait one more frame before posting.
    window.on_next_frame(|window, _| {
        window.refresh();
        window.on_next_frame(|_, _| presented());
    });
}

fn presented() {
    let name = NSString::from_str(&notification(channel::bundle_id()));
    let version = NSString::from_str(channel::version());
    // SAFETY: the distributed notification's object is a string.
    unsafe { NSDistributedNotificationCenter::defaultCenter().postNotificationName_object(&name, Some(&version)) }
}

fn notification(bundle_id: &str) -> String {
    format!("{bundle_id}.update.presented")
}

#[cfg(test)]
mod tests {
    use super::{UnixStream, Write, args, notification, renderer_ready};

    #[test]
    fn only_the_ready_byte_confirms_the_overlay_is_visible() {
        for (message, expected) in [(b"".as_slice(), false), (b"x", false), (&[1], true)] {
            let (link, mut helper) = UnixStream::pair().unwrap();
            helper.write_all(message).unwrap();
            drop(helper);
            assert_eq!(renderer_ready(link), expected);
        }
    }

    #[test]
    fn the_helper_gets_the_version_motion_and_window_frame_in_the_order_it_reads_them() {
        use objc2_foundation::{NSPoint, NSRect, NSSize};
        let frame = NSRect::new(NSPoint::new(10., 20.5), NSSize::new(1200., 800.));
        assert_eq!(args("0.2.0", true, frame), ["0.2.0", "true", "10", "20.5", "1200", "800"]);
    }

    #[test]
    fn the_new_version_announces_itself_under_the_app_s_bundle_id() {
        assert_eq!(notification("org.example.zoes"), "org.example.zoes.update.presented");
    }
}
