//! The design stage's sizes: the device's viewport, how far the frame is scaled, and where a point of the page lands
//! in the pane.

/// A page's CSS viewport, in CSS pixels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Device {
    #[default]
    Desktop,
    Tablet,
    Phone,
}

impl Device {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Desktop => "Desktop",
            Self::Tablet => "Tablet",
            Self::Phone => "Phone",
        }
    }

    pub const fn viewport(self) -> Viewport {
        match self {
            Self::Desktop => Viewport { width: 1280, height: 860 },
            Self::Tablet => Viewport { width: 768, height: 1024 },
            Self::Phone => Viewport { width: 390, height: 844 },
        }
    }
}

/// A rect, in the unit its context says: viewport pixels for what a page reports, pane pixels once placed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub const MIN_ZOOM: u16 = 10;
pub const MAX_ZOOM: u16 = 300;
pub const ZOOM_STEP: u16 = 10;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Zoom {
    #[default]
    Fit,
    Percent(f32),
}

const GUTTER: f32 = 26.;
const ABOVE: f32 = 54.;
const BELOW: f32 = 26.;
const SLACK: f32 = 6.;
const KEEP: f32 = 48.;
const CLEAR: f32 = 8.;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Stage {
    pub device: Device,
    pub zoom: Zoom,
    /// How far the frame has been moved from the middle of the pane, in pane pixels.
    pub pan: (f32, f32),
    /// How much of the pane's foot something stands over.
    pub covered: f32,
}

/// The percentage at which `viewport` is as wide as fits `room` in whole pixels, never above 100.
pub fn fit_percent(viewport: Viewport, room: (f32, f32)) -> f32 {
    if room.0.is_nan() || room.1.is_nan() {
        return MIN_ZOOM.into();
    }
    let width = viewport.width as f32;
    let widest = room.0.min(room.1 * width / viewport.height as f32).floor();
    (widest / width * 100.).clamp(MIN_ZOOM.into(), 100.)
}

impl Stage {
    pub fn viewport(&self) -> Viewport {
        self.device.viewport()
    }

    pub fn percent(&self, available: (f32, f32)) -> f32 {
        match self.zoom {
            Zoom::Fit => fit_percent(self.viewport(), (available.0 - 2. * GUTTER, available.1 - ABOVE - self.below(available) - SLACK)),
            Zoom::Percent(p) => p.clamp(MIN_ZOOM.into(), MAX_ZOOM.into()),
        }
    }

    /// The frame's size in pane pixels, whole pixels rounded up so the page never lays out smaller than its viewport.
    /// The height follows the width's rounding, so both axes scale alike and the page measures the viewport to within
    /// a pixel on the height and exactly on the width.
    pub fn frame(&self, available: (f32, f32)) -> (f32, f32) {
        let v = self.viewport();
        let width = up(v.width as f32 * self.percent(available) / 100.);
        (width, up(v.height as f32 * width / v.width as f32))
    }

    /// The scale the frame is drawn at: its width over the viewport's, which is the percentage up to the width's rounding.
    pub fn scale(&self, available: (f32, f32)) -> f32 {
        self.frame(available).0 / self.viewport().width as f32
    }

    /// Changing the device fits the new one, as opening does.
    pub fn set_device(&mut self, device: Device) {
        *self = Self { device, covered: self.covered, ..Self::default() };
    }

    pub fn reset(&mut self) {
        self.set_device(self.device);
    }

    pub fn step(&mut self, available: (f32, f32), up: bool) {
        let step = if up { f32::from(ZOOM_STEP) } else { -f32::from(ZOOM_STEP) };
        self.zoom_to(available, self.percent(available).round() + step);
    }

    pub fn zoom_to(&mut self, available: (f32, f32), percent: f32) {
        self.zoom_about(available, (available.0 / 2., available.1 / 2.), percent);
    }

    /// Scales the frame to `percent` with the page point under `at`, a pane point, staying under it.
    pub fn zoom_about(&mut self, available: (f32, f32), at: (f32, f32), percent: f32) {
        if !percent.is_finite() {
            return;
        }
        let before = self.origin(available);
        let from = self.scale(available);
        self.zoom = Zoom::Percent(percent.clamp(MIN_ZOOM.into(), MAX_ZOOM.into()));
        let grown = self.scale(available) / from;
        self.move_to(available, (at.0 - (at.0 - before.0) * grown, at.1 - (at.1 - before.1) * grown));
    }

