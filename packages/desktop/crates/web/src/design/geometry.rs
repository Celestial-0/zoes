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

/// How far the frame is scaled: as large as fits the pane, or a percentage the user chose.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Zoom {
    #[default]
    Fit,
    Percent(u16),
}

/// What the stage shows, and so how large its frame is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Stage {
    pub device: Device,
    pub zoom: Zoom,
}

/// The largest whole percentage at which `viewport` fits `available`, never above 100.
pub fn fit_percent(viewport: Viewport, available: (f32, f32)) -> u16 {
    if available.0.is_nan() || available.1.is_nan() {
        return MIN_ZOOM;
    }
    let ratio = (available.0 / viewport.width as f32).min(available.1 / viewport.height as f32);
    ((ratio * 100.).floor() as u16).clamp(MIN_ZOOM, 100)
}

impl Stage {
    pub fn viewport(&self) -> Viewport {
        self.device.viewport()
    }

    pub fn percent(&self, available: (f32, f32)) -> u16 {
        match self.zoom {
            Zoom::Fit => fit_percent(self.viewport(), available),
            Zoom::Percent(p) => p.clamp(MIN_ZOOM, MAX_ZOOM),
        }
    }

    /// The frame's size in pane pixels, whole pixels rounded up so the page never lays out smaller than its viewport.
    /// The height follows the width's rounding, so both axes scale alike and the page measures the viewport to within
    /// a pixel on the height and exactly on the width.
    pub fn frame(&self, available: (f32, f32)) -> (f32, f32) {
        let percent = u32::from(self.percent(available));
        let v = self.viewport();
        let width = (v.width * percent).div_ceil(100) as f32;
        (width, (v.height as f32 * width / v.width as f32).ceil())
    }

    /// The scale the frame is drawn at: its width over the viewport's, which is the percentage up to the width's rounding.
    pub fn scale(&self, available: (f32, f32)) -> f32 {
        self.frame(available).0 / self.viewport().width as f32
    }

    /// Changing the device fits the new one, as opening does.
    pub fn set_device(&mut self, device: Device) {
        self.device = device;
        self.zoom = Zoom::Fit;
    }

    pub fn zoom_in(&mut self, available: (f32, f32)) {
        self.step(available, true);
    }

    pub fn zoom_out(&mut self, available: (f32, f32)) {
        self.step(available, false);
    }

    pub fn reset(&mut self) {
        self.zoom = Zoom::Fit;
    }

    fn step(&mut self, available: (f32, f32), up: bool) {
        let now = self.percent(available);
        let next = if up { now.saturating_add(ZOOM_STEP) } else { now.saturating_sub(ZOOM_STEP) };
        self.zoom = Zoom::Percent(next.clamp(MIN_ZOOM, MAX_ZOOM));
    }
}

/// Where the scaled frame sits in the pane: viewport pixels map to the pane by `origin + value × scale`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Placement {
    /// The frame's top left in the pane, after centring and the pane's own scroll.
    pub origin: (f32, f32),
    pub scale: f32,
}

impl Placement {
    /// A frame of `stage` centred in `available`, or pinned to its top left where it is larger.
    pub fn centred(stage: &Stage, available: (f32, f32), scroll: (f32, f32)) -> Self {
        let (w, h) = stage.frame(available);
        Self { origin: (((available.0 - w) / 2.).max(0.) - scroll.0, ((available.1 - h) / 2.).max(0.) - scroll.1), scale: stage.scale(available) }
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
/// the whole frame sits inside it, scrolled.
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
        Self {
            percent: 100,
            placement: Placement { origin: (0., 0.), scale: 1. },
            frame,
            visible: Bounds { x: 0., y: 0., width: frame.0, height: frame.1 },
            offset: (0., 0.),
        }
    }

