//! Where each device sits on the Simulator's canvas, and how the canvas is panned and zoomed. Plain values: the view
//! draws from them and turns pointer positions into what they hit.

/// A device screen's height on the canvas at scale 1, so phones of any resolution come out the same size.
pub(crate) const SCREEN: f32 = 860.;
/// The frame around the screen, each side.
pub(crate) const BEZEL: f32 = 14.;
const GAP: f32 = 120.;
/// Room above a device for its name.
pub(crate) const LABEL: f32 = 56.;
const MARGIN: f32 = 32.;
/// Room under the devices for the toolbar floating there.
const DOCK: f32 = 72.;
pub(crate) const ZOOM: (f32, f32) = (0.15, 2.);
pub(crate) const SCALE: (f32, f32) = (0.4, 1.5);
/// A device's name pill is this tall, in view points.
pub(crate) const PILL: f32 = 26.;
/// How near the resize handle a press takes it, in view points.
const GRIP: f32 = 22.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Pt {
    pub x: f32,
    pub y: f32,
}

/// How far above a device's frame the middle of its name sits, in view points at `zoom`: clear of the frame even when
/// zoomed out.
pub(crate) fn label_mid(zoom: f32) -> f32 {
    (LABEL * zoom / 2.).max(17.)
}

pub(crate) fn pt(x: f32, y: f32) -> Pt {
    Pt { x, y }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Placed {
    pub id: String,
    /// The frame's top-left corner on the canvas.
    pub at: Pt,
    pub scale: f32,
    /// The screen's width over its height.
    pub aspect: f32,
}

impl Placed {
    /// The frame's size on the canvas.
    pub(crate) fn size(&self, frame: bool) -> Pt {
        let bezel = if frame { BEZEL } else { 0. };
        pt((SCREEN * self.aspect + 2. * bezel) * self.scale, (SCREEN + 2. * bezel) * self.scale)
    }

    /// The screen's rectangle on the canvas: origin and size.
    pub(crate) fn screen(&self, frame: bool) -> (Pt, Pt) {
        let bezel = if frame { BEZEL * self.scale } else { 0. };
        (pt(self.at.x + bezel, self.at.y + bezel), pt(SCREEN * self.aspect * self.scale, SCREEN * self.scale))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Hit {
    /// The screen, at this fraction of its width and height: a touch.
    Screen(f32, f32),
    /// The frame or the name: selects and moves.
    Frame,
    Handle,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Canvas {
    pub devices: Vec<Placed>,
    /// Where the canvas origin is drawn, in view points.
    pub pan: Pt,
    pub zoom: f32,
    pub selected: Option<String>,
    /// Devices taken off the canvas that are still running.
    pub removed: Vec<String>,
    /// Off: the screens are drawn bare, without frames.
    pub frame: bool,
    /// Placed by hand since the last arrange, so new devices go after the others rather than re-flowing them.
    pub moved: bool,
}

impl Default for Canvas {
    fn default() -> Self {
        Self { devices: Vec::new(), pan: Pt::default(), zoom: 0.6, selected: None, removed: Vec::new(), frame: true, moved: false }
    }
}

impl Canvas {
    pub(crate) fn get(&self, id: &str) -> Option<&Placed> {
        self.devices.iter().find(|d| d.id == id)
    }

    /// Shows the running devices `on` (id and screen aspect): new ones are placed, gone ones dropped. True when any
    /// came, went or turned, so the view re-fits.
    pub(crate) fn sync(&mut self, on: &[(String, f32)]) -> bool {
        let before = self.devices.len();
        self.devices.retain(|d| on.iter().any(|(id, _)| *id == d.id));
        let mut changed = self.devices.len() != before;
        for (id, aspect) in on {
            if self.removed.contains(id) {
                continue;
            }
            match self.devices.iter_mut().find(|d| d.id == *id) {
                Some(d) if (d.aspect - aspect).abs() > 0.001 => {
                    d.aspect = *aspect;
                    changed = true;
                }
                Some(_) => {}
                None => {
                    let x = self.devices.iter().map(|d| d.at.x + d.size(self.frame).x + GAP).fold(0., f32::max);
                    self.devices.push(Placed { id: id.clone(), at: pt(x, 0.), scale: 1., aspect: *aspect });
                    changed = true;
                }
            }
        }
        self.removed.retain(|id| on.iter().any(|(on, _)| on == id));
        if self.selected.as_ref().is_some_and(|s| self.get(s).is_none()) {
            self.selected = None;
        }
        if changed && !self.moved {
            self.arrange();
        }
        changed
    }

    /// Side by side, tops aligned, in the order they came.
    pub(crate) fn arrange(&mut self) {
        let mut x = 0.;
        for d in &mut self.devices {
            d.at = pt(x, 0.);
            x += d.size(self.frame).x + GAP;
        }
        self.moved = false;
    }

    /// Takes a device off the canvas; it keeps running and `add` brings it back.
    pub(crate) fn remove(&mut self, id: &str) {
        self.devices.retain(|d| d.id != id);
        self.removed.push(id.to_string());
        if self.selected.as_deref() == Some(id) {
            self.selected = None;
        }
    }

    pub(crate) fn add(&mut self, id: &str) {
        self.removed.retain(|r| r != id);
    }

    /// Keeps a device's place and selection when it comes back under a new id, as an emulator does once booted.
    pub(crate) fn rename(&mut self, from: &str, to: &str) {
        if self.get(to).is_some() {
            self.devices.retain(|d| d.id != from);
        } else if let Some(d) = self.devices.iter_mut().find(|d| d.id == from) {
            d.id = to.to_string();
        }
        for r in self.removed.iter_mut().filter(|r| *r == from) {
            *r = to.to_string();
        }
        if self.selected.as_deref() == Some(from) {
            self.selected = Some(to.to_string());
        }
    }

    /// Everything the canvas shows, names included: origin and size.
    fn bounds(&self) -> Option<(Pt, Pt)> {
        let mut it = self.devices.iter().map(|d| (d.at, d.size(self.frame)));
        let (at, size) = it.next()?;
        let (mut lo, mut hi) = (pt(at.x, at.y - LABEL), pt(at.x + size.x, at.y + size.y));
        for (at, size) in it {
            lo = pt(lo.x.min(at.x), lo.y.min(at.y - LABEL));
            hi = pt(hi.x.max(at.x + size.x), hi.y.max(at.y + size.y));
        }
        Some((lo, pt(hi.x - lo.x, hi.y - lo.y)))
    }

    /// Zooms and pans so every device shows whole in a view `area` big, clear of the toolbar under them and of
    /// `left` and `right` points along those edges (the device list and the inspector).
    pub(crate) fn fit(&mut self, area: Pt, left: f32, right: f32) {
        let Some((at, size)) = self.bounds() else { return };
        let room = pt((area.x - left - right - 2. * MARGIN).max(1.), (area.y - DOCK - 2. * MARGIN).max(1.));
        self.zoom = (room.x / size.x).min(room.y / size.y).clamp(ZOOM.0, ZOOM.1);
        let drawn = pt(size.x * self.zoom, size.y * self.zoom);
        self.pan = pt(left + MARGIN + (room.x - drawn.x) / 2. - at.x * self.zoom, MARGIN + (room.y - drawn.y) / 2. - at.y * self.zoom);
    }

    /// Zooms by `factor`, keeping the canvas point under `view` where it is.
    pub(crate) fn zoom_about(&mut self, view: Pt, factor: f32) {
        let at = self.to_canvas(view);
        self.zoom = (self.zoom * factor).clamp(ZOOM.0, ZOOM.1);
        self.pan = pt(view.x - at.x * self.zoom, view.y - at.y * self.zoom);
    }

    pub(crate) fn to_view(&self, p: Pt) -> Pt {
        pt(self.pan.x + p.x * self.zoom, self.pan.y + p.y * self.zoom)
    }

    pub(crate) fn to_canvas(&self, v: Pt) -> Pt {
        pt((v.x - self.pan.x) / self.zoom, (v.y - self.pan.y) / self.zoom)
    }

    /// What a pointer at `view` is over: the topmost device and its part. The selected device's handle reaches a
    /// little past its frame.
    pub(crate) fn hit(&self, view: Pt) -> Option<(String, Hit)> {
        if let Some(d) = self.selected.as_ref().and_then(|s| self.get(s)) {
            let (at, size) = (self.to_view(d.at), self.size_in_view(d));
            let near = |p: Pt| (view.x - p.x).abs() <= GRIP && (view.y - p.y).abs() <= GRIP;
            if near(pt(at.x + size.x, at.y + size.y)) {
                return Some((d.id.clone(), Hit::Handle));
            }
        }
        self.devices.iter().rev().find_map(|d| {
            let (at, size) = (self.to_view(d.at), self.size_in_view(d));
            let label = (LABEL * self.zoom).max(label_mid(self.zoom) + PILL / 2.);
            let inside = |a: Pt, s: Pt| view.x >= a.x && view.x <= a.x + s.x && view.y >= a.y && view.y <= a.y + s.y;
            if inside(pt(at.x, at.y - label), pt(size.x, size.y + label)) {
                let (s_at, s_size) = d.screen(self.frame);
                let (s_at, s_size) = (self.to_view(s_at), pt(s_size.x * self.zoom, s_size.y * self.zoom));
                let hit = if inside(s_at, s_size) { Hit::Screen((view.x - s_at.x) / s_size.x, (view.y - s_at.y) / s_size.y) } else { Hit::Frame };
                return Some((d.id.clone(), hit));
            }
            None
        })
    }

    /// `view` as fractions of device `id`'s screen from its top left; past its edges falls outside 0 to 1.
    pub(crate) fn touch_at(&self, id: &str, view: Pt) -> Option<(f32, f32)> {
        let (at, size) = self.get(id)?.screen(self.frame);
        let at = self.to_view(at);
        Some(((view.x - at.x) / (size.x * self.zoom), (view.y - at.y) / (size.y * self.zoom)))
    }

    pub(crate) fn size_in_view(&self, d: &Placed) -> Pt {
        let s = d.size(self.frame);
        pt(s.x * self.zoom, s.y * self.zoom)
    }

    pub(crate) fn move_to(&mut self, id: &str, at: Pt) {
        if let Some(d) = self.devices.iter_mut().find(|d| d.id == id) {
            d.at = at;
            self.moved = true;
        }
    }

    pub(crate) fn resize(&mut self, id: &str, scale: f32) {
        if let Some(d) = self.devices.iter_mut().find(|d| d.id == id) {
            d.scale = scale.clamp(SCALE.0, SCALE.1);
            self.moved = true;
        }
    }

    /// Whether any of the device shows in a view `area` big, at a size worth streaming.
    pub(crate) fn visible(&self, id: &str, area: Pt) -> bool {
        self.get(id).is_some_and(|d| {
            let (at, size) = (self.to_view(d.at), self.size_in_view(d));
            at.x < area.x && at.y < area.y && at.x + size.x > 0. && at.y + size.y > 0. && size.y >= 120.
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phones(ids: &[&str]) -> Vec<(String, f32)> {
        ids.iter().map(|id| (id.to_string(), 0.46)).collect()
    }

    #[test]
    fn running_devices_line_up_side_by_side_in_the_order_they_came() {
        let mut c = Canvas::default();
        assert!(c.sync(&phones(&["a", "b"])));
        let (a, b) = (c.get("a").unwrap(), c.get("b").unwrap());
        assert_eq!(a.at, pt(0., 0.));
        assert_eq!(b.at.y, 0.);
        assert!(b.at.x > a.size(true).x, "b sits right of a with a gap");
        assert!(!c.sync(&phones(&["a", "b"])), "nothing came or went");
    }

    #[test]
    fn a_device_that_stops_leaves_and_a_removed_one_stays_off_until_added() {
        let mut c = Canvas::default();
        c.sync(&phones(&["a", "b"]));
        c.selected = Some("b".into());
        c.remove("b");
        assert!(c.get("b").is_none() && c.selected.is_none());
        c.sync(&phones(&["a", "b"]));
        assert!(c.get("b").is_none(), "removed stays off while it runs");
        c.add("b");
        c.sync(&phones(&["a", "b"]));
        assert!(c.get("b").is_some());
        c.sync(&phones(&["b"]));
        assert!(c.get("a").is_none());
    }

    #[test]
    fn a_device_back_under_a_new_id_keeps_its_place_and_selection() {
        let mut c = Canvas::default();
        c.sync(&phones(&["a", "avd:x"]));
        c.selected = Some("avd:x".into());
        let at = c.get("avd:x").unwrap().at;
        c.rename("avd:x", "emulator-5554");
        assert!(!c.sync(&phones(&["a", "emulator-5554"])), "nothing came or went");
        assert_eq!(c.get("emulator-5554").map(|d| d.at), Some(at));
        assert_eq!(c.selected.as_deref(), Some("emulator-5554"));
    }

    #[test]
    fn a_device_removed_while_it_boots_stays_off_under_its_new_id() {
        let mut c = Canvas::default();
        c.sync(&phones(&["a", "avd:x"]));
        c.remove("avd:x");
        c.rename("avd:x", "emulator-5554");
        c.sync(&phones(&["a", "emulator-5554"]));
        assert!(c.get("emulator-5554").is_none());
    }

    #[test]
    fn a_rename_onto_a_placed_id_leaves_one_device() {
        let mut c = Canvas::default();
        c.sync(&phones(&["avd:x", "emulator-5554"]));
        c.rename("avd:x", "emulator-5554");
        assert_eq!(c.devices.len(), 1);
    }

    #[test]
    fn fit_shows_every_device_whole_clear_of_the_toolbar_and_both_drawers() {
        let mut c = Canvas::default();
        c.sync(&phones(&["a", "b"]));
        let area = pt(1400., 800.);
        c.fit(area, 296., 340.);
        for d in &c.devices {
            let (at, size) = (c.to_view(d.at), c.size_in_view(d));
            assert!(at.x >= 296. + MARGIN - 0.01 && at.x + size.x <= area.x - 340. - MARGIN + 0.01, "{at:?} {size:?}");
            assert!(at.y - LABEL * c.zoom >= MARGIN - 0.01 && at.y + size.y <= area.y - DOCK - MARGIN + 0.01);
        }
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let mut c = Canvas { pan: pt(40., 30.), ..Canvas::default() };
        let pointer = pt(300., 200.);
        let under = c.to_canvas(pointer);
        c.zoom_about(pointer, 1.5);
        let after = c.to_view(under);
        assert!((after.x - pointer.x).abs() < 0.01 && (after.y - pointer.y).abs() < 0.01);
        c.zoom_about(pointer, 100.);
        assert_eq!(c.zoom, ZOOM.1);
    }

    #[test]
    fn a_click_on_the_screen_touches_and_on_the_frame_or_name_selects() {
        let mut c = Canvas { zoom: 1., ..Canvas::default() };
        c.sync(&phones(&["a"]));
        let d = c.get("a").unwrap().clone();
        let (s_at, s_size) = d.screen(true);
        let centre = c.to_view(pt(s_at.x + s_size.x / 2., s_at.y + s_size.y / 4.));
        match c.hit(centre) {
            Some((id, Hit::Screen(x, y))) => assert!(id == "a" && (x - 0.5).abs() < 0.01 && (y - 0.25).abs() < 0.01),
            other => panic!("{other:?}"),
        }
        assert_eq!(c.hit(c.to_view(pt(d.at.x + 4., d.at.y + 300.))), Some(("a".into(), Hit::Frame)));
        assert_eq!(c.hit(c.to_view(pt(d.at.x + 20., -20.))), Some(("a".into(), Hit::Frame)), "the name");
        assert_eq!(c.hit(c.to_view(pt(-50., 300.))), None);
    }

    #[test]
    fn the_whole_name_pill_selects_even_zoomed_out() {
        let mut c = Canvas { zoom: 0.25, ..Canvas::default() };
        c.sync(&phones(&["a"]));
        let d = c.get("a").unwrap().clone();
        let (at, size) = (c.to_view(d.at), c.size_in_view(&d));
        let (mid, half) = (label_mid(c.zoom), PILL / 2.);
        for y in [mid + half - 1., mid, mid - half + 1.] {
            assert_eq!(c.hit(pt(at.x + size.x / 2., at.y - y)), Some(("a".into(), Hit::Frame)), "{y} above the frame");
        }
    }

    #[test]
    fn a_device_that_turns_makes_room_for_itself() {
        let mut c = Canvas::default();
        c.sync(&phones(&["a", "b"]));
        let before = c.get("b").unwrap().at.x;
        assert!(c.sync(&[("a".into(), 2.2), ("b".into(), 0.46)]));
        assert!(c.get("b").unwrap().at.x > before);
    }

    #[test]
    fn a_touch_dragged_off_the_screen_falls_outside_it() {
        let mut c = Canvas::default();
        c.sync(&phones(&["a"]));
        let (at, size) = c.devices[0].screen(true);
        let mid = c.to_view(pt(at.x + size.x / 2., at.y + size.y / 4.));
        let (x, y) = c.touch_at("a", mid).unwrap();
        assert!((x - 0.5).abs() < 1e-4 && (y - 0.25).abs() < 1e-4);
        assert_eq!(c.hit(mid), Some(("a".into(), Hit::Screen(x, y))));
        assert!(c.touch_at("a", pt(mid.x - 10_000., mid.y)).unwrap().0 < 0.);
    }

    #[test]
    fn only_the_selected_device_has_a_handle() {
        let mut c = Canvas { zoom: 1., ..Canvas::default() };
        c.sync(&phones(&["a"]));
        let d = c.get("a").unwrap().clone();
        let corner = c.to_view(pt(d.at.x + d.size(true).x - 2., d.at.y + d.size(true).y - 2.));
        assert_ne!(c.hit(corner).map(|h| h.1), Some(Hit::Handle));
        c.selected = Some("a".into());
        assert_eq!(c.hit(corner).map(|h| h.1), Some(Hit::Handle));
    }

    #[test]
    fn a_resize_is_kept_within_its_range_and_stops_re_flowing() {
        let mut c = Canvas::default();
        c.sync(&phones(&["a"]));
        c.resize("a", 9.);
        assert_eq!(c.get("a").unwrap().scale, SCALE.1);
        c.sync(&phones(&["a", "b"]));
        assert_eq!(c.get("a").unwrap().at, pt(0., 0.));
        c.arrange();
        assert!(!c.moved);
    }

    #[test]
    fn a_device_off_the_view_or_too_small_to_see_is_not_visible() {
        let mut c = Canvas { zoom: 0.5, ..Canvas::default() };
        c.sync(&phones(&["a"]));
        let area = pt(800., 600.);
        assert!(c.visible("a", area));
        c.pan = pt(-2000., 0.);
        assert!(!c.visible("a", area));
        c.pan = Pt::default();
        c.zoom = 0.1;
        assert!(!c.visible("a", area));
    }
}