    /// A frame moved off the middle is no longer fitted.
    pub fn pan_by(&mut self, available: (f32, f32), by: (f32, f32)) {
        if !(by.0.is_finite() && by.1.is_finite()) || by == (0., 0.) {
            return;
        }
        let origin = self.origin(available);
        self.zoom = Zoom::Percent(self.percent(available));
        self.move_to(available, (origin.0 + by.0, origin.1 + by.1));
    }

    /// `picked` is the selection as the page has it, to be kept clear of what covers the foot.
    pub fn cover(&mut self, available: (f32, f32), covered: f32, picked: Option<Bounds>) {
        self.covered = covered;
        let Some(picked) = picked.filter(|_| self.zoom != Zoom::Fit) else { return };
        let picked = Placement::new(self, available).to_pane(picked);
        let under = picked.y + picked.height + CLEAR - (available.1 - covered);
        self.pan_by(available, (0., -under.min(picked.y - CLEAR).max(0.)));
    }

    fn move_to(&mut self, available: (f32, f32), origin: (f32, f32)) {
        let middle = self.middle(available, self.frame(available));
        let pan = (origin.0 - middle.0, origin.1 - middle.1);
        self.pan = if pan.0.is_finite() && pan.1.is_finite() { pan } else { (0., 0.) };
        let held = self.origin(available);
        if held.0.is_finite() && held.1.is_finite() {
            self.pan = (held.0 - middle.0, held.1 - middle.1);
        }
    }

    fn middle(&self, available: (f32, f32), frame: (f32, f32)) -> (f32, f32) {
        ((available.0 - frame.0) / 2., ABOVE + (available.1 - ABOVE - self.below(available) - frame.1) / 2.)
    }

    /// Only a fitted frame that would be cut makes room for what covers the foot; any other keeps its place.
    fn below(&self, available: (f32, f32)) -> f32 {
        if self.zoom != Zoom::Fit || self.covered <= 0. {
            return BELOW;
        }
        let clear = Self { covered: 0., ..*self };
        let foot = clear.origin(available).1 + clear.frame(available).1;
        if foot > available.1 - self.covered { self.covered + CLEAR } else { BELOW }
    }

    /// The frame's top left in the pane, held so some of the frame stays in it.
    fn origin(&self, available: (f32, f32)) -> (f32, f32) {
        let frame = self.frame(available);
        let middle = self.middle(available, frame);
        (held(middle.0 + self.pan.0, frame.0, available.0), held(middle.1 + self.pan.1, frame.1, available.1))
    }
}

/// Up to a whole pixel, forgiving what a percentage loses in `f32`.
fn up(length: f32) -> f32 {
    (length - 0.005).ceil()
}

fn held(at: f32, frame: f32, available: f32) -> f32 {
    let keep = KEEP.min(frame).min(available.max(0.));
    at.clamp(keep - frame, available.max(0.) - keep)
}

/// Where the scaled frame sits in the pane: viewport pixels map to the pane by `origin + value × scale`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Placement {
    /// The frame's top left in the pane.
    pub origin: (f32, f32),
    pub scale: f32,
}

impl Placement {
    /// Whole pixels, so a still page's text is not smeared over two.
    pub fn new(stage: &Stage, available: (f32, f32)) -> Self {
        let origin = stage.origin(available);
        Self { origin: (origin.0.round(), origin.1.round()), scale: stage.scale(available) }
    }

    /// The way from `self` to `to` at `t`, 0 to 1. The scale changes by an even ratio, and the origin with it, so the
    /// point a zoom holds still is held all the way.
    pub fn toward(&self, to: &Self, t: f32) -> Self {
        let scale = self.scale * (to.scale / self.scale).powf(t);
        let span = to.scale - self.scale;
        let f = if span.abs() < 1e-4 { t } else { (scale - self.scale) / span };
        let mix = |a: f32, b: f32| a + (b - a) * f;
        Self { origin: (mix(self.origin.0, to.origin.0), mix(self.origin.1, to.origin.1)), scale }
    }

