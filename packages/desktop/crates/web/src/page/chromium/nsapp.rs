//! Chromium on macOS asks `NSApp` whether it is inside `sendEvent:` (CEF's `CefAppProtocol`), and won't run without
//! the answer. GPUI makes the application object, so the class it made gets the methods here, at run time.

use objc2::ffi::{
    class_addMethod, class_addProtocol, class_getInstanceMethod, method_getImplementation, method_setImplementation, objc_getProtocol, object_getClass,
};
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{class, msg_send, sel};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static HANDLING: AtomicBool = AtomicBool::new(false);
static SEND_EVENT: OnceLock<Imp> = OnceLock::new();
#[cfg(target_arch = "aarch64")]
const BOOL_GETTER: &std::ffi::CStr = c"B@:";
#[cfg(target_arch = "aarch64")]
const BOOL_SETTER: &std::ffi::CStr = c"v@:B";
#[cfg(not(target_arch = "aarch64"))]
const BOOL_GETTER: &std::ffi::CStr = c"c@:";
#[cfg(not(target_arch = "aarch64"))]
const BOOL_SETTER: &std::ffi::CStr = c"v@:c";

/// Call on the main thread once the framework is loaded (it defines the protocols), before CEF starts.
pub(super) fn adopt() {
    // SAFETY: on the main thread, with the app object GPUI already made; each method added matches its type encoding.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let class = object_getClass(app) as *mut AnyClass;
        class_addMethod(
            class,
            sel!(isHandlingSendEvent),
            std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> Bool, Imp>(is_handling),
            BOOL_GETTER.as_ptr(),
        );
        class_addMethod(
            class,
            sel!(setHandlingSendEvent:),
            std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, Bool), Imp>(set_handling),
            BOOL_SETTER.as_ptr(),
        );
        let method = class_getInstanceMethod(class, sel!(sendEvent:));
        if let Some(original) = method_getImplementation(method) {
            let _ = SEND_EVENT.set(original);
            let ours = std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject), Imp>(send_event);
            // `class_addMethod` fails when the class defines `sendEvent:` itself; swap its implementation then.
            if !class_addMethod(class, sel!(sendEvent:), ours, c"v@:@".as_ptr()).as_bool() {
                method_setImplementation(method, ours);
            }
        }
        for name in [c"CrAppProtocol", c"CrAppControlProtocol"] {
            let protocol = objc_getProtocol(name.as_ptr());
            if protocol.is_null() {
                eprintln!("chromium: no {} to adopt", name.to_string_lossy());
            } else {
                class_addProtocol(class, protocol);
            }
        }
    }
}

extern "C-unwind" fn is_handling(_: &AnyObject, _: Sel) -> Bool {
    Bool::new(HANDLING.load(Ordering::Relaxed))
}

extern "C-unwind" fn set_handling(_: &AnyObject, _: Sel, handling: Bool) {
    HANDLING.store(handling.as_bool(), Ordering::Relaxed);
}

extern "C-unwind" fn send_event(this: &AnyObject, sel: Sel, event: *mut AnyObject) {
    let was = HANDLING.swap(true, Ordering::Relaxed);
    if let Some(&original) = SEND_EVENT.get() {
        // SAFETY: `sendEvent:`'s own implementation, called with the arguments it was sent.
        let original = unsafe { std::mem::transmute::<Imp, extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject)>(original) };
        original(this, sel, event);
    }
    HANDLING.store(was, Ordering::Relaxed);
}
