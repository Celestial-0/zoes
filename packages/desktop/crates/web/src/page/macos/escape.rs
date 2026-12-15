use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{NSEvent, NSEventMask, NSView};
use std::ptr::NonNull;

/// Esc's key code on every Mac keyboard.
const ESCAPE: u16 = 53;

/// Watches Esc in the page's window while the page holds the keys, which GPUI's view then never sees. The page still
/// gets the key: this only tells the app.
pub(super) struct Monitor(Retained<AnyObject>);

impl Monitor {
    pub(super) fn new(page: &NSView, escaped: impl Fn() + 'static) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let page = page.retain();
        let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit hands a valid event.
            let e = unsafe { event.as_ref() };
            let here = page.window().zip(e.window(mtm)).is_some_and(|(w, at)| std::ptr::eq(&*w, &*at));
            if here && e.keyCode() == ESCAPE && !e.isARepeat() && super::holds_keys(&page) {
                escaped();
            }
            event.as_ptr()
        });
        // SAFETY: the block returns the event it was handed.
        unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block) }.map(Self)
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        // SAFETY: a monitor `addLocalMonitorForEventsMatchingMask:handler:` returned, removed once.
        unsafe { NSEvent::removeMonitor(&self.0) };
    }
}