    /// A rect `getBoundingClientRect()` reported, in pane pixels.
    pub fn to_pane(&self, rect: Bounds) -> Bounds {
        Bounds {
            x: self.origin.0 + rect.x * self.scale,
            y: self.origin.1 + rect.y * self.scale,
            width: rect.width * self.scale,
            height: rect.height * self.scale,
        }
    }

    /// The page point under a pane point, e.g. to hit-test where the user pressed.
    pub fn to_page(&self, point: (f32, f32)) -> (f32, f32) {
        ((point.0 - self.origin.0) / self.scale, (point.1 - self.origin.1) / self.scale)
    }
}

/// What a native view has to be to show the frame in a pane: the part of the frame the pane has room for, and where
/// the whole frame sits inside it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layout {
    pub percent: u16,
    pub placement: Placement,
    /// The whole frame, in pane pixels.
    pub frame: (f32, f32),
    /// The part inside the pane, in pane pixels from its top left.
    pub visible: Bounds,
    /// The frame's top left from `visible`'s; zero or negative.
    pub offset: (f32, f32),
}

impl Layout {
    /// The frame at its own size, unscaled, as a capture lays it out.
    pub fn full(viewport: Viewport) -> Self {
        let frame = (viewport.width as f32, viewport.height as f32);
        Self::at(Placement { origin: (0., 0.), scale: 1. }, frame, frame)
    }

    pub fn new(stage: &Stage, available: (f32, f32)) -> Self {
        Self::at(Placement::new(stage, available), stage.frame(available), available)
    }

    pub fn whole(&self) -> Self {
        Self::at(Placement { origin: (0., 0.), ..self.placement }, self.frame, self.frame)
    }

    pub fn cut_to(&self, available: (f32, f32)) -> Self {
        Self::at(self.placement, self.frame, available)
    }

    pub fn midway(&self, placement: Placement, available: (f32, f32)) -> Self {
        let k = placement.scale / self.placement.scale;
        Self::at(placement, (self.frame.0 * k, self.frame.1 * k), available)
    }

    fn at(placement: Placement, frame: (f32, f32), available: (f32, f32)) -> Self {
        let (left, top) = (placement.origin.0.max(0.), placement.origin.1.max(0.));
        let right = (placement.origin.0 + frame.0).min(available.0);
        let bottom = (placement.origin.1 + frame.1).min(available.1);
        Self {
            percent: (placement.scale * 100.).round() as u16,
            placement,
            frame,
            visible: Bounds { x: left, y: top, width: (right - left).max(0.), height: (bottom - top).max(0.) },
            offset: (placement.origin.0 - left, placement.origin.1 - top),
        }
    }

    /// Which corners of the visible part are the frame's own, from the top left clockwise; the rest are cut by the pane.
    pub fn corners(&self) -> [bool; 4] {
        let (left, top) = (self.offset.0 >= 0., self.offset.1 >= 0.);
        let right = self.offset.0 + self.frame.0 <= self.visible.width + 0.5;
        let bottom = self.offset.1 + self.frame.1 <= self.visible.height + 0.5;
        [left && top, right && top, right && bottom, left && bottom]
    }
}

