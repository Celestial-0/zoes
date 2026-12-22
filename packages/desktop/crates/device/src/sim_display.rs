//! A local iOS simulator's screen read straight from the IOSurface it draws into: nothing is encoded, decoded or
//! copied, so a frame reaches the window as soon as the simulator draws it.

use crate::decoder::Picture;
use objc2_core_foundation::CFRetained;
use objc2_core_video::{CVPixelBufferCreateWithIOSurface, kCVReturnSuccess};
use objc2_io_surface::IOSurfaceRef;
use std::ffi::{CString, c_char, c_void};
use std::process::Command;
use std::ptr::{self, NonNull};
use std::sync::Mutex;

type Wake = Box<dyn Fn() + Send + Sync>;

unsafe extern "C" {
    fn zd_sim_display_open(udid: *const c_char, developer_dir: *const c_char, frame: extern "C" fn(*mut c_void), ctx: *mut c_void) -> *mut c_void;
    fn zd_sim_display_surface(display: *mut c_void) -> *mut IOSurfaceRef;
    fn zd_sim_display_close(display: *mut c_void);
}

extern "C" fn drawn(ctx: *mut c_void) {
    // SAFETY: `ctx` is the `Wake` a `SimDisplay` owns; the shim stops calling before `Drop` frees it.
    unsafe { (*ctx.cast::<Wake>())() }
}

pub struct SimDisplay {
    raw: NonNull<c_void>,
    wake: *mut Wake,
    /// The surface last wrapped, by address, so a frame reuses its pixel buffer until the simulator swaps surfaces.
    wrapped: Mutex<Option<(usize, Picture)>>,
}

// SAFETY: The shim's object guards its own state, and `wrapped` is behind a lock.
unsafe impl Send for SimDisplay {}
// SAFETY: As for Send.
unsafe impl Sync for SimDisplay {}

impl SimDisplay {
    /// The screen of the simulator `udid` on this Mac, or `None` when it isn't one or isn't booted. `wake` runs on
    /// CoreSimulator's queue each time the screen changes. Blocks while CoreSimulator loads.
    pub fn open(udid: &str, wake: impl Fn() + Send + Sync + 'static) -> Option<SimDisplay> {
        let developer = Command::new("/usr/bin/xcode-select").arg("-p").output().ok().filter(|o| o.status.success())?;
        let developer = CString::new(String::from_utf8_lossy(&developer.stdout).trim()).ok()?;
        let udid = CString::new(udid).ok()?;
        let wake: *mut Wake = Box::into_raw(Box::new(Box::new(wake)));
        // SAFETY: The strings live for the call, and `wake` until `Drop` closes the display.
        let raw = unsafe { zd_sim_display_open(udid.as_ptr(), developer.as_ptr(), drawn, wake.cast()) };
        let Some(raw) = NonNull::new(raw) else {
            // SAFETY: The shim kept nothing.
            drop(unsafe { Box::from_raw(wake) });
            return None;
        };
        Some(SimDisplay { raw, wake, wrapped: Mutex::new(None) })
    }

    pub fn picture(&self) -> Option<Picture> {
        // SAFETY: The display is open until `Drop`; the surface comes back retained.
        let surface = NonNull::new(unsafe { zd_sim_display_surface(self.raw.as_ptr()) })?;
        // SAFETY: Retained by the shim for us.
        let surface: CFRetained<IOSurfaceRef> = unsafe { CFRetained::from_raw(surface) };
        let key = ptr::from_ref::<IOSurfaceRef>(&surface) as usize;
        let mut wrapped = self.wrapped.lock().ok()?;
        if let Some((at, picture)) = wrapped.as_ref().filter(|(at, _)| *at == key) {
            let _ = at;
            return Some(picture.clone());
        }
        let mut buffer = ptr::null_mut();
        // SAFETY: The surface is live and the out pointer writable.
        let status = unsafe { CVPixelBufferCreateWithIOSurface(None, &surface, None, NonNull::from(&mut buffer)) };
        let buffer = NonNull::new(buffer).filter(|_| status == kCVReturnSuccess)?;
        // SAFETY: A successful create hands over this reference.
        let picture = Picture::new(unsafe { CFRetained::from_raw(buffer) });
        *wrapped = Some((key, picture.clone()));
        Some(picture)
    }
}

impl Drop for SimDisplay {
    fn drop(&mut self) {
        // SAFETY: Closing first ends the callbacks that read `wake`.
        unsafe {
            zd_sim_display_close(self.raw.as_ptr());
            drop(Box::from_raw(self.wake));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    /// Against a booted simulator: `ZOES_DEVICE_SIM=<udid> cargo test -p device`.
    #[test]
    fn a_booted_simulator_shows_its_screen_as_it_draws() {
        let Ok(udid) = std::env::var("ZOES_DEVICE_SIM") else { return };
        let drawn = Arc::new(AtomicUsize::new(0));
        let seen = drawn.clone();
        let display = SimDisplay::open(&udid, move || {
            seen.fetch_add(1, Ordering::Relaxed);
        })
        .expect("the simulator's display");
        let picture = display.picture().expect("its surface");
        let format = objc2_core_video::CVPixelBufferGetPixelFormatType(&picture.buffer());
        let _ = Command::new("xcrun").args(["simctl", "ui", &udid, "appearance", "dark"]).status();
        std::thread::sleep(Duration::from_secs(1));
        let _ = Command::new("xcrun").args(["simctl", "ui", &udid, "appearance", "light"]).status();
        std::thread::sleep(Duration::from_secs(1));
        eprintln!("{:?} format {format:#x}, {} draws", picture.size(), drawn.load(Ordering::Relaxed));
        assert!(drawn.load(Ordering::Relaxed) > 0);
    }
}
