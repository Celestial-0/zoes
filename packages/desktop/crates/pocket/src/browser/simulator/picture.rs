//! A device's newest picture as an element: the system's own surface on a Mac, elsewhere a texture kept from frame to
//! frame and written only when the picture changes.

use device::Picture;
use gpui_kit::*;

#[cfg(target_os = "macos")]
#[derive(Default)]
pub(super) struct Painter {}

#[cfg(target_os = "macos")]
impl Painter {
    pub(super) fn element(&self, picture: &Picture, radius: Pixels) -> impl IntoElement {
        surface(picture.buffer()).object_fit(ObjectFit::Fill).size_full().rounded(radius)
    }
}

#[cfg(not(target_os = "macos"))]
pub(super) use texture::Painter;

#[cfg(not(target_os = "macos"))]
mod texture {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    pub(in super::super) struct Painter(Rc<RefCell<Option<Uploaded>>>);

    struct Uploaded {
        texture: DynamicTexture,
        picture: Picture,
    }

    impl Drop for Uploaded {
        fn drop(&mut self) {
            self.texture.remove();
        }
    }

    impl Painter {
        pub(in super::super) fn element(&self, picture: &Picture, radius: Pixels) -> impl IntoElement + use<> {
            let (kept, picture) = (self.0.clone(), picture.clone());
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let mut kept = kept.borrow_mut();
                    let painted = upload(&mut kept, picture, window).and_then(|t| window.paint_rounded_dynamic_texture(bounds, Corners::all(radius), t));
                    if let Err(e) = painted {
                        eprintln!("simulator: a device's picture didn't paint: {e:#}");
                    }
                },
            )
            .size_full()
        }
    }

    /// The texture holding `picture`: the kept one, written when it holds another, or a new one when the size changed.
    fn upload(kept: &mut Option<Uploaded>, picture: Picture, window: &mut Window) -> Result<DynamicTexture> {
        let (width, height) = picture.size();
        let (area, row) = (size(DevicePixels(width as i32), DevicePixels(height as i32)), width * 4);
        if let Some(u) = kept.as_mut().filter(|u| u.picture.size() == picture.size()) {
            if !u.picture.is(&picture) {
                window.update_dynamic_texture(u.texture, Bounds { origin: Default::default(), size: area }, picture.bgra(), row)?;
                u.picture = picture;
            }
            return Ok(u.texture);
        }
        let texture = window.create_dynamic_texture(area, picture.bgra(), row)?;
        Ok(kept.insert(Uploaded { texture, picture }).texture)
    }
}