/// Device pixels for a length in pane pixels. Only the platform boundary applies this, so pane pixels stay logical.
pub fn device_pixels(logical: f32, display_scale: f32) -> u32 {
    (logical * display_scale).round().max(0.) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANE: (f32, f32) = (900., 700.);

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    fn near(a: (f32, f32), b: (f32, f32), by: f32) -> bool {
        (a.0 - b.0).abs() <= by && (a.1 - b.1).abs() <= by
    }

    fn at(device: Device, percent: f32) -> Stage {
        Stage { device, zoom: Zoom::Percent(percent), ..Stage::default() }
    }

    #[test]
    fn each_device_has_the_viewport_the_plan_names() {
        assert_eq!(Device::Desktop.viewport(), Viewport { width: 1280, height: 860 });
        assert_eq!(Device::Tablet.viewport(), Viewport { width: 768, height: 1024 });
        assert_eq!(Device::Phone.viewport(), Viewport { width: 390, height: 844 });
    }

    #[test]
    fn a_frame_rounds_up_and_scales_both_axes_alike_so_the_page_measures_its_viewport() {
        let stage = at(Device::Tablet, 68.);
        let (w, h) = stage.frame(PANE);
        assert_eq!((w, h), (523., 698.));
        let scale = stage.scale(PANE);
        assert!(close(scale, 523. / 768.));
        assert!(close(w / scale, 768.) && (h / scale - 1024.).abs() < 1. / scale);
        for device in [Device::Desktop, Device::Tablet, Device::Phone] {
            for tenth in u32::from(MIN_ZOOM) * 10..=u32::from(MAX_ZOOM) * 10 {
                let percent = tenth as f32 / 10.;
                let stage = at(device, percent);
                let v = device.viewport();
                let (w, h) = stage.frame(PANE);
                let scale = stage.scale(PANE);
                let tall = h / scale - v.height as f32;
                assert!((w / scale - v.width as f32).abs() < 0.01 && (-0.06..1. / scale).contains(&tall), "{device:?} {percent}%: {tall}");
                assert!((scale - percent / 100.).abs() < 1. / v.width as f32, "{device:?} {percent}%");
            }
        }
    }

    #[test]
    fn fit_takes_all_the_room_and_never_enlarges() {
        for (device, room, frame) in [
            (Device::Desktop, (649., 660.), (649., 437.)),
            (Device::Desktop, (649.7, 660.), (649., 437.)),
            (Device::Desktop, (2000., 660.), (982., 660.)),
            (Device::Phone, (900., 700.), (323., 700.)),
            (Device::Desktop, (4000., 4000.), (1280., 860.)),
        ] {
            let stage = at(device, fit_percent(device.viewport(), room));
            assert_eq!(stage.frame(PANE), frame, "{device:?} in {room:?}");
        }
    }

    #[test]
    fn fit_survives_a_pane_with_no_room() {
        assert_eq!(fit_percent(Device::Desktop.viewport(), (0., 0.)), 10.);
        assert_eq!(fit_percent(Device::Desktop.viewport(), (f32::NAN, 500.)), 10.);
        assert_eq!(fit_percent(Device::Desktop.viewport(), (f32::INFINITY, f32::INFINITY)), 100.);
        for available in [(0., 0.), (10., 10.), (60., 5.)] {
            let layout = Layout::new(&Stage::default(), available);
            assert!(layout.visible.width >= 0. && layout.visible.height >= 0., "{available:?}: {layout:?}");
        }
    }

    #[test]
    fn a_fitted_frame_leaves_a_gutter_at_the_sides_and_room_for_its_label_and_the_tools() {
        for device in [Device::Desktop, Device::Tablet, Device::Phone] {
            for available in [(725., 798.), (550., 700.), (1400., 500.)] {
                let layout = Layout::new(&Stage { device, ..Stage::default() }, available);
                let v = layout.visible;
                assert_eq!((v.width, v.height), layout.frame, "{device:?} in {available:?}");
                assert!(v.x >= GUTTER && v.x + v.width <= available.0 - GUTTER, "{device:?} in {available:?}: {v:?}");
                assert!(v.y >= ABOVE && v.y + v.height <= available.1 - BELOW, "{device:?} in {available:?}: {v:?}");
            }
        }
    }

    #[test]
    fn the_prototypes_pane_fits_a_desktop_frame_as_the_prototype_does() {
        // Its stage is 725 × 808 with the tools' 62 px counted in, and draws the frame 26 px in and 160 px down.
        let layout = Layout::new(&Stage::default(), (725., 808. - 62.));
        assert_eq!(layout.percent, 53);
        assert!(near((layout.visible.x, layout.visible.y), (26., 160.), 1.), "{:?}", layout.visible);
    }

    #[test]
    fn zoom_moves_ten_points_from_what_is_shown_and_stays_in_range() {
        let mut stage = Stage::default();
        let fit = stage.percent(PANE);
        stage.step(PANE, true);
        assert_eq!(stage.zoom, Zoom::Percent(fit.round() + 10.));
        stage.step(PANE, false);
        stage.step(PANE, false);
        assert_eq!(stage.zoom, Zoom::Percent(fit.round() - 10.));
        let max = f32::from(MAX_ZOOM);
        stage.zoom_to(PANE, max);
        stage.step(PANE, true);
        assert_eq!(stage.zoom, Zoom::Percent(max));
        stage.zoom_to(PANE, 0.);
        stage.step(PANE, false);
        assert_eq!(stage.zoom, Zoom::Percent(MIN_ZOOM.into()));
    }

    #[test]
    fn choosing_a_device_or_resetting_returns_to_a_centred_fit() {
        let mut stage = at(Device::Desktop, 150.);
        stage.pan_by(PANE, (40., 30.));
        stage.set_device(Device::Phone);
        assert_eq!(stage, Stage { device: Device::Phone, ..Stage::default() });
        stage.step(PANE, true);
        stage.pan_by(PANE, (40., 30.));
        stage.reset();
        assert_eq!(stage, Stage { device: Device::Phone, ..Stage::default() });
    }

    #[test]
    fn a_manual_zoom_holds_through_a_pane_resize_and_fit_follows_it() {
        let manual = at(Device::Desktop, 90.);
        assert_eq!(manual.percent((500., 400.)), 90.);
        assert_eq!(manual.percent((1600., 1200.)), 90.);
        let fit = Stage::default();
        assert_ne!(fit.percent((500., 400.)), fit.percent((1600., 1200.)));
    }

    #[test]
    fn zooming_keeps_the_page_point_under_the_pointer_under_it() {
        for pointer in [(450., 350.), (120., 90.), (700., 610.)] {
            let mut stage = at(Device::Desktop, 60.);
            let before = Placement::new(&stage, PANE).to_page(pointer);
            for _ in 0..40 {
                let percent = stage.percent(PANE) * 1.03;
                stage.zoom_about(PANE, pointer, percent);
            }
            for _ in 0..15 {
                let percent = stage.percent(PANE) / 1.03;
                stage.zoom_about(PANE, pointer, percent);
            }
            let after = Placement::new(&stage, PANE);
            assert!(near(after.to_page(pointer), before, 1.), "{pointer:?}: {before:?} became {:?}", after.to_page(pointer));
        }
    }

    #[test]
    fn a_zoom_or_pan_that_is_not_a_number_changes_nothing() {
        let mut stage = at(Device::Desktop, 60.);
        stage.zoom_about(PANE, (10., 10.), f32::NAN);
        stage.pan_by(PANE, (f32::INFINITY, 0.));
        assert_eq!(stage, at(Device::Desktop, 60.));
    }

    #[test]
    fn a_stage_not_yet_laid_out_takes_a_zoom_without_moving() {
        let mut stage = Stage::default();
        stage.zoom_to((f32::INFINITY, f32::INFINITY), 80.);
        assert_eq!(stage, at(Device::Desktop, 80.));
    }

    #[test]
    fn panning_moves_the_frame_by_the_drag_and_leaves_the_fit_at_the_size_it_had() {
        let mut stage = Stage::default();
        let (fit, before) = (stage.percent(PANE), Placement::new(&stage, PANE));
        stage.pan_by(PANE, (35., -20.));
        let after = Placement::new(&stage, PANE);
        assert_eq!(after.origin, (before.origin.0 + 35., before.origin.1 - 20.));
        assert_eq!((stage.zoom, after.scale), (Zoom::Percent(fit), before.scale));
    }

    #[test]
    fn a_wheel_that_has_not_moved_yet_leaves_the_frame_fitted() {
        // A finger laid on the trackpad already sends a wheel event, by nothing.
        let mut stage = Stage::default();
        stage.pan_by(PANE, (0., 0.));
        assert_eq!(stage, Stage::default());
    }

    #[test]
    fn some_of_the_frame_stays_on_the_stage_and_a_drag_back_answers_at_once() {
        let mut stage = at(Device::Phone, 50.);
        stage.pan_by(PANE, (9000., 9000.));
        let far = Layout::new(&stage, PANE);
        assert_eq!((far.visible.width, far.visible.height), (KEEP, KEEP));
        stage.pan_by(PANE, (-10., -10.));
        assert_eq!(Layout::new(&stage, PANE).visible.width, KEEP + 10.);
        stage.pan_by(PANE, (-9000., -9000.));
        let back = Layout::new(&stage, PANE);
        assert_eq!((back.visible.width, back.visible.height), (KEEP, KEEP));
        assert_eq!((back.visible.x, back.visible.y), (0., 0.));
    }

    #[test]
    fn a_page_rect_lands_at_frame_origin_plus_rect_times_scale_at_50_100_and_150_percent() {
        let rect = Bounds { x: 100., y: 40., width: 300., height: 60. };
        for (percent, expect) in [
            (50u16, Bounds { x: 70. + 50., y: 20. + 20., width: 150., height: 30. }),
            (100, Bounds { x: 70. + 100., y: 20. + 40., width: 300., height: 60. }),
            (150, Bounds { x: 70. + 150., y: 20. + 60., width: 450., height: 90. }),
        ] {
            let placement = Placement { origin: (70., 20.), scale: f32::from(percent) / 100. };
            let got = placement.to_pane(rect);
            assert!(
                close(got.x, expect.x) && close(got.y, expect.y) && close(got.width, expect.width) && close(got.height, expect.height),
                "{percent}%: {got:?}"
            );
        }
    }

    #[test]
    fn a_frame_larger_than_the_pane_is_centred_and_cut_to_it() {
        let big = Layout::new(&at(Device::Desktop, 150.), PANE);
        assert_eq!(big.frame, (1920., 1290.));
        assert_eq!(big.visible, Bounds { x: 0., y: 0., width: 900., height: 700. });
        assert_eq!(big.offset, (-510., -281.));
    }

    #[test]
    fn only_the_corners_the_pane_does_not_cut_are_the_frames_own() {
        assert_eq!(Layout::new(&Stage::default(), PANE).corners(), [true; 4]);
        assert_eq!(Layout::new(&at(Device::Desktop, 150.), PANE).corners(), [false; 4]);
        let mut stage = Stage::default();
        stage.pan_by(PANE, (500., 0.));
        assert_eq!(Layout::new(&stage, PANE).corners(), [true, false, false, true]);
    }

    #[test]
    fn a_frame_cut_shorter_stays_where_it_is_and_shows_less_of_its_foot() {
        let layout = Layout::new(&at(Device::Phone, 75.), PANE);
        let cut = layout.cut_to((PANE.0, 500.));
        assert_eq!((cut.placement, cut.frame, cut.percent), (layout.placement, layout.frame, layout.percent));
        assert_eq!(cut.visible.y + cut.visible.height, 500.);
        assert_eq!(cut.corners(), [true, true, false, false]);
        assert_eq!(layout.cut_to(PANE), layout);
    }

    #[test]
    fn a_fitted_frame_the_edit_bar_would_cut_is_fitted_above_it_and_goes_back_after() {
        let pane = (701., 746.);
        for device in [Device::Tablet, Device::Phone] {
            for covered in [52., 86.] {
                let mut stage = Stage { device, ..Stage::default() };
                let before = Layout::new(&stage, pane);
                stage.cover(pane, covered, None);
                let now = Layout::new(&stage, pane);
                let foot = now.placement.origin.1 + now.frame.1;
                assert!(foot <= 746. - covered && foot > 746. - covered - 12., "{device:?}: ends at {foot}");
                assert!(now.placement.origin.1 >= ABOVE && stage.zoom == Zoom::Fit);
                stage.cover(pane, 0., None);
                assert_eq!(Layout::new(&stage, pane), before);
            }
        }
    }

    #[test]
    fn a_fitted_frame_that_ends_above_the_edit_bar_stays_where_it_is() {
        let pane = (701., 746.);
        let mut stage = Stage::default();
        let before = Layout::new(&stage, pane);
        stage.cover(pane, 86., Some(Bounds { x: 0., y: 800., width: 1280., height: 60. }));
        assert_eq!(Layout::new(&stage, pane), before);
    }

    #[test]
    fn at_a_chosen_zoom_a_selection_under_the_edit_bar_comes_up_just_clear_of_it() {
        let start = at(Device::Phone, 100.);
        let before = Layout::new(&start, PANE);
        let shift = |y: f32, height: f32| {
            let mut stage = start;
            stage.cover(PANE, 52., Some(Bounds { x: 20., y, width: 100., height }));
            let now = Layout::new(&stage, PANE);
            assert_eq!((now.frame, now.placement.origin.0), (before.frame, before.placement.origin.0));
            now.placement.origin.1 - before.placement.origin.1
        };
        let top = before.placement.origin.1;
        assert_eq!(shift(100., 40.), 0.);
        let y = 700. - 52. - top - 30.;
        assert_eq!(shift(y, 40.), -(10. + CLEAR));
        assert_eq!(shift(y, 5000.), -(top + y - CLEAR));
        assert_eq!(shift(-500., 5000.), 0.);
    }

    #[test]
    fn a_new_device_or_a_reset_still_stays_clear_of_the_edit_bar() {
        let mut stage = Stage::default();
        stage.cover(PANE, 52., None);
        stage.set_device(Device::Phone);
        stage.reset();
        assert_eq!(stage.covered, 52.);
    }

    #[test]
    fn the_whole_frame_is_all_of_it_at_the_size_it_shows() {
        let mut stage = at(Device::Desktop, 150.);
        stage.pan_by(PANE, (30., 20.));
        let shown = Layout::new(&stage, PANE);
        let whole = shown.whole();
        assert_eq!((whole.frame, whole.placement.scale), (shown.frame, shown.placement.scale));
        assert_eq!(whole.visible, Bounds { x: 0., y: 0., width: 1920., height: 1290. });
    }

    #[test]
    fn a_glide_starts_and_ends_where_it_should_and_holds_the_zooms_point_all_the_way() {
        let mut stage = at(Device::Desktop, 50.);
        let from = Placement::new(&stage, PANE);
        let held = from.to_page((300., 200.));
        stage.zoom_about(PANE, (300., 200.), 200.);
        let to = Placement::new(&stage, PANE);
        assert_eq!((from.toward(&to, 0.), from.toward(&to, 1.).scale), (from, to.scale));
        for step in 0..=10 {
            let mid = from.toward(&to, step as f32 / 10.);
            assert!(near(mid.to_page((300., 200.)), held, 2.), "{step}: {:?} for {held:?}", mid.to_page((300., 200.)));
        }
        let moved = Placement { origin: (from.origin.0 + 100., from.origin.1), ..from };
        assert!(close(from.toward(&moved, 0.5).origin.0, from.origin.0 + 50.));
    }

    #[test]
    fn a_full_layout_is_the_viewport_at_100_percent_from_the_corner() {
        let layout = Layout::full(Device::Tablet.viewport());
        assert_eq!((layout.percent, layout.frame, layout.offset), (100, (768., 1024.), (0., 0.)));
        assert_eq!(layout.visible, Bounds { x: 0., y: 0., width: 768., height: 1024. });
        assert_eq!(layout.placement.to_pane(layout.visible), layout.visible);
    }

    #[test]
    fn mapping_a_pane_point_back_to_the_page_undoes_the_forward_mapping() {
        let placement = Placement { origin: (70., 20.), scale: 0.5 };
        let to = placement.to_pane(Bounds { x: 640., y: 430., width: 0., height: 0. });
        let (x, y) = placement.to_page((to.x, to.y));
        assert!(close(x, 640.) && close(y, 430.));
    }

    #[test]
    fn a_2x_display_changes_device_pixels_but_not_the_pane_geometry() {
        let placement = Placement { origin: (70., 20.), scale: 0.5 };
        let rect = Bounds { x: 100., y: 40., width: 300., height: 60. };
        let pane = placement.to_pane(rect);
        assert!(close(pane.x, 120.) && close(pane.width, 150.));
        assert_eq!(device_pixels(pane.x, 1.), 120);
        assert_eq!(device_pixels(pane.x, 2.), 240);
        assert_eq!(device_pixels(pane.width, 2.), 300);
        assert_eq!(device_pixels(-3., 2.), 0);
    }
}