    /// `scroll` is how far the pane has scrolled the frame; it is held to what the frame leaves out of view.
    pub fn new(stage: &Stage, available: (f32, f32), scroll: (f32, f32)) -> Self {
        let frame = stage.frame(available);
        let scroll = (scroll.0.clamp(0., (frame.0 - available.0).max(0.)), scroll.1.clamp(0., (frame.1 - available.1).max(0.)));
        let placement = Placement::centred(stage, available, scroll);
        let (left, top) = (placement.origin.0.max(0.), placement.origin.1.max(0.));
        let right = (placement.origin.0 + frame.0).min(available.0);
        let bottom = (placement.origin.1 + frame.1).min(available.1);
        Self {
            percent: stage.percent(available),
            placement,
            frame,
            visible: Bounds { x: left, y: top, width: (right - left).max(0.), height: (bottom - top).max(0.) },
            offset: (placement.origin.0 - left, placement.origin.1 - top),
        }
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

    #[test]
    fn each_device_has_the_viewport_the_plan_names() {
        assert_eq!(Device::Desktop.viewport(), Viewport { width: 1280, height: 860 });
        assert_eq!(Device::Tablet.viewport(), Viewport { width: 768, height: 1024 });
        assert_eq!(Device::Phone.viewport(), Viewport { width: 390, height: 844 });
    }

    #[test]
    fn a_frame_rounds_up_and_scales_both_axes_alike_so_the_page_measures_its_viewport() {
        let stage = Stage { device: Device::Tablet, zoom: Zoom::Percent(68) };
        let (w, h) = stage.frame(PANE);
        assert_eq!((w, h), (523., 698.));
        let scale = stage.scale(PANE);
        assert!(close(scale, 523. / 768.));
        assert!(close(w / scale, 768.) && (h / scale - 1024.).abs() < 1. / scale);
        for device in [Device::Desktop, Device::Tablet, Device::Phone] {
            for percent in MIN_ZOOM..=MAX_ZOOM {
                let stage = Stage { device, zoom: Zoom::Percent(percent) };
                let v = device.viewport();
                let (w, h) = stage.frame(PANE);
                let scale = stage.scale(PANE);
                let tall = h / scale - v.height as f32;
                assert!((w / scale - v.width as f32).abs() < 0.01 && (-0.01..1. / scale).contains(&tall), "{device:?} {percent}%");
                assert!((scale - f32::from(percent) / 100.).abs() < 1. / v.width as f32, "{device:?} {percent}%");
            }
        }
    }

    #[test]
    fn fit_picks_the_largest_whole_percent_that_fits_and_never_enlarges() {
        let desktop = Device::Desktop.viewport();
        assert_eq!(fit_percent(desktop, (640., 430.)), 50);
        assert_eq!(fit_percent(desktop, (900., 700.)), 70);
        assert_eq!(fit_percent(desktop, (4000., 4000.)), 100);
        assert_eq!(fit_percent(Device::Phone.viewport(), (900., 700.)), 82);
    }

    #[test]
    fn fit_survives_a_pane_with_no_room() {
        assert_eq!(fit_percent(Device::Desktop.viewport(), (0., 0.)), MIN_ZOOM);
        assert_eq!(fit_percent(Device::Desktop.viewport(), (f32::NAN, 500.)), MIN_ZOOM);
        assert_eq!(fit_percent(Device::Desktop.viewport(), (f32::INFINITY, f32::INFINITY)), 100);
    }

    #[test]
    fn zoom_moves_ten_points_from_what_is_shown_and_stays_in_range() {
        let mut stage = Stage::default();
        stage.zoom_in(PANE);
        assert_eq!(stage.zoom, Zoom::Percent(80));
        stage.zoom_out(PANE);
        stage.zoom_out(PANE);
        assert_eq!(stage.zoom, Zoom::Percent(60));
        stage.zoom = Zoom::Percent(MAX_ZOOM);
        stage.zoom_in(PANE);
        assert_eq!(stage.zoom, Zoom::Percent(MAX_ZOOM));
        stage.zoom = Zoom::Percent(MIN_ZOOM);
        stage.zoom_out(PANE);
        assert_eq!(stage.zoom, Zoom::Percent(MIN_ZOOM));
    }

    #[test]
    fn choosing_a_device_or_resetting_returns_to_fit() {
        let mut stage = Stage { device: Device::Desktop, zoom: Zoom::Percent(150) };
        stage.set_device(Device::Phone);
        assert_eq!(stage, Stage { device: Device::Phone, zoom: Zoom::Fit });
        stage.zoom_in(PANE);
        stage.reset();
        assert_eq!(stage.zoom, Zoom::Fit);
    }

    #[test]
    fn a_manual_zoom_holds_through_a_pane_resize_and_fit_follows_it() {
        let manual = Stage { device: Device::Desktop, zoom: Zoom::Percent(90) };
        assert_eq!(manual.percent((500., 400.)), 90);
        assert_eq!(manual.percent((1600., 1200.)), 90);
        let fit = Stage::default();
        assert_ne!(fit.percent((500., 400.)), fit.percent((1600., 1200.)));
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
    fn a_phone_frame_is_centred_in_a_wide_pane() {
        let stage = Stage { device: Device::Phone, zoom: Zoom::Percent(100) };
        let placement = Placement::centred(&stage, (1000., 900.), (0., 0.));
        assert!(close(placement.origin.0, 305.) && close(placement.origin.1, 28.), "{placement:?}");
        let bar = placement.to_pane(Bounds { x: 0., y: 0., width: 390., height: 56. });
        assert!(close(bar.x, 305.) && close(bar.width, 390.));
    }

    #[test]
    fn a_frame_larger_than_the_pane_pins_to_the_corner_and_follows_the_scroll() {
        let stage = Stage { device: Device::Desktop, zoom: Zoom::Percent(150) };
        let at_rest = Placement::centred(&stage, PANE, (0., 0.));
        assert_eq!(at_rest.origin, (0., 0.));
        let scrolled = Placement::centred(&stage, PANE, (120., 300.));
        assert_eq!(scrolled.origin, (-120., -300.));
    }

    #[test]
    fn a_frame_that_fits_is_all_visible_and_one_that_does_not_is_cut_to_the_pane() {
        let phone = Layout::new(&Stage { device: Device::Phone, zoom: Zoom::Percent(100) }, (1000., 900.), (0., 0.));
        assert_eq!(phone.visible, Bounds { x: 305., y: 28., width: 390., height: 844. });
        assert_eq!(phone.offset, (0., 0.));
        let big = Layout::new(&Stage { device: Device::Desktop, zoom: Zoom::Percent(150) }, PANE, (120., 300.));
        assert_eq!(big.frame, (1920., 1290.));
        assert_eq!(big.visible, Bounds { x: 0., y: 0., width: 900., height: 700. });
        assert_eq!(big.offset, (-120., -300.));
    }

    #[test]
    fn a_full_layout_is_the_viewport_at_100_percent_from_the_corner() {
        let layout = Layout::full(Device::Tablet.viewport());
        assert_eq!((layout.percent, layout.frame, layout.offset), (100, (768., 1024.), (0., 0.)));
        assert_eq!(layout.visible, Bounds { x: 0., y: 0., width: 768., height: 1024. });
        assert_eq!(layout.placement.to_pane(layout.visible), layout.visible);
    }

    #[test]
    fn scrolling_is_held_to_the_frame_and_a_narrow_overflow_stays_centred_on_the_other_axis() {
        let stage = Stage { device: Device::Desktop, zoom: Zoom::Percent(150) };
        let far = Layout::new(&stage, PANE, (9000., 9000.));
        assert_eq!(far.offset, (-1020., -590.));
        let wide_pane = Layout::new(&stage, (2500., 700.), (50., 0.));
        assert_eq!(wide_pane.visible.x, 290.);
        assert_eq!(wide_pane.visible.width, 1920.);
        assert_eq!(wide_pane.offset.0, 0.);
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
