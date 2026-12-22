use gpui_kit::RenderImage;
use std::sync::Arc;

/// The picture that takes the native page's place where the page can't be: in a capture of the window, and under the
/// zoom menu. `needed` is whether it is in one of those now.
#[derive(Default)]
pub(super) struct StandIn {
    picture: Option<Arc<RenderImage>>,
    taking: bool,
    /// The pointer is on the zoom menu's trigger, so the picture is taken ahead of the press.
    near: bool,
}

impl StandIn {
    pub(super) fn picture(&self) -> Option<Arc<RenderImage>> {
        self.picture.clone()
    }

    pub(super) fn taking(&self) -> bool {
        self.taking
    }

    pub(super) fn start(&mut self) -> bool {
        let start = self.picture.is_none() && !self.taking;
        self.taking |= start;
        start
    }

    pub(super) fn retake(&mut self) -> bool {
        !std::mem::replace(&mut self.taking, true)
    }

    pub(super) fn taken(&mut self, picture: Option<Arc<RenderImage>>, current: bool, needed: bool) {
        self.taking = false;
        if current && (needed || self.near) {
            self.picture = picture;
        }
    }

    pub(super) fn point(&mut self, near: bool, needed: bool) {
        self.near = near;
        self.release(needed);
    }

    pub(super) fn release(&mut self, needed: bool) {
        if !needed && !self.near {
            self.picture = None;
        }
    }

    pub(super) fn outdate(&mut self, needed: bool) {
        if !needed {
            self.picture = None;
        }
    }

    pub(super) fn clear(&mut self) {
        self.picture = None;
    }

    /// Off the window the page gives no picture, so it stays until that is taken.
    pub(super) fn takes_over(&self, menu: bool) -> bool {
        menu && !self.taking
    }
}

#[cfg(test)]
mod tests {
    use super::StandIn;
    use gpui_kit::RenderImage;
    use std::sync::Arc;

    fn picture() -> Option<Arc<RenderImage>> {
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(1, 1))])))
    }

    #[test]
    fn the_page_stays_under_the_menu_until_its_picture_is_there() {
        let mut stand_in = StandIn::default();
        assert!(stand_in.start() && !stand_in.takes_over(true));
        stand_in.taken(picture(), true, true);
        assert!(stand_in.takes_over(true) && !stand_in.takes_over(false));
    }

    #[test]
    fn a_page_that_gave_no_picture_still_makes_way_for_the_menu() {
        let mut stand_in = StandIn::default();
        stand_in.start();
        stand_in.taken(None, true, true);
        assert!(stand_in.takes_over(true));
    }

    #[test]
    fn one_picture_is_taken_at_a_time_and_none_while_one_is_held() {
        let mut stand_in = StandIn::default();
        assert!(stand_in.start() && !stand_in.start() && !stand_in.retake());
        stand_in.taken(picture(), true, true);
        assert!(!stand_in.start() && stand_in.retake());
    }

    #[test]
    fn a_picture_taken_as_the_pointer_nears_is_kept_for_the_menu_and_goes_when_neither_wants_it() {
        let mut stand_in = StandIn::default();
        stand_in.point(true, false);
        stand_in.start();
        stand_in.taken(picture(), true, false);
        assert!(stand_in.picture().is_some());
        stand_in.point(false, true);
        assert!(stand_in.picture().is_some());
        stand_in.release(false);
        assert!(stand_in.picture().is_none());
    }

    #[test]
    fn a_picture_of_another_page_or_that_comes_too_late_is_not_kept() {
        for (current, needed) in [(false, true), (true, false)] {
            let mut stand_in = StandIn::default();
            stand_in.start();
            stand_in.taken(picture(), current, needed);
            assert!(stand_in.picture().is_none() && !stand_in.taking());
        }
    }

    #[test]
    fn a_zoom_drops_a_picture_taken_ahead_but_not_the_one_showing() {
        let mut stand_in = StandIn::default();
        stand_in.point(true, false);
        stand_in.start();
        stand_in.taken(picture(), true, false);
        stand_in.outdate(true);
        assert!(stand_in.picture().is_some());
        stand_in.outdate(false);
        assert!(stand_in.picture().is_none());
    }
}
